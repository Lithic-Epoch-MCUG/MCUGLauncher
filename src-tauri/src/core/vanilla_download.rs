//! 根据版本 ID 准备原版游戏文件。由后台任务调用。

pub(crate) mod cleanup;
pub(crate) mod repair;

use std::{
    collections::BTreeMap,
    env::consts::{ARCH, OS},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
};

use serde::{Deserialize, de::DeserializeOwned};

use super::{
    file_download::{DownloadClient, FileIntegrity, download_file},
    game_sources::{GameVersion, available_versions},
    paths::{check_available, existing_child, rename_noclobber},
    vanilla_install::download_version_metadata,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    downloads: ClientDownloads,
    asset_index: AssetIndex,
    libraries: Vec<Library>,
}

#[derive(Deserialize)]
struct ClientDownloads {
    client: Artifact,
}

#[derive(Clone, Deserialize)]
pub(super) struct Artifact {
    #[serde(default)]
    url: String,
    #[serde(default)]
    sha1: String,
    size: Option<u64>,
    path: Option<String>,
}

impl Artifact {
    pub(super) fn has_path(&self) -> bool {
        self.path.as_deref().is_some_and(|p| !p.trim().is_empty())
    }
}

#[derive(Deserialize)]
struct AssetIndex {
    id: String,
    #[serde(flatten)]
    artifact: Artifact,
}

#[derive(Deserialize)]
struct Assets {
    #[serde(default, rename = "virtual")]
    virtual_assets: bool,
    #[serde(default)]
    map_to_resources: bool,
    objects: BTreeMap<String, Asset>,
}

#[derive(Deserialize)]
struct Asset {
    hash: String,
    size: u64,
}

#[derive(Deserialize)]
pub(super) struct Library {
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) downloads: LibraryDownloads,
    pub(super) rules: Option<Vec<Rule>>,
    #[serde(default)]
    pub(super) natives: BTreeMap<String, String>,
}

#[derive(Default, Deserialize)]
pub(super) struct LibraryDownloads {
    pub(super) artifact: Option<Artifact>,
    #[serde(default)]
    pub(super) classifiers: BTreeMap<String, Artifact>,
}

#[derive(Deserialize)]
pub(super) struct Rule {
    pub(super) action: String,
    pub(super) os: Option<PlatformRule>,
    #[serde(default)]
    pub(super) features: BTreeMap<String, bool>,
}

#[derive(Deserialize)]
pub(super) struct PlatformRule {
    pub(super) name: Option<String>,
    pub(super) arch: Option<String>,
    pub(super) version: Option<String>,
}

pub(super) fn arch_matches(rule_arch: &str, current_arch: &str) -> bool {
    fn normalize(arch: &str) -> String {
        let lower = arch.trim().to_ascii_lowercase();
        match lower.as_str() {
            "amd64" | "x86_64" | "x64" => "x86_64".into(),
            "aarch64" | "arm64" => "arm64".into(),
            "x86" | "i386" | "i486" | "i586" | "i686" => "x86".into(),
            _ => lower,
        }
    }
    let left = normalize(rule_arch);
    let right = normalize(current_arch);
    !left.is_empty() && left == right
}

impl Rule {
    fn applies(&self, os: &str, arch: &str) -> bool {
        self.features.values().all(|enabled| !enabled)
            && self.os.as_ref().is_none_or(|platform| {
                platform.name.as_deref().is_none_or(|name| name == os)
                    && platform
                        .arch
                        .as_deref()
                        .is_none_or(|name| arch_matches(name, arch))
                    // 下载阶段保留可能需要的库，系统版本条件由启动阶段判定。
                    && (platform.version.is_none() || self.action == "allow")
            })
    }
}

pub(crate) fn safe_component(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.ends_with(['.', ' '])
        && !value
            .chars()
            .any(|ch| ch.is_control() || "/\\:<>*?\"|".contains(ch))
        && !matches!(
            value
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase()
                .as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    serde_json::from_reader(io::BufReader::new(fs::File::open(path)?))
        .map_err(|error| invalid(format!("无法解析 {}：{error}", path.display())))
}

fn fetch(client: &DownloadClient, artifact: &Artifact, path: &Path) -> io::Result<()> {
    let integrity = FileIntegrity {
        size: artifact.size,
        sha1: &artifact.sha1,
    };
    download_file(client, &artifact.url, path, &integrity)
        .map_err(|error| io::Error::new(error.kind(), format!("{}：{error}", path.display())))
}

#[derive(Clone, Copy)]
pub(crate) struct VersionTarget<'a> {
    pub name: Option<&'a str>,
    pub owner: Option<&'a [u8]>,
}

