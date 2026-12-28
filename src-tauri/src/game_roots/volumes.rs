//! 独立游戏盘换盘符时，仅接受卷号、目录文件编号和创建时间均匹配的唯一目录。
use super::*;
use std::os::windows::fs::OpenOptionsExt;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, GetDriveTypeW, GetLogicalDrives,
};

pub(super) fn identity(path: &Path) -> Option<[u64; 3]> {
    if !path.is_dir() || is_link(&path.symlink_metadata().ok()?) {
        return None;
    }
    let f = fs::File::options()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .ok()?;
    let [volume, id, created, ..] = crate::core::paths::file_identity(&f, 0)?;
    Some([volume, id, created])
}

fn suffix(path: &str) -> Option<&str> {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    if !path.as_bytes().first()?.is_ascii_alphabetic()
        || !path.get(1..3).is_some_and(|s| s == ":\\" || s == ":/")
    {
        return None;
    }
    Some(&path[1..])
}

pub(crate) fn remember(config: &mut LauncherConfig, path: &str) {
    if !config.volume_roots.contains_key(path)
        && suffix(path).is_some()
        && let Some(id) = identity(Path::new(path))
    {
        config.volume_roots.insert(path.into(), id);
    }
}

fn find(suffix: &str, id: [u64; 3]) -> Option<String> {
    // SAFETY: GetLogicalDrives 无参数；盘符字符串以 NUL 结尾且在调用期间有效。
    let mask = unsafe { GetLogicalDrives() };
    let mut matches = (b'A'..=b'Z').filter_map(|letter| {
        if mask & (1 << (letter - b'A')) == 0 {
            return None;
        }
        let root = [letter as u16, 58, 92, 0];
        // SAFETY: root 是上面构造的有效 UTF-16 根目录。
        if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3) {
            return None;
        }
        let candidate = format!("{}{suffix}", char::from(letter));
        if identity(Path::new(&candidate)) != Some(id) {
            return None;
        }
        Some(crate::core::paths::display_path(
            &Path::new(&candidate).canonicalize().ok()?,
        ))
    });
    let result = matches.next()?;
    matches.next().is_none().then_some(result)
}

fn relocate(id: &mut Option<String>, old: &str, new: &str) {
    if let Some(value) = id
        && let Some(raw) = value.strip_prefix("local:")
    {
        let clean = crate::core::paths::display_path(Path::new(raw));
        let old = crate::core::paths::display_path(Path::new(old));
        let mut parts = Path::new(&clean).components();
        if Path::new(&old).components().all(|part| {
            parts
                .next()
                .is_some_and(|p| crate::core::paths::same_filename(part.as_os_str(), p.as_os_str()))
        }) && parts.as_path().starts_with("versions")
            && let Ok(base) = Path::new(new).canonicalize()
        {
            *value = format!("local:{}", base.join(parts.as_path()).display());
        }
    }
}

pub(super) fn refresh(config: &mut LauncherConfig, home: &Path) -> bool {
    let before = std::mem::take(&mut config.volume_roots);
    for (i, root) in config.game_roots.iter_mut().enumerate() {
        let Some(tail) = suffix(root) else { continue };
        let path = Path::new(root);
        if let Some(&id) = before.get(root) {
            if identity(path) != Some(id)
                && let Some(next) = find(tail, id)
                && before.get(&next).is_none_or(|other| *other == id)
            {
                if i == 0 {
                    relocate(&mut config.selected_instance_id, root, &next);
                }
                if let Some((saved, selection)) = &mut config.disconnected_root
                    && saved == root
                {
                    relocate(selection, root, &next);
                    *saved = next.clone();
                }
                *root = next;
            }
            config.volume_roots.insert(root.clone(), id);
        } else if !path.starts_with(home)
            && let Some(id) = identity(path)
        {
            config.volume_roots.insert(root.clone(), id);
        }
    }
    before != config.volume_roots
}

#[test]
fn missing_drive_matches_only_the_same_directory() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().display().to_string();
    let Some(tail) = suffix(&path) else {
        return Ok(());
    };
    let mut id = identity(temp.path()).expect("目录标识");
    assert_eq!(
        find(tail, id),
        Some(crate::core::paths::display_path(
            &temp.path().canonicalize()?
        ))
    );
    id[1] ^= 1;
    assert!(find(tail, id).is_none());
    Ok(())
}

#[test]
fn original_identity_follows_new_drive_and_updates_selection() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let home = tempfile::tempdir()?;
    let path = temp.path().display().to_string();
    let Some(tail) = suffix(&path) else {
        return Ok(());
    };
    let original = format!("{}{tail}", if path.starts_with('Z') { 'Y' } else { 'Z' });
    let id = identity(temp.path()).expect("目录标识");
    let mut config = LauncherConfig::default();
    config.select_root(original.clone());
    config.volume_roots.insert(original.clone(), id);
    config.selected_instance_id =
        Some(format!("local:{}\\versions\\demo", original.to_uppercase()));
    assert!(refresh(&mut config, home.path()));
    let path = crate::core::paths::display_path(&temp.path().canonicalize()?);
    assert_eq!(config.root(), path);
    assert_eq!(config.volume_roots.get(&path), Some(&id));
    assert_eq!(
        config.selected_instance_id,
        Some(
            format!(
                "local:{}",
                temp.path().canonicalize()?.join("versions/demo").display()
            )
            .replace('/', "\\")
        )
    );
    Ok(())
}
