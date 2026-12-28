use super::*;

#[test]
fn local_first_then_siblings_then_official() -> io::Result<()> {
    let t = tempfile::tempdir()?;
    let home = t.path().join("启动 器");
    let official = t.path().join("official");
    for name in [".minecraft", "B", "A", "nested/ignored", "MCUGL"] {
        fs::create_dir_all(home.join(name).join("versions"))?;
    }
    fs::create_dir_all(official.join("versions"))?;
    let sentinel = home.join(".minecraft/versions/user.txt");
    fs::write(&sentinel, "keep")?;
    let dir = portable::prepare(&home, &[])?;
    let mut cfg = load(&dir, Some(&official))?;
    assert_eq!(
        cfg.game_roots,
        [".minecraft", "A", "B"]
            .map(|name| home.join(name).display().to_string())
            .into_iter()
            .chain([official.display().to_string()])
            .collect::<Vec<_>>()
    );
    cfg.select_root(home.join("B").display().to_string());
    cfg.game_roots.push(home.join("B/.").display().to_string());
    cfg.remove_root(&home.join("A").display().to_string());
    cfg.save(&dir)?;
    let cfg = load(&dir, Some(&official))?;
    assert_eq!(cfg.root(), home.join("B").to_string_lossy());
    assert_eq!(cfg.game_roots.len(), 3);
    assert_eq!(fs::read_to_string(sentinel)?, "keep");
    Ok(())
}

#[test]
fn sibling_survives_move_and_external_reconnect() -> io::Result<()> {
    let t = tempfile::tempdir()?;
    let home = t.path().join("old");
    let next = t.path().join("新 位置");
    fs::create_dir_all(home.join("游戏 包/versions"))?;
    let dir = portable::prepare(&home, &[])?;
    let mut cfg = load(&dir, None)?;
    assert!(!home.join(".minecraft").exists());
    let external = t.path().join("usb");
    let other = t.path().join("other");
    fs::create_dir_all(&other)?;
    cfg.select_root(other.display().to_string());
    cfg.select_root(external.display().to_string());
    cfg.selected_instance_id = Some("local:usb-instance".into());
    cfg.save(&dir)?;
    fs::rename(&home, &next)?;
    let dir = portable::prepare(&next, &[])?;
    for _ in 0..2 {
        let cfg = load(&dir, None)?;
        assert_eq!(cfg.root(), next.join("游戏 包").to_string_lossy());
        assert_eq!(cfg.game_roots.len(), 3);
        assert!(!external.exists());
    }
    fs::create_dir_all(external.join("versions"))?;
    let cfg = load(&dir, None)?;
    assert_eq!(cfg.root(), external.to_string_lossy());
    assert_eq!(
        cfg.selected_instance_id.as_deref(),
        Some("local:usb-instance")
    );
    assert!(cfg.disconnected_root.is_none());
    Ok(())
}

#[test]
fn creates_only_when_nothing_usable() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let dir = portable::prepare(home.path(), &[])?;
    let cfg = load(&dir, None)?;
    assert!(Path::new(cfg.root()).join("versions").is_dir());
    let other = tempfile::tempdir()?;
    let second = portable::prepare(other.path(), &[])?;
    let cfg2 = load(&second, Some(Path::new(cfg.root())))?;
    assert_eq!(cfg2.root(), cfg.root());
    assert!(!other.path().join(".minecraft").exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn occupied_drive_is_not_adopted_and_original_can_return() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("app");
    let ext = temp.path().join("external");
    let unplugged = temp.path().join("unplugged");
    fs::create_dir_all(&home)?;
    fs::create_dir_all(ext.join("versions"))?;
    let dir = portable::prepare(&home, &[])?;
    let cfg = load(&dir, Some(&ext))?;
    let path = ext.display().to_string();
    let id = cfg.volume_roots[&path];
    fs::rename(&ext, &unplugged)?;
    fs::create_dir_all(ext.join("versions"))?;
    for _ in 0..2 {
        let cfg = load(&dir, Some(&ext))?;
        assert_eq!(cfg.volume_roots[&path], id);
        assert!(!cfg.verified_roots().any(|root| root == &path));
        assert_eq!(Path::new(cfg.root()), home.join(".minecraft"));
        assert_eq!(cfg.disconnected_root.unwrap().0, path);
    }
    fs::rename(&ext, temp.path().join("other"))?;
    fs::rename(unplugged, &ext)?;
    assert_eq!(load(&dir, None)?.root(), path);
    Ok(())
}

