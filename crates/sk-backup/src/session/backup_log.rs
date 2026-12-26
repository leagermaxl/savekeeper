//! `logs/backup.log` of the container (SPEC-10 §4.2, T-10-14): when the backup did what, and
//! what became of everything selected. It is for bug reports, so it has paths as templates
//! and no names, like the manifest; the passphrase never gets here. Its size is limited.
//!
//! It is written with `report.html` before the container is sealed: what comes after that,
//! the verification and the encryption, cannot be in it.

use std::borrow::Cow;
use std::io;

use serde::Serialize;
use sk_core::privacy::MessageCleaner;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::{manifest_file, BackupSession};
use crate::files::without_user_name;
use crate::{BackupEstimate, BackupStatus};

/// Items of one list; all of them are in the manifest.
const MAX_ITEMS: usize = 1000;
/// Characters of one line.
const MAX_LINE: usize = 1000;
/// Bytes of the whole log.
const MAX_BYTES: usize = 1 << 20;
/// The end of a log that would be longer.
const TOO_LONG: &str = "\nthe log is too long, the rest is only in manifest.json\n";

/// What the session has done so far, with the time.
#[derive(Debug, Default)]
pub(super) struct Timeline(Vec<String>);

impl Timeline {
    /// Adds a line. `text` has no paths and no names.
    pub fn add(&mut self, text: &str) {
        let now = OffsetDateTime::now_utc();
        let now = now.replace_nanosecond(0).unwrap_or(now);
        let time = now.format(&Rfc3339).unwrap_or_default();
        self.0.push(format!("{time} {text}"));
    }
}

/// The text with its limits.
#[derive(Default)]
struct Text {
    out: String,
    full: bool,
}

impl Text {
    /// Adds one line, whatever is in `text`.
    fn line(&mut self, text: &str) {
        if self.full {
            return;
        }
        let start = self.out.len();
        let mut chars = text.chars();
        let one_line = |c: char| if c.is_control() { ' ' } else { c };
        self.out.extend(chars.by_ref().take(MAX_LINE).map(one_line));
        if chars.next().is_some() {
            self.out.push('…');
        }
        self.out.push('\n');
        if self.out.len() > MAX_BYTES - TOO_LONG.len() {
            self.out.truncate(start);
            self.full = true;
        }
    }

    /// Adds a list with its heading; nothing if it is empty.
    fn list(&mut self, heading: &str, count: usize, items: impl Iterator<Item = String>) {
        if count == 0 {
            return;
        }
        self.line("");
        self.line(&format!("{heading}: {count}"));
        for item in items.take(MAX_ITEMS) {
            if self.full {
                return;
            }
            self.line(&format!("  {item}"));
        }
        if count > MAX_ITEMS {
            self.line(&format!("  and {} more", count - MAX_ITEMS));
        }
    }

    fn finish(mut self) -> String {
        if self.full {
            self.out.push_str(TOO_LONG);
        }
        self.out
    }
}

/// The name of a value as in the manifest.
fn word(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(word)) => word,
        _ => String::new(),
    }
}

impl BackupSession {
    /// The first lines: what is going to be written.
    pub(super) fn log_start(&mut self, estimate: &BackupEstimate) {
        let options = &self.request.options;
        let on = |on: bool| if on { "on" } else { "off" };
        let selected = self.request.report.findings.iter();
        let selected = selected.filter(|f| self.request.selection.contains(&f.id));
        let lines = [
            format!(
                "SaveKeeper {}: backup {} of the scan {}",
                self.app_version, self.backup_id, self.request.report.scan_id
            ),
            format!(
                "format {}, compression level {}, encryption {}, verification {}",
                word(options.format),
                options.compression_level,
                on(options.encryption.is_some()),
                on(options.verify),
            ),
            format!(
                "{} findings, about {} bytes in {} files; file system {:?}, {} bytes free",
                selected.count(),
                estimate.total_bytes,
                estimate.file_count,
                estimate.fs_kind,
                estimate.free_bytes,
            ),
        ];
        for line in &lines {
            self.timeline.add(line);
        }
    }

