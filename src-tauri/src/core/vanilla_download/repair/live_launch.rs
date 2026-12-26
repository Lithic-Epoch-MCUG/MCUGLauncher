//! 使用本地原版文件创建一次性实例，不读取账号或复制用户游戏数据。
use super::*;
mod diagnostics;
mod direct_connect;
mod mod_dependencies;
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
    launch_checked(root, version, java, phase, |_| Ok(()))
}

fn launch_checked(
    root: &Path,
    version: &VersionProfile,
    java: &JavaRuntime,
    phase: &str,
    check: impl Fn(&str) -> io::Result<()>,
) -> io::Result<()> {
    let start = Instant::now();
    prepare(root, version, java, root)?;
    eprintln!("{phase}: 文件准备 {:?}", start.elapsed());
    let player = offline_profile("RepairTest")?;
    let prepared = prepare_launch(
        version,
        LaunchOptions {
            root,
            version_dir: &root.join("versions").join(&version.id),
            natives_fallback_dir: None,
            java,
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
                && (text.contains("textures/atlas/blocks.png")
                    || text.contains("textures-atlas")
                    || text.contains("blocks-atlas"))
                && text.contains("Sound engine started")
            {
                eprintln!("{phase}: 渲染和声音就绪 {:?}", started.elapsed());
                thread::sleep(Duration::from_secs(10));
                if child.try_wait()?.is_none() {
                    return check(&String::from_utf8_lossy(&fs::read(&log)?));
                }
            }
            thread::sleep(Duration::from_millis(500));
        }
        Err(io::Error::other("等待游戏初始化超时"))
    })();
    let _ = child.kill();
    child.wait()?;
    if result.is_err() {
        let bytes = fs::read(&log).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        for line in text.lines().skip(text.lines().count().saturating_sub(12)) {
            eprintln!("{line}");
        }
    }
    result
}

#[test]
#[ignore = "需要 MCUGL_TEST_GAME_ROOT、图形环境及网络，会启动游戏"]
fn live_launch_repair() -> io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let configured = env::var("MCUGL_TEST_JAVA").unwrap_or_else(|_| "auto".into());
    let (version, java, object) = copy_base(root, "1.21.8", Some(&configured))?;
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

fn copy_base(
    root: &Path,
    game: &str,
    configured: Option<&str>,
) -> io::Result<(VersionProfile, JavaRuntime, PathBuf)> {
    let source = PathBuf::from(env::var_os("MCUGL_TEST_GAME_ROOT").expect("指定游戏根目录"));
    if !safe_component(game) {
        return Err(invalid("游戏版本无效。"));
    }
    let copy = |relative: &Path| -> io::Result<()> {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::copy(source.join(relative), path)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", relative.display())))?;
        Ok(())
    };
    for suffix in ["json", "jar"] {
        copy(
            &Path::new("versions")
                .join(game)
                .join(format!("{game}.{suffix}")),
        )?;
    }
    let version = VersionProfile::resolve(&root.join("versions"), game)?;
    let id = version.asset_id();
    if !safe_component(id) {
        return Err(invalid("资源索引无效。"));
    }
    let index = Path::new("assets/indexes").join(format!("{id}.json"));
    copy(&index)?;
    let managed = root.join("java-runtimes");
    let major = version.required_java();
    let java = match configured {
        Some(path) => JavaCache::default().select(root, path, major, &managed, &[])?,
        // 隔离系统已有的 Java，强制覆盖首次自动安装流程。
        None => crate::core::java_runtime::select_or_install("auto", major, &managed, Vec::new)?,
    };
    eprintln!("使用 Java {} ({})", java.major, java.arch);
    visit_libraries(&version, root, &java, |path, _, _| {
        copy(path.strip_prefix(root).unwrap())
    })?;
    let mut objects = BTreeMap::new();
    add_assets(root, read_json(&root.join(index))?, &mut objects)?;
    let object = objects
        .keys()
        .next()
        .ok_or_else(|| invalid("资源索引为空。"))?
        .clone();
    for path in objects.keys() {
        copy(path.strip_prefix(root).unwrap())?;
    }
    Ok((version, java, object))
}

/// MCUGL_TEST_GAME_ROOT 指向包含原版的游戏目录。通过 MCUGL_TEST_PROFILE
/// 指定测试组合，例如 1.20.1/forge/47.4.32 或仅填 1.12.2。
#[test]
#[ignore = "需要本地原版、网络和图形环境，会下载 Java、安装加载器并启动游戏"]
fn live_managed_profile() -> io::Result<()> {
    run_profile(None, launch)
}

fn run_profile(
    configured: Option<&str>,
    run: impl FnOnce(&Path, &VersionProfile, &JavaRuntime, &str) -> io::Result<()>,
) -> io::Result<()> {
    use crate::core::{forge, meta_loader::MetaLoader, neoforge, vanilla_download::VersionTarget};
    let spec = env::var("MCUGL_TEST_PROFILE").expect("指定游戏版本和可选的加载器版本");
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    // 与启动器初始化一致，允许 Java 模块等大文件分段下载和断点续传。
    crate::core::file_download::init_cache(root);
    let fields: Vec<_> = spec.split('/').collect();
    let (game, kind, loader) = match fields.as_slice() {
        [game] => (*game, "", ""),
        [
            game,
            kind @ ("forge" | "neoforge" | "fabric" | "quilt"),
            loader,
        ] => (*game, *kind, *loader),
        _ => return Err(invalid("测试组合格式错误。")),
    };
    let (base, java, _) = copy_base(root, game, configured)?;
    if kind.is_empty() {
        return run(root, &base, &java, "vanilla");
    }
    let managed = root.join("java-runtimes");
    let paths = (
        java.executable
            .to_str()
            .ok_or_else(|| invalid("Java 路径无效。"))?,
        managed.as_path(),
    );
    let target = VersionTarget {
        name: Some("loader-test"),
        owner: None,
    };
    let client = DownloadClient::minecraft().map_err(io::Error::other)?;
    let report = |_: &str, _: Option<(u64, u64)>| Ok(());
    match kind {
        "forge" => forge::install(&client, root, game, loader, target, paths, report)?,
        "neoforge" => neoforge::install(&client, root, game, loader, target, paths, report)?,
        _ => {
            let meta = if kind == "fabric" {
                MetaLoader::Fabric
            } else {
                MetaLoader::Quilt
            };
            meta.install(&client, root, game, loader, target, report)?;
        }
    }
    let version = VersionProfile::resolve(&root.join("versions"), "loader-test")?;
    assert!(java.major >= version.required_java());
    run(root, &version, &java, kind)
}

