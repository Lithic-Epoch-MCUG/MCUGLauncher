//! 在第一次移动文件前持久化整批替换清单。只保存受管文件名，不接受外部绝对路径。
use crate::core::{
    file_download::{FileIntegrity, verify_file},
    mod_sources::{ContentKind, records},
    paths::{existing_child, rename_noclobber, validate_filename},
};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const NAME: &str = "content-update.json";

pub(super) fn lock(config: &Path) -> io::Result<fs::File> {
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(config.join("content-update.lock"))?;
    file.try_lock()?;
    Ok(file)
}

#[derive(Serialize, Deserialize)]
pub(super) struct Journal {
    pub instance: String,
    /// 仅用于核对隔离设置是否变化，恢复路径必须由实例目录重新解析。
    pub expected_root: PathBuf,
    pub committed: bool,
    pub entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Entry {
    pub kind: ContentKind,
    pub before: String,
    pub after: String,
    pub asset: Swap,
    pub receipt: Swap,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Swap {
    backup: String,
    temporary: String,
    old_hash: String,
    new_hash: String,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "更新恢复记录或文件已改变，保留原文件和备份。",
    )
}

fn verify(path: &Path, sha1: &str) -> io::Result<()> {
    let actual = existing_child(
        path.parent().ok_or_else(invalid)?,
        path.file_name().ok_or_else(invalid)?,
    )?;
    if actual != path || !actual.is_file() {
        return Err(invalid());
    }
    verify_file(path, &FileIntegrity { size: None, sha1 })
}

impl Swap {
    pub fn new(file: &NamedTempFile, old_hash: String, new_hash: String) -> io::Result<Self> {
        file.as_file().sync_all()?;
        Ok(Self {
            backup: uuid::Uuid::new_v4().to_string(),
            temporary: file
                .path()
                .file_name()
                .and_then(OsStr::to_str)
                .ok_or_else(invalid)?
                .into(),
            old_hash,
            new_hash,
        })
    }

    fn backup(&self, old: &Path) -> io::Result<PathBuf> {
        let id = uuid::Uuid::parse_str(&self.backup).map_err(|_| invalid())?;
        Ok(old.with_file_name(format!(".mcugl-update-{id}.bak")))
    }

    pub fn publish(&self, old: &Path, new: &Path, file: NamedTempFile) -> io::Result<()> {
        if file.path() != old.with_file_name(&self.temporary) {
            return Err(invalid());
        }
        verify(file.path(), &self.new_hash)?;
        let backup = self.backup(old)?;
        rename_noclobber(old, &backup)?;
        if let Err(e) = verify(&backup, &self.old_hash) {
            rename_noclobber(&backup, old)?;
            return Err(e);
        }
        file.persist_noclobber(new).map_err(|e| e.error)?;
        Ok(())
    }

    fn finish(&self, old: &Path, new: &Path, committed: bool) -> io::Result<()> {
        let backup = self.backup(old)?;
        if backup.try_exists()? {
            verify(&backup, &self.old_hash)?;
            if committed {
                fs::remove_file(backup)?;
            } else {
                if new.try_exists()? {
                    verify(new, &self.new_hash)?;
                    fs::remove_file(new)?;
                }
                rename_noclobber(&backup, old)?;
            }
        }
        validate_filename(OsStr::new(&self.temporary))?;
        if !self.temporary.starts_with(".tmp") {
            return Err(invalid());
        }
        let temp = old.with_file_name(&self.temporary);
        if temp.try_exists()? {
            verify(&temp, &self.new_hash)?;
            fs::remove_file(temp)?;
        }
        Ok(())
    }
}

impl Journal {
    pub fn save(&self, config: &Path) -> io::Result<()> {
        let mut tmp = NamedTempFile::new_in(config)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.as_file().sync_all()?;
        if self.committed {
            tmp.persist(config.join(NAME))
        } else {
            tmp.persist_noclobber(config.join(NAME))
        }
        .map_err(|e| e.error)?;
        Ok(())
    }

