//! 资源下载令牌、后台任务和安全落盘。

use std::{
    collections::HashMap,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Manager, State};

use super::{
    download_recovery::{Job, Ticket},
    generated_id, instance_mods, modrinth_pack,
    vanilla::{download_error, finish_install, install_error},
};
use crate::{
    core::{
        file_download::{FileIntegrity, stage_file, verify_file},
        instance_mods as mod_files,
        mod_sources::{ContentKind, ModVersion, archive, download_client, records},
        paths::{same_filename, validate_filename},
        vanilla_download::safe_component,
    },
    model::{ApiError, ResourceKeyInfo, SavedInfo, TaskInfo, TaskProgressInfo},
    runtime::{Data, StateResource},
    schema_dto::generated::tasks::{
        ResourceKeyInfo as TaskResource, TaskInfoError, TaskResultInfo,
    },
    state::Backend,
};

const TOKEN_LIFETIME: Duration = Duration::from_secs(600);

#[derive(Default)]
pub(crate) struct ModDownloadState {
    plans: HashMap<String, (Instant, Vec<ModVersion>)>,
    pub(super) active: HashMap<PathBuf, String>,
    pub(super) updates: super::instances::updates::UpdateState,
}

impl ModDownloadState {
    pub(super) fn busy(&self, destination: &Path) -> Option<&String> {
        self.active.iter().find_map(|(active, task_id)| {
            (active == destination
                || (active.parent() == destination.parent()
                    && active
                        .file_name()
                        .zip(destination.file_name())
                        .is_some_and(|(left, right)| same_filename(left, right))))
            .then_some(task_id)
        })
    }

    pub(super) fn remember(&mut self, versions: Vec<ModVersion>) -> String {
        let token = generated_id("mod-versions");
        let now = Instant::now();
        self.plans
            .retain(|_, (time, _)| now.duration_since(*time) < TOKEN_LIFETIME);
        self.plans.insert(token.clone(), (now, versions));
        token
    }

