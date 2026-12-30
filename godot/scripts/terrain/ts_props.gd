class_name TsProps
extends RefCounted
## Deterministic decorative prop scatter in world space — layered priority dominance.
## Port of crates/terrain_smooth/src/props.rs.
##
## Props are placed on per-layer world-anchored candidate lattices (independent hash
## salts + jitter) evaluated in strict descending priority order: trees (giant -> tall ->
## medium -> small -> saplings), rocks (arch/outcrop/erratic/talus/bank/beach), bushes,
## flowers, glowcaps, reeds, G1 grass. A tile evaluates blocking candidates in the query
## rect expanded by HALO_PX and emits only accepted props whose projected base row
## screen_y = y - z rounds into this tile's row and whose x lies in this tile's column.
##
## Entry point: TsProps.scatter_props_in_tile(terrain, tx, ty, nodes, climate, trails)
## -> Array of {kind, variant, biome, x, y, screen_y} sorted by
## (screen_y, x, kind, variant). Mirror of props.rs::scatter_props_in_tile.

const PROP_CELL := 24
const GRASS_CELL := 32
const GRASS_SALT := 0x4752415353310007
const GRASS_DENSITY: Array[float] = [0.17, 0.09, 0.09, 0.035, 0.11, 0.14, 0.04, 0.15, 0.07]
const PROP_MAX_SLOPE := 0.55
const HALO_PX := 192.0

# Per-layer dominance reaches.
const REACH_GIANT := 152.0
const REACH_TALL := 120.0
const REACH_MEDIUM := 94.0
const REACH_SMALL := 72.0
const REACH_SAPLING := 72.0
const REACH_ARCH := 108.0
const REACH_OUTCROP := 88.0
const REACH_ERRATIC := 96.0
const REACH_TALUS := 88.0
const REACH_BANK := 72.0
const REACH_BEACH := 68.0

# Rock scatter variant classes.
const ROCK_HALF_WIDTH: Array[float] = [15.0, 11.0, 22.0, 17.0, 12.0, 25.0, 36.0, 17.0, 12.0, 23.0, 17.0, 12.0, 36.0, 25.0, 18.0, 12.0, 25.0, 24.0, 58.0, 27.0]
const ROCK_PEBBLE_VARIANTS: Array[int] = [1, 4, 8, 11, 15]
const ROCK_SMALL_VARIANTS: Array[int] = [0, 3, 7, 10, 14]
const BEACH_ROCK_CHANCE := 0.25
const GROVE_MOD_MAX := 1.72
const BUSH_BOOST_MAX := 1.85 * 1.85

const TRAIL_KEEPOUT := 13.0
const TRAIL_EXACT_BAND := 24.0
const TRANSITION_LO := 0.01
const TRANSITION_HI := 0.99
const CLIFF_MAX_W := 8.0
const GROVE_SALT := 0x47524F5645530001
const ROOT_HEIGHT_RANGE := 3.5
const CLIFF_DROP_LIMIT := 10.0
const WATERFALL_PROBE_FRAC := 0.5
const TREE_JITTER := 0.30
const SMALL_JITTER := 0.45
const BUCKET_PX := 80.0

# Independent salts per layer.
const SALT_GIANT := 0x4749414E54000001
const SALT_TALL := 0x54414C4C00000002
const SALT_MEDIUM := 0x4D454449554D0003
const SALT_SMALL := 0x534D414C4C000004
const SALT_SAPLING := 0x5341504C494E0005
const SALT_OUTCROP := 0x4F555443524F0006
const SALT_ARCH := 0x4152434800000007
const SALT_TALUS := 0x54414C5553000008
const SALT_ERRATIC := 0x4552524154490009
const SALT_BANK := 0x42414E4B0000000A
const SALT_BEACH := 0x424541434800000B
const SALT_BUSH := 0x425553480000000C
const SALT_FLOWER := 0x464C4F574552000D
const SALT_GLOWCAP := 0x474C4F574341000E
const SALT_REEDS := 0x524545445300000F
const SALT_FLOWER_DRIFT := 0x464C4F5744520010
const SALT_FLOWER_CELL := 0x464C4F5743450011
const SALT_TREE_SIZE := 0x5452454553490012
const SALT_FAN := 0x54414C5553460013

# Layer rates (per candidate cell).
const FLOWER_P0 := 0.22
const GLOWCAP_P0 := 0.16
const REEDS_P0 := 0.06
const BUSH_P0 := 0.24
const OUTCROP_P0 := 0.22
const OUTCROP_CELL := 128.0
const ARCH_P0 := 0.04
const ARCH_CELL := 160.0
const ERRATIC_P0 := 0.05
const ERRATIC_CELL := 320.0
const ERRATIC_SLOPE_MAX := 0.30
const TALUS_P0 := 0.50
const TALUS_CELL := 16.0
const BANK_P0 := 0.35
const BANK_CELL := 20.0
const BUSH_CELL := 28.0
const SMALL_FLORA_CELL := 20.0

const TREE_KINDS: Array[int] = [0, 1, 2, 3, 4, 5, 6]
const LIVING_TREE_KINDS: Array[int] = [0, 1, 2, 3, 4, 5]
const KRUMHOLZ_KINDS: Array[int] = [3, 6]
const DEAD_WOOD_KINDS: Array[int] = [6]
const OUTCROP_VARIANTS: Array[int] = [6, 12, 6, 12, 16, 2, 5, 9, 13, 17, 19, 6]
const ERRATIC_VARIANTS: Array[int] = [2, 5, 9, 13, 17, 19, 2, 13]
const TALUS_TOE_VARIANTS: Array[int] = [2, 5, 9, 13, 17, 19, 2, 5, 9, 13, 17, 19, 6, 12, 16, 2]
const TALUS_MID_VARIANTS: Array[int] = [2, 5, 9, 13, 17, 19, 0, 3, 7, 10, 14, 0, 3, 7, 10, 14]
const TALUS_OUTER_VARIANTS: Array[int] = [1, 4, 8, 11, 15, 1, 4, 8, 11, 15, 1, 4, 8, 11, 15, 0, 3, 7, 10, 14]

# Tree classes, indexed by class tag: 0 Sapling, 1 Small, 2 Medium, 3 Tall, 4 Giant.
const TC_SAPLING := 0
const TC_SMALL := 1
const TC_MEDIUM := 2
const TC_TALL := 3
const TC_GIANT := 4
const TC_ORDER: Array[int] = [TC_GIANT, TC_TALL, TC_MEDIUM, TC_SMALL, TC_SAPLING]
const TC_CELL: Array[float] = [36.0, 48.0, 72.0, 96.0, 160.0]
const TC_P0: Array[float] = [0.06, 0.30, 0.34, 0.34, 0.28]
const TC_SLOPE_MAX: Array[float] = [0.55, 0.52, 0.45, 0.38, 0.30]
const TC_CANOPY_F: Array[float] = [0.42, 0.50, 0.55, 0.58, 0.62]
const TC_CLIFF_C: Array[float] = [0.05, 0.20, 0.35, 0.50, 0.55]
const TC_DIM_W: Array[float] = [72.0, 110.0, 142.0, 172.0, 204.0]
const TC_DIM_H: Array[float] = [71.0, 110.0, 142.0, 172.0, 204.0]
const TC_SALT: Array[int] = [SALT_SAPLING, SALT_SMALL, SALT_MEDIUM, SALT_TALL, SALT_GIANT]
const TC_REACH: Array[float] = [REACH_SAPLING, REACH_SMALL, REACH_MEDIUM, REACH_TALL, REACH_GIANT]

# Prop-kind indices.
const K_OAK := 0
const K_CACTUS := 7
const K_ROCK := 8
const K_BUSH := 9
const K_FLOWER := 10
const K_GRASS := 11
const K_REEDS := 12
const K_GLOWCAP := 13

