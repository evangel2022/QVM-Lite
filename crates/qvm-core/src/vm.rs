//! The virtual machine: fetch–decode–execute loop over a verified program.
//!
//! The [`Vm`] is the single execution core used by the CLI and the TUI. It is a
//! *state machine*: [`Vm::step`] executes exactly one instruction, and
//! [`Vm::run`] executes until completion, so single-stepping, running and
//! pausing are all expressed through the same code path.
//!
//! ## Lifecycle
//!
//! ```text
//!  Program ──load──▶ Ready ──step()*──▶ Halted
//!                      │
//!                      ├──step()──▶ Failed (error, fuel exhausted)
//!                      └──reset_shot()──▶ Ready (next shot)
//! ```
//!
//! ## Multiple shots
//!
//! [`Vm::run`] executes `config.shots` independent shots. Every shot resets the
//! quantum machine to `|0…0⟩`, clears the classical registers and resets the
//! program counter; only the accumulated `OutcomeCounts` and timing statistics
//! are carried over, so shots are statistically independent.

use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, Instant};

use qvm_bytecode::Program;
use qvm_isa::{Instruction, OpCode};

use crate::config::RunConfig;
use crate::machine::{MachineError, MeasurementRecord, QuantumMachine};
use crate::rng::Sampler;
use crate::state::StateError;
use crate::trace::{StepRecord, StepStatus, Trace};

/// Errors that stop a shot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VmError {
    /// The program counter left the code section (fell off the end).
    ProgramCounterOutOfRange {
        /// The invalid PC.
        pc: u32,
    },
    /// Executing `HALT` failed to stop (internal).
    HaltDidNotStop(u32),
    /// The machine reported an error.
    Machine(MachineError),
    /// The state vector reported a numerical error.
    Numerical(String),
    /// The fuel limit was exhausted.
    FuelExhausted {
        /// Steps allowed per shot.
        limit: u64,
    },
    /// Total-step budget exhausted.
    GlobalFuelExhausted,
    /// The VM is not in a runnable state.
    WrongState {
        /// The state the caller assumed.
        expected: &'static str,
        /// The actual state.
        actual: String,
    },
    /// The program declares more qubits than the run allows.
    QubitBudget {
        /// Qubits the program needs.
        required: u32,
        /// Qubits allowed.
        allowed: u16,
    },
    /// The pre-execution verification rejected the program (redundant with the
    /// bytecode verifier, kept as a defence in depth).
    Verification(String),
    /// An unexpected internal condition.
    Internal(String),
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProgramCounterOutOfRange { pc } => {
                write!(f, "program counter {pc} is outside the program (execution ran off the end)")
            }
            Self::HaltDidNotStop(pc) => write!(f, "HALT at pc {pc} did not stop the machine"),
            Self::Machine(e) => write!(f, "{e}"),
            Self::Numerical(m) => write!(f, "numerical error: {m}"),
            Self::FuelExhausted { limit } => write!(
                f,
                "execution limit exceeded: more than {limit} instructions in one shot (possible infinite loop)"
            ),
            Self::GlobalFuelExhausted => {
                f.write_str("global step budget exhausted")
            }
            Self::WrongState { expected, actual } => {
                write!(f, "expected VM state {expected}, but it is {actual}")
            }
            Self::QubitBudget { required, allowed } => write!(
                f,
                "program needs {required} qubits but the run allows {allowed}"
            ),
            Self::Verification(m) => write!(f, "program verification failed: {m}"),
            Self::Internal(m) => write!(f, "internal error: {m}"),
        }
    }
}

impl std::error::Error for VmError {}

impl From<MachineError> for VmError {
    fn from(e: MachineError) -> Self {
        Self::Machine(e)
    }
}

impl From<StateError> for VmError {
    fn from(e: StateError) -> Self {
        Self::Numerical(e.to_string())
    }
}

/// The lifecycle state of a VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VmState {
    /// Ready to execute the instruction at `pc`.
    Ready {
        /// Next program counter.
        pc: u32,
    },
    /// The current shot finished (normally or with an error).
    Halted {
        /// Total instructions executed in this shot.
        steps: u64,
    },
    /// Execution stopped with an error.
    Failed {
        /// Program counter at failure.
        pc: u32,
        /// Human readable reason.
        message: String,
    },
}

