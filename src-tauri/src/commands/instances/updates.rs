//! 更新检查和预览仅保留在当前进程。调用方只能选择项目，不能提供文件路径或下载地址。
#[cfg(test)]
mod tests;
mod worker;
pub(super) use worker::apply;

use crate::{
    commands::{
        instance_mods::registered_instance_path, maintenance::failure, mod_download::error,
    },
    core::{
        instance_files::Instance,
        mod_sources::{
            self, identify,
            records::{self, Installed},
            updates::{self, Change},
        },
    },
    model::{ApiError, ContentUpdatePreviewInfo, ContentUpdatesInfo},
    schema_dto::generated::operations::{ContentChangeInfo, ContentUpdateInfo},
    state::Backend,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};
use tauri::{AppHandle, Manager};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Clone, PartialEq)]
struct Target {
    id: String,
    revision: u64,
    root: PathBuf,
    fingerprint: [u8; 32],
    game: String,
    loader: String,
}

impl Target {
    fn capture(backend: &Backend, id: &str) -> Result<Self, ApiError> {
        let (path, revision, game, loader) = {
            let data = backend.data.lock().unwrap();
            let path = registered_instance_path(&data, id)?;
            let info = data.state.instances.iter().find(|i| i.id == id).unwrap();
            (
                path,
                data.revisions.instances,
                info.minecraft.clone(),
                info.loader.to_ascii_lowercase(),
            )
        };
        if game.trim().is_empty() || loader.is_empty() {
            return Err(error("CONFLICT", "无法确认实例的游戏版本或加载器。"));
        }
        let instance = Instance::open(&path).map_err(failure)?;
        Ok(Self {
            id: id.into(),
            revision,
            fingerprint: instance.fingerprint().map_err(failure)?,
            root: instance.game,
            game,
            loader,
        })
    }

