//! 回环 HTTP 模拟发布端，验证下载次数、失败回退和删除语义。
use super::{Config, Update, digest, sources};

use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

async fn sync(config: Config, dir: std::path::PathBuf) -> Update {
    super::sync(config, dir).await.unwrap()
}

#[derive(Default)]
struct Routes {
    responses: HashMap<String, String>,
    requests: Vec<String>,
}

struct Server {
    base: String,
    routes: Arc<Mutex<Routes>>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes = Arc::new(Mutex::new(Routes::default()));
        let shared = routes.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    break;
                };
                let mut line = String::new();
                let mut reader = BufReader::new(&stream);
                reader.read_line(&mut line).unwrap();
                if line.is_empty() {
                    break;
                }
                let path = line.split_whitespace().nth(1).unwrap().to_owned();
                for header in reader.lines() {
                    if header.unwrap().is_empty() {
                        break;
                    }
                }
                let mut routes = shared.lock().unwrap();
                routes.requests.push(path.clone());
                let (status, body) = match routes.responses.get(&path) {
                    Some(body) => ("200 OK", body.as_str()),
                    None => ("404 Not Found", "missing"),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self { base, routes }
    }

    fn put(&self, path: &str, response: impl ToString) {
        self.routes
            .lock()
            .unwrap()
            .responses
            .insert(path.into(), response.to_string());
    }

    fn config(&self) -> Config {
        self.put(
            "/sources.json",
            json!({"schemaVersion":1,"resources":{
                "announcements":{"primary":format!("{}/missing/",self.base),
                    "mirrors":[format!("{}/news/",self.base)],"publishEndpoint":"never-used"}
            }}),
        );
        Config {
            index: format!("{}/sources.json", self.base),
            ..Default::default()
        }
    }

    fn manifest(&self, files: Value) {
        self.put(
            "/news/manifest.json",
            json!({"schemaVersion":1,"files":files}),
        );
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::net::TcpStream::connect(self.base.trim_start_matches("http://"));
    }
}

fn entry(path: &str, text: &str) -> Value {
    json!({"path":path,"sha256":digest(text.as_bytes()),"size":text.len()})
}

#[tokio::test]
async fn sync_incrementally_and_remove_only_on_valid_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start();
    let cfg = server.config();
    let text = "\u{feff}# preview_title\r\n测试\r\n# tags\r\n公告,更新\r\n# 正文\r\n内容";
    let name = "2026-11-09-example.md";
    server.manifest(json!([entry(name, text), entry("old.md", "旧公告")]));
    server.put("/news/2026-11-09-example.md", text);
    server.put("/news/old.md", "旧公告");
    let refresh = || sync(cfg.clone(), dir.path().into());
    let first = refresh().await;
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let items = first.data.announcements;
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].title, "测试");
    assert_eq!(items[0].tag, "公告 · 更新");
    assert_eq!(items[0].published_at.as_deref(), Some("2026-11-09"));
    assert_eq!(items[0].markdown, "# 正文\n内容");

    server.manifest(json!([entry(name, text), entry("new.md", "更新")]));
    server.put("/news/new.md", "错误");
    let failed = refresh().await;
    assert!(!failed.warnings.is_empty());
    assert_eq!(failed.data.announcements[1].id, "old.md");
    server.put("/news/new.md", "更新");
    let updated = refresh().await;
    assert_eq!(updated.data.announcements[1].id, "new.md");
    assert_eq!(
        server
            .routes
            .lock()
            .unwrap()
            .requests
            .iter()
            .filter(|path| path.ends_with("example.md"))
            .count(),
        1
    );
    for invalid in [
        json!({}),
        json!({"schemaVersion":2,"files":[]}),
        json!({"schemaVersion":1,"files":null}),
    ] {
        server.put("/news/manifest.json", invalid);
        assert_eq!(refresh().await.data.announcements.len(), 2);
    }
    server.manifest(json!([]));
    assert!(refresh().await.data.announcements.is_empty());
    drop(server);
    assert!(refresh().await.data.announcements.is_empty());
}

#[tokio::test]
async fn offline_cache_is_scoped_and_corruption_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start();
    let mut config = server.config();
    server.manifest(json!([entry("test.md", "# 普通标题\n简介")]));
    server.put("/news/test.md", "# 普通标题\n简介");
    let refresh = |cfg| sync(cfg, dir.path().into());
    assert_eq!(
        refresh(config.clone()).await.data.announcements[0].title,
        "普通标题"
    );
    drop(server);
    assert_eq!(
        refresh(config.clone()).await.data.announcements[0].body,
        "简介"
    );
    let original = config.clone();
    config.index.push_str("?other");
    assert!(refresh(config).await.data.announcements.is_empty());
    std::fs::write(original.path(dir.path()), "broken").unwrap();
    assert!(refresh(original).await.data.announcements.is_empty());
    assert!(refresh(Config::default()).await.warnings.is_empty());
}

