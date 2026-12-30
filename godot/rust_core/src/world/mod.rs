//! `WorldCore` — native world core for the Godot port of the smooth-terrain main world.
//!
//! Wraps one `terrain_smooth::SmoothTerrain` for a seed (the same std-only crate the Bevy
//! `--bin terrain` showcase uses) and exposes tile baking, point queries, world water
//! depth and explorer movement to GDScript. The engine-facing class is thin; all logic
//! lives in [`WorldState`] / [`movement`] / [`water`] and is exercised by `cargo test`
//! without Godot.
//!
//! Coordinate conventions (identical to `terrain_smooth` and the Bevy runtime):
//! * world `x` right, world `y` DOWN, height `z` up (world px).
//! * Screen projection: `screen_x = x`, `screen_y = y − z` (1:1 height projection).
//! * Tile `(tx, ty)` is a screen-space 256×256 image covering
//!   `[tx·256, (tx+1)·256) × [ty·256, (ty+1)·256)` in (screen_x, screen_y).
//!   Row `r` of the tile is screen row `ty·256 + r`; pixel `(c, r)` is RGBA8, fully opaque.
//! * Props belong to the tile whose column/row their base (`x`, `screen_y`) falls into:
//!   `x ∈ [tx·256, (tx+1)·256)` and `round(screen_y) ∈ [ty·256, (ty+1)·256)`.

use std::collections::BTreeMap;

use godot::builtin::{
    Array, PackedByteArray, PackedFloat32Array, PackedStringArray, VarDictionary,
};
use godot::classes::RefCounted;
use godot::meta::conv::ByValue;
use godot::meta::{FromGodot, GodotConvert, GodotImmutable, ToGodot};
use godot::prelude::*;

use terrain_smooth::{
    Biome, HeightField, PropKind, PropSpawn, Px, SmoothTerrain, TILE_PX, tier_of_z,
};

pub mod movement;
mod water;
#[cfg(test)]
mod tests;

pub use movement::{Collider, MoveResult};

/// Default world seed (Bevy `SEEDS[0]` / `boot_seed`).
pub const DEFAULT_SEED: u64 = 7;
/// Tile edge in screen pixels (`terrain_smooth::TILE_PX`).
pub const TILE_SIZE: i32 = TILE_PX;
/// Number of biomes (`Biome::COUNT`).
pub const BIOME_COUNT: usize = Biome::COUNT;
/// Number of prop kinds (`PropKind::ALL.len()`).
pub const PROP_KIND_COUNT: usize = PropKind::ALL.len();
/// Runtime feet half extents used to expand prop-footprint ellipses (Bevy runtime
/// `FEET_HALF_X/Y`, 4.5 × 2.6 px).
pub const FEET_HALF_X: f32 = movement::FEET_HALF_X;
/// See [`FEET_HALF_X`].
pub const FEET_HALF_Y: f32 = movement::FEET_HALF_Y;

/// Point query snapshot (see `WorldCore.sample`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleInfo {
    /// Ground height `z` (px).
    pub z: f32,
    /// Projected screen row `y − z`.
    pub screen_y: f32,
    /// Dominant biome.
    pub biome: Biome,
    /// Structural cliff/wall predicate (`<SmoothTerrain as HeightField>::is_cliff_at`).
    pub cliff: bool,
    /// Height tier `0..=8` from `tier_of_z(z)` (the Bevy HUD's tier).
    pub tier: u8,
    /// Normalized world water depth: `0.0` dry, `0.01..=1.0` in water.
    pub water_depth: f32,
}

/// Pure-Rust world state for one seed: the terrain plus its computed spawn point.
pub struct WorldState {
    pub seed: u64,
    pub terrain: SmoothTerrain,
    pub spawn: Px,
}

impl Default for WorldState {
    fn default() -> Self {
        Self::for_seed(DEFAULT_SEED)
    }
}

impl WorldState {
    /// Build the terrain for `seed` and compute its spawn point exactly like the Bevy
    /// runtime boot (`SmoothWorld` + `terrain.find_spawn()`).
    pub fn for_seed(seed: u64) -> Self {
        let terrain = SmoothTerrain::new(seed);
        let spawn = terrain.find_spawn();
        Self {
            seed,
            terrain,
            spawn,
        }
    }

