//! MCUG 社团官网账号登录、资料编辑、头像上传、在线状态、好友系统与社区投稿命令。

use std::sync::Mutex;

use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

use crate::{
    core::mcug_auth::{
        self, AuthError, McugAccountInfo, McugAccountStateInfo, McugFriendsSnapshotInfo,
        McugProfileUpdateRequest, McugSearchUserInfo, McugSubmissionResult,
        SubmitMcugAnnouncementRequest, SubmitMcugQuoteRequest, SubmitMcugRecommendationRequest,
        SubmitMcugServerRequest,
    },
    model::{ApiError, SavedInfo},
    state::Backend,
};

static ACTIVE_LOGIN_CANCEL: Mutex<Option<oneshot::Sender<()>>> = Mutex::new(None);

fn cancel_pending_listener() {
    if let Ok(mut slot) = ACTIVE_LOGIN_CANCEL.lock()
        && let Some(tx) = slot.take()
    {
        let _ = tx.send(());
    }
}

fn map_error(error: AuthError) -> ApiError {
    match error {
        AuthError::Validation(message) => ApiError::validation(message, "input", "参数无效。"),
        AuthError::Cancelled => ApiError {
            code: "CONFLICT".into(),
            message: AuthError::Cancelled.message().into(),
            retryable: true,
            field_errors: Default::default(),
        },
        AuthError::Unauthorized(message) => ApiError {
            code: "AUTH_REQUIRED".into(),
            message,
            retryable: true,
            field_errors: Default::default(),
        },
        AuthError::Network(message) => ApiError {
            code: "NETWORK_ERROR".into(),
            message,
            retryable: true,
            field_errors: Default::default(),
        },
        AuthError::Storage(message) => ApiError {
            code: "IO_ERROR".into(),
            message,
            retryable: false,
            field_errors: Default::default(),
        },
    }
}

#[tauri::command]
pub async fn get_mcug_account(
    backend: State<'_, Backend>,
    refresh: Option<bool>,
) -> Result<McugAccountStateInfo, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::get_account_state(&config_dir, refresh.unwrap_or(false))
        .await
        .map_err(map_error)
}

#[tauri::command]
pub async fn start_mcug_login(
    app: AppHandle,
    backend: State<'_, Backend>,
) -> Result<McugAccountInfo, ApiError> {
    cancel_pending_listener();
    let (listener, state, auth_url) = mcug_auth::bind_callback_listener()
        .await
        .map_err(map_error)?;
    let (cancel_tx, cancel_rx) = oneshot::channel();
    if let Ok(mut slot) = ACTIVE_LOGIN_CANCEL.lock() {
        *slot = Some(cancel_tx);
    }

    app.opener()
        .open_url(&auth_url, None::<&str>)
        .map_err(|error| {
            cancel_pending_listener();
            ApiError {
                code: "INTERNAL_ERROR".into(),
                message: format!("无法打开浏览器完成授权：{error}"),
                retryable: true,
                field_errors: Default::default(),
            }
        })?;

    let code = mcug_auth::wait_for_callback(listener, state, cancel_rx)
        .await
        .map_err(map_error)?;
    cancel_pending_listener();

    let config_dir = backend.config_dir().to_owned();
    let account = mcug_auth::exchange_code(&config_dir, &code)
        .await
        .map_err(map_error)?;
    let _ = mcug_auth::report_presence("ONLINE", None, None).await;
    Ok(account)
}

#[tauri::command]
pub async fn exchange_mcug_code(
    backend: State<'_, Backend>,
    code: String,
) -> Result<McugAccountInfo, ApiError> {
    cancel_pending_listener();
    let config_dir = backend.config_dir().to_owned();
    let account = mcug_auth::exchange_code(&config_dir, &code)
        .await
        .map_err(map_error)?;
    let _ = mcug_auth::report_presence("ONLINE", None, None).await;
    Ok(account)
}

#[tauri::command]
pub fn cancel_mcug_login() -> Result<SavedInfo, ApiError> {
    cancel_pending_listener();
    Ok(SavedInfo::changed("已取消登录。", Vec::new(), Vec::new()))
}

