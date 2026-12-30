use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::player_art;
use crate::world_fx::PlayerShadowOccluder;
use crate::water::{
    BEACH_SURGE_MAX_PX_PER_SEC, BEACH_WAVE_FREQ, BEACH_WAVE_SHOAL_POW, BEACH_WAVE_SPEED,
    COLOR_ABYSS, COLOR_DEEP, COLOR_FOAM, COLOR_MID, COLOR_SHALLOW, COLOR_SHOAL,
    CharReflectionUniform, CLICK_SPLASH_RADIUS, CLICK_SPLASH_STRENGTH, DRAG_WAKE_RADIUS,
    DRAG_WAKE_STRENGTH, FishStartleQueue, MAX_WADE_DEPTH, RIVER_FLOW_MAX_PX_PER_SEC,
    SplashBurstEvent, TileKind, VIEW_HEIGHT, VIEW_WIDTH, WaterCanvasSprite, WaterParticleQueue,
    WaterSceneKind, WaterSim, beach_shore_y,
};

const SPRITE_W: usize = 20;
const SPRITE_H: usize = 28;
/// Explorer cast-shadow silhouette fed to the world shadow mask (body height, footprint radius).
const PLAYER_SHADOW_BODY_HEIGHT: f32 = 24.0;
const PLAYER_SHADOW_FOOT_RADIUS: f32 = 7.0;

const WALK_SPEED_PX: f32 = 68.0;
const SPRINT_SPEED_PX: f32 = 104.0;
const SWIM_SPEED_MULT: f32 = 0.68;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WaterPosture {
    Dry,
    WadeAnkle,
    WadeKnee,
    WadeWaist,
    Swim,
}

#[inline]
pub fn classify_water_posture(depth: f32) -> WaterPosture {
    if depth <= 0.001 {
        WaterPosture::Dry
    } else if depth <= 0.14 {
        WaterPosture::WadeAnkle
    } else if depth <= 0.25 {
        WaterPosture::WadeKnee
    } else if depth <= MAX_WADE_DEPTH {
        WaterPosture::WadeWaist
    } else {
        WaterPosture::Swim
    }
}

#[inline]
fn water_speed_mult(posture: WaterPosture, depth: f32) -> f32 {
    match posture {
        WaterPosture::Dry => 1.0,
        WaterPosture::WadeAnkle => 0.86,
        WaterPosture::WadeKnee => 0.72,
        WaterPosture::WadeWaist => {
            let t = ((depth - 0.25) / (MAX_WADE_DEPTH - 0.25)).clamp(0.0, 1.0);
            0.66 - 0.11 * t
        }
        WaterPosture::Swim => SWIM_SPEED_MULT,
    }
}

