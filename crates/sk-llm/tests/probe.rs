//! `probe_server` and `endpoint_is_local` for the settings screen (SPEC-08
//! T-08-17) against local `wiremock` servers. No real network: every probed
//! endpoint is on 127.0.0.1.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::net::TcpListener;

use serde_json::{json, Value};
use sk_core::config::LocalLlmKind;
use sk_llm::{endpoint_is_local, probe_server, LlmError};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// A server that answers `GET` on the given paths and 404 elsewhere.
async fn server(answers: &[(&str, Value)]) -> MockServer {
    let server = MockServer::start().await;
    for (at, body) in answers {
        Mock::given(method("GET"))
            .and(path(*at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    server
}

fn openai_models() -> (&'static str, Value) {
    let models = json!({"object": "list", "data": [{"id": "qwen2.5-7b-instruct"}]});
    ("/v1/models", models)
}

#[tokio::test]
async fn ollama_wins_although_it_serves_the_openai_api_too() {
    let server = server(&[
        ("/api/version", json!({"version": "0.40.6"})),
        ("/api/tags", json!({"models": [{"name": "qwen3.5:9b"}]})),
        openai_models(),
    ])
    .await;
    let uri = server.uri();
    let found = probe_server(&format!(" {uri} ")).await.unwrap().unwrap();
    assert_eq!(found.kind, LocalLlmKind::Ollama);
    assert_eq!(found.endpoint, uri);
    assert_eq!(found.models, ["qwen3.5:9b"]);
    assert_eq!(found.server_version.as_deref(), Some("0.40.6"));
    let requests = server.received_requests().await.unwrap();
    assert!(requests.iter().all(|r| r.url.path() != "/v1/models"));
}

#[tokio::test]
async fn an_openai_compatible_server_is_recognized() {
    let server = server(&[openai_models()]).await;
    let found = probe_server(&server.uri()).await.unwrap().unwrap();
    assert_eq!(found.kind, LocalLlmKind::OpenaiCompat);
    assert_eq!(found.endpoint, server.uri());
    assert_eq!(found.models, ["qwen2.5-7b-instruct"]);
    assert_eq!(found.server_version, None);
}

#[tokio::test]
async fn other_servers_and_closed_ports_are_none() {
    let other = server(&[]).await;
    assert_eq!(probe_server(&other.uri()).await, Ok(None));

    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .unwrap()
        .port();
    let closed = format!("http://127.0.0.1:{port}");
    assert_eq!(probe_server(&closed).await, Ok(None));
}

#[tokio::test]
async fn an_invalid_address_is_an_error() {
    for bad in ["", "localhost:11434", "ftp://127.0.0.1", "127.0.0.1 11434"] {
        let probed = probe_server(bad).await;
        assert!(matches!(probed, Err(LlmError::Unreachable(_))), "{bad}");
        let local = endpoint_is_local(bad);
        assert!(matches!(local, Err(LlmError::Unreachable(_))), "{bad}");
    }
}

#[test]
fn only_loopback_addresses_are_local() {
    for local in [
        "http://127.0.0.1:11434",
        "http://127.8.8.8",
        "http://LOCALHOST:1234/",
        "http://[::1]:8080",
    ] {
        assert_eq!(endpoint_is_local(local), Ok(true), "{local}");
    }
    for remote in [
        "http://192.168.1.5:11434",
        "https://llm.example.com",
        "http://localhost.example.com",
        "http://0.0.0.0:11434",
    ] {
        assert_eq!(endpoint_is_local(remote), Ok(false), "{remote}");
    }
}
