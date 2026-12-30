//! Authored pixel-art pipeline for hero fantasy props — **Pixel Crawler style**
//! ("warm-umber 1 px outlines, crisp faceted planes", bright pack palette).
//!
//! `art.rs` paints the explorer and scatter props (cut from the Anokolisa Pixel Crawler Free
//! Pack, `assets/Pixel Crawler - Free Pack/`); this module is the *authored* path for
//! hand-placed hero objects (wayhouse, waystone, chests, signpost, campfire, fence, well).
//! Every object is stored as a text pixel map of single-character role keys and compiled into
//! the same [`SpriteImage`] the rest of the terrain pillar anchors and draws. Nothing is loaded
//! from disk and no Bevy type is involved.
//!
//! # Pixel Crawler rules
//!
//! * **Warm-umber 1 px outline.** Every form is wrapped by a single-pixel outline in the
//!   pack's dark warm brown ([`OUTLINE`] `[47, 28, 16]`, sampled from the pack's wall,
//!   furniture and vegetation sheets) — never navy, never teal. The outline is added by the
//!   pipeline around the whole silhouette; interior separation comes from the deepest ramp
//!   tones (wood `g`, stone `a`, iron `x`) and deliberate ink-dark straps, seams and block
//!   joints painted into the maps.
//! * **Crisp faceted planes.** Materials use 3–5 flat tones (`[`STONE`]`, [`PLASTER`],
//!   [`WOOD`], [`LEAF`], [`TEAL`], [`BLUE`], [`BRASS`], [`IRON`], [`GLOW`], [`MAGIC`]); every
//!   surface is split into a lit plane, a mid plane and a shadow plane with hard stepped
//!   boundaries aligned to the top-left sun — no dithering, no soft gradients, no 1 px tick
//!   noise. Shingle courses on the roof and domes, plank seams on timber and block joints on
//!   stone are deliberate 1–2 px construction steps that follow the pack's buildings.
//! * **Pack colours, fixed everywhere.** The palette is a fixed 44-role table sampled from
//!   the pack: timber browns, cream plaster, grey stone, dark timber-shingle roofs, teal
//!   shingles, blue glass/cloth, brass, iron, warm window/flame glow, cyan rune light and
//!   saturated flower dots. It does not derive from the local biome, so every authored object
//!   matches the pack terrain tiles and pack props around it in any biome.
//!   [`AuthoredProp::art`] is a plain `fn() -> SpriteImage`.
//! * **Silhouette features.** Wayhouse: broad dark timber-shingle roof + verdigris (teal
//!   shingle) cupola with three warm lantern arches, brass finial and blue pennant, stone
//!   chimney, blue swallow-tailed banner with brass sun emblem, stone-arched timber door with
//!   iron straps, brass studs, ring and a cyan rune keystone, round glowing stone-ringed
//!   window, hanging lantern, grey stone plinth and two steps. Waystone: carved monolith with
//!   glowing cyan rune ring and diamond glyph. Gem chests (closed / open), arrow signpost with
//!   blue pennant, ring-stone campfire, tiling post-and-rail fence with teal shingle cap, and a
//!   teal shingle-roofed well with windlass, rope and bucket.
//! * **Grounding.** Every sprite gets the pack's black ground shadow ([`SHADOW_RGB`]
//!   `[0, 0, 0]` — the pack's own `Shadows.png` is black at alpha 39/124) as a soft ellipse
//!   (`124 / 78 / 40` at `d < 0.5 / 0.82 / 1.0`), a crisp contact row at the base line
//!   (alpha `124`), and chunky leaf clumps hugging the base in [`LEAF`] tones with a few
//!   saturated blossoms ([`FLOWER_RED`], [`FLOWER_GOLD`], [`FLOWER_BLUE`]).
//!
//! # Pipeline
//!
//! 1. **Map** — `HUT_MAP` and friends below: equal-width rows of single-character keys, `.`
//!    meaning transparent. Keys are roles, never loose hex.
//! 2. **Compile** — [`compile_pixel_map`] validates the rectangle and resolves keys against
//!    the fixed pack palette.
//! 3. **Outline** — every transparent pixel touching art becomes [`OUTLINE`] (1 px,
//!    4-neighbour). There is no un-outlined overlay layer: glow/magic pixels live in the maps
//!    and are outlined with everything else.
//! 4. **Ground shadow** — a soft ellipse of [`SHADOW_RGB`] painted only onto still-transparent
//!    pixels with alpha steps `124 / 78 / 40` (`d < 0.5 / 0.82 / 1.0`), then a crisp contact
//!    row (alpha `124`) at the base line across the foot of the mass.
//!
//! # Anchor convention
//!
//! Identical to `art.rs` and [`SpriteImage::anchor_y`]:
//!
//! * [`SpriteImage::base_offset_y`] is the number of sprite rows that lie **below** the
//!   prop's base line. The base line is the boundary between pixel row
//!   `height - base_offset_y - 1` (last row above the line) and row
//!   `height - base_offset_y` (first row below the line, where the contact row sits).
//! * Placing a sprite at world point `(base_x, base_y)` puts its top-left corner at
//!   `(base_x - width / 2, base_y - (height - base_offset_y))`.
//! * No opaque art is authored below the base line; rows at and below it carry only ground
//!   shadow (alpha < 255). The soft ellipse may also peek above the line beside the art.
//! * Snap rules: `base_x` is the horizontal centre of the footprint (an integer or half
//!   cell); `base_y` is the last pixel row of the footprint.
//!
//! # Map rules for authors
//!
//! * One key character per pixel, `.` for transparent. Rows are equal width; the rectangle is
//!   the whole canvas (pipeline never crops).
//! * Draw art only up to row `height - base_offset_y - 2`; the row above the base line is the
//!   ring row the outline may occupy, and the rows at/below the base line are shadow-only.
//!   The last art row must be non-empty so the sprite reaches its ground line.
//! * Art may not touch the left/right/top canvas border (the outline needs that ring), and
//!   every art cluster is joined to the main silhouette or is large enough to read after
//!   outlining. `fence` is the one exception horizontally: its seam columns are the same
//!   column at the tile join so the outline is shared.
//!
//! # Role keys
//!
//! `O` outline · `a b c d` stone (deep → light) · `A B C D` plaster (deep → light) ·
//! `g h i j k` wood (deep → light) · `m n o p` leaf (deep → light) · `s t u v` teal shingle
//! (deep → light) · `1 2 3 4` blue glass/cloth (deep → light) · `5 6 7 8` brass (deep → light) ·
//! `x y z` iron (deep → light) · `F G H I` warm glow (ember → core) · `J K L M` cyan rune
//! light (deep → core) · `N P Q` flowers (red / gold / blue). These 44 roles are listed in
//! [`PALETTE_ROLES`].
//!
//! # Registry
//!
//! [`authored_props`] returns the family in presentation order and [`authored_prop`] looks one
//! up by id. Every entry keeps its stable id, display name, footprint cells and tags from
//! [`TAG_VOCABULARY`]: `hero`, `structure`, `interactable`, `container`, `light`, `solid`,
//! `decoration`, `tiles_x` (tiles horizontally; only `fence`).
//!
//! The first family is `hut`, `chest_closed`, `signpost`, `rune_stone`, `campfire` and
//! `fence`; `chest_open` (opened chest state) and `well` round the set out. IDs, footprints
//! and tags are unchanged across art directions; shapes, sizes and painting were rebuilt for
//! the Pixel Crawler pack look.

use terrain_engine::Rgb;

use super::art::SpriteImage;

// ============================================================================
// Fixed pack palette (sampled from assets/Pixel Crawler - Free Pack/)
// ============================================================================

/// Warm-umber outline: the pack's dark wood-brown line (`Walls.png`, `Vegetation.png`).
/// Dark warm brown, never navy and never teal.
pub const OUTLINE: Rgb = [47, 28, 16];

