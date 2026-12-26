//! `report.html`, `README.txt` and `logs/backup.log` in the container (FR-10-11, FR-10-12,
//! SPEC-10 §4.2). They are written after all saved files and before the verification, which
//! covers them too.

use std::collections::BTreeSet;
use std::io;

use sk_core::model::{Finding, FindingId};
use sk_core::privacy::MessageCleaner;
use time::{OffsetDateTime, UtcOffset};

use super::end::write_error;
use super::{closed, manifest_file, BackupContext, BackupSession};
use crate::estimate::without_nested;
use crate::files::{ExportWarning, FilesError};
use crate::report::{readme, render, Input, Lang};
use crate::sink::SinkEntry;
use crate::source::HashingReader;
use crate::{BackupStatus, ExportFile, Verification};

const REPORT: &str = "report.html";
const README: &str = "README.txt";
const LOG: &str = "logs/backup.log";

impl BackupSession {
    /// Adds the files. After an error the container is complete but for them, and is kept
    /// like after any other error of the completion.
    pub(super) fn write_service_files(
        &mut self,
        status: BackupStatus,
        ctx: &BackupContext,
    ) -> Result<(), FilesError> {
        let options = &self.request.options;
        let readme = readme(options.format, options.encryption.is_some());
        let files = [
            (REPORT, self.report(status, ctx)),
            (README, readme),
            (LOG, Ok(self.backup_log(status))),
        ];
        for (archive_path, text) in files {
            let text = text.map_err(|e| FilesError::Target(io::Error::other(e)))?;
            let entry = SinkEntry {
                archive_path,
                size_hint: text.len() as u64,
                mtime: Some(OffsetDateTime::now_utc()),
                ctime: None,
                attributes: &[],
                last: false,
            };
            let mut content = HashingReader::new(text.as_bytes());
            let sink = self.sink.as_mut().ok_or_else(closed)?;
            sink.add_file(&entry, &mut content, &ctx.cancel)
                .map_err(write_error)?;
            let hashed = content.finish();
            self.service_files.push(ExportFile {
                archive_path: archive_path.to_owned(),
                original_name: None,
                size: hashed.bytes,
                blake3: hashed.blake3,
            });
        }
        Ok(())
    }

    fn report(&self, status: BackupStatus, ctx: &BackupContext) -> askama::Result<String> {
        let findings = &self.request.report.findings;
        let deselected = deselected(findings, &self.request.selection);
        let manifest = self.manifest(status, Verification::default(), 0);
        render(&Input {
            manifest: &manifest,
            state: &self.state,
            warnings: &self.clean_warnings(),
            not_selected: &manifest_file::findings(findings, &deselected, &self.state, &self.env),
            verify: self.request.options.verify,
            lang: Lang::new(ctx.ui_language, &self.env),
            offset: UtcOffset::local_offset_at(self.created_at).unwrap_or(UtcOffset::UTC),
        })
    }

    /// The warnings of the exports after the same step as `errors[].message`. Paths are
    /// templates already, like `errors[].source`.
    pub(super) fn clean_warnings(&self) -> Vec<ExportWarning> {
        let messages = MessageCleaner::new(&self.env);
        let mut warnings = self.state.export_warnings.clone();
        for warning in &mut warnings {
            for (name, value) in &mut warning.issue.message_args {
                if name != "path" {
                    *value = messages.clean(value);
                }
            }
        }
        warnings
    }
}

/// Findings selected by default that are not in the `selection`. Without those that are
/// nested in one of the selected, which are saved with it, or in another one listed here.
fn deselected(findings: &[Finding], selection: &BTreeSet<FindingId>) -> BTreeSet<FindingId> {
    let candidates: Vec<&Finding> = findings
        .iter()
        .filter(|f| f.default_selected || selection.contains(&f.id))
        .collect();
    without_nested(&candidates)
        .into_iter()
        .filter(|f| !selection.contains(&f.id))
        .map(|f| f.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::path::Path;

    use sk_core::config::UiLanguage;
    use sk_core::model::Target;
    use sk_system::ExportError;

    use super::super::test_util::{contents, World, FORMATS, SECRET};
    use super::super::verify_tests::{after_seal, mismatched, run_damaged};
    use super::*;
    use crate::files::test_fs::finding;

    fn text(container: &Path, name: &str) -> String {
        let files = contents(container);
        let (_, content) = files.iter().find(|(n, _)| n == name).unwrap();
        String::from_utf8(content.clone()).unwrap()
    }

    #[tokio::test]
    async fn report_tells_what_happened_without_personal_data() {
        for format in FORMATS {
            let mut world = World::new(format);
            let path = world.path(r"{APPDATA}\x.txt");
            let stderr = format!("cannot write {}", path.to_string_lossy());
            world.after_export(move |_| {
                Err(ExportError::ProcessFailed {
                    code: 5,
                    stderr: stderr.clone(),
                })
            });
            for (language, title) in [
                (UiLanguage::Ru, "Отчёт о бэкапе"),
                (UiLanguage::Auto, "backup report"),
            ] {
                world.ctx.ui_language = language;
                let output = world.run().await.unwrap().output_path;
                let html = text(&output, REPORT);
                assert!(html.contains(title));
                for shown in [
                    "{APPDATA}\\Game",
                    "cannot write {APPDATA}",
                    "not selected.txt",
                ] {
                    assert!(html.contains(shown), "{shown}");
                }
                assert!(!html.contains("Users"), "a path of this machine");
                assert!(!html.contains(SECRET));
                assert!(text(&output, README).contains("manifest.json"));
            }
        }
    }

    #[tokio::test]
    async fn verification_covers_both_files() {
        for name in [REPORT, README] {
            let mut world = World::new(sk_core::config::BackupFormat::Dir);
            after_seal(&mut world, 1, move |container| {
                std::fs::write(container.join(name), "x").unwrap();
            });
            let manifest = run_damaged(&world).await;
            assert_eq!(mismatched(&manifest), [name]);
            assert_eq!(manifest.verification.checked_files, 7);
        }
    }

    #[test]
    fn deselected_findings_are_those_not_saved_otherwise() {
        let make = |id: &str, default_selected, children: &[&Finding]| Finding {
            default_selected,
            tags: vec!["nested".to_owned()],
            children: children.iter().map(|f| f.id.clone()).collect(),
            ..finding(Target::SystemExport {
                exporter_id: id.to_owned(),
                params: serde_json::Value::Null,
            })
        };
        let saved_with_parent = make("child", true, &[]);
        let parent = make("parent", true, &[&saved_with_parent]);
        let hidden_child = make("child 2", true, &[]);
        let dropped = make("dropped", true, &[&hidden_child]);
        let never_offered = make("not offered", false, &[]);
        let ids = |list: &[&Finding]| list.iter().map(|f| f.id.clone()).collect::<BTreeSet<_>>();
        let all = [
            saved_with_parent,
            parent,
            hidden_child,
            dropped,
            never_offered,
        ];
        let selection = ids(&[&all[1]]);
        assert_eq!(deselected(&all, &selection), ids(&[&all[3]]));
    }
}
