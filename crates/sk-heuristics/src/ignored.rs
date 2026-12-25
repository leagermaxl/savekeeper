//! `scan.ignored_templates` (FR-07-10): the folders the user hid with "Ignore"
//! (SPEC-11 §4.13).
//!
//! The collector claims them before the first heuristic runs, so they give no
//! findings and become `exclude` globs of the folders around them. The rules,
//! the games and the system exports ran earlier and do not see the list.

use std::collections::BTreeMap;

use sk_core::env::Environment;
use sk_core::model::{IssueSeverity, ScanIssue};
use sk_core::path::PathSet;
use sk_core::privacy::redact;
use sk_core::template::{PathTemplate, ResolveContext};

use crate::collector::COLLECTOR_ID;

#[cfg(test)]
#[path = "ignored_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ignored_partial_tests.rs"]
mod partial_tests;

/// Issue: an entry of `scan.ignored_templates` is not a path template
/// (`{error}`); it is skipped, the other entries work.
pub(crate) const ISSUE_BAD_TEMPLATE: &str = "heuristic.bad_ignored_template";

/// The folders of `templates` on this machine and a warning for every entry
/// that is not the template of an absolute path. A valid template without a
/// value here (`{ONEDRIVE}` without OneDrive) gives nothing: the config may
/// come from another PC.
pub(crate) fn ignored_paths(templates: &[String], env: &Environment) -> (PathSet, Vec<ScanIssue>) {
    let mut paths = PathSet::new();
    let mut issues = Vec::new();
    for text in templates {
        match PathTemplate::parse(text) {
            Ok(template) => {
                for path in template.resolve(env, &ResolveContext::default()) {
                    // A relative path never names a folder of the scan.
                    if path.is_absolute() {
                        paths.insert(path);
                    } else {
                        issues.push(bad_template(text, "not an absolute path", env));
                    }
                }
            }
            Err(err) => issues.push(bad_template(text, &err.to_string(), env)),
        }
    }
    (paths, issues)
}

fn bad_template(text: &str, error: &str, env: &Environment) -> ScanIssue {
    ScanIssue {
        severity: IssueSeverity::Warning,
        source: COLLECTOR_ID.to_owned(),
        path: Some(redact(text, env)),
        message_key: ISSUE_BAD_TEMPLATE.to_owned(),
        message_args: BTreeMap::from([("error".to_owned(), redact(error, env))]),
    }
}
