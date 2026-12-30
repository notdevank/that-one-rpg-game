//! Static preview renderer for the smooth heightfield terrain (the only visual review
//! channel — the project rule is no GUI playtests; the user gives feedback after
//! playing `--bin terrain_smooth`).
//!
//! ```text
//! cargo run --release --bin terrain_preview -- --seed 7 --spawn \
//!     --out target/terrain_previews/smooth_seed7_region.png --chunks-x 3 --chunks-y 3 --scale 2
//! cargo run --release --bin terrain_preview -- --seed 7 \
//!     --sheet target/terrain_previews/smooth_biome_sheet_seed7.png
//! ```
//!
//! `--out` composes `chunks_x × chunks_y` screen-space tiles (256×256 each) starting at
//! tile `(cx, cy)` — or centred on the seed's spawn with `--spawn` (player + shadow
//! drawn, y-sorted with the props) — upscaled by an integer `--scale`. `--sheet` finds
//! one terrain-rich sample tile per biome and composes a 3×3 biome sheet at `--sheet-scale`.
//! Chunk timings (ms/chunk avg / median / max) are printed.

use pixel_water_sim::smooth_terrain::art::{Facing, SpriteImage, player_frame, player_shadow, prop_sprite};
use pixel_water_sim::smooth_terrain::world_life::{LifeLayer, LifeSprite, collect_tile_life};
use std::time::Instant;
use terrain_smooth::{Biome, SmoothTerrain, TILE_PX};

struct Opts {
    seed: u64,
    out: Option<String>,
    sheet: Option<String>,
    landforms: Option<String>,
    worldmap: Option<String>,
    cx: Option<i32>,
    cy: Option<i32>,
    chunks_x: i32,
    chunks_y: i32,
    scale: u32,
    sheet_scale: u32,
    radius: u32,
    no_props: bool,
    spawn: bool,
    classic_ground: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            seed: 7,
            out: None,
            sheet: None,
            landforms: None,
            worldmap: None,
            cx: None,
            cy: None,
            chunks_x: 3,
            chunks_y: 3,
            scale: 2,
            sheet_scale: 2,
            radius: 5000,
            no_props: false,
            spawn: false,
            classic_ground: false,
        }
    }
}

