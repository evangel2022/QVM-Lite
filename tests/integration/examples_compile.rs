//! Every shipped example must assemble cleanly and behave as documented.

use qvm_tests::{assemble_example, run};

const EXAMPLES: &[&str] = &["superposition", "bell", "ghz", "teleportation"];

#[test]
fn every_example_assembles() {
    for name in EXAMPLES {
        let program = assemble_example(name);
        assert!(
            !program.instructions.is_empty(),
            "{name} produced no instructions"
        );
        assert!(
            program
                .instructions
                .last()
                .is_some_and(|i| i.op == qvm_isa::OpCode::Halt),
            "{name} must end with HALT"
        );
    }
}

#[test]
fn every_example_runs() {
    for name in EXAMPLES {
        let summary = run(assemble_example(name), 100, 1);
        assert_eq!(summary.counts.total(), 100, "{name} lost shots");
        assert!(summary.all_ok(), "{name} had failing shots");
    }
}

#[test]
fn superposition_outcomes() {
    let summary = run(assemble_example("superposition"), 1000, 1);
    assert_eq!(summary.counts.distinct(), 2);
    assert_eq!(summary.counts.get("0") + summary.counts.get("1"), 1000);
}

#[test]
fn bell_outcomes() {
    let summary = run(assemble_example("bell"), 1000, 1);
    assert_eq!(summary.counts.get("00") + summary.counts.get("11"), 1000);
}

#[test]
fn ghz_outcomes() {
    let summary = run(assemble_example("ghz"), 1000, 1);
    assert_eq!(summary.counts.get("000") + summary.counts.get("111"), 1000);
}

#[test]
fn teleportation_outcomes() {
    let summary = run(assemble_example("teleportation"), 1000, 1);
    for (bits, _) in summary.counts.iter() {
        assert!(bits.ends_with('1'), "verification bit r0 must be 1: {bits}");
    }
}

#[test]
fn examples_have_descriptive_metadata() {
    for name in EXAMPLES {
        let program = assemble_example(name);
        assert!(program.metadata("name").is_some(), "{name} lacks a .name");
        assert!(
            program.metadata("description").is_some(),
            "{name} lacks a .desc"
        );
    }
}
