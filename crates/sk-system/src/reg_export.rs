//! Export of registry branches to `.reg` files with `reg.exe export` (SPEC-06 §4.5).
//!
//! Used by the `registry-user` and `env-vars` exporters and, through [`export_registry`],
//! by the backup for `Target::Registry` findings (SPEC-10). The registry is only read
//! (principle P1): `reg export` reads the branch and writes the given file. When
//! `reg.exe` cannot be used (blocked by policy, missing, not allowed to start) or leaves
//! something out ([`complete`]), the own serializer of [`reg_file`] writes the same format
//! (SPEC-06 §5, T-06-10, T-06-18).

mod complete;
mod import;
mod keys;
mod names;
mod own_temp;
mod reg_file;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sk_core::env::{Environment, KnownFolder};
use sk_core::model::RegHive;
use sk_core::registry::{normalize_key, KeyState, RegValue, RegistryReader, SystemRegistry};
use sk_core::CancellationToken;

use crate::cmd::{Cmd, CmdRunner, SystemCmdRunner};
use crate::error::ExportError;
use crate::exporter::ExportedFile;
use crate::exporters::{describe_file, failure_text, write_file};
use keys::{KeyReader, SystemKeys};
use own_temp::OwnTemp;

pub use import::import_registry;

/// Executable name of the registry console tool.
pub(crate) const REG_EXE: &str = "reg.exe";

/// Key of the group policy value [`DISABLE_REGISTRY_TOOLS`] (under `HKCU` and `HKLM`).
const POLICY_SYSTEM_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\System";

/// Policy "Prevent access to registry editing tools": `reg.exe` refuses to run when the
/// value is not 0.
const DISABLE_REGISTRY_TOOLS: &str = "DisableRegistryTools";

/// A registry branch in a `.reg` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedBranch {
    /// The file.
    pub file: ExportedFile,
    /// Everything is in it. If not, some values or subkeys could not be read or written: tell
    /// the user that the branch is saved incompletely.
    pub is_whole: bool,
}

/// The values of one key as a `.reg` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedValues {
    /// Bytes of the file.
    pub content: Vec<u8>,
    /// Everything is in it, see [`ExportedBranch::is_whole`].
    pub is_whole: bool,
}

/// Exports the registry branch `hive\key` (with its subkeys) to `out_file` with
/// `{WINDIR}\System32\reg.exe export "<HIVE>\<key>" "<out_file>" /y` (SPEC-06 §4.5).
///
/// The file is in the standard `.reg` format (UTF-16LE with BOM) and is restored by a
/// double click. Only `out_file` is written (an existing file is replaced); its folder is
/// created if missing. `ExportedFile::rel_path` is the file name of `out_file`, i.e.
/// relative to its folder.
///
/// Fallback (SPEC-06 §5, T-06-10): when `reg.exe` cannot be used, the branch is read by
/// exact paths and without loss (`ExactKey`, SPEC-02 §3.4) and written by an own
/// serializer in the same format (`Windows Registry Editor Version 5.00`, accepted by
/// `reg import`). This happens when the policy "Prevent access to registry editing tools"
/// (`DisableRegistryTools` ≠ 0 in `HKCU` or `HKLM`
/// `Software\Microsoft\Windows\CurrentVersion\Policies\System`) is set, so `reg.exe` is
/// not started; when the Windows folder is unknown; and when `reg.exe` cannot be started
/// (missing, blocked by software restriction policies or AppLocker). Subkeys the serializer
/// cannot read are left out: [`ExportedBranch::is_whole`] is `false`.
///
/// `reg.exe` ends with code 0 although it leaves out long names and everything after them
/// (T-06-18). So the names of all keys and values in its file are compared with the registry.
/// If something is missing, also the end of the file, `reg.exe` runs once more: a value that
/// was added or removed during the export is no loss. If the second file lacks something too,
/// the own serializer writes the branch. If it cannot read the branch, or leaves out even
/// more, the file of `reg.exe` stays. If it cannot write its file, no file is left and the
/// error is returned.
///
/// Each `reg.exe` gets a temporary folder of its own. In a shared `%TEMP%` two exports at
/// the same time may take the same temporary file: then one fails, or ends with code 0 and
/// the key of the other one in its file.
///
/// When a started `reg.exe` fails, the own serializer is used too, but only if it can read
/// the whole branch: otherwise the failure of `reg.exe` is returned, so that nothing is
/// lost silently.
///
/// Errors: [`ExportError::NotAvailable`] when the key does not exist (a warning for the
/// backup, not an error); [`ExportError::ProcessFailed`] when `reg.exe` fails otherwise
/// and the own serializer cannot read the whole branch;
/// [`ExportError::Timeout`] / [`ExportError::Cancelled`] from the process or the
/// serializer; [`ExportError::Io`] when the file cannot be written or read back, the
/// serializer cannot read the key itself (`PermissionDenied`), or `.reg` cannot hold the path
/// `key` (`InvalidInput`: line break or NUL; nothing is written). Outside Windows every key
/// is missing, so the result is `NotAvailable`.
pub async fn export_registry(
    hive: RegHive,
    key: &str,
    out_file: &Path,
    cancel: &CancellationToken,
) -> Result<ExportedBranch, ExportError> {
    let windir = system_windir();
    RegExport::system()
        .export(windir.as_deref(), hive, key, out_file, cancel)
        .await
}

