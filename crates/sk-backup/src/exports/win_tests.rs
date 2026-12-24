//! Export phase tests that need Windows: links in the exported files.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::process::Command;

use super::test_util::*;
use super::*;
use crate::FindingStatus;

/// A junction needs no administrator rights, unlike a symbolic link.
fn junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap()
        .status;
    assert!(status.success());
}

#[tokio::test]
async fn links_are_not_followed() {
    let world = World::new();
    let outside = world.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("secret"), "secret").unwrap();
    let app = export("wifi");
    let target = outside.clone();
    let runner = FakeExports::new(move |_, _, out| {
        let mut result = write(out, &[("good", "x")]);
        junction(&out.join("link"), &target);
        result
            .files
            .extend(reported(&["link/secret", "link"]).files);
        Ok(result)
    });
    let out = world
        .run(&runner, &*no_broker(), std::slice::from_ref(&app))
        .await;
    out.result.unwrap();
    let codes: Vec<_> = out.state.errors.iter().map(|e| e.code).collect();
    assert_eq!(codes, [ErrorCode::Io; 2]);
    assert_eq!(out.state.exports[0].files.len(), 1);
    assert_eq!(out.state.findings[&app.id].status(), FindingStatus::Partial);
    assert!(!world
        .out()
        .join("system")
        .join("wifi")
        .join("link")
        .exists());
    // Removing the temporary folder removes the junction, not what it points to.
    assert!(world.temp_is_empty());
    assert!(outside.join("secret").exists());
}

/// The helper refuses a path through a junction, so the real one is passed.
#[tokio::test]
async fn temp_folder_behind_a_junction_is_given_by_its_real_path() {
    let world = World::new();
    let link = world.path().join("link");
    junction(&link, &world.temp());
    let runner = FakeExports::writing();
    let mut sink = crate::sink::DirSink::create(&world.out()).unwrap();
    let out = world
        .run_into(&mut sink, &link, &runner, &*no_broker(), &[export("wifi")])
        .await;
    out.result.unwrap();
    let calls = runner.calls.lock().unwrap();
    assert_eq!(calls[0].2, world.temp().join("exports").join("wifi"));
    assert!(!calls[0].2.to_str().unwrap().starts_with(r"\\?\"));
}
