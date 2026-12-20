//! 从 Mojang 安装启动器管理的 Java。调用方应在后台线程执行。

use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    io::Write,
    path::{Component, Path},
    time::Duration,
};

use serde::Deserialize;
use sha1::{Digest, Sha1};

use super::{
    file_download::{
        DownloadClient, FileIntegrity, download_file, download_index, task, verify_file,
    },
    java_runtime::{JavaRuntime, detect_java, java_major, managed_java_executable, native_arch},
    paths::{is_link, rename_noclobber},
    vanilla_download::{safe_component, transfer_files},
};

const RUNTIME_INDEX: &str = "https://piston-meta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";

#[derive(Deserialize)]
struct RuntimeRelease {
    manifest: Download,
    version: RuntimeVersion,
}

#[derive(Deserialize)]
struct RuntimeVersion {
    name: String,
    released: String,
}

#[derive(Deserialize)]
struct Download {
    url: String,
    size: u64,
    sha1: String,
}

impl Download {
    fn save(&self, client: &DownloadClient, path: &Path) -> io::Result<()> {
        download_file(
            client,
            &self.url,
            path,
            &FileIntegrity {
                size: Some(self.size),
                sha1: &self.sha1,
            },
        )
    }
}

#[derive(Deserialize)]
struct RuntimeManifest {
    files: BTreeMap<String, RuntimeEntry>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum RuntimeEntry {
    Directory,
    File {
        downloads: RuntimeDownloads,
        executable: bool,
    },
    Link {
        target: String,
    },
}

#[derive(Deserialize)]
struct RuntimeDownloads {
    raw: Download,
}

const RECEIPT: &str = ".mcugl-runtime";
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn lock_install(dir: &Path, major: u32) -> io::Result<fs::File> {
    fs::create_dir_all(dir)?;
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(format!(".mcug-java-{major}.lock")))?;
    loop {
        task::wait()?;
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(100)),
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// 只允许修复带本启动器安装记录的目录。缓存清单仅用于本地校验，下载地址重新从官方获取。
pub(super) fn managed(home: &Path) -> bool {
    home.join(RECEIPT).is_file()
}

fn read_manifest(home: &Path) -> io::Result<RuntimeManifest> {
    let bytes = fs::read(home.join(RECEIPT))?;
    let (digest, json) = bytes
        .split_at_checked(20)
        .ok_or_else(|| invalid("Java 安装记录不完整。"))?;
    if Sha1::digest(json)[..] != *digest {
        return Err(invalid("Java 安装记录校验失败。"));
    }
    serde_json::from_slice(json).map_err(io::Error::from)
}

pub(super) fn verify_home(home: &Path) -> io::Result<()> {
    let manifest = read_manifest(home)?;
    process_files(None, home, manifest.files, None)
}

/// 下载指定主版本的 Java，校验完成后安装到 `managed_dir/java-<major>`。
pub fn install_java(
    client: &DownloadClient,
    managed_dir: &Path,
    major: u32,
) -> io::Result<JavaRuntime> {
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux",
        ("linux", "x86") => "linux-i386",
        ("macos", "x86_64") => "mac-os",
        ("macos", "aarch64") => "mac-os-arm64",
        ("windows", "x86_64") => "windows-x64",
        ("windows", "x86") => "windows-x86",
        ("windows", "aarch64") => "windows-arm64",
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Mojang 未提供当前平台的 Java 运行时。",
            ));
        }
    };
    if major == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Java 主版本必须大于零。",
        ));
    }
    let destination = managed_dir.join(format!("java-{major}"));
    let _lock = lock_install(managed_dir, major)?;
    let repairing = destination.try_exists()?;
    if repairing {
        if is_link(&fs::symlink_metadata(&destination)?) || !managed(&destination) {
            return Err(invalid(
                "Java 目标目录已存在且不受启动器管理，已保留原文件。",
            ));
        }
        if verify_home(&destination).is_ok()
            && let Ok(runtime) = check_installed(&destination, major)
        {
            return Ok(runtime);
        }
    }
    task::wait()?;
    let index: HashMap<String, HashMap<String, Vec<RuntimeRelease>>> =
        serde_json::from_slice(&download_index(client, RUNTIME_INDEX)?)?;
    let release = index
        .get(platform)
        .into_iter()
        .flat_map(|components| components.iter())
        .filter(|(name, _)| !name.ends_with("-snapshot") && name.as_str() != "minecraft-java-exe")
        .flat_map(|(_, releases)| releases)
        .filter(|release| java_major(&release.version.name) == Some(major))
        .max_by_key(|release| (&release.version.released, &release.manifest.sha1))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("Mojang 未提供适合此平台的 Java {major}。"),
            )
        })?;

    let staging = tempfile::Builder::new()
        .prefix(".mcug-java-")
        .tempdir_in(managed_dir)?;
    let manifest_path = staging.path().join("manifest.json");
    release.manifest.save(client, &manifest_path)?;
    let bytes = fs::read(manifest_path)?;
    let manifest: RuntimeManifest = serde_json::from_slice(&bytes)?;
    let payload = staging.path().join("runtime");
    fs::create_dir_all(&payload)?;
    process_files(
        Some(client),
        &payload,
        manifest.files,
        repairing.then_some(destination.as_path()),
    )?;
    task::wait()?;
    check_installed(&payload, major)?;
    task::wait()?;
    let mut record = tempfile::NamedTempFile::new_in(&payload)?;
    record.write_all(&Sha1::digest(&bytes))?;
    record.write_all(&bytes)?;
    record.persist(payload.join(RECEIPT)).map_err(|e| e.error)?;
    verify_home(&payload)?;
    task::wait()?;
    activate_runtime(&payload, &destination, repairing, major)
}

