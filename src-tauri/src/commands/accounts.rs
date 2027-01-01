//! 账号、头像和登录会话命令。
//!
//! 登录状态是判别式会话；访问令牌不得通过 DTO 返回到前端。

use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

use super::{EVENT_AVATAR, emit, generated_id};
use crate::{
    core::avatar,
    core::external_auth::session::ExternalSession,
    core::microsoft::{self, Session},
    core::skin_export,
    model::{ApiError, AvatarInfo, LoginSessionInfo, ResourceKeyInfo, SavedInfo},
    state::Backend,
};

/// 读取当前或指定账号头像。
///
/// 磁盘读取、微软正版皮肤拉取与 base64 编码均在后台线程与 `backend.data` 锁外执行并走缓存；
/// `refresh = Some(true)` 时强制绕过缓存重新从 Mojang 拉取。
#[tauri::command]
pub async fn read_avatar(
    app: AppHandle,
    account_id: Option<String>,
    refresh: Option<bool>,
) -> AvatarInfo {
    let handle = app.clone();
    let force_refresh = refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        handle
            .state::<Backend>()
            .resolve_avatar(account_id.as_deref(), force_refresh)
    })
    .await
    .unwrap_or_else(|_| avatar::fallback_avatar("", "none"))
}

/// 查询指定账号或当前账号的披风。
#[tauri::command]
pub async fn read_cape(
    app: AppHandle,
    account_id: Option<String>,
    refresh: Option<bool>,
) -> Result<Option<String>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Backend>()
            .resolve_cape(account_id.as_deref(), refresh.unwrap_or(false))
    })
    .await
    .map_err(|_| internal_error("读取披风的后台任务意外结束。"))?
}

/// 将 PNG 皮肤导出到用户指定的文件。
#[tauri::command]
pub async fn export_skin(
    app: AppHandle,
    path: std::path::PathBuf,
    data_url: String,
) -> Result<String, ApiError> {
    let config_dir = app.state::<Backend>().config_dir().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        skin_export::export(&path, &data_url, &config_dir)
    })
    .await
    .map_err(|_| internal_error("导出皮肤的后台任务意外结束。"))?
    .map_err(|error| match error {
        skin_export::Error::Data(message) => {
            ApiError::validation("皮肤数据无效。", "dataUrl", message)
        }
        skin_export::Error::Path(message) => {
            ApiError::validation("导出路径无效。", "path", message)
        }
        skin_export::Error::Io(error) => ApiError {
            code: "IO_ERROR".into(),
            message: format!("无法导出皮肤：{error}"),
            retryable: true,
            field_errors: Default::default(),
        },
    })?;
    Ok("皮肤已导出。".into())
}

/// 创建设备码会话并启动后台授权轮询。
#[tauri::command]
pub async fn start_login(
    app: AppHandle,
    provider: String,
    account: Option<String>,
    password: Option<String>,
) -> Result<LoginSessionInfo, ApiError> {
    if provider != "microsoft" {
        return Err(ApiError::unsupported("start_login"));
    }
    drop((account, password));
    tauri::async_runtime::spawn_blocking(move || {
        let client = microsoft::client().map_err(|error| ApiError::from(&error))?;
        let code =
            microsoft::request_device_code(&client).map_err(|error| ApiError::from(&error))?;
        let id = generated_id("auth");
        let session = Arc::new(Session::new(&code));
        let initial = session_info(&id, session.status());
        let worker = session.clone();
        let backend = app.state::<Backend>();
        {
            let mut sessions = backend.login_sessions.lock().unwrap();
            sessions.retain(|_, session| session.retain());
            sessions.insert(id.clone(), LoginSession::Microsoft(session));
        }
        let worker_app = app.clone();
        if std::thread::Builder::new()
            .name("mcugl-microsoft-login".into())
            .spawn(move || {
                worker.run(&client, &code, |login| {
                    let backend = worker_app.state::<Backend>();
                    let id = login.account.id.clone();
                    backend.credentials.with_account(&id, || {
                        worker.complete(|| backend.save_microsoft_account(login))
                    });
                });
            })
            .is_err()
        {
            backend.login_sessions.lock().unwrap().remove(&id);
            return Err(internal_error("无法启动微软登录后台任务。"));
        }
        Ok(initial)
    })
    .await
    .map_err(|_| internal_error("微软登录后台任务意外结束。"))?
}

