//! Failures of the export phase (SPEC-10 T-10-09): refused rights, failed exporters,
//! unusable files, cancellation, a full disk.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::{self, ErrorKind, Read};

use serde_json::json;
use sk_core::win::elevation::MockBroker;

use super::test_util::*;
use super::*;
use crate::sink::{DirSink, SinkEntry, SinkError};
use crate::FindingStatus;

#[tokio::test]
async fn elevation_errors() {
    use ElevationError as E;
    let failed = E::HelperFailed {
        code: 1,
        message: "boom".to_owned(),
    };
    for (error, status_, code, elevated) in [
        (
            E::Denied,
            ExportStatus::ElevationDenied,
            ErrorCode::ElevationDenied,
            false,
        ),
        (
            E::Unsupported,
            ExportStatus::ElevationDenied,
            ErrorCode::ElevationDenied,
            false,
        ),
        (failed, ExportStatus::Failed, ErrorCode::ExportFailed, true),
        (
            E::Timeout,
            ExportStatus::Failed,
            ErrorCode::ExportFailed,
            true,
        ),
        (
            E::Protocol("bad".to_owned()),
            ExportStatus::Failed,
            ErrorCode::ExportFailed,
            true,
        ),
    ] {
        let world = World::new();
        let findings = [export("drivers"), export("hosts")];
        let runner = FakeExports::writing().elevated(&["drivers"]);
        let broker = MockBroker::new().with_result(Err(error.clone()));
        let out = world.run(&runner, &broker, &findings).await;
        out.result.as_ref().unwrap();
        assert_eq!(codes(&out), [code], "{error}");
        assert_eq!(out.state.errors[0].message, error.to_string());
        assert_eq!(out.state.exports[0].status, status_);
        assert_eq!(out.state.exports[0].elevated, elevated, "{error}");
        assert_eq!(status(&out, &findings[0]), FindingStatus::Failed);
        // The backup goes on.
        assert_eq!(status(&out, &findings[1]), FindingStatus::Complete);
    }
}

#[tokio::test]
async fn elevated_export_needs_an_empty_folder() {
    let world = World::new();
    let findings = [
        export_with("drivers", json!({ "n": 1 })),
        export_with("drivers", json!({ "n": 2 })),
    ];
    let runner = FakeExports::writing().elevated(&["drivers"]);
    let broker = WritingBroker {
        files: &[("a.inf", "x")],
        exit_code: 0,
        mock: MockBroker::new(),
    };
    let out = world.run(&runner, &broker, &findings).await;
    out.result.as_ref().unwrap();
    assert_eq!(broker.mock.tasks().len(), 1);
    assert_eq!(codes(&out), [ErrorCode::ExportFailed]);
    assert_eq!(status(&out, &findings[0]), FindingStatus::Complete);
    assert_eq!(status(&out, &findings[1]), FindingStatus::Failed);
}

#[tokio::test]
async fn export_errors_do_not_stop_the_phase() {
    type Make = fn() -> ExportError;
    let cases: [(Make, ExportStatus, ErrorCode, FindingStatus); 5] = [
        (
            || ExportError::NotAvailable,
            ExportStatus::Unavailable,
            ErrorCode::ExportFailed,
            FindingStatus::Skipped,
        ),
        (
            || ExportError::NeedsElevation,
            ExportStatus::ElevationDenied,
            ErrorCode::ElevationDenied,
            FindingStatus::Failed,
        ),
        (
            || ExportError::Timeout,
            ExportStatus::Failed,
            ErrorCode::ExportFailed,
            FindingStatus::Failed,
        ),
        (
            || ExportError::ProcessFailed {
                code: 5,
                stderr: r"cannot open C:\Users\user\x".to_owned(),
            },
            ExportStatus::Failed,
            ErrorCode::ExportFailed,
            FindingStatus::Failed,
        ),
        (
            || ExportError::Io(io::Error::other("disk")),
            ExportStatus::Failed,
            ErrorCode::ExportFailed,
            FindingStatus::Failed,
        ),
    ];
    for (make, export_status, code, finding_status) in cases {
        let world = World::new();
        let findings = [export("winget"), export("checklist")];
        let runner = FakeExports::new(move |id, _, out| {
            if id == "winget" {
                write(out, &[("winget.json", "part")]);
                return Err(make());
            }
            // The checklist must not take leftovers for an export.
            assert!(!out.join("..").join("winget").exists());
            Ok(write(out, &[("checklist.md", "x")]))
        });
        let out = world.run(&runner, &*no_broker(), &findings).await;
        out.result.as_ref().unwrap();
        assert_eq!(codes(&out), [code]);
        assert_eq!(out.state.exports[0].status, export_status);
        assert!(out.state.exports[0].files.is_empty());
        assert_eq!(status(&out, &findings[0]), finding_status);
        assert_eq!(status(&out, &findings[1]), FindingStatus::Complete);
        assert!(!world.out().join("system").join("winget").exists());
        assert!(world.temp_is_empty());
    }
}

