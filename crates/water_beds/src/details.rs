//! Hero details: weeds, grasses, reeds, roots, logs, shells, starfish, corals, anemones,
//! ferns, palm shoots, duckweed mats, pine needles/cones, shell-hash beds and glints.
//!
//! Density and distribution (v2 art direction):
//! * Every layer's chance is gated by a soft low-frequency cluster mask (`patch` and/or a
//!   drift field) with a small `floor`: motifs group into beds/meadows/drifts and leave
//!   quiet gaps instead of scattering uniformly.
//! * Cell sizes are generous relative to motif size, so motifs read as clear clusters
//!   (≥6–12 px) rather than confetti; tiny leaf litter, shell-hash grains and duckweed only
//!   appear in grouped patches.
//! * Every `*` detail function checks its layers topmost first and returns the first hit,
//!   which is exactly "ground → stones → plants/roots/logs → shells/critters → glints".
//! * Sprites are flat cel clusters with hard edges, umber contours on hero hard forms (not
//!   on thin pale roots or grit), top-left lit, and only palette colours.

use crate::ground::smooth01;
use crate::hash::{hash2, ifloor, mix64, octet, wave};
use crate::sprites::{BandHit, DIR16, blade, blade_tone, capsule, capsule_band, ellipse, shell, starfish};
use crate::{BedPalette, Rgb};

const GOLD: u64 = 0x9E37_79B9_7F4A_7C15;

/// Derived per-item hash.
#[inline]
fn roll(h: u64, k: u32) -> u64 {
    mix64(h.wrapping_add((k as u64 + 1).wrapping_mul(GOLD)))
}

/// Detail-cell coordinates: cell index plus pixel-centre-local coordinates `ox, oy`.
#[inline]
fn local(x: f32, y: f32, cw: f32, ch: f32) -> (i32, i32, f32, f32) {
    let cx = ifloor(x * (1.0 / cw));
    let cy = ifloor(y * (1.0 / ch));
    (cx, cy, x + 0.5 - cx as f32 * cw, y + 0.5 - cy as f32 * ch)
}

/// Soft patch mask: ~0 where `v < th`, ~1 where `v > th`, a soft ramp in between.
#[inline]
fn mask_of(v: f32, th: f32) -> f32 {
    smooth01((v - th) * 2.6 + 0.5)
}

/// Effective layer chance: peak `gate` inside a cluster, `floor` residual in quiet gaps.
#[inline]
fn gated(gate: f32, mask: f32, floor: f32) -> f32 {
    gate * (floor + (1.0 - floor) * mask)
}

/// Detail density in the bare wet margin (`depth < 0.12`): about half as busy as the
/// showroom zone, so the waterline reads as exposed wet shore/sand.
#[inline]
fn quiet(depth: f32) -> f32 {
    if depth < 0.12 { 0.5 } else { 1.0 }
}

/// Horizontally elongated drift field (shell beds, leaf drifts, reed clumps): a low-frequency
/// wave plus the shared patch, so clusters stretch along the waterline.
#[inline]
fn drift_mask(rnd: u64, patch: f32, x: f32, y: f32) -> f32 {
    let ph = octet(rnd, 32);
    let aux = wave(x * (1.0 / 104.0) + y * (1.0 / 44.0) + ph * 4.0);
    smooth01((aux * 0.7 + patch * 0.5) * 1.5 + 0.1)
}

// ---------------------------------------------------------------------------------------
// Generic litter / speck layers
// ---------------------------------------------------------------------------------------

/// Flat shaded blob: returns the 3-tone index (0 dark, 1 mid, 2 light) when the pixel is
/// inside the ellipse. Multiplication-only ellipse and lighting tests (no divisions).
#[inline]
#[allow(clippy::too_many_arguments)]
fn soft_blob(px: f32, py: f32, cx: f32, cy: f32, rx: f32, ry: f32, hi: f32, lo: f32) -> Option<usize> {
    let dx = px - cx;
    let dy = py - cy;
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let dx2 = dx * dx;
    let dy2 = dy * dy;
    if dx2 * ry2 + dy2 * rx2 > rx2 * ry2 {
        return None;
    }
    // lit = -(nx + ny), compared after multiplying through by rx·ry.
    let rxy = rx * ry;
    let lit = -(dx * ry + dy * rx);
    Some(if lit > hi * rxy {
        2
    } else if lit > lo * rxy {
        1
    } else {
        0
    })
}

/// Flat leaf: dark centre vein, light upper-left half, mid body (division-free tests).
#[inline]
fn leaf_blob(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    ramp: &[Rgb; 3],
) -> Option<Rgb> {
    let dx = px - cx;
    let dy = py - cy;
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let dx2 = dx * dx;
    let dy2 = dy * dy;
    if dx2 * ry2 + dy2 * rx2 > rx2 * ry2 {
        return None;
    }
    let rxy = rx * ry;
    let tone = if dy.abs() * rx < 0.30 * rxy && dx.abs() * ry < 0.82 * rxy {
        0
    } else if dx * ry + dy * rx < -0.15 * rxy {
        2
    } else {
        1
    };
    Some(ramp[tone])
}

/// Leaf drift: 2–3 flat leaves clustered into one hashed cell. Callers pass an already
/// mask-gated `chance` so drifts group and leave calm stretches.
#[allow(clippy::too_many_arguments)]
fn leaf_litter(
    seed: u64,
    salt: u64,
    x: f32,
    y: f32,
    cw: f32,
    ch: f32,
    chance: f32,
    ramp: &[Rgb; 3],
) -> Option<Rgb> {
    let (cx, cy, ox, oy) = local(x, y, cw, ch);
    let h = hash2(seed ^ salt, cx, cy);
    if octet(h, 0) >= chance {
        return None;
    }
    let n = 2 + ((h >> 8) & 1) as u32;
    let mut col = None;
    for k in 0..n {
        let hk = roll(h, k);
        let lx = cw * 0.26 + octet(hk, 0) * cw * 0.48;
        let ly = ch * 0.28 + octet(hk, 8) * ch * 0.44;
        let rx = cw * 0.13 + octet(hk, 16) * cw * 0.09;
        let ry = ch * 0.11 + octet(hk, 24) * ch * 0.07;
        if let Some(c) = leaf_blob(ox, oy, lx, ly, rx, ry, ramp) {
            col = Some(c);
        }
    }
    col
}

/// Moss cushions: grouped flat blobs of moss tone clusters (caller passes gated chance).
fn moss_cushions(seed: u64, salt: u64, x: f32, y: f32, chance: f32, pal: &BedPalette) -> Option<Rgb> {
    let (cx, cy, ox, oy) = local(x, y, 16.0, 12.0);
    let h = hash2(seed ^ salt, cx, cy);
    if octet(h, 0) >= chance {
        return None;
    }
    let n = 2 + ((h >> 8) & 1) as u32;
    let mut col = None;
    for k in 0..n {
        let hk = roll(h, k);
        let bx = 5.0 + octet(hk, 0) * 6.0;
        let by = 4.0 + octet(hk, 8) * 4.0;
        let rx = 2.4 + octet(hk, 16) * 1.6;
        let ry = 1.5 + octet(hk, 24) * 1.1;
        if let Some(tone) = soft_blob(ox, oy, bx, by, rx, ry, 0.30, -0.35) {
            col = Some(pal.moss[tone]);
        }
    }
    col
}

/// Shell-hash bed: a grouped patch of tiny shell-grit specks (1–2 px) plus a rare glint,
/// inside one hashed 24×18 cell. Replaces the old everywhere-confetti layer: grit only
/// appears in beds/drifts. `glint_chance` is the chance that an occupied cell instead
/// carries a single sun glint.
#[allow(clippy::too_many_arguments)]
fn shell_hash_beds(
    seed: u64,
    salt: u64,
    x: f32,
    y: f32,
    chance: f32,
    glint_chance: f32,
    pal: &BedPalette,
) -> Option<Rgb> {
    let (cx, cy, ox, oy) = local(x, y, 24.0, 18.0);
    let h = hash2(seed ^ salt, cx, cy);
    if octet(h, 0) >= chance {
        return None;
    }
    let sub = octet(h, 8);
    if sub < glint_chance {
        let gx = 6.0 + ifloor(octet(h, 16) * 12.0) as f32;
        let gy = 4.0 + ifloor(octet(h, 24) * 10.0) as f32;
        let dx = (ox - gx).abs();
        let dy = (oy - gy).abs();
        let hit = if ((h >> 32) & 3) == 0 {
            dx + dy <= 2.05
        } else {
            dx <= 0.55 && dy <= 0.55
        };
        return if hit { Some(pal.glint) } else { None };
    }
    let n = 4 + ((h >> 16) & 3) as u32;
    let mut col = None;
    for k in 0..n {
        let hk = roll(h, k);
        let sx = 12.0 + (octet(hk, 0) * 2.0 - 1.0) * 8.0;
        let sy = 9.0 + (octet(hk, 8) * 2.0 - 1.0) * 6.0;
        let rx = 0.72 + octet(hk, 16) * 0.70;
        let ry = 0.62 + octet(hk, 24) * 0.55;
        let dx = ox - sx;
        let dy = oy - sy;
        let rx2 = rx * rx;
        let ry2 = ry * ry;
        if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2 {
            let pick = octet(hk, 32);
            col = Some(if pick < 0.30 {
                pal.accent[3]
            } else if pick < 0.64 {
                pal.accent[2]
            } else if pick < 0.84 {
                pal.accent[1]
            } else {
                pal.pebble[1][2]
            });
        }
    }
    col
}

