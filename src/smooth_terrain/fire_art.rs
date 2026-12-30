//! Fire & flame art for the open world.
//!
//! The campfire set is assembled from the **Pixel Crawler Free Pack** stationary bonfire
//! sheets (Anokolisa; see `assets/Pixel Crawler - Free Pack/Terms.txt`): three 4-frame coal
//! beds (`Bonfire_01/02/08-Sheet.png`) and two 4-frame flame sheets (`Fire_01` as the main
//! bonfire tongue, `Fire_02` as smaller side licks), plus the pack's low-alpha smoke wisp.
//! Every sheet is embedded with `include_bytes!`, decoded once, and composed at runtime as
//! independent pixel-crisp layers — no runtime disk I/O and no resampling.
//!
//! This module is pure art data + composition (no Bevy): the runtime adapter in
//! [`super::fire`] spawns one sprite per layer, the static preview binary uses
//! [`composite_frame`] to render the exact same stack, and the tests pin the sheet
//! dimensions, frame counts and composite bounds.
//!
//! Layout notes (local Y is UP, ground at `y = 0`, cell bottom anchored at `plan.dy`):
//! * the base cell is 32×32 with its visible contact row on the cell's bottom row; the
//!   ember-pile base art sits 10 rows higher inside its cell, so it is dropped by `-10`;
//! * flame cells are 32×48 with ~15 transparent rows below the visible flame, so a cell
//!   bottom at `y = +4` lands the visible flame bottom ≈19 px above the ground, inside
//!   the stone ring / coal bed (the large flame tops out ≈35 px above the ground);
//! * `Fire_01` cells carry flying spark pixels; `Fire_02` is the compact 13×20 tongue used
//!   for the side licks and the small "brushfire" variant.

use std::sync::OnceLock;

/// Every sheet is 4 frames wide, 32 px per cell.
pub const SHEET_FRAMES: usize = 4;
/// Cell width of every base / flame / smoke sheet.
pub const CELL_W: u32 = 32;
/// Sheet pixel width (4 × 32).
pub const SHEET_W: u32 = CELL_W * SHEET_FRAMES as u32;
/// Cell height of the three bonfire base sheets.
pub const BASE_H: u32 = 32;
/// Cell height of the flame and smoke sheets.
pub const FLAME_H: u32 = 48;
/// Flame / coal / smoke frame rate.
pub const FIRE_FPS: f32 = 8.0;

/// Composite preview canvas (ground contact row = [`COMPOSITE_GROUND_ROW`]).
pub const COMPOSITE_W: u32 = 56;
pub const COMPOSITE_H: u32 = 52;
pub const COMPOSITE_GROUND_ROW: u32 = 47;

/// The three coal-bed variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FireBaseKind {
    /// Pack `Bonfire_01`: a ring of grey cobbles around crossed logs.
    StoneRing,
    /// Pack `Bonfire_02`: a rough rock mound with scattered pebbles.
    RockMound,
    /// Pack `Bonfire_08`: a low ember / brush pile (no stone ring).
    EmberPile,
}

impl FireBaseKind {
    pub const ALL: [FireBaseKind; 3] = [
        FireBaseKind::StoneRing,
        FireBaseKind::RockMound,
        FireBaseKind::EmberPile,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        match self {
            FireBaseKind::StoneRing => 0,
            FireBaseKind::RockMound => 1,
            FireBaseKind::EmberPile => 2,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            FireBaseKind::StoneRing => "Stone ring",
            FireBaseKind::RockMound => "Rock mound",
            FireBaseKind::EmberPile => "Ember pile",
        }
    }

    /// Rows of empty cell below the visible art (the base cell is dropped by this much so
    /// the art's contact row rests on the ground).
    #[inline]
    pub const fn base_grow(self) -> i32 {
        match self {
            FireBaseKind::StoneRing | FireBaseKind::RockMound => 0,
            FireBaseKind::EmberPile => 10,
        }
    }

    /// Horizontal nudge (px) to centre the visible base art in its 32 px cell.
    #[inline]
    pub const fn base_dx(self) -> i32 {
        match self {
            FireBaseKind::StoneRing => 0,
            FireBaseKind::RockMound | FireBaseKind::EmberPile => 1,
        }
    }

    /// The ember-pile art is a small brushfire; the ring and mound take the big flame.
    #[inline]
    pub const fn allows_large(self) -> bool {
        !matches!(self, FireBaseKind::EmberPile)
    }
}

/// Every embedded source sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FireSheet {
    Bonfire01,
    Bonfire02,
    Bonfire08,
    Fire01,
    Fire02,
    Smoke,
}

