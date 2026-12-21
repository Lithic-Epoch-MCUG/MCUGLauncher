//! 所有下载和压缩包检查完成后才切换文件。资源与安装记录各自在原目录备份，
//! 即使配置目录和实例不在同一磁盘，也不跨盘重命名。
use super::{Change, validate};
use crate::core::{
    file_download::{DownloadClient, FileIntegrity, verify_file},
    instance_mods::stage_install,
    mod_sources::{archive, records},
    paths::{existing_child, rename_noclobber},
    vanilla_download::transfer_files,
};
use sha1::{Digest, Sha1};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use tempfile::NamedTempFile;

pub(crate) fn stage(
    client: &DownloadClient,
    root: &Path,
    changes: &[Change],
    progress: impl FnMut(usize) -> io::Result<()>,
) -> io::Result<Vec<NamedTempFile>> {
    let files: Vec<_> = changes.iter().map(|_| OnceLock::new()).collect();
    transfer_files(
        changes.len(),
        |index| {
            let version = &changes[index].new;
            let file = &version.file;
            let staged = stage_install(
                root,
                version.kind,
                client,
                file.url.as_str(),
                &FileIntegrity {
                    size: Some(file.size),
                    sha1: &file.sha1,
                },
            )?;
            archive::validate(staged.path(), version.kind).map_err(|e| {
                io::Error::new(e.kind(), format!("{} 压缩包无效：{e}", file.filename))
            })?;
            files[index].set(staged).expect("each download runs once");
            Ok(())
        },
        progress,
    )?;
    Ok(files
        .into_iter()
        .map(|slot| slot.into_inner().expect("completed download"))
        .collect())
}

struct Replacement {
    original: PathBuf,
    backup: PathBuf,
    published: Option<(PathBuf, String)>,
}

impl Replacement {
    fn rollback(self) -> io::Result<()> {
        if let Some((new, sha1)) = self.published {
            // 外部程序可能在整批提交期间另存文件，回退只能撤销本任务写出的内容。
            match existing_child(new.parent().unwrap(), new.file_name().unwrap()) {
                Ok(path) => {
                    verify_file(
                        &path,
                        &FileIntegrity {
                            size: None,
                            sha1: &sha1,
                        },
                    )?;
                    fs::remove_file(path)?;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        rename_noclobber(&self.backup, &self.original)
    }
}

fn replace(
    history: &mut Vec<Replacement>,
    original: &Path,
    destination: &Path,
    staged: NamedTempFile,
    sha1: &str,
    verify: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let dir = original.parent().unwrap();
    if existing_child(dir, staged.path().file_name().unwrap())? != staged.path() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "更新暂存目录已变化。",
        ));
    }
    let backup = original.with_file_name(format!(".mcugl-update-{}.bak", uuid::Uuid::new_v4()));
    rename_noclobber(original, &backup)?;
    history.push(Replacement {
        original: original.to_owned(),
        backup,
        published: None,
    });
    let entry = history.last_mut().unwrap();
    // 防止检查后、重命名前文件被外部程序改写。
    verify(&entry.backup)?;
    staged.persist_noclobber(destination).map_err(|e| e.error)?;
    entry.published = Some((destination.to_owned(), sha1.to_owned()));
    Ok(())
}

#[test]
fn rollback_does_not_remove_external_changes() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let original = dir.join("data.jar");
    let backup = dir.join("previous.bak");
    fs::write(&original, b"user").unwrap();
    fs::write(&backup, b"old").unwrap();
    let entry = Replacement {
        original: original.clone(),
        backup: backup.clone(),
        published: Some((original.clone(), format!("{:x}", Sha1::digest(b"new")))),
    };
    assert!(entry.rollback().is_err());
    assert_eq!(fs::read(original).unwrap(), b"user");
    assert_eq!(fs::read(backup).unwrap(), b"old");
}

pub(crate) fn commit(
    config: &Path,
    root: &Path,
    changes: &[Change],
    files: Vec<NamedTempFile>,
) -> io::Result<()> {
    if files.len() != changes.len() || files.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "更新暂存文件数量不符。",
        ));
    }
    validate(config, root, changes)?;
    let mut history = Vec::with_capacity(changes.len() * 2);
    let result = changes.iter().zip(files).try_for_each(|(change, staged)| {
        let old = &change.old;
        let file = &change.new.file;
        let target = change.destination();
        let source_record = records::location(config, &old.path)?;
        let target_record = records::location(config, &target)?;
        let record = records::prepare(config, &old.instance_id, &target, &change.new)?;
        let record_sha1 = format!("{:x}", Sha1::digest(fs::read(record.path())?));
        verify_file(
            staged.path(),
            &FileIntegrity {
                size: Some(file.size),
                sha1: &file.sha1,
            },
        )?;
        replace(
            &mut history,
            &old.path,
            &target,
            staged,
            &file.sha1,
            |backup| old.verify_bytes(backup),
        )?;
        replace(
            &mut history,
            &source_record,
            &target_record,
            record,
            &record_sha1,
            |backup| {
                if records::read(backup)? != *old {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "安装记录已变更。",
                    ));
                }
                Ok(())
            },
        )
    });
    if let Err(error) = result {
        let mut failures = Vec::new();
        for entry in history.into_iter().rev() {
            let backup = entry.backup.clone();
            if let Err(e) = entry.rollback() {
                failures.push(format!("{}：{e}", backup.display()));
            }
        }
        if failures.is_empty() {
            return Err(error);
        }
        return Err(io::Error::other(format!(
            "更新失败：{error}。无法自动恢复的备份：{}",
            failures.join("，")
        )));
    }
    for entry in history {
        if let Err(e) = fs::remove_file(&entry.backup) {
            eprintln!("[mcugl] 无法清理更新备份 {}：{e}", entry.backup.display());
        }
    }
    Ok(())
}
