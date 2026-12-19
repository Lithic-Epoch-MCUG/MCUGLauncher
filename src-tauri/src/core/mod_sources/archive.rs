//! 下载完成后只读检查压缩包，不展开到游戏目录。
use super::ContentKind;
use crate::core::modrinth_pack::Archive;
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};
use zip::ZipArchive;

fn invalid(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

pub(crate) fn validate(path: &Path, kind: ContentKind) -> io::Result<()> {
    let mut zip = ZipArchive::new(File::open(path)?).map_err(invalid)?;
    if zip.is_empty() || zip.len() > 200_000 {
        return Err(invalid("压缩包为空或文件数量过多。"));
    }
    let mut content = false;
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(invalid)?;
        let name = entry.name();
        if entry.enclosed_name().is_none()
            || name.contains(['\\', '\0'])
            || name.split('/').any(|part| part == "..")
            || entry.is_symlink()
        {
            return Err(invalid("压缩包包含不安全的路径或链接。"));
        }
        if entry.is_dir() || entry.size() == 0 {
            continue;
        }
        content |= match kind {
            ContentKind::Mod => {
                name.ends_with(".class")
                    || matches!(
                        name,
                        "fabric.mod.json"
                            | "quilt.mod.json"
                            | "META-INF/mods.toml"
                            | "META-INF/neoforge.mods.toml"
                            | "mcmod.info"
                    )
            }
            ContentKind::Modpack => name == "modrinth.index.json",
            ContentKind::Resourcepack => name.starts_with("assets/"),
            ContentKind::Datapack => name.starts_with("data/"),
            ContentKind::Shader => {
                name.starts_with("shaders/")
                    && [".fsh", ".vsh", ".gsh", ".csh", ".glsl"]
                        .iter()
                        .any(|ext| name.ends_with(ext))
            }
        };
    }
    if !content {
        return Err(invalid(match kind {
            ContentKind::Mod => "JAR 中未找到模组描述或类文件。",
            ContentKind::Modpack => "根目录缺少 modrinth.index.json。",
            ContentKind::Resourcepack => "根目录缺少有效的 assets/ 内容。",
            ContentKind::Datapack => "根目录缺少有效的 data/ 内容。",
            ContentKind::Shader => "shaders/ 下未找到光影程序。",
        }));
    }
    if kind == ContentKind::Modpack {
        drop(zip);
        let archive = Archive::open(path)?;
        if archive
            .manifest
            .dependencies
            .get("minecraft")
            .is_none_or(|v| v.trim().is_empty())
        {
            return Err(invalid("整合包未声明 Minecraft 版本。"));
        }
    } else if matches!(kind, ContentKind::Resourcepack | ContentKind::Datapack) {
        let meta = zip
            .by_name("pack.mcmeta")
            .map_err(|_| invalid("根目录缺少 pack.mcmeta。"))?;
        const LIMIT: u64 = 1024 * 1024;
        let mut bytes = Vec::new();
        meta.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err(invalid("pack.mcmeta 超过 1 MiB。"));
        }
        let value: serde_json::Value =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
                .map_err(|_| invalid("pack.mcmeta 不是有效的 JSON。"))?;
        let pack = &value["pack"];
        let valid_format = |v: &serde_json::Value| {
            v.is_u64()
                || v.as_array().is_some_and(|values| {
                    (1..=2).contains(&values.len()) && values.iter().all(serde_json::Value::is_u64)
                })
        };
        if !(pack["pack_format"].is_u64()
            || (valid_format(&pack["min_format"]) && valid_format(&pack["max_format"])))
        {
            return Err(invalid("pack.mcmeta 缺少资源格式版本。"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn check(kind: ContentKind, entries: &[(&str, &str)]) -> bool {
        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        let mut zip = ZipWriter::new(tmp.as_file_mut());
        for (name, data) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        validate(tmp.path(), kind).is_ok()
    }

    #[test]
    fn distinguishes_archives_and_rejects_unsafe_entries() {
        let meta = ("pack.mcmeta", r#"{"pack":{"pack_format":22}}"#);
        let assets = ("assets/demo/a.png", "file");
        let modern = (
            "pack.mcmeta",
            r#"{"pack":{"min_format":[70,0],"max_format":75}}"#,
        );
        assert!(check(ContentKind::Resourcepack, &[modern, assets]));
        let invalid = (
            "pack.mcmeta",
            r#"{"pack":{"min_format":null,"max_format":false}}"#,
        );
        assert!(!check(ContentKind::Resourcepack, &[invalid, assets]));
        let data = ("data/demo/a.json", "{}");
        assert!(check(ContentKind::Resourcepack, &[meta, assets]));
        assert!(check(ContentKind::Datapack, &[meta, data]));
        assert!(!check(ContentKind::Datapack, &[meta, assets]));
        assert!(!check(ContentKind::Resourcepack, &[meta, data]));
        assert!(!check(
            ContentKind::Resourcepack,
            &[("pack.mcmeta", "{}"), assets]
        ));
        assert!(!check(
            ContentKind::Resourcepack,
            &[meta, assets, ("../escape", "x")]
        ));
        assert!(check(
            ContentKind::Shader,
            &[("shaders/world0/final.fsh", "x")]
        ));
        assert!(!check(ContentKind::Shader, &[("shaders/readme.txt", "x")]));
        assert!(!check(
            ContentKind::Modpack,
            &[("modrinth.index.json", "{}")]
        ));
        assert!(!check(ContentKind::Mod, &[meta, assets]));
    }
}
