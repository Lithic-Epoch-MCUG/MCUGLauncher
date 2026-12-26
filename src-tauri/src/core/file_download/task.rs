//! 为专用下载线程及其文件、分段子线程传递同一个任务状态查询。
//! 暂停时中止本次响应，退出并发窗口后等待，恢复时只请求未完成的块。
#[cfg(test)]
use std::io::Read;
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    future::Future,
    io::{self, Write},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum State {
    Running,
    Paused,
    Cancelled,
}

struct TransferMeter {
    bytes: AtomicU64,
    completed: AtomicU64,
    sample: Mutex<(u64, Instant, u64)>,
}

impl TransferMeter {
    fn new() -> Self {
        Self {
            bytes: AtomicU64::new(0),
            completed: AtomicU64::new(0),
            sample: Mutex::new((0, Instant::now(), 0)),
        }
    }

    fn record(&self, delta: u64) {
        self.bytes.fetch_add(delta, Ordering::Relaxed);
    }

    fn sample(&self) -> (u64, u64) {
        let mut guard = self.sample.lock().unwrap();
        let total = self.bytes.load(Ordering::Relaxed);
        let completed = self.completed.load(Ordering::Relaxed);
        let (last_bytes, last_at, prev_bps) = *guard;
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(last_at);
        if elapsed >= Duration::from_millis(250) {
            let delta = total.saturating_sub(last_bytes);
            let instant_bps = if delta > 0 {
                ((delta as f64) / elapsed.as_secs_f64()).round() as u64
            } else {
                0
            };
            let next_bps = if instant_bps > 0 {
                if prev_bps == 0 {
                    instant_bps
                } else {
                    (prev_bps * 3 + instant_bps * 7) / 10
                }
            } else if elapsed >= Duration::from_millis(1400) {
                0
            } else {
                prev_bps
            };
            if delta > 0 || elapsed >= Duration::from_millis(1400) {
                *guard = (total, now, next_bps);
            }
            (completed, next_bps)
        } else {
            (completed, prev_bps)
        }
    }
}

type Probe = Arc<dyn Fn() -> State + Send + Sync>;

/// 网速按实际传输量计算。有效进度按文件独立结算，避免重试或切换镜像重复累计。
pub(super) struct FileProgress {
    meter: Option<Arc<TransferMeter>>,
    limit: u64,
    parts: Mutex<u64>,
}

impl FileProgress {
    pub(super) fn new(size: Option<u64>) -> Self {
        Self {
            meter: METER.with(|slot| slot.get().cloned()),
            // 预留最后一个字节，校验通过后再计满。
            limit: size.unwrap_or(u64::MAX).saturating_sub(1),
            parts: Mutex::new(0),
        }
    }

    fn update(&self, change: impl FnOnce(u64) -> u64) {
        let Some(meter) = &self.meter else { return };
        let mut parts = self.parts.lock().unwrap();
        let previous = (*parts).min(self.limit);
        *parts = change(*parts);
        let next = (*parts).min(self.limit);
        if next >= previous {
            meter
                .completed
                .fetch_add(next - previous, Ordering::Relaxed);
        } else {
            meter
                .completed
                .fetch_sub(previous - next, Ordering::Relaxed);
        }
    }

    pub(super) fn add(&self, bytes: u64) {
        self.update(|n| n + bytes);
    }

    pub(super) fn writer<'a, W: Write>(&'a self, output: &'a mut W) -> Attempt<'a, W> {
        Attempt {
            progress: self,
            output,
            written: 0,
        }
    }

    pub(super) fn finish(mut self, size: u64) {
        if let Some(meter) = self.meter.take() {
            let credited = (*self.parts.get_mut().unwrap()).min(self.limit);
            meter
                .completed
                .fetch_add(size - credited, Ordering::Relaxed);
        }
    }
}

impl Drop for FileProgress {
    fn drop(&mut self) {
        self.update(|_| 0);
    }
}

pub(super) struct Attempt<'a, W> {
    progress: &'a FileProgress,
    output: &'a mut W,
    written: u64,
}

