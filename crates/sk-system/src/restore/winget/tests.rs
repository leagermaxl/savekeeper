//! winget is never started here: the runner is a fake.

use std::path::PathBuf;
use std::sync::Mutex;

use sk_core::env::KnownFolder;
use tempfile::TempDir;

use super::*;
use crate::cmd::FakeCmdRunner;
use crate::exporters::test_util::temp_dir;

const EXE: &str = "winget.exe";

fn git() -> PackageId {
    PackageId::new("Git.Git", WingetSource::Winget).unwrap()
}

/// winget of a computer whose processes are `runner`.
fn winget(runner: FakeCmdRunner) -> (TempDir, Result<Winget, WingetError>, Arc<FakeCmdRunner>) {
    let dir = temp_dir();
    let env = Environment::fake(dir.path());
    let apps = env.known_folder(KnownFolder::LocalAppData).unwrap();
    let apps = apps.join("Microsoft").join("WindowsApps");
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::write(apps.join(EXE), "").unwrap();
    let runner = Arc::new(runner);
    let exporter = WingetExporter::with_runner(runner.clone(), "");
    let found = Winget::from(&exporter, runner.clone(), &env);
    (dir, found, runner)
}

fn answer(code: i32, stdout: &str) -> Result<CmdOutput, ExportError> {
    Ok(CmdOutput {
        code,
        stdout: stdout.to_owned(),
        ..Default::default()
    })
}

#[test]
fn identifiers_are_checked() {
    for id in [
        "Git.Git",
        "Python.Python.3.12",
        "7zip.7zip",
        "Notepad++.Notepad++",
        "Программа.Имя",
    ] {
        let package = PackageId::new(id, WingetSource::Winget);
        assert_eq!(package.unwrap().as_str(), id);
    }
    let long = format!("a.{}", "b".repeat(33));
    for id in [
        "",
        "Git",
        ".",
        "Git.",
        ".Git",
        "Git..Git",
        "Git. Git",
        "Git.Git\n",
        "a.b --override x",
        r"..\..\a.b",
        "a/b.c",
        "a.b\"",
        "a.b|c",
        "a.b\0",
        "1.2.3.4.5.6.7.8.9",
        &long,
    ] {
        assert_eq!(PackageId::new(id, WingetSource::Winget), None, "{id:?}");
    }
    let store = |id: &str| PackageId::new(id, WingetSource::MsStore).is_some();
    assert!(store("9N0DX20HK701") && store("XP89DCGQ3K6VLD"));
    assert!(!store("9N0DX20HK70") && !store("Git.Git.Git.") && !store("9N0DX20HK7Я"));
}

#[test]
fn only_known_sources() {
    assert_eq!(
        WingetSource::from_name("winget"),
        Some(WingetSource::Winget)
    );
    assert_eq!(
        WingetSource::from_name("msstore"),
        Some(WingetSource::MsStore)
    );
    assert_eq!(WingetSource::from_name("evil"), None);
}

#[test]
fn the_import_file_has_one_package_of_a_known_source() {
    let file: Value = serde_json::from_slice(&git().import_file()).unwrap();
    assert_eq!(file["Sources"].as_array().unwrap().len(), 1);
    let source = &file["Sources"][0];
    assert_eq!(
        source["Packages"],
        json!([{ "PackageIdentifier": "Git.Git" }])
    );
    assert_eq!(
        source["SourceDetails"]["Identifier"],
        "Microsoft.Winget.Source_8wekyb3d8bbwe"
    );
}

#[test]
fn winget_must_be_new_enough() {
    let (_dir, found, _) = winget(FakeCmdRunner::new().output(EXE, 0, "v1.9.25200\r\n"));
    assert_eq!(found.unwrap().version(), "1.9.25200");
    let (_dir, found, _) = winget(FakeCmdRunner::new().output(EXE, 0, "v1.3.1"));
    assert_eq!(found.unwrap_err(), WingetError::Outdated);
    let (_dir, found, _) = winget(FakeCmdRunner::new().output(EXE, 1, ""));
    assert_eq!(found.unwrap_err(), WingetError::Missing);
}

