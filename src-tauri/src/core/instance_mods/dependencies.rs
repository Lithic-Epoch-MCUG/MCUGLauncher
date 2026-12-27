//! 加载器本地依赖检查，不从文件名推断项目。
mod ranges;
mod report;
use super::metadata::{MAX_ARCHIVE_BYTES, MAX_METADATA_BYTES, entry};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    io::{self, Cursor, Read, Seek},
    path::Path,
};
use zip::ZipArchive;

struct Requirement {
    owner: String,
    id: String,
    ranges: Vec<String>,
    unless: Option<Value>,
}

fn dependency_id(dep: &Value) -> Option<&str> {
    dep.as_str()
        .or_else(|| dep["id"].as_str())?
        .rsplit(':')
        .next()
}

fn builtin(id: &str) -> bool {
    matches!(
        id,
        "minecraft"
            | "java"
            | "fabricloader"
            | "quilt_loader"
            | "forge"
            | "neoforge"
            | "lowcodefml"
            | "javafml"
    )
}

#[derive(Default)]
pub(crate) struct Inventory {
    ids: HashMap<String, BTreeSet<String>>,
    primary: HashSet<String>,
    disabled: HashSet<String>,
    needs: Vec<Requirement>,
    conflicts: Vec<(Requirement, bool)>,
    sources: HashMap<String, Vec<String>>,
    unreadable: Vec<String>,
    scanned: i64,
    server_only: bool,
}

impl Inventory {
    pub fn scan(root: &Path, loader: &str) -> io::Result<Self> {
        let mut all = Self::default();
        let Some(dir) = super::optional_mods_dir(root)? else {
            return Ok(all);
        };
        for row in fs::read_dir(&dir)? {
            let row = row?;
            let Some(active) = super::scan::enabled(&row.file_name()) else {
                continue;
            };
            if !row.file_type()?.is_file() {
                continue;
            }
            let path = crate::core::paths::existing_child(&dir, &row.file_name())?;
            let item = Self::read(&path, loader)?;
            if active {
                let filename = row.file_name().to_string_lossy().into_owned();
                all.scanned += 1;
                if item.primary.is_empty() && !item.server_only {
                    all.unreadable.push(filename.clone());
                }
                for id in &item.primary {
                    all.sources
                        .entry(id.clone())
                        .or_default()
                        .push(filename.clone());
                }
                all.merge(item)
            } else {
                all.disabled.extend(item.primary)
            }
        }
        Ok(all)
    }

    pub fn read(path: &Path, loader: &str) -> io::Result<Self> {
        let mut item = Self::default();
        let file = fs::File::open(path)?;
        if file.metadata()?.len() <= MAX_ARCHIVE_BYTES
            && let Ok(zip) = ZipArchive::new(file)
        {
            let mut budget = 32 * 1024 * 1024;
            item.parse(zip, loader, 0, &mut budget);
        }
        Ok(item)
    }

    fn merge(&mut self, item: Self) {
        // 嵌套库也可能独立安装，不能让目录枚举顺序改变独立模组的版本。
        for (id, version) in item.ids {
            // 同 ID 的独立模组都保留，避免安装顺序改变已有依赖的检查结果。
            if self.primary.contains(&id) && item.primary.contains(&id) {
                self.ids.entry(id).or_default().extend(version);
            } else if !self.primary.contains(&id) {
                self.ids.insert(id, version);
            }
        }
        self.primary.extend(item.primary);
        self.needs.extend(item.needs);
        self.conflicts.extend(item.conflicts);
    }

    pub fn add(&mut self, item: Self, name: &str, warnings: &mut Vec<String>) {
        for id in &item.primary {
            let files = self.sources.entry(id.clone()).or_default();
            if let Some(previous) = files.iter().min() {
                warnings.push(format!(
                    "警告：重复模组 {id}（{previous}、{name}），请在启动前检查。"
                ));
            } else if self.disabled.contains(id) {
                warnings.push(format!(
                    "警告：模组 {id} 已有停用的副本，本次安装了 {name}。"
                ));
            }
            files.push(name.into());
        }
        self.merge(item);
    }

