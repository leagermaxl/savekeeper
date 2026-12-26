//! What the backup needs from [`MessageCleaner`], the step every `errors[].message` passes
//! before it is written (SPEC-10 §4.4).

use std::path::Path;

use sk_core::env::Environment;
use sk_core::privacy::MessageCleaner;

/// The profile folder is named unlike the account.
fn clean(text: &str) -> String {
    let mut env = Environment::fake(Path::new("/pc"));
    for path in env.known_folders.values_mut() {
        let moved = path.to_string_lossy().replace("user", "m.lee");
        *path = moved.into();
    }
    env.user_name = "maxim".to_owned();
    MessageCleaner::new(&env).clean(text)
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
