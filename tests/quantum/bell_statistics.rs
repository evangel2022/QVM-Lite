//! Statistical validation of the Bell state (>= 10 000 shots).
//!
//! Requirements from the task book:
//!
//! * only `00` and `11` may appear,
//! * `01` and `10` must have probability zero,
//! * the split between `00` and `11` must be inside a pre-set confidence band.

use qvm_tests::{assemble, example_source, run};

const SHOTS: u64 = 10_000;

fn bell_source() -> String {
    std::fs::read_to_string(example_source("bell")).expect("examples/bell.qvma")
}

/// Two-sided normal-approximation acceptance band for a fair coin:
/// `p = 0.5 ± z * sqrt(p(1-p)/n)`. `z = 4.5` gives a false-rejection budget of
/// about 7e-6 per run — small enough that CI is not flaky, large enough to catch
/// any real bias (a 1% bias is caught with probability > 0.97).
fn band(n: u64) -> (f64, f64) {
    let z = 4.5_f64;
    let p = 0.5_f64;
    let sigma = (p * (1.0 - p) / n as f64).sqrt();
    (p - z * sigma, p + z * sigma)
}

#[test]
fn bell_state_never_produces_01_or_10() {
    let summary = run(assemble(&bell_source()), SHOTS, 42);
    assert_eq!(summary.counts.total(), SHOTS);
    assert_eq!(
        summary.counts.get("01"),
        0,
        "outcome 01 must never occur: {:?}",
        summary.counts.sorted()
    );
    assert_eq!(summary.counts.get("10"), 0, "outcome 10 must never occur");
    assert_eq!(
        summary.counts.get("00") + summary.counts.get("11"),
        SHOTS,
        "every shot must be 00 or 11"
    );
}

#[test]
fn bell_state_split_is_within_the_confidence_band() {
    let (low, high) = band(SHOTS);
    for seed in [1u64, 42, 7, 2026, 999_983] {
        let summary = run(assemble(&bell_source()), SHOTS, seed);
        let p00 = summary.counts.frequency("00");
        let p11 = summary.counts.frequency("11");
        assert!(
            (low..=high).contains(&p00) && (low..=high).contains(&p11),
            "seed {seed}: P(00)={p00:.4}, P(11)={p11:.4} outside [{low:.4}, {high:.4}]"
        );
    }
}

#[test]
fn bell_state_distinct_outcomes_are_exactly_two() {
    let summary = run(assemble(&bell_source()), SHOTS, 3);
    assert_eq!(
        summary.counts.distinct(),
        2,
        "{:?}",
        summary.counts.sorted()
    );
}

#[test]
fn same_seed_same_counts_for_ten_thousand_shots() {
    let a = run(assemble(&bell_source()), SHOTS, 42);
    let b = run(assemble(&bell_source()), SHOTS, 42);
    assert_eq!(a.counts, b.counts);
}

#[test]
fn bell_program_qubits_and_registers() {
    let program = assemble(&bell_source());
    assert_eq!(program.qubit_count, 2);
    assert_eq!(program.classical_registers, 2);
}

#[test]
fn superposition_is_a_fair_coin() {
    let source = std::fs::read_to_string(example_source("superposition")).expect("example");
    let (low, high) = band(SHOTS);
    for seed in [1u64, 2, 3] {
        let summary = run(assemble(&source), SHOTS, seed);
        assert_eq!(summary.counts.distinct(), 2);
        let p0 = summary.counts.frequency("0");
        assert!(
            (low..=high).contains(&p0),
            "seed {seed}: P(0) = {p0:.4} outside [{low:.4}, {high:.4}]"
        );
    }
}

#[test]
fn ghz_split_is_within_the_confidence_band() {
    let source = std::fs::read_to_string(example_source("ghz")).expect("example");
    let (low, high) = band(SHOTS);
    let summary = run(assemble(&source), SHOTS, 11);
    assert_eq!(
        summary.counts.distinct(),
        2,
        "{:?}",
        summary.counts.sorted()
    );
    let p000 = summary.counts.frequency("000");
    assert!(
        (low..=high).contains(&p000),
        "P(000) = {p000:.4} outside [{low:.4}, {high:.4}]"
    );
    assert_eq!(summary.counts.get("111") + summary.counts.get("000"), SHOTS);
}
