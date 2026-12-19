//! 每个任务一份原子写入的恢复记录。工作线程持锁，正常结束清除，进程中断则留给下次启动。
use super::{EVENT_TASKS, emit};
use super::{
    generated_id, mod_download, modrinth_pack,
    vanilla::{self, VersionInstall, download_error},
};
use crate::{
    core::{mod_sources::ModVersion, paths::existing_child},
    model::{ApiError, ResourceKeyInfo, SavedInfo, TaskInfo},
    runtime::StateResource,
    schema_dto::generated::tasks::TaskInfoError,
    state::Backend,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

const DIR: &str = "pending-downloads";
#[derive(Clone, Serialize, Deserialize)]
pub(super) enum Job {
    Version {
        root: PathBuf,
        request: VersionInstall,
    },
    Content {
        version: Box<ModVersion>,
        destination: PathBuf,
        instance_id: Option<String>,
    },
    Pack {
        path: PathBuf,
        fingerprint: [u8; 32],
        destination: PathBuf,
    },
}

impl Job {
    fn target(&self) -> &Path {
        match self {
            Self::Version { root, .. } => root,
            Self::Content { destination, .. } | Self::Pack { destination, .. } => destination,
        }
    }
    fn prefix(&self) -> &str {
        match self {
            Self::Version { .. } => "install-version",
            Self::Content { version, .. } => version.kind.task().0,
            Self::Pack { .. } => "install-pack",
        }
    }
    fn kind(&self) -> &str {
        match self {
            Self::Version {
                request: VersionInstall::Vanilla { .. },
                ..
            } => "installVanilla",
            Self::Version {
                request: VersionInstall::Modded { .. },
                ..
            } => "installLoader",
            Self::Content { version, .. } => version.kind.task().0,
            Self::Pack { .. } => "installPack",
        }
    }
    fn name(&self) -> String {
        match self {
            Self::Version {
                request: VersionInstall::Vanilla { version, .. },
                ..
            } => format!("安装 Minecraft {version}"),
            Self::Version {
                request:
                    VersionInstall::Modded {
                        minecraft_version,
                        loader_version,
                        ..
                    },
                ..
            } => format!("安装游戏版本 {minecraft_version}（{loader_version}）"),
            Self::Content { version, .. } => format!("下载 {}", version.name),
            Self::Pack { path, .. } => format!(
                "安装整合包 {}",
                path.file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("本地文件")
            ),
        }
    }
    async fn resume(self, app: &AppHandle, ticket: Ticket) -> Result<(), ApiError> {
        let backend = app.state::<Backend>();
        match self {
            Self::Version { root, request } => {
                if !root.is_dir() {
                    return Err(download_error(
                        "IO_ERROR",
                        format!("原下载目录暂不可用：{}", root.display()),
                    ));
                }
                vanilla::submit_install(app.clone(), backend, request, Some(ticket))?
            }
            Self::Content {
                version,
                instance_id,
                destination,
            } => {
                let folder = if instance_id.is_none() {
                    Some(mod_download::local_folder(
                        destination.parent().and_then(Path::to_str),
                    )?)
                } else {
                    None
                };
                mod_download::submit_content(
                    app.clone(),
                    backend,
                    *version,
                    folder,
                    instance_id,
                    Some(ticket),
                )?
            }
            Self::Pack {
                path,
                destination,
                fingerprint,
            } => {
                if !path.is_file() || !destination.parent().is_some_and(Path::is_dir) {
                    return Err(download_error(
                        "IO_ERROR",
                        "整合包源文件或安装目录暂不可用。",
                    ));
                }
                let invalid = || download_error("CONFLICT", "整合包恢复路径无效。");
                let name = destination
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or_else(invalid)?;
                let parent = destination
                    .parent()
                    .and_then(Path::to_str)
                    .ok_or_else(invalid)?;
                let preview = modrinth_pack::preview_pack(
                    app.state(),
                    path.to_str().ok_or_else(invalid)?.to_owned(),
                )
                .await?;
                modrinth_pack::submit_pack(
                    app.clone(),
                    backend,
                    preview.plan_id,
                    name.into(),
                    parent.into(),
                    Some((ticket, fingerprint)),
                )?
            }
        };
        Ok(())
    }
}

fn directory(config: &Path, create: bool) -> io::Result<PathBuf> {
    let root = config.canonicalize()?;
    if create {
        match fs::create_dir(root.join(DIR)) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
    }
    existing_child(&root, DIR.as_ref())
}

fn save(path: &Path, job: &Job) -> io::Result<File> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(&mut tmp, job)?;
    tmp.as_file().sync_all()?;
    tmp.as_file().try_lock()?;
    tmp.persist_noclobber(path).map_err(|e| e.error)
}