# Precomputed biome prop tables (built once from TsBiome.biome_defs()).
static var KIND_SHARE: PackedFloat32Array = PackedFloat32Array()  # 9*14: share(kind | biome)
static var KIND_HAS: PackedByteArray = PackedByteArray()  # 9*14
static var MAX_SHARE: PackedFloat32Array = PackedFloat32Array()  # 14: max single-kind share
static var MAX_SHARE_TREES := 0.0
static var PROP_CHANCE: PackedFloat32Array = PackedFloat32Array()  # 9
static var MAX_PROP_CHANCE := 0.0
static var VARIANT_COUNT: PackedInt32Array = PackedInt32Array([12, 12, 12, 12, 12, 12, 12, 8, 20, 6, 4, 6, 3, 4])
static var _tables_ready := false


static func _static_init() -> void:
	_ensure_tables()


static func _ensure_tables() -> void:
	if _tables_ready:
		return
	_tables_ready = true
	var defs: Array = TsBiome.biome_defs()
	KIND_SHARE = PackedFloat32Array()
	KIND_SHARE.resize(9 * 14)
	KIND_HAS = PackedByteArray()
	KIND_HAS.resize(9 * 14)
	MAX_SHARE = PackedFloat32Array()
	MAX_SHARE.resize(14)
	PROP_CHANCE = PackedFloat32Array()
	PROP_CHANCE.resize(9)
	MAX_PROP_CHANCE = 0.0
	for b: int in 9:
		var def: Dictionary = defs[b]
		PROP_CHANCE[b] = float(def["prop_chance"])
		MAX_PROP_CHANCE = maxf(MAX_PROP_CHANCE, PROP_CHANCE[b])
		var props: Array = def["props"]
		var total: int = 0
		var own := PackedInt32Array()
		own.resize(14)
		for q: Variant in props:
			var kind: int = q.x
			var weight: int = q.y
			total += weight
			own[kind] += weight
		for k: int in 14:
			if total > 0 and own[k] > 0:
				var sh: float = float(own[k]) / float(total)
				KIND_SHARE[b * 14 + k] = sh
				KIND_HAS[b * 14 + k] = 1
				if sh > MAX_SHARE[k]:
					MAX_SHARE[k] = sh
		if total > 0:
			var tree_own: int = 0
			for k: int in TREE_KINDS:
				tree_own += own[k]
			MAX_SHARE_TREES = maxf(MAX_SHARE_TREES, float(tree_own) / float(total))


# ============================================================================
# Deterministic helpers
# ============================================================================

## Uniform [0, 1) from 16 bits of a hash word at `shift`.
static func h01(h: int, shift: int) -> float:
	return float((h >> shift) & 0xFFFF) * (1.0 / 65536.0)


## Floor division (Rust `div_euclid` for a positive divisor).
static func fdiv(a: int, b: int) -> int:
	var q: int = a / b
	if a % b != 0 and ((a < 0) != (b < 0)):
		q -= 1
	return q


static func rock_variant_is_pebble(variant: int) -> bool:
	var v: int = variant % 20
	return v == 1 or v == 4 or v == 8 or v == 11 or v == 15


static func rock_variant_half_width(variant: int) -> float:
	return ROCK_HALF_WIDTH[variant % 20]


## Soft mixture probability of one species kind: sum_b weights[b] * share(kind | b).
static func kind_share(weights: PackedFloat32Array, kind: int) -> float:
	var p: float = 0.0
	for b: int in 9:
		var sh: float = KIND_SHARE[b * 14 + kind]
		if sh > 0.0:
			p += weights[b] * sh
	return p


## Two largest biome weights (w1, w2), w1 >= w2.
static func top_two(weights: PackedFloat32Array) -> Vector2:
	var w1: float = 0.0
	var w2: float = 0.0
	for i: int in 9:
		var w: float = weights[i]
		if w > w1:
			w2 = w1
			w1 = w
		elif w > w2:
			w2 = w
	return Vector2(w1, w2)


## Biome with the largest weight (stable first-max tie break).
static func dominant_biome(weights: PackedFloat32Array) -> int:
	var best: int = 0
	for i: int in range(1, 9):
		if weights[i] > weights[best]:
			best = i
	return best


## Biome with the largest weight among those whose prop table contains `kind`, falling
## back to the dominant biome.
static func best_biome_for(weights: PackedFloat32Array, kind: int) -> int:
	var best: int = 0
	var best_w: float = -1.0
	for i: int in 9:
		if KIND_HAS[i * 14 + kind] != 0 and weights[i] > best_w:
			best_w = weights[i]
			best = i
	if best_w >= 0.0:
		return best
	return dominant_biome(weights)


## Species mixture for the allowed kinds: returns PackedFloat32Array(15): weights[0..13]
## and total at index 14.
static func _kind_mix(weights: PackedFloat32Array, kinds: Array[int]) -> PackedFloat32Array:
	var mix := PackedFloat32Array()
	mix.resize(15)
	var total: float = 0.0
	for k: int in kinds:
		var share: float = kind_share(weights, k)
		if share > 0.0:
			mix[k] = share
			total += share
	mix[14] = total
	return mix


## Deterministic weighted pick at threshold u in [0, 1); -1 when the mix is empty.
static func _mix_pick(mix: PackedFloat32Array, u: float) -> int:
	var total: float = mix[14]
	if total <= 0.0:
		return -1
	var r: float = clampf(u, 0.0, 0.999999) * total
	var last: int = -1
	for k: int in 14:
		var w: float = mix[k]
		if w <= 0.0:
			continue
		last = k
		if r < w:
			return k
		r -= w
	return last


## Macro grove / clearing mask in [0, 1] at world (x, y).
static func grove_mask(seed: int, x: float, y: float, s: TsSample) -> float:
	var raw: float = TsNoise.fbm(seed ^ GROVE_SALT, x * 0.0055, y * 0.0068, 3, 0.55)
	var grove: float = TsNoise.smoothstep((raw + 0.25 * s.cluster + 0.08) / 0.42)
	var bank_open: float = 1.0 - TsNoise.smoothstep((s.river - 1.32) / 0.33)
	grove *= 1.0 - 0.35 * bank_open
	return grove


## Distance (px) beyond the low side of the nearest narrow cliff transition, or -1.0.
static func cliff_toe(s: TsSample) -> float:
	var w: float = TsTerrain.tier_width(s)
	if w > CLIFF_MAX_W:
		return -1.0
	var best: float = -1.0
	for k: int in 8:
		var toe: float = -s.d[k] - 0.5 * w
		if toe > 0.0 and (best < 0.0 or toe < best):
			best = toe
	return best


## Noise-modulated talus fan apron scale 0..=1.
static func talus_fan(seed: int, x: float, y: float) -> float:
	var v: float = TsNoise.fbm(seed ^ SALT_FAN, x * 0.0115, y * 0.0125, 2, 0.5)
	return clampf(0.5 + 0.5 * v, 0.0, 1.0)


## Fall-sort grade d_toe / W_fan (W_fan = 14 + 30*fan) for a cliff-foot sample, or -1.0.
static func fan_grade(seed: int, s: TsSample, x: float, y: float) -> float:
	var toe: float = cliff_toe(s)
	if toe < 0.0:
		return -1.0
	var w_fan: float = 14.0 + 30.0 * talus_fan(seed, x, y)
	return toe / w_fan


## Contour-parallel strata stripe weight 0..=1.
static func contour_stripe(s: TsSample) -> float:
	var dmin: float = INF
	for k: int in 8:
		var a: float = absf(s.d[k])
		if a < dmin:
			dmin = a
	var q: float = dmin / 24.0
	var f: float = q - floorf(q)
	var band: float = 1.0 - absf(2.0 * f - 1.0)
	return TsNoise.smoothstep((band - 0.35) / 0.45)


## Wildflower drift field in [0, 1] at ~180 px wavelength.
static func flower_drift(seed: int, x: float, y: float) -> float:
	var v: float = TsNoise.fbm(seed ^ SALT_FLOWER_DRIFT, x / 180.0, y / 180.0, 2, 0.5)
	return clampf(0.5 + 0.5 * v, 0.0, 1.0)


