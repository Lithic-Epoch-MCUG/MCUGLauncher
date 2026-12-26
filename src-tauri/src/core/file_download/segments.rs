//! 大文件按校验值复用已完成的分段。只缓存完整分段，不持久化 URL。
use super::DownloadClient;
use super::task::FileProgress;
use super::{FileIntegrity, retry, store_response, verify_file};
use crate::core::paths::existing_child;
use reqwest::{
    Client, Response, StatusCode,
    header::{ACCEPT_ENCODING, CONTENT_RANGE, RANGE},
};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

const BLOCK: u64 = 2 * 1024 * 1024;
static CACHE: OnceLock<PathBuf> = OnceLock::new();
// 外层已有多文件并发，所有下载最多额外占用三个线程。
static EXTRA: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn init_cache(config: &Path) {
    if let Ok(root) = config.canonicalize() {
        let _ = CACHE.set(root);
    }
}

fn cache_dir(root: &Path, name: &str) -> io::Result<PathBuf> {
    match fs::create_dir(root.join(name)) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    existing_child(root, OsStr::new(name))
}

struct Permit;
impl Permit {
    fn acquire() -> Option<Self> {
        EXTRA
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 3).then_some(n + 1)
            })
            .ok()
            .map(|_| Self)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        EXTRA.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(super) fn stage(
    client: &DownloadClient,
    url: &str,
    directory: &Path,
    integrity: &FileIntegrity<'_>,
) -> io::Result<Option<NamedTempFile>> {
    stage_at(
        client,
        url,
        directory,
        integrity,
        CACHE.get().map(PathBuf::as_path),
    )
}

fn stage_at(
    client: &DownloadClient,
    url: &str,
    directory: &Path,
    integrity: &FileIntegrity<'_>,
    root: Option<&Path>,
) -> io::Result<Option<NamedTempFile>> {
    let (Some(size), Some(root)) = (integrity.size, root) else {
        return Ok(None);
    };
    if !(4 * BLOCK..=4096 * BLOCK).contains(&size) {
        return Ok(None);
    }
    let Ok(cache) = cache_dir(root, "download-parts") else {
        return Ok(None);
    };
    // 按哈希前缀共享固定锁文件，避免删除锁文件时其他进程已重新打开它。
    let lock_path = cache.join(format!("{}.lock", integrity.sha1[..2].to_ascii_lowercase()));
    let Ok(lock) = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
    else {
        return Ok(None);
    };
    if lock.try_lock().is_err() {
        return Ok(None);
    }
    let Ok(parts) = cache_dir(
        &cache,
        &format!("{}-{size}", integrity.sha1.to_ascii_lowercase()),
    ) else {
        return Ok(None);
    };
    clear_interrupted_writes(&parts);
    let result = Transfer {
        client: client.asynchronous(),
        url,
        parts: &parts,
        size,
        block: BLOCK,
    }
    .transfer(directory, integrity, Plan::FAST);
    let _ = fs::remove_dir(&parts);
    result
}

// 只在持有该缓存的进程锁时清理未提交的 NamedTempFile，不触碰已完成的分段。
fn clear_interrupted_writes(parts: &Path) {
    let Ok(entries) = fs::read_dir(parts) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name
            .to_str()
            .and_then(|s| s.strip_prefix(".tmp"))
            .is_some_and(|suffix| {
                suffix.len() == 6 && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            && entry.file_type().is_ok_and(|ty| ty.is_file())
            && let Ok(path) = existing_child(parts, &name)
        {
            let _ = fs::remove_file(path);
        }
    }
}

struct Transfer<'a> {
    client: &'a Client,
    url: &'a str,
    parts: &'a Path,
    size: u64,
    block: u64,
}

enum Part<T = Response> {
    Ready,
    Whole(T),
    Unsupported,
}

fn slow(bytes: u64, elapsed: Duration) -> bool {
    (bytes as f64) < elapsed.as_secs_f64() * (2 * BLOCK) as f64
}

