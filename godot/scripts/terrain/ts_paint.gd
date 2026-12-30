class_name TsPaint
extends RefCounted
## Height-projected pixel painter: screen-space 256x256 tiles, painter's algorithm.
## Port of crates/terrain_smooth/src/paint.rs (with water-beds lookups via TsWaterBeds).
##
## For every world column x the tile scans world y north -> south (up to TILE_PX + MAX_Z),
## projects each surface point to screen_y = y - z(x, y) and paints, back to front:
## ground, cliff walls (boulder or smooth style), rising/sideways cliffs, trails, biome
## blending, water (sea/lake/river/mouth/beach), waterfall lips, details, cave arches and
## the silhouette outline. Tiles are pure functions of (seed, tx, ty); the scan starts one
## row north and never reads neighbouring tiles, so tiles are seamless.
##
## Determinism: all colour math is integer/palette-exact; floats are GDScript f64 while
## Rust used f32, so a few edge pixels may differ (documented tolerance in the test).
##
## `bake_tile_relief(terrain, tx, ty)` returns
##   {"pixels": PackedByteArray(256*256*4 RGBA), "props": Array, "relief": PackedByteArray(256*256*4)}
## where relief is R = surface elevation px, G = gloss (0), B = surface kind (0 ground /
## 2 rock-cliff), A = elevated flag (1 on cliff-rock pixels). props are dictionaries
## {kind, variant, biome, x, y, screen_y} sorted by (screen_y, x, kind, variant).

const TILE_PX := 256
const MAX_Z := 256.0
const K_MAX := 513  # TILE_PX + MAX_Z as usize + 1
const N_SCAN := 515  # K_MAX + 2
## A cliff step is a 1 px world-y descent steeper than this (px of z per px of y).
const CLIFF_STEP := 1.8
## World-anchored detail stamp cell (px).
const DETAIL_CELL := 16
## Base ground tone by tier.
const TIER_TONE := [1, 3, 4, 4, 5, 5, 5, 5, 5]
## i32::MIN sentinel used for "no shadow / no plunge apron".
const NO_ROW := -2147483648

# --- Flattened biome-palette layout (63 ints per biome/blend definition) -----------------
# packed colour = r | (g << 8) | (b << 16)
const DEF_STRIDE := 63
const C_GROUND := 0  # ground tone t at + 3*t (t = 0..5)
const C_CLIFF_HI := 18
const C_CLIFF_MID := 21
const C_CLIFF_SHADOW := 24
const C_CLIFF_DEEP := 27
const C_CLIFF_OUTLINE := 30
const C_CLIFF_LIP_HI := 33
const C_CLIFF_LIP_MID := 36
const C_CLIFF_LIP_SHADOW := 39
const C_CLIFF_ACCENT := 42
const C_RAMP_HI := 45
const C_RAMP_MID := 48
const C_RAMP_SHADOW := 51
const C_RAMP_EDGE := 54
const C_DETAIL_A := 57
const C_DETAIL_B := 60
## First blend block index: block = BLEND_BASE + ((hi * 9 + lo) * 13 + step), step 0..=12.
const BLEND_BASE := 9

## ALL[block * DEF_STRIDE + channel .. +62] holds every palette a def has: 9 plain biome
## blocks followed by 9*9*13 pre-blended blocks (biome-band fringe mixes, t = step/24).
## Built once from TsBiome.biome_defs(); read-only afterwards.
static var ALL: PackedInt32Array = PackedInt32Array()
static var BIOME_DETAIL: PackedInt32Array = PackedInt32Array()  # DetailStyle per biome
static var BIOME_LIP_LO: PackedInt32Array = PackedInt32Array()
static var BIOME_LIP_HI: PackedInt32Array = PackedInt32Array()
static var BIOME_CAVE_CHANCE: PackedFloat32Array = PackedFloat32Array()
static var DETAIL_PROB: PackedFloat32Array = PackedFloat32Array([0.14, 0.14, 0.13, 0.12, 0.14, 0.12, 0.10, 0.15, 0.10])
static var DETAIL_SHAPES: Array = []
static var _tables_ready := false

## Lightweight profiling (off by default): set profile_enabled = true, call profile_reset(),
## bake, then read `prof` (microseconds per section) / profile_report().
static var profile_enabled := false
static var prof: Dictionary = {}

static func profile_reset() -> void:
	prof = {}

static func profile_report() -> String:
	var keys: Array = prof.keys()
	keys.sort()
	var out: String = ""
	for k: String in keys:
		out += "%s=%.1fms " % [k, float(prof[k]) / 1000.0]
	return out

# --- Water / beach colour constants (packed RGB) -----------------------------------------
const W_FOAM := 235 | (253 << 8) | (251 << 16)
const W_SHOAL := 148 | (240 << 8) | (220 << 16)
const W_SHALLOW := 60 | (194 << 8) | (200 << 16)
const W_MID := 27 | (138 << 8) | (184 << 16)
const W_DEEP := 20 | (80 << 8) | (144 << 16)
const W_ABYSS := 11 | (36 << 8) | (84 << 16)
const SW_FOAM := 148 | (196 << 8) | (152 << 16)
const SW_SHOAL := 72 | (134 << 8) | (108 << 16)
const SW_SHALLOW := 46 | (102 << 8) | (86 << 16)
const SW_MID := 32 | (76 << 8) | (68 << 16)
const SW_DEEP := 20 | (52 << 8) | (50 << 16)
const SW_ABYSS := 14 | (36 << 8) | (38 << 16)
const T_FOAM := 244 | (252 << 8) | (255 << 16)
const T_SHOAL := 178 | (232 << 8) | (234 << 16)
const T_SHALLOW := 104 | (198 << 8) | (210 << 16)
const T_MID := 54 | (146 << 8) | (186 << 16)
const T_DEEP := 28 | (92 << 8) | (144 << 16)
const MOUTH_FOAM := 246 | (254 << 8) | (255 << 16)
const BAR_HI := 232 | (204 << 8) | (142 << 16)
const BAR_MID := 204 | (172 << 8) | (112 << 16)
const BAR_WET := 152 | (122 << 8) | (84 << 16)
const BAR_PEBBLE := 118 | (104 << 8) | (92 << 16)
const BAR_GRASS := 84 | (134 << 8) | (68 << 16)
const BAR_GRASS_D := 58 | (104 << 8) | (52 << 16)


static func _static_init() -> void:
	_ensure_tables()


static func _pk(r: int, g: int, b: int) -> int:
	return r | (g << 8) | (b << 16)


## Floor division (Rust `div_euclid` for a positive divisor).
static func fdiv(a: int, b: int) -> int:
	var q: int = a / b
	if a % b != 0 and ((a < 0) != (b < 0)):
		q -= 1
	return q


static func _shape(entries: Array) -> PackedInt32Array:
	var out := PackedInt32Array()
	for e: Array in entries:
		out.append(e[0])
		out.append(e[1])
		out.append(e[2])
	return out


static func _ensure_tables() -> void:
	if _tables_ready:
		return
	_tables_ready = true
	var defs: Array = TsBiome.biome_defs()
	BIOME_DETAIL = PackedInt32Array()
	BIOME_LIP_LO = PackedInt32Array()
	BIOME_LIP_HI = PackedInt32Array()
	BIOME_CAVE_CHANCE = PackedFloat32Array()
	var pal := PackedInt32Array()
	pal.resize(9 * DEF_STRIDE)
	for b: int in 9:
		var d: Dictionary = defs[b]
		var o: int = b * DEF_STRIDE
		var ground: Array = d["ground"]
		for t: int in 6:
			pal[o + t * 3] = _pk3(ground[t])
		var cliff: Dictionary = d["cliff"]
		pal[o + C_CLIFF_HI] = _pk3(cliff["hi"])
		pal[o + C_CLIFF_MID] = _pk3(cliff["mid"])
		pal[o + C_CLIFF_SHADOW] = _pk3(cliff["shadow"])
		pal[o + C_CLIFF_DEEP] = _pk3(cliff["deep"])
		pal[o + C_CLIFF_OUTLINE] = _pk3(cliff["outline"])
		pal[o + C_CLIFF_LIP_HI] = _pk3(cliff["lip_hi"])
		pal[o + C_CLIFF_LIP_MID] = _pk3(cliff["lip_mid"])
		pal[o + C_CLIFF_LIP_SHADOW] = _pk3(cliff["lip_shadow"])
		pal[o + C_CLIFF_ACCENT] = _pk3(cliff["accent"])
		var ramp: Dictionary = d["ramp"]
		pal[o + C_RAMP_HI] = _pk3(ramp["hi"])
		pal[o + C_RAMP_MID] = _pk3(ramp["mid"])
		pal[o + C_RAMP_SHADOW] = _pk3(ramp["shadow"])
		pal[o + C_RAMP_EDGE] = _pk3(ramp["edge"])
		pal[o + C_DETAIL_A] = _pk3(d["detail_a"])
		pal[o + C_DETAIL_B] = _pk3(d["detail_b"])
		BIOME_DETAIL.append(int(d["detail"]))
		var ld: Vector2i = d["lip_depth"]
		BIOME_LIP_LO.append(ld.x)
		BIOME_LIP_HI.append(ld.y)
		BIOME_CAVE_CHANCE.append(float(d["cave_chance"]))
	# Pre-blend every (own, other, step) combo: same maths as blend_biome_def/mix_rgb.
	var blend := PackedInt32Array()
	blend.resize(9 * 9 * 13 * DEF_STRIDE)
	for hi: int in 9:
		for lo: int in 9:
			for step: int in 13:
				var ob: int = (((hi * 9 + lo) * 13 + step)) * DEF_STRIDE
				var ha: int = hi * DEF_STRIDE
				var lb: int = lo * DEF_STRIDE
				var t: float = float(step) / 24.0
				for ch: int in range(0, DEF_STRIDE, 3):
					blend[ob + ch] = mix_rgb(pal[ha + ch], pal[lb + ch], t)
	ALL = pal + blend
	# Detail stamp shapes (DetailStyle x variant 0..2), triples (tx, ty, code).
	DETAIL_SHAPES = [
		[
			_shape([[-1, -1, 4], [0, -1, 4], [0, -2, 5], [1, -1, 2]]),
			_shape([[-1, -1, 2], [0, -1, 4], [0, -2, 5], [1, -1, 4], [1, -2, 4]]),
			_shape([[-1, -1, 4], [0, -1, 5], [1, -1, 4], [0, -2, 7]]),
		],
		[
			_shape([[-1, -1, 4], [0, -1, 5], [1, -1, 2]]),
			_shape([[0, -1, 5], [1, -1, 4], [1, -2, 2]]),
			_shape([[-1, -1, 7], [0, -1, 2], [1, -1, 8]]),
		],
		[
			_shape([[-1, -1, 4], [0, -1, 2], [0, -2, 4], [1, -1, 4]]),
			_shape([[0, -1, 4], [0, -2, 5], [1, -1, 2]]),
			_shape([[-1, -1, 2], [0, -1, 4], [1, -1, 2]]),
		],
		[
			_shape([[-2, -1, 5], [-1, -1, 5], [0, -1, 6], [1, 0, 2]]),
			_shape([[-1, -1, 5], [0, -1, 6], [0, 0, 2]]),
			_shape([[-1, -1, 4], [0, -1, 5], [1, -1, 4]]),
		],
		[
			_shape([[-1, -1, 4], [0, -1, 4], [0, -2, 5], [1, -1, 2]]),
			_shape([[0, -1, 4], [0, -2, 5], [-1, -1, 2], [1, -1, 4]]),
			_shape([[-1, -1, 4], [0, -1, 5], [0, -2, 7]]),
		],
		[
			_shape([[-1, -1, 4], [0, -1, 5], [1, -1, 4], [0, -2, 4]]),
			_shape([[0, -1, 4], [0, -2, 5], [1, -1, 2], [1, -2, 7]]),
			_shape([[-1, -1, 5], [0, -1, 4], [1, -1, 4]]),
		],
		[
			_shape([[-2, -1, 4], [-1, -1, 4], [0, -1, 4], [1, 0, 2]]),
			_shape([[-1, -1, 4], [0, -1, 4], [0, 0, 2]]),
			_shape([[0, -1, 4], [1, -1, 4], [1, 0, 2], [2, -1, 4]]),
		],
		[
			_shape([[-1, -1, 4], [0, -1, 5], [0, -2, 4], [1, -1, 2], [1, -2, 5]]),
			_shape([[-1, -1, 4], [-1, -2, 7], [0, -1, 4], [1, -1, 2]]),
			_shape([[-1, -1, 4], [0, -1, 4], [0, -2, 5], [1, -1, 4]]),
		],
		[
			_shape([[-1, -1, 7], [0, -1, 7], [-1, 0, 4], [0, 0, 2]]),
			_shape([[-1, -1, 8], [0, -1, 2], [1, -1, 7], [1, 0, 2]]),
			_shape([[-1, -1, 2], [0, -1, 4], [1, -1, 2]]),
		],
	]


static func _pk3(c: Variant) -> int:
	return int(c[0]) | (int(c[1]) << 8) | (int(c[2]) << 16)


# ============================================================================
# Colour helpers on packed ints
# ============================================================================

## lighten(c, t) = c + (255 - c) * t, clamped at 255, truncated to u8 per channel.
static func lighten(c: int, t: float) -> int:
	var r: int = c & 255
	var g: int = (c >> 8) & 255
	var b: int = (c >> 16) & 255
	var nr: int = int(minf(255.0, float(r) + (255.0 - float(r)) * t))
	var ng: int = int(minf(255.0, float(g) + (255.0 - float(g)) * t))
	var nb: int = int(minf(255.0, float(b) + (255.0 - float(b)) * t))
	return nr | (ng << 8) | (nb << 16)


## darken(c, t) = c * (1 - t), truncated to u8 per channel.
static func darken(c: int, t: float) -> int:
	var r: int = c & 255
	var g: int = (c >> 8) & 255
	var b: int = (c >> 16) & 255
	var k: float = 1.0 - t
	return int(float(r) * k) | (int(float(g) * k) << 8) | (int(float(b) * k) << 16)


## mix_rgb(a, b, t) with t clamped to 0..1; returns packed colour.
static func mix_rgb(a: int, b: int, t: float) -> int:
	if t <= 0.0:
		return a
	if t >= 1.0:
		return b
	var r: int = int(float(a & 255) + float((b & 255) - (a & 255)) * t)
	var g: int = int(float((a >> 8) & 255) + float(((b >> 8) & 255) - ((a >> 8) & 255)) * t)
	var bl: int = int(float((a >> 16) & 255) + float(((b >> 16) & 255) - ((a >> 16) & 255)) * t)
	return r | (g << 8) | (bl << 16)


