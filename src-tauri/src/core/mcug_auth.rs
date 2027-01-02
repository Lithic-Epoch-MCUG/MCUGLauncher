//! MCUG 社团官网账号授权（本地回调 + 手动授权码兜底）、凭据存储、个人资料、
//! 在线游玩状态上报、好友系统与社区站内投稿。

use std::{
    fs,
    io::Write,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::oneshot,
};

const API_BASE: &str = "https://api.mcug.cn/v1";
const AUTH_BROWSER_URL: &str = "https://www.mcug.cn/auth/launcher";
const API_EXCHANGE_URL: &str = "https://api.mcug.cn/v1/auth/exchange";
const API_ME_URL: &str = "https://api.mcug.cn/v1/auth/me";
const API_LOGOUT_URL: &str = "https://api.mcug.cn/v1/auth/logout";
const API_PRESENCE_URL: &str = "https://api.mcug.cn/v1/presence";
const API_PROFILE_URL: &str = "https://api.mcug.cn/v1/user/profile";
const API_AVATAR_URL: &str = "https://api.mcug.cn/v1/user/avatar";
const API_FRIENDS_URL: &str = "https://api.mcug.cn/v1/friends";
const API_FRIENDS_SEARCH_URL: &str = "https://api.mcug.cn/v1/friends/search";
const API_FRIENDS_REQUEST_URL: &str = "https://api.mcug.cn/v1/friends/request";
const API_ANNOUNCEMENTS_URL: &str = "https://api.mcug.cn/v1/announcements";
const API_SERVERS_URL: &str = "https://api.mcug.cn/v1/servers";
const API_RECOMMENDATIONS_URL: &str = "https://api.mcug.cn/v1/recommendations";
const API_QUOTES_URL: &str = "https://api.mcug.cn/v1/quotes";
const SITE_ORIGIN: &str = "https://www.mcug.cn";

const KEYRING_SERVICE: &str = "com.mcug.launcher.mcug";
const KEYRING_USER: &str = "club-token";
const PROFILE_FILE: &str = "mcug-account.json";

/// `dataUrl` 允许的最大字节长度（约 512 KB 原始图片经 Base64 编码后 ~700 KB）。
const MAX_AVATAR_DATA_URL_BYTES: usize = 768 * 1024;

