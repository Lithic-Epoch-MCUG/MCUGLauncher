//! Minecraft 原版和加载器的版本查询与安装任务。

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use tauri::{AppHandle, Manager, State};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::download_recovery::{Job, Ticket};
use crate::{
    core::{
        file_download::DownloadClient,
        forge,
        game_sources::available_versions,
        meta_loader::MetaLoader,
        neoforge,
        vanilla_download::{
            VersionTarget, download_vanilla_as, owns_published_version, safe_component,
        },
        wiki_themes::load_or_refresh_themes,
    },
    local_instances,
    model::{
        ApiError, LoaderListInfo, ResourceKeyInfo, SavedInfo, TaskInfo, TaskProgressInfo,
        VanillaVersionInfo,
    },
    runtime::StateResource,
    schema_dto::generated::tasks::{
        ResourceKeyInfo as TaskResourceKey, TaskInfoError, TaskResultInfo,
    },
    state::Backend,
};

/// 读取原版版本清单。
#[tauri::command]
pub async fn list_vanilla_versions() -> Result<Vec<VanillaVersionInfo>, ApiError> {
    tauri::async_runtime::spawn_blocking(|| {
        let client = minecraft_client()?;
        Ok(available_versions(&client)
            .map_err(|error| download_error("NETWORK_ERROR", error))?
            .into_iter()
            .map(|version| VanillaVersionInfo {
                id: version.id,
                type_: version.kind,
                released: version.release_time,
            })
            .collect())
    })
    .await
    .map_err(|error| download_error("INTERNAL_ERROR", error))?
}

/// 从本地缓存或中文 Minecraft Wiki 读取原版版本主题映射。
#[tauri::command]
pub async fn list_vanilla_themes(
    app: AppHandle,
    force_refresh: Option<bool>,
) -> Result<BTreeMap<String, String>, ApiError> {
    let cache_dir = crate::portable::area(app.state::<Backend>().config_dir(), "cache");
    let cache_path = cache_dir.join("vanilla_themes_v3.json");
    let force = force_refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        load_or_refresh_themes(&cache_path, force)
            .map_err(|error| download_error("NETWORK_ERROR", error))
    })
    .await
    .map_err(|error| download_error("INTERNAL_ERROR", error))?
}

/// 提交原版安装任务；未指定 `instance_name` 时默认以版本 ID 作为目标实例名。
#[tauri::command]
pub fn install_vanilla(
    app: AppHandle,
    backend: State<'_, Backend>,
    minecraft_version: String,
    instance_name: Option<String>,
) -> Result<SavedInfo, ApiError> {
    if !safe_component(&minecraft_version) {
        return Err(ApiError::validation(
            "无法安装原版。",
            "minecraftVersion",
            "版本 ID 无效。",
        ));
    }
    let instance_name = normalize_instance_name(instance_name, "无法安装原版。")?;
    submit_install(
        app,
        backend,
        VersionInstall::Vanilla {
            version: minecraft_version,
            instance_name,
        },
        None,
    )
}

