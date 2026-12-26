//! Authored pixel-art pipeline for hero fantasy props — restyled art lane:
//! **sunlit ruins frontier** ("cleaner modern fantasy").
//!
//! `art.rs` paints procedural props with rectangles, blobs and stamped detail. This module is
//! the complementary *authored* path: every hero object is drawn once as a text pixel map of
//! single-character palette keys and compiled deterministically into the same [`SpriteImage`]
//! the rest of the terrain pillar already anchors and draws. Nothing is loaded from disk and
//! no Bevy type is involved, so the preview bin and the game share exactly the same art.
//!
//! # World feel
//!
//! The family is built for a bright, ancient, verdant high-fantasy frontier: a wayfarer's
//! sanctuary on old stone. Sun-bleached **limestone** and warm **plaster** walls, rounded
//! **terracotta** tile roofs, patinated **verdigris copper** domes and rails, carved **wood**,
//! **brass** and dark **iron** fittings, **teal** cloth, **cyan** rune-light, broad-leaf
//! greens. Gold thatch and timber-frame cottage shapes were deliberately retired.
//!
//! # Pipeline
//!
//! 1. **Map** — `HUT_MAP` and friends below: equal-width rows of one-character keys, `.`
//!    meaning transparent. Keys are *roles* from the shared palette (never loose hex).
//! 2. **Compile** — [`compile_pixel_map`] validates the rectangle and resolves keys to RGBA.
//! 3. **Outline** — a 1 px 4-neighbour outline in [`OUTLINE`] (`[24, 28, 38]`, the explorer's
//!    cool-dark line) wraps every transparent pixel that touches art. Interior forms are
//!    separated by light planes and tone steps, not by extra outlines.
//! 4. **Glow motes** — a few un-outlined luminous pixels are stamped after the outline so
//!    they read as light, not pebbles: campfire embers (`GLOW_*`) and the waystone's floating
//!    cyan motes (`MAGIC_*`). These are the only exceptions to the closed-outline rule.
//! 5. **Ground shadow** — a soft ellipse of low-alpha shadow is painted only onto still
//!    transparent pixels (never over art), using the same three alpha steps as `art.rs`
//!    (`104 / 78 / 46` of `[12, 18, 28]` at `d < 0.5 / 0.82 / 1.0`).
//!
//! # Anchor convention
//!
//! Identical to `art.rs` and [`SpriteImage::anchor_y`]:
//!
//! * [`SpriteImage::base_offset_y`] is the number of sprite rows that lie **below** the
//!   prop's base line. The base line is the boundary between pixel row
//!   `height - base_offset_y - 1` (last row above the line) and row
//!   `height - base_offset_y` (first row below the line).
//! * Placing a sprite at world point `(base_x, base_y)` puts its top-left corner at
//!   `(base_x - width / 2, base_y - (height - base_offset_y))` — the same formula the
//!   static preview tools use, with `base_x` at the horizontal centre and `base_y` on the
//!   base line.
//! * No opaque art is authored below the base line: rows at and below it may only carry
//!   ground shadow (alpha < 255). The shadow itself may also peek a row or two *above* the
//!   base line beside the art, which is what makes it read as contact shadow.
//! * [`AuthoredProp::footprint_cells`] is `(width, depth)` in 16 px world cells at the
//!   base, centred on `base_x` and ending on `base_y` (see [`footprint_cells`]).
//!
//! # Pixel-map keys
//!
//! `.` is transparent. Every other character is looked up in [`PALETTE_KEYS`]; ramps run
//! from sunlit highlight to cool deep shadow:
//!
//! | Group | Keys (highlight → deep) |
//! |---|---|
//! | outline | `O` |
//! | limestone | `S s z Z V` |
//! | plaster | `P p a A` |
//! | terracotta tile | `T t r R q` |
//! | verdigris copper | `C c e E Q` |
//! | carved wood | `W w u U Y` |
//! | iron | `I i j` |
//! | brass / gold | `G g n N` |
//! | teal cloth | `L l k K` |
//! | blossom | `B b` |
//! | magic cyan | `M` core, `m` cyan, `4` halo, `5` deep |
//! | warm glow / flame | `0` core, `1` warm, `2` ember, `3` deep |
//! | leaf / moss | `6` highlight, `7` light, `8` mid, `9` shadow |
//!
//! # House-style rules (cleaner modern fantasy)
//!
//! * **Big clean forms first.** Shade with 4–5 tone ramps in 2×2+ pixel clusters and stepped
//!   planes; no anti-aliasing, no dithering, no 1 px texture ticks or scattered flower spray.
//!   Hardware (a brass stud, a rune stroke, a spark) is the only deliberate 1 px detail.
//! * **Top-left sun, cool shadow.** Lit top/left planes use the warm highlight/light tones;
//!   shadow planes step into the ramp's violet/blue-teal end. Roof overhangs cast a cool
//!   ambient-occlusion band on the wall; plinths and steps carry AO and a subtle warm bounce
//!   near the ground; metal and stone get rim highlights on upper-left edges.
//! * **Recess & glow.** Doors and windows are recessed (cool inner reveal + lit far jamb);
//!   warm light lives in the glass, lantern openings and flame. Glow halos are deliberate
//!   opaque pixel arcs or motes — binary alpha, no soft gradients outside the shadow pass.
//! * **Crisp opacity.** Every pixel is transparent, ground shadow (`104 / 78 / 46`) or
//!   opaque art. Teal cloth and cyan magic are reserved accents; terracotta, copper,
//!   limestone and plaster carry the mass.
//!
//! # Authoring tips
//!
//! * Keep a one-pixel transparent gutter inside the canvas where the auto-outline may draw.
//!   Art (including explicit `O` interior lines) must stop on row `height - base_offset_y - 2`:
//!   the outline pass then fills the ring row `height - base_offset_y - 1`, and the rows at
//!   and below the base line stay shadow-only. Never paint the ring row yourself — the
//!   auto-outliner would wrap those `O` pixels again and push opaque art below the base line.
//! * Explicit `O` is for interior seams only. Prefer a darker ramp tone over `O` to separate
//!   planes inside the silhouette.
//! * Glow motes must sit outside the outline ring: they are only stamped into pixels that
//!   are still fully transparent after outlining (and before the shadow pass).
//! * Each sprite's `base_offset_y` rows are the minimum shadow room; the shadow ellipse is
//!   centred on the first row below the base line (`height - base_offset_y`), so it also
//!   brushes a row or two above the line beside the art.
//! * Tiling art (`fence`) must keep its left and right seam columns pixel-identical on every
//!   art row (including foliage and its auto-outline cells) so repeated runs join cleanly.
//!
//! # Registry
//!
//! [`authored_props`] lists every authored object with a stable unique `id`, a display
//! `name`, its ground `footprint_cells`, gameplay `tags` and an `art` constructor. Tags are
//! drawn from [`TAG_VOCABULARY`]: `hero`, `structure`, `interactable`, `container`,
//! `light`, `solid`, `decoration`, `tiles_x` (tiles horizontally; only `fence`).
//!
//! The first family is `hut`, `chest_closed`, `signpost`, `rune_stone`, `campfire` and
//! `fence`; `chest_open` (opened chest state) and `well` round the set out. IDs, footprints
//! and tags are unchanged from the first pass; the shapes, sizes and palette were restyled.

use terrain_engine::Rgb;

use super::art::SpriteImage;

// ============================================================================
// Shared "sunlit ruins frontier" palette (the only place colours are written as numbers)
// ============================================================================

/// 1 px cool-dark outline; identical to the explorer palette's outline.
pub const OUTLINE: Rgb = [24, 28, 38];

// Sun-bleached limestone: carved posts, plinths, steps, well curb, standing stones.
pub const STONE_HI: Rgb = [255, 244, 214];
pub const STONE_LIGHT: Rgb = [238, 224, 190];
pub const STONE_MID: Rgb = [206, 190, 168];
pub const STONE_SHADOW: Rgb = [158, 148, 166];
pub const STONE_DEEP: Rgb = [106, 104, 144];

// Warm sandstone plaster wall: sunlit planes step into cool mauve shadow under eaves.
pub const PLASTER_HI: Rgb = [255, 248, 226];
pub const PLASTER_LIGHT: Rgb = [244, 232, 204];
pub const PLASTER_MID: Rgb = [220, 204, 176];
pub const PLASTER_SHADOW: Rgb = [182, 164, 164];

// Rounded terracotta tile roofs: coral highlight, clay mid, plum-violet shadow.
pub const TILE_HI: Rgb = [255, 190, 142];
pub const TILE_LIGHT: Rgb = [242, 150, 104];
pub const TILE_MID: Rgb = [208, 108, 82];
pub const TILE_SHADOW: Rgb = [152, 80, 90];
pub const TILE_DEEP: Rgb = [98, 64, 96];

// Patinated verdigris copper: domes, cupola, well roof, fence caps, rails.
pub const COPPER_HI: Rgb = [200, 244, 222];
pub const COPPER_LIGHT: Rgb = [138, 214, 194];
pub const COPPER_MID: Rgb = [82, 176, 166];
pub const COPPER_SHADOW: Rgb = [48, 128, 136];
pub const COPPER_DEEP: Rgb = [34, 82, 110];

// Carved wood: doors, posts, beams, bucket staves, chests, rails, arrow board.
pub const WOOD_HI: Rgb = [218, 170, 122];
pub const WOOD_LIGHT: Rgb = [180, 128, 90];
pub const WOOD_MID: Rgb = [136, 90, 72];
pub const WOOD_SHADOW: Rgb = [90, 60, 68];
pub const WOOD_DEEP: Rgb = [58, 42, 60];

