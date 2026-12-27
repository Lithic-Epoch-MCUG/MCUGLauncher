//! 在下载和启动前检查运行环境。资源紧张时提示用户，不擅自改写设置。
use super::game_launch::SystemMemory;
use std::{io, path::Path};

#[cfg(windows)]
fn free_space(root: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
    let mut bytes = 0;
    // SAFETY: 路径以 NUL 结束，输出指针在调用期间有效。
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut bytes,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(bytes)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn free_space(root: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(root.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: statvfs 成功返回后才读取输出结构。
    let stat = unsafe {
        if libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
            return None;
        }
        stat.assume_init()
    };
    u64::try_from(u128::from(stat.f_bavail) * u128::from(stat.f_frsize)).ok()
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn free_space(_: &Path) -> Option<u64> {
    None
}

pub(crate) fn check(
    root: &Path,
    instance: &Path,
    java: u32,
    required: u32,
    heap: u32,
    memory: Option<SystemMemory>,
) -> io::Result<Vec<String>> {
    if java < required {
        return Err(io::Error::other(format!(
            "当前 Java {java} 低于游戏要求的 Java {required}。"
        )));
    }
    for dir in [root, instance] {
        tempfile::Builder::new()
            .prefix(".mcugl-write-")
            .tempfile_in(dir)
            .map_err(|err| {
                io::Error::new(
                    err.kind(),
                    format!("无法写入游戏目录 {}：{err}", dir.display()),
                )
            })?;
    }
    Ok(warnings(free_space(root), heap, memory))
}

fn warnings(bytes: Option<u64>, heap: u32, memory: Option<SystemMemory>) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(free) = bytes.map(|n| n / 1024 / 1024).filter(|n| *n < 1024) {
        notes.push(format!(
            "游戏所在磁盘仅剩 {free} MiB，补全文件或保存世界前请清理空间。"
        ));
    }
    if let Some(mem) = memory
        && u64::from(heap) > mem.available_mb
    {
        notes.push(format!(
            "Java 最大堆为 {heap} MiB，当前可用内存仅 {} MiB，建议关闭其他程序或减少内存分配。",
            mem.available_mb
        ));
    }
    notes
}

#[test]
fn constrained_resources_warn_and_missing_directory_fails() {
    let mem = SystemMemory {
        total_mb: 4096,
        available_mb: 500,
    };
    assert_eq!(warnings(Some(1024), 2048, Some(mem)).len(), 2);
    assert!(warnings(None, 2048, None).is_empty());
    let temp = tempfile::tempdir().unwrap();
    assert!(check(temp.path(), temp.path(), 17, 21, 1024, None).is_err());
    assert!(
        check(
            temp.path(),
            &temp.path().join("missing"),
            21,
            21,
            1024,
            None
        )
        .is_err()
    );
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
}
