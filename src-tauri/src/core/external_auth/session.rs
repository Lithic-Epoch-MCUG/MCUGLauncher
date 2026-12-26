use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use tokio::sync::{Notify, oneshot};

use super::{Error, LoginResult, Profile, ThirdPartySource, Tokens};
use crate::{
    core::microsoft::store::AccountRecord,
    model::{ApiError, LoginSessionInfo},
};

const LIFETIME: Duration = Duration::from_secs(15 * 60);

pub(crate) struct ExternalSession {
    id: String,
    created: Instant,
    state: Mutex<Status>,
    pub stop: Notify,
}

enum Status {
    Authorization {
        url: String,
        code: String,
    },
    Profiles {
        choices: Vec<(String, String)>,
        select: Option<oneshot::Sender<String>>,
    },
    Finished(LoginSessionInfo),
}

impl ExternalSession {
    pub fn authorization(id: String, url: String, code: String) -> Self {
        Self {
            id,
            created: Instant::now(),
            state: Mutex::new(Status::Authorization { url, code }),
            stop: Notify::new(),
        }
    }

    pub fn profiles(id: String, profiles: &[Profile]) -> (Self, oneshot::Receiver<String>) {
        let (state, receiver) = Self::profile_status(profiles);
        (
            Self {
                id,
                created: Instant::now(),
                state: Mutex::new(state),
                stop: Notify::new(),
            },
            receiver,
        )
    }

    fn profile_status(profiles: &[Profile]) -> (Status, oneshot::Receiver<String>) {
        let (select, receiver) = oneshot::channel();
        (
            Status::Profiles {
                choices: profiles
                    .iter()
                    .map(|p| (p.id.clone(), p.name.clone()))
                    .collect(),
                select: Some(select),
            },
            receiver,
        )
    }

    pub fn show_profiles(&self, profiles: &[Profile]) -> Option<oneshot::Receiver<String>> {
        let mut state = self.state.lock().unwrap();
        if matches!(*state, Status::Finished(_)) {
            return None;
        }
        let (next, receiver) = Self::profile_status(profiles);
        *state = next;
        Some(receiver)
    }

    fn snapshot(&self, state: &Status) -> LoginSessionInfo {
        let auth_session_id = self.id.clone();
        match state {
            Status::Authorization { url, code } => LoginSessionInfo::Variant0 {
                auth_session_id,
                authorization_url: url.clone(),
                user_code: code.clone(),
                state: serde_json::json!("awaitingAuthorization"),
            },
            Status::Profiles { choices, .. } => LoginSessionInfo::Variant1 {
                auth_session_id,
                state: serde_json::json!("awaitingProfile"),
                profiles: choices
                    .iter()
                    .map(|(id, name)| serde_json::json!({"id": id, "name": name}))
                    .collect(),
            },
            Status::Finished(info) => info.clone(),
        }
    }

    pub fn status(&self) -> LoginSessionInfo {
        self.snapshot(&self.state.lock().unwrap())
    }

    pub fn retain(&self) -> bool {
        self.created.elapsed() < LIFETIME
            || !matches!(*self.state.lock().unwrap(), Status::Finished(_))
    }

    pub fn select(&self, id: Option<&str>) -> Result<LoginSessionInfo, ApiError> {
        let mut state = self.state.lock().unwrap();
        if let Status::Profiles { choices, select } = &mut *state {
            let id = id
                .filter(|id| choices.iter().any(|(choice, _)| choice == id))
                .ok_or_else(|| {
                    ApiError::validation("请选择此会话中的角色。", "profileId", "角色 ID 无效。")
                })?;
            if let Some(select) = select.take() {
                let _ = select.send(id.to_owned());
            }
            return Ok(self.snapshot(&state));
        }
        Err(ApiError {
            code: "CONFLICT".into(),
            message: "请选择此会话中的角色。".into(),
            retryable: false,
            field_errors: Default::default(),
        })
    }

    pub fn cancel(&self) -> LoginSessionInfo {
        self.complete(|| super::super::microsoft::Status::Cancelled);
        self.stop.notify_one();
        self.status()
    }

