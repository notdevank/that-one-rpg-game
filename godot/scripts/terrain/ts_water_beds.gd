class_name TsWaterBeds
extends RefCounted
## Procedural pixel-art water beds (ground seen through water), port of crates/water_beds.
##
## Pure, deterministic function of (seed, bed kind, world x, world y, depth): world-
## anchored, std-only, no RNG state, no cell grid. World coordinates are x right, y down;
## depth runs 0.0 (waterline) to 1.0 (deep). Style: Pixel Crawler — flat cel planes with
## hard stepped boundaries, top-left sun, warm-umber 1px contours on hard objects, no
## dithering, no anti-aliasing. Used by ts_paint.gd for the shallow-water bed tint
## (TsWaterBeds.pixel(seed, kind, x, y, depth) -> packed 0x00BBGGRR RGB int).
##
## BedKind order: 0 Riverbed, 1 Creekbed, 2 PondFloor, 3 TarnBed, 4 SwampBed, 5 MarshBed,
## 6 BeachShore, 7 OceanSeabed, 8 TidePoolBed, 9 CenoteFloor, 10 OasisBed, 11 PlungePoolBed,
## 12 HotSpringBed, 13 FrozenLakeBed.

# Palette field offsets inside one PALS[kind] PackedInt32Array(38).
const P_GROUND := 0  # +0..3
const P_STONE := 4  # +0..3
const P_PEBBLE := 8  # + way*3 + tone
const P_MOSS := 17  # +0..2
const P_PLANT := 20  # +0..2
const P_PLANT_ALT := 23  # +0..2
const P_LEAF := 26  # +0..2
const P_WOOD := 29  # +0..2
const P_ACCENT := 32  # +0..3
const P_OUTLINE := 36
const P_GLINT := 37

# Details stop at/above this depth.
const DETAIL_CUTOFF := 0.62
const BUCKET_CELL := 48.0  # unused (label only)

static var PALS: Array = []
static var STONES: Array = []
static var _ready := false

# Sixteen unit directions (angle i*22.5 deg, world y DOWN so index 12 points up-screen).
const DX16: Array[float] = [1.0, 0.9239, 0.7071, 0.3827, 0.0, -0.3827, -0.7071, -0.9239, -1.0, -0.9239, -0.7071, -0.3827, 0.0, 0.3827, 0.7071, 0.9239]
const DY16: Array[float] = [0.0, 0.3827, 0.7071, 0.9239, 1.0, 0.9239, 0.7071, 0.3827, 0.0, -0.3827, -0.7071, -0.9239, -1.0, -0.9239, -0.7071, -0.3827]
# Five starfish arm directions, two rotations.
const STAR5_X: Array[float] = [0.0, 0.9511, 0.5878, -0.5878, -0.9511, 0.5878, 0.9511, 0.0, -0.9511, -0.5878]
const STAR5_Y: Array[float] = [-1.0, -0.3090, 0.8090, 0.8090, -0.3090, -0.8090, 0.3090, 1.0, 0.3090, -0.8090]



static func _static_init() -> void:
	_init_tables()


static func _init_tables() -> void:
	if _ready:
		return
	_ready = true
	_build_pals()
	_build_stones()


# ============================================================================
# Hash primitives (water_beds hash.rs — its own hash2, one SplitMix round)
# ============================================================================

## Logical right shift of a 64-bit word held in a signed GDScript int.
static func ushr(z: int, k: int) -> int:
	if k <= 0:
		return z
	return (z >> k) & ((1 << (64 - k)) - 1)


## SplitMix64 finalizer.
static func mix64(z: int) -> int:
	z = (z ^ ushr(z, 30)) * (-4658895280553007687)  # 0xBF58_476D_1CE4_E5B9
	z = (z ^ ushr(z, 27)) * (-7723592293110705685)  # 0x94D0_49BB_1331_11EB
	return z ^ ushr(z, 31)


## Hash a seed with a 2D integer coordinate (water_beds flavour: one finalizer over the XOR
## of two odd-multiplier coordinate terms).
static func hash2(seed: int, x: int, y: int) -> int:
	var yv: int = y * (-4417276706812531889)  # 0xC2B2_AE3D_27D4_EB4F
	var yr: int = (yv << 31) | ushr(yv, 33)
	return mix64(seed ^ (x * (-7046029254386353131)) ^ yr)


## Top 24 bits of a hash as a float in [0, 1).
static func unit(h: int) -> float:
	return float(ushr(h, 40)) * (1.0 / 16777216.0)


## Eight bits of a hash starting at `shift`, as a float in [0, 1).
static func octet(h: int, shift: int) -> float:
	return float(ushr(h, shift) & 0xFF) * (1.0 / 256.0)


## Uniform float in [0, 1) from a seed and a 2D cell.
static func hash01(seed: int, x: int, y: int) -> float:
	return unit(hash2(seed, x, y))


## Fast floor (truncate toward zero, step down when it rounded up).
static func ifloor(t: float) -> int:
	var i: int = int(t)
	if float(i) > t:
		i -= 1
	return i


## Smooth periodic wave in [-1, 1] with period 1 (cubic triangle).
static func wave(t: float) -> float:
	var u: float = 2.0 * (t - float(ifloor(t))) - 1.0
	return u * (1.5 - 0.5 * u * u)


## World-anchored flat cluster noise in [0, 1) (brick-offset rectangles cw x ch).
static func cluster(seed: int, salt: int, x: float, y: float, cw: float, ch: float) -> float:
	var row: int = ifloor(y * (1.0 / ch))
	var off: float = 0.0 if (row & 1) == 0 else 0.5
	var col: int = ifloor(x * (1.0 / cw) + off)
	return hash01(seed ^ salt, col, row)


## Derived per-item hash (details.rs roll).
static func roll(h: int, k: int) -> int:
	return mix64(h + (k + 1) * (-7046029254386353131))


## Soft 0..1 ramp.
static func smooth01(t: float) -> float:
	var c: float = clampf(t, 0.0, 1.0)
	return c * c * (3.0 - 2.0 * c)


# ============================================================================
# Ground sediment layer (ground.rs)
# ============================================================================

const P_RIVER_FX := 0.0092
const P_RIVER_FY := 0.0064
const P_CREEK_FX := 0.0110
const P_CREEK_FY := 0.0078
const P_POND_FX := 0.0070
const P_POND_FY := 0.0058
const P_TARN_FX := 0.0080
const P_TARN_FY := 0.0060
const P_SWAMP_FX := 0.0078
const P_SWAMP_FY := 0.0062
const P_MARSH_FX := 0.0090
const P_MARSH_FY := 0.0066
const P_BEACH_FX := 0.0074
const P_BEACH_FY := 0.0052
const P_OCEAN_FX := 0.0086
const P_OCEAN_FY := 0.0060
const P_TIDE_FX := 0.0100
const P_TIDE_FY := 0.0070
const P_CENOTE_FX := 0.0066
const P_CENOTE_FY := 0.0050
const P_OASIS_FX := 0.0094
const P_OASIS_FY := 0.0068
const P_PLUNGE_FX := 0.0088
const P_PLUNGE_FY := 0.0064
const P_FROZEN_FX := 0.0082
const P_FROZEN_FY := 0.0062

const K_RIVER_GRAIN := 0xA1000002
const K_CREEK_GRAIN := 0xA2000002
const K_POND_GRAIN := 0xA3000004
const K_TARN_GRAIN := 0xA4000002
const K_SWAMP_GRAIN := 0xA5000002
const K_MARSH_GRAIN := 0xA6000002
const K_BEACH_GRAIN := 0xA7000002
const K_OCEAN_GRAIN := 0xA8000002
const K_TIDE_GRAIN := 0xA9000002
const K_CENOTE_GRAIN := 0xAA000004
const K_OASIS_GRAIN := 0xAB000002
const K_PLUNGE_GRAIN := 0xAC000004
const K_SPRING_GRAIN := 0xAD000002
const K_FROZEN_GRAIN := 0xAE000002


## Highest ground/stone tone index allowed at a given depth for stones and pebbles.
static func depth_cap(depth: float) -> int:
	if depth < 0.42:
		return 3
	if depth < 0.72:
		return 2
	return 1


## Low-frequency bed patch field (two differently angled waves).
static func patch_at(fx: float, fy: float, rnd: int, x: float, y: float) -> float:
	var ph: float = octet(rnd, 8)
	var a: float = wave(x * fx + y * fy + ph * 4.0)
	var b: float = wave(y * fy * 1.7 - x * fx * 1.3 + ph * 9.0 + 0.31)
	return a * 0.62 + b * 0.38


## Ground pixel with the depth remap applied (tone index shifted toward the deep end).
static func depth_remap(pal: PackedInt32Array, tone: int, depth: float) -> int:
	var idx: int
	if depth < 0.42:
		idx = tone
	elif depth < 0.72:
		idx = maxi(tone - 1, 0)
	else:
		idx = tone >> 1
	return pal[P_GROUND + idx]


static func cluster_signed(seed: int, salt: int, x: float, y: float, cw: float, ch: float) -> float:
	return cluster(seed, salt, x, y, cw, ch) * 2.0 - 1.0


## Horizontal wavy bands: phase driven by y and warped along x.
static func hbands(ph: float, x: float, y: float, inv_lambda: float, warp_amp: float, inv_warp: float, inv_chop: float, chop: float) -> float:
	var warp: float = wave(x * inv_warp + ph * 3.0 + 0.17)
	var base: float = wave(y * inv_lambda + warp * warp_amp + ph * 2.0 + 0.11)
	var second: float = wave(y * inv_chop + ph * 3.0 + 0.41)
	return base * (1.0 - chop) + second * chop


## Low-contrast patchy ripple tone.
static func band_tone(s: float, crest: float, lee: float, deep_ok: bool, grain: float) -> int:
	if s > crest:
		return 3
	if s < lee:
		if deep_ok and s < lee - 0.26:
			return 0
		return 1
	if grain > 0.46 and s < 0.03:
		return 1
	return 2


## Wavy contour field: sqrt(A^2 + B^2) of two low-frequency plane waves.
static func contour(rnd: int, x: float, y: float, ax: float, ay: float, bx: float, by: float) -> float:
	var pa: float = octet(rnd, 0) * 5.0
	var pb: float = octet(rnd, 16) * 5.0
	var a: float = wave(x * ax + y * ay + pa)
	var b: float = wave(x * bx + y * by + pb)
	return sqrt(a * a + b * b)


static func ground_riverbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var base: float = hbands(ph, x, y, 1.0 / 17.0, 0.55, 1.0 / 50.0, 1.0 / 8.0, 0.26)
	var grain: float = cluster_signed(seed, K_RIVER_GRAIN, x, y, 5.0, 4.0)
	var rmask: float = smooth01((patch - 0.02) * 2.6 + 0.5)
	var s: float = base * (0.28 + 0.72 * rmask) + grain * 0.16
	return depth_remap(pal, band_tone(s, 0.68, -0.36, patch < -0.34, grain), depth)


static func ground_creekbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var base: float = hbands(ph, x, y, 1.0 / 11.5, 0.50, 1.0 / 38.0, 1.0 / 5.6, 0.30)
	var grain: float = cluster_signed(seed, K_CREEK_GRAIN, x, y, 4.0, 3.0)
	var rmask: float = smooth01((patch - 0.06) * 2.6 + 0.5)
	var s: float = base * (0.26 + 0.74 * rmask) + grain * 0.16
	return depth_remap(pal, band_tone(s, 0.70, -0.34, patch < -0.36, grain), depth)


