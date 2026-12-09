//! Bytecode format: encoding, decoding, header, sections, checksums, round trips.

use qvm_bytecode::{
    BytecodeError, Program, SectionId, FORMAT_MAJOR, FORMAT_MINOR, HEADER_SIZE, MAGIC,
};
use qvm_isa::{Instruction, OpCode};

fn sample() -> Program {
    let mut program = Program::new(vec![
        Instruction::q1(OpCode::QAlloc, 0),
        Instruction::q1(OpCode::QAlloc, 1),
        Instruction::q1(OpCode::H, 0),
        Instruction::q2(OpCode::CNot, 0, 1),
        Instruction::new(OpCode::JmpIf, &[], &[0], 6),
        Instruction::none(OpCode::Nop),
        Instruction::measure(0, 0),
        Instruction::none(OpCode::Halt),
    ]);
    program.qubit_count = 2;
    program.classical_registers = 1;
    program.constants.push("sample.qvma".to_string());
    program.set_metadata("name", "sample");
    program.source_map.lines.push(qvm_bytecode::SourceLine {
        instruction: 2,
        line: 3,
        column: 1,
        text_constant: 0,
    });
    program
}

#[test]
fn magic_and_version_are_stable() {
    let bytes = sample().to_bytes().expect("encode");
    assert_eq!(&bytes[0..4], b"QVMB");
    assert_eq!(MAGIC, *b"QVMB");
    let fmt = u16::from_le_bytes([bytes[4], bytes[5]]);
    assert_eq!(fmt >> 8, FORMAT_MAJOR);
    assert_eq!(fmt & 0xFF, FORMAT_MINOR);
    let isa_major = u16::from_le_bytes([bytes[6], bytes[7]]);
    assert_eq!(isa_major, qvm_isa::ISA_MAJOR);
}

#[test]
fn round_trip_preserves_every_field() {
    let program = sample();
    let bytes = program.to_bytes().expect("encode");
    let decoded = Program::from_bytes(&bytes).expect("decode");
    assert_eq!(decoded.instructions, program.instructions);
    assert_eq!(decoded.qubit_count, program.qubit_count);
    assert_eq!(decoded.classical_registers, program.classical_registers);
    assert_eq!(decoded.constants, program.constants);
    assert_eq!(decoded.metadata, program.metadata);
    assert_eq!(decoded.source_map, program.source_map);
}

#[test]
fn encoding_is_deterministic() {
    let a = sample().to_bytes().expect("encode");
    let b = sample().to_bytes().expect("encode");
    assert_eq!(a, b);
}

#[test]
fn header_checksum_detects_corruption() {
    let mut bytes = sample().to_bytes().expect("encode");
    bytes[20] ^= 0xFF; // inside the header, before the CRC
    match Program::from_bytes(&bytes) {
        Err(BytecodeError::HeaderChecksum { .. }) => {}
        other => panic!("expected a header checksum error, got {other:?}"),
    }
}

#[test]
fn side_section_checksums_detect_corruption() {
    // Corrupt the metadata section (last section) payload.
    let mut bytes = sample().to_bytes().expect("encode");
    let n = bytes.len();
    *bytes.get_mut(n - 8).expect("byte") ^= 0xFF;
    assert!(
        Program::from_bytes(&bytes).is_err(),
        "corrupting a metadata byte must be detected"
    );
}

#[test]
fn every_section_id_is_known_and_distinct() {
    let ids = [
        SectionId::Code,
        SectionId::SourceMap,
        SectionId::Constants,
        SectionId::Metadata,
    ];
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        assert!(seen.insert(id.as_u8()));
        assert_eq!(SectionId::from_u8(id.as_u8()).expect("known"), id);
    }
    assert!(SectionId::from_u8(99).is_err());
    assert!(SectionId::Code.is_required());
}

#[test]
fn unsupported_format_version_is_rejected() {
    // The version field is stored little-endian: byte 4 is the *high* byte
    // (major), byte 5 the low byte (minor).
    let mut bytes = sample().to_bytes().expect("encode");
    bytes[4] = 0;
    bytes[5] = 2;
    let crc = qvm_bytecode::checksum::crc32(&bytes[0..32]);
    bytes[32..36].copy_from_slice(&crc.to_le_bytes());
    match Program::from_bytes(&bytes) {
        Err(BytecodeError::UnsupportedFormatVersion { major: 2, .. }) => {}
        other => panic!("expected an unsupported-version error, got {other:?}"),
    }
    // A newer minor version inside the same major must also be rejected.
    let mut bytes = sample().to_bytes().expect("encode");
    bytes[4] = 1;
    bytes[5] = 1;
    let crc = qvm_bytecode::checksum::crc32(&bytes[0..32]);
    bytes[32..36].copy_from_slice(&crc.to_le_bytes());
    assert!(matches!(
        Program::from_bytes(&bytes),
        Err(BytecodeError::UnsupportedFormatVersion { major: 1, minor: 1 })
    ));
}

#[test]
fn unsupported_isa_version_is_rejected() {
    let mut bytes = sample().to_bytes().expect("encode");
    bytes[6] = 9;
    let crc = qvm_bytecode::checksum::crc32(&bytes[0..32]);
    bytes[32..36].copy_from_slice(&crc.to_le_bytes());
    match Program::from_bytes(&bytes) {
        Err(BytecodeError::UnsupportedIsaVersion { major: 9, .. }) => {}
        other => panic!("expected an unsupported-ISA error, got {other:?}"),
    }
}

#[test]
fn truncated_files_are_rejected() {
    let bytes = sample().to_bytes().expect("encode");
    for cut in 0..bytes.len() {
        assert!(
            Program::from_bytes(&bytes[..cut]).is_err(),
            "a file truncated to {cut} bytes was accepted"
        );
    }
}

#[test]
fn decoded_file_reencodes_identically() {
    let bytes = sample().to_bytes().expect("encode");
    let decoded = Program::from_bytes(&bytes).expect("decode");
    assert_eq!(decoded.to_bytes().expect("re-encode"), bytes);
}

#[test]
fn empty_program_without_halt_is_rejected() {
    let program = Program::new(vec![]);
    let bytes = program.to_bytes().expect("encode");
    assert!(matches!(
        Program::from_bytes(&bytes),
        Err(BytecodeError::MissingTerminator)
    ));
}

#[test]
fn header_size_matches_the_spec() {
    assert_eq!(HEADER_SIZE, 36);
    assert_eq!(qvm_bytecode::SECTION_ENTRY_SIZE, 12);
    assert!(qvm_bytecode::format_version_string().starts_with("QVMB/1.0"));
}
