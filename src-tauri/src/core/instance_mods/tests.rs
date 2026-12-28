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
fn prelaunch_report_only_checks_duplicate_mods() {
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
    jar("off.jar.disabled", r#"{"id":"lib","version":"0.9"}"#);
    jar(
        "server.jar",
        r#"{"id":"server","environment":"server","depends":{"x":"*"}}"#,
    );
    fs::write(mods.join("bad.jar"), b"not-a-zip").unwrap();

    // 缺失依赖、版本范围、互斥/冲突、不可读文件、停用副本均不在启动前拦截。
    let report = Inventory::for_launch(&root, "fabric")
        .unwrap()
        .report("demo".into());
    assert_eq!(report.scanned_mods, 4);
    assert!(report.issues.is_empty());

    // 只有同一主模组 ID 出现于多个启用 JAR 时才报告重复模组警告。
    jar("lib2.jar", r#"{"id":"lib","version":"2.0"}"#);
    let changed = Inventory::for_launch(&root, "fabric")
        .unwrap()
        .report("demo".into());
    assert_eq!(changed.issues.len(), 1);
    assert_eq!(changed.issues[0].kind, "duplicate");
    assert_eq!(changed.issues[0].severity, "warning");
    assert_eq!(changed.issues[0].mod_id, "lib");
    assert_eq!(changed.issues[0].files, ["lib.jar", "lib2.jar"]);
}

#[test]
fn prelaunch_parses_lenient_fabric_json_and_ignores_nested_jij_duplicates() {
    use dependencies::Inventory;
    use std::io::Write;

    let (_tmp, root) = fixture();
    let mods = root.join("mods");
    fs::create_dir_all(&mods).unwrap();

    // 含 BOM、注释、尾逗号及多行 description 的宽松 fabric.mod.json 也能正常解析。
    let lenient = "\u{FEFF}{\n// comment\n\"id\":\"emf\",\n\"name\":\"Entity Model Features\",\n\"description\":\"line 1\nline 2\",\n\"version\":\"3.3.16\",\n}";
    write_jar(&mods.join("emf-a.jar"), "fabric.mod.json", lenient);
    write_jar(&mods.join("emf-b.jar"), "fabric.mod.json", lenient);

    // 嵌套 Jar-in-Jar 包含同 ID 的 mixinextras 不应算作重复模组，且完整扫描时高版本不被低版本覆盖。
    let make_jij = |outer_id: &str, dep_range: Option<&str>, mx_ver: &str| {
        let mut child_buf = std::io::Cursor::new(Vec::new());
        {
            let mut cz = zip::ZipWriter::new(&mut child_buf);
            cz.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
                .unwrap();
            cz.write_all(format!(r#"{{"id":"mixinextras","version":"{mx_ver}"}}"#).as_bytes())
                .unwrap();
            cz.finish().unwrap();
        }
        let mut outer_buf = std::io::Cursor::new(Vec::new());
        {
            let mut oz = zip::ZipWriter::new(&mut outer_buf);
            oz.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
                .unwrap();
            let depends = dep_range
                .map(|r| format!(r#","depends":{{"mixinextras":"{r}"}}"#))
                .unwrap_or_default();
            oz.write_all(
                format!(
                    r#"{{"id":"{outer_id}","version":"1.0","jars":[{{"file":"META-INF/jars/mx.jar"}}]{depends}}}"#
                )
                .as_bytes(),
            )
            .unwrap();
            oz.start_file(
                "META-INF/jars/mx.jar",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            oz.write_all(child_buf.get_ref()).unwrap();
            oz.finish().unwrap();
        }
        outer_buf.into_inner()
    };

    fs::write(
        mods.join("a-lithium.jar"),
        make_jij("lithium", Some(">=0.5.5"), "0.5.5"),
    )
    .unwrap();
    fs::write(mods.join("z-other.jar"), make_jij("other", None, "0.5.4")).unwrap();

    // 完整扫描时 mixinextras 0.5.5 和 0.5.4 同时保留，不误报版本过低。
    let full = Inventory::scan(&root, "fabric").unwrap();
    assert!(full.problems().next().is_none());

    // 启动前检查仅报 emf 重复，不把嵌套的 mixinextras 报成重复模组。
    let report = Inventory::for_launch(&root, "fabric")
        .unwrap()
        .report("demo".into());
    assert_eq!(report.issues.len(), 1);
    assert_eq!(report.issues[0].mod_id, "emf");
    assert_eq!(report.issues[0].files, ["emf-a.jar", "emf-b.jar"]);
}
