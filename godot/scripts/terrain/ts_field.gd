class_name TsTerrain
extends RefCounted
## Continuous world height field (port of crates/terrain_smooth/src/field.rs):
## landform grammar, tier contours, trail network, ramps, climate helpers, the
## `SmoothTerrain` point/tile query object, and the reachability-gated spawn queries
## (`find_spawn`, `find_biome_sample`) that Rust implements in `reach.rs` as
## `impl SmoothTerrain`.
##
## Construction
## ------------
##     var terrain := TsTerrain.new(seed)      # builds the origin MacroWorld eagerly
##     var nodes: TsTerrain.NodeGrid = terrain.tile_grids(tx, ty)[0]
##     var z: float = terrain.height_at(x, y)
##
## `TsTerrain.new(seed)` is expensive (GDScript: seconds — the origin macro region is
## generated; see docs/research/11b-gs-terrain-math.md for measured timings). Build one
## per seed and reuse it.
##
## Rust -> GDScript mapping
## ------------------------
## * `SmoothTerrain` -> `TsTerrain`. `Sample` -> `TsSample` (ts_sample.gd).
## * `Terrain::Sample` fields keep their Rust names. `d` is `PackedFloat32Array(8)`.
## * `NodeGrid` -> `TsTerrain.NodeGrid`, `ClimateGrid` -> `TsTerrain.ClimateGrid`,
##   `TrailIndex` -> `TsTerrain.TrailIndex`, `Seeds` -> `TsTerrain.Seeds` (inner classes;
##   construct with `TsTerrain.NodeGrid.new(terrain, x0, y0, x1, y1)` etc.).
## * `terrain.seeds` is a `TsTerrain.Seeds` object with the Rust field names (`lip`,
##   `strata`, `crack`, `cave`, `stipple`, `detail_cell`, `props`, `trail_tex`, `warp1`,
##   `warp2`, `pat1`, `pat2`, `river_warp`, ...). `terrain.hydro` is the origin
##   `TsHydro.MacroWorld`.
## * Free helpers (`height_of`, `slope_mag_of`, `tier_width`, `tier_profile`,
##   `ramp_mask_of`, `ramp_cluster`, `ramp_mask_from_trail`, `ramp_half_world`,
##   `ramp_mask_world`, `tier_of_sample`, `tier_of_z`, `tier_z`, `step_of`,
##   `is_cliff_sample`, `is_water`, `is_pool_water`, `is_beach`, `in_transition`,
##   `bilinear_sample`, `ramp_mask_of`, ...) are `static func`s on `TsTerrain`, i.e.
##   `TsTerrain.height_of(sample)`.
## * Tuples: `(wx, wy)` -> Vector2; `(biome, margin)` -> Vector2; `tier_profile` returns
##   `[PackedFloat32Array(8) t, float w]` (Array); `probe_at` -> `Vector3(biome, tier, 0)`;
##   `reach_report` -> Dictionary (keys: center, step, half, samples, reachable,
##   standable, unreachable_standable, tier_mask, start_tier, ramp_samples, cliff_lips,
##   cliffs).
## * `find_biome_sample(biome, near_tile: Vector2i, max_tiles)` returns a Dictionary
##   (biome, tile_x, tile_y, x, y, z, biome_share, reachable, tier_mask, ramp_samples,
##   cliff_lips, cliffs, ramps, tiles_scanned) or `null`.
## * `HeightField` impl: `TsTerrain` itself answers `height_at`, `gradient_at`,
##   `slope_at`, `ramp_mask_at`, `slope_limit_at` (= 4.5) and the structural
##   `is_cliff_at` (`is_cliff_sample || slope > WALK_SLOPE_MAX`), so it can be passed to
##   `TsMovement.*` / `TsReach.*` directly.
## * `NodeGrid.sample_xy(x, y)` returns a fresh `TsSample`; use `sample_xy_into(x, y,
##   out)` in hot loops (one reusable sample). `NodeGrid.node(i, j)` returns the grid's
##   own node (read-only). `NodeGrid.height_at(x, y)` interpolates only the fields
##   `height_of` needs (no allocation) and is the fast path for tile column scans;
##   `height_column(x, y0, count, out)` fills `out[k] = height_at(x, y0 + k)`.

const Hash := preload("res://scripts/terrain/ts_hash.gd")
const N := preload("res://scripts/terrain/ts_noise.gd")
const Bio := preload("res://scripts/terrain/ts_biome.gd")
const Hyd := preload("res://scripts/terrain/ts_hydro.gd")
const Sample := preload("res://scripts/terrain/ts_sample.gd")

# ---- field constants -----------------------------------------------------------------
const TILE_PX := 256
const LATTICE := 4
const CLIMATE_LATTICE := 8
const MAX_Z := 256.0
const TIER_COUNT := 8
const STEP_PX := [14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0]
const TIER_PX := 21.0
const TIER_Z_TABLE := [0.0, 14.0, 30.0, 48.0, 68.0, 90.0, 114.0, 140.0, 168.0]
const TIER_THRESHOLDS := [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]
const CLIFF_W := 3.0
const CRISP_CLIFF_W := 6.0
const SOFT_W := 196.0
const STYLE_SOFT_FREQ := 0.00092
const STYLE_SOFT_BAND := 0.30
const STYLE_SOFT_LEVEL := 0.04
const STYLE_SMOOTH_FREQ_X := 0.00105
const STYLE_SMOOTH_FREQ_Y := 0.00092
const STYLE_SMOOTH_BAND := 0.28
const STYLE_SMOOTH_LEVEL := -0.10
const W_SIDE_MIN := 34.0
const W_SIDE_MAX := 48.0
const RAMP_W := 42.0
const RAMP_CAP := 224.0
const RAMP_M_WINDOW := 76.0
const RAMP_M_SOFT := 26.0
const RAMP_HALF := 20.0
const RAMP_HALF_WOBBLE := 6.0
const RAMP_EDGE := 28.0
const RAMP_EDGE_WINDOW := 20.0
const RAMP_EDGE_SOFT := 8.0
const RAMP_EDGE_MAX := 56.0
const RAMP_TAPER := 8.0
const TRAIL_CORE_HALF := 4.2
const TRAIL_EDGE := 2.6
const TRAIL_CELL := 620.0
const TRAIL_MAX_D := 96.0
const STEP_UP := 4.0
const STEP_DOWN := 4.5
const PLAIN_BASE := 3.3
const BASIN_DIP := 2.6
const HILL_AMP := 11.0
const GULLY_AMP := 1.9
const GULLY_FX := 0.0085
const GULLY_FY := 0.0072
const GULLY_OCTAVES := 2
const WATER_SHALLOW_MAX := 0.25
const RIVER_HALF_NOISE := 0.024
const DIST_CLAMP := 120.0
const SPLAT_R := 120.0
const E_HALO := 31
const BLOCK_CELLS := 64
const BLOCK_PX := 256.0
const BLOCK_CACHE_CAP := 32
const REGION_CACHE_CAP := 16
const TRAIL_BUCKET := 48.0
const TRAIL_SUBDIV := 24

# ---- movement / reach constants (mirrored from movement.rs / reach.rs) --------------
const WALK_SLOPE_MAX := 4.5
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

# ---- climate / landform knots --------------------------------------------------------
const CLIMATE_INFINITE_START := 4700.0
const CLIMATE_INFINITE_END := 5550.0
const C_KNOTS := [0.0, 0.06, 0.14, 0.24, 0.30, 0.3008, 0.40, 0.4008, 0.52, 0.5208, 0.82, 0.8208, 1.0]
const BASE_KNOTS := [0.0, 0.0, 0.0, 0.0, 0.0, 2.45, 2.50, 4.50, 4.55, 7.55, 7.60, 8.60, 8.75]
const UPLIFT_KNOTS := [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.08, 0.08, 0.38]
const JAG_KNOTS := [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.10, 0.10, 0.72]
const E_KNOTS := [0.0, 0.18, 0.36, 0.52, 0.68, 0.84, 1.0]
const RELIEF_KNOTS := [1.10, 1.05, 0.95, 0.75, 0.50, 0.28, 0.14]

static var _pchip_cache: Dictionary = {}


# ======================================================================================
# Small math helpers
# ======================================================================================

static func mix4(a: float, b: float, c: float, d: float, fx: float, fy: float) -> float:
	var l: float = a + (b - a) * fx
	var r: float = c + (d - c) * fx
	return l + (r - l) * fy


## Fritsch–Carlson monotone cubic Hermite (PCHIP) interpolation over sorted knots.
## The slope table for a constant knot pair is cached on first use (Rust recomputes it
## on every call; the result is identical).
static func pchip(x: float, key: String, xs: Array, ys: Array) -> float:
	var n: int = xs.size()
	if x <= xs[0]:
		return ys[0]
	if x >= xs[n - 1]:
		return ys[n - 1]
	var m: PackedFloat32Array
	if _pchip_cache.has(key):
		m = _pchip_cache[key]
	else:
		m = PackedFloat32Array()
		m.resize(n)
		for k in n:
			if k == 0:
				m[k] = (ys[1] - ys[0]) / (xs[1] - xs[0])
			elif k == n - 1:
				m[k] = (ys[n - 1] - ys[n - 2]) / (xs[n - 1] - xs[n - 2])
			else:
				var d0: float = (ys[k] - ys[k - 1]) / (xs[k] - xs[k - 1])
				var d1: float = (ys[k + 1] - ys[k]) / (xs[k + 1] - xs[k])
				if d0 * d1 <= 0.0:
					m[k] = 0.0
				else:
					var h0: float = xs[k] - xs[k - 1]
					var h1: float = xs[k + 1] - xs[k]
					var w1: float = 2.0 * h1 + h0
					var w2: float = h1 + 2.0 * h0
					m[k] = (w1 + w2) / (w1 / d0 + w2 / d1)
		_pchip_cache[key] = m
	var i: int = 0
	while i + 2 < n and x > xs[i + 1]:
		i += 1
	var h: float = xs[i + 1] - xs[i]
	var t: float = clampf((x - xs[i]) / h, 0.0, 1.0)
	var t2: float = t * t
	var t3: float = t2 * t
	var h00: float = 2.0 * t3 - 3.0 * t2 + 1.0
	var h10: float = t3 - 2.0 * t2 + t
	var h01: float = -2.0 * t3 + 3.0 * t2
	var h11: float = t3 - t2
	var y: float = h00 * ys[i] + h10 * h * m[i] + h01 * ys[i + 1] + h11 * h * m[i + 1]
	return clampf(y, minf(ys[i], ys[i + 1]), maxf(ys[i], ys[i + 1]))


## 4-octave derivative-warped Swiss ridged turbulence (`0..=1`).
static func swiss_ridged(seed: int, x: float, y: float) -> float:
	var px: float = x
	var py: float = y
	var freq: float = 1.0 / 260.0
	var amp: float = 1.0
	var sum: float = 0.0
	var norm: float = 0.0
	for o in 4:
		var s: int = seed ^ ((o + 1) * Hash.GAMMA)
		var r: Vector3 = N.perlin2_d(s, px * freq + 1.7 * float(o), py * freq - 2.3 * float(o))
		var w: float = 0.14 / freq
		px += -r.z * w
		py += r.y * w
		var ridge: float = 1.0 - absf(r.x)
		var rr: float = ridge * ridge
		sum += amp * rr
		norm += amp
		amp *= 0.5
		freq *= 2.0
	if norm > 0.0:
		return clampf(sum / norm, 0.0, 1.0)
	return 0.0


# ======================================================================================
# Tier ladder + sample helpers (Rust free functions in field.rs)
# ======================================================================================

static func step_of(k: int) -> float:
	if k >= 0 and k < TIER_COUNT:
		return STEP_PX[k]
	return 0.0


## Cumulative height (px) of the flat top of tier `tier` (0 / 14 / 30 / 48 / 68 / 90 /
## 114 / 140 / 168).
static func tier_z(tier: int) -> float:
	if tier <= 0:
		return 0.0
	if tier >= TIER_COUNT:
		return TIER_Z_TABLE[TIER_COUNT]
	return TIER_Z_TABLE[tier]


## Tier index `0..=8` of a height value from the non-uniform step ladder.
static func tier_of_z(z: float) -> int:
	var t: int = 0
	while t < TIER_COUNT and z >= TIER_Z_TABLE[t + 1]:
		t += 1
	return t


## Ramp corridor mask from a trail distance alone.
static func ramp_mask_from_trail(trail: float) -> float:
	return N._smoothstep((RAMP_HALF + RAMP_EDGE - trail) / RAMP_EDGE)


## World-space meandered ramp corridor half-width at `(x, y)`.
static func ramp_half_world(seeds: Seeds, x: float, y: float) -> float:
	var n1: float = N.perlin2(seeds.geo_warp ^ 0x5A17, x * 0.0068 + 1.9, y * 0.0079 - 3.1)
	var n2: float = N.perlin2(seeds.geo_warp2 ^ 0x3C2D, x * 0.0152 - 4.3, y * 0.0126 + 5.7)
	var wob: float = clampf(0.66 * n1 + 0.34 * n2, -1.0, 1.0)
	return RAMP_HALF + RAMP_HALF_WOBBLE * (0.5 + 0.5 * wob)


## Base corridor mask from the wobbled core half-width and RAMP_EDGE falloff.
static func ramp_mask_world(seeds: Seeds, x: float, y: float, trail: float) -> float:
	var reach: float = RAMP_HALF + RAMP_HALF_WOBBLE + RAMP_EDGE
	if trail >= reach:
		return 0.0
	return N._smoothstep((ramp_half_world(seeds, x, y) + RAMP_EDGE - trail) / RAMP_EDGE)


static func _ramp_cluster_vals(d0: float, d1: float, d2: float, d3: float, d4: float, d5: float, d6: float, d7: float) -> float:
	var m: float = N._smoothstep((RAMP_M_WINDOW - absf(d0)) / RAMP_M_SOFT) \
		+ N._smoothstep((RAMP_M_WINDOW - absf(d1)) / RAMP_M_SOFT) \
		+ N._smoothstep((RAMP_M_WINDOW - absf(d2)) / RAMP_M_SOFT) \
		+ N._smoothstep((RAMP_M_WINDOW - absf(d3)) / RAMP_M_SOFT) \
		+ N._smoothstep((RAMP_M_WINDOW - absf(d4)) / RAMP_M_SOFT) \
		+ N._smoothstep((RAMP_M_WINDOW - absf(d5)) / RAMP_M_SOFT) \
		+ N._smoothstep((RAMP_M_WINDOW - absf(d6)) / RAMP_M_SOFT) \
		+ N._smoothstep((RAMP_M_WINDOW - absf(d7)) / RAMP_M_SOFT)
	return maxf(m, 1.0)


