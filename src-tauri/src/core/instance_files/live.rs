//! 本地实机回归。只在临时根目录启动离线客户端，不操作源实例。
use super::*;
use crate::core::{
    game_launch::{LaunchOptions, offline_profile, prepare_verified_launch},
    java_runtime::detect_java,
    launch_profile::VersionProfile,
    vanilla_download::repair,
};
use std::{
    env,
    time::{Duration, Instant},
};

#[test]
#[ignore = "需要 MCUGL_TEST_ROOT、MCUGL_TEST_VERSION、MCUGL_TEST_JAVA 和图形环境"]
fn live_instance_transfer() -> io::Result<()> {
    let source = PathBuf::from(env::var_os("MCUGL_TEST_ROOT").unwrap()).canonicalize()?;
    let id = env::var("MCUGL_TEST_VERSION").unwrap();
    validate_filename(id.as_ref())?;
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().canonicalize()?;
    let a = base.join("first");
    let b = base.join("second");
    for root in [&a, &b] {
        fs::create_dir_all(root.join("versions"))?;
        // 继承型实例的父版本与公共运行库由目标根目录提供。
        if let Ok(parent) = env::var("MCUGL_TEST_PARENT") {
            validate_filename(parent.as_ref())?;
            let parent_dir = Instance::open(&source.join("versions").join(&parent))?;
            copy_tree(&parent_dir.version, &root.join("versions").join(parent))?;
        }
        for folder in ["assets", "libraries"] {
            copy_tree(
                &existing_child(&source, folder.as_ref())?,
                &root.join(folder),
            )?;
        }
    }
    let original = a.join("versions").join(&id);
    copy_tree(
        &Instance::open(&source.join("versions").join(&id))?.version,
        &original,
    )?;
    fs::create_dir_all(original.join("mods"))?;
    let instance = Instance::open(&original)?;
    let copy = instance.duplicate("复制 实例", false, false)?;
    let migrated = instance.migrate(&b, "迁移 实例", false, false)?;
    let zip = base.join("export.zip");
    instance.export(&zip, false, false)?;
    let imported = Instance::import(&b, &zip, "导入 实例")?;
    let java = detect_java(Path::new(&env::var_os("MCUGL_TEST_JAVA").unwrap()))?;
    let player = offline_profile("TransferTest")?;
    let marker = env::var("MCUGL_TEST_LOADER_MARKER").unwrap_or_default();
    for target in [copy, migrated, imported] {
        let instance = Instance::open(&target)?;
        let root = instance.versions().parent().unwrap();
        let profile = VersionProfile::resolve(instance.versions(), &instance.name)?;
        eprintln!("START {id} {} Java {}", instance.name, java.major);
        let notes = crate::core::launch_environment::check(
            root,
            &target,
            java.major,
            profile.required_java(),
            2048,
            crate::core::game_launch::system_memory(),
        )?;
        let timer = Instant::now();
        let checked = repair::prepare(root, &profile, &java, &base)?;
        eprintln!(
            "校验耗时 {:?}，资源索引可复用 {}，环境提示 {notes:?}",
            timer.elapsed(),
            checked.is_some()
        );
        let prepared = prepare_verified_launch(
            &profile,
            LaunchOptions {
                root,
                version_dir: &target,
                natives_fallback_dir: None,
                java: &java,
                player: &player,
                java_agent: None,
                ram_mb: 2048,
                width: 854,
                height: 480,
                jvm_arguments: "",
                window_title: "",
                server: "",
                full_screen: false,
                auto_chinese: false,
            },
            checked,
        )?;
        assert_eq!(prepared.game_dir().unwrap().canonicalize()?, target);
        let log = base.join(format!("{}.log", instance.name));
        let (mut child, _natives) = prepared.spawn(&log)?;
        let start = Instant::now();
        let result = (|| -> io::Result<()> {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if let Some(status) = child.try_wait()? {
                    return Err(io::Error::other(format!("提前退出 {status}")));
                }
                let output = fs::read_to_string(target.join("logs/latest.log")).unwrap_or_default();
                if output.contains("Created:")
                    && output.contains("minecraft:textures/atlas/")
                    && output.contains("OpenAL initialized")
                    && output.contains(&marker)
                {
                    std::thread::sleep(Duration::from_secs(4));
                    if child.try_wait()?.is_none() {
                        return Ok(());
                    }
                }
                if start.elapsed() > Duration::from_secs(100) {
                    return Err(io::Error::other("启动超时"));
                }
            }
        })();
        let _ = child.kill();
        child.wait()?;
        if let Err(error) = result {
            for line in String::from_utf8_lossy(&fs::read(log)?)
                .lines()
                .rev()
                .take(14)
            {
                eprintln!("{line}");
            }
            return Err(error);
        }
        eprintln!(
            "PASS {id} {} {:.1}s",
            instance.name,
            start.elapsed().as_secs_f32()
        );
    }
    Ok(())
}
