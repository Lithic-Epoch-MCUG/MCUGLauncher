//! 启动前只读重复模组检查。运行时依赖、版本与冲突由模组加载器自行处理，启动器不再越权拦截。
use super::Inventory;
use crate::{
    core::{
        instance_mods,
        paths::{existing_child, file_identity, same_filename},
    },
    schema_dto::generated::instances::{DependencyIssueInfo, DependencyReportInfo},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(PartialEq)]
struct Snapshot {
    root: PathBuf,
    loader: String,
    files: Vec<(PathBuf, u64, [u64; 5])>,
}

impl Snapshot {
    fn capture(root: &Path, loader: &str) -> io::Result<Option<Self>> {
        let mut files = Vec::new();
        if let Some(dir) = instance_mods::optional_mods_dir(root)? {
            for item in fs::read_dir(&dir)? {
                let item = item?;
                if instance_mods::scan::enabled(&item.file_name()) != Some(true)
                    || !item.file_type()?.is_file()
                {
                    continue;
                }
                let path = existing_child(&dir, &item.file_name())?;
                let file = fs::File::open(&path)?;
                let size = file.metadata()?.len();
                let Some(identity) = file_identity(&file, size) else {
                    return Ok(None);
                };
                files.push((path, size, identity));
            }
        }
        files.sort_unstable();
        Ok(Some(Self {
            root: root.into(),
            loader: loader.into(),
            files,
        }))
    }
}

struct Cached {
    snapshot: Snapshot,
    inventory: Arc<Inventory>,
}
static LAST_SCAN: Mutex<Option<Cached>> = Mutex::new(None);

impl Inventory {
    pub(crate) fn for_launch(root: &Path, loader: &str) -> io::Result<Arc<Self>> {
        let Some(snapshot) = Snapshot::capture(root, loader)? else {
            return Self::scan_primary(root, loader).map(Arc::new);
        };
        if let Some(hit) = LAST_SCAN
            .lock()
            .unwrap()
            .as_ref()
            .filter(|c| c.snapshot == snapshot)
        {
            return Ok(hit.inventory.clone());
        }
        let inventory = Arc::new(Self::scan_primary(root, loader)?);
        if Snapshot::capture(root, loader)?.as_ref() != Some(&snapshot) {
            return Err(io::Error::other("检查期间模组文件发生变化，请重新检查。"));
        }
        *LAST_SCAN.lock().unwrap() = Some(Cached {
            snapshot,
            inventory: inventory.clone(),
        });
        Ok(inventory)
    }

    pub(crate) fn report(&self, instance_id: String) -> DependencyReportInfo {
        let mut issues = Vec::new();
        for (id, raw_files) in &self.sources {
            let mut distinct: Vec<String> = Vec::new();
            for name in raw_files {
                if !distinct
                    .iter()
                    .any(|existing| same_filename(existing.as_ref(), name.as_ref()))
                {
                    distinct.push(name.clone());
                }
            }
            if distinct.len() > 1 {
                distinct.sort();
                issues.push(DependencyIssueInfo {
                    kind: "duplicate".into(),
                    severity: "warning".into(),
                    mod_id: id.clone(),
                    dependency_id: String::new(),
                    installed_version: String::new(),
                    required_versions: vec![],
                    files: distinct,
                });
            }
        }
        issues.sort_by(|a, b| (&a.mod_id, &a.files).cmp(&(&b.mod_id, &b.files)));
        DependencyReportInfo {
            instance_id,
            scanned_mods: self.scanned,
            issues,
        }
    }
}
