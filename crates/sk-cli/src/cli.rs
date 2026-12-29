//! Command-line syntax (SPEC-01 §4.9).

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sk_core::config::BackupFormat;
use sk_core::model::LlmMode;
use sk_core::version;
use sk_restore::ConflictStrategy;

/// SaveKeeper command-line interface for development and debugging.
#[derive(Debug, Parser)]
#[command(name = "savekeeper-cli", version = version::full(), long_version = version::with_date(), about)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Scan the computer and print or save the report as JSON.
    Scan(ScanArgs),
    /// Back up findings of a saved report.
    Backup(BackupArgs),
    /// Restore a backup to this computer.
    Restore(RestoreArgs),
    /// Work with rule files.
    Rules {
        #[command(subcommand)]
        command: RulesCommand,
    },
    /// Work with the Ludusavi manifest.
    Manifest {
        #[command(subcommand)]
        command: ManifestCommand,
    },
    /// Show the configuration.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Print the detected environment (known folders, launchers) and the
    /// source of the Ludusavi manifest as JSON.
    Env,
    /// Debugging tools.
    Debug {
        #[command(subcommand)]
        command: DebugCommand,
    },
}

#[derive(Debug, Args)]
pub(crate) struct ScanArgs {
    /// Extra roots for heuristics (folders, network or USB drives), besides
    /// `scan.extra_roots` from the config.
    #[arg(long, num_args = 1.., value_name = "PATH")]
    pub(crate) roots: Vec<PathBuf>,
    /// LLM classification mode; default: `llm.mode` from the config.
    #[arg(long, value_enum)]
    pub(crate) llm: Option<LlmArg>,
    /// Do not run the games collector.
    #[arg(long)]
    pub(crate) no_games: bool,
    /// Do not run the system exports collector.
    #[arg(long)]
    pub(crate) no_system: bool,
    /// Write the report to this file instead of standard output.
    #[arg(long, value_name = "FILE")]
    pub(crate) out: Option<PathBuf>,
    /// Pretty-print the JSON.
    #[arg(long)]
    pub(crate) pretty: bool,
}

/// `--llm` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum LlmArg {
    Off,
    Local,
    Cloud,
}

impl From<LlmArg> for LlmMode {
    fn from(arg: LlmArg) -> Self {
        match arg {
            LlmArg::Off => LlmMode::Off,
            LlmArg::Local => LlmMode::Local,
            LlmArg::Cloud => LlmMode::Cloud,
        }
    }
}

#[derive(Debug, Subcommand)]
pub(crate) enum RulesCommand {
    /// Check rule files and print their errors and warnings with line numbers.
    Validate(ValidateArgs),
}

#[derive(Debug, Args)]
pub(crate) struct ValidateArgs {
    /// Rule files or folders (their `*.yaml`/`*.yml` files); default: the user
    /// rule folder `rules.d`.
    #[arg(value_name = "PATH")]
    pub(crate) paths: Vec<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum ManifestCommand {
    /// Download a fresh Ludusavi manifest into the cache if it changed.
    Update(UpdateArgs),
}

#[derive(Debug, Args)]
pub(crate) struct UpdateArgs {
    /// Download even when the cached copy is current (no `If-None-Match`).
    #[arg(long)]
    pub(crate) force: bool,
}

#[derive(Debug, Subcommand)]
pub(crate) enum ConfigCommand {
    /// Print the loaded configuration as JSON.
    Show,
    /// Print the path of the configuration file.
    Path,
}

#[derive(Debug, Subcommand)]
pub(crate) enum DebugCommand {
    /// Print the summary of a folder (FolderSummary) as JSON.
    Summarize(SummarizeArgs),
}

#[derive(Debug, Args)]
pub(crate) struct SummarizeArgs {
    /// The folder to summarize; a relative path is resolved from the current folder.
    #[arg(value_name = "PATH")]
    pub(crate) path: PathBuf,
    /// Pretty-print the JSON.
    #[arg(long)]
    pub(crate) pretty: bool,
}

#[derive(Debug, Args)]
pub(crate) struct BackupArgs {
    /// The report of `scan --out`.
    #[arg(long, value_name = "FILE")]
    pub(crate) report: PathBuf,
    /// An existing folder; the backup gets a new name in it.
    #[arg(long, value_name = "DIR")]
    pub(crate) to: PathBuf,
    /// Container; default: `backup.format` from the config.
    #[arg(long, value_enum)]
    pub(crate) format: Option<FormatArg>,
    /// `default` (what the scan suggests), `all`, or a file with one finding id per line
    /// (empty lines and lines with `#` are ignored).
    #[arg(long, value_name = "default|all|FILE", default_value = "default")]
    pub(crate) select: PathBuf,
    /// Encrypt the backup with a passphrase, also if `backup.encrypt` is off in the config.
    /// It is asked for twice, or read as one line of UTF-8 from standard input if that is
    /// not a terminal. Windows PowerShell 5 replaces non-Latin characters by `?` when it
    /// pipes text to a program: type such a passphrase in the console instead.
    #[arg(long)]
    pub(crate) encrypt: bool,
}

/// `--format` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum FormatArg {
    Zip,
    Dir,
}