    fn version(&self, token: &str, version_id: &str) -> Result<ModVersion, ApiError> {
        let (_, versions) = self
            .plans
            .get(token)
            .filter(|(created, _)| created.elapsed() < TOKEN_LIFETIME)
            .ok_or_else(|| error("PLAN_EXPIRED", "版本列表已过期，请重新读取。"))?;
        versions
            .iter()
            .find(|version| version.id == version_id)
            .cloned()
            .ok_or_else(|| error("NOT_FOUND", "该版本不在本次查询结果内。"))
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn queue_content_version(
    app: AppHandle,
    backend: State<'_, Backend>,
    token: String,
    version_id: String,
    mode: Option<String>,
    path: Option<String>,
    instance_id: Option<String>,
    world: Option<String>,
    instance_name: Option<String>,
) -> Result<SavedInfo, ApiError> {
    if !token.starts_with("mod-versions-") {
        return Err(ApiError::unsupported("queue_content_version"));
    }
    let version = backend
        .mod_downloads
        .lock()
        .unwrap()
        .version(&token, &version_id)?;
    match mode.as_deref() {
        Some("instance") if version.kind == ContentKind::Modpack => {
            submit_online_pack(app, backend, version, path, instance_name, None)
        }
        Some("instance") => submit_content(app, backend, version, None, instance_id, world, None),
        Some("local") => {
            let folder = local_folder(path.as_deref())?;
            submit_content(app, backend, version, Some(folder), None, None, None)
        }
        _ => Err(error(
            "UNSUPPORTED",
            "不支持的下载模式，请选择安装到实例或下载到目录。",
        )),
    }
}

fn default_online_pack_name(version: &ModVersion) -> String {
    let raw = version
        .file
        .filename
        .strip_suffix(".mrpack")
        .or_else(|| version.file.filename.strip_suffix(".MRPACK"))
        .unwrap_or(&version.name)
        .trim();
    let cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '-'
            } else {
                ch
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if safe_component(trimmed) {
        trimmed.to_owned()
    } else {
        let fallback = version.id.replace(':', "-");
        if safe_component(&fallback) {
            fallback
        } else {
            "modpack".into()
        }
    }
}

pub(super) fn submit_online_pack(
    app: AppHandle,
    backend: State<'_, Backend>,
    version: ModVersion,
    parent_path: Option<String>,
    instance_name: Option<String>,
    recovery: Option<Ticket>,
) -> Result<SavedInfo, ApiError> {
    let _change = backend.begin_file_change()?;
    if version.kind != ContentKind::Modpack
        || !version
            .kind
            .valid_file(&version.file.filename, &version.file.sha1)
    {
        return Err(error("INVALID_FILE", "整合包文件名或校验值无效。"));
    }
    let name = match instance_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom) => {
            if !safe_component(custom) {
                return Err(ApiError::validation(
                    "无法安装整合包。",
                    "instanceName",
                    "实例名称不能用作目录名。",
                ));
            }
            custom.to_owned()
        }
        None => default_online_pack_name(&version),
    };
    let explicit_parent = parent_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mut store = backend.mod_downloads.lock().unwrap();
    let mut data = backend.data.lock().unwrap();
    let parent = match explicit_parent {
        Some(dir) => local_folder(Some(dir))?,
        None => modrinth_pack::default_pack_parent(&backend, &data)
            .canonicalize()
            .map_err(install_error)?,
    };
    let destination = parent.join(&name);
    if recovery
        .as_ref()
        .is_some_and(|ticket| ticket.target != destination)
    {
        return Err(download_error("CONFLICT", "整合包目标路径已变更。"));
    }
    match fs::symlink_metadata(&destination) {
        Ok(_) => return Err(download_error("CONFLICT", "同名整合包目录已存在。")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(install_error(err)),
    }
    if let Some(task_id) = store.busy(&destination) {
        return Err(error(
            "BUSY",
            format!("此整合包已有安装任务（{task_id}）。"),
        ));
    }
    let ticket = Ticket::start(
        &backend,
        "install-pack",
        recovery,
        Job::OnlinePack {
            version: Box::new(version.clone()),
            destination: destination.clone(),
        },
    )?;
    let id = ticket.id.clone();
    data.tasks.retain(|task| task.id != id);
    let now = timestamp();
    data.tasks.insert(
        0,
        TaskInfo {
            id: id.clone(),
            name: format!("安装整合包 {name}"),
            kind: "installPack".into(),
            instance_id: None,
            status: ticket.status(),
            phase: "waiting".into(),
            created_at: now.clone(),
            updated_at: now,
            ..Default::default()
        },
    );
    store.active.insert(destination.clone(), id.clone());
    let worker_id = id.clone();
    let worker_destination = destination.clone();
    if let Err(failure) = thread::Builder::new()
        .name("online-pack-install".into())
        .spawn(move || {
            let ticket = ticket.bind(&app);
            run_online_pack(&app, &worker_id, &worker_destination, &version, ticket);
        })
    {
        data.tasks.retain(|task| task.id != id);
        store.active.remove(&destination);
        return Err(error("INTERNAL_ERROR", failure));
    }
    data.touch(StateResource::Tasks);
    Ok(SavedInfo::changed(
        format!("已提交整合包安装任务「{name}」。"),
        vec![ResourceKeyInfo {
            kind: "tasks".into(),
            instance_id: None,
        }],
        vec![id],
    ))
}

fn run_online_pack(
    app: &AppHandle,
    task_id: &str,
    destination: &Path,
    version: &ModVersion,
    ticket: Ticket,
) {
    let backend = app.state::<Backend>();
    let result = (|| -> Result<(Vec<TaskResource>, String), ApiError> {
        phase(&backend, task_id, "downloading")?;
        set_byte_progress(&backend, task_id, version.file.size);
        let parent = destination
            .parent()
            .ok_or_else(|| download_error("IO_ERROR", "无法确定整合包父目录。"))?;
        let client =
            download_client().map_err(|failure| error("NETWORK_ERROR", failure.without_url()))?;
        let integrity = FileIntegrity {
            size: Some(version.file.size),
            sha1: &version.file.sha1,
        };
        let staged =
            stage_file(&client, version.file.url.as_str(), parent, &integrity).map_err(io_error)?;
        phase(&backend, task_id, "verifying")?;
        archive::validate(staged.path(), ContentKind::Modpack).map_err(|failure| {
            error("INVALID_ARCHIVE", format!("整合包结构校验失败：{failure}"))
        })?;
        let owner_fp = modrinth_pack::online_fingerprint(&version.file.sha1);
        modrinth_pack::install_archive(
            &backend,
            staged.path(),
            owner_fp,
            None,
            destination,
            task_id,
            &[],
        )
    })();

    let mut store = backend.mod_downloads.lock().unwrap();
    let mut data = backend.data.lock().unwrap();
    store.active.remove(destination);
    let success = result.is_ok();
    let recoverable = ticket.recoverable();
    let cancelled = data
        .tasks
        .iter()
        .any(|task| task.id == task_id && task.status == "cancelling");
    let (finish_res, changed, entity_id) = match result {
        Ok((changed, instance_id)) => (Ok(()), changed, instance_id),
        Err(err) => (Err(err), Vec::new(), String::new()),
    };
    finish_install(&mut data, task_id, entity_id, finish_res, changed);
    if !success
        && !cancelled
        && recoverable
        && let Some(task) = data.tasks.iter_mut().find(|task| task.id == task_id)
    {
        task.phase = super::download_recovery::RETRY_PHASE.into();
    }
    ticket.finish(success, cancelled);
    drop(ticket);
    let tasks = data.tasks.clone();
    drop(data);
    drop(store);
    super::emit(app, super::EVENT_TASKS, tasks);
}

pub(super) fn submit_content(
    app: AppHandle,
    backend: State<'_, Backend>,
    version: ModVersion,
    local_folder: Option<PathBuf>,
    instance_id: Option<String>,
    world: Option<String>,
    recovery: Option<Ticket>,
) -> Result<SavedInfo, ApiError> {
    let _change = backend.begin_file_change()?;
    if !version
        .kind
        .valid_file(&version.file.filename, &version.file.sha1)
    {
        return Err(error("INVALID_FILE", "资源文件名或校验值无效。"));
    }
    let raw_id = if local_folder.is_none() {
        Some(
            instance_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| {
                    ApiError::validation("无法安装资源。", "instanceId", "请选择目标实例。")
                })?,
        )
    } else {
        None
    };
    let target_world = if local_folder.is_none() && version.kind == ContentKind::Datapack {
        Some(
            world
                .as_deref()
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .ok_or_else(|| {
                    ApiError::validation("无法安装数据包。", "world", "请选择目标存档世界。")
                })?
                .to_owned(),
        )
    } else {
        None
    };