/// Duckweed mat: 4–7 bright dots grouped into one hashed 28×22 cell (caller gates the
/// chance with a patch mask, so mats float only in sheltered shallows).
fn duckweed_mats(seed: u64, salt: u64, x: f32, y: f32, chance: f32, ramp: &[Rgb; 3]) -> Option<Rgb> {
    let (cx, cy, ox, oy) = local(x, y, 28.0, 22.0);
    let h = hash2(seed ^ salt, cx, cy);
    if octet(h, 0) >= chance {
        return None;
    }
    let n = 4 + ((h >> 8) & 3) as u32;
    let mut col = None;
    for k in 0..n {
        let hk = roll(h, k);
        let bx = 14.0 + (octet(hk, 0) * 2.0 - 1.0) * 9.0;
        let by = 11.0 + (octet(hk, 8) * 2.0 - 1.0) * 7.0;
        let rx = 1.25 + octet(hk, 16) * 0.9;
        let ry = 1.05 + octet(hk, 24) * 0.75;
        let dx = ox - bx;
        let dy = oy - by;
        let rx2 = rx * rx;
        let ry2 = ry * ry;
        if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2 {
            // bright top, one step darker underside rim
            col = Some(ramp[if dy > 0.45 * ry { 1 } else { 2 }]);
        }
    }
    col
}

/// Tiny glint: a single sparkle pixel or a 5px plus, on sparse hashed cells.
#[allow(clippy::too_many_arguments)]
fn glint(
    seed: u64,
    salt: u64,
    x: f32,
    y: f32,
    cw: f32,
    ch: f32,
    chance: f32,
    pal: &BedPalette,
) -> Option<Rgb> {
    let (cx, cy, ox, oy) = local(x, y, cw, ch);
    let h = hash2(seed ^ salt, cx, cy);
    if octet(h, 0) >= chance {
        return None;
    }
    let gx = 2.0 + ifloor(octet(h, 8) * (cw - 4.0)) as f32;
    let gy = 2.0 + ifloor(octet(h, 16) * (ch - 4.0)) as f32;
    let dx = (ox - gx).abs();
    let dy = (oy - gy).abs();
    let big = ((h >> 24) & 3) == 0;
    let hit = if big {
        dx + dy <= 2.05
    } else {
        dx <= 0.55 && dy <= 0.55
    };
    if hit { Some(pal.glint) } else { None }
}

// ---------------------------------------------------------------------------------------
// Plants
// ---------------------------------------------------------------------------------------

/// Blade-tuft configuration.
#[derive(Clone, Copy)]
struct Blades<'a> {
    n: u32,
    min_h: f32,
    max_h: f32,
    spread: f32,
    w: f32,
    ramp: &'a [Rgb; 3],
    /// Optional second ramp for every other blade (fern fronds, sea lettuce ribbons).
    alt: Option<&'a [Rgb; 3]>,
}

/// A tuft of curving blades growing up-screen from `(bx, by)`. Returns the topmost blade
/// pixel colour (later blades overlay earlier ones).
#[inline]
fn tuft(px: f32, py: f32, bx: f32, by: f32, h: u64, cfg: &Blades<'_>) -> Option<Rgb> {
    let reach = cfg.spread * 2.4 + cfg.w + 2.0;
    if px < bx - reach || px > bx + reach || py > by + 2.2 || py < by - cfg.max_h - 1.8 {
        return None;
    }
    let mut col = None;
    for k in 0..cfg.n {
        let hk = roll(h, k);
        let ox = (octet(hk, 0) * 2.0 - 1.0) * cfg.spread;
        let oy = (octet(hk, 8) * 2.0 - 1.0) * 1.5;
        let bh = cfg.min_h + (cfg.max_h - cfg.min_h) * octet(hk, 16);
        let lean = (octet(hk, 24) * 2.0 - 1.0) * (cfg.spread * 0.8);
        let curve = (octet(hk, 32) * 2.0 - 1.0) * (cfg.spread * 0.55);
        let bw = cfg.w * (0.8 + 0.45 * octet(hk, 40));
        if let Some((t, side)) = blade(px, py, bx + ox, by + oy, bh, lean, curve, bw) {
            let ramp = match cfg.alt {
                Some(alt) if (k & 1) == 1 => alt,
                _ => cfg.ramp,
            };
            col = Some(ramp[blade_tone(t, side)]);
        }
    }
    col
}

/// Cress tuft (creek): thin stems fanning from one root, each tipped with a round leaflet.
fn cress_tuft(seed: u64, salt: u64, x: f32, y: f32, chance: f32, pal: &BedPalette) -> Option<Rgb> {
    let (cx, cy, ox, oy) = local(x, y, 30.0, 24.0);
    let h = hash2(seed ^ salt, cx, cy);
    if octet(h, 0) >= chance {
        return None;
    }
    let bx = 13.0 + octet(h, 8) * 5.0;
    let by = 14.0 + octet(h, 16) * 5.0;
    if (ox - bx).abs() > 12.6 || oy > by + 1.6 || oy < by - 13.2 {
        return None;
    }
    let n = 4 + ((h >> 24) % 3) as u32;
    let mut col = None;
    for k in 0..n {
        let hk = roll(h, k);
        let d = 8 + ((octet(hk, 0) * 7.0) as usize); // dirs 8..14: left → up → up-right
        let (ux, uy) = DIR16[d & 15];
        let len = 5.0 + octet(hk, 8) * 4.0;
        let tip_x = bx + ux * len;
        let tip_y = by + uy * len;
        if let Some(hit) = capsule(ox, oy, bx, by, ux, uy, len, 1.0, 0.75) {
            col = Some(pal.plant[if hit.side < -0.15 { 2 } else { 0 }]);
        }
        let lr = 1.9 + octet(hk, 16) * 0.8;
        if let Some(tone) = soft_blob(ox, oy, tip_x, tip_y, lr, lr * 0.86, 0.22, -0.42) {
            col = Some(pal.plant[tone]);
        }
    }
    col
}

/// Wrack + dry dune-grass wisp (beach): dried leaf lobes with a few short straw blades.
fn wrack_tuft(seed: u64, salt: u64, x: f32, y: f32, chance: f32, pal: &BedPalette) -> Option<Rgb> {
    let (cx, cy, ox, oy) = local(x, y, 28.0, 22.0);
    let h = hash2(seed ^ salt, cx, cy);
    if octet(h, 0) >= chance {
        return None;
    }
    let bx = 10.0 + octet(h, 8) * 8.0;
    let by = 14.0 + octet(h, 16) * 4.0;
    let mut col = None;
    for k in 0..2 {
        let hk = roll(h, k + 8);
        let lx = bx - 5.0 + octet(hk, 0) * 10.0;
        let ly = by - 2.0 + octet(hk, 8) * 2.0;
        let rx = 2.4 + octet(hk, 16) * 1.2;
        let ry = 1.2 + octet(hk, 24) * 0.5;
        if let Some(c) = leaf_blob(ox, oy, lx, ly, rx, ry, &pal.leaf) {
            col = Some(c);
        }
    }
    let cfg = Blades {
        n: 3,
        min_h: 4.0,
        max_h: 8.0,
        spread: 3.0,
        w: 1.7,
        ramp: &pal.plant_alt,
        alt: None,
    };
    if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
        col = Some(c);
    }
    col
}

/// Reed / sedge stubble: upright short stems in dry stem (`wood`) and sedge (`plant_alt`)
/// tones, with a rare small seed-head oval when `heads` is set.
#[allow(clippy::too_many_arguments)]
fn reed_clump(
    px: f32,
    py: f32,
    bx: f32,
    by: f32,
    h: u64,
    n: u32,
    min_h: f32,
    max_h: f32,
    spread: f32,
    heads: bool,
    pal: &BedPalette,
) -> Option<Rgb> {
    let reach = spread + 4.6;
    if px < bx - reach || px > bx + reach || py > by + 1.8 || py < by - max_h - 3.0 {
        return None;
    }
    let mut col = None;
    let mut head_col = None;
    for k in 0..n {
        let hk = roll(h, k);
        let ox = (octet(hk, 0) * 2.0 - 1.0) * spread;
        let bh = min_h + (max_h - min_h) * octet(hk, 8);
        let lean = (octet(hk, 16) * 2.0 - 1.0) * 1.4;
        let curve = (octet(hk, 24) * 2.0 - 1.0) * 0.7;
        let stem_ramp = if (hk >> 32).is_multiple_of(3) {
            &pal.wood
        } else {
            &pal.plant_alt
        };
        if let Some((t, side)) = blade(px, py, bx + ox, by, bh, lean, curve, 1.6) {
            let tone = if side < -0.25 || t > 0.90 {
                2
            } else if side > 0.30 {
                0
            } else {
                1
            };
            col = Some(stem_ramp[tone]);
        }
        // Rare small seed head (1 in 8 stems) — a quiet rust speck, not a flower.
        if heads && ((hk >> 33) & 7) == 0 {
            let hx = bx + ox + lean + curve;
            let hy = by - bh + 1.0;
            if let Some((nx, ny)) = ellipse(px, py, hx, hy, 1.5, 2.1) {
                let lit = -(nx * 0.7 + ny);
                let tone = if lit > 0.20 {
                    2
                } else if lit > -0.30 {
                    1
                } else {
                    0
                };
                head_col = Some(pal.accent[tone]);
            }
        }
    }
    if head_col.is_some() { head_col } else { col }
}