# ============================================================================
# Per-tile noise lattices (procedural dither + material surface texture)
# ============================================================================

class NF extends RefCounted:
	var ox: int
	var oy: int
	var w16: int
	var h16: int
	var w8: int
	var h8: int
	var w4: int
	var h4: int
	var w2: int
	var h2: int
	var d16: PackedFloat32Array
	var d8: PackedFloat32Array
	var d4: PackedFloat32Array
	var t8: PackedFloat32Array
	var t4: PackedFloat32Array
	var t2: PackedFloat32Array

	func _init(seeds, x0: int, y0: int) -> void:
		ox = x0 - 16
		oy = y0 - 16
		var x1: int = x0 + TsPaint.TILE_PX + 16
		var y1: int = y0 + TsPaint.TILE_PX + 256 + 16
		w16 = (x1 - ox) / 16 + 1
		h16 = (y1 - oy) / 16 + 1
		w8 = (x1 - ox) / 8 + 1
		h8 = (y1 - oy) / 8 + 1
		w4 = (x1 - ox) / 4 + 1
		h4 = (y1 - oy) / 4 + 1
		w2 = (x1 - ox) / 2 + 1
		h2 = (y1 - oy) / 2 + 1
		var stipple: int = seeds.stipple
		d16 = _fill(stipple ^ 0xD16, 16, w16, h16)
		d8 = _fill(stipple ^ 0xD17, 8, w8, h8)
		d4 = _fill(stipple ^ 0xD18, 4, w4, h4)
		t8 = _fill(stipple ^ 0x7E11, 8, w8, h8)
		t4 = _fill(stipple ^ 0x7E12, 4, w4, h4)
		t2 = _fill(stipple ^ 0x7E13, 2, w2, h2)

	func _fill(seed: int, scale: int, nx: int, ny: int) -> PackedFloat32Array:
		var bx: int = TsPaint.fdiv(ox, scale)
		var by: int = TsPaint.fdiv(oy, scale)
		var v := PackedFloat32Array()
		v.resize(nx * ny)
		for j: int in ny:
			for i: int in nx:
				v[j * nx + i] = TsHash.hash01(seed, bx + i, by + j)
		return v

	## Bilinear lattice lookup (smoothstep), same maths as NoiseField::lat.
	func lat(vals: PackedFloat32Array, nx: int, ny: int, scale: int, x: int, y: int) -> float:
		var lx: int = x - ox
		var ly: int = y - oy
		var i: int = mini(lx / scale, nx - 2)
		var j: int = mini(ly / scale, ny - 2)
		var fx: float = float(lx - i * scale) / float(scale)
		var fy: float = float(ly - j * scale) / float(scale)
		var u: float = fx * fx * (3.0 - 2.0 * fx)
		var v: float = fy * fy * (3.0 - 2.0 * fy)
		var row0: int = j * nx + i
		var row1: int = row0 + nx
		var a: float = vals[row0]
		var b: float = vals[row0 + 1]
		var c: float = vals[row1]
		var d: float = vals[row1 + 1]
		var l: float = a + (b - a) * u
		var r: float = c + (d - c) * u
		return l + (r - l) * v

	## Procedural-noise dither threshold (0..1) for world pixel (x, y).
	func dither(x: int, y: int, stipple: int) -> float:
		var n16: float = lat(d16, w16, h16, 16, x, y)
		var n8: float = lat(d8, w8, h8, 8, x, y)
		var n4: float = lat(d4, w4, h4, 4, x, y)
		var j: float = TsHash.hash01(stipple ^ 0xD19, x, y)
		var v: float = 0.52 * n16 + 0.26 * n8 + 0.14 * n4 + 0.08 * j
		return clampf(0.5 + (v - 0.5) * 2.4, 0.0, 1.0)

	## Surface-texture octaves (8 px drifts, 4 px mid noise, 2 px grain).
	func tex(x: int, y: int) -> Vector3:
		return Vector3(lat(t8, w8, h8, 8, x, y), lat(t4, w4, h4, 4, x, y), lat(t2, w2, h2, 2, x, y))

	## First texture octave only (8 px drifts), as ws.fast_tex.
	func tex8(x: int, y: int) -> float:
		return lat(t8, w8, h8, 8, x, y)


# ============================================================================
# Detail anchor cells (16 px world-anchored)
# ============================================================================

class DM extends RefCounted:
	var cx0: int
	var cy0: int
	var nx: int
	var ny: int
	var rolls: PackedFloat32Array
	var axs: PackedInt32Array
	var ays: PackedInt32Array
	var variants: PackedInt32Array

	func _init(seeds, x0: int, y0: int) -> void:
		cx0 = TsPaint.fdiv(x0 - 2, 16)
		var cx1: int = TsPaint.fdiv(x0 + TsPaint.TILE_PX - 1 + 2, 16)
		cy0 = TsPaint.fdiv(y0, 16)
		var cy1: int = TsPaint.fdiv(y0 + TsPaint.TILE_PX + 256 + 4, 16)
		nx = cx1 - cx0 + 1
		ny = cy1 - cy0 + 1
		var n: int = nx * ny
		rolls = PackedFloat32Array()
		rolls.resize(n)
		axs = PackedInt32Array()
		axs.resize(n)
		ays = PackedInt32Array()
		ays.resize(n)
		variants = PackedInt32Array()
		variants.resize(n)
		var dc: int = seeds.detail_cell
		var idx: int = 0
		for cy: int in range(cy0, cy1 + 1):
			for cx: int in range(cx0, cx1 + 1):
				var h: int = TsHash.hash2(dc, cx, cy)
				rolls[idx] = float(h & 0xFFFF) * (1.0 / 65536.0)
				axs[idx] = cx * 16 + 2 + (((h >> 16) & 0xFFFFFFFFFFFF) % 12)
				ays[idx] = cy * 16 + 2 + (((h >> 24) & 0xFFFFFFFFFF) % 12)
				variants[idx] = ((h >> 32) & 0xFFFFFFFF) % 3
				idx += 1


# ============================================================================
# Biome dithering / fringe helpers
# ============================================================================

## Domain-warp the climate inputs used for biome classification (paint.rs-local).
static func biome_warp(seeds, x: float, y: float, temp: float, moist: float, elev: float) -> Vector3:
	var w1: int = seeds.warp1
	var w2: int = seeds.warp2
	var nt: float = 0.70 * TsNoise.perlin2(w1 ^ 0xB1A1, x * 0.0022 + y * 0.0010 + 1.9, y * 0.0025 - 0.7) + 0.30 * TsNoise.perlin2(w2 ^ 0xB1A2, x * 0.0068 - y * 0.0041 - 3.4, y * 0.0057 + 2.2)
	var nm: float = 0.70 * TsNoise.perlin2(w2 ^ 0xB1B1, x * 0.0020 - y * 0.0011 + 5.2, y * 0.0024 + 1.4) + 0.30 * TsNoise.perlin2(w1 ^ 0xB1B2, x * 0.0064 + y * 0.0044 + 2.6, y * 0.0055 - 3.1)
	var ne: float = 0.70 * TsNoise.perlin2(w1 ^ 0xB1C1, x * 0.0024 + y * 0.0012 - 6.3, y * 0.0022 + 2.8) + 0.30 * TsNoise.perlin2(w2 ^ 0xB1C2, x * 0.0072 - y * 0.0048 + 4.4, y * 0.0061 - 1.7)
	return Vector3(temp + 0.024 * nt, moist + 0.024 * nm, clampf(elev + 0.020 * ne, 0.0, 1.0))


## The two strongest biomes of a blend-weight vector plus the runner-up's share of the
## pair. Returns hi | (lo << 4) and writes frac_lo (0..0.5) to out[0].
static func _top_two(weights: PackedFloat32Array, out: PackedFloat32Array) -> int:
	var hi: int = 0
	var w_hi: float = -1.0
	var lo: int = 0
	var w_lo: float = -1.0
	for k: int in 9:
		var wk: float = weights[k]
		if wk > w_hi:
			lo = hi
			w_lo = w_hi
			hi = k
			w_hi = wk
		elif wk > w_lo:
			lo = k
			w_lo = wk
	out[0] = clampf(w_lo / maxf(w_hi + w_lo, 1e-5), 0.0, 0.5)
	return hi | (lo << 4)


## Smooth stepped biome-border blend: returns hi | (lo << 4) | (step << 8) where
## mix = step / 24 (0..0.5, 12 fine steps) and writes frac_lo to out[0].
static func biome_fringe(weights: PackedFloat32Array, out: PackedFloat32Array) -> int:
	var hl: int = _top_two(weights, out)
	var frac_lo: float = out[0]
	if frac_lo <= 0.0:
		return hl
	var step: int = int(clampf(floorf(frac_lo * 24.0), 0.0, 12.0))
	return hl | (step << 8)


## Block index into ALL for (hi, lo, step): plain biome block or pre-blended block.
static func def_block(hi: int, lo: int, step: int) -> int:
	if step <= 0 or lo == hi:
		return hi
	return BLEND_BASE + ((hi * 9 + lo) * 13 + step)


# ============================================================================
# Texture / detail pixels
# ============================================================================

## Colour of a detail stamp code relative to the local ground `tone` (0..5), for the
## palette block `base` (offset into ALL).
static func code_color(base: int, code: int, tone: int) -> int:
	if code <= 6:
		var t: int = clampi(tone + code - 3, 0, 5)
		return ALL[base + t * 3]
	if code == 7:
		return ALL[base + C_DETAIL_A]
	if code == 8:
		return ALL[base + C_DETAIL_B]
	if code == 9:
		return lighten(ALL[base + 15], 0.20)
	return darken(ALL[base], 0.28)


## Sparse world-anchored detail at pixel (xi, yi), or -1 if no stamp covers it.
static func detail_pixel(base: int, style: int, xi: int, yi: int, map: DM, tone: int) -> int:
	var prob: float = DETAIL_PROB[style]
	var cx0: int = fdiv(xi - 2, 16)
	var cx1: int = fdiv(xi + 2, 16)
	var cy0: int = fdiv(yi, 16)
	var cy1: int = fdiv(yi + 4, 16)
	var cy: int = cy0
	while cy <= cy1:
		var cx: int = cx0
		while cx <= cx1:
			var lx: int = clampi(cx - map.cx0, 0, map.nx - 1)
			var ly: int = clampi(cy - map.cy0, 0, map.ny - 1)
			var idx: int = ly * map.nx + lx
			if map.rolls[idx] < prob:
				var dx: int = xi - map.axs[idx]
				var dy: int = yi - map.ays[idx]
				if dx >= -2 and dx <= 2 and dy >= -4 and dy <= 0:
					var shape: PackedInt32Array = DETAIL_SHAPES[style][map.variants[idx]]
					var i: int = 0
					while i < shape.size():
						if shape[i] == dx and shape[i + 1] == dy:
							return code_color(base, shape[i + 2], tone)
						i += 3
			cx += 1
		cy += 1
	return -1


## Procedural surface texture for every terrain material. Returns -1 when the base tone
## is already the right pick.
static func texture_pixel(base: int, style: int, seeds, xi: int, yi: int, tone: int, nf: NF) -> int:
	var tv: Vector3 = nf.tex(xi, yi)
	var a: float = tv.x
	var b: float = tv.y
	var c: float = tv.z
	var bright_dab: bool = c > 0.80 and b > 0.55
	var dark_dab: bool = c < 0.20 and b < 0.45
	var g0: int = ALL[base]
	var g3: int = ALL[base + 9]
	var g4: int = ALL[base + 12]
	var g5: int = ALL[base + 15]
	if style == 0:  # GrassTufts
		if a > 0.62 and b > 0.34:
			return _tone_c(base, tone, 1)
		if a < 0.36:
			return _tone_c(base, tone, -1)
		if b > 0.78 and c > 0.66:
			return _tone_c(base, tone, 2)
		if b < 0.32 and a < 0.5:
			return _tone_c(base, tone, -1)
		if bright_dab:
			return ALL[base + C_DETAIL_A]
		return -1
	elif style == 1:  # LeafLitter
		if a > 0.60:
			return _tone_c(base, tone, 1)
		if a < 0.38:
			return _tone_c(base, tone, -1)
		if bright_dab:
			return _tone_c(base, tone, 2)
		if b > 0.68 and c > 0.58:
			var pick: float = TsNoise.value1(seeds.stipple ^ 0x7E97, float(xi) * 0.085 + float(yi) * 0.061 + 2.4)
			return ALL[base + C_DETAIL_A] if pick > 0.0 else ALL[base + C_DETAIL_B]
		return -1
	elif style == 2:  # PineNeedles
		if b > 0.66 and c > 0.55:
			return _tone_c(base, tone, 1)
		if a < 0.40:
			return _tone_c(base, tone, -1)
		if b < 0.30:
			return _tone_c(base, tone, -2)
		if bright_dab:
			return ALL[base + C_DETAIL_A]
		return -1
	elif style == 3:  # SnowDrifts
		if a > 0.62 and b > 0.36:
			return lighten(g4, 0.35)
		if a < 0.34:
			return g3
		if bright_dab:
			return g5
		if dark_dab:
			return ALL[base + 6]
		if b > 0.64 and c > 0.55:
			return g4
		return -1
	elif style == 4:  # MarshTufts
		if a > 0.70 and b > 0.46:
			return lighten(g4, 0.18)
		if a < 0.23 and b < 0.56:
			return darken(ALL[base + 6], 0.12)
		if a > 0.58:
			return _tone_c(base, tone, 1)
		if a < 0.36:
			return _tone_c(base, tone, -1)
		if b > 0.68 and c > 0.60:
			var pick2: float = TsNoise.value1(seeds.stipple ^ 0x7E96, float(xi) * 0.10 + float(yi) * 0.07 - 2.1)
			return ALL[base + C_DETAIL_A] if pick2 > 0.0 else ALL[base + C_DETAIL_B]
		if dark_dab:
			return ALL[base + C_DETAIL_B]
		return -1
	elif style == 5:  # DryGrass
		if a > 0.70 and b > 0.46:
			return lighten(g4, 0.15)
		if a < 0.22 and b < 0.56:
			return darken(ALL[base + 3], 0.12)
		if a > 0.60:
			return _tone_c(base, tone, 1)
		if a < 0.36:
			return _tone_c(base, tone, -1)
		if bright_dab:
			return _tone_c(base, tone, 2)
		if dark_dab:
			return ALL[base + C_DETAIL_A]
		if b > 0.64:
			return _tone_c(base, tone, 1)
		if b < 0.30:
			return _tone_c(base, tone, -1)
		return -1
	elif style == 6:  # SandRipples
		if a > 0.70 and b > 0.46:
			return lighten(g4, 0.15)
		if a < 0.22 and b < 0.56:
			return darken(ALL[base + 3], 0.12)
		var ripple: float = sin(float(xi) * 0.52 + float(yi) * 0.24 + a * 7.5) * 0.5 + 0.5
		if ripple > 0.74 and b > 0.42:
			return _tone_c(base, tone, 1)
		if ripple < 0.26 and b > 0.44:
			return _tone_c(base, tone, -1)
		if c > 0.80 and b > 0.54:
			return _tone_c(base, tone, 1)
		if dark_dab:
			return ALL[base + C_DETAIL_B]
		return -1
	elif style == 7:  # JungleTufts
		if a > 0.56:
			return _tone_c(base, tone, 1)
		if a < 0.34:
			return _tone_c(base, tone, -1)
		if bright_dab:
			return ALL[base + C_DETAIL_A]
		if b > 0.62 and c > 0.50:
			return _tone_c(base, tone, 2)
		if b < 0.30:
			return _tone_c(base, tone, -1)
		return -1
	else:  # RockLichen
		if a > 0.60:
			return _tone_c(base, tone, 1)
		if a < 0.38:
			return _tone_c(base, tone, -1)
		if bright_dab:
			return ALL[base + C_DETAIL_A]
		if b > 0.70 and c > 0.62:
			return _tone_c(base, tone, -1)
		if dark_dab:
			return ALL[base + C_DETAIL_B]
		return -1


