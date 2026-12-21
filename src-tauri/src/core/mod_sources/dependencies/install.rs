//! 在提交阶段重新核对本地文件。依赖先写，主文件最后写，失败只撤回本批次的文件。
use super::{ModVersion, Plan};
use crate::core::{
    file_download::{FileIntegrity, verify_file},
    instance_mods::{self, dependencies::Inventory},
    mod_sources::records,
    paths::existing_child,
};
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

struct Pending<'a> {
    version: &'a ModVersion,
    path: PathBuf,
    receipt: PathBuf,
    previous: Option<NamedTempFile>,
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
) -> io::Result<()> {
    if files.len() != plan.missing.len() || files.is_empty() {
        return Err(io::Error::other("模组暂存文件数量不符。"));
    }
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
    let before: HashSet<_> = inventory.problems().collect();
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
        inventory.add(Inventory::read(jar.path(), loader)?)?;
        let receipt = records::location(config, &path)?;
        let previous = if receipt.try_exists()? {
            let old = records::read(&receipt)?;
            if old.path != path || old.instance_id != id {
                return Err(io::Error::other("安装记录已变更。"));
            }
            let mut backup = NamedTempFile::new_in(receipt.parent().expect("记录目录"))?;
            io::copy(&mut fs::File::open(&receipt)?, &mut backup)?;
            Some(backup)
        } else {
            None
        };
        let record = records::prepare(config, id, &path, version)?;
        batch.push(Pending {
            version,
            path,
            receipt,
            previous,
            record,
            jar,
        });
    }
    if let Some(problem) = inventory.problems().find(|p| !before.contains(p)) {
        return Err(io::Error::other(problem));
    }
    publish(root, batch)
}

fn publish(root: &Path, batch: Vec<Pending<'_>>) -> io::Result<()> {
    let mut written = Vec::new();
    let mut receipts = Vec::new();
    let result = (|| {
        for item in batch {
            instance_mods::publish(root, item.version.kind, &item.path, item.jar)?;
            written.push((item.path, item.version));
            if item.previous.is_some() {
                item.record.persist(&item.receipt).map_err(|e| e.error)?;
            } else {
                item.record
                    .persist_noclobber(&item.receipt)
                    .map_err(|e| e.error)?;
            }
            receipts.push((item.receipt, item.previous));
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut failed = false;
        for (path, v) in written.into_iter().rev() {
            failed |= verify(&path, v)
                .and_then(|()| fs::remove_file(path))
                .is_err();
        }
        for (path, old) in receipts.into_iter().rev() {
            failed |= match old {
                Some(backup) => backup.persist(path).is_err(),
                None => fs::remove_file(path).is_err(),
            }
        }
        if failed {
            return Err(io::Error::other(format!(
                "{error}；回滚未完成，请检查模组目录。"
            )));
        }
        return Err(error);
    }
    Ok(())
}