    let mut store = backend.mod_downloads.lock().unwrap();
    let (task_kind, label) = version.kind.task();
    let mut data = backend.data.lock().unwrap();
    let (destination, instance, target_label, recover_existing) = if let Some(folder) = local_folder
    {
        (folder.join(&version.file.filename), None, None, false)
    } else {
        let raw_id = raw_id.expect("instance mode has a validated ID");
        if version.kind.folder().is_none() && version.kind != ContentKind::Datapack {
            return Err(ApiError::validation(
                format!("{label}仅支持本地下载。"),
                "mode",
                "请选择下载目录。",
            ));
        }
        check_instance(&data, raw_id, &version)?;
        let (instance_dir, label) = resolve_instance(&data, raw_id)?;
        let root = mod_files::game_dir(&instance_dir)
            .map_err(|failure| instance_mods::file_error("instanceId", failure))?;
        let name = OsStr::new(&version.file.filename);
        let (destination, recover_existing) = if let Some(world_name) = &target_world {
            match &recovery {
                Some(ticket) => mod_files::datapack_recovery_destination(
                    &root,
                    world_name,
                    name,
                    &ticket.target,
                ),
                None => mod_files::datapack_destination(&root, world_name, name)
                    .map(|path| (path, false)),
            }
            .map_err(|failure| instance_mods::file_error("world", failure))?
        } else {
            match &recovery {
                Some(ticket) => {
                    mod_files::recovery_destination(&root, name, version.kind, &ticket.target)
                }
                None => mod_files::content_destination(&root, name, version.kind)
                    .map(|path| (path, false)),
            }
            .map_err(|failure| instance_mods::file_error("filename", failure))?
        };
        let display_target = match &target_world {
            Some(world_name) => format!("{label} / {world_name}"),
            None => label,
        };
        (
            destination,
            Some((raw_id.to_string(), root)),
            Some(display_target),
            recover_existing,
        )
    };
    if let Some(task_id) = store.busy(&destination) {
        return Err(error("BUSY", format!("此文件已有下载任务（{task_id}）。")));
    }
    if recovery.as_ref().is_some_and(|t| t.target != destination) {
        return Err(error("CONFLICT", "资源目标路径已变更。"));
    }
    let ticket = Ticket::start(
        &backend,
        task_kind,
        recovery,
        Job::Content {
            version: Box::new(version.clone()),
            destination: destination.clone(),
            instance_id: raw_id.map(str::to_owned),
            world: target_world.clone(),
        },
    )?;
    let id = ticket.id.clone();
    data.tasks.retain(|task| task.id != id);
    let now = timestamp();
    let task_name = match &target_label {
        Some(target) => format!("安装{label} {} → {target}", version.name),
        None => format!("下载{label} {}", version.name),
    };
    let mut changed = vec![ResourceKeyInfo {
        kind: "tasks".into(),
        instance_id: None,
    }];
    let target_instance_id = instance.as_ref().map(|(id, _)| id.clone());
    if version.kind == ContentKind::Mod
        && let Some(instance_id) = &target_instance_id
    {
        changed.push(instance_mods::resource(instance_id.clone()));
    }
    data.tasks.insert(
        0,
        TaskInfo {
            id: id.clone(),
            name: task_name,
            kind: task_kind.into(),
            instance_id: target_instance_id,
            status: ticket.status(),
            phase: "waiting".into(),
            created_at: now.clone(),
            updated_at: now,
            ..Default::default()
        },
    );
    store.active.insert(destination.clone(), id.clone());
    let worker_id = id.clone();
    let worker_destination = destination.clone();
    if let Err(failure) = thread::Builder::new()
        .name("mod-download".into())
        .spawn(move || {
            let ticket = ticket.bind(&app);
            run(
                &app,
                &worker_id,
                &worker_destination,
                &version,
                instance.as_ref(),
                target_world.as_deref(),
                recover_existing,
                ticket,
            );
        })
    {
        data.tasks.retain(|task| task.id != id);
        store.active.remove(&destination);
        return Err(error("INTERNAL_ERROR", failure));
    }
    data.touch(StateResource::Tasks);
    let message = match target_label {
        Some(target) => format!("已提交{label}安装任务，目标「{target}」。"),
        None => format!("{label}下载已提交。"),
    };
    Ok(SavedInfo::changed(message, changed, vec![id]))
}

fn check_instance(data: &Data, id: &str, version: &ModVersion) -> Result<(), ApiError> {
    let target = data
        .state
        .instances
        .iter()
        .find(|item| item.id == id && !item.is_placeholder)
        .ok_or_else(|| error("NOT_FOUND", "目标实例未登记或已移除，请刷新实例列表。"))?;
    // Fabric、Forge 等不是光影加载器，不能据此推断 Iris 或 OptiFine 已安装。
    let loader = if version.kind == ContentKind::Mod {
        target.loader.as_str()
    } else {
        ""
    };
    if target.minecraft.trim().is_empty() || !version.compatible(&target.minecraft, loader) {
        let label = version.kind.task().1;
        return Err(ApiError::validation(
            format!(
                "{label}版本与实例「{}」（Minecraft {}，{}）不兼容。",
                target.display_name, target.minecraft, target.loader
            ),
            "versionId",
            "请选择支持当前实例的版本，或仅下载到本地。",
        ));
    }
    Ok(())
}

fn resolve_instance(data: &Data, raw_id: &str) -> Result<(PathBuf, String), ApiError> {
    let known = data.state.instances.iter().find(|item| item.id == raw_id);
    let instance_dir = match (raw_id.strip_prefix("local:"), known) {
        (_, Some(item)) if item.is_placeholder => {
            return Err(error("NOT_FOUND", "未找到目标实例。"));
        }
        (Some(path), _) => PathBuf::from(path),
        (None, Some(item)) => {
            validate_filename(OsStr::new(&item.name))
                .map_err(|_| error("NOT_FOUND", "无法定位该实例的本地路径。"))?;
            Path::new(data.state.config.root())
                .join("versions")
                .join(&item.name)
        }
        (None, None) => return Err(error("NOT_FOUND", "未找到目标实例。")),
    };
    data.state
        .config
        .verify_game_path(&instance_dir)
        .map_err(|e| error("CONFLICT", e.to_string()))?;
    if !instance_dir.is_absolute() || !instance_dir.is_dir() {
        return Err(error("NOT_FOUND", "目标实例目录不存在。"));
    }
    let label = known
        .map(|item| item.display_name.clone())
        .unwrap_or_else(|| {
            instance_dir
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or("实例")
                .to_string()
        });
    Ok((instance_dir, label))
}

