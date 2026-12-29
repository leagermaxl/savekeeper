//! Tests of the helpers shared by the exporters.

use std::io::{self, Read};

use sk_core::env::Environment;
use sk_core::model::RegHive;
use sk_core::registry::{MemRegistry, RegistryReader};
use sk_core::CancellationToken;

use super::partial::{Partial, ISSUE_FILE_COPY_FAILED, ISSUE_INCOMPLETE};
use super::source::RealSourceFs;
use super::test_util::{files_under, reg_runner, run_export, temp_dir};
use super::*;
use crate::error::ExportError;
use crate::exporter::RestoreHint;
use crate::reg_export::RegExport;

/// A source that yields some bytes, then fails, like a cloud-only placeholder whose
/// download stops or a disk read error.
struct FailingReader {
    sent: bool,
}

impl Read for FailingReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.sent {
            return Err(io::Error::other("read failed midway"));
        }
        self.sent = true;
        let data = b"partial";
        buf[..data.len()].copy_from_slice(data);
        Ok(data.len())
    }
}

#[test]
fn copy_file_copies_and_hashes() {
    let dir = temp_dir();
    let src = dir.path().join("src.ttf");
    std::fs::write(&src, b"font data").unwrap();
    let target = dir.path().join("out");
    let file = copy_file(
        &RealSourceFs,
        &src,
        &target,
        Path::new("user").join("a.ttf"),
    )
    .unwrap()
    .unwrap();
    assert_eq!(file.rel_path, Path::new("user").join("a.ttf"));
    assert_eq!(file.bytes, 9);
    assert_eq!(file.blake3, blake3::hash(b"font data").to_hex().to_string());
    assert_eq!(
        std::fs::read(target.join("user").join("a.ttf")).unwrap(),
        b"font data"
    );
    assert_eq!(std::fs::read(&src).unwrap(), b"font data");
}

/// A read failure after the output file was created leaves no file behind (FR-06-02).
#[test]
fn failed_read_midway_removes_the_partial_output() {
    let dir = temp_dir();
    let path = dir.path().join("partial.ttf");
    let result = write_new(&path, |dest| {
        copy_hashed(&mut FailingReader { sent: false }, dest)
    });
    let err = result.unwrap_err();
    assert_eq!(err.to_string(), "read failed midway");
    assert!(!path.exists());
    assert!(files_under(dir.path()).is_empty());
}

/// A source that cannot be read (a folder: `open` fails on Windows, `read` on Unix)
/// leaves no file in the target folder and is reported as `file_copy_failed`.
#[test]
fn unreadable_source_leaves_no_file_and_is_a_copy_warning() {
    let dir = temp_dir();
    let src = dir.path().join("folder.ttf");
    std::fs::create_dir_all(&src).unwrap();
    let target = dir.path().join("out");

    let err = copy_file(
        &RealSourceFs,
        &src,
        &target,
        Path::new("user").join("folder.ttf"),
    )
    .unwrap_err();
    let mut failures = Partial::default();
    failures
        .add_path(ISSUE_FILE_COPY_FAILED, &src, err.into())
        .unwrap();

    assert!(!target.join("user").join("folder.ttf").exists());
    if target.exists() {
        assert!(files_under(&target).is_empty());
    }
    let result = failures.finish(Vec::new(), RestoreHint::None);
    assert!(matches!(result, Err(ExportError::Io(_))), "{result:?}");

    let mut failures = Partial::default();
    let err = copy_file(&RealSourceFs, &src, &target, "x.ttf").unwrap_err();
    failures
        .add_path(ISSUE_FILE_COPY_FAILED, &src, err.into())
        .unwrap();
    let ok = failures
        .finish(
            vec![write_file(&target, "ok.txt", b"ok").unwrap()],
            RestoreHint::None,
        )
        .unwrap();
    assert_eq!(ok.warnings.len(), 1);
    assert_eq!(ok.warnings[0].message_key, ISSUE_FILE_COPY_FAILED);
    assert_eq!(ok.warnings[0].message_args["path"], src.to_string_lossy());
    assert_eq!(files_under(&target), [Path::new("ok.txt")]);
}

/// The file has the key, but nobody can read a subkey of it: every exporter says so (T-06-18).
#[tokio::test]
async fn an_incomplete_registry_branch_is_a_warning() {
    let mut registry = MemRegistry::new();
    let mut keys = registry_user::KEYS.to_vec();
    keys.extend([env_vars::USER_KEY, fonts::FONTS_KEY]);
    for key in &keys {
        registry.add_denied_key(RegHive::Hkcu, &format!(r"{key}\Secret"));
    }
    let registry: Arc<dyn RegistryReader> = Arc::new(registry);
    let reg = RegExport::new(Arc::new(reg_runner()), Arc::clone(&registry));
    let user = RegistryUserExporter::with(reg.clone());
    let env_vars = EnvVarsExporter::with(reg.clone(), Arc::clone(&registry));
    let fonts = FontsExporter::with(reg, registry);

    let exporters: [(&dyn SystemExporter, &[&str]); 3] = [
        (&user, &registry_user::KEYS),
        (&env_vars, &[env_vars::USER_KEY]),
        (&fonts, &[fonts::FONTS_KEY]),
    ];
    let dir = temp_dir();
    let env = Environment::fake(&dir.path().join("machine"));
    for (exporter, keys) in exporters {
        let target = dir.path().join(exporter.id());
        let result = run_export(exporter, &env, &target, &CancellationToken::new())
            .await
            .unwrap();
        let warned = result.warnings.iter();
        let warned = warned.filter(|issue| issue.message_key == ISSUE_INCOMPLETE);
        let warned: Vec<_> = warned.map(|issue| &issue.message_args["key"]).collect();
        let expected: Vec<_> = keys.iter().map(|key| format!(r"HKCU\{key}")).collect();
        assert_eq!(warned, expected.iter().collect::<Vec<_>>());
        let files = result.files.iter();
        let files = files.filter(|file| file.rel_path.extension() == Some("reg".as_ref()));
        assert_eq!(files.count(), keys.len(), "{}", exporter.id());
    }
}
