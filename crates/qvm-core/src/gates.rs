//! Gate kernels expressed against registers.
//!
//! A [`QuantumMachine`](crate::machine::QuantumMachine) owns the *qubit pool*:
//! a vector of physical qubits plus the binding `register → qubit`. The kernels
//! in this module translate a gate on registers into the matching
//! [`StateVector`] call, so the VM never touches raw qubit indices.
//!
//! The pool is **masked**: qubits that have been freed keep their amplitudes
//! (they are simply no longer addressable until the slot is reused). Reusing a
//! slot resets that qubit to `|0⟩` first, which is what makes `QALLOC` after
//! `QFREE` deterministic.

use qvm_isa::OpCode;

use crate::state::{StateError, StateVector};

/// A gate applied to resolved physical qubit indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateOp {
    /// The opcode.
    pub op: OpCode,
    /// Physical qubits (1, 2 or 3 depending on the opcode).
    pub qubits: [usize; 3],
}

/// Apply a gate to the state vector.
///
/// # Errors
///
/// Propagates [`StateError`] for invalid or duplicated indices.
pub fn apply(state: &mut StateVector, op: OpCode, q: &[usize]) -> Result<(), StateError> {
    match op {
        OpCode::I => state.i(arg(q, 0)?),
        OpCode::X => state.x(arg(q, 0)?),
        OpCode::Y => state.y(arg(q, 0)?),
        OpCode::Z => state.z(arg(q, 0)?),
        OpCode::H => state.h(arg(q, 0)?),
        OpCode::S => state.s(arg(q, 0)?),
        OpCode::SDG => state.sdg(arg(q, 0)?),
        OpCode::T => state.t(arg(q, 0)?),
        OpCode::TDG => state.tdg(arg(q, 0)?),
        OpCode::SX => state.sx(arg(q, 0)?),
        OpCode::SXDG => state.sxdg(arg(q, 0)?),
        OpCode::CNot => state.cnot(arg(q, 0)?, arg(q, 1)?),
        OpCode::CZ => state.cz(arg(q, 0)?, arg(q, 1)?),
        OpCode::CH => state.ch(arg(q, 0)?, arg(q, 1)?),
        OpCode::Swap => state.swap(arg(q, 0)?, arg(q, 1)?),
        OpCode::CCX => state.ccx(arg(q, 0)?, arg(q, 1)?, arg(q, 2)?),
        OpCode::CSwap => state.cswap(arg(q, 0)?, arg(q, 1)?, arg(q, 2)?),
        other => Err(StateError::NumericalFailure(format!(
            "{} is not a gate, it cannot be applied to the state vector",
            other.mnemonic()
        ))),
    }
}

fn arg(q: &[usize], i: usize) -> Result<usize, StateError> {
    q.get(i)
        .copied()
        .ok_or_else(|| StateError::NumericalFailure(format!("gate is missing operand {}", i + 1)))
}

/// Number of qubit operands of a gate opcode.
#[must_use]
pub fn arity(op: OpCode) -> usize {
    op.operand_layout().quantum as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_hadamard_via_dispatch() {
        let mut s = StateVector::zeros(1);
        apply(&mut s, OpCode::H, &[0]).unwrap();
        assert!((s.amplitude_of(0).re - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    }

    #[test]
    fn rejects_non_gate_opcodes() {
        let mut s = StateVector::zeros(1);
        assert!(apply(&mut s, OpCode::Halt, &[]).is_err());
    }

    #[test]
    fn arity_matches_layout() {
        assert_eq!(arity(OpCode::H), 1);
        assert_eq!(arity(OpCode::CNot), 2);
        assert_eq!(arity(OpCode::CCX), 3);
    }

    #[test]
    fn missing_operand_is_reported() {
        let mut s = StateVector::zeros(2);
        assert!(apply(&mut s, OpCode::CNot, &[0]).is_err());
    }
}
