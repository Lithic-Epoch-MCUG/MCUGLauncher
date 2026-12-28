//! 便携目录布局。旧版文件只读导入，成功后不再扫描旧目录。
use crate::{core::paths::is_link, launcher_config};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

const AREAS: [&str; 8] = [
    "config", "data", "cache", "runtime", "plugins", "backups", "logs", "tasks",
];
const READY: &str = ".portable-v1";

pub(crate) fn base(config: &Path) -> &Path {
    if config.ends_with("MCUGL/config") {
        config.parent().unwrap()
    } else {
        config
    }
}

pub(crate) fn area(config: &Path, name: &str) -> PathBuf {
    let root = base(config);
    if root == config {
        config.to_owned()
    } else {
        root.join(name)
    }
}

/// Windows 规范路径可能展开短文件名、盘符或目录大小写。
/// 仅替换已确认指向程序目录的前缀，保留后续相对路径的原始大小写。
fn relative_to_home<'a>(path: &'a Path, home: &Path) -> Option<&'a Path> {
    if let Ok(rel) = path.strip_prefix(home) {
        return Some(rel);
    }
    #[cfg(windows)]
    if path.is_absolute() {
        let resolved = home.canonicalize().ok()?;
        let clean = crate::core::java_runtime::strip_verbatim_prefix(&resolved);
        if let Ok(rel) = path.strip_prefix(&clean) {
            return Some(rel);
        }
        let mut parts = path.components();
        for _ in home.components() {
            parts.next()?;
        }
        let ancestor = path.ancestors().nth(parts.clone().count())?;
        if ancestor.canonicalize().ok()? == resolved {
            return Some(parts.as_path());
        }
    }
    None
}

// 只转换程序管理的子树，绝不改变外置目录或 PATH 上的 java 命令。
pub(crate) fn translate(config: &Path, value: &str, encode: bool) -> String {
    let root = base(config);
    if root == config {
        return value.into();
    }
    let Some(home) = root.parent() else {
        return value.into();
    };
    let prefix = if value.starts_with("local:") {
        "local:"
    } else {
        ""
    };
    let path = Path::new(&value[prefix.len()..]);
    let cleaned = crate::core::java_runtime::strip_verbatim_prefix(path);
    let clean_home = crate::core::java_runtime::strip_verbatim_prefix(home);
    let home = clean_home.as_path();
    let path = cleaned.as_path();
    let rel = if encode {
        relative_to_home(path, home)
    } else {
        path.strip_prefix(".").ok()
    };
    let Some(rel) = rel else {
        return value.into();
    };
    if !(game_relative(rel) || rel.starts_with("MCUGL/runtime") || rel.starts_with("MCUGL/data"))
        || !rel.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return value.into();
    }
    let canonical;
    let home = if !encode && prefix == "local:" {
        canonical = home.canonicalize().unwrap_or_else(|_| home.to_owned());
        canonical.as_path()
    } else {
        home
    };
    let to = if encode { Path::new(".") } else { home };
    format!("{prefix}{}", to.join(rel).display())
}

/// 允许程序旁的游戏根、独立版本及共享资源目录，不接受上级目录和启动器内部目录。
pub(crate) fn game_relative(rel: &Path) -> bool {
    let mut parts = rel.components();
    let Some(Component::Normal(name)) = parts.next() else {
        return false;
    };
    if name.eq_ignore_ascii_case("MCUGL")
        || !rel.components().all(|p| matches!(p, Component::Normal(_)))
    {
        return false;
    }
    name == ".minecraft"
        || parts.next().is_none_or(|v| {
            matches!(
                v.as_os_str().to_str(),
                Some("versions" | "mods" | "resourcepacks" | "shaderpacks" | "saves")
            )
        })
}

fn checked_dir(dir: &Path) -> io::Result<()> {
    if !dir.try_exists()? {
        fs::create_dir(dir)?;
    }
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir() || is_link(&meta) {
        return Err(io::Error::other(format!("目录不可用：{}", dir.display())));
    }
    Ok(())
}

