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
    existing_child(
        &crate::portable::area(config, "data").canonicalize()?,
        OsStr::new(DIR),
    )
}

fn record_name(path: &Path) -> String {
    let key = Sha256::digest(path.as_os_str().as_encoded_bytes());
    format!("{key:x}.json")
}

fn stored_path(config: &Path, path: &Path) -> io::Result<PathBuf> {
    let stored = crate::portable::translate(config, path.to_str().ok_or_else(invalid)?, true);
    Ok(PathBuf::from(stored))
}

/// 同步转换旧记录的实例 ID、资源路径及以路径为键的文件名。
/// 先发布新记录，再移除便携副本中的旧记录。中断重试时只接受相同内容。
pub(crate) fn migrate(config: &Path) -> io::Result<()> {
    let dir = match directory(config) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() || entry.path().extension() != Some(OsStr::new("json")) {
            continue;
        }
        let file = existing_child(&dir, &entry.file_name())?;
        if file.metadata()?.len() > 1024 * 1024 {
            continue;
        }
        let bytes = fs::read(&file)?;
        let Ok(record) = serde_json::from_slice::<Installed>(&bytes) else {
            continue;
        };
        if record.schema_version != 1 || entry.file_name() != OsStr::new(&record_name(&record.path))
        {
            continue;
        }
        let path = stored_path(config, &record.path)?;
        let id = crate::portable::translate(config, &record.instance_id, true);
        if record.path == path && record.instance_id == id {
            continue;
        }
        let mut doc: serde_json::Value = serde_json::from_slice(&bytes)?;
        doc["instanceId"] = id.into();
        doc["path"] = serde_json::to_value(&path)?;
        let target = dir.join(record_name(&path));
        let mut tmp = NamedTempFile::new_in(&dir)?;
        serde_json::to_writer_pretty(&mut tmp, &doc)?;
        tmp.as_file().sync_all()?;
        if target == file {
            tmp.persist(&file)?;
            continue;
        }
        match tmp.persist_noclobber(&target) {
            Ok(_) => {}
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => {
                let dest = existing_child(&dir, target.file_name().ok_or_else(invalid)?)?;
                if dest.metadata()?.len() > 1024 * 1024
                    || serde_json::from_reader::<_, serde_json::Value>(fs::File::open(dest)?)?
                        != doc
                {
                    return Err(io::Error::other("资源安装记录冲突，已保留两份记录"));
                }
            }
            Err(e) => return Err(e.error),
        }
        fs::remove_file(&file)?;
    }
    Ok(())
}

pub(super) fn location(config: &Path, path: &Path) -> io::Result<PathBuf> {
    let dir = directory(config)?;
    let old = dir.join(record_name(path));
    if old.try_exists()? {
        return Ok(old);
    }
    let stored = stored_path(config, path)?;
    Ok(dir.join(record_name(&stored)))
}

pub(super) fn read(path: &Path) -> io::Result<Installed> {
    let file = existing_child(
        path.parent().ok_or_else(invalid)?,
        path.file_name().ok_or_else(invalid)?,
    )?;
    if !file.is_file() || file.metadata()?.len() > 1024 * 1024 {
        return Err(invalid());
    }
    let mut record: Installed = serde_json::from_reader(fs::File::open(file)?)?;
    if let Some(root) = path.ancestors().nth(3).filter(|_| {
        path.parent()
            .is_some_and(|p| p.ends_with("MCUGL/data/content-installs"))
    }) {
        let config = root.join("config");
        record.instance_id = crate::portable::translate(&config, &record.instance_id, false);
        if record.path.is_relative() {
            // 保留规范化根路径的 Windows 长路径前缀，与 existing_child 的结果一致。
            let relative = record.path.strip_prefix(".").map_err(|_| invalid())?;
            if !crate::portable::game_relative(relative) {
                return Err(invalid());
            }
            record.path = root.parent().ok_or_else(invalid)?.join(relative);
        }
    }
    Ok(record)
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
            && location(config, &record.path).is_ok_and(|p| p == file.path())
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
    match fs::create_dir(crate::portable::area(config, "data").join(DIR)) {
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
        "instanceId":crate::portable::translate(config,instance,true),
        "path":stored_path(config,path)?,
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

#[test]
fn portable_receipt_matches_canonical_instance_after_move() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let old = temp.path().join("old");
    let new = temp.path().join("new");
    fs::create_dir(&old)?;
    let config = crate::portable::prepare(&old, &[])?;
    ensure_directory(&config)?;
    let home = old.canonicalize()?;
    let game = home.join(".minecraft/versions/test");
    let path = game.join("mods/example.jar");
    let id = format!("local:{}", game.display());
    let data = serde_json::json!({"schemaVersion":1,"instanceId":crate::portable::translate(&config,&id,true),"path":stored_path(&config,&path)?,"category":"mod","projectId":"test","versionId":"1","name":"test","filename":"example.jar","size":3,"sha1":"a"});
    fs::write(location(&config, &path)?, serde_json::to_vec(&data)?)?;
    fs::rename(old, &new)?;
    let config = crate::portable::prepare(&new, &[])?;
    let game = new.canonicalize()?.join(".minecraft/versions/test");
    let items = list(&config, &format!("local:{}", game.display()))?;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].path, game.join("mods/example.jar"));
    Ok(())
}