static func ground_pondfloor(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var r: float = contour(rnd, x, y, 1.0 / 115.0, 1.0 / 190.0, -1.0 / 170.0, 1.0 / 124.0)
	var ph: float = octet(rnd, 24)
	var bands: float = wave(r * 1.75 + wave(x * (1.0 / 84.0) + y * (1.0 / 58.0) + ph * 4.0) * 0.20 + ph)
	var grain: float = cluster_signed(seed, K_POND_GRAIN, x, y, 7.0, 5.0)
	var rmask: float = smooth01((patch - 0.02) * 2.6 + 0.5)
	var s: float = bands * (0.28 + 0.72 * rmask) + grain * 0.15
	return depth_remap(pal, band_tone(s, 0.66, -0.34, patch < -0.32, grain), depth)


static func ground_tarnbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var base: float = hbands(ph, x, y, 1.0 / 22.0, 0.38, 1.0 / 62.0, 1.0 / 10.0, 0.22)
	var grain: float = cluster_signed(seed, K_TARN_GRAIN, x, y, 5.0, 4.0)
	var rmask: float = smooth01((patch - 0.10) * 2.6 + 0.5)
	var s: float = base * (0.24 + 0.76 * rmask) + grain * 0.18
	return depth_remap(pal, band_tone(s, 0.72, -0.34, patch < -0.34, grain), depth)


static func ground_swampbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var base: float = hbands(ph, x, y, 1.0 / 36.0, 0.52, 1.0 / 72.0, 1.0 / 15.0, 0.20)
	var grain: float = cluster_signed(seed, K_SWAMP_GRAIN, x, y, 7.0, 5.0)
	var pool: float = wave(x * (1.0 / 58.0) + y * (1.0 / 96.0) + ph * 7.0 + 0.3) * 0.62 + patch * 0.78 + grain * 0.07
	var rmask: float = smooth01((patch - 0.04) * 2.6 + 0.5)
	var s: float = base * (0.30 + 0.70 * rmask) + grain * 0.16
	var tone: int
	if pool > 0.30:
		tone = 1 if s > 0.50 else 0
	else:
		tone = band_tone(s, 0.68, -0.34, patch < -0.26, grain)
	return depth_remap(pal, tone, depth)


static func ground_marshbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var grain: float = cluster_signed(seed, K_MARSH_GRAIN, x, y, 7.0, 5.0)
	var broad: float = wave(y * (1.0 / 64.0) + wave(x * (1.0 / 92.0) + ph * 4.0 + 0.2) * 0.30 + ph * 3.0) * 0.55 + patch * 0.55 + grain * 0.06
	var pool: float = wave(y * (1.0 / 34.0) + wave(x * (1.0 / 84.0) + ph * 7.0 + 0.3) * 0.18 + ph * 2.0) * 0.55 + patch * 0.62 + grain * 0.07
	var warp: float = wave(x * (1.0 / 58.0) + ph * 5.0 + 0.6)
	var lines: float = wave(y * (1.0 / 11.0) + warp * 0.50 + ph * 6.0)
	var tone: int
	if pool > 0.40:
		tone = 1 if lines > 0.58 else 0
	else:
		var base: int = 3 if broad > 0.46 else (1 if broad < -0.42 else 2)
		if lines > 0.84 and base >= 2:
			tone = 2 if base == 3 else 1
		else:
			tone = base
	return depth_remap(pal, tone, depth)


static func ground_beachshore(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var base: float = hbands(ph, x, y, 1.0 / 20.0, 0.52, 1.0 / 56.0, 1.0 / 8.6, 0.22)
	var grain: float = cluster_signed(seed, K_BEACH_GRAIN, x, y, 5.0, 4.0)
	var rmask: float = smooth01((patch - 0.04) * 2.6 + 0.5)
	var tone: int
	if depth < 0.08:
		var s0: float = base * (0.22 + 0.60 * rmask) + grain * 0.14
		if s0 > -0.16:
			tone = 2
		elif s0 < -0.70 and patch < -0.02:
			tone = 0
		else:
			tone = 1
	else:
		var s: float = base * (0.28 + 0.72 * rmask) + grain * 0.16
		tone = band_tone(s, 0.70, -0.36, patch < -0.30, grain)
	return depth_remap(pal, tone, depth)


static func ground_oceanseabed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var base: float = hbands(ph, x, y, 1.0 / 18.0, 0.50, 1.0 / 52.0, 1.0 / 8.0, 0.26)
	var grain: float = cluster_signed(seed, K_OCEAN_GRAIN, x, y, 5.0, 4.0)
	var rmask: float = smooth01((patch - 0.06) * 2.6 + 0.5)
	var s: float = base * (0.26 + 0.74 * rmask) + grain * 0.16
	return depth_remap(pal, band_tone(s, 0.70, -0.34, patch < -0.32, grain), depth)


static func ground_tidepool(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var base: float = hbands(ph, x, y, 1.0 / 15.0, 0.45, 1.0 / 40.0, 1.0 / 7.0, 0.28)
	var grain: float = cluster_signed(seed, K_TIDE_GRAIN, x, y, 6.0, 5.0)
	var rmask: float = smooth01((patch - 0.10) * 2.6 + 0.5)
	var s: float = base * (0.22 + 0.78 * rmask) + grain * 0.20
	return depth_remap(pal, band_tone(s, 0.74, -0.32, patch < -0.36, grain), depth)


static func ground_cenotefloor(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var r: float = contour(rnd, x, y, 1.0 / 140.0, -1.0 / 210.0, 1.0 / 180.0, 1.0 / 126.0)
	var ph: float = octet(rnd, 24)
	var bands: float = wave(r * 1.95 + wave(x * (1.0 / 90.0) + y * (1.0 / 60.0) + ph * 4.0) * 0.18 + ph)
	var grain: float = cluster_signed(seed, K_CENOTE_GRAIN, x, y, 7.0, 5.0)
	var rmask: float = smooth01((patch - 0.04) * 2.6 + 0.5)
	var s: float = bands * (0.30 + 0.70 * rmask) + grain * 0.14
	return depth_remap(pal, band_tone(s, 0.68, -0.32, patch < -0.32, grain), depth)


static func ground_oasisbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var base: float = hbands(ph, x, y, 1.0 / 19.0, 0.62, 1.0 / 58.0, 1.0 / 9.5, 0.20)
	var grain: float = cluster_signed(seed, K_OASIS_GRAIN, x, y, 6.0, 4.0)
	var rmask: float = smooth01((patch - 0.05) * 2.6 + 0.5)
	var s: float = base * (0.28 + 0.72 * rmask) + grain * 0.16
	var tone: int = band_tone(s, 0.70, -0.34, patch < -0.28, grain)
	var mud: float = wave(x * (1.0 / 62.0) + ph * 5.0 + 0.4) * 0.45 + patch + grain * 0.08
	if mud < -0.48:
		if s > 0.30:
			tone = 2
		elif mud < -0.70 and s < -0.10:
			tone = 0
		else:
			tone = 1
	return depth_remap(pal, tone, depth)


static func ground_plungepool(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var r: float = contour(rnd, x, y, 1.0 / 104.0, 1.0 / 160.0, -1.0 / 172.0, 1.0 / 96.0)
	var ph: float = octet(rnd, 24)
	var rings: float = wave(r * 2.2 + wave(x * (1.0 / 74.0) + y * (1.0 / 88.0) + ph * 4.0) * 0.18 + ph)
	var grain: float = cluster_signed(seed, K_PLUNGE_GRAIN, x, y, 7.0, 5.0)
	var rmask: float = smooth01((patch - 0.06) * 2.6 + 0.5)
	var s: float = rings * (0.26 + 0.74 * rmask) + grain * 0.18
	return depth_remap(pal, band_tone(s, 0.68, -0.34, patch < -0.34, grain), depth)


## Hot-spring pool blob field (0 at a pool centre, ~1.4 far out).
static func hotspring_rr(rnd: int, x: float, y: float) -> float:
	var ph: float = octet(rnd, 8)
	var a: float = wave(x * (1.0 / 72.0) + ph * 3.0)
	var b: float = wave(y * (1.0 / 60.0) + ph * 5.0 + 0.2)
	return sqrt(a * a + b * b)


static func ground_hotspring(seed: int, rnd: int, rr_in: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var phase: float = y * (1.0 / 42.0) + wave(x * (1.0 / 92.0) + ph * 3.0) * 0.14 + wave(x * (1.0 / 46.0) + ph * 5.0 + 0.2) * 0.025 + ph
	var f: float = phase - float(ifloor(phase))
	var grain: float = cluster_signed(seed, K_SPRING_GRAIN, x, y, 5.0, 4.0)
	if depth >= DETAIL_CUTOFF:
		var fb0: float = f + grain * 0.04
		var tone0: int = (1 if fb0 > 0.52 else 0) + (1 if fb0 > 0.78 else 0)
		return pal[P_GROUND + mini(tone0, 1)]
	var rr: float = rr_in + grain * 0.05
	if rr < 0.50:
		return pal[P_PEBBLE + 0 * 3 + 1]
	if rr < 0.58:
		return pal[P_PEBBLE + 0 * 3 + 2]
	if rr < 0.80:
		if rr < 0.62:
			return pal[P_GROUND + 3]
		if rr < 0.68:
			return pal[P_GROUND + 2]
		if rr < 0.74:
			return pal[P_ACCENT + 2]
		return pal[P_ACCENT + 0]
	var fb: float = f + grain * 0.035
	if fb < 0.08:
		return pal[P_ACCENT + 3]
	if fb < 0.34:
		return pal[P_GROUND + 3]
	if fb < 0.56:
		return pal[P_GROUND + 2]
	if fb < 0.76:
		return pal[P_ACCENT + 2]
	if fb < 0.92:
		return pal[P_ACCENT + 1]
	return pal[P_ACCENT + 0]


static func ground_frozenlake(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var ph: float = octet(rnd, 0)
	var base: float = hbands(ph, x, y, 1.0 / 24.0, 0.40, 1.0 / 64.0, 1.0 / 10.0, 0.24)
	var grain: float = cluster_signed(seed, K_FROZEN_GRAIN, x, y, 5.0, 4.0)
	var rmask: float = smooth01((patch - 0.10) * 2.6 + 0.5)
	var s: float = base * (0.24 + 0.76 * rmask) + grain * 0.18
	return depth_remap(pal, band_tone(s, 0.72, -0.34, patch < -0.34, grain), depth)


# ============================================================================
# Stones (stones.rs)
# ============================================================================

## Topmost stone covering (x, y), or -1. `spec` = STONES[kind] = [salt, [4 layers]]; layer
## order in the spec is [slab, cobble, pebble, gravel]; evaluated gravel -> pebble -> cobble -> slab.
static func stones_apply(spec: Array, seed: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	if depth < 0.05:
		return -1
	var cap: int = depth_cap(depth)
	var sd: int = seed ^ int(spec[0])
	var layers: Array = spec[1]
	for li: int in [3, 2, 1, 0]:
		var l: Array = layers[li]
		var density: float = l[2]
		if density <= 0.0:
			continue
		var cw: float = l[0]
		if cw < 16.0 and depth >= 0.45:
			continue
		var c: int = _stone_layer_pixel(l, sd, patch, x, y, cap, pal)
		if c >= 0:
			return c
	return -1


static func _stone_layer_pixel(l: Array, seed: int, patch: float, x: float, y: float, cap: int, pal: PackedInt32Array) -> int:
	var cw: float = l[0]
	var ch: float = l[1]
	var density: float = l[2]
	var src_kind: int = l[3]
	var src_way: int = l[4]
	var outline: int = l[5]
	var shape: int = l[6]
	var moss: float = l[7]
	var rmin: float = l[8]
	var rmax: float = l[9]
	var reg_mode: int = l[10]
	var reg_th: float = l[11]
	var cx: int = ifloor(x * (1.0 / cw))
	var cy: int = ifloor(y * (1.0 / ch))
	var h: int = hash2(seed ^ int(l[12]), cx, cy)
	var occ: float = octet(h, 0)
	if occ >= density:
		return -1
	if reg_mode == 1:
		var k: float = clampf((patch - reg_th) * 3.2 + 0.5, 0.0, 1.0)
		if occ >= density * (0.08 + 0.92 * k):
			return -1
	elif reg_mode == 2:
		var k2: float = clampf((reg_th - patch) * 3.2 + 0.5, 0.0, 1.0)
		if occ >= density * (0.08 + 0.92 * k2):
			return -1
	var half_w: float = cw * 0.5
	var half_h: float = ch * 0.5
	var sh_x: float = 0.0
	var sh_y: float = 0.0
	if outline == 1:
		sh_x = 1.6
		sh_y = 2.0
	elif outline == 3:
		sh_x = 1.0
		sh_y = 1.2
	var pad: float = 0.5 if cw < 16.0 else 0.75 + maxf(sh_x, sh_y)
	# silhouette(shape, h) -> (chunky, flat, shear)
	var chunky: bool = false
	var flat: bool = false
	var shear: float = 0.0
	if shape == 0:
		flat = true
	elif shape == 1:
		chunky = true
		if ((h >> 60) & 1) == 0:
			shear = 0.0
		elif ((h >> 61) & 1) == 0:
			shear = 0.30
		else:
			shear = -0.30
	else:
		var m: int = (h >> 60) & 3
		if m == 0:
			pass
		elif m == 1:
			chunky = true
		elif m == 2:
			flat = true
		else:
			chunky = true
			shear = 0.26 if ((h >> 62) & 1) == 0 else -0.26
	var rx: float = half_w * (rmin + (rmax - rmin) * octet(h, 8))
	var ry: float = half_h * (rmin + (rmax - rmin) * octet(h, 16))
	if flat:
		ry *= 0.68
	if shear != 0.0:
		var safe: float = maxf(half_w - pad - absf(shear) * ry, 1.4)
		if rx > safe:
			rx = safe
	var bound_x: float = rx + absf(shear) * ry
	var jx: float = maxf(half_w - bound_x - pad, 0.0)
	var jy: float = maxf(half_h - ry - pad, 0.0)
	var dx: float = x + 0.5 - float(cx) * cw - half_w - (octet(h, 24) * 2.0 - 1.0) * jx
	var dy: float = y + 0.5 - float(cy) * ch - half_h - (octet(h, 32) * 2.0 - 1.0) * jy
	var dxs: float = dx - shear * dy
	var rx2: float = rx * rx
	var ry2: float = ry * ry
	var dx2: float = dxs * dxs
	var dy2: float = dy * dy
	var num: float
	var den: float
	if chunky:
		num = dx2 * dx2 * ry2 * ry2 + dy2 * dy2 * rx2 * rx2
		den = rx2 * rx2 * ry2 * ry2
	else:
		num = dx2 * ry2 + dy2 * rx2
		den = rx2 * ry2
	var hero: bool
	if outline == 1:
		hero = true
	elif outline == 3:
		hero = rx * ry > 0.36 * half_w * half_h
	else:
		hero = false
	if num > den:
		if hero:
			var sdx: float = dx - sh_x
			var sdy: float = dy - sh_y
			var sxs: float = sdx - shear * sdy
			var sdx2: float = sxs * sxs
			var sdy2: float = sdy * sdy
			var sn: float
			var sd: float
			if chunky:
				sn = sdx2 * sdx2 * ry2 * ry2 + sdy2 * sdy2 * rx2 * rx2
				sd = rx2 * rx2 * ry2 * ry2
			else:
				sn = sdx2 * ry2 + sdy2 * rx2
				sd = rx2 * ry2
			if sn <= sd:
				return pal[P_STONE + 0]
		return -1
	var contour: bool = false
	if outline == 0:
		contour = false
	elif outline == 1 or outline == 2:
		contour = true
	else:
		contour = hero
	if contour:
		var irx: float = rx - 0.9
		var iry: float = ry - 0.9
		var irx2: float = irx * irx
		var iry2: float = iry * iry
		var n2: float
		var d2: float
		if chunky:
			n2 = dx2 * dx2 * iry2 * iry2 + dy2 * dy2 * irx2 * irx2
			d2 = irx2 * irx2 * iry2 * iry2
		else:
			n2 = dx2 * iry2 + dy2 * irx2
			d2 = irx2 * iry2
		if n2 > d2 and (outline != 2 or dxs * ry + dy * rx > 0.12 * rx * ry):
			return pal[P_OUTLINE]
	var span: float = rx + ry
	var tilt: float = (octet(h, 40) - 0.5) * 0.18
	var lit: float = -(dx + dy)
	var c_light: float = (0.24 - tilt) * span
	var c_mid: float = (-0.06 - tilt) * span
	var c_dark: float = (-0.40 - tilt) * span
	if moss > 0.0 and octet(h, 48) < moss:
		var edge: float = wave(x * 0.17 + y * 0.11 + occ * 4.0) * 0.20 - 0.28
		var clump: float = wave(x * 0.21 + y * 0.15 + occ * 7.0)
		if clump > 0.15 and dy < edge * ry:
			var mt: int
			if lit > c_light:
				mt = 2
			elif lit > (-0.16 - tilt) * span:
				mt = 1
			else:
				mt = 0
			return pal[P_MOSS + mini(mt, cap)]
	if src_kind == 0:
		var tone: int
		if lit > c_light:
			tone = 3
		elif lit > c_mid:
			tone = 2
		elif lit > c_dark:
			tone = 1
		else:
			tone = 0
		return pal[P_STONE + mini(tone, cap)]
	var way: int = (src_way % 3) if src_kind == 2 else (ushr(h, 56) % 3)
	var ptone: int = 1 if lit > (-0.28 - tilt) * span else 0
	return pal[P_PEBBLE + way * 3 + mini(ptone, cap)]



# ============================================================================
# Analytic sprite primitives (sprites.rs)
# ============================================================================

## Capsule along a unit direction from (ax, ay), length len, end radii ra -> rb.
## Returns `side` (float) or null.
static func capsule(px: float, py: float, ax: float, ay: float, ux: float, uy: float, len: float, ra: float, rb: float) -> Variant:
	var dx: float = px - ax
	var dy: float = py - ay
	var proj: float = dx * ux + dy * uy
	var t: float
	if proj <= 0.0:
		t = 0.0
	elif proj >= len:
		t = 1.0
	else:
		t = proj / len
	var ex: float = dx - ux * len * t
	var ey: float = dy - uy * len * t
	var r: float = ra + (rb - ra) * t
	if ex * ex + ey * ey > r * r:
		return null
	return (ex * -uy + ey * ux) / r


## Capsule including a 1.05 px outline band. Returns Vector3(t, side, inside 0/1) or null.
static func capsule_band(px: float, py: float, ax: float, ay: float, ux: float, uy: float, len: float, ra: float, rb: float) -> Variant:
	var dx: float = px - ax
	var dy: float = py - ay
	var proj: float = dx * ux + dy * uy
	var t: float
	if proj <= 0.0:
		t = 0.0
	elif proj >= len:
		t = 1.0
	else:
		t = proj / len
	var ex: float = dx - ux * len * t
	var ey: float = dy - uy * len * t
	var r: float = ra + (rb - ra) * t
	var d2: float = ex * ex + ey * ey
	var r_out: float = r + 1.05
	if d2 > r_out * r_out:
		return null
	return Vector3(t, (ex * -uy + ey * ux) / r, 1.0 if d2 <= r * r else 0.0)


## Axis-aligned ellipse; returns normalised local coordinates Vector2(nx, ny) or null.
static func ellipse(px: float, py: float, cx: float, cy: float, rx: float, ry: float) -> Variant:
	var nx: float = (px - cx) / rx
	var ny: float = (py - cy) / ry
	if nx * nx + ny * ny <= 1.0:
		return Vector2(nx, ny)
	return null


## Tapering curving plant blade growing straight up-screen from (bx, by).
## Returns Vector2(t, side) or null.
static func blade(px: float, py: float, bx: float, by: float, h: float, lean: float, curve: float, w: float) -> Variant:
	var dt: float = by - py
	if dt < 0.0 or dt > h:
		return null
	if absf(px - bx) > absf(lean) + absf(curve) + 0.5 * w + 0.75:
		return null
	var t: float = dt / h
	var centre: float = bx + lean * t + curve * t * t
	var hw: float = 0.5 * w * (1.0 - 0.62 * t) + 0.65
	var off: float = px - centre
	if absf(off) > hw:
		return null
	return Vector2(t, off / hw)


## Blade shading: lit left edge and light tip, shaded right edge, dark base.
static func blade_tone(t: float, side: float) -> int:
	if side < -0.30 or t > 0.86:
		return 2
	if side > 0.34 or t < 0.07:
		return 0
	return 1


static func _star_probe(dx: float, dy: float, r: float, variant: int) -> Vector2i:
	var rc: float = r * 0.36
	var d2: float = dx * dx + dy * dy
	var inside: bool = d2 <= rc * rc
	var rc_out: float = rc + 1.15
	var band: bool = d2 <= rc_out * rc_out
	if inside:
		return Vector2i(1, 1)
	var len: float = r * 0.86
	var base: int = 5 * (variant & 1)
	for i: int in 5:
		var ux: float = STAR5_X[base + i]
		var uy: float = STAR5_Y[base + i]
		var proj: float = dx * ux + dy * uy
		var t: float
		if proj <= 0.0:
			t = 0.0
		elif proj >= len:
			t = 1.0
		else:
			t = proj / len
		var ex: float = dx - ux * len * t
		var ey: float = dy - uy * len * t
		var e2: float = ex * ex + ey * ey
		var rad: float = r * 0.27 * (1.0 - 0.62 * t)
		if e2 <= rad * rad:
			return Vector2i(1, 1)
		var rout: float = rad + 1.15
		if e2 <= rout * rout:
			band = true
	return Vector2i(1 if inside else 0, 1 if band else 0)


## Chunky five-armed starfish; -1 when not covered.
static func starfish(px: float, py: float, cx: float, cy: float, r: float, variant: int, pal: PackedInt32Array) -> int:
	var dx: float = px - cx
	var dy: float = py - cy
	var rr: float = r * 1.05 + 1.3
	if dx * dx + dy * dy > rr * rr:
		return -1
	var probe: Vector2i = _star_probe(dx, dy, r, variant)
	if probe.x == 0:
		if probe.y != 0:
			return pal[P_OUTLINE]
		var sh: Vector2i = _star_probe(dx - 1.3, dy - 1.6, r, variant)
		return pal[P_STONE + 0] if sh.x != 0 else -1
	var lit: float = -(dx + dy) / (r * 1.15)
	var tone: int
	if lit > 0.30:
		tone = 3
	elif lit > -0.06:
		tone = 2
	elif lit > -0.46:
		tone = 1
	else:
		tone = 0
	if dx * dx + dy * dy <= (r * 0.19) * (r * 0.19):
		tone = mini(tone, 1)
	return pal[P_ACCENT + tone]


static func _fan_inside(dx: float, dyy: float, r: float) -> bool:
	var w: float = 1.07 * r
	var h: float = 1.17 * r
	var fan: bool = dyy <= 0.5 and (dx * dx) / (w * w) + (dyy * dyy) / (h * h) <= 1.0
	var foot: bool = absf(dx) <= 0.34 * r and dyy >= -0.4 and dyy <= 0.53 * r
	return fan or foot


static func _shell_fan(px: float, py: float, cx: float, cy: float, r: float, pal: PackedInt32Array) -> int:
	var dx: float = px - cx
	var dyy: float = py - (cy + 0.32 * r)
	if _fan_inside(dx, dyy, r):
		var foot: bool = dyy > -0.35 * r and absf(dx) <= 0.34 * r
		if foot:
			return pal[P_ACCENT + (2 if dx < 0.0 else 1)]
		var rib: int = ifloor((dx + 0.30 * dyy) / (0.34 * r))
		var tone: int = 3 if (rib & 1) == 0 else 2
		if dx > 0.45 * r:
			tone = 1
		elif dx > 0.20 * r and (rib & 1) == 0:
			tone = 2
		return pal[P_ACCENT + tone]
	if _fan_inside(dx, dyy, r + 0.9):
		return pal[P_OUTLINE]
	return -1


static func _shell_spiral(px: float, py: float, cx: float, cy: float, r: float, pal: PackedInt32Array) -> int:
	var dx: float = px - cx
	var dy: float = py - cy
	var r2: float = dx * dx + dy * dy
	var outer: float = r + 0.9
	if r2 > outer * outer:
		return -1
	if r2 > r * r:
		return pal[P_OUTLINE]
	var dist: float = sqrt(r2)
	var ang: float = atan2(dy, dx)
	var s: float = dist / r * 0.80 - ang * (0.85 / TAU) + 0.35
	var f: float = s - float(ifloor(s))
	var tone: int = 3 if f < 0.32 else (2 if f < 0.65 else 1)
	var lit: float = -(dx + dy) / (r * 1.25)
	if lit < -0.30 and tone > 0:
		tone -= 1
	if dist < r * 0.24:
		tone = 0
	return pal[P_ACCENT + tone]


static func _shell_clam(px: float, py: float, cx: float, cy: float, r: float, pal: PackedInt32Array) -> int:
	var rbase: int = P_PEBBLE + 2 * 3
	var rx: float = r * 1.34
	var ry: float = r * 0.80
	var dx: float = px - cx
	var dy: float = py - cy
	var e: float = (dx / rx) * (dx / rx) + (dy / ry) * (dy / ry)
	if e <= 1.0:
		if absf(dy) < 0.55 and absf(dx) < rx * 0.82:
			return pal[rbase + 0]
		var rib: int = ifloor((dx + 0.22 * dy) / (0.42 * r))
		var odd: bool = (rib & 1) != 0
		var tone: int
		if dy < 0.0:
			tone = 2 if odd else 1
		elif odd:
			tone = 1
		else:
			tone = 0
		if dx + dy < -0.60 * r and tone < 2:
			tone += 1
		if dx > 0.55 * rx and tone > 0:
			tone -= 1
		return pal[rbase + tone]
	var ox: float = rx + 0.9
	var oy: float = ry + 0.9
	if (dx / ox) * (dx / ox) + (dy / oy) * (dy / oy) <= 1.0:
		return pal[P_OUTLINE]
	return -1


## Shell of kind 0 fan, 1 spiral, 2 clam; -1 when not covered.
static func shell(px: float, py: float, cx: float, cy: float, r: float, kind: int, pal: PackedInt32Array) -> int:
	var k: int = kind % 3
	if k == 0:
		return _shell_fan(px, py, cx, cy, r, pal)
	if k == 1:
		return _shell_spiral(px, py, cx, cy, r, pal)
	return _shell_clam(px, py, cx, cy, r, pal)


# ============================================================================
# Detail helpers (details.rs)
# ============================================================================

static func _mask_of(v: float, th: float) -> float:
	return smooth01((v - th) * 2.6 + 0.5)


static func _gated(gate: float, mask: float, floor_: float) -> float:
	return gate * (floor_ + (1.0 - floor_) * mask)


static func _quiet(depth: float) -> float:
	return 0.5 if depth < 0.12 else 1.0


## Horizontally elongated drift field (shell beds, leaf drifts, reed clumps).
static func drift_mask(rnd: int, patch: float, x: float, y: float) -> float:
	var ph: float = octet(rnd, 32)
	var aux: float = wave(x * (1.0 / 104.0) + y * (1.0 / 44.0) + ph * 4.0)
	return smooth01((aux * 0.7 + patch * 0.5) * 1.5 + 0.1)


## Flat shaded blob: returns the 3-tone index (0 dark, 1 mid, 2 light) or -1.
static func soft_blob(px: float, py: float, cx: float, cy: float, rx: float, ry: float, hi: float, lo: float) -> int:
	var dx: float = px - cx
	var dy: float = py - cy
	var rx2: float = rx * rx
	var ry2: float = ry * ry
	var dx2: float = dx * dx
	var dy2: float = dy * dy
	if dx2 * ry2 + dy2 * rx2 > rx2 * ry2:
		return -1
	var rxy: float = rx * ry
	var lit: float = -(dx * ry + dy * rx)
	if lit > hi * rxy:
		return 2
	if lit > lo * rxy:
		return 1
	return 0


## Flat leaf: dark centre vein, light upper-left half, mid body. Returns packed colour or -1.
static func leaf_blob(px: float, py: float, cx: float, cy: float, rx: float, ry: float, pal: PackedInt32Array, ramp_off: int) -> int:
	var dx: float = px - cx
	var dy: float = py - cy
	var rx2: float = rx * rx
	var ry2: float = ry * ry
	var dx2: float = dx * dx
	var dy2: float = dy * dy
	if dx2 * ry2 + dy2 * rx2 > rx2 * ry2:
		return -1
	var rxy: float = rx * ry
	var tone: int
	if absf(dy) * rx < 0.30 * rxy and absf(dx) * ry < 0.82 * rxy:
		tone = 0
	elif dx * ry + dy * rx < -0.15 * rxy:
		tone = 2
	else:
		tone = 1
	return pal[ramp_off + tone]


## Leaf drift: 2-3 flat leaves clustered into one hashed cell.
static func leaf_litter(seed: int, salt: int, x: float, y: float, cw: float, ch: float, chance: float, pal: PackedInt32Array, ramp_off: int) -> int:
	var cx: int = ifloor(x * (1.0 / cw))
	var cy: int = ifloor(y * (1.0 / ch))
	var ox: float = x + 0.5 - float(cx) * cw
	var oy: float = y + 0.5 - float(cy) * ch
	var h: int = hash2(seed ^ salt, cx, cy)
	if octet(h, 0) >= chance:
		return -1
	var n: int = 2 + ((h >> 8) & 1)
	var col: int = -1
	for k: int in n:
		var hk: int = roll(h, k)
		var lx: float = cw * 0.26 + octet(hk, 0) * cw * 0.48
		var ly: float = ch * 0.28 + octet(hk, 8) * ch * 0.44
		var rx: float = cw * 0.13 + octet(hk, 16) * cw * 0.09
		var ry: float = ch * 0.11 + octet(hk, 24) * ch * 0.07
		var c: int = leaf_blob(ox, oy, lx, ly, rx, ry, pal, ramp_off)
		if c >= 0:
			col = c
	return col


## Moss cushions: grouped flat blobs of moss tone clusters.
static func moss_cushions(seed: int, salt: int, x: float, y: float, chance: float, pal: PackedInt32Array) -> int:
	var cx: int = ifloor(x * (1.0 / 16.0))
	var cy: int = ifloor(y * (1.0 / 12.0))
	var ox: float = x + 0.5 - float(cx) * 16.0
	var oy: float = y + 0.5 - float(cy) * 12.0
	var h: int = hash2(seed ^ salt, cx, cy)
	if octet(h, 0) >= chance:
		return -1
	var n: int = 2 + ((h >> 8) & 1)
	var col: int = -1
	for k: int in n:
		var hk: int = roll(h, k)
		var bx: float = 5.0 + octet(hk, 0) * 6.0
		var by: float = 4.0 + octet(hk, 8) * 4.0
		var rx: float = 2.4 + octet(hk, 16) * 1.6
		var ry: float = 1.5 + octet(hk, 24) * 1.1
		var tone: int = soft_blob(ox, oy, bx, by, rx, ry, 0.30, -0.35)
		if tone >= 0:
			col = pal[P_MOSS + tone]
	return col


## Shell-hash bed: tiny shell-grit specks plus a rare glint inside one hashed 24x18 cell.
static func shell_hash_beds(seed: int, salt: int, x: float, y: float, chance: float, glint_chance: float, pal: PackedInt32Array) -> int:
	var cx: int = ifloor(x * (1.0 / 24.0))
	var cy: int = ifloor(y * (1.0 / 18.0))
	var ox: float = x + 0.5 - float(cx) * 24.0
	var oy: float = y + 0.5 - float(cy) * 18.0
	var h: int = hash2(seed ^ salt, cx, cy)
	if octet(h, 0) >= chance:
		return -1
	var sub: float = octet(h, 8)
	if sub < glint_chance:
		var gx: float = 6.0 + float(ifloor(octet(h, 16) * 12.0))
		var gy: float = 4.0 + float(ifloor(octet(h, 24) * 10.0))
		var dx: float = absf(ox - gx)
		var dy: float = absf(oy - gy)
		var hit: bool
		if ((h >> 32) & 3) == 0:
			hit = dx + dy <= 2.05
		else:
			hit = dx <= 0.55 and dy <= 0.55
		return pal[P_GLINT] if hit else -1
	var n: int = 4 + ((h >> 16) & 3)
	var col: int = -1
	for k: int in n:
		var hk: int = roll(h, k)
		var sx: float = 12.0 + (octet(hk, 0) * 2.0 - 1.0) * 8.0
		var sy: float = 9.0 + (octet(hk, 8) * 2.0 - 1.0) * 6.0
		var rx: float = 0.72 + octet(hk, 16) * 0.70
		var ry: float = 0.62 + octet(hk, 24) * 0.55
		var dx: float = ox - sx
		var dy: float = oy - sy
		var rx2: float = rx * rx
		var ry2: float = ry * ry
		if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2:
			var pick: float = octet(hk, 32)
			if pick < 0.30:
				col = pal[P_ACCENT + 3]
			elif pick < 0.64:
				col = pal[P_ACCENT + 2]
			elif pick < 0.84:
				col = pal[P_ACCENT + 1]
			else:
				col = pal[P_PEBBLE + 1 * 3 + 2]
	return col


## Duckweed mat: 4-7 bright dots grouped into one hashed 28x22 cell.
static func duckweed_mats(seed: int, salt: int, x: float, y: float, chance: float, pal: PackedInt32Array, ramp_off: int) -> int:
	var cx: int = ifloor(x * (1.0 / 28.0))
	var cy: int = ifloor(y * (1.0 / 22.0))
	var ox: float = x + 0.5 - float(cx) * 28.0
	var oy: float = y + 0.5 - float(cy) * 22.0
	var h: int = hash2(seed ^ salt, cx, cy)
	if octet(h, 0) >= chance:
		return -1
	var n: int = 4 + ((h >> 8) & 3)
	var col: int = -1
	for k: int in n:
		var hk: int = roll(h, k)
		var bx: float = 14.0 + (octet(hk, 0) * 2.0 - 1.0) * 9.0
		var by: float = 11.0 + (octet(hk, 8) * 2.0 - 1.0) * 7.0
		var rx: float = 1.25 + octet(hk, 16) * 0.9
		var ry: float = 1.05 + octet(hk, 24) * 0.75
		var dx: float = ox - bx
		var dy: float = oy - by
		var rx2: float = rx * rx
		var ry2: float = ry * ry
		if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2:
			col = pal[ramp_off + (1 if dy > 0.45 * ry else 2)]
	return col


## Tiny glint: a single sparkle pixel or a 5 px plus, on sparse hashed cells.
static func glint(seed: int, salt: int, x: float, y: float, cw: float, ch: float, chance: float, pal: PackedInt32Array) -> int:
	var cx: int = ifloor(x * (1.0 / cw))
	var cy: int = ifloor(y * (1.0 / ch))
	var ox: float = x + 0.5 - float(cx) * cw
	var oy: float = y + 0.5 - float(cy) * ch
	var h: int = hash2(seed ^ salt, cx, cy)
	if octet(h, 0) >= chance:
		return -1
	var gx: float = 2.0 + float(ifloor(octet(h, 8) * (cw - 4.0)))
	var gy: float = 2.0 + float(ifloor(octet(h, 16) * (ch - 4.0)))
	var dx: float = absf(ox - gx)
	var dy: float = absf(oy - gy)
	var big: bool = ((ushr(h, 24)) & 3) == 0
	var hit: bool
	if big:
		hit = dx + dy <= 2.05
	else:
		hit = dx <= 0.55 and dy <= 0.55
	return pal[P_GLINT] if hit else -1


## A tuft of curving blades growing up-screen from (bx, by). Topmost blade colour or -1.
static func tuft(px: float, py: float, bx: float, by: float, h: int, n: int, min_h: float, max_h: float, spread: float, w: float, pal: PackedInt32Array, ramp_off: int, alt_off: int) -> int:
	var reach: float = spread * 2.4 + w + 2.0
	if px < bx - reach or px > bx + reach or py > by + 2.2 or py < by - max_h - 1.8:
		return -1
	var col: int = -1
	for k: int in n:
		var hk: int = roll(h, k)
		var ox: float = (octet(hk, 0) * 2.0 - 1.0) * spread
		var oy: float = (octet(hk, 8) * 2.0 - 1.0) * 1.5
		var bh: float = min_h + (max_h - min_h) * octet(hk, 16)
		var lean: float = (octet(hk, 24) * 2.0 - 1.0) * (spread * 0.8)
		var curve: float = (octet(hk, 32) * 2.0 - 1.0) * (spread * 0.55)
		var bw: float = w * (0.8 + 0.45 * octet(hk, 40))
		var hit: Variant = blade(px, py, bx + ox, by + oy, bh, lean, curve, bw)
		if hit != null:
			var hv: Vector2 = hit
			var off: int = ramp_off
			if alt_off >= 0 and (k & 1) == 1:
				off = alt_off
			col = pal[off + blade_tone(hv.x, hv.y)]
	return col


## Cress tuft (creek): thin stems fanning from one root, each tipped with a round leaflet.
static func cress_tuft(seed: int, salt: int, x: float, y: float, chance: float, pal: PackedInt32Array) -> int:
	var cx: int = ifloor(x * (1.0 / 30.0))
	var cy: int = ifloor(y * (1.0 / 24.0))
	var ox: float = x + 0.5 - float(cx) * 30.0
	var oy: float = y + 0.5 - float(cy) * 24.0
	var h: int = hash2(seed ^ salt, cx, cy)
	if octet(h, 0) >= chance:
		return -1
	var bx: float = 13.0 + octet(h, 8) * 5.0
	var by: float = 14.0 + octet(h, 16) * 5.0
	if absf(ox - bx) > 12.6 or oy > by + 1.6 or oy < by - 13.2:
		return -1
	var n: int = 4 + (ushr(h, 24) % 3)
	var col: int = -1
	for k: int in n:
		var hk: int = roll(h, k)
		var d: int = 8 + int(octet(hk, 0) * 7.0)
		var ux: float = DX16[d & 15]
		var uy: float = DY16[d & 15]
		var ln: float = 5.0 + octet(hk, 8) * 4.0
		var tip_x: float = bx + ux * ln
		var tip_y: float = by + uy * ln
		var hit: Variant = capsule(ox, oy, bx, by, ux, uy, ln, 1.0, 0.75)
		if hit != null:
			col = pal[P_PLANT + (2 if float(hit) < -0.15 else 0)]
		var lr: float = 1.9 + octet(hk, 16) * 0.8
		var tone: int = soft_blob(ox, oy, tip_x, tip_y, lr, lr * 0.86, 0.22, -0.42)
		if tone >= 0:
			col = pal[P_PLANT + tone]
	return col


## Wrack + dry dune-grass wisp (beach): dried leaf lobes with a few short straw blades.
static func wrack_tuft(seed: int, salt: int, x: float, y: float, chance: float, pal: PackedInt32Array) -> int:
	var cx: int = ifloor(x * (1.0 / 28.0))
	var cy: int = ifloor(y * (1.0 / 22.0))
	var ox: float = x + 0.5 - float(cx) * 28.0
	var oy: float = y + 0.5 - float(cy) * 22.0
	var h: int = hash2(seed ^ salt, cx, cy)
	if octet(h, 0) >= chance:
		return -1
	var bx: float = 10.0 + octet(h, 8) * 8.0
	var by: float = 14.0 + octet(h, 16) * 4.0
	var col: int = -1
	for k: int in 2:
		var hk: int = roll(h, k + 8)
		var lx: float = bx - 5.0 + octet(hk, 0) * 10.0
		var ly: float = by - 2.0 + octet(hk, 8) * 2.0
		var rx: float = 2.4 + octet(hk, 16) * 1.2
		var ry: float = 1.2 + octet(hk, 24) * 0.5
		var c: int = leaf_blob(ox, oy, lx, ly, rx, ry, pal, P_LEAF)
		if c >= 0:
			col = c
	var c2: int = tuft(ox, oy, bx, by, h, 3, 4.0, 8.0, 3.0, 1.7, pal, P_PLANT_ALT, -1)
	if c2 >= 0:
		col = c2
	return col


## Reed / sedge stubble: upright short stems in dry stem (wood) and sedge (plant_alt) tones.
static func reed_clump(px: float, py: float, bx: float, by: float, h: int, n: int, min_h: float, max_h: float, spread: float, heads: bool, pal: PackedInt32Array) -> int:
	var reach: float = spread + 4.6
	if px < bx - reach or px > bx + reach or py > by + 1.8 or py < by - max_h - 3.0:
		return -1
	var col: int = -1
	var head_col: int = -1
	for k: int in n:
		var hk: int = roll(h, k)
		var ox: float = (octet(hk, 0) * 2.0 - 1.0) * spread
		var bh: float = min_h + (max_h - min_h) * octet(hk, 8)
		var lean: float = (octet(hk, 16) * 2.0 - 1.0) * 1.4
		var curve: float = (octet(hk, 24) * 2.0 - 1.0) * 0.7
		var stem_ramp: int = P_WOOD if (ushr(hk, 32) % 3) == 0 else P_PLANT_ALT
		var hit: Variant = blade(px, py, bx + ox, by, bh, lean, curve, 1.6)
		if hit != null:
			var hv: Vector2 = hit
			var tone: int
			if hv.y < -0.25 or hv.x > 0.90:
				tone = 2
			elif hv.y > 0.30:
				tone = 0
			else:
				tone = 1
			col = pal[stem_ramp + tone]
		if heads and ((ushr(hk, 33)) & 7) == 0:
			var hx: float = bx + ox + lean + curve
			var hy: float = by - bh + 1.0
			var eh: Variant = ellipse(px, py, hx, hy, 1.5, 2.1)
			if eh != null:
				var ev: Vector2 = eh
				var lit: float = -(ev.x * 0.7 + ev.y)
				var ht: int = 2 if lit > 0.20 else (1 if lit > -0.30 else 0)
				head_col = pal[P_ACCENT + ht]
	if head_col >= 0:
		return head_col
	return col


## Cattail clump: 2-3 thin olive stems topped with small rust seed heads plus sedge blades.
static func cattail_clump(px: float, py: float, bx: float, by: float, h: int, pal: PackedInt32Array) -> int:
	if px < bx - 11.0 or px > bx + 11.0 or py > by + 2.0 or py < by - 14.5:
		return -1
	var n: int = 2 + ((h >> 8) & 1)
	var col: int = -1
	var head_col: int = -1
	for k: int in n:
		var hk: int = roll(h, k)
		var ox: float = (octet(hk, 0) * 2.0 - 1.0) * 4.2
		var bh: float = 6.0 + octet(hk, 8) * 4.0
		var lean: float = (octet(hk, 16) * 2.0 - 1.0) * 1.0
		var curve: float = (octet(hk, 24) * 2.0 - 1.0) * 0.5
		var hit: Variant = blade(px, py, bx + ox, by, bh, lean, curve, 1.5)
		if hit != null:
			var hv: Vector2 = hit
			var tone: int
			if hv.y < -0.25 or hv.x > 0.90:
				tone = 2
			elif hv.y > 0.30:
				tone = 0
			else:
				tone = 1
			col = pal[P_PLANT_ALT + tone]
		var hx: float = bx + ox + lean + curve
		var hy: float = by - bh + 1.4
		var hdx: float = px - hx
		var hdy: float = py - hy
		var hx2: float = 1.55 * 1.55
		var hy2: float = 2.6 * 2.6
		if hdx * hdx / hx2 + hdy * hdy / hy2 <= 1.0:
			var lit: float = -hdx / 1.55 - hdy / 2.6
			var ht: int = 3 if lit > 0.45 else (2 if lit > -0.25 else 1)
			head_col = pal[P_ACCENT + ht]
		if absf(hdx) < 0.8 and hdy > 1.8 and hdy < 3.0:
			head_col = pal[P_ACCENT + 0]
	var c2: int = tuft(px, py, bx, by, roll(h, 9), 2, 3.5, 6.0, 2.6, 1.7, pal, P_PLANT_ALT, -1)
	if c2 >= 0:
		col = c2
	if head_col >= 0:
		return head_col
	return col


## Radial root tangle around a lit central knob, with 1 px umber contours.
static func root_tangle(px: float, py: float, cx: float, cy: float, h: int, n: int, min_len: float, max_len: float, r0: float, r1: float, pal: PackedInt32Array, ramp_off: int, knob_r: float, knob_off: int) -> int:
	var reach: float = max_len + r0 + 1.4
	if absf(px - cx) > reach or absf(py - cy) > reach:
		return -1
	var inner: int = -1
	var outer: bool = false
	var dir0: int = int(octet(h, 0) * 16.0)
	var step: int = 16 / maxi(n, 1)
	for k: int in n:
		var hk: int = roll(h, 24 + k)
		var jitter: int = (ushr(h, 16 + (k & 7))) & 1
		var d_a: int = (dir0 + k * step + jitter) & 15
		var ux: float = DX16[d_a]
		var uy: float = DY16[d_a]
		var total: float = min_len + (max_len - min_len) * octet(hk, 0)
		var l1: float = total * (0.42 + 0.16 * octet(hk, 8))
		var l2: float = total - l1
		var bend: int = 1 + int(octet(hk, 16) * 3.0)
		var d_b: int = ((d_a + bend) & 15) if ((hk >> 24) & 1) == 0 else ((d_a + 16 - bend) & 15)
		var ux2: float = DX16[d_b]
		var uy2: float = DY16[d_b]
		var rm: float = r0 + (r1 - r0) * 0.42
		var mx: float = cx + ux * l1
		var my: float = cy + uy * l1
		var a: Variant = capsule_band(px, py, cx, cy, ux, uy, l1, r0, rm)
		var b: Variant = capsule_band(px, py, mx, my, ux2, uy2, l2, rm, r1)
		var hit: Variant = null
		if a != null and b != null:
			var av: Vector3 = a
			var bv: Vector3 = b
			hit = a if (av.z != 0.0 or bv.z == 0.0) else b
		elif a != null:
			hit = a
		elif b != null:
			hit = b
		if hit != null:
			var hv: Vector3 = hit
			if hv.z != 0.0:
				var tone: int = 2 if hv.y < -0.28 else (0 if hv.y > 0.30 else 1)
				inner = pal[ramp_off + tone]
			else:
				outer = true
	if knob_r > 0.0:
		var kr: float = knob_r
		var kry: float = knob_r * 0.88
		var dx: float = px - cx
		var dy: float = py - cy
		var kx2: float = kr * kr
		var ky2: float = kry * kry
		if dx * dx * ky2 + dy * dy * kx2 <= kx2 * ky2:
			var lit: float = -(dx * kry + dy * kr)
			var rxy: float = kr * kry
			var tone2: int = 2 if lit > 0.35 * rxy else (1 if lit > -0.30 * rxy else 0)
			return pal[knob_off + tone2]
		var ox: float = kr + 1.05
		var oy: float = kry + 1.05
		if dx * dx * oy * oy + dy * dy * ox * ox <= ox * ox * oy * oy:
			return pal[P_OUTLINE]
	if inner >= 0:
		return inner
	if outer:
		return pal[P_OUTLINE]
	return -1


## Lily-root bundle: dark rhizome knob with 3-4 thin pale bending roots fanning downward.
static func lily_roots(px: float, py: float, cx: float, cy: float, h: int, pal: PackedInt32Array) -> int:
	if absf(px - cx) > 18.0 or absf(py - cy) > 18.0:
		return -1
	var knee: int = int(octet(h, 0) * 5.0)
	var n: int = 3 + ((h >> 8) & 1)
	var step: int = 8 / maxi(n, 1)
	var inner: int = -1
	var rim: bool = false
	for k: int in n:
		var hk: int = roll(h, 16 + k)
		var jitter: int = (ushr(h, 12 + (k & 3))) & 1
		var d_a: int = (knee + k * step + jitter) & 15
		var ux: float = DX16[d_a]
		var uy: float = DY16[d_a]
		var total: float = 8.5 + octet(hk, 0) * 5.5
		var l1: float = total * (0.45 + 0.15 * octet(hk, 8))
		var l2: float = total - l1
		var bend: int = 1 + int(octet(hk, 16) * 2.0)
		var d_b: int = ((d_a + bend) & 15) if ((hk >> 24) & 1) == 0 else ((d_a + 16 - bend) & 15)
		var ux2: float = DX16[d_b]
		var uy2: float = DY16[d_b]
		var mx: float = cx + ux * l1
		var my: float = cy + uy * l1
		var a: Variant = capsule_band(px, py, cx, cy, ux, uy, l1, 1.55, 1.25)
		var b: Variant = capsule_band(px, py, mx, my, ux2, uy2, l2, 1.25, 0.95)
		var hit: Variant = null
		if a != null and b != null:
			var av: Vector3 = a
			var bv: Vector3 = b
			hit = a if (av.z != 0.0 or bv.z == 0.0) else b
		elif a != null:
			hit = a
		elif b != null:
			hit = b
		if hit != null:
			var hv: Vector3 = hit
			if hv.z != 0.0:
				var tone: int = 2 if hv.y < -0.15 else (0 if hv.y > 0.35 else 1)
				inner = pal[P_ACCENT + 1 + tone]
			else:
				rim = true
	var kr: float = 2.6 + octet(h, 12) * 0.6
	var kry: float = kr * 0.86
	var dx: float = px - cx
	var dy: float = py - cy
	var kx2: float = kr * kr
	var ky2: float = kry * kry
	if dx * dx * ky2 + dy * dy * kx2 <= kx2 * ky2:
		var lit: float = -(dx * kry + dy * kr)
		var rxy: float = kr * kry
		var tone2: int = 2 if lit > 0.30 * rxy else (1 if lit > -0.35 * rxy else 0)
		return pal[P_WOOD + tone2]
	var ox: float = kr + 1.0
	var oy: float = kry + 1.0
	if dx * dx * oy * oy + dy * dy * ox * ox <= ox * ox * oy * oy:
		return pal[P_OUTLINE]
	if inner >= 0:
		return inner
	if rim:
		return pal[P_ACCENT + 0]
	return -1


## Mostly-horizontal log direction: 50% flat, 25% up-right, 25% down-right.
static func log_dir(h: int) -> int:
	var m: int = (h >> 40) & 3
	if m == 0 or m == 1:
		return 0
	if m == 2:
		return 15
	return 1


## Log / branch / driftwood piece; -1 when not covered.
static func log_piece(px: float, py: float, cx: float, cy: float, half_len: float, r: float, dir_idx: int, h: int, pal: PackedInt32Array, ramp_off: int, hollow: bool, moss_off: int, stubs: bool) -> int:
	var ux: float = DX16[dir_idx & 15]
	var uy: float = DY16[dir_idx & 15]
	var ln: float = half_len * 2.0
	var sx: float = cx - ux * half_len
	var sy: float = cy - uy * half_len
	var reach_x: float = half_len * absf(ux) + r + 1.5
	var reach_y: float = half_len * absf(uy) + r * 2.9 + 1.8
	if absf(px - cx) > reach_x or absf(py - cy) > reach_y:
		return -1
	var col: int = -1
	var outer: bool = false
	var body_shadow: bool = false
	var hit: Variant = capsule_band(px, py, sx, sy, ux, uy, ln, r * 0.82, r)
	if hit != null:
		var hv: Vector3 = hit
		if hv.z != 0.0:
			var t: float = hv.x
			var side: float = hv.y
			var tone: int = 2 if side < -0.36 else (0 if side > 0.38 else 1)
			var grain: float = side + 0.05 - 0.14 * wave(t * 4.5 + octet(h, 0) * 3.0)
			if absf(grain) < 0.07 and tone == 1:
				tone = 0
			if t > 0.90:
				if absf(side) < 0.38:
					tone = 0
				elif absf(side) < 0.70:
					tone = 2
			elif t < 0.10 and absf(side) < 0.38:
				tone = 1
			var c: int = pal[ramp_off + tone]
			if moss_off >= 0 and side < -0.30 + 0.14 * wave(t * 6.0 + 0.4):
				c = pal[moss_off + (2 if side < -0.60 else 1)]
			if hollow and t > 0.78:
				var ex: float = px - (sx + ux * ln)
				var ey: float = py - (sy + uy * ln)
				var along: float = ex * ux + ey * uy
				var lat: float = ex * -uy + ey * ux
				var ha: float = along / (0.48 * r)
				var hl: float = lat / (0.64 * r)
				if ha * ha + hl * hl <= 1.0:
					return pal[P_OUTLINE]
			col = c
		else:
			outer = true
	elif capsule(px - 1.1, py - 1.5, sx, sy, ux, uy, ln, r * 0.82, r) != null:
		body_shadow = true
	var stub_outer: bool = false
	if stubs:
		var stub_dirs: Array = [11, 13] if ((h >> 44) & 1) == 0 else [13, 11]
		for k: int in 2:
			var d: int = stub_dirs[k]
			var dux: float = DX16[d & 15]
			var duy: float = DY16[d & 15]
			var at: float = 0.34 if k == 0 else 0.66
			var bx: float = sx + ux * ln * at
			var by: float = sy + uy * ln * at
			var sl: float = r * (1.7 - 0.35 * float(k))
			var shit: Variant = capsule_band(px, py, bx, by, dux, duy, sl, 0.52 * r, 0.34 * r)
			if shit != null:
				var shv: Vector3 = shit
				if shv.z != 0.0:
					var stone_t: int = 2 if shv.y < -0.28 else (0 if shv.y > 0.32 else 1)
					return pal[ramp_off + stone_t]
				stub_outer = true
	if col >= 0:
		return col
	if outer or stub_outer:
		return pal[P_OUTLINE]
	if body_shadow:
		return pal[P_STONE + 0]
	return -1


static func _accent_branch_tone(pal: PackedInt32Array, t: float, side: float) -> int:
	var tone: int
	if side < -0.30 or (t > 0.84 and side < 0.25):
		tone = 3
	elif side > 0.34:
		tone = 0 if side > 0.74 else 1
	else:
		tone = 2
	return pal[P_ACCENT + tone]


## Branching coral: vertical trunk with 3-4 angled child branches and occasional sub-tips.
static func coral_branch(px: float, py: float, base_x: float, base_y: float, h: int, scale: float, pal: PackedInt32Array) -> int:
	var len0: float = (8.5 + octet(h, 0) * 3.0) * scale
	var reach_y: float = len0 + 10.0 * scale + 4.5
	if py > base_y + 3.6 * scale or py < base_y - reach_y or absf(px - base_x) > 12.0 * scale + 3.0:
		return -1
	var inner: int = -1
	var outer: bool = false
	var r_tr: float = 2.6 * scale
	var hit: Variant = capsule_band(px, py, base_x, base_y, 0.0, -1.0, len0, r_tr, r_tr * 0.78)
	if hit != null:
		var hv: Vector3 = hit
		if hv.z != 0.0:
			inner = _accent_branch_tone(pal, hv.x, hv.y)
		else:
			outer = true
	var nb: int = 3 + ((h >> 4) & 1)
	for k: int in nb:
		var hk: int = roll(h, k + 1)
		var d: int = 11
		if k == 1:
			d = 13
		elif k == 2:
			d = 10
		elif k >= 3:
			d = 14
		var ux: float = DX16[d]
		var uy: float = DY16[d]
		var at: float = 0.30 + 0.20 * float(k) + 0.08 * octet(hk, 0)
		var ax: float = base_x
		var ay: float = base_y - len0 * minf(at, 0.92)
		var blen: float = (4.8 + 3.6 * octet(hk, 8)) * scale
		var r_b: float = 1.7 * scale
		var h2: Variant = capsule_band(px, py, ax, ay, ux, uy, blen, r_b, r_b * 0.55)
		if h2 != null:
			var v2: Vector3 = h2
			if v2.z != 0.0:
				inner = _accent_branch_tone(pal, v2.x * 0.5 + 0.4, v2.y)
			else:
				outer = true
		if (k & 1) == 0 or octet(hk, 16) < 0.5:
			var dd: int = d + (1 if (k & 1) == 0 else 15)
			var ux2: float = DX16[dd & 15]
			var uy2: float = DY16[dd & 15]
			var tx: float = ax + ux * blen * 0.7
			var ty: float = ay + uy * blen * 0.7
			var sl: float = blen * 0.55
			var h3: Variant = capsule_band(px, py, tx, ty, ux2, uy2, sl, r_b * 0.68, r_b * 0.36)
			if h3 != null:
				var v3: Vector3 = h3
				if v3.z != 0.0:
					inner = _accent_branch_tone(pal, 0.85, v3.y)
				else:
					outer = true
	if inner >= 0:
		return inner
	if outer:
		return pal[P_OUTLINE]
	return -1


## Brain coral blob: accent ramp with hard-stepped meandering groove bands and 1 px contour.
static func coral_blob(px: float, py: float, cx: float, cy: float, r: float, h: int, pal: PackedInt32Array) -> int:
	var dx: float = px - cx
	var dy: float = py - cy
	var reach: float = r + 1.4
	if absf(dx) > reach or absf(dy) > reach:
		return -1
	var rx: float = r
	var ry: float = r * 0.82
	var e: float = (dx / rx) * (dx / rx) + (dy / ry) * (dy / ry)
	if e > 1.0:
		var ox: float = rx + 1.1
		var oy: float = ry + 1.1
		if (dx / ox) * (dx / ox) + (dy / oy) * (dy / oy) <= 1.0:
			return pal[P_OUTLINE]
		return -1
	var lit: float = -(dx + dy) / (rx + ry)
	var tone: int = 3 if lit > 0.26 else (2 if lit > -0.05 else (1 if lit > -0.42 else 0))
	var groove: float = wave((dx * 0.55 + dy * 0.83) * 0.16 + 0.45 * wave((dx * 0.83 - dy * 0.55) * 0.11 + octet(h, 0) * 5.0))
	if groove > 0.46 and tone > 1:
		tone -= 1
	elif groove < -0.58 and tone < 3 and lit > -0.12:
		tone += 1
	return pal[P_ACCENT + tone]


## Anemone flower: two rings of short tentacle capsules around a lit centre disc.
static func anemone(px: float, py: float, cx: float, cy: float, h: int, r: float, pal: PackedInt32Array) -> int:
	var reach: float = r + 4.0
	if absf(px - cx) > reach or absf(py - cy) > reach:
		return -1
	var dir0: int = int(octet(h, 0) * 16.0)
	var inner: int = -1
	var outer: bool = false
	for ring: int in 2:
		for k: int in 8:
			var d: int = (dir0 + k * 2 + ring) & 15
			var ux: float = DX16[d]
			var uy: float = DY16[d]
			var hk: int = roll(h, ring * 8 + k)
			var ln: float
			if ring == 0:
				ln = r * (0.72 + 0.28 * octet(hk, 0))
			else:
				ln = r * (0.38 + 0.22 * octet(hk, 0))
			var ax: float = cx + ux * 1.4
			var ay: float = cy + uy * 1.4
			var hit: Variant = capsule_band(px, py, ax, ay, ux, uy, ln, 1.55, 1.15)
			if hit != null:
				var hv: Vector3 = hit
				if hv.z != 0.0:
					var tone: int = 2 if hv.x > 0.18 else 1
					var c: int
					if hv.x > 0.64:
						c = pal[P_ACCENT + 3]
					else:
						c = pal[P_WOOD + mini(tone, 2)]
					if c != pal[P_ACCENT + 3] and hv.y > 0.42 and hv.x > 0.20:
						c = pal[P_WOOD + maxi(tone - 1, 0)]
					inner = c
				else:
					outer = true
	var dx: float = px - cx
	var dy: float = py - cy
	var rx: float = 3.0
	var ry: float = 2.7
	var rx2: float = rx * rx
	var ry2: float = ry * ry
	if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2:
		var lit: float = -(dx * ry + dy * rx)
		var rxy: float = rx * ry
		var tone2: int = 2 if lit > 0.30 * rxy else (1 if lit > -0.30 * rxy else 0)
		return pal[P_WOOD + tone2]
	var ox: float = rx + 1.05
	var oy: float = ry + 1.05
	if dx * dx * oy * oy + dy * dy * ox * ox <= ox * ox * oy * oy:
		return pal[P_OUTLINE]
	if inner >= 0:
		return inner
	if outer:
		return pal[P_OUTLINE]
	return -1


## Pine cone: ribbed oval in the accent ramp with scale rows and 1 px contour.
static func pine_cone(px: float, py: float, cx: float, cy: float, r: float, pal: PackedInt32Array) -> int:
	var rx: float = r
	var ry: float = r * 1.3
	var dx: float = px - cx
	var dy: float = py - cy
	if absf(dx) > rx + 1.3 or absf(dy) > ry + 1.3:
		return -1
	var e: float = (dx / rx) * (dx / rx) + (dy / ry) * (dy / ry)
	if e > 1.0:
		var ox: float = rx + 1.05
		var oy: float = ry + 1.05
		if (dx / ox) * (dx / ox) + (dy / oy) * (dy / oy) <= 1.0:
			return pal[P_OUTLINE]
		return -1
	var lit: float = -(dx + dy) / (rx + ry + 1.0)
	var tone: int = 3 if lit > 0.28 else (2 if lit > -0.06 else (1 if lit > -0.42 else 0))
	var row: int = ifloor(dy * 0.42)
	var off: float = 0.0 if (row & 1) == 0 else 0.5
	var col: int = ifloor(dx * 0.40 + off)
	if (col & 1) == 0 and tone > 1:
		tone -= 1
	return pal[P_ACCENT + tone]


## Fan of pine needles: thin capsules fanning up-screen from a small base, plant_alt ramp.
static func needles(px: float, py: float, bx: float, by: float, h: int, n: int, ln: float, pal: PackedInt32Array) -> int:
	var reach: float = ln * 1.25 + 2.5
	if px < bx - reach or px > bx + reach or py > by + 2.2 or py < by - reach:
		return -1
	var col: int = -1
	for k: int in n:
		var hk: int = roll(h, k)
		var d: int = 9 + int(octet(hk, 0) * 7.0)
		var ux: float = DX16[d & 15]
		var uy: float = DY16[d & 15]
		var l: float = ln * (0.7 + 0.5 * octet(hk, 8))
		var ex: float = bx + (octet(hk, 16) * 2.0 - 1.0) * 1.2
		var ey: float = by + (octet(hk, 24) * 2.0 - 1.0) * 0.8
		var hit: Variant = capsule(px, py, ex, ey, ux, uy, l, 1.05, 0.70)
		if hit != null:
			var side: float = hit
			var tone: int = 2 if side < -0.20 else (0 if side > 0.35 else 1)
			col = pal[P_PLANT_ALT + tone]
	return col



# ============================================================================
# Per-family detail stacks (topmost layer first), mirroring details.rs 1:1
# ============================================================================

## Riverbed: rare sunken branch -> leaf drifts -> green waterweed tufts.
static func det_riverbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD0010000
	var q: float = _quiet(depth)
	var cx: int = ifloor(x * (1.0 / 100.0))
	var cy: int = ifloor(y * (1.0 / 62.0))
	var h: int = hash2(seed ^ (s | 2), cx, cy)
	if depth <= 0.26 and octet(h, 0) < 0.22:
		var ox: float = x + 0.5 - float(cx) * 100.0
		var oy: float = y + 0.5 - float(cy) * 62.0
		var fx: float = 33.0 + octet(h, 8) * 34.0
		var fy: float = 26.0 + octet(h, 16) * 10.0
		var hl: float = 20.0 + octet(h, 24) * 6.0
		var r: float = 3.4 + octet(h, 32) * 1.0
		var c: int = log_piece(ox, oy, fx, fy, hl, r, log_dir(h), h, pal, P_WOOD, false, -1, true)
		if c >= 0:
			return c
	var drift: float = drift_mask(rnd, patch, x, y)
	var c2: int = leaf_litter(seed, s | 3, x, y, 20.0, 14.0, _gated(0.56 * q, drift, 0.05), pal, P_LEAF)
	if c2 >= 0:
		return c2
	cx = ifloor(x * (1.0 / 42.0))
	cy = ifloor(y * (1.0 / 34.0))
	h = hash2(seed ^ (s | 5), cx, cy)
	if octet(h, 0) < _gated(0.78 * q, _mask_of(patch, 0.06), 0.06):
		var ox2: float = x + 0.5 - float(cx) * 42.0
		var oy2: float = y + 0.5 - float(cy) * 34.0
		var bx: float = 14.0 + octet(h, 8) * 14.0
		var by: float = 20.0 + octet(h, 16) * 11.0
		var n: int = 4 + ((h >> 24) & 3)
		var c3: int = tuft(ox2, oy2, bx, by, h, n, 8.0, 14.0, 5.0, 2.3, pal, P_PLANT, -1)
		if c3 >= 0:
			return c3
	return -1


## Creekbed: glint -> rare small twig -> leaf drifts -> round-leaf cress tufts.
static func det_creekbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD0020000
	var q: float = _quiet(depth)
	var c: int = glint(seed, s | 1, x, y, 27.0, 23.0, 0.12, pal)
	if c >= 0:
		return c
	var cx: int = ifloor(x * (1.0 / 46.0))
	var cy: int = ifloor(y * (1.0 / 28.0))
	var h: int = hash2(seed ^ (s | 2), cx, cy)
	if depth <= 0.26 and octet(h, 0) < 0.09:
		var ox: float = x + 0.5 - float(cx) * 46.0
		var oy: float = y + 0.5 - float(cy) * 28.0
		var fx: float = 16.0 + octet(h, 8) * 14.0
		var fy: float = 13.0 + octet(h, 16) * 2.0
		var hl: float = 6.0 + octet(h, 24) * 3.5
		var r: float = 1.3 + octet(h, 32) * 0.5
		var c2: int = log_piece(ox, oy, fx, fy, hl, r, log_dir(h), h, pal, P_WOOD, false, -1, false)
		if c2 >= 0:
			return c2
	var drift: float = drift_mask(rnd, patch, x, y)
	var c3: int = leaf_litter(seed, s | 3, x, y, 20.0, 14.0, _gated(0.48 * q, drift, 0.05), pal, P_LEAF)
	if c3 >= 0:
		return c3
	return cress_tuft(seed, s | 4, x, y, _gated(0.64 * q, _mask_of(patch, 0.05), 0.07), pal)


## Pond floor: glint -> duckweed mats -> leaf drifts -> lily-root bundles -> rare twig -> waterweed tufts.
static func det_pondfloor(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD0030000
	var q: float = _quiet(depth)
	var c: int = glint(seed, s | 1, x, y, 33.0, 28.0, 0.08, pal)
	if c >= 0:
		return c
	var c1: int = duckweed_mats(seed, s | 2, x, y, _gated(0.66 * q, _mask_of(patch, 0.10), 0.05), pal, P_PLANT)
	if c1 >= 0:
		return c1
	var drift: float = drift_mask(rnd, patch, x, y)
	var c2: int = leaf_litter(seed, s | 3, x, y, 20.0, 14.0, _gated(0.42 * q, drift, 0.05), pal, P_LEAF)
	if c2 >= 0:
		return c2
	var cx: int = ifloor(x * (1.0 / 70.0))
	var cy: int = ifloor(y * (1.0 / 58.0))
	var h: int = hash2(seed ^ (s | 4), cx, cy)
	if octet(h, 0) < _gated(0.34 * q, _mask_of(patch, 0.02), 0.05):
		var ox: float = x + 0.5 - float(cx) * 70.0
		var oy: float = y + 0.5 - float(cy) * 58.0
		var fx: float = 18.0 + octet(h, 8) * 34.0
		var fy: float = 18.0 + octet(h, 16) * 22.0
		var c3: int = lily_roots(ox, oy, fx, fy, h, pal)
		if c3 >= 0:
			return c3
	cx = ifloor(x * (1.0 / 56.0))
	cy = ifloor(y * (1.0 / 34.0))
	h = hash2(seed ^ (s | 5), cx, cy)
	if depth <= 0.26 and octet(h, 0) < 0.06:
		var ox2: float = x + 0.5 - float(cx) * 56.0
		var oy2: float = y + 0.5 - float(cy) * 34.0
		var fx2: float = 16.0 + octet(h, 8) * 24.0
		var fy2: float = 12.0 + octet(h, 16) * 10.0
		var hl: float = 8.0 + octet(h, 24) * 4.0
		var r: float = 1.4 + octet(h, 32) * 0.5
		var c4: int = log_piece(ox2, oy2, fx2, fy2, hl, r, log_dir(h), h, pal, P_WOOD, false, -1, false)
		if c4 >= 0:
			return c4
	cx = ifloor(x * (1.0 / 42.0))
	cy = ifloor(y * (1.0 / 34.0))
	h = hash2(seed ^ (s | 6), cx, cy)
	if octet(h, 0) < _gated(0.66 * q, _mask_of(patch, 0.05), 0.06):
		var ox3: float = x + 0.5 - float(cx) * 42.0
		var oy3: float = y + 0.5 - float(cy) * 34.0
		var bx: float = 14.0 + octet(h, 8) * 14.0
		var by: float = 20.0 + octet(h, 16) * 11.0
		var n: int = 5 + ((h >> 24) & 3)
		var c5: int = tuft(ox3, oy3, bx, by, h, n, 8.0, 14.0, 5.0, 2.3, pal, P_PLANT, -1)
		if c5 >= 0:
			return c5
	return -1


## Alpine tarn: glint -> pine cones -> needle sprays -> sparse cold waterweed.
static func det_tarnbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD0040000
	var q: float = _quiet(depth)
	var c: int = glint(seed, s | 1, x, y, 30.0, 26.0, 0.10, pal)
	if c >= 0:
		return c
	var drift: float = drift_mask(rnd, patch, x, y)
	var cx: int = ifloor(x * (1.0 / 24.0))
	var cy: int = ifloor(y * (1.0 / 20.0))
	var h: int = hash2(seed ^ (s | 2), cx, cy)
	if octet(h, 0) < _gated(0.28 * q, drift, 0.06):
		var ox: float = x + 0.5 - float(cx) * 24.0
		var oy: float = y + 0.5 - float(cy) * 20.0
		var fx: float = 6.0 + octet(h, 8) * 12.0
		var fy: float = 6.0 + octet(h, 16) * 8.0
		var r: float = 2.5 + octet(h, 24) * 1.0
		var c2: int = pine_cone(ox, oy, fx, fy, r, pal)
		if c2 >= 0:
			return c2
	cx = ifloor(x * (1.0 / 22.0))
	cy = ifloor(y * (1.0 / 18.0))
	h = hash2(seed ^ (s | 3), cx, cy)
	if octet(h, 0) < _gated(0.54 * q, drift, 0.08):
		var ox2: float = x + 0.5 - float(cx) * 22.0
		var oy2: float = y + 0.5 - float(cy) * 18.0
		var bx: float = 9.5 + octet(h, 8) * 3.0
		var by: float = 11.0 + octet(h, 16) * 2.0
		var n: int = 4 + ((h >> 24) & 1)
		var c3: int = needles(ox2, oy2, bx, by, h, n, 5.6, pal)
		if c3 >= 0:
			return c3
	cx = ifloor(x * (1.0 / 42.0))
	cy = ifloor(y * (1.0 / 34.0))
	h = hash2(seed ^ (s | 4), cx, cy)
	if octet(h, 0) < _gated(0.55 * q, _mask_of(patch, 0.08), 0.05):
		var ox3: float = x + 0.5 - float(cx) * 42.0
		var oy3: float = y + 0.5 - float(cy) * 34.0
		var bx2: float = 16.0 + octet(h, 8) * 10.0
		var by2: float = 23.0 + octet(h, 16) * 7.0
		var n2: int = 3 + ((h >> 24) & 1)
		var c4: int = tuft(ox3, oy3, bx2, by2, h, n2, 5.0, 10.0, 4.0, 2.0, pal, P_PLANT, -1)
		if c4 >= 0:
			return c4
	return -1


## Swamp bed: duckweed mats -> decayed leaf drifts -> bog-iron nodules -> root tangles -> drowned hollow log.
static func det_swampbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD0050000
	var q: float = _quiet(depth)
	var c: int = duckweed_mats(seed, s | 1, x, y, _gated(0.46 * q, _mask_of(patch, 0.02), 0.05), pal, P_PLANT)
	if c >= 0:
		return c
	var drift: float = drift_mask(rnd, patch, x, y)
	var c1: int = leaf_litter(seed, s | 2, x, y, 20.0, 14.0, _gated(0.42 * q, drift, 0.06), pal, P_LEAF)
	if c1 >= 0:
		return c1
	var cx: int = ifloor(x * (1.0 / 30.0))
	var cy: int = ifloor(y * (1.0 / 22.0))
	var h: int = hash2(seed ^ (s | 3), cx, cy)
	if octet(h, 0) < _gated(0.42 * q, _mask_of(patch, 0.10), 0.05):
		var ox: float = x + 0.5 - float(cx) * 30.0
		var oy: float = y + 0.5 - float(cy) * 22.0
		var n: int = 1 + ((h >> 8) & 1)
		var col: int = -1
		var any_outer: bool = false
		for k: int in n:
			var hk: int = roll(h, k)
			var fx: float = 6.0 + octet(hk, 0) * 18.0
			var fy: float = 6.0 + octet(hk, 8) * 10.0
			var r: float = 2.0 + octet(hk, 16) * 1.4
			var dx: float = ox - fx
			var dy: float = oy - fy
			var rx: float = r
			var ry: float = r * 0.86
			var rx2: float = rx * rx
			var ry2: float = ry * ry
			if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2:
				var lit: float = -(dx * ry + dy * rx)
				var rxy: float = rx * ry
				var tone: int = 3 if lit > 0.32 * rxy else (2 if lit > -0.12 * rxy else (1 if lit > -0.55 * rxy else 0))
				col = pal[P_ACCENT + tone]
			else:
				var oxr: float = rx + 1.05
				var oyr: float = ry + 1.05
				var ox2: float = oxr * oxr
				var oy2: float = oyr * oyr
				if dx * dx * oy2 + dy * dy * ox2 <= ox2 * oy2:
					any_outer = true
		if col >= 0:
			return col
		if any_outer:
			return pal[P_OUTLINE]
	cx = ifloor(x * (1.0 / 96.0))
	cy = ifloor(y * (1.0 / 70.0))
	h = hash2(seed ^ (s | 5), cx, cy)
	if octet(h, 0) < _gated(0.34 * q, _mask_of(patch, 0.0), 0.06):
		var ox2: float = x + 0.5 - float(cx) * 96.0
		var oy2: float = y + 0.5 - float(cy) * 70.0
		var fx2: float = 32.0 + octet(h, 8) * 32.0
		var fy2: float = 32.0 + octet(h, 16) * 6.0
		var c2: int = root_tangle(ox2, oy2, fx2, fy2, h, 4, 16.0, 26.0, 3.8, 1.8, pal, P_WOOD, 5.6, P_WOOD)
		if c2 >= 0:
			return c2
	cx = ifloor(x * (1.0 / 126.0))
	cy = ifloor(y * (1.0 / 80.0))
	h = hash2(seed ^ (s | 6), cx, cy)
	if depth <= 0.26 and octet(h, 0) < 0.20:
		var ox3: float = x + 0.5 - float(cx) * 126.0
		var oy3: float = y + 0.5 - float(cy) * 80.0
		var fx3: float = 42.0 + octet(h, 8) * 42.0
		var fy3: float = 36.0 + octet(h, 16) * 8.0
		var hl: float = 26.0 + octet(h, 24) * 6.0
		var r2: float = 6.0 + octet(h, 32) * 1.2
		var c3: int = log_piece(ox3, oy3, fx3, fy3, hl, r2, log_dir(h), h, pal, P_WOOD, true, P_MOSS, true)
		if c3 >= 0:
			return c3
	return -1


## Marsh bed: pool-gated puddle glints -> clustered cattail/sedge stubble -> waterweed sprouts -> rare root clumps.
static func det_marshbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD0060000
	var q: float = _quiet(depth)
	var pool: float = wave(y * (1.0 / 34.0) + wave(x * (1.0 / 84.0) + octet(rnd, 0) * 7.0 + 0.3) * 0.18 + octet(rnd, 0) * 2.0) * 0.55 + patch * 0.62
	var wet: float = smooth01((pool - 0.40) * 3.5 + 0.5)
	var c: int = glint(seed, s | 1, x, y, 20.0, 16.0, 0.30 * wet * q, pal)
	if c >= 0:
		return c
	var ph: float = octet(rnd, 32)
	var aux: float = wave(x * (1.0 / 112.0) + y * (1.0 / 52.0) + ph * 4.0)
	var reed_mask: float = smooth01((aux + patch * 0.35) * 1.5 + 0.1)
	var cx: int = ifloor(x * (1.0 / 40.0))
	var cy: int = ifloor(y * (1.0 / 32.0))
	var h: int = hash2(seed ^ (s | 5), cx, cy)
	if octet(h, 0) < _gated(0.42 * q, reed_mask, 0.02):
		var ox: float = x + 0.5 - float(cx) * 40.0
		var oy: float = y + 0.5 - float(cy) * 32.0
		var bx: float = 13.0 + octet(h, 8) * 14.0
		var by: float = 22.0 + octet(h, 16) * 6.0
		var c1: int = cattail_clump(ox, oy, bx, by, h, pal)
		if c1 >= 0:
			return c1
	cx = ifloor(x * (1.0 / 32.0))
	cy = ifloor(y * (1.0 / 26.0))
	h = hash2(seed ^ (s | 2), cx, cy)
	if octet(h, 0) < _gated(0.88 * q, reed_mask, 0.05):
		var ox2: float = x + 0.5 - float(cx) * 32.0
		var oy2: float = y + 0.5 - float(cy) * 26.0
		var bx2: float = 10.0 + octet(h, 8) * 11.0
		var by2: float = 19.0 + octet(h, 16) * 5.0
		var n: int = 5 + ((h >> 24) & 1)
		var c2: int = reed_clump(ox2, oy2, bx2, by2, h, n, 5.0, 12.0, 4.6, false, pal)
		if c2 >= 0:
			return c2
	cx = ifloor(x * (1.0 / 30.0))
	cy = ifloor(y * (1.0 / 26.0))
	h = hash2(seed ^ (s | 4), cx, cy)
	if octet(h, 0) < _gated(0.36 * q, _mask_of(patch, 0.05), 0.04):
		var ox3: float = x + 0.5 - float(cx) * 30.0
		var oy3: float = y + 0.5 - float(cy) * 26.0
		var bx3: float = 11.0 + octet(h, 8) * 8.0
		var by3: float = 15.0 + octet(h, 16) * 7.0
		var n2: int = 2 + ((h >> 24) & 1)
		var c3: int = tuft(ox3, oy3, bx3, by3, h, n2, 4.0, 8.0, 3.0, 1.9, pal, P_PLANT, -1)
		if c3 >= 0:
			return c3
	cx = ifloor(x * (1.0 / 46.0))
	cy = ifloor(y * (1.0 / 36.0))
	h = hash2(seed ^ (s | 3), cx, cy)
	if octet(h, 0) < 0.07:
		var ox4: float = x + 0.5 - float(cx) * 46.0
		var oy4: float = y + 0.5 - float(cy) * 36.0
		var fx: float = 15.0 + octet(h, 8) * 16.0
		var fy: float = 15.0 + octet(h, 16) * 6.0
		var c4: int = root_tangle(ox4, oy4, fx, fy, h, 4, 6.0, 10.0, 2.2, 1.1, pal, P_WOOD, 2.8, P_WOOD)
		if c4 >= 0:
			return c4
	return -1


## Beach shore: wet-margin swash glints -> shell-hash drift beds -> clustered shells -> rare starfish -> wrack -> driftwood.
static func det_beachshore(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD0070000
	var q: float = _quiet(depth)
	if depth < 0.08:
		var c0: int = glint(seed, s | 1, x, y, 14.0, 11.0, 0.10, pal)
		if c0 >= 0:
			return c0
	var drift: float = drift_mask(rnd, patch, x, y)
	var c: int = shell_hash_beds(seed, s | 2, x, y, _gated(0.56 * q, drift, 0.04), 0.10, pal)
	if c >= 0:
		return c
	var cx: int = ifloor(x * (1.0 / 26.0))
	var cy: int = ifloor(y * (1.0 / 20.0))
	var h: int = hash2(seed ^ (s | 3), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.34 * q, drift, 0.03):
		var ox: float = x + 0.5 - float(cx) * 26.0
		var oy: float = y + 0.5 - float(cy) * 20.0
		var fx: float = 7.0 + octet(h, 8) * 12.0
		var fy: float = 5.0 + octet(h, 16) * 10.0
		var r: float = 2.8 + octet(h, 24) * 1.0
		var kind: int = ushr(h, 32) % 3
		var c1: int = shell(ox, oy, fx, fy, r, kind, pal)
		if c1 >= 0:
			return c1
	cx = ifloor(x * (1.0 / 84.0))
	cy = ifloor(y * (1.0 / 64.0))
	h = hash2(seed ^ (s | 4), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.30 * q, drift, 0.02):
		var ox2: float = x + 0.5 - float(cx) * 84.0
		var oy2: float = y + 0.5 - float(cy) * 64.0
		var fx2: float = 8.0 + octet(h, 8) * 68.0
		var fy2: float = 8.0 + octet(h, 16) * 48.0
		var r2: float = 4.8 + octet(h, 24) * 0.6
		var variant: int = (h >> 32) & 1
		var c2: int = starfish(ox2, oy2, fx2, fy2, r2, variant, pal)
		if c2 >= 0:
			return c2
	var c3: int = wrack_tuft(seed, s | 5, x, y, _gated(0.42 * q, drift, 0.05), pal)
	if c3 >= 0:
		return c3
	cx = ifloor(x * (1.0 / 96.0))
	cy = ifloor(y * (1.0 / 56.0))
	h = hash2(seed ^ (s | 6), cx, cy)
	if depth <= 0.26 and octet(h, 0) < 0.14:
		var ox3: float = x + 0.5 - float(cx) * 96.0
		var oy3: float = y + 0.5 - float(cy) * 56.0
		var fx3: float = 32.0 + octet(h, 8) * 32.0
		var fy3: float = 25.0 + octet(h, 16) * 6.0
		var hl: float = 20.0 + octet(h, 24) * 6.0
		var r3: float = 3.4 + octet(h, 32) * 1.0
		var c4: int = log_piece(ox3, oy3, fx3, fy3, hl, r3, log_dir(h), h, pal, P_WOOD, false, -1, true)
		if c4 >= 0:
			return c4
	return -1


## Ocean seabed: shell-hash drift beds -> shells -> starfish -> coral -> seagrass meadows.
static func det_oceanseabed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD0080000
	var q: float = _quiet(depth)
	var drift: float = drift_mask(rnd, patch, x, y)
	var c: int = shell_hash_beds(seed, s | 2, x, y, _gated(0.42 * q, drift, 0.03), 0.08, pal)
	if c >= 0:
		return c
	var cx: int = ifloor(x * (1.0 / 28.0))
	var cy: int = ifloor(y * (1.0 / 22.0))
	var h: int = hash2(seed ^ (s | 3), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.30 * q, drift, 0.03):
		var ox: float = x + 0.5 - float(cx) * 28.0
		var oy: float = y + 0.5 - float(cy) * 22.0
		var fx: float = 7.0 + octet(h, 8) * 14.0
		var fy: float = 6.0 + octet(h, 16) * 10.0
		var r: float = 2.8 + octet(h, 24) * 1.0
		var kind: int = ushr(h, 32) % 3
		var c1: int = shell(ox, oy, fx, fy, r, kind, pal)
		if c1 >= 0:
			return c1
	cx = ifloor(x * (1.0 / 84.0))
	cy = ifloor(y * (1.0 / 64.0))
	h = hash2(seed ^ (s | 4), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.26 * q, drift, 0.02):
		var ox2: float = x + 0.5 - float(cx) * 84.0
		var oy2: float = y + 0.5 - float(cy) * 64.0
		var fx2: float = 8.0 + octet(h, 8) * 68.0
		var fy2: float = 8.0 + octet(h, 16) * 48.0
		var r2: float = 4.8 + octet(h, 24) * 0.6
		var variant: int = (h >> 32) & 1
		var c2: int = starfish(ox2, oy2, fx2, fy2, r2, variant, pal)
		if c2 >= 0:
			return c2
	cx = ifloor(x * (1.0 / 48.0))
	cy = ifloor(y * (1.0 / 42.0))
	h = hash2(seed ^ (s | 5), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.34 * q, _mask_of(patch, 0.10), 0.04):
		var ox3: float = x + 0.5 - float(cx) * 48.0
		var oy3: float = y + 0.5 - float(cy) * 42.0
		if ((h >> 8) & 1) == 0:
			var bx: float = 17.0 + octet(h, 16) * 14.0
			var by: float = 30.0 + octet(h, 24) * 6.0
			var c3: int = coral_branch(ox3, oy3, bx, by, h, 0.88, pal)
			if c3 >= 0:
				return c3
		else:
			var fx3: float = 10.0 + octet(h, 16) * 28.0
			var fy3: float = 10.0 + octet(h, 24) * 22.0
			var r3: float = 4.4 + octet(h, 32) * 1.8
			var c4: int = coral_blob(ox3, oy3, fx3, fy3, r3, h, pal)
			if c4 >= 0:
				return c4
	cx = ifloor(x * (1.0 / 56.0))
	cy = ifloor(y * (1.0 / 46.0))
	h = hash2(seed ^ (s | 7), cx, cy)
	var meadow: float = smooth01((patch - 0.10) * 2.8 + 0.5)
	if octet(h, 0) < 0.95 * meadow * q:
		var ox4: float = x + 0.5 - float(cx) * 56.0
		var oy4: float = y + 0.5 - float(cy) * 46.0
		var bx2: float = 22.0 + octet(h, 8) * 12.0
		var by2: float = 25.0 + octet(h, 16) * 15.0
		var n: int = 6 + (ushr(h, 24) % 3)
		var c5: int = tuft(ox4, oy4, bx2, by2, h, n, 11.0, 20.0, 7.0, 2.7, pal, P_PLANT, P_PLANT_ALT)
		if c5 >= 0:
			return c5
	return -1


## Tide pool: glint -> shells -> starfish -> anemones / coral -> sea-lettuce tufts.
static func det_tidepoolbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD0090000
	var q: float = _quiet(depth)
	var c: int = glint(seed, s | 1, x, y, 27.0, 23.0, 0.10, pal)
	if c >= 0:
		return c
	var crit: float = smooth01((wave(x * (1.0 / 118.0) + y * (1.0 / 84.0) + octet(rnd, 24) * 4.0) + patch * 0.4) * 1.6 + 0.1)
	var cx: int = ifloor(x * (1.0 / 28.0))
	var cy: int = ifloor(y * (1.0 / 22.0))
	var h: int = hash2(seed ^ (s | 2), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.20 * q, crit, 0.03):
		var ox: float = x + 0.5 - float(cx) * 28.0
		var oy: float = y + 0.5 - float(cy) * 22.0
		var fx: float = 8.0 + octet(h, 8) * 12.0
		var fy: float = 7.0 + octet(h, 16) * 8.0
		var r: float = 2.8 + octet(h, 24) * 1.0
		var kind: int = ushr(h, 32) % 3
		var c1: int = shell(ox, oy, fx, fy, r, kind, pal)
		if c1 >= 0:
			return c1
	cx = ifloor(x * (1.0 / 80.0))
	cy = ifloor(y * (1.0 / 60.0))
	h = hash2(seed ^ (s | 3), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.24 * q, crit, 0.02):
		var ox2: float = x + 0.5 - float(cx) * 80.0
		var oy2: float = y + 0.5 - float(cy) * 60.0
		var fx2: float = 10.0 + octet(h, 8) * 60.0
		var fy2: float = 10.0 + octet(h, 16) * 40.0
		var r2: float = 5.0 + octet(h, 24) * 0.8
		var variant: int = (h >> 32) & 1
		var c2: int = starfish(ox2, oy2, fx2, fy2, r2, variant, pal)
		if c2 >= 0:
			return c2
	cx = ifloor(x * (1.0 / 30.0))
	cy = ifloor(y * (1.0 / 28.0))
	h = hash2(seed ^ (s | 4), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.24 * q, crit, 0.02):
		var ox3: float = x + 0.5 - float(cx) * 30.0
		var oy3: float = y + 0.5 - float(cy) * 28.0
		var fx3: float = 11.0 + octet(h, 8) * 8.0
		var fy3: float = 11.0 + octet(h, 16) * 6.0
		var r3: float = 4.6 + octet(h, 24) * 1.6
		var c3: int = anemone(ox3, oy3, fx3, fy3, h, r3, pal)
		if c3 >= 0:
			return c3
	cx = ifloor(x * (1.0 / 34.0))
	cy = ifloor(y * (1.0 / 28.0))
	h = hash2(seed ^ (s | 5), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.30 * q, crit, 0.02):
		var ox4: float = x + 0.5 - float(cx) * 34.0
		var oy4: float = y + 0.5 - float(cy) * 28.0
		var fx4: float = 10.0 + octet(h, 8) * 14.0
		var fy4: float = 10.0 + octet(h, 16) * 8.0
		var r4: float = 4.6 + octet(h, 24) * 1.8
		var c4: int = coral_blob(ox4, oy4, fx4, fy4, r4, h, pal)
		if c4 >= 0:
			return c4
	cx = ifloor(x * (1.0 / 46.0))
	cy = ifloor(y * (1.0 / 42.0))
	h = hash2(seed ^ (s | 6), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.32 * q, crit, 0.02):
		var ox5: float = x + 0.5 - float(cx) * 46.0
		var oy5: float = y + 0.5 - float(cy) * 42.0
		var bx: float = 17.0 + octet(h, 8) * 12.0
		var by: float = 30.0 + octet(h, 16) * 6.0
		var scale: float = 0.95 + octet(h, 24) * 0.20
		var c5: int = coral_branch(ox5, oy5, bx, by, h, scale, pal)
		if c5 >= 0:
			return c5
	cx = ifloor(x * (1.0 / 38.0))
	cy = ifloor(y * (1.0 / 32.0))
	h = hash2(seed ^ (s | 8), cx, cy)
	if octet(h, 0) < _gated(0.44 * q, _mask_of(patch, 0.04), 0.05):
		var ox6: float = x + 0.5 - float(cx) * 38.0
		var oy6: float = y + 0.5 - float(cy) * 32.0
		var bx2: float = 13.0 + octet(h, 8) * 12.0
		var by2: float = 19.0 + octet(h, 16) * 9.0
		var col: int = -1
		for k: int in 2:
			var hk: int = roll(h, k + 8)
			var lx: float = bx2 - 3.5 + octet(hk, 0) * 7.0
			var ly: float = by2 - 2.0 + octet(hk, 8) * 2.0
			var c6: int = leaf_blob(ox6, oy6, lx, ly, 3.4 + octet(hk, 16) * 1.0, 1.5 + octet(hk, 24) * 0.5, pal, P_LEAF)
			if c6 >= 0:
				col = c6
		var n: int = 4 + ((h >> 24) & 1)
		var c7: int = tuft(ox6, oy6, bx2, by2, h, n, 6.0, 12.0, 4.0, 2.5, pal, P_PLANT, P_PLANT_ALT)
		if c7 >= 0:
			col = c7
		if col >= 0:
			return col
	return -1


## Cenote floor: glint -> shells -> coral rubble -> aquatic fern tufts -> submerged roots.
static func det_cenotefloor(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD00A0000
	var q: float = _quiet(depth)
	var c: int = glint(seed, s | 1, x, y, 31.0, 26.0, 0.10, pal)
	if c >= 0:
		return c
	var cx: int = ifloor(x * (1.0 / 30.0))
	var cy: int = ifloor(y * (1.0 / 24.0))
	var h: int = hash2(seed ^ (s | 2), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.20 * q, _mask_of(patch, 0.08), 0.03):
		var ox: float = x + 0.5 - float(cx) * 30.0
		var oy: float = y + 0.5 - float(cy) * 24.0
		var fx: float = 8.0 + octet(h, 8) * 14.0
		var fy: float = 7.0 + octet(h, 16) * 10.0
		var r: float = 2.8 + octet(h, 24) * 1.0
		var kind: int = ushr(h, 32) % 3
		var c1: int = shell(ox, oy, fx, fy, r, kind, pal)
		if c1 >= 0:
			return c1
	cx = ifloor(x * (1.0 / 26.0))
	cy = ifloor(y * (1.0 / 20.0))
	h = hash2(seed ^ (s | 3), cx, cy)
	if depth <= 0.36 and octet(h, 0) < _gated(0.30 * q, _mask_of(patch, 0.06), 0.04):
		var ox2: float = x + 0.5 - float(cx) * 26.0
		var oy2: float = y + 0.5 - float(cy) * 20.0
		var n: int = 1 + ((h >> 8) & 1)
		var col: int = -1
		var any_outer: bool = false
		for k: int in n:
			var hk: int = roll(h, k)
			var fx2: float = 6.0 + octet(hk, 0) * 14.0
			var fy2: float = 5.0 + octet(hk, 8) * 10.0
			var r2: float = 1.9 + octet(hk, 16) * 1.2
			var dx: float = ox2 - fx2
			var dy: float = oy2 - fy2
			var rx: float = r2
			var ry: float = r2 * 1.15
			var rx2: float = rx * rx
			var ry2: float = ry * ry
			if dx * dx * ry2 + dy * dy * rx2 <= rx2 * ry2:
				var lit: float = -(dx * ry + dy * rx)
				var rxy: float = rx * ry
				var tone: int = 3 if lit > 0.30 * rxy else (2 if lit > -0.15 * rxy else (1 if lit > -0.55 * rxy else 0))
				col = pal[P_ACCENT + tone]
			else:
				var oxr: float = rx + 1.0
				var oyr: float = ry + 1.0
				var ox3: float = oxr * oxr
				var oy3: float = oyr * oyr
				if dx * dx * oy3 + dy * dy * ox3 <= ox3 * oy3:
					any_outer = true
		if col >= 0:
			return col
		if any_outer:
			return pal[P_OUTLINE]
	cx = ifloor(x * (1.0 / 46.0))
	cy = ifloor(y * (1.0 / 36.0))
	h = hash2(seed ^ (s | 4), cx, cy)
	if octet(h, 0) < _gated(0.74 * q, _mask_of(patch, 0.05), 0.06):
		var ox4: float = x + 0.5 - float(cx) * 46.0
		var oy4: float = y + 0.5 - float(cy) * 36.0
		var bx: float = 18.0 + octet(h, 8) * 10.0
		var by: float = 19.0 + octet(h, 16) * 11.0
		var n2: int = 5 + ((h >> 24) & 3)
		var c2: int = tuft(ox4, oy4, bx, by, h, n2, 8.0, 13.0, 5.5, 2.2, pal, P_PLANT, P_PLANT_ALT)
		if c2 >= 0:
			return c2
	cx = ifloor(x * (1.0 / 86.0))
	cy = ifloor(y * (1.0 / 60.0))
	h = hash2(seed ^ (s | 6), cx, cy)
	if octet(h, 0) < _gated(0.34 * q, _mask_of(patch, 0.05), 0.04):
		var ox5: float = x + 0.5 - float(cx) * 86.0
		var oy5: float = y + 0.5 - float(cy) * 60.0
		var fx3: float = 24.0 + octet(h, 8) * 38.0
		var fy3: float = 24.0 + octet(h, 16) * 12.0
		var c3: int = root_tangle(ox5, oy5, fx3, fy3, h, 5, 10.0, 19.0, 2.6, 1.3, pal, P_WOOD, 3.8, P_WOOD)
		if c3 >= 0:
			return c3
	return -1


## Oasis bed: glint -> clustered dates -> palm shoots -> rare date-palm root tangles.
static func det_oasisbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD00B0000
	var q: float = _quiet(depth)
	var c: int = glint(seed, s | 1, x, y, 27.0, 22.0, 0.10, pal)
	if c >= 0:
		return c
	var cx: int = ifloor(x * (1.0 / 30.0))
	var cy: int = ifloor(y * (1.0 / 22.0))
	var h: int = hash2(seed ^ (s | 2), cx, cy)
	if octet(h, 0) < _gated(0.30 * q, _mask_of(patch, 0.05), 0.04):
		var ox: float = x + 0.5 - float(cx) * 30.0
		var oy: float = y + 0.5 - float(cy) * 22.0
		var n: int = 2 + (ushr(h, 8) % 3)
		var col: int = -1
		for k: int in n:
			var hk: int = roll(h, k)
			var fx: float = 5.0 + octet(hk, 0) * 20.0
			var fy: float = 5.0 + octet(hk, 8) * 12.0
			var rx: float = 1.5 + octet(hk, 16) * 0.5
			var ry: float = 1.15 + octet(hk, 24) * 0.4
			var eh: Variant = ellipse(ox, oy, fx, fy, rx, ry)
			if eh != null:
				var ev: Vector2 = eh
				var tone: int = 1 if ev.y > 0.35 else (3 if ev.x + ev.y < -0.15 else 2)
				col = pal[P_ACCENT + tone]
		if col >= 0:
			return col
	cx = ifloor(x * (1.0 / 34.0))
	cy = ifloor(y * (1.0 / 28.0))
	h = hash2(seed ^ (s | 4), cx, cy)
	if octet(h, 0) < _gated(0.36 * q, _mask_of(patch, 0.05), 0.04):
		var ox2: float = x + 0.5 - float(cx) * 34.0
		var oy2: float = y + 0.5 - float(cy) * 28.0
		var bx: float = 14.0 + octet(h, 8) * 6.0
		var by: float = 17.0 + octet(h, 16) * 7.0
		var n2: int = 3 + ((h >> 24) & 1)
		var c1: int = tuft(ox2, oy2, bx, by, h, n2, 6.0, 11.0, 4.0, 2.1, pal, P_PLANT, P_PLANT_ALT)
		if c1 >= 0:
			return c1
	cx = ifloor(x * (1.0 / 92.0))
	cy = ifloor(y * (1.0 / 66.0))
	h = hash2(seed ^ (s | 5), cx, cy)
	if octet(h, 0) < _gated(0.32 * q, _mask_of(patch, 0.04), 0.04):
		var ox3: float = x + 0.5 - float(cx) * 92.0
		var oy3: float = y + 0.5 - float(cy) * 66.0
		var fx2: float = 30.0 + octet(h, 8) * 32.0
		var fy2: float = 30.0 + octet(h, 16) * 6.0
		var c2: int = root_tangle(ox3, oy3, fx2, fy2, h, 5, 14.0, 24.0, 3.4, 1.6, pal, P_WOOD, 5.2, P_WOOD)
		if c2 >= 0:
			return c2
	return -1


## Plunge pool: glint -> rare drift branch -> moss cushions -> sparse waterweed.
static func det_plungepoolbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD00C0000
	var q: float = _quiet(depth)
	var c: int = glint(seed, s | 1, x, y, 22.0, 18.0, 0.14, pal)
	if c >= 0:
		return c
	var cx: int = ifloor(x * (1.0 / 88.0))
	var cy: int = ifloor(y * (1.0 / 54.0))
	var h: int = hash2(seed ^ (s | 2), cx, cy)
	if depth <= 0.26 and octet(h, 0) < 0.075:
		var ox: float = x + 0.5 - float(cx) * 88.0
		var oy: float = y + 0.5 - float(cy) * 54.0
		var fx: float = 25.0 + octet(h, 8) * 38.0
		var fy: float = 20.0 + octet(h, 16) * 14.0
		var hl: float = 14.0 + octet(h, 24) * 5.0
		var r: float = 2.6 + octet(h, 32) * 0.8
		var c1: int = log_piece(ox, oy, fx, fy, hl, r, log_dir(h), h, pal, P_WOOD, false, -1, true)
		if c1 >= 0:
			return c1
	var c2: int = moss_cushions(seed, s | 3, x, y, _gated(0.38 * q, _mask_of(patch, 0.06), 0.04), pal)
	if c2 >= 0:
		return c2
	cx = ifloor(x * (1.0 / 40.0))
	cy = ifloor(y * (1.0 / 32.0))
	h = hash2(seed ^ (s | 4), cx, cy)
	if octet(h, 0) < _gated(0.42 * q, _mask_of(patch, 0.06), 0.04):
		var ox2: float = x + 0.5 - float(cx) * 40.0
		var oy2: float = y + 0.5 - float(cy) * 32.0
		var bx: float = 14.0 + octet(h, 8) * 12.0
		var by: float = 19.0 + octet(h, 16) * 9.0
		var n: int = 3 + ((h >> 24) & 1)
		var c3: int = tuft(ox2, oy2, bx, by, h, n, 6.0, 11.0, 4.2, 2.1, pal, P_PLANT, -1)
		if c3 >= 0:
			return c3
	return -1


## Hot spring: mineral sparkle glints only.
static func det_hotspringbed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	return glint(seed, 0xD00D0000 | 1, x, y, 20.0, 16.0, 0.14, pal)


## Frozen lake: ice glints -> sparse leaf drifts -> clustered frozen-in reeds -> a few sticks.
static func det_frozenlakebed(seed: int, rnd: int, patch: float, x: float, y: float, depth: float, pal: PackedInt32Array) -> int:
	var s: int = 0xD00E0000
	var q: float = _quiet(depth)
	var c: int = glint(seed, s | 1, x, y, 24.0, 19.0, 0.12, pal)
	if c >= 0:
		return c
	var drift: float = drift_mask(rnd, patch, x, y)
	var c1: int = leaf_litter(seed, s | 2, x, y, 22.0, 15.0, _gated(0.30 * q, drift, 0.04), pal, P_LEAF)
	if c1 >= 0:
		return c1
	var cx: int = ifloor(x * (1.0 / 36.0))
	var cy: int = ifloor(y * (1.0 / 30.0))
	var h: int = hash2(seed ^ (s | 3), cx, cy)
	if octet(h, 0) < _gated(0.46 * q, drift, 0.04):
		var ox: float = x + 0.5 - float(cx) * 36.0
		var oy: float = y + 0.5 - float(cy) * 30.0
		var bx: float = 9.0 + octet(h, 8) * 18.0
		var by: float = 20.0 + octet(h, 16) * 6.0
		var n: int = 3 + ((h >> 24) & 1)
		var c2: int = reed_clump(ox, oy, bx, by, h, n, 6.0, 12.0, 4.0, false, pal)
		if c2 >= 0:
			return c2
	cx = ifloor(x * (1.0 / 50.0))
	cy = ifloor(y * (1.0 / 30.0))
	h = hash2(seed ^ (s | 4), cx, cy)
	if depth <= 0.26 and octet(h, 0) < 0.12:
		var ox2: float = x + 0.5 - float(cx) * 50.0
		var oy2: float = y + 0.5 - float(cy) * 30.0
		var fx: float = 16.0 + octet(h, 8) * 18.0
		var fy: float = 13.0 + octet(h, 16) * 4.0
		var hl: float = 7.0 + octet(h, 24) * 4.0
		var r: float = 1.3 + octet(h, 32) * 0.6
		var c3: int = log_piece(ox2, oy2, fx, fy, hl, r, log_dir(h), h, pal, P_WOOD, false, -1, false)
		if c3 >= 0:
			return c3
	return -1


# ============================================================================
# Top-level bed painter (pixel.rs)
# ============================================================================

const KIND_SALT := -7046029254386353131  # 0x9E37_79B9_7F4A_7C15 (u64)


## Paint one world-anchored bed pixel: packed RGB int. `kind`: BedKind 0..13; `d`: 0..1.
static func pixel(seed: int, kind: int, x: float, y: float, depth: float) -> int:
	_init_tables()
	var d: float = 0.0 if is_nan(depth) else clampf(depth, 0.0, 1.0)
	var pal: PackedInt32Array = PALS[kind % 14]
	var k: int = kind % 14
	var rnd: int = mix64(seed ^ (k * KIND_SALT))
	if k == 0:
		return _bed_riverbed(seed, rnd, x, y, d, pal)
	if k == 1:
		return _bed_creekbed(seed, rnd, x, y, d, pal)
	if k == 2:
		return _bed_pondfloor(seed, rnd, x, y, d, pal)
	if k == 3:
		return _bed_tarnbed(seed, rnd, x, y, d, pal)
	if k == 4:
		return _bed_swampbed(seed, rnd, x, y, d, pal)
	if k == 5:
		return _bed_marshbed(seed, rnd, x, y, d, pal)
	if k == 6:
		return _bed_beachshore(seed, rnd, x, y, d, pal)
	if k == 7:
		return _bed_oceanseabed(seed, rnd, x, y, d, pal)
	if k == 8:
		return _bed_tidepoolbed(seed, rnd, x, y, d, pal)
	if k == 9:
		return _bed_cenotefloor(seed, rnd, x, y, d, pal)
	if k == 10:
		return _bed_oasisbed(seed, rnd, x, y, d, pal)
	if k == 11:
		return _bed_plungepoolbed(seed, rnd, x, y, d, pal)
	if k == 12:
		return _bed_hotspringbed(seed, rnd, x, y, d, pal)
	return _bed_frozenlakebed(seed, rnd, x, y, d, pal)


static func _finish_bed(c: int, seed: int, rnd: int, patch: float, x: float, y: float, d: float, pal: PackedInt32Array, det: Callable) -> int:
	# ground -> stones -> details (details only below DETAIL_CUTOFF)
	return c


static func _apply_stones(spec: Array, seed: int, patch: float, x: float, y: float, d: float, pal: PackedInt32Array, c: int) -> int:
	var s: int = stones_apply(spec, seed, patch, x, y, d, pal)
	return s if s >= 0 else c


static func _bed_riverbed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_RIVER_FX, P_RIVER_FY, rnd, x, y)
	var c: int = ground_riverbed(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[0], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_riverbed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_creekbed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_CREEK_FX, P_CREEK_FY, rnd, x, y)
	var c: int = ground_creekbed(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[1], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_creekbed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_pondfloor(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_POND_FX, P_POND_FY, rnd, x, y)
	var c: int = ground_pondfloor(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[2], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_pondfloor(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_tarnbed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_TARN_FX, P_TARN_FY, rnd, x, y)
	var c: int = ground_tarnbed(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[3], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_tarnbed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_swampbed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_SWAMP_FX, P_SWAMP_FY, rnd, x, y)
	var c: int = ground_swampbed(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[4], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_swampbed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_marshbed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_MARSH_FX, P_MARSH_FY, rnd, x, y)
	var c: int = ground_marshbed(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[5], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_marshbed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_beachshore(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_BEACH_FX, P_BEACH_FY, rnd, x, y)
	var c: int = ground_beachshore(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[6], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_beachshore(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_oceanseabed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_OCEAN_FX, P_OCEAN_FY, rnd, x, y)
	var c: int = ground_oceanseabed(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[7], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_oceanseabed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_tidepoolbed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_TIDE_FX, P_TIDE_FY, rnd, x, y)
	var c: int = ground_tidepool(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[8], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_tidepoolbed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_cenotefloor(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_CENOTE_FX, P_CENOTE_FY, rnd, x, y)
	var c: int = ground_cenotefloor(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[9], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_cenotefloor(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_oasisbed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_OASIS_FX, P_OASIS_FY, rnd, x, y)
	var c: int = ground_oasisbed(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[10], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_oasisbed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_plungepoolbed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_PLUNGE_FX, P_PLUNGE_FY, rnd, x, y)
	var c: int = ground_plungepool(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[11], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_plungepoolbed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


static func _bed_hotspringbed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var rr: float = hotspring_rr(rnd, x, y)
	var c: int = ground_hotspring(seed, rnd, rr, x, y, d, pal)
	var s: int = stones_apply(STONES[12], seed, -rr, x, y, d, pal)
	if s >= 0:
		c = s
	if d < DETAIL_CUTOFF:
		var s2: int = det_hotspringbed(seed, rnd, 0.0, x, y, d, pal)
		if s2 >= 0:
			return s2
	return c


static func _bed_frozenlakebed(seed: int, rnd: int, x: float, y: float, d: float, pal: PackedInt32Array) -> int:
	var patch: float = patch_at(P_FROZEN_FX, P_FROZEN_FY, rnd, x, y)
	var c: int = ground_frozenlake(seed, rnd, patch, x, y, d, pal)
	c = _apply_stones(STONES[13], seed, patch, x, y, d, pal, c)
	if d < DETAIL_CUTOFF:
		var s: int = det_frozenlakebed(seed, rnd, patch, x, y, d, pal)
		if s >= 0:
			return s
	return c


# ============================================================================
# Generated tables
# ============================================================================

## Water-bed palettes (port of crates/water_beds/src/palettes.rs).
## Per kind (BedKind order) a flat PackedInt32Array(38) of packed RGB ints:
##   ground 4 (0..3), stone 4 (4..7), pebble way w tone t (8 + w*3 + t),
##   moss 3 (17), plant 3 (20), plant_alt 3 (23), leaf 3 (26), wood 3 (29),
##   accent 4 (32), outline (36), glint (37).
static func _build_pals() -> void:
	PALS = [
		PackedInt32Array([5531764, 7374998, 8166572, 9745602, 4604466, 6841934, 8948848, 11056798, 4347496, 5798030, 7380664, 6314054, 8420454, 10659472, 4747404, 6067382, 8043742, 2509356, 3175502, 4103810, 4085780, 5407784, 6860374, 2646108, 3573892, 5024432, 1981548, 2513048, 3440836, 1583684, 2507882, 3564692, 2111592, 2642580, 3438792, 5812470, 1055791, 15268592]),  # RIVERBED
		PackedInt32Array([7899264, 10137256, 11979462, 13689566, 6573112, 8941140, 11179128, 13681322, 7891036, 10391682, 12761774, 6457506, 8301768, 10408170, 6840386, 8815202, 10922124, 3824692, 4883544, 6203018, 4745238, 6591532, 8830560, 3435592, 4494446, 5945500, 2377832, 3172500, 4493504, 2110538, 3166832, 4355226, 3164248, 4352126, 5934760, 8568534, 1187120, 16776692]),  # CREEKBED
		PackedInt32Array([5271676, 7642792, 9484484, 11457244, 2767936, 4217952, 5799556, 8038062, 4084820, 5666424, 7379616, 4218486, 5537950, 7382726, 3293788, 4612738, 6325930, 2643510, 3440732, 4761742, 3169304, 3966002, 5288040, 4219430, 5540416, 7123572, 1722494, 2255020, 3446486, 1715262, 2639458, 3827340, 5009536, 6986410, 9618642, 12510960, 1121841, 14481660]),  # PONDFLOOR
		PackedInt32Array([9602160, 11970706, 13288112, 14341318, 5654072, 7890516, 10653818, 13812910, 7102548, 9734264, 12498598, 8295582, 10534086, 13296362, 6577222, 8814696, 11315860, 4608048, 6189644, 8034934, 5395480, 7239212, 9215576, 2902074, 3827804, 5148296, 2901596, 3957888, 5540520, 2634302, 3952224, 5665416, 3689558, 4875892, 6193812, 7643316, 1318446, 16776954]),  # TARNBED
		PackedInt32Array([2634280, 2837848, 3565686, 4753046, 2239532, 3294274, 4612702, 6325890, 2241602, 3165792, 4484740, 2505784, 3562582, 5013626, 2241618, 2903156, 4091034, 1720874, 2254408, 3183224, 1849930, 3037810, 4356762, 1984570, 2517084, 3574920, 1584712, 1983080, 2645648, 1582128, 2110536, 3034214, 1325660, 1726086, 2390708, 3843810, 989996, 12907756]),  # SWAMPBED
		PackedInt32Array([3428436, 4748412, 6066846, 7385278, 3163208, 4481638, 5931656, 7775404, 3563120, 4882582, 6595772, 3953234, 5534836, 7379098, 3033190, 4089484, 5671604, 2249792, 2913376, 3839114, 3038760, 3834436, 5153908, 2251862, 2784890, 3843240, 1851484, 2382976, 3178152, 1584704, 2377826, 3303562, 1849952, 2380938, 2913462, 4234466, 1121840, 14088950]),  # MARSHBED
		PackedInt32Array([3306664, 4758734, 6339816, 8443638, 3949130, 5529706, 7242382, 9349816, 4878476, 6855352, 9619168, 5001300, 6713462, 8820382, 3562628, 4882608, 7121624, 2381380, 3176550, 4233872, 3826220, 4884554, 6336120, 3298396, 4355714, 5676204, 2246248, 3040402, 4098752, 2111574, 3036798, 4356778, 5136032, 6980300, 10536682, 13166326, 1055792, 14875391]),  # BEACHSHORE
		PackedInt32Array([7374468, 9745074, 11061452, 12901602, 5524520, 7367230, 9342046, 11580556, 8820866, 10534058, 12508882, 6841408, 8947810, 11186318, 5660822, 7900356, 11323626, 3429926, 4224576, 5412458, 4743694, 6459930, 8175176, 6316066, 8160824, 9875554, 2508894, 3304070, 4494002, 2241086, 3427936, 5141642, 4474510, 7108286, 7250142, 9881838, 1449516, 16318450]),  # OCEANSEABED
		PackedInt32Array([5790292, 7895668, 10001044, 11712692, 5785634, 7496756, 9603152, 11710592, 6577208, 8552024, 10527360, 3561104, 4881598, 6728422, 6849166, 8956600, 11194590, 2906158, 3832398, 5019770, 4744218, 6066736, 8044132, 2643512, 3439196, 4891790, 2774074, 3437656, 4363392, 5909096, 7617694, 9332948, 3946142, 5004500, 6328564, 9620732, 1186346, 16449526]),  # TIDEPOOLBED
		PackedInt32Array([7372400, 8956072, 10536654, 11719900, 6578236, 8816740, 10530966, 12506314, 9349808, 11193042, 13034732, 8554582, 10398334, 12242098, 8163990, 10270396, 12244700, 4747318, 5410390, 6598278, 5534742, 7118894, 9227368, 3961408, 5019234, 6339220, 2645608, 3441296, 4761790, 2900564, 4219514, 6064294, 6059158, 8692934, 11061990, 12903668, 1318962, 16056319]),  # CENOTEFLOOR
		PackedInt32Array([2380426, 3308230, 5416680, 8310010, 2901096, 3825808, 5408444, 7647972, 3431556, 4488882, 6597340, 4873872, 6587580, 8827108, 2900572, 4087940, 5801648, 2381908, 2913396, 3707032, 3169316, 3965504, 5285488, 2249780, 2650202, 3313806, 1984106, 2384020, 3048642, 1583682, 2245222, 3170962, 2634882, 3164854, 3829476, 5678844, 1055792, 14613759]),  # OASISBED
		PackedInt32Array([7497820, 9735296, 11710116, 12895934, 5392446, 7628892, 9734782, 12235432, 6444618, 8944750, 11577498, 8552570, 10790560, 12765380, 6313016, 8681562, 11051140, 3821610, 4747332, 6067822, 5264922, 6978094, 8823896, 3036228, 3830886, 5150866, 2638934, 3432568, 4752544, 2240058, 3295322, 4876930, 7892040, 9734756, 11709580, 13553850, 1449514, 16580604]),  # PLUNGEPOOLBED
		PackedInt32Array([5403278, 8431290, 10930906, 11851492, 4479082, 6059662, 7641266, 9352910, 8947820, 10922124, 12633258, 6059660, 7903924, 9748184, 4616342, 5934778, 7779036, 3169388, 3965076, 5285054, 8552512, 10659944, 12504224, 3167356, 4223654, 5807316, 2643084, 3438776, 4759778, 2637922, 3693704, 5144244, 3823766, 4748986, 6856916, 9226476, 1318964, 15531263]),  # HOTSPRINGBED
		PackedInt32Array([8285780, 12890772, 14208698, 14603974, 5521978, 7364180, 9601654, 12234916, 6839380, 9207926, 11709088, 9081490, 11582138, 13819614, 6706242, 8812132, 11313294, 6318684, 8162942, 10400936, 8156750, 10263154, 12107426, 5140088, 6722206, 8698566, 3033196, 3957906, 5409466, 2766920, 4216426, 6060690, 8677452, 11178096, 13679772, 14734528, 1712686, 16776954]),  # FROZENLAKEBED
	]

## Stone layer specs (port of water_beds stones.rs specs). Per kind (BedKind order):
## [salt, [4 layers]] where each layer = [cw, ch, density, src(0 stone,1 pebble,2 way), src_way,
## outline(0 none,1 full,2 under,3 large), shape(0 flat,1 slab,2 mixed), moss, rmin, rmax,
## region(0 any,1 bars,2 low), region_th, layer_salt].
static func _build_stones() -> void:
	STONES = [
		[1895825409, [[58.0, 40.0, 0.3, 0, 0, 1, 1, 0.82, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.26, 1, 0, 3, 2, 0.22, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.22, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [8.0, 6.0, 0.92, 1, 0, 0, 0, 0.0, 0.48, 0.66, 1, 0.06, 4]]],  # RIVERBED
		[1895825410, [[58.0, 40.0, 0.06, 0, 0, 1, 1, 0.5, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.18, 1, 0, 3, 2, 0.1, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.34, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [8.0, 6.0, 0.85, 1, 0, 0, 0, 0.0, 0.48, 0.66, 1, 0.04, 4]]],  # CREEKBED
		[1895825411, [[58.0, 40.0, 0.24, 0, 0, 1, 1, 0.85, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.26, 1, 0, 3, 2, 0.3, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.38, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [58.0, 40.0, 0.0, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 0]]],  # PONDFLOOR
		[1895825412, [[58.0, 40.0, 0.26, 0, 0, 1, 1, 0.1, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.12, 1, 0, 3, 2, 0.03, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.22, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [8.0, 6.0, 0.7, 1, 0, 0, 0, 0.0, 0.48, 0.66, 1, 0.08, 4]]],  # TARNBED
		[1895825413, [[58.0, 40.0, 0.24, 0, 0, 1, 1, 0.82, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.3, 1, 0, 3, 2, 0.55, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.26, 1, 0, 0, 2, 0.25, 0.44, 0.68, 0, 0.0, 3], [58.0, 40.0, 0.0, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 0]]],  # SWAMPBED
		[1895825414, [[58.0, 40.0, 0.0, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 0], [26.0, 18.0, 0.05, 0, 0, 3, 2, 0.35, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.12, 1, 0, 0, 2, 0.15, 0.44, 0.68, 0, 0.0, 3], [58.0, 40.0, 0.0, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 0]]],  # MARSHBED
		[1895825415, [[58.0, 40.0, 0.08, 0, 0, 1, 1, 0.1, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.18, 1, 0, 3, 2, 0.0, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.28, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [8.0, 6.0, 0.5, 1, 0, 0, 0, 0.0, 0.48, 0.66, 1, 0.12, 4]]],  # BEACHSHORE
		[1895825416, [[58.0, 40.0, 0.2, 0, 0, 1, 1, 0.45, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.24, 1, 0, 3, 2, 0.3, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.26, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [8.0, 6.0, 0.5, 1, 0, 0, 0, 0.0, 0.48, 0.66, 1, 0.1, 4]]],  # OCEANSEABED
		[1895825417, [[58.0, 40.0, 0.82, 0, 0, 1, 1, 0.35, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.7, 1, 0, 3, 2, 0.3, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.22, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [58.0, 40.0, 0.0, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 0]]],  # TIDEPOOLBED
		[1895825418, [[58.0, 40.0, 0.38, 0, 0, 1, 1, 0.12, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.2, 1, 0, 3, 2, 0.1, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.2, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [58.0, 40.0, 0.0, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 0]]],  # CENOTEFLOOR
		[1895825419, [[58.0, 40.0, 0.06, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.12, 0, 0, 3, 2, 0.0, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.26, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [8.0, 6.0, 0.55, 1, 0, 0, 0, 0.0, 0.48, 0.66, 1, 0.08, 4]]],  # OASISBED
		[1895825420, [[58.0, 40.0, 0.72, 0, 0, 1, 1, 0.55, 0.46, 0.66, 1, 0.02, 1], [26.0, 18.0, 0.72, 1, 0, 3, 2, 0.35, 0.46, 0.72, 1, 0.02, 2], [13.0, 9.0, 0.26, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [8.0, 6.0, 0.85, 1, 0, 0, 0, 0.0, 0.48, 0.66, 1, 0.06, 4]]],  # PLUNGEPOOLBED
		[1895825421, [[58.0, 40.0, 0.38, 0, 0, 1, 1, 0.0, 0.46, 0.66, 2, -0.6, 1], [26.0, 18.0, 0.28, 0, 0, 3, 2, 0.0, 0.46, 0.72, 2, -0.6, 2], [13.0, 9.0, 0.1, 2, 2, 0, 2, 0.0, 0.44, 0.68, 2, -0.6, 3], [58.0, 40.0, 0.0, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 0]]],  # HOTSPRINGBED
		[1895825422, [[58.0, 40.0, 0.12, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 1], [26.0, 18.0, 0.04, 1, 0, 3, 2, 0.0, 0.46, 0.72, 0, 0.0, 2], [13.0, 9.0, 0.05, 1, 0, 0, 2, 0.0, 0.44, 0.68, 0, 0.0, 3], [58.0, 40.0, 0.0, 0, 0, 1, 1, 0.0, 0.46, 0.66, 0, 0.0, 0]]],  # FROZENLAKEBED
	]
