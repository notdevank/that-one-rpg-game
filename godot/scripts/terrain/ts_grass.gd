class_name TsGrass
extends RefCounted
## G1 curated ground-grass stamps for the five grassy DetailStyles.
## Port of crates/terrain_smooth/src/grass_paint.rs (+ generated ts_grass_data.gd).
##
## Replaces the per-pixel procedural grass texture on calm grassy biome floors with
## world-anchored ground stamps. Every stamp fits wholly inside its own world cell, so a
## pixel only needs the cell that contains it; the cell grid is world-anchored, so tiles
## and chunk seams agree.
##
## Colour resolution reads the flattened palette block of TsPaint (`TsPaint.ALL`, 63 ints
## per biome/blend definition: ground tones at +0..17, detail_a at +57, detail_b at +60)
## and returns a packed 0x00BBGGRR colour int (-1 = no stamp pixel).

## Runtime switch for the G1 grassy ground style. Default ON (project rule: G1 is the
## default): toggling it off switches the painter's five grassy floors back to the
## classic mottled procedural floor.
static var _g1_ground_enabled: bool = true

## True when the G1 curated grass floor is active for the five grassy styles.
static func g1_ground_enabled() -> bool:
	return _g1_ground_enabled

## Switch the G1 grass floor on/off. Callers that cache painted tiles must rebuild them
## after changing this.
static func set_g1_ground_enabled(on: bool) -> void:
	_g1_ground_enabled = on

## Flip the G1 grass floor and return the new state.
static func toggle_g1_ground() -> bool:
	_g1_ground_enabled = not _g1_ground_enabled
	return _g1_ground_enabled

# Stamp densities for the five grassy floors, ordered
# [LEAVES, TICKS, SMALL, MEDIUM, HERO, FLOWERS]. Indexed by DetailStyle
# (GRASS_TUFTS=0, LEAF_LITTER=1, PINE_NEEDLES=2, SNOW_DRIFTS=3, MARSH_TUFTS=4,
#  DRY_GRASS=5, SAND_RIPPLES=6, JUNGLE_TUFTS=7, ROCK_LICHEN=8); null = procedural.
static var FLOOR_DENSITY: Array = [
	PackedFloat32Array([0.00, 0.88, 0.94, 0.94, 0.90, 0.55]),
	PackedFloat32Array([0.50, 0.60, 0.68, 0.68, 0.55, 0.12]),
	null,
	null,
	PackedFloat32Array([0.00, 0.66, 0.80, 0.74, 0.60, 0.12]),
	PackedFloat32Array([0.00, 0.55, 0.62, 0.68, 0.55, 0.10]),
	null,
	PackedFloat32Array([0.00, 0.90, 0.95, 0.95, 0.85, 0.22]),
	null,
]

## Stamp densities for a grass-floor style ([LEAVES, TICKS, SMALL, MEDIUM, HERO, FLOWERS]),
## or null for the four non-grassy styles (PineNeedles / SnowDrifts / SandRipples / RockLichen).
static func grass_floor_density(style: int) -> Variant:
	return FLOOR_DENSITY[style]

## Floor division (Rust `div_euclid` for a positive divisor).
static func fdiv(a: int, b: int) -> int:
	var q: int = a / b
	if a % b != 0 and ((a < 0) != (b < 0)):
		q -= 1
	return q

