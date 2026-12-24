//! Rules for paths in elevated tasks that need no file system (SPEC-14 §4.5.3).
//!
//! They work on the text of a Windows path, so they are the same on every OS. A path
//! that passes means the same with and without the `\\?\` prefix: `pnputil` gets the
//! plain path, the checks open the extended one.

/// Suffix of the folder of an unfinished backup (SPEC-10 FR-10-07).
const PARTIAL_SUFFIX: &str = ".partial";

/// Longest path Windows accepts, with some reserve for the prefix.
const MAX_CHARS: usize = 32_000;

/// Whether `text` is an absolute path on a drive (`D:\a\b`) in its simplest form.
///
/// Refused: relative and drive-relative paths, UNC and device paths (`\\`), `.` and `..`,
/// `/`, empty components, a trailing `\`, characters not allowed in names (`:` would
/// open an alternate stream), names ending with a dot or a space and names of devices
/// (Windows would change both), and a drive root.
pub(super) fn is_plain_absolute(text: &str) -> bool {
    let mut chars = text.chars();
    let drive = chars.next().is_some_and(|c| c.is_ascii_alphabetic());
    let Some(rest) = chars.as_str().strip_prefix(r":\") else {
        return false;
    };
    drive && text.len() <= MAX_CHARS && rest.split('\\').all(is_plain_name)
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| c.is_control() || r#"/:*?"<>|"#.contains(c))
        && !is_device_name(name)
}

/// `NUL`, `con.txt`, `COM1`: Windows treats them as devices in any folder.
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let number = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    number.is_some_and(|n| {
        let mut chars = n.chars();
        chars
            .next()
            .is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c))
            && chars.next().is_none()
    })
}

/// Whether `path` lies under `root` and is not `root` itself; both are plain absolute
/// paths. Compared by whole components, ignoring case.
pub(super) fn is_inside(path: &str, root: &str) -> bool {
    let root = root.trim_end_matches('\\').to_lowercase();
    path.to_lowercase()
        .strip_prefix(&root)
        .is_some_and(|rest| rest.len() > 1 && rest.starts_with('\\'))
}

/// Whether `path` lies under a folder named `*.partial`.
pub(super) fn is_inside_partial(path: &str) -> bool {
    let Some((parents, _)) = path.rsplit_once('\\') else {
        return false;
    };
    parents.split('\\').any(|name| {
        let name = name.to_lowercase();
        name.len() > PARTIAL_SUFFIX.len() && name.ends_with(PARTIAL_SUFFIX)
    })
}

/// The folder of the backup when `path` is its driver folder `<backup>\system\drivers`
/// (SPEC-10 §4.2).
pub(super) fn backup_of_drivers(path: &str) -> Option<&str> {
    let (parent, drivers) = path.rsplit_once('\\')?;
    let (backup, system) = parent.rsplit_once('\\')?;
    (drivers.eq_ignore_ascii_case("drivers")
        && system.eq_ignore_ascii_case("system")
        && backup.contains('\\'))
    .then_some(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_absolute_paths() {
        for ok in [
            r"E:\Backups\SaveKeeper-x.partial\system\drivers",
            r"c:\a",
            r"D:\Бэкап 1\a.b,c %x% (1)",
            r"D:\console\com10\lpt",
        ] {
            assert!(is_plain_absolute(ok), "{ok}");
        }
        for bad in [
            "",
            "a",
            r"a\b",
            r"\a",
            r"C:a",
            r"C:",
            r"C:\",
            r"C:\a\",
            r"C:\a\\b",
            r"C:\a\..\b",
            r"C:\a\.\b",
            r"C:\..",
            r"C:\a/b",
            r"C:/a",
            r"\\server\share\a",
            r"\\?\C:\a",
            r"\\.\C:\a",
            r"\??\C:\a",
            r"C:\a:stream",
            r"C:\a*",
            "C:\\a\"b",
            "C:\\a\nb",
            "C:\\a\0b",
            r"C:\a.\b",
            r"C:\a \b",
            r"C:\nul",
            r"C:\a\Com1.txt",
            r"C:\a\con .txt",
            r"1:\a",
            r"Я:\a",
        ] {
            assert!(!is_plain_absolute(bad), "{bad:?}");
        }
        assert!(!is_plain_absolute(&format!(
            r"C:\{}",
            "a".repeat(MAX_CHARS)
        )));
    }

    #[test]
    fn inside_is_by_components_and_strict() {
        assert!(is_inside(r"D:\Data\x", r"d:\data"));
        assert!(is_inside(r"D:\Data\x\y", r"D:\Data\"));
        assert!(!is_inside(r"D:\Data", r"D:\Data"));
        assert!(!is_inside(r"D:\Database\x", r"D:\Data"));
        assert!(!is_inside(r"E:\Data\x", r"D:\Data"));
    }

    #[test]
    fn partial_must_be_a_parent_folder() {
        assert!(is_inside_partial(r"E:\B\S-1.partial\system\drivers"));
        assert!(is_inside_partial(r"E:\S-1.PARTIAL\d"));
        assert!(!is_inside_partial(r"E:\B\S-1.partial"));
        assert!(!is_inside_partial(r"E:\.partial\d"));
        assert!(!is_inside_partial(r"E:\x.partial2\d"));
        assert!(!is_inside_partial(r"C:\Windows\System32"));
    }

    #[test]
    fn driver_folder_of_a_backup() {
        assert_eq!(
            backup_of_drivers(r"E:\B\SaveKeeper-1\System\Drivers"),
            Some(r"E:\B\SaveKeeper-1")
        );
        for bad in [
            r"E:\system\drivers",
            r"E:\B\drivers",
            r"E:\B\system\drivers\x",
            r"E:\B\system\wifi",
        ] {
            assert_eq!(backup_of_drivers(bad), None, "{bad}");
        }
    }
}
