//! Wi-Fi networks of a backup through `netsh wlan add profile` (SPEC-13 FR-13-11, §4.5).
//!
//! A profile may have a password in clear text. It is neither logged nor in an error here:
//! commands have only the path of the file, and the text of `netsh` is not given away.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::Duration;

use sk_core::env::{Environment, KnownFolder};
use sk_core::CancellationToken;

use crate::cmd::{Cmd, CmdOutput, CmdRunner, SystemCmdRunner};
use crate::error::ExportError;
use crate::exporters::wifi::{is_profile, keys, netsh_exe};
use crate::wql::{SystemWmi, WmiSource};

/// `netsh` answers in milliseconds, unless the WLAN service hangs.
const NETSH_TIMEOUT: Duration = Duration::from_secs(30);
const WMI_TIMEOUT: Duration = Duration::from_secs(10);
/// Largest profile of this computer that is read.
const MAX_PROFILE: u64 = 1 << 20;

/// `NdisPhysicalMediumWirelessLan` and `NdisPhysicalMediumNative802_11`: a list of the network
/// adapters that are there now, also without administrator rights.
const ADAPTERS: &str = "SELECT Name FROM MSFT_NetAdapter \
    WHERE NdisPhysicalMedium = 1 OR NdisPhysicalMedium = 9";
const NETWORK_NAMESPACE: &str = r"ROOT\StandardCimv2";

/// Whether this computer has a Wi-Fi adapter; `None` if Windows does not tell. Blocks for up to
/// 10 s.
pub fn has_wifi_adapter() -> Option<bool> {
    has_adapter(&SystemWmi)
}

fn has_adapter(wmi: &dyn WmiSource) -> Option<bool> {
    let adapters = wmi.query(NETWORK_NAMESPACE, ADAPTERS, WMI_TIMEOUT).ok()?;
    Some(!adapters.is_empty())
}

/// The name of the network of a profile, as `netsh` shows it. `None` if `xml` is not a profile
/// as `netsh wlan export profile` writes it: `<name>` is the first element of `<WLANProfile>`,
/// and there are no comments, `CDATA` or document types that could hide another one.
pub fn wifi_profile_name(xml: &[u8]) -> Option<String> {
    let text = keys::text(xml)?;
    if text.contains("<!") {
        return None;
    }
    let mut rest = text.trim_start();
    if let Some(declaration) = rest.strip_prefix("<?xml ") {
        rest = declaration.split_once("?>")?.1.trim_start();
    }
    let root = rest.strip_prefix("<WLANProfile")?;
    let (attributes, content) = root.split_once('>')?;
    if attributes.ends_with('/')
        || !(attributes.is_empty() || attributes.starts_with([' ', '\r', '\n', '\t']))
    {
        return None;
    }
    let (name, _) = content
        .trim_start()
        .strip_prefix("<name>")?
        .split_once("</name>")?;
    let name = unescape(name)?;
    (!name.is_empty() && !name.contains(char::is_control)).then_some(name)
}

/// Text of an element; `None` if it is not only text.
fn unescape(text: &str) -> Option<String> {
    if text.contains('<') {
        return None;
    }
    let mut parts = text.split('&');
    let mut out = parts.next()?.to_owned();
    for part in parts {
        let (entity, rest) = part.split_once(';')?;
        out.push(match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = entity.strip_prefix('#')?;
                let code = match number.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                char::from_u32(code.ok()?)?
            }
        });
        out.push_str(rest);
    }
    Some(out)
}

/// The profile without its password if that is encrypted: only the computer that has saved it
/// can read it, and Windows asks for the password if there is none. `None` if it stays as it is.
pub fn wifi_profile_without_locked_key(xml: &[u8]) -> Option<Vec<u8>> {
    keys::has_protected_key(xml)
        .then(|| keys::strip_keys(xml))
        .flatten()
}

/// Names of the networks in the folder of the WLAN service. Networks that another user of this
/// computer has added for himself, and a language Windows shows in `netsh` do not matter.
/// Nothing is started. An error if a part of the folder cannot be read.
pub fn saved_wifi_networks(env: &Environment) -> io::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let Some(data) = env.known_folder(KnownFolder::ProgramData) else {
        return Ok(names);
    };
    let interfaces = data.join("Microsoft").join("Wlansvc");
    let interfaces = interfaces.join("Profiles").join("Interfaces");
    let interfaces = match std::fs::read_dir(interfaces) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(names),
        interfaces => interfaces?,
    };
    for interface in interfaces {
        let interface = interface?;
        if !interface.file_type()?.is_dir() {
            continue;
        }
        names.extend(profile_names(&interface.path())?);
    }
    Ok(names)
}

/// Names of the networks of the profiles in `folder`.
fn profile_names(folder: &Path) -> io::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for file in std::fs::read_dir(folder)? {
        let path = file?.path();
        if is_profile(&path) && std::fs::metadata(&path)?.len() <= MAX_PROFILE {
            names.extend(wifi_profile_name(&std::fs::read(&path)?));
        }
    }
    Ok(names)
}

