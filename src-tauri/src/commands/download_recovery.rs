//! 每个任务一份原子写入的恢复记录。工作线程持锁，正常结束清除，进程中断则留给下次启动。
use super::{
    generated_id, mod_download, modrinth_pack,
    vanilla::{self, VersionInstall, download_error},
};
use crate::{
    core::{mod_sources::ModVersion, paths::existing_child},
    model::ApiError,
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
#[derive(Serialize, Deserialize)]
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
    async fn resume(self, app: &AppHandle, ticket: Ticket) -> Result<(), ApiError> {
        let backend = app.state::<Backend>();
        match self {
            Self::Version { request, .. } => {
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
}

impl Ticket {
    pub fn bind(self, app: &AppHandle) -> Self {
        use crate::core::file_download::task::{self, State};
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
            },
            job,
        ))
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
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
        "cancel" => {
            fs::remove_file(path)?;
            let _ = fs::remove_file(marker);
        }
        _ => {}
    }
    Ok(())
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
            if let Err(e) = job.resume(&app, ticket).await {
                backend
                    .data
                    .lock()
                    .unwrap()
                    .log(&format!("下载任务 {id} 恢复失败：{}", e.message));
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
