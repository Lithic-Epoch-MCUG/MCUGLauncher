use super::*;
use crate::{
    commands::download_recovery::Ticket,
    core::{
        file_download::{FileIntegrity, stage_file},
        mod_sources::{ContentKind, ModFile, ModVersion, modrinth},
    },
    runtime::StateResource,
};
use sha1::{Digest, Sha1};
use std::{fs, io::Write};
use tempfile::NamedTempFile;

struct Fixture {
    _dir: tempfile::TempDir,
    backend: Backend,
    target: Target,
}

impl Fixture {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("game");
        let version = root.join("versions/demo");
        fs::create_dir_all(version.join("mods")).unwrap();
        fs::write(version.join("demo.json"), r#"{"id":"demo","inheritsFrom":"1.20.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.16"}]}"#).unwrap();
        let backend = Backend::open(dir.path().join("config"), || Ok(root)).unwrap();
        let id = backend.data.lock().unwrap().state.instances[0].id.clone();
        let target = Target::capture(&backend, &id).unwrap();
        Self {
            _dir: dir,
            backend,
            target,
        }
    }

    fn install(&self, version: &ModVersion, bytes: &[u8]) {
        let folder = self.target.root.join(version.kind.folder().unwrap());
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(&version.file.filename);
        fs::write(&path, bytes).unwrap();
        records::save(self.backend.config_dir(), &self.target.id, &path, version).unwrap();
    }

    fn batch(&self) -> Batch {
        for name in ["a", "b"] {
            self.install(&sample(name, "old"), b"old");
        }
        let (_, probes) = scan(&self.backend, &self.target.id).unwrap();
        let changes = probes
            .into_iter()
            .map(|probe| {
                assert!(probe.problem.is_none());
                let name = probe.old.project_id.strip_prefix("modrinth:").unwrap();
                let mut new = sample(name, "new");
                if name == "a" {
                    new.file.filename = probe.old.filename.clone();
                }
                Change {
                    old: probe.old,
                    new,
                }
            })
            .collect();
        let batch = Batch::new(self.target.clone(), changes);
        self.backend
            .mod_downloads
            .lock()
            .unwrap()
            .updates
            .checks
            .insert("check".into(), batch.clone());
        batch
    }
}

fn sample(project: &str, version: &str) -> ModVersion {
    ModVersion {
        kind: ContentKind::Mod,
        project_id: format!("modrinth:{project}"),
        id: format!("modrinth:{project}{version}"),
        name: version.into(),
        version_type: "release".into(),
        required: vec![],
        published: None,
        game_versions: vec!["1.20.1".into()],
        loaders: vec!["fabric".into()],
        file: ModFile {
            filename: format!("{project}-{version}.jar"),
            url: "https://cdn.modrinth.com/test.jar".parse().unwrap(),
            size: version.len() as u64,
            sha1: format!("{:x}", Sha1::digest(version.as_bytes())),
        },
    }
}

fn queued(backend: &Backend, plan: &str) -> (Batch, Ticket) {
    let mut job = None;
    let saved = worker::submit(backend, plan, |batch, ticket| {
        job = Some((batch, ticket));
        Ok(())
    })
    .unwrap();
    let repeated = worker::submit(backend, plan, |_, _| panic!("duplicate job")).unwrap();
    assert_eq!(saved.entity_ids, repeated.entity_ids);
    job.unwrap()
}

#[test]
fn selected_projects_expiry_and_instance_revision() {
    let fixture = Fixture::open();
    fixture.batch();
    let backend = &fixture.backend;
    let one = preview(backend, "check", Some(vec!["modrinth:b".into()])).unwrap();
    assert_eq!(one.changes.len(), 1);
    assert_eq!(one.changes[0].project, "modrinth:b");
    assert_eq!(one.bytes, 3);
    assert_eq!(preview(backend, "check", None).unwrap().changes.len(), 2);
    for projects in [vec![], vec!["modrinth:a".into(), "unknown".into()]] {
        assert!(preview(backend, "check", Some(projects)).is_err());
    }
    backend
        .mod_downloads
        .lock()
        .unwrap()
        .updates
        .plans
        .get_mut(&one.plan_id)
        .unwrap()
        .expires = OffsetDateTime::UNIX_EPOCH;
    assert_eq!(
        worker::submit(backend, &one.plan_id, |_, _| unreachable!())
            .unwrap_err()
            .code,
        "PLAN_EXPIRED"
    );
    backend.data.lock().unwrap().touch(StateResource::Instances);
    assert_eq!(
        preview(backend, "check", None).unwrap_err().code,
        "CONFLICT"
    );
}

