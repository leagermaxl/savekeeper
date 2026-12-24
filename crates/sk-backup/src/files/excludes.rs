//! Global exclusions for one finding, by the `explicit_root` rule of SPEC-03
//! §4.5, so that the backup takes the files the Measure phase counted.

use std::path::Path;
use std::sync::Arc;

use sk_core::fs::{Exclusion, PathFilter};

/// The two filters of the backup.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Filters<'f> {
    /// All global exclusions.
    pub full: &'f Arc<dyn PathFilter>,
    /// The same without full-path exclusions.
    pub names_only: &'f Arc<dyn PathFilter>,
}

impl<'f> Filters<'f> {
    /// Whether a full-path exclusion covers `root` itself (for example Steam
    /// saves in `{PROGRAMFILES_X86}\Steam\userdata`): the finding points there
    /// explicitly, so only the name exclusions apply. The same rule as in
    /// `sk_scan::measure`; a conditional name (`bin`) does not cancel it.
    pub fn explicit_root(&self, root: &Path) -> bool {
        let name = root.file_name().unwrap_or(root.as_os_str());
        self.full.check(root, name, true) == Exclusion::Exclude
            && self.names_only.check(root, name, true) != Exclusion::Exclude
    }

    /// The filter for the walk of a finding with this `explicit_root`.
    pub fn of(&self, explicit_root: bool) -> &'f Arc<dyn PathFilter> {
        if explicit_root {
            self.names_only
        } else {
            self.full
        }
    }
}
