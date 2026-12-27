//! 窗口圆角自适应检测与应用：
//! - macOS：系统原生圆角，无需干预；
//! - Windows 11 (Build >= 22000)：优先通过 DWM `DWMWA_WINDOW_CORNER_PREFERENCE` 启用原生圆角，
//!   避免开启透明窗口带来的投影/贴边分屏退化；
//! - Windows 10 (Build < 22000)：系统无默认圆角，按需开启透明窗口交由前端自绘圆角；
//! - Linux：无边框 CSD 窗口在 GNOME / KDE / Xfce / Sway 等环境下默认无系统圆角，
//!   对支持透明合成的环境启用前端自绘圆角（Hyprland 已配系统圆角时自动避让；裸 X11 保持直角避免黑角）。

use tauri::WebviewWindow;

/// 主窗口圆角模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowCornerMode {
    /// 由系统或窗口管理器提供原生圆角。
    Native,
    /// 系统未提供默认圆角，且合成器支持透明：由前端自绘圆角与细描边。
    Custom,
    /// 不支持透明合成，保持直角避免出现黑角。
    Square,
}

impl WindowCornerMode {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Custom => "custom",
            Self::Square => "square",
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub(crate) const fn needs_transparent_window(self) -> bool {
        matches!(self, Self::Custom)
    }
}

/// 检测当前运行环境应采用的窗口圆角策略。
/// `custom_chrome` 为 `false`（带系统标题栏的第三方前端窗口）时始终交由系统处理。
pub(crate) fn detect_corner_mode(custom_chrome: bool) -> WindowCornerMode {
    if !custom_chrome {
        return WindowCornerMode::Native;
    }

    if let Some(overridden) = env_override() {
        return overridden;
    }

    detect_platform_mode()
}

/// 构造注入到前端首帧前的圆角模式脚本。
pub(crate) fn build_corner_init_script(mode: WindowCornerMode) -> String {
    let value = mode.as_str();
    format!(
        r#"(function(){{
  var mode = "{value}";
  window.__MCUGL_WINDOW_CORNERS__ = mode;
  function apply() {{
    if (document.documentElement) {{
      document.documentElement.dataset.windowCorners = mode;
    }}
  }}
  apply();
  if (!document.documentElement) {{
    document.addEventListener("DOMContentLoaded", apply, {{ once: true }});
  }}
}})();"#,
    )
}

/// 建窗完成后应用原生圆角（目前用于 Windows 11 DWM）。
pub(crate) fn apply_native_corners(window: &WebviewWindow, mode: WindowCornerMode) {
    if mode != WindowCornerMode::Native {
        return;
    }
    #[cfg(windows)]
    apply_windows_dwm_round(window);
    #[cfg(not(windows))]
    let _ = window;
}

fn env_override() -> Option<WindowCornerMode> {
    let raw = std::env::var("MCUGL_WINDOW_CORNERS").ok()?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "native" => Some(WindowCornerMode::Native),
        "custom" => Some(WindowCornerMode::Custom),
        "square" | "none" | "off" => Some(WindowCornerMode::Square),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn detect_platform_mode() -> WindowCornerMode {
    WindowCornerMode::Native
}

#[cfg(windows)]
fn detect_platform_mode() -> WindowCornerMode {
    if windows_build_number().is_some_and(|build| build >= 22000) {
        WindowCornerMode::Native
    } else {
        WindowCornerMode::Custom
    }
}

#[cfg(windows)]
fn windows_build_number() -> Option<u32> {
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(version_information: *mut OSVERSIONINFOW) -> i32;
    }

    let mut info: OSVERSIONINFOW = unsafe { std::mem::zeroed() };
    info.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
    let status = unsafe { RtlGetVersion(&mut info) };
    (status == 0).then_some(info.dwBuildNumber)
}

#[cfg(windows)]
fn apply_windows_dwm_round(window: &WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };

    if let Ok(hwnd) = window.hwnd() {
        let preference = DWMWCP_ROUND as u32;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd.0,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&preference as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

#[cfg(target_os = "linux")]
fn detect_platform_mode() -> WindowCornerMode {
    // Hyprland 等合成器可能会对全部窗口统一裁切圆角；若已配置正数圆角则交由合成器处理，避免双重圆角。
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|v| !v.is_empty()) {
        if hyprland_has_rounding() {
            return WindowCornerMode::Native;
        }
        return WindowCornerMode::Custom;
    }

    // Wayland 合成器天然支持透明通道，且 Mutter / KWin / Sway 等默认不对无边框 CSD 窗口裁圆角。
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE")
            .map(|v| v.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false);
    if is_wayland {
        return WindowCornerMode::Custom;
    }

    // X11 下仅在已知自带合成器的桌面环境中启用透明自绘圆角，裸 WM 保持直角避免黑角。
    if is_known_composited_x11_desktop() {
        WindowCornerMode::Custom
    } else {
        WindowCornerMode::Square
    }
}

#[cfg(target_os = "linux")]
fn hyprland_has_rounding() -> bool {
    let Ok(output) = std::process::Command::new("hyprctl")
        .args(["getoption", "decoration:rounding"])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_hyprland_rounding(&stdout).is_some_and(|radius| radius > 0)
}

#[cfg(any(target_os = "linux", test))]
fn parse_hyprland_rounding(stdout: &str) -> Option<i32> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("int:") {
            return rest.trim().parse::<i32>().ok();
        }
    }
    None
}

#[cfg(any(target_os = "linux", test))]
fn desktop_tokens_imply_compositor(xdg_desktop: &str, desktop_session: &str) -> bool {
    const COMPOSITED_DESKTOPS: &[&str] = &[
        "gnome",
        "ubuntu",
        "kde",
        "plasma",
        "xfce",
        "cinnamon",
        "x-cinnamon",
        "budgie",
        "deepin",
        "dde",
        "pantheon",
        "mate",
        "cosmic",
        "ukui",
        "cutefish",
    ];
    let combined = format!("{xdg_desktop}:{desktop_session}").to_ascii_lowercase();
    combined
        .split([':', ';', ' ', '-', '_'])
        .filter(|token| !token.is_empty())
        .any(|token| COMPOSITED_DESKTOPS.contains(&token))
}

#[cfg(target_os = "linux")]
fn is_known_composited_x11_desktop() -> bool {
    let xdg = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let session = std::env::var("DESKTOP_SESSION").unwrap_or_default();
    desktop_tokens_imply_compositor(&xdg, &session)
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn detect_platform_mode() -> WindowCornerMode {
    WindowCornerMode::Square
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hyprland_rounding_output() {
        assert_eq!(parse_hyprland_rounding("int: 10\nset: true\n"), Some(10));
        assert_eq!(parse_hyprland_rounding("int: 0\nset: false\n"), Some(0));
        assert_eq!(parse_hyprland_rounding("unknown"), None);
    }

    #[test]
    fn recognizes_composited_x11_desktops_and_skips_bare_wms() {
        assert!(desktop_tokens_imply_compositor("ubuntu:GNOME", "ubuntu"));
        assert!(desktop_tokens_imply_compositor("KDE", "plasma"));
        assert!(desktop_tokens_imply_compositor("XFCE", "xfce"));
        assert!(!desktop_tokens_imply_compositor("i3", "i3"));
        assert!(!desktop_tokens_imply_compositor("", "openbox"));
    }

    #[test]
    fn non_custom_chrome_always_uses_native_mode() {
        assert_eq!(detect_corner_mode(false), WindowCornerMode::Native);
    }
}