// Dark wrought iron: straps, hinges, rope hooks, mullions, nails.
pub const IRON_HI: Rgb = [188, 202, 220];
pub const IRON_MID: Rgb = [126, 140, 166];
pub const IRON_SHADOW: Rgb = [80, 88, 118];

// Brass / gold: chest bands and clasps, finials, banner rod and emblem, studs, hoops.
pub const GOLD_HI: Rgb = [255, 238, 166];
pub const GOLD_MID: Rgb = [240, 190, 88];
pub const GOLD_SHADOW: Rgb = [182, 122, 62];
pub const GOLD_DEEP: Rgb = [112, 76, 64];

// Teal cloth: pennants, wall banner, chest-lid lining.
pub const TEAL_HI: Rgb = [154, 228, 214];
pub const TEAL_MID: Rgb = [74, 166, 166];
pub const TEAL_SHADOW: Rgb = [44, 106, 130];
pub const TEAL_DEEP: Rgb = [34, 68, 102];

// Blossom accents tucked into the broad-leaf plants.
pub const BLOSSOM_HI: Rgb = [255, 200, 200];
pub const BLOSSOM_MID: Rgb = [240, 128, 148];

// Cyan rune-light: carved rings, glyphs, rune keystones, floating motes.
pub const MAGIC_CORE: Rgb = [232, 255, 250];
pub const MAGIC_CYAN: Rgb = [96, 236, 240];
pub const MAGIC_HALO: Rgb = [58, 176, 193];
pub const MAGIC_DEEP: Rgb = [34, 104, 140];

// Warm glow: window glass, lantern openings, flames, chest hoard.
pub const GLOW_CORE: Rgb = [255, 252, 214];
pub const GLOW_WARM: Rgb = [255, 214, 112];
pub const GLOW_EMBER: Rgb = [255, 148, 78];
pub const GLOW_DEEP: Rgb = [188, 86, 68];

// Broad-leaf greens, moss and base foliage.
pub const LEAF_HI: Rgb = [178, 232, 122];
pub const LEAF_LIGHT: Rgb = [120, 200, 108];
pub const LEAF_MID: Rgb = [68, 152, 94];
pub const LEAF_SHADOW: Rgb = [38, 100, 84];

/// Colour of the translucent ground shadow before alpha is applied.
pub const SHADOW_RGB: Rgb = [12, 18, 28];

/// Every palette key usable inside a pixel map: `(key, role name, colour)`.
///
/// `.` is the transparent marker and is deliberately not listed.
pub const PALETTE_KEYS: &[(char, &str, Rgb)] = &[
    ('O', "OUTLINE", OUTLINE),
    ('S', "STONE_HI", STONE_HI),
    ('s', "STONE_LIGHT", STONE_LIGHT),
    ('z', "STONE_MID", STONE_MID),
    ('Z', "STONE_SHADOW", STONE_SHADOW),
    ('V', "STONE_DEEP", STONE_DEEP),
    ('P', "PLASTER_HI", PLASTER_HI),
    ('p', "PLASTER_LIGHT", PLASTER_LIGHT),
    ('a', "PLASTER_MID", PLASTER_MID),
    ('A', "PLASTER_SHADOW", PLASTER_SHADOW),
    ('T', "TILE_HI", TILE_HI),
    ('t', "TILE_LIGHT", TILE_LIGHT),
    ('r', "TILE_MID", TILE_MID),
    ('R', "TILE_SHADOW", TILE_SHADOW),
    ('q', "TILE_DEEP", TILE_DEEP),
    ('C', "COPPER_HI", COPPER_HI),
    ('c', "COPPER_LIGHT", COPPER_LIGHT),
    ('e', "COPPER_MID", COPPER_MID),
    ('E', "COPPER_SHADOW", COPPER_SHADOW),
    ('Q', "COPPER_DEEP", COPPER_DEEP),
    ('W', "WOOD_HI", WOOD_HI),
    ('w', "WOOD_LIGHT", WOOD_LIGHT),
    ('u', "WOOD_MID", WOOD_MID),
    ('U', "WOOD_SHADOW", WOOD_SHADOW),
    ('Y', "WOOD_DEEP", WOOD_DEEP),
    ('I', "IRON_HI", IRON_HI),
    ('i', "IRON_MID", IRON_MID),
    ('j', "IRON_SHADOW", IRON_SHADOW),
    ('G', "GOLD_HI", GOLD_HI),
    ('g', "GOLD_MID", GOLD_MID),
    ('n', "GOLD_SHADOW", GOLD_SHADOW),
    ('N', "GOLD_DEEP", GOLD_DEEP),
    ('L', "TEAL_HI", TEAL_HI),
    ('l', "TEAL_MID", TEAL_MID),
    ('k', "TEAL_SHADOW", TEAL_SHADOW),
    ('K', "TEAL_DEEP", TEAL_DEEP),
    ('B', "BLOSSOM_HI", BLOSSOM_HI),
    ('b', "BLOSSOM_MID", BLOSSOM_MID),
    ('M', "MAGIC_CORE", MAGIC_CORE),
    ('m', "MAGIC_CYAN", MAGIC_CYAN),
    ('4', "MAGIC_HALO", MAGIC_HALO),
    ('5', "MAGIC_DEEP", MAGIC_DEEP),
    ('0', "GLOW_CORE", GLOW_CORE),
    ('1', "GLOW_WARM", GLOW_WARM),
    ('2', "GLOW_EMBER", GLOW_EMBER),
    ('3', "GLOW_DEEP", GLOW_DEEP),
    ('6', "LEAF_HI", LEAF_HI),
    ('7', "LEAF_LIGHT", LEAF_LIGHT),
    ('8', "LEAF_MID", LEAF_MID),
    ('9', "LEAF_SHADOW", LEAF_SHADOW),
];

/// Resolve one pixel-map key to its palette colour (`None` for `.` or unknown keys).
pub fn palette_rgb(key: char) -> Option<Rgb> {
    PALETTE_KEYS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, _, rgb)| *rgb)
}

/// Gameplay tag vocabulary understood by [`AuthoredProp::tags`].
pub const TAG_VOCABULARY: &[&str] = &[
    "hero",
    "structure",
    "interactable",
    "container",
    "light",
    "solid",
    "decoration",
    "tiles_x",
];

type Rgba = [u8; 4];

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<Rgba>,
}

/// Compile map rows into a canvas. Panics with an explicit message on empty, ragged or
/// unknown-key maps so authoring mistakes fail loudly in tests and previews.
fn canvas_from_map(rows: &[&str]) -> Canvas {
    assert!(
        !rows.is_empty(),
        "pixel map is empty: expected at least one row"
    );
    let width = rows[0].chars().count();
    assert!(width > 0, "pixel map row 0 is empty");
    let height = rows.len();
    let mut px = vec![[0u8; 4]; width * height];
    for (y, row) in rows.iter().enumerate() {
        let keys: Vec<char> = row.chars().collect();
        assert_eq!(
            keys.len(),
            width,
            "pixel map row {y} has width {}, expected {width}",
            keys.len()
        );
        for (x, key) in keys.into_iter().enumerate() {
            if key == '.' {
                continue;
            }
            let rgb = palette_rgb(key).unwrap_or_else(|| {
                panic!("pixel map row {y} col {x}: unknown palette key '{key}'")
            });
            px[y * width + x] = [rgb[0], rgb[1], rgb[2], 255];
        }
    }
    Canvas {
        w: width as i32,
        h: height as i32,
        px,
    }
}

impl Canvas {
    #[inline]
    fn alpha(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            0
        } else {
            self.px[(y * self.w + x) as usize][3]
        }
    }

    /// Write an opaque palette pixel; later writes overwrite earlier ones.
    #[inline]
    fn set(&mut self, x: i32, y: i32, rgb: Rgb) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = [rgb[0], rgb[1], rgb[2], 255];
        }
    }

    /// Stamp an un-outlined glow mote into a still-transparent pixel (never over art).
    #[inline]
    fn set_mote(&mut self, x: i32, y: i32, rgb: Rgb) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let i = (y * self.w + x) as usize;
            if self.px[i][3] == 0 {
                self.px[i] = [rgb[0], rgb[1], rgb[2], 255];
            }
        }
    }

    /// Add a 1 px 4-neighbour outline around every opaque pixel (same rule as `art.rs`).
    fn outline(&mut self, rgb: Rgb) {
        let mut marks = Vec::new();
        for y in 0..self.h {
            for x in 0..self.w {
                if self.alpha(x, y) != 0 {
                    continue;
                }
                if self.alpha(x - 1, y) != 0
                    || self.alpha(x + 1, y) != 0
                    || self.alpha(x, y - 1) != 0
                    || self.alpha(x, y + 1) != 0
                {
                    marks.push((x, y));
                }
            }
        }
        for (x, y) in marks {
            self.set(x, y, rgb);
        }
    }

    /// Soft contact-shadow ellipse; only transparent pixels are painted, with the same
    /// alpha steps as `art.rs` (`d < 0.5 → 104`, `d < 0.82 → 78`, else `46`).
    fn ground_shadow(&mut self, cx: i32, cy: i32, rx: i32, ry: i32) {
        for y in (cy - ry)..=(cy + ry) {
            for x in (cx - rx)..=(cx + rx) {
                if x < 0 || y < 0 || x >= self.w || y >= self.h {
                    continue;
                }
                let dx = (x - cx) as f32 / (rx as f32 + 0.4);
                let dy = (y - cy) as f32 / (ry as f32 + 0.4);
                let d = dx * dx + dy * dy;
                let i = (y * self.w + x) as usize;
                if d <= 1.0 && self.px[i][3] == 0 {
                    let a = if d < 0.5 {
                        104
                    } else if d < 0.82 {
                        78
                    } else {
                        46
                    };
                    self.px[i] = [SHADOW_RGB[0], SHADOW_RGB[1], SHADOW_RGB[2], a];
                }
            }
        }
    }

    fn finish(self, base_offset_y: u32) -> SpriteImage {
        let mut pixels = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            pixels.extend_from_slice(p);
        }
        SpriteImage {
            width: self.w as u32,
            height: self.h as u32,
            pixels,
            base_offset_y,
        }
    }
}