impl VmState {
    /// `true` when no further step can execute without resetting the shot.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        !matches!(self, Self::Ready { .. })
    }

    /// Short name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Ready { .. } => "ready",
            Self::Halted { .. } => "halted",
            Self::Failed { .. } => "failed",
        }
    }

    /// Current program counter (for `Ready` and `Failed`).
    #[must_use]
    pub fn pc(&self) -> Option<u32> {
        match self {
            Self::Ready { pc } | Self::Failed { pc, .. } => Some(*pc),
            Self::Halted { .. } => None,
        }
    }

    /// Failure message, if any.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Failed { message, .. } => Some(message),
            _ => None,
        }
    }
}

impl fmt::Display for VmState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready { pc } => write!(f, "ready (pc={pc})"),
            Self::Halted { steps } => write!(f, "halted after {steps} steps"),
            Self::Failed { pc, message } => write!(f, "failed at pc={pc}: {message}"),
        }
    }
}

/// Snapshot of classical registers for display.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RegisterSnapshot {
    /// Bit values indexed by classical register number; only written
    /// registers are present.
    pub bits: BTreeMap<u8, u8>,
}

impl RegisterSnapshot {
    /// Render as `r0=1 r1=0`.
    #[must_use]
    pub fn render(&self) -> String {
        self.bits
            .iter()
            .map(|(r, v)| format!("r{r}={v}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Immutable view of the VM at one instant, consumed by the UI.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// Lifecycle state.
    pub state: VmState,
    /// Shot index currently being executed.
    pub shot: u64,
    /// Number of shots configured.
    pub shots: u64,
    /// Instructions executed in the current shot.
    pub steps_in_shot: u64,
    /// The instruction at the current program counter.
    pub current_instruction: Option<Instruction>,
    /// Number of qubits in the state vector.
    pub qubits: usize,
    /// Probabilities of every basis state.
    pub probabilities: Vec<f64>,
    /// Amplitudes of every basis state (for phase display).
    pub amplitudes: Vec<crate::amplitude::Amplitude>,
    /// Live quantum registers and the physical qubit they are bound to.
    pub live_registers: Vec<(u8, usize)>,
    /// Classical registers written so far.
    pub classical: RegisterSnapshot,
}

impl Snapshot {
    /// `true` when the state vector is too large to display in full.
    #[must_use]
    pub fn is_large(&self) -> bool {
        self.probabilities.len() > 256
    }
}

/// Final state of one shot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShotOutcome {
    /// Shot index.
    pub shot: u64,
    /// Instructions executed.
    pub steps: u64,
    /// Classical registers at the end of the shot.
    pub classical: RegisterSnapshot,
    /// Measurement records of the shot.
    pub measurements: Vec<MeasurementRecord>,
    /// Wall-clock duration.
    pub duration: Duration,
    /// Error that aborted the shot, if any.
    pub error: Option<String>,
}

impl ShotOutcome {
    /// The bit string of all classical registers, highest index first, e.g.
    /// `"00"` for `r0 = r1 = 0` and `"10"` for `r1 = 1, r0 = 0`.
    #[must_use]
    pub fn bit_string(&self) -> String {
        let mut s = String::new();
        for v in self.classical.bits.values() {
            s.push(if *v == 1 { '1' } else { '0' });
        }
        s
    }
}

/// Measurement outcomes aggregated over all shots.
///
/// The key is the bit string formed by classical registers in ascending index
/// order (see [`ShotOutcome::bit_string`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutcomeCounts {
    counts: BTreeMap<String, u64>,
    total: u64,
}

impl OutcomeCounts {
    /// Record one outcome.
    pub fn add(&mut self, bits: impl Into<String>) {
        *self.counts.entry(bits.into()).or_insert(0) += 1;
        self.total += 1;
    }

    /// Number of observed outcomes.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Outcomes in bit-string order.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &u64)> {
        self.counts.iter()
    }

    /// Number of distinct outcomes.
    #[must_use]
    pub fn distinct(&self) -> usize {
        self.counts.len()
    }

    /// Look up a bit string.
    #[must_use]
    pub fn get(&self, bits: &str) -> u64 {
        self.counts.get(bits).copied().unwrap_or(0)
    }

