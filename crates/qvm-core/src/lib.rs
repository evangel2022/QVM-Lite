//! # qvm-core — the QVM-Lite execution core
//!
//! This crate contains everything needed to *run* a QVM-Lite program, and
//! nothing else. The CLI and the TUI are thin shells around [`Vm`]; neither of
//! them re-implements simulation logic.
//!
//! ## Layers
//!
//! ```text
//! ┌────────────────────────────────────────────────────────────┐
//! │ Vm            instruction loop, PC, registers, tracing      │
//! ├────────────────────────────────────────────────────────────┤
//! │ QuantumMachine  shot lifecycle, qubit binding, measurement  │
//! ├────────────────────────────────────────────────────────────┤
//! │ StateVector    2^n complex amplitudes, gate kernels          │
//! ├────────────────────────────────────────────────────────────┤
//! │ rng            seeded ChaCha-based sampler                  │
//! └────────────────────────────────────────────────────────────┘
//! ```
//!
//! ## Qubit ordering (normative)
//!
//! The state vector is stored in **little-endian** order: the amplitude of the
//! computational basis state `|b_{n-1} ... b_1 b_0>` lives at index
//! `Σ b_i · 2^i`. In other words **`q0` is the least significant bit** of the
//! index. This convention is used consistently by every gate, by measurement
//! and by the result formatter, and is verified by the CNOT/Bell tests.
//!
//! ## Determinism
//!
//! Measurement outcomes come from a seeded PRNG ([`rand_chacha::ChaCha20Rng`]).
//! With an explicit seed, a program run twice produces byte-identical results
//! on every platform, which the CLI exposes as `--seed`.
//!
//! ## Resource safety
//!
//! * [`MAX_QUBITS`](qvm_isa::MAX_QUBITS) hard-caps the state vector at 65 536
//!   amplitudes.
//! * [`RunConfig`] caps the total memory estimate, the shot count and the
//!   number of executed instructions per shot (the "fuel"), so no program can
//!   hang the machine or exhaust memory.
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(
    clippy::module_name_repetitions,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    clippy::needless_range_loop,
    clippy::too_many_arguments
)]

pub mod amplitude;
pub mod config;
pub mod gates;
pub mod machine;
pub mod rng;
pub mod state;
pub mod trace;
pub mod vm;

pub use amplitude::Amplitude;
pub use config::RunConfig;
pub use gates as Gates;
pub use machine::{MeasurementRecord, QuantumMachine};
pub use rng::Sampler;
pub use state::{StateVector, MAX_AMPLITUDES};
pub use trace::{StepRecord, StepStatus, Trace};
pub use vm::{
    ExecutionSummary, OutcomeCounts, RegisterSnapshot, ShotOutcome, Snapshot, Vm, VmError, VmState,
};
