//! Kinds of messages for the Journal screen (SPEC-01 §4.4, SPEC-11 §4.17).
//!
//! A message gets its kind from its `message_key`. The titles and hints of the
//! kinds are the texts `screen.journal.kind.<kind>.*` of the UI. Collecting the
//! messages and showing them is the job of the application.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sk_core::model::{Finding, FindingId, IssueSeverity, ScanIssue, Target};
use sk_core::path::starts_with_ci;
use specta::Type;

use JournalKind as Kind;

/// Section of the Journal, in the order of the screen.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "snake_case")]
pub enum JournalSection {
    /// Something may be missing from the results or from the backup.
    Lost,
    /// Something did not work, but no data is lost because of it.
    Know,
    /// Notes that need no action.
    Minor,
}

/// Kind of a Journal record, in the order of the tables of SPEC-11 §4.17,
/// which is the order of the records of a scan inside a section. The
/// serialized name is the `<kind>` of the i18n keys.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "snake_case")]
pub enum JournalKind {
    /// The backup ended with an error. Has no message keys.
    BackupFailed,
    /// Some findings were not fully backed up. Has no message keys.
    BackupNotSaved,
    /// A collector failed.
    SearchFailed,
    /// A drive is not connected.
    DriveMissing,
    /// Folders that could not be read.
    FoldersUnread,
    /// User folders on drives that were not searched.
    FoldersNotSearched,
    /// The folder of a finding or of the search is a link.
    LinkSkipped,
    /// Data of a launcher could not be read.
    GamesUnread,
    /// The config of a program does not lead to its data.
    AppFoldersUnread,
    /// More was found than is shown.
    TooMany,
    /// The built-in rules did not load.
    BuiltinRulesBroken,
    /// A git repository was not fully read or saved.
    GitPartial,
    /// Not all Wi-Fi passwords were saved.
    WifiPartial,
    /// Some Windows settings were not saved.
    WindowsPartial,
    /// The list of programs is incomplete.
    ProgramsPartial,
    /// A command of the application failed. Has no message keys.
    ActionFailed,
    /// The AI did not analyze every folder.
    AiIncomplete,
    /// The exclusions of the user are not applied.
    ExclusionsOff,
    /// The scan report was not written to disk.
    ReportNotKept,
    /// The size of a finding is unknown.
    SizeUnknown,
    /// The game manifest was not updated.
    GamesDbOld,
    /// A search rule was skipped.
    RuleError,
    /// A wrong value in the config file.
    BadSetting,
    /// Folders that were not sent to the AI on purpose.
    AiNotSent,
    /// A cache was not used.
    CacheReset,
    /// Notes the other screens show too.
    AlreadyShown,
    /// Registry keys that were skipped.
    RegistrySkipped,
    /// Details of the computer that could not be read.
    PcInfoPartial,
    /// Notes on the search rules.
    RuleNote,
    /// Notes for the developer.
    Internal,
}

impl JournalKind {
    /// The section of the kind.
    pub fn section(self) -> JournalSection {
        match self {
            Kind::BackupFailed
            | Kind::BackupNotSaved
            | Kind::SearchFailed
            | Kind::DriveMissing
            | Kind::FoldersUnread
            | Kind::FoldersNotSearched
            | Kind::LinkSkipped
            | Kind::GamesUnread
            | Kind::AppFoldersUnread
            | Kind::TooMany
            | Kind::BuiltinRulesBroken
            | Kind::GitPartial
            | Kind::WifiPartial
            | Kind::WindowsPartial
            | Kind::ProgramsPartial => JournalSection::Lost,
            Kind::ActionFailed
            | Kind::AiIncomplete
            | Kind::ExclusionsOff
            | Kind::ReportNotKept
            | Kind::SizeUnknown
            | Kind::GamesDbOld
            | Kind::RuleError
            | Kind::BadSetting => JournalSection::Know,
            Kind::AiNotSent
            | Kind::CacheReset
            | Kind::AlreadyShown
            | Kind::RegistrySkipped
            | Kind::PcInfoPartial
            | Kind::RuleNote
            | Kind::Internal => JournalSection::Minor,
        }
    }
}

const STEAM_LIBRARY: &str = "issue.games.steam_library_unavailable";
const FROM_JSON_SKIPPED: &str = "issue.rules.from_json_skipped";
/// Argument the kind of [`STEAM_LIBRARY`] and [`FROM_JSON_SKIPPED`] depends on.
const REASON_ARG: &str = "reason";