static SHUTDOWN_SENT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct McugPresenceInfo {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub is_online: bool,
    #[serde(default)]
    pub server_name: String,
    #[serde(default)]
    pub game_version: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McugAccountInfo {
    pub id: String,
    pub email: String,
    pub nickname: String,
    pub avatar_url: String,
    pub mc_username: String,
    #[serde(default)]
    pub bio: String,
    #[serde(default)]
    pub qq_number: String,
    pub role: String,
    pub expires_at: String,
    #[serde(default)]
    pub presence: Option<McugPresenceInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McugAccountStateInfo {
    pub logged_in: bool,
    pub expired: bool,
    pub user: Option<McugAccountInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McugPublicUserInfo {
    pub id: String,
    pub nickname: String,
    pub avatar_url: String,
    pub mc_username: String,
    pub bio: String,
    pub role: String,
    pub presence: Option<McugPresenceInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McugFriendEntryInfo {
    pub friendship_id: String,
    pub status: String,
    pub created_at: String,
    pub user: McugPublicUserInfo,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct McugFriendsSnapshotInfo {
    pub friends: Vec<McugFriendEntryInfo>,
    pub incoming: Vec<McugFriendEntryInfo>,
    pub outgoing: Vec<McugFriendEntryInfo>,
    pub blocked: Vec<McugFriendEntryInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McugSearchUserInfo {
    pub id: String,
    pub nickname: String,
    pub avatar_url: String,
    pub mc_username: String,
    pub bio: String,
    pub role: String,
    pub relation: String,
    pub friendship_id: String,
    pub presence: Option<McugPresenceInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McugSubmissionResult {
    pub id: String,
    pub status: String,
    pub published: bool,
    pub message: String,
}

#[derive(Clone, Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct McugProfileUpdateRequest {
    pub nickname: Option<String>,
    pub bio: Option<String>,
    pub qq_number: Option<String>,
    pub mc_username: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitMcugAnnouncementRequest {
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub tag_variant: Option<String>,
    #[serde(default)]
    pub servers: Option<Vec<String>>,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub featured: Option<bool>,
    #[serde(default)]
    pub publish_now: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitMcugServerRequest {
    pub name: String,
    pub version: String,
    pub summary: String,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub authentication: Option<String>,
    #[serde(default)]
    pub loader: Option<String>,
    #[serde(default)]
    pub client_info: Option<String>,
    #[serde(default)]
    pub download_url: Option<String>,
    #[serde(default)]
    pub audience: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub wiki_slug: Option<String>,
    #[serde(default)]
    pub run_status: Option<String>,
    #[serde(default)]
    pub publish_now: Option<bool>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitMcugRecommendationRequest {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub publish_now: Option<bool>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitMcugQuoteRequest {
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub publish_now: Option<bool>,
}

#[derive(Debug)]
pub(crate) enum AuthError {
    Validation(String),
    Cancelled,
    Network(String),
    Storage(String),
    Unauthorized(String),
}

impl AuthError {
    pub(crate) fn message(&self) -> &str {
        match self {
            Self::Validation(msg)
            | Self::Network(msg)
            | Self::Storage(msg)
            | Self::Unauthorized(msg) => msg,
            Self::Cancelled => "已取消 MCUG 账号登录。",
        }
    }
}

fn os_device_name() -> String {
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    };
    format!("MCUGLauncher ({os})")
}

fn http_client(timeout_secs: u64) -> Result<reqwest::Client, AuthError> {
    reqwest::Client::builder()
        .user_agent("MCUGLauncher/0.22")
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| AuthError::Network(format!("初始化网络客户端失败：{e}")))
}

fn normalize_avatar_url(raw: Option<&str>) -> String {
    let value = raw.unwrap_or_default().trim().to_owned();
    if value.is_empty() {
        return String::new();
    }
    if value.starts_with("data:image/") || value.starts_with("https://") {
        return value;
    }
    if value.starts_with('/') && !value.starts_with("//") {
        return format!("{SITE_ORIGIN}{value}");
    }
    String::new()
}

fn str_field(obj: &Map<String, Value>, keys: &[&str]) -> String {
    for key in keys {
        if let Some(s) = obj.get(*key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    String::new()
}

fn parse_presence(val: Option<&Value>) -> Option<McugPresenceInfo> {
    let obj = val?.as_object()?;
    let status = str_field(obj, &["status"]).to_ascii_uppercase();
    let is_online = obj
        .get("isOnline")
        .or_else(|| obj.get("online"))
        .and_then(Value::as_bool)
        .unwrap_or(matches!(status.as_str(), "ONLINE" | "PLAYING"));
    let server_name = str_field(obj, &["serverName", "server"]);
    let game_version = str_field(obj, &["gameVersion", "version"]);
    let updated_at = str_field(obj, &["updatedAt"]);
    if status.is_empty() && !is_online && server_name.is_empty() && game_version.is_empty() {
        return None;
    }
    Some(McugPresenceInfo {
        status: if status.is_empty() {
            if is_online {
                "ONLINE".into()
            } else {
                "OFFLINE".into()
            }
        } else {
            status
        },
        is_online,
        server_name,
        game_version,
        updated_at,
    })
}

fn parse_account_value(val: &Value, fallback_expires: Option<String>) -> Option<McugAccountInfo> {
    let obj = val.as_object()?;
    let id = str_field(obj, &["id", "userId"]);
    let email = str_field(obj, &["email"]);
    let raw_nick = str_field(obj, &["nickname", "name"]);
    if id.is_empty() && email.is_empty() && raw_nick.is_empty() {
        return None;
    }
    let nickname = if raw_nick.is_empty() {
        email
            .split('@')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("MCUG 成员")
            .to_owned()
    } else {
        raw_nick
    };
    let avatar_raw = obj
        .get("avatarUrl")
        .or_else(|| obj.get("avatar"))
        .and_then(Value::as_str);
    let role = {
        let r = str_field(obj, &["role"]);
        if r.is_empty() { "USER".to_owned() } else { r }
    };
    let expires_at = {
        let e = str_field(obj, &["expiresAt"]);
        if e.is_empty() {
            fallback_expires.unwrap_or_default()
        } else {
            e
        }
    };
    Some(McugAccountInfo {
        id,
        email,
        nickname,
        avatar_url: normalize_avatar_url(avatar_raw),
        mc_username: str_field(obj, &["mcUsername"]),
        bio: str_field(obj, &["bio"]),
        qq_number: str_field(obj, &["qqNumber", "qq"]),
        role,
        expires_at,
        presence: parse_presence(obj.get("presence")),
    })
}

fn parse_public_user(val: &Value) -> Option<McugPublicUserInfo> {
    let obj = val.as_object()?;
    let id = str_field(obj, &["id", "userId"]);
    let raw_nick = str_field(obj, &["nickname", "name"]);
    if id.is_empty() && raw_nick.is_empty() {
        return None;
    }
    let avatar_raw = obj
        .get("avatarUrl")
        .or_else(|| obj.get("avatar"))
        .and_then(Value::as_str);
    let role = {
        let r = str_field(obj, &["role"]);
        if r.is_empty() { "USER".to_owned() } else { r }
    };
    Some(McugPublicUserInfo {
        id,
        nickname: if raw_nick.is_empty() {
            "MCUG 成员".into()
        } else {
            raw_nick
        },
        avatar_url: normalize_avatar_url(avatar_raw),
        mc_username: str_field(obj, &["mcUsername"]),
        bio: str_field(obj, &["bio"]),
        role,
        presence: parse_presence(obj.get("presence")),
    })
}

fn parse_friend_entry(val: &Value, default_status: &str) -> Option<McugFriendEntryInfo> {
    let obj = val.as_object()?;
    let friendship_id = str_field(obj, &["friendshipId", "id"]);
    let status = {
        let s = str_field(obj, &["status"]);
        if s.is_empty() {
            default_status.to_owned()
        } else {
            s
        }
    };
    let created_at = str_field(obj, &["createdAt", "updatedAt"]);
    let user_val = obj
        .get("user")
        .or_else(|| obj.get("friend"))
        .or_else(|| obj.get("requester"))
        .or_else(|| obj.get("addressee"))
        .or_else(|| obj.get("target"))
        .unwrap_or(val);
    let mut user = parse_public_user(user_val)?;
    if user.presence.is_none() {
        user.presence = parse_presence(obj.get("presence"));
    }
    Some(McugFriendEntryInfo {
        friendship_id: if friendship_id.is_empty() {
            user.id.clone()
        } else {
            friendship_id
        },
        status,
        created_at,
        user,
    })
}

fn parse_friend_list(val: Option<&Value>, default_status: &str) -> Vec<McugFriendEntryInfo> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| parse_friend_entry(item, default_status))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_friends_snapshot(body: &Value) -> McugFriendsSnapshotInfo {
    McugFriendsSnapshotInfo {
        friends: parse_friend_list(body.get("friends"), "ACCEPTED"),
        incoming: parse_friend_list(body.get("incoming"), "PENDING"),
        outgoing: parse_friend_list(body.get("outgoing"), "PENDING"),
        blocked: parse_friend_list(body.get("blocked"), "BLOCKED"),
    }
}

fn parse_search_users(body: &Value) -> Vec<McugSearchUserInfo> {
    let items = body
        .as_array()
        .or_else(|| body.get("items").and_then(Value::as_array))
        .or_else(|| body.get("users").and_then(Value::as_array))
        .or_else(|| body.get("results").and_then(Value::as_array));
    let Some(arr) = items else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let user_val = obj.get("user").unwrap_or(item);
            let user = parse_public_user(user_val)?;
            let relation = str_field(
                obj,
                &["relation", "friendshipStatus", "relationship", "status"],
            )
            .to_ascii_lowercase();
            let friendship_id = str_field(obj, &["friendshipId"]);
            Some(McugSearchUserInfo {
                id: user.id,
                nickname: user.nickname,
                avatar_url: user.avatar_url,
                mc_username: user.mc_username,
                bio: user.bio,
                role: user.role,
                relation: if relation.is_empty() {
                    "none".into()
                } else {
                    relation
                },
                friendship_id,
                presence: user
                    .presence
                    .or_else(|| parse_presence(obj.get("presence"))),
            })
        })
        .collect()
}

fn extract_api_error(body: &[u8], fallback: String) -> String {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .or_else(|| v.get("message"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(fallback)
}

fn validate_path_segment(id: &str, label: &str) -> Result<String, AuthError> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains("..")
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(AuthError::Validation(format!("{label}格式无效。")));
    }
    Ok(trimmed.to_owned())
}

fn keyring_entry() -> Result<keyring::Entry, AuthError> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|_| AuthError::Storage("无法访问系统凭据库。".into()))
}

fn read_token() -> Result<Option<String>, AuthError> {
    match keyring_entry()?.get_secret() {
        Ok(bytes) => {
            let token = String::from_utf8(bytes)
                .map_err(|_| AuthError::Storage("本地 MCUG 登录凭据已损坏。".into()))?;
            let trimmed = token.trim();
            Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(AuthError::Storage(
            "无法读取系统凭据库中的 MCUG 凭据。".into(),
        )),
    }
}

fn require_token() -> Result<String, AuthError> {
    read_token()?.ok_or_else(|| AuthError::Unauthorized("请先登录 MCUG 社团账号。".into()))
}

fn write_token(token: &str) -> Result<(), AuthError> {
    keyring_entry()?
        .set_secret(token.as_bytes())
        .map_err(|_| AuthError::Storage("无法将 MCUG 登录凭据写入系统凭据库。".into()))
}

fn delete_token() {
    if let Ok(entry) = keyring_entry() {
        let _ = entry.delete_credential();
    }
}

fn read_profile(config_dir: &Path) -> Option<McugAccountInfo> {
    let bytes = fs::read(config_dir.join(PROFILE_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_profile(config_dir: &Path, info: &McugAccountInfo) -> Result<(), AuthError> {
    fs::create_dir_all(config_dir)
        .map_err(|e| AuthError::Storage(format!("创建配置目录失败：{e}")))?;
    let bytes = serde_json::to_vec_pretty(info)
        .map_err(|e| AuthError::Storage(format!("序列化用户信息失败：{e}")))?;
    let mut tmp = tempfile::NamedTempFile::new_in(config_dir)
        .map_err(|e| AuthError::Storage(format!("写入临时文件失败：{e}")))?;
    tmp.write_all(&bytes)
        .map_err(|e| AuthError::Storage(format!("写入用户信息失败：{e}")))?;
    tmp.as_file()
        .sync_all()
        .map_err(|e| AuthError::Storage(format!("同步用户信息失败：{e}")))?;
    tmp.persist(config_dir.join(PROFILE_FILE))
        .map_err(|e| AuthError::Storage(format!("保存用户信息失败：{}", e.error)))?;
    Ok(())
}

fn clear_local(config_dir: &Path) {
    delete_token();
    let _ = fs::remove_file(config_dir.join(PROFILE_FILE));
}

pub(crate) async fn bind_callback_listener() -> Result<(TcpListener, String, String), AuthError> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| AuthError::Network(format!("无法监听本地回调端口：{e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| AuthError::Network(format!("读取本地回调端口失败：{e}")))?
        .port();
    let state = uuid::Uuid::new_v4().simple().to_string();
    let auth_url = format!("{AUTH_BROWSER_URL}?port={port}&state={state}&device=MCUGLauncher");
    Ok((listener, state, auth_url))
}

fn parse_callback_query(request_line: &str) -> Option<(String, String)> {
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?;
    let target = parts.next()?;
    if !method.eq_ignore_ascii_case("GET") {
        return None;
    }
    let full = format!("http://127.0.0.1{target}");
    let url = reqwest::Url::parse(&full).ok()?;
    if url.path() != "/callback" {
        return None;
    }
    let mut code = None;
    let mut state = None;
    for (k, v) in url.query_pairs() {
        if k == "code" {
            code = Some(v.into_owned());
        } else if k == "state" {
            state = Some(v.into_owned());
        }
    }
    Some((code?, state?))
}

fn callback_html(ok: bool, message: &str) -> String {
    let accent = if ok { "#001838" } else { "#b91c1c" };
    let title = if ok {
        "授权成功"
    } else {
        "授权未完成"
    };
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>{title} - MCUG Launcher</title>\
<style>body{{margin:0;min-height:100vh;display:grid;place-items:center;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI','Microsoft YaHei UI',sans-serif;background:#f5f7fb;color:#0f172a}}\
.card{{max-width:420px;padding:28px 32px;border-radius:18px;background:#fff;box-shadow:0 12px 32px rgba(15,23,42,.08);text-align:center}}\
h1{{margin:0 0 10px;font-size:20px;color:{accent}}}p{{margin:0;font-size:14px;line-height:1.6;color:#475569}}</style></head>\
<body><div class=\"card\"><h1>{title}</h1><p>{message}</p></div></body></html>"
    )
}

async fn write_http_response(stream: &mut tokio::net::TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

pub(crate) async fn wait_for_callback(
    listener: TcpListener,
    expected_state: String,
    mut cancel_rx: oneshot::Receiver<()>,
) -> Result<String, AuthError> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(AuthError::Network(
                "等待浏览器授权超时，请重试或手动粘贴授权码。".into(),
            ));
        }

        let accept = tokio::select! {
            _ = &mut cancel_rx => return Err(AuthError::Cancelled),
            _ = tokio::time::sleep(remaining) => {
                return Err(AuthError::Network("等待浏览器授权超时，请重试或手动粘贴授权码。".into()));
            }
            accepted = listener.accept() => accepted,
        };

        let Ok((mut stream, _)) = accept else {
            continue;
        };

        let mut buf = [0u8; 4096];
        let Ok(Ok(n)) = tokio::time::timeout(Duration::from_secs(3), stream.read(&mut buf)).await
        else {
            continue;
        };
        if n == 0 {
            continue;
        }

        let text = String::from_utf8_lossy(&buf[..n]);
        let first_line = text.lines().next().unwrap_or_default();
        let Some((code, state)) = parse_callback_query(first_line) else {
            let html = callback_html(false, "忽略无效回调路径，请从 MCUG 官网授权页完成登录。");
            write_http_response(&mut stream, "404 Not Found", &html).await;
            continue;
        };

        if state != expected_state {
            let html = callback_html(
                false,
                "授权状态校验失败（state 不一致），请回到启动器重新发起登录。",
            );
            write_http_response(&mut stream, "400 Bad Request", &html).await;
            continue;
        }

        let trimmed = code.trim().to_owned();
        if trimmed.is_empty() {
            let html = callback_html(false, "未收到有效授权码，请重试。");
            write_http_response(&mut stream, "400 Bad Request", &html).await;
            continue;
        }

        let html = callback_html(
            true,
            "MCUG Launcher 已收到授权，你可以关闭此页面并返回启动器。",
        );
        write_http_response(&mut stream, "200 OK", &html).await;
        return Ok(trimmed);
    }
}

pub(crate) async fn exchange_code(
    config_dir: &Path,
    code: &str,
) -> Result<McugAccountInfo, AuthError> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return Err(AuthError::Validation("请输入有效的 MCUG 授权码。".into()));
    }
    let client = http_client(12)?;
    let response = client
        .post(API_EXCHANGE_URL)
        .json(&serde_json::json!({
            "code": trimmed,
            "deviceName": os_device_name(),
        }))
        .send()
        .await
        .map_err(|e| AuthError::Network(format!("连接 MCUG 授权服务失败：{e}")))?;

    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取 MCUG 授权响应失败：{e}")))?;

    if !status.is_success() {
        let detail = extract_api_error(
            &body,
            format!("授权码无效或已过期（HTTP {}）", status.as_u16()),
        );
        return Err(AuthError::Unauthorized(detail));
    }

    let parsed: Value = serde_json::from_slice(&body)
        .map_err(|_| AuthError::Network("MCUG 授权返回格式无效。".into()))?;
    let token = parsed
        .get("token")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if token.is_empty() {
        return Err(AuthError::Network("MCUG 授权未返回有效令牌。".into()));
    }

    let expires_at = parsed
        .get("expiresAt")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let user_val = parsed.get("user").unwrap_or(&parsed);
    let account = parse_account_value(user_val, expires_at)
        .ok_or_else(|| AuthError::Network("MCUG 授权未返回有效用户信息。".into()))?;

    write_token(token)?;
    write_profile(config_dir, &account)?;
    Ok(account)
}

pub(crate) async fn get_account_state(
    config_dir: &Path,
    refresh: bool,
) -> Result<McugAccountStateInfo, AuthError> {
    let Some(token) = read_token()? else {
        let _ = fs::remove_file(config_dir.join(PROFILE_FILE));
        return Ok(McugAccountStateInfo {
            logged_in: false,
            expired: false,
            user: None,
        });
    };

    let cached = read_profile(config_dir);
    if !refresh && let Some(user) = cached {
        return Ok(McugAccountStateInfo {
            logged_in: true,
            expired: false,
            user: Some(user),
        });
    }

    let client = http_client(10)?;
    let response = match client.get(API_ME_URL).bearer_auth(&token).send().await {
        Ok(resp) => resp,
        Err(_) => {
            return Ok(McugAccountStateInfo {
                logged_in: cached.is_some(),
                expired: false,
                user: cached,
            });
        }
    };

    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        clear_local(config_dir);
        return Ok(McugAccountStateInfo {
            logged_in: false,
            expired: true,
            user: None,
        });
    }

    if !response.status().is_success() {
        return Ok(McugAccountStateInfo {
            logged_in: cached.is_some(),
            expired: false,
            user: cached,
        });
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取 MCUG 用户信息失败：{e}")))?;
    let Ok(parsed) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(McugAccountStateInfo {
            logged_in: cached.is_some(),
            expired: false,
            user: cached,
        });
    };

    let previous_expires = cached.as_ref().map(|u| u.expires_at.clone());
    let top_expires = parsed
        .get("expiresAt")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or(previous_expires);
    let user_val = parsed.get("user").unwrap_or(&parsed);
    let Some(mut account) = parse_account_value(user_val, top_expires) else {
        return Ok(McugAccountStateInfo {
            logged_in: cached.is_some(),
            expired: false,
            user: cached,
        });
    };
    if account.presence.is_none() {
        account.presence = parse_presence(parsed.get("presence"));
    }
    let _ = write_profile(config_dir, &account);
    Ok(McugAccountStateInfo {
        logged_in: true,
        expired: false,
        user: Some(account),
    })
}

pub(crate) async fn logout(config_dir: &Path) {
    if let Ok(Some(token)) = read_token()
        && let Ok(client) = http_client(4)
    {
        let _ = client
            .post(API_PRESENCE_URL)
            .bearer_auth(&token)
            .json(&serde_json::json!({ "status": "OFFLINE" }))
            .send()
            .await;
        let _ = client.post(API_LOGOUT_URL).bearer_auth(&token).send().await;
    }
    clear_local(config_dir);
}

pub(crate) async fn report_presence(
    status: &str,
    server_name: Option<&str>,
    game_version: Option<&str>,
) -> Result<bool, AuthError> {
    let normalized = status.trim().to_ascii_uppercase();
    if !matches!(normalized.as_str(), "ONLINE" | "PLAYING" | "OFFLINE") {
        return Err(AuthError::Validation("不支持的在线状态值。".into()));
    }
    let Some(token) = read_token()? else {
        return Ok(false);
    };
    let mut payload = Map::new();
    payload.insert("status".into(), Value::String(normalized.clone()));
    if normalized == "PLAYING" {
        if let Some(name) = server_name.map(str::trim).filter(|s| !s.is_empty()) {
            payload.insert("serverName".into(), Value::String(name.into()));
        }
        if let Some(ver) = game_version.map(str::trim).filter(|s| !s.is_empty()) {
            payload.insert("gameVersion".into(), Value::String(ver.into()));
        }
    }
    let client = http_client(6)?;
    let _ = client
        .post(API_PRESENCE_URL)
        .bearer_auth(&token)
        .json(&Value::Object(payload))
        .send()
        .await;
    Ok(true)
}

/// 关闭启动器时发送一次极速离线状态通知（1.5 秒超时，不阻塞退出）。
pub(crate) fn send_offline_on_shutdown() {
    if SHUTDOWN_SENT.swap(true, Ordering::SeqCst) {
        return;
    }
    let Ok(Some(token)) = read_token() else {
        return;
    };
    if let Ok(client) = reqwest::blocking::Client::builder()
        .user_agent("MCUGLauncher/0.22")
        .connect_timeout(Duration::from_millis(800))
        .timeout(Duration::from_millis(1500))
        .build()
    {
        let _ = client
            .post(API_PRESENCE_URL)
            .bearer_auth(&token)
            .json(&serde_json::json!({ "status": "OFFLINE" }))
            .send();
    }
}

/// 修改社团账号个人资料：`PATCH /v1/user/profile`（仅发送前端显式传入的字段）。
pub(crate) async fn update_profile(
    config_dir: &Path,
    request: McugProfileUpdateRequest,
) -> Result<McugAccountInfo, AuthError> {
    let token = require_token()?;
    let mut payload = Map::new();
    if let Some(v) = request.nickname {
        let trimmed = v.trim();
        if trimmed.is_empty() {
            return Err(AuthError::Validation("昵称不能为空。".into()));
        }
        payload.insert("nickname".into(), Value::String(trimmed.to_owned()));
    }
    if let Some(v) = request.bio {
        payload.insert("bio".into(), Value::String(v.trim().to_owned()));
    }
    if let Some(v) = request.qq_number {
        payload.insert("qqNumber".into(), Value::String(v.trim().to_owned()));
    }
    if let Some(v) = request.mc_username {
        payload.insert("mcUsername".into(), Value::String(v.trim().to_owned()));
    }
    if payload.is_empty() {
        return Err(AuthError::Validation("请至少修改一项个人资料。".into()));
    }

    let client = http_client(12)?;
    let response = client
        .patch(API_PROFILE_URL)
        .bearer_auth(&token)
        .json(&Value::Object(payload))
        .send()
        .await
        .map_err(|e| AuthError::Network(format!("更新个人资料失败：{e}")))?;

    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取资料更新响应失败：{e}")))?;

    if status == reqwest::StatusCode::UNAUTHORIZED {
        clear_local(config_dir);
        return Err(AuthError::Unauthorized(
            "登录状态已过期，请重新登录。".into(),
        ));
    }
    if !status.is_success() {
        let detail = extract_api_error(&body, format!("更新资料失败（HTTP {}）", status.as_u16()));
        return Err(AuthError::Validation(detail));
    }

    let previous_expires = read_profile(config_dir).map(|u| u.expires_at);
    if let Ok(parsed) = serde_json::from_slice::<Value>(&body)
        && let Some(account) =
            parse_account_value(parsed.get("user").unwrap_or(&parsed), previous_expires)
    {
        let _ = write_profile(config_dir, &account);
        return Ok(account);
    }

    get_account_state(config_dir, true)
        .await?
        .user
        .ok_or_else(|| AuthError::Network("无法获取更新后的账号资料。".into()))
}

/// 更换头像：`POST /v1/user/avatar`（采用 `dataUrl` JSON 方式，前端已裁切压缩至 256×256、<= 512 KB）。
pub(crate) async fn upload_avatar(
    config_dir: &Path,
    data_url: &str,
) -> Result<McugAccountInfo, AuthError> {
    let trimmed = data_url.trim();
    if !trimmed.starts_with("data:image/") {
        return Err(AuthError::Validation(
            "头像数据格式无效，请选择图片文件。".into(),
        ));
    }
    if trimmed.len() > MAX_AVATAR_DATA_URL_BYTES {
        return Err(AuthError::Validation(
            "压缩后的头像仍超过 512 KB，请换一张图片。".into(),
        ));
    }

    let token = require_token()?;
    let client = http_client(15)?;
    let response = client
        .post(API_AVATAR_URL)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "dataUrl": trimmed }))
        .send()
        .await
        .map_err(|e| AuthError::Network(format!("上传头像失败：{e}")))?;

    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取头像上传响应失败：{e}")))?;

    if status == reqwest::StatusCode::UNAUTHORIZED {
        clear_local(config_dir);
        return Err(AuthError::Unauthorized(
            "登录状态已过期，请重新登录。".into(),
        ));
    }
    if !status.is_success() {
        let detail = extract_api_error(&body, format!("更换头像失败（HTTP {}）", status.as_u16()));
        return Err(AuthError::Validation(detail));
    }

    let previous = read_profile(config_dir);
    let previous_expires = previous.as_ref().map(|u| u.expires_at.clone());
    if let Ok(parsed) = serde_json::from_slice::<Value>(&body) {
        if let Some(account) =
            parse_account_value(parsed.get("user").unwrap_or(&parsed), previous_expires)
        {
            let _ = write_profile(config_dir, &account);
            return Ok(account);
        }
        if let Some(avatar_raw) = parsed.get("avatarUrl").and_then(Value::as_str)
            && let Some(mut cached) = previous
        {
            let normalized = normalize_avatar_url(Some(avatar_raw));
            if !normalized.is_empty() {
                cached.avatar_url = normalized;
                let _ = write_profile(config_dir, &cached);
                return Ok(cached);
            }
        }
    }

    get_account_state(config_dir, true)
        .await?
        .user
        .ok_or_else(|| AuthError::Network("无法获取更新后的头像信息。".into()))
}

/// 获取好友列表与申请（含好友实时在线/游玩状态）：`GET /v1/friends`。
pub(crate) async fn list_friends(config_dir: &Path) -> Result<McugFriendsSnapshotInfo, AuthError> {
    let token = require_token()?;
    let client = http_client(10)?;
    let response = client
        .get(API_FRIENDS_URL)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| AuthError::Network(format!("获取好友列表失败：{e}")))?;

    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取好友列表失败：{e}")))?;

    if status == reqwest::StatusCode::UNAUTHORIZED {
        clear_local(config_dir);
        return Err(AuthError::Unauthorized(
            "登录状态已过期，请重新登录。".into(),
        ));
    }
    if !status.is_success() {
        let detail = extract_api_error(
            &body,
            format!("获取好友列表失败（HTTP {}）", status.as_u16()),
        );
        return Err(AuthError::Network(detail));
    }

    let parsed: Value = serde_json::from_slice(&body)
        .map_err(|_| AuthError::Network("好友列表返回格式无效。".into()))?;
    Ok(parse_friends_snapshot(&parsed))
}

/// 搜索社团玩家：`GET /v1/friends/search?q=关键词`。
pub(crate) async fn search_users(
    config_dir: &Path,
    query: &str,
) -> Result<Vec<McugSearchUserInfo>, AuthError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let token = require_token()?;
    let url = reqwest::Url::parse_with_params(API_FRIENDS_SEARCH_URL, &[("q", trimmed)])
        .map_err(|e| AuthError::Validation(format!("搜索关键词无效：{e}")))?;

    let client = http_client(10)?;
    let response = client
        .get(url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| AuthError::Network(format!("搜索社团玩家失败：{e}")))?;

    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取搜索结果失败：{e}")))?;

    if status == reqwest::StatusCode::UNAUTHORIZED {
        clear_local(config_dir);
        return Err(AuthError::Unauthorized(
            "登录状态已过期，请重新登录。".into(),
        ));
    }
    if !status.is_success() {
        let detail = extract_api_error(&body, format!("搜索玩家失败（HTTP {}）", status.as_u16()));
        return Err(AuthError::Network(detail));
    }

    let parsed: Value = serde_json::from_slice(&body)
        .map_err(|_| AuthError::Network("搜索结果格式无效。".into()))?;
    Ok(parse_search_users(&parsed))
}

/// 发起好友申请：`POST /v1/friends/request`。
pub(crate) async fn send_friend_request(
    config_dir: &Path,
    target_user_id: &str,
) -> Result<String, AuthError> {
    let target = validate_path_segment(target_user_id, "目标用户 ID")?;
    let token = require_token()?;
    let client = http_client(10)?;
    let response = client
        .post(API_FRIENDS_REQUEST_URL)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "targetUserId": target }))
        .send()
        .await
        .map_err(|e| AuthError::Network(format!("发送好友申请失败：{e}")))?;

    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取好友申请响应失败：{e}")))?;

    if status == reqwest::StatusCode::UNAUTHORIZED {
        clear_local(config_dir);
        return Err(AuthError::Unauthorized(
            "登录状态已过期，请重新登录。".into(),
        ));
    }
    if !status.is_success() {
        let detail = extract_api_error(
            &body,
            format!("发送好友申请失败（HTTP {}）", status.as_u16()),
        );
        return Err(AuthError::Validation(detail));
    }

    let msg = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_owned))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "好友申请已发送。".into());
    Ok(msg)
}

