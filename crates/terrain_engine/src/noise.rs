//! Hand-rolled 2D gradient noise, 1D value noise and fractal sums.
//!
//! No external noise crate is used. The functions are pure: the same `(seed, x, y)`
//! always yields the same value, so every field built on top of them is the same.

use crate::hash::hash2;

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Dot product against one of eight unit-length lattice gradients.
#[inline]
fn grad_dot(h: u64, x: f32, y: f32) -> f32 {
    const D: f32 = 0.707_106_78;
    match h & 7 {
        0 => x,
        1 => (x + y) * D,
        2 => y,
        3 => (y - x) * D,
        4 => -x,
        5 => -(x + y) * D,
        6 => -y,
        _ => (x - y) * D,
    }
}

/// 2D gradient (Perlin-style) noise with quintic interpolation, in about `[-1, 1]`
/// (clamped). Never sample at integer lattice coordinates without an offset:
/// gradient noise is exactly zero on lattice points.
#[inline]
pub fn perlin2(seed: u64, x: f32, y: f32) -> f32 {
    let xf = x.floor();
    let yf = y.floor();
    let xi = xf as i32;
    let yi = yf as i32;
    let fx = x - xf;
    let fy = y - yf;
    let u = fade(fx);
    let v = fade(fy);

    let n00 = grad_dot(hash2(seed, xi, yi), fx, fy);
    let n10 = grad_dot(hash2(seed, xi.wrapping_add(1), yi), fx - 1.0, fy);
    let n01 = grad_dot(hash2(seed, xi, yi.wrapping_add(1)), fx, fy - 1.0);
    let n11 = grad_dot(hash2(seed, xi.wrapping_add(1), yi.wrapping_add(1)), fx - 1.0, fy - 1.0);

    let a = lerp(n00, n10, u);
    let b = lerp(n01, n11, u);
    (lerp(a, b, v) * 1.45).clamp(-1.0, 1.0)
}

/// 1D smooth value noise in `[-1, 1]`, used for strata wobble, lips and stair texture.
#[inline]
pub fn value1(seed: u64, x: f32) -> f32 {
    let xf = x.floor();
    let xi = xf as i32;
    let f = x - xf;
    let u = fade(f);
    let a = (hash2(seed, xi, 0) >> 40) as f32 * (1.0 / 8_388_608.0) - 1.0;
    let b = (hash2(seed, xi.wrapping_add(1), 0) >> 40) as f32 * (1.0 / 8_388_608.0) - 1.0;
    lerp(a, b, u)
}

/// Fractal sum of gradient noise, normalised back into `[-1, 1]`.
///
/// Every octave gets its own derived seed and a coordinate offset, so octaves are
/// independent and adding an octave cannot shift the low-frequency structure.
pub fn fbm(seed: u64, x: f32, y: f32, octaves: u32, gain: f32) -> f32 {
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut amp = 1.0;
    let mut px = x;
    let mut py = y;
    for o in 0..octaves {
        let s = seed.wrapping_add((o as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        sum += amp * perlin2(s, px, py);
        norm += amp;
        px = px * 2.0 + 17.31;
        py = py * 2.0 - 9.17;
        amp *= gain;
    }
    sum / norm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perlin_is_deterministic_and_bounded() {
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for i in -100..100 {
            for j in -100..100 {
                let x = i as f32 * 0.137 + 0.31;
                let y = j as f32 * 0.113 - 0.77;
                let v = perlin2(7, x, y);
                assert_eq!(v, perlin2(7, x, y));
                assert!((-1.0..=1.0).contains(&v));
                min = min.min(v);
                max = max.max(v);
            }
        }
        // A healthy noise function does not sit near zero everywhere.
        assert!(min < -0.55, "min {min}");
        assert!(max > 0.55, "max {max}");
    }

    #[test]
    fn perlin_differs_between_seeds() {
        let mut different = 0;
        for i in 0..64 {
            let x = i as f32 * 0.37 + 0.11;
            let y = i as f32 * 0.23 - 0.41;
            if (perlin2(1, x, y) - perlin2(2, x, y)).abs() > 1e-6 {
                different += 1;
            }
        }
        assert!(different > 55);
    }

    #[test]
    fn fbm_is_bounded_and_deterministic() {
        for i in 0..200 {
            let x = i as f32 * 0.071 + 0.13;
            let y = i as f32 * 0.053 - 0.29;
            let v = fbm(99, x, y, 4, 0.5);
            assert_eq!(v, fbm(99, x, y, 4, 0.5));
            assert!((-1.0..=1.0).contains(&v));
        }
    }

    #[test]
    fn value1_is_deterministic_and_bounded() {
        for i in 0..200 {
            let x = i as f32 * 0.19 - 4.0;
            let v = value1(5, x);
            assert_eq!(v, value1(5, x));
            assert!((-1.0..=1.0).contains(&v));
        }
    }
}