#[tauri::command]
pub async fn list_loaders(
    minecraft_version: String,
    loader: String,
) -> Result<LoaderListInfo, ApiError> {
    let Some(kind) = Loader::parse(&loader) else {
        return Err(ApiError::unsupported("list_loaders"));
    };
    if !safe_component(&minecraft_version) {
        return Err(ApiError::validation(
            "无法读取加载器列表。",
            "minecraftVersion",
            "版本 ID 无效。",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let client = minecraft_client()?;
        let versions = match kind {
            Loader::NeoForge => neoforge::list_versions(&client, &minecraft_version),
            Loader::Forge => forge::list_versions(&client, &minecraft_version),
            Loader::Meta(loader) => loader.list_versions(&client, &minecraft_version),
        }
        .unwrap_or_else(|error| {
            eprintln!("[mcugl] 无法读取 {loader} 版本：{error}");
            Vec::new()
        });
        Ok(LoaderListInfo {
            minecraft_version,
            loader,
            versions,
        })
    })
    .await
    .map_err(|error| download_error("INTERNAL_ERROR", error))?
}

#[tauri::command]
pub fn install_loader(
    app: AppHandle,
    backend: State<'_, Backend>,
    minecraft_version: String,
    loader: String,
    loader_version: String,
    instance_name: Option<String>,
) -> Result<SavedInfo, ApiError> {
    let kind = Loader::parse(&loader).ok_or_else(|| ApiError::unsupported("install_loader"))?;
    if !safe_component(&minecraft_version)
        || !safe_component(&loader_version)
        || !kind.compatible(&minecraft_version, &loader_version)
    {
        return Err(ApiError::validation(
            format!("无法安装 {}。", kind.name()),
            "loaderVersion",
            "该加载器版本与 Minecraft 版本不兼容。",
        ));
    }
    let instance_name =
        normalize_instance_name(instance_name, &format!("无法安装 {}。", kind.name()))?;
    if instance_name
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case(&minecraft_version))
    {
        return Err(ApiError::validation(
            format!("无法安装 {}。", kind.name()),
            "instanceName",
            "带加载器的实例名称不能与原版版本号相同。",
        ));
    }
    submit_install(
        app,
        backend,
        VersionInstall::Modded {
            kind,
            minecraft_version,
            loader_version,
            instance_name,
        },
        None,
    )
}

fn normalize_instance_name(
    raw: Option<String>,
    error_message: &str,
) -> Result<Option<String>, ApiError> {
    let Some(name) = raw
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    if !safe_component(name) {
        return Err(ApiError::validation(
            error_message,
            "instanceName",
            "实例名称包含非法字符或不能用作目录名。",
        ));
    }
    Ok(Some(name.to_owned()))
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) enum Loader {
    NeoForge,
    Forge,
    Meta(MetaLoader),
}

