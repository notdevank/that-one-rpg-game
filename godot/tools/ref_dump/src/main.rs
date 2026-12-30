//! Reference/parity golden dumper.
//!
//! Reads the Bevy game's `WaterSim` (pixel_water_sim crate, untouched) and writes
//! deterministic golden data under `godot/tests/golden/`:
//!
//! * six scenes: initial `scene` (terrain_rgba), `meta`, `flow`, `world`, `sim` raw RGBA,
//!   PNG previews, plus `flow` + `sim` after 60 and 180 fixed ticks (1 s / 3 s at 60 Hz).
//! * player art: every `player_art::frame(anim, dir, frame)` + `shadow_frame(0..=2)`.
//!
//! Everything here uses only public API of `pixel_water_sim` plus a faithful copy of
//! Bevy's fixed-update chain (`emit_ambient_and_waterfall_ripples` + `step_water_physics`,
//! both private in `src/water.rs`) built from public methods/fields. No wall-clock, no
//! threads, fixed dt = 1/60, no custom seeds (the constructor default `flora_seed`).
//!
//! Usage:
//!   cargo run --release -- [all|scenes|player] [--out DIR]

use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::Handle;
use image::RgbaImage;
use sha2::{Digest, Sha256};

use ref_dump::player_art::{self, Dir8, PlayerAnim, PLAYER_H, PLAYER_W, shadow_frame};
use ref_dump::water::{
    self, WaterConfig, WaterPixelMaterial, WaterSceneKind, WaterSim,
    AMBIENT_DROP_RADIUS, AMBIENT_DROP_STRENGTH, BEACH_SURF_BOULDERS, OCEAN_SWELL_AMPLITUDE,
    POND_CX, POND_CY, POND_RX, POND_RY, RIVER_STREAM_BOULDERS, SIM_FIXED_HZ, SIM_HEIGHT,
    SIM_SUBSTEPS, SIM_WIDTH, SWAMP_CX, SWAMP_CY, SWAMP_RX, SWAMP_RY, VIEW_HEIGHT, VIEW_WIDTH,
    WATERFALL_BOT_Y, WATERFALL_HALF_W, WATERFALL_X, beach_boulder_smash_u, river_center_y,
};
use ref_dump::terrain::art::SpriteImage;

const SCENES: [(WaterSceneKind, &str); 6] = [
    (WaterSceneKind::Cenote, "cenote"),
    (WaterSceneKind::River, "river"),
    (WaterSceneKind::Beach, "beach"),
    (WaterSceneKind::Pond, "pond"),
    (WaterSceneKind::Swamp, "swamp"),
    (WaterSceneKind::Ocean, "ocean"),
];

const TICK_MARKS: [usize; 2] = [60, 180];

// ---------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let out = h.finalize();
    let mut s = String::with_capacity(64);
    for b in out {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// One written RGBA file (raw or PNG) with its hash/size/dimensions.
struct Entry {
    path: String,
    w: u32,
    h: u32,
    bytes: usize,
    sha256: String,
}

fn write_rgba(root: &Path, rel: &str, w: u32, h: u32, data: &[u8]) -> Entry {
    assert_eq!(
        data.len(),
        (w * h * 4) as usize,
        "RGBA buffer size mismatch for {rel}"
    );
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, data).unwrap();
    Entry {
        path: rel.to_string(),
        w,
        h,
        bytes: data.len(),
        sha256: sha256_hex(data),
    }
}

fn write_png(root: &Path, rel: &str, w: u32, h: u32, data: &[u8]) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let img = RgbaImage::from_raw(w, h, data.to_vec())
        .unwrap_or_else(|| panic!("RGBA buffer size mismatch for PNG {rel}"));
    img.save(&path).unwrap();
}