fn parse_args() -> Result<Opts, String> {
    let mut o = Opts::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    let next = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).cloned().ok_or_else(|| format!("missing value for {name}"))
    };
    while i < args.len() {
        match args[i].as_str() {
            "--seed" => o.seed = next(&mut i, "--seed")?.parse().map_err(|_| "bad --seed".to_string())?,
            "--out" => o.out = Some(next(&mut i, "--out")?),
            "--sheet" => o.sheet = Some(next(&mut i, "--sheet")?),
            "--landforms" => o.landforms = Some(next(&mut i, "--landforms")?),
            "--worldmap" => o.worldmap = Some(next(&mut i, "--worldmap")?),
            "--cx" => o.cx = Some(next(&mut i, "--cx")?.parse().map_err(|_| "bad --cx".to_string())?),
            "--cy" => o.cy = Some(next(&mut i, "--cy")?.parse().map_err(|_| "bad --cy".to_string())?),
            "--chunks-x" => o.chunks_x = next(&mut i, "--chunks-x")?.parse().map_err(|_| "bad --chunks-x".to_string())?,
            "--chunks-y" => o.chunks_y = next(&mut i, "--chunks-y")?.parse().map_err(|_| "bad --chunks-y".to_string())?,
            "--scale" => o.scale = next(&mut i, "--scale")?.parse().map_err(|_| "bad --scale".to_string())?,
            "--sheet-scale" => o.sheet_scale = next(&mut i, "--sheet-scale")?.parse().map_err(|_| "bad --sheet-scale".to_string())?,
            "--radius" => o.radius = next(&mut i, "--radius")?.parse().map_err(|_| "bad --radius".to_string())?,
            "--no-props" => o.no_props = true,
            "--spawn" => o.spawn = true,
            "--classic-ground" => o.classic_ground = true,
            "-h" | "--help" => {
                println!(
                    "usage: terrain_preview --seed <u64> (--out <png> [--spawn | --cx i32 --cy i32] [--chunks-x n --chunks-y n] [--scale n] [--no-props] [--classic-ground] | --sheet <png> [--sheet-scale n] [--radius n] [--no-props] [--classic-ground])"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
        i += 1;
    }
    Ok(o)
}

// ============================================================================
// Pixel canvas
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
            self.px[o + k] = ((c[k] as u32 * a + self.px[o + k] as u32 * (255 - a) + 127) / 255) as u8;
        }
        self.px[o + 3] = 255;
    }

    /// Copy opaque RGBA rows (tile pixels are fully opaque).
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

    /// Draw a sprite with its base line at `(base_x, base_y)`.
    fn draw_sprite(&mut self, art: &SpriteImage, base_x: i32, base_y: i32) {
        let top_x = base_x - art.width as i32 / 2;
        let top_y = base_y - (art.height as i32 - art.base_offset_y as i32);
        for y in 0..art.height as i32 {
            for x in 0..art.width as i32 {
                let o = ((y as u32 * art.width + x as u32) * 4) as usize;
                let c = [art.pixels[o], art.pixels[o + 1], art.pixels[o + 2], art.pixels[o + 3]];
                if c[3] != 0 {
                    self.blend(top_x + x, top_y + y, c);
                }
            }
        }
    }

    /// Draw a world-life sprite (`water_rocks`, `shore_stones`, `reeds`, `lotus`, `fish`,
    /// `critters`, `author` landmarks).
    fn draw_life(&mut self, l: &LifeSprite, base_x: i32, base_y: i32) {
        let top_x = base_x - l.width as i32 / 2;
        let top_y = base_y - (l.height as i32 - l.base_offset_y as i32);
        for y in 0..l.height as i32 {
            for x in 0..l.width as i32 {
                let o = ((y as u32 * l.width + x as u32) * 4) as usize;
                let c = [l.pixels[o], l.pixels[o + 1], l.pixels[o + 2], l.pixels[o + 3]];
                if c[3] != 0 {
                    self.blend(top_x + x, top_y + y, c);
                }
            }
        }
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

    fn save(&self, path: &str) -> Result<(), String> {
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
            }
        }
        let img = image::RgbaImage::from_raw(self.w as u32, self.h as u32, self.px.clone())
            .ok_or_else(|| "bad image buffer".to_string())?;
        img.save(path).map_err(|e| format!("saving {path}: {e}"))
    }
}

// ============================================================================
// Composition
// ============================================================================

#[derive(Default)]
struct Timing {
    chunks: Vec<f64>,
}

impl Timing {
    fn report(&self, label: &str) {
        if self.chunks.is_empty() {
            return;
        }
        let mut ms: Vec<f64> = self.chunks.clone();
        ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let total: f64 = ms.iter().sum();
        println!(
            "{label}: {} chunks, bake avg {:.2} ms/chunk, median {:.2} ms, max {:.2} ms, total {:.1} ms",
            ms.len(),
            total / ms.len() as f64,
            ms[ms.len() / 2],
            ms[ms.len() - 1],
            total
        );
    }
}

enum Drawable {
    Prop {
        x: i32,
        sy: i32,
        /// Implied view depth `world_y + ground_z` (the y-sort key).
        depth: f32,
        biome: Biome,
        kind: terrain_smooth::PropKind,
        variant: u8,
    },
    Life(LifeSprite),
    Player {
        x: i32,
        sy: i32,
        depth: f32,
    },
}

