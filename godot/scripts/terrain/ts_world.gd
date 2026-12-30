class_name TsWorld
extends RefCounted
## Script-side replacement for the `WorldCore` GDExtension object: one `TsTerrain` for a
## seed, its spawn point, the point/tile queries, the full world-water classifier and
## the explorer movement / prop-collider registry (port of
## godot/rust_core/src/world/{mod.rs,movement.rs,water.rs} + the water rules of
## src/smooth_terrain/water_world.rs).
##
## `scripts/world_core.gd` (`class_name WorldCore`) can simply `extends TsWorld` (or hold
## one) and add `bake_tile()` using the paint modules; every method here matches the
## WorldCore API in docs/research/09-world-core-api.md. A fresh `TsWorld.new()` is already
## started on seed 7 with its spawn computed — construction is expensive (GDScript: the
## origin macro region + find_spawn; see docs/research/11b-gs-terrain-math.md). Call
## `start(seed)` to rebuild (also clears registered colliders).
##
## Methods
## -------
## Lifecycle: `start(seed)`, `seed()`, `find_spawn() -> PackedFloat32Array`, `spawn_z()`.
## Queries: `height_at`, `screen_y_at`, `biome_at`, `is_cliff_at`, `tier_at`,
##   `water_depth_at`, `water_flow_at -> Vector3`, `gradient_at -> Vector2`,
##   `water_info_at(x, y) -> Dictionary`, `sample(x, y) -> Dictionary`,
##   `sample_raw(x, y) -> Dictionary`.
## Movement: `move_explorer(from_x, from_y, dx, dy, opts := {}) -> Dictionary`,
##   `set_tile_colliders(tx, ty, colliders) -> int`, `clear_tile_colliders(tx, ty) -> int`,
##   `clear_colliders()`, `collider_count() -> int`, `solid_blocked(x0, y0, x1, y1) -> bool`.
## Extras: `find_biome_sample(biome, near_tx, near_ty, max_tiles) -> Dictionary`,
##   `terrain_seed_biome_name(i)`, `prop_kind_name(k)`, `prop_variant_count(k)`,
##   `biome_names()`, `prop_kind_names()`, `feet_half_extents()`.
## Extra (not in the old WorldCore): `water_info_at` returns
##   `{"water": bool, "depth": float, "style": int, "fx": float, "fy": float,
##     "speed": float, "coast_water": bool, "fade": float, "estuary": float}` with style
##   0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp — `-1` and zeros when dry.
##   `water_fill(ox, oy, w, h)` bulk-classifies a w×h rect of world points
##   `(ox + c, oy + r)` (see the method docs for the exact layout).
## Properties: `terrain` (`TsTerrain`), `spawn` (Vector2), `seed_value` (int),
##   `colliders` (Array of Vector4, flattened registry; read `set_tile_colliders`).

const Field := preload("res://scripts/terrain/ts_field.gd")
const Move := preload("res://scripts/terrain/ts_movement.gd")
const Hydro := preload("res://scripts/terrain/ts_hydro.gd")
const Biome := preload("res://scripts/terrain/ts_biome.gd")
const Hash := preload("res://scripts/terrain/ts_hash.gd")

const DEFAULT_SEED := 7
const TILE_SIZE := 256
const BIOME_COUNT := 9
const PROP_KIND_COUNT := 14
const FEET_HALF_X := 4.5
const FEET_HALF_Y := 2.6

## Water style codes (Bevy water_world.rs): 0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River,
## 5 Swamp.
const STYLE_OCEAN := 0
const STYLE_BEACH := 1
const STYLE_POND := 2
const STYLE_CENOTE := 3
const STYLE_RIVER := 4
const STYLE_SWAMP := 5

