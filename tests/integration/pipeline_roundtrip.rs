//! The full pipeline: source → assembler → bytecode → loader → VM.
//!
//! These tests verify that the bytecode file is a *complete* representation of
//! the program: executing the `.qvma` directly and executing the reloaded
//! `.qbc` must produce identical results.

use qvm_bytecode::Program;
use qvm_tests::{assemble, run};

#[test]
fn assemble_encode_decode_execute_matches_in_memory_execution() {
    let source =
        "QALLOC q0\nQALLOC q1\nH q0\nT q0\nCNOT q0, q1\nMEASURE q0, r0\nMEASURE q1, r1\nHALT\n";
    let in_memory = assemble(source);
    let bytes = in_memory.to_bytes().expect("encode");
    let reloaded = Program::from_bytes(&bytes).expect("decode");
    let a = run(in_memory, 300, 17);
    let b = run(reloaded, 300, 17);
    assert_eq!(a.counts, b.counts);
    assert_eq!(a.total_steps, b.total_steps);
}

#[test]
fn labels_and_relative_jumps_survive_round_trip() {
    let source =
        "QALLOC q0\nstart:\nH q0\nMEASURE q0, r0\nJMP_IF r0, done\nX q0\nJMP start\ndone:\nHALT\n";
    let program = assemble(source);
    let reloaded = Program::from_bytes(&program.to_bytes().expect("encode")).expect("decode");
    assert_eq!(program.instructions, reloaded.instructions);
}

#[test]
fn constants_and_aliases_resolve_identically_after_reload() {
    let source = ".equ ZERO = 0\n.alias Q = q0\n.alias C = r0\nQALLOC Q\nX Q\nMEASURE Q, C\nJMP_IF C, end\nNOP\nend:\nHALT\n";
    let program = assemble(source);
    let reloaded = Program::from_bytes(&program.to_bytes().expect("encode")).expect("decode");
    assert_eq!(program.instructions, reloaded.instructions);
    let a = run(program, 50, 3);
    let b = run(reloaded, 50, 3);
    assert_eq!(a.counts, b.counts);
}

#[test]
fn source_map_points_back_to_the_original_lines() {
    let source = "QALLOC q0\n\nH q0\nMEASURE q0, r0\nHALT\n";
    let program = assemble(source);
    assert_eq!(program.source_name(), Some("<test>"));
    let halt_index = program.instructions.len() - 1;
    let record = program
        .source_map
        .lookup(u32::try_from(halt_index).expect("index"))
        .expect("source record");
    assert_eq!(record.line, 5, "HALT is on line 5");
}

#[test]
fn bytecode_size_is_reasonable() {
    let program = assemble("QALLOC q0\nH q0\nMEASURE q0, r0\nHALT\n");
    let bytes = program.to_bytes().expect("encode");
    // Header + section table + code + constants + source map.
    assert!(bytes.len() < 1024, "small program is {} bytes", bytes.len());
}

#[test]
fn program_metadata_identifies_the_generator() {
    let program = assemble("QALLOC q0\nH q0\nHALT\n");
    let generator = program.metadata("generator").expect("generator metadata");
    assert!(generator.starts_with("qvm-assembler "), "{generator}");
}

#[test]
fn reloaded_program_still_verifies() {
    let program = assemble("QALLOC q0\nQALLOC q1\nH q0\nCNOT q0, q1\nMEASURE_ALL\nHALT\n");
    let reloaded = Program::from_bytes(&program.to_bytes().expect("encode")).expect("decode");
    reloaded.validate().expect("reloaded program verifies");
}

#[test]
fn all_directives_are_recorded() {
    let source =
        ".source \"meta.qvma\"\n.name \"meta\"\n.desc \"metadata test\"\nQALLOC q0\nH q0\nHALT\n";
    let program = assemble(source);
    assert_eq!(program.source_name(), Some("meta.qvma"));
    assert_eq!(program.metadata("name"), Some("meta"));
    assert_eq!(program.metadata("description"), Some("metadata test"));
}
