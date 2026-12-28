use super::{
    local_files::{copy_tree, directory, invalid},
    paths::{check_available, existing_child, rename_noclobber, validate_filename},
};
use crate::model::{InstanceSaveInfo, SaveBackupInfo};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const MAX_LEVEL_DAT_BYTES: usize = 4 * 1024 * 1024;
const MAX_ICON_BYTES: u64 = 256 * 1024;

fn storage(config: &Path, game: &Path, create: bool) -> io::Result<PathBuf> {
    let child = |dir: &Path, name: &str| {
        if create {
            directory(dir, name)
        } else {
            existing_child(dir, name.as_ref())
        }
    };
    let base = child(&crate::portable::base(config).canonicalize()?, "backups")?;
    let key = portable_bucket(config, &base, game)?;
    child(&base, &key)
}

fn bucket(path: &Path) -> String {
    format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()))
}

// 仅在便携副本内改名。中断后重复执行时，已转换的目录不会被覆盖。
fn portable_bucket(config: &Path, base: &Path, game: &Path) -> io::Result<String> {
    let legacy = bucket(game);
    let relative = crate::portable::translate(config, &game.to_string_lossy(), true);
    if !Path::new(&relative).starts_with(".") {
        return Ok(legacy);
    }
    let key = bucket(Path::new(&relative));
    if legacy != key && base.join(&legacy).try_exists()? {
        let old = existing_child(base, legacy.as_ref())?;
        if !old.is_dir() {
            return Err(invalid("旧备份目录无效。"));
        }
        let new = base.join(&key);
        if !new.try_exists()? {
            rename_noclobber(&old, &new)?;
        } else {
            let new = existing_child(base, key.as_ref())?;
            for entry in fs::read_dir(&old)? {
                let entry = entry?;
                let name = entry.file_name();
                if !entry.file_type()?.is_dir() || name.to_str().and_then(timestamp).is_none() {
                    continue;
                }
                let from = existing_child(&old, &name)?;
                rename_noclobber(&from, &check_available(&new, &name)?)?;
            }
        }
    }
    Ok(key)
}

/// 在程序目录仍位于原处时转换共享和独立实例的旧备份，不能等首次打开备份页面。
pub(crate) fn migrate_buckets(config: &Path, home: &Path) -> io::Result<()> {
    let base = existing_child(
        &crate::portable::base(config).canonicalize()?,
        "backups".as_ref(),
    )?;
    if fs::read_dir(&base)?.next().is_none() {
        return Ok(());
    }
    let home = home.canonicalize()?;
    for entry in fs::read_dir(&home)? {
        let entry = entry?;
        if entry.file_name().eq_ignore_ascii_case("MCUGL")
            || !entry.file_type()?.is_dir()
            || super::paths::is_link(&entry.metadata()?)
        {
            continue;
        }
        let game = entry.path();
        let versions = game.join("versions");
        if entry.file_name() != ".minecraft" && !versions.is_dir() {
            continue;
        }
        portable_bucket(config, &base, &game)?;
        if !versions
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !super::paths::is_link(&m))
        {
            continue;
        }
        for instance in fs::read_dir(versions)? {
            let instance = instance?;
            if instance.file_type()?.is_dir() && !super::paths::is_link(&instance.metadata()?) {
                portable_bucket(config, &base, &instance.path())?;
            }
        }
    }
    Ok(())
}

