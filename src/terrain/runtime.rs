//! Bevy 0.20 showcase adapter for the terrain engine.
//!
//! * Streams painted 256×256 chunk textures around a following camera (1 chunk prefetch
//!   margin, 2 chunk unload hysteresis, up to two loads per frame, synchronous load on
//!   seed/biome teleports).
//! * Moves the 20×32 World Build pack explorer with the engine's traversal query (axis-separated, sub-pixel
//!   substeps, small feet box), with drop animations, a visual hop, and a legacy 2-frame
//!   walk (Idle[0] / Walk[2] from the shared `player_art` set; the smooth-terrain runtime
//!   plays the full clip catalogue).
//! * Y-sorts procedural props and the player above the ground chunks.
//! * HUD with seed, chunk coordinates, biome, ground level and FPS. `N` cycles the
//!   deterministic seed list, `B` teleports to the next biome's sample chunk, `H` toggles
//!   the HUD.
//!
//! World coordinates are the engine's (x right, y DOWN, pixels). Bevy sprites use x right,
//! y UP, so every position is converted with `y_bevy = -y_engine`.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::camera::ScalingMode;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use bevy::window::PrimaryWindow;

use terrain_engine::{Biome, CHUNK_PX, PropKind, TerrainEngine, biome_def};

use super::art::{Facing, player_frame, player_shadow, prop_sprite};

/// Virtual view size in world pixels (the 480×270 pixel grid).
pub const VIEW_W: u32 = 480;
pub const VIEW_H: u32 = 270;
/// Default integer window scale (2× → 960×540).
pub const WINDOW_SCALE: u32 = 2;
/// Camera vertical extent: 270 world units → 1 world unit = 1 virtual pixel.
pub const VIEW_HEIGHT: f32 = VIEW_H as f32;

/// Explorer movement constants (same feel as the existing water scenes).
pub const WALK_SPEED: f32 = 68.0;
pub const SPRINT_SPEED: f32 = 104.0;
/// Visual-only hop: v² / 2g = 78² / 500 ≈ 12.2 px apex.
pub const JUMP_VEL: f32 = 78.0;
pub const GRAVITY: f32 = 250.0;

/// Deterministic seed cycle for the `N` key (first seed is the boot seed).
pub const SEEDS: [u64; 8] = [7, 42, 1337, 2025, 31, 9001, 123_456, 5];

/// Half extents of the explorer's feet box (8×4 px) used for wall/cliff probes.
const FEET_HALF_W: f32 = 3.0;
const FEET_HALF_H: f32 = 2.0;
/// Longest walker substep in px; keeps ramp z steps far below the 4 px tolerance.
const MAX_SUBSTEP_PX: f32 = 2.0;

/// Chunk prefetch margin beyond the view rect, in px (one chunk).
const PREFETCH_MARGIN_PX: f32 = CHUNK_PX as f32;
/// Chunks are only unloaded once they are this far outside the view (two chunks).
const KEEP_MARGIN_PX: f32 = 2.0 * CHUNK_PX as f32;
/// Maximum chunk loads per frame while streaming.
const LOADS_PER_FRAME: usize = 2;

/// Y-sort base height of props and the player (chunks are drawn at z = 0).
const SPRITE_Z_BASE: f32 = 2.5;
/// Player-over-prop tie-break in y-sort z units. 0.0005 z = 0.5 px of base-y, so the
/// player only draws over a prop whose base sits within half a pixel south of the feet
/// (instead of the 20 px bias an earlier 0.02 value implied).
const PLAYER_Z_BIAS: f32 = 0.0005;
/// The ground shadow sits this far below the player sprite in z units (0.5 px).
const SHADOW_Z_OFFSET: f32 = 0.0005;
const SORT_Z_PER_PX: f32 = 0.001;

// ============================================================================
// Pure movement helper (unit-testable without a Bevy app)
// ============================================================================

/// Result of moving the explorer by a delta through the terrain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveOutcome {
    pub pos: terrain_engine::Px,
    /// When the move walked off a ledge/cliff: where the fall starts and lands.
    pub drop: Option<DropStart>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropStart {
    pub from: terrain_engine::Px,
    pub landing: terrain_engine::Px,
}

/// Move the explorer feet point by `delta` (world px), axis-separated with substeps.
///
/// Works on any [`CellSource`] (the real engine, a [`CellGrid`](terrain_engine::CellGrid)
/// or a synthetic test world). Per axis, movement is split into substeps of at most
/// [`MAX_SUBSTEP_PX`] px so ramp z changes stay well inside the 4 px step tolerance.
///
/// Rules, in order:
/// * **Centre**: `try_step(pos, candidate)`. `Blocked` ends *this axis only* — the other
///   axis is still attempted, so holding a diagonal into a wall slides along it. `Drop`
///   ends the whole move (`drop = Some`) with the feet at the landing point.
/// * **Feet-box corners** (8×4 px): after a Walk centre step, each corner is probed with
///   the *candidate* centre as z reference. A corner only vetoes the substep when it is
///   `Blocked` at the candidate **and was not already Blocked at the old centre**
///   (`corner - (candidate - pos)`). That way entering a new wall is refused, while a
///   corner that already overlaps a wall behind the explorer — e.g. right after a drop
///   landed 1–2 px beside the high ledge — never freezes movement away from it. Corners
///   hanging over a lower cell (`Drop`) never veto: the centre's own next steps reach
///   the edge and its Drop ends the move.
pub fn advance_explorer<S: terrain_engine::CellSource + ?Sized>(
    engine: &S,
    from: terrain_engine::Px,
    delta: Vec2,
) -> MoveOutcome {
    use terrain_engine::{Px, StepOutcome};

    let mut pos = from;
    let mut drop = None;
    let axes = [(delta.x, 0.0f32), (0.0, delta.y)];
    'axes: for (ax, ay) in axes {
        if ax == 0.0 && ay == 0.0 {
            continue;
        }
        let total = if ax != 0.0 { ax } else { ay };
        let steps = ((total.abs() / MAX_SUBSTEP_PX).ceil() as i32).max(1);
        let step = total / steps as f32;
        for _ in 0..steps {
            let candidate = Px::new(
                pos.x + if ax != 0.0 { step } else { 0.0 },
                pos.y + if ay != 0.0 { step } else { 0.0 },
            );
            match terrain_engine::try_step(engine, pos, candidate) {
                // A blocked axis stops only itself: the other axis may still slide.
                StepOutcome::Blocked => break,
                StepOutcome::Drop { landing_px } => {
                    drop = Some(DropStart {
                        from: pos,
                        landing: landing_px,
                    });
                    pos = landing_px;
                    break 'axes;
                }
                StepOutcome::Walk => {
                    // Feet-box probes, relative to the new centre.
                    let dx = candidate.x - pos.x;
                    let dy = candidate.y - pos.y;
                    let probes = [
                        (candidate.x - FEET_HALF_W, candidate.y - FEET_HALF_H),
                        (candidate.x + FEET_HALF_W, candidate.y - FEET_HALF_H),
                        (candidate.x - FEET_HALF_W, candidate.y + FEET_HALF_H),
                        (candidate.x + FEET_HALF_W, candidate.y + FEET_HALF_H),
                    ];
                    let mut clean = true;
                    for (px, py) in probes {
                        if terrain_engine::try_step(engine, candidate, Px::new(px, py))
                            != StepOutcome::Blocked
                        {
                            continue;
                        }
                        // Blocked at the new centre: only a *newly* blocked corner (not
                        // already blocked before this substep) vetoes the step.
                        let old_corner = Px::new(px - dx, py - dy);
                        if terrain_engine::try_step(engine, pos, old_corner)
                            != StepOutcome::Blocked
                        {
                            clean = false;
                            break;
                        }
                    }
                    if clean {
                        pos = candidate;
                    } else {
                        break;
                    }
                }
            }
        }
    }
    MoveOutcome { pos, drop }
}

