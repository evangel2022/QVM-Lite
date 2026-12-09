//! Implementations of the `qvm` subcommands.
//!
//! Each command returns a [`CommandOutcome`] that carries the process exit code,
//! so the binary stays a one-liner and tests can call the commands directly.

use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};

use qvm_assembler::Severity;
use qvm_bytecode::Program;
use qvm_core::Vm;

use crate::cli::{AssembleArgs, ExecArgs, ExecutionArgs, InspectArgs, RunArgs};
use crate::output;

/// Result of a command: the process exit code and already-formatted output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutcome {
    /// Process exit code (0 = success).
    pub exit_code: i32,
    /// Text written to stdout.
    pub stdout: String,
    /// Text written to stderr.
    pub stderr: String,
}

impl CommandOutcome {
    /// A successful outcome.
    #[must_use]
    pub fn ok(stdout: impl Into<String>) -> Self {
        Self {
            exit_code: 0,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    /// A failure outcome.
    #[must_use]
    pub fn fail(exit_code: i32, stderr: impl Into<String>) -> Self {
        Self {
            exit_code,
            stdout: String::new(),
            stderr: stderr.into(),
        }
    }

    /// Attach a warning block to stderr without failing.
    #[must_use]
    pub fn with_stderr(mut self, stderr: impl Into<String>) -> Self {
        self.stderr.push_str(&stderr.into());
        self
    }

    /// Write the outcome to the real process streams.
    pub fn emit(&self) {
        let mut out = std::io::stdout().lock();
        let mut err = std::io::stderr().lock();
        let _ = out.write_all(self.stdout.as_bytes());
        let _ = out.flush();
        let _ = err.write_all(self.stderr.as_bytes());
        let _ = err.flush();
    }
}

/// Exit code for usage / I/O problems.
pub const EXIT_USAGE: i32 = 2;
/// Exit code for program / verification / execution failures.
pub const EXIT_FAILURE: i32 = 1;

fn read_to_string(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))
}

/// Assemble a source file.
///
/// Returns the program, the full diagnostic rendering and the warning-only
/// rendering. `Err` carries a ready-to-print failure outcome.
fn assemble_path(path: &Path) -> Result<(Program, String, String), CommandOutcome> {
    let source = match read_to_string(path) {
        Ok(s) => s,
        Err(msg) => {
            return Err(CommandOutcome::fail(EXIT_USAGE, format!("error: {msg}\n")));
        }
    };
    let display = path.display().to_string();
    let report = qvm_assembler::assemble_str(&source, &display);
    let rendered = report.render(&display, &source);
    let mut warnings = String::new();
    for d in report
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
    {
        warnings.push_str(&d.render(&display, &source));
    }
    if let Ok(program) = report.into_program() {
        return Ok((program, rendered, warnings));
    }
    let errors = rendered.matches(": error[").count();
    let mut msg = rendered;
    let _ = writeln!(
        msg,
        "error: assembly failed ({errors} error{}), no program produced",
        if errors == 1 { "" } else { "s" }
    );
    Err(CommandOutcome::fail(EXIT_FAILURE, msg))
}

/// Load a program from a `.qvma` or `.qbc` file (detected by extension, falling
/// back to content sniffing).
fn load_program(path: &Path) -> Result<(Program, String), CommandOutcome> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let is_bytecode = match ext.as_str() {
        "qbc" | "qvmb" => true,
        "qvma" | "asm" => false,
        _ => match std::fs::read(path) {
            Ok(bytes) => bytes.starts_with(&qvm_bytecode::MAGIC),
            Err(e) => {
                return Err(CommandOutcome::fail(
                    EXIT_USAGE,
                    format!("error: cannot read `{}`: {e}\n", path.display()),
                ))
            }
        },
    };
    if is_bytecode {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                return Err(CommandOutcome::fail(
                    EXIT_USAGE,
                    format!("error: cannot read `{}`: {e}\n", path.display()),
                ))
            }
        };
        match Program::from_bytes(&bytes) {
            Ok(program) => Ok((program, String::new())),
            Err(e) => Err(invalid_bytecode(path, &e)),
        }
    } else {
        let (program, _rendered, warnings) = assemble_path(path)?;
        Ok((program, warnings))
    }
}