#[test]
fn legacy_receipt_follows_moved_instance() -> io::Result<()> {
    check_receipt_move(".minecraft", false)?;
    check_receipt_move("共享 游戏", true)
}

#[cfg(test)]
fn check_receipt_move(folder: &str, shared: bool) -> io::Result<()> {
    let resource = |game: &Path| {
        let root = if shared {
            game.parent().unwrap().parent().unwrap()
        } else {
            game
        };
        root.join("mods").join("example.jar")
    };
    let t = tempfile::tempdir()?;
    let home = t.path().join("app");
    let old = t.path().join("legacy");
    let new = t.path().join("moved");
    fs::create_dir_all(home.join(folder).join("versions/test"))?;
    let game = home.join(folder).join("versions/test").canonicalize()?;
    let path = resource(&game);
    let id = format!("local:{}", game.display());
    crate::launcher_config::LauncherConfig::load_or_create(&old, || Ok(home.join(folder)))?;
    ensure_directory(&old)?;
    let data = serde_json::json!({"schemaVersion":1,"instanceId":id,"path":path,"category":"mod","projectId":"test","versionId":"1","name":"test","filename":"example.jar","size":3,"sha1":"a","channel":"release"});
    let original = location(&old, &path)?;
    fs::write(&original, serde_json::to_vec(&data)?)?;
    let dir = crate::portable::prepare(&home, &[old])?;
    assert_eq!(list(&dir, &id)?.len(), 1);
    // 模拟新记录已落盘、旧副本尚未移除时中断。
    let stale = directory(&dir)?.join(record_name(&path));
    fs::copy(&original, &stale)?;
    migrate(&dir)?;
    assert!(!stale.exists());
    migrate(&dir)?;
    assert_eq!(list(&dir, &id)?.len(), 1);
    fs::rename(&home, &new)?;
    let dir = crate::portable::prepare(&new, &[])?;
    let game = new.join(folder).join("versions/test").canonicalize()?;
    let items = list(&dir, &format!("local:{}", game.display()))?;
    assert_eq!(items.len(), 1);
    let file = resource(&game);
    assert_eq!(items[0].path, file);
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(location(&dir, &file)?)?)?;
    assert_eq!(saved["channel"], "release");
    assert_eq!(fs::read(original)?, serde_json::to_vec(&data)?);
    Ok(())
}

#[test]
fn conflicting_portable_receipt_preserves_both_versions() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let config = crate::portable::prepare(home.path(), &[])?;
    ensure_directory(&config)?;
    let game = home.path().join(".minecraft/versions/test");
    let path = game.join("mods/example.jar");
    let target = location(&config, &path)?;
    let original = directory(&config)?.join(record_name(&path));
    let data = serde_json::json!({"schemaVersion":1,"instanceId":format!("local:{}",game.display()),"path":path,"category":"mod","projectId":"test","versionId":"1","name":"test","filename":"example.jar","size":3,"sha1":"a"});
    let bytes = serde_json::to_vec(&data)?;
    fs::write(&original, &bytes)?;
    fs::write(&target, b"{}")?;
    assert!(migrate(&config).is_err());
    assert_eq!(fs::read(original)?, bytes);
    assert_eq!(fs::read(target)?, b"{}");
    Ok(())
}