// ============================================================================
// Resources
// ============================================================================

/// World generation state. Replaced wholesale when cycling seeds.
#[derive(Resource)]
pub struct TerrainWorld {
    pub engine: TerrainEngine,
    pub seed: u64,
    pub seed_index: usize,
    /// Index of the next biome the `B` key teleports to.
    pub next_biome: usize,
}

/// The active seed for this showcase run is the first entry of [`SEEDS`].
pub fn boot_seed() -> (u64, usize) {
    (SEEDS[0], 0)
}

#[derive(Clone, Copy, Debug)]
pub struct FallState {
    pub from: terrain_engine::Px,
    pub landing: terrain_engine::Px,
    pub t: f32,
    pub duration: f32,
    pub arc_h: f32,
}

/// Explorer state in engine coordinates (feet point, world px, y DOWN).
#[derive(Resource)]
pub struct Explorer {
    pub pos: terrain_engine::Px,
    pub facing: Facing,
    pub walk_phase: f32,
    pub moving: bool,
    /// Visual-only hop offset above the ground (never affects traversal).
    pub jump_z: f32,
    pub jump_vel: f32,
    pub fall: Option<FallState>,
}

impl Explorer {
    pub fn new(pos: terrain_engine::Px) -> Self {
        Self {
            pos,
            facing: Facing::Down,
            walk_phase: 0.0,
            moving: false,
            jump_z: 0.0,
            jump_vel: 0.0,
            fall: None,
        }
    }

    pub fn reset(&mut self, pos: terrain_engine::Px) {
        *self = Self::new(pos);
    }

    /// (x, y, lift) for drawing: falls follow an eased path with a visual arc; otherwise
    /// the logical position with the hop offset.
    pub fn render_pose(&self) -> (f32, f32, f32) {
        match self.fall {
            Some(f) => {
                let t = (f.t / f.duration.max(0.001)).clamp(0.0, 1.0);
                let e = t * t * (3.0 - 2.0 * t);
                let x = f.from.x + (f.landing.x - f.from.x) * e;
                let y = f.from.y + (f.landing.y - f.from.y) * e;
                let lift = (std::f32::consts::PI * t).sin() * f.arc_h;
                (x, y, lift)
            }
            None => (self.pos.x, self.pos.y, self.jump_z),
        }
    }
}

/// Camera follow state: logical focus and the whole-pixel snapped position.
#[derive(Resource)]
pub struct CameraRig {
    pub focus: Vec2,
    pub snapped: (f32, f32),
}

impl CameraRig {
    pub fn new(pos: terrain_engine::Px) -> Self {
        let focus = Vec2::new(pos.x, pos.y - CAMERA_Y_BIAS);
        Self {
            focus,
            snapped: (focus.x.round(), focus.y.round()),
        }
    }

    /// Jump straight to a new focus (seed / biome teleport).
    pub fn snap_to(&mut self, pos: terrain_engine::Px) {
        self.focus = Vec2::new(pos.x, pos.y - CAMERA_Y_BIAS);
        self.snapped = (self.focus.x.round(), self.focus.y.round());
    }
}

/// Camera sits slightly north of the explorer so more of the cliff above stays in view.
const CAMERA_Y_BIAS: f32 = 8.0;

struct LoadedChunk {
    entity: Entity,
    texture: Handle<Image>,
}

/// Streamed chunk cache.
#[derive(Resource, Default)]
pub struct ChunkCache {
    loaded: HashMap<(i32, i32), LoadedChunk>,
}

impl ChunkCache {
    pub fn len(&self) -> usize {
        self.loaded.len()
    }

    pub fn is_empty(&self) -> bool {
        self.loaded.is_empty()
    }
}

/// HUD visibility flag (`H`).
#[derive(Resource)]
pub struct TerrainHud {
    pub visible: bool,
}

impl Default for TerrainHud {
    fn default() -> Self {
        Self { visible: true }
    }
}

/// Optional startup resource: boot the showcase directly at a sample chunk of this biome
/// (used by the dedicated `desert` binary). Without it the showcase starts at the seed's
/// normal spawn.
#[derive(Resource, Clone, Copy, Debug)]
pub struct StartBiome(pub Biome);

/// Generated prop sprite handles per (biome, kind, variant).
#[derive(Resource)]
pub struct PropArt {
    map: HashMap<(Biome, PropKind, u8), (Handle<Image>, f32)>,
}

impl PropArt {
    fn build(images: &mut Assets<Image>, _engine: &TerrainEngine) -> Self {
        let mut map = HashMap::new();
        for biome in Biome::ALL {
            let def = biome_def(biome);
            for pw in def.props {
                for v in 0..pw.kind.variant_count() {
                    let art = prop_sprite(pw.kind, v, def);
                    let handle = images.add(make_image(
                        art.width,
                        art.height,
                        &art.pixels,
                        "terrain_prop_nearest",
                    ));
                    map.insert((biome, pw.kind, v), (handle, art.anchor_y()));
                }
            }
        }
        Self { map }
    }

    fn get(&self, biome: Biome, kind: PropKind, variant: u8) -> Option<&(Handle<Image>, f32)> {
        self.map
            .get(&(biome, kind, variant % kind.variant_count().max(1)))
    }
}

/// Explorer sprite handles: 4 facings × 2 walk frames + a ground shadow.
#[derive(Resource)]
pub struct PlayerArt {
    frames: [[Handle<Image>; 2]; 4],
    shadow: Handle<Image>,
}

impl PlayerArt {
    fn build(images: &mut Assets<Image>) -> Self {
        let mut frames: [[Handle<Image>; 2]; 4] = Default::default();
        for facing in Facing::ALL {
            for frame in 0..2u8 {
                let art = player_frame(facing, frame);
                frames[facing.index()][frame as usize] = images.add(make_image(
                    art.width,
                    art.height,
                    &art.pixels,
                    "terrain_player_nearest",
                ));
            }
        }
        let shadow_art = player_shadow();
        let shadow = images.add(make_image(
            shadow_art.width,
            shadow_art.height,
            &shadow_art.pixels,
            "terrain_player_shadow_nearest",
        ));
        Self { frames, shadow }
    }

    fn frame(&self, facing: Facing, frame: usize) -> &Handle<Image> {
        &self.frames[facing.index()][frame & 1]
    }
}

// ============================================================================
// Components
// ============================================================================

