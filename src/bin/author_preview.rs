//! Static style-board renderer for the authored fantasy props (`terrain::author`).
//!
//! No Bevy, no window, no game loop: it builds real terrain chunks around a biome sample,
//! finds a flat, single-level, 14×6-cell clearing of that biome, lays out the authored
//! objects on grid-verified footprints (skipping procedural props whose sprites would
//! overlap the clearing), adds the explorer and y-sorts everything by base line. The authored
//! objects are fixed Pixel Crawler–style sprites (`(prop.art)()` — warm-umber outline, pack
//! palette), so the board shows the authored family sitting beside the pack trees, rocks and
//! scatter props of whatever biome the board is built from. It also writes a 1× board at real
//! game scale and a 4× contact sheet of every authored prop on the flat pack-green sheet tone.
//!
//! Examples:
//! ```text
//! cargo run --release --bin author_preview -- --out target/terrain_previews/author_style_board.png
//! cargo run --release --bin author_preview -- --out target/terrain_previews/author_style_board.png \
//!     --sheet target/terrain_previews/author_style_board_sheet.png
//! cargo run --release --bin author_preview -- --biome savanna --out target/terrain_previews/author_style_board_savanna.png
//! ```
//!
//! `--out <png>` writes the board at `--scale` (default 3) and its 1× sibling
//! (`<name>_1x.png`, override with `--out-1x`). The board is the 480×270 game-view crop of
//! the composed 3×2-chunk window, centred on the clearing, so the 1× board is exactly one
//! virtual screen at real game scale. `--sheet <png>` writes every authored prop at 4× on the
//! flat green sheet tone. `--biome <name>` picks the terrain biome used for the board's
//! ground/procedural props (default `meadow`; also autumn, taiga, snowy, marsh, savanna,
//! desert, rainforest, highland) — the authored sprites themselves are biome-independent.
//! Defaults: seed 7, scale 3.

use pixel_water_sim::terrain::art::{
    Facing, SpriteImage, player_frame, player_shadow, prop_sprite,
};
use pixel_water_sim::terrain::author::{authored_props, footprint_cells};
use std::collections::HashSet;
use terrain_engine::{Biome, CellKind, PropKind, TerrainEngine, biome_def};

// ============================================================================
// Site constants
// ============================================================================

/// The board is a 3×2-chunk window (768×512 px at 1×).
const SITE_COLS: i32 = 3;
const SITE_ROWS: i32 = 2;
/// The authored layout needs a flat, single-level clearing of 14×6 cells of the chosen biome.
const CLEARING_W: i32 = 14;
const CLEARING_H: i32 = 6;
/// Layout offsets in pixels from the clearing's top-left corner: `(id, dx, dy)`, where
/// `(dx, dy)` is the prop's base line (horizontal centre, base y). Fence entries repeat to
/// show the horizontal tiling. Every footprint is checked against the terrain before draw.
const LAYOUT: &[(&str, i32, i32)] = &[
    ("hut", 80, 87),
    ("signpost", 24, 94),
    ("rune_stone", 136, 64),
    ("chest_open", 166, 64),
    ("chest_closed", 40, 94),
    ("campfire", 136, 94),
    ("well", 192, 64),
    ("fence", 184, 94),
    ("fence", 200, 94),
    ("fence", 216, 94),
];
/// Explorer base line offset from the clearing's top-left corner (near hut door + chest).
const EXPLORER_AT: (i32, i32) = (70, 93);
/// Game virtual-screen size; the style board is cropped to this view centred on the clearing.
const VIEW_W: usize = 480;
const VIEW_H: usize = 270;
/// Explorer sprite size (World Build pack Body_A 20x32 art; no footprint cells).
const EXPLORER_ART: (u32, u32) = (20, 32);

// ============================================================================
// CLI
// ============================================================================