#[cfg(windows)]
#[test]
fn rejects_replaced_drive_in_live_session() -> io::Result<()> {
    let t = tempfile::tempdir()?;
    let home = t.path().join("app");
    let ext = t.path().join("external");
    fs::create_dir_all(&home)?;
    let seed = || -> io::Result<()> {
        let game = ext.join("versions/test");
        fs::create_dir_all(&game)?;
        fs::write(game.join("test.json"), br#"{"id":"test"}"#)
    };
    seed()?;
    let dir = portable::prepare(&home, &[])?;
    let cfg = load(&dir, Some(&ext))?;
    let backend = crate::state::Backend::from_config(dir, cfg)?;
    let data = backend.data.lock().unwrap();
    let id = data.state.instances[0].id.clone();
    fs::rename(&ext, t.path().join("unplugged"))?;
    seed()?;
    assert!(!data.state.config.matches_root(data.state.config.root()));
    let resolved = Path::new(id.strip_prefix("local:").unwrap());
    assert!(data.state.config.verify_game_path(resolved).is_err());
    let result = crate::commands::instance_mods::game_dir(&data, &id);
    assert!(
        result.is_err(),
        "accepted replacement directory {:?}",
        result.ok()
    );
    Ok(())
}
#[test]
fn migrated_backups_follow_portable_game() -> io::Result<()> {
    use crate::core::saves;
    let t = tempfile::tempdir()?;
    let home = t.path().join("app");
    let moved = t.path().join("new");
    let old = tempfile::tempdir()?;
    let game = home.join(".minecraft/versions/test");
    fs::create_dir_all(game.join("saves/world"))?;
    fs::write(game.join("saves/world/level.dat"), b"world")?;
    LauncherConfig::load_or_create(old.path(), || Ok(home.join(".minecraft")))?;
    let game = game.canonicalize()?;
    let (backup_id, _) = saves::backup(old.path(), &game)?;
    let shared = home.join(".minecraft").canonicalize()?;
    fs::create_dir_all(shared.join("saves/shared"))?;
    fs::write(shared.join("saves/shared/level.dat"), b"shared")?;
    saves::backup(old.path(), &shared)?;
    let dir = portable::prepare(&home, &[old.path().to_owned()])?;
    assert_eq!(saves::list(&dir, &game)?.len(), 1);
    saves::backup(&dir, &game)?;
    assert_eq!(saves::list(&dir, &game)?.len(), 2);
    fs::rename(&home, &moved)?;
    let dir = portable::prepare(&moved, &[])?;
    let shared = moved.join(".minecraft").canonicalize()?;
    let game = shared.join("versions/test").canonicalize()?;
    assert_eq!(saves::list(&dir, &game)?.len(), 2);
    assert_eq!(saves::list(&dir, &shared)?.len(), 1);
    let restored = saves::restore(&dir, &game, &backup_id, "world")?;
    assert_ne!(restored, "world");
    assert_eq!(
        fs::read(game.join("saves").join(restored).join("level.dat"))?,
        b"world"
    );
    Ok(())
}

fn legacy_fixture() -> io::Result<(tempfile::TempDir, PathBuf)> {
    let t = tempfile::tempdir()?;
    let home = t.path().join("source");
    let old = t.path().join("legacy");
    let dest = t.path().join("copy");
    fs::create_dir_all(home.join(".minecraft/versions/test/mods"))?;
    let home = home.canonicalize()?;
    let root = home.join(".minecraft");
    let game = root.join("versions").join("test");
    fs::write(game.join("test.json"), br#"{"id":"test"}"#)?;
    let id = format!("local:{}", game.display());
    let cfg = LauncherConfig::load_or_create(&old, || Ok(root.clone()))?;
    let (mut settings, _) = crate::launch_options::resolve(&old, &id, &cfg);
    settings.ram_mb = 6144;
    settings.java = old.join("java-runtimes/bin/java.exe").display().to_string();
    settings.jvm_arguments = "-Ddemo=true".into();
    crate::launch_options::save(&old, id, Some(settings), Some("custom"))?;
    fs::create_dir_all(old.join("java-runtimes/bin"))?;
    fs::write(old.join("java-runtimes/bin/java.exe"), b"fixture")?;
    let dir = portable::prepare(&home, &[old])?;
    let config = load(&dir, None)?;
    let backend = crate::state::Backend::from_config(dir, config)?;
    drop(backend);
    crate::core::local_files::copy_tree(&home, &dest)?;
    Ok((t, dest.canonicalize()?))
}

#[test]
fn legacy_copy_uses_its_own_root() -> io::Result<()> {
    let (_t, dest) = legacy_fixture()?;
    let dir = portable::prepare(&dest, &[])?;
    let cfg = load(&dir, None)?;
    assert_eq!(
        Path::new(cfg.root()).canonicalize()?,
        dest.join(".minecraft")
    );
    Ok(())
}

#[test]
fn legacy_copy_keeps_instance_overrides() -> io::Result<()> {
    let (_t, dest) = legacy_fixture()?;
    let dir = portable::prepare(&dest, &[])?;
    let id = format!(
        "local:{}",
        dest.join(".minecraft")
            .join("versions")
            .join("test")
            .display()
    );
    let (s, inherited) = crate::launch_options::resolve(&dir, &id, &LauncherConfig::default());
    assert!(!inherited);
    assert_eq!(s.ram_mb, 6144);
    assert_eq!(
        crate::launch_options::names(&dir)
            .get(&id)
            .map(String::as_str),
        Some("custom")
    );
    assert_eq!(s.jvm_arguments, "-Ddemo=true");
    assert_eq!(
        Path::new(&s.java).canonicalize()?,
        dest.join("MCUGL/runtime/java-runtimes/bin/java.exe")
            .canonicalize()?
    );
    Ok(())
}