    // 扫描完所有启用的模组后再判断，否则结果会依赖目录枚举顺序。
    // 无法确定的内置组件版本或自定义版本交给加载器判断，避免误拦安装。
    fn unless_matches(&self, dep: &Value) -> bool {
        if let Some(options) = dep.as_array() {
            return options.iter().any(|option| self.unless_matches(option));
        }
        let Some(id) = dependency_id(dep) else {
            return false;
        };
        if builtin(id)
            || dep
                .get("unless")
                .is_some_and(|nested| self.unless_matches(nested))
        {
            return true;
        }
        let Some(versions) = self.ids.get(id) else {
            return false;
        };
        let ranges = constraints(&dep["versions"]);
        ranges.is_empty()
            || ranges.iter().any(|r| {
                versions
                    .iter()
                    .any(|v| ranges::matches(v, r) != Some(false))
            })
    }

    fn installed_versions(&self, id: &str) -> String {
        self.ids
            .get(id)
            .map(|versions| {
                versions
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("、")
            })
            .unwrap_or_default()
    }

    fn unmet(&self) -> impl Iterator<Item = (usize, &Requirement, &'static str)> {
        self.needs.iter().enumerate().filter_map(|(index, need)| {
            if builtin(&need.id)
                || need
                    .unless
                    .as_ref()
                    .is_some_and(|dep| self.unless_matches(dep))
            {
                return None;
            }
            let kind = match self.ids.get(&need.id) {
                None if self.disabled.contains(&need.id) => "disabled",
                None => "missing",
                Some(v)
                    if !need.ranges.is_empty()
                        && need.ranges.iter().all(|r| {
                            v.iter()
                                .all(|version| ranges::matches(version, r) == Some(false))
                        }) =>
                {
                    "version"
                }
                _ => return None,
            };
            Some((index, need, kind))
        })
    }