    /// Bake screen-space tile `(tx, ty)`: RGBA8 pixels, props, and the relief bytes
    /// (`R` = surface elevation px, `G` = gloss/wetness, `B` = surface kind 0 ground /
    /// 2 rock-cliff, `A` = elevated flag) from `bake_tile_relief`.
    pub fn bake_tile(&self, tx: i32, ty: i32) -> (terrain_smooth::BakedTile, Vec<u8>) {
        self.terrain.bake_tile_relief(tx, ty)
    }

    /// Ground height `z(x, y)` in px.
    pub fn height_at(&self, x: f32, y: f32) -> f32 {
        self.terrain.height_at(x, y)
    }

    /// Projected screen row `y − z(x, y)`.
    pub fn screen_y_at(&self, x: f32, y: f32) -> f32 {
        y - self.height_at(x, y)
    }

    /// Dominant biome at world `(x, y)` (argmax of the soft blend weights).
    pub fn biome_at(&self, x: f32, y: f32) -> Biome {
        self.terrain.biome_at(x, y)
    }

    /// Structural cliff/wall predicate the walker uses (`is_cliff_sample` or the local
    /// gradient above `WALK_SLOPE_MAX`), via the crate's `HeightField` impl.
    pub fn is_cliff_at(&self, x: f32, y: f32) -> bool {
        <SmoothTerrain as HeightField>::is_cliff_at(&self.terrain, x, y)
    }

    /// Height tier `0..=8` at `(x, y)` (`tier_of_z(z)`, same as the Bevy HUD).
    pub fn tier_at(&self, x: f32, y: f32) -> u8 {
        tier_of_z(self.height_at(x, y))
    }

    /// Normalized world water depth: `0.0` dry, `0.01..=1.0` in water.
    pub fn water_depth_at(&self, x: f32, y: f32) -> f32 {
        water::water_depth_at(&self.terrain, x, y)
    }

    /// Water depth + flow at `(x, y)` (mirrors the Bevy `water_at` classifier).
    pub fn water_sample_at(&self, x: f32, y: f32) -> Option<water::WaterSample> {
        water::classify_water(&self.terrain, x, y)
    }

    /// Height gradient `(dz/dx, dz/dy)` with central differences (`e = 0.25 px`), the same
    /// formula as `movement::HeightField::gradient_at`'s default. `(0, 0)` on non-finite input.
    pub fn gradient_at(&self, x: f32, y: f32) -> (f32, f32) {
        if !x.is_finite() || !y.is_finite() {
            return (0.0, 0.0);
        }
        let e = 0.25f32;
        let gx = (self.height_at(x + e, y) - self.height_at(x - e, y)) / (2.0 * e);
        let gy = (self.height_at(x, y + e) - self.height_at(x, y - e)) / (2.0 * e);
        if gx.is_finite() && gy.is_finite() {
            (gx, gy)
        } else {
            (0.0, 0.0)
        }
    }

    /// Combined point query.
    pub fn sample(&self, x: f32, y: f32) -> SampleInfo {
        let z = self.height_at(x, y);
        SampleInfo {
            z,
            screen_y: y - z,
            biome: self.biome_at(x, y),
            cliff: self.is_cliff_at(x, y),
            tier: tier_of_z(z),
            water_depth: self.water_depth_at(x, y),
        }
    }

    /// One explorer move (see [`movement::move_explorer`]).
    pub fn move_explorer(
        &self,
        from: Px,
        delta: (f32, f32),
        colliders: &[Collider],
        allow_fall: bool,
        steer_dir: Option<(f32, f32)>,
        steer: bool,
    ) -> MoveResult {
        movement::move_explorer(&self.terrain, from, delta, colliders, allow_fall, steer_dir, steer)
    }
}

/// Human name of biome index `i` (`Biome::ALL[i].name()`), `"Unknown"` out of range.
pub fn biome_name(i: i64) -> String {
    if i >= 0 && (i as usize) < Biome::COUNT {
        Biome::ALL[i as usize].name().to_string()
    } else {
        "Unknown".to_string()
    }
}

/// Human name of prop kind index `k` (`PropKind::ALL[k].name()`), `"Unknown"` out of range.
pub fn prop_kind_name_str(k: i64) -> String {
    if k >= 0 && (k as usize) < PROP_KIND_COUNT {
        PropKind::ALL[k as usize].name().to_string()
    } else {
        "Unknown".to_string()
    }
}

