//! 在临时实例先验证正常渲染，再用无效的 OpenGL 库名触发客户端初始化失败。
use super::*;
use crate::core::game_launch::diagnose_crash_log;
use std::time::SystemTime;

#[test]
#[ignore = "需要 MCUGL_TEST_GAME_ROOT、MCUGL_TEST_PROFILE、MCUGL_TEST_JAVA、网络和图形环境"]
fn live_game_diagnostics() -> io::Result<()> {
    let configured = env::var("MCUGL_TEST_JAVA").unwrap_or_else(|_| "auto".into());
    run_profile(Some(&configured), |root, version, java, kind| {
        let dir = root.join("versions").join(&version.id);
        fs::create_dir_all(dir.join("mods"))?;
        launch(root, version, java, kind)?;
        let reason = failure(
            root,
            version,
            java,
            "opengl",
            "-Dorg.lwjgl.opengl.libname=mcugl_missing_opengl",
        )?;
        assert!(reason.contains("找不到原生库"), "{reason}");
        if matches!(kind, "fabric" | "quilt") {
            // 测试包只含元数据，故意声明不存在的前置，不执行第三方模组代码。
            let jar = fs::File::create(dir.join("mods/diagnostic.jar"))?;
            let mut zip = zip::ZipWriter::new(jar);
            zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())?;
            zip.write_all(br#"{"schemaVersion":1,"id":"mcugl_diagnostic","version":"1.0.0","name":"MCUGL Diagnostic","depends":{"mcugl_missing":"*"}}"#)?;
            zip.finish()?;
            let reason = failure(
                root,
                version,
                java,
                "missing-dependency",
                "-Djava.awt.headless=true",
            )?;
            assert!(reason.contains("缺少前置模组 mcugl_missing"), "{reason}");
        }
        Ok(())
    })
}

fn failure(
    root: &Path,
    version: &VersionProfile,
    java: &JavaRuntime,
    case: &str,
    jvm_arguments: &str,
) -> io::Result<String> {
    let dir = root.join("versions").join(&version.id);
    let launch = prepare_launch(
        version,
        LaunchOptions {
            root,
            version_dir: &dir,
            natives_fallback_dir: None,
            java,
            player: &offline_profile("DiagnosticTest")?,
            java_agent: None,
            ram_mb: 2048,
            width: 854,
            height: 480,
            jvm_arguments,
            window_title: "",
            server: "",
            full_screen: false,
            auto_chinese: false,
        },
    )?;
    let log = root.join(format!("{case}.log"));
    let start = SystemTime::now();
    let (mut child, _natives) = launch.spawn(&log)?;
    let timer = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        }
        if timer.elapsed() > Duration::from_secs(90) {
            let _ = child.kill();
            child.wait()?;
            return Err(io::Error::new(io::ErrorKind::TimedOut, "未按预期退出"));
        }
        thread::sleep(Duration::from_millis(150));
    };
    let reason = diagnose_crash_log(&log, Some(&dir), start, child.id(), None);
    let output = String::from_utf8_lossy(&fs::read(&log)?).into_owned();
    assert!(output.contains("mcugl_missing"), "未触发预期的测试故障");
    eprintln!("{case}: {status} {reason:?}");
    assert!(!status.success());
    reason.ok_or_else(|| io::Error::other("诊断未命中"))
}
