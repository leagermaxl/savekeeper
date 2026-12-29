//! Commands of the AI tab and of the question about the cloud (SPEC-11 §4.1, §4.12, §4.16).

use std::sync::Arc;

use serde::Serialize;
use sk_core::config::{ApiKeySource, CloudLlmConfig, LocalLlmKind};
use sk_core::model::{LlmMode, ScanReport};
use sk_llm::{
    detect_local_providers_at, endpoint_is_local, example_items, item_for_prompt, probe_server,
    recommendations, DetectedProvider, Recommendation, SecretError, SecretStore, SecretString,
    API_KEY_NAME, DETECT_TIMEOUT,
};
use specta::Type;
use tauri::async_runtime::{spawn, spawn_blocking};
use tauri::State;
use time::OffsetDateTime;

use super::scan::read_scan;
use crate::error::CmdError;
use crate::jobs::{CloudConfirmationDto, JobId};
use crate::settings::EndpointDto;
use crate::state::AppState;

/// An AI server that has answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct LlmServerDto {
    /// What it is.
    pub kind: LocalLlmKind,
    /// Its address.
    pub endpoint: String,
    /// Its models.
    pub models: Vec<String>,
    /// It is on this computer.
    pub is_local: bool,
    /// The connection is encrypted.
    pub encrypted: bool,
}

impl From<DetectedProvider> for LlmServerDto {
    fn from(server: DetectedProvider) -> Self {
        let EndpointDto {
            is_local,
            encrypted,
        } = EndpointDto::new(&server.endpoint);
        Self {
            kind: server.kind,
            endpoint: server.endpoint,
            models: server.models,
            is_local,
            encrypted,
        }
    }
}

/// What the AI would see.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct LlmPreviewDto {
    /// Up to 3 folders exactly as the model gets them.
    pub items: Vec<serde_json::Value>,
    /// The scan they are from; `None` for the built-in example.
    #[serde(with = "time::serde::rfc3339::option")]
    #[specta(type = Option<String>)]
    pub scan_finished_at: Option<OffsetDateTime>,
}

/// Keeps the key of the cloud AI in Windows. From now on it is used instead of the one from an
/// environment variable.
#[tauri::command]
#[specta::specta]
pub async fn set_llm_api_key(state: State<'_, AppState>, key: String) -> Result<(), CmdError> {
    let key = SecretString::from(key);
    let saved = async {
        if sk_llm::ExposeSecret::expose_secret(&key).trim().is_empty() {
            return Err(CmdError::new("empty_value"));
        }
        // Before the key: whoever sees an error must not leave a key on this computer. The
        // default config is in use if the file may not be written, so nothing changes then.
        if state.config().llm.cloud.api_key_source != ApiKeySource::CredentialManager {
            state
                .change_config(|config| {
                    config.llm.cloud.api_key_source = ApiKeySource::CredentialManager;
                    Ok(())
                })
                .await?;
        }
        with_secrets(&state, CmdError::new("key_save_failed"), move |secrets| {
            secrets.set(API_KEY_NAME, key)
        })
        .await
    };
    state.command(saved).await
}

/// Removes that key from Windows. An environment variable stays as it is.
#[tauri::command]
#[specta::specta]
pub async fn clear_llm_api_key(state: State<'_, AppState>) -> Result<(), CmdError> {
    let removed = with_secrets(&state, CmdError::new("key_delete_failed"), |secrets| {
        secrets.delete(API_KEY_NAME)
    });
    state.command(removed).await
}

/// Changes the store of the key; an error becomes `failure`. Its text never has the key.
async fn with_secrets(
    state: &AppState,
    failure: CmdError,
    change: impl FnOnce(&dyn SecretStore) -> Result<(), SecretError> + Send + 'static,
) -> Result<(), CmdError> {
    let open = state.secrets;
    let cloud: CloudLlmConfig = state.config().llm.cloud.clone();
    let changed = spawn_blocking(move || change(&*open(&cloud))).await;
    let error = match changed {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(SecretError::Store(reason))) => reason,
        Ok(Err(error)) => error.to_string(),
        Err(error) => {
            // The text of a panic goes only to the log.
            tracing::error!(%error, "the store of the cloud key crashed");
            return Err(failure.with_arg("error", "internal error"));
        }
    };
    Err(failure.with_arg("error", error))
}

