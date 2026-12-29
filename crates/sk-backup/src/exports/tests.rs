//! Export phase tests (SPEC-10 T-10-09) on a fake runner and `MockBroker`; on every
//! OS, without processes and administrator rights.

#![allow(clippy::unwrap_used)]

use std::fs;

use serde_json::json;
use sk_core::events::{BackupPhase, Event};
use sk_core::model::Score;
use sk_core::win::elevation::MockBroker;

use super::test_util::*;
use super::*;
use crate::sink::DirSink;
use crate::{ExportFile, FindingStatus};

#[tokio::test]
async fn files_are_saved_with_their_real_size_and_hash() {
    let world = World::new();
    let app = export_with("wifi", json!({ "include_keys": false }));
    let runner = FakeExports::new(|_, _, out| Ok(nested_result(out)));
    let broker = no_broker();
    let mut out = world
        .run(&runner, &*broker, std::slice::from_ref(&app))
        .await;
    out.result.as_ref().unwrap();

    assert_eq!(world.saved("system/wifi/a.txt"), "one");
    assert_eq!(world.saved("system/wifi/sub/b.txt"), "second");
    assert_eq!(
        out.state.exports,
        [ManifestExport {
            finding_id: app.id.clone(),
            exporter_id: "wifi".to_owned(),
            params: json!({ "include_keys": false }),
            files: vec![
                saved("system/wifi/a.txt", "one"),
                saved("system/wifi/sub/b.txt", "second"),
            ],
            status: ExportStatus::Complete,
            elevated: false,
        }]
    );
    assert_eq!(status(&out, &app), FindingStatus::Complete);
    let totals = out.state.totals();
    assert_eq!((totals.files, totals.bytes, totals.errors), (2, 9, 0));
    assert!(broker.tasks().is_empty());
    assert!(world.temp_is_empty());

    // One "file" of the progress, with the bytes of its parts (FR-10-13).
    let mut steps = Vec::new();
    let phase = BackupPhase::Exports;
    assert_eq!(
        out.events.try_recv().unwrap(),
        Event::BackupPhaseStarted { phase }
    );
    while let Ok(event) = out.events.try_recv() {
        let Event::BackupProgress {
            bytes_done,
            files_done,
            current,
            ..
        } = event
        else {
            panic!("unexpected event");
        };
        assert_eq!(current.as_deref(), Some("wifi"));
        steps.push((bytes_done, files_done));
    }
    assert_eq!(steps, [(0, 0), (3, 0), (9, 0), (9, 1)]);
}

#[tokio::test]
async fn escaped_name_keeps_the_original() {
    let world = World::new();
    let app = export("git-bundle");
    let runner = FakeExports::new(|_, _, out| {
        Ok(write(
            out,
            &[("x-worktree/aux.txt", "a"), ("x.bundle", "b")],
        ))
    });
    let out = world
        .run(&runner, &*no_broker(), std::slice::from_ref(&app))
        .await;
    out.result.as_ref().unwrap();
    let path = "system/git-bundle/x-worktree/aux~sk.txt";
    assert_eq!(world.saved(path), "a");
    let escaped = ExportFile {
        original_name: Some("x-worktree/aux.txt".to_owned()),
        ..saved(path, "a")
    };
    let plain = saved("system/git-bundle/x.bundle", "b");
    let json = serde_json::to_value(&plain).unwrap();
    assert!(json.get("original_name").is_none());
    assert_eq!(out.state.exports[0].files, [escaped, plain]);
    assert_eq!(status(&out, &app), FindingStatus::Complete);
    assert!(world.temp_is_empty());
}

#[tokio::test]
async fn catalogue_order_with_the_checklist_last() {
    let world = World::new();
    let mut programs = export("programs");
    programs.score = Some(Score {
        value: 0.9,
        components: Default::default(),
    });
    let findings = [
        export("checklist"),
        export("git-bundle"),
        export("unknown"),
        programs,
        export("winget"),
    ];
    let runner = FakeExports::new(|id, _, out| {
        // `programs` reads the file of `winget`.
        let winget = out.join("..").join("winget").join("winget.txt");
        assert_eq!(winget.exists(), id != "winget");
        Ok(write(out, &[(&format!("{id}.txt"), id)]))
    });
    let out = world.run(&runner, &*no_broker(), &findings).await;
    out.result.unwrap();
    let order = ["winget", "programs", "git-bundle", "unknown", "checklist"];
    assert_eq!(runner.ids(), order);
    let listed: Vec<_> = out.state.exports.iter().map(|e| &e.exporter_id).collect();
    assert_eq!(listed, order);
}

