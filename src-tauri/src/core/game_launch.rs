//! 从已解析的本地实例生成 Java 命令，准备原生库并启动子进程。

use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use regex::Regex;
use serde::Deserialize;
use tempfile::TempDir;

use super::{
    java_runtime::{JavaRuntime, strip_verbatim_prefix},
    launch_profile::{Argument, ArgumentValue, VersionProfile},
    vanilla_download::{Artifact, Library, Rule, library_path, maven_library_path, safe_component},
};

pub struct PlayerProfile {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
    pub user_type: String,
}

pub fn offline_profile(name: &str) -> io::Result<PlayerProfile> {
    if !(1..=16).contains(&name.len())
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "离线名称须为 1–16 位英文字母、数字或下划线。",
        ));
    }
    let mut uuid = md5::compute(format!("OfflinePlayer:{name}")).0;
    uuid[6] = (uuid[6] & 0x0f) | 0x30;
    uuid[8] = (uuid[8] & 0x3f) | 0x80;
    Ok(PlayerProfile {
        name: name.into(),
        uuid: uuid.iter().map(|byte| format!("{byte:02x}")).collect(),
        access_token: "0".into(),
        user_type: "legacy".into(),
    })
}

#[derive(Deserialize)]
struct LegacyIndex {
    #[serde(default, rename = "virtual")]
    virtual_assets: bool,
    #[serde(default)]
    map_to_resources: bool,
    objects: HashMap<String, LegacyAsset>,
}

#[derive(Deserialize)]
struct LegacyAsset {
    hash: String,
    size: u64,
}

pub struct LaunchOptions<'a> {
    pub root: &'a Path,
    pub version_dir: &'a Path,
    pub natives_fallback_dir: Option<&'a Path>,
    pub java: &'a JavaRuntime,
    pub player: &'a PlayerProfile,
    pub java_agent: Option<OsString>,
    pub ram_mb: u32,
    pub width: u32,
    pub height: u32,
    pub jvm_arguments: &'a str,
    pub window_title: &'a str,
    pub server: &'a str,
    pub full_screen: bool,
    pub auto_chinese: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SystemMemory {
    pub total_mb: u64,
    pub available_mb: u64,
}

pub(crate) fn system_memory() -> Option<SystemMemory> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        if ok != 0 && status.ullTotalPhys > 0 {
            const MIB: u64 = 1024 * 1024;
            return Some(SystemMemory {
                total_mb: status.ullTotalPhys / MIB,
                available_mb: status.ullAvailPhys / MIB,
            });
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        let content = fs::read_to_string("/proc/meminfo").ok()?;
        parse_proc_meminfo(&content)
    }
    #[cfg(target_os = "macos")]
    {
        let mut total: u64 = 0;
        let mut size = std::mem::size_of::<u64>();
        let name = b"hw.memsize\0";
        let rc = unsafe {
            libc::sysctlbyname(
                name.as_ptr().cast(),
                (&mut total as *mut u64).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        if rc == 0 && total > 0 {
            let total_mb = total / (1024 * 1024);
            return Some(SystemMemory {
                total_mb,
                available_mb: total_mb.saturating_mul(60) / 100,
            });
        }
        None
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

#[cfg(any(target_os = "linux", test))]
fn parse_proc_meminfo(content: &str) -> Option<SystemMemory> {
    let mut total_kb = None;
    let mut avail_kb = None;
    let mut free_kb = 0u64;
    let mut buffers_kb = 0u64;
    let mut cached_kb = 0u64;
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(val) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => total_kb = Some(val),
            "MemAvailable:" => avail_kb = Some(val),
            "MemFree:" => free_kb = val,
            "Buffers:" => buffers_kb = val,
            "Cached:" => cached_kb = val,
            _ => {}
        }
    }
    let total = total_kb.filter(|&v| v > 0)?;
    let avail = avail_kb.unwrap_or(free_kb + buffers_kb + cached_kb);
    Some(SystemMemory {
        total_mb: total / 1024,
        available_mb: avail / 1024,
    })
}

/// 根据开关、系统物理内存和加载器类型计算最终 `-Xmx`（MB）。
pub(crate) fn resolve_memory_mb(
    auto_memory: bool,
    configured_ram_mb: i64,
    loader: &str,
    memory: Option<SystemMemory>,
) -> (u32, Option<SystemMemory>) {
    let fallback = configured_ram_mb.clamp(512, 65536) as u32;
    if !auto_memory {
        return (fallback, None);
    }
    let Some(mem) = memory.filter(|m| m.total_mb > 0) else {
        return (fallback, None);
    };
    let reserve_mb = if mem.total_mb >= 16384 {
        4096
    } else if mem.total_mb >= 8192 {
        2048
    } else if mem.total_mb >= 4096 {
        1024
    } else {
        512
    };
    let is_vanilla = loader.trim().is_empty() || loader.eq_ignore_ascii_case("vanilla");
    let cap_mb = if is_vanilla { 4096 } else { 8192 };
    let ceiling_mb = (mem.total_mb.saturating_mul(60) / 100).min(cap_mb).max(512);
    let min_mb = if mem.total_mb >= 4096 { 1024 } else { 512 };
    let budget_mb = mem.available_mb.saturating_sub(reserve_mb);
    let chosen = budget_mb.min(ceiling_mb).max(min_mb).min(ceiling_mb);
    let stepped = ((chosen / 256) * 256).clamp(512, 65536) as u32;
    (stepped, Some(mem))
}

pub(crate) fn sanitize_window_title(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    let truncated: String = trimmed.chars().take(120).collect();
    (!truncated.is_empty()).then_some(truncated)
}

/// 在 Windows 上为目标游戏进程的可见顶层窗口应用自定义标题；若找到窗口则返回 `true`。
#[cfg(windows)]
pub(crate) fn apply_window_title(pid: u32, title: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
            IsWindowVisible, SetWindowTextW,
        },
    };
    let Some(clean) = sanitize_window_title(title) else {
        return false;
    };
    struct Context {
        pid: u32,
        wide: Vec<u16>,
        matched: bool,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        let ctx = unsafe { &mut *(lparam as *mut Context) };
        let mut win_pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut win_pid);
        }
        if win_pid != ctx.pid || unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        ctx.matched = true;
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        let mut current = vec![0u16; (len.max(0) as usize) + 1];
        let copied = unsafe { GetWindowTextW(hwnd, current.as_mut_ptr(), current.len() as i32) };
        let existing = &current[..copied.max(0) as usize];
        let desired = &ctx.wide[..ctx.wide.len().saturating_sub(1)];
        if existing != desired {
            unsafe {
                SetWindowTextW(hwnd, ctx.wide.as_ptr());
            }
        }
        1
    }
    let mut wide: Vec<u16> = clean.encode_utf16().collect();
    wide.push(0);
    let mut ctx = Context {
        pid,
        wide,
        matched: false,
    };
    unsafe {
        EnumWindows(Some(enum_proc), (&mut ctx as *mut Context) as LPARAM);
    }
    ctx.matched
}

