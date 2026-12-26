//! 只读取本次启动的有限日志片段。诊断结果使用固定提示，不回显参数、路径或异常正文。
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    time::SystemTime,
};

use crate::core::paths::existing_child;

const LIMIT: u64 = 128 * 1024;

pub(super) fn spawn_hint(error: &io::Error) -> &'static str {
    #[cfg(windows)]
    match error.raw_os_error() {
        Some(193 | 216) => return "请检查 Java 可执行文件是否损坏，且架构与系统匹配。",
        Some(206) => return "启动命令或路径过长，请缩短游戏目录路径并精简自定义参数。",
        Some(1455) => return "系统提交内存不足，请关闭其他程序或检查分页文件设置。",
        _ => {}
    }
    match error.kind() {
        io::ErrorKind::NotFound => "请确认所选 Java 和游戏目录仍然存在，必要时重新扫描 Java。",
        io::ErrorKind::PermissionDenied => "请检查 Java 执行权限和安全软件拦截记录。",
        io::ErrorKind::OutOfMemory => "请关闭其他程序释放系统内存后重试。",
        _ => "请检查所选 Java 能否正常运行。",
    }
}

fn read_log(path: &Path, since: Option<SystemTime>) -> Option<String> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || since.is_some_and(|start| !meta.modified().is_ok_and(|t| t >= start)) {
        return None;
    }
    let mut file = File::open(path).ok()?;
    // 会话日志保留结尾，崩溃报告保留开头的异常和堆栈，跳过后面的大段环境清单。
    let tail = since.is_none() && meta.len() > LIMIT;
    if tail {
        file.seek(SeekFrom::Start(meta.len() - LIMIT)).ok()?;
    }
    let mut bytes = Vec::new();
    file.take(LIMIT).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    if tail {
        Some(text.split_once('\n')?.1.to_owned())
    } else {
        Some(text.into_owned())
    }
}

fn report(dir: &Path, session: &str, started: SystemTime, pid: u32) -> Option<String> {
    let root = dir.canonicalize().ok()?;
    // JVM 报告按进程号限定；不跟随日志中指向外部目录的路径。
    if let Ok(path) = existing_child(&root, OsStr::new(&format!("hs_err_pid{pid}.log")))
        && let Some(text) = read_log(&path, Some(started))
    {
        return Some(text);
    }
    let reports = existing_child(&root, OsStr::new("crash-reports")).ok()?;
    let name = session.lines().rev().find_map(|line| {
        let (_, target) = line.split_once("Crash report saved to:")?;
        let name = target
            .trim()
            .trim_start_matches("#@!@#")
            .trim()
            .rsplit(['/', '\\'])
            .next()?;
        (name.starts_with("crash-") && name.ends_with(".txt") && name.len() <= 128).then_some(name)
    })?;
    let path = existing_child(&reports, OsStr::new(name)).ok()?;
    read_log(&path, Some(started))
}

pub(crate) fn diagnose_crash_log(
    path: &Path,
    dir: Option<&Path>,
    started: SystemTime,
    pid: u32,
    token: Option<&str>,
) -> Option<String> {
    let mut session = read_log(path, None).unwrap_or_default();
    if let Some(detail) = dir.and_then(|root| report(root, &session, started, pid)) {
        session.push('\n');
        session.push_str(&detail);
    }
    if let Some(secret) = token.filter(|t| !t.is_empty()) {
        session = session.replace(secret, "[redacted]");
    }
    diagnose_crash_text(&session)
}

fn java_version(text: &str) -> Option<u16> {
    let (_, rest) = text.split_once("class file version ")?;
    let major = rest.split_once('.')?.0.parse::<u16>().ok()?;
    (52..=100).contains(&major).then(|| major - 44)
}

// Fabric 的求解器标记不随界面语言变化。仅展示符合模组 ID 格式的依赖名。
fn missing_dependency(line: &str) -> Option<String> {
    let id = if let Some((_, reason)) = line.split_once("HARD_DEP_NO_CANDIDATE ") {
        let (_, dependency) = reason.split_once("{depends ")?;
        dependency.split_once(" @ ")?.0
    } else {
        // Quilt 使用依赖说明，不能把含空格的显示名称当作 ID。
        line.trim_end()
            .split_once(" requires any version of ")?
            .1
            .strip_suffix(", which is missing!")?
    };
    if !(2..=64).contains(&id.len())
        || !id.as_bytes()[0].is_ascii_lowercase()
        || !id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
    {
        return None;
    }
    Some(format!(
        "缺少前置模组 {id}，请安装与当前游戏和加载器匹配的版本"
    ))
}

