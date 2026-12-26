//! `manifest.json` from the state of the session and `entries.jsonl` (SPEC-10 §4.4).
//!
//! The entries go from the journal right into the container, so their number does not
//! matter for the memory (NFR-10-02).

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::PathBuf;

use serde::de::IgnoredAny;
use sk_core::env::Environment;
use sk_core::model::{Finding, FindingId, Target};
use sk_core::privacy::MessageCleaner;
use sk_core::template::PathTemplate;
use uuid::Uuid;

use crate::archive_path::finding_dir;
use crate::files::{root_source, FilesError, FilesState, FindingOutcome, Lines, LockedFile};
use crate::{
    EntryKind, FindingStatus, ManifestEntry, ManifestError, ManifestFinding, ManifestTarget,
};

/// `errors[]` with clean messages.
pub(super) fn errors(state: &FilesState, env: &Environment) -> Vec<ManifestError> {
    let messages = MessageCleaner::new(env);
    let clean = |e: &ManifestError| ManifestError {
        message: messages.clean(&e.message),
        ..e.clone()
    };
    state.errors.iter().map(clean).collect()
}

/// `locked[]`.
pub(super) fn locked(state: &FilesState) -> Vec<crate::LockedEntry> {
    state.locked.iter().map(LockedFile::to_manifest).collect()
}

/// `findings[]`: the selected ones in the order of the report. One that the backup did
/// not reach is `failed`: nothing of it is saved.
pub(super) fn findings(
    findings: &[Finding],
    selection: &BTreeSet<FindingId>,
    state: &FilesState,
    env: &Environment,
) -> Vec<ManifestFinding> {
    findings
        .iter()
        .filter(|f| selection.contains(&f.id))
        .map(|f| finding(f, state, env))
        .collect()
}

fn finding(finding: &Finding, state: &FilesState, env: &Environment) -> ManifestFinding {
    let outcome = state.findings.get(&finding.id);
    let mut target = ManifestTarget::from(&finding.target);
    let mut is_files = false;
    // A template without a root token would be an absolute path of this machine.
    match (&mut target, &finding.target) {
        (ManifestTarget::FileSet { root, .. }, Target::FileSet { resolved, .. })
        | (ManifestTarget::File { path: root }, Target::File { resolved, .. }) => {
            *root = root_source(finding, resolved, env);
            is_files = true;
        }
        _ => {}
    }
    let registry = state.registry.get(&finding.id);
    ManifestFinding {
        id: finding.id.clone(),
        title: finding.title.clone(),
        category: finding.category,
        app: finding.app.clone(),
        target,
        sensitivity: finding.sensitivity,
        archive_dir: is_files.then(|| finding_dir(&finding.id)),
        archive_path: registry.map(|file| file.archive_path.clone()),
        size: registry.map(|file| file.size),
        blake3: registry.map(|file| file.blake3.clone()),
        stats: is_files.then(|| outcome.map_or(FindingOutcome::default().stats(), |o| o.stats())),
        status: outcome.map_or(FindingStatus::Failed, |o| o.status()),
    }
}

/// The JSON of `manifest`, whose `entries` are empty, with the entries of `journal`.
///
/// With `expected` the journal must hold exactly that, else [`FilesError::EntryLog`];
/// without, entries from the first damaged one on are left out.
pub(super) fn reader(
    manifest: &crate::BackupManifest,
    journal: File,
    expected: Option<&Lines>,
) -> Result<impl Read, FilesError> {
    let (head, tail) = around_entries(manifest).map_err(FilesError::Target)?;
    let entries = entries(journal, expected).map_err(FilesError::EntryLog)?;
    Ok(Cursor::new(head).chain(entries).chain(Cursor::new(tail)))
}

/// The JSON of `manifest` before and after the items of `entries`. The place is found
/// by a unique entry, so that the manifest keeps one definition.
fn around_entries(manifest: &crate::BackupManifest) -> io::Result<(String, String)> {
    let failed = || io::Error::other("the manifest cannot be serialized");
    let source = PathTemplate::parse("marker").map_err(io::Error::other)?;
    let target = Target::File {
        path: source.clone(),
        resolved: PathBuf::new(),
    };
    let marker = ManifestEntry {
        finding_id: FindingId::for_target(&target),
        kind: EntryKind::File,
        source,
        archive_path: Uuid::new_v4().to_string(),
        original_name: None,
        size: 0,
        mtime: None,
        ctime: None,
        attributes: Vec::new(),
        blake3: None,
        flags: Vec::new(),
        link_target: None,
    };
    let marker_json = serde_json::to_string(&marker)?;
    let mut with_marker = manifest.clone();
    with_marker.entries = vec![marker];
    let json = serde_json::to_string(&with_marker)?;
    let (head, tail) = json.split_once(&marker_json).ok_or_else(failed)?;
    Ok((head.to_owned(), tail.to_owned()))
}

