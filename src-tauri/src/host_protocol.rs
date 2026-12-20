//! 宿主自定义协议 `mcugl-host://`、内置 `liquid-rust` 运行时描述与主窗口初始化脚本。

/// 宿主内置弹窗专用自定义协议，与前端包 `dist/` 完全解耦。
pub(crate) const HOST_SCHEME: &str = "mcugl-host";

/// `liquid-rust` 宿主 WebGPU 运行时信息，注入到 `window.__MCUGL_LIQUID_GLASS__` 与 `kernel_manifest`。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiquidGlassRuntimeInfo {
    pub engine: &'static str,
    pub version: &'static str,
    pub backend: &'static str,
    pub module_url: String,
    pub wasm_url: String,
}

pub(crate) fn host_protocol_origin() -> String {
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{HOST_SCHEME}.localhost")
    } else {
        format!("{HOST_SCHEME}://localhost")
    }
}

pub(crate) fn liquid_glass_runtime_info() -> LiquidGlassRuntimeInfo {
    let origin = host_protocol_origin();
    LiquidGlassRuntimeInfo {
        engine: "liquid-rust",
        version: "0.2.6",
        backend: "webgpu",
        module_url: format!("{origin}/liquid-glass/liquid_glass.js"),
        wasm_url: format!("{origin}/liquid-glass/liquid_glass_bg.wasm"),
    }
}

/// 构造注入到每一个主窗口（官方与任意第三方前端包）的宿主初始化脚本：
/// 1. `Ctrl+/`（或 `Cmd+/`）打开「选择前端包」弹窗；
/// 2. 可配置的窗口级强制切回官方前端包快捷键（默认关闭，键位可调）；
/// 3. 首屏双帧确认与聚焦心跳上报（供看门狗实现卡死后重启自动退回官方包）。
pub(crate) fn build_host_init_script(escape_enabled: bool, escape_shortcut: &str) -> String {
    let shortcut_json =
        serde_json::to_string(escape_shortcut).unwrap_or_else(|_| "\"Ctrl+Alt+C\"".to_string());
    let enabled_js = if escape_enabled { "true" } else { "false" };
    let liquid_glass_json =
        serde_json::to_string(&liquid_glass_runtime_info()).unwrap_or_else(|_| "null".to_string());
    format!(
        r#"(function(){{
  window.__MCUGL_ESCAPE_SHORTCUT__ = {{ enabled: {enabled_js}, shortcut: {shortcut_json} }};
  window.__MCUGL_LIQUID_GLASS__ = {liquid_glass_json};
  if (window.__MCUGL_HOST_SHORTCUTS__) return;
  window.__MCUGL_HOST_SHORTCUTS__ = true;

  function invokeHost(cmd) {{
    var internals = window.__TAURI_INTERNALS__;
    if (internals && typeof internals.invoke === "function") {{
      internals.invoke(cmd).catch(function(){{}});
    }}
  }}

  function matchesCombo(e, combo) {{
    if (!combo || typeof combo !== "string") return false;
    var parts = combo.split("+").map(function(s) {{ return s.trim(); }}).filter(Boolean);
    if (!parts.length) return false;
    var wantCtrl = false, wantAlt = false, wantShift = false, wantMeta = false;
    var mainKey = "";
    for (var i = 0; i < parts.length; i++) {{
      var upper = parts[i].toUpperCase();
      if (upper === "CTRL" || upper === "CONTROL") wantCtrl = true;
      else if (upper === "ALT" || upper === "OPTION") wantAlt = true;
      else if (upper === "SHIFT") wantShift = true;
      else if (upper === "META" || upper === "CMD" || upper === "COMMAND" || upper === "SUPER") wantMeta = true;
      else mainKey = parts[i];
    }}
    if (!mainKey) return false;
    if (!!e.ctrlKey !== wantCtrl || !!e.altKey !== wantAlt || !!e.shiftKey !== wantShift || !!e.metaKey !== wantMeta) {{
      return false;
    }}
    var target = mainKey.toUpperCase();
    var evKey = (e.key || "").toUpperCase();
    var evCode = (e.code || "").toUpperCase();
    if (target.length === 1 && target >= "A" && target <= "Z") {{
      return evCode === "KEY" + target || evKey === target;
    }}
    if (target.length === 1 && target >= "0" && target <= "9") {{
      return evCode === "DIGIT" + target || evKey === target;
    }}
    if (target === "/" || target === "SLASH") {{
      return e.key === "/" || e.code === "Slash" || e.code === "NumpadDivide";
    }}
    if (target === "SPACE" || target === " ") {{
      return e.key === " " || e.code === "Space";
    }}
    if (target === "ESC" || target === "ESCAPE") {{
      return evKey === "ESCAPE" || evCode === "ESCAPE";
    }}
    return evKey === target || evCode === target;
  }}

  window.addEventListener("keydown", function(e) {{
    if (e.repeat || window.__MCUGL_RECORDING_SHORTCUT__) return;
    var isSlash = e.key === "/" || e.code === "Slash" || e.code === "NumpadDivide";
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && isSlash) {{
      e.preventDefault();
      e.stopPropagation();
      invokeHost("open_frontend_switcher");
      return;
    }}
    var cfg = window.__MCUGL_ESCAPE_SHORTCUT__;
    if (cfg && cfg.enabled && matchesCombo(e, cfg.shortcut)) {{
      e.preventDefault();
      e.stopPropagation();
      invokeHost("trigger_escape_shortcut");
    }}
  }}, true);

  function confirmBoot() {{
    requestAnimationFrame(function() {{
      requestAnimationFrame(function() {{
        invokeHost("confirm_frontend_boot");
      }});
    }});
  }}
  if (document.readyState === "loading") {{
    document.addEventListener("DOMContentLoaded", confirmBoot, {{ once: true }});
  }} else {{
    confirmBoot();
  }}
  window.setInterval(function() {{
    if (document.visibilityState === "visible") {{
      invokeHost("frontend_heartbeat");
    }}
  }}, 3000);
}})();"#
    )
}

