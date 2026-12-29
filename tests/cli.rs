//! Checks of the real binary that need no input devices or display.

use std::process::{Command, Output};

fn theclicker() -> Command {
    Command::new(env!("CARGO_BIN_EXE_theclicker"))
}

fn run(args: &[&str]) -> Output {
    theclicker()
        .args(args)
        .output()
        .expect("cannot run theclicker")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn help_says_microseconds() {
    for subcommand in ["run", "run-legacy"] {
        let output = run(&[subcommand, "--help"]);
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("microseconds"));
    }
}

#[test]
fn too_short_a_cycle_is_refused() {
    let output = run(&["run", "-d", "/nonexistent", "-c", "25"]);
    assert_eq!(output.status.code(), Some(6));
    assert!(stderr(&output).contains("at least 100"));
}

#[test]
fn jitter_with_a_zero_interval_is_an_error_not_a_panic() {
    for subcommand in ["run", "run-legacy"] {
        let output = run(&[
            subcommand,
            "-d",
            "/nonexistent",
            "-c",
            "0",
            "-C",
            "500",
            "-j",
            "5",
        ]);
        assert_eq!(output.status.code(), Some(6));
        let message = stderr(&output);
        assert!(message.contains("non-zero interval"), "{message}");
        assert!(!message.contains("panicked"), "{message}");
    }
}

#[test]
fn a_child_whose_gui_is_gone_exits_at_once() {
    let output = theclicker()
        .args(["run", "-d", "/nonexistent"])
        .env(theclicker::PARENT_PID_ENV, "0")
        .output()
        .expect("cannot run theclicker");
    assert_eq!(output.status.code(), Some(7));
}
