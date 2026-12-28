//! 加载器本地模组扫描与依赖检查，不从文件名推断项目。
mod ranges;
mod report;
use super::metadata::{MAX_ARCHIVE_BYTES, MAX_METADATA_BYTES, entry, parse_lenient_json};
use crate::core::paths::{existing_child, file_identity, same_filename};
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
    sources: HashMap<String, Vec<String>>,
    scanned: i64,
}

impl Inventory {
    pub fn scan(root: &Path, loader: &str) -> io::Result<Self> {
        Self::scan_with_options(root, loader, true)
    }

    /// 启动前仅检查重复模组：只读取顶层 JAR 元数据，不展开嵌套 Jar-in-Jar，也不采集依赖约束。
    pub(crate) fn scan_primary(root: &Path, loader: &str) -> io::Result<Self> {
        Self::scan_with_options(root, loader, false)
    }

    fn scan_with_options(root: &Path, loader: &str, include_nested: bool) -> io::Result<Self> {
        let mut all = Self::default();
        let Some(dir) = super::optional_mods_dir(root)? else {
            return Ok(all);
        };
        let mut seen_identities: HashSet<[u64; 5]> = HashSet::new();
        for row in fs::read_dir(&dir)? {
            let row = row?;
            let Some(active) = super::scan::enabled(&row.file_name()) else {
                continue;
            };
            if !include_nested && !active {
                continue;
            }
            if !row.file_type()?.is_file() {
                continue;
            }
            let path = existing_child(&dir, &row.file_name())?;
            let file = fs::File::open(&path)?;
            let size = file.metadata()?.len();
            // 同一物理文件（如符号链接/别名）只计数一次，避免单文件与自身误判为重复模组。
            if active
                && let Some(identity) = file_identity(&file, size)
                && !seen_identities.insert(identity)
            {
                continue;
            }
            let item = Self::read_file(file, size, loader, include_nested);
            if active {
                let filename = row.file_name().to_string_lossy().into_owned();
                all.scanned += 1;
                for id in &item.primary {
                    let files = all.sources.entry(id.clone()).or_default();
                    if !files
                        .iter()
                        .any(|existing| same_filename(existing.as_ref(), filename.as_ref()))
                    {
                        files.push(filename.clone());
                    }
                }
                all.merge(item)
            } else {
                all.disabled.extend(item.primary)
            }
        }
        Ok(all)
    }

    pub fn read(path: &Path, loader: &str) -> io::Result<Self> {
        let file = fs::File::open(path)?;
        let size = file.metadata()?.len();
        Ok(Self::read_file(file, size, loader, true))
    }

    fn read_file(file: fs::File, size: u64, loader: &str, include_nested: bool) -> Self {
        let mut item = Self::default();
        if size <= MAX_ARCHIVE_BYTES
            && let Ok(zip) = ZipArchive::new(file)
        {
            let mut budget = 32 * 1024 * 1024;
            item.parse(zip, loader, 0, include_nested, &mut budget);
        }
        item
    }

    fn merge(&mut self, item: Self) {
        // 独立安装的主模组优先于嵌套库；多个嵌套库版本全部保留，避免扫描顺序覆盖高版本（如 mixinextras）。
        for (id, version) in item.ids {
            if self.primary.contains(&id) && item.primary.contains(&id) {
                self.ids.entry(id).or_default().extend(version);
            } else if item.primary.contains(&id) {
                self.ids.insert(id, version);
            } else if !self.primary.contains(&id) {
                self.ids.entry(id).or_default().extend(version);
            }
        }
        self.primary.extend(item.primary);
        self.needs.extend(item.needs);
    }

