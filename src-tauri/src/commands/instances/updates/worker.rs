//! 一份确认计划只创建一个任务，所有文件校验完才进入不可中断的提交阶段。
use super::{Batch, expired};
use crate::{
    commands::{
        EVENT_TASKS,
        download_recovery::{Job, Ticket},
        emit, instance_mods,
        mod_download::{error, io_error, phase, timestamp},
    },
    core::{
        file_download::task,
        mod_sources::{self, updates},
    },
    model::{ApiError, ResourceKeyInfo, SavedInfo, TaskInfo, TaskProgressInfo},
    runtime::StateResource,
    schema_dto::generated::tasks::{
        ResourceKeyInfo as TaskResource, TaskInfoError, TaskResultInfo,
    },
    state::Backend,
};
use std::{io, thread};
use tauri::{AppHandle, Manager};

fn idle(backend: &Backend) -> Result<(), ApiError> {
    if backend
        .data
        .lock()
        .unwrap()
        .games
        .iter()
        .any(|g| !matches!(g.status.as_str(), "failed" | "exited"))
    {
        return Err(error("BUSY", "请先退出游戏，再更新实例内容。"));
    }
    Ok(())
}

fn accepted(id: &str) -> SavedInfo {
    SavedInfo::changed(
        "内容更新任务已提交。",
        vec![ResourceKeyInfo {
            kind: "tasks".into(),
            instance_id: None,
        }],
        vec![id.to_string()],
    )
}

pub(in crate::commands::instances) fn apply(
    backend: &Backend,
    app: AppHandle,
    plan_id: &str,
) -> Result<SavedInfo, ApiError> {
    submit(backend, plan_id, move |batch, ticket| {
        thread::Builder::new()
            .name("content-update".into())
            .spawn(move || {
                let backend = app.state::<Backend>();
                let ticket = ticket.bind(&app);
                let tasks = run(&backend, batch, ticket);
                emit(&app, EVENT_TASKS, tasks);
            })?;
        Ok(())
    })
}

pub(super) fn submit(
    backend: &Backend,
    plan_id: &str,
    start: impl FnOnce(Batch, Ticket) -> io::Result<()>,
) -> Result<SavedInfo, ApiError> {
    let _change = backend.begin_file_change()?;
    let batch = {
        let mut store = backend.mod_downloads.lock().unwrap();
        store.updates.prune();
        if let Some((_, id)) = store.updates.submitted.get(plan_id) {
            return Ok(accepted(id));
        }
        store
            .updates
            .plans
            .get(plan_id)
            .ok_or_else(expired)?
            .clone()
    };
    idle(backend)?;
    batch.validate(backend)?;
    let mut store = backend.mod_downloads.lock().unwrap();
    store.updates.prune();
    if !store.updates.plans.contains_key(plan_id) {
        return Err(expired());
    }
    let paths = batch
        .changes
        .iter()
        .flat_map(|c| [c.old.path.clone(), c.destination()])
        .collect::<Vec<_>>();
    for path in &paths {
        if let Some(task) = store.busy(path) {
            return Err(error("BUSY", format!("该文件已有下载任务（{task}）。")));
        }
    }
    let ticket = Ticket::start(
        backend,
        "update-content",
        None,
        Job::Update {
            root: batch.target.root.clone(),
        },
    )?;
    let id = ticket.id.clone();
    let now = timestamp();
    let expires = batch.expires;
    let mut data = backend.data.lock().unwrap();
    data.tasks.insert(
        0,
        TaskInfo {
            id: id.clone(),
            name: format!("更新实例内容（{} 项）", batch.changes.len()),
            kind: "updateContent".into(),
            instance_id: Some(batch.target.id.clone()),
            status: "queued".into(),
            phase: "waiting".into(),
            created_at: now.clone(),
            updated_at: now,
            ..Default::default()
        },
    );
    if let Err(e) = start(batch, ticket) {
        data.tasks.retain(|t| t.id != id);
        return Err(error("INTERNAL_ERROR", e));
    }
    for path in paths {
        store.active.insert(path, id.clone());
    }
    store.updates.plans.remove(plan_id);
    store
        .updates
        .submitted
        .insert(plan_id.to_owned(), (expires, id.clone()));
    data.touch(StateResource::Tasks);
    Ok(accepted(&id))
}

fn execute(backend: &Backend, batch: &Batch, ticket: &Ticket) -> Result<(), ApiError> {
    let id = ticket.id.as_str();
    phase(backend, id, "downloading")?;
    let client =
        mod_sources::download_client().map_err(|e| error("NETWORK_ERROR", e.without_url()))?;
    let files = updates::stage(&client, &batch.target.root, &batch.changes, |completed| {
        task::wait()?;
        let mut data = backend.data.lock().unwrap();
        if let Some(task) = data.tasks.iter_mut().find(|t| t.id == id) {
            task.progress = Some(TaskProgressInfo {
                completed: completed as u64,
                total: Some(batch.changes.len() as u64),
                unit: "items".into(),
                bytes_per_sec: None,
            });
            task.updated_at = timestamp();
            data.touch(StateResource::Tasks);
        }
        Ok(())
    })
    .map_err(io_error)?;
    phase(backend, id, "committing")?;
    let _change = backend.begin_file_change()?;
    idle(backend)?;
    batch.target.verify(backend)?;
    updates::commit(
        backend.config_dir(),
        &batch.target.root,
        &batch.changes,
        files,
        id,
        || ticket.mark_finished(),
    )
    .map_err(io_error)?;
    backend
        .data
        .lock()
        .unwrap()
        .touch(StateResource::InstanceMods);
    Ok(())
}

pub(super) fn run(backend: &Backend, batch: Batch, ticket: Ticket) -> Vec<TaskInfo> {
    let result = execute(backend, &batch, &ticket);
    // 失败后必须重新预览；过期的覆盖计划不能作为普通下载自动重试。
    ticket.finish(result.is_ok(), result.is_err());
    let mut store = backend.mod_downloads.lock().unwrap();
    store.active.retain(|_, owner| *owner != ticket.id);
    let mut data = backend.data.lock().unwrap();
    if let Some(task) = data.tasks.iter_mut().find(|t| t.id == ticket.id) {
        if task.status == "cancelling" {
            task.status = "cancelled".into();
        } else if let Err(e) = result {
            task.status = "failed".into();
            task.error = Some(TaskInfoError {
                code: e.code,
                message: format!("更新失败，请重新检查更新。{}", e.message),
                retryable: false,
                field_errors: e.field_errors,
            });
        } else {
            task.status = "succeeded".into();
            let resource = instance_mods::resource(batch.target.id);
            task.result = Some(TaskResultInfo {
                changed: vec![TaskResource {
                    kind: resource.kind,
                    instance_id: resource.instance_id,
                }],
                entity_ids: batch.changes.into_iter().map(|c| c.new.id).collect(),
            });
        }
        task.phase = task.status.clone();
        task.updated_at = timestamp();
        data.touch(StateResource::Tasks);
    }
    data.tasks.clone()
}
