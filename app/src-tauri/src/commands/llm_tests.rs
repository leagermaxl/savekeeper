//! The commands with a made-up store of keys and servers on ports of their own: neither the
//! Credential Manager nor a real AI server is asked.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use serde_json::{json, Value};
use sk_core::config::Config;
use sk_core::env::Environment;
use sk_core::model::Category;
use sk_engine::ScanOptions;
use sk_llm::ExposeSecret;
use tauri::async_runtime::block_on;
use tokio::sync::OnceCell;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::commands::journal::get_journal;
use crate::commands::settings::get_settings;
use crate::jobs::test_page::Page;
use crate::jobs::{self, JobKind, JobSpec};
use crate::progress::ScanProgress;
use crate::state::ConfigFileState;
use crate::test_report::{finding, report};
use crate::test_state::{state, state_with};

const KEY: &str = "sk-ant-made-up-0123456789";

/// The keys of every test by `llm.cloud.api_key_env`: a store cannot be told apart otherwise.
static KEYS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn stored(test: &str) -> Option<String> {
    KEYS.lock().unwrap().as_ref()?.get(test).cloned()
}

struct Store(String);

impl SecretStore for Store {
    fn get(&self, _: &str) -> Option<SecretString> {
        stored(&self.0).map(SecretString::from)
    }
    fn set(&self, name: &str, value: SecretString) -> Result<(), SecretError> {
        assert_eq!(name, API_KEY_NAME);
        if self.0 == "BROKEN" {
            return Err(SecretError::Store("no storage access".to_owned()));
        }
        let mut keys = KEYS.lock().unwrap();
        let value = value.expose_secret().to_owned();
        keys.get_or_insert_default().insert(self.0.clone(), value);
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), SecretError> {
        if self.0 == "BROKEN" {
            return Err(SecretError::Store("no storage access".to_owned()));
        }
        KEYS.lock().unwrap().get_or_insert_default().remove(&self.0);
        Ok(())
    }
}

/// A page with a store of keys of its own.
fn page_with_keys(dir: &Path, test: &str, file: ConfigFileState) -> Page {
    let mut config = Config::default();
    config.llm.cloud.api_key_env = test.to_owned();
    if file == ConfigFileState::Ok {
        config.llm.cloud.api_key_source = ApiKeySource::Env;
    }
    Page::new(AppState {
        config_file: file,
        secrets: |cloud| Box::new(Store(cloud.api_key_env.clone())),
        ..state_with(dir, config)
    })
}

#[test]
fn a_key_is_kept_and_used_from_now_on() {
    let dir = tempfile::tempdir().unwrap();
    let page = page_with_keys(dir.path(), "KEPT", ConfigFileState::Ok);
    let set = |key: &str| block_on(set_llm_api_key(page.state(), key.to_owned()));
    assert_eq!(set("  "), Err(CmdError::new("empty_value")));
    assert_eq!(stored("KEPT"), None);

    assert_eq!(set(KEY), Ok(()));
    assert_eq!(stored("KEPT").as_deref(), Some(KEY));
    let source = page.state().config().llm.cloud.api_key_source;
    assert_eq!(source, ApiKeySource::CredentialManager);
    let file = std::fs::read_to_string(dir.path().join("savekeeper.config.json")).unwrap();
    assert!(file.contains("credential_manager"), "{file}");
    assert!(!file.contains(KEY));
    let settings = block_on(get_settings(page.state())).unwrap();
    assert!(!serde_json::to_string(&settings).unwrap().contains(KEY));

    assert_eq!(block_on(clear_llm_api_key(page.state())), Ok(()));
    assert_eq!(stored("KEPT"), None);
}

/// SPEC-11 §4.16: the key works with a config file that may not be written.
#[test]
fn a_key_does_not_need_the_config_file() {
    let dir = tempfile::tempdir().unwrap();
    let page = page_with_keys(dir.path(), "READ_ONLY", ConfigFileState::Newer);
    let set = set_llm_api_key(page.state(), KEY.to_owned());
    assert_eq!(block_on(set), Ok(()));
    assert_eq!(stored("READ_ONLY").as_deref(), Some(KEY));
}

/// Whoever sees an error must not leave a key on somebody else's computer.
#[test]
fn without_the_config_there_is_no_key_either() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("savekeeper.config.json.tmp")).unwrap();
    let page = page_with_keys(dir.path(), "NOT_SAVED", ConfigFileState::Ok);
    let error = block_on(set_llm_api_key(page.state(), KEY.to_owned())).unwrap_err();
    assert_eq!(error.code, "config_save_failed");
    assert_eq!(stored("NOT_SAVED"), None);
}