impl Loader {
    fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "neoforge" => Some(Self::NeoForge),
            "forge" => Some(Self::Forge),
            "fabric" => Some(Self::Meta(MetaLoader::Fabric)),
            "quilt" => Some(Self::Meta(MetaLoader::Quilt)),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::NeoForge => "NeoForge",
            Self::Forge => "Forge",
            Self::Meta(loader) => loader.name(),
        }
    }

    fn compatible(self, game: &str, version: &str) -> bool {
        match self {
            Self::NeoForge => neoforge::compatible(game, version),
            Self::Forge => forge::supports_game(game) && forge::valid_version(version),
            Self::Meta(_) => true,
        }
    }

    fn profile_id(self, game: &str, version: &str) -> String {
        match self {
            Self::NeoForge => neoforge::profile_id(version),
            Self::Forge => forge::profile_id(game, version),
            Self::Meta(loader) => loader.profile_id(game, version),
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) enum VersionInstall {
    Vanilla {
        version: String,
        instance_name: Option<String>,
    },
    Modded {
        kind: Loader,
        minecraft_version: String,
        loader_version: String,
        instance_name: Option<String>,
    },
}

pub(super) fn submit_install(
    app: AppHandle,
    backend: State<'_, Backend>,
    request: VersionInstall,
    recovery: Option<Ticket>,
) -> Result<SavedInfo, ApiError> {
    let _change = backend.begin_file_change()?;
    let recovering = recovery.is_some();
    let version_id = request.profile();
    if recovery.is_some() {
        let valid = match &request {
            VersionInstall::Vanilla { version, .. } => safe_component(version),
            VersionInstall::Modded {
                kind,
                minecraft_version,
                loader_version,
                ..
            } => {
                safe_component(minecraft_version)
                    && safe_component(loader_version)
                    && kind.compatible(minecraft_version, loader_version)
                    && !version_id.eq_ignore_ascii_case(minecraft_version)
            }
        };
        if !valid || !safe_component(&version_id) {
            return Err(download_error("CONFLICT", "安装参数或游戏目录已变更。"));
        }
    }
    let (kind, title) = match &request {
        VersionInstall::Vanilla {
            version,
            instance_name,
        } => {
            let title = match instance_name {
                Some(name) if name != version => format!("安装 Minecraft {version}（{name}）"),
                _ => format!("安装 Minecraft {version}"),
            };
            ("installVanilla", title)
        }
        VersionInstall::Modded {
            kind,
            loader_version,
            instance_name,
            ..
        } => {
            let title = match instance_name {
                Some(name) => format!("安装 {} {loader_version}（{name}）", kind.name()),
                None => format!("安装 {} {loader_version}", kind.name()),
            };
            ("installLoader", title)
        }
    };
    let root = {
        let data = backend.data.lock().unwrap();
        let config = &data.state.config;
        if !config.matches_root(config.root()) {
            return Err(download_error(
                "CONFLICT",
                "原游戏盘已断开或目录身份已改变。",
            ));
        }
        PathBuf::from(config.root())
    };
    if !root.is_absolute() {
        return Err(ApiError::validation(
            "无法安装游戏版本。",
            "root",
            "请先选择游戏目录。",
        ));
    }
    fs::create_dir_all(&root).map_err(|error| download_error("IO_ERROR", error))?;
    let root = root
        .canonicalize()
        .map_err(|error| download_error("IO_ERROR", error))?;
    if recovery.as_ref().is_some_and(|t| t.target != root) {
        return Err(download_error("CONFLICT", "游戏目录已变更。"));
    }
    let destination = root.join("versions").join(&version_id);
    match fs::symlink_metadata(&destination) {
        Ok(_) => {
            if let Some(ticket) = recovery {
                let owner = request
                    .owner_identity(&ticket.id, &destination)
                    .map_err(install_error)?;
                if owns_published_version(&root, &version_id, &owner).map_err(install_error)? {
                    let task_id = ticket.id.clone();
                    let instance_id = format!("local:{}", destination.display());
                    let mut data = backend.data.lock().unwrap();
                    let changed = refresh_installed_versions(&backend, &mut data, &root)?;
                    let mut response = vec![download_resource("tasks")];
                    response.extend(changed.iter().map(|item| download_resource(&item.kind)));
                    data.tasks.retain(|task| task.id != task_id);
                    let now = download_timestamp();
                    data.tasks.insert(
                        0,
                        TaskInfo {
                            id: task_id.clone(),
                            name: title,
                            kind: kind.into(),
                            instance_id: Some(instance_id.clone()),
                            created_at: now.clone(),
                            updated_at: now,
                            ..Default::default()
                        },
                    );
                    finish_install(&mut data, &task_id, instance_id, Ok(()), changed);
                    ticket.finish(true, false);
                    let tasks = data.tasks.clone();
                    drop(data);
                    super::emit(&app, super::EVENT_TASKS, tasks);
                    return Ok(SavedInfo::changed(
                        "已恢复安装完成的游戏版本。",
                        response,
                        vec![task_id],
                    ));
                }
            }
            return Err(download_error("CONFLICT", "目标版本目录已存在。"));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(download_error("IO_ERROR", error)),
    }

    let instance_id = format!("local:{}", destination.display());
    let mut data = backend.data.lock().unwrap();
    let task_id = match data.tasks.iter().find(|task| {
        task.kind == kind
            && task.instance_id.as_deref() == Some(instance_id.as_str())
            && !matches!(task.status.as_str(), "succeeded" | "failed" | "cancelled")
    }) {
        Some(task) => task.id.clone(),
        None => {
            let ticket = Ticket::start(
                &backend,
                "install-version",
                recovery,
                Job::Version {
                    root: root.clone(),
                    request: request.clone(),
                },
            )?;
            let id = ticket.id.clone();
            if recovering {
                data.tasks.retain(|task| task.id != id);
            }
            let now = download_timestamp();
            data.tasks.insert(
                0,
                TaskInfo {
                    id: id.clone(),
                    name: title,
                    kind: kind.into(),
                    instance_id: Some(instance_id.clone()),
                    status: ticket.status(),
                    phase: "waiting".into(),
                    created_at: now.clone(),
                    updated_at: now,
                    ..Default::default()
                },
            );
            data.touch(StateResource::Tasks);
            let worker_id = id.clone();
            let started = thread::Builder::new()
                .name("version-install".into())
                .spawn(move || {
                    let ticket = ticket.bind(&app);
                    run_install(&app, root, request, instance_id, worker_id, ticket);
                });
            if let Err(error) = started {
                data.tasks.retain(|task| task.id != id);
                return Err(download_error("INTERNAL_ERROR", error));
            }
            id
        }
    };
    Ok(SavedInfo::changed(
        "安装请求已提交。",
        vec![download_resource("tasks")],
        vec![task_id],
    ))
}

pub(super) fn minecraft_client() -> Result<DownloadClient, ApiError> {
    DownloadClient::minecraft().map_err(|error| download_error("NETWORK_ERROR", error))
}

pub(super) fn download_error(code: &str, message: impl std::fmt::Display) -> ApiError {
    ApiError {
        code: code.into(),
        message: message.to_string(),
        retryable: matches!(code, "NETWORK_ERROR" | "IO_ERROR" | "INTERNAL_ERROR"),
        field_errors: Default::default(),
    }
}

pub(super) fn download_timestamp() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default()
}

pub(super) fn download_resource(kind: &str) -> ResourceKeyInfo {
    ResourceKeyInfo {
        kind: kind.into(),
        instance_id: None,
    }
}

pub(super) fn report_install(
    backend: &Backend,
    task_id: &str,
    phase: &str,
    progress: Option<(u64, u64)>,
) -> io::Result<()> {
    loop {
        let mut data = backend.data.lock().unwrap();
        let task = data
            .tasks
            .iter_mut()
            .find(|task| task.id == task_id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::Interrupted, "任务已移除。"))?;
        match task.status.as_str() {
            "cancelling" => {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "安装已取消。"));
            }
            "paused" => {
                drop(data);
                thread::sleep(Duration::from_millis(100));
            }
            _ => {
                if task.status == "running"
                    && task.phase == phase
                    && progress.is_none()
                    && task.progress.is_none()
                {
                    return Ok(());
                }
                task.status = "running".into();
                task.phase = phase.into();
                task.progress = progress.map(|(completed, total)| TaskProgressInfo {
                    completed,
                    total: Some(total),
                    unit: "items".into(),
                    bytes_per_sec: None,
                });
                task.updated_at = download_timestamp();
                data.touch(StateResource::Tasks);
                return Ok(());
            }
        }
    }
}

