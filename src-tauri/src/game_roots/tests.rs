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
