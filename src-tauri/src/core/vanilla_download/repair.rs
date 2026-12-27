//! 启动前按本地版本清单校验游戏文件。完整时不需要访问网络。
mod cache;
#[cfg(test)]
use super::read_json;
use super::{Artifact, Assets, add_assets, invalid, safe_component, transfer_files};
use crate::core::paths::file_identity;
use crate::core::{
    file_download::{DownloadClient, FileIntegrity, stage_file, task},
    game_launch::visit_libraries,
    java_runtime::JavaRuntime,
    launch_profile::VersionProfile,
    paths::{is_link, validate_filename},
};
use cache::VerifiedFiles;

/// 仅在当前启动中复用，索引被替换或平台不支持稳定文件身份时回退到完整读取。
#[derive(Debug)]
pub(crate) struct VerifiedAssets {
    index: std::path::PathBuf,
    identity: [u64; 5],
    size: u64,
}

impl VerifiedAssets {
    pub(crate) fn matches(&self, index: &Path) -> bool {
        self.index == index
            && fs::File::open(index)
                .ok()
                .and_then(|f| file_identity(&f, self.size))
                == Some(self.identity)
    }
}
use std::{collections::BTreeMap, fs, io, path::Path};

pub(crate) fn prepare(
    root: &Path,
    version: &VersionProfile,
    java: &JavaRuntime,
    config: &Path,
) -> io::Result<Option<VerifiedAssets>> {
    let client = std::sync::OnceLock::new();
    repair(root, version, java, config, &|url, dir, integrity| {
        let client = client
            .get_or_init(DownloadClient::minecraft)
            .as_ref()
            .map_err(|e| io::Error::other(e.to_string()))?;
        stage_file(client, url, dir, integrity)
    })
}

type Stage<'a> =
    dyn Fn(&str, &Path, &FileIntegrity<'_>) -> io::Result<tempfile::NamedTempFile> + Sync + 'a;

fn repair(
    root: &Path,
    version: &VersionProfile,
    java: &JavaRuntime,
    config: &Path,
    stage: &Stage<'_>,
) -> io::Result<Option<VerifiedAssets>> {
    let verified = VerifiedFiles::load(config);
    let mut files = BTreeMap::new();
    let checked = {
        let id = version.asset_id();
        if !safe_component(id) {
            return Err(invalid("无效的资源索引 ID。"));
        }
        let path = root.join("assets/indexes").join(format!("{id}.json"));
        if let Some(index) = &version.asset_index {
            ensure(root, &path, &index.artifact, &verified, stage)?;
        }
        let file = fs::File::open(&path)?;
        let size = file.metadata()?.len();
        let identity = file_identity(&file, size);
        let assets: Assets = serde_json::from_reader(io::BufReader::new(&file)).map_err(|e| {
            let e = io::Error::from(e);
            io::Error::new(
                e.kind(),
                format!("无法读取资源索引 {}：{e}", path.display()),
            )
        })?;
        let direct = !assets.virtual_assets && !assets.map_to_resources;
        if direct
            && assets
                .objects
                .keys()
                .any(|name| !name.split('/').all(safe_component))
        {
            return Err(invalid("资源索引包含无效的路径。"));
        }
        add_assets(root, assets, &mut files)?;
        identity
            .filter(|before| direct && file_identity(&file, size) == Some(*before))
            .map(|identity| VerifiedAssets {
                index: crate::core::java_runtime::strip_verbatim_prefix(&path),
                identity,
                size,
            })
    };
    if let Some(client_jar) = &version.client {
        let jar = &version.jar;
        files.insert(
            root.join("versions").join(jar).join(format!("{jar}.jar")),
            client_jar.clone(),
        );
    }
    visit_libraries(version, root, java, |path, artifact, _| {
        if let Some(artifact) = artifact {
            files.entry(path).or_insert_with(|| artifact.clone());
        }
        Ok(())
    })?;
    let mut files: Vec<_> = files.into_iter().collect();
    // 先处理大文件，减少末尾只剩单个大文件的等待。
    files.sort_unstable_by_key(|(_, item)| std::cmp::Reverse(item.size));
    transfer_files(
        files.len(),
        |i| {
            let (path, artifact) = &files[i];
            ensure(root, path, artifact, &verified, stage)
        },
        |_| task::check(),
    )?;
    verified.save(config);
    Ok(checked)
}

fn ensure(
    root: &Path,
    path: &Path,
    artifact: &Artifact,
    verified: &VerifiedFiles,
    stage: &Stage<'_>,
) -> io::Result<()> {
    task::check()?;
    // 旧版和第三方加载器可能没有摘要，保留启动流程原有的存在性检查。
    if artifact.sha1.is_empty() {
        return Ok(());
    }
    let integrity = FileIntegrity {
        sha1: &artifact.sha1,
        size: artifact.size,
    };
    match verified.verify(path, &integrity) {
        Ok(()) => return Ok(()),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ) => {}
        Err(e) => return Err(e),
    }
    let result = (|| {
        if !trusted_source(&artifact.url) {
            return Err(invalid("文件缺失或损坏，清单未提供受支持的下载地址。"));
        }
        check_destination(root, path)?;
        let directory = path.parent().ok_or_else(|| invalid("下载目标无效。"))?;
        let file = stage(&artifact.url, directory, &integrity)?;
        task::check()?;
        check_destination(root, path)?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    })();
    result.map_err(|error: io::Error| {
        io::Error::new(
            error.kind(),
            format!("无法修复 {}：{error}", path.display()),
        )
    })
}

