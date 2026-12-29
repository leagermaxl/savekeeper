//! Adds Wi-Fi networks with `netsh` (SPEC-13 FR-13-11, §4.5).
//!
//! A profile may have a password in clear text. It is in no message, journal or report: they
//! have the name of the network and the exit code of `netsh`, but not its text.

use secrecy::{ExposeSecret, SecretSlice};
use sk_system::{wifi_profile_name, wifi_profile_without_locked_key, ExportError, WifiNetworks};

use super::super::journal::JournalAction;
use super::super::report::{RestoreErrorCode, StepStatus};
use super::super::retry::code_of;
use super::super::stop::Stop;
use super::results::{WifiOutcome, WifiResult};
use super::work::remove_dir;
use super::{gone, tool_code, Item, Step};
use crate::plan::system::{read_export, MAX_PROFILE};
use crate::plan::PlannedWifi;

/// Why a network is not added.
type Failure = (RestoreErrorCode, String);

impl Step<'_> {
    /// Adds the selected networks.
    pub fn wifi(&mut self, plan: &[PlannedWifi]) -> Result<StepStatus, Stop> {
        let selected: Vec<&PlannedWifi> = plan.iter().filter(|wifi| wifi.selected).collect();
        self.list_wifi(plan);
        if selected.is_empty() {
            return Ok(StepStatus::Done);
        }
        self.check_cancel()
            .and_then(|()| self.add_networks(&selected))
            .inspect_err(|stop| self.skip_wifi(plan, stop.code()))
    }

    fn list_wifi(&mut self, plan: &[PlannedWifi]) {
        let selected = plan.iter().filter(|wifi| wifi.selected);
        let networks = selected.map(|wifi| WifiResult {
            name: wifi.network.as_ref().unwrap_or(&wifi.name).clone(),
            result: WifiOutcome::NotTried,
        });
        self.report.wifi = networks.collect();
    }

    /// Notes that the networks without a result were not tried.
    pub fn skip_wifi(&mut self, plan: &[PlannedWifi], code: RestoreErrorCode) {
        if self.report.wifi.is_empty() {
            self.list_wifi(plan);
        }
        for wifi in plan.iter().filter(|wifi| wifi.selected) {
            self.report.add_not_restored(&wifi.finding, code);
        }
    }

    fn add_networks(&mut self, selected: &[&PlannedWifi]) -> Result<StepStatus, Stop> {
        let env = self.ctx.env;
        let networks = match self.access.has_wifi_adapter() {
            Some(false) => Err(ExportError::NotAvailable),
            _ => {
                let folder = match self.work.subfolder("networks") {
                    Ok(folder) => folder,
                    Err(e) => {
                        self.fail_all(selected, code_of(&e), &e.to_string());
                        return Ok(StepStatus::Failed);
                    }
                };
                let networks = self.access.wifi_networks(env, &folder, &self.ctx.cancel);
                // What is left is removed with the work folder.
                let _ = remove_dir(&folder);
                networks
            }
        };
        let mut networks = match networks {
            Ok(networks) => networks,
            Err(ExportError::Cancelled) => return Err(Stop::Cancelled),
            // Without the list a network of the user could be replaced.
            Err(ExportError::NotAvailable) => {
                for wifi in selected {
                    let code = RestoreErrorCode::WifiUnavailable;
                    self.report.add_not_restored(&wifi.finding, code);
                }
                return Ok(StepStatus::Unavailable);
            }
            Err(e) => {
                let code = tool_code(&e, RestoreErrorCode::WifiAddFailed);
                let message = match e {
                    ExportError::ProcessFailed { code, .. } => {
                        format!("the networks of this computer: netsh: exit code {code}")
                    }
                    e => format!("the networks of this computer: {e}"),
                };
                self.fail_all(selected, code, &message);
                return Ok(StepStatus::Failed);
            }
        };
        for (index, wifi) in selected.iter().enumerate() {
            self.check_cancel()?;
            if let Err((code, message)) = self.add_network(wifi, index, &mut networks)? {
                self.fail(item(wifi), code, &message);
                // Unless `netsh` was started.
                if self.report.wifi.get(index).map(|w| w.result) == Some(WifiOutcome::NotTried) {
                    self.wifi_result(index, WifiOutcome::Failed);
                }
            }
        }
        Ok(StepStatus::Done)
    }

    /// Nothing is added for a reason that all networks have.
    fn fail_all(&mut self, selected: &[&PlannedWifi], code: RestoreErrorCode, message: &str) {
        let mut findings = Vec::new();
        for wifi in selected {
            if !findings.contains(&&wifi.finding) {
                findings.push(&wifi.finding);
                let item = Item {
                    finding: &wifi.finding,
                    entry: None,
                    target: "",
                };
                self.fail(item, code, message);
            }
        }
    }

    fn wifi_result(&mut self, index: usize, result: WifiOutcome) {
        if let Some(network) = self.report.wifi.get_mut(index) {
            network.result = result;
        }
    }

    fn add_network(
        &mut self,
        wifi: &PlannedWifi,
        index: usize,
        networks: &mut WifiNetworks,
    ) -> Result<Result<(), Failure>, Stop> {
        let corrupted = |message: &str| Ok(Err((RestoreErrorCode::Corrupted, message.to_owned())));
        let mut files = self.backup.manifest.exports.iter().flat_map(|e| &e.files);
        let Some(file) = files.find(|file| file.archive_path == wifi.archive_path) else {
            return corrupted("the backup has no such profile");
        };
        let xml: SecretSlice<u8> = match read_export(self.backup, file, MAX_PROFILE) {
            Ok(Ok(xml)) => xml.into(),
            Ok(Err(e)) => return Ok(Err((e.problem.into(), e.message))),
            Err(e) => return Err(gone(e)),
        };
        let Some(name) = wifi_profile_name(xml.expose_secret()) else {
            return corrupted("the file is not a Wi-Fi profile");
        };
        if networks.may_contain(&name) {
            self.wifi_result(index, WifiOutcome::AlreadyThere);
            return Ok(Ok(()));
        }
        let without_key = wifi_profile_without_locked_key(xml.expose_secret());
        let xml = without_key.map_or(xml, Into::into);
        let file = format!("wifi-{}.xml", index + 1);
        let file = match self.work.file(&file, xml.expose_secret()) {
            Ok(file) => file,
            Err(e) => return Ok(Err((code_of(&e), e.to_string()))),
        };
        let item = Item {
            target: &name,
            ..item(wifi)
        };
        let record = self.start(JournalAction::AddWifi, item)?;
        let result = self
            .access
            .add_wifi(self.ctx.env, file.path(), &self.ctx.cancel);
        if let Err(e) = file.remove() {
            // The user has to know: it may have the password.
            let message = format!("a copy of the profile is left in the data folder: {e}");
            self.note(item, RestoreErrorCode::TempNotRemoved, &message);
        }
        // The result comes before the journal, which may end the restore.
        self.wifi_result(
            index,
            match &result {
                Ok(0) => WifiOutcome::Added,
                Err(ExportError::Cancelled | ExportError::Timeout) => WifiOutcome::Unknown,
                _ => WifiOutcome::Failed,
            },
        );
        match result {
            Ok(0) => {
                self.done(record)?;
                networks.insert(name);
                Ok(Ok(()))
            }
            Ok(code) => {
                let failed = RestoreErrorCode::WifiAddFailed;
                self.unchanged(record, Some(failed))?;
                Ok(Err((failed, format!("netsh: exit code {code}"))))
            }
            Err(ExportError::Cancelled) => Err(Stop::Cancelled),
            Err(e) => {
                let code = tool_code(&e, RestoreErrorCode::WifiAddFailed);
                if code == RestoreErrorCode::ToolMissing {
                    self.unchanged(record, Some(code))?;
                }
                Ok(Err((code, e.to_string())))
            }
        }
    }
}

fn item(wifi: &PlannedWifi) -> Item<'_> {
    Item {
        finding: &wifi.finding,
        entry: Some(&wifi.archive_path),
        target: wifi.network.as_ref().unwrap_or(&wifi.name),
    }
}