## One palette step around the local tone; beyond the ramp's ends lighten/darken the end.
static func _tone_c(base: int, tone: int, off: int) -> int:
	var k: int = tone + off
	if k < 0:
		return darken(ALL[base], float(-k) * 0.12)
	if k > 5:
		return lighten(ALL[base + 15], float(k - 5) * 0.14)
	return ALL[base + k * 3]


## Calm surface for soft-slope hills; -1 when none.
static func soft_texture_pixel(base: int, xi: int, yi: int, tone: int, nf: NF, seeds, edge: float) -> int:
	var x: float = float(xi)
	var y: float = float(yi)
	var tv: Vector3 = nf.tex(xi, yi)
	var big: float = TsNoise.perlin2(seeds.pat1 ^ 0x50F1, x * 0.022 + 2.1, y * 0.020 - 1.3)
	var med: float = TsNoise.perlin2(seeds.pat2 ^ 0x50F2, x * 0.050 - 4.2, y * 0.046 + 3.3)
	var fine: float = TsNoise.value1(seeds.stipple ^ 0x50F3, x * 0.14 + y * 0.17 + 1.3)
	var sparse: float = 0.04 + 0.24 * edge
	if big > 0.50 - 1.8 * sparse and med > 0.32:
		return _tone_c(base, tone, 1)
	if big < -0.56 + 0.8 * sparse and med < -0.16:
		return _tone_c(base, tone, -1)
	if med > 0.66 and fine > 0.74:
		return _tone_c(base, tone, 1)
	if tv.z > 0.90 and tv.y > 0.64:
		return ALL[base + C_DETAIL_A]
	return -1


## Worn dirt/gravel trail path colour at a ground pixel, or -1 when off the trail.
## `td` is the exact trail-centreline distance (px); `shadow` the cliff cast shadow 0..2.
static func path_pixel(base: int, seeds, nf: NF, xi: int, yi: int, td: float, shadow: int) -> int:
	var xf: float = float(xi)
	var yf: float = float(yi)
	var ttx: int = seeds.trail_tex
	var half: float = TsTerrain.TRAIL_CORE_HALF - 0.3 + 0.7 * TsNoise.value1(ttx, xf * 0.041 + yf * 0.032 + 1.7) + 0.4 * TsNoise.value1(ttx ^ 0x33, xf * 0.13 - yf * 0.11 - 3.1)
	var reach: float = half + TsTerrain.TRAIL_EDGE + 0.8
	if td > reach:
		return -1
	var tv: Vector3 = nf.tex(xi, yi)
	var t8: float = tv.x
	var t4: float = tv.y
	var t2: float = tv.z
	var core: bool = td <= half
	if not core:
		var e: float = (td - half) / (reach - half)
		var clump: float = 0.60 * t4 + 0.40 * t8
		if clump < 0.30 + 0.64 * e:
			return -1
	var rp_hi: int = ALL[base + C_RAMP_HI]
	var rp_mid: int = ALL[base + C_RAMP_MID]
	var rp_shadow: int = ALL[base + C_RAMP_SHADOW]
	var v: float = 0.62 * t4 + 0.38 * t8
	var col: int
	if v < 0.22:
		col = rp_shadow
	elif v > 0.84:
		col = rp_hi
	else:
		col = rp_mid
	if td > half - 1.0 and v < 0.52:
		col = rp_shadow
	if t2 > 0.80 and t4 > 0.54:
		col = rp_hi
	elif t2 < 0.18 and t4 < 0.46:
		col = ALL[base + C_RAMP_EDGE]
	if not core:
		col = rp_shadow if v < 0.58 else rp_mid
	if shadow > 0:
		col = darken(col, 0.24 if shadow >= 2 else 0.12)
	return col


# ============================================================================
# Water / shore pixels
# ============================================================================

## World-space Voronoi cellular caustic edge strength (0..1, mirrors water_pixel.wesl).
static func caustic_edge(x: float, y: float) -> float:
	var sx: float = x * 0.082
	var sy: float = y * 0.082
	var ix: int = floori(sx)
	var iy: int = floori(sy)
	var fx: float = sx - float(ix)
	var fy: float = sy - float(iy)
	var f1: float = 9.0
	var f2: float = 9.0
	for oy: int in range(-1, 2):
		for ox: int in range(-1, 2):
			var h: int = TsHash.hash2(0xCA0571C5, ix + ox, iy + oy)
			var px: float = float(ox) + 0.18 + float(h & 255) / 255.0 * 0.64
			var py: float = float(oy) + 0.18 + float((h >> 8) & 255) / 255.0 * 0.64
			var dx: float = px - fx
			var dy: float = py - fy
			var d: float = sqrt(dx * dx + dy * dy)
			if d < f1:
				f2 = f1
				f1 = d
			elif d < f2:
				f2 = d
	return clampf(1.0 - clampf((f2 - f1) * 5.2, 0.0, 1.0), 0.0, 1.0)


static func _water_pal(swamp: bool, alpine: bool) -> PackedInt32Array:
	if swamp:
		return PackedInt32Array([SW_SHOAL, SW_SHALLOW, SW_MID, SW_DEEP, SW_ABYSS])
	if alpine:
		return PackedInt32Array([T_SHOAL, T_SHALLOW, T_MID, T_DEEP, W_DEEP])
	return PackedInt32Array([W_SHOAL, W_SHALLOW, W_MID, W_DEEP, W_ABYSS])


## Crisp 5-band stepped water pixel (coastal sea / lake / inland pool).
static func river_or_sea_pixel(seeds, xi: int, yi: int, depth: float, kind: int, inland_lily: bool, swamp: bool, dither: float) -> int:
	var pal: PackedInt32Array = _water_pal(swamp, false)
	var foam: int = SW_FOAM if swamp else W_FOAM
	if depth < 0.036:
		return foam
	var d_eff: float = clampf(depth + (dither - 0.5) * 0.038, 0.0, 1.0)
	var band: int
	if d_eff < 0.14:
		band = 0
	elif d_eff < 0.32:
		band = 1
	elif d_eff < 0.54:
		band = 2
	elif d_eff < 0.78:
		band = 3
	else:
		band = 4
	if not swamp and depth < 0.42 and caustic_edge(float(xi), float(yi)) > 0.62:
		band = maxi(band - 1, 0)
	var col: int = pal[band]
	var dc: int = seeds.detail_cell
	if depth < 0.28:
		var bed_seed: int = dc ^ 0xBED50001
		var b: int = TsWaterBeds.pixel(bed_seed, kind, float(xi), float(yi), maxf(depth, 0.08))
		var bed_mix: float = clampf((1.0 - depth / 0.28) * 0.24, 0.0, 0.24)
		col = mix_rgb(col, b, bed_mix)
	if inland_lily and depth > 0.14 and depth < 0.78:
		var lx: int = xi >> 4
		var ly: int = yi >> 4
		var h: int = TsHash.hash2(dc ^ 0x1117, lx, ly)
		var chance: int = 32 if swamp else 10
		if (h & 255) < chance:
			var cx: int = lx * 16 + 4 + ((h >> 8) & 7)
			var cy: int = ly * 16 + 4 + ((h >> 16) & 7)
			var dx: int = xi - cx
			var dy: int = yi - cy
			var d2: int = dx * dx + dy * dy
			if d2 <= 9 and not (dx >= 1 and dy == 0):
				if d2 >= 5:
					return 34 | (82 << 8) | (48 << 16)
				if ((h >> 24) & 7) == 0 and dx == -1 and dy == -1:
					return 246 | (156 << 8) | (186 << 16)
				return (116 | (192 << 8) | (88 << 16)) if (dx <= 0 and dy <= 0) else (74 | (146 << 8) | (70 << 16))
	return col


## Flowing river water pixel. `s` is the sample (fields elev, river, half_w, rdist, flow_x, flow_y).
static func river_water_pixel(seeds, biome: int, xi: int, yi: int, s: TsSample, dither: float, nf: NF, plunge: bool, coastal: float) -> int:
	var swap: bool = biome == 4
	var alpine: bool = s.elev >= 0.46
	var pal: PackedInt32Array = _water_pal(swap, alpine)
	var foam: int = SW_FOAM if swap else (T_FOAM if alpine else W_FOAM)
	var n: float = clampf(s.river, 0.0, 0.94)
	var hw: float = maxf(s.half_w, 0.5)
	var depth: float = clampf(clampf(1.0 - n / 0.94, 0.0, 1.0) * (1.0 - 0.72 * coastal), 0.0, 1.0)
	var d_in: float = maxf((0.94 - n) * hw, 0.0)
	var fx: float = s.flow_x
	var fy: float = s.flow_y
	var u: float = float(xi) * fx + float(yi) * fy
	var w: float = -float(xi) * fy + float(yi) * fx
	var tv: Vector3 = nf.tex(xi, yi)
	var t8: float = tv.x
	var t4: float = tv.y
	var dc: int = seeds.detail_cell
	var rw: int = seeds.river_warp
	if plunge:
		var puff: float = 0.58 * t8 + 0.42 * TsNoise.value1(dc ^ 0xF0A3, u * 0.22 + w * 0.19)
		if puff > 0.48 or (t4 > 0.62 and t8 > 0.36) or depth < 0.32:
			return (246 | (254 << 8) | (255 << 16)) if (puff > 0.72 or t8 > 0.74) else foam
	if d_in < 1.55 + 0.7 * t4:
		return foam
	var streak: float = 0.62 * TsNoise.value1(rw ^ 0x51, u * 0.024 - w * 0.050 + 3.0) + 0.38 * TsNoise.value1(rw ^ 0x52, u * 0.068 + w * 0.115 - 1.7)
	var d_eff: float = clampf(depth + (dither - 0.5) * 0.075, 0.0, 1.0)
	if streak > 0.63 and n < 0.86:
		d_eff = clampf(d_eff - 0.10, 0.0, 1.0)
	elif streak < 0.35:
		d_eff = clampf(d_eff + 0.10, 0.0, 1.0)
	var band: int
	if d_eff < 0.18:
		band = 0
	elif d_eff < 0.40:
		band = 1
	elif d_eff < 0.64:
		band = 2
	elif d_eff < 0.88:
		band = 3
	else:
		band = 4
	if not swap and (hw < 7.5 or s.elev > 0.34) and n < 0.82:
		var rf: float = TsNoise.value1(rw ^ 0x5F, u * 0.105 + w * 0.26)
		if rf > 0.58 and dither > 0.32 and band <= 2:
			return (244 | (253 << 8) | (255 << 16)) if dither > 0.70 else pal[0]
	if band >= 1 and band <= 3 and TsNoise.value1(rw ^ 0x33, u * 0.032 - w * 0.066 + 1.0) > 0.665:
		band -= 1
	var col: int = pal[band]
	if hw >= 16.0 and n < 0.36 and streak < 0.52 and t8 < 0.55 and band >= 3:
		col = lighten(pal[band], 0.07)
	if depth < 0.26:
		var kind: int = _river_bed_kind(biome, depth)
		var b: int = TsWaterBeds.pixel(dc ^ 0xBED50001, kind, float(xi), float(yi), maxf(depth, 0.08))
		col = mix_rgb(col, b, clampf((1.0 - depth / 0.26) * 0.22, 0.0, 0.22))
	if not plunge and coastal < 0.35 and depth > 0.20 and depth < 0.80 and streak < 0.55:
		var lx: int = xi >> 4
		var ly: int = yi >> 4
		var h: int = TsHash.hash2(dc ^ 0x1117, lx, ly)
		var chance: int = 21 if swap else 7
		if (h & 255) < chance:
			var cx: int = lx * 16 + 4 + ((h >> 8) & 7)
			var cy: int = ly * 16 + 4 + ((h >> 16) & 7)
			var dx: int = xi - cx
			var dy: int = yi - cy
			var d2: int = dx * dx + dy * dy
			if d2 <= 9 and not (dx >= 1 and dy == 0):
				if d2 >= 5:
					return 34 | (82 << 8) | (48 << 16)
				if ((h >> 24) & 7) == 0 and dx == -1 and dy == -1:
					return 246 | (156 << 8) | (186 << 16)
				return (116 | (192 << 8) | (88 << 16)) if (dx <= 0 and dy <= 0) else (74 | (146 << 8) | (70 << 16))
	return col