## Number of tier thresholds clustered near this sample (`>= 1`).
static func ramp_cluster(s: TsSample) -> float:
	var d: PackedFloat32Array = s.d
	return _ramp_cluster_vals(d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7])


static func _ramp_mask_vals(d0: float, d1: float, d2: float, d3: float, d4: float, d5: float, d6: float, d7: float, ramp_w: float) -> float:
	var mc: float = N._smoothstep((RAMP_EDGE_WINDOW - absf(d0)) / RAMP_EDGE_SOFT) \
		+ N._smoothstep((RAMP_EDGE_WINDOW - absf(d1)) / RAMP_EDGE_SOFT) \
		+ N._smoothstep((RAMP_EDGE_WINDOW - absf(d2)) / RAMP_EDGE_SOFT) \
		+ N._smoothstep((RAMP_EDGE_WINDOW - absf(d3)) / RAMP_EDGE_SOFT) \
		+ N._smoothstep((RAMP_EDGE_WINDOW - absf(d4)) / RAMP_EDGE_SOFT) \
		+ N._smoothstep((RAMP_EDGE_WINDOW - absf(d5)) / RAMP_EDGE_SOFT) \
		+ N._smoothstep((RAMP_EDGE_WINDOW - absf(d6)) / RAMP_EDGE_SOFT) \
		+ N._smoothstep((RAMP_EDGE_WINDOW - absf(d7)) / RAMP_EDGE_SOFT)
	mc = maxf(mc, 1.0)
	var edge: float = minf(RAMP_EDGE + RAMP_TAPER * (mc - 1.0), RAMP_EDGE_MAX)
	if ramp_w <= -edge:
		return 0.0
	return N._smoothstep((ramp_w + edge) / edge)


## Effective ramp mask (`0..=1`) of a sample (meandered core + clustered taper).
static func ramp_mask_of(s: TsSample) -> float:
	var d: PackedFloat32Array = s.d
	return _ramp_mask_vals(d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7], s.ramp_w)


static func _tier_width_vals(d0: float, d1: float, d2: float, d3: float, d4: float, d5: float, d6: float, d7: float, lip: float, river: float, qx: float, qy: float, cliffiness: float, soft: float, gorge: float, ramp_w: float, ramp_align: float) -> float:
	if lip > 0.45 and river < 1.15:
		return CLIFF_W
	var m: float = _ramp_cluster_vals(d0, d1, d2, d3, d4, d5, d6, d7)
	var qn: float = sqrt(qx * qx + qy * qy)
	var vis: float = clampf(-qy / (qn + 0.0025), -1.0, 1.0)
	var south: float = N._smoothstep((vis - 0.08) / 0.24)
	var gate: float = N._smoothstep((cliffiness - 0.22) / 0.16)
	var crisp: float = maxf(south * gate, 1.0 if lip > 0.45 else 0.0)
	var w_side: float = minf(W_SIDE_MIN + (W_SIDE_MAX - W_SIDE_MIN) * (m - 1.0), 96.0)
	var w_cliff: float = CLIFF_W + (w_side - CLIFF_W) * (1.0 - crisp)
	var w_soft: float = minf(SOFT_W * m, 2.0 * DIST_CLAMP - 8.0)
	var soft_c: float = clampf(soft, 0.0, 1.0)
	var w: float = w_cliff + (w_soft - w_cliff) * soft_c
	if gorge > 0.15:
		var g: float = N._smoothstep((gorge - 0.15) / 0.25)
		var w_gorge: float = minf(28.0 * m, 2.0 * DIST_CLAMP - 8.0)
		var target: float = maxf(w, w_gorge)
		w += (target - w) * g
	var ramp: float = _ramp_mask_vals(d0, d1, d2, d3, d4, d5, d6, d7, ramp_w)
	if ramp <= 0.0:
		return w
	var w_ramp: float = minf(RAMP_W * m, RAMP_CAP)
	var dry_river: float = N._smoothstep((river - 0.55) / 0.35)
	var gate_ramp: float
	if m > 2.2:
		gate_ramp = 1.0
	else:
		var align: float = N._smoothstep((ramp_align - 0.25) / 0.30)
		gate_ramp = maxf(align, 0.42)
	var ramp_eff: float = ramp * (1.0 - soft_c) * dry_river * gate_ramp
	return w + (w_ramp - w) * ramp_eff


## Local tier-transition width `w` (px).
static func tier_width(s: TsSample) -> float:
	var d: PackedFloat32Array = s.d
	return _tier_width_vals(d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7],
		s.lip, s.river, s.qx, s.qy, s.cliffiness, s.soft, s.gorge, s.ramp_w, s.ramp_align)


## Unclamped tier transition factors `t_k = 0.5 + d_k / w` and width: `[t, w]`.
static func tier_profile(s: TsSample) -> Array:
	var w: float = tier_width(s)
	var inv: float = 1.0 / w
	var t: PackedFloat32Array = PackedFloat32Array()
	t.resize(TIER_COUNT)
	for k in TIER_COUNT:
		t[k] = 0.5 + s.d[k] * inv
	return [t, w]


## Height from scalar fields (specialised `height_of` used by NodeGrid.height_at —
## same formula and order as height_of).
static func height_of_vals(d0: float, d1: float, d2: float, d3: float, d4: float, d5: float, d6: float, d7: float, base: float, gully: float, lip: float, river: float, qx: float, qy: float, cliffiness: float, soft: float, gorge: float, ramp_w: float, ramp_align: float) -> float:
	var w: float = _tier_width_vals(d0, d1, d2, d3, d4, d5, d6, d7, lip, river, qx, qy, cliffiness, soft, gorge, ramp_w, ramp_align)
	var inv: float = 1.0 / w
	var z: float = base + gully
	var t: float = 0.5 + d0 * inv
	if t >= 1.0:
		z += STEP_PX[0]
	elif t > 0.0:
		z += STEP_PX[0] * (t * t * (3.0 - 2.0 * t))
	t = 0.5 + d1 * inv
	if t >= 1.0:
		z += STEP_PX[1]
	elif t > 0.0:
		z += STEP_PX[1] * (t * t * (3.0 - 2.0 * t))
	t = 0.5 + d2 * inv
	if t >= 1.0:
		z += STEP_PX[2]
	elif t > 0.0:
		z += STEP_PX[2] * (t * t * (3.0 - 2.0 * t))
	t = 0.5 + d3 * inv
	if t >= 1.0:
		z += STEP_PX[3]
	elif t > 0.0:
		z += STEP_PX[3] * (t * t * (3.0 - 2.0 * t))
	t = 0.5 + d4 * inv
	if t >= 1.0:
		z += STEP_PX[4]
	elif t > 0.0:
		z += STEP_PX[4] * (t * t * (3.0 - 2.0 * t))
	t = 0.5 + d5 * inv
	if t >= 1.0:
		z += STEP_PX[5]
	elif t > 0.0:
		z += STEP_PX[5] * (t * t * (3.0 - 2.0 * t))
	t = 0.5 + d6 * inv
	if t >= 1.0:
		z += STEP_PX[6]
	elif t > 0.0:
		z += STEP_PX[6] * (t * t * (3.0 - 2.0 * t))
	t = 0.5 + d7 * inv
	if t >= 1.0:
		z += STEP_PX[7]
	elif t > 0.0:
		z += STEP_PX[7] * (t * t * (3.0 - 2.0 * t))
	return z


## Continuous world height `z` (px) of a field sample.
static func height_of(s: TsSample) -> float:
	var d: PackedFloat32Array = s.d
	return height_of_vals(d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7],
		s.base, s.gully, s.lip, s.river, s.qx, s.qy, s.cliffiness, s.soft, s.gorge, s.ramp_w, s.ramp_align)


## Tier index `0..=8` of flat ground from its contour signs.
static func tier_of_sample(s: TsSample) -> int:
	var n: int = 0
	var d: PackedFloat32Array = s.d
	for k in TIER_COUNT:
		if d[k] > 0.0:
			n += 1
	return n


## Slope magnitude (px/px): rolling-hill gradient + ridge/gully gradient + active tier
## transitions.
static func slope_mag_of(s: TsSample) -> float:
	var w: float = tier_width(s)
	var inv: float = 1.0 / w
	var sm: float = s.hgrad + s.gully_grad
	var d: PackedFloat32Array = s.d
	for k in TIER_COUNT:
		var x: float = d[k] * inv
		if x > -0.5 and x < 0.5:
			sm += STEP_PX[k] * 1.5 * (1.0 - 4.0 * x * x) * inv
	return sm


static func is_pool_water(_biome: int, _s: TsSample) -> bool:
	return false


## True when a field sample is covered by open water (ocean, lake, or real river).
static func is_water(_biome: int, s: TsSample) -> bool:
	return s.coast > 0.0 or s.river < 0.96


static func is_beach(s: TsSample) -> bool:
	return s.coast <= 0.0 and s.coast > -0.078


## True when some tier transition is partially active at this sample.
static func in_transition(s: TsSample, lo: float, hi: float) -> bool:
	if s.soft > 0.02:
		return false
	if ramp_mask_of(s) <= 0.004 and tier_width(s) > 14.0:
		return false
	var w: float = tier_width(s)
	var inv: float = 1.0 / w
	var d: PackedFloat32Array = s.d
	for k in TIER_COUNT:
		var t: float = 0.5 + d[k] * inv
		if t > lo and t < hi:
			return true
	return false


## True when `s` lies on a crisp cliff face or waterfall lip (structural wall).
static func is_cliff_sample(s: TsSample) -> bool:
	if s.lip > 0.45 and s.river < 1.15:
		return true
	var w: float = tier_width(s)
	if w > CRISP_CLIFF_W:
		return false
	var half: float = w * 0.5
	var d: PackedFloat32Array = s.d
	for k in TIER_COUNT:
		if absf(d[k]) < half:
			return true
	return false


## Bilinear interpolation between four lattice samples.
static func bilinear_sample(n00: TsSample, n10: TsSample, n01: TsSample, n11: TsSample, fx: float, fy: float) -> TsSample:
	var out := Sample.new()
	for k in TIER_COUNT:
		out.d[k] = mix4(n00.d[k], n10.d[k], n01.d[k], n11.d[k], fx, fy)
	out.base = mix4(n00.base, n10.base, n01.base, n11.base, fx, fy)
	out.hshade = mix4(n00.hshade, n10.hshade, n01.hshade, n11.hshade, fx, fy)
	out.hgrad = mix4(n00.hgrad, n10.hgrad, n01.hgrad, n11.hgrad, fx, fy)
	out.elev = mix4(n00.elev, n10.elev, n01.elev, n11.elev, fx, fy)
	out.trail = mix4(n00.trail, n10.trail, n01.trail, n11.trail, fx, fy)
	out.ramp = mix4(n00.ramp, n10.ramp, n01.ramp, n11.ramp, fx, fy)
	out.ramp_w = mix4(n00.ramp_w, n10.ramp_w, n01.ramp_w, n11.ramp_w, fx, fy)
	out.cluster = mix4(n00.cluster, n10.cluster, n01.cluster, n11.cluster, fx, fy)
	out.pat = mix4(n00.pat, n10.pat, n01.pat, n11.pat, fx, fy)
	out.coast = mix4(n00.coast, n10.coast, n01.coast, n11.coast, fx, fy)
	out.river = mix4(n00.river, n10.river, n01.river, n11.river, fx, fy)
	out.flow_x = mix4(n00.flow_x, n10.flow_x, n01.flow_x, n11.flow_x, fx, fy)
	out.flow_y = mix4(n00.flow_y, n10.flow_y, n01.flow_y, n11.flow_y, fx, fy)
	out.pool = mix4(n00.pool, n10.pool, n01.pool, n11.pool, fx, fy)
	out.soft = mix4(n00.soft, n10.soft, n01.soft, n11.soft, fx, fy)
	out.smooth = mix4(n00.smooth, n10.smooth, n01.smooth, n11.smooth, fx, fy)
	out.qx = mix4(n00.qx, n10.qx, n01.qx, n11.qx, fx, fy)
	out.qy = mix4(n00.qy, n10.qy, n01.qy, n11.qy, fx, fy)
	out.half_w = mix4(n00.half_w, n10.half_w, n01.half_w, n11.half_w, fx, fy)
	out.rdist = mix4(n00.rdist, n10.rdist, n01.rdist, n11.rdist, fx, fy)
	out.valley = mix4(n00.valley, n10.valley, n01.valley, n11.valley, fx, fy)
	out.gully = mix4(n00.gully, n10.gully, n01.gully, n11.gully, fx, fy)
	out.gully_grad = mix4(n00.gully_grad, n10.gully_grad, n01.gully_grad, n11.gully_grad, fx, fy)
	out.sediment = mix4(n00.sediment, n10.sediment, n01.sediment, n11.sediment, fx, fy)
	out.cliffiness = mix4(n00.cliffiness, n10.cliffiness, n01.cliffiness, n11.cliffiness, fx, fy)
	out.gorge = mix4(n00.gorge, n10.gorge, n01.gorge, n11.gorge, fx, fy)
	out.lip = mix4(n00.lip, n10.lip, n01.lip, n11.lip, fx, fy)
	out.water_table = mix4(n00.water_table, n10.water_table, n01.water_table, n11.water_table, fx, fy)
	out.slope_macro = mix4(n00.slope_macro, n10.slope_macro, n01.slope_macro, n11.slope_macro, fx, fy)
	out.ramp_align = mix4(n00.ramp_align, n10.ramp_align, n01.ramp_align, n11.ramp_align, fx, fy)
	return out


# ======================================================================================
# Seeds
# ======================================================================================

