//! The built-in example of what the model sees (SPEC-08 §4.8, SPEC-11
//! §4.16): shown in the settings when there is no scan with unknown folders.

use crate::ClassifyItem;

/// Synthetic folders, not of any user.
const EXAMPLE_ITEMS_JSON: &str = include_str!("../data/example_items.json");

/// [`PREVIEW_SAMPLE_ITEMS`](crate::PREVIEW_SAMPLE_ITEMS) made-up folders in
/// the order of a request, without content peek. The UI shows them through
/// [`item_for_prompt`](crate::item_for_prompt). Empty (with a log line) if the
/// built-in data does not parse, which the unit tests rule out.
pub fn example_items() -> Vec<ClassifyItem> {
    serde_json::from_str(EXAMPLE_ITEMS_JSON).unwrap_or_else(|error| {
        tracing::warn!(%error, "example_items.json not parsed");
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use sk_core::env::Environment;
    use sk_core::model::{FindingId, Target};
    use sk_core::template::PathTemplate;

    use super::*;
    use crate::{final_check, item_for_prompt, PREVIEW_SAMPLE_ITEMS};

    fn id_of(root: PathTemplate) -> FindingId {
        FindingId::for_target(&Target::FileSet {
            root,
            resolved: PathBuf::new(),
            include: vec![],
            exclude: vec![],
        })
    }

    #[test]
    fn the_example_could_be_sent() {
        let items = example_items();
        assert_eq!(items.len(), PREVIEW_SAMPLE_ITEMS);
        let env = Environment::fake(Path::new(r"C:\fake"));
        for item in &items {
            assert_eq!(
                final_check(&item_for_prompt(item).to_string(), &env),
                Ok(())
            );
            assert!(item.peek.is_empty() && item.hint.is_none());
        }
        let shown: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        let ids: Vec<FindingId> = items
            .iter()
            .map(|i| id_of(i.summary.path.clone()))
            .collect();
        assert_eq!(shown, ids.iter().map(FindingId::as_str).collect::<Vec<_>>());
        assert!(items.is_sorted_by(|a, b| a.summary.path < b.summary.path));
    }
}