#[cfg(not(windows))]
pub(crate) fn apply_window_title(_pid: u32, _title: &str) -> bool {
    false
}

pub struct PreparedLaunch {
    command: Command,
    natives: TempDir,
    language: Option<&'static str>,
}

/// 从游戏日志识别渲染线程或原生图形库已开始初始化。
pub(crate) struct LaunchLog {
    reader: File,
    tail: Vec<u8>,
}

impl LaunchLog {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            reader: File::open(path)?,
            tail: Vec::new(),
        })
    }

    pub(crate) fn ready(&mut self) -> io::Result<bool> {
        let mut buffer = [0; 16 * 1024];
        let read = self.reader.read(&mut buffer)?;
        self.tail.extend_from_slice(&buffer[..read]);
        let text = String::from_utf8_lossy(&self.tail).to_ascii_lowercase();
        let ready = ["[render thread/", "lwjgl version", "lwjgl openal"]
            .iter()
            .any(|marker| text.contains(marker));
        let keep = self.tail.len().saturating_sub(32);
        self.tail.drain(..keep);
        Ok(ready)
    }
}

impl PreparedLaunch {
    pub fn spawn(mut self, log_path: &Path) -> io::Result<(Child, TempDir)> {
        let log = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(log_path)
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("无法创建游戏日志文件 {}：{error}", log_path.display()),
                )
            })?;
        let stderr = log.try_clone()?;
        if let Some(language) = self.language
            && let Err(error) = set_language(self.command.get_current_dir().unwrap(), language)
        {
            // 若游戏目录受系统权限限制只读，自动设语言不应阻断游戏启动。
            eprintln!("[mcugl] 无法写入 options.txt 语言设置：{error}");
        }
        let program = self.command.get_program().to_string_lossy().into_owned();
        let cwd = self
            .command
            .get_current_dir()
            .map(|dir| dir.display().to_string())
            .unwrap_or_default();
        let child = self
            .command
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr))
            .spawn()
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("无法启动 Java 进程（{program}，工作目录：{cwd}）：{error}"),
                )
            })?;
        Ok((child, self.natives))
    }
}