/// 按稳定 ID 切换当前账号。
#[tauri::command]
pub fn select_account(
    app: AppHandle,
    backend: State<'_, Backend>,
    account_id: String,
) -> Result<SavedInfo, ApiError> {
    {
        let mut data = backend.data.lock().unwrap();
        backend.select_account(&mut data, &account_id)?;
    }
    let avatar_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let avatar = avatar_app.state::<Backend>().resolve_current_avatar();
        emit(&avatar_app, EVENT_AVATAR, avatar);
    });
    Ok(SavedInfo::changed(
        "当前账号已切换。",
        vec![
            ResourceKeyInfo {
                kind: "overview".into(),
                instance_id: None,
            },
            ResourceKeyInfo {
                kind: "accounts".into(),
                instance_id: None,
            },
        ],
        vec![account_id],
    ))
}

/// Compatibility entry point for older frontpacks.
#[tauri::command]
pub fn add_offline_account(player: String) -> Result<SavedInfo, ApiError> {
    let _ = player;
    Err(ApiError::unsupported("add_offline_account"))
}

/// 按稳定 ID 移除本机保存的账号。
#[tauri::command]
pub fn forget_account(
    app: AppHandle,
    backend: State<'_, Backend>,
    account_id: String,
) -> Result<SavedInfo, ApiError> {
    backend.credentials.with_account(&account_id, || {
        let mut data = backend.data.lock().unwrap();
        backend.forget_account(&mut data, &account_id)
    })?;
    let avatar_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let avatar = avatar_app.state::<Backend>().resolve_current_avatar();
        emit(&avatar_app, EVENT_AVATAR, avatar);
    });
    Ok(SavedInfo::changed(
        "账号已从本机移除。",
        vec![
            ResourceKeyInfo {
                kind: "overview".into(),
                instance_id: None,
            },
            ResourceKeyInfo {
                kind: "accounts".into(),
                instance_id: None,
            },
        ],
        vec![account_id],
    ))
}

/// Compatibility entry point for older frontpacks.
#[tauri::command]
pub fn set_offline_skin(path: String) -> Result<AvatarInfo, ApiError> {
    let _ = path;
    Err(ApiError::unsupported("set_offline_skin"))
}

/// 返回值仅表示本地缓存是否成功落盘，远端失败始终返回错误。
#[tauri::command]
pub async fn upload_microsoft_skin(
    app: AppHandle,
    account_id: String,
    data_url: String,
    variant: String,
) -> Result<bool, ApiError> {
    change_skin(app, account_id, Some((data_url, variant))).await
}

#[tauri::command]
pub async fn reset_microsoft_skin(app: AppHandle, account_id: String) -> Result<bool, ApiError> {
    change_skin(app, account_id, None).await
}

async fn change_skin(
    app: AppHandle,
    id: String,
    input: Option<(String, String)>,
) -> Result<bool, ApiError> {
    tauri::async_runtime::spawn_blocking(move || change_skin_blocking(app, id, input))
        .await
        .map_err(|_| internal_error("更换在线皮肤的后台任务意外结束。"))?
}

fn change_skin_blocking(
    app: AppHandle,
    id: String,
    input: Option<(String, String)>,
) -> Result<bool, ApiError> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = BUSY
        .try_lock()
        .map_err(|_| ApiError::validation("已有皮肤操作正在进行。", "accountId", "请稍后再试"))?;
    let backend = app.state::<Backend>();
    let lookup = || {
        backend
            .data
            .lock()
            .unwrap()
            .state
            .accounts
            .iter()
            .find(|a| a.kind == "microsoft" && a.id == id)
            .cloned()
            .ok_or_else(|| {
                ApiError::validation("请选择有效的微软账号。", "accountId", "账号不可用")
            })
    };
    let account = lookup()?;
    let uuid = microsoft::store::uuid(&account).map_err(|e| ApiError::from(&e))?;
    if uuid.len() != 32 || !uuid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError::validation(
            "无效的角色 UUID。",
            "accountId",
            "UUID 无效",
        ));
    }
    let upload = input
        .map(|(url, variant)| microsoft::skin::Upload::parse(&url, &variant))
        .transpose()?;
    let action = match &upload {
        Some(skin) => format!("上传新皮肤（{}）", skin.variant),
        None => "恢复默认皮肤".into(),
    };
    let prompt = format!(
        "确认给 {} {action}？\nUUID  {uuid}\n这会修改 Minecraft Java 版在线角色，影响所有设备。",
        account.player
    );
    if !app
        .dialog()
        .message(prompt)
        .title("更改在线皮肤")
        .buttons(MessageDialogButtons::OkCancel)
        .blocking_show()
    {
        return Err(ApiError {
            code: "CANCELLED".into(),
            message: "已取消更换皮肤。".into(),
            retryable: false,
            field_errors: Default::default(),
        });
    }
    lookup()?;
    microsoft::skin::change(&backend.credentials, &account, upload.as_ref())
        .map_err(|e| ApiError::from(&e))?;
    let persisted = backend.avatar_cache.apply_microsoft_skin(
        backend.config_dir(),
        uuid,
        upload.as_ref().map(|skin| skin.bytes.as_slice()),
    );
    let active = backend
        .data
        .lock()
        .unwrap()
        .state
        .active_account_id
        .as_deref()
        == Some(&id);
    if active {
        emit(&app, EVENT_AVATAR, backend.resolve_avatar(Some(&id), false));
    }
    Ok(persisted)
}

