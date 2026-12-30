class_name WorldWaterField
extends RefCounted
## Open-world water field: builds and maintains the three view-sized buffers the
## `world_water.gdshader` samples — `meta`, `flow` and `scene` — for a camera view rect
## (top-left world screen px `origin`, size `view_w × view_h`) of the smooth-terrain world.
##
## Pure GDScript port of the per-pixel classification + tile/view composition of Bevy's
## `src/smooth_terrain/water_world.rs` (`classify_water`, `build_tile_water`,
## `write_water_cell`, `mark_beach_swash`, `compose_view`), adapted to the documented
## `WorldCore` GDScript API.
##
## Buffers (channel layout identical to Bevy / `world_water.gdshader`):
## * `meta` (u32 per pixel: R | G<<8 | B<<16 | A<<24)
##   - water: R=0, G=depth (0..255, >=1), B=estuary*230, A=fade*255
##   - solid: R=255, G=swash direction octant code (dir/7*255) or 0, B=shore distance px
##     (0..12, swash sand) or 0, A=255 swash-sand flag or 0
## * `flow` (u32 per pixel: R | G<<8 | B<<16 | A<<24)
##   - water: R/G=0.5+0.5*flow dir (or swamp duckweed density / highlight), B=flow speed
##     (river / estuary), beach exposure or swamp algae, A=style/5*255
##     (0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp)
##   - solid swash: R/G=0.5+0.5*unit dir toward nearest ocean/beach water, A=live sand
##     wetness 0..255 (packed by `update_wetness`)
## * `scene` (Image, RGBA8 sRGB): terrain tile pixels under the view (terrain_smooth's
##   painter already draws `water_beds` bed art / land art); sampled by the water shader
##   for the bed seen through absorption, bank mirror and swash sand.
##
## Provider auto-detect (see `setup`):
##  1. `"fill"`  — `core.water_fill(x, y, w, h) -> {"meta": PackedByteArray,
##                 "flow": PackedByteArray}` (world-screen rect at `(x, y)`, w*h*4 bytes,
##                 world_water channel layout). Bulk; used if present and valid.
##  2. `"info"`  — `core.water_info_at(x, y)` (or `water_at`) -> Dictionary
##                 `{water, depth, style(0..5), fx, fy, speed, coast_water, fade, estuary}`
##                 at a world ground point `(x, y)` (exact Bevy `classify_water` semantics).
##  3. `"depth"` — documented API fallback: `water_depth_at`, `water_flow_at`, `biome_at`;
##                 style/depth/flow from depth+flow+biome heuristics (no lake/sea raw
##                 fields): flowing water -> River (marsh -> Swamp), still water -> sea
##                 (depth<0.30 Beach else Ocean) or lake (Pond/Cenote/Swamp) detected by a
##                 coarse enclosure probe; fade = 1, estuary = 0.
##
## Spatial strategy: classification runs on a world-aligned coarse grid (step 2 world px,
## step 4 when the view is larger than ~200k px) cached per cell (`_cells`), then each
## coarse cell is projected to screen space (`row = round(y - z)`, the same painter
## projection Bevy's tile scan uses) and written as a `step × step` block. Cells that touch
## a water/land boundary are refined per world pixel when the provider can classify single
## points. On camera moves the view buffers are shifted (C-speed row slicing) and only the
## newly exposed strips are classified, so walking only samples what is new. Beach swash
## (nearest ocean/beach water distance + direction) is a 13 px bounded BFS over the new
## strips, and live sand wetness (`update_wetness`) is a round-robin CPU update over the
## swash pixel list (budgeted per frame).

const VIEW_W: int = 480
const VIEW_H: int = 270
const WATER_MAX_Z: float = 20.0
const SWASH_MAX_DIST: int = 12
const SWASH_REACH: int = 13
const STYLE_OCEAN: int = 0
const STYLE_BEACH: int = 1
const STYLE_POND: int = 2
const STYLE_CENOTE: int = 3
const STYLE_RIVER: int = 4
const STYLE_SWAMP: int = 5
const BIOME_GLOAMFEN: int = 4
const BIOME_RAINFOREST: int = 7
const MAX_CACHE: int = 300000
const NO_ORIGIN: int = 0x3FFFFFFF
const DEFAULT_LAND := Color8(48, 72, 48, 255)

# Pixel word helpers (meta/flow are PackedInt32Array of little-endian RGBA words).
const META_LAND_WORD: int = 255                    # R=255, G=0, B=0, A=0
const FLOW_NEUTRAL_WORD: int = 128 | (128 << 8)    # R=128, G=128, B=0, A=0
const DEFAULT_META_ROW_WORD: int = 255
const DEFAULT_FLOW_ROW_WORD: int = 128 | (128 << 8)

var core = null
var host = null
## Active provider: "fill" | "info" | "depth" | "none".
var provider: String = "none"

var view_w: int = 0
var view_h: int = 0
## Top-left world screen px of the current view.
var origin: Vector2i = Vector2i(NO_ORIGIN, NO_ORIGIN)
var world_seed: int = -1
## Coarse classification step in world px (2, or 4 for large views).
var step: int = 2

## View-sized buffers (length view_w * view_h).
var meta: PackedInt32Array = PackedInt32Array()
var flow: PackedInt32Array = PackedInt32Array()
var scene_img: Image = null

var water_count: int = 0
var swash_count: int = 0
var has_water: bool = false
var meta_dirty: bool = true
var flow_dirty: bool = true
var scene_dirty: bool = true

## Live beach-sand wetness (view-sized, only meaningful on swash pixels).
var wetness: PackedFloat32Array = PackedFloat32Array()
var wetness_enabled: bool = true
## Max swash pixels updated per frame (Bevy updates all every frame).
var wetness_budget: int = 900

var _cells: Dictionary = {}            # Vector2i coarse world cell -> int packed word
var _last_key := Vector2i(0x7FFFFFF, 0x7FFFFFF)
var _last_value: int = 0
var _probe_cache: Dictionary = {}      # Vector2i 8-px block -> bool lake
var _tile_images: Dictionary = {}      # Vector2i tile key -> Image
var _scene_missing: Dictionary = {}    # Vector2i tile key -> Rect2i (view coords)
var _swash: PackedInt32Array = PackedInt32Array()  # view pixel indices of swash sand
var _wet_cursor: int = 0
var _info_fn: String = ""
var _fill_failed: bool = false
# Stats (tests / doc).
var last_update_ms: float = 0.0
var full_rebuilds: int = 0
var strip_updates: int = 0
var last_full_rebuild_ms: float = 0.0


func setup(core_: Variant, host_: Variant) -> void:
	core = core_
	host = host_
	_fill_failed = false
	_detect_provider()


func _detect_provider() -> void:
	provider = "none"
	_info_fn = ""
	if core == null:
		return
	if core.has_method("water_fill"):
		provider = "fill"
	if core.has_method("water_info_at"):
		_info_fn = "water_info_at"
	elif core.has_method("water_at"):
		_info_fn = "water_at"
	if provider != "fill":
		if _info_fn != "":
			provider = "info"
		elif core.has_method("water_depth_at"):
			provider = "depth"