/// 宿主内置弹窗的自定义协议地址。
pub(crate) fn host_switcher_url() -> Result<tauri::Url, String> {
    let origin = host_protocol_origin();
    tauri::Url::parse(&format!("{origin}/switcher.html"))
        .map_err(|error| format!("构造选择窗口地址失败：{error}"))
}

fn guess_plugin_mime(path: &str) -> &'static str {
    match std::path::Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("html" | "htm") => "text/html; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn respond_plugin_asset(
    config_dir: &std::path::Path,
    enabled_plugins: &[String],
    rest: &str,
) -> tauri::http::Response<Vec<u8>> {
    let Some((identifier, rel_path)) = rest.split_once('/') else {
        return tauri::http::Response::builder()
            .status(404)
            .header("Content-Type", "text/plain; charset=utf-8")
            .body(b"Not Found".to_vec())
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()));
    };
    if !enabled_plugins.iter().any(|id| id == identifier) {
        return tauri::http::Response::builder()
            .status(403)
            .header("Content-Type", "text/plain; charset=utf-8")
            .body(b"Plugin Not Enabled".to_vec())
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()));
    }
    match crate::plugins::read_enabled_plugin_asset(config_dir, identifier, rel_path) {
        Ok(bytes) => tauri::http::Response::builder()
            .status(200)
            .header("Content-Type", guess_plugin_mime(rel_path))
            .header("Access-Control-Allow-Origin", "*")
            .header("Cross-Origin-Resource-Policy", "cross-origin")
            .header("Cache-Control", "no-store")
            .body(bytes)
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new())),
        Err(_) => tauri::http::Response::builder()
            .status(404)
            .header("Content-Type", "text/plain; charset=utf-8")
            .body(b"Not Found".to_vec())
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new())),
    }
}

/// 响应 `mcugl-host://` 宿主内置页面与资源，避免宿主弹窗、GPU 与插件脚本混入前端包 `dist/`。
pub(crate) fn respond_host_protocol(
    app: &tauri::AppHandle,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let path = request.uri().path();
    if let Some(rest) = path.strip_prefix("/plugins/")
        && let Some(backend) = tauri::Manager::try_state::<crate::state::Backend>(app)
    {
        let enabled = backend
            .data
            .lock()
            .map(|data| data.state.config.enabled_plugins.clone())
            .unwrap_or_default();
        return respond_plugin_asset(backend.config_dir(), &enabled, rest);
    }
    let (status, mime, body, cross_origin): (u16, &str, &[u8], bool) = match path {
        "/" | "/switcher.html" => (
            200,
            "text/html; charset=utf-8",
            include_bytes!("frontend_switcher.html"),
            false,
        ),
        "/official-manifest.json" => (
            200,
            "application/json; charset=utf-8",
            include_bytes!("../../public/frontend.json"),
            false,
        ),
        "/official-logo.svg" => (
            200,
            "image/svg+xml",
            include_bytes!("../../public/MCUGLogo.svg"),
            false,
        ),
        "/liquid-glass/liquid_glass.js" => (
            200,
            "application/javascript; charset=utf-8",
            include_bytes!("../liquid-glass-runtime/liquid_glass.js"),
            true,
        ),
        "/liquid-glass/liquid_glass_bg.wasm" => (
            200,
            "application/wasm",
            include_bytes!("../liquid-glass-runtime/liquid_glass_bg.wasm"),
            true,
        ),
        _ => (404, "text/plain; charset=utf-8", b"Not Found", false),
    };
    let mut builder = tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", mime);
    if cross_origin {
        builder = builder
            .header("Access-Control-Allow-Origin", "*")
            .header("Cross-Origin-Resource-Policy", "cross-origin")
            .header("Cache-Control", "public, max-age=31536000, immutable");
    }
    builder
        .body(body.to_vec())
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}