pub(super) fn install_error(error: io::Error) -> ApiError {
    let code = match error.kind() {
        io::ErrorKind::NotFound => "NOT_FOUND",
        io::ErrorKind::AlreadyExists => "CONFLICT",
        _ if error
            .get_ref()
            .is_some_and(|source| source.is::<reqwest::Error>()) =>
        {
            "NETWORK_ERROR"
        }
        _ => "IO_ERROR",
    };
    download_error(code, error)
}

impl VersionInstall {
    pub(super) fn from_pack(
        dependencies: &std::collections::BTreeMap<String, String>,
    ) -> Result<Self, ApiError> {
        let invalid = |message: &str| ApiError::validation("无法安装整合包。", "path", message);
        let game = dependencies
            .get("minecraft")
            .filter(|id| safe_component(id))
            .ok_or_else(|| invalid("缺少有效的 Minecraft 版本。"))?;
        let mut loaders = dependencies
            .iter()
            .filter(|(key, _)| key.as_str() != "minecraft");
        let Some((loader, version)) = loaders.next() else {
            return Ok(Self::Vanilla {
                version: game.clone(),
                instance_name: None,
            });
        };
        let kind = Loader::parse(loader.trim_end_matches("-loader"))
            .ok_or_else(|| invalid("整合包要求的加载器暂不支持。"))?;
        if loaders.next().is_some() || !safe_component(version) || !kind.compatible(game, version) {
            return Err(invalid("整合包的加载器版本无效或与 Minecraft 版本不兼容。"));
        }
        Ok(Self::Modded {
            kind,
            minecraft_version: game.clone(),
            loader_version: version.clone(),
            instance_name: None,
        })
    }

