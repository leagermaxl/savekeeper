//! The texts `app/src/i18n/<lang>/<file>.json` and what must hold between them (SPEC-11 §4.7).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Context;
use serde_json::Value;

/// UI languages with the i18next plural forms each of them needs.
pub const LANGUAGES: [(&str, &[&str]); 2] = [
    ("ru", &["one", "few", "many", "other"]),
    ("en", &["one", "other"]),
];

/// Plural forms of i18next: `<key>_<form>`.
const FORMS: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// Texts of the languages: full key to text, in the order of [`LANGUAGES`].
#[derive(Debug, Default)]
pub struct Texts {
    languages: [BTreeMap<String, String>; 2],
    /// Keys with plural forms: some language has `<key>_other`.
    plurals: BTreeSet<String>,
    /// First segments of the keys.
    pub files: BTreeSet<String>,
}

impl Texts {
    /// Reads `<dir>/{ru,en}/*.json`.
    pub fn load(dir: &Path, problems: &mut Vec<String>) -> anyhow::Result<Self> {
        let mut texts = Self::default();
        for (all, (lang, _)) in texts.languages.iter_mut().zip(LANGUAGES) {
            let dir = dir.join(lang);
            let entries = std::fs::read_dir(&dir)
                .with_context(|| format!("cannot read {}", dir.display()))?;
            for entry in entries {
                let path = entry?.path();
                if path.extension().is_none_or(|ext| ext != "json") {
                    continue;
                }
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let json = std::fs::read_to_string(&path)
                    .with_context(|| format!("cannot read {}", path.display()))?;
                let value: Value = serde_json::from_str(&json)
                    .with_context(|| format!("{}: invalid JSON", path.display()))?;
                if !value.is_object() {
                    problems.push(format!("{lang}: {name}.json is not an object"));
                }
                flatten(lang, &name, &value, all, problems);
                texts.files.insert(name.into_owned());
            }
        }
        texts.plurals = texts
            .languages
            .iter()
            .flat_map(|all| all.keys())
            .filter_map(|key| key.strip_suffix("_other"))
            .map(str::to_owned)
            .collect();
        Ok(texts)
    }

    /// The key a text belongs to: without the plural form, if it is one.
    fn base<'a>(&self, key: &'a str) -> (&'a str, Option<&'a str>) {
        match key.rsplit_once('_') {
            Some((base, form)) if FORMS.contains(&form) && self.plurals.contains(base) => {
                (base, Some(form))
            }
            _ => (key, None),
        }
    }

    /// Languages without a text for `key`.
    pub fn missing(&self, key: &str) -> Vec<&'static str> {
        LANGUAGES
            .iter()
            .zip(&self.languages)
            .filter(|(_, all)| !has(all, key))
            .map(|((lang, _), _)| *lang)
            .collect()
    }

    /// Compares the languages and resolves the references of the texts.
    pub fn check(&self, problems: &mut Vec<String>) {
        let mut args: [BTreeMap<&str, BTreeSet<&str>>; 2] = Default::default();
        for ((all, args), (lang, needed)) in self.languages.iter().zip(&mut args).zip(LANGUAGES) {
            let mut forms: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
            for (key, text) in all {
                let (base, form) = self.base(key);
                forms.entry(base).or_default().extend(form);
                args.entry(base).or_default().extend(arguments(text));
                for reference in references(text) {
                    if !resolves(all, reference) {
                        problems.push(format!(
                            "{lang}: `{key}` refers to `{reference}`, which has no text"
                        ));
                    }
                }
            }
            for (base, present) in forms {
                if !self.plurals.contains(base) {
                    continue;
                }
                for form in needed.iter().filter(|form| !present.contains(*form)) {
                    problems.push(format!("{lang}: `{base}` has no plural form `{form}`"));
                }
            }
        }
        let [ru, en] = &args;
        for key in ru.keys().chain(en.keys()).collect::<BTreeSet<_>>() {
            match (ru.get(key), en.get(key)) {
                (Some(ru), Some(en)) if ru != en => {
                    problems.push(format!("`{key}`: arguments {ru:?} in ru, {en:?} in en"))
                }
                (Some(_), None) => problems.push(format!("`{key}` is only in ru")),
                (None, Some(_)) => problems.push(format!("`{key}` is only in en")),
                _ => {}
            }
        }
    }
}

fn flatten(
    lang: &str,
    key: &str,
    value: &Value,
    out: &mut BTreeMap<String, String>,
    problems: &mut Vec<String>,
) {
    match value {
        Value::Object(members) => {
            for (name, nested) in members {
                if name.is_empty() || name.contains(['.', ':']) {
                    problems.push(format!("{lang}: `{name}` in `{key}` cannot be a key"));
                }
                flatten(lang, &format!("{key}.{name}"), nested, out, problems);
            }
        }
        Value::String(text) => {
            if text.trim().is_empty() {
                problems.push(format!("{lang}: `{key}` is empty"));
            }
            out.insert(key.to_owned(), text.clone());
        }
        _ => problems.push(format!("{lang}: `{key}` is not a string")),
    }
}

fn has(all: &BTreeMap<String, String>, key: &str) -> bool {
    all.contains_key(key) || all.contains_key(&format!("{key}_other"))
}

/// A reference with an argument, `prefix.{{arg}}`, needs texts under the prefix. The texts of all
/// values of the argument are checked by the `i18n_keys` tests of the crates that know them.
fn resolves(all: &BTreeMap<String, String>, reference: &str) -> bool {
    match reference.split_once("{{") {
        Some((prefix, _)) => all.keys().any(|key| key.starts_with(prefix)),
        None => has(all, reference),
    }
}

/// Keys of `$t(key)` and `$t(key, {…})`.
fn references(text: &str) -> impl Iterator<Item = &str> {
    text.split("$t(").skip(1).map(|rest| {
        let end = rest.find([')', ',']).unwrap_or(rest.len());
        rest[..end].trim()
    })
}

/// Names in `{{name}}`, `{{- name}}` and `{{name, format}}`.
fn arguments(text: &str) -> impl Iterator<Item = &str> {
    text.split("{{").skip(1).map(|rest| {
        let end = rest.find("}}").unwrap_or(rest.len());
        let name = rest[..end].split(',').next().unwrap_or_default();
        name.trim_start_matches('-').trim()
    })
}