/// 处理好友申请/拉黑/解除拉黑：`PATCH /v1/friends/:friendshipId`。
pub(crate) async fn act_friend(
    config_dir: &Path,
    friendship_id: &str,
    action: &str,
) -> Result<String, AuthError> {
    let fid = validate_path_segment(friendship_id, "好友关系 ID")?;
    let act = action.trim().to_ascii_lowercase();
    if !matches!(act.as_str(), "accept" | "reject" | "block" | "unblock") {
        return Err(AuthError::Validation("不支持的好友操作类型。".into()));
    }
    let token = require_token()?;
    let url = format!("{API_BASE}/friends/{fid}");
    let client = http_client(10)?;
    let response = client
        .patch(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "action": act }))
        .send()
        .await
        .map_err(|e| AuthError::Network(format!("处理好友操作失败：{e}")))?;

    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取好友操作响应失败：{e}")))?;

    if status == reqwest::StatusCode::UNAUTHORIZED {
        clear_local(config_dir);
        return Err(AuthError::Unauthorized(
            "登录状态已过期，请重新登录。".into(),
        ));
    }
    if !status.is_success() {
        let detail = extract_api_error(&body, format!("好友操作失败（HTTP {}）", status.as_u16()));
        return Err(AuthError::Validation(detail));
    }

    let fallback = match act.as_str() {
        "accept" => "已同意好友申请。",
        "reject" => "已拒绝好友申请。",
        "block" => "已加入黑名单。",
        "unblock" => "已移出黑名单。",
        _ => "好友状态已更新。",
    };
    let msg = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_owned))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| fallback.into());
    Ok(msg)
}

