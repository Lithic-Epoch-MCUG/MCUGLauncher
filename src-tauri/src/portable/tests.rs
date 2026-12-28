use super::*;
use crate::launcher_config::LauncherConfig;

#[test]
fn move_preserves_local_selection_and_external_paths() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("旧 目录");
    let next = temp.path().join("移动后");
    fs::create_dir(&home)?;
    let dir = prepare(&home, &[])?;
    let mut cfg = LauncherConfig::load_or_create(&dir, || Ok(home.join(".minecraft")))?;
    let ext = temp.path().join("external").display().to_string();
    cfg.game_roots.push(ext.clone());
    cfg.selected_instance_id = Some(format!(
        "local:{}",
        home.canonicalize()?
            .join(".minecraft/versions/test")
            .display()
    ));
    cfg.java = home.join("MCUGL/runtime/bin/java").display().to_string();
    cfg.save(&dir)?;
    assert!(!fs::read_to_string(dir.join(launcher_config::FILE_NAME))?.contains("旧 目录"));
    fs::rename(&home, &next)?;
    let dir = prepare(&next, &[])?;
    let cfg = LauncherConfig::load_or_create(&dir, || panic!())?;
    assert_eq!(cfg.root(), next.join(".minecraft").to_string_lossy());
    assert!(cfg.game_roots.contains(&ext));
    assert_eq!(
        cfg.selected_instance_id,
        Some(format!(
            "local:{}",
            next.canonicalize()?
                .join(".minecraft/versions/test")
                .display()
        ))
    );
    assert_eq!(
        cfg.java,
        next.join("MCUGL/runtime/bin/java").to_string_lossy()
    );
    assert_eq!(
        translate(&dir, "./.minecraft/../other", false),
        "./.minecraft/../other"
    );
    Ok(())
}

#[test]
fn imports_once_without_overwriting_other_files() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let old = tempfile::tempdir()?;
    let source = [old.path().to_owned()];
    let root = home.path().join("MCUGL");
    fs::create_dir(&root)?;
    fs::write(root.join("note"), "keep")?;
    for p in [
        "frontends/dev.test.demo/1.0.0/frontend.json",
        "plugins/dev.test.demo/2.0.0/plugin.json",
        "skins/offline-skin.png",
        "pending-downloads/demo",
        "servers.json",
    ] {
        let path = old.path().join(p);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, "{}")?;
    }
    LauncherConfig::load_or_create(old.path(), || Ok(old.path().join("game")))?;
    let config = prepare(home.path(), &source)?;
    for p in [
        "plugins/dev.test.demo/1.0.0/frontend.json",
        "plugins/dev.test.demo/2.0.0/plugin.json",
        "data/skins/offline-skin.png",
        "tasks/pending-downloads/demo",
    ] {
        assert!(root.join(p).is_file(), "{p}");
    }
    assert!(!root.join("frontends").exists());
    assert_eq!(fs::read_to_string(root.join("note"))?, "keep");
    assert!(crate::frontends::remove(&config, "dev.test.demo", None).unwrap());
    assert!(
        root.join("plugins/dev.test.demo/2.0.0/plugin.json")
            .is_file()
    );
    assert!(
        old.path()
            .join("frontends/dev.test.demo/1.0.0/frontend.json")
            .is_file()
    );
    fs::write(config.join("servers.json"), "[]")?;
    prepare(home.path(), &source)?;
    assert_eq!(fs::read_to_string(config.join("servers.json"))?, "[]");
    assert!(!root.join("plugins/dev.test.demo/1.0.0").exists());
    Ok(())
}

#[test]
fn occupied_directory_is_not_adopted() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let dir = home.path().join("MCUGL/config");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("other"), "keep")?;
    assert!(prepare(home.path(), &[]).is_err());
    assert_eq!(fs::read_to_string(dir.join("other"))?, "keep");
    Ok(())
}

