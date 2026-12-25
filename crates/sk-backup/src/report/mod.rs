//! `report.html` and `README.txt` of a backup (FR-10-11, FR-10-12, SPEC-10 §4.8, T-10-13).
//!
//! The report is written before the container is verified, so it tells how the files were
//! written and that the result of the verification is in the manifest. Lists have at most
//! [`MAX_ROWS`] rows (NFR-10-02).

mod attention;
mod format;
mod resources;
mod texts;

use std::collections::{BTreeMap, HashMap};

use askama::Template;
use sk_core::config::BackupFormat;
use sk_core::model::{FindingId, RegHive};
use time::UtcOffset;

pub(crate) use format::Lang;
use format::{cell, date, number, size};
use resources::{interpolate, Resources};
use texts::Texts;

use crate::files::{ExportWarning, FilesState, FindingOutcome};
use crate::{BackupManifest, ExportStatus, FindingStatus, ManifestFinding, ManifestTarget};

/// Most rows of one table.
const MAX_ROWS: usize = 500;

/// Exporters the checklist depends on (SPEC-06 §4.3).
const DRIVERS: &str = "drivers";
const CHECKLIST: &str = "checklist";

/// What the report tells. Everything has to be without personal data, as in the manifest.
pub(crate) struct Input<'a> {
    /// The manifest as it is before the verification, without the entries.
    pub manifest: &'a BackupManifest,
    /// Counters of the findings and the changed files.
    pub state: &'a FilesState,
    /// Warnings of the exports with clean arguments.
    pub warnings: &'a [ExportWarning],
    /// Findings selected by default that the user has deselected.
    pub not_selected: &'a [ManifestFinding],
    /// The container is verified after this.
    pub verify: bool,
    pub lang: Lang,
    /// Local time zone.
    pub offset: UtcOffset,
}

/// Makes `report.html`: one file without scripts and network resources.
pub(crate) fn render(input: &Input<'_>) -> askama::Result<String> {
    let t = input.lang.texts();
    let view = View {
        input,
        t,
        resources: Resources::new(input.lang),
        titles: input
            .manifest
            .findings
            .iter()
            .map(|f| (&f.id, f.title.as_str()))
            .collect(),
    };
    let attention = view.attention();
    Report {
        t,
        summary: view.summary(!attention.is_empty()),
        saved: view.saved(),
        attention,
        not_selected: view.not_selected(),
        checklist: view.checklist(),
        checklist_file: view.exported(CHECKLIST),
        technical: view.technical(),
    }
    .render()
}

/// Makes `README.txt`, in Russian and English: for Notepad on any Windows, with a BOM and
/// CRLF.
pub(crate) fn readme(format: BackupFormat, encrypted: bool) -> askama::Result<String> {
    let text = Readme {
        zip: format == BackupFormat::Zip,
        encrypted,
    }
    .render()?;
    let mut out = String::from('\u{feff}');
    for line in text.lines() {
        out.push_str(line);
        out.push_str("\r\n");
    }
    Ok(out)
}

#[derive(Template)]
#[template(path = "README.txt")]
struct Readme {
    zip: bool,
    encrypted: bool,
}

