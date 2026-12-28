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

use crate::model::{CommunityData, DataSourceSet};
use cache::{Cache, digest};
use sources::{Resources, Source};

type Result<T> = std::result::Result<T, &'static str>;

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
        Self {
            remote_recommendations: cache.recommendations.is_some(),
            data: CommunityData {
                announcements: announcements::render(&cache.files),
                quotes: cache.quotes,
                recommendations: cache.recommendations.unwrap_or_default(),
            },
            warnings,
        }
    }
}

async fn list<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    direct: &str,
    indexed: Option<Source>,
    resolved: bool,
) -> Result<Option<Vec<T>>> {
    let source = if direct.is_empty() {
        indexed
    } else {
        Some(Source::direct(direct))
    };
    match source {
        Some(source) => {
            tokio::time::timeout(Duration::from_secs(10), sources::list(client, &source))
                .await
                .map_err(|_| "列表同步超时")?
                .map(Some)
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
) -> Result<announcements::Files> {
    let mut error = "公告索引不可用";
    for url in sources::indexes(address)? {
        let index = match sources::index(client, url).await {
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
            Ok(Ok(files)) => return Ok(files),
            Ok(Err(reason)) => error = reason,
            Err(_) => error = "公告同步超时",
        }
    }
    Err(error)
}

/// 设置页主动测试完整下载链路，既不读缓存也不改动当前社区状态。
pub(crate) async fn probe(address: &str) -> Result<usize> {
    let client = sources::client()?;
    let files = read_announcements(&client, address, &Default::default(), &mut None).await?;
    Ok(files.len())
}

async fn fetch(
    config: &Config,
    cache: &mut Cache,
    warnings: &mut Vec<&'static str>,
) -> Result<bool> {
    let client = sources::client()?;
    let mut index = None;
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
            Ok(files) => {
                changed = files != cache.files;
                cache.files = files;
            }
            Err(reason) => warnings.push(reason),
        }
    }
    let resolved = config.index.is_empty() || index.is_some();
    let resources = index.unwrap_or_default();

    // 独立地址优先。索引读取失败时不能把缺失字段解释为清空列表。
    let (recommendations, quotes) = tokio::join!(
        list(
            &client,
            &config.recommendations,
            resources.recommendations,
            resolved
        ),
        list(&client, &config.quotes, resources.quotes, resolved)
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
