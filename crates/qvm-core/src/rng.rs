//! Seeded randomness for measurement sampling.
//!
//! The sampler wraps a [`ChaCha20Rng`], which is a deterministic, portable
//! stream cipher PRNG: the same seed gives the same measurement outcomes on
//! every platform and every run. That property is what makes `--seed`
//! reproducible.

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha20Rng;

/// A deterministic source of measurement randomness.
#[derive(Debug, Clone)]
pub struct Sampler {
    rng: ChaCha20Rng,
    seed: u64,
}

impl Sampler {
    /// Create a sampler from an explicit seed (fully deterministic).
    #[must_use]
    pub fn seeded(seed: u64) -> Self {
        Self {
            rng: ChaCha20Rng::seed_from_u64(seed),
            seed,
        }
    }

    /// Create a sampler from OS entropy; the chosen seed is remembered so the
    /// run can be reproduced by passing it to `--seed`.
    #[must_use]
    pub fn from_entropy() -> Self {
        let seed = entropy_seed();
        Self::seeded(seed)
    }

    /// The seed used by this sampler.
    #[must_use]
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Uniform `f64` in `[0, 1)`.
    pub fn next_unit(&mut self) -> f64 {
        self.rng.random::<f64>()
    }

    /// Sample an index from a cumulative-probability table.
    ///
    /// `cumulative` must be non-decreasing, end at `1.0` (within rounding) and
    /// be non-empty. Returns the first index `i` such that
    /// `cumulative[i] > r`, where `r` is uniform in `[0, 1)`.
    ///
    /// The final entry is treated as `+∞` so floating-point rounding can never
    /// produce an out-of-range index.
    pub fn sample_cumulative(&mut self, cumulative: &[f64]) -> usize {
        let r = self.next_unit();
        let len = cumulative.len();
        if len == 0 {
            return 0;
        }
        let mut lo = 0usize;
        let mut hi = len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if cumulative[mid] > r {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        lo.min(len - 1)
    }

    /// Split off an independent sampler for a child shot sequence.
    #[must_use]
    pub fn fork(&self, index: u64) -> Self {
        let mixed = self.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ index.rotate_left(17);
        let bits = splitmix64(mixed);
        Self::seeded(bits)
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn entropy_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let addr = &raw const nanos as u64;
    splitmix64(nanos ^ addr.rotate_left(32) ^ u64::from(std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = Sampler::seeded(42);
        let mut b = Sampler::seeded(42);
        for _ in 0..100 {
            assert_eq!(a.next_unit(), b.next_unit());
        }
    }

    #[test]
    fn different_seeds_differ() {
        let mut a = Sampler::seeded(1);
        let mut b = Sampler::seeded(2);
        let xa: Vec<f64> = (0..8).map(|_| a.next_unit()).collect();
        let xb: Vec<f64> = (0..8).map(|_| b.next_unit()).collect();
        assert_ne!(xa, xb);
    }

    #[test]
    fn cumulative_sampling_is_in_range_and_distributed() {
        let cumulative = [0.25, 0.75, 1.0];
        let mut s = Sampler::seeded(7);
        let mut counts = [0usize; 3];
        for _ in 0..100_000 {
            let i = s.sample_cumulative(&cumulative);
            assert!(i < 3);
            counts[i] += 1;
        }
        assert!((counts[0] as f64 / 100_000.0 - 0.25).abs() < 0.01);
        assert!((counts[1] as f64 / 100_000.0 - 0.50).abs() < 0.01);
        assert!((counts[2] as f64 / 100_000.0 - 0.25).abs() < 0.01);
    }

    #[test]
    fn unit_interval_is_half_open() {
        let mut s = Sampler::seeded(99);
        for _ in 0..10_000 {
            let v = s.next_unit();
            assert!((0.0..1.0).contains(&v));
        }
    }

    #[test]
    fn forks_are_independent() {
        let parent = Sampler::seeded(5);
        let mut a = parent.fork(0);
        let mut b = parent.fork(1);
        assert_ne!(
            (0..8).map(|_| a.next_unit()).collect::<Vec<_>>(),
            (0..8).map(|_| b.next_unit()).collect::<Vec<_>>()
        );
    }
}