/// The Windows folder of this computer, if the environment variables have it.
fn system_windir() -> Option<PathBuf> {
    let windir = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("windir"));
    windir.map(PathBuf::from)
}

/// The content of a `.reg` file (UTF-16LE with BOM) with these keys of `hive` and their values,
/// for [`import_registry`]. [`RegData::Other`](sk_core::registry::RegData::Other) keeps the bytes
/// of any type as they are.
///
/// `None` if a key or the name of a value has a line break: `.reg` cannot tell it apart from the
/// end of the line.
pub fn reg_keys_file(hive: RegHive, keys: &[(String, Vec<RegValue>)]) -> Option<Vec<u8>> {
    Some(reg_file::encode_reg_file(&reg_file::serialize_keys(
        hive, keys,
    )?))
}

/// The content of a `.reg` file (UTF-16LE with BOM) with the values of `hive\key` alone,
/// without its subkeys, which `reg.exe export` cannot do. Used by the backup for
/// `Target::Registry` with `recursive = false` (SPEC-10 §4.3).
///
/// The values are read without loss ([`RegistryReader::exact_values`]) and written by the own
/// serializer. A value whose name a `.reg` line cannot hold (line break, NUL, invalid UTF-16)
/// is left out: [`ExportedValues::is_whole`] is `false`. So it is when the values cannot be
/// listed completely; the file has those that could be read then. A key without values gives
/// its section alone.
///
/// Errors: [`ExportError::NotAvailable`] when the key does not exist;
/// [`ExportError::Io`] when none of its values can be read (`PermissionDenied` without the
/// right to read the key), or `.reg` cannot hold the path `key` (`InvalidInput`).
pub fn reg_values_file(
    registry: &dyn RegistryReader,
    hive: RegHive,
    key: &str,
) -> Result<ExportedValues, ExportError> {
    let made = reg_file::serialize_values(registry, hive, key)?;
    Ok(ExportedValues {
        content: reg_file::encode_reg_file(&made.text),
        is_whole: made.left_out == 0,
    })
}

/// `reg export` with replaceable process runner and registry (tests).
#[derive(Clone)]
pub(crate) struct RegExport {
    runner: Arc<dyn CmdRunner>,
    registry: Arc<dyn RegistryReader>,
    /// The same registry, by exact paths.
    keys: Arc<dyn KeyReader>,
}

/// How a run of `reg.exe export` ended.
enum Run {
    /// Code 0.
    Done,
    /// It could not be started.
    NotStarted,
    /// It failed.
    Failed(ExportError),
}

/// Why the own serializer writes the branch, and what it may leave out.
enum Reason {
    /// There is no other way: what cannot be read.
    NoRegExe,
    /// `reg.exe` failed so: nothing.
    Failed(ExportError),
    /// `reg.exe` has left out so many names: no more than that.
    Lost(usize),
}

/// What to export, and where to.
#[derive(Clone, Copy)]
struct Job<'a> {
    hive: RegHive,
    /// Normalized.
    key: &'a str,
    /// The file and its two parts.
    out_file: &'a Path,
    dir: &'a Path,
    name: &'a OsStr,
}

impl RegExport {
    /// Real processes and the registry of this machine.
    pub(crate) fn system() -> Self {
        Self {
            runner: Arc::new(SystemCmdRunner),
            registry: Arc::new(SystemRegistry),
            keys: Arc::new(SystemKeys),
        }
    }