impl FireSheet {
    pub const ALL: [FireSheet; 6] = [
        FireSheet::Bonfire01,
        FireSheet::Bonfire02,
        FireSheet::Bonfire08,
        FireSheet::Fire01,
        FireSheet::Fire02,
        FireSheet::Smoke,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        match self {
            FireSheet::Bonfire01 => 0,
            FireSheet::Bonfire02 => 1,
            FireSheet::Bonfire08 => 2,
            FireSheet::Fire01 => 3,
            FireSheet::Fire02 => 4,
            FireSheet::Smoke => 5,
        }
    }

    #[inline]
    pub const fn cell_h(self) -> u32 {
        match self {
            FireSheet::Bonfire01 | FireSheet::Bonfire02 | FireSheet::Bonfire08 => BASE_H,
            FireSheet::Fire01 | FireSheet::Fire02 | FireSheet::Smoke => FLAME_H,
        }
    }

    /// Compile-time embedded PNG bytes (Pixel Crawler Free Pack, Anokolisa).
    pub fn png_bytes(self) -> &'static [u8] {
        match self {
            FireSheet::Bonfire01 => include_bytes!(
                "../../assets/Pixel Crawler - Free Pack/Environment/Structures/Stations/Bonfire/Bonfire_01-Sheet.png"
            ) as &'static [u8],
            FireSheet::Bonfire02 => include_bytes!(
                "../../assets/Pixel Crawler - Free Pack/Environment/Structures/Stations/Bonfire/Bonfire_02-Sheet.png"
            ) as &'static [u8],
            FireSheet::Bonfire08 => include_bytes!(
                "../../assets/Pixel Crawler - Free Pack/Environment/Structures/Stations/Bonfire/Bonfire_08-Sheet.png"
            ) as &'static [u8],
            FireSheet::Fire01 => include_bytes!(
                "../../assets/Pixel Crawler - Free Pack/Environment/Structures/Stations/Bonfire/Fire_01-Sheet.png"
            ) as &'static [u8],
            FireSheet::Fire02 => include_bytes!(
                "../../assets/Pixel Crawler - Free Pack/Environment/Structures/Stations/Bonfire/Fire_02-Sheet.png"
            ) as &'static [u8],
            FireSheet::Smoke => include_bytes!(
                "../../assets/Pixel Crawler - Free Pack/Environment/Structures/Stations/Bonfire/Smoke-Sheet.png"
            ) as &'static [u8],
        }
    }
}

/// The coal-bed sheet for a base kind.
#[inline]
pub const fn base_sheet(kind: FireBaseKind) -> FireSheet {
    match kind {
        FireBaseKind::StoneRing => FireSheet::Bonfire01,
        FireBaseKind::RockMound => FireSheet::Bonfire02,
        FireBaseKind::EmberPile => FireSheet::Bonfire08,
    }
}

fn decode_sheet(sheet: FireSheet) -> Vec<u8> {
    let img = image::load_from_memory_with_format(sheet.png_bytes(), image::ImageFormat::Png)
        .unwrap_or_else(|e| panic!("embedded fire sheet {sheet:?} must decode: {e}"))
        .to_rgba8();
    let (w, h) = img.dimensions();
    assert_eq!(
        (w, h),
        (SHEET_W, sheet.cell_h()),
        "fire sheet {sheet:?} must be {SHEET_W}×{} (4 frames of 32×{})",
        sheet.cell_h(),
        sheet.cell_h()
    );
    img.into_raw()
}

/// Decoded RGBA pixels (`128 × cell_h × 4`) for one sheet, cached for the process lifetime.
pub fn sheet_pixels(sheet: FireSheet) -> &'static [u8] {
    static BONFIRE_01: OnceLock<Vec<u8>> = OnceLock::new();
    static BONFIRE_02: OnceLock<Vec<u8>> = OnceLock::new();
    static BONFIRE_08: OnceLock<Vec<u8>> = OnceLock::new();
    static FIRE_01: OnceLock<Vec<u8>> = OnceLock::new();
    static FIRE_02: OnceLock<Vec<u8>> = OnceLock::new();
    static SMOKE: OnceLock<Vec<u8>> = OnceLock::new();
    let slot = match sheet {
        FireSheet::Bonfire01 => &BONFIRE_01,
        FireSheet::Bonfire02 => &BONFIRE_02,
        FireSheet::Bonfire08 => &BONFIRE_08,
        FireSheet::Fire01 => &FIRE_01,
        FireSheet::Fire02 => &FIRE_02,
        FireSheet::Smoke => &SMOKE,
    };
    slot.get_or_init(|| decode_sheet(sheet)).as_slice()
}

