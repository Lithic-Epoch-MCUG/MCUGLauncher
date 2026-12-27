//! 通用文件下载、校验与落盘。请在后台线程调用。

use std::{
    fs::{self, File},
    io,
    ops::Deref,
    path::Path,
    time::Duration,
};

use reqwest::{Client, blocking::Client as BlockingClient};
use sha1::{Digest, Sha1};
use tempfile::NamedTempFile;

mod control;
mod mirrors;
mod segments;
pub(crate) mod task;
#[cfg(test)]
mod weak_network;
pub(crate) use segments::init_cache;

pub struct DownloadClient {
    blocking: BlockingClient,
    asynchronous: Client,
}

impl DownloadClient {
    /// 限制连接和连续无数据的等待时间，保留各调用方原有的总超时和重定向策略。
    pub(crate) fn builder() -> reqwest::ClientBuilder {
        Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(20))
    }

    pub(crate) fn minecraft() -> Result<Self, reqwest::Error> {
        const USER_AGENT: &str = concat!("MCUGLauncher/", env!("CARGO_PKG_VERSION"));
        let timeout = Duration::from_secs(90);
        let blocking = BlockingClient::builder()
            .timeout(timeout)
            .user_agent(USER_AGENT)
            .build()?;
        let asynchronous = Self::builder()
            .timeout(timeout)
            .user_agent(USER_AGENT)
            .build()?;
        Ok(Self::new(blocking, asynchronous))
    }

    pub fn new(blocking: BlockingClient, asynchronous: Client) -> Self {
        Self {
            blocking,
            asynchronous,
        }
    }

    pub(crate) fn asynchronous(&self) -> &Client {
        &self.asynchronous
    }
}

impl Deref for DownloadClient {
    type Target = BlockingClient;

    fn deref(&self) -> &Self::Target {
        &self.blocking
    }
}

#[cfg(test)]
pub(crate) fn test_client(timeout: Duration) -> DownloadClient {
    let blocking = BlockingClient::builder()
        .no_proxy()
        .timeout(timeout)
        .build()
        .unwrap();
    let asynchronous = DownloadClient::builder()
        .no_proxy()
        .timeout(timeout)
        .build()
        .unwrap();
    DownloadClient::new(blocking, asynchronous)
}

pub(crate) fn wake_waiters() {
    control::wake_waiters();
}

/// 来自下载清单的文件大小和 SHA-1。
pub struct FileIntegrity<'a> {
    pub size: Option<u64>,
    pub sha1: &'a str,
}

pub fn verify_file(path: &Path, integrity: &FileIntegrity<'_>) -> io::Result<()> {
    verify_open_file(&mut File::open(path)?, integrity)
}

pub(crate) fn verify_open_file(file: &mut File, integrity: &FileIntegrity<'_>) -> io::Result<()> {
    if let Some(size) = integrity.size {
        let actual_size = file.metadata()?.len();
        if actual_size != size {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("文件大小不符，预期 {size} 字节，实际 {actual_size} 字节。"),
            ));
        }
    }

    let mut hash = Sha1::new();
    io::copy(file, &mut hash)?;
    if !integrity
        .sha1
        .eq_ignore_ascii_case(&format!("{:x}", hash.finalize()))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "文件 SHA-1 校验失败。",
        ));
    }
    Ok(())
}

/// 复用通过校验的目标文件，否则下载到同目录临时文件，校验通过后再替换。
pub fn download_file(
    client: &DownloadClient,
    url: &str,
    destination: &Path,
    integrity: &FileIntegrity<'_>,
) -> io::Result<()> {
    validate_integrity(integrity)?;
    match verify_file(destination, integrity) {
        Ok(()) => {
            task::FileProgress::new(integrity.size).finish(fs::metadata(destination)?.len());
            return Ok(());
        }
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ) => {}
        Err(error) => return Err(error),
    }

    let directory = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    stage_file(client, url, directory, integrity)?
        .persist(destination)
        .map_err(|error| error.error)?;
    Ok(())
}

fn validate_integrity(integrity: &FileIntegrity<'_>) -> io::Result<()> {
    if integrity.sha1.len() != 40 || !integrity.sha1.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "无效的 SHA-1 校验值。",
        ));
    }
    Ok(())
}

