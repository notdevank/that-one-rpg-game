//! Static sand-physics previews, rendered without opening the Bevy window (project rule:
//! the user gives visual feedback after playing the real game).
//!
//! Writes into `target/sand_previews/`:
//! * `sand_dunes_seeds.png`   — 2×2 seed sheet of the procedural dune field (2× scale)
//! * `sand_showcase.png`      — one world with a walk trail, footprints and wind grains
//! * `sand_footprints.png`    — one close-up footprint aging 0 s → 10 s (4× scale)
//! * `sand_wind_frames.png`   — three wind-grain frames 0.2 s apart (3× scale)
//! * `sand_in_world.png`      — real desert chunks + live overlay + props + explorer
//!
//! Usage: `cargo run --release --bin sand_preview -- [--seed 7] [--out-dir <dir>]`

use pixel_water_sim::terrain::art::{Facing, SpriteImage, player_frame, prop_sprite};
use terrain_engine::{
    AMBIENT_GRAIN_TARGET, Biome, CHUNK_PX, SandParticles, SandSim, TerrainEngine, biome_def,
    render_sand_overlay,
};

struct Opts {
    seed: u64,
    out_dir: String,
}

fn parse_args() -> Result<Opts, String> {
    let mut o = Opts { seed: 7, out_dir: "target/sand_previews".into() };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--seed" => {
                i += 1;
                o.seed = args.get(i).ok_or("missing --seed value")?.parse().map_err(|_| "bad --seed")?;
            }
            "--out-dir" => {
                i += 1;
                o.out_dir = args.get(i).ok_or("missing --out-dir value")?.clone();
            }
            "-h" | "--help" => {
                println!("usage: sand_preview [--seed <u64>] [--out-dir <dir>]");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
        i += 1;
    }
    Ok(o)
}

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

    fn blend(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let a = c[3] as u32;
        if a == 0 {
            return;
        }
        let o = (y as usize * self.w + x as usize) * 4;
        if a == 255 {
            self.px[o..o + 4].copy_from_slice(&c);
            return;
        }
        for k in 0..3 {
            self.px[o + k] = ((c[k] as u32 * a + self.px[o + k] as u32 * (255 - a) + 127) / 255) as u8;
        }
        self.px[o + 3] = 255;
    }

    fn blit_opaque(&mut self, src: &[u8], sw: usize, sh: usize, dx: i32, dy: i32) {
        for y in 0..sh as i32 {
            let ty = dy + y;
            if ty < 0 || ty >= self.h as i32 {
                continue;
            }
            let sx0 = (-dx).max(0);
            let sx1 = (self.w as i32 - dx).min(sw as i32);
            if sx1 <= sx0 {
                continue;
            }
            let n = (sx1 - sx0) as usize * 4;
            let src_start = (y as usize * sw + sx0 as usize) * 4;
            let dst_start = (ty as usize * self.w + (dx + sx0) as usize) * 4;
            self.px[dst_start..dst_start + n].copy_from_slice(&src[src_start..src_start + n]);
        }
    }

    fn blit_rgba(&mut self, src: &[u8], sw: usize, sh: usize, dx: i32, dy: i32) {
        for y in 0..sh {
            for x in 0..sw {
                let o = (y * sw + x) * 4;
                let c = [src[o], src[o + 1], src[o + 2], src[o + 3]];
                if c[3] != 0 {
                    self.blend(dx + x as i32, dy + y as i32, c);
                }
            }
        }
    }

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

    fn cropped(&self, x: usize, y: usize, w: usize, h: usize) -> Canvas {
        let mut out = Canvas::new(w, h, [0, 0, 0, 255]);
        for row in 0..h {
            if y + row >= self.h {
                break;
            }
            let src = ((y + row) * self.w + x) * 4;
            let dst = row * w * 4;
            let n = w.min(self.w.saturating_sub(x)) * 4;
            if n > 0 {
                out.px[dst..dst + n].copy_from_slice(&self.px[src..src + n]);
            }
        }
        out
    }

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

const PANEL_W: i32 = 480;
const PANEL_H: i32 = 272;
const VIEW_H: usize = 270;

/// Pure all-sand sandbox with a prewarmed wind-grain population.
fn sandbox(seed: u64, warm_secs: f32) -> (SandSim, SandParticles) {
    let field = terrain_engine::DuneField::new(seed);
    let mut sim = SandSim::new(field, 0, 0, PANEL_W, PANEL_H);
    sim.set_all_sand();
    let mut particles = SandParticles::new(seed);
    let bounds = [0.0, 0.0, PANEL_W as f32, PANEL_H as f32];
    particles.populate(&sim, bounds, AMBIENT_GRAIN_TARGET);
    let ticks = (warm_secs * 15.0).round() as usize;
    for _ in 0..ticks {
        sim.tick(1.0 / 15.0);
        particles.step(1.0 / 15.0, &sim, bounds, AMBIENT_GRAIN_TARGET, sim.time());
    }
    (sim, particles)
}

