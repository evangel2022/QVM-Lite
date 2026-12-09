# QVM-Lite Bytecode Specification

**Container format `QVMB/1.0` over ISA `qvm-isa/1.0`** — normative.

This document specifies the on-disk bytecode container produced by
`qvm assemble` and consumed by `qvm exec`, `qvm run`, `qvm inspect` and the TUI.
It is the normative reference for the `qvm-bytecode` crate.

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHOULD**,
**SHOULD NOT**, **RECOMMENDED**, **MAY** and **OPTIONAL** are to be interpreted
as described in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

## Table of contents

- [1. Scope](#1-scope)
- [2. Design rules](#2-design-rules)
- [3. File layout](#3-file-layout)
- [4. Header](#4-header)
- [5. Section table](#5-section-table)
- [6. Sections](#6-sections)
  - [6.1 `Code` (id 1)](#61-code-id-1)
  - [6.2 `SourceMap` (id 2)](#62-sourcemap-id-2)
  - [6.3 `Constants` (id 3)](#63-constants-id-3)
  - [6.4 `Metadata` (id 4)](#64-metadata-id-4)
- [7. Checksums](#7-checksums)
- [8. Encoding rules and determinism](#8-encoding-rules-and-determinism)
- [9. Verification algorithm](#9-verification-algorithm)
- [10. Error taxonomy](#10-error-taxonomy)
- [11. Limits](#11-limits)
- [12. Versioning](#12-versioning)
- [13. Worked example](#13-worked-example)
- [Appendix A: reference CRC-32](#appendix-a-reference-crc-32)

---

## 1. Scope

A QVM-Lite bytecode file is the *verified interchange* form of a QVM-Lite
program. It contains the encoded instruction stream plus optional source
mapping, string constants and free-form metadata.

Conventional file extension: `.qbc` (`.qvmb` is accepted by the CLI as an
alias). Source files use `.qvma`.

All multi-byte integers are **little-endian**. There is no padding anywhere and
no alignment requirement, because the format is built and parsed byte by byte
and MUST NOT depend on Rust's in-memory layout.

## 2. Design rules

1. **No struct dumps.** Rust never writes a structure to disk wholesale;
   `repr(Rust)` layout, padding and `usize` width MUST NOT leak into the format.
2. **Everything is validated before use.** Loading checks magic, version, header
   checksum, section bounds, section checksums, opcode validity, operand ranges,
   reserved bytes, jump targets and terminator presence, in that order (see §9).
3. **Bounded work.** The loader refuses oversized files and oversized
   instruction sections *before* allocating.
4. **Deterministic encoding.** Encoding the same program twice MUST produce
   byte-identical output: no timestamps, no hash-map iteration order, no
   optional padding.
5. **One valid encoding per program.** Reserved bytes are required to be zero, so
   a verifier cannot accept two different byte strings for the same program
   semantics.

## 3. File layout

```text
+------------------------------------------------------+ offset 0
| header (32 bytes)                                    |
+------------------------------------------------------+
| header CRC-32 (4 bytes)                              | offset 32
+------------------------------------------------------+ offset 36 (HEADER_SIZE)
| section table                                        | 12 bytes × section_count
+------------------------------------------------------+
| payload                                              |
|   section data, in table order, back to back          |
+------------------------------------------------------+ end of file
```

| Region | Offset | Size |
|---|---|---|
| Header | `0` | 32 bytes (fixed) |
| Header CRC-32 | `32` | 4 bytes |
| Section table | `36` | `12 × section_count` bytes |
| Payload | `36 + 12 × section_count` | `payload_length` bytes |

`HEADER_SIZE = 36` (32 header bytes + the 4-byte checksum).

There MUST be no bytes after the payload: `payload_length` MUST equal
`file_size − HEADER_SIZE − 12 × section_count`.

## 4. Header

The header is 32 bytes plus a 4-byte CRC-32. The CRC covers **exactly bytes 0
through 31** and is stored at offsets 32–35.

| Offset | Size | Field | Type | Value / rules |
|---|---|---|---|---|
| 0 | 4 | `magic` | 4 bytes | MUST be ASCII `QVMB` (`0x51 0x56 0x4D 0x42`) |
| 4 | 2 | `format_version` | `u16` LE | `(major << 8) \| minor`; currently `0x0100` = 1.0 |
| 6 | 2 | `isa_major` | `u16` LE | MUST equal the loader's `ISA_MAJOR` (currently `1`) |
| 8 | 2 | `isa_minor` | `u16` LE | MUST be ≤ the loader's `ISA_MINOR` (currently `0`) |
| 10 | 1 | `flags` | `u8` | bit 0 = `HAS_SOURCE_MAP`; all other bits MUST be zero |
| 11 | 1 | `reserved` | `u8` | MUST be `0` |
| 12 | 2 | `section_count` | `u16` LE | MUST be `1..=16` |
| 14 | 4 | `instruction_count` | `u32` LE | MUST equal the number of decoded instructions and be ≤ 65 536 |
| 18 | 4 | `qubit_count` | `u32` LE | Declared peak qubit requirement; MUST be ≤ 16 and ≥ what the code uses |
| 22 | 2 | `classical_registers` | `u16` LE | Declared number of classical registers (width of the outcome bit string) |
| 24 | 4 | `payload_length` | `u32` LE | Sum of all section lengths |
| 28 | 4 | `reserved32` | `u32` LE | MUST be `0` |
| 32 | 4 | `header_crc32` | `u32` LE | CRC-32 (IEEE) of bytes 0–31 |

Note that `payload_length` is a 4-byte field: the header reserves 28–31 as a
zero `reserved32` word for alignment, and the payload length occupies 24–27.

The first eight bytes of every file are therefore `51 56 4D 42 00 01 01 00`
in version 1.0 (`QVMB` + format 1.0 + ISA 1.0).

## 5. Section table

The section table immediately follows the header CRC and contains exactly
`section_count` entries of **12 bytes** each:

| Offset in entry | Size | Field | Type | Rules |
|---|---|---|---|---|
| 0 | 1 | `section_id` | `u8` | A known section id (§6) |
| 1 | 1 | `reserved` | `u8` | MUST be `0` |
| 2 | 2 | `reserved` | `u16` LE | MUST be `0` |
| 4 | 4 | `offset` | `u32` LE | Offset **relative to the start of the payload** |
| 8 | 4 | `length` | `u32` LE | Length of the section data, in bytes |

Rules:

- Section ids MUST be unique within a file.
- `offset + length` MUST be ≤ `payload_length`. Arithmetic is performed in 64
  bits to avoid overflow.
- Sections MUST NOT overlap: for any two sections `a` and `b`,
  `a.offset < b.offset + b.length` AND `b.offset < a.offset + a.length` is
  forbidden.
- The section table order is the payload order used by the encoder
  (`Code`, `SourceMap`, `Constants`, `Metadata`), but a reader MUST NOT rely on
  that order — it looks sections up by id.

## 6. Sections

### 6.1 `Code` (id 1)

**Required in every file.** The payload is the concatenation of encoded
instructions as defined by `docs/ISA-SPEC.md` §7:

```text
instruction := opcode:u8 operands
operands    := (quantum_reg:u8) × quantum
               (classical_reg:u8) × classical
               (address:u16 LE)?                 -- only when the opcode has one
```

- Instructions are packed back to back with no padding and no separators.
- The section MUST decode into exactly `instruction_count` whole instructions,
  with no trailing partial bytes.
- Every opcode byte MUST be a defined ISA-v1 opcode; undefined bytes are
  rejected (`UnknownOpcode`).
- Unused operand bytes MUST be zero (see `docs/ISA-SPEC.md` §7.2).
- The section length MUST be ≤ 1 MiB.

The `Code` section is deliberately **not** covered by a section checksum; see
§7.3.

### 6.2 `SourceMap` (id 2)

**Optional.** Present iff header flag bit 0 (`HAS_SOURCE_MAP`) is set. A file
that contains the section without the flag MUST be rejected.

```text
record_count : u32 LE
record       := instruction:u32 LE
                line:u32 LE          -- 1-based source line
                column:u32 LE        -- 1-based source column
                text_constant:u32 LE -- index into the Constants pool
             ... × record_count
crc32        : u32 LE                -- CRC-32 of everything above
```

- `record_count` MUST be ≤ 1 048 576.
- The body length MUST be exactly `4 + 16 × record_count` bytes.
- Records MUST be strictly increasing in `instruction` (ordered and unique).
  Readers MAY binary-search by instruction index.
- `text_constant` MUST be `< max(constants.len(), 1)`, i.e. a source map record
  must reference an existing constant if a constant pool is present. The
  assembler points every record at the constant holding that instruction's
  disassembly text.
- `line` and `column` are 1-based. `line = 1` is the first source line.

### 6.3 `Constants` (id 3)

**Optional.** A string constant pool.

```text
count   : u32 LE
entry   := length:u32 LE bytes:[u8; length]    -- UTF-8, no terminator
        ... × count
crc32   : u32 LE                               -- CRC-32 of everything above
```

- `count` MUST be ≤ 4096.
- Each `length` MUST be ≤ 65 536 bytes.
- Each string MUST be valid UTF-8.
- There MUST be no trailing bytes after the last entry.
- **Convention:** entry 0 is the original source file name. The assembler always
  writes entry 0 as the source name (`.source` overrides it) and appends one
  unique instruction-text constant per distinct disassembly line used by the
  source map.

### 6.4 `Metadata` (id 4)

**Optional.** Human-readable `key=value` lines, one per line, terminated by
`\n` (including the last line).

```text
text   := ("key=value\n")*
crc32  : u32 LE        -- CRC-32 of the text bytes only
```

- The text MUST be valid UTF-8.
- Each line MUST contain exactly one `=` (the key is the part before the first
  `=`, the value is the rest; the value may not contain `=`).
- Keys MUST be non-empty and MUST NOT contain `=`.
- Values MUST NOT contain `\n` or `=`. Newlines inside a value are replaced by
  spaces by the assembler (`one_line`), as are (`"` → `'`) for readability.
- Readers MUST reject a line without `=`.
- Entries are sorted by key on output.

Metadata keys written by the QVM-Lite assembler:

| Key | Meaning |
|---|---|
| `generator` | Always `qvm-assembler <version>`, e.g. `qvm-assembler 0.1.0` |
| `source-path` | Filesystem path the source was assembled from (only when assembled from a file) |
| `name` | Project name from `.name "…"` |
| `description` | Description from `.desc "…"` |

Third-party producers MAY write additional keys; consumers MUST tolerate and
preserve unknown keys.

## 7. Checksums

### 7.1 Algorithm

All checksums are **CRC-32/ISO-HDLC** ("IEEE 802.3"), the same variant used by
PNG and zlib:

| Parameter | Value |
|---|---|
| Polynomial (reflected) | `0xEDB88320` |
| Initial value | `0xFFFFFFFF` |
| Input/output reflection | yes (reflected) |
| Final XOR | `0xFFFFFFFF` |
| Width | 32 bits |

Known answers (normative, tested): `crc32("") = 0x00000000`,
`crc32("123456789") = 0xCBF43926`,
`crc32("The quick brown fox jumps over the lazy dog") = 0x414FA339`.

### 7.2 Placement

| Checksum | Covers | Stored at |
|---|---|---|
| Header checksum | Header bytes `0..32` | Bytes `32..36` |
| `SourceMap` section checksum | Section body (all but the last 4 bytes) | Last 4 bytes of the section |
| `Constants` section checksum | Section body (all but the last 4 bytes) | Last 4 bytes of the section |
| `Metadata` section checksum | Section text (all but the last 4 bytes) | Last 4 bytes of the section |

A section that is covered by a checksum MUST be at least 4 bytes long.

### 7.3 The `Code` section is intentionally not checksummed

The `Code` section carries **no** section checksum. This is a deliberate
design decision, not an omission:

- A CRC on the code would only prove that the bytes were not corrupted in
  transit; it could not prove that they encode a *valid* program.
- QVM-Lite therefore verifies far more than integrity: the loader re-decodes
  every instruction, rejects unknown opcodes, rejects non-zero reserved bytes,
  rejects out-of-range registers and jump targets, and re-checks terminators and
  qubit counts.
- A single flipped bit inside `Code` is therefore either rejected by that
  full re-validation, or it produces a different but still *well-formed*
  program. Either outcome is safe: nothing unvalidated is ever executed.

Tests in `qvm-bytecode` exploit this property: they flip every bit of the header
and the section table and assert rejection, and flip bits in the side sections
and assert either rejection or an unchanged instruction stream.

**Implementers MUST NOT add a `Code` checksum without incrementing**
**`FORMAT_MAJOR` (§12) and updating this specification.**

## 8. Encoding rules and determinism

The reference encoder (`Program::to_bytes`) always:

1. Emits sections in the order `Code`, `SourceMap`, `Constants`, `Metadata`,
   omitting empty optional sections.
2. Places section data back to back in the payload, in table order.
3. Writes metadata entries sorted by key.
4. Writes the source map in instruction order.
5. Writes `qubit_count`, `classical_registers` and `instruction_count` from the
   program model, refusing to encode more than 65 536 instructions.
6. Refuses to encode a metadata key/value containing `=` or a newline, a string
   longer than 65 536 bytes, more than 16 sections, or a file larger than 4 MiB.

The encoder does **not** perform full semantic verification: a caller that
constructed a `Program` by hand SHOULD run validation first. A program produced
by the assembler is round-tripped through `to_bytes`/`from_bytes` before it is
returned, so assembler output is always loadable.

## 9. Verification algorithm

A loader MUST perform these checks in this order and MUST report the first
failure:

| Step | Check | Error |
|---|---|---|
| 1 | `len ≤ 4 MiB` | `FileTooLarge` |
| 2 | `len ≥ 36` | `Truncated` |
| 3 | Magic equals `QVMB` | `BadMagic` |
| 4 | `crc32(bytes[0..32])` equals the stored header CRC | `HeaderChecksum` |
| 5 | Format major equals 1 and format minor ≤ 0 | `UnsupportedFormatVersion` |
| 6 | ISA major equals 1 and ISA minor ≤ 0 | `UnsupportedIsaVersion` |
| 7 | `flags & !0x01 == 0`, byte 11 is zero | `ReservedFieldNotZero` |
| 8 | `reserved32` (bytes 28–31) is zero | `ReservedFieldNotZero` |
| 9 | `instruction_count ≤ 65 536` | `InstructionCountMismatch` |
| 10 | `qubit_count ≤ 16` | `QuibitCountOutOfRange` |
| 11 | `1 ≤ section_count ≤ 16` | `TooManySections` |
| 12 | File is long enough for the header, CRC, table and declared payload | `Truncated` |
| 13 | `payload_length` equals the actual payload size | `PayloadLengthMismatch` |
| 14 | Each table entry: reserved bytes zero | `ReservedFieldNotZero` |
| 15 | Each table entry: known section id | `UnknownSection` |
| 16 | No duplicate ids | `DuplicateSection` |
| 17 | `offset + length ≤ payload_length` | `SectionOutOfBounds` |
| 18 | No overlapping sections | `OverlappingSections` |
| 19 | Each non-`Code` section is ≥ 4 bytes and its CRC matches | `SectionOutOfBounds` / `SectionChecksum` |
| 20 | The `Code` section exists | `MissingCodeSection` |
| 21 | `Code` length ≤ 1 MiB | `InstructionSectionTooLarge` |
| 22 | `Code` decodes to whole instructions with defined opcodes | `UnknownOpcode` / `Decode` |
| 23 | Decoded count equals `instruction_count` | `InstructionCountMismatch` |
| 24 | `Constants` parses (if present) | `BadConstants` |
| 25 | `SourceMap` parses (if present), the flag is set, record count and references are valid | `BadSourceMap` |
| 26 | `Metadata` parses (if present) | `BadMetadata` |
| 27 | Resolve semantic validation (below) | various |

**Semantic validation** of the decoded program:

- every instruction's unused operand slots are zero → `ReservedOperandBits`
- quantum register operands `< 32`, classical register operands `< 64` →
  `RegisterOutOfRange`
- every branch target `< instruction_count` → `InvalidJumpTarget`
- at least one `HALT` exists → `MissingTerminator`
- the `QALLOC`/`QFREE` balance never exceeds 16 →
  `QuibitCountOutOfRange`
- `qubit_count ≥ max(peak allocation, highest quantum operand + 1)` →
  `DeclaredQubitCountTooSmall`

Only after all of these succeed is a `Program` returned to the caller.

## 10. Error taxonomy

All failure variants are structural and machine-checkable
(`qvm_bytecode::BytecodeError`), so tools can assert on the *kind* of failure
rather than on message text:

`BadMagic`, `Truncated`, `FileTooLarge`, `UnsupportedFormatVersion`,
`UnsupportedIsaVersion`, `HeaderChecksum`, `SectionChecksum`, `UnknownSection`,
`DuplicateSection`, `TooManySections`, `MissingCodeSection`,
`SectionOutOfBounds`, `OverlappingSections`, `PayloadLengthMismatch`,
`InstructionCountMismatch`, `InstructionSectionTooLarge`, `Decode`,
`UnknownOpcode`, `ReservedOperandBits`, `RegisterOutOfRange`,
`InvalidJumpTarget`, `MissingTerminator`, `BadMetadata`, `BadSourceMap`,
`BadConstants`, `ReservedFieldNotZero`, `QuibitCountOutOfRange`,
`DeclaredQubitCountTooSmall`, `Io`.

## 11. Limits

| Limit | Value |
|---|---|
| Maximum file size | 4 MiB (4 194 304 bytes) |
| Maximum `Code` section size | 1 MiB (1 048 576 bytes) |
| Maximum instructions | 65 536 |
| Maximum source-map records | 1 048 576 |
| Maximum constant-pool entries | 4096 |
| Maximum sections | 16 |
| Maximum string length (constants, metadata) | 65 536 bytes |
| Maximum qubits | 16 |

## 12. Versioning

- `FORMAT_MAJOR = 1`, `FORMAT_MINOR = 0`, `FORMAT_VERSION = 0x0100`.
- Human-readable name: `QVMB/1.0 (qvm-isa/1.0)`.
- A **layout or semantics change** to the container MUST bump `FORMAT_MAJOR`.
- An **additive change** that old readers can safely ignore SHOULD bump
  `FORMAT_MINOR`; readers accept any minor ≤ their own.
- The `isa_major`/`isa_minor` fields record which ISA the *instructions* target;
  see `docs/ISA-SPEC.md` §2.
- Changes to the opcode byte assignments are ISA changes, not format changes.

## 13. Worked example

The program

```asm
QALLOC q0
        H q0
        MEASURE q0, r0
HALT
```

assembled from a source file that records its own name in the constant pool is
275 bytes long for a short file name. The header, checksum and section table
bytes are:

```text
51 56 4D 42  00 01  01 00  01 00  01 00  04 00  04 00 00 00
   magic     fmt    isa   flags rsv   sections   instr    qubits
01 00 00 00  01 00  BF 00 00 00  00 00 00 00
   cregs                payload=191   reserved32=0
8B E2 D7 BC                                      header CRC-32 (bytes 32..36)

01 00 00 00  00 00 00 00  08 00 00 00            Code      off=0   len=8
02 00 00 00  08 00 00 00  48 00 00 00            SourceMap off=8   len=72
03 00 00 00  50 00 00 00  4D 00 00 00            Constants off=80  len=77
04 00 00 00  9D 00 00 00  22 00 00 00            Metadata  off=157 len=34
```

and the `Code` section is:

```text
10 00  24 00  50 00 00  01
QALLOC q0 | H q0 | MEASURE q0, r0 | HALT      -- 2 + 2 + 3 + 1 = 8 bytes
```

Observations a reader can verify against §6 and §7:

- The eight code bytes decode as `0x10 0x00` (`QALLOC q0`), `0x24 0x00`
  (`H q0`), `0x50 0x00 0x00` (`MEASURE q0, r0`) and `0x01` (`HALT`).
- `payload = 8 + 72 + 77 + 34 = 191`, matching the header.
- `file size = 36 + 4 × 12 + 191 = 275`. The constant-set and metadata lengths
  depend on the recorded source file name and path, so a different name
  produces a different total size.
- The `Code` section ends immediately before the `SourceMap` section and carries
  no trailing checksum, whereas every other section ends with a 4-byte CRC.
- The header CRC and all three section CRCs match a standard CRC-32/IEEE
  implementation (verified in this environment against a zlib implementation).

## Appendix A: reference CRC-32

```text
POLY = 0xEDB88320            # reflected form of 0x04C11DB7

table[i]:
    crc = i
    repeat 8 times:
        crc = (crc >> 1) ^ POLY   if crc & 1
        crc = crc >> 1            otherwise
    table[i] = crc

crc32(data):
    crc = 0xFFFFFFFF
    for byte in data:
        crc = (crc >> 8) ^ table[(crc ^ byte) & 0xFF]
    return crc ^ 0xFFFFFFFF
```

The table is generated once and cached. No input reflection is needed at runtime
because the polynomial is already given in reflected form.