/// One composed 256×256 tile canvas (with world life: rocks, flora, fish, critters,
/// landmarks, and nature props).
fn draw_tile_with_props(
    terrain: &SmoothTerrain,
    tile: &terrain_smooth::BakedTile,
    with_props: bool,
) -> Canvas {
    let mut canvas = Canvas::new(TILE_PX as usize, TILE_PX as usize, [20, 24, 34, 255]);
    canvas.blit_opaque(&tile.pixels, TILE_PX as usize, TILE_PX as usize, 0, 0);
    if with_props {
        let ox = tile.tx * TILE_PX;
        let oy = tile.ty * TILE_PX;
        let life = collect_tile_life(terrain, tile.tx, tile.ty);
        // 1. Underwater fish + floating lotus lilies.
        for l in &life {
            if matches!(l.layer, LifeLayer::Underwater | LifeLayer::Floating) {
                canvas.draw_life(l, l.x - ox, l.sy - oy);
            }
        }
        // 2. Y-sorted Ground life (water rocks, shore stones, reeds, frogs, turtles, crabs,
        //    striders, authored objects) + Pixel Crawler nature props.
        enum Item<'a> {
            Life(&'a LifeSprite),
            Prop(&'a terrain_smooth::PropSpawn),
        }
        // Y-sort by implied view depth (`world_y + ground_z`), not the projected screen
        // row: on slopes the two differ and screen-row order draws the player under
        // things that are farther from the camera.
        let mut items: Vec<(f32, i32, Item)> = Vec::new();
        for l in &life {
            if l.layer == LifeLayer::Ground {
                items.push((l.sort_depth, l.x, Item::Life(l)));
            }
        }
        for p in &tile.props {
            let dx = p.x.round() as i32 - ox;
            let dy = p.screen_y.round() as i32 - oy;
            if dx >= -64 && dx <= TILE_PX + 64 && dy >= 8 && dy <= TILE_PX + 8 {
                items.push((p.y + (p.y - p.screen_y), p.x.round() as i32, Item::Prop(p)));
            }
        }
        items.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, _, item) in items {
            match item {
                Item::Life(l) => canvas.draw_life(l, l.x - ox, l.sy - oy),
                Item::Prop(p) => {
                    let art = prop_sprite(p.kind, p.variant, p.biome);
                    canvas.draw_sprite(&art, p.x.round() as i32 - ox, p.screen_y.round() as i32 - oy);
                }
            }
        }
        // 3. Airborne dragonflies.
        for l in &life {
            if l.layer == LifeLayer::Air {
                canvas.draw_life(l, l.x - ox, l.sy - oy);
            }
        }
    }
    canvas
}

