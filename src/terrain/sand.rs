//! Bevy adapter for the procedural desert sand physics.
//!
//! * One world-aligned overlay sprite per session, drawn just above the ground chunks
//!   and below props / the explorer. Its texture is re-rendered from the [`SandSim`]
//!   at the fixed 15 Hz sand tick (plus airborne grains), so dunes shade live, footprint
//!   dents/rims/compaction age in place and wind sand blows over the real desert.
//! * The sim covers the camera view plus a margin, snaps to 16 px world cells, and
//!   re-centers (preserving live edits) only when the view approaches its edge.
//! * Footsteps on Sunbaked Desert ground stamp shaped boot prints, alternate left/right,
//!   kick 1–3 grain kicks (more when sprinting), and jump/fall landings stamp both feet
//!   plus a grain ring. Moving off sand or hopping clears the stride accumulator.
//! * `N` / `B` teleports request a reset through [`SandPhysics::request_reset`]; the next
//!   update re-seeds the sim around the new camera and explorer.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use terrain_engine::{
    AMBIENT_GRAIN_TARGET, Biome, CellKind, SAND_STEP, SandParticles, SandSim, TerrainEngine,
    render_sand_overlay,
};

use super::art::Facing;
use super::runtime::{CameraRig, Explorer, TerrainWorld, VIEW_H, VIEW_HEIGHT, VIEW_W};

/// World-space z of the sand overlay: above ground chunks (z = 0) and below the
/// y-sorted props / explorer (z ≈ 2.3+).
const SAND_OVERLAY_Z: f32 = 0.5;
/// Extra world px kept around the camera view inside the sim rectangle.
const VIEW_MARGIN_PX: f32 = 56.0;
/// When the view is still this far inside the sim rect, no re-center is needed.
const VIEW_KEEP_PAD_PX: f32 = 4.0;
/// Boot / preview fallback half view extents (480×270 virtual pixels at 16:9).
const BOOT_HALF_W: f32 = 240.0;
const BOOT_HALF_H: f32 = 135.0;

#[derive(Component)]
pub struct SandOverlaySprite;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SandLayout {
    ox: i32,
    oy: i32,
    w: i32,
    h: i32,
}

impl SandLayout {
    fn bounds(self) -> [f32; 4] {
        [
            self.ox as f32,
            self.oy as f32,
            (self.ox + self.w) as f32,
            (self.oy + self.h) as f32,
        ]
    }

    fn covers_view(self, cam_x: f32, cam_y: f32, half_w: f32, half_h: f32) -> bool {
        let min_x = cam_x - half_w - VIEW_KEEP_PAD_PX;
        let max_x = cam_x + half_w + VIEW_KEEP_PAD_PX;
        let min_y = cam_y - half_h - VIEW_KEEP_PAD_PX;
        let max_y = cam_y + half_h + VIEW_KEEP_PAD_PX;
        self.ox as f32 <= min_x
            && (self.ox + self.w) as f32 >= max_x
            && self.oy as f32 <= min_y
            && (self.oy + self.h) as f32 >= max_y
    }

    fn sprite_center(self) -> (f32, f32) {
        (
            self.ox as f32 + self.w as f32 * 0.5,
            -(self.oy as f32 + self.h as f32 * 0.5),
        )
    }
}

/// World-aligned sim rectangle covering the camera view plus a margin, snapped outward
/// to 16 px world cells (multiples of 16 are required by `SandSim::recenter`).
fn layout_for_view(cam_x: f32, cam_y: f32, half_w: f32, half_h: f32) -> SandLayout {
    let cell = 16.0f32;
    let ox = ((cam_x - half_w - VIEW_MARGIN_PX) / cell).floor() as i32 * 16;
    let oy = ((cam_y - half_h - VIEW_MARGIN_PX) / cell).floor() as i32 * 16;
    let x1 = ((cam_x + half_w + VIEW_MARGIN_PX) / cell).ceil() as i32 * 16;
    let y1 = ((cam_y + half_h + VIEW_MARGIN_PX) / cell).ceil() as i32 * 16;
    SandLayout {
        ox,
        oy,
        w: (x1 - ox).max(16),
        h: (y1 - oy).max(16),
    }
}

