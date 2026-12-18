//! 每个实例安装目标一份记录。只在文件发布成功后写入，不保存下载 URL。
use super::ModVersion;
use crate::core::paths::existing_child;
use sha2::{Digest, Sha256};
use std::{ffi::OsStr, fs, io, path::Path};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(crate) fn save(
    config: &Path,
    instance: &str,
    path: &Path,
    version: &ModVersion,
) -> io::Result<()> {
    let name = OsStr::new("content-installs");
    match fs::create_dir(config.join(name)) {
        Err(err) if err.kind() != io::ErrorKind::AlreadyExists => return Err(err),
        _ => {}
    }
    let dir = existing_child(&config.canonicalize()?, name)?;
    let key = Sha256::digest(path.as_os_str().as_encoded_bytes());
    let record = serde_json::json!({
        "schemaVersion":1,
        "instanceId":instance,
        "path":path,
        "category":version.kind.key(),
        "provider":version.id.split_once(':').map(|(provider,_)|provider),
        "projectId":version.project_id,
        "versionId":version.id,
        "name":version.name,
        "channel":version.version_type,
        "gameVersions":version.game_versions,
        "loaders":version.loaders,
        "filename":version.file.filename,
        "size":version.file.size,
        "sha1":version.file.sha1,
        "installedAt":OffsetDateTime::now_utc().format(&Rfc3339).map_err(io::Error::other)?
    });
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer_pretty(&mut tmp, &record)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(format!("{key:x}.json")))
        .map_err(|e| e.error)?;
    Ok(())
}
