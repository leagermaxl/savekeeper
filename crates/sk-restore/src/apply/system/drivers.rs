//! Gives the drivers of the backup to Windows (SPEC-13 FR-13-12, §4.5).
//!
//! `pnputil` runs with administrator rights, so it never sees the folder of the backup: the
//! files are copied to the data folder, their hashes are checked on the way, and a driver with a
//! damaged file is left out. Whether a driver may be installed, Windows decides by its signature.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;

use sk_backup::ExportFile;
use sk_core::events::Event;
use sk_core::path::to_extended;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask, ElevationError, EXIT_REFUSED};
use sk_core::CancellationToken;

use super::super::journal::{JournalAction, RecordId};
use super::super::report::{RestoreErrorCode, StepStatus};
use super::super::retry::code_of;
use super::super::stop::Stop;
use super::results::DriversResult;
use super::work::remove_dir;
use super::{gone, Item, Step};
use crate::mapping::names::unescaped;
use crate::plan::checked::check_backup;
use crate::plan::folders::VolumeOf;
use crate::plan::hash::parse;
use crate::plan::system::{name, strip_suffix_ci};
use crate::plan::{ActionCount, PlannedDrivers};
use crate::RestoreError;

const BUFFER: usize = 1 << 17;
/// `ERROR_SUCCESS_REBOOT_REQUIRED`, `ERROR_SUCCESS_REBOOT_INITIATED`.
const RESTART: [i32; 2] = [3010, 1641];

/// A file with its names below `system/drivers/`.
type Named<'a> = (&'a ExportFile, Vec<&'a str>);

/// Why a driver is not copied.
enum CopyError {
    Failed(RestoreErrorCode, String),
    Stop(Stop),
}

/// A task for the elevation broker.
pub(in crate::apply) struct Prepared {
    pub task: ElevatedTask,
    pub given: Given,
}

/// What the task gives to Windows.
pub(in crate::apply) struct Given {
    record: RecordId,
    drivers: DriversResult,
}

