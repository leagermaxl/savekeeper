//! Tauri build script: config, capabilities and the Windows resources of the exe.

#[path = "windows/resources.rs"]
mod resources;

use std::error::Error;

/// Everything the main window may call (SPEC-11 §4.8).
const CAPABILITY: &str = "capabilities/main.json";

fn main() {
    if let Err(error) = build() {
        println!("cargo::error={error:#}");
    }
}

fn build() -> Result<(), Box<dyn Error>> {
    let commands: Vec<&str> = allowed_commands(&std::fs::read_to_string(CAPABILITY)?)?
        .into_iter()
        .map(|command| &*command.leak())
        .collect();
    // `tauri-build` has no setting for a version text that is not SemVer. Its VERSIONINFO starts
    // from this variable (the numbers from `CARGO_PKG_VERSION_MAJOR` and so on), nothing else
    // of it reads the variable.
    std::env::set_var("CARGO_PKG_VERSION", resources::version()?);
    let windows = tauri_build::WindowsAttributes::new()
        .app_manifest(resources::manifest(true)?)
        .window_icon_path(resources::icon()?);
    let commands = tauri_build::AppManifest::new().commands(commands.leak());
    let attributes = tauri_build::Attributes::new()
        .app_manifest(commands)
        .windows_attributes(windows);
    tauri_build::try_build(attributes)?;
    Ok(())
}

/// Commands of the app that `capability` allows with `allow-<command>`. Tauri generates these
/// permissions from the list. A test compares it with the commands that exist.
fn allowed_commands(capability: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let capability: serde_json::Value = serde_json::from_str(capability)?;
    let commands: Vec<String> = capability["permissions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|permission| permission.as_str()?.strip_prefix("allow-"))
        .map(|command| command.replace('-', "_"))
        .collect();
    if commands.is_empty() {
        // Without a list Tauri allows every command of the app.
        return Err(format!("{CAPABILITY} allows no command of the app").into());
    }
    Ok(commands)
}