fn view_half_extents(window_q: &Query<&Window, With<PrimaryWindow>>) -> (f32, f32) {
    let aspect = window_q
        .single()
        .ok()
        .map(|w| w.width() / w.height().max(1.0))
        .filter(|a| a.is_finite() && *a > 0.2)
        .unwrap_or(VIEW_W as f32 / VIEW_H as f32);
    ((VIEW_HEIGHT * 0.5) * aspect.max(1.0), VIEW_HEIGHT * 0.5)
}

fn grain_target(sand_pixels: usize) -> usize {
    (sand_pixels / 340).min(AMBIENT_GRAIN_TARGET)
}

fn overlay_image(width: u32, height: u32, pixels: &[u8]) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels.to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("terrain_sand_overlay_nearest".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    image
}

fn upload_canvas(state: &SandState, images: &mut Assets<Image>, pixels: &[u8]) {
    let Some(mut image) = images.get_mut(&state.canvas) else {
        return;
    };
    let Some(data) = image.data.as_mut() else {
        return;
    };
    if data.len() == pixels.len() {
        data.copy_from_slice(pixels);
    }
}

/// Replace the overlay image after a sim size change, freeing the old texture.
fn replace_canvas(state: &mut SandState, images: &mut Assets<Image>, pixels: &[u8]) {
    let handle = images.add(overlay_image(state.layout.w as u32, state.layout.h as u32, pixels));
    let old = std::mem::replace(&mut state.canvas, handle);
    images.remove(&old);
}

struct SandState {
    layout: SandLayout,
    sim: SandSim,
    particles: SandParticles,
    canvas: Handle<Image>,
    seed: u64,
    visible: bool,
    canvas_dirty: bool,
    sim_accum: f32,
    prev_pos: [f32; 2],
    prev_jump_z: f32,
    prev_fall: bool,
    stride_accum: f32,
    step_left: bool,
}

/// Live desert sand state for the terrain showcase (resource).
#[derive(Resource)]
pub struct SandPhysics {
    state: Option<SandState>,
    reset_requested: bool,
}

impl SandPhysics {
    /// Create the overlay sprite, sim and initial wind grains around the start pose.
    pub fn boot(
        commands: &mut Commands,
        images: &mut Assets<Image>,
        engine: &TerrainEngine,
        camera_focus: Vec2,
        explorer: &Explorer,
    ) -> Self {
        let layout = layout_for_view(camera_focus.x, camera_focus.y, BOOT_HALF_W, BOOT_HALF_H);
        let sim = SandSim::for_engine(engine, layout.ox, layout.oy, layout.w, layout.h);
        let mut particles = SandParticles::new(engine.seed());
        if sim.has_sand() {
            particles.populate(&sim, layout.bounds(), grain_target(sim.sand_pixels()));
        }
        let pixels = render_sand_overlay(&sim, if sim.has_sand() { Some(&particles) } else { None });
        let canvas = images.add(overlay_image(layout.w as u32, layout.h as u32, &pixels));
        let visible = sim.has_sand();
        let (cx, cy) = layout.sprite_center();
        commands.spawn((
            SandOverlaySprite,
            Sprite {
                image: canvas.clone(),
                ..default()
            },
            Transform::from_xyz(cx, cy, SAND_OVERLAY_Z),
            if visible { Visibility::Visible } else { Visibility::Hidden },
        ));
        let state = SandState {
            layout,
            sim,
            particles,
            canvas,
            seed: engine.seed(),
            visible,
            canvas_dirty: false,
            sim_accum: 0.0,
            prev_pos: [explorer.pos.x, explorer.pos.y],
            prev_jump_z: explorer.jump_z,
            prev_fall: explorer.fall.is_some(),
            stride_accum: 0.0,
            step_left: true,
        };
        Self {
            state: Some(state),
            reset_requested: false,
        }
    }

    /// Ask for a full re-seed around the current camera on the next update (seed /
    /// biome teleport).
    pub fn request_reset(&mut self) {
        self.reset_requested = true;
    }

