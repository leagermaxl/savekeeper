//! SaveKeeper project automation, run as `cargo xtask <command>` (SPEC-12 §4.9).

mod bindings;
mod bump;
mod check_deps;
mod deps_rules;
mod dist;
mod fixtures;
mod i18n_check;
mod licenses;

use anyhow::bail;
use clap::{Parser, Subcommand};

/// SaveKeeper project automation.
#[derive(Debug, Parser)]
#[command(name = "xtask", bin_name = "cargo xtask", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
enum Command {
    /// Materialize file system fixtures from YAML profiles (SPEC-12 §4.3).
    Fixtures(fixtures::FixturesArgs),
    /// Check the crate dependency graph against SPEC-01 §4.2 (SPEC-12 §4.6).
    CheckDeps,
    /// Export TypeScript bindings to app/src/bindings.ts (SPEC-02 T-02-09, SPEC-11 T-11-02).
    Bindings,
    /// Check that ru/en i18n keys match and cover all Rust message keys.
    I18nCheck,
    /// Evaluate the LLM classifier on the eval dataset (SPEC-12 §4.5).
    LlmEval,
    /// Build the portable distribution, then pack it with `--pack` (SPEC-14 §4.7).
    Dist(dist::DistArgs),
    /// Collect the licenses of the dependencies in dist/THIRD_PARTY_LICENSES.html (SPEC-14 §4.7).
    Licenses,
    /// Set the project version in Cargo.toml, Cargo.lock and app/package.json (SPEC-14 §4.6).
    Bump(bump::BumpArgs),
}

impl Command {
    /// Subcommand name as typed on the command line.
    fn name(&self) -> &'static str {
        match self {
            Command::Fixtures(_) => "fixtures",
            Command::CheckDeps => "check-deps",
            Command::Bindings => "bindings",
            Command::I18nCheck => "i18n-check",
            Command::LlmEval => "llm-eval",
            Command::Dist(_) => "dist",
            Command::Licenses => "licenses",
            Command::Bump(_) => "bump",
        }
    }

    /// Task that will implement the subcommand; `None` once it is implemented.
    fn planned_in(&self) -> Option<&'static str> {
        match self {
            Command::Fixtures(_) => None,
            Command::CheckDeps => None,
            Command::Bindings => None,
            Command::I18nCheck => None,
            Command::LlmEval => Some("T-12-12"),
            Command::Dist(_) => None,
            Command::Licenses => None,
            Command::Bump(_) => None,
        }
    }
}

fn run(command: &Command) -> anyhow::Result<()> {
    match command {
        Command::Bindings => bindings::run(),
        Command::CheckDeps => check_deps::run(),
        Command::Fixtures(args) => fixtures::run(args),
        Command::I18nCheck => i18n_check::run(),
        Command::Licenses => licenses::run(),
        Command::Bump(args) => bump::run(args),
        Command::Dist(args) => dist::run(args),
        stub => bail!(
            "`cargo xtask {}` is not implemented yet ({})",
            stub.name(),
            stub.planned_in().unwrap_or("not planned")
        ),
    }
}

fn main() -> anyhow::Result<()> {
    run(&Cli::parse().command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn all() -> [Command; 8] {
        [
            Command::Fixtures(fixtures::FixturesArgs::default()),
            Command::CheckDeps,
            Command::Bindings,
            Command::I18nCheck,
            Command::LlmEval,
            Command::Dist(dist::DistArgs::default()),
            Command::Licenses,
            Command::Bump(bump::BumpArgs {
                version: semver::Version::new(1, 2, 3),
            }),
        ]
    }

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn every_command_parses_by_name() {
        for command in all() {
            let mut args = vec!["xtask", command.name()];
            if matches!(command, Command::Bump(_)) {
                args.push("1.2.3");
            }
            let cli = Cli::try_parse_from(args).unwrap();
            assert_eq!(cli.command, command);
        }
    }

    #[test]
    fn cli_exposes_exactly_the_spec_commands() {
        let mut names: Vec<_> = Cli::command()
            .get_subcommands()
            .map(|c| c.get_name().to_owned())
            .collect();
        names.sort();
        let mut expected: Vec<_> = all().iter().map(|c| c.name().to_owned()).collect();
        expected.sort();
        assert_eq!(names, expected);
    }

    #[test]
    fn stubs_fail_with_task_reference() {
        for command in all() {
            let Some(task) = command.planned_in() else {
                continue;
            };
            let err = run(&command).unwrap_err().to_string();
            assert!(err.contains(command.name()), "{err}");
            assert!(err.contains(task), "{err}");
        }
    }

    #[test]
    fn dist_packs_only_with_pack() {
        let parse = |args: &[&str]| {
            let args = ["xtask", "dist"].iter().chain(args);
            Cli::try_parse_from(args).map(|cli| cli.command)
        };
        let target = ["--target", "aarch64-pc-windows-msvc"];
        assert_eq!(
            parse(&[&target[..], &["--pack", "--bundle-manifest"]].concat()).unwrap(),
            Command::Dist(dist::DistArgs {
                target: dist::Target::Aarch64,
                pack: true,
                bundle_manifest: true,
                incomplete: false,
            })
        );
        parse(&["--bundle-manifest"]).unwrap_err();
        parse(&["--incomplete"]).unwrap_err();
        parse(&["--target", "i686-pc-windows-msvc"]).unwrap_err();
    }

    #[test]
    fn fixtures_takes_profiles_and_out() {
        let cli = Cli::try_parse_from([
            "xtask",
            "fixtures",
            "--profile",
            "gamer",
            "--profile",
            "empty",
            "--out",
            "x/y",
        ])
        .unwrap();
        assert_eq!(
            cli.command,
            Command::Fixtures(fixtures::FixturesArgs {
                profile: vec!["gamer".to_owned(), "empty".to_owned()],
                out: Some("x/y".into()),
            })
        );
    }
}