    /// The given runner and registry (tests).
    #[cfg(test)]
    pub(crate) fn new(runner: Arc<dyn CmdRunner>, registry: Arc<dyn RegistryReader>) -> Self {
        Self {
            runner,
            keys: Arc::new(keys::ReaderKeys(Arc::clone(&registry))),
            registry,
        }
    }

    /// Exports `hive\key` to `out_file` with `reg.exe` from `windir`, or with the own
    /// serializer when `reg.exe` cannot be used or loses something; see
    /// [`export_registry`] for the behaviour and errors.
    pub(crate) async fn export(
        &self,
        windir: Option<&Path>,
        hive: RegHive,
        key: &str,
        out_file: &Path,
        cancel: &CancellationToken,
    ) -> Result<ExportedBranch, ExportError> {
        if cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        let key = normalize_key(key);
        if self.registry.key_state(hive, &key) == KeyState::Missing {
            return Err(ExportError::NotAvailable);
        }
        reg_file::check_root(&key)?;
        let (Some(dir), Some(name)) = (out_file.parent(), out_file.file_name()) else {
            return Err(ExportError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "registry export file has no name",
            )));
        };
        std::fs::create_dir_all(dir)?;
        let job = Job {
            hive,
            key: &key,
            out_file,
            dir,
            name,
        };

        let branch = full_key(hive, &key);
        if self.registry_tools_disabled() {
            tracing::warn!(key = %branch, "registry tools disabled by policy: own .reg serializer used");
            return self.serialize(job, Reason::NoRegExe, cancel).await;
        }
        let reg_exe = windir.map(reg_exe);
        let Some(program) = reg_exe.as_deref().and_then(Path::to_str) else {
            tracing::warn!(key = %branch, "Windows folder unknown, no reg.exe: own .reg serializer used");
            return self.serialize(job, Reason::NoRegExe, cancel).await;
        };
        let mut is_second = false;
        loop {
            match self.run_reg_exe(program, &branch, out_file, cancel).await? {
                Run::Done => {}
                Run::NotStarted => {
                    return self.serialize(job, Reason::NoRegExe, cancel).await;
                }
                // The key may have disappeared since the check above.
                Run::Failed(_) if self.registry.key_state(hive, &key) == KeyState::Missing => {
                    return Err(ExportError::NotAvailable);
                }
                Run::Failed(failure) => {
                    tracing::warn!(key = %branch, "reg.exe failed: own .reg serializer used");
                    return self.serialize(job, Reason::Failed(failure), cancel).await;
                }
            }
            let lost = self.lost(job, cancel).await?;
            if lost == 0 {
                break;
            }
            if is_second {
                tracing::warn!(key = %branch, lost, "reg.exe has left something out: own .reg serializer used");
                return self.serialize(job, Reason::Lost(lost), cancel).await;
            }
            is_second = true;
        }
        Ok(ExportedBranch {
            file: describe_file(dir, Path::new(name))?,
            is_whole: true,
        })
    }

    /// Runs `reg.exe export "<branch>" "<out_file>" /y` with a temporary folder of its own.
    /// `Err` if the export must stop.
    async fn run_reg_exe(
        &self,
        program: &str,
        branch: &str,
        out_file: &Path,
        cancel: &CancellationToken,
    ) -> Result<Run, ExportError> {
        let args: [&OsStr; 4] = [
            "export".as_ref(),
            branch.as_ref(),
            out_file.as_os_str(),
            "/y".as_ref(),
        ];
        let temp = match OwnTemp::new() {
            Ok(temp) => temp,
            Err(err) => return Ok(Run::Failed(err.into())),
        };
        let cmd = Cmd::new(program)
            .args(args)
            .env("TMP", temp.path())
            .env("TEMP", temp.path());
        match self.runner.run(cmd, cancel).await {
            Err(ExportError::Io(err)) => {
                // Missing, or not allowed to start (software restriction, AppLocker).
                tracing::warn!(key = %branch, error = %err, "reg.exe cannot be started: own .reg serializer used");
                Ok(Run::NotStarted)
            }
            Err(err) => Err(err),
            Ok(output) if output.code == 0 => Ok(Run::Done),
            Ok(output) => Ok(Run::Failed(ExportError::ProcessFailed {
                code: output.code,
                stderr: failure_text(&output),
            })),
        }
    }

    /// How much the file of `reg.exe` does not have ([`complete`]), in a blocking task.
    async fn lost(&self, job: Job<'_>, cancel: &CancellationToken) -> Result<usize, ExportError> {
        let keys = Arc::clone(&self.keys);
        let (hive, key) = (job.hive, job.key.to_owned());
        let file = job.out_file.to_path_buf();
        let cancel = cancel.clone();
        blocking(move || complete::lost(keys.as_ref(), hive, &key, &file, &cancel)).await
    }

    /// Whether the policy "Prevent access to registry editing tools" is set
    /// ([`DISABLE_REGISTRY_TOOLS`] ≠ 0 under [`POLICY_SYSTEM_KEY`] of `HKCU` or `HKLM`).
    fn registry_tools_disabled(&self) -> bool {
        [RegHive::Hkcu, RegHive::Hklm].into_iter().any(|hive| {
            self.registry
                .dword_value(hive, POLICY_SYSTEM_KEY, DISABLE_REGISTRY_TOOLS)
                .is_some_and(|value| value != 0)
        })
    }

    /// Writes the branch with the own serializer ([`reg_file`]), in a blocking task, if it
    /// leaves out no more than `reason` allows. Otherwise a failure of `reg.exe` is returned,
    /// and its file stays if there is one. Nothing is written when the export is cancelled. The
    /// new file replaces the one of `reg.exe`; if it fails while being written it is removed
    /// again, and the error is returned.
    async fn serialize(
        &self,
        job: Job<'_>,
        reason: Reason,
        cancel: &CancellationToken,
    ) -> Result<ExportedBranch, ExportError> {
        let keys = Arc::clone(&self.keys);
        let (hive, key) = (job.hive, job.key.to_owned());
        let dir = job.dir.to_path_buf();
        let name = PathBuf::from(job.name);
        let cancel = cancel.clone();
        blocking(move || {
            let made = reg_file::serialize_branch(keys.as_ref(), hive, &key, &cancel);
            let made = match (made, reason) {
                (Err(ExportError::Cancelled), _) => return Err(ExportError::Cancelled),
                (Ok(made), Reason::Failed(failure)) if made.left_out > 0 => return Err(failure),
                (Ok(made), Reason::Lost(lost)) if made.left_out > lost => None,
                (Err(err), Reason::Lost(_)) => {
                    tracing::warn!(error = %err, "own .reg serializer failed");
                    None
                }
                (made, _) => Some(made?),
            };
            let Some(made) = made else {
                return Ok(ExportedBranch {
                    file: describe_file(&dir, &name)?,
                    is_whole: false,
                });
            };
            Ok(ExportedBranch {
                file: write_file(&dir, &name, &reg_file::encode_reg_file(&made.text))?,
                is_whole: made.left_out == 0,
            })
        })
        .await
    }
}

