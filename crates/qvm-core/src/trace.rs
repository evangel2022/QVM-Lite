//! Execution tracing: a bounded record of executed instructions.
//!
//! The trace is what the TUI's "Execution Trace" panel shows and what
//! `qvm run --trace` prints. It is a bounded ring buffer: recording never grows
//! without limit, so a long-running or looping program cannot exhaust memory.

use std::collections::VecDeque;
use std::fmt::Write as _;

use qvm_isa::Instruction;

use crate::config::DEFAULT_TRACE_CAPACITY;

/// Outcome of one executed instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    /// The instruction executed normally.
    Ok,
    /// The instruction caused a branch (the next PC is not `pc + 1`).
    Branch,
    /// The instruction measured a qubit (outcome in the record).
    Measured,
    /// The instruction halted the shot.
    Halt,
    /// The instruction failed; the shot was aborted.
    Error,
}

impl StepStatus {
    /// Short marker used in trace listings.
    #[must_use]
    pub const fn marker(self) -> &'static str {
        match self {
            // ASCII-only markers: the trace panel is rendered into a terminal
            // where ambiguous-width glyphs (arrows, geometric shapes) are
            // advanced by one cell more than Ratatui assumes, which corrupts
            // subsequent redraws. See `qvm-tui`'s V0.1.0 acceptance notes.
            Self::Ok => ".",
            Self::Branch => ">",
            Self::Measured => "M",
            Self::Halt => "#",
            Self::Error => "!",
        }
    }

    /// Lower-case name for machine-readable output.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Branch => "branch",
            Self::Measured => "measured",
            Self::Halt => "halt",
            Self::Error => "error",
        }
    }
}

/// One executed instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRecord {
    /// Shot index (0-based).
    pub shot: u64,
    /// Step number within the shot (0-based).
    pub step: u64,
    /// Program counter of the instruction.
    pub pc: u32,
    /// The instruction that executed.
    pub instruction: Instruction,
    /// What happened.
    pub status: StepStatus,
    /// Measurement outcome when `status == Measured`.
    pub outcome: Option<u8>,
    /// Program counter after execution (`None` when the shot halted or failed).
    pub next_pc: Option<u32>,
    /// Human readable note (error message, branch detail, ...).
    pub note: Option<String>,
}

impl StepRecord {
    /// Render the record as one line: `#12 @03  MEASURE q0, r0  -> 0`.
    #[must_use]
    pub fn render(&self) -> String {
        let mut s = format!(
            "#{:<6} @{:<4} {:<24} {}",
            self.step,
            self.pc,
            self.instruction.to_string(),
            self.status.marker()
        );
        if let Some(o) = self.outcome {
            let _ = write!(s, " -> {o}");
        }
        if let Some(next) = self.next_pc {
            if self.status == StepStatus::Branch {
                let _ = write!(s, " -> pc {next}");
            }
        }
        if let Some(note) = &self.note {
            s.push_str(" (");
            s.push_str(note);
            s.push(')');
        }
        s
    }
}

/// A bounded trace of executed instructions.
#[derive(Debug, Clone)]
pub struct Trace {
    capacity: usize,
    steps: VecDeque<StepRecord>,
    /// Number of steps recorded in total (including evicted ones).
    total: u64,
    /// Number of records dropped because of the capacity limit.
    dropped: u64,
}

impl Default for Trace {
    fn default() -> Self {
        Self::new(DEFAULT_TRACE_CAPACITY)
    }
}

impl Trace {
    /// Create a trace that keeps at most `capacity` records (minimum 1).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            capacity,
            steps: VecDeque::with_capacity(capacity.min(1024)),
            total: 0,
            dropped: 0,
        }
    }

    /// Append a record.
    pub fn push(&mut self, record: StepRecord) {
        self.total += 1;
        if self.steps.len() == self.capacity {
            self.steps.pop_front();
            self.dropped += 1;
        }
        self.steps.push_back(record);
    }

    /// Records currently retained, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &StepRecord> {
        self.steps.iter()
    }

    /// Records currently retained.
    #[must_use]
    pub fn records(&self) -> Vec<StepRecord> {
        self.steps.iter().cloned().collect()
    }

    /// Number of retained records.
    #[must_use]
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// `true` when no record is retained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Total number of records ever pushed.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Number of records evicted by the capacity limit.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Capacity.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Clear all records and counters.
    pub fn clear(&mut self) {
        self.steps.clear();
        self.total = 0;
        self.dropped = 0;
    }

    /// The most recent record.
    #[must_use]
    pub fn last(&self) -> Option<&StepRecord> {
        self.steps.back()
    }

    /// The last `n` records.
    #[must_use]
    pub fn tail(&self, n: usize) -> Vec<&StepRecord> {
        let skip = self.steps.len().saturating_sub(n);
        self.steps.iter().skip(skip).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qvm_isa::OpCode;

    fn rec(step: u64) -> StepRecord {
        StepRecord {
            shot: 0,
            step,
            pc: step as u32,
            instruction: Instruction::none(OpCode::Nop),
            status: StepStatus::Ok,
            outcome: None,
            next_pc: Some(step as u32 + 1),
            note: None,
        }
    }

    #[test]
    fn bounded_ring_behaviour() {
        let mut t = Trace::new(3);
        for i in 0..5 {
            t.push(rec(i));
        }
        assert_eq!(t.len(), 3);
        assert_eq!(t.total(), 5);
        assert_eq!(t.dropped(), 2);
        let steps: Vec<u64> = t.iter().map(|r| r.step).collect();
        assert_eq!(steps, vec![2, 3, 4]);
        assert_eq!(t.last().unwrap().step, 4);
    }

    #[test]
    fn zero_capacity_is_clamped() {
        let mut t = Trace::new(0);
        t.push(rec(0));
        t.push(rec(1));
        assert_eq!(t.len(), 1);
    }

    #[test]
    fn rendering() {
        let mut r = rec(7);
        r.instruction = Instruction::measure(0, 0);
        r.status = StepStatus::Measured;
        r.outcome = Some(1);
        let s = r.render();
        assert!(s.contains("MEASURE q0, r0"), "{s}");
        assert!(s.contains('1'), "{s}");
    }

    #[test]
    fn clear_resets_counters() {
        let mut t = Trace::new(2);
        t.push(rec(0));
        t.clear();
        assert_eq!(t.total(), 0);
        assert!(t.is_empty());
    }

    #[test]
    fn tail_returns_suffix() {
        let mut t = Trace::new(10);
        for i in 0..6 {
            t.push(rec(i));
        }
        let tail: Vec<u64> = t.tail(2).iter().map(|r| r.step).collect();
        assert_eq!(tail, vec![4, 5]);
    }
}
