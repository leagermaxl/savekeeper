//! Commands about the program and the computer.

use std::collections::BTreeMap;

use serde::Serialize;
use sk_core::env::DriveInfo;
use sk_core::version::AppInfo;
use specta::Type;
use tauri::async_runtime::spawn_blocking;

use crate::error::CmdError;
use crate::links::AppLink;
use crate::state::data_dir;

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

/// The drives as they are now (SPEC-11 §4.1): the page asks again when the user comes back to
/// the window, an external disk may have been plugged in.
#[tauri::command]
#[specta::specta]
pub async fn list_drives() -> Result<Vec<DriveInfo>, CmdError> {
    let drives = spawn_blocking(sk_core::env::list_drives).await;
    Ok(drives.unwrap_or_else(|error| {
        tracing::error!(%error, "the list of drives crashed");
        Vec::new()
    }))
}
