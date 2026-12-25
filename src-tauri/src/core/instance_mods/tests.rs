use std::{ffi::OsStr, io::Write};

use tempfile::TempDir;
use zip::{ZipWriter, write::SimpleFileOptions};

use super::*;
use crate::core::paths::validate_filename;

fn fixture() -> (TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let version = temp.path().join("versions").join("test");
    fs::create_dir_all(&version).unwrap();
    let root = game_dir(&version).unwrap();
    (temp, root)
}

#[test]
fn content_archives_use_separate_folders_and_never_replace_files() {
    use crate::core::mod_sources::ContentKind;
    let (_temp, root) = fixture();
    let name = OsStr::new("pack.zip");
    for (kind, folder) in [
        (ContentKind::Resourcepack, "resourcepacks"),
        (ContentKind::Shader, "shaderpacks"),
    ] {
        let destination = content_destination(&root, name, kind).unwrap();
        assert_eq!(destination, root.join(folder).join(name));
        let mut staged = tempfile::NamedTempFile::new_in(destination.parent().unwrap()).unwrap();
        staged.write_all(b"verified").unwrap();
        publish(&root, kind, &destination, staged).unwrap();
        assert!(content_destination(&root, name, kind).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"verified");
        assert!(content_destination(&root, OsStr::new("mod.jar"), kind).is_err());
    }
    for kind in [
        ContentKind::Datapack,
        ContentKind::Modpack,
        ContentKind::Mod,
    ] {
        assert!(content_destination(&root, name, kind).is_err());
    }
}

fn write_jar(path: &Path, entry: &str, text: &str) {
    let mut archive = ZipWriter::new(fs::File::create(path).unwrap());
    archive
        .start_file(entry, SimpleFileOptions::default())
        .unwrap();
    archive.write_all(text.as_bytes()).unwrap();
    archive.finish().unwrap();
}

#[test]
fn empty_or_missing_mods_directory() {
    let (_temp, root) = fixture();
    assert!(scan(&root).unwrap().is_empty());
    fs::create_dir(root.join("mods")).unwrap();
    assert!(scan(&root).unwrap().is_empty());
}

#[test]
fn scans_real_names_metadata_and_bad_jars() {
    let (_temp, root) = fixture();
    let mods = mods_dir(&root, true).unwrap();
    write_jar(
        &mods.join("fabric.jar"),
        "fabric.mod.json",
        r#"{"id":"sample","name":"Fabric sample","version":"7.0"}"#,
    );
    write_jar(
        &mods.join("forge.jar.disabled"),
        "META-INF/neoforge.mods.toml",
        "[[mods]]\nmodId = 'sample'\ndisplayName = 'Forge sample'\nversion = '2.0'\n",
    );
    fs::write(mods.join("sample-mod-1.2.jar"), b"bad jar").unwrap();
    fs::write(mods.join("ignored.txt"), b"ignored").unwrap();
    let items = scan(&root).unwrap();
    assert_eq!(items.len(), 3);
    assert!(items[0].enabled);
    assert_eq!(items[0].name, "Fabric sample");
    assert_eq!(items[0].version, "7.0");
    assert!(!items[1].enabled);
    assert_eq!(items[1].name, "Forge sample");
    assert_eq!(items[1].file, "forge.jar.disabled");
    assert_eq!(items[1].version, "2.0");
    assert!(Path::new(&items[1].path).is_absolute());
    assert_eq!(items[2].name, "sample-mod");
    assert_eq!(items[2].version, "1.2");
    assert_eq!(items[2].size, 7);
    assert_eq!(items[2].id, scan(&root).unwrap()[2].id);
}

