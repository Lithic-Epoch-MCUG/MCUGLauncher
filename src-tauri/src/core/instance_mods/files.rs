use std::{
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
};

use tempfile::NamedTempFile;

use crate::core::{
    file_download::{DownloadClient, FileIntegrity, stage_file},
    mod_sources::ContentKind,
    paths::{check_available, existing_child, rename_noclobber, same_filename, validate_filename},
};

use super::{
    content_dir, optional_mods_dir,
    scan::{enabled, id, other_name},
};

pub(crate) fn install_destination(root: &Path, name: &OsStr) -> io::Result<PathBuf> {
    content_destination(root, name, ContentKind::Mod)
}

pub(crate) fn content_destination(
    root: &Path,
    name: &OsStr,
    kind: ContentKind,
) -> io::Result<PathBuf> {
    validate_install_name(name, kind)?;
    check_available(&content_dir(root, kind, true)?, name)
}

pub(crate) fn datapack_destination(root: &Path, world: &str, name: &OsStr) -> io::Result<PathBuf> {
    validate_install_name(name, ContentKind::Datapack)?;
    let dir = crate::core::saves::world_datapacks_dir(root, world, true)?;
    check_available(&dir, name)
}

pub(crate) fn datapack_recovery_destination(
    root: &Path,
    world: &str,
    name: &OsStr,
    saved: &Path,
) -> io::Result<(PathBuf, bool)> {
    validate_install_name(name, ContentKind::Datapack)?;
    let changed = || io::Error::new(io::ErrorKind::AlreadyExists, "数据包目标路径已变更。");
    let directory = match crate::core::saves::world_datapacks_dir(root, world, false) {
        Ok(directory) => directory,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let dir = crate::core::saves::world_datapacks_dir(root, world, true)?;
            if saved.as_os_str() != dir.join(name).as_os_str() {
                return Err(changed());
            }
            dir
        }
        Err(error) => return Err(error),
    };
    let target = directory.join(name);
    if target.as_os_str() != saved.as_os_str() {
        return Err(changed());
    }
    match check_available(&directory, name) {
        Ok(_) => return Ok((target, false)),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let mut exact = false;
    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        let actual = entry.file_name();
        if same_filename(&actual, name) {
            if actual.as_os_str() != name || !entry.file_type()?.is_file() {
                return Err(changed());
            }
            exact = true;
        }
    }
    if !exact {
        return Err(changed());
    }
    let existing = existing_child(&directory, name)?;
    if existing.as_os_str() != target.as_os_str() || !fs::metadata(&existing)?.is_file() {
        return Err(changed());
    }
    Ok((existing, true))
}

pub(crate) fn stage_datapack(
    root: &Path,
    world: &str,
    client: &DownloadClient,
    url: &str,
    integrity: &FileIntegrity<'_>,
) -> io::Result<NamedTempFile> {
    let dir = crate::core::saves::world_datapacks_dir(root, world, false)?;
    stage_file(client, url, &dir, integrity)
}

pub(crate) fn publish_datapack(
    root: &Path,
    world: &str,
    destination: &Path,
    staged: NamedTempFile,
) -> io::Result<()> {
    let directory = crate::core::saves::world_datapacks_dir(root, world, false)?;
    if destination.parent() != Some(directory.as_path()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "数据包目录已变更。",
        ));
    }
    let destination = check_available(
        &directory,
        destination.file_name().expect("validated destination"),
    )?;
    staged
        .persist_noclobber(destination)
        .map_err(|failure| failure.error)?;
    Ok(())
}

