//! 本地 Modrinth 整合包的预览计划、任务与实例登记。

use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
};

use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, State};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

use super::{
    download_recovery::{Job, Ticket},
    generated_id,
    vanilla::{
        VersionInstall, download_error, download_resource, download_timestamp, finish_install,
        install_error, minecraft_client, report_install,
    },
};
use crate::{
    core::{
        modrinth_pack::Archive,
        paths::{check_available, existing_child, rename_noclobber},
        vanilla_download::safe_component,
    },
    local_instances,
    model::{ApiError, PackOptionalFileInfo, PackPreviewInfo, SavedInfo, TaskInfo},
    runtime::{Data, StateResource},
    schema_dto::generated::tasks::ResourceKeyInfo as TaskResourceKey,
    state::Backend,
};

#[derive(Clone)]
pub(crate) struct PackPlan {
    path: PathBuf,
    fingerprint: [u8; 32],
    expires: OffsetDateTime,
    settings_revision: u64,
    profile: String,
    optional_paths: Vec<String>,
    source_instance_id: Option<String>,
    submission: Option<PackSubmission>,
}

#[derive(Clone)]
struct PackSubmission {
    destination: PathBuf,
    optional_files: Vec<String>,
    task_id: String,
}

impl PackPlan {
    fn retained(&self, now: OffsetDateTime, tasks: &[TaskInfo]) -> bool {
        self.expires > now
            || self
                .submission
                .as_ref()
                .is_some_and(|submission| tasks.iter().any(|task| task.id == submission.task_id))
    }
}

#[tauri::command]
pub async fn preview_pack(
    backend: State<'_, Backend>,
    path: String,
    source_instance_id: Option<String>,
) -> Result<PackPreviewInfo, ApiError> {
    let (path, fingerprint, name, request, optional_files) =
        tauri::async_runtime::spawn_blocking(move || {
            let path = PathBuf::from(path);
            if !path.is_absolute() {
                return Err(ApiError::validation(
                    "无法预览整合包。",
                    "path",
                    "请选择本地整合包或文件夹。",
                ));
            }
            let path = resolve_archive_path(&path)?;
            let pack = Archive::open(&path).map_err(|error| {
                if error.kind() == io::ErrorKind::InvalidData {
                    ApiError::validation("无法预览 Modrinth 整合包。", "path", error.to_string())
                } else {
                    install_error(error)
                }
            })?;
            let request = VersionInstall::from_pack(&pack.manifest.dependencies)?;
            let optional_files: Vec<PackOptionalFileInfo> = pack
                .optional_files()
                .into_iter()
                .map(|(path, file_size)| PackOptionalFileInfo { path, file_size })
                .collect();
            Ok((
                path,
                pack.fingerprint,
                pack.manifest.name,
                request,
                optional_files,
            ))
        })
        .await
        .map_err(|error| download_error("INTERNAL_ERROR", error))??;

    let profile = request.profile();
    let name = if safe_component(&name) {
        name
    } else {
        profile.clone()
    };
    let (game, loader) = request.pack_details();
    let optional_paths = optional_files
        .iter()
        .map(|item| item.path.clone())
        .collect();
    let mut plans = backend.pack_plans.lock().unwrap();
    let now = OffsetDateTime::now_utc();
    let (settings_revision, root) = {
        let data = backend.data.lock().unwrap();
        if let Some(id) = &source_instance_id {
            super::instance_mods::registered_instance_path(&data, id)?;
        }
        plans.retain(|_, plan| plan.retained(now, &data.tasks));
        (
            data.revisions.settings,
            default_pack_parent(&backend, &data)
                .to_string_lossy()
                .into_owned(),
        )
    };
    let expires = now + Duration::minutes(10);
    let plan_id = generated_id("import-pack");
    let target_id = path.to_string_lossy().into_owned();
    plans.insert(
        plan_id.clone(),
        PackPlan {
            path,
            fingerprint,
            expires,
            settings_revision,
            profile,
            optional_paths,
            source_instance_id,
            submission: None,
        },
    );
    Ok(PackPreviewInfo {
        plan_id,
        target_id,
        target_revision: i64::try_from(settings_revision).unwrap_or(i64::MAX),
        expires_at: expires.format(&Rfc3339).unwrap_or_default(),
        name,
        root,
        game: game.into(),
        loader: loader.into(),
        optional_files,
    })
}

