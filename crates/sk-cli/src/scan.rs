//! `scan`: run the pipeline, show progress, write the report (SPEC-01 §4.9).

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use sk_core::config::Config;
use sk_core::env::Environment;
use sk_core::logging;
use sk_core::model::{CollectorToggles, LlmMode, ScanReport};
use sk_core::{version, CancellationToken};
use sk_engine::{EngineError, ScanOptions, ScanPipeline};
use tokio::sync::mpsc::unbounded_channel;

use crate::cli::ScanArgs;
use crate::commands;
use crate::progress::{follow, Progress};
use crate::Status;

/// Runs a scan; Ctrl+C cancels it.
pub(crate) async fn run(args: ScanArgs) -> anyhow::Result<Status> {
    let data = commands::data_dir()?;
    if let Err(error) = data.create_dirs() {
        eprintln!("warning: cannot create {}: {error}", data.root.display());
    }
    let env = Environment::detect().context("cannot detect the environment")?;
    let _log = logging::init(&data.logs(), &env, None)
        .map_err(|error| eprintln!("warning: logging is off: {error}"))
        .ok();
    let config = commands::load_config(&data);
    let opts = options(&args, &config);
    let pipeline = ScanPipeline::new(Arc::new(config))
        .with_environment(env)
        .with_scans_dir(data.scans())
        .with_rules_dir(data.rules())
        .with_data_dir(data.root.clone())
        .with_app_version(version::full().to_owned());

    let progress = Progress::new();
    let result = execute(&pipeline, opts, &progress, ctrl_c()).await;
    progress.finish();
    let report = match result {
        Ok(report) => report,
        Err(EngineError::Cancelled) => {
            eprintln!("cancelled");
            return Ok(Status::Cancelled);
        }
        Err(error) => return Err(error).context("scan failed"),
    };
    write_report(&report, args.out.as_deref(), args.pretty)?;
    eprintln!(
        "{} findings, {} issues",
        report.findings.len(),
        report.issues.len()
    );
    Ok(if report.issues.is_empty() {
        Status::Success
    } else {
        Status::Warnings
    })
}

/// Scan options from the command line, with the config for what is not given.
fn options(args: &ScanArgs, config: &Config) -> ScanOptions {
    ScanOptions {
        roots: if args.roots.is_empty() {
            config.scan.extra_roots.clone()
        } else {
            args.roots.iter().map(|r| absolute_root(r)).collect()
        },
        collectors: CollectorToggles {
            games: !args.no_games,
            system: !args.no_system,
            ..CollectorToggles::default()
        },
        llm: args.llm.map_or(config.llm.mode, LlmMode::from),
        max_depth: Some(config.scan.max_depth),
        // The default drives; more of them are given as roots.
        drives: None,
    }
}

/// A root from the command line as an absolute path. `E:` is the drive, not
/// its current folder; other relative paths start from the current folder.
fn absolute_root(root: &Path) -> PathBuf {
    let text = root.to_string_lossy();
    if let [letter, b':'] = text.as_bytes() {
        if letter.is_ascii_alphabetic() {
            return PathBuf::from(format!("{text}\\"));
        }
    }
    std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf())
}

/// Completes on Ctrl+C; never, if the handler cannot be installed.
pub(crate) async fn ctrl_c() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Runs `pipeline`, shows its events and cancels it when `interrupt` completes.
async fn execute(
    pipeline: &ScanPipeline,
    opts: ScanOptions,
    progress: &Progress,
    interrupt: impl Future<Output = ()>,
) -> Result<ScanReport, EngineError> {
    let (events, rx) = unbounded_channel();
    let cancel = CancellationToken::new();
    let run = pipeline.run(opts, events, cancel.clone());
    follow(run, rx, cancel, interrupt, |event| progress.handle(event)).await
}

