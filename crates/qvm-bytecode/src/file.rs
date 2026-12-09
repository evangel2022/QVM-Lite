//! The in-memory representation of a QVM-Lite program and its on-disk codec.
//!
//! [`Program`] is what the assembler produces, what the VM executes and what
//! `qvm inspect` describes. [`Program::to_bytes`] serialises it and
//! [`Program::from_bytes`] parses *and fully verifies* it.

use std::fmt;

use qvm_isa::{Instruction, OpCode};

use crate::checksum::crc32;
use crate::limits;
use crate::section::{Section, SectionId};
use crate::{BytecodeError, FORMAT_MAJOR, FORMAT_MINOR, HEADER_SIZE, MAGIC, SECTION_ENTRY_SIZE};

/// One entry of the string constant pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstantEntry {
    /// The string. Entry 0 is by convention the source file name.
    pub value: String,
}

impl ConstantEntry {
    /// Construct a constant entry.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
        }
    }
}

/// One section-table entry, as parsed from a file.
#[derive(Debug, Clone, Copy)]
struct Entry {
    id: SectionId,
    offset: u32,
    length: u32,
}

/// A record mapping one instruction index to a source location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceLine {
    /// Instruction index (0-based).
    pub instruction: u32,
    /// 1-based source line.
    pub line: u32,
    /// 1-based source column.
    pub column: u32,
    /// Index into the constants pool of the source text for this line.
    pub text_constant: u32,
}

/// Source map: the list of [`SourceLine`] records of a program.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceMap {
    /// Sorted by instruction index.
    pub lines: Vec<SourceLine>,
}

impl SourceMap {
    /// `true` when no records are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Look up the source record for an instruction index.
    #[must_use]
    pub fn lookup(&self, instruction: u32) -> Option<&SourceLine> {
        self.lines
            .binary_search_by_key(&instruction, |l| l.instruction)
            .ok()
            .map(|i| &self.lines[i])
    }
}

/// A verified QVM-Lite program.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Program {
    /// Decoded instructions, in execution order.
    pub instructions: Vec<Instruction>,
    /// Number of physical qubits the program needs at peak (assembler estimate,
    /// re-verified by the VM against its own configuration).
    pub qubit_count: u32,
    /// Number of classical registers used.
    pub classical_registers: u16,
    /// Optional source mapping.
    pub source_map: SourceMap,
    /// String constant pool; entry 0 is the source file name when present.
    pub constants: Vec<String>,
    /// Free-form metadata (sorted `key=value` entries).
    pub metadata: Vec<(String, String)>,
}

impl Program {
    /// Build a program from instructions without any extra sections.
    #[must_use]
    pub fn new(instructions: Vec<Instruction>) -> Self {
        Self {
            instructions,
            ..Self::default()
        }
    }

