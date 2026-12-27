//! 只使用本机 HTTP 服务模拟断流、延迟与坏文件。调度器使用真实的候选源映射。
use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

fn serve(body: &'static [u8], delay: Duration) -> io::Result<String> {
    let server = TcpListener::bind("127.0.0.1:0")?;
    let addr = server.local_addr()?;
    thread::spawn(move || {
        if let Ok((mut socket, _)) = server.accept() {
            let mut buf = [0; 2048];
            if socket.read(&mut buf).unwrap_or_default() == 0 {
                return;
            }
            let _ = socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n");
            thread::sleep(delay);
            let _ = socket.write_all(body);
        }
    });
    Ok(format!("http://{addr}/file"))
}

#[test]
fn slow_corrupt_and_truncated_responses_switch_to_verified_mirror() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let client = test_client(Duration::from_millis(500));
    let primary = "https://edge.forgecdn.net/files/123/456/test.jar";
    let mirror = mirrors::alternate(primary).unwrap();
    let integrity = FileIntegrity {
        size: Some(3),
        sha1: "a9993e364706816aba3e25717850c26c9cd0d89d",
    };
    for (body, delay) in [(b"abc".as_slice(), 900), (b"bad", 0), (b"a", 0)] {
        let mut attempts = vec![];
        let file = mirrors::with_fallback(primary, |source| {
            retry(source, || {
                attempts.push(source.to_owned());
                let url = if source == primary {
                    serve(body, Duration::from_millis(delay))?
                } else {
                    serve(b"abc", Duration::ZERO)?
                };
                download_once(&client, &url, dir.path(), &integrity)
            })
        })?;
        assert_eq!(std::fs::read(file.path())?, b"abc");
        assert_eq!(attempts.last(), Some(&mirror));
        if delay > 0 {
            assert_eq!(attempts.len(), 2);
        }
        drop(file);
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
    }
    Ok(())
}