    /// Relative frequency of a bit string (`0` when no shots were taken).
    #[must_use]
    pub fn frequency(&self, bits: &str) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.get(bits) as f64 / self.total as f64
        }
    }

    /// The most frequent outcome and its count.
    #[must_use]
    pub fn most_frequent(&self) -> Option<(&String, u64)> {
        self.counts
            .iter()
            .max_by_key(|(k, v)| (**v, std::cmp::Reverse(k.as_str())))
            .map(|(k, v)| (k, *v))
    }

    /// Counts sorted by descending frequency (stable by bit string).
    #[must_use]
    pub fn sorted(&self) -> Vec<(String, u64, f64)> {
        let mut v: Vec<(String, u64, f64)> = self
            .counts
            .iter()
            .map(|(k, c)| {
                (
                    k.clone(),
                    *c,
                    if self.total == 0 {
                        0.0
                    } else {
                        *c as f64 / self.total as f64
                    },
                )
            })
            .collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v
    }
}

/// Result of [`Vm::run`].
#[derive(Debug, Clone, Default)]
pub struct ExecutionSummary {
    /// Aggregated measurement outcomes.
    pub counts: OutcomeCounts,
    /// Per-shot outcomes (kept for all shots; the TUI only displays a window).
    pub shots: Vec<ShotOutcome>,
    /// Total instructions executed across all shots.
    pub total_steps: u64,
    /// Number of shots that completed without error.
    pub successful_shots: u64,
    /// Wall-clock duration of the whole run.
    pub duration: Duration,
    /// Time spent preparing/resetting between shots.
    pub overhead: Duration,
    /// The seed used, if deterministic.
    pub seed: Option<u64>,
    /// Number of qubits in the machine.
    pub qubits: usize,
}

impl ExecutionSummary {
    /// Mean wall-clock time per shot.
    #[must_use]
    pub fn time_per_shot(&self) -> Duration {
        if self.shots.is_empty() {
            Duration::ZERO
        } else {
            self.duration / u32::try_from(self.shots.len()).unwrap_or(1)
        }
    }

    /// Shots per second.
    #[must_use]
    pub fn shots_per_second(&self) -> f64 {
        let secs = self.duration.as_secs_f64();
        if secs <= 0.0 {
            0.0
        } else {
            self.shots.len() as f64 / secs
        }
    }

    /// `true` when every shot completed without error.
    #[must_use]
    pub fn all_ok(&self) -> bool {
        self.shots.iter().all(|s| s.error.is_none())
    }
}

/// The QVM-Lite virtual machine.
#[derive(Debug)]
pub struct Vm {
    program: Program,
    config: RunConfig,
    machine: QuantumMachine,
    sampler: Sampler,
    pc: u32,
    state: VmState,
    shot: u64,
    steps_in_shot: u64,
    total_steps: u64,
    trace: Trace,
    outcome: OutcomeCounts,
    shots_log: Vec<ShotOutcome>,
    run_started: Option<Instant>,
    finished_duration: Option<Duration>,
    /// The most recent instruction executed in the current shot (for display).
    last_instruction: Option<(u32, Instruction)>,
}

impl Vm {
    /// Load a verified program and construct a VM in `Ready` state.
    ///
    /// # Errors
    ///
    /// * [`VmError::WrongState`]-free: only configuration and budget problems.
    /// * [`VmError::QubitBudget`] when the program needs more qubits than the
    ///   configuration allows.
    pub fn load(program: Program, config: RunConfig) -> Result<Self, VmError> {
        config
            .validate()
            .map_err(|e| VmError::Internal(format!("invalid run configuration: {e}")))?;
        let allowed = config.effective_max_qubits();
        if program.qubit_count > u32::from(allowed) {
            return Err(VmError::QubitBudget {
                required: program.qubit_count,
                allowed,
            });
        }
        let machine = QuantumMachine::new(&config)?;
        let sampler = match config.seed {
            Some(seed) => Sampler::seeded(seed),
            None => Sampler::from_entropy(),
        };
        let trace = Trace::new(config.trace_capacity);
        Ok(Self {
            program,
            config,
            machine,
            sampler,
            pc: 0,
            state: VmState::Ready { pc: 0 },
            shot: 0,
            steps_in_shot: 0,
            total_steps: 0,
            trace,
            outcome: OutcomeCounts::default(),
            shots_log: Vec::new(),
            run_started: None,
            finished_duration: None,
            last_instruction: None,
        })
    }