const PUBLISHED_MARKER: &str = ".mcugl-version-owner";

pub(crate) fn publish_version(
    staged: &Path,
    destination: &Path,
    owner: Option<&[u8]>,
) -> io::Result<()> {
    let versions = destination
        .parent()
        .ok_or_else(|| invalid("版本目录缺少父路径。"))?;
    let name = destination
        .file_name()
        .ok_or_else(|| invalid("版本目录缺少名称。"))?;
    let versions = if owner.is_some() {
        let root = versions.parent().ok_or_else(|| invalid("游戏目录无效。"))?;
        existing_child(root, "versions".as_ref())?
    } else {
        versions.to_owned()
    };
    let target = check_available(&versions, name)?;
    if let Some(owner) = owner {
        let mut marker = fs::File::create_new(staged.join(PUBLISHED_MARKER))?;
        marker.write_all(owner)?;
        marker.sync_all()?;
    }
    // 拥有记录与整套版本目录使用同一次不覆盖重命名公开。
    rename_noclobber(staged, &target)
}

pub(crate) fn owns_published_version(root: &Path, profile: &str, owner: &[u8]) -> io::Result<bool> {
    let checked = || -> io::Result<bool> {
        let versions = existing_child(root, "versions".as_ref())?;
        let directory = existing_child(&versions, profile.as_ref())?;
        let marker = existing_child(&directory, PUBLISHED_MARKER.as_ref())?;
        let metadata = marker.metadata()?;
        if !metadata.is_file()
            || metadata.len() != owner.len() as u64
            || fs::read(marker)?.as_slice() != owner
        {
            return Ok(false);
        }
        let json = existing_child(&directory, format!("{profile}.json").as_ref())?;
        if !json.is_file() {
            return Ok(false);
        }
        let value: serde_json::Value = read_json(&json)?;
        Ok(value.get("id").and_then(serde_json::Value::as_str) == Some(profile))
    };
    match checked() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        result => result,
    }
}

/// 仅在所有文件校验完成后公开实例目录。回调可以暂停任务或请求取消。
pub fn download_vanilla(
    client: &DownloadClient,
    root: &Path,
    version_id: &str,
    report: impl FnMut(&str, Option<(u64, u64)>) -> io::Result<()>,
) -> io::Result<()> {
    download_vanilla_as(
        client,
        root,
        version_id,
        VersionTarget {
            name: None,
            owner: None,
        },
        report,
    )
}

/// 将指定原版游戏安装到自定义实例目录名下，并在版本 JSON 中保留真实 `clientVersion`。
pub(crate) fn download_vanilla_as(
    client: &DownloadClient,
    root: &Path,
    version_id: &str,
    target: VersionTarget<'_>,
    mut report: impl FnMut(&str, Option<(u64, u64)>) -> io::Result<()>,
) -> io::Result<()> {
    let instance_name = target.name.unwrap_or(version_id);
    if !safe_component(version_id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "无效的版本 ID。",
        ));
    }
    if !safe_component(instance_name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "无效的实例名称。",
        ));
    }
    report("manifest", None)?;
    let version = available_versions(client)
        .map_err(io::Error::other)?
        .into_iter()
        .find(|version| version.id == version_id)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "版本清单中没有该版本。"))?;
    install_version(client, root, &version, instance_name, target.owner, report)
}