pub(super) fn default_pack_parent(backend: &Backend, data: &Data) -> PathBuf {
    Path::new(data.state.config.root())
        .parent()
        .filter(|path| path.is_dir())
        .unwrap_or_else(|| backend.config_dir())
        .to_path_buf()
}

fn resolve_archive_path(path: &Path) -> Result<PathBuf, ApiError> {
    let path = path.canonicalize().map_err(install_error)?;
    if !path.is_dir() {
        return Ok(path);
    }

    let mut candidate = None;
    for entry in std::fs::read_dir(&path).map_err(install_error)? {
        let entry = entry.map_err(install_error)?;
        let file = entry.path();
        let is_archive = file.extension().is_some_and(|extension| {
            extension.eq_ignore_ascii_case("mrpack") || extension.eq_ignore_ascii_case("zip")
        });
        if !is_archive || !entry.file_type().map_err(install_error)?.is_file() {
            continue;
        }
        if candidate.is_some() {
            return Err(ApiError::validation(
                "无法确定要安装的整合包。",
                "path",
                "目录中有多个 .mrpack 或 .zip，请选择其中一个文件。",
            ));
        }
        candidate = Some(file);
    }
    candidate.ok_or_else(|| {
        ApiError::validation(
            "无法预览整合包。",
            "path",
            "目录中没有 .mrpack 或 .zip 文件。",
        )
    })
}

#[tauri::command]
pub fn confirm_pack(
    app: AppHandle,
    backend: State<'_, Backend>,
    plan_id: String,
    name: String,
    directory: String,
    optional_files: Option<Vec<String>>,
) -> Result<SavedInfo, ApiError> {
    submit_pack(
        app,
        backend,
        plan_id,
        name,
        directory,
        optional_files.unwrap_or_default(),
        None,
    )
}

fn normalize_optional_files(
    requested: Vec<String>,
    allowed: &[String],
) -> Result<Vec<String>, ApiError> {
    let allowed_set: HashSet<&str> = allowed.iter().map(String::as_str).collect();
    let mut selected = Vec::new();
    let mut seen = HashSet::new();
    for path in requested {
        if !allowed_set.contains(path.as_str()) {
            return Err(ApiError::validation(
                "整合包可选文件无效。",
                "optionalFiles",
                format!("文件不在该整合包的可选列表中：{path}"),
            ));
        }
        if seen.insert(path.clone()) {
            selected.push(path);
        }
    }
    selected.sort();
    Ok(selected)
}

