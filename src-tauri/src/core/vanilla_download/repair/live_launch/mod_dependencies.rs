//! 使用已安装的加载器和原版资源，所有写入均在临时目录。只运行明确列出的测试组合。
use super::*;
use crate::core::{
    file_download::task,
    instance_mods::{dependencies::Inventory, game_dir},
    mod_sources::{self, ContentKind, dependencies, modrinth, records, updates},
};

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "需要 MCUGL_TEST_GAME_ROOT、MCUGL_TEST_PROFILE、MCUGL_TEST_JAVA 和图形环境，联网安装并运行模组"]
fn live_launch_with_dependencies() -> io::Result<()> {
    let spec = env::var("MCUGL_TEST_PROFILE").unwrap();
    let (game, loader, version_id, slug, mod_id, library) = match spec.as_str() {
        "forge" => (
            "1.20.1",
            "forge",
            "1.20.1-forge-47.4.32",
            "waystones",
            "waystones",
            "balm",
        ),
        "neoforge" => (
            "1.21.8",
            "neoforge",
            "neoforge-21.8.57",
            "waystones",
            "waystones",
            "balm",
        ),
        "quilt" => (
            "1.21.8",
            "quilt",
            "quilt-loader-0.30.2-1.21.8",
            "reeses-sodium-options",
            "reeses-sodium-options",
            "sodium",
        ),
        "fabric" => (
            "26.3",
            "fabric",
            "fabric-loader-0.20.1-26.3",
            "sodium-extra",
            "sodium-extra",
            "sodium",
        ),
        _ => return Err(invalid("未知测试加载器")),
    };
    let source = PathBuf::from(env::var_os("MCUGL_TEST_GAME_ROOT").unwrap());
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let java_path = env::var("MCUGL_TEST_JAVA").unwrap();
    let (_, java, _) = copy_base(root, game, Some(&java_path))?;
    let dir = root.join("versions").join(version_id);
    fs::create_dir_all(dir.join("mods"))?;
    let profile = Path::new("versions")
        .join(version_id)
        .join(format!("{version_id}.json"));
    fs::copy(source.join(&profile), root.join(&profile))?;
    copy_tree(&source.join("libraries"), &root.join("libraries"))?;
    let version = VersionProfile::resolve(&root.join("versions"), version_id)?;
    let target = game_dir(&dir)?;
    let client = mod_sources::client().map_err(io::Error::other)?;
    let main = task::block_on(modrinth::versions(
        &client,
        slug,
        game,
        loader,
        ContentKind::Mod,
    ))
    .map_err(io::Error::other)?
    .into_iter()
    .find(|v| v.version_type == "release")
    .ok_or_else(|| invalid("缺少主模组"))?;
    let mut plan = dependencies::resolve(&target, &main, game, loader)?;
    assert!(!plan.missing.is_empty());
    plan.missing.push(main.clone());
    for v in &plan.missing {
        eprintln!("安装 {}", v.file.filename)
    }
    let files = updates::stage_versions(
        &mod_sources::download_client().map_err(io::Error::other)?,
        &target,
        &plan.missing.iter().collect::<Vec<_>>(),
        |_| Ok(()),
    )?;
    dependencies::commit(root, version_id, &target, loader, &plan, files)?;
    let installed = records::list(root, version_id)?;
    assert_eq!(installed.len(), plan.missing.len());
    for entry in installed {
        entry.verify(&target)?;
        if loader == "quilt" {
            task::block_on(updates::lookup(&client, &entry, game, loader))
                .map_err(io::Error::other)?;
        }
    }
    assert!(
        Inventory::scan(&target, loader)?
            .problems()
            .next()
            .is_none()
    );
    let check = |log: &str| {
        let log = log.to_ascii_lowercase();
        for name in [mod_id, library] {
            if !log.lines().any(|line| {
                line.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
                    .any(|word| word == name)
            }) {
                return Err(io::Error::other(format!("未在日志中确认加载 {name}")));
            }
        }
        Ok(())
    };
    launch_checked(root, &version, &java, loader, check)?;
    // 同一实例再次启动，验证已安装依赖可以复用。
    assert!(
        dependencies::resolve(&target, &main, game, loader)?
            .missing
            .is_empty()
    );
    launch_checked(root, &version, &java, &format!("{loader}-restart"), check)
}
