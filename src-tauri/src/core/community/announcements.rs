//! 公告清单整批校验后替换，失败时不下架旧公告。
use std::collections::{BTreeMap, HashSet};

use reqwest::{Client, Url};
use serde::Deserialize;
use tokio::task::JoinSet;

use super::{
    Result,
    cache::digest,
    sources::{MIB, Source, download},
};
use crate::schema_dto::generated::content::AnnouncementInfo;

pub(super) type Files = BTreeMap<String, String>;

#[derive(Deserialize)]
#[serde(untagged)]
enum ApiPayload {
    Wrapped { items: Vec<ApiAnnouncement> },
    List(Vec<ApiAnnouncement>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiAnnouncement {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    markdown: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    author: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    image_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    schema_version: u32,
    files: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    size: usize,
    sha256: String,
}

impl Entry {
    fn matches(&self, content: &[u8]) -> bool {
        self.size == content.len() && digest(content).eq_ignore_ascii_case(&self.sha256)
    }
}

fn entries(bytes: &[u8]) -> Result<Vec<Entry>> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|_| "公告清单格式错误")?;
    if manifest.schema_version != 1 || manifest.files.len() > 64 {
        return Err("清单版本或公告数量不支持");
    }
    let mut seen = HashSet::new();
    let mut total = 0;
    for item in &manifest.files {
        if !(1..=MIB).contains(&item.size)
            || item.sha256.len() != 64
            || !item.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || !item.path.to_ascii_lowercase().ends_with(".md")
            || item.path.split('/').any(|s| {
                matches!(s, "" | "." | "..")
                    || s.trim() != s
                    || s.contains(['\\', ':', '%', '?', '#'])
                    || s.chars().any(char::is_control)
            })
            || !seen.insert(item.path.to_lowercase())
        {
            return Err("公告条目无效或重复");
        }
        total += item.size;
    }
    if total > 16 * MIB {
        return Err("公告总大小超限");
    }
    Ok(manifest.files)
}

async fn snapshot(client: &Client, mut base: Url, previous: &Files) -> Result<Files> {
    if !base.path().ends_with("/manifest.json") {
        base.path_segments_mut()
            .map_err(|_| "公告目录无效")?
            .pop_if_empty()
            .push("manifest.json");
    }
    let manifest = download(client, base.clone(), MIB).await?;
    let mut next = Files::new();
    let mut jobs = JoinSet::new();
    for item in entries(&manifest)? {
        if let Some(old) = previous.get(&item.path)
            && item.matches(old.as_bytes())
        {
            next.insert(item.path, old.clone());
            continue;
        }
        let url = base.join(&item.path).map_err(|_| "公告路径无效")?;
        let client = client.clone();
        jobs.spawn(async move {
            let bytes = download(&client, url, item.size).await?;
            if !item.matches(&bytes) {
                return Err("公告校验失败");
            }
            let text = String::from_utf8(bytes).map_err(|_| "公告编码错误")?;
            if text.trim_start_matches('\u{feff}').trim().is_empty() {
                return Err("公告内容为空");
            }
            Ok((item.path, text))
        });
        if jobs.len() == 4 {
            let (path, text) = jobs
                .join_next()
                .await
                .unwrap()
                .map_err(|_| "公告下载任务失败")??;
            next.insert(path, text);
        }
    }
    while let Some(job) = jobs.join_next().await {
        let (path, text) = job.map_err(|_| "公告下载任务失败")??;
        next.insert(path, text);
    }
    Ok(next)
}

pub(super) async fn sync(client: &Client, source: &Source, previous: &Files) -> Result<Files> {
    let mut error = "公告源地址无效";
    for url in source.urls() {
        match snapshot(client, url, previous).await {
            Ok(files) => return Ok(files),
            Err(reason) => error = reason,
        }
    }
    Err(error)
}

