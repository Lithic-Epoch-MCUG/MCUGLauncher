//! 只在主配置损坏时恢复。用户主动删除配置时仍按首次启动处理。
use super::*;
use crate::core::paths::existing_child;

const MIRROR: &str = "mcuglauncher.conf.last-good.json";

// 替换前使旧副本失效，防止恢复已撤销的设置或已清除的密钥。
pub(super) fn invalidate(dir: &Path) -> io::Result<()> {
    match fs::remove_file(dir.join(MIRROR)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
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

pub(super) fn refresh(dir: &Path) {
    // 主配置已提交，副本失败不能让内存状态回滚。
    if let Err(e) = fs::read(dir.join(FILE_NAME)).and_then(|bytes| publish(dir, MIRROR, &bytes)) {
        eprintln!("[mcugl] 无法更新配置恢复副本：{e}");
    }
}

pub(super) fn read(dir: &Path) -> io::Result<LauncherConfig> {
    let path = dir.join(FILE_NAME);
    let contents = fs::read(&path)?;
    match serde_json::from_slice::<LauncherConfig>(&contents) {
        Ok(config) => {
            // 用户可能在启动器关闭时手动编辑过配置。
            let synced = fs::symlink_metadata(dir.join(MIRROR))
                .is_ok_and(|m| m.is_file() && m.len() == contents.len() as u64)
                && fs::read(dir.join(MIRROR)).as_deref().ok() == Some(contents.as_slice());
            if !synced
                && let Err(e) = invalidate(dir).and_then(|()| publish(dir, MIRROR, &contents))
            {
                eprintln!("[mcugl] 无法同步配置恢复副本：{e}");
            }
            Ok(config)
        }
        Err(cause) => {
            let error = io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {cause}", path.display()),
            );
            // 合法 JSON 可能来自其他版本，不能用旧副本覆盖。
            if !cause.is_syntax() && !cause.is_eof() {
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
            let Ok(config) = serde_json::from_slice(&backup) else {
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