#[tokio::test]
async fn exports_of_one_exporter_share_a_folder() {
    let world = World::new();
    let findings = [
        export_with("git-bundle", json!({ "repo": "a" })),
        export_with("git-bundle", json!({ "repo": "b" })),
        export_with("git-bundle", json!({ "repo": "c" })),
    ];
    // Takes a free name, as the real exporter does, except for the last repository.
    let runner = FakeExports::new(|_, params, out| {
        let repo = params["repo"].as_str().unwrap();
        let free = repo == "c" || !out.join("x.bundle").exists();
        let name = if free { "x.bundle" } else { "x-2.bundle" };
        Ok(write(out, &[(name, repo)]))
    });
    let out = world.run(&runner, &*no_broker(), &findings).await;
    out.result.as_ref().unwrap();
    assert_eq!(world.saved("system/git-bundle/x.bundle"), "a");
    assert_eq!(world.saved("system/git-bundle/x-2.bundle"), "b");
    // Never overwritten in the backup.
    assert_eq!(codes(&out), [ErrorCode::NameInvalid]);
    assert_eq!(status(&out, &findings[1]), FindingStatus::Complete);
    assert_eq!(status(&out, &findings[2]), FindingStatus::Failed);
    assert_eq!(out.state.exports[2].status, ExportStatus::Failed);
}

#[tokio::test]
async fn elevated_export_goes_through_the_broker_only() {
    for (exit_code, warnings) in [(0, 0), (5, 1)] {
        let world = World::new();
        let drivers = export_with("drivers", json!({ "only_third_party": true }));
        let findings = [drivers.clone(), export("hosts")];
        let runner = FakeExports::writing().elevated(&["drivers"]);
        let broker = WritingBroker {
            files: &[("oem1/oem1.inf", "[Version]"), ("oem1/x.sys", "MZ")],
            exit_code,
            mock: MockBroker::new(),
        };
        let out = world.run(&runner, &broker, &findings).await;
        out.result.as_ref().unwrap();
        assert_eq!(runner.ids(), ["hosts"]);
        assert_eq!(
            broker.mock.tasks(),
            [ElevatedTask::ExportDrivers {
                out_dir: world.temp().join("exports").join("drivers"),
            }]
        );
        let export = &out.state.exports[0];
        assert!(export.elevated);
        assert_eq!(export.status, ExportStatus::Complete);
        assert_eq!(
            export.files,
            [
                saved("system/drivers/oem1/oem1.inf", "[Version]"),
                saved("system/drivers/oem1/x.sys", "MZ"),
            ]
        );
        assert!(!out.state.exports[1].elevated);
        assert_eq!(status(&out, &drivers), FindingStatus::Complete);
        assert_eq!(out.state.export_warnings.len(), warnings);
        assert!(world.temp_is_empty());
    }
}

#[tokio::test]
async fn cloud_only_warnings_are_errors_and_others_are_kept() {
    let world = World::new();
    let home = world.path().join("pc").join("Users").join("user");
    fs::create_dir_all(&home).unwrap();
    let font = home.join("a.ttf");
    fs::write(&font, b"12345").unwrap();
    let font = font.to_str().unwrap().to_owned();
    let foreign = r"Q:\backup\user\b.ttf";

    // With a saved file, and with nothing but the warning.
    for (id, files, export_status) in [
        ("fonts", 1, ExportStatus::Complete),
        ("hosts", 0, ExportStatus::Failed),
    ] {
        let world_ = World::new();
        let font_arg = font.clone();
        let runner = FakeExports::new(move |_, _, out| {
            let mut result = write(out, &[("a", "x")][..files]);
            result.warnings = vec![
                issue("issue.system.cloud_only", &[("path", &font_arg)]),
                issue(
                    "issue.system.file_copy_failed",
                    &[("path", foreign), ("error", "denied")],
                ),
            ];
            Ok(result)
        });
        let app = export(id);
        let mut sink = DirSink::create(&world_.out()).unwrap();
        let out = world
            .run_into(
                &mut sink,
                &world.temp(),
                &runner,
                &*no_broker(),
                std::slice::from_ref(&app),
            )
            .await;
        out.result.as_ref().unwrap();
        assert_eq!(codes(&out), [ErrorCode::CloudOnly]);
        let source = out.state.errors[0].source.as_ref().unwrap();
        assert_eq!(*source, path_template(Path::new(&font), &world.env));
        let outcome = &out.state.findings[&app.id];
        assert_eq!((outcome.cloud_only_files, outcome.cloud_only_bytes), (1, 5));
        assert_eq!(outcome.status(), FindingStatus::Partial);
        assert_eq!(out.state.exports[0].status, export_status);

        let [warning] = &out.state.export_warnings[..] else {
            panic!("{:?}", out.state.export_warnings);
        };
        assert_eq!(warning.finding, app.id);
        assert_eq!(warning.issue.message_key, "issue.system.file_copy_failed");
        assert_eq!(warning.issue.message_args["error"], "denied");
        let path = &warning.issue.message_args["path"];
        assert!(!path.contains("user"), "{path}");
        assert!(path.contains("b.ttf"), "{path}");
    }
}