/// 离线导入时仅判断清单是否支持启动前补全，不发起网络请求。
pub(in crate::core) fn can_restore(artifact: &Artifact) -> bool {
    artifact.sha1.len() == 40
        && artifact.sha1.bytes().all(|b| b.is_ascii_hexdigit())
        && trusted_source(&artifact.url)
}

fn trusted_source(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port().is_none()
            && matches!(
                url.host_str(),
                Some(
                    "piston-data.mojang.com"
                        | "piston-meta.mojang.com"
                        | "launcher.mojang.com"
                        | "launchermeta.mojang.com"
                        | "libraries.minecraft.net"
                        | "resources.download.minecraft.net"
                        | "maven.fabricmc.net"
                        | "maven.quiltmc.org"
                        | "maven.minecraftforge.net"
                        | "maven.neoforged.net"
                        | "bmclapi2.bangbang93.com"
                )
            )
    })
}

/// 仅在需要写入时检查各级路径，避免通过链接替换游戏目录外的文件。
fn check_destination(root: &Path, path: &Path) -> io::Result<()> {
    let mut current = root.to_owned();
    for part in path
        .strip_prefix(root)
        .map_err(|_| invalid("修复路径越界。"))?
        .iter()
    {
        validate_filename(part)?;
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(info) if is_link(&info) => return Err(invalid("不能通过链接修复游戏文件。")),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::file_download::verify_file;
    use serde_json::json;
    use sha1::{Digest, Sha1};
    use std::{
        io::Write,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
    fn java() -> JavaRuntime {
        JavaRuntime {
            executable: "java".into(),
            major: 21,
            arch: "x86_64".into(),
            vendor: String::new(),
            os_version: String::new(),
        }
    }

    fn profile(root: &Path) -> (VersionProfile, String) {
        let index =
            json!({"objects":{"sound":{"hash":HASH,"size":3},"alias":{"hash":HASH,"size":3}}})
                .to_string();
        let artifact = json!({"url":"https://libraries.minecraft.net/test.jar","sha1":HASH,"size":3,"path":"demo/test.jar"});
        let base = json!({"id":"base","mainClass":"Main","downloads":{"client":artifact},
        "assetIndex":{"id":"test","url":"https://piston-meta.mojang.com/test.json","size":index.len(),"sha1":format!("{:x}",Sha1::digest(index.as_bytes()))},
        "libraries":[{"name":"demo:lib:1","downloads":{"artifact":artifact}},
        {"name":"demo:ignored:1","rules":[{"action":"disallow"}],"downloads":{"artifact":{"path":"ignored.jar","sha1":HASH,"url":"https://invalid.invalid"}}}]});
        let versions = root.join("versions");
        for (name, data) in [
            ("base", base),
            ("child", json!({"id":"child","inheritsFrom":"base"})),
        ] {
            let dir = versions.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("{name}.json")), data.to_string()).unwrap();
        }
        (VersionProfile::resolve(&versions, "child").unwrap(), index)
    }

    #[test]
    fn repairs_index_client_library_and_unique_objects_then_works_offline() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (version, index) = profile(root);
        let jar = root.join("versions/base/base.jar");
        fs::write(&jar, b"bad").unwrap();
        let calls = AtomicUsize::new(0);
        repair(root, &version, &java(), root, &|url, dir, integrity| {
            calls.fetch_add(1, Ordering::Relaxed);
            fs::create_dir_all(dir)?;
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            file.write_all(if url.ends_with(".json") {
                index.as_bytes()
            } else {
                b"abc"
            })?;
            verify_file(file.path(), integrity)?;
            Ok(file)
        })
        .unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 4);
        assert_eq!(fs::read(jar).unwrap(), b"abc");
        assert_eq!(
            fs::read(root.join("libraries/demo/test.jar")).unwrap(),
            b"abc"
        );
        assert_eq!(
            fs::read(root.join(format!("assets/objects/a9/{HASH}"))).unwrap(),
            b"abc"
        );
        repair(root, &version, &java(), root, &|_, _, _| {
            panic!("完整实例不应联网")
        })
        .unwrap();
    }

    #[test]
    fn failed_repair_keeps_original_and_rejects_unknown_sources() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (version, _) = profile(root);
        let jar = root.join("versions/base/base.jar");
        fs::write(&jar, b"bad").unwrap();
        let mut artifact = version.client.unwrap();
        let error = ensure(
            root,
            &jar,
            &artifact,
            &VerifiedFiles::default(),
            &|_, _, _| Err(io::ErrorKind::TimedOut.into()),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        artifact.url = "https://libraries.minecraft.net.example.org/test.jar".into();
        assert!(
            ensure(
                root,
                &jar,
                &artifact,
                &VerifiedFiles::default(),
                &|_, _, _| panic!()
            )
            .is_err()
        );
        assert_eq!(fs::read(jar).unwrap(), b"bad");
    }

    #[test]
    fn custom_child_jar_does_not_inherit_parent_checksum() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        profile(root);
        let versions = root.join("versions");
        fs::write(
            versions.join("child/child.json"),
            json!({"id":"child","inheritsFrom":"base","jar":"child"}).to_string(),
        )
        .unwrap();
        let version = VersionProfile::resolve(&versions, "child").unwrap();
        assert!(version.client.is_none());
    }

    #[test]
    fn cancellation_stops_before_download() {
        std::thread::spawn(|| {
            let dir = tempfile::tempdir().unwrap();
            let (version, _) = profile(dir.path());
            task::bind(|| task::State::Cancelled);
            let error = prepare(dir.path(), &version, &java(), dir.path()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        })
        .join()
        .unwrap();
    }

    #[test]
    #[ignore = "下载真实 Minecraft 客户端，需联网"]
    fn live_client_repair() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let versions = root.join("versions");
        let instance = versions.join("test");
        fs::create_dir_all(&instance).unwrap();
        fs::create_dir_all(root.join("assets/indexes")).unwrap();
        fs::write(root.join("assets/indexes/test.json"), r#"{"objects":{}}"#).unwrap();
        let hash = "a7e5a6024bfd3cd614625aa05629adf760020304";
        let size = 28335587;
        let data = json!({"id":"test","mainClass":"Main","assets":"test","downloads":{"client":{
            "url":format!("https://piston-data.mojang.com/v1/objects/{hash}/client.jar"),
            "sha1":hash,"size":size
        }}});
        fs::write(instance.join("test.json"), data.to_string()).unwrap();
        let version = VersionProfile::resolve(&versions, "test").unwrap();
        let jar = instance.join("test.jar");
        let integrity = FileIntegrity {
            sha1: hash,
            size: Some(size),
        };
        prepare(root, &version, &java(), root).unwrap();
        verify_file(&jar, &integrity).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&jar)
            .unwrap()
            .write_all(b"bad")
            .unwrap();
        assert!(verify_file(&jar, &integrity).is_err());
        prepare(root, &version, &java(), root).unwrap();
        verify_file(&jar, &integrity).unwrap();
        repair(root, &version, &java(), root, &|_, _, _| panic!("重复下载")).unwrap();
    }
}

#[cfg(test)]
mod live_launch;

#[test]
fn modern_index_receipt_expires_on_change_and_excludes_legacy() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let dir = root.join("versions/demo");
    fs::create_dir_all(&dir)?;
    fs::create_dir_all(root.join("assets/indexes"))?;
    let path = root.join("assets/indexes/demo.json");
    fs::write(&path, r#"{"objects":{}}"#)?;
    fs::write(
        dir.join("demo.json"),
        r#"{"id":"demo","mainClass":"Main","assets":"demo"}"#,
    )?;
    let version = VersionProfile::resolve(&root.join("versions"), "demo")?;
    let java = JavaRuntime {
        executable: "java".into(),
        major: 21,
        arch: "amd64".into(),
        vendor: String::new(),
        os_version: String::new(),
    };
    let checked = prepare(root, &version, &java, root)?;
    if let Some(check) = &checked {
        assert!(check.matches(&path));
    }
    fs::write(&path, r#"{"objects":{},"virtual":true}"#)?;
    assert!(checked.is_none_or(|v| !v.matches(&path)));
    assert!(prepare(root, &version, &java, root)?.is_none());
    Ok(())
}
