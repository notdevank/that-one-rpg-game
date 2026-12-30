class_name TsBiome
extends RefCounted
## Biome identities, climate classification and their art data for the smooth heightfield
## (port of crates/terrain_smooth/src/biome.rs). Pure data + pure functions.
##
## GDScript conventions
## --------------------
## * A biome is an `int` 0..8 in the Rust enum order (`Biome::ALL`). `enum B` below names
##   the indices; `from_index(i)` clamps like Rust, `biome_name(i)` returns "Unknown" out
##   of range like the WorldCore name tables.
## * RGB colours are `PackedInt32Array([r, g, b])` (0..255 ints, not 0..1 floats).
## * `biome_weights*` return `PackedFloat32Array(9)`; `dither_biome(weights, u)` -> int.
## * `biome_def(biome)` returns a shared `Dictionary` (do not mutate; `duplicate(true)`
##   to blend):
##     biome:int, name:String, ground:Array[6] of rgb, cliff:{hi,mid,shadow,deep,outline,
##     lip_hi,lip_mid,lip_shadow,accent}, ramp:{hi,mid,shadow,edge}, detail:int
##     (DetailStyle), detail_a/detail_b:rgb, props:Array[Vector2i(kind,weight)],
##     prop_chance:float, lip_depth:Vector2i(min,max), cave_chance:float.
## * DetailStyle / PropKind enums use the Rust declaration order (same ints).

enum B {
	EMERALD_MEADOW = 0,
	AUTUMN_WOODLAND = 1,
	BOREAL_TAIGA = 2,
	SNOWY_ALPINE = 3,
	GLOAMFEN_MARSH = 4,
	SUNLIT_SAVANNA = 5,
	SUNBAKED_DESERT = 6,
	RAINFOREST = 7,
	HIGHLAND_ROCK = 8,
}

enum DetailStyle {
	GRASS_TUFTS = 0,
	LEAF_LITTER = 1,
	PINE_NEEDLES = 2,
	SNOW_DRIFTS = 3,
	MARSH_TUFTS = 4,
	DRY_GRASS = 5,
	SAND_RIPPLES = 6,
	JUNGLE_TUFTS = 7,
	ROCK_LICHEN = 8,
}

enum PropKind {
	OAK = 0,
	AUTUMN_OAK = 1,
	PINE = 2,
	SNOW_PINE = 3,
	ACACIA = 4,
	JUNGLE_TREE = 5,
	DEAD_TREE = 6,
	CACTUS = 7,
	ROCK = 8,
	BUSH = 9,
	FLOWER_CLUMP = 10,
	GRASS_TUFT = 11,
	REEDS = 12,
	GLOWCAP = 13,
}

const COUNT := 9
const PROP_KIND_COUNT := 14

const WHITTAKER_SIGMA := 0.045
const CLIMATE_BAND := 0.028
const ELEV_BAND := 0.110

const BIOME_NAMES := [
	"Emerald Meadow", "Autumn Woodland", "Boreal Taiga", "Snowy Alpine",
	"Gloamfen Marsh", "Sunlit Savanna", "Sunbaked Desert", "Rainforest",
	"Highland Rock",
]
const PROP_NAMES := [
	"Oak", "Autumn Oak", "Pine", "Snow Pine", "Acacia", "Jungle Tree", "Dead Tree",
	"Cactus", "Rock", "Bush", "Flower Clump", "Grass Tuft", "Reeds", "Glowcap",
]
const PROP_VARIANTS := [12, 12, 12, 12, 12, 12, 12, 8, 20, 6, 4, 6, 3, 4]

# Lowland Whittaker boxes: [biome, t_lo, t_hi, m_lo, m_hi] (INF = ±infinity).
const LOWLAND_BOXES := [
	[2, -INF, 0.38, -INF, INF],       # BorealTaiga
	[1, 0.38, 0.60, -INF, 0.36],      # AutumnWoodland
	[0, 0.38, 0.60, 0.36, INF],       # EmeraldMeadow
	[5, 0.60, INF, 0.34, 0.64],       # SunlitSavanna
	[6, 0.60, INF, -INF, 0.34],       # SunbakedDesert
	[7, 0.60, INF, 0.64, INF],        # Rainforest
]