pub(crate) fn prepare_launch(
    version: &VersionProfile,
    options: LaunchOptions<'_>,
) -> io::Result<PreparedLaunch> {
    let extra_jvm = parse_jvm_arguments(options.jvm_arguments)?;
    let platform = platform();
    let root = strip_verbatim_prefix(options.root);
    let version_dir = strip_verbatim_prefix(options.version_dir);
    let game_dir = resolve_game_dir(&root, &version_dir);
    ensure_game_dir_writable(&game_dir)?;
    let java_executable = strip_verbatim_prefix(&options.java.executable);
    let natives = create_natives_dir(&version_dir, options.natives_fallback_dir)?;
    let natives_path = strip_verbatim_prefix(natives.path());
    let assets = root.join("assets");
    let index_id = version.asset_id();
    if !safe_component(index_id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "资源索引 ID 无效。",
        ));
    }
    let game_assets = prepare_assets(&assets, index_id, &root)?;
    let mut jars = Vec::new();
    visit_libraries(version, &root, options.java, |path, _, native| {
        if native {
            extract_natives(&path, &natives_path)?;
        } else {
            jars.push(require_file(path)?);
        }
        Ok(())
    })?;
    let base_jar = require_file(
        root.join("versions")
            .join(&version.jar)
            .join(format!("{}.jar", version.jar)),
    )?;
    if !version.inherits
        || !version.libraries.iter().any(|library| {
            library.name.starts_with("net.minecraftforge:forge:")
                && library.name.ends_with(":client")
        })
    {
        jars.push(base_jar);
    }
    let classpath = env::join_paths(jars)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let mut fields = HashMap::<&str, OsString>::from([
        ("auth_player_name", options.player.name.clone().into()),
        ("auth_uuid", options.player.uuid.clone().into()),
        (
            "auth_access_token",
            options.player.access_token.clone().into(),
        ),
        ("auth_session", options.player.access_token.clone().into()),
        ("auth_xuid", "".into()),
        ("clientid", "".into()),
        ("user_type", options.player.user_type.clone().into()),
        ("user_properties", "{}".into()),
        ("profile_properties", "{}".into()),
        ("version_name", version.id.clone().into()),
        ("version_type", version.kind.clone().into()),
        ("game_directory", game_dir.as_os_str().into()),
        ("assets_root", assets.as_os_str().into()),
        ("game_assets", game_assets.into_os_string()),
        ("assets_index_name", index_id.into()),
        ("natives_directory", natives_path.as_os_str().into()),
        ("library_directory", root.join("libraries").into_os_string()),
        ("classpath", classpath),
        (
            "classpath_separator",
            if cfg!(windows) { ";" } else { ":" }.into(),
        ),
        ("launcher_name", "MCUGLauncher".into()),
        ("launcher_version", env!("CARGO_PKG_VERSION").into()),
        ("resolution_width", options.width.to_string().into()),
        ("resolution_height", options.height.to_string().into()),
    ]);
    let mut command = Command::new(&java_executable);
    command
        .current_dir(&game_dir)
        .arg(format!("-Xmx{}M", options.ram_mb));
    if let Some(title) = sanitize_window_title(options.window_title) {
        command.arg(format!("-Dminecraft.window.title={title}"));
    }
    command.args(options.java_agent.iter());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut game_args = if let Some(args) = &version.arguments {
        let mut jvm = resolve_arguments(&args.jvm, platform, options.java, &fields)?;
        if version.inherits && version.main_class == "cpw.mods.bootstraplauncher.BootstrapLauncher"
        {
            ignore_inherited_client(&mut jvm, &version.jar);
        }
        command.args(jvm).args(extra_jvm).arg(&version.main_class);
        resolve_arguments(&args.game, platform, options.java, &fields)?
    } else {
        let mut native_path = OsString::from("-Djava.library.path=");
        native_path.push(&natives_path);
        let mut legacy_jvm = vec![
            native_path,
            OsString::from("-cp"),
            fields.remove("classpath").unwrap(),
        ];
        ensure_macos_first_thread(&mut legacy_jvm, &extra_jvm, cfg!(target_os = "macos"));
        command
            .args(legacy_jvm)
            .args(extra_jvm)
            .arg(&version.main_class);
        let args = version
            .minecraft_arguments
            .as_deref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "版本缺少游戏启动参数。"))?;
        args.split_whitespace()
            .map(|arg| replace_fields(arg, &fields))
            .collect::<io::Result<_>>()?
    };
    append_game_options(&mut game_args, &options, has_quick_play(version))?;
    command.args(game_args);
    let legacy_language = version
        .jar
        .strip_prefix("1.")
        .and_then(|version| version.split('.').next())
        .and_then(|minor| minor.parse::<u32>().ok())
        .is_some_and(|minor| minor <= 10);
    let language = options
        .auto_chinese
        .then_some(if legacy_language { "zh_CN" } else { "zh_cn" });
    Ok(PreparedLaunch {
        command,
        natives,
        language,
    })
}

fn ensure_macos_first_thread(jvm: &mut Vec<OsString>, extra_jvm: &[String], is_macos: bool) {
    if is_macos
        && !jvm.iter().any(|arg| arg == "-XstartOnFirstThread")
        && !extra_jvm.iter().any(|arg| arg == "-XstartOnFirstThread")
    {
        jvm.insert(0, OsString::from("-XstartOnFirstThread"));
    }
}

/// Split arguments without going through a shell. Preserve Windows path separators.
pub(crate) fn parse_jvm_arguments(input: &str) -> io::Result<Vec<String>> {
    let mut args = Vec::new();
    let mut arg = String::new();
    let mut quote = None;
    for ch in input.chars() {
        match (quote, ch) {
            (_, '\0') => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "参数包含空字符。",
                ));
            }
            (Some(delimiter), ch) if ch == delimiter => quote = None,
            (None, '"' | '\'') => quote = Some(ch),
            (None, ch) if ch.is_whitespace() => {
                if !arg.is_empty() {
                    args.push(std::mem::take(&mut arg));
                }
            }
            _ => arg.push(ch),
        }
    }
    if quote.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "参数包含未闭合的引号。",
        ));
    }
    if !arg.is_empty() {
        args.push(arg);
    }
    Ok(args)
}

fn has_quick_play(version: &VersionProfile) -> bool {
    version.arguments.as_ref().is_some_and(|arguments| {
        arguments.game.iter().any(|argument| {
            matches!(argument, Argument::Conditional { rules, .. } if rules.iter().any(
                |rule| rule.features.get("is_quick_play_multiplayer") == Some(&true)
            ))
        })
    })
}

fn append_game_options(
    args: &mut Vec<OsString>,
    options: &LaunchOptions<'_>,
    quick_play: bool,
) -> io::Result<()> {
    for (flag, value) in [("--width", options.width), ("--height", options.height)] {
        if !args.iter().any(|arg| arg == flag) {
            args.extend([flag.into(), value.to_string().into()]);
        }
    }
    if options.full_screen && !args.iter().any(|arg| arg == "--fullscreen") {
        args.push("--fullscreen".into());
    }
    append_server(args, options.server, quick_play)
}

fn append_server(args: &mut Vec<OsString>, server: &str, quick_play: bool) -> io::Result<()> {
    let server = server.trim();
    if server.is_empty() {
        return Ok(());
    }
    let (host, port) = super::server_ping::parse_address(server)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    if quick_play {
        args.extend(["--quickPlayMultiplayer".into(), server.into()]);
    } else {
        args.extend(["--server".into(), host.into()]);
        if let Some(port) = port {
            args.extend(["--port".into(), port.to_string().into()]);
        }
    }
    Ok(())
}