/// Compile a pixel map exactly as written: no automatic outline, glow motes or shadow.
///
/// The result keeps `base_offset_y == 0`; the authored object builders below use this as
/// the first pipeline step and then add outline, motes and shadow. Panics on empty maps,
/// ragged rows or unknown palette keys (the messages name the offending row/column).
pub fn compile_pixel_map(rows: &[&str]) -> SpriteImage {
    canvas_from_map(rows).finish(0)
}

#[derive(Clone, Copy)]
struct ShadowSpec {
    cx: i32,
    cy: i32,
    rx: i32,
    ry: i32,
}

/// Full authored pipeline: compile map → outline → glow motes → ground shadow → finish.
fn finish_authored(
    rows: &[&str],
    shadow: ShadowSpec,
    base_offset_y: u32,
    motes: &[(i32, i32, Rgb)],
) -> SpriteImage {
    let mut c = canvas_from_map(rows);
    c.outline(OUTLINE);
    for &(x, y, rgb) in motes {
        c.set_mote(x, y, rgb);
    }
    c.ground_shadow(shadow.cx, shadow.cy, shadow.rx, shadow.ry);
    c.finish(base_offset_y)
}

/// Ground cells covered by a footprint of `footprint_cells` when a prop is placed with its
/// base line at `(base_x, base_y)`: inclusive cell rectangle `(x0, x1, y0, y1)` in world
/// cell coordinates. Cells are 16 px (`terrain_engine::CELL_PX`).
pub fn footprint_cells(
    base_x: i32,
    base_y: i32,
    footprint_cells: (u16, u16),
) -> (i32, i32, i32, i32) {
    let half_w = footprint_cells.0 as i32 * 8;
    let depth = footprint_cells.1 as i32 * 16;
    let x0 = (base_x - half_w).div_euclid(16);
    let x1 = (base_x + half_w - 1).div_euclid(16);
    let y0 = (base_y - depth).div_euclid(16);
    let y1 = (base_y - 1).div_euclid(16);
    (x0, x1, y0, y1)
}

// ============================================================================
// Registry
// ============================================================================

/// One authored fantasy object: stable id, display name, ground footprint, tags and art.
#[derive(Clone, Copy, Debug)]
pub struct AuthoredProp {
    /// Stable, unique slug id used by save data, spawners and previews.
    pub id: &'static str,
    /// Human-readable name for tooling and UI.
    pub name: &'static str,
    /// Ground cells occupied at the base as `(width, depth)`; both components are > 0.
    pub footprint_cells: (u16, u16),
    /// Gameplay / tooling tags from [`TAG_VOCABULARY`].
    pub tags: &'static [&'static str],
    /// Builds the final sprite (outline, motes, shadow and base offset included).
    pub art: fn() -> SpriteImage,
}

const AUTHORED_PROPS: &[AuthoredProp] = &[
    AuthoredProp {
        id: "hut",
        name: "Verdigris Wayhouse",
        footprint_cells: (4, 2),
        tags: &["hero", "structure", "solid", "light"],
        art: hut,
    },
    AuthoredProp {
        id: "chest_closed",
        name: "Brassbound Gem Chest",
        footprint_cells: (1, 1),
        tags: &["container", "interactable", "solid"],
        art: chest_closed,
    },
    AuthoredProp {
        id: "signpost",
        name: "Carved Waymark Signpost",
        footprint_cells: (1, 1),
        tags: &["interactable", "decoration", "solid"],
        art: signpost,
    },
    AuthoredProp {
        id: "rune_stone",
        name: "Glowing Waystone",
        footprint_cells: (1, 1),
        tags: &["interactable", "light", "solid"],
        art: rune_stone,
    },
    AuthoredProp {
        id: "campfire",
        name: "Campfire",
        footprint_cells: (1, 1),
        tags: &["interactable", "light", "decoration"],
        art: campfire,
    },
    AuthoredProp {
        id: "fence",
        name: "Carved Post-and-Rail Fence",
        footprint_cells: (1, 1),
        tags: &["structure", "solid", "decoration", "tiles_x"],
        art: fence,
    },
    AuthoredProp {
        id: "chest_open",
        name: "Opened Gem Chest",
        footprint_cells: (1, 1),
        tags: &["container", "interactable", "decoration"],
        art: chest_open,
    },
    AuthoredProp {
        id: "well",
        name: "Verdigris Well",
        footprint_cells: (2, 1),
        tags: &["structure", "interactable", "solid"],
        art: well,
    },
];

/// Every authored fantasy prop, in presentation order.
pub fn authored_props() -> &'static [AuthoredProp] {
    AUTHORED_PROPS
}

/// Look up one authored prop by its stable id.
pub fn authored_prop(id: &str) -> Option<&'static AuthoredProp> {
    AUTHORED_PROPS.iter().find(|p| p.id == id)
}

// ============================================================================
// Object builders
// ============================================================================

fn hut() -> SpriteImage {
    finish_authored(
        HUT_MAP,
        ShadowSpec {
            cx: 44,
            cy: 81,
            rx: 38,
            ry: 2,
        },
        3,
        &[],
    )
}

fn chest_closed() -> SpriteImage {
    finish_authored(
        CHEST_CLOSED_MAP,
        ShadowSpec {
            cx: 8,
            cy: 14,
            rx: 6,
            ry: 1,
        },
        2,
        &[],
    )
}

fn signpost() -> SpriteImage {
    finish_authored(
        SIGNPOST_MAP,
        ShadowSpec {
            cx: 8,
            cy: 24,
            rx: 6,
            ry: 1,
        },
        2,
        &[],
    )
}

fn rune_stone() -> SpriteImage {
    // Un-outlined cyan motes drifting beside the carved ring (stamped after the outline).
    const MOTES: &[(i32, i32, Rgb)] = &[
        (2, 11, MAGIC_CYAN),
        (21, 12, MAGIC_CORE),
        (22, 22, MAGIC_HALO),
        (1, 26, MAGIC_CYAN),
    ];
    finish_authored(
        RUNE_STONE_MAP,
        ShadowSpec {
            cx: 12,
            cy: 38,
            rx: 8,
            ry: 1,
        },
        2,
        MOTES,
    )
}

fn campfire() -> SpriteImage {
    // Un-outlined embers drifting above the flame (stamped after the outline).
    const SPARKS: &[(i32, i32, Rgb)] = &[
        (11, 1, GLOW_CORE),
        (3, 5, GLOW_WARM),
        (14, 4, GLOW_WARM),
        (4, 8, GLOW_EMBER),
        (15, 9, GLOW_EMBER),
    ];
    finish_authored(
        CAMPFIRE_MAP,
        ShadowSpec {
            cx: 9,
            cy: 17,
            rx: 7,
            ry: 1,
        },
        2,
        SPARKS,
    )
}

fn fence() -> SpriteImage {
    finish_authored(
        FENCE_MAP,
        ShadowSpec {
            cx: 8,
            cy: 14,
            rx: 8,
            ry: 1,
        },
        2,
        &[],
    )
}

fn chest_open() -> SpriteImage {
    finish_authored(
        CHEST_OPEN_MAP,
        ShadowSpec {
            cx: 8,
            cy: 17,
            rx: 6,
            ry: 1,
        },
        2,
        &[],
    )
}

fn well() -> SpriteImage {
    finish_authored(
        WELL_MAP,
        ShadowSpec {
            cx: 16,
            cy: 40,
            rx: 13,
            ry: 1,
        },
        2,
        &[],
    )
}

// ============================================================================
// Pixel maps (authored art; see module docs for keys and anchor rules)
// ============================================================================

