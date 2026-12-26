//! Steam accounts and libraries of another computer (SPEC-13 §4.2).

use std::collections::BTreeSet;

use sk_core::env::{Environment, StoreUser};
use sk_core::template::Token;

use super::guard::Disk;
use super::Place;

/// Launcher id of Steam (SPEC-05).
pub(super) const STEAM: &str = "steam";

/// The files of a Steam account go to another one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct AccountChange {
    /// id3 in the backup.
    pub from: String,
    /// id3 here.
    pub to: String,
}

impl AccountChange {
    /// `saved`: accounts in the backup; `users`: accounts here, the default one first.
    ///
    /// Only if there is no doubt: the files of two accounts must not get mixed. Otherwise
    /// they go to a folder of their own account, which Steam uses when it logs in.
    pub fn find(saved: &BTreeSet<String>, users: &[String]) -> Option<Self> {
        let to = users.first()?;
        let mut absent = saved.iter().filter(|id| !users.contains(id));
        let from = absent.next()?;
        if absent.next().is_some() || saved.contains(to) {
            return None;
        }
        Some(Self {
            from: from.clone(),
            to: to.clone(),
        })
    }

    /// Changes the account in `place`, if it is this one.
    pub fn apply(&self, place: &mut Place) -> bool {
        if account(place) != Some(&self.from) {
            return false;
        }
        place.names[1].clone_from(&self.to);
        true
    }
}

/// id3 of the account whose folder `{STEAM}\userdata\<id3>` has the place.
pub(super) fn account(place: &Place) -> Option<&str> {
    if place.root != Token::Steam {
        return None;
    }
    let [userdata, id, ..] = place.names.as_slice() else {
        return None;
    };
    (userdata.eq_ignore_ascii_case("userdata") && is_account(id)).then_some(id)
}

/// Whether a folder of `userdata` is one of an account. Steam makes `0` before anyone logs
/// in, and does not read it later.
fn is_account(id: &str) -> bool {
    id.parse::<u32>()
        .is_ok_and(|n| n != 0 && n.to_string() == id)
}

/// id3 of the accounts here, first the one that Steam used last, if it is known.
pub(super) fn users(env: &Environment, disk: &dyn Disk) -> Vec<String> {
    let Some(steam) = env.launchers.iter().find(|launcher| launcher.id == STEAM) else {
        return Vec::new();
    };
    let accounts = steam.user_ids.iter().filter(|user| is_account(&user.id));
    let accounts: Vec<&StoreUser> = accounts.collect();
    let mut users: Vec<String> = accounts.iter().map(|user| user.id.clone()).collect();
    if users.len() > 1 {
        let file = steam
            .root
            .as_ref()
            .map(|root| root.join("config").join("loginusers.vdf"));
        let recent = file
            .and_then(|file| disk.text(&file))
            .and_then(|text| most_recent(&text));
        let recent = recent.and_then(|id64| {
            let mut accounts = accounts.iter();
            accounts.position(|user| user.alt_id.as_ref() == Some(&id64))
        });
        if let Some(index) = recent {
            users[..=index].rotate_right(1);
        }
    }
    users
}

/// id64 of the account with `"MostRecent" "1"` in `loginusers.vdf`:
/// `"users" { "<id64>" { "<key>" "<value>" … } … }`.
fn most_recent(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let mut depth = 0usize;
    let mut id = String::new();
    // A key that waits for its value.
    let mut key: Option<String> = None;
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                depth += 1;
                if let (2, Some(key)) = (depth, key.take()) {
                    id = key;
                }
            }
            '}' => {
                depth = depth.checked_sub(1)?;
                key = None;
            }
            '"' => {
                let mut word = String::new();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => word.push(chars.next()?),
                        c => word.push(c),
                    }
                }
                match key.take() {
                    Some(key) if depth == 2 => {
                        if key.eq_ignore_ascii_case("MostRecent") && word == "1" {
                            return Some(id);
                        }
                    }
                    Some(_) => {}
                    None => key = Some(word),
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether the place is in the folder of a game: `…\steamapps\common\<game>\…`.
pub(super) fn in_library(place: &Place) -> bool {
    game_folder(place).is_some()
}

/// Writes the folder of the game as `{GAME_DIR}`.
pub(super) fn leave_library(place: &mut Place) {
    if let Some(index) = game_folder(place) {
        place.names.drain(..=index);
        place.root = Token::GameDir;
    }
}

/// Index of `<game>`.
fn game_folder(place: &Place) -> Option<usize> {
    let is_common = |pair: &[String]| {
        pair[0].eq_ignore_ascii_case("steamapps") && pair[1].eq_ignore_ascii_case("common")
    };
    let index = place.names.windows(2).position(is_common)? + 2;
    (index < place.names.len()).then_some(index)
}

#[cfg(test)]
mod tests {
    use super::most_recent;

    #[test]
    fn finds_the_last_account() {
        let text = "\"users\"\r\n{\r\n\t\"76561198000000001\"\n\t{\n\t\t\"PersonaName\"\t\t\"a \
                    \\\"MostRecent\\\" }\"\n\t\t\"MostRecent\"\t\"0\"\n\t}\n\t\
                    \"76561198000000002\"\n\t{\n\t\t\"AccountName\"\t\"MostRecent\"\n\t\t\
                    \"mostrecent\"\t\"1\"\n\t}\n}\n";
        assert_eq!(most_recent(text).as_deref(), Some("76561198000000002"));
        for broken in [
            "",
            "}",
            "\"users",
            "\"users\" { \"1\" { \"MostRecent\" ",
            "{{{{",
        ] {
            assert_eq!(most_recent(broken), None, "{broken}");
        }
    }
}
