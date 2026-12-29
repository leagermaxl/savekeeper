//! JSON examples of the types that no other snapshot covers, by type name (SPEC-02 §8).
//!
//! `app/src/bindings.test.ts` checks them against the exported TypeScript types.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::json;
use sk_core::config::{ApiKeySource, BackupFormat, CloudLlmKind, LocalLlmKind, Theme, UiLanguage};
use sk_core::env::{
    CloudProvider, CloudRoot, DriveBus, DriveInfo, DriveKind, DriveMedia, Environment,
    InstalledGame, InstalledProgram, KnownFolder, LauncherInfo, OsInfo, ProgramSource, StoreUser,
};
use sk_core::events::{BackupPhase, Event, LogLevel, RestorePhase, ScanPhase};
use sk_core::model::{IssueSeverity, ScanIssue};
use sk_core::version::AppInfo;

fn environment() -> Environment {
    Environment {
        os: OsInfo {
            product: "Windows 11 Pro".to_owned(),
            display_version: None,
            build: "26100.2033".to_owned(),
            arch: "x86_64".to_owned(),
            ui_language: "ru-RU".to_owned(),
        },
        machine_name: "DESKTOP-01".to_owned(),
        user_name: "max".to_owned(),
        user_sid: Some("S-1-5-21-1-2-3-1001".to_owned()),
        is_elevated: false,
        known_folders: BTreeMap::from([(KnownFolder::Home, PathBuf::from(r"C:\Users\max"))]),
        drives: vec![
            DriveInfo {
                letter: 'C',
                kind: DriveKind::Fixed,
                media: DriveMedia::Ssd,
                fs: Some("NTFS".to_owned()),
                label: Some("System".to_owned()),
                volume_serial: Some(u32::MAX),
                total_bytes: 2_000_398_934_016,
                free_bytes: 500_000_000_000,
                bus: DriveBus::Internal,
                disk_numbers: vec![0],
            },
            DriveInfo {
                letter: 'Z',
                kind: DriveKind::Network,
                media: DriveMedia::Unknown,
                fs: None,
                label: None,
                volume_serial: None,
                total_bytes: 0,
                free_bytes: 0,
                bus: DriveBus::Unknown,
                disk_numbers: vec![],
            },
        ],
        cloud_roots: vec![CloudRoot {
            provider: CloudProvider::OneDrive,
            path: PathBuf::from(r"C:\Users\max\OneDrive"),
        }],
        launchers: vec![
            LauncherInfo {
                id: "steam".to_owned(),
                root: Some(PathBuf::from(r"D:\Steam")),
                user_ids: vec![StoreUser {
                    id: "12345678".to_owned(),
                    alt_id: Some("76561197972611406".to_owned()),
                    name: None,
                }],
                games: vec![InstalledGame {
                    store_game_id: "1245620".to_owned(),
                    name: "ELDEN RING".to_owned(),
                    install_dir: PathBuf::from(r"D:\Steam\steamapps\common\ELDEN RING"),
                    size_bytes: Some(60_000_000_000),
                    manifest_key: None,
                }],
            },
            LauncherInfo {
                id: "epic".to_owned(),
                root: None,
                user_ids: vec![],
                games: vec![],
            },
        ],
        installed_programs: vec![InstalledProgram {
            name: "7-Zip".to_owned(),
            publisher: Some("Igor Pavlov".to_owned()),
            version: None,
            install_location: None,
            install_date: Some("20240131".to_owned()),
            estimated_size_kb: Some(5_632),
            source: ProgramSource::Hklm,
            uninstall_key: "7-Zip".to_owned(),
        }],
        running_processes: vec!["steam.exe".to_owned()],
        store_packages: vec!["Microsoft.WindowsNotepad_8wekyb3d8bbwe".to_owned()],
    }
}

fn events() -> Vec<Event> {
    let phase = ScanPhase::Measure;
    vec![
        Event::PhaseStarted { phase },
        Event::PhaseFinished {
            phase,
            elapsed_ms: 1_250,
        },
        Event::Progress {
            phase,
            done: 5,
            total: Some(10),
            current: Some(r"{APPDATA}\Code".to_owned()),
        },
        Event::Progress {
            phase,
            done: 5,
            total: None,
            current: None,
        },
        Event::FindingsAdded { count: 3 },
        Event::Issue {
            issue: ScanIssue {
                severity: IssueSeverity::Warning,
                source: "rules".to_owned(),
                path: None,
                message_key: "issue.locked".to_owned(),
                message_args: BTreeMap::from([("count".to_owned(), "3".to_owned())]),
            },
        },
        Event::BackupProgress {
            bytes_done: 1,
            bytes_total: 2,
            files_done: 3,
            files_total: 4,
            current: None,
        },
        Event::BackupPhaseStarted {
            phase: BackupPhase::Files,
        },
        Event::RestorePhaseStarted {
            phase: RestorePhase::Files,
        },
        Event::Log {
            level: LogLevel::Info,
            message: "done".to_owned(),
        },
    ]
}

#[test]
fn snapshot_ui_types() {
    let app_info = AppInfo {
        version: "0.1.0+g1a2b3c4d".to_owned(),
        git_hash: "1a2b3c4d".to_owned(),
        build_date: "2026-12-26".to_owned(),
        data_dir: PathBuf::from(r"D:\tools\savekeeper-data"),
        portable: true,
    };
    insta::assert_json_snapshot!(
        "ui_types",
        json!({
            "ApiKeySource": [ApiKeySource::CredentialManager, ApiKeySource::Env],
            "AppInfo": [app_info],
            "BackupFormat": [BackupFormat::Zip, BackupFormat::Dir],
            "BackupPhase": [
                BackupPhase::Exports, BackupPhase::Registry, BackupPhase::Files,
                BackupPhase::Verify, BackupPhase::Encrypt, BackupPhase::CheckEncrypted,
                BackupPhase::Finish,
            ],
            "CloudLlmKind": [CloudLlmKind::Anthropic, CloudLlmKind::OpenaiCompat],
            "CloudProvider": [
                CloudProvider::OneDrive, CloudProvider::OneDriveBusiness, CloudProvider::Dropbox,
                CloudProvider::GoogleDrive, CloudProvider::YandexDisk, CloudProvider::ICloud,
                CloudProvider::Other("Mega".to_owned()),
            ],
            "DriveBus": [DriveBus::Usb, DriveBus::Internal, DriveBus::Unknown],
            "DriveKind": [
                DriveKind::Fixed, DriveKind::Removable, DriveKind::Network, DriveKind::CdRom,
                DriveKind::Unknown,
            ],
            "DriveMedia": [DriveMedia::Ssd, DriveMedia::Hdd, DriveMedia::Unknown],
            "Environment": [environment()],
            "Event": events(),
            "KnownFolder": KnownFolder::ALL,
            "LocalLlmKind": [LocalLlmKind::Ollama, LocalLlmKind::OpenaiCompat],
            "LogLevel": [LogLevel::Debug, LogLevel::Info, LogLevel::Warn, LogLevel::Error],
            "ProgramSource": [
                ProgramSource::Hklm, ProgramSource::Hklm32, ProgramSource::Hkcu,
                ProgramSource::Msix,
            ],
            "ScanPhase": [
                ScanPhase::Environment, ScanPhase::Collect, ScanPhase::Heuristics,
                ScanPhase::Measure, ScanPhase::Classify, ScanPhase::Score, ScanPhase::Done,
            ],
            "Theme": [Theme::System, Theme::Light, Theme::Dark],
            "UiLanguage": [UiLanguage::Auto, UiLanguage::Ru, UiLanguage::En],
        })
    );
}
