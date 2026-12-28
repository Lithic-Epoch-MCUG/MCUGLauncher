//! 探测和选择本机 Java。探测命令应在后台线程运行。

use std::{
    collections::HashSet,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use super::{
    file_download::{DownloadClient, task},
    java_install::{install_java, managed, verify_home},
    paths::display_path,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaRuntime {
    pub executable: PathBuf,
    pub major: u32,
    pub arch: String,
    pub vendor: String,
    pub os_version: String,
}

/// 规范化路径并去除 Windows `\\?\` 前缀。
///
/// 对 `AppData\Local\Packages\...`、重解析点或受限父目录调用 `canonicalize()`
/// 可能返回 `os error 5`（拒绝访问），此时回退到原路径而不是直接失败。
pub(crate) fn normalize_path(path: &Path) -> PathBuf {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    strip_verbatim_prefix(&resolved)
}

pub(crate) fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    PathBuf::from(display_path(path))
}

fn dedup_key(path: &Path) -> String {
    let text = display_path(path);
    #[cfg(windows)]
    {
        text.replace('/', "\\").to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        text
    }
}

/// 在 Windows 上，`javaw.exe` 属于 GUI 子系统，执行 `-XshowSettings:properties -version`
/// 可能不会向 stdout/stderr 输出任何内容；探测阶段优先借用同目录的 `java.exe`。
fn probe_executable_for(executable: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        if executable
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("javaw.exe"))
        {
            let sibling = executable.with_file_name("java.exe");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    executable.to_path_buf()
}

pub fn detect_java(executable: &Path) -> io::Result<JavaRuntime> {
    let executable = normalize_path(executable);
    if !executable.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("找不到 Java 可执行文件：{}", executable.display()),
        ));
    }
    let probe = probe_executable_for(&executable);
    let mut command = Command::new(&probe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output = command
        .args(["-XshowSettings:properties", "-version"])
        .output()
        .map_err(|error| {
            if error.kind() == io::ErrorKind::PermissionDenied {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "无权执行该 Java（可能受系统或 AppData/UWP 目录权限限制）：{}",
                        executable.display()
                    ),
                )
            } else {
                error
            }
        })?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "Java 检测失败：{}",
            executable.display()
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let property = |key: &str| {
        stderr
            .lines()
            .chain(stdout.lines())
            .filter_map(|line| line.trim().split_once(" = "))
            .find_map(|(name, value)| (name == key).then_some(value))
            .unwrap_or_default()
            .to_owned()
    };
    let mut version = property("java.version");
    let mut arch = property("os.arch");
    let mut vendor = property("java.vendor");
    let os_version = property("os.version");

    // 兜底：部分精简/GUI 构建（例如只有 javaw.exe 时）可能不打印 properties，回退读取 release 文件。
    if java_major(&version).is_none()
        && let Some(release) = read_release_metadata(&executable)
    {
        if !release.version.is_empty() {
            version = release.version;
        }
        if arch.is_empty() {
            arch = release.arch;
        }
        if vendor.is_empty() {
            vendor = release.vendor;
        }
    }

    let major = java_major(&version)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "无法识别 Java 主版本。"))?;
    Ok(JavaRuntime {
        executable,
        major,
        arch,
        vendor,
        os_version,
    })
}

struct ReleaseMetadata {
    version: String,
    arch: String,
    vendor: String,
}

fn read_release_metadata(executable: &Path) -> Option<ReleaseMetadata> {
    let home = executable.parent()?.parent()?;
    let text = fs::read_to_string(home.join("release")).ok()?;
    Some(parse_release_file(&text))
}

fn parse_release_file(text: &str) -> ReleaseMetadata {
    let mut version = String::new();
    let mut arch = String::new();
    let mut vendor = String::new();
    for line in text.lines() {
        let Some((key, raw_value)) = line.trim().split_once('=') else {
            continue;
        };
        let value = raw_value.trim().trim_matches('"');
        match key.trim() {
            "JAVA_VERSION" => version = value.to_owned(),
            "OS_ARCH" => arch = value.to_owned(),
            "IMPLEMENTOR" => vendor = value.to_owned(),
            _ => {}
        }
    }
    ReleaseMetadata {
        version,
        arch,
        vendor,
    }
}