static var _defs: Array = []


static func _rgb(r: int, g: int, b: int) -> PackedInt32Array:
	return PackedInt32Array([r, g, b])


static func _pw(kind: int, weight: int) -> Vector2i:
	return Vector2i(kind, weight)


static func biome_name(i: int) -> String:
	if i >= 0 and i < COUNT:
		return BIOME_NAMES[i]
	return "Unknown"


static func biome_names() -> PackedStringArray:
	return PackedStringArray(BIOME_NAMES)


static func prop_kind_name(k: int) -> String:
	if k >= 0 and k < PROP_KIND_COUNT:
		return PROP_NAMES[k]
	return "Unknown"


static func prop_variant_count(k: int) -> int:
	if k >= 0 and k < PROP_KIND_COUNT:
		return PROP_VARIANTS[k]
	return 0


static func prop_kind_names() -> PackedStringArray:
	return PackedStringArray(PROP_NAMES)


## Rust `Biome::from_index`: out-of-range clamps to Emerald Meadow.
static func from_index(i: int) -> int:
	return i if i >= 0 and i < COUNT else 0


## Smooth threshold band: `0` below `center - half`, `1` above `center + half`.
static func band(x: float, center: float, half: float) -> float:
	var t: float = (x - center) / (2.0 * half) + 0.5
	if t <= 0.0:
		return 0.0
	if t >= 1.0:
		return 1.0
	return t * t * (3.0 - 2.0 * t)


## Lowland Whittaker weights: softmax over the signed distance to each climate box.
static func lowland_weights(t: float, m: float) -> PackedFloat32Array:
	var w: PackedFloat32Array = PackedFloat32Array()
	w.resize(COUNT)
	var total: float = 0.0
	for bx in LOWLAND_BOXES:
		var dt: float = maxf(maxf(float(bx[1]) - t, t - float(bx[2])), 0.0)
		var dm: float = maxf(maxf(float(bx[3]) - m, m - float(bx[4])), 0.0)
		var d: float = sqrt(dt * dt + dm * dm)
		var u: float = exp(-(d / WHITTAKER_SIGMA) * (d / WHITTAKER_SIGMA))
		w[int(bx[0])] = u
		total += u
	if total > 1e-12:
		for i in COUNT:
			w[i] = w[i] / total
	else:
		w[B.EMERALD_MEADOW] = 1.0
	return w


## Blend weight of each biome from climate only (props / hard classification helpers).
static func biome_weights(temperature: float, moisture: float, elevation: float) -> PackedFloat32Array:
	var wt: float = 0.62 * band(moisture, 0.80, 0.08) * (1.0 - band(elevation, 0.30, 0.12)) * band(temperature, 0.36, 0.12)
	return biome_weights_coupled(temperature, moisture, elevation, 0.55, wt)


