//! End-to-end tests of the `qvm` command line interface.
//!
//! The binary is executed as a subprocess so the tests cover argument parsing,
//! exit codes, stdout/stderr routing and file I/O exactly as a user sees them.

use std::path::PathBuf;
use std::process::Command;

use qvm_tests::repo_root;

/// Locate the freshly built `qvm` binary.
///
/// Integration tests of a virtual workspace member cannot rely on
/// `CARGO_BIN_EXE_*` (that only works inside the binary's own crate), so the
/// binary is located by walking up from the test executable to the directory
/// that contains `qvm[.exe]` (i.e. `target/<profile>/`).
fn qvm() -> Command {
    let name = if cfg!(windows) { "qvm.exe" } else { "qvm" };
    let mut dir = std::env::current_exe().expect("test executable path");
    dir.pop();
    for _ in 0..6 {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Command::new(candidate);
        }
        if !dir.pop() {
            break;
        }
    }
    panic!(
        "qvm binary not found next to {}",
        std::env::current_exe().unwrap().display()
    );
}

#[derive(Debug)]
struct Output {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn run(args: &[&str]) -> Output {
    let out = qvm()
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("spawn qvm");
    Output {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "qvm-e2e-{}-{name}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn example(name: &str) -> String {
    format!("examples/{name}.qvma")
}

#[test]
fn version_and_help_exit_zero() {
    let v = run(&["--version"]);
    assert_eq!(v.code, Some(0));
    assert!(v.stdout.contains("qvm 0.1.0"), "{}", v.stdout);

    let h = run(&["--help"]);
    assert_eq!(h.code, Some(0));
    for cmd in ["assemble", "run", "exec", "inspect", "tui"] {
        assert!(h.stdout.contains(cmd), "help is missing `{cmd}`");
    }
}

#[test]
fn run_bell_prints_only_00_and_11() {
    let out = run(&["run", &example("bell"), "--shots", "2000", "--seed", "42"]);
    assert_eq!(out.code, Some(0), "stderr: {}", out.stderr);
    assert!(out.stdout.contains("00"), "{}", out.stdout);
    assert!(out.stdout.contains("11"), "{}", out.stdout);
    assert!(
        !out.stdout.contains(" 01 "),
        "outcome 01 must not appear:\n{}",
        out.stdout
    );
    assert!(
        !out.stdout.contains(" 10 "),
        "outcome 10 must not appear:\n{}",
        out.stdout
    );
    assert!(out.stdout.contains("seed            : 42"));
}

#[test]
fn run_is_reproducible_for_a_seed() {
    let a = run(&[
        "run",
        &example("ghz"),
        "--shots",
        "500",
        "--seed",
        "7",
        "--json",
    ]);
    let b = run(&[
        "run",
        &example("ghz"),
        "--shots",
        "500",
        "--seed",
        "7",
        "--json",
    ]);
    assert_eq!(a.code, Some(0));
    let strip = |s: &str| {
        s.lines()
            .filter(|l| !l.contains("elapsed") && !l.contains("per_second"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(strip(&a.stdout), strip(&b.stdout));
}

#[test]
fn assemble_creates_a_loadable_bytecode_file() {
    let dir = temp_dir("assemble");
    let target = dir.join("bell.qbc");
    let out = run(&["assemble", &example("bell"), "-o", target.to_str().unwrap()]);
    assert_eq!(out.code, Some(0), "stderr: {}", out.stderr);
    assert!(out.stdout.contains("assembled"), "{}", out.stdout);
    let bytes = std::fs::read(&target).expect("bytecode file");
    assert_eq!(&bytes[0..4], b"QVMB");

    let inspected = run(&["inspect", target.to_str().unwrap()]);
    assert_eq!(inspected.code, Some(0), "stderr: {}", inspected.stderr);
    assert!(
        inspected.stdout.contains("CNOT q0, q1"),
        "{}",
        inspected.stdout
    );
}

#[test]
fn exec_runs_a_bytecode_file() {
    let dir = temp_dir("exec");
    let target = dir.join("bell.qbc");
    assert_eq!(
        run(&["assemble", &example("bell"), "-o", target.to_str().unwrap()]).code,
        Some(0)
    );
    let out = run(&[
        "exec",
        target.to_str().unwrap(),
        "--shots",
        "100",
        "--seed",
        "1",
    ]);
    assert_eq!(out.code, Some(0), "stderr: {}", out.stderr);
    assert!(out.stdout.contains("shots"));
}

#[test]
fn missing_input_is_a_usage_error() {
    let out = run(&["run", "definitely-missing.qvma"]);
    assert_eq!(out.code, Some(2), "{:?}", out.code);
    assert!(!out.stderr.is_empty());
}

#[test]
fn bad_source_is_a_failure_with_a_caret_diagnostic() {
    let dir = temp_dir("badsrc");
    let path = dir.join("bad.qvma");
    std::fs::write(&path, "QALLOC q0\nH q2\nHALT\n").expect("write");
    let out = run(&["run", path.to_str().unwrap()]);
    assert_eq!(out.code, Some(1));
    assert!(out.stderr.contains("E0400"), "{}", out.stderr);
    assert!(out.stderr.contains('^'), "{}", out.stderr);
}

#[test]
fn corrupted_bytecode_is_a_failure() {
    let dir = temp_dir("badqbc");
    let path = dir.join("corrupt.qbc");
    std::fs::write(&path, b"QVMB but not really").expect("write");
    for cmd in ["exec", "inspect"] {
        let out = run(&[cmd, path.to_str().unwrap()]);
        assert_eq!(out.code, Some(1), "{cmd}: {}", out.stderr);
        assert!(out.stderr.contains("not a valid QVM-Lite bytecode file"));
    }
}

#[test]
fn inspect_json_is_parseable_shaped_output() {
    let dir = temp_dir("json");
    let target = dir.join("bell.qbc");
    assert_eq!(
        run(&["assemble", &example("bell"), "-o", target.to_str().unwrap()]).code,
        Some(0)
    );
    let out = run(&["inspect", target.to_str().unwrap(), "--json"]);
    assert_eq!(out.code, Some(0));
    assert!(out.stdout.trim_start().starts_with('{'));
    assert!(out.stdout.trim_end().ends_with('}'));
    assert_eq!(
        out.stdout.matches('{').count(),
        out.stdout.matches('}').count()
    );
    assert!(out.stdout.contains("\"listing\""));
}

#[test]
fn run_json_has_counts() {
    let out = run(&[
        "run",
        &example("superposition"),
        "--shots",
        "64",
        "--seed",
        "3",
        "--json",
    ]);
    assert_eq!(out.code, Some(0), "stderr: {}", out.stderr);
    assert!(out.stdout.contains("\"counts\""));
    assert!(out.stdout.contains("\"qubits\": 1"));
}

#[test]
fn examples_command_lists_all_four() {
    let out = run(&["examples"]);
    assert_eq!(out.code, Some(0));
    for name in ["superposition", "bell", "ghz", "teleportation"] {
        assert!(out.stdout.contains(name), "missing {name}");
    }
}

#[test]
fn trace_and_state_flags_produce_output() {
    let out = run(&[
        "run",
        &example("bell"),
        "--shots",
        "5",
        "--seed",
        "1",
        "--trace",
        "--state",
    ]);
    assert_eq!(out.code, Some(0), "stderr: {}", out.stderr);
    assert!(out.stdout.contains("Execution trace"));
    assert!(out.stdout.contains("Final state vector"));
}

#[test]
fn deny_warnings_fails_on_warnings() {
    let dir = temp_dir("deny");
    let path = dir.join("warn.qvma");
    // `QALLOC q0` + unused q1 produces W1100.
    std::fs::write(&path, "QALLOC q0\nQALLOC q1\nH q0\nHALT\n").expect("write");
    let lenient = run(&[
        "assemble",
        path.to_str().unwrap(),
        "-o",
        dir.join("a.qbc").to_str().unwrap(),
    ]);
    assert_eq!(lenient.code, Some(0));
    assert!(lenient.stderr.contains("W1100"), "{}", lenient.stderr);
    let strict = run(&[
        "assemble",
        path.to_str().unwrap(),
        "-o",
        dir.join("b.qbc").to_str().unwrap(),
        "--deny-warnings",
    ]);
    assert_eq!(strict.code, Some(1));
}

#[test]
fn all_examples_assemble_and_run() {
    for name in ["superposition", "bell", "ghz", "teleportation"] {
        let out = run(&["run", &example(name), "--shots", "100", "--seed", "1"]);
        assert_eq!(out.code, Some(0), "`{name}` failed: {}", out.stderr);
    }
}

#[test]
fn teleportation_verification_bit_is_always_one() {
    let out = run(&[
        "run",
        &example("teleportation"),
        "--shots",
        "500",
        "--seed",
        "9",
    ]);
    assert_eq!(out.code, Some(0), "stderr: {}", out.stderr);
    // Outcome strings read `s1 s0 v` (highest register first): r2 = s1,
    // r1 = s0 and r0 = the verification of the teleported |1>, so the last
    // character must always be 1.
    let mut checked = 0usize;
    for line in out.stdout.lines() {
        let trimmed = line.trim();
        if let Some(first) = trimmed.split_whitespace().next() {
            if first.len() == 3 && first.chars().all(|c| c == '0' || c == '1') {
                assert!(
                    first.ends_with('1'),
                    "verification bit r0 must be 1: `{trimmed}`"
                );
                checked += 1;
            }
        }
    }
    assert!(
        checked > 0,
        "no outcome rows were found in:\n{}",
        out.stdout
    );
}

#[test]
fn unknown_subcommand_is_a_usage_error() {
    let out = run(&["fly", "away"]);
    assert_eq!(out.code, Some(2), "clap errors use exit code 2: {out:?}");
}