#[test]
fn refuses_invalid_names_and_reports_missing_mods() {
    let (_temp, root) = fixture();
    for name in [
        "../x.jar",
        r"..\x.jar",
        "/x.jar",
        r"C:\x.jar",
        "CON.jar",
        "nul.jar",
        "LPT1.jar",
        "bad?.jar",
    ] {
        assert_eq!(
            validate_filename(OsStr::new(name)).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            install_destination(&root, OsStr::new(name))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }
    assert_eq!(
        delete(&root, "../outside.jar").unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        delete(&root, &scan::id(OsStr::new("missing.jar")))
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn install_and_toggle_preserve_existing_files() {
    let (_temp, root) = fixture();
    let name = OsStr::new("test.jar");
    let path = install_destination(&root, name).unwrap();
    fs::write(&path, b"old").unwrap();
    assert_eq!(
        install_destination(&root, name).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    let staged = tempfile::NamedTempFile::new_in(path.parent().unwrap()).unwrap();
    assert_eq!(
        publish(
            &root,
            crate::core::mod_sources::ContentKind::Mod,
            &path,
            staged
        )
        .unwrap_err()
        .kind(),
        io::ErrorKind::AlreadyExists
    );

    let disabled = path.with_extension("jar.disabled");
    fs::write(&disabled, b"other").unwrap();
    let id = scan::id(name);
    assert_eq!(
        toggle(&root, &id, false).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert_eq!(fs::read(&disabled).unwrap(), b"other");
}

#[test]
fn toggle_retries_and_delete_updates_disk() {
    let (_temp, root) = fixture();
    let path = install_destination(&root, OsStr::new("test.jar")).unwrap();
    fs::write(&path, b"mod").unwrap();
    let id = scan(&root).unwrap().remove(0).id;
    assert_eq!(toggle(&root, &id, true).unwrap(), (id.clone(), false));
    let (disabled_id, changed) = toggle(&root, &id, false).unwrap();
    assert!(changed);
    assert!(!path.exists());
    assert_eq!(
        toggle(&root, &id, false).unwrap(),
        (disabled_id.clone(), false)
    );
    assert_eq!(
        toggle(&root, &disabled_id, true).unwrap(),
        (id.clone(), true)
    );
    assert_eq!(fs::read(&path).unwrap(), b"mod");
    delete(&root, &id).unwrap();
    assert!(scan(&root).unwrap().is_empty());
    assert_eq!(
        delete(&root, &id).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert_eq!(
        toggle(&root, &id, true).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn case_conflicts_follow_platform_policy() {
    let (_temp, root) = fixture();
    let path = install_destination(&root, OsStr::new("Example.jar")).unwrap();
    fs::write(path, b"existing").unwrap();
    let result = install_destination(&root, OsStr::new("example.jar"));
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    #[cfg(target_os = "linux")]
    assert!(result.is_ok());
}

#[cfg(unix)]
#[test]
fn rejects_linked_directories_and_files() {
    use std::os::unix::fs::symlink;

    let (_temp, root) = fixture();
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), root.join("mods")).unwrap();
    assert_eq!(scan(&root).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    fs::remove_file(root.join("mods")).unwrap();

    let mods = mods_dir(&root, true).unwrap();
    symlink(outside.path().join("missing.jar"), mods.join("link.jar")).unwrap();
    let link_id = scan::id(OsStr::new("link.jar"));
    assert_eq!(
        delete(&root, &link_id).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );

    assert!(scan(&root).unwrap().is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn preserves_non_utf8_names() {
    use std::os::unix::ffi::OsStrExt;

    let (_temp, root) = fixture();
    let mods = mods_dir(&root, true).unwrap();
    let name = OsStr::from_bytes(b"mod-\xff.jar");
    fs::write(mods.join(name), b"mod").unwrap();
    let items = scan(&root).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, scan::id(name));
    delete(&root, &items[0].id).unwrap();
    assert!(!mods.join(name).exists());
}

#[test]
fn oversized_metadata_falls_back_to_filename() {
    let (_temp, root) = fixture();
    let mods = mods_dir(&root, true).unwrap();
    let mut metadata = String::from(r#"{"id":"oversized","name":"Wrong name","version":"0"}"#);
    metadata.push_str(&" ".repeat(256 * 1024));
    write_jar(&mods.join("large-3.2.jar"), "fabric.mod.json", &metadata);
    let item = scan(&root).unwrap().remove(0);
    assert_eq!(item.name, "large");
    assert_eq!(item.version, "3.2");
}

#[test]
fn prelaunch_report_distinguishes_conflicts_missing_and_disabled() {
    use dependencies::Inventory;
    let (_tmp, root) = fixture();
    let mods = root.join("mods");
    fs::create_dir_all(&mods).unwrap();
    let jar = |name: &str, body: &str| write_jar(&mods.join(name), "fabric.mod.json", body);
    jar(
        "main.jar",
        r#"{"id":"owner","depends":{"missing":"*","off":"*","lib":">=2","alias":"*","minecraft":"1.20.1"},"breaks":{"lib":"<2","absent":"*"},"conflicts":{"lib":"*","alias":">=2"}}"#,
    );
    jar(
        "lib.jar",
        r#"{"id":"lib","version":"1.0","provides":["alias"]}"#,
    );
    jar("off.jar.disabled", r#"{"id":"off"}"#);
    jar(
        "server.jar",
        r#"{"id":"server","environment":"server","depends":{"x":"*"}}"#,
    );
    let inv = Inventory::for_launch(&root, "fabric").unwrap();
    let report = inv.report("demo".into());
    assert_eq!(report.scanned_mods, 3);
    assert_eq!(inv.problems().count(), 3);
    let kinds = report
        .issues
        .iter()
        .map(|issue| issue.kind.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        ["breaks", "disabled", "missing", "version", "conflicts"]
    );
    assert_eq!(report.issues[3].installed_version, "1.0");
    assert_eq!(report.issues[4].severity, "warning");
    assert_eq!(report.issues[0].files, ["main.jar"]);
    fs::rename(mods.join("off.jar.disabled"), mods.join("off.jar")).unwrap();
    jar("lib2.jar", r#"{"id":"lib","version":"1.0"}"#);
    fs::write(mods.join("bad.jar"), b"bad").unwrap();
    let changed = Inventory::for_launch(&root, "fabric")
        .unwrap()
        .report("demo".into());
    assert!(changed.issues.iter().all(|i| i.kind != "disabled"));
    assert!(
        changed
            .issues
            .iter()
            .any(|i| i.kind == "duplicate" && i.files == ["lib.jar", "lib2.jar"])
    );
    assert!(
        changed
            .issues
            .iter()
            .any(|i| i.kind == "unreadable" && i.severity == "warning")
    );
}

#[test]
fn prelaunch_respects_quilt_exceptions_and_neoforge_sides() {
    use dependencies::Inventory;
    let (_tmp, root) = fixture();
    let mods = root.join("mods");
    fs::create_dir_all(&mods).unwrap();
    write_jar(
        &mods.join("one.jar"),
        "quilt.mod.json",
        r#"{"quilt_loader":{"id":"one","breaks":[{"id":"two","unless":"bridge"}]}}"#,
    );
    write_jar(
        &mods.join("two.jar"),
        "fabric.mod.json",
        r#"{"id":"two","version":"custom"}"#,
    );
    let check = || {
        Inventory::for_launch(&root, "quilt")
            .unwrap()
            .report("demo".into())
            .issues
    };
    assert_eq!(check()[0].kind, "breaks");
    write_jar(
        &mods.join("bridge.jar"),
        "fabric.mod.json",
        r#"{"id":"bridge"}"#,
    );
    assert!(check().is_empty());

    let (_tmp, root) = fixture();
    let mods = root.join("mods");
    fs::create_dir_all(&mods).unwrap();
    write_jar(
        &mods.join("a.jar"),
        "META-INF/neoforge.mods.toml",
        r#"
[[mods]]
modId="a"
[[dependencies.a]]
modId="b"
type="incompatible"
versionRange="[1,2)"
[[dependencies.a]]
modId="b"
type="discouraged"
side="SERVER"
"#,
    );
    write_jar(
        &mods.join("b.jar"),
        "META-INF/neoforge.mods.toml",
        "[[mods]]\nmodId='b'\nversion='1.5'",
    );
    let issues = Inventory::for_launch(&root, "neoforge")
        .unwrap()
        .report("demo".into())
        .issues;
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].kind, "breaks");
}