fn worlds(dir: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let path = existing_child(dir, &entry.file_name())?;
        match existing_child(&path, "level.dat".as_ref()) {
            Ok(level) if level.is_file() => names.push(
                entry
                    .file_name()
                    .into_string()
                    .map_err(|_| invalid("存档名称编码无效。"))?,
            ),
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    names.sort();
    Ok(names)
}

fn timestamp(id: &str) -> Option<OffsetDateTime> {
    let raw = id.strip_prefix("save-")?;
    if !raw.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    OffsetDateTime::from_unix_timestamp_nanos(raw.parse().ok()?).ok()
}

pub(crate) fn list(config: &Path, game: &Path) -> io::Result<Vec<SaveBackupInfo>> {
    let base = match storage(config, game, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        result => result?,
    };
    let mut items = Vec::new();
    for entry in fs::read_dir(&base)? {
        let entry = entry?;
        let Ok(id) = entry.file_name().into_string() else {
            continue;
        };
        let Some(time) = timestamp(&id) else { continue };
        let dir = existing_child(&base, id.as_ref())?;
        let created = time.format(&Rfc3339).map_err(io::Error::other)?;
        items.push(SaveBackupInfo {
            id,
            created,
            worlds: worlds(&dir)?,
        });
    }
    items.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(items)
}

pub(crate) fn backup(config: &Path, game: &Path) -> io::Result<(String, usize)> {
    let source = existing_child(game, "saves".as_ref())?;
    let names = worlds(&source)?;
    if names.is_empty() {
        return Err(invalid("当前实例没有可备份的世界。"));
    }
    let base = storage(config, game, true)?;
    if base.starts_with(&source) {
        return Err(invalid("备份目录不能位于存档内。"));
    }
    let stage = tempfile::tempdir_in(&base)?;
    for name in &names {
        copy_tree(
            &existing_child(&source, name.as_ref())?,
            &stage.path().join(name),
        )?;
    }
    let id = format!("save-{}", OffsetDateTime::now_utc().unix_timestamp_nanos());
    rename_noclobber(stage.path(), &check_available(&base, id.as_ref())?)?;
    Ok((id, names.len()))
}

pub(crate) fn restore(config: &Path, game: &Path, id: &str, world: &str) -> io::Result<String> {
    timestamp(id).ok_or_else(|| invalid("无效的备份编号。"))?;
    let dir = existing_child(&storage(config, game, false)?, id.as_ref())?;
    let source = existing_child(&dir, world.as_ref())?;
    if !existing_child(&source, "level.dat".as_ref())?.is_file() {
        return Err(invalid("备份缺少世界数据。"));
    }
    let saves = directory(game, "saves")?;
    let (name, target) = match check_available(&saves, world.as_ref()) {
        Ok(target) => (world.to_owned(), target),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let name = format!(
                "{world}-restored-{}",
                OffsetDateTime::now_utc().unix_timestamp_nanos()
            );
            let target = check_available(&saves, name.as_ref())?;
            (name, target)
        }
        Err(e) => return Err(e),
    };
    let stage = tempfile::tempdir_in(&saves)?;
    let tmp = stage.path().join("world");
    copy_tree(&source, &tmp)?;
    rename_noclobber(&tmp, &target)?;
    Ok(name)
}

pub(crate) fn world_datapacks_dir(game: &Path, world: &str, create: bool) -> io::Result<PathBuf> {
    validate_filename(OsStr::new(world))?;
    let saves = existing_child(game, OsStr::new("saves"))?;
    let world_dir = existing_child(&saves, OsStr::new(world))?;
    if !world_dir.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "存档目录不存在。"));
    }
    let level = existing_child(&world_dir, OsStr::new("level.dat"))?;
    if !level.is_file() {
        return Err(invalid(
            "目标目录不是有效的 Minecraft 存档（缺少 level.dat）。",
        ));
    }
    if create {
        directory(&world_dir, "datapacks")
    } else {
        existing_child(&world_dir, OsStr::new("datapacks"))
    }
}

