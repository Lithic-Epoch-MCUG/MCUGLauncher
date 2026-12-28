//! Download journals outlive a worker until publish or durable cancellation is complete.
use super::{
    EVENT_TASKS, emit, generated_id, mod_download, modrinth_pack,
    vanilla::{self, VersionInstall, download_error},
};
use crate::{
    core::{mod_sources::ModVersion, paths::existing_child},
    model::{ApiError, TaskInfo},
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

const MAX_RECORD_BYTES: u64 = 1024 * 1024;
const DIR: &str = "pending-downloads";
pub(super) const RETRY_PHASE: &str = "recoveryFailed";
#[derive(Serialize, Deserialize)]
pub(super) enum Job {
    /// 更新计划绑定当前进程的实例修订号。只记录中断，不在重启后重放覆盖操作。
    Update { root: PathBuf },
    Version {
        root: PathBuf,
        request: VersionInstall,
    },
    Content {
        version: Box<ModVersion>,
        destination: PathBuf,
        instance_id: Option<String>,
        #[serde(default)]
        world: Option<String>,
    },
    Pack {
        path: PathBuf,
        fingerprint: [u8; 32],
        destination: PathBuf,
        #[serde(default)]
        optional_files: Vec<String>,
        #[serde(default)]
        source_instance_id: Option<String>,
    },
    OnlinePack {
        version: Box<ModVersion>,
        destination: PathBuf,
    },
}

impl Job {
    fn target(&self) -> &Path {
        match self {
            Self::Version { root, .. } | Self::Update { root } => root,
            Self::Content { destination, .. }
            | Self::Pack { destination, .. }
            | Self::OnlinePack { destination, .. } => destination,
        }
    }
    fn prefix(&self) -> &str {
        match self {
            Self::Update { .. } => "update-content",
            Self::Version { .. } => "install-version",
            Self::Content { version, .. } => version.kind.task().0,
            Self::Pack { .. } | Self::OnlinePack { .. } => "install-pack",
        }
    }
    fn task_kind(&self) -> &str {
        match self {
            Self::Update { .. } => "updateContent",
            Self::Version {
                request: VersionInstall::Vanilla { .. },
                ..
            } => "installVanilla",
            Self::Version { .. } => "installLoader",
            Self::Content { version, .. } => version.kind.task().0,
            Self::Pack { .. } | Self::OnlinePack { .. } => "installPack",
        }
    }
    fn task_name(&self) -> String {
        match self {
            Self::Update { .. } => "更新实例内容".into(),
            Self::Version { request, .. } => format!("安装 {}", request.profile()),
            Self::Content { version, .. } => format!("下载 {}", version.name),
            Self::Pack { destination, .. } | Self::OnlinePack { destination, .. } => format!(
                "安装整合包 {}",
                destination
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ),
        }
    }
    fn pack_cleanup(&self) -> Option<[u8; 32]> {
        match self {
            Self::Pack { fingerprint, .. } => Some(*fingerprint),
            Self::OnlinePack { version, .. } => {
                Some(modrinth_pack::online_fingerprint(&version.file.sha1))
            }
            _ => None,
        }
    }
    async fn resume(self, app: &AppHandle, ticket: Ticket) -> Result<(), ApiError> {
        let backend = app.state::<Backend>();
        match self {
            Self::Update { .. } => {
                ticket.finish(false, true);
                return Err(download_error(
                    "PLAN_EXPIRED",
                    "更新中断，原计划已失效，请重新检查并预览。",
                ));
            }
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
                world,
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
                    world,
                    Some(ticket),
                )?
            }
            Self::Pack {
                path,
                destination,
                fingerprint,
                optional_files,
                source_instance_id,
            } => {
                if modrinth_pack::recover_published(
                    &backend,
                    &destination,
                    &ticket.id,
                    &fingerprint,
                )? {
                    ticket.finish(true, false);
                    return Ok(());
                }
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
                    source_instance_id,
                )
                .await?;
                modrinth_pack::submit_pack(
                    app.clone(),
                    backend,
                    preview.plan_id,
                    name.into(),
                    parent.into(),
                    optional_files,
                    Some((ticket, fingerprint)),
                )?
            }
            Self::OnlinePack {
                version,
                destination,
            } => {
                let fp = modrinth_pack::online_fingerprint(&version.file.sha1);
                if modrinth_pack::recover_published(&backend, &destination, &ticket.id, &fp)? {
                    ticket.finish(true, false);
                    return Ok(());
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
                mod_download::submit_online_pack(
                    app.clone(),
                    backend,
                    *version,
                    Some(parent.into()),
                    Some(name.into()),
                    Some(ticket),
                )?
            }
        };
        Ok(())
    }
}