fn stamp_trail(sim: &mut SandSim, particles: &mut SandParticles, base_x: f32, base_y: f32) -> (f32, f32) {
    let bounds = [sim.origin().0 as f32, sim.origin().1 as f32, (sim.origin().0 + sim.size().0) as f32, (sim.origin().1 + sim.size().1) as f32];
    let n = 34;
    let mut last = (base_x, base_y);
    for i in 0..n {
        let t = i as f32;
        let x = base_x + t * 11.2;
        let y = base_y + (t * 0.36).sin() * 42.0 + t * 0.55;
        let nx = base_x + (t + 0.2) * 11.2;
        let ny = base_y + ((t + 0.2) * 0.36).sin() * 42.0 + (t + 0.2) * 0.55;
        let dir = (nx - x, ny - y);
        let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt().max(1e-3);
        let (dx, dy) = (dir.0 / len, dir.1 / len);
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let fx = x - dy * side * 2.8;
        let fy = y + dx * side * 2.8;
        let h = sim.height_at_world(fx, fy);
        if sim.stamp_footprint(fx, fy, dx, dy, side, 1.05).is_some() {
            particles.kick_footprint(fx, fy, dx, dy, side, 1.05, h);
        }
        last = (x, y);
        for _ in 0..2 {
            sim.tick(1.0 / 15.0);
            particles.step(1.0 / 15.0, sim, bounds, AMBIENT_GRAIN_TARGET, sim.time());
        }
    }
    for _ in 0..18 {
        sim.tick(1.0 / 15.0);
        particles.step(1.0 / 15.0, sim, bounds, AMBIENT_GRAIN_TARGET, sim.time());
    }
    last
}

fn write_dune_sheet(o: &Opts) -> Result<(), String> {
    let seeds = [o.seed, 42, 1337, 2025];
    let gap = 8usize;
    let up = 2u32;
    let pw = PANEL_W as usize * up as usize;
    let ph = VIEW_H * up as usize;
    let mut sheet = Canvas::new(pw * 2 + gap * 3, ph * 2 + gap * 3, [24, 20, 22, 255]);
    for (i, seed) in seeds.iter().enumerate() {
        let field = terrain_engine::DuneField::new(*seed);
        let mut sim = SandSim::new(field, 0, 0, PANEL_W, PANEL_H);
        sim.set_all_sand();
        let rgba = render_sand_overlay(&sim, None);
        let mut panel = Canvas::new(PANEL_W as usize, PANEL_H as usize, [0, 0, 0, 255]);
        panel.blit_rgba(&rgba, PANEL_W as usize, PANEL_H as usize, 0, 0);
        let panel = panel.cropped(0, 0, PANEL_W as usize, VIEW_H).upscaled(up);
        let col = i % 2;
        let row = i / 2;
        sheet.blit_opaque(&panel.px, pw, ph, (gap + col * (pw + gap)) as i32, (gap + row * (ph + gap)) as i32);
    }
    let path = format!("{}/sand_dunes_seeds.png", o.out_dir);
    sheet.save(&path)?;
    println!("wrote {path} ({}x{}) — seeds {:?}, 2x", sheet.w, sheet.h, seeds);
    Ok(())
}

fn write_showcase(o: &Opts) -> Result<(), String> {
    let (mut sim, mut particles) = sandbox(o.seed, 2.0);
    let end = stamp_trail(&mut sim, &mut particles, 34.0, 156.0);
    let rgba = render_sand_overlay(&sim, Some(&particles));
    let mut panel = Canvas::new(PANEL_W as usize, PANEL_H as usize, [0, 0, 0, 255]);
    panel.blit_rgba(&rgba, PANEL_W as usize, PANEL_H as usize, 0, 0);
    let player = player_frame(Facing::Right, 0);
    panel.draw_sprite(&player, (end.0 + 12.0) as i32, end.1 as i32);
    let panel = panel.cropped(0, 0, PANEL_W as usize, VIEW_H).upscaled(3);
    let path = format!("{}/sand_showcase.png", o.out_dir);
    panel.save(&path)?;
    println!(
        "wrote {path} ({}x{}) — {} footprints live, {} grains ({} wind / {} kicks), 3x",
        panel.w, panel.h, sim.footprint_count(), particles.len(),
        particles.ambient_count(), particles.kick_count()
    );
    Ok(())
}

