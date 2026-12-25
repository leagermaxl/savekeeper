//! i18n keys of the LLM phase (SPEC-08 T-08-16, SPEC-11 §4.7).
//!
//! Every `llm.*` key in the sources of `sk-llm` and `sk-engine`, the texts the
//! UI builds from values of this crate (`llm.health.<status>`,
//! `llm.recommended.<when>`) and `evidence.llm` must have a text in both
//! `app/src/i18n/ru` and `app/src/i18n/en`; `llm.*` texts must be used; ru and
//! en must have the same keys and `{{args}}`; a text uses only the args the
//! code always passes; `$t(…)` references reach a text for every value.
//!
//! Resource layout as in `sk-heuristics/tests/i18n_keys.rs` (SPEC-11 §4.7): the
//! files `app/src/i18n/<lang>/*.json` are merged under a top-level key equal to
//! the file name; the full key is `<file>.<path>`.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sk_llm::{
    recommended_models, LlmHealthStatus, PrivacyViolation, ANTHROPIC_PROVIDER, LLM_EVIDENCE_KEY,
    OLLAMA_PROVIDER, OPENAI_COMPAT_PROVIDER, RECOMMENDED_TEXT_PREFIX,
};

/// UI languages (SPEC-11 FR-11-12).
const LANGUAGES: [&str; 2] = ["ru", "en"];

/// Namespace of the texts owned by the LLM phase.
const PREFIX: &str = "llm.";

/// Prefix of the texts of [`LlmHealthStatus`].
const HEALTH_PREFIX: &str = "llm.health.";

/// `$t(…)` prefix of the argument `provider`.
const PROVIDER_PREFIX: &str = "llm.provider.";

/// `$t(…)` prefix of the argument `reason` of `llm.privacy_blocked`.
const PRIVACY_PREFIX: &str = "llm.privacy_reason.";

/// Every message key of the two crates with the arguments that are always
/// passed. Optional ones (`command`, `app_guess`, `count` of the health check)
/// must not be used in a text: i18next leaves a missing `{{arg}}` as it is.
const MESSAGE_ARGS: [(&str, &[&str]); 16] = [
    (LLM_EVIDENCE_KEY, &["reason"]),
    ("llm.unreachable", &["provider", "model", "error"]),
    ("llm.model_missing", &["provider", "model"]),
    ("llm.auth_failed", &["provider", "model"]),
    ("llm.no_api_key", &[]),
    ("llm.cloud_declined", &["provider", "model", "count"]),
    ("llm.privacy_blocked", &["reason", "count"]),
    ("llm.limit_reached", &["limit", "skipped"]),
    ("llm.phase_timeout", &["budget_s"]),
    ("llm.provider_failed", &["provider", "model"]),
    (
        "llm.request_failed",
        &["provider", "model", "count", "error"],
    ),
    ("llm.bad_json", &["provider", "model", "count", "error"]),
    ("llm.truncated", &["provider", "model", "count"]),
    ("llm.refusal", &["provider", "model", "count"]),
    ("llm.missing_result", &["provider", "model", "count"]),
    ("llm.cache_error", &["error"]),
];

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Texts of one language: full key → text.
fn load_language(lang: &str) -> BTreeMap<String, String> {
    let dir = crate_dir().join("../../app/src/i18n").join(lang);
    let mut texts = BTreeMap::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let ns = path.file_stem().unwrap().to_string_lossy().into_owned();
        let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: invalid JSON: {e}", path.display()));
        flatten(&ns, &value, &path, &mut texts);
    }
    texts
}

fn flatten(key: &str, value: &Value, file: &Path, out: &mut BTreeMap<String, String>) {
    match value {
        Value::Object(members) => {
            for (name, nested) in members {
                flatten(&format!("{key}.{name}"), nested, file, out);
            }
        }
        Value::String(text) => {
            assert!(
                !text.trim().is_empty(),
                "{}: `{key}` is empty",
                file.display()
            );
            out.insert(key.to_owned(), text.clone());
        }
        other => panic!("{}: `{key}` is not a string: {other}", file.display()),
    }
}

fn owned(key: &str) -> bool {
    key.starts_with(PREFIX) || key == LLM_EVIDENCE_KEY
}

/// Library sources below `dir` (tests excluded).
fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            sources(&path, out);
        } else if name.ends_with(".rs")
            && !name.ends_with("_tests.rs")
            && !name.starts_with("tests")
        {
            out.push(path);
        }
    }
}

/// String literals of `sk-llm` and `sk-engine` that are whole keys
/// (`"llm.x"`; prefixes ending in `.` are not keys).
fn emitted_keys() -> BTreeSet<String> {
    let mut files = Vec::new();
    sources(&crate_dir().join("src"), &mut files);
    sources(&crate_dir().join("../sk-engine/src"), &mut files);
    let mut keys = BTreeSet::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        for (start, _) in text.match_indices('"') {
            let rest = &text[start + 1..];
            let len = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
                .unwrap_or(rest.len());
            let (literal, after) = rest.split_at(len);
            if after.starts_with('"') && owned(literal) && !literal.ends_with('.') {
                keys.insert(literal.to_owned());
            }
        }
    }
    keys
}

