//! Instance mod storage shared by management and downloads.

pub(crate) mod dependencies;
mod files;
mod metadata;
mod scan;
pub(crate) use scan::{MODRINTH_VERSION_FILES_URL, enabled, sha1_file_hex};

pub(crate) use files::{
    content_destination, datapack_destination, datapack_recovery_destination, delete,
    install_destination, publish, publish_datapack, recovery_destination, stage_datapack,
    stage_install, toggle,
};
#[cfg(test)]
pub(crate) use scan::scan;
pub(crate) use scan::{ModMetadataPatch, PendingModLookup, resolve_pending_in_batches, scan_fast};

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use crate::core::{game_launch::is_isolated_instance, paths::existing_child};

pub(crate) fn game_dir(instance: &Path) -> io::Result<PathBuf> {
    let versions = instance
        .parent()
        .filter(|path| path.file_name() == Some(OsStr::new("versions")));
    let root = versions
        .and_then(Path::parent)
        .filter(|_| instance.is_absolute())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "实例路径必须位于 versions 目录下。",
            )
        })?;
    let root = root.canonicalize()?;
    let versions = existing_child(&root, OsStr::new("versions"))?;
    let instance = existing_child(
        &versions,
        instance
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "实例路径缺少版本目录。"))?,
    )?;
    if !instance.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "实例路径不是目录。",
        ));
    }
    if is_isolated_instance(&instance) {
        return Ok(instance);
    }
    Ok(root)
}

fn mods_dir(root: &Path, create: bool) -> io::Result<PathBuf> {
    content_dir(root, crate::core::mod_sources::ContentKind::Mod, create)
}

fn content_dir(
    root: &Path,
    kind: crate::core::mod_sources::ContentKind,
    create: bool,
) -> io::Result<PathBuf> {
    let name = OsStr::new(kind.folder().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "该分类仅支持下载到本地目录。")
    })?);
    if create {
        match fs::create_dir(root.join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    let directory = existing_child(root, name)?;
    if !directory.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "资源路径不是目录。",
        ));
    }
    Ok(directory)
}

pub(crate) fn optional_mods_dir(root: &Path) -> io::Result<Option<PathBuf>> {
    match mods_dir(root, false) {
        Ok(directory) => Ok(Some(directory)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests;