/// AI servers on this computer, at the usual addresses. Takes at most a few seconds.
#[tauri::command]
#[specta::specta]
pub async fn find_llm_servers(state: State<'_, AppState>) -> Result<Vec<LlmServerDto>, CmdError> {
    // All at once: Windows takes 2 seconds to say that nobody listens at an address.
    let probes: Vec<_> =
        state
            .llm_candidates
            .iter()
            .cloned()
            .map(|(kind, endpoint)| {
                spawn(async move {
                    detect_local_providers_at(&[(kind, &endpoint)], DETECT_TIMEOUT).await
                })
            })
            .collect();
    let mut servers = Vec::new();
    for probe in probes {
        match probe.await {
            Ok(found) => servers.extend(found.into_iter().map(LlmServerDto::from)),
            Err(error) => tracing::error!(%error, "the search for AI servers crashed"),
        }
    }
    Ok(servers)
}

/// What answers at `endpoint`, or `None`. Answers `bad_endpoint` if it is not an address.
#[tauri::command]
#[specta::specta]
pub async fn probe_llm_server(
    state: State<'_, AppState>,
    endpoint: String,
) -> Result<Option<LlmServerDto>, CmdError> {
    let probed = async {
        endpoint_is_local(&endpoint).map_err(|_| CmdError::new("bad_endpoint"))?;
        let server = probe_server(&endpoint).await;
        Ok(server.ok().flatten().map(LlmServerDto::from))
    };
    state.command(probed).await
}

/// Models worth trying. `installed` are the ones of the Ollama server, if it has answered.
#[tauri::command]
#[specta::specta]
pub async fn get_recommended_models(
    installed: Option<Vec<String>>,
) -> Result<Vec<Recommendation>, CmdError> {
    Ok(recommendations(installed.as_deref()))
}

/// What the AI of `mode` would see: unknown folders of the open report or, without one, of the
/// last scan of this user; otherwise a built-in example. Sends nothing.
#[tauri::command]
#[specta::specta]
pub async fn llm_preview(
    state: State<'_, AppState>,
    mode: LlmMode,
) -> Result<LlmPreviewDto, CmdError> {
    let report = match state.report() {
        Some(open) => Some(open),
        None => last_scan(&state).await,
    };
    if let Some(report) = report {
        let config = state.config();
        let preview = state.preview_items;
        let finished_at = report.finished_at;
        let items = spawn_blocking(move || preview(&report, &config, mode)).await;
        let items = items.unwrap_or_else(|error| {
            tracing::error!(%error, "the preview for the AI crashed");
            Vec::new()
        });
        if !items.is_empty() {
            return Ok(LlmPreviewDto {
                items,
                scan_finished_at: Some(finished_at),
            });
        }
    }
    Ok(LlmPreviewDto {
        items: example_items().iter().map(item_for_prompt).collect(),
        scan_finished_at: None,
    })
}

/// The last saved scan of this user; `None` also if it cannot be read.
async fn last_scan(state: &AppState) -> Option<Arc<ScanReport>> {
    let dir = state.data_dir.as_ref().ok()?.scans();
    let owner = state.owner().await?;
    let scans = spawn_blocking(move || sk_engine::list_scans(&dir, &owner)).await;
    let last = scans.ok()?.into_iter().next()?;
    read_scan(state, last.scan_id).await.ok().map(Arc::new)
}

/// The question about the cloud that has no answer yet: a page that has been reloaded has missed
/// the event.
#[tauri::command]
#[specta::specta]
pub async fn get_cloud_confirmation(
    state: State<'_, AppState>,
) -> Result<Option<CloudConfirmationDto>, CmdError> {
    Ok(state.jobs.cloud_confirmation())
}

/// Answers the question of the scan `job`, or `not_pending`. With `send` and `remember` the
/// next scans do not ask; if that cannot be saved, this scan goes on all the same. `remember` means
/// nothing for a question with `can_remember = false`.
#[tauri::command]
#[specta::specta]
pub async fn answer_cloud_confirmation(
    state: State<'_, AppState>,
    job: JobId,
    send: bool,
    remember: bool,
) -> Result<(), CmdError> {
    let answered = async {
        let can_remember = state.jobs.answer_about_cloud(job, send)?;
        if send && remember && can_remember {
            state
                .change_config(|config| {
                    config.llm.confirm_cloud_each_scan = false;
                    Ok(())
                })
                .await?;
        }
        Ok(())
    };
    state.command(answered).await
}

#[cfg(test)]
#[path = "llm_tests.rs"]
mod tests;
