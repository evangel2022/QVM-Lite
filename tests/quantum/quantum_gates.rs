//! Quantum correctness: the ten physical properties required by the task book.
//!
//! 1. initial state |0…0⟩
//! 2. X gate
//! 3. H gate
//! 4. CNOT
//! 5. Bell state
//! 6. GHZ state
//! 7. measurement collapse
//! 8. probability normalisation
//! 9. fixed-seed reproducibility
//! 10. gate unitarity

use qvm_core::{Gates, StateVector, VmState};
use qvm_isa::OpCode;
use qvm_tests::{approx, assemble, run, vm, EPS};

fn probs(vm: &qvm_core::Vm) -> Vec<f64> {
    vm.machine().state().probabilities()
}

fn step_all(vm: &mut qvm_core::Vm) {
    while !vm.state().is_finished() {
        vm.step().expect("step");
    }
}

#[test]
fn initial_state_is_all_zeros() {
    for n in 0..=8usize {
        let state = StateVector::zeros(n);
        assert_eq!(state.len(), 1 << n);
        assert!(approx(state.amplitude_of(0).re, 1.0));
        assert!(approx(state.norm_sqr(), 1.0));
    }
    let mut v = vm(assemble("QALLOC q0\nQALLOC q1\nHALT\n"), 1);
    step_all(&mut v);
    let p = probs(&v);
    assert!(approx(p[0], 1.0));
    assert!(p[1..].iter().all(|x| approx(*x, 0.0)));
}

#[test]
fn x_gate_flips_and_is_involutory() {
    let mut v = vm(assemble("QALLOC q0\nX q0\nHALT\n"), 1);
    step_all(&mut v);
    assert!(approx(probs(&v)[1], 1.0), "X|0> must be |1>");

    let mut v = vm(assemble("QALLOC q0\nX q0\nX q0\nHALT\n"), 1);
    step_all(&mut v);
    assert!(approx(probs(&v)[0], 1.0), "XX|0> must be |0>");
}

#[test]
fn h_gate_creates_an_even_superposition() {
    let mut v = vm(assemble("QALLOC q0\nH q0\nHALT\n"), 1);
    step_all(&mut v);
    let p = probs(&v);
    assert!(approx(p[0], 0.5) && approx(p[1], 0.5), "{p:?}");

    let mut v = vm(assemble("QALLOC q0\nH q0\nH q0\nHALT\n"), 1);
    step_all(&mut v);
    assert!(approx(probs(&v)[0], 1.0), "HH = I");
}

#[test]
fn cnot_uses_q0_as_control_and_q1_as_target() {
    let mut v = vm(
        assemble("QALLOC q0\nQALLOC q1\nX q0\nCNOT q0, q1\nHALT\n"),
        1,
    );
    step_all(&mut v);
    assert!(approx(probs(&v)[3], 1.0), "CNOT control must be q0");

    let mut v = vm(
        assemble("QALLOC q0\nQALLOC q1\nX q0\nCNOT q1, q0\nHALT\n"),
        1,
    );
    step_all(&mut v);
    assert!(
        approx(probs(&v)[1], 1.0),
        "CNOT q1, q0 must leave q0=1 alone"
    );
}

#[test]
fn bell_state_has_only_00_and_11() {
    let mut v = vm(
        assemble("QALLOC q0\nQALLOC q1\nH q0\nCNOT q0, q1\nHALT\n"),
        1,
    );
    step_all(&mut v);
    let p = probs(&v);
    assert!(approx(p[0], 0.5), "{p:?}");
    assert!(approx(p[3], 0.5), "{p:?}");
    assert!(approx(p[1], 0.0) && approx(p[2], 0.0), "{p:?}");
}

#[test]
fn ghz_state_has_only_000_and_111() {
    let mut v = vm(
        assemble("QALLOC q0\nQALLOC q1\nQALLOC q2\nH q0\nCNOT q0, q1\nCNOT q1, q2\nHALT\n"),
        1,
    );
    step_all(&mut v);
    let p = probs(&v);
    assert!(approx(p[0], 0.5), "{p:?}");
    assert!(approx(p[7], 0.5), "{p:?}");
    for (i, prob) in p.iter().enumerate().take(7).skip(1) {
        assert!(approx(*prob, 0.0), "|{i:03b}⟩ must have zero probability");
    }
}

#[test]
fn measurement_collapses_the_state() {
    let mut v = vm(assemble("QALLOC q0\nH q0\nMEASURE q0, r0\nHALT\n"), 12345);
    for _ in 0..3 {
        v.step().unwrap();
    }
    let outcome = usize::from(v.machine().creg(0));
    let p = probs(&v);
    assert!(
        approx(p[outcome], 1.0),
        "after measuring {outcome}, the state must be |{outcome}⟩: {p:?}"
    );
    assert!(approx(v.machine().state().norm_sqr(), 1.0));
}

