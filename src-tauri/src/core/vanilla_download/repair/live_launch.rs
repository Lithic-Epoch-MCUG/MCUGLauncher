//! 使用本地原版 1.21.8 文件创建一次性实例，不读取账号或复制用户游戏数据。
use super::*;
use crate::core::{
    game_launch::{LaunchLog, LaunchOptions, offline_profile, prepare_launch},
    java_runtime::JavaCache,
};
use std::{
    env,
    io::Write,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn launch(
    root: &Path,
    version: &VersionProfile,
    java: &JavaRuntime,
    phase: &str,
) -> io::Result<()> {
    let start = Instant::now();
    prepare(root, version, java, root)?;
    eprintln!("{phase}: 文件准备 {:?}", start.elapsed());
    let player = offline_profile("RepairTest")?;
    let prepared = prepare_launch(
        version,
        LaunchOptions {
            root,
            version_dir: &root.join("versions/1.21.8"),
            natives_fallback_dir: None,
            java,
            player: &player,
            java_agent: None,
            ram_mb: 2048,
            width: 854,
            height: 480,
            jvm_arguments: "",
            server: "",
            full_screen: false,
            auto_chinese: false,
        },
    )?;
    let log = root.join(format!("{phase}.log"));
    let (mut child, _natives) = prepared.spawn(&log)?;
    eprintln!("Java PID {}，日志 {}", child.id(), log.display());
    let result = (|| {
        let mut reader = LaunchLog::open(&log)?;
        let mut rendering = false;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(120) {
            if let Some(status) = child.try_wait()? {
                return Err(io::Error::other(format!("Java 提前退出 {status}")));
            }
            rendering |= reader.ready()?;
            let text = String::from_utf8_lossy(&fs::read(&log)?).into_owned();
            if rendering
                && text.contains("textures/atlas/blocks.png")
                && text.contains("Sound engine started")
            {
                eprintln!("{phase}: 渲染和声音就绪 {:?}", started.elapsed());
                thread::sleep(Duration::from_secs(10));
                if child.try_wait()?.is_none() {
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(500));
        }
        Err(io::Error::other("等待游戏初始化超时"))
    })();
    let _ = child.kill();
    child.wait()?;
    if result.is_err() {
        let text = fs::read_to_string(&log)?;
        for line in text.lines().skip(text.lines().count().saturating_sub(12)) {
            eprintln!("{line}");
        }
    }
    result
}

#[test]
#[ignore = "需要 MCUGL_TEST_GAME_ROOT、图形环境及网络，会启动游戏"]
fn live_launch_repair() -> io::Result<()> {
    let source = PathBuf::from(env::var_os("MCUGL_TEST_GAME_ROOT").expect("指定游戏根目录"));
    let configured = env::var("MCUGL_TEST_JAVA").unwrap_or_else(|_| "auto".into());
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let copy = |relative: &Path| -> io::Result<()> {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::copy(source.join(relative), path)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", relative.display())))?;
        Ok(())
    };
    for path in [
        "versions/1.21.8/1.21.8.json",
        "versions/1.21.8/1.21.8.jar",
        "assets/indexes/26.json",
    ] {
        copy(Path::new(path))?;
    }
    let version = VersionProfile::resolve(&root.join("versions"), "1.21.8")?;
    let java = JavaCache::default().select(
        root,
        &configured,
        version.required_java(),
        &root.join("java-runtimes"),
        &[],
    )?;
    eprintln!("使用 Java {} ({})", java.major, java.arch);
    visit_libraries(&version, root, &java, |path, _, _| {
        copy(path.strip_prefix(root).unwrap())
    })?;
    let mut objects = BTreeMap::new();
    add_assets(
        root,
        read_json(&root.join("assets/indexes/26.json"))?,
        &mut objects,
    )?;
    let object = objects.keys().next().unwrap().clone();
    eprintln!("{} 个资源文件", objects.len());
    for path in objects.keys() {
        copy(path.strip_prefix(root).unwrap())?;
    }
    for i in 1..=3 {
        let start = Instant::now();
        repair(root, &version, &java, root, &|_, _, _| {
            panic!("完整实例不应下载")
        })?;
        eprintln!("校验 {i}: {:?}", start.elapsed());
    }
    launch(root, &version, &java, "baseline")?;
    fs::remove_file(root.join("assets/indexes/26.json"))?;
    fs::remove_file(&object)?;
    fs::remove_file(root.join("libraries/com/google/code/gson/gson/2.11.0/gson-2.11.0.jar"))?;
    let jar = root.join("versions/1.21.8/1.21.8.jar");
    // 大小和修改时间都不变时，仍需识别已改写的客户端。
    let original = fs::metadata(&jar)?.modified()?;
    let mut file = fs::OpenOptions::new().write(true).open(&jar)?;
    file.write_all(b"bad")?;
    file.set_modified(original)?;
    drop(file);
    launch(root, &version, &java, "repaired")?;
    repair(root, &version, &java, root, &|_, _, _| {
        panic!("文件完整后不应再次下载")
    })?;
    Ok(())
}
