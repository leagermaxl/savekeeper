//! Where the cloud API key comes from, for the settings screen (SPEC-08
//! §4.10, SPEC-11 §4.16). The value of the key is never returned.

use serde::Serialize;
use sk_core::config::CloudLlmConfig;
use specta::Type;

use super::{
    CredentialManagerStore, EnvStore, FallbackStore, SecretStore, API_KEY_NAME, ENV_LABEL,
};

/// The source of the cloud API key that a scan would use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApiKeyState {
    /// No key: the cloud mode reports `llm.no_api_key`.
    None,
    /// In the Windows Credential Manager ([`CredentialManagerStore`]).
    Stored,
    /// In an environment variable ([`EnvStore`]).
    EnvVar {
        /// Name of the variable (`llm.cloud.api_key_env`).
        name: String,
    },
}

/// Where [`FallbackStore::for_cloud`] finds the key: `api_key_source` first,
/// then the other source. A blank or unreadable key counts as missing.
///
/// Reads the Credential Manager and the process environment, changes nothing.
pub fn api_key_state(cfg: &CloudLlmConfig) -> ApiKeyState {
    state_of(cfg, CredentialManagerStore::new(), EnvStore::for_cloud(cfg))
}

/// [`api_key_state`] over the given stores.
fn state_of(
    cfg: &CloudLlmConfig,
    credential_manager: impl SecretStore + 'static,
    env: impl SecretStore + 'static,
) -> ApiKeyState {
    let chain = FallbackStore::from_stores(cfg.api_key_source, credential_manager, env);
    match chain.find(API_KEY_NAME) {
        None => ApiKeyState::None,
        Some((ENV_LABEL, _)) => ApiKeyState::EnvVar {
            name: cfg.api_key_env.trim().to_owned(),
        },
        Some(_) => ApiKeyState::Stored,
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