fn specific(line: &str) -> Option<String> {
    let has = |patterns: &[&str]| patterns.iter().any(|s| line.contains(s));
    let hint = if has(&[
        "UnsupportedClassVersionError",
        "has been compiled by a more recent version of the Java Runtime",
    ]) {
        if let Some(version) = java_version(line) {
            return Some(format!(
                "Java 版本不兼容：该类至少需要 Java {version}。请切换兼容的 Java，或更换适配当前游戏的模组版本"
            ));
        }
        "Java 版本不兼容，请检查游戏、加载器和模组要求的 Java 版本"
    } else if line.contains("Unsupported class file major version") {
        "加载器或模组无法解析该版本的 Java 字节码，请检查加载器与模组的版本兼容性"
    } else if has(&[
        "Could not reserve enough space",
        "There is insufficient memory",
        "Native memory allocation (malloc) failed",
        "unable to create native thread",
        "Direct buffer memory",
        "Cannot reserve memory",
    ]) {
        "系统或堆外内存不足，请关闭其他程序、适当降低最大堆内存，并检查是否使用 64 位 Java"
    } else if has(&[
        "Invalid maximum heap size",
        "Invalid initial heap size",
        "Initial heap size set to a larger value",
        "Incompatible minimum and maximum heap sizes",
    ]) {
        "Java 内存参数无效，请检查 -Xms 不大于 -Xmx，并移除重复的内存参数"
    } else if has(&[
        "Unrecognized option:",
        "Unrecognized VM option",
        "Improperly specified VM option",
        "Error opening zip file or JAR manifest missing",
    ]) {
        "JVM 启动参数或代理配置无效，请检查自定义 JVM 参数及 Java 代理文件"
    } else if line.contains("Requested array size exceeds VM limit") {
        "程序申请的数组超过 Java 上限，请检查最近更新的模组和资源包"
    } else if has(&[
        "OutOfMemoryError: Java heap space",
        "GC overhead limit exceeded",
    ]) {
        "Java 堆内存不足，请在系统内存允许时提高最大内存，或减少高占用模组和资源包"
    } else if has(&[
        "No space left on device",
        "There is not enough space on the disk",
        "磁盘空间不足",
    ]) {
        "磁盘空间不足，请清理游戏目录和系统临时目录所在磁盘后重试"
    } else if has(&[
        "session.lock: already locked",
        "already locked (possibly by other Minecraft instances?)",
        "DirectoryLock$LockException",
    ]) {
        "存档被占用，请关闭使用同一存档的游戏进程后重试"
    } else if has(&[
        "zip END header not found",
        "invalid LOC header",
        "invalid CEN header",
        "Invalid or corrupt jarfile",
    ]) {
        "压缩包或 JAR 文件损坏，请检查最近安装的模组和资源包，并修复实例文件"
    } else if has(&[
        "DuplicateModsFoundException",
        "DuplicateModsException",
        "Found duplicate mods",
        "Duplicate versions for mod ID",
    ]) {
        "发现重复模组，请检查 mods 目录，同一模组只保留一个兼容版本"
    } else if has(&[
        "Missing or unsupported mandatory dependencies",
        "MissingModsException",
    ]) || (line.contains("requires")
        && has(&[
            "which is missing",
            "is not installed",
            "but only the wrong version is present",
        ]))
    {
        "缺少前置模组或依赖版本不匹配，请按加载器提示补齐对应版本的依赖"
    } else if has(&[
        "MixinApplyError",
        "InvalidMixinException",
        "MixinTransformerError",
        "InjectionError: Critical injection failure",
    ]) {
        "Mixin 注入失败，请核对模组与游戏、加载器版本，优先排查最近更新的模组"
    } else if has(&[
        "GLFW error 65542",
        "GLFW error 65543",
        "Pixel format not accelerated",
        "Couldn't set pixel format",
        "No OpenGL context",
    ]) {
        "OpenGL 初始化失败，请更新显卡驱动并确认显卡支持当前游戏版本"
    } else if line.contains("Failed to locate library:") {
        "找不到原生库，请修复实例文件，并检查自定义 JVM 参数中的 LWJGL 库名与路径"
    } else if has(&["UnsatisfiedLinkError", "Can't load IA 32-bit"]) {
        "原生库加载失败，请核对 Java 与系统架构，检查原生库文件及安全软件隔离记录"
    } else if has(&["Could not find or load main class", "找不到或无法加载主类"]) {
        "无法加载游戏主类，请检查版本配置、客户端文件和加载器安装是否完整"
    } else {
        return None;
    };
    Some(hint.into())
}

pub(super) fn diagnose_crash_text(text: &str) -> Option<String> {
    let lines = text.lines().rev().filter(|line| !line.contains("[CHAT]"));
    if let Some(reason) = lines.clone().find_map(missing_dependency) {
        return Some(reason);
    }
    // 优先匹配具体异常，避免加载器外层异常或较早的普通警告遮盖根因。
    if let Some(reason) = lines.clone().find_map(specific) {
        return Some(reason);
    }
    for line in lines {
        let hint = if line.contains("AccessDeniedException:")
            || line.contains("Could not create directory ")
        {
            if line
                .trim_end_matches(['/', '\\', ' '])
                .ends_with("downloads")
            {
                "游戏目录无写入权限（downloads），请检查下载目录权限或更换游戏目录"
            } else {
                "游戏目录无写入权限，请检查目录权限或更换游戏目录"
            }
        } else if line.contains("OutOfMemoryError") {
            "Java 内存不足，请检查日志中的内存类型和模组占用"
        } else if line.contains("ModResolutionException")
            || line.contains("Incompatible mods found")
            || line.contains("ModLoadingException")
        {
            "模组加载失败，请检查模组版本、加载器及前置依赖"
        } else if line.contains("GLFW error") || line.contains("Failed to create window") {
            "游戏窗口创建失败，请检查图形环境和显卡驱动"
        } else if line.contains("ClassNotFoundException:") || line.contains("NoClassDefFoundError:")
        {
            "无法加载所需类，请检查运行库、加载器和模组依赖"
        } else if line.contains("EXCEPTION_ACCESS_VIOLATION")
            || line.contains("SIGSEGV (")
            || line.contains("A fatal error has been detected by the Java Runtime Environment")
        {
            "Java 进程发生原生崩溃，请检查 JVM 崩溃报告中的 Problematic frame、显卡驱动和原生模组"
        } else {
            continue;
        };
        return Some(hint.into());
    }
    if text
        .lines()
        .any(|line| line.trim_start().starts_with("Caused by:"))
    {
        return Some("未识别的游戏异常，请查看本次日志中最后一条 Caused by 及其调用栈".into());
    }
    None
}

#[cfg(test)]
mod tests;
