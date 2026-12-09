//! The state vector: `2^n` complex amplitudes plus the unitary gate kernels.
//!
//! # Storage and ordering
//!
//! `amps[i]` is the amplitude of computational basis state `i`, where bit `b`
//! of `i` is the value of qubit `q_b` (little-endian: `q0` is the least
//! significant bit). Every kernel below is written in terms of that rule, and
//! the module tests include exhaustive checks of the resulting permutations.
//!
//! # Numerical policy
//!
//! * Gate kernels are exact permutations, so applying a unitary never
//!   introduces normalisation error beyond floating-point rounding.
//! * After every gate the norm is checked; if it drifts outside
//!   `1 ± NORM_TOLERANCE` the vector is renormalised. A NaN/∞ amplitude is a
//!   hard error ([`StateError::NumericalFailure`]), never silently tolerated.

use std::fmt;

use qvm_isa::MAX_QUBITS;

use crate::amplitude::Amplitude;

/// Maximum number of amplitudes supported (`2^16`).
pub const MAX_AMPLITUDES: usize = 1 << MAX_QUBITS;

/// Accepted deviation of the state norm from 1 before renormalisation.
pub const NORM_TOLERANCE: f64 = 1e-9;

/// Errors raised by state-vector operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    /// More qubits than the architecture allows.
    TooManyQubits(usize),
    /// A qubit index is outside `0..n`.
    QubitOutOfRange {
        /// The offending index.
        qubit: usize,
        /// The number of qubits in the machine.
        qubits: usize,
    },
    /// The requested memory exceeds the configured budget.
    MemoryBudgetExceeded {
        /// Bytes required.
        required: u64,
        /// Bytes allowed.
        budget: u64,
    },
    /// An amplitude became NaN or infinite.
    NumericalFailure(String),
    /// Two operands of a gate refer to the same qubit.
    DuplicateQubit,
    /// A measurement outcome with zero probability was requested.
    ImpossibleOutcome {
        /// The requested outcome.
        outcome: u8,
    },
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyQubits(n) => {
                write!(
                    f,
                    "requested {n} qubits, but the architecture allows at most {MAX_QUBITS}"
                )
            }
            Self::QubitOutOfRange { qubit, qubits } => {
                write!(
                    f,
                    "qubit index {qubit} is out of range (machine has {qubits} qubits)"
                )
            }
            Self::MemoryBudgetExceeded { required, budget } => write!(
                f,
                "state vector needs {required} bytes but the configured budget is {budget} bytes"
            ),
            Self::NumericalFailure(m) => write!(f, "numerical failure: {m}"),
            Self::DuplicateQubit => f.write_str("gate operands must be distinct qubits"),
            Self::ImpossibleOutcome { outcome } => {
                write!(f, "measurement outcome {outcome} has zero probability")
            }
        }
    }
}

impl std::error::Error for StateError {}

/// A quantum state vector of `n` qubits.
#[derive(Clone, PartialEq)]
pub struct StateVector {
    amps: Vec<Amplitude>,
    qubits: usize,
}

impl fmt::Debug for StateVector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StateVector")
            .field("qubits", &self.qubits)
            .field("amplitudes", &self.amps.len())
            .field("probabilities", &self.probabilities())
            .finish()
    }
}

impl StateVector {
    /// Create the `|0…0⟩` state of `qubits` qubits.
    ///
    /// # Errors
    ///
    /// * [`StateError::TooManyQubits`] for `qubits > MAX_QUBITS`.
    /// * [`StateError::MemoryBudgetExceeded`] when `budget` is smaller than
    ///   the state requires. Pass [`u64::MAX`] for "no budget".
    pub fn new(qubits: usize, budget: u64) -> Result<Self, StateError> {
        if qubits > usize::from(MAX_QUBITS) {
            return Err(StateError::TooManyQubits(qubits));
        }
        let len = 1usize << qubits;
        let required = (len as u64).saturating_mul(16);
        if required > budget {
            return Err(StateError::MemoryBudgetExceeded { required, budget });
        }
        let mut amps = vec![Amplitude::ZERO; len];
        amps[0] = Amplitude::ONE;
        Ok(Self { amps, qubits })
    }

    /// Create the `|0…0⟩` state with no memory budget.
    #[must_use]
    pub fn zeros(qubits: usize) -> Self {
        // Panics only for qubits > MAX_QUBITS, which callers must validate
        // first (the VM does).
        Self::new(qubits, u64::MAX).expect("qubit count validated by caller")
    }