fn directory(config: &Path, create: bool) -> io::Result<PathBuf> {
    let root = crate::portable::area(config, "tasks").canonicalize()?;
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
    if tmp.as_file().metadata()?.len() > MAX_RECORD_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "下载恢复记录超过 1 MiB，请减少可选文件后重试。",
        ));
    }
    tmp.as_file().sync_all()?;
    tmp.as_file().try_lock()?;
    tmp.persist_noclobber(path).map_err(|e| e.error)
}

pub(super) struct Ticket {
    pub id: String,
    pub target: PathBuf,
    record: Option<(PathBuf, File)>,
    paused: bool,
    cancelled: bool,
    finished: bool,
    pack_cleanup: Option<[u8; 32]>,
}

pub(super) fn bind_task(app: &AppHandle, id: String) {
    use crate::core::file_download::task::{self, State};
    let app = app.clone();
    task::bind_meter(id.clone());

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
}

impl Ticket {
    pub fn bind(self, app: &AppHandle) -> Self {
        bind_task(app, self.id.clone());
        self
    }

    pub fn start(
        backend: &Backend,
        prefix: &str,
        previous: Option<Self>,
        job: Job,
    ) -> Result<Self, ApiError> {
        if let Some(ticket) = previous {
            return Ok(ticket);
        }
        let id = generated_id(prefix);
        // Signed/nonpublic content URLs must never be persisted. Other failures to journal
        // should stop the task before any data is written, not silently lose resumability.
        let record = if matches!(&job, Job::Content { version, .. } | Job::OnlinePack { version, .. } if serde_json::to_vec(version).is_err())
        {
            None
        } else {
            Some(
                directory(backend.config_dir(), true)
                    .and_then(|dir| {
                        let path = dir.join(format!("{id}.json"));
                        save(&path, &job).map(|file| (path, file))
                    })
                    .map_err(vanilla::install_error)?,
            )
        };
        Ok(Self {
            id,
            target: job.target().to_owned(),
            record,
            paused: false,
            cancelled: false,
            finished: false,
            pack_cleanup: job.pack_cleanup(),
        })
    }
    pub fn status(&self) -> String {
        if self.paused { "paused" } else { "queued" }.into()
    }
    fn load(path: PathBuf) -> io::Result<(Self, Job)> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "下载记录无效");
        let file = File::options().read(true).write(true).open(&path)?;
        file.try_lock()?;
        if file.metadata()?.len() > MAX_RECORD_BYTES {
            return Err(invalid());
        }
        let job: Job = serde_json::from_reader(&file).map_err(|e| {
            if e.is_io() {
                io::Error::from(e)
            } else {
                invalid()
            }
        })?;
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
        let paused = marker_exists(&path.with_extension("paused"))?;
        let cancelled = marker_exists(&path.with_extension("cancelled"))?;
        let finished = marker_exists(&path.with_extension("finished"))?;
        let pack_cleanup = job.pack_cleanup();
        Ok((
            Self {
                id: id.into(),
                target: job.target().to_owned(),
                record: Some((path, file)),
                paused,
                cancelled,
                finished,
                pack_cleanup,
            },
            job,
        ))
    }
    pub fn recoverable(&self) -> bool {
        self.record.is_some()
    }

    pub(super) fn mark_finished(&self) -> io::Result<()> {
        if let Some((path, _)) = &self.record {
            set_marker(&path.with_extension("finished"))?;
        }
        Ok(())
    }

    // Dropping the lock alone deliberately leaves a failed or interrupted job recoverable.
    pub fn finish(&self, success: bool, cancelled: bool) {
        if let Err(error) = self.finish_record(success, cancelled) {
            eprintln!(
                "[mcugl] 任务 {} 收尾失败，将在下次启动重试：{error}",
                self.id
            );
        }
    }

    fn finish_record(&self, success: bool, cancelled: bool) -> io::Result<()> {
        let Some((path, _)) = &self.record else {
            return Ok(());
        };
        if cancelled {
            set_marker(&path.with_extension("cancelled"))?;
            if let Some(fingerprint) = self.pack_cleanup {
                modrinth_pack::cleanup_staging(&self.target, &self.id, &fingerprint)?;
            }
        } else if success {
            // If removing the journal fails, startup cleans it but must not run the job again.
            self.mark_finished()?;
        } else {
            return Ok(());
        }
        remove_if_exists(&path.with_extension("paused"))?;
        remove_if_exists(path)?;
        remove_if_exists(&path.with_extension("cancelled"))?;
        remove_if_exists(&path.with_extension("finished"))
    }
}

