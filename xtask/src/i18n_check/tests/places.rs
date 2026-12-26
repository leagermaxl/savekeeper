//! Keys found by the places they get to, and values that cannot be followed.

use super::*;

/// The first segment has no file of texts, so only the place shows that it is a key.
#[test]
fn a_key_of_a_new_area() {
    let repo = Repo::new();
    let missing = [
        "`backup.broken` has no ru text",
        "`backup.broken` has no en text",
        "`backup.broken` is a message without a kind",
    ];
    for code in [
        r#"fn f() { issue("engine", "backup.broken") }"#,
        r#"fn f() { let key = if x == "a.b" { "backup.broken" } else { K }; issue("r", key) }"#,
        r#"fn f() { let k = "backup.broken"; let key = k.to_owned(); ScanIssue { message_key: key } }"#,
        r#"fn f() { let (key, n) = match e { A => ("backup.broken", 1) }; issue("r", key) }"#,
        r#"fn f() { let message_key = "backup.broken".to_owned(); ScanIssue { message_key, a } }"#,
        r#"fn f() { i.message_key = "backup.broken".to_owned(); }"#,
        r#"fn k(e: &E) -> &'static str { "backup.broken" } fn f() { issue("r", k(&e)) }"#,
        r#"fn warn(key: &str) { v.push(issue("r", key)) } fn f() { warn("backup.broken") }"#,
        r#"fn f() { let warn = |a, key| issue(a, key); warn(1, "backup.broken") }"#,
        r#"fn g(e: E, key: &str) { let k = match e { A => key }; issue("", k) } fn f() { g(e, "backup.broken") }"#,
        r#"impl ScanIssue { fn f() -> Self { Self { message_key: "backup.broken".into() } } }"#,
    ] {
        repo.assert_code(&format!("{code}{MAKERS}"), &missing);
    }
}

