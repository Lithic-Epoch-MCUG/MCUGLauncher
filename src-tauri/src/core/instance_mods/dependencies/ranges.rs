//! 只报告可确定的不匹配。无法解释的自定义版本交由加载器判断。
use semver::{Version, VersionReq};

fn parse(raw: &str) -> Option<Version> {
    let mut s = raw.trim().split('+').next()?.to_owned();
    if !s.contains('-') {
        for _ in s.matches('.').count()..2 {
            s.push_str(".0")
        }
    }
    Version::parse(&s).ok()
}

pub(super) fn matches(version: &str, range: &str) -> Option<bool> {
    let v = parse(version)?;
    let range = range.trim();
    if range == "*" || range.eq_ignore_ascii_case("x") {
        return Some(true);
    }
    if range.starts_with(['[', '(']) && range.ends_with([']', ')']) {
        let inner = &range[1..range.len() - 1];
        let Some((a, b)) = inner.split_once(',') else {
            return Some(v == parse(inner)?);
        };
        let low = a.trim().is_empty()
            || if range.starts_with('[') {
                v >= parse(a)?
            } else {
                v > parse(a)?
            };
        let high = b.trim().is_empty()
            || if range.ends_with(']') {
                v <= parse(b)?
            } else {
                v < parse(b)?
            };
        return Some(low && high);
    }
    for part in range.split_whitespace() {
        let ok = if part.starts_with(['~', '^']) || part.contains(['x', 'X', '*']) {
            VersionReq::parse(part).ok()?.matches(&v)
        } else {
            let raw = part.trim_start_matches(['<', '>', '=']);
            let rhs = parse(raw)?;
            match &part[..part.len() - raw.len()] {
                ">" => v > rhs,
                ">=" => v >= rhs,
                "<" => v < rhs,
                "<=" => v <= rhs,
                "" | "=" => v == rhs,
                _ => return None,
            }
        };
        if !ok {
            return Some(false);
        }
    }
    Some(true)
}

#[test]
fn loader_ranges() {
    for range in [">=1.2 <2", "[1.2,2)", "[1.2,)", "1.x", "^1.1", "[1.2.0]"] {
        assert_eq!(matches("1.2.0+build", range), Some(true));
        assert_eq!(matches("0.9", range), Some(false));
    }
    assert_eq!(matches("custom", "[1,2)"), None);
    assert_eq!(matches("1.0.0-beta", "*"), Some(true));
}
