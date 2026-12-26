//! 外置账号仅查询公开角色资料，不读取登录凭据。每个认证源与角色单独合并并发请求。
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

use super::{
    AvatarCache, AvatarInfo, MAX_SKIN_BYTES, MICROSOFT_RETRY_COOLDOWN, MICROSOFT_SKIN_TTL,
    encode_png_data_url, fallback_avatar, validate_skin_png, write_skin_atomically,
};
use crate::core::{
    external_auth::{self, Error, Profile, yggdrasil::Yggdrasil},
    microsoft::store::AccountRecord,
};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(crate) struct Textures {
    skin: Option<String>,
    pub(crate) cape: Option<String>,
    slim: bool,
}

impl Textures {
    pub(crate) fn avatar(self, player: &str) -> AvatarInfo {
        let mut info = fallback_avatar(player, "external");
        if let Some(image) = self.skin {
            info.image = image;
            info.fallback = false;
            info.label = if self.slim {
                "外置账号 · Alex（细手臂）"
            } else {
                "外置账号 · Steve（标准手臂）"
            }
            .into();
        }
        info
    }

    fn read(path: &Path) -> Option<Self> {
        if fs::metadata(path).ok()?.len() > (3 * MAX_SKIN_BYTES) as u64 {
            return None;
        }
        let data: Self = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        for url in [&data.skin, &data.cape].into_iter().flatten() {
            validate(
                &STANDARD
                    .decode(url.strip_prefix("data:image/png;base64,")?)
                    .ok()?,
            )
            .ok()?;
        }
        Some(data)
    }
}

#[derive(Debug)]
struct Entry {
    data: Textures,
    checked: Instant,
    ttl: Duration,
}
type Slot = Arc<Mutex<Option<Entry>>>;

#[derive(Debug, Default)]
pub(super) struct ExternalCache(Mutex<HashMap<std::path::PathBuf, Slot>>);

impl AvatarCache {
    pub(crate) fn external_textures(
        &self,
        account: &AccountRecord,
        dir: &Path,
        refresh: bool,
    ) -> Textures {
        let (Ok(root), Ok(id)) = (
            external_auth::launch::api_url(account),
            Uuid::parse_str(&account.uuid),
        ) else {
            return Textures::default();
        };
        let path = dir
            .join("skins/external")
            .join(external_auth::source_id(root))
            .join(format!("{}.json", id.simple()));
        self.external.resolve(&path, refresh, |old| {
            tauri::async_runtime::block_on(async {
                tokio::time::timeout(Duration::from_secs(15), fetch(root, id, old))
                    .await
                    .ok()?
                    .ok()
            })
        })
    }
}

impl ExternalCache {
    fn resolve(
        &self,
        path: &Path,
        refresh: bool,
        load: impl FnOnce(&Textures) -> Option<(Textures, bool)>,
    ) -> Textures {
        let start = Instant::now();
        let slot = self
            .0
            .lock()
            .unwrap()
            .entry(path.to_owned())
            .or_default()
            .clone();
        let mut slot = slot.lock().unwrap();
        if let Some(entry) = slot.as_ref()
            && (entry.checked >= start || (!refresh && entry.checked.elapsed() < entry.ttl))
        {
            return entry.data.clone();
        }
        let old = slot
            .as_ref()
            .map(|e| e.data.clone())
            .or_else(|| Textures::read(path));
        if !refresh
            && slot.is_none()
            && let Some(data) = &old
            && let Some(age) = fs::metadata(path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
            && age < MICROSOFT_SKIN_TTL
        {
            *slot = Some(Entry {
                data: data.clone(),
                checked: start,
                ttl: MICROSOFT_SKIN_TTL - age,
            });
            return data.clone();
        }
        let old = old.unwrap_or_default();
        let (data, complete) = load(&old).unwrap_or((old, false));
        // 部分失败时只更新内存，避免把旧贴图的磁盘有效期延长六小时。
        if complete && let Ok(bytes) = serde_json::to_vec(&data) {
            let _ = write_skin_atomically(path, &bytes);
        }
        *slot = Some(Entry {
            data: data.clone(),
            checked: Instant::now(),
            ttl: if complete {
                MICROSOFT_SKIN_TTL
            } else {
                MICROSOFT_RETRY_COOLDOWN
            },
        });
        data
    }
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "profileId")]
    profile_id: Option<Uuid>,
    textures: Links,
}
#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
struct Links {
    skin: Option<Link>,
    cape: Option<Link>,
}
#[derive(Deserialize)]
struct Link {
    url: String,
    metadata: Option<Metadata>,
}
#[derive(Deserialize)]
struct Metadata {
    model: Option<String>,
}

