//! Tiny analytic sprite primitives shared by every hero-detail painter.
//!
//! All shapes are evaluated per pixel in world-anchored cell coordinates (pixel centres),
//! so they are resolution-exact pixel art: hard thresholds, no anti-aliasing, no dithering.
//! Outline rings are produced by re-evaluating the same shape inflated by ~1px.

use crate::hash::ifloor;
use crate::{BedPalette, Rgb};

/// Sixteen unit directions (angle `i * 22.5°`, world y DOWN so index 12 points up-screen).
#[rustfmt::skip]
#[allow(clippy::approx_constant)]
pub(crate) const DIR16: [(f32, f32); 16] = [
    (1.0, 0.0), (0.9239, 0.3827), (0.7071, 0.7071), (0.3827, 0.9239),
    (0.0, 1.0), (-0.3827, 0.9239), (-0.7071, 0.7071), (-0.9239, 0.3827),
    (-1.0, 0.0), (-0.9239, -0.3827), (-0.7071, -0.7071), (-0.3827, -0.9239),
    (0.0, -1.0), (0.3827, -0.9239), (0.7071, -0.7071), (0.9239, -0.3827),
];

/// Five starfish arm directions, two rotations (one arm up, one arm up-right).
#[rustfmt::skip]
pub(crate) const STAR5: [[(f32, f32); 5]; 2] = [
    [
        (0.0, -1.0), (0.9511, -0.3090), (0.5878, 0.8090),
        (-0.5878, 0.8090), (-0.9511, -0.3090),
    ],
    [
        (0.5878, -0.8090), (0.9511, 0.3090), (0.0, 1.0),
        (-0.9511, 0.3090), (-0.5878, -0.8090),
    ],
];

/// Hit result along a capsule: `side` in `[-1, 1]` across the shape
/// (negative = left/top side of the direction of travel, which the top-left sun lights).
#[derive(Clone, Copy)]
pub(crate) struct Hit {
    pub side: f32,
}

/// Capsule along a unit direction starting at `(ax, ay)` with length `len` and end radii
/// `ra` → `rb`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn capsule(
    px: f32,
    py: f32,
    ax: f32,
    ay: f32,
    ux: f32,
    uy: f32,
    len: f32,
    ra: f32,
    rb: f32,
) -> Option<Hit> {
    let dx = px - ax;
    let dy = py - ay;
    let proj = dx * ux + dy * uy;
    let t = if proj <= 0.0 {
        0.0
    } else if proj >= len {
        1.0
    } else {
        proj / len
    };
    let ex = dx - ux * len * t;
    let ey = dy - uy * len * t;
    let r = ra + (rb - ra) * t;
    if ex * ex + ey * ey > r * r {
        return None;
    }
    Some(Hit {
        side: (ex * -uy + ey * ux) / r,
    })
}

/// Result of a capsule band test: geometry is evaluated once and reports both the inner
/// shape and its 1px outline band. `inside == false` means the pixel lies in the contour
/// ring just outside the shape.
#[derive(Clone, Copy)]
pub(crate) struct BandHit {
    pub t: f32,
    pub side: f32,
    pub inside: bool,
}

/// Capsule including a `1.05px` outline band; preferred by outline-capable sprites because
/// it halves the geometry work compared with testing an inflated capsule separately.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn capsule_band(
    px: f32,
    py: f32,
    ax: f32,
    ay: f32,
    ux: f32,
    uy: f32,
    len: f32,
    ra: f32,
    rb: f32,
) -> Option<BandHit> {
    let dx = px - ax;
    let dy = py - ay;
    let proj = dx * ux + dy * uy;
    let t = if proj <= 0.0 {
        0.0
    } else if proj >= len {
        1.0
    } else {
        proj / len
    };
    let ex = dx - ux * len * t;
    let ey = dy - uy * len * t;
    let r = ra + (rb - ra) * t;
    let d2 = ex * ex + ey * ey;
    let r_out = r + 1.05;
    if d2 > r_out * r_out {
        return None;
    }
    Some(BandHit {
        t,
        side: (ex * -uy + ey * ux) / r,
        inside: d2 <= r * r,
    })
}

/// Axis-aligned ellipse; returns normalised local coordinates `(nx, ny)` inside.
#[inline]
pub(crate) fn ellipse(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
) -> Option<(f32, f32)> {
    let nx = (px - cx) / rx;
    let ny = (py - cy) / ry;
    if nx * nx + ny * ny <= 1.0 {
        Some((nx, ny))
    } else {
        None
    }
}