const HUT_MAP: &[&str] = &[
    "........................................................................................",
    "...........................................Gg..LLLllllkkkKK.............................",
    "...........................................Gg..LLllllkkkK...............................",
    "..........................................GGgg.LlllkkK..................................",
    ".........................................GGGgg.llkK.....................................",
    "..........................................Gggn..........................................",
    "..........................................gnnN..........................................",
    "...........................................Gg...........................................",
    "...........................................Gg...........................................",
    "...........................................Gg...........................................",
    "........................tttttttttttttttrCCCGgcccrrrrrrrrrrrrrrrr........................",
    ".....................TTTTTTTTTTTTTTTTTCCCcCCeccecetrrrrrrrrrrRRRRRR.....................",
    "...................trttttttrttttttrttCCCcCCCecccEeerRRRqRRRRRRqqqqqqq...................",
    "..................rrrrrrrrrrrrrrrrrrCCCCcCCcecccEeeeqqqqqqqqqqqqqqqqqq..................",
    ".................RRRRRRRRRRRRRRRRRRCCCCcCCccecceeEeEEqqqqqqqqqqqqqqqqqq.................",
    ".................tttttRttttttttttRCCCCCcCCcceceeeEEEEERRRRRRRRRRqqqqqqq.................",
    ".................tttttRttttttttttRCCCCcCCccceceeeeQEEERRRRRRRRRRqqqqqqq.................",
    "................rrrrrRrrrrrrrrrrRCCCCCcCcccceeeeeEQEEQQqqqqqqqqqqqqqqqqq................",
    "................TTtTTTTTtTTTTTtTTCCCCCcCccccEeeeEEQEEQQrrrrrRrrrrRqRRRRR................",
    "................ttrttRttrtttttrtRCCCCCccccccEeeeEEQEQQQQRRRRqRRRRqqqqqqq................",
    "...............RRRRRRRRRRRRRRRRRRCCCCCccccceEeeEEEQQQQQQqqqqqqqqqqqqqqqqq...............",
    "...............tttttRttttttttttRCCCCCCeccceeEeEEEEQQQQQQRRRRRRRRRRqqqqqqq...............",
    "...............tttttRttttttttttRCCCCCceccceeEeEEEEQQQQQQRRRRRRRRRRqqqqqqq...............",
    "..............rrrrrRrrrrrrrrrrRrrggggggggggggnnnnnnnnnnnqqqqqqqqqqqqqqqqqq..............",
    "..............TtTTTTTtTTTTTtTTTTTtnnnnnnnnnnnNNNNNNNNNNrrRrrrrrRrrRRRqRRRR..............",
    ".............ttrttRttrtttttrtRtttrssssssssszzzzzzZZZZZRRRqRRRRRqRRRqqqqqqqq.............",
    ".............RRRRRRRRRRRRRRRRRRRRRRRsszzzzZZZZVVVVVVqqqqqqqqqqqqqqqqqqqqqqq.............",
    "............tttttRttttttttttRtttttttSSs0szZZ0ZVVV1VVrrRRRRRRRRRRRRRRqqqqqqqq............",
    "............tttttRttttttttttRtttttttSS000sz000ZZ111VrrRRRRRRRRRRRRRRqqqqqqqq............",
    "...........rrrrrRrrrrrrrrrrRrrrrrrrrSS111sz000ZZ111VRRqqqqqqqqqqqqqqqqqqqqqqq...........",
    "...........TtTTTTTtTTTTTtTTTTTtTTTTTSS111sz111ZZ111VrrqrrrrrRrrrrrRrrRRRqRRRR...........",
    "..........ttrttRttrtttttrtRtttrtttttSS111sz111ZZ111VRRqqqRRRqRRRRRqRRqqqqqqqqq..........",
    "..........RRRRRRRRRRRRRRRRRRRRRRRRRRSS111sz111ZZ111Vqqqqqqqqqqqqqqqqqqqqqqqqqq..........",
    ".........tttttRttttttttttRttttttttttSS222sz222ZZ222VqqqqqqRRRRRRRRRRRRqqqqqqqqq.........",
    ".........tttttRttttttttttRttttttttttSS222sz222ZZ222VqqqqqqRRRRRRRRRRRRqqqqqqqqq.........",
    "........rrrrrRrrrrrrrrrrRrrrrrrrrrrRSS222sz222ZZ222Vqqqqqqqqqqqqqqqqqqqqqqqqqqqq........",
    "........TtTTTTTtTTTTTtTTTTTtTTTTTtTtSS333sz333ZZ333VRRRRRqrrrrrRrrrrrRrRRRRqRRRR........",
    ".......ttrttRttrtttttrtRtttrtttttrRrsszzzzZzzzVVZZZVqqqRqqRRRRRqRRRRRqRRqqqqqqqqq.......",
    "......RRRRRRRRRRRRRRRRRRRRRRRRRRRRRqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq......",
    "......tttttRttttttttttRttttttttttRtrrrrrrrrrqqqqqqqqRRRqqRRRRRRRRRRRRRRRqqqqqqqqqq......",
    ".....tttttRttttttttttRttttttttttRttrrrrrrrrRRRRRRRRRRRqrRRRRRRRRRRRRRRRRRqqqqqqqqqq.....",
    ".....rrrrrRrrrrrrrrrrRrrrrrrrrrrRrrRRRRRRRRRqqqqqqqqqqRRqqqqqqqqqqqqqqqqqqqqqqqqqqq.....",
    "....rrrrrRrrrrrrrrrrRrrrrrrrrrrRrrrRRRRRRRRRRRRRRRRRRRRRRqqqqqqqqqqqqqqqqqqqqqqqqqqq....",
    ".trTTTtTTTTTtTTTTTtTTTTTtTTTTTtTTTttrtttttrtttttrtttttrttrrrRrrrrrRrrrrrRrrRRRqRRRRRqqR.",
    "..TtttrtRtttrtttttrRttttrtttttRtttrrRrrrrRRrrrrrRrrrRrRrrRRRqRRRRRqRRRRRqRRqqqqqqqqqRr..",
    "..TTTTTTTTTTTTTTTTTTTTTTTTTTTTTTTTtttttttttttttttttttttttrrrrrrrrrrrrrrrrrrrRRRRRRRRRR..",
    "...trtttttrtttttrtttttrtttttrtttttRrrrrrRrrrrrRrrrrrRrrrrRqRRRRRqRRRRRqRRRRqqqqqqqqqq...",
    ".....RRRRRqRRRRRqRRRRRqRRRRRqRRRRRqRRRRRqRRRRRqRqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq.....",
    ".........qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq.........",
    ".............ZZZ8ZZZZZZZZZZZZZZZZZZZSSSZZZZZZZZZZZZZZZZZZZZZZZVVVVVVVV8VZZZ.............",
    ".............A778AAAAAAAAAAAAAAAAASSSmSSSAAAAAAAAAAAAAAAZZZZZZZZZZZZ778ZZZZ.............",
    ".............7788aaaaaaaaaaaaaaaSSSS4MmSSZaaaaaaaaaaaaaAA11111111AA7788AAAA.............",
    ".............p88P877PPPPPPPPPPPSSSs5smz5zZZpppppppaaaPP111SSSSSSs11P88A878A.............",
    ".............ppPP7788PPPPPPPPSSSSSsss5zzzzZZZpppppaaaa11SSSSSSSssss1aaA7888.............",
    ".............GgII888IiiiignPSSSSzzVVszzVzZzZZZppppaaa11sSSSSSSsssszZ1a8A88A.............",
    ".............pp78lllkllkKPPPSSSzVVVVVVVVVZZZZZppppaaa1ssSSS1Uu11szZZ788AAAA.............",
    ".............p7889llkllkKaPssszVVVVWWWWVVZZZZZZpppaaaSSSS001Uu111zz7889AAAA.............",
    ".............pp88lllkllkKassszVVVWuWWWWuWZZZVZZZppaaaSSS0001Uu1111ZZ8BbAAAA.............",
    ".............8pPLlllkllkKassszVVWWUwWWWUwWZZVZZZppaaSSSS1011Uu11111ZVbbAAAA.............",
    ".............8pPLlllGllkKasszVVVWwUwwwwUwwZZZVZZppaaSSS10111Uu11112VVVAAAAA.............",
    ".............ppBbllgGglkKazzZVVIGgIIIGgIIwuZZVVVppaaSSSUUUUUUUUUUUUUVVVAAAA.............",
    ".............ppbblnGgGnkKasszVVinniiinnjjwuZZVZZppaaSSSuuuuuuuuuuuuuVVVAAAA.............",
    ".............pppLllggglkKasszVVWwwUwwwwUwwuZZVZZZpaaSSs11111Uu12222VVVVAAAA.............",
    ".............pppLlllnllkKasszVVWwwUwwwnnwwuZZVZZZpaaSss12222Uu22223VVVAAAAA.............",
    ".............pppLllkkllkKasszVVWwwUwwwGgwwuZZVZZZpaassss2222Uu22233VVVAAAAA.............",
    ".............pppLllkkllkKazzZVVWwwUwwwgnwwuZZVVVVpaaAsszz222Uu2233VVVVAAAAA.............",
    "...........7.ppplkkKKkkKKasszVVIGgIIIGgIIuUZZVZZZppaAszZzZ22Uu233VVVVAAAAAA.............",
    "........777..ppplkkpppkKKasszVVinniiinnjjuUZZVZZZppaaAZZZZZVUuVVVVVVAAAAAAA.............",
    ".......677888ppplkkpppkKKasszVVuUUYUUUUYUUYZZVZZZppaaaAZZZVVVVVVVVVAAAAAAAA.............",
    ".......7Bb88.ppalkppppaKKpsszVVuUUYUUUUYUUYZZVZZZpaaaaaAAVVVVVVVVVAAAAAAAA778...........",
    "........bb8SS7SSSSSSSSSSSSSSSSSSSSSSSssssssssssssssssssssssssssszzzzzzzzz778Bb..........",
    "......7778SS8SSSSSSSSSSSzSSSSSSSSSsssssssssssszzzzzssssssssssssszzzzzzzzz788bb..........",
    ".....777888zzzzzzzzzzzzzzsssssssssssssszzzzzzzzzzzzZZZZZZZZZZZZZZZZZZZZZZZ887788........",
    ".....77Bb89s778sszsssssszSSsszsssssssszszzzzzZzzzzzzZZZZZZVZZZZZZVZZVVVVVVV7788Bb.......",
    ".....78bb8977889SzsssssszzzzzzzzzzzzzzzzZZZZZZZZZZzzZZZZZZVZzzzZZVZZVVVVVVV7888bb.......",
    "......8889s7Bb89zzzzzzSSSSSSSSSSSSSSSssssssssssssssssVVVVVVVZZZVVVVVVVVVVVVV8899........",
    "........7888bb9szsssssSSSSSSSSSSSssssssssssssssszzzzzZZVZZZZZZZVZZZZVVVV788VVV888.......",
    ".......788889ssszssssssSssssssssssssssszzzzzzzzzzzzzzZZVZZZZZZZVZZZZVVV78889V78899......",
    ".......888999zzzzzzzzzSSsssssszssssszssszzZzzzzZzzzzzVVVVVVVVVVVVVVVVVV88Bb9V88899......",
    "........8999ZZZZZZZZZZzzzzzzzzzzzzzzzZZZZZZZZZZZZZZZZVVVVVVVVVVVVVVVVVVV8bbVVV899.......",
    "........................................................................................",
    "........................................................................................",
    "........................................................................................",
    "........................................................................................",
];