pub(super) fn local_folder(path: Option<&str>) -> Result<PathBuf, ApiError> {
    let folder = path
        .map(Path::new)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| ApiError::validation("无法下载资源。", "path", "请选择下载目录。"))?;
    let folder = folder.canonicalize().map_err(io_error)?;
    if !folder.is_dir() {
        return Err(ApiError::validation(
            "无法下载资源。",
            "path",
            "目标不是目录。",
        ));
    }
    Ok(folder)
}

#[allow(clippy::too_many_arguments)]
fn run(
    app: &AppHandle,
    task_id: &str,
    destination: &Path,
    version: &ModVersion,
    instance: Option<&(String, PathBuf)>,
    world: Option<&str>,
    recover_existing: bool,
    ticket: Ticket,
) {
    let backend = app.state::<Backend>();
    let result = if let Some((id, root)) = instance
        && version.kind == ContentKind::Mod
        && !recover_existing
    {
        install_mod(&backend, task_id, id, root, version)
    } else {
        stage_and_publish(
            &backend,
            task_id,
            destination,
            version,
            instance.map(|(_, root)| root.as_path()),
            world,
            recover_existing,
        )
        .and_then(|()| {
            if let Some((id, _)) = instance {
                save_install_record(backend.config_dir(), id, destination, version)?;
            }
            Ok(())
        })
    };
    let mut store = backend.mod_downloads.lock().unwrap();
    let mut data = backend.data.lock().unwrap();
    store.active.remove(destination);
    let Some(task) = data.tasks.iter_mut().find(|task| task.id == task_id) else {
        return;
    };
    let success = result.is_ok();
    let cancelled = task.status == "cancelling";
    if cancelled {
        task.status = "cancelled".into();
    } else if let Err(failure) = result {
        task.status = "failed".into();
        task.error = Some(TaskInfoError {
            code: failure.code,
            message: format!(
                "{}「{}」：{}",
                version.kind.task().1,
                version.file.filename,
                failure.message
            ),
            retryable: failure.retryable,
            field_errors: failure.field_errors,
        });
    } else {
        task.status = "succeeded".into();
        let total = task
            .progress
            .as_ref()
            .filter(|p| p.unit == "bytes")
            .and_then(|p| p.total)
            .unwrap_or(version.file.size);
        task.progress = Some(TaskProgressInfo {
            completed: total,
            total: Some(total),
            unit: "bytes".into(),
            bytes_per_sec: None,
        });
        task.result = Some(TaskResultInfo {
            changed: instance
                .filter(|_| version.kind == ContentKind::Mod)
                .into_iter()
                .map(|(id, _)| TaskResource {
                    kind: "instanceMods".into(),
                    instance_id: Some(id.clone()),
                })
                .collect(),
            entity_ids: vec![version.id.clone()],
        });
    }
    task.phase = if !success && !cancelled && ticket.recoverable() {
        super::download_recovery::RETRY_PHASE.into()
    } else {
        task.status.clone()
    };
    ticket.finish(success, cancelled);
    drop(ticket);
    task.updated_at = timestamp();
    data.touch(StateResource::Tasks);
    let tasks = data.tasks.clone();
    drop(data);
    drop(store);
    super::emit(app, super::EVENT_TASKS, tasks);
}

fn install_mod(
    backend: &Backend,
    task_id: &str,
    id: &str,
    root: &Path,
    version: &ModVersion,
) -> Result<(), ApiError> {
    use crate::core::mod_sources::{dependencies, updates};
    phase(backend, task_id, "downloading")?;
    let target = || {
        let data = backend.data.lock().unwrap();
        check_instance(&data, id, version)?;
        let (dir, _) = resolve_instance(&data, id)?;
        if mod_files::game_dir(&dir).map_err(io_error)? != root {
            return Err(error("CONFLICT", "实例目录已变更。"));
        }
        let item = data
            .state
            .instances
            .iter()
            .find(|i| i.id == id)
            .expect("已检查目标实例");
        Ok((item.minecraft.clone(), item.loader.to_ascii_lowercase()))
    };
    let (game, loader) = target()?;
    let mut plan = dependencies::resolve(root, version, &game, &loader).map_err(io_error)?;
    plan.missing.push(version.clone());
    let total_bytes = plan
        .missing
        .iter()
        .try_fold(0u64, |sum, item| sum.checked_add(item.file.size))
        .ok_or_else(|| error("INVALID_DATA", "模组与依赖文件总大小超出范围。"))?;
    set_byte_progress(backend, task_id, total_bytes);
    let client = download_client().map_err(|e| error("NETWORK_ERROR", e.without_url()))?;
    let files = updates::stage_versions(
        &client,
        root,
        &plan.missing.iter().collect::<Vec<_>>(),
        |_| crate::core::file_download::task::wait(),
    )
    .map_err(io_error)?;
    phase(backend, task_id, "verifying")?;
    // 暂停等待期间不能持有文件维护锁。
    phase(backend, task_id, "committing")?;
    let _guard = backend.begin_file_change()?;
    if target()? != (game, loader.clone()) {
        return Err(error("CONFLICT", "实例版本已变更。"));
    }
    let warnings = dependencies::commit(backend.config_dir(), id, root, &loader, &plan, files)
        .map_err(io_error)?;
    let mut data = backend.data.lock().unwrap();
    for warning in warnings {
        data.log(&warning);
    }
    data.touch(StateResource::InstanceMods);
    Ok(())
}