pub(super) struct Ticket {
    pub id: String,
    pub target: PathBuf,
    record: Option<(PathBuf, File)>,
    paused: bool,
    remove_on_drop: bool,
}

impl Ticket {
    pub fn bind(mut self, app: &AppHandle) -> Self {
        use crate::core::file_download::task::{self, State};
        self.remove_on_drop = true;
        let app = app.clone();
        let id = self.id.clone();
        task::bind(move || {
            let backend = app.state::<Backend>();
            let data = backend.data.lock().unwrap();
            match data
                .tasks
                .iter()
                .find(|task| task.id == id)
                .map(|t| t.status.as_str())
            {
                Some("paused") => State::Paused,
                Some("cancelling" | "cancelled") | None => State::Cancelled,
                _ => State::Running,
            }
        });
        self
    }

    pub fn finish(mut self, app: &AppHandle) {
        let backend = app.state::<Backend>();
        let mut data = backend.data.lock().unwrap();
        let Some(task) = data.tasks.iter_mut().find(|task| task.id == self.id) else {
            return;
        };
        if self.record.is_some()
            && task.status == "failed"
            && task.error.as_ref().is_some_and(|error| error.retryable)
        {
            self.remove_on_drop = false;
            task.phase = "recoveryPending".into();
            task.updated_at = vanilla::download_timestamp();
            data.touch(StateResource::Tasks);
            let tasks = data.tasks.clone();
            drop(data);
            emit(app, EVENT_TASKS, tasks);
        }
    }

    pub fn start(backend: &Backend, prefix: &str, previous: Option<Self>, job: Job) -> Self {
        if let Some(ticket) = previous {
            return ticket;
        }
        let id = generated_id(prefix);
        let record = directory(backend.config_dir(), true)
            .and_then(|dir| {
                let path = dir.join(format!("{id}.json"));
                save(&path, &job).map(|file| (path, file))
            })
            .map_err(|e| eprintln!("[mcugl] 任务 {id} 无法保存恢复记录：{e}"))
            .ok();
        Self {
            id,
            target: job.target().to_owned(),
            record,
            paused: false,
            remove_on_drop: true,
        }
    }
    pub fn status(&self) -> String {
        if self.paused { "paused" } else { "queued" }.into()
    }
    fn load(path: PathBuf) -> io::Result<(Self, Job)> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "下载记录无效");
        let file = File::options().read(true).write(true).open(&path)?;
        file.try_lock()?;
        if file.metadata()?.len() > 1024 * 1024 {
            return Err(invalid());
        }
        let job: Job = serde_json::from_reader(&file)?;
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(invalid)?;
        if !id
            .strip_prefix(job.prefix())
            .and_then(|s| s.strip_prefix('-'))
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            || !job.target().is_absolute()
        {
            return Err(invalid());
        }
        let paused = path.with_extension("paused").try_exists()?;
        Ok((
            Self {
                id: id.into(),
                target: job.target().to_owned(),
                record: Some((path, file)),
                paused,
                remove_on_drop: false,
            },
            job,
        ))
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if !self.remove_on_drop {
            return;
        }
        if let Some((path, _file)) = self.record.take() {
            let _ = fs::remove_file(&path);
            let _ = fs::remove_file(path.with_extension("paused"));
        }
    }
}

pub(super) fn action(config: &Path, id: &str, action: &str) -> io::Result<()> {
    if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Ok(());
    }
    let dir = match directory(config, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    let path = dir.join(format!("{id}.json"));
    if !path.try_exists()? {
        return Ok(());
    }
    let marker = path.with_extension("paused");
    match action {
        "pause" => {
            File::create_new(marker)?;
        }
        "resume" => {
            fs::remove_file(marker)?;
        }
        "cancel" | "delete" => {
            fs::remove_file(path)?;
            let _ = fs::remove_file(marker);
        }
        _ => {}
    }
    Ok(())
}

fn record_failure(app: &AppHandle, id: &str, job: &Job, mut error: ApiError) {
    let backend = app.state::<Backend>();
    if error.code == "NOT_FOUND" {
        error.retryable = true;
    }
    if !error.retryable {
        let _ = action(backend.config_dir(), id, "delete");
    }
    let now = vanilla::download_timestamp();
    let mut data = backend.data.lock().unwrap();
    let task = TaskInfo {
        id: id.into(),
        name: job.name(),
        kind: job.kind().into(),
        status: "failed".into(),
        phase: if error.retryable {
            "recoveryPending".into()
        } else {
            "failed".into()
        },
        created_at: now.clone(),
        updated_at: now,
        error: Some(TaskInfoError {
            code: error.code,
            message: error.message,
            retryable: error.retryable,
            field_errors: error.field_errors,
        }),
        ..Default::default()
    };
    if let Some(existing) = data.tasks.iter_mut().find(|task| task.id == id) {
        *existing = task;
    } else {
        data.tasks.insert(0, task);
    }
    data.touch(StateResource::Tasks);
    let tasks = data.tasks.clone();
    drop(data);
    emit(app, EVENT_TASKS, tasks);
}