fn install_version(
    client: &DownloadClient,
    root: &Path,
    version: &GameVersion,
    instance_name: &str,
    owner: Option<&[u8]>,
    mut report: impl FnMut(&str, Option<(u64, u64)>) -> io::Result<()>,
) -> io::Result<()> {
    let version_id = &version.id;
    let versions_dir = root.join("versions");
    fs::create_dir_all(&versions_dir)?;
    let destination = versions_dir.join(instance_name);
    let staging = tempfile::Builder::new()
        .prefix(".mcug-install-")
        .tempdir_in(&versions_dir)?;
    let metadata_path = staging.path().join(format!("{instance_name}.json"));
    report("metadata", None)?;
    let mut raw_metadata = download_version_metadata(client, version, &metadata_path)?;
    if instance_name != version_id {
        if let Some(object) = raw_metadata.as_object_mut() {
            object.insert(
                "id".into(),
                serde_json::Value::String(instance_name.to_owned()),
            );
            object.insert(
                "clientVersion".into(),
                serde_json::Value::String(version_id.clone()),
            );
        }
        let file = fs::File::create(&metadata_path)?;
        serde_json::to_writer(file, &raw_metadata).map_err(io::Error::other)?;
    }
    let metadata: Metadata = serde_json::from_value(raw_metadata)
        .map_err(|error| invalid(format!("版本 JSON 缺少原版安装所需信息：{error}")))?;

    let asset_id = &metadata.asset_index.id;
    if !safe_component(asset_id) {
        return Err(invalid("无效的资源索引 ID。"));
    }
    let index_path = root.join("assets/indexes").join(format!("{asset_id}.json"));
    report("assetIndex", None)?;
    fetch(client, &metadata.asset_index.artifact, &index_path)?;
    let assets: Assets = read_json(&index_path)?;

    let mut artifacts = BTreeMap::from([(
        staging.path().join(format!("{instance_name}.jar")),
        metadata.downloads.client,
    )]);
    let os = if OS == "macos" { "osx" } else { OS };
    let arch = if ARCH == "aarch64" { "arm64" } else { ARCH };
    for library in metadata.libraries {
        if library.rules.as_ref().is_some_and(|rules| {
            !rules
                .iter()
                .rev()
                .find(|rule| rule.applies(os, arch))
                .is_some_and(|rule| rule.action == "allow")
        }) {
            continue;
        }
        if let Some(artifact) = library.downloads.artifact {
            artifacts
                .entry(library_path(&artifact, root)?)
                .or_insert(artifact);
        }
        if let Some(classifier) = library.natives.get(os) {
            let classifier = classifier.replace("${arch}", &usize::BITS.to_string());
            let artifact = library
                .downloads
                .classifiers
                .get(&classifier)
                .ok_or_else(|| invalid(format!("找不到原生库 {classifier}。")))?;
            artifacts
                .entry(library_path(artifact, root)?)
                .or_insert_with(|| artifact.clone());
        }
    }
    add_assets(root, assets, &mut artifacts)?;
    let artifacts: Vec<_> = artifacts.into_iter().collect();
    let total = artifacts.len() as u64;
    transfer_files(
        artifacts.len(),
        |i| {
            let (path, artifact) = &artifacts[i];
            fetch(client, artifact, path)
        },
        |completed| report("downloading", Some((completed as u64, total))),
    )?;
    report("committing", Some((total, total)))?;
    publish_version(staging.path(), &destination, owner)
}

fn add_assets(
    root: &Path,
    assets: Assets,
    artifacts: &mut BTreeMap<PathBuf, Artifact>,
) -> io::Result<()> {
    for asset in assets.objects.into_values() {
        if asset.hash.len() != 40 || !asset.hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid("无效的资源文件 SHA-1。"));
        }
        let relative = format!("{}/{}", &asset.hash[..2], asset.hash);
        artifacts
            .entry(root.join("assets/objects").join(&relative))
            .or_insert(Artifact {
                url: format!("https://resources.download.minecraft.net/{relative}"),
                sha1: asset.hash,
                size: Some(asset.size),
                path: None,
            });
    }

    Ok(())
}

pub(super) fn library_path(artifact: &Artifact, root: &Path) -> io::Result<PathBuf> {
    let relative = artifact
        .path
        .as_deref()
        .filter(|path| path.split('/').all(safe_component))
        .ok_or_else(|| invalid("版本 JSON 中的库文件路径无效。"))?;
    Ok(root.join("libraries").join(relative))
}

