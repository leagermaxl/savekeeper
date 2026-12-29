//! What the report says about programs, Wi-Fi networks and drivers (SPEC-13 §4.6).

use serde::{Deserialize, Serialize};

/// A program that was to be installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ProgramResult {
    /// `PackageIdentifier`.
    pub id: String,
    /// How it ended.
    pub result: ProgramOutcome,
    /// Exit code of winget if it failed: `0x8A150034`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// How the installation of a program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramOutcome {
    /// It is installed now.
    Installed,
    /// It was there before; nothing was done.
    AlreadyInstalled,
    /// It is not installed.
    Failed,
    /// The user stopped the installation; a part of it may be done.
    Cancelled,
    /// It was not started.
    NotTried,
}

/// A Wi-Fi network that was to be added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct WifiResult {
    /// Name of the network, or of the file if the profile is damaged.
    pub name: String,
    /// How it ended.
    pub result: WifiOutcome,
}

/// What happened to a Wi-Fi network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WifiOutcome {
    /// It is added.
    Added,
    /// There is a network with this name, or one that `netsh` may show like that; it stays as
    /// it is.
    AlreadyThere,
    /// It could not be added.
    Failed,
    /// `netsh` was ended in the middle: the network may be there or not.
    Unknown,
    /// It was not tried.
    NotTried,
}

/// The drivers that were given to Windows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct DriversResult {
    /// Driver packages (`.inf` files) given to `pnputil`.
    pub packages: u64,
    /// Packages that were left out because their files are damaged.
    pub damaged: u64,
    /// Packages that `pnputil` has added; `None` if its text does not tell.
    pub added: Option<u64>,
}
