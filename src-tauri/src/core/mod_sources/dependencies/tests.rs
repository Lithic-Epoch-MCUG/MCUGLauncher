use super::*;
use crate::core::{
    instance_mods::dependencies::Inventory,
    mod_sources::{ModFile, download_client, records, updates},
};
use std::io::Write;
use tempfile::NamedTempFile;

fn jar(name: &str, body: &str) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    z.start_file(name, zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(body.as_bytes()).unwrap();
    z.finish().unwrap().into_inner()
}

fn version(id: &str, deps: &[&str], bytes: &[u8]) -> ModVersion {
    ModVersion {
        kind: ContentKind::Mod,
        project_id: format!("modrinth:{id}"),
        id: format!("modrinth:{id}1"),
        name: id.into(),
        game_versions: vec!["1.20.1".into()],
        loaders: vec!["fabric".into()],
        version_type: "release".into(),
        published: None,
        required: deps
            .iter()
            .map(|p| Required::Modrinth {
                project: Some(p.to_string()),
                version: None,
            })
            .collect(),
        file: ModFile {
            filename: format!("{id}.jar"),
            url: "https://cdn.modrinth.com/test".parse().unwrap(),
            size: bytes.len() as u64,
            sha1: format!("{:x}", Sha1::digest(bytes)),
        },
    }
}

#[test]
fn quilt_can_use_a_fabric_dependency_but_not_the_reverse() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::create_dir(root.join("mods")).unwrap();
    let main = version("a", &["b"], b"a");
    for (loader, provided, ok) in [
        ("quilt", "fabric", true),
        ("fabric", "quilt", false),
        ("forge", "fabric", false),
        ("neoforge", "forge", false),
    ] {
        let mut lib = version("b", &[], b"b");
        lib.loaders = vec![provided.into()];
        let result = build(&root, &main, "1.20.1", loader, |_| Ok(vec![lib.clone()]));
        assert_eq!(result.is_ok(), ok);
    }
}

#[test]
fn late_pin_replaces_floating_version_and_discards_obsolete_children() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::create_dir(root.join("mods")).unwrap();
    for order in [["b", "c"], ["c", "b"]] {
        let main = version("a", &order, b"a");
        let plan = build(&root, &main, "1.20.1", "fabric", |dep| {
            let mut item = match dep.project().unwrap().as_str() {
                "modrinth:b" => version("b", &["d"], b"b"),
                "modrinth:c" => version("c", &["f"], b"c"),
                "modrinth:f" => version("f", &["e"], b"f"),
                "modrinth:e" => version("e", &["d"], b"e"),
                "modrinth:d" if dep.pin().is_some() => version("d", &["needed"], b"d"),
                "modrinth:d" => version("d", &["obsolete"], b"d2"),
                "modrinth:needed" => version("needed", &[], b"lib"),
                "modrinth:obsolete" => return Err(io::Error::other("obsolete 404")),
                _ => return Ok(vec![]),
            };
            if item.name == "e" {
                item.required = vec![Required::Modrinth {
                    project: Some("d".into()),
                    version: Some("d1".into()),
                }];
            } else if item.name == "d" && dep.pin().is_none() {
                item.id = "modrinth:d2".into()
            }
            Ok(vec![item])
        })
        .unwrap();
        let mut ids: Vec<_> = plan.missing.iter().map(|v| v.id.as_str()).collect();
        ids.sort();
        assert_eq!(
            ids,
            [
                "modrinth:b1",
                "modrinth:c1",
                "modrinth:d1",
                "modrinth:e1",
                "modrinth:f1",
                "modrinth:needed1"
            ]
        );
    }
}

#[test]
fn required_query_failure_keeps_its_cause_and_is_not_retried() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::create_dir(root.join("mods")).unwrap();
    let main = version("a", &["broken", "broken"], b"a");
    let mut calls = 0;
    let err = build(&root, &main, "1.20.1", "fabric", |_| {
        calls += 1;
        Err(io::Error::new(io::ErrorKind::TimedOut, "timeout"))
    })
    .err()
    .unwrap();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(err.to_string().contains("modrinth:broken"));
    assert_eq!(calls, 1);
}

#[test]
fn cancellation_is_immediate_even_when_pins_change() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::create_dir(root.join("mods")).unwrap();
    let mut main = version("a", &["cancel"], b"a");
    main.required.push(Required::Modrinth {
        project: Some("b".into()),
        version: Some("b1".into()),
    });
    let mut calls = 0;
    let result = build(&root, &main, "1.20.1", "fabric", |dep| {
        calls += 1;
        if dep.pin().is_some() {
            Ok(vec![version("b", &[], b"b")])
        } else {
            Err(io::Error::from(io::ErrorKind::Interrupted))
        }
    });
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::Interrupted);
    assert_eq!(calls, 2);
}

