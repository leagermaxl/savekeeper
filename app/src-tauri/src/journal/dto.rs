//! What the page gets about the Journal (SPEC-11 §4.1). Everything here is already free of
//! personal data.

use std::collections::BTreeMap;

use serde::Serialize;
use sk_core::model::FindingId;
use sk_engine::journal::{JournalKind, JournalSection};
use specta::Type;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::CmdError;
use crate::jobs::JobId;

/// The Journal as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct JournalDto {
    /// The scan the messages belong to.
    pub scan: JournalScan,
    /// Records of the scan in the first two sections.
    pub scan_attention: u32,
    /// The same for the last backup.
    pub backup_attention: u32,
    /// In the order of the screen.
    pub records: Vec<JournalRecordDto>,
}

/// Whose messages the records of [`JournalOrigin::Scan`] are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JournalScan {
    /// There was no scan.
    None,
    /// Of the running scan.
    Running {
        /// The scan.
        job: JobId,
    },
    /// Of the last scan, which failed.
    Failed {
        /// Why.
        error: CmdError,
    },
    /// Of the open report.
    Report {
        /// The scan.
        scan_id: Uuid,
        /// When it ended.
        #[serde(with = "time::serde::rfc3339")]
        #[specta(type = String)]
        finished_at: OffsetDateTime,
        /// Number of findings.
        findings: u32,
        /// It is a saved scan the user has opened.
        reopened: bool,
    },
}

/// Where a message comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum JournalOrigin {
    /// A scan.
    Scan,
    /// A backup.
    Backup,
    /// A command that failed.
    Action,
}

/// Messages of one kind from one origin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct JournalRecordDto {
    /// Stays the same as long as the record exists, e.g. `scan:folders_unread`, `action:17`.
    pub id: String,
    /// Its place on the screen.
    pub section: JournalSection,
    /// Where it comes from.
    pub origin: JournalOrigin,
    /// `None` for a message the program does not know.
    pub kind: Option<JournalKind>,
    /// The collector, if all messages come from the same one.
    pub source: Option<String>,
    /// Time of the last message; only for backups and actions.
    #[serde(with = "time::serde::rfc3339::option")]
    #[specta(type = Option<String>)]
    pub at: Option<OffsetDateTime>,
    /// Number of messages; of findings for [`JournalKind::BackupNotSaved`].
    pub count: u32,
    /// Different messages, at most [`MAX_DETAILS`](super::records::MAX_DETAILS).
    pub details: Vec<JournalDetailDto>,
    /// How many there are.
    pub details_total: u32,
    /// What the user can do.
    pub action: Option<JournalAction>,
}

/// One message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct JournalDetailDto {
    /// i18n key.
    pub message_key: String,
    /// Arguments of the text.
    pub args: BTreeMap<String, String>,
    /// The folder or file as a template.
    pub path: Option<String>,
    /// The finding of the open report that contains it.
    pub finding: Option<FindingId>,
}

/// The button of a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JournalAction {
    /// Scan again.
    Rescan,
    /// Show the only finding of the record.
    ShowFinding {
        /// The finding.
        id: FindingId,
    },
    /// Open the settings.
    Settings {
        /// The tab.
        tab: SettingsTab,
    },
    /// Open the report of a backup.
    OpenReport {
        /// The backup.
        job: JobId,
    },
}

/// A tab of the settings (SPEC-11 §4.16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[expect(dead_code, reason = "the page opens the other tabs by itself")]
pub enum SettingsTab {
    /// Language and theme.
    General,
    /// Where to search.
    Search,
    /// AI.
    Ai,
    /// The game database.
    Games,
    /// Files of the program.
    Data,
}