fn save_install_record(
    config: &Path,
    id: &str,
    destination: &Path,
    version: &ModVersion,
) -> Result<(), ApiError> {
    records::save(config, id, destination, version).map_err(|failure| {
        error(
            "IO_ERROR",
            format!("资源文件已就位，但写入安装记录失败：{failure}"),
        )
    })
}

fn set_byte_progress(backend: &Backend, task_id: &str, total: u64) {
    if total == 0 {
        return;
    }
    let mut data = backend.data.lock().unwrap();
    if let Some(task) = data.tasks.iter_mut().find(|task| task.id == task_id) {
        task.progress = Some(TaskProgressInfo {
            completed: 0,
            total: Some(total),
            unit: "bytes".into(),
            bytes_per_sec: None,
        });
        task.updated_at = timestamp();
        data.touch(StateResource::Tasks);
    }
}

fn stage_and_publish(
    backend: &Backend,
    task_id: &str,
    destination: &Path,
    version: &ModVersion,
    instance_root: Option<&Path>,
    world: Option<&str>,
    recover_existing: bool,
) -> Result<(), ApiError> {
    backend
        .data
        .lock()
        .unwrap()
        .state
        .config
        .verify_game_path(destination)
        .map_err(io_error)?;
    phase(backend, task_id, "downloading")?;
    set_byte_progress(backend, task_id, version.file.size);
    let file = &version.file;
    let integrity = FileIntegrity {
        size: Some(file.size),
        sha1: &file.sha1,
    };
    let validate = |path: &Path| {
        archive::validate(path, version.kind)
            .map_err(|failure| error("INVALID_ARCHIVE", format!("压缩包结构校验失败：{failure}")))
    };
    if recover_existing && let Some(root) = instance_root {
        phase(backend, task_id, "verifying")?;
        let (existing, present) = if let Some(world_name) = world {
            mod_files::datapack_recovery_destination(
                root,
                world_name,
                OsStr::new(&file.filename),
                destination,
            )
            .map_err(|failure| instance_mods::file_error("world", failure))?
        } else {
            mod_files::recovery_destination(
                root,
                OsStr::new(&file.filename),
                version.kind,
                destination,
            )
            .map_err(|failure| instance_mods::file_error("filename", failure))?
        };
        if present {
            verify_file(&existing, &integrity).map_err(|failure| {
                if failure.kind() == io::ErrorKind::InvalidData {
                    error("CONFLICT", "已存在的实例资源与待恢复文件不一致。")
                } else {
                    io_error(failure)
                }
            })?;
            validate(&existing)?;
            phase(backend, task_id, "committing")?;
            if version.kind == ContentKind::Mod {
                backend
                    .data
                    .lock()
                    .unwrap()
                    .touch(StateResource::InstanceMods);
            }
            return Ok(());
        }
    }
    if instance_root.is_none() {
        match fs::symlink_metadata(destination) {
            Ok(metadata) if metadata.is_file() && verify_file(destination, &integrity).is_ok() => {
                validate(destination)?;
                return phase(backend, task_id, "committing");
            }
            Ok(_) => return Err(error("CONFLICT", "目标目录已有同名文件。")),
            Err(failure) if failure.kind() == io::ErrorKind::NotFound => {}
            Err(failure) => return Err(io_error(failure)),
        }
    }
    let folder = destination.parent().expect("validated absolute path");
    let client =
        download_client().map_err(|failure| error("NETWORK_ERROR", failure.without_url()))?;
    let staged = match (instance_root, world) {
        (Some(root), Some(world_name)) => {
            mod_files::stage_datapack(root, world_name, &client, file.url.as_str(), &integrity)
        }
        (Some(root), None) => {
            mod_files::stage_install(root, version.kind, &client, file.url.as_str(), &integrity)
        }
        (None, _) => stage_file(&client, file.url.as_str(), folder, &integrity),
    }
    .map_err(io_error)?;
    phase(backend, task_id, "verifying")?;
    validate(staged.path())?;
    phase(backend, task_id, "committing")?;
    if let Some(root) = instance_root {
        let mut data = backend.data.lock().unwrap();
        data.state
            .config
            .verify_game_path(destination)
            .map_err(io_error)?;
        if let Some(world_name) = world {
            mod_files::publish_datapack(root, world_name, destination, staged)
                .map_err(|failure| instance_mods::file_error("world", failure))?;
        } else {
            mod_files::publish(root, version.kind, destination, staged)
                .map_err(|failure| instance_mods::file_error("filename", failure))?;
        }
        if version.kind == ContentKind::Mod {
            data.touch(StateResource::InstanceMods);
        }
        return Ok(());
    }
    staged
        .persist_noclobber(destination)
        .map_err(|failure| io_error(failure.error))?;
    Ok(())
}

pub(super) fn phase(backend: &Backend, task_id: &str, phase: &str) -> Result<(), ApiError> {
    loop {
        let mut data = backend.data.lock().unwrap();
        let task = data
            .tasks
            .iter_mut()
            .find(|task| task.id == task_id)
            .ok_or_else(|| error("NOT_FOUND", "下载任务不存在。"))?;
        match task.status.as_str() {
            "cancelling" => return Err(error("CONFLICT", "资源下载已取消。")),
            "paused" => {
                drop(data);
                thread::sleep(Duration::from_millis(100));
            }
            _ => {
                task.status = "running".into();
                task.phase = phase.into();
                task.updated_at = timestamp();
                data.touch(StateResource::Tasks);
                return Ok(());
            }
        }
    }
}