/// Variant count of prop kind `k` (e.g. trees 12, rocks 20), `0` out of range.
pub fn prop_variant_count(k: i64) -> i64 {
    if k >= 0 && (k as usize) < PROP_KIND_COUNT {
        PropKind::ALL[k as usize].variant_count() as i64
    } else {
        0
    }
}

/// Convert one baked prop to its GDScript dictionary.
pub fn prop_to_dict(p: &PropSpawn) -> VarDictionary {
    let mut d = VarDictionary::new();
    d.set("kind", p.kind as i64);
    d.set("variant", p.variant as i64);
    d.set("biome", p.biome.index() as i64);
    d.set("x", p.x as f64);
    d.set("y", p.y as f64);
    d.set("screen_y", p.screen_y as f64);
    d
}

/// GDScript-facing options for `move_explorer` (a plain Dictionary on the script side).
///
/// Newtype so it can be a default parameter: `#[opt(default = ...)]` requires
/// `GodotImmutable`, which `VarDictionary` itself does not implement. It converts
/// transparently to/from a `Dictionary` (`Via = VarDictionary`), so GDScript sees a
/// normal `Dictionary = {}` parameter.
#[derive(Clone, Default, Debug)]
pub struct MoveOpts(pub VarDictionary);

impl GodotConvert for MoveOpts {
    type Via = VarDictionary;

    fn godot_shape() -> godot::meta::shape::GodotShape {
        <VarDictionary as GodotConvert>::godot_shape()
    }
}

impl ToGodot for MoveOpts {
    type Pass = ByValue;
    fn to_godot(&self) -> Self::Via {
        self.0.clone()
    }
}

impl FromGodot for MoveOpts {
    fn try_from_godot(via: Self::Via) -> Result<Self, ConvertError> {
        Ok(MoveOpts(via))
    }
}

// SAFETY: MoveOpts is a plain Copy-like wrapper (an immutable default dictionary); the
// default expression below constructs a fresh empty dictionary, and nothing in this crate
// mutates the wrapper stored as a parameter default.
unsafe impl GodotImmutable for MoveOpts {}

impl MoveOpts {
    /// Empty options (`{}`).
    pub fn empty() -> Self {
        MoveOpts(VarDictionary::new())
    }
}

/// Converts a GDScript `Variant` number (int or float) to `f32`.
fn variant_to_f32(v: &Variant) -> Option<f32> {
    if let Ok(x) = v.try_to::<f64>() {
        if x.is_finite() {
            return Some(x as f32);
        }
    }
    if let Ok(i) = v.try_to::<i64>() {
        return Some(i as f32);
    }
    None
}

/// Parse collider entries from a Godot array: `[x, y, rx, ry]` arrays (or
/// `PackedFloat32Array` / `PackedFloat64Array`), dictionaries `{"x","y","rx","ry"}`, or a
/// `PackedVector4Array` of `(x, y, rx, ry)` tuples. Invalid entries are ignored.
pub fn parse_collider_entries(entries: &Array<Variant>) -> Vec<Collider> {
    let mut out = Vec::new();
    for i in 0..entries.len() {
        let entry = entries.at(i);
        if let Ok(arr) = entry.try_to::<Array<Variant>>() {
            if arr.len() >= 4 {
                let vals: Vec<Option<f32>> = (0..4).map(|k| variant_to_f32(&arr.at(k))).collect();
                if let (Some(x), Some(y), Some(rx), Some(ry)) = (vals[0], vals[1], vals[2], vals[3])
                {
                    out.push(Collider { x, y, rx, ry });
                }
            }
        } else if let Ok(d) = entry.try_to::<VarDictionary>() {
            // Dictionaries are tested before the packed arrays (a typed-array conversion must
            // never swallow a dictionary entry).
            let get = |k: &str| d.get(k).and_then(|v| variant_to_f32(&v));
            if let (Some(x), Some(y), Some(rx), Some(ry)) =
                (get("x"), get("y"), get("rx"), get("ry"))
            {
                out.push(Collider { x, y, rx, ry });
            }
        } else if let Ok(arr) = entry.try_to::<PackedFloat32Array>() {
            if arr.len() >= 4 {
                out.push(Collider {
                    x: arr[0],
                    y: arr[1],
                    rx: arr[2],
                    ry: arr[3],
                });
            }
        } else if let Ok(arr) = entry.try_to::<PackedFloat64Array>() {
            if arr.len() >= 4 {
                out.push(Collider {
                    x: arr[0] as f32,
                    y: arr[1] as f32,
                    rx: arr[2] as f32,
                    ry: arr[3] as f32,
                });
            }
        } else if let Ok(arr) = entry.try_to::<PackedVector4Array>() {
            for k in 0..arr.len() {
                let v = arr[k];
                out.push(Collider {
                    x: v.x,
                    y: v.y,
                    rx: v.z,
                    ry: v.w,
                });
            }
        }
    }
    out
}

