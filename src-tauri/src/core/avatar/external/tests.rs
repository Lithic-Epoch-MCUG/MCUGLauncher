use super::*;

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut writer = png::Encoder::new(&mut bytes, 64, 32)
            .write_header()
            .unwrap();
        writer.write_image_data(&[0; 64 * 32]).unwrap();
    }
    bytes
}

#[test]
fn checks_both_profile_ids_and_reads_cape() {
    let id = Uuid::new_v4();
    let profile = |outer: Uuid, inner: Uuid| {
        let payload = serde_json::json!({"profileId":inner.simple().to_string(),"textures":{
            "SKIN":{"url":"https://example.org/s","metadata":{"model":"slim"}},
            "CAPE":{"url":"https://example.org/c"}
        }});
        serde_json::from_value(serde_json::json!({"id":outer.to_string(),"name":"Alex","properties":[{"name":"textures","value":STANDARD.encode(payload.to_string())}]})).unwrap()
    };
    assert!(links(profile(id, Uuid::new_v4()), id).is_err());
    assert!(links(profile(Uuid::new_v4(), id), id).is_err());
    let result = links(profile(id, id), id).unwrap();
    assert_eq!(result.cape.unwrap().url, "https://example.org/c");
    assert_eq!(
        result.skin.unwrap().metadata.unwrap().model.as_deref(),
        Some("slim")
    );
}

#[test]
fn partial_failure_keeps_only_the_failed_texture() {
    let old = Textures {
        skin: Some("skin".into()),
        cape: Some("cape".into()),
        slim: true,
    };
    let (updated, complete) = merge(&old, false, Err(Error::Network), Ok(None));
    assert!(!complete);
    assert_eq!(updated.skin, old.skin);
    assert!(updated.slim);
    assert!(updated.cape.is_none());
    let (updated, complete) = merge(
        &old,
        false,
        Ok(Some("new".into())),
        Err(Error::InvalidResponse),
    );
    assert!(!complete);
    assert_eq!(updated.cape, old.cape);
    assert!(!updated.slim);
}

#[test]
fn stale_fallback_is_isolated_and_removal_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a/player.json");
    let bytes = png();
    assert!(validate(&bytes[..33]).is_err());
    let image = encode_png_data_url(&bytes);
    let old = Textures {
        skin: Some(image.clone()),
        cape: Some(image.clone()),
        slim: true,
    };
    let cache = ExternalCache::default();
    assert!(
        !cache
            .resolve(&path, false, |_| Some((old, true)))
            .avatar("Alex")
            .fallback
    );
    assert!(
        cache
            .resolve(&dir.path().join("b/player.json"), false, |_| None)
            .avatar("Alex")
            .fallback
    );
    let cache = ExternalCache::default();
    assert_eq!(
        cache.resolve(&path, false, |_| panic!()).cape,
        Some(image.clone())
    );
    assert_eq!(cache.resolve(&path, true, |_| None).skin, Some(image));
    assert!(cache.resolve(&path, false, |_| panic!()).slim);
    cache.resolve(&path, true, |_| Some((Textures::default(), true)));
    assert!(
        ExternalCache::default()
            .resolve(&path, false, |_| panic!())
            .cape
            .is_none()
    );
}

#[test]
#[ignore = "需要本机已配置的外置账号和可用的公开皮肤"]
fn live_skin() {
    let dir = std::env::var_os("MCUGL_TEST_EXTERNAL_DIR").unwrap();
    let account = crate::core::microsoft::store::load_accounts(Path::new(&dir))
        .unwrap()
        .into_iter()
        .find(|a| {
            a.kind == "external"
                && a.api_url.as_deref() == Some("https://skin.mualliance.ltd/api/yggdrasil")
        })
        .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let data = AvatarCache::default().external_textures(&account, temp.path(), true);
    assert!(data.skin.is_some());
    assert!(!data.avatar(&account.player).fallback);
}
