//! 只更新平台能确认当前版本的实例资源。
pub(super) mod journal;
mod transaction;
pub(crate) use journal::recover;
pub(crate) use transaction::{commit, stage, stage_versions};

use super::{
    ContentKind, ModVersion, curseforge, curseforge_key, modrinth,
    records::{self, Installed},
};
use crate::core::paths::{check_available, same_filename};
use std::{
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub(crate) struct Change {
    pub old: Installed,
    pub new: ModVersion,
}

impl Change {
    pub fn destination(&self) -> PathBuf {
        self.old.path.with_file_name(&self.new.file.filename)
    }
}

fn channel(value: &str) -> Option<u8> {
    match value {
        "release" => Some(0),
        "beta" => Some(1),
        "alpha" => Some(2),
        _ => None,
    }
}

// 两个平台的返回顺序都不参与比较。当前文件下架或来源不明时不能猜测升级方向。
fn select(
    old: &Installed,
    versions: Vec<ModVersion>,
    game: &str,
    loader: &str,
) -> Result<Option<ModVersion>, String> {
    let kind = old.kind().map_err(|e| e.to_string())?;
    let compatible = |v: &&ModVersion| {
        v.kind == kind
            && v.project_id == old.project_id
            && modrinth::compatible_mod(v, game, loader)
    };
    let current = versions
        .iter()
        .filter(compatible)
        .find(|v| {
            v.id == old.version_id
                && v.file.sha1.eq_ignore_ascii_case(&old.sha1)
                && v.file.size == old.size
                && (old.discovered || v.file.filename == old.filename)
        })
        .ok_or("来源未返回当前文件，无法确认更新方向。")?;
    let published = current.published.ok_or("当前版本缺少发布时间。")?;
    let level = channel(&current.version_type).ok_or("当前版本发布渠道未知。")?;
    let latest = versions
        .iter()
        .filter(compatible)
        .filter(|v| {
            v.id != old.version_id
                && v.published.is_some_and(|t| t > published)
                && channel(&v.version_type).is_some_and(|n| n <= level)
                && v.file.size > 0
                && kind.valid_file(&v.file.filename, &v.file.sha1)
        })
        .max_by_key(|v| v.published);
    Ok(latest
        .filter(|v| !v.file.sha1.eq_ignore_ascii_case(&old.sha1))
        .cloned())
}

pub(crate) async fn lookup(
    client: &reqwest::Client,
    old: &Installed,
    game: &str,
    instance_loader: &str,
) -> Result<Option<ModVersion>, String> {
    let kind = old.kind().map_err(|e| e.to_string())?;
    let loader = if kind == ContentKind::Mod {
        instance_loader
    } else {
        ""
    };
    let versions = if let Some((category, id)) = modrinth::project_parts(&old.project_id)
        && category == kind
        && !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        if kind == ContentKind::Mod {
            modrinth::mod_versions(client, id, game, loader, Some(&old.version_id)).await
        } else {
            modrinth::versions(client, id, game, loader, kind).await
        }
    } else if kind == ContentKind::Mod
        && let Some(id) = old
            .project_id
            .strip_prefix("curseforge:")
            .and_then(|id| id.parse::<u32>().ok())
    {
        let key = curseforge_key().ok_or("未配置 MCUG_CURSEFORGE_API_KEY。")?;
        let installed = old
            .version_id
            .strip_prefix("curseforge:")
            .and_then(|id| id.parse::<u32>().ok())
            .ok_or("CurseForge 文件编号无效。")?;
        curseforge::update_versions(client, key, id, installed, game, loader).await
    } else {
        return Err("安装记录的来源或分类无效。".into());
    }
    .map_err(|e| format!("查询资源版本失败：{}", e.without_url()))?;
    select(old, versions, game, loader)
}