#[inline]
fn depth_water_tint(depth: f32) -> [u8; 4] {
    if depth >= 0.74 {
        COLOR_ABYSS
    } else if depth >= 0.54 {
        COLOR_DEEP
    } else if depth >= 0.34 {
        COLOR_MID
    } else if depth >= 0.16 {
        COLOR_SHALLOW
    } else {
        COLOR_SHOAL
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Facing {
    Down,
    Up,
    Left,
    Right,
}

impl Facing {
    fn as_f32(self) -> f32 {
        match self {
            Facing::Down => 0.0,
            Facing::Up => 1.0,
            Facing::Left => 2.0,
            Facing::Right => 3.0,
        }
    }
}

#[derive(Resource)]
pub struct PlayerState {
    pub scene_revision: u64,
    pub pos: Vec2,
    pub prev_pos: Vec2,
    pub facing: Facing,
    pub walk_phase: f32,
    pub swim_phase: f32,
    pub idle_ripple_timer: f32,
    pub step_wake_accum: f32,
    pub trail_step_accum: f32,
    pub afterimage_timer: f32,
    pub step_left: bool,
    pub jump_z: f32,
    pub jump_vel: f32,
    pub was_in_water: bool,
    pub was_swimming: bool,
    pub wading: bool,
    pub swimming: bool,
    pub wade_depth: f32,
    pub sprinting: bool,
    pub image_handle: Handle<Image>,
}

#[derive(Resource)]
struct TrailAssets {
    px_tex: Handle<Image>,
    rng: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TrailKind {
    Dust,
    Afterimage,
}

#[derive(Component)]
struct MovementTrail {
    kind: TrailKind,
    view_pos: Vec2,
    z_height: f32,
    vel: Vec2,
    age: f32,
    lifetime: f32,
    base_color: Color,
}

#[derive(Component)]
pub struct PlayerSprite;

/// Grounded contact shadow that follows the explorer across the ground while the player
/// sprite itself lifts with jumps. Pre-drawn in three sizes (`player_art::shadow_frame`).
#[derive(Component)]
pub struct PlayerShadowSprite;

/// Contact-shadow image handles: 0 = grounded (18×6), 1 = mid-air (14×5), 2 = high air (10×4).
#[derive(Resource)]
struct PlayerShadowAssets {
    frames: [Handle<Image>; 3],
}

/// Contact-shadow size step for the explorer's jump/lift height in virtual pixels.
#[inline]
pub fn player_shadow_level(jump_z: f32) -> usize {
    if jump_z > 7.5 {
        2
    } else if jump_z > 2.5 {
        1
    } else {
        0
    }
}

/// A fully swimming explorer is mostly below the surface, where the water shader draws the
/// swimmer's scanline reflection and broken foam ring instead of a hard ground contact shadow.
#[inline]
pub fn player_shadow_hidden(swimming: bool) -> bool {
    swimming
}

/// Ground-anchored contact shadow position in the water canvas's local view coordinates
/// (whole virtual pixels, one pixel below the feet so it hugs the ground line).
#[inline]
fn player_shadow_local(view_pos: Vec2) -> Vec2 {
    Vec2::new(
        view_pos.x.round() - VIEW_WIDTH as f32 * 0.5,
        VIEW_HEIGHT as f32 * 0.5 - view_pos.y.round() - 1.0,
    )
}

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerShadowOccluder>();
        app.add_systems(PostStartup, spawn_player).add_systems(
            Update,
            (
                move_and_splash_player,
                render_player_sprite,
                render_player_shadow,
                update_movement_trails,
            )
                .chain(),
        );
    }
}

fn next_rand(rng: &mut u64) -> f32 {
    let mut x = *rng;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *rng = x;
    ((x >> 40) as f32) / ((1u64 << 24) as f32)
}

#[inline]
fn view_to_canvas_snapped(view_pos: Vec2, z_height: f32) -> Vec2 {
    Vec2::new(
        view_pos.x.round() - VIEW_WIDTH as f32 * 0.5,
        VIEW_HEIGHT as f32 * 0.5 - view_pos.y.round() + z_height.round(),
    )
}

fn make_nearest_image(width: u32, height: u32, pixels: &[u8], label: &'static str) -> Image {
    let mut img = Image::new(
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
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some(label.into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    img
}

fn spawn_player(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    sim: Res<WaterSim>,
    canvas_q: Query<Entity, With<WaterCanvasSprite>>,
) {
    let empty_px = vec![0u8; SPRITE_W * SPRITE_H * 4];
    let image_handle = images.add(make_nearest_image(
        SPRITE_W as u32,
        SPRITE_H as u32,
        &empty_px,
        "player_pixel_nearest",
    ));
    let px_tex = images.add(make_nearest_image(
        1,
        1,
        &[255, 255, 255, 255],
        "player_trail_px_nearest",
    ));
    // Grounded / mid-air / high-air contact shadows (shared soft shadow art, 18x6 / 14x5 / 10x4).
    let shadow_frames = [0u8, 1, 2].map(|level| {
        let art = player_art::shadow_frame(level);
        images.add(make_nearest_image(
            art.width,
            art.height,
            &art.pixels,
            "player_shadow_nearest",
        ))
    });

    let start_pos = sim.scene_kind.player_start();
    let state = PlayerState {
        scene_revision: sim.scene_revision,
        pos: start_pos,
        prev_pos: start_pos,
        facing: Facing::Right,
        walk_phase: 0.0,
        swim_phase: 0.0,
        idle_ripple_timer: 0.45,
        step_wake_accum: 0.0,
        trail_step_accum: 0.0,
        afterimage_timer: 0.0,
        step_left: false,
        jump_z: 0.0,
        jump_vel: 0.0,
        was_in_water: false,
        was_swimming: false,
        wading: false,
        swimming: false,
        wade_depth: 0.0,
        sprinting: false,
        image_handle: image_handle.clone(),
    };

    let local_x = start_pos.x.round() - VIEW_WIDTH as f32 * 0.5;
    let local_y = VIEW_HEIGHT as f32 * 0.5 - start_pos.y.round() + (SPRITE_H as f32 * 0.5);
    // Shadow sits at the explorer's feet (z 1.05): above fish/critters/water particles, below
    // the movement trails (1.1), afterimages (1.25) and the player sprite (1.5).
    let shadow_local = player_shadow_local(start_pos);
    let shadow_handle = shadow_frames[0].clone();
    if let Ok(canvas_entity) = canvas_q.single() {
        commands.entity(canvas_entity).with_children(|parent| {
            parent.spawn((
                PlayerShadowSprite,
                Sprite::from_image(shadow_handle.clone()),
                Transform::from_xyz(shadow_local.x, shadow_local.y, 1.05),
            ));
            parent.spawn((
                PlayerSprite,
                Sprite::from_image(image_handle),
                Transform::from_xyz(local_x, local_y, 1.5),
            ));
        });
    } else {
        commands.spawn((
            PlayerShadowSprite,
            Sprite::from_image(shadow_handle),
            Transform::from_xyz(shadow_local.x, shadow_local.y, 1.05),
        ));
        commands.spawn((
            PlayerSprite,
            Sprite::from_image(image_handle),
            Transform::from_xyz(local_x, local_y, 1.5),
        ));
    }

    commands.insert_resource(TrailAssets {
        px_tex,
        rng: 0x2A7F_9C31_5D8E_4B17,
    });
    commands.insert_resource(PlayerShadowAssets {
        frames: shadow_frames,
    });
    commands.insert_resource(state);
}

#[allow(clippy::too_many_arguments)]
fn move_and_splash_player(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut sim: ResMut<WaterSim>,
    mut player: ResMut<PlayerState>,
    mut trails: ResMut<TrailAssets>,
    mut char_refl: ResMut<CharReflectionUniform>,
    mut particle_q: ResMut<WaterParticleQueue>,
    mut startle_q: ResMut<FishStartleQueue>,
    canvas_q: Query<Entity, With<WaterCanvasSprite>>,
) {
    let dt = time.delta_secs().min(0.05);
    if player.scene_revision != sim.scene_revision {
        let start = sim.scene_kind.player_start();
        player.scene_revision = sim.scene_revision;
        player.pos = start;
        player.prev_pos = start;
        player.jump_z = 0.0;
        player.jump_vel = 0.0;
        player.wading = false;
        player.swimming = false;
        player.was_in_water = false;
        player.was_swimming = false;
        player.wade_depth = 0.0;
        player.swim_phase = 0.0;
    }
    let mut dir = Vec2::ZERO;

    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        dir.x -= 1.0;
    }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        dir.x += 1.0;
    }
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        dir.y -= 1.0;
    }
    if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
        dir.y += 1.0;
    }

    if dir.length_squared() > 0.0 {
        dir = dir.normalize();
        if dir.x.abs() >= dir.y.abs() {
            player.facing = if dir.x < 0.0 {
                Facing::Left
            } else {
                Facing::Right
            };
        } else {
            player.facing = if dir.y < 0.0 {
                Facing::Up
            } else {
                Facing::Down
            };
        }
    }

    let sprinting = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    player.sprinting = sprinting;
    let wade_d = sim.wading_depth(player.pos.x, player.pos.y);
    let posture_now = classify_water_posture(wade_d);
    let in_water_now = posture_now != WaterPosture::Dry && player.jump_z <= 0.5;
    let swimming_now = posture_now == WaterPosture::Swim && player.jump_z <= 0.5;

    let mut speed = if sprinting {
        SPRINT_SPEED_PX
    } else {
        WALK_SPEED_PX
    };
    if in_water_now {
        speed *= water_speed_mult(posture_now, wade_d);
    }

    player.prev_pos = player.pos;
    let mut step = Vec2::new(dir.x * speed * dt, dir.y * speed * 0.72 * dt);
    if in_water_now && sim.scene_kind == WaterSceneKind::River {
        let (fx, fy, fspd) = sim.sample_flow_view(player.pos.x, player.pos.y);
        if fspd > 0.05 {
            // Current push grows with water depth: gentle ankle tug -> strong swim drift!
            let push_factor = if swimming_now {
                0.56
            } else {
                0.18 + 0.28 * (wade_d / MAX_WADE_DEPTH).clamp(0.0, 1.0)
            };
            let push = RIVER_FLOW_MAX_PX_PER_SEC * push_factor * dt;
            step.x += fx * push;
            step.y += fy * push * 0.72;
        }
    } else if in_water_now && sim.scene_kind == WaterSceneKind::Beach {
        let (fx, fy, exposure) = sim.sample_flow_view(player.pos.x, player.pos.y);
        if exposure > 0.18 {
            // Rhythmic shoreward surge / backwash tug locked 1:1 to the primary shader roller phase
            let dist_s = (player.pos.y - beach_shore_y(player.pos.x)).max(0.0);
            let phase = sim.elapsed * BEACH_WAVE_SPEED
                + dist_s.powf(BEACH_WAVE_SHOAL_POW) * BEACH_WAVE_FREQ;
            // Sharper forward crest surge, gentler receding backwash
            let s = phase.sin();
            let surge = if s > 0.0 { s.powf(0.85) } else { s * 0.65 };
            let depth_scale = if swimming_now {
                0.65
            } else {
                0.24 + 0.36 * (wade_d / MAX_WADE_DEPTH).clamp(0.0, 1.0)
            };
            let push = BEACH_SURGE_MAX_PX_PER_SEC * exposure * depth_scale * surge * dt;
            step.x += fx * push;
            step.y += fy * push * 0.72;
        }
    }

    let mut moved_dist = 0.0_f32;
    if step.x.abs() > 0.0 {
        let nx = player.pos.x + step.x;
        if sim.can_player_enter(nx, player.pos.y) {
            moved_dist += step.x.abs();
            player.pos.x = nx;
        }
    }
    if step.y.abs() > 0.0 {
        let ny = player.pos.y + step.y;
        if sim.can_player_enter(player.pos.x, ny) {
            moved_dist += step.y.abs();
            player.pos.y = ny;
        }
    }

    let move_vec = player.pos - player.prev_pos;
    let move_dir = if move_vec.length_squared() > 0.001 {
        move_vec.normalize()
    } else {
        Vec2::X
    };
    let perp = Vec2::new(-move_dir.y, move_dir.x);

    if moved_dist > 0.0 {
        player.walk_phase += dt * if sprinting { 14.0 } else { 9.5 };
        if swimming_now {
            player.swim_phase += dt * if sprinting { 9.8 } else { 6.2 };
        }
    } else {
        player.walk_phase = 0.0;
        if swimming_now {
            // Slow gentle treading stroke when idling in deep water
            player.swim_phase += dt * 2.1;
        }
    }

    if keys.just_pressed(KeyCode::Space) && player.jump_z <= 0.01 {
        player.jump_vel = if swimming_now { 48.0 } else { 78.0 };
    }
    let was_airborne = player.jump_z > 0.0;
    if player.jump_z > 0.0 || player.jump_vel > 0.0 {
        player.jump_z += player.jump_vel * dt;
        player.jump_vel -= 250.0 * dt;
        if player.jump_z <= 0.0 {
            player.jump_z = 0.0;
            player.jump_vel = 0.0;
        }
    }
    let just_landed = was_airborne && player.jump_z == 0.0;

    let new_wade_d = sim.wading_depth(player.pos.x, player.pos.y);
    let new_posture = classify_water_posture(new_wade_d);
    let in_water_after = new_posture != WaterPosture::Dry && player.jump_z <= 2.0;
    player.swimming = new_posture == WaterPosture::Swim && player.jump_z <= 2.0;
    player.wading = in_water_after && !player.swimming;
    player.wade_depth = if in_water_after { new_wade_d } else { 0.0 };

    // Sample ground tile beneath player feet for context-aware pixel trails
    let ix = player.pos.x.round() as i32;
    let iy = player.pos.y.round() as i32;
    let tile_kind = if sim.in_view_bounds(ix, iy) {
        sim.view_kinds[sim.vidx(ix as usize, iy as usize)]
    } else {
        TileKind::Grass
    };

    // Clean, cohesive wading/swimming wake: smooth PDE furrow behind ankles or shoulders so the
    // wave solver radiates a silky V-wake without choppy canceling spikes or popping circle rings!
    if in_water_after {
        if moved_dist > 0.12 {
            let wake_rad = if player.swimming {
                DRAG_WAKE_RADIUS * 1.12
            } else {
                DRAG_WAKE_RADIUS * (0.78 + 0.25 * (new_wade_d / MAX_WADE_DEPTH).clamp(0.0, 1.0))
            };
            let wake_str = if player.swimming {
                if sprinting {
                    DRAG_WAKE_STRENGTH * 0.64
                } else {
                    DRAG_WAKE_STRENGTH * 0.44
                }
            } else if sprinting {
                DRAG_WAKE_STRENGTH * 0.48
            } else {
                DRAG_WAKE_STRENGTH * 0.30
            };
            let trail_start = player.prev_pos - move_dir * 1.0;
            let trail_end = player.pos - move_dir * 1.0;
            let (px0, py0) = sim.view_to_sim(trail_start.x, trail_start.y);
            let (px1, py1) = sim.view_to_sim(trail_end.x, trail_end.y);
            sim.inject_wake_segment(
                px0.round() as i32,
                py0.round() as i32,
                px1.round() as i32,
                py1.round() as i32,
                wake_rad,
                wake_str,
            );
        } else if player.swimming {
            // Subtle rhythmic treading ripples when floating in deep water
            player.idle_ripple_timer -= dt;
            if player.idle_ripple_timer <= 0.0 {
                player.idle_ripple_timer = 0.65;
                sim.inject_disturbance_view(
                    player.pos.x,
                    player.pos.y - 1.0,
                    CLICK_SPLASH_RADIUS * 0.56,
                    CLICK_SPLASH_STRENGTH * 0.20,
                );
            }
        }

        if !player.was_in_water {
            sim.inject_disturbance_view(
                player.pos.x,
                player.pos.y,
                CLICK_SPLASH_RADIUS * 0.68,
                CLICK_SPLASH_STRENGTH * 0.46,
            );
            particle_q.bursts.push(SplashBurstEvent {
                view_x: player.pos.x,
                view_y: player.pos.y,
                count: 4,
                speed: 24.0,
                ring_scale: 0.0,
            });
        } else if player.swimming && !player.was_swimming {
            // Buoyant push-off ripple when transitioning from waist-deep wade into swimming
            sim.inject_disturbance_view(
                player.pos.x,
                player.pos.y,
                CLICK_SPLASH_RADIUS * 0.90,
                CLICK_SPLASH_STRENGTH * 0.58,
            );
            particle_q.bursts.push(SplashBurstEvent {
                view_x: player.pos.x,
                view_y: player.pos.y,
                count: 6,
                speed: 28.0,
                ring_scale: 0.0,
            });
        }
        if just_landed {
            sim.inject_disturbance_view(
                player.pos.x,
                player.pos.y,
                CLICK_SPLASH_RADIUS * 1.25,
                CLICK_SPLASH_STRENGTH * 1.35,
            );
            particle_q.bursts.push(SplashBurstEvent {
                view_x: player.pos.x,
                view_y: player.pos.y,
                count: 12,
                speed: 48.0,
                ring_scale: 0.0,
            });
            startle_q.events.push((player.pos.x, player.pos.y, 78.0));
        }
        player.step_wake_accum = 0.0;
    } else {
        player.step_wake_accum = 0.0;
    }

    // Spawn crisp pixel movement trails (footprints on sand, wake foam on water, dust on grass, afterimages on sprint/jump!)
    if let Ok(canvas) = canvas_q.single() {
        let px_tex = trails.px_tex.clone();
        let player_tex = player.image_handle.clone();
        let rng = &mut trails.rng;

        // 1. Step-based ground / water trails
        if moved_dist > 0.0 && player.jump_z <= 0.5 {
            player.trail_step_accum += moved_dist;
            let interval = if player.swimming {
                if sprinting { 3.5 } else { 4.8 }
            } else if player.wading {
                if sprinting { 4.0 } else { 5.5 }
            } else if sprinting {
                5.5
            } else {
                7.5
            };
            if player.trail_step_accum >= interval {
                player.trail_step_accum = 0.0;
                player.step_left = !player.step_left;
                let side_sign = if player.step_left { -1.0 } else { 1.0 };
                let foot_pos = player.pos + perp * (side_sign * 2.5) - move_dir * 1.5;

                commands.entity(canvas).with_children(|parent| {
                    if in_water_after {
                        // Wading/swimming wake foam, crests and spray are emitted by
                        // WaterParticlesPlugin (`track_player_fx` -> `emit_wake_step`) on its
                        // pooled pixel-sprite atlas, so no per-step trail entities are spawned here.
                    } else if matches!(tile_kind, TileKind::DrySand | TileKind::WetSand) {
                        // Shaped boot prints, wet-sand darkening and kicked sand grains are
                        // emitted by WaterParticlesPlugin (`track_player_fx` -> `emit_footprint`)
                        // on its pooled pixel-sprite atlas.
                    } else {
                        // Crisp pixel grass/dust puffs kicked up while walking or sprinting on land
                        let puffs = if sprinting { 2 } else { 1 };
                        for _ in 0..puffs {
                            let jx = (next_rand(rng) - 0.5) * 4.0;
                            let jy = (next_rand(rng) - 0.5) * 2.0;
                            let d_pos = foot_pos + Vec2::new(jx, jy);
                            let c = if tile_kind == TileKind::Grass {
                                Color::srgb_u8(194, 224, 152)
                            } else {
                                Color::srgb_u8(216, 206, 178)
                            };
                            let sp = view_to_canvas_snapped(d_pos, 1.0);
                            parent.spawn((
                                MovementTrail {
                                    kind: TrailKind::Dust,
                                    view_pos: d_pos,
                                    z_height: 1.0,
                                    vel: Vec2::new(
                                        -move_dir.x * 6.0 + (next_rand(rng) - 0.5) * 8.0,
                                        -move_dir.y * 4.0 + (next_rand(rng) - 0.5) * 4.0,
                                    ),
                                    age: 0.0,
                                    lifetime: 0.34 + next_rand(rng) * 0.14,
                                    base_color: c,
                                },
                                Sprite {
                                    image: px_tex.clone(),
                                    color: c,
                                    ..default()
                                },
                                Transform::from_xyz(sp.x, sp.y, 1.1)
                                    .with_scale(Vec3::splat(if sprinting { 2.0 } else { 1.0 })),
                            ));
                        }
                    }
                });
            }
        } else {
            player.trail_step_accum = 0.0;
        }

        // 2. Landing dust burst on dry land / sand
        if just_landed && !in_water_after {
            commands.entity(canvas).with_children(|parent| {
                for i in 0..6 {
                    let ang = (i as f32 / 6.0) * std::f32::consts::TAU;
                    let d_pos = player.pos + Vec2::new(ang.cos() * 4.0, ang.sin() * 2.0);
                    let c = if matches!(tile_kind, TileKind::DrySand | TileKind::WetSand) {
                        Color::srgb_u8(242, 214, 152)
                    } else {
                        Color::srgb_u8(210, 232, 182)
                    };
                    let sp = view_to_canvas_snapped(d_pos, 1.0);
                    parent.spawn((
                        MovementTrail {
                            kind: TrailKind::Dust,
                            view_pos: d_pos,
                            z_height: 1.0,
                            vel: Vec2::new(ang.cos() * 14.0, ang.sin() * 8.0),
                            age: 0.0,
                            lifetime: 0.32,
                            base_color: c,
                        },
                        Sprite {
                            image: px_tex.clone(),
                            color: c,
                            ..default()
                        },
                        Transform::from_xyz(sp.x, sp.y, 1.1).with_scale(Vec3::splat(2.0)),
                    ));
                }
            });
        }

        // 3. Crisp retro afterimage silhouettes when sprinting or airborne!
        player.afterimage_timer -= dt;
        let show_afterimage = (sprinting && moved_dist > 0.25) || player.jump_z > 1.5;
        if show_afterimage && player.afterimage_timer <= 0.0 {
            player.afterimage_timer = 0.085;
            let tint = if in_water_after {
                Color::srgba(0.58, 0.94, 0.86, 0.50)
            } else {
                Color::srgba(0.76, 0.96, 0.88, 0.42)
            };
            let sp = view_to_canvas_snapped(player.pos, SPRITE_H as f32 * 0.5 + player.jump_z);
            commands.entity(canvas).with_children(|parent| {
                parent.spawn((
                    MovementTrail {
                        kind: TrailKind::Afterimage,
                        view_pos: player.pos,
                        z_height: SPRITE_H as f32 * 0.5 + player.jump_z,
                        vel: Vec2::ZERO,
                        age: 0.0,
                        lifetime: 0.24,
                        base_color: tint,
                    },
                    Sprite {
                        image: player_tex.clone(),
                        color: tint,
                        ..default()
                    },
                    Transform::from_xyz(sp.x, sp.y, 1.25),
                ));
            });
        }
    }

    player.was_in_water = in_water_after;
    player.was_swimming = player.swimming;

    let bob_px = if player.swimming && player.jump_z == 0.0 {
        if player.swim_phase.sin() > 0.35 { 1.0 } else { 0.0 }
    } else if moved_dist > 0.0 && player.jump_z == 0.0 {
        (player.walk_phase * 2.0).sin().abs().round()
    } else {
        0.0
    };

    char_refl.view_x = player.pos.x;
    char_refl.view_y = player.pos.y;
    char_refl.wading = in_water_after;
    char_refl.wade_depth = if in_water_after { player.wade_depth } else { 0.0 };
    char_refl.facing = player.facing.as_f32();
    char_refl.bob_px = bob_px;
    char_refl.walk_phase = player.walk_phase;
    char_refl.jump_height = player.jump_z;
}

