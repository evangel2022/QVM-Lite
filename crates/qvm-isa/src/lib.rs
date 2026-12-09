//! # qvm-isa — QVM-Lite Quantum Instruction Set Architecture
//!
//! This crate is the single source of truth for the *stable* parts of the
//! QVM-Lite ISA:
//!
//! * the opcode table ([`OpCode`]) and its numeric values,
//! * the instruction classification ([`InstructionClass`]),
//! * operand byte widths ([`OpCode::operand_layout`]),
//! * hard architectural limits ([`limits`]),
//! * the [`Instruction`] record that the other crates pass around,
//! * textual instruction names and snippets of assembly syntax ([`dis`]).
//!
//! The crate is deliberately free of any dependency. Everything in here is
//! `no_std`-friendly, allocation-free in its hot paths and can be used from
//! the assembler, the bytecode codec, the VM, the CLI and the TUI alike.
//!
//! ## Encoding contract
//!
//! An instruction is encoded as one opcode byte followed by exactly
//! `OpCode::operand_layout()` operand bytes. Operand widths are fixed per
//! opcode, so an instruction with a known opcode always has a known encoded
//! length. The concrete file format (magic, header, sections, checksums) is
//! owned by `qvm-bytecode`; see `docs/BYTECODE-SPEC.md`.
//!
//! ## Instruction record
//!
//! The decoded form is [`Instruction`]. It is a flat record (not an enum) so
//! that the bytecode layer can re-encode it losslessly and so that encoding
//! never panics: [`Instruction::encode_into`] returns an [`EncodeError`]
//! instead of panicking when the payload does not match the opcode.
//!
//! ## Versioning
//!
//! This crate mirrors the ISA version that KIT defines (`v1`). Additive
//! changes (new opcodes that older VMs must reject) keep `ISA_MAJOR` and bump
//! `ISA_MINOR`; semantic or layout changes bump `ISA_MAJOR`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(
    clippy::module_name_repetitions,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::cast_lossless
)]

pub mod dis;
pub mod encoding;
pub mod error;
pub mod instruction;
pub mod limits;
pub mod opcode;

pub use encoding::{decode_body, DecodeStep};
pub use error::{DecodeError, EncodeError};
pub use instruction::{Instruction, Operand};
pub use limits::{
    ADDRESS_MASK, ADDRESS_MAX, CLASSICAL_REGISTER_WORDS, CLASSICAL_RESULT_BITS,
    MAX_CLASSICAL_REGISTERS, MAX_INSTRUCTIONS, MAX_PROGRAM_SIZE, MAX_QUANTUM_REGISTERS, MAX_QUBITS,
};
pub use opcode::{InstructionClass, OpCode};

/// ISA major version understood by this crate.
///
/// Encoded in every bytecode file header. A file whose major version differs
/// from this value MUST be rejected by the loader.
pub const ISA_MAJOR: u16 = 1;

/// ISA minor version understood by this crate.
///
/// Minor versions are backwards compatible: a VM with a *higher* minor version
/// may load older bytecode. A VM with a lower minor version than the file
/// declares MUST reject the file (it may contain opcodes it does not know).
pub const ISA_MINOR: u16 = 0;

/// Human readable name of the ISA version, e.g. `qvm-isa/1.0`.
#[must_use]
pub fn isa_version_string() -> String {
    format!("qvm-isa/{ISA_MAJOR}.{ISA_MINOR}")
}

/// Bytecode opcode space width in bits (one byte per opcode).
pub const OPCODE_BITS: u32 = 8;
