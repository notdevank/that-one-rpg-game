extends RefCounted
## Prop / player surface-FX math and data for the Godot main world.
##
## Ports the pure (non-render) parts of the Bevy smooth-terrain prop FX:
##   * `src/smooth_terrain/shader_fx.rs`  — PropLook (`prop_look`), `prop_phase`,
##     `shadow_quad_size`, `shadow_target_dims`, FrontCrown wave phase, pad sizes,
##     `ROCK_BURIAL` hashing (`rock_bury_rows`).
##   * `src/smooth_terrain/rock_shade.rs` — stone ramp extraction, EDT tangent normals,
##     ridge/cavity bias, tone codes (`bake_rock_shade`).
##   * `src/smooth_terrain/runtime.rs`   — `rock_cast_shadow_mask`,
##     `strip_rock_baked_shadow_band`.
##   * `src/sky_pass.rs`                 — `SkyState` sun/moon arc + mood factors.
##   * `src/smooth_terrain/occlusion.rs` — `TERRAIN_OCCLUSION_BIAS_PX`.
##
## Used by `scripts/world_visuals.gd` (runtime) and `tools/rock_shade_bake/bake.gd`
## (offline bake of `assets/world/rock_shade/rock_{data,cast}.png` + `rock_shade.json`).
## All geometry is in the screen-space world coordinates the main world draws in
## (x right, y DOWN), so the straddling `dst` rects passed by `world.gd` can be read
## directly. Nothing here creates nodes; it is safe to unit test headless.

# ============================================================================
# Constants (mirror the Bevy sources; keep in sync)
# ============================================================================

const MANIFEST_PATH := "res://assets/world/manifest.json"
const ROCK_SHADE_DIR := "res://assets/world/rock_shade"
const ROCK_SHADE_JSON := "rock_shade.json"

## `occlusion.rs`: depth bias so a sprite's own footing is never eaten.
const TERRAIN_OCCLUSION_BIAS_PX := 1.0
## `shader_fx.rs`: vertical foreshortening of mirrored reflections.
const REFL_SCALE_Y := 0.78
## `shader_fx.rs`: front crown layer sways at 62 % of the back crown.
const FRONT_CROWN_AMP := 0.62
## `shader_fx.rs`: front crown sorts a hair above its back layer.
const FRONT_LAYER_SORT_EPS := 0.08
## `shader_fx.rs`: quad padding for swaying (trees/bushes) vs rigid sprites.
const SWAY_PAD_X := 10.0
const SWAY_PAD_TOP := 4.0
const RIGID_PAD_X := 2.0
const RIGID_PAD_TOP := 2.0
## `shader_fx.rs TerrainFxConfig::default()`.
const DEFAULT_SWAY_MODE := 1
const DEFAULT_SHADOW_MODE := 1
const DEFAULT_BLOOM_MODE := 1
const DEFAULT_WIND_STRENGTH := 0.6  # placeholder; real default is 1.0 (see default_fx_config)
const DEFAULT_WEATHER_WIND := 1.0
const DEFAULT_SHADOW_SOFTNESS := 0.75
## `SkyState::default().time_of_day` (noon) and `weather_light`.
const DEFAULT_TIME_OF_DAY := 0.5

## `runtime.rs` rock shadow constants.
const ROCK_SHADOW_BODY_ALPHA := 0.85
const ROCK_SHADOW_FILL_ALPHA := 128
const ROCK_SHADOW_FOOT_FRACTION := 0.16
const ROCK_SHADOW_FOOT_MIN_ROWS := 8
const ROCK_FOOT_BAND_ROWS := 8
const ROCK_FOOT_DEPTH := 0.42
const ROCK_FOOT_MIN_HALF_WIDTH := 4.0
## `rock_bury_rows` constants (`runtime.rs:626-631`).
const ROCK_SEATED_PCT := 50
const ROCK_LIGHT_PCT := 32
const ROCK_BURY_MAX_FRACTION := 0.22
const ROCK_BURY_MAX_ROWS := 16.0

## `rock_shade.rs` constants.
const ROCK_RAMP_MAX := 8
const BEVEL_RADIUS_FRACTION := 0.18
const BEVEL_RADIUS_MIN := 3.0
const BEVEL_RADIUS_MAX := 14.0
const BEVEL_GAIN := 1.15
const EMBOSS_GAIN := 0.65
const CAVITY_GAIN := 5.0

## Manifest `kind` index order (= Bevy `PropKind::ALL`).
const KIND_NAMES: Array = [
	"Oak", "AutumnOak", "Pine", "SnowPine", "Acacia", "JungleTree", "DeadTree",
	"Cactus", "Rock", "Bush", "FlowerClump", "GrassTuft", "Reeds", "Glowcap",
]
const KIND_GLOWCAP := 13
const KIND_ROCK := 8

# ============================================================================
# Manifest database
# ============================================================================

var entries_by_key: Dictionary = {}       # "biome,kind,variant" -> entry
var entries_by_rect: Dictionary = {}      # "atlas_file|x,y,w,h" -> entry (first wins)
var entries_by_rect_any: Dictionary = {}  # "x,y,w,h" -> entry (fallback, first wins)
var atlas_sizes: Dictionary = {}          # atlas_file -> Vector2i
var kind_names: Array = []
var manifest: Dictionary = {}
var loaded: bool = false


func load_manifest(path: String = MANIFEST_PATH) -> bool:
	manifest = {}
	entries_by_key.clear()
	entries_by_rect.clear()
	entries_by_rect_any.clear()
	atlas_sizes.clear()
	kind_names = []
	loaded = false
	var parsed = JSON.parse_string(FileAccess.get_file_as_string(path))
	if not (parsed is Dictionary):
		return false
	manifest = parsed
	for a in manifest.get("atlases", []):
		atlas_sizes[str(a["sprite"])] = Vector2i(int(a["width"]), int(a["height"]))
	if manifest.has("prop_kinds"):
		for k in manifest["prop_kinds"]:
			kind_names.append(str(k["name"]))
	if kind_names.is_empty():
		kind_names = KIND_NAMES.duplicate()
	for e in manifest.get("entries", []):
		var key := "%d,%d,%d" % [int(e["biome"]), int(e["kind"]), int(e["variant"])]
		entries_by_key[key] = e
		var r: Array = e["rect"]
		var rect_key := "%d,%d,%d,%d" % [int(r[0]), int(r[1]), int(r[2]), int(r[3])]
		var full_key := str(e.get("atlas", "")) + "|" + rect_key
		var atlas_file := str(e.get("sprite", ""))
		var rect_full_key := atlas_file + "|" + rect_key
		if not entries_by_rect.has(rect_full_key):
			entries_by_rect[rect_full_key] = e
		if not entries_by_rect.has(full_key):
			entries_by_rect[full_key] = e
		if not entries_by_rect_any.has(rect_key):
			entries_by_rect_any[rect_key] = e
	loaded = true
	return true