static func _cmp_emitted(a: Placed, b: Placed) -> bool:
	if a.screen_y < b.screen_y:
		return true
	if a.screen_y > b.screen_y:
		return false
	if a.x < b.x:
		return true
	if a.x > b.x:
		return false
	if a.kind != b.kind:
		return a.kind < b.kind
	return a.variant < b.variant


# ============================================================================
# Inner data structures
# ============================================================================

## A world-space rect (x0..x1, y0..y1).
class Rect extends RefCounted:
	var x0: float
	var x1: float
	var y0: float
	var y1: float

	func _init(px0: float, px1: float, py0: float, py1: float) -> void:
		x0 = px0
		x1 = px1
		y0 = py0
		y1 = py1

	func expanded(r: float) -> Rect:
		return Rect.new(x0 - r, x1 + r, y0 - r, y1 + r)

	func contains(x: float, y: float) -> bool:
		return x >= x0 and x < x1 and y >= y0 and y < y1


## One accepted (or gate-passing) prop disc stored for dominance testing/emission.
class Placed extends RefCounted:
	var kind: int
	var variant: int
	var biome: int
	var x: float
	var y: float
	var screen_y: float
	var has_class: bool
	var cls: int
	var r_trunk: float
	var r_root: float
	var r_tree: float
	var rc: float
	var half_w: float

	static func make(kind_: int, variant_: int, biome_: int, x_: float, y_: float, screen_y_: float) -> Placed:
		var p := Placed.new()
		p.kind = kind_
		p.variant = variant_
		p.biome = biome_
		p.x = x_
		p.y = y_
		p.screen_y = screen_y_
		p.has_class = false
		p.cls = -1
		p.r_trunk = 0.0
		p.r_root = 0.0
		p.r_tree = 0.0
		p.rc = 0.0
		p.half_w = 0.0
		return p

	static func make_tree(kind_: int, variant_: int, biome_: int, x_: float, y_: float, z_: float, cls_: int, r_trunk_: float, r_root_: float, r_tree_: float, rc_: float) -> Placed:
		var p := Placed.make(kind_, variant_, biome_, x_, y_, y_ - z_)
		p.has_class = true
		p.cls = cls_
		p.r_trunk = r_trunk_
		p.r_root = r_root_
		p.r_tree = r_tree_
		p.rc = rc_
		return p


## Uniform lookup grid over accepted discs (bucket index lists in insertion order).
class BucketGrid extends RefCounted:
	var bx0: int
	var by0: int
	var nx: int
	var ny: int
	var cells: Array = []

	func _init(x0: float, y0: float, x1: float, y1: float) -> void:
		bx0 = floori(x0 / TsProps.BUCKET_PX) - 1
		by0 = floori(y0 / TsProps.BUCKET_PX) - 1
		var bx1: int = ceili(x1 / TsProps.BUCKET_PX) + 1
		var by1: int = ceili(y1 / TsProps.BUCKET_PX) + 1
		nx = maxi(bx1 - bx0 + 1, 1)
		ny = maxi(by1 - by0 + 1, 1)
		cells = []
		cells.resize(nx * ny)
		for i: int in nx * ny:
			cells[i] = PackedInt32Array()

	func insert(x: float, y: float, idx: int) -> void:
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var lx: int = bx - bx0
		var ly: int = by - by0
		if lx >= 0 and ly >= 0 and lx < nx and ly < ny:
			var arr: PackedInt32Array = cells[ly * nx + lx]
			arr.append(idx)
			cells[ly * nx + lx] = arr

	func get_cell(bx: int, by: int) -> Variant:
		var lx: int = bx - bx0
		var ly: int = by - by0
		if lx < 0 or ly < 0 or lx >= nx or ly >= ny:
			return null
		return cells[ly * nx + lx]


## Field sampler: uses the caller's prebuilt node grid inside the tile's canonical rect
## and falls back to exact terrain queries for halo points outside it.
class Sampler extends RefCounted:
	var terrain
	var nodes
	var nx0: float
	var nx1: float
	var ny0: float
	var ny1: float

	func _init(terrain_, nodes_, nx0_: float, nx1_: float, ny0_: float, ny1_: float) -> void:
		terrain = terrain_
		nodes = nodes_
		nx0 = nx0_
		nx1 = nx1_
		ny0 = ny0_
		ny1 = ny1_

	func sample(x: float, y: float) -> TsSample:
		if x >= nx0 and x < nx1 and y >= ny0 and y < ny1:
			return nodes.sample_xy(x, y)
		return terrain.sample_at(x, y)


# ============================================================================
# The layered scatter worker for one tile
# ============================================================================