#[test]
fn incompatible_pins_are_not_silently_relaxed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::create_dir(root.join("mods")).unwrap();
    let mut main = version("a", &[], b"a");
    main.required = ["b1", "b2"]
        .map(|id| Required::Modrinth {
            project: Some("b".into()),
            version: Some(id.into()),
        })
        .into();
    let result = build(&root, &main, "1.20.1", "fabric", |_| {
        Ok(vec![version("b", &[], b"b")])
    });
    assert!(result.err().unwrap().to_string().contains("冲突"));
}

#[test]
fn graph_deduplicates_cycles_and_checks_renamed_installs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::create_dir(root.join("mods")).unwrap();
    fs::write(root.join("mods/renamed.jar"), b"b").unwrap();
    let mut main = version("a", &["b", "c"], b"a");
    let mut calls = 0;
    let plan = build(&root, &main, "1.20.1", "fabric", |dep| {
        calls += 1;
        Ok(vec![match dep.project().unwrap().as_str() {
            "modrinth:b" => version("b", &["c", "d"], b"b"),
            "modrinth:c" => version("c", &["a", "d"], b"c"),
            _ => version("d", &[], b"d"),
        }])
    })
    .unwrap();
    assert_eq!((calls, plan.present.len(), plan.missing.len()), (3, 1, 2));
    main.required = vec![Required::Modrinth {
        project: Some("a".into()),
        version: Some("other".into()),
    }];
    assert!(build(&root, &main, "1.20.1", "fabric", |_| unreachable!()).is_err());
    main.required = vec![Required::CurseForge(1)];
    assert!(
        build(&root, &main, "1.20.1", "forge", |_| Ok(vec![version(
            "b",
            &[],
            b"b"
        )]))
        .is_err()
    );
}