struct Opts {
    seed: u64,
    out: Option<String>,
    out_1x: Option<String>,
    sheet: Option<String>,
    scale: u32,
    radius: i32,
    biome: Biome,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            seed: 7,
            out: None,
            out_1x: None,
            sheet: None,
            scale: 3,
            radius: 12,
            biome: Biome::EmeraldMeadow,
        }
    }
}

/// Parse a `--biome` slug (case-insensitive).
fn parse_biome(name: &str) -> Option<Biome> {
    match name.to_ascii_lowercase().as_str() {
        "meadow" | "emerald" | "emerald_meadow" => Some(Biome::EmeraldMeadow),
        "autumn" | "autumn_woodland" => Some(Biome::AutumnWoodland),
        "taiga" | "boreal" | "boreal_taiga" => Some(Biome::BorealTaiga),
        "snowy" | "alpine" | "snowy_alpine" => Some(Biome::SnowyAlpine),
        "marsh" | "gloamfen" | "gloamfen_marsh" => Some(Biome::GloamfenMarsh),
        "savanna" | "sunlit_savanna" => Some(Biome::SunlitSavanna),
        "desert" | "sunbaked_desert" => Some(Biome::SunbakedDesert),
        "rainforest" => Some(Biome::Rainforest),
        "highland" | "highland_rock" => Some(Biome::HighlandRock),
        _ => None,
    }
}

const BIOME_SLUGS: &str =
    "meadow, autumn, taiga, snowy, marsh, savanna, desert, rainforest, highland";

fn usage() -> &'static str {
    "usage: author_preview --out <png> [--out-1x <png>] [--scale 1..=6] [--seed <u64>] [--radius <chunks>] [--biome <name>] [--sheet <png>]"
}