class Seeds:
	extends RefCounted
	var warp1: int = 0
	var warp2: int = 0
	var mtn_mask: int = 0
	var mtn_r1: int = 0
	var mtn_r2: int = 0
	var mesa_mask: int = 0
	var mesa_top: int = 0
	var hill_mask: int = 0
	var hill_dome: int = 0
	var hill_small: int = 0
	var basin: int = 0
	var micro1: int = 0
	var micro2: int = 0
	var elev_drift: int = 0
	var trail_node: int = 0
	var trail_curve: int = 0
	var trail_diag: int = 0
	var clim_warp_x: int = 0
	var clim_warp_y: int = 0
	var temp1: int = 0
	var temp2: int = 0
	var moist1: int = 0
	var moist2: int = 0
	var cluster1: int = 0
	var cluster2: int = 0
	var pat1: int = 0
	var pat2: int = 0
	var coast1: int = 0
	var coast2: int = 0
	var river1: int = 0
	var river_warp: int = 0
	var pool1: int = 0
	var tilt_tx: float = 0.0
	var tilt_ty: float = 0.0
	var tilt_mx: float = 0.0
	var tilt_my: float = 0.0
	var lip: int = 0
	var strata: int = 0
	var crack: int = 0
	var cave: int = 0
	var stipple: int = 0
	var detail_cell: int = 0
	var props: int = 0
	var trail_tex: int = 0
	var geo_soft: int = 0
	var geo_smooth: int = 0
	var geo_warp: int = 0
	var geo_warp2: int = 0
	var tilt_noise_t: int = 0
	var tilt_noise_m: int = 0
	var gully: int = 0
	var swiss: int = 0
	var ring1: int = 0
	var ring2: int = 0

	## Derive the per-field seed stream exactly like Rust `Seeds::derive`.
	static func derive(world_seed: int) -> Seeds:
		var r := Hash.SplitMix64.new(world_seed ^ -6510698340416275396)   # 0xA5A5_5A5A_C3C3_3C3C
		var s := Seeds.new()
		var ang_t: float = PI * 0.25 + (r.next_f32() - 0.5) * 0.5
		var ang_m: float = -PI * 0.25 + (r.next_f32() - 0.5) * 0.5
		s.tilt_tx = cos(ang_t)
		s.tilt_ty = sin(ang_t)
		s.tilt_mx = cos(ang_m)
		s.tilt_my = sin(ang_m)
		s.warp1 = r.next_u64()
		s.warp2 = r.next_u64()
		s.mtn_mask = r.next_u64()
		s.mtn_r1 = r.next_u64()
		s.mtn_r2 = r.next_u64()
		s.mesa_mask = r.next_u64()
		s.mesa_top = r.next_u64()
		s.hill_mask = r.next_u64()
		s.hill_dome = r.next_u64()
		s.hill_small = r.next_u64()
		s.basin = r.next_u64()
		s.micro1 = r.next_u64()
		s.micro2 = r.next_u64()
		s.elev_drift = r.next_u64()
		s.trail_node = r.next_u64()
		s.trail_curve = r.next_u64()
		s.trail_diag = r.next_u64()
		s.clim_warp_x = r.next_u64()
		s.clim_warp_y = r.next_u64()
		s.temp1 = r.next_u64()
		s.temp2 = r.next_u64()
		s.moist1 = r.next_u64()
		s.moist2 = r.next_u64()
		s.cluster1 = r.next_u64()
		s.cluster2 = r.next_u64()
		s.pat1 = r.next_u64()
		s.pat2 = r.next_u64()
		s.coast1 = r.next_u64()
		s.coast2 = r.next_u64()
		s.river1 = r.next_u64()
		s.river_warp = r.next_u64()
		s.pool1 = r.next_u64()
		s.lip = r.next_u64()
		s.strata = r.next_u64()
		s.crack = r.next_u64()
		s.cave = r.next_u64()
		s.stipple = r.next_u64()
		s.detail_cell = r.next_u64()
		s.props = r.next_u64()
		s.trail_tex = r.next_u64()
		s.geo_soft = r.next_u64()
		s.geo_smooth = r.next_u64()
		s.geo_warp = r.next_u64()
		s.geo_warp2 = r.next_u64()
		s.tilt_noise_t = r.next_u64()
		s.tilt_noise_m = r.next_u64()
		s.gully = r.next_u64()
		s.swiss = r.next_u64()
		s.ring1 = r.next_u64()
		s.ring2 = r.next_u64()
		return s


# ======================================================================================
# Landform warp / trail network helpers
# ======================================================================================

## Domain warp of world `(x, y)` -> Vector2(wx, wy) (Rust `land_warp`).
static func land_warp(seeds: Seeds, x: float, y: float) -> Vector2:
	var wx: float = 240.0 * N.perlin2(seeds.warp1, x * 0.00040 + 3.1, y * 0.00033 - 1.7) \
		+ 62.0 * N.perlin2(seeds.warp2, x * 0.00155 - 2.2, y * 0.00125 + 4.6)
	var wy: float = 220.0 * N.perlin2(seeds.warp1 ^ 0x5EED, x * 0.00037 + 8.4, y * 0.00035 + 2.9) \
		+ 56.0 * N.perlin2(seeds.warp2 ^ 0x5EED, x * 0.00145 + 6.1, y * 0.00130 - 3.8)
	return Vector2(x + wx, y + wy)


static func _trail_node(seeds: Seeds, i: int, j: int) -> Vector2:
	var h: int = Hash.hash2(seeds.trail_node, i, j)
	var jx: float = float(h & 0xFFFF) * (1.0 / 65535.0) - 0.5
	var jy: float = float((h >> 16) & 0xFFFF) * (1.0 / 65535.0) - 0.5
	return Vector2((float(i) + 0.5 + jx * 0.56) * TRAIL_CELL, (float(j) + 0.5 + jy * 0.56) * TRAIL_CELL)


## Bezier control points of the trail edge a->b: PackedFloat32Array(c1x, c1y, c2x, c2y).
static func _trail_edge_controls(seeds: Seeds, ax: float, ay: float, bx: float, by: float, i: int, j: int, kind: int) -> PackedFloat32Array:
	var h1: int = Hash.hash3(seeds.trail_curve, i, j, kind * 2)
	var h2: int = Hash.hash3(seeds.trail_curve, i, j, kind * 2 + 1)
	var dx: float = bx - ax
	var dy: float = by - ay
	var ln: float = maxf(sqrt(dx * dx + dy * dy), 1.0)
	var nx: float = -dy / ln
	var ny: float = dx / ln
	var w1: float = (float(h1 & 0xFFFF) * (1.0 / 65535.0) - 0.5) * 0.62 * ln
	var w2: float = (float(h2 & 0xFFFF) * (1.0 / 65535.0) - 0.5) * 0.62 * ln
	return PackedFloat32Array([ax + dx * 0.33 + nx * w1, ay + dy * 0.33 + ny * w1, ax + dx * 0.66 + nx * w2, ay + dy * 0.66 + ny * w2])


# ======================================================================================
# TrailIndex
# ======================================================================================

## World-space trail distance field over a bounded rect: a bucket grid of short straight
## segments sampled from the Bézier network. Queries outside the built rect or farther
## than TRAIL_MAX_D report TRAIL_MAX_D.
class TrailIndex:
	extends RefCounted
	var ox: float = 0.0
	var oy: float = 0.0
	var nx: int = 0
	var ny: int = 0
	var buckets: Array = []
	var _cx0: float = 0.0
	var _cx1: float = 0.0
	var _cy0: float = 0.0
	var _cy1: float = 0.0
	var _terrain = null

	func _init(terrain, x0: float, y0: float, x1: float, y1: float) -> void:
		_terrain = terrain
		_build(terrain.seeds, x0, y0, x1, y1)

	## Build over the query rect `[x0, y0, x1, y1]` (buckets cover TRAIL_MAX_D beyond).
	static func build(terrain, x0: float, y0: float, x1: float, y1: float):
		return TrailIndex.new(terrain, x0, y0, x1, y1)

	func _build(seeds, x0: float, y0: float, x1: float, y1: float) -> void:
		var margin: float = TRAIL_MAX_D
		ox = x0 - margin
		oy = y0 - margin
		var ex: float = x1 + margin
		var ey: float = y1 + margin
		nx = int(maxf(ceilf((ex - ox) / TRAIL_BUCKET), 1.0)) + 1
		ny = int(maxf(ceilf((ey - oy) / TRAIL_BUCKET), 1.0)) + 1
		buckets = []
		buckets.resize(nx * ny)
		for k in nx * ny:
			buckets[k] = PackedFloat32Array()
		_cx0 = ox
		_cx1 = ex
		_cy0 = oy
		_cy1 = ey
		var ci0: int = int(floorf((ox - 1.0) / TRAIL_CELL)) - 1
		var ci1: int = int(floorf((ex + 1.0) / TRAIL_CELL)) + 1
		var cj0: int = int(floorf((oy - 1.0) / TRAIL_CELL)) - 1
		var cj1: int = int(floorf((ey + 1.0) / TRAIL_CELL)) + 1
		for j in range(cj0, cj1 + 1):
			for i in range(ci0, ci1 + 1):
				var a: Vector2 = _terrain._trail_node(seeds, i, j)
				var b: Vector2 = _terrain._trail_node(seeds, i + 1, j)
				var c: PackedFloat32Array = _terrain._trail_edge_controls(seeds, a.x, a.y, b.x, b.y, i, j, 0)
				_emit_edge(a.x, a.y, c[0], c[1], c[2], c[3], b.x, b.y, margin)
				b = _terrain._trail_node(seeds, i, j + 1)
				c = _terrain._trail_edge_controls(seeds, a.x, a.y, b.x, b.y, i, j, 1)
				_emit_edge(a.x, a.y, c[0], c[1], c[2], c[3], b.x, b.y, margin)
				var diag: int = Hash.hash3(seeds.trail_diag, i, j, 0) & 15
				if diag == 0:
					b = _terrain._trail_node(seeds, i + 1, j + 1)
					c = _terrain._trail_edge_controls(seeds, a.x, a.y, b.x, b.y, i, j, 2)
					_emit_edge(a.x, a.y, c[0], c[1], c[2], c[3], b.x, b.y, margin)
				elif diag == 1:
					b = _terrain._trail_node(seeds, i + 1, j - 1)
					c = _terrain._trail_edge_controls(seeds, a.x, a.y, b.x, b.y, i, j, 3)
					_emit_edge(a.x, a.y, c[0], c[1], c[2], c[3], b.x, b.y, margin)

	func _emit_edge(ax: float, ay: float, c1x: float, c1y: float, c2x: float, c2y: float, bx: float, by: float, margin: float) -> void:
		# Control-hull bbox cull.
		var lx: float = minf(minf(ax, c1x), minf(c2x, bx))
		var hx: float = maxf(maxf(ax, c1x), maxf(c2x, bx))
		var ly: float = minf(minf(ay, c1y), minf(c2y, by))
		var hy: float = maxf(maxf(ay, c1y), maxf(c2y, by))
		if hx < _cx0 - margin or lx > _cx1 + margin or hy < _cy0 - margin or ly > _cy1 + margin:
			return
		var prevx: float = ax
		var prevy: float = ay
		for s in range(1, TRAIL_SUBDIV + 1):
			var t: float = float(s) / float(TRAIL_SUBDIV)
			var u: float = 1.0 - t
			var ba: float = u * u * u
			var bb: float = 3.0 * u * u * t
			var bc: float = 3.0 * u * t * t
			var bd: float = t * t * t
			var px: float = ba * ax + bb * c1x + bc * c2x + bd * bx
			var py: float = ba * ay + bb * c1y + bc * c2y + bd * by
			var bi0: int = int(floorf((minf(prevx, px) - margin - ox) / TRAIL_BUCKET))
			var bi1: int = int(floorf((maxf(prevx, px) + margin - ox) / TRAIL_BUCKET))
			var bj0: int = int(floorf((minf(prevy, py) - margin - oy) / TRAIL_BUCKET))
			var bj1: int = int(floorf((maxf(prevy, py) + margin - oy) / TRAIL_BUCKET))
			for bj in range(maxi(bj0, 0), mini(bj1, ny - 1) + 1):
				for bi in range(maxi(bi0, 0), mini(bi1, nx - 1) + 1):
					var arr: PackedFloat32Array = buckets[bj * nx + bi]
					arr.append(prevx)
					arr.append(prevy)
					arr.append(px)
					arr.append(py)
			prevx = px
			prevy = py

	## Distance (px) to the nearest trail centreline, clamped to TRAIL_MAX_D.
	func dist(x: float, y: float) -> float:
		return dist_and_dir(x, y).x

	## Vector3(distance, tangent_x, tangent_y) of the nearest trail segment.
	func dist_and_dir(x: float, y: float) -> Vector3:
		var bi: int = int(floorf((x - ox) / TRAIL_BUCKET))
		var bj: int = int(floorf((y - oy) / TRAIL_BUCKET))
		if bi < 0 or bj < 0 or bi >= nx or bj >= ny:
			return Vector3(TRAIL_MAX_D, 0.0, 0.0)
		var segs: PackedFloat32Array = buckets[bj * nx + bi]
		var best: float = TRAIL_MAX_D * TRAIL_MAX_D
		var tx: float = 0.0
		var ty: float = 0.0
		var n: int = segs.size()
		var si: int = 0
		while si + 3 < n:
			var s0: float = segs[si]
			var s1: float = segs[si + 1]
			var s2: float = segs[si + 2]
			var s3: float = segs[si + 3]
			var dx: float = s2 - s0
			var dy: float = s3 - s1
			var px: float = x - s0
			var py: float = y - s1
			var l2: float = dx * dx + dy * dy
			var t: float = 0.0
			if l2 > 1e-4:
				t = clampf((px * dx + py * dy) / l2, 0.0, 1.0)
			var ex: float = px - dx * t
			var ey: float = py - dy * t
			var d2: float = ex * ex + ey * ey
			if d2 < best:
				best = d2
				var l: float = sqrt(dx * dx + dy * dy)
				if l > 1e-4:
					tx = dx / l
					ty = dy / l
			si += 4
		var d: float = sqrt(best)
		if d >= TRAIL_MAX_D:
			return Vector3(TRAIL_MAX_D, 0.0, 0.0)
		return Vector3(d, tx, ty)


# ======================================================================================
# HydroGrid (region-aware hydrology view) + Climate / Grid field helpers
# ======================================================================================

## Region-aware hydrology view over a world rect (Rust `field::HydroGrid`).
class HydroGrid:
	extends RefCounted
	var terrain
	var fast: bool = false
	var h0: Hyd.MacroWorld = null
	var hox: float = 0.0
	var hoy: float = 0.0
	var regions: Array = []
	var cur_h: Hyd.MacroWorld = null
	var cur_lx: float = 0.0
	var cur_ly: float = 0.0

	func _init(terrain_, x0: float, y0: float, x1: float, y1: float) -> void:
		terrain = terrain_
		var r0: Vector2i = Hyd.region_of(x0, y0)
		var r1: Vector2i = Hyd.region_of(x1, y1)
		if r0 == r1:
			fast = true
			h0 = terrain.region_hydro(r0.x, r0.y)
			hox = float(r0.x) * Hyd.REGION_SPAN
			hoy = float(r0.y) * Hyd.REGION_SPAN
		else:
			for ry in range(r0.y, r1.y + 1):
				for rx in range(r0.x, r1.x + 1):
					regions.append([rx, ry, terrain.region_hydro(rx, ry)])

	func pick_ref(x: float, y: float) -> void:
		if fast:
			cur_h = h0
			cur_lx = x - hox
			cur_ly = y - hoy
			return
		var rr: Vector2i = Hyd.region_of(x, y)
		for r in regions:
			if int(r[0]) == rr.x and int(r[1]) == rr.y:
				cur_h = r[2]
				cur_lx = x - float(rr.x) * Hyd.REGION_SPAN
				cur_ly = y - float(rr.y) * Hyd.REGION_SPAN
				return
		var r0 = regions[0]
		cur_h = r0[2]
		cur_lx = x - float(r0[0]) * Hyd.REGION_SPAN
		cur_ly = y - float(r0[1]) * Hyd.REGION_SPAN

	func climate_at_in(h: Hyd.MacroWorld, lx: float, ly: float, x: float, y: float, he: float, valley: float) -> Vector2:
		return terrain.climate_core(terrain.seeds, h, lx, ly, x, y, he, valley, h.river_dist_at(lx, ly))

	func climate_at(x: float, y: float) -> Vector2:
		pick_ref(x, y)
		var he: float = cur_h.elev_at(cur_lx, cur_ly)
		var valley: float = cur_h.valley_at(cur_lx, cur_ly)
		return terrain.climate_core(terrain.seeds, cur_h, cur_lx, cur_ly, x, y, he, valley, cur_h.river_dist_at(cur_lx, cur_ly))


