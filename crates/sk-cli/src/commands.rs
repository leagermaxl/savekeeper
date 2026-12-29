//! `config`, and the shared data folder and config helpers (`env` is in `manifest`).

use std::path::PathBuf;

use anyhow::Context as _;
use sk_core::config::{Config, ConfigWarning, DataDir, LoadedConfig};

use crate::Status;

/// `config show`: the loaded config as pretty JSON.
pub(crate) fn config_show() -> anyhow::Result<Status> {
    let data = data_dir()?;
    let config = load_config(&data);
    println!("{}", serde_json::to_string_pretty(&config)?);
    Ok(Status::Success)
}

/// `config path`: where the config file is.
pub(crate) fn config_path() -> anyhow::Result<Status> {
    let data = data_dir()?;
    println!("{}", data.config_path.display());
    Ok(Status::Success)
}

/// The data folder next to the program, or the `%LOCALAPPDATA%` fallback with
/// a warning (FR-01-05).
pub(crate) fn data_dir() -> anyhow::Result<DataDir> {
    let exe = std::env::current_exe().context("cannot find the program path")?;
    let exe_dir = exe
        .parent()
        .context("the program path has no parent folder")?;
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let temp_dir = std::env::temp_dir();
    let data = DataDir::locate(exe_dir, local_app_data.as_deref(), &temp_dir)
        .context("cannot find a folder for the config and data")?;
    if !data.portable {
        let reason = if DataDir::is_inside_zip(exe_dir, &temp_dir) {
            "the program is running from a ZIP file"
        } else {
            "the program folder is not writable"
        };
        crate::say::err(&format!(
            "warning: {reason}, data is kept in {}",
            data.root.display()
        ));
    }
    Ok(data)
}

/// Loads the config and prints what went wrong while loading it.
pub(crate) fn load_config(data: &DataDir) -> Config {
    let LoadedConfig { config, warnings } = Config::load_or_default(&data.config_path);
    for warning in &warnings {
        if let Some(text) = describe(warning) {
            eprintln!("warning: config: {text}");
        }
    }
    config
}

/// A one-line description; `None` for the normal first start.
fn describe(warning: &ConfigWarning) -> Option<String> {
    Some(match warning {
        ConfigWarning::Created => return None,
        ConfigWarning::UnknownField(path) => format!("unknown field `{path}` is ignored"),
        ConfigWarning::Corrupt { backup, error } => match backup {
            Some(backup) => format!(
                "invalid file ({error}), moved to {}, defaults are used",
                backup.display()
            ),
            None => format!("invalid file ({error}), it is left unchanged, defaults are used"),
        },
        ConfigWarning::NewerSchema(version) => {
            format!("schema {version} is from a newer version, defaults are used")
        }
        ConfigWarning::Migrated { from, to } => format!("migrated from schema {from} to {to}"),
        ConfigWarning::SaveFailed(error) => format!("cannot write the file: {error}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_are_described() {
        assert_eq!(describe(&ConfigWarning::Created), None);
        assert_eq!(
            describe(&ConfigWarning::UnknownField("llm.locl".to_owned())).as_deref(),
            Some("unknown field `llm.locl` is ignored")
        );
        assert!(describe(&ConfigWarning::Corrupt {
            backup: Some(PathBuf::from("c.json.bak")),
            error: "eof".to_owned(),
        })
        .is_some_and(|t| t.contains("c.json.bak") && t.contains("eof")));
        assert!(describe(&ConfigWarning::Corrupt {
            backup: None,
            error: "eof".to_owned(),
        })
        .is_some_and(|t| t.contains("left unchanged") && t.contains("eof")));
        assert!(describe(&ConfigWarning::NewerSchema(7)).is_some_and(|t| t.contains('7')));
    }
}