/// 预览、入队、提交都重新从磁盘验证，不能用较早的检查结果覆盖用户修改。
pub(crate) fn validate(config: &Path, root: &Path, changes: &[Change]) -> io::Result<()> {
    if changes.iter().any(|c| c.old.discovered) {
        records::ensure_directory(config)?;
    }
    let mut targets: Vec<PathBuf> = Vec::new();
    for change in changes {
        let old = &change.old;
        let new = &change.new;
        old.verify(root)?;
        let receipt = records::location(config, &old.path)?;
        let changed = if old.discovered {
            receipt.try_exists()? || new.kind != ContentKind::Mod
        } else {
            records::read(&receipt)? != *old
        };
        if changed
            || old.kind()? != new.kind
            || old.project_id != new.project_id
            || !new.kind.valid_file(&new.file.filename, &new.file.sha1)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "安装记录已变化，请重新检查更新。",
            ));
        }
        let destination = change.destination();
        let parent = old.path.parent().expect("validated content directory");
        let name = OsStr::new(&new.file.filename);
        if targets
            .iter()
            .any(|p| p.parent() == Some(parent) && same_filename(p.file_name().unwrap(), name))
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "多个更新指向同一个文件。",
            ));
        }
        if destination != old.path {
            check_available(parent, name)?;
            if records::location(config, &destination)?.try_exists()? {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "目标文件已有安装记录。",
                ));
            }
        }
        if new.kind == ContentKind::Mod {
            check_available(
                parent,
                OsStr::new(&format!("{}.disabled", new.file.filename)),
            )?;
        }
        targets.push(destination);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::mod_sources::ModFile;
    use time::OffsetDateTime;

    fn version(n: u8) -> ModVersion {
        ModVersion {
            kind: ContentKind::Mod,
            project_id: "modrinth:demo".into(),
            id: format!("modrinth:{n}"),
            name: n.to_string(),
            game_versions: vec!["1.20.1".into()],
            loaders: vec!["fabric".into()],
            required: vec![],
            published: Some(OffsetDateTime::UNIX_EPOCH + time::Duration::days(n.into())),
            version_type: "release".into(),
            file: ModFile {
                filename: format!("mod-{n}.jar"),
                size: 32,
                sha1: format!("{n:040x}"),
                url: "https://cdn.modrinth.com/test.jar".parse().unwrap(),
            },
        }
    }

    #[test]
    fn quilt_can_update_a_fabric_dependency_without_switching_platforms() {
        let config = tempfile::tempdir().unwrap();
        records::save(config.path(), "demo", Path::new("mod-2.jar"), &version(2)).unwrap();
        let old = records::list(config.path(), "demo").unwrap().pop().unwrap();
        let rows = vec![version(2), version(3)];
        assert_eq!(
            select(&old, rows.clone(), "1.20.1", "quilt")
                .unwrap()
                .unwrap()
                .id,
            "modrinth:3"
        );
        assert!(select(&old, rows, "1.20.1", "forge").is_err());
    }

    #[test]
    fn manual_files_may_be_renamed_but_must_match_the_published_bytes() {
        let config = tempfile::tempdir().unwrap();
        records::save(config.path(), "demo", Path::new("mod-2.jar"), &version(2)).unwrap();
        let mut old = records::list(config.path(), "demo").unwrap().pop().unwrap();
        old.filename = "renamed.jar".into();
        let check =
            |file: &Installed| select(file, vec![version(2), version(3)], "1.20.1", "fabric");
        assert!(check(&old).is_err());
        old.discovered = true;
        assert_eq!(check(&old).unwrap().unwrap().id, "modrinth:3");
        old.size += 1;
        assert!(check(&old).is_err());
        old.size -= 1;
        old.sha1 = "a".repeat(40);
        assert!(check(&old).is_err());
    }

    #[test]
    fn only_newer_compatible_releases_from_the_same_project() {
        let config = tempfile::tempdir().unwrap();
        records::save(config.path(), "demo", Path::new("mod-2.jar"), &version(2)).unwrap();
        let old = records::list(config.path(), "demo").unwrap().pop().unwrap();
        let select = |versions| select(&old, versions, "1.20.1", "fabric");
        let mut beta = version(7);
        beta.version_type = "beta".into();
        let mut wrong_loader = version(8);
        wrong_loader.loaders = vec!["forge".into()];
        let mut wrong_game = version(9);
        wrong_game.game_versions = vec!["1.21".into()];
        let mut other = version(10);
        other.project_id = "modrinth:other".into();
        let found = select(vec![
            version(1),
            beta,
            wrong_loader,
            wrong_game,
            version(2),
            version(4),
            version(3),
            other,
        ])
        .unwrap()
        .unwrap();
        assert_eq!(found.id, "modrinth:4");
        assert!(select(vec![version(1), version(2)]).unwrap().is_none());
        assert!(select(vec![version(3)]).is_err());
        let mut changed = version(2);
        changed.file.sha1 = "c".repeat(40);
        assert!(select(vec![changed, version(3)]).is_err());
    }
}
