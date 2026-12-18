//! 社区公告、推荐和语录命令。
//!
//! 社区资源独立维护 revision；社区刷新失败不应影响实例和设置资源。

use tauri::{AppHandle, State};

use super::{EVENT_COMMUNITY, emit};
use crate::{
    core::community::{self, Config},
    model::{ApiError, RecommendationInfo, ResourceKeyInfo, ResourceSnapshot, SavedInfo},
    runtime::{Data, StateResource},
    state::Backend,
};

/// 读取社区公告、推荐与语录。
#[tauri::command]
pub fn get_community(backend: State<'_, Backend>) -> ResourceSnapshot {
    let data = backend.data.lock().unwrap();
    data.resource_snapshot(data.revisions.community, data.community.clone())
}

pub(super) fn active(data: &Data) -> Config {
    if data.state.config.data_source_mode == "custom" {
        Config::from(&data.state.config.custom_data_sources)
    } else {
        Config::from(&data.state.default_data_sources)
    }
}

/// 旧源正在下载时允许切换设置，提交前按版本丢弃过期结果。
pub(super) fn invalidate(data: &mut Data, previous: Config) {
    if active(data) != previous {
        data.community.announcements.clear();
        data.community.quotes.clear();
        data.community.recommendations = data.local_recommendations.clone();
        data.remote_recommendations = false;
        data.touch(StateResource::Community);
    }
}

/// 并发刷新复用先完成的结果，网络等待期间不占用全局状态锁。
#[tauri::command]
pub async fn refresh_community(
    app: AppHandle,
    backend: State<'_, Backend>,
) -> Result<ResourceSnapshot, ApiError> {
    let revision = backend.data.lock().unwrap().revisions.community;
    let _guard = backend.community_sync.lock().await;
    let config = {
        let data = backend.data.lock().unwrap();
        if revision != data.revisions.community {
            return Ok(data.resource_snapshot(data.revisions.community, &data.community));
        }
        active(&data)
    };
    let update = community::sync(config, backend.config_dir().to_owned())
        .await
        .map_err(|reason| ApiError {
            code: "INTERNAL_ERROR".into(),
            message: reason.into(),
            retryable: true,
            field_errors: Default::default(),
        })?;
    let mut data = backend.data.lock().unwrap();
    if revision != data.revisions.community {
        return Ok(data.resource_snapshot(data.revisions.community, &data.community));
    }
    for warning in update.warnings {
        data.log(&format!("社区同步：{warning}"));
    }
    data.community = update.data;
    data.remote_recommendations = update.remote_recommendations;
    if !data.remote_recommendations {
        data.community.recommendations = data.local_recommendations.clone();
    }
    data.touch(StateResource::Community);
    let snapshot = data.resource_snapshot(data.revisions.community, &data.community);
    drop(data);
    emit(&app, EVENT_COMMUNITY, &snapshot.data);
    Ok(snapshot)
}

/// 覆写本机推荐列表。
#[tauri::command]
pub fn save_recommendations(
    app: AppHandle,
    backend: State<'_, Backend>,
    items: Vec<RecommendationInfo>,
) -> Result<SavedInfo, ApiError> {
    let community = {
        let mut data = backend.data.lock().unwrap();
        if data.remote_recommendations {
            return Err(ApiError::validation(
                "远程推荐只读。",
                "items",
                "请在推荐源修改内容。",
            ));
        }
        backend.save_list("recommendations.json", &items)?;
        data.local_recommendations = items.clone();
        data.community.recommendations = items;
        data.touch(StateResource::Community);
        data.community.clone()
    };
    emit(&app, EVENT_COMMUNITY, community);
    Ok(SavedInfo::changed(
        "本地内容已更新。",
        vec![ResourceKeyInfo {
            kind: "community".into(),
            instance_id: None,
        }],
        Vec::new(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_active_source_changes_invalidate_remote_data() {
        let mut data = Data::new();
        let revision = data.revisions.community;
        let previous = active(&data);
        data.remote_recommendations = true;
        data.state.config.custom_data_sources.announcements =
            "https://example.org/sources.json".into();
        invalidate(&mut data, previous.clone());
        assert_eq!(data.revisions.community, revision);
        assert!(data.remote_recommendations);
        data.state.config.data_source_mode = "custom".into();
        invalidate(&mut data, previous);
        assert!(data.revisions.community > revision);
        assert!(!data.remote_recommendations);
    }
}
