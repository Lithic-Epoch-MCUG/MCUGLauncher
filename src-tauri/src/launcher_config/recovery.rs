//! 只在主配置损坏时恢复。用户主动删除配置时仍按首次启动处理。
use super::*;
use crate::core::paths::existing_child;

const MIRROR: &str = "mcuglauncher.conf.last-good.json";

// 主配置已更新但副本尚未同步时，禁止用过期副本恢复已撤销的密钥。
const UNSYNCED: &str = ".mcugl-config-unsynced";

pub(super) fn decode(bytes: &[u8]) -> serde_json::Result<LauncherConfig> {
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
}

const PENDING: &str = ".mcugl-config-pending-";

pub(super) fn stage(dir: &Path) -> io::Result<NamedTempFile> {
    tempfile::Builder::new()
        .prefix(PENDING)
        .rand_bytes(12)
        .tempfile_in(dir)
}

// 仅在持有数据目录锁且主配置有效时清理上次进程异常退出留下的未提交文件。
pub(super) fn clear_pending(dir: &Path) {
    let Ok(files) = fs::read_dir(dir) else { return };
    for file in files.flatten() {
        if file
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix(PENDING))
            .is_some_and(|s| s.len() == 12 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            && file.file_type().is_ok_and(|ty| ty.is_file())
        {
            let _ = fs::remove_file(file.path());
        }
    }
}

fn publish(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = stage(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(name)).map_err(|e| e.error)?;
    Ok(())
}

// 返回本次是否新建了标记。失败回滚时不能清除其他提交留下的标记。
fn mark_unsynced(dir: &Path) -> io::Result<bool> {
    let path = dir.join(UNSYNCED);
    match fs::File::create_new(&path) {
        Ok(file) => {
            file.sync_all()?;
            Ok(true)
        }
        Err(e)
            if e.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0) =>
        {
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

fn clear_marker(dir: &Path) {
    let marker = dir.join(UNSYNCED);
    if !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == 0) {
        return;
    }
    if let Err(e) = fs::remove_file(marker)
        && e.kind() != io::ErrorKind::NotFound
    {
        eprintln!("[mcugl] 无法清除配置同步标记：{e}");
    }
}

fn sync_mirror(dir: &Path, contents: &[u8]) {
    match publish(dir, MIRROR, contents) {
        Ok(()) => clear_marker(dir),
        Err(e) => eprintln!("[mcugl] 恢复副本暂不可用，下次读取主配置时重试：{e}"),
    }
}

pub(super) fn commit(dir: &Path, mut staged: NamedTempFile, replace: bool) -> io::Result<()> {
    use io::{Read, Seek};
    let mut contents = Vec::new();
    staged.as_file_mut().rewind()?;
    staged.as_file_mut().read_to_end(&mut contents)?;
    let created = mark_unsynced(dir)?;
    let path = dir.join(FILE_NAME);
    let result = if replace {
        staged.persist(path)
    } else {
        staged.persist_noclobber(path)
    };
    if let Err(error) = result {
        if created {
            clear_marker(dir);
        }
        return Err(error.error);
    }
    // 主配置已原子提交，副本被占用不能导致调用方回滚内存状态。
    sync_mirror(dir, &contents);
    Ok(())
}

pub(super) fn read(dir: &Path) -> io::Result<LauncherConfig> {
    let path = dir.join(FILE_NAME);
    let contents = fs::read(&path)?;
    match decode(&contents) {
        Ok(config) => {
            // 用户可能在启动器关闭时手动编辑过配置。
            let synced = fs::symlink_metadata(dir.join(MIRROR))
                .is_ok_and(|m| m.is_file() && m.len() == contents.len() as u64)
                && fs::read(dir.join(MIRROR)).as_deref().ok() == Some(contents.as_slice());
            if synced {
                clear_marker(dir);
            } else {
                mark_unsynced(dir)?;
                sync_mirror(dir, &contents);
            }
            Ok(config)
        }
        Err(cause) => {
            let error = io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {cause}", path.display()),
            );
            // 合法 JSON 可能来自其他版本，不能用旧副本覆盖。
            if (!cause.is_syntax() && !cause.is_eof()) || dir.join(UNSYNCED).try_exists()? {
                return Err(error);
            }
            let root = dir.canonicalize()?;
            existing_child(&root, FILE_NAME.as_ref())?;
            let Ok(backup) = existing_child(&root, MIRROR.as_ref()).and_then(|file| {
                if !file.is_file() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                fs::read(file)
            }) else {
                return Err(error);
            };
            let Ok(config) = decode(&backup) else {
                return Err(error);
            };
            let mut damaged = tempfile::Builder::new()
                .prefix("mcuglauncher.conf.damaged-")
                .tempfile_in(&root)?;
            damaged.write_all(&contents)?;
            damaged.as_file().sync_all()?;
            let (_, saved) = damaged.keep().map_err(|e| e.error)?;
            publish(&root, FILE_NAME, &backup)?;
            eprintln!("[mcugl] 已恢复配置，损坏文件保留在 {}", saved.display());
            Ok(config)
        }
    }
}