## Layered river bank beside the waterline; -1 beyond the bank.
static func river_bank_pixel(seeds, base: int, biome: int, s: TsSample, xi: int, yi: int, nf: NF) -> int:
	var hw: float = s.half_w
	if hw < 0.35:
		return -1
	var d: float = s.rdist - 0.94 * hw
	if d < 0.0 or d > 16.0 * clampf(hw / 13.0, 0.22, 1.35) + 2.0:
		return -1
	var tv: Vector3 = nf.tex(xi, yi)
	var a: float = tv.x
	var b: float = tv.y
	var c: float = tv.z
	var rp_hi: int = ALL[base + C_RAMP_HI]
	var rp_mid: int = ALL[base + C_RAMP_MID]
	var rp_shadow: int = ALL[base + C_RAMP_SHADOW]
	var cp_lip_hi: int = ALL[base + C_CLIFF_LIP_HI]
	var u: float = float(xi) * s.flow_x + float(yi) * s.flow_y
	var rw: int = seeds.river_warp
	var bar: float = 0.62 * TsNoise.value1(rw ^ 0xB0, u * 0.016 + 2.0) + 0.38 * a
	var sandy: bool = biome == 6 or biome == 5 or biome == 4
	var cold: bool = biome == 3 or biome == 2
	var mossy: bool = biome == 0 or biome == 1 or biome == 7 or biome == 4
	var coastal: float = TsNoise.smoothstep((s.coast + 0.12) / 0.12)
	var scale: float = clampf(hw / 13.0, 0.22, 1.35)
	var wet_w: float = 0.75 + 0.55 * b * (0.4 + 0.6 * scale)
	var bar_w: float = scale * (1.0 + 0.30 * coastal) * (2.1 + 1.8 * b + (1.6 if sandy else 0.0) + 4.5 * TsNoise.smoothstep((bar - 0.55) / 0.25))
	var damp_w: float = scale * (2.2 + 1.6 * c) * (1.0 - 0.30 * coastal)
	if d < wet_w:
		return darken(rp_shadow, 0.08 if cold else 0.20)
	if d < wet_w + bar_w:
		var lt: float = (d - wet_w) / bar_w
		var col: int
		if lt < 0.34:
			col = darken(rp_mid, 0.04 if cold else 0.12)
		elif lt > 0.72:
			col = lighten(rp_mid, 0.08)
		else:
			col = rp_mid
		var pebble: float = 0.55 * c + 0.45 * b
		if pebble > 0.78 - 0.08 * coastal:
			col = darken(rp_shadow, 0.05)
		elif pebble < 0.22:
			col = lighten(rp_hi, 0.10)
		elif c > 0.74:
			col = mix_rgb(col, rp_hi, 0.5)
		if cold and b > 0.56:
			col = lighten(cp_lip_hi, 0.05) if c > 0.46 else cp_lip_hi
		if sandy and bar > 0.64 and lt > 0.28:
			col = mix_rgb(col, ALL[base + 12], 0.45)
		return col
	if d < wet_w + bar_w + damp_w:
		var lt2: float = (d - wet_w - bar_w) / damp_w
		var bcol: int
		if mossy and b > 0.42:
			bcol = mix_rgb(darken(rp_shadow, 0.06), ALL[base + 3], 0.50)
		else:
			bcol = mix_rgb(rp_shadow, ALL[base + 3], 0.38)
		if lt2 < 0.55:
			return bcol
		return mix_rgb(bcol, ALL[base + 9], 0.35)
	return -1


## Golden beach / snow shore / marsh mud shoreline palette: [dry hi, dry mid, wet, rim].
static func beach_palette(biome: int) -> PackedInt32Array:
	if biome == 3 or biome == 2:
		return PackedInt32Array([216 | (214 << 8) | (206 << 16), 184 | (182 << 8) | (174 << 16), 136 | (138 << 8) | (138 << 16), 84 | (86 << 8) | (94 << 16)])
	if biome == 4:
		return PackedInt32Array([96 | (112 << 8) | (70 << 16), 78 | (72 << 8) | (52 << 16), 56 | (46 << 8) | (36 << 16), 34 | (28 << 8) | (24 << 16)])
	return PackedInt32Array([242 | (214 << 8) | (152 << 16), 212 | (178 << 8) | (118 << 16), 154 | (122 << 8) | (82 << 16), 104 | (80 << 8) | (56 << 16)])


## Delta island sitting mid-mouth of a major river, or -1.
static func mouth_bar_pixel(seeds, biome: int, xi: int, yi: int, s: TsSample, nf: NF) -> int:
	var hw: float = s.half_w
	if hw < 32.0 or s.river > 0.9 or s.coast <= 0.0:
		return -1
	var rw: int = seeds.river_warp
	var u: float = float(xi) * s.flow_x + float(yi) * s.flow_y
	var wob: float = TsNoise.value1(rw ^ 0xBA21, u * 0.010 + 2.0)
	var c_mid: float = 0.050 + 0.018 * wob
	var span: float = 0.015 + 0.013 * TsNoise.value1(rw ^ 0xBA22, u * 0.014 + 5.0)
	var dc: float = (s.coast - c_mid) / span
	if absf(dc) >= 1.0:
		return -1
	var rr: float = s.rdist / hw
	var half: float = 0.34 + 0.12 * TsNoise.value1(rw ^ 0xBA23, u * 0.021 + 7.0)
	var ir: float = maxf(half * sqrt(1.0 - dc * dc), 0.06)
	if rr >= ir:
		return -1
	var tv: Vector3 = nf.tex(xi, yi)
	var t4: float = tv.y
	var t2: float = tv.z
	var pebble: float = 0.55 * t2 + 0.45 * t4
	var cold: bool = biome == 3 or biome == 2
	var swamp: bool = biome == 4
	var wet: bool = rr / ir > 0.74 or absf(dc) > 0.78 or TsNoise.value1(rw ^ 0xBA25, float(xi) * 0.13 + float(yi) * 0.09) > 0.72
	if wet:
		if cold:
			return 126 | (128 << 8) | (132 << 16)
		if swamp:
			return 70 | (66 << 8) | (46 << 16)
		return BAR_WET
	var hi: int
	var mid: int
	if cold:
		hi = 236 | (234 << 8) | (228 << 16)
		mid = 198 | (196 << 8) | (190 << 16)
	elif swamp:
		hi = 176 | (160 << 8) | (98 << 16)
		mid = 142 | (128 << 8) | (76 << 16)
	else:
		hi = BAR_HI
		mid = BAR_MID
	var lt: float = TsNoise.value1(rw ^ 0xBA26, float(xi) * 0.08 + float(yi) * 0.11 + 1.0)
	var col: int
	if pebble < 0.24:
		col = (140 | (142 << 8) | (148 << 16)) if cold else BAR_PEBBLE
	elif pebble > 0.78:
		col = darken(mid, 0.14)
	elif lt > 0.62:
		col = hi
	else:
		col = mid
	if not cold and not swamp and rr < ir * 0.62 and absf(dc) < 0.55 and t4 > 0.52 and TsNoise.value1(rw ^ 0xBA27, u * 0.33 + 4.0) > 0.58:
		col = BAR_GRASS if pebble > 0.52 else BAR_GRASS_D
	return col


## Mouth water where the river channel overlaps open sea.
static func mouth_sea_pixel(seeds, biome: int, xi: int, yi: int, s: TsSample, dither: float, nf: NF, plunge: bool) -> int:
	var swap: bool = biome == 4
	var pal: PackedInt32Array = _water_pal(swap, false)
	var foam: int = SW_FOAM if swap else W_FOAM
	var hw: float = maxf(s.half_w, 1.0)
	var n: float = clampf(s.river, 0.0, 1.1)
	var d_in: float = maxf(0.94 * hw - s.rdist, 0.0)
	var depth_sea: float = clampf(s.coast * 4.2, 0.0, 1.0)
	var core: float = TsNoise.smoothstep((1.0 - n) / 0.30)
	var far: float = TsNoise.smoothstep((s.coast - 0.05) / 0.16)
	var est: float = clampf(0.075 + 0.20 * (1.0 - minf(n, 0.92)), 0.07, 0.30)
	var depth: float = depth_sea + (est - depth_sea) * core * (1.0 - far * 0.55)
	var u: float = float(xi) * s.flow_x + float(yi) * s.flow_y
	var w: float = -float(xi) * s.flow_y + float(yi) * s.flow_x
	var tv: Vector3 = nf.tex(xi, yi)
	var t8: float = tv.x
	var t4: float = tv.y
	var dc: int = seeds.detail_cell
	var rw: int = seeds.river_warp
	var collar: float = 1.0 - TsNoise.smoothstep((s.coast - 0.008) / 0.045)
	if s.river < 0.94 and d_in < (1.35 + 0.65 * t4) * collar:
		return foam
	var streak: float = 0.62 * TsNoise.value1(rw ^ 0x51, u * 0.024 - w * 0.050 + 3.0) + 0.38 * TsNoise.value1(rw ^ 0x52, u * 0.068 + w * 0.115 - 1.7)
	var plume: float = core * (1.0 - far * 0.72) * TsNoise.smoothstep((streak - 0.28) / 0.36)
	var d_eff: float = clampf(depth + (dither - 0.5) * 0.075 - 0.085 * plume, 0.0, 1.0)
	if streak > 0.63 and n < 0.80:
		d_eff = clampf(d_eff - 0.09 * (1.0 - far), 0.0, 1.0)
	elif streak < 0.35:
		d_eff = clampf(d_eff + 0.09 * (1.0 - far), 0.0, 1.0)
	var band: int
	if d_eff < 0.18:
		band = 0
	elif d_eff < 0.40:
		band = 1
	elif d_eff < 0.64:
		band = 2
	elif d_eff < 0.88:
		band = 3
	else:
		band = 4
	if s.river < 0.85 and far < 0.6 and TsNoise.value1(rw ^ 0x5F, u * 0.105 + w * 0.26) > 0.68 and dither > 0.36 and band <= 2:
		return (244 | (253 << 8) | (255 << 16)) if dither > 0.74 else pal[0]
	var col: int = pal[band]
	if depth < 0.26 and s.river < 0.9:
		var kind: int = _coast_bed_kind(biome, depth)
		var b: int = TsWaterBeds.pixel(dc ^ 0xBED50003, kind, float(xi), float(yi), maxf(depth, 0.08))
		col = mix_rgb(col, b, clampf((1.0 - depth / 0.26) * 0.22, 0.0, 0.22))
	if plunge and s.river < 0.9 and s.coast < 0.18:
		var puff: float = 0.58 * t8 + 0.42 * TsNoise.value1(dc ^ 0xF0A3, u * 0.22 + w * 0.19)
		if puff > 0.50 or (t4 > 0.64 and t8 > 0.38):
			return MOUTH_FOAM if (puff > 0.74 or t8 > 0.78) else foam
	return col


static func _coast_bed_kind(biome: int, depth: float) -> int:
	if biome == 4:
		return 4  # SwampBed
	if biome == 3:
		return 3 if depth < 0.24 else 13  # TarnBed / FrozenLakeBed
	if biome == 2:
		return 3
	return 6 if depth < 0.28 else 7  # BeachShore / OceanSeabed


static func _river_bed_kind(biome: int, depth: float) -> int:
	if biome == 7:
		return 9  # CenoteFloor
	if biome == 3 or biome == 2:
		return 3  # TarnBed
	if biome == 4:
		return 4  # SwampBed
	if biome == 6:
		return 10  # OasisBed
	return 1 if depth < 0.22 else 0  # Creekbed / Riverbed


# ============================================================================
# Waterfall pixel
# ============================================================================

## Vertical whitewater waterfall pixel down a south-facing cliff wall where a river
## cuts across the lip. `v` is 1-based from the wall top row, `h` the wall height.
static func waterfall_pixel(seeds, x: int, v: int, h: int, river_norm: float) -> int:
	var edge: float = TsNoise.smoothstep((river_norm - 0.72) / 0.20)
	var core: float = 1.0 - TsNoise.smoothstep(river_norm / 0.42)
	if v == 1:
		return 246 | (253 << 8) | (255 << 16)
	var xf: float = float(x)
	var vf: float = float(v)
	var lip: int = seeds.lip
	var strata: int = seeds.strata
	var wob: float = 1.5 * TsNoise.value1(lip ^ 0x77, vf * 0.05 + 1.0) * minf(vf * 0.02, 1.0)
	var lane_f: float = (xf + wob) / 2.7
	var lane: int = floori(lane_f)
	var lf: float = lane_f - float(lane)
	var lane_tone: float = TsHash.hash01(strata ^ 0x0FF0, lane, 3)
	var pulse: float = TsNoise.value1(strata ^ 0x33, vf * 0.17 + float(lane) * 0.71 + 2.0)
	var bright: float = lane_tone * 0.62 + (pulse * 0.5 + 0.5) * 0.38
	if lf < 0.28:
		bright += 0.07
	elif lf > 0.78:
		bright -= 0.08
	if v <= 3:
		var cap: float = TsNoise.value1(lip ^ 0x71, xf * 0.33 + vf * 0.21 + 1.5)
		if river_norm > 0.82:
			return 150 | (208 << 8) | (230 << 16)
		if (cap > 0.18 and bright > 0.40) or core > 0.55:
			return 240 | (251 << 8) | (255 << 16)
		return 150 | (218 << 8) | (244 << 16)
	if v >= h - 4:
		var mist: float = 0.55 * (0.5 + 0.5 * TsNoise.value1(strata ^ 0xFA12, xf * 0.41 + vf * 0.73)) + 0.45 * (0.5 + 0.5 * TsNoise.value1(lip ^ 0xFA13, xf * 0.19 - vf * 0.27 + 2.0))
		if v >= h - 1 or mist > 0.42:
			return (248 | (254 << 8) | (255 << 16)) if mist > 0.72 else (216 | (240 << 8) | (250 << 16))
		return 150 | (212 << 8) | (238 << 16)
	if edge > 0.55:
		if river_norm > 0.88:
			if lf < 0.30 and bright > 0.42:
				return 76 | (136 << 8) | (168 << 16)
			return 38 | (58 << 8) | (78 << 16)
		if bright > 0.46:
			return 112 | (176 << 8) | (212 << 16)
		return 52 | (118 << 8) | (164 << 16)
	if core > 0.45:
		if bright > 0.58:
			return 240 | (251 << 8) | (255 << 16)
		if bright > 0.38:
			return 168 | (226 << 8) | (246 << 16)
		return 92 | (180 << 8) | (226 << 16)
	if bright > 0.66:
		return 232 | (248 << 8) | (255 << 16)
	if bright > 0.42:
		return 128 | (206 << 8) | (238 << 16)
	if river_norm < 0.55:
		return 74 | (164 << 8) | (214 << 16)
	return 50 | (128 << 8) | (190 << 16)


# ============================================================================
# Cliff wall pixels
# ============================================================================

