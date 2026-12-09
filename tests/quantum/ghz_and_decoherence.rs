//! GHZ-state correlations and measurement behaviour under repeated shots.

use qvm_tests::{assemble, run, vm};

fn ghz() -> qvm_bytecode::Program {
    assemble(
        "QALLOC q0\nQALLOC q1\nQALLOC q2\nH q0\nCNOT q0, q1\nCNOT q1, q2\nMEASURE q0, r0\nMEASURE q1, r1\nMEASURE q2, r2\nHALT\n",
    )
}

#[test]
fn ghz_all_three_bits_agree() {
    let summary = run(ghz(), 5000, 77);
    assert_eq!(summary.counts.total(), 5000);
    for (bits, count) in summary.counts.iter() {
        assert!(
            bits == "000" || bits == "111",
            "GHZ produced `{bits}` ({count} times)"
        );
    }
}

#[test]
fn ghz_partial_correlation_is_zero() {
    // Measuring only q0 and q1 of a GHZ state must still be perfectly
    // correlated: two-bit outcomes 01 and 10 never appear.
    let program = assemble(
        "QALLOC q0\nQALLOC q1\nQALLOC q2\nH q0\nCNOT q0, q1\nCNOT q1, q2\nMEASURE q0, r0\nMEASURE q1, r1\nHALT\n",
    );
    let summary = run(program, 4000, 5);
    assert_eq!(summary.counts.get("01"), 0);
    assert_eq!(summary.counts.get("10"), 0);
    assert_eq!(summary.counts.distinct(), 2);
}

#[test]
fn measuring_one_qubit_of_a_ghz_state_collapses_the_rest() {
    // After measuring q1, the other two qubits are deterministic.
    let program = assemble(
        "QALLOC q0\nQALLOC q1\nQALLOC q2\nH q0\nCNOT q0, q1\nCNOT q1, q2\nMEASURE q1, r1\nMEASURE q0, r0\nMEASURE q2, r2\nHALT\n",
    );
    let summary = run(program, 2000, 9);
    for (bits, _) in summary.counts.iter() {
        let b: Vec<char> = bits.chars().collect();
        assert!(
            b[0] == b[1] && b[1] == b[2],
            "inconsistent outcome `{bits}`"
        );
    }
}

#[test]
fn ghz_probabilities_are_half_half_before_measurement() {
    let mut v = vm(
        assemble("QALLOC q0\nQALLOC q1\nQALLOC q2\nH q0\nCNOT q0, q1\nCNOT q1, q2\nHALT\n"),
        1,
    );
    while !v.state().is_finished() {
        v.step().unwrap();
    }
    let p = v.machine().state().probabilities();
    assert!((p[0] - 0.5).abs() < 1e-12);
    assert!((p[7] - 0.5).abs() < 1e-12);
}

#[test]
fn barrier_does_not_change_the_state() {
    let program = assemble(
        "QALLOC q0\nQALLOC q1\nH q0\nCNOT q0, q1\nBARRIER q0, q1\nMEASURE q0, r0\nMEASURE q1, r1\nHALT\n",
    );
    let summary = run(program, 1000, 4);
    assert_eq!(summary.counts.get("01"), 0);
    assert_eq!(summary.counts.get("10"), 0);
}

#[test]
fn measure_all_records_every_live_register() {
    let program = assemble("QALLOC q0\nQALLOC q1\nH q0\nCNOT q0, q1\nMEASURE_ALL\nHALT\n");
    let summary = run(program, 500, 1);
    assert_eq!(summary.counts.distinct(), 2);
    assert_eq!(summary.counts.total(), 500);
}

#[test]
fn reset_returns_a_qubit_to_zero() {
    let program = assemble("QALLOC q0\nX q0\nRESET q0\nMEASURE q0, r0\nHALT\n");
    let summary = run(program, 100, 1);
    assert_eq!(
        summary.counts.get("0"),
        100,
        "{:?}",
        summary.counts.sorted()
    );
}