fn set_language(root: &Path, language: &str) -> io::Result<()> {
    let path = root.join("options.txt");
    let original = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let line_ending = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut updated = String::with_capacity(original.len() + 16);
    for line in original.split_inclusive('\n') {
        if !line.starts_with("lang:") {
            updated.push_str(line);
        }
    }
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push_str(line_ending);
    }
    updated.push_str("lang:");
    updated.push_str(language);
    updated.push_str(line_ending);
    if updated == original {
        return Ok(());
    }
    let mut temporary = tempfile::NamedTempFile::new_in(root)?;
    temporary.write_all(updated.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod option_tests {
    use super::*;

    #[test]
    fn split_jvm_arguments_preserves_spaces_and_windows_paths() {
        assert_eq!(
            parse_jvm_arguments(r#"-ea -Dfolder="C:\Game Data\cache" '-Dlabel=two words'"#)
                .unwrap(),
            ["-ea", r"-Dfolder=C:\Game Data\cache", "-Dlabel=two words"]
        );
        assert!(parse_jvm_arguments(r#"-Dfolder="unclosed"#).is_err());
    }

    #[test]
    fn language_update_preserves_unrelated_options() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("options.txt");
        fs::write(&path, "version:1\r\nlang:en_us\r\nfullscreen:false\r\n").unwrap();
        set_language(root.path(), "zh_cn").unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "version:1\r\nfullscreen:false\r\nlang:zh_cn\r\n"
        );
    }

    #[test]
    fn direct_connect_preserves_ipv6_and_rejects_bad_ports() {
        for quick in [false, true] {
            let mut args = Vec::new();
            append_server(&mut args, " ", quick).unwrap();
            for bad in ["host:0", "host:65536", "[::1]junk", "host:x"] {
                assert!(append_server(&mut args, bad, quick).is_err());
            }
            assert!(args.is_empty());
            append_server(&mut args, " [::1]:65535 ", quick).unwrap();
            if quick {
                assert_eq!(args, ["--quickPlayMultiplayer", "[::1]:65535"])
            } else {
                assert_eq!(args, ["--server", "[::1]", "--port", "65535"])
            }
        }
        let mut args = Vec::new();
        append_server(&mut args, "example.org", false).unwrap();
        assert_eq!(args, ["--server", "example.org"]);
    }

    #[test]
    fn prepared_command_uses_instance_options_for_legacy_and_quick_play() {
        let root = TempDir::new().unwrap();
        let versions = root.path().join("versions");
        let indexes = root.path().join("assets").join("indexes");
        fs::create_dir_all(&indexes).unwrap();
        fs::write(indexes.join("legacy.json"), r#"{"objects":{}}"#).unwrap();
        let java = JavaRuntime {
            executable: root.path().join("custom-java"),
            major: 21,
            arch: "x86_64".into(),
            vendor: String::new(),
            os_version: String::new(),
        };
        let player = offline_profile("Player").unwrap();
        for (id, metadata, connection_args) in [
            (
                "1.19.4",
                serde_json::json!({"minecraftArguments": "--username ${auth_player_name}"}),
                vec!["--server", "example.org", "--port", "25566"],
            ),
            (
                "1.20.1",
                serde_json::json!({"arguments": {"jvm": ["-cp", "${classpath}"], "game": [{
                    "rules": [{"action": "allow", "features": {"is_quick_play_multiplayer": true}}],
                    "value": ["--quickPlayMultiplayer", "${quickPlayMultiplayer}"]
                }]}}),
                vec!["--quickPlayMultiplayer", "example.org:25566"],
            ),
        ] {
            let version_dir = versions.join(id);
            fs::create_dir_all(&version_dir).unwrap();
            let mut metadata = metadata;
            metadata["id"] = id.into();
            metadata["mainClass"] = "example.Main".into();
            fs::write(version_dir.join(format!("{id}.json")), metadata.to_string()).unwrap();
            fs::write(version_dir.join(format!("{id}.jar")), b"").unwrap();
            let version = VersionProfile::resolve(&versions, id).unwrap();
            let jar = root.path().join("认证 缓存").join("authlib-injector.jar");
            fs::create_dir_all(jar.parent().unwrap()).unwrap();
            fs::write(&jar, b"").unwrap();
            let url = "https://example.org/api/yggdrasil";
            let java_agent = super::super::external_auth::injector::java_agent_argument(&jar, url);
            let prepared = prepare_launch(
                &version,
                LaunchOptions {
                    root: root.path(),
                    version_dir: &version_dir,
                    natives_fallback_dir: None,
                    java: &java,
                    player: &player,
                    java_agent: Some(java_agent),
                    ram_mb: 4096,
                    width: 1280,
                    height: 720,
                    jvm_arguments: r#"-Dlabel="two words""#,
                    window_title: "MCUG Custom Title",
                    server: "example.org:25566",
                    full_screen: true,
                    auto_chinese: true,
                },
            )
            .unwrap();
            let args: Vec<_> = prepared
                .command
                .get_args()
                .map(|arg| arg.to_str().unwrap())
                .collect();
            assert_eq!(prepared.command.get_program(), java.executable.as_os_str());
            assert!(args.contains(&"-Xmx4096M"));
            assert!(args.contains(&"-Dminecraft.window.title=MCUG Custom Title"));
            assert!(jar.is_absolute());
            let agent = format!("-javaagent:{}={url}", jar.display());
            assert!(
                args.iter().position(|arg| *arg == agent.as_str()).unwrap()
                    < args.iter().position(|arg| *arg == "-cp").unwrap()
            );
            assert!(
                args.windows(2)
                    .any(|pair| pair == ["-Dlabel=two words", "example.Main"])
            );
            assert!(
                args.windows(4)
                    .any(|pair| pair == ["--width", "1280", "--height", "720"])
            );
            assert!(args.contains(&"--fullscreen"));
            assert!(args.ends_with(&connection_args));
            assert_eq!(prepared.language, Some("zh_cn"));
        }
    }
}

fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "osx"
    } else {
        env::consts::OS
    }
}

/// 启动与补全共用同一份库选择、路径解析和原生库架构规则。
pub(super) fn visit_libraries(
    version: &VersionProfile,
    root: &Path,
    java: &JavaRuntime,
    mut visit: impl FnMut(PathBuf, Option<&Artifact>, bool) -> io::Result<()>,
) -> io::Result<()> {
    let platform = platform();
    for library in launch_libraries(version, platform, java) {
        if let Some(artifact) = &library.downloads.artifact {
            let jar_path = if artifact.has_path() {
                library_path(artifact, root)?
            } else {
                maven_library_path(&library.name, None, root)?
            };
            visit(jar_path, Some(artifact), false)?;
        } else if library.natives.is_empty() && !library.name.trim().is_empty() {
            visit(maven_library_path(&library.name, None, root)?, None, false)?;
        }
        if let Some(classifier) = library.natives.get(platform) {
            let bits = if matches!(java.arch.as_str(), "x86" | "i386" | "i686" | "arm") {
                "32"
            } else {
                "64"
            };
            let classifier = classifier.replace("${arch}", bits);
            let native_path = if let Some(artifact) = library.downloads.classifiers.get(&classifier)
                && artifact.has_path()
            {
                library_path(artifact, root)?
            } else if !library.name.trim().is_empty() {
                maven_library_path(&library.name, Some(&classifier), root)?
            } else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("缺少原生库描述：{classifier}"),
                ));
            };
            visit(
                native_path,
                library.downloads.classifiers.get(&classifier),
                true,
            )?;
        }
    }

    Ok(())
}