    /// The computer could not be kept awake. That is no reason to stop or to warn.
    pub(super) fn log_no_awake(&mut self, e: &io::Error) {
        let e = MessageCleaner::new(&self.env).clean(&e.to_string());
        let text = format!("the computer may go to sleep during the backup: {e}");
        self.timeline.add(&text);
    }

    /// The line after a phase.
    pub(super) fn log_phase(&mut self, phase: &str) {
        let totals = self.state.totals();
        self.timeline.add(&format!(
            "{phase}: {} files and {} bytes saved so far, {} locked, {} errors",
            totals.files, totals.bytes, totals.locked, totals.errors
        ));
    }

    /// The whole text.
    pub(super) fn backup_log(&self, status: BackupStatus) -> String {
        let messages = MessageCleaner::new(&self.env);
        let path = |template: &str| without_user_name(template, &self.env);
        let state = &self.state;
        let mut text = Text::default();
        for line in &self.timeline.0 {
            text.line(line);
        }

        text.list(
            "locked files",
            state.locked.len(),
            state.locked.iter().map(|file| {
                let holders: Vec<String> = file
                    .processes
                    .iter()
                    .map(|p| format!("{} (PID {})", messages.clean(&p.name), p.pid))
                    .collect();
                format!(
                    "{} {} held by: {}",
                    file.job.finding.as_str(),
                    path(file.job.source.as_str()),
                    if holders.is_empty() {
                        "unknown".to_owned()
                    } else {
                        holders.join(", ")
                    }
                )
            }),
        );
        let errors = manifest_file::errors(state, &self.env);
        text.list(
            "errors",
            errors.len(),
            errors.iter().map(|e| {
                format!(
                    "{} {} {} {}",
                    e.finding_id.as_ref().map_or("backup", |id| id.as_str()),
                    word(e.code),
                    e.source
                        .as_ref()
                        .map_or(Cow::Borrowed("-"), |s| path(s.as_str()).into()),
                    e.message
                )
            }),
        );
        let warnings = self.clean_warnings();
        text.list(
            "warnings of the exports",
            warnings.len(),
            warnings.iter().map(|w| {
                let mut line = format!("{} {}", w.finding.as_str(), w.issue.message_key);
                for (name, value) in &w.issue.message_args {
                    line += &format!(" {name}={value}");
                }
                line
            }),
        );
        text.list(
            "files changed while they were read",
            usize::try_from(state.changed_files).unwrap_or(usize::MAX),
            state
                .changed
                .iter()
                .map(|(id, source)| format!("{} {}", id.as_str(), path(source.as_str()))),
        );
        text.list(
            "exports",
            state.exports.len(),
            state.exports.iter().map(|e| {
                format!(
                    "{} {} {}, {} files{}",
                    e.finding_id.as_str(),
                    e.exporter_id,
                    word(e.status),
                    e.files.len(),
                    if e.elevated {
                        ", with administrator rights"
                    } else {
                        ""
                    }
                )
            }),
        );
        let findings = manifest_file::findings(
            &self.request.report.findings,
            &self.request.selection,
            state,
            &self.env,
        );
        text.list(
            "findings",
            findings.len(),
            findings.iter().map(|f| {
                let mut line = format!("{} {}", f.id.as_str(), word(f.status));
                if let Some(stats) = &f.stats {
                    line += &format!(", {} files, {} bytes", stats.file_count, stats.total_bytes);
                }
                line + ", " + &messages.clean(&f.title)
            }),
        );
        text.line("");
        text.line(&format!(
            "status before the verification: {}; the result of the verification is in \
             manifest.json",
            word(status)
        ));
        text.finish()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::BTreeMap;

    use sk_core::config::BackupFormat;
    use sk_core::model::{IssueSeverity, ScanIssue};
    use sk_system::ExportError;

    use super::super::test_util::{contents, World, FORMATS, SECRET};
    use super::super::verify_tests::{after_seal, mismatched, run_damaged};
    use super::super::{finalize, retry_locked};
    use super::*;
    use crate::files::ExportWarning;

    const LOG: &str = "logs/backup.log";

    fn log_of(container: &std::path::Path) -> String {
        let files = contents(container);
        let (_, content) = files.into_iter().find(|(name, _)| name == LOG).unwrap();
        String::from_utf8(content).unwrap()
    }

    #[test]
    fn lines_and_lists_are_limited() {
        let mut text = Text::default();
        text.line(&format!("a\r\nb {}", "я".repeat(MAX_LINE)));
        assert_eq!(text.out.lines().count(), 1);
        assert_eq!(text.out.trim_end().chars().count(), MAX_LINE + 1);

        text.list("none", 0, std::iter::empty());
        text.list("some", MAX_ITEMS + 5, (0..).map(|i| i.to_string()));
        assert_eq!(text.out.lines().count(), 1 + 2 + MAX_ITEMS + 1);
        assert!(text.out.ends_with("  and 5 more\n"));

        for _ in 0..3 {
            text.list("long", MAX_ITEMS, (0..).map(|_| "x".repeat(MAX_LINE)));
        }
        let out = text.finish();
        assert!(out.len() <= MAX_BYTES);
        assert!(out.ends_with(TOO_LONG));

        // Filled to the last byte: one more line is replaced by the note.
        let mut text = Text::default();
        while text.out.len() + MAX_LINE < MAX_BYTES - TOO_LONG.len() {
            text.line(&"x".repeat(MAX_LINE - 1));
        }
        text.line(&"x".repeat(MAX_BYTES - TOO_LONG.len() - text.out.len() - 1));
        assert!(!text.full);
        text.line("");
        text.line("");
        let out = text.finish();
        assert_eq!(out.len(), MAX_BYTES);
        assert!(out.ends_with(TOO_LONG));
    }

    #[tokio::test]
    async fn log_tells_what_happened_without_personal_data() {
        for format in FORMATS {
            let mut world = World::new(format);
            let path = world.path(r"{APPDATA}\x.txt");
            let stderr = format!("cannot write\r\n{}", path.to_string_lossy());
            world.after_export(move |_| {
                Err(ExportError::ProcessFailed {
                    code: 5,
                    stderr: stderr.clone(),
                })
            });
            let mut session = world.begin().await.unwrap();
            retry_locked(&mut session, &world.ctx).await.unwrap();
            let secret = path.to_string_lossy().into_owned();
            session.state.export_warnings.push(ExportWarning {
                finding: world.findings[4].id.clone(),
                issue: ScanIssue {
                    severity: IssueSeverity::Warning,
                    source: "system".to_owned(),
                    path: None,
                    message_key: "issue.system.test".to_owned(),
                    message_args: BTreeMap::from([("error".to_owned(), secret)]),
                },
            });
            let id = session.backup_id.to_string();
            let output = finalize(session, &world.ctx).await.unwrap().output_path;
            let log = log_of(&output);
            for shown in [
                "SaveKeeper 1.2.3: backup ",
                &id,
                "5 findings",
                "files: 6 files",
                "locked files were tried again: 0 saved, 0 locked, 0 failed",
                "errors: 1",
                "export_failed",
                "cannot write  {APPDATA}",
                "issue.system.test error={APPDATA}",
                "wifi failed, 0 files",
                world.findings[0].id.as_str(),
                "complete_with_issues",
            ] {
                assert!(log.contains(shown), "{shown}\n{log}");
            }
            assert!(!log.contains("Users"), "a path of this machine: {log}");
            assert!(!log.contains(SECRET));
        }
    }

    #[tokio::test]
    async fn verification_covers_the_log() {
        let mut world = World::new(BackupFormat::Dir);
        after_seal(&mut world, 1, move |container| {
            std::fs::write(container.join(LOG), "x").unwrap();
        });
        let manifest = run_damaged(&world).await;
        assert_eq!(mismatched(&manifest), [LOG]);
        // Like the report, it is not one of the saved files.
        assert_eq!(manifest.verification.checked_files, 7);
    }
}
