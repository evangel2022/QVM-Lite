//! # qvm-assembler — the QVM-Lite assembler
//!
//! Translates QVM-Lite assembly (`.qvma`), see `docs/ASSEMBLY-SPEC.md`, into a
//! verified [`Program`](qvm_bytecode::Program).
//!
//! The pipeline is:
//!
//! ```text
//! source ──lex──▶ [Line] ──parse──▶ [ast::Item] ──lower──▶ Program ──validate──▶ Program
//!                          │               │
//!                          └── diagnostics ─┴── diagnostics ──▶ AssemblyReport
//! ```
//!
//! Diagnostics only *report*; they never abort the pipeline. The assembler
//! collects every diagnostic it can find (with source spans and fix-it hints)
//! so a user sees all their mistakes at once, which is the difference between a
//! toy and a usable tool in 2026.
//!
//! ```no_run
//! use qvm_assembler::assemble_str;
//!
//! let src = "QALLOC q0\nH q0\nMEASURE q0, r0\nHALT\n";
//! let report = assemble_str(src, "bell.qvma");
//! assert!(report.succeeded(), "{:?}", report.diagnostics);
//! assert_eq!(report.program.unwrap().instructions.len(), 4);
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(
    clippy::module_name_repetitions,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::doc_markdown
)]

pub mod assembler;
pub mod ast;
pub mod diagnostic;
pub mod lexer;
pub mod parser;
pub mod symbols;

pub use assembler::{assemble, assemble_file, assemble_str, AssemblyReport};
pub use diagnostic::{Diagnostic, DiagnosticCode, Severity, Span};