pub(super) fn java_major(version: &str) -> Option<u32> {
    let number = version.strip_prefix("1.").unwrap_or(version);
    let end = number
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(number.len());
    number[..end].parse().ok()
}

pub(super) fn managed_java_executable(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("jre.bundle/Contents/Home/bin/java")
    } else {
        home.join(if cfg!(windows) {
            "bin/java.exe"
        } else {
            "bin/java"
        })
    }
}

/// Java 与 Rust 对同一处理器使用不同名称。
pub(super) fn native_arch(arch: &str) -> bool {
    match arch.trim().to_ascii_lowercase().as_str() {
        "amd64" | "x86_64" | "x64" => cfg!(target_arch = "x86_64"),
        "aarch64" | "arm64" => cfg!(target_arch = "aarch64"),
        "x86" | "i386" | "i486" | "i586" | "i686" => cfg!(target_arch = "x86"),
        value => value == env::consts::ARCH,
    }
}

fn java_executable_name() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

fn push_home_candidates(home: &Path, out: &mut Vec<PathBuf>) {
    let name = java_executable_name();
    let direct = home.join("bin").join(name);
    if direct.is_file() {
        out.push(direct);
        return;
    }
    let in_dir = home.join(name);
    if in_dir.is_file() {
        out.push(in_dir);
        return;
    }
    let embedded_jre = home.join("jre").join("bin").join(name);
    if embedded_jre.is_file() {
        out.push(embedded_jre);
        #[cfg(target_os = "macos")]
        return;
    }
    #[cfg(target_os = "macos")]
    {
        for suffix in [
            "Contents/Home/bin/java",
            "jre.bundle/Contents/Home/bin/java",
        ] {
            let candidate = home.join(suffix);
            if candidate.is_file() {
                out.push(candidate);
                return;
            }
        }
    }
}

/// 在受限深度内递归查找 `<dir>/bin/java(.exe)`，跳过 JDK 内部子目录以保持扫描快速。
fn collect_java_in_dir(dir: &Path, max_depth: usize, out: &mut Vec<PathBuf>) {
    if !dir.is_dir() {
        return;
    }
    let before = out.len();
    push_home_candidates(dir, out);
    // 已在当前目录找到 bin/java，无需继续深入该 JDK 的 lib/include/jmods 等内部目录。
    if out.len() > before || max_depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let lower = name.to_string_lossy().to_ascii_lowercase();
        if lower.starts_with(".mcug-java-") {
            continue;
        }
        if matches!(
            lower.as_str(),
            "bin" | "lib" | "include" | "jmods" | "conf" | "legal" | "demo" | "man" | "sample"
        ) {
            continue;
        }
        collect_java_in_dir(&entry.path(), max_depth - 1, out);
    }
}

fn is_likely_java_folder(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "java",
        "jdk",
        "jre",
        "jvm",
        "temurin",
        "adoptium",
        "adoptopenjdk",
        "zulu",
        "azul",
        "corretto",
        "liberica",
        "bellsoft",
        "graal",
        "semeru",
        "sapmachine",
        "oracle",
        "openjdk",
        "microsoft",
        "dragonwell",
        "kona",
        "bisheng",
        "jetbrains",
        "jbr",
        "runtime",
    ]
    .iter()
    .any(|keyword| lower.contains(keyword))
}

#[cfg(windows)]
fn collect_windows_registry_homes() -> Vec<PathBuf> {
    use std::os::windows::process::CommandExt;

    const KEYS: &[&str] = &[
        r"HKLM\SOFTWARE\JavaSoft\Java Runtime Environment",
        r"HKLM\SOFTWARE\JavaSoft\Java Development Kit",
        r"HKLM\SOFTWARE\JavaSoft\JDK",
        r"HKLM\SOFTWARE\JavaSoft\JRE",
        r"HKLM\SOFTWARE\WOW6432Node\JavaSoft\Java Runtime Environment",
        r"HKLM\SOFTWARE\WOW6432Node\JavaSoft\Java Development Kit",
        r"HKLM\SOFTWARE\WOW6432Node\JavaSoft\JDK",
        r"HKLM\SOFTWARE\AdoptOpenJDK",
        r"HKLM\SOFTWARE\Eclipse Adoptium",
        r"HKLM\SOFTWARE\Eclipse Foundation",
        r"HKLM\SOFTWARE\Azul Systems\Zulu",
        r"HKLM\SOFTWARE\BellSoft\Liberica",
        r"HKLM\SOFTWARE\Microsoft\JDK",
        r"HKLM\SOFTWARE\Amazon\Corretto",
        r"HKCU\SOFTWARE\JavaSoft",
        r"HKCU\SOFTWARE\Eclipse Adoptium",
    ];

    let mut homes = Vec::new();
    for key in KEYS {
        let Ok(output) = Command::new("reg")
            .args(["query", key, "/s"])
            .creation_flags(0x08000000)
            .output()
        else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        homes.extend(parse_reg_query_homes(&stdout));
    }
    homes
}