#[tokio::test]
async fn independent_lists_survive_index_failure() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start();
    let mut cfg = server.config();
    cfg.quotes = format!("{}/quotes.json", server.base);
    cfg.recommendations = format!("{}/items.json", server.base);
    server.put("/sources.json", "<html>");
    server.put(
        "/quotes.json",
        json!([{"id":"1","type":"quote","text":"语录","author":"","source":"","imageUrl":""}]),
    );
    server.put("/items.json",json!([{"id":"a","type":"mod","name":"示例","author":"","description":"","tags":[],"version":"","size":"","url":""}]));
    let first = sync(cfg.clone(), dir.path().into()).await;
    assert!(first.remote_recommendations, "{:?}", first.warnings);
    assert_eq!(first.data.quotes[0].text, "语录");
    server.put("/quotes.json", "invalid");
    server.put("/items.json", json!([]));
    let next = sync(cfg, dir.path().into()).await;
    assert_eq!(next.data.quotes[0].text, "语录");
    assert!(next.data.recommendations.is_empty());
}

#[tokio::test]
async fn probe_requires_valid_content_and_does_not_use_cache() {
    let server = Server::start();
    let cfg = server.config();
    assert!(super::probe(&cfg.index).await.is_err());
    server.manifest(json!([entry("test.md", "正文")]));
    server.put("/news/test.md", "错误");
    assert!(super::probe(&cfg.index).await.is_err());
    server.put("/news/test.md", "正文");
    assert_eq!(super::probe(&cfg.index).await.unwrap(), 1);
    server.manifest(json!([]));
    assert_eq!(super::probe(&cfg.index).await.unwrap(), 0);
}

#[tokio::test]
async fn indexed_lists_and_same_path_replacement() {
    let server = Server::start();
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = server.config();
    server.put(
        "/sources.json",
        json!({"schemaVersion":1,"resources":{
            "announcements":{"primary":format!("{}/news/manifest.json",server.base)},
            "quotes":{"primary":format!("{}/quotes",server.base)},
            "recommendations":{"primary":format!("{}/items",server.base)}
        }}),
    );
    server.put(
        "/quotes",
        json!([{"id":"1","type":"quote","text":"索引","author":"","source":"","imageUrl":""}]),
    );
    server.put("/items", json!([]));
    for text in ["第一版", "第二版"] {
        server.manifest(json!([entry("test.md", text)]));
        server.put("/news/test.md", text);
        let update = sync(cfg.clone(), dir.path().into()).await;
        assert_eq!(update.data.announcements[0].body, text);
        assert_eq!(update.data.quotes[0].text, "索引");
        assert!(update.remote_recommendations);
    }
    cfg.quotes = format!("{}/override", server.base);
    server.put("/override", json!([]));
    let update = sync(cfg, dir.path().into()).await;
    assert!(update.data.quotes.is_empty());
}

#[tokio::test]
async fn malformed_quote_source_does_not_break_announcements() {
    let server = Server::start();
    let cfg = server.config();
    server.put(
        "/sources.json",
        json!({"schemaVersion":1,"resources":{
            "announcements":{"primary":format!("{}/news/",server.base)},
            "quotes":42
        }}),
    );
    server.manifest(json!([entry("test.md", "公告")]));
    server.put("/news/test.md", "公告");
    let dir = tempfile::tempdir().unwrap();
    let result = sync(cfg, dir.path().into()).await;
    assert_eq!(result.data.announcements.len(), 1);
    assert_eq!(result.warnings.len(), 1);
}

#[test]
fn public_index_fallback_never_forwards_credentials() {
    let raw = "https://raw.githubusercontent.com/Sconance/MCUGL-Config/main/sources.json";
    assert_eq!(
        sources::indexes("https://raw.githubusercontent.com/example/project/main/sources.json")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        sources::indexes(raw).unwrap()[1].as_str(),
        "https://gitee.com/Sconance/MCUGL-Config/raw/main/sources.json"
    );
    assert_eq!(
        sources::indexes(&format!("{raw}?token=private"))
            .unwrap()
            .len(),
        1
    );
    for invalid in [
        "http://example.org",
        "file:///example",
        "https://user:pass@example.org",
    ] {
        assert!(sources::parse(invalid).is_err());
    }
}

