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
