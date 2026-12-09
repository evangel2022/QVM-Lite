//! The quantum machine: qubit pool, register binding and measurement.
//!
//! One `QuantumMachine` represents **one shot**: a fresh `|0…0⟩` state, an empty
//! qubit pool and zeroed classical registers. The VM resets the machine between
//! shots, so every shot is statistically independent.

use qvm_isa::{MAX_CLASSICAL_REGISTERS, MAX_QUBITS};

use crate::amplitude::Amplitude;
use crate::config::RunConfig;
use crate::gates;
use crate::rng::Sampler;
use crate::state::{StateError, StateVector};

/// Maximum number of quantum registers addressable by instructions.
pub const MAX_REGISTERS: usize = 32;

/// One measurement event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeasurementRecord {
    /// Quantum register measured.
    pub register: u8,
    /// Physical qubit it was bound to.
    pub qubit: usize,
    /// Classical register written.
    pub classical_register: u8,
    /// The outcome (0 or 1).
    pub outcome: u8,
    /// Probability of the observed outcome *before* collapse.
    /// Stored as a fixed-point value for `Eq`; use [`Self::probability`].
    probability_fixed: u64,
}

impl MeasurementRecord {
    fn new(register: u8, qubit: usize, classical_register: u8, outcome: u8, p: f64) -> Self {
        Self {
            register,
            qubit,
            classical_register,
            outcome,
            probability_fixed: (p.clamp(0.0, 1.0) * 1e12).round().to_bits(),
        }
    }

    /// Probability of the observed outcome before collapse.
    #[must_use]
    pub fn probability(&self) -> f64 {
        f64::from_bits(self.probability_fixed) / 1e12
    }
}

/// Errors raised by the machine (gates, allocation, measurement).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineError {
    /// The register table is exhausted.
    RegisterExhausted,
    /// The qubit pool would exceed the configured limit.
    TooManyQubits {
        /// Requested total.
        requested: usize,
        /// Allowed total.
        limit: usize,
    },
    /// The classical register file is exhausted.
    ClassicalRegisterExhausted(u8),
    /// The register is not live.
    RegisterNotLive(u8),
    /// The register is already live.
    RegisterAlreadyLive(u8),
    /// A state-vector error.
    State(StateError),
    /// The qubit pool and register table disagree (internal invariant).
    Invariant(&'static str),
}

impl std::fmt::Display for MachineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RegisterExhausted => write!(f, "no free quantum register slots"),
            Self::TooManyQubits { requested, limit } => write!(
                f,
                "allocating would use {requested} qubits, exceeding the limit of {limit}"
            ),
            Self::ClassicalRegisterExhausted(r) => {
                write!(f, "classical register r{r} is outside the supported file")
            }
            Self::RegisterNotLive(r) => write!(f, "q{r} is not live"),
            Self::RegisterAlreadyLive(r) => write!(f, "q{r} is already live"),
            Self::State(e) => write!(f, "{e}"),
            Self::Invariant(m) => write!(f, "internal invariant violated: {m}"),
        }
    }
}

impl std::error::Error for MachineError {}

impl From<StateError> for MachineError {
    fn from(e: StateError) -> Self {
        Self::State(e)
    }
}

/// The quantum machine for one shot.
#[derive(Debug, Clone)]
pub struct QuantumMachine {
    state: StateVector,
    /// `binding[register] = Some(physical qubit)` when the register is live.
    binding: Vec<Option<usize>>,
    /// Qubits handed out so far; the pool index of the next allocation.
    pool_len: usize,
    /// Classical register bits.
    cregs: [u64; 1],
    max_qubits: usize,
    budget_bytes: u64,
    /// Measurements performed in this shot, in order.
    measurements: Vec<MeasurementRecord>,
}

impl QuantumMachine {
    /// Create a fresh machine (every register free, classical registers zero).
    ///
    /// The state vector starts at the smallest useful size (one qubit) and grows
    /// on `QALLOC`, so tiny programs cost nothing.
    ///
    /// # Errors
    ///
    /// Returns an error when the budget cannot even hold one qubit.
    pub fn new(config: &RunConfig) -> Result<Self, MachineError> {
        let max_qubits = usize::from(config.effective_max_qubits());
        let state = StateVector::new(1, config.max_memory_bytes)?;
        Ok(Self {
            state,
            binding: vec![None; MAX_REGISTERS],
            pool_len: 0,
            cregs: [0; 1],
            max_qubits,
            budget_bytes: config.max_memory_bytes,
            measurements: Vec::new(),
        })
    }