## Active terrain (TsTerrain).
var terrain = null
## Active seed (u64 bits as int).
var seed_value: int = 0
## Spawn feet point (world px).
var spawn: Vector2 = Vector2.ZERO
## Registered prop colliders (flattened `Vector4(x, y, rx, ry)` list, rebuilt on demand).
var colliders: Array = []
var _colliders_by_tile: Dictionary = {}
var _colliders_dirty: bool = true
## Timings of the last `start()` call (ms): terrain build (origin macro region) and
## `find_spawn()`.
var last_build_ms: float = 0.0
var last_spawn_ms: float = 0.0


func _init(seed_in: int = DEFAULT_SEED) -> void:
	start(seed_in)


## Rebuild the world for `seed_in` and recompute the spawn (Rust
## `WorldState::for_seed`: `SmoothTerrain::new` + `terrain.find_spawn()`). Clears the
## collider registry. Expensive: GDScript boot measured in seconds (see 11b).
func start(seed_in: int) -> void:
	var t0: int = Time.get_ticks_usec()
	seed_value = seed_in
	terrain = Field.new(seed_in)
	var t1: int = Time.get_ticks_usec()
	spawn = terrain.find_spawn()
	var t2: int = Time.get_ticks_usec()
	last_build_ms = float(t1 - t0) / 1000.0
	last_spawn_ms = float(t2 - t1) / 1000.0
	_colliders_by_tile.clear()
	colliders.clear()
	_colliders_dirty = false


func seed() -> int:
	return seed_value


## Spawn feet point `[x, y]` (PackedFloat32Array, like WorldCore.find_spawn).
func find_spawn() -> PackedFloat32Array:
	return PackedFloat32Array([spawn.x, spawn.y])


## Ground height at the spawn point.
func spawn_z() -> float:
	return terrain.height_at(spawn.x, spawn.y)


# ======================================================================================
# Point queries
# ======================================================================================

func height_at(x: float, y: float) -> float:
	return terrain.height_at(x, y)


func screen_y_at(x: float, y: float) -> float:
	return y - terrain.height_at(x, y)


func biome_at(x: float, y: float) -> int:
	return terrain.biome_at(x, y)


## Structural cliff/wall predicate the walker uses (`is_cliff_sample || slope > 4.5`).
func is_cliff_at(x: float, y: float) -> bool:
	return terrain.is_cliff_at(x, y)


func tier_at(x: float, y: float) -> int:
	return Field.tier_of_z(terrain.height_at(x, y))


func water_depth_at(x: float, y: float) -> float:
	var s = terrain.sample_at(x, y)
	var r: Array = _classify_light(x, y, s)
	return float(r[1]) if bool(r[0]) else 0.0


## Water current at `(x, y)`: Vector3(fx, fy, speed); `(0, 0, 0)` on dry land / still
## water.
func water_flow_at(x: float, y: float) -> Vector3:
	var s = terrain.sample_at(x, y)
	var r: Array = _classify_light(x, y, s)
	if not bool(r[0]):
		return Vector3.ZERO
	return Vector3(float(r[2]), float(r[3]), float(r[4]))


## Central-difference height gradient `(dz/dx, dz/dy)` (`e = 0.25 px`); `(0, 0)` on
## non-finite input.
func gradient_at(x: float, y: float) -> Vector2:
	return terrain.gradient_at(x, y)


## Combined point query: `{"z", "screen_y", "biome", "cliff", "tier", "water_depth"}`.
func sample(x: float, y: float) -> Dictionary:
	var z: float = terrain.height_at(x, y)
	return {
		"z": z,
		"screen_y": y - z,
		"biome": terrain.biome_at(x, y),
		"cliff": terrain.is_cliff_at(x, y),
		"tier": Field.tier_of_z(z),
		"water_depth": water_depth_at(x, y),
	}


