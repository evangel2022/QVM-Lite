//! # qvm-bytecode — the QVM-Lite bytecode container
//!
//! This crate owns the *stable on-disk format* produced by `qvm assemble` and
//! consumed by `qvm exec`, `qvm inspect` and the TUI. The normative description
//! is `docs/BYTECODE-SPEC.md`; this module is its executable reference.
//!
//! ## Design rules
//!
//! 1. **No struct dumps.** The file is built byte by byte with little-endian
//!    scalars. Rust in-memory layout (`repr(Rust)`, padding, `usize` width) never
//!    leaks into the format.
//! 2. **Everything is validated before use.** Loading checks magic, version,
//!    header checksum, section bounds, section checksums, opcode validity,
//!    operand ranges, reserved bytes, jump targets and terminator presence.
//! 3. **Bounded work.** The loader refuses files larger than
//!    [`limits::MAX_FILE_SIZE`] and instruction sections larger than
//!    [`limits::MAX_INSTRUCTION_SECTION`] before allocating.
//!
//! ## Layout
//!
//! ```text
//! offset  size  field
//! 0       4     magic  "QVMB"
//! 4       2     format version (major.minor packed) = 0x0100
//! 6       2     ISA major
//! 8       2     ISA minor
//! 10      1     flags (bit0 = has source map)
//! 11      1     reserved (must be 0)
//! 12      2     section count
//! 14      4     instruction count
//! 18      4     declared qubit count (hint, verified by the VM)
//! 22      2     declared classical register count
//! 24      8     payload length in bytes (all sections)
//! 32      4     header checksum (CRC-32 of bytes 0..32)
//! 36      ...   section table
//!         ...   payload
//! ```
//!
//! Section table entries are 12 bytes: `u8 id`, `u8 reserved(=0)`,
//! `u16 reserved(=0)`, `u32 offset`, `u32 length`; offsets are relative to the
//! start of the payload, and all checksums are CRC-32 (IEEE 802.3, the same
//! polynomial used by PNG and zlib).

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(
    clippy::module_name_repetitions,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::cast_lossless,
    clippy::cast_possible_truncation
)]

pub mod checksum;
pub mod error;
pub mod file;
pub mod limits;
pub mod section;

pub use error::BytecodeError;
pub use file::{ConstantEntry, Program, SourceLine, SourceMap};
pub use section::{Section, SectionId};

/// Magic bytes identifying a QVM-Lite bytecode file: `QVMB`.
pub const MAGIC: [u8; 4] = *b"QVMB";

/// Bytecode container format major version.
pub const FORMAT_MAJOR: u16 = 1;

/// Bytecode container format minor version.
pub const FORMAT_MINOR: u16 = 0;

/// The packed format version (`(major << 8) | minor`).
pub const FORMAT_VERSION: u16 = (FORMAT_MAJOR << 8) | FORMAT_MINOR;

/// Size of the fixed header checksum, in bytes.
pub const HEADER_CRC_SIZE: usize = 4;

/// Size of the fixed file header (including the checksum), in bytes.
pub const HEADER_SIZE: usize = HEADER_CRC_SIZE + 32;

/// Size of one section table entry, in bytes.
pub const SECTION_ENTRY_SIZE: usize = 12;

/// Human readable container version, e.g. `QVMB/1.0 (qvm-isa/1.0)`.
#[must_use]
pub fn format_version_string() -> String {
    format!(
        "QVMB/{FORMAT_MAJOR}.{FORMAT_MINOR} ({})",
        qvm_isa::isa_version_string()
    )
}