    pub fn finish(&self, config: &Path, root: &Path) -> io::Result<()> {
        let mut failures = Vec::new();
        for entry in self.entries.iter().rev() {
            let dir = existing_child(root, OsStr::new(entry.kind.folder().ok_or_else(invalid)?))?;
            if !entry.kind.valid_file(&entry.before, &entry.asset.old_hash)
                || !entry.kind.valid_file(&entry.after, &entry.asset.new_hash)
            {
                return Err(invalid());
            }
            let old = dir.join(&entry.before);
            let new = dir.join(&entry.after);
            for (swap, from, to) in [
                (
                    &entry.receipt,
                    records::location(config, &old)?,
                    records::location(config, &new)?,
                ),
                (&entry.asset, old, new),
            ] {
                if let Err(e) = swap.finish(&from, &to, self.committed) {
                    failures.push(format!("{}：{e}", from.display()));
                }
            }
        }
        if !failures.is_empty() {
            return Err(io::Error::other(format!(
                "更新恢复未完成，已保留备份：{}",
                failures.join("，")
            )));
        }
        fs::remove_file(config.join(NAME))
    }
}

pub(crate) fn recover(
    config: &Path,
    resolve: impl FnOnce(&str) -> io::Result<PathBuf>,
) -> io::Result<()> {
    if !config.join(NAME).try_exists()? {
        return Ok(());
    }
    let _lock = lock(config)?;
    let path = existing_child(&config.canonicalize()?, OsStr::new(NAME))?;
    let journal: Journal = serde_json::from_reader(fs::File::open(path)?)?;
    let root = resolve(&journal.instance)?;
    if root != journal.expected_root {
        return Err(invalid());
    }
    journal.finish(config, &root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Backend;
    use sha1::{Digest, Sha1};
    use std::io::Write;

    #[derive(Clone, Copy)]
    enum Stop {
        Backup,
        Asset,
        Both,
        Committed,
        Edited,
    }

    fn restart(stop: Stop) {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().join("game");
        let config = temp.path().join("config");
        let version = game.join("versions/demo");
        fs::create_dir_all(version.join("mods")).unwrap();
        fs::write(version.join("demo.json"), r#"{"id":"demo"}"#).unwrap();
        let open = || Backend::open(config.clone(), || Ok(game.clone())).unwrap();
        let backend = open();
        let instance = backend.data.lock().unwrap().state.instances[0].id.clone();
        drop(backend);
        let dir = version.join("mods").canonicalize().unwrap();
        fs::create_dir_all(config.join("content-installs")).unwrap();
        let old = dir.join("demo.jar");
        let new = dir.join("updated.jar");
        let old_record = records::location(&config, &old).unwrap();
        let new_record = records::location(&config, &new).unwrap();
        let prepare = |path: &Path| {
            fs::write(path, b"old").unwrap();
            let mut staged = NamedTempFile::new_in(path.parent().unwrap()).unwrap();
            staged.write_all(b"new").unwrap();
            let hash = |bytes: &[u8]| format!("{:x}", Sha1::digest(bytes));
            let swap = Swap::new(&staged, hash(b"old"), hash(b"new")).unwrap();
            (swap, staged)
        };
        let (asset, file) = prepare(&old);
        let (receipt, record) = prepare(&old_record);
        let mut journal = Journal {
            instance,
            expected_root: version.canonicalize().unwrap(),
            committed: false,
            entries: vec![Entry {
                kind: ContentKind::Mod,
                before: "demo.jar".into(),
                after: "updated.jar".into(),
                asset,
                receipt,
            }],
        };
        journal.save(&config).unwrap();
        let entry = &journal.entries[0];
        if matches!(stop, Stop::Backup) {
            rename_noclobber(&old, &entry.asset.backup(&old).unwrap()).unwrap();
            file.keep().unwrap();
        } else {
            entry.asset.publish(&old, &new, file).unwrap();
        }
        if matches!(stop, Stop::Both | Stop::Committed) {
            entry
                .receipt
                .publish(&old_record, &new_record, record)
                .unwrap();
        } else {
            record.keep().unwrap();
        }
        if matches!(stop, Stop::Edited) {
            fs::write(&new, b"user").unwrap();
            drop(open());
            assert_eq!(fs::read(&new).unwrap(), b"user");
            assert_eq!(fs::read(entry.asset.backup(&old).unwrap()).unwrap(), b"old");
            assert!(config.join(NAME).exists());
            fs::remove_file(&new).unwrap();
        }
        if matches!(stop, Stop::Committed) {
            journal.committed = true;
            journal.save(&config).unwrap();
        }
        assert!(recover(&config, |_| Ok(game.clone())).is_err());
        assert!(config.join(NAME).exists());
        drop(open());
        drop(open());
        let (asset, receipt, expected) = if journal.committed {
            (new, new_record, b"new")
        } else {
            (old, old_record, b"old")
        };
        assert_eq!(fs::read(asset).unwrap(), expected);
        assert_eq!(fs::read(receipt).unwrap(), expected);
        assert!(!config.join(NAME).exists());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        assert_eq!(
            fs::read_dir(config.join("content-installs"))
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn reopening_backend_recovers_each_commit_boundary() {
        for stop in [
            Stop::Backup,
            Stop::Asset,
            Stop::Both,
            Stop::Committed,
            Stop::Edited,
        ] {
            restart(stop);
        }
    }
}