/// 下载并校验临时文件，由调用方决定何时发布。
pub fn stage_file(
    client: &DownloadClient,
    url: &str,
    directory: &Path,
    integrity: &FileIntegrity<'_>,
) -> io::Result<NamedTempFile> {
    validate_integrity(integrity)?;
    fs::create_dir_all(directory)?;
    mirrors::with_fallback(url, |url| {
        if let Some(file) = segments::stage(client, url, directory, integrity)? {
            return Ok(file);
        }

        let start = std::time::Instant::now();
        let file = retry(url, || download_once(client, url, directory, integrity))?;
        if let Some(size) = integrity.size {
            mirrors::record(url, size, start.elapsed());
        }
        Ok(file)
    })
}

fn retry<T>(url: &str, mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut delays = [250, 1000].into_iter();
    loop {
        task::wait()?;
        let error = match control::request(url, || {
            task::check()?;
            operation()
        }) {
            Err(e) if task::paused(&e) => continue,
            Ok(value) => return Ok(value),
            Err(e) => e,
        };
        let cooldown = control::remaining(url);
        if !(download_can_retry(&error)
            || (error.kind() == io::ErrorKind::WouldBlock && cooldown.is_some()))
        {
            return Err(error);
        }
        // 已经等到超时且有可用镜像时，立即交给外层切源。
        let timed_out = error.kind() == io::ErrorKind::TimedOut
            || error
                .get_ref()
                .and_then(|e| e.downcast_ref::<reqwest::Error>())
                .is_some_and(reqwest::Error::is_timeout);
        if timed_out
            && mirrors::alternate(url).is_some_and(|other| control::remaining(&other).is_none())
        {
            return Err(error);
        }
        let Some(delay) = delays.next() else {
            return Err(error);
        };
        // 有镜像时交给外层切源。单源仅等待短冷却，避免任务线程长期不可取消。
        if let Some(wait) = cooldown {
            if mirrors::alternate(url).is_some() || wait > Duration::from_secs(10) {
                return Err(error);
            }
            task::backoff(wait)?;
        } else {
            task::backoff(Duration::from_millis(delay))?;
        }
    }
}

fn download_can_retry(error: &io::Error) -> bool {
    if matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::TimedOut | io::ErrorKind::ConnectionReset
    ) {
        return true;
    }
    let mut cause = error.get_ref().map(|cause| cause as &dyn std::error::Error);
    while let Some(inner) = cause {
        if inner
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|request| {
                request.is_timeout()
                    || request.is_connect()
                    || request.is_request()
                    || request.is_body()
                    || request.status().is_some_and(|status| {
                        status.is_server_error() || matches!(status.as_u16(), 408 | 429)
                    })
            })
            || inner.downcast_ref::<io::Error>().is_some_and(|io| {
                matches!(
                    io.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::ConnectionReset
                )
            })
        {
            return true;
        }
        // A generic outer HTTP error can wrap retryable body truncation.
        cause = inner.source();
    }
    false
}

/// 少量无独立摘要的官方索引也使用下载队列、重试和任务取消。
pub(crate) fn download_index(client: &DownloadClient, url: &str) -> io::Result<Vec<u8>> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    retry(url, || {
        let response = task::block_on(task::send(client.asynchronous().get(url)))?;
        let mut response = control::check(url, response)?;
        let mut bytes = Vec::new();
        if task::block_on(task::copy_response(&mut response, &mut bytes, LIMIT + 1))? > LIMIT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "下载索引超过大小限制。",
            ));
        }
        Ok(bytes)
    })
}

fn download_once(
    client: &DownloadClient,
    url: &str,
    directory: &Path,
    integrity: &FileIntegrity<'_>,
) -> io::Result<NamedTempFile> {
    store_response(
        whole_response(client.asynchronous(), url)?,
        directory,
        integrity,
    )
}

fn whole_response(client: &Client, url: &str) -> io::Result<reqwest::Response> {
    let response = task::block_on(task::send(client.get(url)))?;
    control::check(url, response)
}