## Raw field sample + coupled biome at `(x, y)` for overlay layers:
## `{"z", "coast", "river", "lake", "biome" (coupled), "biome_argmax", "temp", "moist",
## "elev", "water_table", "slope_macro", "flow_x", "flow_y", "half_w", "rdist", "trail",
## "ramp_w", "soft", "smooth", "valley", "sediment", "lip", "cliffiness", "slope_macro"}`
## (`biome` is the coupled-hydrology biome the painter/props use, argmax of
## `biome_weights_coupled(t, m, elev, slope_macro, water_table)`).
func sample_raw(x: float, y: float) -> Dictionary:
	var s = terrain.sample_at(x, y)
	var tm: Vector2 = terrain.climate_point(x, y)
	var w: PackedFloat32Array = Biome.biome_weights_coupled(tm.x, tm.y, s.elev, s.slope_macro, s.water_table)
	var best: int = 0
	for i in Biome.COUNT:
		if w[i] > w[best]:
			best = i
	return {
		"z": Field.height_of(s),
		"coast": s.coast,
		"river": s.river,
		"lake": terrain.is_lake_at(x, y),
		"biome": best,
		"biome_argmax": Biome.from_climate(tm.x, tm.y, s.elev),
		"temp": tm.x,
		"moist": tm.y,
		"elev": s.elev,
		"water_table": s.water_table,
		"slope_macro": s.slope_macro,
		"flow_x": s.flow_x,
		"flow_y": s.flow_y,
		"half_w": s.half_w,
		"rdist": s.rdist,
		"trail": s.trail,
		"ramp_w": s.ramp_w,
		"soft": s.soft,
		"smooth": s.smooth,
		"valley": s.valley,
		"sediment": s.sediment,
		"lip": s.lip,
		"cliffiness": s.cliffiness,
	}


# ======================================================================================
# World water classification (Bevy src/smooth_terrain/water_world.rs)
# ======================================================================================

## Smooth 2D value noise in `0..1` (water_world.rs `value_noise2`).
static func _value_noise2(seed_bits: int, x: float, y: float) -> float:
	var ix: float = floorf(x)
	var iy: float = floorf(y)
	var fx: float = x - ix
	var fy: float = y - iy
	var ux: float = fx * fx * (3.0 - 2.0 * fx)
	var uy: float = fy * fy * (3.0 - 2.0 * fy)
	var ixi: int = int(ix)
	var iyi: int = int(iy)
	var a: float = Hash.hash01(seed_bits, ixi, iyi)
	var b: float = Hash.hash01(seed_bits, ixi + 1, iyi)
	var c: float = Hash.hash01(seed_bits, ixi, iyi + 1)
	var d: float = Hash.hash01(seed_bits, ixi + 1, iyi + 1)
	var l1: float = a + (b - a) * ux
	var l2: float = c + (d - c) * ux
	return l1 + (l2 - l1) * uy


static func _smoothstep_f(e0: float, e1: float, x: float) -> float:
	var t: float = clampf((x - e0) / (e1 - e0), 0.0, 1.0)
	return t * t * (3.0 - 2.0 * t)


