//! Error types for instruction decoding and encoding.

use std::fmt;

/// Failure while decoding raw bytes into instructions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// The input ended in the middle of an instruction.
    UnexpectedEnd {
        /// Offset into the instruction body where decoding started.
        offset: usize,
        /// Bytes required by the instruction.
        needed: usize,
        /// Bytes actually available.
        available: usize,
    },
    /// The opcode byte is not defined in ISA v1.
    UnknownOpcode(u8),
    /// The instruction body does not consist of complete instructions.
    TrailingBytes {
        /// Offset of the first trailing byte.
        offset: usize,
        /// Number of trailing bytes.
        count: usize,
    },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEnd {
                offset,
                needed,
                available,
            } => write!(
                f,
                "instruction at byte offset {offset} needs {needed} bytes but only {available} remain"
            ),
            Self::UnknownOpcode(byte) => {
                write!(f, "unknown opcode 0x{byte:02X} (not defined in ISA v1)")
            }
            Self::TrailingBytes { offset, count } => write!(
                f,
                "{count} trailing byte(s) at offset {offset} do not form a complete instruction"
            ),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Failure while encoding an instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    /// A register operand does not fit the architectural register file.
    RegisterOutOfRange {
        /// Mnemonic of the offending instruction.
        op: &'static str,
        /// The offending register index.
        register: u8,
    },
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RegisterOutOfRange { op, register } => write!(
                f,
                "{op}: register index {register} exceeds the architectural register file"
            ),
        }
    }
}

impl std::error::Error for EncodeError {}
