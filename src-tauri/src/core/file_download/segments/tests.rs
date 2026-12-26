use super::super::task;
use super::*;
use sha1::{Digest, Sha1};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    time::Duration,
};

const TRUNCATED: u16 = 1000;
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
                if mode == TRUNCATED && start == 0 {
                    write!(stream,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{end}/11\r\nContent-Length: 11\r\nConnection: close\r\n\r\nabcde").unwrap();
                    continue;
                }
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
    transfer_with_plan(
        dir,
        url,
        Plan {
            lanes: 4,
            blocks: 1,
        },
    )
}
fn transfer_with_plan(dir: &Path, url: &str, plan: Plan) -> io::Result<Option<NamedTempFile>> {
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
    .transfer(dir, &integrity, plan)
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
    let output = transfer_with_plan(dir.path(), &url, Plan::FAST)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(output.path()).unwrap(), DATA);
    assert_eq!(job.join().unwrap(), [0]);
    let (url, job) = server(1, 400);
    assert!(
        transfer_with_plan(dir.path(), &url, Plan::FAST)
            .unwrap()
            .is_none()
    );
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
    let _orphan = NamedTempFile::new_in(&parts)
        .unwrap()
        .into_temp_path()
        .keep()
        .unwrap();
    for (i, bytes) in data.chunks(BLOCK as usize).enumerate() {
        fs::write(parts.join(format!("{i}.part")), bytes).unwrap();
    }
    let file = stage_at(
        &super::super::test_client(Duration::from_secs(5)),
        "invalid",
        &root,
        &integrity,
        Some(&root),
    )
    .unwrap()
    .unwrap();
    assert_eq!(fs::read(file.path()).unwrap(), data);
    assert!(!parts.exists());
}

#[test]
fn coalesces_only_adjacent_missing_parts() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("2.part"), b"ghi").unwrap();
    let (url, job) = server(2, 206);
    let output = transfer_with_plan(dir.path(), &url, Plan::FAST)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(output.path()).unwrap(), DATA);
    assert_eq!(job.join().unwrap(), [0, 9]);
}

#[test]
fn increases_concurrency_gradually_and_returns_to_streaming() {
    let mut plan = Plan::FAST;
    let second = Duration::from_secs(1);
    assert_eq!(plan.batch(&(0..20).collect::<Vec<_>>()), [(0, 15)]);
    for expected in [2, 3, 4, 4] {
        plan = plan.next(false, BLOCK, second);
        assert_eq!((plan.lanes, plan.blocks), (expected, 1));
    }
    plan = plan.next(false, 3 * BLOCK, second);
    assert_eq!(plan.blocks, 2);
    plan = plan.next(false, 6 * BLOCK, second);
    assert_eq!((plan.lanes, plan.blocks), (1, 16));
    assert_eq!(plan.next(true, 6 * BLOCK, second).lanes, 2);
}

#[test]
fn disconnect_then_resume_in_fresh_process() {
    const CHILD: &str = "MCUGL_RESUME_TEST_DIR";
    const ID: &str = "test-restart-progress";
    task::bind_meter(ID.into());
    if let Some(root) = std::env::var_os(CHILD) {
        // 第一个响应只发出一个完整块和下一个块的一部分，随后关闭监听端口。
        let (url, job) = server(1, TRUNCATED);
        assert!(transfer_with_plan(Path::new(&root), &url, Plan::FAST).is_err());
        assert_eq!(job.join().unwrap(), [0]);
        assert_eq!(task::sample_transfer(ID).unwrap().0, 0);
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "core::file_download::segments::tests::disconnect_then_resume_in_fresh_process",
        ])
        .env(CHILD, dir.path())
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(fs::read(dir.path().join("0.part")).unwrap(), b"abc");
    assert!(!dir.path().join("1.part").exists());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/resume", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let headers: Vec<_> = BufReader::new(&stream)
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect();
        assert!(
            headers
                .iter()
                .any(|line| line.eq_ignore_ascii_case("range: bytes=3-10"))
        );
        assert_eq!(task::sample_transfer(ID).unwrap().0, 3);
        write!(stream,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-10/11\r\nContent-Length: 8\r\nConnection: close\r\n\r\ndefghijk").unwrap();
    });
    let file = transfer_with_plan(dir.path(), &url, Plan::FAST)
        .unwrap()
        .unwrap();
    server.join().unwrap();
    assert_eq!(fs::read(file.path()).unwrap(), DATA);
    assert_eq!(task::sample_transfer(ID).unwrap().0, 11);
}