#[test]
fn resume_after_relocation_preserves_scope() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let old = tempfile::tempdir()?;
    let mut cfg = LauncherConfig::load_or_create(old.path(), || Ok(old.path().join("game")))?;
    cfg.java = old
        .path()
        .join("java-runtimes/bin/java.exe")
        .display()
        .to_string();
    cfg.offline_skin = Some(old.path().join("skins/player.png").display().to_string());
    cfg.save(old.path())?;
    let source = [old.path().to_owned()];
    let dir = prepare(home.path(), &source)?;
    let root = home.path().join("MCUGL");
    let scope = fs::read(dir.join(".credential-scope"))?;
    // 模拟已写入新路径、已创建凭据标识、最终提交前这三个中断点。
    for phase in ["Relocate", "Credentials", "Verify"] {
        let pending = root.join(".portable-import");
        fs::rename(root.join(READY), &pending)?;
        let mut record: serde_json::Value = serde_json::from_slice(&fs::read(&pending)?)?;
        record["phase"] = phase.into();
        fs::write(&pending, serde_json::to_vec(&record)?)?;
        prepare(home.path(), &source)?;
        assert!(!pending.exists());
        assert_eq!(fs::read(dir.join(".credential-scope"))?, scope);
    }
    let cfg = LauncherConfig::load_or_create(&dir, || panic!())?;
    assert_eq!(
        Path::new(&cfg.java),
        root.join("runtime/java-runtimes/bin/java.exe")
    );
    assert_eq!(
        Path::new(cfg.offline_skin.as_ref().unwrap()),
        root.join("data/skins/player.png")
    );
    assert_eq!(fs::read(dir.join(".credential-scope"))?, scope);
    Ok(())
}

#[test]
fn changed_source_or_destination_stops_resume_without_overwriting() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let old = tempfile::tempdir()?;
    LauncherConfig::load_or_create(old.path(), || Ok(old.path().join("game")))?;
    let source = [old.path().to_owned()];
    let dir = prepare(home.path(), &source)?;
    let root = home.path().join("MCUGL");
    let pending = root.join(".portable-import");
    fs::rename(root.join(READY), &pending)?;
    let dst = dir.join(launcher_config::FILE_NAME);
    let src = old.path().join(launcher_config::FILE_NAME);
    let original = fs::read(&src)?;
    let copied = fs::read(&dst)?;
    fs::write(&src, b"changed source")?;
    assert!(prepare(home.path(), &source).is_err());
    assert_eq!(fs::read(&dst)?, copied);
    fs::write(&src, &original)?;
    fs::write(&dst, b"changed destination")?;
    assert!(prepare(home.path(), &source).is_err());
    assert_eq!(fs::read(&dst)?, b"changed destination");
    assert!(pending.exists() && !root.join(READY).exists());
    fs::write(&dst, copied)?;
    prepare(home.path(), &source)?;
    assert!(root.join(READY).exists());
    Ok(())
}

#[test]
fn interrupted_copy_reuses_identical_files_and_rejects_different_bytes() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let old = tempfile::tempdir()?;
    LauncherConfig::load_or_create(old.path(), || Ok(old.path().join("game")))?;
    let source = [old.path().to_owned()];
    fs::write(old.path().join("servers.json"), b"[1]")?;
    let root = home.path().join("MCUGL");
    fs::create_dir_all(root.join("config"))?;
    fs::File::create_new(root.join(".portable-import"))?;
    let servers = root.join("config/servers.json");
    fs::write(&servers, b"[2]")?;
    assert!(prepare(home.path(), &source).is_err());
    assert_eq!(fs::read(&servers)?, b"[2]");
    fs::write(&servers, b"[1]")?;
    prepare(home.path(), &source)?;
    assert!(root.join(READY).exists());
    assert_eq!(fs::read(&servers)?, b"[1]");
    Ok(())
}

#[test]
fn damaged_journal_does_not_restart_migration() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path().join("MCUGL");
    fs::create_dir(&root)?;
    fs::write(root.join(".portable-import"), b"{")?;
    assert!(prepare(home.path(), &[]).is_err());
    assert!(!root.join(READY).exists());
    assert!(!root.join("config/.credential-scope").exists());
    Ok(())
}