#[test]
fn rejects_overwrite_modified_and_disabled_files() {
    let fixture = Fixture::open();
    let batch = fixture.batch();
    let backend = &fixture.backend;
    let plan = preview(backend, "check", None).unwrap();
    let b = &batch.changes[1];
    fs::write(b.destination(), b"user").unwrap();
    assert_eq!(
        worker::submit(backend, &plan.plan_id, |_, _| unreachable!())
            .unwrap_err()
            .code,
        "CONFLICT"
    );
    assert_eq!(fs::read(b.destination()).unwrap(), b"user");
    fs::remove_file(b.destination()).unwrap();
    fs::write(&b.old.path, b"xyz").unwrap();
    assert!(preview(backend, "check", None).is_err());
    fs::rename(&b.old.path, b.old.path.with_extension("jar.disabled")).unwrap();
    assert_eq!(scan(backend, &fixture.target.id).unwrap().1.len(), 1);
}

#[test]
fn commit_rolls_back_files_and_records_then_can_replace_both_names() {
    let fixture = Fixture::open();
    let batch = fixture.batch();
    let config = fixture.backend.config_dir();
    let root = &batch.target.root;
    let stage = |bytes: &[u8]| {
        let mut tmp = NamedTempFile::new_in(root.join("mods")).unwrap();
        tmp.write_all(bytes).unwrap();
        tmp
    };
    // 第二个暂存文件在提交前损坏。第一个同名更新和安装记录均须回退。
    assert!(
        updates::commit(
            config,
            root,
            &batch.changes,
            vec![stage(b"new"), stage(b"bad")],
            "test",
            || Ok(())
        )
        .is_err()
    );
    batch.validate(&fixture.backend).unwrap();
    for change in &batch.changes {
        assert_eq!(fs::read(&change.old.path).unwrap(), b"old");
    }
    updates::commit(
        config,
        root,
        &batch.changes,
        vec![stage(b"new"), stage(b"new")],
        "test",
        || Ok(()),
    )
    .unwrap();
    assert!(!batch.changes[1].old.path.exists());
    let (_, probes) = scan(&fixture.backend, &batch.target.id).unwrap();
    assert_eq!(probes.len(), 2);
    assert!(
        probes
            .iter()
            .all(|p| p.old.name == "new" && p.problem.is_none())
    );
    assert_eq!(
        fs::read_dir(config.join("content-installs"))
            .unwrap()
            .count(),
        2
    );
    assert_eq!(fs::read_dir(root.join("mods")).unwrap().count(), 2);
}

#[test]
fn disk_metadata_and_receipt_changes_invalidate_preview() {
    let fixture = Fixture::open();
    let batch = fixture.batch();
    let backend = &fixture.backend;
    let plan = preview(backend, "check", None).unwrap();
    let manifest = fixture.target.root.join("demo.json");
    let contents = fs::read(&manifest).unwrap();
    fs::write(&manifest, b"{}").unwrap();
    assert_eq!(
        worker::submit(backend, &plan.plan_id, |_, _| unreachable!())
            .unwrap_err()
            .code,
        "CONFLICT"
    );
    fs::write(&manifest, contents).unwrap();
    let old = &batch.changes[0].old;
    records::save(
        backend.config_dir(),
        "other-instance",
        &old.path,
        &sample("a", "old"),
    )
    .unwrap();
    assert_eq!(
        worker::submit(backend, &plan.plan_id, |_, _| unreachable!())
            .unwrap_err()
            .code,
        "CONFLICT"
    );
    assert_eq!(fs::read(&old.path).unwrap(), b"old");
}

