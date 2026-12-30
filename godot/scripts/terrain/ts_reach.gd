class_name TsReach
extends RefCounted
## Reachability gating + spawn / biome-sample search (port of crates/terrain_smooth/
## src/reach.rs). The heavy query methods live on `TsTerrain` (Rust implements them as
## `impl SmoothTerrain`): `terrain.find_spawn()`, `terrain.find_biome_sample(...)`,
## `terrain.gentle_ground_at(...)`, `terrain.reach_report(...)`; this module is the
## free-function facade plus `reach_report_on` / `real_reach_count`, which work on any
## height-field-like object (TsTerrain, TsMovement.GridField, synthetic fields).
##
## Constants mirror reach.rs:
## REACH_STEP 4.0, SPAWN_HALF 48, SAMPLE_HALF 40, SPAWN_REACH_MIN 1500,
## SAMPLE_REACH_MIN 1500, SPAWN_RAMP_MIN 6, SPAWN_CLIFF_MIN 3, SPAWN_TIERS_MIN 2,
## SAMPLE_REACH_SHARE_MIN 60, SPAWN_MAX_EVALS 70, SPAWN_NEAR_TRAIL 190.0,
## STANDABLE_SLOPE 1.0.
##
## `reach_report_on(field, center, step, half)` -> Dictionary with keys `center`, `step`,
## `half`, `samples`, `reachable`, `standable`, `unreachable_standable`, `tier_mask`,
## `start_tier`, `ramp_samples`, `cliff_lips`, `cliffs` (Rust `ReachReport`).
## `find_biome_sample(...)` returns the TsTerrain Dictionary (biome, tile_x, tile_y, x,
## y, z, biome_share, reachable, tier_mask, ramp_samples, cliff_lips, cliffs, ramps,
## tiles_scanned) or null.

const Field := preload("res://scripts/terrain/ts_field.gd")
const Move := preload("res://scripts/terrain/ts_movement.gd")

const REACH_STEP := 4.0
const SPAWN_HALF := 48
const SAMPLE_HALF := 40
const SPAWN_REACH_MIN := 1500
const SAMPLE_REACH_MIN := 1500
const SPAWN_RAMP_MIN := 6
const SPAWN_CLIFF_MIN := 3
const SPAWN_TIERS_MIN := 2
const SAMPLE_REACH_SHARE_MIN := 60
const SPAWN_MAX_EVALS := 70
const SPAWN_NEAR_TRAIL := 190.0
const STANDABLE_SLOPE := 1.0


## Height-only reachability sweep on any height-field-like object (`field` answers
## `height_at`, `is_cliff_at`, `slope_limit_at`, `ramp_mask_at`; a grid field with
## `sample_xy` takes the fast single-sample path).
static func reach_report_on(field, center: Vector2, step: float, half: int) -> Dictionary:
	return Field.reach_report_on(field, center, step, half)


## Reachability report on a `TsTerrain` using a precomputed lattice block.
static func reach_report(terrain, center: Vector2, step: float, half: int) -> Dictionary:
	return terrain.reach_report(center, step, half)


## Reachability measured with the **real walker** (`advance_explorer`: 2 px substeps,
## 9×5 feet box, drop landings) on the same sample grid; conservative lower bound.
static func real_reach_count(field, center: Vector2, step: float, half: int) -> int:
	var n: int = 2 * half + 1
	var ox: float = center.x - float(half) * step
	var oy: float = center.y - float(half) * step
	var si: int = clampi(int(roundf((center.x - ox) / step)), 0, n - 1)
	var sj: int = clampi(int(roundf((center.y - oy) / step)), 0, n - 1)
	var start: int = sj * n + si
	var visited: PackedByteArray = PackedByteArray(); visited.resize(n * n); visited.fill(0)
	var queue: PackedInt32Array = PackedInt32Array(); queue.resize(n * n)
	var qh: int = 0
	var qt: int = 0
	visited[start] = 1
	queue[qt] = start
	qt += 1
	while qh < qt:
		var idx: int = queue[qh]
		qh += 1
		var j: int = idx / n
		var i: int = idx % n
		var a: Vector2 = Vector2(ox + float(i) * step, oy + float(j) * step)
		for dir in [[0, 1], [0, -1], [1, 0], [-1, 0]]:
			var ni: int = i + int(dir[0])
			var nj: int = j + int(dir[1])
			if ni < 0 or nj < 0 or ni >= n or nj >= n:
				continue
			var nidx: int = nj * n + ni
			if visited[nidx] != 0:
				continue
			var out: Dictionary = Move.advance_explorer(field, a, Vector2(float(dir[0]) * step, float(dir[1]) * step))
			var reached: bool = false
			var drop = out["drop"]
			if drop != null:
				var landing: Vector2 = drop["landing"]
				reached = (landing.x - a.x) * float(dir[0]) + (landing.y - a.y) * float(dir[1]) >= step - 0.75
			else:
				var p: Vector2 = out["pos"]
				reached = absf(p.x - (a.x + float(dir[0]) * step)) + absf(p.y - (a.y + float(dir[1]) * step)) <= 0.75
			if reached:
				visited[nidx] = 1
				queue[qt] = nidx
				qt += 1
	return qt


## `terrain.find_spawn()` convenience.
static func find_spawn(terrain) -> Vector2:
	return terrain.find_spawn()


## `terrain.find_biome_sample(...)` convenience: returns Dictionary or null.
static func find_biome_sample(terrain, biome: int, near_tx: int, near_ty: int, max_tiles: int):
	return terrain.find_biome_sample(biome, Vector2i(near_tx, near_ty), max_tiles)


## `terrain.gentle_ground_at(...)` convenience: TsSample or null.
static func gentle_ground_at(terrain, x: float, y: float, max_slope: float):
	return terrain.gentle_ground_at(x, y, max_slope)


## Screen tile `(tx, ty)` a world point is drawn in (columns world x, rows `screen_y`).
static func tile_of_point(x: float, screen_y: float) -> Vector2i:
	return Vector2i(int(floorf(x / 256.0)), int(floorf(screen_y / 256.0)))


## True when `(x, y)` is in a trail/ramp corridor (ramp mask above 0.85).
static func in_ramp_core(terrain, x: float, y: float) -> bool:
	return terrain.ramp_mask_at(x, y) > 0.85


## Grid offset of the k-th tile on the Chebyshev ring `ring` around the origin.
static func ring_offset(ring: int, k: int) -> Vector2i:
	return Field._ring_offset(ring, k)