/// A tapering, curving plant blade growing straight up-screen from `(bx, by)`.
///
/// `lean` shifts the tip sideways linearly, `curve` adds a quadratic bend; the blade is
/// `w` px wide at the base and tapers to ~38% at the tip. Returns `(t, side)` where `t` is
/// 0 at the base and 1 at the tip.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn blade(
    px: f32,
    py: f32,
    bx: f32,
    by: f32,
    h: f32,
    lean: f32,
    curve: f32,
    w: f32,
) -> Option<(f32, f32)> {
    // Cheap bounding checks before the division so far-away pixels cost almost nothing.
    let dt = by - py;
    if dt < 0.0 || dt > h {
        return None;
    }
    if (px - bx).abs() > lean.abs() + curve.abs() + 0.5 * w + 0.75 {
        return None;
    }
    let t = dt / h;
    let centre = bx + lean * t + curve * t * t;
    let hw = 0.5 * w * (1.0 - 0.62 * t) + 0.65;
    let off = px - centre;
    if off.abs() > hw {
        return None;
    }
    Some((t, off / hw))
}

/// Blade shading: lit left edge and light tip, shaded right edge, dark base.
#[inline]
pub(crate) fn blade_tone(t: f32, side: f32) -> usize {
    if side < -0.30 || t > 0.86 {
        2
    } else if side > 0.34 || t < 0.07 {
        0
    } else {
        1
    }
}

/// Single-pass star probe: `(inside, band)` for the central disc plus five tapered arms.
#[inline]
fn star_probe(dx: f32, dy: f32, r: f32, variant: usize) -> (bool, bool) {
    let rc = r * 0.36;
    let d2 = dx * dx + dy * dy;
    let mut inside = d2 <= rc * rc;
    let rc_out = rc + 1.15;
    let mut band = d2 <= rc_out * rc_out;
    if inside {
        return (true, true);
    }
    let len = r * 0.86;
    for &(ux, uy) in &STAR5[variant & 1] {
        let proj = dx * ux + dy * uy;
        let t = if proj <= 0.0 {
            0.0
        } else if proj >= len {
            1.0
        } else {
            proj / len
        };
        let ex = dx - ux * len * t;
        let ey = dy - uy * len * t;
        let e2 = ex * ex + ey * ey;
        let rad = r * 0.27 * (1.0 - 0.62 * t);
        if e2 <= rad * rad {
            inside = true;
            band = true;
            break;
        }
        let rout = rad + 1.15;
        if e2 <= rout * rout {
            band = true;
        }
    }
    (inside, band)
}

/// Chunky five-armed starfish: accent highlight upper-left, deep lower-right, 1px umber
/// contour, darker central disc.
pub(crate) fn starfish(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    r: f32,
    variant: usize,
    pal: &BedPalette,
) -> Option<Rgb> {
    let dx = px - cx;
    let dy = py - cy;
    let rr = r * 1.05 + 1.3;
    if dx * dx + dy * dy > rr * rr {
        return None;
    }
    let (inside, band) = star_probe(dx, dy, r, variant);
    if !inside {
        if band {
            return Some(pal.outline);
        }
        // 1px deep-tone cast shadow hugging the lower-right of the starfish.
        let (shadow, _) = star_probe(dx - 1.3, dy - 1.6, r, variant);
        return if shadow { Some(pal.stone[0]) } else { None };
    }
    let lit = -(dx + dy) / (r * 1.15);
    let mut tone = if lit > 0.30 {
        3
    } else if lit > -0.06 {
        2
    } else if lit > -0.46 {
        1
    } else {
        0
    };
    if dx * dx + dy * dy <= (r * 0.19) * (r * 0.19) {
        tone = tone.min(1);
    }
    Some(pal.accent[tone])
}

#[inline]
fn fan_inside(dx: f32, dyy: f32, r: f32) -> bool {
    let w = 1.07 * r;
    let h = 1.17 * r;
    let fan = dyy <= 0.5 && (dx * dx) / (w * w) + (dyy * dyy) / (h * h) <= 1.0;
    let foot = dx.abs() <= 0.34 * r && dyy >= -0.4 && dyy <= 0.53 * r;
    fan || foot
}