#[test]
fn checks_client_requirements_and_disabled_mods() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("mods");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("a.jar"),
        jar(
            "fabric.mod.json",
            r#"{"id":"a","depends":{"minecraft":"*","b":">=2"},"suggests":{"extra":"*"}}"#,
        ),
    )
    .unwrap();
    fs::write(
        dir.join("b.jar.disabled"),
        jar("fabric.mod.json", r#"{"id":"b","version":"1.0"}"#),
    )
    .unwrap();
    let scan = || {
        Inventory::scan(&root, "fabric")
            .unwrap()
            .problems()
            .collect::<Vec<_>>()
    };
    assert_eq!(scan(), ["a 需要已停用的 b"]);
    fs::rename(dir.join("b.jar.disabled"), dir.join("b.jar")).unwrap();
    assert_eq!(scan().len(), 1);
    assert!(scan()[0].contains("当前为 1.0"));
    fs::write(dir.join("q.jar"),jar("quilt.mod.json",r#"{"quilt_loader":{"id":"q","depends":["missing",{"id":"optional","optional":true}]}}"#)).unwrap();
    assert!(
        Inventory::scan(&root, "quilt")
            .unwrap()
            .problems()
            .any(|p| p == "q 缺少依赖 missing")
    );
    for (loader, name, required) in [
        ("forge", "mods.toml", "mandatory=true"),
        ("neoforge", "neoforge.mods.toml", "type='required'"),
    ] {
        let body = format!(
            "[[mods]]\nmodId='m'\n[[dependencies.m]]\nmodId='lib'\n{required}\n[[dependencies.m]]\nmodId='server'\n{required}\nside='SERVER'"
        );
        fs::write(dir.join("m.jar"), jar(&format!("META-INF/{name}"), &body)).unwrap();
        assert_eq!(
            Inventory::scan(&root, loader)
                .unwrap()
                .problems()
                .collect::<Vec<_>>(),
            ["m 缺少依赖 lib"]
        );
    }
}

#[test]
fn bundled_alias_satisfies_requirement_and_missing_dependency_blocks_publish() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("mods");
    fs::create_dir(&dir).unwrap();
    let child = jar(
        "fabric.mod.json",
        r#"{"id":"lib","version":"2.1","provides":["api"]}"#,
    );
    let mut bundle = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    bundle
        .start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    bundle
        .write_all(
            br#"{"id":"bundle","jars":[{"file":"lib.jar"}],"depends":{"api":[">=2","0.1"]}}"#,
        )
        .unwrap();
    bundle
        .start_file("lib.jar", zip::write::SimpleFileOptions::default())
        .unwrap();
    bundle.write_all(&child).unwrap();
    let original = bundle.finish().unwrap().into_inner();
    fs::write(dir.join("bundle.jar"), &original).unwrap();
    let local = Inventory::scan(&root, "fabric").unwrap();
    assert!(local.problems().next().is_none());
    for requirement in ["missing", "api"] {
        let bytes = jar(
            "fabric.mod.json",
            &format!(r#"{{"id":"addon","depends":{{"{requirement}":">=3"}}}}"#),
        );
        let mut plan = Plan::default();
        plan.missing.push(version("addon", &[], &bytes));
        let mut file = NamedTempFile::new_in(&dir).unwrap();
        file.write_all(&bytes).unwrap();
        let err = commit(&root, "test", &root, "fabric", &plan, vec![file]).unwrap_err();
        assert!(err.to_string().contains(requirement));
        assert!(!dir.join("addon.jar").exists());
        assert_eq!(fs::read(dir.join("bundle.jar")).unwrap(), original);
    }
}

#[test]
fn duplicate_id_warns_but_keeps_both_jars() {
    check_duplicate_install(jar("fabric.mod.json", r#"{"id":"sample","version":"1"}"#));
}

#[test]
#[ignore = "MCUGL_TEST_MOD 指向无额外依赖的 Fabric 模组 JAR"]
fn live_duplicate_mod_install() {
    check_duplicate_install(fs::read(std::env::var_os("MCUGL_TEST_MOD").unwrap()).unwrap());
}

fn check_duplicate_install(bytes: Vec<u8>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("mods");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("old.jar"), &bytes).unwrap();
    let main = version("new", &[], &bytes);
    let mut plan = resolve(&root, &main, "1.20.1", "fabric").unwrap();
    plan.missing.push(main);
    let mut file = NamedTempFile::new_in(&dir).unwrap();
    file.write_all(&bytes).unwrap();
    let warnings = commit(&root, "test", &root, "fabric", &plan, vec![file]).unwrap();
    assert_eq!(warnings.len(), 1);
    let report = Inventory::scan(&root, "fabric")
        .unwrap()
        .report("test".into());
    let issue = report
        .issues
        .iter()
        .find(|i| i.kind == "duplicate")
        .unwrap();
    assert_eq!(issue.severity, "warning");
    assert_eq!(issue.files, ["new.jar", "old.jar"]);
    assert!(warnings[0].contains(&issue.mod_id));
    assert_eq!(records::list(&root, "test").unwrap().len(), 1);
    eprintln!("{}", warnings[0]);
    for name in ["old.jar", "new.jar"] {
        assert!(warnings[0].contains(name));
        assert_eq!(fs::read(dir.join(name)).unwrap(), bytes);
    }
}

#[test]
fn reject_duplicate_destinations_before_publishing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("mods");
    fs::create_dir(&dir).unwrap();
    let bytes = jar("fabric.mod.json", "{}");
    let mut plan = Plan::default();
    let mut files = vec![];
    for _ in 0..2 {
        plan.missing.push(version("same", &[], &bytes));
        let mut f = NamedTempFile::new_in(&dir).unwrap();
        f.write_all(&bytes).unwrap();
        files.push(f);
    }
    assert!(commit(&root, "test", &root, "fabric", &plan, files).is_err());
    assert!(!dir.join("same.jar").exists());
    assert!(records::list(&root, "test").unwrap().is_empty());
}

#[test]
fn failed_second_jar_restores_first_receipt_and_removes_new_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("mods");
    fs::create_dir(&dir).unwrap();
    let bytes = jar("fabric.mod.json", "{}");
    let old = version("first", &[], b"removed");
    records::save(&root, "test", &dir.join("first.jar"), &old).unwrap();
    let mut plan = Plan::default();
    let mut files = Vec::new();
    for name in ["first", "second"] {
        let mut file = NamedTempFile::new_in(&dir).unwrap();
        file.write_all(&bytes).unwrap();
        plan.missing.push(version(name, &[], &bytes));
        files.push(file);
    }
    // 模拟暂存完成后第二个文件被改动，提交时的哈希复查必须触发整批回滚。
    files[1].write_all(b"changed").unwrap();
    assert!(commit(&root, "test", &root, "fabric", &plan, files).is_err());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    let restored = records::list(&root, "test").unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].sha1, old.file.sha1);
    assert!(
        !fs::read_dir(&root)
            .unwrap()
            .flatten()
            .any(|f| f.path().extension().is_some_and(|ext| ext == "json"))
    );
}

