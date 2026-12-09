//! Sections of the QVM-Lite bytecode container.

use crate::BytecodeError;

/// Identifier of a section inside the payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum SectionId {
    /// Encoded instructions (required).
    Code = 1,
    /// Source mapping: instruction → source line/column (optional).
    SourceMap = 2,
    /// String constant pool: entry 0 is the original source file name.
    Constants = 3,
    /// Human readable comments / metadata (`key=value` lines).
    Metadata = 4,
}

impl SectionId {
    /// Numeric identifier used on disk.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Parse a section id.
    ///
    /// # Errors
    ///
    /// Returns [`BytecodeError::UnknownSection`] for undefined ids.
    pub const fn from_u8(byte: u8) -> Result<Self, BytecodeError> {
        match byte {
            1 => Ok(Self::Code),
            2 => Ok(Self::SourceMap),
            3 => Ok(Self::Constants),
            4 => Ok(Self::Metadata),
            other => Err(BytecodeError::UnknownSection(other)),
        }
    }

    /// Stable lower-case name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::SourceMap => "source-map",
            Self::Constants => "constants",
            Self::Metadata => "metadata",
        }
    }

    /// `true` when the section must be present in every file.
    #[must_use]
    pub const fn is_required(self) -> bool {
        matches!(self, Self::Code)
    }
}

/// A raw section: identifier plus payload bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// Section identifier.
    pub id: SectionId,
    /// Payload bytes.
    pub data: Vec<u8>,
}

impl Section {
    /// Construct a section.
    #[must_use]
    pub fn new(id: SectionId, data: Vec<u8>) -> Self {
        Self { id, data }
    }

    /// Length of the payload in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// `true` when the payload is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}