fn invalid_bytecode(path: &Path, e: &qvm_bytecode::BytecodeError) -> CommandOutcome {
    CommandOutcome::fail(
        EXIT_FAILURE,
        format!(
            "error: `{}` is not a valid QVM-Lite bytecode file: {e}\n",
            path.display()
        ),
    )
}

/// `qvm assemble`
#[must_use]
pub fn assemble(args: &AssembleArgs) -> CommandOutcome {
    let (program, _rendered, warnings) = match assemble_path(&args.input) {
        Ok(v) => v,
        Err(o) => return o,
    };
    if args.deny_warnings && !warnings.is_empty() {
        let mut stderr = warnings;
        stderr.push_str("error: warnings are denied (--deny-warnings)\n");
        return CommandOutcome::fail(EXIT_FAILURE, stderr);
    }
    let bytes = match program.to_bytes() {
        Ok(b) => b,
        Err(e) => {
            return CommandOutcome::fail(
                EXIT_FAILURE,
                format!("error: cannot encode program: {e}\n"),
            )
        }
    };
    let output_path: PathBuf = args
        .output
        .clone()
        .unwrap_or_else(|| args.input.with_extension("qbc"));
    if let Err(e) = std::fs::write(&output_path, &bytes) {
        return CommandOutcome::fail(
            EXIT_USAGE,
            format!("error: cannot write `{}`: {e}\n", output_path.display()),
        );
    }
    let mut stdout = format!(
        "assembled {} -> {} ({} bytes, {} instructions, {} qubits)\n",
        args.input.display(),
        output_path.display(),
        bytes.len(),
        program.instructions.len(),
        program.qubit_count
    );
    if args.verbose {
        let _ = writeln!(
            stdout,
            "  classical registers : {}\n  format              : {}",
            program.classical_registers,
            qvm_bytecode::format_version_string()
        );
        stdout.push_str(&qvm_isa::dis::format_listing(
            &qvm_isa::Instruction::encode_all(&program.instructions),
        ));
    }
    let mut outcome = CommandOutcome::ok(stdout);
    outcome.stderr = warnings;
    outcome
}

/// Execute a program, returning formatted output.
fn execute(program: Program, args: &ExecutionArgs) -> CommandOutcome {
    let config = args.to_config();
    if let Err(e) = config.validate() {
        return CommandOutcome::fail(EXIT_USAGE, format!("error: {e}\n"));
    }
    let mut vm = match Vm::load(program, config) {
        Ok(v) => v,
        Err(e) => return CommandOutcome::fail(EXIT_FAILURE, format!("error: {e}\n")),
    };
    let started = std::time::Instant::now();
    if let Err(e) = vm.run() {
        return CommandOutcome::fail(
            EXIT_FAILURE,
            format!("error: execution of shot {} failed: {e}\n", vm.shot() + 1),
        );
    }
    let elapsed = started.elapsed();
    let counts = vm.counts().clone();
    let seed = vm.seed();
    let qubits = vm.machine().qubits();
    let total_steps: u64 = vm.shot_log().iter().map(|s| s.steps).sum();
    let successful = vm.shot_log().iter().filter(|s| s.error.is_none()).count();
    let failed = vm.shot_log().iter().find_map(|s| s.error.clone());
    let trace: Vec<String> = if args.trace {
        vm.trace()
            .iter()
            .map(qvm_core::StepRecord::render)
            .collect()
    } else {
        Vec::new()
    };
    let dropped = vm.trace().dropped();
    let snapshot = vm.snapshot();

    let summary = qvm_core::ExecutionSummary {
        counts: counts.clone(),
        shots: vm.shot_log().to_vec(),
        total_steps,
        successful_shots: u64::try_from(successful).unwrap_or(0),
        duration: elapsed,
        overhead: std::time::Duration::ZERO,
        seed,
        qubits,
    };

    if args.json {
        return CommandOutcome::ok(output::summary_to_json(&summary));
    }

    let mut stdout = String::new();
    if args.trace {
        stdout.push_str("Execution trace (last shot)\n");
        for line in &trace {
            let _ = writeln!(stdout, "  {line}");
        }
        if dropped > 0 {
            let _ = writeln!(stdout, "  ({dropped} older records dropped)");
        }
        stdout.push('\n');
    }
    stdout.push_str(&output::render_histogram(&summary, 40));
    stdout.push('\n');
    if args.state {
        // The last shot's final state (state vectors are reset per shot).
        stdout.push_str(&output::render_state(&snapshot, 1e-9, 32));
        stdout.push('\n');
    }
    stdout.push_str(&output::render_summary(&summary));
    let mut outcome = CommandOutcome::ok(stdout);
    if let Some(err) = failed {
        outcome.exit_code = EXIT_FAILURE;
        outcome.stderr = format!("error: a shot failed: {err}\n");
    }
    outcome
}

