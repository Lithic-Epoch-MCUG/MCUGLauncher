//! 外置账号仅查询公开角色资料，不读取登录凭据。每个认证源与角色单独合并并发请求。
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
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
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct Snapshot {
    #[serde(flatten)]
    data: Textures,
    #[serde(default)]
    skin_due: u64,
    #[serde(default)]
    cape_due: u64,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy)]
struct Pending {
    skin: bool,
    cape: bool,
}

type ImageResult = Result<Option<String>, Error>;

struct Updates {
    skin: ImageResult,
    cape: ImageResult,
    slim: bool,
}

impl Snapshot {
    fn pending(&self, refresh: bool) -> Pending {
        let time = now();
        let due =
            |stamp: u64| refresh || stamp <= time || stamp - time > MICROSOFT_SKIN_TTL.as_secs();
        Pending {
            skin: due(self.skin_due),
            cape: due(self.cape_due),
        }
    }

    // 独立保存下次检查时间。成功返回空值表示已移除，只有请求失败才沿用旧图。
    fn apply(&mut self, pending: Pending, updates: Updates) {
        let time = now();
        let deadline = |success: bool| {
            time + if success {
                MICROSOFT_SKIN_TTL
            } else {
                MICROSOFT_RETRY_COOLDOWN
            }
            .as_secs()
        };
        if pending.skin {
            self.skin_due = deadline(updates.skin.is_ok());
            if let Ok(image) = updates.skin {
                self.data.skin = image;
                self.data.slim = updates.slim;
            }
        }
        if pending.cape {
            self.cape_due = deadline(updates.cape.is_ok());
            if let Ok(image) = updates.cape {
                self.data.cape = image;
            }
        }
    }

    fn read(path: &Path) -> Option<Self> {
        if fs::metadata(path).ok()?.len() > (3 * MAX_SKIN_BYTES) as u64 {
            return None;
        }
        let data: Self = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        for url in [&data.data.skin, &data.data.cape].into_iter().flatten() {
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
    snapshot: Snapshot,
    checked: Instant,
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
        let path = crate::portable::area(dir, "data")
            .join("skins/external")
            .join(external_auth::source_id(root))
            .join(format!("{}.json", id.simple()));
        self.external.resolve(&path, refresh, |pending| {
            tauri::async_runtime::block_on(fetch(root, id, pending)).ok()
        })
    }
}

impl ExternalCache {
    fn resolve(
        &self,
        path: &Path,
        refresh: bool,
        load: impl FnOnce(Pending) -> Option<Updates>,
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
            && entry.checked >= start
        {
            return entry.snapshot.data.clone();
        }
        let entry = slot.get_or_insert_with(|| Entry {
            snapshot: Snapshot::read(path).unwrap_or_default(),
            checked: start,
        });
        let pending = entry.snapshot.pending(refresh);
        if pending.skin || pending.cape {
            let updates = load(pending).unwrap_or(Updates {
                skin: Err(Error::Network),
                cape: Err(Error::Network),
                slim: false,
            });
            entry.snapshot.apply(pending, updates);
            if let Ok(bytes) = serde_json::to_vec(&entry.snapshot) {
                let _ = write_skin_atomically(path, &bytes);
            }
            entry.checked = Instant::now();
        }
        entry.snapshot.data.clone()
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

async fn profile_links(root: &str, id: Uuid) -> Result<Links, Error> {
    let client = external_auth::public_client(root).await?;
    let profile = Yggdrasil::with_client(root.into(), client)
        .signed_profile(&id.simple().to_string())
        .await?
        .ok_or(Error::InvalidResponse)?;
    links(profile, id)
}

async fn fetch(root: &str, id: Uuid, pending: Pending) -> Result<Updates, Error> {
    let links = tokio::time::timeout(Duration::from_secs(7), profile_links(root, id))
        .await
        .map_err(|_| Error::Network)??;
    let skin = pending.skin.then_some(links.skin).flatten();
    let cape = pending.cape.then_some(links.cape).flatten();
    let slim = skin
        .as_ref()
        .and_then(|s| s.metadata.as_ref()?.model.as_deref())
        == Some("slim");
    let (skin, cape) = download_pair(Duration::from_secs(8), download(skin), download(cape)).await;
    Ok(Updates { skin, cape, slim })
}

// 每项独立超时，慢请求不会丢弃另一项已经完成的结果。
async fn download_pair(
    limit: Duration,
    skin: impl Future<Output = ImageResult>,
    cape: impl Future<Output = ImageResult>,
) -> (ImageResult, ImageResult) {
    let (skin, cape) = tokio::join!(
        tokio::time::timeout(limit, skin),
        tokio::time::timeout(limit, cape)
    );
    (
        skin.unwrap_or(Err(Error::Network)),
        cape.unwrap_or(Err(Error::Network)),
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
