//! 启动前只读检查。安装事务始终独立扫描，不使用启动缓存。
use super::{Inventory, Requirement, builtin, ranges};
use crate::{
    core::{
        instance_mods,
        paths::{existing_child, file_identity},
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
                if instance_mods::scan::enabled(&item.file_name()).is_none()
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
            return Self::scan(root, loader).map(Arc::new);
        };
        if let Some(hit) = LAST_SCAN
            .lock()
            .unwrap()
            .as_ref()
            .filter(|c| c.snapshot == snapshot)
        {
            return Ok(hit.inventory.clone());
        }
        let inventory = Arc::new(Self::scan(root, loader)?);
        if Snapshot::capture(root, loader)?.as_ref() != Some(&snapshot) {
            return Err(io::Error::other("检查期间模组文件发生变化，请重新检查。"));
        }
        *LAST_SCAN.lock().unwrap() = Some(Cached {
            snapshot,
            inventory: inventory.clone(),
        });
        Ok(inventory)
    }

    fn issue(&self, rule: &Requirement, kind: &str, warning: bool) -> DependencyIssueInfo {
        DependencyIssueInfo {
            kind: kind.into(),
            severity: if warning { "warning" } else { "error" }.into(),
            mod_id: rule.owner.clone(),
            dependency_id: rule.id.clone(),
            required_versions: rule.ranges.clone(),
            installed_version: self.installed_versions(&rule.id),
            files: self.sources.get(&rule.owner).cloned().unwrap_or_default(),
        }
    }

    pub(crate) fn report(&self, instance_id: String) -> DependencyReportInfo {
        let mut issues: Vec<_> = self
            .unmet()
            .map(|(_, rule, kind)| self.issue(rule, kind, false))
            .collect();
        for (rule, warning) in &self.conflicts {
            if builtin(&rule.id) || rule.unless.as_ref().is_some_and(|v| self.unless_matches(v)) {
                continue;
            }
            let Some(versions) = self.ids.get(&rule.id) else {
                continue;
            };
            if rule.ranges.is_empty()
                || rule.ranges.iter().any(|r| {
                    r == "*"
                        || versions
                            .iter()
                            .any(|version| ranges::matches(version, r) == Some(true))
                })
            {
                issues.push(self.issue(
                    rule,
                    if *warning { "conflicts" } else { "breaks" },
                    *warning,
                ));
            }
        }
        for (id, files) in &self.sources {
            if files.len() > 1 {
                issues.push(DependencyIssueInfo {
                    kind: "duplicate".into(),
                    severity: "warning".into(),
                    mod_id: id.clone(),
                    dependency_id: String::new(),
                    installed_version: String::new(),
                    required_versions: vec![],
                    files: files.clone(),
                });
            }
        }
        for file in &self.unreadable {
            issues.push(DependencyIssueInfo {
                kind: "unreadable".into(),
                severity: "warning".into(),
                mod_id: String::new(),
                dependency_id: String::new(),
                installed_version: String::new(),
                required_versions: vec![],
                files: vec![file.clone()],
            });
        }
        for issue in &mut issues {
            issue.files.sort();
        }
        issues.sort_by(|a, b| {
            (&a.severity, &a.mod_id, &a.kind, &a.dependency_id, &a.files).cmp(&(
                &b.severity,
                &b.mod_id,
                &b.kind,
                &b.dependency_id,
                &b.files,
            ))
        });
        DependencyReportInfo {
            instance_id,
            scanned_mods: self.scanned,
            issues,
        }
    }
}
