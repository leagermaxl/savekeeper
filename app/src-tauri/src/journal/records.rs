//! Messages put together into the records of the screen (SPEC-11 §4.17).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use serde::Serialize;
use sk_core::model::{FindingId, ScanIssue, ScanReport};
use sk_core::privacy::MessageCleaner;
use sk_engine::journal::{classify, finding_for, JournalKind, JournalSection};
use time::OffsetDateTime;

use super::dto::{
    JournalAction, JournalDetailDto, JournalDto, JournalOrigin, JournalRecordDto, JournalScan,
    SettingsTab,
};
use super::{BackupEnd, Content, Entry};
use crate::error::CmdError;
use crate::jobs::JobId;

/// Messages of a record that the page gets.
pub const MAX_DETAILS: usize = 100;

/// Arguments with free text from the OS and from programs. The others are names and numbers.
const FREE_TEXT: [&str; 2] = ["error", "reason"];

/// Everything the Journal shows, taken at one moment.
pub struct View {
    pub(super) entries: Vec<Entry>,
    pub(super) last_backup: Option<JobId>,
    pub(super) scan: ScanView,
    pub(super) report: Option<Arc<ScanReport>>,
}

/// The scan whose messages are shown.
pub(super) enum ScanView {
    Running {
        job: JobId,
        issues: Vec<ScanIssue>,
    },
    Failed {
        error: CmdError,
        issues: Vec<ScanIssue>,
    },
    /// The open report, if there is one.
    Report {
        reopened: bool,
    },
}

/// A message without the parts that only its record needs.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Message<'a> {
    message_key: &'a str,
    args: &'a BTreeMap<String, String>,
    path: Option<&'a str>,
}

/// A record before the cleaning.
struct Record<'a> {
    id: String,
    section: JournalSection,
    origin: JournalOrigin,
    kind: Option<JournalKind>,
    /// Sources of the messages, each once.
    sources: Vec<&'a str>,
    at: Option<OffsetDateTime>,
    count: u32,
    messages: Vec<Message<'a>>,
    /// The backup whose `report.html` can be opened.
    report: Option<JobId>,
}

impl View {
    /// For the page, without personal data. A large report takes a while: every message is
    /// compared with every finding.
    pub fn to_dto(&self, cleaner: &MessageCleaner) -> JournalDto {
        let mut findings = HashMap::new();
        let records = self.records();
        JournalDto {
            scan: self.scan(cleaner),
            scan_attention: self.scan_attention(),
            backup_attention: self.backup_attention(),
            records: records
                .into_iter()
                .map(|record| self.record(record, cleaner, &mut findings))
                .collect(),
        }
    }

    /// Records of the scan in the first two sections.
    pub(super) fn scan_attention(&self) -> u32 {
        let ids: HashSet<_> = self
            .scan_issues()
            .iter()
            .filter(|issue| classify(issue).0 != JournalSection::Minor)
            .map(|issue| message_id("scan", issue))
            .collect();
        number(ids.len())
    }

    /// The same for the last backup.
    pub(super) fn backup_attention(&self) -> u32 {
        let ids: HashSet<_> = self
            .entries
            .iter()
            .filter(|entry| entry.backup.is_some() && entry.backup == self.last_backup)
            .filter(|entry| entry.content.classify().0 != JournalSection::Minor)
            .map(|entry| &entry.record)
            .collect();
        number(ids.len())
    }

    fn scan(&self, cleaner: &MessageCleaner) -> JournalScan {
        match (&self.scan, &self.report) {
            (ScanView::Running { job, .. }, _) => JournalScan::Running { job: *job },
            (ScanView::Failed { error, .. }, _) => JournalScan::Failed {
                error: CmdError {
                    args: clean_args(&error.args, cleaner),
                    ..error.clone()
                },
            },
            (ScanView::Report { reopened }, Some(report)) => JournalScan::Report {
                scan_id: report.scan_id,
                finished_at: report.finished_at,
                findings: number(report.findings.len()),
                reopened: *reopened,
            },
            (ScanView::Report { .. }, None) => JournalScan::None,
        }
    }

