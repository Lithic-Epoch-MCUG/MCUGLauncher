//! 从 Modrinth 的公开搜索索引读取资源列表摘要。

use reqwest::{Client, Url};
use serde::Deserialize;

use super::{ContentKind, modrinth};
use crate::model::ContentItem;

const MOD_LOADERS: &[&str] = &[
    "babric",
    "bta-babric",
    "cleanroom",
    "fabric",
    "forge",
    "java-agent",
    "legacy-fabric",
    "liteloader",
    "modloader",
    "neoforge",
    "nilloader",
    "ornithe",
    "quilt",
    "rift",
];

#[derive(Default)]
pub(crate) struct SearchFilters {
    pub(crate) kind: ContentKind,
    pub(crate) game_versions: Vec<String>,
    pub(crate) loaders: Vec<String>,
    pub(crate) excluded_loaders: Vec<String>,
    pub(crate) categories: Vec<String>,
    pub(crate) excluded_categories: Vec<String>,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<Project>,
}

#[derive(Deserialize)]
struct Project {
    project_id: String,
    title: String,
    description: String,
    author: Option<String>,
    icon_url: Option<String>,
    downloads: u64,
    #[serde(default)]
    follows: u64,
    #[serde(default)]
    date_modified: Option<String>,
    #[serde(default)]
    date_created: Option<String>,
    categories: Vec<String>,
    #[serde(default)]
    display_categories: Vec<String>,
    versions: Vec<String>,
}

impl Project {
    fn into_item(self, kind: ContentKind) -> ContentItem {
        let project = self;
        let loaders = project
            .categories
            .iter()
            .filter(|category| match kind {
                ContentKind::Shader => {
                    matches!(
                        category.as_str(),
                        "canvas" | "iris" | "optifine" | "vanilla"
                    )
                }
                ContentKind::Datapack => category.as_str() == "datapack",
                ContentKind::Resourcepack => category.as_str() == "minecraft",
                _ => MOD_LOADERS.contains(&category.as_str()),
            })
            .cloned()
            .collect();
        ContentItem {
            id: modrinth::project_key(kind, &project.project_id),
            category: kind.key().into(),
            name: project.title,
            description: project.description,
            author: project.author.unwrap_or_default(),
            icon: project
                .icon_url
                .filter(|url| url.starts_with("https://"))
                .unwrap_or_default(),
            downloads: project.downloads.to_string(),
            followers: (project.follows > 0).then(|| project.follows.to_string()),
            date_modified: project
                .date_modified
                .filter(|value| !value.trim().is_empty())
                .or_else(|| {
                    project
                        .date_created
                        .filter(|value| !value.trim().is_empty())
                }),
            tags: if project.display_categories.is_empty() {
                project.categories
            } else {
                project.display_categories
            },
            game_versions: project.versions,
            loaders,
        }
    }
}

fn push_unique_normalized(
    target: &mut Vec<String>,
    raw: &str,
    lowercase: bool,
    skip_vanilla: bool,
) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    let normalized = if lowercase {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed.to_owned()
    };
    if skip_vanilla && normalized.eq_ignore_ascii_case("vanilla") {
        return;
    }
    if !target.contains(&normalized) {
        target.push(normalized);
    }
}

fn search_url(query: &str, filters: &SearchFilters) -> Url {
    let mut facets = vec![vec![format!("project_type:{}", filters.kind.key())]];

    let mut versions = Vec::new();
    for v in &filters.game_versions {
        push_unique_normalized(&mut versions, v, false, false);
    }
    if !versions.is_empty() {
        facets.push(
            versions
                .into_iter()
                .map(|v| format!("versions:{v}"))
                .collect(),
        );
    }

    let skip_vanilla = filters.kind != ContentKind::Shader;
    let mut loaders = Vec::new();
    for l in &filters.loaders {
        push_unique_normalized(&mut loaders, l, true, skip_vanilla);
    }
    if !loaders.is_empty() {
        facets.push(
            loaders
                .into_iter()
                .map(|l| format!("categories:{l}"))
                .collect(),
        );
    }

    let mut excluded_loaders = Vec::new();
    for l in &filters.excluded_loaders {
        push_unique_normalized(&mut excluded_loaders, l, true, skip_vanilla);
    }
    for l in excluded_loaders {
        facets.push(vec![format!("categories!={l}")]);
    }

    let mut categories = Vec::new();
    for c in &filters.categories {
        push_unique_normalized(&mut categories, c, true, false);
    }
    for c in categories {
        facets.push(vec![format!("categories:{c}")]);
    }

    let mut excluded_categories = Vec::new();
    for c in &filters.excluded_categories {
        push_unique_normalized(&mut excluded_categories, c, true, false);
    }
    for c in excluded_categories {
        facets.push(vec![format!("categories!={c}")]);
    }

    let mut url = Url::parse("https://api.modrinth.com/v2/search").expect("fixed Modrinth URL");
    url.query_pairs_mut()
        .append_pair("query", query)
        .append_pair("facets", &serde_json::json!(facets).to_string())
        .append_pair("limit", "100");
    url
}

