//! 社区同步只产出完整快照，命令层负责校验当前源和提交 revision。
mod announcements;
mod cache;
mod sources;
#[cfg(test)]
mod tests;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{
    model::{CommunityData, DataSourceSet},
    schema_dto::generated::content::{AnnouncementInfo, QuoteInfo, RecommendationInfo},
};
use cache::{Cache, digest};
use serde::Deserialize;
use sources::{MIB, Resources, Source};

pub(crate) const DEFAULT_ANNOUNCEMENTS_URL: &str = "https://api.mcug.cn/v1/announcements";
pub(crate) const DEFAULT_RECOMMENDATIONS_URL: &str = "https://api.mcug.cn/v1/recommendations";
pub(crate) const DEFAULT_QUOTES_URL: &str = "https://api.mcug.cn/v1/quotes";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiRecommendation {
    id: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    size: String,
    #[serde(default)]
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiQuote {
    id: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    image_url: String,
}

fn normalize_recommendation(raw: ApiRecommendation) -> RecommendationInfo {
    RecommendationInfo {
        id: raw.id.trim().to_owned(),
        type_: if raw.kind.trim().is_empty() {
            "mod".into()
        } else {
            raw.kind.trim().to_owned()
        },
        name: raw.name.trim().to_owned(),
        author: raw.author.trim().to_owned(),
        description: raw.description.trim().to_owned(),
        tags: raw
            .tags
            .into_iter()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect(),
        version: raw.version.trim().to_owned(),
        size: raw.size.trim().to_owned(),
        url: raw.url.trim().to_owned(),
    }
}

fn normalize_quote(raw: ApiQuote, source_url: &reqwest::Url) -> QuoteInfo {
    let origin = if source_url.host_str() == Some("api.mcug.cn") {
        "https://www.mcug.cn".to_owned()
    } else {
        let o = source_url.origin().ascii_serialization();
        if o == "null" { String::new() } else { o }
    };
    let trimmed_img = raw.image_url.trim();
    let image_url = if trimmed_img.is_empty() {
        String::new()
    } else {
        let candidate =
            if trimmed_img.starts_with('/') && !trimmed_img.starts_with("//") && !origin.is_empty()
            {
                format!("{origin}{trimmed_img}")
            } else {
                trimmed_img.to_owned()
            };
        if sources::parse(&candidate).is_ok() {
            candidate
        } else {
            String::new()
        }
    };
    QuoteInfo {
        id: raw.id.trim().to_owned(),
        type_: if raw.kind.trim().is_empty() {
            "quote".into()
        } else {
            raw.kind.trim().to_owned()
        },
        text: raw.text.trim().to_owned(),
        author: raw.author.trim().to_owned(),
        source: raw.source.trim().to_owned(),
        image_url,
    }
}

type Result<T> = std::result::Result<T, &'static str>;

enum AnnouncementSync {
    Api(Vec<AnnouncementInfo>),
    Legacy(announcements::Files),
}

impl AnnouncementSync {
    fn count(&self) -> usize {
        match self {
            Self::Api(items) => items.len(),
            Self::Legacy(files) => files.len(),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Default)]
pub(crate) struct Config {
    index: String,
    recommendations: String,
    quotes: String,
}

impl From<&DataSourceSet> for Config {
    fn from(set: &DataSourceSet) -> Self {
        Self {
            index: set.announcements.trim().into(),
            recommendations: set.recommendations.trim().into(),
            quotes: set.quotes.trim().into(),
        }
    }
}

impl Config {
    pub(crate) fn validate(&self) -> Result<()> {
        for address in [&self.index, &self.recommendations, &self.quotes] {
            if !address.is_empty() {
                sources::parse(address)?;
            }
        }
        Ok(())
    }

    fn path(&self, dir: &Path) -> PathBuf {
        let key =
            digest(format!("{}\n{}\n{}", self.index, self.recommendations, self.quotes).as_bytes());
        crate::portable::area(dir, "cache")
            .join("community")
            .join(format!("{key}.cache"))
    }
}

pub(crate) struct Update {
    pub data: CommunityData,
    pub warnings: Vec<&'static str>,
    pub remote_recommendations: bool,
}

impl Update {
    fn new(cache: Cache, warnings: Vec<&'static str>) -> Self {
        let announcements = match cache.items {
            Some(items) => items,
            None => announcements::render(&cache.files),
        };
        Self {
            remote_recommendations: cache.recommendations.is_some(),
            data: CommunityData {
                announcements,
                quotes: cache.quotes,
                recommendations: cache.recommendations.unwrap_or_default(),
            },
            warnings,
        }
    }
}

async fn list<T: serde::de::DeserializeOwned, U>(
    client: &reqwest::Client,
    direct: &str,
    indexed: Option<Source>,
    resolved: bool,
    map: impl Fn(T, &reqwest::Url) -> U,
) -> Result<Option<Vec<U>>> {
    let source = if direct.is_empty() {
        indexed
    } else {
        Some(Source::direct(direct))
    };
    match source {
        Some(source) => {
            let (items, url) = tokio::time::timeout(
                Duration::from_secs(10),
                sources::list_with_url(client, &source),
            )
            .await
            .map_err(|_| "列表同步超时")??;
            Ok(Some(
                items.into_iter().map(|item| map(item, &url)).collect(),
            ))
        }
        None if resolved => Ok(None),
        None => Err("未能获取索引"),
    }
}

async fn read_announcements(
    client: &reqwest::Client,
    address: &str,
    previous: &announcements::Files,
    resources: &mut Option<Resources>,
) -> Result<AnnouncementSync> {
    let mut error = "公告源不可用";
    for url in sources::indexes(address)? {
        let bytes = match sources::download(client, url.clone(), MIB).await {
            Ok(value) => value,
            Err(reason) => {
                error = reason;
                continue;
            }
        };
        let doc = match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Ok(value) => value,
            Err(_) => {
                error = "公告数据格式错误";
                continue;
            }
        };

        // 1) 兼容旧版 `sources.json` 清单索引（schemaVersion + resources）
        if doc.get("schemaVersion").is_some() || doc.get("resources").is_some() {
            let index = match sources::parse_index(&bytes) {
                Ok(value) => value,
                Err(reason) => {
                    error = reason;
                    continue;
                }
            };
            let Some(source) = resources.insert(index).announcements.as_ref() else {
                continue;
            };
            let result = tokio::time::timeout(
                Duration::from_secs(12),
                announcements::sync(client, source, previous),
            )
            .await;
            match result {
                Ok(Ok(files)) => return Ok(AnnouncementSync::Legacy(files)),
                Ok(Err(reason)) => error = reason,
                Err(_) => error = "公告同步超时",
            }
            continue;
        }

        // 2) 支持 MCUG Open API 索引页（例如 `https://api.mcug.cn/v1` 返回 `{ endpoints: { announcements, recommendations, quotes } }`）
        if let Some(endpoints) = doc.get("endpoints").and_then(serde_json::Value::as_object)
            && let Some(endpoint) = endpoints
                .get("announcements")
                .and_then(serde_json::Value::as_str)
        {
            let resolve_ep = |key: &str| {
                endpoints
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .and_then(|path| url.join(path).ok())
                    .and_then(|u| sources::parse(u.as_str()).ok())
                    .map(|u| Source::direct(u.as_str()))
            };
            let Ok(target) = url.join(endpoint) else {
                error = "公告接口地址无效";
                continue;
            };
            let Ok(target) = sources::parse(target.as_str()) else {
                error = "公告接口地址无效";
                continue;
            };
            match sources::download(client, target.clone(), MIB).await {
                Ok(ep_bytes) => match announcements::parse_api(&ep_bytes, &target) {
                    Ok(items) => {
                        *resources = Some(Resources {
                            announcements: Some(Source::direct(target.as_str())),
                            recommendations: resolve_ep("recommendations"),
                            quotes: resolve_ep("quotes"),
                        });
                        return Ok(AnnouncementSync::Api(items));
                    }
                    Err(reason) => error = reason,
                },
                Err(reason) => error = reason,
            }
            continue;
        }

        // 3) 直接解析 MCUG Open API 公告列表（`{ items: [...] }` 或 `[...]`）
        match announcements::parse_api(&bytes, &url) {
            Ok(items) => return Ok(AnnouncementSync::Api(items)),
            Err(reason) => error = reason,
        }
    }
    Err(error)
}

/// 设置页主动测试完整下载链路，既不读缓存也不改动当前社区状态。
pub(crate) async fn probe(address: &str) -> Result<usize> {
    let client = sources::client()?;
    let synced = read_announcements(&client, address, &Default::default(), &mut None).await?;
    Ok(synced.count())
}

async fn fetch(
    config: &Config,
    cache: &mut Cache,
    warnings: &mut Vec<&'static str>,
) -> Result<bool> {
    let client = sources::client()?;
    let mut index = None;
    let mut announcements_ok = false;
    let mut changed = false;
    if !config.index.is_empty() {
        // 启动和手动刷新使用同一入口，限制主源与备用源的总等待时间。
        let response = tokio::time::timeout(
            Duration::from_secs(20),
            read_announcements(&client, &config.index, &cache.files, &mut index),
        )
        .await
        .unwrap_or(Err("公告同步超时"));
        match response {
            Ok(AnnouncementSync::Api(items)) => {
                let same = cache.files.is_empty()
                    && cache.items.as_ref().is_some_and(|old| {
                        serde_json::to_vec(old).ok() == serde_json::to_vec(&items).ok()
                    });
                changed |= !same;
                cache.items = Some(items);
                cache.files.clear();
                announcements_ok = true;
            }
            Ok(AnnouncementSync::Legacy(files)) => {
                changed |= cache.items.is_some() || files != cache.files;
                cache.items = None;
                cache.files = files;
                announcements_ok = true;
            }
            Err(reason) => warnings.push(reason),
        }
    }
    let resolved = config.index.is_empty() || index.is_some() || announcements_ok;
    let resources = index.unwrap_or_default();

    // 独立地址优先。索引读取失败时不能把缺失字段解释为清空列表。
    let (recommendations, quotes) = tokio::join!(
        list::<ApiRecommendation, _>(
            &client,
            &config.recommendations,
            resources.recommendations,
            resolved,
            |item, _| normalize_recommendation(item),
        ),
        list::<ApiQuote, _>(
            &client,
            &config.quotes,
            resources.quotes,
            resolved,
            normalize_quote,
        )
    );
    match recommendations {
        Ok(items) => {
            changed |= items.is_some() || cache.recommendations.is_some();
            cache.recommendations = items;
        }
        Err(_) => warnings.push("推荐同步失败，保留缓存"),
    }
    match quotes {
        Ok(items) => {
            changed |= items.is_some() || !cache.quotes.is_empty();
            cache.quotes = items.unwrap_or_default();
        }
        Err(_) => warnings.push("语录同步失败，保留缓存"),
    }
    Ok(changed)
}

pub(crate) async fn sync(config: Config, dir: PathBuf) -> Result<Update> {
    if config == Config::default() {
        return Ok(Update::new(Cache::default(), Vec::new()));
    }
    let path = config.path(&dir);
    let reader = path.clone();
    let mut warnings = Vec::new();
    let mut cache = match tokio::task::spawn_blocking(move || Cache::read(&reader)).await {
        Ok(Ok(cache)) => cache,
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Cache::default(),
        _ => {
            warnings.push("社区缓存损坏或无法读取");
            Cache::default()
        }
    };
    let changed = match fetch(&config, &mut cache, &mut warnings).await {
        Ok(value) => value,
        Err(reason) => {
            warnings.push(reason);
            false
        }
    };
    tokio::task::spawn_blocking(move || {
        if changed && cache.write(&path).is_err() {
            warnings.push("社区缓存保存失败，本次使用在线数据");
        }
        Update::new(cache, warnings)
    })
    .await
    .map_err(|_| "社区缓存任务意外终止")
}