fn parse_args() -> Result<Opts, String> {
    let mut o = Opts::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    let next = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i)
            .cloned()
            .ok_or_else(|| format!("missing value for {name}"))
    };
    while i < args.len() {
        match args[i].as_str() {
            "--seed" => {
                o.seed = next(&mut i, "--seed")?
                    .parse()
                    .map_err(|_| "bad --seed".to_string())?
            }
            "--out" => o.out = Some(next(&mut i, "--out")?),
            "--out-1x" => o.out_1x = Some(next(&mut i, "--out-1x")?),
            "--sheet" => o.sheet = Some(next(&mut i, "--sheet")?),
            "--scale" => {
                o.scale = next(&mut i, "--scale")?
                    .parse()
                    .map_err(|_| "bad --scale".to_string())?
            }
            "--radius" => {
                o.radius = next(&mut i, "--radius")?
                    .parse()
                    .map_err(|_| "bad --radius".to_string())?
            }
            "--biome" => {
                let name = next(&mut i, "--biome")?;
                o.biome = parse_biome(&name).ok_or_else(|| {
                    format!("unknown --biome '{name}' (choose one of: {BIOME_SLUGS})")
                })?
            }
            "-h" | "--help" => {
                println!("{}", usage());
                println!(
                    "  --out <png>     480x270 game-view style board (from real 3x2 chunks) at --scale (default 3), plus a 1× board"
                );
                println!("  --out-1x <png>  override the 1× board path (default: <out>_1x.png)");
                println!(
                    "  --sheet <png>   contact sheet of every authored prop at 4× on flat pack green [86,112,52]"
                );
                println!("  --seed <u64>    terrain seed (default 7)");
                println!("  --scale <n>     board upscale 1..=6 (default 3)");
                println!(
                    "  --radius <n>    chunk radius searched for a sample chunk of the biome (default 12)"
                );
                println!(
                    "  --biome <name>  terrain biome for the board: {BIOME_SLUGS} (default meadow)"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
        i += 1;
    }
    if o.out.is_none() && o.sheet.is_none() {
        return Err("nothing to do: pass --out <png> and/or --sheet <png>".into());
    }
    if o.scale == 0 || o.scale > 6 {
        return Err("--scale must be 1..=6".into());
    }
    if o.radius < 1 || o.radius > 40 {
        return Err("--radius must be 1..=40".into());
    }
    Ok(o)
}

fn default_1x_path(out: &str) -> String {
    let p = std::path::Path::new(out);
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("author_style_board");
    match p.extension().and_then(|e| e.to_str()) {
        Some(ext) => p
            .with_file_name(format!("{stem}_1x.{ext}"))
            .to_string_lossy()
            .into_owned(),
        None => format!("{out}_1x"),
    }
}

// ============================================================================
// Pixel canvas + PNG output (minimal helpers copied from terrain_preview.rs)
// ============================================================================

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize, bg: [u8; 4]) -> Self {
        let mut px = vec![0u8; w * h * 4];
        for c in px.chunks_exact_mut(4) {
            c.copy_from_slice(&bg);
        }
        Self { w, h, px }
    }

    #[inline]
    fn blend(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let o = ((y as usize) * self.w + x as usize) * 4;
        let a = c[3] as u32;
        if a == 0 {
            return;
        }
        if a == 255 {
            self.px[o..o + 4].copy_from_slice(&c);
            return;
        }
        for k in 0..3 {
            self.px[o + k] =
                ((c[k] as u32 * a + self.px[o + k] as u32 * (255 - a) + 127) / 255) as u8;
        }
        self.px[o + 3] = 255;
    }

    /// Copy opaque RGBA rows (chunk textures are fully opaque).
    fn blit_opaque(&mut self, src: &[u8], sw: usize, sh: usize, dx: usize, dy: usize) {
        for y in 0..sh {
            let ty = dy + y;
            if ty >= self.h {
                break;
            }
            let src_start = y * sw * 4;
            let dst_start = (ty * self.w + dx) * 4;
            let n = sw.min(self.w.saturating_sub(dx)) * 4;
            if n > 0 {
                self.px[dst_start..dst_start + n].copy_from_slice(&src[src_start..src_start + n]);
            }
        }
    }

    /// Blend a sprite with its top-left corner at (top_x, top_y).
    fn blit_sprite(&mut self, art: &SpriteImage, top_x: i32, top_y: i32) {
        for y in 0..art.height as i32 {
            for x in 0..art.width as i32 {
                let o = ((y as u32 * art.width + x as u32) * 4) as usize;
                let c = [
                    art.pixels[o],
                    art.pixels[o + 1],
                    art.pixels[o + 2],
                    art.pixels[o + 3],
                ];
                if c[3] != 0 {
                    self.blend(top_x + x, top_y + y, c);
                }
            }
        }
    }

    /// Draw a sprite with its base line at (base_x, base_y): the same anchor rule as
    /// `SpriteImage::anchor_y` and `terrain_preview`.
    fn draw_sprite(&mut self, art: &SpriteImage, base_x: i32, base_y: i32) {
        let top_x = base_x - art.width as i32 / 2;
        let top_y = base_y - (art.height as i32 - art.base_offset_y as i32);
        self.blit_sprite(art, top_x, top_y);
    }

    /// Nearest-neighbour integer upscale.
    fn upscaled(&self, scale: u32) -> Canvas {
        let s = scale.max(1) as usize;
        let mut out = Canvas {
            w: self.w * s,
            h: self.h * s,
            px: vec![0u8; self.w * s * self.h * s * 4],
        };
        for y in 0..self.h {
            for x in 0..self.w {
                let src = (y * self.w + x) * 4;
                let c = &self.px[src..src + 4];
                for sy in 0..s {
                    for sx in 0..s {
                        let dst = ((y * s + sy) * out.w + x * s + sx) * 4;
                        out.px[dst..dst + 4].copy_from_slice(c);
                    }
                }
            }
        }
        out
    }

    /// Copy a sub-rectangle (pixels, top-left origin) into a new canvas.
    fn crop(&self, x0: usize, y0: usize, w: usize, h: usize) -> Canvas {
        assert!(x0 + w <= self.w && y0 + h <= self.h, "crop out of bounds");
        let mut out = Canvas {
            w,
            h,
            px: vec![0u8; w * h * 4],
        };
        for y in 0..h {
            let src = ((y0 + y) * self.w + x0) * 4;
            let dst = y * w * 4;
            out.px[dst..dst + w * 4].copy_from_slice(&self.px[src..src + w * 4]);
        }
        out
    }

    fn save(&self, path: &str) -> Result<(), String> {
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("creating {}: {e}", parent.display()))?;
            }
        }
        let img = image::RgbaImage::from_raw(self.w as u32, self.h as u32, self.px.clone())
            .ok_or_else(|| "bad image buffer".to_string())?;
        img.save(path).map_err(|e| format!("saving {path}: {e}"))
    }
}