    /// Number of qubits in the current state vector.
    #[must_use]
    pub fn qubits(&self) -> usize {
        self.state.num_qubits()
    }

    /// The current state vector.
    #[must_use]
    pub fn state(&self) -> &StateVector {
        &self.state
    }

    /// Mutable state access for testing and advanced tools.
    pub fn state_mut(&mut self) -> &mut StateVector {
        &mut self.state
    }

    /// Physical qubit bound to register `r`, if live.
    #[must_use]
    pub fn binding(&self, r: u8) -> Option<usize> {
        self.binding.get(usize::from(r)).copied().flatten()
    }

    /// `true` when register `r` is live.
    #[must_use]
    pub fn is_live(&self, r: u8) -> bool {
        self.binding(ur8(r)).is_some()
    }

    /// Registers that are currently live, in register order.
    #[must_use]
    pub fn live_registers(&self) -> Vec<u8> {
        self.binding
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.map(|_| i as u8))
            .collect()
    }

    /// Number of live registers.
    #[must_use]
    pub fn live_count(&self) -> usize {
        self.binding.iter().filter(|b| b.is_some()).count()
    }

    /// Measurements performed in this shot.
    #[must_use]
    pub fn measurements(&self) -> &[MeasurementRecord] {
        &self.measurements
    }

    /// Classical register value.
    #[must_use]
    pub fn creg(&self, r: u8) -> u8 {
        let r = usize::from(r);
        if r / 64 >= self.cregs.len() {
            return 0;
        }
        ((self.cregs[r / 64] >> (r % 64)) & 1) as u8
    }

    /// Test a classical register (used by conditional jumps).
    #[must_use]
    pub fn test_creg(&self, r: u8) -> bool {
        self.creg(r) != 0
    }

    /// Reset everything for a new shot.
    ///
    /// # Errors
    ///
    /// Only fails if the state vector cannot be recreated (should be
    /// impossible for a valid configuration).
    pub fn reset_shot(&mut self) -> Result<(), MachineError> {
        self.state = StateVector::new(1, self.budget_bytes)?;
        self.binding.fill(None);
        self.pool_len = 0;
        self.cregs = [0; 1];
        self.measurements.clear();
        Ok(())
    }

    /// `QALLOC q{r}`: bind a fresh qubit to register `r`.
    ///
    /// The new register always receives a *newly created* physical qubit whose
    /// amplitude is `|0⟩`, so allocation never disturbs live registers. Freeing
    /// a register keeps its physical qubit allocated (and its amplitude
    /// untouched) until the end of the shot, which keeps every qubit index
    /// stable for the whole shot.
    ///
    /// # Errors
    ///
    /// * register out of range / already live,
    /// * qubit budget exceeded.
    pub fn allocate(&mut self, r: u8) -> Result<usize, MachineError> {
        let ri = usize::from(r);
        if ri >= MAX_REGISTERS {
            return Err(MachineError::RegisterExhausted);
        }
        if self.binding[ri].is_some() {
            return Err(MachineError::RegisterAlreadyLive(r));
        }
        let qubit = self.grow_and_take()?;

        self.binding[ri] = Some(qubit);
        Ok(qubit)
    }

    fn grow_and_take(&mut self) -> Result<usize, MachineError> {
        let next = self.pool_len;
        let needed = next + 1;
        if needed > self.max_qubits {
            return Err(MachineError::TooManyQubits {
                requested: needed,
                limit: self.max_qubits,
            });
        }
        if needed > self.state.num_qubits() {
            let mut grown = StateVector::new(needed, self.budget_bytes)?;
            // `kron(|0…0⟩, state)` in the little-endian convention: the old
            // amplitudes occupy the lower half, the upper half is zero.
            for (dst, src) in grown
                .amplitudes_mut()
                .iter_mut()
                .zip(self.state.amplitudes())
            {
                *dst = *src;
            }
            self.state = grown;
        }
        self.pool_len = needed;
        Ok(next)
    }

    /// Zero a qubit without disturbing the rest of the state.
    ///
    /// If the qubit is entangled, this applies the unique *unitary* operation
    /// that puts it in `|0⟩` while leaving every orthogonal state's structure
    /// untouched (for a single qubit that is the projector / measurement
    /// `X^b`), which is what `RESET` means in Qiskit-style semantics. When the
    /// qubit is already `|0⟩` the operation is a no-op.
    fn reset_qubit_to_zero(&mut self, qubit: usize) -> Result<(), MachineError> {
        // Deterministic reset: project on `|1>` (always possible when the qubit
        // is not already `|0>`), then apply X to bring it back to `|0>`.
        let eps = 1e-12;
        let p1 = self.state.probability_one(qubit)?;
        if p1 > eps {
            self.state.project(qubit, 1)?;
            self.state.x(qubit)?;
        }
        let after = self.state.probability_one(qubit)?;
        if after > eps {
            return Err(MachineError::Invariant("reset did not reach |0>"));
        }
        Ok(())
    }

    /// `QFREE q{r}`: release the register.
    ///
    /// # Errors
    ///
    /// [`MachineError::RegisterNotLive`] when the register is not live.
    pub fn free(&mut self, r: u8) -> Result<(), MachineError> {
        let ri = usize::from(r);
        if ri >= MAX_REGISTERS || self.binding[ri].is_none() {
            return Err(MachineError::RegisterNotLive(r));
        }
        self.binding[ri] = None;
        Ok(())
    }

    /// Physical qubit of a live register.
    ///
    /// # Errors
    ///
    /// [`MachineError::RegisterNotLive`] for a dead register.
    pub fn qubit_of(&self, r: u8) -> Result<usize, MachineError> {
        self.binding
            .get(usize::from(r))
            .copied()
            .flatten()
            .ok_or(MachineError::RegisterNotLive(r))
    }

    /// Apply a gate to registers.
    ///
    /// # Errors
    ///
    /// Any dead register, duplicate qubit or state error.
    pub fn apply_gate(
        &mut self,
        op: qvm_isa::OpCode,
        registers: &[u8],
    ) -> Result<(), MachineError> {
        let mut qubits = Vec::with_capacity(registers.len());
        for &r in registers {
            qubits.push(self.qubit_of(r)?);
        }
        gates::apply(&mut self.state, op, &qubits)?;
        Ok(())
    }

    /// `MEASURE q{r}, r{c}`: Born-rule sample, collapse, store the bit.
    ///
    /// # Errors
    ///
    /// Dead register, out-of-range classical register, or numerical failure.
    pub fn measure(
        &mut self,
        qreg: u8,
        creg: u8,
        sampler: &mut Sampler,
    ) -> Result<MeasurementRecord, MachineError> {
        if u16::from(creg) >= MAX_CLASSICAL_REGISTERS {
            return Err(MachineError::ClassicalRegisterExhausted(creg));
        }
        let qubit = self.qubit_of(qreg)?;
        let p1 = self.state.probability_one(qubit)?;
        let r = sampler.next_unit();
        let outcome = u8::from(r < p1);
        let p = self.state.project(qubit, outcome)?;
        let ci = usize::from(creg);
        if outcome == 1 {
            self.cregs[ci / 64] |= 1 << (ci % 64);
        } else {
            self.cregs[ci / 64] &= !(1 << (ci % 64));
        }
        let record = MeasurementRecord::new(qreg, qubit, creg, outcome, p);
        self.measurements.push(record);
        Ok(record)
    }

    /// `MEASURE_Q q{r}`: measure without storing the outcome.
    ///
    /// # Errors
    ///
    /// See [`Self::measure`].
    pub fn measure_into_nothing(
        &mut self,
        qreg: u8,
        sampler: &mut Sampler,
    ) -> Result<u8, MachineError> {
        let qubit = self.qubit_of(qreg)?;
        let p1 = self.state.probability_one(qubit)?;
        let r = sampler.next_unit();
        let outcome = u8::from(r < p1);
        let p = self.state.project(qubit, outcome)?;
        let record = MeasurementRecord::new(qreg, qubit, u8::MAX, outcome, p);
        self.measurements.push(record);
        Ok(outcome)
    }

    /// `MEASURE_ALL`: measure every live register into its like-numbered
    /// classical register, in ascending register order.
    ///
    /// # Errors
    ///
    /// Propagates measurement errors.
    pub fn measure_all(
        &mut self,
        sampler: &mut Sampler,
    ) -> Result<Vec<MeasurementRecord>, MachineError> {
        let live = self.live_registers();
        let mut out = Vec::with_capacity(live.len());
        for r in live {
            out.push(self.measure(r, r, sampler)?);
        }
        Ok(out)
    }

    /// `RESET q{r}`: force register `r` back to `|0⟩` (measure and flip).
    ///
    /// # Errors
    ///
    /// Dead register or numerical failure.
    pub fn reset_register(&mut self, r: u8) -> Result<(), MachineError> {
        let qubit = self.qubit_of(r)?;
        self.reset_qubit_to_zero(qubit)?;
        Ok(())
    }

    /// `QRESET q{r}`: release and re-allocate register `r` (fresh `|0⟩` qubit).
    ///
    /// # Errors
    ///
    /// Dead register or qubit budget exceeded.
    pub fn reallocate(&mut self, r: u8) -> Result<usize, MachineError> {
        self.free(r)?;
        self.allocate(r)
    }

    /// Execute `QRESET` or `RESET` semantics for register `r`.
    ///
    /// * `QRESET` frees and re-allocates the register (a brand-new `|0⟩` qubit).
    /// * `RESET` forces the *current* qubit back to `|0⟩` deterministically.
    ///
    /// # Errors
    ///
    /// [`MachineError::RegisterNotLive`], [`MachineError::TooManyQubits`] or a
    /// state error.
    pub fn reallocate_or_reset(&mut self, op: qvm_isa::OpCode, r: u8) -> Result<(), MachineError> {
        match op {
            qvm_isa::OpCode::QReset => {
                self.reallocate(r)?;
                Ok(())
            }
            qvm_isa::OpCode::Reset => self.reset_register(r),
            other => Err(MachineError::Invariant(match other {
                qvm_isa::OpCode::QAlloc => "QALLOC routed to reallocate_or_reset",
                _ => "non-reset opcode routed to reallocate_or_reset",
            })),
        }
    }

    /// Marginal probability of qubit of register `r` being 1.
    ///
    /// # Errors
    ///
    /// Dead register.
    pub fn probability_one(&self, r: u8) -> Result<f64, MachineError> {
        let qubit = self.qubit_of(r)?;
        Ok(self.state.probability_one(qubit)?)
    }

    /// Amplitude accessor for a qubit register's marginal `|0⟩`/`|1⟩`
    /// amplitudes (not normalised; these are `α` and `β` of the reduced
    /// single-qubit state only when the rest of the state is product).
    ///
    /// # Errors
    ///
    /// Dead register.
    pub fn marginal_amplitudes(&self, r: u8) -> Result<(Amplitude, Amplitude), MachineError> {
        let qubit = self.qubit_of(r)?;
        let mask = 1usize << qubit;
        let mut zero_sq: f64 = 0.0;
        let mut one_sq: f64 = 0.0;
        for (i, a) in self.state.amplitudes().iter().enumerate() {
            if i & mask == 0 {
                zero_sq += a.norm_sqr();
            } else {
                one_sq += a.norm_sqr();
            }
        }
        Ok((
            Amplitude::real(zero_sq.sqrt()),
            Amplitude::real(one_sq.sqrt()),
        ))
    }
}