## 8 px climate lattice over a world rect with bilinear `(temperature, moisture)` queries.
class ClimateGrid:
	extends RefCounted
	var i0: int = 0
	var j0: int = 0
	var nx: int = 0
	var ny: int = 0
	var temp: PackedFloat32Array = PackedFloat32Array()
	var moist: PackedFloat32Array = PackedFloat32Array()
	var terrain = null

	func _init(terrain_, x0: float, y0: float, x1: float, y1: float) -> void:
		terrain = terrain_
		var lat: float = 8.0
		i0 = int(floorf(x0 / lat)) - 1
		j0 = int(floorf(y0 / lat)) - 1
		var i1: int = int(ceilf(x1 / lat)) + 2
		var j1: int = int(ceilf(y1 / lat)) + 2
		nx = i1 - i0 + 1
		ny = j1 - j0 + 1
		var hydro := HydroGrid.new(terrain, float(i0) * lat, float(j0) * lat, float(i1) * lat, float(j1) * lat)
		temp.resize(nx * ny)
		moist.resize(nx * ny)
		for j in ny:
			var y: float = float(j0 + j) * lat
			for i in nx:
				var x: float = float(i0 + i) * lat
				var tm: Vector2 = hydro.climate_at(x, y)
				temp[j * nx + i] = tm.x
				moist[j * nx + i] = tm.y

	## Bilinear `(temperature, moisture)` at world `(x, y)` -> Vector2.
	func at(x: float, y: float) -> Vector2:
		var gx: float = x / 8.0 - float(i0)
		var gy: float = y / 8.0 - float(j0)
		var i: int = clampi(int(floorf(gx)), 0, nx - 2)
		var j: int = clampi(int(floorf(gy)), 0, ny - 2)
		var fx: float = clampf(gx - float(i), 0.0, 1.0)
		var fy: float = clampf(gy - float(j), 0.0, 1.0)
		var row: int = j * nx + i
		var t: float = terrain.mix4(temp[row], temp[row + 1], temp[row + nx], temp[row + nx + 1], fx, fy)
		var m: float = terrain.mix4(moist[row], moist[row + 1], moist[row + nx], moist[row + nx + 1], fx, fy)
		return Vector2(t, m)

	## Hard biome (argmax of the blend weights) at world `(x, y)`.
	func biome_at(x: float, y: float, elev: float) -> int:
		var tm: Vector2 = at(x, y)
		return Bio.from_climate(tm.x, tm.y, elev)


## Regular lattice of field samples covering a world rect, with bilinear queries
## (Rust `NodeGrid`). Nodes are `TsSample` objects stored in `nodes` (row-major).
class NodeGrid:
	extends RefCounted
	var i0: int = 0
	var j0: int = 0
	var nx: int = 0
	var ny: int = 0
	var nodes: Array = []
	var terrain = null

	## `trails` may be a prebuilt `TsTerrain.TrailIndex`; when null one is built over the
	## rect padded by one lattice cell (Rust `NodeGrid::new`).
	func _init(terrain_, x0: float, y0: float, x1: float, y1: float, trails = null) -> void:
		terrain = terrain_
		var lat: float = 4.0
		i0 = int(floorf(x0 / lat))
		j0 = int(floorf(y0 / lat))
		var i1: int = int(floorf(x1 / lat)) + 1
		var j1: int = int(floorf(y1 / lat)) + 1
		nx = i1 - i0 + 1
		ny = j1 - j0 + 1
		var tr = trails
		if tr == null:
			tr = TrailIndex.new(terrain, x0 - lat, y0 - lat, x1 + lat, y1 + lat)
		var hx0: float = float(i0 - E_HALO) * lat
		var hx1: float = float(i0 + nx + E_HALO - 1) * lat
		var hy0: float = float(j0 - E_HALO) * lat
		var hy1: float = float(j0 + ny + E_HALO - 1) * lat
		var hydro := HydroGrid.new(terrain, hx0, hy0, hx1, hy1)
		terrain._build_nodes(terrain.seeds, hydro, i0, j0, nx, ny, tr, self)

	## Build with a prebuilt trail index.
	static func new_with_trails(terrain, x0: float, y0: float, x1: float, y1: float, trails):
		return NodeGrid.new(terrain, x0, y0, x1, y1, trails)

	## Lattice node at integer lattice coordinates `(i, j)` (the grid's own sample —
	## treat as read-only; it is not a copy).
	func node(i: int, j: int) -> TsSample:
		return nodes[(j - j0) * nx + (i - i0)]

	## Bilinear field sample at world `(x, y)` (fresh TsSample).
	func sample_xy(x: float, y: float) -> TsSample:
		var out := Sample.new()
		sample_xy_into(x, y, out)
		return out

	func _locate(x: float, y: float) -> Array:
		var gx: float = x / 4.0 - float(i0)
		var gy: float = y / 4.0 - float(j0)
		var i: int = clampi(int(floorf(gx)), 0, nx - 2)
		var j: int = clampi(int(floorf(gy)), 0, ny - 2)
		var fx: float = clampf(gx - float(i), 0.0, 1.0)
		var fy: float = clampf(gy - float(j), 0.0, 1.0)
		return [j * nx + i, fx, fy]

	## Bilinear field sample at world `(x, y)` written into `out` (no allocation).
	func sample_xy_into(x: float, y: float, out: TsSample) -> void:
		var gx: float = x / 4.0 - float(i0)
		var gy: float = y / 4.0 - float(j0)
		var i: int = clampi(int(floorf(gx)), 0, nx - 2)
		var j: int = clampi(int(floorf(gy)), 0, ny - 2)
		var fx: float = clampf(gx - float(i), 0.0, 1.0)
		var fy: float = clampf(gy - float(j), 0.0, 1.0)
		var row: int = j * nx + i
		var a: TsSample = nodes[row]
		var b: TsSample = nodes[row + 1]
		var c: TsSample = nodes[row + nx]
		var d: TsSample = nodes[row + nx + 1]
		for k in TIER_COUNT:
			out.d[k] = terrain.mix4(a.d[k], b.d[k], c.d[k], d.d[k], fx, fy)
		out.base = terrain.mix4(a.base, b.base, c.base, d.base, fx, fy)
		out.hshade = terrain.mix4(a.hshade, b.hshade, c.hshade, d.hshade, fx, fy)
		out.hgrad = terrain.mix4(a.hgrad, b.hgrad, c.hgrad, d.hgrad, fx, fy)
		out.elev = terrain.mix4(a.elev, b.elev, c.elev, d.elev, fx, fy)
		out.trail = terrain.mix4(a.trail, b.trail, c.trail, d.trail, fx, fy)
		out.ramp = terrain.mix4(a.ramp, b.ramp, c.ramp, d.ramp, fx, fy)
		out.ramp_w = terrain.mix4(a.ramp_w, b.ramp_w, c.ramp_w, d.ramp_w, fx, fy)
		out.cluster = terrain.mix4(a.cluster, b.cluster, c.cluster, d.cluster, fx, fy)
		out.pat = terrain.mix4(a.pat, b.pat, c.pat, d.pat, fx, fy)
		out.coast = terrain.mix4(a.coast, b.coast, c.coast, d.coast, fx, fy)
		out.river = terrain.mix4(a.river, b.river, c.river, d.river, fx, fy)
		out.flow_x = terrain.mix4(a.flow_x, b.flow_x, c.flow_x, d.flow_x, fx, fy)
		out.flow_y = terrain.mix4(a.flow_y, b.flow_y, c.flow_y, d.flow_y, fx, fy)
		out.pool = terrain.mix4(a.pool, b.pool, c.pool, d.pool, fx, fy)
		out.soft = terrain.mix4(a.soft, b.soft, c.soft, d.soft, fx, fy)
		out.smooth = terrain.mix4(a.smooth, b.smooth, c.smooth, d.smooth, fx, fy)
		out.qx = terrain.mix4(a.qx, b.qx, c.qx, d.qx, fx, fy)
		out.qy = terrain.mix4(a.qy, b.qy, c.qy, d.qy, fx, fy)
		out.half_w = terrain.mix4(a.half_w, b.half_w, c.half_w, d.half_w, fx, fy)
		out.rdist = terrain.mix4(a.rdist, b.rdist, c.rdist, d.rdist, fx, fy)
		out.valley = terrain.mix4(a.valley, b.valley, c.valley, d.valley, fx, fy)
		out.gully = terrain.mix4(a.gully, b.gully, c.gully, d.gully, fx, fy)
		out.gully_grad = terrain.mix4(a.gully_grad, b.gully_grad, c.gully_grad, d.gully_grad, fx, fy)
		out.sediment = terrain.mix4(a.sediment, b.sediment, c.sediment, d.sediment, fx, fy)
		out.cliffiness = terrain.mix4(a.cliffiness, b.cliffiness, c.cliffiness, d.cliffiness, fx, fy)
		out.gorge = terrain.mix4(a.gorge, b.gorge, c.gorge, d.gorge, fx, fy)
		out.lip = terrain.mix4(a.lip, b.lip, c.lip, d.lip, fx, fy)
		out.water_table = terrain.mix4(a.water_table, b.water_table, c.water_table, d.water_table, fx, fy)
		out.slope_macro = terrain.mix4(a.slope_macro, b.slope_macro, c.slope_macro, d.slope_macro, fx, fy)
		out.ramp_align = terrain.mix4(a.ramp_align, b.ramp_align, c.ramp_align, d.ramp_align, fx, fy)

	## Height (px) at world `(x, y)`: interpolates only the fields `height_of` needs and
	## evaluates the same formula (no allocation; ~2x cheaper than sample_xy + height_of).
	func height_at(x: float, y: float) -> float:
		var gx: float = x / 4.0 - float(i0)
		var gy: float = y / 4.0 - float(j0)
		var i: int = clampi(int(floorf(gx)), 0, nx - 2)
		var j: int = clampi(int(floorf(gy)), 0, ny - 2)
		var fx: float = clampf(gx - float(i), 0.0, 1.0)
		var fy: float = clampf(gy - float(j), 0.0, 1.0)
		return _height_interp(j * nx + i, fx, fy)

	func _height_interp(row: int, fx: float, fy: float) -> float:
		var a: TsSample = nodes[row]
		var b: TsSample = nodes[row + 1]
		var c: TsSample = nodes[row + nx]
		var d: TsSample = nodes[row + nx + 1]
		var ad: PackedFloat32Array = a.d
		var bd: PackedFloat32Array = b.d
		var cd: PackedFloat32Array = c.d
		var dd: PackedFloat32Array = d.d
		var d0: float = terrain.mix4(ad[0], bd[0], cd[0], dd[0], fx, fy)
		var d1: float = terrain.mix4(ad[1], bd[1], cd[1], dd[1], fx, fy)
		var d2: float = terrain.mix4(ad[2], bd[2], cd[2], dd[2], fx, fy)
		var d3: float = terrain.mix4(ad[3], bd[3], cd[3], dd[3], fx, fy)
		var d4: float = terrain.mix4(ad[4], bd[4], cd[4], dd[4], fx, fy)
		var d5: float = terrain.mix4(ad[5], bd[5], cd[5], dd[5], fx, fy)
		var d6: float = terrain.mix4(ad[6], bd[6], cd[6], dd[6], fx, fy)
		var d7: float = terrain.mix4(ad[7], bd[7], cd[7], dd[7], fx, fy)
		return terrain.height_of_vals(d0, d1, d2, d3, d4, d5, d6, d7,
			terrain.mix4(a.base, b.base, c.base, d.base, fx, fy),
			terrain.mix4(a.gully, b.gully, c.gully, d.gully, fx, fy),
			terrain.mix4(a.lip, b.lip, c.lip, d.lip, fx, fy),
			terrain.mix4(a.river, b.river, c.river, d.river, fx, fy),
			terrain.mix4(a.qx, b.qx, c.qx, d.qx, fx, fy),
			terrain.mix4(a.qy, b.qy, c.qy, d.qy, fx, fy),
			terrain.mix4(a.cliffiness, b.cliffiness, c.cliffiness, d.cliffiness, fx, fy),
			terrain.mix4(a.soft, b.soft, c.soft, d.soft, fx, fy),
			terrain.mix4(a.gorge, b.gorge, c.gorge, d.gorge, fx, fy),
			terrain.mix4(a.ramp_w, b.ramp_w, c.ramp_w, d.ramp_w, fx, fy),
			terrain.mix4(a.ramp_align, b.ramp_align, c.ramp_align, d.ramp_align, fx, fy))

	## Fill `out[k] = height_at(x, y0 + k)` for k in `count` (out is resized).
	func height_column(x: float, y0: float, count: int, out: PackedFloat32Array) -> void:
		out.resize(count)
		var gx: float = x / 4.0 - float(i0)
		var i: int = clampi(int(floorf(gx)), 0, nx - 2)
		var fx: float = clampf(gx - float(i), 0.0, 1.0)
		for k in count:
			var gy: float = (y0 + float(k)) / 4.0 - float(j0)
			var j: int = clampi(int(floorf(gy)), 0, ny - 2)
			var fy: float = clampf(gy - float(j), 0.0, 1.0)
			out[k] = _height_interp(j * nx + i, fx, fy)


# ======================================================================================
# Climate + landform grammar
# ======================================================================================

static func _style_weights(seeds: Seeds, wx: float, wy: float) -> Vector2:
	var wxs: float = wx + 150.0 * N.perlin2(seeds.geo_warp, wx * 0.00105 + 2.3, wy * 0.00088 - 4.7)
	var wys: float = wy + 145.0 * N.perlin2(seeds.geo_warp2, wx * 0.00097 + 8.1, wy * 0.00112 + 3.9)
	var soft_sel: float = N.perlin2(seeds.geo_soft, wxs * STYLE_SOFT_FREQ + 3.7, wys * 0.00108 - 5.1)
	var soft: float = N._smoothstep((soft_sel - STYLE_SOFT_LEVEL) / STYLE_SOFT_BAND)
	var smooth_sel: float = N.perlin2(seeds.geo_smooth, wxs * STYLE_SMOOTH_FREQ_X - 6.3, wys * STYLE_SMOOTH_FREQ_Y + 2.9)
	var smooth_w: float = N._smoothstep((smooth_sel - STYLE_SMOOTH_LEVEL) / STYLE_SMOOTH_BAND)
	return Vector2(soft, smooth_w)


