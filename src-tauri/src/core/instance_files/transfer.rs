//! 仅导入启动器导出的单实例 ZIP。全部内容在目标磁盘暂存，校验成功后一次发布。
use super::*;
use crate::core::local_files::directory;
use std::io::Read;

const MAX_BYTES: u64 = 32 * 1024 * 1024 * 1024;
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;

impl Instance {
    pub fn migrate(
        &self,
        root: &Path,
        name: &str,
        saves: bool,
        servers: bool,
    ) -> io::Result<PathBuf> {
        let root = root.canonicalize()?;
        if root.starts_with(self.versions().parent().unwrap()) {
            return Err(invalid("请选择其他独立游戏目录。"));
        }
        let versions = directory(&root, "versions")?;
        self.copy_to(&versions, name, saves, servers)
    }

    pub fn import(root: &Path, path: &Path, name: &str) -> io::Result<PathBuf> {
        if !path.is_absolute()
            || !path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("zip"))
            || !path.is_file()
        {
            return Err(invalid("请选择实例 ZIP 文件。"));
        }
        let versions = directory(&root.canonicalize()?, "versions")?;
        let target = check_available(&versions, name.as_ref())?;
        let stage = tempfile::tempdir_in(&versions)?;
        let dir = stage.path().canonicalize()?;
        let mut zip = zip::ZipArchive::new(File::open(path)?)?;
        if zip.len() > 100_000 {
            return Err(invalid("实例文件过多。"));
        }
        let mut original = None;
        let mut remaining = MAX_BYTES;
        for index in 0..zip.len() {
            let mut file = zip.by_index(index)?;
            let raw = file.name();
            let key = raw.strip_suffix('/').unwrap_or(raw);
            let parts: Vec<_> = key.split('/').collect();
            if parts.len() < 3
                || parts.len() > 128
                || parts[0] != "versions"
                || file.is_symlink()
                || raw.contains('\\')
            {
                return Err(invalid("无效的实例压缩包路径。"));
            }
            for part in &parts {
                validate_filename((*part).as_ref())?;
            }
            let source = parts[1];
            if original.get_or_insert_with(|| source.to_owned()) != source {
                return Err(invalid("每次只能导入一个实例。"));
            }
            let first = parts[2];
            let manifest = first == format!("{source}.json");
            let jar = first == format!("{source}.jar");
            let folder = FOLDERS.contains(&first) || first == "saves";
            if folder {
                if parts.len() == 3 && !file.is_dir() {
                    return Err(invalid("实例目录格式错误。"));
                }
            } else if parts.len() != 3
                || file.is_dir()
                || !(manifest || jar || FILES.contains(&first) || first == "servers.dat")
            {
                return Err(invalid("压缩包包含不支持的文件。"));
            }
            let mut dest = dir.clone();
            for part in &parts[2..parts.len() - 1] {
                dest = directory(&dest, part)?;
            }
            let leaf = parts.last().unwrap();
            if file.is_dir() {
                directory(&dest, leaf)?;
                continue;
            }
            let size = file.size();
            if size > remaining || (manifest && size > MAX_MANIFEST) {
                return Err(invalid("实例解压大小超出限制。"));
            }
            remaining -= size;
            let output = if manifest {
                format!("{name}.json")
            } else if jar {
                format!("{name}.jar")
            } else {
                leaf.to_string()
            };
            let mut out = File::create_new(dest.join(output))?;
            if io::copy(&mut (&mut file).take(size + 1), &mut out)? != size {
                return Err(invalid("实例文件大小与清单不符。"));
            }
        }
        let source = original.ok_or_else(|| invalid("空的实例压缩包。"))?;
        let path = dir.join(format!("{name}.json"));
        let mut meta: serde_json::Value = serde_json::from_reader(File::open(&path)?)?;
        if meta["id"].as_str() != Some(source.as_str()) {
            return Err(invalid("实例版本标识不匹配。"));
        }
        crate::local_instances::rename_metadata(&mut meta, name)?;
        if meta["jar"] == source && dir.join(format!("{name}.jar")).is_file() {
            meta["jar"] = name.into();
        }
        serde_json::to_writer_pretty(File::create(path)?, &meta)?;
        directory(&dir, "mods")?;
        publish(&dir, &target)?;
        Ok(target)
    }
}

pub(super) fn publish(dir: &Path, target: &Path) -> io::Result<()> {
    let name = target.file_name().unwrap().to_str().unwrap();
    let metadata = fs::read(dir.join(format!("{name}.json")))?;
    let meta: serde_json::Value = serde_json::from_slice(&metadata)?;
    for key in ["inheritsFrom", "jar"] {
        if let Some(parent) = meta[key].as_str() {
            validate_filename(parent.as_ref())?;
            if key == "jar" && parent == name {
                continue;
            }
            if parent == name {
                return Err(invalid("实例不能继承自身。"));
            }
            let base = existing_child(target.parent().unwrap(), parent.as_ref())
                .map_err(|_| invalid(&format!("请先在目标目录安装父版本 {parent}。")))?;
            let ext = if key == "jar" { "jar" } else { "json" };
            if !existing_child(&base, format!("{parent}.{ext}").as_ref())?.is_file() {
                return Err(invalid("父版本文件不完整。"));
            }
        }
    }
    rename_noclobber(dir, target)
}
