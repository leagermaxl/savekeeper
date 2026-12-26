//! Cleaning of messages the user sees or copies: they come from the OS and from programs
//! and may hold absolute paths and names (SPEC-02 §4.2).

use super::{redact_emails, redact_names, redact_tokens, REDACTED};
use crate::env::{Environment, KnownFolder};
use crate::logging::LineRedactor;

/// Folders of `C:\Users` that are nobody's profile.
const SHARED_PROFILES: [&str; 4] = ["Public", "Default", "Default User", "All Users"];

/// Removes personal data from messages of the OS and of programs.
#[derive(Debug, Clone)]
pub struct MessageCleaner {
    folders: LineRedactor,
    user_name: String,
    machine_name: String,
    /// `C:\Users`: a profile folder in it may be named unlike the account, also in its
    /// short form (`MAXLYU~1`), or belong to someone else.
    profiles: Option<Vec<char>>,
}

impl MessageCleaner {
    /// Takes the paths and names of `env`.
    pub fn new(env: &Environment) -> Self {
        let profiles = env
            .known_folder(KnownFolder::Home)
            .and_then(|home| home.parent())
            // Not a whole drive: `D:\max`.
            .filter(|parent| parent.file_name().is_some())
            .map(|parent| parent.to_string_lossy().chars().collect());
        Self {
            folders: LineRedactor::new(env),
            user_name: env.user_name.clone(),
            machine_name: env.machine_name.clone(),
            profiles,
        }
    }

    /// `text` with paths of known folders as tokens, without names of profiles, the user
    /// and the machine, emails and tokens.
    pub fn clean(&self, text: &str) -> String {
        self.without_names(&redact_tokens(&redact_emails(&self.without_paths(text))))
    }

    /// [`clean`](Self::clean) that keeps strings which look like tokens: for paths, rule
    /// ids and names of models.
    pub fn clean_names(&self, text: &str) -> String {
        self.without_names(&redact_emails(&self.without_paths(text)))
    }

    /// Always the first step: the others would change the user name in the paths.
    fn without_paths(&self, text: &str) -> String {
        self.without_profiles(&self.folders.replace_folders(text))
    }

    fn without_names(&self, text: &str) -> String {
        redact_names(text, &self.user_name, &self.machine_name)
    }

    /// Replaces the folder name after every `C:\Users\`.
    fn without_profiles(&self, text: &str) -> String {
        let Some(profiles) = &self.profiles else {
            return text.to_owned();
        };
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        while i < chars.len() {
            let rest = &chars[i..];
            let found = rest.len() > profiles.len()
                && rest.iter().zip(profiles).all(|(a, b)| same(*a, *b))
                && is_separator(rest[profiles.len()]);
            if !found {
                out.push(chars[i]);
                i += 1;
                continue;
            }
            let separators = rest[profiles.len()..]
                .iter()
                .take_while(|c| is_separator(**c))
                .count();
            let name_start = profiles.len() + separators;
            let name_len = name_length(&rest[name_start..]);
            let name: String = rest[name_start..name_start + name_len].iter().collect();
            out.extend(&rest[..name_start]);
            let shared = SHARED_PROFILES
                .iter()
                .any(|s| s.eq_ignore_ascii_case(&name));
            out.push_str(if name.is_empty() || shared {
                &name
            } else {
                REDACTED
            });
            i += name_start + name_len;
        }
        out
    }
}

fn is_separator(c: char) -> bool {
    matches!(c, '\\' | '/')
}

fn same(a: char, b: char) -> bool {
    a == b || (is_separator(a) && is_separator(b)) || a.to_lowercase().eq(b.to_lowercase())
}

/// Length of the file name at the start of `text`. Only a name before a separator can
/// be told to have spaces in it; else it ends at the first one.
fn name_length(text: &[char]) -> usize {
    let ends = |c: &char| is_separator(*c) || c.is_control() || r#":*?"<>|'"#.contains(*c);
    let end = text.iter().position(ends).unwrap_or(text.len());
    if text.get(end).is_some_and(|c| is_separator(*c)) {
        return end;
    }
    let space = text[..end].iter().position(|c| c.is_whitespace());
    space.unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// The profile folder is named unlike the account.
    fn cleaner() -> MessageCleaner {
        let mut env = Environment::fake(Path::new("/pc"));
        for path in env.known_folders.values_mut() {
            let moved = path.to_string_lossy().replace("user", "m.lee");
            *path = moved.into();
        }
        env.user_name = "maxim".to_owned();
        MessageCleaner::new(&env)
    }

    #[test]
    fn names_that_look_like_tokens_are_kept() {
        let cleaner = cleaner();
        for (text, names, all) in [
            (
                "/pc/Users/m.lee/AppData/Roaming/My-Very-Long-Application-Folder/x",
                "{APPDATA}/My-Very-Long-Application-Folder/x",
                "{APPDATA}/<redacted>/x",
            ),
            (
                "claude-haiku-4-5-20251001",
                "claude-haiku-4-5-20251001",
                "<redacted>",
            ),
        ] {
            assert_eq!(cleaner.clean_names(text), names);
            assert_eq!(cleaner.clean(text), all);
        }
    }

    #[test]
    fn clean_names_still_removes_personal_data() {
        let cleaner = cleaner();
        for (text, cleaned) in [
            (r"D:\Maxim\saves", r"D:\<redacted>\saves"),
            (
                "backup-of-maxim-from-fake-pc-2026-12-26",
                "backup-of-<redacted>-from-<redacted>-2026-12-26",
            ),
            ("/pc/Users/m.lee/Desktop", "{DESKTOP}"),
            ("/pc/Users/anna/x", "/pc/Users/<redacted>/x"),
            ("maxim@example.com", "<redacted>"),
        ] {
            assert_eq!(cleaner.clean_names(text), cleaned);
        }
    }
}