fn entry_json(e: &Entry, png: Option<&str>) -> String {
    let mut s = format!(
        "{{\"path\":\"{}\",\"w\":{},\"h\":{},\"bytes\":{},\"sha256\":\"{}\"",
        escape(&e.path),
        e.w,
        e.h,
        e.bytes,
        e.sha256
    );
    if let Some(p) = png {
        s.push_str(&format!(",\"png\":\"{}\"", escape(p)));
    }
    s.push('}');
    s
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// WaterSim: setup + fixed-update chain (mirrors src/water.rs)
// ---------------------------------------------------------------------------

fn new_sim(scene: WaterSceneKind) -> WaterSim {
    WaterSim::new_with_scene(
        scene,
        VIEW_WIDTH,
        VIEW_HEIGHT,
        SIM_WIDTH,
        SIM_HEIGHT,
        Handle::<bevy::prelude::Image>::default(),
        Handle::<bevy::prelude::Image>::default(),
        Handle::<bevy::prelude::Image>::default(),
        Handle::<bevy::prelude::Image>::default(),
        Handle::<WaterPixelMaterial>::default(),
    )
}

/// Copy of the per-scene initial disturbances applied by `setup_water_scene`
/// (`src/water.rs` ~10460-10500) after `WaterSim::new_with_scene`.
fn apply_initial_disturbances(sim: &mut WaterSim) {
    match sim.scene_kind {
        WaterSceneKind::Cenote => {
            sim.inject_disturbance_view(WATERFALL_X, WATERFALL_BOT_Y + 10.0, 4.4, -2.0);
            sim.inject_disturbance_view(256.0, 158.0, 3.8, -1.6);
        }
        WaterSceneKind::River => {
            for &(bx, by, brx, _) in &RIVER_STREAM_BOULDERS {
                sim.inject_disturbance_view(bx - brx - 2.0, by, 3.2, -1.2);
            }
        }
        WaterSceneKind::Beach => {
            for &(bx, by, _, bry) in &BEACH_SURF_BOULDERS {
                sim.inject_disturbance_view(bx, by + bry + 2.5, 4.2, -1.5);
            }
            sim.inject_disturbance_view(200.0, 188.0, 7.0, -1.2);
        }
        WaterSceneKind::Pond => {
            sim.inject_disturbance_view(POND_CX - 26.0, POND_CY + 6.0, 4.6, -1.35);
            sim.inject_disturbance_view(POND_CX + 34.0, POND_CY - 8.0, 3.6, -1.0);
        }
        WaterSceneKind::Swamp => {
            sim.inject_disturbance_view(SWAMP_CX - 42.0, SWAMP_CY + 8.0, 4.2, -1.05);
            sim.inject_disturbance_view(SWAMP_CX + 58.0, SWAMP_CY - 4.0, 3.8, -0.95);
        }
        WaterSceneKind::Ocean => {
            sim.ocean_swell_timer = 0.2;
            sim.ocean_swell_seq = 0;
            sim.inject_ocean_swell(44.0, 40.0, OCEAN_SWELL_AMPLITUDE, 1);
            sim.inject_ocean_swell(118.0, 46.0, OCEAN_SWELL_AMPLITUDE * 0.8, 2);
        }
    }
}

/// Faithful copy of `emit_ambient_and_waterfall_ripples` (`src/water.rs` ~10507-10696).
/// `particle_q` was only used to push rock-smash render events; it does not alter the sim.
fn emit_ambient_and_scene_ripples(sim: &mut WaterSim, cfg: &WaterConfig, dt: f32) {
    sim.elapsed += dt;

    match sim.scene_kind {
        WaterSceneKind::Cenote => {
            sim.waterfall_timer -= dt;
            if sim.waterfall_timer <= 0.0 {
                sim.waterfall_timer = 0.105;
                let a = sim.next_rand_f32();
                let b = sim.next_rand_f32();
                let rx = WATERFALL_X + (a - 0.5) * WATERFALL_HALF_W * 1.85;
                let ry = WATERFALL_BOT_Y + 3.4 + b * 2.8;
                sim.inject_disturbance_view(rx, ry, 2.3 + b * 0.9, -(0.62 + a * 0.45));
                if sim.next_rand_f32() < 0.17 {
                    let gx = WATERFALL_X + (sim.next_rand_f32() - 0.5) * 12.0;
                    sim.inject_disturbance_view(gx, WATERFALL_BOT_Y + 5.0, 4.5, -1.5);
                }
            }
            sim.seed_waterfall_foam();
        }
        WaterSceneKind::River => {
            sim.river_ripple_timer -= dt;
            if sim.river_ripple_timer <= 0.0 {
                sim.river_ripple_timer = 0.15;
                let bi = (sim.next_rand_f32() * RIVER_STREAM_BOULDERS.len() as f32) as usize
                    % RIVER_STREAM_BOULDERS.len();
                let (bx, by, brx, bry) = RIVER_STREAM_BOULDERS[bi];
                let oy = (sim.next_rand_f32() - 0.5) * bry * 1.4;
                sim.inject_disturbance_view(bx - brx - 1.5, by + oy, 2.6, -0.72);

                let cx = 250.0 + sim.next_rand_f32() * 90.0;
                let cy = river_center_y(cx) + (sim.next_rand_f32() - 0.5) * 44.0;
                sim.inject_disturbance_view(cx, cy, 2.3, -0.36);
            }
        }
        WaterSceneKind::Beach => {
            let elapsed = sim.elapsed;
            for (i, &(bx, by, brx, bry)) in BEACH_SURF_BOULDERS.iter().enumerate() {
                let u = beach_boulder_smash_u(i, elapsed);
                let prev = sim.beach_smash_prev[i];
                sim.beach_smash_prev[i] = u;
                if u < prev {
                    let strength = 0.88 + 0.28 * (brx / 16.0);
                    let impact_y = by + bry + 1.5;
                    sim.inject_disturbance_view(bx, impact_y, 4.6, -1.65 * strength);
                    sim.inject_disturbance_view(
                        bx - brx * 0.55,
                        by + bry * 0.65,
                        3.2,
                        -1.15 * strength,
                    );
                    sim.inject_disturbance_view(
                        bx + brx * 0.55,
                        by + bry * 0.65,
                        3.2,
                        -1.15 * strength,
                    );
                }
            }
            sim.advance_beach_surf_clock(dt);
        }
        WaterSceneKind::Pond => {}
        WaterSceneKind::Swamp => {}
        WaterSceneKind::Ocean => {
            sim.advance_ocean_swell_clock(dt);
        }
    }

    if !cfg.ambient_enabled {
        return;
    }

    sim.ambient_timer -= dt;
    if sim.ambient_timer <= 0.0 {
        sim.ambient_timer = cfg.ambient_interval_secs.max(0.18);
        match sim.scene_kind {
            WaterSceneKind::Cenote => {
                for _ in 0..10 {
                    let rx = 60.0 + sim.next_rand_f32() * 140.0;
                    let ry = 35.0 + sim.next_rand_f32() * 88.0;
                    let idx = sim.idx(rx as usize, ry as usize);
                    if !sim.solid[idx] && sim.depth[idx] > 0.16 {
                        let jitter = 0.72 + 0.5 * sim.next_rand_f32();
                        sim.inject_disturbance(
                            rx,
                            ry,
                            AMBIENT_DROP_RADIUS,
                            AMBIENT_DROP_STRENGTH * jitter,
                        );
                        break;
                    }
                }
            }
            WaterSceneKind::River => {}
            WaterSceneKind::Beach => {}
            WaterSceneKind::Pond => {
                for _ in 0..12 {
                    let ang = sim.next_rand_f32() * std::f32::consts::TAU;
                    let rad = sim.next_rand_f32().sqrt() * 0.80;
                    let vx = POND_CX + ang.cos() * POND_RX * rad;
                    let vy = POND_CY + ang.sin() * POND_RY * rad;
                    let (sx, sy) = sim.view_to_sim(vx, vy);
                    let ix = sx.round() as i32;
                    let iy = sy.round() as i32;
                    if ix >= 0
                        && iy >= 0
                        && (ix as usize) < sim.width
                        && (iy as usize) < sim.height
                    {
                        let idx = sim.idx(ix as usize, iy as usize);
                        if !sim.solid[idx] && sim.depth[idx] > 0.16 {
                            let jitter = 0.62 + 0.55 * sim.next_rand_f32();
                            sim.inject_disturbance(
                                sx,
                                sy,
                                AMBIENT_DROP_RADIUS * 0.92,
                                AMBIENT_DROP_STRENGTH * 0.80 * jitter,
                            );
                            break;
                        }
                    }
                }
            }
            WaterSceneKind::Swamp => {
                for _ in 0..12 {
                    let ang = sim.next_rand_f32() * std::f32::consts::TAU;
                    let rad = sim.next_rand_f32().sqrt() * 0.86;
                    let vx = SWAMP_CX + ang.cos() * SWAMP_RX * rad;
                    let vy = SWAMP_CY + ang.sin() * SWAMP_RY * rad;
                    let (sx, sy) = sim.view_to_sim(vx, vy);
                    let ix = sx.round() as i32;
                    let iy = sy.round() as i32;
                    if ix >= 0
                        && iy >= 0
                        && (ix as usize) < sim.width
                        && (iy as usize) < sim.height
                    {
                        let idx = sim.idx(ix as usize, iy as usize);
                        if !sim.solid[idx] && sim.depth[idx] > 0.18 {
                            let jitter = 0.45 + 0.50 * sim.next_rand_f32();
                            sim.inject_disturbance(
                                sx,
                                sy,
                                AMBIENT_DROP_RADIUS * 0.90,
                                AMBIENT_DROP_STRENGTH * 0.62 * jitter,
                            );
                            break;
                        }
                    }
                }
            }
            WaterSceneKind::Ocean => {
                let vx = 40.0 + sim.next_rand_f32() * (VIEW_WIDTH as f32 - 80.0);
                let vy = 48.0 + sim.next_rand_f32() * 168.0;
                sim.inject_disturbance_view(vx, vy, 2.0, -0.36);
            }
        }
    }
}

/// One fixed tick = Bevy's `FixedUpdate` chain `(emit_ambient_and_waterfall_ripples,
/// step_water_physics)` at 60 Hz.
fn fixed_tick(sim: &mut WaterSim, cfg: &WaterConfig) {
    let dt = 1.0 / SIM_FIXED_HZ as f32;
    emit_ambient_and_scene_ripples(sim, cfg, dt);
    for _ in 0..SIM_SUBSTEPS {
        sim.step_physics_substep(cfg);
    }
    sim.advance_beach_wetness(dt);
    sim.advance_waterfall_flow(dt);
}

fn flat_terrain(sim: &WaterSim) -> Vec<u8> {
    let mut out = Vec::with_capacity(sim.terrain_rgba.len() * 4);
    for p in &sim.terrain_rgba {
        out.extend_from_slice(p);
    }
    out
}

fn pack_meta(sim: &WaterSim) -> Vec<u8> {
    let mut v = vec![0u8; sim.view_w * sim.view_h * 4];
    sim.pack_meta_rgba(&mut v);
    v
}
fn pack_flow(sim: &WaterSim) -> Vec<u8> {
    let mut v = vec![0u8; sim.view_w * sim.view_h * 4];
    sim.pack_flow_rgba(&mut v);
    v
}
fn pack_world(sim: &WaterSim) -> Vec<u8> {
    let mut v = vec![0u8; sim.view_w * sim.view_h * 4];
    sim.pack_world_rgba(&mut v);
    v
}
fn pack_sim(sim: &WaterSim) -> Vec<u8> {
    let mut v = vec![0u8; sim.width * sim.height * 4];
    sim.pack_sim_rgba(&mut v);
    v
}

fn dump_scenes(root: &Path) {
    let cfg = WaterConfig::default();
    let mut scene_blocks = Vec::new();

    for (scene, name) in SCENES {
        let mut sim = new_sim(scene);
        apply_initial_disturbances(&mut sim);

        let vw = VIEW_WIDTH as u32;
        let vh = VIEW_HEIGHT as u32;
        let sw = SIM_WIDTH as u32;
        let sh = SIM_HEIGHT as u32;
        // Paths are relative to godot/tests/golden/ so manifest.json (which lives there)
        // refers to its files directly; writes go under golden/<scene>/.
        let base = root.join("golden");
        let dir = name.to_string();

        // t = 0
        let e_scene = write_rgba(&base, &format!("{dir}/scene.rgba"), vw, vh, &flat_terrain(&sim));
        write_png(&base, &format!("{dir}/scene.png"), vw, vh, &flat_terrain(&sim));
        let e_meta = write_rgba(&base, &format!("{dir}/meta.rgba"), vw, vh, &pack_meta(&sim));
        write_png(&base, &format!("{dir}/meta.png"), vw, vh, &pack_meta(&sim));
        let e_flow = write_rgba(&base, &format!("{dir}/flow.rgba"), vw, vh, &pack_flow(&sim));
        let e_world = write_rgba(&base, &format!("{dir}/world.rgba"), vw, vh, &pack_world(&sim));
        write_png(&base, &format!("{dir}/world.png"), vw, vh, &pack_world(&sim));
        let sim0 = pack_sim(&sim);
        let e_sim = write_rgba(&base, &format!("{dir}/sim.rgba"), sw, sh, &sim0);
        write_png(&base, &format!("{dir}/sim.png"), sw, sh, &sim0);

        // t = 60, 180
        let mut tick_blocks = Vec::new();
        let mut next_mark = 0usize;
        for tick in 1..=*TICK_MARKS.last().unwrap() {
            fixed_tick(&mut sim, &cfg);
            if next_mark < TICK_MARKS.len() && tick == TICK_MARKS[next_mark] {
                next_mark += 1;
                let flow = pack_flow(&sim);
                let simb = pack_sim(&sim);
                let e_tf = write_rgba(
                    &base,
                    &format!("{dir}/flow_t{tick}.rgba"),
                    vw,
                    vh,
                    &flow,
                );
                let e_ts = write_rgba(&base, &format!("{dir}/sim_t{tick}.rgba"), sw, sh, &simb);
                write_png(&base, &format!("{dir}/sim_t{tick}.png"), sw, sh, &simb);
                tick_blocks.push(format!(
                    "{{\"tick\":{},\"elapsed\":{:.6},\"flow\":{},\"sim\":{}}}",
                    tick,
                    sim.elapsed,
                    entry_json(&e_tf, None),
                    entry_json(&e_ts, Some(&format!("{dir}/sim_t{tick}.png")))
                ));
            }
        }

        let sky = water::sky_params_for_scene(scene);
        let sky_arr = sky.to_array();
        let ps = scene.player_start();
        let seed_hex = format!("0x{:016x}", sim.flora_seed);
        scene_blocks.push(format!(
            "\"{}\":{{\"index\":{},\"water_scene_kind\":\"{:?}\",\"display_name\":\"{}\",\"shader_mode\":{:.1},\"player_start\":[{:.1},{:.1}],\"flora_seed\":\"{}\",\"flora_seed_hex\":\"{}\",\"scene_revision\":{},\"sky_params\":[{:.4},{:.4},{:.4},{:.4}],\"dims\":{{\"view\":[{},{}],\"sim\":[{},{}]}},\"files\":{{\"scene\":{},\"meta\":{},\"flow\":{},\"world\":{},\"sim\":{}}},\"ticks\":[{}]}}",
            name,
            scene as usize,
            scene,
            scene.display_name(),
            scene.shader_mode(),
            ps.x,
            ps.y,
            sim.flora_seed,
            seed_hex,
            sim.scene_revision,
            sky_arr[0],
            sky_arr[1],
            sky_arr[2],
            sky_arr[3],
            vw,
            vh,
            sw,
            sh,
            entry_json(&e_scene, Some(&format!("{dir}/scene.png"))),
            entry_json(&e_meta, Some(&format!("{dir}/meta.png"))),
            entry_json(&e_flow, None),
            entry_json(&e_world, Some(&format!("{dir}/world.png"))),
            entry_json(&e_sim, Some(&format!("{dir}/sim.png"))),
            tick_blocks.join(",")
        ));
        println!(
            "scene {name}: scene={}B meta={}B flow={}B world={}B sim={}B",
            e_scene.bytes, e_meta.bytes, e_flow.bytes, e_world.bytes, e_sim.bytes
        );
    }

    let manifest = format!(
        "{{\"schema\":\"pixel_water_sim.water_golden/v1\",\"generator\":\"godot/tools/ref_dump (ref_dump bin, scenes mode)\",\"source_crate\":\"pixel_water_sim (Bevy reference game, unmodified); water.rs + sky_pass.rs + world_fx.rs included via #[path] because the game's lib target currently fails in an unrelated smooth_terrain module\",\"deterministic\":true,\"dims\":{{\"view\":[{},{}],\"sim\":[{},{}]}},\"sim_fixed_hz\":{},\"sim_substeps\":{},\"tick_marks\":[60,180],\"tick_dt_secs\":{:.10},\"tick_chain\":\"emit_ambient_and_waterfall_ripples + SIM_SUBSTEPS x step_physics_substep + advance_beach_wetness + advance_waterfall_flow; per-scene initial disturbances from setup_water_scene applied before tick 0\",\"files_note\":\"files.* = t=0 initial state. ticks[] = flow + sim after 60/180 fixed ticks. Raw RGBA8, row-major, top-left origin, no padding. SHA256 over the raw RGBA bytes.\",\"scene_order\":[\"cenote\",\"river\",\"beach\",\"pond\",\"swamp\",\"ocean\"],\"scenes\":{{\n{}\n}}}}\n",
        VIEW_WIDTH, VIEW_HEIGHT, SIM_WIDTH, SIM_HEIGHT,
        SIM_FIXED_HZ, SIM_SUBSTEPS, 1.0 / SIM_FIXED_HZ,
        scene_blocks.join(",\n")
    );
    fs::write(root.join("golden/manifest.json"), manifest).unwrap();
}

// ---------------------------------------------------------------------------
// player art
// ---------------------------------------------------------------------------

fn save_sprite_rgba(root: &Path, rel: &str, img: &SpriteImage) -> Entry {
    write_rgba(root, rel, img.width, img.height, &img.pixels)
}

fn save_sprite_png(root: &Path, rel: &str, img: &SpriteImage) {
    write_png(root, rel, img.width, img.height, &img.pixels);
}

fn blit(dst: &mut [u8], dw: u32, dx: u32, dy: u32, src: &SpriteImage) {
    for y in 0..src.height {
        for x in 0..src.width {
            let si = ((y * src.width + x) * 4) as usize;
            let di = (((dy + y) * dw + (dx + x)) * 4) as usize;
            dst[di..di + 4].copy_from_slice(&src.pixels[si..si + 4]);
        }
    }
}

fn zoom_nearest(src: &[u8], w: u32, h: u32, factor: u32) -> Vec<u8> {
    let (zw, zh) = (w * factor, h * factor);
    let mut out = vec![0u8; (zw * zh * 4) as usize];
    for y in 0..zh {
        for x in 0..zw {
            let sx = x / factor;
            let sy = y / factor;
            let si = ((sy * w + sx) * 4) as usize;
            let di = ((y * zw + x) * 4) as usize;
            out[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    out
}

fn dump_player(root: &Path) {
    let cell_w = PLAYER_W;
    let cell_h = PLAYER_H;
    // All paths written here are relative to godot/tests/golden/player/ so the player
    // manifest (which lives in that directory) refers to its own files directly.
    let base = root.join("golden/player");

    // Atlas: 6 columns (max frame count), rows = anim_index * 8 + dir_index.
    let max_frames: u32 = PlayerAnim::ALL
        .iter()
        .map(|a| a.frame_count() as u32)
        .max()
        .unwrap();
    let rows: u32 = PlayerAnim::ALL.len() as u32 * Dir8::ALL.len() as u32;
    let atlas_w = max_frames * cell_w;
    let atlas_h = rows * cell_h;
    let mut atlas = vec![0u8; (atlas_w * atlas_h * 4) as usize];

    let mut anim_blocks = Vec::new();
    for anim in PlayerAnim::ALL {
        let frames = anim.frame_count();
        // per-anim contact sheet: 8 rows (dirs) x frames cols, 4x nearest
        let zoom = 4u32;
        let sheet_w = frames as u32 * cell_w * zoom;
        let sheet_h = Dir8::ALL.len() as u32 * cell_h * zoom;
        let mut sheet = vec![0u8; (sheet_w * sheet_h * 4) as usize];

        let mut frame_files = Vec::new();
        for (di, dir) in Dir8::ALL.iter().enumerate() {
            for f in 0..frames {
                let img = player_art::frame(anim, *dir, f);
                assert_eq!((img.width, img.height), (cell_w, cell_h));
                // atlas placement
                let ax = f as u32 * cell_w;
                let ay = (anim.index() as u32 * Dir8::ALL.len() as u32 + di as u32) * cell_h;
                blit(&mut atlas, atlas_w, ax, ay, &img);
                // individual PNG
                let rel = format!(
                    "frames/{}/{}_{}.png",
                    anim.name().to_ascii_lowercase(),
                    dir.name(),
                    f
                );
                save_sprite_png(&base, &rel, &img);
                if di == 0 {
                    frame_files.push(format!("\"{}\"", rel));
                }
                // per-anim sheet at 4x
                let sx = f as u32 * cell_w * zoom;
                let sy = di as u32 * cell_h * zoom;
                let z = zoom_nearest(&img.pixels, cell_w, cell_h, zoom);
                let zw = cell_w * zoom;
                for yy in 0..zw {
                    for xx in 0..zw {
                        let si = ((yy * zw + xx) * 4) as usize;
                        let di2 = (((sy + yy) * sheet_w + (sx + xx)) * 4) as usize;
                        sheet[di2..di2 + 4].copy_from_slice(&z[si..si + 4]);
                    }
                }
            }
        }
        let sheet_rel = format!(
            "sheets/{}.png",
            anim.name().to_ascii_lowercase()
        );
        write_png(&base, &sheet_rel, sheet_w, sheet_h, &sheet);

        let base_offset = player_art::frame(anim, Dir8::Down, 0).base_offset_y;
        anim_blocks.push(format!(
            "{{\"name\":\"{}\",\"index\":{},\"frames\":{},\"looping\":{},\"base_offset_y\":{},\"dirs\":{},\"cell\":[{},{}],\"sheet\":\"{}\",\"frame_files_dir\":\"frames/{}/\"}}",
            anim.name(),
            anim.index(),
            frames,
            anim.looping(),
            base_offset,
            Dir8::ALL.len(),
            cell_w,
            cell_h,
            sheet_rel,
            anim.name().to_ascii_lowercase()
        ));
    }

    let e_atlas = save_sprite_rgba(&base, "atlas.rgba", &SpriteImage {
        width: atlas_w,
        height: atlas_h,
        pixels: atlas.clone(),
        base_offset_y: 0,
    });
    write_png(&base, "atlas.png", atlas_w, atlas_h, &atlas);
    // 2x viewing copy of the atlas (120x3328 -> 240x6656 is tall; keep 1x only and sheets)

    for level in 0..=2u8 {
        let img = shadow_frame(level);
        let rel = format!("shadow_{level}.rgba");
        let e = save_sprite_rgba(&base, &rel, &img);
        let png = format!("shadow_{level}.png");
        save_sprite_png(&base, &png, &img);
        let _ = e;
    }
    // fix the shadow blocks into cleaner form
    let shadow_json: Vec<String> = (0..=2u8)
        .map(|level| {
            let img = shadow_frame(level);
            format!(
                "{{\"level\":{},\"w\":{},\"h\":{},\"base_offset_y\":{},\"rgba\":\"shadow_{}.rgba\",\"png\":\"shadow_{}.png\",\"sha256\":\"{}\",\"bytes\":{}}}",
                level,
                img.width,
                img.height,
                img.base_offset_y,
                level,
                level,
                sha256_hex(&img.pixels),
                img.pixels.len()
            )
        })
        .collect();

    let dirs_json: Vec<String> = Dir8::ALL
        .iter()
        .map(|d| {
            format!(
                "{{\"index\":{},\"name\":\"{}\",\"is_back\":{},\"is_diagonal\":{}}}",
                d.index(),
                d.name(),
                d.is_back(),
                d.is_diagonal()
            )
        })
        .collect();

    let manifest = format!(
        "{{\"schema\":\"pixel_water_sim.player_golden/v1\",\"generator\":\"godot/tools/ref_dump (ref_dump bin, player mode)\",\"source\":\"pixel_water_sim::player_art::frame / shadow_frame (src/player_art.rs included via #[path])\",\"cell\":[{},{}],\"anchor\":\"bottom-centre (see anchor_y/base_offset_y)\",\"dirs\":[{}],\"anims\":[\n{}\n],\"atlas\":{{\"path\":\"atlas.rgba\",\"png\":\"atlas.png\",\"w\":{},\"h\":{},\"bytes\":{},\"sha256\":\"{}\",\"layout\":\"cell 20x32; row = anim_index * 8 + dir_index (anim major, then dir index 0..7 = down,down_left,left,up_left,up,up_right,right,down_right); col = frame 0..frame_count-1; unused cells fully transparent\",\"cols\":{},\"rows\":{},\"cell_w\":{},\"cell_h\":{}}},\"shadows\":[{}],\"frame_files\":\"frames/<anim_lower>/<dir_name>_<frame>.png (RGBA8, 20x32)\",\"sheets\":\"sheets/<anim_lower>.png: 4x nearest, rows = dirs (8), cols = frames, cell 80x128\",\"anim_order\":[{}]}}\n",
        cell_w, cell_h,
        dirs_json.join(","),
        anim_blocks.join(",\n"),
        atlas_w, atlas_h, e_atlas.bytes, e_atlas.sha256,
        max_frames, rows, cell_w, cell_h,
        shadow_json.join(","),
        PlayerAnim::ALL.iter().map(|a| format!("\"{}\"", a.name())).collect::<Vec<_>>().join(",")
    );
    fs::write(root.join("golden/player/manifest.json"), manifest).unwrap();
    println!(
        "player: {} anims x {} dirs, atlas {}x{} ({} bytes), 312 frame PNGs, 3 shadows",
        PlayerAnim::ALL.len(),
        Dir8::ALL.len(),
        atlas_w,
        atlas_h,
        e_atlas.bytes
    );
}

// ---------------------------------------------------------------------------

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = "all".to_string();
    let mut out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "all" | "scenes" | "player" => {
                mode = args[i].clone();
                i += 1;
            }
            "--out" => {
                out = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }
    // `out` may point at tests/golden; our paths already start with "golden/".
    let root = if out.ends_with("golden") {
        out.parent().unwrap().to_path_buf()
    } else {
        out.clone()
    };
    fs::create_dir_all(root.join("golden")).unwrap();
    if mode == "all" || mode == "scenes" {
        dump_scenes(&root);
    }
    if mode == "all" || mode == "player" {
        dump_player(&root);
    }
    println!("done -> {}", root.join("golden").display());
}