    fn verify(&self, backend: &Backend) -> Result<(), ApiError> {
        if !Self::capture(backend, &self.id).is_ok_and(|current| &current == self) {
            return Err(error("CONFLICT", "实例已变更，请重新检查更新。"));
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Batch {
    target: Target,
    changes: Vec<Change>,
    expires: OffsetDateTime,
}

impl Batch {
    fn new(target: Target, changes: Vec<Change>) -> Self {
        Self {
            target,
            changes,
            expires: OffsetDateTime::now_utc() + Duration::minutes(10),
        }
    }

    fn validate(&self, backend: &Backend) -> Result<(), ApiError> {
        self.target.verify(backend)?;
        updates::validate(backend.config_dir(), &self.target.root, &self.changes)
            .map_err(|e| error("CONFLICT", e))
    }

    fn select(&self, projects: Option<Vec<String>>) -> Result<Self, ApiError> {
        let mut selected = projects.map(|ids| ids.into_iter().collect::<HashSet<_>>());
        let changes: Vec<_> = self
            .changes
            .iter()
            .filter(|change| {
                selected
                    .as_mut()
                    .is_none_or(|ids| ids.remove(&change.old.project_id))
            })
            .cloned()
            .collect();
        if changes.is_empty() || selected.is_some_and(|ids| !ids.is_empty()) {
            return Err(ApiError::validation(
                "没有可用的更新或包含不可更新的项目。",
                "projects",
                "请重新选择更新项目。",
            ));
        }
        Ok(Self::new(self.target.clone(), changes))
    }
}

#[derive(Default)]
pub(in crate::commands) struct UpdateState {
    checks: HashMap<String, Batch>,
    plans: HashMap<String, Batch>,
    submitted: HashMap<String, (OffsetDateTime, String)>,
}

impl UpdateState {
    fn prune(&mut self) {
        let now = OffsetDateTime::now_utc();
        self.checks.retain(|_, b| b.expires > now);
        self.plans.retain(|_, b| b.expires > now);
        self.submitted.retain(|_, (expires, _)| *expires > now);
    }
}

fn expired() -> ApiError {
    error("PLAN_EXPIRED", "更新检查或计划已过期，请重新检查。")
}

pub(super) async fn blocking<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&Backend) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tauri::async_runtime::spawn_blocking(move || work(&app.state::<Backend>()))
        .await
        .map_err(|e| error("INTERNAL_ERROR", e))?
}

struct Probe {
    old: Installed,
    problem: Option<String>,
}

fn scan(backend: &Backend, id: &str) -> Result<(Target, Vec<Probe>), ApiError> {
    let target = Target::capture(backend, id)?;
    let mut probes: Vec<Probe> = Vec::new();
    let mut positions = HashMap::<String, usize>::new();
    for old in records::list(backend.config_dir(), id).map_err(failure)? {
        let problem = match old.verify(&target.root) {
            Ok(()) => None,
            // 删除或停用后旧记录可能仍在，不能借更新重新安装。
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => Some(e.to_string()),
        };
        if let Some(&index) = positions.get(&old.project_id) {
            probes[index].problem = Some("同一项目存在多个已安装版本，请先处理重复文件。".into());
            continue;
        }
        positions.insert(old.project_id.clone(), probes.len());
        probes.push(Probe { old, problem });
    }
    Ok((target, probes))
}

pub(super) async fn check(app: AppHandle, id: String) -> Result<ContentUpdatesInfo, ApiError> {
    let (target, probes) = blocking(app.clone(), move |backend| scan(backend, &id)).await?;
    query(&app.state::<Backend>(), target, probes).await
}

async fn query(
    backend: &Backend,
    target: Target,
    mut probes: Vec<Probe>,
) -> Result<ContentUpdatesInfo, ApiError> {
    let client = mod_sources::client().map_err(|e| error("NETWORK_ERROR", e.without_url()))?;
    let config = backend.config_dir().to_owned();
    let root = target.root.clone();
    let instance = target.id.clone();
    let known = probes.iter().map(|p| p.old.path.clone()).collect();
    let mut manual = tauri::async_runtime::spawn_blocking(move || {
        identify::Scan::read(&config, &root, &instance, &known)
    })
    .await
    .map_err(|e| error("INTERNAL_ERROR", e))?
    .map_err(failure)?;
    let discovered = manual.resolve(&client, &target.id).await;
    let mut items = Vec::new();
    for (filename, problem) in std::mem::take(&mut manual.issues) {
        items.push(ContentUpdateInfo {
            id: format!("local:{filename}"),
            name: filename,
            before: String::new(),
            after: String::new(),
            available: false,
            origin: Some(
                if problem.is_some() {
                    "failed"
                } else {
                    "unknown"
                }
                .into(),
            ),
            error: problem.unwrap_or_else(|| "未识别模组来源。".into()),
        });
    }
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = manual.save() {
            eprintln!("[mcugl] 无法保存模组识别缓存：{e}");
        }
    })
    .await
    .map_err(|e| error("INTERNAL_ERROR", e))?;
    let mut positions: HashMap<_, _> = probes
        .iter()
        .enumerate()
        .map(|(i, p)| (p.old.project_id.clone(), i))
        .collect();
    for old in discovered {
        if let Some(&index) = positions.get(&old.project_id) {
            let probe = &mut probes[index];
            probe.problem = Some(format!(
                "同一项目存在多个文件（{}、{}），请先处理重复文件。",
                probe.old.filename, old.filename
            ));
        } else {
            positions.insert(old.project_id.clone(), probes.len());
            probes.push(Probe { old, problem: None });
        }
    }
    let mut changes = Vec::new();
    let mut pending = tokio::task::JoinSet::new();
    let mut iter = probes.into_iter();
    loop {
        while pending.len() < 4
            && let Some(probe) = iter.next()
        {
            let client = client.clone();
            let game = target.game.clone();
            let loader = target.loader.clone();
            pending.spawn(async move {
                let result = match probe.problem {
                    Some(reason) => Err(reason),
                    None => updates::lookup(&client, &probe.old, &game, &loader).await,
                };
                (probe.old, result)
            });
        }
        let Some(result) = pending.join_next().await else {
            break;
        };
        let (old, result) = result.map_err(|e| error("INTERNAL_ERROR", e))?;
        let mut item = ContentUpdateInfo {
            origin: Some(if old.discovered { "manual" } else { "managed" }.into()),
            id: old.project_id.clone(),
            name: old.filename.clone(),
            before: old.name.clone(),
            after: String::new(),
            available: false,
            error: String::new(),
        };
        match result {
            Ok(Some(new)) => {
                item.available = true;
                item.after = new.name.clone();
                changes.push(Change { old, new });
            }
            Ok(None) => item.after = "已是最新兼容版本".into(),
            Err(message) => item.error = message,
        }
        items.push(item);
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    changes.sort_by(|a, b| a.old.filename.cmp(&b.old.filename));
    let check_id = uuid::Uuid::new_v4().to_string();
    let minecraft_version = target.game.clone();
    let mut store = backend.mod_downloads.lock().unwrap();
    store.updates.prune();
    store
        .updates
        .checks
        .insert(check_id.clone(), Batch::new(target, changes));
    Ok(ContentUpdatesInfo {
        check_id,
        minecraft_version,
        items,
    })
}

pub(super) fn preview(
    backend: &Backend,
    check_id: &str,
    projects: Option<Vec<String>>,
) -> Result<ContentUpdatePreviewInfo, ApiError> {
    let batch = {
        let mut store = backend.mod_downloads.lock().unwrap();
        store.updates.prune();
        store
            .updates
            .checks
            .get(check_id)
            .ok_or_else(expired)?
            .select(projects)?
    };
    batch.validate(backend)?;
    let mut bytes = 0_i64;
    let mut changes = Vec::new();
    for change in &batch.changes {
        bytes = i64::try_from(change.new.file.size)
            .ok()
            .and_then(|n| bytes.checked_add(n))
            .ok_or_else(|| error("INVALID_FILE", "更新总大小超出范围。"))?;
        changes.push(ContentChangeInfo {
            project: change.old.project_id.clone(),
            before: change.old.name.clone(),
            after: change.new.name.clone(),
            path: crate::core::paths::display_path(&change.destination()),
            old_path: crate::core::paths::display_path(&change.old.path),
        });
    }
    let result = ContentUpdatePreviewInfo {
        plan_id: uuid::Uuid::new_v4().to_string(),
        target_id: batch.target.id.clone(),
        target_revision: batch.target.revision as i64,
        expires_at: batch.expires.format(&Rfc3339).unwrap_or_default(),
        minecraft_version: batch.target.game.clone(),
        bytes,
        changes,
    };
    backend
        .mod_downloads
        .lock()
        .unwrap()
        .updates
        .plans
        .insert(result.plan_id.clone(), batch);
    Ok(result)
}