## Light water classifier: depth + flow only (no climate/biome needed). Returns
## `[is_water, depth, fx, fy, speed]`, matching the depth/flow fields of
## `classify_water` in Bevy's water_world.rs.
func _classify_light(x: float, y: float, s) -> Array:
	var seed_bits: int = int(terrain.seed) ^ 0x5EA17E57
	var n1: float = _value_noise2(seed_bits, x * 0.035, y * 0.035) - 0.5
	var n2: float = _value_noise2(seed_bits ^ 0x77, x * 0.11, y * 0.11) - 0.5
	var est_n: float = _value_noise2(seed_bits ^ 0xE57A1CE5, x * 0.085, y * 0.075) - 0.5
	var static_collar: float = 0.0086
	var coast_cover: float = static_collar
	if s.coast > -0.06 and s.coast < 0.06:
		var gy: float = absf(terrain.coast_signed_at(x, y + 1.0) - terrain.coast_signed_at(x, y - 1.0)) * 0.5
		coast_cover = static_collar + gy * 1.35
	var wobble: float = maxf(n1 * 0.004 + n2 * 0.0015 + 0.00275, 0.0)
	var coast_n: float = s.coast + coast_cover + wobble
	if coast_n > 0.0:
		var sr: float = s.river + est_n * 0.35
		var estuary: float = clampf(1.0 - _smoothstep_f(0.90, 1.55, sr), 0.0, 1.0)
		var base_depth: float = clampf(maxf(s.coast, 0.0) * 4.2 + 0.012, 0.01, 1.0)
		var depth: float = clampf(base_depth * (1.0 - 0.22 * estuary), 0.01, 1.0)
		var fx: float = 0.0
		var fy: float = 0.0
		var speed: float = 0.0
		if estuary > 0.02:
			var ln: float = sqrt(s.flow_x * s.flow_x + s.flow_y * s.flow_y)
			if ln > 0.01:
				fx = s.flow_x / ln
				fy = s.flow_y / ln
			else:
				fx = 0.0
				fy = 1.0
			var rd: float = clampf(1.0 - s.river / 0.94, 0.15, 1.0)
			speed = clampf(0.32 + 0.68 * rd, 0.25, 1.0)
		return [true, depth, fx, fy, speed]
	var river_wobble: float = maxf(n1 * 0.10 + n2 * 0.03 + 0.065, 0.0)
	var river_edge: float = 0.98 + river_wobble
	if s.river < river_edge:
		var t: float = clampf((river_edge - s.river) / (river_edge - 0.94), 0.0, 1.0)
		var river_depth: float = clampf(clampf(1.0 - s.river / 0.94, 0.0, 1.0) + t * 0.06, 0.01, 1.0)
		var ln2: float = sqrt(s.flow_x * s.flow_x + s.flow_y * s.flow_y)
		var fx2: float = 1.0
		var fy2: float = 0.0
		if ln2 > 0.01:
			fx2 = s.flow_x / ln2
			fy2 = s.flow_y / ln2
		var coast_up: float = _smoothstep_f(-0.16, 0.0, s.coast)
		var sr2: float = s.river + est_n * 0.35
		var estuary2: float = clampf(coast_up * clampf(1.0 - _smoothstep_f(0.90, 1.55, sr2), 0.0, 1.0), 0.0, 1.0)
		var sea_depth: float = clampf((maxf(s.coast, 0.0) * 4.2 + 0.012) * (1.0 - 0.22 * estuary2), 0.01, 1.0)
		var depth2: float
		if estuary2 > 0.001:
			depth2 = clampf(river_depth + (minf(sea_depth, 0.22) - river_depth) * estuary2, 0.01, 1.0)
		else:
			depth2 = river_depth
		var speed2: float = clampf(0.30 + 0.70 * river_depth, 0.25, 1.0)
		return [true, depth2, fx2, fy2, speed2]
	return [false, 0.0, 0.0, 0.0, 0.0]


