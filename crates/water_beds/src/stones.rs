//! Layered stones: slabs (58×40 cells), cobbles (26×18), pebbles (13×9) and gravel
//! (8×6), drawn bottom → top with one hashed, jittered, lit shape per cell.
//!
//! * Each layer's shapes stay fully inside their own world cell, so a stone is never cut by
//!   a chunk or cell seam and every pixel costs one hash plus a little distance math.
//! * Silhouette families vary: rounded-quartic slabs (some sheared into angular slanted
//!   plates), oval / chunky / flat horizontal / slanted cobbles, flat ovals for pebbles.
//! * Faceted shading: top-left sun quantised into hard tone steps (deep / dark / mid /
//!   light for `stone`, dark / mid / light for `pebble`).
//! * Warm-umber outlines are reserved for slabs, the largest ~20% of cobbles
//!   ([`Outline::Large`]), hero creatures and logs; pebbles and gravel are plain shaded —
//!   small stones never carry a contour.
//! * `Region::Bars(threshold)` scales occupancy by the shared low-frequency patch field, so
//!   gravel bars, rubble fans and travertine crust clusters group instead of scattering.
//! * Depth caps the tone index and hides pebbles/gravel at `depth >= 0.72`, leaving dark
//!   boulder silhouettes.

use crate::ground::depth_cap;
use crate::hash::{hash2, ifloor, octet, wave};
use crate::{BedPalette, Rgb};

/// Which palette ramp a stone layer paints from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Src {
    /// Four-tone `stone` ramp.
    Stone,
    /// A random one of the three `pebble` colourways.
    Pebble,
    /// Fixed `pebble` colourway index.
    PebbleWay(u8),
}

/// Outline policy for a stone layer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outline {
    None,
    /// Full 1px warm-umber contour.
    Full,
    /// 1px contour on the lower-right rim only.
    Under,
    /// Full contour only on the largest ~20% of shapes in the layer (large cobbles).
    Large,
}

/// Silhouette family.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// Horizontal oval (`ry` squeezed to ~68%).
    Flat,
    /// Rounded-quartic slab, optionally sheared into an angular slanted plate.
    Slab,
    /// Hash picks oval / chunky / flat / slanted per stone.
    Mixed,
}

/// Where a layer is allowed to appear.
#[derive(Clone, Copy)]
pub(crate) enum Region {
    Any,
    /// Occupancy rises where the shared bed patch value exceeds this threshold (gravel
    /// bars, rubble fans, travertine crust patches).
    Bars(f32),
    /// Occupancy rises where the shared bed patch value falls BELOW this threshold
    /// (exposed terraces / pool rims — hot-spring chunks stay out of open pool centres).
    Low(f32),
}

#[derive(Clone, Copy)]
pub(crate) struct StoneLayer {
    pub cw: f32,
    pub ch: f32,
    pub icw: f32,
    pub ich: f32,
    pub density: f32,
    pub src: Src,
    pub outline: Outline,
    pub shape: Shape,
    pub moss: f32,
    pub rmin: f32,
    pub rmax: f32,
    pub region: Region,
    pub salt: u64,
}

const fn slab(salt: u64, density: f32, src: Src, moss: f32, region: Region) -> StoneLayer {
    StoneLayer {
        cw: 58.0,
        ch: 40.0,
        icw: 1.0 / 58.0,
        ich: 1.0 / 40.0,
        density,
        src,
        outline: Outline::Full,
        shape: Shape::Slab,
        moss,
        rmin: 0.46,
        rmax: 0.66,
        region,
        salt,
    }
}

const fn cobble(salt: u64, density: f32, src: Src, moss: f32, region: Region) -> StoneLayer {
    StoneLayer {
        cw: 26.0,
        ch: 18.0,
        icw: 1.0 / 26.0,
        ich: 1.0 / 18.0,
        density,
        src,
        outline: Outline::Large,
        shape: Shape::Mixed,
        moss,
        rmin: 0.46,
        rmax: 0.72,
        region,
        salt,
    }
}

