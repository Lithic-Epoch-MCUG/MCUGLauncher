use crate::core::{
    game_launch::PlayerProfile,
    microsoft::{
        Error,
        store::{AccountRecord, CredentialStore},
    },
};

use super::{
    AuthType, ThirdPartySource, Tokens, normalized_public_root, oauth, public_client, source_id,
    yggdrasil::Yggdrasil,
};
use std::path::Path;

pub(crate) fn api_url(account: &AccountRecord) -> Result<&str, Error> {
    let url = account
        .api_url
        .as_deref()
        .ok_or_else(|| Error::auth("外置账号缺少认证服务地址，请重新登录该外置账号。"))?;
    if normalized_public_root(url).as_deref() != Ok(url)
        || account.source_id.as_deref() != Some(source_id(url).as_str())
    {
        return Err(Error::auth(
            "外置账号的认证服务地址无效，请重新登录该外置账号。",
        ));
    }
    Ok(url)
}

pub(crate) fn resolve_profile(
    directory: &Path,
    credentials: &CredentialStore,
    account: &AccountRecord,
) -> Result<PlayerProfile, Error> {
    credentials.with_account(&account.id, || {
        let secret = credentials.read_external(&account.id)?.ok_or_else(|| {
            Error::auth("系统凭据库中没有此账号的外置登录凭据，请重新登录该外置账号。")
        })?;
        let root = api_url(account)?;
        let mut tokens = decode_secret(&secret)?;
        let now = oauth::now();
        if !needs_check(&tokens, now)?
            || !prepare_legacy(directory, root, &mut tokens, now).map_err(renew_error)?
        {
            return Ok(player(account, tokens));
        }
        let save = |tokens: &Tokens| {
            let bytes =
                serde_json::to_vec(tokens).map_err(|_| Error::storage("无法编码外置登录凭据。"))?;
            credentials.update_external(&account.id, Some(&bytes), || Ok(()))
        };
        let previous = tokens.refresh_token.clone();
        let result = tauri::async_runtime::block_on(async {
            let client = public_client(root).await?;
            renew(account, &mut tokens, client).await
        });
        // 换票暂时不可用时仍保留已轮换的刷新令牌，不能把授权令牌传给游戏。
        if tokens.refresh_token != previous || matches!(result, Ok(true)) {
            save(&tokens)?;
        }
        result.map_err(renew_error)?;
        Ok(player(account, tokens))
    })
}

fn temporary(error: &super::Error) -> bool {
    matches!(
        error,
        super::Error::Network
            | super::Error::RateLimited
            | super::Error::ServiceUnavailable
            | super::Error::Http(408)
    )
}

fn renew_error(error: super::Error) -> Error {
    match error {
        error if temporary(&error) => Error {
            code: "NETWORK_ERROR",
            message: "外置认证服务暂不可用，请稍后重试。".into(),
            retryable: true,
        },
        _ => Error::auth("外置账号认证失败或角色不匹配，请重新登录该外置账号。"),
    }
}

fn needs_check(tokens: &Tokens, now: u64) -> Result<bool, Error> {
    if tokens.client_token.is_some() {
        return Ok(true);
    }
    if let Some(expiry) = tokens.expires_at {
        if expiry > now.saturating_add(60) {
            return Ok(false);
        }
        if tokens.refresh_token.is_none() {
            if expiry <= now {
                return Err(Error::auth("外置账号授权已过期，请重新登录该外置账号。"));
            }
            return Ok(false);
        }
    }
    Ok(tokens.refresh_token.is_some()
        || tokens
            .oauth_preset
            .as_ref()
            .is_some_and(|preset| preset.game_token_path.is_some()))
}

// 旧凭据未记录 OAuth 客户端。仅匹配唯一的同源预设，缺失时沿用尚未明确过期的游戏令牌。
fn prepare_legacy(
    directory: &Path,
    root: &str,
    tokens: &mut Tokens,
    now: u64,
) -> Result<bool, super::Error> {
    if tokens.client_token.is_some() || tokens.oauth_preset.is_some() {
        return Ok(true);
    }
    match super::store::oauth_preset(directory, root, None) {
        Ok(Some(preset)) if preset.client_id.is_some() => {
            tokens.oauth_preset = Some(preset);
            Ok(true)
        }
        Ok(_) | Err(super::Error::AmbiguousSource) if tokens.expires_at.is_none_or(|t| t > now) => {
            Ok(false)
        }
        Ok(_) => Err(super::Error::SourceNotFound),
        Err(error) => Err(error),
    }
}

