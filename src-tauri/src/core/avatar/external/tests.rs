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

fn success(image: &str) -> Updates {
    Updates {
        skin: Ok(Some(image.into())),
        cape: Ok(Some(image.into())),
        slim: true,
    }
}

#[test]
fn stale_fallback_is_isolated_and_removal_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a/player.json");
    let bytes = png();
    assert!(validate(&bytes[..33]).is_err());
    let image = encode_png_data_url(&bytes);
    let cache = ExternalCache::default();
    assert!(
        !cache
            .resolve(&path, false, |_| Some(success(&image)))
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
    cache.resolve(&path, true, |_| {
        Some(Updates {
            skin: Err(Error::Network),
            cape: Ok(None),
            slim: false,
        })
    });
    let restored = ExternalCache::default().resolve(&path, false, |_| panic!());
    assert!(restored.cape.is_none());
    assert!(restored.slim);
    assert!(restored.skin.is_some());
}

#[tokio::test]
async fn slow_texture_does_not_discard_peer() {
    use std::io::{BufRead, BufReader, Write};
    for slow_skin in [false, true] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (release, wait) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for line in BufReader::new(&stream).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 512\r\n\r\npartial")
                .unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
        });
        let response = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{addr}"))
            .send()
            .await
            .unwrap();
        let slow = async {
            external_auth::limited_body(response, MAX_SKIN_BYTES)
                .await
                .map(|_| None)
        };
        let fast = async { Ok(Some(encode_png_data_url(&png()))) };
        let limit = Duration::from_millis(50);
        let (skin, cape) = if slow_skin {
            download_pair(limit, slow, fast).await
        } else {
            download_pair(limit, fast, slow).await
        };
        let (slow, fast) = if slow_skin {
            (skin, cape)
        } else {
            (cape, skin)
        };
        assert_eq!(slow, Err(Error::Network));
        assert!(fast.unwrap().is_some());
        release.send(()).unwrap();
        server.join().unwrap();
    }
}

#[test]
fn partial_cache_survives_process_restart() {
    const KEY: &str = "MCUGL_EXTERNAL_CACHE_CHILD";
    let image = encode_png_data_url(&png());
    if let Some(path) = std::env::var_os(KEY) {
        let restored = ExternalCache::default()
            .resolve(Path::new(&path), false, |_| panic!("重启后不应立即重试"));
        assert_eq!(restored.skin, Some(image));
        assert!(!restored.slim);
        assert!(restored.cape.is_none());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("player.json");
    ExternalCache::default().resolve(&path, false, |_| {
        Some(Updates {
            skin: Ok(Some(image.clone())),
            cape: Err(Error::Network),
            slim: false,
        })
    });
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "core::avatar::external::tests::partial_cache_survives_process_restart",
        ])
        .env(KEY, &path)
        .status()
        .unwrap();
    assert!(status.success());
    let mut snapshot = Snapshot::read(&path).unwrap();
    assert!(snapshot.skin_due > snapshot.cape_due);
    snapshot.cape_due = 0;
    fs::write(&path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    let updated = ExternalCache::default().resolve(&path, false, |pending| {
        assert!(!pending.skin && pending.cape);
        Some(Updates {
            skin: Ok(None),
            cape: Ok(Some(image.clone())),
            slim: true,
        })
    });
    assert_eq!(updated.skin, Some(image.clone()));
    assert_eq!(updated.cape, Some(image));
    assert!(!updated.slim);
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
