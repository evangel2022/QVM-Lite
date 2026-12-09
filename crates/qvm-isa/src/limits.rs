//! Architectural limits shared by every QVM-Lite component.
//!
//! These constants are *hard* limits of ISA v1. They are enforced by the
//! assembler, the bytecode verifier and the VM. Resource limits that are
//! configurable at run time (memory ceiling, shot count, step fuel) live in
//! `qvm-core::config`.

/// Maximum number of quantum registers addressable by an instruction.
///
/// Quantum register operands are single bytes, but the architecture caps the
/// register file at 32 registers to keep validation strict and predictable.
pub const MAX_QUANTUM_REGISTERS: u16 = 32;

/// Maximum number of physical qubits a single shot may allocate.
///
/// This bounds the state vector to `2^16 = 65_536` complex amplitudes
/// (1 MiB of `f64` pairs) and makes invalid indices cheap to detect.
pub const MAX_QUBITS: u16 = 16;

/// Maximum number of classical registers addressable by an instruction.
///
/// The classical register file is one `u64` word, so the limit is 64. Only the
/// first [`CLASSICAL_RESULT_BITS`] are visible in the summary bit string (one
/// name `MEASURE` per register would otherwise produce unusably long results).
pub const MAX_CLASSICAL_REGISTERS: u16 = 64;

/// Number of classical registers whose value appears in run summaries.
pub const CLASSICAL_RESULT_BITS: u16 = 16;

/// Words backing the classical register file.
pub const CLASSICAL_REGISTER_WORDS: usize = 1;

/// Maximum encoded program size in bytes (including header and sections).
pub const MAX_PROGRAM_SIZE: u32 = 1 << 20;

/// Maximum number of instructions in a program.
pub const MAX_INSTRUCTIONS: u32 = 1 << 16;

/// Jump addresses are `u16`; so is the maximum instruction address.
pub const ADDRESS_MASK: u32 = u16::MAX as u32;

/// Largest jump target.
pub const ADDRESS_MAX: u16 = u16::MAX;

const _: () = assert!(
    MAX_QUBITS <= 30,
    "state vector must fit comfortably in memory"
);
const _: () = assert!(MAX_QUANTUM_REGISTERS <= 256, "register operands are bytes");
const _: () = assert!(MAX_CLASSICAL_REGISTERS as usize <= CLASSICAL_REGISTER_WORDS * 64);
const _: () = assert!(CLASSICAL_RESULT_BITS <= MAX_CLASSICAL_REGISTERS);