## Hanging-cap thickness of a wall column (rows), shared by both cliff styles.
static func wall_lip_th(seeds, lmin: int, lmax: int, x: int, h: int) -> int:
	var lip: int = seeds.lip
	var lv: float = TsNoise.value1(lip, float(x) * 0.085 + 0.9) * 0.5 + 0.5
	var lip_th: int = lmin + mini(int(lv * float(lmax - lmin + 1)), lmax - lmin)
	var drip: float = TsNoise.value1(lip ^ 0x77, float(x) * 0.27 + 2.0)
	if drip > 0.58:
		lip_th += 1
	if TsNoise.value1(lip ^ 0xAA55, float(x) * 0.13 - 4.0) > 0.78:
		lip_th += 2
	return mini(lip_th, maxi(h - 5, 2))


## One pixel of a chunky boulder cliff wall: `v` 1-based from the wall top, `h` total wall
## height, `x` world column. `base` = palette block offset in ALL; `biome` = dominant biome.
static func wall_pixel(seeds, base: int, biome: int, x: int, v: int, h: int, lip_end: int) -> int:
	var cp_hi: int = ALL[base + C_CLIFF_HI]
	var cp_mid: int = ALL[base + C_CLIFF_MID]
	var cp_shadow: int = ALL[base + C_CLIFF_SHADOW]
	var cp_deep: int = ALL[base + C_CLIFF_DEEP]
	var cp_outline: int = ALL[base + C_CLIFF_OUTLINE]
	var cp_lip_hi: int = ALL[base + C_CLIFF_LIP_HI]
	if h < 3:
		return cp_outline
	if v == 1:
		return lighten(cp_lip_hi, 0.12)
	if v <= lip_end:
		if v == 2:
			return cp_lip_hi
		if v == lip_end:
			return ALL[base + C_CLIFF_LIP_SHADOW]
		return ALL[base + C_CLIFF_LIP_MID]
	if v == lip_end + 1:
		return cp_outline
	if v >= h:
		return cp_outline
	var face_top: int = lip_end + 2
	var face_bot: int = h - 1
	var fy: int = maxi(v - face_top, 0)
	var face_h: int = maxi(face_bot - face_top + 1, 1)
	var strata: int = seeds.strata
	var crack: int = seeds.crack
	# Wavy staggered courses of chunky, organic boulders.
	var wave: float = 1.6 * TsNoise.value1(strata, float(x) * 0.075 + 3.0) + 0.7 * TsNoise.value1(strata ^ 0x77, float(x) * 0.19 - 5.0)
	var ch: float = 7.6
	var q: float = float(fy) + wave
	var ci: int = floori(q / ch)
	var cy: float = q - float(ci) * ch
	var bw: float = 10.5 + 5.5 * TsHash.hash01(strata ^ 0x2468, ci, 3)
	var off: float = TsHash.hash01(strata ^ 0x1234, ci, 7) * bw
	var bxf: float = (float(x) + off) / bw
	var bi: int = floori(bxf)
	var cxf: float = (bxf - float(bi)) * bw
	var hb: int = TsHash.hash2(strata ^ 0xB4, ci, bi)
	var corner_tl: bool = cy < 1.8 and cxf < 1.8
	var corner_tr: bool = cy < 1.8 and cxf > bw - 1.8
	var corner_bl: bool = cy > ch - 1.8 and cxf < 1.8
	var corner_br: bool = cy > ch - 1.8 and cxf > bw - 1.8
	if biome == 3 and ((cy < 0.9 and cxf >= 0.9 and cxf <= bw - 0.9) or corner_tl or corner_tr) and TsHash.hash01(crack ^ 0x5A0, bi, ci) > 0.42:
		return cp_lip_hi
	if cy < 0.9 or cxf < 0.9 or corner_tl or corner_tr or corner_bl or corner_br:
		return cp_deep
	var ti: int
	var hb15: int = hb & 15
	if hb15 <= 4:
		ti = 0
	elif hb15 <= 11:
		ti = 1
	else:
		ti = 2
	if cy < 2.2:
		ti -= 1
	elif cy > ch - 1.9:
		ti += 1
	if cxf < 2.1:
		ti -= 1
	elif cxf > bw - 1.9:
		ti += 1
	if bw > 10.0 and ((hb >> 8) & 7) == 0 and absf(cxf - bw * 0.52) < 0.55 and cy > 2.2 and cy < ch - 1.4:
		return cp_deep
	var rel: float = float(fy) / float(face_h)
	if fy == 0 and face_h >= 4:
		ti -= 1
	if rel > 0.76:
		ti += 1
	if rel > 0.91:
		ti += 1
	var g: float = 0.62 * TsNoise.value1(crack ^ 0x99, float(x) * 0.20 + float(v) * 0.13 + 1.0) + 0.38 * TsNoise.value1(crack ^ 0x9A, float(x) * 0.52 - float(v) * 0.31 - 2.0)
	if g < -0.62:
		ti += 1
	elif g > 0.58:
		ti -= 1
	if g > 0.80:
		return lighten(ALL[base + C_CLIFF_ACCENT], 0.05)
	if ti <= -2:
		return lighten(cp_hi, 0.14)
	if ti == -1:
		return lighten(cp_hi, 0.06)
	if ti == 0:
		return cp_hi
	if ti == 1:
		return cp_mid
	if ti == 2:
		return mix_rgb(cp_mid, cp_shadow, 0.48)
	if ti == 3:
		return cp_shadow
	return darken(cp_shadow, 0.16)


## One pixel of a smooth-cliff face (sculpted rock, no boulder blocks).
static func smooth_wall_pixel(seeds, base: int, biome: int, x: int, row: int, v: int, h: int, lip_end: int) -> int:
	var cp_hi: int = ALL[base + C_CLIFF_HI]
	var cp_mid: int = ALL[base + C_CLIFF_MID]
	var cp_shadow: int = ALL[base + C_CLIFF_SHADOW]
	var cp_deep: int = ALL[base + C_CLIFF_DEEP]
	var cp_outline: int = ALL[base + C_CLIFF_OUTLINE]
	var cp_lip_hi: int = ALL[base + C_CLIFF_LIP_HI]
	var cp_accent: int = ALL[base + C_CLIFF_ACCENT]
	if h < 3:
		return cp_outline
	if v == 1:
		return lighten(cp_lip_hi, 0.12)
	if v <= lip_end:
		if v == 2:
			return cp_lip_hi
		if v == lip_end:
			return ALL[base + C_CLIFF_LIP_SHADOW]
		return ALL[base + C_CLIFF_LIP_MID]
	if v == lip_end + 1 or v >= h:
		return cp_outline
	var face_top: int = lip_end + 2
	var face_bot: int = h - 1
	var fy: int = maxi(v - face_top, 0)
	var face_h: int = maxi(face_bot - face_top + 1, 1)
	var rel: float = float(fy) / float(face_h)
	var xf: float = float(x)
	var rf: float = float(row)
	var lip: int = seeds.lip
	var strata: int = seeds.strata
	var crack: int = seeds.crack
	var alpine: bool = biome == 3
	if alpine:
		var cap: float = 2.0 + 3.2 * TsNoise.value1(lip ^ 0x5A, xf * 0.07 + 2.0) + 2.0 * TsNoise.value1(lip ^ 0x5B, xf * 0.21 - 1.0)
		if float(fy) < cap:
			if float(fy) + 0.5 < cap * 0.55:
				return lighten(cp_lip_hi, 0.08)
			return cp_lip_hi
	var wave: float = 3.6 * TsNoise.value1(strata, xf * 0.018 + 3.0) + 1.7 * TsNoise.value1(strata ^ 0x77, xf * 0.052 - 5.0) + 0.7 * TsNoise.value1(strata ^ 0x33, xf * 0.17 + 1.0)
	var band_h: float = 14.0
	var u: float = (rf + wave) / band_h
	var bi: int = floori(u)
	var lf: float = u - float(bi)
	var facet: float = TsNoise.perlin2(crack, xf * 0.0125 + 2.0, rf * 0.0185 - 1.0)
	var drift: float = TsNoise.value1(crack ^ 0x55, xf * 0.0105 + u * 0.21 + 4.0) * 0.65 + 0.35 * TsHash.hash01(strata ^ 0x5E, bi, (x >> 5) + 17)
	var lvl: float = 1.32 + 2.1 * (0.5 - drift) - 1.7 * facet + 1.5 * (rel - 0.34)
	if lf < 0.14:
		lvl -= 0.9
	elif lf > 0.86:
		lvl += 0.85
	if float(fy) < 2.0 + 1.2 * TsNoise.value1(lip ^ 0x3A, xf * 0.10 + 1.0):
		lvl -= 1.0
	if alpine and lf < 0.15 and rel < 0.62:
		var sn: float = TsNoise.value1(crack ^ 0x71, xf * 0.045 + u * 0.33 + 2.0)
		if sn > 0.55:
			return cp_lip_hi
	var tone: int
	if lvl < 0.55:
		tone = 0
	elif lvl < 1.55:
		tone = 1
	elif lvl < 2.55:
		tone = 2
	else:
		tone = 3
	var ck: float = TsNoise.perlin2(crack ^ 0x99, xf * 0.0084 + 4.0, rf * 0.0165 - 2.0)
	if absf(ck) < 0.008 and tone < 3 and TsNoise.value1(crack ^ 0x4D, xf * 0.019 + rf * 0.027 + 5.0) > 0.42:
		return cp_outline if absf(ck) < 0.0035 else cp_deep
	var vn: float = TsNoise.perlin2(crack ^ 0x2B, xf * 0.013 + 9.0, rf * 0.021 + 3.0)
	if absf(vn) < 0.011 and lf > 0.2 and lf < 0.82 and rel < 0.80:
		return lighten(cp_hi, 0.10)
	var g: float = 0.60 * TsNoise.value1(crack ^ 0x3C, xf * 0.23 + rf * 0.17 + 1.4) + 0.40 * TsNoise.value1(crack ^ 0x3D, xf * 0.55 - rf * 0.31 - 2.2)
	if g > 0.78:
		return lighten(cp_accent, 0.04)
	elif g < -0.70 and tone < 3:
		tone += 1
	if tone == 0:
		return lighten(cp_hi, 0.06)
	if tone == 1:
		return cp_mid
	if tone == 2:
		return cp_shadow
	return cp_deep


# ============================================================================
# Wall run planner
# ============================================================================

## Cliff wall runs of one scanned column from heights `zs` and projected rows `rows`.
## Returns a flat PackedInt32Array of 4 ints per run: [i0, i1, top_row, base_row].
static func find_wall_runs(zs: PackedFloat32Array, rows: PackedInt32Array, k_max: int) -> PackedInt32Array:
	var runs := PackedInt32Array()
	var k: int = 1
	while k < k_max:
		if zs[k] - zs[k + 1] > CLIFF_STEP:
			var i0: int = k
			var i1: int = k
			while i1 + 1 < k_max and zs[i1 + 1] - zs[i1 + 2] > CLIFF_STEP:
				i1 += 1
			var top_row: int = rows[i0]
			var base_row: int = rows[i1 + 1]
			if base_row >= top_row + 4:
				runs.append(i0)
				runs.append(i1)
				runs.append(top_row)
				runs.append(base_row)
			k = i1 + 2
		else:
			k += 1
	return runs


## Cast shadow depth (rows below the wall base) for a wall `h` rows tall.
static func cast_depth(h: int) -> int:
	return clampi(1 + h / 22, 2, 8)


# ============================================================================
# Ground pixel
# ============================================================================

## Colour of one ground pixel (world x, y; the projected row is already handled).
## `s` is the field sample at (x, y); `work` = [scratch_sample x4, scratch_frac(PackedFloat32Array(1))]
## reused across calls (no per-pixel allocations of samples).
static func ground_pixel(seeds, nodes, climate, trails, dmap: DM, nf: NF, x: float, y: float, s: TsSample, lip: bool, rim: bool, shadow: int, waterfall_foot: bool, work: Array) -> int:
	if profile_enabled:
		var tp: int = Time.get_ticks_usec()
		var r: int = _ground_pixel_impl(seeds, nodes, climate, trails, dmap, nf, x, y, s, lip, rim, shadow, waterfall_foot, work)
		prof["ground"] = int(prof.get("ground", 0)) + Time.get_ticks_usec() - tp
		prof["ground_n"] = int(prof.get("ground_n", 0)) + 1
		return r
	return _ground_pixel_impl(seeds, nodes, climate, trails, dmap, nf, x, y, s, lip, rim, shadow, waterfall_foot, work)