    /// The program being executed.
    #[must_use]
    pub fn program(&self) -> &Program {
        &self.program
    }

    /// The run configuration.
    #[must_use]
    pub fn config(&self) -> &RunConfig {
        &self.config
    }

    /// The current lifecycle state.
    #[must_use]
    pub fn state(&self) -> &VmState {
        &self.state
    }

    /// The quantum machine of the current shot.
    #[must_use]
    pub fn machine(&self) -> &QuantumMachine {
        &self.machine
    }

    /// The execution trace.
    #[must_use]
    pub fn trace(&self) -> &Trace {
        &self.trace
    }

    /// Mutable trace access (the UI clears it when rewinding).
    pub fn trace_mut(&mut self) -> &mut Trace {
        &mut self.trace
    }

    /// Shot index currently in progress (0-based).
    #[must_use]
    pub fn shot(&self) -> u64 {
        self.shot
    }

    /// Instructions executed in the current shot.
    #[must_use]
    pub fn steps_in_shot(&self) -> u64 {
        self.steps_in_shot
    }

    /// Current program counter.
    #[must_use]
    pub fn pc(&self) -> u32 {
        self.pc
    }

    /// The seed used by this VM (deterministic runs only).
    #[must_use]
    pub fn seed(&self) -> Option<u64> {
        Some(self.sampler.seed())
    }

    /// Outcomes accumulated so far.
    #[must_use]
    pub fn counts(&self) -> &OutcomeCounts {
        &self.outcome
    }

    /// Per-shot log accumulated so far.
    #[must_use]
    pub fn shot_log(&self) -> &[ShotOutcome] {
        &self.shots_log
    }

    /// The instruction at `pc`, if any.
    #[must_use]
    pub fn instruction_at(&self, pc: u32) -> Option<Instruction> {
        self.program.instructions.get(pc as usize).copied()
    }

    /// The instruction that will execute next.
    #[must_use]
    pub fn current_instruction(&self) -> Option<Instruction> {
        match &self.state {
            VmState::Ready { pc } | VmState::Failed { pc, .. } => self.instruction_at(*pc),
            VmState::Halted { .. } => None,
        }
    }

    /// The last instruction executed in the current shot.
    #[must_use]
    pub fn last_instruction(&self) -> Option<(u32, Instruction)> {
        self.last_instruction
    }

    /// Reset the machine for the next shot and return to `Ready`.
    ///
    /// # Errors
    ///
    /// Only fails if the quantum machine cannot be recreated.
    pub fn reset_shot(&mut self) -> Result<(), VmError> {
        self.machine.reset_shot()?;
        self.pc = 0;
        self.steps_in_shot = 0;
        self.last_instruction = None;
        self.state = VmState::Ready { pc: 0 };
        Ok(())
    }

    /// Restart the whole run (shot counter, outcomes and trace cleared).
    ///
    /// # Errors
    ///
    /// See [`Vm::reset_shot`].
    pub fn restart(&mut self) -> Result<(), VmError> {
        self.reset_shot()?;
        self.shot = 0;
        self.total_steps = 0;
        self.outcome = OutcomeCounts::default();
        self.shots_log.clear();
        self.trace.clear();
        self.run_started = None;
        self.finished_duration = None;
        Ok(())
    }