/// The items of the JSON array `entries` from the journal.
fn entries(mut journal: File, expected: Option<&Lines>) -> io::Result<impl Read> {
    let lines = complete_lines(BufReader::with_capacity(1 << 16, &journal))?;
    let length = journal.metadata()?.len();
    if expected.is_some_and(|expected| *expected != lines || expected.bytes != length) {
        return Err(damaged());
    }
    journal.seek(SeekFrom::Start(0))?;
    let content = BufReader::with_capacity(1 << 16, journal.take(lines.bytes));
    Ok(JoinLines::new(content, &lines))
}

fn damaged() -> io::Error {
    io::Error::other("entries.jsonl is damaged")
}

/// The lines before the first one that is not a whole JSON value: a write to a full disk
/// may have left a part of a line.
fn complete_lines(mut journal: impl BufRead) -> io::Result<Lines> {
    let mut lines = Lines::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        journal.read_until(b'\n', &mut line)?;
        let whole = line.ends_with(b"\n") && serde_json::from_slice::<IgnoredAny>(&line).is_ok();
        if !whole {
            return Ok(lines);
        }
        lines.add(&line);
    }
}

/// JSON Lines as array items: every line end but the last becomes a comma. There is
/// none inside a line, because JSON escapes it. They are read after they were checked, so
/// at the end their hash is compared once more.
struct JoinLines<R> {
    lines: R,
    read: blake3::Hasher,
    expected: blake3::Hash,
    /// A line has ended; a comma goes before the next one.
    comma: bool,
}

impl<R: BufRead> JoinLines<R> {
    /// `lines` is what `checked` was made of.
    fn new(lines: R, checked: &Lines) -> Self {
        Self {
            lines,
            read: blake3::Hasher::new(),
            expected: checked.hash(),
            comma: false,
        }
    }

    /// Goes over the next `n` bytes.
    fn consume(&mut self, n: usize) -> io::Result<()> {
        self.read.update(&self.lines.fill_buf()?[..n]);
        self.lines.consume(n);
        Ok(())
    }
}

impl<R: BufRead> Read for JoinLines<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut written = 0;
        while written < buf.len() {
            let input = self.lines.fill_buf()?;
            let Some(first) = input.first() else {
                if self.read.finalize() != self.expected {
                    return Err(damaged());
                }
                break;
            };
            if *first == b'\n' {
                self.comma = true;
                self.consume(1)?;
                continue;
            }
            if self.comma {
                self.comma = false;
                buf[written] = b',';
                written += 1;
                continue;
            }
            let line = input.iter().position(|b| *b == b'\n');
            let n = line.unwrap_or(input.len()).min(buf.len() - written);
            buf[written..written + n].copy_from_slice(&input[..n]);
            written += n;
            self.consume(n)?;
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(text: &str, buffer: usize, step: usize) -> String {
        let complete = complete_lines(text.as_bytes()).unwrap();
        let lines = BufReader::with_capacity(buffer, text.as_bytes().take(complete.bytes));
        let mut reader = JoinLines::new(lines, &complete);
        let mut out = Vec::new();
        let mut buf = vec![0; step];
        loop {
            match reader.read(&mut buf).unwrap() {
                0 => return String::from_utf8(out).unwrap(),
                n => out.extend(&buf[..n]),
            }
        }
    }

    #[test]
    fn lines_become_array_items() {
        for buffer in [1, 2, 3, 100] {
            for step in [1, 2, 5, 100] {
                assert_eq!(joined("", buffer, step), "");
                assert_eq!(joined("[1]\n", buffer, step), "[1]");
                assert_eq!(joined("[1]\n[22]\n{}\n", buffer, step), "[1],[22],{}");
                // Without the line that was not written to the end.
                assert_eq!(joined("[1]\n[22]\n[3", buffer, step), "[1],[22]");
                assert_eq!(joined("[3", buffer, step), "");
                // A hole, as after a truncation and another append.
                assert_eq!(joined("[1]\n[2\0\0\n[3]\n", buffer, step), "[1]");
            }
        }
        // The lines change after they were checked.
        let checked = complete_lines(&b"[1]\n[2]\n"[..]).unwrap();
        let mut reader = JoinLines::new(&b"[1]\n[3]\n"[..], &checked);
        reader.read_to_end(&mut Vec::new()).unwrap_err();

        let long = "x".repeat(10_000);
        assert_eq!(joined(&format!("1\n{long}"), 100, 100), "1");
    }
}
