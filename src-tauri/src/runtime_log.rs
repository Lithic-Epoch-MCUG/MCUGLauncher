//! 在写入内存日志前遮盖常见认证字段及下载链接中的临时签名。
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn sanitize(message: &str) -> String {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)(https?://)(?:[^\s/?#@]+@)?([^\s?#"<>]+)(?:[?#][^\s"<>]*)?"#).unwrap()
    });
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r#"(?i)(\b(?:authorization|proxy-authorization|cookie|set-cookie)\b["']?"#,
            r#"[ \t]*[:=][ \t]*)[^\r\n]+|"#,
            r#"(\b(?:bearer|access[_-]?token|refresh[_-]?token|id[_-]?token|"#,
            r#"client[_-]?secret|password|admin[_-]?key|community[_-]?key|api[_-]?key|token)"#,
            r#"\b["']?(?:[ \t]*[:=][ \t]*|[ \t]+))"#,
            r#"(?:"[^"\r\n]*"|'[^'\r\n]*'|[^\s,;}&]+)"#,
        ))
        .unwrap()
    });
    let text = URL.replace_all(message, "$1$2");
    SECRET.replace_all(&text, "$1$2[redacted]").into_owned()
}

#[test]
fn logs_do_not_retain_credentials_or_signed_urls() {
    let mut data = crate::runtime::Data::new();
    data.log("Authorization: Bearer hidden1\n--accessToken hidden2\nhttps://user:hidden3@host/file?sig=hidden4#hidden5");
    data.log(r#"{"refresh_token":"hidden6","adminKey":"hidden7 words"} password=hidden8"#);
    let log = data.read_log();
    assert!(!log.contains("hidden"));
    assert!(log.contains("https://host/file"));
    assert!(log.contains("[redacted]"));
    assert_eq!(sanitize("下载 12/50，HTTP 403"), "下载 12/50，HTTP 403");
}
