//! 启动时仅扫描程序目录的直接子目录。发现目录不等于导入或复制游戏文件。
use crate::{core::paths::is_link, launcher_config::LauncherConfig, portable};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

#[cfg(windows)]
mod volumes;
#[cfg(windows)]
pub(crate) use volumes::remember;

fn key(path: &Path) -> PathBuf {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    #[cfg(windows)]
    let path = PathBuf::from(crate::core::paths::display_path(&path).to_lowercase());
    path
}

impl LauncherConfig {
    pub(crate) fn matches_root(&self, path: &str) -> bool {
        #[cfg(windows)]
        if let Some(id) = self.volume_roots.get(path) {
            return volumes::identity(Path::new(path)) == Some(*id);
        }
        #[cfg(not(windows))]
        let _ = path;
        true
    }

    /// 缓存的实例 ID 只包含路径。执行文件操作时再次核对其所属磁盘。
    pub(crate) fn verify_game_path(&self, path: &Path) -> io::Result<()> {
        #[cfg(windows)]
        if !self.volume_roots.is_empty() {
            let clean = crate::core::paths::display_path(path).to_lowercase();
            for registered in self.volume_roots.keys() {
                let root = crate::core::paths::display_path(Path::new(registered)).to_lowercase();
                // 注册路径可能含 Windows 8.3 短文件名，实例 ID 则来自规范长路径。
                // 保留原始前缀检查，兼容设备断开后无法再规范化的情况。
                if (Path::new(&clean).starts_with(&root)
                    || key(path).starts_with(key(Path::new(registered))))
                    && !self.matches_root(registered)
                {
                    return Err(io::Error::other(
                        "原游戏盘已断开或目录身份已改变，请接回原游戏盘后重试。",
                    ));
                }
            }
        }
        #[cfg(not(windows))]
        let _ = path;
        Ok(())
    }

    pub(crate) fn verified_roots(&self) -> impl Iterator<Item = &String> {
        self.game_roots.iter().filter(|p| self.matches_root(p))
    }
}

fn usable(root: &Path) -> bool {
    root.is_absolute()
        && fs::read_dir(root).is_ok()
        && match fs::read_dir(root.join("versions")) {
            Ok(_) => true,
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        }
}

fn discover(home: &Path, official: Option<&Path>) -> io::Result<Vec<PathBuf>> {
    let local = home.join(".minecraft");
    let mut roots = Vec::new();
    for entry in fs::read_dir(home)?.flatten() {
        let path = entry.path();
        if entry.file_name().eq_ignore_ascii_case("MCUGL")
            || path.to_str().is_none()
            || !entry.metadata().is_ok_and(|m| m.is_dir() && !is_link(&m))
        {
            continue;
        }
        let versions = path.join("versions");
        if versions
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !is_link(&m))
            && fs::read_dir(versions).is_ok()
        {
            roots.push(path);
        }
    }
    roots.sort();
    if local
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && !is_link(&m))
        && !local.join("versions").try_exists()?
        && usable(&local)
    {
        roots.insert(0, local);
    } else if let Some(i) = roots
        .iter()
        .position(|p| p.file_name().is_some_and(|n| n == ".minecraft"))
    {
        roots[..=i].rotate_right(1);
    }
    if let Some(path) = official
        && path.join("versions").is_dir()
        && usable(path)
    {
        roots.push(path.to_owned());
    }
    Ok(roots)
}

fn create_local(home: &Path) -> io::Result<PathBuf> {
    let path = home.join(".minecraft");
    if path.symlink_metadata().is_ok_and(|m| is_link(&m))
        || path
            .join("versions")
            .symlink_metadata()
            .is_ok_and(|m| is_link(&m))
    {
        return Err(io::Error::other("默认游戏目录指向链接，请手动确认目录"));
    }
    fs::create_dir_all(path.join("versions"))?;
    Ok(path)
}

pub(crate) fn load(dir: &Path, official: Option<&Path>) -> io::Result<LauncherConfig> {
    let home = portable::base(dir)
        .parent()
        .ok_or_else(|| io::Error::other("无法定位游戏目录"))?;
    let found = discover(home, official)?;
    let mut config = LauncherConfig::load_or_create(dir, || match found.first() {
        Some(path) => Ok(path.clone()),
        None => create_local(home),
    })?;
    let before = config.game_roots.clone();
    #[cfg(windows)]
    let drives_changed = volumes::refresh(&mut config, home);
    #[cfg(not(windows))]
    let drives_changed = false;
    let mut seen = HashSet::new();
    config
        .game_roots
        .retain(|s| !s.is_empty() && seen.insert(key(Path::new(s))));
    seen.extend(config.hidden_roots.iter().map(|p| key(Path::new(p))));
    for path in &found {
        if seen.insert(key(path)) {
            let text = path.display().to_string();
            #[cfg(windows)]
            if !path.starts_with(home) {
                volumes::remember(&mut config, &text);
            }
            config.game_roots.push(text);
        }
    }
    if let Some((saved, id)) = &config.disconnected_root
        && config.matches_root(saved)
        && usable(Path::new(saved))
        && let Some(i) = config.game_roots.iter().position(|p| p == saved)
    {
        config.game_roots[..=i].rotate_right(1);
        config.selected_instance_id = id.clone();
        config.disconnected_root = None;
    }
    if !config.matches_root(config.root()) || !usable(Path::new(config.root())) {
        let previous = config.root().to_owned();
        let indices: std::collections::HashMap<_, _> = config
            .game_roots
            .iter()
            .enumerate()
            .filter(|(_, p)| config.matches_root(p))
            .map(|(i, p)| (key(Path::new(p)), i))
            .collect();
        let fallback = found
            .iter()
            .find_map(|p| indices.get(&key(p)).copied())
            .or_else(|| {
                config
                    .game_roots
                    .iter()
                    .position(|p| config.matches_root(p) && usable(Path::new(p)))
            });
        if let Some(i) = fallback {
            config.game_roots[..=i].rotate_right(1);
        } else if !config
            .hidden_roots
            .iter()
            .any(|p| key(Path::new(p)) == key(&home.join(".minecraft")))
        {
            let local = create_local(home)?;
            config.game_roots.insert(0, local.display().to_string());
        }
        if !previous.is_empty() && previous != config.root() {
            let id = config.selected_instance_id.take();
            config.disconnected_root.get_or_insert((previous, id));
        }
    }
    if !config.matches_root(config.root()) {
        return Err(io::Error::other(
            "游戏盘身份不匹配，且没有可用的备用游戏目录，请接回原游戏盘。",
        ));
    }
    if before != config.game_roots || drives_changed {
        config.save(dir)?;
    }
    Ok(config)
}

#[cfg(test)]
mod tests;
