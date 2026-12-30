//! `THIRD_PARTY_LICENSES.html`: one page without scripts and without files from elsewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use anyhow::{ensure, Context, Result};

use super::checked_in::{CheckedIn, WEBVIEW2};
use super::Component;

/// Shown as in the program (SPEC-05 FR-05-10); the full text is in `THIRD_PARTY_NOTICES.md`.
const CREDIT: &str = "Game save data: Ludusavi Manifest (MIT, \
github.com/mtkennerly/ludusavi-manifest) / PCGamingWiki (CC BY-NC-SA 3.0)";
const DATA_LICENSE: &str = "https://creativecommons.org/licenses/by-nc-sa/3.0/";

/// Start of the sections, which [`check`] looks for.
const SECTIONS: [&str; 5] = [
    r#"<h2 id="game-data">"#,
    r#"<h2 id="native">"#,
    r#"<h2 id="crates">"#,
    r#"<h2 id="npm">"#,
    r#"<h2 id="texts">"#,
];
const END: &str = "</html>\n";

const HEAD: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<meta name="viewport" content="width=device-width">
<title>SaveKeeper: third-party licenses</title>
<style>
:root { color-scheme: light dark; }
body { font: 16px/1.5 "Segoe UI", sans-serif; max-width: 60rem; margin: 2rem auto; padding: 0 1rem; }
table { border-collapse: collapse; width: 100%; }
th, td { text-align: left; vertical-align: top; padding: .25rem .75rem .25rem 0; border-bottom: 1px solid #8886; overflow-wrap: anywhere; }
pre { white-space: pre-wrap; overflow-wrap: anywhere; font: 13px/1.45 Consolas, monospace; padding: 1rem; border: 1px solid #8886; }
</style>
</head>
<body>
<h1>Third-party licenses</h1>
<p>SaveKeeper itself is under the MIT License, see the file LICENSE. This page lists what else is inside savekeeper.exe and savekeeper-cli.exe: <a href="#game-data">game save data</a>, <a href="#native">native libraries</a>, <a href="#crates">Rust crates</a>, <a href="#npm">npm packages</a>, and the <a href="#texts">license texts</a>.</p>
"##;

/// The page. The order depends only on the names, so the same dependencies give the same file.
pub(super) fn render(
    checked: &CheckedIn,
    native: &[Component],
    crates: &[Component],
    packages: &[Component],
) -> Result<String> {
    ensure!(!crates.is_empty(), "no crates");
    ensure!(!packages.is_empty(), "no npm packages");
    let mut texts = Texts::default();
    let mut html = HEAD.to_owned();
    writeln!(html, "{}", inputs(checked))?;
    game_data(&mut html, checked, &mut texts)?;

    writeln!(html, "{}Native libraries</h2>", SECTIONS[1])?;
    table(&mut html, native, &mut texts)?;
    writeln!(html, "{}Rust crates</h2>", SECTIONS[2])?;
    let apache = crates
        .iter()
        .flat_map(|c| &c.texts)
        .find(|text| text.title == "Apache-2.0")
        .context("no text of Apache-2.0 for the Rust standard library")?;
    writeln!(
        html,
        "<p>Both programs also contain the Rust standard library: The Rust Project Developers, \
         Apache-2.0 OR MIT, used under <a href=\"#t{}\">Apache-2.0</a>. Its notices: {}.</p>",
        texts.number(&apache.body, &apache.title, "Rust standard library"),
        link("https://github.com/rust-lang/rust/blob/master/COPYRIGHT"),
    )?;
    table(&mut html, crates, &mut texts)?;
    writeln!(html, "{}npm packages</h2>", SECTIONS[3])?;
    table(&mut html, packages, &mut texts)?;

    writeln!(html, "{}License texts</h2>", SECTIONS[4])?;
    let mut list: Vec<_> = texts.0.into_iter().collect();
    list.sort_by_key(|(_, entry)| entry.number);
    for (body, entry) in list {
        let join = |names: BTreeSet<String>| escape(&Vec::from_iter(names).join(", "));
        writeln!(
            html,
            "<h3 id=\"t{0}\">{0}. {1}</h3>\n<p>{2}</p>\n<pre>{3}</pre>",
            entry.number,
            join(entry.titles),
            join(entry.users),
            escape(&body)
        )?;
    }
    html.push_str("</body>\n");
    html.push_str(END);
    Ok(html)
}

/// Whether `html` is a complete page of [`render`], made from the same files as `checked`, with
/// the credit for the game data (SPEC-14 §9) and the texts that no package has.
pub(super) fn check(html: &str, checked: &CheckedIn) -> Result<()> {
    let credit = escape(CREDIT);
    for part in SECTIONS.iter().chain([&credit.as_str(), &DATA_LICENSE]) {
        ensure!(html.contains(part), "the page has no `{part}`");
    }
    ensure!(html.ends_with(END), "the page has no end");
    ensure!(
        html.contains(&inputs(checked)),
        "the page is outdated: a lock file, a Cargo.toml, app/package.json, about.toml or a text in \
         third_party/ has changed"
    );
    let row = format!(">{WEBVIEW2} ");
    ensure!(html.contains(&row), "the page has no component {WEBVIEW2}");
    for (name, text) in [
        (WEBVIEW2, &checked.webview2),
        ("Ludusavi Manifest", &checked.ludusavi),
    ] {
        let text = format!("<pre>{}</pre>", escape(text));
        ensure!(
            html.contains(&text),
            "the page has no license text of {name}"
        );
    }
    Ok(())
}

/// What the page was made from, not visible.
fn inputs(checked: &CheckedIn) -> String {
    format!("<!-- inputs: {} -->", checked.inputs)
}

fn game_data(html: &mut String, checked: &CheckedIn, texts: &mut Texts) -> Result<()> {
    writeln!(
        html,
        "{}Game save data</h2>\n<p>{}</p>",
        SECTIONS[0],
        escape(CREDIT)
    )?;
    writeln!(
        html,
        "<ul>\n\
         <li>Ludusavi Manifest by Matthew T. Kennerly (mtkennerly): {}, \
         <a href=\"#t{}\">MIT License</a></li>\n\
         <li>Data of PCGamingWiki: {}, Creative Commons Attribution-NonCommercial-ShareAlike 3.0 \
         Unported: {}, legal code: {}</li>\n</ul>",
        link("https://github.com/mtkennerly/ludusavi-manifest"),
        texts.number(&checked.ludusavi, "MIT", "Ludusavi Manifest"),
        link("https://www.pcgamingwiki.com"),
        link(DATA_LICENSE),
        link("https://creativecommons.org/licenses/by-nc-sa/3.0/legalcode"),
    )?;
    html.push_str(
        "<p>The snapshot inside the programs is not modified, only compressed. It is a separate \
         resource and keeps its own license: ShareAlike applies to these data, not to the code \
         of SaveKeeper. SaveKeeper is distributed free of charge and non-commercially.</p>\n",
    );
    Ok(())
}

fn table(html: &mut String, components: &[Component], texts: &mut Texts) -> Result<()> {
    html.push_str(
        "<table>\n<tr><th>Name</th><th>License</th><th>Authors</th><th>Texts</th></tr>\n",
    );
    for item in components {
        let name = format!("{} {}", item.name, item.version);
        ensure!(!item.texts.is_empty(), "{name} has no license text");
        let mut links = Vec::new();
        for text in &item.texts {
            ensure!(
                !text.body.trim().is_empty(),
                "a license text of {name} is empty"
            );
            let number = texts.number(&text.body, &text.title, &name);
            links.push(format!("<a href=\"#t{number}\">{number}</a>"));
        }
        let note = if item.notes.is_empty() {
            String::new()
        } else {
            format!("<br>{}", escape(&item.notes.join(" ")))
        };
        writeln!(
            html,
            "<tr><td><a href=\"{}\">{}</a></td><td>{}{}</td><td>{}</td><td>{}</td></tr>",
            escape(&item.url),
            escape(&name),
            escape(&item.license),
            note,
            escape(&item.authors.join(", ")),
            links.join(", ")
        )?;
    }
    html.push_str("</table>\n");
    Ok(())
}

/// Equal texts are shown once.
#[derive(Default)]
struct Texts(BTreeMap<String, Entry>);

struct Entry {
    number: usize,
    titles: BTreeSet<String>,
    users: BTreeSet<String>,
}

impl Texts {
    fn number(&mut self, body: &str, title: &str, user: &str) -> usize {
        let next = self.0.len() + 1;
        let entry = self.0.entry(body.to_owned()).or_insert_with(|| Entry {
            number: next,
            titles: BTreeSet::new(),
            users: BTreeSet::new(),
        });
        entry.titles.insert(title.to_owned());
        entry.users.insert(user.to_owned());
        entry.number
    }
}

fn link(url: &str) -> String {
    let url = escape(url);
    format!("<a href=\"{url}\">{url}</a>")
}

/// For text and for attributes in quotes. HTML has no other control characters than these.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\n' | '\t' => out.push(c),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[path = "page_tests.rs"]
pub mod tests;
