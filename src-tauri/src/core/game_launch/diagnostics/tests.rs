use super::*;
use std::{fs, time::Duration};

#[test]
fn forge_native_failure_is_not_a_driver_or_account_error() {
    // Forge 和 NeoForge 将原生库错误包装在异步加载异常中。
    let text = "Caused by: com.mojang.authlib.exceptions.MinecraftClientHttpException: Status: 401
java.lang.RuntimeException: java.util.concurrent.ExecutionException: java.lang.UnsatisfiedLinkError: Failed to locate library: mcugl_missing_opengl.dll
Caused by: java.lang.UnsatisfiedLinkError: Failed to locate library: mcugl_missing_opengl.dll";
    let reason = diagnose_crash_text(text).unwrap();
    assert!(reason.contains("找不到原生库"));
    assert!(reason.contains("LWJGL"));
    assert!(!reason.contains("mcugl_missing"));
}

#[test]
fn fabric_solver_identifies_missing_mod_across_locales() {
    let log = "[main/INFO]: Immediate reason: [HARD_DEP_NO_CANDIDATE example 1.0.0 {depends test_lib @ [*]}]\n[main/ERROR]: Incompatible mods found!\n - 模组 example 需要 test_lib 的 任意版本，但没有安装它！";
    let reason = diagnose_crash_text(log).unwrap();
    assert!(reason.contains("缺少前置模组 test_lib"));
    let quilt = "MCUGL Diagnostic requires any version of test_lib, which is missing!";
    assert_eq!(diagnose_crash_text(quilt).unwrap(), reason);
    assert!(
        !diagnose_crash_text(&log.replace("test_lib", "secret/path"))
            .unwrap()
            .contains("secret")
    );
    assert!(
        diagnose_crash_text("[CHAT] HARD_DEP_NO_CANDIDATE a {depends test_lib @ [*]}").is_none()
    );
}

#[test]
fn distinguishes_memory_failures_and_loader_causes() {
    for (line, expected) in [
        (
            "java.lang.OutOfMemoryError: Java heap space",
            "提高最大内存",
        ),
        (
            "Could not reserve enough space for 2097152KB object heap",
            "降低最大堆内存",
        ),
        (
            "java.lang.OutOfMemoryError: unable to create native thread",
            "堆外",
        ),
        ("Invalid maximum heap size: -Xmx", "内存参数"),
        (
            "java.lang.UnsupportedClassVersionError: Example (class file version 65.0), this version only recognizes class file versions up to 61.0",
            "Java 21",
        ),
        (
            "ModLoadingException\nCaused by: InvalidMixinException: bad",
            "Mixin",
        ),
        (
            "Incompatible mods found!\nMod A requires any version of B, which is missing!",
            "缺少前置",
        ),
        ("Found duplicate mods", "重复模组"),
        (
            "java.util.zip.ZipException: zip END header not found",
            "损坏",
        ),
        ("GLFW error 65542: WGL", "OpenGL"),
        ("java.lang.UnsatisfiedLinkError: missing", "原生库"),
        ("DirectoryLock$LockException", "存档"),
        ("java.io.IOException: No space left on device", "磁盘"),
    ] {
        let reason = diagnose_crash_text(line).unwrap();
        assert!(reason.contains(expected), "{line}: {reason}");
    }
    assert!(
        diagnose_crash_text("Initializing Minecraft\n[CHAT] GLFW error 65542\nStopping!").is_none()
    );
    assert!(spawn_hint(&io::ErrorKind::NotFound.into()).contains("Java"));
}

#[test]
fn accepts_only_current_report_and_matching_jvm_pid() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let reports = root.join("crash-reports");
    fs::create_dir(&reports).unwrap();
    let log = root.join("session.log");
    let start = SystemTime::now() - Duration::from_secs(5);
    let reason = |since| diagnose_crash_log(&log, Some(root), since, 42, None);
    fs::write(&log,"ModLoadingException\n#@!@# Game crashed! Crash report saved to: #@!@# C:\\game\\crash-reports\\crash-example-client.txt").unwrap();
    fs::write(reports.join("crash-other-client.txt"), "OutOfMemoryError").unwrap();
    fs::write(root.join("hs_err_pid43.log"), "SIGSEGV (0xb)").unwrap();
    assert!(reason(start).unwrap().contains("模组"));
    fs::write(
        reports.join("crash-example-client.txt"),
        "Caused by: MixinApplyError",
    )
    .unwrap();
    assert!(reason(start).unwrap().contains("Mixin"));
    assert!(
        reason(SystemTime::now() + Duration::from_secs(2))
            .unwrap()
            .contains("模组")
    );
    fs::write(root.join("hs_err_pid42.log"), "EXCEPTION_ACCESS_VIOLATION").unwrap();
    assert!(reason(start).unwrap().contains("原生崩溃"));
}

#[test]
fn ignores_untrusted_paths_and_secrets() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let log = root.join("session.log");
    fs::create_dir(root.join("crash-reports")).unwrap();
    fs::write(root.join("crash-outside.txt"), "GLFW error 65542").unwrap();
    fs::write(&log, "Crash report saved to: ../crash-outside.txt").unwrap();
    let diagnose = || {
        diagnose_crash_log(
            &log,
            Some(root),
            SystemTime::UNIX_EPOCH,
            123,
            Some("private-token"),
        )
    };
    assert!(diagnose().is_none());
    for line in [
        "Caused by: java.lang.RuntimeException: Bearer secret",
        "Unrecognized option: -Dkey=secret",
        "AccessDeniedException: /home/secret",
        "ClassNotFoundException: secret",
    ] {
        fs::write(&log, format!("{line} private-token")).unwrap();
        let reason = diagnose().unwrap();
        assert!(!reason.contains("secret") && !reason.contains("private-token"));
    }
    fs::write(
        &log,
        format!(
            "AccessDeniedException: old\n{}\nGLFW error 65542",
            "x".repeat(LIMIT as usize)
        ),
    )
    .unwrap();
    assert!(diagnose().unwrap().contains("OpenGL"));
}

#[test]
#[ignore = "使用本机 Java 进程验证启动失败诊断"]
fn live_java_failures() {
    let tmp = tempfile::tempdir().unwrap();
    for (args, expected) in [
        (vec!["-XX:MCUGLInvalidOption", "-version"], "JVM 启动参数"),
        (vec!["-Xms64m", "-Xmx16m", "-version"], "内存参数"),
        (
            vec!["-Duser.language=en", "-cp", ".", "mcugl.MissingMain"],
            "主类",
        ),
    ] {
        let log = tmp.path().join(format!("{expected}.log"));
        let start = SystemTime::now();
        let mut command = std::process::Command::new("java");
        command.current_dir(tmp.path()).args(args);
        let launch = super::super::PreparedLaunch {
            command,
            natives: tempfile::tempdir().unwrap(),
            language: None,
        };
        let (mut java, _natives) = launch.spawn(&log).unwrap();
        assert!(!java.wait().unwrap().success());
        let reason = diagnose_crash_log(&log, Some(tmp.path()), start, java.id(), None);
        assert!(
            reason.as_ref().is_some_and(|s| s.contains(expected)),
            "{expected}: {reason:?}"
        );
    }
}
