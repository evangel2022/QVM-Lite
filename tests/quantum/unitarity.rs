//! Unitarity: matrix-level checks of every implemented gate.
//!
//! Each 2×2 / 4×4 / 8×8 gate matrix `U` is extracted by acting on basis states,
//! then verified to satisfy `U† U = I` and `U U† = I` to numerical precision.

use qvm_core::StateVector;
use qvm_isa::OpCode;

const EPS: f64 = 1e-12;

/// Apply a gate to the `n`-qubit state whose only non-zero amplitude is basis
/// state `basis`, and return the resulting amplitudes.
fn column(op: OpCode, qubits: usize, operands: &[usize], basis: usize) -> Vec<(f64, f64)> {
    let mut state = StateVector::zeros(qubits);
    // Prepare |basis> exactly.
    for &q in operands {
        if basis & (1 << q) != 0 {
            state.x(q).expect("x");
        }
    }
    qvm_core::Gates::apply(&mut state, op, operands).expect("gate");
    state.amplitudes().iter().map(|a| (a.re, a.im)).collect()
}

/// `true` when `U† U = I` and `U U† = I` for the matrix built from `columns`.
fn is_unitary(columns: Vec<Vec<(f64, f64)>>) -> bool {
    let n = columns.len();
    // Check U†U = I: <col_i | col_j> == δ_ij
    for i in 0..n {
        for j in 0..n {
            let mut re = 0.0;
            let mut im = 0.0;
            for k in 0..n {
                let (ar, ai) = columns[i][k];
                let (br, bi) = columns[j][k];
                // conj(a) * b
                re += ar * br + ai * bi;
                im += ar * bi - ai * br;
            }
            let expected = if i == j { 1.0 } else { 0.0 };
            if (re - expected).abs() > EPS || im.abs() > EPS {
                return false;
            }
        }
    }
    true
}

#[test]
fn one_qubit_gates_are_unitary() {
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
        let columns = (0..2).map(|b| column(op, 1, &[0], b)).collect::<Vec<_>>();
        assert!(is_unitary(columns), "{op:?} is not unitary");
    }
}

#[test]
fn two_qubit_gates_are_unitary() {
    for op in [OpCode::CNot, OpCode::CZ, OpCode::Swap, OpCode::CH] {
        let columns = (0..4)
            .map(|b| column(op, 2, &[0, 1], b))
            .collect::<Vec<_>>();
        assert!(is_unitary(columns), "{op:?} is not unitary");
    }
}

#[test]
fn three_qubit_gates_are_unitary() {
    for op in [OpCode::CCX, OpCode::CSwap] {
        let columns = (0..8)
            .map(|b| column(op, 3, &[0, 1, 2], b))
            .collect::<Vec<_>>();
        assert!(is_unitary(columns), "{op:?} is not unitary");
    }
}

#[test]
fn self_inverse_gates_square_to_identity() {
    for op in [
        OpCode::I,
        OpCode::X,
        OpCode::Y,
        OpCode::Z,
        OpCode::H,
        OpCode::CNot,
        OpCode::CZ,
        OpCode::Swap,
        OpCode::CCX,
        OpCode::CSwap,
    ] {
        let ops: &[usize] = match op {
            OpCode::CNot | OpCode::CZ | OpCode::Swap => &[0, 1],
            OpCode::CCX | OpCode::CSwap => &[0, 1, 2],
            _ => &[0],
        };
        let qubits = if ops.len() == 1 {
            1
        } else if ops.len() == 2 {
            2
        } else {
            3
        };
        let mut state = StateVector::zeros(qubits);
        state.h(0).expect("h");
        state.t(ops[0]).expect("t");
        let before = state.amplitudes().to_vec();
        qvm_core::Gates::apply(&mut state, op, ops).expect("gate");
        qvm_core::Gates::apply(&mut state, op, ops).expect("gate");
        for (a, b) in state.amplitudes().iter().zip(before.iter()) {
            assert!(
                (a.re - b.re).abs() < 1e-12 && (a.im - b.im).abs() < 1e-12,
                "{op:?} is not self-inverse"
            );
        }
    }
}

#[test]
fn h_is_its_own_inverse_up_to_phase_convention() {
    // |0> --H--> (|0>+|1>)/sqrt2 --H--> |0>
    let mut s = StateVector::zeros(1);
    s.h(0).unwrap();
    s.h(0).unwrap();
    assert!((s.amplitude_of(0).re - 1.0).abs() < 1e-12);
    assert!(s.amplitude_of(1).re.abs() < 1e-12);
}

#[test]
fn y_squared_is_identity() {
    // Y = [[0, -i], [i, 0]], and (−i)(i) = 1, so Y² = I.
    let mut s = StateVector::zeros(1);
    s.h(0).unwrap();
    let before = s.amplitudes().to_vec();
    s.y(0).unwrap();
    s.y(0).unwrap();
    for (a, b) in s.amplitudes().iter().zip(before.iter()) {
        assert!(
            (a.re - b.re).abs() < 1e-12 && (a.im - b.im).abs() < 1e-12,
            "Y² must be I: {a:?} vs {b:?}"
        );
    }
}

#[test]
fn probability_is_conserved_over_long_random_like_sequences() {
    let mut s = StateVector::zeros(4);
    for round in 0..200 {
        for q in 0..4 {
            match round % 5 {
                0 => s.h(q).unwrap(),
                1 => s.t(q).unwrap(),
                2 => s.sx(q).unwrap(),
                3 => s.y(q).unwrap(),
                _ => s.sdg(q).unwrap(),
            }
        }
        s.cnot(0, 3).unwrap();
        s.cz(1, 2).unwrap();
        s.swap(0, 2).unwrap();
        let norm = s.norm_sqr();
        assert!(
            (norm - 1.0).abs() < 1e-10,
            "norm drifted to {norm} at round {round}"
        );
    }
}
