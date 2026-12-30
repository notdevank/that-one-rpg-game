//! Hand-rolled 2D gradient noise with analytic derivatives, anisotropic fBm sums and
//! 1D value noise. Pure functions of `(seed, coordinates)`.

use crate::hash::hash2;

/// 16 evenly spaced unit gradients.
const GRAD: [(f32, f32); 16] = [
    (1.0, 0.0),
    (0.923_879_5, 0.382_683_43),
    (0.707_106_77, 0.707_106_77),
    (0.382_683_43, 0.923_879_5),
    (0.0, 1.0),
    (-0.382_683_43, 0.923_879_5),
    (-0.707_106_77, 0.707_106_77),
    (-0.923_879_5, 0.382_683_43),
    (-1.0, 0.0),
    (-0.923_879_5, -0.382_683_43),
    (-0.707_106_77, -0.707_106_77),
    (-0.382_683_43, -0.923_879_5),
    (0.0, -1.0),
    (0.382_683_43, -0.923_879_5),
    (0.707_106_77, -0.707_106_77),
    (0.923_879_5, -0.382_683_43),
];

/// Output scale so the noise spans roughly `[-1, 1]` (unit gradients with quintic fade
/// peak near 0.7).
const SCALE: f32 = 1.5;

#[inline]
fn grad(h: u64) -> (f32, f32) {
    GRAD[(h as usize) & 15]
}

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn fade_d(t: f32) -> f32 {
    30.0 * t * t * (1.0 - t) * (1.0 - t)
}

/// 2D gradient noise: value in about `[-1, 1]`.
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

    let (gx0, gy0) = grad(hash2(seed, xi, yi));
    let (gx1, gy1) = grad(hash2(seed, xi.wrapping_add(1), yi));
    let (gx2, gy2) = grad(hash2(seed, xi, yi.wrapping_add(1)));
    let (gx3, gy3) = grad(hash2(seed, xi.wrapping_add(1), yi.wrapping_add(1)));

    let n00 = gx0 * fx + gy0 * fy;
    let n10 = gx1 * (fx - 1.0) + gy1 * fy;
    let n01 = gx2 * fx + gy2 * (fy - 1.0);
    let n11 = gx3 * (fx - 1.0) + gy3 * (fy - 1.0);

    let a = n00 + (n10 - n00) * u;
    let b = n01 + (n11 - n01) * u;
    (a + (b - a) * v) * SCALE
}

/// 2D gradient noise with analytic gradient: `(value, d/dx, d/dy)`.
#[inline]
pub fn perlin2_d(seed: u64, x: f32, y: f32) -> (f32, f32, f32) {
    let xf = x.floor();
    let yf = y.floor();
    let xi = xf as i32;
    let yi = yf as i32;
    let fx = x - xf;
    let fy = y - yf;
    let u = fade(fx);
    let du = fade_d(fx);
    let v = fade(fy);
    let dv = fade_d(fy);

    let (g00x, g00y) = grad(hash2(seed, xi, yi));
    let (g10x, g10y) = grad(hash2(seed, xi.wrapping_add(1), yi));
    let (g01x, g01y) = grad(hash2(seed, xi, yi.wrapping_add(1)));
    let (g11x, g11y) = grad(hash2(seed, xi.wrapping_add(1), yi.wrapping_add(1)));

    let fx1 = fx - 1.0;
    let fy1 = fy - 1.0;

    let n00 = g00x * fx + g00y * fy;
    let n10 = g10x * fx1 + g10y * fy;
    let n01 = g01x * fx + g01y * fy1;
    let n11 = g11x * fx1 + g11y * fy1;

    let a = n00 + (n10 - n00) * u;
    let b = n01 + (n11 - n01) * u;
    let value = a + (b - a) * v;

    let da_dx = g00x + (g10x - g00x) * u + (n10 - n00) * du;
    let db_dx = g01x + (g11x - g01x) * u + (n11 - n01) * du;
    let d_dx = da_dx + (db_dx - da_dx) * v;

    let da_dy = g00y + (g10y - g00y) * u;
    let db_dy = g01y + (g11y - g01y) * u;
    let d_dy = da_dy + (db_dy - da_dy) * v + (b - a) * dv;

    (value * SCALE, d_dx * SCALE, d_dy * SCALE)
}

/// Fractal sum of gradient noise, normalised into about `[-1, 1]`.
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

