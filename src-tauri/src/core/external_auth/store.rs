use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::Path,
    sync::Mutex,
};

use super::{Deserialize, Error, Serialize, endpoint_path, normalize_root};

const FILE_NAME: &str = "login-sources.json";
const SCHEMA_VERSION: u32 = 1;
static UPDATE: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AuthType {
    Yggdrasil,
    #[serde(rename = "oauth")]
    OAuth,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ThirdPartySource {
    pub id: String,
    pub name: String,
    pub api_url: String,
    pub auth_type: AuthType,
    #[serde(flatten)]
    pub preset: SourcePresetInput,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourcePresetInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_code_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_token_path: Option<String>,
}

impl SourcePresetInput {
    fn validate(&mut self) -> Result<(), Error> {
        self.client_id = self
            .client_id
            .as_deref()
            .map(nonempty_trimmed)
            .transpose()?;
        for path in [
            &self.device_code_path,
            &self.token_path,
            &self.game_token_path,
        ]
        .into_iter()
        .flatten()
        {
            endpoint_path(path)?;
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceFile {
    schema_version: u32,
    sources: Vec<ThirdPartySource>,
}

pub(super) fn nonempty_trimmed(value: &str) -> Result<String, Error> {
    let value = value.trim();
    if value.is_empty() {
        return Err(Error::InvalidInput);
    }
    Ok(value.to_owned())
}

pub(super) fn list(directory: &Path) -> Result<Vec<ThirdPartySource>, Error> {
    let bytes = match fs::read(directory.join(FILE_NAME)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(Error::Storage),
    };
    let mut file: SourceFile = serde_json::from_slice(&bytes).map_err(|_| Error::InvalidStore)?;
    if file.schema_version != SCHEMA_VERSION {
        return Err(Error::InvalidStore);
    }
    let mut ids = HashSet::new();
    for source in &mut file.sources {
        if source.id.trim().is_empty() || !ids.insert(&source.id) {
            return Err(Error::InvalidStore);
        }
        source.name = nonempty_trimmed(&source.name).map_err(|_| Error::InvalidStore)?;
        source.api_url = normalize_root(&source.api_url).map_err(|_| Error::InvalidStore)?;
        source.preset.validate().map_err(|_| Error::InvalidStore)?;
    }
    Ok(file.sources)
}

fn write(directory: &Path, sources: Vec<ThirdPartySource>) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer_pretty(
        &mut file,
        &SourceFile {
            schema_version: SCHEMA_VERSION,
            sources,
        },
    )?;
    writeln!(file)?;
    file.as_file().sync_all()?;
    file.persist(directory.join(FILE_NAME))?;
    Ok(())
}

fn modify<T>(
    directory: &Path,
    change: impl FnOnce(&mut Vec<ThirdPartySource>) -> Result<T, Error>,
) -> Result<T, Error> {
    let _guard = UPDATE.lock().map_err(|_| Error::Storage)?;
    let mut sources = list(directory)?;
    let output = change(&mut sources)?;
    write(directory, sources).map_err(|_| Error::Storage)?;
    Ok(output)
}

// 地址及客户端 ID 已在读入或写入前规范化。Yggdrasil 不使用 OAuth 客户端 ID。
fn same_source(a: &ThirdPartySource, b: &ThirdPartySource) -> bool {
    a.api_url == b.api_url
        && a.auth_type == b.auth_type
        && (a.auth_type != AuthType::OAuth || a.preset.client_id == b.preset.client_id)
}

pub(super) fn add(
    directory: &Path,
    display_name: &str,
    api_url: &str,
    auth_type: AuthType,
    preset: Option<SourcePresetInput>,
) -> Result<ThirdPartySource, Error> {
    let name = nonempty_trimmed(display_name)?;
    let mut preset = preset.unwrap_or_default();
    preset.validate()?;
    let api_url = normalize_root(api_url)?;
    modify(directory, |sources| {
        let id = loop {
            let id = uuid::Uuid::new_v4().to_string();
            if !sources.iter().any(|source| source.id == id) {
                break id;
            }
        };
        let source = ThirdPartySource {
            id,
            name,
            api_url,
            auth_type,
            preset,
        };
        if sources.iter().any(|item| same_source(item, &source)) {
            return Err(Error::DuplicateSource);
        }
        sources.push(source.clone());
        Ok(source)
    })
}

pub(super) fn update(
    directory: &Path,
    id: &str,
    display_name: Option<&str>,
    api_url: Option<&str>,
    mut preset: Option<SourcePresetInput>,
) -> Result<ThirdPartySource, Error> {
    let display_name = display_name.map(nonempty_trimmed).transpose()?;
    let api_url = api_url.map(normalize_root).transpose()?;
    if let Some(preset) = &mut preset {
        preset.validate()?;
    }
    modify(directory, |sources| {
        let index = sources
            .iter()
            .position(|source| source.id == id)
            .ok_or(Error::SourceNotFound)?;
        let mut source = sources[index].clone();
        if let Some(name) = display_name {
            source.name = name;
        }
        if let Some(api_url) = api_url {
            if source.api_url != api_url {
                source.preset.game_token_path = None;
            }
            source.api_url = api_url;
        }
        if let Some(mut preset) = preset {
            // 设置页尚未暴露换票路径，修改同一来源时保留本地预设。
            if preset.game_token_path.is_none() && preset.client_id == source.preset.client_id {
                preset.game_token_path = source.preset.game_token_path.take();
            }
            source.preset = preset;
        }
        // 允许原有重复项改名和修订，禁止把其他来源改成重复项。
        if !same_source(&sources[index], &source)
            && sources.iter().any(|item| same_source(item, &source))
        {
            return Err(Error::DuplicateSource);
        }
        sources[index] = source.clone();
        Ok(source)
    })
}

pub(super) fn remove(directory: &Path, id: &str) -> Result<(), Error> {
    modify(directory, |sources| {
        let index = sources
            .iter()
            .position(|source| source.id == id)
            .ok_or(Error::SourceNotFound)?;
        sources.remove(index);
        Ok(())
    })
}

pub(super) fn oauth_preset(
    directory: &Path,
    root: &str,
    selected: Option<&ThirdPartySource>,
) -> Result<Option<SourcePresetInput>, Error> {
    let client_id = selected
        .and_then(|s| s.preset.client_id.as_deref())
        .map(str::trim);
    let mut candidates: Vec<_> = list(directory)?
        .into_iter()
        .filter(|s| {
            s.auth_type == AuthType::OAuth
                && s.api_url == root
                && client_id.is_none_or(|id| s.preset.client_id.as_deref() == Some(id))
        })
        .collect();
    // 旧版允许重复保存。登录时优先匹配选中的名称，再核对显式传入的预设。
    if candidates.len() > 1
        && let Some(selected) = selected
    {
        if candidates.iter().any(|s| s.name == selected.name) {
            candidates.retain(|s| s.name == selected.name);
        }
        if candidates.len() > 1 {
            let p = &selected.preset;
            candidates.retain(|s| {
                s.preset.scope == p.scope
                    && s.preset.device_code_path == p.device_code_path
                    && s.preset.token_path == p.token_path
                    && p.game_token_path
                        .as_ref()
                        .is_none_or(|_| s.preset.game_token_path == p.game_token_path)
            });
            if candidates.is_empty() {
                return Err(Error::AmbiguousSource);
            }
        }
    }
    let Some(first) = candidates.pop() else {
        return Ok(None);
    };
    if candidates.iter().any(|s| s.preset != first.preset) {
        return Err(Error::AmbiguousSource);
    }
    Ok(Some(first.preset))
}
