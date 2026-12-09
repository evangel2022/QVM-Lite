//! Resource limits of the bytecode container.

/// Absolute maximum size of a bytecode file, in bytes (4 MiB).
///
/// Files larger than this are rejected by the loader before any allocation.
pub const MAX_FILE_SIZE: usize = 4 << 20;

/// Maximum size of the instruction section, in bytes (1 MiB).
pub const MAX_INSTRUCTION_SECTION: usize = 1 << 20;

/// Maximum number of instructions in a program.
pub const MAX_INSTRUCTIONS: u32 = 1 << 16;

/// Maximum number of source-map entries.
pub const MAX_SOURCE_LINES: u32 = 1 << 20;

/// Maximum number of constant-pool entries.
pub const MAX_CONSTANTS: u32 = 1 << 12;

/// Maximum number of sections (the section table is at most this long).
pub const MAX_SECTIONS: u16 = 16;

/// Maximum length of a single string stored in a section, in bytes.
pub const MAX_STRING_LEN: usize = 1 << 16;

const _: () = assert!(MAX_INSTRUCTION_SECTION < MAX_FILE_SIZE);