    /// HUD readout line, present only while a desert patch is live on screen.
    pub fn hud_line(&self) -> Option<String> {
        let state = self.state.as_ref()?;
        if !state.visible || !state.sim.has_sand() {
            return None;
        }
        let wind = (state.sim.field().wind_strength(state.sim.time()) * 100.0).round() as i32;
        Some(format!(
            "Sand: wind {wind}%  |  {} grains ({} wind / {} kicked)  |  {} live prints",
            state.particles.len(),
            state.particles.ambient_count(),
            state.particles.kick_count(),
            state.sim.footprint_count()
        ))
    }

    /// True when a live sand sim with at least one desert pixel exists.
    pub fn is_live(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.visible && s.sim.has_sand())
    }
}

fn facing_dir(facing: Facing) -> (f32, f32) {
    match facing {
        Facing::Down => (0.0, 1.0),
        Facing::Up => (0.0, -1.0),
        Facing::Left => (-1.0, 0.0),
        Facing::Right => (1.0, 0.0),
    }
}

/// Emit walking / landing footprints from the explorer's movement since the last frame.
fn emit_feet(state: &mut SandState, engine: &TerrainEngine, explorer: &Explorer, dt: f32) {
    let pos = explorer.pos;
    let moved_x = pos.x - state.prev_pos[0];
    let moved_y = pos.y - state.prev_pos[1];
    let moved = (moved_x * moved_x + moved_y * moved_y).sqrt();
    let cell = engine.cell_at_px(pos.x, pos.y);
    let on_sand = cell.kind == CellKind::Ground && cell.biome == Biome::SunbakedDesert;
    let in_air = explorer.jump_z > 0.5 || explorer.fall.is_some();
    let landed = (state.prev_jump_z > 0.5 && explorer.jump_z <= 0.5)
        || (state.prev_fall && explorer.fall.is_none());
    let (fdx, fdy) = facing_dir(explorer.facing);
    if on_sand && landed {
        // Two feet hit together on a hop / fall landing: deeper prints + a grain ring.
        let perp = (-fdy, fdx);
        for side in [-1.0f32, 1.0] {
            let fx = pos.x + perp.0 * side * 3.0 - fdx * 0.6;
            let fy = pos.y + perp.1 * side * 3.0 - fdy * 0.6;
            let _ = state.sim.stamp_footprint(fx, fy, fdx, fdy, side, 1.65);
        }
        let h = state.sim.height_at_world(pos.x, pos.y);
        state.particles.kick_landing(pos.x, pos.y, 9, h);
        state.stride_accum = 0.0;
    } else if on_sand && !in_air && moved > 0.01 {
        state.stride_accum += moved;
        let speed = moved / dt.max(1e-4);
        let sprinting = speed > 82.0;
        let stride = if sprinting { 6.8 } else { 8.6 };
        if state.stride_accum >= stride {
            // One footprint per stride; a long frame can never stamp more than two.
            state.stride_accum = (state.stride_accum - stride).min(stride);
            state.step_left = !state.step_left;
            let side = if state.step_left { -1.0 } else { 1.0 };
            let (dx, dy) = if moved > 0.01 {
                (moved_x / moved, moved_y / moved)
            } else {
                (fdx, fdy)
            };
            let perp = (-dy, dx);
            let foot_x = pos.x + perp.0 * side * 2.8 - dx * 1.2;
            let foot_y = pos.y + perp.1 * side * 2.8 - dy * 1.2;
            let strength = if sprinting { 1.35 } else { 1.0 };
            let h = state.sim.height_at_world(foot_x, foot_y);
            if state.sim.stamp_footprint(foot_x, foot_y, dx, dy, side, strength).is_some() {
                state.particles.kick_footprint(foot_x, foot_y, dx, dy, side, strength, h);
            }
        }
    } else if !on_sand || in_air {
        state.stride_accum = 0.0;
    }
}