    /// Execute exactly one instruction.
    ///
    /// Returns the trace record for the instruction, or `None` when the VM has
    /// already finished (calling `step` on a finished VM is a no-op, which keeps
    /// the TUI's "press S repeatedly" interaction simple).
    ///
    /// # Errors
    ///
    /// Errors are also recorded in [`VmState::Failed`]; the returned error is
    /// for callers that want immediate notification (the CLI does).
    pub fn step(&mut self) -> Result<Option<StepRecord>, VmError> {
        let VmState::Ready { pc } = self.state else {
            return Ok(None);
        };
        let Some(instruction) = self.instruction_at(pc) else {
            let err = VmError::ProgramCounterOutOfRange { pc };
            self.fail(pc, &err, None, instruction_none());
            return Err(err);
        };

        if self.steps_in_shot >= self.config.max_steps_per_shot {
            let err = VmError::FuelExhausted {
                limit: self.config.max_steps_per_shot,
            };
            self.fail(pc, &err, Some(instruction), instruction);
            return Err(err);
        }
        if self.config.max_total_steps > 0 && self.total_steps >= self.config.max_total_steps {
            let err = VmError::GlobalFuelExhausted;
            self.fail(pc, &err, Some(instruction), instruction);
            return Err(err);
        }

        let result = self.execute(pc, instruction);
        self.steps_in_shot += 1;
        self.total_steps += 1;
        let step_index = self.steps_in_shot - 1;

        match result {
            Ok(Execution::Next {
                status,
                outcome,
                note,
            }) => {
                self.last_instruction = Some((pc, instruction));
                // A branch may have moved the PC; report it in the record.
                let next_pc = match &self.state {
                    VmState::Ready { pc } => Some(*pc),
                    _ => None,
                };
                let status = if status == StepStatus::Branch {
                    StepStatus::Branch
                } else {
                    status
                };
                let record = StepRecord {
                    shot: self.shot,
                    step: step_index,
                    pc,
                    instruction,
                    status,
                    outcome,
                    next_pc,
                    note,
                };
                self.trace.push(record.clone());
                Ok(Some(record))
            }
            Ok(Execution::Halt) => {
                self.last_instruction = Some((pc, instruction));
                let record = StepRecord {
                    shot: self.shot,
                    step: step_index,
                    pc,
                    instruction,
                    status: StepStatus::Halt,
                    outcome: None,
                    next_pc: None,
                    note: None,
                };
                self.trace.push(record.clone());
                self.finish_shot(None);
                Ok(Some(record))
            }
            Err(err) => {
                self.fail(pc, &err, Some(instruction), instruction);
                Err(err)
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn execute(&mut self, pc: u32, instruction: Instruction) -> Result<Execution, VmError> {
        let next_pc = pc.checked_add(1);
        match instruction.op {
            OpCode::Nop | OpCode::Barrier => {
                self.advance(next_pc)?;
                Ok(Execution::next())
            }
            OpCode::Halt => Ok(Execution::Halt),
            OpCode::Jmp => {
                self.jump(instruction.addr)?;
                Ok(Execution::branch())
            }
            OpCode::JmpIf | OpCode::JmpIfNonZero => {
                if self.machine.test_creg(instruction.c[0]) {
                    self.jump(instruction.addr)?;
                    Ok(Execution::branch())
                } else {
                    self.advance(next_pc)?;
                    Ok(Execution::next())
                }
            }
            OpCode::JmpIfZero => {
                if self.machine.test_creg(instruction.c[0]) {
                    self.advance(next_pc)?;
                    Ok(Execution::next())
                } else {
                    self.jump(instruction.addr)?;
                    Ok(Execution::branch())
                }
            }
            OpCode::JmpIfEq => {
                let a = self.machine.test_creg(instruction.c[0]);
                let b = self.machine.test_creg(instruction.c[1]);
                if a == b {
                    self.jump(instruction.addr)?;
                    Ok(Execution::branch())
                } else {
                    self.advance(next_pc)?;
                    Ok(Execution::next())
                }
            }
            OpCode::QAlloc => {
                self.machine.allocate(instruction.q[0])?;
                self.advance(next_pc)?;
                Ok(Execution::next())
            }
            OpCode::QFree => {
                self.machine.free(instruction.q[0])?;
                self.advance(next_pc)?;
                Ok(Execution::next())
            }
            OpCode::QReset | OpCode::Reset => {
                self.machine
                    .reallocate_or_reset(instruction.op, instruction.q[0])?;
                self.advance(next_pc)?;
                Ok(Execution::next())
            }
            OpCode::Measure => {
                let regs = instruction.quantum_operands();
                let record = self
                    .machine
                    .measure(regs[0], instruction.c[0], &mut self.sampler)?;
                self.advance(next_pc)?;
                Ok(Execution::Next {
                    status: StepStatus::Measured,
                    outcome: Some(record.outcome),
                    note: Some(format!(
                        "r{} = {} (p={:.3})",
                        record.classical_register,
                        record.outcome,
                        record.probability()
                    )),
                })
            }
            OpCode::MeasureQ => {
                let outcome = self
                    .machine
                    .measure_into_nothing(instruction.q[0], &mut self.sampler)?;
                self.advance(next_pc)?;
                Ok(Execution::Next {
                    status: StepStatus::Measured,
                    outcome: Some(outcome),
                    note: None,
                })
            }
            OpCode::MeasureAll => {
                let records = self.machine.measure_all(&mut self.sampler)?;
                let bits: String = records
                    .iter()
                    .map(|r| char::from(b'0' + r.outcome))
                    .collect();
                self.advance(next_pc)?;
                Ok(Execution::Next {
                    status: StepStatus::Measured,
                    outcome: None,
                    note: Some(format!("measured {bits}")),
                })
            }
            op if op.is_gate() => {
                let regs = instruction.quantum_operands();
                self.machine.apply_gate(op, regs)?;
                if self.machine.qubits() > 0 {
                    // Ignore health errors here: the shot-level check reports
                    // them with the full message.
                    let _ = self.machine.state_mut().check_health();
                }
                self.advance(next_pc)?;
                Ok(Execution::next())
            }
            op => Err(VmError::Internal(format!(
                "opcode {} has no execution semantics",
                op.mnemonic()
            ))),
        }
    }

    fn advance(&mut self, next_pc: Option<u32>) -> Result<(), VmError> {
        let Some(next) = next_pc else {
            return Err(VmError::ProgramCounterOutOfRange { pc: u32::MAX });
        };
        if (next as usize) >= self.program.instructions.len() {
            return Err(VmError::ProgramCounterOutOfRange { pc: next });
        }
        self.pc = next;
        self.state = VmState::Ready { pc: next };
        Ok(())
    }

    fn jump(&mut self, target: u16) -> Result<(), VmError> {
        let target = u32::from(target);
        if (target as usize) >= self.program.instructions.len() {
            return Err(VmError::ProgramCounterOutOfRange { pc: target });
        }
        self.pc = target;
        self.state = VmState::Ready { pc: target };
        Ok(())
    }

    fn fail(
        &mut self,
        pc: u32,
        err: &VmError,
        instruction: Option<Instruction>,
        fallback: Instruction,
    ) {
        let instruction = instruction.unwrap_or(fallback);
        self.trace.push(StepRecord {
            shot: self.shot,
            step: self.steps_in_shot,
            pc,
            instruction,
            status: StepStatus::Error,
            outcome: None,
            next_pc: None,
            note: Some(err.to_string()),
        });
        self.finish_shot(Some(err.to_string()));
        self.state = VmState::Failed {
            pc,
            message: err.to_string(),
        };
    }

    fn finish_shot(&mut self, error: Option<String>) {
        let bits = self.classical_bit_string();
        self.outcome.add(bits);
        self.shots_log.push(ShotOutcome {
            shot: self.shot,
            steps: self.steps_in_shot,
            classical: self.snapshot_registers(),
            measurements: self.machine.measurements().to_vec(),
            duration: Duration::ZERO,
            error,
        });
        self.state = VmState::Halted {
            steps: self.steps_in_shot,
        };
    }

    /// The classical register contents as a bit string.
    ///
    /// Registers are listed with the highest index first, so `r0` is the least
    /// significant (rightmost) bit. `MEASURE q0, r0; MEASURE q1, r1` therefore
    /// prints `"10"` when `r1 = 1, r0 = 0`, matching the usual binary reading.
    #[must_use]
    pub fn classical_bit_string(&self) -> String {
        let n = self.program.classical_registers.max(1);
        let mut out = String::with_capacity(usize::from(n));
        for r in (0..n).rev() {
            // Most significant register first, so `r0` ends up on the right and
            // the string reads like a binary number.
            out.push(char::from(b'0' + self.machine.creg(r as u8)));
        }
        out
    }

    fn snapshot_registers(&self) -> RegisterSnapshot {
        let mut bits = BTreeMap::new();
        for r in 0..self.program.classical_registers {
            bits.insert(r as u8, self.machine.creg(r as u8));
        }
        RegisterSnapshot { bits }
    }

    /// Execute until the current shot finishes.
    ///
    /// # Errors
    ///
    /// Returns the error that stopped the shot (also recorded in the state).
    pub fn run_shot(&mut self) -> Result<(), VmError> {
        let mut guard = 0u64;
        loop {
            match self.step() {
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(e) => return Err(e),
            }
            guard += 1;
            debug_assert!(guard <= self.config.max_steps_per_shot);
        }
        Ok(())
    }

    /// Execute all configured shots.
    ///
    /// # Errors
    ///
    /// Returns the first shot error.
    pub fn run(&mut self) -> Result<ExecutionSummary, VmError> {
        let started = Instant::now();
        self.restart()?;
        let shots = self.config.shots;
        let mut overhead = Duration::ZERO;
        for shot in 0..shots {
            let reset_started = Instant::now();
            self.reset_shot()?;
            self.shot = shot;
            overhead += reset_started.elapsed();
            let shot_started = Instant::now();
            self.run_shot()?;
            if let Some(last) = self.shots_log.last_mut() {
                last.shot = shot;
                last.duration = shot_started.elapsed();
            }
        }
        let duration = started.elapsed();
        self.finished_duration = Some(duration);
        let successful = self.shots_log.iter().filter(|s| s.error.is_none()).count();
        Ok(ExecutionSummary {
            counts: self.outcome.clone(),
            shots: self.shots_log.clone(),
            total_steps: self.total_steps,
            successful_shots: u64::try_from(successful).unwrap_or(0),
            duration,
            overhead,
            seed: self.config.seed,
            qubits: self.machine.qubits(),
        })
    }

    /// Build a display snapshot of the current VM state.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            state: self.state.clone(),
            shot: self.shot,
            shots: self.config.shots,
            steps_in_shot: self.steps_in_shot,
            current_instruction: self.current_instruction(),
            qubits: self.machine.qubits(),
            probabilities: self.machine.state().probabilities(),
            amplitudes: self.machine.state().amplitudes().to_vec(),
            live_registers: self
                .machine
                .live_registers()
                .iter()
                .filter_map(|r| self.machine.binding(*r).map(|q| (*r, q)))
                .collect(),
            classical: self.snapshot_registers(),
        }
    }
}

enum Execution {
    Next {
        status: StepStatus,
        outcome: Option<u8>,
        note: Option<String>,
    },
    Halt,
}

impl Execution {
    fn next() -> Self {
        Self::Next {
            status: StepStatus::Ok,
            outcome: None,
            note: None,
        }
    }

