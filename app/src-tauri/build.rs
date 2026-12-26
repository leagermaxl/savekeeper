//! Tauri build script: config, capabilities and the Windows resources of the exe.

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
    let manifest = tauri_build::AppManifest::new().commands(commands.leak());
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))?;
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
