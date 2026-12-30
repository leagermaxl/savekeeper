use std::fs;
use std::path::Path;

use super::super::{checked_in, Text};
use super::*;

fn component(name: &str, texts: &[(&str, &str)]) -> Component {
    Component {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        license: "MIT".to_owned(),
        url: format!("https://example.com/{name}"),
        authors: Vec::new(),
        texts: texts
            .iter()
            .map(|(title, body)| Text {
                title: (*title).to_owned(),
                body: (*body).to_owned(),
            })
            .collect(),
        notes: Vec::new(),
    }
}

/// [`render`] with stand-ins for the checked-in texts.
fn page(crates: &[Component], packages: &[Component]) -> Result<String> {
    let dir = tempfile::tempdir().unwrap();
    let texts = checked_in::tests::sample(dir.path());
    let native = [texts.webview2(&[], &mut Vec::new())];
    render(&texts, &native, crates, packages)
}

/// A small complete page, also for the tests of `dist --pack`.
pub fn sample(texts: &CheckedIn) -> String {
    let crates = [
        component("a", &[("Apache-2.0", "apache text")]),
        component("b", &[("MIT", "mit text")]),
    ];
    let native = [texts.webview2(&[], &mut Vec::new())];
    let packages = [component("c", &[("LICENSE", "mit text")])];
    render(texts, &native, &crates, &packages).unwrap()
}

fn sample_with_texts() -> (String, CheckedIn) {
    let dir = tempfile::tempdir().unwrap();
    let texts = checked_in::tests::sample(dir.path());
    (sample(&texts), texts)
}

#[test]
fn the_page_has_all_components_and_equal_texts_once() {
    let (html, texts) = sample_with_texts();
    check(&html, &texts).unwrap();
    for name in ["a 1.0.0", "b 1.0.0", "c 1.0.0"] {
        assert!(html.contains(&format!("\">{name}</a>")), "{name}");
    }
    assert!(
        html.contains("<h3 id=\"t3\">3. Apache-2.0</h3>\n<p>Rust standard library, a 1.0.0</p>")
    );
    assert!(html.contains("<h3 id=\"t4\">4. LICENSE, MIT</h3>\n<p>b 1.0.0, c 1.0.0</p>"));
    assert_eq!(html.matches("mit text").count(), 1);
    assert_eq!(html, sample(&texts));
    assert!(html.contains(">Microsoft WebView2 Loader 1.0.3800.47</a>"));
    assert!(html.contains("<pre>STAND-IN &lt;webview2&gt;\n"));
}

#[test]
fn inserted_text_cannot_be_markup() {
    let evil = "<script src=\"x\">'&\u{c}";
    let mut item = component(evil, &[("Apache-2.0", evil)]);
    item.license = evil.to_owned();
    item.url = "https://x/\" onclick=\"y".to_owned();
    item.authors = vec!["A <a@b.c>".to_owned()];
    item.notes = vec![evil.to_owned()];
    let html = page(&[item.clone()], &[item]).unwrap();
    assert!(!html.contains("<script"));
    assert!(!html.contains("\" onclick"));
    assert!(!html.contains('\u{c}'));
    assert!(html.contains("A &lt;a@b.c&gt;"));
    assert!(html.contains("&lt;script src=&quot;x&quot;&gt;&#39;&amp; "));
}

#[test]
fn the_page_works_without_network() {
    let (html, _) = sample_with_texts();
    for part in [
        "<script", "<link", "<img", "<iframe", " src=", "@import", "url(",
    ] {
        assert!(!html.contains(part), "{part}");
    }
    assert!(html.contains("default-src 'none'"));
}

#[test]
fn a_component_without_text_is_an_error() {
    let good = component("a", &[("Apache-2.0", "text")]);
    let one = [good.clone()];
    for texts in [&[][..], &[("MIT", " \n")][..]] {
        let bad = component("b", texts);
        page(&[good.clone(), bad.clone()], &one).unwrap_err();
        page(&one, &[bad]).unwrap_err();
    }
    page(&one, &[]).unwrap_err();
    page(&[], &one).unwrap_err();
}

#[test]
fn an_incomplete_page_is_refused() {
    let (html, texts) = sample_with_texts();
    let parts = [
        CREDIT,
        DATA_LICENSE,
        "STAND-IN &lt;webview2&gt;",
        "STAND-IN &lt;ludusavi&gt;",
        "Microsoft WebView2 Loader",
    ];
    for part in parts.iter().chain(&SECTIONS) {
        check(&html.replace(part, ""), &texts).unwrap_err();
    }
    check(&html[..html.len() - 9], &texts).unwrap_err();
    check("", &texts).unwrap_err();
}

#[test]
fn an_outdated_page_is_refused() {
    let (html, mut texts) = sample_with_texts();
    texts.inputs = "other".to_owned();
    let error = check(&html, &texts).unwrap_err().to_string();
    assert!(error.contains("outdated"), "{error}");
}

#[test]
fn the_credit_is_that_of_the_notices() {
    let notices = Path::new(env!("CARGO_MANIFEST_DIR")).join("../THIRD_PARTY_NOTICES.md");
    let notices = fs::read_to_string(notices).unwrap();
    assert!(notices.contains(CREDIT));
    assert!(notices.contains(DATA_LICENSE));
    assert!(notices.contains("**not modified**"));
}