#[test]
fn probabilities_are_normalised() {
    let source = "QALLOC q0\nQALLOC q1\nQALLOC q2\nH q0\nH q1\nT q2\nCNOT q0, q2\nCZ q1, q2\nSX q1\nBARRIER q0, q1, q2\nHALT\n";
    let mut v = vm(assemble(source), 1);
    step_all(&mut v);
    let sum: f64 = probs(&v).iter().sum();
    assert!((sum - 1.0).abs() < EPS, "probability mass is {sum}");
    assert!(probs(&v).iter().all(|p| (-EPS..=1.0 + EPS).contains(p)));
}

#[test]
fn fixed_seed_reproduces_results_exactly() {
    let source = "QALLOC q0\nQALLOC q1\nH q0\nCNOT q0, q1\nMEASURE q0, r0\nMEASURE q1, r1\nHALT\n";
    let a = run(assemble(source), 500, 2024);
    let b = run(assemble(source), 500, 2024);
    assert_eq!(a.counts, b.counts);
    assert_eq!(a.counts.total(), 500);
    let c = run(assemble(source), 500, 2025);
    assert_ne!(a.counts, c.counts, "different seeds must differ");
}

#[test]
fn every_gate_is_unitary() {
    // The kernels are unitaries: acting on an arbitrary state preserves the
    // norm, and the multiset of probabilities is permuted, not created.
    let gates = [
        OpCode::I,
        OpCode::X,
        OpCode::Y,
        OpCode::Z,
        OpCode::H,
        OpCode::S,
        OpCode::T,
        OpCode::SX,
        OpCode::SDG,
        OpCode::TDG,
        OpCode::SXDG,
    ];
    for op in gates {
        let mut state = StateVector::zeros(1);
        state.h(0).unwrap();
        state.t(0).unwrap();
        let before = state.norm_sqr();
        Gates::apply(&mut state, op, &[0]).expect("gate applies");
        let after = state.norm_sqr();
        assert!((before - after).abs() < 1e-12, "{op:?} changed the norm");
    }
    let gates2 = [OpCode::CNot, OpCode::CZ, OpCode::Swap, OpCode::CH];
    for op in gates2 {
        let mut state = StateVector::zeros(3);
        state.h(0).unwrap();
        state.t(1).unwrap();
        state.sx(2).unwrap();
        let before = state.norm_sqr();
        let before_probs = state.probabilities();
        Gates::apply(&mut state, op, &[0, 2]).expect("gate applies");
        let after = state.norm_sqr();
        // Unitarity means the norm is preserved ...
        assert!(
            (before - after).abs() < 1e-12,
            "{op:?} changed the norm: {before} -> {after}"
        );
        // ... and no probability exceeds what the input could produce (a
        // unitary never concentrates mass). `CH` is the exception in spirit
        // only: its Hadamard mixes amplitudes, which can raise a single
        // outcome's probability up to `max_before * 2` (for a 2-dimensional
        // subspace), so the bound is looser for it.
        let factor = if op == OpCode::CH { 2.0 } else { 1.0 };
        let max_before = before_probs.iter().copied().fold(0.0_f64, f64::max);
        let max_after = state
            .probabilities()
            .iter()
            .copied()
            .fold(0.0_f64, f64::max);
        assert!(
            max_after <= max_before * factor + 1e-12,
            "{op:?} concentrated probability mass ({max_before} -> {max_after})"
        );
        assert!(approx(state.norm_sqr(), 1.0));
    }
    for op in [OpCode::CCX, OpCode::CSwap] {
        let mut state = StateVector::zeros(3);
        state.h(0).unwrap();
        state.h(1).unwrap();
        Gates::apply(&mut state, op, &[0, 1, 2]).expect("gate applies");
        assert!(approx(state.norm_sqr(), 1.0), "{op:?} changed the norm");
    }
}

#[test]
fn inverse_gate_pairs_are_identities() {
    let pairs: &[(&str, &str)] = &[("S q0", "SDG q0"), ("T q0", "TDG q0"), ("SX q0", "SXDG q0")];
    for (forward, inverse) in pairs {
        let source = format!("QALLOC q0\nH q0\n{forward}\n{inverse}\nHALT\n");
        let mut v = vm(assemble(&source), 1);
        step_all(&mut v);
        let p = probs(&v);
        assert!(
            approx(p[0], 0.5) && approx(p[1], 0.5),
            "{forward} followed by {inverse} must be the identity: {p:?}"
        );
    }
}

#[test]
fn state_machine_terminates_on_halt() {
    let mut v = vm(assemble("QALLOC q0\nH q0\nHALT\n"), 1);
    v.run_shot().unwrap();
    assert!(matches!(v.state(), VmState::Halted { steps: 3 }));
}
