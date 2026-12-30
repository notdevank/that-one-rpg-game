//! Deterministic hashing, hashed flat clusters and cheap periodic waves.
//!
//! Everything the painter needs is a pure function of `(seed, world x, world y)`.
//! No RNG state, no external crates: SplitMix64's finalizer and integer hashing are
//! re-implemented here so the beds never drift between runs, platforms or chunks.

/// SplitMix64's finalizer: a bijective 64-bit avalanche mixer.
#[inline]
pub(crate) fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Hash a seed with a 2D integer coordinate. Negative coordinates are two's-complement
/// reinterpreted, so they are as well distributed as positive ones.
///
/// One SplitMix finalizer over the XOR of two odd-multiplier coordinate terms: the same
/// avalanche quality as a two-round mix at roughly half the cost, which matters because the
/// painter hashes every stone and detail cell on the per-pixel path.
#[inline]
pub(crate) fn hash2(seed: u64, x: i32, y: i32) -> u64 {
    let h = seed
        ^ (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F).rotate_left(31);
    mix64(h)
}

/// Top 24 bits of a hash as a float in `[0, 1)`.
#[inline]
pub(crate) fn unit(h: u64) -> f32 {
    (h >> 40) as f32 * (1.0 / 16_777_216.0)
}

/// Eight bits of a hash starting at `shift`, as a float in `[0, 1)`.
#[inline]
pub(crate) fn octet(h: u64, shift: u32) -> f32 {
    (((h >> shift) & 0xFF) as f32) * (1.0 / 256.0)
}

/// Uniform float in `[0, 1)` from a seed and a 2D cell.
#[inline]
pub(crate) fn hash01(seed: u64, x: i32, y: i32) -> f32 {
    unit(hash2(seed, x, y))
}

/// Fast floor for world-scale floats: truncate-toward-zero, then step down when the
/// truncation rounded up. Avoids the libm `floorf` call (default x86-64 has no SSE4.1
/// roundss), which otherwise dominates the per-pixel budget.
#[inline]
pub(crate) fn ifloor(t: f32) -> i32 {
    let i = t as i32;
    if (i as f32) > t { i - 1 } else { i }
}

/// Smooth periodic wave in `[-1, 1]` with period 1.
///
/// A cubic triangle with zero slope at both extremes; a cheap, stateless stand-in for
/// `sin` whose thresholds still produce clean, flat bands with hard stepped edges.
#[inline]
pub(crate) fn wave(t: f32) -> f32 {
    let u = 2.0 * (t - ifloor(t) as f32) - 1.0;
    u * (1.5 - 0.5 * u * u)
}

/// World-anchored flat cluster noise in `[0, 1)`.
///
/// Each cluster is a small brick-offset rectangle (`cw` × `ch` px) that holds one hashed
/// value: clusters of colour, never salt-and-pepper static. Odd rows shift by half a cell
/// so the pattern does not read as a rectangular grid.
#[inline]
pub(crate) fn cluster(seed: u64, salt: u64, x: f32, y: f32, cw: f32, ch: f32) -> f32 {
    let row = ifloor(y * (1.0 / ch));
    let off = if row & 1 == 0 { 0.0 } else { 0.5 };
    let col = ifloor(x * (1.0 / cw) + off);
    hash01(seed ^ salt, col, row)
}