## Textures the layer must (re)create for the current view size (even sizes).
static func desired_view_extents(aspect: float, coverage_zoom: float) -> Vector2i:
	var a: float = aspect if (is_finite(aspect) and aspect > 0.2) else (float(VIEW_W) / float(VIEW_H))
	var z: float = clampf(coverage_zoom, 0.5, 2.0)
	var w: int = maxi(VIEW_W, int(ceil(float(VIEW_H) * maxf(a, 1.0) / z)))
	var h: int = maxi(VIEW_H, int(ceil(float(VIEW_H) / z)))
	return Vector2i((w + 1) & ~1, (h + 1) & ~1)


## Drop all cached world data (seed change) and force a full rebuild on the next update.
func reset_for_seed(seed_value: int) -> void:
	world_seed = seed_value
	_cells.clear()
	_last_key = Vector2i(0x7FFFFFF, 0x7FFFFFF)
	_last_value = 0
	_probe_cache.clear()
	_tile_images.clear()
	_scene_missing.clear()
	origin = Vector2i(NO_ORIGIN, NO_ORIGIN)
	_swash = PackedInt32Array()
	wetness = PackedFloat32Array()
	_wet_cursor = 0
	water_count = 0
	swash_count = 0
	has_water = false
	meta_dirty = true
	flow_dirty = true
	scene_dirty = true


## Make sure the view buffers exist for `w × h` (does not fill them).
func resize_buffers(w: int, h: int) -> void:
	view_w = maxi(2, w) & ~1
	view_h = maxi(2, h) & ~1
	var n: int = view_w * view_h
	meta = PackedInt32Array()
	meta.resize(n)
	meta.fill(META_LAND_WORD)
	flow = PackedInt32Array()
	flow.resize(n)
	flow.fill(FLOW_NEUTRAL_WORD)
	scene_img = Image.create(view_w, view_h, false, Image.FORMAT_RGBA8)
	scene_img.fill(DEFAULT_LAND)
	wetness = PackedFloat32Array()
	wetness.resize(n)
	wetness.fill(0.0)
	_swash = PackedInt32Array()
	swash_count = 0
	water_count = 0
	_scene_missing.clear()
	origin = Vector2i(NO_ORIGIN, NO_ORIGIN)
	meta_dirty = true
	flow_dirty = true
	scene_dirty = true


## Update the view for origin `(ox, oy)` and size `(vw, vh)`.
## Returns {"changed": bool, "resized": bool, "has_water": bool, "full": bool}.
func update(ox: int, oy: int, vw: int, vh: int) -> Dictionary:
	var t0: int = Time.get_ticks_usec()
	var s: int = int(core.seed()) if (core != null and core.has_method("seed")) else world_seed
	if s != world_seed:
		reset_for_seed(s)
	var want_w: int = maxi(2, vw) & ~1
	var want_h: int = maxi(2, vh) & ~1
	var resized: bool = false
	if view_w != want_w or view_h != want_h:
		resize_buffers(want_w, want_h)
		resized = true
		# Large views (zoomed out) use a 4-px coarse step so the sample count stays flat.
		step = 2 if (view_w * view_h) <= 200000 else 4
	var full: bool = false
	var changed: bool = false
	if origin.x == NO_ORIGIN or resized:
		_full_rebuild(ox, oy)
		full = true
		changed = true
	elif ox != origin.x or oy != origin.y:
		var dx: int = ox - origin.x
		var dy: int = oy - origin.y
		if absi(dx) >= view_w or absi(dy) >= view_h:
			_full_rebuild(ox, oy)
			full = true
			changed = true
		else:
			_incremental_move(ox, oy, dx, dy)
			changed = true
	# Newly streamed terrain tiles: blit them into the scene buffer when they arrive.
	if _refresh_missing_tiles():
		scene_dirty = true
		changed = true
	# Keep the world cell cache bounded (evict cells far outside the view).
	if _cells.size() > MAX_CACHE:
		_prune_cache()
	last_update_ms = float(Time.get_ticks_usec() - t0) / 1000.0
	return {"changed": changed, "resized": resized, "has_water": has_water, "full": full}


# ---------------------------------------------------------------------------------------
# Full rebuild / incremental move
# ---------------------------------------------------------------------------------------

func _full_rebuild(ox: int, oy: int) -> void:
	var t0: int = Time.get_ticks_usec()
	origin = Vector2i(ox, oy)
	var n: int = view_w * view_h
	meta.fill(META_LAND_WORD)
	flow.fill(FLOW_NEUTRAL_WORD)
	_swash = PackedInt32Array()
	wetness.fill(0.0)
	_wet_cursor = 0
	_scene_missing.clear()
	# Scene buffer: terrain tile art under the view.
	scene_img.fill(DEFAULT_LAND)
	_blit_tiles_rect(0, 0, view_w, view_h, false)
	var used_fill: bool = false
	if provider == "fill" and not _fill_failed:
		used_fill = _fill_full_from_core()
		if not used_fill:
			_fill_failed = true
			_detect_provider_fallback()
	if not used_fill:
		_fill_rect_coarse(0, 0, view_w, view_h)
	_swash_rect(0, 0, view_w, view_h, false)
	_recount_view()
	meta_dirty = true
	flow_dirty = true
	scene_dirty = true
	full_rebuilds += 1
	last_full_rebuild_ms = float(Time.get_ticks_usec() - t0) / 1000.0


func _detect_provider_fallback() -> void:
	if _info_fn != "":
		provider = "info"
	elif core != null and core.has_method("water_depth_at"):
		provider = "depth"
	else:
		provider = "none"


func _incremental_move(ox: int, oy: int, dx: int, dy: int) -> void:
	# Count what falls out of the view (old coordinates).
	var dropped_rects: Array = _dropped_rects(dx, dy)
	var dropped_water: int = 0
	for r in dropped_rects:
		dropped_water += _count_rect_water(r)
	# Shift the buffers: new[x, y] = old[x + dx, y + dy].
	meta = _shift_words(meta, view_w, view_h, dx, dy, DEFAULT_META_ROW_WORD)
	flow = _shift_words(flow, view_w, view_h, dx, dy, DEFAULT_FLOW_ROW_WORD)
	_shift_swash_list(dx, dy)
	_shift_scene(dx, dy)
	_shift_missing_tiles(dx, dy)
	origin = Vector2i(ox, oy)
	# Fill newly exposed strips.
	var strips: Array = []  # Rect2i in view coords [x0, x1) × [y0, y1)
	if dx > 0:
		strips.append(Rect2i(view_w - dx, 0, dx, view_h))
	elif dx < 0:
		strips.append(Rect2i(0, 0, -dx, view_h))
	if dy > 0:
		strips.append(Rect2i(0, view_h - dy, view_w, dy))
	elif dy < 0:
		strips.append(Rect2i(0, 0, view_w, -dy))
	var added_water: int = 0
	for r in strips:
		var r2: Rect2i = r
		var x0: int = r2.position.x
		var y0: int = r2.position.y
		var x1: int = x0 + r2.size.x
		var y1: int = y0 + r2.size.y
		if x0 < 0 or y0 < 0 or x1 > view_w or y1 > view_h or x1 <= x0 or y1 <= y0:
			continue
		var filled_core: bool = false
		if provider == "fill" and not _fill_failed:
			filled_core = _fill_strip_from_core(x0, y0, x1, y1)
			if not filled_core:
				_fill_failed = true
				_detect_provider_fallback()
		if not filled_core:
			_fill_rect_coarse(x0, y0, x1, y1)
		_swash_rect(x0, y0, x1, y1, false)
		_blit_tiles_rect(x0, y0, x1, y1, false)
	for r in strips:
		var r2: Rect2i = r
		added_water += _count_rect_water(r2)
	water_count = maxi(0, water_count - dropped_water + added_water)
	swash_count = _swash.size()
	has_water = water_count > 0 or swash_count > 0
	meta_dirty = true
	flow_dirty = true
	scene_dirty = true
	strip_updates += 1


