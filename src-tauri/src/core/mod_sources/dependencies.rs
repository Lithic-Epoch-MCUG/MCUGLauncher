//! 安装时只沿来源明确声明的必需边查询，固定版本优先，禁止跨平台猜测。
mod install;
#[cfg(test)]
mod tests;
pub(crate) use install::commit;

use super::{ContentKind, ModVersion, curseforge, curseforge_key, modrinth};
use crate::core::{file_download::task, paths::existing_child};
use sha1::{Digest, Sha1};
use std::{
    collections::{HashMap, VecDeque},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum Required {
    Modrinth {
        project: Option<String>,
        version: Option<String>,
    },
    CurseForge(u32),
}

impl Required {
    fn project(&self) -> Option<String> {
        match self {
            Self::Modrinth { project, .. } => project.as_ref().map(|p| format!("modrinth:{p}")),
            Self::CurseForge(id) => Some(format!("curseforge:{id}")),
        }
    }
    fn pin(&self) -> Option<String> {
        match self {
            Self::Modrinth { version, .. } => version.as_ref().map(|v| format!("modrinth:{v}")),
            _ => None,
        }
    }

    async fn fetch(
        &self,
        client: &reqwest::Client,
        game: &str,
        loader: &str,
    ) -> io::Result<Vec<ModVersion>> {
        let valid = |id: &str| {
            !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
        };
        match self {
            Self::Modrinth {
                version: Some(v), ..
            } if valid(v) => modrinth::pinned(client, v).await,
            Self::Modrinth {
                project: Some(p),
                version: None,
            } if valid(p) => {
                let native = modrinth::versions(client, p, game, loader, ContentKind::Mod).await;
                // Quilt 可加载 Fabric 模组。仅在没有原生候选时回退，网络错误不能视作空结果。
                if loader == "quilt" && matches!(&native,Ok(rows) if rows.is_empty()) {
                    modrinth::versions(client, p, game, "fabric", ContentKind::Mod).await
                } else {
                    native
                }
            }
            Self::CurseForge(id) if *id > 0 => {
                let key = curseforge_key()
                    .ok_or_else(|| io::Error::other("缺少 CurseForge API 密钥，无法查询依赖。"))?;
                curseforge::required_versions(client, key, *id, game, loader).await
            }
            _ => return Err(io::Error::other("必需依赖缺少有效的项目或版本编号。")),
        }
        .map_err(|e| io::Error::other(e.without_url()))
    }
}

#[derive(Default)]
pub(crate) struct Plan {
    pub missing: Vec<ModVersion>,
    present: Vec<(PathBuf, ModVersion)>,
}

// 仅对大小匹配的本地 JAR 计算哈希，支持改名和手动安装的文件。
fn local_files(root: &Path) -> io::Result<HashMap<u64, Vec<PathBuf>>> {
    let mut files = HashMap::<u64, Vec<PathBuf>>::new();
    let dir = existing_child(root, "mods".as_ref())?;
    for file in fs::read_dir(&dir)? {
        let file = file?;
        if file.file_type()?.is_file()
            && file
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(".jar")
        {
            files
                .entry(file.metadata()?.len())
                .or_default()
                .push(existing_child(&dir, &file.file_name())?);
        }
    }
    Ok(files)
}

pub(crate) fn resolve(
    root: &Path,
    main: &ModVersion,
    game: &str,
    loader: &str,
) -> io::Result<Plan> {
    if main.required.is_empty() {
        return Ok(Plan::default());
    }
    let client = super::client().map_err(io::Error::other)?;
    build(root, main, game, loader, |dep| {
        task::block_on(dep.fetch(&client, game, loader))
    })
}

fn build(
    root: &Path,
    main: &ModVersion,
    game: &str,
    loader: &str,
    mut fetch: impl FnMut(&Required) -> io::Result<Vec<ModVersion>>,
) -> io::Result<Plan> {
    let files = local_files(root)?;
    let mut chosen = HashMap::from([(main.project_id.clone(), main.id.clone())]);
    let mut plan = Plan::default();
    let mut queue = VecDeque::from(main.required.clone());
    let mut requests = 0;
    while !queue.is_empty() {
        task::wait()?;
        if queue.len() > 512 {
            return Err(io::Error::other("模组依赖关系过多。"));
        }
        let pos = queue.iter().position(|r| r.pin().is_some()).unwrap_or(0);
        let dep = queue.remove(pos).expect("队列非空");
        let project = dep.project();
        let pin = dep.pin();
        if let Some(p) = &project
            && let Some(id) = chosen.get(p)
        {
            if pin.as_ref().is_some_and(|v| v != id) {
                return Err(io::Error::other(format!("依赖 {p} 的指定版本冲突。")));
            }
            continue;
        }
        if project.is_none()
            && pin
                .as_ref()
                .is_some_and(|v| chosen.values().any(|id| id == v))
        {
            continue;
        }
        requests += 1;
        if requests > 64 {
            return Err(io::Error::other("需要查询的模组依赖超过 64 个。"));
        }
        let label = project
            .as_ref()
            .or(pin.as_ref())
            .map_or("未知项目", String::as_str);
        let mut candidates = fetch(&dep)
            .map_err(|e| io::Error::new(e.kind(), format!("查询依赖 {label} 失败：{e}")))?
            .into_iter()
            .filter(|v| {
                v.kind == ContentKind::Mod
                    && (v.compatible(game, loader)
                        || (loader == "quilt"
                            && matches!(dep, Required::Modrinth { .. })
                            && v.compatible(game, "fabric")))
                    && project.as_ref().is_none_or(|p| p == &v.project_id)
                    && pin.as_ref().is_none_or(|id| id == &v.id)
            })
            .collect::<Vec<_>>();
        candidates.sort_by_key(|v| std::cmp::Reverse((v.version_type == "release", v.published)));
        let mut existing = None;
        'versions: for v in &candidates {
            for path in files.get(&v.file.size).into_iter().flatten() {
                let mut hash = Sha1::new();
                io::copy(&mut fs::File::open(path)?, &mut hash)?;
                if format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&v.file.sha1) {
                    existing = Some((path.clone(), v.clone()));
                    break 'versions;
                }
            }
        }
        let version = existing
            .as_ref()
            .map(|(_, v)| v)
            .or(candidates.first())
            .ok_or_else(|| {
                io::Error::other(format!(
                    "依赖 {label} 没有适用于 {game} / {loader} 的文件。"
                ))
            })?;
        if let Some(old) = chosen.insert(version.project_id.clone(), version.id.clone()) {
            if old != version.id {
                return Err(io::Error::other(format!("依赖 {label} 版本冲突。")));
            }
            continue;
        }
        queue.extend(version.required.iter().cloned());
        if let Some(found) = existing {
            plan.present.push(found)
        } else {
            plan.missing.push(version.clone())
        }
    }
    Ok(plan)
}