/// 删除好友或撤回申请：`DELETE /v1/friends/:friendshipId`。
pub(crate) async fn delete_friend(
    config_dir: &Path,
    friendship_id: &str,
) -> Result<String, AuthError> {
    let fid = validate_path_segment(friendship_id, "好友关系 ID")?;
    let token = require_token()?;
    let url = format!("{API_BASE}/friends/{fid}");
    let client = http_client(10)?;
    let response = client
        .delete(&url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| AuthError::Network(format!("删除好友失败：{e}")))?;

    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取删除好友响应失败：{e}")))?;

    if status == reqwest::StatusCode::UNAUTHORIZED {
        clear_local(config_dir);
        return Err(AuthError::Unauthorized(
            "登录状态已过期，请重新登录。".into(),
        ));
    }
    if !status.is_success() {
        let detail = extract_api_error(&body, format!("删除好友失败（HTTP {}）", status.as_u16()));
        return Err(AuthError::Validation(detail));
    }

    let msg = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_owned))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "已移除好友关系。".into());
    Ok(msg)
}

fn parse_submission_result(body: &[u8], requested_publish: bool) -> McugSubmissionResult {
    let parsed = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
    let item = parsed
        .get("item")
        .or_else(|| parsed.get("announcement"))
        .or_else(|| parsed.get("recommendation"))
        .or_else(|| parsed.get("quote"))
        .unwrap_or(&parsed);
    let id = item
        .as_object()
        .map(|o| str_field(o, &["id"]))
        .unwrap_or_default();
    let status = item
        .as_object()
        .map(|o| str_field(o, &["status"]))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            parsed
                .as_object()
                .map(|o| str_field(o, &["status"]))
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| {
            if requested_publish {
                "PUBLISHED".into()
            } else {
                "PENDING".into()
            }
        });
    let published = status.eq_ignore_ascii_case("PUBLISHED")
        || status.eq_ignore_ascii_case("APPROVED")
        || parsed
            .get("published")
            .and_then(Value::as_bool)
            .unwrap_or(requested_publish);
    let message = parsed
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if published {
                "已直接发布到 MCUG 社区。".into()
            } else {
                "投稿已提交，等待管理员审核通过后展示。".into()
            }
        });
    McugSubmissionResult {
        id,
        status,
        published,
        message,
    }
}

