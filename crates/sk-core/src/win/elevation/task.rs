//! The task file `savekeeper-data/elevation/<uuid>.json` (SPEC-14 §4.5.2).

use std::path::Path;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use super::ElevatedTask;

/// Version of the format.
const SCHEMA_VERSION: u32 = 1;

/// Largest accepted task file: one path and a few fixed fields.
pub(super) const MAX_BYTES: u64 = 256 * 1024;

/// The helper refuses older tasks.
const MAX_AGE: Duration = Duration::seconds(120);

/// Tolerated difference when the clock is set back a little between the two processes.
const MAX_SKEW: Duration = Duration::seconds(5);

/// Bytes of the nonce before base64.
pub(super) const NONCE_BYTES: usize = 32;

/// Why the helper does not run a task. The texts hold no paths: they go to the log.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(super) enum Refusal {
    #[error("the pipe name is not valid")]
    PipeName,
    #[error("no program serves the pipe")]
    NoPipe,
    /// Not a refusal of the task: the exit code is that of a cancelled one.
    #[error("the caller has ended")]
    CallerEnded,
    #[error("the caller cannot be checked: {0}")]
    Caller(String),
    #[error("the caller is another program")]
    ForeignCaller,
    #[error("the task file is not in the data folder")]
    TaskFileLocation,
    #[error("the task file cannot be read: {0}")]
    TaskFile(String),
    #[error("the task is not valid: {0}")]
    Format(String),
    #[error("unsupported task version {0}")]
    Version(u32),
    #[error("the nonce is not valid")]
    Nonce,
    #[error("the task is too old")]
    Expired,
    #[error("the task is from the future")]
    FromFuture,
    #[error("the task names another parent process")]
    Parent,
    #[error("unknown task")]
    UnknownTask,
    #[error("the helper has no administrator rights")]
    NotElevated,
    #[error("the path is not a plain absolute path")]
    PathForm,
    #[error("the path is outside the allowed folders")]
    PathRoot,
    #[error("the folder cannot be opened by the caller: {0}")]
    Folder(String),
    #[error("the path goes through a link or a substituted drive")]
    PathLink,
    #[error("the folder is not empty")]
    NotEmpty,
    #[error("the folder has no *.inf files")]
    NoInf,
    #[error("the staging folder cannot be created: {0}")]
    Staging(String),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TaskFile {
    schema_version: u32,
    pub(super) nonce: String,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    parent_pid: u32,
    task: String,
    params: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportParams {
    out_dir: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreParams {
    dir: String,
}

#[cfg(test)]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoopParams {
    hang: bool,
}

#[cfg(test)]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FakeExportParams {
    out_dir: String,
    staging: String,
    stuck: String,
}

impl TaskFile {
    /// The file of `task`, created now by the process `parent_pid`. Fails for a path that
    /// is not UTF-8.
    pub(super) fn new(
        task: &ElevatedTask,
        nonce: String,
        created_at: OffsetDateTime,
        parent_pid: u32,
    ) -> Result<Self, Refusal> {
        let text = |path: &Path| path.to_str().map(str::to_owned).ok_or(Refusal::PathForm);
        let (name, params) = match task {
            ElevatedTask::ExportDrivers { out_dir } => (
                "export_drivers",
                serde_json::to_value(ExportParams {
                    out_dir: text(out_dir)?,
                }),
            ),
            ElevatedTask::RestoreDrivers { dir } => (
                "restore_drivers",
                serde_json::to_value(RestoreParams { dir: text(dir)? }),
            ),
            #[cfg(test)]
            ElevatedTask::Noop { hang } => {
                ("noop", serde_json::to_value(NoopParams { hang: *hang }))
            }
            #[cfg(test)]
            ElevatedTask::FakeExport {
                out_dir,
                staging,
                stuck,
            } => (
                "fake_export",
                serde_json::to_value(FakeExportParams {
                    out_dir: text(out_dir)?,
                    staging: text(staging)?,
                    stuck: text(stuck)?,
                }),
            ),
        };
        Ok(Self {
            schema_version: SCHEMA_VERSION,
            nonce,
            created_at,
            parent_pid,
            task: name.to_owned(),
            params: params.map_err(|e| Refusal::Format(e.to_string()))?,
        })
    }

    /// Reads the fields and checks the version and the form of the nonce.
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, Refusal> {
        // The error of serde may quote the input; its position is enough.
        let file: Self = serde_json::from_slice(bytes)
            .map_err(|e| Refusal::Format(format!("line {} column {}", e.line(), e.column())))?;
        if file.schema_version != SCHEMA_VERSION {
            return Err(Refusal::Version(file.schema_version));
        }
        if !is_nonce(&file.nonce) {
            return Err(Refusal::Nonce);
        }
        Ok(file)
    }

    /// Checks the age and the parent, and returns the task if it is in the list of
    /// SPEC-14 §4.5.3. `caller_pid` is the process that really serves the pipe.
    pub(super) fn check(
        &self,
        now: OffsetDateTime,
        caller_pid: u32,
    ) -> Result<ElevatedTask, Refusal> {
        let age = now - self.created_at;
        if age > MAX_AGE {
            return Err(Refusal::Expired);
        }
        if age < -MAX_SKEW {
            return Err(Refusal::FromFuture);
        }
        if self.parent_pid != caller_pid {
            return Err(Refusal::Parent);
        }
        match self.task.as_str() {
            "export_drivers" => self.params(|p: ExportParams| ElevatedTask::ExportDrivers {
                out_dir: p.out_dir.into(),
            }),
            "restore_drivers" => {
                self.params(|p: RestoreParams| ElevatedTask::RestoreDrivers { dir: p.dir.into() })
            }
            #[cfg(test)]
            "noop" => self.params(|p: NoopParams| ElevatedTask::Noop { hang: p.hang }),
            #[cfg(test)]
            "fake_export" => self.params(|p: FakeExportParams| ElevatedTask::FakeExport {
                out_dir: p.out_dir.into(),
                staging: p.staging.into(),
                stuck: p.stuck.into(),
            }),
            _ => Err(Refusal::UnknownTask),
        }
    }

