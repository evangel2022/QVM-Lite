//! `qvm` entry point.

use std::process::ExitCode;

use clap::Parser;
use qvm_cli::cli::{Cli, Command};
use qvm_cli::commands;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let outcome = match &cli.command {
        Command::Assemble(args) => commands::assemble(args),
        Command::Run(args) => commands::run(args),
        Command::Exec(args) => commands::exec(args),
        Command::Inspect(args) => commands::inspect(args),
        Command::Examples => commands::examples(),
        Command::Tui(args) => run_tui(args),
    };
    outcome.emit();
    // `ExitCode` only supports u8; map the small documented set directly.
    ExitCode::from(u8::try_from(outcome.exit_code).unwrap_or(1))
}

fn run_tui(args: &qvm_cli::cli::TuiArgs) -> commands::CommandOutcome {
    match qvm_tui::run_cli(args.input.as_deref(), args.seed) {
        Ok(()) => commands::CommandOutcome::ok(""),
        Err(e) => commands::CommandOutcome::fail(commands::EXIT_FAILURE, format!("error: {e}\n")),
    }
}