async fn post_submission(
    config_dir: &Path,
    url: &str,
    payload: Map<String, Value>,
    requested_publish: bool,
) -> Result<McugSubmissionResult, AuthError> {
    let token = require_token()?;
    let client = http_client(15)?;
    let response = client
        .post(url)
        .bearer_auth(&token)
        .json(&Value::Object(payload))
        .send()
        .await
        .map_err(|e| AuthError::Network(format!("提交投稿失败：{e}")))?;

    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| AuthError::Network(format!("读取投稿响应失败：{e}")))?;

    if status == reqwest::StatusCode::UNAUTHORIZED {
        clear_local(config_dir);
        return Err(AuthError::Unauthorized(
            "登录状态已过期，请重新登录。".into(),
        ));
    }
    if !status.is_success() {
        let detail = extract_api_error(&body, format!("投稿失败（HTTP {}）", status.as_u16()));
        return Err(AuthError::Validation(detail));
    }

    Ok(parse_submission_result(&body, requested_publish))
}

/// 投稿社区公告：`POST /v1/announcements`。
pub(crate) async fn submit_announcement(
    config_dir: &Path,
    request: SubmitMcugAnnouncementRequest,
) -> Result<McugSubmissionResult, AuthError> {
    let title = request.title.trim();
    let content = request.content.trim();
    if title.is_empty() {
        return Err(AuthError::Validation("请输入公告标题。".into()));
    }
    if content.is_empty() {
        return Err(AuthError::Validation("请输入公告正文内容。".into()));
    }
    let mut payload = Map::new();
    payload.insert("title".into(), Value::String(title.to_owned()));
    payload.insert("content".into(), Value::String(content.to_owned()));
    if let Some(summary) = request
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("summary".into(), Value::String(summary.to_owned()));
    }
    if let Some(tag) = request
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("tag".into(), Value::String(tag.to_owned()));
    }
    if let Some(variant) = request
        .tag_variant
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("tagVariant".into(), Value::String(variant.to_owned()));
    }
    if let Some(servers) = request.servers {
        let cleaned: Vec<Value> = servers
            .into_iter()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(Value::String)
            .collect();
        if !cleaned.is_empty() {
            payload.insert("servers".into(), Value::Array(cleaned));
        }
    }
    if let Some(img) = request
        .image_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("imageUrl".into(), Value::String(img.to_owned()));
    }
    if let Some(expires) = request
        .expires_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("expiresAt".into(), Value::String(expires.to_owned()));
    }
    let publish_now = request.publish_now.unwrap_or(false);
    if publish_now {
        payload.insert("publishNow".into(), Value::Bool(true));
        if request.featured.unwrap_or(false) {
            payload.insert("featured".into(), Value::Bool(true));
        }
    }
    post_submission(config_dir, API_ANNOUNCEMENTS_URL, payload, publish_now).await
}