func _dropped_rects(dx: int, dy: int) -> Array:
	# Old-side rectangles that leave the view when the camera moves by (dx, dy).
	var out: Array = []
	if dy > 0:
		out.append(Rect2i(0, 0, view_w, mini(dy, view_h)))
	elif dy < 0:
		var h: int = mini(-dy, view_h)
		out.append(Rect2i(0, view_h - h, view_w, h))
	var y_trim_top: int = clampi(dy, 0, view_h)
	var y_trim_bot: int = clampi(dy, 0, view_h)
	var y0: int = y_trim_top
	var y1: int = view_h - y_trim_bot
	if y1 <= y0:
		return out
	if dx > 0:
		out.append(Rect2i(0, y0, mini(dx, view_w), y1 - y0))
	elif dx < 0:
		var w: int = mini(-dx, view_w)
		out.append(Rect2i(view_w - w, y0, w, y1 - y0))
	return out


static func _shift_words(src: PackedInt32Array, vw: int, vh: int, dx: int, dy: int, default_word: int) -> PackedInt32Array:
	var x_start: int = maxi(0, -dx)
	var x_end: int = mini(vw, vw - dx)
	var default_row := PackedInt32Array()
	default_row.resize(vw)
	default_row.fill(default_word)
	var out := PackedInt32Array()
	if x_start >= x_end:
		out.resize(vw * vh)
		out.fill(default_word)
		return out
	var left_n: int = x_start
	var mid_n: int = x_end - x_start
	var right_n: int = vw - x_end
	for y in range(vh):
		var sy: int = y + dy
		if sy < 0 or sy >= vh:
			out.append_array(default_row)
			continue
		var src_row: int = sy * vw
		if left_n > 0:
			out.append_array(default_row.slice(0, left_n))
		out.append_array(src.slice(src_row + x_start + dx, src_row + x_end + dx))
		if right_n > 0:
			out.append_array(default_row.slice(0, right_n))
	return out


func _shift_swash_list(dx: int, dy: int) -> void:
	# Swash marks (and wetness) move with the world content; freshly exposed pixels start
	# clear (buffers were default-filled).
	wetness.fill(0.0)
	if _swash.is_empty():
		return
	var vw: int = view_w
	var vh: int = view_h
	var out := PackedInt32Array()
	var n: int = 0
	for i in range(_swash.size()):
		var idx: int = _swash[i]
		var x: int = idx % vw - dx
		var y: int = int(idx / vw) - dy
		if x >= 0 and x < vw and y >= 0 and y < vh:
			var ni: int = y * vw + x
			wetness[ni] = wetness[idx]
			out.append(ni)
			n += 1
	_swash = out


func _shift_scene(dx: int, dy: int) -> void:
	if scene_img == null:
		return
	var bytes: PackedByteArray = scene_img.get_data()
	var vw: int = view_w
	var vh: int = view_h
	var row_bytes: int = vw * 4
	var default_row := PackedByteArray()
	default_row.resize(row_bytes)
	var c := DEFAULT_LAND
	for i in range(vw):
		default_row[i * 4] = c.r8
		default_row[i * 4 + 1] = c.g8
		default_row[i * 4 + 2] = c.b8
		default_row[i * 4 + 3] = 255
	var out := PackedByteArray()
	var x_start: int = maxi(0, -dx)
	var x_end: int = mini(vw, vw - dx)
	if x_start >= x_end:
		out.resize(vw * vh * 4)
		out.fill(0)
		for y in range(vh):
			var dst: int = y * row_bytes
			for i in range(row_bytes):
				out[dst + i] = default_row[i]
		scene_img.set_data(vw, vh, false, Image.FORMAT_RGBA8, out)
		return
	var left_bytes: int = x_start * 4
	var right_bytes: int = (vw - x_end) * 4
	for y in range(vh):
		var sy: int = y + dy
		if sy < 0 or sy >= vh:
			out.append_array(default_row)
			continue
		var src_row: int = sy * row_bytes
		if left_bytes > 0:
			out.append_array(default_row.slice(0, left_bytes))
		out.append_array(bytes.slice(src_row + (x_start + dx) * 4, src_row + (x_end + dx) * 4))
		if right_bytes > 0:
			out.append_array(default_row.slice(0, right_bytes))
	scene_img.set_data(vw, vh, false, Image.FORMAT_RGBA8, out)


static func _splice_bytes(dst: PackedByteArray, at: int, chunk: PackedByteArray) -> PackedByteArray:
	# Overwrite dst[at .. at+chunk.size()) with chunk (dst already full size).
	var n: int = chunk.size()
	if n <= 0:
		return dst
	dst.insert(at, chunk)
	dst.remove(at + n, n)
	return dst


func _shift_missing_tiles(dx: int, dy: int) -> void:
	if _scene_missing.is_empty():
		return
	var out: Dictionary = {}
	for key in _scene_missing:
		var r: Rect2i = _scene_missing[key]
		r.position -= Vector2i(dx, dy)
		if r.position.x + r.size.x > 0 and r.position.y + r.size.y > 0 and r.position.x < view_w and r.position.y < view_h:
			out[key] = r
	_scene_missing = out


# ---------------------------------------------------------------------------------------
# Classification (coarse world cells -> projected screen pixels)
# ---------------------------------------------------------------------------------------

## Packed coarse-cell word (0 = land):
## bit0 water; bits1..3 style; bits4..11 depth; bits12..19 fade; bits20..27 estuary;
## bits28..35 fx byte; bits36..43 fy byte; bits44..51 speed byte; bits52..58 row_off+32.
func _pack_cell(style: int, depth: float, fade: float, estuary: float, fx: float, fy: float, speed: float, row_off: int) -> int:
	var db: int = clampi(roundi(depth * 255.0), 1, 255)
	var fb: int = clampi(roundi(fade * 255.0), 0, 255)
	var eb: int = clampi(roundi(estuary * 230.0), 0, 230)
	var xb: int = clampi(roundi((0.5 + 0.5 * clampf(fx, -1.0, 1.0)) * 255.0), 0, 255)
	var yb: int = clampi(roundi((0.5 + 0.5 * clampf(fy, -1.0, 1.0)) * 255.0), 0, 255)
	var sb: int = clampi(roundi(speed * 255.0), 0, 255)
	var ro: int = clampi(row_off + 32, 0, 127)
	return 1 | ((style & 7) << 1) | (db << 4) | (fb << 12) | (eb << 20) | (xb << 28) | (yb << 36) | (sb << 44) | (ro << 52)


