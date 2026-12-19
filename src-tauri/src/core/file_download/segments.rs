//! 大文件按校验值复用已完成的分段。只缓存完整分段，不持久化 URL。
use super::{FileIntegrity, retry, store_response, verify_file};
use crate::core::paths::existing_child;
use reqwest::{
    StatusCode,
    blocking::{Client, Response},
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
    client: &Client,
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
    client: &Client,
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
    let result = Transfer {
        client,
        url,
        parts: &parts,
        size,
        block: BLOCK,
    }
    .transfer(directory, integrity);
    let _ = fs::remove_dir(&parts);
    result
}

struct Transfer<'a> {
    client: &'a Client,
    url: &'a str,
    parts: &'a Path,
    size: u64,
    block: u64,
}

enum Part {
    Ready,
    Whole(Response),
    Unsupported,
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

    fn fetch(&self, i: u64) -> io::Result<Part> {
        let start = i * self.block;
        let end = self.end(i);
        let response = self
            .client
            .get(self.url)
            .header(ACCEPT_ENCODING, "identity")
            .header(RANGE, format!("bytes={start}-{end}"))
            .send()
            .map_err(io::Error::other)?;
        match response.status() {
            StatusCode::OK => return Ok(Part::Whole(response)),
            StatusCode::RANGE_NOT_SATISFIABLE | StatusCode::NOT_IMPLEMENTED => {
                return Ok(Part::Unsupported);
            }
            _ => {}
        }
        let response = response.error_for_status().map_err(io::Error::other)?;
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
        let len = end - start + 1;
        let mut tmp = NamedTempFile::new_in(self.parts)?;
        let received = io::copy(&mut response.take(len + 1), tmp.as_file_mut())?;
        if received < len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "分段传输中断。",
            ));
        }
        if received > len {
            return Ok(Part::Unsupported);
        }
        tmp.persist(self.path(i)).map_err(|e| e.error)?;
        Ok(Part::Ready)
    }

    fn clear(&self, count: u64) {
        for i in 0..count {
            let _ = fs::remove_file(self.path(i));
        }
    }

    fn transfer(
        &self,
        directory: &Path,
        integrity: &FileIntegrity<'_>,
    ) -> io::Result<Option<NamedTempFile>> {
        let count = self.size.div_ceil(self.block);
        let missing: Vec<_> = (0..count).filter(|&i| !self.ready(i)).collect();
        // 以首个缺失分段探测 Range。服务器直接返回 200 时复用整个响应。
        if let Some((&first, remaining)) = missing.split_first() {
            match retry(|| self.fetch(first))? {
                Part::Whole(response) => {
                    let mut whole = Some(response);
                    let result = retry(|| match whole.take() {
                        Some(body) => store_response(body, directory, integrity),
                        None => super::download_once(self.client, self.url, directory, integrity),
                    })?;
                    self.clear(count);
                    return Ok(Some(result));
                }
                Part::Unsupported => {
                    self.clear(count);
                    return Ok(None);
                }
                Part::Ready => {}
            }
            let next = AtomicUsize::new(0);
            let worker = || -> io::Result<bool> {
                while let Some(&i) = remaining.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = retry(|| self.fetch(i));
                    if !matches!(result, Ok(Part::Ready)) {
                        next.store(remaining.len(), Ordering::Relaxed);
                        return result.map(|_| false);
                    }
                }
                Ok(true)
            };
            let supported = thread::scope(|scope| -> io::Result<bool> {
                let mut jobs = Vec::new();
                for _ in 1..remaining.len().min(4) {
                    let Some(permit) = Permit::acquire() else {
                        break;
                    };
                    if let Ok(job) = thread::Builder::new().spawn_scoped(scope, move || {
                        let _permit = permit;
                        worker()
                    }) {
                        jobs.push(job)
                    }
                }
                let mut result = worker();
                for job in jobs {
                    let joined = job
                        .join()
                        .unwrap_or_else(|_| Err(io::Error::other("分段下载线程异常退出。")));
                    result = result.and_then(|ok| joined.map(|other| ok && other));
                }
                result
            })?;
            if !supported {
                self.clear(count);
                return Ok(None);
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