/// 投稿社团服务器：`POST /v1/servers`。
pub(crate) async fn submit_server(
    config_dir: &Path,
    request: SubmitMcugServerRequest,
) -> Result<McugSubmissionResult, AuthError> {
    let name = request.name.trim();
    if name.chars().count() < 2 {
        return Err(AuthError::Validation(
            "请填写至少 2 个字的服务器名称。".into(),
        ));
    }
    let version = request.version.trim();
    if version.is_empty() {
        return Err(AuthError::Validation("请填写游戏版本。".into()));
    }
    let summary = request.summary.trim();
    if summary.chars().count() < 4 {
        return Err(AuthError::Validation(
            "请填写至少 4 个字的玩法简介。".into(),
        ));
    }
    let mut payload = Map::new();
    payload.insert("name".into(), Value::String(name.to_owned()));
    payload.insert("version".into(), Value::String(version.to_owned()));
    payload.insert("summary".into(), Value::String(summary.to_owned()));
    for (key, value) in [
        ("address", request.address.as_deref()),
        ("authentication", request.authentication.as_deref()),
        ("loader", request.loader.as_deref()),
        ("clientInfo", request.client_info.as_deref()),
        ("downloadUrl", request.download_url.as_deref()),
        ("audience", request.audience.as_deref()),
        ("note", request.note.as_deref()),
        ("wikiSlug", request.wiki_slug.as_deref()),
        ("runStatus", request.run_status.as_deref()),
    ] {
        if let Some(trimmed) = value.map(str::trim).filter(|s| !s.is_empty()) {
            payload.insert(key.into(), Value::String(trimmed.to_owned()));
        }
    }
    let publish_now = request.publish_now.unwrap_or(false);
    if publish_now {
        payload.insert("publishNow".into(), Value::Bool(true));
    }
    post_submission(config_dir, API_SERVERS_URL, payload, publish_now).await
}