func _cell(cx: int, cy: int) -> int:
	if cx == _last_key.x and cy == _last_key.y:
		return _last_value
	var key := Vector2i(cx, cy)
	var v: int = _cells.get(key, -1)
	if v == -1:
		v = _classify_cell(cx, cy)
		_cells[key] = v
	_last_key = key
	_last_value = v
	return v


func _classify_cell(cx: int, cy: int) -> int:
	if core == null:
		return 0
	var half: float = float(step) * 0.5
	var wx: float = float(cx * step) + half
	var wy: float = float(cy * step) + half
	var info: Dictionary = _info_direct(wx, wy)
	if info.is_empty():
		return 0
	var z: float = float(core.height_at(wx, wy))
	var row_off: int = clampi(-int(ceil(z)), -32, 31)
	return _pack_from_info(info, row_off)


func _pack_from_info(info: Dictionary, row_off: int) -> int:
	var style: int = clampi(int(info.get("style", STYLE_OCEAN)), 0, 5)
	var depth: float = clampf(float(info.get("depth", 0.0)), 0.0, 1.0)
	var fade: float = clampf(float(info.get("fade", 1.0)), 0.0, 1.0)
	var estuary: float = clampf(float(info.get("estuary", 0.0)), 0.0, 1.0)
	var fx: float = clampf(float(info.get("fx", 0.0)), -1.0, 1.0)
	var fy: float = clampf(float(info.get("fy", 0.0)), -1.0, 1.0)
	var speed: float = clampf(float(info.get("speed", 0.0)), 0.0, 1.0)
	return _pack_cell(style, depth, fade, estuary, fx, fy, speed, row_off)


## Provider classification at one world ground point. Returns {} on dry land.
func _info_direct(wx: float, wy: float) -> Dictionary:
	if provider == "fill":
		# Fill provider: only per-point fallback is available if explicitly asked.
		return _info_from_depth(wx, wy)
	if _info_fn != "":
		var info: Variant = core.call(_info_fn, wx, wy)
		if info is Dictionary and bool(info.get("water", false)):
			return info
		return {}
	if provider == "depth":
		return _info_from_depth(wx, wy)
	return {}


## Documented-API fallback: depth + flow + biome heuristics.
func _info_from_depth(wx: float, wy: float) -> Dictionary:
	if core == null or not core.has_method("water_depth_at"):
		return {}
	var depth: float = float(core.water_depth_at(wx, wy))
	if depth <= 0.0:
		return {}
	var fl: Vector3 = Vector3.ZERO
	if core.has_method("water_flow_at"):
		var f: Variant = core.water_flow_at(wx, wy)
		if f is Vector3:
			fl = f
	var speed: float = clampf(fl.z, 0.0, 1.0)
	var fx: float = fl.x
	var fy: float = fl.y
	var biome: int = int(core.biome_at(wx, wy)) if core.has_method("biome_at") else 0
	var style: int = STYLE_OCEAN
	if speed > 0.02:
		# Flowing water: river channel (marsh rivers take the swamp look).
		style = STYLE_SWAMP if biome == BIOME_GLOAMFEN else STYLE_RIVER
	else:
		fx = 0.0
		fy = 0.0
		if _is_lake(wx, wy, depth):
			if biome == BIOME_GLOAMFEN:
				style = STYLE_SWAMP
			elif biome == BIOME_RAINFOREST:
				style = STYLE_CENOTE
			else:
				style = STYLE_POND
		else:
			style = STYLE_BEACH if depth < 0.30 else STYLE_OCEAN
	return {
		"water": true,
		"depth": depth,
		"style": style,
		"fx": fx,
		"fy": fy,
		"speed": speed,
		"coast_water": style <= STYLE_BEACH or style == STYLE_POND,
		"fade": 1.0,
		"estuary": 0.0,
	}


func _is_lake(wx: float, wy: float, depth: float) -> bool:
	# Coarse enclosure probe: a still-water cell surrounded by land within ~64 px is a
	# lake/pond; water that keeps going in most directions is sea/large water.
	if depth >= 0.55:
		return false
	var key := Vector2i(int(floor(wx)) >> 3, int(floor(wy)) >> 3)
	if _probe_cache.has(key):
		return bool(_probe_cache[key])
	var hits: int = 0
	const R: float = 64.0
	if float(core.water_depth_at(wx + R, wy + R)) > 0.0:
		hits += 1
	if float(core.water_depth_at(wx + R, wy - R)) > 0.0:
		hits += 1
	if float(core.water_depth_at(wx - R, wy + R)) > 0.0:
		hits += 1
	if float(core.water_depth_at(wx - R, wy - R)) > 0.0:
		hits += 1
	var lake: bool = hits < 2
	_probe_cache[key] = lake
	return lake


# ---------------------------------------------------------------------------------------
# Fill helpers
# ---------------------------------------------------------------------------------------

func _fill_rect_coarse(rx0: int, ry0: int, rx1: int, ry1: int) -> void:
	# Classify coarse world cells that can project into the view rect [rx0,rx1) × [ry0,ry1).
	var s: int = step
	var wx0: int = origin.x + rx0
	var wx1: int = origin.x + rx1
	var wy0: int = origin.y + ry0
	var wy1: int = origin.y + ry1 + int(ceil(WATER_MAX_Z)) + s
	var cx0: int = floori(float(wx0) / float(s))
	var cx1: int = floori(float(wx1 - 1) / float(s))
	var cy0: int = floori(float(wy0) / float(s))
	var cy1: int = floori(float(wy1) / float(s))
	for cy in range(cy0, cy1 + 1):
		for cx in range(cx0, cx1 + 1):
			var pk: int = _cell(cx, cy)
			if pk == 0:
				continue
			_project_cell(cx, cy, pk, rx0, ry0, rx1, ry1, cx0, cx1, cy0, cy1)