## Top-most pixel code (0..=11) of one stamp set at world pixel (x, y), or -1 for none.
## Each cell x cell owns one possibly-present stamp: its anchor is jittered inside the
## cell and the stamp is bottom-centre anchored at (ax, ay) (x0 = ax - w/2,
## y0 = ay - h + 1). Stamps never leave their cell, so only the cell containing (x, y)
## needs checking.
static func stamp_pixel(layer: int, detail_cell: int, density: float, x: int, y: int) -> int:
	if density <= 0.0:
		return -1
	var cell: int = TsGrassData.CELL[layer]
	var cx: int = fdiv(x, cell)
	var cy: int = fdiv(y, cell)
	var h: int = TsHash.hash2(detail_cell ^ TsGrassData.SEED[layer], cx, cy)
	var roll: float = float(h & 0xFFFF) * (1.0 / 65536.0)
	if roll >= density:
		return -1
	var ax: int = cx * cell + TsGrassData.AX0[layer] + (((h >> 16) & 0xFFFFFFFFFFFF) % TsGrassData.AX_SPAN[layer])
	var ay: int = cy * cell + TsGrassData.AY0[layer] + (((h >> 24) & 0xFFFFFFFFFF) % TsGrassData.AY_SPAN[layer])
	var tables: Array = TsGrassData.TABLES[layer]
	var stamp: int = ((h >> 32) & 0xFFFFFFFF) % tables.size()
	var w: int = TsGrassData.WS[layer][stamp]
	var sh: int = TsGrassData.HS[layer][stamp]
	var x0: int = ax - w / 2
	var y0: int = ay - sh + 1
	var lx: int = x - x0
	var ly: int = y - y0
	if lx < 0 or ly < 0 or lx >= w or ly >= sh:
		return -1
	var code: int = tables[stamp][ly * w + lx]
	if code == 255:
		return -1
	return code

## Top-most stamp pixel code at (x, y) for the six-layer grass composition with density
## vector d ([LEAVES, TICKS, SMALL, MEDIUM, HERO, FLOWERS]); -1 when no stamp covers it.
## Layers are applied LEAVES -> TICKS -> SMALL -> MEDIUM -> HERO -> FLOWERS.
static func stamp_code_at(detail_cell: int, x: int, y: int, d: PackedFloat32Array) -> int:
	var top: int = -1
	for layer: int in 6:
		var dens: float = d[layer]
		if dens <= 0.0:
			continue
		var c: int = stamp_pixel(layer, detail_cell, dens, x, y)
		if c >= 0:
			top = c
	return top

static func _lighten(c: int, t: float) -> int:
	var r: int = c & 255
	var g: int = (c >> 8) & 255
	var b: int = (c >> 16) & 255
	var nr: int = int(minf(255.0, r + (255.0 - r) * t))
	var ng: int = int(minf(255.0, g + (255.0 - g) * t))
	var nb: int = int(minf(255.0, b + (255.0 - b) * t))
	return nr | (ng << 8) | (nb << 16)

static func _darken(c: int, t: float) -> int:
	var r: int = c & 255
	var g: int = (c >> 8) & 255
	var b: int = (c >> 16) & 255
	var nr: int = int(r * (1.0 - t))
	var ng: int = int(g * (1.0 - t))
	var nb: int = int(b * (1.0 - t))
	return nr | (ng << 8) | (nb << 16)

## Resolve one stamp pixel code against the biome palette block `base` (offset into
## TsPaint.ALL) and local ground tone.
## * 0..=6 -> ground tone offset code-3 (past either end: lighten ground[5] / darken ground[0])
## * 7 -> lighten(ground[5], 0.16), 8 -> detail_a, 9 -> detail_b,
## * 10 -> warm white petal (250, 246, 232), 11 (and unknown) -> darken(ground[0], 0.28).
static func grass_code_color(base: int, code: int, tone: int) -> int:
	var all: PackedInt32Array = TsPaint.ALL
	if code <= 6:
		var t: int = tone + code - 3
		if t < 0:
			return _darken(all[base], float(-t) * 0.12)
		if t > 5:
			return _lighten(all[base + 15], float(t - 5) * 0.14)
		return all[base + t * 3]
	if code == 7:
		return _lighten(all[base + 15], 0.16)
	if code == 8:
		return all[base + 57]
	if code == 9:
		return all[base + 60]
	if code == 10:
		return 250 | (246 << 8) | (232 << 16)
	return _darken(all[base], 0.28)

## Curated grass-floor colour at world pixel (x, y), or -1 when no stamp covers it (the
## caller then falls back to the flat turf base tone). `tone` is the softened turf tone
## (0..=5); `style` the DetailStyle of the dominant biome.
static func grass_ground_pixel(base: int, detail_cell: int, x: int, y: int, tone: int, style: int) -> int:
	var d: Variant = FLOOR_DENSITY[style]
	if d == null:
		return -1
	var code: int = stamp_code_at(detail_cell, x, y, d)
	if code < 0:
		return -1
	return grass_code_color(base, code, tone)
