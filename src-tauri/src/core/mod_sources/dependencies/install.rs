//! 在提交阶段重新核对本地文件。依赖先写，主文件最后写，失败只撤回本批次的文件。
use super::{ModVersion, Plan};
use crate::core::{
    file_download::{FileIntegrity, verify_file},
    instance_mods::{self, dependencies::Inventory},
    mod_sources::records,
    mod_sources::updates::journal::{self, Entry, Journal, Swap},
    paths::existing_child,
};
use sha1::{Digest, Sha1};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

fn verify(path: &Path, v: &ModVersion) -> io::Result<()> {
    let file = &v.file;
    verify_file(
        path,
        &FileIntegrity {
            size: Some(file.size),
            sha1: &file.sha1,
        },
    )
}

struct Pending {
    path: PathBuf,
    receipt: PathBuf,
    record: NamedTempFile,
    jar: NamedTempFile,
}

pub(crate) fn commit(
    config: &Path,
    id: &str,
    root: &Path,
    loader: &str,
    plan: &Plan,
    files: Vec<NamedTempFile>,
) -> io::Result<Vec<String>> {
    let mut warnings = Vec::new();
    if files.len() != plan.missing.len() || files.is_empty() {
        return Err(io::Error::other("模组暂存文件数量不符。"));
    }
    let _lock = journal::lock(config, root)?;
    let mut journal = Journal {
        task_id: String::new(),
        instance: id.into(),
        expected_root: root.to_owned(),
        committed: false,
        entries: Vec::new(),
    };
    for (path, v) in &plan.present {
        let dir = existing_child(root, "mods".as_ref())?;
        let current = existing_child(
            &dir,
            path.file_name()
                .ok_or_else(|| io::Error::other("依赖路径无效。"))?,
        )?;
        if current != *path {
            return Err(io::Error::other("依赖路径已变更。"));
        }
        verify(&current, v)?;
    }
    let mut inventory = Inventory::scan(root, loader)?;
    let before: HashSet<_> = inventory
        .installation_problems()
        .map(|(key, _)| key)
        .collect();
    let mut batch = Vec::new();
    records::ensure_directory(config)?;
    for (version, jar) in plan.missing.iter().zip(files) {
        let name = &version.file.filename;
        let path = instance_mods::install_destination(root, name.as_ref())?;
        if path
            .with_file_name(format!("{name}.disabled"))
            .try_exists()?
        {
            return Err(io::Error::other(format!("{name} 已停用。")));
        }
        inventory.add(Inventory::read(jar.path(), loader)?, name, &mut warnings);
        let receipt = records::location(config, &path)?;
        if batch.iter().any(|item: &Pending| {
            crate::core::paths::same_filename(item.path.file_name().unwrap(), name.as_ref())
        }) {
            return Err(io::Error::other("多个模组使用相同的安装文件名。"));
        }
        let record = records::prepare(config, id, &path, version)?;
        let hash = |path: &Path| -> io::Result<String> {
            Ok(format!("{:x}", Sha1::digest(fs::read(path)?)))
        };
        let record_hash = hash(record.path())?;
        let swap = if receipt.try_exists()? {
            let old = records::read(&receipt)?;
            if old.path != path || old.instance_id != id {
                return Err(io::Error::other("安装记录已变更。"));
            }
            Swap::new(&record, hash(&receipt)?, record_hash)?
        } else {
            Swap::create(&record, record_hash)?
        };
        journal.entries.push(Entry {
            kind: version.kind,
            before: name.clone(),
            after: name.clone(),
            asset: Swap::create(&jar, version.file.sha1.clone())?,
            receipt: swap,
        });
        batch.push(Pending {
            path,
            receipt,
            record,
            jar,
        });
    }
    if let Some((_, problem)) = inventory
        .installation_problems()
        .find(|(key, _)| !before.contains(key))
    {
        return Err(io::Error::other(problem));
    }
    journal.save(config)?;
    // 未处理的暂存文件保留至回滚完成，用于区分已发布与未发布的目标。
    let mut pending = batch.into_iter();
    let result = (|| {
        for (entry, item) in journal.entries.iter().zip(&mut pending) {
            entry.asset.publish(&item.path, &item.path, item.jar)?;
            entry
                .receipt
                .publish(&item.receipt, &item.receipt, item.record)?;
        }
        journal.committed = true;
        journal.save(config)
    })();
    if let Err(error) = result {
        journal.committed = false;
        journal
            .finish(config, root)
            .map_err(|e| io::Error::other(format!("安装失败：{error}；回滚未完成：{e}")))?;
        return Err(error);
    }
    if let Err(e) = journal.finish(config, root) {
        eprintln!("[mcugl] 模组已安装，下次启动重试清理：{e}");
    }
    Ok(warnings)
}
