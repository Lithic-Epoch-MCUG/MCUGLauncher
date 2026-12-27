//! 只从原目录读取，所有写入限定在新整合包的暂存目录。
use super::*;
use crate::core::{file_download::task, local_files::directory, paths::validate_filename};

impl PackFile {
    pub(super) fn reuse(&self, old: &Path, stage: &Path) -> io::Result<bool> {
        task::wait()?;
        let relative = pack_path(&self.path)?;
        let mut src = old.to_owned();
        for part in &relative {
            src = match existing_child(&src, part) {
                Ok(path) => path,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
                {
                    return Ok(false);
                }
                Err(e) => return Err(e),
            };
        }
        let meta = fs::metadata(&src)?;
        if !meta.is_file() || meta.len() != self.file_size {
            return Ok(false);
        }
        let dest = staged_destination(stage, &relative)?;
        if dest.try_exists()? {
            return Ok(false);
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap())?;
        io::copy(
            &mut File::open(src)?.take(self.file_size.saturating_add(1)),
            &mut tmp,
        )?;
        // 与下载完成时使用相同的双摘要校验，避免源文件在复制期间变化。
        let integrity = FileIntegrity {
            size: Some(self.file_size),
            sha1: &self.hashes.sha1,
        };
        match verify_file(tmp.path(), &integrity)
            .and_then(|()| self.verify_sha512(File::open(tmp.path())?))
        {
            Ok(()) => {
                task::wait()?;
                tmp.as_file().sync_all()?;
                tmp.persist_noclobber(dest).map_err(|e| e.error)?;
                Ok(true)
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData => Ok(false),
            Err(e) => Err(e),
        }
    }
}

const SETTINGS: [&str; 4] = [
    "config",
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
];

// 仅重建已确认归属的升级暂存目录中的配置。先还原新版文件和覆盖项，再叠加当前用户配置。
pub(super) fn reset_staged_settings(old: &Path, stage: &Path) -> io::Result<()> {
    let root = stage.canonicalize()?;
    let source = old.canonicalize()?;
    if root.starts_with(&source) || source.starts_with(&root) {
        return Err(invalid("升级暂存目录与旧实例重叠。"));
    }
    for name in SETTINGS {
        task::wait()?;
        let path = match existing_child(&root, name.as_ref()) {
            Ok(path) => path,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if name == "config" && path.is_dir() {
            fs::remove_dir_all(path)?;
        } else if path.is_file() {
            fs::remove_file(path)?;
        } else {
            return Err(invalid("暂存配置路径类型异常。"));
        }
    }
    Ok(())
}

pub(crate) fn preserve_settings(old: &Path, stage: &Path) -> io::Result<()> {
    for name in SETTINGS {
        let src = match existing_child(old, name.as_ref()) {
            Ok(path) => path,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if src.is_dir() != (name == "config") {
            return Err(invalid("旧实例配置路径类型异常。"));
        }
        overlay(&src, stage, 0)?;
    }
    Ok(())
}

fn overlay(src: &Path, parent: &Path, depth: usize) -> io::Result<()> {
    task::wait()?;
    if depth > 96 {
        return Err(invalid("配置目录过深。"));
    }
    let name = src.file_name().ok_or_else(|| invalid("缺少配置文件名。"))?;
    validate_filename(name)?;
    if src.is_dir() {
        let target = directory(
            parent,
            name.to_str().ok_or_else(|| invalid("配置路径编码无效。"))?,
        )?;
        for child in fs::read_dir(src)? {
            overlay(
                &existing_child(src, &child?.file_name())?,
                &target,
                depth + 1,
            )?;
        }
    } else if src.is_file() {
        let dest = match existing_child(parent, name) {
            Ok(path) if path.is_file() => path,
            Ok(_) => return Err(invalid("新旧配置文件与目录冲突。")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => parent.join(name),
            Err(e) => return Err(e),
        };
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        io::copy(&mut File::open(src)?, &mut tmp)?;
        tmp.persist(dest).map_err(|e| e.error)?;
    } else {
        return Err(invalid("无法迁移特殊配置文件。"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_reuse_leaves_no_staged_file() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let old = directory(&base, "old")?;
        let new = directory(&base, "new")?;
        fs::create_dir(old.join("mods"))?;
        fs::write(old.join("mods/item.jar"), b"abc")?;
        let file = super::super::tests::verified_file("mods/item.jar");
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let calls = std::sync::atomic::AtomicUsize::new(0);
                    task::bind(move || {
                        if calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
                            task::State::Running
                        } else {
                            task::State::Cancelled
                        }
                    });
                    assert_eq!(
                        file.reuse(&old, &new).unwrap_err().kind(),
                        io::ErrorKind::Interrupted
                    );
                })
                .join()
                .unwrap();
        });
        assert_eq!(fs::read_dir(new.join("mods"))?.count(), 0);
        assert_eq!(fs::read(old.join("mods/item.jar"))?, b"abc");
        Ok(())
    }

    #[test]
    fn differential_upgrade_keeps_user_settings_and_new_defaults() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let old = directory(&base, "old")?;
        let new = directory(&base, "new")?;
        let file = super::super::tests::verified_file("mods/item.jar");
        fs::create_dir(old.join("mods"))?;
        fs::write(old.join("mods/item.jar"), "bad")?;
        assert!(!file.reuse(&old, &new)?);
        assert!(!new.join("mods/item.jar").exists());
        fs::write(old.join("mods/item.jar"), "abc")?;
        assert!(file.reuse(&old, &new)?);
        fs::write(new.join("mods/item.jar"), "def")?;
        assert_eq!(fs::read(old.join("mods/item.jar"))?, b"abc");
        for root in [&old, &new] {
            fs::create_dir(root.join("config"))?;
        }
        fs::write(old.join("config/user.toml"), "user")?;
        fs::write(new.join("config/user.toml"), "default")?;
        fs::write(new.join("config/new.toml"), "new")?;
        fs::write(old.join("options.txt"), "custom")?;
        preserve_settings(&old, &new)?;
        assert_eq!(fs::read(new.join("config/user.toml"))?, b"user");
        assert_eq!(fs::read(new.join("options.txt"))?, b"custom");
        assert_eq!(fs::read(new.join("config/new.toml"))?, b"new");
        Ok(())
    }
}