#[derive(Template)]
#[template(path = "report.html")]
struct Report {
    t: &'static Texts,
    summary: Vec<(&'static str, String)>,
    saved: Vec<Table>,
    attention: Vec<Table>,
    not_selected: Option<Table>,
    checklist: Vec<&'static str>,
    checklist_file: bool,
    technical: Vec<(&'static str, String)>,
}

/// A table with a heading of its own.
struct Table {
    heading: String,
    hint: String,
    columns: Vec<Column>,
    rows: Vec<Vec<String>>,
    /// What is said about the rows that are left out; empty if there are none.
    more: String,
}

/// A column of a [`Table`] and the CSS class of its cells.
struct Column {
    class: &'static str,
    label: &'static str,
}

const fn text(label: &'static str) -> Column {
    Column {
        class: "text",
        label,
    }
}

const fn path(label: &'static str) -> Column {
    Column {
        class: "path",
        label,
    }
}

const fn figure(label: &'static str) -> Column {
    Column {
        class: "figure",
        label,
    }
}

impl Table {
    /// A table with the first [`MAX_ROWS`] of `count` rows; `more` is the text about the
    /// others.
    fn new(
        heading: impl Into<String>,
        columns: Vec<Column>,
        rows: impl Iterator<Item = Vec<String>>,
        count: usize,
        more: &str,
        t: &Texts,
    ) -> Self {
        let left_out = count.saturating_sub(MAX_ROWS);
        Self {
            heading: heading.into(),
            hint: String::new(),
            columns,
            rows: rows
                .take(MAX_ROWS)
                .map(|row| row.iter().map(|text| cell(text)).collect())
                .collect(),
            more: if left_out == 0 {
                String::new()
            } else {
                fill(more, &[("count", &number(left_out as u64, t))])
            },
        }
    }

    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
}

/// Replaces `{{name}}` in a text of the report.
fn fill(text: &str, values: &[(&str, &str)]) -> String {
    interpolate(text, |name| {
        values.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
    })
}

/// Makes the parts of the report.
struct View<'a> {
    input: &'a Input<'a>,
    t: &'static Texts,
    resources: Resources,
    /// Titles of the selected findings, not translated.
    titles: HashMap<&'a FindingId, &'a str>,
}

impl View<'_> {
    fn title(&self, id: &FindingId) -> String {
        self.titles
            .get(id)
            .map_or_else(|| id.as_str().to_owned(), |t| self.resources.title(t))
    }

    fn outcome(&self, finding: &ManifestFinding) -> FindingOutcome {
        let outcomes = &self.input.state.findings;
        outcomes.get(&finding.id).cloned().unwrap_or_default()
    }

    /// Whether anything of the finding is in the backup.
    fn is_saved(&self, finding: &ManifestFinding) -> bool {
        let outcome = self.outcome(finding);
        match finding.status {
            FindingStatus::Complete => true,
            FindingStatus::Partial => outcome.files > 0 || outcome.saved_elsewhere,
            FindingStatus::Failed | FindingStatus::Skipped => false,
        }
    }

    /// Whether the exporter has saved anything.
    fn exported(&self, exporter_id: &str) -> bool {
        self.input
            .manifest
            .exports
            .iter()
            .any(|e| e.exporter_id == exporter_id && e.status == ExportStatus::Complete)
    }

    fn summary(&self, attention: bool) -> Vec<(&'static str, String)> {
        let (t, manifest) = (self.t, self.input.manifest);
        let totals = &manifest.totals;
        let mut rows = vec![
            (t.computer, cell(&manifest.environment.machine_name)),
            (t.created, date(manifest.created_at, self.input.offset)),
            (
                t.volume,
                self.volume(t.volume_value, totals.bytes, totals.files),
            ),
            (t.result, t.result(manifest.status, attention).to_owned()),
        ];
        let encryption = if manifest.container.encrypted {
            t.encrypted
        } else {
            t.not_encrypted
        };
        rows.push((t.encryption, encryption.to_owned()));
        let check = if self.input.verify {
            t.check_pending
        } else {
            t.check_off
        };
        rows.push((t.check, check.to_owned()));
        rows
    }

    fn volume(&self, text: &str, bytes: u64, files: u64) -> String {
        let (bytes, files) = (size(bytes, self.t), number(files, self.t));
        fill(text, &[("size", &bytes), ("files", &files)])
    }

    /// A table for every category, in the display order.
    fn saved(&self) -> Vec<Table> {
        let t = self.t;
        let mut categories: BTreeMap<_, Vec<&ManifestFinding>> = BTreeMap::new();
        for finding in &self.input.manifest.findings {
            if self.is_saved(finding) {
                categories
                    .entry(finding.category)
                    .or_default()
                    .push(finding);
            }
        }
        let table = |(category, findings): (_, Vec<&ManifestFinding>)| {
            let (bytes, files) = findings
                .iter()
                .map(|f| self.outcome(f))
                .fold((0, 0), |sum, o| (sum.0 + o.bytes, sum.1 + o.files));
            let columns = vec![
                text(t.name),
                text(t.app),
                figure(t.size),
                figure(t.files),
                path(t.source),
                path(t.in_backup),
                text(t.state),
            ];
            Table::new(
                self.resources.category(category),
                columns,
                findings.iter().map(|f| self.saved_row(f)),
                findings.len(),
                t.more_in_manifest,
                t,
            )
            .hint(self.volume(t.category_total, bytes, files))
        };
        categories.into_iter().map(table).collect()
    }