pub(crate) async fn search(
    client: &Client,
    query: &str,
    filters: &SearchFilters,
) -> Result<Vec<ContentItem>, reqwest::Error> {
    let response = client
        .get(search_url(query, filters))
        .send()
        .await?
        .error_for_status()?
        .json::<SearchResponse>()
        .await?;
    Ok(response
        .hits
        .into_iter()
        .map(|project| project.into_item(filters.kind))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 手动联调公开 API，下载到临时目录校验，不安装到用户实例。
    #[tokio::test]
    #[ignore = "需要访问 Modrinth API 和 CDN"]
    async fn live_content_downloads() {
        use crate::core::{
            file_download::{FileIntegrity, stage_file},
            mod_sources,
        };
        let client = mod_sources::client().unwrap();
        for (kind, query) in [
            (ContentKind::Modpack, "Fabulously Optimized"),
            (ContentKind::Resourcepack, "Fresh Animations"),
            (ContentKind::Shader, "Complementary Reimagined"),
            (ContentKind::Datapack, "veinminer"),
        ] {
            let hits = search(
                &client,
                query,
                &SearchFilters {
                    kind,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
            let (_, id) = modrinth::project_parts(&hits[0].id).unwrap();
            let detail = modrinth::project_detail(&client, id).await.unwrap();
            let versions = modrinth::versions(&client, id, "", "", kind).await.unwrap();
            let file = versions
                .into_iter()
                .map(|v| v.file)
                .find(|file| file.size < 16 * 1024 * 1024)
                .expect("缺少适合测试的资源");
            println!(
                "{} {} {} {}",
                kind.key(),
                detail.title,
                file.filename,
                file.size
            );
            tokio::task::spawn_blocking(move || {
                let dir = tempfile::tempdir().unwrap();
                let integrity = FileIntegrity {
                    size: Some(file.size),
                    sha1: &file.sha1,
                };
                let staged = stage_file(
                    &mod_sources::download_client().unwrap(),
                    file.url.as_str(),
                    dir.path(),
                    &integrity,
                )
                .unwrap();
                mod_sources::archive::validate(staged.path(), kind).unwrap();
            })
            .await
            .unwrap();
        }
    }

    #[test]
    fn content_search_preserves_requested_category_for_mixed_projects() {
        for category in ["modpack", "resourcepack", "shader", "datapack"] {
            let kind = ContentKind::parse(category).unwrap();
            let url = search_url(
                "",
                &SearchFilters {
                    kind,
                    ..Default::default()
                },
            );
            let pairs: std::collections::HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(
                pairs["facets"],
                serde_json::json!([[format!("project_type:{category}")]]).to_string()
            );
            let project: Project = serde_json::from_value(serde_json::json!({
                "project_id":"abc","title":"Example","description":"","downloads":1,
                "categories":["datapack","fabric","iris"],"versions":["1.21"], "project_type":"mod"
            }))
            .unwrap();
            let item = project.into_item(kind);
            assert_eq!(item.category, category);
            assert_eq!(modrinth::project_parts(&item.id), Some((kind, "abc")));
        }
    }

    #[test]
    fn search_filters_mods_without_treating_vanilla_as_a_loader() {
        for (loader, expected) in [
            (
                "Vanilla",
                serde_json::json!([["project_type:mod"], ["versions:1.21.1"]]),
            ),
            (
                "Fabric",
                serde_json::json!([
                    ["project_type:mod"],
                    ["versions:1.21.1"],
                    ["categories:fabric"]
                ]),
            ),
        ] {
            let url = search_url(
                "A & B",
                &SearchFilters {
                    game_versions: vec!["1.21.1".into()],
                    loaders: vec![loader.into()],
                    ..Default::default()
                },
            );
            let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(params["query"], "A & B");
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&params["facets"]).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn search_supports_bta_babric_multiple_versions_and_exclusions() {
        let url = search_url(
            "",
            &SearchFilters {
                kind: ContentKind::Mod,
                game_versions: vec!["1.21.1".into(), "1.20.1".into()],
                loaders: vec!["bta-babric".into(), "Fabric".into()],
                excluded_loaders: vec!["forge".into()],
                categories: vec!["optimization".into()],
                excluded_categories: vec!["cursed".into()],
            },
        );
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&params["facets"]).unwrap(),
            serde_json::json!([
                ["project_type:mod"],
                ["versions:1.21.1", "versions:1.20.1"],
                ["categories:bta-babric", "categories:fabric"],
                ["categories!=forge"],
                ["categories:optimization"],
                ["categories!=cursed"]
            ])
        );
    }

    #[test]
    fn search_supports_modpack_versions_loaders_categories_and_exclusions() {
        let url = search_url(
            "opti",
            &SearchFilters {
                kind: ContentKind::Modpack,
                game_versions: vec!["1.21.1".into(), "1.20.1".into()],
                loaders: vec!["fabric".into(), "neoforge".into()],
                excluded_loaders: vec!["forge".into()],
                categories: vec!["optimization".into(), "lightweight".into()],
                excluded_categories: vec!["kitchen-sink".into()],
            },
        );
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params["query"], "opti");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&params["facets"]).unwrap(),
            serde_json::json!([
                ["project_type:modpack"],
                ["versions:1.21.1", "versions:1.20.1"],
                ["categories:fabric", "categories:neoforge"],
                ["categories!=forge"],
                ["categories:optimization"],
                ["categories:lightweight"],
                ["categories!=kitchen-sink"]
            ])
        );
    }

    #[test]
    fn search_supports_resourcepack_versions_categories_features_and_resolutions() {
        let url = search_url(
            "fresh",
            &SearchFilters {
                kind: ContentKind::Resourcepack,
                game_versions: vec!["1.21.1".into()],
                loaders: vec![],
                excluded_loaders: vec![],
                categories: vec!["vanilla-like".into(), "core-shaders".into(), "16x".into()],
                excluded_categories: vec!["512x+".into(), "cursed".into()],
            },
        );
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params["query"], "fresh");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&params["facets"]).unwrap(),
            serde_json::json!([
                ["project_type:resourcepack"],
                ["versions:1.21.1"],
                ["categories:vanilla-like"],
                ["categories:core-shaders"],
                ["categories:16x"],
                ["categories!=512x+"],
                ["categories!=cursed"]
            ])
        );
    }

    #[test]
    fn search_supports_shader_vanilla_loader_categories_features_and_performance() {
        let url = search_url(
            "complementary",
            &SearchFilters {
                kind: ContentKind::Shader,
                game_versions: vec!["1.21.1".into()],
                loaders: vec!["iris".into(), "vanilla".into()],
                excluded_loaders: vec!["optifine".into()],
                categories: vec![
                    "semi-realistic".into(),
                    "colored-lighting".into(),
                    "potato".into(),
                ],
                excluded_categories: vec!["path-tracing".into(), "screenshot".into()],
            },
        );
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params["query"], "complementary");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&params["facets"]).unwrap(),
            serde_json::json!([
                ["project_type:shader"],
                ["versions:1.21.1"],
                ["categories:iris", "categories:vanilla"],
                ["categories!=optifine"],
                ["categories:semi-realistic"],
                ["categories:colored-lighting"],
                ["categories:potato"],
                ["categories!=path-tracing"],
                ["categories!=screenshot"]
            ])
        );
    }

    #[test]
    fn search_supports_datapack_versions_categories_and_exclusions() {
        let url = search_url(
            "terralith",
            &SearchFilters {
                kind: ContentKind::Datapack,
                game_versions: vec!["1.21.1".into()],
                loaders: vec![],
                excluded_loaders: vec![],
                categories: vec!["worldgen".into(), "game-mechanics".into()],
                excluded_categories: vec!["cursed".into()],
            },
        );
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params["query"], "terralith");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&params["facets"]).unwrap(),
            serde_json::json!([
                ["project_type:datapack"],
                ["versions:1.21.1"],
                ["categories:worldgen"],
                ["categories:game-mechanics"],
                ["categories!=cursed"]
            ])
        );
    }
}