#[test]
#[ignore = "需要访问 Modrinth API 和 CDN"]
fn live_mod_dependencies() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::create_dir(root.join("mods")).unwrap();
    let client = super::super::client().unwrap();
    let game = "1.20.1";
    let main = task::block_on(modrinth::versions(
        &client,
        "reeses-sodium-options",
        game,
        "fabric",
        ContentKind::Mod,
    ))
    .unwrap()
    .remove(0);
    let mut plan = resolve(&root, &main, game, "fabric").unwrap();
    assert!(
        plan.missing
            .iter()
            .any(|v| v.project_id == "modrinth:AANobbMI")
    );
    plan.missing.push(main.clone());
    for v in &plan.missing {
        println!("{}", v.file.filename)
    }
    let files = updates::stage_versions(
        &download_client().unwrap(),
        &root,
        &plan.missing.iter().collect::<Vec<_>>(),
        |_| Ok(()),
    )
    .unwrap();
    commit(&root, "demo", &root, "fabric", &plan, files).unwrap();
    assert_eq!(
        records::list(&root, "demo").unwrap().len(),
        plan.missing.len()
    );
    assert!(
        resolve(&root, &main, game, "fabric")
            .unwrap()
            .missing
            .is_empty()
    );
}

#[test]
fn quilt_unless_checks_the_complete_enabled_inventory() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("mods");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("a.jar"),
        jar(
            "quilt.mod.json",
            r#"{"quilt_loader":{"id":"a","depends":[
        {"id":"b","versions":">=2","unless":"c"},
        {"id":"d","unless":["other",{"id":"example:c","versions":">=2"}]},
        {"id":"e","optional":true,"unless":"missing"}
    ]}}"#,
        ),
    )
    .unwrap();
    let scan = || {
        Inventory::scan(&root, "quilt")
            .unwrap()
            .problems()
            .collect::<Vec<_>>()
    };
    assert_eq!(scan(), ["a 缺少依赖 b", "a 缺少依赖 d"]);
    fs::write(
        dir.join("b.jar"),
        jar("fabric.mod.json", r#"{"id":"b","version":"1"}"#),
    )
    .unwrap();
    fs::write(
        dir.join("c.jar.disabled"),
        jar("fabric.mod.json", r#"{"id":"c","version":"1"}"#),
    )
    .unwrap();
    assert_eq!(scan(), ["a 需要 b >=2，当前为 1", "a 缺少依赖 d"]);
    fs::rename(dir.join("c.jar.disabled"), dir.join("c.jar")).unwrap();
    assert_eq!(scan(), ["a 缺少依赖 d"]);
    fs::write(
        dir.join("c.jar"),
        jar("fabric.mod.json", r#"{"id":"c","version":"2"}"#),
    )
    .unwrap();
    assert!(scan().is_empty());
}

#[test]
fn older_duplicate_preserves_satisfied_dependencies() {
    check_older_duplicate(">=2", 0);
    check_older_duplicate(">=3", 1);
}

fn check_older_duplicate(range: &str, existing_errors: usize) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("mods");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("lib2.jar"),
        jar("fabric.mod.json", r#"{"id":"samplelib","version":"2.0.0"}"#),
    )
    .unwrap();
    fs::write(
        dir.join("addon.jar"),
        jar(
            "fabric.mod.json",
            &serde_json::json!({"id":"addon","version":"1.0.0","depends":{"samplelib":range}})
                .to_string(),
        ),
    )
    .unwrap();
    let bytes = jar("fabric.mod.json", r#"{"id":"samplelib","version":"1.0.0"}"#);
    let mut plan = Plan::default();
    plan.missing.push(version("lib1", &[], &bytes));
    let mut file = NamedTempFile::new_in(&dir).unwrap();
    file.write_all(&bytes).unwrap();
    let result = commit(&root, "test", &root, "fabric", &plan, vec![file]);
    let warnings = result.unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("samplelib"));
    assert!(dir.join("lib1.jar").exists());
    let scan = Inventory::scan(&root, "fabric").unwrap();
    assert_eq!(scan.problems().count(), existing_errors);
    fs::remove_file(dir.join("lib2.jar")).unwrap();
    assert_eq!(
        Inventory::scan(&root, "fabric").unwrap().problems().count(),
        1
    );
}