fn launch_libraries<'a>(
    version: &'a VersionProfile,
    platform: &str,
    java: &JavaRuntime,
) -> Vec<&'a Library> {
    let allowed = version
        .libraries
        .iter()
        .filter(|library| allowed(library.rules.as_deref(), platform, java));
    let mut seen = HashSet::new();
    let mut selected: Vec<_> = allowed
        .rev()
        .filter(|library| library_key(&library.name).is_none_or(|key| seen.insert(key)))
        .collect();
    selected.reverse();
    selected
}

fn library_key(name: &str) -> Option<(&str, &str, &str, &str)> {
    let (coordinate, extension) = name.split_once('@').unwrap_or((name, "jar"));
    let mut parts = coordinate.split(':');
    let (group, artifact, _version) = (parts.next()?, parts.next()?, parts.next()?);
    let classifier = parts.next().unwrap_or_default();
    parts
        .next()
        .is_none()
        .then_some((group, artifact, classifier, extension))
}

fn allowed(rules: Option<&[Rule]>, platform: &str, java: &JavaRuntime) -> bool {
    rules.is_none_or(|rules| {
        rules
            .iter()
            .rev()
            .find(|rule| {
                rule.features
                    .iter()
                    .all(|(name, enabled)| (name == "has_custom_resolution") == *enabled)
                    && rule.os.as_ref().is_none_or(|os| {
                        os.name.as_deref().is_none_or(|name| name == platform)
                            && os.arch.as_deref().is_none_or(|arch| {
                                super::vanilla_download::arch_matches(arch, &java.arch)
                            })
                            && os.version.as_deref().is_none_or(|pattern| {
                                Regex::new(pattern)
                                    .is_ok_and(|regex| regex.is_match(&java.os_version))
                            })
                    })
            })
            .is_some_and(|rule| rule.action == "allow")
    })
}

fn resolve_arguments(
    args: &[Argument],
    platform: &str,
    java: &JavaRuntime,
    fields: &HashMap<&str, OsString>,
) -> io::Result<Vec<OsString>> {
    let mut output = Vec::new();
    for arg in args {
        match arg {
            Argument::Text(text) => output.push(replace_fields(text, fields)?),
            Argument::Conditional { rules, value } if allowed(Some(rules), platform, java) => {
                match value {
                    ArgumentValue::Text(text) => output.push(replace_fields(text, fields)?),
                    ArgumentValue::List(list) => {
                        for text in list {
                            output.push(replace_fields(text, fields)?);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(output)
}

fn ignore_inherited_client(args: &mut [OsString], jar_id: &str) {
    let jar = format!("{jar_id}.jar");
    if let Some(arg) = args.iter_mut().rev().find(|arg| {
        arg.to_str()
            .is_some_and(|value| value.starts_with("-DignoreList="))
    }) {
        let ignored = arg.to_str().unwrap().trim_start_matches("-DignoreList=");
        // BootstrapLauncher loads the patched client separately. Its list compares filenames.
        if !ignored.split(',').any(|entry| entry == jar) {
            if !ignored.is_empty() {
                arg.push(",");
            }
            arg.push(jar);
        }
    }
}

fn replace_fields(mut template: &str, fields: &HashMap<&str, OsString>) -> io::Result<OsString> {
    let mut result = OsString::new();
    while let Some((prefix, placeholder)) = template.split_once("${") {
        result.push(prefix);
        let (key, rest) = placeholder.split_once('}').ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Java 参数中的占位符缺少结束符。",
            )
        })?;
        let value = fields.get(key).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                format!("暂不支持启动参数 ${{{key}}}。"),
            )
        })?;
        result.push(value);
        template = rest;
    }
    result.push(template);
    Ok(result)
}

fn require_file(path: PathBuf) -> io::Result<PathBuf> {
    if path.is_file() {
        return Ok(path);
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("缺少游戏文件：{}。请检查实例安装。", path.display()),
    ))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<T> {
    let file = File::open(path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("无法打开文件 {}：{error}", path.display()),
        )
    })?;
    serde_json::from_reader(io::BufReader::new(file)).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}：{error}", path.display()),
        )
    })
}

