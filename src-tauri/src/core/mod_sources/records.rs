//! 每个实例安装目标一份记录。只在文件发布成功后写入，不保存下载 URL。
use super::{ContentKind, ModVersion};
use crate::core::{
    file_download::{FileIntegrity, verify_file},
    paths::existing_child,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const DIR: &str = "content-installs";

#[derive(Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Installed {
    // 仅在内存中标记反查结果。磁盘记录不能自行声明为手动文件。
    #[serde(skip)]
    pub discovered: bool,
    pub(super) schema_version: u32,
    pub instance_id: String,
    pub path: PathBuf,
    pub(super) category: String,
    pub project_id: String,
    pub version_id: String,
    pub name: String,
    pub filename: String,
    pub size: u64,
    pub sha1: String,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "资源安装记录无效或与实例不符。")
}

impl Installed {
    pub fn kind(&self) -> io::Result<ContentKind> {
        ContentKind::parse(&self.category)
            .filter(|kind| {
                (kind.folder().is_some() || *kind == ContentKind::Datapack)
                    && kind.valid_file(&self.filename, &self.sha1)
            })
            .ok_or_else(invalid)
    }

    /// 记录中的路径仅作比对，实际读写位置由当前实例和受支持的分类决定。
    pub fn verify(&self, root: &Path) -> io::Result<()> {
        let kind = self.kind()?;
        let directory = if kind == ContentKind::Datapack {
            let world = self
                .path
                .parent()
                .and_then(Path::parent)
                .and_then(Path::file_name)
                .and_then(OsStr::to_str)
                .ok_or_else(invalid)?;
            crate::core::saves::world_datapacks_dir(root, world, false)?
        } else {
            let folder = kind.folder().ok_or_else(invalid)?;
            existing_child(root, OsStr::new(folder))?
        };
        let path = existing_child(&directory, OsStr::new(&self.filename))?;
        if path.as_os_str() != self.path.as_os_str() || !path.is_file() {
            return Err(invalid());
        }
        self.verify_bytes(&path)
    }

    pub fn verify_bytes(&self, path: &Path) -> io::Result<()> {
        verify_file(
            path,
            &FileIntegrity {
                size: Some(self.size),
                sha1: &self.sha1,
            },
        )
        .map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("{} 已被修改或无法校验，已保留本地文件。", self.filename),
            )
        })
    }
}

fn directory(config: &Path) -> io::Result<PathBuf> {
    existing_child(&config.canonicalize()?, OsStr::new(DIR))
}

fn record_name(path: &Path) -> String {
    let key = Sha256::digest(path.as_os_str().as_encoded_bytes());
    format!("{key:x}.json")
}

pub(super) fn location(config: &Path, path: &Path) -> io::Result<PathBuf> {
    Ok(directory(config)?.join(record_name(path)))
}

pub(super) fn read(path: &Path) -> io::Result<Installed> {
    let file = existing_child(
        path.parent().ok_or_else(invalid)?,
        path.file_name().ok_or_else(invalid)?,
    )?;
    if !file.is_file() || file.metadata()?.len() > 1024 * 1024 {
        return Err(invalid());
    }
    serde_json::from_reader(fs::File::open(file)?).map_err(io::Error::from)
}

pub(crate) fn list(config: &Path, instance: &str) -> io::Result<Vec<Installed>> {
    let dir = match directory(config) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        other => other?,
    };
    let mut entries = Vec::new();
    for file in fs::read_dir(dir)? {
        let file = file?;
        if file.path().extension() != Some(OsStr::new("json")) || !file.file_type()?.is_file() {
            continue;
        }
        // 一份损坏的旧记录不应阻止其它项目检查更新。
        if let Ok(record) = read(&file.path())
            && record.schema_version == 1
            && record.instance_id == instance
            && file.file_name() == OsStr::new(&record_name(&record.path))
        {
            entries.push(record);
        }
    }
    entries.sort_by(|a, b| a.filename.cmp(&b.filename));
    Ok(entries)
}

pub(crate) fn save(
    config: &Path,
    instance: &str,
    path: &Path,
    version: &ModVersion,
) -> io::Result<()> {
    ensure_directory(config)?;
    prepare(config, instance, path, version)?
        .persist(location(config, path)?)
        .map_err(|e| e.error)?;
    Ok(())
}

pub(super) fn ensure_directory(config: &Path) -> io::Result<()> {
    match fs::create_dir(config.join(DIR)) {
        Err(err) if err.kind() != io::ErrorKind::AlreadyExists => return Err(err),
        _ => {}
    }
    Ok(())
}

pub(super) fn prepare(
    config: &Path,
    instance: &str,
    path: &Path,
    version: &ModVersion,
) -> io::Result<NamedTempFile> {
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
    let mut tmp = NamedTempFile::new_in(directory(config)?)?;
    serde_json::to_writer_pretty(&mut tmp, &record)?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}
