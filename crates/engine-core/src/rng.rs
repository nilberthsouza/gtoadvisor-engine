//! Deterministic, seedable RNG: xoshiro256** seeded through SplitMix64.
//!
//! The algorithm is part of the engine's reproducibility promise (same request, version and seed
//! give the same result). Changing it is a breaking change: bump [`RNG_ALGORITHM`].
//!
//! Each component draws from its own named stream ([`EngineRng::stream`]) so adding a component
//! never shifts the numbers another one sees.

/// Identifier recorded with results so a changed algorithm is detectable.
pub const RNG_ALGORITHM: &str = "xoshiro256starstar+splitmix64/1";

/// SplitMix64, used only to expand a seed.
#[derive(Debug, Clone)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Start from `seed`.
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Next 64-bit output.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// FNV-1a 64-bit hash, used to turn stream names into numbers.
fn fnv1a(name: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The engine's random number generator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineRng {
    s: [u64; 4],
}

impl EngineRng {
    /// Build from a seed. Any seed is valid, including 0.
    pub fn new(seed: u64) -> Self {
        let mut sm = SplitMix64::new(seed);
        Self {
            s: [sm.next_u64(), sm.next_u64(), sm.next_u64(), sm.next_u64()],
        }
    }

    /// Independent stream for `name`, derived from the request seed.
    pub fn stream(seed: u64, name: &str) -> Self {
        let mut sm = SplitMix64::new(seed);
        Self::new(sm.next_u64() ^ fnv1a(name))
    }

    /// Next 64-bit output.
    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Uniform float in `[0, 1)` with 53 bits of precision.
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Unbiased uniform integer in `[0, n)`. Returns 0 when `n` is 0 (an empty range has no
    /// valid value; callers must not rely on it).
    pub fn below(&mut self, n: u64) -> u64 {
        if n <= 1 {
            return 0;
        }
        let limit = u64::MAX - (u64::MAX % n);
        loop {
            let x = self.next_u64();
            if x < limit {
                return x % n;
            }
        }
    }

    /// In-place Fisher-Yates shuffle.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        let mut i = items.len();
        while i > 1 {
            let j = self.below(i as u64) as usize;
            i -= 1;
            items.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix_matches_reference_vector() {
        // Published reference output for seed 0.
        let mut sm = SplitMix64::new(0);
        assert_eq!(sm.next_u64(), 0xE220_A839_7B1D_CDAF);
    }

    #[test]
    fn same_seed_same_sequence() {
        let mut a = EngineRng::new(42);
        let mut b = EngineRng::new(42);
        for _ in 0..1000 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn different_seeds_differ() {
        let mut a = EngineRng::new(1);
        let mut b = EngineRng::new(2);
        let same = (0..64).filter(|_| a.next_u64() == b.next_u64()).count();
        assert_eq!(same, 0);
    }

    #[test]
    fn seed_zero_is_usable() {
        let mut r = EngineRng::new(0);
        let v: Vec<u64> = (0..8).map(|_| r.next_u64()).collect();
        assert!(v.iter().any(|&x| x != 0));
    }

    #[test]
    fn clone_continues_identically() {
        let mut a = EngineRng::new(7);
        for _ in 0..10 {
            a.next_u64();
        }
        let mut b = a.clone();
        assert_eq!(a.next_u64(), b.next_u64());
    }

    #[test]
    fn streams_are_stable_and_independent() {
        let mut s1 = EngineRng::stream(42, "equity");
        let mut s1b = EngineRng::stream(42, "equity");
        let mut s2 = EngineRng::stream(42, "solver");
        let mut s3 = EngineRng::stream(43, "equity");
        let a = s1.next_u64();
        assert_eq!(a, s1b.next_u64());
        assert_ne!(a, s2.next_u64());
        assert_ne!(a, s3.next_u64());
    }

    #[test]
    fn f64_in_unit_interval() {
        let mut r = EngineRng::new(5);
        for _ in 0..10_000 {
            let x = r.next_f64();
            assert!((0.0..1.0).contains(&x));
        }
    }

    #[test]
    fn below_stays_in_range_and_covers_it() {
        let mut r = EngineRng::new(9);
        let mut seen = [false; 7];
        for _ in 0..1000 {
            let v = r.below(7);
            assert!(v < 7);
            seen[v as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
        assert_eq!(r.below(0), 0);
        assert_eq!(r.below(1), 0);
    }

    #[test]
    fn below_is_roughly_uniform() {
        let mut r = EngineRng::new(11);
        let mut counts = [0u32; 10];
        let n = 100_000;
        for _ in 0..n {
            counts[r.below(10) as usize] += 1;
        }
        for c in counts {
            // Expected 10_000; allow about 5 standard deviations (sd ~ 95).
            assert!((9_500..=10_500).contains(&c), "bucket count {c}");
        }
    }

    #[test]
    fn shuffle_is_a_permutation_and_deterministic() {
        let original: Vec<u32> = (0..52).collect();
        let mut a = original.clone();
        let mut b = original.clone();
        EngineRng::new(3).shuffle(&mut a);
        EngineRng::new(3).shuffle(&mut b);
        assert_eq!(a, b);
        assert_ne!(a, original);
        let mut sorted = a.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, original);
    }
}