/// Runs `work` in a blocking task.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ExportError> + Send + 'static,
) -> Result<T, ExportError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| ExportError::Io(std::io::Error::other(err.to_string())))?
}

/// `{WINDIR}\System32\reg.exe` (SPEC-06 §4.6 item 3: full path, no `PATH` lookup).
pub(crate) fn reg_exe(windir: &Path) -> PathBuf {
    windir.join("System32").join(REG_EXE)
}

/// The Windows folder of `env`, where `reg.exe` is looked up.
pub(crate) fn windir(env: &Environment) -> Option<&Path> {
    env.known_folder(KnownFolder::WinDir)
}

/// `HKCU\<key>` / `HKLM\<key>`: the branch as `reg.exe` and the warnings name it.
pub(crate) fn full_key(hive: RegHive, key: &str) -> String {
    let root = match hive {
        RegHive::Hkcu => "HKCU",
        RegHive::Hklm => "HKLM",
    };
    let key = normalize_key(key);
    if key.is_empty() {
        root.to_owned()
    } else {
        format!("{root}\\{key}")
    }
}

/// File name `slug(key).reg` that is not in `taken` yet; collisions get the suffix
/// `-2`, `-3`, ... (SPEC-06 §4.5). The name is added to `taken`.
///
/// The slug is the key lowercased, with every run of non-alphanumeric characters
/// (including `\`) replaced by `-`; an empty slug becomes `key`.
pub(crate) fn reg_file_name(key: &str, taken: &mut BTreeSet<String>) -> String {
    let base = match slug(key) {
        slug if slug.is_empty() => "key".to_owned(),
        slug => slug,
    };
    let mut name = format!("{base}.reg");
    let mut n = 2u32;
    while taken.contains(&name) {
        name = format!("{base}-{n}.reg");
        n += 1;
    }
    taken.insert(name.clone());
    name
}

/// Lowercase alphanumeric words of `key` joined by `-`.
pub(crate) fn slug(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    for c in key.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}