fn run_region(terrain: &SmoothTerrain, o: &Opts) -> Result<(), String> {
    let out = o.out.clone().ok_or("--out missing")?;
    if o.chunks_x <= 0 || o.chunks_y <= 0 || o.chunks_x > 8 || o.chunks_y > 8 {
        return Err("--chunks-x/--chunks-y must be 1..=8".into());
    }
    if o.scale == 0 || o.scale > 8 {
        return Err("--scale must be 1..=8".into());
    }
    let mut spawn = None;
    let (tx0, ty0) = if o.spawn {
        let sp = terrain.find_spawn();
        let z = terrain.height_at(sp.x, sp.y);
        // Screen tile: columns are world x, rows are the projected screen y = y − z.
        let (stx, sty) = terrain_smooth::tile_of_point(sp.x, sp.y - z);
        println!(
            "spawn for seed {}: ({:.1}, {:.1}) px, z {:.1}, biome {}, screen tile ({}, {})",
            o.seed,
            sp.x,
            sp.y,
            z,
            terrain.biome_at(sp.x, sp.y).name(),
            stx,
            sty
        );
        spawn = Some(sp);
        (stx - o.chunks_x / 2, sty - o.chunks_y / 2)
    } else {
        (o.cx.unwrap_or(0), o.cy.unwrap_or(0))
    };
    println!(
        "seed {} region tiles ({}, {}) {}x{} scale {}x{}",
        o.seed,
        tx0,
        ty0,
        o.chunks_x,
        o.chunks_y,
        o.scale,
        if o.no_props { " (no props)" } else { "" }
    );
    let w = (o.chunks_x * TILE_PX) as usize;
    let h = (o.chunks_y * TILE_PX) as usize;
    let px0 = (tx0 * TILE_PX) as f32;
    let py0 = (ty0 * TILE_PX) as f32;
    let mut canvas = Canvas::new(w, h, [20, 24, 34, 255]);
    let mut timing = Timing::default();
    let mut drawables: Vec<Drawable> = Vec::new();

    for iy in 0..o.chunks_y {
        for ix in 0..o.chunks_x {
            let tx = tx0 + ix;
            let ty = ty0 + iy;
            let t = Instant::now();
            let tile = terrain.bake_tile(tx, ty);
            timing.chunks.push(t.elapsed().as_secs_f64() * 1000.0);
            canvas.blit_opaque(
                &tile.pixels,
                TILE_PX as usize,
                TILE_PX as usize,
                (ix * TILE_PX) as usize,
                (iy * TILE_PX) as usize,
            );
            if !o.no_props {
                for p in &tile.props {
                    drawables.push(Drawable::Prop {
                        x: p.x.round() as i32,
                        sy: p.screen_y.round() as i32,
                        depth: p.y + (p.y - p.screen_y),
                        biome: p.biome,
                        kind: p.kind,
                        variant: p.variant,
                    });
                }
                for l in collect_tile_life(terrain, tx, ty) {
                    drawables.push(Drawable::Life(l));
                }
            }
        }
    }
    if let Some(sp) = spawn {
        if !o.no_props {
            // Player drawn with the props; y-sorted by implied view depth.
            let z = terrain.height_at(sp.x, sp.y);
            let sy = (sp.y - z).round() as i32;
            drawables.push(Drawable::Player {
                x: sp.x.round() as i32,
                sy,
                depth: sp.y + z,
            });
        }
    }
    if !o.no_props {
        let rank = |d: &Drawable| -> (u8, f32, i32, u8) {
            match d {
                Drawable::Life(l) => match l.layer {
                    LifeLayer::Underwater => (0u8, l.sy as f32, l.x, 0u8),
                    LifeLayer::Floating => (1u8, l.sy as f32, l.x, 0u8),
                    LifeLayer::Ground => (2u8, l.sort_depth, l.x, 1u8),
                    LifeLayer::Air => (3u8, l.sy as f32, l.x, 0u8),
                },
                Drawable::Prop { x, depth, .. } => (2u8, *depth, *x, 2u8),
                Drawable::Player { x, depth, .. } => (2u8, *depth, *x, 0u8),
            }
        };
        drawables.sort_by(|a, b| {
            let (la, da, xa, pa) = rank(a);
            let (lb, db, xb, pb) = rank(b);
            la.cmp(&lb)
                .then(da.total_cmp(&db))
                .then(xa.cmp(&xb))
                .then(pa.cmp(&pb))
        });
        for d in &drawables {
            match d {
                Drawable::Prop {
                    x,
                    sy,
                    biome,
                    kind,
                    variant,
                    ..
                } => {
                    let dx = *x - px0 as i32;
                    let dy = *sy - py0 as i32;
                    if dx < -64 || dx > w as i32 + 64 || dy < 8 || dy > h as i32 + 8 {
                        continue;
                    }
                    let art = prop_sprite(*kind, *variant, *biome);
                    canvas.draw_sprite(&art, dx, dy);
                }
                Drawable::Life(l) => {
                    let dx = l.x - px0 as i32;
                    let dy = l.sy - py0 as i32;
                    if dx < -96 || dx > w as i32 + 96 || dy < -96 || dy > h as i32 + 96 {
                        continue;
                    }
                    canvas.draw_life(l, dx, dy);
                }
                Drawable::Player { x, sy, .. } => {
                    let dx = *x - px0 as i32;
                    let dy = *sy - py0 as i32;
                    let shadow = player_shadow();
                    canvas.draw_sprite(&shadow, dx, dy + 1);
                    let art = player_frame(Facing::Down, 0);
                    canvas.draw_sprite(&art, dx, dy);
                }
            }
        }
    }
    timing.report("bake_tile");
    let big = canvas.upscaled(o.scale);
    big.save(&out)?;
    println!("wrote {out} ({}x{})", big.w, big.h);
    Ok(())
}

