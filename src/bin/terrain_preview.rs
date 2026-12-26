//! Static terrain preview renderer — how the terrain art is reviewed without launching the
//! Bevy game (project rule: the user gives visual feedback after playing the real game).
//!
//! Examples:
//! ```text
//! cargo run --release --bin terrain_preview -- --seed 7 --out target/terrain_previews/seed_7.png \
//!     --chunks-x 3 --chunks-y 2 --scale 3 --cx -1 --cy -1
//! cargo run --release --bin terrain_preview -- --seed 7 --sheet target/terrain_previews/biome_sheet_7.png
//! cargo run --release --bin terrain_preview -- --player-sheet target/terrain_previews/player_sheet.png
//! cargo run --release --bin terrain_preview -- --props-sheet target/terrain_previews/props_sheet.png
//! ```
//!
//! `--out` composes a rectangle of chunks (plus props, y-sorted) into one PNG and prints
//! generate+paint timings. `--sheet` finds one sample chunk per biome (with cliffs/ramps
//! where possible) and composes a 3×3 sheet at 2× scale. Everything is deterministic from
//! the seed; no game binary is involved.

use pixel_water_sim::terrain::art::{Facing, SpriteImage, player_frame, player_shadow, prop_sprite};
use std::time::Instant;
use terrain_engine::{Biome, BiomeDef, PropKind, TerrainEngine, biome_def};