#[test]
fn wrong_archive_fails_without_replacing_the_installed_file() {
    use std::{io::Read, net::TcpListener, thread};
    let fixture = Fixture::open();
    let backend = &fixture.backend;
    let batch = fixture.batch();
    let plan = preview(backend, "check", Some(vec!["modrinth:a".into()])).unwrap();
    let (mut job, ticket) = queued(backend, &plan.plan_id);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    job.changes[0].new.file.url = format!("http://{}/demo.jar", listener.local_addr().unwrap())
        .parse()
        .unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 2048];
        assert!(stream.read(&mut request).unwrap() > 0);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nnew")
            .unwrap();
    });
    let tasks = worker::run(backend, job, ticket);
    assert_eq!(tasks[0].status, "failed");
    assert_eq!(tasks[0].error.as_ref().unwrap().code, "INTEGRITY_ERROR");
    server.join().unwrap();
    batch.validate(backend).unwrap();
}

#[test]
fn competing_plans_and_cancellation_leave_files_untouched() {
    let fixture = Fixture::open();
    let batch = fixture.batch();
    let backend = &fixture.backend;
    let one = preview(backend, "check", None).unwrap();
    let other = preview(backend, "check", None).unwrap();
    let (job, ticket) = queued(backend, &one.plan_id);
    assert_eq!(
        worker::submit(backend, &other.plan_id, |_, _| unreachable!())
            .unwrap_err()
            .code,
        "BUSY"
    );
    backend.data.lock().unwrap().tasks[0]
        .apply_action("cancel")
        .unwrap();
    assert_eq!(worker::run(backend, job, ticket)[0].status, "cancelled");
    assert!(backend.mod_downloads.lock().unwrap().active.is_empty());
    batch.validate(backend).unwrap();
}

#[test]
#[ignore = "需要访问 Modrinth API 和 CDN，下载三个项目的新旧版本"]
fn live_managed_updates() {
    live_updates(false);
}

#[test]
#[ignore = "通过 Modrinth API 和 CDN 验证手动改名模组的识别、更新和接管"]
fn live_manual_mod_update() {
    live_updates(true);
}

fn live_updates(manual: bool) {
    let fixture = Fixture::open();
    let backend = &fixture.backend;
    let target = &fixture.target;
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let client = mod_sources::client().unwrap();
    let download = mod_sources::download_client().unwrap();
    for (kind, id, version_id) in [
        (ContentKind::Mod, "mOgUt4GM", "eTCL1uh8"),
        (ContentKind::Resourcepack, "50dA9Sha", "aQjwvDfY"),
        (ContentKind::Shader, "HVnmMxH1", "RKfUB9VC"),
    ] {
        if manual && kind != ContentKind::Mod {
            continue;
        }
        let versions = runtime
            .block_on(modrinth::versions(&client, id, &target.game, "", kind))
            .unwrap();
        let old = versions
            .iter()
            .find(|v| v.id == format!("modrinth:{version_id}"))
            .unwrap();
        let file = &old.file;
        let staged = stage_file(
            &download,
            file.url.as_str(),
            &target.root,
            &FileIntegrity {
                size: Some(file.size),
                sha1: &file.sha1,
            },
        )
        .unwrap();
        if manual {
            fs::create_dir_all(target.root.join("mods")).unwrap();
            fs::copy(staged.path(), target.root.join("mods/custom.jar")).unwrap();
        } else {
            fixture.install(old, &fs::read(staged.path()).unwrap());
        }
    }
    let check = || {
        let (target, probes) = scan(backend, &target.id).unwrap();
        runtime.block_on(query(backend, target, probes)).unwrap()
    };
    let info = check();
    let count = if manual { 1 } else { 3 };
    assert_eq!(info.items.len(), count);
    if manual {
        assert_eq!(
            info.items[0].origin.as_deref(),
            Some("manual"),
            "{}",
            info.items[0].error
        );
        assert!(
            records::list(backend.config_dir(), &target.id)
                .unwrap()
                .is_empty()
        );
    }
    for item in &info.items {
        assert!(item.available, "{} {}", item.name, item.error);
        println!("{} -> {}", item.name, item.after);
    }
    let preview = preview(backend, &info.check_id, None).unwrap();
    assert_eq!(preview.changes.len(), count);
    let (job, ticket) = queued(backend, &preview.plan_id);
    let tasks = worker::run(backend, job, ticket);
    assert_eq!(tasks[0].status, "succeeded", "{:?}", tasks[0].error);
    let latest = check();
    assert_eq!(latest.items.len(), count);
    assert!(
        latest
            .items
            .iter()
            .all(|item| item.origin.as_deref() == Some("managed"))
    );
    assert!(
        latest
            .items
            .iter()
            .all(|i| !i.available && i.error.is_empty())
    );
}