impl Step<'_> {
    /// Copies the drivers to the data folder. `None`: there is nothing to install, and the
    /// status says why.
    pub fn prepare_drivers(
        &mut self,
        plan: &PlannedDrivers,
        volume_of: VolumeOf<'_>,
    ) -> Result<Result<Prepared, StepStatus>, Stop> {
        self.check_cancel()
            .and_then(|()| self.copy_drivers(plan, volume_of))
            .inspect_err(|stop| self.skip_drivers(plan, stop.code()))
    }

    /// Notes that the drivers were not tried.
    pub fn skip_drivers(&mut self, plan: &PlannedDrivers, code: RestoreErrorCode) {
        self.report.add_not_restored(&plan.finding, code);
    }

    fn copy_drivers(
        &mut self,
        plan: &PlannedDrivers,
        volume_of: VolumeOf<'_>,
    ) -> Result<Result<Prepared, StepStatus>, Stop> {
        let root = match self.work.folder().map(|folder| folder.join("drivers")) {
            Ok(root) => root,
            Err(e) => {
                self.fail(item(plan, ""), code_of(&e), &e.to_string());
                return Ok(Err(StepStatus::Failed));
            }
        };
        let mut exports = self.backup.manifest.exports.iter();
        let export = exports.find(|e| e.finding_id == plan.finding && e.exporter_id == "drivers");
        let files = export.map(|export| export.files.as_slice());
        let groups = groups(files.unwrap_or_default());
        let mut total = ActionCount::default();
        for (file, _) in groups.iter().flatten() {
            total.files += 1;
            total.bytes = total.bytes.saturating_add(file.size);
        }
        let folder = root.parent().unwrap_or(&root);
        if volume_of(folder).is_ok_and(|volume| volume.free_bytes < total.bytes) {
            let message = "the drivers do not fit on the disk with the data folder";
            let code = RestoreErrorCode::InsufficientSpace;
            self.fail(item(plan, ""), code, message);
            return Ok(Err(StepStatus::Failed));
        }

        let mut result = DriversResult::default();
        let mut done = ActionCount::default();
        for (index, group) in groups.iter().enumerate() {
            // The names of the folders say nothing to Windows; short ones keep the paths short.
            let folder = root.join((index + 1).to_string());
            let packages = group.iter().filter(|(file, _)| is_inf(file)).count() as u64;
            let copied = group.iter().try_for_each(|named| {
                self.copy_driver_file(named, &folder)?;
                done.files += 1;
                done.bytes = done.bytes.saturating_add(named.0.size);
                let _ = self.ctx.events.send(Event::BackupProgress {
                    bytes_done: done.bytes,
                    bytes_total: total.bytes,
                    files_done: done.files,
                    files_total: total.files,
                    current: named.1.last().map(|name| (*name).to_owned()),
                });
                Ok(())
            });
            match copied {
                Ok(()) => result.packages += packages,
                Err(CopyError::Stop(stop)) => return Err(stop),
                Err(CopyError::Failed(code, message)) => {
                    result.damaged += packages;
                    let inf = group.iter().find(|(file, _)| is_inf(file));
                    let inf = inf.map_or("", |(file, _)| name(file));
                    self.fail(item(plan, inf), code, &message);
                    // A half of a driver must not be installed.
                    if let Err(e) = remove_dir(&folder) {
                        self.fail(item(plan, inf), code_of(&e), &e.to_string());
                        return Ok(Err(StepStatus::Failed));
                    }
                }
            }
        }
        if result.packages == 0 {
            return Ok(Err(StepStatus::Failed));
        }
        self.check_cancel()?;
        let record = self.start(JournalAction::InstallDrivers, item(plan, "pnputil"))?;
        self.journal.sync().map_err(Stop::Journal)?;
        let task = ElevatedTask::RestoreDrivers { dir: root };
        let given = Given {
            record,
            drivers: result,
        };
        Ok(Ok(Prepared { task, given }))
    }

    /// Copies a file into the folder of its driver.
    fn copy_driver_file(&self, (file, names): &Named<'_>, folder: &Path) -> Result<(), CopyError> {
        let mut path = folder.to_path_buf();
        path.extend(names);
        let failed = |e: io::Error| CopyError::Failed(code_of(&e), e.to_string());
        let parent = path.parent().unwrap_or(folder);
        fs::create_dir_all(to_extended(parent)).map_err(failed)?;
        // Two files with one name: only a forged backup has them.
        let mut target = File::create_new(to_extended(&path)).map_err(failed)?;
        let copy = |content: &mut dyn Read| copy(content, &mut target, file.size, &self.ctx.cancel);
        let hash = match self.backup.read_file(&file.archive_path, copy) {
            Ok(Ok(hash)) => hash,
            Ok(Err(Copy::Cancelled)) => return Err(CopyError::Stop(Stop::Cancelled)),
            Ok(Err(Copy::Write(e))) => return Err(failed(e)),
            Ok(Err(Copy::Read(e))) => {
                check_backup(self.backup).map_err(|e| CopyError::Stop(gone(e)))?;
                return Err(CopyError::Failed(
                    RestoreErrorCode::Corrupted,
                    e.to_string(),
                ));
            }
            Err(e) => {
                check_backup(self.backup).map_err(|e| CopyError::Stop(gone(e)))?;
                let code = match e {
                    RestoreError::MissingInArchive { .. } => RestoreErrorCode::MissingInArchive,
                    _ => RestoreErrorCode::Corrupted,
                };
                return Err(CopyError::Failed(code, e.to_string()));
            }
        };
        if hash.is_none() || hash != parse(Some(&file.blake3)) {
            let message = "the file has another hash".to_owned();
            return Err(CopyError::Failed(RestoreErrorCode::Corrupted, message));
        }
        Ok(())
    }

    /// Notes what the elevation broker has answered.
    pub fn finish_drivers(
        &mut self,
        plan: &PlannedDrivers,
        given: Given,
        result: Result<ElevatedOutcome, ElevationError>,
    ) -> Result<StepStatus, Stop> {
        let record = given.record;
        // After the other errors Windows may have got them.
        let is_refused = match &result {
            Err(ElevationError::Denied | ElevationError::Unsupported) => true,
            Err(ElevationError::HelperFailed { code, .. }) => *code == i32::from(EXIT_REFUSED),
            _ => false,
        };
        self.report.drivers = (!is_refused).then_some(given.drivers);
        let error = match result {
            Ok(outcome) => {
                self.report.reboot_required |= RESTART.contains(&outcome.exit_code);
                if let Some(drivers) = &mut self.report.drivers {
                    drivers.added = added(&outcome.stdout_tail);
                }
                self.done(record)?;
                return Ok(StepStatus::Done);
            }
            Err(e) => e,
        };
        let (code, status) = match &error {
            ElevationError::Cancelled => {
                self.skip_drivers(plan, RestoreErrorCode::Cancelled);
                return Err(Stop::Cancelled);
            }
            ElevationError::Denied | ElevationError::Unsupported => (
                RestoreErrorCode::ElevationDenied,
                StepStatus::ElevationDenied,
            ),
            ElevationError::Timeout => (RestoreErrorCode::ToolTimeout, StepStatus::Failed),
            ElevationError::HelperFailed { .. } | ElevationError::Protocol(_) => {
                (RestoreErrorCode::DriverInstallFailed, StepStatus::Failed)
            }
        };
        self.fail(item(plan, ""), code, &error.to_string());
        if is_refused {
            self.unchanged(record, Some(code))?;
        }
        Ok(status)
    }
}