    pub(super) fn profile(&self) -> String {
        match self {
            Self::Vanilla {
                version,
                instance_name,
            } => instance_name.clone().unwrap_or_else(|| version.clone()),
            Self::Modded {
                kind,
                minecraft_version,
                loader_version,
                instance_name,
            } => instance_name
                .clone()
                .unwrap_or_else(|| kind.profile_id(minecraft_version, loader_version)),
        }
    }

    pub(super) fn pack_details(&self) -> (&str, &'static str) {
        match self {
            Self::Vanilla { version, .. } => (version, "Vanilla"),
            Self::Modded {
                kind,
                minecraft_version,
                ..
            } => (minecraft_version, kind.name()),
        }
    }

    pub(super) fn run(
        &self,
        client: &DownloadClient,
        root: &Path,
        backend: &Backend,
        report: &impl Fn(&str, Option<(u64, u64)>) -> io::Result<()>,
    ) -> io::Result<()> {
        self.run_with_owner(client, root, backend, None, report)
    }

    fn owner_identity(&self, task_id: &str, destination: &Path) -> io::Result<Vec<u8>> {
        let profile = destination
            .file_name()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        // The journal already binds the original game root. Do not put an
        // absolute path (which may expose the account name) in exported instances.
        serde_json::to_vec(&(task_id, profile, self)).map_err(io::Error::from)
    }

    fn run_with_owner(
        &self,
        client: &DownloadClient,
        root: &Path,
        backend: &Backend,
        owner: Option<&[u8]>,
        report: &impl Fn(&str, Option<(u64, u64)>) -> io::Result<()>,
    ) -> io::Result<()> {
        match self {
            Self::Vanilla {
                version,
                instance_name,
            } => {
                let target = VersionTarget {
                    name: instance_name.as_deref(),
                    owner,
                };
                download_vanilla_as(client, root, version, target, report)
            }
            Self::Modded {
                kind,
                minecraft_version,
                loader_version,
                instance_name,
            } => match kind {
                Loader::Meta(loader) => loader.install(
                    client,
                    root,
                    minecraft_version,
                    loader_version,
                    VersionTarget {
                        name: instance_name.as_deref(),
                        owner,
                    },
                    report,
                ),
                Loader::NeoForge | Loader::Forge => {
                    let java = backend.data.lock().unwrap().state.config.java.clone();
                    let managed = crate::portable::area(backend.config_dir(), "runtime")
                        .join("java-runtimes");
                    let install = match kind {
                        Loader::NeoForge => neoforge::install,
                        _ => forge::install,
                    };
                    install(
                        client,
                        root,
                        minecraft_version,
                        loader_version,
                        VersionTarget {
                            name: instance_name.as_deref(),
                            owner,
                        },
                        (&java, &managed),
                        report,
                    )
                }
            },
        }
    }
}

fn refresh_installed_versions(
    backend: &Backend,
    data: &mut crate::runtime::Data,
    root: &Path,
) -> Result<Vec<TaskResourceKey>, ApiError> {
    let mut changed = Vec::new();
    if Path::new(data.state.config.root())
        .canonicalize()
        .ok()
        .as_deref()
        != Some(root)
    {
        return Ok(changed);
    }
    let catalog = local_instances::scan(root).map_err(install_error)?;
    let mut config = data.state.config.clone();
    config.retain_instance_selection(&catalog);
    if config.selected_instance_id != data.state.config.selected_instance_id {
        backend.write_config(data, config)?;
    }
    let previous_selection = data.state.selected_instance_id.clone();
    data.replace_instance_catalog(catalog);
    if previous_selection != data.state.selected_instance_id {
        changed.push(TaskResourceKey {
            kind: "overview".into(),
            instance_id: None,
        });
    }
    changed.push(TaskResourceKey {
        kind: "instances".into(),
        instance_id: None,
    });
    Ok(changed)
}