func kind_index_of(kind_name: String) -> int:
	return kind_names.find(kind_name)


## Reverse lookup: the manifest entry a `world.gd` prop item was built from.
## The item carries the atlas `tex` (resource path .../flora_atlas.png) and the atlas
## `src` rect, which together uniquely identify the `(biome, kind, variant)` entry.
func entry_for_item(tex, src: Rect2) -> Dictionary:
	if not loaded:
		return {}
	var rect_key := "%d,%d,%d,%d" % [
		int(round(src.position.x)), int(round(src.position.y)),
		int(round(src.size.x)), int(round(src.size.y))]
	if tex != null:
		var fname := str(tex.resource_path).get_file()
		if fname != "":
			var k := fname + "|" + rect_key
			if entries_by_rect.has(k):
				return entries_by_rect[k]
			# Un-imported / runtime textures can have an empty or odd resource path.
			for atlas_file in atlas_sizes:
				if tex.get_width() == atlas_sizes[atlas_file].x and tex.get_height() == atlas_sizes[atlas_file].y:
					k = atlas_file + "|" + rect_key
					if entries_by_rect.has(k):
						return entries_by_rect[k]
	if entries_by_rect_any.has(rect_key):
		return entries_by_rect_any[rect_key]
	return {}


func entry_for_rect(atlas_file: String, rect: Rect2) -> Dictionary:
	var rect_key := "%d,%d,%d,%d" % [
		int(round(rect.position.x)), int(round(rect.position.y)),
		int(round(rect.size.x)), int(round(rect.size.y))]
	var k := atlas_file + "|" + rect_key
	if entries_by_rect.has(k):
		return entries_by_rect[k]
	return entries_by_rect_any.get(rect_key, {})


# ============================================================================
# PropLook tables (shader_fx.rs:658-749)
# ============================================================================

static func prop_look(kind_name: String, sprite_w: float, sprite_h: float) -> Dictionary:
	var calm: float = clampf(95.0 / maxf(sprite_h, 1.0), 0.80, 1.12)
	match kind_name:
		"Oak", "AutumnOak":
			return {
				"sway_kind": 1.0,
				"sway_amp": clampf(sprite_h * 0.028, 2.2, 3.8) * calm,
				"sway_freq": 1.00,
				"foot_radius": clampf(sprite_w * 0.20, 6.0, 14.0),
				"emissive": false,
			}
		"Pine", "SnowPine":
			return {
				"sway_kind": 1.0,
				"sway_amp": clampf(sprite_h * 0.016, 1.2, 2.0) * calm,
				"sway_freq": 0.78,
				"foot_radius": clampf(sprite_w * 0.20, 6.0, 14.0),
				"emissive": false,
			}
		"Acacia":
			return {
				"sway_kind": 1.0,
				"sway_amp": clampf(sprite_h * 0.034, 2.6, 4.4) * calm,
				"sway_freq": 1.22,
				"foot_radius": clampf(sprite_w * 0.20, 6.0, 14.0),
				"emissive": false,
			}
		"JungleTree":
			return {
				"sway_kind": 1.0,
				"sway_amp": clampf(sprite_h * 0.026, 2.2, 3.6) * calm,
				"sway_freq": 1.05,
				"foot_radius": clampf(sprite_w * 0.20, 6.0, 14.0),
				"emissive": false,
			}
		"DeadTree":
			return {
				"sway_kind": 1.0,
				"sway_amp": clampf(sprite_h * 0.016, 1.2, 2.2) * calm,
				"sway_freq": 0.88,
				"foot_radius": clampf(sprite_w * 0.20, 5.0, 12.0),
				"emissive": false,
			}
		"Bush":
			return {
				"sway_kind": 2.0,
				"sway_amp": clampf(sprite_w * 0.055, 1.6, 2.4),
				"sway_freq": 1.00,
				"foot_radius": clampf(sprite_w * 0.22, 4.0, 8.0),
				"emissive": false,
			}
		"FlowerClump":
			return {
				"sway_kind": 2.0,
				"sway_amp": 2.0,
				"sway_freq": 1.10,
				"foot_radius": 6.0,
				"emissive": false,
			}
		"GrassTuft":
			return {
				"sway_kind": 2.0,
				"sway_amp": clampf(sprite_w * 0.07, 1.8, 2.6),
				"sway_freq": 1.20,
				"foot_radius": 6.0,
				"emissive": false,
			}
		"Reeds":
			return {
				"sway_kind": 2.0,
				"sway_amp": clampf(sprite_w * 0.07, 2.0, 2.8),
				"sway_freq": 0.92,
				"foot_radius": 7.0,
				"emissive": false,
			}
		"Cactus":
			return {
				"sway_kind": 2.0,
				"sway_amp": 0.9,
				"sway_freq": 0.70,
				"foot_radius": clampf(sprite_w * 0.22, 4.0, 8.0),
				"emissive": false,
			}
		"Glowcap":
			return {
				"sway_kind": 3.0,
				"sway_amp": 0.0,
				"sway_freq": 1.0,
				"foot_radius": 7.0,
				"emissive": true,
			}
		"Rock":
			return {
				"sway_kind": 0.0,
				"sway_amp": 0.0,
				"sway_freq": 1.0,
				"foot_radius": clampf(sprite_w * 0.42, 5.0, 26.0),
				"emissive": false,
			}
	return {
		"sway_kind": 0.0, "sway_amp": 0.0, "sway_freq": 1.0,
		"foot_radius": 6.0, "emissive": false,
	}


# ============================================================================
# Geometry helpers (shader_fx.rs)
# ============================================================================

## `prop_phase`: deterministic 0..1 phase from the prop's world footprint.
static func prop_phase(base_x: float, base_screen_y: float) -> float:
	var n: float = base_x * 12.9898 + base_screen_y * 78.233
	var s: float = sin(n) * 43758.5453
	return absf(s - floor(s))