const fn pebble(salt: u64, density: f32, src: Src, moss: f32, region: Region) -> StoneLayer {
    StoneLayer {
        cw: 13.0,
        ch: 9.0,
        icw: 1.0 / 13.0,
        ich: 1.0 / 9.0,
        density,
        src,
        outline: Outline::None,
        shape: Shape::Mixed,
        moss,
        rmin: 0.44,
        rmax: 0.68,
        region,
        salt,
    }
}

const fn gravel(salt: u64, density: f32, region: Region) -> StoneLayer {
    StoneLayer {
        cw: 8.0,
        ch: 6.0,
        icw: 1.0 / 8.0,
        ich: 1.0 / 6.0,
        density,
        src: Src::Pebble,
        outline: Outline::None,
        shape: Shape::Flat,
        moss: 0.0,
        rmin: 0.48,
        rmax: 0.66,
        region,
        salt,
    }
}

const OFF: StoneLayer = StoneLayer {
    cw: 58.0,
    ch: 40.0,
    icw: 1.0 / 58.0,
    ich: 1.0 / 40.0,
    density: 0.0,
    src: Src::Stone,
    outline: Outline::Full,
    shape: Shape::Slab,
    moss: 0.0,
    rmin: 0.46,
    rmax: 0.66,
    region: Region::Any,
    salt: 0,
};

/// The four stone layers of one bed family plus its hash salt.
#[derive(Clone, Copy)]
pub(crate) struct StoneSpec {
    pub slab: StoneLayer,
    pub cobble: StoneLayer,
    pub pebble: StoneLayer,
    pub gravel: StoneLayer,
    pub salt: u64,
}

use Region::{Any, Bars, Low};
use Src::{Pebble as Peb, Stone as St};

pub(crate) const RIVERBED: StoneSpec = StoneSpec {
    slab: slab(1, 0.30, St, 0.82, Any),
    cobble: cobble(2, 0.26, Peb, 0.22, Any),
    pebble: pebble(3, 0.22, Peb, 0.0, Any),
    gravel: gravel(4, 0.92, Bars(0.06)),
    salt: 0x7100_0001,
};

pub(crate) const CREEKBED: StoneSpec = StoneSpec {
    slab: slab(1, 0.06, St, 0.50, Any),
    cobble: cobble(2, 0.18, Peb, 0.10, Any),
    pebble: pebble(3, 0.34, Peb, 0.0, Any),
    gravel: gravel(4, 0.85, Bars(0.04)),
    salt: 0x7100_0002,
};

pub(crate) const PONDFLOOR: StoneSpec = StoneSpec {
    slab: slab(1, 0.24, St, 0.85, Any),
    cobble: cobble(2, 0.26, Peb, 0.30, Any),
    pebble: pebble(3, 0.38, Peb, 0.0, Any),
    gravel: OFF,
    salt: 0x7100_0003,
};

pub(crate) const TARNBED: StoneSpec = StoneSpec {
    slab: slab(1, 0.26, St, 0.10, Any),
    cobble: cobble(2, 0.12, Peb, 0.03, Any),
    pebble: pebble(3, 0.22, Peb, 0.0, Any),
    gravel: gravel(4, 0.70, Bars(0.08)),
    salt: 0x7100_0004,
};

pub(crate) const SWAMPBED: StoneSpec = StoneSpec {
    slab: slab(1, 0.24, St, 0.82, Any),
    cobble: cobble(2, 0.30, Peb, 0.55, Any),
    pebble: pebble(3, 0.26, Peb, 0.25, Any),
    gravel: OFF,
    salt: 0x7100_0005,
};

pub(crate) const MARSHBED: StoneSpec = StoneSpec {
    slab: OFF,
    cobble: cobble(2, 0.05, St, 0.35, Any),
    pebble: pebble(3, 0.12, Peb, 0.15, Any),
    gravel: OFF,
    salt: 0x7100_0006,
};

