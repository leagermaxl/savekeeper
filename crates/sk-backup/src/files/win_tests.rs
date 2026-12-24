//! Windows tests of the file phase (SPEC-10 §5, §6): locked files, junctions,
//! long paths.

#![allow(clippy::unwrap_used)]

use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use sk_core::env::KnownFolder;
use sk_core::path::to_extended;

use super::test_fs::World;
use super::*;
use crate::sink::{DirSink, ZipSink};
use crate::{EntryKind, FindingStatus, RetryPolicy};

fn hold_exclusively(path: &Path) -> File {
    OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .unwrap()
}

#[test]
fn locked_file_is_recorded_with_its_process_and_can_be_saved_later() {
    let world = World::new();
    world.write(r"{APPDATA}\App\a", b"x");
    let path = world.write(r"{APPDATA}\App\History", b"sqlite");
    let app = world.set(r"{APPDATA}\App", &[], &[]);
    let holder = hold_exclusively(&path);

    let mut sink = DirSink::create(&world.out()).unwrap();
    let mut out = world.run_into(&mut sink, std::slice::from_ref(&app));
    out.result.unwrap();
    assert_eq!(out.entries.len(), 1);
    assert!(out.state.errors.is_empty());
    assert_eq!(out.state.findings[&app.id].status(), FindingStatus::Partial);
    let locked = out.state.locked.remove(0);
    let entry = locked.to_manifest();
    assert_eq!(entry.source.as_str(), r"{APPDATA}\App\History");
    assert!(entry.processes.iter().any(|p| p.pid == std::process::id()));

    // The job alone is enough to save the file once it is released.
    drop(holder);
    out.state.outcome(&app.id).locked -= 1;
    let mut log = EntryLog::create(&world.dir.path().join("retry.jsonl")).unwrap();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    FilePhase {
        env: &world.env,
        scanner: &world.fs,
        excludes: &world.excludes,
        excludes_names_only: &world.excludes_names_only,
        retry: &world.retry,
        cancel: &world.cancel,
        sink: &mut sink,
        log: &mut log,
        progress: &mut Progress::new(tx, 0, 0),
        state: &mut out.state,
    }
    .save_file(locked.job)
    .unwrap();
    assert_eq!(out.state.findings[&app.id].files, 2);
    assert_eq!(
        out.state.findings[&app.id].status(),
        FindingStatus::Complete
    );
    let copy = world
        .out()
        .join(format!("files/{}/History", app.id.as_str()));
    assert_eq!(fs::read(copy).unwrap(), b"sqlite");
}

/// `LockFileEx` on a byte range: the open succeeds, the read fails, and the
/// whole entry is repeated until the lock is gone.
#[test]
fn lock_violation_while_reading_retries_the_entry() {
    let mut world = World::new();
    world.retry = RetryPolicy {
        attempts: 100,
        delays_ms: vec![20],
    };
    let path = world.write(r"{APPDATA}\App\mail.ost", b"mail");
    let holder = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    holder.lock().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        holder.unlock().unwrap();
    });
    let zip_path = world.dir.path().join("out.zip");
    let mut sink = ZipSink::create(&zip_path, 6).unwrap();
    let out = world.run_into(&mut sink, &[world.set(r"{APPDATA}\App", &[], &[])]);
    release.join().unwrap();
    out.result.unwrap();
    assert_eq!(out.state.totals().files, 1);
    assert!(out.state.locked.is_empty());
    Box::new(sink).finish().unwrap();
    let zip = zip::ZipArchive::new(File::open(zip_path).unwrap()).unwrap();
    assert_eq!(zip.len(), 1);
}

#[test]
fn lock_violation_that_stays_is_locked() {
    let world = World::new();
    let path = world.write(r"{APPDATA}\mail.ost", b"mail");
    let holder = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    holder.lock().unwrap();
    let mail = world.file(r"{APPDATA}\mail.ost");
    let out = world.run(std::slice::from_ref(&mail));
    holder.unlock().unwrap();
    out.result.unwrap();
    assert_eq!(out.state.locked.len(), 1);
    assert!(out.entries.is_empty());
    assert_eq!(out.state.findings[&mail.id].status(), FindingStatus::Failed);
}

fn junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap()
        .status;
    assert!(status.success());
}

