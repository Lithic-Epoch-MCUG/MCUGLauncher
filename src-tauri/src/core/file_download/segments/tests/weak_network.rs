//! 回环限速测试，不修改系统网络或使用外部服务。
use super::*;
use std::{
    net::TcpStream,
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::Instant,
};

fn serve(
    mut stream: TcpStream,
    data: &[u8],
    fault: usize,
    shared: Option<&Mutex<Instant>>,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut range = None;
    for line in BufReader::new(&stream).lines() {
        let line = line?.to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("range: bytes=") {
            let (a, b) = value.split_once('-').unwrap();
            range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
        }
    }
    thread::sleep(Duration::from_millis(120));
    if fault == 1 {
        return write!(
            stream,
            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    }
    let content = if let Some((a, b)) = range {
        write!(
            stream,
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}\r\n",
            data.len()
        )?;
        &data[a..=b]
    } else {
        write!(stream, "HTTP/1.1 200 OK\r\n")?;
        data
    };
    write!(
        stream,
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        content.len()
    )?;
    for (i, chunk) in content.chunks(32768).enumerate() {
        if fault == 2 && i == 16 {
            break;
        }
        let tick = Duration::from_micros(31250);
        let wait = if let Some(shared) = shared {
            let mut next = shared.lock().unwrap();
            let now = Instant::now();
            *next = (*next).max(now) + tick;
            *next - now
        } else {
            tick
        };
        thread::sleep(wait);
        stream.write_all(chunk)?;
    }
    Ok(())
}

#[test]
#[ignore = "本地模拟每连接 1 MiB/s、120 ms 首包延迟、429 和中途断流"]
fn throttled_downloads() {
    task::bind_meter("test-throttled".into());
    let mut completed = 0;
    let data = Arc::new(vec![42u8; 20 * 1024 * 1024]);
    let sha1 = format!("{:x}", Sha1::digest(&*data));
    let integrity = FileIntegrity {
        size: Some(data.len() as u64),
        sha1: &sha1,
    };
    let client = crate::core::file_download::test_client(Duration::from_secs(45));
    for mode in ["single", "adaptive", "faults", "shared"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}/test");
        let stop = AtomicBool::new(false);
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let link = Mutex::new(Instant::now());
        let shared = (mode == "shared").then_some(&link);
        let attempts = AtomicUsize::new(0);
        thread::scope(|scope| {
            scope.spawn(|| {
                for stream in listener.incoming() {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let stream = stream.unwrap();
                    let n = attempts.fetch_add(1, Ordering::Relaxed) + 1;
                    let (active, peak, data) = (&active, &peak, &data);
                    scope.spawn(move || {
                        peak.fetch_max(
                            active.fetch_add(1, Ordering::Relaxed) + 1,
                            Ordering::Relaxed,
                        );
                        let _ = serve(stream, data, if mode == "faults" { n } else { 0 }, shared);
                        active.fetch_sub(1, Ordering::Relaxed);
                    });
                }
            });
            let start = Instant::now();
            let result = if mode == "single" {
                crate::core::file_download::download_once(&client, &url, &root, &integrity)
                    .map(Some)
            } else {
                stage_at(&client, &url, &root, &integrity, Some(&root))
            };
            stop.store(true, Ordering::Release);
            let _ = TcpStream::connect(addr);
            let elapsed = start.elapsed().as_secs_f64();
            println!(
                "{mode} {elapsed:.2}s {:.2} MiB/s attempts={} peak={}",
                20.0 / elapsed,
                attempts.load(Ordering::Relaxed),
                peak.load(Ordering::Relaxed)
            );
            let file = result.unwrap().unwrap();
            verify_file(file.path(), &integrity).unwrap();
            completed += data.len() as u64;
            assert_eq!(
                task::sample_transfer("test-throttled").unwrap().0,
                completed
            );
            if mode != "single" {
                assert!(peak.load(Ordering::Relaxed) >= 2);
            }
        });
    }
}