/// 投稿群友推荐：`POST /v1/recommendations`。
pub(crate) async fn submit_recommendation(
    config_dir: &Path,
    request: SubmitMcugRecommendationRequest,
) -> Result<McugSubmissionResult, AuthError> {
    let raw_kind = request.kind.trim();
    let kind = match raw_kind.to_ascii_lowercase().as_str() {
        "server" => "服务器",
        "material" => "资源包",
        "shader" => "光影",
        _ => raw_kind,
    };
    if !matches!(
        kind,
        "整合包" | "模组" | "服务器" | "光影" | "资源包" | "地图" | "其他"
    ) {
        return Err(AuthError::Validation("请选择有效的推荐分类。".into()));
    }
    let name = request.name.trim();
    if name.is_empty() {
        return Err(AuthError::Validation("请输入推荐名称。".into()));
    }
    let mut payload = Map::new();
    payload.insert("type".into(), Value::String(kind.to_owned()));
    payload.insert("name".into(), Value::String(name.to_owned()));
    if let Some(author) = request
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("author".into(), Value::String(author.to_owned()));
    }
    if let Some(desc) = request
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("description".into(), Value::String(desc.to_owned()));
    }
    if let Some(tags) = request.tags {
        let cleaned: Vec<Value> = tags
            .into_iter()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(Value::String)
            .collect();
        if !cleaned.is_empty() {
            payload.insert("tags".into(), Value::Array(cleaned));
        }
    }
    if let Some(version) = request
        .version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("version".into(), Value::String(version.to_owned()));
    }
    if let Some(size) = request
        .size
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("size".into(), Value::String(size.to_owned()));
    }
    if let Some(url) = request
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("url".into(), Value::String(url.to_owned()));
    }
    let publish_now = request.publish_now.unwrap_or(false);
    if publish_now {
        payload.insert("publishNow".into(), Value::Bool(true));
    }
    post_submission(config_dir, API_RECOMMENDATIONS_URL, payload, publish_now).await
}