func _project_cell(cx: int, cy: int, pk: int, rx0: int, ry0: int, rx1: int, ry1: int, cx0: int, cx1: int, cy0: int, cy1: int) -> void:
	var s: int = step
	var row_off: int = ((pk >> 52) & 127) - 32
	var bx0: int = cx * s - origin.x
	var by0: int = cy * s + row_off - origin.y
	var px0: int = maxi(bx0, maxi(rx0, 0))
	var px1: int = mini(bx0 + s, mini(rx1, view_w))
	var py0: int = maxi(by0, maxi(ry0, 0))
	var py1: int = mini(by0 + s, mini(ry1, view_h))
	if px0 >= px1 or py0 >= py1:
		return
	# Shoreline refinement: cells next to a water/land transition (and not on the region
	# border) are classified per pixel so the wobbly water edge stays crisp.
	var half_samples: bool = _info_fn != "" or provider == "depth"
	if half_samples and cx > cx0 and cx < cx1 and cy > cy0 and cy < cy1:
		var w_here: bool = (pk & 1) != 0
		var w_n: bool = (_cell(cx + 1, cy) & 1) != 0
		var w_s: bool = (_cell(cx - 1, cy) & 1) != 0
		var w_e: bool = (_cell(cx, cy + 1) & 1) != 0
		var w_w: bool = (_cell(cx, cy - 1) & 1) != 0
		if w_here != w_n or w_here != w_s or w_here != w_e or w_here != w_w:
			_refine_cell(cx, cy, pk, row_off, px0, py0, px1, py1)
			return
	var wx_c: float = float(cx * s) + float(s) * 0.5
	var wy_c: float = float(cy * s) + float(s) * 0.5
	_write_block(px0, py0, px1, py1, pk, wx_c, wy_c)


func _refine_cell(cx: int, cy: int, pk: int, row_off: int, px0: int, py0: int, px1: int, py1: int) -> void:
	# Per world pixel inside the coarse cell (projection row uses the cell's z).
	var s: int = step
	var base_x: int = cx * s
	var base_y: int = cy * s + row_off
	for iy in range(s):
		var wy: float = float(cy * s + iy) + 0.5
		var row: int = base_y + iy - origin.y
		if row < py0 or row >= py1:
			continue
		for ix in range(s):
			var wx: float = float(base_x + ix) + 0.5
			var sx: int = base_x + ix - origin.x
			if sx < px0 or sx >= px1:
				continue
			var info: Dictionary = _info_direct(wx, wy)
			if info.is_empty():
				continue
			var idx: int = row * view_w + sx
			meta[idx] = _meta_word(info)
			flow[idx] = _flow_word(info, wx, wy, _depth_of(info))


func _write_block(px0: int, py0: int, px1: int, py1: int, pk: int, wx: float, wy: float) -> void:
	# Build the meta/flow pixel words once for the coarse cell, then fill its block.
	var depth: float = float((pk >> 4) & 255) / 255.0
	var style: int = (pk >> 1) & 7
	var speed_b: int = (pk >> 44) & 255
	var meta_w: int = 0 | (((pk >> 4) & 255) << 8) | (((pk >> 20) & 255) << 16) | (((pk >> 12) & 255) << 24)
	var flow_w: int = _flow_word_packed(style, depth, speed_b, (pk >> 28) & 255, (pk >> 36) & 255, wx, wy)
	var vw: int = view_w
	for yy in range(py0, py1):
		var base: int = yy * vw
		for xx in range(px0, px1):
			var idx: int = base + xx
			meta[idx] = meta_w
			flow[idx] = flow_w


func _meta_word(info: Dictionary) -> int:
	var depth_b: int = clampi(roundi(clampf(float(info.get("depth", 0.0)), 0.0, 1.0) * 255.0), 1, 255)
	var estuary_b: int = clampi(roundi(clampf(float(info.get("estuary", 0.0)), 0.0, 1.0) * 230.0), 0, 230)
	var fade_b: int = clampi(roundi(clampf(float(info.get("fade", 1.0)), 0.0, 1.0) * 255.0), 0, 255)
	return (depth_b << 8) | (estuary_b << 16) | (fade_b << 24)


func _depth_of(info: Dictionary) -> float:
	return clampf(float(info.get("depth", 0.0)), 0.0, 1.0)


func _flow_word(info: Dictionary, wx: float, wy: float, depth: float) -> int:
	var style: int = clampi(int(info.get("style", 0)), 0, 5)
	var speed: float = clampf(float(info.get("speed", 0.0)), 0.0, 1.0)
	var xb: int = clampi(roundi((0.5 + 0.5 * clampf(float(info.get("fx", 0.0)), -1.0, 1.0)) * 255.0), 0, 255)
	var yb: int = clampi(roundi((0.5 + 0.5 * clampf(float(info.get("fy", 0.0)), -1.0, 1.0)) * 255.0), 0, 255)
	var sb: int = clampi(roundi(speed * 255.0), 0, 255)
	return _flow_word_packed(style, depth, sb, xb, yb, wx, wy)


func _flow_word_packed(style: int, depth: float, speed_b: int, xb: int, yb: int, wx: float, wy: float) -> int:
	var r: int = 128
	var g: int = 128
	var b: int = 0
	match style:
		STYLE_RIVER:
			r = xb
			g = yb
			b = speed_b
		STYLE_SWAMP:
			var dw: Vector3 = _swamp_duckweed(wx, wy, depth)
			r = clampi(roundi(dw.x * 255.0), 0, 255)
			g = clampi(roundi(dw.y * 255.0), 0, 255)
			b = clampi(roundi(dw.z * 255.0), 0, 255)
		STYLE_BEACH:
			if speed_b > 5:
				r = xb
				g = yb
				b = speed_b
			else:
				b = clampi(roundi(_beach_exposure(wx, wy, depth) * 255.0), 0, 255)
		_:
			if speed_b > 5:
				r = xb
				g = yb
				b = speed_b
			elif style == STYLE_POND or style == STYLE_CENOTE or style == STYLE_OCEAN:
				r = 128
				g = 128
				b = 0
			else:
				b = 0
	return r | (g << 8) | (b << 16) | ((style * 51) << 24)


# --- World-anchored noise ports (GDScript substitutes for Bevy's hash01 noise) --------

static func _hash01(seed_v: int, x: int, y: int) -> float:
	var h: int = (seed_v * 374761393) ^ (x * 668265263) ^ (y * 2147483647)
	h = (h ^ (h >> 13)) * 1274126177
	h = h ^ (h >> 16)
	return float(h & 0x00FFFFFF) / 16777216.0


static func _value_noise(seed_v: int, x: float, y: float) -> float:
	var ix: int = int(floor(x))
	var iy: int = int(floor(y))
	var fx: float = x - float(ix)
	var fy: float = y - float(iy)
	var ux: float = fx * fx * (3.0 - 2.0 * fx)
	var uy: float = fy * fy * (3.0 - 2.0 * fy)
	var a: float = _hash01(seed_v, ix, iy)
	var b: float = _hash01(seed_v, ix + 1, iy)
	var c: float = _hash01(seed_v, ix, iy + 1)
	var d: float = _hash01(seed_v, ix + 1, iy + 1)
	var l1: float = a + (b - a) * ux
	var l2: float = c + (d - c) * ux
	return l1 + (l2 - l1) * uy