impl From<FormatArg> for BackupFormat {
    fn from(arg: FormatArg) -> Self {
        match arg {
            FormatArg::Zip => BackupFormat::Zip,
            FormatArg::Dir => BackupFormat::Dir,
        }
    }
}

#[derive(Debug, Args)]
pub(crate) struct RestoreArgs {
    /// The backup: `<name>.zip`, `<name>.zip.age` or the folder of a `dir` backup. The passphrase
    /// of an encrypted one is asked for, or read as one line of UTF-8 from standard input if
    /// that is not a terminal.
    #[arg(long, value_name = "PATH")]
    pub(crate) from: PathBuf,
    /// Only show what would be restored where. Nothing is changed.
    #[arg(long)]
    pub(crate) dry_run: bool,
    /// What to do with files that exist and are different. It has no effect on the registry:
    /// values of the backup replace the present ones there.
    #[arg(long, value_enum, default_value = "skip")]
    pub(crate) strategy: StrategyArg,
    /// What to restore, separated by commas. Only files, unless you ask for more.
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        default_value = "files",
        value_name = "STEP,..."
    )]
    pub(crate) steps: Vec<StepArg>,
    /// First read the files of the backup that are restored, and those that no step restores, and
    /// compare them with their hashes; damage gives the exit code 3. Without it, a file is
    /// compared when it is written.
    #[arg(long)]
    pub(crate) verify: bool,
}

/// `--strategy` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum StrategyArg {
    /// Leave the file that is there.
    Skip,
    /// Replace it, and keep the old one in `.savekeeper-restore-backup`.
    Overwrite,
    /// Restore the file under another name.
    Rename,
    /// Replace the file if the one in the backup is newer, else leave it.
    Newer,
}

impl From<StrategyArg> for ConflictStrategy {
    fn from(arg: StrategyArg) -> Self {
        match arg {
            StrategyArg::Skip => ConflictStrategy::Skip,
            StrategyArg::Overwrite => ConflictStrategy::Overwrite,
            StrategyArg::Rename => ConflictStrategy::Rename,
            StrategyArg::Newer => ConflictStrategy::NewerWins,
        }
    }
}

