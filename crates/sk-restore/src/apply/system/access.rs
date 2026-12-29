//! winget and `netsh` of this computer; tests have their own. Drivers go through
//! [`ElevationBroker`](sk_core::win::elevation::ElevationBroker).

use std::collections::BTreeSet;
use std::path::Path;

use sk_core::env::Environment;
use sk_core::events::InstallStage;
use sk_core::CancellationToken;
use sk_system::{block_on, CmdOutput, ExportError, PackageId, WifiNetworks, Winget, WingetError};

/// A step of an installation.
pub(in crate::apply) type OnStage<'a> = &'a (dyn Fn(InstallStage) + Send + Sync);

pub(in crate::apply) trait SystemAccess: Sync {
    fn winget(&self, env: &Environment) -> Result<Box<dyn Installer>, WingetError>;
    /// `None` if it is not known.
    fn has_wifi_adapter(&self) -> Option<bool>;
    /// The networks that are here; their profiles are written into `folder`.
    fn wifi_networks(
        &self,
        env: &Environment,
        folder: &Path,
        cancel: &CancellationToken,
    ) -> Result<WifiNetworks, ExportError>;
    /// Adds the profile in `file`; the exit code.
    fn add_wifi(
        &self,
        env: &Environment,
        file: &Path,
        cancel: &CancellationToken,
    ) -> Result<i32, ExportError>;
}

/// winget.
pub(in crate::apply) trait Installer {
    /// Lowercase identifiers of the installed packages, listed in the new file `list`.
    fn installed(
        &self,
        list: &Path,
        cancel: &CancellationToken,
    ) -> Result<BTreeSet<String>, ExportError>;
    /// Installs the package that `file` has.
    fn install(
        &self,
        package: &PackageId,
        file: &Path,
        on_stage: OnStage<'_>,
        cancel: &CancellationToken,
    ) -> Result<CmdOutput, ExportError>;
}

/// The tools of this computer.
pub(in crate::apply) struct SystemTools;

impl SystemAccess for SystemTools {
    fn winget(&self, env: &Environment) -> Result<Box<dyn Installer>, WingetError> {
        Ok(Box::new(Winget::find(env)?))
    }

    fn has_wifi_adapter(&self) -> Option<bool> {
        sk_system::has_wifi_adapter()
    }

    fn wifi_networks(
        &self,
        env: &Environment,
        folder: &Path,
        cancel: &CancellationToken,
    ) -> Result<WifiNetworks, ExportError> {
        block_on(sk_system::wifi_networks(env, folder, cancel))
    }

    fn add_wifi(
        &self,
        env: &Environment,
        file: &Path,
        cancel: &CancellationToken,
    ) -> Result<i32, ExportError> {
        block_on(sk_system::add_wifi_profile(env, file, cancel))
    }
}

impl Installer for Winget {
    fn installed(
        &self,
        list: &Path,
        cancel: &CancellationToken,
    ) -> Result<BTreeSet<String>, ExportError> {
        block_on(Winget::installed(self, list, cancel))
    }

    fn install(
        &self,
        package: &PackageId,
        file: &Path,
        on_stage: OnStage<'_>,
        cancel: &CancellationToken,
    ) -> Result<CmdOutput, ExportError> {
        block_on(Winget::install(self, package, file, on_stage, cancel))
    }
}
