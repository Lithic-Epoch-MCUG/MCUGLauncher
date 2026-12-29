//! 只读取下载地址。发布接口不参与客户端同步。
use reqwest::{Client, Url};
use serde::Deserialize;
use std::time::Duration;

use super::Result;

pub(super) const MIB: usize = 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    schema_version: u32,
    resources: Resources,
}

#[derive(Default, Deserialize)]
pub(super) struct Resources {
    pub announcements: Option<Source>,
    #[serde(default, deserialize_with = "optional_source")]
    pub recommendations: Option<Source>,
    #[serde(default, deserialize_with = "optional_source")]
    pub quotes: Option<Source>,
}

// 单个列表配置损坏只让该列表回退缓存，不能导致同一索引中的公告不可用。
fn optional_source<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Source>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(Some(
        serde_json::from_value(value).unwrap_or_else(|_| Source::direct("")),
    ))
}

#[derive(Deserialize)]
pub(super) struct Source {
    primary: String,
    #[serde(default)]
    mirrors: Vec<String>,
}

impl Source {
    pub fn direct(url: &str) -> Self {
        Self {
            primary: url.to_owned(),
            mirrors: Vec::new(),
        }
    }

    pub fn urls(&self) -> impl Iterator<Item = Url> + '_ {
        std::iter::once(&self.primary)
            .chain(&self.mirrors)
            .take(5)
            .filter_map(|address| parse(address).ok())
    }
}

pub(super) fn parse(address: &str) -> Result<Url> {
    let url = Url::parse(address.trim()).map_err(|_| "地址无效")?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (cfg!(test) && local && url.scheme() == "http"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("请使用无凭据的 HTTPS 地址");
    }
    Ok(url)
}

// 仅兼容旧发布器已知的双源组合，不能假定其他同名 Gitee 仓库属于同一个人。
pub(super) fn indexes(address: &str) -> Result<Vec<Url>> {
    let url = parse(address)?;
    let mut urls = vec![url.clone()];
    if url.as_str() == "https://raw.githubusercontent.com/Sconance/MCUGL-Config/main/sources.json" {
        urls.push(parse(
            "https://gitee.com/Sconance/MCUGL-Config/raw/main/sources.json",
        )?);
    }
    Ok(urls)
}

pub(super) fn client() -> Result<Client> {
    let builder = Client::builder();
    #[cfg(test)]
    let builder = builder.no_proxy();
    builder
        .user_agent("MCUGLauncher/Community")
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| "无法初始化网络客户端")
}

pub(super) async fn download(client: &Client, url: Url, limit: usize) -> Result<Vec<u8>> {
    let mut response = client.get(url).send().await.map_err(|_| "请求失败")?;
    if response.status() != reqwest::StatusCode::OK {
        return Err("服务器未返回有效文件");
    }
    if response
        .content_length()
        .is_some_and(|len| len > limit as u64)
    {
        return Err("文件过大");
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "读取失败")? {
        if bytes.len() + chunk.len() > limit {
            return Err("文件过大");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub(super) fn parse_index(bytes: &[u8]) -> Result<Resources> {
    let index: Index = serde_json::from_slice(bytes).map_err(|_| "索引格式错误")?;
    if index.schema_version != 1 || index.resources.announcements.is_none() {
        return Err("索引缺少公告源或版本不支持");
    }
    Ok(index.resources)
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ListPayload<T> {
    Wrapped { items: Vec<T> },
    List(Vec<T>),
}

/// 兼容裸数组 `[...]` 与 MCUG Open API 的 `{ items: [...] }` 列表响应。
pub(super) async fn list_with_url<T: serde::de::DeserializeOwned>(
    client: &Client,
    source: &Source,
) -> Result<(Vec<T>, Url)> {
    for url in source.urls() {
        if let Ok(bytes) = download(client, url.clone(), MIB).await
            && let Ok(payload) = serde_json::from_slice::<ListPayload<T>>(&bytes)
        {
            let items = match payload {
                ListPayload::Wrapped { items } | ListPayload::List(items) => items,
            };
            return Ok((items, url));
        }
    }
    Err("列表下载或解析失败")
}
