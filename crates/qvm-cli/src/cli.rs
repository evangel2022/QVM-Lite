//! Argument parsing (clap derive).

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use qvm_core::config::RunConfig;

/// QVM-Lite: a quantum assembly virtual machine.
#[derive(Debug, Parser)]
#[command(
    name = "qvm",
    version,
    about = "QVM-Lite — Quantum Assembly Virtual Machine",
    long_about = "QVM-Lite assembles QVM assembly (.qvma), runs it on a state-vector \
                  simulator, stores programs as QVM bytecode (.qbc) and runs them again \
                  deterministically with a seeded RNG.\n\n\
                  QVM-Lite is a classical simulator of quantum programs. It does not \
                  execute on physical quantum hardware.",
    after_help = "Examples:\n  \
                  qvm run examples/bell.qvma\n  \
                  qvm assemble examples/bell.qvma -o bell.qbc\n  \
                  qvm exec bell.qbc\n  \
                  qvm run examples/ghz.qvma --shots 10000 --seed 42\n  \
                  qvm inspect bell.qbc\n  \
                  qvm tui examples/bell.qvma",
    disable_help_subcommand = true
)]
pub struct Cli {
    /// Subcommand to run.
    #[command(subcommand)]
    pub command: Command,
}

/// The `qvm` subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Assemble a .qvma source file into a .qbc bytecode file
    Assemble(AssembleArgs),
    /// Assemble and run a .qvma source file
    Run(RunArgs),
    /// Run an existing .qbc bytecode file
    Exec(ExecArgs),
    /// Show the structure of a .qbc bytecode file
    Inspect(InspectArgs),
    /// Start the interactive terminal interface
    Tui(TuiArgs),
    /// List the built-in example programs
    Examples,
}

/// Arguments shared by the commands that execute a program.
#[derive(Debug, Clone, Args)]
pub struct ExecutionArgs {
    /// Number of independent shots
    #[arg(short = 'n', long, default_value_t = 1)]
    pub shots: u64,

    /// PRNG seed for reproducible measurement results
    #[arg(long)]
    pub seed: Option<u64>,

    /// Maximum instructions per shot (infinite-loop protection)
    #[arg(long, default_value_t = qvm_core::config::DEFAULT_MAX_STEPS_PER_SHOT)]
    pub max_steps: u64,

    /// Maximum state-vector memory in MiB
    #[arg(long, default_value_t = 256)]
    pub max_memory_mb: u64,

    /// Print every executed instruction
    #[arg(long)]
    pub trace: bool,

    /// Print the final state vector (basis states with non-zero amplitude)
    #[arg(long)]
    pub state: bool,

    /// Print the execution summary as JSON
    #[arg(long)]
    pub json: bool,
}

impl ExecutionArgs {
    /// Build a [`RunConfig`] from the arguments.
    #[must_use]
    pub fn to_config(&self) -> RunConfig {
        RunConfig {
            shots: self.shots,
            seed: self.seed,
            max_steps_per_shot: self.max_steps,
            max_memory_bytes: self.max_memory_mb.saturating_mul(1 << 20),
            trace_capacity: if self.trace { 16_384 } else { 256 },
            max_total_steps: 0,
            max_qubits: qvm_isa::MAX_QUBITS,
        }
    }
}

/// `qvm assemble`
#[derive(Debug, Args)]
pub struct AssembleArgs {
    /// Source file (.qvma)
    pub input: PathBuf,

    /// Output bytecode file (defaults to <input>.qbc)
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Warnings are errors
    #[arg(long)]
    pub deny_warnings: bool,

    /// Print assembled bytecode size and instruction listing
    #[arg(short, long)]
    pub verbose: bool,
}

/// `qvm run`
#[derive(Debug, Args)]
pub struct RunArgs {
    /// Source file (.qvma), or a .qbc bytecode file
    pub input: PathBuf,

    /// Execution options
    #[command(flatten)]
    pub execution: ExecutionArgs,
}

/// `qvm exec`
#[derive(Debug, Args)]
pub struct ExecArgs {
    /// Bytecode file (.qbc)
    pub input: PathBuf,

    /// Execution options
    #[command(flatten)]
    pub execution: ExecutionArgs,
}

/// `qvm inspect`
#[derive(Debug, Args)]
pub struct InspectArgs {
    /// Bytecode file (.qbc)
    pub input: PathBuf,

    /// Print the disassembled listing
    #[arg(short, long)]
    pub listing: bool,

    /// Print the header and section table only
    #[arg(long)]
    pub header: bool,

    /// Print the structure as JSON
    #[arg(long)]
    pub json: bool,
}

/// `qvm tui`
#[derive(Debug, Args)]
pub struct TuiArgs {
    /// Program to load (.qvma or .qbc); defaults to the built-in examples
    pub input: Option<PathBuf>,

    /// PRNG seed used for the measurements of the TUI session
    #[arg(long)]
    pub seed: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_run_with_options() {
        let cli = Cli::try_parse_from([
            "qvm",
            "run",
            "examples/ghz.qvma",
            "--shots",
            "10000",
            "--seed",
            "42",
        ])
        .unwrap();
        match cli.command {
            Command::Run(args) => {
                assert_eq!(args.execution.shots, 10000);
                assert_eq!(args.execution.seed, Some(42));
                assert_eq!(args.input, PathBuf::from("examples/ghz.qvma"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_assemble_with_output() {
        let cli = Cli::try_parse_from(["qvm", "assemble", "a.qvma", "-o", "a.qbc"]).unwrap();
        match cli.command {
            Command::Assemble(args) => {
                assert_eq!(args.output, Some(PathBuf::from("a.qbc")));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_inspect_and_tui() {
        assert!(matches!(
            Cli::try_parse_from(["qvm", "inspect", "x.qbc", "--listing"]).unwrap().command,
            Command::Inspect(args) if args.listing
        ));
        assert!(matches!(
            Cli::try_parse_from(["qvm", "tui"]).unwrap().command,
            Command::Tui(args) if args.input.is_none()
        ));
        assert!(matches!(
            Cli::try_parse_from(["qvm", "tui", "bell.qvma"]).unwrap().command,
            Command::Tui(args) if args.input.is_some()
        ));
    }

    #[test]
    fn parses_exec_options() {
        let cli = Cli::try_parse_from(["qvm", "exec", "b.qbc", "--shots", "5", "--trace"]).unwrap();
        match cli.command {
            Command::Exec(args) => {
                assert_eq!(args.execution.shots, 5);
                assert!(args.execution.trace);
                let config = args.execution.to_config();
                assert_eq!(config.shots, 5);
                assert_eq!(config.max_memory_bytes, 256 << 20);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_subcommand() {
        assert!(Cli::try_parse_from(["qvm", "fly", "x"]).is_err());
    }
}