/// Frame index for a layer phase at elapsed time `t` seconds.
#[inline]
pub fn frame_index(phase: usize, t: f32) -> usize {
    let step = (t * FIRE_FPS).floor() as i64;
    (step + phase as i64).rem_euclid(SHEET_FRAMES as i64) as usize
}

/// One sprite layer in a campfire's stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FireLayerRole {
    Base,
    Smoke,
    SideL,
    SideR,
    Main,
}

impl FireLayerRole {
    /// Stacking z inside the campfire root (camera y-sort still owns the root's z).
    #[inline]
    pub const fn local_z(self) -> i32 {
        match self {
            FireLayerRole::Base => 0,
            FireLayerRole::Smoke => 1,
            FireLayerRole::SideL => 2,
            FireLayerRole::SideR => 3,
            FireLayerRole::Main => 4,
        }
    }

    /// Flame layers get a second copy above the night tint so the fire stays bright at night.
    #[inline]
    pub const fn is_flame(self) -> bool {
        matches!(
            self,
            FireLayerRole::SideL | FireLayerRole::SideR | FireLayerRole::Main
        )
    }
}

/// A single layer of a campfire sprite stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireLayerPlan {
    pub role: FireLayerRole,
    pub sheet: FireSheet,
    /// Cell-centre offset from the campfire root (px right).
    pub dx: i32,
    /// Cell-bottom offset above the ground plane (px up).
    pub dy: i32,
    /// Frame phase offset (0..4).
    pub phase: usize,
    pub flip_x: bool,
}

const fn plan(
    role: FireLayerRole,
    sheet: FireSheet,
    dx: i32,
    dy: i32,
    phase: usize,
    flip_x: bool,
) -> FireLayerPlan {
    FireLayerPlan {
        role,
        sheet,
        dx,
        dy,
        phase,
        flip_x,
    }
}

// Large stone-ring / rock-mound bonfire: main Fire_01 tongue + two Fire_02 side licks.
const RING_LARGE: [FireLayerPlan; 5] = [
    plan(FireLayerRole::Base, FireSheet::Bonfire01, 0, 0, 0, false),
    plan(FireLayerRole::Smoke, FireSheet::Smoke, 0, 0, 1, false),
    plan(FireLayerRole::SideL, FireSheet::Fire02, -6, 4, 1, true),
    plan(FireLayerRole::SideR, FireSheet::Fire02, 10, 4, 3, false),
    plan(FireLayerRole::Main, FireSheet::Fire01, 0, 4, 0, false),
];
const MOUND_LARGE: [FireLayerPlan; 5] = [
    plan(FireLayerRole::Base, FireSheet::Bonfire02, 1, 0, 0, false),
    plan(FireLayerRole::Smoke, FireSheet::Smoke, 1, 0, 1, false),
    plan(FireLayerRole::SideL, FireSheet::Fire02, -5, 4, 1, true),
    plan(FireLayerRole::SideR, FireSheet::Fire02, 11, 4, 3, false),
    plan(FireLayerRole::Main, FireSheet::Fire01, 1, 4, 0, false),
];

// Small ring / mound fire: compact Fire_02 main tongue + one side lick.
const RING_SMALL: [FireLayerPlan; 4] = [
    plan(FireLayerRole::Base, FireSheet::Bonfire01, 0, 0, 0, false),
    plan(FireLayerRole::Smoke, FireSheet::Smoke, 0, 0, 1, false),
    plan(FireLayerRole::SideL, FireSheet::Fire02, -6, 4, 1, true),
    plan(FireLayerRole::Main, FireSheet::Fire02, 0, 4, 0, false),
];
const MOUND_SMALL: [FireLayerPlan; 4] = [
    plan(FireLayerRole::Base, FireSheet::Bonfire02, 1, 0, 0, false),
    plan(FireLayerRole::Smoke, FireSheet::Smoke, 1, 0, 1, false),
    plan(FireLayerRole::SideL, FireSheet::Fire02, -5, 4, 1, true),
    plan(FireLayerRole::Main, FireSheet::Fire02, 1, 4, 0, false),
];

// Ember pile: the low brushfire base sits 10 rows higher in its cell; everything shifts down.
const PILE_SMALL: [FireLayerPlan; 4] = [
    plan(FireLayerRole::Base, FireSheet::Bonfire08, 1, -10, 0, false),
    plan(FireLayerRole::Smoke, FireSheet::Smoke, 1, -10, 1, false),
    plan(FireLayerRole::SideL, FireSheet::Fire02, -5, -6, 2, true),
    plan(FireLayerRole::Main, FireSheet::Fire02, 1, -6, 0, false),
];