/// SPEC-06 T-06-18: in the manifest, and so in the report.
#[tokio::test]
async fn an_incomplete_registry_key_is_an_error() {
    let world = World::new();
    let runner = FakeExports::new(|_, _, out| {
        let mut result = write(out, &[("fonts.reg", "x")]);
        let args = [("key", r"HKCU\Fonts")];
        result.warnings = vec![issue("issue.system.registry_incomplete", &args)];
        Ok(result)
    });
    let app = export("fonts");
    let out = world
        .run(&runner, &*no_broker(), std::slice::from_ref(&app))
        .await;
    out.result.as_ref().unwrap();
    assert_eq!(codes(&out), [ErrorCode::Incomplete]);
    let message = &out.state.errors[0].message;
    assert!(
        message.starts_with(r"HKCU\Fonts is saved incompletely"),
        "{message}"
    );
    assert!(out.state.export_warnings.is_empty());
    assert_eq!(out.state.exports[0].status, ExportStatus::Complete);
    assert_eq!(out.state.findings[&app.id].status(), FindingStatus::Partial);
}

/// The real `checklist` exporter gets the facts and sees the files of the others.
#[tokio::test]
async fn checklist_gets_params_and_reads_the_other_exports() {
    let mut repo = export_with("git-bundle", json!({ "repo": "a" }));
    repo.category = sk_core::model::Category::Credentials;
    let findings = [
        export("checklist"),
        repo,
        export("drivers"),
        export("winget"),
    ];
    let runner = FakeExports::new(|id, _, out| match id {
        "winget" => Ok(write(out, &[("winget.json", "{}")])),
        _ => {
            let mut result = write(out, &[("a.bundle", "x")]);
            result.warnings = vec![issue("issue.system.cloud_only", &[("path", "x")])];
            Ok(result)
        }
    })
    .elevated(&["drivers"])
    .real(&["checklist"]);

    let params = json!({
        "credentials": true, "browsers": false, "unpushed_repos": 1, "cloud_only_files": 1
    });
    let mut texts = Vec::new();
    for denied in [false, true] {
        let world = World::new();
        let writing = WritingBroker {
            files: &[("a.inf", "x")],
            exit_code: 0,
            mock: MockBroker::new(),
        };
        let refusing = MockBroker::new().with_result(Err(ElevationError::Denied));
        let broker: &dyn ElevationBroker = if denied { &refusing } else { &writing };
        let out = world.run(&runner, broker, &findings).await;
        out.result.as_ref().unwrap();
        let last = out.state.exports.last().unwrap();
        assert_eq!(last.exporter_id, "checklist");
        assert_eq!(last.params, params);
        texts.push(world.saved("system/checklist/checklist.md"));
    }
    // One more item: the drivers were not exported.
    let items = |text: &str| text.matches("- [ ]").count();
    assert_eq!(items(&texts[1]), items(&texts[0]) + 1);
}

#[tokio::test]
async fn only_new_temporary_folders_are_used_and_removed() {
    let world = World::new();
    let foreign = world.temp().join("exports").join("wifi");
    fs::create_dir_all(&foreign).unwrap();
    fs::write(foreign.join("mine"), "x").unwrap();
    // An id from a report never leads out of the temporary folder.
    let findings = [export("wifi"), export("../../evil")];
    let runner = FakeExports::new(|_, _, out| Ok(write(out, &[("a", "x")])));
    let out = world.run(&runner, &*no_broker(), &findings).await;
    out.result.unwrap();
    let staging = world.temp().join("exports-2");
    for (_, _, dir) in runner.calls.lock().unwrap().iter() {
        assert_eq!(dir.parent(), Some(staging.as_path()));
    }
    assert!(foreign.join("mine").exists());
    assert!(!staging.exists());
}