/// Collect assembly warnings for a source file, if applicable.
fn warning_block(path: &Path) -> Option<String> {
    let source = std::fs::read_to_string(path).ok()?;
    let display = path.display().to_string();
    let report = qvm_assembler::assemble_str(&source, &display);
    let mut out = String::new();
    for d in report
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
    {
        out.push_str(&d.render(&display, &source));
    }
    (!out.is_empty()).then_some(out)
}

/// `qvm run`
#[must_use]
pub fn run(args: &RunArgs) -> CommandOutcome {
    let (program, warnings) = match load_program(&args.input) {
        Ok(v) => v,
        Err(mut o) => {
            if let Some(w) = warning_block(&args.input) {
                o.stderr = format!("{w}{}", o.stderr);
            }
            return o;
        }
    };
    let mut outcome = execute(program, &args.execution);
    outcome.stderr = format!("{warnings}{}", outcome.stderr);
    outcome
}

/// `qvm exec`
#[must_use]
pub fn exec(args: &ExecArgs) -> CommandOutcome {
    let bytes = match std::fs::read(&args.input) {
        Ok(b) => b,
        Err(e) => {
            return CommandOutcome::fail(
                EXIT_USAGE,
                format!("error: cannot read `{}`: {e}\n", args.input.display()),
            )
        }
    };
    match Program::from_bytes(&bytes) {
        Ok(program) => execute(program, &args.execution),
        Err(e) => invalid_bytecode(&args.input, &e),
    }
}

/// `qvm inspect`
#[must_use]
pub fn inspect(args: &InspectArgs) -> CommandOutcome {
    let bytes = match std::fs::read(&args.input) {
        Ok(b) => b,
        Err(e) => {
            return CommandOutcome::fail(
                EXIT_USAGE,
                format!("error: cannot read `{}`: {e}\n", args.input.display()),
            )
        }
    };
    let program = match Program::from_bytes(&bytes) {
        Ok(p) => p,
        Err(e) => return invalid_bytecode(&args.input, &e),
    };
    if args.json {
        return CommandOutcome::ok(inspect_json(&args.input, &bytes, &program));
    }
    let mut out = String::new();
    let _ = writeln!(out, "{} — QVM-Lite bytecode", args.input.display());
    let _ = writeln!(
        out,
        "  format        : {}",
        qvm_bytecode::format_version_string()
    );
    if let Some(src) = program.source_name() {
        let _ = writeln!(out, "  source        : {src}");
    }
    if let Some(name) = program.metadata("name") {
        let _ = writeln!(out, "  program name  : {name}");
    }
    if let Some(desc) = program.metadata("description") {
        let _ = writeln!(out, "  description   : {desc}");
    }
    let _ = writeln!(out, "  size          : {} bytes", bytes.len());
    let _ = writeln!(out, "  instructions  : {}", program.instructions.len());
    let _ = writeln!(out, "  qubits        : {}", program.qubit_count);
    let _ = writeln!(out, "  classical regs: {}", program.classical_registers);
    let _ = writeln!(
        out,
        "  source map    : {} record(s)",
        program.source_map.lines.len()
    );
    let _ = writeln!(
        out,
        "  constants     : {} entr{}",
        program.constants.len(),
        if program.constants.len() == 1 {
            "y"
        } else {
            "ies"
        }
    );
    for (k, v) in &program.metadata {
        if k == "name" || k == "description" {
            continue;
        }
        let _ = writeln!(out, "  metadata      : {k}={v}");
    }
    // `--header` shows metadata only; otherwise the disassembled instruction
    // listing is included (`--listing` is accepted for scripting clarity).
    let _ = args.listing;
    if !args.header {
        let code_bytes = qvm_isa::Instruction::encode_all(&program.instructions);
        out.push('\n');
        out.push_str(&qvm_isa::dis::format_listing(&code_bytes));
    }
    CommandOutcome::ok(out)
}