class Scatter extends RefCounted:
	var terrain
	var sampler: Sampler
	var tracks
	var placed: Array = []
	var buckets: BucketGrid
	var roots_x: PackedFloat32Array = PackedFloat32Array()
	var roots_y: PackedFloat32Array = PackedFloat32Array()
	var roots_r: PackedFloat32Array = PackedFloat32Array()
	var root_buckets: BucketGrid
	var emit: Rect
	var ty: int
	var seeds_props: int

	func _init(terrain_, tx: int, ty_: int, nodes, _climate, _trails) -> void:
		terrain = terrain_
		ty = ty_
		seeds_props = int(terrain.seeds.props)
		var x0: float = float(tx * TsPaint.TILE_PX)
		var x1: float = x0 + float(TsPaint.TILE_PX)
		var y0: float = float(ty * TsPaint.TILE_PX)
		var y_max: float = y0 + float(TsPaint.TILE_PX) + TsPaint.MAX_Z
		var z_max: float = 0.0
		var yy: float = y0
		while yy <= y_max:
			var xx: float = x0
			while xx <= x1:
				var z: float = nodes.height_at(xx, yy)
				if z > z_max:
					z_max = z
				xx += float(TsTerrain.LATTICE)
			yy += float(TsTerrain.LATTICE)
		var y1: float = minf(y0 + float(TsPaint.TILE_PX) + z_max + 8.0, y0 + float(TsPaint.TILE_PX) + TsPaint.MAX_Z + 2.0)
		emit = Rect.new(x0, x1, y0, y1)
		var query: Rect = emit.expanded(TsProps.HALO_PX)
		sampler = Sampler.new(terrain, nodes, x0, x1, y0 - 2.0, y0 + float(TsPaint.TILE_PX) + TsPaint.MAX_Z + 4.0)
		tracks = TsTerrain.TrailIndex.build(terrain, query.x0, query.y0, query.x1, query.y1)
		buckets = BucketGrid.new(query.x0, query.y0, query.x1, query.y1)
		root_buckets = BucketGrid.new(query.x0, query.y0, query.x1, query.y1)

	# --- bucket scans -------------------------------------------------------------------

	func tree_root_conflict(x: float, y: float, r_root: float) -> bool:
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(64.0 / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = root_buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var need: float = roots_r[idx] + r_root + 4.0
						var ddx: float = roots_x[idx] - x
						var ddy: float = roots_y[idx] - y
						if ddx * ddx + ddy * ddy < need * need:
							return true
		return false

	func tree_canopy_conflict(x: float, y: float, r_root: float, r_tree: float) -> bool:
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(160.0 / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var p: Placed = placed[idx]
						if not p.has_class:
							continue
						var need: float = maxf(p.r_root + r_root + 4.0, p.r_tree + r_tree)
						var ddx: float = p.x - x
						var ddy: float = p.y - y
						if ddx * ddx + ddy * ddy < need * need:
							return true
		return false

	func tree_bush_conflict(x: float, y: float) -> bool:
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(40.0 / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var p: Placed = placed[idx]
						if not p.has_class:
							continue
						var need: float = p.r_root + 8.0
						var ddx: float = p.x - x
						var ddy: float = p.y - y
						if ddx * ddx + ddy * ddy < need * need:
							return true
		return false

	func tree_trunk_conflict(x: float, y: float) -> bool:
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(16.0 / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var p: Placed = placed[idx]
						if not p.has_class:
							continue
						var need: float = p.r_trunk + 2.0
						var ddx: float = p.x - x
						var ddy: float = p.y - y
						if ddx * ddx + ddy * ddy < need * need:
							return true
		return false

	func cactus_conflict(x: float, y: float) -> bool:
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(16.0 / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var p: Placed = placed[idx]
						if p.kind != TsProps.K_CACTUS:
							continue
						var ddx: float = p.x - x
						var ddy: float = p.y - y
						if ddx * ddx + ddy * ddy < 144.0:
							return true
		return false

	func rock_conflict(x: float, y: float, half_w: float) -> bool:
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(120.0 / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var p: Placed = placed[idx]
						var ddx: float = p.x - x
						var ddy: float = p.y - y
						var d2: float = ddx * ddx + ddy * ddy
						if p.kind == TsProps.K_ROCK:
							var need: float = (p.half_w + half_w) * 0.92
							if d2 < need * need:
								return true
						elif p.has_class:
							var need2: float = p.r_root + half_w + 2.0
							if half_w >= 25.0 and (p.cls == TsProps.TC_TALL or p.cls == TsProps.TC_GIANT):
								need2 = maxf(need2, 0.65 * p.r_tree + half_w)
							if d2 < need2 * need2:
								return true
		return false

	func near_deadwood_or_rock(x: float, y: float, radius: float) -> bool:
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(radius / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var p: Placed = placed[idx]
						if p.kind == TsProps.K_ROCK:
							return true
						if p.kind == 6 and p.has_class:
							return true
		return false

	func erratic_crowded(x: float, y: float, hw: float) -> bool:
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(160.0 / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var p: Placed = placed[idx]
						var ddx: float = p.x - x
						var ddy: float = p.y - y
						var d2: float = ddx * ddx + ddy * ddy
						if p.kind == TsProps.K_ROCK:
							var need: float = (hw + p.half_w) * 1.6 + 8.0
							if d2 < need * need:
								return true
						elif p.has_class:
							var need2: float = p.r_root + hw + 18.0
							if d2 < need2 * need2:
								return true
		return false

	## Sum of canopy occlusion at (x, y) from accepted trees (0 open .. 1 deep shade).
	func shade_at(x: float, y: float) -> float:
		var sum: float = 0.0
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(80.0 / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var p: Placed = placed[idx]
						if not p.has_class:
							continue
						var rr: float = p.r_tree
						if rr <= 0.0:
							continue
						var ddx: float = p.x - x
						var ddy: float = p.y - y
						var d: float = sqrt(ddx * ddx + ddy * ddy)
						var t: float = (d - 0.30 * rr) / (0.70 * rr)
						sum += 1.0 - TsNoise.smoothstep(t)
		return clampf(sum, 0.0, 1.0)

	## Thomas-process sapling kernel around accepted living trees; returns [sum, parent_kind].
	## parent_kind is -1 when no parent contributed.
	func sapling_kernel(x: float, y: float) -> Vector2:
		var sum: float = 0.0
		var best: float = 0.0
		var parent: int = -1
		var bx: int = floori(x / TsProps.BUCKET_PX)
		var by: int = floori(y / TsProps.BUCKET_PX)
		var r: int = clampi(ceili(160.0 / TsProps.BUCKET_PX), 0, 2)
		for dy: int in range(-r, r + 1):
			for dx: int in range(-r, r + 1):
				var cell: Variant = buckets.get_cell(bx + dx, by + dy)
				if cell != null:
					for idx: int in cell:
						var p: Placed = placed[idx]
						if not p.has_class:
							continue
						if p.cls == TsProps.TC_SAPLING or p.kind == 6:
							continue
						var mu: float = p.r_root + 0.45 * (p.rc - p.r_root)
						var sigma: float = clampf(0.15 * p.rc, 8.0, 22.0)
						var ddx: float = p.x - x
						var ddy: float = p.y - y
						var d: float = sqrt(ddx * ddx + ddy * ddy)
						var q: float = (d - mu) / sigma
						var g: float = exp(-0.5 * q * q)
						sum += g
						if g > best:
							best = g
							parent = p.kind
		return Vector2(clampf(sum, 0.0, 1.0), float(parent))

	# --- placement / probes -------------------------------------------------------------

	func place(p: Placed) -> void:
		var idx: int = placed.size()
		buckets.insert(p.x, p.y, idx)
		placed.append(p)

	func place_rock(x: float, y: float, variant: int, biome: int, z: float) -> void:
		var p: Placed = Placed.make(TsProps.K_ROCK, variant, biome, x, y, y - z)
		p.half_w = TsProps.rock_variant_half_width(variant)
		place(p)

	func push_root(x: float, y: float, r_root: float) -> void:
		var idx: int = roots_x.size()
		root_buckets.insert(x, y, idx)
		roots_x.append(x)
		roots_y.append(y)
		roots_r.append(r_root)

	func trail_blocked(s: TsSample, x: float, y: float, need: float) -> bool:
		if s.trail < need:
			return true
		var guard: float
		if need <= TsProps.TRAIL_KEEPOUT:
			guard = TsProps.TRAIL_EXACT_BAND
		else:
			guard = need + 6.0
		return s.trail < guard and tracks.dist(x, y) < need

	## Generic centre check for soft low groundcover / shallow-rooted flora.
	## Returns [sample, z] or null.
	func soft_site_ok(x: float, y: float) -> Variant:
		var s: TsSample = sampler.sample(x, y)
		if s.coast > -0.045 or s.river < 1.32:
			return null
		if TsTerrain.in_transition(s, TsProps.TRANSITION_LO, TsProps.TRANSITION_HI):
			return null
		if TsTerrain.slope_mag_of(s) > TsProps.PROP_MAX_SLOPE:
			return null
		if trail_blocked(s, x, y, TsProps.TRAIL_KEEPOUT):
			return null
		return [s, TsTerrain.height_of(s)]

	## Center + climate + canopy-shade height limits for understory flora. Dictionary or null.
	func plant_site(x: float, y: float) -> Variant:
		var so: Variant = soft_site_ok(x, y)
		if so == null:
			return null
		var s: TsSample = so[0]
		var cm: Vector2 = terrain.climate_point(x, y)
		var weights: PackedFloat32Array = TsBiome.biome_weights_coupled(cm.x, cm.y, s.elev, 0.35, s.water_table)
		var cold: float = weights[3] + weights[2] + weights[8]
		var sun: float = clampf(0.5 + 0.9 * s.hshade, 0.0, 1.0)
		var s_line: float = clampf(0.84 + 0.08 * (sun - 0.5) - 0.05 * cold, 0.80, 0.90)
		return {"s": s, "z": float(so[1]), "weights": weights, "sun": sun, "moisture": cm.y, "s_line": s_line}

	func dominant_biome_at(x: float, y: float, elev: float, water_table: float) -> int:
		var cm: Vector2 = terrain.climate_point(x, y)
		return TsProps.dominant_biome(TsBiome.biome_weights_coupled(cm.x, cm.y, elev, 0.35, water_table))

	## Strict rock footprint test used by every rock layer except dry-bank cobbles.
	func rock_footprint_ok(x: float, y: float, variant: int) -> bool:
		var half: float = TsProps.rock_variant_half_width(variant)
		var pebble: bool = TsProps.rock_variant_is_pebble(variant)
		for frac: float in [-1.0, -0.5, 0.0, 0.5, 1.0]:
			var sx: float = x + half * frac
			var s: TsSample = sampler.sample(sx, y)
			if s.coast > -0.045 or s.river < 1.32:
				return false
			if not pebble and s.coast > -0.078:
				return false
			if trail_blocked(s, sx, y, TsProps.TRAIL_KEEPOUT):
				return false
			if TsTerrain.slope_mag_of(s) > TsProps.PROP_MAX_SLOPE or TsTerrain.in_transition(s, TsProps.TRANSITION_LO, TsProps.TRANSITION_HI):
				return false
		return true

	## Dry river-bank footprint: pebbles/cobbles may hug the waterline.
	func bank_footprint_ok(x: float, y: float, variant: int) -> bool:
		var half: float = TsProps.rock_variant_half_width(variant)
		var pebble: bool = TsProps.rock_variant_is_pebble(variant)
		for frac: float in [-1.0, -0.5, 0.0, 0.5, 1.0]:
			var sx: float = x + half * frac
			var s: TsSample = sampler.sample(sx, y)
			if s.coast > -0.045:
				return false
			if pebble:
				if s.river < 0.99:
					return false
			elif s.coast > -0.078 or s.river < 1.32:
				return false
			if trail_blocked(s, sx, y, TsProps.TRAIL_KEEPOUT):
				return false
			if TsTerrain.slope_mag_of(s) > TsProps.PROP_MAX_SLOPE or TsTerrain.in_transition(s, TsProps.TRANSITION_LO, TsProps.TRANSITION_HI):
				return false
		return true

	func root_point_ok(s: TsSample, x: float, y: float, slope_max: float) -> bool:
		if s.coast > -0.045 or s.river < 1.32:
			return false
		if TsTerrain.in_transition(s, TsProps.TRANSITION_LO, TsProps.TRANSITION_HI) and TsTerrain.tier_width(s) <= TsProps.CLIFF_MAX_W:
			return false
		if trail_blocked(s, x, y, TsProps.TRAIL_KEEPOUT):
			return false
		if TsTerrain.slope_mag_of(s) > slope_max:
			return false
		return true

	## Full root-disc + cliff-lip + canopy clearance test for a tree candidate.
	func tree_site_ok(center: TsSample, x: float, y: float, cls: int, r_root: float, rc: float, r_tree: float, h: float) -> bool:
		var slope_max: float = TsProps.TC_SLOPE_MAX[cls]
		if not root_point_ok(center, x, y, slope_max):
			return false
		var zmin: float = TsTerrain.height_of(center)
		var zmax: float = zmin
		var r_ring: float = r_root + 1.5
		for i: int in 8:
			var a: float = float(i) * (PI / 4.0)
			var px: float = x + r_ring * cos(a)
			var py: float = y + r_ring * sin(a)
			var s: TsSample = sampler.sample(px, py)
			if not root_point_ok(s, px, py, slope_max):
				return false
			var z: float = TsTerrain.height_of(s)
			zmin = minf(zmin, z)
			zmax = maxf(zmax, z)
			if zmax - zmin > TsProps.ROOT_HEIGHT_RANGE:
				return false
		# Extra cliff-lip clearance ring.
		var c_radius: float = r_root + 3.0 + TsProps.TC_CLIFF_C[cls] * rc
		var zc: float = TsTerrain.height_of(center)
		for i: int in 8:
			var a2: float = float(i) * (PI / 4.0)
			var px2: float = x + c_radius * cos(a2)
			var py2: float = y + c_radius * sin(a2)
			var s2: TsSample = sampler.sample(px2, py2)
			if TsTerrain.in_transition(s2, TsProps.TRANSITION_LO, TsProps.TRANSITION_HI) and TsTerrain.tier_width(s2) <= TsProps.CLIFF_MAX_W:
				return false
			if zc - TsTerrain.height_of(s2) > TsProps.CLIFF_DROP_LIMIT:
				return false
		# Canopy-ellipse clearance for medium and larger trees.
		if cls == TsProps.TC_MEDIUM or cls == TsProps.TC_TALL or cls == TsProps.TC_GIANT:
			var need: float = 13.0 + r_root + 0.25 * rc
			if center.trail < need:
				return false
			if center.trail < need + 6.0 and tracks.dist(x, y) < need:
				return false
			if center.ramp > 0.35:
				return false
			var r_probe: float = TsProps.WATERFALL_PROBE_FRAC * (rc + 0.25 * h)
			for i: int in 8:
				var a3: float = float(i) * (PI / 4.0)
				var px3: float = x + r_probe * cos(a3)
				var py3: float = y + r_probe * sin(a3)
				var s3: TsSample = sampler.sample(px3, py3)
				if s3.river < 1.25 and TsTerrain.tier_width(s3) <= TsProps.CLIFF_MAX_W:
					var w: float = TsTerrain.tier_width(s3)
					var near_contour: bool = false
					for k: int in 8:
						if absf(s3.d[k]) - 0.5 * w <= 6.0:
							near_contour = true
							break
					if near_contour:
						return false
		return true

	# --- layers -------------------------------------------------------------------------

	func run() -> void:
		for cls: int in TsProps.TC_ORDER:
			run_tree_layer(cls)
		run_arch_layer()
		run_outcrop_layer()
		run_erratic_layer()
		run_talus_layer()
		run_bank_layer()
		run_beach_layer()
		run_bush_layer()
		run_flower_layer()
		run_glowcap_layer()
		run_reeds_layer()
		run_grass_layer()

	func finish() -> Array:
		var emitted: Array = []
		for p: Placed in placed:
			if p.x >= emit.x0 and p.x < emit.x1 and TsProps.fdiv(roundi(p.screen_y), TsPaint.TILE_PX) == ty:
				emitted.append(p)
		emitted.sort_custom(TsProps._cmp_emitted)
		var props: Array = []
		for p: Placed in emitted:
			props.append({"kind": p.kind, "variant": p.variant, "biome": p.biome, "x": p.x, "y": p.y, "screen_y": p.screen_y})
		return props

	static func cell_bounds(rect: Rect, cell: float, jitter: float) -> PackedInt32Array:
		return PackedInt32Array([
			floori(rect.x0 / cell - 0.5 - jitter) - 1,
			ceili(rect.x1 / cell - 0.5 + jitter) + 1,
			floori(rect.y0 / cell - 0.5 - jitter) - 1,
			ceili(rect.y1 / cell - 0.5 + jitter) + 1,
		])

	func run_tree_layer(cls: int) -> void:
		var cell: float = TsProps.TC_CELL[cls]
		var rect: Rect = emit.expanded(TsProps.TC_REACH[cls])
		var p_max: float = (TsProps.TC_P0[cls] + (0.32 if cls == TsProps.TC_SAPLING else 0.0)) * TsProps.MAX_SHARE_TREES * TsProps.GROVE_MOD_MAX
		var cb: PackedInt32Array = cell_bounds(rect, cell, TsProps.TREE_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				eval_tree_cell(cls, cx, cy, rect, p_max)

	func eval_tree_cell(cls: int, cx: int, cy: int, rect: Rect, p_max: float) -> void:
		var cell: float = TsProps.TC_CELL[cls]
		var p0: float = TsProps.TC_P0[cls]
		var seed: int = seeds_props ^ TsProps.TC_SALT[cls]
		var h: int = TsHash.hash2(seed, cx, cy)
		var roll: float = TsProps.h01(h, 32)
		if roll >= p_max:
			return
		var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.TREE_JITTER) * cell
		var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.TREE_JITTER) * cell
		if not rect.contains(x, y):
			return
		var center: TsSample = sampler.sample(x, y)
		if center.coast > -0.045 or center.river < 1.32:
			return
		var slope_c: float = TsTerrain.slope_mag_of(center)
		if slope_c > TsProps.TC_SLOPE_MAX[cls]:
			return
		if trail_blocked(center, x, y, TsProps.TRAIL_KEEPOUT):
			return
		var elev: float = center.elev
		var cm: Vector2 = terrain.climate_point(x, y)
		var weights: PackedFloat32Array = TsBiome.biome_weights_coupled(cm.x, cm.y, elev, 0.35, center.water_table)
		var cold: float = weights[3] + weights[2] + weights[8]
		var sun: float = clampf(0.5 + 0.9 * center.hshade, 0.0, 1.0)
		var t_line: float = clampf(0.72 + 0.10 * (sun - 0.5) + 0.06 * (cm.y - 0.5) - 0.05 * cold, 0.62, 0.80)
		var s_line: float = clampf(0.84 + 0.08 * (sun - 0.5) - 0.05 * cold, 0.80, 0.90)
		var krummholz: bool = elev > t_line - 0.02
		var snowed: bool = elev > s_line
		var layer_mod: float
		var allow: Array[int]
		if krummholz:
			if cls != TsProps.TC_SMALL:
				return
			if snowed:
				layer_mod = 0.15
				allow = TsProps.DEAD_WOOD_KINDS
			else:
				layer_mod = 0.30
				allow = TsProps.KRUMHOLZ_KINDS
		else:
			if cls == TsProps.TC_GIANT:
				var v: float = TsNoise.smoothstep((t_line - 0.06 - elev) / 0.10)
				var lowland: float = 1.0 - TsNoise.smoothstep((elev - 0.30) / 0.28)
				var alluv: float = 0.65 + 0.35 * TsNoise.smoothstep((center.sediment - 0.20) / 0.35)
				var gentle: float = 1.0 - 0.45 * TsNoise.smoothstep((slope_c - 0.10) / 0.20)
				layer_mod = v * v * (0.25 + 0.75 * lowland) * alluv * gentle
			elif cls == TsProps.TC_TALL:
				var v2: float = TsNoise.smoothstep((t_line - 0.02 - elev) / 0.10)
				var lowland2: float = 1.0 - TsNoise.smoothstep((elev - 0.40) / 0.30)
				layer_mod = v2 * (0.55 + 0.45 * lowland2)
			elif cls == TsProps.TC_MEDIUM:
				layer_mod = TsNoise.smoothstep((t_line + 0.02 - elev) / 0.10)
			elif cls == TsProps.TC_SMALL:
				layer_mod = TsNoise.smoothstep((t_line + 0.08 - elev) / 0.10)
			else:
				layer_mod = TsNoise.smoothstep((t_line - 0.04 - elev) / 0.10)
			allow = TsProps.LIVING_TREE_KINDS if cls == TsProps.TC_SAPLING else TsProps.TREE_KINDS
		if layer_mod <= 0.0:
			return
		var grove: float = TsProps.grove_mask(seeds_props, x, y, center)
		var grove_mod: float = 0.42 + 1.30 * grove
		var mix: PackedFloat32Array = TsProps._kind_mix(weights, allow)
		if mix[14] <= 0.0:
			return
		var parent_kind: int = -1
		var p_layer: float = p0
		if cls == TsProps.TC_SAPLING:
			var kern: Vector2 = sapling_kernel(x, y)
			parent_kind = int(kern.y)
			p_layer = p0 + 0.32 * kern.x
		var p: float = p_layer * mix[14] * grove_mod * layer_mod
		if roll >= p:
			return
		var hb: int = TsHash.hash3(seed, cx, cy, 1)
		var su: float = TsProps.h01(hb, 0)
		var picked: int = -1
		if cls == TsProps.TC_SAPLING and parent_kind >= 0 and su < 0.65:
			if mix[parent_kind] > 0.0:
				picked = parent_kind
		var kind: int = picked if picked >= 0 else TsProps._mix_pick(mix, su)
		if kind < 0:
			return
		var biome: int = TsProps.best_biome_for(weights, kind)
		var variant: int = ((hb >> 16) & 0xFF) % maxi(TsProps.VARIANT_COUNT[kind], 1)
		var hs: int = TsHash.hash3(seeds_props ^ TsProps.SALT_TREE_SIZE, cx, cy, cls)
		var jw: float = 0.92 + 0.16 * TsProps.h01(hs, 0)
		var jh: float = 0.92 + 0.16 * TsProps.h01(hs, 16)
		var w: float = TsProps.TC_DIM_W[cls] * jw
		var hh: float = TsProps.TC_DIM_H[cls] * jh
		var r_trunk: float = clampf(0.035 * w + 2.0, 3.0, 12.0)
		var r_root: float = clampf(0.10 * w + 4.0, 8.0, 32.0)
		var rc: float = 0.5 * w
		var k_grove: float = 1.10 - 0.25 * grove
		var r_tree: float = TsProps.TC_CANOPY_F[cls] * rc * k_grove
		if not tree_site_ok(center, x, y, cls, r_root, rc, r_tree, hh):
			return
		var root_hit: bool = tree_root_conflict(x, y, r_root)
		push_root(x, y, r_root)
		if root_hit:
			return
		if tree_canopy_conflict(x, y, r_root, r_tree):
			return
		var z: float = TsTerrain.height_of(center)
		place(Placed.make_tree(kind, variant, biome, x, y, z, cls, r_trunk, r_root, r_tree, rc))

	func run_arch_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit.expanded(TsProps.REACH_ARCH)
		var salt: int = TsProps.SALT_ARCH
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.ARCH_CELL, TsProps.TREE_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= TsProps.ARCH_P0:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.ARCH_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.ARCH_CELL
				if not rect.contains(x, y):
					continue
				var s: TsSample = sampler.sample(x, y)
				var g: float = TsProps.fan_grade(seed, s, x, y)
				if g >= 0.0 and g > 0.35:
					continue
				var variant: int = 18
				if not rock_footprint_ok(x, y, variant):
					continue
				if rock_conflict(x, y, TsProps.rock_variant_half_width(variant)):
					continue
				var z: float = TsTerrain.height_of(s)
				place_rock(x, y, variant, dominant_biome_at(x, y, s.elev, s.water_table), z)

	func run_outcrop_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit.expanded(TsProps.REACH_OUTCROP)
		var salt: int = TsProps.SALT_OUTCROP
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.OUTCROP_CELL, TsProps.TREE_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= TsProps.OUTCROP_P0:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.OUTCROP_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.OUTCROP_CELL
				if not rect.contains(x, y):
					continue
				var s: TsSample = sampler.sample(x, y)
				var g: float = TsProps.fan_grade(seed, s, x, y)
				if g >= 0.0 and g <= 1.0:
					continue
				var ridge: float = TsNoise.smoothstep((s.elev - 0.42) / 0.10)
				var strata: float = TsProps.contour_stripe(s)
				var p: float = TsProps.OUTCROP_P0 * (1.0 - ridge * (1.0 - strata))
				if roll >= p:
					continue
				var hb: int = TsHash.hash3(seed ^ salt, cx, cy, 2)
				var variant: int = TsProps.OUTCROP_VARIANTS[((hb >> 8) & 0xFF) % TsProps.OUTCROP_VARIANTS.size()]
				if not rock_footprint_ok(x, y, variant):
					continue
				if rock_conflict(x, y, TsProps.rock_variant_half_width(variant)):
					continue
				var z: float = TsTerrain.height_of(s)
				place_rock(x, y, variant, dominant_biome_at(x, y, s.elev, s.water_table), z)

	func run_erratic_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit.expanded(TsProps.REACH_ERRATIC)
		var salt: int = TsProps.SALT_ERRATIC
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.ERRATIC_CELL, TsProps.TREE_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= TsProps.ERRATIC_P0:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.ERRATIC_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.ERRATIC_CELL
				if not rect.contains(x, y):
					continue
				var so: Variant = soft_site_ok(x, y)
				if so == null:
					continue
				var s: TsSample = so[0]
				if TsTerrain.slope_mag_of(s) > TsProps.ERRATIC_SLOPE_MAX:
					continue
				var g: float = TsProps.fan_grade(seed, s, x, y)
				if g >= 0.0 and g <= 1.0:
					continue
				var cm: Vector2 = terrain.climate_point(x, y)
				var weights: PackedFloat32Array = TsBiome.biome_weights_coupled(cm.x, cm.y, s.elev, 0.35, s.water_table)
				var cold: float = weights[3] + weights[2] + weights[8]
				if cold < 0.35:
					continue
				var hb: int = TsHash.hash3(seed ^ salt, cx, cy, 2)
				var variant: int = TsProps.ERRATIC_VARIANTS[((hb >> 8) & 0xFF) % TsProps.ERRATIC_VARIANTS.size()]
				var hw: float = TsProps.rock_variant_half_width(variant)
				if not rock_footprint_ok(x, y, variant):
					continue
				if erratic_crowded(x, y, hw) or rock_conflict(x, y, hw):
					continue
				place_rock(x, y, variant, TsProps.dominant_biome(weights), float(so[1]))

	func run_talus_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit.expanded(TsProps.REACH_TALUS)
		var salt: int = TsProps.SALT_TALUS
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.TALUS_CELL, TsProps.TREE_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= TsProps.TALUS_P0:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.TALUS_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.TALUS_CELL
				if not rect.contains(x, y):
					continue
				var s: TsSample = sampler.sample(x, y)
				var toe: float = TsProps.cliff_toe(s)
				if toe < 0.0:
					continue
				var fan: float = TsProps.talus_fan(seed, x, y)
				var w_fan: float = 14.0 + 30.0 * fan
				var grade: float = toe / w_fan
				if grade > 1.0:
					continue
				var p: float = TsProps.TALUS_P0 * (1.0 - 0.55 * grade) * (0.55 + 0.45 * fan)
				if roll >= p:
					continue
				var hb: int = TsHash.hash3(seed ^ salt, cx, cy, 2)
				var pick: int = (hb >> 8) & 0xFF
				var variant: int
				if grade < 0.30:
					variant = TsProps.TALUS_TOE_VARIANTS[pick % TsProps.TALUS_TOE_VARIANTS.size()]
				elif grade < 0.55:
					variant = TsProps.TALUS_MID_VARIANTS[pick % TsProps.TALUS_MID_VARIANTS.size()]
				else:
					variant = TsProps.TALUS_OUTER_VARIANTS[pick % TsProps.TALUS_OUTER_VARIANTS.size()]
				if not rock_footprint_ok(x, y, variant):
					continue
				if rock_conflict(x, y, TsProps.rock_variant_half_width(variant)):
					continue
				var z: float = TsTerrain.height_of(s)
				place_rock(x, y, variant, dominant_biome_at(x, y, s.elev, s.water_table), z)

	func run_bank_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit.expanded(TsProps.REACH_BANK)
		var salt: int = TsProps.SALT_BANK
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.BANK_CELL, TsProps.TREE_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= TsProps.BANK_P0:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.BANK_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.BANK_CELL
				if not rect.contains(x, y):
					continue
				var s: TsSample = sampler.sample(x, y)
				var bank: float = s.rdist - s.half_w
				if not (bank >= 0.0 and bank <= 12.0):
					continue
				var hb: int = TsHash.hash3(seed ^ salt, cx, cy, 2)
				var pick: int = (hb >> 8) & 0xFF
				var variant: int
				if pick % 100 < 65:
					variant = TsProps.ROCK_PEBBLE_VARIANTS[pick % TsProps.ROCK_PEBBLE_VARIANTS.size()]
				else:
					variant = TsProps.ROCK_SMALL_VARIANTS[pick % TsProps.ROCK_SMALL_VARIANTS.size()]
				if not bank_footprint_ok(x, y, variant):
					continue
				if rock_conflict(x, y, TsProps.rock_variant_half_width(variant)):
					continue
				var z: float = TsTerrain.height_of(s)
				place_rock(x, y, variant, dominant_biome_at(x, y, s.elev, s.water_table), z)

	func run_beach_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit.expanded(TsProps.REACH_BEACH)
		var salt: int = TsProps.SALT_BEACH
		var p_max: float = TsProps.MAX_PROP_CHANCE * TsProps.BEACH_ROCK_CHANCE
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.BANK_CELL, TsProps.TREE_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= p_max:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.BANK_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.BANK_CELL
				if not rect.contains(x, y):
					continue
				var s: TsSample = sampler.sample(x, y)
				if not TsTerrain.is_beach(s):
					continue
				var cm: Vector2 = terrain.climate_point(x, y)
				var weights: PackedFloat32Array = TsBiome.biome_weights_coupled(cm.x, cm.y, s.elev, 0.35, s.water_table)
				var prop_chance: float = 0.0
				for b: int in 9:
					prop_chance += weights[b] * TsProps.PROP_CHANCE[b]
				var p: float = prop_chance * TsProps.BEACH_ROCK_CHANCE
				if roll >= p:
					continue
				var hb: int = TsHash.hash3(seed ^ salt, cx, cy, 2)
				var variant: int = TsProps.ROCK_PEBBLE_VARIANTS[((hb >> 8) & 0xFF) % TsProps.ROCK_PEBBLE_VARIANTS.size()]
				if not rock_footprint_ok(x, y, variant):
					continue
				if rock_conflict(x, y, TsProps.rock_variant_half_width(variant)):
					continue
				var z: float = TsTerrain.height_of(s)
				place_rock(x, y, variant, dominant_biome_at(x, y, s.elev, s.water_table), z)

	func run_bush_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit
		var salt: int = TsProps.SALT_BUSH
		var p_max: float = TsProps.BUSH_P0 * (TsProps.MAX_SHARE[TsProps.K_BUSH] * TsProps.BUSH_BOOST_MAX + TsProps.MAX_SHARE[TsProps.K_CACTUS])
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.BUSH_CELL, TsProps.TREE_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= p_max:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.BUSH_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.TREE_JITTER) * TsProps.BUSH_CELL
				if not rect.contains(x, y):
					continue
				var site: Variant = plant_site(x, y)
				if site == null:
					continue
				var s: TsSample = site["s"]
				if s.elev > float(site["s_line"]):
					continue
				var weights: PackedFloat32Array = site["weights"]
				var grove: float = TsProps.grove_mask(seed, x, y, s)
				var grove_edge: float = 4.0 * grove * (1.0 - grove)
				var w12: Vector2 = TsProps.top_two(weights)
				var ecotone: float = 4.0 * w12.x * w12.y
				var bush_boost: float = (1.0 + 0.85 * grove_edge) * (1.0 + 0.85 * ecotone)
				var bush_share: float = TsProps.kind_share(weights, TsProps.K_BUSH)
				var cactus_share: float = TsProps.kind_share(weights, TsProps.K_CACTUS)
				var mix := PackedFloat32Array()
				mix.resize(15)
				var total: float = 0.0
				if bush_share > 0.0:
					mix[TsProps.K_BUSH] = bush_share * bush_boost
					total += mix[TsProps.K_BUSH]
				if cactus_share > 0.0:
					mix[TsProps.K_CACTUS] = cactus_share
					total += cactus_share
				if total <= 0.0:
					continue
				mix[14] = total
				var p: float = TsProps.BUSH_P0 * total
				if roll >= p:
					continue
				var hb: int = TsHash.hash3(seed ^ salt, cx, cy, 1)
				var kind: int = TsProps._mix_pick(mix, TsProps.h01(hb, 0))
				if kind < 0:
					continue
				if tree_bush_conflict(x, y):
					continue
				var biome: int = TsProps.best_biome_for(weights, kind)
				var variant: int = ((hb >> 16) & 0xFF) % maxi(TsProps.VARIANT_COUNT[kind], 1)
				place(Placed.make(kind, variant, biome, x, y, y - float(site["z"])))

	func run_flower_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit
		var salt: int = TsProps.SALT_FLOWER
		var p_max: float = TsProps.FLOWER_P0 * TsProps.MAX_SHARE[TsProps.K_FLOWER]
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.SMALL_FLORA_CELL, TsProps.SMALL_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= p_max:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.SMALL_JITTER) * TsProps.SMALL_FLORA_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.SMALL_JITTER) * TsProps.SMALL_FLORA_CELL
				if not rect.contains(x, y):
					continue
				var site: Variant = plant_site(x, y)
				if site == null:
					continue
				var s: TsSample = site["s"]
				if s.elev > float(site["s_line"]):
					continue
				var weights: PackedFloat32Array = site["weights"]
				var share: float = TsProps.kind_share(weights, TsProps.K_FLOWER)
				if share <= 0.0:
					continue
				var shade: float = shade_at(x, y)
				var drift: float = TsProps.flower_drift(seed, x, y)
				var drift_gate: float = TsNoise.smoothstep((drift - 0.32) / 0.40)
				var sun_factor: float = (0.30 + 0.70 * float(site["sun"])) * maxf(1.0 - 0.90 * shade, 0.06)
				var p: float = TsProps.FLOWER_P0 * share * (0.08 + 0.92 * drift_gate) * sun_factor
				if roll >= p:
					continue
				if tree_trunk_conflict(x, y) or cactus_conflict(x, y):
					continue
				var cell_h: int = TsHash.hash2(seed ^ TsProps.SALT_FLOWER_CELL, floori(x / 96.0), floori(y / 96.0))
				var variant: int = ((cell_h >> 24) & 0xFF) % TsProps.VARIANT_COUNT[TsProps.K_FLOWER]
				var biome: int = TsProps.best_biome_for(weights, TsProps.K_FLOWER)
				place(Placed.make(TsProps.K_FLOWER, variant, biome, x, y, y - float(site["z"])))

	func run_glowcap_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit
		var salt: int = TsProps.SALT_GLOWCAP
		var p_max: float = TsProps.GLOWCAP_P0 * TsProps.MAX_SHARE[TsProps.K_GLOWCAP]
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.SMALL_FLORA_CELL, TsProps.SMALL_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= p_max:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.SMALL_JITTER) * TsProps.SMALL_FLORA_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.SMALL_JITTER) * TsProps.SMALL_FLORA_CELL
				if not rect.contains(x, y):
					continue
				var site: Variant = plant_site(x, y)
				if site == null:
					continue
				var weights: PackedFloat32Array = site["weights"]
				var share: float = TsProps.kind_share(weights, TsProps.K_GLOWCAP)
				if share <= 0.0:
					continue
				var shade: float = shade_at(x, y)
				var high_shade: float = TsNoise.smoothstep((shade - 0.30) / 0.45)
				var marsh_rain: float = weights[4] + weights[7]
				var near: bool = near_deadwood_or_rock(x, y, 32.0)
				var moist: float = clampf(0.55 * TsNoise.smoothstep((float(site["moisture"]) - 0.40) / 0.30) + 0.45 * marsh_rain, 0.0, 1.0)
				var context: float = maxf(marsh_rain, 0.85 if near else 0.0)
				if high_shade <= 0.02 or moist <= 0.20 or context <= 0.10:
					continue
				var p: float = TsProps.GLOWCAP_P0 * share * (0.15 + 0.85 * high_shade) * (0.25 + 0.75 * moist) * (0.20 + 0.80 * context)
				if roll >= p:
					continue
				if tree_trunk_conflict(x, y) or cactus_conflict(x, y):
					continue
				var hb: int = TsHash.hash3(seed ^ salt, cx, cy, 1)
				var variant: int = ((hb >> 8) & 0xFF) % TsProps.VARIANT_COUNT[TsProps.K_GLOWCAP]
				var biome: int = TsProps.best_biome_for(weights, TsProps.K_GLOWCAP)
				place(Placed.make(TsProps.K_GLOWCAP, variant, biome, x, y, y - float(site["z"])))

	func run_reeds_layer() -> void:
		var seed: int = seeds_props
		var rect: Rect = emit
		var salt: int = TsProps.SALT_REEDS
		var p_max: float = TsProps.REEDS_P0 * TsProps.MAX_SHARE[TsProps.K_REEDS]
		var cb: PackedInt32Array = cell_bounds(rect, TsProps.SMALL_FLORA_CELL, TsProps.SMALL_JITTER)
		for cx: int in range(cb[0], cb[1] + 1):
			for cy: int in range(cb[2], cb[3] + 1):
				var h: int = TsHash.hash2(seed ^ salt, cx, cy)
				var roll: float = TsProps.h01(h, 32)
				if roll >= p_max:
					continue
				var x: float = (float(cx) + 0.5 + (TsProps.h01(h, 0) * 2.0 - 1.0) * TsProps.SMALL_JITTER) * TsProps.SMALL_FLORA_CELL
				var y: float = (float(cy) + 0.5 + (TsProps.h01(h, 16) * 2.0 - 1.0) * TsProps.SMALL_JITTER) * TsProps.SMALL_FLORA_CELL
				if not rect.contains(x, y):
					continue
				var site: Variant = plant_site(x, y)
				if site == null:
					continue
				var s: TsSample = site["s"]
				if s.elev > float(site["s_line"]):
					continue
				var weights: PackedFloat32Array = site["weights"]
				var share: float = TsProps.kind_share(weights, TsProps.K_REEDS)
				if share <= 0.0:
					continue
				var marsh: float = weights[4]
				if marsh < 0.35:
					continue
				if s.river < 1.60:
					continue
				var p: float = TsProps.REEDS_P0 * share * (0.40 + 0.60 * marsh)
				if roll >= p:
					continue
				var hb: int = TsHash.hash3(seed ^ salt, cx, cy, 1)
				var variant: int = ((hb >> 8) & 0xFF) % TsProps.VARIANT_COUNT[TsProps.K_REEDS]
				var biome: int = TsProps.best_biome_for(weights, TsProps.K_REEDS)
				place(Placed.make(TsProps.K_REEDS, variant, biome, x, y, y - float(site["z"])))

	func run_grass_layer() -> void:
		var seed: int = seeds_props
		var p_max: float = 0.17 * 1.25 * 1.12
		for d: float in TsProps.GRASS_DENSITY:
			p_max = maxf(p_max, d * 1.25 * 1.12)
		var gx0: int = TsProps.fdiv(int(emit.x0), TsProps.GRASS_CELL)
		var gx1: int = TsProps.fdiv(int(emit.x1) - 1, TsProps.GRASS_CELL)
		var gy0: int = TsProps.fdiv(int(emit.y0), TsProps.GRASS_CELL)
		var gy1: int = TsProps.fdiv(int(emit.y1) - 1, TsProps.GRASS_CELL)
		for gx: int in range(gx0, gx1 + 1):
			for gy: int in range(gy0, gy1 + 1):
				var h: int = TsHash.hash2(seed ^ TsProps.GRASS_SALT, gx, gy)
				var roll: float = TsProps.h01(h, 48)
				if roll >= p_max:
					continue
				var x: float = float(gx * TsProps.GRASS_CELL + 4 + (((h >> 8) & 0xFFFFFFFFFFFFFF) % 24)) + 0.5
				var y: float = float(gy * TsProps.GRASS_CELL + 4 + (((h >> 20) & 0xFFFFFFFFFFF) % 24)) + 0.5
				if x < emit.x0 or x >= emit.x1:
					continue
				var site: Variant = plant_site(x, y)
				if site == null:
					continue
				var s: TsSample = site["s"]
				if s.elev > float(site["s_line"]):
					continue
				var weights: PackedFloat32Array = site["weights"]
				var grove: float = TsProps.grove_mask(seed, x, y, s)
				var shade: float = shade_at(x, y)
				var weighted_density: float = 0.0
				for i: int in 9:
					weighted_density += weights[i] * TsProps.GRASS_DENSITY[i]
				var density: float = weighted_density * (1.25 - 0.60 * grove) * clampf(1.12 - 0.50 * shade, 0.45, 1.12)
				if roll >= density:
					continue
				if tree_trunk_conflict(x, y):
					continue
				var pick: int = TsHash.hash3(seed ^ TsProps.GRASS_SALT, gx, gy, 3) & 0xFF
				var variant: int
				if pick <= 65:
					variant = 0
				elif pick <= 126:
					variant = 1
				elif pick <= 151:
					variant = 5
				elif pick <= 181:
					variant = 3
				elif pick <= 216:
					variant = 4
				else:
					variant = 2
				var biome: int = TsProps.dominant_biome(weights)
				place(Placed.make(TsProps.K_GRASS, variant, biome, x, y, y - float(site["z"])))


# ============================================================================
# Public API
# ============================================================================

## Scatter props whose projected base row falls inside screen-space tile (tx, ty).
## Returns Array of {kind, variant, biome, x, y, screen_y}.
static func scatter_props_in_tile(terrain, tx: int, ty: int, nodes, climate, trails) -> Array:
	_ensure_tables()
	var scatter := Scatter.new(terrain, tx, ty, nodes, climate, trails)
	scatter.run()
	return scatter.finish()


## Convenience scatter: builds the tile grids itself (mirror of props_in_tile).
static func props_in_tile(terrain, tx: int, ty: int) -> Array:
	_ensure_tables()
	var grids: Array = terrain.tile_grids(tx, ty)
	return scatter_props_in_tile(terrain, tx, ty, grids[0], grids[1], grids[2])
