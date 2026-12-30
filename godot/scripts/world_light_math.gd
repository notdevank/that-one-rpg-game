extends RefCounted
class_name WorldLightMath
## Pure math helpers for `world_light_layer.gd` — 1:1 ports of the formulas in the Bevy
## smooth-terrain sources (never edited here, reference only):
##   src/smooth_terrain/sky.rs        (firefly cell hash / pool / colours, cloud overlay)
##   src/smooth_terrain/relief.rs     (relief view dims, origin, clamp limits)
##   src/smooth_terrain/shader_fx.rs  (view_metrics, shadow_target_dims, shadow tint/opacity,
##                                     cloud strength, TerrainFxConfig helpers)
## Everything is static and allocation-light so the headless test can check the formulas
## directly against the Rust ones.

const VIEW_W: int = 480
const VIEW_H: int = 270
const VIEW_HEIGHT: float = 270.0
const ZOOM_MIN: float = 0.5
const ZOOM_MAX: float = 2.0

const CLOUD_TEX_W: int = 512
const CLOUD_TEX_H: int = 288
const CLOUD_MAP_Y_SCALE: float = 1.0
const MAX_RELIEF_HEIGHT_PX: float = 256.0

const SKY_TEX_W: int = 512
const SKY_TEX_H: int = 256

const FIREFLY_POOL: int = 192
const FIREFLY_CELL: float = 56.0
const FIREFLY_DENSITY: float = 0.28

## Mood presets (sky.rs `MoodPreset`): Morning, Noon, Sunset, Twilight, Night.
const MOOD_TIMES: Array = [0.34, 0.50, 0.72, 0.79, 0.02]
const MOOD_LABELS: Array = ["Morning", "Noon", "Sunset", "Twilight", "Night"]
const MOOD_NOON: int = 1

## Per-biome firefly affinity (`biome_weather_profile(biome).firefly_affinity`, weather.rs),
## indexed by `WorldCore.biome_at` order:
## EmeraldMeadow, AutumnWoodland, BorealTaiga, SnowyAlpine, GloamfenMarsh, SunlitSavanna,
## SunbakedDesert, Rainforest, HighlandRock.
const FIREFLY_AFFINITY: Array = [1.00, 0.65, 0.15, 0.00, 1.35, 0.30, 0.00, 0.80, 0.00]


# ---------------------------------------------------------------------------
# View metrics (shader_fx.rs:1218-1242)
# ---------------------------------------------------------------------------

## (vis_w, vis_h, cover_w, cover_h) in world px, exactly like `view_metrics()`.
## `aspect` is the virtual view aspect (480/270 in the 480x270 viewport render).
static func view_metrics(smoothed_zoom: float, cover_zoom: float, aspect: float = float(VIEW_W) / float(VIEW_H)) -> Vector4:
	var zoom: float = clampf(smoothed_zoom, ZOOM_MIN, ZOOM_MAX)
	var cover: float = clampf(cover_zoom, ZOOM_MIN, ZOOM_MAX)
	var vis_h: float = VIEW_HEIGHT / zoom
	var vis_w: float = vis_h * aspect
	var cover_h: float = VIEW_HEIGHT / cover
	var cover_w: float = cover_h * maxf(aspect, 1.0)
	return Vector4(vis_w, vis_h, cover_w, cover_h)


## (tw, th) of the offscreen sprite-shadow mask target (shader_fx.rs:1245-1256): 1 texel ≈
## 1 world px, min 16, longest side capped at 1024.
static func shadow_target_dims(cover_w: float, cover_h: float) -> Vector2i:
	var w: float = ceilf(cover_w)
	var h: float = ceilf(cover_h)
	w = maxf(w, 16.0)
	h = maxf(h, 16.0)
	var longest: float = maxf(w, h)
	if longest > 1024.0:
		var s: float = 1024.0 / longest
		w = maxf(ceilf(w * s), 16.0)
		h = maxf(ceilf(h * s), 16.0)
	return Vector2i(int(w), int(h))