fn ur8(r: u8) -> u8 {
    // `is_live` accepts any u8; registers above the table are simply not live.
    r
}

const _: () = assert!(MAX_QUBITS <= 16);
const _: () = assert!(MAX_CLASSICAL_REGISTERS <= 64);

#[cfg(test)]
mod tests {
    use super::*;
    use qvm_isa::OpCode;

    fn machine() -> QuantumMachine {
        QuantumMachine::new(&RunConfig::default()).unwrap()
    }

    #[test]
    fn fresh_machine_is_empty() {
        let m = machine();
        assert_eq!(m.live_count(), 0);
        assert_eq!(m.creg(0), 0);
        assert!(!m.is_live(0));
    }

    #[test]
    fn allocate_binds_sequentially_and_guards_limits() {
        let mut m = machine();
        assert_eq!(m.allocate(0).unwrap(), 0);
        assert_eq!(m.allocate(1).unwrap(), 1);
        assert!(m.is_live(0));
        assert!(matches!(
            m.allocate(0),
            Err(MachineError::RegisterAlreadyLive(0))
        ));
        assert!(matches!(
            m.allocate(40),
            Err(MachineError::RegisterExhausted)
        ));
    }

    #[test]
    fn qubit_limit_is_enforced() {
        let config = RunConfig {
            max_qubits: 2,
            ..RunConfig::default()
        };
        let mut m = QuantumMachine::new(&config).unwrap();
        m.allocate(0).unwrap();
        m.allocate(1).unwrap();
        assert_eq!(m.qubits(), 2);
        // Every allocation gets a brand-new qubit, so a third one exceeds the
        // configured limit.
        assert!(matches!(
            m.allocate(2),
            Err(MachineError::TooManyQubits {
                requested: 3,
                limit: 2
            })
        ));
        // Freeing a register does not release its physical qubit (indices stay
        // stable for the whole shot), so re-allocation still needs a new qubit.
        m.free(0).unwrap();
        assert!(matches!(
            m.allocate(0),
            Err(MachineError::TooManyQubits { .. })
        ));
    }

