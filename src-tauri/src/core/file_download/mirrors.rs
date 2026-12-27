//! 只为可校验的公开文件替换已知源，避免转发自定义地址和签名参数。
use std::{
    collections::HashMap,
    io,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

// 按资源路径前缀分别统计，只保留公开候选源的近期吞吐量，不记录具体文件或 URL。
#[derive(Clone, Copy)]
struct Sample {
    rate: f64,
    at: Instant,
}
static SPEED: LazyLock<Mutex<HashMap<&'static str, Sample>>> = LazyLock::new(Default::default);
const TTL: Duration = Duration::from_secs(300);

fn source(url: &str) -> Option<&'static str> {
    PAIRS
        .iter()
        .flat_map(|&(a, b)| [a, b])
        .find(|prefix| url.starts_with(prefix))
}
pub(super) fn record(url: &str, size: u64, elapsed: Duration) {
    if size < 256 * 1024 || elapsed < Duration::from_millis(40) || url.contains(['?', '#']) {
        return;
    }
    let Some(key) = source(url) else { return };
    let now = Instant::now();
    let mut speed = SPEED.lock().unwrap();
    let mut rate = size as f64 / elapsed.as_secs_f64();
    if let Some(old) = speed.get(key).filter(|s| now.duration_since(s.at) < TTL) {
        let weight = if size < 8 * 1024 * 1024 { 0.15 } else { 0.4 };
        rate = old.rate * (1.0 - weight) + rate * weight;
    }
    speed.insert(key, Sample { rate, at: now });
}

fn prefer(primary: Option<Sample>, other: Option<Sample>, now: Instant) -> bool {
    let (Some(a), Some(b)) = (primary, other) else {
        return false;
    };
    now.duration_since(a.at) < TTL && now.duration_since(b.at) < TTL && b.rate > a.rate * 1.25
}
fn faster(url: &str, other: &str) -> bool {
    let speed = SPEED.lock().unwrap();
    let lookup = |s: &str| source(s).and_then(|key| speed.get(key).copied());
    prefer(lookup(url), lookup(other), Instant::now())
}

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
    let alternate = alternate(url);
    let Some(other) = alternate.as_deref() else {
        return download(url);
    };
    let (first, second) = if super::control::remaining(other).is_none()
        && (super::control::remaining(url).is_some() || faster(url, other))
    {
        (other, url)
    } else {
        (url, other)
    };
    download(first).or_else(|error| {
        let remote = super::download_can_retry(&error)
            || (error.kind() == io::ErrorKind::WouldBlock
                && super::control::remaining(first).is_some())
            || error.kind() == io::ErrorKind::InvalidData
            || error
                .get_ref()
                .and_then(|e| e.downcast_ref::<reqwest::Error>())
                .and_then(|e| e.status())
                .is_some_and(|status| matches!(status.as_u16(), 403 | 404 | 410));
        if remote {
            return download(second);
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

#[test]
fn switches_only_with_fresh_and_meaningfully_faster_samples() {
    let now = Instant::now();
    let sample = |rate| Some(Sample { rate, at: now });
    assert!(!prefer(None, sample(20.0), now));
    assert!(!prefer(sample(10.0), sample(12.0), now));
    assert!(prefer(sample(10.0), sample(15.0), now));
    assert!(!prefer(sample(10.0), sample(15.0), now + TTL));
}

#[test]
fn measured_medium_files_route_to_faster_public_source() {
    let primary = "https://piston-meta.mojang.com/v1/packages/speed/index.json";
    let mirror = alternate(primary).unwrap();
    record(primary, 512 * 1024, Duration::from_millis(500));
    record(&mirror, 512 * 1024, Duration::from_millis(100));
    let chosen = with_fallback(primary, |url| Ok(url.to_owned())).unwrap();
    let mut speed = SPEED.lock().unwrap();
    speed.remove(source(primary).unwrap());
    speed.remove(source(&mirror).unwrap());
    drop(speed);
    assert_eq!(chosen, mirror);
}