/// 查询登录会话。
#[tauri::command]
pub fn get_login_session(
    backend: State<'_, Backend>,
    auth_session_id: String,
) -> Result<LoginSessionInfo, ApiError> {
    let session = find_session(&backend, &auth_session_id)?;
    Ok(match session {
        LoginSession::Microsoft(session) => session_info(&auth_session_id, session.status()),
        LoginSession::External(session) => session.status(),
    })
}

/// Microsoft 只有一个 Java 档案，重复选择该档案时返回已完成状态。
#[tauri::command]
pub fn select_login_profile(
    backend: State<'_, Backend>,
    auth_session_id: String,
    profile_id: Option<String>,
) -> Result<LoginSessionInfo, ApiError> {
    let status = match find_session(&backend, &auth_session_id)? {
        LoginSession::Microsoft(session) => session.status(),
        LoginSession::External(session) => return session.select(profile_id.as_deref()),
    };
    if let microsoft::Status::Succeeded(account_id) = &status {
        if profile_id
            .as_deref()
            .is_none_or(|id| account_id == id || account_id.strip_prefix("microsoft:") == Some(id))
        {
            return Ok(session_info(&auth_session_id, status));
        }
        return Err(ApiError::validation(
            "该角色不属于此登录会话。",
            "profileId",
            "请使用此会话的 Minecraft 档案 ID。",
        ));
    }
    Err(ApiError {
        code: "CONFLICT".into(),
        message: "此登录会话没有可选择的角色。".into(),
        retryable: false,
        field_errors: Default::default(),
    })
}

#[tauri::command]
pub fn cancel_login(
    backend: State<'_, Backend>,
    auth_session_id: String,
) -> Result<LoginSessionInfo, ApiError> {
    let session = find_session(&backend, &auth_session_id)?;
    Ok(match session {
        LoginSession::Microsoft(session) => session_info(&auth_session_id, session.cancel()),
        LoginSession::External(session) => session.cancel(),
    })
}

#[derive(Clone)]
pub(crate) enum LoginSession {
    Microsoft(Arc<Session>),
    External(Arc<ExternalSession>),
}

impl LoginSession {
    pub fn retain(&self) -> bool {
        match self {
            Self::Microsoft(session) => session.retain(),
            Self::External(session) => session.retain(),
        }
    }
}

fn find_session(backend: &Backend, id: &str) -> Result<LoginSession, ApiError> {
    backend
        .login_sessions
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .ok_or_else(|| ApiError {
            code: "NOT_FOUND".into(),
            message: "登录会话不存在。".into(),
            retryable: false,
            field_errors: Default::default(),
        })
}

pub(crate) fn session_info(id: &str, status: microsoft::Status) -> LoginSessionInfo {
    let auth_session_id = id.into();
    match status {
        microsoft::Status::Awaiting { url, user_code } => LoginSessionInfo::Variant0 {
            auth_session_id,
            authorization_url: url,
            user_code,
            state: serde_json::json!("awaitingAuthorization"),
        },
        microsoft::Status::Succeeded(account_id) => LoginSessionInfo::Variant2 {
            auth_session_id,
            account_id,
            state: serde_json::json!("succeeded"),
        },
        microsoft::Status::Failed(error) => LoginSessionInfo::Variant3 {
            auth_session_id,
            error: crate::schema_dto::generated::accounts::ApiError {
                code: error
                    .code
                    .parse()
                    .expect("login error code must match the account schema"),
                message: error.message.clone(),
                retryable: error.retryable,
                field_errors: error.field_errors.clone(),
            },
            state: serde_json::json!("failed"),
        },
        microsoft::Status::Cancelled | microsoft::Status::Expired => {
            let state = if matches!(status, microsoft::Status::Cancelled) {
                "cancelled"
            } else {
                "expired"
            };
            serde_json::from_value(serde_json::json!({"state": state, "authSessionId": id}))
                .expect("login terminal state must match the account schema")
        }
    }
}

fn internal_error(message: &str) -> ApiError {
    ApiError {
        code: "INTERNAL_ERROR".into(),
        message: message.into(),
        retryable: true,
        field_errors: Default::default(),
    }
}
