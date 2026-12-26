//! Tauri build script: config, capabilities and the Windows resources of the exe.

/// Commands of the app. Each needs `allow-<command>` in `capabilities/main.json`: with this
/// list Tauri denies every command that no capability allows (SPEC-11 §4.8).
const COMMANDS: &[&str] = &["app_info"];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    if let Err(error) =
        tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
    {
        println!("cargo::error={error:#}");
    }
}
