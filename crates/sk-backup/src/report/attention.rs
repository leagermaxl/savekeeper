//! The section "Needs attention" (SPEC-10 §4.8).

use std::collections::HashSet;

use super::format::{number, size};
use super::{figure, path, source, text, Table, View};
use crate::{ErrorCode, ExportStatus, FindingStatus, LockedEntry, ManifestError};

impl View<'_> {
    /// Tables that are not empty.
    pub(super) fn attention(&self) -> Vec<Table> {
        [
            self.not_saved(),
            self.locked(),
            self.denied(),
            self.cloud(),
            self.changed(),
            self.warnings(),
            self.errors(),
        ]
        .into_iter()
        .filter(|table| !table.rows.is_empty())
        .collect()
    }

    fn not_saved(&self) -> Table {
        let (t, manifest) = (self.t, self.input.manifest);
        // They have a table of their own.
        let denied: HashSet<_> = manifest
            .exports
            .iter()
            .filter(|e| e.status == ExportStatus::ElevationDenied)
            .map(|e| &e.finding_id)
            .collect();
        let findings = || {
            manifest.findings.iter().filter(|f| {
                matches!(f.status, FindingStatus::Failed | FindingStatus::Skipped)
                    && !denied.contains(&f.id)
            })
        };
        let rows = findings().map(|f| {
            vec![
                self.resources.title(&f.title),
                source(f),
                t.reason(f.status).to_owned(),
            ]
        });
        Table::new(
            t.not_saved,
            vec![text(t.name), path(t.source), text(t.reason)],
            rows,
            findings().count(),
            t.more_in_manifest,
            t,
        )
        .hint(t.not_saved_hint)
    }

    fn locked(&self) -> Table {
        let (t, locked) = (self.t, &self.input.manifest.locked);
        let rows = locked.iter().map(|file| {
            vec![
                file.source.as_str().to_owned(),
                self.title(&file.finding_id),
                self.processes(file),
            ]
        });
        Table::new(
            t.locked,
            vec![path(t.source), text(t.name), text(t.programs)],
            rows,
            locked.len(),
            t.more_in_manifest,
            t,
        )
        .hint(t.locked_hint)
    }

    /// `Google Chrome (chrome.exe, PID 1234), …`.
    fn processes(&self, file: &LockedEntry) -> String {
        if file.processes.is_empty() {
            return self.t.programs_unknown.to_owned();
        }
        let names = file.processes.iter().map(|p| {
            if p.app_name.is_empty() {
                format!("{} (PID {})", p.name, p.pid)
            } else {
                format!("{} ({}, PID {})", p.app_name, p.name, p.pid)
            }
        });
        names.collect::<Vec<_>>().join(", ")
    }

    fn denied(&self) -> Table {
        let t = self.t;
        let exports = || {
            let exports = &self.input.manifest.exports;
            exports
                .iter()
                .filter(|e| e.status == ExportStatus::ElevationDenied)
        };
        Table::new(
            t.denied,
            vec![text(t.name)],
            exports().map(|e| vec![self.title(&e.finding_id)]),
            exports().count(),
            t.more_in_manifest,
            t,
        )
        .hint(t.denied_hint)
    }

    /// The number and the size of the skipped cloud-only files (FR-10-15).
    fn cloud(&self) -> Table {
        let t = self.t;
        let findings = || {
            let findings = self.input.manifest.findings.iter();
            findings
                .map(|f| (f, self.outcome(f)))
                .filter(|(_, o)| o.cloud_only_files > 0)
        };
        let (files, bytes) = findings().fold((0, 0), |sum, (_, o)| {
            (sum.0 + o.cloud_only_files, sum.1 + o.cloud_only_bytes)
        });
        let rows = findings().map(|(f, o)| {
            vec![
                self.resources.title(&f.title),
                number(o.cloud_only_files, t),
                size(o.cloud_only_bytes, t),
                source(f),
            ]
        });
        Table::new(
            t.cloud,
            vec![
                text(t.name),
                figure(t.files),
                figure(t.size),
                path(t.source),
            ],
            rows,
            findings().count(),
            t.more_in_manifest,
            t,
        )
        .hint(self.volume(t.cloud_hint, bytes, files))
    }

    fn changed(&self) -> Table {
        let (t, state) = (self.t, self.input.state);
        let rows = state
            .changed
            .iter()
            .map(|(id, source)| vec![source.as_str().to_owned(), self.title(id)]);
        Table::new(
            t.changed,
            vec![path(t.source), text(t.name)],
            rows,
            usize::try_from(state.changed_files).unwrap_or(usize::MAX),
            t.more_in_manifest,
            t,
        )
        .hint(t.changed_hint)
    }

    fn warnings(&self) -> Table {
        let (t, warnings) = (self.t, self.input.warnings);
        let rows = warnings.iter().map(|warning| {
            let issue = &warning.issue;
            vec![
                self.title(&warning.finding),
                self.resources
                    .message(&issue.message_key, &issue.message_args),
            ]
        });
        Table::new(
            t.warnings,
            vec![text(t.name), text(t.warning)],
            rows,
            warnings.len(),
            t.more,
            t,
        )
    }

    /// All errors but those the other tables tell about.
    fn errors(&self) -> Table {
        let t = self.t;
        let errors =
            || {
                self.input.manifest.errors.iter().filter(|e| {
                    !matches!(e.code, ErrorCode::CloudOnly | ErrorCode::ElevationDenied)
                })
            };
        let row = |e: &ManifestError| {
            let finding = e.finding_id.as_ref();
            vec![
                finding.map_or_else(|| t.whole_backup.to_owned(), |id| self.title(id)),
                e.source.as_ref().map_or("", |s| s.as_str()).to_owned(),
                t.error(e.code).to_owned(),
                e.message.clone(),
            ]
        };
        Table::new(
            t.errors,
            vec![
                text(t.name),
                path(t.source),
                text(t.reason),
                text(t.message),
            ],
            errors().map(row),
            errors().count(),
            t.more_in_manifest,
            t,
        )
    }
}