#[tauri::command]
pub async fn logout_mcug_account(backend: State<'_, Backend>) -> Result<SavedInfo, ApiError> {
    cancel_pending_listener();
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::logout(&config_dir).await;
    Ok(SavedInfo::changed(
        "已退出 MCUG 账号。",
        Vec::new(),
        Vec::new(),
    ))
}

#[tauri::command]
pub async fn report_mcug_presence(
    status: String,
    server_name: Option<String>,
    game_version: Option<String>,
) -> Result<SavedInfo, ApiError> {
    mcug_auth::report_presence(&status, server_name.as_deref(), game_version.as_deref())
        .await
        .map_err(map_error)?;
    Ok(SavedInfo::changed(
        "在线状态已更新。",
        Vec::new(),
        Vec::new(),
    ))
}

#[tauri::command]
pub async fn update_mcug_profile(
    backend: State<'_, Backend>,
    nickname: Option<String>,
    bio: Option<String>,
    qq_number: Option<String>,
    mc_username: Option<String>,
) -> Result<McugAccountInfo, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::update_profile(
        &config_dir,
        McugProfileUpdateRequest {
            nickname,
            bio,
            qq_number,
            mc_username,
        },
    )
    .await
    .map_err(map_error)
}

#[tauri::command]
pub async fn upload_mcug_avatar(
    backend: State<'_, Backend>,
    data_url: String,
) -> Result<McugAccountInfo, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::upload_avatar(&config_dir, &data_url)
        .await
        .map_err(map_error)
}

#[tauri::command]
pub async fn list_mcug_friends(
    backend: State<'_, Backend>,
) -> Result<McugFriendsSnapshotInfo, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::list_friends(&config_dir)
        .await
        .map_err(map_error)
}

#[tauri::command]
pub async fn search_mcug_users(
    backend: State<'_, Backend>,
    query: String,
) -> Result<Vec<McugSearchUserInfo>, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::search_users(&config_dir, &query)
        .await
        .map_err(map_error)
}

#[tauri::command]
pub async fn send_mcug_friend_request(
    backend: State<'_, Backend>,
    target_user_id: String,
) -> Result<SavedInfo, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    let msg = mcug_auth::send_friend_request(&config_dir, &target_user_id)
        .await
        .map_err(map_error)?;
    Ok(SavedInfo::changed(msg, Vec::new(), Vec::new()))
}

#[tauri::command]
pub async fn act_mcug_friend(
    backend: State<'_, Backend>,
    friendship_id: String,
    action: String,
) -> Result<SavedInfo, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    let msg = mcug_auth::act_friend(&config_dir, &friendship_id, &action)
        .await
        .map_err(map_error)?;
    Ok(SavedInfo::changed(msg, Vec::new(), Vec::new()))
}

#[tauri::command]
pub async fn delete_mcug_friend(
    backend: State<'_, Backend>,
    friendship_id: String,
) -> Result<SavedInfo, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    let msg = mcug_auth::delete_friend(&config_dir, &friendship_id)
        .await
        .map_err(map_error)?;
    Ok(SavedInfo::changed(msg, Vec::new(), Vec::new()))
}

#[tauri::command]
pub async fn submit_mcug_announcement(
    backend: State<'_, Backend>,
    request: SubmitMcugAnnouncementRequest,
) -> Result<McugSubmissionResult, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::submit_announcement(&config_dir, request)
        .await
        .map_err(map_error)
}

#[tauri::command]
pub async fn submit_mcug_server(
    backend: State<'_, Backend>,
    request: SubmitMcugServerRequest,
) -> Result<McugSubmissionResult, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::submit_server(&config_dir, request)
        .await
        .map_err(map_error)
}

#[tauri::command]
pub async fn submit_mcug_recommendation(
    backend: State<'_, Backend>,
    request: SubmitMcugRecommendationRequest,
) -> Result<McugSubmissionResult, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::submit_recommendation(&config_dir, request)
        .await
        .map_err(map_error)
}

#[tauri::command]
pub async fn submit_mcug_quote(
    backend: State<'_, Backend>,
    request: SubmitMcugQuoteRequest,
) -> Result<McugSubmissionResult, ApiError> {
    let config_dir = backend.config_dir().to_owned();
    mcug_auth::submit_quote(&config_dir, request)
        .await
        .map_err(map_error)
}