#[tokio::test]
async fn installs_with_these_arguments_and_reports_the_stages() {
    let text = "Найдено Git [Git.Git] Версия 2.47\r\n\
        Лицензия Url: https://example.org/a\r\n\
        Скачивание https://example.org/git.exe\r\n\
        Запуск установки пакета...\r\n\
        Пакет успешно установлен\r\n";
    let runner = FakeCmdRunner::new().on(EXE, move |cmd| match cmd.get_args().len() {
        1 => answer(0, "v1.9"),
        _ => {
            assert!(cmd.keeps_descendants());
            answer(-1_978_335_180, text)
        }
    });
    let (_dir, found, runner) = winget(runner);
    let stages = Mutex::new(Vec::new());
    let on_stage = |stage| stages.lock().unwrap().push(stage);
    let file = PathBuf::from(r"D:\data dir\1.json");
    let output = found
        .unwrap()
        .install(&git(), &file, &on_stage, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(output.code, -1_978_335_180);
    assert_eq!(
        *stages.lock().unwrap(),
        [
            InstallStage::Found,
            InstallStage::Downloading,
            InstallStage::Installing
        ]
    );
    let expected = [
        "import",
        "--import-file",
        r"D:\data dir\1.json",
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ];
    assert_eq!(runner.calls()[1].1, expected);
}

#[test]
fn stages_of_other_lines() {
    for line in [
        "",
        "Git",
        "Found Other [Other.Other] Version 1",
        "https",
        "This application is licensed to you by its owner.",
        "Privacy statement: https://example.org",
    ] {
        assert_eq!(stage(line, "Git.Git"), None, "{line}");
    }
    let stage = |line| stage(line, "Git.Git");
    assert_eq!(stage("Found Git [git.git]"), Some(InstallStage::Found));
    assert_eq!(
        stage("  Starting package install..."),
        Some(InstallStage::Installing)
    );
}

#[tokio::test]
async fn lists_installed_packages() {
    let list = json!({ "Sources": [
        { "Packages": [{ "PackageIdentifier": "Git.Git", "Version": "2" }] },
        { "Packages": [{ "PackageIdentifier": "9N0DX20HK701" }, {}] },
        {}
    ]});
    let content = Mutex::new(list.to_string());
    let content = Arc::new(content);
    let answers = content.clone();
    let runner = FakeCmdRunner::new().on(EXE, move |cmd| {
        if let [export, _, out, ..] = cmd.get_args() {
            assert_eq!(export, "export");
            assert!(!cmd.keeps_descendants());
            std::fs::write(out, &*answers.lock().unwrap()).unwrap();
            // Some programs have no package.
            return answer(5, "");
        }
        answer(0, "v1.9")
    });
    let (dir, found, _) = winget(runner);
    let winget = found.unwrap();
    let cancel = CancellationToken::new();
    let file = dir.path().join("list.json");
    let installed = winget.installed(&file, &cancel).await.unwrap();
    assert_eq!(
        installed,
        ["9n0dx20hk701", "git.git"].map(str::to_owned).into()
    );
    for damaged in ["[", "{}", "[]"] {
        *content.lock().unwrap() = damaged.to_owned();
        assert!(winget.installed(&file, &cancel).await.is_err(), "{damaged}");
    }
}

/// The installer goes on after winget and has its pipes. The script stands in for winget; the
/// rest is what the restore does.
#[cfg(windows)]
#[test]
fn an_installer_that_goes_on_is_not_waited_for() {
    use std::time::Instant;

    let dir = temp_dir();
    let system32 = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let waitfor = system32.join("waitfor.exe");
    // It waits for a signal that nobody sends. Only one program on the computer can wait for a
    // name: a second one ends at once, so each run of the tests has its own.
    let installer = format!(
        "@\"{}\" /t 20 SaveKeeperTestNever{} >nul 2>&1\r\n@echo done>\"%~dp0done.txt\"\r\n",
        waitfor.display(),
        std::process::id()
    );
    std::fs::write(dir.path().join("installer.cmd"), installer).unwrap();
    let winget = "@echo Found Git [Git.Git]\r\n\
        @start \"\" /b \"%ComSpec%\" /d /c \"%~dp0installer.cmd\"\r\n@exit 0\r\n";
    let program = dir.path().join("winget.cmd");
    std::fs::write(&program, winget).unwrap();
    let winget = Winget {
        runner: Arc::new(SystemCmdRunner),
        program: program.to_str().unwrap().to_owned(),
        version: "1.9".to_owned(),
    };
    let stages = Mutex::new(Vec::new());
    let on_stage = |stage| stages.lock().unwrap().push(stage);
    let cancel = CancellationToken::new();
    let file = dir.path().join("list.json");
    let package = git();

    let started = Instant::now();
    let output = crate::block_on(winget.install(&package, &file, &on_stage, &cancel)).unwrap();
    let elapsed = started.elapsed();
    let done = dir.path().join("done.txt");
    assert!(!done.exists(), "the installer was waited for: {elapsed:?}");
    assert!(elapsed < Duration::from_secs(15), "{elapsed:?}");
    assert_eq!(output.code, 0);
    assert_eq!(*stages.lock().unwrap(), [InstallStage::Found]);
    for _ in 0..240 {
        if done.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    assert!(done.exists(), "the installer was ended");
}
