//! 统一插件包（`.mcuglp` / `.mcuglf`）的清单解析、安装、列表与卸载。
//!
//! 阶段 1 统一底座：
//! - 新包根目录放 `plugin.json`，通过 `contributes` 声明提供的能力
//!   （`frontend`、`locales`、`themes`、`loginSources`、`extension`）；
//! - 向下兼容旧 `.mcuglf` 前端包：若目录只有 `frontend.json`，自动映射为仅包含
//!   `contributes.frontend` 的插件，并同时扫描历史 `frontends/` 与新 `plugins/` 目录；
//! - 复用 `frontends` 模块的安全 zip 解析、路径穿越拦截、identifier 校验与图标读取。

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    frontend::{self, Frontend, FrontendManifest, KERNEL_API_VERSION},
    frontends::{self, PackageError},
};

/// 已安装插件的存放目录（相对数据目录）。
pub const STORE_DIR: &str = "plugins";
/// 原始插件包的存档目录（相对 `plugins/`）。
const PACKAGES_DIR: &str = "packages";
/// 插件语言包 JSON 单文件上限（2 MiB）。
const MAX_LOCALE_BYTES: u64 = 2 * 1024 * 1024;
/// 插件主题 CSS 单文件上限（512 KiB）。
const MAX_THEME_CSS_BYTES: u64 = 512 * 1024;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FrontendContribution {
    pub entry: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocaleContribution {
    pub code: String,
    pub name: String,
    pub file: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeContribution {
    pub id: String,
    pub name: String,
    pub css: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LoginSourceContribution {
    pub name: String,
    pub api_url: String,
    pub auth_type: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionContribution {
    pub entry: String,
    #[serde(default)]
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PluginContributions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontend: Option<FrontendContribution>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locales: Vec<LocaleContribution>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub themes: Vec<ThemeContribution>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub login_sources: Vec<LoginSourceContribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<ExtensionContribution>,
}

impl PluginContributions {
    pub fn is_empty(&self) -> bool {
        self.frontend.is_none()
            && self.locales.is_empty()
            && self.themes.is_empty()
            && self.login_sources.is_empty()
            && self.extension.is_none()
    }

    pub fn has_additive(&self) -> bool {
        !self.locales.is_empty()
            || !self.themes.is_empty()
            || !self.login_sources.is_empty()
            || self.extension.is_some()
    }
}

/// `plugin.json` 的清单结构。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub identifier: String,
    pub name: String,
    pub version: String,
    pub kernel_api: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub contributes: PluginContributions,
}

/// 已安装的统一插件记录（包含新 `plugins/` 与历史 `frontends/` 中的 `.mcuglf`）。
#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub identifier: String,
    pub name: String,
    pub version: String,
    pub kernel_api: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub icon: Option<PathBuf>,
    pub contributes: PluginContributions,
    pub legacy_frontend: bool,
    pub dir: PathBuf,
}

fn check_kernel_api(range: &str) -> Result<(), String> {
    let req = semver::VersionReq::parse(range.trim())
        .map_err(|error| format!("plugin.json 的 kernelApi 不是合法 semver 范围：{error}"))?;
    let current = semver::Version::parse(KERNEL_API_VERSION)
        .map_err(|error| format!("内核版本号无效：{error}"))?;
    if !req.matches(&current) {
        return Err(format!(
            "插件要求内核 API {range}，当前内核版本为 {KERNEL_API_VERSION}"
        ));
    }
    Ok(())
}

fn ensure_safe_package_file(root: &Path, relative: &str, field: &str) -> Result<(), String> {
    let relative = relative.trim();
    if relative.is_empty() || !frontends::is_safe_icon_relative(relative) {
        return Err(format!(
            "plugin.json 的 {field} 不是合法包内相对路径：{relative}"
        ));
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("解析插件目录失败：{error}"))?;
    let resolved = root
        .join(relative)
        .canonicalize()
        .map_err(|_| format!("plugin.json 声明的 {field} 文件不存在：{relative}"))?;
    if !resolved.starts_with(&canonical_root) || !resolved.is_file() {
        return Err(format!(
            "plugin.json 声明的 {field} 路径越界或不是文件：{relative}"
        ));
    }
    Ok(())
}

/// 校验一个已解压目录：优先解析 `plugin.json`，否则回退解析旧 `frontend.json`。
pub fn resolve_dir(
    dir: &Path,
    fallback_identifier: Option<&str>,
) -> Result<InstalledPlugin, String> {
    let plugin_manifest_path = dir.join("plugin.json");
    if plugin_manifest_path.is_file() {
        let raw = fs::read_to_string(&plugin_manifest_path)
            .map_err(|error| format!("读取 plugin.json 失败：{error}"))?;
        let manifest: PluginManifest = serde_json::from_str(&raw)
            .map_err(|error| format!("解析 plugin.json 失败：{error}"))?;
        if manifest.name.trim().is_empty() {
            return Err("plugin.json 缺少有效的 name".into());
        }
        frontends::validate_identifier(&manifest.identifier)?;
        let version = manifest.version.trim().to_string();
        semver::Version::parse(&version)
            .map_err(|error| format!("plugin.json 的 version 不是合法 semver：{error}"))?;
        check_kernel_api(&manifest.kernel_api)?;

        if manifest.contributes.is_empty() {
            return Err("plugin.json 的 contributes 不能为空，至少需声明一项能力".into());
        }
        if let Some(fe) = &manifest.contributes.frontend {
            ensure_safe_package_file(dir, &fe.entry, "contributes.frontend.entry")?;
        }
        for locale in &manifest.contributes.locales {
            if locale.code.trim().is_empty() || locale.name.trim().is_empty() {
                return Err("plugin.json 的 contributes.locales 项缺少 code 或 name".into());
            }
            ensure_safe_package_file(dir, &locale.file, "contributes.locales[].file")?;
        }
        for theme in &manifest.contributes.themes {
            if theme.id.trim().is_empty() || theme.name.trim().is_empty() {
                return Err("plugin.json 的 contributes.themes 项缺少 id 或 name".into());
            }
            ensure_safe_package_file(dir, &theme.css, "contributes.themes[].css")?;
        }
        for source in &manifest.contributes.login_sources {
            if source.name.trim().is_empty()
                || source.api_url.trim().is_empty()
                || !matches!(source.auth_type.as_str(), "yggdrasil" | "oauth")
            {
                return Err("plugin.json 的 contributes.loginSources 项无效".into());
            }
        }
        if let Some(ext) = &manifest.contributes.extension {
            ensure_safe_package_file(dir, &ext.entry, "contributes.extension.entry")?;
        }
        if let Some(icon) = &manifest.icon
            && frontends::resolve_icon_file(dir, Some(icon)).is_none()
        {
            return Err(format!(
                "plugin.json 指定的图标 {icon} 不存在、不可读或超过 512 KiB"
            ));
        }

        let icon = frontends::resolve_icon_file(dir, manifest.icon.as_deref());
        return Ok(InstalledPlugin {
            identifier: manifest.identifier.trim().to_string(),
            name: manifest.name.trim().to_string(),
            version,
            kernel_api: manifest.kernel_api.trim().to_string(),
            author: manifest.author,
            description: manifest.description,
            homepage: manifest.homepage,
            icon,
            contributes: manifest.contributes,
            legacy_frontend: false,
            dir: dir.to_path_buf(),
        });
    }

    // 向下兼容旧 `.mcuglf`（仅含 `frontend.json`）
    let fe = frontend::resolve_dir(dir)?;
    let identifier = fe
        .manifest
        .identifier
        .clone()
        .or_else(|| fallback_identifier.map(str::to_string))
        .ok_or_else(|| "frontend.json 缺少 identifier，打包分发时必须提供".to_string())?;
    frontends::validate_identifier(&identifier)?;
    let version = fe.manifest.version.trim().to_string();
    semver::Version::parse(&version)
        .map_err(|error| format!("frontend.json 的 version 不是合法 semver：{error}"))?;
    if let Some(icon) = &fe.manifest.icon
        && frontends::resolve_icon_file(dir, Some(icon)).is_none()
    {
        return Err(format!(
            "frontend.json 指定的图标 {icon} 不存在、不可读或超过 512 KiB"
        ));
    }
    let icon = frontends::resolve_icon_file(dir, fe.manifest.icon.as_deref());
    Ok(InstalledPlugin {
        identifier,
        name: fe.manifest.name,
        version,
        kernel_api: fe.manifest.kernel_api,
        author: fe.manifest.author,
        description: fe.manifest.description,
        homepage: fe.manifest.homepage,
        icon,
        contributes: PluginContributions {
            frontend: Some(FrontendContribution { entry: fe.entry }),
            ..Default::default()
        },
        legacy_frontend: true,
        dir: fe.dir,
    })
}

/// 列出全部已安装插件（合并 `plugins/` 与历史 `frontends/`，同 identifier+version 以 `plugins/` 优先）。
pub fn list(data_dir: &Path) -> Result<Vec<InstalledPlugin>, String> {
    let mut items = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();

    let plugins_root = data_dir.join(STORE_DIR);
    if plugins_root.is_dir() {
        let entries = fs::read_dir(&plugins_root)
            .map_err(|error| format!("读取插件目录 {} 失败：{error}", plugins_root.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                continue;
            }
            let dir_name = entry.file_name().to_string_lossy().to_string();
            if dir_name == PACKAGES_DIR || dir_name.starts_with(".staging-") {
                continue;
            }
            let Ok(versions) = fs::read_dir(entry.path()) else {
                continue;
            };
            for version in versions.flatten() {
                if !version
                    .file_type()
                    .map(|kind| kind.is_dir())
                    .unwrap_or(false)
                {
                    continue;
                }
                match resolve_dir(&version.path(), Some(&dir_name)) {
                    Ok(plugin) => {
                        seen.insert((plugin.identifier.clone(), plugin.version.clone()));
                        items.push(plugin);
                    }
                    Err(reason) => {
                        eprintln!(
                            "[mcugl] 跳过无效插件 {}：{reason}",
                            version.path().display()
                        );
                    }
                }
            }
        }
    }

    // 合并历史 `frontends/` 中的旧 `.mcuglf` 前端包
    for fe in frontends::list(data_dir)? {
        if seen.contains(&(fe.identifier.clone(), fe.version.clone())) {
            continue;
        }
        items.push(InstalledPlugin {
            identifier: fe.identifier,
            name: fe.name,
            version: fe.version,
            kernel_api: fe.kernel_api,
            author: fe.author,
            description: fe.description,
            homepage: fe.homepage,
            icon: fe.icon,
            contributes: PluginContributions {
                frontend: Some(FrontendContribution { entry: fe.entry }),
                ..Default::default()
            },
            legacy_frontend: true,
            dir: fe.dir,
        });
    }

    items.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.identifier.cmp(&b.identifier))
            .then_with(|| a.version.cmp(&b.version))
    });
    Ok(items)
}

