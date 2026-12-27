use super::{
    Error, StatusCode, client, resolve_token, send, store::CredentialStore, xbox::Profile,
};
use crate::{
    core::skin_export,
    model::{AccountInfo, ApiError},
};
use reqwest::blocking::{
    Client,
    multipart::{Form, Part},
};

const PROFILE: &str = "https://api.minecraftservices.com/minecraft/profile";

pub(crate) struct Upload {
    pub bytes: Vec<u8>,
    pub variant: &'static str,
}

impl Upload {
    pub fn parse(data_url: &str, variant: &str) -> Result<Self, ApiError> {
        let invalid = || {
            ApiError::validation(
                "需要不超过 1 MiB 的 64×64 或 64×32 静态 PNG。",
                "dataUrl",
                "无效的 Java 版皮肤",
            )
        };
        let bytes = skin_export::decode(data_url).map_err(|_| invalid())?;
        if bytes.len() > 1024 * 1024 || bytes[16..20] != 64u32.to_be_bytes() {
            return Err(invalid());
        }
        let variant = match variant {
            "classic" => "classic",
            "slim" if bytes[20..24] == 64u32.to_be_bytes() => "slim",
            _ => {
                return Err(ApiError::validation(
                    "模型无效，旧版皮肤仅支持经典模型。",
                    "variant",
                    "classic / slim",
                ));
            }
        };
        Ok(Self { bytes, variant })
    }
}

pub(crate) fn change(
    store: &CredentialStore,
    account: &AccountInfo,
    upload: Option<&Upload>,
) -> Result<(), Error> {
    let client = client()?;
    let uuid = super::store::uuid(account)?;
    request(&client, PROFILE, uuid, upload, |force| {
        Ok(resolve_token(store, account, force)?.access_token)
    })
}

fn request(
    client: &Client,
    profile: &str,
    uuid: &str,
    upload: Option<&Upload>,
    token: impl Fn(bool) -> Result<String, Error>,
) -> Result<(), Error> {
    for force in [false, true] {
        let access = token(force)?;
        let response = send(client.get(profile).bearer_auth(&access))?;
        if response.status() == StatusCode::UNAUTHORIZED && !force {
            continue;
        }
        check(response.status())?;
        let player: Profile = response
            .json()
            .map_err(|_| Error::invalid_response("Minecraft 角色"))?;
        if !player.id.eq_ignore_ascii_case(uuid) {
            return Err(Error::auth("登录凭据与所选角色不匹配，请重新登录。"));
        }
        let builder = match upload {
            Some(skin) => {
                let file = Part::bytes(skin.bytes.clone())
                    .file_name("skin.png")
                    .mime_str("image/png")
                    .map_err(|_| Error::invalid_response("PNG"))?;
                client
                    .post(format!("{profile}/skins"))
                    .multipart(Form::new().text("variant", skin.variant).part("file", file))
            }
            None => client.delete(format!("{profile}/skins/active")),
        };
        let response = builder.bearer_auth(&access).send().map_err(|_| Error {
            code: "SKIN_RESULT_UNKNOWN",
            message: "未收到更换结果，请先刷新皮肤确认是否生效。".into(),
            retryable: false,
        })?;
        if response.status() != StatusCode::UNAUTHORIZED || force {
            return check(response.status());
        }
    }
    Err(Error::auth("请重新登录微软账号。"))
}

fn check(status: StatusCode) -> Result<(), Error> {
    if status.is_success() {
        return Ok(());
    }
    let (code, message) = match status {
        StatusCode::UNAUTHORIZED => return Err(Error::auth("登录已失效，请重新登录微软账号。")),
        StatusCode::FORBIDDEN => ("FORBIDDEN", "Minecraft 服务拒绝了操作，请检查账号权限。"),
        StatusCode::NOT_FOUND => ("NOT_FOUND", "找不到 Minecraft Java 版角色或当前皮肤。"),
        StatusCode::TOO_MANY_REQUESTS => ("RATE_LIMITED", "请求过于频繁，请稍后再试。"),
        StatusCode::BAD_REQUEST | StatusCode::UNSUPPORTED_MEDIA_TYPE => {
            ("INVALID_SKIN", "Minecraft 服务拒绝了皮肤格式或模型。")
        }
        _ => (
            "SKIN_SERVICE_ERROR",
            "Minecraft 皮肤服务异常，请稍后刷新确认。",
        ),
    };
    Err(Error {
        code,
        message: message.into(),
        retryable: status == StatusCode::TOO_MANY_REQUESTS,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };

    #[test]
    fn validates_dimensions_model_and_complete_png() {
        let png = |width, height| {
            let mut bytes = Vec::new();
            png::Encoder::new(&mut bytes, width, height)
                .write_header()
                .unwrap()
                .write_image_data(&vec![0; (width * height) as usize])
                .unwrap();
            crate::core::avatar::encode_png_data_url(&bytes)
        };
        assert!(Upload::parse(&png(64, 64), "slim").is_ok());
        assert!(Upload::parse(&png(64, 32), "classic").is_ok());
        assert!(Upload::parse(&png(64, 32), "slim").is_err());
        assert!(Upload::parse(&png(128, 128), "classic").is_err());
        assert!(Upload::parse(&png(64, 64), "auto").is_err());
        assert!(Upload::parse("data:image/png;base64,AAAA", "classic").is_err());
    }

    #[test]
    fn verifies_identity_reauthenticates_once_and_sends_expected_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/profile", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (index, route) in [
                "GET /profile ",
                "GET /profile ",
                "POST /profile/skins ",
                "GET /profile ",
                "DELETE /profile/skins/active ",
                "GET /profile ",
            ]
            .iter()
            .enumerate()
            {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&stream);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut headers).unwrap() > 0);
                }
                assert!(headers.starts_with(route));
                assert!(headers.to_lowercase().contains(if index == 0 {
                    "authorization: bearer expired"
                } else {
                    "authorization: bearer valid"
                }));
                if index == 2 {
                    let size = headers
                        .to_lowercase()
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "))
                        .unwrap()
                        .parse()
                        .unwrap();
                    let mut body = vec![0; size];
                    reader.read_exact(&mut body).unwrap();
                    let body = String::from_utf8(body).unwrap();
                    assert!(body.contains("name=\"variant\"\r\n\r\nslim"));
                    assert!(body.contains("name=\"file\"; filename=\"skin.png\""));
                    assert!(body.contains("image/png") && body.contains("test-bytes"));
                }
                let (status, body) = if index == 0 {
                    ("401 Unauthorized", "")
                } else if route.starts_with("GET") {
                    ("200 OK", r#"{"id":"abc","name":"Test"}"#)
                } else {
                    ("204 No Content", "")
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let client = Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(4))
            .build()
            .unwrap();
        let upload = Upload {
            bytes: b"test-bytes".to_vec(),
            variant: "slim",
        };
        request(&client, &url, "abc", Some(&upload), |force| {
            Ok(if force { "valid" } else { "expired" }.into())
        })
        .unwrap();
        request(&client, &url, "abc", None, |_| Ok("valid".into())).unwrap();
        assert_eq!(
            request(&client, &url, "wrong", None, |_| Ok("valid".into()))
                .unwrap_err()
                .code,
            "AUTH_REQUIRED"
        );
        server.join().unwrap();
    }
}