impl<W: Write> Write for Attempt<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.output.write(buf)?;
        self.progress.add(n as u64);
        self.written += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

impl<W> Attempt<'_, W> {
    pub(super) fn commit(mut self) {
        self.written = 0;
    }
}

impl<W> Drop for Attempt<'_, W> {
    fn drop(&mut self) {
        self.progress.update(|n| n - self.written);
    }
}
static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static METERS: OnceLock<Mutex<HashMap<String, Arc<TransferMeter>>>> = OnceLock::new();
thread_local! {
    static PROBE: OnceCell<Probe> = const { OnceCell::new() };
    static METER: OnceCell<Arc<TransferMeter>> = const { OnceCell::new() };
}

fn meters() -> &'static Mutex<HashMap<String, Arc<TransferMeter>>> {
    METERS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn bind_meter(task_id: String) {
    let meter = Arc::new(TransferMeter::new());
    meters().lock().unwrap().insert(task_id, meter.clone());
    METER.with(|slot| {
        let _ = slot.set(meter);
    });
}

pub(crate) fn sample_transfer(task_id: &str) -> Option<(u64, u64)> {
    let meter = meters().lock().unwrap().get(task_id).cloned()?;
    Some(meter.sample())
}

pub(crate) fn prune_meters(active_ids: &HashSet<&str>) {
    meters()
        .lock()
        .unwrap()
        .retain(|id, _| active_ids.contains(id.as_str()));
}

fn record_bytes(delta: u64) {
    if delta == 0 {
        return;
    }
    METER.with(|slot| {
        if let Some(meter) = slot.get() {
            meter.record(delta);
        }
    });
}

/// 仅在新建的任务专用线程入口调用，不向共享异步执行器设置状态。
pub(crate) fn bind(probe: impl Fn() -> State + Send + Sync + 'static) {
    PROBE.with(|slot| {
        let _ = slot.set(Arc::new(probe));
    });
}

pub(crate) fn inherit<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let probe = PROBE.with(|slot| slot.get().cloned());
    let meter = METER.with(|slot| slot.get().cloned());
    move || {
        if let Some(probe) = probe {
            PROBE.with(|slot| {
                let _ = slot.set(probe);
            });
        }
        if let Some(meter) = meter {
            METER.with(|slot| {
                let _ = slot.set(meter);
            });
        }
        work()
    }
}

fn state() -> State {
    PROBE.with(|slot| slot.get().map_or(State::Running, |probe| probe()))
}

#[derive(Debug)]
struct Paused;
impl std::fmt::Display for Paused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("下载已暂停。")
    }
}
impl std::error::Error for Paused {}

pub(super) fn paused(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|e| e.is::<Paused>())
}

pub(crate) fn check() -> io::Result<()> {
    match state() {
        State::Running => Ok(()),
        State::Paused => Err(io::Error::other(Paused)),
        State::Cancelled => Err(io::Error::new(io::ErrorKind::Interrupted, "下载已取消。")),
    }
}

pub(crate) fn block_on<T>(future: impl Future<Output = T>) -> T {
    // All transfer threads share one stable network reactor for pooled connections.
    // block_on still polls the transfer on the caller, preserving its task probe.
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("download-network")
                .enable_all()
                .build()
                .expect("download runtime should initialize")
        })
        .block_on(future)
}

pub(super) async fn send(request: reqwest::RequestBuilder) -> io::Result<reqwest::Response> {
    check()?;
    let send = request.send();
    tokio::pin!(send);
    loop {
        tokio::select! {
            result = &mut send => {
                check()?;
                return result.map_err(io::Error::other);
            },
            _ = tokio::time::sleep(Duration::from_millis(80)) => check()?,
        }
    }
}

pub(super) struct ResponseReader<'a> {
    response: &'a mut reqwest::Response,
    pending: Option<Vec<u8>>,
    offset: usize,
}

impl<'a> ResponseReader<'a> {
    pub(super) fn new(response: &'a mut reqwest::Response) -> Self {
        Self {
            response,
            pending: None,
            offset: 0,
        }
    }

