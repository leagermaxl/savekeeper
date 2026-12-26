//! Updating the cached manifest on request (SPEC-05 FR-05-01, SPEC-11 §4.16).

use sk_core::CancellationToken;
use time::OffsetDateTime;

use super::{ManifestStore, Refresh, RefreshError, UpdateOutcome};
use crate::GamesError;

impl ManifestStore {
    /// Downloads the manifest now, regardless of `auto_update` and the
    /// interval (CLI `manifest update`). `force` sends no `If-None-Match`, so
    /// the file is downloaded even when the cached `ETag` is current.
    ///
    /// # Errors
    /// [`GamesError::Io`] when a valid download cannot be written to the
    /// cache. Network and parse failures are [`UpdateOutcome::Failed`]; a
    /// failure to save the etag or the index is kept as an issue
    /// (`issue.games.manifest_cache_failed`).
    pub async fn update(&self, force: bool) -> Result<UpdateOutcome, GamesError> {
        self.update_or_cancel(force, &CancellationToken::new())
            .await
    }

    /// [`ManifestStore::update`] that `cancel` stops while it is downloading. A finished
    /// download is still stored, and the call returns only after that: then nobody writes
    /// into the cache any more. Dropping the future of `update` does not wait for it.
    ///
    /// # Errors
    /// [`GamesError::Cancelled`] when `cancel` fired in time, the cache is unchanged;
    /// otherwise as `update`.
    pub async fn update_or_cancel(
        &self,
        force: bool,
        cancel: &CancellationToken,
    ) -> Result<UpdateOutcome, GamesError> {
        match self.refresh(force, cancel).await {
            Ok(Refresh::Updated(d)) => {
                if let Some(e) = d.unsaved {
                    return Err(GamesError::Io(e));
                }
                d.cache_errors
                    .into_iter()
                    .for_each(|r| self.cache_failed(r));
                Ok(UpdateOutcome::Updated {
                    games: d.manifest.meta.games,
                })
            }
            Ok(Refresh::NotModified) => Ok(UpdateOutcome::NotModified),
            Err(RefreshError::Offline(reason) | RefreshError::Invalid(reason)) => {
                Ok(UpdateOutcome::Failed {
                    reason,
                    fallback: self.fallback_source(),
                })
            }
            Err(RefreshError::Io(e)) => Err(GamesError::Io(e)),
            Err(RefreshError::Cancelled) => Err(GamesError::Cancelled),
        }
    }

    /// When the server was last asked for the cached manifest: at a download or a
    /// `304 Not Modified`. `None` without a cache.
    pub fn checked_at(&self) -> Option<OffsetDateTime> {
        self.last_check().map(OffsetDateTime::from)
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