    fn params<P: serde::de::DeserializeOwned>(
        &self,
        task: impl FnOnce(P) -> ElevatedTask,
    ) -> Result<ElevatedTask, Refusal> {
        serde_json::from_value(self.params.clone())
            .map(task)
            .map_err(|_| Refusal::Format("params".to_owned()))
    }
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub(super) fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            if i <= chunk.len() {
                let index = bits >> (18 - 6 * i) & 0x3F;
                out.push(char::from(ALPHABET[index as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Whether `text` has the form of [`NONCE_BYTES`] bytes in base64.
fn is_nonce(text: &str) -> bool {
    text.len() == NONCE_BYTES.div_ceil(3) * 4
        && text
            .strip_suffix('=')
            .is_some_and(|body| body.bytes().all(|b| ALPHABET.contains(&b)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use time::macros::datetime;

    const NOW: OffsetDateTime = datetime!(2026-09-28 14:31:00 UTC);
    const PID: u32 = 4312;

    fn valid() -> Value {
        json!({
            "schema_version": 1,
            "nonce": base64(&[7; NONCE_BYTES]),
            "created_at": "2026-09-28T14:31:00Z",
            "parent_pid": PID,
            "task": "export_drivers",
            "params": { "out_dir": r"E:\B\S.partial\system\drivers" }
        })
    }

    fn check_at(json: &Value, now: OffsetDateTime) -> Result<ElevatedTask, Refusal> {
        TaskFile::parse(json.to_string().as_bytes())?.check(now, PID)
    }

    /// The valid file with one field changed.
    fn with(field: &str, value: Value) -> Result<ElevatedTask, Refusal> {
        let mut json = valid();
        json[field] = value;
        check_at(&json, NOW)
    }

    #[test]
    fn valid_tasks() {
        assert_eq!(
            check_at(&valid(), NOW),
            Ok(ElevatedTask::ExportDrivers {
                out_dir: r"E:\B\S.partial\system\drivers".into()
            })
        );
        let mut restore = valid();
        restore["task"] = json!("restore_drivers");
        restore["params"] = json!({ "dir": r"E:\B\S\system\drivers" });
        assert_eq!(
            check_at(&restore, NOW),
            Ok(ElevatedTask::RestoreDrivers {
                dir: r"E:\B\S\system\drivers".into()
            })
        );
    }

    #[test]
    fn written_files_are_read_back() {
        for task in [
            ElevatedTask::ExportDrivers {
                out_dir: r"D:\Бэкап.partial\d".into(),
            },
            ElevatedTask::RestoreDrivers {
                dir: r"D:\b\system\drivers".into(),
            },
            ElevatedTask::Noop { hang: true },
        ] {
            let file = TaskFile::new(&task, base64(&[1; NONCE_BYTES]), NOW, PID).unwrap();
            let bytes = serde_json::to_vec(&file).unwrap();
            let read = TaskFile::parse(&bytes).unwrap();
            assert_eq!(read.nonce, file.nonce);
            assert_eq!(read.check(NOW, PID), Ok(task));
        }
    }

    #[test]
    fn age_is_limited() {
        let at = |seconds| check_at(&valid(), NOW + Duration::seconds(seconds));
        assert!(at(0).is_ok());
        assert!(at(120).is_ok());
        assert_eq!(at(121), Err(Refusal::Expired));
        assert!(at(-5).is_ok());
        assert_eq!(at(-6), Err(Refusal::FromFuture));
    }

    #[test]
    fn unknown_tasks_are_refused() {
        for name in ["", "export_system_info", "EXPORT_DRIVERS", "cmd"] {
            assert_eq!(with("task", json!(name)), Err(Refusal::UnknownTask));
        }
    }

    #[test]
    fn wrong_nonce_version_and_parent_are_refused() {
        for nonce in [
            String::new(),
            base64(&[7; 31]),
            base64(&[7; 33]),
            "?".repeat(43) + "=",
            "я".repeat(22),
        ] {
            assert_eq!(with("nonce", json!(nonce)), Err(Refusal::Nonce));
        }
        assert_eq!(with("schema_version", json!(2)), Err(Refusal::Version(2)));
        assert_eq!(with("parent_pid", json!(PID + 1)), Err(Refusal::Parent));
    }

    #[test]
    fn unexpected_fields_and_types_are_refused() {
        for (field, value) in [
            ("exe", json!("cmd.exe")),
            ("created_at", json!("yesterday")),
            ("parent_pid", json!(-1)),
            ("params", json!({})),
            ("params", json!(null)),
            ("params", json!({ "dir": "x" })),
            ("params", json!({ "out_dir": "x", "args": ["/x"] })),
            ("params", json!({ "out_dir": 5 })),
        ] {
            let result = with(field, value.clone());
            assert!(
                matches!(result, Err(Refusal::Format(_))),
                "{field}: {value}"
            );
        }
        for bytes in [&b""[..], b"{}", b"[]", b"\xff\xfe"] {
            assert!(matches!(TaskFile::parse(bytes), Err(Refusal::Format(_))));
        }
    }

    #[test]
    fn base64_vectors() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
        assert_eq!(base64(&[0xFB, 0xFF]), "+/8=");
        assert!(is_nonce(&base64(&[0xFF; NONCE_BYTES])));
    }
}
