//! What a backup works with (SPEC-10 §4.1).

use std::path::PathBuf;
use std::sync::Arc;

use sk_core::config::UiLanguage;
use sk_core::env::Environment;
use sk_core::events::EventSink;
use sk_core::fs::{FsScanner, PathFilter};
use sk_core::registry::RegistryReader;
use sk_core::win::elevation::ElevationBroker;
use sk_core::CancellationToken;

use crate::ExportRunner;

/// Environment and dependencies of a backup: built by `sk-engine`, fakes in tests.
#[derive(Clone)]
pub struct BackupContext {
    /// Path templates, names to keep out of the backup (SPEC-02 §3.3).
    pub env: Arc<Environment>,
    /// Enumerates the files (SPEC-03 §4.1).
    pub scanner: Arc<dyn FsScanner>,
    /// Global exclusions, the same as in the Measure phase.
    pub excludes: Arc<dyn PathFilter>,
    /// The same set after `ExcludeSet::names_only` (SPEC-03 §4.5).
    pub excludes_names_only: Arc<dyn PathFilter>,
    /// Reads the keys saved without subkeys (SPEC-02 §3.4).
    pub registry: Arc<dyn RegistryReader>,
    /// System exports (SPEC-06).
    pub exporters: Arc<dyn ExportRunner>,
    /// Exports with administrator rights (SPEC-14 §4.5).
    pub elevation: Arc<dyn ElevationBroker>,
    /// The `savekeeper-data` folder, for temporary files when the target is on the
    /// network or its path is long. The elevation helper accepts no other (SPEC-14 §4.5.3).
    pub data_dir: PathBuf,
    /// Version of the program, for `manifest.json`.
    pub app_version: String,
    /// Language of `report.html`, `config.ui.language`; `Auto` is that of Windows (§4.8).
    pub ui_language: UiLanguage,
    /// Progress and messages.
    pub events: EventSink,
    /// Cancellation of the backup.
    pub cancel: CancellationToken,
}
