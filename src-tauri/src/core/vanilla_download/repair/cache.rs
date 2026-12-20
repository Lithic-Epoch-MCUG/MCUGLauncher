//! 仅复用最近一次成功启动准备中验证过的大文件。缓存丢失或不可写不影响启动。
use crate::core::file_download::{FileIntegrity, verify_file, verify_open_file};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io,
    path::Path,
    sync::Mutex,
};

const NAME: &str = "verified-game-files-v1.json";
const MIN_SIZE: u64 = 64 * 1024;
const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Eq, PartialEq, Hash, Serialize, Deserialize)]
struct Entry {
    sha1: String,
    size: u64,
    identity: [u64; 5],
}

#[derive(Default)]
pub(super) struct VerifiedFiles {
    previous: HashSet<Entry>,
    current: Mutex<HashSet<Entry>>,
}

impl VerifiedFiles {
    pub(super) fn load(config: &Path) -> Self {
        let path = config.join(NAME);
        let previous = fs::metadata(&path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_BYTES)
            .and_then(|_| fs::read(&path).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self {
            previous,
            ..Self::default()
        }
    }

    pub(super) fn verify(&self, path: &Path, integrity: &FileIntegrity<'_>) -> io::Result<()> {
        let Some(size) = integrity.size.filter(|n| *n >= MIN_SIZE) else {
            return verify_file(path, integrity);
        };
        let mut file = File::open(path)?;
        let Some(before) = identity(&file, size) else {
            return verify_open_file(&mut file, integrity);
        };
        let entry = Entry {
            sha1: integrity.sha1.to_owned(),
            size,
            identity: before,
        };
        if !self.previous.contains(&entry) {
            verify_open_file(&mut file, integrity)?;
            // 同一打开句柄的内容在校验期间发生变化时，不记录这次结果。
            if identity(&file, size) != Some(before) {
                return Err(io::Error::other(format!(
                    "校验时文件发生变化：{}",
                    path.display()
                )));
            }
        }
        self.current.lock().unwrap().insert(entry);
        Ok(())
    }

    pub(super) fn save(self, config: &Path) {
        let entries = self.current.into_inner().unwrap();
        if entries == self.previous {
            return;
        }
        let Ok(data) = serde_json::to_vec(&entries) else {
            return;
        };
        if data.len() as u64 > MAX_BYTES {
            return;
        }
        if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(config) {
            use io::Write;
            if tmp.write_all(&data).is_ok() {
                let _ = tmp.persist(config.join(NAME));
            }
        }
    }
}

#[cfg(windows)]
fn identity(file: &File, size: u64) -> Option<[u64; 5]> {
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
fn identity(file: &File, size: u64) -> Option<[u64; 5]> {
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
fn identity(_: &File, _: u64) -> Option<[u64; 5]> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha1::{Digest, Sha1};
    use std::io::Write;

    #[test]
    fn persisted_results_require_same_checksum_and_unchanged_file() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let path = root.join("client.jar");
        let data = vec![42; MIN_SIZE as usize];
        fs::write(&path, &data)?;
        let hash = format!("{:x}", Sha1::digest(&data));
        let integrity = FileIntegrity {
            size: Some(MIN_SIZE),
            sha1: &hash,
        };
        let verified = VerifiedFiles::default();
        verified.verify(&path, &integrity)?;
        verified.save(root);
        let loaded = VerifiedFiles::load(root);
        if identity(&File::open(&path)?, MIN_SIZE).is_some() {
            assert_eq!(loaded.previous.len(), 1);
        }
        loaded.verify(&path, &integrity)?;
        let wrong = FileIntegrity {
            size: Some(MIN_SIZE),
            sha1: "0000000000000000000000000000000000000000",
        };
        assert_eq!(
            loaded.verify(&path, &wrong).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let original = fs::metadata(&path)?.modified()?;
        std::thread::sleep(std::time::Duration::from_millis(30));
        let mut file = fs::OpenOptions::new().write(true).open(&path)?;
        file.write_all(b"bad")?;
        file.set_modified(original)?;
        drop(file);
        assert_eq!(
            loaded.verify(&path, &integrity).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        fs::remove_file(&path)?;
        assert_eq!(
            loaded.verify(&path, &integrity).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        Ok(())
    }

    #[test]
    fn broken_cache_is_optional_and_small_files_are_not_cached() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join(NAME), b"{")?;
        let verified = VerifiedFiles::load(root);
        assert!(verified.previous.is_empty());
        let path = root.join("small");
        fs::write(&path, b"abc")?;
        let integrity = FileIntegrity {
            sha1: "a9993e364706816aba3e25717850c26c9cd0d89d",
            size: Some(3),
        };
        verified.verify(&path, &integrity)?;
        assert!(verified.current.lock().unwrap().is_empty());
        fs::write(&path, b"bad")?;
        assert_eq!(
            verified.verify(&path, &integrity).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        Ok(())
    }
}