/// 将 Maven 坐标（`group:artifact:version[:classifier][@ext]`）映射为 `libraries/...` 本地路径，
/// 兼容 Fabric / Quilt / PCL2 / HMCL 等省略 `downloads` 字段的版本清单。
pub(super) fn maven_library_path(
    name: &str,
    classifier_override: Option<&str>,
    root: &Path,
) -> io::Result<PathBuf> {
    let (coordinate, extension) = name.split_once('@').unwrap_or((name, "jar"));
    if !safe_component(extension) {
        return Err(invalid(format!("无效的库文件扩展名：{name}")));
    }
    let mut parts = coordinate.split(':');
    let (Some(group), Some(artifact), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(invalid(format!("无效的库坐标：{name}")));
    };
    let coord_classifier = parts.next().filter(|value| !value.is_empty());
    if parts.next().is_some() {
        return Err(invalid(format!("无效的库坐标：{name}")));
    }
    let classifier = classifier_override.or(coord_classifier);
    if !group.split('.').all(safe_component)
        || !safe_component(artifact)
        || !safe_component(version)
        || classifier.is_some_and(|value| !safe_component(value))
    {
        return Err(invalid(format!("库坐标包含非法路径片段：{name}")));
    }
    let filename = match classifier {
        Some(classifier) => format!("{artifact}-{version}-{classifier}.{extension}"),
        None => format!("{artifact}-{version}.{extension}"),
    };
    if !safe_component(&filename) {
        return Err(invalid(format!("库文件名无效：{filename}")));
    }
    let mut path = root.join("libraries");
    for segment in group.split('.') {
        path.push(segment);
    }
    path.push(artifact);
    path.push(version);
    path.push(filename);
    Ok(path)
}

pub(super) fn transfer_files(
    count: usize,
    transfer: impl Fn(usize) -> io::Result<()> + Sync,
    mut progress: impl FnMut(usize) -> io::Result<()>,
) -> io::Result<()> {
    const CONCURRENT_FILES: usize = 8;
    // 每完成一个文件就补入下一个；由调用线程检查暂停、取消并上报进度。
    progress(0)?;
    let (jobs, queue) = std::sync::mpsc::channel::<usize>();
    let queue = std::sync::Mutex::new(queue);
    let queue = &queue;
    let transfer = &transfer;
    thread::scope(|scope| -> io::Result<()> {
        let jobs = jobs;
        let (done, results) = std::sync::mpsc::channel();
        let workers = count.min(CONCURRENT_FILES);
        for i in 0..workers {
            let done = done.clone();
            thread::Builder::new().spawn_scoped(
                scope,
                super::file_download::task::inherit(move || {
                    loop {
                        let Ok(index) = queue.lock().unwrap().recv() else {
                            break;
                        };
                        if done.send(transfer(index)).is_err() {
                            break;
                        }
                    }
                }),
            )?;
            jobs.send(i).map_err(io::Error::other)?;
        }
        drop(done);
        for i in 0..count {
            results.recv().map_err(io::Error::other)??;
            progress(i + 1)?;
            if i + workers < count {
                jobs.send(i + workers).map_err(io::Error::other)?;
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod scheduling_tests {
    use super::*;
    use std::sync::{Mutex, mpsc};
    #[test]
    fn arch_matches_handles_cross_platform_aliases() {
        assert!(arch_matches("arm64", "aarch64"));
        assert!(arch_matches("aarch64", "arm64"));
        assert!(arch_matches("amd64", "x86_64"));
        assert!(arch_matches("x64", "x86_64"));
        assert!(arch_matches("i686", "x86"));
        assert!(!arch_matches("arm64", "x86_64"));
        assert!(!arch_matches("x86", "x86_64"));
    }

    #[test]
    fn fills_a_vacancy_before_the_slowest_file_finishes() {
        let (send, receive) = mpsc::channel();
        let receive = Mutex::new(receive);
        let mut progress = Vec::new();
        transfer_files(
            10,
            |i| {
                if i == 0 {
                    receive
                        .lock()
                        .unwrap()
                        .recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
                if i == 8 {
                    send.send(()).unwrap();
                }
                Ok(())
            },
            |n| {
                progress.push(n);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(progress, (0..=10).collect::<Vec<_>>());
    }

    #[test]
    fn cancellation_stops_refilling_workers() {
        let started = Mutex::new(Vec::new());
        let result = transfer_files(
            25,
            |index| {
                started.lock().unwrap().push(index);
                Ok(())
            },
            |n| {
                if n == 1 {
                    Err(io::ErrorKind::Interrupted.into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(started.lock().unwrap().iter().all(|i| *i < 8));
    }
}
