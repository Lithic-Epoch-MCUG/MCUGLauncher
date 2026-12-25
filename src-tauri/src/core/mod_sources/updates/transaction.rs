//! 所有下载和压缩包检查完成后才切换文件。资源与安装记录各自在原目录备份，
//! 即使配置目录和实例不在同一磁盘，也不跨盘重命名。
use super::{
    Change,
    journal::{self, Entry, Journal, Swap},
    validate,
};
use crate::core::{
    file_download::{DownloadClient, FileIntegrity},
    instance_mods::stage_install,
    mod_sources::{archive, records},
    vanilla_download::transfer_files,
};
use sha1::{Digest, Sha1};
use std::{fs, io, path::Path, sync::OnceLock};
use tempfile::NamedTempFile;

pub(crate) fn stage(
    client: &DownloadClient,
    root: &Path,
    changes: &[Change],
    progress: impl FnMut(usize) -> io::Result<()>,
) -> io::Result<Vec<NamedTempFile>> {
    stage_versions(
        client,
        root,
        &changes.iter().map(|c| &c.new).collect::<Vec<_>>(),
        progress,
    )
}

pub(crate) fn stage_versions(
    client: &DownloadClient,
    root: &Path,
    versions: &[&super::super::ModVersion],
    progress: impl FnMut(usize) -> io::Result<()>,
) -> io::Result<Vec<NamedTempFile>> {
    let files: Vec<_> = versions.iter().map(|_| OnceLock::new()).collect();
    transfer_files(
        versions.len(),
        |index| {
            let version = versions[index];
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

pub(crate) fn commit(
    config: &Path,
    root: &Path,
    changes: &[Change],
    files: Vec<NamedTempFile>,
    task_id: &str,
    mark: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if files.len() != changes.len() || files.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "更新暂存文件数量不符。",
        ));
    }
    let _lock = journal::lock(config, root)?;
    validate(config, root, changes)?;
    let mut journal = Journal {
        task_id: task_id.into(),
        instance: changes[0].old.instance_id.clone(),
        expected_root: root.to_owned(),
        committed: false,
        entries: Vec::new(),
    };
    let mut receipts = Vec::new();
    for (change, staged) in changes.iter().zip(&files) {
        let old = &change.old;
        let file = &change.new.file;
        let source = records::location(config, &old.path)?;
        let record =
            records::prepare(config, &old.instance_id, &change.destination(), &change.new)?;
        let hash = |path: &Path| -> io::Result<String> {
            Ok(format!("{:x}", Sha1::digest(fs::read(path)?)))
        };
        journal.entries.push(Entry {
            kind: change.new.kind,
            before: old.filename.clone(),
            after: file.filename.clone(),
            asset: Swap::new(staged, old.sha1.clone(), file.sha1.clone())?,
            receipt: if old.discovered {
                Swap::create(&record, hash(record.path())?)?
            } else {
                Swap::new(&record, hash(&source)?, hash(record.path())?)?
            },
        });
        receipts.push(record);
    }
    journal.save(config)?;
    let result = (|| {
        for ((change, entry), (file, receipt)) in changes
            .iter()
            .zip(&journal.entries)
            .zip(files.into_iter().zip(receipts))
        {
            let old = &change.old.path;
            let new = change.destination();
            entry.asset.publish(old, &new, file)?;
            entry.receipt.publish(
                &records::location(config, old)?,
                &records::location(config, &new)?,
                receipt,
            )?;
        }
        // 所有文件都已就位才标记完成。标记写入失败仍按原计划回退。
        journal.committed = true;
        journal.save(config)
    })();
    if let Err(error) = result {
        journal.committed = false;
        journal
            .finish(config, root)
            .map_err(|e| io::Error::other(format!("更新失败：{error}。{e}")))?;
        return Err(error);
    }
    // 先持久化任务完成标记，再清理提交记录，消除两个记录之间的崩溃窗口。
    if let Err(e) = mark().and_then(|()| journal.finish(config, root)) {
        eprintln!("[mcugl] 下次启动重试清理更新备份：{e}");
    }
    Ok(())
}