/// Scallop / fan shell: ribbed half-fan in cream accent tones on a small hinge foot.
/// Sized for r ≈ 2.8–3.9 px (about 7–9 px wide and 7–9 px tall).
fn shell_fan(px: f32, py: f32, cx: f32, cy: f32, r: f32, pal: &BedPalette) -> Option<Rgb> {
    let dx = px - cx;
    let dyy = py - (cy + 0.32 * r);
    if fan_inside(dx, dyy, r) {
        let foot = dyy > -0.35 * r && dx.abs() <= 0.34 * r;
        if foot {
            return Some(pal.accent[if dx < 0.0 { 2 } else { 1 }]);
        }
        // radial ribs: alternating cream light / mid stripes, shaded right side
        let rib = ifloor((dx + 0.30 * dyy) / (0.34 * r));
        let mut tone = if (rib & 1) == 0 { 3 } else { 2 };
        if dx > 0.45 * r {
            tone = 1;
        } else if dx > 0.20 * r && (rib & 1) == 0 {
            tone = 2;
        }
        return Some(pal.accent[tone]);
    }
    if fan_inside(dx, dyy, r + 0.9) {
        return Some(pal.outline);
    }
    None
}

/// Spiral snail shell: flat spiral whorl bands on a disc, pink accent tones, dark whorl eye.
/// Sized for r ≈ 2.7–3.5 px.
fn shell_spiral(px: f32, py: f32, cx: f32, cy: f32, r: f32, pal: &BedPalette) -> Option<Rgb> {
    let dx = px - cx;
    let dy = py - cy;
    let r2 = dx * dx + dy * dy;
    let outer = r + 0.9;
    if r2 > outer * outer {
        return None;
    }
    if r2 > r * r {
        return Some(pal.outline);
    }
    let dist = r2.sqrt();
    let ang = dy.atan2(dx);
    let s = dist / r * 0.80 - ang * (0.85 / std::f32::consts::TAU) + 0.35;
    let f = s - ifloor(s) as f32;
    let mut tone = if f < 0.32 {
        3
    } else if f < 0.65 {
        2
    } else {
        1
    };
    let lit = -(dx + dy) / (r * 1.25);
    if lit < -0.30 && tone > 0 {
        tone -= 1;
    }
    if dist < r * 0.24 {
        tone = 0;
    }
    Some(pal.accent[tone])
}

/// Elongated clam shell: two ribbed valves in the warm third pebble colourway (amber at the
/// beach, bone at the cenote) with a dark hinge groove and 1px umber contour.
/// Sized for r ≈ 2.6–3.2 px (about 8–10 px wide, 5–6 px tall).
fn shell_clam(px: f32, py: f32, cx: f32, cy: f32, r: f32, pal: &BedPalette) -> Option<Rgb> {
    let ramp = &pal.pebble[2];
    let rx = r * 1.34;
    let ry = r * 0.80;
    let dx = px - cx;
    let dy = py - cy;
    let e = (dx / rx) * (dx / rx) + (dy / ry) * (dy / ry);
    if e <= 1.0 {
        if dy.abs() < 0.55 && dx.abs() < rx * 0.82 {
            return Some(ramp[0]);
        }
        let rib = ifloor((dx + 0.22 * dy) / (0.42 * r));
        let odd = (rib & 1) != 0;
        let mut tone: usize = if dy < 0.0 {
            if odd { 2 } else { 1 }
        } else if odd {
            1
        } else {
            0
        };
        if dx + dy < -0.60 * r && tone < 2 {
            tone += 1;
        }
        if dx > 0.55 * rx && tone > 0 {
            tone -= 1;
        }
        return Some(ramp[tone]);
    }
    let ox = rx + 0.9;
    let oy = ry + 0.9;
    if (dx / ox) * (dx / ox) + (dy / oy) * (dy / oy) <= 1.0 {
        return Some(pal.outline);
    }
    None
}

/// Shell of the hashed shape `0` fan, `1` spiral, `2` clam; `(cx, cy)` is the visual centre
/// and `r` the half-size (roughly 2.6–3.9 px, so shells stay ≤ 10 px across).
pub(crate) fn shell(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    r: f32,
    kind: usize,
    pal: &BedPalette,
) -> Option<Rgb> {
    match kind % 3 {
        0 => shell_fan(px, py, cx, cy, r, pal),
        1 => shell_spiral(px, py, cx, cy, r, pal),
        _ => shell_clam(px, py, cx, cy, r, pal),
    }
}