## Quad padding around the sprite: swaying kinds (tree = 1, bush/grass = 2) get
## 10 px x / 4 px y, rigid ones 2 px / 2 px.
static func quad_pads(sway_kind: float) -> Vector2:
	if sway_kind > 0.5 and sway_kind < 2.5:
		return Vector2(SWAY_PAD_X, SWAY_PAD_TOP)
	return Vector2(RIGID_PAD_X, RIGID_PAD_TOP)


## `shadow_quad_size`: emitter quad that covers the sheared cast reach + hover margin.
static func shadow_quad_size(sprite_w: float, sprite_h: float) -> Vector2:
	return Vector2(sprite_w + sprite_h * 2.55 + 28.0, sprite_h * 2.15 + 28.0)


## `shadow_target_dims(cover_w, cover_h)`: Bevy's offscreen mask resolution (1 texel ≈
## 1 world px, longest side capped at 1024). The Godot port renders the mask in view
## space (480x270) instead; this stays for reference / tests.
static func shadow_target_dims(cover_w: float, cover_h: float) -> Vector2i:
	var w: float = ceil(maxf(cover_w, 16.0))
	var h: float = ceil(maxf(cover_h, 16.0))
	var longest: float = maxf(w, h)
	if longest > 1024.0:
		var s: float = 1024.0 / longest
		w = maxf(ceil(w * s), 16.0)
		h = maxf(ceil(h * s), 16.0)
	return Vector2i(int(w), int(h))


## `FrontCrown::new`: wave phase of the front crown's cut edge.
static func front_wave_phase(sprite_w: float, sprite_h: float) -> float:
	return fmod(sprite_w * 0.37 + sprite_h * 0.11, TAU)


# ============================================================================
# Sky model (sky_pass.rs SkyState) — fallback when no light layer is bound
# ============================================================================

static func smoothstep_f(edge0: float, edge1: float, x: float) -> float:
	var t: float = clampf((x - edge0) / (edge1 - edge0), 0.0, 1.0)
	return t * t * (3.0 - 2.0 * t)


static func sun_dir(time_of_day: float) -> Vector3:
	var phase: float = (time_of_day - 0.25) * TAU
	var u: Vector3 = Vector3(0.98, 0.0, -0.20).normalized()
	var v: Vector3 = Vector3(0.0, 0.78, -0.56).normalized()
	return (u * cos(phase) + v * sin(phase)).normalized()


## Active light (sun by day, moon = -sun at night), light strength, mood factors.
static func sky_light(time_of_day: float, weather_light: float = 1.0) -> Dictionary:
	var s: Vector3 = sun_dir(time_of_day)
	var light: Vector3 = s if s.y > 0.0 else -s
	var day: float = smoothstep_f(-0.06, 0.30, s.y)
	var night: float = 1.0 - smoothstep_f(-0.22, 0.02, s.y)
	var twilight: float = clampf((1.0 - day) * (1.0 - night), 0.0, 1.0)
	var clear: float = 0.0
	if s.y > 0.0:
		clear = smoothstep_f(0.0, 0.18, s.y)
	else:
		clear = 0.34 * smoothstep_f(0.0, 0.18, -s.y)
	return {
		"light_dir": light,
		"light_strength": clear * clampf(weather_light, 0.0, 1.0),
		"day": day,
		"twilight": twilight,
		"night": night,
	}


## `TerrainFxConfig::default()` as a plain dictionary.
static func default_fx_config() -> Dictionary:
	return {
		"sway_mode": DEFAULT_SWAY_MODE,
		"shadow_mode": DEFAULT_SHADOW_MODE,
		"bloom_mode": DEFAULT_BLOOM_MODE,
		"cloud_mode": 1,
		"god_rays": false,
		"point_lights": true,
		"rim_light": true,
		"grade": false,
		"fireflies": true,
		"all_fx": true,
		"wind_strength": 1.0,
		"weather_wind": 1.0,
		"shadow_softness": DEFAULT_SHADOW_SOFTNESS,
	}


# ============================================================================
# Rock burial hash (runtime.rs:641) — deterministic 64-bit unsigned math
# ============================================================================

## GDScript ints are signed 64-bit and `>>` refuses negative operands, so the
## wrapping 64-bit hash is emulated with four 16-bit limbs (exact, Rust-identical).
static func _limbs_from_int(x: int) -> Array:
	var l0: int = x & 0xFFFF
	var r: int = x - l0
	var q1: int = r / 65536
	var l1: int = q1 & 0xFFFF
	r = q1 - l1
	var q2: int = r / 65536
	var l2: int = q2 & 0xFFFF
	r = q2 - l2
	var q3: int = r / 65536
	var l3: int = q3 & 0xFFFF
	return [l0, l1, l2, l3]


static func _limbs_from_hex(hex: String) -> Array:
	# GDScript cannot parse a >i63 hex literal; split the 16 hex digits into 16-bit limbs.
	var s: String = hex
	if s.begins_with("0x") or s.begins_with("0X"):
		s = s.substr(2)
	while s.length() < 16:
		s = "0" + s
	return [
		s.substr(12, 4).hex_to_int(),
		s.substr(8, 4).hex_to_int(),
		s.substr(4, 4).hex_to_int(),
		s.substr(0, 4).hex_to_int(),
	]


static func _limbs_xor(a: Array, b: Array) -> Array:
	return [a[0] ^ b[0], a[1] ^ b[1], a[2] ^ b[2], a[3] ^ b[3]]


static func _limbs_mul(a: Array, b: Array) -> Array:
	var t: Array = [0, 0, 0, 0, 0, 0, 0]
	for i in 4:
		for j in 4:
			t[i + j] += int(a[i]) * int(b[j])
	var out: Array = [0, 0, 0, 0]
	var carry: int = 0
	for i in 4:
		var v: int = int(t[i]) + carry
		out[i] = v & 0xFFFF
		carry = v >> 16
	return out


static func _limbs_shr(a: Array, n: int) -> Array:
	var word: int = n / 16
	var bits: int = n % 16
	var out: Array = [0, 0, 0, 0]
	for i in 4:
		var idx: int = i + word
		var lo: int = int(a[idx]) if idx < 4 else 0
		var hi: int = int(a[idx + 1]) if idx + 1 < 4 else 0
		if bits == 0:
			out[i] = lo
		else:
			out[i] = ((lo >> bits) | ((hi << (16 - bits)) & 0xFFFF)) & 0xFFFF
	return out