#[tokio::test]
async fn files_that_cannot_be_saved() {
    let world = World::new();
    fs::write(world.temp().join("secret"), "x").unwrap();
    let app = export("wifi");
    let runner = FakeExports::new(|_, _, out| {
        write(out, &[("good", "x"), ("folder/x", "y")]);
        let files = ["../../secret", "good/../good", "missing", "folder", "good"];
        Ok(reported(&files))
    });
    let out = world
        .run(&runner, &*no_broker(), std::slice::from_ref(&app))
        .await;
    out.result.as_ref().unwrap();
    let codes = codes(&out);
    assert_eq!(codes[..2], [ErrorCode::NameInvalid; 2]);
    assert_eq!(codes[2], ErrorCode::NotFound);
    assert_eq!(codes.len(), 4);
    assert_eq!(out.state.exports[0].files, [saved("system/wifi/good", "x")]);
    assert_eq!(out.state.exports[0].status, ExportStatus::Complete);
    assert_eq!(status(&out, &app), FindingStatus::Partial);
}

#[tokio::test]
async fn result_without_files_is_unavailable() {
    let world = World::new();
    let app = export("wifi");
    let runner = FakeExports::new(|_, _, _| Ok(reported(&[])));
    let out = world
        .run(&runner, &*no_broker(), std::slice::from_ref(&app))
        .await;
    assert_eq!(codes(&out), [ErrorCode::ExportFailed]);
    assert_eq!(out.state.exports[0].status, ExportStatus::Unavailable);
    assert_eq!(status(&out, &app), FindingStatus::Skipped);
}

#[tokio::test]
async fn cancel_stops_the_phase() {
    // In a plain export and in an elevated one.
    for elevated in [false, true] {
        let world = World::new();
        let findings = [export("drivers"), export("hosts")];
        let cancel = world.cancel.clone();
        let mut runner = FakeExports::new(move |_, _, out| {
            write(out, &[("part", "x")]);
            cancel.cancel();
            Err(ExportError::Cancelled)
        });
        if elevated {
            runner = runner.elevated(&["drivers"]);
        }
        let broker = MockBroker::new().with_result(Err(ElevationError::Cancelled));
        let out = world.run(&runner, &broker, &findings).await;
        assert!(matches!(out.result, Err(FilesError::Cancelled)));
        assert!(out.state.findings[&findings[0].id].interrupted);
        assert!(!out.state.findings.contains_key(&findings[1].id));
        assert_eq!(out.state.exports.len(), 1);
        assert!(out.state.errors.is_empty());
        assert!(world.temp_is_empty());
    }
}

/// Stops with `error` at the second file; cancels when there is none.
struct StopAtSecond {
    inner: DirSink,
    files: u32,
    error: Option<ErrorKind>,
}

impl ArchiveSink for StopAtSecond {
    fn add_file(
        &mut self,
        entry: &SinkEntry<'_>,
        content: &mut dyn Read,
        cancel: &CancellationToken,
    ) -> Result<u64, SinkError> {
        self.files += 1;
        match self.error {
            _ if self.files == 1 => self.inner.add_file(entry, content, cancel),
            Some(kind) => Err(SinkError::Target(kind.into())),
            None => Err(SinkError::Cancelled),
        }
    }
    fn add_dir(&mut self, _: &SinkEntry<'_>) -> Result<(), SinkError> {
        Ok(())
    }
    fn size(&self) -> u64 {
        0
    }
    fn seal(&mut self) -> Result<u64, SinkError> {
        unreachable!("only the session finishes a container")
    }
    fn reopen(&mut self) -> Result<(), SinkError> {
        unreachable!("only the session finishes a container")
    }
    fn retract(&mut self, _: &str) -> Result<(), SinkError> {
        unreachable!("only the session finishes a container")
    }
    fn finish(self: Box<Self>) -> Result<u64, SinkError> {
        Ok(0)
    }
}

#[tokio::test]
async fn stop_while_saving_lists_what_is_saved() {
    for error in [None, Some(ErrorKind::StorageFull)] {
        let world = World::new();
        let app = export("wifi");
        let mut sink = StopAtSecond {
            inner: DirSink::create(&world.out()).unwrap(),
            files: 0,
            error,
        };
        let runner = FakeExports::new(|_, _, out| Ok(nested_result(out)));
        let out = world
            .run_into(
                &mut sink,
                &world.temp(),
                &runner,
                &*no_broker(),
                std::slice::from_ref(&app),
            )
            .await;
        match (&out.result, error) {
            (Err(FilesError::Cancelled), None) => {}
            (Err(FilesError::Target(e)), Some(kind)) => assert_eq!(e.kind(), kind),
            (result, _) => panic!("{result:?}"),
        }
        let export = &out.state.exports[0];
        assert_eq!(export.files, [saved("system/wifi/a.txt", "one")]);
        assert_eq!(export.status, ExportStatus::Failed);
        assert_eq!(status(&out, &app), FindingStatus::Partial);
        assert!(world.temp_is_empty());
    }
}

#[tokio::test]
async fn unusable_temp_folder_is_an_error_of_the_finding() {
    let world = World::new();
    let app = export("wifi");
    let runner = FakeExports::writing();
    let mut sink = DirSink::create(&world.out()).unwrap();
    let out = world
        .run_into(
            &mut sink,
            &world.temp().join("missing"),
            &runner,
            &*no_broker(),
            std::slice::from_ref(&app),
        )
        .await;
    out.result.as_ref().unwrap();
    assert_eq!(codes(&out), [ErrorCode::Io]);
    assert_eq!(status(&out, &app), FindingStatus::Failed);
    assert_eq!(out.state.exports[0].status, ExportStatus::Failed);
    assert!(runner.ids().is_empty());
}