fn prepare_assets(assets: &Path, id: &str, root: &Path) -> io::Result<PathBuf> {
    let index_path = assets.join("indexes").join(format!("{id}.json"));
    let index: LegacyIndex = read_json(&index_path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "缺少资源索引文件 {}，请先补全或重新下载该版本。",
                    index_path.display()
                ),
            )
        } else {
            error
        }
    })?;
    let virtual_dir = assets.join("virtual").join(id);
    let resources = root.join("resources");
    for (name, asset) in index.objects {
        if !name.split('/').all(safe_component)
            || asset.hash.len() != 40
            || !asset.hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "资源索引包含无效的路径或哈希。",
            ));
        }
        let source = assets
            .join("objects")
            .join(&asset.hash[..2])
            .join(&asset.hash);
        if !source
            .metadata()
            .is_ok_and(|info| info.is_file() && info.len() == asset.size)
        {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("资源文件 {name} 缺失或不完整，请检查实例安装。",),
            ));
        }
        for destination in [
            index.virtual_assets.then_some(&virtual_dir),
            index.map_to_resources.then_some(&resources),
        ]
        .into_iter()
        .flatten()
        {
            let target = destination.join(&name);
            if target
                .metadata()
                .is_ok_and(|info| info.is_file() && info.len() == asset.size)
            {
                continue;
            }
            fs::create_dir_all(target.parent().unwrap()).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("无法创建资源目录 {}：{error}", target.display()),
                )
            })?;
            fs::copy(&source, &target).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!(
                        "无法复制资源文件 {} -> {}：{error}",
                        source.display(),
                        target.display()
                    ),
                )
            })?;
        }
    }
    Ok(if index.virtual_assets {
        virtual_dir
    } else if index.map_to_resources {
        resources
    } else {
        assets.to_owned()
    })
}

/// 判断实例目录是否采用版本隔离（兼容 PCL2 / HMCL / Prism / 整合包常见目录结构）。
pub(crate) fn is_isolated_instance(version_dir: &Path) -> bool {
    let pcl_setup = version_dir.join("PCL").join("Setup.ini");
    if let Ok(content) = fs::read_to_string(&pcl_setup) {
        for line in content.lines() {
            let trimmed = line.trim();
            if let Some(value) = trimmed.strip_prefix("VersionArgumentIndieV2:") {
                // PCL2: 1 = 开启版本隔离，2 = 关闭版本隔离
                match value.trim() {
                    "1" => return true,
                    "2" => return false,
                    _ => {}
                }
            }
        }
    }
    [
        "mods",
        "config",
        "saves",
        "resourcepacks",
        "shaderpacks",
        "PCL",
    ]
    .iter()
    .any(|dir| version_dir.join(dir).is_dir())
        || ["options.txt", "hmclversion.cfg"]
            .iter()
            .any(|file| version_dir.join(file).is_file())
}

pub(crate) fn resolve_game_dir(root: &Path, version_dir: &Path) -> PathBuf {
    if is_isolated_instance(version_dir) {
        version_dir.to_path_buf()
    } else {
        root.to_path_buf()
    }
}

fn ensure_game_dir_writable(game_dir: &Path) -> io::Result<()> {
    match tempfile::Builder::new()
        .prefix(".mcug-write-probe-")
        .tempfile_in(game_dir)
    {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "游戏目录 {} 无写入权限（拒绝访问）。如果你是在受限/沙箱终端中运行启动器，请改在系统普通终端运行，或检查目录权限。",
                game_dir.display()
            ),
        )),
        Err(error) => Err(io::Error::new(
            error.kind(),
            format!("无法写入游戏目录 {}：{error}", game_dir.display()),
        )),
    }
}

/// 创建原生库临时解压目录。
///
/// 优先放在实例目录下；若实例目录位于受 Windows 权限/防勒索保护的路径
/// （例如 `%APPDATA%\.minecraft\versions\...` 返回 `os error 5`），
/// 则依次回退到启动器可写数据目录和系统临时目录。
fn create_natives_dir(version_dir: &Path, fallback_dir: Option<&Path>) -> io::Result<TempDir> {
    match tempfile::Builder::new()
        .prefix(".mcug-natives-")
        .tempdir_in(version_dir)
    {
        Ok(dir) => Ok(dir),
        Err(primary_error) => {
            eprintln!(
                "[mcugl] 无法在实例目录 {} 创建原生库临时目录（{primary_error}），尝试回退目录。",
                version_dir.display()
            );
            if let Some(fallback) = fallback_dir
                && fs::create_dir_all(fallback).is_ok()
                && let Ok(dir) = tempfile::Builder::new()
                    .prefix("mcug-natives-")
                    .tempdir_in(fallback)
            {
                return Ok(dir);
            }
            tempfile::Builder::new()
                .prefix("mcug-natives-")
                .tempdir()
                .map_err(|_| primary_error)
        }
    }
}

fn extract_natives(path: &Path, destination: &Path) -> io::Result<()> {
    let file = File::open(path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("缺少原生库文件 {}：{error}", path.display()),
        )
    })?;
    let mut archive = zip::ZipArchive::new(file)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(path) = entry.enclosed_name() else {
            continue;
        };
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !entry.is_file()
            || !safe_component(name)
            || ![".dll", ".so", ".dylib", ".jnilib"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
        {
            continue;
        }
        const MAX_NATIVE_BYTES: u64 = 128 * 1024 * 1024;
        if entry.size() > MAX_NATIVE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "原生库文件超过大小限制。",
            ));
        }
        let expected = entry.size();
        let dest_path = destination.join(name);
        let mut file = File::create(&dest_path).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("无法解压原生库 {}：{error}", dest_path.display()),
            )
        })?;
        if io::copy(&mut entry.by_ref().take(expected + 1), &mut file)? != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "原生库解压大小与索引不符。",
            ));
        }
    }
    Ok(())
}