const CHEST_CLOSED_MAP: &[&str] = &[
    "................",
    "................",
    ".....GWWwwg.....",
    "...wGgWWwugnu...",
    "..WwGgWwwugnuU..",
    "..WwGgWggugnuU..",
    "..WwgggMmnnNuU..",
    "..uUnNUm4UNNUY..",
    "..WWGgWgnwgnwU..",
    "..WwggwwuugnuU..",
    "..wwnnwwuunNuU..",
    "..wunNwuuUnNUY..",
    "..uUNNuUUYNNUY..",
    "................",
    "................",
    "................",
];

const SIGNPOST_MAP: &[&str] = &[
    "................",
    "......Ggn.......",
    "......WwuLLllkK.",
    "......WwuLllk...",
    "......Wwulk.....",
    "......WwuW......",
    "......WwuWw.....",
    ".WgWWwwwwWWw....",
    ".WWwLwwwwWWww...",
    ".wwlLlwwwwwwwW..",
    ".wwukuuuuuuUU...",
    ".uuuuuUnUuuU....",
    "......WwuuU.....",
    "......GgnU......",
    "......Wwu.......",
    "......WuU.......",
    "......WuU.......",
    "......Wwu.......",
    "......WuU.......",
    "..67..Wwu...7...",
    ".77.SsZZZzsS77..",
    ".B8SSsszzZZV889.",
    "...ssszzZZZVV9..",
    "................",
    "................",
    "................",
];

const RUNE_STONE_MAP: &[&str] = &[
    "........................",
    "........................",
    "..........SSzz..........",
    "........SSSssszz........",
    ".......SSSSssszzz.......",
    ".......SSSsszzZZZ.......",
    "......87SsssszzZZZ......",
    "......9SsszzZZZVVV......",
    ".....8SSsszzZZZVVV......",
    "......SSss4444ZVVZ......",
    "......SS44MMMM44VZ......",
    "......44MMMMMMMm45......",
    "......4MMMMzZMmmm5......",
    "......MMMszzZZZm44......",
    "......MMSszzMZZV44......",
    "......MMSszmMmZV4m......",
    ".....MMsss4mMm4VVmm.....",
    ".....MMssszmMmZVVmm.....",
    ".....MMMsszzMZZVmmm.....",
    ".....4MmsszzmZZVmm5.....",
    ".....4mmmszz4ZZmmm5.....",
    ".....S4m444zZmmmm5V.....",
    ".....S5544mmmmmm55V.....",
    ".....SSs55mmmm55VVZ.....",
    ".....SSsss5555ZVVZV.....",
    ".....SSssszzZZZVVZV.....",
    ".....SSssszzZZZVzVV.....",
    ".....SSssszzZZZVzVV.....",
    ".....SSssszzZZZVVVV.....",
    ".....SSssszzZZZVVVV.....",
    "....SSSSsszzzZZZVVVV....",
    "....SSSSsszzzZZZVVVV....",
    "....SSsssszzzZZZVVVV78..",
    "..777SsssszzzZZ87VV7Bb8.",
    ".6Bb88sssszzzZZZV8V7bb9.",
    ".7bb889ssszzzZZZVV9V89..",
    "..888S888szzzZZZ88VV88..",
    "........................",
    "........................",
    "........................",
];

const CAMPFIRE_MAP: &[&str] = &[
    "..................",
    ".........1........",
    "........212.......",
    ".......21012......",
    "......2100012.....",
    ".....321000123....",
    ".....321000123....",
    ".....221101123....",
    "......3211123.....",
    "......3221223.....",
    ".......32223......",
    ".zs1WwuYYYuwwW1zz.",
    ".sz2WwuUYYuwww2zZ.",
    ".ZzZwuUUYYUuuuZZZ.",
    ".....zs1211zz.....",
    ".....Z2Z32Z2Z.....",
    "..................",
    "..................",
    "..................",
];

const FENCE_MAP: &[&str] = &[
    "................",
    "................",
    "......CCcc......",
    ".....CCcceE.....",
    ".....eeEEQQ.....",
    ".....zzZZVV.....",
    "wWWWwSSszZVWWwww",
    "uuuuuSsszZVuuuuu",
    ".....szzZVV.....",
    "uwwwusszzZVwwuuu",
    "UUUUSSsszzZVUUUU",
    ".77.ssszzZZV.77.",
    ".89.zzZZZVVV.89.",
    "................",
    "................",
    "................",
];

const CHEST_OPEN_MAP: &[&str] = &[
    "................",
    "................",
    ".....GGggnn.....",
    "...GgLLllkknn...",
    "..gWllllkkkkun..",
    "..gwkllkkkkKuN..",
    "..nukkkkkKKKUN..",
    "..WWwwwwwwwuuU..",
    "...VV1YY0YY1V...",
    "...VgGGggMmgV...",
    "...YGgggnm4gY...",
    "..WWGgWWwwgnwU..",
    "..WwggWGGwgnuU..",
    "..wwnnwnnunNuU..",
    "..wunNwuuunNuY..",
    "..uUNNuUUUNNYY..",
    "................",
    "................",
    "................",
];