## (w, h) of the relief elevation view texture (relief.rs:388-393): ceil then clamp 16..2048.
static func relief_view_dims(cover_w: float, cover_h: float) -> Vector2i:
	return Vector2i(
		int(clampf(ceilf(cover_w), 16.0, 2048.0)),
		int(clampf(ceilf(cover_h), 16.0, 2048.0)))


## Screen-space (px, y down) top-left of the composited relief view (relief.rs:557-559).
## Rust `f32::round()` rounds half away from zero, same as GDScript `roundi()`.
static func relief_view_origin(snapped: Vector2, cover_w: float, cover_h: float) -> Vector2i:
	return Vector2i(roundi(snapped.x - cover_w * 0.5), roundi(snapped.y - cover_h * 0.5))


# ---------------------------------------------------------------------------
# Shadow composite colour (shader_fx.rs sync_shadow_view)
# ---------------------------------------------------------------------------

static func srgb_to_linear(c: float) -> float:
	if c <= 0.04045:
		return c / 12.92
	return pow((c + 0.055) / 1.055, 2.4)


## Linear multiply colour of the unified shadow tint: sRGB-authored per-mood vectors are
## interpolated in sRGB, then converted once to linear.
static func shadow_tint_linear(day: float, tw: float, night: float) -> Vector3:
	var w_sum: float = maxf(day + tw + night, 0.001)
	var r: float = (0.42 * day + 0.40 * tw + 0.32 * night) / w_sum
	var g: float = (0.50 * day + 0.38 * tw + 0.38 * night) / w_sum
	var b: float = (0.76 * day + 0.68 * tw + 0.62 * night) / w_sum
	return Vector3(srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b))


## `cast_alpha` in ShadowCompositeUniforms.shadow_params.z.
static func shadow_opacity(day: float, tw: float, night: float) -> float:
	var w_sum: float = maxf(day + tw + night, 0.001)
	return clampf((0.74 * day + 0.62 * tw + 0.44 * night) / w_sum, 0.36, 0.78)


## Shadow softness in mask texels: `cfg.shadow_softness * (mask_h / vis_h)`.
static func shadow_softness_texels(shadow_softness: float, mask_h: float, vis_h: float) -> float:
	return shadow_softness * (mask_h / maxf(vis_h, 0.001))


## Bevy `TerrainFxConfig::cloud_strength()` for the effective cloud mode (0 off, 1 subtle,
## 2 soft → 0.0 / 0.52 / 0.78).
static func cloud_strength(cloud_mode_effective: int) -> float:
	if cloud_mode_effective <= 0:
		return 0.0
	if cloud_mode_effective == 1:
		return 0.52
	return 0.78


## Bevy `TerrainFxConfig::bloom_boost()` (all_fx ? mode 0→0, 1→0.65, else 1.15 : 0).
static func bloom_boost(bloom_mode: int, all_fx: bool) -> float:
	if not all_fx:
		return 0.0
	if bloom_mode <= 0:
		return 0.0
	if bloom_mode == 1:
		return 0.65
	return 1.15


# ---------------------------------------------------------------------------
# Sky pass (sky.rs sync_sky_pass)
# ---------------------------------------------------------------------------

## Sun/moon disc visibility after cloud cover & precipitation occlusion (sky.rs).
static func body_occlusion(cloud_coverage: float) -> float:
	return 1.0 - 0.85 * clampf(cloud_coverage, 0.0, 1.0)

static func sun_visibility_occluded(sun_visibility: float, cloud_coverage: float) -> float:
	return sun_visibility * body_occlusion(cloud_coverage)

static func moon_visibility_occluded(moon_visibility: float, cloud_coverage: float, precip: float) -> float:
	return moon_visibility * body_occlusion(cloud_coverage) * (1.0 - 0.70 * clampf(precip, 0.0, 1.0))


# ---------------------------------------------------------------------------
# Fireflies (sky.rs: cell_hash / sync_fireflies)
# ---------------------------------------------------------------------------