#[derive(Component)]
struct ChunkSprite;
#[derive(Component)]
struct PropSprite;
/// World-space base y (px, DOWN) of a prop; drives its y-sort z.
#[derive(Component)]
struct PropSortY(f32);
#[derive(Component)]
struct PlayerSprite;
#[derive(Component)]
struct PlayerShadowSprite;
#[derive(Component)]
struct TerrainCamera;
#[derive(Component)]
struct HudRoot;
#[derive(Component)]
struct HudLabel;

// ============================================================================
// Plugin
// ============================================================================

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum TerrainSet {
    Input,
    Move,
    Camera,
    Stream,
    Sync,
    Hud,
}

/// Adds the terrain showcase: startup scene, Update systems in a fixed order, HUD.
pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ChunkCache>()
            .init_resource::<TerrainHud>()
            .configure_sets(
                Update,
                (
                    TerrainSet::Input,
                    TerrainSet::Move,
                    TerrainSet::Camera,
                    TerrainSet::Stream,
                    TerrainSet::Sync,
                    TerrainSet::Hud,
                )
                    .chain(),
            )
            .add_systems(Startup, setup_terrain)
            .add_systems(Update, terrain_hotkeys.in_set(TerrainSet::Input))
            .add_systems(Update, move_explorer.in_set(TerrainSet::Move))
            .add_systems(Update, follow_camera.in_set(TerrainSet::Camera))
            .add_systems(Update, stream_chunks.in_set(TerrainSet::Stream))
            .add_systems(
                Update,
                super::sand::update_sand_physics
                    .after(TerrainSet::Stream)
                    .before(TerrainSet::Sync),
            )
            .add_systems(Update, sync_visuals.in_set(TerrainSet::Sync))
            .add_systems(Update, update_hud.in_set(TerrainSet::Hud));
    }
}

// ============================================================================
// Images
// ============================================================================

fn nearest_sampler(label: &'static str) -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some(label.into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    })
}

fn make_image(width: u32, height: u32, pixels: &[u8], label: &'static str) -> Image {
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
    image.sampler = nearest_sampler(label);
    image
}

fn make_chunk_image(pixels: &[u8]) -> Image {
    make_image(
        CHUNK_PX as u32,
        CHUNK_PX as u32,
        pixels,
        "terrain_chunk_nearest",
    )
}

// ============================================================================
// Chunk loading helpers
// ============================================================================

/// Inclusive chunk-coordinate range intersecting the view rect (centre `focus`, logical
/// world px, y DOWN) expanded by `margin` px on every side.
fn chunk_range(focus: Vec2, half_w: f32, half_h: f32, margin: f32) -> (i32, i32, i32, i32) {
    let size = CHUNK_PX as f32;
    let min_x = ((focus.x - half_w - margin) / size).floor() as i32;
    let max_x = ((focus.x + half_w + margin) / size).floor() as i32;
    let min_y = ((focus.y - half_h - margin) / size).floor() as i32;
    let max_y = ((focus.y + half_h + margin) / size).floor() as i32;
    (min_x, max_x, min_y, max_y)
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

fn chunk_of(px: f32) -> i32 {
    // Chunks are 16 cells; cells are 16 px.
    (px / (CHUNK_PX as f32)).floor() as i32
}

/// Build and insert one chunk (texture, sprite, prop children). No-op if already loaded.
fn load_chunk(
    world: &TerrainWorld,
    cache: &mut ChunkCache,
    images: &mut Assets<Image>,
    prop_art: &PropArt,
    commands: &mut Commands,
    cx: i32,
    cy: i32,
) {
    if cache.loaded.contains_key(&(cx, cy)) {
        return;
    }
    let built = world.engine.build_chunk(cx, cy);
    let texture = images.add(make_chunk_image(&built.pixels));
    let cx_f = cx as f32 * CHUNK_PX as f32 + 128.0;
    let cy_f = cy as f32 * CHUNK_PX as f32 + 128.0;
    let mut chunk_commands = commands.spawn((
        ChunkSprite,
        Sprite::from_image(texture.clone()),
        Transform::from_xyz(cx_f, -cy_f, 0.0),
    ));
    let entity = chunk_commands.id();
    chunk_commands.with_children(|parent| {
        for prop in &built.data.props {
            let biome = world.engine.biome_at_px(prop.x_px as f32, prop.y_px as f32);
            let Some((handle, anchor_y)) = prop_art.get(biome, prop.kind, prop.variant) else {
                continue;
            };
            let dx = prop.x_px as f32 - cx_f;
            let dy = cy_f - prop.y_px as f32;
            parent.spawn((
                PropSprite,
                PropSortY(prop.y_px as f32),
                Sprite {
                    image: handle.clone(),
                    ..default()
                },
                Anchor(Vec2::new(0.0, *anchor_y)),
                Transform::from_xyz(dx, dy, SPRITE_Z_BASE),
            ));
        }
    });
    cache
        .loaded
        .insert((cx, cy), LoadedChunk { entity, texture });
}

/// Despawn every loaded chunk (and its prop children) and free its texture.
fn clear_chunks(cache: &mut ChunkCache, images: &mut Assets<Image>, commands: &mut Commands) {
    for (_, chunk) in cache.loaded.drain() {
        commands.entity(chunk.entity).despawn();
        images.remove(&chunk.texture);
    }
}

/// Clear and synchronously load everything in view + prefetch margin (seed/biome jumps).
fn rebuild_around(
    world: &TerrainWorld,
    cache: &mut ChunkCache,
    images: &mut Assets<Image>,
    prop_art: &PropArt,
    commands: &mut Commands,
    focus: Vec2,
    half_w: f32,
    half_h: f32,
) {
    clear_chunks(cache, images, commands);
    let (min_x, max_x, min_y, max_y) = chunk_range(focus, half_w, half_h, PREFETCH_MARGIN_PX);
    for cy in min_y..=max_y {
        for cx in min_x..=max_x {
            load_chunk(world, cache, images, prop_art, commands, cx, cy);
        }
    }
}

// ============================================================================
// Startup
// ============================================================================

fn setup_terrain(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut cache: ResMut<ChunkCache>,
    start_biome: Option<Res<StartBiome>>,
) {
    let (seed, seed_index) = boot_seed();
    let engine = TerrainEngine::new(seed);
    let default_spawn = engine.find_spawn();
    let mut next_biome = 0usize;
    let spawn = if let Some(start) = start_biome.as_ref() {
        match engine.find_biome_sample(
            start.0,
            (chunk_of(default_spawn.x), chunk_of(default_spawn.y)),
            400,
        ) {
            Some(sample) => {
                next_biome = (start.0.index() + 1) % Biome::COUNT;
                sample.pos_px
            }
            None => default_spawn,
        }
    } else {
        default_spawn
    };
    let world = TerrainWorld {
        engine,
        seed,
        seed_index,
        next_biome,
    };

    let prop_art = PropArt::build(&mut images, &world.engine);
    let player_art = PlayerArt::build(&mut images);

    commands.spawn((
        TerrainCamera,
        Camera2d,
        Msaa::Off,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: VIEW_HEIGHT,
            },
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_xyz(spawn.x, -spawn.y, 0.0),
    ));

    commands.spawn((
        PlayerShadowSprite,
        Sprite::from_image(player_art.shadow.clone()),
        Transform::from_xyz(spawn.x, -spawn.y - 1.0, SPRITE_Z_BASE - SHADOW_Z_OFFSET),
    ));
    commands.spawn((
        PlayerSprite,
        Sprite {
            image: player_art.frame(Facing::Down, 0).clone(),
            ..default()
        },
        Anchor::BOTTOM_CENTER,
        Transform::from_xyz(spawn.x, -spawn.y, SPRITE_Z_BASE + PLAYER_Z_BIAS),
    ));

    let hud = TerrainHud::default();
    spawn_hud(&mut commands, hud.visible);

    let focus = Vec2::new(spawn.x, spawn.y - CAMERA_Y_BIAS);
    let explorer = Explorer::new(spawn);
    let sand = super::sand::SandPhysics::boot(
        &mut commands,
        &mut images,
        &world.engine,
        focus,
        &explorer,
    );
    rebuild_around(
        &world,
        &mut cache,
        &mut images,
        &prop_art,
        &mut commands,
        focus,
        240.0,
        135.0,
    );

    info!(
        "terrain: seed {} spawn at ({:.0}, {:.0}) px, biome {}, chunk ({}, {})",
        seed,
        spawn.x,
        spawn.y,
        world.engine.biome_at_px(spawn.x, spawn.y).name(),
        chunk_of(spawn.x),
        chunk_of(spawn.y)
    );

    commands.insert_resource(world);
    commands.insert_resource(explorer);
    commands.insert_resource(CameraRig::new(spawn));
    commands.insert_resource(sand);
    commands.insert_resource(prop_art);
    commands.insert_resource(player_art);
}