const WELL_MAP: &[&str] = &[
    "................................",
    "...............Gg...............",
    "..............GGgg..............",
    "............CCggnncc............",
    ".........CCCcCCCccccece.........",
    "........CCCcCCCCeccccEee........",
    ".......CCCCcCCCceccccEeee.......",
    "......CCCCcCCCcceccceeEeeE......",
    ".....CCCCCcCCCccecceeeEeEEE.....",
    "....CCCCCcCCCcccecceeeeEEEEE....",
    "...CCCCCCcCCcccceceeeeeQEEEEQ...",
    "...CCCCCCcCCcccceeeeeeEQEEEQQ...",
    "...CCCCCCcCcccccEeeeeeEQEEEQQ...",
    "..CCCCCCcCccccccEeeeeEEEQEQQQQ..",
    "..CCCCCCccccccceEeeeEEEEQQQQQQ..",
    "..CCCCCCcccccceeEeeEEEEEQQQQQQ..",
    "..CCCCCCeccccceeEeeEEEEEQQQQQQ..",
    "..CCCCCcecccceeeEeEEEEEQQQQQQQ..",
    ".CCCcCCCCccccceccceEeeeeEeEEEQE.",
    "..eeEeeeeEeeeeEeEEEQEEEEQQQQQG..",
    "......Wwu..............wuU..Ig..",
    "......WwuWWWWWWWWWWWWWWwuUIii...",
    "......GgnwwuwwwwuwwwuwwgnN......",
    "......WwuUuUuuuuUuuuUuUwuU......",
    "......uUU......pa......UYY......",
    "......Wwu..ipppsszzzj..wuU......",
    "......Wwu..iWWwwuuuUi..wuU......",
    "......gnN...GggnnnNN7..nNN......",
    "......Wwu.z8zzszsZZZZ..wuU......",
    ".....zzSSzKKKKKKKQQQQZzzZV......",
    "..87zSSsKKKKLcEEKQQQQQQZzz8V....",
    "...zzSsKKKKKccKKKQQQQQQQZzz8....",
    "...zSSSssVVVVVVVQQQQQQZZzzzV....",
    "....sSzSSSSssssVsssszzzzzzVZ....",
    "....ZZZZSSSszssssssszzzVVVVV78..",
    "..77ssSSszszzzzzzzzZZZZVVVV7788.",
    ".Bb88zsszzzzzzzzZZZZZZZVVVV7Bb9.",
    ".bb88sssszszSSSzzzzZZZZVVVVVbb..",
    "..888ZZZZZZ88ZZVVV88VVVVVVV888..",
    "................................",
    "................................",
    "................................",
];

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Every authored pixel map, in registry order (used by palette/hex/lint checks).
    const ALL_MAPS: &[&[&str]] = &[
        HUT_MAP,
        CHEST_CLOSED_MAP,
        SIGNPOST_MAP,
        RUNE_STONE_MAP,
        CAMPFIRE_MAP,
        FENCE_MAP,
        CHEST_OPEN_MAP,
        WELL_MAP,
    ];

    fn sprites() -> Vec<(&'static AuthoredProp, SpriteImage)> {
        authored_props().iter().map(|p| (p, (p.art)())).collect()
    }

    fn pixel(spr: &SpriteImage, x: u32, y: u32) -> [u8; 4] {
        let o = ((y * spr.width + x) * 4) as usize;
        [
            spr.pixels[o],
            spr.pixels[o + 1],
            spr.pixels[o + 2],
            spr.pixels[o + 3],
        ]
    }

    fn rgb(spr: &SpriteImage, x: u32, y: u32) -> Rgb {
        let p = pixel(spr, x, y);
        [p[0], p[1], p[2]]
    }

    fn alpha(spr: &SpriteImage, x: u32, y: u32) -> u8 {
        pixel(spr, x, y)[3]
    }

    #[test]
    fn pixel_map_compiles_keys_and_transparency() {
        let spr = compile_pixel_map(&[".O..", "Wwu1", "SszZ"]);
        assert_eq!((spr.width, spr.height, spr.base_offset_y), (4, 3, 0));
        assert_eq!(spr.pixels.len(), 4 * 3 * 4);
        assert_eq!(pixel(&spr, 0, 0), [0, 0, 0, 0], "'.' is transparent");
        assert_eq!(pixel(&spr, 1, 0), [OUTLINE[0], OUTLINE[1], OUTLINE[2], 255]);
        assert_eq!(rgb(&spr, 0, 1), WOOD_HI);
        assert_eq!(rgb(&spr, 1, 1), WOOD_LIGHT);
        assert_eq!(rgb(&spr, 2, 1), WOOD_MID);
        assert_eq!(rgb(&spr, 3, 1), GLOW_WARM);
        assert_eq!(rgb(&spr, 0, 2), STONE_HI);
        assert_eq!(rgb(&spr, 1, 2), STONE_LIGHT);
        assert_eq!(rgb(&spr, 2, 2), STONE_MID);
        assert_eq!(rgb(&spr, 3, 2), STONE_SHADOW);
        assert_eq!(spr.anchor_y(), -0.5, "a raw map keeps base_offset_y == 0");
        for p in spr.pixels.chunks_exact(4) {
            assert!(p[3] == 0 || p[3] == 255);
        }
    }

    #[test]
    fn pixel_map_is_deterministic() {
        let a = compile_pixel_map(&["Ww", "uU"]);
        let b = compile_pixel_map(&["Ww", "uU"]);
        assert_eq!(a.pixels, b.pixels);
    }

    #[test]
    #[should_panic(expected = "pixel map is empty")]
    fn pixel_map_rejects_empty_input() {
        compile_pixel_map(&[]);
    }

    #[test]
    #[should_panic(expected = "pixel map row 0 is empty")]
    fn pixel_map_rejects_empty_first_row() {
        compile_pixel_map(&[""]);
    }

    #[test]
    #[should_panic(expected = "pixel map row 1 has width 2, expected 3")]
    fn pixel_map_rejects_ragged_rows() {
        compile_pixel_map(&["...", ".."]);
    }

    #[test]
    #[should_panic(expected = "pixel map row 0 is empty")]
    fn pixel_map_rejects_empty_rows_even_with_more_rows() {
        // The empty first row is diagnosed as empty before the wider second row is read.
        compile_pixel_map(&["", ".."]);
    }

    #[test]
    #[should_panic(expected = "pixel map row 1 has width 0, expected 2")]
    fn pixel_map_rejects_empty_later_row() {
        compile_pixel_map(&["..", ""]);
    }

    #[test]
    #[should_panic(expected = "unknown palette key '?'")]
    fn pixel_map_rejects_unknown_keys() {
        compile_pixel_map(&["...", ".?."]);
    }

    #[test]
    #[should_panic(expected = "pixel map row 1 col 1: unknown palette key 'X'")]
    fn pixel_map_error_names_row_and_column() {
        compile_pixel_map(&["...", ".X."]);
    }

    #[test]
    fn palette_keys_are_unique_single_chars() {
        let mut keys = HashSet::new();
        let mut roles = HashSet::new();
        for &(key, role, _) in PALETTE_KEYS {
            assert!(
                key != '.' && !key.is_whitespace(),
                "bad palette key {key:?} for {role}"
            );
            assert!(
                key.is_ascii(),
                "palette keys must be single ASCII chars: {role}"
            );
            assert!(keys.insert(key), "duplicate palette key {key:?} ({role})");
            assert!(roles.insert(role), "duplicate palette role name {role}");
            assert_eq!(
                palette_rgb(key),
                Some(PALETTE_KEYS.iter().find(|e| e.0 == key).unwrap().2)
            );
        }
        assert_eq!(keys.len(), PALETTE_KEYS.len());
        assert_eq!(palette_rgb('.'), None);
        assert_eq!(palette_rgb('?'), None);
    }

    #[test]
    fn palette_exposes_the_new_world_roles() {
        let roles: Vec<&str> = PALETTE_KEYS.iter().map(|(_, role, _)| *role).collect();
        for want in [
            // structure & surfaces
            "OUTLINE",
            "STONE_HI",
            "STONE_LIGHT",
            "STONE_MID",
            "STONE_SHADOW",
            "STONE_DEEP",
            "PLASTER_HI",
            "PLASTER_LIGHT",
            "PLASTER_MID",
            "PLASTER_SHADOW",
            "TILE_HI",
            "TILE_LIGHT",
            "TILE_MID",
            "TILE_SHADOW",
            "TILE_DEEP",
            "COPPER_HI",
            "COPPER_LIGHT",
            "COPPER_MID",
            "COPPER_SHADOW",
            "COPPER_DEEP",
            "WOOD_HI",
            "WOOD_LIGHT",
            "WOOD_MID",
            "WOOD_SHADOW",
            "WOOD_DEEP",
            "IRON_HI",
            "IRON_MID",
            "IRON_SHADOW",
            "GOLD_HI",
            "GOLD_MID",
            "GOLD_SHADOW",
            "GOLD_DEEP",
            "TEAL_HI",
            "TEAL_MID",
            "TEAL_SHADOW",
            "TEAL_DEEP",
            "BLOSSOM_HI",
            "BLOSSOM_MID",
            "MAGIC_CORE",
            "MAGIC_CYAN",
            "MAGIC_HALO",
            "MAGIC_DEEP",
            "GLOW_CORE",
            "GLOW_WARM",
            "GLOW_EMBER",
            "GLOW_DEEP",
            "LEAF_HI",
            "LEAF_LIGHT",
            "LEAF_MID",
            "LEAF_SHADOW",
        ] {
            assert!(roles.contains(&want), "palette role {want} is missing");
        }
        assert_eq!(roles.len(), PALETTE_KEYS.len());
        assert_eq!(
            OUTLINE,
            [24, 28, 38],
            "outline matches the explorer outline"
        );
    }

    #[test]
    fn palette_deep_tones_lean_cool() {
        // The restyle replaces the golden-brown ramp ends with violet / blue-teal shadows.
        assert!(
            STONE_DEEP[2] > STONE_DEEP[0],
            "stone deep shadow should be violet-blue"
        );
        assert!(
            COPPER_DEEP[2] > COPPER_DEEP[0],
            "copper deep shadow should be blue-teal"
        );
        assert!(
            TILE_DEEP[2] > TILE_DEEP[1],
            "tile deep shadow should be plum, not warm brown"
        );
        assert!(
            TILE_SHADOW[2] > TILE_SHADOW[1],
            "tile shadow should lean violet"
        );
        assert!(
            WOOD_DEEP[2] > WOOD_DEEP[1],
            "wood deep shadow should lean cool plum"
        );
        // The mass colours are warm sunlit clay / cream / verdigris, not gold thatch.
        assert!(TILE_LIGHT[0] > TILE_LIGHT[2] && TILE_LIGHT[0] > TILE_LIGHT[1]);
        assert!(STONE_HI[0] >= STONE_HI[2] && STONE_HI[0] >= STONE_HI[1]);
        assert!(COPPER_MID[1] > COPPER_MID[0] && COPPER_MID[1] > COPPER_MID[2]);
    }

    #[test]
    fn every_palette_role_is_used_by_the_object_family() {
        let mut used: HashSet<char> = HashSet::new();
        for &rows in ALL_MAPS {
            for row in rows {
                for ch in row.chars() {
                    if ch != '.' {
                        assert!(palette_rgb(ch).is_some(), "map uses unknown key '{ch}'");
                        used.insert(ch);
                    }
                }
            }
        }
        // `O` is applied by the outline pass itself; the outline also appears in maps.
        used.insert('O');
        for &(key, role, _) in PALETTE_KEYS {
            assert!(
                used.contains(&key),
                "palette role {role} ('{key}') is unused by the family"
            );
        }
    }

    #[test]
    fn registry_ids_and_names_are_unique_and_non_empty() {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for prop in authored_props() {
            assert!(!prop.id.is_empty(), "empty prop id");
            assert!(!prop.name.is_empty(), "empty prop name for {}", prop.id);
            assert!(ids.insert(prop.id), "duplicate prop id {}", prop.id);
            assert!(names.insert(prop.name), "duplicate prop name {}", prop.name);
            assert!(
                prop.id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_' || c == '-'),
                "prop id '{}' should be a stable lowercase slug",
                prop.id
            );
            assert!(authored_prop(prop.id).is_some());
        }
    }

    #[test]
    fn footprints_are_positive_and_tags_known() {
        for prop in authored_props() {
            let (w, d) = prop.footprint_cells;
            assert!(w > 0 && d > 0, "{}: footprint must be positive", prop.id);
            assert!(w <= 8 && d <= 8, "{}: implausibly large footprint", prop.id);
            assert!(!prop.tags.is_empty(), "{}: no tags", prop.id);
            let mut seen = HashSet::new();
            for tag in prop.tags {
                assert!(
                    TAG_VOCABULARY.contains(tag),
                    "{}: unknown tag '{tag}'",
                    prop.id
                );
                assert!(seen.insert(*tag), "{}: duplicate tag '{tag}'", prop.id);
            }
            assert!(
                prop.tags
                    .iter()
                    .any(|t| ["structure", "container", "decoration", "interactable"].contains(t)),
                "{}: needs a gameplay/placement role tag",
                prop.id
            );
        }
        let fence = authored_prop("fence").expect("fence registered");
        assert!(fence.tags.contains(&"tiles_x"));
        for prop in authored_props() {
            if prop.id != "fence" {
                assert!(
                    !prop.tags.contains(&"tiles_x"),
                    "{}: only the fence tiles",
                    prop.id
                );
            }
        }
    }

    #[test]
    fn first_fantasy_family_is_registered_with_brief_dimensions() {
        // (id, width, height, footprint, tags) — ids, footprints and tags are unchanged from
        // the first pass; only the art (and therefore some sizes) was restyled.
        let expect: &[(&str, u32, u32, (u16, u16), &[&str])] = &[
            (
                "hut",
                88,
                84,
                (4, 2),
                &["hero", "structure", "solid", "light"],
            ),
            (
                "chest_closed",
                16,
                16,
                (1, 1),
                &["container", "interactable", "solid"],
            ),
            (
                "signpost",
                16,
                26,
                (1, 1),
                &["interactable", "decoration", "solid"],
            ),
            (
                "rune_stone",
                24,
                40,
                (1, 1),
                &["interactable", "light", "solid"],
            ),
            (
                "campfire",
                18,
                19,
                (1, 1),
                &["interactable", "light", "decoration"],
            ),
            (
                "fence",
                16,
                16,
                (1, 1),
                &["structure", "solid", "decoration", "tiles_x"],
            ),
        ];
        for &(id, w, h, footprint, tags) in expect {
            let prop = authored_prop(id).unwrap_or_else(|| panic!("missing required prop {id}"));
            let spr = (prop.art)();
            assert_eq!((spr.width, spr.height), (w, h), "{id}: size");
            assert_eq!(prop.footprint_cells, footprint, "{id}: footprint");
            assert_eq!(prop.tags, tags, "{id}: tags");
        }
        let hut = (authored_prop("hut").unwrap().art)();
        assert!(
            (80..=96).contains(&hut.width) && (72..=86).contains(&hut.height),
            "hut outside the restyle size range: {}x{}",
            hut.width,
            hut.height
        );
        let sign = (authored_prop("signpost").unwrap().art)();
        assert_eq!(
            (sign.width, sign.height),
            (16, 26),
            "signpost carries the arrow + pennant"
        );
        let rune = (authored_prop("rune_stone").unwrap().art)();
        assert_eq!((rune.width, rune.height), (24, 40));
        let well = (authored_prop("well").unwrap().art)();
        assert_eq!((well.width, well.height), (32, 42));
    }

    #[test]
    fn optional_family_members_round_out_the_set() {
        // (id, width, height, footprint, tags)
        let expect: &[(&str, u32, u32, (u16, u16), &[&str])] = &[
            (
                "chest_open",
                16,
                19,
                (1, 1),
                &["container", "interactable", "decoration"],
            ),
            (
                "well",
                32,
                42,
                (2, 1),
                &["structure", "interactable", "solid"],
            ),
        ];
        for &(id, w, h, footprint, tags) in expect {
            let prop = authored_prop(id).unwrap_or_else(|| panic!("missing optional prop {id}"));
            let spr = (prop.art)();
            assert_eq!((spr.width, spr.height), (w, h), "{id}: size");
            assert_eq!(prop.footprint_cells, footprint, "{id}: footprint");
            assert_eq!(prop.tags, tags, "{id}: tags");
        }
        assert_eq!(
            authored_props().len(),
            8,
            "required six + optional chest_open and well"
        );
    }

    #[test]
    fn the_hero_piece_uses_the_new_world_materials() {
        // The wayhouse must read as terracotta + verdigris copper + limestone + teal + glow,
        // not as the retired golden-thatch / timber-frame cottage.
        let hut = (authored_prop("hut").unwrap().art)();
        let mut counts = std::collections::HashMap::new();
        for px in hut.pixels.chunks_exact(4) {
            if px[3] == 255 {
                *counts.entry([px[0], px[1], px[2]]).or_insert(0usize) += 1;
            }
        }
        let count = |c: Rgb| *counts.get(&c).unwrap_or(&0);
        let tile = count(TILE_HI)
            + count(TILE_LIGHT)
            + count(TILE_MID)
            + count(TILE_SHADOW)
            + count(TILE_DEEP);
        let copper = count(COPPER_HI)
            + count(COPPER_LIGHT)
            + count(COPPER_MID)
            + count(COPPER_SHADOW)
            + count(COPPER_DEEP);
        let stone = count(STONE_HI)
            + count(STONE_LIGHT)
            + count(STONE_MID)
            + count(STONE_SHADOW)
            + count(STONE_DEEP);
        let plaster =
            count(PLASTER_HI) + count(PLASTER_LIGHT) + count(PLASTER_MID) + count(PLASTER_SHADOW);
        let teal = count(TEAL_HI) + count(TEAL_MID) + count(TEAL_SHADOW) + count(TEAL_DEEP);
        let glow = count(GLOW_CORE) + count(GLOW_WARM) + count(GLOW_EMBER) + count(GLOW_DEEP);
        let magic = count(MAGIC_CORE) + count(MAGIC_CYAN) + count(MAGIC_HALO) + count(MAGIC_DEEP);
        assert!(tile >= 900, "terracotta roof mass too small ({tile} px)");
        assert!(
            copper >= 150,
            "verdigris copper dome too small ({copper} px)"
        );
        assert!(
            stone >= 350,
            "limestone plinth/steps too small ({stone} px)"
        );
        assert!(plaster >= 250, "plaster wall too small ({plaster} px)");
        assert!(teal >= 40, "teal cloth accents missing ({teal} px)");
        assert!(glow >= 30, "warm window/lantern glow missing ({glow} px)");
        assert!(magic >= 4, "cyan rune keystone missing ({magic} px)");
        assert!(
            tile > copper * 2,
            "terracotta should carry the roof mass, copper the accent"
        );
    }

    #[test]
    fn art_is_deterministic_for_every_prop() {
        for prop in authored_props() {
            let a = (prop.art)();
            let b = (prop.art)();
            assert_eq!(
                a.pixels, b.pixels,
                "{}: art must be a pure function",
                prop.id
            );
            assert_eq!(a.base_offset_y, b.base_offset_y);
        }
    }

    #[test]
    fn every_sprite_is_well_formed_and_non_empty() {
        for (prop, spr) in sprites() {
            assert!(
                spr.width >= 12 && spr.height >= 16,
                "{}: implausibly small",
                prop.id
            );
            assert_eq!(
                spr.pixels.len(),
                (spr.width * spr.height * 4) as usize,
                "{}: RGBA length",
                prop.id
            );
            assert!(
                spr.base_offset_y > 0 && spr.base_offset_y < spr.height,
                "{}: bad base offset",
                prop.id
            );
            let a = spr.anchor_y();
            assert!(
                a > -0.5 && a < 0.5,
                "{}: anchor {a} outside the sprite",
                prop.id
            );
            let opaque = spr.pixels.chunks_exact(4).filter(|p| p[3] == 255).count();
            let transparent = spr.pixels.chunks_exact(4).filter(|p| p[3] == 0).count();
            assert!(opaque > 30, "{}: too little art ({opaque} px)", prop.id);
            assert!(
                transparent > 20,
                "{}: sprite must have transparent background",
                prop.id
            );
            for (x, y) in [
                (0, 0),
                (spr.width - 1, 0),
                (0, spr.height - 1),
                (spr.width - 1, spr.height - 1),
            ] {
                assert_eq!(
                    alpha(&spr, x, y),
                    0,
                    "{}: corner ({x},{y}) must be transparent",
                    prop.id
                );
            }
        }
    }

    #[test]
    fn alpha_is_crisp_and_shadows_are_the_only_translucency() {
        for (prop, spr) in sprites() {
            for (i, px) in spr.pixels.chunks_exact(4).enumerate() {
                let a = px[3];
                assert!(
                    matches!(a, 0 | 46 | 78 | 104 | 255),
                    "{}: unexpected alpha {a} at pixel {i}",
                    prop.id
                );
                if a == 0 {
                    assert_eq!(
                        &px[..3],
                        &[0, 0, 0],
                        "{}: transparent pixel {i} carries colour",
                        prop.id
                    );
                } else if a != 255 {
                    assert_eq!(
                        &px[..3],
                        &SHADOW_RGB[..],
                        "{}: partial alpha is reserved for the ground shadow (pixel {i})",
                        prop.id
                    );
                }
            }
        }
    }

    #[test]
    fn base_line_is_clean_and_shadow_sits_below_it() {
        for (prop, spr) in sprites() {
            let below = spr.height - spr.base_offset_y;
            assert!(below > 0);
            for y in below..spr.height {
                for x in 0..spr.width {
                    assert_ne!(
                        alpha(&spr, x, y),
                        255,
                        "{}: opaque art below the base line at ({x},{y})",
                        prop.id
                    );
                }
            }
            let last = below - 1;
            assert!(
                (0..spr.width).any(|x| alpha(&spr, x, last) == 255),
                "{}: row {last} above the base line should hold outlined art",
                prop.id
            );
            let mut shadow = 0usize;
            for y in 0..spr.height {
                for x in 0..spr.width {
                    if matches!(alpha(&spr, x, y), 46 | 78 | 104) {
                        shadow += 1;
                    }
                }
            }
            assert!(
                shadow >= 8,
                "{}: missing ground shadow ({shadow} px)",
                prop.id
            );
        }
    }

    #[test]
    fn art_never_clips_at_the_canvas_border_except_fence_seams() {
        for (prop, spr) in sprites() {
            let tiled_x = prop.tags.contains(&"tiles_x");
            let (w, h) = (spr.width, spr.height);
            for y in 0..h {
                for x in 0..w {
                    if alpha(&spr, x, y) != 255 {
                        continue;
                    }
                    if x != 0 && y != 0 && x != w - 1 && y != h - 1 {
                        continue;
                    }
                    let c = rgb(&spr, x, y);
                    let seam_column = tiled_x && (x == 0 || x == w - 1);
                    assert!(
                        c == OUTLINE || seam_column,
                        "{}: opaque art clips at the canvas border ({x},{y})",
                        prop.id
                    );
                }
            }
        }
    }

    #[test]
    fn outline_is_closed_around_every_silhouette() {
        // Un-outlined glow motes are allowed on exactly two props: campfire embers and the
        // waystone's floating cyan motes. Hardware and halo pixels inside the maps stay
        // inside the silhouette and are outlined like any other art.
        fn motes_allowed(id: &str) -> &'static [Rgb] {
            match id {
                "campfire" => &[GLOW_CORE, GLOW_WARM, GLOW_EMBER],
                "rune_stone" => &[MAGIC_CORE, MAGIC_CYAN, MAGIC_HALO],
                _ => &[],
            }
        }
        for (prop, spr) in sprites() {
            let mut motes = 0usize;
            for y in 0..spr.height {
                for x in 0..spr.width {
                    if alpha(&spr, x, y) != 255 {
                        continue;
                    }
                    let c = rgb(&spr, x, y);
                    if c == OUTLINE {
                        continue;
                    }
                    let touches_air =
                        [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)]
                            .into_iter()
                            .any(|(dx, dy)| {
                                let nx = x as i32 + dx;
                                let ny = y as i32 + dy;
                                nx >= 0
                                    && ny >= 0
                                    && (nx as u32) < spr.width
                                    && (ny as u32) < spr.height
                                    && alpha(&spr, nx as u32, ny as u32) == 0
                            });
                    if !touches_air {
                        continue;
                    }
                    if motes_allowed(prop.id).contains(&c) {
                        motes += 1;
                        continue;
                    }
                    panic!(
                        "{}: art pixel at ({x},{y}) touches transparency but is not outlined (rgb {:?})",
                        prop.id, c
                    );
                }
            }
            match prop.id {
                "campfire" => assert!(
                    (3..=8).contains(&motes),
                    "campfire keeps a few embers (found {motes})"
                ),
                "rune_stone" => assert!(
                    (2..=6).contains(&motes),
                    "waystone keeps a few motes (found {motes})"
                ),
                _ => assert_eq!(motes, 0, "{}: un-outlined art pixels found", prop.id),
            }
        }
    }

    #[test]
    fn fence_tiles_horizontally() {
        let prop = authored_prop("fence").expect("fence registered");
        assert!(prop.tags.contains(&"tiles_x"));
        let spr = (prop.art)();
        let (w, h) = (spr.width, spr.height);
        assert_eq!(w, 16, "a fence tile is one 16 px world cell");
        // Art rows (everything above the base line) must be pixel-identical in both seam
        // columns so a repeated run has no visible seam in the fence itself.
        let base_row = h - spr.base_offset_y;
        for y in 0..base_row {
            assert_eq!(
                pixel(&spr, 0, y),
                pixel(&spr, w - 1, y),
                "fence seam columns differ at row {y}"
            );
        }
        // Shadow rows below the base line may differ per tile (each tile owns the soft
        // contact ellipse around its post) but neither seam column may be empty while the
        // other carries shadow, or a repeated run would show a striped gap.
        for y in base_row..h {
            let a = alpha(&spr, 0, y);
            let b = alpha(&spr, w - 1, y);
            assert_eq!(
                a == 0,
                b == 0,
                "fence shadow seam mismatch at row {y} (alpha {a} vs {b})"
            );
            assert!(matches!(a, 0 | 46 | 78 | 104) && matches!(b, 0 | 46 | 78 | 104));
        }
        assert_eq!(
            alpha(&spr, 0, base_row),
            46,
            "shadow should reach the tile edge at the seam row"
        );
        assert!(
            alpha(&spr, w - 1, base_row) >= 46,
            "shadow should reach the tile edge at the seam row"
        );
        // The seam columns carry the two wooden rail bands (plus their 1 px outlines above,
        // below and between), so rails continue straight across the join.
        let rail_rows = [6u32, 7, 9, 10];
        let wood = [WOOD_HI, WOOD_LIGHT, WOOD_MID, WOOD_SHADOW];
        for y in rail_rows {
            let c = rgb(&spr, 0, y);
            assert!(
                wood.contains(&c),
                "fence seam row {y} should be rail wood, got {c:?}"
            );
            assert_eq!(rgb(&spr, w - 1, y), c);
        }
        for y in [5u32, 8, 11] {
            assert_eq!(
                rgb(&spr, 0, y),
                OUTLINE,
                "seam row {y} should be the shared outline"
            );
            assert_eq!(rgb(&spr, w - 1, y), OUTLINE);
        }
        // The copper post cap and limestone post sit at the tile centre, away from the seam.
        let mut copper = 0usize;
        let mut stone = 0usize;
        for y in 0..base_row {
            for x in 0..w {
                let c = rgb(&spr, x, y);
                if [
                    COPPER_HI,
                    COPPER_LIGHT,
                    COPPER_MID,
                    COPPER_SHADOW,
                    COPPER_DEEP,
                ]
                .contains(&c)
                {
                    copper += 1;
                }
                if [STONE_HI, STONE_LIGHT, STONE_MID, STONE_SHADOW, STONE_DEEP].contains(&c) {
                    stone += 1;
                }
            }
        }
        assert!(copper >= 10, "fence post needs a copper cap ({copper} px)");
        assert!(
            stone >= 40,
            "fence post should be carved limestone ({stone} px)"
        );
        assert_eq!(
            authored_props()
                .iter()
                .filter(|p| p.tags.contains(&"tiles_x"))
                .count(),
            1
        );
    }

    #[test]
    fn maps_leave_the_outline_ring_row_and_shadow_rows_empty() {
        // Auto-outline wraps art once, so maps must stop two rows above the base line:
        // the outline fills the ring row, and every row at/after it stays transparent in
        // the map (the pipeline adds outline + shadow there later).
        let specs: &[(&str, &[&str])] = &[
            ("hut", HUT_MAP),
            ("chest_closed", CHEST_CLOSED_MAP),
            ("signpost", SIGNPOST_MAP),
            ("rune_stone", RUNE_STONE_MAP),
            ("campfire", CAMPFIRE_MAP),
            ("fence", FENCE_MAP),
            ("chest_open", CHEST_OPEN_MAP),
            ("well", WELL_MAP),
        ];
        for &(id, rows) in specs {
            let art = (authored_prop(id).unwrap().art)();
            let h = art.height as usize;
            assert_eq!(
                rows.len(),
                h,
                "{id}: map height matches the compiled sprite"
            );
            let ring_row = h - art.base_offset_y as usize - 1;
            let last_art_row = ring_row - 1;
            for (y, row) in rows.iter().enumerate() {
                if y >= ring_row {
                    assert!(
                        row.chars().all(|c| c == '.'),
                        "{id}: map row {y} lies on/after the outline ring row {ring_row}; draw art only up to row {last_art_row}"
                    );
                }
            }
            assert!(
                rows[last_art_row].chars().any(|c| c != '.'),
                "{id}: the last art row {last_art_row} is empty, so the sprite does not reach its ground line"
            );
        }
    }

    #[test]
    fn footprint_cells_matches_the_anchor_convention() {
        // 4x2-cell hut footprint (64x32 px) ending at the base line.
        assert_eq!(footprint_cells(336, 369, (4, 2)), (19, 22, 21, 23));
        // 1x1 fence at a cell boundary base: two ground rows are touched conservatively.
        assert_eq!(footprint_cells(440, 380, (1, 1)), (27, 27, 22, 23));
        // A cell-centred base occupies exactly one cell.
        assert_eq!(footprint_cells(456, 380, (1, 1)), (28, 28, 22, 23));
        // Negative coordinates keep the floor-divide behaviour of the terrain engine.
        assert_eq!(footprint_cells(-8, -3, (1, 1)), (-1, -1, -2, -1));
    }

    #[test]
    fn hex_colours_only_live_in_palette_constants() {
        // Authoring rule: object maps use single-char keys, never loose hex. The maps are
        // consts of &str, so only punctuation, digits and letters may appear in them.
        for &rows in ALL_MAPS {
            for row in rows {
                assert!(
                    !row.contains('#'),
                    "pixel maps must not contain hex colours"
                );
                for ch in row.chars() {
                    assert!(
                        ch == '.' || palette_rgb(ch).is_some(),
                        "stray map char '{ch}'"
                    );
                }
            }
        }
    }
}
