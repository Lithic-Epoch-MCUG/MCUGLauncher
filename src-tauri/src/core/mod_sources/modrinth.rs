//! 根据 Modrinth 项目 ID 或 slug 查询版本和下载文件。

use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};

use super::{ContentKind, ModFile, ModVersion};

pub(crate) fn project_key(kind: ContentKind, id: &str) -> String {
    if kind == ContentKind::Mod {
        format!("{PROJECT_PREFIX}{id}")
    } else {
        format!("{PROJECT_PREFIX}{}:{id}", kind.key())
    }
}

pub(crate) fn project_parts(key: &str) -> Option<(ContentKind, &str)> {
    let raw = key.strip_prefix(PROJECT_PREFIX)?;
    match raw.split_once(':') {
        Some((kind, id)) => Some((ContentKind::parse(kind)?, id)),
        None => Some((ContentKind::Mod, raw)),
    }
}

pub(crate) const PROJECT_PREFIX: &str = "modrinth:";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDonationLink {
    pub id: String,
    pub platform: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectLicense {
    pub id: String,
    pub name: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectGalleryItem {
    pub url: String,
    pub raw_url: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub featured: bool,
    pub created: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDetail {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub body: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub followers: u64,
    pub categories: Vec<String>,
    pub additional_categories: Vec<String>,
    pub loaders: Vec<String>,
    pub game_versions: Vec<String>,
    pub client_side: String,
    pub server_side: String,
    pub project_type: String,
    pub published: String,
    pub updated: String,
    pub issues_url: Option<String>,
    pub source_url: Option<String>,
    pub wiki_url: Option<String>,
    pub discord_url: Option<String>,
    pub donation_urls: Vec<ProjectDonationLink>,
    pub license: Option<ProjectLicense>,
    pub gallery: Vec<ProjectGalleryItem>,
    pub project_url: String,
}

#[derive(Deserialize)]
struct RawDonationUrl {
    #[serde(default)]
    id: String,
    #[serde(default)]
    platform: String,
    #[serde(default)]
    url: String,
}

#[derive(Deserialize)]
struct RawLicense {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
struct RawGalleryItem {
    #[serde(default)]
    url: String,
    #[serde(default)]
    raw_url: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    featured: bool,
    #[serde(default)]
    created: String,
    #[serde(default)]
    ordering: i64,
}

#[derive(Deserialize)]
struct RawProject {
    id: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    followers: u64,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    additional_categories: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    client_side: String,
    #[serde(default)]
    server_side: String,
    #[serde(default)]
    project_type: String,
    #[serde(default)]
    published: String,
    #[serde(default)]
    updated: String,
    #[serde(default)]
    issues_url: Option<String>,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    wiki_url: Option<String>,
    #[serde(default)]
    discord_url: Option<String>,
    #[serde(default)]
    donation_urls: Vec<RawDonationUrl>,
    #[serde(default)]
    license: Option<RawLicense>,
    #[serde(default)]
    gallery: Vec<RawGalleryItem>,
}

fn sanitize_http_url(raw: Option<String>) -> Option<String> {
    let trimmed = raw?.trim().to_owned();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = Url::parse(&trimmed).ok()?;
    matches!(parsed.scheme(), "https" | "http").then_some(trimmed)
}

pub(crate) async fn project_detail(
    client: &Client,
    slug: &str,
) -> Result<ProjectDetail, reqwest::Error> {
    let mut url = Url::parse("https://api.modrinth.com/v2/project/").expect("fixed Modrinth URL");
    url.path_segments_mut()
        .expect("hierarchical URL")
        .pop_if_empty()
        .push(slug);
    let mut raw = client
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json::<RawProject>()
        .await?;

    raw.gallery.sort_by_key(|item| item.ordering);
    let gallery = raw
        .gallery
        .into_iter()
        .filter_map(|item| {
            let url = sanitize_http_url(Some(item.url))?;
            Some(ProjectGalleryItem {
                url,
                raw_url: sanitize_http_url(item.raw_url),
                title: item.title.filter(|v| !v.trim().is_empty()),
                description: item.description.filter(|v| !v.trim().is_empty()),
                featured: item.featured,
                created: item.created,
            })
        })
        .collect();

    let donation_urls = raw
        .donation_urls
        .into_iter()
        .filter_map(|item| {
            let url = sanitize_http_url(Some(item.url))?;
            let platform = if item.platform.trim().is_empty() {
                item.id.clone()
            } else {
                item.platform
            };
            Some(ProjectDonationLink {
                id: item.id,
                platform,
                url,
            })
        })
        .collect();

    let license = raw.license.and_then(|lic| {
        if lic.id.trim().is_empty() && lic.name.trim().is_empty() {
            None
        } else {
            Some(ProjectLicense {
                id: lic.id,
                name: lic.name,
                url: sanitize_http_url(lic.url),
            })
        }
    });

    let route_kind = match raw.project_type.as_str() {
        "modpack" => "modpack",
        "resourcepack" => "resourcepack",
        "shader" => "shader",
        "datapack" => "datapack",
        "plugin" => "plugin",
        _ => "mod",
    };
    let page_slug = if raw.slug.trim().is_empty() {
        raw.id.as_str()
    } else {
        raw.slug.as_str()
    };
    let project_url = format!("https://modrinth.com/{route_kind}/{page_slug}");

    Ok(ProjectDetail {
        id: format!("{PROJECT_PREFIX}{}", raw.id),
        slug: raw.slug,
        title: raw.title,
        description: raw.description,
        body: raw.body,
        icon_url: sanitize_http_url(raw.icon_url),
        downloads: raw.downloads,
        followers: raw.followers,
        categories: raw.categories,
        additional_categories: raw.additional_categories,
        loaders: raw.loaders,
        game_versions: raw.game_versions,
        client_side: raw.client_side,
        server_side: raw.server_side,
        project_type: raw.project_type,
        published: raw.published,
        updated: raw.updated,
        issues_url: sanitize_http_url(raw.issues_url),
        source_url: sanitize_http_url(raw.source_url),
        wiki_url: sanitize_http_url(raw.wiki_url),
        discord_url: sanitize_http_url(raw.discord_url),
        donation_urls,
        license,
        gallery,
        project_url,
    })
}

#[derive(Deserialize)]
struct Relation {
    dependency_type: String,
    project_id: Option<String>,
    version_id: Option<String>,
}

#[derive(Deserialize)]
struct Version {
    #[serde(default)]
    dependencies: Vec<Relation>,
    project_id: String,
    #[serde(default)]
    date_published: String,
    id: String,
    name: String,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    version_type: Option<String>,
    files: Vec<VersionFile>,
}

#[derive(Deserialize)]
struct VersionFile {
    filename: String,
    url: String,
    size: u64,
    hashes: Hashes,
    primary: bool,
}

#[derive(Deserialize)]
struct Hashes {
    sha1: String,
}

/// 只接受实际包含请求哈希的发布文件，不能按返回顺序或文件名猜测版本。
pub(super) async fn identify(
    client: &Client,
    url: &str,
    hashes: &[String],
) -> Result<std::collections::HashMap<String, super::identify::Identity>, reqwest::Error> {
    let versions = client
        .post(url)
        .json(&serde_json::json!({"algorithm":"sha1","hashes":hashes}))
        .send()
        .await?
        .error_for_status()?
        .json::<std::collections::HashMap<String, Version>>()
        .await?;
    Ok(versions
        .into_iter()
        .filter_map(|(hash, v)| {
            let file = v.files.iter().find(|f| {
                f.hashes.sha1.eq_ignore_ascii_case(&hash)
                    && f.size > 0
                    && ContentKind::Mod.valid_file(&f.filename, &hash)
            })?;
            Some((
                hash,
                super::identify::Identity {
                    project: project_key(ContentKind::Mod, &v.project_id),
                    version: format!("{PROJECT_PREFIX}{}", v.id),
                    name: v.name,
                    size: file.size,
                },
            ))
        })
        .collect())
}

pub(crate) async fn versions(
    client: &Client,
    slug: &str,
    game: &str,
    loader: &str,
    kind: ContentKind,
) -> Result<Vec<ModVersion>, reqwest::Error> {
    let mut url = Url::parse("https://api.modrinth.com/v2/project/").expect("fixed Modrinth URL");
    url.path_segments_mut()
        .expect("hierarchical URL")
        .pop_if_empty()
        .extend([slug, "version"]);
    if !game.is_empty() {
        url.query_pairs_mut()
            .append_pair("game_versions", &serde_json::json!([game]).to_string());
    }
    let loader = match kind {
        ContentKind::Datapack => "datapack",
        ContentKind::Resourcepack => "",
        _ if loader == "vanilla" => "",
        _ => loader,
    };
    if !loader.is_empty() {
        url.query_pairs_mut()
            .append_pair("loaders", &serde_json::json!([loader]).to_string());
    }
    let versions = client
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json::<Vec<Version>>()
        .await?;
    Ok(select_versions(versions, kind)
        .into_iter()
        .filter(|v| v.compatible(game, loader))
        .collect())
}

/// 安装和更新共享同一规则。更新时还须能核对原文件，不能只取新版本。
pub(super) async fn mod_versions(
    client: &Client,
    project: &str,
    game: &str,
    loader: &str,
    installed: Option<&str>,
) -> Result<Vec<ModVersion>, reqwest::Error> {
    let native = versions(client, project, game, loader, ContentKind::Mod).await?;
    if loader == "quilt"
        && (native.is_empty() || installed.is_some_and(|id| !native.iter().any(|v| v.id == id)))
    {
        return versions(client, project, game, "fabric", ContentKind::Mod).await;
    }
    Ok(native)
}

pub(super) fn compatible_mod(version: &ModVersion, game: &str, loader: &str) -> bool {
    version.compatible(game, loader)
        || (loader == "quilt"
            && version.kind == ContentKind::Mod
            && version.project_id.starts_with(PROJECT_PREFIX)
            && version.compatible(game, "fabric"))
}

pub(super) async fn pinned(client: &Client, id: &str) -> Result<Vec<ModVersion>, reqwest::Error> {
    let version = client
        .get(format!("https://api.modrinth.com/v2/version/{id}"))
        .send()
        .await?
        .error_for_status()?
        .json::<Version>()
        .await?;
    Ok(select_versions(vec![version], ContentKind::Mod))
}

fn select_versions(versions: Vec<Version>, kind: ContentKind) -> Vec<ModVersion> {
    versions
        .into_iter()
        .filter(|v| kind != ContentKind::Datapack || v.loaders.iter().any(|l| l == "datapack"))
        .filter_map(|version| {
            let file = version
                .files
                .into_iter()
                .filter_map(|file| {
                    let url = Url::parse(&file.url).ok()?;
                    if url.scheme() != "https"
                        || !matches!(url.host_str(), Some("cdn.modrinth.com"))
                        || file.size == 0
                        || !kind.valid_file(&file.filename, &file.hashes.sha1)
                        || (kind != ContentKind::Mod && !file.primary)
                    {
                        return None;
                    }
                    Some((
                        file.primary,
                        ModFile {
                            filename: file.filename,
                            url,
                            size: file.size,
                            sha1: file.hashes.sha1,
                        },
                    ))
                })
                .max_by_key(|(primary, _)| *primary)?
                .1;
            Some(ModVersion {
                kind,
                project_id: project_key(kind, &version.project_id),
                required: version
                    .dependencies
                    .into_iter()
                    .filter(|r| r.dependency_type == "required")
                    .map(|r| super::dependencies::Required::Modrinth {
                        project: r.project_id,
                        version: r.version_id,
                    })
                    .collect(),
                published: super::published(&version.date_published),
                id: format!("{PROJECT_PREFIX}{}", version.id),
                name: version.name,
                file,
                game_versions: version.game_versions,
                loaders: version.loaders,
                version_type: version
                    .version_type
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| "release".into()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn version(filename: &str, loader: &str) -> Version {
        serde_json::from_value(json!({
            "project_id":"demo","id":"abc", "name":"Example", "loaders":[loader],
            "dependencies":[{"project_id":"a","dependency_type":"required","version_id":"b"},{"project_id":"c","dependency_type":"optional"}],
            "files":[{"filename":filename,"size":3,"primary":true,
            "hashes":{"sha1":"a".repeat(40)},"url":"https://cdn.modrinth.com/example"}]
        }))
        .unwrap()
    }

    #[test]
    fn project_keys_distinguish_shared_projects_and_preserve_mod_bookmarks() {
        assert_eq!(project_key(ContentKind::Mod, "abc"), "modrinth:abc");
        for category in ["mod", "modpack", "shader", "resourcepack", "datapack"] {
            let kind = ContentKind::parse(category).unwrap();
            assert_eq!(
                project_parts(&project_key(kind, "abc")),
                Some((kind, "abc"))
            );
        }
        assert_eq!(project_parts("modrinth:unknown:abc"), None);
    }

    #[test]
    fn versions_only_include_files_for_the_requested_category() {
        for (kind, filename, loader) in [
            (ContentKind::Mod, "item.jar", "fabric"),
            (ContentKind::Modpack, "item.mrpack", "fabric"),
            (ContentKind::Resourcepack, "item.zip", "minecraft"),
            (ContentKind::Shader, "item.zip", "iris"),
            (ContentKind::Datapack, "item.zip", "datapack"),
        ] {
            let rows = select_versions(
                vec![version(filename, loader), version("bad.exe", loader)],
                kind,
            );
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].kind, kind);
            assert_eq!(rows[0].file.filename, filename);
            assert_eq!(rows[0].required.len(), 1);
        }
        assert!(
            select_versions(
                vec![
                    version("mod.jar", "neoforge"),
                    version("other.zip", "fabric")
                ],
                ContentKind::Datapack
            )
            .is_empty()
        );
    }

    #[test]
    fn rejects_unsafe_names_untrusted_downloads_and_secondary_archives() {
        let mut bad_host = version("a.zip", "iris");
        bad_host.files[0].url = "https://example.org/a.zip".into();
        let mut bad_hash = version("b.zip", "iris");
        bad_hash.files[0].hashes.sha1.clear();
        let mut secondary = version("cosign-bundle.zip", "iris");
        secondary.files[0].primary = false;
        assert!(
            select_versions(
                vec![
                    bad_host,
                    bad_hash,
                    secondary,
                    version("../escape.zip", "iris")
                ],
                ContentKind::Shader
            )
            .is_empty()
        );
    }
}
