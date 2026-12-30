//! GDExtension entry point for the lifted water simulation core.
//!
//! Exposes `WaterCore` (RefCounted) to GDScript: build a scene, pull the startup
//! textures as `PackedByteArray`, tick the fixed-step simulation, pull per-frame sim
//! bytes and flow updates, query walkability and inject disturbances.
//! The simulation itself lives in [`water`] and is engine-agnostic (also compiled as
//! an rlib so `cargo test` exercises it without Godot).

use godot::classes::RefCounted;
use godot::prelude::*;

mod water;
mod world;

pub use world::WorldCore;

use water::{
    BEACH_SURF_BOULDERS, BEACH_TIDE_POOL_CX, BEACH_TIDE_POOL_CY, BEACH_TIDE_POOL_RX,
    BEACH_TIDE_POOL_RY, CENOTE_CX, CENOTE_CY, CENOTE_RX, CENOTE_RY, POND_CX, POND_CY, POND_RX,
    POND_RY, SWAMP_CX, SWAMP_CY, SWAMP_RX, SWAMP_RY, WaterConfig, WaterSceneKind, WaterSim,
    sky_params_for_scene,
};

/// RefCounted Godot class wrapping the lifted `WaterSim`.
///
/// Constructed already started on the default scene (Beach, index 2) with the same
/// opening disturbances `setup_water_scene` applies, so every getter is usable
/// immediately. Call `start(scene)` to rebuild from scratch or `switch_scene(scene)`
/// to switch (which keeps `elapsed` and bumps `revision`, like the Bevy original).
#[derive(GodotClass)]
#[class(base=RefCounted, init)]
pub struct WaterCore {
    base: Base<RefCounted>,
    sim: WaterSim,
    cfg: WaterConfig,
}

#[godot_api]
impl WaterCore {
    // ------------------------------------------------------------------ lifecycle

    /// Rebuilds the simulation from scratch for `scene` (0=Cenote, 1=River, 2=Beach,
    /// 3=Pond, 4=Swamp, 5=Ocean; out-of-range falls back to Beach) and applies the
    /// opening disturbances, exactly like Bevy's `setup_water_scene`. Resets elapsed,
    /// timers, RNG, dirty flags and `revision` (back to 1).
    #[func]
    fn start(&mut self, scene: i64) {
        let kind = WaterSceneKind::from_index(scene).unwrap_or(WaterSceneKind::Beach);
        self.sim = WaterSim::started(kind);
    }

    /// Active scene index (0=Cenote, 1=River, 2=Beach, 3=Pond, 4=Swamp, 5=Ocean).
    #[func]
    fn scene_kind(&self) -> i64 {
        self.sim.scene_kind as i64
    }

    /// Switches to `scene` like Bevy's `switch_scene`: no-op if already active, otherwise
    /// re-bakes the scene, bumps `revision`, resets the cursor, and re-applies the scene's
    /// opening disturbances. `elapsed` and timers are kept. Re-read `scene_rgba()`,
    /// `meta_rgba()`, `flow_rgba()` and `world_rgba()` afterwards (the caller uploads them).
    #[func]
    fn switch_scene(&mut self, scene: i64) {
        let kind = WaterSceneKind::from_index(scene).unwrap_or(WaterSceneKind::Beach);
        self.sim.switch_scene(kind);
    }

    // ------------------------------------------------------------------ size getters

    /// Virtual view width (480 px).
    #[func]
    fn view_w(&self) -> i64 {
        self.sim.view_w as i64
    }

    /// Virtual view height (270 px).
    #[func]
    fn view_h(&self) -> i64 {
        self.sim.view_h as i64
    }

    /// Simulation grid width (240 cells).
    #[func]
    fn sim_w(&self) -> i64 {
        self.sim.width as i64
    }

    /// Simulation grid height (135 cells).
    #[func]
    fn sim_h(&self) -> i64 {
        self.sim.height as i64
    }

    // ------------------------------------------------------------------ startup textures