    fn saved_row(&self, finding: &ManifestFinding) -> Vec<String> {
        let t = self.t;
        let outcome = self.outcome(finding);
        let elsewhere = outcome.files == 0 && outcome.saved_elsewhere;
        let state = match finding.status {
            FindingStatus::Complete if elsewhere => t.state_elsewhere,
            FindingStatus::Complete => t.state_complete,
            _ => t.state_partial,
        };
        vec![
            self.resources.title(&finding.title),
            finding.app.as_ref().map_or("", |app| &app.name).to_owned(),
            size(outcome.bytes, t),
            number(outcome.files, t),
            source(finding),
            // It has no folder of its own then.
            if elsewhere {
                String::new()
            } else {
                place(finding)
            },
            state.to_owned(),
        ]
    }

    fn not_selected(&self) -> Option<Table> {
        let (t, findings) = (self.t, self.input.not_selected);
        let row = |f: &ManifestFinding| {
            vec![
                self.resources.title(&f.title),
                f.app.as_ref().map_or("", |app| &app.name).to_owned(),
                self.resources.category(f.category),
                source(f),
            ]
        };
        (!findings.is_empty()).then(|| {
            Table::new(
                "",
                vec![text(t.name), text(t.app), text(t.category), path(t.source)],
                findings.iter().map(row),
                findings.len(),
                t.more,
                t,
            )
            .hint(t.not_selected_hint)
        })
    }

    fn checklist(&self) -> Vec<&'static str> {
        let t = self.t;
        let mut items = vec![
            t.bitlocker,
            t.licenses,
            t.two_factor,
            t.browsers,
            t.cloud_saves,
            t.windows,
            t.other_device,
        ];
        if !self.exported(DRIVERS) {
            items.push(t.drivers);
        }
        items
    }

    fn technical(&self) -> Vec<(&'static str, String)> {
        let (t, manifest) = (self.t, self.input.manifest);
        let os = &manifest.environment.os;
        let format = match manifest.container.format {
            BackupFormat::Zip => t.format_zip,
            BackupFormat::Dir => t.format_dir,
        };
        let verify = if self.input.verify { t.yes } else { t.no };
        let windows = [
            os.product.as_str(),
            os.display_version.as_deref().unwrap_or(""),
            &os.build,
        ]
        .join(" ");
        vec![
            (t.version, cell(&manifest.app_version)),
            ("Windows", cell(&windows)),
            (t.format, format.to_owned()),
            ("backup_id", manifest.backup_id.to_string()),
            ("scan_id", manifest.scan_id.to_string()),
            (t.verification, verify.to_owned()),
        ]
    }
}

/// Where the data of a finding was; empty for an export.
fn source(finding: &ManifestFinding) -> String {
    match &finding.target {
        ManifestTarget::FileSet { root: path, .. } | ManifestTarget::File { path } => {
            path.as_str().to_owned()
        }
        ManifestTarget::Registry { hive, key, .. } => match hive {
            RegHive::Hkcu => format!(r"HKCU\{key}"),
            RegHive::Hklm => format!(r"HKLM\{key}"),
        },
        ManifestTarget::SystemExport { .. } => String::new(),
    }
}

/// Where the data of a finding is in the backup.
fn place(finding: &ManifestFinding) -> String {
    match &finding.target {
        ManifestTarget::SystemExport { exporter_id, .. } => format!("system/{exporter_id}"),
        _ => finding
            .archive_dir
            .clone()
            .or_else(|| finding.archive_path.clone())
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests;