## Full classifier with style/fade/estuary, given an already-sampled `s` and the coupled
## biome index. Returns the water info Dictionary or null on dry land.
func _classify_full(x: float, y: float, s, coupled_biome: int):
	var seed_bits: int = int(terrain.seed) ^ 0x5EA17E57
	var n1: float = _value_noise2(seed_bits, x * 0.035, y * 0.035) - 0.5
	var n2: float = _value_noise2(seed_bits ^ 0x77, x * 0.11, y * 0.11) - 0.5
	var est_n: float = _value_noise2(seed_bits ^ 0xE57A1CE5, x * 0.085, y * 0.075) - 0.5
	var static_collar: float = 0.0086
	var coast_cover: float = static_collar
	if s.coast > -0.06 and s.coast < 0.06:
		var gy: float = absf(terrain.coast_signed_at(x, y + 1.0) - terrain.coast_signed_at(x, y - 1.0)) * 0.5
		coast_cover = static_collar + gy * 1.35
	var wobble: float = maxf(n1 * 0.004 + n2 * 0.0015 + 0.00275, 0.0)
	var coast_n: float = s.coast + coast_cover + wobble
	if coast_n > 0.0:
		var sr: float = s.river + est_n * 0.35
		var estuary: float = clampf(1.0 - _smoothstep_f(0.90, 1.55, sr), 0.0, 1.0)
		var base_depth: float = clampf(maxf(s.coast, 0.0) * 4.2 + 0.012, 0.01, 1.0)
		var depth: float = clampf(base_depth * (1.0 - 0.22 * estuary), 0.01, 1.0)
		var lake: bool = terrain.is_lake_at(x, y)
		var style: int
		if lake:
			if coupled_biome == 4:
				style = STYLE_SWAMP
			elif coupled_biome == 7:
				style = STYLE_CENOTE
			else:
				style = STYLE_POND
		elif depth < 0.30:
			style = STYLE_BEACH
		else:
			style = STYLE_OCEAN
		var fx: float = 0.0
		var fy: float = 0.0
		var speed: float = 0.0
		if estuary > 0.02:
			var ln: float = sqrt(s.flow_x * s.flow_x + s.flow_y * s.flow_y)
			if ln > 0.01:
				fx = s.flow_x / ln
				fy = s.flow_y / ln
			else:
				fx = 0.0
				fy = 1.0
			var rd: float = clampf(1.0 - s.river / 0.94, 0.15, 1.0)
			speed = clampf(0.32 + 0.68 * rd, 0.25, 1.0)
		var river_edge_sea: float = 0.98 + maxf(n1 * 0.10 + n2 * 0.03 + 0.065, 0.0)
		var fade: float
		if s.river < river_edge_sea:
			fade = 1.0
		else:
			fade = clampf(coast_n / 0.0015, 0.0, 1.0)
		return {
			"water": true, "depth": depth, "style": style, "fx": fx, "fy": fy,
			"speed": speed, "coast_water": true, "fade": fade, "estuary": estuary,
		}
	var river_wobble: float = maxf(n1 * 0.10 + n2 * 0.03 + 0.065, 0.0)
	var river_edge: float = 0.98 + river_wobble
	if s.river < river_edge:
		var t: float = clampf((river_edge - s.river) / (river_edge - 0.94), 0.0, 1.0)
		var river_depth: float = clampf(clampf(1.0 - s.river / 0.94, 0.0, 1.0) + t * 0.06, 0.01, 1.0)
		var ln2: float = sqrt(s.flow_x * s.flow_x + s.flow_y * s.flow_y)
		var fx2: float = 1.0
		var fy2: float = 0.0
		if ln2 > 0.01:
			fx2 = s.flow_x / ln2
			fy2 = s.flow_y / ln2
		var coast_up: float = _smoothstep_f(-0.16, 0.0, s.coast)
		var sr2: float = s.river + est_n * 0.35
		var estuary2: float = clampf(coast_up * clampf(1.0 - _smoothstep_f(0.90, 1.55, sr2), 0.0, 1.0), 0.0, 1.0)
		var style2: int = STYLE_RIVER
		if coupled_biome == 4 and estuary2 < 0.35:
			style2 = STYLE_SWAMP
		var sea_depth: float = clampf((maxf(s.coast, 0.0) * 4.2 + 0.012) * (1.0 - 0.22 * estuary2), 0.01, 1.0)
		var depth2: float
		if estuary2 > 0.001:
			depth2 = clampf(river_depth + (minf(sea_depth, 0.22) - river_depth) * estuary2, 0.01, 1.0)
		else:
			depth2 = river_depth
		var speed2: float = clampf(0.30 + 0.70 * river_depth, 0.25, 1.0)
		var fade2: float = clampf((river_edge - s.river) / 0.02, 0.0, 1.0)
		return {
			"water": true, "depth": depth2, "style": style2, "fx": fx2, "fy": fy2,
			"speed": speed2, "coast_water": false, "fade": fade2, "estuary": estuary2,
		}
	return null


## Coupled biome index at `(x, y)` from an already-sampled climate and sample.
static func _coupled_biome(t: float, m: float, s) -> int:
	var w: PackedFloat32Array = Biome.biome_weights_coupled(t, m, s.elev, s.slope_macro, s.water_table)
	var best: int = 0
	for i in Biome.COUNT:
		if w[i] > w[best]:
			best = i
	return best