pub(crate) fn preview_worlds(game: &Path) -> io::Result<Vec<InstanceSaveInfo>> {
    let saves = match existing_child(game, OsStr::new("saves")) {
        Ok(dir) if dir.is_dir() => dir,
        Ok(_) => return Ok(Vec::new()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let names = worlds(&saves)?;
    let mut items = Vec::with_capacity(names.len());
    for folder in names {
        let Ok(world_dir) = existing_child(&saves, OsStr::new(&folder)) else {
            continue;
        };
        let Ok(level_path) = existing_child(&world_dir, OsStr::new("level.dat")) else {
            continue;
        };
        let meta = read_level_meta(&level_path);
        let last_played = meta
            .last_played_ms
            .and_then(|ms| {
                OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).ok()
            })
            .or_else(|| {
                fs::metadata(&level_path)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(system_time_to_utc)
            })
            .and_then(|dt| dt.format(&Rfc3339).ok());
        let name = meta
            .level_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| folder.clone());
        let icon = read_world_icon(&world_dir);
        let datapacks = list_world_datapacks(&world_dir);
        items.push(InstanceSaveInfo {
            folder,
            name,
            last_played,
            version: meta.version.unwrap_or_default(),
            game_mode: meta.game_mode.unwrap_or_default(),
            icon,
            datapacks,
        });
    }
    items.sort_by(|a, b| {
        b.last_played
            .as_deref()
            .cmp(&a.last_played.as_deref())
            .then_with(|| a.folder.cmp(&b.folder))
    });
    Ok(items)
}

fn system_time_to_utc(time: SystemTime) -> Option<OffsetDateTime> {
    let duration = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    OffsetDateTime::from_unix_timestamp_nanos(duration.as_nanos() as i128).ok()
}

fn read_world_icon(world_dir: &Path) -> Option<String> {
    let path = existing_child(world_dir, OsStr::new("icon.png")).ok()?;
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ICON_BYTES {
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    if bytes.len() as u64 > MAX_ICON_BYTES {
        return None;
    }
    let decoder = png::Decoder::new(Cursor::new(&bytes));
    let reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width == 0 || info.height == 0 || info.width > 1024 || info.height > 1024 {
        return None;
    }
    Some(format!("data:image/png;base64,{}", STANDARD.encode(&bytes)))
}

fn list_world_datapacks(world_dir: &Path) -> Vec<String> {
    let Ok(dir) = existing_child(world_dir, OsStr::new("datapacks")) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() || (kind.is_file() && name.to_ascii_lowercase().ends_with(".zip")) {
            names.push(name);
        }
    }
    names.sort();
    names
}

#[derive(Default)]
struct LevelMeta {
    level_name: Option<String>,
    last_played_ms: Option<i64>,
    version: Option<String>,
    game_mode: Option<String>,
}

fn read_level_meta(path: &Path) -> LevelMeta {
    let Ok(raw) = read_bounded_level_dat(path) else {
        return LevelMeta::default();
    };
    parse_level_nbt(&raw).unwrap_or_default()
}

fn read_bounded_level_dat(path: &Path) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    if file.metadata()?.len() > MAX_LEVEL_DAT_BYTES as u64 {
        return Err(invalid("level.dat 文件过大。"));
    }
    let mut raw = Vec::new();
    file.take(MAX_LEVEL_DAT_BYTES as u64 + 1)
        .read_to_end(&mut raw)?;
    if raw.len() > MAX_LEVEL_DAT_BYTES {
        return Err(invalid("level.dat 文件过大。"));
    }
    if raw.starts_with(&[0x1f, 0x8b]) {
        let mut decoder = GzDecoder::new(Cursor::new(&raw));
        let mut out = Vec::new();
        decoder
            .by_ref()
            .take(MAX_LEVEL_DAT_BYTES as u64 + 1)
            .read_to_end(&mut out)?;
        if out.len() > MAX_LEVEL_DAT_BYTES {
            return Err(invalid("level.dat 解压后过大。"));
        }
        Ok(out)
    } else {
        Ok(raw)
    }
}