fn write_footprints(o: &Opts) -> Result<(), String> {
    let stages = [0.0f32, 2.0, 5.0, 10.0];
    let tile_w = 120usize;
    let tile_h = 90usize;
    let scale = 4u32;
    let gap = 6usize;
    let mut sheet = Canvas::new(
        tile_w * scale as usize * stages.len() + gap * (stages.len() + 1),
        tile_h * scale as usize + gap * 2,
        [24, 20, 22, 255],
    );
    for (i, &secs) in stages.iter().enumerate() {
        let field = terrain_engine::DuneField::new(o.seed);
        let mut sim = SandSim::new(field, 0, 0, 160, 96);
        sim.set_all_sand();
        let cx = 80.0f32;
        let cy = 48.0f32;
        let h = sim.height_at_world(cx, cy);
        let stamp = sim.stamp_footprint(cx, cy, 1.0, 0.18, 1.0, 1.05).ok_or("footprint did not stamp")?;
        let _ = h;
        for _ in 0..(secs * 15.0).round() as usize {
            sim.tick(1.0 / 15.0);
        }
        let rgba = render_sand_overlay(&sim, None);
        let mut full = Canvas::new(160, 96, [0, 0, 0, 255]);
        full.blit_rgba(&rgba, 160, 96, 0, 0);
        let tile = full.cropped(20, 3, tile_w, tile_h).upscaled(scale);
        sheet.blit_opaque(&tile.px, tile.w, tile.h, (gap + i * (tile_w * scale as usize + gap)) as i32, gap as i32);
        let center_depth = sim.base_at(80, 48) - sim.height_at(80, 48);
        println!(
            "footprint @ {secs:>4.1}s: center carve {:.2} px, compact {:.2}, stamp removed {:.1}, rim {:.1}, cells {}",
            center_depth, sim.compact_at(80, 48), stamp.removed, stamp.rim, stamp.cells
        );
    }
    let path = format!("{}/sand_footprints.png", o.out_dir);
    sheet.save(&path)?;
    println!("wrote {path} ({}x{}) — stages 0 / 2 / 5 / 10 s, 4x", sheet.w, sheet.h);
    Ok(())
}

fn write_wind_frames(o: &Opts) -> Result<(), String> {
    let field = terrain_engine::DuneField::new(o.seed);
    let mut sim = SandSim::new(field, 0, 0, 240, 152);
    sim.set_all_sand();
    let bounds = [0.0, 0.0, 240.0, 152.0];
    let mut particles = SandParticles::new(o.seed);
    particles.populate(&sim, bounds, 70);
    for _ in 0..20 {
        sim.tick(1.0 / 15.0);
        particles.step(1.0 / 15.0, &sim, bounds, 70, sim.time());
    }
    let frames = 3usize;
    let gap = 6usize;
    let scale = 3u32;
    let mut sheet = Canvas::new(
        240 * scale as usize * frames + gap * (frames + 1),
        135 * scale as usize + gap * 2,
        [24, 20, 22, 255],
    );
    for f in 0..frames {
        let rgba = render_sand_overlay(&sim, Some(&particles));
        let mut full = Canvas::new(240, 152, [0, 0, 0, 255]);
        full.blit_rgba(&rgba, 240, 152, 0, 0);
        let tile = full.cropped(0, 0, 240, 135).upscaled(scale);
        sheet.blit_opaque(&tile.px, tile.w, tile.h, (gap + f * (240 * scale as usize + gap)) as i32, gap as i32);
        for _ in 0..3 {
            sim.tick(1.0 / 15.0);
            particles.step(1.0 / 15.0, &sim, bounds, 70, sim.time());
        }
    }
    let path = format!("{}/sand_wind_frames.png", o.out_dir);
    sheet.save(&path)?;
    println!("wrote {path} ({}x{}) — 3 frames 0.2 s apart, 3x; wind {:?}", sheet.w, sheet.h, sim.field().wind());
    Ok(())
}

fn draw_props(panel: &mut Canvas, engine: &TerrainEngine, data: &[terrain_engine::ChunkData], ox: i32, oy: i32) {
    let mut props: Vec<(i32, i32, SpriteImage)> = Vec::new();
    for chunk in data {
        for p in &chunk.props {
            if p.x_px < ox || p.y_px < oy || p.x_px >= ox + panel.w as i32 || p.y_px >= oy + panel.h as i32 + 40 {
                continue;
            }
            let biome = engine.biome_at_px(p.x_px as f32, p.y_px as f32);
            let art = prop_sprite(p.kind, p.variant, biome_def(biome));
            props.push((p.x_px - ox, p.y_px - oy, art));
        }
    }
    props.sort_by_key(|(_, y, _)| *y);
    for (x, y, art) in props {
        panel.draw_sprite(&art, x, y);
    }
}

