use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::{
    core::paths::{display_path, existing_child},
    model::ModInfo,
};

use super::{metadata, optional_mods_dir};

const MODRINTH_VERSION_FILES_URL: &str = "https://api.modrinth.com/v2/version_files";
const MODRINTH_PROJECTS_URL: &str = "https://api.modrinth.com/v2/projects";
const LOCAL_META_BATCH_SIZE: usize = 8;
const MODRINTH_BATCH_SIZE: usize = 20;

#[derive(Clone, Default)]
struct ModrinthMeta {
    icon_url: Option<String>,
    title: Option<String>,
}

#[derive(Clone)]
struct CachedModEntry {
    name: String,
    version: String,
    icon: Option<String>,
    has_local_name: bool,
    has_local_icon: bool,
    is_zip: bool,
    net_resolved: bool,
}

type FileFingerprint = (PathBuf, u64, u64);

/// 进程内按 JAR SHA-1 缓存 Modrinth 精确匹配到的元信息，避免重复联网查询。
static MODRINTH_SHA1_CACHE: OnceLock<Mutex<HashMap<String, Option<ModrinthMeta>>>> =
    OnceLock::new();
/// 进程内按文件路径+大小+修改时间缓存完整解析结果（本地 JAR 元数据 + 联网结果），二次打开秒出。
static MOD_FILE_CACHE: OnceLock<Mutex<HashMap<FileFingerprint, CachedModEntry>>> = OnceLock::new();

fn sha1_cache() -> &'static Mutex<HashMap<String, Option<ModrinthMeta>>> {
    MODRINTH_SHA1_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn file_cache() -> &'static Mutex<HashMap<FileFingerprint, CachedModEntry>> {
    MOD_FILE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 待后台逐批解析（先本地 JAR 元数据、再 Modrinth 联网信息）的模组条目。
#[derive(Clone)]
pub(crate) struct PendingModLookup {
    pub(crate) id: String,
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
    pub(crate) modified: u64,
    pub(crate) fallback_name: String,
    pub(crate) fallback_version: String,
    pub(crate) local_resolved: bool,
    pub(crate) has_local_name: bool,
    pub(crate) has_local_icon: bool,
}

/// 后台逐批解析完成后增量推送给前端的单个模组补丁。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModMetadataPatch {
    pub(crate) id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) version: Option<String>,
}

pub(super) fn enabled(name: &OsStr) -> Option<bool> {
    let path = Path::new(name);
    let extension = path.extension()?;
    if extension.eq_ignore_ascii_case(OsStr::new("jar")) {
        Some(true)
    } else if extension.eq_ignore_ascii_case(OsStr::new("disabled"))
        && Path::new(path.file_stem()?)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(OsStr::new("jar")))
    {
        Some(false)
    } else {
        None
    }
}

pub(super) fn other_name(name: &OsStr, enabled: bool) -> OsString {
    if enabled {
        let mut result = name.to_os_string();
        result.push(".disabled");
        result
    } else {
        Path::new(name)
            .file_stem()
            .expect("validated disabled JAR")
            .to_os_string()
    }
}

pub(super) fn id(name: &OsStr) -> String {
    format!("mod-{:x}", Sha1::digest(name.as_encoded_bytes()))
}

fn split_filename_fallback(name: &OsStr, enabled: bool) -> (String, String) {
    let jar_name = if enabled {
        name.to_os_string()
    } else {
        other_name(name, false)
    };
    let stem = Path::new(&jar_name)
        .file_stem()
        .unwrap_or(&jar_name)
        .to_string_lossy();
    let (fallback_name, fallback_version) = stem
        .match_indices('-')
        .map(|(index, _)| (&stem[..index], &stem[index + 1..]))
        .find(|(_, version)| version.starts_with(|ch: char| ch.is_ascii_digit()))
        .unwrap_or((&stem, ""));
    (fallback_name.to_owned(), fallback_version.to_owned())
}