/// Cattail clump: 2–3 thin olive stems, each topped with a small rust seed head (6–9 px
/// tall including head), plus a couple of short sedge blades at the base. Quiet grouped
/// marsh motif, never a flower field.
fn cattail_clump(px: f32, py: f32, bx: f32, by: f32, h: u64, pal: &BedPalette) -> Option<Rgb> {
    if px < bx - 11.0 || px > bx + 11.0 || py > by + 2.0 || py < by - 14.5 {
        return None;
    }
    let n = 2 + ((h >> 8) & 1) as u32;
    let mut col = None;
    let mut head_col = None;
    for k in 0..n {
        let hk = roll(h, k);
        let ox = (octet(hk, 0) * 2.0 - 1.0) * 4.2;
        let bh = 6.0 + octet(hk, 8) * 4.0;
        let lean = (octet(hk, 16) * 2.0 - 1.0) * 1.0;
        let curve = (octet(hk, 24) * 2.0 - 1.0) * 0.5;
        if let Some((t, side)) = blade(px, py, bx + ox, by, bh, lean, curve, 1.5) {
            let tone = if side < -0.25 || t > 0.90 {
                2
            } else if side > 0.30 {
                0
            } else {
                1
            };
            col = Some(pal.plant_alt[tone]);
        }
        // rust seed head: small vertical oval at the stem tip (≈3 px wide, 5 px tall)
        let hx = bx + ox + lean + curve;
        let hy = by - bh + 1.4;
        let hdx = px - hx;
        let hdy = py - hy;
        let hx2 = 1.55 * 1.55;
        let hy2 = 2.6 * 2.6;
        if hdx * hdx / hx2 + hdy * hdy / hy2 <= 1.0 {
            let lit = -hdx / 1.55 - hdy / 2.6;
            let tone = if lit > 0.45 {
                3
            } else if lit > -0.25 {
                2
            } else {
                1
            };
            head_col = Some(pal.accent[tone]);
        }
        // short dark collar under the head
        if (hdx.abs() < 0.8) && hdy > 1.8 && hdy < 3.0 {
            head_col = Some(pal.accent[0]);
        }
    }
    // 2 short sedge blades at the base
    let cfg = Blades {
        n: 2,
        min_h: 3.5,
        max_h: 6.0,
        spread: 2.6,
        w: 1.7,
        ramp: &pal.plant_alt,
        alt: None,
    };
    if let Some(c) = tuft(px, py, bx, by, roll(h, 9), &cfg) {
        col = Some(c);
    }
    if head_col.is_some() { head_col } else { col }
}

// ---------------------------------------------------------------------------------------
// Roots, logs
// ---------------------------------------------------------------------------------------

/// Radial root tangle: `n` thick roots (two tapered capsule segments each, bending outward)
/// around a lit central knob, with 1px umber contours. Used for the heavier tree roots of
/// swamp / oasis / cenote and marsh clumps. Each capsule is single-pass.
#[allow(clippy::too_many_arguments)]
fn root_tangle(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    h: u64,
    n: u32,
    min_len: f32,
    max_len: f32,
    r0: f32,
    r1: f32,
    ramp: &[Rgb; 3],
    knob_r: f32,
    knob_ramp: &[Rgb; 3],
    pal: &BedPalette,
) -> Option<Rgb> {
    let reach = max_len + r0 + 1.4;
    if (px - cx).abs() > reach || (py - cy).abs() > reach {
        return None;
    }
    let mut inner: Option<Rgb> = None;
    let mut outer = false;
    let dir0 = (octet(h, 0) * 16.0) as usize;
    let step = (16 / n.max(1)) as usize;
    for k in 0..n {
        let hk = roll(h, 24 + k);
        let jitter = ((h >> (16 + ((k as usize) & 7))) & 1) as usize;
        let d_a = (dir0 + (k as usize) * step + jitter) & 15;
        let (ux, uy) = DIR16[d_a];
        let total = min_len + (max_len - min_len) * octet(hk, 0);
        let l1 = total * (0.42 + 0.16 * octet(hk, 8));
        let l2 = total - l1;
        let bend = 1 + ((octet(hk, 16) * 3.0) as usize);
        let d_b = if (hk >> 24) & 1 == 0 {
            (d_a + bend) & 15
        } else {
            (d_a + 16 - bend) & 15
        };
        let (ux2, uy2) = DIR16[d_b];
        let rm = r0 + (r1 - r0) * 0.42;
        let mx = cx + ux * l1;
        let my = cy + uy * l1;
        let a: Option<BandHit> = capsule_band(px, py, cx, cy, ux, uy, l1, r0, rm);
        let b: Option<BandHit> = capsule_band(px, py, mx, my, ux2, uy2, l2, rm, r1);
        let hit = match (a, b) {
            (Some(x), Some(y)) => {
                if x.inside || !y.inside { Some(x) } else { Some(y) }
            }
            (Some(x), None) => Some(x),
            (None, Some(y)) => Some(y),
            (None, None) => None,
        };
        if let Some(hit) = hit {
            if hit.inside {
                let tone = if hit.side < -0.28 {
                    2
                } else if hit.side > 0.30 {
                    0
                } else {
                    1
                };
                inner = Some(ramp[tone]);
            } else {
                outer = true;
            }
        }
    }
    // Knob sits on top of the root bases (division-free ellipse + outline ring).
    if knob_r > 0.0 {
        let kr = knob_r;
        let kry = knob_r * 0.88;
        let dx = px - cx;
        let dy = py - cy;
        let kx2 = kr * kr;
        let ky2 = kry * kry;
        if dx * dx * ky2 + dy * dy * kx2 <= kx2 * ky2 {
            let lit = -(dx * kry + dy * kr);
            let rxy = kr * kry;
            let tone = if lit > 0.35 * rxy {
                2
            } else if lit > -0.30 * rxy {
                1
            } else {
                0
            };
            return Some(knob_ramp[tone]);
        }
        let ox = kr + 1.05;
        let oy = kry + 1.05;
        if dx * dx * oy * oy + dy * dy * ox * ox <= ox * ox * oy * oy {
            return Some(pal.outline);
        }
    }
    if inner.is_some() {
        return inner;
    }
    if outer { Some(pal.outline) } else { None }
}

/// Lily-root bundle: a small dark rhizome knob with 3–4 thin, pale, bending roots fanning
/// mostly downward/sideways (plus an occasional short spur) — deliberately asymmetric and
/// cream/off-white, never a radial starfish. The knob carries a 1px umber contour; thin
/// roots get a flat deeper-cream rim instead of a heavy outline.
fn lily_roots(px: f32, py: f32, cx: f32, cy: f32, h: u64, pal: &BedPalette) -> Option<Rgb> {
    if (px - cx).abs() > 18.0 || (py - cy).abs() > 18.0 {
        return None;
    }
    let knee = (octet(h, 0) * 5.0) as usize; // fans start in the right/down/left arc
    let n = 3 + ((h >> 8) & 1) as u32; // 3–4 roots
    let step = (8 / n.max(1)) as usize;
    let mut inner: Option<Rgb> = None;
    let mut rim = false;
    for k in 0..n {
        let hk = roll(h, 16 + k);
        let jitter = ((h >> (12 + ((k as usize) & 3))) & 1) as usize;
        let d_a = (knee + (k as usize) * step + jitter) & 15;
        let (ux, uy) = DIR16[d_a];
        let total = 8.5 + octet(hk, 0) * 5.5;
        let l1 = total * (0.45 + 0.15 * octet(hk, 8));
        let l2 = total - l1;
        let bend = 1 + ((octet(hk, 16) * 2.0) as usize);
        let d_b = if (hk >> 24) & 1 == 0 {
            (d_a + bend) & 15
        } else {
            (d_a + 16 - bend) & 15
        };
        let (ux2, uy2) = DIR16[d_b];
        let mx = cx + ux * l1;
        let my = cy + uy * l1;
        let a: Option<BandHit> = capsule_band(px, py, cx, cy, ux, uy, l1, 1.55, 1.25);
        let b: Option<BandHit> = capsule_band(px, py, mx, my, ux2, uy2, l2, 1.25, 0.95);
        let hit = match (a, b) {
            (Some(x), Some(y)) => {
                if x.inside || !y.inside { Some(x) } else { Some(y) }
            }
            (Some(x), None) => Some(x),
            (None, Some(y)) => Some(y),
            (None, None) => None,
        };
        if let Some(hit) = hit {
            if hit.inside {
                // pale root tones: lit left/top edge brightest, underside the darker cream
                let tone = if hit.side < -0.15 {
                    2
                } else if hit.side > 0.35 {
                    0
                } else {
                    1
                };
                inner = Some(pal.accent[1 + tone]);
            } else {
                rim = true;
            }
        }
    }
    // Dark rhizome knob on top (wood tones + umber contour).
    let kr = 2.6 + octet(h, 12) * 0.6;
    let kry = kr * 0.86;
    let dx = px - cx;
    let dy = py - cy;
    let kx2 = kr * kr;
    let ky2 = kry * kry;
    if dx * dx * ky2 + dy * dy * kx2 <= kx2 * ky2 {
        let lit = -(dx * kry + dy * kr);
        let rxy = kr * kry;
        let tone = if lit > 0.30 * rxy {
            2
        } else if lit > -0.35 * rxy {
            1
        } else {
            0
        };
        return Some(pal.wood[tone]);
    }
    let ox = kr + 1.0;
    let oy = kry + 1.0;
    if dx * dx * oy * oy + dy * dy * ox * ox <= ox * ox * oy * oy {
        return Some(pal.outline);
    }
    if inner.is_some() {
        return inner;
    }
    if rim { Some(pal.accent[0]) } else { None }
}

