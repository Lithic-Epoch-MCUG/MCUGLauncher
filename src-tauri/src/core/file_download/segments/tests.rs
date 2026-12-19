use super::*;
use sha1::{Digest, Sha1};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    time::Duration,
};

const DATA: &[u8] = b"abcdefghijk";

fn server(count: usize, mode: u16) -> (String, thread::JoinHandle<Vec<usize>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/test", listener.local_addr().unwrap());
    let job = thread::spawn(move || {
        let mut starts = Vec::new();
        for stream in listener.incoming().take(count) {
            let mut stream = stream.unwrap();
            let range = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|s| !s.is_empty())
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_owned)
                })
                .unwrap();
            let (a, b) = range.split_once('-').unwrap();
            let start: usize = a.parse().unwrap();
            let end: usize = b.parse().unwrap();
            starts.push(start);
            if mode == 200 {
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
                stream.write_all(DATA).unwrap();
            } else if mode == 403 && start != 0 {
                write!(
                    stream,
                    "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            } else {
                let total = if mode == 400 { 12 } else { 11 };
                write!(stream,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",end-start+1).unwrap();
                let _ = stream.write_all(&DATA[start..=end]);
            }
        }
        starts.sort();
        starts
    });
    (url, job)
}

fn transfer(dir: &Path, url: &str) -> io::Result<Option<NamedTempFile>> {
    let dir = &dir.canonicalize()?;
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let integrity = FileIntegrity {
        size: Some(11),
        sha1: &format!("{:x}", Sha1::digest(DATA)),
    };
    Transfer {
        client: &client,
        url,
        parts: dir,
        size: 11,
        block: 3,
    }
    .transfer(dir, &integrity)
}

#[test]
fn reassembles_out_of_order_with_short_tail() {
    let dir = tempfile::tempdir().unwrap();
    let (url, job) = server(4, 206);
    let output = transfer(dir.path(), &url).unwrap().unwrap();
    assert_eq!(fs::read(output.path()).unwrap(), DATA);
    assert_eq!(job.join().unwrap(), [0, 3, 6, 9]);
    assert!(!dir.path().join("0.part").exists());
}

#[test]
fn failed_transfer_retains_only_completed_parts_for_next_request() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("2.part"), b"ghi").unwrap();
    fs::write(dir.path().join("3.part"), b"jk").unwrap();
    let (url, job) = server(2, 403);
    assert!(transfer(dir.path(), &url).is_err());
    assert_eq!(job.join().unwrap(), [0, 3]);
    assert_eq!(fs::read(dir.path().join("0.part")).unwrap(), b"abc");
    fs::write(dir.path().join("1.part"), b"d").unwrap();
    let (url, job) = server(1, 206);
    let output = transfer(dir.path(), &url).unwrap().unwrap();
    assert_eq!(fs::read(output.path()).unwrap(), DATA);
    assert_eq!(job.join().unwrap(), [3]);
}

#[test]
fn handles_ignored_ranges_and_rejects_invalid_content_range() {
    let dir = tempfile::tempdir().unwrap();
    let (url, job) = server(1, 200);
    let output = transfer(dir.path(), &url).unwrap().unwrap();
    assert_eq!(fs::read(output.path()).unwrap(), DATA);
    assert_eq!(job.join().unwrap(), [0]);
    let (url, job) = server(1, 400);
    assert!(transfer(dir.path(), &url).unwrap().is_none());
    job.join().unwrap();
}

#[test]
fn corrupt_cached_block_forces_full_download() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("0.part"), b"bad").unwrap();
    let (url, job) = server(3, 206);
    assert!(transfer(dir.path(), &url).unwrap().is_none());
    assert_eq!(job.join().unwrap(), [3, 6, 9]);
    assert!(!dir.path().join("0.part").exists());
}

#[test]
fn resumes_complete_cache_at_threshold_without_network() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let data = vec![42u8; (4 * BLOCK) as usize];
    let hash = format!("{:x}", Sha1::digest(&data));
    let size = data.len() as u64;
    let integrity = FileIntegrity {
        size: Some(size),
        sha1: &hash,
    };
    let cache = cache_dir(&root, "download-parts").unwrap();
    let parts = cache_dir(&cache, &format!("{hash}-{size}")).unwrap();
    for (i, bytes) in data.chunks(BLOCK as usize).enumerate() {
        fs::write(parts.join(format!("{i}.part")), bytes).unwrap();
    }
    let file = stage_at(&Client::new(), "invalid", &root, &integrity, Some(&root))
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(file.path()).unwrap(), data);
    assert!(!parts.exists());
}