/// Parse `"colliders"` from a Variant (Array of entries, or a `PackedVector4Array` of
/// `(x, y, rx, ry)` tuples). Invalid input yields an empty list.
pub fn parse_colliders(v: &Variant) -> Vec<Collider> {
    if let Ok(entries) = v.try_to::<Array<Variant>>() {
        return parse_collider_entries(&entries);
    }
    if let Ok(arr) = v.try_to::<PackedVector4Array>() {
        return (0..arr.len())
            .map(|k| {
                let p = arr[k];
                Collider {
                    x: p.x,
                    y: p.y,
                    rx: p.z,
                    ry: p.w,
                }
            })
            .collect();
    }
    Vec::new()
}

/// Parsed `move_explorer` options: `(colliders, allow_fall, steer_dir, steer)`.
pub fn parse_move_opts(d: &VarDictionary) -> (Vec<Collider>, bool, Option<(f32, f32)>, bool) {
    let colliders = d
        .get("colliders")
        .map(|v| parse_colliders(&v))
        .unwrap_or_default();
    let allow_fall = d
        .get("allow_fall")
        .and_then(|v| v.try_to::<bool>().ok())
        .unwrap_or(true);
    let steer = d
        .get("steer")
        .and_then(|v| v.try_to::<bool>().ok())
        .unwrap_or(false);
    let sx = d.get("steer_x").and_then(|v| variant_to_f32(&v));
    let sy = d.get("steer_y").and_then(|v| variant_to_f32(&v));
    let steer_dir = match (sx, sy) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };
    (colliders, allow_fall, steer_dir, steer)
}

/// RefCounted Godot class wrapping [`WorldState`] (the smooth-terrain main world).
///
/// A fresh `WorldCore.new()` is already started on seed 7 (`DEFAULT_SEED`, Bevy
/// `SEEDS[0]`) with its spawn computed, so every query/bake/move method is usable
/// immediately. Call `start(seed)` to rebuild for another seed (this is expensive: it
/// generates the terrain's origin hydrology and runs the reachability spawn search).
#[derive(GodotClass)]
#[class(base=RefCounted, init)]
pub struct WorldCore {
    base: Base<RefCounted>,
    world: WorldState,
    /// Prop-footprint ellipses registered per screen tile (see `set_tile_colliders`).
    /// Consulted by `solid_blocked()`; NOT applied implicitly by `move_explorer`.
    colliders: BTreeMap<(i32, i32), Vec<Collider>>,
}

/// Convert a [`MoveResult`] to the GDScript dictionary returned by `move_explorer`.
pub fn move_result_to_dict(world: &WorldState, res: &MoveResult) -> VarDictionary {
    let mut d = VarDictionary::new();
    let z = world.height_at(res.pos.x, res.pos.y);
    d.set("x", res.pos.x as f64);
    d.set("y", res.pos.y as f64);
    d.set("blocked", res.blocked);
    d.set("blocked_axes", res.blocked_axes as i64);
    d.set("blocked_x", res.blocked_axes & 1 != 0);
    d.set("blocked_y", res.blocked_axes & 2 != 0);
    match res.drop {
        Some(drop) => {
            let mut dd = VarDictionary::new();
            dd.set("from", Vector2::new(drop.from.x, drop.from.y));
            dd.set("landing", Vector2::new(drop.landing.x, drop.landing.y));
            d.set("drop", &dd);
            d.set("dropped", true);
            d.set("drop_px", (world.height_at(drop.from.x, drop.from.y) - z).max(0.0) as f64);
            d.set("drop_from_x", drop.from.x as f64);
            d.set("drop_from_y", drop.from.y as f64);
            d.set("drop_x", drop.landing.x as f64);
            d.set("drop_y", drop.landing.y as f64);
        }
        None => {
            d.set("drop", &Variant::nil());
            d.set("dropped", false);
            d.set("drop_px", 0.0);
            d.set("drop_from_x", res.from.x as f64);
            d.set("drop_from_y", res.from.y as f64);
            d.set("drop_x", res.pos.x as f64);
            d.set("drop_y", res.pos.y as f64);
        }
    }
    d.set("collider_blocked", res.collider_blocked);
    d.set("steered", res.steered);
    d.set("z", z as f64);
    d.set("screen_y", (res.pos.y - z) as f64);
    d.set("water_depth", world.water_depth_at(res.pos.x, res.pos.y) as f64);
    d
}

