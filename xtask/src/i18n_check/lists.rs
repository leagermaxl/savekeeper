//! What the search for keys cannot decide itself. A new entry needs its reason next to it.

/// Whole strings that look like keys and are not: `(text, what it is)`.
pub const NOT_KEYS: &[(&str, &str)] = &[
    ("report.html", "a file of the backup"),
    ("rules.d", "the folder of the user's rules"),
    ("collector.games", DISPLAY_KEY),
    ("collector.rules", DISPLAY_KEY),
    ("collector.system", DISPLAY_KEY),
    ("scoring.cloud_synced_penalty", CONFIG_FIELD),
    ("scoring.installed_bonus", CONFIG_FIELD),
    ("scoring.select_threshold", CONFIG_FIELD),
    ("scoring.size_penalty_cap", CONFIG_FIELD),
    ("scoring.uninstalled_penalty", CONFIG_FIELD),
    ("scoring.unknown_select_threshold", CONFIG_FIELD),
];

const DISPLAY_KEY: &str = "`Collector::display_key`, which nothing shows";
const CONFIG_FIELD: &str = "the name of a config field, an argument of `scoring.bad_config`";

/// Strings that are completed at run time: `(file, text, what checks the results)`.
pub const BUILT: &[(&str, &str, &str)] = &[
    (
        "app/src-tauri/src/error.rs",
        "error.{code}",
        "the codes of `CmdError::new` are searched",
    ),
    (
        "crates/sk-llm/src/recommended.rs",
        "llm.recommended.",
        "sk-llm/tests/i18n_keys.rs",
    ),
    (
        "crates/sk-games/src/launchers.rs",
        "games.{launcher}",
        "not a key: `ScanIssue::source`",
    ),
    (
        "crates/sk-score/src/config.rs",
        "scoring.category_weights.{name}.irreplaceability",
        CONFIG_FIELD,
    ),
    (
        "crates/sk-score/src/config.rs",
        "scoring.category_weights.{name}.authored",
        CONFIG_FIELD,
    ),
];

/// Places of keys whose value cannot be followed: `(file, the value, the function
/// in this file that has the keys, why)`. Without a function the reason says what checks them.
pub const UNRESOLVED: &[(&str, &str, Option<&str>, &str)] = &[
    (
        "crates/sk-llm/src/runner/issues.rs",
        "key",
        Some("key_of"),
        "the key goes through a map",
    ),
    (
        "crates/sk-heuristics/src/finding.rs",
        "v.reason_key.to_owned()",
        None,
        "a field of `Verdict`, evidence; the strings `heuristic.*` are found by themselves",
    ),
];

/// Keys that are not messages of a [`ScanIssue`](sk_core::model::ScanIssue) and need no kind in
/// the Journal: whole keys, or with a `.` at the end all keys below. A key of none of these must
/// have a kind, so a new message cannot be forgotten.
pub const NOT_ISSUES: &[&str] = &[
    "category.",
    "error.",
    "evidence.",
    // Titles and notes of findings.
    "games.",
    // Reasons and titles of findings.
    "heuristic.config_like",
    "heuristic.dotfile",
    "heuristic.dotfolder",
    "heuristic.dpapi_bound",
    "heuristic.empty",
    "heuristic.git.",
    "heuristic.junk.",
    "heuristic.project_like",
    "heuristic.save_ext",
    "heuristic.saved_games",
    "heuristic.sqlite_recent",
    "heuristic.title.",
    "heuristic.unity_game",
    "heuristic.unknown",
    "heuristic.unreal_saves",
    "heuristic.user_content",
    "heuristic.usr.",
    "heuristic.uwp_package",
    "heuristic.uwp_saves",
    "heuristic.web.",
    // Titles, reasons, restore hints and `checklist.md`.
    "system.",
];