fn run_install(
    app: &AppHandle,
    root: PathBuf,
    request: VersionInstall,
    instance_id: String,
    task_id: String,
    ticket: Ticket,
) {
    let backend = app.state::<Backend>();
    let destination = root.join("versions").join(request.profile());
    let result = request
        .owner_identity(&task_id, &destination)
        .map_err(install_error)
        .and_then(|owner| {
            backend
                .data
                .lock()
                .unwrap()
                .state
                .config
                .verify_game_path(&root)
                .map_err(install_error)?;
            let client = minecraft_client()?;
            request
                .run_with_owner(
                    &client,
                    &root,
                    &backend,
                    Some(&owner),
                    &|phase, progress| report_install(&backend, &task_id, phase, progress),
                )
                .map_err(install_error)
        });

    let mut data = backend.data.lock().unwrap();
    let (result, changed) =
        match result.and_then(|()| refresh_installed_versions(&backend, &mut data, &root)) {
            Ok(changed) => (Ok(()), changed),
            Err(error) => (Err(error), Vec::new()),
        };
    let success = result.is_ok();
    let cancelled = data
        .tasks
        .iter()
        .any(|task| task.id == task_id && task.status == "cancelling");
    finish_install(&mut data, &task_id, instance_id, result, changed);
    if !success
        && !cancelled
        && ticket.recoverable()
        && let Some(task) = data.tasks.iter_mut().find(|task| task.id == task_id)
    {
        task.phase = super::download_recovery::RETRY_PHASE.into();
    }
    ticket.finish(success, cancelled);
    drop(ticket);
    let tasks = data.tasks.clone();
    drop(data);
    super::emit(app, super::EVENT_TASKS, tasks);
}

pub(super) fn finish_install(
    data: &mut crate::runtime::Data,
    task_id: &str,
    instance_id: String,
    result: Result<(), ApiError>,
    changed: Vec<TaskResourceKey>,
) {
    let Some(task) = data.tasks.iter_mut().find(|task| task.id == task_id) else {
        return;
    };
    if task.status == "cancelling" {
        task.status = "cancelled".into();
    } else if let Err(error) = result {
        task.status = "failed".into();
        task.error = Some(TaskInfoError {
            code: error.code,
            message: error.message,
            retryable: error.retryable,
            field_errors: error.field_errors,
        });
    } else {
        task.status = "succeeded".into();
        task.result = Some(TaskResultInfo {
            changed,
            entity_ids: vec![instance_id],
        });
    }
    task.phase = task.status.clone();
    task.updated_at = download_timestamp();
    data.touch(StateResource::Tasks);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_version_needs_matching_request_and_task() {
        use crate::core::vanilla_download::publish_version;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let versions = root.join("versions");
        fs::create_dir(&versions).unwrap();
        let profile = "MyVersion";
        let destination = versions.join(profile);
        let stage = versions.join(".staged");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("MyVersion.json"), br#"{"id":"MyVersion"}"#).unwrap();
        let request = VersionInstall::Vanilla {
            version: "1.21.1".into(),
            instance_name: Some(profile.into()),
        };
        let another = VersionInstall::Vanilla {
            version: "1.21.2".into(),
            instance_name: Some(profile.into()),
        };
        let owner = request
            .owner_identity("install-version-42", &destination)
            .unwrap();

        fs::create_dir(&destination).unwrap();
        assert!(!owns_published_version(&root, profile, &owner).unwrap());
        assert!(publish_version(&stage, &destination, Some(&owner)).is_err());
        fs::remove_dir(&destination).unwrap();
        publish_version(&stage, &destination, Some(&owner)).unwrap();
        assert!(!stage.exists());
        assert!(owns_published_version(&root, profile, &owner).unwrap());
        assert!(owns_published_version(&root, profile, &owner).unwrap());

        let different_id = request
            .owner_identity("install-version-43", &destination)
            .unwrap();
        assert!(!owns_published_version(&root, profile, &different_id).unwrap());
        let different_request = another
            .owner_identity("install-version-42", &destination)
            .unwrap();
        assert!(!owns_published_version(&root, profile, &different_request).unwrap());
        fs::remove_file(destination.join("MyVersion.json")).unwrap();
        assert!(!owns_published_version(&root, profile, &owner).unwrap());
    }

    #[test]
    fn unknown_loader_does_not_return_sample_versions() {
        let error = tauri::async_runtime::block_on(list_loaders("1.21".into(), "unknown".into()))
            .unwrap_err();
        assert_eq!(error.code, "UNSUPPORTED");
    }
}