/// 从游戏输出日志末尾提取最关键的崩溃原因，便于在 toast 中直接展示。
pub(crate) fn diagnose_crash_log(path: &Path, access_token: Option<&str>) -> Option<String> {
    const MAX_READ_BYTES: u64 = 128 * 1024;
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok().map(|meta| meta.len()).unwrap_or(0);
    if len > MAX_READ_BYTES {
        let _ = file.seek(SeekFrom::Start(len - MAX_READ_BYTES));
    }
    let mut bytes = Vec::new();
    file.take(MAX_READ_BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let text = if len > MAX_READ_BYTES && access_token.is_some() {
        // The first line can begin in the middle of a token after tail truncation.
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        &text
    };
    match access_token {
        Some(token) => diagnose_crash_text(&text.replace(token, "[redacted]")),
        None => diagnose_crash_text(text),
    }
}

fn diagnose_crash_text(text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }

    // 1. 文件/目录权限拒绝（如 AppData / 受控文件夹 / 只读目录）
    for line in &lines {
        if let Some((_, rest)) = line.split_once("AccessDeniedException:") {
            let target = truncate_reason(rest.trim(), 96);
            return Some(if target.is_empty() {
                "游戏目录无写入权限（AccessDeniedException），请检查目录权限或更换游戏目录".into()
            } else {
                format!("游戏目录无写入权限（拒绝访问：{target}），请检查目录权限或更换游戏目录")
            });
        }
        if let Some((_, rest)) = line.split_once("Could not create directory ") {
            let target = truncate_reason(rest.trim(), 96);
            return Some(format!(
                "无法创建游戏目录（{target}），请检查目录写入权限或更换游戏目录"
            ));
        }
    }

    // 2. 内存不足
    if lines.iter().any(|line| {
        line.contains("OutOfMemoryError")
            || line.contains("Could not reserve enough space")
            || line.contains("There is insufficient memory")
    }) {
        return Some(
            "内存不足（OutOfMemoryError），请在启动设置中调大最大内存或关闭其他程序".into(),
        );
    }

    // 3. Java 版本不兼容
    if lines.iter().any(|line| {
        line.contains("UnsupportedClassVersionError")
            || line.contains("has been compiled by a more recent version of the Java Runtime")
    }) {
        return Some(
            "Java 版本不兼容（UnsupportedClassVersionError），请切换到该版本要求的 Java".into(),
        );
    }

    // 4. 无效 JVM 参数
    for line in &lines {
        if let Some((_, opt)) = line
            .split_once("Unrecognized option:")
            .or_else(|| line.split_once("Unrecognized VM option"))
        {
            let opt = truncate_reason(opt.trim(), 60);
            return Some(if opt.is_empty() {
                "JVM 启动参数无效，请检查自定义 JVM 参数".into()
            } else {
                format!("JVM 启动参数无效（{opt}），请检查自定义 JVM 参数")
            });
        }
    }

    // 5. 模组冲突或缺少前置
    if lines.iter().any(|line| {
        line.contains("ModResolutionException")
            || line.contains("Incompatible mods found")
            || line.contains("Missing or unsupported mandatory dependencies")
            || line.contains("ModLoadingException")
    }) {
        return Some("模组加载冲突或缺少前置模组，请检查已安装的模组".into());
    }

    // 6. 显卡 / OpenGL / GLFW / SDL 初始化失败
    if lines.iter().any(|line| {
        line.contains("GLFW error")
            || line.contains("Pixel format not accelerated")
            || line.contains("Couldn't set pixel format")
            || line.contains("No OpenGL context")
            || line.contains("Failed to create window")
    }) {
        return Some("显卡驱动或图形界面（OpenGL/GLFW）初始化失败，请更新显卡驱动".into());
    }

    // 7. 缺少主类或依赖
    for line in &lines {
        if line.contains("Could not find or load main class")
            || line.contains("ClassNotFoundException:")
            || line.contains("NoClassDefFoundError:")
        {
            return Some(format!(
                "缺少主类或运行库（{}），请检查实例完整性",
                truncate_reason(line, 96)
            ));
        }
    }

    // 8. 兜底：提取最后一条 Caused by，或 Crash Report 中的异常首行
    if let Some(caused) = lines
        .iter()
        .rev()
        .find_map(|line| line.strip_prefix("Caused by:").map(str::trim))
        .filter(|value| !value.is_empty())
    {
        return Some(truncate_reason(caused, 110));
    }

    for window in lines.windows(2) {
        if window[0].starts_with("Description:") && !window[1].starts_with("--") {
            return Some(truncate_reason(window[1], 110));
        }
    }

    None
}

