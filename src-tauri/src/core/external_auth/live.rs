//! 显式指定测试账号来源，测试输出不包含凭据。
use super::*;
use crate::core::microsoft::store::{CredentialStore, load_accounts};
use std::{env, path::PathBuf};

#[test]
#[ignore = "使用指定配置目录中的真实外置账号，可能更新已保存的凭据"]
fn live_external_session() {
    let directory = PathBuf::from(env::var_os("MCUGL_TEST_EXTERNAL_DIR").unwrap());
    let root = env::var("MCUGL_TEST_EXTERNAL_ROOT").unwrap();
    let accounts = load_accounts(&directory).unwrap();
    let matches: Vec<_> = accounts
        .iter()
        .filter(|a| a.kind == "external" && a.api_url.as_deref() == Some(&root))
        .collect();
    assert_eq!(matches.len(), 1);
    let account = matches[0];
    let credentials = CredentialStore::new(&directory);
    let profile = launch::resolve_profile(&directory, &credentials, account).unwrap();
    assert!(profile.uuid == account.uuid && profile.name == account.player);
}

#[test]
#[ignore = "阻断本次请求的 GitHub 来源，通过官方备用地址下载真实组件"]
fn live_external_fallback() {
    let directory = tempfile::tempdir().unwrap();
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .build()
        .unwrap();
    let jar = injector::fallback_test_jar(directory.path(), &client).unwrap();
    assert!(jar.is_file());
    std::fs::write(&jar, b"corrupt").unwrap();
    injector::fallback_test_jar(directory.path(), &client).unwrap();
    assert!(std::fs::metadata(jar).unwrap().len() > 7);
}