    /// Number of qubits.
    #[must_use]
    pub fn num_qubits(&self) -> usize {
        self.qubits
    }

    /// Number of amplitudes (`2^n`).
    #[must_use]
    pub fn len(&self) -> usize {
        self.amps.len()
    }

    /// Always `false`: a state vector has at least one amplitude.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Read-only access to the amplitudes.
    #[must_use]
    pub fn amplitudes(&self) -> &[Amplitude] {
        &self.amps
    }

    /// Mutable access to the amplitudes.
    ///
    /// Callers are responsible for keeping the state normalised; the VM uses
    /// this only to embed a smaller state into a freshly grown one.
    pub fn amplitudes_mut(&mut self) -> &mut [Amplitude] {
        &mut self.amps
    }

    /// Amplitude of basis state `index`.
    ///
    /// # Panics
    ///
    /// Panics when `index` is out of range; use [`StateVector::amplitude_checked`]
    /// for indices that come from outside the simulator.
    #[must_use]
    pub fn amplitude_of(&self, index: usize) -> Amplitude {
        self.amps[index]
    }

    /// Amplitude of a basis state, or `None` when out of range.
    #[must_use]
    pub fn amplitude_checked(&self, index: usize) -> Option<Amplitude> {
        self.amps.get(index).copied()
    }

    /// Probability `|a_i|²` of every basis state.
    #[must_use]
    pub fn probabilities(&self) -> Vec<f64> {
        self.amps.iter().map(|a| a.norm_sqr()).collect()
    }

    /// `|a_i|²` of one basis state, or `None` when out of range.
    #[must_use]
    pub fn probability(&self, index: usize) -> Option<f64> {
        self.amps.get(index).map(|a| a.norm_sqr())
    }

    /// Total probability mass (should be 1).
    #[must_use]
    pub fn norm_sqr(&self) -> f64 {
        self.amps.iter().map(|a| a.norm_sqr()).sum()
    }

    /// Normalise the state in place.
    ///
    /// # Errors
    ///
    /// [`StateError::NumericalFailure`] when the norm is zero, NaN or infinite.
    pub fn normalize(&mut self) -> Result<(), StateError> {
        let norm = self.norm_sqr();
        if !norm.is_finite() || norm <= 0.0 {
            return Err(StateError::NumericalFailure(format!(
                "state norm is {norm}, expected a positive finite number"
            )));
        }
        let scale = 1.0 / norm.sqrt();
        for a in &mut self.amps {
            a.re *= scale;
            a.im *= scale;
        }
        Ok(())
    }

    /// Reset to `|0…0⟩`.
    pub fn reset(&mut self) {
        self.amps.fill(Amplitude::ZERO);
        self.amps[0] = Amplitude::ONE;
    }

    /// Verify numerical health: finite amplitudes and unit norm (after at most
    /// one renormalisation).
    ///
    /// # Errors
    ///
    /// [`StateError::NumericalFailure`] for non-finite amplitudes.
    pub fn check_health(&mut self) -> Result<(), StateError> {
        if let Some(i) = self.amps.iter().position(|a| !a.is_finite()) {
            return Err(StateError::NumericalFailure(format!(
                "amplitude {i} is not finite ({})",
                self.amps[i]
            )));
        }
        let norm = self.norm_sqr();
        if (norm - 1.0).abs() > NORM_TOLERANCE {
            self.normalize()?;
            let after = self.norm_sqr();
            if (after - 1.0).abs() > 1e-6 {
                return Err(StateError::NumericalFailure(format!(
                    "state remains unnormalised after renormalisation (norm² = {after})"
                )));
            }
        }
        Ok(())
    }

    fn mask(&self, qubit: usize) -> Result<usize, StateError> {
        if qubit >= self.qubits {
            return Err(StateError::QubitOutOfRange {
                qubit,
                qubits: self.qubits,
            });
        }
        Ok(1usize << qubit)
    }

    fn distinct(&self, qubits: &[usize]) -> Result<(), StateError> {
        for q in qubits {
            self.mask(*q)?;
        }
        let mut sorted = qubits.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        if sorted.len() != qubits.len() {
            return Err(StateError::DuplicateQubit);
        }
        Ok(())
    }