static func _style_weights_world(seeds: Seeds, x: float, y: float) -> Vector2:
	var w: Vector2 = land_warp(seeds, x, y)
	return _style_weights(seeds, w.x, w.y)


static func _soft_summit_fade(h_s: float) -> float:
	return 1.0 - N._smoothstep((h_s - 0.62) / 0.12)


static func _bio_elevation(seeds: Seeds, wx: float, wy: float, he: float, valley: float) -> float:
	var h: float = clampf(he * (1.0 - valley * 0.85), 0.0, 1.0)
	var base: float = N._smoothstep((h - 0.50) / 0.25)
	var drift: float = N.perlin2(seeds.elev_drift, wx * 0.00125 + 3.0, wy * 0.00105 - 7.0)
	return clampf(base + 0.05 * drift, 0.0, 1.0)


static func _decisive_soft(soft_base: float, er: float, caprock: float) -> float:
	return clampf(soft_base + 0.14 * (er - 0.41) - 0.06 * (caprock - 0.43), 0.0, 1.0)


## Quantile calibration remap (piecewise linear, clamped).
static func quantile_remap(v: float, q_lo: float, q_hi: float, out_lo: float, out_hi: float) -> float:
	var vv: float = clampf(v, 0.0, 1.0)
	var r: float
	if vv <= q_lo:
		if q_lo <= 1e-5:
			r = out_lo
		else:
			r = out_lo * vv / q_lo
	elif vv <= q_hi:
		r = out_lo + (out_hi - out_lo) * (vv - q_lo) / maxf(q_hi - q_lo, 1e-5)
	else:
		r = out_hi + (1.0 - out_hi) * (vv - q_hi) / maxf(1.0 - q_hi, 1e-5)
	return clampf(r, 0.0, 1.0)


## Coupled climate at world `(x, y)` inside macro region `h` at region-local `(lx, ly)`:
## returns quantile-calibrated `(temperature, moisture)` in `0..=1` (Rust `climate_core`).
static func climate_core(seeds: Seeds, h: Hyd.MacroWorld, lx: float, ly: float, x: float, y: float, he: float, valley: float, river_dist: float) -> Vector2:
	var edge_d: float = minf(Hyd.WORLD_HALF - absf(lx), Hyd.WORLD_HALF - absf(ly))
	if edge_d <= Hyd.REGION_CORE:
		return Vector2(0.5, 0.5)
	var wx: float = 300.0 * N.perlin2(seeds.clim_warp_x, x * 0.00034 + 1.9, y * 0.00030 - 4.2) \
		+ 80.0 * N.perlin2(seeds.clim_warp_x ^ 0x77, x * 0.00145 + 6.3, y * 0.00125 + 2.8)
	var wy: float = 280.0 * N.perlin2(seeds.clim_warp_y, x * 0.00032 + 7.7, y * 0.00033 + 3.1) \
		+ 76.0 * N.perlin2(seeds.clim_warp_y ^ 0x77, x * 0.00135 - 5.4, y * 0.00140 - 6.6)
	var cx: float = x + wx
	var cy: float = y + wy
	var half: float = Hyd.WORLD_HALF
	var ut_origin: float = clampf((x * seeds.tilt_tx + y * seeds.tilt_ty) / half, -1.35, 1.35)
	var reach: float = maxf(absf(x), absf(y))
	var w_inf: float = 0.0
	if reach > CLIMATE_INFINITE_START:
		w_inf = N._smoothstep((reach - CLIMATE_INFINITE_START) / (CLIMATE_INFINITE_END - CLIMATE_INFINITE_START))
	var ut: float = ut_origin
	if w_inf > 0.0:
		var ut_inf: float = clampf(1.22 * N.perlin2(seeds.tilt_noise_t, x * 0.000076 + 1.7, y * 0.000063 - 4.1) \
			+ 0.52 * N.perlin2(seeds.tilt_noise_t ^ 0x9E37, x * 0.000230 - 3.4, y * 0.000205 + 5.8), -1.35, 1.35)
		ut = ut_origin + (ut_inf - ut_origin) * w_inf
	var theta0: float = clampf(0.5 + 0.52 * ut \
		+ 0.26 * N.perlin2(seeds.temp1, cx * 0.000085 + 5.0, cy * 0.000072 - 3.0) \
		+ 0.015 * N.perlin2(seeds.temp2, cx * 0.0014 + 1.3, cy * 0.0011 + 7.7), 0.005, 0.995)
	var t_c0: float = -8.0 + 38.0 * theta0
	var h_s: float = clampf(he * (1.0 - valley * 0.85), 0.0, 1.0)
	var coast_e: float = exp(-h.coast_dist_at(lx, ly) / 700.0)
	var drift: float = 0.8 * N.perlin2(seeds.temp2 ^ 0x77, x * 0.00052 + 11.0, y * 0.00046 - 7.0)
	var t_c: float = t_c0 - 6.5 * (h_s * 3.0) + 0.25 * (12.0 - t_c0) * coast_e + drift
	var theta_raw: float = clampf((t_c + 8.0) / 38.0, 0.0, 1.0)
	var theta: float = quantile_remap(theta_raw, h.temp_q30, h.temp_q70, 0.30, 0.70)
	var precip_mm: float = h.precip_mm_at(lx, ly)
	var pet: float = 58.93 * maxf(t_c0, 0.0)
	var ai: float = precip_mm / maxf(pet, 60.0)
	var m_ar: float = ai / (1.0 + ai)
	var near_river: float = exp(-river_dist / 240.0)
	var m_cal: float = quantile_remap(m_ar, h.moist_q33, h.moist_q67, 0.20, 0.72)
	var m: float = clampf(m_cal + 0.04 * coast_e + 0.03 * near_river + 0.03 * clampf(valley, 0.0, 1.0), 0.0, 1.0)
	return Vector2(theta, m)


## Raw tier coordinate `Q` of one world point (Rust `terrain_q`).
static func terrain_q(seeds: Seeds, x: float, y: float, wx: float, wy: float, he: float, er: float, valley: float, pv: float, caprock: float, strata: float, moist: float) -> float:
	if he <= 0.08:
		return 0.0
	var c: float = clampf(he, 0.0, 1.0)
	var e: float = clampf(er, 0.0, 1.0)
	var relief: float = pchip(e, "relief", E_KNOTS, RELIEF_KNOTS)
	var v: float = clampf(valley, 0.0, 1.0)
	var vd: float = 1.0 - 0.72 * v
	var ridge: float = swiss_ridged(seeds.swiss, x, y)
	var ring: float = 0.58 * N.perlin2(seeds.ring1, x * 0.0042 + 1.7, y * 0.0036 - 4.2) \
		+ 0.30 * N.perlin2(seeds.ring2, x * 0.0079 - 2.6, y * 0.0085 + 3.1)
	var warp_gate: float = N._smoothstep((c - 0.20) / 0.14)
	var dc: float = (0.048 * (ridge - 0.45) + 0.036 * ring) * (0.45 + 0.55 * relief) * warp_gate * vd
	var c_eff: float = clampf(c + dc, 0.0, 1.0)
	var base: float = pchip(c_eff, "base", C_KNOTS, BASE_KNOTS)
	var uplift: float = pchip(c_eff, "uplift", C_KNOTS, UPLIFT_KNOTS)
	var jag: float = pchip(c_eff, "jag", C_KNOTS, JAG_KNOTS)
	var peak: float = pow(clampf(pv, 0.0, 1.0), 1.35)
	var q: float = base + relief * (uplift + jag * peak)
	q += (ridge - 0.45) * 1.05 * (0.30 + 0.70 * relief) * vd
	q += ring * 0.58 * (0.30 + 0.70 * relief) * (1.0 - 0.5 * v)
	var dry: float = 1.0 - N._smoothstep((moist - 0.34) / 0.20)
	var lowland: float = 1.0 - N._smoothstep((c - 0.30) / 0.12)
	if dry > 0.002 and lowland > 0.002:
		var cap: float = N._smoothstep((caprock - 0.50) / 0.14)
		if cap > 0.002:
			var mask: float = N.perlin2(seeds.mesa_mask, wx * 0.00095 + 9.2, wy * 0.00115 - 4.3) \
				+ 0.42 * N.perlin2(seeds.mesa_mask ^ 0x55AA, wx * 0.0023 + 1.1, wy * 0.0020 - 3.3)
			var th: float = 0.10
			var apron: float = N._smoothstep((mask - (th - 0.18)) / 0.18)
			var plateau: float = N._smoothstep((mask - th) / 0.005)
			var st: float = clampf(strata, 0.0, 1.0)
			var step: float = 3.0
			if st <= 0.86:
				step = 2.0 if st > 0.36 else 1.0
			var g: float = dry * cap * lowland
			q = maxf(q, 0.0) + step * g * (0.30 * apron + 0.70 * plateau)
	var q_base: float = maxf(q, 0.0)
	var depth_tiers: float = minf(0.55 + 2.05 * (1.0 - e), 2.9)
	var coast_fade: float = N._smoothstep((he - 0.06) / 0.10)
	var carve: float = depth_tiers * pow(v, 1.25) * coast_fade
	return clampf(q_base - carve, 0.0, 9.0)


# ======================================================================================
# Node grid construction
# ======================================================================================

## Morphological cleanup of the raw tier coordinate on the halo grid (3 passes).
static func _clean_q_plateaus(q_in: PackedFloat32Array, eni: int, enj: int) -> PackedFloat32Array:
	var cur: PackedFloat32Array = q_in
	for _pass in 3:
		var buf: PackedFloat32Array = cur.duplicate()
		for j in range(1, enj - 1):
			for i in range(1, eni - 1):
				var idx: int = j * eni + i
				var v: float = cur[idx]
				if v <= 0.0:
					continue
				var kmax: int = mini(int(floorf(v)), TIER_COUNT)
				var new_v: float = v
				var k: int = kmax
				while k >= 1:
					var level: float = float(k)
					if v >= level:
						var c4: int = 0
						var c8: int = 0
						if cur[idx + 1] >= level:
							c4 += 1
						if cur[idx - 1] >= level:
							c4 += 1
						if cur[idx + eni] >= level:
							c4 += 1
						if cur[idx - eni] >= level:
							c4 += 1
						if cur[idx + eni + 1] >= level:
							c8 += 1
						if cur[idx + eni - 1] >= level:
							c8 += 1
						if cur[idx - eni + 1] >= level:
							c8 += 1
						if cur[idx - eni - 1] >= level:
							c8 += 1
						c8 += c4
						if c4 == 0 or c4 == 1 or (c4 == 2 and c8 <= 2):
							new_v = minf(new_v, level - 0.02)
					k -= 1
				buf[idx] = new_v
		cur = buf
	return cur


## Record the distance from a contour crossing at `(xc, yc)` into the node grid.
static func _splat_crossing(d2: PackedFloat32Array, xc: float, yc: float, i0: int, j0: int, nx: int, ny: int) -> void:
	var lat: float = 4.0
	var li: int = maxi(int(ceilf((xc - SPLAT_R) / lat)) - i0, 0)
	var hi: int = mini(int(floorf((xc + SPLAT_R) / lat)) - i0, nx - 1)
	var lj: int = maxi(int(ceilf((yc - SPLAT_R) / lat)) - j0, 0)
	var hj: int = mini(int(floorf((yc + SPLAT_R) / lat)) - j0, ny - 1)
	if li > hi or lj > hj:
		return
	var r2: float = SPLAT_R * SPLAT_R
	for j in range(lj, hj + 1):
		var dy: float = float(j0 + j) * lat - yc
		var dy2: float = dy * dy
		if dy2 >= r2:
			continue
		var row: int = j * nx
		var x_base: float = float(i0 + li) * lat - xc
		for i in range(li, hi + 1):
			var dx: float = x_base + float(i - li) * lat
			var dd: float = dx * dx + dy2
			var idx: int = row + i
			if dd < d2[idx]:
				d2[idx] = dd