/// The layer stack for a campfire base + size.
pub fn layer_plan(base: FireBaseKind, large: bool) -> &'static [FireLayerPlan] {
    match (base, large && base.allows_large()) {
        (FireBaseKind::StoneRing, true) => &RING_LARGE,
        (FireBaseKind::StoneRing, false) => &RING_SMALL,
        (FireBaseKind::RockMound, true) => &MOUND_LARGE,
        (FireBaseKind::RockMound, false) => &MOUND_SMALL,
        (FireBaseKind::EmberPile, _) => &PILE_SMALL,
    }
}

/// The pack's 7-colour flame ramp, dark → hot (for ember particles and UI).
pub const FLAME_RAMP: [[u8; 3]; 7] = [
    [124, 9, 12],
    [145, 24, 14],
    [178, 24, 24],
    [207, 57, 30],
    [222, 83, 37],
    [244, 119, 50],
    [255, 145, 61],
];
/// Warm gold ember dot (brighter than the sheet ramp so 1 px sparks read on any ground).
pub const EMBER_GOLD: [u8; 3] = [255, 190, 95];
/// Hottest ember pixel, used sparingly.
pub const EMBER_HOT: [u8; 3] = [255, 226, 150];

/// A composed RGBA frame (used by previews and the pure art tests).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FireSprite {
    pub width: u32,
    pub height: u32,
    /// Straight RGBA8, `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

