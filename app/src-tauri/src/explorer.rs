//! Shows a file or a folder of the program, or a finding, in Explorer (SPEC-11 §4.1, §4.8). The page names
//! what to show, the path comes from here.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sk_core::config::DataDir;

/// What Explorer is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A folder of the program, opened. It is created if it is not there yet.
    Folder(PathBuf),
    /// A file or a folder that must be there, selected in its folder.
    File(PathBuf),
    /// A document, opened in the program Windows has for it.
    Document(PathBuf),
}

/// Asks Explorer; the first argument is the Windows folder, if it is known. Tests replace it.
pub type Explorer = Arc<dyn Fn(Option<&Path>, &Place) -> io::Result<()> + Send + Sync>;

/// Explorer of this computer.
pub fn system() -> Explorer {
    Arc::new(show)
}

impl Place {
    /// `savekeeper-data`.
    pub fn data(data: &DataDir) -> Self {
        Self::Folder(data.root.clone())
    }

    /// The folder with the logs: there is a file for every day.
    pub fn logs(data: &DataDir) -> Self {
        Self::Folder(data.logs())
    }

    /// The config file.
    pub fn config(data: &DataDir) -> Self {
        Self::File(data.config_path.clone())
    }

    /// Whether there is something to show.
    pub fn prepare(&self) -> io::Result<bool> {
        match self {
            Self::Folder(folder) => std::fs::create_dir_all(folder).map(|()| true),
            Self::File(file) | Self::Document(file) => file.try_exists(),
        }
    }

    /// The command line. Explorer opens a document like a double click. The quotes are always
    /// there: Explorer cuts an argument at a comma.
    #[cfg_attr(not(any(windows, test)), expect(dead_code, reason = "Windows only"))]
    fn argument(&self) -> std::ffi::OsString {
        let (option, path) = match self {
            Self::Folder(path) | Self::Document(path) => ("", path),
            Self::File(file) => ("/select,", file),
        };
        let mut argument = std::ffi::OsString::from(option);
        argument.push("\"");
        argument.push(path);
        argument.push("\"");
        argument
    }
}

fn show(windows: Option<&Path>, place: &Place) -> io::Result<()> {
    // A test that forgot to replace it must not open windows on the desktop.
    if cfg!(test) {
        return Err(io::Error::other("not in tests"));
    }
    win::show(windows, place)
}

#[cfg(windows)]
mod win {
    use std::io;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::Place;

    pub fn show(windows: Option<&Path>, place: &Place) -> io::Result<()> {
        // Never by the name alone: the current folder and `PATH` may have another one.
        let windows = windows.map(Path::to_path_buf).or_else(|| {
            let system = std::env::var_os("SystemRoot")?;
            Some(PathBuf::from(system)).filter(|windows| windows.is_absolute())
        });
        let windows = windows.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        // Its exit code says nothing: it is not 0 even after a success.
        Command::new(windows.join("explorer.exe"))
            .raw_arg(place.argument())
            .spawn()
            .map(drop)
    }
}

#[cfg(not(windows))]
mod win {
    use std::io;
    use std::path::Path;

    use super::Place;

    pub fn show(_: Option<&Path>, _: &Place) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_selected_and_a_folder_opened() {
        for (place, argument) in [
            (
                Place::Folder(PathBuf::from("D:/My files, 2")),
                r#""D:/My files, 2""#,
            ),
            (
                Place::Document(PathBuf::from("D:/a b/report.html")),
                r#""D:/a b/report.html""#,
            ),
            (
                Place::File(PathBuf::from("D:/a b/c.json")),
                r#"/select,"D:/a b/c.json""#,
            ),
        ] {
            assert_eq!(place.argument(), argument);
        }
    }

    #[test]
    fn a_folder_is_created_and_a_file_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir {
            root: dir.path().join("savekeeper-data"),
            config_path: dir.path().join("savekeeper.config.json"),
            portable: true,
        };
        assert!(Place::logs(&data).prepare().unwrap());
        assert!(data.logs().is_dir());
        assert!(!Place::config(&data).prepare().unwrap());
        assert!(!data.config_path.exists());
        std::fs::write(&data.config_path, "{}").unwrap();
        assert!(Place::config(&data).prepare().unwrap());
    }

    #[test]
    fn tests_do_not_open_the_real_explorer() {
        let place = Place::Folder(PathBuf::from("."));
        assert!(system()(None, &place).is_err());
    }
}
