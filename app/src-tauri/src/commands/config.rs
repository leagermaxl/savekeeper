//! Commands about the config and the AI (SPEC-11 §4.1).

use std::sync::Arc;

use sk_core::config::Config;
use sk_core::model::LlmMode;
use sk_llm::LlmHealth;
use tauri::State;

use crate::error::CmdError;
use crate::state::AppState;

/// The config in use. It has no secrets: the cloud key is kept elsewhere.
#[tauri::command]
#[specta::specta]
pub async fn get_config(state: State<'_, AppState>) -> Result<Arc<Config>, CmdError> {
    Ok(state.config())
}

/// Whether the AI of `mode` answers and has its model. Nothing is sent to it but the question;
/// a server that does not answer is a result, not an error.
#[tauri::command]
#[specta::specta]
pub async fn llm_health_check(
    state: State<'_, AppState>,
    mode: LlmMode,
) -> Result<LlmHealth, CmdError> {
    let config = state.config();
    let secrets = (state.secrets)(&config.llm.cloud);
    Ok(sk_llm::llm_health(&config.llm, mode, &*secrets).await)
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