pub(super) fn timestamp() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

pub(super) fn io_error(failure: io::Error) -> ApiError {
    let code = match failure.kind() {
        io::ErrorKind::AlreadyExists => "CONFLICT",
        io::ErrorKind::InvalidData => "INTEGRITY_ERROR",
        _ if failure
            .get_ref()
            .is_some_and(|source| source.is::<reqwest::Error>()) =>
        {
            "NETWORK_ERROR"
        }
        _ => "IO_ERROR",
    };
    error(code, failure)
}

pub(super) fn error(code: &str, failure: impl std::fmt::Display) -> ApiError {
    ApiError {
        code: code.into(),
        message: failure.to_string(),
        retryable: matches!(code, "NETWORK_ERROR" | "INTERNAL_ERROR" | "IO_ERROR"),
        field_errors: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    use super::*;
    use crate::core::mod_sources::ModFile;
    use sha1::{Digest, Sha1};

    fn sample_jar() -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"{}").unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn recovery_validates_existing_instance_file_and_retries_only_recording() {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().join("game");
        let instance_dir = game.join("versions/test");
        fs::create_dir_all(&instance_dir).unwrap();
        let backend = Backend::open(temp.path().join("config"), || Ok(game.clone())).unwrap();
        backend.data.lock().unwrap().tasks.push(TaskInfo {
            id: "task".into(),
            status: "queued".into(),
            ..Default::default()
        });
        let root = mod_files::game_dir(&instance_dir).unwrap();
        let name = OsStr::new("mod.jar");
        let destination = mod_files::content_destination(&root, name, ContentKind::Mod).unwrap();
        let jar = sample_jar();
        let mut version = sample_version();
        version.file.filename = "mod.jar".into();
        version.file.url = "http://127.0.0.1:0/no-network".parse().unwrap();
        version.file.size = jar.len() as u64;
        version.file.sha1 = format!("{:x}", Sha1::digest(&jar));

        fs::write(&destination, &jar).unwrap();
        assert_eq!(
            mod_files::content_destination(&root, name, ContentKind::Mod)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            mod_files::recovery_destination(&root, name, ContentKind::Mod, &destination).unwrap(),
            (destination.clone(), true)
        );
        let recover = || {
            stage_and_publish(
                &backend,
                "task",
                &destination,
                &version,
                Some(&root),
                None,
                true,
            )
        };
        let record_dir = backend.config_dir().join("content-installs");
        fs::write(&record_dir, b"blocked").unwrap();
        recover().unwrap();
        let record_error =
            save_install_record(backend.config_dir(), "instance", &destination, &version)
                .unwrap_err();
        assert_eq!(record_error.code, "IO_ERROR");
        assert!(record_error.retryable);
        fs::remove_file(&record_dir).unwrap();
        recover().unwrap();
        save_install_record(backend.config_dir(), "instance", &destination, &version).unwrap();
        assert_eq!(fs::read_dir(&record_dir).unwrap().count(), 1);
        assert_eq!(fs::read(&destination).unwrap(), jar);
        let mut different = jar.clone();
        different[0] ^= 1;
        fs::write(&destination, &different).unwrap();
        assert_eq!(recover().unwrap_err().code, "CONFLICT");
        assert_eq!(fs::read(&destination).unwrap(), different);

        // Correct size/digest alone cannot authorize an invalid archive.
        let mut malformed = version.clone();
        let invalid_archive = b"not an archive";
        fs::write(&destination, invalid_archive).unwrap();
        malformed.file.size = invalid_archive.len() as u64;
        malformed.file.sha1 = format!("{:x}", Sha1::digest(invalid_archive));
        let failure = stage_and_publish(
            &backend,
            "task",
            &destination,
            &malformed,
            Some(&root),
            None,
            true,
        )
        .unwrap_err();
        assert_eq!(failure.code, "INVALID_ARCHIVE");
    }

    #[test]
    fn recovery_rejects_foreign_target_and_case_alias() {
        let temp = tempfile::tempdir().unwrap();
        let instance_dir = temp.path().join("versions/test");
        fs::create_dir_all(&instance_dir).unwrap();
        let root = mod_files::game_dir(&instance_dir).unwrap();
        let name = OsStr::new("mod.jar");
        let target = mod_files::content_destination(&root, name, ContentKind::Mod).unwrap();
        let foreign = temp.path().join("mod.jar");
        assert_eq!(
            mod_files::recovery_destination(&root, name, ContentKind::Mod, &foreign)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists,
        );
        let alias = target.with_file_name("MOD.jar");
        fs::write(&alias, sample_jar()).unwrap();
        let resolved = mod_files::recovery_destination(&root, name, ContentKind::Mod, &target);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        assert_eq!(resolved.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        assert_eq!(resolved.unwrap(), (target, false));
        assert!(alias.is_file());
    }

    #[test]
    fn matching_digest_does_not_bypass_structure_checks() {
        let dir = tempfile::tempdir().unwrap();
        let backend =
            Backend::open(dir.path().join("config"), || Ok(dir.path().join("game"))).unwrap();
        backend.data.lock().unwrap().tasks.push(TaskInfo {
            id: "task".into(),
            status: "queued".into(),
            ..Default::default()
        });
        let mut version = sample_version();
        version.kind = ContentKind::Shader;
        version.file.sha1 = format!("{:x}", Sha1::digest(b"abc"));
        let path = dir.path().join("pack.zip");
        fs::write(&path, b"abc").unwrap();
        let failure =
            stage_and_publish(&backend, "task", &path, &version, None, None, false).unwrap_err();
        assert_eq!(failure.code, "INVALID_ARCHIVE");
        assert_eq!(fs::read(path).unwrap(), b"abc");
        assert!(!backend.config_dir().join("content-installs").exists());
    }

    #[test]
    fn task_types_are_unique_and_install_records_do_not_expose_urls() {
        let kinds = [
            ContentKind::Mod,
            ContentKind::Modpack,
            ContentKind::Resourcepack,
            ContentKind::Shader,
            ContentKind::Datapack,
        ];
        let mut seen = std::collections::HashSet::new();
        for kind in kinds {
            assert!(seen.insert(kind.task().0));
            assert!(!kind.task().1.is_empty());
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.zip");
        let mut version = sample_version();
        version.kind = ContentKind::Resourcepack;
        for id in ["modrinth:old", "modrinth:new"] {
            version.id = id.into();
            records::save(dir.path(), "instance", &path, &version).unwrap();
        }
        let mut files = fs::read_dir(dir.path().join("content-installs")).unwrap();
        let text = fs::read_to_string(files.next().unwrap().unwrap().path()).unwrap();
        assert!(files.next().is_none());
        let record: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(record["versionId"], "modrinth:new");
        assert_eq!(record["category"], "resourcepack");
        assert_eq!(record["instanceId"], "instance");
        assert_eq!(record["provider"], "modrinth");
        assert!(!text.contains("secret"));
    }

    #[test]
    fn recovery_rejects_private_or_modified_download_addresses() {
        let mut version = sample_version();
        version.file.url = "https://cdn.modrinth.com/test.jar?token=secret"
            .parse()
            .unwrap();
        assert!(serde_json::to_string(&version).is_err());
        version.file.url = "https://cdn.modrinth.com/test.jar".parse().unwrap();
        let stored = serde_json::to_string(&version).unwrap();
        assert_eq!(
            serde_json::from_str::<ModVersion>(&stored)
                .unwrap()
                .file
                .url,
            version.file.url
        );
        assert!(
            serde_json::from_str::<ModVersion>(&stored.replace("cdn.modrinth.com", "example.org"))
                .is_err()
        );
    }

    fn sample_version() -> ModVersion {
        ModVersion {
            kind: ContentKind::Mod,
            project_id: "modrinth:abc".into(),
            id: "modrinth:v".into(),
            name: "Example".into(),
            file: ModFile {
                filename: "pack.zip".into(),
                url: reqwest::Url::parse("https://example.org/pack.zip?token=secret").unwrap(),
                size: 3,
                sha1: "a".repeat(40),
            },
            game_versions: vec!["1.21.4".into()],
            loaders: vec!["Fabric".into()],
            version_type: "release".into(),
            required: vec![],
            published: None,
        }
    }

    #[test]
    fn resolves_explicit_instance_ids_and_labels() {
        let directory = tempfile::tempdir().unwrap();
        let game = directory.path().join("game");
        let backend = Backend::open(directory.path().join("data"), || Ok(game.clone())).unwrap();
        let instance_dir = game.join("versions").join("test");
        fs::create_dir_all(&instance_dir).unwrap();
        let mut data = backend.data.lock().unwrap();
        data.state.instances.push(crate::model::InstanceInfo {
            id: "registered".into(),
            name: "test".into(),
            display_name: "Test instance".into(),
            minecraft: "1.21.4".into(),
            loader: "fabric".into(),
            mods: 0,
            updates: 0,
            is_placeholder: false,
        });
        let mut version = sample_version();
        assert!(check_instance(&data, "registered", &version).is_ok());
        assert!(check_instance(&data, "missing", &version).is_err());
        version.loaders = vec!["forge".into()];
        assert!(check_instance(&data, "registered", &version).is_err());
        version.kind = ContentKind::Shader;
        version.loaders = vec!["iris".into()];
        assert!(check_instance(&data, "registered", &version).is_ok());
        version.game_versions = vec!["1.21.1".into()];
        assert!(check_instance(&data, "registered", &version).is_err());
        let (path, label) = resolve_instance(&data, "registered").unwrap();
        assert_eq!(path, instance_dir);
        assert_eq!(label, "Test instance");

        let local_id = format!("local:{}", instance_dir.display());
        let (path, label) = resolve_instance(&data, &local_id).unwrap();
        assert_eq!(path, instance_dir);
        assert_eq!(label, "test");
        assert_eq!(
            resolve_instance(&data, "missing").unwrap_err().code,
            "NOT_FOUND"
        );
    }

    #[test]
    fn publishes_verified_file_and_preserves_conflicts() {
        let directory = tempfile::tempdir().unwrap();
        let backend = Backend::open(directory.path().join("data"), || {
            Ok(directory.path().join("game"))
        })
        .unwrap();
        backend.data.lock().unwrap().tasks.push(TaskInfo {
            id: "task".into(),
            status: "queued".into(),
            ..Default::default()
        });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mod.jar", listener.local_addr().unwrap());
        let jar = sample_jar();
        let payload = jar.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.extend(byte);
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            )
            .unwrap();
            stream.write_all(&payload).unwrap();
        });
        let version = ModVersion {
            kind: ContentKind::Mod,
            project_id: "provider:project".into(),
            id: "provider:version".into(),
            name: "Example mod".into(),
            file: ModFile {
                filename: "mod.jar".into(),
                url: reqwest::Url::parse(&url).unwrap(),
                size: jar.len() as u64,
                sha1: format!("{:x}", Sha1::digest(&jar)),
            },
            game_versions: vec!["1.21.4".into()],
            loaders: vec!["fabric".into()],
            version_type: "release".into(),
            required: vec![],
            published: None,
        };
        let destination = directory.path().join("mod.jar");
        fs::write(&destination, b"old").unwrap();
        let failure =
            stage_and_publish(&backend, "task", &destination, &version, None, None, false)
                .unwrap_err();
        assert_eq!(failure.code, "CONFLICT");
        assert_eq!(fs::read(&destination).unwrap(), b"old");

        fs::remove_file(&destination).unwrap();
        stage_and_publish(&backend, "task", &destination, &version, None, None, false).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), jar);
        server.join().unwrap();
    }
    #[test]
    fn installs_only_after_verification_and_preserves_an_existing_jar() {
        let directory = tempfile::tempdir().unwrap();
        let backend = Backend::open(directory.path().join("data"), || {
            Ok(directory.path().join("game"))
        })
        .unwrap();
        backend.data.lock().unwrap().tasks.push(TaskInfo {
            id: "task".into(),
            status: "queued".into(),
            ..Default::default()
        });
        let game = directory.path().join("game");
        let version_dir = game.join("versions").join("test");
        fs::create_dir_all(&version_dir).unwrap();
        let root = mod_files::game_dir(&version_dir).unwrap();
        let destination =
            mod_files::install_destination(&root, std::ffi::OsStr::new("mod.jar")).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mod.jar", listener.local_addr().unwrap());
        let jar = sample_jar();
        let payload = jar.clone();
        let server = thread::spawn(move || {
            for bytes in [b"bad".as_slice(), &payload, &payload] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.extend(byte);
                }
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                )
                .unwrap();
                stream.write_all(bytes).unwrap();
            }
        });
        let version = ModVersion {
            kind: ContentKind::Mod,
            project_id: "provider:project".into(),
            id: "provider:version".into(),
            name: "Example mod".into(),
            file: ModFile {
                filename: "mod.jar".into(),
                url: reqwest::Url::parse(&url).unwrap(),
                size: jar.len() as u64,
                sha1: format!("{:x}", Sha1::digest(&jar)),
            },
            game_versions: vec!["1.21.4".into()],
            loaders: vec!["fabric".into()],
            version_type: "release".into(),
            required: vec![],
            published: None,
        };
        let install = || {
            stage_and_publish(
                &backend,
                "task",
                &destination,
                &version,
                Some(&root),
                None,
                false,
            )
        };
        assert_eq!(install().unwrap_err().code, "INTEGRITY_ERROR");
        assert_eq!(
            fs::read_dir(destination.parent().unwrap()).unwrap().count(),
            0
        );
        let before = backend.data.lock().unwrap().revisions.instance_mods;
        install().unwrap();
        assert_eq!(
            backend.data.lock().unwrap().revisions.instance_mods,
            before + 1
        );
        assert_eq!(install().unwrap_err().code, "CONFLICT");
        assert_eq!(fs::read(&destination).unwrap(), jar);
        assert_eq!(
            fs::read_dir(destination.parent().unwrap()).unwrap().count(),
            1
        );
        server.join().unwrap();
    }

    fn sample_datapack() -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        zip.start_file("pack.mcmeta", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"{"pack":{"pack_format":48,"description":"demo"}}"#)
            .unwrap();
        zip.start_file(
            "data/demo/function/tick.mcfunction",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(b"say hi\n").unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn installs_datapack_into_selected_world_and_verifies_record() {
        let directory = tempfile::tempdir().unwrap();
        let game = directory.path().join("game");
        let version_dir = game.join("versions").join("test");
        fs::create_dir_all(&version_dir).unwrap();
        let world_dir = game.join("saves").join("MyWorld");
        fs::create_dir_all(&world_dir).unwrap();
        fs::write(world_dir.join("level.dat"), b"stub").unwrap();
        let backend = Backend::open(directory.path().join("data"), || Ok(game.clone())).unwrap();
        backend.data.lock().unwrap().tasks.push(TaskInfo {
            id: "task".into(),
            status: "queued".into(),
            ..Default::default()
        });
        let root = mod_files::game_dir(&version_dir).unwrap();
        let destination =
            mod_files::datapack_destination(&root, "MyWorld", OsStr::new("dp.zip")).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/dp.zip", listener.local_addr().unwrap());
        let dp = sample_datapack();
        let payload = dp.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.extend(byte);
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            )
            .unwrap();
            stream.write_all(&payload).unwrap();
        });

        let version = ModVersion {
            kind: ContentKind::Datapack,
            project_id: "modrinth:dp1".into(),
            id: "modrinth:dpv1".into(),
            name: "Demo Datapack".into(),
            file: ModFile {
                filename: "dp.zip".into(),
                url: reqwest::Url::parse(&url).unwrap(),
                size: dp.len() as u64,
                sha1: format!("{:x}", Sha1::digest(&dp)),
            },
            game_versions: vec!["1.21.4".into()],
            loaders: vec!["datapack".into()],
            version_type: "release".into(),
            required: vec![],
            published: None,
        };

        stage_and_publish(
            &backend,
            "task",
            &destination,
            &version,
            Some(&root),
            Some("MyWorld"),
            false,
        )
        .unwrap();
        save_install_record(backend.config_dir(), "inst-1", &destination, &version).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), dp);
        let listed = records::list(backend.config_dir(), "inst-1").unwrap();
        assert_eq!(listed.len(), 1);
        listed[0].verify(&root).unwrap();
        server.join().unwrap();
    }
}