static func _limbs_mod(a: Array, m: int) -> int:
	var r: int = 0
	for i in [3, 2, 1, 0]:
		r = (r * 65536 + int(a[i])) % m
	return r


const _BURY_MUL_X := "0x9E3779B97F4A7C15"
const _BURY_MUL_Y := "0xC2B2AE3D27D4EB4F"
const _BURY_MUL_V := "0x165667B19E3779F9"
const _BURY_MUL_A := "0xBF58476D1CE4E5B9"
const _BURY_MUL_B := "0x94D049BB133111EB"


## `rock_bury_rows(x, y, variant, body_rows)` — whole sprite rows buried below the
## raised ground line for one scatter rock at raw world `(x, y)`.
static func rock_bury_rows(x: float, y: float, variant: int, body_rows: float) -> float:
	if body_rows < 6.0:
		return 0.0
	var fx: int = int(floor(x))
	var fy: int = int(floor(y))
	var h: Array = _limbs_xor(
		_limbs_xor(
			_limbs_mul(_limbs_from_int(fx), _limbs_from_hex(_BURY_MUL_X)),
			_limbs_mul(_limbs_from_int(fy), _limbs_from_hex(_BURY_MUL_Y))),
		_limbs_mul(_limbs_from_int(variant), _limbs_from_hex(_BURY_MUL_V)))
	h = _limbs_xor(h, _limbs_shr(h, 30))
	h = _limbs_mul(h, _limbs_from_hex(_BURY_MUL_A))
	h = _limbs_xor(h, _limbs_shr(h, 27))
	h = _limbs_mul(h, _limbs_from_hex(_BURY_MUL_B))
	h = _limbs_xor(h, _limbs_shr(h, 31))
	var roll: int = _limbs_mod(h, 100)
	var frac: float = 0.0
	if roll < ROCK_SEATED_PCT:
		frac = 0.0
	elif roll < ROCK_SEATED_PCT + ROCK_LIGHT_PCT:
		frac = 0.05 + float(_limbs_mod(_limbs_shr(h, 8), 6)) * 0.01
	else:
		frac = 0.12 + float(_limbs_mod(_limbs_shr(h, 8), 9)) * 0.01
	if frac <= 0.0:
		return 0.0
	# Rust f32::round = half away from zero (values are positive here).
	var rows: float = maxf(floor(body_rows * frac + 0.5), 1.0)
	var max_bury: float = minf(body_rows * ROCK_BURY_MAX_FRACTION, ROCK_BURY_MAX_ROWS)
	return minf(rows, floor(max_bury + 0.5))


# ============================================================================
# Rock cast-shadow mask + baked-band strip (runtime.rs:541, 600)
# ============================================================================

## Cast-shadow source mask for rock art: solid (alpha 255) on the opaque body above
## the base line, soft fill (128) across the gaps of each row's span (arches/cracks),
## foot-grounded columns filled solid down to the base line. Rows below the base line
## stay empty. Returns width*height*4 bytes (R=G=B=255, A=coverage), same as Bevy.
static func rock_cast_shadow_mask(pixels: PackedByteArray, width: int, height: int, base_offset_y: int) -> PackedByteArray:
	var w: int = width
	var h: int = height
	var mask: PackedByteArray = PackedByteArray()
	mask.resize(w * h * 4)
	if w <= 0 or h <= 0 or pixels.size() < w * h * 4:
		return mask
	mask.fill(0)
	var base_row: int = maxi(h - 1 - base_offset_y, 0)
	var solid: PackedByteArray = PackedByteArray()
	solid.resize(w)
	for y in range(0, base_row + 1):
		var first: int = -1
		var last: int = -1
		for x in w:
			var a: float = float(pixels[(y * w + x) * 4 + 3]) / 255.0
			var s: int = 1 if a >= ROCK_SHADOW_BODY_ALPHA else 0
			solid[x] = s
			if s == 1:
				if first < 0:
					first = x
				last = x
		if first >= 0:
			for x in range(first, last + 1):
				var o: int = (y * w + x) * 4
				mask[o] = 255
				mask[o + 1] = 255
				mask[o + 2] = 255
				mask[o + 3] = 255 if solid[x] == 1 else ROCK_SHADOW_FILL_ALPHA
	var body_rows: int = base_row + 1
	var foot_rows: int = clampi(int(round(float(body_rows) * ROCK_SHADOW_FOOT_FRACTION)), ROCK_SHADOW_FOOT_MIN_ROWS, body_rows)
	var foot_top: int = maxi((base_row + 1) - foot_rows, 0)
	for x in w:
		var low: int = -1
		for y in range(base_row, foot_top - 1, -1):
			var a: float = float(pixels[(y * w + x) * 4 + 3]) / 255.0
			if a >= ROCK_SHADOW_BODY_ALPHA:
				low = y
				break
		if low >= 0:
			for y in range(low + 1, base_row + 1):
				var o: int = (y * w + x) * 4
				mask[o] = 255
				mask[o + 1] = 255
				mask[o + 2] = 255
				mask[o + 3] = 255
	return mask


## `strip_rock_baked_shadow_band`: clears translucent pixels (alpha < 255) in the rows
## below the base line of a rock crop; opaque pixels and all body rows stay. Returns a
## modified copy of `pixels`.
static func strip_rock_baked_shadow_band(pixels: PackedByteArray, width: int, height: int, base_offset_y: int) -> PackedByteArray:
	var out: PackedByteArray = pixels.duplicate()
	var w: int = width
	var h: int = height
	if base_offset_y <= 0 or w <= 0 or h <= 0 or out.size() < w * h * 4:
		return out
	var base_row: int = maxi(h - 1 - base_offset_y, 0)
	for y in range(base_row + 1, h):
		var row: int = y * w * 4
		for x in w:
			var o: int = row + x * 4
			if out[o + 3] < 255:
				out[o] = 0
				out[o + 1] = 0
				out[o + 2] = 0
				out[o + 3] = 0
	return out


# ============================================================================
# Baked rock shading (rock_shade.rs) — used by the bake tool; the runtime loads
# the baked sheets (assets/world/rock_shade).
# ============================================================================

static func srgb_to_linear_u8(c: int) -> float:
	var v: float = float(c) / 255.0
	if v <= 0.04045:
		return v / 12.92
	return pow((v + 0.055) / 1.055, 2.4)