fn item<'a>(plan: &'a PlannedDrivers, target: &'a str) -> Item<'a> {
    Item {
        finding: &plan.finding,
        entry: None,
        target,
    }
}

fn is_inf(file: &ExportFile) -> bool {
    strip_suffix_ci(name(file), ".inf").is_some()
}

/// The drivers: `pnputil` gives each a folder. Files outside of a folder belong together.
/// Folders without an `.inf` are left out.
fn groups(files: &[ExportFile]) -> Vec<Vec<Named<'_>>> {
    let mut groups: BTreeMap<&str, Vec<Named<'_>>> = BTreeMap::new();
    let mut seen = HashSet::new();
    let files = files
        .iter()
        // Else the same file would be a driver twice.
        .filter(|file| seen.insert(file.archive_path.as_str()))
        .filter(|file| file.archive_path.starts_with("system/drivers/"));
    for file in files {
        let mut names = unescaped(&file.archive_path, file.original_name.as_deref());
        // By the escaped name, which is not ambiguous.
        let folder = file.archive_path.split('/').nth(2);
        let folder = folder.filter(|_| names.len() > 1).unwrap_or_default();
        if names.len() > 1 {
            names.remove(0);
        }
        groups.entry(folder).or_default().push((file, names));
    }
    let groups = groups.into_values();
    groups
        .filter(|group| group.iter().any(|(file, _)| is_inf(file)))
        .collect()
}

enum Copy {
    Read(io::Error),
    Write(io::Error),
    Cancelled,
}

/// Copies `content` and returns its hash if it has exactly `size` bytes; no more is written.
fn copy(
    content: &mut dyn Read,
    target: &mut File,
    size: u64,
    cancel: &CancellationToken,
) -> Result<Option<blake3::Hash>, Copy> {
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0; BUFFER];
    let mut left = size;
    loop {
        if cancel.is_cancelled() {
            return Err(Copy::Cancelled);
        }
        let read = match content.read(&mut buffer) {
            Ok(0) => return Ok((left == 0).then(|| hasher.finalize())),
            Ok(read) => read,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(Copy::Read(e)),
        };
        if read as u64 > left {
            return Ok(None);
        }
        left -= read as u64;
        hasher.update(&buffer[..read]);
        target.write_all(&buffer[..read]).map_err(Copy::Write)?;
    }
}

/// Number of added packages: `pnputil` ends with the total and the added ones, each on a line
/// `<text>:  <number>`, in every language.
fn added(output: &str) -> Option<u64> {
    let mut numbers = output.lines().rev().filter_map(|line| {
        let (_, number) = line.rsplit_once(':')?;
        number.trim().parse::<u64>().ok()
    });
    let (added, total) = (numbers.next()?, numbers.next()?);
    (added <= total).then_some(added)
}

#[cfg(test)]
mod tests {
    use super::added;

    #[test]
    fn numbers_of_packages() {
        let text = "Служебная программа PnP\r\n\r\nДобавление пакета драйвера:  oem1.inf\r\n\
            Опубликованное имя:         oem7.inf\r\n\r\n\
            Всего пакетов драйверов:  3\r\nДобавлено пакетов драйверов:  2\r\n";
        assert_eq!(added(text), Some(2));
        for text in ["", "Added:", "Added: 2", "Total: 1\nAdded: 2", "a: b\nc: d"] {
            assert_eq!(added(text), None, "{text}");
        }
    }
}
