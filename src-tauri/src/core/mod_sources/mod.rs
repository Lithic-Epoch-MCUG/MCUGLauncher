//! 模组来源的查询接口。

pub(crate) mod archive;
pub mod curseforge;
pub(crate) mod dependencies;
pub(crate) mod identify;
pub mod mcmod;
pub mod modrinth;
pub(crate) mod modrinth_search;
pub(crate) mod records;
pub(crate) mod updates;

use std::{io, time::Duration};

use reqwest::{Client, Url, blocking::Client as BlockingClient};

use crate::core::file_download::DownloadClient;
const USER_AGENT: &str = concat!(
    "Sconance/MCUGLauncher/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/Sconance/MCUGLauncher)"
);

pub(crate) fn client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

pub(crate) fn download_client() -> Result<DownloadClient, reqwest::Error> {
    let blocking = BlockingClient::builder()
        .timeout(Duration::from_secs(90))
        .user_agent(USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let asynchronous = DownloadClient::builder()
        .timeout(Duration::from_secs(90))
        .user_agent(USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    Ok(DownloadClient::new(blocking, asynchronous))
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct ModFile {
    pub filename: String,
    #[serde(with = "public_url")]
    pub url: Url,
    pub size: u64,
    pub sha1: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct ModVersion {
    pub kind: ContentKind,
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required: Vec<dependencies::Required>,
    pub id: String,
    pub name: String,
    pub file: ModFile,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub version_type: String,
    /// 更新时只比较同一来源返回的发布时间，不从文件名猜版本。
    #[serde(skip)]
    pub published: Option<time::OffsetDateTime>,
}

fn published(value: &str) -> Option<time::OffsetDateTime> {
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339).ok()
}

fn curseforge_key() -> Option<reqwest::header::HeaderValue> {
    let mut key = std::env::var("MCUG_CURSEFORGE_API_KEY")
        .ok()
        .and_then(|key| reqwest::header::HeaderValue::from_str(&key).ok())
        .filter(|key| !key.is_empty())?;
    key.set_sensitive(true);
    Some(key)
}

/// 优先查询 Modrinth，百科提供 CurseForge 且已配置密钥时可回退。
pub(crate) async fn versions(
    client: &Client,
    sources: mcmod::Sources,
    game: &str,
    loader: &str,
) -> io::Result<Vec<ModVersion>> {
    let modrinth_error = if let Some(slug) = sources.modrinth.as_deref() {
        match modrinth::versions(client, slug, game, loader, ContentKind::Mod).await {
            Ok(versions) if !versions.is_empty() => return Ok(versions),
            Ok(_) => None,
            Err(error) => Some(error.without_url()),
        }
    } else {
        None
    };
    if let Some(slug) = sources.curseforge.as_deref() {
        if let Some(key) = curseforge_key() {
            return curseforge::versions(client, key, slug, game, loader)
                .await
                .map_err(|error| io::Error::other(error.without_url()));
        }
        if sources.modrinth.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "该模组使用 CurseForge，请配置 MCUG_CURSEFORGE_API_KEY。",
            ));
        }
    }
    modrinth_error.map_or_else(|| Ok(Vec::new()), |error| Err(io::Error::other(error)))
}

fn valid_file(filename: &str, sha1: &str) -> bool {
    ContentKind::Mod.valid_file(filename, sha1)
}

/// 分类随版本令牌保存。下载时不接受前端传入的扩展名和实例子目录。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum ContentKind {
    #[default]
    Mod,
    Modpack,
    Resourcepack,
    Shader,
    Datapack,
}

impl ModVersion {
    /// 以服务端声明的支持范围复核筛选条件；无筛选时仍可下载到本地。
    pub(crate) fn compatible(&self, game: &str, loader: &str) -> bool {
        let game_ok = game.is_empty() || self.game_versions.iter().any(|v| v == game);
        let loader_ok =
            loader.is_empty() || self.loaders.iter().any(|l| l.eq_ignore_ascii_case(loader));
        game_ok && loader_ok
    }
}

impl ContentKind {
    pub(crate) fn task(self) -> (&'static str, &'static str) {
        match self {
            Self::Mod => ("downloadMod", "模组"),
            Self::Modpack => ("downloadModpack", "整合包"),
            Self::Resourcepack => ("downloadResourcePack", "资源包"),
            Self::Shader => ("downloadShader", "光影包"),
            Self::Datapack => ("downloadDataPack", "数据包"),
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "mod" => Some(Self::Mod),
            "modpack" => Some(Self::Modpack),
            "resourcepack" => Some(Self::Resourcepack),
            "shader" => Some(Self::Shader),
            "datapack" => Some(Self::Datapack),
            _ => None,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::Modpack => "modpack",
            Self::Resourcepack => "resourcepack",
            Self::Shader => "shader",
            Self::Datapack => "datapack",
        }
    }

    pub(crate) fn folder(self) -> Option<&'static str> {
        match self {
            Self::Mod => Some("mods"),
            Self::Resourcepack => Some("resourcepacks"),
            Self::Shader => Some("shaderpacks"),
            Self::Datapack | Self::Modpack => None,
        }
    }

    pub(crate) fn valid_file(self, filename: &str, sha1: &str) -> bool {
        let suffix = match self {
            Self::Mod => ".jar",
            Self::Modpack => ".mrpack",
            _ => ".zip",
        };
        super::vanilla_download::safe_component(filename)
            && super::paths::validate_filename(std::ffi::OsStr::new(filename)).is_ok()
            && filename.to_ascii_lowercase().ends_with(suffix)
            && sha1.len() == 40
            && sha1.bytes().all(|byte| byte.is_ascii_hexdigit())
    }
}

// 恢复记录只接受公开 CDN，不保存临时签名、用户信息或自定义地址。
mod public_url {
    use reqwest::Url;
    use serde::{Deserialize, Deserializer, Serializer};

    fn valid(url: &Url) -> bool {
        url.scheme() == "https"
            && matches!(
                url.host_str(),
                Some("cdn.modrinth.com" | "edge.forgecdn.net" | "mediafilez.forgecdn.net")
            )
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    }
    pub(super) fn serialize<S: Serializer>(url: &Url, out: S) -> Result<S::Ok, S::Error> {
        if !valid(url) {
            return Err(serde::ser::Error::custom("下载地址不支持持久化"));
        }
        out.serialize_str(url.as_str())
    }
    pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Url, D::Error> {
        let url = Url::parse(&String::deserialize(input)?).map_err(serde::de::Error::custom)?;
        if !valid(&url) {
            return Err(serde::de::Error::custom("恢复地址无效"));
        }
        Ok(url)
    }
}