fn write_in_world(o: &Opts) -> Result<(), String> {
    let engine = TerrainEngine::new(o.seed);
    let sample = engine
        .find_biome_sample(Biome::SunbakedDesert, (0, 0), 400)
        .ok_or("no desert sample")?;
    let ox = sample.chunk_x * CHUNK_PX - 112;
    let oy = sample.chunk_y * CHUNK_PX - 128;
    let mut panel = Canvas::new(PANEL_W as usize, PANEL_H as usize, [26, 22, 24, 255]);
    let cx0 = ox.div_euclid(CHUNK_PX);
    let cx1 = (ox + PANEL_W - 1).div_euclid(CHUNK_PX);
    let cy0 = oy.div_euclid(CHUNK_PX);
    let cy1 = (oy + PANEL_H - 1).div_euclid(CHUNK_PX);
    let mut built = Vec::new();
    for cy in cy0..=cy1 {
        for cx in cx0..=cx1 {
            let chunk = engine.build_chunk(cx, cy);
            panel.blit_opaque(&chunk.pixels, CHUNK_PX as usize, CHUNK_PX as usize, cx * CHUNK_PX - ox, cy * CHUNK_PX - oy);
            built.push(chunk.data);
        }
    }
    let mut sim = SandSim::for_engine(&engine, ox, oy, PANEL_W, PANEL_H);
    let mut particles = SandParticles::new(o.seed);
    let bounds = [ox as f32, oy as f32, (ox + PANEL_W) as f32, (oy + PANEL_H) as f32];
    if sim.has_sand() {
        particles.populate(&sim, bounds, AMBIENT_GRAIN_TARGET);
        for _ in 0..30 {
            sim.tick(1.0 / 15.0);
            particles.step(1.0 / 15.0, &sim, bounds, AMBIENT_GRAIN_TARGET, sim.time());
        }
        let base_x = ox as f32 + 120.0;
        let base_y = oy as f32 + 150.0;
        let mut end = (base_x, base_y);
        for i in 0..24 {
            let t = i as f32;
            let x = base_x + t * 10.5;
            let y = base_y + (t * 0.33).sin() * 30.0 + t * 0.4;
            let nx = base_x + (t + 0.2) * 10.5;
            let ny = base_y + ((t + 0.2) * 0.33).sin() * 30.0 + (t + 0.2) * 0.4;
            let len = ((nx - x).powi(2) + (ny - y).powi(2)).sqrt();
            let (dx, dy) = ((nx - x) / len, (ny - y) / len);
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let fx = x - dy * side * 2.8;
            let fy = y + dx * side * 2.8;
            let h = sim.height_at_world(fx, fy);
            if sim.stamp_footprint(fx, fy, dx, dy, side, 1.05).is_some() {
                particles.kick_footprint(fx, fy, dx, dy, side, 1.05, h);
            }
            end = (x, y);
            for _ in 0..2 {
                sim.tick(1.0 / 15.0);
                particles.step(1.0 / 15.0, &sim, bounds, AMBIENT_GRAIN_TARGET, sim.time());
            }
        }
        for _ in 0..20 {
            sim.tick(1.0 / 15.0);
            particles.step(1.0 / 15.0, &sim, bounds, AMBIENT_GRAIN_TARGET, sim.time());
        }
        let rgba = render_sand_overlay(&sim, Some(&particles));
        panel.blit_rgba(&rgba, PANEL_W as usize, PANEL_H as usize, 0, 0);
        draw_props(&mut panel, &engine, &built, ox, oy);
        let player = player_frame(Facing::Right, 0);
        panel.draw_sprite(&player, (end.0 - ox as f32 + 10.0) as i32, (end.1 - oy as f32) as i32);
        println!(
            "in-world seed {}: desert sample chunk ({}, {}), {} sand px, {} footprints, {} grains",
            o.seed, sample.chunk_x, sample.chunk_y, sim.sand_pixels(), sim.footprint_count(), particles.len()
        );
    } else {
        draw_props(&mut panel, &engine, &built, ox, oy);
        println!("in-world seed {}: no sand in window", o.seed);
    }
    let panel = panel.cropped(0, 0, PANEL_W as usize, VIEW_H).upscaled(2);
    let path = format!("{}/sand_in_world.png", o.out_dir);
    panel.save(&path)?;
    println!("wrote {path} ({}x{}) — real chunks + overlay + props, 2x", panel.w, panel.h);
    Ok(())
}

fn main() {
    let o = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("sand_preview: {e}");
            std::process::exit(2);
        }
    };
    let mut result = Ok(());
    if result.is_ok() {
        result = write_dune_sheet(&o);
    }
    if result.is_ok() {
        result = write_showcase(&o);
    }
    if result.is_ok() {
        result = write_footprints(&o);
    }
    if result.is_ok() {
        result = write_wind_frames(&o);
    }
    if result.is_ok() {
        result = write_in_world(&o);
    }
    if let Err(e) = result {
        eprintln!("sand_preview: {e}");
        std::process::exit(1);
    }
}