static func _paint_height(r: int, g: int, b: int) -> float:
	var l: float = 0.2126 * srgb_to_linear_u8(r) + 0.7152 * srgb_to_linear_u8(g) + 0.0722 * srgb_to_linear_u8(b)
	return pow(maxf(l, 0.0), 1.0 / 3.0)


static func _oklab_l(r: int, g: int, b: int) -> float:
	var lr: float = srgb_to_linear_u8(r)
	var lg: float = srgb_to_linear_u8(g)
	var lb: float = srgb_to_linear_u8(b)
	var l: float = 0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb
	var m: float = 0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb
	var s: float = 0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb
	return 0.2104542553 * _cbrt(l) + 0.7936177850 * _cbrt(m) - 0.0040720468 * _cbrt(s)


static func _cbrt(x: float) -> float:
	if x < 0.0:
		return -pow(-x, 1.0 / 3.0)
	return pow(x, 1.0 / 3.0)


## HSV hue 0..360 and chroma 0..255 of an sRGB byte colour.
static func _hue_chroma(r: int, g: int, b: int) -> Vector2:
	var fr: float = float(r)
	var fg: float = float(g)
	var fb: float = float(b)
	var mx: float = maxf(fr, maxf(fg, fb))
	var mn: float = minf(fr, minf(fg, fb))
	var chroma: float = mx - mn
	if chroma <= 0.0:
		return Vector2(0.0, 0.0)
	var h: float = 0.0
	if absf(mx - fr) < 1e-4:
		h = 60.0 * fposmod((fg - fb) / chroma, 6.0)
	elif absf(mx - fg) < 1e-4:
		h = 60.0 * ((fb - fr) / chroma + 2.0)
	else:
		h = 60.0 * ((fr - fg) / chroma + 4.0)
	return Vector2(fposmod(h, 360.0), chroma)


static func _hue_diff(a: float, b: float) -> float:
	var d: float = fmod(absf(a - b), 360.0)
	return minf(d, 360.0 - d)


static func _edt_1d(f: Array, n: int, out: Array, v: Array, z: Array) -> void:
	if n == 0:
		return
	var k: int = 0
	v[0] = 0
	z[0] = -1.0e30
	z[1] = 1.0e30
	for q in range(1, n):
		var s: float = 0.0
		while true:
			var fq: float = float(f[q]) + float(q * q)
			var fv: float = float(f[int(v[k])]) + float(int(v[k]) * int(v[k]))
			s = (fq - fv) / (2.0 * (float(q) - float(v[k])))
			if s <= float(z[k]) and k > 0:
				k -= 1
			else:
				break
		k += 1
		v[k] = q
		z[k] = s
		z[k + 1] = 1.0e30
	k = 0
	for q in n:
		while float(z[k + 1]) < float(q):
			k += 1
		var dq: float = float(q) - float(v[k])
		out[q] = dq * dq + float(f[int(v[k])])


## Euclidean distance (px) from every masked texel to the nearest unmasked texel;
## outside the grid counts as unmasked. Unmasked texels are 0.
static func _distance_field(mask: PackedByteArray, w: int, h: int) -> PackedFloat32Array:
	var d: PackedFloat32Array = PackedFloat32Array()
	d.resize(w * h)
	if w == 0 or h == 0:
		return d
	var BIG: float = 1.0e12
	var pw: int = w + 2
	var ph: int = h + 2
	var grid: Array = []
	grid.resize(pw * ph)
	for py in ph:
		for px in pw:
			var x: int = px - 1
			var y: int = py - 1
			var inside: bool = x >= 0 and y >= 0 and x < w and y < h and mask[y * w + x] != 0
			grid[py * pw + px] = BIG if inside else 0.0
	var max_side: int = maxi(pw, ph)
	var f: Array = []
	var out: Array = []
	var v: Array = []
	var z: Array = []
	f.resize(max_side)
	out.resize(max_side)
	v.resize(max_side)
	z.resize(max_side + 1)
	for px in pw:
		for py in ph:
			f[py] = grid[py * pw + px]
		_edt_1d(f, ph, out, v, z)
		for py in ph:
			grid[py * pw + px] = out[py]
	for py in ph:
		for px in pw:
			f[px] = grid[py * pw + px]
		_edt_1d(f, pw, out, v, z)
		for px in pw:
			grid[py * pw + px] = out[px]
	for y in h:
		for x in w:
			if mask[y * w + x] != 0:
				var val: float = maxf(float(grid[(y + 1) * pw + (x + 1)]), 0.0)
				d[y * w + x] = float(sqrt(val))
	return d