static func _ground_pixel_impl(seeds, nodes, climate, trails, dmap: DM, nf: NF, x: float, y: float, s: TsSample, lip: bool, rim: bool, shadow: int, waterfall_foot: bool, work: Array) -> int:
	var xi: int = int(x)
	var yi: int = int(y)
	var cm: Vector2 = climate.at(x, y)
	var temp: float = cm.x
	var moist: float = cm.y
	var wv: Vector3 = biome_warp(seeds, x, y, temp, moist, s.elev)
	var weights: PackedFloat32Array = TsBiome.biome_weights_coupled(wv.x, wv.y, wv.z, 0.35, s.water_table)
	var du: float = nf.dither(xi, yi, seeds.stipple)
	var fout: PackedFloat32Array = work[4]
	var fringe: int = biome_fringe(weights, fout)
	var b_hi: int = fringe & 15
	var b_lo: int = (fringe >> 4) & 15
	var b_step: int = (fringe >> 8) & 15
	var frac_lo: float = fout[0]
	var style: int = BIOME_DETAIL[b_hi]
	var def_base: int = def_block(b_hi, b_lo, b_step) * DEF_STRIDE

	# --- 1. Coastal sea / lakes ---
	if s.coast > 0.0:
		var depth: float = clampf(s.coast * 4.2, 0.0, 1.0)
		var is_swamp: bool = b_hi == 4
		if s.half_w > 0.0 and s.river < 1.05:
			var bar: int = mouth_bar_pixel(seeds, b_hi, xi, yi, s, nf)
			if bar >= 0:
				return bar
			return mouth_sea_pixel(seeds, b_hi, xi, yi, s, du, nf, waterfall_foot)
		var kind: int = _coast_bed_kind(b_hi, depth)
		return river_or_sea_pixel(seeds, xi, yi, depth, kind, false, is_swamp, du)

	# --- 2. Winding rivers: flowing water + layered gravel/soil banks ---
	if s.river < 0.94 and s.half_w > 0.0:
		var coastal: float = TsNoise.smoothstep((s.coast + 0.10) / 0.10)
		return river_water_pixel(seeds, b_hi, xi, yi, s, du, nf, waterfall_foot, coastal)
	if s.river < 1.36 or s.rdist < 40.0:
		var bcol: int = river_bank_pixel(seeds, def_base, b_hi, s, xi, yi, nf)
		if bcol >= 0:
			if shadow > 0:
				return darken(bcol, [0.0, 0.10, 0.18, 0.26][mini(shadow, 3)])
			return bcol
	if s.river < 1.02 and s.half_w <= 0.0:
		return 62 | (40 << 8) | (26 << 16)

	# --- 3. Golden beaches ---
	if s.coast <= 0.0 and s.coast > -0.078:
		var bpal: PackedInt32Array = beach_palette(b_hi)
		if b_step > 0 and b_lo != b_hi:
			var op: PackedInt32Array = beach_palette(b_lo)
			var bmix: float = float(b_step) / 24.0
			for k: int in 4:
				bpal[k] = mix_rgb(bpal[k], op[k], bmix)
		var sand_hi: int = bpal[0]
		var sand_mid: int = bpal[1]
		var sand_wet: int = bpal[2]
		var shore_line: int = bpal[3]
		if s.coast > -0.0024 and (b_hi == 3 or b_hi == 2 or b_hi == 4):
			return shore_line
		var shore_wobble: float = TsNoise.value1(seeds.pat2 ^ 0x0BE2, x * 0.011 + y * 0.008 + 2.6) - 0.5
		var sand_col: int
		if s.coast > -0.014:
			sand_col = sand_wet
		elif s.coast > -0.038 + 0.010 * shore_wobble:
			sand_col = sand_mid
		else:
			sand_col = sand_hi
		if s.coast < -0.056:
			var fade: float = clampf((s.coast + 0.078) / 0.022, 0.0, 1.0)
			if fade >= 1.0:
				return _sand_tex(sand_col, s, xi, yi, nf)
			var scallop: float = 0.60 * (0.5 + 0.5 * TsNoise.value1(seeds.pat1 ^ 0x0BE1, float(xi) * 0.085 + float(yi) * 0.060 + 1.7)) + 0.40 * nf.tex(xi, yi).x
			if fade + (scallop - 0.5) * 0.85 > 0.5:
				return _sand_tex(sand_col, s, xi, yi, nf)
		else:
			return _sand_tex(sand_col, s, xi, yi, nf)

	# --- 3b. Shallow swamp / bog / desert-oasis pools (is_pool_water is false in this build) ---
	var pool_biome: int = TsBiome.from_climate(temp, moist, s.elev)
	var pool_th: float = 99.0
	if pool_biome == 4:
		pool_th = 0.20
	elif pool_biome == 6:
		pool_th = 0.44
	elif pool_biome == 7:
		pool_th = 0.34
	elif pool_biome == 0:
		pool_th = 0.46
	if s.pool > pool_th - 0.08 and not lip and not rim:
		if TsTerrain.is_pool_water(pool_biome, s):
			var pdepth: float = clampf((s.pool - pool_th) * 2.2, 0.06, 0.72)
			return river_or_sea_pixel(seeds, xi, yi, pdepth, 2, true, pool_biome == 4, du)
		if s.pool > pool_th - 0.025:
			return (102 | (162 << 8) | (74 << 16)) if pool_biome == 6 else (58 | (42 << 8) | (30 << 16))
		if pool_biome == 6:
			return (136 | (198 << 8) | (92 << 16)) if s.pat > 0.2 else (98 | (164 << 8) | (78 << 16))
		if pool_biome == 4:
			return 76 | (62 << 8) | (44 << 16)

	# Crisp bright rims at cliff lips / north-facing ledges.
	var lip_hi: int = ALL[def_base + C_CLIFF_LIP_HI]
	if lip:
		return lighten(lip_hi, 0.06)
	if rim:
		return lighten(lip_hi, 0.10)

	# --- Worn trail path ---
	if s.trail < 12.0 and (s.elev < 0.52 or s.soft > 0.55):
		var td: float = trails.dist(x, y)
		var pcol: int = path_pixel(def_base, seeds, nf, xi, yi, td, shadow)
		if pcol >= 0:
			return pcol

	# --- E/W-facing cliff edges (contours running north-south) ---
	var extra_shadow: int = 0
	var nearest_k: int = -1
	var nearest_d: float = 6.4
	for k: int in 8:
		var a: float = absf(s.d[k])
		if a < nearest_d:
			nearest_d = a
			nearest_k = k
	if nearest_k >= 0 and s.trail > TsTerrain.RAMP_HALF + 3.0:
		var sp: float = 1.6
		var sl: TsSample = work[0]
		var sr: TsSample = work[1]
		var su: TsSample = work[2]
		var sd: TsSample = work[3]
		nodes.sample_xy_into(x - sp, y, sl)
		nodes.sample_xy_into(x + sp, y, sr)
		nodes.sample_xy_into(x, y - sp, su)
		nodes.sample_xy_into(x, y + sp, sd)
		var zx: float = (TsTerrain.height_of(sr) - TsTerrain.height_of(sl)) / (2.0 * sp)
		var zy: float = (TsTerrain.height_of(sd) - TsTerrain.height_of(su)) / (2.0 * sp)
		if absf(zx) > 1.5 and absf(zy) <= 2.2:
			var dk: float = s.d[nearest_k]
			if dk > 1.4 and dk <= 2.8:
				return lighten(lip_hi, 0.08)
			if dk > 0.2 and dk <= 1.4:
				return ALL[def_base + C_CLIFF_LIP_MID]
			if dk > -1.4 and dk <= 0.2:
				return ALL[def_base + C_CLIFF_HI] if nf.tex(xi, yi).x > 0.5 else ALL[def_base + C_CLIFF_MID]
			if dk > -2.6 and dk <= -1.4:
				return ALL[def_base + C_CLIFF_OUTLINE]
			if dk <= -2.6 and dk > -5.8:
				extra_shadow = 1

	# --- Ground tone from the height hierarchy ---
	var tier: int = 0
	for k: int in 8:
		if s.d[k] > 0.0:
			tier += 1
	var soft_warp: float = 0.62 * TsNoise.value1(seeds.warp1 ^ 0x5F71, x * 0.0046 + y * 0.0019 + 2.3) + 0.38 * TsNoise.value1(seeds.warp2 ^ 0x5F72, x * 0.0108 - y * 0.0062 - 4.1)
	var soft_sel: float = s.soft + soft_warp * 0.26
	var ramp: float = TsTerrain.ramp_mask_of(s)
	var use_soft: bool = soft_sel > 0.46 or ramp > 0.30
	var tone: int = 0
	var soft_band: bool = false
	var soft_edge: float = 0.0
	if use_soft:
		var tp: Array = TsTerrain.tier_profile(s)
		var tpk: PackedFloat32Array = tp[0]
		var fz: float = 0.0
		for k: int in 8:
			var tk: float = tpk[k]
			if tk > 0.0:
				fz += 1.0 if tk >= 1.0 else tk * tk * (3.0 - 2.0 * tk)
		tier = int(clampf(floorf(fz + 0.5), 0.0, 8.0))
		var gs: float = 6.0
		var gx: float = (nodes.height_at(x + gs, y) - nodes.height_at(x - gs, y)) / (2.0 * gs)
		var gy: float = (nodes.height_at(x, y + gs) - nodes.height_at(x, y - gs)) / (2.0 * gs)
		var gm: float = sqrt(gx * gx + gy * gy)
		var rise_w: float = TsNoise.smoothstep((gm - 0.02) / 0.10)
		var sun: float = 0.0
		if gm > 1e-4:
			sun = (0.55 * gx - 0.68 * gy) / (0.875 * gm) * rise_w
		var shade_warp: float = 0.46 * (TsNoise.value1(seeds.warp1 ^ 0x5F81, x * 0.0030 + y * 0.0014 - 3.7) - 0.5) + 0.18 * (TsNoise.value1(seeds.warp2 ^ 0x5F82, x * 0.0068 - y * 0.0038 + 1.9) - 0.5)
		var base_c: float = 1.0 + 2.0 * TsNoise.smoothstep((fz - 0.35) / 0.90) + 1.0 * TsNoise.smoothstep((fz - 1.45) / 0.90) + 1.0 * TsNoise.smoothstep((fz - 3.40) / 1.20)
		var light: float = 0.98 * sun + shade_warp
		tone = int(clampf(floorf(base_c + light + 0.5), 0.0, 5.0))
		soft_band = true
		var soft_fade: float = clampf(1.0 - TsNoise.smoothstep((soft_sel - 0.46) / 0.22), 0.0, 1.0)
		var ramp_fade: float = clampf(1.0 - TsNoise.smoothstep((ramp - 0.30) / 0.28), 0.0, 1.0)
		soft_edge = minf(soft_fade, ramp_fade) if soft_sel > 0.46 else ramp_fade
	else:
		var basin: bool = tier == 0 and s.base < TsTerrain.PLAIN_BASE - 1.5
		var tb: int = 0 if basin else int(TIER_TONE[mini(tier, 8)])
		var blending: bool = frac_lo > 0.06
		if s.hgrad > 0.05:
			if s.hshade > 0.11:
				tb += 1
			elif s.hshade < -0.11:
				tb -= 1
		elif not blending:
			if s.cluster > 0.46:
				tb += 1
			elif s.cluster < -0.50 and (tier == 0 or tier >= 2):
				tb -= 1
		tone = tb
	# Lush valley-floor / floodplain grass beside big carved river valleys.
	if s.valley > 0.24 and s.coast <= -0.10 and tone > 0:
		var v: float = minf((s.valley - 0.24) * 2.4, 1.0)
		var vwobble: float = TsNoise.value1(seeds.pat1 ^ 0x0A11, x * 0.012 + y * 0.008 + 1.7) - 0.5
		if v + 0.28 * vwobble > 0.52 and (b_hi == 0 or b_hi == 1 or b_hi == 7 or b_hi == 5 or b_hi == 4):
			tone -= 1
	# Ramp-corridor bank faces: cel-shaded rock bank.
	if ramp > 0.004 and ramp < 0.999 and TsTerrain.slope_mag_of(s) > 1.75:
		var tp2: Array = TsTerrain.tier_profile(s)
		var tpk2: PackedFloat32Array = tp2[0]
		var fz2: float = 0.0
		for k: int in 8:
			var tk2: float = tpk2[k]
			if tk2 > 0.0:
				fz2 += 1.0 if tk2 >= 1.0 else tk2 * tk2 * (3.0 - 2.0 * tk2)
		var bs: float = 4.0
		var bx: float = (nodes.height_at(x + bs, y) - nodes.height_at(x - bs, y)) / (2.0 * bs)
		var by: float = (nodes.height_at(x, y + bs) - nodes.height_at(x, y - bs)) / (2.0 * bs)
		var bgm: float = sqrt(bx * bx + by * by)
		var bsun: float = 0.0
		if bgm > 1e-4:
			bsun = ((0.55 * bx - 0.68 * by) / (0.875 * bgm)) * TsNoise.smoothstep((bgm - 0.2) / 0.6)
		var frac: float = fz2 - floorf(fz2)
		var bank_n: float = 0.65 * TsNoise.value1(seeds.warp1 ^ 0xBA27, x * 0.023 + y * 0.015 - 1.7) + 0.35 * TsNoise.value1(seeds.warp2 ^ 0xBA28, x * 0.052 - y * 0.037 + 4.1)
		var band: float = 0.60 * bsun + 0.45 * (frac - 0.5) + 0.75 * bank_n
		var rcol: int
		if band > 0.38:
			rcol = ALL[def_base + C_CLIFF_HI]
		elif band > -0.04:
			rcol = ALL[def_base + C_CLIFF_MID]
		elif band > -0.48:
			rcol = ALL[def_base + C_CLIFF_SHADOW]
		else:
			rcol = ALL[def_base + C_CLIFF_DEEP]
		var sh_b: int = mini(shadow + extra_shadow, 3)
		if sh_b > 0:
			rcol = darken(rcol, [0.0, 0.08, 0.16, 0.24][sh_b])
		return rcol
	var shadow_t: int = mini(shadow + extra_shadow, 3)
	if shadow_t > 0:
		var ts: int = clampi(tone - shadow_t, 0, 5)
		return darken(ALL[def_base + ts * 3], [0.0, 0.07, 0.14, 0.22][shadow_t])
	tone = clampi(tone, 0, 5)
	# G1 curated grass floors (default ON, runtime-switchable).
	var grassy_floor: bool = TsGrass.g1_ground_enabled() and (style == 0 or style == 1 or style == 4 or style == 5 or style == 7)
	# Terrain-type accents: wildflower patches in flat meadows.
	if b_hi == 0 and not grassy_floor and not soft_band and tier == 0 and s.hgrad <= 0.05 and s.cluster > -0.10:
		var fc: int = 22
		var fx: int = fdiv(xi, fc)
		var fy: int = fdiv(yi, fc)
		var fh: int = TsHash.hash2(seeds.detail_cell ^ 0xF10E, fx, fy)
		if (fh & 15) < 5:
			var lx: int = fx * fc + 3 + (((fh >> 8) & 0xFFFFFFFFFFFFFF) % 14)
			var ly: int = fy * fc + 3 + (((fh >> 16) & 0xFFFFFFFFFFFF) % 14)
			var dx: int = xi - lx
			var dy: int = yi - ly
			if absi(dx) <= 4 and absi(dy) <= 3:
				var bx2: int = (((fh >> 20) & 0xFFFFFFFFFFF) % 3) - 1
				var by2: int = (((fh >> 22) & 0x3FFFFFFFFFF) % 3) - 1
				var blossom_a: bool = (dx == 0 and (dy == 0 or dy == 1)) or (dx == 1 and dy == 0)
				var blossom_b: bool = (dx == bx2 + 2 and dy == by2) or (dx == bx2 + 3 and dy == by2 + 1)
				if blossom_a or blossom_b:
					var pickf: int = (fh >> 24) & 3
					if pickf == 0:
						return 248 | (232 << 8) | (118 << 16)
					if pickf == 1:
						return 248 | (246 << 8) | (236 << 16)
					if pickf == 2:
						return 234 | (96 << 8) | (112 << 16)
					return 116 | (184 << 8) | (248 << 16)
	var grassy_scrub: bool = false
	if b_hi == 5 and not soft_band and tier == 0 and s.pat > 0.56:
		tone = 2 if s.pat > 0.68 else 1
		grassy_scrub = true
	if b_hi == 6 and not soft_band and s.hgrad <= 0.05:
		var wave: float = sin(float(xi) * 0.045 + float(yi) * 0.018 + s.cluster * 1.4 + 0.4 * TsNoise.value1(seeds.pat1, float(xi) * 0.014))
		if wave > 0.62:
			tone = mini(tone + 1, 5)
		elif wave < -0.72:
			tone = maxi(tone - 1, 0)
	if grassy_floor:
		var turf_tone: int
		if grassy_scrub:
			turf_tone = 0 if s.pat > 0.68 else 1
		else:
			turf_tone = maxi(tone, 1)
		var gc: int = TsGrass.grass_ground_pixel(def_base, seeds.detail_cell, xi, yi, turf_tone, style)
		if gc >= 0:
			return gc
		return ALL[def_base + turf_tone * 3]
	if soft_band:
		var sc: int = soft_texture_pixel(def_base, xi, yi, tone, nf, seeds, soft_edge)
		if sc >= 0:
			return sc
		if soft_edge > 0.55:
			var dc2: int = detail_pixel(def_base, style, xi, yi, dmap, tone)
			if dc2 >= 0:
				return dc2
	else:
		var tc: int = texture_pixel(def_base, style, seeds, xi, yi, tone, nf)
		if tc >= 0:
			return tc
		var dc3: int = detail_pixel(def_base, style, xi, yi, dmap, tone)
		if dc3 >= 0:
			return dc3
	return ALL[def_base + tone * 3]