## Full world-water classification at `(x, y)` (Bevy `water_at` depth + style + fade +
## estuary). Returns `{"water": bool, "depth": float, "style": int, "fx": float,
## "fy": float, "speed": float, "coast_water": bool, "fade": float, "estuary": float}`.
## On dry land: water=false, depth=0, style=-1, zeros.
func water_info_at(x: float, y: float) -> Dictionary:
	var s = terrain.sample_at(x, y)
	var tm: Vector2 = terrain.climate_point(x, y)
	var cb: int = _coupled_biome(tm.x, tm.y, s)
	var r: Variant = _classify_full(x, y, s, cb)
	if r == null:
		return {
			"water": false, "depth": 0.0, "style": -1, "fx": 0.0, "fy": 0.0,
			"speed": 0.0, "coast_water": false, "fade": 0.0, "estuary": 0.0,
		}
	return r


## Bulk water classification over a `w × h` rect of world points `(ox + c, oy + r)`
## (c = 0..w-1 columns, r = 0..h-1 rows; index = r * w + c, row-major). Uses one
## `NodeGrid` + `ClimateGrid` for the rect plus the same per-point classifier as
## `water_info_at` (bit-compatible with calling `water_info_at` point by point; the
## classifier is the same function evaluated on the grid's bilinear samples).
## Returns a Dictionary:
##   "ox", "oy" (float), "w", "h" (int),
##   "water": PackedByteArray (w*h, 1 = water, 0 = dry),
##   "style": PackedByteArray (w*h; 0..5 = style, 255 = dry),
##   "coast_water": PackedByteArray (w*h, 0/1),
##   "depth", "fx", "fy", "speed", "fade", "estuary": PackedFloat32Array (w*h; 0 when dry).
## Expensive (builds a node grid + climate grid for the rect): ~1-3 s for 480×270 in
## GDScript. `w` or `h` <= 0 returns empty arrays.
func water_fill(ox: float, oy: float, w: int, h: int) -> Dictionary:
	var count: int = maxi(w, 0) * maxi(h, 0)
	var out_water: PackedByteArray = PackedByteArray(); out_water.resize(count); out_water.fill(0)
	var out_style: PackedByteArray = PackedByteArray(); out_style.resize(count); out_style.fill(255)
	var out_coast: PackedByteArray = PackedByteArray(); out_coast.resize(count); out_coast.fill(0)
	var out_depth: PackedFloat32Array = PackedFloat32Array(); out_depth.resize(count); out_depth.fill(0.0)
	var out_fx: PackedFloat32Array = PackedFloat32Array(); out_fx.resize(count); out_fx.fill(0.0)
	var out_fy: PackedFloat32Array = PackedFloat32Array(); out_fy.resize(count); out_fy.fill(0.0)
	var out_speed: PackedFloat32Array = PackedFloat32Array(); out_speed.resize(count); out_speed.fill(0.0)
	var out_fade: PackedFloat32Array = PackedFloat32Array(); out_fade.resize(count); out_fade.fill(0.0)
	var out_estuary: PackedFloat32Array = PackedFloat32Array(); out_estuary.resize(count); out_estuary.fill(0.0)
	if w <= 0 or h <= 0:
		return {
			"ox": ox, "oy": oy, "w": w, "h": h, "water": out_water, "style": out_style,
			"coast_water": out_coast, "depth": out_depth, "fx": out_fx, "fy": out_fy,
			"speed": out_speed, "fade": out_fade, "estuary": out_estuary,
		}
	var x1: float = ox + float(w - 1)
	var y1: float = oy + float(h - 1)
	var nodes = Field.NodeGrid.new(terrain, ox, oy, x1, y1)
	var climate = Field.ClimateGrid.new(terrain, ox, oy, x1, y1)
	var scratch = Field.Sample.new()
	for r in h:
		var y: float = oy + float(r)
		for c in w:
			var x: float = ox + float(c)
			nodes.sample_xy_into(x, y, scratch)
			var tm: Vector2 = climate.at(x, y)
			var cb: int = _coupled_biome(tm.x, tm.y, scratch)
			var res: Variant = _classify_full(x, y, scratch, cb)
			if res == null:
				continue
			var idx: int = r * w + c
			out_water[idx] = 1
			out_style[idx] = int(res["style"])
			out_coast[idx] = 1 if bool(res["coast_water"]) else 0
			out_depth[idx] = float(res["depth"])
			out_fx[idx] = float(res["fx"])
			out_fy[idx] = float(res["fy"])
			out_speed[idx] = float(res["speed"])
			out_fade[idx] = float(res["fade"])
			out_estuary[idx] = float(res["estuary"])
	return {
		"ox": ox, "oy": oy, "w": w, "h": h, "water": out_water, "style": out_style,
		"coast_water": out_coast, "depth": out_depth, "fx": out_fx, "fy": out_fy,
		"speed": out_speed, "fade": out_fade, "estuary": out_estuary,
	}


