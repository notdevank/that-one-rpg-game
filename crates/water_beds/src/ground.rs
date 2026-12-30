//! Base sediment layer: kind-specific ripple bands, patch masks and flat clusters.
//!
//! Ripple bands run mostly **horizontally** (phase driven by `y`, warped by a low-frequency
//! wave along `x`). Each bed's ridge system is gated by a low-frequency patch mask so crests
//! fade in and out over calm stretches instead of covering the whole tile, and the tone
//! budget is deliberately low-contrast: mostly `ground[2]`, a thin `ground[3]` crest lip,
//! `ground[1]` in troughs and lee clusters, and `ground[0]` only in deep low-patch pockets.
//!
//! Seed phases come from one 64-bit `rnd` word (`mix64(seed ^ kind·K)`) computed once per
//! pixel by the top-level painter; the patch value is computed once and shared with the
//! stone layers (gravel bars) and the detail stacks (cluster masks, meadows, pools).
//!
//! Depth shifts the tone index toward the deep/dark end: shallow keeps all tones, mid depth
//! uses deep/dark/mid, deep water keeps broad deep/dark bands. Hot Spring switches its
//! whole banded scheme to ground-only tones in the deep zone.

use crate::hash::{cluster, ifloor, octet, wave};
use crate::{BedPalette, Rgb};

/// Depth at/above which hero details (weeds, shells, roots, logs, glints, critters) stop.
pub(crate) const DETAIL_CUTOFF: f32 = 0.62;

/// Highest ground/stone tone index allowed at a given depth for stones and pebbles.
#[inline]
pub(crate) fn depth_cap(depth: f32) -> u8 {
    if depth < 0.42 {
        3
    } else if depth < 0.72 {
        2
    } else {
        1
    }
}

/// Low-frequency bed patch field: two differently angled waves give organic, world-anchored
/// patches (gravel bars, meadow beds, mud pools, springs). Called once per pixel and shared.
#[derive(Clone, Copy)]
pub(crate) struct Patch {
    pub fx: f32,
    pub fy: f32,
}

#[inline]
pub(crate) fn patch_at(patch: Patch, rnd: u64, x: f32, y: f32) -> f32 {
    let ph = octet(rnd, 8);
    let a = wave(x * patch.fx + y * patch.fy + ph * 4.0);
    let b = wave(y * patch.fy * 1.7 - x * patch.fx * 1.3 + ph * 9.0 + 0.31);
    a * 0.62 + b * 0.38
}

pub(crate) const P_RIVER: Patch = Patch { fx: 0.0092, fy: 0.0064 };
pub(crate) const P_CREEK: Patch = Patch { fx: 0.0110, fy: 0.0078 };
pub(crate) const P_POND: Patch = Patch { fx: 0.0070, fy: 0.0058 };
pub(crate) const P_TARN: Patch = Patch { fx: 0.0080, fy: 0.0060 };
pub(crate) const P_SWAMP: Patch = Patch { fx: 0.0078, fy: 0.0062 };
pub(crate) const P_MARSH: Patch = Patch { fx: 0.0090, fy: 0.0066 };
pub(crate) const P_BEACH: Patch = Patch { fx: 0.0074, fy: 0.0052 };
pub(crate) const P_OCEAN: Patch = Patch { fx: 0.0086, fy: 0.0060 };
pub(crate) const P_TIDE: Patch = Patch { fx: 0.0100, fy: 0.0070 };
pub(crate) const P_CENOTE: Patch = Patch { fx: 0.0066, fy: 0.0050 };
pub(crate) const P_OASIS: Patch = Patch { fx: 0.0094, fy: 0.0068 };
pub(crate) const P_PLUNGE: Patch = Patch { fx: 0.0088, fy: 0.0064 };
pub(crate) const P_FROZEN: Patch = Patch { fx: 0.0082, fy: 0.0062 };