fn spawn_hud(commands: &mut Commands, visible: bool) {
    commands.spawn((
        HudRoot,
        if visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(8),
            bottom: px(8),
            max_width: px(620),
            padding: UiRect::axes(px(9), px(5)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(CornerRadius::circular(px(4))),
            ..default()
        },
        BackgroundColor(Color::srgba(0.03, 0.045, 0.06, 0.74)),
        BorderColor::all(Color::srgba(0.74, 0.86, 0.60, 0.38)),
        children![(
            HudLabel,
            Text::new("Terrain..."),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(Color::srgba(0.94, 0.97, 0.90, 0.96)),
        )],
    ));
}

// ============================================================================
// Update systems
// ============================================================================

/// `N` new seed, `B` next biome, `H` HUD toggle.
#[allow(clippy::too_many_arguments)]
fn terrain_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut world: ResMut<TerrainWorld>,
    mut cache: ResMut<ChunkCache>,
    mut explorer: ResMut<Explorer>,
    mut rig: ResMut<CameraRig>,
    mut hud: ResMut<TerrainHud>,
    mut images: ResMut<Assets<Image>>,
    prop_art: Res<PropArt>,
    mut sand: ResMut<super::sand::SandPhysics>,
    mut commands: Commands,
    mut hud_q: Query<&mut Visibility, With<HudRoot>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
) {
    if keys.just_pressed(KeyCode::KeyH) {
        hud.visible = !hud.visible;
        let vis = if hud.visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if let Ok(mut v) = hud_q.single_mut() {
            *v = vis;
        }
    }

    let (half_w, half_h) = view_half_extents(&window_q);

    if keys.just_pressed(KeyCode::KeyN) {
        world.seed_index = (world.seed_index + 1) % SEEDS.len();
        let seed = SEEDS[world.seed_index];
        // Rebuild engine and everything derived from it.
        let engine = TerrainEngine::new(seed);
        let spawn = engine.find_spawn();
        world.seed = seed;
        world.engine = engine;
        world.next_biome = 0;
        explorer.reset(spawn);
        rig.snap_to(spawn);
        sand.request_reset();
        rebuild_around(
            &world,
            &mut cache,
            &mut images,
            &prop_art,
            &mut commands,
            rig.focus,
            half_w,
            half_h,
        );
        info!(
            "terrain: new seed {seed}, spawn ({:.0}, {:.0})",
            spawn.x, spawn.y
        );
        return;
    }

    if keys.just_pressed(KeyCode::KeyB) {
        let from_chunk = (chunk_of(explorer.pos.x), chunk_of(explorer.pos.y));
        // Try up to all nine biomes so the key always teleports somewhere new.
        for _ in 0..Biome::COUNT {
            let biome = Biome::ALL[world.next_biome % Biome::COUNT];
            world.next_biome = (world.next_biome + 1) % Biome::COUNT;
            if let Some(sample) = world.engine.find_biome_sample(biome, from_chunk, 400) {
                explorer.reset(sample.pos_px);
                rig.snap_to(sample.pos_px);
                sand.request_reset();
                rebuild_around(
                    &world,
                    &mut cache,
                    &mut images,
                    &prop_art,
                    &mut commands,
                    rig.focus,
                    half_w,
                    half_h,
                );
                info!(
                    "terrain: teleported to {} at chunk ({}, {}) — {} biome cells, {} reachable cells, {} ramps, {} faces, max cliff {}",
                    biome.name(),
                    sample.chunk_x,
                    sample.chunk_y,
                    sample.biome_cells,
                    sample.reachable_cells,
                    sample.ramps,
                    sample.faces,
                    sample.max_depth
                );
                return;
            }
        }
        info!("terrain: no biome sample found within 400 chunks");
    }
}