/// `--steps` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
pub(crate) enum StepArg {
    /// Install the programs of the backup with winget, after a question in the console.
    Programs,
    /// Files.
    Files,
    /// Registry keys of this user.
    Registry,
    /// Wi-Fi networks that are not here.
    Wifi,
    /// Drivers; Windows asks for administrator rights if the program does not have them.
    Drivers,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("savekeeper-cli").chain(args.iter().copied()))
    }

    #[test]
    fn scan_with_all_options() {
        let cli = parse(&[
            "scan",
            "--roots",
            "D:\\",
            "E:\\",
            "--llm",
            "local",
            "--no-games",
            "--no-system",
            "--out",
            "r.json",
            "--pretty",
        ])
        .unwrap();
        let Command::Scan(args) = cli.command else {
            panic!("not scan: {cli:?}");
        };
        assert_eq!(args.roots, [PathBuf::from("D:\\"), PathBuf::from("E:\\")]);
        assert_eq!(args.llm, Some(LlmArg::Local));
        assert!(args.no_games && args.no_system && args.pretty);
        assert_eq!(args.out, Some(PathBuf::from("r.json")));
    }

    #[test]
    fn scan_defaults() {
        let Command::Scan(args) = parse(&["scan"]).unwrap().command else {
            panic!("not scan");
        };
        assert!(args.roots.is_empty());
        assert_eq!(args.llm, None);
        assert!(!args.no_games && !args.no_system && !args.pretty);
        assert_eq!(args.out, None);
    }

    #[test]
    fn llm_values() {
        for (value, mode) in [
            ("off", LlmMode::Off),
            ("local", LlmMode::Local),
            ("cloud", LlmMode::Cloud),
        ] {
            let Command::Scan(args) = parse(&["scan", "--llm", value]).unwrap().command else {
                panic!("not scan");
            };
            assert_eq!(args.llm.map(LlmMode::from), Some(mode));
        }
        assert!(parse(&["scan", "--llm", "remote"]).is_err());
    }

    #[test]
    fn backup_arguments() {
        let backup = |more: &[&str]| -> Result<BackupArgs, clap::Error> {
            let args = [&["backup", "--report", "r.json", "--to", "b"], more].concat();
            match parse(&args)?.command {
                Command::Backup(args) => Ok(args),
                other => panic!("not backup: {other:?}"),
            }
        };
        let args = backup(&[]).unwrap();
        assert_eq!(args.report, PathBuf::from("r.json"));
        assert_eq!(args.to, PathBuf::from("b"));
        assert_eq!(args.select, PathBuf::from("default"));
        assert!(args.format.is_none() && !args.encrypt);

        let args = backup(&["--format", "dir", "--select", "ids.txt", "--encrypt"]).unwrap();
        assert_eq!(args.format.map(BackupFormat::from), Some(BackupFormat::Dir));
        assert_eq!(args.select, PathBuf::from("ids.txt"));
        assert!(args.encrypt);

        // The passphrase is never an argument.
        assert!(backup(&["--encrypt", "secret"]).is_err());
        assert!(backup(&["--encrypt=secret"]).is_err());
        assert!(backup(&["--format", "rar"]).is_err());
        assert!(parse(&["backup", "--report", "r.json"]).is_err());
        assert!(parse(&["backup", "--to", "b"]).is_err());
    }

    #[test]
    fn restore_arguments() {
        let restore = |more: &[&str]| -> Result<RestoreArgs, clap::Error> {
            match parse(&[&["restore", "--from", "b.zip"], more].concat())?.command {
                Command::Restore(args) => Ok(args),
                other => panic!("not restore: {other:?}"),
            }
        };
        // Without a wish of the user nothing that exists is changed, and no program is started.
        let args = restore(&[]).unwrap();
        assert_eq!(args.from, PathBuf::from("b.zip"));
        assert_eq!(args.steps, [StepArg::Files]);
        assert_eq!(args.strategy, StrategyArg::Skip);
        assert!(!args.dry_run && !args.verify);

        let args = restore(&["--steps", "files,registry", "--dry-run", "--verify"]).unwrap();
        assert_eq!(args.steps, [StepArg::Files, StepArg::Registry]);
        assert!(args.dry_run && args.verify);
        for (value, strategy) in [
            ("skip", ConflictStrategy::Skip),
            ("overwrite", ConflictStrategy::Overwrite),
            ("rename", ConflictStrategy::Rename),
            ("newer", ConflictStrategy::NewerWins),
        ] {
            let args = restore(&["--strategy", value]).unwrap();
            assert_eq!(ConflictStrategy::from(args.strategy), strategy);
        }

        assert!(parse(&["restore"]).is_err());
        assert!(restore(&["--steps", ""]).is_err());
        assert!(restore(&["--steps", "all"]).is_err());
        // The passphrase is never an argument.
        assert!(restore(&["--passphrase", "secret"]).is_err());
        assert!(restore(&["secret"]).is_err());
    }

    #[test]
    fn manifest_update_takes_only_force() {
        for (args, force) in [
            (&["manifest", "update"][..], false),
            (&["manifest", "update", "--force"], true),
        ] {
            let Command::Manifest {
                command: ManifestCommand::Update(parsed),
            } = parse(args).unwrap().command
            else {
                panic!("not manifest update: {args:?}");
            };
            assert_eq!(parsed.force, force, "{args:?}");
        }
        assert!(parse(&["manifest", "update", "x"]).is_err());
        assert!(parse(&["manifest", "update", "--strict"]).is_err());
        assert!(parse(&["manifest"]).is_err());
    }

    #[test]
    fn rules_validate_takes_any_number_of_paths() {
        for (args, expected) in [
            (&["rules", "validate"][..], &[][..]),
            (&["rules", "validate", "a.yaml"], &["a.yaml"]),
            (
                &["rules", "validate", "a.yaml", r"D:\rules"],
                &["a.yaml", r"D:\rules"],
            ),
        ] {
            let Command::Rules {
                command: RulesCommand::Validate(parsed),
            } = parse(args).unwrap().command
            else {
                panic!("not rules validate: {args:?}");
            };
            let expected: Vec<PathBuf> = expected.iter().map(PathBuf::from).collect();
            assert_eq!(parsed.paths, expected);
        }
        assert!(parse(&["rules", "validate", "--strict"]).is_err());
        assert!(parse(&["rules"]).is_err());
    }

    #[test]
    fn config_and_env() {
        assert!(matches!(
            parse(&["config", "show"]).unwrap().command,
            Command::Config {
                command: ConfigCommand::Show
            }
        ));
        assert!(matches!(
            parse(&["config", "path"]).unwrap().command,
            Command::Config {
                command: ConfigCommand::Path
            }
        ));
        assert!(matches!(parse(&["env"]).unwrap().command, Command::Env));
        assert!(parse(&["config"]).is_err());
    }

    #[test]
    fn debug_summarize() {
        let Command::Debug {
            command: DebugCommand::Summarize(args),
        } = parse(&["debug", "summarize", "some dir"]).unwrap().command
        else {
            panic!("not debug summarize");
        };
        assert_eq!(args.path, PathBuf::from("some dir"));
        assert!(!args.pretty);

        let Command::Debug {
            command: DebugCommand::Summarize(args),
        } = parse(&["debug", "summarize", "--pretty", r"D:\Games"])
            .unwrap()
            .command
        else {
            panic!("not debug summarize");
        };
        assert_eq!(args.path, PathBuf::from(r"D:\Games"));
        assert!(args.pretty);
    }

    #[test]
    fn debug_summarize_needs_one_path() {
        assert!(parse(&["debug", "summarize"]).is_err());
        assert!(parse(&["debug", "summarize", "a", "b"]).is_err());
        assert!(parse(&["debug"]).is_err());
        assert!(parse(&["debug", "summarize", "a", "--out", "x"]).is_err());
    }

    #[test]
    fn clap_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
