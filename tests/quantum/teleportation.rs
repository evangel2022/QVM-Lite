//! Quantum teleportation with classical feedback.
//!
//! The example teleports the state `|1⟩` through one Bell pair. Alice's
//! measurement results drive Bob's correction via `JMP_IF`, and the closing
//! `MEASURE q2, r0` must always read 1.

use qvm_bytecode::Program;
use qvm_core::{RunConfig, Vm};
use qvm_isa::OpCode;
use qvm_tests::{assemble_example, example_source, run};

fn teleport_program() -> Program {
    assemble_example("teleportation")
}

fn teleport_source() -> String {
    std::fs::read_to_string(example_source("teleportation")).expect("example")
}

#[test]
fn teleported_state_is_always_verified() {
    // r0 is the verification measurement of the teleported |1>; the outcome
    // string is printed with r0 as the rightmost (last) character.
    let summary = run(teleport_program(), 2000, 42);
    assert_eq!(summary.counts.total(), 2000);
    for (bits, count) in summary.counts.iter() {
        assert!(
            bits.ends_with('1'),
            "verification bit r0 must be 1, got `{bits}` ({count} shots)"
        );
    }
}

#[test]
fn teleportation_is_deterministic_for_a_seed() {
    let a = run(teleport_program(), 500, 123);
    let b = run(teleport_program(), 500, 123);
    assert_eq!(a.counts, b.counts);
}

#[test]
fn classical_feedback_really_depends_on_the_measurements() {
    // Both branches of the feedback must actually be taken: the selective
    // measurement produces both r2 = 0 and r2 = 1 across shots.
    let mut vm = Vm::load(
        teleport_program(),
        RunConfig::default().with_seed(Some(7)).with_shots(400),
    )
    .expect("vm");
    let summary = vm.run().expect("run");
    let mut seen = std::collections::BTreeSet::new();
    for shot in &summary.shots {
        let r2 = shot.classical.bits.get(&2).copied().unwrap_or(0);
        seen.insert(r2);
    }
    assert_eq!(
        seen,
        [0u8, 1u8]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>(),
        "both feedback branches must occur"
    );
}

#[test]
fn teleportation_program_contains_classical_feedback() {
    let program = teleport_program();
    let ops: Vec<OpCode> = program.instructions.iter().map(|i| i.op).collect();
    assert!(
        ops.contains(&OpCode::JmpIf),
        "the protocol needs conditional feedback"
    );
    for needed in [OpCode::X, OpCode::H, OpCode::CNot, OpCode::Measure] {
        assert!(ops.contains(&needed), "missing {needed:?}");
    }
}

#[test]
fn teleportation_rebuilds_the_state_on_the_target_qubit() {
    // Immediately before the verification measurement, q2 must hold |1>.
    let program = teleport_program().clone();
    let last_measure = program
        .instructions
        .iter()
        .rposition(|i| i.op == OpCode::Measure)
        .expect("verification measure");
    let mut vm = Vm::load(program, RunConfig::default().with_seed(Some(1))).expect("vm");
    while vm.pc() < last_measure as u32 && !vm.state().is_finished() {
        vm.step().expect("step");
    }
    // q2 is the last live register in the program's allocation order.
    let live = vm.machine().live_registers();
    let q2 = *live.last().expect("q2 is live");
    let p1 = vm.machine().probability_one(q2).expect("probability");
    assert!(
        (p1 - 1.0).abs() < 1e-9,
        "q2 must hold |1> before verification, P(1) = {p1}"
    );
}

#[test]
fn source_documents_the_protocol() {
    let source = teleport_source();
    assert!(source.contains("JMP_IF"), "feedback must be present");
    assert!(
        source.contains("fix_x"),
        "the correction label must be present"
    );
}