#[godot_api]
impl WorldCore {
    // ------------------------------------------------------------------ lifecycle

    /// Rebuilds the world for `seed` (i64 bits cast to u64) and recomputes the spawn with
    /// `terrain.find_spawn()`, like the Bevy boot. Blocks for the generation + spawn
    /// search (see `09-world-core-api.md` for measured timings).
    #[func]
    fn start(&mut self, seed: i64) {
        self.world = WorldState::for_seed(seed as u64);
        self.colliders.clear();
    }

    /// Active seed (`u64` bits exposed as i64).
    #[func]
    fn seed(&self) -> i64 {
        self.world.seed as i64
    }

    /// Spawn point as `[x, y]` world px (feet point, walkable dry ground near the origin).
    #[func]
    fn find_spawn(&self) -> PackedFloat32Array {
        let p = self.world.spawn;
        PackedFloat32Array::from(vec![p.x, p.y])
    }

    /// Ground height `z` at the spawn point (px); convenience for the player setup.
    #[func]
    fn spawn_z(&self) -> f64 {
        let p = self.world.spawn;
        self.world.height_at(p.x, p.y) as f64
    }

    // ------------------------------------------------------------------ tile baking

    /// Bakes screen-space tile `(tx, ty)` via `SmoothTerrain::bake_tile_relief`.
    ///
    /// Returns a Dictionary:
    /// * `"pixels"`: `PackedByteArray` of `256·256·4 = 262144` RGBA8 bytes, row-major,
    ///   fully opaque. Covers screen rect `[tx·256,(tx+1)·256) × [ty·256,(ty+1)·256)`.
    /// * `"props"`: `Array[Dictionary]`, each `{"kind": int, "variant": int, "biome": int,
    ///   "x": float, "y": float, "screen_y": float}` (x/y world px, screen_y = y − z).
    ///   Sorted by (screen_y, x, kind, variant); every prop belongs to exactly one tile.
    /// * `"relief"`: `PackedByteArray` of `256·256·4` bytes from `bake_tile_relief`
    ///   (R = surface elevation px, G = gloss/wetness, B = surface kind 0 ground /
    ///   2 rock-cliff, A = elevated flag) — the Bevy relief overlay data.
    #[func]
    fn bake_tile(&self, tx: i64, ty: i64) -> VarDictionary {
        let (baked, relief) = self.world.bake_tile(tx as i32, ty as i32);
        let mut props: Array<VarDictionary> = Array::new();
        for p in &baked.props {
            props.push(&prop_to_dict(p));
        }
        let mut d = VarDictionary::new();
        d.set("pixels", &PackedByteArray::from(baked.pixels));
        d.set("props", &props);
        d.set("relief", &PackedByteArray::from(relief));
        d
    }

    /// Size in pixels of one baked tile edge (256).
    #[func]
    fn tile_px(&self) -> i64 {
        TILE_SIZE as i64
    }

    // ------------------------------------------------------------------ point queries

    /// Ground height `z(x, y)` in px.
    #[func]
    fn height_at(&self, x: f64, y: f64) -> f64 {
        self.world.height_at(x as f32, y as f32) as f64
    }

    /// Projected screen row at world `(x, y)`: `y − z(x, y)`.
    #[func]
    fn screen_y_at(&self, x: f64, y: f64) -> f64 {
        self.world.screen_y_at(x as f32, y as f32) as f64
    }

    /// Dominant biome index at world `(x, y)` (0..8, see `09-world-core-api.md`).
    #[func]
    fn biome_at(&self, x: f64, y: f64) -> i64 {
        self.world.biome_at(x as f32, y as f32).index() as i64
    }