struct Opts {
    seed: u64,
    out: Option<String>,
    sheet: Option<String>,
    player_sheet: Option<String>,
    props_sheet: Option<String>,
    cx: i32,
    cy: i32,
    chunks_x: i32,
    chunks_y: i32,
    scale: u32,
    sheet_scale: u32,
    radius: i32,
    no_props: bool,
    spawn: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            seed: 7,
            out: None,
            sheet: None,
            player_sheet: None,
            props_sheet: None,
            cx: 0,
            cy: 0,
            chunks_x: 3,
            chunks_y: 2,
            scale: 3,
            sheet_scale: 2,
            radius: 400,
            no_props: false,
            spawn: false,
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
            "--player-sheet" => o.player_sheet = Some(next(&mut i, "--player-sheet")?),
            "--props-sheet" => o.props_sheet = Some(next(&mut i, "--props-sheet")?),
            "--cx" => o.cx = next(&mut i, "--cx")?.parse().map_err(|_| "bad --cx".to_string())?,
            "--cy" => o.cy = next(&mut i, "--cy")?.parse().map_err(|_| "bad --cy".to_string())?,
            "--chunks-x" => o.chunks_x = next(&mut i, "--chunks-x")?.parse().map_err(|_| "bad --chunks-x".to_string())?,
            "--chunks-y" => o.chunks_y = next(&mut i, "--chunks-y")?.parse().map_err(|_| "bad --chunks-y".to_string())?,
            "--scale" => o.scale = next(&mut i, "--scale")?.parse().map_err(|_| "bad --scale".to_string())?,
            "--sheet-scale" => o.sheet_scale = next(&mut i, "--sheet-scale")?.parse().map_err(|_| "bad --sheet-scale".to_string())?,
            "--radius" => o.radius = next(&mut i, "--radius")?.parse().map_err(|_| "bad --radius".to_string())?,
            "--no-props" => o.no_props = true,
            "--spawn" => o.spawn = true,
            "-h" | "--help" => {
                println!(
                    "usage: terrain_preview --seed <u64> (--out <png> [--cx i32 --cy i32 | --spawn] [--chunks-x n --chunks-y n] [--scale n] | --sheet <png> [--sheet-scale n] [--radius n] | --player-sheet <png> | --props-sheet <png>) [--no-props]"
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
// Pixel canvas + PNG output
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

    /// Draw a sprite with its base line at (base_x, base_y) in this canvas' pixel space.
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

    /// Nearest-neighbour integer upscale.
    fn upscaled(&self, scale: u32) -> Canvas {
        let s = scale.max(1) as usize;
        let mut out = Canvas { w: self.w * s, h: self.h * s, px: vec![0u8; self.w * s * self.h * s * 4] };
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

#[derive(Default)]
struct Timing {
    chunks: Vec<(i32, i32, f64)>,
}

impl Timing {
    fn report(&self, label: &str) {
        if self.chunks.is_empty() {
            return;
        }
        let mut ms: Vec<f64> = self.chunks.iter().map(|c| c.2).collect();
        ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let total: f64 = ms.iter().sum();
        println!(
            "{label}: {} chunks, generate+paint avg {:.2} ms/chunk, median {:.2} ms, max {:.2} ms, total {:.1} ms",
            ms.len(),
            total / ms.len() as f64,
            ms[ms.len() / 2],
            ms[ms.len() - 1],
            total
        );
    }
}

/// Build one chunk and return its texture (timed separately for the report).
fn build_timed(engine: &TerrainEngine, cx: i32, cy: i32) -> (terrain_engine::BuiltChunk, f64) {
    let t = Instant::now();
    let chunk = engine.build_chunk(cx, cy);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    (chunk, ms)
}

/// Compose `nx × ny` chunks starting at `(cx, cy)` (scale 1, no upscale) with y-sorted props.
fn compose_chunks(
    engine: &TerrainEngine,
    cx: i32,
    cy: i32,
    nx: i32,
    ny: i32,
    with_props: bool,
    timing: &mut Timing,
) -> Canvas {
    let w = (nx * 256) as usize;
    let h = (ny * 256) as usize;
    let mut canvas = Canvas::new(w, h, [20, 24, 34, 255]);
    let px0 = cx * 256;
    let py0 = cy * 256;
    let mut props = Vec::new();
    for iy in 0..ny {
        for ix in 0..nx {
            let (chunk, ms) = build_timed(engine, cx + ix, cy + iy);
            timing.chunks.push((cx + ix, cy + iy, ms));
            canvas.blit_opaque(&chunk.pixels, 256, 256, (ix * 256) as usize, (iy * 256) as usize);
            for p in &chunk.data.props {
                props.push(*p);
            }
        }
    }
    if with_props {
        props.sort_by_key(|p| (p.y_px, p.x_px));
        for p in props {
            let dx = p.x_px - px0;
            let dy = p.y_px - py0;
            if dx < -48 || dy < -64 || dx > w as i32 + 48 || dy > h as i32 + 8 {
                continue;
            }
            let biome = engine.biome_at_px(p.x_px as f32, p.y_px as f32);
            let def: &BiomeDef = biome_def(biome);
            let art = prop_sprite(p.kind, p.variant, def);
            canvas.draw_sprite(&art, dx, dy);
        }
    }
    canvas
}

// ============================================================================
// Modes
// ============================================================================

fn run_region(engine: &TerrainEngine, o: &Opts) -> Result<(), String> {
    let out = o.out.clone().ok_or("--out missing")?;
    if o.chunks_x <= 0 || o.chunks_y <= 0 || o.chunks_x > 8 || o.chunks_y > 8 {
        return Err("--chunks-x/--chunks-y must be 1..=8".into());
    }
    if o.scale == 0 || o.scale > 8 {
        return Err("--scale must be 1..=8".into());
    }
    // Optional: frame the region on the seed's spawn (the top-left chunk is chosen so
    // the spawn chunk sits in the middle column / lower-middle row of the region).
    let (cx, cy) = if o.spawn {
        let sp = engine.find_spawn();
        let scx = (sp.x / 256.0).floor() as i32;
        let scy = (sp.y / 256.0).floor() as i32;
        println!(
            "spawn for seed {}: ({}, {}) px in cell ({}, {}) chunk ({}, {}) biome {}",
            o.seed,
            sp.x as i32,
            sp.y as i32,
            terrain_engine::cell_x(sp.x),
            terrain_engine::cell_y(sp.y),
            scx,
            scy,
            engine.biome_at_px(sp.x, sp.y).name()
        );
        (scx - o.chunks_x / 2, scy - o.chunks_y / 2)
    } else {
        (o.cx, o.cy)
    };
    println!(
        "seed {} region chunks ({}, {}) {}x{} scale {}x",
        o.seed, cx, cy, o.chunks_x, o.chunks_y, o.scale
    );
    let mut timing = Timing::default();
    let base = compose_chunks(engine, cx, cy, o.chunks_x, o.chunks_y, !o.no_props, &mut timing);
    timing.report("build_chunk");
    // Split timing on the first chunk so generate vs paint cost is visible.
    let td = Instant::now();
    let data = engine.generate_chunk(cx, cy);
    let gen_ms = td.elapsed().as_secs_f64() * 1000.0;
    let tp = Instant::now();
    let px = engine.paint_chunk(&data);
    let paint_ms = tp.elapsed().as_secs_f64() * 1000.0;
    println!(
        "first chunk split: cells+props {:.2} ms, paint {:.2} ms ({} cells, {} props, {} bytes)",
        gen_ms,
        paint_ms,
        data.cells.len(),
        data.props.len(),
        px.len()
    );
    let big = base.upscaled(o.scale);
    big.save(&out)?;
    println!("wrote {out} ({}x{})", big.w, big.h);
    Ok(())
}

fn sheet_biome_order() -> [Biome; 9] {
    [
        Biome::EmeraldMeadow,
        Biome::AutumnWoodland,
        Biome::BorealTaiga,
        Biome::SnowyAlpine,
        Biome::GloamfenMarsh,
        Biome::SunlitSavanna,
        Biome::SunbakedDesert,
        Biome::Rainforest,
        Biome::HighlandRock,
    ]
}

fn run_sheet(engine: &TerrainEngine, o: &Opts) -> Result<(), String> {
    let out = o.sheet.clone().ok_or("--sheet missing")?;
    let sc = o.sheet_scale.clamp(1, 4);
    let cell = 256 * sc as usize;
    let gap = 6usize;
    let sheet_w = 3 * cell + 4 * gap;
    let sheet_h = 3 * cell + 4 * gap;
    let mut sheet = Canvas::new(sheet_w, sheet_h, [16, 18, 26, 255]);
    println!("biome sheet seed {} (sample radius {} chunks, {}x scale)", o.seed, o.radius, sc);
    let t_all = Instant::now();
    for (i, biome) in sheet_biome_order().into_iter().enumerate() {
        let t_find = Instant::now();
        let sample = engine.find_biome_sample(biome, (o.cx, o.cy), o.radius);
        let find_ms = t_find.elapsed().as_secs_f64() * 1000.0;
        let (col, row) = (i % 3, i / 3);
        let dx = gap + col * (cell + gap);
        let dy = gap + row * (cell + gap);
        match sample {
            Some(s) => {
                let t = Instant::now();
                let chunk = engine.build_chunk(s.chunk_x, s.chunk_y);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let mut one = Canvas::new(256, 256, [20, 24, 34, 255]);
                one.blit_opaque(&chunk.pixels, 256, 256, 0, 0);
                // Props of the sampled chunk, sorted by base y.
                let mut props = chunk.data.props.clone();
                props.sort_by_key(|p| (p.y_px, p.x_px));
                for p in props {
                    let dxp = p.x_px - s.chunk_x * 256;
                    let dyp = p.y_px - s.chunk_y * 256;
                    if dxp < -48 || dyp < -64 || dxp > 256 + 48 || dyp > 256 + 8 {
                        continue;
                    }
                    let def = biome_def(engine.biome_at_px(p.x_px as f32, p.y_px as f32));
                    let art = prop_sprite(p.kind, p.variant, def);
                    one.draw_sprite(&art, dxp, dyp);
                }
                let big = one.upscaled(sc);
                sheet.blit_opaque(&big.px, big.w, big.h, dx, dy);
                println!(
                    "[{i}] {:16} chunk ({:4},{:4})  build {:.2} ms  biome_cells {}  ramps {} faces {} max_depth {}  find {:.0} ms  sample_px ({}, {})",
                    biome.name(),
                    s.chunk_x,
                    s.chunk_y,
                    ms,
                    s.biome_cells,
                    s.ramps,
                    s.faces,
                    s.max_depth,
                    find_ms,
                    s.pos_px.x as i32,
                    s.pos_px.y as i32
                );
            }
            None => {
                println!("[{i}] {:16} NOT FOUND within {} chunks of ({}, {})", biome.name(), o.radius, o.cx, o.cy);
            }
        }
    }
    println!("sheet total {:.0} ms", t_all.elapsed().as_secs_f64() * 1000.0);
    sheet.save(&out)?;
    println!("wrote {out} ({}x{})", sheet.w, sheet.h);
    Ok(())
}

fn run_player_sheet(o: &Opts) -> Result<(), String> {
    let out = o.player_sheet.clone().ok_or("--player-sheet missing")?;
    let sc = 6usize;
    let cw = 24usize * sc;
    let ch = 32usize * sc;
    let gap = 6usize;
    let w = 4 * cw + 5 * gap;
    let h = 2 * ch + 3 * gap;
    let mut sheet = Canvas::new(w, h, [58, 92, 72, 255]);
    let shadow = player_shadow();
    for (fi, facing) in Facing::ALL.iter().enumerate() {
        for frame in 0..2usize {
            let art = player_frame(*facing, frame as u8);
            // Tile at scale 1, then upscale.
            let mut tile = Canvas::new(24, 32, [86, 128, 88, 255]);
            // ground shadow (14×5) under the feet: centre (12, 28)
            for y in 0..shadow.height as i32 {
                for x in 0..shadow.width as i32 {
                    let o2 = ((y as u32 * shadow.width + x as u32) * 4) as usize;
                    let c = [shadow.pixels[o2], shadow.pixels[o2 + 1], shadow.pixels[o2 + 2], shadow.pixels[o2 + 3]];
                    if c[3] != 0 {
                        tile.blend(12 - 7 + x, 28 - 2 + y, c);
                    }
                }
            }
            // sprite anchored bottom-centre at (12, 30)
            tile.draw_sprite(&art, 12, 30);
            let big = tile.upscaled(sc as u32);
            sheet.blit_opaque(&big.px, big.w, big.h, gap + fi * (cw + gap), gap + frame * (ch + gap));
        }
    }
    sheet.save(&out)?;
    println!("wrote {out} ({}x{}) — columns: down, up, left, right; rows: idle frame, walk frame", sheet.w, sheet.h);
    Ok(())
}

fn run_props_sheet(o: &Opts) -> Result<(), String> {
    let out = o.props_sheet.clone().ok_or("--props-sheet missing")?;
    let palette_biome: fn(PropKind) -> Biome = |k| match k {
        PropKind::Oak | PropKind::Bush | PropKind::FlowerClump => Biome::EmeraldMeadow,
        PropKind::AutumnOak => Biome::AutumnWoodland,
        PropKind::Pine => Biome::BorealTaiga,
        PropKind::SnowPine => Biome::SnowyAlpine,
        PropKind::Acacia | PropKind::GrassTuft => Biome::SunlitSavanna,
        PropKind::JungleTree => Biome::Rainforest,
        PropKind::DeadTree | PropKind::Reeds | PropKind::Glowcap => Biome::GloamfenMarsh,
        PropKind::Cactus => Biome::SunbakedDesert,
        PropKind::Rock => Biome::HighlandRock,
    };
    let sc = 4usize;
    let cw = 46usize;
    let ch = 60usize;
    let gap = 4usize;
    let cols = 7usize;
    let rows = 7usize;
    let w = cols * (cw * sc + gap) + gap;
    let h = rows * (ch * sc + gap) + gap;
    let mut sheet = Canvas::new(w, h, [70, 96, 78, 255]);
    let mut cell = 0usize;
    for kind in PropKind::ALL {
        for v in 0..kind.variant_count() {
            let col = cell % cols;
            let row = cell / cols;
            cell += 1;
            if row >= rows {
                break;
            }
            let def = biome_def(palette_biome(kind));
            let art = prop_sprite(kind, v, def);
            let mut tile = Canvas::new(cw, ch, [86, 128, 88, 255]);
            tile.draw_sprite(&art, (cw / 2) as i32, (ch - 4) as i32);
            let big = tile.upscaled(sc as u32);
            sheet.blit_opaque(&big.px, big.w, big.h, gap + col * (cw * sc + gap), gap + row * (ch * sc + gap));
        }
    }
    sheet.save(&out)?;
    println!("wrote {out} ({}x{}) — prop kinds in PropKind::ALL order, variants left→right", sheet.w, sheet.h);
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
    let engine = TerrainEngine::new(o.seed);
    let mut ran = false;
    let mut result = Ok(());
    if o.out.is_some() {
        ran = true;
        result = run_region(&engine, &o);
    }
    if result.is_ok() && o.sheet.is_some() {
        ran = true;
        result = run_sheet(&engine, &o);
    }
    if result.is_ok() && o.player_sheet.is_some() {
        ran = true;
        result = run_player_sheet(&o);
    }
    if result.is_ok() && o.props_sheet.is_some() {
        ran = true;
        result = run_props_sheet(&o);
    }
    if !ran {
        eprintln!("terrain_preview: nothing to do (pass --out, --sheet, --player-sheet or --props-sheet; --help for usage)");
        std::process::exit(2);
    }
    if let Err(e) = result {
        eprintln!("terrain_preview: {e}");
        std::process::exit(1);
    }
}
