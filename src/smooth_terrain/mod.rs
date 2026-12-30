//! Smooth heightfield terrain showcase: continuous `z(x, y)` height field, height-
//! projected pixel-art painter, traversal (`try_step` / `advance_explorer`), reachability
//! gating, props and the Bevy 0.20 runtime (`--bin terrain`; static previews via
//! `--bin terrain_preview`).
//!
//! The generation, painting and traversal engine itself is the std-only
//! `crates/terrain_smooth` crate; this module only adapts it to Bevy and to the shared
//! pixel sprites in [`crate::terrain::art`].
//!
//! * [`art`] — maps smooth-terrain biomes / prop kinds onto the shared
//!   `crate::terrain::art` sprites (14 prop kinds + legacy 2-frame explorer wrapper).
//! * [`anim`] — pure `PlayerAnimator` state machine: distance-synced walk/run stride and
//!   footfalls, split jump phases, cliff-fall flutter, landing priority, turn/skid, wall
//!   push, and the breathing idle with blink + glance beats. Art lives in
//!   [`crate::player_art`] (8-direction base-mannequin sheets in `assets/hero/`, native 20×32
//!   cells, idle/walk/run/jump/float art mapped onto 13 clips × 8 facings).
//! * [`camera`] — pure terrain-aware camera follow: tracks the height-projected feet
//!   position `(x, y − z)` with separate critically damped springs, a vertical
//!   deadband, eased look-ahead, a fall leash and teleport reset, so climbing or dropping
//!   off mountains never leaves the explorer behind.
//! * [`locomotion`] — pure procedural ground locomotion: smoothed acceleration/braking,
//!   slope-aware speed, Walk/Run gait hysteresis, surface-aware stride cadence and the
//!   rough-contour steering fan used by the runtime.
//! * [`fx`] — pooled, deterministic, biome-aware player particle FX (`PlayerFxQueue` /
//!   `PlayerFxPlugin`): footsteps, takeoff, apex glints, tiered landings, skid/bump scuffs,
//!   plus the static FX preview helpers. The runtime requests only these player-caused
//!   bursts; it no longer spawns ambient motes around the explorer (the ambient API stays
//!   in `fx` for previews/opt-in use).
//! * [`occlusion`] — per-pixel terrain occlusion for the explorer's sprite layers: the
//!   player's `SpriteMaterial` shader depth-tests against the relief view elevation map,
//!   hiding it behind mountains / cliffs while keeping it in front of the terrain it
//!   stands on.
//! * [`runtime`] — streaming screen-space tile cache, procedural-locomotion player
//!   movement/drop/hop, y-sorted props, full animation/FX wiring and the HUD. Runs in
//!   `--bin terrain`.
//! * [`swim`] — pure depth-based wading/swimming rules: posture thresholds, depth-scaled
//!   speed, hop power, current drag, wade submersion rows and water tint bands.
//! * [`water_world`] — real open-world water: the project's `WaterSim` wave PDE and
//!   `world_water.wesl` shader (pond/river/swamp/beach-ocean palettes, caustics, foam, sky
//!   and shoreline reflections) driven by the smooth terrain's hydrology and `water_beds`,
//!   with wading/swimming wake furrows, footstep/stroke ripples and a world-anchored foam
//!   wake trail.
//! * [`world_life`] / [`water_live`] — static procedural water rocks, shore stones, reeds,
//!   lotus lilies and roaming fish/critters.
//! * [`shader_fx`] — the Shader Lab's WESL effects brought into the game: live foliage sway
//!   (`shaders/foliage_sway.wesl`), 2-pass unified sprite shadows
//!   (`shaders/sprite_shadow.wesl` + `shaders/shadow_composite.wesl`), atmosphere grade /
//!   god rays / glow pools (`shaders/atmosphere.wesl`), and HDR bloom on the game camera.
//! * [`sky`] — the live sky stack: procedural equirect sky pass + world-anchored cloud-shadow
//!   map (`sky_pass.wesl`), cloud-shadow composite (`shaders/cloud_shadow.wesl`), night
//!   tint (`night_tint.wesl`), the shared day/night `SkyState` clock + mood presets and
//!   world-anchored HDR fireflies.
//! * [`relief`] — terrain relief & proper heightfield shadows: per-tile elevation/kind data
//!   baked with the painted tile (`bake_tile_relief`), view-space world data, an offscreen
//!   heightfield shadow-mask ray march (`shaders/terrain_relief_mask.wesl`), contact AO +
//!   form shading + sun/moon catch on rock faces (`shaders/terrain_relief.wesl`, surface
//!   pass) and dithered neutral heightfield cast shadows above the world sprites (shadow
//!   pass); `F` toggles.

pub mod anim;
pub mod art;
pub mod camera;
pub mod fire;
pub mod fire_art;
pub mod fx;
pub mod locomotion;
pub mod occlusion;
pub mod relief;
pub mod rock_shade;
pub mod runtime;
pub mod shader_fx;
pub mod sky;
pub mod swim;
pub mod water_live;
pub mod water_world;
pub mod weather;
pub mod world_life;

pub use anim::{AnimEvents, AnimInput, LandEvent, PlayerAnimator, StepEvent, StepSide};
pub use crate::player_art::{PLAYER_H, PLAYER_W, PlayerAnim};
pub use art::{Facing, SpriteImage, art_biome, art_prop_kind, player_frame, player_shadow, prop_sprite};
pub use fx::{
    FX_POOL_SIZE, FootSide, FxPalette, PlayerFxEvent, PlayerFxPlugin, PlayerFxQueue, PlayerFxSet,
    PlayerFxSim, ambient_flavor, theme_palette,
};
pub use fire::{
    FIRE_CELL_PX, FireLightSample, FireLights, FirePlugin, FireSite, FireSiteCache,
};
pub use swim::{
    FLOAT_SUBMERGE_PX, SWIM_DEPTH, SWIM_SPEED_MULT, WATER_DRY_MAX, WADE_ANKLE_MAX,
    WADE_KNEE_MAX, WaterPosture, can_hop, current_push, depth_water_tint, hop_velocity,
    speed_multiplier,
};
pub use terrain_smooth::{SEEDS, advance_explorer};
pub use runtime::{
    CameraRig, ChunkCache, DropStart, Explorer, MoveOutcome, PlayerArt, PropArt,
    SmoothTerrainPlugin, SmoothWorld, VIEW_H, VIEW_W, WINDOW_SCALE, boot_seed,
};
