//! # qvm-tui — interactive terminal interface for QVM-Lite
//!
//! The TUI is a *view* over [`qvm_core::Vm`]: every panel reads the VM's state
//! through [`Appearance`]-independent [`App`] state, and every key that changes
//! something does so by calling the same VM methods the CLI uses.
//!
//! The module is split so that almost all of it is testable without a terminal:
//!
//! * [`app`] — application state machine (loading, running, stepping, pausing),
//! * [`layout`] — panel layout with degradation for small terminals,
//! * [`ui`] — Ratatui widgets,
//! * [`terminal`] — terminal setup/restore and the event loop.
//!
//! The TUI never panics on terminal errors: it restores the terminal and reports
//! the problem, and it is never linked into the CLI's execution path (the CLI
//! only calls [`run_cli`] for `qvm tui`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(
    clippy::module_name_repetitions,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation
)]

pub mod app;
pub mod layout;
pub mod terminal;
pub mod ui;

pub use app::{App, KeyAction, RunMode};
pub use terminal::{run_cli, TerminalSession};