#[cfg(any(windows, test))]
fn parse_reg_query_homes(output: &str) -> Vec<PathBuf> {
    let mut homes = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let Some((name, rest)) = trimmed
            .split_once("REG_SZ")
            .or_else(|| trimmed.split_once("REG_EXPAND_SZ"))
        else {
            continue;
        };
        let key_name = name.trim();
        if !matches!(
            key_name.to_ascii_lowercase().as_str(),
            "javahome" | "installationpath" | "path" | "currentpath" | "home"
        ) {
            continue;
        }
        let value = rest.trim().trim_matches('"');
        if !value.is_empty() {
            homes.push(PathBuf::from(value));
        }
    }
    homes
}

pub fn scan_java_runtimes(configured: &str, managed_dir: &Path) -> Vec<JavaRuntime> {
    scan_java_runtimes_with_roots(configured, managed_dir, &[])
}

pub fn scan_java_runtimes_with_roots(
    configured: &str,
    managed_dir: &Path,
    game_roots: &[PathBuf],
) -> Vec<JavaRuntime> {
    let name = java_executable_name();
    let mut candidates = Vec::new();

    if !configured.trim().is_empty() && configured != "auto" {
        candidates.push(PathBuf::from(configured.trim()));
    }

    // 环境变量：JAVA_HOME / JRE_HOME / JDK_HOME / JAVA*_HOME 等，以及 PATH。
    for (key, value) in env::vars_os() {
        let upper = key.to_string_lossy().to_ascii_uppercase();
        if matches!(upper.as_str(), "JAVA_HOME" | "JRE_HOME" | "JDK_HOME")
            || upper.ends_with("_JAVA_HOME")
            || upper.ends_with("_JDK_HOME")
            || (upper.starts_with("JAVA") && upper.ends_with("_HOME"))
        {
            push_home_candidates(Path::new(&value), &mut candidates);
        }
    }
    if let Some(path) = env::var_os("PATH") {
        candidates.extend(env::split_paths(&path).map(|directory| directory.join(name)));
    }

    // 启动器托管目录
    collect_java_in_dir(managed_dir, 3, &mut candidates);

    // 各已登记游戏目录中的 runtime / cache/java（如 PCL2、官方启动器）
    for root in game_roots {
        collect_java_in_dir(&root.join("runtime"), 5, &mut candidates);
        collect_java_in_dir(&root.join("cache").join("java"), 4, &mut candidates);
    }

    // 跨平台用户级工具目录
    if let Some(home) = env::home_dir() {
        for (rel, depth) in [
            (".jdks", 4),
            (".gradle/jdks", 4),
            (".sdkman/candidates/java", 3),
            (".jabba/jdk", 3),
            (".jenv/versions", 3),
        ] {
            collect_java_in_dir(&home.join(rel), depth, &mut candidates);
        }
        #[cfg(target_os = "linux")]
        for (rel, depth) in [
            (".minecraft/runtime", 5),
            (".local/share/PrismLauncher/java", 4),
            (
                ".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher/java",
                4,
            ),
            (".local/share/ModrinthApp/meta/java_versions", 4),
            (".hmcl/java", 5),
        ] {
            collect_java_in_dir(&home.join(rel), depth, &mut candidates);
        }
        #[cfg(target_os = "macos")]
        {
            collect_java_in_dir(
                &home.join("Library/Java/JavaVirtualMachines"),
                3,
                &mut candidates,
            );
            for (rel, depth) in [
                ("Library/Application Support/minecraft/runtime", 5),
                (
                    "Library/Application Support/ModrinthApp/meta/java_versions",
                    4,
                ),
                ("Library/Application Support/PrismLauncher/java", 4),
                ("Library/Application Support/hmcl/java", 5),
            ] {
                collect_java_in_dir(&home.join(rel), depth, &mut candidates);
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        for dir in [
            "/usr/lib/jvm",
            "/usr/lib64/jvm",
            "/usr/java",
            "/opt/java",
            "/opt/jdk",
        ] {
            collect_java_in_dir(Path::new(dir), 3, &mut candidates);
        }
        if let Ok(entries) = fs::read_dir("/opt") {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|ft| ft.is_dir())
                    && is_likely_java_folder(&entry.file_name().to_string_lossy())
                {
                    collect_java_in_dir(&entry.path(), 3, &mut candidates);
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        collect_java_in_dir(
            Path::new("/Library/Java/JavaVirtualMachines"),
            3,
            &mut candidates,
        );
        for brew_opt in ["/opt/homebrew/opt", "/usr/local/opt"] {
            if let Ok(entries) = fs::read_dir(brew_opt) {
                for entry in entries.flatten() {
                    if is_likely_java_folder(&entry.file_name().to_string_lossy()) {
                        collect_java_in_dir(&entry.path(), 3, &mut candidates);
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    {
        // 1) Windows 注册表
        for reg_home in collect_windows_registry_homes() {
            push_home_candidates(&reg_home, &mut candidates);
            collect_java_in_dir(&reg_home, 2, &mut candidates);
        }

        // 2) Program Files / Program Files (x86) 常见 JDK/JRE 与官方 Minecraft Launcher 目录
        const VENDORS: &[&str] = &[
            "Java",
            "Eclipse Adoptium",
            "Eclipse Foundation",
            "AdoptOpenJDK",
            "Microsoft",
            "Zulu",
            "Azul",
            "BellSoft",
            "Liberica",
            "Amazon Corretto",
            "Semeru",
            "IBM",
            "SapMachine",
            "Oracle",
            "OpenJDK",
            "GraalVM",
            "RedHat",
            "Tencent",
            "Alibaba",
            "Dragonwell",
            "JavaSoft",
            r"Common Files\Oracle\Java",
            r"Common Files\Eclipse Adoptium",
            r"Minecraft Launcher\runtime",
            r"Minecraft\runtime",
        ];
        for program_files in [
            env::var_os("ProgramFiles"),
            env::var_os("ProgramFiles(x86)"),
        ]
        .into_iter()
        .flatten()
        {
            let base = PathBuf::from(program_files);
            for vendor in VENDORS {
                let depth = if vendor.contains("runtime") { 5 } else { 4 };
                collect_java_in_dir(&base.join(vendor), depth, &mut candidates);
            }
        }

        // 3) AppData Roaming / Local（官方微软商店版启动器、PCL2、HMCL、Prism、Modrinth 等）
        if let Some(roaming) = env::var_os("APPDATA").map(PathBuf::from) {
            for (rel, depth) in [
                (r".minecraft\runtime", 5),
                (r".minecraft\cache\java", 4),
                (r".hmcl\java", 5),
                (r"PCL\Java", 4),
                (r"PCL2", 4),
                (r"PrismLauncher\java", 4),
                (r"MultiMC\java", 4),
                (r"ATLauncher\runtimes", 5),
                (r"BakaXL\Java", 4),
            ] {
                collect_java_in_dir(&roaming.join(rel), depth, &mut candidates);
            }
        }
        if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            for (rel, depth) in [
                (
                    r"Packages\Microsoft.4297127D64EC6_8wekyb3d8bbwe\LocalCache\Local\runtime",
                    5,
                ),
                (r"ModrinthApp\meta\java_versions", 4),
                (r"PCL\Java", 4),
                (r"Oracle\Java", 4),
                (r".hmcl\java", 5),
            ] {
                collect_java_in_dir(&local.join(rel), depth, &mut candidates);
            }
            let programs = local.join("Programs");
            if let Ok(entries) = fs::read_dir(&programs) {
                for entry in entries.flatten() {
                    if entry.file_type().is_ok_and(|ft| ft.is_dir())
                        && is_likely_java_folder(&entry.file_name().to_string_lossy())
                    {
                        collect_java_in_dir(&entry.path(), 4, &mut candidates);
                    }
                }
            }
        }

        // 4) 用户目录下的 CurseForge & Scoop
        if let Some(home) = env::home_dir() {
            collect_java_in_dir(
                &home.join(r"curseforge\minecraft\Install\runtime"),
                5,
                &mut candidates,
            );
            let scoop = home.join(r"scoop\apps");
            if let Ok(entries) = fs::read_dir(&scoop) {
                for entry in entries.flatten() {
                    if entry.file_type().is_ok_and(|ft| ft.is_dir())
                        && is_likely_java_folder(&entry.file_name().to_string_lossy())
                    {
                        collect_java_in_dir(&entry.path(), 4, &mut candidates);
                    }
                }
            }
        }

        // 5) 常见盘符根目录下的自定义 Java 安装位置（如 D:\Java、C:\Java 等）
        let mut drive_roots: Vec<PathBuf> = ["C:\\", "D:\\", "E:\\", "F:\\"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        for root in game_roots {
            if let Some(prefix) = root.components().next() {
                let mut drive = match prefix {
                    std::path::Component::Prefix(prefix) => prefix.as_os_str().to_owned(),
                    _ => std::ffi::OsString::new(),
                };
                drive.push("\\");
                let drive = PathBuf::from(drive);
                if !drive_roots.iter().any(|existing| existing == &drive) {
                    drive_roots.push(drive);
                }
            }
        }
        for drive in drive_roots {
            for rel in [
                "Java",
                "JDK",
                "JRE",
                r"Program Files\Java",
                r"Program Files\Eclipse Adoptium",
                r"Program Files\Microsoft",
                r"Program Files\Zulu",
                r"Program Files\BellSoft",
                r"Program Files\Amazon Corretto",
                r"Program Files (x86)\Java",
            ] {
                let dir = drive.join(rel);
                if dir.is_dir() {
                    collect_java_in_dir(&dir, 4, &mut candidates);
                }
            }
        }
    }

    // 去重候选路径（不因 canonicalize 报 os error 5 而丢弃 AppData/UWP 中的 Java）
    let mut seen = HashSet::new();
    let unique_candidates: Vec<PathBuf> = candidates
        .into_iter()
        .filter(|path| path.is_file())
        // 托管目录可能在上次运行后损坏，校验通过前不执行其中的程序。
        .filter(|path| verify_managed(path, managed_dir).is_ok())
        .map(|path| normalize_path(&path))
        .filter(|path| path.is_file() && seen.insert(dedup_key(path)))
        .collect();

    // 并行探测各 Java 版本与属性，减少多 Java 时的扫描耗时
    let mut runtimes = Vec::new();
    for batch in unique_candidates.chunks(8) {
        thread::scope(|scope| {
            let jobs: Vec<_> = batch
                .iter()
                .map(|path| scope.spawn(|| detect_java(path).ok()))
                .collect();
            for job in jobs {
                if let Ok(Some(runtime)) = job.join() {
                    runtimes.push(runtime);
                }
            }
        });
    }

    // 探测后再次按规范化路径去重（避免符号链接指向同一可执行文件）
    let mut seen_detected = HashSet::new();
    runtimes.retain(|runtime| seen_detected.insert(dedup_key(&runtime.executable)));
    runtimes.sort_by(|left, right| {
        left.major
            .cmp(&right.major)
            .then_with(|| left.executable.cmp(&right.executable))
    });
    runtimes
}

pub fn select_java(
    configured: &str,
    required_major: u32,
    managed_dir: &Path,
) -> io::Result<JavaRuntime> {
    select_java_with_roots(configured, required_major, managed_dir, &[])
}

pub fn select_java_with_roots(
    configured: &str,
    required_major: u32,
    managed_dir: &Path,
    game_roots: &[PathBuf],
) -> io::Result<JavaRuntime> {
    select_or_install(configured, required_major, managed_dir, || {
        scan_java_runtimes_with_roots("", managed_dir, game_roots)
    })
}

fn verify_managed(path: &Path, dir: &Path) -> io::Result<()> {
    let dir = strip_verbatim_prefix(dir);
    let path = strip_verbatim_prefix(path);
    if let Ok(relative) = path.strip_prefix(&dir)
        && let Some(std::path::Component::Normal(name)) = relative.components().next()
    {
        let home = dir.join(name);
        if managed(&home) {
            verify_home(&home)?;
        }
    }
    Ok(())
}

fn automatic(configured: &str) -> bool {
    configured.trim().is_empty() || configured.trim().eq_ignore_ascii_case("auto")
}

fn rank(runtimes: &mut Vec<JavaRuntime>, required: u32) {
    runtimes.retain(|r| r.major >= required && native_arch(&r.arch));
    runtimes.sort_by_key(|r| r.major);
}

/// 手动路径始终由用户决定；自动模式优先同主版本，保留可离线使用的更高版本。
pub(super) fn select_or_install(
    configured: &str,
    required: u32,
    dir: &Path,
    discover: impl FnOnce() -> Vec<JavaRuntime>,
) -> io::Result<JavaRuntime> {
    task::wait()?;
    if !automatic(configured) {
        let path = Path::new(configured.trim());
        verify_managed(path, dir)?;
        let selected = detect_java(path).map_err(|error| {
            io::Error::new(error.kind(), format!("无法使用已配置的 Java：{error}"))
        })?;
        if selected.major < required {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "该版本至少需要 Java {required}，已配置的版本是 Java {}。",
                    selected.major
                ),
            ));
        }
        return Ok(selected);
    }
    let mut runtimes = discover();
    task::wait()?;
    rank(&mut runtimes, required);
    if let Some(runtime) = runtimes.into_iter().next() {
        return Ok(runtime);
    }
    task::wait()?;
    let client = DownloadClient::minecraft().map_err(io::Error::other)?;
    install_java(&client, dir, required)
        .map_err(|e| io::Error::new(e.kind(), format!("无法自动安装或修复 Java {required}：{e}")))
}

const JAVA_CACHE_FILE: &str = "java-cache.json";
const JAVA_CACHE_VERSION: u32 = 1;
const JAVA_CACHE_TTL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct JavaScanKey {
    configured: String,
    managed_dir: PathBuf,
    game_roots: Vec<PathBuf>,
}

impl JavaScanKey {
    fn build(configured: &str, managed_dir: &Path, game_roots: &[PathBuf]) -> Self {
        let configured = configured.trim();
        let configured = if configured.is_empty() || configured.eq_ignore_ascii_case("auto") {
            String::new()
        } else {
            dedup_key(&strip_verbatim_prefix(Path::new(configured)))
        };
        let mut normalized_roots = Vec::new();
        for root in game_roots {
            let cleaned = strip_verbatim_prefix(root);
            if !cleaned.as_os_str().is_empty() && !normalized_roots.contains(&cleaned) {
                normalized_roots.push(cleaned);
            }
        }
        Self {
            configured,
            managed_dir: strip_verbatim_prefix(managed_dir),
            game_roots: normalized_roots,
        }
    }
}

struct MemoryJavaCache {
    key: JavaScanKey,
    scanned_at: Instant,
    runtimes: Vec<JavaRuntime>,
}

#[derive(Serialize, Deserialize)]
struct PersistedJavaCache {
    version: u32,
    key: JavaScanKey,
    runtimes: Vec<JavaRuntime>,
}

/// 进程内 + 磁盘双层 Java 扫描缓存，避免每次切页或启动游戏都重复全盘探测。
#[derive(Default)]
pub(crate) struct JavaCache {
    memory: Mutex<Option<MemoryJavaCache>>,
}

impl JavaCache {
    pub(crate) fn scan(
        &self,
        config_dir: &Path,
        configured: &str,
        managed_dir: &Path,
        game_roots: &[PathBuf],
        force_refresh: bool,
    ) -> Vec<JavaRuntime> {
        let key = JavaScanKey::build(configured, managed_dir, game_roots);

        if !force_refresh {
            if let Some(cached) = self.read_memory(&key) {
                return cached;
            }
            if let Some(cached) = load_disk_cache(config_dir, &key) {
                // 不把磁盘缓存重新计时，避免延长扫描结果的有效期。
                return cached;
            }
        }

        let runtimes = scan_java_runtimes_with_roots(configured, managed_dir, game_roots);
        self.write_memory(key.clone(), runtimes.clone());
        save_disk_cache(config_dir, &key, &runtimes);
        runtimes
    }

    pub(crate) fn select(
        &self,
        config_dir: &Path,
        configured: &str,
        required_major: u32,
        managed_dir: &Path,
        game_roots: &[PathBuf],
    ) -> io::Result<JavaRuntime> {
        let key = JavaScanKey::build("", managed_dir, game_roots);
        let mut scanned = None;
        let runtime = select_or_install(configured, required_major, managed_dir, || {
            // 磁盘缓存可能早于系统 Java 更新。复查候选项，失效时重新扫描一次。
            if let Some(mut cached) = self
                .read_memory(&key)
                .or_else(|| load_disk_cache(config_dir, &key))
            {
                rank(&mut cached, required_major);
                // 高版本只作兜底，先重新查找刚安装的目标版本。
                for candidate in cached.into_iter().take_while(|r| r.major == required_major) {
                    if verify_managed(&candidate.executable, managed_dir).is_ok()
                        && let Ok(actual) = detect_java(&candidate.executable)
                        && actual.major == candidate.major
                        && native_arch(&actual.arch)
                    {
                        return vec![actual];
                    }
                }
            }
            let found = self.scan(config_dir, "", managed_dir, game_roots, true);
            scanned = Some(found.clone());
            found
        })?;
        if let Some(mut found) = scanned
            && !found.iter().any(|r| r.executable == runtime.executable)
        {
            found.push(runtime.clone());
            found.sort_by_key(|r| r.major);
            save_disk_cache(config_dir, &key, &found);
            self.write_memory(key, found);
        }
        Ok(runtime)
    }

    fn read_memory(&self, key: &JavaScanKey) -> Option<Vec<JavaRuntime>> {
        let guard = self.memory.lock().unwrap();
        let entry = guard.as_ref()?;
        if entry.key == *key
            && entry.scanned_at.elapsed() < JAVA_CACHE_TTL
            && runtimes_still_present(&entry.runtimes)
        {
            Some(entry.runtimes.clone())
        } else {
            None
        }
    }

    fn write_memory(&self, key: JavaScanKey, runtimes: Vec<JavaRuntime>) {
        *self.memory.lock().unwrap() = Some(MemoryJavaCache {
            key,
            scanned_at: Instant::now(),
            runtimes,
        });
    }
}

fn runtimes_still_present(runtimes: &[JavaRuntime]) -> bool {
    runtimes.iter().all(|runtime| runtime.executable.is_file())
}

fn load_disk_cache(config_dir: &Path, key: &JavaScanKey) -> Option<Vec<JavaRuntime>> {
    let file =
        fs::File::open(crate::portable::area(config_dir, "cache").join(JAVA_CACHE_FILE)).ok()?;
    if file.metadata().ok()?.modified().ok()?.elapsed().ok()? >= JAVA_CACHE_TTL {
        return None;
    }
    let persisted: PersistedJavaCache = serde_json::from_reader(file).ok()?;
    if persisted.version == JAVA_CACHE_VERSION
        && persisted.key == *key
        && !persisted.runtimes.is_empty()
        && runtimes_still_present(&persisted.runtimes)
    {
        Some(persisted.runtimes)
    } else {
        None
    }
}

fn save_disk_cache(config_dir: &Path, key: &JavaScanKey, runtimes: &[JavaRuntime]) {
    if fs::create_dir_all(config_dir).is_err() {
        return;
    }
    let payload = PersistedJavaCache {
        version: JAVA_CACHE_VERSION,
        key: key.clone(),
        runtimes: runtimes.to_vec(),
    };
    let Ok(bytes) = serde_json::to_vec_pretty(&payload) else {
        return;
    };
    let Ok(mut temp) = NamedTempFile::new_in(config_dir) else {
        return;
    };
    if temp.write_all(&bytes).is_ok() && temp.write_all(b"\n").is_ok() {
        let _ = temp.persist(crate::portable::area(config_dir, "cache").join(JAVA_CACHE_FILE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(major: u32, arch: &str) -> JavaRuntime {
        JavaRuntime {
            major,
            arch: arch.into(),
            executable: "test-java".into(),
            vendor: String::new(),
            os_version: String::new(),
        }
    }

    #[test]
    fn expired_disk_cache_requires_rescan() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let key = JavaScanKey::build("", root, &[]);
        let mut runtime = candidate(25, env::consts::ARCH);
        runtime.executable = root.join("java");
        fs::write(&runtime.executable, b"test")?;
        save_disk_cache(root, &key, &[runtime]);
        assert!(load_disk_cache(root, &key).is_some());
        fs::File::options()
            .write(true)
            .open(root.join(JAVA_CACHE_FILE))?
            .set_modified(std::time::SystemTime::now() - JAVA_CACHE_TTL - Duration::from_secs(2))?;
        assert!(load_disk_cache(root, &key).is_none());
        Ok(())
    }

    #[test]
    fn automatic_prefers_exact_native_runtime_and_keeps_offline_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let local = || {
            vec![
                candidate(25, env::consts::ARCH),
                candidate(17, "foreign"),
                candidate(21, env::consts::ARCH),
                candidate(8, env::consts::ARCH),
            ]
        };
        for (required, expected) in [(8, 8), (17, 21), (21, 21), (25, 25)] {
            let selected = select_or_install(" AUTO ", required, dir.path(), local).unwrap();
            assert_eq!(selected.major, expected);
        }
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
        assert_eq!(native_arch("amd64"), cfg!(target_arch = "x86_64"));
        assert_eq!(native_arch("arm64"), cfg!(target_arch = "aarch64"));
    }

    #[test]
    fn invalid_explicit_java_never_installs_or_switches() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("absent-java");
        let error = select_or_install(missing.to_str().unwrap(), 21, dir.path(), || {
            panic!("手动路径不能回退")
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }

    #[test]
    fn cancellation_during_scan_stops_before_install() {
        std::thread::spawn(|| {
            let temp = tempfile::tempdir().unwrap();
            let error = select_or_install("", 21, temp.path(), || {
                task::bind(|| task::State::Cancelled);
                vec![]
            })
            .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Interrupted);
            assert!(fs::read_dir(temp.path()).unwrap().next().is_none());
        })
        .join()
        .unwrap();
    }

    #[test]
    fn parses_release_file_metadata() {
        let content = r#"
IMPLEMENTOR="Eclipse Adoptium"
JAVA_VERSION="21.0.5"
OS_ARCH="amd64"
"#;
        let meta = parse_release_file(content);
        assert_eq!(meta.version, "21.0.5");
        assert_eq!(meta.arch, "amd64");
        assert_eq!(meta.vendor, "Eclipse Adoptium");
        assert_eq!(java_major(&meta.version), Some(21));
    }

    #[test]
    fn parses_reg_query_java_homes() {
        let sample = r#"
HKEY_LOCAL_MACHINE\SOFTWARE\JavaSoft\JDK\21.0.4
    JavaHome    REG_SZ    C:\Program Files\Java\jdk-21
    RuntimeLib    REG_SZ    C:\Program Files\Java\jdk-21\bin\server\jvm.dll

HKEY_LOCAL_MACHINE\SOFTWARE\Eclipse Adoptium\JDK\17.0.12.7\hotspot\MSI
    Path    REG_SZ    C:\Program Files\Eclipse Adoptium\jdk-17.0.12.7-hotspot\
"#;
        let homes = parse_reg_query_homes(sample);
        assert_eq!(
            homes,
            vec![
                PathBuf::from(r"C:\Program Files\Java\jdk-21"),
                PathBuf::from(r"C:\Program Files\Eclipse Adoptium\jdk-17.0.12.7-hotspot\"),
            ]
        );
    }

    #[test]
    fn collects_nested_minecraft_runtime_layouts() {
        let temp = tempfile::tempdir().unwrap();
        let nested = temp
            .path()
            .join("runtime/java-runtime-delta/windows-x64/java-runtime-delta/bin");
        fs::create_dir_all(&nested).unwrap();
        let java_bin = nested.join(java_executable_name());
        fs::write(&java_bin, b"").unwrap();

        let mut found = Vec::new();
        collect_java_in_dir(&temp.path().join("runtime"), 5, &mut found);
        assert_eq!(found, vec![java_bin]);
    }
}