    /// Baked scene art, 480x270 RGBA8, sRGB bytes (`terrain_rgba`). Row-major, top row = y 0.
    #[func]
    fn scene_rgba(&self) -> PackedByteArray {
        let sim = &self.sim;
        let mut out = vec![0u8; sim.view_w * sim.view_h * 4];
        for (i, rgba) in sim.terrain_rgba.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(rgba);
        }
        PackedByteArray::from(out)
    }

    /// Packed `meta_tex`, 480x270 RGBA8 linear data: R = solid (0/255), G = depth
    /// (`view_depth` clamped 0..1, x255), B = shoreline reflection code
    /// (round(view_refl_dist / 96 * 230); 255 = wet sand on solid cells, 242 = lily pad),
    /// A = baked shadow (clamped 0..1, x255).
    #[func]
    fn meta_rgba(&self) -> PackedByteArray {
        let sim = &self.sim;
        let mut out = vec![0u8; sim.view_w * sim.view_h * 4];
        sim.pack_meta_rgba(&mut out);
        PackedByteArray::from(out)
    }

    /// Packed `flow_tex`, 480x270 RGBA8 linear data. Per scene: River/Beach flow
    /// (R = 0.5 + vx/2, G = 0.5 + vy/2, B = speed/exposure, A = obstacle foam; on Beach
    /// solid sand cells the alpha slot carries swash wetness), Cenote waterfall flow
    /// (R = fall flow, A = 255 inside the fall box), Swamp duckweed/algae map
    /// (R = duckweed, G = highlight bias, B = algae, A = 255), other scenes cleared to
    /// constant (128,128,0,0).
    #[func]
    fn flow_rgba(&self) -> PackedByteArray {
        let sim = &self.sim;
        let mut out = vec![0u8; sim.view_w * sim.view_h * 4];
        sim.pack_flow_rgba(&mut out);
        PackedByteArray::from(out)
    }

    /// Packed `world_tex`, 480x270 RGBA8 linear data: R = height in pixels, G = gloss,
    /// B = kind code (0 ground, 1 canopy, 2 rock, 3 lily, 4 puddle), A = canopy density.
    #[func]
    fn world_rgba(&self) -> PackedByteArray {
        let sim = &self.sim;
        let mut out = vec![0u8; sim.view_w * sim.view_h * 4];
        sim.pack_world_rgba(&mut out);
        PackedByteArray::from(out)
    }

    /// Packed initial `sim_tex`, 240x135 RGBA8 linear data (current state; call after
    /// `start`/`switch_scene`, then use `pack_sim()` every tick).
    #[func]
    fn sim_rgba(&self) -> PackedByteArray {
        let sim = &self.sim;
        let mut out = vec![0u8; sim.width * sim.height * 4];
        sim.pack_sim_rgba(&mut out);
        PackedByteArray::from(out)
    }

    // ------------------------------------------------------------------ per-frame

    /// Advances the simulation by one fixed tick (call at 60 Hz): ages `elapsed` and the
    /// per-scene clocks by `dt` (pass 1.0/60.0), emits ambient/waterfall/surf/swell
    /// disturbances, then runs `SIM_SUBSTEPS` (2) wave-PDE substeps, the beach wet-sand
    /// soak/dry step and the waterfall flow advection (those two always 1/60 s).
    #[func]
    fn tick(&mut self, dt: f64) {
        let dt = dt as f32;
        WaterSim::tick(&mut self.sim, dt, &self.cfg);
    }

    /// Packed `sim_tex` after the latest tick, 240x135 RGBA8 linear: R = 0.5 + wave
    /// height/3, G = 0.5 + 0.45*dh/dx, B = 0.5 + 0.45*dh/dy, A = foam. Solid cells are
    /// (128,128,128,0). Always 129600 bytes.
    #[func]
    fn pack_sim(&self) -> PackedByteArray {
        let sim = &self.sim;
        let mut out = vec![0u8; sim.width * sim.height * 4];
        sim.pack_sim_rgba(&mut out);
        PackedByteArray::from(out)
    }

    /// If swash wetness or waterfall flow advanced since the last call (Beach wet sand /
    /// Cenote falls), returns the repacked 480x270 RGBA8 `flow_tex` and clears both dirty
    /// flags; otherwise returns an empty `PackedByteArray` (keep the previous texture).
    #[func]
    fn pack_flow_if_dirty(&mut self) -> PackedByteArray {
        let sim = &mut self.sim;
        if !(sim.beach_wet_dirty || sim.wf_dirty) {
            return PackedByteArray::new();
        }
        let mut out = vec![0u8; sim.view_w * sim.view_h * 4];
        sim.pack_flow_rgba(&mut out);
        sim.beach_wet_dirty = false;
        sim.wf_dirty = false;
        PackedByteArray::from(out)
    }

    /// Simulation clock in seconds (sum of `tick(dt)` deltas; drives animation/surf).
    #[func]
    fn elapsed(&self) -> f64 {
        self.sim.elapsed as f64
    }

    /// Overrides the simulation clock (freeze/seek for deterministic captures/tests).
    #[func]
    fn set_elapsed(&mut self, t: f64) {
        self.sim.elapsed = t as f32;
    }

    /// True when Beach swash wetness changed since the flow texture was last packed.
    #[func]
    fn beach_wet_dirty(&self) -> bool {
        self.sim.beach_wet_dirty
    }

    /// True when Cenote waterfall flow changed since the flow texture was last packed.
    #[func]
    fn wf_dirty(&self) -> bool {
        self.sim.wf_dirty
    }

    /// Clears every live wave back to calm (`R` hotkey in the Bevy game).
    #[func]
    fn reset_waves(&mut self) {
        self.sim.reset_waves();
    }

    /// Deterministic flora seed (u64 bits exposed as i64; low 10 bits feed `flow_params.w`).
    #[func]
    fn flora_seed(&self) -> i64 {
        self.sim.flora_seed as i64
    }

    /// Shader mode for the active scene (0 Cenote, 1 River, 2 Beach, 3 Pond, 4 Swamp, 5 Ocean).
    #[func]
    fn shader_mode(&self) -> f64 {
        self.sim.scene_kind.shader_mode() as f64
    }

    /// Scene revision counter: starts at 1, bumped by every scene rebuild/switch.
    #[func]
    fn revision(&self) -> i64 {
        self.sim.scene_revision as i64
    }

    // ------------------------------------------------------------------ queries / input

    /// Normalized water depth at view-pixel `(x, y)` (0 on dry land/stone, 0..1 in water;
    /// water is wadeable up to `MAX_WADE_DEPTH` = 0.36).
    #[func]
    fn wading_depth(&self, x: f64, y: f64) -> f64 {
        self.sim.wading_depth(x as f32, y as f32) as f64
    }

    /// Whether the player's feet may stand at view-pixel `(x, y)` (walkable land or
    /// water no deeper than 0.36; checks the foot pixel and 4 px left/right).
    #[func]
    fn can_player_stand(&self, x: f64, y: f64) -> bool {
        self.sim.can_player_stand(x as f32, y as f32)
    }

    /// Whether the player may walk or swim at view-pixel `(x, y)` (deep water and lily
    /// pads allowed; cliffs, rocks, trees and the waterfall blocked).
    #[func]
    fn can_player_enter(&self, x: f64, y: f64) -> bool {
        self.sim.can_player_enter(x as f32, y as f32)
    }

    /// Smooth 3/4-foreshortened elliptical disturbance at view-pixel `(x, y)`.
    /// `radius` is in simulation cells (e.g. 3.8 click, 6.2 heavy), `strength` is wave
    /// amplitude added (negative = downward splash, e.g. -2.6 / -4.6). Returns whether
    /// any non-solid cell was touched.
    #[func]
    fn inject_disturbance_view(&mut self, x: f64, y: f64, radius: f64, strength: f64) -> bool {
        self.sim
            .inject_disturbance_view(x as f32, y as f32, radius as f32, strength as f32)
    }

    /// Continuous wake along a drag segment in simulation-cell coordinates (0..240,
    /// 0..135). `radius` in cells, `strength` negative (e.g. 2.6, -0.98). Mirrors the
    /// original `inject_wake_segment`.
    #[func]
    fn inject_wake_segment(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, radius: f64, strength: f64) {
        self.sim.inject_wake_segment(
            x0 as i32,
            y0 as i32,
            x1 as i32,
            y1 as i32,
            radius as f32,
            strength as f32,
        );
    }

    /// Convenience view-pixel variant of `inject_wake_segment`: endpoints are in view
    /// pixels (0..480, 0..270) and converted/rounded to simulation cells like Bevy's
    /// pointer handler does.
    #[func]
    fn inject_wake_segment_view(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        radius: f64,
        strength: f64,
    ) {
        let (sx0, sy0) = self.sim.view_to_sim(x0 as f32, y0 as f32);
        let (sx1, sy1) = self.sim.view_to_sim(x1 as f32, y1 as f32);
        self.sim.inject_wake_segment(
            sx0.round() as i32,
            sy0.round() as i32,
            sx1.round() as i32,
            sy1.round() as i32,
            radius as f32,
            strength as f32,
        );
    }

    // ------------------------------------------------------------------ shader params

    /// `sky_params` uniform for the active scene: `(enabled, strength, wave tilt,
    /// perspective fan)` as 4 floats (see `sky_params_for_scene`).
    #[func]
    fn sky_params(&self) -> PackedFloat32Array {
        let v = sky_params_for_scene(self.sim.scene_kind);
        PackedFloat32Array::from(v.to_array().to_vec())
    }

    /// `flow_params` uniform for the active scene: `(shader_mode, grid/flow scale,
    /// flow strength, flora_seed & 0x3FF)` as 4 floats — the values Bevy's
    /// `sync_water_shader_and_textures` writes (Beach uses 26.0 / 0.72, others 32.0 / 0.85).
    #[func]
    fn flow_params(&self) -> PackedFloat32Array {
        let sim = &self.sim;
        let beach = sim.scene_kind == WaterSceneKind::Beach;
        let v = [
            sim.scene_kind.shader_mode(),
            if beach { 26.0 } else { 32.0 },
            if beach { 0.72 } else { 0.85 },
            (sim.flora_seed & 0x3FF) as f32,
        ];
        PackedFloat32Array::from(v.to_vec())
    }

    /// `cenote_bounds` uniform for the active scene: `(cx, cy, rx, ry)` in view pixels
    /// (Beach tide pool / Pond / Swamp / Cenote lagoon).
    #[func]
    fn cenote_bounds(&self) -> PackedFloat32Array {
        let v = match self.sim.scene_kind {
            WaterSceneKind::Beach => [
                BEACH_TIDE_POOL_CX,
                BEACH_TIDE_POOL_CY,
                BEACH_TIDE_POOL_RX,
                BEACH_TIDE_POOL_RY,
            ],
            WaterSceneKind::Pond => [POND_CX, POND_CY, POND_RX, POND_RY],
            WaterSceneKind::Swamp => [SWAMP_CX, SWAMP_CY, SWAMP_RX, SWAMP_RY],
            _ => [CENOTE_CX, CENOTE_CY, CENOTE_RX, CENOTE_RY],
        };
        PackedFloat32Array::from(v.to_vec())
    }

    /// Number of exposed Beach surf boulders (4) — their ellipses are in
    /// `BEACH_SURF_BOULDERS` (view pixels) and drive the surf-smash visuals.
    #[func]
    fn beach_boulder_count(&self) -> i64 {
        BEACH_SURF_BOULDERS.len() as i64
    }

    /// Exposed Beach surf boulder `i` as `(cx, cy, rx, ry)` in view pixels.
    #[func]
    fn beach_boulder(&self, i: i64) -> PackedFloat32Array {
        let b = BEACH_SURF_BOULDERS
            .get(i.max(0) as usize)
            .copied()
            .unwrap_or((0.0, 0.0, 0.0, 0.0));
        PackedFloat32Array::from(vec![b.0, b.1, b.2, b.3])
    }

    /// Visual smash phase (0..1) of Beach surf boulder `i` at the current `elapsed`,
    /// same clock the sim uses (`beach_boulder_smash_u`) for shader spray sync.
    #[func]
    fn beach_smash_u(&self, i: i64) -> f64 {
        if i < 0 || i as usize >= BEACH_SURF_BOULDERS.len() {
            return 0.0;
        }
        water::beach_boulder_smash_u(i as usize, self.sim.elapsed) as f64
    }
}

struct GodotCoreExtension;

#[gdextension]
unsafe impl ExtensionLibrary for GodotCoreExtension {}
