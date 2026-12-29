//! 不将远端路径用作本地文件名。每个源组合只保存一份可原子替换的快照。
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{announcements::Files, sources::MIB};
use crate::schema_dto::generated::content::{AnnouncementInfo, QuoteInfo, RecommendationInfo};

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Cache {
    pub(super) files: Files,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) items: Option<Vec<AnnouncementInfo>>,
    pub(super) recommendations: Option<Vec<RecommendationInfo>>,
    pub(super) quotes: Vec<QuoteInfo>,
}

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

impl Cache {
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take((128 * MIB) as u64)
            .read_to_end(&mut bytes)?;
        let (sum, body) = bytes
            .split_at_checked(64)
            .ok_or(io::ErrorKind::InvalidData)?;
        if digest(body).as_bytes() != sum {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(serde_json::from_slice(body)?)
    }

    pub(super) fn write(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let bytes = serde_json::to_vec(self)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(digest(&bytes).as_bytes())?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}