## Full azonal-aware partition used by the painter (coupled hydrology).
static func biome_weights_coupled(temperature: float, moisture: float, elevation: float, steep: float, water_table: float) -> PackedFloat32Array:
	var t: float = clampf(temperature, 0.0, 1.0)
	var m: float = clampf(moisture, 0.0, 1.0)
	var e: float = clampf(elevation, 0.0, 1.0)
	var lowland: PackedFloat32Array = lowland_weights(t, m)
	# Azonal overlay 1: cold, high snow.
	var w_snow: float = band(e, 0.58, 0.14) * (1.0 - band(t, 0.44, 0.09))
	# Azonal overlay 2: exposed rock on steep high ground + cold-highland fallback.
	var steep_gate: float = band(steep, 0.32, 0.18)
	var w_rock: float = band(e, 0.48, 0.14) * steep_gate * (1.0 - w_snow)
	var cold_high: float = band(e, 0.50, 0.16) * (1.0 - band(t, 0.38, 0.12))
	w_rock = clampf(w_rock + 0.55 * cold_high * (1.0 - w_snow) * (1.0 - w_rock), 0.0, 1.0)
	# Azonal overlay 3: wet-ground marsh.
	var w_marsh: float = band(water_table, 0.46, 0.14) * band(m, 0.34, 0.12) * (1.0 - band(t, 0.82, 0.09)) * (1.0 - band(e, 0.32, 0.12))
	var azonal: float = clampf(w_snow + w_rock + w_marsh, 0.0, 1.0)
	var low: float = 1.0 - azonal
	var out: PackedFloat32Array = PackedFloat32Array()
	out.resize(COUNT)
	var total: float = 0.0
	for i in COUNT:
		var v: float = lowland[i] * low
		out[i] = v
		total += v
	out[B.SNOWY_ALPINE] += w_snow
	out[B.HIGHLAND_ROCK] += w_rock
	out[B.GLOAMFEN_MARSH] += w_marsh
	total += w_snow + w_rock + w_marsh
	if total > 1e-12:
		for i in COUNT:
			out[i] = out[i] / total
	else:
		out[B.EMERALD_MEADOW] = 1.0
	return out


## Hard biome pick from continuous climate fields (argmax of `biome_weights`).
static func from_climate(temperature: float, moisture: float, elevation: float) -> int:
	var w: PackedFloat32Array = biome_weights(temperature, moisture, elevation)
	var best: int = 0
	for i in range(1, COUNT):
		if w[i] > w[best]:
			best = i
	return best


## `from_climate` plus the blend margin: Vector2(biome, margin).
static func from_climate_margin(temperature: float, moisture: float, elevation: float) -> Vector2:
	var w: PackedFloat32Array = biome_weights(temperature, moisture, elevation)
	var best: int = 0
	var second: float = 0.0
	for i in range(1, COUNT):
		if w[i] > w[best]:
			second = w[best]
			best = i
		elif w[i] > second:
			second = w[i]
	return Vector2(float(best), maxf(w[best] - second, 0.0))


## Pick the biome for one world pixel from blend weights by walking the cumulative share.
static func dither_biome(weights: PackedFloat32Array, u: float) -> int:
	var acc: float = 0.0
	for i in COUNT:
		acc += weights[i]
		if u < acc:
			return i
	var best: int = 0
	for i in range(1, COUNT):
		if weights[i] > weights[best]:
			best = i
	return best


## Art data for a biome (shared Dictionary, see file header).
static func biome_def(biome: int) -> Dictionary:
	if _defs.is_empty():
		_defs = _build_defs()
	return _defs[from_index(biome)]


## All nine biome definitions in index order.
static func biome_defs() -> Array:
	if _defs.is_empty():
		_defs = _build_defs()
	return _defs


static func _make_def(biome: int, name: String, ground: Array, cliff: Array, ramp: Array, detail: int, da: Array, db: Array, props: Array, prop_chance: float, lip0: int, lip1: int, cave: float) -> Dictionary:
	return {
		"biome": biome,
		"name": name,
		"ground": [
			_rgb(ground[0], ground[1], ground[2]), _rgb(ground[3], ground[4], ground[5]),
			_rgb(ground[6], ground[7], ground[8]), _rgb(ground[9], ground[10], ground[11]),
			_rgb(ground[12], ground[13], ground[14]), _rgb(ground[15], ground[16], ground[17]),
		],
		"cliff": {
			"hi": _rgb(cliff[0], cliff[1], cliff[2]),
			"mid": _rgb(cliff[3], cliff[4], cliff[5]),
			"shadow": _rgb(cliff[6], cliff[7], cliff[8]),
			"deep": _rgb(cliff[9], cliff[10], cliff[11]),
			"outline": _rgb(cliff[12], cliff[13], cliff[14]),
			"lip_hi": _rgb(cliff[15], cliff[16], cliff[17]),
			"lip_mid": _rgb(cliff[18], cliff[19], cliff[20]),
			"lip_shadow": _rgb(cliff[21], cliff[22], cliff[23]),
			"accent": _rgb(cliff[24], cliff[25], cliff[26]),
		},
		"ramp": {
			"hi": _rgb(ramp[0], ramp[1], ramp[2]),
			"mid": _rgb(ramp[3], ramp[4], ramp[5]),
			"shadow": _rgb(ramp[6], ramp[7], ramp[8]),
			"edge": _rgb(ramp[9], ramp[10], ramp[11]),
		},
		"detail": detail,
		"detail_a": _rgb(da[0], da[1], da[2]),
		"detail_b": _rgb(db[0], db[1], db[2]),
		"props": props,
		"prop_chance": prop_chance,
		"lip_depth": Vector2i(lip0, lip1),
		"cave_chance": cave,
	}