## Extract the sprite's stone ramp (dark → light) and per-colour tone index.
## Returns {} when the sprite has no recognizable stone family.
static func extract_stone_ramp(pixels: PackedByteArray, w: int, h: int, base_row: int) -> Dictionary:
	var counts: Dictionary = {}
	var total: int = 0
	var last_row: int = mini(base_row, h - 1)
	for y in range(0, last_row + 1):
		for x in w:
			var o: int = (y * w + x) * 4
			if pixels[o + 3] < 128:
				continue
			var c: int = (int(pixels[o]) << 16) | (int(pixels[o + 1]) << 8) | int(pixels[o + 2])
			counts[c] = int(counts.get(c, 0)) + 1
			total += 1
	if total == 0:
		return {}
	# Silhouette ring colours = outline ink.
	var ring: Dictionary = {}
	var ring_total: int = 0
	var dirs: Array = [[1, 0], [-1, 0], [0, 1], [0, -1]]
	for y in range(0, last_row + 1):
		for x in w:
			var o: int = (y * w + x) * 4
			if pixels[o + 3] < 128:
				continue
			var boundary: bool = false
			for dd in dirs:
				var nx: int = x + int(dd[0])
				var ny: int = y + int(dd[1])
				if nx < 0 or ny < 0 or nx >= w or ny > last_row:
					boundary = true
					break
				if pixels[(ny * w + nx) * 4 + 3] < 128:
					boundary = true
					break
			if boundary:
				var c: int = (int(pixels[o]) << 16) | (int(pixels[o + 1]) << 8) | int(pixels[o + 2])
				ring[c] = int(ring.get(c, 0)) + 1
				ring_total += 1
	var ring_sorted: Array = []
	for c in ring:
		ring_sorted.append([c, int(ring[c])])
	ring_sorted.sort_custom(func(a, b): return a[1] > b[1] if a[1] != b[1] else a[0] < b[0])
	var outline: Array = []
	for item in ring_sorted:
		if outline.size() >= 3:
			break
		var c: int = int(item[0])
		var n: int = int(item[1])
		if n >= 2 and n * 100 >= maxi(ring_total, 1) * 18 and _oklab_l((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF) < 0.50:
			outline.append(c)
	# Candidate stone colours: not outline ink, not saturated moss green.
	var colours: Array = []
	for c in counts:
		if outline.has(c):
			continue
		var r: int = (c >> 16) & 0xFF
		var g: int = (c >> 8) & 0xFF
		var b: int = c & 0xFF
		var hc: Vector2 = _hue_chroma(r, g, b)
		if g > r + 3 and g > b + 2 and hc.y >= 32.0:
			continue
		colours.append([c, int(counts[c])])
	colours.sort_custom(func(a, b): return a[1] > b[1] if a[1] != b[1] else a[0] < b[0])
	# Dominant hue family (30 degree buckets, chroma >= 14, weighted by pixel count).
	var buckets: Array = []
	buckets.resize(12)
	buckets.fill(0)
	for item in colours:
		var c: int = int(item[0])
		var hc: Vector2 = _hue_chroma((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF)
		if hc.y >= 14.0:
			var bi: int = mini(int(floor(hc.x / 30.0)), 11)
			buckets[bi] = int(buckets[bi]) + int(item[1])
	var peak: int = -1
	for i in 12:
		if int(buckets[i]) > 0 and (peak < 0 or int(buckets[i]) > int(buckets[peak])):
			peak = i
	var peak_hue: float = (float(peak) + 0.5) * 30.0 if peak >= 0 else -1.0
	var neutral_total: int = 0
	for item in colours:
		var c: int = int(item[0])
		if _hue_chroma((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF).y <= 12.0:
			neutral_total += int(item[1])
	var chroma_total: int = 0
	for item in colours:
		chroma_total += int(item[1])
	chroma_total -= neutral_total
	var peak_green: bool = peak >= 0 and peak_hue >= 70.0 and peak_hue <= 170.0 and neutral_total * 2 < chroma_total
	var stone: Dictionary = {}
	for item in colours:
		var c: int = int(item[0])
		var hc: Vector2 = _hue_chroma((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF)
		var green_accent: bool = hc.x >= 70.0 and hc.x <= 170.0 and hc.y >= 10.0
		if green_accent and not peak_green:
			continue
		var tolerance: float = 75.0 if peak_green else 60.0
		if hc.y <= 12.0 or peak < 0 or _hue_diff(hc.x, peak_hue) <= tolerance:
			stone[c] = int(item[1])
	# Drop chroma outliers (gems / ore veins on an otherwise grey rock).
	var chromas: Array = []
	for c in stone:
		chromas.append(_hue_chroma((int(c) >> 16) & 0xFF, (int(c) >> 8) & 0xFF, int(c) & 0xFF).y)
	chromas.sort()
	if not chromas.is_empty():
		var median: float = float(chromas[chromas.size() / 2])
		var limit: float = maxf(median * 2.4, 50.0)
		for c in stone.keys():
			if _hue_chroma((int(c) >> 16) & 0xFF, (int(c) >> 8) & 0xFF, int(c) & 0xFF).y > limit:
				stone.erase(c)
	var stone_total: int = 0
	for c in stone:
		stone_total += int(stone[c])
	if stone.size() < 2 or stone_total * 100 < total * 30:
		return {}
	# Ramp = up to ROCK_RAMP_MAX most-used stone colours, ordered dark -> light.
	var stone_sorted: Array = []
	for c in stone:
		stone_sorted.append([c, int(stone[c])])
	stone_sorted.sort_custom(func(a, b): return a[1] > b[1] if a[1] != b[1] else a[0] < b[0])
	if stone_sorted.size() > ROCK_RAMP_MAX:
		stone_sorted.resize(ROCK_RAMP_MAX)
	stone_sorted.sort_custom(func(a, b):
		var la: float = _oklab_l((int(a[0]) >> 16) & 0xFF, (int(a[0]) >> 8) & 0xFF, int(a[0]) & 0xFF)
		var lb: float = _oklab_l((int(b[0]) >> 16) & 0xFF, (int(b[0]) >> 8) & 0xFF, int(b[0]) & 0xFF)
		if la != lb:
			return la < lb
		return a[0] < b[0])
	var ramp_len: int = stone_sorted.size()
	var ramp_colours: Array = []
	var ramp_l: Array = []
	var ramp: PackedVector4Array = PackedVector4Array()
	ramp.resize(ROCK_RAMP_MAX)
	for i in ROCK_RAMP_MAX:
		ramp[i] = Vector4.ZERO
	for i in ramp_len:
		var c: int = int(stone_sorted[i][0])
		var r: int = (c >> 16) & 0xFF
		var g: int = (c >> 8) & 0xFF
		var b: int = c & 0xFF
		ramp_colours.append(c)
		ramp_l.append(_oklab_l(r, g, b))
		ramp[i] = Vector4(srgb_to_linear_u8(r), srgb_to_linear_u8(g), srgb_to_linear_u8(b), 1.0)
	# Every stone colour maps to the nearest ramp swatch by OKLab lightness.
	var stone_index: Dictionary = {}
	for c in stone:
		var l: float = _oklab_l((int(c) >> 16) & 0xFF, (int(c) >> 8) & 0xFF, int(c) & 0xFF)
		var best: int = 0
		var best_d: float = 1.0e9
		for i in ramp_len:
			var dd: float = absf(float(ramp_l[i]) - l)
			if dd < best_d:
				best_d = dd
				best = i
		stone_index[c] = best
	return {"ramp": ramp, "ramp_len": ramp_len, "stone_index": stone_index, "ramp_colours": ramp_colours}


## `bake_rock_shade(width, height, base_offset_y, pixels)` — returns {} when the
## sprite should keep the analytic fallback; else `{data, ramp, ramp_len}` with
## `data` = width*height*4 bytes (RG normal xy, B ridge/cavity bias, A tone code).
static func bake_rock_shade(pixels: PackedByteArray, width: int, height: int, base_offset_y: int) -> Dictionary:
	var w: int = width
	var h: int = height
	if w == 0 or h == 0 or pixels.size() < w * h * 4:
		return {}
	var base_row: int = mini(maxi(h - 1 - base_offset_y, 0), h - 1)
	var extracted: Dictionary = extract_stone_ramp(pixels, w, h, base_row)
	if extracted.is_empty():
		return {}
	var ramp: PackedVector4Array = extracted["ramp"]
	var ramp_len: int = int(extracted["ramp_len"])
	var stone_index: Dictionary = extracted["stone_index"]
	var mask: PackedByteArray = PackedByteArray()
	mask.resize(w * h)
	mask.fill(0)
	for y in range(0, base_row + 1):
		for x in w:
			if pixels[(y * w + x) * 4 + 3] >= 128:
				mask[y * w + x] = 1
	var dist: PackedFloat32Array = _distance_field(mask, w, h)
	# Perceived painted luminance (cube-root) for the emboss + cavity maps.
	var lum: PackedFloat32Array = PackedFloat32Array()
	lum.resize(w * h)
	lum.fill(0.0)
	for y in range(0, base_row + 1):
		for x in w:
			if mask[y * w + x] != 0:
				var o: int = (y * w + x) * 4
				lum[y * w + x] = _paint_height(int(pixels[o]), int(pixels[o + 1]), int(pixels[o + 2]))
	var r_bevel: float = clampf(float(mini(w, h)) * BEVEL_RADIUS_FRACTION, BEVEL_RADIUS_MIN, BEVEL_RADIUS_MAX)
	var re: int = clampi(int(round(float(mini(w, h)) * 0.05)), 1, 2)
	var data: PackedByteArray = PackedByteArray()
	data.resize(w * h * 4)
	data.fill(0)
	for y in h:
		for x in w:
			var o: int = (y * w + x) * 4
			if mask[y * w + x] == 0:
				data[o] = 128
				data[o + 1] = 128
				data[o + 2] = 128
				data[o + 3] = 0
				continue
			var xi: int = x
			var yi: int = y
			# Rounded silhouette bevel: outward = -grad(distance), weight falls to 0 at r.
			var gx: float = (_d_at(dist, w, h, xi + 1, yi) - _d_at(dist, w, h, xi - 1, yi)) * 0.5
			var gy: float = (_d_at(dist, w, h, xi, yi + 1) - _d_at(dist, w, h, xi, yi - 1)) * 0.5
			var gl: float = sqrt(gx * gx + gy * gy)
			var dd: float = dist[y * w + x]
			var weight: float = maxf(1.0 - minf(dd / r_bevel, 1.0), 0.0)
			var nx: float = 0.0
			var ny: float = 0.0
			if gl > 1e-4:
				nx += -(gx / gl) * weight * weight * BEVEL_GAIN
				ny += -(gy / gl) * weight * weight * BEVEL_GAIN
			# Painted facet emboss: central differences of the cube-root luminance.
			var h0: float = lum[y * w + x]
			var dhx: float = _lum_at(lum, mask, w, h, base_row, xi + re, yi, h0) - _lum_at(lum, mask, w, h, base_row, xi - re, yi, h0)
			var dhy: float = _lum_at(lum, mask, w, h, base_row, xi, yi + re, h0) - _lum_at(lum, mask, w, h, base_row, xi, yi - re, h0)
			nx -= dhx * EMBOSS_GAIN
			ny -= dhy * EMBOSS_GAIN
			var nlen: float = sqrt(nx * nx + ny * ny)
			if nlen > 1.0:
				nx /= nlen
				ny /= nlen
			data[o] = int(round(clampf(nx * 0.5 + 0.5, 0.0, 1.0) * 255.0))
			data[o + 1] = int(round(clampf(ny * 0.5 + 0.5, 0.0, 1.0) * 255.0))
			# Ridge / cavity bias against the 3x3 neighbourhood.
			var sum: float = 0.0
			var cnt: float = 0.0
			for dy in range(-1, 2):
				for dx in range(-1, 2):
					var nx_: int = xi + dx
					var ny_: int = yi + dy
					if nx_ >= 0 and ny_ >= 0 and nx_ < w and ny_ <= base_row and mask[ny_ * w + nx_] != 0:
						sum += lum[ny_ * w + nx_]
						cnt += 1.0
			var local: float = sum / maxf(cnt, 1.0)
			var cavity: float = clampf((local - h0) * CAVITY_GAIN, 0.0, 1.0)
			var ridge: float = clampf((h0 - local) * CAVITY_GAIN, 0.0, 1.0)
			var bias: float = ridge - cavity
			data[o + 2] = int(round(clampf(0.5 + 0.5 * bias, 0.0, 1.0) * 255.0))
			var c: int = (int(pixels[o]) << 16) | (int(pixels[o + 1]) << 8) | int(pixels[o + 2])
			var tone: int = int(stone_index.get(c, 0))
			data[o + 3] = tone + 1 if stone_index.has(c) else 0
	return {"data": data, "ramp": ramp, "ramp_len": ramp_len}


static func _d_at(dist: PackedFloat32Array, w: int, h: int, x: int, y: int) -> float:
	if x < 0 or y < 0 or x >= w or y >= h:
		return 0.0
	return dist[y * w + x]


static func _lum_at(lum: PackedFloat32Array, mask: PackedByteArray, w: int, h: int, base_row: int, x: int, y: int, fallback: float) -> float:
	if x < 0 or y < 0 or x >= w or y >= h:
		return fallback
	if y > base_row or mask[y * w + x] == 0:
		return fallback
	return lum[y * w + x]


# ============================================================================
# Rock-shade runtime cache (computed in GDScript, cached per rock sprite rect)
# ============================================================================
#
# The Bevy runtime bakes `rock_shade.rs` data once per rock sprite at `PropArt` build
# time. The Godot port computes the same data on first use for the rock rects the tile
# streamer actually draws (`rock_shade_for`), caches it per (atlas, rect), and keeps the
# textures for the lifetime of the visuals node. Measured on Godot 4.8: all 171 unique
# scatter-rock rects take ~1.8 s total (median 8.5 ms, max 53 ms per rock); 166/171
# (~97 %) bake a stone ramp, matching `scatter_rocks_mostly_bake_a_ramp` (>= 95 %).

var _rock_cache: Dictionary = {}
var _dummy_gray_tex: ImageTexture = null
var _atlas_images: Dictionary = {}
var _sprite_tex_cache: Dictionary = {}
var rock_bake_total_ms: float = 0.0
var rock_bake_count: int = 0


func _atlas_image(cache_key: String, tex) -> Image:
	if _atlas_images.has(cache_key):
		return _atlas_images[cache_key]
	if tex == null:
		return null
	var img: Image = tex.get_image()
	if img != null and img.is_compressed():
		img.decompress()
	_atlas_images[cache_key] = img
	return img


## 1x1 neutral rock-data texture (128,128,128,0) for non-rock props / fallback rocks.
func dummy_rock_data_tex() -> ImageTexture:
	if _dummy_gray_tex == null:
		var img: Image = Image.create_from_data(1, 1, false, Image.FORMAT_RGBA8, PackedByteArray([128, 128, 128, 0]))
		_dummy_gray_tex = ImageTexture.create_from_image(img)
	return _dummy_gray_tex


func rock_key(atlas_file: String, rect: Rect2) -> String:
	return "%s|%d,%d,%d,%d" % [atlas_file, int(round(rect.position.x)), int(round(rect.position.y)), int(round(rect.size.x)), int(round(rect.size.y))]


## Rock shading payload for one manifest entry (computed on first use, cached):
## `{ramp, ramp_len, data_tex, cast_tex, has_bake}`.
##   * `cast_tex`  — the `rock_cast_shadow_mask` image (RGBA: white, alpha = coverage)
##   * `data_tex`  — baked tangent-normal / bias / tone-code data (`R,G` = normal xy
##                   packed, `B` = ridge/cavity bias, `A` = stone tone code + 1)
##   * `ramp`      — 8 linear-RGB swatches (dark → light), `ramp_len` valid swatches
## `has_bake == false` -> the shader takes the analytic fallback (`u_rock_info.x = 0`)
## and shadows use the plain visible sprite silhouette.
func rock_shade_for(atlas_tex, atlas_file: String, rect: Rect2, entry: Dictionary) -> Dictionary:
	var key: String = rock_key(atlas_file, rect)
	if _rock_cache.has(key):
		return _rock_cache[key]
	var r_ramp: PackedVector4Array = PackedVector4Array()
	r_ramp.resize(ROCK_RAMP_MAX)
	for i in ROCK_RAMP_MAX:
		r_ramp[i] = Vector4.ZERO
	var out: Dictionary = {
		"ramp": r_ramp,
		"ramp_len": 0,
		"data_tex": dummy_rock_data_tex(),
		"cast_tex": null,
		"has_bake": false,
	}
	var atlas_img: Image = _atlas_image("tex:" + str(atlas_file), atlas_tex)
	if atlas_img != null:
		var ri: Rect2i = Rect2i(int(round(rect.position.x)), int(round(rect.position.y)), int(round(rect.size.x)), int(round(rect.size.y)))
		var img: Image = atlas_img.get_region(ri)
		if img.get_format() != Image.FORMAT_RGBA8:
			img.convert(Image.FORMAT_RGBA8)
		var w: int = img.get_width()
		var h: int = img.get_height()
		var bo: int = int(entry.get("base_offset_y", 0))
		var px: PackedByteArray = img.get_data()
		var cast_px: PackedByteArray = rock_cast_shadow_mask(px, w, h, bo)
		out["cast_tex"] = ImageTexture.create_from_image(Image.create_from_data(w, h, false, Image.FORMAT_RGBA8, cast_px))
		var t0: int = Time.get_ticks_usec()
		var bake: Dictionary = bake_rock_shade(px, w, h, bo)
		rock_bake_total_ms += float(Time.get_ticks_usec() - t0) / 1000.0
		rock_bake_count += 1
		if not bake.is_empty():
			var data_img: Image = Image.create_from_data(w, h, false, Image.FORMAT_RGBA8, bake["data"])
			out["data_tex"] = ImageTexture.create_from_image(data_img)
			out["ramp"] = bake["ramp"]
			out["ramp_len"] = int(bake["ramp_len"])
			out["has_bake"] = true
	_rock_cache[key] = out
	return out


## Cropped visible sprite texture for one manifest entry (from the atlas the item carries
## in `tex`): rocks get the baked-shadow band stripped (`strip_baked_shadow`), exactly like
## Bevy's visible rock image. Cached per (atlas, rect).
func sprite_texture(atlas_tex, atlas_file: String, rect: Rect2, entry: Dictionary) -> ImageTexture:
	var key: String = "sprite|" + rock_key(atlas_file, rect)
	if _sprite_tex_cache.has(key):
		return _sprite_tex_cache[key]
	var atlas_img: Image = _atlas_image("tex:" + atlas_file, atlas_tex)
	if atlas_img == null:
		return null
	var ri: Rect2i = Rect2i(int(round(rect.position.x)), int(round(rect.position.y)), int(round(rect.size.x)), int(round(rect.size.y)))
	var img: Image = atlas_img.get_region(ri)
	if img.get_format() != Image.FORMAT_RGBA8:
		img.convert(Image.FORMAT_RGBA8)
	if bool(entry.get("strip_baked_shadow", false)):
		var px: PackedByteArray = strip_rock_baked_shadow_band(img.get_data(), img.get_width(), img.get_height(), int(entry.get("base_offset_y", 0)))
		img = Image.create_from_data(img.get_width(), img.get_height(), false, Image.FORMAT_RGBA8, px)
	var tex: ImageTexture = ImageTexture.create_from_image(img)
	_sprite_tex_cache[key] = tex
	return tex


## Cropped 20x32 (player atlas cell) texture, cached per cell rect. Used as the
## `sprite_tex` of the player shadow / reflection emitters (the emitters sample UV 0..1
## of a whole standalone sprite, like Bevy's per-frame `Image` handles).
func crop_texture(src_tex, src: Rect2) -> ImageTexture:
	if src_tex == null:
		return null
	var key: String = "crop|%s|%d,%d,%d,%d" % [str(src_tex.get_instance_id()), int(round(src.position.x)), int(round(src.position.y)), int(round(src.size.x)), int(round(src.size.y))]
	if _sprite_tex_cache.has(key):
		return _sprite_tex_cache[key]
	var atlas_img: Image = _atlas_image("id:" + str(src_tex.get_instance_id()), src_tex)
	if atlas_img == null:
		return null
	var ri: Rect2i = Rect2i(int(round(src.position.x)), int(round(src.position.y)), int(round(src.size.x)), int(round(src.size.y)))
	var img: Image = atlas_img.get_region(ri)
	if img.get_format() != Image.FORMAT_RGBA8:
		img.convert(Image.FORMAT_RGBA8)
	var tex: ImageTexture = ImageTexture.create_from_image(img)
	_sprite_tex_cache[key] = tex
	return tex