    /// Structural cliff / wall predicate at world `(x, y)` (the walker's `is_cliff_at`:
    /// `is_cliff_sample` or local gradient above `WALK_SLOPE_MAX`).
    #[func]
    fn is_cliff_at(&self, x: f64, y: f64) -> bool {
        self.world.is_cliff_at(x as f32, y as f32)
    }

    /// Height tier `0..=8` at world `(x, y)` (`tier_of_z(z)`, same as the Bevy HUD).
    #[func]
    fn tier_at(&self, x: f64, y: f64) -> i64 {
        self.world.tier_at(x as f32, y as f32) as i64
    }

    /// Normalized world water depth at world `(x, y)`: `0.0` on dry land, `0.01..=1.0` in
    /// water (`0` waterline → `1` deepest). Same rules as the Bevy world water
    /// (`water_world.rs::classify_water` depth; see `09-world-core-api.md`).
    #[func]
    fn water_depth_at(&self, x: f64, y: f64) -> f64 {
        self.world.water_depth_at(x as f32, y as f32) as f64
    }

    /// Combined point query: `{"z", "screen_y", "biome", "cliff", "tier", "water_depth"}`.
    #[func]
    fn sample(&self, x: f64, y: f64) -> VarDictionary {
        let s = self.world.sample(x as f32, y as f32);
        let mut d = VarDictionary::new();
        d.set("z", s.z as f64);
        d.set("screen_y", s.screen_y as f64);
        d.set("biome", s.biome.index() as i64);
        d.set("cliff", s.cliff);
        d.set("tier", s.tier as i64);
        d.set("water_depth", s.water_depth as f64);
        d
    }

    // ------------------------------------------------------------------ movement

    /// Moves the explorer feet point from `(from_x, from_y)` by `(dx, dy)` world px.
    ///
    /// **Default = one crate `terrain_smooth::advance_explorer` query** on the
    /// `SmoothTerrain` height field (axis-separated ≤ 2 px substeps, 9×5 feet box,
    /// structural cliff walls, a drop resolved to a landing at the cliff base; drops are
    /// always reported). This is what `WorldPlayer` consumes: it runs the Bevy
    /// `advance_explorer_smooth` orchestration (allow_fall filter, alternate axis order,
    /// steering fan, prop veto via `solid_blocked()`) itself around this single query.
    /// Deterministic.
    ///
    /// `opts` (Dictionary, all keys optional; pass `{}` or use the 4-argument call):
    /// * `"steer"`: bool (default **false**) — when true, run the Bevy
    ///   `advance_explorer_smooth` composition inside this call instead: direct step, then
    ///   alternate y-then-x and the ±16°/±32° steering fan around the intended direction,
    ///   scored by progress minus an angle penalty. Do not combine with WorldPlayer's own
    ///   orchestration.
    /// * `"colliders"`: Array of `[x, y, rx, ry]` world-px ellipses (or dictionaries with
    ///   those keys, or a `PackedVector4Array` of `(x, y, rx, ry)`) — solid prop footprints
    ///   for this call only, expanded by the 4.5 × 2.6 px feet half extents; a landing /
    ///   endpoint inside one is refused (moving out of / away from an ellipse is always
    ///   allowed). Only consulted when `steer` is true or `colliders` is non-empty; the
    ///   colliders registered with `set_tile_colliders()` are **not** applied here.
    /// * `"allow_fall"`: bool (default `true`) — when false a cliff drop is not taken
    ///   (position stays at `(from_x, from_y)` and `drop` is null; with `steer` true the
    ///   search slides along the ledge instead).
    /// * `"steer_x"`, `"steer_y"`: floats — intended input direction for the steering fan
    ///   and score (only with `steer` true; defaults to the normalised `(dx, dy)`).
    ///
    /// Returns a Dictionary:
    /// * `"x"`, `"y"`: final feet point (float, world px; equals the drop landing when a
    ///   drop happened).
    /// * `"drop"`: `null` or `{"from": Vector2, "landing": Vector2}` — the crate
    ///   `DropStart` (where the step left the ledge and where `slide_to_rest` landed).
    ///   `WorldPlayer.normalize_outcome` accepts exactly this shape.
    /// * `"dropped"`: bool — convenience mirror of `drop != null`.
    /// * `"drop_px"`: height lost (start z − landing z, clamped ≥ 0; `0.0` without drop).
    /// * `"blocked"`: bool — the exact requested displacement was not achieved (wall,
    ///   collider or steering slide). False for a clean full step, a partial slide from
    ///   the walker that still moved, and for a drop. More precisely: true when the
    ///   outcome is not a drop and either requested axis fell short by > 0.05 px.
    /// * `"blocked_axes"`: int bitmask (1 = x, 2 = y) of short axes; `"blocked_x"` /
    ///   `"blocked_y"`: bools for convenience.
    /// * `"collider_blocked"`: bool — some candidate was refused by a collider ellipse.
    /// * `"steered"`: bool — the accepted move came from the alternate-order / steering
    ///   fan fallback (always false in the default crate-query mode).
    /// * `"z"`, `"screen_y"`: ground height and projected row at the final point.
    /// * `"water_depth"`: normalized water depth at the final point (`0.0` dry).
    #[func]
    fn move_explorer(
        &self,
        from_x: f64,
        from_y: f64,
        dx: f64,
        dy: f64,
        #[opt(default = MoveOpts::empty())] opts: MoveOpts,
    ) -> VarDictionary {
        let (colliders, allow_fall, steer_dir, steer) = parse_move_opts(&opts.0);
        let res = self.world.move_explorer(
            Px::new(from_x as f32, from_y as f32),
            (dx as f32, dy as f32),
            &colliders,
            allow_fall,
            steer_dir,
            steer,
        );
        move_result_to_dict(&self.world, &res)
    }