/// Log / branch / driftwood piece: a near-horizontal tapered capsule with lit top plane,
/// shaded underside, end rings, a wavy bark grain line, optional hollow end, mossy cap and
/// short branch stubs. `dir_idx` should be 0 (flat), 15 (up-right ~22°) or 1 (down-right
/// ~22°). The body and each stub are evaluated once as inner + outline band.
#[allow(clippy::too_many_arguments)]
fn log_piece(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    half_len: f32,
    r: f32,
    dir_idx: usize,
    h: u64,
    ramp: &[Rgb; 3],
    pal: &BedPalette,
    hollow: bool,
    moss: Option<&[Rgb; 3]>,
    stubs: bool,
) -> Option<Rgb> {
    let (ux, uy) = DIR16[dir_idx & 15];
    let len = half_len * 2.0;
    let sx = cx - ux * half_len;
    let sy = cy - uy * half_len;
    let reach_x = half_len * ux.abs() + r + 1.5;
    let reach_y = half_len * uy.abs() + r * 2.9 + 1.8;
    if (px - cx).abs() > reach_x || (py - cy).abs() > reach_y {
        return None;
    }
    let mut col: Option<Rgb> = None;
    let mut outer = false;
    let mut body_shadow = false;
    if let Some(hit) = capsule_band(px, py, sx, sy, ux, uy, len, r * 0.82, r) {
        if hit.inside {
            let t = hit.t;
            let side = hit.side;
            let mut tone = if side < -0.36 {
                2
            } else if side > 0.38 {
                0
            } else {
                1
            };
            // wavy bark grain line through the body's mid tone
            let grain = side + 0.05 - 0.14 * wave(t * 4.5 + octet(h, 0) * 3.0);
            if grain.abs() < 0.07 && tone == 1 {
                tone = 0;
            }
            // cut-end rings
            if t > 0.90 {
                if side.abs() < 0.38 {
                    tone = 0;
                } else if side.abs() < 0.70 {
                    tone = 2;
                }
            } else if t < 0.10 && side.abs() < 0.38 {
                tone = 1;
            }
            let mut c = ramp[tone];
            // mossy top cap
            if let Some(m) = moss
                && side < -0.30 + 0.14 * wave(t * 6.0 + 0.4)
            {
                c = m[if side < -0.60 { 2 } else { 1 }];
            }
            // hollow end: dark opening in the right-hand cap
            if hollow && t > 0.78 {
                let ex = px - (sx + ux * len);
                let ey = py - (sy + uy * len);
                let along = ex * ux + ey * uy;
                let lat = ex * -uy + ey * ux;
                let ha = along / (0.48 * r);
                let hl = lat / (0.64 * r);
                if ha * ha + hl * hl <= 1.0 {
                    return Some(pal.outline);
                }
            }
            col = Some(c);
        } else {
            outer = true;
        }
    } else if capsule(px - 1.1, py - 1.5, sx, sy, ux, uy, len, r * 0.82, r).is_some() {
        // 1px deep-tone cast shadow hugging the lower-right of the log.
        body_shadow = true;
    }
    let mut stub_outer = false;
    if stubs {
        let stub_dirs = if (h >> 44) & 1 == 0 { [11usize, 13] } else { [13, 11] };
        for (k, &d) in stub_dirs.iter().enumerate() {
            let (dux, duy) = DIR16[d & 15];
            let at = if k == 0 { 0.34 } else { 0.66 };
            let bx = sx + ux * len * at;
            let by = sy + uy * len * at;
            let sl = r * (1.7 - 0.35 * k as f32);
            if let Some(hit) = capsule_band(px, py, bx, by, dux, duy, sl, 0.52 * r, 0.34 * r) {
                if hit.inside {
                    let tone = if hit.side < -0.28 {
                        2
                    } else if hit.side > 0.32 {
                        0
                    } else {
                        1
                    };
                    return Some(ramp[tone]);
                }
                stub_outer = true;
            }
        }
    }
    if col.is_some() {
        return col;
    }
    if outer || stub_outer {
        return Some(pal.outline);
    }
    if body_shadow {
        return Some(pal.stone[0]);
    }
    None
}

/// Mostly-horizontal log direction: 50% flat, 25% up-right, 25% down-right (±22.5°).
#[inline]
fn log_dir(h: u64) -> usize {
    match (h >> 40) & 3 {
        0 | 1 => 0,
        2 => 15,
        _ => 1,
    }
}

// ---------------------------------------------------------------------------------------
// Marine critters & reef pieces
// ---------------------------------------------------------------------------------------

/// Branching coral: vertical trunk with 3–4 angled child branches and occasional sub-tips,
/// accent ramp with lit/shaded sides, 1px umber contour. Each capsule is single-pass.
#[allow(clippy::too_many_arguments)]
fn coral_branch(
    px: f32,
    py: f32,
    base_x: f32,
    base_y: f32,
    h: u64,
    scale: f32,
    pal: &BedPalette,
) -> Option<Rgb> {
    let len0 = (8.5 + octet(h, 0) * 3.0) * scale;
    let reach_y = len0 + 10.0 * scale + 4.5;
    if py > base_y + 3.6 * scale
        || py < base_y - reach_y
        || (px - base_x).abs() > 12.0 * scale + 3.0
    {
        return None;
    }
    let mut inner: Option<Rgb> = None;
    let mut outer = false;
    let r_tr = 2.6 * scale;
    // trunk (grows up-screen: dir 12)
    if let Some(hit) = capsule_band(px, py, base_x, base_y, 0.0, -1.0, len0, r_tr, r_tr * 0.78) {
        if hit.inside {
            inner = Some(accent_branch_tone(pal, hit.t, hit.side));
        } else {
            outer = true;
        }
    }
    let nb = 3 + ((h >> 4) & 1) as usize;
    for k in 0..nb {
        let hk = roll(h, k as u32 + 1);
        let d = match k {
            0 => 11,
            1 => 13,
            2 => 10,
            _ => 14,
        };
        let (ux, uy) = DIR16[d];
        let at = 0.30 + 0.20 * k as f32 + 0.08 * octet(hk, 0);
        let ax = base_x;
        let ay = base_y - len0 * at.min(0.92);
        let blen = (4.8 + 3.6 * octet(hk, 8)) * scale;
        let r_b = 1.7 * scale;
        if let Some(hit) = capsule_band(px, py, ax, ay, ux, uy, blen, r_b, r_b * 0.55) {
            if hit.inside {
                inner = Some(accent_branch_tone(pal, hit.t * 0.5 + 0.4, hit.side));
            } else {
                outer = true;
            }
        }
        // sub-tip on alternating branches
        if k & 1 == 0 || octet(hk, 16) < 0.5 {
            let (ux2, uy2) = DIR16[(d + if k & 1 == 0 { 1 } else { 15 }) & 15];
            let tx = ax + ux * blen * 0.7;
            let ty = ay + uy * blen * 0.7;
            let sl = blen * 0.55;
            if let Some(hit) = capsule_band(px, py, tx, ty, ux2, uy2, sl, r_b * 0.68, r_b * 0.36) {
                if hit.inside {
                    inner = Some(accent_branch_tone(pal, 0.85, hit.side));
                } else {
                    outer = true;
                }
            }
        }
    }
    if inner.is_some() {
        return inner;
    }
    if outer { Some(pal.outline) } else { None }
}

#[inline]
fn accent_branch_tone(pal: &BedPalette, t: f32, side: f32) -> Rgb {
    let tone = if side < -0.30 || (t > 0.84 && side < 0.25) {
        3
    } else if side > 0.34 {
        if side > 0.74 { 0 } else { 1 }
    } else {
        2
    };
    pal.accent[tone]
}

/// Brain coral blob: accent ramp with hard-stepped meandering groove bands and 1px umber
/// contour.
fn coral_blob(px: f32, py: f32, cx: f32, cy: f32, r: f32, h: u64, pal: &BedPalette) -> Option<Rgb> {
    let dx = px - cx;
    let dy = py - cy;
    let reach = r + 1.4;
    if dx.abs() > reach || dy.abs() > reach {
        return None;
    }
    let rx = r;
    let ry = r * 0.82;
    let e = (dx / rx) * (dx / rx) + (dy / ry) * (dy / ry);
    if e > 1.0 {
        let ox = rx + 1.1;
        let oy = ry + 1.1;
        if (dx / ox) * (dx / ox) + (dy / oy) * (dy / oy) <= 1.0 {
            return Some(pal.outline);
        }
        return None;
    }
    let lit = -(dx + dy) / (rx + ry);
    let mut tone = if lit > 0.26 {
        3
    } else if lit > -0.05 {
        2
    } else if lit > -0.42 {
        1
    } else {
        0
    };
    let groove = wave(
        (dx * 0.55 + dy * 0.83) * 0.16
            + 0.45 * wave((dx * 0.83 - dy * 0.55) * 0.11 + octet(h, 0) * 5.0),
    );
    if groove > 0.46 && tone > 1 {
        tone -= 1;
    } else if groove < -0.58 && tone < 3 && lit > -0.12 {
        tone += 1;
    }
    Some(pal.accent[tone])
}