#[cfg(test)]
pub(crate) fn scan(root: &Path) -> io::Result<Vec<ModInfo>> {
    let (mut items, pending) = scan_fast(root)?;
    if !pending.is_empty() {
        let mut by_id: HashMap<String, usize> = items
            .iter()
            .enumerate()
            .map(|(idx, item)| (item.id.clone(), idx))
            .collect();
        for item in pending {
            if let Some(patch) = resolve_local_entry(&item).0 {
                if let Some(&idx) = by_id.get(&patch.id) {
                    if let Some(name) = patch.name {
                        items[idx].name = name;
                    }
                    if let Some(version) = patch.version {
                        items[idx].version = version;
                    }
                    if let Some(icon) = patch.icon {
                        items[idx].icon = Some(icon);
                    }
                }
            }
        }
        by_id.clear();
    }
    Ok(items)
}

/// PCL 风格极速首屏扫描：只遍历目录与文件大小（完全不打开 JAR，毫秒级返回全部模组），
/// 命中内存缓存则直接附带完整元信息；未命中的条目返回 `pending` 交由后台分批渐进补齐。
pub(crate) fn scan_fast(root: &Path) -> io::Result<(Vec<ModInfo>, Vec<PendingModLookup>)> {
    let Some(directory) = optional_mods_dir(root)? else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mut items = Vec::new();
    let mut pending = Vec::new();

    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(enabled) = enabled(&name) else {
            continue;
        };
        if !entry.file_type()?.is_file() {
            continue;
        }
        let Ok(path) = existing_child(&directory, &name) else {
            continue;
        };
        let meta = match fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let size = meta.len();
        let modified = meta
            .modified()
            .ok()
            .and_then(|ts| ts.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |duration| duration.as_secs());
        let file = name.to_string_lossy().into_owned();
        let (fallback_name, fallback_version) = split_filename_fallback(&name, enabled);
        let mod_id = id(&name);
        let fingerprint = (path.clone(), size, modified);

        let cached = file_cache().lock().unwrap().get(&fingerprint).cloned();
        let (display_name, version, icon) = if let Some(cached) = cached {
            if !cached.net_resolved && cached.is_zip && size >= 1024 {
                pending.push(PendingModLookup {
                    id: mod_id.clone(),
                    path: path.clone(),
                    size,
                    modified,
                    fallback_name,
                    fallback_version,
                    local_resolved: true,
                    has_local_name: cached.has_local_name,
                    has_local_icon: cached.has_local_icon,
                });
            }
            (cached.name, cached.version, cached.icon)
        } else {
            pending.push(PendingModLookup {
                id: mod_id.clone(),
                path: path.clone(),
                size,
                modified,
                fallback_name: fallback_name.clone(),
                fallback_version: fallback_version.clone(),
                local_resolved: false,
                has_local_name: false,
                has_local_icon: false,
            });
            (fallback_name, fallback_version, None)
        };

        items.push(ModInfo {
            id: mod_id,
            name: display_name,
            file,
            version,
            enabled,
            path: display_path(&path),
            size: i64::try_from(size).map_err(io::Error::other)?,
            icon,
        });
    }

    items.sort_by(|left, right| {
        left.file
            .cmp(&right.file)
            .then_with(|| left.id.cmp(&right.id))
    });
    // 按显示顺序排队解析，让视口顶部的模组最先刷出真实图标和名称
    let order: HashMap<&str, usize> = items
        .iter()
        .enumerate()
        .map(|(index, item)| (item.id.as_str(), index))
        .collect();
    pending.sort_by_key(|item| order.get(item.id.as_str()).copied().unwrap_or(usize::MAX));

    Ok((items, pending))
}

