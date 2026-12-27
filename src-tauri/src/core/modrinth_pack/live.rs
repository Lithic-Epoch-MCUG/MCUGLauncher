//! 真实整合包差异升级测试，仅写入独立临时目录。
use super::*;
use std::time::Instant;

#[test]
#[ignore = "需要 MCUGL_PACK_OLD、MCUGL_PACK_NEW 两份真实 mrpack 文件和网络"]
fn live_large_pack_upgrade() -> io::Result<()> {
    let open =
        |key: &str| Archive::open(Path::new(&std::env::var_os(key).expect("缺少测试包路径")));
    let mut old = open("MCUGL_PACK_OLD")?;
    let mut new = open("MCUGL_PACK_NEW")?;
    assert_ne!(old.fingerprint, new.fingerprint);
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    let src = base.join("old");
    let dst = base.join("new");
    fs::create_dir(&src)?;
    fs::create_dir(&dst)?;
    let selected = HashSet::new();
    let report = |phase: &str, progress: Option<(u64, u64)>| {
        if let Some((done, total)) = progress
            && phase == "downloadingPack"
            && (done % 25 == 0 || done == total)
        {
            eprintln!("{phase} {done}/{total}");
        }
        Ok(())
    };
    let start = Instant::now();
    for attempt in 1..=3 {
        match old.download_files(&src, false, None, &selected, &report) {
            Ok(_) => break,
            Err(err) if attempt < 3 => eprintln!("旧版下载重试 {attempt}: {err}"),
            Err(err) => return Err(err),
        }
    }
    old.extract_overrides(&src, &report)?;
    eprintln!("旧版安装完成 {:?}", start.elapsed());
    let settings = src.join("config/mcugl-test.ini");
    fs::create_dir_all(settings.parent().unwrap())?;
    fs::write(&settings, "user")?;
    let start = Instant::now();
    let reused = new.download_files(&dst, false, Some(&src), &selected, &report)?;
    let total = new
        .manifest
        .files
        .iter()
        .filter(|f| !f.is_optional())
        .count();
    eprintln!(
        "新版必需文件 {total}，复用 {reused}，下载 {}",
        total - reused
    );
    assert!(reused > 0);
    eprintln!("新版传输耗时 {:?}", start.elapsed());
    for file in new.manifest.files.iter().filter(|f| !f.is_optional()) {
        file.verify_sha512(File::open(dst.join(pack_path(&file.path)?))?)?;
    }
    new.extract_overrides(&dst, &report)?;
    upgrade::preserve_settings(&src, &dst)?;
    assert_eq!(fs::read(&settings)?, b"user");
    assert_eq!(fs::read(dst.join("config/mcugl-test.ini"))?, b"user");
    assert!(fs::read_dir(&src)?.count() > 0);
    eprintln!("升级完成 {:?}", start.elapsed());
    Ok(())
}