#[test]
fn junctions_are_recorded_and_not_followed() {
    let world = World::new();
    let real = world.write(r"{DOCUMENTS}\real\f", b"x");
    world.write(r"{APPDATA}\App\file", b"x");
    junction(&world.path(r"{APPDATA}\App\link"), real.parent().unwrap());
    let moved = world.path(r"{APPDATA}\Moved");
    junction(&moved, real.parent().unwrap());

    let app = world.set(r"{APPDATA}\App", &[], &[]);
    let root = world.set(r"{APPDATA}\Moved", &[], &[]);
    let out = world.run(&[app.clone(), root.clone()]);
    out.result.unwrap();
    assert_eq!(out.entries.len(), 3);
    let link = &out.entries[1];
    assert_eq!(link.kind, EntryKind::Symlink);
    assert_eq!(link.source.as_str(), r"{APPDATA}\App\link");
    assert_eq!(link.link_target.as_deref(), Some(r"{DOCUMENTS}\real"));
    assert_eq!(
        out.state.findings[&app.id].status(),
        FindingStatus::Complete
    );
    // A finding whose root is a link saves nothing and says so.
    assert_eq!(
        out.entries[2].archive_path,
        format!("files/{}", root.id.as_str())
    );
    assert_eq!(
        out.state.findings[&root.id].status(),
        FindingStatus::Skipped
    );
    assert_eq!(out.state.errors[0].code, ErrorCode::NotFound);
}

#[test]
fn long_paths_are_saved() {
    let world = World::new();
    let root = world.path(r"{APPDATA}\App");
    let mut deep = root.clone();
    while deep.as_os_str().len() < 400 {
        deep.push("folder-with-a-rather-long-name");
    }
    fs::create_dir_all(to_extended(&deep)).unwrap();
    let file = deep.join("f.txt");
    fs::write(to_extended(&file), b"deep").unwrap();
    // The test scanner has no long path support: name the file itself.
    let mut finding = world.file(r"{APPDATA}\App\f.txt");
    if let Target::File { path, resolved } = &mut finding.target {
        *path = PathTemplate::from_path(&file, &world.env);
        *resolved = to_extended(&file);
    }
    let out = world.run(&[finding]);
    out.result.unwrap();
    assert_eq!(out.entries[0].size, 4);
    assert!(out.entries[0]
        .source
        .as_str()
        .starts_with(r"{APPDATA}\App\"));
}

/// §4.3: `include` does not apply to a link to a folder.
#[test]
fn junction_is_recorded_regardless_of_include() {
    let world = World::new();
    let real = world.write(r"{DOCUMENTS}\real\f", b"x");
    world.write(r"{APPDATA}\App\a.sav", b"x");
    world.write(r"{APPDATA}\App\a.log", b"x");
    junction(&world.path(r"{APPDATA}\App\link"), real.parent().unwrap());
    let sav = world.set(r"{APPDATA}\App", &["*.sav"], &[]);
    let all = world.set(r"{APPDATA}\App", &[], &[]);
    let out = world.run(&[all, sav.clone()]);
    out.result.as_ref().unwrap();
    // The finding with `include` records it, the other one does not repeat it.
    assert_eq!(
        out.sources(),
        [
            r"{APPDATA}\App\a.log",
            r"{APPDATA}\App\a.sav",
            r"{APPDATA}\App\link",
        ]
    );
    assert_eq!(out.entries[2].kind, EntryKind::Symlink);
    assert_eq!(out.entries[2].finding_id, sav.id);
}

#[test]
fn link_targets_hide_the_user_name() {
    let mut env = Environment::fake(Path::new(r"C:\"));
    env.user_name = "Max".to_owned();
    env.known_folders
        .insert(KnownFolder::Home, r"C:\Users\Max".into());
    let root = Path::new(r"C:\Data\App");
    let link = root.join(r"sub\link");
    let convert = |target: &str| links::convert(Path::new(target), &link, root, &env);

    assert_eq!(convert(r"C:\Users\Max\Saves"), r"{HOME}\Saves");
    assert_eq!(convert(r"\Users\Max\Saves"), r"{HOME}\Saves");
    assert_eq!(convert(r"..\..\..\Users\Max\Saves"), r"{HOME}\Saves");
    // Leaves the root and comes back.
    assert_eq!(
        convert(r"..\..\..\Users\Max\..\..\Data\App\x"),
        r"{DRIVE:C}\Data\App\x"
    );
    assert_eq!(convert(r"..\other\file"), r"..\other\file");
    assert_eq!(
        convert(r"D:\Old\Max\Saves"),
        r"{DRIVE:D}\Old\<redacted>\Saves"
    );
    // The root itself is the link: a relative target is outside.
    assert_eq!(
        links::convert(Path::new("Moved"), root, root, &env),
        r"{DRIVE:C}\Data\Moved"
    );
}