## Swamp duckweed / algae surface map: (density, highlight, algae). Port of Bevy
## `swamp_duckweed` with this file's value noise and seed = world_seed ^ 0xBED5_0001.
func _swamp_duckweed(x: float, y: float, depth: float) -> Vector3:
	if depth >= 0.36:
		return Vector3.ZERO
	var sd: int = (world_seed ^ 0xBED50001) & 0x3FFFFFFF
	var n_big: float = _value_noise(sd ^ 0x51, x * 0.046 + 3.1, y * 0.070 + 7.4)
	var n_med: float = _value_noise(sd ^ 0x52, x * 0.115 + 11.7, y * 0.150 + 2.9)
	var n_fine: float = _value_noise(sd ^ 0x53, x * 0.300 + 1.3, y * 0.360 + 5.2)
	var shallow_bias: float = clampf(1.0 - depth / 0.36, 0.0, 1.0)
	var v: float = n_big * 0.52 + n_med * 0.26 + n_fine * 0.12 + shallow_bias * 0.34 - 0.70
	var dens: float = 0.0
	if v > 0.0:
		var d: float = clampf(v / 0.34, 0.0, 1.0)
		var pit: float = _hash01(sd ^ 0x54, int(x) * 5 + 3, int(y) * 3 + 7)
		dens = 0.0 if (d < 0.75 and pit < 0.055) else d
	var g: float = clampf(0.42 + (n_fine - 0.5) * 0.50, 0.0, 1.0)
	var streak: float = _value_noise(sd ^ 0x55, x * 0.026 + 5.0, y * 0.130 + 9.0) * 0.58 \
		+ _value_noise(sd ^ 0x56, x * 0.070 + 2.0, y * 0.240 + 4.0) * 0.42
	var alg: float = clampf((maxf(streak - 0.56, 0.0)) / 0.24, 0.0, 1.0) if depth < 0.20 else 0.0
	return Vector3(dens, g, alg)


func _beach_exposure(x: float, y: float, depth: float) -> float:
	var sd: int = (world_seed ^ 0xBED50001) & 0x3FFFFFFF
	var n: float = _value_noise(sd ^ 0x71, x * 0.018 + 4.3, y * 0.018 + 1.7)
	return clampf(0.18 + 0.55 * n + 0.30 * (1.0 - depth), 0.0, 1.0)


# ---------------------------------------------------------------------------------------
# Beach swash (nearest ocean/beach water distance + direction, bounded BFS)
# ---------------------------------------------------------------------------------------

func _swash_rect(rx0: int, ry0: int, rx1: int, ry1: int, is_full: bool) -> void:
	var vw: int = view_w
	var vh: int = view_h
	rx0 = maxi(rx0, 0)
	ry0 = maxi(ry0, 0)
	rx1 = mini(rx1, vw)
	ry1 = mini(ry1, vh)
	if rx1 <= rx0 or ry1 <= ry0:
		return
	# Reset solid swash marks in the output rect (water pixels are untouched).
	for y in range(ry0, ry1):
		var base: int = y * vw
		for x in range(rx0, rx1):
			var idx: int = base + x
			var m: int = meta[idx]
			if (m & 255) != 0:
				meta[idx] = 255
				flow[idx] = FLOW_NEUTRAL_WORD
				if not is_full:
					wetness[idx] = 0.0
	# BFS window = output rect + SWASH_REACH px, clipped to the view.
	var wx0: int = maxi(rx0 - SWASH_REACH, 0)
	var wy0: int = maxi(ry0 - SWASH_REACH, 0)
	var wx1: int = mini(rx1 + SWASH_REACH, vw)
	var wy1: int = mini(ry1 + SWASH_REACH, vh)
	var ww: int = wx1 - wx0
	var wh: int = wy1 - wy0
	if ww <= 0 or wh <= 0:
		return
	var wn: int = ww * wh
	# Quick bail-out: the window must contain both ocean/beach water and solid cells.
	var has_src: bool = false
	var has_solid: bool = false
	for wy in range(wh):
		var vbase: int = (wy0 + wy) * vw + wx0
		for wx in range(ww):
			var idx2: int = vbase + wx
			if (meta[idx2] & 255) != 0:
				has_solid = true
			else:
				var st: int = ((flow[idx2] >> 24) & 255)
				if st <= 76:
					has_src = true
		if has_src and has_solid:
			break
	if not (has_src and has_solid):
		return
	var dist_sq := PackedInt32Array()
	dist_sq.resize(wn)
	dist_sq.fill(0x7FFFFFFF)
	var src_x := PackedInt32Array()
	src_x.resize(wn)
	var src_y := PackedInt32Array()
	src_y.resize(wn)
	var src_style := PackedByteArray()
	src_style.resize(wn)
	var queue := PackedInt32Array()
	queue.resize(wn)
	var qh: int = 0
	var qt: int = 0
	# Multi-source BFS seeds: every ocean/beach water pixel in the window.
	for wy in range(wh):
		var vbase2: int = (wy0 + wy) * vw + wx0
		for wx in range(ww):
			var idx3: int = vbase2 + wx
			if (meta[idx3] & 255) == 0:
				var st2: int = (flow[idx3] >> 24) & 255
				if st2 <= 76:
					var li: int = wy * ww + wx
					dist_sq[li] = 0
					src_x[li] = wx0 + wx
					src_y[li] = wy0 + wy
					src_style[li] = 0 if st2 < 26 else 1
					if qt < wn:
						queue[qt] = li
						qt += 1
	const DIR8X := [1, 1, 0, -1, -1, -1, 0, 1]
	const DIR8Y := [0, 1, 1, 1, 0, -1, -1, -1]
	const MAXD2: int = SWASH_REACH * SWASH_REACH
	while qh < qt:
		var li2: int = queue[qh]
		qh += 1
		var lx: int = li2 % ww
		var ly: int = li2 / ww
		var sx: int = src_x[li2]
		var sy: int = src_y[li2]
		var sst: int = src_style[li2]
		var d0: int = dist_sq[li2]
		for k in range(8):
			var nx: int = lx + DIR8X[k]
			var ny: int = ly + DIR8Y[k]
			if nx < 0 or ny < 0 or nx >= ww or ny >= wh:
				continue
			var ni: int = ny * ww + nx
			if (meta[(wy0 + ny) * vw + (wx0 + nx)] & 255) == 0:
				continue
			var rx: int = (wx0 + nx) - sx
			var ry: int = (wy0 + ny) - sy
			var nd2: int = rx * rx + ry * ry
			if nd2 >= dist_sq[ni] or nd2 > MAXD2:
				continue
			dist_sq[ni] = nd2
			src_x[ni] = sx
			src_y[ni] = sy
			src_style[ni] = sst
			if qt < wn:
				queue[qt] = ni
				qt += 1
			else:
				# Queue overflow safety: grow and continue.
				queue.resize(qt + 64)
				queue[qt] = ni
				qt += 1
	# Write marks for solid cells in the output rect.
	for y in range(ry0, ry1):
		var vbase3: int = y * vw
		var ly2: int = y - wy0
		for x in range(rx0, rx1):
			var idx4: int = vbase3 + x
			if (meta[idx4] & 255) == 0:
				continue
			var li3: int = ly2 * ww + (x - wx0)
			var d2: int = dist_sq[li3]
			if d2 == 0x7FFFFFFF:
				continue
			var d_euclid: int = int(round(sqrt(float(d2))))
			if d_euclid > SWASH_MAX_DIST:
				continue
			var to_x: float = float(src_x[li3] - x)
			var to_y: float = float(src_y[li3] - y)
			var inv: float = 1.0 / maxf(sqrt(to_x * to_x + to_y * to_y), 1.0)
			var ux: float = to_x * inv
			var uy: float = to_y * inv
			var d_idx: int = _dir_index(int(signf(to_x)), int(signf(to_y)))
			var mg: int = int(round(float(d_idx) / 7.0 * 255.0))
			# meta: R=255, G=dir code, B=distance px, A=255 swash flag.
			meta[idx4] = 255 | (mg << 8) | (d_euclid << 16) | (255 << 24)
			var fr: int = clampi(int(round((0.5 + 0.5 * ux) * 255.0)), 0, 255)
			var fg: int = clampi(int(round((0.5 + 0.5 * uy) * 255.0)), 0, 255)
			# Keep any existing wetness byte in flow.a (0 for fresh strips).
			var old_a: int = (flow[idx4] >> 24) & 255
			flow[idx4] = fr | (fg << 8) | (old_a << 24)
			_swash.append(idx4)