fn copy_tree(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = match src.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    if is_link(&meta) {
        return Err(io::Error::other(format!("迁移遇到链接：{}", src.display())));
    }
    if meta.is_dir() {
        checked_dir(dst)?;
        for item in fs::read_dir(src)? {
            let entry = item?;
            copy_tree(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else if meta.is_file() {
        if dst.try_exists()? {
            if is_link(&dst.symlink_metadata()?)
                || !dst.is_file()
                || meta.len() != dst.metadata()?.len()
                || migration::digest(src)? != migration::digest(dst)?
            {
                return Err(io::Error::other(format!("迁移文件冲突：{}", dst.display())));
            }
            return Ok(());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dst.parent().unwrap())?;
        io::copy(&mut fs::File::open(src)?, &mut tmp)?;
        tmp.as_file().sync_all()?;
        if migration::digest(src)? != migration::digest(tmp.path())? {
            return Err(io::Error::other(format!(
                "复制后校验失败：{}",
                src.display()
            )));
        }
        tmp.persist_noclobber(dst)?;
    }
    Ok(())
}

fn import(old: &Path, root: &Path) -> io::Result<()> {
    let config = root.join("config");
    for name in [
        launcher_config::FILE_NAME,
        "mcuglauncher.conf.last-good.json",
        ".mcugl-config-unsynced",
        "accounts.json",
        "microsoft-accounts.json",
        "servers.json",
        "bookmarks.json",
        "recommendations.json",
        "launch-options.json",
        "login-sources.json",
    ] {
        copy_tree(&old.join(name), &config.join(name))?;
    }
    if !config.join(launcher_config::FILE_NAME).try_exists()? {
        if config.join(".mcugl-config-unsynced").try_exists()? {
            return Err(io::Error::other("旧主配置缺失，备份未同步"));
        }
        copy_tree(
            &config.join("mcuglauncher.conf.last-good.json"),
            &config.join(launcher_config::FILE_NAME),
        )?;
    }
    for entry in fs::read_dir(old)? {
        let entry = entry?;
        let name = entry.file_name();
        if name
            .to_str()
            .is_some_and(|v| v.starts_with("content-update") && v.ends_with(".json"))
        {
            copy_tree(&entry.path(), &config.join(name))?;
        }
    }
    for (from, to) in [
        ("plugins", "plugins"),
        ("frontends", "plugins"),
        ("skins", "data/skins"),
        ("content-installs", "data/content-installs"),
        ("backups", "backups"),
        ("pending-downloads", "tasks/pending-downloads"),
        ("java-runtimes", "runtime/java-runtimes"),
        ("authlib-injector", "runtime/authlib-injector"),
        ("game-logs", "logs/game-logs"),
    ] {
        if from == "frontends" && old.join(from).is_dir() {
            for id in fs::read_dir(old.join(from))? {
                let id = id?;
                if id.file_name() == "packages" || !id.file_type()?.is_dir() {
                    continue;
                }
                for version in fs::read_dir(id.path())? {
                    let version = version?;
                    if old
                        .join("plugins")
                        .join(id.file_name())
                        .join(version.file_name())
                        .try_exists()?
                    {
                        return Err(io::Error::other(format!(
                            "旧前端与插件版本冲突：{}",
                            version.path().display()
                        )));
                    }
                }
            }
        }
        copy_tree(&old.join(from), &root.join(to))?;
    }
    Ok(())
}

pub(crate) fn prepare(home: &Path, legacy: &[PathBuf]) -> io::Result<PathBuf> {
    let root = home.join("MCUGL");
    checked_dir(&root)?;
    let guard = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".portable.lock"))?;
    guard.try_lock()?;
    let config = root.join("config");
    let ready = root.join(READY);
    let first = !ready.try_exists()?;
    let pending = root.join(".portable-import");
    if first && !pending.try_exists()? {
        for name in AREAS {
            let dir = root.join(name);
            if dir.try_exists()? && fs::read_dir(&dir)?.next().is_some() {
                return Err(io::Error::other(format!(
                    "已有同名数据目录，未覆盖：{}",
                    dir.display()
                )));
            }
        }
        fs::File::create_new(&pending)?;
    }
    for name in AREAS {
        checked_dir(&root.join(name))?;
    }
    if first {
        migration::run(home, &root, legacy, &pending)?;
        fs::rename(pending, ready)?;
    }
    Ok(config)
}

mod migration;
#[cfg(test)]
mod tests;
