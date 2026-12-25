//! Expected findings of the profiles: `fixtures/expected/<name>.findings.yaml`
//! (SPEC-12 §4.3), the golden list of the pipeline recall tests.

use std::fs;

use serde::Deserialize;
use sk_core::model::{Category, Finding, Target};
use sk_core::template::PathTemplate;

use crate::materialize::fixtures_dir;

/// One expected finding.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedFinding {
    /// Template of the target: the root of a file set or a single file.
    pub path: PathTemplate,
    /// Category of the finding.
    pub category: Category,
    /// `app.id`; absent: the application is not checked.
    #[serde(default)]
    pub app: Option<String>,
    /// Why the program does not give this finding yet; absent: it must.
    #[serde(default)]
    pub known_gap: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectedFile {
    findings: Vec<ExpectedFinding>,
}

impl ExpectedFinding {
    /// Whether `finding` is this one: the same template, category and app id.
    /// `include`/`exclude` are not compared.
    pub fn matches(&self, finding: &Finding) -> bool {
        let template = match &finding.target {
            Target::FileSet { root, .. } => root,
            Target::File { path, .. } => path,
            Target::Registry { .. } | Target::SystemExport { .. } => return false,
        };
        let app = finding.app.as_ref().map(|a| a.id.as_str());
        *template == self.path
            && finding.category == self.category
            && (self.app.is_none() || self.app.as_deref() == app)
    }
}

/// Reads `fixtures/expected/<name>.findings.yaml`; panics with the error text.
pub fn expected_findings(name: &str) -> Vec<ExpectedFinding> {
    let file = fixtures_dir()
        .join("expected")
        .join(format!("{name}.findings.yaml"));
    fs::read_to_string(&file)
        .map_err(|e| e.to_string())
        .and_then(|src| serde_saphyr::from_str::<ExpectedFile>(&src).map_err(|e| e.to_string()))
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", file.display()))
        .findings
}