static func _dir_index(dx: int, dy: int) -> int:
	match [dx, dy]:
		[1, 0]:
			return 0
		[1, 1]:
			return 1
		[0, 1]:
			return 2
		[-1, 1]:
			return 3
		[-1, 0]:
			return 4
		[-1, -1]:
			return 5
		[0, -1]:
			return 6
		[1, -1]:
			return 7
	return 0


# ---------------------------------------------------------------------------------------
# Live beach-sand wetness (round-robin CPU update over the swash pixel list)
# ---------------------------------------------------------------------------------------

static func shore_lap(wx: float, wy: float, t: float) -> Vector2:
	var phase: float = t * 1.15 + 1.9 * sin(wx * 0.028 + wy * 0.021 + 1.7) + 0.9 * sin(wx * 0.061 - wy * 0.037 + 0.4)
	var lap: float = 0.5 + 0.5 * sin(phase)
	var t2: float = clampf((lap - 0.30) / (0.78 - 0.30), 0.0, 1.0)
	var rise: float = t2 * t2 * (3.0 - 2.0 * t2)
	var lobe: float = clampf(0.55 + 0.28 * sin(wx * 0.025 + wy * 0.018 + 1.3) + 0.17 * sin(wx * 0.055 - wy * 0.030 - 0.6), 0.25, 1.0)
	return Vector2(rise, lobe)


## Advance the sand wetness field. `elapsed` is the water clock, `wade` is `Vector3(view_x,
## view_y, depth)` while the explorer wades in shallow water else null. Returns true when a
## packed flow.a byte changed (flow texture must be re-uploaded).
func update_wetness(dt: float, elapsed: float, wade: Variant) -> bool:
	if not wetness_enabled:
		return false
	var changed: bool = false
	var vw: int = view_w
	var vh: int = view_h
	var count: int = _swash.size()
	if count > 0:
		var budget: int = mini(maxi(wetness_budget, 64), count)
		var scale: float = float(count) / float(budget)
		var dt_eff: float = dt * scale
		var n: int = mini(budget, count)
		var ox: int = origin.x
		var oy: int = origin.y
		for k in range(n):
			var si: int = _wet_cursor
			_wet_cursor += 1
			if _wet_cursor >= count:
				_wet_cursor = 0
			var idx: int = _swash[si]
			var m: int = meta[idx]
			if (m & 255) == 0 or ((m >> 24) & 255) < 128:
				# No longer swash sand (should not happen; be safe).
				continue
			var w: float = wetness[idx]
			var dist_up: int = (m >> 16) & 255
			var vx: int = idx % vw
			var vy: int = idx / vw
			if w > 0.0:
				var depth_t: float = clampf(float(dist_up) / 19.0, 0.0, 1.0)
				var chop: float = 0.82 + 0.36 * _value_noise(0x0BEAC401, float(vx) * 0.045, 7.7 + float(vy) * 0.006)
				var dry_secs: float = 6.0 * (0.55 + 0.45 * (1.0 - depth_t)) * chop
				w = maxf(w - dt_eff / maxf(dry_secs, 0.2), 0.0)
			if dist_up > 0 and dist_up <= 19:
				var lap: Vector2 = shore_lap(float(ox + vx) + 0.5, float(oy + vy) + 0.5, elapsed)
				var rise: float = lap.x
				if rise > 0.28:
					var rm: float = 2.0 + 8.5 * lap.y
					var reach: float = 1.0 + (rm - 1.0) * rise
					if float(dist_up) <= reach:
						w = 1.0
			wetness[idx] = w
			var pb: int = clampi(int(round(clampf(w, 0.0, 1.0) * 255.0)), 0, 255)
			var old_f: int = flow[idx]
			if ((old_f >> 24) & 255) != pb:
				flow[idx] = (old_f & 0x00FFFFFF) | (pb << 24)
				changed = true
	if wade != null and wade is Vector3:
		var wv: Vector3 = wade
		var fresh: float = clampf(0.92 - 0.20 * clampf(wv.z, 0.0, 0.36), 0.72, 0.92)
		var cx: int = int(round(wv.x))
		var cy: int = int(round(wv.y))
		for dy in range(-5, 6):
			var yy: int = cy + dy
			if yy < 0 or yy >= vh:
				continue
			for dx in range(-5, 6):
				var xx: int = cx + dx
				if xx < 0 or xx >= vw:
					continue
				var idx2: int = yy * vw + xx
				var m2: int = meta[idx2]
				if (m2 & 255) == 0 or ((m2 >> 24) & 255) < 128:
					continue
				var fx: float = float(xx) + 0.5 - wv.x
				var fy: float = (float(yy) + 0.5 - wv.y) * 1.55
				var d: float = sqrt(fx * fx + fy * fy)
				if d > 5.0:
					continue
				var fall: float = 1.0 - (d / 5.0) * 0.35
				wetness[idx2] = maxf(wetness[idx2], fresh * fall)
	return changed


# ---------------------------------------------------------------------------------------
# Scene buffer (terrain tiles)
# ---------------------------------------------------------------------------------------

func _tile_image(key: Vector2i) -> Image:
	if _tile_images.has(key):
		return _tile_images[key]
	var img: Image = null
	var tv: Variant = host.get("tile_visuals") if host != null and host.get("tile_visuals") != null else null
	if tv != null:
		var tiles: Variant = tv.get("tiles")
		if tiles is Dictionary and tiles.has(key):
			var tex: Variant = tiles[key]
			if tex is Texture2D:
				img = tex.get_image()
				if img != null:
					if img.get_format() != Image.FORMAT_RGBA8:
						img.convert(Image.FORMAT_RGBA8)
	if img == null:
		return null
	if _tile_images.size() > 64:
		_tile_images.clear()
	_tile_images[key] = img
	return img


