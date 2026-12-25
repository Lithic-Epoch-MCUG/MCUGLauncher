//! 统一插件管理宿主命令：列出、导入、启停、卸载、读取图标。
//!
//! 与前端包管理命令一样属于宿主管理接口（`HOST_COMMANDS`），不进入对第三方公开的
//! `kernel_manifest.methods` 业务方法表。

use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::{
    frontends::{self, PackageError},
    model::{ApiError, ResourceKeyInfo, SavedInfo},
    plugins::{self, ActivePluginContributions, InstalledPlugin, PluginContributions},
    state::Backend,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSummary {
    pub identifier: String,
    pub name: String,
    pub version: String,
    pub kernel_api: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub has_icon: bool,
    pub contributes: PluginContributions,
    pub legacy_frontend: bool,
    pub sha256: Option<String>,
    /// 若提供前端界面，是否为当前选中的前端包。
    pub active_frontend: bool,
    /// 若提供语言包/主题/登录源/扩展等叠加能力，是否处于启用状态。
    pub enabled: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginList {
    /// 当前选中的第三方前端 identifier；`None` 表示官方前端。
    pub active_frontend: Option<String>,
    /// 已启用的叠加型插件 identifier 列表。
    pub enabled: Vec<String>,
    pub items: Vec<PluginSummary>,
}

fn api_error(code: &str, message: impl Into<String>, retryable: bool) -> ApiError {
    ApiError {
        code: code.into(),
        message: message.into(),
        retryable,
        field_errors: Default::default(),
    }
}

fn map_error(error: PackageError) -> ApiError {
    let (code, retryable) = match &error {
        PackageError::Invalid(_) => ("VALIDATION_ERROR", false),
        PackageError::Conflict(_) => ("CONFLICT", false),
        PackageError::Io(_) => ("IO_ERROR", true),
    };
    api_error(code, error.message().to_string(), retryable)
}

fn summary(
    item: &InstalledPlugin,
    active_frontend: Option<&str>,
    enabled_list: &[String],
) -> PluginSummary {
    PluginSummary {
        identifier: item.identifier.clone(),
        name: item.name.clone(),
        version: item.version.clone(),
        kernel_api: item.kernel_api.clone(),
        author: item.author.clone(),
        description: item.description.clone(),
        homepage: item.homepage.clone(),
        has_icon: item.icon.is_some(),
        contributes: item.contributes.clone(),
        legacy_frontend: item.legacy_frontend,
        sha256: item.sha256.clone(),
        active_frontend: item.contributes.frontend.is_some()
            && active_frontend == Some(item.identifier.as_str()),
        enabled: item.contributes.has_additive()
            && enabled_list.iter().any(|id| id == &item.identifier),
    }
}

#[tauri::command]
pub fn list_plugins(backend: State<'_, Backend>) -> Result<PluginList, ApiError> {
    let (active_frontend, enabled) = backend
        .data
        .lock()
        .map(|data| {
            (
                data.state.config.frontend.clone(),
                data.state.config.enabled_plugins.clone(),
            )
        })
        .unwrap_or_default();
    let items = plugins::list(backend.config_dir())
        .map_err(|message| api_error("IO_ERROR", message, true))?;
    Ok(PluginList {
        active_frontend: active_frontend.clone(),
        enabled: enabled.clone(),
        items: items
            .iter()
            .map(|item| summary(item, active_frontend.as_deref(), &enabled))
            .collect(),
    })
}

#[tauri::command]
pub fn read_plugin_icon(
    backend: State<'_, Backend>,
    identifier: String,
    version: Option<String>,
) -> Result<Option<String>, ApiError> {
    let items = plugins::list(backend.config_dir())
        .map_err(|message| api_error("IO_ERROR", message, true))?;
    let item = if let Some(version) = version {
        items
            .into_iter()
            .find(|item| item.identifier == identifier && item.version == version)
    } else {
        items
            .into_iter()
            .filter(|item| item.identifier == identifier)
            .max_by_key(|item| semver::Version::parse(&item.version).ok())
    };
    let Some(item) = item else {
        return Ok(None);
    };
    let Some(icon) = item.icon else {
        return Ok(None);
    };
    frontends::icon_data_url(&icon).map_err(|message| api_error("IO_ERROR", message, true))
}

#[tauri::command]
pub fn install_plugin(
    backend: State<'_, Backend>,
    path: String,
) -> Result<PluginSummary, ApiError> {
    if path.trim().is_empty() {
        return Err(api_error("VALIDATION_ERROR", "没有选择插件包。", false));
    }
    let installed = plugins::install(backend.config_dir(), Path::new(&path)).map_err(map_error)?;
    let (active_frontend, enabled) = backend
        .data
        .lock()
        .map(|data| {
            (
                data.state.config.frontend.clone(),
                data.state.config.enabled_plugins.clone(),
            )
        })
        .unwrap_or_default();
    Ok(summary(&installed, active_frontend.as_deref(), &enabled))
}

#[tauri::command]
pub fn set_plugin_enabled(
    backend: State<'_, Backend>,
    identifier: String,
    enabled: bool,
    expected_revision: u64,
) -> Result<SavedInfo, ApiError> {
    frontends::validate_identifier(&identifier)
        .map_err(|message| api_error("VALIDATION_ERROR", message, false))?;
    let installed = plugins::list(backend.config_dir())
        .map_err(|message| api_error("IO_ERROR", message, true))?;
    let matched = installed.iter().find(|item| item.identifier == identifier);
    if enabled {
        let Some(plugin) = matched else {
            return Err(api_error(
                "NOT_FOUND",
                format!("插件 {identifier} 未安装。"),
                false,
            ));
        };
        if !plugin.contributes.has_additive() {
            return Err(api_error(
                "VALIDATION_ERROR",
                "该插件仅包含前端界面，请使用「切换为此前端」启用。",
                false,
            ));
        }
    }
    let mut data = backend.data.lock().unwrap();
    let mut config = data.state.config.clone();
    if enabled {
        if !config.enabled_plugins.iter().any(|id| id == &identifier) {
            config.enabled_plugins.push(identifier.clone());
            config.enabled_plugins.sort();
        }
    } else {
        config.enabled_plugins.retain(|id| id != &identifier);
    }
    backend.save_config(&mut data, config, expected_revision)?;
    Ok(SavedInfo::changed(
        if enabled {
            "插件已启用。"
        } else {
            "插件已停用。"
        },
        vec![ResourceKeyInfo {
            kind: "settings".into(),
            instance_id: None,
        }],
        Vec::new(),
    ))
}

#[tauri::command]
pub fn remove_plugin(
    backend: State<'_, Backend>,
    identifier: String,
    version: Option<String>,
    expected_revision: u64,
) -> Result<SavedInfo, ApiError> {
    let removed = plugins::remove(backend.config_dir(), &identifier, version.as_deref())
        .map_err(map_error)?;
    if !removed {
        return Err(api_error(
            "NOT_FOUND",
            format!("插件 {identifier} 不在已安装列表里。"),
            false,
        ));
    }
    let mut data = backend.data.lock().unwrap();
    let mut config = data.state.config.clone();
    let any_left = plugins::list(backend.config_dir())
        .map(|items| items.iter().any(|item| item.identifier == identifier))
        .unwrap_or(false);
    let mut config_changed = false;
    let mut switched_back = false;
    if !any_left {
        if config.frontend.as_deref() == Some(identifier.as_str()) {
            config.frontend = None;
            config_changed = true;
            switched_back = true;
        }
        let before = config.enabled_plugins.len();
        config.enabled_plugins.retain(|id| id != &identifier);
        if config.enabled_plugins.len() != before {
            config_changed = true;
        }
    }
    if config_changed {
        backend.save_config(&mut data, config, expected_revision)?;
        return Ok(SavedInfo::changed(
            if switched_back {
                "插件已移除，并切回官方前端包；点「重启前端包」立即生效。"
            } else {
                "插件已移除。"
            },
            vec![ResourceKeyInfo {
                kind: "settings".into(),
                instance_id: None,
            }],
            Vec::new(),
        ));
    }
    Ok(SavedInfo::changed("插件已移除。", Vec::new(), Vec::new()))
}

#[tauri::command]
pub fn get_active_plugin_contributions(
    backend: State<'_, Backend>,
) -> Result<ActivePluginContributions, ApiError> {
    let enabled = backend
        .data
        .lock()
        .map(|data| data.state.config.enabled_plugins.clone())
        .unwrap_or_default();
    plugins::load_active_contributions(backend.config_dir(), &enabled)
        .map_err(|message| api_error("IO_ERROR", message, true))
}