fn inspect_json(path: &Path, bytes: &[u8], program: &Program) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    let _ = writeln!(
        out,
        "  \"path\": \"{}\",",
        output::json_escape(&path.display().to_string())
    );
    let _ = writeln!(out, "  \"size\": {},", bytes.len());
    let _ = writeln!(
        out,
        "  \"format\": \"{}\",",
        output::json_escape(&qvm_bytecode::format_version_string())
    );
    let _ = writeln!(
        out,
        "  \"source\": \"{}\",",
        output::json_escape(program.source_name().unwrap_or(""))
    );
    let _ = writeln!(out, "  \"instructions\": {},", program.instructions.len());
    let _ = writeln!(out, "  \"qubits\": {},", program.qubit_count);
    let _ = writeln!(
        out,
        "  \"classical_registers\": {},",
        program.classical_registers
    );
    out.push_str("  \"listing\": [\n");
    for (i, instr) in program.instructions.iter().enumerate() {
        let comma = if i + 1 == program.instructions.len() {
            ""
        } else {
            ","
        };
        let line = u32::try_from(i)
            .ok()
            .and_then(|index| program.source_map.lookup(index))
            .map_or(0, |record| record.line);
        let _ = writeln!(
            out,
            "    {{ \"pc\": {i}, \"line\": {line}, \"text\": \"{}\" }}{comma}",
            output::json_escape(&instr.to_string())
        );
    }
    out.push_str("  ]\n}\n");
    out
}

/// `qvm examples`
#[must_use]
pub fn examples() -> CommandOutcome {
    let mut out = String::new();
    out.push_str("Built-in example programs\n");
    for example in examples::EXAMPLES {
        let _ = writeln!(out, "  {:<16} {}", example.name, example.description);
    }
    out.push_str("\nRun one with:  qvm run examples/<name>.qvma\n");
    CommandOutcome::ok(out)
}

/// Built-in example metadata (the programs themselves live in `examples/`).
pub mod examples {
    /// One built-in example.
    #[derive(Debug, Clone, Copy)]
    pub struct Example {
        /// File stem (`bell` → `examples/bell.qvma`).
        pub name: &'static str,
        /// One-line description.
        pub description: &'static str,
    }