// Markers are idempotent, including if the previous process exited while writing one.
/// 仅确认与已提交事务同目录、同编号的更新，不重放写入操作。
pub(crate) fn mark_update(config: &Path, id: &str, root: &Path) -> io::Result<()> {
    let path = match retry_path(config, id) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    let (ticket, job) = Ticket::load(path)?;
    if !matches!(job, Job::Update { .. }) || ticket.target != root {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "更新任务与提交记录不一致。",
        ));
    }
    ticket.mark_finished()
}

fn set_marker(path: &Path) -> io::Result<()> {
    match File::create_new(path) {
        Ok(file) => file.sync_all(),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if marker_exists(path)? {
                Ok(())
            } else {
                Err(e)
            }
        }
        Err(e) => Err(e),
    }
}

fn marker_exists(path: &Path) -> io::Result<bool> {
    let parent = path.parent().unwrap().canonicalize()?;
    match existing_child(&parent, path.file_name().unwrap()) {
        Ok(path) if path.is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "下载标记不是普通文件。",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn record_path(config: &Path, id: &str) -> io::Result<PathBuf> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "无效的下载任务编号",
        ));
    }
    Ok(directory(config, false)?.join(format!("{id}.json")))
}

pub(super) fn action(config: &Path, id: &str, action: &str) -> io::Result<()> {
    let path = match record_path(config, id) {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
            ) =>
        {
            return Ok(());
        }
        other => other?,
    };
    // Terminal-row deletion must retire the underlying journal first. Claim the same
    // lock as startup and workers; a stale terminal row cannot delete a running job.
    if action == "delete" {
        let path = match existing_child(path.parent().unwrap(), path.file_name().unwrap()) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        let (ticket, _) = Ticket::load(path)?;
        return ticket.finish_record(ticket.finished, !ticket.finished || ticket.cancelled);
    }
    if !path.try_exists()? {
        return Ok(());
    }
    match action {
        "pause" => set_marker(&path.with_extension("paused")),
        "resume" | "retry" => remove_if_exists(&path.with_extension("paused")),
        "cancel" => set_marker(&path.with_extension("cancelled")),
        _ => Ok(()),
    }
}

