use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::jobs::test_page::{Page, Received};
use crate::test_state::state;

const MINI: &str = include_str!("../../../../fixtures/samples/ludusavi/manifest-mini.yaml");

/// A server on this computer that gives `answers` one after another and then is silent, and
/// the requests it gets.
fn server(answers: Vec<String>) -> (String, Receiver<String>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}/manifest.yaml", listener.local_addr().unwrap());
    let (tx, requests) = channel();
    std::thread::spawn(move || {
        let mut answers = answers.into_iter();
        let mut silent = Vec::new();
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let request = read_request(&mut stream);
            let answer = answers.next();
            if let Some(answer) = &answer {
                stream.write_all(answer.as_bytes()).unwrap();
            } else {
                silent.push(stream);
            }
            if tx.send(request).is_err() {
                return;
            }
        }
    });
    (url, requests)
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut request = Vec::new();
    let mut byte = [0];
    while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
        request.push(byte[0]);
    }
    String::from_utf8(request).unwrap()
}

fn answer(status: &str, body: &str) -> String {
    let length = body.len();
    format!("HTTP/1.1 {status}\r\nETag: \"1\"\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
}

/// A page of a program that asks a server with `answers`.
fn page(dir: &tempfile::TempDir, answers: Vec<String>) -> (Page, Receiver<String>) {
    let (url, requests) = server(answers);
    let mut config = sk_core::config::Config::default();
    config.games.manifest_url = url;
    let state = crate::test_state::state_with(dir.path(), config);
    (Page::new(state), requests)
}

/// The two events an update ends with.
fn ends(job: JobId, outcome: Value, end: &str) -> [Received; 2] {
    let finished = json!({ "job": job, "kind": "manifest", "outcome": end, "error": null });
    [
        (
            "sk://manifest-updated",
            json!({ "job": job, "outcome": outcome }),
        ),
        ("sk://job-finished", finished),
    ]
}

#[test]
fn the_page_learns_what_came_of_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let answers = vec![answer("200 OK", MINI), answer("304 Not Modified", "")];
    let (page, requests) = page(&dir, answers);
    let job = start(page.handle()).unwrap();
    let events = page.until_end(job);
    let games = &events[0].1["outcome"]["games"];
    assert!(games.as_u64().unwrap() > 0);
    let updated = json!({ "kind": "updated", "games": games });
    assert_eq!(events, ends(job, updated, "ok"));

    // The second time it only asks whether there is something new.
    let job = start(page.handle()).unwrap();
    let not_modified = json!({ "kind": "not_modified" });
    assert_eq!(page.until_end(job), ends(job, not_modified, "ok"));
    let asked: Vec<_> = requests.try_iter().collect();
    assert!(!asked[0].to_lowercase().contains("if-none-match"));
    assert!(asked[1].to_lowercase().contains("if-none-match: \"1\""));
}

#[test]
fn a_failed_update_gets_into_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let (page, _requests) = page(&dir, vec![answer("500 Oops", "")]);
    let job = start(page.handle()).unwrap();
    let events = page.until_end(job);
    let failed = json!({ "kind": "failed", "reason": "HTTP 500" });
    assert_eq!(events[0].1["outcome"], failed);
    let end = &events[1].1;
    assert_eq!(end["outcome"], "error");
    assert_eq!(end["error"]["code"], "manifest_failed");
    assert_eq!(end["error"]["args"], json!({ "reason": "HTTP 500" }));
    assert!(end["error"]["journal_id"].is_string());
}

/// The server does not answer, so only the cancellation can end it.
#[test]
fn an_update_can_be_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let (page, requests) = page(&dir, vec![]);
    let job = start(page.handle()).unwrap();
    requests.recv_timeout(Duration::from_secs(60)).unwrap();
    let busy = start(page.handle()).unwrap_err();
    assert_eq!(busy, CmdError::new("busy"));
    page.state().jobs.cancel(job);
    let cancelled = json!({ "kind": "cancelled" });
    assert_eq!(page.until_end(job), ends(job, cancelled, "cancelled"));
}

#[test]
fn a_scan_stops_the_update_and_waits_for_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let (page, requests) = page(&dir, vec![]);
    let update = start(page.handle()).unwrap();
    requests.recv_timeout(Duration::from_secs(60)).unwrap();
    let spec = JobSpec {
        kind: JobKind::Scan,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    let scan = crate::jobs::start(page.handle(), spec, |_| async { Ok(()) }).unwrap();
    let events = page.until_end(scan);
    let [stopped, _] = ends(update, json!({ "kind": "cancelled" }), "cancelled");
    assert_eq!(events[0], stopped, "before the scan did anything");
}

#[test]
fn there_is_no_update_without_a_folder_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let error = CmdError::new("no_data_dir");
    let page = Page::new(AppState {
        data_dir: Err(error.clone()),
        ..state(dir.path())
    });
    assert_eq!(start(page.handle()), Err(error));
}