/// The tables of SPEC-11 §4.17. For the keys whose kind depends on the reason
/// it is the kind of the other reasons, see [`kind_of`].
const KINDS: &[(&str, JournalKind)] = &[
    ("collector.failed", Kind::SearchFailed),
    ("collector.panicked", Kind::SearchFailed),
    ("heuristic.data_invalid", Kind::SearchFailed),
    ("issue.scan.drive_missing", Kind::DriveMissing),
    ("issue.scan.dirs_unreadable", Kind::FoldersUnread),
    ("heuristic.access_denied", Kind::FoldersUnread),
    ("heuristic.read_failed", Kind::FoldersUnread),
    ("heuristic.folder_not_searched", Kind::FoldersNotSearched),
    ("issue.scan.reparse_root", Kind::LinkSkipped),
    (
        "issue.games.steam_libraryfolders_unreadable",
        Kind::GamesUnread,
    ),
    (
        "issue.games.steam_appmanifest_unreadable",
        Kind::GamesUnread,
    ),
    ("issue.games.launcher_file_unreadable", Kind::GamesUnread),
    (STEAM_LIBRARY, Kind::GamesUnread),
    ("issue.rules.from_json_too_large", Kind::AppFoldersUnread),
    ("issue.rules.from_json_unreadable", Kind::AppFoldersUnread),
    ("issue.rules.from_json_parse", Kind::AppFoldersUnread),
    ("issue.rules.from_json_empty", Kind::AppFoldersUnread),
    ("heuristic.usr_truncated", Kind::TooMany),
    ("heuristic.git_truncated", Kind::TooMany),
    ("issue.rules.glob_root_truncated", Kind::TooMany),
    ("issue.rules.from_json_truncated", Kind::TooMany),
    ("issue.rules.builtin_invalid", Kind::BuiltinRulesBroken),
    ("heuristic.git_failed", Kind::GitPartial),
    ("issue.system.git_bundle_failed", Kind::GitPartial),
    ("issue.system.git_status_failed", Kind::GitPartial),
    ("issue.system.git_worktree_cloud_only", Kind::GitPartial),
    ("issue.system.wifi_export_exit_code", Kind::WifiPartial),
    ("issue.system.wifi_key_protected", Kind::WifiPartial),
    ("issue.system.registry_export_failed", Kind::WindowsPartial),
    ("issue.system.registry_incomplete", Kind::WindowsPartial),
    ("issue.system.registry_read_failed", Kind::WindowsPartial),
    (
        "issue.system.drivers_export_exit_code",
        Kind::WindowsPartial,
    ),
    ("issue.system.task_export_failed", Kind::WindowsPartial),
    (
        "issue.system.tasks_hidden_without_admin",
        Kind::WindowsPartial,
    ),
    ("issue.system.file_copy_failed", Kind::WindowsPartial),
    ("issue.system.folder_read_failed", Kind::WindowsPartial),
    ("issue.system.cloud_only", Kind::WindowsPartial),
    (
        "issue.system.winget_export_exit_code",
        Kind::ProgramsPartial,
    ),
    ("issue.system.ps_module_not_copied", Kind::ProgramsPartial),
    ("llm.unreachable", Kind::AiIncomplete),
    ("llm.model_missing", Kind::AiIncomplete),
    ("llm.auth_failed", Kind::AiIncomplete),
    ("llm.no_api_key", Kind::AiIncomplete),
    ("llm.provider_failed", Kind::AiIncomplete),
    ("llm.phase_timeout", Kind::AiIncomplete),
    ("llm.limit_reached", Kind::AiIncomplete),
    ("llm.request_failed", Kind::AiIncomplete),
    ("llm.bad_json", Kind::AiIncomplete),
    ("llm.truncated", Kind::AiIncomplete),
    ("llm.refusal", Kind::AiIncomplete),
    ("llm.missing_result", Kind::AiIncomplete),
    ("classify.panicked", Kind::AiIncomplete),
    ("issue.scan.bad_exclude_globs", Kind::ExclusionsOff),
    ("report.save_failed", Kind::ReportNotKept),
    ("measure.panicked", Kind::SizeUnknown),
    ("issue.scan.measure_failed", Kind::SizeUnknown),
    ("issue.games.manifest_offline", Kind::GamesDbOld),
    ("issue.games.manifest_invalid", Kind::GamesDbOld),
    ("issue.rules.invalid_file", Kind::RuleError),
    ("issue.rules.user_dir_unreadable", Kind::RuleError),
    ("issue.rules.invalid_regex", Kind::RuleError),
    ("scoring.bad_config", Kind::BadSetting),
    ("heuristic.bad_ignored_template", Kind::BadSetting),
    ("llm.cloud_declined", Kind::AiNotSent),
    ("llm.privacy_blocked", Kind::AiNotSent),
    ("llm.cache_error", Kind::CacheReset),
    ("issue.games.manifest_cache_failed", Kind::CacheReset),
    ("scoring.sensitive_selected", Kind::AlreadyShown),
    ("scoring.category_conflict", Kind::AlreadyShown),
    ("issue.rules.registry_access_denied", Kind::RegistrySkipped),
    ("issue.system.registry_key_missing", Kind::RegistrySkipped),
    ("issue.games.registry_hklm_skipped", Kind::RegistrySkipped),
    ("issue.system.activation_query_failed", Kind::PcInfoPartial),
    ("issue.system.bitlocker_needs_admin", Kind::PcInfoPartial),
    ("issue.system.bitlocker_query_failed", Kind::PcInfoPartial),
    ("issue.system.winget_json_unreadable", Kind::PcInfoPartial),
    ("issue.rules.duplicate_id", Kind::RuleNote),
    (FROM_JSON_SKIPPED, Kind::RuleNote),
    ("scoring.bad_number", Kind::Internal),
    ("scoring.no_evidence", Kind::Internal),
];