    /// All built-in examples, in menu order.
    pub const EXAMPLES: &[Example] = &[
        Example {
            name: "superposition",
            description: "H on one qubit: 50/50 measurement distribution",
        },
        Example {
            name: "bell",
            description: "Bell pair (Phi+) with a 10 000-shot statistical check",
        },
        Example {
            name: "ghz",
            description: "3-qubit GHZ state: |000> and |111> only",
        },
        Example {
            name: "teleportation",
            description: "Quantum teleportation with classical feedback (JMP_IF + X/Z)",
        },
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "qvm-cli-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, name: &str, content: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    const BELL: &str =
        "QALLOC q0\nQALLOC q1\nH q0\nCNOT q0, q1\nMEASURE q0, r0\nMEASURE q1, r1\nHALT\n";

    fn exec_args(shots: u64, seed: u64, json: bool) -> ExecutionArgs {
        ExecutionArgs {
            shots,
            seed: Some(seed),
            max_steps: 100_000,
            max_memory_mb: 256,
            trace: false,
            state: false,
            json,
        }
    }

    #[test]
    fn assemble_produces_a_loadable_file() {
        let dir = temp_dir();
        let src = write(&dir, "bell.qvma", BELL);
        let out = dir.join("bell.qbc");
        let outcome = assemble(&AssembleArgs {
            input: src,
            output: Some(out.clone()),
            deny_warnings: false,
            verbose: false,
        });
        assert_eq!(outcome.exit_code, 0, "{}", outcome.stderr);
        let bytes = std::fs::read(&out).unwrap();
        let program = Program::from_bytes(&bytes).unwrap();
        assert_eq!(program.instructions.len(), 7);
    }

    #[test]
    fn bad_assembly_reports_errors_with_exit_code() {
        let dir = temp_dir();
        let src = write(&dir, "bad.qvma", "H q3\nHALT\n");
        let outcome = assemble(&AssembleArgs {
            input: src,
            output: None,
            deny_warnings: false,
            verbose: false,
        });
        assert_eq!(outcome.exit_code, EXIT_FAILURE);
        assert!(outcome.stderr.contains("E0400"), "{}", outcome.stderr);
        assert!(outcome.stderr.contains('^'));
    }

    #[test]
    fn run_bell_is_reproducible_with_seed() {
        let dir = temp_dir();
        let src = write(&dir, "bell.qvma", BELL);
        let make = || RunArgs {
            input: src.clone(),
            execution: exec_args(1000, 7, false),
        };
        let a = run(&make());
        let b = run(&make());
        assert_eq!(a.exit_code, 0, "{}", a.stderr);
        let strip = |s: &str| {
            s.lines()
                .filter(|l| !l.contains("elapsed") && !l.contains("throughput"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(strip(&a.stdout), strip(&b.stdout));
        assert!(a.stdout.contains("00"));
        assert!(a.stdout.contains("11"));
    }

    #[test]
    fn json_output_is_reproducible() {
        let dir = temp_dir();
        let src = write(&dir, "bell.qvma", BELL);
        let make = || RunArgs {
            input: src.clone(),
            execution: exec_args(100, 11, true),
        };
        let a = run(&make());
        let b = run(&make());
        let strip = |s: &str| {
            s.lines()
                .filter(|l| !l.contains("elapsed") && !l.contains("shots_per_second"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(strip(&a.stdout), strip(&b.stdout));
    }

    #[test]
    fn exec_and_inspect_roundtrip() {
        let dir = temp_dir();
        let src = write(&dir, "bell.qvma", BELL);
        let qbc = dir.join("bell.qbc");
        let _ = assemble(&AssembleArgs {
            input: src,
            output: Some(qbc.clone()),
            deny_warnings: false,
            verbose: false,
        });
        let exec = exec(&ExecArgs {
            input: qbc.clone(),
            execution: exec_args(10, 1, false),
        });
        assert_eq!(exec.exit_code, 0, "{}", exec.stderr);
        let inspected = inspect(&InspectArgs {
            input: qbc,
            listing: true,
            header: false,
            json: false,
        });
        assert_eq!(inspected.exit_code, 0);
        assert!(inspected.stdout.contains("CNOT q0, q1"));
        assert!(inspected.stdout.contains("QVMB/1.0"));
    }

    #[test]
    fn corrupted_bytecode_is_rejected() {
        let dir = temp_dir();
        let path = write(&dir, "bad.qbc", "not a bytecode file");
        let outcome = exec(&ExecArgs {
            input: path,
            execution: exec_args(1, 1, false),
        });
        assert_eq!(outcome.exit_code, EXIT_FAILURE);
        assert!(outcome
            .stderr
            .contains("not a valid QVM-Lite bytecode file"));
    }

    #[test]
    fn missing_file_is_usage_error() {
        let outcome = run(&RunArgs {
            input: PathBuf::from("definitely-not-here.qvma"),
            execution: exec_args(1, 1, false),
        });
        assert_eq!(outcome.exit_code, EXIT_USAGE);
    }

    #[test]
    fn examples_lists_all_four() {
        let outcome = examples();
        for name in ["superposition", "bell", "ghz", "teleportation"] {
            assert!(outcome.stdout.contains(name), "{name} missing");
        }
    }
}
