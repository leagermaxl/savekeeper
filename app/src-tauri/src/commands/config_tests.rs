use serde_json::Value;
use sk_llm::{EnvStore, LlmHealthStatus};
use tauri::async_runtime::block_on;

use super::*;
use crate::jobs::test_page::Page;

/// A page whose user has no cloud key, with `config`.
fn page(config: Config) -> Page {
    let state = AppState::new(Err(CmdError::new("no_data_dir")), None);
    Page::new(AppState {
        config: std::sync::RwLock::new(Arc::new(config)),
        secrets: |_| Box::new(EnvStore::new()),
        ..state
    })
}

#[test]
fn the_page_gets_the_config_in_use() {
    let mut config = Config::default();
    config.llm.mode = LlmMode::Local;
    let page = page(config.clone());
    let answer = block_on(get_config(page.state())).unwrap();
    assert_eq!(*answer, config);
}

/// Every answer comes without a request.
#[test]
fn health_uses_the_config_and_the_key_of_the_state() {
    let mut config = Config::default();
    config.llm.local.endpoint = "not a url".to_owned();
    let page = page(config);
    for (mode, status) in [
        (LlmMode::Off, LlmHealthStatus::Off),
        (LlmMode::Local, LlmHealthStatus::Unreachable),
        (LlmMode::Cloud, LlmHealthStatus::NoApiKey),
    ] {
        let health = block_on(llm_health_check(page.state(), mode)).unwrap();
        assert_eq!(health.status, status);
        let json: Value = serde_json::to_value(health).unwrap();
        assert_eq!(json["mode"], serde_json::to_value(mode).unwrap());
    }
}