/// 投稿群友语录：`POST /v1/quotes`。
pub(crate) async fn submit_quote(
    config_dir: &Path,
    request: SubmitMcugQuoteRequest,
) -> Result<McugSubmissionResult, AuthError> {
    let raw_kind = request.kind.trim();
    let kind = match raw_kind.to_ascii_lowercase().as_str() {
        "text" | "image" => "语录",
        _ => raw_kind,
    };
    if !matches!(kind, "语录" | "名场面" | "开发手记" | "社团梗" | "其他") {
        return Err(AuthError::Validation("请选择有效的语录分类。".into()));
    }
    let text = request.text.trim();
    if text.is_empty() {
        return Err(AuthError::Validation("请输入语录内容。".into()));
    }
    let mut payload = Map::new();
    payload.insert("type".into(), Value::String(kind.to_owned()));
    payload.insert("text".into(), Value::String(text.to_owned()));
    if let Some(author) = request
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("author".into(), Value::String(author.to_owned()));
    }
    if let Some(source) = request
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("source".into(), Value::String(source.to_owned()));
    }
    if let Some(img) = request
        .image_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("imageUrl".into(), Value::String(img.to_owned()));
    }
    let publish_now = request.publish_now.unwrap_or(false);
    if publish_now {
        payload.insert("publishNow".into(), Value::Bool(true));
    }
    post_submission(config_dir, API_QUOTES_URL, payload, publish_now).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_query_parses_code_and_state() {
        let parsed =
            parse_callback_query("GET /callback?code=mcugc_abc123&state=deadbeef HTTP/1.1")
                .unwrap();
        assert_eq!(parsed.0, "mcugc_abc123");
        assert_eq!(parsed.1, "deadbeef");
        assert!(parse_callback_query("GET /favicon.ico HTTP/1.1").is_none());
        assert!(parse_callback_query("POST /callback?code=a&state=b HTTP/1.1").is_none());
    }

    #[test]
    fn avatar_url_normalizes_relative_data_and_https() {
        assert_eq!(
            normalize_avatar_url(Some("/logo.webp")),
            "https://www.mcug.cn/logo.webp"
        );
        assert_eq!(
            normalize_avatar_url(Some("data:image/webp;base64,AAA")),
            "data:image/webp;base64,AAA"
        );
        assert_eq!(
            normalize_avatar_url(Some("https://cdn.example.com/a.png")),
            "https://cdn.example.com/a.png"
        );
        assert_eq!(normalize_avatar_url(Some("javascript:alert(1)")), "");
    }

    #[test]
    fn parses_account_with_profile_and_presence() {
        let val = serde_json::json!({
            "id": "u_1",
            "email": "player@cug.edu.cn",
            "nickname": "地质锤",
            "avatarUrl": "/logo.webp",
            "mcUsername": "GeoHammer",
            "bio": "挖矿爱好者",
            "qqNumber": "123456",
            "role": "ADMIN",
            "presence": {
                "status": "PLAYING",
                "isOnline": true,
                "serverName": "Relief 服务器",
                "gameVersion": "1.21.1",
                "updatedAt": "2026-12-29T12:00:00Z"
            }
        });
        let info = parse_account_value(&val, Some("2027-03-29T00:00:00Z".into())).unwrap();
        assert_eq!(info.nickname, "地质锤");
        assert_eq!(info.bio, "挖矿爱好者");
        assert_eq!(info.qq_number, "123456");
        assert_eq!(info.avatar_url, "https://www.mcug.cn/logo.webp");
        let p = info.presence.unwrap();
        assert_eq!(p.status, "PLAYING");
        assert!(p.is_online);
        assert_eq!(p.server_name, "Relief 服务器");
    }

    #[test]
    fn parses_friends_snapshot_and_validates_path_segment() {
        let val = serde_json::json!({
            "friends": [{
                "friendshipId": "fs_1",
                "status": "ACCEPTED",
                "user": {
                    "id": "u_2",
                    "nickname": "小石子",
                    "avatarUrl": "/a.webp",
                    "mcUsername": "Pebble",
                    "presence": { "status": "ONLINE", "isOnline": true }
                }
            }],
            "incoming": [],
            "outgoing": [],
            "blocked": []
        });
        let snap = parse_friends_snapshot(&val);
        assert_eq!(snap.friends.len(), 1);
        assert_eq!(snap.friends[0].friendship_id, "fs_1");
        assert_eq!(
            snap.friends[0].user.avatar_url,
            "https://www.mcug.cn/a.webp"
        );
        assert!(snap.friends[0].user.presence.as_ref().unwrap().is_online);

        assert!(validate_path_segment("fs_123-abc", "ID").is_ok());
        assert!(validate_path_segment("../admin", "ID").is_err());
        assert!(validate_path_segment("a/b", "ID").is_err());
    }
}