/// 切换期间不响应取消。回滚失败时保留备份，避免临时目录析构时删除原运行时。
fn activate_runtime(
    payload: &Path,
    destination: &Path,
    repairing: bool,
    major: u32,
) -> io::Result<JavaRuntime> {
    let backup = if repairing {
        if is_link(&fs::symlink_metadata(destination)?) || !managed(destination) {
            return Err(invalid("Java 安装目录已变化，已停止修复。"));
        }
        let dir = tempfile::Builder::new()
            .prefix(".mcug-java-backup-")
            .tempdir_in(destination.parent().unwrap())?;
        rename_noclobber(destination, &dir.path().join("original"))?;
        Some(dir)
    } else {
        None
    };
    let result = rename_noclobber(payload, destination).and_then(|()| {
        check_installed(destination, major).inspect_err(|_| {
            let _ = rename_noclobber(destination, payload);
        })
    });
    if let Err(error) = &result
        && let Some(dir) = backup
        && let Err(rollback) = rename_noclobber(&dir.path().join("original"), destination)
    {
        return Err(io::Error::other(format!(
            "Java 切换失败：{error}，回滚失败：{rollback}，原目录保留在 {}",
            dir.keep().display()
        )));
    }
    result
}

/// 校验和修复使用相同的清单路径规则，禁止经过已存在的目录链接写入。
fn process_files(
    client: Option<&DownloadClient>,
    payload: &Path,
    files: BTreeMap<String, RuntimeEntry>,
    previous: Option<&Path>,
) -> io::Result<()> {
    let mut downloads = Vec::new();
    let mut links = Vec::new();
    if files.is_empty() || is_link(&fs::symlink_metadata(payload)?) {
        return Err(invalid("Java 清单或目录无效。"));
    }
    for (relative, entry) in files {
        if !relative.split('/').all(safe_component) {
            return Err(invalid("Java 文件清单包含无效路径。"));
        }
        let path = payload.join(&relative);
        let mut parent = path.parent().unwrap();
        while parent != payload {
            if let Ok(info) = fs::symlink_metadata(parent)
                && is_link(&info)
            {
                return Err(invalid("Java 文件目录包含链接。"));
            }
            parent = parent.parent().ok_or_else(|| invalid("Java 路径无效。"))?;
        }
        if let RuntimeEntry::Link { target } = entry {
            validate_link(payload, &path, &target)?;
            links.push((path, target));
            continue;
        }
        if let Ok(info) = fs::symlink_metadata(&path)
            && is_link(&info)
        {
            return Err(invalid("Java 文件不能替换链接。"));
        }
        match entry {
            RuntimeEntry::Directory if client.is_some() => fs::create_dir_all(path)?,
            RuntimeEntry::Directory if !path.is_dir() => return Err(invalid("Java 目录缺失。")),
            RuntimeEntry::File {
                downloads: sources,
                executable,
            } => downloads.push((path, sources.raw, executable)),
            _ => {}
        }
    }
    downloads.sort_unstable_by_key(|(_, download, _)| std::cmp::Reverse(download.size));
    transfer_files(
        downloads.len(),
        |i| {
            task::wait()?;
            let (path, download, _executable) = &downloads[i];
            if let Some(client) = client {
                // 只复用普通文件，不跟随旧目录中的链接。下载器会再次核对副本。
                if let Some(home) = previous {
                    let relative = path.strip_prefix(payload).map_err(io::Error::other)?;
                    let source = home.join(relative);
                    if relative.ancestors().all(|part| {
                        fs::symlink_metadata(home.join(part)).is_ok_and(|m| !is_link(&m))
                    }) && source.is_file()
                        && verify_file(
                            &source,
                            &FileIntegrity {
                                size: Some(download.size),
                                sha1: &download.sha1,
                            },
                        )
                        .is_ok()
                    {
                        fs::create_dir_all(path.parent().unwrap())?;
                        fs::copy(source, path)?;
                    }
                }
                download.save(client, path).map_err(|e| {
                    io::Error::new(
                        e.kind(),
                        format!("Java 文件 {} 下载失败：{e}", path.display()),
                    )
                })?;
            } else {
                verify_file(
                    path,
                    &FileIntegrity {
                        size: Some(download.size),
                        sha1: &download.sha1,
                    },
                )?;
            }
            #[cfg(unix)]
            if *_executable {
                use std::os::unix::fs::PermissionsExt;
                if fs::metadata(path)?.permissions().mode() & 0o100 == 0 {
                    if client.is_none() {
                        return Err(invalid("Java 文件缺少执行权限。"));
                    }
                    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
                }
            }
            Ok(())
        },
        |_| task::wait(),
    )?;
    for (path, target) in links {
        if fs::read_link(&path).is_ok_and(|link| link == Path::new(&target)) {
            continue;
        }
        if client.is_none() {
            return Err(invalid("Java 文件链接缺失或错误。"));
        }
        create_link(Path::new(&target), &path)?;
    }
    Ok(())
}