/// Grey stone: deep joint → shadow → mid → lit face (pack walls, rocks, plinth).
pub const STONE: [Rgb; 4] = [[58, 55, 49], [90, 83, 75], [115, 104, 93], [139, 130, 121]];
/// Cream plaster: deep shade → shadow → mid → lit cream (pack plaster panels).
pub const PLASTER: [Rgb; 4] = [
    [147, 110, 76],
    [184, 151, 109],
    [203, 182, 158],
    [221, 204, 184],
];
/// Timber brown: deepest → shadow → mid → lit plank → highlight (pack walls, roof shingles).
pub const WOOD: [Rgb; 5] = [
    [43, 25, 12],
    [74, 44, 22],
    [114, 67, 32],
    [160, 97, 49],
    [186, 135, 80],
];
/// Leaf green: deep → shadow → mid → sunlit yellow-green (pack vegetation).
pub const LEAF: [Rgb; 4] = [[42, 53, 13], [67, 102, 17], [101, 151, 20], [145, 170, 32]];
/// Verdigris / teal shingles: deep → shadow → mid → sunlit teal (pack teal roofs).
pub const TEAL: [Rgb; 4] = [[18, 66, 48], [24, 89, 63], [36, 126, 90], [68, 197, 145]];
/// Blue glass and cloth: deep → mid → light → highlight (pack windows, metal, banners).
pub const BLUE: [Rgb; 4] = [
    [59, 83, 94],
    [92, 142, 165],
    [138, 198, 224],
    [193, 228, 243],
];
/// Brass / gold: deep → shadow → mid → glint (pack treasure, fittings, emblem).
pub const BRASS: [Rgb; 4] = [[88, 52, 14], [160, 95, 13], [219, 170, 58], [247, 224, 136]];
/// Iron: deep → mid → edge highlight (straps, lantern frames, handles).
pub const IRON: [Rgb; 3] = [[42, 44, 42], [72, 78, 76], [110, 120, 118]];
/// Warm window / flame glow: ember → deep flame → bright flame → core (pack fire and lamps).
pub const GLOW: [Rgb; 4] = [
    [150, 56, 26],
    [225, 98, 40],
    [255, 150, 58],
    [255, 226, 150],
];
/// Cyan rune light: deep → mid → bright → core (magic glow; outlined like everything else).
pub const MAGIC: [Rgb; 4] = [
    [28, 92, 112],
    [52, 150, 176],
    [96, 206, 224],
    [190, 244, 246],
];
/// Saturated flower dots (pack vegetation blossoms): red, gold and blue.
pub const FLOWER_RED: Rgb = [224, 38, 52];
pub const FLOWER_GOLD: Rgb = [247, 196, 52];
pub const FLOWER_BLUE: Rgb = [56, 140, 216];

/// Black ground shadow, matching the pack's own `Shadows.png` (pure black at alpha 39/124).
pub const SHADOW_RGB: Rgb = [0, 0, 0];

/// Every palette role: key character, role name and fixed RGB value.
pub const PALETTE_ROLES: &[(char, &str, Rgb)] = &[
    ('O', "OUTLINE", OUTLINE),
    ('a', "STONE_0", STONE[0]),
    ('b', "STONE_1", STONE[1]),
    ('c', "STONE_2", STONE[2]),
    ('d', "STONE_3", STONE[3]),
    ('A', "PLASTER_0", PLASTER[0]),
    ('B', "PLASTER_1", PLASTER[1]),
    ('C', "PLASTER_2", PLASTER[2]),
    ('D', "PLASTER_3", PLASTER[3]),
    ('g', "WOOD_0", WOOD[0]),
    ('h', "WOOD_1", WOOD[1]),
    ('i', "WOOD_2", WOOD[2]),
    ('j', "WOOD_3", WOOD[3]),
    ('k', "WOOD_4", WOOD[4]),
    ('m', "LEAF_0", LEAF[0]),
    ('n', "LEAF_1", LEAF[1]),
    ('o', "LEAF_2", LEAF[2]),
    ('p', "LEAF_3", LEAF[3]),
    ('s', "TEAL_0", TEAL[0]),
    ('t', "TEAL_1", TEAL[1]),
    ('u', "TEAL_2", TEAL[2]),
    ('v', "TEAL_3", TEAL[3]),
    ('1', "BLUE_0", BLUE[0]),
    ('2', "BLUE_1", BLUE[1]),
    ('3', "BLUE_2", BLUE[2]),
    ('4', "BLUE_3", BLUE[3]),
    ('5', "BRASS_0", BRASS[0]),
    ('6', "BRASS_1", BRASS[1]),
    ('7', "BRASS_2", BRASS[2]),
    ('8', "BRASS_3", BRASS[3]),
    ('x', "IRON_0", IRON[0]),
    ('y', "IRON_1", IRON[1]),
    ('z', "IRON_2", IRON[2]),
    ('F', "GLOW_0", GLOW[0]),
    ('G', "GLOW_1", GLOW[1]),
    ('H', "GLOW_2", GLOW[2]),
    ('I', "GLOW_3", GLOW[3]),
    ('J', "MAGIC_0", MAGIC[0]),
    ('K', "MAGIC_1", MAGIC[1]),
    ('L', "MAGIC_2", MAGIC[2]),
    ('M', "MAGIC_3", MAGIC[3]),
    ('N', "FLOWER_RED", FLOWER_RED),
    ('P', "FLOWER_GOLD", FLOWER_GOLD),
    ('Q', "FLOWER_BLUE", FLOWER_BLUE),
];

/// The 44-role Pixel Crawler palette, resolved.
///
/// All roles are fixed pack colours: the same pixel map paints the same sprite in every biome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RolePalette {
    pub outline: Rgb,
    pub stone: [Rgb; 4],
    pub plaster: [Rgb; 4],
    pub wood: [Rgb; 5],
    pub leaf: [Rgb; 4],
    pub teal: [Rgb; 4],
    pub blue: [Rgb; 4],
    pub brass: [Rgb; 4],
    pub iron: [Rgb; 3],
    pub glow: [Rgb; 4],
    pub magic: [Rgb; 4],
    pub flower_red: Rgb,
    pub flower_gold: Rgb,
    pub flower_blue: Rgb,
}

impl RolePalette {
    /// The fixed pack palette.
    pub fn pack() -> Self {
        Self {
            outline: OUTLINE,
            stone: STONE,
            plaster: PLASTER,
            wood: WOOD,
            leaf: LEAF,
            teal: TEAL,
            blue: BLUE,
            brass: BRASS,
            iron: IRON,
            glow: GLOW,
            magic: MAGIC,
            flower_red: FLOWER_RED,
            flower_gold: FLOWER_GOLD,
            flower_blue: FLOWER_BLUE,
        }
    }

    /// Resolve one map key to its fixed pack colour, or `None` if the key is unknown.
    pub fn get(&self, key: char) -> Option<Rgb> {
        match key {
            'O' => Some(self.outline),
            'a'..='d' => Some(self.stone[key as usize - 'a' as usize]),
            'A'..='D' => Some(self.plaster[key as usize - 'A' as usize]),
            'g'..='k' => Some(self.wood[key as usize - 'g' as usize]),
            'm'..='p' => Some(self.leaf[key as usize - 'm' as usize]),
            's'..='v' => Some(self.teal[key as usize - 's' as usize]),
            '1'..='4' => Some(self.blue[key as usize - '1' as usize]),
            '5'..='8' => Some(self.brass[key as usize - '5' as usize]),
            'x'..='z' => Some(self.iron[key as usize - 'x' as usize]),
            'F'..='I' => Some(self.glow[key as usize - 'F' as usize]),
            'J'..='M' => Some(self.magic[key as usize - 'J' as usize]),
            'N' => Some(self.flower_red),
            'P' => Some(self.flower_gold),
            'Q' => Some(self.flower_blue),
            _ => None,
        }
    }
}

/// The fixed Pixel Crawler palette used by every authored object.
pub fn pack_palette() -> RolePalette {
    RolePalette::pack()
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

// ============================================================================
// Map -> SpriteImage compiler
// ============================================================================

type Rgba = [u8; 4];

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<Rgba>,
}