## Blit available terrain tiles into `scene_img` clipped to the view rect; remember
## missing tiles so they are filled in as soon as the streamer loads them.
func _blit_tiles_rect(rx0: int, ry0: int, rx1: int, ry1: int, shift_marks: bool) -> void:
	if scene_img == null:
		return
	if rx1 <= rx0 or ry1 <= ry0:
		return
	var wx0: int = origin.x + rx0
	var wx1: int = origin.x + rx1
	var wy0: int = origin.y + ry0
	var wy1: int = origin.y + ry1
	var tx0: int = floori(float(wx0) / 256.0)
	var tx1: int = floori(float(wx1 - 1) / 256.0)
	var ty0: int = floori(float(wy0) / 256.0)
	var ty1: int = floori(float(wy1 - 1) / 256.0)
	for ty in range(ty0, ty1 + 1):
		for tx in range(tx0, tx1 + 1):
			var tile_x: int = tx * 256
			var tile_y: int = ty * 256
			var ix0: int = maxi(wx0, tile_x)
			var iy0: int = maxi(wy0, tile_y)
			var ix1: int = mini(wx1, tile_x + 256)
			var iy1: int = mini(wy1, tile_y + 256)
			if ix1 <= ix0 or iy1 <= iy0:
				continue
			var dst := Vector2i(ix0 - origin.x, iy0 - origin.y)
			var size := Vector2i(ix1 - ix0, iy1 - iy0)
			var img: Image = _tile_image(Vector2i(tx, ty))
			if img == null:
				var key := Vector2i(tx, ty)
				if _scene_missing.has(key):
					var old: Rect2i = _scene_missing[key]
					_scene_missing[key] = old.merge(Rect2i(dst, size))
				else:
					_scene_missing[key] = Rect2i(dst, size)
				continue
			scene_img.blit_rect(img, Rect2i(ix0 - tile_x, iy0 - tile_y, size.x, size.y), dst)


func _refresh_missing_tiles() -> bool:
	if _scene_missing.is_empty() or scene_img == null:
		return false
	var done: Array = []
	var changed: bool = false
	for key in _scene_missing:
		var img: Image = _tile_image(key)
		if img == null:
			continue
		var r: Rect2i = _scene_missing[key]
		var tile_x: int = key.x * 256
		var tile_y: int = key.y * 256
		var src_x0: int = clampi(origin.x + r.position.x - tile_x, 0, 255)
		var src_y0: int = clampi(origin.y + r.position.y - tile_y, 0, 255)
		var w: int = mini(r.size.x, 256 - src_x0)
		var h: int = mini(r.size.y, 256 - src_y0)
		if w > 0 and h > 0:
			scene_img.blit_rect(img, Rect2i(src_x0, src_y0, w, h), r.position)
			changed = true
		done.append(key)
	for key in done:
		_scene_missing.erase(key)
	return changed


## Normalized water depth at a view pixel (0 on solid land); mirrors the Bevy update loop's
## `view_meta` lookup for the explorer's feet (wading depth / wake trail / wet footprint).
func wade_depth_at_view(vx: float, vy: float) -> float:
	if view_w <= 0 or view_h <= 0:
		return 0.0
	var x: int = clampi(int(round(vx)), 0, view_w - 1)
	var y: int = clampi(int(round(vy)), 0, view_h - 1)
	var m: int = meta[y * view_w + x]
	if (m & 255) != 0:
		return 0.0
	return float((m >> 8) & 255) / 255.0


# ---------------------------------------------------------------------------------------
# Counts / cache maintenance
# ---------------------------------------------------------------------------------------

func _count_rect_water(r: Rect2i) -> int:
	var x0: int = maxi(r.position.x, 0)
	var y0: int = maxi(r.position.y, 0)
	var x1: int = mini(r.position.x + r.size.x, view_w)
	var y1: int = mini(r.position.y + r.size.y, view_h)
	var n: int = 0
	for y in range(y0, y1):
		var base: int = y * view_w
		for x in range(x0, x1):
			if (meta[base + x] & 255) == 0:
				n += 1
	return n


func _recount_view() -> void:
	var wet_n: int = 0
	var sw: int = 0
	var n: int = view_w * view_h
	for i in range(n):
		if (meta[i] & 255) == 0:
			wet_n += 1
		elif ((meta[i] >> 24) & 255) >= 128:
			sw += 1
	water_count = wet_n
	swash_count = sw
	has_water = wet_n > 0 or sw > 0


func _prune_cache() -> void:
	# Keep cells near the view; drop the rest.
	var s: int = step
	var cx0: int = floori(float(origin.x) / float(s)) - 40
	var cx1: int = floori(float(origin.x + view_w) / float(s)) + 40
	var cy0: int = floori(float(origin.y) / float(s)) - 40
	var cy1: int = floori(float(origin.y + view_h) / float(s)) + 40
	var keep: Dictionary = {}
	for key in _cells:
		if key.x >= cx0 and key.x <= cx1 and key.y >= cy0 and key.y <= cy1:
			keep[key] = _cells[key]
	_cells = keep
	_last_key = Vector2i(0x7FFFFFF, 0x7FFFFFF)
	_last_value = 0


# ---------------------------------------------------------------------------------------
# Provider "fill" (bulk core.water_fill) adapters — optional fast path
# ---------------------------------------------------------------------------------------

func _fill_full_from_core() -> bool:
	# Expected contract: core.water_fill(x, y, w, h) -> {"meta": PackedByteArray(w*h*4),
	# "flow": PackedByteArray(w*h*4)} in world_water channel layout for the world-screen
	# rect at (x, y).
	if core == null or not core.has_method("water_fill"):
		return false
	var res: Variant = core.water_fill(origin.x, origin.y, view_w, view_h)
	if not (res is Dictionary):
		return false
	var d: Dictionary = res
	if not (d.has("meta") and d.has("flow")):
		return false
	var mb: Variant = d["meta"]
	var fb: Variant = d["flow"]
	if not (mb is PackedByteArray and fb is PackedByteArray):
		return false
	if mb.size() != view_w * view_h * 4 or fb.size() != view_w * view_h * 4:
		return false
	meta = mb.to_int32_array()
	flow = fb.to_int32_array()
	return true


func _fill_strip_from_core(x0: int, y0: int, x1: int, y1: int) -> bool:
	if core == null or not core.has_method("water_fill"):
		return false
	var sw: int = x1 - x0
	var sh: int = y1 - y0
	var res: Variant = core.water_fill(origin.x + x0, origin.y + y0, sw, sh)
	if not (res is Dictionary):
		return false
	var d: Dictionary = res
	if not (d.has("meta") and d.has("flow")):
		return false
	var mb: Variant = d["meta"]
	var fb: Variant = d["flow"]
	if not (mb is PackedByteArray and fb is PackedByteArray):
		return false
	if mb.size() != sw * sh * 4 or fb.size() != sw * sh * 4:
		return false
	var sm: PackedInt32Array = mb.to_int32_array()
	var sf: PackedInt32Array = fb.to_int32_array()
	var vw: int = view_w
	for yy in range(sh):
		var dst_row: int = (y0 + yy) * vw + x0
		var src_row: int = yy * sw
		for xx in range(sw):
			meta[dst_row + xx] = sm[src_row + xx]
			flow[dst_row + xx] = sf[src_row + xx]
	return true