fn validate_link(root: &Path, path: &Path, target: &str) -> io::Result<()> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Java 文件清单中的链接指向运行时目录之外。",
        )
    };
    let mut depth = path
        .strip_prefix(root)
        .map_err(|_| invalid())?
        .components()
        .count()
        - 1;
    if target.is_empty() || target.contains('\\') || target.contains(':') {
        return Err(invalid());
    }
    for part in Path::new(target).components() {
        match part {
            Component::Normal(name) if name.to_str().is_some_and(safe_component) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            _ => return Err(invalid()),
        }
    }
    Ok(())
}

#[cfg(unix)]
fn create_link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn create_link(target: &Path, link: &Path) -> io::Result<()> {
    let resolved = link.parent().unwrap().join(target);
    if resolved.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

fn check_installed(home: &Path, major: u32) -> io::Result<JavaRuntime> {
    let runtime = detect_java(&managed_java_executable(home))?;
    if runtime.major != major || !native_arch(&runtime.arch) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "安装后的 Java 主版本或处理器架构不符。",
        ));
    }
    Ok(runtime)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(windows, ignore = "需要 Windows 符号链接创建权限")]
    fn rebuilds_manifest_links_without_modifying_old_runtime() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let old = temp.path().join("old");
        let new = temp.path().join("new");
        fs::create_dir(&old)?;
        fs::create_dir(&new)?;
        fs::write(new.join("target"), b"ok")?;
        let link = old.join("alias");
        create_link(Path::new("missing"), &link)?;
        let files = || {
            BTreeMap::from([(
                "alias".into(),
                RuntimeEntry::Link {
                    target: "target".into(),
                },
            )])
        };
        assert!(process_files(None, &old, files(), None).is_err());
        let client = crate::core::file_download::test_client(Duration::from_secs(1));
        process_files(Some(&client), &new, files(), Some(&old))?;
        process_files(None, &new, files(), None)?;
        assert_eq!(fs::read(new.join("alias"))?, b"ok");
        assert_eq!(fs::read_link(link)?, Path::new("missing"));
        Ok(())
    }

    #[test]
    fn failed_activation_restores_original_runtime() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let home = temp.path().join("java-21");
        let payload = temp.path().join("runtime");
        fs::create_dir(&home)?;
        fs::write(home.join(RECEIPT), b"original")?;
        for exists in [false, true] {
            if exists {
                fs::create_dir(&payload)?;
            }
            assert!(activate_runtime(&payload, &home, true, 21).is_err());
            assert_eq!(fs::read(home.join(RECEIPT))?, b"original");
        }
        Ok(())
    }

    #[test]
    fn concurrent_install_wait_can_be_cancelled() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let _first = lock_install(dir.path(), 21)?;
        let root = dir.path().to_owned();
        let (tx, rx) = std::sync::mpsc::channel();
        let second = std::thread::spawn(move || {
            let calls = std::sync::atomic::AtomicUsize::new(0);
            task::bind(move || {
                if calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
                    tx.send(()).unwrap();
                    task::State::Running
                } else {
                    task::State::Cancelled
                }
            });
            lock_install(&root, 21)
        });
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            second.join().unwrap().unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        Ok(())
    }

    #[test]
    fn verifies_local_manifest_and_detects_same_size_damage() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let path = root.join("release");
        let raw=br#"{"files":{"release":{"type":"file","executable":false,"downloads":{"raw":{"url":"https://example.invalid/release","size":3,"sha1":"a9993e364706816aba3e25717850c26c9cd0d89d"}}}}}"#;
        let mut bytes = Sha1::digest(raw).to_vec();
        bytes.extend_from_slice(raw);
        fs::write(root.join(RECEIPT), &bytes)?;
        fs::write(&path, b"abc")?;
        verify_home(root)?;
        fs::write(&path, b"xyz")?;
        assert_eq!(
            verify_home(root).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        fs::write(root.join(RECEIPT), b"broken")?;
        assert_eq!(
            verify_home(root).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        Ok(())
    }

    #[test]
    fn non_managed_java_is_never_replaced() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let home = temp.path().join("java-21");
        fs::create_dir(&home)?;
        fs::write(home.join("release"), b"mine")?;
        let client = crate::core::file_download::test_client(Duration::from_secs(1));
        assert!(install_java(&client, temp.path(), 21).is_err());
        assert_eq!(fs::read(home.join("release"))?, b"mine");
        Ok(())
    }

    #[test]
    #[ignore = "从 Mojang 下载真实 Java 21 并验证缺失修复，需要联网"]
    fn live_java_install() -> std::io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        use crate::core::java_runtime::select_or_install;
        let runtime = select_or_install("auto", 21, root, Vec::new)?;
        assert_eq!(runtime.major, 21);
        let home = root.join("java-21");
        verify_home(&home)?;
        eprintln!("完成首次安装和校验：{}", runtime.executable.display());
        fs::remove_file(&runtime.executable)?;
        assert!(verify_home(&home).is_err());
        let repaired = select_or_install("auto", 21, root, Vec::new)?;
        verify_home(&home)?;
        assert_eq!(repaired.major, 21);
        Ok(())
    }

    #[test]
    fn runtime_links_stay_within_installation() {
        let root = Path::new("runtime");
        let link = root.join("lib/link");
        assert!(validate_link(root, &link, "../bin/java").is_ok());
        for target in ["../../outside", "/outside", "C:/outside", "..\\..\\outside"] {
            assert!(validate_link(root, &link, target).is_err());
        }
    }
}
