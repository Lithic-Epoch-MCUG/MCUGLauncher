//! 只列出启动器可识别的过期临时文件和已卸载版本的可恢复依赖。
use super::{Library, library_path, maven_library_path, repair};
use crate::core::{
    file_download::{FileIntegrity, verify_file},
    instance_files::Instance,
    paths::existing_child,
};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

#[derive(Eq, PartialEq)]
struct Entry {
    bytes: u64,
    modified: SystemTime,
    lock: Option<PathBuf>,
}

#[derive(Default, Eq, PartialEq)]
pub(crate) struct Plan(BTreeMap<PathBuf, Entry>);

fn children(dir: &Path) -> io::Result<Vec<PathBuf>> {
    fs::read_dir(dir)?
        .map(|item| existing_child(dir, &item?.file_name()))
        .collect()
}

fn optional(dir: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    match existing_child(dir, name.as_ref()) {
        Ok(path) => Ok(Some(path)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn name(path: &Path) -> &str {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
}

fn lock(path: &Path) -> io::Result<File> {
    let file = File::options().write(true).open(path)?;
    file.try_lock()?;
    Ok(file)
}

impl Plan {
    pub(crate) fn scan(source: &Instance, config: &Path, libraries: bool) -> io::Result<Self> {
        let mut plan = Self::default();
        plan.natives(&source.version, ".mcug-natives-")?;
        let config = crate::portable::area(config, "cache").canonicalize()?;
        if let Some(dir) = optional(&config, "natives")? {
            plan.natives(&dir, "mcug-natives-")?;
        }
        if let Some(dir) = optional(&config, "download-parts")? {
            plan.parts(&dir)?;
        }
        if libraries {
            plan.unused(source)?;
        }
        Ok(plan)
    }

    fn add(&mut self, path: PathBuf, lock: Option<PathBuf>) -> io::Result<()> {
        let meta = fs::symlink_metadata(&path)?;
        let modified = meta.modified()?;
        if meta.is_file()
            && modified
                .elapsed()
                .is_ok_and(|age| age > Duration::from_secs(7 * 86400))
        {
            self.0.insert(
                path,
                Entry {
                    bytes: meta.len(),
                    modified,
                    lock,
                },
            );
        }
        Ok(())
    }

    fn natives(&mut self, root: &Path, prefix: &str) -> io::Result<()> {
        for row in fs::read_dir(root)? {
            let row = row?;
            if !row
                .file_name()
                .to_str()
                .and_then(|n| n.strip_prefix(prefix))
                .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            {
                continue;
            }
            let dir = existing_child(root, &row.file_name())?;
            for path in children(&dir)? {
                if matches!(
                    path.extension().and_then(|s| s.to_str()),
                    Some("dll" | "so" | "dylib" | "jnilib")
                ) {
                    self.add(path, None)?;
                }
            }
        }
        Ok(())
    }

    fn parts(&mut self, root: &Path) -> io::Result<()> {
        for dir in children(root)? {
            let Some((key, size)) = name(&dir).split_once('-') else {
                continue;
            };
            if key.len() != 40
                || !key.bytes().all(|b| b.is_ascii_hexdigit())
                || size.parse::<u64>().is_err()
            {
                continue;
            }
            let Some(path) = optional(root, &format!("{}.lock", &key[..2]))? else {
                continue;
            };
            let Ok(_lock) = lock(&path) else { continue };
            for part in children(&dir)? {
                if name(&part)
                    .strip_suffix(".part")
                    .is_some_and(|n| n.parse::<u32>().is_ok())
                {
                    self.add(part, Some(path.clone()))?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn summary(&self) -> String {
        let bytes: u64 = self.0.values().map(|e| e.bytes).sum();
        let files = self
            .0
            .keys()
            .take(12)
            .map(|p| crate::core::paths::display_path(p))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "共 {} 个文件，{:.2} MiB（最多列出 12 项）\n{files}",
            self.0.len(),
            bytes as f64 / 1048576.0
        )
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn apply(self, fresh: Self) -> io::Result<usize> {
        if self != fresh {
            return Err(io::Error::other("待清理文件已变化，请重新检查。"));
        }
        let mut count = 0;
        for (path, entry) in self.0 {
            let _lock = match entry.lock {
                Some(ref p) => {
                    let Ok(file) = lock(p) else { continue };
                    Some(file)
                }
                None => None,
            };
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_file()
                && meta.len() == entry.bytes
                && meta.modified()? == entry.modified
                && fs::remove_file(path).is_ok()
            {
                count += 1;
            }
        }
        Ok(count)
    }
}

fn manifest(dir: &Path) -> io::Result<Vec<Library>> {
    #[derive(serde::Deserialize)]
    struct Profile {
        #[serde(default)]
        libraries: Vec<Library>,
    }
    let path = existing_child(dir, format!("{}.json", name(dir)).as_ref())?;
    let meta: Profile = serde_json::from_reader(File::open(path)?)?;
    Ok(meta.libraries)
}

// 收集所有平台与加载器的引用。遇到不完整的清单时停止，不能按当前平台推断可删除项。
fn references(root: &Path, versions: &Path) -> io::Result<HashSet<String>> {
    let mut used = HashSet::new();
    for version in children(versions)? {
        if !version.is_dir() {
            continue;
        }
        for lib in manifest(&version)? {
            let mut mark = |path: PathBuf| {
                used.insert(path.to_string_lossy().to_lowercase());
            };
            if !lib.name.is_empty() {
                mark(maven_library_path(&lib.name, None, root)?);
                for classifier in lib.natives.values() {
                    for arch in ["32", "64"] {
                        mark(maven_library_path(
                            &lib.name,
                            Some(&classifier.replace("${arch}", arch)),
                            root,
                        )?);
                    }
                }
            }
            for artifact in lib
                .downloads
                .artifact
                .iter()
                .chain(lib.downloads.classifiers.values())
            {
                if artifact.has_path() {
                    mark(library_path(artifact, root)?);
                }
            }
        }
    }
    Ok(used)
}

impl Plan {
    fn unused(&mut self, source: &Instance) -> io::Result<()> {
        let root = source.versions().parent().unwrap();
        let Some(trash) = optional(root, ".mcugl-trash")? else {
            return Ok(());
        };
        let used = references(root, source.versions())?;
        for folder in children(&trash)? {
            if !name(&folder).starts_with("removed-") || !folder.is_dir() {
                continue;
            }
            for version in children(&folder)? {
                if !version.is_dir() {
                    continue;
                }
                for lib in manifest(&version)? {
                    let Some(item) = lib.downloads.artifact else {
                        continue;
                    };
                    if !item.has_path() || !repair::can_restore(&item) {
                        continue;
                    }
                    let path = library_path(&item, root)?;
                    if used.contains(&path.to_string_lossy().to_lowercase())
                        || path.extension().is_none_or(|e| e != "jar")
                    {
                        continue;
                    }
                    let mut actual = root.to_owned();
                    for part in path.strip_prefix(root).unwrap() {
                        let Some(next) = optional(&actual, part.to_str().unwrap_or_default())?
                        else {
                            break;
                        };
                        actual = next;
                    }
                    if actual == path
                        && actual.is_file()
                        && verify_file(
                            &actual,
                            &FileIntegrity {
                                size: item.size,
                                sha1: &item.sha1,
                            },
                        )
                        .is_ok()
                    {
                        self.add(actual, None)?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[test]
fn cleanup_preserves_active_and_unknown_files() -> io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let version = root.join("versions/live");
    let natives = version.join(".mcug-natives-abc123");
    let parts = root.join(format!("download-parts/{}-9000000", "a".repeat(40)));
    let removed = root.join(".mcugl-trash/removed-abc123/old");
    for dir in [
        &natives,
        &parts,
        &removed,
        &root.join("libraries/demo/lib/1"),
    ] {
        fs::create_dir_all(dir)?;
    }
    let jar = root.join("libraries/demo/lib/1/lib-1.jar");
    let manifest = version.join("live.json");
    fs::write(
        &manifest,
        r#"{"id":"live","libraries":[{"name":"demo:lib:1"}]}"#,
    )?;
    fs::write(
        removed.join("old.json"),
        r#"{"id":"old","libraries":[{"downloads":{"artifact":{"path":"demo/lib/1/lib-1.jar","url":"https://libraries.minecraft.net/demo/lib/1/lib-1.jar","sha1":"a9993e364706816aba3e25717850c26c9cd0d89d","size":3}}}]}"#,
    )?;
    let lockfile = root.join("download-parts/aa.lock");
    File::create(&lockfile)?;
    for path in [
        jar.clone(),
        parts.join("0.part"),
        natives.join("old.dll"),
        natives.join("notes.txt"),
    ] {
        fs::write(&path, "abc")?;
        File::options()
            .write(true)
            .open(path)?
            .set_modified(SystemTime::now() - Duration::from_secs(9 * 86400))?;
    }
    fs::write(parts.join("1.part"), "new")?;
    let instance = Instance::open(&version)?;
    let scan = || Plan::scan(&instance, &root, true);
    let plan = scan()?;
    assert_eq!(plan.0.len(), 2);
    let guard = lock(&lockfile)?;
    assert!(plan.apply(scan()?).is_err());
    drop(guard);
    fs::write(&manifest, r#"{"id":"live"}"#)?;
    assert_eq!(Plan::scan(&instance, &root, false)?.0.len(), 2);
    assert_eq!(scan()?.apply(scan()?)?, 3);
    assert!(!jar.exists());
    assert!(parts.join("1.part").exists());
    assert!(natives.join("notes.txt").exists());
    Ok(())
}