pub(crate) const BEACHSHORE: StoneSpec = StoneSpec {
    slab: slab(1, 0.08, St, 0.10, Any),
    cobble: cobble(2, 0.18, Peb, 0.0, Any),
    pebble: pebble(3, 0.28, Peb, 0.0, Any),
    gravel: gravel(4, 0.50, Bars(0.12)),
    salt: 0x7100_0007,
};

pub(crate) const OCEANSEABED: StoneSpec = StoneSpec {
    slab: slab(1, 0.20, St, 0.45, Any),
    cobble: cobble(2, 0.24, Peb, 0.30, Any),
    pebble: pebble(3, 0.26, Peb, 0.0, Any),
    gravel: gravel(4, 0.50, Bars(0.10)),
    salt: 0x7100_0008,
};

pub(crate) const TIDEPOOLBED: StoneSpec = StoneSpec {
    slab: slab(1, 0.82, St, 0.35, Any),
    cobble: cobble(2, 0.70, Peb, 0.30, Any),
    pebble: pebble(3, 0.22, Peb, 0.0, Any),
    gravel: OFF,
    salt: 0x7100_0009,
};

pub(crate) const CENOTEFLOOR: StoneSpec = StoneSpec {
    slab: slab(1, 0.38, St, 0.12, Any),
    cobble: cobble(2, 0.20, Peb, 0.10, Any),
    pebble: pebble(3, 0.20, Peb, 0.0, Any),
    gravel: OFF,
    salt: 0x7100_000A,
};

pub(crate) const OASISBED: StoneSpec = StoneSpec {
    slab: slab(1, 0.06, St, 0.0, Any),
    cobble: cobble(2, 0.12, St, 0.0, Any),
    pebble: pebble(3, 0.26, Peb, 0.0, Any),
    gravel: gravel(4, 0.55, Bars(0.08)),
    salt: 0x7100_000B,
};

pub(crate) const PLUNGEPOOLBED: StoneSpec = StoneSpec {
    slab: slab(1, 0.72, St, 0.55, Bars(0.02)),
    cobble: cobble(2, 0.72, Peb, 0.35, Bars(0.02)),
    pebble: pebble(3, 0.26, Peb, 0.0, Any),
    gravel: gravel(4, 0.85, Bars(0.06)),
    salt: 0x7100_000C,
};

pub(crate) const HOTSPRINGBED: StoneSpec = StoneSpec {
    // Region mask receives `-rr`: Low(-0.60) ⇒ plates rise on rims and terraces (rr > 0.60)
    // and stay out of open pool centres.
    slab: slab(1, 0.38, St, 0.0, Low(-0.60)),
    cobble: cobble(2, 0.28, St, 0.0, Low(-0.60)),
    pebble: pebble(3, 0.10, Src::PebbleWay(2), 0.0, Low(-0.60)),
    gravel: OFF,
    salt: 0x7100_000D,
};

pub(crate) const FROZENLAKEBED: StoneSpec = StoneSpec {
    slab: slab(1, 0.12, St, 0.0, Any),
    cobble: cobble(2, 0.04, Peb, 0.0, Any),
    pebble: pebble(3, 0.05, Peb, 0.0, Any),
    gravel: OFF,
    salt: 0x7100_000E,
};

/// Paint the topmost stone covering `(x, y)`, if any. `patch` is the shared bed patch
/// field value computed once per pixel by the caller (drives `Region::Bars`).
#[inline]
pub(crate) fn apply(
    spec: &StoneSpec,
    seed: u64,
    patch: f32,
    x: f32,
    y: f32,
    depth: f32,
    pal: &BedPalette,
) -> Option<Rgb> {
    if depth < 0.05 {
        // Bare wet waterline: no stones on the exposed shore.
        return None;
    }
    let cap = depth_cap(depth);
    let seed = seed ^ spec.salt;
    // Topmost first: gravel → pebbles → cobbles → slabs.
    for layer in [&spec.gravel, &spec.pebble, &spec.cobble, &spec.slab] {
        if layer.density <= 0.0 {
            continue;
        }
        if layer.cw < 16.0 && depth >= 0.45 {
            // Pebbles/gravel vanish past the shallow zone; only focal stones silhouette on.
            continue;
        }
        if let Some(c) = layer_pixel(layer, seed, patch, x, y, cap, pal) {
            return Some(c);
        }
    }
    None
}

