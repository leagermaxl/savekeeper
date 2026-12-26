use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use sk_core::config::Config;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;

const MINI: &str = include_str!("../../../../fixtures/samples/ludusavi/manifest-mini.yaml");

fn store(url: String, data: &Path) -> ManifestStore {
    let mut config = Config::default();
    config.games.manifest_url = url;
    ManifestStore::new(&config, data)
}

/// The user presses «Cancel» when the request has arrived.
struct CancelledMeanwhile(CancellationToken);

impl Respond for CancelledMeanwhile {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        self.0.cancel();
        ResponseTemplate::new(200)
            .set_body_string(MINI)
            .set_delay(Duration::from_secs(600))
    }
}

#[tokio::test]
async fn a_download_can_be_cancelled() {
    let server = MockServer::start().await;
    let cancel = CancellationToken::new();
    Mock::given(method("GET"))
        .respond_with(CancelledMeanwhile(cancel.clone()))
        .expect(1)
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(server.uri(), dir.path());
    // Cancelled during the request, then before it.
    for _ in 0..2 {
        let result = store.update_or_cancel(false, &cancel).await;
        assert!(matches!(result, Err(GamesError::Cancelled)), "{result:?}");
    }
    assert!(!dir.path().join("cache").exists());
}

#[test]
fn the_time_of_the_last_check() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(String::new(), dir.path());
    let cache = dir.path().join("cache");
    let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
    let write = |name: &str, time| {
        let file = File::create(cache.join(name)).unwrap();
        file.set_modified(time).unwrap();
    };
    fs::create_dir(&cache).unwrap();
    // What is left without its manifest says nothing.
    write(super::super::ETAG, at(3_000_000));
    assert_eq!(store.checked_at(), None);
    write(super::super::YAML, at(1_000_000));
    assert_eq!(store.checked_at(), Some(at(3_000_000).into()));

    let other = tempfile::tempdir().unwrap();
    let store = ManifestStore::new(&Config::default(), other.path());
    fs::create_dir(other.path().join("cache")).unwrap();
    let yaml = File::create(other.path().join("cache").join(super::super::YAML)).unwrap();
    yaml.set_modified(at(1_000_000)).unwrap();
    assert_eq!(store.checked_at(), Some(at(1_000_000).into()));
}