/// Anemone flower: two rings of short tentacle capsules around a lit centre disc, with umber
/// contour. Body uses the palette's anemone ramp (`wood`, magenta/pink in the tide-pool
/// palette) with pale cream tips (`accent[3]`). Each tentacle is single-pass; the centre
/// disc is division-free.
fn anemone(px: f32, py: f32, cx: f32, cy: f32, h: u64, r: f32, pal: &BedPalette) -> Option<Rgb> {
    let reach = r + 4.0;
    if (px - cx).abs() > reach || (py - cy).abs() > reach {
        return None;
    }
    let dir0 = (octet(h, 0) * 16.0) as usize;
    let mut inner: Option<Rgb> = None;
    let mut outer = false;
    for ring in 0..2usize {
        for k in 0..8usize {
            let d = (dir0 + k * 2 + ring) & 15;
            let (ux, uy) = DIR16[d];
            let hk = roll(h, (ring * 8 + k) as u32);
            let len = if ring == 0 {
                r * (0.72 + 0.28 * octet(hk, 0))
            } else {
                r * (0.38 + 0.22 * octet(hk, 0))
            };
            let ax = cx + ux * 1.4;
            let ay = cy + uy * 1.4;
            if let Some(hit) = capsule_band(px, py, ax, ay, ux, uy, len, 1.55, 1.15) {
                if hit.inside {
                    // Magenta/pink body (`wood` carries the anemone ramp in the tide-pool
                    // palette, where it is otherwise unused) with pale cream tips.
                    let tone = if hit.t > 0.18 { 2 } else { 1 };
                    let mut c = if hit.t > 0.64 {
                        pal.accent[3]
                    } else {
                        pal.wood[tone.min(2)]
                    };
                    if c != pal.accent[3] && hit.side > 0.42 && hit.t > 0.20 {
                        c = pal.wood[tone.saturating_sub(1)];
                    }
                    inner = Some(c);
                } else {
                    outer = true;
                }
            }
        }
    }
    // centre disc on top (division-free)
    let dx = px - cx;
    let dy = py - cy;
    let rx = 3.0;
    let ry = 2.7;
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2 {
        let lit = -(dx * ry + dy * rx);
        let rxy = rx * ry;
        let tone = if lit > 0.30 * rxy {
            2
        } else if lit > -0.30 * rxy {
            1
        } else {
            0
        };
        return Some(pal.wood[tone]);
    }
    let ox = rx + 1.05;
    let oy = ry + 1.05;
    if dx * dx * oy * oy + dy * dy * ox * ox <= ox * ox * oy * oy {
        return Some(pal.outline);
    }
    if inner.is_some() {
        return inner;
    }
    if outer { Some(pal.outline) } else { None }
}

// ---------------------------------------------------------------------------------------
// Tarn bits
// ---------------------------------------------------------------------------------------

/// Pine cone: ribbed oval in the accent ramp with scale rows and 1px umber contour.
fn pine_cone(px: f32, py: f32, cx: f32, cy: f32, r: f32, pal: &BedPalette) -> Option<Rgb> {
    let rx = r;
    let ry = r * 1.3;
    let dx = px - cx;
    let dy = py - cy;
    if dx.abs() > rx + 1.3 || dy.abs() > ry + 1.3 {
        return None;
    }
    let e = (dx / rx) * (dx / rx) + (dy / ry) * (dy / ry);
    if e > 1.0 {
        let ox = rx + 1.05;
        let oy = ry + 1.05;
        if (dx / ox) * (dx / ox) + (dy / oy) * (dy / oy) <= 1.0 {
            return Some(pal.outline);
        }
        return None;
    }
    let lit = -(dx + dy) / (rx + ry + 1.0);
    let mut tone = if lit > 0.28 {
        3
    } else if lit > -0.06 {
        2
    } else if lit > -0.42 {
        1
    } else {
        0
    };
    // overlapping scales: brick-offset rows
    let row = ifloor(dy * 0.42);
    let off = if row & 1 == 0 { 0.0 } else { 0.5 };
    let col = ifloor(dx * 0.40 + off);
    if (col & 1) == 0 && tone > 1 {
        tone -= 1;
    }
    Some(pal.accent[tone])
}

/// Fan of pine needles: thin capsules fanning up-screen from a small base, `plant_alt` ramp.
#[allow(clippy::too_many_arguments)]
fn needles(
    px: f32,
    py: f32,
    bx: f32,
    by: f32,
    h: u64,
    n: u32,
    len: f32,
    pal: &BedPalette,
) -> Option<Rgb> {
    let reach = len * 1.25 + 2.5;
    if px < bx - reach || px > bx + reach || py > by + 2.2 || py < by - reach {
        return None;
    }
    let mut col = None;
    for k in 0..n {
        let hk = roll(h, k);
        let d = 9 + ((octet(hk, 0) * 7.0) as usize); // dirs 9..15: left-up → up → right-up
        let (ux, uy) = DIR16[d & 15];
        let l = len * (0.7 + 0.5 * octet(hk, 8));
        let ex = bx + (octet(hk, 16) * 2.0 - 1.0) * 1.2;
        let ey = by + (octet(hk, 24) * 2.0 - 1.0) * 0.8;
        if let Some(hit) = capsule(px, py, ex, ey, ux, uy, l, 1.05, 0.70) {
            let tone = if hit.side < -0.20 {
                2
            } else if hit.side > 0.35 {
                0
            } else {
                1
            };
            col = Some(pal.plant_alt[tone]);
        }
    }
    col
}

// ---------------------------------------------------------------------------------------
// Per-family detail stacks (topmost layer first)
// ---------------------------------------------------------------------------------------

/// Riverbed: rare sunken branch → leaf drifts → green waterweed tufts (no glint sparkles;
/// the flowing water surface supplies the only highlights).
pub(crate) fn riverbed(seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD001_0000;
    let q = quiet(depth);
    {
        let (cx, cy, ox, oy) = local(x, y, 100.0, 62.0);
        let h = hash2(seed ^ (S | 2), cx, cy);
        if depth <= 0.26 && octet(h, 0) < 0.22 {
            let fx = 33.0 + octet(h, 8) * 34.0;
            let fy = 26.0 + octet(h, 16) * 10.0;
            let hl = 20.0 + octet(h, 24) * 6.0;
            let r = 3.4 + octet(h, 32) * 1.0;
            if let Some(c) = log_piece(ox, oy, fx, fy, hl, r, log_dir(h), h, &pal.wood, pal, false, None, true) {
                return Some(c);
            }
        }
    }
    let drift = drift_mask(rnd, patch, x, y);
    if let Some(c) = leaf_litter(seed, S | 3, x, y, 20.0, 14.0, gated(0.56 * q, drift, 0.05), &pal.leaf) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 42.0, 34.0);
        let h = hash2(seed ^ (S | 5), cx, cy);
        if octet(h, 0) < gated(0.78 * q, mask_of(patch, 0.06), 0.06) {
            let bx = 14.0 + octet(h, 8) * 14.0;
            let by = 20.0 + octet(h, 16) * 11.0;
            let n = 4 + ((h >> 24) & 3) as u32;
            let cfg = Blades {
                n,
                min_h: 8.0,
                max_h: 14.0,
                spread: 5.0,
                w: 2.3,
                ramp: &pal.plant,
                alt: None,
            };
            if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
                return Some(c);
            }
        }
    }
    None
}

/// Creekbed: glint → rare small twig → leaf drifts → round-leaf cress tufts.
pub(crate) fn creekbed(seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD002_0000;
    let q = quiet(depth);
    if let Some(c) = glint(seed, S | 1, x, y, 27.0, 23.0, 0.12, pal) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 46.0, 28.0);
        let h = hash2(seed ^ (S | 2), cx, cy);
        if depth <= 0.26 && octet(h, 0) < 0.09 {
            let fx = 16.0 + octet(h, 8) * 14.0;
            let fy = 13.0 + octet(h, 16) * 2.0;
            let hl = 6.0 + octet(h, 24) * 3.5;
            let r = 1.3 + octet(h, 32) * 0.5;
            if let Some(c) = log_piece(ox, oy, fx, fy, hl, r, log_dir(h), h, &pal.wood, pal, false, None, false) {
                return Some(c);
            }
        }
    }
    let drift = drift_mask(rnd, patch, x, y);
    if let Some(c) = leaf_litter(seed, S | 3, x, y, 20.0, 14.0, gated(0.48 * q, drift, 0.05), &pal.leaf) {
        return Some(c);
    }
    if let Some(c) = cress_tuft(seed, S | 4, x, y, gated(0.64 * q, mask_of(patch, 0.05), 0.07), pal) {
        return Some(c);
    }
    None
}

/// Pond floor: glint → duckweed mats → leaf drifts → lily-root bundles → rare twig →
/// waterweed tufts.
pub(crate) fn pondfloor(seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD003_0000;
    let q = quiet(depth);
    if let Some(c) = glint(seed, S | 1, x, y, 33.0, 28.0, 0.08, pal) {
        return Some(c);
    }
    if let Some(c) = duckweed_mats(seed, S | 2, x, y, gated(0.66 * q, mask_of(patch, 0.10), 0.05), &pal.plant) {
        return Some(c);
    }
    let drift = drift_mask(rnd, patch, x, y);
    if let Some(c) = leaf_litter(seed, S | 3, x, y, 20.0, 14.0, gated(0.42 * q, drift, 0.05), &pal.leaf) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 70.0, 58.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if octet(h, 0) < gated(0.34 * q, mask_of(patch, 0.02), 0.05) {
            let fx = 18.0 + octet(h, 8) * 34.0;
            let fy = 18.0 + octet(h, 16) * 22.0;
            if let Some(c) = lily_roots(ox, oy, fx, fy, h, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 56.0, 34.0);
        let h = hash2(seed ^ (S | 5), cx, cy);
        if depth <= 0.26 && octet(h, 0) < 0.06 {
            let fx = 16.0 + octet(h, 8) * 24.0;
            let fy = 12.0 + octet(h, 16) * 10.0;
            let hl = 8.0 + octet(h, 24) * 4.0;
            let r = 1.4 + octet(h, 32) * 0.5;
            if let Some(c) = log_piece(ox, oy, fx, fy, hl, r, log_dir(h), h, &pal.wood, pal, false, None, false) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 42.0, 34.0);
        let h = hash2(seed ^ (S | 6), cx, cy);
        if octet(h, 0) < gated(0.66 * q, mask_of(patch, 0.05), 0.06) {
            let bx = 14.0 + octet(h, 8) * 14.0;
            let by = 20.0 + octet(h, 16) * 11.0;
            let n = 5 + ((h >> 24) & 3) as u32;
            let cfg = Blades {
                n,
                min_h: 8.0,
                max_h: 14.0,
                spread: 5.0,
                w: 2.3,
                ramp: &pal.plant,
                alt: None,
            };
            if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
                return Some(c);
            }
        }
    }
    None
}

