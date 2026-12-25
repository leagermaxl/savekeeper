//! Names of the backup and of the files next to it while it is written (FR-10-07,
//! FR-10-14, SPEC-10 §4.3, §5).

use std::path::{Path, PathBuf};

use sk_core::config::BackupFormat;
use sk_core::path::to_extended;
use time::OffsetDateTime;

use crate::archive_path::escape_name;

/// Suffix of everything unfinished.
const PARTIAL: &str = ".partial";

/// Extension of an encrypted backup, after `.zip`.
const ENCRYPTED: &str = ".age";

/// Extension of the temporary folder before [`PARTIAL`]; `tmp-2`, … if it is taken.
const TEMP: &str = "tmp";

/// Name of a backup without extension (FR-10-14): `SaveKeeper-<MACHINE>-<YYYYMMDD-HHMM>`
/// for the time `at`, as it reads in its own offset. Characters that are invalid in
/// file names become `_`.
pub fn default_backup_name(machine_name: &str, at: OffsetDateTime) -> String {
    let (date, time) = (at.date(), at.time());
    valid_name(&format!(
        "SaveKeeper-{machine_name}-{:04}{:02}{:02}-{:02}{:02}",
        date.year(),
        u8::from(date.month()),
        date.day(),
        time.hour(),
        time.minute()
    ))
}

/// `name` as one valid file name: it cannot lead out of the target folder.
fn valid_name(name: &str) -> String {
    let invalid = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    let mut valid: String = name
        .trim()
        .chars()
        .map(|c| if invalid(c) { '_' } else { c })
        .collect();
    if valid.ends_with('.') {
        valid.pop();
        valid.push('_');
    }
    // What is left are names of devices: `CON`, `aux.old`.
    if escape_name(&valid) != valid {
        valid.insert(0, '_');
    }
    valid
}

/// Names of one backup in the target folder. The number 1 has no suffix, the others
/// are `<name> (2)`, `<name> (3)`, …
#[derive(Debug, Clone)]
pub(super) struct Names {
    /// Absolute target folder.
    pub parent: PathBuf,
    name: String,
    format: BackupFormat,
    /// The finished backup is `<name>.zip.age`, with `<name>.README.txt` next to it.
    encrypted: bool,
}

impl Names {
    /// Names for the target `name` in `parent`; an empty name becomes the default one.
    pub fn new(parent: &Path, name: &str, format: BackupFormat, machine_name: &str) -> Self {
        let name = if name.trim().is_empty() {
            let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
            default_backup_name(machine_name, now)
        } else {
            valid_name(name)
        };
        Self {
            parent: std::path::absolute(parent).unwrap_or_else(|_| parent.to_path_buf()),
            name,
            format,
            encrypted: false,
        }
    }

    /// The same names for an encrypted `zip` (FR-10-10).
    pub fn encrypted(mut self, encrypted: bool) -> Self {
        self.encrypted = encrypted;
        self
    }

    /// See [`Self::encrypted`].
    pub fn is_encrypted(&self) -> bool {
        self.encrypted
    }

    /// The name with its number, without extension.
    pub fn numbered(&self, number: u32) -> String {
        match number {
            0 | 1 => self.name.clone(),
            n => format!("{} ({n})", self.name),
        }
    }

    fn file_name(&self, number: u32) -> String {
        let extension = match self.format {
            BackupFormat::Zip => ".zip",
            BackupFormat::Dir => "",
        };
        format!("{}{extension}", self.numbered(number))
    }

    /// The finished backup.
    pub fn output(&self, number: u32) -> PathBuf {
        let extension = if self.encrypted { ENCRYPTED } else { "" };
        self.parent
            .join(format!("{}{extension}", self.file_name(number)))
    }

    /// The encrypted backup while it is written, next to [`Self::partial`].
    pub fn encrypted_partial(&self, number: u32) -> PathBuf {
        self.parent
            .join(format!("{}{ENCRYPTED}{PARTIAL}", self.file_name(number)))
    }

    /// The text next to an encrypted backup that tells how to open it.
    pub fn instructions(&self, number: u32) -> PathBuf {
        self.parent
            .join(format!("{}.README.txt", self.numbered(number)))
    }

    /// The backup while it is written; never encrypted.
    pub fn partial(&self, number: u32) -> PathBuf {
        self.parent
            .join(format!("{}{PARTIAL}", self.file_name(number)))
    }

