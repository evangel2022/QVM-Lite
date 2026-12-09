//! Shared helpers for the QVM-Lite integration test suites.
//!
//! The workspace's test crate (`qvm-tests`) exposes these through its lib
//! target, so every `tests/**/*.rs` file can `use qvm_tests::*`.

use std::path::PathBuf;

use qvm_bytecode::Program;
use qvm_core::{RunConfig, Vm};

/// Repository root (the directory containing `examples/`).
#[must_use]
pub fn repo_root() -> PathBuf {
    // CARGO_MANIFEST_DIR points at `tests/`; its parent is the workspace root.
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tests/ has a parent")
        .to_path_buf()
}

/// Path of an example program (`examples/<name>.qvma`).
#[must_use]
pub fn example_source(name: &str) -> PathBuf {
    repo_root().join("examples").join(format!("{name}.qvma"))
}

/// Read and assemble an example, panicking with the rendered diagnostics.
#[must_use]
pub fn assemble_example(name: &str) -> Program {
    let path = example_source(name);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let report = qvm_assembler::assemble_str(&source, &path.display().to_string());
    assert!(
        report.succeeded(),
        "example `{name}` failed to assemble:\n{}",
        report.render(&path.display().to_string(), &source)
    );
    report.program.expect("program")
}

/// Assemble inline source, panicking with the rendered diagnostics on failure.
#[must_use]
pub fn assemble(source: &str) -> Program {
    let report = qvm_assembler::assemble_str(source, "<test>");
    assert!(
        report.succeeded(),
        "assembly failed:\n{}",
        report.render("<test>", source)
    );
    report.program.expect("program")
}

/// Assemble inline source and return the error diagnostics.
#[must_use]
pub fn assemble_error(source: &str) -> Vec<qvm_assembler::Diagnostic> {
    let report = qvm_assembler::assemble_str(source, "<test>");
    assert!(
        !report.succeeded(),
        "expected assembly to fail, but it succeeded"
    );
    report
        .diagnostics
        .into_iter()
        .filter(|d| d.severity == qvm_assembler::Severity::Error)
        .collect()
}

/// Run a program with a fixed seed and `shots` shots.
///
/// # Panics
///
/// Panics when execution fails.
#[must_use]
pub fn run(program: Program, shots: u64, seed: u64) -> qvm_core::ExecutionSummary {
    let config = RunConfig::default().with_shots(shots).with_seed(Some(seed));
    let mut vm = Vm::load(program, config).expect("VM load");
    vm.run().expect("execution")
}

/// Build a `Vm` with one shot and the given seed.
///
/// # Panics
///
/// Panics when the VM cannot be constructed.
#[must_use]
pub fn vm(program: Program, seed: u64) -> Vm {
    Vm::load(program, RunConfig::default().with_seed(Some(seed))).expect("VM load")
}

/// Absolute tolerance for amplitude comparisons.
pub const EPS: f64 = 1e-9;

/// Approximate equality helper for probabilities.
#[must_use]
pub fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < EPS
}