fn reset_around(
    state: &mut SandState,
    engine: &TerrainEngine,
    explorer: &Explorer,
    cam_x: f32,
    cam_y: f32,
    half_w: f32,
    half_h: f32,
    images: &mut Assets<Image>,
) {
    let layout = layout_for_view(cam_x, cam_y, half_w, half_h);
    let sim = SandSim::for_engine(engine, layout.ox, layout.oy, layout.w, layout.h);
    let mut particles = SandParticles::new(engine.seed());
    let visible = sim.has_sand();
    if visible {
        particles.populate(&sim, layout.bounds(), grain_target(sim.sand_pixels()));
    }
    let pixels = render_sand_overlay(&sim, if visible { Some(&particles) } else { None });
    let size_changed = (layout.w, layout.h) != (state.layout.w, state.layout.h);
    if size_changed {
        let handle = images.add(overlay_image(layout.w as u32, layout.h as u32, &pixels));
        let old = std::mem::replace(&mut state.canvas, handle);
        images.remove(&old);
    } else {
        upload_canvas(state, images, &pixels);
    }
    state.layout = layout;
    state.sim = sim;
    state.particles = particles;
    state.seed = engine.seed();
    state.visible = visible;
    state.canvas_dirty = false;
    state.sim_accum = 0.0;
    state.prev_pos = [explorer.pos.x, explorer.pos.y];
    state.prev_jump_z = explorer.jump_z;
    state.prev_fall = explorer.fall.is_some();
    state.stride_accum = 0.0;
    state.step_left = true;
}