/// Allow adoption only for a saved target in the current canonical content directory.
/// Enumerating the actual spelling avoids treating a case-only alias as the saved file.
pub(crate) fn recovery_destination(
    root: &Path,
    name: &OsStr,
    kind: ContentKind,
    saved: &Path,
) -> io::Result<(PathBuf, bool)> {
    validate_install_name(name, kind)?;
    let changed = || io::Error::new(io::ErrorKind::AlreadyExists, "资源目标路径已变更。");
    let directory = match content_dir(root, kind, false) {
        Ok(directory) => directory,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let folder = kind.folder().expect("validated install kind");
            if saved.as_os_str() != root.join(folder).join(name).as_os_str() {
                return Err(changed());
            }
            content_dir(root, kind, true)?
        }
        Err(error) => return Err(error),
    };
    let target = directory.join(name);
    if target.as_os_str() != saved.as_os_str() {
        return Err(changed());
    }

    match check_available(&directory, name) {
        Ok(_) => return Ok((target, false)),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }

    let mut exact = false;
    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        let actual = entry.file_name();
        if same_filename(&actual, name) {
            if actual.as_os_str() != name || !entry.file_type()?.is_file() {
                return Err(changed());
            }
            exact = true;
        }
    }
    if !exact {
        return Err(changed());
    }
    let existing = existing_child(&directory, name)?;
    if existing.as_os_str() != target.as_os_str() || !fs::metadata(&existing)?.is_file() {
        return Err(changed());
    }
    Ok((existing, true))
}

fn validate_install_name(name: &OsStr, kind: ContentKind) -> io::Result<()> {
    validate_filename(name)?;
    let valid = match kind {
        ContentKind::Mod => enabled(name) == Some(true),
        ContentKind::Shader | ContentKind::Resourcepack | ContentKind::Datapack => Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip")),
        _ => false,
    };
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "文件类型或目标分类不支持实例安装。",
        ));
    }
    Ok(())
}

pub(crate) fn stage_install(
    root: &Path,
    kind: ContentKind,
    client: &DownloadClient,
    url: &str,
    integrity: &FileIntegrity<'_>,
) -> io::Result<NamedTempFile> {
    stage_file(client, url, &content_dir(root, kind, false)?, integrity)
}

pub(crate) fn publish(
    root: &Path,
    kind: ContentKind,
    destination: &Path,
    staged: NamedTempFile,
) -> io::Result<()> {
    let directory = content_dir(root, kind, false)?;
    if destination.parent() != Some(directory.as_path()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "资源目录已变更。",
        ));
    }
    let destination = check_available(
        &directory,
        destination.file_name().expect("validated destination"),
    )?;
    staged
        .persist_noclobber(destination)
        .map_err(|failure| failure.error)?;
    Ok(())
}

pub(crate) fn toggle(root: &Path, mod_id: &str, desired: bool) -> io::Result<(String, bool)> {
    let (directory, name, current) = locate(root, mod_id, Some(desired))?;
    if current == desired {
        existing_child(&directory, &name)?;
        return Ok((id(&name), false));
    }

    let source = existing_child(&directory, &name)?;
    let target_name = other_name(&name, current);
    let target = check_available(&directory, &target_name)?;
    rename_noclobber(&source, &target)?;
    Ok((id(&target_name), true))
}

pub(crate) fn delete(root: &Path, mod_id: &str) -> io::Result<()> {
    let (directory, name, _) = locate(root, mod_id, None)?;
    fs::remove_file(existing_child(&directory, &name)?)
}

fn locate(
    root: &Path,
    mod_id: &str,
    desired: Option<bool>,
) -> io::Result<(PathBuf, OsString, bool)> {
    if !mod_id
        .strip_prefix("mod-")
        .is_some_and(|hash| hash.len() == 40 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "无效的模组 ID。",
        ));
    }
    let Some(directory) = optional_mods_dir(root)? else {
        return Err(missing());
    };
    let mut already_toggled = None;
    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(current) = enabled(&name) else {
            continue;
        };
        if id(&name) == mod_id {
            validate_filename(&name)?;
            if !entry.file_type()?.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "模组必须是普通文件。",
                ));
            }
            return Ok((directory, name, current));
        }
        if desired == Some(current)
            && id(&other_name(&name, current)) == mod_id
            && entry.file_type()?.is_file()
        {
            already_toggled = Some((name, current));
        }
    }
    already_toggled
        .map(|(name, current)| (directory, name, current))
        .ok_or_else(missing)
}

fn missing() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "模组不存在。")
}
