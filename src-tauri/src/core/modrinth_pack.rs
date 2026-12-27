//! 读取和安装 Modrinth 客户端整合包中的文件。

use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};

use reqwest::{Url, blocking::Client as BlockingClient, redirect};
use serde::Deserialize;
use sha2::{Digest, Sha256, Sha512};
use zip::ZipArchive;

use super::{
    file_download::{DownloadClient, FileIntegrity, stage_file, verify_file},
    paths::existing_child,
    vanilla_download::safe_component,
};

#[cfg(test)]
mod live;
pub(crate) mod upgrade;

const INDEX: &str = "modrinth.index.json";
const MAX_INDEX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_OVERRIDES_BYTES: u64 = 16 * 1024 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Manifest {
    format_version: u32,
    game: String,
    pub(crate) name: String,
    pub(crate) dependencies: BTreeMap<String, String>,
    files: Vec<PackFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackFile {
    path: String,
    downloads: Vec<String>,
    file_size: u64,
    hashes: Hashes,
    env: Option<Environment>,
}

#[derive(Deserialize)]
struct Hashes {
    sha1: String,
    sha512: String,
}

#[derive(Deserialize)]
struct Environment {
    client: ClientSupport,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ClientSupport {
    Required,
    Optional,
    Unsupported,
}

pub(crate) struct Archive {
    zip: ZipArchive<File>,
    overrides: Vec<(u8, usize, PathBuf)>,
    pub(crate) manifest: Manifest,
    pub(crate) fingerprint: [u8; 32],
}

impl Archive {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        if !path.metadata()?.is_file() {
            return Err(invalid("整合包路径必须指向普通文件。"));
        }
        let mut file = File::open(path)?;
        if !file.metadata()?.is_file() {
            return Err(invalid("整合包路径必须指向普通文件。"));
        }
        let mut hash = Sha256::new();
        io::copy(&mut file, &mut hash)?;
        file.seek(SeekFrom::Start(0))?;
        let mut zip = ZipArchive::new(file).map_err(invalid)?;
        let mut manifest: Manifest = {
            let index = zip.by_name(INDEX).map_err(invalid)?;
            if index.size() > MAX_INDEX_BYTES {
                return Err(invalid("整合包清单超过大小限制。"));
            }
            serde_json::from_reader(index.take(MAX_INDEX_BYTES + 1)).map_err(invalid)?
        };
        if manifest.format_version != 1 || manifest.game != "minecraft" {
            return Err(invalid(
                "仅支持 Minecraft 的 Modrinth formatVersion 1 整合包。",
            ));
        }
        manifest.files.retain(|file| {
            file.env.as_ref().is_none_or(|env| {
                matches!(
                    env.client,
                    ClientSupport::Required | ClientSupport::Optional
                )
            })
        });
        let mut paths = HashSet::new();
        for file in &manifest.files {
            pack_path(&file.path)?;
            if !paths.insert(file.path.to_ascii_lowercase()) {
                return Err(invalid(format!("重复的下载路径：{}", file.path)));
            }
            if file.downloads.is_empty()
                || !file
                    .downloads
                    .iter()
                    .any(|url| allowed_download(url).is_some())
                || !valid_hash(&file.hashes.sha1, 40)
                || !valid_hash(&file.hashes.sha512, 128)
            {
                return Err(invalid(format!("缺少有效的下载地址或哈希：{}", file.path)));
            }
        }

        let mut paths = HashSet::new();
        let mut overrides = Vec::new();
        let mut total_bytes = 0u64;
        for index in 0..zip.len() {
            let entry = zip.by_index(index).map_err(invalid)?;
            let Some((layer, relative)) = entry
                .name()
                .strip_prefix("overrides/")
                .map(|path| (0, path))
                .or_else(|| {
                    entry
                        .name()
                        .strip_prefix("client-overrides/")
                        .map(|path| (1, path))
                })
            else {
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            if !entry.is_file() {
                return Err(invalid("覆盖目录只允许普通文件。"));
            }
            let path = pack_path(relative)?;
            if !paths.insert((layer, relative.to_ascii_lowercase())) {
                return Err(invalid(format!("重复的覆盖文件：{relative}")));
            }
            total_bytes = total_bytes.saturating_add(entry.size());
            if total_bytes > MAX_OVERRIDES_BYTES {
                return Err(invalid("覆盖文件解压后超过大小限制。"));
            }
            overrides.push((layer, index, path));
        }
        overrides.sort_unstable_by_key(|&(layer, _, _)| layer);
        Ok(Self {
            zip,
            overrides,
            manifest,
            fingerprint: hash.finalize().into(),
        })
    }

    pub(crate) fn optional_files(&self) -> Vec<(String, u64)> {
        self.manifest
            .files
            .iter()
            .filter(|file| file.is_optional())
            .map(|file| (file.path.clone(), file.file_size))
            .collect()
    }

    /// 安装到调用方独占的暂存目录。普通覆盖先应用，客户端覆盖后应用。
    #[cfg(test)]
    pub(crate) fn install_files(
        &mut self,
        root: &Path,
        report: &impl Fn(&str, Option<(u64, u64)>) -> io::Result<()>,
    ) -> io::Result<()> {
        let none = HashSet::new();
        self.download_files(root, false, None, &none, report)?;
        self.extract_overrides(root, report)
    }

    pub(crate) fn download_files(
        &self,
        root: &Path,
        restoring_after_overrides: bool,
        previous: Option<&Path>,
        selected_optional: &HashSet<String>,
        report: &impl Fn(&str, Option<(u64, u64)>) -> io::Result<()>,
    ) -> io::Result<usize> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        if restoring_after_overrides && let Some(old) = previous {
            upgrade::reset_staged_settings(old, root)?;
        }
        let reused = AtomicUsize::new(0);
        let blocking = BlockingClient::builder()
            .timeout(Duration::from_secs(90))
            .user_agent(concat!("MCUGLauncher/", env!("CARGO_PKG_VERSION")))
            .redirect(redirect::Policy::custom(|attempt| {
                if attempt.previous().len() <= 5 && allowed_url(attempt.url(), true) {
                    attempt.follow()
                } else {
                    attempt.error("整合包文件重定向不在允许范围内")
                }
            }))
            .build()
            .map_err(io::Error::other)?;
        let asynchronous = DownloadClient::builder()
            .timeout(Duration::from_secs(90))
            .user_agent(concat!("MCUGLauncher/", env!("CARGO_PKG_VERSION")))
            .redirect(redirect::Policy::custom(|attempt| {
                if attempt.previous().len() <= 5 && allowed_url(attempt.url(), true) {
                    attempt.follow()
                } else {
                    attempt.error("整合包文件重定向不在允许范围内")
                }
            }))
            .build()
            .map_err(io::Error::other)?;
        let client = DownloadClient::new(blocking, asynchronous);
        let overrides: HashSet<_> = self
            .overrides
            .iter()
            .filter(|_| restoring_after_overrides)
            .map(|(_, _, path)| path.to_string_lossy().replace('\\', "/"))
            .collect();
        let selected_files: Vec<_> = self
            .manifest
            .files
            .iter()
            .filter(|file| !file.is_optional() || selected_optional.contains(&file.path))
            .collect();
        let total = selected_files.len() as u64;
        if total == 0 {
            return Ok(0);
        }
        // 使用原版下载的受限工作队列，复用暂停、取消和单主机限流。
        super::vanilla_download::transfer_files(
            selected_files.len(),
            |i| {
                super::file_download::task::wait()?;
                let file = selected_files[i];
                if overrides.contains(&file.path) {
                    return Ok(());
                }
                // 复用已完成双摘要校验，新建文件无需再次读取。恢复任务仍会校验已有的暂存文件。
                if let Some(old) = previous
                    && file.reuse(old, root)?
                {
                    reused.fetch_add(1, Ordering::Relaxed);
                    return Ok(());
                }
                file.download(&client, root).map_err(|error| {
                    io::Error::new(error.kind(), format!("整合包文件 {}：{error}", file.path))
                })
            },
            |done| report("downloadingPack", Some((done as u64, total))),
        )?;
        Ok(reused.into_inner())
    }

    pub(crate) fn extract_overrides(
        &mut self,
        root: &Path,
        report: &impl Fn(&str, Option<(u64, u64)>) -> io::Result<()>,
    ) -> io::Result<()> {
        let total = self.overrides.len() as u64;
        for (position, (_, index, relative)) in self.overrides.iter().enumerate() {
            report("extractingPack", Some((position as u64, total)))?;
            let entry = self.zip.by_index(*index).map_err(invalid)?;
            let size = entry.size();
            let destination = staged_destination(root, relative)?;
            let mut file = tempfile::NamedTempFile::new_in(
                destination.parent().expect("pack file has parent"),
            )?;
            if io::copy(&mut entry.take(size + 1), file.as_file_mut())? != size {
                return Err(invalid("覆盖文件大小与 ZIP 清单不一致。"));
            }
            file.as_file().sync_all()?;
            file.persist(destination).map_err(|error| error.error)?;
        }
        Ok(())
    }
}

impl PackFile {
    fn is_optional(&self) -> bool {
        self.env
            .as_ref()
            .is_some_and(|env| matches!(env.client, ClientSupport::Optional))
    }

    fn download(&self, client: &DownloadClient, root: &Path) -> io::Result<()> {
        let destination = staged_destination(root, &pack_path(&self.path)?)?;
        let integrity = FileIntegrity {
            size: Some(self.file_size),
            sha1: &self.hashes.sha1,
        };
        let replace = match verify_file(&destination, &integrity)
            .and_then(|()| self.verify_sha512(File::open(&destination)?))
        {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) if error.kind() == io::ErrorKind::InvalidData => true,
            Err(error) => return Err(error),
        };
        let mut last_error = invalid("没有可用的整合包文件下载地址。");
        for url in self
            .downloads
            .iter()
            .filter_map(|url| allowed_download(url))
        {
            let result: io::Result<()> = (|| {
                let mut staged = stage_file(
                    client,
                    url.as_str(),
                    destination.parent().expect("pack file has parent"),
                    &integrity,
                )?;
                staged.as_file_mut().rewind()?;
                self.verify_sha512(staged.as_file_mut())?;
                staged.as_file().sync_all()?;
                if replace {
                    staged.persist(&destination).map_err(|error| error.error)?;
                } else {
                    staged
                        .persist_noclobber(&destination)
                        .map_err(|error| error.error)?;
                }
                Ok(())
            })();
            match result {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return Err(error),
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }

    fn verify_sha512(&self, mut file: impl Read) -> io::Result<()> {
        let mut hash = Sha512::new();
        io::copy(&mut file, &mut hash)?;
        if !self
            .hashes
            .sha512
            .eq_ignore_ascii_case(&format!("{:x}", hash.finalize()))
        {
            return Err(invalid("整合包文件 SHA-512 校验失败。"));
        }
        Ok(())
    }
}

fn staged_destination(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    let mut parent = root.canonicalize()?;
    let filename = relative
        .file_name()
        .ok_or_else(|| invalid("整合包文件缺少文件名。"))?;
    let dir = relative
        .parent()
        .ok_or_else(|| invalid("整合包文件路径无效。"))?;
    for component in dir {
        match fs::create_dir(parent.join(component)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        parent = existing_child(&parent, component)?;
        if !parent.is_dir() {
            return Err(invalid("整合包文件的父路径不是目录。"));
        }
    }
    match existing_child(&parent, filename) {
        Ok(path) if path.is_file() => Ok(path),
        Ok(_) => Err(invalid("整合包文件目标不是普通文件。")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(parent.join(filename)),
        Err(error) => Err(error),
    }
}

fn pack_path(path: &str) -> io::Result<PathBuf> {
    let mut components = path.split('/');
    let first = components.next().unwrap_or_default();
    if matches!(
        first.to_ascii_lowercase().as_str(),
        "versions" | "libraries" | "assets"
    ) || !safe_component(first)
        || !components.all(safe_component)
    {
        return Err(invalid(format!("无效的整合包文件路径：{path}")));
    }
    Ok(path.split('/').collect())
}

fn valid_hash(hash: &str, length: usize) -> bool {
    hash.len() == length && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn allowed_download(value: &str) -> Option<Url> {
    Url::parse(value).ok().filter(|url| allowed_url(url, false))
}

fn allowed_url(url: &Url, redirect: bool) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && (matches!(
            url.host_str(),
            Some("cdn.modrinth.com" | "github.com" | "raw.githubusercontent.com" | "gitlab.com")
        ) || redirect
            && matches!(
                url.host_str(),
                Some("objects.githubusercontent.com" | "release-assets.githubusercontent.com")
            ))
}

fn invalid(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn rejects_unsafe_paths_and_urls() {
        for path in [
            "/mods/a",
            "../outside",
            "mods/../a",
            "C:/a",
            "mods\\a",
            "Versions/a",
        ] {
            assert!(pack_path(path).is_err(), "{path}");
        }
        for url in [
            "http://cdn.modrinth.com/a",
            "https://cdn.modrinth.com.attacker.test/a",
            "https://cdn.modrinth.com:8443/a",
            "https://127.0.0.1/a",
        ] {
            assert!(allowed_download(url).is_none(), "{url}");
        }
        assert!(allowed_download("https://cdn.modrinth.com/a").is_some());
    }

    pub(super) fn verified_file(path: &str) -> PackFile {
        PackFile {
            path: path.into(),
            downloads: Vec::new(),
            file_size: 3,
            hashes: Hashes {
                sha1: "a9993e364706816aba3e25717850c26c9cd0d89d".into(),
                sha512: format!("{:x}", Sha512::digest(b"abc")),
            },
            env: None,
        }
    }

    #[test]
    fn upgrade_reuses_local_files_before_applying_pack_and_user_overrides() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let src = base.join("old");
        let dst = base.join("new");
        fs::create_dir_all(src.join("mods"))?;
        fs::create_dir_all(src.join("config"))?;
        fs::create_dir(&dst)?;
        fs::write(src.join("mods/demo.jar"), b"abc")?;
        fs::write(src.join("mods/unmanaged.jar"), b"custom")?;
        fs::write(src.join("config/user.ini"), b"user")?;
        fs::write(src.join("config/deleted.ini"), b"deleted")?;
        fs::write(src.join("options.txt"), b"custom")?;
        let path = base.join("v2.mrpack");
        let mut zip = ZipWriter::new(File::create(&path)?);
        zip.start_file(INDEX, SimpleFileOptions::default())?;
        let f = verified_file("mods/demo.jar");
        let index = serde_json::json!({"formatVersion":1,"game":"minecraft","name":"v2","dependencies":{"minecraft":"1.21.1"},
            "files":[{"path":f.path,"fileSize":3,"hashes":{"sha1":f.hashes.sha1,"sha512":f.hashes.sha512},"downloads":["https://cdn.modrinth.com/nonexistent"]}]});
        serde_json::to_writer(&mut zip, &index)?;
        for config in ["user.ini", "new.ini"] {
            zip.start_file(
                format!("overrides/config/{config}"),
                SimpleFileOptions::default(),
            )?;
            zip.write_all(b"default")?;
        }
        drop(zip.finish()?);
        let mut pack = Archive::open(&path)?;
        let selected = HashSet::new();
        pack.manifest.files[0].downloads.clear();
        assert_eq!(
            pack.download_files(&dst, false, Some(&src), &selected, &|_, _| Ok(()))?,
            1
        );
        pack.extract_overrides(&dst, &|_, _| Ok(()))?;
        upgrade::preserve_settings(&src, &dst)?;
        assert_eq!(fs::read(dst.join("config/user.ini"))?, b"user");
        assert_eq!(fs::read(dst.join("config/new.ini"))?, b"default");
        assert_eq!(fs::read(dst.join("mods/demo.jar"))?, b"abc");
        assert!(!dst.join("mods/unmanaged.jar").exists());
        assert!(src.join("mods/unmanaged.jar").exists());

        // 模拟配置已覆盖但尚未发布时退出，旧实例随后删除、重命名了配置。
        fs::rename(src.join("config/user.ini"), src.join("config/renamed.ini"))?;
        fs::remove_file(src.join("config/deleted.ini"))?;
        fs::remove_file(src.join("options.txt"))?;
        for _ in 0..2 {
            pack.download_files(&dst, true, Some(&src), &selected, &|_, _| Ok(()))?;
            pack.extract_overrides(&dst, &|_, _| Ok(()))?;
            upgrade::preserve_settings(&src, &dst)?;
            assert_eq!(fs::read(dst.join("config/user.ini"))?, b"default");
            assert_eq!(fs::read(dst.join("config/renamed.ini"))?, b"user");
            assert!(!dst.join("config/deleted.ini").exists());
            assert!(!dst.join("options.txt").exists());
            assert_eq!(fs::read(dst.join("mods/demo.jar"))?, b"abc");
        }
        assert!(upgrade::reset_staged_settings(&src, &src).is_err());
        assert_eq!(fs::read(src.join("config/renamed.ini"))?, b"user");
        Ok(())
    }

    #[test]
    fn resume_verifies_completed_files_but_reapplies_overrides_from_zip() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("resume.mrpack");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        zip.start_file(INDEX, SimpleFileOptions::default()).unwrap();
        zip.write_all(
            br#"{
            "formatVersion":1,"game":"minecraft","name":"Resume",
            "dependencies":{"minecraft":"1.21.1"},"files":[]
        }"#,
        )
        .unwrap();
        zip.start_file("overrides/mods/replaced.jar", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"override").unwrap();
        drop(zip.finish().unwrap());

        let mut pack = Archive::open(&path).unwrap();
        // No network URL: success must use validated staged bytes or the override.
        pack.manifest.files.push(verified_file("mods/reused.jar"));
        pack.manifest.files.push(verified_file("mods/replaced.jar"));
        let root = temp.path().join("game");
        let retained = root.join("mods/reused.jar");
        fs::create_dir_all(retained.parent().unwrap()).unwrap();
        fs::write(&retained, b"abc").unwrap();
        let none = HashSet::new();
        pack.extract_overrides(&root, &|_, _| Ok(())).unwrap();
        pack.download_files(&root, true, None, &none, &|_, _| Ok(()))
            .unwrap();
        assert_eq!(
            fs::read(root.join("mods/replaced.jar")).unwrap(),
            b"override"
        );

        fs::write(&retained, b"bad").unwrap();
        assert!(
            pack.download_files(&root, true, None, &none, &|_, _| Ok(()))
                .is_err()
        );
        assert_eq!(fs::read(&retained).unwrap(), b"bad");
    }

    #[test]
    fn optional_files_are_listed_and_only_downloaded_when_selected() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("optional.mrpack");
        let sha1 = "a9993e364706816aba3e25717850c26c9cd0d89d";
        let sha512 = format!("{:x}", Sha512::digest(b"abc"));
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        zip.start_file(INDEX, SimpleFileOptions::default()).unwrap();
        zip.write_all(
            format!(
                r#"{{
                "formatVersion":1,"game":"minecraft","name":"OptionalPack",
                "dependencies":{{"minecraft":"1.21.1"}},
                "files":[{{
                    "path":"mods/opt.jar",
                    "downloads":["https://cdn.modrinth.com/data/opt.jar"],
                    "fileSize":3,
                    "hashes":{{"sha1":"{sha1}","sha512":"{sha512}"}},
                    "env":{{"client":"optional"}}
                }}]
            }}"#
            )
            .as_bytes(),
        )
        .unwrap();
        zip.finish().unwrap();

        let pack = Archive::open(&path).unwrap();
        assert_eq!(pack.optional_files(), vec![("mods/opt.jar".into(), 3)]);

        let root = temp.path().join("game");
        let reported = std::cell::RefCell::new(Vec::new());
        pack.download_files(&root, false, None, &HashSet::new(), &|phase, progress| {
            reported.borrow_mut().push((phase.to_string(), progress));
            Ok(())
        })
        .unwrap();
        assert!(reported.borrow().is_empty());

        // Pre-seed the verified optional file so selection verifies without network.
        let target = root.join("mods/opt.jar");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"abc").unwrap();
        let selected = HashSet::from(["mods/opt.jar".to_string()]);
        pack.download_files(&root, false, None, &selected, &|phase, progress| {
            reported.borrow_mut().push((phase.to_string(), progress));
            Ok(())
        })
        .unwrap();
        assert_eq!(reported.borrow().len(), 2);
        assert_eq!(reported.borrow()[1].1, Some((1, 1)));
        assert_eq!(reported.borrow()[0].1, Some((0, 1)));
    }

    #[test]
    fn reads_archive_and_layers_client_over_shared_overrides() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("sample.mrpack");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        for (name, bytes) in [
            (
                INDEX,
                r#"{
                "formatVersion":1,"game":"minecraft","name":"Sample",
                "dependencies":{"minecraft":"1.21.1","fabric-loader":"0.16.9"},
                "files":[{
                    "path":"mods/skip.jar","downloads":[],"fileSize":0,
                    "hashes":{"sha1":"","sha512":""},"env":{"client":"unsupported"}
                }]
            }"#,
            ),
            ("client-overrides/config/test.txt", "client"),
            ("server-overrides/config/test.txt", "server"),
            ("overrides/config/test.txt", "shared"),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let mut pack = Archive::open(&path).unwrap();
        assert_eq!(pack.manifest.name, "Sample");
        assert!(pack.manifest.files.is_empty());
        let root = temp.path().join("game");
        pack.install_files(&root, &|_, _| Ok(())).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("config/test.txt")).unwrap(),
            "client"
        );
    }
}