# ======================================================================================
# Movement + prop colliders
# ======================================================================================

## Move the explorer feet point (WorldCore.move_explorer).
##
## `opts` (all optional): `"steer"` bool (default false; run the Bevy
## `advance_explorer_smooth` composition: alternate axis order + ±16°/±32° steering fan),
## `"colliders"` (Array of `[x, y, rx, ry]` / dictionaries / Vector4 / PackedVector4Array
## — expanded by 4.5 × 2.6 px; NOT the registered tile colliders), `"allow_fall"` bool
## (default true), `"steer_x"`, `"steer_y"` floats (intended direction for the fan).
## Returns the WorldCore dictionary: `x`, `y`, `drop` (null or {from: Vector2, landing:
## Vector2}), `dropped`, `drop_px`, `drop_from_x/y`, `drop_x/y`, `blocked`,
## `blocked_axes`, `blocked_x`, `blocked_y`, `collider_blocked`, `steered`, `z`,
## `screen_y`, `water_depth`.
func move_explorer(from_x: float, from_y: float, dx: float, dy: float, opts: Dictionary = {}) -> Dictionary:
	var cols: Array = []
	if opts.has("colliders"):
		cols = Move.parse_colliders(opts["colliders"])
	var allow_fall: bool = true
	if opts.has("allow_fall"):
		allow_fall = bool(opts["allow_fall"])
	var steer: bool = false
	if opts.has("steer"):
		steer = bool(opts["steer"])
	var steer_dir = null
	if opts.has("steer_x") and opts.has("steer_y"):
		steer_dir = Vector2(float(opts["steer_x"]), float(opts["steer_y"]))
	var res: Dictionary = Move.move_explorer(terrain, Vector2(from_x, from_y), Vector2(dx, dy), cols, allow_fall, steer_dir, steer)
	var from: Vector2 = res["from"]
	var pos: Vector2 = res["pos"]
	var z: float = terrain.height_at(pos.x, pos.y)
	var out: Dictionary = {}
	out["x"] = pos.x
	out["y"] = pos.y
	out["blocked"] = bool(res["blocked"])
	var axes: int = int(res["blocked_axes"])
	out["blocked_axes"] = axes
	out["blocked_x"] = (axes & 1) != 0
	out["blocked_y"] = (axes & 2) != 0
	var drop = res["drop"]
	if drop != null:
		var df: Vector2 = drop["from"]
		var dl: Vector2 = drop["landing"]
		out["drop"] = {"from": df, "landing": dl}
		out["dropped"] = true
		out["drop_px"] = maxf(terrain.height_at(df.x, df.y) - z, 0.0)
		out["drop_from_x"] = df.x
		out["drop_from_y"] = df.y
		out["drop_x"] = dl.x
		out["drop_y"] = dl.y
	else:
		out["drop"] = null
		out["dropped"] = false
		out["drop_px"] = 0.0
		out["drop_from_x"] = from.x
		out["drop_from_y"] = from.y
		out["drop_x"] = pos.x
		out["drop_y"] = pos.y
	out["collider_blocked"] = bool(res["collider_blocked"])
	out["steered"] = bool(res["steered"])
	out["z"] = z
	out["screen_y"] = pos.y - z
	out["water_depth"] = water_depth_at(pos.x, pos.y)
	return out