#[test]
#[ignore = "需要专用测试账号和已启动的本机在线认证服，使用临时实例验证进服"]
fn live_external_join() -> io::Result<()> {
    use crate::core::{
        external_auth::{injector, launch},
        microsoft::store::{CredentialStore, load_accounts},
    };
    let config = PathBuf::from(env::var_os("MCUGL_TEST_EXTERNAL_DIR").unwrap());
    let api = env::var("MCUGL_TEST_EXTERNAL_ROOT").unwrap();
    let accounts = load_accounts(&config)?;
    let mut matches = accounts
        .iter()
        .filter(|a| a.kind == "external" && a.api_url.as_deref() == Some(&api));
    let account = matches.next().ok_or_else(|| invalid("找不到测试账号"))?;
    assert!(matches.next().is_none());
    let id = env::var("MCUGL_TEST_PROFILE").unwrap();
    let port: u16 = env::var("MCUGL_TEST_LOCAL_PORT").unwrap().parse().unwrap();
    let server_log = PathBuf::from(env::var_os("MCUGL_TEST_SERVER_LOG").unwrap());
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let (version, java, _) = copy_base(root, &id, Some(&env::var("MCUGL_TEST_JAVA").unwrap()))?;
    prepare(root, &version, &java, root)?;
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .build()
        .map_err(io::Error::other)?;
    let download = Instant::now();
    let jar = injector::fallback_test_jar(root, &client)?;
    eprintln!("备用源下载与校验 {:?}", download.elapsed());
    let auth = Instant::now();
    let player = launch::resolve_profile(&config, &CredentialStore::new(&config), account)
        .map_err(io::Error::other)?;
    eprintln!("外置凭据校验 {:?}", auth.elapsed());
    fs::write(root.join("options.txt"), "onboardAccessibility:false\n")?;
    let prepared = prepare_launch(
        &version,
        LaunchOptions {
            root,
            version_dir: &root.join("versions").join(&id),
            natives_fallback_dir: None,
            java: &java,
            player: &player,
            java_agent: Some(injector::java_agent_argument(&jar, &api)),
            ram_mb: 2048,
            width: 854,
            height: 480,
            jvm_arguments: "",
            window_title: "",
            server: &format!("127.0.0.1:{port}"),
            full_screen: false,
            auto_chinese: false,
        },
    )?;
    let uuid = uuid::Uuid::parse_str(&player.uuid).map_err(|_| invalid("测试角色 UUID 无效"))?;
    let verified = format!("UUID of player {} is {uuid}", player.name);
    let joined = format!("{} joined the game", player.name);
    use std::io::{Read, Seek, SeekFrom};
    let mut server = fs::File::open(server_log)?;
    server.seek(SeekFrom::End(0))?;
    let log = root.join("external.log");
    let (mut child, _natives) = prepared.spawn(&log)?;
    let start = Instant::now();
    let result = (|| {
        let mut connecting = None;
        let mut bytes = Vec::new();
        while start.elapsed() < Duration::from_secs(100) {
            if child.try_wait()?.is_some() {
                return Err(invalid("客户端提前退出"));
            }
            if connecting.is_none()
                && String::from_utf8_lossy(&fs::read(&log)?).contains("Connecting to 127.0.0.1")
            {
                eprintln!("客户端开始直连 {:?}", start.elapsed());
                connecting = Some(Instant::now());
            }
            server.read_to_end(&mut bytes)?;
            let output = String::from_utf8_lossy(&bytes);
            if output.contains(&verified) && output.contains(&joined) {
                eprintln!("服务端确认 UUID 和进服，游戏启动后 {:?}", start.elapsed());
                return Ok(());
            }
            if let Some(since) = connecting
                && output.contains("lost connection:")
            {
                eprintln!("直连后 {:?} 断开", since.elapsed());
                return Err(invalid(if output.contains(&verified) {
                    "服务端确认 UUID 后断开"
                } else {
                    "服务端确认 UUID 前断开"
                }));
            }
            thread::sleep(Duration::from_millis(200));
        }
        Err(invalid("未收到服务端进服确认"))
    })();
    let _ = child.kill();
    child.wait()?;
    if result.is_err() {
        let text = String::from_utf8_lossy(&fs::read(log)?).to_lowercase();
        for marker in [
            "connecting to",
            "invalid session",
            "failed to log in",
            "authlib-injector",
            "sslhandshakeexception",
            "connectexception",
            "unknownhostexception",
            "timed out",
            "failed to verify",
            "failed to download",
            "authentication servers",
            "invalid credentials",
        ] {
            if text.contains(marker) {
                eprintln!("客户端诊断：{marker}");
            }
        }
    }
    result
}