const KEYS: [&str; KINDS.len()] = {
    let mut keys = [""; KINDS.len()];
    let mut i = 0;
    while i < keys.len() {
        keys[i] = KINDS[i].0;
        i += 1;
    }
    keys
};

/// Every `message_key` that has a kind, each once (for `xtask i18n-check`).
pub const KNOWN_KEYS: &[&str] = &KEYS;

/// Section and kind of a message. An unknown key has no kind, its section
/// follows from the severity.
pub fn classify(issue: &ScanIssue) -> (JournalSection, Option<JournalKind>) {
    let kind = kind_of(issue);
    let section = match (kind, issue.severity) {
        (Some(kind), _) => kind.section(),
        (None, IssueSeverity::Error) => JournalSection::Lost,
        (None, IssueSeverity::Warning) => JournalSection::Know,
        (None, IssueSeverity::Info) => JournalSection::Minor,
    };
    (section, kind)
}

fn kind_of(issue: &ScanIssue) -> Option<JournalKind> {
    let key = issue.message_key.as_str();
    let reason = issue.message_args.get(REASON_ARG).map(String::as_str);
    match (key, reason) {
        (STEAM_LIBRARY, Some("drive_missing")) => Some(Kind::DriveMissing),
        (FROM_JSON_SKIPPED, Some("missing" | "network")) => Some(Kind::AppFoldersUnread),
        _ => KINDS.iter().find(|(k, _)| *k == key).map(|(_, kind)| *kind),
    }
}

/// The finding to show for the `path` of a message (a template): the one whose
/// folder is `path` or contains it, the closest of several, the first of equally
/// close ones. A finding of a single file only matches that file.
///
/// Templates are compared as they are, by whole names and ignoring case, so
/// `{HOME}` does not contain `{DOCUMENTS}`.
pub fn finding_for(path: &str, findings: &[Finding]) -> Option<FindingId> {
    let path = template_path(path);
    let mut closest: Option<(usize, &Finding)> = None;
    for finding in findings {
        let own = match &finding.target {
            Target::FileSet { root, .. } => root,
            Target::File { path, .. } => path,
            Target::Registry { .. } | Target::SystemExport { .. } => continue,
        };
        let own = template_path(own.as_str());
        let depth = own.components().count();
        if starts_with_ci(&path, &own) && closest.is_none_or(|(best, _)| depth > best) {
            closest = Some((depth, finding));
        }
    }
    closest.map(|(_, finding)| finding.id.clone())
}

/// A template as a path. `/` separates names on every platform, `\` only on Windows.
fn template_path(template: &str) -> PathBuf {
    PathBuf::from(template.replace('\\', "/"))
}