/// 将一个提供 `contributes.frontend` 的插件转为运行时 `Frontend`（供 `mcugl://` 协议挂载）。
pub fn resolve_active_frontend(data_dir: &Path, identifier: &str) -> Result<Frontend, String> {
    frontends::validate_identifier(identifier)?;
    let candidates: Vec<(semver::Version, InstalledPlugin)> = list(data_dir)?
        .into_iter()
        .filter(|plugin| plugin.identifier == identifier && plugin.contributes.frontend.is_some())
        .filter_map(|plugin| {
            semver::Version::parse(&plugin.version)
                .ok()
                .map(|ver| (ver, plugin))
        })
        .collect();
    if let Some((_, best)) = candidates.into_iter().max_by(|a, b| a.0.cmp(&b.0)) {
        if best.legacy_frontend {
            return frontend::resolve_dir(&best.dir);
        }
        let fe_contrib = best
            .contributes
            .frontend
            .ok_or_else(|| format!("插件 {identifier} 未提供前端界面"))?;
        return Ok(Frontend {
            dir: best.dir,
            manifest: FrontendManifest {
                name: best.name,
                version: best.version,
                kernel_api: best.kernel_api,
                entry: Some(fe_contrib.entry.clone()),
                identifier: Some(best.identifier),
                author: best.author,
                homepage: best.homepage,
                description: best.description,
                icon: None,
            },
            entry: fe_contrib.entry,
            mode: "package",
        });
    }
    frontends::resolve_active(data_dir, identifier)
}