/// The report as JSON in `out`, or on standard output.
fn write_report(report: &ScanReport, out: Option<&Path>, pretty: bool) -> anyhow::Result<()> {
    let mut json = if pretty {
        serde_json::to_string_pretty(report)?
    } else {
        serde_json::to_string(report)?
    };
    json.push('\n');
    match out {
        Some(path) => std::fs::write(path, json)
            .with_context(|| format!("cannot write {}", path.display()))?,
        None => print!("{json}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use async_trait::async_trait;
    use sk_core::collector::{CollectContext, CollectOutput, Collector};
    use sk_core::error::CollectorError;
    use sk_core::registry::MemRegistry;
    use sk_scan::MemFs;

    use super::*;
    use crate::cli::LlmArg;
    use sk_testkit::in_time;

    fn args() -> ScanArgs {
        ScanArgs {
            roots: Vec::new(),
            llm: None,
            no_games: false,
            no_system: false,
            out: None,
            pretty: false,
        }
    }

    /// The built-in rules run on an empty fake profile and an empty
    /// registry, and the system exports are replaced by [`NoExports`], so
    /// that nothing of this machine gets into the reports.
    fn pipeline() -> ScanPipeline {
        let root = Path::new(if cfg!(windows) { r"C:\fake" } else { "/fake" });
        ScanPipeline::new(Arc::new(Config::default()))
            .with_environment(Environment::fake(root))
            .with_scanner(Arc::new(MemFs::new()))
            .with_rules_registry(Arc::new(MemRegistry::new()))
            .with_games_registry(Arc::new(MemRegistry::new()))
            .with_system_registry(Arc::new(MemRegistry::new()))
            .with_collector(Arc::new(NoExports))
    }

    /// A `system` collector without exports.
    struct NoExports;

    #[async_trait]
    impl Collector for NoExports {
        fn id(&self) -> &'static str {
            "system"
        }

        fn display_key(&self) -> &'static str {
            "collector.system"
        }

        async fn collect(&self, _ctx: &CollectContext) -> Result<CollectOutput, CollectorError> {
            Ok(CollectOutput::default())
        }
    }

    /// Runs until cancelled.
    struct Endless;

    #[async_trait]
    impl Collector for Endless {
        fn id(&self) -> &'static str {
            "rules"
        }
        fn display_key(&self) -> &'static str {
            "collector.rules"
        }
        async fn collect(&self, _ctx: &CollectContext) -> Result<CollectOutput, CollectorError> {
            tokio::time::sleep(Duration::from_secs(60)).await;
            Ok(CollectOutput::default())
        }
    }

    #[test]
    fn options_from_config() {
        let mut config = Config::default();
        config.scan.extra_roots = vec![PathBuf::from("D:\\")];
        config.scan.max_depth = 7;
        config.llm.mode = LlmMode::Local;
        let opts = options(&args(), &config);
        assert_eq!(opts.roots, [PathBuf::from("D:\\")]);
        assert_eq!(opts.collectors, CollectorToggles::default());
        assert_eq!(opts.llm, LlmMode::Local);
        assert_eq!(opts.max_depth, Some(7));
        assert_eq!(opts.drives, None);
    }

    #[test]
    fn roots_from_the_command_line_are_absolute() {
        let args = ScanArgs {
            roots: vec![PathBuf::from("E:"), PathBuf::from("Projects")],
            ..args()
        };
        let opts = options(&args, &Config::default());
        assert_eq!(opts.roots[0], Path::new("E:\\"));
        assert_eq!(
            opts.roots[1],
            std::env::current_dir().unwrap().join("Projects")
        );
    }

    /// `--roots` reaches the walk of the heuristics (T-07-15).
    #[tokio::test]
    async fn roots_from_the_command_line_are_searched() {
        // Outside the walked drives of the fake environment.
        let root = Path::new(if cfg!(windows) { r"Q:\Mine" } else { "/mine" });
        let mut fs = MemFs::new();
        fs.add_file(
            root.join("report.docx").to_str().unwrap(),
            30 * 1024 * 1024,
            "2026-01-01T00:00:00Z",
            None,
        );
        let pipeline = pipeline().with_scanner(Arc::new(fs));
        for (roots, found) in [(vec![root.to_path_buf()], 1), (Vec::new(), 0)] {
            let args = ScanArgs { roots, ..args() };
            let opts = options(&args, &Config::default());
            let report = execute(&pipeline, opts, &Progress::new(), std::future::pending())
                .await
                .unwrap();
            assert_eq!(report.findings.len(), found, "{:?}", report.findings);
        }
    }

    #[test]
    fn command_line_overrides_config() {
        let mut config = Config::default();
        config.scan.extra_roots = vec![PathBuf::from("D:\\")];
        config.llm.mode = LlmMode::Cloud;
        let args = ScanArgs {
            roots: vec![PathBuf::from("E:\\")],
            llm: Some(LlmArg::Off),
            no_games: true,
            no_system: true,
            ..args()
        };
        let opts = options(&args, &config);
        assert_eq!(opts.roots, [PathBuf::from("E:\\")]);
        assert_eq!(opts.llm, LlmMode::Off);
        assert!(!opts.collectors.games && !opts.collectors.system);
        assert!(opts.collectors.rules && opts.collectors.heuristics);
    }

    #[tokio::test]
    async fn completes_without_interrupt() {
        let report = execute(
            &pipeline(),
            ScanOptions::default(),
            &Progress::new(),
            std::future::pending(),
        )
        .await
        .unwrap();
        assert!(report.findings.is_empty());
        assert!(report.issues.is_empty());
    }

    #[tokio::test]
    async fn interrupt_cancels_quickly() {
        let pipeline = pipeline().with_collector(Arc::new(Endless));
        in_time(Duration::from_secs(1), async || {
            let start = Instant::now();
            let result = execute(
                &pipeline,
                ScanOptions::default(),
                &Progress::new(),
                tokio::time::sleep(Duration::from_millis(50)),
            )
            .await;
            assert!(matches!(result, Err(EngineError::Cancelled)), "{result:?}");
            start.elapsed()
        })
        .await;
    }

    #[test]
    fn report_is_written_to_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.json");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let report = rt
            .block_on(execute(
                &pipeline(),
                ScanOptions::default(),
                &Progress::new(),
                std::future::pending(),
            ))
            .unwrap();
        write_report(&report, Some(&path), true).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\n  \"schema_version\""));
        assert_eq!(
            ScanReport::from_json(&text).unwrap().scan_id,
            report.scan_id
        );
    }
}