pub(super) fn submit_pack(
    app: AppHandle,
    backend: State<'_, Backend>,
    plan_id: String,
    name: String,
    directory: String,
    optional_files: Vec<String>,
    recovery: Option<(Ticket, [u8; 32])>,
) -> Result<SavedInfo, ApiError> {
    let _change = backend.begin_file_change()?;
    let recovering = recovery.is_some();
    if !safe_component(&name) {
        return Err(ApiError::validation(
            "无法导入整合包。",
            "name",
            "名称不能用作目录名。",
        ));
    }
    let directory = Path::new(&directory);
    if !directory.is_absolute() || !directory.is_dir() {
        return Err(ApiError::validation(
            "无法导入整合包。",
            "directory",
            "请选择已存在的安装父目录。",
        ));
    }
    let destination = directory.canonicalize().map_err(install_error)?.join(&name);
    let mut plans = backend.pack_plans.lock().unwrap();
    let mut data = backend.data.lock().unwrap();
    let now = OffsetDateTime::now_utc();
    plans.retain(|_, plan| plan.retained(now, &data.tasks));
    let plan = plans
        .get_mut(&plan_id)
        .ok_or_else(|| download_error("PLAN_EXPIRED", "请重新预览整合包。"))?;
    let selected_optional = normalize_optional_files(optional_files, &plan.optional_paths)?;
    if let Some(submission) = &plan.submission {
        if destination != submission.destination || selected_optional != submission.optional_files {
            return Err(download_error("CONFLICT", "整合包计划已用于其他安装参数。"));
        }
        if data.tasks.iter().any(|task| task.id == submission.task_id) {
            return Ok(accepted(submission.task_id.clone()));
        }
        return Err(download_error(
            "PLAN_EXPIRED",
            "安装任务已移除，请重新预览整合包。",
        ));
    }
    data.ensure_settings_revision(plan.settings_revision)?;
    match fs::symlink_metadata(&destination) {
        Ok(_) => return Err(download_error("CONFLICT", "同名整合包目录已存在。")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(install_error(error)),
    }
    let root = destination.join(".minecraft");
    let versions = root.join("versions");
    let instance_id = format!("local:{}", versions.join(&plan.profile).display());
    if data.tasks.iter().any(|task| {
        task.kind == "installPack"
            && task
                .instance_id
                .as_deref()
                .and_then(|id| id.strip_prefix("local:"))
                .and_then(|path| Path::new(path).parent())
                == Some(versions.as_path())
            && !matches!(task.status.as_str(), "succeeded" | "failed" | "cancelled")
    }) {
        return Err(download_error("BUSY", "目标整合包正在安装。"));
    }

    if recovery
        .as_ref()
        .is_some_and(|(ticket, hash)| ticket.target != destination || plan.fingerprint != *hash)
    {
        return Err(download_error("CONFLICT", "整合包内容或目标位置已改变。"));
    }
    let ticket = Ticket::start(
        &backend,
        "install-pack",
        recovery.map(|(ticket, _)| ticket),
        Job::Pack {
            path: plan.path.clone(),
            fingerprint: plan.fingerprint,
            destination: destination.clone(),
            optional_files: selected_optional.clone(),
            source_instance_id: plan.source_instance_id.clone(),
        },
    )?;
    let id = ticket.id.clone();
    if recovering {
        data.tasks.retain(|task| task.id != id);
    }
    let timestamp = download_timestamp();
    data.tasks.insert(
        0,
        TaskInfo {
            id: id.clone(),
            kind: "installPack".into(),
            name: format!("安装整合包 {name}"),
            instance_id: Some(instance_id.clone()),
            status: ticket.status(),
            phase: "waiting".into(),
            created_at: timestamp.clone(),
            updated_at: timestamp,
            ..Default::default()
        },
    );
    let task_id = id.clone();
    let worker_destination = destination.clone();
    let worker_plan = plan.clone();
    let worker_optional = selected_optional.clone();
    if let Err(error) = thread::Builder::new()
        .name("modrinth-pack-install".into())
        .spawn(move || {
            let ticket = ticket.bind(&app);
            let backend = app.state::<Backend>();
            let result = run_pack(
                &backend,
                worker_plan,
                &worker_destination,
                &task_id,
                &worker_optional,
            );
            let success = result.is_ok();
            let recoverable = ticket.recoverable();
            let (result, changed) = match result {
                Ok(changed) => (Ok(()), changed),
                Err(error) => (Err(error), Vec::new()),
            };
            let mut data = backend.data.lock().unwrap();
            let cancelled = data
                .tasks
                .iter()
                .any(|task| task.id == task_id && task.status == "cancelling");
            finish_install(&mut data, &task_id, instance_id, result, changed);
            if !success
                && !cancelled
                && recoverable
                && let Some(task) = data.tasks.iter_mut().find(|task| task.id == task_id)
            {
                task.phase = super::download_recovery::RETRY_PHASE.into();
            }
            drop(data);
            ticket.finish(success, cancelled);
        })
    {
        data.tasks.retain(|task| task.id != id);
        return Err(download_error("INTERNAL_ERROR", error));
    }
    plan.submission = Some(PackSubmission {
        destination,
        optional_files: selected_optional,
        task_id: id.clone(),
    });
    data.touch(StateResource::Tasks);
    Ok(accepted(id))
}

fn accepted(id: String) -> SavedInfo {
    SavedInfo::changed(
        "整合包安装请求已提交。",
        vec![download_resource("tasks")],
        vec![id],
    )
}

const OWNER_MARKER: &str = ".mcugl-pack-owner";
const DOWNLOADS_READY: &str = ".mcugl-pack-downloads-ready";
const GAME_DIR: &str = ".minecraft";

fn stage_path(destination: &Path, id: &str) -> io::Result<PathBuf> {
    if !id
        .strip_prefix("install-pack-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        || !destination.is_absolute()
        || destination.file_name().is_none()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "整合包恢复标识无效。",
        ));
    }
    let parent = destination
        .parent()
        .expect("absolute pack destination")
        .canonicalize()?;
    // Older builds used an unmarked stage here. Never adopt or delete it.
    Ok(parent.join(format!(".mcugl-pack-v2-{id}")))
}