#[test]
fn failed_part_persist_rolls_back_before_retry() {
    const ID: &str = "test-failed-part-persist";
    task::bind_meter(ID.into());
    let dir = tempfile::tempdir().unwrap();
    let (url, job) = server(2, 206);
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let transfer = Transfer {
        client: &client,
        url: &url,
        parts: dir.path(),
        size: DATA.len() as u64,
        block: 3,
    };
    // 用同名目录阻止第二块重命名，不依赖平台权限或磁盘空间。
    fs::create_dir(transfer.path(1)).unwrap();
    let progress = FileProgress::new(Some(transfer.size));
    let mut cursor = 0;
    assert!(transfer.fetch(&mut cursor, 1, false, &progress).is_err());
    assert_eq!(cursor, 1);
    assert_eq!(fs::read(transfer.path(0)).unwrap(), b"abc");
    assert_eq!(task::sample_transfer(ID).unwrap().0, 3);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);

    fs::remove_dir(transfer.path(1)).unwrap();
    assert!(matches!(
        transfer.fetch(&mut cursor, 1, false, &progress).unwrap(),
        Part::Ready
    ));
    assert_eq!(job.join().unwrap(), [0, 3]);
    assert_eq!(cursor, 2);
    assert_eq!(fs::read(transfer.path(1)).unwrap(), b"def");
    assert_eq!(task::sample_transfer(ID).unwrap().0, 6);
}

#[test]
fn interrupted_stream_retries_only_from_last_complete_block() {
    task::bind_meter("test-truncated".into());
    let dir = tempfile::tempdir().unwrap();
    let (url, job) = server(2, TRUNCATED);
    let output = transfer_with_plan(dir.path(), &url, Plan::FAST)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(output.path()).unwrap(), DATA);
    assert_eq!(job.join().unwrap(), [0, 3]);
    assert_eq!(task::sample_transfer("test-truncated").unwrap().0, 11);
}

// 手动联网回归，使用 Mojang 1.21.4 版本清单中的固定大小与摘要。
#[test]
#[ignore = "下载约 200 MiB，需访问 Mojang 与 BMCLAPI"]
fn live_adaptive_downloads() {
    task::bind_meter("test-live".into());
    let mut completed = 0;
    use super::super::{download_once, mirrors};
    use std::time::Instant;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().canonicalize().unwrap();
    let client = super::super::DownloadClient::minecraft().unwrap();
    for (name, url, size, sha1) in [
        (
            "client",
            "https://piston-data.mojang.com/v1/objects/a7e5a6024bfd3cd614625aa05629adf760020304/client.jar",
            28335587,
            "a7e5a6024bfd3cd614625aa05629adf760020304",
        ),
        (
            "fastutil",
            "https://libraries.minecraft.net/it/unimi/dsi/fastutil/8.5.15/fastutil-8.5.15.jar",
            23730770,
            "1e885b40c9563ab0d3899b871fd0b30e958705dc",
        ),
    ] {
        let integrity = FileIntegrity {
            size: Some(size),
            sha1,
        };
        let mirror = mirrors::alternate(url).unwrap();
        let order = if std::env::var_os("MCUGL_REVERSE_TEST").is_some() {
            ["adaptive", "single"]
        } else {
            ["single", "adaptive"]
        };
        let extra = std::env::var_os("MCUGL_TIMING_ONLY")
            .is_none()
            .then_some(["mirror", "resume"]);
        for mode in order.into_iter().chain(extra.into_iter().flatten()) {
            let mut skip = 0;
            if mode == "resume" {
                let cache = cache_dir(&dir, "download-parts").unwrap();
                let parts = cache_dir(&cache, &format!("{sha1}-{size}")).unwrap();
                let t = Transfer {
                    client: client.asynchronous(),
                    url,
                    parts: &parts,
                    size,
                    block: BLOCK,
                };
                let mut cursor = 0;
                assert!(matches!(
                    t.fetch(&mut cursor, 3, false, &FileProgress::new(Some(size)))
                        .unwrap(),
                    Part::Ready
                ));
                skip = cursor * BLOCK;
                assert_eq!(skip, 4 * BLOCK);
            }
            let start = Instant::now();
            let source = if mode == "mirror" {
                mirror.as_str()
            } else {
                url
            };
            let mut used_mirror = false;
            let file = if mode == "single" {
                download_once(&client, source, &dir, &integrity).unwrap()
            } else if mode == "mirror" {
                mirrors::with_fallback(source, |candidate| {
                    used_mirror = candidate == mirror;
                    println!("尝试下载 {candidate}");
                    match stage_at(&client, candidate, &dir, &integrity, Some(&dir))? {
                        Some(f) => Ok(f),
                        None => download_once(&client, candidate, &dir, &integrity),
                    }
                })
                .unwrap()
            } else {
                stage_at(&client, source, &dir, &integrity, Some(&dir))
                    .unwrap()
                    .unwrap()
            };
            let seconds = start.elapsed().as_secs_f64();
            let mode = if mode == "mirror" && !used_mirror {
                "official-fallback"
            } else {
                mode
            };
            verify_file(file.path(), &integrity).unwrap();
            completed += size;
            assert_eq!(task::sample_transfer("test-live").unwrap().0, completed);
            println!(
                "{name} {mode} {seconds:.3}s {:.2} MiB/s",
                (size - skip) as f64 / 1048576.0 / seconds
            );
        }
    }
}

mod weak_network;

#[test]
fn cleanup_leaves_unrelated_files_and_completed_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let parts = dir.path().canonicalize().unwrap();
    for name in ["0.part", ".tmpnotes.txt", "other"] {
        fs::write(parts.join(name), DATA).unwrap();
    }
    clear_interrupted_writes(&parts);
    assert_eq!(fs::read_dir(parts).unwrap().count(), 3);
}