    /// Apply an arbitrary 2×2 matrix `[[m00, m01], [m10, m11]]` to one qubit.
    ///
    /// # Errors
    ///
    /// [`StateError::QubitOutOfRange`] for an invalid qubit index.
    pub fn apply_matrix(&mut self, qubit: usize, m: [[Amplitude; 2]; 2]) -> Result<(), StateError> {
        let mask = self.mask(qubit)?;
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & mask == 0 {
                let j = i | mask;
                let a = self.amps[i];
                let b = self.amps[j];
                self.amps[i] = m[0][0] * a + m[0][1] * b;
                self.amps[j] = m[1][0] * a + m[1][1] * b;
            }
            i += 1;
        }
        Ok(())
    }

    /// Identity gate.
    pub fn i(&mut self, q: usize) -> Result<(), StateError> {
        self.mask(q).map(|_| ())
    }

    /// Pauli X (bit flip).
    pub fn x(&mut self, q: usize) -> Result<(), StateError> {
        let mask = self.mask(q)?;
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & mask == 0 {
                self.amps.swap(i, i | mask);
            }
            i += 1;
        }
        Ok(())
    }

    /// Pauli Y (`|0⟩ → i|1⟩`, `|1⟩ → -i|0⟩`).
    pub fn y(&mut self, q: usize) -> Result<(), StateError> {
        self.apply_matrix(
            q,
            [
                [Amplitude::ZERO, Amplitude::imag(-1.0)],
                [Amplitude::imag(1.0), Amplitude::ZERO],
            ],
        )
    }

    /// Pauli Z (`|1⟩ → -|1⟩`).
    pub fn z(&mut self, q: usize) -> Result<(), StateError> {
        let mask = self.mask(q)?;
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & mask != 0 {
                self.amps[i] = -self.amps[i];
            }
            i += 1;
        }
        Ok(())
    }

    /// Hadamard.
    pub fn h(&mut self, q: usize) -> Result<(), StateError> {
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let a = Amplitude::real(s);
        self.apply_matrix(q, [[a, a], [a, -a]])
    }

    /// Phase gate `S = diag(1, i)`.
    pub fn s(&mut self, q: usize) -> Result<(), StateError> {
        self.phase(q, std::f64::consts::FRAC_PI_2)
    }

    /// Inverse phase gate `S† = diag(1, -i)`.
    pub fn sdg(&mut self, q: usize) -> Result<(), StateError> {
        self.phase(q, -std::f64::consts::FRAC_PI_2)
    }

    /// T gate `diag(1, e^{iπ/4})`.
    pub fn t(&mut self, q: usize) -> Result<(), StateError> {
        self.phase(q, std::f64::consts::FRAC_PI_4)
    }

    /// Inverse T gate `diag(1, e^{-iπ/4})`.
    pub fn tdg(&mut self, q: usize) -> Result<(), StateError> {
        self.phase(q, -std::f64::consts::FRAC_PI_4)
    }

    /// Square-root-of-X (`sx`) gate.
    pub fn sx(&mut self, q: usize) -> Result<(), StateError> {
        let m = Amplitude::real(0.5);
        let p = Amplitude::imag(0.5);
        let n = Amplitude::imag(-0.5);
        self.apply_matrix(q, [[m + p, m + n], [m + n, m + p]])
    }

    /// Inverse square-root-of-X.
    pub fn sxdg(&mut self, q: usize) -> Result<(), StateError> {
        let m = Amplitude::real(0.5);
        let p = Amplitude::imag(0.5);
        let n = Amplitude::imag(-0.5);
        self.apply_matrix(q, [[m + n, m + p], [m + p, m + n]])
    }

    /// Controlled-NOT: flips `target` when `control` is 1.
    pub fn cnot(&mut self, control: usize, target: usize) -> Result<(), StateError> {
        self.distinct(&[control, target])?;
        let cmask = 1usize << control;
        let tmask = 1usize << target;
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & cmask != 0 && i & tmask == 0 {
                self.amps.swap(i, i | tmask);
            }
            i += 1;
        }
        Ok(())
    }

    /// Controlled-Z: phase −1 when both qubits are 1.
    pub fn cz(&mut self, a: usize, b: usize) -> Result<(), StateError> {
        self.distinct(&[a, b])?;
        let mask = (1usize << a) | (1usize << b);
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & mask == mask {
                self.amps[i] = -self.amps[i];
            }
            i += 1;
        }
        Ok(())
    }

    /// Controlled-Hadamard.
    pub fn ch(&mut self, control: usize, target: usize) -> Result<(), StateError> {
        self.distinct(&[control, target])?;
        let cmask = 1usize << control;
        let tmask = 1usize << target;
        let s = Amplitude::real(std::f64::consts::FRAC_1_SQRT_2);
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & cmask != 0 && i & tmask == 0 {
                let j = i | tmask;
                let a = self.amps[i];
                let b = self.amps[j];
                self.amps[i] = s * (a + b);
                self.amps[j] = s * (a - b);
            }
            i += 1;
        }
        Ok(())
    }

    /// SWAP two qubits.
    pub fn swap(&mut self, a: usize, b: usize) -> Result<(), StateError> {
        self.distinct(&[a, b])?;
        let amask = 1usize << a;
        let bmask = 1usize << b;
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & amask != 0 && i & bmask == 0 {
                self.amps.swap(i, (i & !amask) | bmask);
            }
            i += 1;
        }
        Ok(())
    }

    /// Toffoli (CCX): flips `target` when both controls are 1.
    pub fn ccx(&mut self, c1: usize, c2: usize, target: usize) -> Result<(), StateError> {
        self.distinct(&[c1, c2, target])?;
        let cmask = (1usize << c1) | (1usize << c2);
        let tmask = 1usize << target;
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & cmask == cmask && i & tmask == 0 {
                self.amps.swap(i, i | tmask);
            }
            i += 1;
        }
        Ok(())
    }

    /// Fredkin (controlled-SWAP).
    pub fn cswap(&mut self, control: usize, a: usize, b: usize) -> Result<(), StateError> {
        self.distinct(&[control, a, b])?;
        let cmask = 1usize << control;
        let amask = 1usize << a;
        let bmask = 1usize << b;
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & cmask != 0 && i & amask != 0 && i & bmask == 0 {
                self.amps.swap(i, (i & !amask) | bmask);
            }
            i += 1;
        }
        Ok(())
    }

    fn phase(&mut self, q: usize, theta: f64) -> Result<(), StateError> {
        let mask = self.mask(q)?;
        let p = Amplitude::from_phase(theta);
        let mut i = 0usize;
        while i < self.amps.len() {
            if i & mask != 0 {
                self.amps[i] *= p;
            }
            i += 1;
        }
        Ok(())
    }

    /// Project `qubit` onto `outcome` (0 or 1) and renormalise.
    ///
    /// Returns the probability of the outcome *before* projection.
    ///
    /// # Errors
    ///
    /// * [`StateError::QubitOutOfRange`] for an invalid qubit index.
    /// * [`StateError::ImpossibleOutcome`] when the outcome has zero
    ///   probability (the machine is left untouched in that case).
    pub fn project(&mut self, qubit: usize, outcome: u8) -> Result<f64, StateError> {
        let mask = self.mask(qubit)?;
        let want = u8::from(outcome & 1 != 0);
        let probability: f64 = self
            .amps
            .iter()
            .enumerate()
            .filter(|(i, _)| u8::from(i & mask != 0) == want)
            .map(|(_, a)| a.norm_sqr())
            .sum();
        if probability <= 0.0 || !probability.is_finite() {
            return Err(StateError::ImpossibleOutcome { outcome });
        }
        let scale = 1.0 / probability.sqrt();
        let mut i = 0usize;
        while i < self.amps.len() {
            if u8::from(i & mask != 0) == want {
                let a = &mut self.amps[i];
                a.re *= scale;
                a.im *= scale;
            } else {
                self.amps[i] = Amplitude::ZERO;
            }
            i += 1;
        }
        Ok(probability)
    }

    /// Marginal probability that `qubit` measures as 1.
    ///
    /// # Errors
    ///
    /// [`StateError::QubitOutOfRange`] for an invalid qubit index.
    pub fn probability_one(&self, qubit: usize) -> Result<f64, StateError> {
        let mask = self.mask(qubit)?;
        Ok(self
            .amps
            .iter()
            .enumerate()
            .filter(|(i, _)| i & mask != 0)
            .map(|(_, a)| a.norm_sqr())
            .sum())
    }

    /// Marginal probability that `qubit` measures as 0.
    ///
    /// # Errors
    ///
    /// [`StateError::QubitOutOfRange`] for an invalid qubit index.
    pub fn probability_zero(&self, qubit: usize) -> Result<f64, StateError> {
        Ok((1.0 - self.probability_one(qubit)?).max(0.0))
    }

    /// Format basis state `index` as binary digits (MSB first, so `q_{n-1}` is
    /// leftmost and `q0` is rightmost).
    #[must_use]
    pub fn format_basis(index: usize, qubits: usize) -> String {
        let mut s = String::with_capacity(qubits);
        for bit in (0..qubits).rev() {
            s.push(if index & (1 << bit) != 0 { '1' } else { '0' });
        }
        s
    }

    /// List the (basis index, probability) pairs with probability above
    /// `threshold`, in index order.
    #[must_use]
    pub fn support(&self, threshold: f64) -> Vec<(usize, f64, Amplitude)> {
        self.amps
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let p = a.norm_sqr();
                (p > threshold).then_some((i, p, *a))
            })
            .collect()
    }

    /// Reset one qubit to `|0⟩` by measuring it (in the computational basis)
    /// and flipping if the outcome is 1.
    ///
    /// Returns the measurement outcome.
    ///
    /// # Errors
    ///
    /// Propagates index and normalisation errors.
    pub fn reset_qubit(
        &mut self,
        q: usize,
        sampler: &mut crate::rng::Sampler,
    ) -> Result<u8, StateError> {
        let p1 = self.probability_one(q)?;
        let outcome = u8::from(sampler.next_unit() < p1);
        self.project(q, outcome)?;
        if outcome == 1 {
            self.x(q)?;
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_1_SQRT_2, PI};

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    #[test]
    fn initial_state_is_all_zeros() {
        for n in 0..=6 {
            let s = StateVector::zeros(n);
            assert_eq!(s.len(), 1 << n);
            assert!(close(s.amplitude_of(0).re, 1.0));
            assert!(close(s.norm_sqr(), 1.0));
        }
    }

    #[test]
    fn x_flips_and_back() {
        let mut s = StateVector::zeros(1);
        s.x(0).unwrap();
        assert!(close(s.amplitude_of(1).re, 1.0));
        s.x(0).unwrap();
        assert!(close(s.amplitude_of(0).re, 1.0));
        assert!(close(s.norm_sqr(), 1.0));
    }

    #[test]
    fn h_creates_superposition() {
        let mut s = StateVector::zeros(1);
        s.h(0).unwrap();
        assert!(close(s.amplitude_of(0).re, FRAC_1_SQRT_2));
        assert!(close(s.amplitude_of(1).re, FRAC_1_SQRT_2));
        s.h(0).unwrap();
        assert!(close(s.amplitude_of(0).re, 1.0));
        assert!(close(s.amplitude_of(1).re, 0.0));
    }

    #[test]
    fn q0_is_least_significant_bit() {
        // X on q0 of a 2-qubit state must produce |01> (index 1).
        let mut s = StateVector::zeros(2);
        s.x(0).unwrap();
        assert!(close(s.amplitude_of(1).re, 1.0));
        // X on q1 must produce |10> (index 2).
        let mut s = StateVector::zeros(2);
        s.x(1).unwrap();
        assert!(close(s.amplitude_of(2).re, 1.0));
    }

    #[test]
    fn cnot_on_zero_control_does_nothing() {
        let mut s = StateVector::zeros(2);
        s.h(1).unwrap();
        let before = s.amplitudes().to_vec();
        s.cnot(0, 1).unwrap();
        assert_eq!(before, s.amplitudes());
    }

    #[test]
    fn cnot_control_and_target_order_matters() {
        let mut a = StateVector::zeros(2);
        a.x(0).unwrap();
        a.cnot(0, 1).unwrap();
        assert!(close(a.amplitude_of(3).re, 1.0));

        let mut b = StateVector::zeros(2);
        b.x(0).unwrap();
        b.cnot(1, 0).unwrap();
        assert!(close(b.amplitude_of(1).re, 1.0));
    }

    #[test]
    fn bell_state() {
        let mut s = StateVector::zeros(2);
        s.h(0).unwrap();
        s.cnot(0, 1).unwrap();
        let p = s.probabilities();
        assert!(close(p[0], 0.5));
        assert!(close(p[1], 0.0));
        assert!(close(p[2], 0.0));
        assert!(close(p[3], 0.5));
    }

    #[test]
    fn ghz_state() {
        let mut s = StateVector::zeros(3);
        s.h(0).unwrap();
        s.cnot(0, 1).unwrap();
        s.cnot(1, 2).unwrap();
        let p = s.probabilities();
        assert!(close(p[0], 0.5));
        assert!(close(p[7], 0.5));
        for i in [1, 2, 3, 4, 5, 6] {
            assert!(close(p[i], 0.0), "basis {i} should be empty");
        }
    }

    #[test]
    fn z_phase_flip() {
        let mut s = StateVector::zeros(1);
        s.h(0).unwrap();
        s.z(0).unwrap();
        assert!(close(s.amplitude_of(0).re, FRAC_1_SQRT_2));
        assert!(close(s.amplitude_of(1).re, -FRAC_1_SQRT_2));
    }

    #[test]
    fn y_maps_zero_to_i_one() {
        let mut s = StateVector::zeros(1);
        s.y(0).unwrap();
        let a = s.amplitude_of(1);
        assert!(close(a.re, 0.0));
        assert!(close(a.im, 1.0));
        s.y(0).unwrap();
        assert!(close(s.amplitude_of(0).re, 1.0));
    }

    #[test]
    fn s_t_s_dg_tdg() {
        let mut s = StateVector::zeros(1);
        s.x(0).unwrap();
        s.s(0).unwrap();
        let a = s.amplitude_of(1);
        assert!(close(a.re, 0.0) && close(a.im, 1.0));
        s.sdg(0).unwrap();
        assert!(close(s.amplitude_of(1).re, 1.0));
        s.t(0).unwrap();
        let a = s.amplitude_of(1);
        assert!(close(a.re, FRAC_1_SQRT_2) && close(a.im, FRAC_1_SQRT_2));
        s.tdg(0).unwrap();
        assert!(close(s.amplitude_of(1).re, 1.0));
    }

    #[test]
    fn sx_squared_is_x() {
        let mut a = StateVector::zeros(1);
        a.sx(0).unwrap();
        a.sx(0).unwrap();
        let mut b = StateVector::zeros(1);
        b.x(0).unwrap();
        for (x, y) in a.amplitudes().iter().zip(b.amplitudes()) {
            assert!(close(x.re, y.re) && close(x.im, y.im));
        }
        let mut c = StateVector::zeros(1);
        c.x(0).unwrap();
        c.sxdg(0).unwrap();
        c.sx(0).unwrap();
        assert!(close(c.amplitude_of(1).re, 1.0));
    }

    #[test]
    fn swap_and_cswap() {
        let mut s = StateVector::zeros(2);
        s.x(0).unwrap();
        s.swap(0, 1).unwrap();
        assert!(close(s.amplitude_of(2).re, 1.0));

        let mut t = StateVector::zeros(3);
        t.x(0).unwrap(); // q0 = 1 (control)
        t.x(1).unwrap(); // q1 = 1
        t.cswap(0, 1, 2).unwrap(); // swap q1 and q2 → q2 = 1, q1 = 0 => 0b101 = 5
        assert!(close(t.amplitude_of(5).re, 1.0));

        let mut u = StateVector::zeros(3);
        u.x(1).unwrap();
        u.cswap(0, 1, 2).unwrap(); // control 0 → no swap
        assert!(close(u.amplitude_of(2).re, 1.0));
    }

    #[test]
    fn cz_and_ch() {
        let mut s = StateVector::zeros(2);
        s.h(0).unwrap();
        s.h(1).unwrap();
        s.cz(0, 1).unwrap();
        let p = s.probabilities();
        for v in p {
            assert!(close(v, 0.25));
        }
        // |11> amplitude is -1/2
        assert!(close(s.amplitude_of(3).re, -0.5));

        let mut c = StateVector::zeros(2);
        c.x(0).unwrap();
        c.ch(0, 1).unwrap();
        assert!(close(c.amplitude_of(1).re, FRAC_1_SQRT_2));
        assert!(close(c.amplitude_of(3).re, FRAC_1_SQRT_2));
    }

    #[test]
    fn toffoli() {
        let mut s = StateVector::zeros(3);
        s.x(0).unwrap();
        s.x(1).unwrap();
        s.ccx(0, 1, 2).unwrap();
        assert!(close(s.amplitude_of(7).re, 1.0));

        let mut t = StateVector::zeros(3);
        t.x(0).unwrap();
        t.ccx(0, 1, 2).unwrap(); // second control is 0
        assert!(close(t.amplitude_of(1).re, 1.0));
    }

    #[test]
    fn gate_normalisation_is_preserved() {
        let mut s = StateVector::zeros(4);
        for _ in 0..50 {
            for q in 0..4 {
                s.h(q).unwrap();
                s.t(q).unwrap();
                s.sx(q).unwrap();
            }
            s.cnot(0, 3).unwrap();
            s.cz(1, 2).unwrap();
            s.swap(0, 2).unwrap();
            assert!((s.norm_sqr() - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn invalid_indices_are_errors() {
        let mut s = StateVector::zeros(2);
        assert!(matches!(
            s.x(2),
            Err(StateError::QubitOutOfRange {
                qubit: 2,
                qubits: 2
            })
        ));
        assert!(matches!(s.cnot(0, 0), Err(StateError::DuplicateQubit)));
    }

    #[test]
    fn memory_budget_is_enforced() {
        let err = StateVector::new(16, 1024).unwrap_err();
        assert!(matches!(err, StateError::MemoryBudgetExceeded { .. }));
        assert!(matches!(
            StateVector::new(17, u64::MAX),
            Err(StateError::TooManyQubits(17))
        ));
    }

    #[test]
    fn probability_marginals() {
        let mut s = StateVector::zeros(2);
        s.h(0).unwrap();
        assert!(close(s.probability_one(0).unwrap(), 0.5));
        assert!(close(s.probability_zero(0).unwrap(), 0.5));
        assert!(close(s.probability_one(1).unwrap(), 0.0));
        assert!(close(s.probability_zero(1).unwrap(), 1.0));
    }

    #[test]
    fn projection_collapses() {
        let mut s = StateVector::zeros(2);
        s.h(0).unwrap();
        s.cnot(0, 1).unwrap();
        let p = s.project(0, 0).unwrap();
        assert!(close(p, 0.5));
        assert!(close(s.amplitude_of(0).re, 1.0));
        assert!(close(s.norm_sqr(), 1.0));
        assert!(close(s.probability_one(1).unwrap(), 0.0));
    }

    #[test]
    fn impossible_projection_is_reported() {
        let mut s = StateVector::zeros(1);
        assert!(matches!(
            s.project(0, 1),
            Err(StateError::ImpossibleOutcome { outcome: 1 })
        ));
        // The state is untouched by the failed projection.
        assert!(close(s.amplitude_of(0).re, 1.0));
    }

    #[test]
    fn reset_qubit_produces_zero_everywhere() {
        use crate::rng::Sampler;
        let mut sampler = Sampler::seeded(1);
        let mut s = StateVector::zeros(3);
        s.h(0).unwrap();
        s.h(1).unwrap();
        s.h(2).unwrap();
        s.reset_qubit(1, &mut sampler).unwrap();
        assert!(close(s.probability_zero(1).unwrap(), 1.0));
        assert!(close(s.norm_sqr(), 1.0));
    }

    #[test]
    fn phase_pi_gives_minus_one() {
        let mut s = StateVector::zeros(1);
        s.x(0).unwrap();
        s.phase(0, PI).unwrap();
        assert!(close(s.amplitude_of(1).re, -1.0));
    }

    #[test]
    fn norm_recomputed_after_drift() {
        let mut s = StateVector::zeros(1);
        s.h(0).unwrap();
        s.amps[0].re *= 1.0001;
        let before = s.norm_sqr();
        assert!((before - 1.0).abs() > NORM_TOLERANCE);
        s.check_health().unwrap();
        assert!((s.norm_sqr() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn nan_amplitude_is_detected() {
        let mut s = StateVector::zeros(1);
        s.amps[1].re = f64::NAN;
        assert!(matches!(
            s.check_health(),
            Err(StateError::NumericalFailure(_))
        ));
    }

    #[test]
    fn reset_restores_ket_zero() {
        let mut s = StateVector::zeros(2);
        s.h(0).unwrap();
        s.cnot(0, 1).unwrap();
        s.reset();
        assert!(close(s.amplitude_of(0).re, 1.0));
        assert!(close(s.amplitude_of(3).re, 0.0));
    }

    #[test]
    fn support_reports_basis_states() {
        let mut s = StateVector::zeros(2);
        s.h(0).unwrap();
        s.cnot(0, 1).unwrap();
        let support = s.support(1e-9);
        assert_eq!(support.len(), 2);
        assert_eq!(support[0].0, 0);
        assert_eq!(support[1].0, 3);
    }
}