/// Alpine tarn: glint → pine cones → needle sprays → sparse cold waterweed (all clustered).
pub(crate) fn tarnbed(seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD004_0000;
    let q = quiet(depth);
    if let Some(c) = glint(seed, S | 1, x, y, 30.0, 26.0, 0.10, pal) {
        return Some(c);
    }
    let drift = drift_mask(rnd, patch, x, y);
    {
        let (cx, cy, ox, oy) = local(x, y, 24.0, 20.0);
        let h = hash2(seed ^ (S | 2), cx, cy);
        if octet(h, 0) < gated(0.28 * q, drift, 0.06) {
            let fx = 6.0 + octet(h, 8) * 12.0;
            let fy = 6.0 + octet(h, 16) * 8.0;
            let r = 2.5 + octet(h, 24) * 1.0;
            if let Some(c) = pine_cone(ox, oy, fx, fy, r, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 22.0, 18.0);
        let h = hash2(seed ^ (S | 3), cx, cy);
        if octet(h, 0) < gated(0.54 * q, drift, 0.08) {
            let bx = 9.5 + octet(h, 8) * 3.0;
            let by = 11.0 + octet(h, 16) * 2.0;
            let n = 4 + ((h >> 24) & 1) as u32;
            if let Some(c) = needles(ox, oy, bx, by, h, n, 5.6, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 42.0, 34.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if octet(h, 0) < gated(0.55 * q, mask_of(patch, 0.08), 0.05) {
            let bx = 16.0 + octet(h, 8) * 10.0;
            let by = 23.0 + octet(h, 16) * 7.0;
            let n = 3 + ((h >> 24) & 1) as u32;
            let cfg = Blades {
                n,
                min_h: 5.0,
                max_h: 10.0,
                spread: 4.0,
                w: 2.0,
                ramp: &pal.plant,
                alt: None,
            };
            if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
                return Some(c);
            }
        }
    }
    None
}

/// Swamp bed: duckweed mats → decayed leaf drifts → bog-iron nodules → root tangles →
/// drowned hollow log.
pub(crate) fn swampbed(seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD005_0000;
    let q = quiet(depth);
    if let Some(c) = duckweed_mats(seed, S | 1, x, y, gated(0.46 * q, mask_of(patch, 0.02), 0.05), &pal.plant) {
        return Some(c);
    }
    let drift = drift_mask(rnd, patch, x, y);
    if let Some(c) = leaf_litter(seed, S | 2, x, y, 20.0, 14.0, gated(0.42 * q, drift, 0.06), &pal.leaf) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 30.0, 22.0);
        let h = hash2(seed ^ (S | 3), cx, cy);
        if octet(h, 0) < gated(0.42 * q, mask_of(patch, 0.10), 0.05) {
            let n = 1 + ((h >> 8) & 1) as u32;
            let mut col = None;
            let mut any_outer = false;
            for k in 0..n {
                let hk = roll(h, k);
                let fx = 6.0 + octet(hk, 0) * 18.0;
                let fy = 6.0 + octet(hk, 8) * 10.0;
                let r = 2.0 + octet(hk, 16) * 1.4;
                let dx = ox - fx;
                let dy = oy - fy;
                let rx = r;
                let ry = r * 0.86;
                let rx2 = rx * rx;
                let ry2 = ry * ry;
                if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2 {
                    let lit = -(dx * ry + dy * rx);
                    let rxy = rx * ry;
                    let tone = if lit > 0.32 * rxy {
                        3
                    } else if lit > -0.12 * rxy {
                        2
                    } else if lit > -0.55 * rxy {
                        1
                    } else {
                        0
                    };
                    col = Some(pal.accent[tone]);
                } else {
                    let oxr = rx + 1.05;
                    let oyr = ry + 1.05;
                    let ox2 = oxr * oxr;
                    let oy2 = oyr * oyr;
                    if dx * dx * oy2 + dy * dy * ox2 <= ox2 * oy2 {
                        any_outer = true;
                    }
                }
            }
            if col.is_some() {
                return col;
            }
            if any_outer {
                return Some(pal.outline);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 96.0, 70.0);
        let h = hash2(seed ^ (S | 5), cx, cy);
        if octet(h, 0) < gated(0.34 * q, mask_of(patch, 0.0), 0.06) {
            let fx = 32.0 + octet(h, 8) * 32.0;
            let fy = 32.0 + octet(h, 16) * 6.0;
            if let Some(c) = root_tangle(
                ox, oy, fx, fy, h, 4, 16.0, 26.0, 3.8, 1.8, &pal.wood, 5.6, &pal.wood, pal,
            ) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 126.0, 80.0);
        let h = hash2(seed ^ (S | 6), cx, cy);
        if depth <= 0.26 && octet(h, 0) < 0.20 {
            let fx = 42.0 + octet(h, 8) * 42.0;
            let fy = 36.0 + octet(h, 16) * 8.0;
            let hl = 26.0 + octet(h, 24) * 6.0;
            let r = 6.0 + octet(h, 32) * 1.2;
            if let Some(c) = log_piece(
                ox,
                oy,
                fx,
                fy,
                hl,
                r,
                log_dir(h),
                h,
                &pal.wood,
                pal,
                true,
                Some(&pal.moss),
                true,
            ) {
                return Some(c);
            }
        }
    }
    None
}

/// Marsh bed: pool-gated puddle glints → clustered sedge stubble → sparse waterweed
/// sprouts → rare root clumps. Mostly flat mud between them.
pub(crate) fn marshbed(seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD006_0000;
    let q = quiet(depth);
    // Must match the pool field in `ground::marshbed` so glints only sit in wet pools.
    let pool = wave(y * (1.0 / 34.0) + wave(x * (1.0 / 84.0) + octet(rnd, 0) * 7.0 + 0.3) * 0.18
        + octet(rnd, 0) * 2.0) * 0.55
        + patch * 0.62;
    let wet = smooth01((pool - 0.40) * 3.5 + 0.5);
    if let Some(c) = glint(seed, S | 1, x, y, 20.0, 16.0, 0.30 * wet * q, pal) {
        return Some(c);
    }
    let ph = octet(rnd, 32);
    let aux = wave(x * (1.0 / 112.0) + y * (1.0 / 52.0) + ph * 4.0);
    let reed_mask = smooth01((aux + patch * 0.35) * 1.5 + 0.1);
    {
        // Cattail clumps: thin olive stems + rust seed heads (6–9px) grouped in the sedge beds.
        let (cx, cy, ox, oy) = local(x, y, 40.0, 32.0);
        let h = hash2(seed ^ (S | 5), cx, cy);
        if octet(h, 0) < gated(0.42 * q, reed_mask, 0.02) {
            let bx = 13.0 + octet(h, 8) * 14.0;
            let by = 22.0 + octet(h, 16) * 6.0;
            if let Some(c) = cattail_clump(ox, oy, bx, by, h, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 32.0, 26.0);
        let h = hash2(seed ^ (S | 2), cx, cy);
        if octet(h, 0) < gated(0.88 * q, reed_mask, 0.05) {
            let bx = 10.0 + octet(h, 8) * 11.0;
            let by = 19.0 + octet(h, 16) * 5.0;
            let n = 5 + ((h >> 24) & 1) as u32;
            if let Some(c) = reed_clump(ox, oy, bx, by, h, n, 5.0, 12.0, 4.6, false, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 30.0, 26.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if octet(h, 0) < gated(0.36 * q, mask_of(patch, 0.05), 0.04) {
            let bx = 11.0 + octet(h, 8) * 8.0;
            let by = 15.0 + octet(h, 16) * 7.0;
            let n = 2 + ((h >> 24) & 1) as u32;
            let cfg = Blades {
                n,
                min_h: 4.0,
                max_h: 8.0,
                spread: 3.0,
                w: 1.9,
                ramp: &pal.plant,
                alt: None,
            };
            if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 46.0, 36.0);
        let h = hash2(seed ^ (S | 3), cx, cy);
        if octet(h, 0) < 0.07 {
            let fx = 15.0 + octet(h, 8) * 16.0;
            let fy = 15.0 + octet(h, 16) * 6.0;
            if let Some(c) = root_tangle(
                ox, oy, fx, fy, h, 4, 6.0, 10.0, 2.2, 1.1, &pal.wood, 2.8, &pal.wood, pal,
            ) {
                return Some(c);
            }
        }
    }
    None
}

/// Beach shore: wet-margin swash glints → shell-hash drift beds → clustered shells →
/// rare starfish → wrack wisps → rare driftwood.
pub(crate) fn beachshore(
    seed: u64,
    rnd: u64,
    patch: f32,
    x: f32,
    y: f32,
    depth: f32,
    pal: &BedPalette,
) -> Option<Rgb> {
    const S: u64 = 0xD007_0000;
    let q = quiet(depth);
    if depth < 0.08
        && let Some(c) = glint(seed, S | 1, x, y, 14.0, 11.0, 0.10, pal)
    {
        return Some(c);
    }
    let drift = drift_mask(rnd, patch, x, y);
    if let Some(c) = shell_hash_beds(seed, S | 2, x, y, gated(0.56 * q, drift, 0.04), 0.10, pal) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 26.0, 20.0);
        let h = hash2(seed ^ (S | 3), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.34 * q, drift, 0.03) {
            let fx = 7.0 + octet(h, 8) * 12.0;
            let fy = 5.0 + octet(h, 16) * 10.0;
            let r = 2.8 + octet(h, 24) * 1.0;
            let kind = ((h >> 32) % 3) as usize;
            if let Some(c) = shell(ox, oy, fx, fy, r, kind, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 84.0, 64.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.30 * q, drift, 0.02) {
            let fx = 8.0 + octet(h, 8) * 68.0;
            let fy = 8.0 + octet(h, 16) * 48.0;
            let r = 4.8 + octet(h, 24) * 0.6;
            let variant = ((h >> 32) & 1) as usize;
            if let Some(c) = starfish(ox, oy, fx, fy, r, variant, pal) {
                return Some(c);
            }
        }
    }
    if let Some(c) = wrack_tuft(seed, S | 5, x, y, gated(0.42 * q, drift, 0.05), pal) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 96.0, 56.0);
        let h = hash2(seed ^ (S | 6), cx, cy);
        if depth <= 0.26 && octet(h, 0) < 0.14 {
            let fx = 32.0 + octet(h, 8) * 32.0;
            let fy = 25.0 + octet(h, 16) * 6.0;
            let hl = 20.0 + octet(h, 24) * 6.0;
            let r = 3.4 + octet(h, 32) * 1.0;
            if let Some(c) = log_piece(ox, oy, fx, fy, hl, r, log_dir(h), h, &pal.wood, pal, false, None, true) {
                return Some(c);
            }
        }
    }
    None
}

/// Ocean seabed: shell-hash drift beds → clustered shells → rare starfish → coral chunks →
/// seagrass meadows (with teal kelp blades).
pub(crate) fn oceanseabed(seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD008_0000;
    let q = quiet(depth);
    let drift = drift_mask(rnd, patch, x, y);
    if let Some(c) = shell_hash_beds(seed, S | 2, x, y, gated(0.42 * q, drift, 0.03), 0.08, pal) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 28.0, 22.0);
        let h = hash2(seed ^ (S | 3), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.30 * q, drift, 0.03) {
            let fx = 7.0 + octet(h, 8) * 14.0;
            let fy = 6.0 + octet(h, 16) * 10.0;
            let r = 2.8 + octet(h, 24) * 1.0;
            let kind = ((h >> 32) % 3) as usize;
            if let Some(c) = shell(ox, oy, fx, fy, r, kind, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 84.0, 64.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.26 * q, drift, 0.02) {
            let fx = 8.0 + octet(h, 8) * 68.0;
            let fy = 8.0 + octet(h, 16) * 48.0;
            let r = 4.8 + octet(h, 24) * 0.6;
            let variant = ((h >> 32) & 1) as usize;
            if let Some(c) = starfish(ox, oy, fx, fy, r, variant, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 48.0, 42.0);
        let h = hash2(seed ^ (S | 5), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.34 * q, mask_of(patch, 0.10), 0.04) {
            if ((h >> 8) & 1) == 0 {
                let bx = 17.0 + octet(h, 16) * 14.0;
                let by = 30.0 + octet(h, 24) * 6.0;
                if let Some(c) = coral_branch(ox, oy, bx, by, h, 0.88, pal) {
                    return Some(c);
                }
            } else {
                let fx = 10.0 + octet(h, 16) * 28.0;
                let fy = 10.0 + octet(h, 24) * 22.0;
                let r = 4.4 + octet(h, 32) * 1.8;
                if let Some(c) = coral_blob(ox, oy, fx, fy, r, h, pal) {
                    return Some(c);
                }
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 56.0, 46.0);
        let h = hash2(seed ^ (S | 7), cx, cy);
        let meadow = smooth01((patch - 0.10) * 2.8 + 0.5);
        if octet(h, 0) < 0.95 * meadow * q {
            let bx = 22.0 + octet(h, 8) * 12.0;
            let by = 25.0 + octet(h, 16) * 15.0;
            let n = 6 + ((h >> 24) % 3) as u32;
            // Emerald seagrass blades with every other blade a teal kelp tone (plant_alt).
            let cfg = Blades {
                n,
                min_h: 11.0,
                max_h: 20.0,
                spread: 7.0,
                w: 2.7,
                ramp: &pal.plant,
                alt: Some(&pal.plant_alt),
            };
            if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
                return Some(c);
            }
        }
    }
    None
}

/// Tide pool: glint → shells → rare starfish → clustered anemones / brain coral / coral
/// branches → sea-lettuce tufts with leaf ribbons and kelp blades.
pub(crate) fn tidepoolbed(seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD009_0000;
    let q = quiet(depth);
    if let Some(c) = glint(seed, S | 1, x, y, 27.0, 23.0, 0.10, pal) {
        return Some(c);
    }
    // Critter beds: 3–5 hero clusters per 256×256.
    let crit = smooth01(
        (wave(x * (1.0 / 118.0) + y * (1.0 / 84.0) + octet(rnd, 24) * 4.0) + patch * 0.4) * 1.6 + 0.1,
    );
    {
        let (cx, cy, ox, oy) = local(x, y, 28.0, 22.0);
        let h = hash2(seed ^ (S | 2), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.20 * q, crit, 0.03) {
            let fx = 8.0 + octet(h, 8) * 12.0;
            let fy = 7.0 + octet(h, 16) * 8.0;
            let r = 2.8 + octet(h, 24) * 1.0;
            let kind = ((h >> 32) % 3) as usize;
            if let Some(c) = shell(ox, oy, fx, fy, r, kind, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 80.0, 60.0);
        let h = hash2(seed ^ (S | 3), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.24 * q, crit, 0.02) {
            let fx = 10.0 + octet(h, 8) * 60.0;
            let fy = 10.0 + octet(h, 16) * 40.0;
            let r = 5.0 + octet(h, 24) * 0.8;
            let variant = ((h >> 32) & 1) as usize;
            if let Some(c) = starfish(ox, oy, fx, fy, r, variant, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 30.0, 28.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.24 * q, crit, 0.02) {
            let fx = 11.0 + octet(h, 8) * 8.0;
            let fy = 11.0 + octet(h, 16) * 6.0;
            let r = 4.6 + octet(h, 24) * 1.6;
            if let Some(c) = anemone(ox, oy, fx, fy, h, r, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 34.0, 28.0);
        let h = hash2(seed ^ (S | 5), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.30 * q, crit, 0.02) {
            let fx = 10.0 + octet(h, 8) * 14.0;
            let fy = 10.0 + octet(h, 16) * 8.0;
            let r = 4.6 + octet(h, 24) * 1.8;
            if let Some(c) = coral_blob(ox, oy, fx, fy, r, h, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 46.0, 42.0);
        let h = hash2(seed ^ (S | 6), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.32 * q, crit, 0.02) {
            let bx = 17.0 + octet(h, 8) * 12.0;
            let by = 30.0 + octet(h, 16) * 6.0;
            let scale = 0.95 + octet(h, 24) * 0.20;
            if let Some(c) = coral_branch(ox, oy, bx, by, h, scale, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 38.0, 32.0);
        let h = hash2(seed ^ (S | 8), cx, cy);
        if octet(h, 0) < gated(0.44 * q, mask_of(patch, 0.04), 0.05) {
            let bx = 13.0 + octet(h, 8) * 12.0;
            let by = 19.0 + octet(h, 16) * 9.0;
            // Broad sea-lettuce leaf ribbons under a tuft of green + olive kelp blades.
            let mut col = None;
            for k in 0..2u32 {
                let hk = roll(h, k + 8);
                let lx = bx - 3.5 + octet(hk, 0) * 7.0;
                let ly = by - 2.0 + octet(hk, 8) * 2.0;
                if let Some(c) = leaf_blob(
                    ox,
                    oy,
                    lx,
                    ly,
                    3.4 + octet(hk, 16) * 1.0,
                    1.5 + octet(hk, 24) * 0.5,
                    &pal.leaf,
                ) {
                    col = Some(c);
                }
            }
            let n = 4 + ((h >> 24) & 1) as u32;
            let cfg = Blades {
                n,
                min_h: 6.0,
                max_h: 12.0,
                spread: 4.0,
                w: 2.5,
                ramp: &pal.plant,
                alt: Some(&pal.plant_alt),
            };
            if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
                col = Some(c);
            }
            if col.is_some() {
                return col;
            }
        }
    }
    None
}

/// Cenote floor: glint → clustered shells → coral rubble bits → aquatic fern tufts →
/// submerged roots (a couple per tile).
pub(crate) fn cenotefloor(seed: u64, _rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD00A_0000;
    let q = quiet(depth);
    if let Some(c) = glint(seed, S | 1, x, y, 31.0, 26.0, 0.10, pal) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 30.0, 24.0);
        let h = hash2(seed ^ (S | 2), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.20 * q, mask_of(patch, 0.08), 0.03) {
            let fx = 8.0 + octet(h, 8) * 14.0;
            let fy = 7.0 + octet(h, 16) * 10.0;
            let r = 2.8 + octet(h, 24) * 1.0;
            let kind = ((h >> 32) % 3) as usize;
            if let Some(c) = shell(ox, oy, fx, fy, r, kind, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 26.0, 20.0);
        let h = hash2(seed ^ (S | 3), cx, cy);
        if depth <= 0.36 && octet(h, 0) < gated(0.30 * q, mask_of(patch, 0.06), 0.04) {
            let n = 1 + ((h >> 8) & 1) as u32;
            let mut col = None;
            let mut any_outer = false;
            for k in 0..n {
                let hk = roll(h, k);
                let fx = 6.0 + octet(hk, 0) * 14.0;
                let fy = 5.0 + octet(hk, 8) * 10.0;
                let r = 1.9 + octet(hk, 16) * 1.2;
                let dx = ox - fx;
                let dy = oy - fy;
                let rx = r;
                let ry = r * 1.15;
                let rx2 = rx * rx;
                let ry2 = ry * ry;
                if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2 {
                    let lit = -(dx * ry + dy * rx);
                    let rxy = rx * ry;
                    let tone = if lit > 0.30 * rxy {
                        3
                    } else if lit > -0.15 * rxy {
                        2
                    } else if lit > -0.55 * rxy {
                        1
                    } else {
                        0
                    };
                    col = Some(pal.accent[tone]);
                } else {
                    let oxr = rx + 1.0;
                    let oyr = ry + 1.0;
                    let ox2 = oxr * oxr;
                    let oy2 = oyr * oyr;
                    if dx * dx * oy2 + dy * dy * ox2 <= ox2 * oy2 {
                        any_outer = true;
                    }
                }
            }
            if col.is_some() {
                return col;
            }
            if any_outer {
                return Some(pal.outline);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 46.0, 36.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if octet(h, 0) < gated(0.74 * q, mask_of(patch, 0.05), 0.06) {
            let bx = 18.0 + octet(h, 8) * 10.0;
            let by = 19.0 + octet(h, 16) * 11.0;
            let n = 5 + ((h >> 24) & 3) as u32;
            let cfg = Blades {
                n,
                min_h: 8.0,
                max_h: 13.0,
                spread: 5.5,
                w: 2.2,
                ramp: &pal.plant,
                alt: Some(&pal.plant_alt),
            };
            if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 86.0, 60.0);
        let h = hash2(seed ^ (S | 6), cx, cy);
        if octet(h, 0) < gated(0.34 * q, mask_of(patch, 0.05), 0.04) {
            let fx = 24.0 + octet(h, 8) * 38.0;
            let fy = 24.0 + octet(h, 16) * 12.0;
            if let Some(c) = root_tangle(
                ox, oy, fx, fy, h, 5, 10.0, 19.0, 2.6, 1.3, &pal.wood, 3.8, &pal.wood, pal,
            ) {
                return Some(c);
            }
        }
    }
    None
}

/// Oasis bed: glint → clustered dates → palm shoots → rare date-palm root tangles.
/// (The old palm-frond comb motif is gone: palm presence now reads through root clusters,
/// date clusters and green shoots, per the v2 brief.)
pub(crate) fn oasisbed(seed: u64, _rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD00B_0000;
    let q = quiet(depth);
    if let Some(c) = glint(seed, S | 1, x, y, 27.0, 22.0, 0.10, pal) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 30.0, 22.0);
        let h = hash2(seed ^ (S | 2), cx, cy);
        if octet(h, 0) < gated(0.30 * q, mask_of(patch, 0.05), 0.04) {
            let n = 2 + ((h >> 8) % 3) as u32;
            let mut col = None;
            for k in 0..n {
                let hk = roll(h, k);
                let fx = 5.0 + octet(hk, 0) * 20.0;
                let fy = 5.0 + octet(hk, 8) * 12.0;
                let rx = 1.5 + octet(hk, 16) * 0.5;
                let ry = 1.15 + octet(hk, 24) * 0.4;
                if let Some((nx, ny)) = ellipse(ox, oy, fx, fy, rx, ry) {
                    let tone = if ny > 0.35 {
                        1
                    } else if nx + ny < -0.15 {
                        3
                    } else {
                        2
                    };
                    col = Some(pal.accent[tone]);
                }
            }
            if col.is_some() {
                return col;
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 34.0, 28.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if octet(h, 0) < gated(0.36 * q, mask_of(patch, 0.05), 0.04) {
            let bx = 14.0 + octet(h, 8) * 6.0;
            let by = 17.0 + octet(h, 16) * 7.0;
            let n = 3 + ((h >> 24) & 1) as u32;
            let cfg = Blades {
                n,
                min_h: 6.0,
                max_h: 11.0,
                spread: 4.0,
                w: 2.1,
                ramp: &pal.plant,
                alt: Some(&pal.plant_alt),
            };
            if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 92.0, 66.0);
        let h = hash2(seed ^ (S | 5), cx, cy);
        if octet(h, 0) < gated(0.32 * q, mask_of(patch, 0.04), 0.04) {
            let fx = 30.0 + octet(h, 8) * 32.0;
            let fy = 30.0 + octet(h, 16) * 6.0;
            if let Some(c) = root_tangle(
                ox, oy, fx, fy, h, 5, 14.0, 24.0, 3.4, 1.6, &pal.wood, 5.2, &pal.wood, pal,
            ) {
                return Some(c);
            }
        }
    }
    None
}

/// Plunge pool: glint → one rare drift branch → moss cushions → sparse waterweed.
pub(crate) fn plungepoolbed(seed: u64, _rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD00C_0000;
    let q = quiet(depth);
    if let Some(c) = glint(seed, S | 1, x, y, 22.0, 18.0, 0.14, pal) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 88.0, 54.0);
        let h = hash2(seed ^ (S | 2), cx, cy);
        if depth <= 0.26 && octet(h, 0) < 0.075 {
            let fx = 25.0 + octet(h, 8) * 38.0;
            let fy = 20.0 + octet(h, 16) * 14.0;
            let hl = 14.0 + octet(h, 24) * 5.0;
            let r = 2.6 + octet(h, 32) * 0.8;
            if let Some(c) = log_piece(ox, oy, fx, fy, hl, r, log_dir(h), h, &pal.wood, pal, false, None, true) {
                return Some(c);
            }
        }
    }
    if let Some(c) = moss_cushions(seed, S | 3, x, y, gated(0.38 * q, mask_of(patch, 0.06), 0.04), pal) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 40.0, 32.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if octet(h, 0) < gated(0.42 * q, mask_of(patch, 0.06), 0.04) {
            let bx = 14.0 + octet(h, 8) * 12.0;
            let by = 19.0 + octet(h, 16) * 9.0;
            let n = 3 + ((h >> 24) & 1) as u32;
            let cfg = Blades {
                n,
                min_h: 6.0,
                max_h: 11.0,
                spread: 4.2,
                w: 2.1,
                ramp: &pal.plant,
                alt: None,
            };
            if let Some(c) = tuft(ox, oy, bx, by, h, &cfg) {
                return Some(c);
            }
        }
    }
    None
}

/// Hot spring: mineral sparkle glints only — no plants, leaves or wood.
pub(crate) fn hotspringbed(seed: u64, _rnd: u64, _patch: f32, x: f32, y: f32, _depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD00D_0000;
    glint(seed, S | 1, x, y, 20.0, 16.0, 0.14, pal)
}

/// Frozen lake: ice glints → sparse leaf drifts → clustered frozen-in reeds → a few sticks.
pub(crate) fn frozenlakebed(seed: u64, rnd: u64, patch: f32, x: f32, y: f32, depth: f32, pal: &BedPalette) -> Option<Rgb> {
    const S: u64 = 0xD00E_0000;
    let q = quiet(depth);
    if let Some(c) = glint(seed, S | 1, x, y, 24.0, 19.0, 0.12, pal) {
        return Some(c);
    }
    let drift = drift_mask(rnd, patch, x, y);
    if let Some(c) = leaf_litter(seed, S | 2, x, y, 22.0, 15.0, gated(0.30 * q, drift, 0.04), &pal.leaf) {
        return Some(c);
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 36.0, 30.0);
        let h = hash2(seed ^ (S | 3), cx, cy);
        if octet(h, 0) < gated(0.46 * q, drift, 0.04) {
            let bx = 9.0 + octet(h, 8) * 18.0;
            let by = 20.0 + octet(h, 16) * 6.0;
            let n = 3 + ((h >> 24) & 1) as u32;
            if let Some(c) = reed_clump(ox, oy, bx, by, h, n, 6.0, 12.0, 4.0, false, pal) {
                return Some(c);
            }
        }
    }
    {
        let (cx, cy, ox, oy) = local(x, y, 50.0, 30.0);
        let h = hash2(seed ^ (S | 4), cx, cy);
        if depth <= 0.26 && octet(h, 0) < 0.12 {
            let fx = 16.0 + octet(h, 8) * 18.0;
            let fy = 13.0 + octet(h, 16) * 4.0;
            let hl = 7.0 + octet(h, 24) * 4.0;
            let r = 1.3 + octet(h, 32) * 0.6;
            if let Some(c) = log_piece(ox, oy, fx, fy, hl, r, log_dir(h), h, &pal.wood, pal, false, None, false) {
                return Some(c);
            }
        }
    }
    None
}