    fn scan_issues(&self) -> &[ScanIssue] {
        match &self.scan {
            ScanView::Running { issues, .. } | ScanView::Failed { issues, .. } => issues,
            ScanView::Report { .. } => self.report.as_ref().map_or(&[], |report| &report.issues),
        }
    }

    /// All records in the order of the screen: in every section first actions and backups,
    /// newest first, then the scan in the order of the tables, unknown messages last.
    fn records(&self) -> Vec<Record<'_>> {
        let mut recent = Records::default();
        for entry in self.entries.iter().rev() {
            recent.add_entry(entry, self.last_backup);
        }
        for record in &mut recent.list {
            record.messages.reverse();
        }
        let mut scan = Records::default();
        for issue in self.scan_issues() {
            let id = message_id("scan", issue);
            scan.add_issue(id, JournalOrigin::Scan, None, issue);
        }
        scan.list
            .sort_by_key(|record| (record.kind.is_none(), record.kind));
        let mut all = recent.list;
        all.append(&mut scan.list);
        all.sort_by_key(|record| record.section);
        all
    }

    fn record(
        &self,
        record: Record<'_>,
        cleaner: &MessageCleaner,
        findings: &mut HashMap<String, Option<FindingId>>,
    ) -> JournalRecordDto {
        // The messages of another scan have nothing to do with the open report.
        let of_report =
            record.origin != JournalOrigin::Scan || matches!(self.scan, ScanView::Report { .. });
        let report = self.report.as_ref().filter(|_| {
            of_report
                && matches!(
                    record.kind,
                    Some(
                        JournalKind::FoldersUnread
                            | JournalKind::LinkSkipped
                            | JournalKind::GitPartial
                    )
                )
        });
        let mut find = |path: &str| {
            let report = report?;
            let known = findings.entry(path.to_owned());
            known
                .or_insert_with(|| finding_for(path, &report.findings))
                .clone()
        };

        let mut seen = HashSet::new();
        let different: Vec<_> = record
            .messages
            .iter()
            .filter(|message| seen.insert(**message))
            .collect();
        let mut rest = different.iter();
        let mut details: Vec<JournalDetailDto> = Vec::new();
        for message in rest.by_ref() {
            let detail = JournalDetailDto {
                message_key: message.message_key.to_owned(),
                args: clean_args(message.args, cleaner),
                path: message.path.map(|path| cleaner.clean_names(path)),
                // Before the cleaning, which may change the path.
                finding: message.path.and_then(&mut find),
            };
            let same = |other: &JournalDetailDto| {
                other.message_key == detail.message_key
                    && other.args == detail.args
                    && other.path == detail.path
            };
            if !details.iter().any(same) {
                details.push(detail);
            }
            if details.len() == MAX_DETAILS {
                break;
            }
        }
        let details_total = number(details.len() + rest.len());
        JournalRecordDto {
            action: action(&record, &details, details_total),
            id: record.id,
            section: record.section,
            origin: record.origin,
            kind: record.kind,
            source: match record.sources[..] {
                [source] => Some(source.to_owned()),
                _ => None,
            },
            at: record.at,
            count: record.count,
            details,
            details_total,
        }
    }
}

/// Records in the order of their first messages.
#[derive(Default)]
struct Records<'a> {
    list: Vec<Record<'a>>,
    places: HashMap<String, usize>,
}

impl<'a> Records<'a> {
    /// Entries come newest first, so the time of a record is the one of its last message.
    fn add_entry(&mut self, entry: &'a Entry, last_backup: Option<JobId>) {
        let id = entry.record.clone();
        let at = Some(entry.at);
        let (origin, error) = match &entry.content {
            Content::Issue(issue) => {
                self.add_issue(id, JournalOrigin::Backup, at, issue);
                return;
            }
            Content::End(BackupEnd::NotSaved {
                findings,
                has_report,
            }) => {
                let record = self.record(id, JournalOrigin::Backup, at, entry.content.classify());
                record.count = *findings;
                // Only the result of the last backup is kept (SPEC-11 §4.1).
                record.report = entry
                    .backup
                    .filter(|job| *has_report && Some(*job) == last_backup);
                return;
            }
            Content::End(BackupEnd::Failed(error)) => (JournalOrigin::Backup, error),
            Content::Action(error) => (JournalOrigin::Action, error),
        };
        let record = self.record(id, origin, at, entry.content.classify());
        record.count += 1;
        record.messages.push(Message {
            message_key: &error.message_key,
            args: &error.args,
            path: None,
        });
    }

