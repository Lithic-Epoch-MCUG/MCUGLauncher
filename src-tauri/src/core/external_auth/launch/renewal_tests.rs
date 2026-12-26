use super::*;
use crate::core::external_auth::Error as AuthError;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    time::Duration,
};

const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OAUTH: &[u8] = br#"{"accessToken":"old","refreshToken":"refresh","oauthPreset":{"clientId":"test","gameTokenPath":"game"}}"#;
const TOKEN: &str =
    r#"{"access_token":"bearer","token_type":"Bearer","refresh_token":"rotated","expires_in":900}"#;
const GAME: &str = r#"{"accessToken":"game","expiresIn":300,"selectedProfile":{"id":"aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa","name":"Steve"}}"#;

#[test]
fn expiry_and_legacy_credentials() {
    let mut t = decode_secret(OAUTH).unwrap();
    assert!(needs_check(&t, 100).unwrap());
    t.expires_at = Some(161);
    assert!(!needs_check(&t, 100).unwrap());
    assert!(needs_check(&t, 101).unwrap());
    t.refresh_token = None;
    assert!(!needs_check(&t, 150).unwrap());
    assert_eq!(needs_check(&t, 161).unwrap_err().code, "AUTH_REQUIRED");
}

async fn simulate(
    tokens: &mut Tokens,
    replies: Vec<(u16, &'static str)>,
) -> (Result<bool, AuthError>, Vec<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let root = format!("http://{}/base", listener.local_addr().unwrap());
    let account = AccountRecord::external(&source_id(&root), ID, "Steve", Some(&root)).unwrap();
    let directory = tempfile::tempdir().unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for (status, body) in replies {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("missing authentication request: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            let len = headers
                .to_ascii_lowercase()
                .lines()
                .find_map(|line| line.strip_prefix("content-length: ")?.parse::<usize>().ok())
                .unwrap();
            let mut payload = vec![0; len];
            reader.read_exact(&mut payload).unwrap();
            requests.push(headers + &String::from_utf8(payload).unwrap());
            write!(
                stream,
                "HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
        requests
    });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let result = renew(directory.path(), &account, tokens, client).await;
    (result, server.join().unwrap())
}

#[tokio::test]
async fn yggdrasil_only_refreshes_after_rejection() {
    let mut tokens = decode_secret(br#"{"accessToken":"old","clientToken":"client"}"#).unwrap();
    let (result, calls) = simulate(&mut tokens, vec![(204, "")]).await;
    assert_eq!(result, Ok(false));
    assert!(calls[0].starts_with("POST /base/authserver/validate "));
    let (result, calls) = simulate(&mut tokens, vec![(403, ""), (200, r#"{"accessToken":"new","clientToken":"client","selectedProfile":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":"Steve"}}"#)]).await;
    assert_eq!(result, Ok(true));
    assert!(calls[1].starts_with("POST /base/authserver/refresh "));
    assert_eq!(tokens.access_token, "new");
    let (result, _) = simulate(&mut tokens, vec![(503, "")]).await;
    assert_eq!(result, Err(AuthError::ServiceUnavailable));
    assert_eq!(tokens.access_token, "new");
}

#[tokio::test]
async fn rotated_oauth_token_is_exchanged_for_bound_game_token() {
    let mut tokens = decode_secret(OAUTH).unwrap();
    let (result, calls) = simulate(&mut tokens, vec![(200, TOKEN), (200, GAME)]).await;
    assert_eq!(result, Ok(true));
    assert!(calls[0].contains("refresh_token=refresh"));
    assert!(calls[1].starts_with("POST /base/game "));
    assert!(calls[1].contains("Bearer bearer"));
    assert!(calls[1].contains(ID));
    assert!(!calls[1].contains("rotated"));
    assert_eq!(tokens.access_token, "game");
    assert_eq!(tokens.expires_in, Some(300));
    assert_eq!(tokens.refresh_token.as_deref(), Some("rotated"));
    assert!(!needs_check(&tokens, oauth::now()).unwrap());
}

#[tokio::test]
async fn rejects_wrong_profile_and_failed_exchange_without_exposing_bearer() {
    for reply in [
        (503, ""),
        (
            200,
            r#"{"accessToken":"other","selectedProfile":{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","name":"Steve"}}"#,
        ),
    ] {
        let mut tokens = decode_secret(OAUTH).unwrap();
        let (result, _) = simulate(&mut tokens, vec![(200, TOKEN), reply]).await;
        assert!(result.is_err());
        assert_eq!(tokens.access_token, "old");
        assert_eq!(tokens.refresh_token.as_deref(), Some("rotated"));
    }
}

#[tokio::test]
async fn direct_oauth_refresh_keeps_original_refresh_token_and_needs_no_exchange() {
    let mut tokens = decode_secret(br#"{"accessToken":"old","refreshToken":"refresh","oauthPreset":{"clientId":"test","tokenPath":"oauth/token"}}"#).unwrap();
    let (result, calls) = simulate(
        &mut tokens,
        vec![(
            200,
            r#"{"access_token":"new","token_type":"Bearer","expires_in":3600}"#,
        )],
    )
    .await;
    assert_eq!(result, Ok(true));
    assert!(calls[0].starts_with("POST /base/oauth/token "));
    let stored = decode_secret(&serde_json::to_vec(&tokens).unwrap()).unwrap();
    assert_eq!(stored.refresh_token.as_deref(), Some("refresh"));
    assert_eq!(stored.access_token, "new");
    assert!(!needs_check(&stored, oauth::now()).unwrap());
}
