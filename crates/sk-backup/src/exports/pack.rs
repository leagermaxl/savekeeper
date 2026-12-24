//! Copies the files of an export from its temporary folder into the container.

use std::fs;
use std::io;
use std::path::{Component, Path};

use sk_core::model::FindingId;
use sk_core::path::to_extended;
use sk_system::ExportedFile;

use super::ExportPhase;
use crate::archive_path::export_entry;
use crate::files::{rejection, FilesError, OPEN_ONCE};
use crate::sink::{SinkEntry, SinkError};
use crate::source::{open_source, wait, with_retries, HashingReader, OpenError};
use crate::{ErrorCode, ExportFile, ManifestExport};

impl ExportPhase<'_> {
    /// Copies `files` from `out_dir` and lists the saved ones in `export`. A file that
    /// cannot be saved is recorded; `Err` if the phase must stop.
    pub(super) fn pack(
        &mut self,
        export: &mut ManifestExport,
        out_dir: &Path,
        files: &[ExportedFile],
    ) -> Result<(), FilesError> {
        for file in files {
            if self.cancel.is_cancelled() {
                return Err(FilesError::Cancelled);
            }
            self.pack_file(export, out_dir, &file.rel_path)?;
        }
        Ok(())
    }

    /// Copies one file. What the exporter says about its size and hash is not used:
    /// both are those of the bytes written.
    fn pack_file(
        &mut self,
        export: &mut ManifestExport,
        out_dir: &Path,
        rel: &Path,
    ) -> Result<(), FilesError> {
        let id = export.finding_id.clone();
        // `..` would lead out of the folder of the export.
        let inside = rel.components().all(|c| matches!(c, Component::Normal(_)));
        let archive = export_entry(&export.exporter_id, rel).filter(|_| inside);
        let Some(archive) = archive else {
            let message = "an exported file is outside the export folder".to_owned();
            self.error(&id, None, ErrorCode::NameInvalid, message);
            return Ok(());
        };
        match has_plain_folders(out_dir, rel) {
            Ok(true) => {}
            Ok(false) => {
                self.pack_error(&id, &archive.path, &OpenError::NotAFile);
                return Ok(());
            }
            Err(e) => {
                self.pack_error(&id, &archive.path, &OpenError::from_io(e));
                return Ok(());
            }
        }

        let path = out_dir.join(rel);
        let cancel = self.cancel;
        let copied = with_retries(self.retry, &mut |delay| wait(delay, cancel), &mut || {
            // Opens a link itself and refuses it by the opened handle.
            let mut file = open_source(&path, &OPEN_ONCE, cancel)?;
            let entry = SinkEntry {
                archive_path: &archive.path,
                size_hint: file.meta().size,
                mtime: file.meta().mtime,
                ctime: None,
                attributes: &[],
                last: false,
            };
            let reader = self.progress.reader(&mut file, &export.exporter_id);
            let mut content = HashingReader::new(reader);
            match self.sink.add_file(&entry, &mut content, cancel) {
                Ok(_) => Ok(Ok(content.finish())),
                Err(SinkError::Source(e)) => Err(OpenError::from_io(e)),
                Err(e) => Ok(Err(e)),
            }
        });
        let hashed = match copied {
            Ok(Ok(hashed)) => hashed,
            Ok(Err(e)) => {
                let message = rejection(e)?;
                self.error(&id, None, ErrorCode::NameInvalid, message);
                return Ok(());
            }
            Err(OpenError::Cancelled) => return Err(FilesError::Cancelled),
            Err(e) => {
                self.pack_error(&id, &archive.path, &e);
                return Ok(());
            }
        };
        let outcome = self.state.outcome(&id);
        outcome.files += 1;
        outcome.bytes += hashed.bytes;
        self.progress.part_done(hashed.bytes, &export.exporter_id);
        export.files.push(ExportFile {
            archive_path: archive.path,
            original_name: archive.original_name,
            size: hashed.bytes,
            blake3: hashed.blake3,
        });
        Ok(())
    }

    /// Records a file of an export that could not be read back.
    fn pack_error(&mut self, id: &FindingId, archive_path: &str, e: &OpenError) {
        // `locked[]` and `cloud_only` are about files of the user, not about ours.
        let code = match e {
            OpenError::Locked(_) | OpenError::CloudOnly => ErrorCode::Io,
            _ => e.code(),
        };
        self.error(id, None, code, format!("{archive_path}: {e}"));
    }
}

/// Whether `out_dir` and the folders of `rel` in it are folders, not links to some.
fn has_plain_folders(out_dir: &Path, rel: &Path) -> io::Result<bool> {
    let mut folder = out_dir.to_path_buf();
    let mut names = rel.parent().unwrap_or(Path::new("")).components();
    loop {
        if !fs::symlink_metadata(to_extended(&folder))?.is_dir() {
            return Ok(false);
        }
        match names.next() {
            Some(name) => folder.push(name),
            None => return Ok(true),
        }
    }
}