    pub fn complete(&self, finish: impl FnOnce() -> super::super::microsoft::Status) {
        let mut state = self.state.lock().unwrap();
        if !matches!(*state, Status::Finished(_)) {
            *state = Status::Finished(crate::commands::accounts::session_info(&self.id, finish()));
        }
    }
}

pub(crate) fn timeout() -> Duration {
    LIFETIME
}

/// Build the common role list from profiles already parsed by a login provider.
/// A bound game token can only be used with its own profile.
pub(crate) fn selectable_profiles(
    bound_profile: Option<Profile>,
    available_profiles: Vec<Profile>,
) -> Result<Vec<Profile>, Error> {
    let profiles = match bound_profile {
        Some(profile) => vec![profile],
        None => available_profiles,
    };
    if profiles.is_empty() {
        return Err(Error::NoProfiles);
    }
    for profile in &profiles {
        validate_profile(profile)?;
    }
    Ok(profiles)
}

fn validate_profile(profile: &Profile) -> Result<(), Error> {
    if uuid::Uuid::parse_str(&profile.id).is_err() || profile.name.trim().is_empty() {
        return Err(Error::InvalidResponse);
    }
    Ok(())
}

pub(crate) enum LoginProfiles {
    Selected(Profile, Tokens),
    Choices(Vec<Profile>, Tokens),
}

pub(crate) fn login_profiles(result: LoginResult) -> Result<LoginProfiles, Error> {
    let LoginResult {
        selected_profile,
        mut available_profiles,
        tokens,
    } = result;
    for profile in selected_profile.iter().chain(&available_profiles) {
        validate_profile(profile)?;
    }
    if selected_profile.is_none() && available_profiles.len() > 1 {
        return Ok(LoginProfiles::Choices(available_profiles, tokens));
    }
    let profile = selected_profile
        .or_else(|| available_profiles.pop())
        .ok_or(Error::InvalidResponse)?;
    Ok(LoginProfiles::Selected(profile, tokens))
}