## Build the field samples of a node lattice region (Rust `build_nodes`).
static func _build_nodes(seeds: Seeds, hydro: HydroGrid, i0: int, j0: int, nx: int, ny: int, trails: TrailIndex, grid: NodeGrid) -> void:
	var ei0: int = i0 - E_HALO
	var ej0: int = j0 - E_HALO
	var eni: int = nx + 2 * E_HALO
	var enj: int = ny + 2 * E_HALO
	var lat: float = 4.0
	var q: PackedFloat32Array = PackedFloat32Array(); q.resize(eni * enj); q.fill(0.0)
	var wx_a: PackedFloat32Array = PackedFloat32Array(); wx_a.resize(eni * enj); wx_a.fill(0.0)
	var wy_a: PackedFloat32Array = PackedFloat32Array(); wy_a.resize(eni * enj); wy_a.fill(0.0)
	var val_a: PackedFloat32Array = PackedFloat32Array(); val_a.resize(eni * enj); val_a.fill(0.0)
	var he_a: PackedFloat32Array = PackedFloat32Array(); he_a.resize(eni * enj); he_a.fill(0.0)
	var er_a: PackedFloat32Array = PackedFloat32Array(); er_a.resize(eni * enj); er_a.fill(0.0)
	var cap_a: PackedFloat32Array = PackedFloat32Array(); cap_a.resize(eni * enj); cap_a.fill(0.0)
	var cliff_a: PackedFloat32Array = PackedFloat32Array(); cliff_a.resize(eni * enj); cliff_a.fill(0.0)
	var slope_a: PackedFloat32Array = PackedFloat32Array(); slope_a.resize(eni * enj); slope_a.fill(0.0)
	var wt_a: PackedFloat32Array = PackedFloat32Array(); wt_a.resize(eni * enj); wt_a.fill(0.0)
	var coast_a: PackedFloat32Array = PackedFloat32Array(); coast_a.resize(eni * enj); coast_a.fill(0.0)

	# 1. Warp + Q on the halo grid driven by the macro continent.
	for jj in enj:
		var y: float = float(ej0 + jj) * lat
		var row: int = jj * eni
		for ii in eni:
			var x: float = float(ei0 + ii) * lat
			var w: Vector2 = land_warp(seeds, x, y)
			var wx: float = w.x
			var wy: float = w.y
			wx_a[row + ii] = wx
			wy_a[row + ii] = wy
			hydro.pick_ref(x, y)
			var h: Hyd.MacroWorld = hydro.cur_h
			var lx: float = hydro.cur_lx
			var ly: float = hydro.cur_ly
			var he: float = h.elev_at(lx, ly)
			var er: float = h.erosion_at(lx, ly)
			var valley: float = h.valley_at(lx, ly)
			var cap: float = h.caprock_at(lx, ly)
			var moist: float = 0.5
			if he > 0.08 and he <= 0.42 and cap > 0.50:
				moist = hydro.climate_at_in(h, lx, ly, x, y, he, valley).y
			he_a[row + ii] = he
			er_a[row + ii] = er
			val_a[row + ii] = valley
			cliff_a[row + ii] = h.cliffiness_at(lx, ly)
			slope_a[row + ii] = h.slope_at(lx, ly)
			wt_a[row + ii] = h.water_table_at(lx, ly)
			coast_a[row + ii] = h.coast_signed_at(lx, ly)
			var pv: float = h.pv_at(lx, ly)
			var strata: float = h.strata_at(lx, ly)
			cap_a[row + ii] = cap
			q[row + ii] = terrain_q(seeds, x, y, wx, wy, he, er, valley, pv, cap, strata, moist)
	q = _clean_q_plateaus(q, eni, enj)

	var n: int = nx * ny
	grid.nodes.resize(n)
	for idx in n:
		grid.nodes[idx] = Sample.new()
	var d2: PackedFloat32Array = PackedFloat32Array(); d2.resize(n)

	# 2. Signed distances to each tier contour.
	for k in TIER_COUNT:
		var level: float = TIER_THRESHOLDS[k]
		d2.fill(SPLAT_R * SPLAT_R)
		for jj in enj:
			var y: float = float(ej0 + jj) * lat
			var row: int = jj * eni
			for ii in eni:
				var qa: float = q[row + ii]
				if ii + 1 < eni:
					var qb: float = q[row + ii + 1]
					if (qa >= level) != (qb >= level):
						var frac: float = clampf((level - qa) / (qb - qa), 0.0, 1.0)
						var xc: float = (float(ei0 + ii) + frac) * lat
						_splat_crossing(d2, xc, y, i0, j0, nx, ny)
				if jj + 1 < enj:
					var qb2: float = q[row + eni + ii]
					if (qa >= level) != (qb2 >= level):
						var frac2: float = clampf((level - qa) / (qb2 - qa), 0.0, 1.0)
						var yc: float = (float(ej0 + jj) + frac2) * lat
						var xc2: float = float(ei0 + ii) * lat
						_splat_crossing(d2, xc2, yc, i0, j0, nx, ny)
		for j in ny:
			var hi_row: int = (j + E_HALO) * eni + E_HALO
			var row2: int = j * nx
			for i in nx:
				var qv: float = q[hi_row + i]
				var sign_v: float = 1.0 if qv >= level else -1.0
				var mag: float = minf(sqrt(d2[row2 + i]), DIST_CLAMP)
				var s0: TsSample = grid.nodes[row2 + i]
				s0.d[k] = sign_v * mag

	# 3. Base, hills, basins, elevation overlay, trail distance, ground texture fields.
	for j in ny:
		var y: float = float(j0 + j) * lat
		for i in nx:
			var x: float = float(i0 + i) * lat
			var hi: int = (j + E_HALO) * eni + i + E_HALO
			var wx: float = wx_a[hi]
			var wy: float = wy_a[hi]
			var valley: float = val_a[hi]
			var sw: Vector2 = _style_weights(seeds, wx, wy)
			var soft_old: float = sw.x
			var smooth_w: float = sw.y
			# Multi-scale smoothed Q gradient (r = 4 and r = 9 lattice cells).
			var rs4: int = 4 * eni
			var dx1: float = ((q[hi + 4] + q[hi + 4 - rs4] + q[hi + 4 + rs4]) - (q[hi - 4] + q[hi - 4 - rs4] + q[hi - 4 + rs4])) / (6.0 * 4.0 * lat)
			var dy1: float = ((q[hi + rs4] + q[hi + rs4 - 4] + q[hi + rs4 + 4]) - (q[hi - rs4] + q[hi - rs4 - 4] + q[hi - rs4 + 4])) / (6.0 * 4.0 * lat)
			var rs9: int = 9 * eni
			var dx2: float = ((q[hi + 9] + q[hi + 9 - rs9] + q[hi + 9 + rs9]) - (q[hi - 9] + q[hi - 9 - rs9] + q[hi - 9 + rs9])) / (6.0 * 9.0 * lat)
			var dy2: float = ((q[hi + rs9] + q[hi + rs9 - 9] + q[hi + rs9 + 9]) - (q[hi - rs9] + q[hi - rs9 - 9] + q[hi - rs9 + 9])) / (6.0 * 9.0 * lat)
			var qgx: float = 0.45 * dx1 + 0.55 * dx2
			var qgy: float = 0.45 * dy1 + 0.55 * dy2
			var he: float = he_a[hi]
			var er: float = er_a[hi]
			var cap: float = cap_a[hi]
			var hm: float = N.perlin2(seeds.hill_mask, wx * 0.00038 + 7.1, wy * 0.00048 - 3.4)
			var hill_mask: float = N._smoothstep((hm - 0.14) / 0.30)
			var h1: Vector3 = N.perlin2_d(seeds.hill_dome, wx * 0.0052 + 1.7, wy * 0.0044 - 2.9)
			var h2: float = N.perlin2(seeds.hill_small, wx * 0.0115 - 4.2, wy * 0.0096 + 3.3)
			var raw: float = clampf(0.46 + 0.86 * h1.x + 0.16 * h2, 0.0, 1.0)
			var bm: float = N.perlin2(seeds.basin, wx * 0.00050 + 4.7, wy * 0.00068 - 8.2)
			var basin: float = N._smoothstep((bm - 0.16) / 0.14)
			var h_s: float = clampf(he * (1.0 - valley * 0.85), 0.0, 1.0)
			var low: float = 1.0 - N._smoothstep((h_s - 0.10) / 0.42)
			var coast: float = coast_a[hi]
			var beach_flat: float = 1.0
			if coast > -0.14:
				beach_flat = 1.0 - N._smoothstep((coast + 0.14) / 0.10)
			var gate: float = low * (1.0 - basin) * hill_mask * beach_flat
			var ga: float = HILL_AMP * gate * 0.86
			var gx: float = ga * h1.y * 0.0052
			var gy: float = ga * h1.z * 0.0044
			var hgrad: float = sqrt(gx * gx + gy * gy)
			var hshade: float = 0.55 * gx - 0.68 * gy
			var hill: float = HILL_AMP * gate * raw
			var dip: float = -BASIN_DIP * basin * low
			var micro: float = (0.48 * N.perlin2(seeds.micro1, wx * 0.021 - 1.3, wy * 0.024 + 5.9) \
				+ 0.18 * N.perlin2(seeds.micro2, wx * 0.062 + 3.7, wy * 0.071 - 2.1)) * beach_flat
			var base: float
			if coast > 0.0:
				base = maxf(1.4 - coast * 2.5, 0.2)
			else:
				base = maxf(PLAIN_BASE + micro + low * (hill + dip), 0.15)
			hydro.pick_ref(x, y)
			var h: Hyd.MacroWorld = hydro.cur_h
			var lx: float = hydro.cur_lx
			var ly: float = hydro.cur_ly
			var rv: Hyd.RiverSample = h.river_at(lx, ly)
			var river: float = minf(rv.norm, 4.0)
			var flow_x: float = rv.fx
			var flow_y: float = rv.fy
			var elev: float = _bio_elevation(seeds, wx, wy, he, valley)
			var td: Vector3 = trails.dist_and_dir(x, y)
			var trail: float = td.x
			var ttx: float = td.y
			var tty: float = td.z
			var ramp: float = ramp_mask_world(seeds, x, y, trail)
			var ramp_w: float = ramp_half_world(seeds, x, y) - trail
			var qn: float = sqrt(qgx * qgx + qgy * qgy)
			var ramp_align: float = 0.0
			if trail < TRAIL_MAX_D and qn > 1e-6:
				ramp_align = clampf(absf((ttx * qgx + tty * qgy) / qn), 0.0, 1.0)
			var cluster: float = 0.78 * N.perlin2(seeds.cluster1, wx * 0.0068 + 4.4, wy * 0.0082 - 6.6) \
				+ 0.32 * N.perlin2(seeds.cluster2, wx * 0.017 - 2.8, wy * 0.020 + 1.9)
			var pat: float = 0.85 * N.perlin2(seeds.pat1, wx * 0.019 + 8.8, wy * 0.023 - 3.1) \
				+ 0.28 * N.perlin2(seeds.pat2, wx * 0.045 - 6.2, wy * 0.052 + 4.5)
			var soft: float = _decisive_soft(soft_old, er, cap) * _soft_summit_fade(h_s)
			var s: TsSample = grid.nodes[j * nx + i]
			s.base = base
			s.hshade = hshade
			s.hgrad = hgrad
			s.elev = elev
			s.trail = trail
			s.ramp = ramp
			s.ramp_w = ramp_w
			s.cluster = cluster
			s.pat = pat
			s.coast = coast
			s.river = river
			s.flow_x = flow_x
			s.flow_y = flow_y
			s.pool = 0.0
			s.soft = soft
			s.smooth = smooth_w
			s.qx = qgx
			s.qy = qgy
			s.half_w = rv.half_w
			s.rdist = rv.dist
			s.valley = valley
			s.sediment = h.sediment_at(lx, ly)
			s.cliffiness = cliff_a[hi]
			s.gorge = valley
			s.lip = h.lip_at(lx, ly)
			s.water_table = wt_a[hi]
			s.slope_macro = slope_a[hi]
			s.ramp_align = ramp_align
			# Highland ridge/gully detail.
			if he > 0.24:
				var w: float = tier_width(s)
				var min_d: float = DIST_CLAMP
				for k in TIER_COUNT:
					min_d = minf(min_d, absf(s.d[k]))
				var cliff_fade: float = N._smoothstep((min_d - 0.5 * w - 6.0) / 8.0)
				var high_fade: float = N._smoothstep((he - 0.24) / 0.08)
				var soft_fade: float = clampf(1.0 - soft, 0.0, 1.0)
				var ramp_fade: float = clampf(1.0 - ramp_mask_of(s), 0.0, 1.0)
				var coast_fade: float = N._smoothstep((-0.02 - coast) / 0.06)
				var river_fade: float = minf(N._smoothstep((river - 1.05) / 0.9), N._smoothstep((rv.dist - 5.0) / 20.0))
				var base_fade: float = N._smoothstep((base - 1.2) / 1.4)
				var mask: float = high_fade * soft_fade * ramp_fade * cliff_fade * coast_fade * river_fade * base_fade
				if mask > 0.0:
					var gv: Vector3 = N.gully_fbm(seeds.gully, x, y, GULLY_FX, GULLY_FY, GULLY_OCTAVES)
					s.gully = gv.x * GULLY_AMP * mask
					var g_mag: float = sqrt(gv.y * gv.y + gv.z * gv.z)
					s.gully_grad = GULLY_AMP * mask * g_mag


# ======================================================================================
# Grid-field view used by reachability reports (Rust `GridField`)
# ======================================================================================

class _GridField:
	extends RefCounted
	var nodes: NodeGrid

	func _init(nodes_: NodeGrid) -> void:
		nodes = nodes_

	func sample_xy(x: float, y: float) -> TsSample:
		return nodes.sample_xy(x, y)

	func height_at(x: float, y: float) -> float:
		return nodes.height_at(x, y)

	func ramp_mask_at(x: float, y: float) -> float:
		var s: TsSample = nodes.sample_xy(x, y)
		var t: float = (RAMP_HALF + RAMP_EDGE - s.trail) / RAMP_EDGE
		if t <= 0.0:
			return 0.0
		if t >= 1.0:
			return 1.0
		return t * t * (3.0 - 2.0 * t)

	func slope_limit_at(_x: float, _y: float) -> float:
		return WALK_SLOPE_MAX


# ======================================================================================
# TsTerrain (= SmoothTerrain)
# ======================================================================================

## Active world seed (u64 bit pattern as GDScript int).
var seed: int = 0
## Per-field seed stream (Rust `Seeds`): `seeds.lip`, `seeds.strata`, `seeds.crack`,
## `seeds.cave`, `seeds.stipple`, `seeds.detail_cell`, `seeds.props`, `seeds.trail_tex`,
## `seeds.warp1`, `seeds.warp2`, `seeds.pat1`, `seeds.pat2`, `seeds.river_warp`, ...
var seeds: Seeds = null
## Hydrology of origin region (0, 0) (Rust `SmoothTerrain::hydro`).
var hydro: Hyd.MacroWorld = null
var _regions: Dictionary = {}
var _region_order: Array = []
var _blocks: Dictionary = {}
var _block_order: Array = []


func _init(seed_value: int = 7) -> void:
	seed = seed_value
	seeds = Seeds.derive(seed_value)
	hydro = Hyd.MacroWorld.build(seed_value)


## Macro region (rx, ry) containing world point `(x, y)`.
static func region_of(x: float, y: float) -> Vector2i:
	return Hyd.region_of(x, y)


## Hydrology of macro region `(rx, ry)` (built on first use, cached; region (0,0) is
## the eager origin `hydro`).
func region_hydro(rx: int, ry: int) -> Hyd.MacroWorld:
	if rx == 0 and ry == 0:
		return hydro
	var key: Vector2i = Vector2i(rx, ry)
	if _regions.has(key):
		return _regions[key]
	var built: Hyd.MacroWorld = Hyd.MacroWorld.build(Hyd.region_seed(seed, rx, ry))
	if _regions.size() >= REGION_CACHE_CAP:
		var old = _region_order.pop_front()
		_regions.erase(old)
	_regions[key] = built
	_region_order.append(key)
	return built


## Number of non-origin regions currently cached (tests / diagnostics).
func cached_region_count() -> int:
	return _regions.size()


func _hydro_coords(x: float, y: float) -> Array:
	var r: Vector2i = Hyd.region_of(x, y)
	return [region_hydro(r.x, r.y), x - float(r.x) * Hyd.REGION_SPAN, y - float(r.y) * Hyd.REGION_SPAN]


# ---- hydrology passthroughs (world coords) -------------------------------------------

func elev_at(x: float, y: float) -> float:
	var r: Vector2i = Hyd.region_of(x, y)
	return region_hydro(r.x, r.y).elev_at(x - float(r.x) * Hyd.REGION_SPAN, y - float(r.y) * Hyd.REGION_SPAN)


func erosion_at(x: float, y: float) -> float:
	var r: Vector2i = Hyd.region_of(x, y)
	return region_hydro(r.x, r.y).erosion_at(x - float(r.x) * Hyd.REGION_SPAN, y - float(r.y) * Hyd.REGION_SPAN)


func rain_at(x: float, y: float) -> float:
	var r: Vector2i = Hyd.region_of(x, y)
	return region_hydro(r.x, r.y).rain_at(x - float(r.x) * Hyd.REGION_SPAN, y - float(r.y) * Hyd.REGION_SPAN)