    pub(super) async fn copy_to(&mut self, output: &mut impl Write, limit: u64) -> io::Result<u64> {
        let mut total = 0;
        while total < limit {
            check()?;
            if self.pending.is_none() {
                let chunk = self.response.chunk();
                tokio::pin!(chunk);
                let bytes = loop {
                    tokio::select! {
                        result = &mut chunk => {
                            break result.map_err(|error| {
                                if error.is_body() || error.is_decode() {
                                    io::Error::new(io::ErrorKind::UnexpectedEof, error)
                                } else {
                                    io::Error::other(error)
                                }
                            })?
                        },
                        _ = tokio::time::sleep(Duration::from_millis(80)) => check()?,
                    }
                };
                let Some(bytes) = bytes else {
                    break;
                };
                self.pending = Some(bytes.to_vec());
                self.offset = 0;
            }

            let pending = self.pending.as_ref().expect("chunk was just loaded");
            let length =
                (pending.len() - self.offset).min((limit - total).min(usize::MAX as u64) as usize);
            output.write_all(&pending[self.offset..self.offset + length])?;
            record_bytes(length as u64);
            total += length as u64;
            self.offset += length;
            if self.offset == pending.len() {
                self.pending = None;
                self.offset = 0;
            }
        }
        Ok(total)
    }
}

pub(super) async fn copy_response(
    response: &mut reqwest::Response,
    output: &mut impl Write,
    limit: u64,
) -> io::Result<u64> {
    ResponseReader::new(response).copy_to(output, limit).await
}

pub(crate) fn wait() -> io::Result<()> {
    loop {
        match check() {
            Err(e) if paused(&e) => thread::sleep(Duration::from_millis(80)),
            result => return result,
        }
    }
}

pub(super) fn backoff(duration: Duration) -> io::Result<()> {
    let deadline = std::time::Instant::now() + duration;
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        wait()?;
        thread::sleep(left.min(Duration::from_millis(80)));
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn copy(mut input: impl Read, output: &mut impl Write) -> io::Result<u64> {
    let mut buffer = [0; 1024];
    let mut total = 0;
    loop {
        check()?;
        let length = input.read(&mut buffer)?;
        if length == 0 {
            return Ok(total);
        }
        output.write_all(&buffer[..length])?;
        total += length as u64;
    }
}

#[cfg(test)]
#[test]
fn retry_rolls_back_only_incomplete_bytes() {
    bind_meter("test-retry-progress".into());
    let sample = || sample_transfer("test-retry-progress").unwrap().0;
    let progress = FileProgress::new(Some(10));
    progress.add(4);
    let mut output = io::sink();
    {
        let mut attempt = progress.writer(&mut output);
        attempt.write_all(&[1; 5]).unwrap();
        assert_eq!(sample(), 9);
    }
    assert_eq!(sample(), 4);
    progress.add(6);
    assert_eq!(sample(), 9);
    progress.finish(10);
    assert_eq!(sample(), 10);
    let invalid = FileProgress::new(Some(5));
    invalid.add(5);
    drop(invalid);
    assert_eq!(sample(), 10);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[test]
    fn child_observes_pause_and_cancel_without_affecting_other_tasks() {
        thread::spawn(|| {
            let count = Arc::new(AtomicUsize::new(0));
            let probe = count.clone();
            bind(move || match probe.load(Ordering::SeqCst) {
                0 => State::Running,
                1 => State::Paused,
                _ => State::Cancelled,
            });
            let child = inherit(move || {
                let mut output = Vec::new();
                count.store(1, Ordering::SeqCst);
                assert!(paused(&copy(&b"abc"[..], &mut output).unwrap_err()));
                count.store(2, Ordering::SeqCst);
                assert_eq!(wait().unwrap_err().kind(), io::ErrorKind::Interrupted);
                assert!(output.is_empty());
            });
            thread::spawn(child).join().unwrap();
        })
        .join()
        .unwrap();
        assert!(check().is_ok());
    }
}
