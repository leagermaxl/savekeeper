//! The error of every Tauri command.

use std::collections::BTreeMap;

use serde::Serialize;
use specta::Type;

/// What a failed command returns to the UI (SPEC-11 §4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct CmdError {
    /// Stable code, e.g. `busy`.
    pub code: String,
    /// i18n key of the text: `error.<code>`.
    pub message_key: String,
    /// Arguments of the text.
    pub args: BTreeMap<String, String>,
    /// The record in the Journal (SPEC-11 §4.17); expected refusals have none.
    pub journal_id: Option<String>,
}

impl CmdError {
    /// The error `code` with the text `error.<code>`.
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_owned(),
            message_key: format!("error.{code}"),
            args: BTreeMap::new(),
            journal_id: None,
        }
    }

    /// Adds an argument of the text.
    pub fn with_arg(mut self, name: &str, value: impl Into<String>) -> Self {
        self.args.insert(name.to_owned(), value.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_for_the_ui() {
        let error = CmdError::new("no_data_dir").with_arg("error", "denied");
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "code": "no_data_dir",
                "message_key": "error.no_data_dir",
                "args": { "error": "denied" },
                "journal_id": null,
            })
        );
    }
}
