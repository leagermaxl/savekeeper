//! Windows resources of `savekeeper-cli.exe`: application manifest, VERSIONINFO
//! and icon (SPEC-14 §4.2, §4.11). `tauri-build` does the same for `savekeeper.exe`.

#[path = "../../app/src-tauri/windows/resources.rs"]
mod resources;

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    // The target, not the computer that builds.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    let version = resources::version()?;
    let mut exe = tauri_winres::WindowsResource::new();
    // FILEVERSION and PRODUCTVERSION (numbers) come from the version of the package.
    exe.set("FileVersion", &version)
        .set("ProductVersion", &version)
        .set("ProductName", "SaveKeeper")
        .set("FileDescription", "SaveKeeper command line")
        // The same as `bundle` in tauri.conf.json; a test checks both programs.
        .set("CompanyName", "Max Lyubchenko")
        .set("LegalCopyright", "Copyright (c) 2026 Max Lyubchenko")
        .set("OriginalFilename", "savekeeper-cli.exe")
        .set_manifest(&resources::manifest(false)?)
        .set_icon(&resources::icon()?.to_string_lossy());
    exe.compile()?;
    Ok(())
}