    pub fn add(&mut self, item: Self, name: &str, warnings: &mut Vec<String>) {
        for id in &item.primary {
            let files = self.sources.entry(id.clone()).or_default();
            if let Some(previous) = files
                .iter()
                .filter(|existing| !same_filename(existing.as_ref(), name.as_ref()))
                .min()
            {
                warnings.push(format!(
                    "警告：重复模组 {id}（{previous}、{name}），请在启动前检查。"
                ));
            } else if files.is_empty() && self.disabled.contains(id) {
                warnings.push(format!(
                    "警告：模组 {id} 已有停用的副本，本次安装了 {name}。"
                ));
            }
            if !files
                .iter()
                .any(|existing| same_filename(existing.as_ref(), name.as_ref()))
            {
                files.push(name.into());
            }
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

    // 安装事务只阻止已确认缺失的必需依赖。
    #[cfg(test)]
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
        include_nested: bool,
        budget: &mut u64,
    ) {
        let mut nested = Vec::new();
        let mut json = |name: &str| {
            entry(&mut zip, name, MAX_METADATA_BYTES).and_then(|b| parse_lenient_json::<Value>(&b))
        };
        if matches!(loader, "fabric" | "quilt") {
            let quilt = (loader == "quilt")
                .then(|| json("quilt.mod.json"))
                .flatten();
            let Some(doc) = quilt.or_else(|| json("fabric.mod.json")) else {
                return;
            };
            if doc["environment"] == "server" || doc["minecraft"]["environment"] == "server" {
                return;
            }
            let data = doc.get("quilt_loader").unwrap_or(&doc);
            self.fabric(data, depth);
            if include_nested {
                for jar in array(&data["jars"]) {
                    if let Some(path) = jar.as_str().or_else(|| jar["file"].as_str()) {
                        nested.push(path.to_owned())
                    }
                }
            }
        } else if matches!(loader, "forge" | "neoforge") {
            if include_nested && let Some(doc) = json("META-INF/jarjar/metadata.json") {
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
            } else if loader == "forge"
                && depth == 0
                && let Some(legacy) = entry(&mut zip, "mcmod.info", MAX_METADATA_BYTES)
                    .and_then(|b| parse_lenient_json::<Value>(&b))
            {
                let items = legacy
                    .as_array()
                    .or_else(|| legacy.get("modList").and_then(Value::as_array));
                if let Some(items) = items {
                    for entry in items {
                        if let Some(id) = entry.get("modid").and_then(Value::as_str)
                            && !id.is_empty()
                        {
                            let version = entry
                                .get("version")
                                .and_then(Value::as_str)
                                .unwrap_or_default();
                            self.primary.insert(id.into());
                            self.ids
                                .entry(id.into())
                                .or_default()
                                .insert(version.into());
                        }
                    }
                }
            }
        }
        if !include_nested || depth >= 3 {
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
                    self.parse(child, loader, depth + 1, include_nested, budget)
                }
            }
        }
    }

    fn fabric(&mut self, data: &Value, depth: u8) {
        let Some(owner) = data["id"].as_str().filter(|id| !id.is_empty()) else {
            return;
        };
        let version = data["version"].as_str().unwrap_or_default();
        if depth == 0 {
            self.primary.insert(owner.into());
            self.ids
                .insert(owner.into(), BTreeSet::from([version.into()]));
        } else if !self.primary.contains(owner) {
            self.ids
                .entry(owner.into())
                .or_default()
                .insert(version.into());
        }
        for alias in array(&data["provides"]) {
            if let Some(id) = alias.as_str().or_else(|| alias["id"].as_str()) {
                let alias_version = alias["version"].as_str().unwrap_or(version);
                if depth == 0 || !self.primary.contains(id) {
                    self.ids
                        .entry(id.into())
                        .or_default()
                        .insert(alias_version.into());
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
            let Some(owner) = item
                .get("modId")
                .and_then(|v| v.as_str())
                .filter(|id| !id.is_empty())
            else {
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
                self.ids
                    .insert(owner.into(), BTreeSet::from([version.into()]));
            } else if !self.primary.contains(owner) {
                self.ids
                    .entry(owner.into())
                    .or_default()
                    .insert(version.into());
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
                    && required
                    && let Some(id) = field("modId")
                {
                    self.needs.push(Requirement {
                        owner: owner.into(),
                        id: id.into(),
                        unless: None,
                        ranges: field("versionRange")
                            .map(String::from)
                            .into_iter()
                            .collect(),
                    });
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