    /// The journal of the entries (`entries.jsonl`).
    pub fn journal(&self, number: u32) -> PathBuf {
        let partial = self.partial(number);
        match self.format {
            BackupFormat::Dir => partial.join("entries.jsonl"),
            BackupFormat::Zip => self
                .parent
                .join(format!("{}{PARTIAL}.entries.jsonl", self.file_name(number))),
        }
    }

    /// Whether nothing has the names with this number: neither a backup nor what an
    /// interrupted run left.
    pub fn are_free(&self, number: u32) -> bool {
        let mut paths = vec![
            self.output(number),
            self.partial(number),
            self.journal(number),
        ];
        if self.encrypted {
            paths.extend([self.encrypted_partial(number), self.instructions(number)]);
        }
        !paths.iter().any(|path| exists(path))
    }
}

/// Whether there is anything at `path`, also a broken link.
pub(super) fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(to_extended(path)).is_ok()
}

/// `<base>.tmp.partial`, `<base>.tmp-2.partial`, …: names of the temporary folder.
pub(super) fn temp_name(base: &str, number: u32) -> String {
    match number {
        0 | 1 => format!("{base}.{TEMP}{PARTIAL}"),
        n => format!("{base}.{TEMP}-{n}{PARTIAL}"),
    }
}

/// Whether `name` is one of [`temp_name`].
pub(crate) fn is_temp_name(name: &str) -> bool {
    let name = name.to_lowercase();
    let extension = name
        .strip_suffix(PARTIAL)
        .and_then(|stem| stem.rsplit_once('.'))
        .map(|(_, extension)| extension);
    extension
        .and_then(|e| e.strip_prefix(TEMP))
        .is_some_and(|rest| {
            rest.is_empty()
                || rest
                    .strip_prefix('-')
                    .is_some_and(|n| n.parse::<u32>().is_ok())
        })
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn default_name() {
        let at = datetime!(2026-09-08 04:05:59 +3);
        assert_eq!(
            default_backup_name("DESKTOP-01", at),
            "SaveKeeper-DESKTOP-01-20260908-0405"
        );
        assert_eq!(
            default_backup_name(r"a/b:c", at),
            "SaveKeeper-a_b_c-20260908-0405"
        );
    }

    #[test]
    fn names_stay_in_the_target_folder() {
        for (name, valid) in [
            (r"..\..\evil", ".._.._evil"),
            ("C:x", "C_x"),
            ("..", "._"),
            ("a.", "a_"),
            (" a ", "a"),
            ("CON", "_CON"),
            ("aux.old", "_aux.old"),
            ("Бэкап 1", "Бэкап 1"),
        ] {
            assert_eq!(valid_name(name), valid, "{name:?}");
        }
    }

    #[test]
    fn numbers_and_extensions() {
        let names = |format| Names::new(Path::new("/x"), "a", format, "PC");
        let file = |path: PathBuf| path.file_name().map(|n| n.to_string_lossy().into_owned());
        let zip = names(BackupFormat::Zip);
        assert_eq!(file(zip.output(1)).as_deref(), Some("a.zip"));
        assert_eq!(file(zip.output(2)).as_deref(), Some("a (2).zip"));
        assert_eq!(file(zip.partial(2)).as_deref(), Some("a (2).zip.partial"));
        assert_eq!(
            file(zip.journal(1)).as_deref(),
            Some("a.zip.partial.entries.jsonl")
        );
        let age = names(BackupFormat::Zip).encrypted(true);
        for (path, name) in [
            (age.output(2), "a (2).zip.age"),
            (age.partial(2), "a (2).zip.partial"),
            (age.encrypted_partial(2), "a (2).zip.age.partial"),
            (age.instructions(2), "a (2).README.txt"),
            (age.instructions(1), "a.README.txt"),
        ] {
            assert_eq!(file(path).as_deref(), Some(name));
        }
        let dir = names(BackupFormat::Dir);
        assert_eq!(file(dir.output(3)).as_deref(), Some("a (3)"));
        assert_eq!(dir.journal(1), dir.partial(1).join("entries.jsonl"));
        let unnamed = Names::new(Path::new("/x"), " ", BackupFormat::Dir, "PC");
        assert!(unnamed.numbered(1).starts_with("SaveKeeper-PC-20"));
    }

    #[test]
    fn temporary_names_are_recognized() {
        for ok in [
            temp_name("a", 1),
            temp_name("b.c (2)", 3),
            "X.TMP.Partial".to_owned(),
        ] {
            assert!(is_temp_name(&ok), "{ok}");
        }
        for bad in ["a.partial", "tmp.partial", "a.tmpx.partial", "a.tmp"] {
            assert!(!is_temp_name(bad), "{bad}");
        }
    }
}