fn store_response(
    mut response: reqwest::Response,
    directory: &Path,
    integrity: &FileIntegrity<'_>,
) -> io::Result<NamedTempFile> {
    if response.status() != reqwest::StatusCode::OK {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "服务器未返回完整文件。",
        ));
    }
    let mut temporary = NamedTempFile::new_in(directory)?;
    let progress = task::FileProgress::new(integrity.size);
    let mut writer = progress.writer(temporary.as_file_mut());
    let size = task::block_on(task::copy_response(
        &mut response,
        &mut writer,
        integrity.size.unwrap_or(u64::MAX).saturating_add(1),
    ))?;
    writer.commit();
    verify_file(temporary.path(), integrity)?;
    progress.finish(size);
    Ok(temporary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_switches_to_available_mirror_without_repeating_primary() {
        let primary = "https://resources.download.minecraft.net/42/sample";
        let mut attempts = Vec::new();
        mirrors::with_fallback(primary, |url| {
            retry(url, || {
                attempts.push(url.to_owned());
                if url == primary {
                    Err(io::ErrorKind::TimedOut.into())
                } else {
                    Ok(())
                }
            })
        })
        .unwrap();
        assert_eq!(
            attempts,
            [primary, "https://bmclapi2.bangbang93.com/assets/42/sample"]
        );
    }

    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread,
        time::Duration,
    };

    #[test]
    fn replaces_existing_file_only_after_verification() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("client.jar");
        fs::write(&destination, b"old").unwrap();
        let integrity = FileIntegrity {
            size: Some(3),
            sha1: "a9993e364706816aba3e25717850c26c9cd0d89d",
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for (status, body) in [
                ("200 OK", b"bad"),
                ("503 Service Unavailable", b"err"),
                ("200 OK", b"abc"),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.extend(byte);
                }
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: 3\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
                stream.write_all(body).unwrap();
            }
        });
        let client = test_client(Duration::from_secs(5));

        let error = download_file(&client, &url, &destination, &integrity).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&destination).unwrap(), b"old");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);

        download_file(&client, &url, &destination, &integrity).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"abc");
        server.join().unwrap();
        download_file(&client, "unused", &destination, &integrity).unwrap();
    }

    #[test]
    fn pause_discards_partial_response_before_resuming() {
        const ID: &str = "test-pause-progress";
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let paused = Arc::new(AtomicBool::new(false));
        let probe = paused.clone();
        let worker = thread::spawn(move || {
            task::bind_meter(ID.into());
            task::bind(move || {
                if probe.load(Ordering::Acquire) {
                    task::State::Paused
                } else {
                    task::State::Running
                }
            });
            let dir = tempfile::tempdir().unwrap();
            let client = test_client(Duration::from_secs(6));
            let integrity = FileIntegrity {
                size: Some(3),
                sha1: "a9993e364706816aba3e25717850c26c9cd0d89d",
            };
            let file = stage_file(&client, &url, dir.path(), &integrity).unwrap();
            assert_eq!(fs::read(file.path()).unwrap(), b"abc");
        });
        let reply = |body: &str| {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.extend(byte);
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n{body}"
            )
            .unwrap();
            stream
        };
        let wait_for = |expected| {
            let start = std::time::Instant::now();
            while task::sample_transfer(ID).unwrap().0 != expected {
                assert!(start.elapsed() < Duration::from_secs(3));
                thread::sleep(Duration::from_millis(10));
            }
        };
        let first = reply("ab");
        wait_for(2);
        paused.store(true, Ordering::Release);
        wait_for(0);
        drop(first);
        paused.store(false, Ordering::Release);
        drop(reply("abc"));
        worker.join().unwrap();
        assert_eq!(task::sample_transfer(ID).unwrap().0, 3);
    }

    #[test]
    fn cancellation_interrupts_stalled_headers_and_body() {
        for stall_body in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/", listener.local_addr().unwrap());
            let (request_seen, waiting) = mpsc::channel();
            let (release, hold_open) = mpsc::channel();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.extend(byte);
                }
                if stall_body {
                    stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\na")
                        .unwrap();
                }
                request_seen.send(()).unwrap();
                let _ = hold_open.recv_timeout(Duration::from_secs(5));
            });
            let cancel = Arc::new(AtomicBool::new(false));
            let probe = cancel.clone();
            let path = dir.path().to_owned();
            let (done, result) = mpsc::channel();
            let worker = thread::spawn(move || {
                task::bind_meter("test-cancel-progress".into());
                task::bind(move || {
                    if probe.load(Ordering::Acquire) {
                        task::State::Cancelled
                    } else {
                        task::State::Running
                    }
                });
                let client = test_client(Duration::from_secs(5));
                let integrity = FileIntegrity {
                    size: Some(3),
                    sha1: "a9993e364706816aba3e25717850c26c9cd0d89d",
                };
                let _ = done.send(stage_file(&client, &url, &path, &integrity));
            });
            waiting.recv_timeout(Duration::from_secs(3)).unwrap();
            // Give the client time to start waiting for the remainder.
            thread::sleep(Duration::from_millis(100));
            cancel.store(true, Ordering::Release);
            let outcome = result.recv_timeout(Duration::from_secs(1));
            release.send(()).unwrap();
            server.join().unwrap();
            worker.join().unwrap();
            assert_eq!(task::sample_transfer("test-cancel-progress").unwrap().0, 0);
            assert_eq!(
                outcome
                    .expect("cancel must not wait for the network timeout")
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::Interrupted
            );
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }
    }
}