pub(crate) fn account(
    source: &ThirdPartySource,
    profile: &Profile,
) -> Result<AccountRecord, ApiError> {
    AccountRecord::external(
        &source.id,
        &profile.id,
        &profile.name,
        Some(&source.api_url),
    )
    .map_err(|e| ApiError::from(&e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        core::{
            external_auth::{AuthType, normalized_public_root, source_id},
            microsoft::{Status as LoginStatus, store},
        },
        state::Backend,
    };

    const PROFILE_ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn status(session: &ExternalSession) -> serde_json::Value {
        serde_json::to_value(session.status()).unwrap()
    }

    #[test]
    fn yggdrasil_candidates_wait_for_confirmation_even_with_one_profile() {
        let result = |profiles: &str| {
            let json = format!(
                r#"{{"accessToken":"access","clientToken":"client","availableProfiles":{profiles}}}"#
            );
            super::super::yggdrasil::parse_login(json.as_bytes(), "client").unwrap()
        };
        let one = result(r#"[{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":"Steve"}]"#);
        let profiles = selectable_profiles(one.selected_profile, one.available_profiles).unwrap();
        let (session, mut selection) = ExternalSession::profiles("single".into(), &profiles);
        assert_eq!(status(&session)["state"], "awaitingProfile");
        assert_eq!(status(&session)["profiles"].as_array().unwrap().len(), 1);
        assert!(selection.try_recv().is_err());
        session.select(Some(PROFILE_ID)).unwrap();
        assert_eq!(selection.try_recv().unwrap(), PROFILE_ID);

        let two = result(
            r#"[{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":"Steve"},{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","name":"Alex"}]"#,
        );
        let profiles = selectable_profiles(two.selected_profile, two.available_profiles).unwrap();
        let (session, mut selection) = ExternalSession::profiles("auth".into(), &profiles);
        assert_eq!(status(&session)["state"], "awaitingProfile");
        assert_eq!(status(&session)["profiles"].as_array().unwrap().len(), 2);
        assert_eq!(status(&session)["profiles"][0]["name"], "Steve");
        assert!(session.select(Some("unknown")).is_err());
        session.select(Some(PROFILE_ID)).unwrap();
        assert_eq!(selection.try_recv().unwrap(), PROFILE_ID);
        session.complete(|| LoginStatus::Succeeded("external:test".into()));
        assert_eq!(status(&session)["accountId"], "external:test");
    }

    #[test]
    fn yggdrasil_bound_profile_is_the_only_confirmable_choice() {
        let result = super::super::yggdrasil::parse_login(
            br#"{"accessToken":"access","clientToken":"client",
                 "selectedProfile":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":"Steve"},
                 "availableProfiles":[{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":"Steve"},
                                      {"id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","name":"Alex"}]}"#,
            "client",
        )
        .unwrap();
        let profiles =
            selectable_profiles(result.selected_profile, result.available_profiles).unwrap();
        let (session, mut selection) = ExternalSession::profiles("bound".into(), &profiles);
        assert_eq!(status(&session)["state"], "awaitingProfile");
        assert_eq!(status(&session)["profiles"].as_array().unwrap().len(), 1);
        assert!(
            session
                .select(Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
                .is_err()
        );
        session.select(Some(PROFILE_ID)).unwrap();
        assert_eq!(selection.try_recv().unwrap(), PROFILE_ID);
    }

    #[test]
    fn common_profile_choices_reject_empty_or_invalid_profiles() {
        assert!(matches!(
            selectable_profiles(None, vec![]),
            Err(Error::NoProfiles)
        ));
        let invalid = Profile {
            id: "invalid-uuid".into(),
            name: "Steve".into(),
            properties: vec![],
        };
        assert!(matches!(
            selectable_profiles(Some(invalid), vec![]),
            Err(Error::InvalidResponse)
        ));
    }

    #[test]
    fn external_account_persists_and_cancelled_device_session_cannot_save() {
        let directory = tempfile::tempdir().unwrap();
        let backend = Backend::open(directory.path().into(), || {
            Ok(directory.path().join("game"))
        })
        .unwrap();
        let input_url = "https://Example.COM.:443/api///";
        let api_url = normalized_public_root(input_url).unwrap();
        let source = ThirdPartySource {
            id: source_id(input_url),
            name: "Example".into(),
            api_url,
            auth_type: AuthType::OAuth,
            preset: Default::default(),
        };
        assert_eq!(source.id, source_id(&source.api_url));
        let record = account(
            &source,
            &Profile {
                id: PROFILE_ID.into(),
                name: "Steve".into(),
                properties: Vec::new(),
            },
        )
        .unwrap();
        let session = ExternalSession::authorization(
            "auth".into(),
            "https://example.com/".into(),
            "CODE".into(),
        );
        assert_eq!(status(&session)["state"], "awaitingAuthorization");
        let initial = std::fs::read(directory.path().join("accounts.json")).unwrap();
        session.cancel();
        session.complete(|| {
            backend
                .persist_external_account(record.clone(), |staged| staged.commit(directory.path()))
                .unwrap();
            LoginStatus::Succeeded(record.id.clone())
        });
        assert_eq!(status(&session)["state"], "cancelled");
        assert_eq!(
            std::fs::read(directory.path().join("accounts.json")).unwrap(),
            initial
        );

        backend
            .persist_external_account(record.clone(), |staged| staged.commit(directory.path()))
            .unwrap();
        let stored = store::load_accounts(directory.path()).unwrap();
        let stored = stored.iter().find(|item| item.id == record.id).unwrap();
        assert_eq!(stored.source_id.as_deref(), Some(source.id.as_str()));
        assert_eq!(stored.api_url.as_deref(), Some("https://example.com/api"));
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(directory.path().join("accounts.json")).unwrap())
                .unwrap();
        let external = json
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["kind"] == "external")
            .unwrap();
        assert_eq!(external["player"], "Steve");
        assert_eq!(external["uuid"], PROFILE_ID);
        assert_eq!(external["apiUrl"], "https://example.com/api");
        assert_eq!(external.as_object().unwrap().len(), 6);
    }
}