    fn add_issue(
        &mut self,
        id: String,
        origin: JournalOrigin,
        at: Option<OffsetDateTime>,
        issue: &'a ScanIssue,
    ) {
        let record = self.record(id, origin, at, classify(issue));
        record.count += 1;
        if !record.sources.contains(&issue.source.as_str()) {
            record.sources.push(&issue.source);
        }
        record.messages.push(Message {
            message_key: &issue.message_key,
            args: &issue.message_args,
            path: issue.path.as_deref(),
        });
    }

    fn record(
        &mut self,
        id: String,
        origin: JournalOrigin,
        at: Option<OffsetDateTime>,
        (section, kind): (JournalSection, Option<JournalKind>),
    ) -> &mut Record<'a> {
        let place = *self.places.entry(id).or_insert_with_key(|id| {
            self.list.push(Record {
                id: id.clone(),
                section,
                origin,
                kind,
                sources: Vec::new(),
                at,
                count: 0,
                messages: Vec::new(),
                report: None,
            });
            self.list.len() - 1
        });
        &mut self.list[place]
    }
}

impl Content {
    fn classify(&self) -> (JournalSection, Option<JournalKind>) {
        let kind = match self {
            Self::Issue(issue) => return classify(issue),
            Self::End(BackupEnd::Failed(_)) => JournalKind::BackupFailed,
            Self::End(BackupEnd::NotSaved { .. }) => JournalKind::BackupNotSaved,
            Self::Action(_) => JournalKind::ActionFailed,
        };
        (kind.section(), Some(kind))
    }
}

/// The button of the record (SPEC-11 §4.17).
fn action(
    record: &Record<'_>,
    details: &[JournalDetailDto],
    details_total: u32,
) -> Option<JournalAction> {
    let is_locked = |message: &Message<'_>| {
        let reason = message.args.get("reason");
        reason.is_some_and(|reason| reason == "locked")
    };
    match record.kind? {
        JournalKind::SearchFailed | JournalKind::DriveMissing => Some(JournalAction::Rescan),
        JournalKind::GamesUnread if record.messages.iter().any(is_locked) => {
            Some(JournalAction::Rescan)
        }
        JournalKind::AiIncomplete => Some(JournalAction::Settings {
            tab: SettingsTab::Ai,
        }),
        JournalKind::ExclusionsOff => Some(JournalAction::Settings {
            tab: SettingsTab::Search,
        }),
        JournalKind::BackupNotSaved => record.report.map(|job| JournalAction::OpenReport { job }),
        // Only the kinds with this button have findings.
        _ if details_total == number(details.len()) => {
            let findings: BTreeSet<_> = details
                .iter()
                .filter_map(|it| it.finding.as_ref())
                .collect();
            let id = findings.first().filter(|_| findings.len() == 1)?;
            Some(JournalAction::ShowFinding { id: (*id).clone() })
        }
        _ => None,
    }
}

/// Id of the record of `issue`: its kind, or the key if it has none.
pub(super) fn message_id(origin: &str, issue: &ScanIssue) -> String {
    match classify(issue).1 {
        Some(kind) => format!("{origin}:{}", Name(kind)),
        None => format!("{origin}:{}", issue.message_key),
    }
}

/// The serialized name of an enum.
struct Name<T>(T);

impl<T: Serialize> fmt::Display for Name<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.serialize(f)
    }
}

fn clean_args(
    args: &BTreeMap<String, String>,
    cleaner: &MessageCleaner,
) -> BTreeMap<String, String> {
    args.iter()
        .map(|(name, value)| {
            let value = if FREE_TEXT.contains(&name.as_str()) {
                cleaner.clean(value)
            } else {
                cleaner.clean_names(value)
            };
            (name.clone(), value)
        })
        .collect()
}

fn number(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[path = "records_tests.rs"]
pub(super) mod tests;
