//! Web pages the program can open. The UI sends only a name, the addresses are here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

/// A web page known to the program (SPEC-11 §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AppLink {
    /// The project page.
    Project,
    /// Downloads of the project.
    Releases,
    /// The Ludusavi manifest.
    LudusaviManifest,
    /// License of the Ludusavi manifest.
    LudusaviLicense,
    /// License of the PCGamingWiki data.
    PcgwLicense,
}

impl AppLink {
    /// All links.
    const ALL: [Self; 5] = [
        Self::Project,
        Self::Releases,
        Self::LudusaviManifest,
        Self::LudusaviLicense,
        Self::PcgwLicense,
    ];

    /// The address in this build; `None` if the link has none.
    pub fn address(self) -> Option<String> {
        self.url(env!("CARGO_PKG_REPOSITORY"))
    }

    /// The address. `repository` is `CARGO_PKG_REPOSITORY`; while it is empty the
    /// project has no page, so there is no address.
    fn url(self, repository: &str) -> Option<String> {
        const MANIFEST: &str = "https://github.com/mtkennerly/ludusavi-manifest";
        let project = Some(repository.trim_end_matches('/')).filter(|url| !url.is_empty());
        match self {
            Self::Project => project.map(str::to_owned),
            Self::Releases => project.map(|url| format!("{url}/releases")),
            Self::LudusaviManifest => Some(MANIFEST.to_owned()),
            Self::LudusaviLicense => Some(format!("{MANIFEST}/blob/master/LICENSE")),
            Self::PcgwLicense => {
                Some("https://creativecommons.org/licenses/by-nc-sa/3.0/".to_owned())
            }
        }
    }

    /// Every link that has an address.
    pub fn addresses(repository: &str) -> BTreeMap<Self, String> {
        Self::ALL
            .into_iter()
            .filter_map(|link| Some((link, link.url(repository)?)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_project_links_without_a_repository() {
        let names: Vec<_> = AppLink::addresses("").into_keys().collect();
        assert_eq!(
            names,
            [
                AppLink::LudusaviManifest,
                AppLink::LudusaviLicense,
                AppLink::PcgwLicense
            ]
        );
    }

    #[test]
    fn project_links_come_from_the_repository() {
        for repository in ["https://example.com/sk", "https://example.com/sk/"] {
            let links = AppLink::addresses(repository);
            assert_eq!(links.len(), AppLink::ALL.len());
            assert_eq!(links[&AppLink::Project], "https://example.com/sk");
            assert_eq!(links[&AppLink::Releases], "https://example.com/sk/releases");
        }
    }

    /// The same addresses as in the attribution text (SPEC-05 FR-05-10).
    #[test]
    fn license_addresses_match_the_attribution() {
        let about = include_str!("../../src/i18n/en/about.json");
        for link in [AppLink::LudusaviLicense, AppLink::PcgwLicense] {
            let url = link.url("").unwrap();
            assert!(about.contains(&url), "{url}");
        }
    }
}