/// Silhouette decision from the hash: `(chunky, flat, shear)`.
#[inline]
fn silhouette(shape: Shape, h: u64) -> (bool, bool, f32) {
    match shape {
        Shape::Flat => (false, true, 0.0),
        Shape::Slab => {
            let shear = if (h >> 60) & 1 == 0 {
                0.0
            } else if (h >> 61) & 1 == 0 {
                0.30
            } else {
                -0.30
            };
            (true, false, shear)
        }
        Shape::Mixed => match (h >> 60) & 3 {
            0 => (false, false, 0.0),
            1 => (true, false, 0.0),
            2 => (false, true, 0.0),
            _ => (true, false, if (h >> 62) & 1 == 0 { 0.26 } else { -0.26 }),
        },
    }
}

#[inline]
fn layer_pixel(
    l: &StoneLayer,
    seed: u64,
    patch: f32,
    x: f32,
    y: f32,
    cap: u8,
    pal: &BedPalette,
) -> Option<Rgb> {
    let cw = l.cw;
    let ch = l.ch;
    let cx = ifloor(x * l.icw);
    let cy = ifloor(y * l.ich);
    let h = hash2(seed ^ l.salt, cx, cy);
    let occ = octet(h, 0);
    if occ >= l.density {
        return None;
    }
    match l.region {
        Any => {}
        Bars(th) => {
            let k = ((patch - th) * 3.2 + 0.5).clamp(0.0, 1.0);
            if occ >= l.density * (0.08 + 0.92 * k) {
                return None;
            }
        }
        Low(th) => {
            let k = ((th - patch) * 3.2 + 0.5).clamp(0.0, 1.0);
            if occ >= l.density * (0.08 + 0.92 * k) {
                return None;
            }
        }
    }
    let half_w = cw * 0.5;
    let half_h = ch * 0.5;
    // Focal stones (Outlined) reserve room for their 1–2px cast shadow inside the cell.
    let (sh_x, sh_y): (f32, f32) = match l.outline {
        Outline::Full => (1.6, 2.0),
        Outline::Large => (1.0, 1.2),
        _ => (0.0, 0.0),
    };
    let pad = if cw < 16.0 {
        0.5
    } else {
        0.75 + sh_x.max(sh_y)
    };
    let (chunky, flat, shear) = silhouette(l.shape, h);
    let mut rx = half_w * (l.rmin + (l.rmax - l.rmin) * octet(h, 8));
    let mut ry = half_h * (l.rmin + (l.rmax - l.rmin) * octet(h, 16));
    if flat {
        ry *= 0.68;
    }
    if shear != 0.0 {
        // keep the sheared shape inside its cell
        let safe = (half_w - pad - shear.abs() * ry).max(1.4);
        if rx > safe {
            rx = safe;
        }
    }
    let bound_x = rx + shear.abs() * ry;
    let jx = (half_w - bound_x - pad).max(0.0);
    let jy = (half_h - ry - pad).max(0.0);
    let dx = x + 0.5 - (cx as f32) * cw - half_w - (octet(h, 24) * 2.0 - 1.0) * jx;
    let dy = y + 0.5 - (cy as f32) * ch - half_h - (octet(h, 32) * 2.0 - 1.0) * jy;
    // Sheared x for slanted slabs; lighting still follows the world top-left sun.
    let dxs = dx - shear * dy;
    // Division-free ellipse-family tests: dx²/rx² + dy²/ry² <= 1 is evaluated as
    // dx²·ry² + dy²·rx² <= rx²·ry², and the quartic "chunky" variant the same way.
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let dx2 = dxs * dxs;
    let dy2 = dy * dy;
    let (num, den) = if chunky {
        // dx⁴·ry⁴ + dy⁴·rx⁴ <= rx⁴·ry⁴  (i.e. (dx/rx)⁴ + (dy/ry)⁴ <= 1)
        (
            dx2 * dx2 * ry2 * ry2 + dy2 * dy2 * rx2 * rx2,
            rx2 * rx2 * ry2 * ry2,
        )
    } else {
        (dx2 * ry2 + dy2 * rx2, rx2 * ry2)
    };
    // Focal stones: slabs always, cobbles only when large.
    let hero = match l.outline {
        Outline::Full => true,
        Outline::Large => rx * ry > 0.36 * half_w * half_h,
        _ => false,
    };
    if num > den {
        // Outside the stone: focal stones cast a 1–2px deep-tone shadow to the lower right.
        if hero {
            let sdx = dx - sh_x;
            let sdy = dy - sh_y;
            let sxs = sdx - shear * sdy;
            let sdx2 = sxs * sxs;
            let sdy2 = sdy * sdy;
            let (sn, sd) = if chunky {
                (
                    sdx2 * sdx2 * ry2 * ry2 + sdy2 * sdy2 * rx2 * rx2,
                    rx2 * rx2 * ry2 * ry2,
                )
            } else {
                (sdx2 * ry2 + sdy2 * rx2, rx2 * ry2)
            };
            if sn <= sd {
                return Some(pal.stone[0]);
            }
        }
        return None;
    }
    // 1px warm-umber contour: slabs always, cobbles only when large, pebbles never.
    let contour = match l.outline {
        Outline::None => false,
        Outline::Full | Outline::Under => true,
        Outline::Large => hero,
    };
    if contour {
        let irx = rx - 0.9;
        let iry = ry - 0.9;
        let irx2 = irx * irx;
        let iry2 = iry * iry;
        let (n2, d2) = if chunky {
            (
                dx2 * dx2 * iry2 * iry2 + dy2 * dy2 * irx2 * irx2,
                irx2 * irx2 * iry2 * iry2,
            )
        } else {
            (dx2 * iry2 + dy2 * irx2, irx2 * iry2)
        };
        if n2 > d2 && (l.outline != Outline::Under || dxs * ry + dy * rx > 0.12 * rx * ry) {
            return Some(pal.outline);
        }
    }
    // Faceted shading from the top-left sun, quantised to hard tone steps. `lit` is the
    // signed top-left projection; thresholds are multiplied through by `rx + ry` so the
    // whole test is multiplication-only. The per-stone facet tilt shifts the planes a
    // little so neighbouring stones never share a pattern.
    let span = rx + ry;
    let tilt = (octet(h, 40) - 0.5) * 0.18;
    let lit = -(dx + dy);
    let c_light = (0.24 - tilt) * span;
    let c_mid = (-0.06 - tilt) * span;
    let c_dark = (-0.40 - tilt) * span;
    // Moss / lichen cap on the world-top side of the stone.
    if l.moss > 0.0 && octet(h, 48) < l.moss {
        // Moss only as 2–3 clumps on the lit top plane, never a full cap.
        let edge = wave(x * 0.17 + y * 0.11 + occ * 4.0) * 0.20 - 0.28;
        let clump = wave(x * 0.21 + y * 0.15 + occ * 7.0);
        if clump > 0.15 && dy < edge * ry {
            let tone = if lit > c_light {
                2
            } else if lit > (-0.16 - tilt) * span {
                1
            } else {
                0
            };
            return Some(pal.moss[tone.min(cap as usize)]);
        }
    }
    match l.src {
        Src::Stone => {
            let tone = if lit > c_light {
                3
            } else if lit > c_mid {
                2
            } else if lit > c_dark {
                1
            } else {
                0
            };
            Some(pal.stone[tone.min(cap as usize)])
        }
        Src::Pebble | Src::PebbleWay(_) => {
            let way = match l.src {
                Src::PebbleWay(w) => (w as usize) % 3,
                _ => ((h >> 56) % 3) as usize,
            };
            // Flat 2-tone pebbles/gravel: mid body, dark underside — no highlight dot.
            let tone = if lit > (-0.28 - tilt) * span { 1 } else { 0 };
            Some(pal.pebble[way][tone.min(cap as usize)])
        }
    }
}