fn run_sheet(terrain: &SmoothTerrain, o: &Opts) -> Result<(), String> {
    let out = o.sheet.clone().ok_or("--sheet missing")?;
    // The region-scale biomes can sit thousands of px apart; scan far enough by
    // default (cheap 1-probe-per-tile scan) and keep a small explicit --radius usable.
    let max_tiles = o.radius.max(30000);
    let sc = o.sheet_scale.clamp(1, 4);
    let cell = TILE_PX as usize * sc as usize;
    let gap = 6usize;
    let sheet_w = 3 * cell + 4 * gap;
    let sheet_h = 3 * cell + 4 * gap;
    let mut sheet = Canvas::new(sheet_w, sheet_h, [16, 18, 26, 255]);
    let near = (0, 0);
    println!(
        "biome sheet seed {} (search radius {} tiles, {}x scale, props {})",
        o.seed,
        max_tiles,
        sc,
        if o.no_props { "off" } else { "on" }
    );
    let t_all = Instant::now();
    let mut timing = Timing::default();
    for (i, biome) in Biome::ALL.into_iter().enumerate() {
        let t_find = Instant::now();
        let sample = terrain.find_biome_sample(biome, near, max_tiles);
        let find_ms = t_find.elapsed().as_secs_f64() * 1000.0;
        let (col, row) = (i % 3, i / 3);
        let dx = gap + col * (cell + gap);
        let dy = gap + row * (cell + gap);
        match sample {
            Some(s) => {
                let t = Instant::now();
                let tile = terrain.bake_tile(s.tile_x, s.tile_y);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                timing.chunks.push(ms);
                let one = draw_tile_with_props(terrain, &tile, !o.no_props);
                let big = one.upscaled(sc);
                sheet.blit_opaque(&big.px, big.w, big.h, dx, dy);
                println!(
                    "[{i}] {:16} tile ({:4},{:4})  bake {:.2} ms  biome_share {:.2}  cliffs {} ramps {}  reachable {}/{} tiers {} ramp_samples {} cliff_lips {}  landing ({:.0},{:.0})  find {:.0} ms ({} tiles)",
                    biome.name(),
                    s.tile_x,
                    s.tile_y,
                    ms,
                    s.biome_share,
                    s.cliffs,
                    s.ramps,
                    s.reachable,
                    (2 * terrain_smooth::SAMPLE_HALF + 1).pow(2),
                    s.tier_mask.count_ones(),
                    s.ramp_samples,
                    s.cliff_lips,
                    s.pos.x,
                    s.pos.y,
                    find_ms,
                    s.tiles_scanned
                );
            }
            None => {
                println!("[{i}] {:16} NOT FOUND within {} tiles of ({}, {})", biome.name(), max_tiles, near.0, near.1);
            }
        }
    }
    timing.report("sheet bake");
    println!("sheet total {:.0} ms", t_all.elapsed().as_secs_f64() * 1000.0);
    sheet.save(&out)?;
    println!("wrote {out} ({}x{})", sheet.w, sheet.h);
    Ok(())
}

fn find_tile_matching(
    _terrain: &SmoothTerrain,
    max_tiles: u32,
    mut pred: impl FnMut(i32, i32) -> f32,
) -> Option<(i32, i32, f32)> {
    let mut best: Option<(i32, i32, f32)> = None;
    let mut scanned = 0u32;
    let mut ring = 0i32;
    'outer: loop {
        let count = if ring == 0 { 1 } else { ring * 8 };
        for k in 0..count {
            if scanned >= max_tiles {
                break 'outer;
            }
            let (dx, dy) = if ring == 0 {
                (0, 0)
            } else {
                let side = k / (2 * ring);
                let off = k % (2 * ring);
                match side {
                    0 => (-ring + off, -ring),
                    1 => (ring, -ring + off),
                    2 => (ring - off, ring),
                    _ => (-ring, ring - off),
                }
            };
            scanned += 1;
            let score = pred(dx, dy);
            if score > 0.0 && best.is_none_or(|b| score > b.2) {
                best = Some((dx, dy, score));
                if score >= 100.0 {
                    break 'outer;
                }
            }
        }
        ring += 1;
        if ring > 90 {
            break;
        }
    }
    best
}

