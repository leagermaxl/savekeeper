//! Texts the report shares with the UI: titles of findings, names of categories, warnings
//! of exports. They are the files `app/src/i18n/<lang>/*.json` themselves, embedded at
//! build time as in `sk-system` (SPEC-11 §4.7), so there is one source.

use std::collections::BTreeMap;

use serde_json::Value;
use sk_core::model::Category;

use super::format::Lang;

/// Between the parts of `Finding.title`; every part may be a key (SPEC-11 §4.7).
const TITLE_SEPARATOR: &str = " — ";

macro_rules! namespaces {
    ($lang:literal: $($name:literal),+) => {
        [$((
            $name,
            include_str!(concat!("../../../../app/src/i18n/", $lang, "/", $name, ".json")),
        )),+]
    };
}

/// Namespaces the backup needs: file name and content.
const RU: [(&str, &str); 6] =
    namespaces!("ru": "category", "games", "heuristic", "issue", "rules", "system");
const EN: [(&str, &str); 6] =
    namespaces!("en": "category", "games", "heuristic", "issue", "rules", "system");

/// The texts of one language, with English as the fallback.
pub(super) struct Resources {
    lang: BTreeMap<&'static str, Value>,
    en: BTreeMap<&'static str, Value>,
}

impl Resources {
    pub fn new(lang: Lang) -> Self {
        // A test checks that they can be parsed.
        let parse = |files: [(&'static str, &str); 6]| {
            files
                .into_iter()
                .filter_map(|(name, json)| Some((name, serde_json::from_str(json).ok()?)))
                .collect::<BTreeMap<_, _>>()
        };
        Self {
            lang: match lang {
                Lang::Ru => parse(RU),
                Lang::En => BTreeMap::new(),
            },
            en: parse(EN),
        }
    }

    /// The text of a full key, `<namespace>.<path>`.
    fn text(&self, key: &str) -> Option<&str> {
        let (namespace, path) = key.split_once('.')?;
        [&self.lang, &self.en].into_iter().find_map(|texts| {
            path.split('.')
                .try_fold(texts.get(namespace)?, |value, name| value.get(name))?
                .as_str()
        })
    }

    /// `Finding.title` with its keys translated.
    pub fn title(&self, title: &str) -> String {
        title
            .split(TITLE_SEPARATOR)
            .map(|part| self.text(part).unwrap_or(part))
            .collect::<Vec<_>>()
            .join(TITLE_SEPARATOR)
    }

    pub fn category(&self, category: Category) -> String {
        let name = match category {
            Category::GameSave => "category.game_save",
            Category::GameConfig => "category.game_config",
            Category::AppConfig => "category.app_config",
            Category::AppData => "category.app_data",
            Category::UserFiles => "category.user_files",
            Category::DevEnvironment => "category.dev_environment",
            Category::Credentials => "category.credentials",
            Category::SystemSettings => "category.system_settings",
            Category::Reinstallable => "category.reinstallable",
            Category::Cache => "category.cache",
            Category::Unknown => "category.unknown",
        };
        self.text(name).unwrap_or(name).to_owned()
    }

    /// The message `key` with its arguments; the key and the arguments as they are if
    /// there is no text for it.
    pub fn message(&self, key: &str, args: &BTreeMap<String, String>) -> String {
        let Some(text) = self.text(key) else {
            let args = args
                .iter()
                .map(|(name, value)| format!(", {name}: {value}"));
            return key.to_owned() + &args.collect::<String>();
        };
        self.nested(&interpolate(text, |name| {
            args.get(name).map(String::as_str)
        }))
    }

    /// Replaces references `$t(key)`.
    fn nested(&self, text: &str) -> String {
        replace(text, "$t(", ")", |key| self.text(key))
    }
}

/// Replaces every `{{name}}` that has a value; values are not looked at again.
pub(super) fn interpolate<'v>(text: &str, value: impl Fn(&str) -> Option<&'v str>) -> String {
    replace(text, "{{", "}}", value)
}

fn replace<'v>(
    text: &str,
    open: &str,
    close: &str,
    value: impl Fn(&str) -> Option<&'v str>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(open) {
        out.push_str(before);
        let found = after
            .split_once(close)
            .and_then(|(name, tail)| Some((value(name.trim())?, tail)));
        match found {
            Some((value, tail)) => {
                out.push_str(value);
                rest = tail;
            }
            None => {
                out.push_str(open);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn all_files_can_be_parsed() {
        for (_, json) in RU.into_iter().chain(EN) {
            serde_json::from_str::<Value>(json).unwrap();
        }
    }

    #[test]
    fn titles_are_translated_by_parts() {
        let ru = Resources::new(Lang::Ru);
        assert_eq!(ru.title("system.title.wifi"), "Профили Wi-Fi");
        assert_eq!(ru.title("Portal — games.title.save"), "Portal — сохранения");
        for plain in ["", "a.b", "system.title", "system.title.none", "My Game"] {
            assert_eq!(ru.title(plain), plain);
        }
        let en = Resources::new(Lang::En);
        assert_eq!(en.title("system.title.wifi"), "Wi-Fi profiles");
        assert_eq!(en.category(Category::GameSave), "Game saves");
    }

    #[test]
    fn messages_have_arguments_and_references() {
        let en = Resources::new(Lang::En);
        let args = |list: &[(&str, &str)]| {
            let owned = list.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned()));
            owned.collect::<BTreeMap<_, _>>()
        };
        assert_eq!(
            en.message(
                "issue.system.registry_key_missing",
                &args(&[("key", "{{key}}")])
            ),
            "The registry key {{key}} does not exist and was skipped"
        );
        let reason = args(&[("reason", "locked")]);
        let text = en.message("issue.games.steam_library_unavailable", &reason);
        assert!(
            text.contains("(the file is in use by another program)"),
            "{text}"
        );
        assert_eq!(en.message("issue.x", &args(&[("a", "1")])), "issue.x, a: 1");
        assert_eq!(interpolate("{{a}} {{", |_| None), "{{a}} {{");
    }
}
