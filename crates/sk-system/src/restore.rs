//! What the restore (SPEC-13 §4.5) does with the system: programs through winget, Wi-Fi
//! networks through `netsh`. Drivers go through `sk_core::win::elevation`.
//!
//! What is restored comes from an untrusted backup. No argument of a process is taken from it:
//! the caller writes checked content into a file of its own and gives only the path.

mod programs;
mod wifi;
mod winget;

pub use programs::{installed_packages, program_list, ListedProgram};
pub use wifi::{
    add_wifi_profile, has_wifi_adapter, saved_wifi_networks, wifi_networks, wifi_profile_name,
    wifi_profile_without_locked_key, WifiNetworks,
};
pub use winget::{PackageId, Winget, WingetError, WingetSource};
