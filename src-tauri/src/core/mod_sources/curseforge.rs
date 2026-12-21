//! 通过 MC 百科提供的 CurseForge 项目标识查询发布者开放分发的版本。

use reqwest::{Client, Url, header::HeaderValue};
use serde::Deserialize;

use super::{ModFile, ModVersion, valid_file};

const API: &str = "https://api.curseforge.com/v1";

#[derive(Deserialize)]
struct Response<T> {
    data: T,
}

#[derive(Deserialize)]
struct Project {
    id: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Relation {
    relation_type: u32,
    mod_id: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    #[serde(default)]
    dependencies: Vec<Relation>,
    id: u32,
    mod_id: u32,
    file_date: String,
    display_name: String,
    file_name: String,
    file_length: u64,
    download_url: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    release_type: Option<u8>,
    hashes: Vec<FileHash>,
}

#[derive(Deserialize)]
struct FileHash {
    value: String,
    algo: u8,
}

pub(super) async fn versions(
    client: &Client,
    key: HeaderValue,
    slug: &str,
    game: &str,
    loader: &str,
) -> Result<Vec<ModVersion>, reqwest::Error> {
    let mut search = Url::parse(&format!("{API}/mods/search")).expect("fixed CurseForge URL");
    search
        .query_pairs_mut()
        .append_pair("gameId", "432")
        .append_pair("classId", "6")
        .append_pair("slug", slug);
    let projects = client
        .get(search)
        .header("x-api-key", key.clone())
        .send()
        .await?
        .error_for_status()?
        .json::<Response<Vec<Project>>>()
        .await?;
    let Some(project) = projects.data.first() else {
        return Ok(Vec::new());
    };
    project_versions(API, client, key, project.id, game, loader).await
}

/// 首屏只有最近的候选版本。已安装版本不在首屏时，按文件 ID 单独取回比较基准。
pub(super) async fn update_versions(
    client: &Client,
    key: HeaderValue,
    project_id: u32,
    installed: u32,
    game: &str,
    loader: &str,
) -> Result<Vec<ModVersion>, reqwest::Error> {
    updates_at(API, client, key, project_id, installed, game, loader).await
}

async fn updates_at(
    api: &str,
    client: &Client,
    key: HeaderValue,
    project_id: u32,
    installed: u32,
    game: &str,
    loader: &str,
) -> Result<Vec<ModVersion>, reqwest::Error> {
    let mut versions = project_versions(api, client, key.clone(), project_id, game, loader).await?;
    let current = format!("curseforge:{installed}");
    if !versions.iter().any(|v| v.id == current) {
        let response = client
            .get(format!("{api}/mods/{project_id}/files/{installed}"))
            .header("x-api-key", key)
            .send()
            .await?
            .error_for_status()?
            .json::<Response<File>>()
            .await?;
        if response.data.id == installed {
            versions.extend(select_versions(
                vec![response.data],
                project_id,
                game,
                loader,
            ));
        }
    }
    Ok(versions)
}

pub(super) async fn required_versions(
    client: &Client,
    key: HeaderValue,
    id: u32,
    game: &str,
    loader: &str,
) -> Result<Vec<ModVersion>, reqwest::Error> {
    project_versions(API, client, key, id, game, loader).await
}

async fn project_versions(
    api: &str,
    client: &Client,
    key: HeaderValue,
    project_id: u32,
    game: &str,
    loader: &str,
) -> Result<Vec<ModVersion>, reqwest::Error> {
    let mut url =
        Url::parse(&format!("{api}/mods/{project_id}/files")).expect("numeric project ID");
    url.query_pairs_mut().append_pair("pageSize", "50");
    if !game.is_empty() {
        url.query_pairs_mut().append_pair("gameVersion", game);
    }
    let loader_id = match loader {
        "forge" => Some("1"),
        "liteloader" => Some("2"),
        "fabric" => Some("4"),
        "quilt" => Some("5"),
        "neoforge" => Some("6"),
        _ => None,
    };
    if let Some(loader_id) = loader_id {
        url.query_pairs_mut()
            .append_pair("modLoaderType", loader_id);
    } else if !loader.is_empty() {
        return Ok(Vec::new());
    }
    let files = client
        .get(url)
        .header("x-api-key", key)
        .send()
        .await?
        .error_for_status()?
        .json::<Response<Vec<File>>>()
        .await?;
    Ok(select_versions(files.data, project_id, game, loader))
}

fn select_versions(files: Vec<File>, project_id: u32, game: &str, loader: &str) -> Vec<ModVersion> {
    files
        .into_iter()
        .filter(|file| file.mod_id == project_id)
        .filter_map(|file| {
            let url = Url::parse(&file.download_url?).ok()?;
            let sha1 = file.hashes.into_iter().find(|hash| hash.algo == 1)?.value;
            if url.scheme() != "https"
                || !matches!(
                    url.host_str(),
                    Some("edge.forgecdn.net" | "mediafilez.forgecdn.net")
                )
                || !valid_file(&file.file_name, &sha1)
            {
                return None;
            }
            let mut parsed_games = Vec::new();
            let mut parsed_loaders = Vec::new();
            for entry in file.game_versions {
                let lower = entry.trim().to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "fabric" | "forge" | "neoforge" | "quilt" | "liteloader" | "rift"
                ) {
                    parsed_loaders.push(lower);
                } else if entry.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
                    parsed_games.push(entry);
                }
            }
            let version_type = match file.release_type {
                Some(2) => "beta",
                Some(3) => "alpha",
                _ => "release",
            };
            Some(ModVersion {
                kind: super::ContentKind::Mod,
                project_id: format!("curseforge:{project_id}"),
                required: file
                    .dependencies
                    .into_iter()
                    .filter(|r| r.relation_type == 3)
                    .map(|r| super::dependencies::Required::CurseForge(r.mod_id))
                    .collect(),
                published: super::published(&file.file_date),
                id: format!("curseforge:{}", file.id),
                name: file.display_name,
                file: ModFile {
                    filename: file.file_name,
                    url,
                    size: file.file_length,
                    sha1,
                },
                game_versions: parsed_games,
                loaders: parsed_loaders,
                version_type: version_type.into(),
            })
        })
        .filter(|version| version.compatible(game, loader))
        .collect()
}