func coast_signed_at(x: float, y: float) -> float:
	var r: Vector2i = Hyd.region_of(x, y)
	return region_hydro(r.x, r.y).coast_signed_at(x - float(r.x) * Hyd.REGION_SPAN, y - float(r.y) * Hyd.REGION_SPAN)


func valley_at(x: float, y: float) -> float:
	var r: Vector2i = Hyd.region_of(x, y)
	return region_hydro(r.x, r.y).valley_at(x - float(r.x) * Hyd.REGION_SPAN, y - float(r.y) * Hyd.REGION_SPAN)


## Nearest river channel sample at world `(x, y)` (fresh `TsHydro.RiverSample`).
func river_at(x: float, y: float) -> Hyd.RiverSample:
	var r: Vector2i = Hyd.region_of(x, y)
	return region_hydro(r.x, r.y).river_at(x - float(r.x) * Hyd.REGION_SPAN, y - float(r.y) * Hyd.REGION_SPAN)


func sediment_at(x: float, y: float) -> float:
	var r: Vector2i = Hyd.region_of(x, y)
	return region_hydro(r.x, r.y).sediment_at(x - float(r.x) * Hyd.REGION_SPAN, y - float(r.y) * Hyd.REGION_SPAN)


func is_lake_at(x: float, y: float) -> bool:
	var r: Vector2i = Hyd.region_of(x, y)
	return region_hydro(r.x, r.y).is_lake_at(x - float(r.x) * Hyd.REGION_SPAN, y - float(r.y) * Hyd.REGION_SPAN)


# ---- point sampling ------------------------------------------------------------------

func _block_at(x: float, y: float) -> NodeGrid:
	var bx: int = int(floorf(x / BLOCK_PX))
	var by: int = int(floorf(y / BLOCK_PX))
	var key: Vector2i = Vector2i(bx, by)
	if _blocks.has(key):
		return _blocks[key]
	var x0: float = float(bx) * BLOCK_PX
	var y0: float = float(by) * BLOCK_PX
	var grid := NodeGrid.new(self, x0, y0, x0 + BLOCK_PX, y0 + BLOCK_PX)
	if _blocks.size() >= BLOCK_CACHE_CAP:
		var old = _block_order.pop_front()
		_blocks.erase(old)
	_blocks[key] = grid
	_block_order.append(key)
	return grid


## Field sample at world `(x, y)` (fresh `TsSample`; R = block cache of 256 px grids).
func sample_at(x: float, y: float) -> TsSample:
	return _block_at(x, y).sample_xy(x, y)


## Field sample written into `out` (no allocation).
func sample_at_into(x: float, y: float, out: TsSample) -> void:
	_block_at(x, y).sample_xy_into(x, y, out)


## Continuous world height `z(x, y)` in px.
func height_at(x: float, y: float) -> float:
	return height_of(sample_at(x, y))


## Screen-space y of the terrain surface at `(x, y)` (projection `y - z`).
func ground_screen_y(x: float, y: float) -> float:
	return y - height_at(x, y)


## Exact single-point coupled climate `(temperature, moisture)`.
func climate_exact_at(x: float, y: float) -> Vector2:
	var r: Vector2i = Hyd.region_of(x, y)
	var h: Hyd.MacroWorld = region_hydro(r.x, r.y)
	var lx: float = x - float(r.x) * Hyd.REGION_SPAN
	var ly: float = y - float(r.y) * Hyd.REGION_SPAN
	var he: float = h.elev_at(lx, ly)
	var valley: float = h.valley_at(lx, ly)
	return climate_core(seeds, h, lx, ly, x, y, he, valley, h.river_dist_at(lx, ly))


## Continuous climate at `(x, y)`: bilinear interpolation of the 8 px climate lattice.
func climate_point(x: float, y: float) -> Vector2:
	var lat: float = 8.0
	var gx: float = x / lat
	var gy: float = y / lat
	var ix: float = floorf(gx)
	var iy: float = floorf(gy)
	var fx: float = gx - ix
	var fy: float = gy - iy
	var p00: Vector2 = climate_exact_at(ix * lat, iy * lat)
	var p10: Vector2 = climate_exact_at((ix + 1.0) * lat, iy * lat)
	var p01: Vector2 = climate_exact_at(ix * lat, (iy + 1.0) * lat)
	var p11: Vector2 = climate_exact_at((ix + 1.0) * lat, (iy + 1.0) * lat)
	return Vector2(
		mix4(p00.x, p10.x, p01.x, p11.x, fx, fy),
		mix4(p00.y, p10.y, p01.y, p11.y, fx, fy))


## Climate at `(x, y)` plus the mountain elevation overlay: Vector3(t, m, elev).
func climate_and_elev_at(x: float, y: float) -> Vector3:
	var tm: Vector2 = climate_point(x, y)
	var s: TsSample = sample_at(x, y)
	return Vector3(tm.x, tm.y, s.elev)


## Dominant biome index 0..8 at world `(x, y)` (argmax of `biome_weights`).
func biome_at(x: float, y: float) -> int:
	var c: Vector3 = climate_and_elev_at(x, y)
	return Bio.from_climate(c.x, c.y, c.z)


## Biome at `(x, y)` plus its blend margin: Vector2(biome, margin).
func biome_margin_at(x: float, y: float) -> Vector2:
	var c: Vector3 = climate_and_elev_at(x, y)
	var w: PackedFloat32Array = Bio.biome_weights(c.x, c.y, c.z)
	var best: int = 0
	var second: float = 0.0
	for i in Bio.COUNT:
		if w[i] > w[best]:
			second = w[best]
			best = i
		elif w[i] > second:
			second = w[i]
	return Vector2(float(best), w[best] - second)


## Biome art data at world `(x, y)` (shared Dictionary, see TsBiome.biome_def).
func biome_def_at(x: float, y: float) -> Dictionary:
	return Bio.biome_def(biome_at(x, y))


## Exact distance (px) from `(x, y)` to the nearest trail centreline (clamped).
func trail_distance_at(x: float, y: float) -> float:
	var trails := TrailIndex.new(self, x - 1.0, y - 1.0, x + 1.0, y + 1.0)
	return trails.dist(x, y)


## Ramp corridor mask at `(x, y)` (`0..=1`).
func ramp_mask_at(x: float, y: float) -> float:
	return ramp_mask_world(seeds, x, y, trail_distance_at(x, y))


## Geology style weights `(soft, smooth)` at world `(x, y)`.
func style_at(x: float, y: float) -> Vector2:
	var sw: Vector2 = _style_weights_world(seeds, x, y)
	var r: Vector2i = Hyd.region_of(x, y)
	var h: Hyd.MacroWorld = region_hydro(r.x, r.y)
	var lx: float = x - float(r.x) * Hyd.REGION_SPAN
	var ly: float = y - float(r.y) * Hyd.REGION_SPAN
	var he: float = h.elev_at(lx, ly)
	var valley: float = h.valley_at(lx, ly)
	var h_s: float = clampf(he * (1.0 - valley * 0.85), 0.0, 1.0)
	var soft: float = _decisive_soft(sw.x, h.erosion_at(lx, ly), h.caprock_at(lx, ly))
	return Vector2(soft * _soft_summit_fade(h_s), sw.y)


## Raw tier coordinate `Q(x, y)` of the terraced macro continent.
func land_q(x: float, y: float) -> float:
	var w: Vector2 = land_warp(seeds, x, y)
	var r: Vector2i = Hyd.region_of(x, y)
	var h: Hyd.MacroWorld = region_hydro(r.x, r.y)
	var lx: float = x - float(r.x) * Hyd.REGION_SPAN
	var ly: float = y - float(r.y) * Hyd.REGION_SPAN
	var he: float = h.elev_at(lx, ly)
	var valley: float = h.valley_at(lx, ly)
	var cap: float = h.caprock_at(lx, ly)
	var moist: float = 0.5
	if he > 0.08 and he <= 0.42 and cap > 0.50:
		moist = climate_core(seeds, h, lx, ly, x, y, he, valley, h.river_dist_at(lx, ly)).y
	return terrain_q(seeds, x, y, w.x, w.y, he, h.erosion_at(lx, ly), valley, h.pv_at(lx, ly), cap, h.strata_at(lx, ly), moist)


## Smooth macro biome elevation 0..=1 at `(x, y)`.
func bio_elev_xy(x: float, y: float) -> float:
	var w: Vector2 = land_warp(seeds, x, y)
	var r: Vector2i = Hyd.region_of(x, y)
	var h: Hyd.MacroWorld = region_hydro(r.x, r.y)
	var lx: float = x - float(r.x) * Hyd.REGION_SPAN
	var ly: float = y - float(r.y) * Hyd.REGION_SPAN
	return _bio_elevation(seeds, w.x, w.y, h.elev_at(lx, ly), h.valley_at(lx, ly))


## Cheap coarse probe at `(x, y)`: Vector3(biome, tier, 0) (ramp flag is always 0).
func probe_at(x: float, y: float) -> Vector3:
	var w: Vector2 = land_warp(seeds, x, y)
	var r: Vector2i = Hyd.region_of(x, y)
	var h: Hyd.MacroWorld = region_hydro(r.x, r.y)
	var lx: float = x - float(r.x) * Hyd.REGION_SPAN
	var ly: float = y - float(r.y) * Hyd.REGION_SPAN
	var he: float = h.elev_at(lx, ly)
	var valley: float = h.valley_at(lx, ly)
	var rd: float = h.river_dist_at(lx, ly)
	var tm: Vector2 = climate_core(seeds, h, lx, ly, x, y, he, valley, rd)
	var q: float = terrain_q(seeds, x, y, w.x, w.y, he, h.erosion_at(lx, ly), valley, h.pv_at(lx, ly), h.caprock_at(lx, ly), h.strata_at(lx, ly), tm.y)
	var elev: float = _bio_elevation(seeds, w.x, w.y, he, valley)
	var tier: int = int(clampf(floorf(q), 0.0, float(TIER_COUNT)))
	return Vector3(float(Bio.from_climate(tm.x, tm.y, elev)), float(tier), 0.0)


## Cheap direct coast-field sample (no lattice block).
func coast_fast_at(x: float, y: float) -> float:
	return coast_signed_at(x, y)


## Build the node grid, climate grid and trail index for a screen-space tile:
## `[TsTerrain.NodeGrid, TsTerrain.ClimateGrid, TsTerrain.TrailIndex]`.
func tile_grids(tx: int, ty: int) -> Array:
	var x0: float = float(tx * TILE_PX)
	var y0: float = float(ty * TILE_PX)
	var x1: float = x0 + float(TILE_PX)
	var y1: float = y0 + float(TILE_PX) + MAX_Z + 4.0
	var trails := TrailIndex.new(self, x0 - 6.0, y0 - 6.0, x1 + 6.0, y1 + 6.0)
	var nodes := NodeGrid.new(self, x0, y0 - 2.0, x1, y1, trails)
	var c: float = float(CLIMATE_LATTICE)
	var climate := ClimateGrid.new(self, x0 - c, y0 - c, x1 + c, y1 + c)
	return [nodes, climate, trails]


# ---- HeightField interface (movement.rs impl for SmoothTerrain) -----------------------

## Central-difference gradient `(dz/dx, dz/dy)` with `e = 0.25 px`; `(0, 0)` on
## non-finite input.
func gradient_at(x: float, y: float) -> Vector2:
	if not is_finite(x) or not is_finite(y):
		return Vector2.ZERO
	var e: float = 0.25
	var gx: float = (height_at(x + e, y) - height_at(x - e, y)) / (2.0 * e)
	var gy: float = (height_at(x, y + e) - height_at(x, y - e)) / (2.0 * e)
	if is_finite(gx) and is_finite(gy):
		return Vector2(gx, gy)
	return Vector2.ZERO


## Gradient magnitude (px/px).
func slope_at(x: float, y: float) -> float:
	var g: Vector2 = gradient_at(x, y)
	return sqrt(g.x * g.x + g.y * g.y)


## Generated terrain walks every non-wall slope up to WALK_SLOPE_MAX.
func slope_limit_at(_x: float, _y: float) -> float:
	return WALK_SLOPE_MAX


## Structural cliff / wall predicate the walker uses:
## `is_cliff_sample(sample) || gradient magnitude > WALK_SLOPE_MAX`.
func is_cliff_at(x: float, y: float) -> bool:
	var s: TsSample = sample_at(x, y)
	return is_cliff_sample(s) or slope_at(x, y) > WALK_SLOPE_MAX


# ---- reachability + spawn ------------------------------------------------------------

## Sample at `(x, y)` if it is gentle, dry, standable ground (Rust `gentle_ground_at`);
## returns a fresh TsSample or null.
func gentle_ground_at(x: float, y: float, max_slope: float):
	var s: TsSample = sample_at(x, y)
	if ramp_mask_from_trail(s.trail) > 0.3:
		return null
	if slope_mag_of(s) > max_slope:
		return null
	if in_transition(s, 0.03, 0.97):
		return null
	if height_of(s) > MAX_Z - 8.0:
		return null
	return s