## Replace the collider ellipses registered for screen tile `(tx, ty)`. Same entry
## formats as `move_explorer`'s `"colliders"`. Empty clears the tile. Returns the total
## number of registered colliders.
func set_tile_colliders(tx: int, ty: int, colliders_in) -> int:
	var parsed: Array = Move.parse_colliders(colliders_in)
	var key: Vector2i = Vector2i(tx, ty)
	if parsed.is_empty():
		_colliders_by_tile.erase(key)
	else:
		_colliders_by_tile[key] = parsed
	_colliders_dirty = true
	return collider_count()


func clear_tile_colliders(tx: int, ty: int) -> int:
	_colliders_by_tile.erase(Vector2i(tx, ty))
	_colliders_dirty = true
	return collider_count()


func clear_colliders() -> void:
	_colliders_by_tile.clear()
	colliders.clear()
	_colliders_dirty = false


func collider_count() -> int:
	var total: int = 0
	for k in _colliders_by_tile:
		total += _colliders_by_tile[k].size()
	return total


func _refresh_collider_flat() -> void:
	if not _colliders_dirty:
		return
	colliders.clear()
	for k in _colliders_by_tile:
		for c in _colliders_by_tile[k]:
			colliders.append(c)
	_colliders_dirty = false


## True when moving `(x0, y0) -> (x1, y1)` would enter (or press deeper into) a registered
## prop-footprint ellipse (expanded by 4.5 × 2.6 px). Moving out is always allowed.
func solid_blocked(x0: float, y0: float, x1: float, y1: float) -> bool:
	_refresh_collider_flat()
	if colliders.is_empty():
		return false
	return Move.solid_blocked(colliders, Vector2(x0, y0), Vector2(x1, y1))


# ======================================================================================
# Extras
# ======================================================================================

## `terrain.find_biome_sample` with the WorldCore dictionary shape:
## `{"found", "x", "y", "z", "tile_x", "tile_y", "biome_share", "reachable",
## "tiles_scanned"}` (zeros when not found; `max_tiles` is clamped to >= 1).
func find_biome_sample(biome: int, near_tx: int, near_ty: int, max_tiles: int) -> Dictionary:
	var res = null
	if biome >= 0 and biome < BIOME_COUNT:
		res = terrain.find_biome_sample(biome, Vector2i(near_tx, near_ty), maxi(max_tiles, 1))
	if res != null:
		return {
			"found": true, "x": float(res["x"]), "y": float(res["y"]), "z": float(res["z"]),
			"tile_x": int(res["tile_x"]), "tile_y": int(res["tile_y"]),
			"biome_share": float(res["biome_share"]),
			"reachable": int(res["reachable"]),
			"tiles_scanned": int(res["tiles_scanned"]),
		}
	return {
		"found": false, "x": 0.0, "y": 0.0, "z": 0.0, "tile_x": 0, "tile_y": 0,
		"biome_share": 0.0, "reachable": 0, "tiles_scanned": 0,
	}


func terrain_seed_biome_name(biome: int) -> String:
	return Biome.biome_name(biome)


func prop_kind_name(kind: int) -> String:
	return Biome.prop_kind_name(kind)


func prop_variant_count(kind: int) -> int:
	return Biome.prop_variant_count(kind)


func biome_names() -> PackedStringArray:
	return Biome.biome_names()


func prop_kind_names() -> PackedStringArray:
	return Biome.prop_kind_names()


## Feet-box half extents `[4.5, 2.6]` (world px) used to expand prop-footprint ellipses.
func feet_half_extents() -> PackedFloat32Array:
	return PackedFloat32Array([FEET_HALF_X, FEET_HALF_Y])
