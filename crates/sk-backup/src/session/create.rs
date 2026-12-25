//! The start of a session: the request is checked and the empty files are created
//! (FR-10-03, FR-10-07, SPEC-10 §4.3).

use std::io::{self, ErrorKind};
use std::sync::Arc;

use sk_core::config::BackupFormat;
use sk_core::model::Target;
use time::OffsetDateTime;
use uuid::Uuid;

use super::backup_log::Timeline;
use super::names::Names;
use super::owned::{Kind, Owned};
use super::{temp, BackupContext, BackupSession, Tools};
use crate::encrypt::{is_long_enough, MIN_PASSPHRASE_CHARS};
use crate::estimate::required_space;
use crate::files::{EntryLog, FilesState, Progress};
use crate::sink::{ArchiveSink, DirSink, SinkError, ZipSink};
use crate::{estimate, BackupError, BackupRequest, FsKind};

impl BackupSession {
    /// Checks the request and creates the empty `.partial`.
    pub(super) fn create(
        request: BackupRequest,
        ctx: &BackupContext,
        tools: &Tools<'_>,
    ) -> Result<Self, BackupError> {
        // Before anything is created (§4.7).
        if let Some(passphrase) = &request.options.encryption {
            if !is_long_enough(passphrase) {
                return Err(BackupError::PassphraseTooShort {
                    min_chars: MIN_PASSPHRASE_CHARS,
                });
            }
        }
        let estimate = estimate(&request)?;
        if !estimate.blockers.is_empty() {
            return Err(BackupError::Blocked {
                blockers: estimate.blockers,
            });
        }
        if ctx.cancel.is_cancelled() {
            return Err(BackupError::Cancelled { partial: None });
        }
        let awake = (tools.keep_awake)();
        let names = Names::new(
            &request.target.parent_dir,
            &request.target.name,
            request.options.format,
            &ctx.env.machine_name,
        )
        .encrypted(request.options.encryption.is_some());
        let created_at = OffsetDateTime::now_utc();
        let target_error = |source| BackupError::Target {
            path: names.parent.clone(),
            source,
        };
        let files = create_files(&names, &request, ctx).map_err(target_error)?;
        let mut session = Self {
            sink: Some((tools.wrap)(files.sink)),
            log: Some(files.log),
            journal: files.journal,
            partial: files.partial,
            temp: None,
            temp_error: None,
            number: files.number,
            names,
            env: Arc::clone(&ctx.env),
            app_version: ctx.app_version.clone(),
            backup_id: Uuid::new_v4(),
            created_at,
            required_bytes: required_space(&estimate, &request.options),
            progress: Progress::new(
                ctx.events.clone(),
                estimate.total_bytes,
                estimate.file_count,
            ),
            state: FilesState::default(),
            service_files: Vec::new(),
            timeline: Timeline::default(),
            completing: false,
            finishing: false,
            broken: None,
            #[cfg(test)]
            before_manifest: None,
            #[cfg(test)]
            on_step: None,
            request,
            awake: None,
        };
        session.log_start(&estimate);
        match awake {
            Ok(awake) => session.awake = Some(awake),
            Err(e) => session.log_no_awake(&e),
        }
        session.create_temp(ctx, estimate.fs_kind == FsKind::Network);
        Ok(session)
    }

    /// Creates the temporary folder if a finding needs it; without it those fail (P7).
    fn create_temp(&mut self, ctx: &BackupContext, remote: bool) {
        let needs_temp = |target: &Target| {
            matches!(
                target,
                Target::SystemExport { .. }
                    | Target::Registry {
                        recursive: true,
                        ..
                    }
            )
        };
        let (findings, selection) = (&self.request.report.findings, &self.request.selection);
        if !findings
            .iter()
            .any(|f| selection.contains(&f.id) && needs_temp(&f.target))
        {
            return;
        }
        let name = self.names.numbered(self.number);
        let created = temp::create(&self.names.parent, remote, &name, &ctx.data_dir);
        self.temp = created
            .ok()
            .map(|path| Owned::new(path, Kind::Folder, &ctx.env, &ctx.events).hold());
    }
}

/// The empty `.partial` and the journal, open.
struct NewFiles {
    sink: Box<dyn ArchiveSink>,
    log: EntryLog,
    journal: Owned,
    partial: Owned,
    number: u32,
}

/// Creates them under the first free number; what an earlier run left stays (§5).
fn create_files(names: &Names, req: &BackupRequest, ctx: &BackupContext) -> io::Result<NewFiles> {
    let options = &req.options;
    let mut number = 0;
    loop {
        number += 1;
        if !names.are_free(number) {
            continue;
        }
        let path = names.partial(number);
        let created: Result<(Box<dyn ArchiveSink>, _), SinkError> = match options.format {
            BackupFormat::Zip => ZipSink::create(&path, options.compression_level)
                .map(|sink| (Box::new(sink) as _, Kind::File)),
            BackupFormat::Dir => {
                DirSink::create(&path).map(|sink| (Box::new(sink) as _, Kind::Folder))
            }
        };
        let (sink, kind) = match created {
            Ok(created) => created,
            // Taken since the check.
            Err(SinkError::Target(e)) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(SinkError::Target(e)) => return Err(e),
            Err(e) => return Err(io::Error::other(e)),
        };
        let mut partial = Owned::new(path, kind, &ctx.env, &ctx.events);
        let path = names.journal(number);
        let log = match EntryLog::create(&path) {
            Ok(log) => log,
            Err(e) => {
                drop(sink);
                partial.remove()?;
                if e.kind() == ErrorKind::AlreadyExists {
                    continue;
                }
                return Err(e);
            }
        };
        let mut journal = Owned::new(path, Kind::File, &ctx.env, &ctx.events);
        if options.format == BackupFormat::Dir {
            // Goes away with the folder it is in.
            journal.keep();
        }
        if options.keep_partial_on_cancel {
            journal.keep();
            partial.keep();
        }
        return Ok(NewFiles {
            sink,
            log,
            journal,
            partial,
            number,
        });
    }
}