fn resolve_local_entry(
    item: &PendingModLookup,
) -> (Option<ModMetadataPatch>, Option<PendingModLookup>) {
    let outcome = metadata::read(&item.path, item.size);
    let info = outcome.metadata;
    let has_local_name = info
        .as_ref()
        .and_then(|info| info.name.as_deref())
        .is_some_and(|name| !name.is_empty());
    let display_name = info
        .as_ref()
        .map(|info| {
            info.name
                .as_deref()
                .filter(|name| !name.is_empty())
                .unwrap_or(&info.id)
        })
        .unwrap_or(&item.fallback_name)
        .to_owned();
    let version = info
        .as_ref()
        .and_then(|info| info.version.as_deref())
        .filter(|version| !version.is_empty() && !version.contains("${"))
        .unwrap_or(&item.fallback_version)
        .to_owned();
    let icon = info.and_then(|info| info.icon);
    let has_local_icon = icon.is_some();
    let needs_network = (!has_local_icon || !has_local_name) && outcome.is_zip && item.size >= 1024;

    file_cache().lock().unwrap().insert(
        (item.path.clone(), item.size, item.modified),
        CachedModEntry {
            name: display_name.clone(),
            version: version.clone(),
            icon: icon.clone(),
            has_local_name,
            has_local_icon,
            is_zip: outcome.is_zip,
            net_resolved: !needs_network,
        },
    );

    let patch_name = (display_name != item.fallback_name).then_some(display_name);
    let patch_version = (version != item.fallback_version).then_some(version);
    let patch = if icon.is_some() || patch_name.is_some() || patch_version.is_some() {
        Some(ModMetadataPatch {
            id: item.id.clone(),
            icon,
            name: patch_name,
            version: patch_version,
        })
    } else {
        None
    };

    let next_pending = needs_network.then(|| PendingModLookup {
        id: item.id.clone(),
        path: item.path.clone(),
        size: item.size,
        modified: item.modified,
        fallback_name: item.fallback_name.clone(),
        fallback_version: item.fallback_version.clone(),
        local_resolved: true,
        has_local_name,
        has_local_icon,
    });

    (patch, next_pending)
}

/// 两阶段后台渐进补齐：
/// 1) 先按每批 8 个解析本地 JAR 内嵌元数据（名称/版本/内嵌图标）并立即推送；
/// 2) 再按每批 20 个计算 SHA-1 查询 Modrinth 项目图标与标题并立即推送。
pub(crate) fn resolve_pending_in_batches(
    pending: Vec<PendingModLookup>,
    mut on_batch: impl FnMut(Vec<ModMetadataPatch>),
) {
    if pending.is_empty() {
        return;
    }

    let mut need_network: Vec<PendingModLookup> = Vec::new();
    let mut need_local: Vec<PendingModLookup> = Vec::new();
    for item in pending {
        if item.local_resolved {
            need_network.push(item);
        } else {
            need_local.push(item);
        }
    }

    // 阶段 1：分批读取本地 JAR 元数据，让真实模组名/版本号/内嵌图标快速逐批浮现
    for chunk in need_local.chunks(LOCAL_META_BATCH_SIZE) {
        let mut patches = Vec::new();
        for item in chunk {
            let (patch, net_item) = resolve_local_entry(item);
            if let Some(patch) = patch {
                patches.push(patch);
            }
            if let Some(net_item) = net_item {
                need_network.push(net_item);
            }
        }
        if !patches.is_empty() {
            on_batch(patches);
        }
    }

    if need_network.is_empty() {
        return;
    }

    // 阶段 2：分批按 SHA-1 查询 Modrinth 补齐网络图标与标题
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent("MCUGLauncher/0.22 (mod-icon-resolver)")
        .build()
        .ok();

    for chunk in need_network.chunks(MODRINTH_BATCH_SIZE) {
        let mut hashed_items: Vec<(&PendingModLookup, String)> = Vec::with_capacity(chunk.len());
        let mut uncached_hashes: Vec<String> = Vec::new();
        let mut patches: Vec<ModMetadataPatch> = Vec::new();

        for item in chunk {
            let Some(hash) = sha1_file_hex(&item.path) else {
                continue;
            };
            let cached = sha1_cache().lock().unwrap().get(&hash).cloned();
            match cached {
                Some(meta) => {
                    apply_network_meta_to_file_cache(item, meta.as_ref());
                    if let Some(patch) = build_network_patch(item, meta.as_ref()) {
                        patches.push(patch);
                    }
                }
                None => {
                    if !uncached_hashes.contains(&hash) {
                        uncached_hashes.push(hash.clone());
                    }
                    hashed_items.push((item, hash));
                }
            }
        }

        if !uncached_hashes.is_empty()
            && let Some(client) = client.as_ref()
            && let Some(fetched) = fetch_modrinth_meta_by_sha1(client, &uncached_hashes)
        {
            {
                let mut cache = sha1_cache().lock().unwrap();
                for hash in &uncached_hashes {
                    cache.insert(hash.clone(), fetched.get(hash).cloned().flatten());
                }
            }

            for (item, hash) in hashed_items {
                let meta = fetched.get(&hash).cloned().flatten();
                apply_network_meta_to_file_cache(item, meta.as_ref());
                if let Some(patch) = build_network_patch(item, meta.as_ref()) {
                    patches.push(patch);
                }
            }
        }

        if !patches.is_empty() {
            on_batch(patches);
        }
    }
}

