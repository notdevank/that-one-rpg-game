//! Deterministic hashing and PRNG primitives (own SplitMix64 + integer hashing).
//!
//! Everything the smooth-terrain engine generates is a pure function of
//! `(seed, world coordinate)`. Outputs of [`SplitMix64`], [`hash2`] and [`hash01`] are
//! pinned by tests so refactors cannot silently change every world.

/// SplitMix64 PRNG: used only to derive independent per-field seeds from the world seed.
#[derive(Clone, Debug)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix64(self.state)
    }

    /// Uniform float in `[0, 1)` with 24 bits of precision.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 * (1.0 / 16_777_216.0)
    }

    /// Uniform integer in `[0, n)` without modulo bias.
    pub fn below(&mut self, n: u64) -> u64 {
        debug_assert!(n > 0);
        let zone = u64::MAX - (u64::MAX % n);
        loop {
            let x = self.next_u64();
            if x < zone {
                return x % n;
            }
        }
    }
}

/// SplitMix64's finalizer: a bijective 64-bit avalanche mixer.
#[inline]
pub fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Hash a seed with a 2D integer coordinate (negatives are two's-complement reinterpreted).
#[inline]
pub fn hash2(seed: u64, x: i32, y: i32) -> u64 {
    let mut h = seed ^ 0xA076_1D64_78BD_642F;
    h ^= (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h = mix64(h);
    h ^= (y as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    mix64(h)
}

/// Hash a seed with a 3D integer coordinate.
#[inline]
pub fn hash3(seed: u64, x: i32, y: i32, z: i32) -> u64 {
    let h = hash2(seed, x, y);
    mix64(h ^ (z as i64 as u64).wrapping_mul(0x1656_67B1_9E37_79F9))
}

/// Uniform float in `[0, 1)` from a 2D integer coordinate.
#[inline]
pub fn hash01(seed: u64, x: i32, y: i32) -> f32 {
    (hash2(seed, x, y) >> 40) as f32 * (1.0 / 16_777_216.0)
}

/// Uniform float in `[0, 1)` from a 3D integer coordinate.
#[inline]
pub fn hash01_3(seed: u64, x: i32, y: i32, z: i32) -> f32 {
    (hash3(seed, x, y, z) >> 40) as f32 * (1.0 / 16_777_216.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix64_outputs_are_pinned() {
        let mut rng = SplitMix64::new(0);
        assert_eq!(
            [rng.next_u64(), rng.next_u64(), rng.next_u64()],
            [0xE220_A839_7B1D_CDAF, 0x6E78_9E6A_A1B9_65F4, 0x06C4_5D18_8009_454F]
        );
    }

    #[test]
    fn splitmix64_float_and_below_are_bounded() {
        let mut rng = SplitMix64::new(0xDEAD_BEEF);
        for _ in 0..1000 {
            let f = rng.next_f32();
            assert!((0.0..1.0).contains(&f));
            assert!(rng.below(7) < 7);
        }
    }

    #[test]
    fn hash2_outputs_are_pinned() {
        assert_eq!(hash2(0, 0, 0), 0x33D6_527B_E0E9_30EF);
        assert_eq!(hash2(7, 1, -1), 0x6929_9C70_29A5_4148);
        assert_eq!(hash2(42, -3, 5), 0x9972_1DD7_1D11_30B5);
    }

    #[test]
    fn hash2_negative_and_positive_coords_both_vary() {
        let a: Vec<u64> = (-3..=3).map(|x| hash2(9, x, -x)).collect();
        let unique: std::collections::HashSet<_> = a.iter().copied().collect();
        assert_eq!(unique.len(), a.len());
        assert!(a.iter().all(|&h| h != 0));
    }

    #[test]
    fn hash01_is_uniform_and_deterministic() {
        let mut sum = 0.0f64;
        let n = 20_000;
        for i in 0..n {
            let x = (i % 200) - 100;
            let y = (i / 200) - 50;
            let a = hash01(123, x, y);
            assert_eq!(a, hash01(123, x, y));
            assert!((0.0..1.0).contains(&a));
            sum += a as f64;
        }
        let mean = sum / n as f64;
        assert!((mean - 0.5).abs() < 0.02, "mean {mean}");
    }
}