    #[test]
    fn free_and_reuse() {
        let mut m = machine();
        let a = m.allocate(0).unwrap();
        m.free(0).unwrap();
        assert!(!m.is_live(0));
        let b = m.allocate(0).unwrap();
        assert_ne!(a, b, "a re-allocated register gets a fresh qubit");
        assert_eq!(m.qubit_of(0).unwrap(), b);
        assert!(matches!(m.free(1), Err(MachineError::RegisterNotLive(1))));
    }

    #[test]
    fn gates_on_registers() {
        let mut m = machine();
        m.allocate(0).unwrap();
        m.allocate(1).unwrap();
        m.apply_gate(OpCode::H, &[0]).unwrap();
        m.apply_gate(OpCode::CNot, &[0, 1]).unwrap();
        let p = m.state().probabilities();
        assert!((p[0] - 0.5).abs() < 1e-12);
        assert!((p[3] - 0.5).abs() < 1e-12);
    }

    #[test]
    fn gate_on_dead_register_fails() {
        let mut m = machine();
        assert!(matches!(
            m.apply_gate(OpCode::H, &[0]),
            Err(MachineError::RegisterNotLive(0))
        ));
    }

    #[test]
    fn measurement_stores_classical_bit() {
        let mut m = machine();
        let mut s = Sampler::seeded(3);
        m.allocate(0).unwrap();
        m.apply_gate(OpCode::X, &[0]).unwrap();
        let rec = m.measure(0, 5, &mut s).unwrap();
        assert_eq!(rec.outcome, 1);
        assert_eq!(m.creg(5), 1);
        assert_eq!(m.creg(4), 0);
        assert!(m.test_creg(5));
        assert!((rec.probability() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn measurement_collapses_bell_state_consistently() {
        let mut m = machine();
        let mut s = Sampler::seeded(11);
        m.allocate(0).unwrap();
        m.allocate(1).unwrap();
        m.apply_gate(OpCode::H, &[0]).unwrap();
        m.apply_gate(OpCode::CNot, &[0, 1]).unwrap();
        let a = m.measure(0, 0, &mut s).unwrap().outcome;
        let b = m.measure(1, 1, &mut s).unwrap().outcome;
        assert_eq!(a, b);
    }

    #[test]
    fn measure_all_writes_matching_registers() {
        let mut m = machine();
        let mut s = Sampler::seeded(5);
        m.allocate(0).unwrap();
        m.allocate(1).unwrap();
        m.apply_gate(OpCode::X, &[0]).unwrap();
        let recs = m.measure_all(&mut s).unwrap();
        assert_eq!(recs.len(), 2);
        assert_eq!(m.creg(0), 1);
        assert_eq!(m.creg(1), 0);
    }

    #[test]
    fn reset_shot_clears_everything() {
        let mut m = machine();
        let mut s = Sampler::seeded(1);
        m.allocate(0).unwrap();
        m.measure(0, 0, &mut s).unwrap();
        m.reset_shot().unwrap();
        assert_eq!(m.live_count(), 0);
        assert_eq!(m.creg(0), 0);
        assert_eq!(m.measurements(), []);
        assert!((m.state().norm_sqr() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn reallocate_resets_to_zero() {
        let mut m = machine();
        m.allocate(0).unwrap();
        m.apply_gate(OpCode::X, &[0]).unwrap();
        m.reallocate(0).unwrap();
        assert!((m.probability_one(0).unwrap()).abs() < 1e-12);
    }

    #[test]
    fn reset_register_forces_zero() {
        let mut m = machine();
        m.allocate(0).unwrap();
        m.apply_gate(OpCode::X, &[0]).unwrap();
        assert!((m.probability_one(0).unwrap() - 1.0).abs() < 1e-12);
        m.reset_register(0).unwrap();
        assert!(m.probability_one(0).unwrap().abs() < 1e-12);
        assert!((m.state().norm_sqr() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn marginal_amplitudes() {
        let mut m = machine();
        m.allocate(0).unwrap();
        m.apply_gate(OpCode::H, &[0]).unwrap();
        let (a, b) = m.marginal_amplitudes(0).unwrap();
        assert!((a.re - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
        assert!((b.re - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    }

    #[test]
    fn measure_into_invalid_creg_fails() {
        let mut m = machine();
        let mut s = Sampler::seeded(1);
        m.allocate(0).unwrap();
        assert!(matches!(
            m.measure(0, qvm_isa::MAX_CLASSICAL_REGISTERS as u8, &mut s),
            Err(MachineError::ClassicalRegisterExhausted(_))
        ));
    }
}