#[tokio::test]
async fn mcug_open_api_announcements_strip_frontmatter_rewrite_urls_and_cache() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start();
    server.put(
        "/v1",
        json!({
            "service": "MCUG Open API",
            "version": "v1",
            "endpoints": {
                "announcements": "/v1/announcements",
                "recommendations": "/v1/recommendations",
                "quotes": "/v1/quotes"
            }
        }),
    );
    server.put(
        "/v1/announcements",
        json!({
            "items": [{
                "id": "cug-world-showcase",
                "title": "地大世界纪念特辑与玩家投稿专栏开放",
                "body": "欢迎投稿。",
                "tag": "杂谈",
                "author": "MCUG 社团",
                "publishedAt": "2026-04-05",
                "imageUrl": "https://www.mcug.cn/res/pic.png",
                "markdown": "---\ntitle: 地大世界纪念特辑与玩家投稿专栏开放\ntag: 杂谈\n---\n\n正文内容\n\n![地大世界](/res/pic.png)\n\n- 见 [MCUG Wiki](/wiki/首页)\n"
            }],
            "total": 1,
            "updatedAt": "2026-12-29T08:22:17.150Z"
        }),
    );
    server.put(
        "/v1/recommendations",
        json!({
            "items": [{
                "id": "rec-1",
                "type": "shader",
                "name": "Complementary",
                "author": "群友",
                "description": "推荐光影",
                "tags": ["光影"]
            }],
            "total": 1
        }),
    );
    server.put(
        "/v1/quotes",
        json!({
            "items": [{
                "id": "q-1",
                "text": "好好好",
                "author": "社员",
                "imageUrl": "/res/q.png"
            }],
            "total": 1
        }),
    );

    // 直接指向 3 个 Open API 端点
    let direct_cfg = Config {
        index: format!("{}/v1/announcements", server.base),
        recommendations: format!("{}/v1/recommendations", server.base),
        quotes: format!("{}/v1/quotes", server.base),
    };
    assert_eq!(super::probe(&direct_cfg.index).await.unwrap(), 1);
    let first = sync(direct_cfg.clone(), dir.path().into()).await;
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    assert_eq!(first.data.announcements.len(), 1);
    assert_eq!(first.data.recommendations.len(), 1);
    assert_eq!(first.data.recommendations[0].name, "Complementary");
    assert_eq!(first.data.quotes.len(), 1);
    assert_eq!(first.data.quotes[0].text, "好好好");
    assert_eq!(first.data.quotes[0].type_, "quote");
    let item = &first.data.announcements[0];
    assert_eq!(item.id, "cug-world-showcase");
    assert_eq!(item.published_at.as_deref(), Some("2026-04-05"));
    assert_eq!(item.image_url, "https://www.mcug.cn/res/pic.png");
    assert!(!item.markdown.contains("tag: 杂谈"));
    assert!(
        item.markdown
            .contains("![地大世界](https://www.mcug.cn/res/pic.png)")
    );
    assert!(
        item.markdown
            .contains("[MCUG Wiki](https://www.mcug.cn/wiki/首页)")
    );

    // 也兼容指向 `/v1` 索引入口并自动发现推荐与语录
    let index_cfg = Config {
        index: format!("{}/v1", server.base),
        ..Default::default()
    };
    assert_eq!(super::probe(&index_cfg.index).await.unwrap(), 1);
    let via_index = sync(index_cfg, dir.path().into()).await;
    assert!(via_index.warnings.is_empty(), "{:?}", via_index.warnings);
    assert_eq!(via_index.data.recommendations.len(), 1);
    assert_eq!(via_index.data.quotes.len(), 1);

    // 当推荐或语录端点返回 error 载荷时，不破坏公告加载并保留缓存
    server.put("/v1/recommendations", json!({"error": "获取群友推荐失败"}));
    server.put("/v1/quotes", json!({"error": "获取群友语录失败"}));
    let degraded = sync(direct_cfg.clone(), dir.path().into()).await;
    assert_eq!(degraded.data.announcements.len(), 1);
    assert_eq!(degraded.data.recommendations.len(), 1);
    assert_eq!(degraded.data.quotes.len(), 1);

    // 离线时保留已缓存的 Open API 公告
    drop(server);
    let offline = sync(direct_cfg, dir.path().into()).await;
    assert_eq!(offline.data.announcements.len(), 1);
    assert_eq!(offline.data.announcements[0].id, "cug-world-showcase");
}
