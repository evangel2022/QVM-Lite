//! # qvm-cli — the `qvm` command line interface
//!
//! Every subcommand is a thin wrapper around the library crates:
//!
//! * `qvm assemble` — assembler → bytecode file
//! * `qvm run` — assembly or bytecode → execution results
//! * `qvm exec` — bytecode → execution results
//! * `qvm inspect` — bytecode → structural report (header, sections, listing)
//! * `qvm tui` — interactive terminal UI
//!
//! The CLI never starts the TUI unless asked, so `qvm run` / `qvm assemble` are
//! usable in scripts and CI where no terminal is attached.
//!
//! ## Exit codes
//!
//! | code | meaning |
//! |------|---------|
//! | 0    | success |
//! | 1    | execution/verification failure (bad program, bad bytecode, runtime error) |
//! | 2    | usage error (bad arguments, missing input file) |
//!
//! See `docs/CLI.md`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(
    clippy::module_name_repetitions,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::cast_precision_loss
)]

pub mod cli;
pub mod commands;
pub mod output;

pub use cli::{Cli, Command};