    /// Central-difference height gradient `(dz/dx, dz/dy)` at world `(x, y)` (`e = 0.25 px`,
    /// the same formula as `HeightField::gradient_at`). Used by `WorldPlayer` for the
    /// slope speed factor and walker descent; `Vector2(0, 0)` for non-finite input.
    #[func]
    fn gradient_at(&self, x: f64, y: f64) -> Vector2 {
        let (gx, gy) = self.world.gradient_at(x as f32, y as f32);
        Vector2::new(gx, gy)
    }

    /// Water current at world `(x, y)` as `Vector3(fx, fy, speed)`: unit-ish flow direction
    /// in world axes and normalized strength `0..=1`; `Vector3(0, 0, 0)` on dry land or
    /// still water. Same rules as the Bevy `water_world::classify_water` flow fields.
    #[func]
    fn water_flow_at(&self, x: f64, y: f64) -> Vector3 {
        match self.world.water_sample_at(x as f32, y as f32) {
            Some(w) => Vector3::new(w.fx, w.fy, w.speed),
            None => Vector3::new(0.0, 0.0, 0.0),
        }
    }

    // ------------------------------------------------------------------ prop colliders

    /// Replaces the prop-footprint ellipses registered for screen tile `(tx, ty)`
    /// (accepts the same entries as `move_explorer` `"colliders"`: `[x, y, rx, ry]`
    /// world-px arrays, dictionaries, or a `PackedVector4Array`). Pass an empty array to
    /// clear the tile (call it when the tile is unloaded). Returns the total number of
    /// registered colliders. These colliders are consulted only by `solid_blocked()`, so
    /// `WorldPlayer`'s own orchestration can veto prop footprints exactly like the Bevy
    /// runtime's `ChunkCache` colliders; `start()` clears the registry.
    #[func]
    fn set_tile_colliders(&mut self, tx: i64, ty: i64, colliders: Variant) -> i64 {
        let parsed = parse_colliders(&colliders);
        let key = (tx as i32, ty as i32);
        if parsed.is_empty() {
            self.colliders.remove(&key);
        } else {
            self.colliders.insert(key, parsed);
        }
        self.collider_count()
    }

    /// Removes the colliders registered for tile `(tx, ty)`. Returns the new total count.
    #[func]
    fn clear_tile_colliders(&mut self, tx: i64, ty: i64) -> i64 {
        self.colliders.remove(&(tx as i32, ty as i32));
        self.collider_count()
    }

    /// Removes every registered prop collider.
    #[func]
    fn clear_colliders(&mut self) {
        self.colliders.clear();
    }

    /// Total number of registered prop colliders across all tiles.
    #[func]
    fn collider_count(&self) -> i64 {
        self.colliders.values().map(|v| v.len() as i64).sum()
    }