fn links(profile: Profile, id: Uuid) -> Result<Links, Error> {
    if Uuid::parse_str(&profile.id).ok() != Some(id) {
        return Err(Error::InvalidResponse);
    }
    let Some(prop) = profile.properties.iter().find(|p| p.name == "textures") else {
        return Ok(Links {
            skin: None,
            cape: None,
        });
    };
    let bytes = STANDARD
        .decode(prop.value.trim())
        .map_err(|_| Error::InvalidResponse)?;
    let payload: Payload = serde_json::from_slice(&bytes).map_err(|_| Error::InvalidResponse)?;
    if payload.profile_id.is_some_and(|value| value != id) {
        return Err(Error::InvalidResponse);
    }
    Ok(payload.textures)
}

async fn fetch(root: &str, id: Uuid, old: &Textures) -> Result<(Textures, bool), Error> {
    let client = external_auth::public_client(root).await?;
    let profile = Yggdrasil::with_client(root.into(), client)
        .signed_profile(&id.simple().to_string())
        .await?
        .ok_or(Error::InvalidResponse)?;
    let links = links(profile, id)?;
    let slim = links
        .skin
        .as_ref()
        .and_then(|s| s.metadata.as_ref()?.model.as_deref())
        == Some("slim");
    let (skin, cape) = tokio::join!(download(links.skin), download(links.cape));
    Ok(merge(old, slim, skin, cape))
}

fn merge(
    old: &Textures,
    slim: bool,
    skin: Result<Option<String>, Error>,
    cape: Result<Option<String>, Error>,
) -> (Textures, bool) {
    let complete = skin.is_ok() && cape.is_ok();
    (
        Textures {
            slim: if skin.is_ok() { slim } else { old.slim },
            skin: skin.unwrap_or_else(|_| old.skin.clone()),
            cape: cape.unwrap_or_else(|_| old.cape.clone()),
        },
        complete,
    )
}

async fn download(link: Option<Link>) -> Result<Option<String>, Error> {
    let Some(link) = link else { return Ok(None) };
    let mut url = reqwest::Url::parse(&link.url).map_err(|_| Error::InvalidResponse)?;
    if url.scheme() == "http" {
        url.set_scheme("https")
            .map_err(|_| Error::InvalidResponse)?;
    }
    let client = external_auth::public_client(url.as_str()).await?;
    let response = client.get(url).send().await.map_err(|_| Error::Network)?;
    if !response.status().is_success() {
        return Err(Error::InvalidResponse);
    }
    let bytes = external_auth::limited_body(response, MAX_SKIN_BYTES).await?;
    validate(&bytes)?;
    Ok(Some(encode_png_data_url(&bytes)))
}

fn validate(bytes: &[u8]) -> Result<(), Error> {
    validate_skin_png(bytes).map_err(|_| Error::InvalidResponse)?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .map_err(|_| Error::InvalidResponse)?;
    let size = reader.output_buffer_size().ok_or(Error::InvalidResponse)?;
    reader
        .next_frame(&mut vec![0; size])
        .map_err(|_| Error::InvalidResponse)?;
    reader.finish().map_err(|_| Error::InvalidResponse)?;
    Ok(())
}

#[cfg(test)]
mod tests;