/// 从 `.mcuglp` / `.mcuglf` / `.zip` 文件安装插件到 `<data_dir>/plugins/<identifier>/<version>/`。
pub fn install(data_dir: &Path, package: &Path) -> Result<InstalledPlugin, PackageError> {
    let bytes = fs::read(package).map_err(|error| {
        PackageError::Io(format!("读取插件包 {} 失败：{error}", package.display()))
    })?;
    let entries = frontends::parse_zip(&bytes).map_err(PackageError::Invalid)?;

    let store = data_dir.join(STORE_DIR);
    fs::create_dir_all(&store)
        .map_err(|error| PackageError::Io(format!("创建插件目录失败：{error}")))?;
    let staging = store.join(format!(".staging-{}", frontends::unique_suffix()));
    fs::create_dir_all(&staging)
        .map_err(|error| PackageError::Io(format!("创建临时目录失败：{error}")))?;

    let result = (|| -> Result<InstalledPlugin, PackageError> {
        frontends::extract(&entries, &bytes, &staging)?;
        let mut plugin = resolve_dir(&staging, None).map_err(PackageError::Invalid)?;

        let target = store.join(&plugin.identifier).join(&plugin.version);
        let legacy_target = data_dir
            .join(frontends::STORE_DIR)
            .join(&plugin.identifier)
            .join(&plugin.version);
        if target.exists() || legacy_target.exists() {
            return Err(PackageError::Conflict(format!(
                "插件 {} {} 已安装；请先在设置里移除旧版本",
                plugin.identifier, plugin.version
            )));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| PackageError::Io(format!("创建插件目录失败：{error}")))?;
        }
        fs::rename(&staging, &target)
            .map_err(|error| PackageError::Io(format!("安装插件失败：{error}")))?;

        let packages = store.join(PACKAGES_DIR);
        fs::create_dir_all(&packages)
            .map_err(|error| PackageError::Io(format!("创建包存档目录失败：{error}")))?;
        let ext = if plugin.legacy_frontend {
            "mcuglf"
        } else {
            "mcuglp"
        };
        fs::copy(
            package,
            packages.join(format!("{}-{}.{ext}", plugin.identifier, plugin.version)),
        )
        .map_err(|error| PackageError::Io(format!("归档插件包失败：{error}")))?;

        plugin.icon = plugin
            .icon
            .and_then(|old| old.strip_prefix(&staging).ok().map(|rel| target.join(rel)));
        plugin.dir = target;
        Ok(plugin)
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// 卸载插件（同时覆盖新 `plugins/` 与历史 `frontends/`）。
pub fn remove(
    data_dir: &Path,
    identifier: &str,
    version: Option<&str>,
) -> Result<bool, PackageError> {
    frontends::validate_identifier(identifier).map_err(PackageError::Invalid)?;
    let mut removed = false;

    let base = data_dir.join(STORE_DIR).join(identifier);
    if base.is_dir() {
        removed |= match version {
            Some(version) => {
                let dir = base.join(version);
                let existed = dir.is_dir();
                if existed {
                    fs::remove_dir_all(&dir)
                        .map_err(|error| PackageError::Io(format!("删除插件失败：{error}")))?;
                }
                for ext in ["mcuglp", "mcuglf"] {
                    let archive = data_dir
                        .join(STORE_DIR)
                        .join(PACKAGES_DIR)
                        .join(format!("{identifier}-{version}.{ext}"));
                    if archive.is_file() {
                        let _ = fs::remove_file(&archive);
                    }
                }
                existed
            }
            None => {
                fs::remove_dir_all(&base)
                    .map_err(|error| PackageError::Io(format!("删除插件失败：{error}")))?;
                true
            }
        };
        if let Ok(mut entries) = fs::read_dir(&base)
            && entries.next().is_none()
        {
            let _ = fs::remove_dir(&base);
        }
    }

    // 同步清理历史 `frontends/` 中的同 identifier/version
    removed |= frontends::remove(data_dir, identifier, version)?;
    Ok(removed)
}

/// 已启用插件贡献的语言包内容（供前端 i18n 运行时合并）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePluginLocale {
    pub plugin_id: String,
    pub plugin_name: String,
    pub code: String,
    pub name: String,
    pub messages: serde_json::Value,
}

/// 已启用插件贡献的主题 CSS 内容（供前端注入 `<style>`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePluginTheme {
    pub plugin_id: String,
    pub plugin_name: String,
    pub id: String,
    pub name: String,
    pub css: String,
}