// ============================================================================
// Site search: flat, single-level Emerald Meadow clearing in a 3×2 chunk window
// ============================================================================

#[derive(Clone, Copy, Debug)]
struct Site {
    /// World chunk coordinates of the window's top-left chunk.
    window_cx: i32,
    window_cy: i32,
    /// World cell coordinates of the clearing's top-left cell.
    clearing_cell_x: i32,
    clearing_cell_y: i32,
    /// Shared terrace level of every clearing cell.
    level: u8,
    /// Squared distance (px²) between clearing centre and window centre; lower is better.
    centre_dist2: i64,
}

/// One cell of a 3×2 chunk window from generated chunk data, in window-local cells.
fn window_cell(chunks: &[terrain_engine::ChunkData], lx: i32, ly: i32) -> terrain_engine::Cell {
    let ci = ((ly / 16) * SITE_COLS + (lx / 16)) as usize;
    chunks[ci].cells[(((ly % 16) * 16) + (lx % 16)) as usize]
}

/// Deterministically search 3×2-chunk windows containing the meadow sample chunk for a
/// flat, single-level, all-Emerald-Meadow clearing of 14×6 cells. Candidates are scored by
/// how centrally the clearing sits in the 768×512 board; ties keep the first found.
fn find_site(engine: &TerrainEngine, biome: Biome, sample_cx: i32, sample_cy: i32) -> Option<Site> {
    let mut best: Option<Site> = None;
    let mut chunks: Vec<terrain_engine::ChunkData> =
        Vec::with_capacity((SITE_COLS * SITE_ROWS) as usize);
    for wy in (sample_cy - 1)..=sample_cy {
        for wx in (sample_cx - 2)..=sample_cx {
            chunks.clear();
            for dy in 0..SITE_ROWS {
                for dx in 0..SITE_COLS {
                    chunks.push(engine.generate_chunk(wx + dx, wy + dy));
                }
            }
            let max_rx = SITE_COLS * 16 - CLEARING_W;
            let max_ry = SITE_ROWS * 16 - CLEARING_H;
            for ry in 0..=max_ry {
                for rx in 0..=max_rx {
                    let mut level: Option<u8> = None;
                    let mut ok = true;
                    'check: for y in ry..ry + CLEARING_H {
                        for x in rx..rx + CLEARING_W {
                            let c = window_cell(&chunks, x, y);
                            if c.kind != CellKind::Ground || c.biome != biome {
                                ok = false;
                                break 'check;
                            }
                            match level {
                                None => level = Some(c.level),
                                Some(l) if l != c.level => {
                                    ok = false;
                                    break 'check;
                                }
                                _ => {}
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    let centre_x = (rx as f64 + CLEARING_W as f64 / 2.0) * 16.0;
                    let centre_y = (ry as f64 + CLEARING_H as f64 / 2.0) * 16.0;
                    let dx = centre_x - (SITE_COLS as f64 * 128.0);
                    let dy = centre_y - (SITE_ROWS as f64 * 128.0);
                    let centre_dist2 = (dx * dx + dy * dy).round() as i64;
                    if best.map_or(true, |b| centre_dist2 < b.centre_dist2) {
                        best = Some(Site {
                            window_cx: wx,
                            window_cy: wy,
                            clearing_cell_x: wx * 16 + rx,
                            clearing_cell_y: wy * 16 + ry,
                            level: level.unwrap_or(0),
                            centre_dist2,
                        });
                    }
                }
            }
        }
    }
    best
}

// ============================================================================
// Board composition
// ============================================================================

enum Item {
    Proc {
        biome: Biome,
        kind: PropKind,
        variant: u8,
        base_x: i32,
        base_y: i32,
    },
    Authored {
        prop_index: usize,
        base_x: i32,
        base_y: i32,
    },
    Explorer {
        base_x: i32,
        base_y: i32,
        shadow: SpriteImage,
        frame: SpriteImage,
    },
}

impl Item {
    /// Sort key: base line first (higher on screen draws first), then base x for ties.
    fn base(&self) -> (i32, i32) {
        match self {
            Item::Proc { base_x, base_y, .. } => (*base_y, *base_x),
            Item::Authored { base_x, base_y, .. } => (*base_y, *base_x),
            Item::Explorer { base_x, base_y, .. } => (*base_y, *base_x),
        }
    }
}

/// Sprite bounding box for a base-line placement: `(left, top, right, bottom)` in pixels.
fn sprite_bbox(art: &SpriteImage, base_x: i32, base_y: i32) -> (i32, i32, i32, i32) {
    let left = base_x - art.width as i32 / 2;
    let top = base_y - (art.height as i32 - art.base_offset_y as i32);
    (left, top, left + art.width as i32, top + art.height as i32)
}

fn rects_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1
}

/// Compose the deterministically chosen meadow site for `seed` into a 768×512 canvas.
fn compose_site(engine: &TerrainEngine, radius: i32, biome: Biome) -> Result<Canvas, String> {
    let seed = engine.seed();
    let sample = engine.find_biome_sample(biome, (0, 0), radius).ok_or_else(|| {
        format!(
            "no {} sample within {radius} chunks of (0,0); try a larger --radius or another --seed",
            biome.name()
        )
    })?;
    println!(
        "seed {seed}: {} sample chunk ({}, {}), walkable cell at ({:.0}, {:.0})",
        biome.name(),
        sample.chunk_x,
        sample.chunk_y,
        sample.pos_px.x,
        sample.pos_px.y
    );
    let site = find_site(engine, biome, sample.chunk_x, sample.chunk_y).ok_or_else(|| {
        format!(
            "no flat {CLEARING_W}x{CLEARING_H}-cell single-level {} clearing in the 3x2 chunk windows around the sample; try another --seed or --biome",
            biome.name()
        )
    })?;
    let ox = site.window_cx * 256;
    let oy = site.window_cy * 256;
    println!(
        "window: chunks ({}, {})..=({}, {}) = {}x{} px (world origin ({ox}, {oy}))",
        site.window_cx,
        site.window_cy,
        site.window_cx + SITE_COLS - 1,
        site.window_cy + SITE_ROWS - 1,
        SITE_COLS * 256,
        SITE_ROWS * 256
    );
    println!(
        "clearing: world cells ({}, {})..=({}, {}), terrace level {}, {:?}x{:?} = {}x{} px, centre score {} px²",
        site.clearing_cell_x,
        site.clearing_cell_y,
        site.clearing_cell_x + CLEARING_W - 1,
        site.clearing_cell_y + CLEARING_H - 1,
        site.level,
        CLEARING_W,
        CLEARING_H,
        CLEARING_W * 16,
        CLEARING_H * 16,
        site.centre_dist2
    );

    // Build the six real chunks and compose their painted textures.
    let mut canvas = Canvas::new(
        (SITE_COLS * 256) as usize,
        (SITE_ROWS * 256) as usize,
        [20, 24, 34, 255],
    );
    let mut chunk_props = Vec::new();
    let t0 = std::time::Instant::now();
    for iy in 0..SITE_ROWS {
        for ix in 0..SITE_COLS {
            let chunk = engine.build_chunk(site.window_cx + ix, site.window_cy + iy);
            canvas.blit_opaque(
                &chunk.pixels,
                256,
                256,
                (ix * 256) as usize,
                (iy * 256) as usize,
            );
            chunk_props.extend_from_slice(&chunk.data.props);
        }
    }
    println!(
        "built {} chunks in {:.1} ms; {} procedural props in the window",
        SITE_COLS * SITE_ROWS,
        t0.elapsed().as_secs_f64() * 1000.0,
        chunk_props.len()
    );

    // World <-> canvas-local coordinates for this window.
    let clear_world_x = site.clearing_cell_x * 16;
    let clear_world_y = site.clearing_cell_y * 16;
    let clear_local_x = clear_world_x - ox;
    let clear_local_y = clear_world_y - oy;
    let clear_local = (
        clear_local_x,
        clear_local_y,
        clear_local_x + CLEARING_W * 16,
        clear_local_y + CLEARING_H * 16,
    );
    let clear_cells = (
        site.clearing_cell_x,
        site.clearing_cell_x + CLEARING_W - 1,
        site.clearing_cell_y,
        site.clearing_cell_y + CLEARING_H - 1,
    );

    // Layout: look up registry entries, validate footprints on the real terrain, and
    // reserve the cells so no two authored props can claim the same ground.
    let props = authored_props();
    let mut items: Vec<Item> = Vec::new();
    let mut reserved: HashSet<(i32, i32)> = HashSet::new();
    let mut placed_log: Vec<String> = Vec::new();
    for &(id, dx, dy) in LAYOUT {
        let prop_index = props
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| format!("authored prop '{id}' is not registered"))?;
        let prop = &props[prop_index];
        let (wx, wy) = (clear_world_x + dx, clear_world_y + dy);
        let (fx0, fx1, fy0, fy1) = footprint_cells(wx, wy, prop.footprint_cells);
        if fx0 < clear_cells.0 || fx1 > clear_cells.1 || fy0 < clear_cells.2 || fy1 > clear_cells.3
        {
            return Err(format!(
                "layout: {} base ({wx}, {wy}) footprint cells x{fx0}..={fx1} y{fy0}..={fy1} leave the clearing",
                prop.id
            ));
        }
        for cy in fy0..=fy1 {
            for cx in fx0..=fx1 {
                let cell = engine.cell(cx, cy);
                if cell.kind != CellKind::Ground || cell.biome != biome || cell.level != site.level
                {
                    return Err(format!(
                        "layout: {} footprint cell ({cx}, {cy}) is not level-{} {} ground ({:?}, {:?}, level {})",
                        prop.id,
                        site.level,
                        biome.name(),
                        cell.kind,
                        cell.biome,
                        cell.level
                    ));
                }
                if !reserved.insert((cx, cy)) {
                    return Err(format!(
                        "layout: {} footprint cell ({cx}, {cy}) is already reserved by another prop",
                        prop.id
                    ));
                }
            }
        }
        placed_log.push(format!(
            "  {:<12} base ({:4},{:4})  footprint {}x{} cells  ground cells x{fx0}..={fx1} y{fy0}..={fy1}  tags {:?}",
            prop.id,
            wx,
            wy,
            prop.footprint_cells.0,
            prop.footprint_cells.1,
            prop.tags
        ));
        items.push(Item::Authored {
            prop_index,
            base_x: wx - ox,
            base_y: wy - oy,
        });
    }
    // Explorer near the hut door and chest: its anchor cell must also be walkable meadow.
    let (ex, ey) = (clear_world_x + EXPLORER_AT.0, clear_world_y + EXPLORER_AT.1);
    let (ecx, ecy) = (ex.div_euclid(16), (ey - 1).div_euclid(16));
    let ecell = engine.cell(ecx, ecy);
    if ecell.kind != CellKind::Ground || ecell.biome != biome || ecell.level != site.level {
        return Err(format!(
            "layout: explorer base ({ex}, {ey}) is not on level-{} {} ground",
            site.level,
            biome.name()
        ));
    }
    let frame = player_frame(Facing::Down, 0);
    let shadow = player_shadow();
    // The contact shadow stays on the ground while hopping, matching the game's
    // grounded-player convention.
    let shadow_art = shadow;
    items.push(Item::Explorer {
        base_x: ex - ox,
        base_y: ey - oy,
        shadow: shadow_art,
        frame,
    });

    // Procedural props: keep everything whose sprite does not touch the authored clearing;
    // skip the rest so nothing collides with the hand-placed objects.
    let clear_pad = (
        clear_local.0 - 2,
        clear_local.1 - 2,
        clear_local.2 + 2,
        clear_local.3 + 2,
    );
    let canvas_rect = (0, 0, SITE_COLS * 256, SITE_ROWS * 256);
    let mut proc_drawn = 0usize;
    let mut proc_skipped = 0usize;
    for p in &chunk_props {
        let biome = engine.biome_at_px(p.x_px as f32, p.y_px as f32);
        let art = prop_sprite(p.kind, p.variant, biome_def(biome));
        let lx = p.x_px - ox;
        let ly = p.y_px - oy;
        let bbox = sprite_bbox(&art, lx, ly);
        if rects_overlap(bbox, clear_pad) {
            proc_skipped += 1;
            continue;
        }
        if !rects_overlap(bbox, canvas_rect) {
            continue;
        }
        proc_drawn += 1;
        items.push(Item::Proc {
            biome,
            kind: p.kind,
            variant: p.variant,
            base_x: lx,
            base_y: ly,
        });
    }

    // Y-sort by base line (ties: base x, then insertion order). The explorer's ground
    // shadow is drawn together with the explorer at its sorted position.
    items.sort_by_key(|it| it.base());

    for it in &items {
        match it {
            Item::Proc {
                biome,
                kind,
                variant,
                base_x,
                base_y,
            } => {
                let art = prop_sprite(*kind, *variant, biome_def(*biome));
                canvas.draw_sprite(&art, *base_x, *base_y);
            }
            Item::Authored {
                prop_index,
                base_x,
                base_y,
            } => {
                let art = (props[*prop_index].art)();
                canvas.draw_sprite(&art, *base_x, *base_y);
            }
            Item::Explorer {
                base_x,
                base_y,
                shadow,
                frame,
            } => {
                canvas.blit_sprite(
                    shadow,
                    *base_x - shadow.width as i32 / 2,
                    *base_y - shadow.height as i32 + 1,
                );
                canvas.draw_sprite(frame, *base_x, *base_y);
            }
        }
    }

    println!(
        "placements (world pixels; y-sorted with {} procedural props):",
        proc_drawn
    );
    for line in &placed_log {
        println!("{line}");
    }
    println!(
        "  {:<12} base ({:4},{:4})  {}x{} sprite (player_frame(Down, 0) over player_shadow), facing Down",
        "explorer", ex, ey, EXPLORER_ART.0, EXPLORER_ART.1
    );
    println!(
        "procedural props: {proc_drawn} kept, {proc_skipped} skipped where their sprites would touch the clearing"
    );
    println!(
        "authored objects: {} placed ({} ground cells reserved); clearing inner area kept clear of procedural props",
        LAYOUT.len(),
        reserved.len()
    );

    // Frame the board like the game's 480x270 virtual screen, centred on the clearing
    // (clamped to the composed 3x2-chunk window). The 1x board is exactly that game view.
    let view_w = VIEW_W;
    let view_h = VIEW_H;
    let full_w = canvas.w;
    let full_h = canvas.h;
    let clear_cx = clear_local_x + CLEARING_W * 8;
    let clear_cy = clear_local_y + CLEARING_H * 8;
    let vx = (clear_cx - view_w as i32 / 2).clamp(0, full_w as i32 - view_w as i32) as usize;
    let vy = (clear_cy - view_h as i32 / 2).clamp(0, full_h as i32 - view_h as i32) as usize;
    println!(
        "board view: {view_w}x{view_h} px at window-local ({vx}, {vy}) — 480x270 virtual-screen crop centred on the clearing (composed from the full 3x2-chunk window {full_w}x{full_h})"
    );
    Ok(canvas.crop(vx, vy, view_w, view_h))
}

