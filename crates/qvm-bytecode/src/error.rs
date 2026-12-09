//! Errors produced by the bytecode container.

use std::fmt;

/// Every way loading, verifying or serialising a program can fail.
///
/// The variants are stable and machine-checkable so that CLI tests can assert
/// on the *kind* of failure rather than on message text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BytecodeError {
    /// The file does not start with the `QVMB` magic.
    BadMagic {
        /// The four bytes that were found.
        found: [u8; 4],
    },
    /// The file is too short to contain a complete header.
    Truncated {
        /// Bytes required.
        needed: usize,
        /// Bytes available.
        available: usize,
    },
    /// The file exceeds the hard size limit.
    FileTooLarge {
        /// Actual size.
        size: usize,
        /// Allowed maximum size.
        limit: usize,
    },
    /// The container format major version is not supported.
    UnsupportedFormatVersion {
        /// Major version declared by the file.
        major: u16,
        /// Minor version declared by the file.
        minor: u16,
    },
    /// The ISA version declared by the file is not supported.
    UnsupportedIsaVersion {
        /// ISA major declared by the file.
        major: u16,
        /// ISA minor declared by the file.
        minor: u16,
    },
    /// The header checksum does not match.
    HeaderChecksum {
        /// Checksum stored in the file.
        expected: u32,
        /// Checksum computed over the header bytes.
        actual: u32,
    },
    /// A section's checksum does not match.
    SectionChecksum {
        /// Section whose checksum failed.
        section: u8,
        /// Checksum stored in the file.
        expected: u32,
        /// Checksum computed over the section bytes.
        actual: u32,
    },
    /// The section table contains an unknown section id.
    UnknownSection(u8),
    /// The same section appears twice.
    DuplicateSection(u8),
    /// The section table is longer than the format allows.
    TooManySections(usize),
    /// The required code section is missing.
    MissingCodeSection,
    /// A section entry points outside the payload.
    SectionOutOfBounds {
        /// Section id.
        section: u8,
        /// Declared offset.
        offset: u32,
        /// Declared length.
        length: u32,
        /// Payload length.
        payload: usize,
    },
    /// Sections overlap each other.
    OverlappingSections {
        /// First section id.
        a: u8,
        /// Second section id.
        b: u8,
    },
    /// The payload length declared in the header disagrees with the file size.
    PayloadLengthMismatch {
        /// Declared payload length.
        declared: u32,
        /// Actual number of bytes after the header and the section table.
        actual: usize,
    },
    /// The declared instruction count does not match the code section.
    InstructionCountMismatch {
        /// Declared count.
        declared: u32,
        /// Count obtained by decoding.
        decoded: u32,
    },
    /// The instruction section is larger than the limit.
    InstructionSectionTooLarge {
        /// Actual size in bytes.
        size: usize,
        /// Allowed maximum size.
        limit: usize,
    },
    /// The instruction section does not decode into whole instructions.
    Decode {
        /// Offset inside the instruction section.
        offset: usize,
        /// Human readable reason.
        reason: String,
    },
    /// An unknown or unsupported opcode was found.
    UnknownOpcode {
        /// Offset inside the instruction section.
        offset: usize,
        /// The opcode byte.
        byte: u8,
    },
    /// An instruction carries non-zero data in bytes the opcode does not use.
    ReservedOperandBits {
        /// Instruction index.
        index: u32,
    },
    /// A register operand is outside the architectural register file.
    RegisterOutOfRange {
        /// Instruction index.
        index: u32,
        /// Operand kind (`quantum` or `classical`).
        kind: &'static str,
        /// The register index.
        register: u8,
    },
    /// A jump target is not the start of an instruction inside the code section.
    InvalidJumpTarget {
        /// Instruction index.
        index: u32,
        /// The target address.
        target: u32,
    },
    /// The program has no `HALT` instruction, so it could never terminate.
    MissingTerminator,
    /// The metadata section is malformed.
    BadMetadata(String),
    /// The source-map section is malformed.
    BadSourceMap(String),
    /// The constants section is malformed.
    BadConstants(String),
    /// A field that must be zero is not.
    ReservedFieldNotZero {
        /// Human readable location.
        location: &'static str,
    },
    /// The declared qubit count is outside the architecture.
    QuibitCountOutOfRange {
        /// Declared count.
        count: u32,
    },
    /// The declared qubit count is smaller than the program actually uses.
    DeclaredQubitCountTooSmall {
        /// Declared count.
        declared: u32,
        /// Minimum count implied by the instructions.
        required: u32,
    },
    /// Writing the file failed (I/O).
    Io(String),
}

