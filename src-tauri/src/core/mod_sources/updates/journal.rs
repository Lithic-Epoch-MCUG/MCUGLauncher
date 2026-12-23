//! 在第一次移动文件前持久化整批替换清单。只保存受管文件名，不接受外部绝对路径。
use crate::core::{
    file_download::{FileIntegrity, verify_file},
    mod_sources::{ContentKind, records},
    paths::{existing_child, file_identity, rename_noclobber, validate_filename},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const LEGACY: &str = "content-update.json";

// 未隔离的实例共用资源目录，必须共享同一把锁及恢复记录。
fn name(root: &Path) -> String {
    let key = Sha256::digest(root.as_os_str().as_encoded_bytes());
    format!("content-update-{key:x}.json")
}

pub(in crate::core::mod_sources) fn lock(config: &Path, root: &Path) -> io::Result<fs::File> {
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(config.join(name(root)).with_extension("lock"))?;
    file.try_lock()?;
    Ok(file)
}

#[derive(Serialize, Deserialize)]
pub(in crate::core::mod_sources) struct Journal {
    #[serde(default)]
    pub task_id: String,
    pub instance: String,
    /// 仅用于核对隔离设置是否变化，恢复路径必须由实例目录重新解析。
    pub expected_root: PathBuf,
    pub committed: bool,
    pub entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
pub(in crate::core::mod_sources) struct Entry {
    pub kind: ContentKind,
    pub before: String,
    pub after: String,
    pub asset: Swap,
    pub receipt: Swap,
}

#[derive(Serialize, Deserialize)]
pub(in crate::core::mod_sources) struct Swap {
    #[serde(default)]
    created: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_id: Option<[u64; 3]>,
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
            created: false,
            source_id: None,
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

    /// 新增文件没有旧版本。临时文件仍在表示尚未发布，不能删除同名的外部文件。
    pub fn create(file: &NamedTempFile, hash: String) -> io::Result<Self> {
        let mut swap = Self::new(file, hash.clone(), hash)?;
        swap.created = true;
        swap.source_id = source_id(file.as_file())?;
        Ok(swap)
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
        if self.created {
            let (handle, temp) = file.keep().map_err(|e| e.error)?;
            drop(handle);
            return rename_noclobber(&temp, new);
        }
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
        if self.created {
            if old != new || self.old_hash != self.new_hash {
                return Err(invalid());
            }
        } else if backup.try_exists()? {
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
        } else if self.created && !committed && new.try_exists()? {
            verify(new, &self.new_hash)?;
            // 恢复日志可能在上次清理后残留。相同内容不能证明文件由本事务发布。
            let expected = self.source_id.ok_or_else(invalid)?;
            let actual = source_id(&fs::File::open(new)?)?.ok_or_else(invalid)?;
            if actual == expected {
                fs::remove_file(new)?;
            }
        }
        Ok(())
    }
}

fn source_id(file: &fs::File) -> io::Result<Option<[u64; 3]>> {
    let size = file.metadata()?.len();
    Ok(
        file_identity(file, size).map(|[device, index, stamp, _, extra]| {
            // Unix 的 ctime 随 rename 改变，只取 mtime 的秒和纳秒。
            #[cfg(unix)]
            let stamp = stamp.wrapping_mul(1_000_000_000).wrapping_add(extra >> 32);
            #[cfg(not(unix))]
            let _ = extra;
            [device, index, stamp]
        }),
    )
}

impl Journal {
    pub fn save(&self, config: &Path) -> io::Result<()> {
        let mut tmp = NamedTempFile::new_in(config)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.as_file().sync_all()?;
        let path = config.join(name(&self.expected_root));
        if self.committed {
            tmp.persist(path)
        } else {
            tmp.persist_noclobber(path)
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
                    // 手动模组首次更新时只创建新记录，没有需要恢复的旧记录。
                    records::location(config, if entry.receipt.created { &new } else { &old })?,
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
        fs::remove_file(config.join(name(root)))
    }
}

pub(crate) fn recover(
    config: &Path,
    resolve: impl Fn(&str) -> io::Result<PathBuf>,
    mark: impl Fn(&str, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let config = config.canonicalize()?;
    let mut failures = Vec::new();
    for entry in fs::read_dir(&config)? {
        let file = entry?.file_name();
        let Some(filename) = file.to_str() else {
            continue;
        };
        if filename != LEGACY
            && !(filename.starts_with("content-update-") && filename.ends_with(".json"))
        {
            continue;
        }
        let result = (|| -> io::Result<()> {
            let path = existing_child(&config, &file)?;
            let first: Journal = serde_json::from_reader(fs::File::open(&path)?)?;
            let _lock = lock(&config, &first.expected_root)?;
            let target = config.join(name(&first.expected_root));
            if filename == LEGACY {
                rename_noclobber(&path, &target)?;
            } else if path != target {
                return Err(invalid());
            }
            // 等锁期间提交状态可能已变化，重新读取持久化结果。
            let journal: Journal = serde_json::from_reader(fs::File::open(target)?)?;
            if journal.expected_root != first.expected_root {
                return Err(invalid());
            }
            if journal.committed && !journal.task_id.is_empty() {
                mark(&journal.task_id, &journal.expected_root)?;
            }
            let root = resolve(&journal.instance)?;
            if root != journal.expected_root {
                return Err(invalid());
            }
            journal.finish(&config, &root)
        })();
        if let Err(e) = result {
            failures.push(format!("{filename}：{e}"));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(failures.join("，")))
    }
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
            task_id: "update-content-42".into(),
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
            assert!(config.join(name(&journal.expected_root)).exists());
            fs::remove_file(&new).unwrap();
        }
        if matches!(stop, Stop::Committed) {
            journal.committed = true;
            journal.save(&config).unwrap();
        }
        let pending = config.join("pending-downloads");
        fs::create_dir_all(&pending).unwrap();
        let task = pending.join("update-content-42.json");
        fs::write(
            &task,
            serde_json::json!({"Update":{"root":journal.expected_root}}).to_string(),
        )
        .unwrap();
        assert!(recover(&config, |_| Ok(game.clone()), |_, _| Ok(())).is_err());
        assert!(config.join(name(&journal.expected_root)).exists());
        drop(open());
        drop(open());
        assert_eq!(task.with_extension("finished").exists(), journal.committed);
        let (asset, receipt, expected) = if journal.committed {
            (new, new_record, b"new")
        } else {
            (old, old_record, b"old")
        };
        assert_eq!(fs::read(asset).unwrap(), expected);
        assert_eq!(fs::read(receipt).unwrap(), expected);
        assert!(!config.join(name(&journal.expected_root)).exists());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        assert_eq!(
            fs::read_dir(config.join("content-installs"))
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn unrelated_roots_recover_independently_and_legacy_records_migrate() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().canonicalize().unwrap();
        let make = |id: &str| Journal {
            task_id: String::new(),
            instance: id.into(),
            expected_root: config.join(id),
            committed: false,
            entries: Vec::new(),
        };
        let a = make("a");
        let b = make("b");
        fs::write(config.join(LEGACY), serde_json::to_vec(&a).unwrap()).unwrap();
        b.save(&config).unwrap();
        let resolve = |id: &str| {
            if id == "a" {
                Err(invalid())
            } else {
                Ok(config.join(id))
            }
        };
        assert!(recover(&config, resolve, |_, _| Ok(())).is_err());
        assert!(config.join(name(&a.expected_root)).exists());
        assert!(!config.join(name(&b.expected_root)).exists());
        assert!(!config.join(LEGACY).exists());
        let _guard = lock(&config, &a.expected_root).unwrap();
        assert!(lock(&config, &a.expected_root).is_err());
        let _other = lock(&config, &b.expected_root).unwrap();
        b.save(&config).unwrap();
        assert!(a.save(&config).is_err());
    }

    #[test]
    fn reopening_backend_recovers_new_mods_and_preserves_user_changes() {
        for stop in [
            Stop::Backup,
            Stop::Asset,
            Stop::Both,
            Stop::Committed,
            Stop::Edited,
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let config = tmp.path().join("config");
            let game = tmp.path().join("game");
            let version = game.join("versions/demo");
            fs::create_dir_all(version.join("mods")).unwrap();
            fs::write(version.join("demo.json"), r#"{"id":"demo"}"#).unwrap();
            let open = || Backend::open(config.clone(), || Ok(game.clone())).unwrap();
            let backend = open();
            let instance = backend.data.lock().unwrap().state.instances[0].id.clone();
            drop(backend);
            records::ensure_directory(&config).unwrap();
            let root = version.canonicalize().unwrap();
            let asset = root.join("mods/new.jar");
            let receipt = records::location(&config, &asset).unwrap();
            let prepare = |path: &Path| {
                let mut temp = NamedTempFile::new_in(path.parent().unwrap()).unwrap();
                temp.write_all(b"new").unwrap();
                let swap = Swap::create(&temp, format!("{:x}", Sha1::digest(b"new"))).unwrap();
                (swap, temp)
            };
            let (jar, file) = prepare(&asset);
            let (record, metadata) = prepare(&receipt);
            let mut journal = Journal {
                task_id: String::new(),
                instance,
                expected_root: root.clone(),
                committed: false,
                entries: vec![Entry {
                    kind: ContentKind::Mod,
                    before: "new.jar".into(),
                    after: "new.jar".into(),
                    asset: jar,
                    receipt: record,
                }],
            };
            journal.save(&config).unwrap();
            let entry = &journal.entries[0];
            if matches!(stop, Stop::Backup) {
                file.keep().unwrap();
                // 尚未发布时用户放入与暂存内容完全相同的文件。
                fs::write(&asset, b"new").unwrap();
            } else {
                entry.asset.publish(&asset, &asset, file).unwrap();
            }
            if matches!(stop, Stop::Both | Stop::Committed) {
                entry.receipt.publish(&receipt, &receipt, metadata).unwrap();
            } else {
                metadata.keep().unwrap();
            }
            if matches!(stop, Stop::Committed) {
                journal.committed = true;
                journal.save(&config).unwrap();
            }
            if matches!(stop, Stop::Edited) {
                fs::write(&asset, b"user").unwrap()
            }
            drop(open());
            if matches!(stop, Stop::Backup | Stop::Both) {
                if matches!(stop, Stop::Both) {
                    assert!(!asset.exists() && !receipt.exists());
                    fs::write(&asset, b"new").unwrap();
                    fs::write(&receipt, b"new").unwrap();
                }
                // 模拟清理完成但原日志仍存在，再次启动不得误删同内容文件。
                journal.save(&config).unwrap();
            }
            drop(open());
            match stop {
                Stop::Backup | Stop::Both => assert_eq!(fs::read(asset).unwrap(), b"new"),
                Stop::Edited => assert_eq!(fs::read(asset).unwrap(), b"user"),
                Stop::Committed => assert_eq!(fs::read(asset).unwrap(), b"new"),
                _ => assert!(!asset.exists()),
            }
            assert_eq!(
                receipt.exists(),
                journal.committed || matches!(stop, Stop::Both)
            );
            assert_eq!(
                config.join(name(&root)).exists(),
                matches!(stop, Stop::Edited)
            );
        }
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