#[test]
fn manual_update_rolls_back_without_receipts_then_adopts_only_on_success() {
    let fixture = Fixture::open();
    let config = fixture.backend.config_dir();
    let root = &fixture.target.root;
    let mut batch = fixture.batch();
    // 第一个手动文件改名，第二个受管文件故意暂存损坏，触发整批回滚。
    batch.changes.swap(0, 1);
    let old = &mut batch.changes[0].old;
    let receipt = fs::read_dir(config.join("content-installs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            let value: serde_json::Value = serde_json::from_slice(&fs::read(p).unwrap()).unwrap();
            value["filename"] == old.filename
        })
        .unwrap();
    fs::remove_file(receipt).unwrap();
    old.discovered = true;
    let renamed = old.path.with_file_name("custom.jar");
    fs::rename(&old.path, &renamed).unwrap();
    old.path = renamed.clone();
    old.filename = "custom.jar".into();
    let stage = |bytes: &[u8]| {
        let mut tmp = NamedTempFile::new_in(root.join("mods")).unwrap();
        tmp.write_all(bytes).unwrap();
        tmp
    };
    let destination = batch.changes[0].destination();
    batch.validate(&fixture.backend).unwrap();
    assert!(
        updates::commit(
            config,
            root,
            &batch.changes,
            vec![stage(b"new"), stage(b"bad")],
            "fail",
            || Ok(())
        )
        .is_err()
    );
    assert_eq!(fs::read(&renamed).unwrap(), b"old");
    assert!(!destination.exists());
    assert_eq!(records::list(config, &batch.target.id).unwrap().len(), 1);
    fs::write(&renamed, b"mod").unwrap();
    assert!(batch.validate(&fixture.backend).is_err());
    fs::write(&renamed, b"old").unwrap();
    updates::commit(
        config,
        root,
        &batch.changes,
        vec![stage(b"new"), stage(b"new")],
        "ok",
        || Ok(()),
    )
    .unwrap();
    assert!(!renamed.exists());
    assert_eq!(fs::read(&destination).unwrap(), b"new");
    let managed = records::list(config, &batch.target.id).unwrap();
    assert_eq!(managed.len(), 2);
    assert!(
        managed
            .iter()
            .all(|r| !r.discovered && r.verify(root).is_ok())
    );
}

#[test]
fn shared_install_records_and_duplicate_projects_are_not_adopted() {
    let fixture = Fixture::open();
    fixture.install(&sample("demo", "old"), b"old");
    let target = &fixture.target;
    let scan_other = identify::Scan::read(
        fixture.backend.config_dir(),
        &target.root,
        "other",
        &HashSet::new(),
    )
    .unwrap();
    assert_eq!(scan_other.issues.len(), 1);
    assert_eq!(scan_other.issues[0].0, "demo-old.jar");
    assert!(scan_other.issues[0].1.is_some());

    let (_, mut probes) = scan(&fixture.backend, &target.id).unwrap();
    let mut copy = probes[0].old.clone();
    copy.discovered = true;
    copy.filename = "copy.jar".into();
    probes.push(Probe {
        old: copy,
        problem: None,
    });
    let merged = unique_projects(probes);
    assert_eq!(merged.len(), 1);
    assert!(merged[0].problem.as_ref().unwrap().contains("copy.jar"));
}