    /// Number of instructions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.instructions.len()
    }

    /// `true` when the program has no instructions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.instructions.is_empty()
    }

    /// The original source file name, if recorded in the constant pool.
    #[must_use]
    pub fn source_name(&self) -> Option<&str> {
        self.constants.first().map(String::as_str)
    }

    /// Note a metadata entry (replacing an existing key).
    pub fn set_metadata(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        if let Some(slot) = self.metadata.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = value;
        } else {
            self.metadata.push((key, value));
        }
        self.metadata.sort();
    }

    /// Look up a metadata entry.
    #[must_use]
    pub fn metadata(&self, key: &str) -> Option<&str> {
        self.metadata
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    // ---------------------------------------------------------------- encode

    /// Serialise the program into a complete bytecode file.
    ///
    /// # Errors
    ///
    /// Returns an error if the program violates a structural limit (too many
    /// instructions, oversized strings, ...). The result is *not* re-verified
    /// for semantic validity: call [`Program::validate`] first if the program
    /// did not come from the assembler.
    #[allow(clippy::too_many_lines)]
    pub fn to_bytes(&self) -> Result<Vec<u8>, BytecodeError> {
        if self.instructions.len() as u32 > limits::MAX_INSTRUCTIONS {
            return Err(BytecodeError::InstructionCountMismatch {
                declared: u32::try_from(self.instructions.len()).unwrap_or(u32::MAX),
                decoded: limits::MAX_INSTRUCTIONS,
            });
        }
        let mut code = Vec::with_capacity(self.instructions.len() * 3);
        for instr in &self.instructions {
            instr
                .encode_into(&mut code)
                .map_err(|e| BytecodeError::Decode {
                    offset: code.len(),
                    reason: e.to_string(),
                })?;
        }

        let mut sections: Vec<Section> = Vec::with_capacity(4);
        sections.push(Section::new(SectionId::Code, code));

        if !self.source_map.is_empty() {
            let mut data = Vec::with_capacity(self.source_map.lines.len() * 14);
            data.extend_from_slice(&(self.source_map.lines.len() as u32).to_le_bytes());
            for line in &self.source_map.lines {
                data.extend_from_slice(&line.instruction.to_le_bytes());
                data.extend_from_slice(&line.line.to_le_bytes());
                data.extend_from_slice(&line.column.to_le_bytes());
                data.extend_from_slice(&line.text_constant.to_le_bytes());
            }
            data.extend_from_slice(&crc32(&data).to_le_bytes());
            sections.push(Section::new(SectionId::SourceMap, data));
        }

        if !self.constants.is_empty() {
            let mut data = Vec::new();
            data.extend_from_slice(&(self.constants.len() as u32).to_le_bytes());
            for s in &self.constants {
                let bytes = s.as_bytes();
                if bytes.len() > limits::MAX_STRING_LEN {
                    return Err(BytecodeError::BadConstants(format!(
                        "string of {} bytes exceeds the {} byte limit",
                        bytes.len(),
                        limits::MAX_STRING_LEN
                    )));
                }
                data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                data.extend_from_slice(bytes);
            }
            data.extend_from_slice(&crc32(&data).to_le_bytes());
            sections.push(Section::new(SectionId::Constants, data));
        }

        if !self.metadata.is_empty() {
            let mut text = String::new();
            for (k, v) in &self.metadata {
                if k.contains('=') || k.contains('\n') || v.contains('\n') || v.contains('=') {
                    return Err(BytecodeError::BadMetadata(format!(
                        "key or value contains a reserved character: {k}={v}"
                    )));
                }
                text.push_str(k);
                text.push('=');
                text.push_str(v);
                text.push('\n');
            }
            let mut data = text.into_bytes();
            data.extend_from_slice(&crc32(&data).to_le_bytes());
            sections.push(Section::new(SectionId::Metadata, data));
        }

        if (sections.len() as u16) > limits::MAX_SECTIONS {
            return Err(BytecodeError::TooManySections(sections.len()));
        }

        let payload_len: usize = sections.iter().map(Section::len).sum();
        if HEADER_SIZE + sections.len() * SECTION_ENTRY_SIZE + payload_len > limits::MAX_FILE_SIZE {
            return Err(BytecodeError::FileTooLarge {
                size: HEADER_SIZE + sections.len() * SECTION_ENTRY_SIZE + payload_len,
                limit: limits::MAX_FILE_SIZE,
            });
        }

        let mut out =
            Vec::with_capacity(HEADER_SIZE + sections.len() * SECTION_ENTRY_SIZE + payload_len);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&crate::FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&qvm_isa::ISA_MAJOR.to_le_bytes());
        out.extend_from_slice(&qvm_isa::ISA_MINOR.to_le_bytes());
        let has_source = !self.source_map.is_empty();
        out.push(u8::from(has_source));
        out.push(0);
        out.extend_from_slice(&(sections.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.instructions.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.qubit_count.to_le_bytes());
        out.extend_from_slice(&self.classical_registers.to_le_bytes());
        out.extend_from_slice(&(payload_len as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // reserved, must be zero
        debug_assert_eq!(out.len(), HEADER_SIZE - crate::HEADER_CRC_SIZE);
        let header_crc = crc32(&out);
        out.extend_from_slice(&header_crc.to_le_bytes());

        let mut payload_offset = 0u32;
        let mut table = Vec::with_capacity(sections.len() * SECTION_ENTRY_SIZE);
        for s in &sections {
            table.push(s.id.as_u8());
            table.push(0);
            table.extend_from_slice(&u16::MIN.to_le_bytes());
            table.extend_from_slice(&payload_offset.to_le_bytes());
            table.extend_from_slice(&(s.len() as u32).to_le_bytes());
            payload_offset += s.len() as u32;
        }
        out.extend_from_slice(&table);
        for s in &sections {
            out.extend_from_slice(&s.data);
        }
        Ok(out)
    }

    // ---------------------------------------------------------------- decode

    /// Parse and fully verify a bytecode file.
    ///
    /// # Errors
    ///
    /// Returns the first [`BytecodeError`] encountered, in this check order:
    /// size/magic, header checksum, format and ISA version, instruction count,
    /// section table, section checksums, instruction decoding, structural
    /// validation (see [`Program::validate`]).
    #[allow(clippy::too_many_lines)]
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, BytecodeError> {
        if bytes.len() > limits::MAX_FILE_SIZE {
            return Err(BytecodeError::FileTooLarge {
                size: bytes.len(),
                limit: limits::MAX_FILE_SIZE,
            });
        }
        if bytes.len() < HEADER_SIZE {
            return Err(BytecodeError::Truncated {
                needed: HEADER_SIZE,
                available: bytes.len(),
            });
        }
        let mut magic = [0u8; 4];
        magic.copy_from_slice(&bytes[0..4]);
        if magic != MAGIC {
            return Err(BytecodeError::BadMagic { found: magic });
        }
        let stored_header_crc = u32::from_le_bytes(bytes[32..36].try_into().expect("4 bytes"));
        let actual_header_crc = crc32(&bytes[0..32]);
        if stored_header_crc != actual_header_crc {
            return Err(BytecodeError::HeaderChecksum {
                expected: stored_header_crc,
                actual: actual_header_crc,
            });
        }

        let format_version = u16::from_le_bytes(bytes[4..6].try_into().expect("2 bytes"));
        let (format_major, format_minor) = (format_version >> 8, format_version & 0xFF);
        if format_major != FORMAT_MAJOR || format_minor > FORMAT_MINOR {
            return Err(BytecodeError::UnsupportedFormatVersion {
                major: format_major,
                minor: format_minor,
            });
        }
        let isa_major = u16::from_le_bytes(bytes[6..8].try_into().expect("2 bytes"));
        let isa_minor = u16::from_le_bytes(bytes[8..10].try_into().expect("2 bytes"));
        if isa_major != qvm_isa::ISA_MAJOR || isa_minor > qvm_isa::ISA_MINOR {
            return Err(BytecodeError::UnsupportedIsaVersion {
                major: isa_major,
                minor: isa_minor,
            });
        }

        let flags = bytes[10];
        if flags & !0x01 != 0 {
            return Err(BytecodeError::ReservedFieldNotZero {
                location: "header.flags",
            });
        }
        if bytes[11] != 0 {
            return Err(BytecodeError::ReservedFieldNotZero {
                location: "header.reserved",
            });
        }

        let section_count = usize::from(u16::from_le_bytes(bytes[12..14].try_into().expect("2")));
        let instruction_count = u32::from_le_bytes(bytes[14..18].try_into().expect("4 bytes"));
        let qubit_count = u32::from_le_bytes(bytes[18..22].try_into().expect("4 bytes"));
        let classical_registers = u16::from_le_bytes(bytes[22..24].try_into().expect("2 bytes"));
        let payload_len = u32::from_le_bytes(bytes[24..28].try_into().expect("4 bytes"));
        if u32::from_le_bytes(bytes[28..32].try_into().expect("4 bytes")) != 0 {
            return Err(BytecodeError::ReservedFieldNotZero {
                location: "header.reserved32",
            });
        }

        if instruction_count > limits::MAX_INSTRUCTIONS {
            return Err(BytecodeError::InstructionCountMismatch {
                declared: instruction_count,
                decoded: limits::MAX_INSTRUCTIONS,
            });
        }
        if qubit_count > u32::from(qvm_isa::MAX_QUBITS) {
            return Err(BytecodeError::QuibitCountOutOfRange { count: qubit_count });
        }
        if section_count == 0 || section_count > usize::from(limits::MAX_SECTIONS) {
            return Err(BytecodeError::TooManySections(section_count));
        }

        let table_len =
            section_count
                .checked_mul(SECTION_ENTRY_SIZE)
                .ok_or(BytecodeError::Truncated {
                    needed: HEADER_SIZE,
                    available: bytes.len(),
                })?;
        let payload_start = HEADER_SIZE + table_len;
        if bytes.len() < payload_start {
            return Err(BytecodeError::Truncated {
                needed: payload_start,
                available: bytes.len(),
            });
        }
        let actual_payload = bytes.len() - payload_start;
        if payload_len as usize != actual_payload {
            return Err(BytecodeError::PayloadLengthMismatch {
                declared: payload_len,
                actual: actual_payload,
            });
        }

        // Parse and sanity-check the section table.
        let mut entries: Vec<Entry> = Vec::with_capacity(section_count);
        for i in 0..section_count {
            let base = HEADER_SIZE + i * SECTION_ENTRY_SIZE;
            let id_byte = bytes[base];
            if bytes[base + 1] != 0 || bytes[base + 2] != 0 || bytes[base + 3] != 0 {
                return Err(BytecodeError::ReservedFieldNotZero {
                    location: "section-table entry",
                });
            }
            let id = SectionId::from_u8(id_byte)?;
            let offset = u32::from_le_bytes(bytes[base + 4..base + 8].try_into().expect("4"));
            let length = u32::from_le_bytes(bytes[base + 8..base + 12].try_into().expect("4"));
            if entries.iter().any(|e| e.id == id) {
                return Err(BytecodeError::DuplicateSection(id_byte));
            }
            let end = u64::from(offset) + u64::from(length);
            if end > u64::from(payload_len) {
                return Err(BytecodeError::SectionOutOfBounds {
                    section: id_byte,
                    offset,
                    length,
                    payload: actual_payload,
                });
            }
            entries.push(Entry { id, offset, length });
        }
        for (i, a) in entries.iter().enumerate() {
            for b in entries.iter().skip(i + 1) {
                let a_end = u64::from(a.offset) + u64::from(a.length);
                let b_end = u64::from(b.offset) + u64::from(b.length);
                let overlap = u64::from(a.offset) < b_end && u64::from(b.offset) < a_end;
                if overlap {
                    return Err(BytecodeError::OverlappingSections {
                        a: a.id.as_u8(),
                        b: b.id.as_u8(),
                    });
                }
            }
        }

        let payload = &bytes[payload_start..];
        let find = |id: SectionId| entries.iter().find(|e| e.id == id).copied();
        let slice = |e: Entry| -> &[u8] {
            let start = e.offset as usize;
            &payload[start..start + e.length as usize]
        };

        // Verify the per-section checksums for the sections that carry one.
        for e in &entries {
            if matches!(e.id, SectionId::Code) {
                continue;
            }
            let data = slice(*e);
            if data.len() < 4 {
                return Err(BytecodeError::SectionOutOfBounds {
                    section: e.id.as_u8(),
                    offset: e.offset,
                    length: e.length,
                    payload: actual_payload,
                });
            }
            let (body, crc_bytes) = data.split_at(data.len() - 4);
            let expected = u32::from_le_bytes(crc_bytes.try_into().expect("4 bytes"));
            let actual = crc32(body);
            if expected != actual {
                return Err(BytecodeError::SectionChecksum {
                    section: e.id.as_u8(),
                    expected,
                    actual,
                });
            }
        }

        let code_entry = find(SectionId::Code).ok_or(BytecodeError::MissingCodeSection)?;
        if code_entry.length as usize > limits::MAX_INSTRUCTION_SECTION {
            return Err(BytecodeError::InstructionSectionTooLarge {
                size: code_entry.length as usize,
                limit: limits::MAX_INSTRUCTION_SECTION,
            });
        }
        let code = slice(code_entry);
        let instructions = qvm_isa::decode_body(code).map_err(|e| match e {
            qvm_isa::DecodeError::UnknownOpcode(byte) => {
                // Recompute the offset of the unknown opcode for a good message.
                let mut offset = 0usize;
                while offset < code.len() {
                    match qvm_isa::Instruction::decode(&code[offset..]) {
                        Ok((_, len)) => offset += len,
                        Err(_) => break,
                    }
                }
                BytecodeError::UnknownOpcode { offset, byte }
            }
            other => BytecodeError::Decode {
                offset: 0,
                reason: other.to_string(),
            },
        })?;
        if instructions.len() as u32 != instruction_count {
            return Err(BytecodeError::InstructionCountMismatch {
                declared: instruction_count,
                decoded: u32::try_from(instructions.len()).unwrap_or(u32::MAX),
            });
        }

        let mut constants = Vec::new();
        if let Some(e) = find(SectionId::Constants) {
            constants = decode_constants(slice(e))?;
        }

        let mut source_map = SourceMap::default();
        if let Some(e) = find(SectionId::SourceMap) {
            source_map = decode_source_map(slice(e))?;
            if source_map.lines.len() as u32 > limits::MAX_SOURCE_LINES {
                return Err(BytecodeError::BadSourceMap("too many records".into()));
            }
            if flags & 0x01 == 0 {
                return Err(BytecodeError::BadSourceMap(
                    "source map present but header flag bit0 is not set".into(),
                ));
            }
            for record in &source_map.lines {
                if (record.text_constant as usize) >= constants.len().max(1) {
                    return Err(BytecodeError::BadSourceMap(format!(
                        "source record references constant {} but the pool has {} entries",
                        record.text_constant,
                        constants.len()
                    )));
                }
            }
        }

        let mut metadata = Vec::new();
        if let Some(e) = find(SectionId::Metadata) {
            let data = slice(e);
            let text = std::str::from_utf8(&data[..data.len() - 4])
                .map_err(|_| BytecodeError::BadMetadata("metadata is not valid UTF-8".into()))?;
            for line in text.lines() {
                let Some((k, v)) = line.split_once('=') else {
                    return Err(BytecodeError::BadMetadata(format!(
                        "line without '=': {line}"
                    )));
                };
                if k.is_empty() {
                    return Err(BytecodeError::BadMetadata("empty metadata key".into()));
                }
                metadata.push((k.to_string(), v.to_string()));
            }
            metadata.sort();
        }

        let program = Self {
            instructions,
            qubit_count,
            classical_registers,
            source_map,
            constants,
            metadata,
        };
        program.validate()?;
        Ok(program)
    }

    // -------------------------------------------------------------- validate

    /// Structural validation of a decoded program.
    ///
    /// This checks everything that can be checked without executing:
    ///
    /// * reserved operand bytes are zero,
    /// * register indices are inside the architectural file,
    /// * jump targets are inside the code,
    /// * at least one `HALT` exists,
    /// * the declared qubit count is consistent with the `QALLOC`/`QFREE`
    ///   instructions (peak simultaneous allocation).
    ///
    /// # Errors
    ///
    /// Returns the first violation found.
    pub fn validate(&self) -> Result<(), BytecodeError> {
        let n = self.instructions.len();
        if self.qubit_count > u32::from(qvm_isa::MAX_QUBITS) {
            return Err(BytecodeError::QuibitCountOutOfRange {
                count: self.qubit_count,
            });
        }
        let mut has_halt = false;
        let mut live: u32 = 0;
        let mut peak: u32 = 0;
        let mut freed: u16 = 0;
        for (idx, instr) in self.instructions.iter().enumerate() {
            let index = u32::try_from(idx).unwrap_or(u32::MAX);
            if instr.has_reserved_bits_set() {
                return Err(BytecodeError::ReservedOperandBits { index });
            }
            for &r in instr.quantum_operands() {
                if u16::from(r) >= qvm_isa::MAX_QUANTUM_REGISTERS {
                    return Err(BytecodeError::RegisterOutOfRange {
                        index,
                        kind: "quantum",
                        register: r,
                    });
                }
            }
            for &r in instr.classical_operands() {
                if u16::from(r) >= qvm_isa::MAX_CLASSICAL_REGISTERS {
                    return Err(BytecodeError::RegisterOutOfRange {
                        index,
                        kind: "classical",
                        register: r,
                    });
                }
            }
            if instr.op.is_branch() {
                let target = u32::from(instr.addr);
                if target as usize >= n {
                    return Err(BytecodeError::InvalidJumpTarget { index, target });
                }
            }
            match instr.op {
                OpCode::Halt => has_halt = true,
                OpCode::QAlloc => {
                    live += 1;
                    peak = peak.max(live);
                    if live > u32::from(qvm_isa::MAX_QUBITS) {
                        return Err(BytecodeError::QuibitCountOutOfRange { count: live });
                    }
                }
                OpCode::QFree => {
                    live = live.saturating_sub(1);
                    freed = freed.saturating_add(1);
                }
                _ => {}
            }
        }
        if !has_halt {
            return Err(BytecodeError::MissingTerminator);
        }
        // The declared qubit count must cover the peak allocation *and* the
        // number of register slots ever used, because freed registers can be
        // reused by later allocations.
        let registers_used = self
            .instructions
            .iter()
            .flat_map(|i| i.quantum_operands().iter().copied())
            .max()
            .map_or(0, |m| u32::from(m) + 1);
        let implied = peak.max(registers_used);
        if self.qubit_count < implied {
            return Err(BytecodeError::DeclaredQubitCountTooSmall {
                declared: self.qubit_count,
                required: implied,
            });
        }
        Ok(())
    }
}

fn decode_constants(data: &[u8]) -> Result<Vec<String>, BytecodeError> {
    if data.len() < 8 {
        return Err(BytecodeError::BadConstants("section too short".into()));
    }
    let (body, crc_bytes) = data.split_at(data.len() - 4);
    let count = u32::from_le_bytes(body[0..4].try_into().expect("4 bytes"));
    if count > limits::MAX_CONSTANTS {
        return Err(BytecodeError::BadConstants(format!(
            "{count} constants exceeds the limit of {}",
            limits::MAX_CONSTANTS
        )));
    }
    let mut out = Vec::with_capacity(count as usize);
    let mut cursor = 4usize;
    for i in 0..count {
        if cursor + 4 > body.len() {
            return Err(BytecodeError::BadConstants(format!(
                "constant {i} length is truncated"
            )));
        }
        let len = u32::from_le_bytes(body[cursor..cursor + 4].try_into().expect("4 bytes"));
        cursor += 4;
        if len as usize > limits::MAX_STRING_LEN {
            return Err(BytecodeError::BadConstants(format!(
                "constant {i} of {len} bytes exceeds the limit"
            )));
        }
        let end = cursor + len as usize;
        if end > body.len() {
            return Err(BytecodeError::BadConstants(format!(
                "constant {i} bytes are truncated"
            )));
        }
        let s = std::str::from_utf8(&body[cursor..end])
            .map_err(|_| BytecodeError::BadConstants(format!("constant {i} is not valid UTF-8")))?;
        out.push(s.to_string());
        cursor = end;
    }
    if cursor != body.len() {
        return Err(BytecodeError::BadConstants(
            "trailing bytes after the constant pool".into(),
        ));
    }
    let _ = crc_bytes; // verified by the caller
    Ok(out)
}

fn decode_source_map(data: &[u8]) -> Result<SourceMap, BytecodeError> {
    if data.len() < 8 {
        return Err(BytecodeError::BadSourceMap("section too short".into()));
    }
    let body = &data[..data.len() - 4];
    let count = u32::from_le_bytes(body[0..4].try_into().expect("4 bytes"));
    if count > limits::MAX_SOURCE_LINES {
        return Err(BytecodeError::BadSourceMap("too many records".into()));
    }
    let expected = 4 + count as usize * 16;
    if body.len() != expected {
        return Err(BytecodeError::BadSourceMap(format!(
            "expected {expected} bytes for {count} records, found {}",
            body.len()
        )));
    }
    let mut lines = Vec::with_capacity(count as usize);
    for i in 0..count as usize {
        let b = &body[4 + i * 16..4 + (i + 1) * 16];
        lines.push(SourceLine {
            instruction: u32::from_le_bytes(b[0..4].try_into().expect("4")),
            line: u32::from_le_bytes(b[4..8].try_into().expect("4")),
            column: u32::from_le_bytes(b[8..12].try_into().expect("4")),
            text_constant: u32::from_le_bytes(b[12..16].try_into().expect("4")),
        });
    }
    let mut sorted = true;
    for w in lines.windows(2) {
        if w[0].instruction >= w[1].instruction {
            sorted = false;
            break;
        }
    }
    if !sorted {
        return Err(BytecodeError::BadSourceMap(
            "records are not strictly ordered by instruction index".into(),
        ));
    }
    Ok(SourceMap { lines })
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "program[{} instr, {} qubits, {} cregs]",
            self.instructions.len(),
            self.qubit_count,
            self.classical_registers
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Program {
        let mut p = Program::new(vec![
            Instruction::q1(OpCode::QAlloc, 0),
            Instruction::q1(OpCode::QAlloc, 1),
            Instruction::q1(OpCode::H, 0),
            Instruction::q2(OpCode::CNot, 0, 1),
            Instruction::measure(0, 0),
            Instruction::measure(1, 1),
            Instruction::none(OpCode::Halt),
        ]);
        p.qubit_count = 2;
        p.classical_registers = 2;
        p.constants.push("bell.qvma".into());
        p.set_metadata("generator", "qvm-lite assembler");
        p.source_map.lines.push(SourceLine {
            instruction: 2,
            line: 5,
            column: 1,
            text_constant: 0,
        });
        p
    }

    #[test]
    fn roundtrip_preserves_everything() {
        let p = sample();
        let bytes = p.to_bytes().unwrap();
        let back = Program::from_bytes(&bytes).unwrap();
        assert_eq!(p.instructions, back.instructions);
        assert_eq!(p.qubit_count, back.qubit_count);
        assert_eq!(p.classical_registers, back.classical_registers);
        assert_eq!(p.constants, back.constants);
        assert_eq!(p.metadata, back.metadata);
        assert_eq!(p.source_map, back.source_map);
        // Deterministic encoding.
        assert_eq!(bytes, back.to_bytes().unwrap());
    }

    #[test]
    fn header_starts_with_magic_and_version() {
        let bytes = sample().to_bytes().unwrap();
        assert_eq!(&bytes[0..4], b"QVMB");
        assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), 0x0100);
        assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), qvm_isa::ISA_MAJOR);
    }

    #[test]
    fn every_flipped_bit_is_detected_or_still_valid() {
        // The code section is deliberately *not* checksummed (see
        // BYTECODE-SPEC.md): a flipped bit there changes an instruction, which is
        // why loading re-validates the whole program instead of only trusting
        // checksums. Header, section table and side-section flips must be caught.
        let bytes = sample().to_bytes().unwrap();
        let table_end = HEADER_SIZE + 4 * SECTION_ENTRY_SIZE;
        for i in 0..HEADER_SIZE + 4 * SECTION_ENTRY_SIZE {
            let mut copy = bytes.clone();
            copy[i] ^= 0x01;
            assert!(
                Program::from_bytes(&copy).is_err(),
                "flip at metadata byte {i} was not rejected"
            );
        }
        // Side sections (constants/source map/metadata) live after the code.
        for i in (table_end + 4 * 8)..bytes.len() {
            let mut copy = bytes.clone();
            copy[i] ^= 0x01;
            if let Ok(other) = Program::from_bytes(&copy) {
                assert_eq!(other.instructions, sample().instructions, "flip {i}");
            }
        }
    }

    #[test]
    fn corrupted_bytecode_is_rejected() {
        let mut bytes = sample().to_bytes().unwrap();
        let len = bytes.len();
        bytes[len - 1] ^= 0xFF;
        assert!(Program::from_bytes(&bytes).is_err());
    }

    #[test]
    fn truncation_is_rejected() {
        let bytes = sample().to_bytes().unwrap();
        for cut in 0..bytes.len() {
            assert!(
                Program::from_bytes(&bytes[..cut]).is_err(),
                "truncation to {cut} bytes was accepted"
            );
        }
    }

    #[test]
    fn bad_magic_is_rejected() {
        let mut bytes = sample().to_bytes().unwrap();
        bytes[0] = b'X';
        assert!(matches!(
            Program::from_bytes(&bytes),
            Err(BytecodeError::BadMagic { .. })
        ));
    }

    #[test]
    fn missing_terminator_is_rejected() {
        let p = Program::new(vec![Instruction::q1(OpCode::H, 0)]);
        let verified = Program::from_bytes(&p.to_bytes().unwrap());
        assert!(matches!(verified, Err(BytecodeError::MissingTerminator)));
        // Encoding itself does not fail: only verification does.
        assert_ne!(p.to_bytes().unwrap(), [] as [u8; 0]);
    }

    #[test]
    fn invalid_jump_target_is_rejected() {
        let mut p = Program::new(vec![
            Instruction::new(OpCode::Jmp, &[], &[], 99),
            Instruction::none(OpCode::Halt),
        ]);
        p.qubit_count = 0;
        let err = Program::from_bytes(&p.to_bytes().unwrap()).unwrap_err();
        assert!(matches!(
            err,
            BytecodeError::InvalidJumpTarget { target: 99, .. }
        ));
    }

    #[test]
    fn register_out_of_range_is_rejected() {
        // `to_bytes` already refuses to encode register 200 (the encoder is the
        // first line of defence)...
        let p = Program::new(vec![
            Instruction::q1(OpCode::H, 200),
            Instruction::none(OpCode::Halt),
        ]);
        assert!(p.to_bytes().is_err());
        // ... and a hand-crafted file with the same byte cannot be loaded: the
        // encoder rejects it, so we patch a valid encoding to prove the loader
        // also validates register ranges.
        let mut files = Program::new(vec![
            Instruction::q1(OpCode::H, 3),
            Instruction::none(OpCode::Halt),
        ])
        .to_bytes()
        .unwrap();
        let count = u16::from_le_bytes(files[12..14].try_into().unwrap()) as usize;
        let section_count = u16::from_le_bytes(files[12..14].try_into().unwrap()) as usize;
        let _ = section_count;
        let code_start = HEADER_SIZE + count * SECTION_ENTRY_SIZE;
        assert_eq!(files[code_start], OpCode::H.as_u8());
        files[code_start + 1] = 200;
        let err = Program::from_bytes(&files).unwrap_err();
        assert!(
            matches!(err, BytecodeError::Decode { .. })
                || matches!(err, BytecodeError::RegisterOutOfRange { register: 200, .. }),
            "{err}"
        );
    }

    #[test]
    fn empty_program_is_rejected() {
        let p = Program::new(vec![]);
        assert!(matches!(
            Program::from_bytes(&p.to_bytes().unwrap()),
            Err(BytecodeError::MissingTerminator)
        ));
    }

    #[test]
    fn output_is_byte_for_byte_stable() {
        // Same program, same bytes: no hash ordering / no timestamps.
        let a = sample().to_bytes().unwrap();
        let b = sample().to_bytes().unwrap();
        assert_eq!(a, b);
        let mut hex = String::new();
        for b in &a[0..8] {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02X}");
        }
        assert_eq!(hex, "51564D4200010100");
    }

    #[test]
    fn declared_qubit_count_too_small_is_rejected() {
        let mut p = Program::new(vec![
            Instruction::q1(OpCode::QAlloc, 0),
            Instruction::q1(OpCode::QAlloc, 1),
            Instruction::q2(OpCode::CNot, 0, 1),
            Instruction::none(OpCode::Halt),
        ]);
        p.qubit_count = 1;
        let err = Program::from_bytes(&p.to_bytes().unwrap()).unwrap_err();
        assert!(matches!(
            err,
            BytecodeError::DeclaredQubitCountTooSmall {
                declared: 1,
                required: 2
            }
        ));
    }
}