/// Compose the visible sprite stack of one campfire at elapsed time `t` into a 56×52
/// preview frame (ground contact row = 47). Night-overlay duplicates are not drawn: they
/// are a runtime layering trick, not part of the day composite.
pub fn composite_frame(base: FireBaseKind, large: bool, t: f32) -> FireSprite {
    let mut pixels = vec![0u8; (COMPOSITE_W * COMPOSITE_H * 4) as usize];
    for layer in layer_plan(base, large) {
        let cell_h = layer.sheet.cell_h();
        let frame = frame_index(layer.phase, t);
        let src = sheet_pixels(layer.sheet);
        let cell_x0 = frame * CELL_W as usize;
        let col0 = (COMPOSITE_W as i32) / 2 + layer.dx - (CELL_W as i32) / 2;
        let row0 = (COMPOSITE_GROUND_ROW as i32) + 1 - layer.dy - cell_h as i32;
        for sy in 0..cell_h as i32 {
            let dy = row0 + sy;
            if dy < 0 || dy >= COMPOSITE_H as i32 {
                continue;
            }
            for sx in 0..CELL_W as i32 {
                let dx = col0 + sx;
                if dx < 0 || dx >= COMPOSITE_W as i32 {
                    continue;
                }
                let sxf = if layer.flip_x { CELL_W as i32 - 1 - sx } else { sx } as usize;
                let so = ((sy as usize * SHEET_W as usize) + cell_x0 + sxf) * 4;
                let sa = src[so + 3] as u32;
                if sa == 0 {
                    continue;
                }
                let doff = ((dy as usize * COMPOSITE_W as usize) + dx as usize) * 4;
                if sa == 255 || pixels[doff + 3] == 0 {
                    if sa == 255 {
                        pixels[doff..doff + 4].copy_from_slice(&src[so..so + 4]);
                    } else {
                        pixels[doff..doff + 3].copy_from_slice(&src[so..so + 3]);
                        pixels[doff + 3] = sa as u8;
                    }
                } else {
                    // Alpha-over (only the soft smoke sheet has partial alpha).
                    let da = pixels[doff + 3] as u32;
                    let out_a = sa + (da * (255 - sa) + 127) / 255;
                    if out_a == 0 {
                        continue;
                    }
                    for c in 0..3 {
                        let num = src[so + c] as u32 * sa
                            + pixels[doff + c] as u32 * da * (255 - sa) / 255;
                        pixels[doff + c] = ((num + out_a / 2) / out_a).min(255) as u8;
                    }
                    pixels[doff + 3] = out_a.min(255) as u8;
                }
            }
        }
    }
    FireSprite {
        width: COMPOSITE_W,
        height: COMPOSITE_H,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bbox(pixels: &[u8], w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
        let mut b: Option<(u32, u32, u32, u32)> = None;
        for y in 0..h {
            for x in 0..w {
                let a = pixels[((y * w + x) * 4 + 3) as usize];
                if a > 0 {
                    b = Some(match b {
                        None => (x, y, x, y),
                        Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                    });
                }
            }
        }
        b
    }

    #[test]
    fn embedded_sheets_decode_with_expected_cells_and_alpha() {
        for sheet in FireSheet::ALL {
            let px = sheet_pixels(sheet);
            assert_eq!(px.len(), (SHEET_W * sheet.cell_h() * 4) as usize, "{sheet:?}");
            let max_a = px.chunks_exact(4).map(|p| p[3]).max().unwrap();
            match sheet {
                FireSheet::Smoke => {
                    assert!(max_a > 0 && max_a <= 40, "smoke must stay a low-alpha wisp");
                }
                _ => {
                    assert_eq!(max_a, 255, "{sheet:?} must be crisp 0/255 alpha");
                    assert!(
                        px.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255),
                        "{sheet:?} must not carry partial alpha"
                    );
                }
            }
            // Every one of the four frames holds art.
            for frame in 0..SHEET_FRAMES {
                let mut has_art = false;
                for y in 0..sheet.cell_h() {
                    for x in 0..CELL_W {
                        let o = ((y * SHEET_W + frame as u32 * CELL_W + x) * 4 + 3) as usize;
                        has_art |= px[o] > 0;
                    }
                }
                assert!(has_art, "{sheet:?} frame {frame} empty");
            }
        }
    }

    #[test]
    fn base_cells_measure_grow_and_ground_row() {
        // Stone ring & rock mound art reaches the cell bottom row; the ember pile sits 10
        // rows higher and must be dropped by exactly that much.
        for kind in FireBaseKind::ALL {
            let px = sheet_pixels(base_sheet(kind));
            for frame in 0..SHEET_FRAMES {
                // Build the 32×32 frame only.
                let mut frame_px = vec![0u8; (CELL_W * BASE_H * 4) as usize];
                for y in 0..BASE_H as usize {
                    let so = (y * SHEET_W as usize + frame * CELL_W as usize) * 4;
                    let doff = y * CELL_W as usize * 4;
                    frame_px[doff..doff + CELL_W as usize * 4]
                        .copy_from_slice(&px[so..so + CELL_W as usize * 4]);
                }
                let (_, y0, _, y1) = bbox(&frame_px, CELL_W, BASE_H).expect("base art");
                assert_eq!(
                    BASE_H - 1 - y1,
                    kind.base_grow() as u32,
                    "{kind:?} frame {frame} ground-row grow"
                );
                assert!(y0 < y1, "{kind:?} frame {frame} must carry real art");
            }
        }
    }

    #[test]
    fn composite_frames_fit_the_canvas_and_move_over_time() {
        for kind in FireBaseKind::ALL {
            for large in [false, true] {
                if large && !kind.allows_large() {
                    continue;
                }
                let mut seen_frames = std::collections::HashSet::new();
                for step in 0..8 {
                    let t = step as f32 / FIRE_FPS;
                    let spr = composite_frame(kind, large, t);
                    assert_eq!(spr.width, COMPOSITE_W);
                    assert_eq!(spr.height, COMPOSITE_H);
                    assert_eq!(spr.pixels.len(), (COMPOSITE_W * COMPOSITE_H * 4) as usize);
                    let (x0, y0, x1, y1) = bbox(&spr.pixels, spr.width, spr.height).expect("composite art");
                    // Everything stays inside the canvas with a transparent border; the base
                    // contacts the ground row and the flame rises above it.
                    assert!(x0 >= 1 && y0 >= 1 && x1 + 1 < spr.width && y1 + 1 < spr.height, "{kind:?} {large} bleeds to canvas edge: {x0},{y0}..{x1},{y1}");
                    assert!(y1 >= COMPOSITE_GROUND_ROW - 1, "{kind:?} {large} floats above ground: bottom {y1}");
                    assert!(y0 < COMPOSITE_GROUND_ROW - 28, "{kind:?} {large} has no tall flame: top {y0}");
                    seen_frames.insert(spr.pixels);
                }
                assert!(seen_frames.len() >= 4, "{kind:?} {large} animation must change frames");
            }
        }
    }

    #[test]
    fn frame_index_wraps_with_phase() {
        assert_eq!(frame_index(0, 0.0), 0);
        assert_eq!(frame_index(1, 0.0), 1);
        assert_eq!(frame_index(3, 0.0), 3);
        assert_eq!(frame_index(0, 4.0 / FIRE_FPS), 0);
        assert_eq!(frame_index(2, 4.0 / FIRE_FPS + 0.01), 2);
        assert_eq!(frame_index(0, -0.01), 3);
    }
}