/// 已启用插件贡献的第三方登录源预设（供账户页合并到来源列表）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePluginLoginSource {
    pub plugin_id: String,
    pub plugin_name: String,
    pub id: String,
    pub name: String,
    pub api_url: String,
    pub auth_type: String,
}

/// 已启用插件贡献的可执行前端扩展模块（经由 `mcugl-host://plugins/...` 动态 import）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePluginExtension {
    pub plugin_id: String,
    pub plugin_name: String,
    pub version: String,
    pub entry: String,
    pub module_url: String,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePluginContributions {
    pub locales: Vec<ActivePluginLocale>,
    pub themes: Vec<ActivePluginTheme>,
    pub login_sources: Vec<ActivePluginLoginSource>,
    pub extensions: Vec<ActivePluginExtension>,
}

/// 安全读取已安装插件内的单个静态资源文件（供 `mcugl-host://plugins/<id>/<path>` 使用）。
pub fn read_enabled_plugin_asset(
    data_dir: &Path,
    identifier: &str,
    relative: &str,
) -> Result<Vec<u8>, String> {
    frontends::validate_identifier(identifier)?;
    let relative = relative.trim();
    if relative.is_empty() || !frontends::is_safe_icon_relative(relative) {
        return Err("非法的插件资源相对路径".into());
    }
    let all = list(data_dir)?;
    let best = all
        .into_iter()
        .filter(|plugin| plugin.identifier == identifier)
        .max_by_key(|plugin| semver::Version::parse(&plugin.version).ok())
        .ok_or_else(|| format!("插件 {identifier} 未安装"))?;
    let canonical_root = best
        .dir
        .canonicalize()
        .map_err(|error| format!("解析插件目录失败：{error}"))?;
    let resolved = best
        .dir
        .join(relative)
        .canonicalize()
        .map_err(|_| format!("插件资源不存在：{relative}"))?;
    if !resolved.starts_with(&canonical_root) || !resolved.is_file() {
        return Err("插件资源路径越界".into());
    }
    let size = fs::metadata(&resolved)
        .map_err(|error| error.to_string())?
        .len();
    if size > 16 * 1024 * 1024 {
        return Err("插件资源文件过大".into());
    }
    fs::read(&resolved).map_err(|error| error.to_string())
}

