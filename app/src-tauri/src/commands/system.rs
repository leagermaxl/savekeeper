//! Commands about the program and the computer.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;
use sk_core::config::DataDir;
use sk_core::version::AppInfo;
use specta::Type;

use crate::error::CmdError;
use crate::links::AppLink;

/// The answer of [`app_info`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AppInfoDto {
    /// Version, build and data folder.
    pub info: AppInfo,
    /// Addresses of the links the UI may show; a link without an address is missing.
    pub links: BTreeMap<AppLink, String>,
}

/// What the program is: version, build, data folder and links («About», SPEC-11 §4.19).
#[tauri::command]
#[specta::specta]
pub async fn app_info() -> Result<AppInfoDto, CmdError> {
    Ok(AppInfoDto {
        info: AppInfo::new(&data_dir()?),
        links: AppLink::addresses(env!("CARGO_PKG_REPOSITORY")),
    })
}

/// The data folder next to the program or in `%LOCALAPPDATA%` (SPEC-01 §4.8.1).
fn data_dir() -> Result<DataDir, CmdError> {
    let failed = |error: String| CmdError::new("no_data_dir").with_arg("error", error);
    let exe = std::env::current_exe().map_err(|error| failed(error.to_string()))?;
    let exe_dir = exe
        .parent()
        .ok_or_else(|| failed("the program path has no parent folder".to_owned()))?;
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    DataDir::locate(exe_dir, local_app_data.as_deref()).map_err(|error| failed(error.to_string()))
}