async fn restore(app: &AppHandle, path: PathBuf) {
    let backend = app.state::<Backend>();
    let (ticket, job) = match Ticket::load(path.clone()) {
        Ok(record) => record,
        Err(e) => {
            if e.kind() != io::ErrorKind::WouldBlock {
                backend.data.lock().unwrap().log(&format!(
                    "下载恢复失败，已保留记录 {}：{e}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
            // On explicit retry retain the visible row even if the record became unreadable.
            if let Some(id) = path.file_stem().and_then(|value| value.to_str()) {
                let mut data = backend.data.lock().unwrap();
                if let Some(task) = data
                    .tasks
                    .iter_mut()
                    .find(|t| t.id == id && t.phase == "restoring")
                {
                    task.status = "failed".into();
                    task.phase = RETRY_PHASE.into();
                    task.error = Some(TaskInfoError {
                        code: "IO_ERROR".into(),
                        message: e.to_string(),
                        retryable: true,
                        field_errors: Default::default(),
                    });
                    data.touch(StateResource::Tasks);
                    let tasks = data.tasks.clone();
                    drop(data);
                    emit(app, EVENT_TASKS, tasks);
                }
            }
            return;
        }
    };
    let id = ticket.id.clone();
    let name = job.task_name();
    let kind = job.task_kind().to_owned();
    let cleanup_only = ticket.cancelled || ticket.finished;
    let retryable = !cleanup_only && !matches!(job, Job::Update { .. });
    let result = if cleanup_only {
        ticket
            .finish_record(ticket.finished, ticket.cancelled)
            .map_err(super::vanilla::install_error)
    } else {
        job.resume(app, ticket).await
    };
    let mut data = backend.data.lock().unwrap();
    let placeholder = data
        .tasks
        .iter()
        .position(|task| task.id == id && task.phase == "restoring");
    match result {
        Ok(()) => {
            if let Some(i) = placeholder {
                data.tasks.remove(i);
                data.touch(StateResource::Tasks);
            }
        }
        Err(error) => {
            let ts = vanilla::download_timestamp();
            let task = TaskInfo {
                id: id.clone(),
                kind,
                name,
                status: "failed".into(),
                phase: if retryable { RETRY_PHASE } else { "failed" }.into(),
                created_at: ts.clone(),
                updated_at: ts,
                error: Some(TaskInfoError {
                    code: error.code,
                    message: error.message,
                    retryable,
                    field_errors: error.field_errors,
                }),
                ..Default::default()
            };
            if let Some(i) = placeholder {
                data.tasks[i] = task;
            } else if !data.tasks.iter().any(|t| t.id == id) {
                data.tasks.push(task);
            }
            data.touch(StateResource::Tasks);
        }
    }
    let tasks = data.tasks.clone();
    drop(data);
    emit(app, EVENT_TASKS, tasks);
}

pub(super) fn retry(app: AppHandle, path: PathBuf) {
    tauri::async_runtime::spawn(async move { restore(&app, path).await });
}

pub(super) fn retry_path(config: &Path, id: &str) -> io::Result<PathBuf> {
    let path = record_path(config, id)?;
    existing_child(path.parent().unwrap(), path.file_name().unwrap())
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
            if let Ok(path) = existing_child(&dir, &entry.file_name()) {
                restore(&app, path).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_job_is_rejected_before_publication() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("install-pack-123.json");
        let job = Job::Pack {
            path: temp.path().join("pack.mrpack"),
            destination: temp.path().join("game"),
            fingerprint: [0; 32],
            optional_files: vec!["a".repeat(MAX_RECORD_BYTES as usize)],
            source_instance_id: None,
        };
        assert!(save(&path, &job).is_err());
        assert_eq!(fs::read_dir(temp.path())?.count(), 0);
        Ok(())
    }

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
    fn committed_update_restarts_as_cleanup_only() {
        let temp = tempfile::tempdir().unwrap();
        let config = temp.path();
        let root = config.canonicalize().unwrap();
        let id = "update-content-88";
        let path = directory(config, true).unwrap().join(format!("{id}.json"));
        drop(save(&path, &Job::Update { root: root.clone() }).unwrap());
        assert!(mark_update(config, id, &root.join("other")).is_err());
        mark_update(config, id, &root).unwrap();
        let (ticket, _) = Ticket::load(path.clone()).unwrap();
        assert!(ticket.finished && !ticket.cancelled);
        ticket.finish(true, false);
        assert!(!path.exists());
    }

    #[test]
    fn interrupted_update_does_not_persist_an_executable_plan() {
        let config = tempfile::tempdir().unwrap();
        let dir = directory(config.path(), true).unwrap();
        let path = dir.join("update-content-42.json");
        let owner = save(&path, &Job::Update { root: dir.clone() }).unwrap();
        assert!(Ticket::load(path.clone()).is_err());
        drop(owner);
        let (ticket, job) = Ticket::load(path.clone()).unwrap();
        assert!(matches!(job, Job::Update { .. }));
        assert_eq!(job.task_kind(), "updateContent");
        ticket.finish(false, true);
        assert!(!path.exists());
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
        let (ticket, _) = Ticket::load(path.clone()).unwrap();
        ticket.finish(false, false);
        assert!(path.exists());
        ticket.finish(true, false);
        assert!(!path.exists());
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
        let (ticket, _) = Ticket::load(path.clone()).unwrap();
        assert!(ticket.cancelled);
        ticket.finish(false, true);
        assert!(!path.exists());
        drop(ticket);
        fs::write(&path, "{").unwrap();
        assert!(Ticket::load(path).is_err());
    }

    #[test]
    fn missing_target_does_not_destroy_the_pending_record() {
        let config = tempfile::tempdir().unwrap();
        let path = config.path().join("install-version-789.json");
        let drive = config.path().join("unavailable-game-root");
        drop(save(&path, &example(&drive)).unwrap());

        let (ticket, job) = Ticket::load(path.clone()).unwrap();
        assert!(!job.target().exists());
        ticket.finish(false, false);
        drop(ticket);
        assert!(path.is_file());

        fs::create_dir(&drive).unwrap();
        let (ticket, job) = Ticket::load(path.clone()).unwrap();
        assert!(job.target().is_dir());
        ticket.finish(true, false);
        assert!(!path.exists());
    }

    #[test]
    fn terminal_delete_claims_and_retires_the_journal() {
        let config = tempfile::tempdir().unwrap();
        let dir = directory(config.path(), true).unwrap();
        let id = "install-version-791";
        let path = dir.join(format!("{id}.json"));
        let installed = config.path().join("installed-game-file");
        fs::write(&installed, b"keep").unwrap();
        let owner = save(&path, &example(config.path())).unwrap();
        assert!(action(config.path(), id, "delete").is_err());
        assert!(!path.with_extension("cancelled").exists());
        assert!(path.is_file());
        drop(owner);

        action(config.path(), id, "delete").unwrap();
        assert!(Ticket::load(path.clone()).is_err());
        assert!(!path.with_extension("cancelled").exists());
        assert_eq!(fs::read(installed).unwrap(), b"keep");
        action(config.path(), id, "delete").unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn unlink_failure_retains_a_no_restart_marker() {
        use std::os::windows::fs::OpenOptionsExt;
        let config = tempfile::tempdir().unwrap();
        let dir = directory(config.path(), true).unwrap();
        for (id, complete) in [
            ("install-version-792", true),
            ("install-version-793", false),
        ] {
            let path = dir.join(format!("{id}.json"));
            drop(save(&path, &example(config.path())).unwrap());
            let blocker = File::options()
                .read(true)
                .share_mode(3)
                .open(&path)
                .unwrap();
            if complete {
                let (ticket, _) = Ticket::load(path.clone()).unwrap();
                assert!(ticket.finish_record(true, false).is_err());
            } else {
                assert!(action(config.path(), id, "delete").is_err());
            }
            assert!(path.is_file());
            drop(blocker);
            let (ticket, _) = Ticket::load(path.clone()).unwrap();
            assert_eq!(ticket.finished, complete);
            assert_eq!(ticket.cancelled, !complete);
            ticket
                .finish_record(ticket.finished, ticket.cancelled)
                .unwrap();
            assert!(!path.exists());
        }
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
                    optional_files: vec!["mods/opt.jar".into()],
                    source_instance_id: Some("local:old".into()),
                },
            )
            .unwrap(),
        );
        let (_guard, job) = Ticket::load(path).unwrap();
        let Job::Pack {
            fingerprint,
            optional_files,
            source_instance_id,
            ..
        } = job
        else {
            panic!()
        };
        assert_eq!(fingerprint, [17; 32]);
        assert_eq!(optional_files, vec!["mods/opt.jar"]);
        assert_eq!(source_instance_id.as_deref(), Some("local:old"));
    }
}