/// The networks of this computer that this user has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WifiNetworks {
    names: BTreeSet<String>,
    /// Lines of `netsh` that are none of the `names`. Characters that the code page of the
    /// console does not have are replaced in them.
    unclear: Vec<String>,
}

impl WifiNetworks {
    /// Whether there is a network `name`, or one that `netsh` may show like that.
    pub fn may_contain(&self, name: &str) -> bool {
        let trimmed = name.trim();
        self.names.contains(name)
            || self.names.iter().any(|other| other.trim() == trimmed)
            || self.unclear.iter().any(|line| is_shown_as(trimmed, line))
    }

    /// Adds a network.
    pub fn insert(&mut self, name: String) {
        self.names.insert(name);
    }
}

/// Whether the console may show `name` as `line`: it replaces a character it does not have with
/// a similar ASCII one or `?`, each half of an emoji on its own.
fn is_shown_as(name: &str, line: &str) -> bool {
    const REPLACEMENT: u16 = 0xFFFD;
    let is_ascii = |unit: u16| unit < 0x80;
    let (mut name, mut line) = (name.encode_utf16(), line.encode_utf16());
    loop {
        match (name.next(), line.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) if a == b || (!is_ascii(a) && (is_ascii(b) || b == REPLACEMENT)) => {
            }
            _ => return false,
        }
    }
}

/// The networks that this user has here, with the ones of this user alone. The names are read
/// from the profiles that `netsh wlan export profile` writes into `folder`, without readable
/// passwords, and from [`saved_wifi_networks`]; `netsh wlan show profiles` tells whether some
/// are missing there. `folder` is empty, and the caller removes it with everything in it.
///
/// [`ExportError::NotAvailable`] if the WLAN service does not run.
pub async fn wifi_networks(
    env: &Environment,
    folder: &Path,
    cancel: &CancellationToken,
) -> Result<WifiNetworks, ExportError> {
    networks(&SystemCmdRunner, env, folder, cancel).await
}

async fn networks(
    runner: &dyn CmdRunner,
    env: &Environment,
    folder: &Path,
    cancel: &CancellationToken,
) -> Result<WifiNetworks, ExportError> {
    let cmd = netsh(env)?.args(["wlan", "show", "profiles"]);
    let output = runner.run(cmd, cancel).await?;
    if output.code != 0 {
        return Err(ExportError::NotAvailable);
    }
    let mut target = OsString::from("folder=");
    target.push(folder);
    let cmd = netsh(env)?
        .args(["wlan", "export", "profile"])
        .args([target]);
    match runner.run(cmd, cancel).await {
        // It is also not 0 if only one of the profiles could not be written.
        Ok(output) => tracing::debug!(code = output.code, "netsh wlan export profile"),
        Err(ExportError::Cancelled) => return Err(ExportError::Cancelled),
        Err(e) => tracing::warn!(error = %e, "netsh wlan export profile"),
    }
    let mut names = BTreeSet::new();
    // What one source does not tell, the other does, or it stays unclear.
    for found in [profile_names(folder), saved_wifi_networks(env)] {
        match found {
            Ok(found) => names.extend(found),
            Err(e) => tracing::debug!(error = %e, "Wi-Fi profiles cannot be read"),
        }
    }
    let is_known = |line: &String| names.iter().any(|name| name.trim() == line);
    let unclear = listed(&output.stdout).filter(|line| !is_known(line));
    let unclear = unclear.collect();
    Ok(WifiNetworks { names, unclear })
}

/// The names in `    All User Profile     : Home`, in any language.
fn listed(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines()
        .filter_map(|line| line.split_once(':'))
        .map(|(_, name)| name.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

/// Adds the profile in `file` for this user:
/// `netsh wlan add profile filename=<file> user=current`. It would replace a profile with the
/// same name, so the caller looks at [`wifi_networks`] before. Returns the exit code, 0 is a
/// success.
///
/// The file is not checked: the caller has made it. `netsh` does not open a path of 260
/// characters or more.
pub async fn add_wifi_profile(
    env: &Environment,
    file: &Path,
    cancel: &CancellationToken,
) -> Result<i32, ExportError> {
    add_profile(&SystemCmdRunner, env, file, cancel).await
}

async fn add_profile(
    runner: &dyn CmdRunner,
    env: &Environment,
    file: &Path,
    cancel: &CancellationToken,
) -> Result<i32, ExportError> {
    let mut filename = OsString::from("filename=");
    filename.push(file);
    let cmd = netsh(env)?
        .args(["wlan", "add", "profile"])
        .args([filename])
        .args(["user=current"]);
    let CmdOutput { code, .. } = runner.run(cmd, cancel).await?;
    Ok(code)
}

fn netsh(env: &Environment) -> Result<Cmd, ExportError> {
    let exe = netsh_exe(env);
    let program = exe.as_deref().and_then(Path::to_str);
    let program = program.ok_or_else(|| {
        let message = "netsh.exe not found: the Windows folder is unknown";
        io::Error::new(ErrorKind::NotFound, message)
    })?;
    Ok(Cmd::new(program).timeout(NETSH_TIMEOUT))
}

#[cfg(test)]
mod tests;
