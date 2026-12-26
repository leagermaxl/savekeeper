//! `api_key_state` over replaced stores: the Credential Manager and the
//! environment of this machine are never read.

use sk_core::config::ApiKeySource;

use super::*;
use crate::{SecretError, SecretString};

const KEY: &str = "sk-ant-test-0123456789abcdefghijklmnop";
const VAR: &str = "SK_TEST_KEY";

/// The Credential Manager with or without a key.
struct Stored(bool);

impl SecretStore for Stored {
    fn get(&self, name: &str) -> Option<SecretString> {
        (self.0 && name == API_KEY_NAME).then(|| SecretString::from(KEY))
    }
    fn set(&self, _: &str, _: SecretString) -> Result<(), SecretError> {
        Err(SecretError::Unsupported)
    }
    fn delete(&self, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Unsupported)
    }
}

fn state(source: ApiKeySource, stored: bool, variable: Option<&str>) -> ApiKeyState {
    let cfg = CloudLlmConfig {
        api_key_source: source,
        api_key_env: format!(" {VAR} "),
        ..CloudLlmConfig::default()
    };
    let env = EnvStore::for_cloud(&cfg).with_values(variable.map(|value| (VAR, value)));
    state_of(&cfg, Stored(stored), env)
}

fn env_var() -> ApiKeyState {
    ApiKeyState::EnvVar {
        name: VAR.to_owned(),
    }
}

#[test]
fn the_configured_source_wins_and_the_other_is_the_fallback() {
    use ApiKeySource::{CredentialManager, Env};
    for (source, stored, variable, expected) in [
        (CredentialManager, true, Some(KEY), ApiKeyState::Stored),
        (Env, true, Some(KEY), env_var()),
        (CredentialManager, false, Some(KEY), env_var()),
        (Env, true, None, ApiKeyState::Stored),
        (Env, true, Some("  "), ApiKeyState::Stored),
        (CredentialManager, false, Some("  "), ApiKeyState::None),
        (Env, false, None, ApiKeyState::None),
    ] {
        assert_eq!(
            state(source, stored, variable),
            expected,
            "{source:?}, stored: {stored}, variable set: {}",
            variable.is_some()
        );
    }
}

#[test]
fn the_state_never_holds_the_key() {
    for state in [
        state(ApiKeySource::CredentialManager, true, Some(KEY)),
        state(ApiKeySource::Env, true, Some(KEY)),
    ] {
        let json = serde_json::to_string(&state).unwrap();
        assert!(!json.contains(KEY));
        assert!(!format!("{state:?}").contains(KEY));
    }
}

#[test]
fn json_has_a_kind() {
    let json = |state| serde_json::to_value(state).unwrap();
    assert_eq!(json(ApiKeyState::None), serde_json::json!({"kind": "none"}));
    assert_eq!(
        json(env_var()),
        serde_json::json!({"kind": "env_var", "name": VAR})
    );
}