#[test]
fn recovers_latest_settings_without_reviving_cleared_keys() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut config = LauncherConfig::load_or_create(root, || Ok(root.join("first")))?;
    config.admin_key = Some("obsolete".into());
    config.save(root)?;
    config.admin_key = None;
    config.width = 1256;
    config.save(root)?;
    let path = root.join(FILE_NAME);
    fs::write(&path, b"{broken")?;
    let restored = LauncherConfig::load_or_create(root, || panic!())?;
    assert_eq!(restored.width, 1256);
    assert!(restored.admin_key.is_none());
    assert_eq!(LauncherConfig::read(&path)?.width, 1256);
    assert!(fs::read_dir(root)?.flatten().any(|f| {
        f.file_name()
            .to_string_lossy()
            .starts_with("mcuglauncher.conf.damaged-")
            && fs::read(f.path()).unwrap() == b"{broken"
    }));
    let mut edited = restored;
    edited.width = 1440;
    fs::write(&path, serde_json::to_vec(&edited)?)?;
    assert_eq!(read(root)?.width, 1440);
    fs::write(&path, b"{")?;
    assert_eq!(read(root)?.width, 1440);
    fs::write(&path, b"{}")?;
    assert!(read(root).is_err());
    assert_eq!(fs::read(&path)?, b"{}");
    fs::write(root.join(MIRROR), b"invalid")?;
    fs::write(&path, b"{bad")?;
    assert!(read(root).is_err());
    assert_eq!(fs::read(&path)?, b"{bad");
    fs::remove_file(path)?;
    assert!(
        LauncherConfig::load_or_create(root, || Ok(root.join("second")))?
            .root()
            .ends_with("second")
    );
    Ok(())
}

#[test]
fn interrupted_config_write_keeps_previous_commit() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let original = LauncherConfig::load_or_create(root, || Ok(root.join("game")))?;
    let mut changed = original.clone();
    changed.width += 1;
    let (_, pending) = changed.stage(root)?.keep().map_err(|e| e.error)?;
    let unrelated = root.join(".mcugl-config-pending-notes.txt");
    fs::write(&unrelated, b"notes")?;
    let _guard = lock_directory(root)?;
    assert!(!pending.exists());
    assert!(unrelated.exists());
    assert_eq!(read(root)?.width, original.width);
    Ok(())
}

#[test]
fn bom_is_supported_on_primary_and_restored_copy() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut config = LauncherConfig::load_or_create(root, || Ok(root.join("game")))?;
    config.width = 1366;
    let mut bytes = b"\xef\xbb\xbf".to_vec();
    serde_json::to_writer(&mut bytes, &config)?;
    let path = root.join(FILE_NAME);
    fs::write(&path, &bytes)?;
    assert_eq!(LauncherConfig::read(&path)?.width, 1366);
    assert_eq!(read(root)?.width, 1366);
    assert_eq!(fs::read(root.join(MIRROR))?, bytes);
    assert_eq!(fs::read_dir(root)?.count(), 2);
    fs::write(&path, b"{")?;
    assert_eq!(read(root)?.width, 1366);
    assert_eq!(fs::read(path)?, bytes);
    Ok(())
}

#[test]
fn failed_commit_keeps_the_previous_recovery_state() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut config = LauncherConfig::load_or_create(root, || Ok(root.join("game")))?;
    let before = fs::read(root.join(MIRROR))?;
    config.width += 1;
    for unsynced in [false, true] {
        if unsynced {
            mark_unsynced(root)?;
        }
        assert!(commit(root, config.stage(root)?, false).is_err());
        assert_eq!(fs::read(root.join(FILE_NAME))?, before);
        assert_eq!(fs::read(root.join(MIRROR))?, before);
        assert_eq!(root.join(UNSYNCED).exists(), unsynced);
    }
    Ok(())
}

#[test]
fn unavailable_mirror_never_restores_a_revoked_key() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut config = LauncherConfig::load_or_create(root, || Ok(root.join("game")))?;
    config.admin_key = Some("obsolete".into());
    config.save(root)?;
    let mirror = root.join(MIRROR);
    let old = fs::read(&mirror)?;
    fs::remove_file(&mirror)?;
    fs::create_dir(&mirror)?;
    config.admin_key = None;
    config.save(root)?;
    assert!(root.join(UNSYNCED).exists());
    fs::remove_dir(&mirror)?;
    fs::write(&mirror, old)?;
    let path = root.join(FILE_NAME);
    let good = fs::read(&path)?;
    fs::write(&path, b"{")?;
    assert!(read(root).is_err());
    assert_eq!(fs::read(&path)?, b"{");
    fs::write(&path, &good)?;
    assert!(read(root)?.admin_key.is_none());
    assert_eq!(fs::read(&mirror)?, good);
    assert!(!root.join(UNSYNCED).exists());
    Ok(())
}
