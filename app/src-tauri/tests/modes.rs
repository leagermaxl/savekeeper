//! Modes of the program without a window (SPEC-14 §4.4). The window itself is checked by
//! hand: tests must not open one.

#![allow(clippy::unwrap_used)]

use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_savekeeper"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn version_goes_to_the_output() {
    let output = run(&["--unknown", "--version"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.trim_end(), sk_core::version::full());
}

/// Without a program that serves the pipe every task is refused with the code 3, in silence.
#[test]
fn helper_refuses_unknown_callers() {
    let id = "00000000-0000-0000-0000-000000000003";
    let task = format!("{id}.json");
    let pipe = format!("savekeeper-{id}");
    for args in [
        &["--elevated-helper", &task, "--pipe", &pipe][..],
        &["--elevated-helper", "x.json", "--pipe", "x"],
        &["--elevated-helper", &task],
        &["--elevated-helper"],
        &["--elevated-helper", &task, "--pipe", &pipe, "extra"],
        &["extra", "--elevated-helper", &task, "--pipe", &pipe],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(3), "{args:?}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }
}
