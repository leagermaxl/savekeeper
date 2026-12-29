//! Which programs of a backup are here, and which ones winget does not know.

use std::collections::BTreeSet;

use serde_json::json;
use sk_core::env::Environment;

use crate::exporters::programs::winget_ids::WingetIndex;

/// Longest `programs.csv` that is looked into, in programs.
const MAX_PROGRAMS: usize = 20_000;

/// A program of `programs.csv` (SPEC-06 §4.3).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ListedProgram {
    /// `DisplayName`.
    pub name: String,
    /// Publisher.
    pub publisher: Option<String>,
    /// Version.
    pub version: Option<String>,
    /// Whether `winget.json` of the same backup has it; `None` if there was no such file.
    pub in_winget: Option<bool>,
}

/// The packages among `ids` that match a program in `env.installed_programs`
/// ([`enrich`](crate::enrich)).
///
/// This is a guess by the names, the same as in the column `in_winget`, but it starts nothing.
/// Packages of the Microsoft Store have no names in their identifiers and are never found.
/// [`Winget::installed`](crate::Winget::installed) knows better.
pub fn installed_packages<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    env: &Environment,
) -> BTreeSet<String> {
    let packages: Vec<_> = ids
        .into_iter()
        .map(|id| json!({ "PackageIdentifier": id }))
        .collect();
    let list = json!({ "Sources": [{ "Packages": packages }] });
    let index = WingetIndex::from_json(&list).unwrap_or_default();
    let programs = env.installed_programs.iter();
    programs
        .filter_map(|program| index.find(&program.name).map(str::to_owned))
        .collect()
}

/// Reads `programs.csv` of a backup. Lines without a name are left out, unknown columns are
/// ignored; `None` if the header has no column `name`.
pub fn program_list(csv: &str) -> Option<Vec<ListedProgram>> {
    let mut rows = Rows(csv.strip_prefix('\u{feff}').unwrap_or(csv));
    let header = rows.next().unwrap_or_default();
    let column = |name: &str| header.iter().position(|field| field == name);
    let name = column("name")?;
    let (publisher, version) = (column("publisher"), column("version"));
    let in_winget = column("in_winget");
    let programs = rows.filter_map(|row| {
        let field = |at: Option<usize>| {
            let text = row.get(at?)?.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        Some(ListedProgram {
            name: field(Some(name))?,
            publisher: field(publisher),
            version: field(version),
            in_winget: field(in_winget).map(|text| text == "yes"),
        })
    });
    Some(programs.take(MAX_PROGRAMS).collect())
}

/// Rows of RFC 4180.
struct Rows<'a>(&'a str);

impl Iterator for Rows<'_> {
    type Item = Vec<String>;

    fn next(&mut self) -> Option<Vec<String>> {
        if self.0.is_empty() {
            return None;
        }
        let mut row = Vec::new();
        loop {
            let mut field = String::new();
            if let Some(quoted) = self.0.strip_prefix('"') {
                self.0 = quoted;
                loop {
                    let Some((text, rest)) = self.0.split_once('"') else {
                        field.push_str(self.0);
                        self.0 = "";
                        break;
                    };
                    field.push_str(text);
                    self.0 = rest;
                    match rest.strip_prefix('"') {
                        Some(rest) => {
                            field.push('"');
                            self.0 = rest;
                        }
                        None => break,
                    }
                }
            }
            let end = self.0.find([',', '\r', '\n']).unwrap_or(self.0.len());
            field.push_str(&self.0[..end]);
            self.0 = &self.0[end..];
            row.push(field);
            if let Some(rest) = self.0.strip_prefix(',') {
                self.0 = rest;
                continue;
            }
            let rest = self.0.strip_prefix('\r').unwrap_or(self.0);
            self.0 = rest.strip_prefix('\n').unwrap_or(rest);
            return Some(row);
        }
    }
}

#[cfg(test)]
mod tests {
    use sk_core::env::{InstalledProgram, ProgramSource};

    use super::*;

    fn installed(name: &str) -> InstalledProgram {
        InstalledProgram {
            name: name.to_owned(),
            publisher: None,
            version: None,
            install_location: None,
            install_date: None,
            estimated_size_kb: None,
            source: ProgramSource::Hklm,
            uninstall_key: name.to_owned(),
        }
    }

    #[test]
    fn reads_a_list() {
        let csv = "\u{feff}name,publisher,version,extra,in_winget,winget_id\r\n\
            Git,The Git Team,2.4,,yes,Git.Git\r\n\
            \"A, \"\"B\"\"\r\nC\",,,x,no,\r\n\
            ,nobody,1,,no,\r\n\
            Short\r\n\
            Last,,,,,";
        let programs: Vec<_> = program_list(csv)
            .unwrap()
            .into_iter()
            .map(|p| (p.name, p.publisher, p.version, p.in_winget))
            .collect();
        let s = |text: &str| Some(text.to_owned());
        assert_eq!(
            programs,
            [
                ("Git".to_owned(), s("The Git Team"), s("2.4"), Some(true)),
                ("A, \"B\"\r\nC".to_owned(), None, None, Some(false)),
                ("Short".to_owned(), None, None, None),
                ("Last".to_owned(), None, None, None),
            ]
        );
    }

    #[test]
    fn other_files_have_no_programs() {
        for csv in ["", "\r\n", "a,b\r\n1,2", "\""] {
            assert_eq!(program_list(csv), None, "{csv:?}");
        }
        for csv in ["name", "\"name", "name\r\n\r\n,"] {
            assert_eq!(program_list(csv), Some(Vec::new()), "{csv:?}");
        }
    }

    /// What the exporter writes is read back.
    #[tokio::test]
    async fn reads_what_the_exporter_writes() {
        use crate::exporters::test_util::{run_export, temp_dir};
        let dir = temp_dir();
        let mut env = Environment::fake(dir.path());
        env.installed_programs = vec![installed("Game, \"Deluxe\""), installed("Git 2.4")];
        let folder = dir.path().join("system").join("programs");
        std::fs::create_dir_all(dir.path().join("system").join("winget")).unwrap();
        std::fs::write(
            dir.path().join("system/winget/winget.json"),
            json!({ "Sources": [{ "Packages": [{ "PackageIdentifier": "Git.Git" }] }] })
                .to_string(),
        )
        .unwrap();
        let exporter = crate::exporter("programs").unwrap();
        run_export(exporter.as_ref(), &env, &folder, &Default::default())
            .await
            .unwrap();
        let csv = std::fs::read_to_string(folder.join("programs.csv")).unwrap();
        let programs = program_list(&csv).unwrap();
        let programs: Vec<_> = programs.iter().map(|p| (&*p.name, p.in_winget)).collect();
        assert_eq!(
            programs,
            [("Game, \"Deluxe\"", Some(false)), ("Git 2.4", Some(true))]
        );
    }

    #[test]
    fn finds_installed_packages() {
        let mut env = Environment::fake(std::path::Path::new("root"));
        env.installed_programs = vec![installed("7-Zip 23.01 (x64)"), installed("Other")];
        let found = installed_packages(["Git.Git", "7zip.7zip", "9N0DX20HK701"], &env);
        assert_eq!(found, ["7zip.7zip".to_owned()].into());
        assert!(installed_packages([], &env).is_empty());
    }
}
