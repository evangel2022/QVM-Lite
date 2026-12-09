//! Run-time configuration and resource limits.
//!
//! Everything a caller can tune about an execution lives here. Defaults are
//! chosen so that an accidental `qvm run` of an adversarial program cannot
//! exhaust memory or spin forever.

use qvm_isa::MAX_QUBITS;

/// Default maximum number of shots for a single `qvm run`.
pub const DEFAULT_MAX_SHOTS: u64 = 1_000_000;
/// Default maximum number of executed instructions per shot ("fuel").
pub const DEFAULT_MAX_STEPS_PER_SHOT: u64 = 1_000_000;
/// Default maximum state-vector memory budget, in bytes (256 MiB).
pub const DEFAULT_MAX_MEMORY_BYTES: u64 = 256 << 20;
/// Default number of trace records kept in memory.
pub const DEFAULT_TRACE_CAPACITY: usize = 16_384;
/// Absolute ceiling on the number of qubits, independent of configuration.
pub const ABSOLUTE_MAX_QUBITS: u16 = MAX_QUBITS;

/// Configuration of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunConfig {
    /// Number of shots to execute.
    pub shots: u64,
    /// PRNG seed. `None` means "derive from the OS entropy source once".
    pub seed: Option<u64>,
    /// Maximum number of instructions a single shot may execute.
    pub max_steps_per_shot: u64,
    /// Maximum bytes the state vector may occupy.
    pub max_memory_bytes: u64,
    /// Maximum number of trace records retained.
    pub trace_capacity: usize,
    /// Stop after this many instructions across *all* shots (0 = unlimited).
    pub max_total_steps: u64,
    /// Maximum qubits allowed for this run (capped by the architecture).
    pub max_qubits: u16,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            shots: 1,
            seed: None,
            max_steps_per_shot: DEFAULT_MAX_STEPS_PER_SHOT,
            max_memory_bytes: DEFAULT_MAX_MEMORY_BYTES,
            trace_capacity: DEFAULT_TRACE_CAPACITY,
            max_total_steps: 0,
            max_qubits: ABSOLUTE_MAX_QUBITS,
        }
    }
}

impl RunConfig {
    /// A configuration for `shots` independent runs with an explicit seed.
    #[must_use]
    pub fn with_seed(mut self, seed: Option<u64>) -> Self {
        self.seed = seed;
        self
    }

    /// Set the shot count.
    #[must_use]
    pub fn with_shots(mut self, shots: u64) -> Self {
        self.shots = shots;
        self
    }

    /// Effective qubit limit (never above the architecture limit).
    #[must_use]
    pub fn effective_max_qubits(&self) -> u16 {
        self.max_qubits.min(ABSOLUTE_MAX_QUBITS)
    }

    /// Bytes required to hold a state vector of `qubits` qubits.
    #[must_use]
    pub fn state_bytes(qubits: u16) -> u64 {
        1u64.checked_shl(u32::from(qubits))
            .unwrap_or(u64::MAX)
            .saturating_mul(16) // 2 × f64 per amplitude
    }

    /// Validate the configuration.
    ///
    /// # Errors
    ///
    /// Returns a human-readable reason when a field is nonsensical.
    pub fn validate(&self) -> Result<(), String> {
        if self.shots == 0 {
            return Err("shot count must be at least 1".to_string());
        }
        if self.shots > DEFAULT_MAX_SHOTS {
            return Err(format!(
                "shot count {} exceeds the limit of {DEFAULT_MAX_SHOTS}",
                self.shots
            ));
        }
        if self.max_qubits > ABSOLUTE_MAX_QUBITS {
            return Err(format!(
                "max_qubits {} exceeds the architecture limit of {ABSOLUTE_MAX_QUBITS}",
                self.max_qubits
            ));
        }
        if self.max_steps_per_shot == 0 {
            return Err("max_steps_per_shot must be greater than zero".to_string());
        }
        if self.max_memory_bytes < Self::state_bytes(1) {
            return Err("max_memory_bytes is too small for a single qubit".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_sizes() {
        assert_eq!(RunConfig::state_bytes(1), 32);
        assert_eq!(RunConfig::state_bytes(10), 16 * 1024);
        assert_eq!(RunConfig::state_bytes(16), 16 * 65536);
    }

    #[test]
    fn defaults_are_valid() {
        assert!(RunConfig::default().validate().is_ok());
    }

    #[test]
    fn invalid_configs_are_rejected() {
        assert!(RunConfig::default().with_shots(0).validate().is_err());
        assert!(RunConfig {
            max_qubits: 17,
            ..RunConfig::default()
        }
        .validate()
        .is_err());
        assert!(RunConfig {
            max_steps_per_shot: 0,
            ..RunConfig::default()
        }
        .validate()
        .is_err());
        assert!(RunConfig {
            max_memory_bytes: 4,
            ..RunConfig::default()
        }
        .validate()
        .is_err());
    }

    #[test]
    fn memory_budget_is_enforced() {
        assert!(RunConfig::default().max_memory_bytes >= RunConfig::state_bytes(16));
    }
}