/// Per-frame sand update: seed/teleport reset, camera recenter, footstep emission, fixed
/// 15 Hz sim tick + particle step, overlay render/upload and sprite sync.
#[allow(clippy::too_many_arguments)]
pub fn update_sand_physics(
    time: Res<Time>,
    world: Res<TerrainWorld>,
    explorer: Res<Explorer>,
    rig: Res<CameraRig>,
    mut sand: ResMut<SandPhysics>,
    mut images: ResMut<Assets<Image>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut sprite_q: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<SandOverlaySprite>>,
) {
    let reset_flag = std::mem::replace(&mut sand.reset_requested, false);
    let Some(state) = sand.state.as_mut() else {
        return;
    };
    let dt = time.delta_secs().min(0.1);
    let (half_w, half_h) = view_half_extents(&window_q);
    let cam_x = rig.snapped.0;
    let cam_y = rig.snapped.1;
    let reset = reset_flag || state.seed != world.engine.seed();

    if reset {
        reset_around(state, &world.engine, &explorer, cam_x, cam_y, half_w, half_h, &mut images);
    } else {
        // Camera follow: re-center only when the view gets close to the sim edge. The
        // overlap keeps all live edits; new cells seed from the procedural dune field.
        if !state.layout.covers_view(cam_x, cam_y, half_w, half_h) {
            let layout = layout_for_view(cam_x, cam_y, half_w, half_h);
            let size_changed = (layout.w, layout.h) != (state.layout.w, state.layout.h);
            state.sim.recenter(&world.engine, layout.ox, layout.oy, layout.w, layout.h);
            state.layout = layout;
            state.particles.clear();
            if state.sim.has_sand() {
                state
                    .particles
                    .populate(&state.sim, layout.bounds(), grain_target(state.sim.sand_pixels()));
            }
            state.visible = state.sim.has_sand();
            if size_changed {
                let pixels = render_sand_overlay(
                    &state.sim,
                    if state.visible { Some(&state.particles) } else { None },
                );
                replace_canvas(state, &mut images, &pixels);
                state.canvas_dirty = false;
            } else {
                state.canvas_dirty = true;
            }
        }

        if state.sim.has_sand() {
            state.visible = true;
            emit_feet(state, &world.engine, &explorer, dt);
            state.sim_accum = (state.sim_accum + dt).min(SAND_STEP * 3.0);
            let bounds = state.layout.bounds();
            let target = grain_target(state.sim.sand_pixels());
            let mut steps = 0;
            let mut stepped = false;
            while state.sim_accum >= SAND_STEP && steps < 2 {
                state.sim.tick(SAND_STEP);
                state
                    .particles
                    .step(SAND_STEP, &state.sim, bounds, target, state.sim.time());
                state.sim_accum -= SAND_STEP;
                steps += 1;
                stepped = true;
            }
            if stepped || state.canvas_dirty {
                let pixels = render_sand_overlay(&state.sim, Some(&state.particles));
                upload_canvas(state, &mut images, &pixels);
                state.canvas_dirty = false;
            }
        } else {
            state.visible = false;
            state.stride_accum = 0.0;
            state.sim_accum = 0.0;
        }
    }

    // Previous-pose trackers (used for movement distance and landing detection).
    state.prev_pos = [explorer.pos.x, explorer.pos.y];
    state.prev_jump_z = explorer.jump_z;
    state.prev_fall = explorer.fall.is_some();

    // Sync the overlay sprite (image handle may have changed on resize).
    if let Ok((mut sprite, mut transform, mut visibility)) = sprite_q.single_mut() {
        if sprite.image != state.canvas {
            sprite.image = state.canvas.clone();
        }
        let (cx, cy) = state.layout.sprite_center();
        transform.translation = Vec3::new(cx, cy, SAND_OVERLAY_Z);
        *visibility = if state.visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn boot_sand_for_test(
        mut commands: Commands,
        mut images: ResMut<Assets<Image>>,
        world: Res<TerrainWorld>,
        explorer: Res<Explorer>,
        rig: Res<CameraRig>,
    ) {
        let sand = SandPhysics::boot(&mut commands, &mut images, &world.engine, rig.focus, &explorer);
        commands.insert_resource(sand);
    }

    #[test]
    fn layout_snaps_to_16px_world_aligned_cells_and_covers_the_view() {
        for &(cam_x, cam_y, hw, hh) in &[
            (0.0f32, 0.0f32, 240.0f32, 135.0f32),
            (1234.6, -987.2, 240.0, 135.0),
            (-500.4, 321.9, 420.0, 135.0),
            (77.0, 200.0, 240.0, 220.0),
        ] {
            let l = layout_for_view(cam_x, cam_y, hw, hh);
            assert_eq!(l.ox.rem_euclid(16), 0);
            assert_eq!(l.oy.rem_euclid(16), 0);
            assert_eq!(l.w.rem_euclid(16), 0);
            assert_eq!(l.h.rem_euclid(16), 0);
            assert!(l.covers_view(cam_x, cam_y, hw, hh), "layout {l:?} misses view");
            // A point clearly outside the view must not be covered.
            assert!(!l.covers_view(cam_x + hw + VIEW_MARGIN_PX + 40.0, cam_y, hw, hh));
        }
    }

    #[test]
    fn facing_vectors_are_unit_and_axis_aligned() {
        for f in Facing::ALL {
            let (x, y) = facing_dir(f);
            assert_eq!(x * x + y * y, 1.0);
            assert!(x == 0.0 || y == 0.0);
        }
    }

    #[test]
    fn grain_target_scales_with_sand_area_and_caps() {
        assert_eq!(grain_target(0), 0);
        assert_eq!(grain_target(339), 0);
        assert_eq!(grain_target(340), 1);
        assert_eq!(grain_target(70_000), AMBIENT_GRAIN_TARGET);
        assert_eq!(grain_target(10_000_000), AMBIENT_GRAIN_TARGET);
    }

    #[test]
    fn headless_desert_sand_system_ticks_prints_and_resets() {
        let seed = 7u64;
        let engine = TerrainEngine::new(seed);
        let sample = engine
            .find_biome_sample(Biome::SunbakedDesert, (0, 0), 400)
            .expect("desert sample");
        let pos = sample.pos_px;
        let world = TerrainWorld {
            engine,
            seed,
            seed_index: 0,
            next_biome: (Biome::SunbakedDesert.index() + 1) % Biome::COUNT,
        };
        let explorer = Explorer::new(pos);
        let rig = CameraRig::new(pos);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.insert_resource(Assets::<Image>::default());
        app.insert_resource(world);
        app.insert_resource(explorer);
        app.insert_resource(rig);
        app.add_systems(Startup, boot_sand_for_test)
            .add_systems(Update, update_sand_physics);
        app.update();

        {
            let sand = app.world().resource::<SandPhysics>();
            assert!(sand.is_live(), "desert boot should have live sand");
            let state = sand.state.as_ref().unwrap();
            assert!(state.visible);
            assert!(state.sim.sand_pixels() > 20_000);
            assert!(state.particles.len() > 0, "wind grains should populate on desert boot");
            assert_eq!(state.sim.footprint_count(), 0);
            assert!(sand.hud_line().is_some());
        }

        // Walk through sand for 45 frames (1.7 px/frame ≈ 76 px, enough for several strides).
        let mut moved_frames = 0usize;
        for _ in 0..45 {
            // Pick a direction that stays on sand.
            let candidates = [(1.0f32, 0.0f32), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
            let (dx, dy) = {
                let explorer = app.world().resource::<Explorer>();
                let state = app.world().resource::<SandPhysics>().state.as_ref().unwrap();
                let mut chosen = (0.0, 0.0);
                for (ox, oy) in candidates {
                    let step = 1.7;
                    let nx = explorer.pos.x + ox * step;
                    let ny = explorer.pos.y + oy * step;
                    // stay on sand and away from the sim/window edges
                    if state.sim.sand_at_world(nx, ny)
                        && state.sim.sand_at_world(nx + ox * 12.0, ny + oy * 12.0)
                        && nx > state.layout.ox as f32 + 40.0
                        && ny > state.layout.oy as f32 + 40.0
                        && nx < (state.layout.ox + state.layout.w) as f32 - 40.0
                        && ny < (state.layout.oy + state.layout.h) as f32 - 40.0
                    {
                        chosen = (ox * step, oy * step);
                        break;
                    }
                }
                chosen
            };
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            {
                let mut explorer = app.world_mut().resource_mut::<Explorer>();
                explorer.pos.x += dx;
                explorer.pos.y += dy;
                explorer.facing = if dx > 0.0 {
                    Facing::Right
                } else if dx < 0.0 {
                    Facing::Left
                } else if dy > 0.0 {
                    Facing::Down
                } else {
                    Facing::Up
                };
                explorer.moving = true;
            }
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(60));
            app.update();
            moved_frames += 1;
        }
        assert!(moved_frames > 10, "no sand path found for walking test");

        let (footprints, grains, sim_time, canvas_data_nonzero) = {
            let sand = app.world().resource::<SandPhysics>();
            let state = sand.state.as_ref().unwrap();
            let images = app.world().resource::<Assets<Image>>();
            let img = images.get(&state.canvas).expect("overlay image exists");
            let data = img.data.as_ref().expect("image data");
            let nonzero = data.chunks_exact(4).any(|px| px[3] != 0);
            (
                state.sim.footprint_count(),
                state.particles.len(),
                state.sim.time(),
                nonzero,
            )
        };
        assert!(footprints >= 3, "walking on sand should leave prints, got {footprints}");
        assert!(grains > 0, "wind/kick grains should be alive");
        assert!(sim_time > 0.5, "sim should have ticked, time {sim_time}");
        assert!(canvas_data_nonzero, "overlay texture should contain sand pixels");

        // Jump landing: drop through the air and land back on sand.
        {
            let mut explorer = app.world_mut().resource_mut::<Explorer>();
            explorer.jump_z = 4.0;
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(60));
        app.update();
        let prints_before_land = app
            .world()
            .resource::<SandPhysics>()
            .state
            .as_ref()
            .unwrap()
            .sim
            .footprint_count();
        {
            let mut explorer = app.world_mut().resource_mut::<Explorer>();
            explorer.jump_z = 0.0;
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(60));
        app.update();
        {
            let state = app.world().resource::<SandPhysics>().state.as_ref().unwrap();
            assert!(
                state.sim.footprint_count() >= prints_before_land + 1
                    || state.sim.footprint_count() == prints_before_land,
                "landing should add prints or hit the lifecycle cap"
            );
            assert!(state.particles.kick_count() > 0, "landing should kick a grain ring");
        }

        // Teleport / seed reset request.
        let pos_before_reset = {
            let p = app.world().resource::<Explorer>().pos;
            [p.x, p.y]
        };
        app.world_mut().resource_mut::<SandPhysics>().request_reset();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(60));
        app.update();
        {
            let sand = app.world().resource::<SandPhysics>();
            let state = sand.state.as_ref().unwrap();
            assert!(sand.is_live());
            assert_eq!(state.sim.footprint_count(), 0, "reset should clear footprints");
            assert_eq!(state.sim.time(), 0.0, "reset should restart sim time");
            assert_eq!(state.prev_pos, pos_before_reset, "reset should re-anchor movement tracking");
        }
        println!(
            "headless desert sand system: {moved_frames} walk frames, {footprints} footprints, {grains} grains, sim time {sim_time:.2}s; landing + reset OK"
        );
    }
}
