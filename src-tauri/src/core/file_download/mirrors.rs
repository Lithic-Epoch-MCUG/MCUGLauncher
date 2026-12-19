//! 只为可校验的公开文件替换已知源，避免转发自定义地址和签名参数。
use std::io;

const PAIRS: &[(&str, &str)] = &[
    (
        "https://resources.download.minecraft.net/",
        "https://bmclapi2.bangbang93.com/assets/",
    ),
    (
        "https://libraries.minecraft.net/",
        "https://bmclapi2.bangbang93.com/libraries/",
    ),
    (
        "https://piston-data.mojang.com/v1/objects/",
        "https://bmclapi2.bangbang93.com/v1/objects/",
    ),
    (
        "https://piston-meta.mojang.com/v1/packages/",
        "https://bmclapi2.bangbang93.com/v1/packages/",
    ),
    (
        "https://edge.forgecdn.net/files/",
        "https://mediafilez.forgecdn.net/files/",
    ),
];

pub(super) fn alternate(url: &str) -> Option<String> {
    if url.contains(['?', '#', '\\']) {
        return None;
    }
    // 旧清单使用 /maven/；官方库优先映射至独立的 /libraries/ 端点。
    let legacy = url
        .strip_prefix("https://bmclapi2.bangbang93.com/maven/")
        .map(|path| format!("https://bmclapi2.bangbang93.com/libraries/{path}"));
    let url = legacy.as_deref().unwrap_or(url);
    PAIRS.iter().find_map(|&(a, b)| {
        let (prefix, path) = url
            .strip_prefix(a)
            .map(|p| (b, p))
            .or_else(|| url.strip_prefix(b).map(|p| (a, p)))?;
        if path.split('/').any(|part| {
            matches!(part, "" | "." | "..") || part.to_ascii_lowercase().contains("%2e")
        }) {
            return None;
        }
        Some(format!("{prefix}{path}"))
    })
}

pub(super) fn with_fallback<T>(
    url: &str,
    mut download: impl FnMut(&str) -> io::Result<T>,
) -> io::Result<T> {
    download(url).or_else(|error| {
        let remote = super::download_can_retry(&error)
            || (error.kind() == io::ErrorKind::WouldBlock
                && super::control::remaining(url).is_some())
            || error.kind() == io::ErrorKind::InvalidData
            || error
                .get_ref()
                .and_then(|e| e.downcast_ref::<reqwest::Error>())
                .and_then(|e| e.status())
                .is_some_and(|status| matches!(status.as_u16(), 403 | 404 | 410));
        if remote && let Some(other) = alternate(url) {
            return download(&other);
        }
        Err(error)
    })
}

#[test]
fn switches_once_only_for_public_files_and_remote_failures() {
    let url = "https://libraries.minecraft.net/a/b.jar";
    let other = "https://bmclapi2.bangbang93.com/libraries/a/b.jar";
    assert_eq!(
        alternate("https://bmclapi2.bangbang93.com/maven/a/b.jar").as_deref(),
        Some(url)
    );
    assert_eq!(alternate(other).as_deref(), Some(url));
    for bad in [
        "https://libraries.minecraft.net.evil/a",
        "https://libraries.minecraft.net/a?key=x",
        "https://libraries.minecraft.net/../a",
        "https://cdn.modrinth.com/a",
    ] {
        assert!(alternate(bad).is_none());
    }
    for kind in [
        io::ErrorKind::TimedOut,
        io::ErrorKind::InvalidData,
        io::ErrorKind::PermissionDenied,
    ] {
        let mut calls = Vec::new();
        let result = with_fallback(url, |u| {
            calls.push(u.to_owned());
            if u == url {
                Err(io::Error::from(kind))
            } else {
                Ok(())
            }
        });
        if kind == io::ErrorKind::PermissionDenied {
            assert!(result.is_err());
            assert_eq!(calls, [url]);
        } else {
            assert!(result.is_ok());
            assert_eq!(calls, [url, other]);
        }
    }
}