/// The serde (snake_case) names of every [`LlmHealthStatus`].
fn health_statuses() -> Vec<String> {
    let all = [
        LlmHealthStatus::Off,
        LlmHealthStatus::Ok,
        LlmHealthStatus::ModelMissing,
        LlmHealthStatus::Unreachable,
        LlmHealthStatus::NoApiKey,
        LlmHealthStatus::AuthFailed,
        LlmHealthStatus::Error,
    ];
    all.iter()
        .map(|status| {
            // Exhaustive: a new variant fails to compile here until it is added above.
            match status {
                LlmHealthStatus::Off
                | LlmHealthStatus::Ok
                | LlmHealthStatus::ModelMissing
                | LlmHealthStatus::Unreachable
                | LlmHealthStatus::NoApiKey
                | LlmHealthStatus::AuthFailed
                | LlmHealthStatus::Error => {}
            }
            let name = serde_json::to_value(status).unwrap();
            name.as_str().unwrap().to_owned()
        })
        .collect()
}

/// Full keys of the values a `$t(<prefix>{{arg}})` reference can reach.
fn referenced_keys() -> BTreeMap<&'static str, Vec<String>> {
    let providers = [OLLAMA_PROVIDER, OPENAI_COMPAT_PROVIDER, ANTHROPIC_PROVIDER];
    BTreeMap::from([
        (
            PROVIDER_PREFIX,
            providers
                .iter()
                .map(|p| format!("{PROVIDER_PREFIX}{p}"))
                .collect(),
        ),
        (
            PRIVACY_PREFIX,
            PrivacyViolation::ALL
                .iter()
                .map(|v| format!("{PRIVACY_PREFIX}{}", v.code()))
                .collect(),
        ),
    ])
}

/// Every key that must have a text.
fn required_keys() -> BTreeSet<String> {
    emitted_keys()
        .into_iter()
        .chain(referenced_keys().into_values().flatten())
        .chain(
            health_statuses()
                .iter()
                .map(|s| format!("{HEALTH_PREFIX}{s}")),
        )
        .chain(
            recommended_models()
                .iter()
                .map(|m| format!("{RECOMMENDED_TEXT_PREFIX}{}", m.when)),
        )
        .collect()
}

/// `{{arg}}` names of a text.
fn placeholders(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else { break };
        out.insert(after[..close].trim().to_owned());
        rest = &after[close + 2..];
    }
    out
}

#[test]
fn message_args_lists_every_key_in_the_sources() {
    let listed: BTreeSet<String> = MESSAGE_ARGS.iter().map(|(k, _)| (*k).to_owned()).collect();
    assert_eq!(emitted_keys(), listed, "`MESSAGE_ARGS` is out of date");
}

#[test]
fn every_key_has_texts() {
    for lang in LANGUAGES {
        let texts = load_language(lang);
        let missing: Vec<_> = required_keys()
            .into_iter()
            .filter(|k| !texts.contains_key(k))
            .collect();
        assert!(missing.is_empty(), "keys without {lang} text: {missing:?}");
    }
}

#[test]
fn every_text_is_used() {
    let required = required_keys();
    for lang in LANGUAGES {
        let stale: Vec<_> = load_language(lang)
            .into_keys()
            .filter(|k| owned(k) && !required.contains(k))
            .collect();
        assert!(stale.is_empty(), "{lang}: texts nothing uses: {stale:?}");
    }
}

#[test]
fn ru_and_en_have_the_same_keys_and_args() {
    let ru = load_language("ru");
    let en = load_language("en");
    let owned_keys = |texts: &BTreeMap<String, String>| -> BTreeSet<String> {
        texts.keys().filter(|k| owned(k)).cloned().collect()
    };
    assert_eq!(owned_keys(&ru), owned_keys(&en));
    for key in owned_keys(&ru) {
        assert_eq!(
            placeholders(&ru[&key]),
            placeholders(&en[&key]),
            "`{key}`: ru and en use different args"
        );
    }
}

#[test]
fn texts_use_only_the_given_args() {
    let given: BTreeMap<&str, &[&str]> = MESSAGE_ARGS.into_iter().collect();
    for lang in LANGUAGES {
        for (key, text) in load_language(lang).iter().filter(|(k, _)| owned(k)) {
            let args = given.get(key.as_str()).copied().unwrap_or_default();
            for used in placeholders(text) {
                assert!(
                    args.contains(&used.as_str()),
                    "{lang}: `{key}` uses `{used}`, the code always passes {args:?}"
                );
            }
        }
    }
}

/// Codes are never shown as they are, and every reference is one of the
/// checked prefixes (`every_key_has_texts` covers their values).
#[test]
fn codes_are_translated_by_references() {
    let provider = format!("$t({PROVIDER_PREFIX}{{{{provider}}}})");
    let reason = format!("$t({PRIVACY_PREFIX}{{{{reason}}}})");
    for lang in LANGUAGES {
        for (key, text) in load_language(lang)
            .iter()
            .filter(|(k, _)| k.starts_with(PREFIX))
        {
            let rest = text.replace(&provider, "").replace(&reason, "");
            assert!(!rest.contains("$t("), "{lang}: `{key}`: unknown reference");
            for code in ["provider", "reason"] {
                assert!(
                    !placeholders(&rest).contains(code),
                    "{lang}: `{key}` shows the code `{code}`"
                );
            }
        }
    }
}
