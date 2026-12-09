//! Security / robustness tests: hostile, corrupted and adversarial inputs must
//! be rejected cleanly (no panic, no overflow, no unbounded work).

use qvm_bytecode::Program;
use qvm_core::{RunConfig, Vm, VmError};
use qvm_isa::{Instruction, OpCode};
use qvm_tests::{assemble, assemble_error};

/// Every byte value that is not a defined opcode must be rejected by the
/// instruction decoder.
#[test]
fn unknown_opcodes_are_rejected() {
    for byte in 0u8..=255 {
        if OpCode::from_u8(byte).is_ok() {
            continue;
        }
        let mut body = vec![byte];
        body.push(0xFF);
        assert!(
            qvm_isa::decode_body(&body).is_err(),
            "opcode {byte:#04x} was accepted"
        );
    }
}

#[test]
fn random_bytes_never_panic_the_loader() {
    // Deterministic pseudo-random byte strings, including some with the magic.
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for case in 0..2000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let len = (state % 512) as usize;
        let mut bytes: Vec<u8> = Vec::with_capacity(len + 4);
        if case % 2 == 0 {
            bytes.extend_from_slice(b"QVMB");
        }
        let mut s = state;
        for _ in 0..len {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            bytes.push(s as u8);
        }
        // Must return, must not panic.
        let _ = Program::from_bytes(&bytes);
    }
}

#[test]
fn random_corruption_of_valid_files_is_contained() {
    let mut program = Program::new(vec![
        Instruction::q1(OpCode::QAlloc, 0),
        Instruction::q1(OpCode::H, 0),
        Instruction::measure(0, 0),
        Instruction::none(OpCode::Halt),
    ]);
    program.qubit_count = 1;
    program.classical_registers = 1;
    let bytes = program.to_bytes().expect("encode");
    for i in 0..bytes.len() {
        for flip in [0x01u8, 0x80, 0xFF] {
            let mut copy = bytes.clone();
            copy[i] ^= flip;
            // No panic; either a clean error or a still-valid program.
            if let Ok(other) = Program::from_bytes(&copy) {
                assert!(other.instructions.len() <= bytes.len());
            }
        }
    }
}

#[test]
fn out_of_range_registers_are_rejected_by_the_assembler() {
    assert!(!assemble_error("QALLOC q32\nHALT\n").is_empty());
    assert!(!assemble_error("QALLOC q0\nH q0\nMEASURE q0, r64\nHALT\n").is_empty());
}

#[test]
fn illegal_jump_targets_are_rejected() {
    let errors = assemble_error("JMP 1000\nHALT\n");
    assert!(
        errors.iter().any(|d| d.code.as_str() == "E0406"),
        "{errors:?}"
    );
}

#[test]
fn unallocated_registers_are_rejected() {
    let errors = assemble_error("H q3\nHALT\n");
    assert!(
        errors.iter().any(|d| d.code.as_str() == "E0400"),
        "{errors:?}"
    );
}

#[test]
fn freed_register_use_is_rejected() {
    let errors = assemble_error("QALLOC q0\nQFREE q0\nH q0\nHALT\n");
    assert!(
        errors.iter().any(|d| d.code.as_str() == "E0400"),
        "{errors:?}"
    );
}

#[test]
fn too_many_qubits_is_rejected() {
    // 17 allocations exceed the 16-qubit architecture limit.
    let mut source = String::new();
    for i in 0..17 {
        source.push_str(&format!("QALLOC q{i}\n"));
    }
    source.push_str("HALT\n");
    let errors = assemble_error(&source);
    assert!(!errors.is_empty(), "assembly must report the overflow");
}

#[test]
fn huge_qubit_declaration_is_rejected() {
    assert!(!assemble_error(".qubits 1000\nQALLOC q0\nH q0\nHALT\n").is_empty());
}

#[test]
fn oversized_memory_budget_is_enforced() {
    // `RunConfig::validate` rejects a qubit limit above the architecture.
    let config = RunConfig {
        max_qubits: 17,
        ..RunConfig::default()
    };
    assert!(config.validate().is_err(), "17 qubits must be rejected");
    // The architecture limit (16 qubits, 1 MiB) is still accepted.
    assert!(RunConfig {
        max_qubits: 16,
        max_memory_bytes: 16 * 65536,
        ..RunConfig::default()
    }
    .validate()
    .is_ok());
    // A program declaring 17 qubits cannot even be loaded when the run is
    // configured for 16.
    let mut program = Program::new(vec![Instruction::none(OpCode::Halt)]);
    program.qubit_count = 17;
    assert!(matches!(
        Vm::load(program, RunConfig::default()),
        Err(VmError::QubitBudget {
            required: 17,
            allowed: 16
        })
    ));
}

#[test]
fn tiny_memory_budget_is_rejected() {
    let program = assemble("QALLOC q0\nH q0\nHALT\n");
    let config = RunConfig {
        max_memory_bytes: 8,
        ..RunConfig::default()
    };
    assert!(config.validate().is_err());
    let _ = program;
}

#[test]
fn step_limit_stops_infinite_loops() {
    let program = assemble("loop:\nJMP loop\nHALT\n");
    let config = RunConfig {
        max_steps_per_shot: 1000,
        seed: Some(1),
        ..RunConfig::default()
    };
    let mut vm = Vm::load(program, config).expect("load");
    let err = vm.run().unwrap_err();
    assert!(
        matches!(err, VmError::FuelExhausted { limit: 1000 }),
        "{err}"
    );
}

#[test]
fn zero_shot_count_is_rejected() {
    let config = RunConfig::default().with_shots(0);
    assert!(config.validate().is_err());
}

#[test]
fn excessive_shot_count_is_rejected() {
    let config = RunConfig::default().with_shots(u64::MAX);
    assert!(config.validate().is_err());
}

#[test]
fn duplicate_operands_are_rejected() {
    assert!(!assemble_error("QALLOC q0\nCNOT q0, q0\nHALT\n").is_empty());
}

#[test]
fn deeply_nested_jumps_terminate_or_hit_the_fuel_limit() {
    // A program that jumps back and forth; the fuel limit must stop it.
    let program = assemble("QALLOC q0\na:\nNOP\nJMP b\nb:\nX q0\nJMP a\nHALT\n");
    let config = RunConfig {
        max_steps_per_shot: 500,
        seed: Some(1),
        ..RunConfig::default()
    };
    let mut vm = Vm::load(program, config).expect("load");
    assert!(vm.run().is_err());
}

#[test]
fn empty_source_is_rejected_with_missing_halt() {
    let errors = assemble_error("");
    assert!(
        errors.iter().any(|d| d.code.as_str() == "E0407"),
        "{errors:?}"
    );
}

#[test]
fn whitespace_only_source_is_rejected() {
    assert!(!assemble_error("   \n\n\t\n").is_empty());
}