fn tile_stats(terrain: &SmoothTerrain, tx: i32, ty: i32) -> (usize, usize, usize, usize, usize, usize, usize, usize, [usize; 9]) {
    let x0 = (tx * TILE_PX) as f32;
    let y0 = (ty * TILE_PX) as f32;
    let mut flat = 0usize;
    let mut steep = 0usize;
    let mut sea = 0usize;
    let mut beach = 0usize;
    let mut river = 0usize;
    let mut waterfall = 0usize;
    let mut pool = 0usize;
    let mut high = 0usize;
    let mut bcount = [0usize; 9];
    for j in 0..8 {
        for i in 0..8 {
            let x = x0 + 16.0 + i as f32 * 32.0;
            let y = y0 + 16.0 + j as f32 * 32.0;
            let s = terrain.sample_at(x, y);
            let b = terrain.biome_at(x, y);
            bcount[b.index()] += 1;
            let sm = terrain_smooth::slope_mag_of(&s);
            let tier = terrain_smooth::tier_of_z(terrain_smooth::height_of(&s));
            if sm < 0.08 && tier == 0 && s.coast <= 0.0 && s.river >= 1.0 {
                flat += 1;
            }
            if sm > 1.8 {
                steep += 1;
            }
            if s.coast > 0.0 {
                sea += 1;
            } else if terrain_smooth::is_beach(&s) {
                beach += 1;
            }
            if s.river < 0.96 && s.coast <= 0.0 {
                river += 1;
                if (1..7).contains(&i) && (1..7).contains(&j) && s.river < 0.72 {
                    let s_south = terrain.sample_at(x, y + 10.0);
                    if terrain_smooth::height_of(&s) - terrain_smooth::height_of(&s_south) > 14.0 {
                        waterfall += 1;
                    }
                }
            }
            if terrain_smooth::is_pool_water(b, &s) {
                pool += 1;
            }
            if tier >= 3 {
                high += 1;
            }
        }
    }
    (flat, steep, sea, beach, river, waterfall, pool, high, bcount)
}