/// Anisotropic fractal sum with analytic gradient wrt world `(x, y)`:
/// returns `(value, d/dx, d/dy)`. `fx` / `fy` are the first-octave world frequencies.
pub fn fbm2_d(
    seed: u64,
    x: f32,
    y: f32,
    fx: f32,
    fy: f32,
    octaves: u32,
    gain: f32,
) -> (f32, f32, f32) {
    let mut sum = 0.0;
    let mut gx = 0.0;
    let mut gy = 0.0;
    let mut norm = 0.0;
    let mut amp = 1.0f32;
    let mut f = 1.0f32;
    let mut ox = 0.0f32;
    let mut oy = 0.0f32;
    for o in 0..octaves {
        let s = seed.wrapping_add((o as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (v, dx, dy) = perlin2_d(s, x * fx * f + ox, y * fy * f + oy);
        sum += amp * v;
        let k = amp * f;
        gx += k * fx * dx;
        gy += k * fy * dy;
        norm += amp;
        amp *= gain;
        f *= 2.0;
        ox += 17.31;
        oy -= 9.17;
    }
    let inv = 1.0 / norm;
    (sum * inv, gx * inv, gy * inv)
}

/// Gradient-aligned, stacked-fade ridge/gully detail with analytic gradient:
/// returns `(height_offset, d/dx, d/dy)`, normalised to roughly `[-1, 1]`.
///
/// Each octave is gradient noise shaped into a sharp ridge/gully
/// (`1 - 2|v|`: sharp crests/valleys at the noise zero crossings, analytic slope
/// flipped there). Higher octaves are **stacked-faded**:
///
/// * they are damped where the already-accumulated lower-frequency detail is steep
///   (`slope_weight = sqrt(gx² + gy²)` slope damping, `flat` fades them out), and
/// * they contribute mostly along the fall line: their raw gradient is weighted by
///   its alignment with the accumulated gradient.
///
/// `fx`/`fy` are the first-octave world frequencies; keep them ≤ ~0.03 so a 4 px
/// height lattice never aliases the detail into stair-steps (every octave has a
/// world wavelength ≥ 32 px when `fx, fy ≤ 0.0157` and `octaves ≤ 2`).
pub fn gully_fbm(
    seed: u64,
    x: f32,
    y: f32,
    fx: f32,
    fy: f32,
    octaves: u32,
) -> (f32, f32, f32) {
    let mut sum = 0.0f32;
    let mut gx = 0.0f32;
    let mut gy = 0.0f32;
    let mut norm = 0.0f32;
    let mut amp = 1.0f32;
    let mut f = 1.0f32;
    let mut ox = 0.0f32;
    let mut oy = 0.0f32;
    let mut acc_gx = 0.0f32;
    let mut acc_gy = 0.0f32;
    for o in 0..octaves {
        let s = seed.wrapping_add((o as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (v, dx, dy) = perlin2_d(s, x * fx * f + ox, y * fy * f + oy);
        // World-space gradient of this octave's raw gradient noise.
        let r_gx = dx * fx * f;
        let r_gy = dy * fy * f;
        // Sharp ridge/gully shaping, in [-1, 1], with its analytic slope.
        let sign = if v >= 0.0 { 1.0 } else { -1.0 };
        let shaped = 1.0 - 2.0 * v.abs();
        let sh_gx = -2.0 * sign * r_gx;
        let sh_gy = -2.0 * sign * r_gy;

        // Stacked fade around the accumulated lower-frequency detail.
        let mut fade = 1.0f32;
        if o > 0 {
            let slope_weight = (acc_gx * acc_gx + acc_gy * acc_gy).sqrt();
            // Flat ground keeps detail; steep accumulated ground fades it.
            let flat = 1.0 - smoothstep((slope_weight - 0.03) / 0.09);
            // Slope alignment: weight higher octaves toward the fall line.
            let rg = (r_gx * r_gx + r_gy * r_gy).sqrt();
            let align = if slope_weight > 1e-6 && rg > 1e-6 {
                0.5 + 0.5
                    * ((acc_gx * r_gx + acc_gy * r_gy) / (slope_weight * rg)).clamp(-1.0, 1.0)
            } else {
                0.5
            };
            fade = flat * align;
        }
        // (`fade`'s own derivative is treated as constant within the octave: it
        // varies only at the lower octaves' wavelengths.)
        let w = amp * fade;
        sum += w * shaped;
        gx += w * sh_gx;
        gy += w * sh_gy;
        acc_gx += w * sh_gx;
        acc_gy += w * sh_gy;
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
        ox += 17.31;
        oy -= 9.17;
    }
    let inv = if norm > 0.0 { 1.0 / norm } else { 0.0 };
    (sum * inv, gx * inv, gy * inv)
}

/// 1D smooth value noise in `[-1, 1]` (ramp edge wobble, strata waves, organic lips).
#[inline]
pub fn value1(seed: u64, x: f32) -> f32 {
    let xf = x.floor();
    let xi = xf as i32;
    let f = x - xf;
    let u = fade(f);
    let a = (hash2(seed, xi, 0) >> 40) as f32 * (1.0 / 8_388_608.0) - 1.0;
    let b = (hash2(seed, xi.wrapping_add(1), 0) >> 40) as f32 * (1.0 / 8_388_608.0) - 1.0;
    a + (b - a) * u
}

/// Smoothstep on `[0, 1]`.
#[inline]
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perlin_is_deterministic_and_bounded() {
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for i in -120..120 {
            for j in -120..120 {
                let x = i as f32 * 0.137 + 0.31;
                let y = j as f32 * 0.113 - 0.77;
                let v = perlin2(7, x, y);
                assert_eq!(v, perlin2(7, x, y));
                assert!((-1.1..=1.1).contains(&v), "perlin {v} out of range");
                min = min.min(v);
                max = max.max(v);
            }
        }
        assert!(min < -0.6, "min {min}");
        assert!(max > 0.6, "max {max}");
    }

    #[test]
    fn perlin_derivative_matches_finite_differences() {
        let eps = 1e-3;
        for &(seed, x, y) in &[
            (1u64, 0.37f32, 0.21f32),
            (7, -3.8, 5.2),
            (42, 11.93, -7.41),
            (1337, 0.05, -0.02),
            (99, 100.77, 100.13),
        ] {
            let (v, dx, dy) = perlin2_d(seed, x, y);
            assert_eq!(v, perlin2(seed, x, y));
            let fx = (perlin2(seed, x + eps, y) - perlin2(seed, x - eps, y)) / (2.0 * eps);
            let fy = (perlin2(seed, x, y + eps) - perlin2(seed, x, y - eps)) / (2.0 * eps);
            assert!((dx - fx).abs() < 0.01, "dx {dx} vs {fx} at ({x},{y})");
            assert!((dy - fy).abs() < 0.01, "dy {dy} vs {fy} at ({x},{y})");
        }
    }

    #[test]
    fn anisotropic_fbm_derivative_matches_finite_differences() {
        let eps = 1e-2;
        for &(x, y) in &[(3.7f32, -1.3f32), (-120.5, 88.25), (512.0, 0.5)] {
            let (v, dx, dy) = fbm2_d(31, x, y, 0.0021, 0.0056, 4, 0.5);
            assert_eq!(v, fbm2_d(31, x, y, 0.0021, 0.0056, 4, 0.5).0);
            let (vx1, _, _) = fbm2_d(31, x + eps, y, 0.0021, 0.0056, 4, 0.5);
            let (vx0, _, _) = fbm2_d(31, x - eps, y, 0.0021, 0.0056, 4, 0.5);
            let (vy1, _, _) = fbm2_d(31, x, y + eps, 0.0021, 0.0056, 4, 0.5);
            let (vy0, _, _) = fbm2_d(31, x, y - eps, 0.0021, 0.0056, 4, 0.5);
            let fx = (vx1 - vx0) / (2.0 * eps);
            let fy = (vy1 - vy0) / (2.0 * eps);
            assert!((dx - fx).abs() < 2e-3, "dx {dx} vs {fx}");
            assert!((dy - fy).abs() < 2e-3, "dy {dy} vs {fy}");
            assert!(v.abs() <= 1.05, "fbm {v}");
        }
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
    fn value1_is_deterministic_and_bounded() {
        for i in 0..400 {
            let x = i as f32 * 0.19 - 40.0;
            let v = value1(5, x);
            assert_eq!(v, value1(5, x));
            assert!((-1.0..=1.0).contains(&v));
        }
    }

    #[test]
    fn smoothstep_endpoints_and_monotonic() {
        assert_eq!(smoothstep(-1.0), 0.0);
        assert_eq!(smoothstep(0.0), 0.0);
        assert_eq!(smoothstep(1.0), 1.0);
        assert_eq!(smoothstep(2.0), 1.0);
        let mut prev = 0.0;
        for i in 0..=100 {
            let v = smoothstep(i as f32 / 100.0);
            assert!(v >= prev);
            prev = v;
        }
    }
}