fn date(name: &str) -> Option<String> {
    let prefix = name.get(..10)?;
    let (year, rest) = prefix.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    if year.len() != 4
        || month.len() != 2
        || day.len() != 2
        || ![year, month, day]
            .iter()
            .all(|s| s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    time::Date::from_calendar_date(
        year.parse().ok()?,
        time::Month::try_from(month.parse::<u8>().ok()?).ok()?,
        day.parse().ok()?,
    )
    .ok()?;
    Some(prefix.to_owned())
}

/// 兼容旧发布器的一级标题预览字段，保留普通 Markdown 和代码块。
fn parse(path: &str, text: &str) -> AnnouncementInfo {
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut fields = BTreeMap::<&str, Vec<&str>>::new();
    let mut key = "";
    let mut fence = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let trimmed = line.trim_start();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
        } else if trimmed.starts_with("~~~") || trimmed.starts_with("```") {
            fence = Some(&trimmed[..3]);
        } else if let Some(heading) = line.strip_prefix("# ") {
            key = match heading.trim() {
                field @ ("preview_title" | "preview_body" | "preview_pic_url" | "tags"
                | "author") => field,
                _ => "",
            };
            if !key.is_empty() {
                continue;
            }
        }
        fields.entry(key).or_default().push(line);
    }
    let field = |k: &str| {
        fields
            .get(k)
            .map(|lines| lines.join("\n").trim().to_owned())
            .unwrap_or_default()
    };
    let markdown = field("");
    let mut title = field("preview_title");
    if title.is_empty() {
        title = markdown
            .lines()
            .find_map(|s| s.strip_prefix("# "))
            .unwrap_or(name)
            .to_owned();
    }
    let mut body = field("preview_body");
    if body.is_empty() {
        body = markdown
            .lines()
            .find(|s| !s.trim().is_empty() && !s.starts_with('#'))
            .unwrap_or_default()
            .chars()
            .take(160)
            .collect();
    }
    let image_url = field("preview_pic_url");
    AnnouncementInfo {
        id: path.to_owned(),
        title,
        body,
        markdown,
        published_at: date(name),
        author: field("author"),
        tag: field("tags")
            .split([',', '\n', '，'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        image_url: if super::sources::parse(&image_url).is_ok() {
            image_url
        } else {
            String::new()
        },
    }
}

pub(super) fn render(files: &Files) -> Vec<AnnouncementInfo> {
    let mut items: Vec<_> = files.iter().map(|(path, text)| parse(path, text)).collect();
    items.sort_by(|a, b| {
        b.published_at
            .cmp(&a.published_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    items
}

/// 解析 MCUG Open API（`{ items: [...] }` 或 `[...]`）返回的公告 JSON，
/// 自动剥离 Markdown 顶部 YAML Frontmatter 并将站内相对路径补全为完整 HTTPS 地址。
pub(super) fn parse_api(bytes: &[u8], source_url: &Url) -> Result<Vec<AnnouncementInfo>> {
    let payload: ApiPayload = serde_json::from_slice(bytes).map_err(|_| "公告 JSON 格式错误")?;
    let raw_items = match payload {
        ApiPayload::Wrapped { items } | ApiPayload::List(items) => items,
    };
    if raw_items.len() > 128 {
        return Err("公告数量超限");
    }

    let mut seen = HashSet::new();
    let mut items = Vec::with_capacity(raw_items.len());
    for raw in raw_items {
        let id = raw.id.trim().to_owned();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let site_origin = resolve_site_origin(&raw.image_url, source_url);
        let image_url = resolve_url(&raw.image_url, &site_origin);
        let cleaned_md =
            rewrite_relative_markdown_urls(strip_frontmatter(&raw.markdown), &site_origin);
        let mut title = raw.title.trim().to_owned();
        if title.is_empty() {
            title = cleaned_md
                .lines()
                .find_map(|s| s.strip_prefix("# "))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&id)
                .to_owned();
        }
        let mut body = raw.body.trim().to_owned();
        if body.is_empty() {
            body = cleaned_md
                .lines()
                .map(str::trim)
                .find(|s| !s.is_empty() && !s.starts_with('#') && !s.starts_with("!["))
                .unwrap_or_default()
                .chars()
                .take(160)
                .collect();
        }
        let published_at = raw
            .published_at
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());

        items.push(AnnouncementInfo {
            id,
            title,
            body,
            markdown: cleaned_md,
            published_at,
            author: raw.author.trim().to_owned(),
            tag: raw.tag.trim().to_owned(),
            image_url,
        });
    }

    // 使用稳定排序：日期降序，同日期保留接口原始顺序（如置顶顺序）。
    items.sort_by(|a, b| b.published_at.cmp(&a.published_at));
    Ok(items)
}

fn resolve_site_origin(image_url: &str, source_url: &Url) -> String {
    if let Ok(parsed) = super::sources::parse(image_url) {
        let origin = parsed.origin().ascii_serialization();
        if origin != "null" {
            return origin;
        }
    }
    if source_url.host_str() == Some("api.mcug.cn") {
        return "https://www.mcug.cn".into();
    }
    let origin = source_url.origin().ascii_serialization();
    if origin != "null" {
        origin
    } else {
        String::new()
    }
}

fn resolve_url(raw: &str, site_origin: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let candidate =
        if trimmed.starts_with('/') && !trimmed.starts_with("//") && !site_origin.is_empty() {
            format!("{site_origin}{trimmed}")
        } else {
            trimmed.to_owned()
        };
    if super::sources::parse(&candidate).is_ok() {
        candidate
    } else {
        String::new()
    }
}

fn strip_frontmatter(raw: &str) -> String {
    let normalized = raw.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return normalized.trim().to_owned();
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim();
        offset += line.len();
        if trimmed == "---" || trimmed == "..." {
            return rest[offset..].trim().to_owned();
        }
    }
    normalized.trim().to_owned()
}

/// 将 Markdown 中的站内根相对路径 `](/res/...)`、`](/wiki/...)` 补全为完整 URL。
fn rewrite_relative_markdown_urls(markdown: String, site_origin: &str) -> String {
    if site_origin.is_empty() || !markdown.contains("](/") {
        return markdown;
    }
    let mut out = String::with_capacity(markdown.len() + 64);
    let mut rest = markdown.as_str();
    while let Some(idx) = rest.find("](/") {
        let after = &rest[idx + 2..];
        if after.starts_with("//") {
            out.push_str(&rest[..idx + 3]);
            rest = &rest[idx + 3..];
        } else {
            out.push_str(&rest[..idx + 2]);
            out.push_str(site_origin);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_ambiguous_paths_duplicates_and_size_overflow() {
        let entry = |path: &str| json!({"path":path,"size":1,"sha256":"a".repeat(64)});
        let valid = |files| {
            entries(&serde_json::to_vec(&json!({"schemaVersion":1,"files":files})).unwrap()).is_ok()
        };
        for path in [
            "../x.md",
            "/x.md",
            "x//y.md",
            "x%2fy.md",
            "https://a/b.md",
            "x.md?x",
            "x.html",
        ] {
            assert!(!valid(vec![entry(path)]));
        }
        assert!(!valid(vec![entry("a.md"), entry("A.md")]));
        assert!(valid(vec![entry("活动/群公告.md")]));
        let mut large = entry("big.md");
        large["size"] = json!(MIB + 1);
        assert!(!valid(vec![large]));
        assert!(!valid((0..65).map(|i| entry(&format!("{i}.md"))).collect()));
    }
}
