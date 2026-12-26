//! 长任务和游戏会话查询/控制命令。
//!
//! 任务动作由后端状态机校验；游戏停止只表示停止请求，不等于进程已经退出。

use std::collections::{HashMap, HashSet};
use tauri::{AppHandle, State};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[allow(unused_imports)]
pub use super::launch::stop_game;
use super::{EVENT_TASKS, emit};
use crate::{
    core::file_download::task as transfer_task,
    model::{ApiError, ResourceKeyInfo, ResourceSnapshot, SavedInfo, TaskInfo, TaskProgressInfo},
    runtime::StateResource,
    state::Backend,
};

/// 列出任务队列与当前进度。
#[tauri::command]
pub fn list_tasks(backend: State<'_, Backend>) -> ResourceSnapshot {
    let data = backend.data.lock().unwrap();
    let active_ids: HashSet<&str> = data
        .tasks
        .iter()
        .filter(|task| !matches!(task.status.as_str(), "succeeded" | "failed" | "cancelled"))
        .map(|task| task.id.as_str())
        .collect();
    transfer_task::prune_meters(&active_ids);
    let tasks: Vec<TaskInfo> = data
        .tasks
        .iter()
        .cloned()
        .map(|mut task| {
            task.allowed_actions = task.actions();
            if matches!(task.status.as_str(), "running" | "paused")
                && let Some((bytes, bps)) = transfer_task::sample_transfer(&task.id)
            {
                let live_bps = (task.status == "running" && bps > 0).then_some(bps);
                match task.progress.as_mut() {
                    Some(progress) => {
                        progress.bytes_per_sec = live_bps;
                        if progress.unit == "bytes" && bytes > progress.completed {
                            progress.completed = match progress.total {
                                Some(total) if total > 0 => bytes.min(total),
                                _ => bytes,
                            };
                        }
                    }
                    None if bytes > 0 || bps > 0 => {
                        task.progress = Some(TaskProgressInfo {
                            completed: bytes,
                            total: None,
                            unit: "bytes".into(),
                            bytes_per_sec: live_bps,
                        });
                    }
                    None => {}
                }
            }
            task
        })
        .collect();
    data.resource_snapshot(data.revisions.tasks, tasks)
}

/// 对任务执行暂停/继续/取消/删除。
#[tauri::command]
pub fn task_action(
    app: AppHandle,
    backend: State<'_, Backend>,
    id: String,
    action: String,
) -> Result<SavedInfo, ApiError> {
    let retry_path;
    let tasks = {
        let mut data = backend.data.lock().unwrap();
        let task = data
            .tasks
            .iter_mut()
            .find(|task| task.id == id)
            .ok_or_else(|| ApiError {
                code: "NOT_FOUND".into(),
                message: "任务不存在。".into(),
                retryable: false,
                field_errors: HashMap::new(),
            })?;
        retry_path = apply_download_action(backend.config_dir(), task, &action)?;
        task.updated_at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default();
        if action == "delete" {
            data.tasks.retain(|task| task.id != id);
        }
        data.touch(StateResource::Tasks);
        data.tasks.clone()
    };
    crate::core::file_download::wake_waiters();
    emit(&app, EVENT_TASKS, tasks);
    if let Some(path) = retry_path {
        super::download_recovery::retry(app, path);
    }
    Ok(SavedInfo::changed(
        "任务操作已接受。",
        vec![ResourceKeyInfo {
            kind: "tasks".into(),
            instance_id: None,
        }],
        vec![id],
    ))
}

fn apply_download_action(
    config: &std::path::Path,
    task: &mut TaskInfo,
    action: &str,
) -> Result<Option<std::path::PathBuf>, ApiError> {
    let mut retry_path = None;
    let previous = task.clone();
    let retrying = previous.phase == super::download_recovery::RETRY_PHASE;
    if retrying && matches!(action, "retry" | "cancel") {
        match super::download_recovery::retry_path(config, &task.id) {
            Ok(path) => retry_path = Some(path),
            Err(e) if action == "cancel" && e.kind() == std::io::ErrorKind::NotFound => {
                // 记录已不存在，没有可重新调度的任务，直接结束这一行。
                task.apply_action(action)?;
                task.status = "cancelled".into();
                task.phase = "cancelled".into();
                task.error = None;
                task.allowed_actions = task.actions();
                return Ok(None);
            }
            Err(e) => return Err(super::vanilla::install_error(e)),
        }
    }
    task.apply_action(action)?;
    if let Err(error) = super::download_recovery::action(config, &task.id, action) {
        *task = previous;
        return Err(super::vanilla::install_error(error));
    }
    if retry_path.is_some() {
        // Keep the row while acquiring the journal; no concurrent retry can start.
        task.status = "failed".into();
        task.phase = "restoring".into();
        task.allowed_actions.clear();
    }
    Ok(retry_path)
}

#[test]
fn missing_recovery_record_still_allows_cancel() {
    let config = tempfile::tempdir().unwrap();
    let mut task = TaskInfo {
        id: "downloadMod-42".into(),
        status: "failed".into(),
        phase: super::download_recovery::RETRY_PHASE.into(),
        ..Default::default()
    };
    assert!(apply_download_action(config.path(), &mut task, "retry").is_err());
    assert_eq!(task.status, "failed");
    assert!(
        apply_download_action(config.path(), &mut task, "cancel")
            .unwrap()
            .is_none()
    );
    assert_eq!(task.status, "cancelled");
    assert_eq!(task.actions(), ["delete"]);
}

/// 列出由本次启动器启动、仍在运行的游戏。
#[tauri::command]
pub fn list_game_sessions(backend: State<'_, Backend>) -> ResourceSnapshot {
    let data = backend.data.lock().unwrap();
    data.resource_snapshot(data.revisions.game_sessions, data.games.clone())
}
