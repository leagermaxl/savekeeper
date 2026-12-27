//! Files that other programs hold, and what the user says about them (SPEC-11 §4.14).

use serde::Serialize;
use sk_backup::{LockedEntry, LockedProcess, RetryOutcome};
use specta::Type;
use tokio::sync::oneshot;

/// A program that holds files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct LockedAppDto {
    /// `None` if nobody knows which one it is.
    pub name: Option<String>,
    /// Its files as templates. A file that two programs hold is here twice.
    pub files: Vec<String>,
}

/// What came of «Try again».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct LockedRetryDto {
    /// Files that are saved now.
    pub saved: u64,
    /// Files that are not locked any more, but could not be read either.
    pub failed: u64,
}

impl From<RetryOutcome> for LockedRetryDto {
    fn from(outcome: RetryOutcome) -> Self {
        Self {
            saved: outcome.saved,
            failed: outcome.failed,
        }
    }
}

/// What to do about the locked files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The user has closed the programs.
    Retry,
    /// The backup ends without these files.
    Finish,
}

/// A backup that waits for the answer.
pub(super) struct Waiting {
    pub apps: Vec<LockedAppDto>,
    pub answer: oneshot::Sender<Answer>,
}

/// The files by program, in the order of the first files; the unknown program comes last.
pub(super) fn by_app(locked: &[LockedEntry]) -> Vec<LockedAppDto> {
    let mut apps: Vec<LockedAppDto> = Vec::new();
    for entry in locked {
        let mut names: Vec<_> = entry.processes.iter().filter_map(name).collect();
        // Many processes of one program.
        names.sort_unstable();
        names.dedup();
        let names: Vec<_> = if names.is_empty() {
            vec![None]
        } else {
            names.into_iter().map(Some).collect()
        };
        for name in names {
            let file = entry.source.as_str().to_owned();
            match apps.iter_mut().find(|app| app.name.as_deref() == name) {
                Some(app) => app.files.push(file),
                None => apps.push(LockedAppDto {
                    name: name.map(str::to_owned),
                    files: vec![file],
                }),
            }
        }
    }
    apps.sort_by_key(|app| app.name.is_none());
    apps
}

/// What the user calls the program, or at least its file.
fn name(process: &LockedProcess) -> Option<&str> {
    [&process.app_name, &process.name]
        .into_iter()
        .map(|name| name.trim())
        .find(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use sk_core::model::Target;
    use sk_core::{model::FindingId, template::PathTemplate};

    use super::*;

    fn locked(path: &str, processes: &[(&str, &str)]) -> LockedEntry {
        let source = PathTemplate::parse(path).unwrap();
        LockedEntry {
            finding_id: FindingId::for_target(&Target::File {
                path: source.clone(),
                resolved: Default::default(),
            }),
            source,
            processes: processes
                .iter()
                .zip(1..)
                .map(|((app_name, name), pid)| LockedProcess {
                    name: (*name).to_owned(),
                    pid,
                    app_name: (*app_name).to_owned(),
                })
                .collect(),
        }
    }

    #[test]
    fn files_are_grouped_by_program() {
        let chrome = ("Google Chrome", "chrome.exe");
        let files = [
            locked(r"{HOME}\a", &[]),
            locked(r"{HOME}\b", &[chrome, chrome]),
            locked(r"{HOME}\c", &[("", "obs64.exe"), chrome]),
            locked(r"{HOME}\d", &[(" ", "")]),
        ];
        let app = |name: Option<&str>, files: &[&str]| LockedAppDto {
            name: name.map(str::to_owned),
            files: files.iter().map(|file| (*file).to_owned()).collect(),
        };
        assert_eq!(
            by_app(&files),
            [
                app(Some("Google Chrome"), &[r"{HOME}\b", r"{HOME}\c"]),
                app(Some("obs64.exe"), &[r"{HOME}\c"]),
                app(None, &[r"{HOME}\a", r"{HOME}\d"]),
            ]
        );
        assert_eq!(by_app(&[]), []);
    }
}