    /// True when moving from `(x0, y0)` to `(x1, y1)` would enter (or press deeper into)
    /// a registered prop-footprint ellipse — exact Bevy runtime `solid_blocked` rule: the
    /// player's feet box is tested as the footprint ellipse expanded by 4.5 × 2.6 px, and
    /// a move that starts inside/on an ellipse and does not press deeper is allowed
    /// (moving out is always possible). `false` when no colliders are registered.
    #[func]
    fn solid_blocked(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
        if self.colliders.is_empty() {
            return false;
        }
        let flat: Vec<Collider> = self.colliders.values().flatten().copied().collect();
        movement::solid_blocked(
            &flat,
            Px::new(x0 as f32, y0 as f32),
            Px::new(x1 as f32, y1 as f32),
        )
    }

    // ------------------------------------------------------------------ extras

    /// Finds a terrain-rich, walkable sample of biome `biome` near screen tile
    /// `(near_tx, near_ty)` (crate `SmoothTerrain::find_biome_sample`; can scan up to
    /// `max_tiles` tiles and is expensive — call on demand, not per frame).
    /// Returns `{"found": bool, "x": float, "y": float, "z": float, "tile_x": int,
    /// "tile_y": int, "biome_share": float, "reachable": int, "tiles_scanned": int}`.
    #[func]
    fn find_biome_sample(
        &self,
        biome: i64,
        near_tx: i64,
        near_ty: i64,
        max_tiles: i64,
    ) -> VarDictionary {
        let mut d = VarDictionary::new();
        let found = if biome >= 0 && (biome as usize) < Biome::COUNT {
            self.world.terrain.find_biome_sample(
                Biome::ALL[biome as usize],
                (near_tx as i32, near_ty as i32),
                max_tiles.max(1) as u32,
            )
        } else {
            None
        };
        match found {
            Some(s) => {
                d.set("found", true);
                d.set("x", s.pos.x as f64);
                d.set("y", s.pos.y as f64);
                d.set("z", s.z as f64);
                d.set("tile_x", s.tile_x as i64);
                d.set("tile_y", s.tile_y as i64);
                d.set("biome_share", s.biome_share as f64);
                d.set("reachable", s.reachable as i64);
                d.set("tiles_scanned", s.tiles_scanned as i64);
            }
            None => {
                d.set("found", false);
                d.set("x", 0.0);
                d.set("y", 0.0);
                d.set("z", 0.0);
                d.set("tile_x", 0i64);
                d.set("tile_y", 0i64);
                d.set("biome_share", 0.0);
                d.set("reachable", 0i64);
                d.set("tiles_scanned", 0i64);
            }
        }
        d
    }

    /// Human name of biome index `biome` (0..8), `"Unknown"` out of range.
    #[func]
    fn terrain_seed_biome_name(&self, biome: i64) -> String {
        biome_name(biome)
    }

    /// Human name of prop kind `kind` (0..13), `"Unknown"` out of range.
    #[func]
    fn prop_kind_name(&self, kind: i64) -> String {
        prop_kind_name_str(kind)
    }

    /// Number of sprite variants of prop kind `kind` (0 out of range).
    #[func]
    fn prop_variant_count(&self, kind: i64) -> i64 {
        prop_variant_count(kind)
    }

    /// Feet-box half extents `[4.5, 2.6]` (world px) used to expand prop-footprint
    /// ellipses in `move_explorer` colliders.
    #[func]
    fn feet_half_extents(&self) -> PackedFloat32Array {
        PackedFloat32Array::from(vec![FEET_HALF_X, FEET_HALF_Y])
    }

    /// All biome names in index order (9 entries).
    #[func]
    fn biome_names(&self) -> PackedStringArray {
        let v: Vec<GString> = (0..BIOME_COUNT as i64)
            .map(|i| GString::from(&biome_name(i)))
            .collect();
        PackedStringArray::from(v)
    }

    /// All prop kind names in index order (14 entries).
    #[func]
    fn prop_kind_names(&self) -> PackedStringArray {
        let v: Vec<GString> = (0..PROP_KIND_COUNT as i64)
            .map(|i| GString::from(&prop_kind_name_str(i)))
            .collect();
        PackedStringArray::from(v)
    }
}