/// The search does not follow everything, but says so.
#[test]
fn a_place_whose_key_is_not_found() {
    let repo = Repo::new();
    for (code, value) in [
        (r#"fn f() { issue("r", v.key) }"#, "v.key"),
        (r#"fn f() { issue("r", "broken") }"#, "\"broken\""),
        (r#"fn f() { issue("r", other(1)) }"#, "other(1)"),
        (r#"fn f() { v.map(|key| issue("r", key)) }"#, "key"),
        (r#"fn f() { i.message_key = key; }"#, "key"),
        (
            r#"fn f(message_key: E) { ScanIssue { message_key, a } }"#,
            "message_key",
        ),
    ] {
        let expected = format!("the key of the message is not found from `{value}`");
        repo.assert_code(&format!("{code}{MAKERS}"), &[&expected]);
    }
}

/// Otherwise a call the search does not understand would hide its keys.
#[test]
fn a_function_with_a_key_without_calls() {
    let repo = Repo::new();
    let code = "fn issue(key: &str) -> ScanIssue { ScanIssue { message_key: key.into() } }";
    repo.assert_code(code, &["lib.rs:2: no call of `issue` is found"]);
}

/// Every key with a kind, renamed so that only its place shows what it is, is still found.
#[test]
fn known_keys_are_found_by_their_places() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut all = Vec::new();
    for src in crates(&root).unwrap() {
        all.extend(modules::sources(&root, &src).unwrap().0);
    }
    all.retain(|source| source.path != root.join(JOURNAL));
    let renamed = |key: &str| format!("new_area.{}", key.replace('.', "_"));
    for source in &mut all {
        for token in &mut source.tokens {
            if let lexer::Tok::Str(text) = &mut token.tok {
                if KNOWN_KEYS.contains(&text.as_str()) {
                    *text = renamed(text);
                }
            }
        }
    }
    let keys = keys::find(&root, &all, &BTreeSet::new(), &mut Vec::new());
    let missed: Vec<_> = KNOWN_KEYS
        .iter()
        .filter(|key| !keys.get(&renamed(key)).is_some_and(|found| found.issue))
        .collect();
    assert!(missed.is_empty(), "{} missed: {missed:?}", missed.len());
}

#[test]
fn a_key_made_at_run_time() {
    let repo = Repo::new();
    for (code, part) in [
        (
            r#"fn f() { g(format!("issue.one.{what}")) }"#,
            "issue.one.{what}",
        ),
        (r#"const P: &str = "evidence.";"#, "evidence."),
        // The entry of BUILT is for another file.
        (r#"fn f() { format!("error.{code}") }"#, "error.{code}"),
        (r#"fn f() { concat!("issue.", "one") }"#, "issue."),
        (
            r#"fn f() { ScanIssue { message_key: format!("{area}.{what}") } }"#,
            "{area}.{what}",
        ),
        (
            r#"fn f() { i.message_key = format!("{area}.bad"); }"#,
            "{area}.bad",
        ),
    ] {
        repo.assert_code(code, &[&format!("made at run time from `{part}`")]);
    }
}

/// Functions of one name in different types are different.
#[test]
fn a_constructor_with_a_key() {
    let repo = Repo::new();
    let detail = "impl Detail { fn new(message_key: &str) -> Self { Self { message_key } }\n\
                  fn a() { Self::new(\"issue.one.bad\") } }\n\
                  impl State { fn new(env: Env) -> Self { State }\n fn b() { Self::new(env) } }\n\
                  fn new(x: &str) {}\n";
    for code in [
        "fn f() { State::new(env); Arc::new(state); Vec::<u8>::new(x); m::new(x); new(x) }",
        "fn f() { m::State::new(env); State::<A, B>::new(env) }",
    ] {
        repo.assert_code(&format!("{detail}{code}"), &[]);
    }
    let missing = [
        "`backup.broken` has no ru text",
        "`backup.broken` has no en text",
        "`backup.broken` is a message without a kind",
    ];
    let no_kind = [missing[0], missing[1], "`backup.broken` has no kind"];
    for code in [
        r#"fn f() { Detail::new("backup.broken") }"#,
        r#"fn f() { m::Detail::new("backup.broken") }"#,
        r#"fn f() { Detail::<A, B>::new("backup.broken") }"#,
        r#"use m::Detail as D; fn f() { D::new("backup.broken") }"#,
        r#"type D = m::Detail<u8>; fn f() { D::new("backup.broken") }"#,
        r#"fn f() { <Detail as Make>::new("backup.broken") }"#,
        r#"fn f<T: Make>() { T::new("backup.broken") }"#,
        r#"impl Detail { fn f() { Self::new("backup.broken") } }"#,
    ] {
        repo.assert_code(&format!("{detail}{code}"), &no_kind);
    }
    for code in [
        r#"use m::issue as make; fn f() { make("r", "backup.broken") }"#,
        r#"fn f() { crate::m::issue("r", "backup.broken") }"#,
        r#"fn f() { Partial::add(&mut p, a, "backup.broken") }"#,
        r#"impl Partial { fn f(&mut self) { self.add(a, "backup.broken") } }"#,
        r#"fn f() { ScanIssue { path, ..issue("r", "backup.broken") } }"#,
        r#"fn f() { self.p.add(a, "backup.broken") }"#,
        r#"trait T { fn t(&self, key: &str) { issue("", key) } } fn f() { X::t(&x, "backup.broken") }"#,
    ] {
        repo.assert_code(&format!("{code}{MAKERS}"), &missing);
    }
}

/// The key is checked where the first message is made.
#[test]
fn a_key_copied_from_another_message() {
    let repo = Repo::new();
    for code in [
        "fn f() { Dto { message_key: issue.message_key.clone(), a } }",
        "fn f() { ScanIssue { message_key: issue.message_key.clone(), ..issue.clone() } }",
        "fn f() { let ScanIssue { message_key, .. } = i; Dto { message_key } }",
        "fn f() { let ScanIssue { message_key: key, .. } = i; Dto { message_key: key } }",
        "fn f() { issue(\"r\", &other.message_key) }",
    ] {
        repo.assert_code(&format!("{code}{MAKERS}"), &[]);
    }
}

/// A variable that is hidden or out of scope is not taken for the one that is used.
#[test]
fn variables_of_one_name() {
    let repo = Repo::new();
    for code in [
        "fn f(key: &str) { v.map(|key| issue(\"r\", key)) } fn g() { f(\"x.y\") }",
        "fn f(key: &str) { if let Some(key) = a { issue(\"r\", key) } }",
        "fn f(key: &str) { for key in a { issue(\"r\", key) } }",
        "fn f(key: &str) { match a { B => {} Some(key) => issue(\"r\", key), } }",
        "fn f() { let mut key = \"issue.one.bad\"; if a { key = b; } issue(\"r\", key) }",
        "fn f() { { let key = \"issue.one.bad\"; } issue(\"r\", key) }",
    ] {
        repo.assert_code(&format!("{code}{MAKERS}"), &["is not found from `key`"]);
    }
    for code in [
        "fn f() { let key = \"issue.one.bad\"; { let key = 1; } issue(\"r\", key) }",
        "fn f() { let key = \"issue.one.bad\"; if let Some(key) = a {} issue(\"r\", key) }",
        "fn f() { let key = \"issue.one.bad\"; if a | key { v.map(|a| issue(\"r\", key)) } }",
    ] {
        repo.assert_code(&format!("{code}{MAKERS}"), &[]);
    }
}