fn update_movement_trails(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut MovementTrail, &mut Transform, &mut Sprite)>,
) {
    let dt = time.delta_secs().min(0.05);

    for (entity, mut tr, mut tf, mut sprite) in &mut q {
        tr.age += dt;
        if tr.age >= tr.lifetime {
            commands.entity(entity).despawn();
            continue;
        }
        let t_norm = tr.age / tr.lifetime;

        match tr.kind {
            TrailKind::Dust => {
                let vel = tr.vel;
                tr.view_pos += vel * dt;
                tr.z_height += 6.0 * dt;
                tr.vel *= 1.0 - 3.2 * dt;
                if t_norm > 0.5 {
                    tf.scale = Vec3::splat(1.0);
                }
                let mut c = tr.base_color.to_srgba();
                c.alpha = if t_norm < 0.65 { 0.90 } else { 0.50 };
                sprite.color = Color::Srgba(c);
            }
            TrailKind::Afterimage => {
                let mut c = tr.base_color.to_srgba();
                c.alpha = tr.base_color.to_srgba().alpha * (1.0 - (t_norm * 3.0).floor() / 3.0);
                sprite.color = Color::Srgba(c);
            }
        }

        let sp = view_to_canvas_snapped(tr.view_pos, tr.z_height);
        tf.translation.x = sp.x;
        tf.translation.y = sp.y;
    }
}

