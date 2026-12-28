//! 手动安装的模组按文件内容识别。缓存仅用于查询，不能授权替换文件。
use super::{ContentKind, modrinth, records::Installed};
use crate::core::{
    instance_mods,
    paths::{existing_child, file_identity},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};
use time::OffsetDateTime;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Identity {
    pub project: String,
    pub version: String,
    pub name: String,
    pub size: u64,
}

#[derive(Serialize, Deserialize)]
struct Stamp {
    size: u64,
    identity: [u64; 5],
    hash: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Hit {
    until: i64,
    source: Option<Identity>,
}

#[derive(Default, Serialize, Deserialize)]
struct Cache {
    files: HashMap<String, Stamp>,
    hashes: HashMap<String, Hit>,
}

pub(crate) struct Scan {
    path: PathBuf,
    cache: Cache,
    files: Vec<(PathBuf, String, u64)>,
    pub issues: Vec<(String, Option<String>)>,
}

impl Scan {
    pub fn read(
        config: &Path,
        root: &Path,
        instance: &str,
        known: &HashSet<PathBuf>,
    ) -> io::Result<Self> {
        let key = Sha256::new()
            .chain_update(root.as_os_str().as_encoded_bytes())
            .chain_update([0])
            .chain_update(instance)
            .finalize();
        let path =
            crate::portable::area(config, "cache").join(format!("mod-identification-{key:x}.json"));
        let mut result = Self {
            path,
            cache: Cache::default(),
            files: vec![],
            issues: vec![],
        };
        let Some(dir) = instance_mods::optional_mods_dir(root)? else {
            return Ok(result);
        };
        let previous: Cache = fs::symlink_metadata(&result.path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= 16 * 1024 * 1024)
            .and_then(|_| fs::File::open(&result.path).ok())
            .and_then(|f| serde_json::from_reader(f).ok())
            .unwrap_or_default();
        let now = OffsetDateTime::now_utc().unix_timestamp();
        for item in fs::read_dir(&dir)? {
            let item = item?;
            if instance_mods::enabled(&item.file_name()) != Some(true)
                || !item.file_type()?.is_file()
                || known.contains(&item.path())
            {
                continue;
            }
            let filename = item.file_name().to_string_lossy().into_owned();
            let read = || -> io::Result<_> {
                let path = existing_child(&dir, &item.file_name())?;
                // 共享游戏目录中的其他实例可能已经管理该路径。损坏的记录也不能被接管。
                match super::records::location(config, &path).and_then(fs::symlink_metadata) {
                    Ok(_) => {
                        return Err(io::Error::other(
                            "文件已有其他实例的安装记录或记录损坏，请检查来源。",
                        ));
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
                let handle = fs::File::open(&path)?;
                let size = handle.metadata()?.len();
                let stamp = file_identity(&handle, size);
                let hash = previous
                    .files
                    .get(&filename)
                    .filter(|f| Some(f.identity) == stamp && f.size == size)
                    .map(|f| f.hash.clone())
                    .or_else(|| instance_mods::sha1_file_hex(&path))
                    .ok_or_else(|| io::Error::other("无法读取模组文件"))?;
                if !ContentKind::Mod.valid_file(&filename, &hash)
                    || path.file_name() != Some(filename.as_ref())
                {
                    return Err(io::Error::other("不支持的模组文件名"));
                }
                Ok((path, size, stamp, hash))
            };
            match read() {
                Ok((path, size, stamp, hash)) => {
                    if let Some(identity) = stamp {
                        result.cache.files.insert(
                            filename,
                            Stamp {
                                size,
                                identity,
                                hash: hash.clone(),
                            },
                        );
                    }
                    if let Some(hit) = previous.hashes.get(&hash).filter(|h| h.until > now) {
                        result.cache.hashes.insert(hash.clone(), hit.clone());
                    }
                    result.files.push((path, hash, size));
                }
                Err(e) => result.issues.push((filename, Some(e.to_string()))),
            }
        }
        Ok(result)
    }

    pub async fn resolve(&mut self, client: &reqwest::Client, instance: &str) -> Vec<Installed> {
        self.resolve_at(client, instance, instance_mods::MODRINTH_VERSION_FILES_URL)
            .await
    }

    async fn resolve_at(
        &mut self,
        client: &reqwest::Client,
        instance: &str,
        url: &str,
    ) -> Vec<Installed> {
        let hashes: HashSet<_> = self
            .files
            .iter()
            .map(|(_, h, _)| h.clone())
            .filter(|h| !self.cache.hashes.contains_key(h))
            .collect();
        let now = OffsetDateTime::now_utc().unix_timestamp();
        for batch in hashes.into_iter().collect::<Vec<_>>().chunks(100) {
            let Ok(found) = modrinth::identify(client, url, batch).await else {
                continue;
            };
            for hash in batch {
                let source = found.get(hash).cloned();
                let ttl = if source.is_some() { 86400 } else { 1800 };
                self.cache.hashes.insert(
                    hash.clone(),
                    Hit {
                        until: now + ttl,
                        source,
                    },
                );
            }
        }
        let mut records = Vec::new();
        for (path, hash, size) in self.files.drain(..) {
            let filename = path.file_name().unwrap().to_string_lossy().into_owned();
            let Some(hit) = self.cache.hashes.get(&hash) else {
                self.issues.push((
                    filename,
                    Some("Modrinth 文件识别请求失败，请稍后重试。".into()),
                ));
                continue;
            };
            let Some(info) = &hit.source else {
                self.issues.push((filename, None));
                continue;
            };
            if info.size != size {
                self.issues
                    .push((filename, Some("模组文件大小与来源不符。".into())));
                continue;
            }
            records.push(Installed {
                discovered: true,
                schema_version: 1,
                instance_id: instance.into(),
                path,
                category: "mod".into(),
                project_id: info.project.clone(),
                version_id: info.version.clone(),
                name: info.name.clone(),
                filename,
                size,
                sha1: hash,
            });
        }
        records
    }

    pub fn save(&self) -> io::Result<()> {
        if self.cache.files.is_empty() && self.cache.hashes.is_empty() && !self.path.exists() {
            return Ok(());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        serde_json::to_writer(&mut tmp, &self.cache)?;
        tmp.persist(&self.path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    #[tokio::test]
    async fn recognizes_renamed_files_caches_misses_and_retries_failures() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let mods = root.join("mods");
        fs::create_dir(&mods).unwrap();
        for (name, bytes) in [
            ("renamed.jar", "abc"),
            ("unknown.jar", "xyz"),
            ("off.jar.disabled", "abc"),
            ("managed.jar", "abc"),
        ] {
            fs::write(mods.join(name), bytes).unwrap();
        }
        let read = || {
            Scan::read(
                &root,
                &root,
                "instance",
                &HashSet::from([mods.join("managed.jar")]),
            )
            .unwrap()
        };
        let hash = instance_mods::sha1_file_hex(&mods.join("renamed.jar")).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/version_files", listener.local_addr().unwrap());
        let mock = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let n = stream.read(&mut buf).unwrap();
            assert!(buf[..n].starts_with(b"POST /version_files "));
            let body = serde_json::json!({(hash.clone()):{
                "project_id":"demo","id":"release1","name":"v1",
                "files":[{"filename":"original.jar","size":3,"hashes":{"sha1":hash},"primary":true,"url":"https://cdn.modrinth.com/original.jar"}]
            }}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut scan = read();
        assert_eq!(scan.files.len(), 2);
        let found = scan.resolve_at(&client, "instance", &url).await;
        mock.join().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].project_id, "modrinth:demo");
        assert_eq!(found[0].filename, "renamed.jar");
        assert!(found[0].discovered);
        assert_eq!(scan.issues, [("unknown.jar".into(), None)]);
        scan.save().unwrap();
        fs::rename(mods.join("renamed.jar"), mods.join("another.jar")).unwrap();
        let mut cached = read();
        assert_eq!(
            cached.resolve_at(&client, "instance", &url).await[0].filename,
            "another.jar"
        );
        assert_eq!(cached.issues, [("unknown.jar".into(), None)]);
        fs::write(mods.join("another.jar"), "changed").unwrap();
        let mut changed = read();
        assert!(
            changed
                .resolve_at(&client, "instance", &url)
                .await
                .is_empty()
        );
        assert!(
            changed
                .issues
                .iter()
                .any(|(name, e)| name == "another.jar" && e.is_some())
        );
        assert_eq!(changed.cache.hashes.len(), 1);
    }
}
