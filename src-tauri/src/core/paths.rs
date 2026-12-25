//! Portable validation for filesystem entries.

use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
};

// 同一文件重命名后，卷号、文件编号及创建时间保持不变；校验缓存还需比较写入和变更时间。
#[cfg(windows)]
pub(crate) fn file_identity(file: &File, size: u64) -> Option<[u64; 5]> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandle,
        GetFileInformationByHandleEx,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let mut basic = FILE_BASIC_INFO::default();
    let handle = file.as_raw_handle();
    // SAFETY: 文件在两次查询期间保持打开，缓冲区类型和长度与信息类别一致。
    let ok = unsafe {
        GetFileInformationByHandle(handle, &mut info) != 0
            && GetFileInformationByHandleEx(
                handle,
                FileBasicInfo,
                (&mut basic as *mut FILE_BASIC_INFO).cast(),
                size_of::<FILE_BASIC_INFO>() as u32,
            ) != 0
    };
    let pair = |hi: u32, lo: u32| (u64::from(hi) << 32) | u64::from(lo);
    let id = pair(info.nFileIndexHigh, info.nFileIndexLow);
    if !ok
        || id == 0
        || basic.ChangeTime <= 0
        || pair(info.nFileSizeHigh, info.nFileSizeLow) != size
    {
        return None;
    }
    Some([
        info.dwVolumeSerialNumber.into(),
        id,
        basic.CreationTime as u64,
        basic.LastWriteTime as u64,
        basic.ChangeTime as u64,
    ])
}

#[cfg(unix)]
pub(crate) fn file_identity(file: &File, size: u64) -> Option<[u64; 5]> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata().ok()?;
    (m.is_file() && m.len() == size && m.ino() != 0).then_some([
        m.dev(),
        m.ino(),
        m.mtime() as u64,
        m.ctime() as u64,
        ((m.mtime_nsec() as u64) << 32) | m.ctime_nsec() as u64,
    ])
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn file_identity(_: &File, _: u64) -> Option<[u64; 5]> {
    None
}

pub(crate) fn validate_filename(name: &OsStr) -> io::Result<()> {
    let text = name.to_string_lossy();
    let stem = text.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_ascii_uppercase();
    let device = matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        upper.strip_prefix(*prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if !matches!(Path::new(name).components().next(), Some(Component::Normal(part)) if part == name)
        || text.ends_with([' ', '.'])
        || text
            .chars()
            .any(|ch| ch.is_control() || "<>:\"/\\|?*".contains(ch))
        || device
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "不安全的文件名。",
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub(super) fn is_link(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(target_os = "windows"))]
pub(super) fn is_link(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

/// Resolve one existing entry without following links outside its directory.
pub(crate) fn existing_child(parent: &Path, name: &OsStr) -> io::Result<PathBuf> {
    validate_filename(name)?;
    let child = parent.join(name);
    let metadata = fs::symlink_metadata(&child)?;
    if is_link(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "不允许使用符号链接。",
        ));
    }
    let resolved = child.canonicalize()?;
    if resolved.parent() != Some(parent) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "路径越出目标目录或使用了符号链接。",
        ));
    }
    Ok(resolved)
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) fn same_filename(left: &OsStr, right: &OsStr) -> bool {
    match (left.to_str(), right.to_str()) {
        (Some(left), Some(right)) => left.to_lowercase() == right.to_lowercase(),
        _ => left.eq_ignore_ascii_case(right),
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub(crate) fn same_filename(left: &OsStr, right: &OsStr) -> bool {
    left == right
}

pub(crate) fn check_available(parent: &Path, name: &OsStr) -> io::Result<PathBuf> {
    validate_filename(name)?;
    let destination = parent.join(name);
    match fs::symlink_metadata(&destination) {
        Ok(_) => return Err(conflict()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    for entry in fs::read_dir(parent)? {
        if same_filename(&entry?.file_name(), name) {
            return Err(conflict());
        }
    }
    Ok(destination)
}

fn conflict() -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, "目标目录已有同名文件。")
}

pub(crate) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    #[cfg(windows)]
    {
        use std::path::Prefix;

        if let Some(Component::Prefix(prefix)) = path.components().next() {
            match prefix.kind() {
                Prefix::VerbatimUNC(..) => {
                    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
                        return format!(r"\\{rest}");
                    }
                }
                Prefix::VerbatimDisk(_) => {
                    if let Some(rest) = text.strip_prefix(r"\\?\") {
                        return rest.to_owned();
                    }
                }
                _ => {}
            }
        }
    }
    text.into_owned()
}

#[cfg(target_os = "linux")]
pub(crate) fn rename_noclobber(source: &Path, target: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};

    let source_c = CString::new(source.as_os_str().as_bytes())?;
    let target_c = CString::new(target.as_os_str().as_bytes())?;
    // Both C strings live through the syscall and contain no interior NUL.
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD as libc::c_long,
            source_c.as_ptr(),
            libc::AT_FDCWD as libc::c_long,
            target_c.as_ptr(),
            libc::RENAME_NOREPLACE as libc::c_long,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ENOSYS | libc::EINVAL | libc::EOPNOTSUPP) => {
            rename_noclobber_unix_fallback(source, target)
        }
        _ => Err(error),
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn rename_noclobber(source: &Path, target: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};

    let source_c = CString::new(source.as_os_str().as_bytes())?;
    let target_c = CString::new(target.as_os_str().as_bytes())?;
    // Both C strings live through the syscall and contain no interior NUL.
    let result =
        unsafe { libc::renamex_np(source_c.as_ptr(), target_c.as_ptr(), libc::RENAME_EXCL) };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ENOTSUP | libc::EINVAL) => rename_noclobber_unix_fallback(source, target),
        _ => Err(error),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_noclobber_unix_fallback(source: &Path, target: &Path) -> io::Result<()> {
    match fs::symlink_metadata(target) {
        Ok(_) => return Err(conflict()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if fs::symlink_metadata(source)?.is_dir() {
        return fs::rename(source, target);
    }
    match fs::hard_link(source, target) {
        Ok(()) => {
            if let Err(error) = fs::remove_file(source) {
                let _ = fs::remove_file(target);
                return Err(error);
            }
            Ok(())
        }
        Err(error)
            if error.kind() == io::ErrorKind::Unsupported
                || matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EPERM)) =>
        {
            fs::rename(source, target)
        }
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn rename_noclobber(source: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    let source: Vec<_> = source.as_os_str().encode_wide().chain([0]).collect();
    let target: Vec<_> = target.as_os_str().encode_wide().chain([0]).collect();
    // Paths are validated and both UTF-16 strings are NUL-terminated.
    let result = unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 0) };
    if result != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub(crate) fn rename_noclobber(source: &Path, target: &Path) -> io::Result<()> {
    fs::hard_link(source, target)?;
    if let Err(error) = fs::remove_file(source) {
        fs::remove_file(target)?;
        return Err(error);
    }
    Ok(())
}