fn apply_network_meta_to_file_cache(item: &PendingModLookup, meta: Option<&ModrinthMeta>) {
    let fingerprint = (item.path.clone(), item.size, item.modified);
    let mut cache = file_cache().lock().unwrap();
    if let Some(entry) = cache.get_mut(&fingerprint) {
        entry.net_resolved = true;
        if let Some(meta) = meta {
            if !entry.has_local_icon
                && let Some(icon_url) = meta.icon_url.as_ref()
            {
                entry.icon = Some(icon_url.clone());
            }
            if !entry.has_local_name
                && let Some(title) = meta.title.as_ref()
            {
                entry.name = title.clone();
            }
        }
    }
}

fn build_network_patch(
    item: &PendingModLookup,
    meta: Option<&ModrinthMeta>,
) -> Option<ModMetadataPatch> {
    let meta = meta?;
    let icon = if !item.has_local_icon {
        meta.icon_url.clone()
    } else {
        None
    };
    let name = if !item.has_local_name {
        meta.title.clone()
    } else {
        None
    };
    if icon.is_none() && name.is_none() {
        return None;
    }
    Some(ModMetadataPatch {
        id: item.id.clone(),
        icon,
        name,
        version: None,
    })
}

fn sha1_file_hex(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).ok()?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Some(format!("{:x}", hasher.finalize()))
}

#[derive(Deserialize)]
struct ModrinthVersionFile {
    project_id: String,
}

#[derive(Deserialize)]
struct ModrinthProject {
    id: String,
    title: Option<String>,
    icon_url: Option<String>,
}

fn fetch_modrinth_meta_by_sha1(
    client: &reqwest::blocking::Client,
    hashes: &[String],
) -> Option<HashMap<String, Option<ModrinthMeta>>> {
    let payload = serde_json::json!({
        "hashes": hashes,
        "algorithm": "sha1",
    });
    let versions: HashMap<String, ModrinthVersionFile> = client
        .post(MODRINTH_VERSION_FILES_URL)
        .json(&payload)
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .ok()?;

    let mut project_ids: Vec<String> = versions
        .values()
        .map(|entry| entry.project_id.clone())
        .collect();
    project_ids.sort();
    project_ids.dedup();

    let mut project_meta: HashMap<String, ModrinthMeta> = HashMap::new();
    if !project_ids.is_empty() {
        let ids_json = serde_json::to_string(&project_ids).ok()?;
        let url =
            reqwest::Url::parse_with_params(MODRINTH_PROJECTS_URL, &[("ids", ids_json)]).ok()?;
        let projects: Vec<ModrinthProject> = client
            .get(url)
            .send()
            .ok()?
            .error_for_status()
            .ok()?
            .json()
            .ok()?;
        for project in projects {
            let icon_url = project
                .icon_url
                .map(|url| url.trim().to_owned())
                .filter(|url| !url.is_empty());
            let title = project
                .title
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            if icon_url.is_some() || title.is_some() {
                project_meta.insert(project.id, ModrinthMeta { icon_url, title });
            }
        }
    }

    let mut result = HashMap::with_capacity(hashes.len());
    for hash in hashes {
        let meta = versions
            .get(hash)
            .and_then(|version| project_meta.get(&version.project_id))
            .cloned();
        result.insert(hash.clone(), meta);
    }
    Some(result)
}