// ============================================================================
// Contact sheet
// ============================================================================

/// Flat pack-green tone behind the contact sheet (sampled from the Pixel Crawler grass palette).
const SHEET_BG: [u8; 4] = [86, 112, 52, 255];

fn run_sheet(path: &str) -> Result<(), String> {
    const PAD: usize = 8;
    const CELL_W: usize = 104;
    const CELL_H: usize = 98;
    const COLS: usize = 3;
    const SHEET_SCALE: u32 = 4;

    let props = authored_props();
    let bg = SHEET_BG;
    let rows = (props.len() + COLS - 1) / COLS;
    let w = COLS * CELL_W + (COLS + 1) * PAD;
    let h = rows * CELL_H + (rows + 1) * PAD;
    let mut sheet = Canvas::new(w, h, bg);
    // One flat pack-green board; no tiles, frames or labels baked in.
    for (i, prop) in props.iter().enumerate() {
        let col = i % COLS;
        let row = i / COLS;
        let cx = (PAD + col * (CELL_W + PAD) + CELL_W / 2) as i32;
        let base_y = (PAD + row * (CELL_H + PAD) + 91) as i32;
        let art = (prop.art)();
        if prop.tags.contains(&"tiles_x") {
            // Show three repeats so the horizontal tiling is visible on the sheet itself.
            let tile_w = art.width as i32;
            for k in -1..=1 {
                sheet.draw_sprite(&art, cx + k * tile_w, base_y);
            }
        } else {
            sheet.draw_sprite(&art, cx, base_y);
        }
        println!(
            "sheet [{i}] {:<12} {:<24} {}x{} px, base_offset_y {}, footprint {:?}, tags {:?}{}",
            prop.id,
            prop.name,
            art.width,
            art.height,
            art.base_offset_y,
            prop.footprint_cells,
            prop.tags,
            if prop.tags.contains(&"tiles_x") {
                " (shown x3)"
            } else {
                ""
            }
        );
    }
    let big = sheet.upscaled(SHEET_SCALE);
    big.save(path)?;
    println!(
        "wrote {path} ({}x{}) — every authored prop in fixed Pixel Crawler colours on flat pack green [{}, {}, {}] at {SHEET_SCALE}x",
        big.w, big.h, bg[0], bg[1], bg[2]
    );
    Ok(())
}

// ============================================================================
// Main
// ============================================================================

fn main() {
    let o = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("author_preview: {e}");
            eprintln!("{}", usage());
            std::process::exit(2);
        }
    };
    let mut result = Ok(());
    if let Some(out) = &o.out {
        let engine = TerrainEngine::new(o.seed);
        result = compose_site(&engine, o.radius, o.biome).and_then(|base| {
            let out_1x = o.out_1x.clone().unwrap_or_else(|| default_1x_path(out));
            base.save(&out_1x)?;
            println!("wrote {out_1x} ({}x{}) — 1x game scale", base.w, base.h);
            let big = base.upscaled(o.scale);
            big.save(out)?;
            println!("wrote {out} ({}x{}) — {}x board", big.w, big.h, o.scale);
            Ok(())
        });
    }
    if result.is_ok() {
        if let Some(sheet) = &o.sheet {
            result = run_sheet(sheet);
        }
    }
    if let Err(e) = result {
        eprintln!("author_preview: {e}");
        std::process::exit(1);
    }
}