    // 安装事务只阻止已确认缺失的必需依赖。启动前提示单独处理互斥和警告。
    pub fn problems(&self) -> impl Iterator<Item = String> + '_ {
        self.installation_problems().map(|(_, message)| message)
    }

    // 合并模组时依赖规则只追加，使用原规则下标和原因比较，避免版本列表变化造成误报。
    pub fn installation_problems(
        &self,
    ) -> impl Iterator<Item = ((usize, &'static str), String)> + '_ {
        self.unmet().map(|(index, need, kind)| {
            let Requirement {
                owner, id, ranges, ..
            } = need;
            let message = match kind {
                "disabled" => format!("{owner} 需要已停用的 {id}"),
                "missing" => format!("{owner} 缺少依赖 {id}"),
                _ => format!(
                    "{owner} 需要 {id} {}，当前为 {}",
                    ranges.join(" 或 "),
                    self.installed_versions(id)
                ),
            };
            ((index, kind), message)
        })
    }

    fn parse<R: Read + Seek>(
        &mut self,
        mut zip: ZipArchive<R>,
        loader: &str,
        depth: u8,
        budget: &mut u64,
    ) {
        let mut nested = Vec::new();
        let mut json = |name: &str| {
            entry(&mut zip, name, MAX_METADATA_BYTES)
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        };
        if matches!(loader, "fabric" | "quilt") {
            let quilt = (loader == "quilt")
                .then(|| json("quilt.mod.json"))
                .flatten();
            let Some(doc) = quilt.or_else(|| json("fabric.mod.json")) else {
                return;
            };
            if doc["environment"] == "server" || doc["minecraft"]["environment"] == "server" {
                self.server_only = depth == 0;
                return;
            }
            let data = doc.get("quilt_loader").unwrap_or(&doc);
            self.fabric(data, depth);
            for jar in array(&data["jars"]) {
                if let Some(path) = jar.as_str().or_else(|| jar["file"].as_str()) {
                    nested.push(path.to_owned())
                }
            }
        } else if matches!(loader, "forge" | "neoforge") {
            if let Some(doc) = json("META-INF/jarjar/metadata.json") {
                for jar in array(&doc["jars"]) {
                    if let Some(path) = jar["path"].as_str() {
                        nested.push(path.to_owned())
                    }
                }
            }
            let raw = (loader == "neoforge")
                .then(|| entry(&mut zip, "META-INF/neoforge.mods.toml", MAX_METADATA_BYTES))
                .flatten()
                .or_else(|| entry(&mut zip, "META-INF/mods.toml", MAX_METADATA_BYTES));
            if let Some(raw) = raw
                && let Ok(text) = std::str::from_utf8(&raw)
                && let Ok(doc) = toml::from_str::<toml::Value>(text)
            {
                let manifest =
                    entry(&mut zip, "META-INF/MANIFEST.MF", MAX_METADATA_BYTES).unwrap_or_default();
                self.forge(
                    &doc,
                    depth,
                    loader == "neoforge",
                    &String::from_utf8_lossy(&manifest),
                );
            }
        }
        if depth >= 3 {
            return;
        }
        for path in nested.into_iter().take(128) {
            if *budget < 1024 {
                break;
            }
            *budget -= 1024;
            if let Some(bytes) = entry(&mut zip, &path, *budget) {
                *budget -= bytes.len() as u64;
                if let Ok(child) = ZipArchive::new(Cursor::new(bytes)) {
                    self.parse(child, loader, depth + 1, budget)
                }
            }
        }
    }

    fn fabric(&mut self, data: &Value, depth: u8) {
        let Some(owner) = data["id"].as_str() else {
            return;
        };
        let version = data["version"].as_str().unwrap_or_default();
        if depth == 0 {
            self.primary.insert(owner.into());
        }
        if depth == 0 || !self.primary.contains(owner) {
            self.ids
                .insert(owner.into(), BTreeSet::from([version.into()]));
        }
        for alias in array(&data["provides"]) {
            if let Some(id) = alias.as_str().or_else(|| alias["id"].as_str()) {
                self.ids.insert(
                    id.into(),
                    BTreeSet::from([alias["version"].as_str().unwrap_or(version).into()]),
                );
            }
        }
        for (key, warning) in [("breaks", false), ("conflicts", true)] {
            if let Some(map) = data[key].as_object() {
                for (id, raw) in map {
                    let ranges = constraints(raw);
                    if !ranges.is_empty() {
                        self.conflicts.push((
                            Requirement {
                                owner: owner.into(),
                                id: id.clone(),
                                ranges,
                                unless: None,
                            },
                            warning,
                        ));
                    }
                }
            }
            for dep in array(&data[key]) {
                if let Some(id) = dependency_id(dep) {
                    let ranges = constraints(&dep["versions"]);
                    if dep.get("versions").is_some() && ranges.is_empty() {
                        continue;
                    }
                    self.conflicts.push((
                        Requirement {
                            owner: owner.into(),
                            id: id.into(),
                            ranges,
                            unless: dep.get("unless").cloned(),
                        },
                        warning,
                    ));
                }
            }
        }
        if let Some(map) = data["depends"].as_object() {
            for (id, r) in map {
                self.needs.push(Requirement {
                    owner: owner.into(),
                    id: id.clone(),
                    ranges: constraints(r),
                    unless: None,
                })
            }
        }
        for dep in array(&data["depends"]) {
            if dep["optional"] != true
                && let Some(id) = dependency_id(dep)
            {
                self.needs.push(Requirement {
                    owner: owner.into(),
                    id: id.into(),
                    ranges: constraints(&dep["versions"]),
                    unless: dep.get("unless").cloned(),
                })
            }
        }
    }

    fn forge(&mut self, doc: &toml::Value, depth: u8, neo: bool, manifest: &str) {
        for item in doc
            .get("mods")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            let Some(owner) = item.get("modId").and_then(|v| v.as_str()) else {
                continue;
            };
            let mut version = item.get("version").and_then(|v| v.as_str()).unwrap_or("");
            if version == "${file.jarVersion}" {
                version = manifest
                    .lines()
                    .find_map(|line| line.strip_prefix("Implementation-Version: "))
                    .unwrap_or("");
            }
            if depth == 0 {
                self.primary.insert(owner.into());
            }
            if depth == 0 || !self.primary.contains(owner) {
                self.ids
                    .insert(owner.into(), BTreeSet::from([version.into()]));
            }
            for dep in doc
                .get("dependencies")
                .and_then(|d| d.get(owner))
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
            {
                let field = |k: &str| dep.get(k).and_then(|v| v.as_str());
                let required = field("type").map_or_else(
                    || {
                        dep.get("mandatory")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(neo)
                    },
                    |t| t == "required",
                );
                if field("side") != Some("SERVER")
                    && let Some(id) = field("modId")
                {
                    let rule = Requirement {
                        owner: owner.into(),
                        id: id.into(),
                        unless: None,
                        ranges: field("versionRange")
                            .map(String::from)
                            .into_iter()
                            .collect(),
                    };
                    if required {
                        self.needs.push(rule);
                    } else if neo && matches!(field("type"), Some("incompatible" | "discouraged")) {
                        self.conflicts
                            .push((rule, field("type") == Some("discouraged")));
                    }
                }
            }
        }
    }
}

fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn constraints(v: &Value) -> Vec<String> {
    v.as_str()
        .into_iter()
        .chain(array(v).iter().filter_map(Value::as_str))
        .map(String::from)
        .collect()
}