async fn renew(
    account: &AccountRecord,
    tokens: &mut Tokens,
    client: reqwest::Client,
) -> Result<bool, super::Error> {
    use super::Error::InvalidResponse;
    let root = account.api_url.as_deref().ok_or(InvalidResponse)?;
    // 换票接口未给有效期且没有刷新凭据时，只验证游戏令牌，不发送 OAuth 授权令牌。
    if tokens.client_token.is_none() && tokens.refresh_token.is_none() {
        let api = Yggdrasil::with_client(root.to_owned(), client);
        return if api.validate(&tokens.access_token, None).await? {
            Ok(false)
        } else {
            Err(super::Error::ExpiredToken)
        };
    }
    let result = if let Some(client_token) = &tokens.client_token {
        let api = Yggdrasil::with_client(root.to_owned(), client);
        if api
            .validate(&tokens.access_token, Some(client_token))
            .await?
        {
            return Ok(false);
        }
        let result = api
            .refresh(&tokens.access_token, client_token, None)
            .await?;
        if result.selected_profile.is_none() {
            return Err(InvalidResponse);
        }
        result
    } else {
        let preset = tokens
            .oauth_preset
            .clone()
            .ok_or(super::Error::SourceNotFound)?;
        let source = ThirdPartySource {
            api_url: root.into(),
            name: account.player.clone(),
            id: source_id(root),
            auth_type: AuthType::OAuth,
            preset,
        };
        let api = oauth::OAuth::with_client(&source, Default::default(), client.clone())?;
        let result = api
            .refresh(tokens.refresh_token.as_deref().ok_or(InvalidResponse)?)
            .await?;
        check_identity(account, &result)?;
        let rotated = result.tokens.refresh_token.clone();
        match oauth::game_login(&client, &source, result, Some(&account.uuid)).await {
            Ok(login) => login,
            Err(error) => {
                if temporary(&error) {
                    tokens.refresh_token = rotated;
                }
                return Err(error);
            }
        }
    };
    check_identity(account, &result)?;
    *tokens = result.tokens;
    Ok(true)
}

fn check_identity(
    account: &AccountRecord,
    result: &super::LoginResult,
) -> Result<(), super::Error> {
    use super::Error::InvalidResponse;
    let matches = |profile: &super::Profile| {
        uuid::Uuid::parse_str(&profile.id).is_ok_and(|id| id.simple().to_string() == account.uuid)
            && profile.name == account.player
    };
    if let Some(selected) = &result.selected_profile {
        if !matches(selected) {
            return Err(InvalidResponse);
        }
    } else if !result.available_profiles.is_empty()
        && !result.available_profiles.iter().any(matches)
    {
        return Err(InvalidResponse);
    }
    Ok(())
}

fn decode_secret(secret: &[u8]) -> Result<Tokens, Error> {
    let invalid = || Error::auth("外置账号凭据无效，请重新登录该外置账号。");
    let tokens: Tokens = serde_json::from_slice(secret).map_err(|_| invalid())?;
    if tokens.access_token.trim().is_empty()
        || tokens
            .client_token
            .as_ref()
            .is_some_and(|t| t.trim().is_empty())
    {
        return Err(invalid());
    }
    Ok(tokens)
}

fn player(account: &AccountRecord, tokens: Tokens) -> PlayerProfile {
    PlayerProfile {
        name: account.player.clone(),
        uuid: account.uuid.clone(),
        user_type: "mojang".into(),
        access_token: tokens.access_token,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::microsoft::store::{AccountsWrite, load_accounts};

    const URL: &str = "https://example.com/yggdrasil";
    const UUID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn old_account_can_be_loaded_but_launch_requires_relogin() {
        let directory = tempfile::tempdir().unwrap();
        let account = AccountRecord::external(&source_id(URL), UUID, "Steve", None).unwrap();
        AccountsWrite::stage(directory.path(), &[account])
            .unwrap()
            .commit(directory.path())
            .unwrap();
        let records = load_accounts(directory.path()).unwrap();
        assert!(records[0].api_url.is_none());
        let error = api_url(&records[0]).unwrap_err();
        assert_eq!(error.code, "AUTH_REQUIRED");
        assert!(error.message.contains("请重新登录该外置账号"));
    }

    #[test]
    fn builds_mojang_profile_from_external_credentials() {
        let mut account =
            AccountRecord::external(&source_id(URL), UUID, "Steve", Some(URL)).unwrap();
        assert_eq!(api_url(&account).unwrap(), URL);
        let player = player(
            &account,
            decode_secret(br#"{"accessToken":"access","clientToken":"client"}"#).unwrap(),
        );
        assert_eq!(player.name, "Steve");
        assert_eq!(player.uuid, UUID);
        assert_eq!(player.user_type, "mojang");
        assert_eq!(player.access_token, "access");
        for invalid in [b"{}".as_slice(), br#"{"accessToken":""}"#] {
            assert!(decode_secret(invalid).is_err());
        }
        account.api_url = Some("https://example.org/different".into());
        assert!(api_url(&account).is_err());
    }
}

#[cfg(test)]
mod renewal_tests;