#[derive(Clone, Copy)]
struct Plan {
    lanes: usize,
    blocks: usize,
}
impl Plan {
    // 先使用单连接，最多合并 16 块。持续低于 4 MiB/s 时逐步增至 4 路。
    const FAST: Self = Self {
        lanes: 1,
        blocks: 16,
    };

    fn next(self, cut: bool, bytes: u64, elapsed: Duration) -> Self {
        if cut || slow(bytes, elapsed) {
            Self {
                lanes: (self.lanes + 1).min(4),
                blocks: 1,
            }
        } else if self.lanes > 1 && slow(bytes / 2, elapsed) {
            Self {
                lanes: self.lanes,
                blocks: 2,
            }
        } else {
            Self::FAST
        }
    }
    fn batch(self, mut pending: &[u64]) -> Vec<(u64, u64)> {
        let mut ranges = Vec::with_capacity(self.lanes);
        while let Some(&first) = pending.first() {
            let n = pending
                .iter()
                .take(self.blocks)
                .enumerate()
                .take_while(|(offset, i)| **i == first + *offset as u64)
                .count();
            ranges.push((first, pending[n - 1]));
            if ranges.len() == self.lanes {
                break;
            }
            pending = &pending[n..];
        }
        ranges
    }
}
impl Transfer<'_> {
    fn path(&self, i: u64) -> PathBuf {
        self.parts.join(format!("{i}.part"))
    }
    fn end(&self, i: u64) -> u64 {
        ((i + 1) * self.block).min(self.size) - 1
    }
    fn ready(&self, i: u64) -> bool {
        let name = format!("{i}.part");
        existing_child(self.parts, OsStr::new(&name))
            .and_then(fs::metadata)
            .is_ok_and(|m| m.is_file() && m.len() == self.end(i) + 1 - i * self.block)
    }

    // 网络区间可以合并，缓存块的编号和大小始终不变。重试从首个未落盘块继续。
    fn fetch(
        &self,
        cursor: &mut u64,
        last: u64,
        adaptive: bool,
        progress: &FileProgress,
    ) -> io::Result<Part> {
        super::task::block_on(async {
            let start = *cursor * self.block;
            let end = self.end(last);
            let response = super::task::send(
                self.client
                    .get(self.url)
                    .header(ACCEPT_ENCODING, "identity")
                    .header(RANGE, format!("bytes={start}-{end}")),
            )
            .await?;
            match response.status() {
                StatusCode::OK => return Ok(Part::Whole(response)),
                StatusCode::RANGE_NOT_SATISFIABLE | StatusCode::NOT_IMPLEMENTED => {
                    return Ok(Part::Unsupported);
                }
                _ => {}
            }
            let mut response = super::control::check(self.url, response)?;
            let expected = format!("bytes {start}-{end}/{}", self.size);
            if response.status() != StatusCode::PARTIAL_CONTENT
                || response
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    != Some(expected.as_str())
            {
                return Ok(Part::Unsupported);
            }
            let started = Instant::now();
            let mut reader = super::task::ResponseReader::new(&mut response);
            while *cursor <= last {
                let len = self.end(*cursor) + 1 - *cursor * self.block;
                // 分离文件句柄和临时路径，让进度回退保护持续到分片保存成功。
                let (mut file, path) = NamedTempFile::new_in(self.parts)?.into_parts();
                let limit = len + u64::from(*cursor == last);
                let mut writer = progress.writer(&mut file);
                let received = reader.copy_to(&mut writer, limit).await?;
                if received < len {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "分段传输中断。",
                    ));
                }
                if received > len {
                    return Ok(Part::Unsupported);
                }
                path.persist(self.path(*cursor)).map_err(|e| e.error)?;
                writer.commit();
                *cursor += 1;
                // 只测正文，避免将 DNS、握手或服务端首字节等待误判为低带宽。
                if adaptive
                    && *cursor * self.block - start >= BLOCK
                    && last.saturating_sub(*cursor) >= 2
                    && slow(*cursor * self.block - start, started.elapsed())
                {
                    break;
                }
            }
            Ok(Part::Ready)
        })
    }

    fn clear(&self, count: u64) {
        for i in 0..count {
            let _ = fs::remove_file(self.path(i));
        }
    }

    fn fetch_batch(
        &self,
        batch: &[(u64, u64)],
        progress: &FileProgress,
    ) -> io::Result<(Part, u64, usize)> {
        thread::scope(|scope| {
            let mut jobs = Vec::new();
            for &(first, last) in batch.iter().skip(1) {
                let Some(permit) = Permit::acquire() else {
                    break;
                };
                if let Ok(job) = thread::Builder::new().spawn_scoped(
                    scope,
                    super::task::inherit(move || {
                        let _permit = permit;
                        let mut cursor = first;
                        retry(self.url, || {
                            self.fetch(&mut cursor, last, false, progress)
                                .map(|p| matches!(p, Part::Ready))
                        })
                    }),
                ) {
                    jobs.push((last, job));
                } else {
                    break;
                }
            }
            let (first, last) = batch[0];
            let mut cursor = first;
            let mut result = retry(self.url, || {
                self.fetch(&mut cursor, last, batch.len() == 1, progress)
            });
            let lanes = jobs.len() + 1;
            for (end, job) in jobs {
                let joined = job
                    .join()
                    .unwrap_or_else(|_| Err(io::Error::other("分段下载线程异常退出。")));
                if matches!(result, Ok(Part::Ready)) {
                    result = joined.map(|ok| if ok { Part::Ready } else { Part::Unsupported });
                }
                cursor = end + 1;
            }
            result.map(|result| (result, cursor, lanes))
        })
    }

    fn transfer(
        &self,
        directory: &Path,
        integrity: &FileIntegrity<'_>,
        mut plan: Plan,
    ) -> io::Result<Option<NamedTempFile>> {
        let count = self.size.div_ceil(self.block);
        let missing: Vec<_> = (0..count).filter(|&i| !self.ready(i)).collect();
        let progress = FileProgress::new(Some(self.size));
        progress.add(
            self.size
                - missing
                    .iter()
                    .map(|&i| self.end(i) + 1 - i * self.block)
                    .sum::<u64>(),
        );
        let started = Instant::now();
        let mut pending = missing.as_slice();
        while !pending.is_empty() {
            let batch = plan.batch(pending);
            let before = Instant::now();
            let (outcome, cursor, lanes) = self.fetch_batch(&batch, &progress)?;
            let completed = pending.partition_point(|i| *i < cursor);
            pending = &pending[completed..];
            match outcome {
                Part::Whole(response) => {
                    // 所有分段线程退出后才切换到整包，避免两种进度重叠。
                    drop(progress);
                    let mut first = Some(response);
                    let result = retry(self.url, || {
                        let response = match first.take() {
                            Some(response) => response,
                            None => super::whole_response(self.client, self.url)?,
                        };
                        store_response(response, directory, integrity)
                    })?;
                    super::mirrors::record(self.url, self.size, started.elapsed());
                    self.clear(count);
                    return Ok(Some(result));
                }
                Part::Unsupported => {
                    self.clear(count);
                    return Ok(None);
                }
                Part::Ready => {}
            }
            if !pending.is_empty() {
                // 用每条连接的速度判断是否回到单连接，避免总吞吐量上涨后立即降回一路。
                let bytes = completed as u64 * self.block / lanes as u64;
                let cut = pending[0] <= batch[0].1;
                plan = plan.next(cut, bytes, before.elapsed());
            }
        }
        let mut output = NamedTempFile::new_in(directory)?;
        for i in 0..count {
            let path = existing_child(self.parts, OsStr::new(&format!("{i}.part")))?;
            io::copy(
                &mut File::open(path)?.take(self.block),
                output.as_file_mut(),
            )?;
        }
        match verify_file(output.path(), integrity) {
            Ok(()) => {
                progress.finish(self.size);
                if missing.len() as u64 == count {
                    super::mirrors::record(self.url, self.size, started.elapsed());
                }
                self.clear(count);
                Ok(Some(output))
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                self.clear(count);
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests;
