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

#[derive(Clone, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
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
            } if valid(p) => modrinth::mod_versions(client, p, game, loader, None).await,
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
    let mut cache = HashMap::new();
    let mut errors = HashMap::new();
    let mut pins = HashMap::new();
    // 迟到的固定版本可能替换已展开的候选。每轮从主模组重新遍历，
    // 只保留仍可达的约束和文件；缓存查询，限制循环约束和网络开销。
    for _ in 0..=64 {
        let mut lookup = |dep: &Required| {
            if let Some(found) = cache.get(dep) {
                return Ok(Clone::clone(found));
            }
            if errors.contains_key(dep) {
                return Ok(None);
            }
            if cache.len() + errors.len() >= 64 {
                return Err(io::Error::other("需要查询的模组依赖超过 64 个。"));
            }
            let rows = match fetch(dep) {
                Ok(rows) => rows,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
                Err(e) => {
                    errors.insert(
                        dep.clone(),
                        io::Error::new(e.kind(), format!("查询依赖 {} 失败：{e}", dep.label())),
                    );
                    return Ok(None);
                }
            };
            let found = choose(dep, rows, &files, game, loader)?;
            cache.insert(dep.clone(), found.clone());
            Ok(found)
        };
        let mut next = HashMap::new();
        let mut missing = None;
        let result = visit(main, &pins, &mut next, &mut missing, &mut lookup);
        if pins == next
            || result
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::Interrupted)
        {
            let plan = result?;
            if let Some(dep) = missing {
                return Err(errors.remove(&dep).unwrap_or_else(|| {
                    io::Error::other(format!(
                        "依赖 {} 没有适用于当前游戏版本和加载器的文件。",
                        dep.label()
                    ))
                }));
            }
            return Ok(plan);
        }
        task::wait()?;
        pins = next;
    }
    Err(io::Error::other("依赖版本约束无法稳定，请检查循环依赖。"))
}

type Selection = (ModVersion, Option<PathBuf>);

impl Required {
    fn label(&self) -> String {
        self.project()
            .or_else(|| self.pin())
            .unwrap_or_else(|| "未知项目".into())
    }
}

fn visit(
    main: &ModVersion,
    pins: &HashMap<String, Required>,
    next: &mut HashMap<String, Required>,
    missing: &mut Option<Required>,
    lookup: &mut impl FnMut(&Required) -> io::Result<Option<Selection>>,
) -> io::Result<Plan> {
    let mut chosen = HashMap::from([(main.project_id.clone(), main.id.clone())]);
    let mut plan = Plan::default();
    let mut queue = VecDeque::from(main.required.clone());
    let mut failure = None;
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
            if let Some(requested) = pin {
                if requested != *id {
                    failure = Some(format!("依赖 {p} 的指定版本冲突。"));
                }
                if p != &main.project_id {
                    next.entry(p.clone()).or_insert(dep);
                }
            }
            continue;
        }
        let query = if pin.is_none() {
            project.as_ref().and_then(|p| pins.get(p)).unwrap_or(&dep)
        } else {
            &dep
        };
        let Some((v, path)) = lookup(query)? else {
            // 继续遍历其余分支，迟到的固定版本可能使当前查询不再需要。
            missing.get_or_insert_with(|| query.clone());
            continue;
        };
        if pin.is_some() && v.project_id != main.project_id {
            next.entry(v.project_id.clone()).or_insert(dep);
        }
        if let Some(old) = chosen.get(&v.project_id) {
            if old != &v.id {
                failure = Some(format!("依赖 {} 版本冲突。", v.project_id))
            }
            continue;
        }
        chosen.insert(v.project_id.clone(), v.id.clone());
        queue.extend(v.required.iter().cloned());
        if let Some(path) = path {
            plan.present.push((path, v))
        } else {
            plan.missing.push(v)
        }
    }
    if let Some(message) = failure {
        return Err(io::Error::other(message));
    }
    Ok(plan)
}

fn choose(
    dep: &Required,
    rows: Vec<ModVersion>,
    files: &HashMap<u64, Vec<PathBuf>>,
    game: &str,
    loader: &str,
) -> io::Result<Option<Selection>> {
    let project = dep.project();
    let pin = dep.pin();
    let mut candidates = rows
        .into_iter()
        .filter(|v| {
            v.kind == ContentKind::Mod
                && modrinth::compatible_mod(v, game, loader)
                && project.as_ref().is_none_or(|p| p == &v.project_id)
                && pin.as_ref().is_none_or(|id| id == &v.id)
        })
        .collect::<Vec<_>>();
    candidates.sort_by_key(|v| std::cmp::Reverse((v.version_type == "release", v.published)));
    for v in &candidates {
        for path in files.get(&v.file.size).into_iter().flatten() {
            let mut hash = Sha1::new();
            io::copy(&mut fs::File::open(path)?, &mut hash)?;
            if format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&v.file.sha1) {
                return Ok(Some((v.clone(), Some(path.clone()))));
            }
        }
    }
    Ok(candidates.into_iter().next().map(|v| (v, None)))
}
