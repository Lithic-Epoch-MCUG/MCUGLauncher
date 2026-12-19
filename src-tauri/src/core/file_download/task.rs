//! 为专用下载线程及其文件、分段子线程传递同一个任务状态查询。
//! 暂停时中止本次响应，退出并发窗口后等待，恢复时只请求未完成的块。
#[cfg(test)]
use std::io::Read;
use std::{
    cell::OnceCell,
    future::Future,
    io::{self, Write},
    sync::{Arc, OnceLock},
    thread,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum State {
    Running,
    Paused,
    Cancelled,
}

type Probe = Arc<dyn Fn() -> State + Send + Sync>;
static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
thread_local! {
    static PROBE: OnceCell<Probe> = const { OnceCell::new() };
}

/// 仅在新建的任务专用线程入口调用，不向共享异步执行器设置状态。
pub(crate) fn bind(probe: impl Fn() -> State + Send + Sync + 'static) {
    PROBE.with(|slot| {
        let _ = slot.set(Arc::new(probe));
    });
}

pub(crate) fn inherit<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let probe = PROBE.with(|slot| slot.get().cloned());
    move || {
        if let Some(probe) = probe {
            PROBE.with(|slot| {
                let _ = slot.set(probe);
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

pub(super) fn check() -> io::Result<()> {
    match state() {
        State::Running => Ok(()),
        State::Paused => Err(io::Error::other(Paused)),
        State::Cancelled => Err(io::Error::new(io::ErrorKind::Interrupted, "下载已取消。")),
    }
}

pub(super) fn block_on<T>(future: impl Future<Output = T>) -> T {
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

pub(super) fn wait() -> io::Result<()> {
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