## Height-only reachability sweep on any height-field-like object (Rust
## `reach_report_on`). `field` answers `height_at`, `is_cliff_at`, `slope_limit_at`,
## `ramp_mask_at`; a grid field (has `sample_xy`) takes the fast single-sample path.
static func reach_report_on(field, center: Vector2, step: float, half: int) -> Dictionary:
	var n: int = 2 * half + 1
	var ox: float = center.x - float(half) * step
	var oy: float = center.y - float(half) * step
	var total: int = n * n
	var hz: PackedFloat32Array = PackedFloat32Array(); hz.resize(total); hz.fill(0.0)
	var steep: PackedByteArray = PackedByteArray(); steep.resize(total); steep.fill(0)
	var fast: bool = field.has_method("sample_xy")
	if fast:
		for j in n:
			var y: float = oy + float(j) * step
			for i in n:
				var x: float = ox + float(i) * step
				var s: TsSample = field.sample_xy(x, y)
				var idx: int = j * n + i
				hz[idx] = height_of(s)
				var sl: float = slope_mag_of(s)
				steep[idx] = 1 if (is_cliff_sample(s) or sl > WALK_SLOPE_MAX) else 0
	else:
		for j in n:
			var y: float = oy + float(j) * step
			for i in n:
				var x: float = ox + float(i) * step
				var idx: int = j * n + i
				hz[idx] = float(field.height_at(x, y))
				steep[idx] = 1 if field.is_cliff_at(x, y) else 0
	# 2. Local gradient per sample (central differences on the sample grid).
	var slope: PackedFloat32Array = PackedFloat32Array(); slope.resize(total); slope.fill(0.0)
	for j in n:
		var ju: int = maxi(j - 1, 0)
		var jd: int = mini(j + 1, n - 1)
		for i in n:
			var il: int = maxi(i - 1, 0)
			var ir: int = mini(i + 1, n - 1)
			var sx: float = (hz[j * n + ir] - hz[j * n + il]) / (float(maxi(ir - il, 1)) * step)
			var sy: float = (hz[jd * n + i] - hz[ju * n + i]) / (float(maxi(jd - ju, 1)) * step)
			slope[j * n + i] = sqrt(sx * sx + sy * sy)
	# 3. Directed flood fill from the sample nearest to `center`.
	var si: int = clampi(int(roundf((center.x - ox) / step)), 0, n - 1)
	var sj: int = clampi(int(roundf((center.y - oy) / step)), 0, n - 1)
	var start: int = sj * n + si
	var visited: PackedByteArray = PackedByteArray(); visited.resize(total); visited.fill(0)
	var queue: PackedInt32Array = PackedInt32Array(); queue.resize(total)
	var qhead: int = 0
	var qtail: int = 0
	visited[start] = 1
	queue[qtail] = start
	qtail += 1
	while qhead < qtail:
		var idx2: int = queue[qhead]
		qhead += 1
		var j2: int = idx2 / n
		var i2: int = idx2 % n
		var z0: float = hz[idx2]
		var x0: float = ox + float(i2) * step
		var y0: float = oy + float(j2) * step
		for dir in [[0, 1], [0, -1], [1, 0], [-1, 0]]:
			var ni: int = i2 + int(dir[0])
			var nj: int = j2 + int(dir[1])
			if ni < 0 or nj < 0 or ni >= n or nj >= n:
				continue
			var nidx: int = nj * n + ni
			var z1: float = hz[nidx]
			var lim: float = WALK_SLOPE_MAX
			if not fast:
				lim = maxf(float(field.slope_limit_at(x0, y0)), float(field.slope_limit_at(ox + float(ni) * step, oy + float(nj) * step)))
			if z1 > z0 + STEP_UP + lim * step:
				continue
			var zm: float = float(field.height_at(x0 + float(dir[0]) * step * 0.5, y0 + float(dir[1]) * step * 0.5))
			if zm > z0 + STEP_UP + lim * step * 0.5:
				continue
			if steep[nidx] != 0 and not (z1 < z0 - 0.75):
				continue
			if visited[nidx] == 0:
				visited[nidx] = 1
				queue[qtail] = nidx
				qtail += 1
	# 4. Statistics.
	var standable: int = 0
	var unreachable_standable: int = 0
	var tier_mask: int = 0
	var ramp_samples: int = 0
	var cliff_lips: int = 0
	var cliffs: int = 0
	var start_tier: int = tier_of_z(hz[start])
	for j in n:
		for i in n:
			var idx3: int = j * n + i
			var stand: bool = slope[idx3] <= STANDABLE_SLOPE
			if stand:
				standable += 1
				if visited[idx3] == 0:
					unreachable_standable += 1
			if visited[idx3] == 0:
				continue
			var tier: int = tier_of_z(hz[idx3])
			tier_mask |= 1 << tier
			if stand:
				var wx: float = ox + float(i) * step
				var wy: float = oy + float(j) * step
				if float(field.ramp_mask_at(wx, wy)) > 0.6 and slope[idx3] > 0.12:
					ramp_samples += 1
			var drop_any: bool = false
			for dir2 in [[0, 1], [0, -1], [1, 0], [-1, 0]]:
				var ni2: int = i + int(dir2[0])
				var nj2: int = j + int(dir2[1])
				if ni2 < 0 or nj2 < 0 or ni2 >= n or nj2 >= n:
					continue
				var dz: float = hz[idx3] - hz[nj2 * n + ni2]
				if dz > 8.0:
					drop_any = true
					if nj2 == j + 1 and ni2 == i:
						cliff_lips += 1
			if drop_any:
				cliffs += 1
	return {
		"center": center, "step": step, "half": half, "samples": total,
		"reachable": qtail, "standable": standable,
		"unreachable_standable": unreachable_standable, "tier_mask": tier_mask,
		"start_tier": start_tier, "ramp_samples": ramp_samples,
		"cliff_lips": cliff_lips, "cliffs": cliffs,
	}


## Reachability report on the terrain using a precomputed lattice block.
func reach_report(center: Vector2, step: float, half: int) -> Dictionary:
	var m: float = float(half) * step + step + 8.0
	var nodes := NodeGrid.new(self, center.x - m, center.y - m, center.x + m, center.y + m)
	return reach_report_on(_GridField.new(nodes), center, step, half)


static func _popcount(v: int) -> int:
	var c: int = 0
	var x: int = v
	while x != 0:
		x &= x - 1
		c += 1
	return c


## Find a pleasant spawn point near the world origin (Rust `SmoothTerrain::find_spawn`).
## Deterministic per seed. Expensive: runs reachability reports (see docs for timings).
func find_spawn() -> Vector2:
	var cands: Array = [Vector2(0.0, 0.0)]
	for ring in range(1, 41):
		var radius: float = float(ring) * 44.0
		var count: int = 6 + ring * 4
		for k in count:
			var ang: float = (float(k) / float(count)) * TAU + float(ring) * 0.618 + 0.37
			cands.append(Vector2(radius * cos(ang), radius * sin(ang)))
	var best_strict = null
	var best_fallback = null
	var evals: int = 0
	var strict_found: int = 0
	for cand in cands:
		if strict_found >= 3 or evals >= SPAWN_MAX_EVALS:
			break
		if gentle_ground_at(cand.x, cand.y, 0.5) == null:
			continue
		var cs: TsSample = sample_at(cand.x, cand.y)
		if is_water(biome_at(cand.x, cand.y), cs) or cs.river < 1.25:
			continue
		var q_n: float = land_q(cand.x, cand.y - 150.0)
		var q_s: float = land_q(cand.x, cand.y + 150.0)
		if absf(q_n - q_s) < 0.9:
			continue
		var rep: Dictionary = reach_report(cand, REACH_STEP, SPAWN_HALF)
		evals += 1
		var tiers: int = _popcount(int(rep.tier_mask))
		var reachable: int = int(rep.reachable)
		var score: float = float(reachable) \
			+ 70.0 * float(mini(int(rep.ramp_samples), 80)) \
			+ 55.0 * float(mini(int(rep.cliff_lips), 80)) \
			+ 900.0 * float(tiers) \
			+ (600.0 if int(rep.start_tier) == 0 else 0.0)
		var strict: bool = reachable >= SPAWN_REACH_MIN and tiers >= SPAWN_TIERS_MIN \
			and int(rep.ramp_samples) >= SPAWN_RAMP_MIN and int(rep.cliff_lips) >= SPAWN_CLIFF_MIN
		if strict:
			strict_found += 1
			if best_strict == null or score > float(best_strict[0]):
				best_strict = [score, cand]
		elif best_fallback == null or score > float(best_fallback[0]) \
				or (score == float(best_fallback[0]) and reachable > int(best_fallback[1])):
			best_fallback = [score, reachable, cand]
	if best_strict != null:
		return best_strict[1]
	if best_fallback != null and int(best_fallback[1]) >= SPAWN_REACH_MIN:
		return best_fallback[2]
	var fallback_dry: Vector2 = Vector2(0.0, 0.0)
	for ring in range(0, 41):
		var radius: float = float(ring) * 44.0
		var count: int = 1 if ring == 0 else 6 + ring * 4
		for k in count:
			var ang: float = (float(k) / float(count)) * TAU + float(ring) * 0.618 + 0.37
			var p: Vector2 = Vector2(radius * cos(ang), radius * sin(ang))
			if gentle_ground_at(p.x, p.y, 0.5) != null:
				var cs2: TsSample = sample_at(p.x, p.y)
				if not is_water(biome_at(p.x, p.y), cs2) and cs2.river >= 1.25:
					return p
	return fallback_dry


## Coarse probe of one tile: Vector2(biome share 0..1, tier changes / cliffs).
func _tile_biome_probe(tx: int, ty: int, biome: int) -> Vector2:
	var x0: float = float(tx * TILE_PX)
	var y0: float = float(ty * TILE_PX)
	var hits: int = 0
	var tiers: PackedInt32Array = PackedInt32Array(); tiers.resize(25)
	for j in 5:
		for i in 5:
			var x: float = x0 + 28.0 + float(i) * 50.0
			var y: float = y0 + 28.0 + float(j) * 50.0
			var pb: Vector3 = probe_at(x, y)
			if int(pb.x) == biome and (int(pb.y) > 0 or coast_fast_at(x, y) <= 0.0):
				hits += 1
			tiers[j * 5 + i] = int(pb.y)
	var cliffs: int = 0
	for j in 4:
		for i in 5:
			if tiers[j * 5 + i] != tiers[(j + 1) * 5 + i]:
				cliffs += 1
	for j in 5:
		for i in 4:
			if tiers[j * 5 + i] != tiers[j * 5 + i + 1]:
				cliffs += 1
	return Vector2(float(hits) / 25.0, float(cliffs))


static func _ring_offset(ring: int, k: int) -> Vector2i:
	if ring == 0:
		return Vector2i(0, 0)
	var side: int = k / (2 * ring)
	var t: int = k % (2 * ring)
	if side == 0:
		return Vector2i(t - ring, -ring)
	if side == 1:
		return Vector2i(ring, t - ring)
	if side == 2:
		return Vector2i(ring - t, ring)
	return Vector2i(-ring, ring - t)


## Screen tile `(tx, ty)` a world point is drawn in (columns world x, rows y - z).
static func tile_of_point(x: float, screen_y: float) -> Vector2i:
	return Vector2i(int(floorf(x / float(TILE_PX))), int(floorf(screen_y / float(TILE_PX))))


static func _sort_cands(cands: Array) -> void:
	cands.sort_custom(func(a, b) -> bool:
		if a[0] != b[0]:
			return a[0] > b[0]
		if a[2] != b[2]:
			return a[2] < b[2]
		return a[1] < b[1])


static func _find_biome_sort(_a, _b) -> void:
	pass


## Find a terrain-rich sample of `biome` around `near_tile` (ring search capped at
## `max_tiles` tiles). Returns a Dictionary or null (Rust `find_biome_sample`).
func find_biome_sample(biome: int, near_tile: Vector2i, max_tiles: int):
	var ntx: int = near_tile.x
	var nty: int = near_tile.y
	var scanned: int = 0
	var ring: int = 0
	var cands: Array = []
	while true:
		var ring_tiles: int = 1 if ring == 0 else ring * 8
		var stop: bool = false
		for k in ring_tiles:
			if scanned >= max_tiles:
				stop = true
				break
			var off: Vector2i = _ring_offset(ring, k)
			var tx: int = ntx + off.x
			var ty: int = nty + off.y
			scanned += 1
			var pr: Vector2 = _tile_biome_probe(tx, ty, biome)
			var share: float = pr.x
			var cliffs: int = int(pr.y)
			if share >= 0.22:
				var score: float
				if biome == Bio.B.HIGHLAND_ROCK or biome == Bio.B.SNOWY_ALPINE:
					score = share * 100.0 + float(cliffs) * 5.0
				else:
					score = share * 100.0 - float(maxi(cliffs - 4, 0)) * 1.5
				cands.append([score, tx, ty])
				if cands.size() >= 4 and ring >= 4:
					_sort_cands(cands)
					var top: Array = []
					for ci in mini(4, cands.size()):
						top.append(Vector2i(int(cands[ci][1]), int(cands[ci][2])))
					var s = _verify_tiles(top, biome, scanned)
					if s != null:
						return s
					cands.clear()
		if stop:
			break
		ring += 1
		if ring > 800:
			break
	_sort_cands(cands)
	var tiles: Array = []
	for ci in mini(24, cands.size()):
		tiles.append(Vector2i(int(cands[ci][1]), int(cands[ci][2])))
	return _verify_tiles(tiles, biome, scanned)


func _verify_tiles(tiles: Array, biome: int, scanned: int):
	for t in tiles:
		var one: Array = [t]
		var s = _verify_biome_tiles(one, biome, scanned)
		if s != null:
			return s
	return null


func _verify_biome_tiles(pending: Array, biome: int, scanned: int):
	var batch: Array = pending.duplicate()
	pending.clear()
	for t in batch:
		var tx: int = t.x
		var ty: int = t.y
		var pr: Vector2 = _tile_biome_probe(tx, ty, biome)
		var share: float = pr.x
		var cliffs: int = int(pr.y)
		if share < 0.45:
			continue
		var x0: float = float(tx * TILE_PX)
		var y0: float = float(ty * TILE_PX)
		var grids: Array = tile_grids(tx, ty)
		var nodes: NodeGrid = grids[0]
		var climate: ClimateGrid = grids[1]
		var landings: Array = []
		for j in 8:
			for i in 8:
				var x: float = x0 + 16.0 + float(i) * 32.0
				var y: float = y0 + 16.0 + float(j) * 32.0
				var s: TsSample = nodes.sample_xy(x, y)
				if ramp_mask_from_trail(s.trail) > 0.3:
					continue
				if slope_mag_of(s) > 0.5:
					continue
				if in_transition(s, 0.03, 0.97):
					continue
				var tm: Vector2 = climate.at(x, y)
				if Bio.from_climate(tm.x, tm.y, s.elev) != biome:
					continue
				if is_water(biome, s):
					continue
				var z: float = height_of(s)
				if z > MAX_Z - 8.0:
					continue
				var tp: Vector2i = tile_of_point(x, y - z)
				if tp.x != tx or tp.y != ty:
					continue
				landings.append(Vector2(x, y))
		var nl: int = landings.size()
		var keys: PackedFloat32Array = PackedFloat32Array(); keys.resize(nl)
		for li in nl:
			keys[li] = absf(landings[li].x - x0 - 128.0) + absf(landings[li].y - y0 - 128.0)
		var order: Array = []
		for li in nl:
			order.append(li)
		order.sort_custom(func(a: int, b: int) -> bool:
			if keys[a] == keys[b]:
				return a < b
			return keys[a] < keys[b])
		for oi in mini(3, nl):
			var land: Vector2 = landings[order[oi]]
			var rep: Dictionary = reach_report(land, REACH_STEP, SAMPLE_HALF)
			if int(rep.reachable) >= SAMPLE_REACH_MIN \
					and int(rep.reachable) * 100 >= SAMPLE_REACH_SHARE_MIN * int(rep.samples) \
					and int(rep.tier_mask) != 0:
				var z2: float = height_at(land.x, land.y)
				return {
					"biome": biome, "tile_x": tx, "tile_y": ty,
					"x": land.x, "y": land.y, "z": z2,
					"biome_share": share, "reachable": int(rep.reachable),
					"tier_mask": int(rep.tier_mask), "ramp_samples": int(rep.ramp_samples),
					"cliff_lips": int(rep.cliff_lips), "cliffs": cliffs,
					"ramps": int(rep.ramp_samples), "tiles_scanned": scanned,
				}
	return null
