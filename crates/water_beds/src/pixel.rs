//! Top-level bed painter: ground sediment → layered stones → hero details, per family.
//!
//! One `mix64(seed ^ kind·K)` word per pixel supplies every seed-derived phase (ripple,
//! contour rings, patch) and the shared patch value drives both the ground and the stone
//! gravel-bar masks (plus the ocean seagrass meadow mask).

use crate::details;
use crate::ground::{self, DETAIL_CUTOFF, patch_at};
use crate::hash::mix64;
use crate::palettes::palette_for;
use crate::stones;
use crate::{BedKind, BedPalette, Rgb};

/// Per-kind salt so every family streams its own seed-derived phases.
const KIND_SALT: u64 = 0x9E37_79B9_7F4A_7C15;

/// Paint one pixel of `kind` (depth handled here: NaN reads as 0.0, everything else clamps).
#[inline]
pub(crate) fn paint(seed: u64, kind: BedKind, x: f32, y: f32, depth: f32) -> Rgb {
    let d = if depth.is_nan() {
        0.0
    } else {
        depth.clamp(0.0, 1.0)
    };
    let pal = palette_for(kind);
    let rnd = mix64(seed ^ (kind as u64).wrapping_mul(KIND_SALT));
    match kind {
        BedKind::Riverbed => riverbed(seed, rnd, x, y, d, pal),
        BedKind::Creekbed => creekbed(seed, rnd, x, y, d, pal),
        BedKind::PondFloor => pondfloor(seed, rnd, x, y, d, pal),
        BedKind::TarnBed => tarnbed(seed, rnd, x, y, d, pal),
        BedKind::SwampBed => swampbed(seed, rnd, x, y, d, pal),
        BedKind::MarshBed => marshbed(seed, rnd, x, y, d, pal),
        BedKind::BeachShore => beachshore(seed, rnd, x, y, d, pal),
        BedKind::OceanSeabed => oceanseabed(seed, rnd, x, y, d, pal),
        BedKind::TidePoolBed => tidepoolbed(seed, rnd, x, y, d, pal),
        BedKind::CenoteFloor => cenotefloor(seed, rnd, x, y, d, pal),
        BedKind::OasisBed => oasisbed(seed, rnd, x, y, d, pal),
        BedKind::PlungePoolBed => plungepoolbed(seed, rnd, x, y, d, pal),
        BedKind::HotSpringBed => hotspringbed(seed, rnd, x, y, d, pal),
        BedKind::FrozenLakeBed => frozenlakebed(seed, rnd, x, y, d, pal),
    }
}

#[inline(never)]
fn riverbed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_RIVER, rnd, x, y);
    let mut c = ground::riverbed(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::RIVERBED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::riverbed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn creekbed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_CREEK, rnd, x, y);
    let mut c = ground::creekbed(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::CREEKBED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::creekbed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn pondfloor(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_POND, rnd, x, y);
    let mut c = ground::pondfloor(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::PONDFLOOR, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::pondfloor(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn tarnbed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_TARN, rnd, x, y);
    let mut c = ground::tarnbed(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::TARNBED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::tarnbed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn swampbed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_SWAMP, rnd, x, y);
    let mut c = ground::swampbed(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::SWAMPBED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::swampbed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn marshbed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_MARSH, rnd, x, y);
    let mut c = ground::marshbed(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::MARSHBED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::marshbed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn beachshore(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_BEACH, rnd, x, y);
    let mut c = ground::beachshore(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::BEACHSHORE, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::beachshore(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn oceanseabed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_OCEAN, rnd, x, y);
    let mut c = ground::oceantseabed(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::OCEANSEABED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::oceanseabed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn tidepoolbed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_TIDE, rnd, x, y);
    let mut c = ground::tidepool(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::TIDEPOOLBED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::tidepoolbed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn cenotefloor(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_CENOTE, rnd, x, y);
    let mut c = ground::cenotefloor(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::CENOTEFLOOR, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::cenotefloor(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn oasisbed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_OASIS, rnd, x, y);
    let mut c = ground::oasisbed(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::OASISBED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::oasisbed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn plungepoolbed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_PLUNGE, rnd, x, y);
    let mut c = ground::plungepool(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::PLUNGEPOOLBED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::plungepoolbed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn hotspringbed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    // Rounded pool-blob field: ground pools/rims use `rr` directly; stones receive `-rr`
    // so their `Region::Low` mask keeps crust plates on the terraces/rims and out of pools.
    let rr = ground::hotspring_rr(rnd, x, y);
    let mut c = ground::hotspring(seed, rnd, rr, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::HOTSPRINGBED, seed, -rr, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::hotspringbed(seed, rnd, -rr, x, y, d, pal)
    {
        return s;
    }
    c
}

#[inline(never)]
fn frozenlakebed(seed: u64, rnd: u64, x: f32, y: f32, d: f32, pal: &BedPalette) -> Rgb {
    let patch = patch_at(ground::P_FROZEN, rnd, x, y);
    let mut c = ground::frozenlake(seed, rnd, patch, x, y, d, pal);
    if let Some(s) = stones::apply(&stones::FROZENLAKEBED, seed, patch, x, y, d, pal) {
        c = s;
    }
    if d < DETAIL_CUTOFF
        && let Some(s) = details::frozenlakebed(seed, rnd, patch, x, y, d, pal)
    {
        return s;
    }
    c
}
