//! `i18n-check` on small repositories with one mistake each, and on this one.

mod places;

use std::path::Path;

use tempfile::TempDir;

use super::*;

const LIB: &str = "crates/sk-one/src/lib.rs";
/// Functions that make messages: of an issue, of an issue through another function, of evidence.
const MAKERS: &str = r#"
fn issue(source: &str, key: &str) -> ScanIssue { ScanIssue { message_key: key.to_owned() } }
impl Partial { fn add(&mut self, a: Map<K, V>, message_key: &str) { self.v.push(issue("s", message_key)) } }
fn evidence(key: &str) -> Evidence { Evidence { message_key: key.into(), args } }
fn calls() { p.add(a, "issue.one.bad"); evidence("evidence.one") }
"#;
const TITLE: &str = r#""kind": { "broken": { "title": "T", "hint": "H" } }"#;

/// A repository without mistakes: one crate, one command, one kind with one key.
struct Repo(TempDir);

impl Repo {
    fn new() -> Self {
        let repo = Self(TempDir::new().unwrap());
        for lang in ["ru", "en"] {
            repo.texts(lang, "issue", r#"{ "one": { "bad": "Bad {{error}}" } }"#);
            repo.texts(lang, "evidence", r#"{ "one": "One" }"#);
            repo.texts(lang, "error", r#"{ "busy": "Busy" }"#);
            repo.texts(
                lang,
                "screen",
                &format!(r#"{{ "journal": {{ {TITLE} }} }}"#),
            );
        }
        repo.write(JOURNAL, r#"const KINDS: &[&str] = &["issue.one.bad"];"#);
        repo.write("crates/sk-engine/src/lib.rs", "pub mod journal;");
        repo.write(
            "app/src-tauri/src/main.rs",
            r#"fn f() { CmdError::new("busy"); }"#,
        );
        repo.lib("");
        repo
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn texts(&self, lang: &str, file: &str, json: &str) {
        self.write(&format!("app/src/i18n/{lang}/{file}.json"), json);
    }

    /// Adds `code` to the library, which already uses the key with a kind.
    fn lib(&self, code: &str) {
        self.write(
            LIB,
            &format!("fn known() {{ x(\"issue.one.bad\") }}\n{code}"),
        );
    }

    fn check(&self, kinds: &[&str]) -> Vec<String> {
        let report = check(self.0.path(), &["issue.one.bad"], kinds).unwrap();
        report.problems.into_iter().collect()
    }

    fn problems(&self) -> Vec<String> {
        self.check(&["broken"])
    }

    /// Checks that `code` in the library gives one problem for each of `expected`, which are
    /// parts of the messages, and no other ones.
    #[track_caller]
    fn assert_code(&self, code: &str, expected: &[&str]) {
        self.lib(code);
        assert_problems(&self.problems(), expected, code);
    }
}

#[track_caller]
fn assert_problems(problems: &[String], expected: &[&str], what: &str) {
    assert_eq!(problems.len(), expected.len(), "{what}: {problems:#?}");
    for part in expected {
        assert!(
            problems.iter().any(|p| p.contains(part)),
            "{what}: no `{part}` in {problems:#?}"
        );
    }
}

/// The texts and sources of this repository.
#[test]
fn this_repository_has_no_mistakes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let report = check(&root, KNOWN_KEYS, kinds::all()).unwrap();
    assert_eq!(report.problems, BTreeSet::new());
    assert!(report.keys > 150, "{}", report.keys);
}

#[test]
fn all_kinds_are_known() {
    let kinds = kinds::all();
    assert!(kinds.len() >= 30, "{kinds:?}");
    for kind in [
        "backup_failed",
        "search_failed",
        "action_failed",
        "internal",
    ] {
        assert!(kinds.contains(&kind), "{kinds:?}");
    }
}

#[test]
fn a_correct_repository() {
    assert_eq!(Repo::new().problems(), Vec::<String>::new());
}

#[test]
fn a_key_without_text() {
    let repo = Repo::new();
    let gone = "fn f() { g(\"evidence.gone\") }";
    repo.assert_code(
        gone,
        &[
            "crates/sk-one/src/lib.rs:2: `evidence.gone` has no ru text",
            "`evidence.gone` has no en text",
        ],
    );
    repo.texts("ru", "evidence", r#"{ "one": "1", "gone": "2" }"#);
    repo.assert_code(
        gone,
        &[
            "`evidence.gone` has no en text",
            "`evidence.gone` is only in ru",
        ],
    );
}

#[test]
fn an_error_code_without_text() {
    let repo = Repo::new();
    let main = "app/src-tauri/src/main.rs";
    repo.write(
        main,
        r#"fn f() { CmdError::new("busy"); CmdError::new("new"); }"#,
    );
    let expected = ["`error.new` has no ru text", "`error.new` has no en text"];
    assert_problems(&repo.problems(), &expected, "code");
    for code in [
        r#"fn f() { CmdError::new("new",) }"#,
        r#"impl From<io::Error> for CmdError { fn from(_: io::Error) -> Self { Self::new("new") } }"#,
        r#"impl CmdError { fn f() -> Self { Self::new("new") } }"#,
    ] {
        repo.write(main, code);
        assert_problems(&repo.problems(), &expected, code);
    }
    for code in [
        "fn f(code: &str) { CmdError::new(code); }",
        "fn f() { r.map_err(CmdError::new) }",
        "impl CmdError { fn f(c: &str) -> Self { Self::new(c) } }",
    ] {
        repo.write(main, code);
        assert_problems(&repo.problems(), &["the code of `CmdError::new`"], code);
    }
    repo.write(
        main,
        "impl From<CmdError> for State { fn f() -> Self { Self::new(a, b) } }",
    );
    assert_problems(&repo.problems(), &[], "another type");
}

#[test]
fn a_message_without_kind() {
    let repo = Repo::new();
    for lang in ["ru", "en"] {
        repo.texts(
            lang,
            "issue",
            r#"{ "one": { "bad": "{{error}}", "new": "N" } }"#,
        );
    }
    // By its name.
    repo.assert_code(
        "const A: &str = \"issue.one.new\";",
        &["`issue.one.new` has no kind"],
    );
    // `evidence.` needs no kind, but this one is the message of an issue.
    let without_kind = ["`evidence.one` is a message without a kind"];
    for code in [
        r#"fn f() { ScanIssue { path: None, message_key: "evidence.one".to_owned() } }"#,
        r#"const K: &str = "evidence.one"; fn f() { ScanIssue { message_key: K.into(), a: 1 } }"#,
        r#"fn f() { m::issue("s", "evidence.one") }"#,
        r#"const K: &str = "evidence.one"; fn f() { issue(&a(1, 2), K) }"#,
        r#"fn f() { p.add(1, "evidence.one") }"#,
    ] {
        repo.assert_code(&format!("{code}{MAKERS}"), &without_kind);
    }
    for code in [
        r#"fn f() { Evidence { message_key: "evidence.one".to_owned() } }"#,
        r#"fn f() { evidence("evidence.one") }"#,
        r#"fn f() { issue("evidence.one", "issue.one.bad") }"#,
        r#"struct ScanIssue { message_key: String }"#,
        r#"fn f() { if let ScanIssue { message_key: "evidence.one", .. } = i {} }"#,
        r#"fn f() { i.message_key == "evidence.one" }"#,
    ] {
        repo.assert_code(&format!("{code}{MAKERS}"), &[]);
    }
}

#[test]
fn a_kind_whose_key_is_not_found() {
    let repo = Repo::new();
    repo.write(LIB, "");
    let expected = ["`issue.one.bad` has a kind in `sk_engine::journal`, but is not found"];
    assert_problems(&repo.problems(), &expected, "stale");
}

#[test]
fn a_kind_without_title_or_hint() {
    let repo = Repo::new();
    let expected = |part: &str, langs: &[&str]| -> Vec<String> {
        langs
            .iter()
            .map(|lang| format!("`screen.journal.kind.quiet.{part}` has no {lang} text"))
            .collect()
    };
    let mut both = expected("title", &["ru", "en"]);
    both.extend(expected("hint", &["ru", "en"]));
    let both: Vec<&str> = both.iter().map(String::as_str).collect();
    assert_problems(&repo.check(&["broken", "quiet"]), &both, "no texts");

    for (part, other) in [("title", "hint"), ("hint", "title")] {
        let json = format!(
            r#"{{ "journal": {{ "kind": {{ "broken": {{ "title": "T", "hint": "H" }}, "quiet": {{ "{other}": "X" }} }} }} }}"#
        );
        for lang in ["ru", "en"] {
            repo.texts(lang, "screen", &json);
        }
        let expected = expected(part, &["ru", "en"]);
        let expected: Vec<&str> = expected.iter().map(String::as_str).collect();
        assert_problems(&repo.check(&["broken", "quiet"]), &expected, part);
    }
    // Its title is the text of the error.
    let repo = Repo::new();
    assert_problems(
        &repo.check(&["broken", "action_failed"]),
        &[],
        "action_failed",
    );
    assert_problems(&repo.check(&[]), &["the kinds of"], "no kinds");
}

#[test]
fn texts_of_the_two_languages() {
    let ru = r#"{
        "bad": "{{error}}", "args": "{{a}}", "empty": " ", "only": "x", "number": 1,
        "days_one": "{{count}} день", "days_few": "{{count}} дня",
        "days_many": "{{count}} дней", "days_other": "{{count}} дня",
        "files_one": "{{count}} файл", "files_other": "{{count}} файла",
        "say_other": "other", "ref": "$t(issue.none) $t(gone.{{a}}) $t(evidence.one)",
        "a.b": "x"
    }"#;
    let en = r#"{
        "bad": "{{- error, upper}}", "args": "{{b}}", "empty": "x",
        "days_one": "{{count}} day", "days_other": "{{count}} days",
        "files_one": "{{count}} file", "files_other": "{{count}} files",
        "say_other": "other", "say_one": "one", "ref": "$t(issue.days, {}) {{a}}"
    }"#;
    let repo = Repo::new();
    for (lang, json) in [("ru", ru), ("en", en)] {
        repo.texts(lang, "issue", &format!(r#"{{ "one": {json} }}"#));
    }
    assert_problems(
        &repo.problems(),
        &[
            "`issue.one.args`: arguments {\"a\"} in ru, {\"b\"} in en",
            "ru: `issue.one.empty` is empty",
            "`issue.one.only` is only in ru",
            "ru: `issue.one.number` is not a string",
            "ru: `issue.one.files` has no plural form `few`",
            "ru: `issue.one.files` has no plural form `many`",
            "ru: `issue.one.say` has no plural form `one`",
            "ru: `issue.one.say` has no plural form `few`",
            "ru: `issue.one.say` has no plural form `many`",
            "ru: `issue.one.ref` refers to `issue.none`",
            "ru: `issue.one.ref` refers to `gone.{{a}}`",
            "en: `issue.one.ref` refers to `issue.days`",
            "ru: `a.b` in `issue.one` cannot be a key",
            "`issue.one.a.b` is only in ru",
        ],
        "texts",
    );
}

/// A key in Rust is written without the plural form.
#[test]
fn a_plural_key_in_rust() {
    let repo = Repo::new();
    repo.texts(
        "ru",
        "evidence",
        r#"{ "one": "1", "n_one": "1", "n_few": "2", "n_many": "5", "n_other": "1.5" }"#,
    );
    repo.texts(
        "en",
        "evidence",
        r#"{ "one": "1", "n_one": "1", "n_other": "2" }"#,
    );
    repo.assert_code("fn f() { g(\"evidence.n\") }", &[]);
}

#[test]
fn a_string_with_letters_keys_do_not_have() {
    let repo = Repo::new();
    for text in ["issue.one.not-found", "issue.one..bad", "issue.one/bad"] {
        repo.assert_code(
            &format!("fn f() {{ g(\"{text}\") }}"),
            &["looks like a key"],
        );
    }
}

/// Nothing here is a key of the application.
#[test]
fn strings_that_are_not_keys() {
    let repo = Repo::new();
    for code in [
        "// \"issue.a\"\n/* /* \"issue.a\" */ \"issue.b\" */\n/// \"issue.c\"\nfn f() {}",
        "#[template(path = \"error.html\")]\nstruct A;",
        "#[cfg(test)]\nmod tests { fn f() { g(\"issue.a\") } }",
        "#[cfg(all(test, windows))]\npub(crate) fn f() -> [u8; 2] { g(\"issue.a\") }",
        "#[test]\nfn f() { g(\"issue.a\") }\n#[tokio::test(flavor = \"a\")]\nfn g() { \"issue.b\" }",
        "struct A { #[cfg(test)] b: u8 }\nfn f() { g(\"evidence.one\", \"rules.d\") }",
        "fn f() { g(\"issue\", \"issue. A text\", \"a.yaml\", \"issue.a b\", 1.5, '\"') }",
        "fn f<'a>(a: &'a str) { g(b'\"', '\\'', \"\\\"issue.a\") }",
    ] {
        repo.assert_code(code, &[]);
    }
}

#[test]
fn strings_that_are_keys() {
    let repo = Repo::new();
    let missing = ["`evidence.a` has no ru text", "`evidence.a` has no en text"];
    for code in [
        "fn f() { g(r#\"evidence.a\"#) }",
        "#[cfg(windows)]\nfn f() { vec![\"evidence.a\"] }",
        "#[cfg(any(test, feature = \"mock\"))]\nfn f() { \"evidence.a\" }",
        "#[cfg(not(test))]\nfn f() { \"evidence.a\" }",
        "#[cfg(test)]\nuse a::B;\nfn f() { \"evidence.a\" }",
        "#[cfg(test)]\nmod t { }\nfn f() { \"evidence.a\" }",
        "struct A { #[cfg(test)] b: u8 }\nfn f() { \"evidence.a\" }",
        "fn f<'a>() { ('\"', \"evidence.a\") }",
    ] {
        repo.assert_code(code, &missing);
    }
}

#[test]
fn files_are_found_through_mod() {
    let repo = Repo::new();
    let bad = "fn f() { \"evidence.a\" }";
    // Test files, whatever their names are.
    repo.write("crates/sk-one/src/helpers.rs", "mod deep;");
    repo.write("crates/sk-one/src/helpers/deep.rs", bad);
    repo.assert_code("#[cfg(test)]\npub(crate) mod helpers;", &[]);
    // The same files in the library.
    let missing = [
        "crates/sk-one/src/helpers/deep.rs:1: `evidence.a` has no ru text",
        "`evidence.a` has no en text",
    ];
    repo.assert_code("pub(crate) mod helpers;", &missing);
    // Used by the tests and by the library.
    repo.assert_code(
        "#[cfg(test)]\nmod helpers;\n#[cfg(not(test))]\nmod helpers;",
        &missing,
    );
    // The modules of a file with a `path` are next to it.
    repo.assert_code(
        "#[path = \"helpers.rs\"]\nmod other;",
        &[
            "crates/sk-one/src/helpers.rs: the file of `mod deep` is not found",
            "crates/sk-one/src/helpers/deep.rs: no `mod` leads to this file",
        ],
    );
    // Files that would be left out without a word.
    repo.assert_code(
        "mod gone;\nmod helpers;",
        &[
            "the file of `mod gone` is not found",
            missing[0],
            missing[1],
        ],
    );
    repo.assert_code(
        "",
        &[
            "src/helpers.rs: no `mod` leads",
            "helpers/deep.rs: no `mod` leads",
        ],
    );
}