## 32-bit wrap-around multiply (GDScript ints are 64-bit signed; Rust uses u32 wrapping).
static func mul32(a: int, b: int) -> int:
	a &= 0xFFFFFFFF
	b &= 0xFFFFFFFF
	var lo: int = (a & 0xFFFF) * b
	var hi: int = ((a >> 16) * b) & 0xFFFF
	return (lo + (hi << 16)) & 0xFFFFFFFF


## Deterministic 0..1 hash of an integer firefly cell + salt (sky.rs `cell_hash`).
static func firefly_cell_hash(cx: int, cy: int, salt: int) -> float:
	var x: int = mul32(cx, 0x9E3779B1)
	x ^= mul32(cy, 0x85EBCA6B)
	x ^= mul32(salt, 0xC2B2AE35)
	x &= 0xFFFFFFFF
	x ^= x >> 16
	x = mul32(x, 0x7FEB352D)
	x ^= x >> 15
	x = mul32(x, 0x846CA68B)
	x ^= x >> 16
	return float(x & 0x00FFFFFF) / 16777216.0


## One firefly candidate of cell (cx, cy) at shader time `t`, or [] when the cell is empty.
## `density` = clamp(base_density * affinity, 0, 0.62). Returns [world_screen_x, world_screen_y,
## phase, hue] (screen space: x right, y down).
static func firefly_candidate(cx: int, cy: int, t: float, density: float) -> Array:
	var d: float = clampf(density, 0.0, 0.62)
	if d <= 0.0005 or firefly_cell_hash(cx, cy, 0) >= d:
		return []
	var bx: float = (float(cx) + firefly_cell_hash(cx, cy, 1)) * FIREFLY_CELL
	var by: float = (float(cy) + firefly_cell_hash(cx, cy, 2)) * FIREFLY_CELL
	var ph: float = firefly_cell_hash(cx, cy, 3) * TAU
	var ox: float = sin(t * 0.55 + ph) * 9.0 + cos(t * 1.2 + ph * 2.1) * 3.0
	var oy: float = cos(t * 0.8 + ph * 1.7) * 6.0 + sin(t * 1.1 + ph) * 2.0
	return [bx + ox, by + oy, ph, firefly_cell_hash(cx, cy, 4)]


## Linear HDR colour of one firefly (sky.rs sync_fireflies): amber (0.55 / 2.85 / 3.65 cyan
## when hue < 0.22; else 3.65 / 2.75 / 0.65 amber) × intensity.
static func firefly_linear_color(hue: float, ph: float, t: float, glow: float, weather_factor: float = 1.0) -> Vector3:
	var pulse: float = 0.55 + 0.45 * sin(t * 3.2 + ph * 3.0)
	var inten: float = (0.35 + 0.65 * glow) * pulse * (0.35 + 0.65 * weather_factor)
	if hue < 0.22:
		return Vector3(0.55 * inten, 2.85 * inten, 3.65 * inten)
	return Vector3(3.65 * inten, 2.75 * inten, 0.65 * inten)


static func firefly_affinity(biome: int) -> float:
	if biome < 0 or biome >= FIREFLY_AFFINITY.size():
		return 1.0
	return float(FIREFLY_AFFINITY[biome])


# ---------------------------------------------------------------------------
# Mood presets (sky.rs MoodPreset)
# ---------------------------------------------------------------------------

static func mood_next(index: int) -> int:
	return (index + 1) % MOOD_TIMES.size()

static func mood_time(index: int) -> float:
	return float(MOOD_TIMES[clampi(index, 0, MOOD_TIMES.size() - 1)])

static func mood_label(index: int) -> String:
	return str(MOOD_LABELS[clampi(index, 0, MOOD_LABELS.size() - 1)])


# ---------------------------------------------------------------------------
# Cloud overlay + atmosphere value helpers
# ---------------------------------------------------------------------------

## Atmosphere cloud-cover ratio (vis / cover) used for god-ray occlusion sampling.
static func cloud_ratio(view_extent: float, cover_extent: float) -> float:
	if cover_extent > 0.0:
		return view_extent / cover_extent
	return 1.0