#[test]
fn matches_numeric_project_loader_and_publication_date() {
    let file = |project, loader| {
        serde_json::from_value::<File>(serde_json::json!({
            "modId":project,"id":202,"displayName":"Example","fileName":"demo.jar",
            "dependencies":[{"modId":9,"relationType":3},{"modId":5,"relationType":2}],
            "fileDate":"2025-01-01T00:00:00.000Z","fileLength":12,"releaseType":2,
            "downloadUrl":"https://edge.forgecdn.net/files/202/demo.jar",
            "hashes":[{"value":"a".repeat(40),"algo":1}],"gameVersions":["1.20.1",loader],
        }))
        .unwrap()
    };
    let rows = select_versions(
        vec![file(1, "Forge"), file(1, "Fabric"), file(2, "Fabric")],
        1,
        "1.20.1",
        "fabric",
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].project_id, "curseforge:1");
    assert_eq!(rows[0].id, "curseforge:202");
    assert!(matches!(
        rows[0].required.as_slice(),
        [super::dependencies::Required::CurseForge(9)]
    ));
    assert_eq!(rows[0].version_type, "beta");
    assert!(rows[0].published.is_some());
}

#[tokio::test]
async fn retrieves_missing_installed_file_by_id_only_when_needed() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    let mock = thread::spawn(move || {
        let file = |id| {
            serde_json::json!({
                "modId":12,"id":id,"displayName":"Demo","fileName":"demo.jar",
                "fileDate":"2025-01-01T00:00:00Z","fileLength":12,"releaseType":1,
                "downloadUrl":"https://edge.forgecdn.net/files/demo.jar",
                "hashes":[{"value":"a".repeat(40),"algo":1}],"gameVersions":["1.20.1","Fabric"]
            })
        };
        for index in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0; 2048];
            let n = stream.read(&mut buffer).unwrap();
            let request = String::from_utf8_lossy(&buffer[..n]);
            let data = if index == 1 {
                assert!(request.starts_with("GET /mods/12/files/1 "));
                file(1)
            } else {
                assert!(request.starts_with("GET /mods/12/files?pageSize=50"));
                serde_json::Value::Array((2..=51).map(file).collect())
            };
            let body = serde_json::json!({"data":data}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let client = Client::builder().no_proxy().build().unwrap();
    for (installed, count) in [(1, 51), (2, 50)] {
        let rows = updates_at(
            &api,
            &client,
            HeaderValue::from_static("test"),
            12,
            installed,
            "1.20.1",
            "fabric",
        )
        .await
        .unwrap();
        assert_eq!(rows.len(), count);
        assert!(
            rows.iter()
                .any(|v| v.id == format!("curseforge:{installed}"))
        );
    }
    mock.join().unwrap();
}
