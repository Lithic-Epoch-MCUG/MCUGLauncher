//! 长任务和游戏会话查询/控制命令。
//!
//! 任务动作由后端状态机校验；游戏停止只表示停止请求，不等于进程已经退出。

use std::collections::HashMap;
use tauri::{AppHandle, State};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[allow(unused_imports)]
pub use super::launch::stop_game;
use super::{EVENT_TASKS, emit};
use crate::{
    model::{ApiError, ResourceKeyInfo, ResourceSnapshot, SavedInfo, TaskInfo},
    runtime::StateResource,
    state::Backend,
};

/// 列出任务队列与当前进度。
#[tauri::command]
pub fn list_tasks(backend: State<'_, Backend>) -> ResourceSnapshot {
    let data = backend.data.lock().unwrap();
    let tasks: Vec<TaskInfo> = data
        .tasks
        .iter()
        .cloned()
        .map(|mut task| {
            task.allowed_actions = task.actions();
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
    let mut retry_path = None;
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
        let previous = task.clone();
        let retrying = previous.phase == super::download_recovery::RETRY_PHASE;
        if retrying && matches!(action.as_str(), "retry" | "cancel") {
            retry_path = Some(
                super::download_recovery::retry_path(backend.config_dir(), &id)
                    .map_err(super::vanilla::install_error)?,
            );
        }
        task.apply_action(&action)?;
        if let Err(error) = super::download_recovery::action(backend.config_dir(), &id, &action) {
            *task = previous;
            return Err(super::vanilla::install_error(error));
        }
        if retry_path.is_some() {
            // Keep the row while acquiring the journal; no concurrent retry can start.
            task.status = "failed".into();
            task.phase = "restoring".into();
            task.allowed_actions.clear();
        }
        task.updated_at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default();
        if action == "delete" {
            // Only hide the row once the recovery journal was retired successfully.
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

/// 列出由本次启动器启动、仍在运行的游戏。
#[tauri::command]
pub fn list_game_sessions(backend: State<'_, Backend>) -> ResourceSnapshot {
    let data = backend.data.lock().unwrap();
    data.resource_snapshot(data.revisions.game_sessions, data.games.clone())
}
