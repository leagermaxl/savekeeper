use serde_json::{json, Value};

use super::*;

/// A report of the step `programs` alone. `programs`: `(id, result)`.
pub fn restore_report(status: &str, step: &str, programs: &[(&str, &str)]) -> RestoreReport {
    let id = "11111111-2222-3333-4444-555555555555";
    let programs: Vec<Value> = programs
        .iter()
        .map(|(id, result)| json!({ "id": id, "result": result }))
        .collect();
    let report = json!({
        "restore_id": id, "backup_id": id, "owner": null, "status": status,
        "started_at": "2026-09-28T14:30:00Z", "finished_at": null,
        "steps": {
            "programs": step, "files": "skipped", "registry": "skipped", "wifi": "skipped",
            "drivers": "skipped"
        },
        "files": {
            "created": 0, "overwritten": 0, "renamed": 0, "skipped": 0, "identical": 0,
            "failed": 0, "not_tried": 0, "links": 0, "written_bytes": 0, "without_metadata": 0
        },
        "journal_path": "restores/x.jsonl", "restore_backup_dirs": [], "not_restored": [],
        "errors": [], "links": [], "programs": programs, "interrupted_by": null
    });
    serde_json::from_value(report).unwrap()
}

fn issue(code: &str, target: Option<&str>, message: &str) -> sk_restore::RestoreIssue {
    let issue = json!({
        "code": code, "finding_id": null, "entry": null, "target": target, "message": message
    });
    serde_json::from_value(issue).unwrap()
}

#[test]
fn results_of_programs() {
    let programs = [
        ("A.A", "installed"),
        ("B.B", "already_installed"),
        ("C.C", "failed"),
    ];
    let mut report = restore_report("finished", "done", &programs);
    report.programs[2].code = Some("0x8A150034".to_owned());
    report.errors = vec![issue("program_install_failed", Some("C.C"), "no network")];
    let result = ProgramsInstalledDto::new(&report);
    assert_eq!(result.outcome, InstallOutcome::Finished);
    assert_eq!((result.installed, result.programs.len()), (2, 3));
    assert_eq!(result.programs[0].message, None);
    assert_eq!(
        json!(result.programs[2]),
        json!({ "id": "C.C", "result": "failed", "code": "0x8A150034", "message": "no network" })
    );
}

#[test]
fn a_stop_is_no_error() {
    let programs = [
        ("A.A", "installed"),
        ("B.B", "cancelled"),
        ("C.C", "not_tried"),
    ];
    let result = ProgramsInstalledDto::new(&restore_report("cancelled", "cancelled", &programs));
    assert_eq!(
        (result.outcome, result.error),
        (InstallOutcome::Cancelled, None)
    );
    assert_eq!(result.installed, 1);
}

#[test]
fn why_nothing_was_installed() {
    for (step, code, error) in [
        ("unavailable", "winget_missing", "winget_missing"),
        ("unavailable", "winget_outdated", "winget_outdated"),
        ("failed", "installed_list_failed", "winget_list_failed"),
        ("failed", "tool_timeout", "winget_list_failed"),
        ("failed", "corrupted", "restore_programs_damaged"),
        ("failed", "missing_in_archive", "restore_programs_damaged"),
    ] {
        let mut report = restore_report("finished", step, &[("A.A", "not_tried")]);
        let reason = json!({ "finding_id": "x", "code": code, "files": 0, "processes": [] });
        report.not_restored = vec![serde_json::from_value(reason).unwrap()];
        let result = ProgramsInstalledDto::new(&report);
        assert_eq!(result.outcome, InstallOutcome::Failed);
        assert_eq!(result.error, Some(CmdError::new(error)), "{code}");
    }
}

#[test]
fn an_interrupted_installation() {
    for (code, error) in [
        ("backup_unavailable", "restore_backup_gone"),
        ("journal_failed", "restore_journal_failed"),
    ] {
        let programs = [("A.A", "installed"), ("B.B", "not_tried")];
        let mut report = restore_report("interrupted", "failed", &programs);
        report.interrupted_by = Some(issue(code, None, "full"));
        let result = ProgramsInstalledDto::new(&report);
        assert_eq!(result.outcome, InstallOutcome::Failed);
        assert_eq!(result.error.unwrap().code, error);
        assert_eq!(result.installed, 1, "it stays");
    }
}