fn run_landforms(terrain: &SmoothTerrain, o: &Opts) -> Result<(), String> {
    let out = o.landforms.clone().ok_or("--landforms missing")?;
    let sc = o.sheet_scale.clamp(1, 4);
    let cell = TILE_PX as usize * sc as usize;
    let gap = 6usize;
    let mut sheet = Canvas::new(3 * cell + 4 * gap, 3 * cell + 4 * gap, [16, 18, 26, 255]);
    let radius = o.radius.max(3500);
    let specs: [(&str, Box<dyn Fn(usize, usize, usize, usize, usize, usize, usize, usize, &[usize; 9]) -> f32>); 9] = [
        ("Plains & Fields", Box::new(|flat, steep, sea, _, river, _, _, _, b| {
            let m = b[Biome::EmeraldMeadow.index()];
            if m >= 38 && steep == 0 && sea == 0 { flat as f32 + m as f32 + river.min(2) as f32 } else { 0.0 }
        })),
        ("Forest Glade", Box::new(|flat, steep, sea, _, _, _, _, _, b| {
            let f = b[Biome::AutumnWoodland.index()].max(b[Biome::BorealTaiga.index()]);
            if f >= 46 && steep <= 2 && sea == 0 { flat as f32 + f as f32 } else { 0.0 }
        })),
        ("Shrubland / Savanna", Box::new(|flat, steep, sea, _, _, _, _, _, b| {
            let s = b[Biome::SunlitSavanna.index()];
            if s >= 44 && steep <= 2 && sea == 0 { flat as f32 + s as f32 } else { 0.0 }
        })),
        ("Sandy Beach & Sea", Box::new(|_, _, sea, beach, _, _, _, _, _| {
            if sea >= 10 && beach >= 10 { (sea.min(30) + beach.min(30)) as f32 + 20.0 } else { 0.0 }
        })),
        ("Swamp & Bog Pools", Box::new(|flat, steep, _, _, _, _, pool, _, b| {
            let m = b[Biome::GloamfenMarsh.index()];
            if m >= 40 && pool >= 6 && steep == 0 { pool as f32 * 2.0 + flat as f32 + m as f32 } else { 0.0 }
        })),
        ("Desert Dunes & Oasis", Box::new(|flat, steep, _, _, _, _, pool, _, b| {
            let d = b[Biome::SunbakedDesert.index()];
            if d >= 44 && steep == 0 { d as f32 + flat as f32 + pool.min(10) as f32 * 4.0 } else { 0.0 }
        })),
        ("Plateau / Mesa", Box::new(|flat, steep, _, _, _, _, _, high, _| {
            if flat >= 16 && steep >= 3 && high <= 8 { flat as f32 + steep as f32 * 3.0 } else { 0.0 }
        })),
        ("Mountain Cliffs", Box::new(|_, steep, _, _, _, _, _, high, _| {
            if steep >= 6 && high >= 10 { high as f32 + steep as f32 * 2.0 } else { 0.0 }
        })),
        ("River & Waterfall", Box::new(|_, steep, _, _, river, wf, _, _, _| {
            if wf >= 1 { 120.0 + wf as f32 * 10.0 + river as f32 } else if river >= 6 && steep >= 4 { 40.0 + river as f32 + steep as f32 } else { 0.0 }
        })),
    ];

    println!("landform sheet seed {} (search {} tiles, {}x scale, props {})", o.seed, radius, sc, if o.no_props { "off" } else { "on" });
    for (idx, (label, scorer)) in specs.iter().enumerate() {
        let hit = find_tile_matching(terrain, radius, |tx, ty| {
            let (flat, steep, sea, beach, river, wf, pool, high, b) = tile_stats(terrain, tx, ty);
            scorer(flat, steep, sea, beach, river, wf, pool, high, &b)
        });
        let (col, row) = (idx % 3, idx / 3);
        let dx = gap + col * (cell + gap);
        let dy = gap + row * (cell + gap);
        match hit {
            Some((tx, ty, score)) => {
                let tile = terrain.bake_tile(tx, ty);
                let one = draw_tile_with_props(terrain, &tile, !o.no_props);
                let big = one.upscaled(sc);
                sheet.blit_opaque(&big.px, big.w, big.h, dx, dy);
                println!("[{idx}] {:22} tile ({:4},{:4}) score {:.1} props {}", label, tx, ty, score, tile.props.len());
            }
            None => println!("[{idx}] {:22} NOT FOUND", label),
        }
    }
    sheet.save(&out)?;
    println!("wrote {out} ({}x{})", sheet.w, sheet.h);
    Ok(())
}

fn main() {
    let o = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("terrain_preview: {e}");
            std::process::exit(2);
        }
    };
    if o.classic_ground {
        terrain_smooth::set_g1_ground_enabled(false);
    }
    let terrain = SmoothTerrain::new(o.seed);
    let mut ran = false;
    let mut result = Ok(());
    if o.out.is_some() {
        ran = true;
        result = run_region(&terrain, &o);
    }
    if result.is_ok() && o.sheet.is_some() {
        ran = true;
        result = run_sheet(&terrain, &o);
    }
    if result.is_ok() && o.landforms.is_some() {
        ran = true;
        result = run_landforms(&terrain, &o);
    }
    if result.is_ok() {
        if let Some(ref wm) = o.worldmap {
            ran = true;
            let sz = 512usize;
            let px = terrain.worldmap_pixels(sz);
            let canvas = Canvas { w: sz, h: sz, px };
            println!(
                "worldmap seed {}: ocean {} cells, lakes {} cells, rivers {} segments",
                o.seed, terrain.hydro.ocean_cells, terrain.hydro.lake_cells, terrain.hydro.river_seg_count
            );
            result = canvas.save(wm);
            if result.is_ok() {
                println!("wrote {wm} ({sz}x{sz})");
            }
        }
    }
    if !ran {
        eprintln!("terrain_preview: nothing to do (pass --out or --sheet; --help for usage)");
        std::process::exit(2);
    }
    if let Err(e) = result {
        eprintln!("terrain_preview: {e}");
        std::process::exit(1);
    }
}