// Cluster stream salts (the cluster hash uses the world seed directly).
const K_RIVER_GRAIN: u64 = 0xA100_0002;
const K_CREEK_GRAIN: u64 = 0xA200_0002;
const K_POND_GRAIN: u64 = 0xA300_0004;
const K_TARN_GRAIN: u64 = 0xA400_0002;
const K_SWAMP_GRAIN: u64 = 0xA500_0002;
const K_MARSH_GRAIN: u64 = 0xA600_0002;
const K_BEACH_GRAIN: u64 = 0xA700_0002;
const K_OCEAN_GRAIN: u64 = 0xA800_0002;
const K_TIDE_GRAIN: u64 = 0xA900_0002;
const K_CENOTE_GRAIN: u64 = 0xAA00_0004;
const K_OASIS_GRAIN: u64 = 0xAB00_0002;
const K_PLUNGE_GRAIN: u64 = 0xAC00_0004;
const K_SPRING_GRAIN: u64 = 0xAD00_0002;
const K_FROZEN_GRAIN: u64 = 0xAE00_0002;

/// Soft 0..1 ramp used for patch masks (soft-edged calm patches).
#[inline]
pub(crate) fn smooth01(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

/// Ground pixel with the depth remap applied: the tone index is shifted down toward the
/// deep/dark end as the water deepens (`0,1,2,3` → `0,0,1,2` at mid depth → `0,0,1,1` in
/// the deep zone), so a deep bed keeps two broad dark tones instead of one flat tone.
#[inline]
fn remap(pal: &BedPalette, tone: u8, depth: f32) -> Rgb {
    let t = tone as usize;
    let idx = if depth < 0.42 {
        t
    } else if depth < 0.72 {
        t.saturating_sub(1)
    } else {
        t >> 1
    };
    pal.ground[idx]
}

#[inline]
fn cluster_signed(seed: u64, salt: u64, x: f32, y: f32, cw: f32, ch: f32) -> f32 {
    cluster(seed, salt, x, y, cw, ch) * 2.0 - 1.0
}

/// Horizontal wavy bands: phase is driven by `y` and warped along `x` by a low-frequency
/// wave; `chop` mixes in a shorter, faster horizontal ripple. Never a diagonal `(x+y)`
/// phase, so bands read as water-worn ripples rather than combed wood.
#[inline]
#[allow(clippy::too_many_arguments)]
fn hbands(
    ph: f32,
    x: f32,
    y: f32,
    inv_lambda: f32,
    warp_amp: f32,
    inv_warp: f32,
    inv_chop: f32,
    chop: f32,
) -> f32 {
    let warp = wave(x * inv_warp + ph * 3.0 + 0.17);
    let base = wave(y * inv_lambda + warp * warp_amp + ph * 2.0 + 0.11);
    let second = wave(y * inv_chop + ph * 3.0 + 0.41);
    base * (1.0 - chop) + second * chop
}

/// Low-contrast patchy ripple tone:
/// * `ground[3]` — thin crest lip on the strongest band mark of an active ridge patch;
/// * `ground[1]` — shallow trough + flat darker lee clusters;
/// * `ground[0]` — only inside the deepest troughs of low-patch pockets (`deep_ok`);
/// * `ground[2]` — everything else (the majority tone, and all calm patches).
#[inline]
fn band_tone(s: f32, crest: f32, lee: f32, deep_ok: bool, grain: f32) -> u8 {
    if s > crest {
        3
    } else if s < lee {
        if deep_ok && s < lee - 0.26 {
            0
        } else {
            1
        }
    } else if grain > 0.46 && s < 0.03 {
        1
    } else {
        2
    }
}

/// Wavy contour field: `sqrt(A² + B²)` of two low-frequency plane waves gives continuous
/// closed contour bands / circular-ish rings across the plane (no cell seams).
#[inline]
fn contour(rnd: u64, x: f32, y: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pa = octet(rnd, 0) * 5.0;
    let pb = octet(rnd, 16) * 5.0;
    let a = wave(x * ax + y * ay + pa);
    let b = wave(x * bx + y * by + pb);
    (a * a + b * b).sqrt()
}

/// Riverbed — horizontal golden wavy ripples in patchy bars, with 2–3 gravel bars.
pub(crate) fn riverbed(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let base = hbands(ph, x, y, 1.0 / 17.0, 0.55, 1.0 / 50.0, 1.0 / 8.0, 0.26);
    let grain = cluster_signed(seed, K_RIVER_GRAIN, x, y, 5.0, 4.0);
    let rmask = smooth01((patch - 0.02) * 2.6 + 0.5);
    let s = base * (0.28 + 0.72 * rmask) + grain * 0.16;
    remap(pal, band_tone(s, 0.68, -0.36, patch < -0.34, grain), depth)
}

/// Creekbed — tight horizontal ripples in crisp patches over calm pale-green sand.
pub(crate) fn creekbed(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let base = hbands(ph, x, y, 1.0 / 11.5, 0.50, 1.0 / 38.0, 1.0 / 5.6, 0.30);
    let grain = cluster_signed(seed, K_CREEK_GRAIN, x, y, 4.0, 3.0);
    let rmask = smooth01((patch - 0.06) * 2.6 + 0.5);
    let s = base * (0.26 + 0.74 * rmask) + grain * 0.16;
    remap(pal, band_tone(s, 0.70, -0.34, patch < -0.36, grain), depth)
}

/// Pond floor — broad, calm contour-like wavy bands in pale silt, low contrast.
pub(crate) fn pondfloor(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let r = contour(rnd, x, y, 1.0 / 115.0, 1.0 / 190.0, -1.0 / 170.0, 1.0 / 124.0);
    let ph = octet(rnd, 24);
    let bands = wave(r * 1.75 + wave(x * (1.0 / 84.0) + y * (1.0 / 58.0) + ph * 4.0) * 0.20 + ph);
    let grain = cluster_signed(seed, K_POND_GRAIN, x, y, 7.0, 5.0);
    let rmask = smooth01((patch - 0.02) * 2.6 + 0.5);
    let s = bands * (0.28 + 0.72 * rmask) + grain * 0.15;
    remap(pal, band_tone(s, 0.66, -0.34, patch < -0.32, grain), depth)
}

/// Tarn bed — subtle horizontal bands in blue-grey glacier-flour gravel.
pub(crate) fn tarnbed(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let base = hbands(ph, x, y, 1.0 / 22.0, 0.38, 1.0 / 62.0, 1.0 / 10.0, 0.22);
    let grain = cluster_signed(seed, K_TARN_GRAIN, x, y, 5.0, 4.0);
    let rmask = smooth01((patch - 0.10) * 2.6 + 0.5);
    let s = base * (0.24 + 0.76 * rmask) + grain * 0.18;
    remap(pal, band_tone(s, 0.72, -0.34, patch < -0.34, grain), depth)
}

/// Swamp bed — broad slow horizontal silt waves with dark peat hollows.
pub(crate) fn swampbed(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let base = hbands(ph, x, y, 1.0 / 36.0, 0.52, 1.0 / 72.0, 1.0 / 15.0, 0.20);
    let grain = cluster_signed(seed, K_SWAMP_GRAIN, x, y, 7.0, 5.0);
    // Blackwater pools: low-frequency blobs cover ~25–35% of the bed with the deep tone
    // (which the Swamp palette sets to a dark green-black water colour).
    let pool = wave(x * (1.0 / 58.0) + y * (1.0 / 96.0) + ph * 7.0 + 0.3) * 0.62
        + patch * 0.78
        + grain * 0.07;
    let rmask = smooth01((patch - 0.04) * 2.6 + 0.5);
    let s = base * (0.30 + 0.70 * rmask) + grain * 0.16;
    let tone = if pool > 0.30 {
        if s > 0.50 { 1 } else { 0 }
    } else {
        band_tone(s, 0.68, -0.34, patch < -0.26, grain)
    };
    remap(pal, tone, depth)
}

/// Marsh bed — flat wet mudflat, not sand ridges: broad olive/ochre mud patches, darker wet
/// mud pools, and sparse thin horizontal ripple lines.
pub(crate) fn marshbed(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let grain = cluster_signed(seed, K_MARSH_GRAIN, x, y, 7.0, 5.0);
    // Broad mud tone patches: low-contrast horizontal-ish waves + patch (mid olive dominates).
    let broad = wave(y * (1.0 / 64.0) + wave(x * (1.0 / 92.0) + ph * 4.0 + 0.2) * 0.30 + ph * 3.0)
        * 0.55
        + patch * 0.55
        + grain * 0.06;
    // Wet mud pools / shallow channels: horizontal-ish irregular blobs (no diagonal camo
    // stripes), covering roughly 15–20% of the mudflat.
    let pool = wave(y * (1.0 / 34.0) + wave(x * (1.0 / 84.0) + ph * 7.0 + 0.3) * 0.18 + ph * 2.0)
        * 0.55
        + patch * 0.62
        + grain * 0.07;
    // sparse, thin, horizontal ripple lines
    let warp = wave(x * (1.0 / 58.0) + ph * 5.0 + 0.6);
    let lines = wave(y * (1.0 / 11.0) + warp * 0.50 + ph * 6.0);
    let tone = if pool > 0.40 {
        // wet pool: deep wet mud with thin lighter ripple crests
        if lines > 0.58 { 1 } else { 0 }
    } else {
        let base = if broad > 0.46 {
            3
        } else if broad < -0.42 {
            1
        } else {
            2
        };
        if lines > 0.84 && base >= 2 {
            if base == 3 { 2 } else { 1 }
        } else {
            base
        }
    };
    remap(pal, tone, depth)
}

/// Beach shore — horizontal wavy ridges in patchy golden sand, plus the darker saturated
/// wet-sheen margin at `depth < 0.08` (horizontal wet bands).
pub(crate) fn beachshore(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let base = hbands(ph, x, y, 1.0 / 20.0, 0.52, 1.0 / 56.0, 1.0 / 8.6, 0.22);
    let grain = cluster_signed(seed, K_BEACH_GRAIN, x, y, 5.0, 4.0);
    let rmask = smooth01((patch - 0.04) * 2.6 + 0.5);
    let tone = if depth < 0.08 {
        // Wet swash margin: the same horizontal wavy arcs as dry sand, but a little calmer
        // and damp — mostly ground[1]/ground[2], with ground[0] only in sparse damp pockets
        // (low-patch, deepest troughs; well under 15% of the band).
        let s = base * (0.22 + 0.60 * rmask) + grain * 0.14;
        if s > -0.16 {
            2
        } else if s < -0.70 && patch < -0.02 {
            0
        } else {
            1
        }
    } else {
        let s = base * (0.28 + 0.72 * rmask) + grain * 0.16;
        band_tone(s, 0.70, -0.36, patch < -0.30, grain)
    };
    remap(pal, tone, depth)
}

/// Ocean seabed — calm pale aqua sand with patchy horizontal wavy bands.
pub(crate) fn oceantseabed(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let base = hbands(ph, x, y, 1.0 / 18.0, 0.50, 1.0 / 52.0, 1.0 / 8.0, 0.26);
    let grain = cluster_signed(seed, K_OCEAN_GRAIN, x, y, 5.0, 4.0);
    let rmask = smooth01((patch - 0.06) * 2.6 + 0.5);
    let s = base * (0.26 + 0.74 * rmask) + grain * 0.16;
    remap(pal, band_tone(s, 0.70, -0.34, patch < -0.32, grain), depth)
}

/// Tide pool — little sand; a wet teal-grey gravel floor between the rocks, with subtle
/// patchy horizontal bands.
pub(crate) fn tidepool(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let base = hbands(ph, x, y, 1.0 / 15.0, 0.45, 1.0 / 40.0, 1.0 / 7.0, 0.28);
    let grain = cluster_signed(seed, K_TIDE_GRAIN, x, y, 6.0, 5.0);
    let rmask = smooth01((patch - 0.10) * 2.6 + 0.5);
    let s = base * (0.22 + 0.78 * rmask) + grain * 0.20;
    remap(pal, band_tone(s, 0.74, -0.32, patch < -0.36, grain), depth)
}

/// Cenote floor — broad calm contour-like wavy bands on very bright limestone sand.
pub(crate) fn cenotefloor(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let r = contour(rnd, x, y, 1.0 / 140.0, -1.0 / 210.0, 1.0 / 180.0, 1.0 / 126.0);
    let ph = octet(rnd, 24);
    let bands = wave(r * 1.95 + wave(x * (1.0 / 90.0) + y * (1.0 / 60.0) + ph * 4.0) * 0.18 + ph);
    let grain = cluster_signed(seed, K_CENOTE_GRAIN, x, y, 7.0, 5.0);
    let rmask = smooth01((patch - 0.04) * 2.6 + 0.5);
    let s = bands * (0.30 + 0.70 * rmask) + grain * 0.14;
    remap(pal, band_tone(s, 0.68, -0.32, patch < -0.32, grain), depth)
}

/// Oasis bed — horizontal wind ripples in warm apricot/gold sand, low contrast, with darker
/// damp mud hollows in low-patch pockets.
pub(crate) fn oasisbed(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let base = hbands(ph, x, y, 1.0 / 19.0, 0.62, 1.0 / 58.0, 1.0 / 9.5, 0.20);
    let grain = cluster_signed(seed, K_OASIS_GRAIN, x, y, 6.0, 4.0);
    let rmask = smooth01((patch - 0.05) * 2.6 + 0.5);
    let s = base * (0.28 + 0.72 * rmask) + grain * 0.16;
    let mut tone = band_tone(s, 0.70, -0.34, patch < -0.28, grain);
    // Damp mud hollows: lower, flatter patch pockets turn a step darker (soft-edged damp
    // sand, not big dark shards), with the deepest pockets reading as wet mud.
    let mud = wave(x * (1.0 / 62.0) + ph * 5.0 + 0.4) * 0.45 + patch + grain * 0.08;
    if mud < -0.48 {
        tone = if s > 0.30 {
            2
        } else if mud < -0.70 && s < -0.10 {
            0
        } else {
            1
        };
    }
    remap(pal, tone, depth)
}

/// Plunge pool — calm scoured slate sand with broad, patchy circular-ish ripple rings.
pub(crate) fn plungepool(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let r = contour(rnd, x, y, 1.0 / 104.0, 1.0 / 160.0, -1.0 / 172.0, 1.0 / 96.0);
    let ph = octet(rnd, 24);
    let rings = wave(r * 2.2 + wave(x * (1.0 / 74.0) + y * (1.0 / 88.0) + ph * 4.0) * 0.18 + ph);
    let grain = cluster_signed(seed, K_PLUNGE_GRAIN, x, y, 7.0, 5.0);
    let rmask = smooth01((patch - 0.06) * 2.6 + 0.5);
    let s = rings * (0.26 + 0.74 * rmask) + grain * 0.18;
    remap(pal, band_tone(s, 0.68, -0.34, patch < -0.34, grain), depth)
}

/// Hot-spring pool blob field: `sqrt(A² + B²)` of two low-frequency waves gives rounded
/// mineral-pool blobs (small near pool centres, larger toward the travertine terraces).
/// Shared by the ground, the rim banding and the crust-plate placement.
#[inline]
pub(crate) fn hotspring_rr(rnd: u64, x: f32, y: f32) -> f32 {
    let ph = octet(rnd, 8);
    let a = wave(x * (1.0 / 72.0) + ph * 3.0);
    let b = wave(y * (1.0 / 60.0) + ph * 5.0 + 0.2);
    (a * a + b * b).sqrt()
}

/// Hot spring — rounded horizontal wavy LOBE terraces around flat aqua-grey mineral pools.
/// Not sand:
///
/// * `rr` is the pool-blob field from [`hotspring_rr`] (0 at a pool centre, ~1.4 far out):
///   pool interiors (rr < 0.50) are flat pale aqua-grey (`pebble[0]`), ringed by a pale
///   mineral rim and a narrow banded lip (ivory → buff → warm buff → rust stain);
/// * outside the rims, exposed travertine terraces cycle ivory/buff bands with a thin rust
///   seam; the terrace phase is mostly `y` with a gentle low-frequency `x` warp, so the
///   steps read as rounded horizontal lobes, never sharp zigzags or 45° stripes;
/// * deep beds fall back to ground-only deep/dark bands, so no accent survives at depth.
pub(crate) fn hotspring(
    seed: u64, rnd: u64, rr: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    // Rounded horizontal lobes: phase mostly y + gentle low-frequency x warp (≤ ~15° tilt).
    let phase = y * (1.0 / 42.0) + wave(x * (1.0 / 92.0) + ph * 3.0) * 0.14
        + wave(x * (1.0 / 46.0) + ph * 5.0 + 0.2) * 0.025
        + ph;
    let f = phase - ifloor(phase) as f32;
    let grain = cluster_signed(seed, K_SPRING_GRAIN, x, y, 5.0, 4.0);
    if depth >= DETAIL_CUTOFF {
        // Deep: muted travertine, ground tones only.
        let fb = f + grain * 0.04;
        let tone = u8::from(fb > 0.52) + u8::from(fb > 0.78);
        return pal.ground[(tone as usize).min(1)];
    }
    let rr = rr + grain * 0.05;
    if rr < 0.50 {
        // Flat aqua-grey pool interior.
        return pal.pebble[0][1];
    }
    if rr < 0.58 {
        // Pale mineral rim around the water.
        return pal.pebble[0][2];
    }
    if rr < 0.80 {
        // Narrow banded lip (~2–6 px): ivory → buff → warm buff → rust seep stain.
        return if rr < 0.62 {
            pal.ground[3]
        } else if rr < 0.68 {
            pal.ground[2]
        } else if rr < 0.74 {
            pal.accent[2]
        } else {
            pal.accent[0]
        };
    }
    // Exposed travertine terraces: ivory/buff dominant with a thin rust-stain seam.
    let fb = f + grain * 0.035;
    if fb < 0.08 {
        pal.accent[3]
    } else if fb < 0.34 {
        pal.ground[3]
    } else if fb < 0.56 {
        pal.ground[2]
    } else if fb < 0.76 {
        pal.accent[2]
    } else if fb < 0.92 {
        pal.accent[1]
    } else {
        pal.accent[0]
    }
}

/// Frozen lake bed — calmer cold horizontal bands over muted blue-grey/ivory gravel.
pub(crate) fn frozenlake(
    seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette,
) -> Rgb {
    let ph = octet(rnd, 0);
    let base = hbands(ph, x, y, 1.0 / 24.0, 0.40, 1.0 / 64.0, 1.0 / 10.0, 0.24);
    let grain = cluster_signed(seed, K_FROZEN_GRAIN, x, y, 5.0, 4.0);
    let rmask = smooth01((patch - 0.10) * 2.6 + 0.5);
    let s = base * (0.24 + 0.76 * rmask) + grain * 0.18;
    remap(pal, band_tone(s, 0.72, -0.34, patch < -0.34, grain), depth)
}