impl fmt::Display for BytecodeError {
    #[allow(clippy::too_many_lines)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic { found } => write!(
                f,
                "not a QVM-Lite bytecode file: bad magic {found:02X?} (expected \"QVMB\")"
            ),
            Self::Truncated { needed, available } => {
                write!(f, "file truncated: needs at least {needed} bytes, found {available}")
            }
            Self::FileTooLarge { size, limit } => {
                write!(f, "file too large: {size} bytes exceeds the {limit} byte limit")
            }
            Self::UnsupportedFormatVersion { major, minor } => write!(
                f,
                "unsupported bytecode format version {major}.{minor}; this build supports 1.x"
            ),
            Self::UnsupportedIsaVersion { major, minor } => write!(
                f,
                "bytecode targets ISA {major}.{minor}; this build implements ISA {}.{}",
                qvm_isa::ISA_MAJOR,
                qvm_isa::ISA_MINOR
            ),
            Self::HeaderChecksum { expected, actual } => write!(
                f,
                "header checksum mismatch: file stores {expected:#010X}, computed {actual:#010X}"
            ),
            Self::SectionChecksum {
                section,
                expected,
                actual,
            } => write!(
                f,
                "section {section} checksum mismatch: file stores {expected:#010X}, computed {actual:#010X}"
            ),
            Self::UnknownSection(id) => write!(f, "unknown section id {id}"),
            Self::DuplicateSection(id) => write!(f, "duplicate section id {id}"),
            Self::TooManySections(n) => write!(f, "too many sections: {n}"),
            Self::MissingCodeSection => f.write_str("missing required code section"),
            Self::SectionOutOfBounds {
                section,
                offset,
                length,
                payload,
            } => write!(
                f,
                "section {section} [{offset}, {offset}+{length}) is outside the {payload} byte payload"
            ),
            Self::OverlappingSections { a, b } => {
                write!(f, "sections {a} and {b} overlap")
            }
            Self::PayloadLengthMismatch { declared, actual } => {
                write!(f, "payload length mismatch: header says {declared}, file has {actual}")
            }
            Self::InstructionCountMismatch { declared, decoded } => write!(
                f,
                "instruction count mismatch: header says {declared}, decoded {decoded}"
            ),
            Self::InstructionSectionTooLarge { size, limit } => write!(
                f,
                "instruction section too large: {size} bytes exceeds the {limit} byte limit"
            ),
            Self::Decode { offset, reason } => {
                write!(f, "malformed instruction body at offset {offset}: {reason}")
            }
            Self::UnknownOpcode { offset, byte } => {
                write!(f, "unknown opcode {byte:#04X} at instruction offset {offset}")
            }
            Self::ReservedOperandBits { index } => write!(
                f,
                "instruction #{index} sets operand bytes that its opcode does not use"
            ),
            Self::RegisterOutOfRange {
                index,
                kind,
                register,
            } => write!(
                f,
                "instruction #{index} references out-of-range {kind} register {register}"
            ),
            Self::InvalidJumpTarget { index, target } => write!(
                f,
                "instruction #{index} jumps to {target}, which is past the last instruction (targets are 0..instruction_count-1)"
            ),
            Self::MissingTerminator => {
                f.write_str("program contains no HALT instruction and can never terminate")
            }
            Self::BadMetadata(m) => write!(f, "malformed metadata section: {m}"),
            Self::BadSourceMap(m) => write!(f, "malformed source map section: {m}"),
            Self::BadConstants(m) => write!(f, "malformed constants section: {m}"),
            Self::ReservedFieldNotZero { location } => {
                write!(f, "reserved field at {location} must be zero")
            }
            Self::QuibitCountOutOfRange { count } => write!(
                f,
                "declared qubit count {count} exceeds the architecture limit of {}",
                qvm_isa::MAX_QUBITS
            ),
            Self::DeclaredQubitCountTooSmall { declared, required } => write!(
                f,
                "declared qubit count {declared} is smaller than the {required} qubits the program uses"
            ),
            Self::Io(m) => write!(f, "I/O error: {m}"),
        }
    }
}

impl std::error::Error for BytecodeError {}

impl From<std::io::Error> for BytecodeError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}