fn render_player_shadow(
    player: Res<PlayerState>,
    assets: Res<PlayerShadowAssets>,
    mut occluder: ResMut<PlayerShadowOccluder>,
    mut shadow_q: Query<(&mut Transform, &mut Sprite, &mut Visibility), With<PlayerShadowSprite>>,
) {
    let hidden = player_shadow_hidden(player.swimming);
    // Feed the explorer's silhouette into the offscreen world shadow mask so the player casts
    // the same sun/moon-driven soft dithered shadow as trees and rocks. While swimming the
    // occluder is switched off and the water shader draws the swimmer reflection/ring instead.
    if hidden {
        occluder.height = 0.0;
        occluder.radius = 0.0;
    } else {
        occluder.x = player.pos.x;
        occluder.y = player.pos.y;
        occluder.height = PLAYER_SHADOW_BODY_HEIGHT;
        occluder.radius = PLAYER_SHADOW_FOOT_RADIUS;
    }

    let Ok((mut tf, mut sprite, mut vis)) = shadow_q.single_mut() else {
        return;
    };
    // The contact sprite stays below the explorer as a close grounding shadow (and as the
    // fallback when world FX is toggled off); it hides while swimming.
    *vis = if hidden {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    // The contact shadow stays glued to the ground under the explorer and never lifts with
    // the jump; it only steps down through the pre-drawn sizes as the jump height grows.
    let local = player_shadow_local(player.pos);
    tf.translation.x = local.x;
    tf.translation.y = local.y;
    let level = player_shadow_level(player.jump_z.max(0.0));
    let handle = &assets.frames[level];
    if sprite.image != *handle {
        sprite.image = handle.clone();
    }
}

fn render_player_sprite(
    time: Res<Time>,
    player: Res<PlayerState>,
    mut images: ResMut<Assets<Image>>,
    mut sprite_q: Query<&mut Transform, With<PlayerSprite>>,
) {
    if let Ok(mut tf) = sprite_q.single_mut() {
        let local_x = player.pos.x.round() - VIEW_WIDTH as f32 * 0.5;
        let local_y = VIEW_HEIGHT as f32 * 0.5 - player.pos.y.round() + (SPRITE_H as f32 * 0.5)
            + player.jump_z.round();
        tf.translation.x = local_x;
        tf.translation.y = local_y;
    }

    let Some(mut img) = images.get_mut(&player.image_handle) else { return };
    let Some(data) = img.data.as_mut() else { return };

    draw_character_pixels(
        data,
        player.facing,
        player.walk_phase,
        player.swim_phase,
        player.wading,
        player.swimming,
        player.wade_depth,
        player.jump_z > 0.8,
        time.elapsed_secs(),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_character_pixels(
    rgba: &mut [u8],
    facing: Facing,
    walk_phase: f32,
    swim_phase: f32,
    wading: bool,
    swimming: bool,
    wade_depth: f32,
    airborne: bool,
    elapsed: f32,
) {
    rgba.fill(0);

    const OUTLINE: [u8; 4] = [24, 28, 38, 255];
    const HOOD_HI: [u8; 4] = [110, 192, 108, 255];
    const HOOD_MID: [u8; 4] = [66, 140, 86, 255];
    const HOOD_DARK: [u8; 4] = [38, 92, 62, 255];
    const SKIN: [u8; 4] = [242, 202, 166, 255];
    const SKIN_SHAD: [u8; 4] = [202, 156, 124, 255];
    const HAIR: [u8; 4] = [128, 80, 48, 255];
    const EYE: [u8; 4] = [32, 32, 46, 255];
    const TUNIC: [u8; 4] = [232, 180, 96, 255];
    const SATCHEL: [u8; 4] = [132, 82, 48, 255];
    const BOOT_HI: [u8; 4] = [106, 68, 44, 255];
    const BOOT: [u8; 4] = [74, 46, 30, 255];
    const SHADOW: [u8; 4] = [18, 32, 44, 110];

    let blend_px = |src: [u8; 4], tint: [u8; 4], alpha: f32, out_a: u8| -> [u8; 4] {
        [
            (src[0] as f32 * (1.0 - alpha) + tint[0] as f32 * alpha).round() as u8,
            (src[1] as f32 * (1.0 - alpha) + tint[1] as f32 * alpha).round() as u8,
            (src[2] as f32 * (1.0 - alpha) + tint[2] as f32 * alpha).round() as u8,
            out_a,
        ]
    };

    let set_px = |buf: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
        if x >= 0 && y >= 0 && (x as usize) < SPRITE_W && (y as usize) < SPRITE_H {
            let idx = (y as usize * SPRITE_W + x as usize) * 4;
            buf[idx..idx + 4].copy_from_slice(&c);
        }
    };

    let draw_face = |buf: &mut [u8], y0: i32| match facing {
        Facing::Down => {
            for fy in 4..=9 {
                for fx in 6..=13 {
                    let c = if fy == 4 {
                        HAIR
                    } else if fy == 5 {
                        SKIN_SHAD
                    } else {
                        SKIN
                    };
                    set_px(buf, fx, y0 + fy, c);
                }
            }
            set_px(buf, 8, y0 + 7, EYE);
            set_px(buf, 11, y0 + 7, EYE);
        }
        Facing::Up => {
            for fy in 6..=11 {
                set_px(buf, 9, y0 + fy, HOOD_DARK);
                set_px(buf, 10, y0 + fy, HOOD_DARK);
            }
        }
        Facing::Left => {
            for fy in 4..=9 {
                for fx in 5..=9 {
                    let c = if fy == 4 || fx == 9 {
                        HAIR
                    } else if fy == 5 {
                        SKIN_SHAD
                    } else {
                        SKIN
                    };
                    set_px(buf, fx, y0 + fy, c);
                }
            }
            set_px(buf, 6, y0 + 7, EYE);
        }
        Facing::Right => {
            for fy in 4..=9 {
                for fx in 10..=14 {
                    let c = if fy == 4 || fx == 10 {
                        HAIR
                    } else if fy == 5 {
                        SKIN_SHAD
                    } else {
                        SKIN
                    };
                    set_px(buf, fx, y0 + fy, c);
                }
            }
            set_px(buf, 13, y0 + 7, EYE);
        }
    };

    // --- Deep-Water Swimming Pose (head + hood + shoulders + animated sweeping arms) ---
    if swimming && !airborne {
        let moving = walk_phase > 0.0;
        let bob = if swim_phase.sin() > 0.35 { -1 } else { 0 };
        let wl = 20_i32;
        let y0 = 8 + bob;
        let water_tint = depth_water_tint(wade_depth);
        let foam_tint: [u8; 4] = [COLOR_FOAM[0], COLOR_FOAM[1], COLOR_FOAM[2], 225];
        let aqua_tint: [u8; 4] = [COLOR_SHOAL[0], COLOR_SHOAL[1], COLOR_SHOAL[2], 200];

        // 1. Faint submerged torso/kick silhouette visible beneath the clear surface
        let kick_sway = if swim_phase.sin() > 0.25 {
            1
        } else if swim_phase.sin() < -0.25 {
            -1
        } else {
            0
        };
        for sy in (wl + 1)..=24 {
            let depth_below = sy - wl;
            let row_w = if depth_below <= 2 { 5 } else { 4 };
            let sway = if depth_below >= 3 { kick_sway } else { 0 };
            let out_a = (130 - depth_below * 22).max(56) as u8;
            for x in (10 - row_w + sway)..(10 + row_w + sway) {
                let c = blend_px(HOOD_DARK, water_tint, 0.65, out_a);
                set_px(rgba, x, sy, c);
            }
        }

        // 2. Animated sweeping arms breaking the waterline
        let stroke = if moving { swim_phase.sin() } else { 0.0 };
        let reach_dx = if moving {
            if stroke > 0.35 {
                2
            } else if stroke < -0.35 {
                1
            } else {
                2
            }
        } else if (elapsed * 2.8).sin() > 0.25 {
            1
        } else {
            0
        };
        let arm_y_l = wl - 2 + if moving && swim_phase.cos() > 0.25 { -1 } else { 1 };
        let arm_y_r = wl - 2 + if moving && swim_phase.cos() < -0.25 { -1 } else { 1 };

        // Left & right arms (clear sleeve + skin hand + spray fleck extending past shoulders)
        let lx = 2 - reach_dx.min(1);
        let rx = 17 + reach_dx.min(1);
        for (ax, ay, side) in [(lx, arm_y_l, -1), (rx, arm_y_r, 1)] {
            set_px(rgba, ax - side * 2, ay, HOOD_MID);
            set_px(rgba, ax - side, ay, HOOD_HI);
            set_px(rgba, ax - side, ay - 1, OUTLINE);
            set_px(rgba, ax, ay, SKIN);
            set_px(rgba, ax, ay - 1, OUTLINE);
            set_px(rgba, ax, ay + 1, aqua_tint);
            if moving {
                set_px(rgba, ax + side, ay, foam_tint);
            }
        }

        // 3. Buoyant hooded head & rounded shoulders sitting cleanly above the waterline
        for dy in 0..=12 {
            let (x_min, x_max) = match dy {
                0 => (7, 12),
                1 => (6, 13),
                2..=4 => (5, 14),
                5..=9 => (4, 15),
                10..=11 => (3, 16),
                _ => (4, 15),
            };
            let py = y0 + dy;
            if py > wl {
                continue;
            }
            for x in x_min..=x_max {
                let is_edge = x == x_min || x == x_max || dy == 0;
                let col = if is_edge {
                    OUTLINE
                } else if dy <= 4 || (x <= 7 && dy <= 10) {
                    HOOD_HI
                } else if x >= 13 || dy >= 11 {
                    HOOD_DARK
                } else {
                    HOOD_MID
                };
                set_px(rgba, x, py, col);
            }
        }
        draw_face(rgba, y0);

        // 4. Curved broken bow-wave & foam collar hugging the swimmer's chest/shoulders
        let bow_bias = match facing {
            Facing::Down => 0,
            Facing::Up => 0,
            Facing::Left => -1,
            Facing::Right => 1,
        };
        for x in 3_i32..=16 {
            let dist_c = (x - 9).abs().min((x - 10).abs());
            let curve_y = if dist_c >= 5 { wl - 1 } else { wl };
            let phase_gap = (x + (elapsed * 4.0) as i32) % 5 == 0;
            if phase_gap && dist_c < 5 {
                continue;
            }
            let is_bow = (facing == Facing::Down && dist_c <= 3)
                || (facing == Facing::Left && x <= 7)
                || (facing == Facing::Right && x >= 12)
                || dist_c == 5;
            let c = if is_bow { foam_tint } else { aqua_tint };
            set_px(rgba, x + bow_bias.clamp(-1, 1), curve_y, c);
        }
        return;
    }

    // --- Dry Land & Depth-Progressive Wading Pose ---
    let posture = if wading {
        classify_water_posture(wade_depth)
    } else {
        WaterPosture::Dry
    };
    let (sink_y, submerge_px) = match posture {
        WaterPosture::Dry => (0, 0),
        WaterPosture::WadeAnkle => (0, 3),
        WaterPosture::WadeKnee => (1, 5),
        WaterPosture::WadeWaist => (2, 8),
        WaterPosture::Swim => (2, 8),
    };

    let bob = if walk_phase > 0.0 && !airborne {
        if (walk_phase * 2.0).sin() > 0.0 { -1 } else { 0 }
    } else {
        0
    };
    let stride = if walk_phase > 0.0 {
        let s = walk_phase.sin();
        if s > 0.35 {
            1
        } else if s < -0.35 {
            -1
        } else {
            0
        }
    } else {
        0
    };

    if !wading && !airborne {
        for sx in 6..=13 {
            set_px(rgba, sx, 25, SHADOW);
            if (7..=12).contains(&sx) {
                set_px(rgba, sx, 26, SHADOW);
            }
        }
    }

    let left_leg_dy = if stride == 1 { -1 } else { 0 };
    let right_leg_dy = if stride == -1 { -1 } else { 0 };

    let phase = (elapsed * 4.2).sin();
    let bob_wl = if phase > 0.55 { 1 } else { 0 };
    let waterline_y = (25 - submerge_px + bob_wl).clamp(16, 23);
    let local_tint = depth_water_tint(wade_depth);

    // Helper: applies gentle 1px horizontal water wobble + progressive translucency under waterline
    let submerge_px_style = |base: [u8; 4], py: i32| -> (i32, [u8; 4]) {
        let deep_sub = py - waterline_y;
        let wobble_x = if deep_sub >= 1 && ((py + (elapsed * 3.8) as i32) & 1) == 0 {
            1
        } else {
            0
        };
        let tint = if deep_sub >= 3 {
            local_tint
        } else if deep_sub >= 1 {
            blend_px(COLOR_SHALLOW, local_tint, 0.45, 255)
        } else {
            COLOR_SHOAL
        };
        let mix_a = (0.48 + deep_sub as f32 * 0.09).clamp(0.48, 0.80);
        let out_a = (196 - deep_sub * 22).clamp(96, 196) as u8;
        (wobble_x, blend_px(base, tint, mix_a, out_a))
    };

    // Boots / legs (sink smoothly downward as water deepens)
    for (lx, ldy) in [(6, left_leg_dy), (11, right_leg_dy)] {
        for by in 21..=24 {
            for bx in lx..=(lx + 2) {
                let is_edge = bx == lx || bx == lx + 2 || by == 21 || by == 24;
                let base_col = if is_edge {
                    OUTLINE
                } else if by == 22 {
                    BOOT_HI
                } else {
                    BOOT
                };
                let py = by + ldy + sink_y;
                if wading && py >= waterline_y {
                    let (wx, col) = submerge_px_style(base_col, py);
                    set_px(rgba, bx + wx, py, col);
                } else {
                    set_px(rgba, bx, py, base_col);
                }
            }
        }
    }

    // Cloak, torso, hood
    let y0 = 2 + bob + sink_y;
    for dy in 0..=18 {
        let (x_min, x_max) = match dy {
            0 => (7, 12),
            1 => (6, 13),
            2..=4 => (5, 14),
            5..=10 => (4, 15),
            11..=16 => (3, 16),
            _ => (4, 15),
        };
        let py = y0 + dy;
        for x in x_min..=x_max {
            let is_edge = x == x_min || x == x_max || dy == 0 || dy == 18;
            let mut col = if is_edge {
                OUTLINE
            } else if dy <= 4 || (x <= 7 && dy <= 12) {
                HOOD_HI
            } else if dy >= 15 || x >= 13 {
                HOOD_DARK
            } else {
                HOOD_MID
            };
            if !is_edge && dy == 13 {
                col = SATCHEL;
            } else if !is_edge && dy == 14 && (8..=11).contains(&x) && facing != Facing::Up {
                col = TUNIC;
            }
            if wading && py >= waterline_y {
                let (wx, sub_col) = submerge_px_style(col, py);
                set_px(rgba, x + wx, py, sub_col);
            } else {
                set_px(rgba, x, py, col);
            }
        }
    }

    draw_face(rgba, y0);

    // Subtle hugged waterline meniscus (individual boot rims when ankle-deep; curved waist ring when deeper)
    if wading {
        let foam_tint: [u8; 4] = [COLOR_FOAM[0], COLOR_FOAM[1], COLOR_FOAM[2], 215];
        let aqua_tint: [u8; 4] = [COLOR_SHOAL[0], COLOR_SHOAL[1], COLOR_SHOAL[2], 195];
        if posture == WaterPosture::WadeAnkle {
            for x in 5..=8 {
                set_px(rgba, x, waterline_y, if x == 7 { foam_tint } else { aqua_tint });
            }
            for x in 11..=14 {
                set_px(rgba, x, waterline_y, if x == 12 { foam_tint } else { aqua_tint });
            }
            if walk_phase > 0.0 && (walk_phase * 2.0).sin() > 0.0 {
                set_px(rgba, 9, waterline_y, aqua_tint);
                set_px(rgba, 10, waterline_y, aqua_tint);
            }
        } else {
            // Knee / Waist-deep: crisp broken curved meniscus wrapping the lower cloak
            for x in 3_i32..=16 {
                let dist_c = (x - 9).abs().min((x - 10).abs());
                let wy = if dist_c >= 5 { waterline_y - 1 } else { waterline_y };
                if (x + (elapsed * 3.0) as i32) % 5 == 0 && dist_c < 5 {
                    continue;
                }
                let c = if dist_c >= 5 {
                    aqua_tint
                } else {
                    foam_tint
                };
                set_px(rgba, x, wy, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_shadow_steps_with_jump_height_and_hides_while_swimming() {
        assert_eq!(player_shadow_level(0.0), 0);
        assert_eq!(player_shadow_level(2.5), 0);
        assert_eq!(player_shadow_level(2.6), 1);
        assert_eq!(player_shadow_level(7.5), 1);
        assert_eq!(player_shadow_level(7.6), 2);
        assert_eq!(player_shadow_level(30.0), 2);
        assert!(!player_shadow_hidden(false));
        assert!(player_shadow_hidden(true));

        // Grounded shadow stays under the feet and snaps to whole virtual pixels, one pixel
        // below the ground line (same anchor as the sprite's bottom edge).
        let at = |x: f32, y: f32| player_shadow_local(Vec2::new(x, y));
        assert_eq!(at(240.0, 236.0), Vec2::new(0.0, -102.0));
        assert_eq!(at(240.4, 236.6), Vec2::new(0.0, -103.0));
        assert_eq!(at(100.0, 100.0), Vec2::new(-140.0, 34.0));

        // The three real shadow frames get smaller with height and carry soft alpha pixels.
        let frames: Vec<_> = (0..3).map(|level| player_art::shadow_frame(level)).collect();
        assert_eq!((frames[0].width, frames[0].height), (18, 6));
        assert_eq!((frames[1].width, frames[1].height), (14, 5));
        assert_eq!((frames[2].width, frames[2].height), (10, 4));
        for frame in &frames {
            assert!(
                frame.pixels.chunks_exact(4).any(|px| px[3] > 0),
                "shadow frame must contain visible pixels"
            );
            assert!(
                frame.pixels.chunks_exact(4).all(|px| px[3] == 0 || (px[3] < 255 && px[0] < 40)),
                "shadow frame must stay soft dark alpha-only art"
            );
        }
    }

    #[test]
    fn headless_player_plugin_spawns_visible_shadow_and_follows_jump_and_swim() {
        use crate::water::{
            CharReflectionUniform, FishStartleQueue, SIM_HEIGHT, SIM_WIDTH, WaterParticleQueue,
            WaterSceneKind, WaterSim,
        };
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)))
            .init_asset::<Image>()
            .insert_resource(WaterSim::new_with_scene(
                WaterSceneKind::Beach,
                VIEW_WIDTH,
                VIEW_HEIGHT,
                SIM_WIDTH,
                SIM_HEIGHT,
                Handle::default(),
                Handle::default(),
                Handle::default(),
                Handle::default(),
                Handle::default(),
            ))
            .init_resource::<CharReflectionUniform>()
            .init_resource::<WaterParticleQueue>()
            .init_resource::<FishStartleQueue>()
            .add_plugins(PlayerPlugin);
        app.world_mut().spawn((WaterCanvasSprite, Transform::default()));
        app.update();

        // The plugin must spawn the shadow as a real visible sprite under the canvas, anchored
        // at the explorer's feet with the grounded 18x6 shadow art.
        let start = WaterSceneKind::Beach.player_start();
        {
            let mut q = app.world_mut().query_filtered::<
                (&Transform, &Sprite, &Visibility),
                With<PlayerShadowSprite>,
            >();
            let (tf, sprite, vis) = q.single(app.world()).expect("player shadow entity spawned");
            assert_eq!(*vis, Visibility::Inherited);
            assert_eq!(tf.translation.x, start.x.round() - VIEW_WIDTH as f32 * 0.5);
            assert_eq!(tf.translation.y, VIEW_HEIGHT as f32 * 0.5 - start.y.round() - 1.0);
            assert_eq!(tf.translation.z, 1.05);
            let img = app
                .world()
                .resource::<Assets<Image>>()
                .get(&sprite.image)
                .expect("shadow image asset");
            assert_eq!((img.width(), img.height()), (18, 6));
            let visible_px = img
                .data
                .as_ref()
                .unwrap()
                .chunks_exact(4)
                .filter(|px| px[3] > 0)
                .count();
            assert!(visible_px > 20, "shadow image should have visible pixels, got {visible_px}");
        }
        // The explorer silhouette is published to the world shadow mask at the feet.
        {
            let occ = *app.world().resource::<PlayerShadowOccluder>();
            assert_eq!((occ.x, occ.y), (start.x, start.y));
            assert_eq!(occ.height, PLAYER_SHADOW_BODY_HEIGHT);
            assert_eq!(occ.radius, PLAYER_SHADOW_FOOT_RADIUS);
        }

        // Moving + jumping: the shadow stays on the ground and steps down to the high-air frame.
        let moved = Vec2::new(start.x + 20.0, start.y + 10.0);
        {
            let mut p = app.world_mut().resource_mut::<PlayerState>();
            p.pos = moved;
            p.jump_z = 10.0;
            p.jump_vel = 0.0;
        }
        app.update();
        {
            let mut q = app.world_mut().query_filtered::<
                (&Transform, &Sprite, &Visibility),
                With<PlayerShadowSprite>,
            >();
            let (tf, sprite, vis) = q.single(app.world()).unwrap();
            assert_eq!(*vis, Visibility::Inherited);
            assert_eq!(tf.translation.x, moved.x.round() - VIEW_WIDTH as f32 * 0.5);
            assert_eq!(tf.translation.y, VIEW_HEIGHT as f32 * 0.5 - moved.y.round() - 1.0);
            let img = app.world().resource::<Assets<Image>>().get(&sprite.image).unwrap();
            assert_eq!(
                (img.width(), img.height()),
                (10, 4),
                "jump_z 10 should swap to the high-air 10x4 shadow"
            );
            let occ = *app.world().resource::<PlayerShadowOccluder>();
            assert_eq!((occ.x, occ.y), (moved.x, moved.y));
            assert!(occ.height > 0.5, "cast shadow stays on while jumping");
        }

        // Standing in deep water (swimming) hides the shadow; the shader draws the swimmer
        // reflection and waterline ring instead.
        let swim_pt = {
            let sim = app.world().resource::<WaterSim>();
            let mut found = None;
            'outer: for y in (0..VIEW_HEIGHT).step_by(3) {
                for x in (0..VIEW_WIDTH).step_by(3) {
                    let idx = sim.vidx(x, y);
                    if !sim.view_solid[idx] && sim.view_depth[idx] > 0.65 {
                        found = Some(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                        break 'outer;
                    }
                }
            }
            found.expect("beach should have deep water")
        };
        {
            let mut p = app.world_mut().resource_mut::<PlayerState>();
            p.pos = swim_pt;
            p.prev_pos = swim_pt;
            p.jump_z = 0.0;
            p.jump_vel = 0.0;
        }
        app.update();
        {
            let mut q = app
                .world_mut()
                .query_filtered::<&Visibility, With<PlayerShadowSprite>>();
            assert_eq!(*q.single(app.world()).unwrap(), Visibility::Hidden);
            let occ = *app.world().resource::<PlayerShadowOccluder>();
            assert_eq!((occ.height, occ.radius), (0.0, 0.0), "swimming disables the cast shadow");
        }
    }

    #[test]
    fn water_posture_transitions_match_depth_bands() {
        assert_eq!(classify_water_posture(0.0), WaterPosture::Dry);
        assert_eq!(classify_water_posture(0.08), WaterPosture::WadeAnkle);
        assert_eq!(classify_water_posture(0.20), WaterPosture::WadeKnee);
        assert_eq!(classify_water_posture(0.32), WaterPosture::WadeWaist);
        assert_eq!(classify_water_posture(MAX_WADE_DEPTH), WaterPosture::WadeWaist);
        assert_eq!(classify_water_posture(MAX_WADE_DEPTH + 0.01), WaterPosture::Swim);
        assert_eq!(classify_water_posture(0.85), WaterPosture::Swim);

        // Wading slows progressively, while swimming gives back buoyant glide speed
        let s_ankle = water_speed_mult(WaterPosture::WadeAnkle, 0.08);
        let s_knee = water_speed_mult(WaterPosture::WadeKnee, 0.20);
        let s_waist = water_speed_mult(WaterPosture::WadeWaist, 0.35);
        let s_swim = water_speed_mult(WaterPosture::Swim, 0.70);
        assert!(s_ankle > s_knee && s_knee > s_waist);
        assert!(s_swim > s_waist);
    }

    #[test]
    fn wade_and_swim_sprite_rendering_all_facings() {
        let mut dry = vec![0u8; SPRITE_W * SPRITE_H * 4];
        let mut ankle = vec![0u8; SPRITE_W * SPRITE_H * 4];
        let mut waist = vec![0u8; SPRITE_W * SPRITE_H * 4];
        let mut swim = vec![0u8; SPRITE_W * SPRITE_H * 4];

        draw_character_pixels(&mut dry, Facing::Down, 0.0, 0.0, false, false, 0.0, false, 0.0);
        draw_character_pixels(&mut ankle, Facing::Down, 1.0, 0.0, true, false, 0.08, false, 0.2);
        draw_character_pixels(&mut waist, Facing::Down, 1.0, 0.0, true, false, 0.32, false, 0.4);
        draw_character_pixels(&mut swim, Facing::Down, 1.0, 1.2, false, true, 0.75, false, 0.6);

        assert_ne!(dry, ankle);
        assert_ne!(ankle, waist);
        assert_ne!(waist, swim);

        // Every swimming sprite pixel must stay in bounds and include translucent submerged rows
        let translucent_swim_px = swim
            .chunks_exact(4)
            .filter(|px| px[3] > 0 && px[3] < 200)
            .count();
        assert!(
            translucent_swim_px > 10,
            "expected translucent submerged silhouette pixels while swimming, got {translucent_swim_px}"
        );

        // Verify all 4 facings render cleanly during swim & waist wade
        for facing in [Facing::Down, Facing::Up, Facing::Left, Facing::Right] {
            let mut buf = vec![0u8; SPRITE_W * SPRITE_H * 4];
            draw_character_pixels(&mut buf, facing, 1.5, 2.0, false, true, 0.68, false, 1.0);
            assert!(buf.chunks_exact(4).any(|px| px[3] == 255));
        }
    }
}