#[test]
fn a_broken_store_is_an_error_without_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let page = page_with_keys(dir.path(), "BROKEN", ConfigFileState::Ok);
    for (answer, code) in [
        (
            block_on(set_llm_api_key(page.state(), KEY.to_owned())),
            "key_save_failed",
        ),
        (
            block_on(clear_llm_api_key(page.state())),
            "key_delete_failed",
        ),
    ] {
        let error = answer.unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(error.args["error"], "no storage access");
        assert!(error.journal_id.is_some());
        assert!(!format!("{error:?}").contains(KEY));
    }
    let journal = block_on(get_journal(page.state())).unwrap();
    assert!(!serde_json::to_string(&journal).unwrap().contains(KEY));
}

/// A server that answers `path` with `body`.
async fn server(answers: &[(&str, Value)]) -> MockServer {
    let server = MockServer::start().await;
    for (at, body) in answers {
        Mock::given(path(*at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    server
}

fn ollama() -> [(&'static str, Value); 2] {
    [
        ("/api/version", json!({ "version": "0.12.0" })),
        ("/api/tags", json!({ "models": [{ "name": "phi:latest" }] })),
    ]
}

fn openai() -> [(&'static str, Value); 1] {
    [("/v1/models", json!({ "data": [{ "id": "gemma" }] }))]
}

fn dto(kind: LocalLlmKind, endpoint: String, model: &str) -> LlmServerDto {
    LlmServerDto {
        kind,
        endpoint,
        models: vec![model.to_owned()],
        is_local: true,
        encrypted: false,
    }
}

#[test]
fn servers_on_this_computer_are_found_in_their_order() {
    block_on(async {
        let (first, silent, second) = (
            server(&openai()).await,
            server(&[]).await,
            server(&ollama()).await,
        );
        let dir = tempfile::tempdir().unwrap();
        let page = Page::new(AppState {
            llm_candidates: vec![
                (LocalLlmKind::OpenaiCompat, first.uri()),
                (LocalLlmKind::Ollama, silent.uri()),
                (LocalLlmKind::Ollama, second.uri()),
            ],
            ..state(dir.path())
        });
        assert_eq!(
            find_llm_servers(page.state()).await.unwrap(),
            [
                dto(LocalLlmKind::OpenaiCompat, first.uri(), "gemma"),
                dto(LocalLlmKind::Ollama, second.uri(), "phi:latest"),
            ]
        );
    });
}

#[test]
fn the_kind_of_a_server_is_found_out() {
    block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let page = Page::new(state(dir.path()));
        let probe = |endpoint: String| probe_llm_server(page.state(), endpoint);
        // Ollama has the other API too.
        let both = server(&[&ollama()[..], &openai()[..]].concat()).await;
        assert_eq!(
            probe(format!(" {} ", both.uri())).await,
            Ok(Some(dto(LocalLlmKind::Ollama, both.uri(), "phi:latest")))
        );
        let other = server(&openai()).await;
        assert_eq!(
            probe(other.uri()).await,
            Ok(Some(dto(LocalLlmKind::OpenaiCompat, other.uri(), "gemma")))
        );
        let neither = server(&[]).await;
        assert_eq!(probe(neither.uri()).await, Ok(None));
        for wrong in ["", "localhost:11434", "ftp://127.0.0.1"] {
            let error = CmdError::new("bad_endpoint");
            assert_eq!(probe(wrong.to_owned()).await, Err(error), "{wrong}");
        }
    });
}

#[test]
fn installed_models_need_no_command() {
    let models = |installed| block_on(get_recommended_models(installed)).unwrap();
    let commands =
        |all: &[Recommendation]| all.iter().filter(|it| it.pull_command.is_some()).count();
    let all = models(None);
    assert!(all
        .iter()
        .any(|it| it.model.model.as_deref() == Some("claude-haiku-4-5")));
    let installed = models(Some(vec!["llama3.2:3b".to_owned()]));
    assert_eq!(commands(&installed) + 1, commands(&all));
}

#[test]
fn the_preview_comes_from_the_open_report_or_the_last_scan() {
    let dir = tempfile::tempdir().unwrap();
    let env = Environment {
        user_sid: Some("S-1-5-21-1".to_owned()),
        ..Environment::fake(&dir.path().join("pc"))
    };
    let owner = env.owner_tag();
    let page = Page::new(AppState {
        env: OnceCell::new_with(Some(Arc::new(env))),
        preview_items: |report, config, mode| {
            assert_eq!((config.llm.mode, mode), (LlmMode::Off, LlmMode::Local));
            let unknown = report.findings.iter();
            unknown.map(|finding| json!(finding.title)).collect()
        },
        ..state(dir.path())
    });
    let preview = || block_on(llm_preview(page.state(), LlmMode::Local)).unwrap();
    let example = preview();
    assert_eq!((example.items.len(), example.scan_finished_at), (3, None));

    let at = |seconds| OffsetDateTime::from_unix_timestamp(seconds).unwrap();
    let scan = |name, seconds, owner| ScanReport {
        finished_at: at(seconds),
        owner,
        ..report(vec![finding(name, Category::Unknown)])
    };
    let scans = page.state().data_dir.as_ref().unwrap().scans();
    std::fs::create_dir_all(&scans).unwrap();
    for saved in [
        scan(r"{HOME}\old", 10, owner.clone()),
        scan(r"{HOME}\last", 20, owner),
        scan(r"{HOME}\foreign", 30, Some("somebody".to_owned())),
    ] {
        sk_engine::save_changed_scan(&scans, &saved).unwrap();
    }
    let last = LlmPreviewDto {
        items: vec![json!(r"{HOME}\last")],
        scan_finished_at: Some(at(20)),
    };
    assert_eq!(preview(), last);

    let open = scan(r"{HOME}\open", 5, None);
    page.state().open_report(open, Default::default());
    assert_eq!(preview().items, [json!(r"{HOME}\open")]);
    // Without unknown folders another scan would only confuse.
    page.state().open_report(report(vec![]), Default::default());
    assert_eq!(preview(), example);
}

/// The scan that asks and the end of its work.
fn asking(page: &Page, can_remember: bool) -> JobId {
    let spec = JobSpec {
        kind: JobKind::Scan,
        progress: Some(ScanProgress::new(
            &ScanOptions::default(),
            std::time::Instant::now(),
        )),
        crashed: CmdError::new("scan_internal"),
    };
    let app = page.handle().clone();
    let job = jobs::start(page.handle(), spec, move |job| async move {
        jobs::test_page::ask(&app, job.id, can_remember).await;
        Ok(())
    })
    .unwrap();
    page.until(|(name, _)| *name == "sk://cloud-confirmation");
    job
}

fn answer(page: &Page, job: JobId, send: bool, remember: bool) -> Result<(), CmdError> {
    block_on(answer_cloud_confirmation(page.state(), job, send, remember))
}

#[test]
fn only_the_first_answer_to_the_right_question_counts() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let not_pending = Err(CmdError::new("not_pending"));
    let pending = || block_on(get_cloud_confirmation(page.state())).unwrap();
    assert_eq!(answer(&page, JobId::nil(), true, true), not_pending);
    assert_eq!(pending(), None);

    let job = asking(&page, true);
    assert_eq!(pending().unwrap().job, job);
    assert_eq!(answer(&page, JobId::nil(), true, true), not_pending);
    assert_eq!(answer(&page, job, false, true), Ok(()));
    assert_eq!(pending(), None);
    assert_eq!(answer(&page, job, true, true), not_pending);
    page.until_end(job);
    let ask = page.state().config().llm.confirm_cloud_each_scan;
    assert!(
        ask,
        "a refusal is not remembered, and neither is a late answer"
    );
}

#[test]
fn a_consent_can_be_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let job = asking(&page, true);
    assert_eq!(answer(&page, job, true, false), Ok(()));
    page.until_end(job);
    assert!(page.state().config().llm.confirm_cloud_each_scan);
    let job = asking(&page, true);
    assert_eq!(answer(&page, job, true, true), Ok(()));
    page.until_end(job);
    assert!(!page.state().config().llm.confirm_cloud_each_scan);
}

/// The page has no checkbox then, but nothing depends on that.
#[test]
fn a_consent_for_one_scan_changes_no_settings() {
    for ask in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let page = Page::new(state(dir.path()));
        let mut config = Config::default();
        config.llm.confirm_cloud_each_scan = ask;
        let before = Arc::new(config);
        *page.state().config.write().unwrap() = Arc::clone(&before);

        let job = asking(&page, false);
        let pending = block_on(get_cloud_confirmation(page.state())).unwrap();
        assert!(!pending.unwrap().can_remember);
        assert_eq!(answer(&page, job, true, true), Ok(()));
        page.until_end(job);
        assert!(
            Arc::ptr_eq(&page.state().config(), &before),
            "nothing has been written, ask = {ask}"
        );
    }
}

#[test]
fn a_consent_that_cannot_be_remembered_still_counts() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(AppState {
        config_file: ConfigFileState::Newer,
        ..state(dir.path())
    });
    let job = asking(&page, true);
    let error = CmdError::new("config_read_only");
    assert_eq!(answer(&page, job, true, true), Err(error));
    let end = page.until_end(job);
    assert_eq!(end.last().unwrap().1["outcome"], "ok");
}