struct NbtReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> NbtReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    }

    fn i32(&mut self) -> Option<i32> {
        let b = self.take(4)?;
        Some(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i64(&mut self) -> Option<i64> {
        let b = self.take(8)?;
        Some(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn string(&mut self) -> Option<String> {
        let len = usize::from(self.u16()?);
        let bytes = self.take(len)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    fn skip_payload(&mut self, tag: u8, depth: usize) -> Option<()> {
        if depth > 64 {
            return None;
        }
        match tag {
            1 => {
                self.take(1)?;
            }
            2 => {
                self.take(2)?;
            }
            3 | 5 => {
                self.take(4)?;
            }
            4 | 6 => {
                self.take(8)?;
            }
            7 => {
                let len = usize::try_from(self.i32()?).ok()?;
                self.take(len)?;
            }
            8 => {
                let len = usize::from(self.u16()?);
                self.take(len)?;
            }
            9 => {
                let elem_tag = self.u8()?;
                let len = usize::try_from(self.i32()?).ok()?;
                for _ in 0..len {
                    self.skip_payload(elem_tag, depth + 1)?;
                }
            }
            10 => loop {
                let child_tag = self.u8()?;
                if child_tag == 0 {
                    break;
                }
                let name_len = usize::from(self.u16()?);
                self.take(name_len)?;
                self.skip_payload(child_tag, depth + 1)?;
            },
            11 => {
                let len = usize::try_from(self.i32()?).ok()?;
                self.take(len.checked_mul(4)?)?;
            }
            12 => {
                let len = usize::try_from(self.i32()?).ok()?;
                self.take(len.checked_mul(8)?)?;
            }
            _ => return None,
        }
        Some(())
    }
}

fn parse_level_nbt(bytes: &[u8]) -> Option<LevelMeta> {
    let mut reader = NbtReader::new(bytes);
    if reader.u8()? != 10 {
        return None;
    }
    let _root_name = reader.string()?;
    let mut meta = LevelMeta::default();
    loop {
        let tag = reader.u8()?;
        if tag == 0 {
            break;
        }
        let name = reader.string()?;
        if tag == 10 && name == "Data" {
            parse_data_compound(&mut reader, &mut meta)?;
            return Some(meta);
        }
        reader.skip_payload(tag, 1)?;
    }
    Some(meta)
}

fn parse_data_compound(reader: &mut NbtReader<'_>, meta: &mut LevelMeta) -> Option<()> {
    loop {
        let tag = reader.u8()?;
        if tag == 0 {
            break;
        }
        let name = reader.string()?;
        match (tag, name.as_str()) {
            (8, "LevelName") => meta.level_name = Some(reader.string()?),
            (4, "LastPlayed") => {
                let value = reader.i64()?;
                if value > 0 {
                    meta.last_played_ms = Some(value);
                }
            }
            (3, "GameType") => {
                let mode = match reader.i32()? {
                    0 => "survival",
                    1 => "creative",
                    2 => "adventure",
                    3 => "spectator",
                    _ => "",
                };
                if !mode.is_empty() {
                    meta.game_mode = Some(mode.into());
                }
            }
            (10, "Version") => loop {
                let sub_tag = reader.u8()?;
                if sub_tag == 0 {
                    break;
                }
                let sub_name = reader.string()?;
                if sub_tag == 8 && sub_name == "Name" {
                    meta.version = Some(reader.string()?);
                } else {
                    reader.skip_payload(sub_tag, 2)?;
                }
            },
            _ => reader.skip_payload(tag, 1)?,
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    fn nbt_string(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(&(s.len() as u16).to_be_bytes());
        buf.extend_from_slice(s.as_bytes());
    }

    fn sample_level_dat(
        level_name: &str,
        last_played_ms: i64,
        game_type: i32,
        version: &str,
    ) -> Vec<u8> {
        let mut nbt = Vec::new();
        nbt.push(10); // root compound
        nbt_string(&mut nbt, "");
        nbt.push(10); // Data compound
        nbt_string(&mut nbt, "Data");
        nbt.push(8); // LevelName
        nbt_string(&mut nbt, "LevelName");
        nbt_string(&mut nbt, level_name);
        nbt.push(4); // LastPlayed
        nbt_string(&mut nbt, "LastPlayed");
        nbt.extend_from_slice(&last_played_ms.to_be_bytes());
        nbt.push(3); // GameType
        nbt_string(&mut nbt, "GameType");
        nbt.extend_from_slice(&game_type.to_be_bytes());
        nbt.push(10); // Version compound
        nbt_string(&mut nbt, "Version");
        nbt.push(8);
        nbt_string(&mut nbt, "Name");
        nbt_string(&mut nbt, version);
        nbt.push(0); // end Version
        nbt.push(0); // end Data
        nbt.push(0); // end root

        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&nbt).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn preview_worlds_parses_nbt_icon_and_datapacks() {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().canonicalize().unwrap();
        assert!(preview_worlds(&game).unwrap().is_empty());

        let w1 = game.join("saves/world_a");
        fs::create_dir_all(w1.join("datapacks/folder_pack")).unwrap();
        fs::write(w1.join("datapacks/alpha.zip"), b"zip").unwrap();
        fs::write(w1.join("datapacks/.hidden.zip"), b"hidden").unwrap();
        fs::write(
            w1.join("level.dat"),
            sample_level_dat("我的生存世界", 1_735_000_000_000, 0, "1.21.4"),
        )
        .unwrap();
        // Write a tiny valid 1x1 PNG icon
        let mut icon = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut icon, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[0, 128, 255, 255]).unwrap();
        }
        fs::write(w1.join("icon.png"), &icon).unwrap();

        let w2 = game.join("saves/world_fallback");
        fs::create_dir_all(&w2).unwrap();
        fs::write(w2.join("level.dat"), b"not-valid-nbt").unwrap();

        let worlds = preview_worlds(&game).unwrap();
        assert_eq!(worlds.len(), 2);
        let parsed = worlds.iter().find(|w| w.folder == "world_a").unwrap();
        assert_eq!(parsed.name, "我的生存世界");
        assert_eq!(parsed.version, "1.21.4");
        assert_eq!(parsed.game_mode, "survival");
        assert!(parsed.last_played.is_some());
        assert!(
            parsed
                .icon
                .as_deref()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        assert_eq!(parsed.datapacks, vec!["alpha.zip", "folder_pack"]);

        let fallback = worlds
            .iter()
            .find(|w| w.folder == "world_fallback")
            .unwrap();
        assert_eq!(fallback.name, "world_fallback");
        assert!(fallback.icon.is_none());

        assert!(
            world_datapacks_dir(&game, "world_a", false)
                .unwrap()
                .is_dir()
        );
        assert!(world_datapacks_dir(&game, "../escape", true).is_err());
        assert!(world_datapacks_dir(&game, "missing", true).is_err());
    }

    #[test]
    fn scoped_round_trip_does_not_overwrite_or_escape() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let game = directory(&root, "game").unwrap();
        let other = directory(&root, "other").unwrap();
        assert!(list(&root, &game).unwrap().is_empty());
        assert!(!root.join("backups").exists());
        let world = game.join("saves/世界");
        fs::create_dir_all(world.join("region")).unwrap();
        fs::write(world.join("level.dat"), "old").unwrap();
        fs::write(world.join("region/r.mca"), "chunk").unwrap();
        let (id, n) = backup(&root, &game).unwrap();
        assert_eq!(n, 1);
        assert_eq!(list(&root, &game).unwrap()[0].worlds, ["世界"]);
        assert!(list(&root, &other).unwrap().is_empty());
        assert!(restore(&root, &other, &id, "世界").is_err());
        assert!(restore(&root, &game, &id, "../世界").is_err());
        assert!(restore(&root, &game, "../other", "世界").is_err());
        fs::write(world.join("level.dat"), "new").unwrap();
        let name = restore(&root, &game, &id, "世界").unwrap();
        assert_ne!(name, "世界");
        let copy = game.join("saves").join(name);
        assert_eq!(fs::read_to_string(copy.join("level.dat")).unwrap(), "old");
        assert_eq!(
            fs::read_to_string(copy.join("region/r.mca")).unwrap(),
            "chunk"
        );
        assert_eq!(fs::read_to_string(world.join("level.dat")).unwrap(), "new");
    }
}