static func _build_defs() -> Array:
	var defs: Array = []
	# 0 Emerald Meadow
	defs.append(_make_def(B.EMERALD_MEADOW, "Emerald Meadow",
		[50, 98, 74, 70, 130, 82, 94, 158, 88, 118, 180, 92, 146, 202, 102, 184, 228, 128],
		[214, 198, 170, 156, 142, 116, 102, 94, 88, 60, 56, 64, 38, 28, 28,
		 176, 226, 118, 108, 176, 90, 56, 118, 78, 236, 214, 158],
		[208, 188, 150, 166, 140, 104, 112, 90, 70, 78, 60, 46],
		DetailStyle.GRASS_TUFTS, [252, 230, 142], [246, 160, 182],
		[_pw(0, 3), _pw(9, 3), _pw(10, 3), _pw(11, 2), _pw(8, 1)], 0.042, 2, 3, 0.05))
	# 1 Autumn Woodland
	defs.append(_make_def(B.AUTUMN_WOODLAND, "Autumn Woodland",
		[88, 56, 44, 118, 76, 46, 150, 98, 50, 178, 120, 54, 206, 142, 64, 236, 180, 90],
		[218, 180, 126, 164, 122, 86, 106, 80, 66, 64, 46, 52, 40, 28, 26,
		 238, 182, 82, 180, 120, 54, 112, 72, 44, 246, 200, 122],
		[222, 182, 128, 174, 134, 88, 118, 86, 58, 80, 56, 40],
		DetailStyle.LEAF_LITTER, [246, 162, 74], [222, 96, 62],
		[_pw(1, 6), _pw(9, 3), _pw(8, 1), _pw(10, 1)], 0.088, 2, 3, 0.08))
	# 2 Boreal Taiga
	defs.append(_make_def(B.BOREAL_TAIGA, "Boreal Taiga",
		[38, 74, 70, 52, 94, 80, 70, 116, 88, 92, 140, 96, 118, 166, 106, 154, 196, 130],
		[178, 186, 190, 122, 134, 146, 76, 90, 108, 48, 58, 78, 44, 34, 28,
		 132, 186, 124, 74, 134, 98, 42, 92, 80, 206, 212, 198],
		[200, 184, 148, 152, 136, 108, 96, 86, 78, 60, 56, 54],
		DetailStyle.PINE_NEEDLES, [132, 160, 118], [150, 96, 62],
		[_pw(2, 6), _pw(9, 2), _pw(8, 2), _pw(6, 1)], 0.092, 2, 4, 0.2))
	# 3 Snowy Alpine
	defs.append(_make_def(B.SNOWY_ALPINE, "Snowy Alpine",
		[124, 154, 194, 162, 188, 220, 194, 214, 236, 220, 232, 246, 240, 246, 252, 255, 255, 255],
		[196, 210, 234, 128, 146, 178, 78, 94, 132, 48, 60, 98, 42, 34, 32,
		 255, 255, 255, 216, 232, 248, 156, 186, 222, 214, 236, 254],
		[228, 232, 238, 180, 188, 198, 122, 132, 148, 82, 92, 110],
		DetailStyle.SNOW_DRIFTS, [186, 214, 248], [255, 255, 255],
		[_pw(3, 4), _pw(8, 4), _pw(6, 1)], 0.035, 3, 5, 0.3))
	# 4 Gloamfen Marsh
	defs.append(_make_def(B.GLOAMFEN_MARSH, "Gloamfen Marsh",
		[42, 66, 58, 58, 86, 64, 78, 106, 68, 98, 126, 74, 122, 148, 84, 156, 178, 108],
		[164, 138, 102, 108, 90, 74, 66, 58, 58, 40, 38, 46, 40, 32, 24,
		 140, 176, 108, 88, 128, 80, 50, 88, 68, 150, 180, 118],
		[160, 140, 106, 114, 96, 74, 72, 62, 52, 46, 42, 40],
		DetailStyle.MARSH_TUFTS, [184, 214, 152], [120, 220, 190],
		[_pw(6, 3), _pw(12, 5), _pw(13, 3), _pw(9, 2)], 0.06, 2, 4, 0.12))
	# 5 Sunlit Savanna
	defs.append(_make_def(B.SUNLIT_SAVANNA, "Sunlit Savanna",
		[116, 84, 44, 150, 112, 50, 180, 136, 56, 206, 162, 66, 232, 190, 84, 252, 222, 124],
		[238, 200, 144, 186, 142, 96, 128, 92, 72, 80, 56, 56, 48, 32, 30,
		 250, 220, 108, 198, 156, 66, 134, 100, 52, 252, 226, 156],
		[232, 200, 144, 188, 148, 98, 132, 98, 68, 86, 62, 46],
		DetailStyle.DRY_GRASS, [252, 226, 140], [238, 152, 74],
		[_pw(4, 4), _pw(11, 4), _pw(9, 2), _pw(8, 1)], 0.040, 2, 3, 0.12))
	# 6 Sunbaked Desert
	defs.append(_make_def(B.SUNBAKED_DESERT, "Sunbaked Desert",
		[176, 118, 72, 206, 146, 86, 228, 170, 102, 244, 194, 122, 255, 218, 150, 255, 240, 190],
		[252, 214, 152, 214, 156, 102, 158, 104, 80, 104, 68, 64, 62, 38, 36,
		 255, 240, 190, 242, 202, 134, 210, 162, 100, 255, 240, 192],
		[250, 224, 174, 214, 178, 124, 158, 118, 86, 102, 72, 56],
		DetailStyle.SAND_RIPPLES, [255, 236, 176], [232, 158, 86],
		[_pw(7, 5), _pw(8, 4), _pw(6, 1), _pw(11, 1)], 0.026, 1, 2, 0.25))
	# 7 Rainforest
	defs.append(_make_def(B.RAINFOREST, "Rainforest",
		[22, 62, 56, 30, 84, 66, 42, 110, 74, 58, 136, 80, 82, 164, 90, 122, 194, 108],
		[152, 180, 108, 98, 124, 82, 56, 78, 70, 30, 46, 52, 40, 30, 22,
		 140, 216, 112, 68, 156, 88, 34, 96, 74, 214, 234, 154],
		[182, 192, 134, 132, 146, 98, 84, 96, 72, 50, 58, 50],
		DetailStyle.JUNGLE_TUFTS, [204, 244, 136], [252, 140, 174],
		[_pw(5, 4), _pw(9, 3), _pw(12, 2), _pw(10, 2), _pw(13, 1)], 0.105, 3, 5, 0.25))
	# 8 Highland Rock
	defs.append(_make_def(B.HIGHLAND_ROCK, "Highland Rock",
		[82, 86, 94, 106, 108, 110, 130, 130, 128, 154, 152, 144, 182, 178, 164, 214, 208, 190],
		[208, 206, 198, 146, 148, 154, 92, 96, 112, 56, 60, 80, 46, 36, 30,
		 162, 186, 118, 108, 138, 92, 64, 90, 74, 234, 228, 206],
		[218, 210, 194, 170, 164, 154, 112, 110, 116, 68, 66, 74],
		DetailStyle.ROCK_LICHEN, [200, 192, 136], [138, 162, 116],
		[_pw(8, 5), _pw(2, 2), _pw(11, 2), _pw(9, 1)], 0.045, 1, 3, 0.32))
	return defs