fn owner_identity(id: &str, fingerprint: &[u8; 32]) -> Vec<u8> {
    let mut identity = id.as_bytes().to_vec();
    identity.push(b'\n');
    identity.extend_from_slice(fingerprint);
    identity
}

fn checked_child(path: &Path) -> io::Result<PathBuf> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    existing_child(&parent.canonicalize()?, name)
}

fn owned_dir(path: &Path, identity: &[u8]) -> io::Result<Option<PathBuf>> {
    let root = match checked_child(path) {
        Ok(root) => root,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let foreign = || io::Error::new(io::ErrorKind::AlreadyExists, "目录不属于此整合包任务。");
    if !root.is_dir() {
        return Err(foreign());
    }
    let marker = match existing_child(&root, OWNER_MARKER.as_ref()) {
        Ok(marker) => marker,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(foreign()),
        Err(error) => return Err(error),
    };
    let metadata = marker.metadata()?;
    if !metadata.is_file()
        || metadata.len() != identity.len() as u64
        || fs::read(marker)? != identity
    {
        return Err(foreign());
    }
    Ok(Some(root))
}

fn prepare_stage(destination: &Path, id: &str, fingerprint: &[u8; 32]) -> io::Result<PathBuf> {
    let path = stage_path(destination, id)?;
    let identity = owner_identity(id, fingerprint);
    if let Some(root) = owned_dir(&path, &identity)? {
        return Ok(root);
    }
    // Seed ownership before publishing the stage name; an interruption cannot expose
    // a task-named directory whose ownership was never written.
    let temp = tempfile::Builder::new()
        .prefix(".mcugl-pack-init-")
        .tempdir_in(path.parent().expect("pack staging parent"))?;
    let mut marker = fs::File::create_new(temp.path().join(OWNER_MARKER))?;
    marker.write_all(&identity)?;
    marker.sync_all()?;
    drop(marker);
    fs::create_dir(temp.path().join(GAME_DIR))?;
    rename_noclobber(temp.path(), &path)?;
    Ok(path)
}

pub(super) fn cleanup_staging(
    destination: &Path,
    id: &str,
    fingerprint: &[u8; 32],
) -> io::Result<()> {
    let path = stage_path(destination, id)?;
    if let Some(root) = owned_dir(&path, &owner_identity(id, fingerprint))? {
        fs::remove_dir_all(root)?;
    }
    Ok(())
}

fn game_root(container: &Path) -> io::Result<PathBuf> {
    let root = existing_child(container, GAME_DIR.as_ref())?;
    if !root.is_dir() {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    Ok(root)
}

fn downloads_ready(stage: &Path) -> io::Result<bool> {
    match existing_child(stage, DOWNLOADS_READY.as_ref()) {
        Ok(marker) if marker.is_file() => Ok(true),
        Ok(_) => Err(io::Error::from(io::ErrorKind::InvalidData)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn downloaded(stage: &Path) -> io::Result<()> {
    fs::File::create_new(stage.join(DOWNLOADS_READY))?.sync_all()
}

// Pack files cannot write to versions/. The actual installers publish the
// requested profile there only after their own setup and verification finish.
fn installer_finished(root: &Path, profile: &str) -> io::Result<bool> {
    let version_manifest = || {
        let versions = existing_child(root, "versions".as_ref())?;
        let version = existing_child(&versions, profile.as_ref())?;
        existing_child(&version, format!("{profile}.json").as_ref())
    };
    match version_manifest() {
        Ok(manifest) => Ok(manifest.is_file()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(super) fn online_fingerprint(sha1: &str) -> [u8; 32] {
    Sha256::digest(sha1.to_ascii_lowercase().as_bytes()).into()
}

pub(super) fn install_archive(
    backend: &Backend,
    archive_path: &Path,
    owner_fingerprint: [u8; 32],
    plan: Option<&PackPlan>,
    destination: &Path,
    task_id: &str,
    optional_files: &[String],
) -> Result<(Vec<TaskResourceKey>, String), ApiError> {
    let report = |phase: &str, progress| report_install(backend, task_id, phase, progress);
    report("readingPack", None).map_err(install_error)?;
    let mut pack = Archive::open(archive_path).map_err(install_error)?;
    if let Some(expected) = plan
        && pack.fingerprint != expected.fingerprint
    {
        return Err(download_error("CONFLICT", "整合包自预览后已发生变化。"));
    }
    let request = VersionInstall::from_pack(&pack.manifest.dependencies)?;
    let profile = request.profile();
    let source = if let Some(id) = plan.and_then(|p| p.source_instance_id.as_deref()) {
        let path =
            super::instance_mods::registered_instance_path(&backend.data.lock().unwrap(), id)?;
        let old = crate::core::instance_files::Instance::open(&path).map_err(install_error)?;
        if destination.starts_with(old.versions().parent().unwrap()) {
            return Err(download_error("CONFLICT", "请将新版安装到原游戏目录之外。"));
        }
        Some(old.game)
    } else {
        None
    };
    let staged = prepare_stage(destination, task_id, &owner_fingerprint).map_err(install_error)?;
    let root = game_root(&staged).map_err(install_error)?;
    let downloads_complete = downloads_ready(&staged).map_err(install_error)?;
    let selected: HashSet<String> = optional_files.iter().cloned().collect();
    if let Some(old) = &source
        && !downloads_complete
    {
        let count = pack.reuse(old, &root, &selected).map_err(install_error)?;
        backend
            .data
            .lock()
            .unwrap()
            .log(&format!("整合包升级复用 {count} 个已校验文件。"));
    }
    pack.download_files(&root, downloads_complete, &selected, &report)
        .map_err(install_error)?;
    if !downloads_complete {
        downloaded(&staged).map_err(install_error)?;
    }
    pack.extract_overrides(&root, &report)
        .map_err(install_error)?;
    if !installer_finished(&root, &profile).map_err(install_error)? {
        request
            .run(&minecraft_client()?, &root, backend, &|phase, progress| {
                let phase = if phase == "committing" {
                    "preparingPackGame"
                } else {
                    phase
                };
                report(phase, progress)
            })
            .map_err(install_error)?;
    }
    if let Some(old) = source {
        crate::core::modrinth_pack::upgrade::preserve_settings(&old, &root)
            .map_err(install_error)?;
    }
    report("committing", None).map_err(install_error)?;
    let changed = publish_pack(backend, &staged, destination)?;
    let instance_id = format!(
        "local:{}",
        destination
            .join(GAME_DIR)
            .join("versions")
            .join(profile)
            .display()
    );
    Ok((changed, instance_id))
}

fn run_pack(
    backend: &Backend,
    plan: PackPlan,
    destination: &Path,
    task_id: &str,
    optional_files: &[String],
) -> Result<Vec<TaskResourceKey>, ApiError> {
    let (changed, _) = install_archive(
        backend,
        &plan.path,
        plan.fingerprint,
        Some(&plan),
        destination,
        task_id,
        optional_files,
    )?;
    Ok(changed)
}

fn publish_pack(
    backend: &Backend,
    staged: &Path,
    destination: &Path,
) -> Result<Vec<TaskResourceKey>, ApiError> {
    let parent = destination.parent().expect("validated pack destination");
    let name = destination.file_name().expect("validated pack name");
    let target = check_available(parent, name).map_err(install_error)?;
    rename_noclobber(staged, &target).map_err(install_error)?;
    // Do not move files back if saving settings fails. The owner marker now
    // accompanies the published directory and the recovered task only registers it.
    register_pack(backend, &game_root(&target).map_err(install_error)?)
}

pub(super) fn recover_published(
    backend: &Backend,
    destination: &Path,
    id: &str,
    fingerprint: &[u8; 32],
) -> Result<bool, ApiError> {
    let Some(published) =
        owned_dir(destination, &owner_identity(id, fingerprint)).map_err(install_error)?
    else {
        return Ok(false);
    };
    let _change = backend.begin_file_change()?;
    register_pack(backend, &game_root(&published).map_err(install_error)?)?;
    Ok(true)
}

fn register_pack(backend: &Backend, root: &Path) -> Result<Vec<TaskResourceKey>, ApiError> {
    let mut data = backend.data.lock().unwrap();
    let mut config = data.state.config.clone();
    let settings_revision = data.revisions.settings;
    let refresh_active = config.root().is_empty() || Path::new(config.root()) == root;
    let new_root = !config.game_roots.iter().any(|path| Path::new(path) == root);
    if new_root {
        config.game_roots.push(root.to_string_lossy().into_owned());
    }
    let catalog = if refresh_active {
        Some(local_instances::scan(root).map_err(install_error)?)
    } else {
        None
    };
    let selection_changed = if let Some(catalog) = &catalog {
        config.retain_instance_selection(catalog);
        config.selected_instance_id != data.state.selected_instance_id
    } else {
        false
    };
    let mut changed = Vec::new();
    if new_root || selection_changed {
        backend.save_config(&mut data, config, settings_revision)?;
        changed.push(TaskResourceKey {
            kind: "settings".into(),
            instance_id: None,
        });
    }
    if let Some(catalog) = catalog {
        data.replace_instance_catalog(catalog);
        changed.push(TaskResourceKey {
            kind: "instances".into(),
            instance_id: None,
        });
    }
    if selection_changed {
        changed.push(TaskResourceKey {
            kind: "overview".into(),
            instance_id: None,
        });
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "install-pack-17";
    const HASH: [u8; 32] = [23; 32];

    #[test]
    fn staging_is_reused_and_only_owner_can_remove_it() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let destination = base.join("Pack");
        let legacy = base.join(format!(".mcugl-pack-{ID}"));
        fs::create_dir(&legacy).unwrap();
        let legacy_file = legacy.join("old-part.jar");
        fs::write(&legacy_file, b"legacy").unwrap();
        let stage = prepare_stage(&destination, ID, &HASH).unwrap();
        let file = stage.join(GAME_DIR).join("existing.jar");
        fs::write(&file, b"existing").unwrap();
        downloaded(&stage).unwrap();

        assert_eq!(prepare_stage(&destination, ID, &HASH).unwrap(), stage);
        assert!(downloads_ready(&stage).unwrap());
        assert_eq!(fs::read(&file).unwrap(), b"existing");
        assert!(cleanup_staging(&destination, ID, &[0; 32]).is_err());
        assert!(file.is_file());
        cleanup_staging(&destination, ID, &HASH).unwrap();
        cleanup_staging(&destination, ID, &HASH).unwrap();
        assert!(!stage.exists());
        assert_eq!(fs::read(legacy_file).unwrap(), b"legacy");
    }

    #[test]
    fn pack_publication_refuses_even_an_empty_foreign_destination() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let backend = Backend::open(base.join("config"), || Ok(base.join("active"))).unwrap();
        let destination = base.join("Pack");
        let stage = prepare_stage(&destination, ID, &HASH).unwrap();
        fs::create_dir(&destination).unwrap();
        assert_eq!(
            publish_pack(&backend, &stage, &destination)
                .unwrap_err()
                .code,
            "CONFLICT"
        );
        assert!(fs::read_dir(&destination).unwrap().next().is_none());
        assert!(stage.is_dir());
    }

    #[test]
    fn recovery_after_publish_registers_exactly_once_without_the_original_archive() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let config_dir = base.join("config");
        let backup = base.join("config-backup");
        let active = base.join("active");
        let backend = Backend::open(config_dir.clone(), || Ok(active.clone())).unwrap();
        let destination = base.join("Pack");
        let stage = prepare_stage(&destination, ID, &HASH).unwrap();
        let profile = stage.join(GAME_DIR).join("versions/example");
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join("example.json"), r#"{"id":"example"}"#).unwrap();

        // Fail after the move but before game-root registration, then restart.
        fs::rename(&config_dir, &backup).unwrap();
        fs::write(&config_dir, b"not a directory").unwrap();
        assert!(publish_pack(&backend, &stage, &destination).is_err());
        assert!(!stage.exists());
        assert!(
            destination
                .join(GAME_DIR)
                .join("versions/example/example.json")
                .is_file()
        );
        drop(backend);
        fs::remove_file(&config_dir).unwrap();
        fs::rename(&backup, &config_dir).unwrap();
        let reopened = Backend::open(config_dir, || panic!("missing config")).unwrap();
        assert!(recover_published(&reopened, &destination, ID, &[0; 32]).is_err());
        assert!(recover_published(&reopened, &destination, ID, &HASH).unwrap());
        assert!(recover_published(&reopened, &destination, ID, &HASH).unwrap());
        let root = game_root(&destination).unwrap();
        assert_eq!(local_instances::scan(&root).unwrap().items.len(), 1);
        let data = reopened.data.lock().unwrap();
        assert_eq!(data.state.config.root(), active.to_str().unwrap());
        assert_eq!(
            data.state
                .config
                .game_roots
                .iter()
                .filter(|entry| Path::new(entry) == root)
                .count(),
            1
        );
    }
}
