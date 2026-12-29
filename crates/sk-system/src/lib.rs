//! System exports: winget, registry, Wi-Fi, drivers and more (SPEC-06).
//!
//! Each export is a [`SystemExporter`]. During a scan exporters only [`detect`] their
//! availability and [`plan`] a `Target::SystemExport` finding; the export itself
//! ([`run`]) is executed by the backup (SPEC-10) and writes only into the given
//! target directory (principle P1). [`registry`] lists all exporters of SPEC-06 §4.3.
//! [`SystemCollector`] runs detection and planning of all exporters in the scan.
//! [`enrich`] (or [`enrich_with_registry`]) fills `Environment.installed_programs` in the
//! Environment phase (§4.4).
//! [`export_registry`] exports a registry branch to a `.reg` file (§4.5),
//! [`reg_values_file`] builds one with the values of a single key. The restore (SPEC-13 §4.4)
//! makes its own files with [`reg_keys_file`] and imports them with [`import_registry`]; it
//! installs programs with [`Winget`] and adds networks with [`add_wifi_profile`] (§4.5).
//!
//! [`detect`]: SystemExporter::detect
//! [`plan`]: SystemExporter::plan
//! [`run`]: SystemExporter::run

mod cmd;
mod collector;
mod error;
mod exporter;
mod exporters;
mod installed;
mod reg_export;
mod registry;
mod restore;
mod wql;

pub use cmd::{block_on, Cmd, CmdOutput, OutputEncoding, DEFAULT_TIMEOUT, OUTPUT_LIMIT};
pub use collector::SystemCollector;
pub use error::ExportError;
pub use exporter::{
    Availability, ExportContext, ExportResult, ExportedFile, RestoreHint, SystemExporter,
};
pub use installed::{enrich, enrich_with_registry};
pub use reg_export::{
    export_registry, import_registry, reg_keys_file, reg_values_file, ExportedBranch,
    ExportedValues,
};
pub use registry::{exporter, registry};
pub use restore::{
    add_wifi_profile, has_wifi_adapter, installed_packages, program_list, saved_wifi_networks,
    wifi_networks, wifi_profile_name, wifi_profile_without_locked_key, ListedProgram, PackageId,
    WifiNetworks, Winget, WingetError, WingetSource,
};
/// The `system` configuration section (SPEC-01 §4.8.2), defined in `sk-core`.
pub use sk_core::config::SystemConfig;