fn move_explorer(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    world: Res<TerrainWorld>,
    mut explorer: ResMut<Explorer>,
) {
    let dt = time.delta_secs().min(0.033);
    if dt <= 0.0 {
        return;
    }

    // Active fall: no steering until the landing animation completes.
    if let Some(fall) = explorer.fall.as_mut() {
        fall.t += dt;
        if fall.t >= fall.duration {
            explorer.fall = None;
        }
        explorer.moving = false;
        return;
    }

    // Manual Space hop: purely visual (12 px apex), allowed at any time on the ground.
    if keys.just_pressed(KeyCode::Space) && explorer.jump_z <= 0.0 && explorer.jump_vel <= 0.0 {
        explorer.jump_vel = JUMP_VEL;
    }
    if explorer.jump_z > 0.0 || explorer.jump_vel > 0.0 {
        explorer.jump_z += explorer.jump_vel * dt;
        explorer.jump_vel -= GRAVITY * dt;
        if explorer.jump_z <= 0.0 {
            explorer.jump_z = 0.0;
            explorer.jump_vel = 0.0;
        }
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
    if dir == Vec2::ZERO {
        explorer.moving = false;
        return;
    }
    let dir = dir.normalize();
    let sprinting = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let speed = if sprinting { SPRINT_SPEED } else { WALK_SPEED };

    let outcome = advance_explorer(&world.engine, explorer.pos, dir * speed * dt);
    if let Some(drop) = outcome.drop {
        let drop_px = (world.engine.ground_z_at_px(drop.from.x, drop.from.y)
            - world.engine.ground_z_at_px(drop.landing.x, drop.landing.y))
        .max(0.0);
        let duration = (0.20 + drop_px / 16.0 * 0.045).clamp(0.22, 0.42);
        let arc_h = (4.0 + drop_px * 0.16).min(16.0);
        explorer.pos = drop.landing;
        explorer.fall = Some(FallState {
            from: drop.from,
            landing: drop.landing,
            t: 0.0,
            duration,
            arc_h,
        });
        explorer.moving = false;
        return;
    }

    let dx = outcome.pos.x - explorer.pos.x;
    let dy = outcome.pos.y - explorer.pos.y;
    let moved = (dx * dx + dy * dy).sqrt();
    explorer.pos = outcome.pos;
    if moved > 0.001 {
        explorer.walk_phase += moved * (TAU / 26.0);
        if explorer.walk_phase > TAU * 64.0 {
            explorer.walk_phase -= TAU * 64.0;
        }
        explorer.moving = true;
        if dir.x.abs() > dir.y.abs() * 1.05 {
            explorer.facing = if dir.x > 0.0 {
                Facing::Right
            } else {
                Facing::Left
            };
        } else {
            explorer.facing = if dir.y > 0.0 {
                Facing::Down
            } else {
                Facing::Up
            };
        }
    } else {
        explorer.moving = false;
    }
}

fn follow_camera(
    time: Res<Time>,
    explorer: Res<Explorer>,
    mut rig: ResMut<CameraRig>,
    mut cam_q: Query<&mut Transform, With<TerrainCamera>>,
) {
    let dt = time.delta_secs().min(0.1);
    let target = Vec2::new(explorer.pos.x, explorer.pos.y - CAMERA_Y_BIAS);
    let k = 1.0 - (-dt * 9.0).exp();
    let focus = &mut rig.focus;
    *focus += (target - *focus) * k;
    // Whole virtual pixels only: the 480×270 grid must never shimmer on sub-pixels.
    rig.snapped = (rig.focus.x.round(), rig.focus.y.round());
    if let Ok(mut t) = cam_q.single_mut() {
        t.translation.x = rig.snapped.0;
        t.translation.y = -rig.snapped.1;
    }
}

fn stream_chunks(
    mut commands: Commands,
    world: Res<TerrainWorld>,
    mut cache: ResMut<ChunkCache>,
    mut images: ResMut<Assets<Image>>,
    prop_art: Res<PropArt>,
    rig: Res<CameraRig>,
    window_q: Query<&Window, With<PrimaryWindow>>,
) {
    let (half_w, half_h) = view_half_extents(&window_q);
    let focus = Vec2::new(rig.snapped.0, rig.snapped.1);

    // Hysteresis: keep chunks until they are two chunks outside the view.
    let (keep_min_x, keep_max_x, keep_min_y, keep_max_y) =
        chunk_range(focus, half_w, half_h, KEEP_MARGIN_PX);
    let stale: Vec<(i32, i32)> = cache
        .loaded
        .keys()
        .copied()
        .filter(|&(cx, cy)| {
            cx < keep_min_x || cx > keep_max_x || cy < keep_min_y || cy > keep_max_y
        })
        .collect();
    for key in stale {
        if let Some(chunk) = cache.loaded.remove(&key) {
            commands.entity(chunk.entity).despawn();
            images.remove(&chunk.texture);
        }
    }

    // Load missing chunks in view + one-chunk prefetch margin, nearest first.
    let (min_x, max_x, min_y, max_y) = chunk_range(focus, half_w, half_h, PREFETCH_MARGIN_PX);
    let mut missing: Vec<(i32, i32, f32)> = Vec::new();
    for cy in min_y..=max_y {
        for cx in min_x..=max_x {
            if !cache.loaded.contains_key(&(cx, cy)) {
                let dx = cx as f32 * 256.0 + 128.0 - focus.x;
                let dy = cy as f32 * 256.0 + 128.0 - focus.y;
                missing.push((cx, cy, dx * dx + dy * dy));
            }
        }
    }
    missing.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    for &(cx, cy, _) in missing.iter().take(LOADS_PER_FRAME) {
        load_chunk(
            &world,
            &mut cache,
            &mut images,
            &prop_art,
            &mut commands,
            cx,
            cy,
        );
    }
}

fn sync_visuals(
    explorer: Res<Explorer>,
    rig: Res<CameraRig>,
    player_art: Res<PlayerArt>,
    mut player_q: Query<
        (&mut Sprite, &mut Transform),
        (
            With<PlayerSprite>,
            Without<PlayerShadowSprite>,
            Without<PropSprite>,
        ),
    >,
    mut shadow_q: Query<
        &mut Transform,
        (
            With<PlayerShadowSprite>,
            Without<PlayerSprite>,
            Without<PropSprite>,
        ),
    >,
    mut prop_q: Query<
        (&PropSortY, &mut Transform),
        (
            With<PropSprite>,
            Without<PlayerSprite>,
            Without<PlayerShadowSprite>,
        ),
    >,
) {
    let cam_x = rig.snapped.0;
    let cam_y = rig.snapped.1;
    let (draw_x, draw_y, lift) = explorer.render_pose();
    // The logical position is continuous (68 px/s at 60 FPS is ~1.13 px/frame), but the
    // sprite must land on whole virtual pixels relative to the pixel-snapped camera or
    // the 1 px outline would shimmer between pixels. Snap in camera space.
    let rel_x = (draw_x - cam_x).round();
    let rel_y = (draw_y - cam_y).round();
    let sprite_x = cam_x + rel_x;
    let sprite_y = cam_y + rel_y;
    let lift_snapped = lift.round();

    let frame = if explorer.moving && explorer.fall.is_none() {
        (((explorer.walk_phase / std::f32::consts::PI).floor() as i32) & 1) as usize
    } else {
        0
    };
    let handle = player_art.frame(explorer.facing, frame);
    if let Ok((mut sprite, mut transform)) = player_q.single_mut() {
        if sprite.image != *handle {
            sprite.image = handle.clone();
        }
        let z = SPRITE_Z_BASE + PLAYER_Z_BIAS + (draw_y - cam_y) * SORT_Z_PER_PX;
        transform.translation = Vec3::new(sprite_x, -sprite_y + lift_snapped, z);
    }
    if let Ok(mut transform) = shadow_q.single_mut() {
        let z = SPRITE_Z_BASE - SHADOW_Z_OFFSET + (draw_y - cam_y) * SORT_Z_PER_PX;
        transform.translation = Vec3::new(sprite_x, -sprite_y - 1.0, z);
    }
    // Props keep their place; only their y-sort z depends on the camera y.
    for (sort, mut transform) in &mut prop_q {
        transform.translation.z = SPRITE_Z_BASE + (sort.0 - cam_y) * SORT_Z_PER_PX;
    }
}

fn update_hud(
    time: Res<Time>,
    world: Res<TerrainWorld>,
    explorer: Res<Explorer>,
    hud: Res<TerrainHud>,
    sand: Res<super::sand::SandPhysics>,
    mut text_q: Query<&mut Text, With<HudLabel>>,
    mut perf: Local<(f32, f32)>,
) {
    if !hud.visible {
        return;
    }
    let dt = time.delta_secs();
    if perf.0 <= 0.0 {
        perf.1 = dt.max(1.0 / 240.0);
    } else {
        perf.1 += (dt - perf.1) * 0.08;
    }
    perf.0 += dt;
    if perf.0 < 0.12 {
        return;
    }
    perf.0 = 0.0;
    let fps = if perf.1 > 0.0 {
        (1.0 / perf.1).round() as i32
    } else {
        0
    };

    let Ok(mut text) = text_q.single_mut() else {
        return;
    };
    let pos = explorer.pos;
    let cell = world.engine.cell_at_px(pos.x, pos.y);
    let level = match cell.kind {
        terrain_engine::CellKind::Ground => format!("Lv {}", cell.level),
        terrain_engine::CellKind::Ramp => format!("Ramp L{}→{}", cell.level, cell.low_level),
        terrain_engine::CellKind::Face => "Cliff".to_string(),
    };
    let chunk = (chunk_of(pos.x), chunk_of(pos.y));
    let line1 = format!(
        "Seed {}  |  Chunk ({}, {})  |  {}  |  {}  |  {} FPS",
        world.seed,
        chunk.0,
        chunk.1,
        cell.biome.name(),
        level,
        fps
    );
    let line2 =
        "WASD/Arrows move · Shift sprint · Space hop · N new seed · B next biome · H hide HUD";
    let wanted = match sand.hud_line() {
        Some(line3) => format!("{line1}\n{line2}\n{line3}"),
        None => format!("{line1}\n{line2}"),
    };
    if **text != wanted {
        **text = wanted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use terrain_engine::{CellGrid, CellKind, Px, StepOutcome, cell_x, cell_y};

    /// Walk in small steps, collecting (position, drop) after every step.
    fn walk_steps(
        engine: &TerrainEngine,
        start: Px,
        dir: Vec2,
        step: f32,
        count: usize,
    ) -> (Px, Vec<DropStart>, usize) {
        let mut pos = start;
        let mut drops = Vec::new();
        let mut moved_steps = 0;
        for _ in 0..count {
            let out = advance_explorer(engine, pos, dir * step);
            if let Some(d) = out.drop {
                // A fall ends the move; stop here so tests can inspect the landing.
                drops.push(d);
                pos = out.pos;
                moved_steps += 1;
                break;
            }
            if (out.pos.x - pos.x).abs() + (out.pos.y - pos.y).abs() > 1e-4 {
                moved_steps += 1;
            } else {
                break;
            }
            pos = out.pos;
        }
        (pos, drops, moved_steps)
    }

    fn window_grid(engine: &TerrainEngine, center: Px) -> CellGrid {
        let (cx, cy) = (cell_x(center.x), cell_y(center.y));
        engine.cell_grid(cx - 40, cy - 40, 80, 80)
    }

    #[test]
    fn explorer_walks_flat_ground() {
        let engine = TerrainEngine::new(SEEDS[0]);
        let spawn = engine.find_spawn();
        let out = advance_explorer(&engine, spawn, Vec2::new(6.0, 0.0));
        assert!(out.drop.is_none());
        assert!((out.pos.x - spawn.x - 6.0).abs() < 1e-3);
        assert!((out.pos.y - spawn.y).abs() < 1e-3);
        let out = advance_explorer(&engine, spawn, Vec2::new(0.0, -4.0));
        assert!(out.drop.is_none());
        assert!((out.pos.y - spawn.y + 4.0).abs() < 1e-3);
    }

    #[test]
    fn explorer_climbs_and_descends_a_ramp_without_dropping() {
        let engine = TerrainEngine::new(SEEDS[0]);
        let spawn = engine.find_spawn();
        let grid = window_grid(&engine, spawn);
        // Find the bottom cell of a ramp whose south neighbour is walkable ground.
        let mut found = None;
        for cy in -36..36 {
            for cx in -36..36 {
                let Some(c) = grid.cell(cx, cy) else { continue };
                if c.kind != CellKind::Ramp || c.row != c.band_depth {
                    continue;
                }
                let south = grid.cell(cx, cy + 1);
                if south.map_or(false, |s| s.kind == CellKind::Ground) {
                    found = Some((cx, cy, c));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let (cx, cy, ramp) = found.expect("a ramp near spawn");
        let south_cell = cy + 1;
        let start = Px::new(cx as f32 * 16.0 + 8.0, south_cell as f32 * 16.0 + 8.0);
        // Walk north across the whole ramp to the ground above it.
        let target_y = ramp.band_top_y as f32 * 16.0 + 8.0;
        let steps_needed = ((start.y - target_y) / 1.5).ceil() as usize + 4;
        let (pos, drops, _) = walk_steps(&engine, start, Vec2::new(0.0, -1.0), 1.5, steps_needed);
        assert!(
            drops.is_empty(),
            "walking up a ramp must never drop: {drops:?}"
        );
        assert!(
            pos.y <= target_y + 0.01,
            "should have reached the top ground (y <= {target_y}), got {pos:?}"
        );
        let top_cell = engine.cell(cx, ramp.band_top_y);
        assert_eq!(top_cell.kind, CellKind::Ground);
        assert!(cell_y(pos.y) <= ramp.band_top_y);
        // And back down south again.
        let (pos2, drops2, _) =
            walk_steps(&engine, pos, Vec2::new(0.0, 1.0), 1.5, steps_needed + 4);
        assert!(
            drops2.is_empty(),
            "walking down a ramp must never drop: {drops2:?}"
        );
        assert!(pos2.y >= south_cell as f32 * 16.0 + 8.0 - 0.01);
    }

    #[test]
    fn explorer_drops_off_a_ledge_and_cannot_climb_back() {
        let engine = TerrainEngine::new(SEEDS[0]);
        let spawn = engine.find_spawn();
        let grid = window_grid(&engine, spawn);
        // A ground cell with a lower east ground neighbour (an east-west ledge).
        let mut found = None;
        for cy in -36..36 {
            for cx in -36..36 {
                let Some(c) = grid.cell(cx, cy) else { continue };
                let Some(e) = grid.cell(cx + 1, cy) else {
                    continue;
                };
                if c.kind == CellKind::Ground
                    && e.kind == CellKind::Ground
                    && e.level < c.level
                    && grid
                        .cell(cx - 1, cy)
                        .map_or(false, |w| w.kind == CellKind::Ground && w.level == c.level)
                {
                    found = Some((cx, cy, c, e));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let (cx, cy, high, low) = found.expect("a ledge near spawn");
        // Start a bit west of the high cell centre so the whole feet box is on the ledge.
        let start = Px::new(cx as f32 * 16.0 + 4.0, cy as f32 * 16.0 + 8.0);
        let (pos, drops, _) = walk_steps(&engine, start, Vec2::new(1.0, 0.0), 1.0, 40);
        assert_eq!(
            drops.len(),
            1,
            "walking east off the ledge should drop exactly once"
        );
        let landing_cell = engine.cell(cell_x(pos.x), cell_y(pos.y));
        assert_eq!(landing_cell.kind, CellKind::Ground);
        assert_eq!(
            landing_cell.level, low.level,
            "drop lands on the lower level"
        );
        assert_eq!(cell_x(pos.x), cx + 1, "landed in the lower cell: {pos:?}");
        assert!(
            pos.x >= (cx + 1) as f32 * 16.0,
            "landed inside the lower cell: {pos:?}"
        );
        assert!(high.level > low.level);
        // Now try to walk back west: the higher ledge must block (not teleport up).
        let (pos_back, drops_back, _) = walk_steps(&engine, pos, Vec2::new(-1.0, 0.0), 1.0, 40);
        assert!(drops_back.is_empty());
        assert!(
            cell_x(pos_back.x) >= cx + 1,
            "the high ledge must block movement from below (started in cell {}, ended at {:?})",
            cx + 1,
            pos_back
        );
    }

    #[test]
    fn explorer_drops_off_a_cliff_face_and_faces_block_from_below() {
        let engine = TerrainEngine::new(SEEDS[0]);
        let spawn = engine.find_spawn();
        let grid = window_grid(&engine, spawn);
        // A face cell whose run is 1–3 cells tall, with ground directly above and below.
        let mut found = None;
        for cy in -36..36 {
            for cx in -36..36 {
                let Some(c) = grid.cell(cx, cy) else { continue };
                if c.kind != CellKind::Face || c.row != 1 {
                    continue;
                }
                let top = grid.cell(cx, cy - 1);
                // Band cells are top+1 ..= top+depth, so with row == 1 the last band
                // cell is cy + depth - 1 and the ground below the band is cy + depth.
                let Some(low) = grid.cell(cx, cy + c.band_depth as i32 - 1) else {
                    continue;
                };
                let low_below = grid.cell(cx, cy + c.band_depth as i32);
                if top.map_or(false, |t| t.kind == CellKind::Ground)
                    && low.kind == CellKind::Face
                    && low_below.map_or(false, |s| s.kind == CellKind::Ground)
                {
                    found = Some((cx, cy, c));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let (cx, cy, face) = found.expect("a south-facing cliff near spawn");
        let top_cell_y = cy - 1;
        let start = Px::new(cx as f32 * 16.0 + 8.0, top_cell_y as f32 * 16.0 + 10.0);
        let (pos, drops, _) = walk_steps(&engine, start, Vec2::new(0.0, 1.0), 1.0, 60);
        assert_eq!(
            drops.len(),
            1,
            "stepping south off the cliff top drops once"
        );
        let land = engine.cell(cell_x(pos.x), cell_y(pos.y));
        assert_eq!(land.kind, CellKind::Ground);
        let expected_south = cy + face.band_depth as i32;
        assert!(
            cell_y(pos.y) >= expected_south,
            "landing cell {:?} should be at or south of the face run end {expected_south}",
            cell_y(pos.y)
        );
        // From the landing spot, walk north: the face run must block the climb.
        let (pos_back, drops_back, moved) = walk_steps(&engine, pos, Vec2::new(0.0, -1.0), 1.0, 80);
        assert!(drops_back.is_empty(), "climbing a face must not drop");
        assert!(
            cell_y(pos_back.y) >= expected_south,
            "the cliff face must block walking north from below (moved {moved} px, now at {pos_back:?})"
        );
    }

    #[test]
    fn try_step_contract_on_a_ramp_border() {
        // Engine-level sanity for the adapter's assumptions: a 1 px step across the ramp
        // top boundary is a Walk in both directions.
        let engine = TerrainEngine::new(SEEDS[0]);
        let spawn = engine.find_spawn();
        let grid = window_grid(&engine, spawn);
        let mut checked = 0;
        for cy in -36..36 {
            for cx in -36..36 {
                let Some(c) = grid.cell(cx, cy) else { continue };
                if c.kind != CellKind::Ramp || c.row != 1 {
                    continue;
                }
                let x = cx as f32 * 16.0 + 8.0;
                let boundary = (c.band_top_y + 1) as f32 * 16.0;
                let above = Px::new(x, boundary - 0.5);
                let on_ramp = Px::new(x, boundary + 0.5);
                assert_eq!(engine.try_step(above, on_ramp), StepOutcome::Walk);
                assert_eq!(engine.try_step(on_ramp, above), StepOutcome::Walk);
                checked += 1;
            }
        }
        assert!(checked > 0, "expected at least one ramp near spawn");
    }

    // ------------------------------------------------------------------
    // Synthetic worlds: exact movement contracts (wall slide, feet-box veto, drops)
    // ------------------------------------------------------------------

    use std::collections::HashMap;
    use terrain_engine::{Cell, CellSource};

    /// A tiny synthetic cell world: unspecified cells are flat Ground at `default_level`.
    struct MockWorld {
        cells: HashMap<(i32, i32), Cell>,
        default_level: u8,
    }

    impl MockWorld {
        fn new(default_level: u8) -> Self {
            Self { cells: HashMap::new(), default_level }
        }

        fn ground(&mut self, x: i32, y: i32, level: u8) {
            self.cells.insert(
                (x, y),
                Cell {
                    kind: CellKind::Ground,
                    biome: Biome::EmeraldMeadow,
                    level,
                    low_level: level,
                    band_top_y: y,
                    band_depth: 0,
                    row: 0,
                },
            );
        }

        /// One harmless face cell (never stepped on in these tests).
        fn face(&mut self, x: i32, y: i32, high: u8, low: u8) {
            self.cells.insert(
                (x, y),
                Cell {
                    kind: CellKind::Face,
                    biome: Biome::EmeraldMeadow,
                    level: high,
                    low_level: low,
                    band_top_y: y - 1,
                    band_depth: high - low,
                    row: 1,
                },
            );
        }

        /// A straight stair run on column `x`: cells `top+1 ..= top+depth` are Ramp with z
        /// going from `high*16` at the north edge of `top+1` to `low*16` at the south edge
        /// of `top+depth`.
        fn ramp_column(&mut self, x: i32, top: i32, depth: u8, high: u8, low: u8) {
            for j in 1..=depth as i32 {
                self.cells.insert(
                    (x, top + j),
                    Cell {
                        kind: CellKind::Ramp,
                        biome: Biome::EmeraldMeadow,
                        level: high,
                        low_level: low,
                        band_top_y: top,
                        band_depth: depth,
                        row: j as u8,
                    },
                );
            }
        }
    }

    impl CellSource for MockWorld {
        fn cell_at(&self, cx: i32, cy: i32) -> Cell {
            self.cells.get(&(cx, cy)).copied().unwrap_or(Cell {
                kind: CellKind::Ground,
                biome: Biome::EmeraldMeadow,
                level: self.default_level,
                low_level: self.default_level,
                band_top_y: cy,
                band_depth: 0,
                row: 0,
            })
        }
    }

    #[test]
    fn diagonal_into_a_blocked_x_wall_still_slides_on_y() {
        // East wall (column x = 1 is one level higher); open ground to the south.
        let mut w = MockWorld::new(0);
        for y in -2..=3 {
            w.ground(1, y, 1);
        }
        let start = Px::new(12.0, 8.0);
        let out = advance_explorer(&w, start, Vec2::new(6.0, 4.0));
        assert!(out.drop.is_none());
        assert_eq!(out.pos.x, start.x, "blocked X axis must not move");
        assert_eq!(out.pos.y, 12.0, "Y axis must still slide south");
        // Sliding further: another diagonal push into the wall keeps moving on Y only.
        let out2 = advance_explorer(&w, out.pos, Vec2::new(6.0, 4.0));
        assert_eq!(out2.pos.x, out.pos.x, "X is still blocked, Y still slides");
        assert!(out2.pos.y > out.pos.y);
    }

    #[test]
    fn blocked_both_axes_stays_put_and_blocked_y_keeps_x() {
        // East wall (column x = 1) and south wall (row y = 1) for the cell (0, 0).
        let mut w = MockWorld::new(0);
        for y in -2..=3 {
            w.ground(1, y, 1);
        }
        for x in -2..=3 {
            w.ground(x, 1, 1);
        }
        let start = Px::new(12.0, 12.0);
        let out = advance_explorer(&w, start, Vec2::new(6.0, 6.0));
        assert!(out.drop.is_none());
        assert_eq!(out.pos, start, "both axes are blocked: the explorer stays put");
        let again = advance_explorer(&w, out.pos, Vec2::new(6.0, 6.0));
        assert_eq!(again.pos, start, "a second identical call does not creep");

        // Open east, blocked south: the completed X movement must be kept.
        let mut w2 = MockWorld::new(0);
        for x in -2..=3 {
            w2.ground(x, 1, 1);
        }
        let start = Px::new(4.0, 12.0);
        let out = advance_explorer(&w2, start, Vec2::new(6.0, 6.0));
        assert_eq!(out.pos.x, 10.0, "X axis completes and is kept");
        assert_eq!(out.pos.y, 12.0, "Y axis is blocked by the higher row");
    }

    #[test]
    fn diagonal_along_a_ramp_with_a_wall_slides_up() {
        // Ramp column x = 1 climbing from z=0 (south ground, y >= 32) to z=32
        // (north ground, y < 0). The column x = 0 is a level-2 wall all along the ramp.
        let mut w = MockWorld::new(0);
        for y in -2..=3 {
            w.ground(0, y, 2);
        }
        w.ground(1, -1, 2);
        w.ground(1, 2, 0);
        w.ramp_column(1, -1, 2, 2, 0);

        // Start near the wall on the bottom ramp cell and hold "up-left".
        let mut pos = Px::new(17.0, 30.0);
        let mut drops = 0;
        for _ in 0..26 {
            let out = advance_explorer(&w, pos, Vec2::new(-1.0, -1.0));
            if out.drop.is_some() {
                drops += 1;
            }
            pos = out.pos;
        }
        assert_eq!(drops, 0, "climbing a ramp must never drop");
        assert!(pos.x <= 16.5, "X slid into the wall edge and stopped, got {pos:?}");
        assert!(pos.x >= 15.9, "the wall must still hold the explorer out of column 0, got {pos:?}");
        assert!(pos.y < 10.0, "Y kept climbing the ramp despite the blocked X axis, got {pos:?}");
    }

    #[test]
    fn after_a_ground_ledge_drop_moving_away_works_and_going_back_is_blocked() {
        // East-west ledge: x <= 0 is Ground level 2, x >= 1 is Ground level 0.
        let mut w = MockWorld::new(0);
        for y in -2..=3 {
            w.ground(0, y, 2);
        }
        // Walk east off the edge in 1 px steps.
        let mut pos = Px::new(14.0, 8.0);
        let mut drop = None;
        for _ in 0..6 {
            let out = advance_explorer(&w, pos, Vec2::new(1.0, 0.0));
            pos = out.pos;
            if out.drop.is_some() {
                drop = out.drop;
                break;
            }
        }
        let drop = drop.expect("walking east off the ledge must drop");
        assert_eq!(drop.landing, Px::new(16.0, 8.0), "drop lands 1-2 px into the low cell");
        assert_eq!(pos, drop.landing);

        // Regression: the feet box now overlaps the high cell behind. Moving away must
        // NOT be blocked by that trailing corner.
        let away = advance_explorer(&w, pos, Vec2::new(3.0, 0.0));
        assert!(away.drop.is_none());
        assert_eq!(away.pos.x, 19.0, "moving away east must work right after the drop");
        assert_eq!(away.pos.y, 8.0);
        let side = advance_explorer(&w, away.pos, Vec2::new(0.0, 3.0));
        assert!(side.pos.y > away.pos.y, "moving south right after the drop must work too");

        // Going back toward the high cell is still blocked and never climbs.
        let mut back = away.pos;
        for _ in 0..10 {
            let out = advance_explorer(&w, back, Vec2::new(-1.0, 0.0));
            assert!(out.drop.is_none());
            back = out.pos;
        }
        assert_eq!(cell_x(back.x), 1, "cannot climb back onto the ledge: {back:?}");
        assert!(back.x >= 18.5, "the higher cell stays out of reach: {back:?}");
    }

    #[test]
    fn after_a_ramp_drop_moving_away_works_and_going_back_is_blocked() {
        // High ground at (0, 0) (z = 32); ramp column x = 1 drops from z=32 at y=0 to
        // z=0 at y=32; the rest is low ground.
        let mut w = MockWorld::new(0);
        w.ground(0, 0, 2);
        w.ground(1, -1, 2);
        w.ground(1, 2, 0);
        w.ramp_column(1, -1, 2, 2, 0);

        // Stepping east from the high cell onto the ramp at y = 8 is a drop onto the
        // ramp surface (z = 32 instead of 24).
        let mut pos = Px::new(14.0, 8.0);
        let mut drop = None;
        for _ in 0..6 {
            let out = advance_explorer(&w, pos, Vec2::new(1.0, 0.0));
            pos = out.pos;
            if out.drop.is_some() {
                drop = out.drop;
                break;
            }
        }
        let drop = drop.expect("stepping onto the lower ramp surface must drop");
        assert_eq!(pos, drop.landing);
        assert_eq!(pos, Px::new(16.0, 8.0));

        // Moving away (east, further onto the ramp) works even though the feet box
        // still overlaps the high cell to the west.
        let away = advance_explorer(&w, pos, Vec2::new(3.0, 0.0));
        assert!(away.drop.is_none());
        assert_eq!(away.pos.x, 19.0, "moving away east on the ramp must work");
        // Walking down the ramp (south) also works.
        let down = advance_explorer(&w, away.pos, Vec2::new(0.0, 2.0));
        assert!(down.drop.is_none(), "walking down a ramp step is a Walk, not a drop");
        assert_eq!(down.pos.y, 10.0);

        // Going back west toward the high cell is blocked and never climbs.
        let mut back = away.pos;
        for _ in 0..10 {
            let out = advance_explorer(&w, back, Vec2::new(-1.0, 0.0));
            assert!(out.drop.is_none());
            back = out.pos;
        }
        assert_eq!(cell_x(back.x), 1, "cannot climb back onto the high cell: {back:?}");
        assert!(back.x >= 18.5, "the high cell stays out of reach: {back:?}");
    }

    #[test]
    fn feet_box_still_refuses_entering_a_new_wall_from_open_ground() {
        // East wall at column x = 1; from open ground the feet box stops the centre
        // 3 px short of the wall (corner would newly overlap the higher cell).
        let mut w = MockWorld::new(0);
        for y in -2..=3 {
            w.ground(1, y, 1);
        }
        let mut pos = Px::new(8.0, 8.0);
        for _ in 0..20 {
            let out = advance_explorer(&w, pos, Vec2::new(1.0, 0.0));
            pos = out.pos;
        }
        assert_eq!(cell_x(pos.x), 0, "never enters the wall cell: {pos:?}");
        assert!(pos.x <= 13.0 + 1e-3, "stops with the feet box touching the wall: {pos:?}");
        assert!(pos.x >= 11.0, "but it does walk up to the wall: {pos:?}");
    }
}