## Procedural beach texture on the dry sand (closure `sand_tex` of paint.rs).
static func _sand_tex(col: int, s: TsSample, xi: int, yi: int, nf: NF) -> int:
	if s.coast > -0.014:
		return col
	var tv: Vector3 = nf.tex(xi, yi)
	var a: float = tv.x
	var b: float = tv.y
	var c: float = tv.z
	var ripple: float = sin(float(xi) * 0.52 + float(yi) * 0.24 + a * 7.5) * 0.5 + 0.5
	if c > 0.86 and b > 0.58:
		return darken(col, 0.30)
	if c < 0.14 and b < 0.44:
		return lighten(col, 0.18)
	if ripple > 0.74 and b > 0.44 and c > 0.40:
		return lighten(col, 0.12)
	if ripple < 0.26 and b > 0.46 and c > 0.40:
		return darken(col, 0.09)
	return col


# ============================================================================
# Tile bake
# ============================================================================

## Bake screen-space tile (tx, ty): RGBA pixels + belonging props.
static func bake_tile(terrain, tx: int, ty: int) -> Dictionary:
	_ensure_tables()
	var grids: Array = terrain.tile_grids(tx, ty)
	var res: Dictionary = _paint_tile_impl(terrain, tx, ty, grids[0], grids[1], grids[2])
	var props: Array = TsProps.scatter_props_in_tile(terrain, tx, ty, grids[0], grids[1], grids[2])
	return {"pixels": res["pixels"], "props": props}


## Bake only the pixels of screen-space tile (tx, ty).
static func bake_pixels(terrain, tx: int, ty: int) -> PackedByteArray:
	_ensure_tables()
	var grids: Array = terrain.tile_grids(tx, ty)
	return _paint_tile_impl(terrain, tx, ty, grids[0], grids[1], grids[2])["pixels"]


## Bake pixels, props and world-relief bytes (`R` = surface elevation px, `G` = gloss 0,
## `B` = surface kind 0 ground / 2 rock-cliff, `A` = elevated flag) from the same height scan.
static func bake_tile_relief(terrain, tx: int, ty: int) -> Dictionary:
	_ensure_tables()
	var t0: int = Time.get_ticks_usec() if profile_enabled else 0
	var grids: Array = terrain.tile_grids(tx, ty)
	if profile_enabled:
		prof["grids"] = int(prof.get("grids", 0)) + Time.get_ticks_usec() - t0
	var res: Dictionary = _paint_tile_impl(terrain, tx, ty, grids[0], grids[1], grids[2])
	var t1: int = Time.get_ticks_usec() if profile_enabled else 0
	var props: Array = TsProps.scatter_props_in_tile(terrain, tx, ty, grids[0], grids[1], grids[2])
	if profile_enabled:
		prof["props"] = int(prof.get("props", 0)) + Time.get_ticks_usec() - t1
	return {"pixels": res["pixels"], "props": props, "relief": res["relief"]}


## Diagnostics: paint tile (tx, ty) and also return the final wall-pixel mask
## (0 = not a cliff-wall pixel, else biome index + 1, 200+ = waterfall) and the smooth-style mask.
static func paint_tile_with_masks(terrain, tx: int, ty: int) -> Dictionary:
	_ensure_tables()
	var grids: Array = terrain.tile_grids(tx, ty)
	return _paint_tile_impl(terrain, tx, ty, grids[0], grids[1], grids[2])


## Diagnostics: procedural-noise dither threshold (0..1) at world pixel (x, y) for the
## terrain's seed — the on-the-fly field (paint.rs dither_u), identical to NF.dither.
static func noise_dither_at(terrain, x: int, y: int) -> float:
	var stipple: int = int(terrain.seeds.stipple)
	return _dither_u(x, y, stipple)


static func _dither_u(x: int, y: int, stipple: int) -> float:
	var n16: float = _lat_world(stipple ^ 0xD16, x, y, 16)
	var n8: float = _lat_world(stipple ^ 0xD17, x, y, 8)
	var n4: float = _lat_world(stipple ^ 0xD18, x, y, 4)
	var j: float = TsHash.hash01(stipple ^ 0xD19, x, y)
	var v: float = 0.52 * n16 + 0.26 * n8 + 0.14 * n4 + 0.08 * j
	return clampf(0.5 + (v - 0.5) * 2.4, 0.0, 1.0)


static func _lat_world(seed: int, x: int, y: int, scale: int) -> float:
	var cx: int = fdiv(x, scale)
	var cy: int = fdiv(y, scale)
	var fx: float = float(x - cx * scale) / float(scale)
	var fy: float = float(y - cy * scale) / float(scale)
	var u: float = fx * fx * (3.0 - 2.0 * fx)
	var v: float = fy * fy * (3.0 - 2.0 * fy)
	var a: float = TsHash.hash01(seed, cx, cy)
	var b: float = TsHash.hash01(seed, cx + 1, cy)
	var c: float = TsHash.hash01(seed, cx, cy + 1)
	var d: float = TsHash.hash01(seed, cx + 1, cy + 1)
	var l: float = a + (b - a) * u
	var r: float = c + (d - c) * u
	return l + (r - l) * v


## Diagnostics: the cliff wall runs of tile (tx, ty) as [[column, i0, i1, top_row, base_row], ...].
static func tile_wall_runs(terrain, tx: int, ty: int) -> Array:
	_ensure_tables()
	var grids: Array = terrain.tile_grids(tx, ty)
	var nodes = grids[0]
	var x0: int = tx * TILE_PX
	var y0: int = ty * TILE_PX
	var z_lo: int = y0 - 1
	var zs := PackedFloat32Array()
	zs.resize(N_SCAN)
	var rows := PackedInt32Array()
	rows.resize(N_SCAN)
	var sample := TsSample.new()
	var out: Array = []
	for c: int in TILE_PX:
		var x: float = float(x0 + c)
		for k: int in N_SCAN:
			var y: float = float(z_lo + k)
			nodes.sample_xy_into(x, y, sample)
			var z: float = TsTerrain.height_of(sample)
			zs[k] = z
			rows[k] = roundi(y - z)
		var runs: PackedInt32Array = find_wall_runs(zs, rows, K_MAX)
		var ri: int = 0
		while ri < runs.size():
			out.append([c, runs[ri], runs[ri + 1], runs[ri + 2], runs[ri + 3]])
			ri += 4
	return out


## Neighbour-column wall rows just outside the tile (for the silhouette outline).
static func _neighbour_wall_rows(nodes, xq: int, z_lo: int, tile_row0: int, tile_row1: int, scratch: TsSample, wz: PackedFloat32Array, wr: PackedInt32Array) -> PackedByteArray:
	var flags := PackedByteArray()
	flags.resize(TILE_PX)
	flags.fill(0)
	var xf: float = float(xq)
	for k: int in N_SCAN:
		var y: float = float(z_lo + k)
		nodes.sample_xy_into(xf, y, scratch)
		var z: float = TsTerrain.height_of(scratch)
		wz[k] = z
		wr[k] = roundi(y - z)
	var runs: PackedInt32Array = find_wall_runs(wz, wr, K_MAX)
	var ri: int = 0
	while ri < runs.size():
		var r0: int = maxi(runs[ri + 2] + 1, tile_row0)
		var r1: int = mini(runs[ri + 3] - 1, tile_row1)
		var r: int = r0
		while r <= r1:
			flags[r - tile_row0] = 1
			r += 1
		ri += 4
	return flags


