//! The one step every `errors[].message` passes before it is written: messages come from
//! the OS and from programs and may hold absolute paths and names (SPEC-10 §4.4).

use sk_core::env::{Environment, KnownFolder};
use sk_core::logging::LineRedactor;
use sk_core::privacy::{redact, REDACTED};

/// Folders of `C:\Users` that are nobody's profile.
const SHARED_PROFILES: [&str; 4] = ["Public", "Default", "Default User", "All Users"];

/// Removes personal data from messages.
pub(super) struct Messages<'a> {
    env: &'a Environment,
    folders: LineRedactor,
    /// `C:\Users`: a profile folder in it may be named unlike the account, also in its
    /// short form (`MAXLYU~1`), or belong to someone else.
    profiles: Option<Vec<char>>,
}

impl<'a> Messages<'a> {
    pub fn new(env: &'a Environment) -> Self {
        let profiles = env
            .known_folder(KnownFolder::Home)
            .and_then(|home| home.parent())
            // Not a whole drive: `D:\max`.
            .filter(|parent| parent.file_name().is_some())
            .map(|parent| parent.to_string_lossy().chars().collect());
        Self {
            env,
            folders: LineRedactor::new(env),
            profiles,
        }
    }

    /// `text` with paths of known folders as tokens, without names of profiles, the user
    /// and the machine, emails and tokens.
    pub fn clean(&self, text: &str) -> String {
        // First the paths: `redact` would change the user name in them.
        let text = self.folders.replace_folders(text);
        redact(&self.without_profiles(&text), self.env)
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
    fn clean(text: &str) -> String {
        let mut env = Environment::fake(Path::new("/pc"));
        for path in env.known_folders.values_mut() {
            let moved = path.to_string_lossy().replace("user", "m.lee");
            *path = moved.into();
        }
        env.user_name = "maxim".to_owned();
        Messages::new(&env).clean(text)
    }

    #[test]
    fn known_folders_become_tokens() {
        assert_eq!(
            clean("cannot open /pc/Users/m.lee/AppData/Roaming/x.txt: denied"),
            "cannot open {APPDATA}/x.txt: denied"
        );
        assert_eq!(clean(r"\PC\users\M.LEE\Desktop"), "{DESKTOP}");
        assert_eq!(clean("'/pc/Users/m.lee'"), "'{HOME}'");
    }

    #[test]
    fn other_profile_folders_have_no_name() {
        for (text, cleaned) in [
            ("/pc/Users/MLEE~1/x", "/pc/Users/<redacted>/x"),
            (r"\pc\Users\\Anna K\\x", r"\pc\Users\\<redacted>\\x"),
            (
                "in /pc/Users/anna not found",
                "in /pc/Users/<redacted> not found",
            ),
            ("/pc/Users/anna", "/pc/Users/<redacted>"),
            ("/pc/Users/Public2/x", "/pc/Users/<redacted>/x"),
            ("/pc/Users", "/pc/Users"),
            ("/pc/Users/", "/pc/Users/"),
        ] {
            assert_eq!(clean(text), cleaned);
        }
        assert_eq!(clean("/pc/Users/Default/x"), "/pc/Users/Default/x");
    }

    #[test]
    fn names_and_emails_are_redacted() {
        assert_eq!(
            clean("maxim@example.com on FAKE-PC: Maxim, exit code 5"),
            "<redacted> on <redacted>: <redacted>, exit code 5"
        );
    }
}