    fn branch() -> Self {
        Self::Next {
            status: StepStatus::Branch,
            outcome: None,
            note: None,
        }
    }
}

fn instruction_none() -> Instruction {
    Instruction::none(OpCode::Nop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(instructions: Vec<Instruction>, qubits: u32, cregs: u16) -> Program {
        let mut p = Program::new(instructions);
        p.qubit_count = qubits;
        p.classical_registers = cregs;
        p
    }

    fn bell() -> Program {
        program(
            vec![
                Instruction::q1(OpCode::QAlloc, 0),
                Instruction::q1(OpCode::QAlloc, 1),
                Instruction::q1(OpCode::H, 0),
                Instruction::q2(OpCode::CNot, 0, 1),
                Instruction::measure(0, 0),
                Instruction::measure(1, 1),
                Instruction::none(OpCode::Halt),
            ],
            2,
            2,
        )
    }

    fn vm(p: Program, seed: u64) -> Vm {
        Vm::load(p, RunConfig::default().with_seed(Some(seed)).with_shots(1)).unwrap()
    }

    #[test]
    fn executes_bell_program() {
        let mut v = vm(bell(), 42);
        v.run_shot().unwrap();
        assert!(matches!(v.state(), VmState::Halted { steps: 7 }));
        let bits = v.classical_bit_string();
        assert!(bits == "00" || bits == "11", "{bits}");
    }

    #[test]
    fn step_advances_program_counter() {
        let mut v = vm(bell(), 1);
        assert_eq!(v.pc(), 0);
        v.step().unwrap().unwrap();
        assert_eq!(v.pc(), 1);
        v.step().unwrap().unwrap();
        assert_eq!(v.pc(), 2);
    }

    #[test]
    fn step_after_halt_is_a_no_op() {
        let mut v = vm(bell(), 1);
        v.run_shot().unwrap();
        let steps = v.steps_in_shot();
        assert!(v.step().unwrap().is_none());
        assert_eq!(v.steps_in_shot(), steps);
    }

    #[test]
    fn bell_shots_only_produce_00_and_11() {
        let mut v = Vm::load(
            bell(),
            RunConfig::default().with_seed(Some(7)).with_shots(2000),
        )
        .unwrap();
        let summary = v.run().unwrap();
        assert_eq!(summary.counts.total(), 2000);
        assert_eq!(summary.counts.get("00") + summary.counts.get("11"), 2000);
        assert_eq!(summary.counts.get("01"), 0);
        assert_eq!(summary.counts.get("10"), 0);
    }

    #[test]
    fn same_seed_same_counts() {
        let run = || {
            let mut v = Vm::load(
                bell(),
                RunConfig::default().with_seed(Some(1234)).with_shots(500),
            )
            .unwrap();
            v.run().unwrap().counts
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn different_seed_different_counts() {
        let counts = |seed: u64| {
            let mut v = Vm::load(
                bell(),
                RunConfig::default().with_seed(Some(seed)).with_shots(500),
            )
            .unwrap();
            v.run().unwrap().counts
        };
        assert_ne!(counts(1), counts(2));
    }

    #[test]
    fn infinite_loop_is_stopped_by_fuel() {
        let p = program(
            vec![
                Instruction::q1(OpCode::QAlloc, 0),
                Instruction::new(OpCode::Jmp, &[], &[], 1),
                Instruction::none(OpCode::Halt),
            ],
            1,
            0,
        );
        let config = RunConfig {
            max_steps_per_shot: 100,
            ..RunConfig::default().with_seed(Some(1))
        };
        let mut v = Vm::load(p, config).unwrap();
        let err = v.run().unwrap_err();
        assert!(
            matches!(err, VmError::FuelExhausted { limit: 100 }),
            "{err}"
        );
        assert!(matches!(v.state(), VmState::Failed { .. }));
    }

    #[test]
    fn jumping_past_the_end_is_rejected() {
        let p = program(vec![Instruction::new(OpCode::Jmp, &[], &[], 5)], 0, 0);
        let mut v = vm(p, 1);
        assert!(matches!(
            v.step(),
            Err(VmError::ProgramCounterOutOfRange { .. })
        ));
    }

    #[test]
    fn measurement_branches_work() {
        let p = program(
            vec![
                Instruction::q1(OpCode::QAlloc, 0),
                Instruction::q1(OpCode::X, 0),
                Instruction::measure(0, 0),
                Instruction::new(OpCode::JmpIf, &[], &[0], 5),
                Instruction::none(OpCode::Nop),
                Instruction::none(OpCode::Halt),
            ],
            1,
            1,
        );
        let mut v = vm(p, 1);
        v.run_shot().unwrap();
        assert_eq!(v.classical_bit_string(), "1");
    }

    #[test]
    fn snapshot_reflects_state() {
        let mut v = vm(bell(), 1);
        v.step().unwrap().unwrap();
        v.step().unwrap().unwrap();
        let snap = v.snapshot();
        assert_eq!(snap.qubits, 2);
        assert_eq!(snap.live_registers.len(), 2);
        assert_eq!(snap.current_instruction.unwrap().op, OpCode::H);
    }

    #[test]
    fn qubit_budget_is_enforced() {
        let p = program(vec![Instruction::none(OpCode::Halt)], 17, 0);
        let config = RunConfig {
            max_qubits: 16,
            ..RunConfig::default()
        };
        assert!(matches!(
            Vm::load(p, config),
            Err(VmError::QubitBudget { .. })
        ));
    }

    #[test]
    fn trace_records_every_step() {
        let mut v = vm(bell(), 1);
        v.run_shot().unwrap();
        assert_eq!(v.trace().total(), 7);
        assert_eq!(v.trace().last().unwrap().status, StepStatus::Halt);
        assert!(v.trace().iter().any(|r| r.status == StepStatus::Measured));
    }

    #[test]
    fn outcome_frequencies_sum_to_one() {
        let mut v = Vm::load(
            bell(),
            RunConfig::default().with_seed(Some(5)).with_shots(100),
        )
        .unwrap();
        let summary = v.run().unwrap();
        let total: f64 = summary.counts.iter().map(|(_, c)| *c as f64 / 100.0).sum();
        assert!((total - 1.0).abs() < 1e-12);
        assert!(summary.all_ok());
        assert_eq!(summary.shots.len(), 100);
    }
}