pub(super) async fn retry(app: AppHandle, id: String) -> Result<SavedInfo, ApiError> {
    if !id
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err(download_error("NOT_FOUND", "下载任务不存在。"));
    }
    let backend = app.state::<Backend>();
    let eligible = backend
        .data
        .lock()
        .unwrap()
        .tasks
        .iter()
        .find(|task| task.id == id)
        .is_some_and(|task| {
            task.status == "failed"
                && task.phase == "recoveryPending"
                && task.error.as_ref().is_some_and(|error| error.retryable)
        });
    if !eligible {
        return Err(download_error("CONFLICT", "当前任务不可重试。"));
    }
    let path = directory(backend.config_dir(), false)
        .map_err(|error| download_error("IO_ERROR", error))?
        .join(format!("{id}.json"));
    let (ticket, job) = Ticket::load(path).map_err(|error| {
        let code = if error.kind() == io::ErrorKind::WouldBlock {
            "BUSY"
        } else if error.kind() == io::ErrorKind::NotFound {
            "NOT_FOUND"
        } else {
            "IO_ERROR"
        };
        download_error(code, error)
    })?;
    let fallback = job.clone();
    if let Err(error) = job.resume(&app, ticket).await {
        record_failure(&app, &id, &fallback, error);
    }
    let data = backend.data.lock().unwrap();
    emit(&app, EVENT_TASKS, data.tasks.clone());
    Ok(SavedInfo::changed(
        "恢复任务已重试。",
        vec![ResourceKeyInfo {
            kind: "tasks".into(),
            instance_id: None,
        }],
        vec![id],
    ))
}

pub(crate) fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let backend = app.state::<Backend>();
        let Ok(dir) = directory(backend.config_dir(), false) else {
            return;
        };
        let Ok(entries) = fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.path().extension().is_none_or(|s| s != "json") {
                continue;
            }
            let Ok(path) = existing_child(&dir, &entry.file_name()) else {
                continue;
            };
            let (ticket, job) = match Ticket::load(path) {
                Ok(record) => record,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => {
                    eprintln!("[mcugl] 跳过不可读取的下载记录：{e}");
                    continue;
                }
            };
            let id = ticket.id.clone();
            let fallback = job.clone();
            if let Err(e) = job.resume(&app, ticket).await {
                backend
                    .data
                    .lock()
                    .unwrap()
                    .log(&format!("下载任务 {id} 恢复失败：{}", e.message));
                record_failure(&app, &id, &fallback, e);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(root: &Path) -> Job {
        Job::Version {
            root: root.into(),
            request: VersionInstall::Vanilla {
                version: "1.21".into(),
                instance_name: None,
            },
        }
    }

    #[test]
    fn restart_claims_only_interrupted_records_and_preserves_pause() {
        let config = tempfile::tempdir().unwrap();
        let dir = directory(config.path(), true).unwrap();
        let id = "install-version-123";
        let path = dir.join(format!("{id}.json"));
        let owner = save(&path, &example(config.path())).unwrap();
        assert!(Ticket::load(path.clone()).is_err());
        action(config.path(), id, "pause").unwrap();
        drop(owner);
        let (ticket, job) = Ticket::load(path.clone()).unwrap();
        assert_eq!(ticket.status(), "paused");
        assert_eq!(ticket.id, id);
        assert_eq!(job.target(), config.path());
        action(config.path(), id, "resume").unwrap();
        assert!(!path.with_extension("paused").exists());
        drop(ticket);
        assert!(path.exists());
    }

    #[test]
    fn cancelled_or_malformed_records_do_not_restart() {
        let config = tempfile::tempdir().unwrap();
        let dir = directory(config.path(), true).unwrap();
        let id = "install-version-456";
        let path = dir.join(format!("{id}.json"));
        let owner = save(&path, &example(config.path())).unwrap();
        action(config.path(), id, "cancel").unwrap();
        drop(owner);
        assert!(!path.exists());
        fs::write(&path, "{").unwrap();
        assert!(Ticket::load(path).is_err());
    }

    #[test]
    fn pack_recovery_preserves_original_fingerprint() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("install-pack-123.json");
        drop(
            save(
                &path,
                &Job::Pack {
                    path: temp.path().join("a.mrpack"),
                    destination: temp.path().join("game"),
                    fingerprint: [17; 32],
                },
            )
            .unwrap(),
        );
        let (_guard, job) = Ticket::load(path).unwrap();
        let Job::Pack { fingerprint, .. } = job else {
            panic!()
        };
        assert_eq!(fingerprint, [17; 32]);
    }
}