fn read_bounded_utf8(path: &Path, max_bytes: u64) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|error| error.to_string())?;
    if meta.len() > max_bytes {
        return Err(format!("文件超过大小上限（{} B）", max_bytes));
    }
    fs::read_to_string(path).map_err(|error| error.to_string())
}

/// 读取全部已启用插件的声明式贡献内容（每个 identifier 取已安装的最高 semver 版本）。
pub fn load_active_contributions(
    data_dir: &Path,
    enabled_ids: &[String],
) -> Result<ActivePluginContributions, String> {
    if enabled_ids.is_empty() {
        return Ok(ActivePluginContributions::default());
    }
    let all = list(data_dir)?;
    let mut out = ActivePluginContributions::default();

    for identifier in enabled_ids {
        let best = all
            .iter()
            .filter(|plugin| &plugin.identifier == identifier)
            .max_by_key(|plugin| semver::Version::parse(&plugin.version).ok());
        let Some(plugin) = best else {
            continue;
        };

        for locale in &plugin.contributes.locales {
            let file_path = plugin.dir.join(&locale.file);
            match read_bounded_utf8(&file_path, MAX_LOCALE_BYTES).and_then(|raw| {
                serde_json::from_str::<serde_json::Value>(&raw).map_err(|error| error.to_string())
            }) {
                Ok(mut value) => {
                    // 兼容 `{ "messages": { ... } }` 与扁平 `{ "nav.home": "..." }` 两种结构
                    let messages = if let Some(inner) = value
                        .as_object_mut()
                        .and_then(|map| map.remove("messages"))
                        .filter(|v| v.is_object())
                    {
                        inner
                    } else if value.is_object() {
                        value
                    } else {
                        eprintln!(
                            "[mcugl] 跳过无效插件语言包 {} ({})：根节点不是 JSON 对象",
                            plugin.identifier, locale.file
                        );
                        continue;
                    };
                    out.locales.push(ActivePluginLocale {
                        plugin_id: plugin.identifier.clone(),
                        plugin_name: plugin.name.clone(),
                        code: locale.code.clone(),
                        name: locale.name.clone(),
                        messages,
                    });
                }
                Err(reason) => {
                    eprintln!(
                        "[mcugl] 读取插件语言包失败 {} ({})：{reason}",
                        plugin.identifier, locale.file
                    );
                }
            }
        }

        for theme in &plugin.contributes.themes {
            let file_path = plugin.dir.join(&theme.css);
            match read_bounded_utf8(&file_path, MAX_THEME_CSS_BYTES) {
                Ok(css) => {
                    out.themes.push(ActivePluginTheme {
                        plugin_id: plugin.identifier.clone(),
                        plugin_name: plugin.name.clone(),
                        id: theme.id.clone(),
                        name: theme.name.clone(),
                        css,
                    });
                }
                Err(reason) => {
                    eprintln!(
                        "[mcugl] 读取插件主题失败 {} ({})：{reason}",
                        plugin.identifier, theme.css
                    );
                }
            }
        }

        for (index, source) in plugin.contributes.login_sources.iter().enumerate() {
            out.login_sources.push(ActivePluginLoginSource {
                plugin_id: plugin.identifier.clone(),
                plugin_name: plugin.name.clone(),
                id: format!("plugin:{}:{index}", plugin.identifier),
                name: source.name.clone(),
                api_url: source.api_url.clone(),
                auth_type: source.auth_type.clone(),
            });
        }

        if let Some(ext) = &plugin.contributes.extension {
            let origin = crate::host_protocol::host_protocol_origin();
            out.extensions.push(ActivePluginExtension {
                plugin_id: plugin.identifier.clone(),
                plugin_name: plugin.name.clone(),
                version: plugin.version.clone(),
                entry: ext.entry.clone(),
                module_url: format!(
                    "{origin}/plugins/{}/{}?v={}",
                    plugin.identifier, ext.entry, plugin.version
                ),
                permissions: ext.permissions.clone(),
            });
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::Write;

    fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut local = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let offset = local.len() as u32;
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(data).unwrap();
            let compressed = encoder.finish().unwrap();
            let crc = crc32(data);
            let name_bytes = name.as_bytes();

            local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            local.extend_from_slice(&20u16.to_le_bytes());
            local.extend_from_slice(&0x0800u16.to_le_bytes());
            local.extend_from_slice(&8u16.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&crc.to_le_bytes());
            local.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            local.extend_from_slice(&(data.len() as u32).to_le_bytes());
            local.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(name_bytes);
            local.extend_from_slice(&compressed);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0x0800u16.to_le_bytes());
            central.extend_from_slice(&8u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = local.len() as u32;
        let cd_size = central.len() as u32;
        let count = files.len() as u16;
        let mut out = local;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    0xedb8_8320 ^ (crc >> 1)
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn install_and_resolve_unified_plugin_bundle() {
        let temp = tempfile::tempdir().unwrap();
        let pkg_path = temp.path().join("bundle.mcuglp");
        let manifest = r#"{
            "identifier": "com.example.bundle",
            "name": "Example Bundle",
            "version": "1.2.0",
            "kernelApi": "^1.0.0",
            "contributes": {
                "frontend": { "entry": "frontend/index.html" },
                "locales": [{ "code": "ja-JP", "name": "日本語", "file": "locales/ja-JP.json" }]
            }
        }"#;
        let zip = make_zip(&[
            ("plugin.json", manifest.as_bytes()),
            ("frontend/index.html", b"<!doctype html><h1>ok</h1>"),
            ("locales/ja-JP.json", r#"{"nav.home":"ホーム"}"#.as_bytes()),
        ]);
        fs::write(&pkg_path, zip).unwrap();

        let installed = install(temp.path(), &pkg_path).unwrap();
        assert_eq!(installed.identifier, "com.example.bundle");
        assert!(!installed.legacy_frontend);
        assert!(installed.contributes.frontend.is_some());
        assert_eq!(installed.contributes.locales.len(), 1);

        let all = list(temp.path()).unwrap();
        assert_eq!(all.len(), 1);

        let fe = resolve_active_frontend(temp.path(), "com.example.bundle").unwrap();
        assert_eq!(fe.entry, "frontend/index.html");

        assert!(remove(temp.path(), "com.example.bundle", Some("1.2.0")).unwrap());
        assert!(list(temp.path()).unwrap().is_empty());
    }

    #[test]
    fn install_accepts_legacy_mcuglf_package() {
        let temp = tempfile::tempdir().unwrap();
        let pkg_path = temp.path().join("legacy.mcuglf");
        let manifest = r#"{
            "identifier": "com.example.legacy",
            "name": "Legacy UI",
            "version": "0.1.0",
            "kernelApi": "^1.0.0",
            "entry": "index.html"
        }"#;
        let zip = make_zip(&[
            ("frontend.json", manifest.as_bytes()),
            ("index.html", b"<!doctype html><h1>legacy</h1>"),
        ]);
        fs::write(&pkg_path, zip).unwrap();

        let installed = install(temp.path(), &pkg_path).unwrap();
        assert!(installed.legacy_frontend);
        assert_eq!(
            installed
                .contributes
                .frontend
                .as_ref()
                .map(|f| f.entry.as_str()),
            Some("index.html")
        );
    }

    #[test]
    fn rejects_plugin_with_empty_contributions() {
        let temp = tempfile::tempdir().unwrap();
        let pkg_path = temp.path().join("empty.mcuglp");
        let manifest = r#"{
            "identifier": "com.example.empty",
            "name": "Empty",
            "version": "1.0.0",
            "kernelApi": "^1.0.0",
            "contributes": {}
        }"#;
        fs::write(&pkg_path, make_zip(&[("plugin.json", manifest.as_bytes())])).unwrap();

        let err = install(temp.path(), &pkg_path).unwrap_err();
        assert!(matches!(err, PackageError::Invalid(_)));
    }

    #[test]
    fn loads_active_declarative_contributions() {
        let temp = tempfile::tempdir().unwrap();
        let pkg_path = temp.path().join("decl.mcuglp");
        let manifest = r#"{
            "identifier": "com.example.decl",
            "name": "Declarative Pack",
            "version": "1.0.0",
            "kernelApi": "^1.0.0",
            "contributes": {
                "locales": [{ "code": "ja-JP", "name": "日本語", "file": "locales/ja-JP.json" }],
                "themes": [{ "id": "cyber", "name": "Cyber", "css": "themes/cyber.css" }],
                "loginSources": [{ "name": "Demo Skin", "apiUrl": "https://skin.example.com/api/yggdrasil", "authType": "yggdrasil" }],
                "extension": { "entry": "ext/index.js", "permissions": ["kernel:read"] }
            }
        }"#;
        let zip = make_zip(&[
            ("plugin.json", manifest.as_bytes()),
            (
                "locales/ja-JP.json",
                r#"{"nav":{"home":"ホーム"}}"#.as_bytes(),
            ),
            ("themes/cyber.css", b":root { --app-accent: #ff00aa; }"),
            ("ext/index.js", b"export function activate() {}"),
        ]);
        fs::write(&pkg_path, zip).unwrap();
        install(temp.path(), &pkg_path).unwrap();

        let active = load_active_contributions(temp.path(), &["com.example.decl".into()]).unwrap();
        assert_eq!(active.locales.len(), 1);
        assert_eq!(active.locales[0].code, "ja-JP");
        assert_eq!(active.locales[0].messages["nav"]["home"], "ホーム");
        assert_eq!(active.themes.len(), 1);
        assert!(active.themes[0].css.contains("--app-accent"));
        assert_eq!(active.login_sources.len(), 1);
        assert_eq!(active.login_sources[0].name, "Demo Skin");
        assert_eq!(active.extensions.len(), 1);
        assert!(
            active.extensions[0]
                .module_url
                .contains("/plugins/com.example.decl/ext/index.js?v=1.0.0")
        );
        let asset =
            read_enabled_plugin_asset(temp.path(), "com.example.decl", "ext/index.js").unwrap();
        assert_eq!(asset, b"export function activate() {}");
    }
}