## Paint one 256x256 tile. Returns {"pixels", "wall_mask", "smooth_mask", "relief"}.
static func _paint_tile_impl(terrain, tx: int, ty: int, nodes, climate, trails) -> Dictionary:
	var seeds = terrain.seeds
	var stipple: int = seeds.stipple
	var x0: int = tx * TILE_PX
	var y0: int = ty * TILE_PX
	var z_lo: int = y0 - 1
	var tile_row0: int = y0
	var tile_row1: int = y0 + TILE_PX - 1
	var out := PackedByteArray()
	out.resize(TILE_PX * TILE_PX * 4)
	var wall_mask := PackedByteArray()
	wall_mask.resize(TILE_PX * TILE_PX)
	var smooth_mask := PackedByteArray()
	smooth_mask.resize(TILE_PX * TILE_PX)
	var relief := PackedByteArray()
	relief.resize(TILE_PX * TILE_PX * 4)

	var dmap := DM.new(seeds, x0, y0)
	var nf := NF.new(seeds, x0, y0)

	var samples: Array = []
	for k: int in N_SCAN:
		samples.append(TsSample.new())
	var zs := PackedFloat32Array()
	zs.resize(N_SCAN)
	var rows := PackedInt32Array()
	rows.resize(N_SCAN)
	var steep := PackedByteArray()
	steep.resize(N_SCAN)
	var rise := PackedByteArray()
	rise.resize(N_SCAN)
	var role := PackedInt32Array()
	role.resize(N_SCAN)
	var run_top := PackedInt32Array()
	run_top.resize(N_SCAN)
	var run_h := PackedInt32Array()
	run_h.resize(N_SCAN)
	var run_top_idx := PackedInt32Array()
	run_top_idx.resize(N_SCAN)
	var run_base_idx := PackedInt32Array()
	run_base_idx.resize(N_SCAN)

	# Scratch used by ground_pixel for cliff-edge gradient samples and fringe output.
	var work: Array = [TsSample.new(), TsSample.new(), TsSample.new(), TsSample.new(), PackedFloat32Array([0.0])]

	var lip: int = seeds.lip
	for c: int in TILE_PX:
		var x: float = float(x0 + c)
		var xi: int = x0 + c

		# 1. Column heights and projected screen rows.
		for k: int in N_SCAN:
			var y: float = float(z_lo + k)
			var sk: TsSample = samples[k]
			nodes.sample_xy_into(x, y, sk)
			var z: float = TsTerrain.height_of(sk)
			zs[k] = z
			rows[k] = roundi(y - z)

		# 2. Steep descents (south-facing cliff walls) and steep rises (north rims).
		role.fill(0)
		for k: int in N_SCAN:
			steep[k] = 0
			rise[k] = 0
		for k: int in range(1, K_MAX):
			if zs[k] - zs[k + 1] > CLIFF_STEP:
				steep[k] = 1
		for k: int in range(1, K_MAX + 1):
			if k >= 2 and zs[k] - zs[k - 1] > CLIFF_STEP and zs[k] - zs[k - 2] > 5.2:
				rise[k] = 1
		var runs: PackedInt32Array = find_wall_runs(zs, rows, K_MAX)
		var ri: int = 0
		while ri < runs.size():
			var i0: int = runs[ri]
			var i1: int = runs[ri + 1]
			var top_row: int = runs[ri + 2]
			var base_row: int = runs[ri + 3]
			ri += 4
			# Ramp-corridor banks: drop runs whose transition is bank-wide.
			var bank: bool = false
			for kk: int in range(i0, i1 + 2):
				if TsTerrain.ramp_mask_of(samples[kk]) > 0.004 and TsTerrain.tier_width(samples[kk]) > 14.0:
					bank = true
					break
			if bank:
				for kk: int in range(i0, i1 + 2):
					steep[kk] = 0
					rise[kk] = 0
				continue
			var h: int = base_row - top_row - 1
			for kk: int in range(i0 + 1, i1 + 1):
				role[kk] = 1
				run_top[kk] = top_row
				run_h[kk] = h
				run_top_idx[kk] = i0
				run_base_idx[kk] = i1 + 1
			role[i1 + 1] = 2
			run_top[i1 + 1] = top_row
			run_h[i1 + 1] = h
			run_top_idx[i1 + 1] = i0
			run_base_idx[i1 + 1] = i1 + 1

		if profile_enabled:
			t_run += Time.get_ticks_usec() - tcol
			tcol = Time.get_ticks_usec()

		# 3. Painter's scan: north -> south.
		var prev_row: int = rows[0]
		var shadow_lo: int = NO_ROW
		var shadow_hi: int = NO_ROW
		var plunge_hi: int = NO_ROW
		# Per-run cached constants (same values re-derived by the Rust loop for every k).
		var cur_top_idx: int = -1
		var rrp_def_base: int = 0
		var rrp_wall_biome: int = 0
		var rrp_is_wf: bool = false
		var rrp_smooth_sel: float = 0.0
		var rrp_lip_end: int = 0
		var rrp_h: int = 0
		var rrp_top: int = 0
		var rrp_lip_z: float = 0.0

		for k: int in range(1, K_MAX + 1):
			var row: int = rows[k]
			var y: float = float(z_lo + k)
			if role[k] != 0:
				var top: int = run_top[k]
				var h: int = run_h[k]
				var top_idx: int = run_top_idx[k]
				if top_idx != cur_top_idx:
					cur_top_idx = top_idx
					var y_lip: float = float(z_lo + top_idx)
					var s_lip: TsSample = samples[top_idx]
					var cm: Vector2 = climate.at(x, y_lip)
					var wv: Vector3 = biome_warp(seeds, x, y_lip, cm.x, cm.y, s_lip.elev)
					var wlip: PackedFloat32Array = TsBiome.biome_weights_coupled(wv.x, wv.y, wv.z, 0.35, s_lip.water_table)
					rrp_is_wf = s_lip.river < 0.95 and s_lip.half_w > 0.0
					var lip_style: float = s_lip.smooth
					if rrp_is_wf:
						rrp_smooth_sel = 0.0
					elif lip_style <= 0.06:
						rrp_smooth_sel = 0.0
					elif lip_style >= 0.94:
						rrp_smooth_sel = 1.0
					else:
						rrp_smooth_sel = clampf(lip_style + (nf.dither(xi, top, stipple) - 0.5) * 0.22, 0.0, 1.0)
					var wfout: PackedFloat32Array = work[4]
					var wfringe: int = biome_fringe(wlip, wfout)
					rrp_wall_biome = wfringe & 15
					var w_other: int = (wfringe >> 4) & 15
					var w_step: int = (wfringe >> 8) & 15
					rrp_def_base = def_block(rrp_wall_biome, w_other, w_step) * DEF_STRIDE
					rrp_h = h
					rrp_top = top
					rrp_lip_z = zs[top_idx]
					rrp_lip_end = wall_lip_th(seeds, BIOME_LIP_LO[rrp_wall_biome], BIOME_LIP_HI[rrp_wall_biome], xi, h)
				var wall_end: int = row if role[k] == 1 else row - 1
				var r0: int = maxi(prev_row + 1, tile_row0)
				var r1: int = mini(wall_end, tile_row1)
				var r: int = r0
				if r <= r1:
					var base_z: float = zs[run_base_idx[k]]
					var span: float = float(maxi(rrp_h + 1, 1))
					while r <= r1:
						var smooth_px: bool = false
						if not rrp_is_wf:
							if rrp_smooth_sel >= 1.0:
								smooth_px = true
							elif rrp_smooth_sel > 0.0:
								smooth_px = nf.tex8(xi, r) < rrp_smooth_sel
						var px: int
						if rrp_is_wf:
							px = waterfall_pixel(seeds, xi, r - rrp_top, rrp_h, samples[top_idx].river)
						elif smooth_px:
							px = smooth_wall_pixel(seeds, rrp_def_base, rrp_wall_biome, xi, r, r - rrp_top, rrp_h, rrp_lip_end)
						else:
							px = wall_pixel(seeds, rrp_def_base, rrp_wall_biome, xi, r - rrp_top, rrp_h, rrp_lip_end)
						var ridx: int = r - tile_row0
						var off: int = (ridx * TILE_PX + c) * 4
						out[off] = px & 255
						out[off + 1] = (px >> 8) & 255
						out[off + 2] = (px >> 16) & 255
						out[off + 3] = 255
						var tt: float = clampf(float(r - rrp_top) / span, 0.0, 1.0)
						var wall_z: float = rrp_lip_z + (base_z - rrp_lip_z) * tt
						relief[off] = clampi(roundi(wall_z), 0, 255)
						if rrp_is_wf:
							relief[off + 2] = 0
							relief[off + 3] = 0
							wall_mask[ridx * TILE_PX + c] = 200 + rrp_wall_biome
						else:
							relief[off + 2] = 2
							relief[off + 3] = 1
							wall_mask[ridx * TILE_PX + c] = rrp_wall_biome + 1
						smooth_mask[ridx * TILE_PX + c] = 1 if smooth_px else 0
						r += 1
				if role[k] == 2:
					if row >= tile_row0 and row <= tile_row1:
						var px2: int
						if rrp_is_wf:
							px2 = 238 | (250 << 8) | (255 << 16)
						else:
							px2 = ground_pixel(seeds, nodes, climate, trails, dmap, nf, x, y, samples[k], false, rise[k] != 0, 3, false, work)
						var ridx2: int = row - tile_row0
						var off2: int = (ridx2 * TILE_PX + c) * 4
						out[off2] = px2 & 255
						out[off2 + 1] = (px2 >> 8) & 255
						out[off2 + 2] = (px2 >> 16) & 255
						out[off2 + 3] = 255
						wall_mask[ridx2 * TILE_PX + c] = 0
						smooth_mask[ridx2 * TILE_PX + c] = 0
						relief[off2] = clampi(roundi(zs[k]), 0, 255)
					shadow_lo = row
					shadow_hi = row + cast_depth(rrp_h)
					plunge_hi = shadow_hi if rrp_is_wf else NO_ROW
				prev_row = row
				continue

			var s: TsSample = samples[k]
			# Stretched ground over skipped rows on gentle slopes / ramps.
			if row > prev_row + 1:
				var sr0: int = maxi(prev_row + 1, tile_row0)
				var sr1: int = mini(row - 1, tile_row1)
				var rr2: int = sr0
				while rr2 <= sr1:
					var shadow_s: int = 0
					if rr2 >= shadow_lo and rr2 <= shadow_hi:
						if rr2 == shadow_lo:
							shadow_s = 3
						elif rr2 <= shadow_lo + 2:
							shadow_s = 2
						else:
							shadow_s = 1
					var wf_s: bool = rr2 <= plunge_hi and rr2 >= shadow_lo
					var px3: int = ground_pixel(seeds, nodes, climate, trails, dmap, nf, x, y, s, false, false, shadow_s, wf_s, work)
					var ridx3: int = rr2 - tile_row0
					var off3: int = (ridx3 * TILE_PX + c) * 4
					out[off3] = px3 & 255
					out[off3 + 1] = (px3 >> 8) & 255
					out[off3 + 2] = (px3 >> 16) & 255
					out[off3 + 3] = 255
					wall_mask[ridx3 * TILE_PX + c] = 0
					smooth_mask[ridx3 * TILE_PX + c] = 0
					relief[off3] = clampi(roundi(zs[k]), 0, 255)
					rr2 += 1
			# Ground at the projected row (overwrites farther rows).
			if row >= tile_row0 and row <= tile_row1:
				var shadow_r: int = 0
				if row >= shadow_lo and row <= shadow_hi:
					if row == shadow_lo:
						shadow_r = 3
					elif row <= shadow_lo + 2:
						shadow_r = 2
					else:
						shadow_r = 1
				var wf_r: bool = row <= plunge_hi and row >= shadow_lo
				var px4: int = ground_pixel(seeds, nodes, climate, trails, dmap, nf, x, y, s, steep[k] != 0, rise[k] != 0, shadow_r, wf_r, work)
				var ridx4: int = row - tile_row0
				var off4: int = (ridx4 * TILE_PX + c) * 4
				out[off4] = px4 & 255
				out[off4 + 1] = (px4 >> 8) & 255
				out[off4 + 2] = (px4 >> 16) & 255
				out[off4 + 3] = 255
				wall_mask[ridx4 * TILE_PX + c] = 0
				smooth_mask[ridx4 * TILE_PX + c] = 0
				relief[off4] = clampi(roundi(zs[k]), 0, 255)
				# A north-facing cliff top gets a dark outline row just above its bright rim.
				var outline_row: int = row - 1
				if rise[k] != 0 and s.river >= 0.96 and s.coast <= 0.0 and outline_row >= tile_row0 and outline_row <= tile_row1:
					var cm2: Vector2 = climate.at(x, y)
					var wv2: Vector3 = biome_warp(seeds, x, float(outline_row), cm2.x, cm2.y, s.elev)
					var w2: PackedFloat32Array = TsBiome.biome_weights_coupled(wv2.x, wv2.y, wv2.z, 0.35, s.water_table)
					var ofout: PackedFloat32Array = work[4]
					var ofr: int = biome_fringe(w2, ofout)
					var ol_biome: int = ofr & 15
					var ol_other: int = (ofr >> 4) & 15
					var ol_step: int = (ofr >> 8) & 15
					var ol_base: int = def_block(ol_biome, ol_other, ol_step) * DEF_STRIDE
					var ridx5: int = outline_row - tile_row0
					var off5: int = (ridx5 * TILE_PX + c) * 4
					var ol_col: int = ALL[ol_base + C_CLIFF_OUTLINE]
					out[off5] = ol_col & 255
					out[off5 + 1] = (ol_col >> 8) & 255
					out[off5 + 2] = (ol_col >> 16) & 255
					out[off5 + 3] = 255
					wall_mask[ridx5 * TILE_PX + c] = 0
					smooth_mask[ridx5 * TILE_PX + c] = 0
					relief[off5] = clampi(roundi(zs[k]), 0, 255)
			prev_row = row
		if profile_enabled:
			t_scan += Time.get_ticks_usec() - tcol

	if profile_enabled:
		prof["scan_samples+setup"] = int(prof.get("scan_samples+setup", 0)) + t_run
		prof["scan_paint"] = int(prof.get("scan_paint", 0)) + t_scan

	# 4. Neighbour wall rows, silhouette outline and cave arches.
	var wz := PackedFloat32Array()
	wz.resize(N_SCAN)
	var wr := PackedInt32Array()
	wr.resize(N_SCAN)
	var scratch := TsSample.new()
	var tn: int = Time.get_ticks_usec() if profile_enabled else 0
	var left_col: PackedByteArray = _neighbour_wall_rows(nodes, x0 - 1, z_lo, tile_row0, tile_row1, scratch, wz, wr)
	var right_col: PackedByteArray = _neighbour_wall_rows(nodes, x0 + TILE_PX, z_lo, tile_row0, tile_row1, scratch, wz, wr)
	if profile_enabled:
		prof["neighbour"] = int(prof.get("neighbour", 0)) + Time.get_ticks_usec() - tn

	# Wall heights per column run (cave arches only carve inside wide, uninterrupted walls).
	var wall_h_at := PackedInt32Array()
	wall_h_at.resize(TILE_PX * TILE_PX)
	for c: int in TILE_PX:
		var r: int = 0
		while r < TILE_PX:
			if wall_mask[r * TILE_PX + c] == 0:
				r += 1
				continue
			var start: int = r
			while r < TILE_PX and wall_mask[r * TILE_PX + c] != 0:
				r += 1
			var span2: int = r - start
			for rr: int in range(start, r):
				wall_h_at[rr * TILE_PX + c] = span2

	# Carve cave arches on continuous tall walls (checked in world x cells of 96 px).
	var tc: int = Time.get_ticks_usec() if profile_enabled else 0
	var cave_seed: int = seeds.cave
	var cc0: int = fdiv(x0, 96)
	var cc1: int = fdiv(x0 + TILE_PX - 1, 96)
	for cc: int in range(cc0, cc1 + 1):
		var xc: int = cc * 96 + 24 + int(TsHash.hash01(cave_seed, cc, 12) * 48.0)
		var lc: int = xc - x0
		var r_arch: float = 7.5 + 3.5 * TsHash.hash01(cave_seed, cc, 13)
		var arch_h: float = 14.0 + 4.0 * TsHash.hash01(cave_seed, cc, 14)
		var pad: int = ceili(r_arch) + 4
		if lc - pad < 0 or lc + pad >= TILE_PX:
			continue
		var base_r: int = -1
		var m_centre: int = 0
		for r in range(TILE_PX - 1, -1, -1):
			var m: int = wall_mask[r * TILE_PX + lc]
			if m != 0 and wall_h_at[r * TILE_PX + lc] >= 36:
				base_r = r
				m_centre = m
				break
		if base_r < 0:
			continue
		if m_centre == 0 or m_centre > 9:
			continue
		if smooth_mask[base_r * TILE_PX + lc] != 0:
			continue
		var cave_biome: int = m_centre - 1
		if TsHash.hash01(cave_seed, cc, 11) >= BIOME_CAVE_CHANCE[cave_biome]:
			continue
		var floor_r: int = base_r - 1
		var arch_ceil: int = ceili(arch_h)
		var top_r: int = floor_r - arch_ceil
		if top_r < 2:
			continue
		var wide_ok: bool = true
		var row_br2: int = maxi(base_r - 2, 0) * TILE_PX
		for dx: int in range(-pad, pad + 1):
			var ccx: int = lc + dx
			if wall_h_at[row_br2 + ccx] < 28 or wall_mask[top_r * TILE_PX + ccx] == 0 or smooth_mask[top_r * TILE_PX + ccx] != 0:
				wide_ok = false
				break
		if not wide_ok:
			continue
		var cp_base: int = cave_biome * DEF_STRIDE
		var cp_outline: int = ALL[cp_base + C_CLIFF_OUTLINE]
		var cp_deep: int = ALL[cp_base + C_CLIFF_DEEP]
		for dy: int in range(0, arch_ceil + 1):
			var rr3: int = floor_r - dy
			if rr3 < 0 or rr3 >= TILE_PX:
				continue
			var u: float = float(dy) / arch_h
			var halfw: float = r_arch * sqrt(maxf(1.0 - u * u, 0.0))
			var hwi: int = ceili(halfw)
			for dx: int in range(-hwi, hwi + 1):
				var ccx2: int = lc + dx
				if ccx2 < 0 or ccx2 >= TILE_PX:
					continue
				var dist: float = absf(float(dx))
				if dist >= halfw:
					continue
				var rim: float = halfw - dist
				var ccol: int
				if rim < 1.35 or dy == 0:
					ccol = cp_outline
				elif u > 0.65 or rim < 2.4:
					ccol = darken(cp_deep, 0.68)
				else:
					ccol = darken(cp_deep, 0.50)
				var coff: int = (rr3 * TILE_PX + ccx2) * 4
				out[coff] = ccol & 255
				out[coff + 1] = (ccol >> 8) & 255
				out[coff + 2] = (ccol >> 16) & 255
				out[coff + 3] = 255
				relief[coff + 2] = 0
				relief[coff + 3] = 0

	if profile_enabled:
		prof["cave"] = int(prof.get("cave", 0)) + Time.get_ticks_usec() - tc
		tc = Time.get_ticks_usec()
	# Silhouette outline: wall pixels on a real left/right boundary get a 1 px outline.
	for r: int in TILE_PX:
		var rowbase: int = r * TILE_PX
		for c: int in TILE_PX:
			var idx: int = rowbase + c
			var m2: int = wall_mask[idx]
			if m2 == 0 or m2 >= 200:
				continue
			var left: bool
			if c > 0:
				left = wall_mask[idx - 1] != 0
			else:
				left = left_col[r] != 0
			var right: bool
			if c + 1 < TILE_PX:
				right = wall_mask[idx + 1] != 0
			else:
				right = right_col[r] != 0
			if left != right:
				var obl: int = (m2 - 1) * DEF_STRIDE + C_CLIFF_OUTLINE
				var ocol: int = ALL[obl]
				var ooff: int = idx * 4
				out[ooff] = ocol & 255
				out[ooff + 1] = (ocol >> 8) & 255
				out[ooff + 2] = (ocol >> 16) & 255

	if profile_enabled:
		prof["outline"] = int(prof.get("outline", 0)) + Time.get_ticks_usec() - tc
	return {"pixels": out, "wall_mask": wall_mask, "smooth_mask": smooth_mask, "relief": relief}