fn truncate_reason(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_ignore_list_contains_the_actual_client_filename_once() {
        let mut args = [
            OsString::from("-DignoreList=old-list"),
            OsString::from("-DignoreList=client-extra,neoforge-21.4.161.jar"),
        ];
        ignore_inherited_client(&mut args, "1.21.4");
        ignore_inherited_client(&mut args, "1.21.4");
        assert_eq!(args[0], "-DignoreList=old-list");
        assert_eq!(
            args[1],
            "-DignoreList=client-extra,neoforge-21.4.161.jar,1.21.4.jar"
        );
    }

    #[test]
    fn natives_dir_falls_back_when_version_dir_is_not_writable() {
        let root = TempDir::new().unwrap();
        let blocked = root.path().join("blocked-version-dir");
        fs::write(&blocked, b"not-a-directory").unwrap();
        let fallback = root.path().join("fallback-natives");

        let natives = create_natives_dir(&blocked, Some(&fallback)).unwrap();
        assert!(natives.path().starts_with(&fallback));
        assert!(natives.path().is_dir());
    }

    #[test]
    fn diagnoses_common_minecraft_crash_reasons() {
        let access_denied = "Caused by: java.nio.file.AccessDeniedException: C:\\Users\\Ecmon\\AppData\\Roaming\\.minecraft\\downloads\n";
        let reason = diagnose_crash_text(access_denied).unwrap();
        assert!(reason.contains("游戏目录无写入权限"));
        assert!(reason.contains("downloads"));

        let oom = "java.lang.OutOfMemoryError: Java heap space\n";
        assert!(diagnose_crash_text(oom).unwrap().contains("内存不足"));

        let bad_java = "java.lang.UnsupportedClassVersionError: net/minecraft/client/main/Main has been compiled by a more recent version of the Java Runtime\n";
        assert!(
            diagnose_crash_text(bad_java)
                .unwrap()
                .contains("Java 版本不兼容")
        );
    }

    #[test]
    fn resolves_maven_only_libraries_without_downloads_field() {
        let root = TempDir::new().unwrap();
        let path =
            maven_library_path("net.fabricmc:fabric-loader:0.16.10", None, root.path()).unwrap();
        assert_eq!(
            path,
            root.path()
                .join("libraries/net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar")
        );
        let native = maven_library_path(
            "org.lwjgl:lwjgl:3.3.3",
            Some("natives-windows"),
            root.path(),
        )
        .unwrap();
        assert_eq!(
            native,
            root.path()
                .join("libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar")
        );
    }

    #[test]
    fn detects_isolated_instances_and_respects_pcl_setup() {
        let root = TempDir::new().unwrap();
        let plain = root.path().join("versions/1.21.4");
        fs::create_dir_all(&plain).unwrap();
        assert_eq!(resolve_game_dir(root.path(), &plain), root.path());

        let modded = root.path().join("versions/Fabulously Optimized-26.3");
        fs::create_dir_all(modded.join("mods")).unwrap();
        assert_eq!(resolve_game_dir(root.path(), &modded), modded);

        let pcl_disabled = root.path().join("versions/pcl-shared");
        fs::create_dir_all(pcl_disabled.join("PCL")).unwrap();
        fs::create_dir_all(pcl_disabled.join("mods")).unwrap();
        fs::write(
            pcl_disabled.join("PCL/Setup.ini"),
            "VersionArgumentIndieV2:2\n",
        )
        .unwrap();
        assert_eq!(resolve_game_dir(root.path(), &pcl_disabled), root.path());
    }

    #[test]
    fn auto_memory_scales_with_system_ram_and_loader() {
        // Disabled auto_memory uses configured value.
        let (ram, info) = resolve_memory_mb(
            false,
            3072,
            "fabric",
            Some(SystemMemory {
                total_mb: 32768,
                available_mb: 24576,
            }),
        );
        assert_eq!(ram, 3072);
        assert!(info.is_none());

        // High RAM: vanilla caps at 4096 MB, modded caps at 8192 MB.
        let high = Some(SystemMemory {
            total_mb: 32768,
            available_mb: 20480,
        });
        assert_eq!(resolve_memory_mb(true, 2048, "vanilla", high).0, 4096);
        assert_eq!(resolve_memory_mb(true, 2048, "neoforge", high).0, 8192);

        // Mid RAM (16 GB total, 10 GB avail) leaves 4 GB OS headroom => 6144 MB.
        let mid = Some(SystemMemory {
            total_mb: 16384,
            available_mb: 10240,
        });
        assert_eq!(resolve_memory_mb(true, 2048, "fabric", mid).0, 6144);

        // Low RAM (4 GB total, 2 GB avail) => 1024 MB.
        let low = Some(SystemMemory {
            total_mb: 4096,
            available_mb: 2048,
        });
        assert_eq!(resolve_memory_mb(true, 4096, "vanilla", low).0, 1024);

        // Missing probe falls back to configured value.
        assert_eq!(resolve_memory_mb(true, 3072, "fabric", None).0, 3072);
    }

    #[test]
    fn sanitizes_window_title_and_rejects_control_chars() {
        assert_eq!(
            sanitize_window_title("  MCUG 1.21.4  ").as_deref(),
            Some("MCUG 1.21.4")
        );
        assert!(sanitize_window_title("   ").is_none());
        assert!(sanitize_window_title("bad\ntitle").is_none());
        assert!(sanitize_window_title("bad\0title").is_none());
    }

    #[test]
    fn parses_linux_proc_meminfo_and_adds_macos_first_thread_flag() {
        let sample = "MemTotal:       16384000 kB\nMemFree:         2048000 kB\nMemAvailable:   10240000 kB\n";
        let mem = parse_proc_meminfo(sample).unwrap();
        assert_eq!(mem.total_mb, 16000);
        assert_eq!(mem.available_mb, 10000);

        let fallback = "MemTotal:        8192000 kB\nMemFree:         1024000 kB\nBuffers:          512000 kB\nCached:          2560000 kB\n";
        let mem_fb = parse_proc_meminfo(fallback).unwrap();
        assert_eq!(mem_fb.total_mb, 8000);
        assert_eq!(mem_fb.available_mb, 4000);

        let mut args = vec![OsString::from("-cp")];
        ensure_macos_first_thread(&mut args, &[], true);
        assert_eq!(args[0], "-XstartOnFirstThread");
        // Does not duplicate if user already supplied it.
        let mut args2 = vec![OsString::from("-cp")];
        ensure_macos_first_thread(&mut args2, &["-XstartOnFirstThread".into()], true);
        assert_eq!(args2.len(), 1);
        // Not added on non-macOS.
        let mut args3 = vec![OsString::from("-cp")];
        ensure_macos_first_thread(&mut args3, &[], false);
        assert_eq!(args3.len(), 1);
    }
}
