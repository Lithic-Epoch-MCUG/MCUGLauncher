//! 分阶段提交迁移记录。每一步都能在中断后重试，已转换的配置不再与旧文件逐字节比较。
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
enum Phase {
    Copy,
    Relocate,
    Credentials,
    Verify,
}

#[derive(Serialize, Deserialize)]
struct Journal {
    source: String,
    phase: Phase,
    scope: String,
    config_hash: Option<String>,
}

pub(super) fn digest(path: &Path) -> io::Result<String> {
    let meta = path.symlink_metadata()?;
    if is_link(&meta) || !meta.is_file() {
        return Err(io::Error::other("迁移校验要求普通文件"));
    }
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn fingerprint(old: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    hash.update(old.canonicalize()?.as_os_str().as_encoded_bytes());
    for name in [
        launcher_config::FILE_NAME,
        "mcuglauncher.conf.last-good.json",
        "accounts.json",
        "microsoft-accounts.json",
        "login-sources.json",
    ] {
        let path = old.join(name);
        if path.try_exists()? {
            hash.update(name);
            hash.update(digest(&path)?);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

impl Journal {
    fn commit(&mut self, pending: &Path, phase: Phase) -> io::Result<()> {
        self.phase = phase;
        let mut tmp = tempfile::NamedTempFile::new_in(pending.parent().unwrap())?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(pending)?;
        Ok(())
    }

    fn open(pending: &Path, source: String) -> io::Result<Self> {
        let meta = pending.symlink_metadata()?;
        if !meta.is_file() || is_link(&meta) || meta.len() > 4096 {
            return Err(io::Error::other("迁移进度文件无效"));
        }
        if meta.len() == 0 {
            let mut journal = Self {
                source,
                phase: Phase::Copy,
                scope: uuid::Uuid::new_v4().to_string(),
                config_hash: None,
            };
            journal.commit(pending, Phase::Copy)?;
            return Ok(journal);
        }
        let journal: Self = serde_json::from_reader(fs::File::open(pending)?)?;
        if journal.source != source || uuid::Uuid::parse_str(&journal.scope).is_err() {
            return Err(io::Error::other(
                "迁移来源或进度已变化，已保留新旧数据，请核对后重试",
            ));
        }
        Ok(journal)
    }
}

fn lock_source(old: &Path) -> io::Result<Option<fs::File>> {
    let lock = old.join(".mcugl.lock");
    let guard = if lock.try_exists()? {
        let file = fs::File::options().read(true).write(true).open(lock)?;
        file.try_lock()?;
        Some(file)
    } else {
        None
    };

    Ok(guard)
}

fn profile(home: &Path, root: &Path, legacy: &[PathBuf]) -> io::Result<()> {
    for profile in std::iter::once(home.join("webview2-profile"))
        .chain(legacy.iter().map(|p| p.join("webview2")))
    {
        let source = profile.join("EBWebView/Default/Local Storage");
        if source.is_dir() {
            let dest = root.join("cache/webview2/EBWebView/Default");
            for part in [
                "cache/webview2",
                "cache/webview2/EBWebView",
                "cache/webview2/EBWebView/Default",
            ] {
                checked_dir(&root.join(part))?;
            }
            copy_tree(&source, &dest.join("Local Storage"))?;
            break;
        }
    }

    Ok(())
}

fn relocate(old: &Path, root: &Path, config: &Path) -> io::Result<()> {
    let mut cfg = launcher_config::LauncherConfig::load_or_create(config, || {
        Err(io::Error::other("未找到旧配置"))
    })?;
    let relocate = |value: &mut String, from: &str, to: &str| {
        let clean = crate::core::java_runtime::strip_verbatim_prefix(Path::new(value));
        let source = crate::core::java_runtime::strip_verbatim_prefix(old);
        if let Some(relative) = relative_to_home(&clean, &source.join(from))
            && relative
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        {
            *value = root.join(to).join(relative).display().to_string();
        }
    };
    let relocate_java =
        |value: &mut String| relocate(value, "java-runtimes", "runtime/java-runtimes");
    relocate_java(&mut cfg.java);
    if let Some(skin) = &mut cfg.offline_skin {
        relocate(skin, "skins", "data/skins");
    }
    // 即使 Java 和皮肤均未配置，旧版根目录和所选实例也要在首次搬动前转换。
    crate::launch_options::migrate(config, relocate_java)?;
    crate::core::mod_sources::records::migrate(config)?;
    cfg.save(config)
}

pub(super) fn run(home: &Path, root: &Path, legacy: &[PathBuf], pending: &Path) -> io::Result<()> {
    let config = root.join("config");
    let mut source = None;
    for old in legacy {
        if old.join(launcher_config::FILE_NAME).try_exists()?
            || old.join("mcuglauncher.conf.last-good.json").try_exists()?
        {
            if is_link(&old.symlink_metadata()?)
                || root.canonicalize()?.starts_with(old.canonicalize()?)
                || old.canonicalize()?.starts_with(root.canonicalize()?)
            {
                return Err(io::Error::other("旧数据目录为链接或与新目录重叠"));
            }
            source = Some(old.as_path());
            break;
        }
    }
    let _guard = source.map(lock_source).transpose()?;
    let fingerprint = source.map(fingerprint).transpose()?.unwrap_or_default();
    let mut journal = Journal::open(pending, fingerprint)?;
    let primary = config.join(launcher_config::FILE_NAME);
    if journal.phase == Phase::Copy {
        if let Some(old) = source {
            import(old, root)?;
        }
        profile(home, root, legacy)?;
        journal.commit(pending, Phase::Relocate)?;
    }
    if journal.phase == Phase::Relocate {
        if let Some(old) = source {
            crate::core::saves::migrate_buckets(&config, home)?;
            relocate(old, root, &config)?;
            journal.config_hash = Some(digest(&primary)?);
        }
        journal.commit(pending, Phase::Credentials)?;
    }
    if source.is_some() && journal.config_hash.as_ref() != Some(&digest(&primary)?) {
        return Err(io::Error::other(
            "迁移后的配置发生变化，已停止以保留用户修改",
        ));
    }
    let scope = config.join(".credential-scope");
    if journal.phase == Phase::Credentials && !scope.try_exists()? {
        let mut tmp = tempfile::NamedTempFile::new_in(&config)?;
        write!(tmp, "{}", journal.scope)?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(&scope)?;
    }
    if is_link(&scope.symlink_metadata()?) || fs::read_to_string(scope)? != journal.scope {
        return Err(io::Error::other("迁移凭据标识不一致，未覆盖已有文件"));
    }
    if journal.phase == Phase::Credentials {
        if let Some(old) = source {
            crate::core::microsoft::store::CredentialStore::import_local(old, &config);
        }
        journal.commit(pending, Phase::Verify)?;
    }
    if source.is_some() {
        launcher_config::LauncherConfig::load_or_create(&config, || {
            Err(io::Error::other("迁移后主配置缺失"))
        })?;
    }
    Ok(())
}