/// Compile map rows into a canvas using the fixed Pixel Crawler palette. Panics with an
/// explicit message on empty, ragged or unknown-key maps so authoring mistakes fail loudly
/// in tests and previews.
fn canvas_from_map(rows: &[&str]) -> Canvas {
    let palette = pack_palette();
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
            let rgb = palette.get(key).unwrap_or_else(|| {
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

    /// Ground shadow, matched to the pack's `Shadows.png`: a soft ellipse of `SHADOW_RGB`
    /// (black) painted only onto still-transparent pixels with alpha steps `124 / 78 / 40`
    /// (`d < 0.5 / 0.82 / 1.0`), followed by a crisp contact row at the base line (`cy`,
    /// alpha `124`) spanning `cx ± contact_half` so the mass sits on the ground instead of
    /// floating.
    fn ground_shadow(&mut self, spec: ShadowSpec) {
        for y in (spec.cy - spec.ry)..=(spec.cy + spec.ry) {
            for x in (spec.cx - spec.rx)..=(spec.cx + spec.rx) {
                if x < 0 || y < 0 || x >= self.w || y >= self.h {
                    continue;
                }
                let dx = (x - spec.cx) as f32 / (spec.rx as f32 + 0.4);
                let dy = (y - spec.cy) as f32 / (spec.ry as f32 + 0.4);
                let d = dx * dx + dy * dy;
                let i = (y * self.w + x) as usize;
                if d <= 1.0 && self.px[i][3] == 0 {
                    let a = if d < 0.5 {
                        124
                    } else if d < 0.82 {
                        78
                    } else {
                        40
                    };
                    self.px[i] = [SHADOW_RGB[0], SHADOW_RGB[1], SHADOW_RGB[2], a];
                }
            }
        }
        // Crisp contact row at the base line: same shadow colour, top alpha, free pixels only.
        if spec.cy >= 0 && spec.cy < self.h {
            for x in (spec.cx - spec.contact_half)..=(spec.cx + spec.contact_half) {
                if x < 0 || x >= self.w {
                    continue;
                }
                let i = (spec.cy * self.w + x) as usize;
                if self.px[i][3] == 0 {
                    self.px[i] = [SHADOW_RGB[0], SHADOW_RGB[1], SHADOW_RGB[2], 124];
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

/// Compile a pixel map exactly as written in fixed pack colours: no automatic outline or
/// shadow. The result keeps `base_offset_y == 0`; the authored object builders below use this
/// as the first pipeline step and then add the outline, ground shadow and contact row. Panics
/// on empty maps, ragged rows or unknown palette keys (messages name the row/column).
pub fn compile_pixel_map(rows: &[&str]) -> SpriteImage {
    canvas_from_map(rows).finish(0)
}

/// Ground-shadow geometry for one sprite: soft ellipse centre `(cx, cy)` (the first row below
/// the base line) with radii `(rx, ry)`, plus a crisp contact row of half-width `contact_half`
/// on row `cy`.
#[derive(Clone, Copy)]
struct ShadowSpec {
    cx: i32,
    cy: i32,
    rx: i32,
    ry: i32,
    contact_half: i32,
}

/// Full authored pipeline: compile map → warm-umber 1 px outline → soft ground shadow +
/// contact row → finish.
fn finish_authored(rows: &[&str], shadow: ShadowSpec, base_offset_y: u32) -> SpriteImage {
    let mut c = canvas_from_map(rows);
    c.outline(OUTLINE);
    c.ground_shadow(shadow);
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

/// One authored fantasy object: stable id, display name, ground footprint, tags and a
/// pack-style art constructor.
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
    /// Paints the final sprite in the fixed Pixel Crawler palette (warm-umber outline,
    /// faceted pack-colour planes, ground shadow + contact row and base offset included).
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
// Object builders (geometry in the maps, colours from the fixed pack palette)
// ============================================================================

fn hut() -> SpriteImage {
    finish_authored(
        HUT_MAP,
        ShadowSpec {
            cx: 48,
            cy: 87,
            rx: 39,
            ry: 2,
            contact_half: 31,
        },
        3,
    )
}

fn chest_closed() -> SpriteImage {
    finish_authored(
        CHEST_CLOSED_MAP,
        ShadowSpec {
            cx: 9,
            cy: 16,
            rx: 7,
            ry: 1,
            contact_half: 6,
        },
        2,
    )
}

fn signpost() -> SpriteImage {
    finish_authored(
        SIGNPOST_MAP,
        ShadowSpec {
            cx: 9,
            cy: 26,
            rx: 7,
            ry: 1,
            contact_half: 5,
        },
        2,
    )
}

fn rune_stone() -> SpriteImage {
    finish_authored(
        RUNE_STONE_MAP,
        ShadowSpec {
            cx: 12,
            cy: 38,
            rx: 8,
            ry: 1,
            contact_half: 6,
        },
        2,
    )
}

fn campfire() -> SpriteImage {
    finish_authored(
        CAMPFIRE_MAP,
        ShadowSpec {
            cx: 10,
            cy: 19,
            rx: 8,
            ry: 1,
            contact_half: 6,
        },
        2,
    )
}

fn fence() -> SpriteImage {
    finish_authored(
        FENCE_MAP,
        ShadowSpec {
            cx: 8,
            cy: 16,
            rx: 8,
            ry: 1,
            contact_half: 7,
        },
        2,
    )
}

fn chest_open() -> SpriteImage {
    finish_authored(
        CHEST_OPEN_MAP,
        ShadowSpec {
            cx: 9,
            cy: 21,
            rx: 7,
            ry: 1,
            contact_half: 6,
        },
        2,
    )
}

fn well() -> SpriteImage {
    finish_authored(
        WELL_MAP,
        ShadowSpec {
            cx: 17,
            cy: 42,
            rx: 14,
            ry: 1,
            contact_half: 12,
        },
        2,
    )
}

// ============================================================================
// Pixel maps (authored art; see module docs for keys, rules and anchor convention)
// ============================================================================

const HUT_MAP: &[&str] = &[
    "................................................................................................",
    "...............................................87.44331222111111................................",
    "..............................................887643322211111...................................",
    "............................................vv77663222111.......................................",
    "..........................................vvvuu65u221u...........ddddddccccc....................",
    "........................................vvvvuuu76uuuuttt.......cccccccccbbbbbb..................",
    ".............................kkkkkkkkkkvvvvuuuuuuuuutttttjjjjiiiiiibbbbaaaaaa...................",
    "........................jjjjjjjjjjjjjjvvvvuuuuuuuuutttttttiiiiiiihhhhhhhbaaa....................",
    "........................kkkkkkkkkkkkkuuuuuttttttttsssssssssiiiiiiiiiiiiibaaa....................",
    "........................kkkkkkkkkkkkkvvvvuuuuuuuutttttttttthhhhhhhhhhhhhbaaa....................",
    ".......................kjkkkkkkkjkkkvvvvuuuuuuuuttttttttttsshhhhghhhhhhhgaaa....................",
    ".......................jijjjjjjjijjiuuuttttttttsssssssssssssgggggggggggggaaa....................",
    "......................kkkkkkkkkkkkkvvvuuuuuuuuttttttttttsssssiiiiiiiiiiiiiaa....................",
    "......................kkkkkkkkkkkjjvvuuuuuuuuutttttttttsssssshhhhhhhhhhhhgaa....................",
    ".....................kkkkkkkjkkkjjjutttttttttsssssssssssssssshhhhhhhghhhhhga....................",
    ".....................jjjjjjjijjiiiiuuuuuuuuutttttttttssssssssgggggggggggggga....................",
    "....................kkkkkkkkkkkkkkk777777777777776666666555555iiiiiiiiiiihhh....................",
    "....................kkkkkkkkkjjjjjjj6666666666665555555555555hhhhhhhhhhhgggg....................",
    "...................kkkkkjkkjjjjjijjjjiiccccccccccbbbbbbbbbhhhhhhghhhhhhhggggg...................",
    "...................jjjjjijjiiiiihiiihhhhcccbbbbbbbbaaaaaagggggggggggggggggggg...................",
    "..................kkkkkkkkkkkkkkkkkjjjjjcccIbbbbIbbaaIaaaiiiiiiiiiiiiiiihhhhhh..................",
    ".................kkkkkkkjjjjjjjjjiiiiiiiccIIIbbIIIbaIIIaahhhhhhhhhhhhhhhggggggg.................",
    ".................kkkjkkjjjjjijjjjiiihiiiccHHHbbHHHbaHHHaahhhghhhhhhhghhgggggggg.................",
    "................jjjjiiiiiiiihiihhhhhghhhccHHHbbHHHbaHHHaaggggggggggggggggggggggg................",
    "...............kkkkkkkkkkkkkkkjjjjjjjjjjccGGGbbGGGbaGGGaaiiiiiiiiiiiiiihhhhhhhhhh...............",
    "...............kkkjjjjjjjjjjjiiiiiiiiiiiccGGGbbGGGbaGGGaahhhhhhhhhhhhhggggggggggg...............",
    "..............kkjjjjjjjjijjiiiiihiiiiiiiccFFFbbFFFbaFFFaahhhhhhhghhhhhgggggggggggg..............",
    ".............jjihiiiiiiihihhhhhhghhhhhhhccFFFbbFFFbaFFFaagggggggggggggggggggggggggg.............",
    ".............kkkkkkkkkkkkjjjjjjjjjjjjjjjccbbbbbaaabaaaaaaiiiiiiiiiiihhhhhhhhhhhhhhh.............",
    "............jjjjjjjjjjjiiiiiiiiiiiiiiiiibbbaaaaaaaaaaaaaahhhhhhhhhhhgggggggggggggggg............",
    "...........jijjjjjjjijiiiiiihiiiiiiihiiiiiiighhhhhhhghhhhhhhghhhhhhhggggggggggggggggg...........",
    "..........iihiiiiiiighhhhhhhghhhhhhhghhhhhhggggggggggggggggggggggggggggggggggggggggggg..........",
    ".........kkkkkkkkkjjjjjjjjjjjjjjjjjjjjjjjiiiiiiiiiiiiiiiiiiiiiiiiiihhhhhhhhhhhhhhhhhhhh.........",
    ".........jjjjjjjjiiiiiiiiiiiiiiiiiiiiiiihhhhhhhhhhhhhhhhhhhhhhhhhgggggggggggggggggggggg.........",
    "........ijjjjjjihiiiiiiihiiiiiiihiiiiiihghhhhhhhghhhhhhhghhhhhhhgggggggggggggggggggggggg........",
    ".......ihiiiihhhghhhhhhhghhhhhhhghhhhhggggggggggggggggggggggggggggggggggggggggggggggggggg.......",
    "......kkkkkjjjjjjjjjjjjjjjjjjjjjjjjjiiiiiiiiiiiiiiiiiiiiiiiiiiihhhhhhhhhhhhhhhhhhhhhhhhhhh......",
    ".....jjjjiiiiiiiiiiiiiiiiiiiiiiiiiihhhhhhhhhhhhhhhhhhhhhhhhhhhhgggggggggggggggggggggggggggg.....",
    ".....jjjiiiihiiiiiiihiiiiiiihiiiiihhghhhhhhhghhhhhhhghhhhhhhghggggggggggggggggggggggggggggg.....",
    "....hihhhhhhghhhhhhhghhhhhhhghhhgggggggggggggggggggggggggggggggggggggggggggggggggggggggggggg....",
    "...kjjjjjjjjjjjjjjjjjjjjjjjjjjjiiiiiiiiiiiiiiiiiiiiiiiiiiiiihhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh...",
    "..iiiiiiiiiiiiiiiiiiiiiiiiiiihhhhhhhhhhhhhhhhhhhhhhhhhhhhhhggggggggggggggggggggggggggggggggggg..",
    "..jjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjiiiiiiiiiiiiiiiiiiiiiiiiiiiiiihhhhhhhhhhhhhhhhhhhhhhhhhhhhhh..",
    "....jiiihhiijiiihhiijiiihhiijiiihhiijihhgghhihhhgghhihhhgghhihhhgghhiggggggghggggggghggggggg....",
    "......hhgghhhhphgghhhhhhgghhhhhhgghhhhhhgggggggggggggggggggggggggggggggggggggggggggggggggg......",
    "...........hhpohhhhhhhhhhhhhhhhhhddddddddccgggggggggggggggggggggggggggggggggggggggggg...........",
    "............ponnihDDDDDDDDDDDDDdddccccLbbbbccCCCCCCCjiihCCCCCCddddddddCCCCCCBBiihg..............",
    "............onnmzzzzzyyyy76DDDddddcccKMKbbbcccCCCCCCjiihCCCCddddddddddccCBBBBBiihg..............",
    "..............m2211221111DDDddddddccJKLKJbbcccccCCCCjiihCCCddddddddddccccBBBhiiihg..............",
    "..............j3321332111DDDdddddacccJKJbbbcccccCCCCjiihCCdddddIIihHHcccccBhiBiihg..............",
    "..............j3321332111kkddddaaaakbbbbbaaaaccccjjjjiihjdddddIIIihHHHcccbbjjzzzzyyy............",
    "..............j3321762111iccccaaakhkkkkjjigaaabbbbiijiihiddddIIIIihHHGGcbbbiiiiizzy.............",
    "..............po327665111hddddaakkhkkkkjjjgiaacccchhjiihddddIIIIIihHGGGGbbbahhiiyg..............",
    ".............poo376765511ddddaakkkhjjjjjiighhaaccccCjiihdddIIIIIIihGGGGGGbaaBBy777y.............",
    "............poonn66655511ddccazz87zzz87yyyy87yybbaaCjiihdddIIIIIIihGGGGGGaaaBByIIIx.............",
    "............oonnm26555111ddcaayy65yyy65xxxx65xxbbaaCjiihdddiiiiiiiiiiiiiiaaaBByHHGx.............",
    "............onnmm21552111ccbaakkkkhjjjjjiigihhbbaaaCjiihdddhhhhhhihhhhhhhaaaBByGHGx.............",
    "..............mm321332111ddcaakkkkhjjjjjii87hhbbbaaBjiihdddHHHHGGihFFFFFFaaaAByGGFx.............",
    "..............j3321332111ddcaakkkkhjjjjjii76hhbbbbaajiihdddHHHGGGihFFFFFFaaaAByGFFx.............",
    "..............j3321332111ddcaakkkkhjjjjjii65hhbbbbaajiihddccHGGGGihFFFFFaaaaABy666y.............",
    "..............j2211CC1111ddcaakkkkhjjjjjiigihhbbbbaajiihBccccGGGGihFFFFaaaaAABiihg..............",
    "..............j221CCCC111ccbaazz87zzz87yyyy87yybaaaajiihBcccccGGGihFFFaaaaaABBiihg..............",
    "..............j22hCCCCC11ddcaayy65yyy65xxxx65xxbbbaajiihBBcccbbGGihFFaaaaaABBBiihg..............",
    "..............jiihCCCCCCCddcaakkkkhjjjjjiigihhbbbbaajiihBBBcbbbbaaaaaaaaaAABBBiihg..............",
    "..............jiihjjjjjjjddcaajjjjgiiiiihhhhggbbbbaajiihiiiibbbaaaaaaaaaiiiiiiiihg..............",
    "..............jiihiiiiiiiddcaajjjjgiiiiihhhhggbbbbaajiihiiiiiiaaaaaaaaiiiiiiiiiihg..............",
    "..............jiihhhhhhhhccbaajjjjgiiiiihhhhggbbaaaajiihhhhhhhhhhhhhhhhhhhhhhhiihg..............",
    "..............jiihCCCCCCCddcaajjjjgiiiiihhhhggbbbbaajiihBBBBBBBBBBBBBBBBBBBBBBiihg..............",
    "..............jiihCCCCCCCddcaajjjjiiiiiihhhhggbbbbaajiihBBBBBBBBBBBBBBBBBBBBBBiihg..............",
    ".........dddddddddddddddddddddddddddddddcccccccccddddddcccccccccccccccccccbbbbbbbbbbbbb.........",
    ".........dddddddddddddddddddddddddddddddccccccccccccccccccccccccccccccbbbbbbbbbbbbbbppppppo.....",
    "......pppppoccccccccccccccccddddddddddddcccccccccccccccbbbbbbbbbbbbbbbbbbbbbbbbbbbpppppppoooo...",
    "....ppppppooooccccccccccacccccccccccccccbbbbbbbbbbbbbbabbbbbbbbbbbbbbabbbbbbbbbbbpppppppoooooo..",
    "...ppppppoooooocccccccccaccccccccccccbabbbbbbbbbbbbbbbabbbbbbbbbbbbbbabbbbbbbbbbbpppppoooooooo..",
    "...pppppooooooncccccccccaccccccccccccbabbbbbbbbbbbbbbbabbbbbbbbbbbbbbabbbbbbbbbbpppppoooNNNonnn.",
    "..ppppNNNoooonnnccccccccaccccccccccccbabbbbbbbbbbbbbbbabbbbbbbbbbbbbbabbbbbbbbbbppppooooNNonnnn.",
    "..pppQQNoooonnnnbbbbbbbbabbbbbbbbbbbbaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaapppooooooonnnnn.",
    "..ppoQooooonnnnnccccccccddddcccccccccccccbbbbbbbbccccbabbbbbbbbbbbbbbabbbbbbbbbbpoooooooonnnnnn.",
    "..poooooonnnnnnnccccccccddddcccccccccccccbbbbbbbbccccbabbbbbbbbbbbbbbabbbbbbbbbbooooooonmmQQnnn.",
    "..oooooonnmPPnpppoccccccdddddddddddddddddccccccccccccbabbbbbbbbbbbbbbabbbbbbbbbbooooPPnnmmQnnmm.",
    "..ooooonnnmPpppooooaaaaacccccccccccccccccbbbbbbbbbbbbaaaaaaaaaaaaaaaaaaaaaaaaaaaoppppmnnnnnnmmm.",
    "...ooommnnnpppQQQonn....ccccccccccccbbabbbbbbbbbbbbbb..........................pppooooonnnnmmm..",
    "...onnmmnnnpooQQnnnn....cppoccccccccbbabbbbbbbbbbppob.........................ppoNNoPPnnnnmmmm..",
    "....nnnnnnmooonnmmnm...pooQQQcccccccobabbbobbbbpPPPon.........................oooNomPnnmmmmmm...",
    "......nnnmmmommnmmm...ooonQQnmbbbbboapaaaoapaaooPPnnnm........................oonmmmmmmmmmm.....",
    "..............mmmm..oo...nmm.....................nmm....op.......................mmmm...........",
    "................................................................................................",
    "................................................................................................",
    "................................................................................................",
    "................................................................................................",
];

const CHEST_CLOSED_MAP: &[&str] = &[
    "..................",
    "..................",
    "......6kkjj6......",
    "....k76j87j65i....",
    "...kj767LM665ii...",
    "...jj76iKLi65hh...",
    "...jj76i76h65hh...",
    "...hh65hhhh55hh...",
    "...kk76kkjj65ji...",
    "...kk76776665ii...",
    "...kk766gg565ii...",
    "...kj76555565ih...",
    "...kj76iiii65hh...",
    "...ki65iihh55hh...",
    "...hh65gggg55gg...",
    "..................",
    "..................",
    "..................",
];

const CHEST_OPEN_MAP: &[&str] = &[
    "..................",
    "..................",
    "......777665......",
    "....7633322265....",
    "...763332221665...",
    "...763322211665...",
    "...662221211665...",
    "...652111111555...",
    "...776767666655...",
    "...kkkkjjjiiihh...",
    "...g7II67H8H55g...",
    "...67876766755g...",
    "...56HI6LM5654h...",
    "...55555KL5544h...",
    "...kk76kkjj65ji...",
    "...kk76776665ii...",
    "...kk766gg565ii...",
    "...jj76555565hh...",
    "...jj65iiih55hh...",
    "...hh65gggg55gg...",
    "..................",
    "..................",
    "..................",
];

const SIGNPOST_MAP: &[&str] = &[
    "..................",
    ".......876........",
    ".......jih4433221.",
    ".......kih33221...",
    ".......kih2211....",
    ".......jih21......",
    ".......kigk.......",
    ".......ihgkk......",
    ".j8jijjjjij7i.....",
    ".jjji3jjjijjij....",
    ".jjj232jjijjijj...",
    ".jjji1jjjijjijjj..",
    ".iiihiiiihiihii...",
    ".iiihiii6hiihi....",
    ".......iighhg.....",
    ".......765hh......",
    ".......iig........",
    ".......hhg........",
    ".......iig........",
    ".......iig........",
    "...p...iig........",
    "..NNNddccccccccp..",
    ".pNNncccccbccbbPP.",
    ".onnmccccbbbbboPm.",
    "...mbbbbbaaaaaam..",
    "..................",
    "..................",
    "..................",
];

const RUNE_STONE_MAP: &[&str] = &[
    "........................",
    "........................",
    ".........dddccb.........",
    "........dddddccb........",
    ".......ddddddccbbppo....",
    "......ddddbbbbbpppooo...",
    "......ddddccccppoooPPn..",
    "......ddddccccoooomPnm..",
    "......dddcJJJJoommmmmm..",
    "......dJJJccccJJJmmm....",
    "......JJdKKKKKJabb......",
    "......dKKMMMMMLJJb......",
    "......KKMMMMKLLLaa......",
    "......KMMMccLbLKKa......",
    "......MMMccKLKbKKJ......",
    ".....KMMccJKMKJaJJa.....",
    ".....KMMcccKLKbaJJa.....",
    ".....KMMcccbLbbaJJa.....",
    ".....KMLcccbKbbaJJa.....",
    ".....JLLLcbKLKbJJJa.....",
    ".....cJLKKJKMKJJJaa.....",
    ".....cJaKKJKLKJJaaa.....",
    ".....ccaaJJJKJJaaaa.....",
    ".....ccccaaaaaaaaaa.....",
    "....cpppbbbbbbaaaaaa....",
    "....ppooobbbbbbaaaaa....",
    "...ppooonnbbbbbaaaaa....",
    "...ooonmmmaaaabaaaaa....",
    "...oommmmmbbbabaaappp...",
    "....cmmmbbbbaabaappooo..",
    "....cbbbbbbbaabappooonn.",
    "...bpppobbbaaabaooppomm.",
    "..pNNNooobbaaabapppPPPm.",
    ".ppNNoonnnaaaabppooPPnn.",
    ".oooonmQQmaaaaboooommnm.",
    ".oommnmQomaaaoaoommmmmm.",
    "....mmmo.p..o.p...mmm...",
    "........................",
    "........................",
    "........................",
];

const CAMPFIRE_MAP: &[&str] = &[
    "....................",
    "..........G.........",
    ".........GHG........",
    "........FGIGF.......",
    ".......FGHIHGF......",
    ".......FGIIHGF......",
    "......FGHIIHGGF.....",
    "......FGHIHHGGF.....",
    ".......FGGHHGF......",
    ".......FFGHGFF......",
    "........FGGFF.......",
    "..cbiikkkkjjjjiib...",
    ".dddHhiiiiiiiihHddc.",
    ".ddcHghhhhhhhhgHdcb.",
    ".dcpGdddH..HddcGcPP.",
    ".cooGdccGHIGccbGbPb.",
    ".oonmcbbGGHGbbb.onm.",
    "...m.............m..",
    "....................",
    "....................",
    "....................",
];

const FENCE_MAP: &[&str] = &[
    "................",
    "................",
    "......vvuu......",
    ".....vuuutt.....",
    ".....uuttts.....",
    ".....bbaaaa.....",
    ".....ccbbaa.....",
    "jjkkjccbbaajjjjj",
    "iiiiibbaaaahiiii",
    ".....ccbbaa.....",
    "iiiijccbbaajhiii",
    "hhhpibbaaaahhphh",
    "..PPccccbbaaPP..",
    ".oonmcccbbaoonm.",
    "...mbbbbaaaa.m..",
    "................",
    "................",
    "................",
];

const WELL_MAP: &[&str] = &[
    "..................................",
    "................87................",
    "...............8776...............",
    "................76................",
    ".............vvv65uuu.............",
    "..........vvvvvuuuuuuuuu..........",
    "........vvvvvvuuuuuuuuuutt........",
    ".......vvvvvvuuuuuuuuuutttt.......",
    "......uuuuuuttttttttttssssss......",
    ".....vvvvvvuuuuuuuuuutttttttt.....",
    "....vvvvvvuuuuuuuuuuttttttttts....",
    "....uuuuuttttttttttsssssssssss....",
    "...vvvvvuuuuuuuuuutttttttttssss...",
    "...vvvvuuuuuuuuuutttttttttsssss...",
    "..uuuuttttttttttssssssssssssssss..",
    "..vvvuuuuuuuuuutttttttttssssssss..",
    "..uuttttttttttssssssssssssssssss..",
    "..vuuuuuuuuuutttttttttssssssssss..",
    "..uuuuuuuuuuttttttttttssssssssss..",
    ".uuuuuuuuuuttttttttttttssssssssss.",
    "..ttsttttstttsssssssssssssssssss..",
    "....sssjihssssssssssssssihgss78...",
    ".......jihkkkkCCCCCCjjjjihg..z....",
    ".......875jjjjBBBBBBiiii765yyz....",
    ".......jihiiiiBCBCBChhhhihg.......",
    ".......ihg.....yCBy.....hgg.......",
    ".......jih....y.CB.y....ihg.......",
    ".......jih..z...BC..z...ihg.......",
    ".......765...zkkjjjiiy..655.......",
    ".......iih...jjjjjii....hhg.......",
    ".......hhg...87766655...ggg.......",
    ".......iihcccjkjjjiihbb.hhg.......",
    "......cdddd33ijjjiihh1bbbba.......",
    "....cddd33333232222111111bbba.....",
    "...ccddd33332222322111111bbbaa....",
    "....cddddccccccccbbbbbbbbbbbab....",
    "....ppocddddcccccbccccbbbbbaappo..",
    "...pNNNcccddcccccbccccbbbbbapQQQ..",
    "..poNNnncccccpobbbbbbpobbbbpoQPPn.",
    "..oonnPPcccpoonnbbbpoonnbbboonPmm.",
    "....nmPaaaaaammaaaaaammaaaaaanmm..",
    "..................................",
    "..................................",
    "..................................",
];

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use terrain_engine::Biome;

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

    const RAMPS: &[(&str, &[Rgb], &str)] = &[
        ("stone", &STONE, "abcd"),
        ("plaster", &PLASTER, "ABCD"),
        ("wood", &WOOD, "ghijk"),
        ("leaf", &LEAF, "mnop"),
        ("teal", &TEAL, "stuv"),
        ("blue", &BLUE, "1234"),
        ("brass", &BRASS, "5678"),
        ("iron", &IRON, "xyz"),
        ("glow", &GLOW, "FGHI"),
        ("magic", &MAGIC, "JKLM"),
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

    fn luminance(c: Rgb) -> f32 {
        0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32
    }

    fn opaque_colors(spr: &SpriteImage) -> HashSet<Rgb> {
        spr.pixels
            .chunks_exact(4)
            .filter(|p| p[3] == 255)
            .map(|p| [p[0], p[1], p[2]])
            .collect()
    }

    // ---------------------------------------------------------------- pixel map compiler

    #[test]
    fn pixel_map_compiles_every_role_to_its_fixed_pack_colour() {
        let palette = pack_palette();
        // One row containing every role key in PALETTE_ROLES order.
        let row: String = PALETTE_ROLES.iter().map(|&(k, _, _)| k).collect();
        let spr = compile_pixel_map(&[&row]);
        assert_eq!(
            (spr.width, spr.height, spr.base_offset_y),
            (PALETTE_ROLES.len() as u32, 1, 0)
        );
        for (i, &(key, name, colour)) in PALETTE_ROLES.iter().enumerate() {
            assert_eq!(rgb(&spr, i as u32, 0), colour, "key '{key}' ({name})");
        }
        assert_eq!(palette.get('O'), Some(OUTLINE));
        assert_eq!(palette.get('?'), None, "unknown keys do not resolve");
        let rows = [".O..", "ghkJ", "abcD"];
        let spr = compile_pixel_map(&rows);
        assert_eq!((spr.width, spr.height), (4, 3));
        assert_eq!(pixel(&spr, 0, 0), [0, 0, 0, 0], "'.' is transparent");
        assert_eq!(rgb(&spr, 1, 0), OUTLINE, "O is the fixed outline colour");
        assert_eq!(rgb(&spr, 0, 1), WOOD[0]);
        assert_eq!(rgb(&spr, 1, 1), WOOD[1]);
        assert_eq!(rgb(&spr, 2, 1), WOOD[4]);
        assert_eq!(rgb(&spr, 3, 1), MAGIC[0]);
        assert_eq!(rgb(&spr, 0, 2), STONE[0]);
        assert_eq!(rgb(&spr, 1, 2), STONE[1]);
        assert_eq!(rgb(&spr, 2, 2), STONE[2]);
        assert_eq!(rgb(&spr, 3, 2), PLASTER[3]);
        assert_eq!(spr.anchor_y(), -0.5, "a raw map keeps base_offset_y == 0");
        for p in spr.pixels.chunks_exact(4) {
            assert!(p[3] == 0 || p[3] == 255);
        }
    }

    #[test]
    fn pixel_map_is_deterministic() {
        let a = compile_pixel_map(&["gh", "jp"]);
        let b = compile_pixel_map(&["gh", "jp"]);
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

    // ---------------------------------------------------------------- pack palette

    #[test]
    fn palette_roles_are_unique_and_all_resolve() {
        let palette = pack_palette();
        let mut keys = HashSet::new();
        let mut names = HashSet::new();
        let mut colours = HashSet::new();
        for &(key, name, colour) in PALETTE_ROLES {
            assert!(keys.insert(key), "duplicate palette key '{key}'");
            assert!(names.insert(name), "duplicate palette role name '{name}'");
            assert!(
                colours.insert(colour),
                "duplicate palette colour {colour:?} ({name})"
            );
            assert_eq!(
                palette.get(key),
                Some(colour),
                "key '{key}' ({name}) does not resolve"
            );
        }
        assert_eq!(
            PALETTE_ROLES.len(),
            44,
            "44 roles: 1 outline + 10 ramps + 3 flowers"
        );
        assert_eq!(keys.len(), 44);
        assert_eq!(colours.len(), 44, "every role is a distinct colour");
        // Every constant ramp is represented in the table, in order, dark -> light.
        for &(name, ramp, keys_str) in RAMPS {
            for (i, key) in keys_str.chars().enumerate() {
                assert_eq!(
                    palette.get(key),
                    Some(ramp[i]),
                    "{name} key '{key}' out of order"
                );
            }
        }
        assert_eq!(palette.get('N'), Some(FLOWER_RED));
        assert_eq!(palette.get('P'), Some(FLOWER_GOLD));
        assert_eq!(palette.get('Q'), Some(FLOWER_BLUE));
    }

    #[test]
    fn outline_is_warm_umber_never_navy_or_teal() {
        let c = OUTLINE;
        assert_eq!(c, [47, 28, 16], "sampled pack outline colour");
        assert!(c[0] > c[1] && c[1] > c[2], "warm brown: red > green > blue");
        assert!(luminance(c) < 60.0, "dark enough to read as an ink line");
        // Not the old navy [24,28,38] and not a teal/forest contour.
        assert_ne!(c, [24, 28, 38]);
        assert_ne!(c, [24, 28, 38], "navy outline is retired");
        assert!(c[0] > c[2] + 20, "no blue cast");
        for &(key, name, colour) in PALETTE_ROLES {
            if key == 'O' {
                continue;
            }
            assert_ne!(colour, OUTLINE, "{name} duplicates the outline colour");
        }
        // Only the outline role is this dark warm brown; ramp bottoms are different colours.
        for (prop, spr) in sprites() {
            let mut outline_px = 0usize;
            for y in 0..spr.height {
                for x in 0..spr.width {
                    if alpha(&spr, x, y) == 255 && rgb(&spr, x, y) == OUTLINE {
                        outline_px += 1;
                    }
                }
            }
            assert!(outline_px > 0, "{}: no warm-umber outline pixels", prop.id);
            assert!(
                outline_px >= 40,
                "{}: outline suspiciously thin ({outline_px} px)",
                prop.id
            );
        }
    }

    #[test]
    fn facet_ramps_are_hard_stepped_pack_tones() {
        for &(name, ramp, keys_str) in RAMPS {
            assert!(
                (3..=5).contains(&ramp.len()),
                "{name}: expected 3-5 flat tones, got {}",
                ramp.len()
            );
            assert_eq!(keys_str.chars().count(), ramp.len(), "{name}: key count");
            let mut prev = 0.0;
            for (i, &tone) in ramp.iter().enumerate() {
                let l = luminance(tone);
                assert!(
                    l > prev + 10.0,
                    "{name}[{i}] must step up clearly from the previous tone ({prev:.1} -> {l:.1}); hard facets, not soft shading"
                );
                prev = l;
            }
        }
        // Each ramp stays inside its own colour family (facets read as one material).
        for &tone in &STONE {
            assert!(
                tone[0] as i32 - tone[2] as i32 <= 22,
                "stone stays neutral grey"
            );
        }
        for &tone in &PLASTER {
            assert!(
                tone[0] > tone[1] && tone[1] > tone[2],
                "plaster stays warm cream"
            );
        }
        for &tone in &LEAF {
            assert!(tone[1] > tone[0] && tone[1] > tone[2], "leaf stays green");
        }
        for &tone in &TEAL {
            assert!(
                tone[1] > tone[0] && tone[1] >= tone[2],
                "teal stays verdigris green"
            );
        }
        for &tone in &BLUE {
            assert!(tone[2] > tone[0], "blue stays blue");
        }
        for &tone in &GLOW {
            assert!(tone[0] > tone[2], "glow stays warm");
        }
        for &tone in &MAGIC {
            assert!(
                tone[1] > tone[0] && tone[2] > tone[0],
                "rune light stays cyan"
            );
        }
    }

    #[test]
    fn bright_pack_facets_and_saturated_accents() {
        assert!(
            luminance(PLASTER[3]) > 190.0,
            "cream plaster highlight should be bright"
        );
        assert!(
            luminance(BLUE[3]) > 195.0,
            "glass/cloth highlight should be bright"
        );
        assert!(luminance(GLOW[3]) > 210.0, "window/flame core should glow");
        assert!(luminance(MAGIC[3]) > 210.0, "rune core should glow");
        assert!(luminance(WOOD[4]) > 125.0, "timber highlight reads sunlit");
        assert!(luminance(LEAF[3]) > 130.0, "leaf highlight reads sunlit");
        for &(name, ramp, _) in RAMPS {
            for &tone in ramp {
                assert!(
                    luminance(tone) < 240.0,
                    "{name}: near-white tone {tone:?} is off-style"
                );
            }
        }
        for (name, c) in [
            ("red", FLOWER_RED),
            ("gold", FLOWER_GOLD),
            ("blue", FLOWER_BLUE),
        ] {
            let max = c.iter().copied().max().unwrap() as i32;
            let min = c.iter().copied().min().unwrap() as i32;
            assert!(
                max - min > 110,
                "flower {name} should be a saturated dot, got {c:?}"
            );
        }
        // No material is a flat single colour: every spr uses several tones of every material it
        // contains (checked via the hero below).
    }

    #[test]
    fn every_role_is_used_by_the_family() {
        let mut used: HashSet<Rgb> = HashSet::new();
        for (_, spr) in sprites() {
            used.extend(opaque_colors(&spr));
        }
        for &(key, name, colour) in PALETTE_ROLES {
            assert!(
                used.contains(&colour),
                "role '{key}' ({name}) is never painted by any authored prop"
            );
        }
        assert_eq!(
            used.len(),
            PALETTE_ROLES.len(),
            "family paints exactly the 44 roles"
        );
    }

    // ---------------------------------------------------------------- registry

    #[test]
    fn registry_ids_and_names_are_unique_and_non_empty() {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for p in authored_props() {
            assert!(!p.id.is_empty() && !p.name.is_empty());
            assert!(ids.insert(p.id), "duplicate id {}", p.id);
            assert!(names.insert(p.name), "duplicate name {}", p.name);
            assert_eq!(authored_prop(p.id).map(|q| q.id), Some(p.id));
        }
        assert_eq!(authored_props().len(), 8);
        assert!(authored_prop("missing").is_none());
    }

    #[test]
    fn footprints_are_positive_and_tags_known() {
        for p in authored_props() {
            assert!(
                p.footprint_cells.0 > 0 && p.footprint_cells.1 > 0,
                "{}: footprint",
                p.id
            );
            assert!(!p.tags.is_empty(), "{}: needs tags", p.id);
            for tag in p.tags {
                assert!(
                    TAG_VOCABULARY.contains(tag),
                    "{}: unknown tag '{tag}'",
                    p.id
                );
            }
            assert!(
                p.tags.contains(&"solid") || p.tags.contains(&"decoration"),
                "{}: no role tag",
                p.id
            );
        }
    }

    #[test]
    fn first_fantasy_family_is_registered_with_pack_dimensions() {
        // (id, width, height, footprint, tags) — ids, footprints and tags are unchanged from
        // the first pass; the pack-style rebuild keeps the established sizes.
        let expect: &[(&str, u32, u32, (u16, u16), &[&str])] = &[
            (
                "hut",
                96,
                90,
                (4, 2),
                &["hero", "structure", "solid", "light"],
            ),
            (
                "chest_closed",
                18,
                18,
                (1, 1),
                &["container", "interactable", "solid"],
            ),
            (
                "signpost",
                18,
                28,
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
                20,
                21,
                (1, 1),
                &["interactable", "light", "decoration"],
            ),
            (
                "fence",
                16,
                18,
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
            (88..=100).contains(&hut.width) && (84..=94).contains(&hut.height),
            "wayhouse should be a broad landmark: {}x{}",
            hut.width,
            hut.height
        );
    }

    #[test]
    fn optional_family_members_round_out_the_set() {
        let expect: &[(&str, u32, u32, (u16, u16), &[&str])] = &[
            (
                "chest_open",
                18,
                23,
                (1, 1),
                &["container", "interactable", "decoration"],
            ),
            (
                "well",
                34,
                44,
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
    fn art_is_a_plain_deterministic_fn_constructor() {
        // `art` is a `fn() -> SpriteImage`: no biome argument, no hidden state.
        let f: fn() -> SpriteImage = authored_prop("hut").unwrap().art;
        let a = f();
        let b = f();
        assert_eq!(a.width, b.width);
        assert_eq!(a.height, b.height);
        assert_eq!(a.base_offset_y, b.base_offset_y);
        assert_eq!(
            a.pixels, b.pixels,
            "same prop paints identically every call"
        );
        let c = (authored_prop("hut").unwrap().art)();
        assert_eq!(a.pixels, c.pixels);
        // ... and the pack palette is independent of the biome enum entirely.
        assert_eq!(sprites().len(), Biome::ALL.len().min(1) * 8);
    }

    #[test]
    fn hero_piece_keeps_its_pack_material_mix() {
        let spr = (authored_prop("hut").unwrap().art)();
        let mut counts: std::collections::HashMap<Rgb, usize> = std::collections::HashMap::new();
        for p in spr.pixels.chunks_exact(4) {
            if p[3] == 255 {
                *counts.entry([p[0], p[1], p[2]]).or_insert(0) += 1;
            }
        }
        let count = |ramp: &[Rgb]| -> usize {
            ramp.iter()
                .map(|c| counts.get(c).copied().unwrap_or(0))
                .sum()
        };
        let stone = count(&STONE);
        let plaster = count(&PLASTER);
        let wood = count(&WOOD);
        let leaf = count(&LEAF);
        let teal = count(&TEAL);
        let blue = count(&BLUE);
        let brass = count(&BRASS);
        let iron = count(&IRON);
        let glow = count(&GLOW);
        let magic = count(&MAGIC);
        let flowers = counts.get(&FLOWER_RED).copied().unwrap_or(0)
            + counts.get(&FLOWER_GOLD).copied().unwrap_or(0)
            + counts.get(&FLOWER_BLUE).copied().unwrap_or(0);
        let outline = counts.get(&OUTLINE).copied().unwrap_or(0);
        assert!(
            stone >= 1200,
            "stone plinth/arch/window/plinth too small ({stone} px)"
        );
        assert!(
            plaster >= 150,
            "cream plaster panels too small ({plaster} px)"
        );
        assert!(wood >= 2000, "timber roof/wall/door too small ({wood} px)");
        assert!(leaf >= 300, "base leaf clumps too small ({leaf} px)");
        assert!(
            teal >= 200,
            "teal shingle dome/cupola too small ({teal} px)"
        );
        assert!(
            blue >= 100,
            "blue banner/pennant/glass too small ({blue} px)"
        );
        assert!(
            brass >= 80,
            "brass fittings/finial/emblem too small ({brass} px)"
        );
        assert!(iron >= 50, "iron straps/lantern too small ({iron} px)");
        assert!(glow >= 120, "window + lantern glow missing ({glow} px)");
        assert!(magic >= 8, "cyan rune keystone missing ({magic} px)");
        assert!(
            flowers >= 20,
            "saturated flower dots missing ({flowers} px)"
        );
        assert!(
            outline >= 300,
            "warm-umber outline should wrap the big silhouette ({outline} px)"
        );
        assert!(wood > stone, "the dark timber roof stays the dominant mass");
        // The hero uses the whole palette: flat stepped facets, no invented in-between shades.
        assert_eq!(counts.len(), 44, "hero paints exactly the 44 fixed roles");
    }

    // ---------------------------------------------------------------- sprites

    #[test]
    fn sprites_are_well_formed() {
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
        assert_eq!(specs.len(), authored_props().len());
        for &(id, rows) in specs {
            let prop = authored_prop(id).unwrap_or_else(|| panic!("missing prop {id}"));
            let spr = (prop.art)();
            assert_eq!(
                spr.width as usize,
                rows[0].chars().count(),
                "{id}: map width"
            );
            assert_eq!(spr.height as usize, rows.len(), "{id}: map height");
            assert_eq!(
                spr.pixels.len(),
                (spr.width * spr.height * 4) as usize,
                "{id}: pixel buffer"
            );
            assert!(
                spr.height > spr.base_offset_y,
                "{id}: base_offset_y inside canvas"
            );
            let opaque = spr.pixels.chunks_exact(4).filter(|p| p[3] == 255).count();
            assert!(
                opaque > 80,
                "{id}: nearly empty sprite ({opaque} opaque px)"
            );
        }
    }

    #[test]
    fn alpha_is_crisp_and_shadow_is_the_only_translucency() {
        for (prop, spr) in sprites() {
            for (i, px) in spr.pixels.chunks_exact(4).enumerate() {
                let a = px[3];
                assert!(
                    matches!(a, 0 | 40 | 78 | 124 | 255),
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
                        "{}: partial alpha is reserved for the black ground shadow (pixel {i})",
                        prop.id
                    );
                }
            }
            assert_eq!(SHADOW_RGB, [0, 0, 0], "pack shadows are pure black");
        }
    }

    #[test]
    fn base_line_contact_row_and_shadow_ground_every_prop() {
        for (prop, spr) in sprites() {
            let below = spr.height - spr.base_offset_y;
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
            let contact = (0..spr.width)
                .filter(|&x| alpha(&spr, x, below) == 124)
                .count();
            assert!(
                contact >= 11,
                "{}: contact row too short ({contact} px)",
                prop.id
            );
            let mut shadow = 0usize;
            for y in 0..spr.height {
                for x in 0..spr.width {
                    if matches!(alpha(&spr, x, y), 40 | 78 | 124) {
                        shadow += 1;
                    }
                }
            }
            assert!(
                shadow >= contact + 12,
                "{}: soft shadow ellipse is missing ({shadow} px)",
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
                        "{}: opaque art clips at the canvas border ({x},{y}) rgb {c:?}",
                        prop.id
                    );
                }
            }
        }
    }

    #[test]
    fn outline_is_closed_around_every_silhouette() {
        // Every opaque pixel touching transparency is the warm-umber outline colour, glow and
        // rune pixels included. There is no un-outlined overlay layer.
        for (prop, spr) in sprites() {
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
                    if touches_air {
                        panic!(
                            "{}: art pixel at ({x},{y}) touches transparency but is not the warm-umber outline (rgb {c:?}, outline {OUTLINE:?})",
                            prop.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn fence_tiles_horizontally() {
        let prop = authored_prop("fence").expect("fence registered");
        assert!(prop.tags.contains(&"tiles_x"));
        let spr = (prop.art)();
        let (w, h) = (spr.width, spr.height);
        let p = pack_palette();
        assert_eq!(w, 16, "a fence tile is one 16 px world cell");
        let base_row = h - spr.base_offset_y;
        for y in 0..base_row {
            assert_eq!(
                pixel(&spr, 0, y),
                pixel(&spr, w - 1, y),
                "fence seam columns differ at row {y}"
            );
        }
        for y in base_row..h {
            let a = alpha(&spr, 0, y);
            let b = alpha(&spr, w - 1, y);
            assert_eq!(
                a == 0,
                b == 0,
                "fence shadow seam mismatch at row {y} (alpha {a} vs {b})"
            );
            assert!(matches!(a, 0 | 40 | 78 | 124) && matches!(b, 0 | 40 | 78 | 124));
        }
        assert_eq!(
            alpha(&spr, 0, base_row),
            40,
            "soft shadow should reach the tile edge at the seam row"
        );
        assert!(
            alpha(&spr, w - 1, base_row) >= 40,
            "soft shadow should reach the tile edge at the seam row"
        );
        // The seam columns carry both wooden rails plus the shared outline rows between them.
        let rail_rows = [7u32, 8, 10, 11];
        let wood = [p.wood[1], p.wood[2], p.wood[3], p.wood[4]];
        for y in rail_rows {
            let c = rgb(&spr, 0, y);
            assert!(
                wood.contains(&c),
                "fence seam row {y} should be rail wood, got {c:?}"
            );
            assert_eq!(rgb(&spr, w - 1, y), c);
        }
        for y in [6u32, 9, 12] {
            assert_eq!(
                rgb(&spr, 0, y),
                OUTLINE,
                "seam row {y} should be the outline row"
            );
            assert_eq!(rgb(&spr, w - 1, y), OUTLINE);
        }
        // Teal shingle cap + stone post + leaf clumps live in the middle of the tile.
        let mut teal = 0usize;
        let mut stone = 0usize;
        let mut leaf = 0usize;
        for y in 0..base_row {
            for x in 0..w {
                let c = rgb(&spr, x, y);
                if p.teal.contains(&c) {
                    teal += 1;
                }
                if p.stone.contains(&c) {
                    stone += 1;
                }
                if p.leaf.contains(&c) {
                    leaf += 1;
                }
            }
        }
        assert!(teal >= 8, "fence post needs a teal shingle cap ({teal} px)");
        assert!(stone >= 30, "fence post should be grey stone ({stone} px)");
        assert!(leaf >= 12, "fence base should have leaf tufts ({leaf} px)");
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
        // 4x2 hut base at (352, 375): cells x20..=23, y21..=23.
        assert_eq!(footprint_cells(352, 375, (4, 2)), (20, 23, 21, 23));
        // 1x1 props: base at the right/bottom edge of the cell.
        assert_eq!(footprint_cells(440, 382, (1, 1)), (27, 27, 22, 23));
        assert_eq!(footprint_cells(456, 384, (1, 1)), (28, 28, 23, 23));
        // Negative coordinates stay in the cell of their base row.
        assert_eq!(footprint_cells(-8, -3, (1, 1)), (-1, -1, -2, -1));
    }

    #[test]
    fn map_keys_only_live_in_the_palette() {
        for &rows in ALL_MAPS {
            for row in rows {
                assert!(
                    !row.contains('#'),
                    "pixel maps must not contain hex colours"
                );
                for ch in row.chars() {
                    assert!(
                        ch == '.' || PALETTE_ROLES.iter().any(|&(k, _, _)| k == ch),
                        "stray map char '{ch}'"
                    );
                }
            }
        }
    }

    #[test]
    fn palette_has_no_navy_or_teal_outline_stand_ins() {
        // The retired navy outline and the painterly teal contour must not come back as roles.
        for &(key, name, colour) in PALETTE_ROLES {
            assert_ne!(
                colour,
                [24, 28, 38],
                "{key} ({name}) is the retired navy outline"
            );
            assert_ne!(
                colour,
                [12, 24, 26],
                "{key} ({name}) is the retired teal shadow"
            );
        }
        // Shadow is the pack's plain black, not a coloured contour stand-in.
        assert_eq!(SHADOW_RGB, [0, 0, 0]);
    }
}
