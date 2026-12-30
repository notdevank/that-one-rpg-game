//! `terrain_smooth` — continuous heightfield terrain + height-projected pixel-art painter
//! for a 3/4 top-down fantasy RPG. No gameplay/visual cell grid anywhere.
//!
//! * **World**: `x` right, `y` DOWN (south/front), `z` = height in world pixels (up).
//! * **Height field** ([`field`]): continuous `z(x, y)` from a **landform grammar** —
//!   flat plains, rolling-hill domes, low basins (feeding lakes, rivers, and coastal sea
//!   via [`hydro`]), sharp-edged mesas with flat tops, and ridged mountain ranges up to
//!   tier 8. Tiers are 28 px (`TIER_PX`), 8 transitions (`0..=8`, `MAX_Z` 256 px). Every
//!   tier boundary is a crisp cliff: `z = base + Σ TIER_PX · smoothstep(0.5 + d_k / w)`
//!   where `d_k` is the true signed world-px distance to the contour `Q = k` and `w` is
//!   3.0 px (`CLIFF_W`) on cliffs. Highland benches also carry subtle stacked-fade
//!   [`noise::gully_fbm`] relief and normalized [`hydro::MacroWorld::sediment`] data.
//! * **Trails & ramps** ([`field`]): a deterministic world-wide network of winding cubic
//!   Bézier trails on a jittered 620 px macro-grid (`TRAIL_CELL`; [`TrailIndex`] gives
//!   exact world-px distance). Every trail is a ramp corridor that widens the tier
//!   transitions it crosses (`RAMP_W · m`, capped) outside active river channels, so
//!   trails climb multi-tier cliffs as walkable sloped cuts while waterfall lips stay crisp.
//! * **Biomes** ([`biome`]): nine biomes from region-scale continuous temperature /
//!   moisture + a mountain elevation overlay; soft blend weights (`biome_weights`) drive
//!   scalloped clump-terrace borders and multi-role fringe blending in the painter (and
//!   [`dither_biome`] for prop scatter), so borders are wide organic transitions with no
//!   hard seams. Palettes live in this crate.
//! * **Painter** ([`paint`]): screen-space 256×256 tiles, painter's algorithm: tall
//!   chunky stone cliff walls with bright sod/snow lip caps, 1 px warm-umber outlines at
//!   lip and base, staggered rock blocks in six tones, optional dark cave arches at the
//!   foot of tall walls, 2–4 row cast shadows; a ground **height hierarchy** (lowland
//!   base tone → upland tones per tier, rolling-hill light/shade bands only on hills, no
//!   global hillshade); calm wave-free rivers, estuaries, waterfalls, and ocean shallows;
//!   narrow winding dirt trail paths; scalloped clump biome blending across ground, lips,
//!   ramps, and wall skins; crisp rims/outlines on rising and sideways cliff edges;
//!   world-anchored details.
//! * **Traversal** ([`movement`]): `try_step` / `advance_explorer` on the continuous
//!   height field (Walk / Drop / Blocked, axis-separated 2 px substeps, 9×5 feet box).
//!   Walls are structural ([`field::is_cliff_sample`] crisp cliff faces + waterfall lips,
//!   exposed as [`movement::HeightField::is_cliff_at`]); walkable soft/ramp/hidden-shoulder
//!   blends are traversed as slopes up to the continuous [`movement::WALK_SLOPE_MAX`]
//!   allowance, with step-up/drop tolerances scaled by the local walk limit. Feet-box
//!   corners veto only newly contacted walls; drops slide to a wall-free landing with a
//!   legal exit, and drops into narrow pits are refused.
//! * **Reachability** ([`reach`]): sampled directed walk graph used to gate
//!   [`SmoothTerrain::find_spawn`] and [`SmoothTerrain::find_biome_sample`].
//! * **Props** ([`props`]): deterministic jittered world-space scatter on gentle ground.

pub mod biome;
pub mod field;
mod grass_paint;
pub mod hash;
pub mod hydro;
pub mod movement;
pub mod noise;
pub mod paint;
pub mod props;
pub mod reach;

pub use biome::{
    Biome, BiomeDef, CliffPalette, DetailStyle, PropKind, PropWeight, RampPalette, Rgb,
    biome_def, biome_weights, biome_weights_coupled, dither_biome,
};
pub use hash::{SplitMix64, hash01, hash2, hash3};
pub use hydro::{
    MACRO_CELL, MACRO_N, MacroWorld, REGION_BORDER, REGION_CORE, REGION_SPAN, RiverMouth,
    RiverSample, RiverSource, WORLD_HALF, region_of, region_seed,
};
pub use field::{
    CLIFF_W, CLIMATE_LATTICE, CRISP_CLIFF_W, ClimateGrid, DIST_CLAMP, HILL_AMP, LATTICE, MAX_Z, Node, NodeGrid,
    PLAIN_BASE, RAMP_CAP, RAMP_EDGE, RAMP_HALF, RAMP_M_SOFT, RAMP_M_WINDOW, RAMP_W,
    RIVER_HALF_NOISE, SOFT_W, STEP_DOWN, STEP_UP, STEP_PX, Sample, SmoothTerrain, TIER_COUNT,
    TIER_PX, TIER_THRESHOLDS, TILE_PX, TRAIL_CELL, TRAIL_CORE_HALF, TRAIL_EDGE, TRAIL_MAX_D,
    TrailIndex, W_SIDE_MAX, W_SIDE_MIN, RAMP_EDGE_MAX, RAMP_HALF_WOBBLE, RAMP_TAPER, WATER_SHALLOW_MAX,
    bilinear_sample, height_of, in_transition, is_beach, is_cliff_sample, is_pool_water, is_water,
    ramp_cluster, ramp_half_world, ramp_mask_from_trail, ramp_mask_of, slope_mag_of, tier_of_sample,
    tier_of_z, tier_profile, tier_width, step_of, tier_z,
};
pub use movement::{
    RAMP_SLOPE_MASK, RAMP_SLOPE_MAX, SLOPE_MAX, WALK_SLOPE_MAX, DropStart, FEET_HALF_H, FEET_HALF_W,
    FlatField, GridField, HeightField, MAX_SUBSTEP_PX, MoveOutcome, Px, RampField, CliffField,
    HillField, SideWallField, StepOutcome, advance_explorer, try_step,
};
pub use paint::{BakedTile, CLIFF_STEP, DETAIL_CELL, WallRun, find_wall_runs};
pub use props::{PROP_CELL, PropSpawn};
pub use grass_paint::{g1_ground_enabled, set_g1_ground_enabled, toggle_g1_ground};
pub use reach::{
    BiomeSample, REACH_STEP, ReachReport, SAMPLE_HALF, SAMPLE_REACH_MIN, SAMPLE_REACH_SHARE_MIN,
    SPAWN_CLIFF_MIN, SPAWN_HALF, SPAWN_MAX_EVALS, SPAWN_RAMP_MIN, SPAWN_REACH_MIN,
    SPAWN_TIERS_MIN, in_ramp_core, reach_report_on, real_reach_count, tile_of_point,
};

/// Deterministic seed list used by the showcase's `N` key and the reachability sweep.
pub const SEEDS: [u64; 8] = [7, 42, 1337, 2025, 31, 9001, 123_456, 5];
