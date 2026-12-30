extends Node2D
class_name WorldVisuals
## Prop + player surface FX for the Godot main world (port of the Bevy smooth-terrain
## `foliage_sway` / `sprite_shadow` / `sprite_reflection` / `player_occlusion` passes in
## `src/smooth_terrain/shader_fx.rs`, `rock_shade.rs` and `occlusion.rs`).
##
## Public API kept for `world.gd`:
##   set_props(key, items)   items: {key: sort_depth, tex: atlas Texture2D, src: atlas Rect2,
##                                  dst: screen-space Rect2}
##   remove_props(key), clear(), prop_count(), player, player_atlas
## The manifest entry for a prop is recovered by reverse-looking-up `(tex, src)` in
## `assets/world/manifest.json` (`world_prop_fx.gd`), so `world.gd` needs no changes.
##
## Rendering model
##   * Every prop becomes a `Sprite2D` quad with its own cloned `ShaderMaterial`
##     (`world_foliage_sway.gdshader`): wind sway, rim light, glowcap HDR emissive,
##     glowcap point-light bounce, tree front-crown layer, baked rock shading. Quads are
##     padded (10 px x / 4 px top for swaying kinds, 2 px / 2 px for rigid ones) exactly
##     like Bevy's `spawn_prop_fx`, and sit at `(base_x - qw/2, base_y - foot_offset)`.
##   * Draw order = Bevy's sort keys, implemented with plain child order (all visual
##     children share z_index 0; Godot draws CanvasItem children in tree order):
##     prop `sort_depth`, front crown `sort_depth + 0.08`, player `screen_feet.y + 0.5`
##     (−0.2 while wading, like the old `_draw` path). `_apply_child_order()` keeps the
##     children sorted; only the player node moves between frames.
##   * Shadow mask: a 480x270 view-space `SubViewport` (transparent clear, Rgba8 LDR,
##     nearest) renders every prop + the player silhouette with
##     `world_sprite_shadow.gdshader` (R = cast, G = contact) through a root carrying the
##     same camera transform. `shadow_mask_texture()` is consumed by world-light's
##     `world_shadow_composite`. Rocks use their baked cast mask (`shadow_mode` 2/3).
##   * Reflection target: a 480x270 LDR `SubViewport` renders mirrored prop/player quads
##     with `world_sprite_reflection.gdshader` (`reflection_texture()`; sampled by the
##     world water overlay as its planar reflection target).
##   * Player occlusion: the player draw item carries `world_player_occlusion.gdshader`
##     when a relief elevation view is available (from world-light's
##     `relief_texture()` / `relief_view_rect()`), hiding pixels behind terrain.
##   * `u_view_cam` = (snapped.x, snapped.y, smoothed_zoom, 0) is pushed to every material
##     that reads `world_position` each frame (the shaders convert view px → world px).
##
## Shared state: `light_layer` (set by world-light via `bind_light_layer(light)` or by
## assigning `light_layer` / `light`) supplies `fx` (TerrainFxConfig), `sky_state()`,
## `elapsed()`, `relief_texture()`, `relief_view_rect()`. Without it this node runs a
## local TerrainFxConfig default + noon sky + local clock so it also works standalone.
## Hotkeys are owned by world-light; use the setter methods here to drive the local state.

const PropFx := preload("res://scripts/world_prop_fx.gd")

const VIEW_W: int = 480
const VIEW_H: int = 270
const VIEW_CENTER := Vector2(240.0, 135.0)
const FOLIAGE_SHADER_PATH := "res://shaders/world_foliage_sway.gdshader"
const SHADOW_SHADER_PATH := "res://shaders/world_sprite_shadow.gdshader"
const REFLECTION_SHADER_PATH := "res://shaders/world_sprite_reflection.gdshader"
const OCCLUSION_SHADER_PATH := "res://shaders/world_player_occlusion.gdshader"

const FRONT_CROWN_AMP: float = 0.62
const FRONT_LAYER_SORT_EPS: float = 0.08
const REFL_SCALE_Y: float = 0.78
const TERRAIN_OCCLUSION_BIAS_PX: float = 1.0
const PLAYER_Z_BIAS: float = 0.5
const SUBMERGED_SORT_BIAS: float = 0.2
const PLAYER_PUSH_RADIUS: float = 22.0
const PLAYER_PUSH_STRENGTH: float = 6.5
const BOUNCE_RADIUS: float = 92.0
const BOUNCE_ATTEN_RADIUS: float = 88.0

# ============================================================================
# Public state (kept / shared with the other world layers)
# ============================================================================

var props_by_tile: Dictionary = {}   # Vector2i -> Array of enriched prop item dicts
var player = null                    # WorldPlayer (drawn here so it interleaves with props)
var player_atlas: Texture2D = null
var light_layer = null               # WorldLightLayer (world_light_layer.gd)
var light = null                     # alias of light_layer (world-light sets both)
var shadow_mask_dims: Vector2i = Vector2i(VIEW_W, VIEW_H)
var reflection_dims: Vector2i = Vector2i(VIEW_W, VIEW_H)
var shadow_mask_enabled: bool = true
var reflection_enabled: bool = true
var occlusion_enabled: bool = true

# ============================================================================
# Internal state
# ============================================================================

class PlayerDraw extends Node2D:
	## CanvasItem that draws the player body + submerged slice (in Bevy sort order).
	var visuals = null

	func _draw() -> void:
		if visuals != null:
			visuals._draw_player_item(self)


var _init_done: bool = false
var _fx = null
var _cfg: Dictionary = {}
var _time_of_day: float = 0.5
var _weather_light: float = 1.0
var _elapsed_local: float = 0.0
var _elapsed_override: float = -1.0
var _relief_tex: Texture2D = null
var _relief_view: Vector4 = Vector4.ZERO

var _foliage_shader: Shader = null
var _shadow_shader: Shader = null
var _reflection_shader: Shader = null
var _occlusion_shader: Shader = null
var _dummy_tex: ImageTexture = null

var _shadow_viewport: SubViewport = null
var _reflection_viewport: SubViewport = null
var _shadow_root: Node2D = null
var _reflection_root: Node2D = null
var _player_draw: PlayerDraw = null
var _player_shadow: Sprite2D = null
var _player_refl: Sprite2D = null
var _player_shadow_mat: ShaderMaterial = null
var _player_refl_mat: ShaderMaterial = null
var _player_occ_mat: ShaderMaterial = null
var _player_occ_bound: bool = false

var _tile_records: Dictionary = {}   # Vector2i -> Array of records
var _records: Array = []             # flat list of prop records
var _sorted: Array = []              # [{key, node, tie}]
var _order_dirty: bool = true
var _children_base: int = 2          # viewports come first; visual nodes after them
var _order_tie: int = 0

var _player_frame: Dictionary = {}
var _player_has_frame: bool = false
var _player_key: float = -1.0e9
var _applied_player_key: float = -2.0e9
var _player_refs_dirty: bool = true
var _seen_player = null
var _seen_atlas = null

var _env: Dictionary = {}
var _stats: Dictionary = {
	"records": 0, "plain": 0, "front_layers": 0, "rocks": 0, "rocks_baked": 0,
	"rock_bake_ms": 0.0, "shadow_nodes": 0, "reflection_nodes": 0,
}

# ============================================================================
# Lifecycle
# ============================================================================

func _ready() -> void:
	_ensure_init()


func _ensure_init() -> void:
	if _init_done:
		return
	_init_done = true
	texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	texture_repeat = CanvasItem.TEXTURE_REPEAT_DISABLED
	# Run after world.gd (parent, priority 0) and after world-light (priority <= 0) so the
	# camera transform, sky state and relief rect read here are this frame's.
	process_priority = 10
	_fx = PropFx.new()
	_fx.load_manifest()
	_cfg = PropFx.default_fx_config()
	_foliage_shader = load(FOLIAGE_SHADER_PATH)
	_shadow_shader = load(SHADOW_SHADER_PATH)
	_reflection_shader = load(REFLECTION_SHADER_PATH)
	_occlusion_shader = load(OCCLUSION_SHADER_PATH)
	var img := Image.create_from_data(1, 1, false, Image.FORMAT_RGBA8, PackedByteArray([0, 0, 0, 0]))
	_dummy_tex = ImageTexture.create_from_image(img)

	# Offscreen targets first (not CanvasItems, never drawn in the main view).
	_shadow_viewport = _make_viewport("ShadowMaskViewport", shadow_mask_dims)
	_shadow_root = Node2D.new()
	_shadow_root.name = "ShadowEmitters"
	_shadow_viewport.add_child(_shadow_root)
	add_child(_shadow_viewport)

	_reflection_viewport = _make_viewport("ReflectionViewport", reflection_dims)
	_reflection_root = Node2D.new()
	_reflection_root.name = "ReflectionEmitters"
	_reflection_viewport.add_child(_reflection_root)
	add_child(_reflection_viewport)
	_children_base = 2

	# Player draw item + its shadow / reflection emitters.
	_player_draw = PlayerDraw.new()
	_player_draw.name = "PlayerDraw"
	_player_draw.visuals = self
	_player_draw.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	add_child(_player_draw)

	_player_shadow_mat = _new_material(_shadow_shader)
	_player_shadow = Sprite2D.new()
	_player_shadow.name = "PlayerShadowEmitter"
	_player_shadow.centered = false
	_player_shadow.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_player_shadow.material = _player_shadow_mat
	_player_shadow.visible = false
	_shadow_root.add_child(_player_shadow)

	_player_refl_mat = _new_material(_reflection_shader)
	_player_refl = Sprite2D.new()
	_player_refl.name = "PlayerReflectionEmitter"
	_player_refl.centered = true
	_player_refl.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_player_refl.material = _player_refl_mat
	_player_refl.visible = false
	_reflection_root.add_child(_player_refl)

	_player_occ_mat = _new_material(_occlusion_shader)
	_player_occ_mat.set_shader_parameter("u_anchor", Vector4(0.0, TERRAIN_OCCLUSION_BIAS_PX, 0.0, 0.0))
	_player_occ_mat.set_shader_parameter("u_ground", Vector4.ZERO)
	_player_occ_mat.set_shader_parameter("u_view_rect", Vector4.ZERO)
	_player_occ_mat.set_shader_parameter("u_view_cam", Vector4(0.0, 0.0, 1.0, 0.0))
	_player_occ_mat.set_shader_parameter("occlusion_tex", _dummy_tex)


func _process(delta: float) -> void:
	if not _init_done:
		_ensure_init()
	_elapsed_local += delta
	_sync_player_refs()
	_read_env()
	_sync_player(delta)
	_rebuild_sorted_if_needed()
	_apply_child_order()
	_sync_props()
	_sync_player_materials()
	_sync_targets()


func _make_viewport(vp_name: String, size: Vector2i) -> SubViewport:
	var vp := SubViewport.new()
	vp.name = vp_name
	vp.size = size
	vp.transparent_bg = true
	vp.disable_3d = true
	vp.handle_input_locally = false
	vp.gui_disable_input = true
	vp.msaa_2d = Viewport.MSAA_DISABLED
	vp.use_hdr_2d = false
	vp.render_target_clear_mode = SubViewport.CLEAR_MODE_ALWAYS
	vp.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	vp.canvas_item_default_texture_filter = Viewport.DEFAULT_CANVAS_ITEM_TEXTURE_FILTER_NEAREST
	vp.canvas_item_default_texture_repeat = Viewport.DEFAULT_CANVAS_ITEM_TEXTURE_REPEAT_DISABLED
	vp.audio_listener_enable_2d = false
	return vp


func _new_material(shader: Shader) -> ShaderMaterial:
	var m := ShaderMaterial.new()
	m.shader = shader
	return m


# ============================================================================
# Public API kept for world.gd
# ============================================================================

func set_props(key: Vector2i, items: Array) -> void:
	_ensure_init()
	if _tile_records.has(key):
		_free_tile(key)
	var enriched: Array = []
	var recs: Array = []
	for it in items:
		if not (it is Dictionary):
			continue
		var rec: Dictionary = _make_record(it)
		if rec.is_empty():
			continue
		recs.append(rec)
		enriched.append(rec["item"])
	props_by_tile[key] = enriched
	_tile_records[key] = recs
	_rebuild_records()
	_order_dirty = true
	queue_redraw()


func remove_props(key: Vector2i) -> void:
	if not _init_done:
		props_by_tile.erase(key)
		return
	if _tile_records.has(key):
		_free_tile(key)
	props_by_tile.erase(key)
	_rebuild_records()
	_order_dirty = true
	queue_redraw()


func clear() -> void:
	if not _init_done:
		props_by_tile.clear()
		return
	for key in _tile_records.keys():
		_free_tile(key)
	_tile_records.clear()
	props_by_tile.clear()
	_records.clear()
	_order_dirty = true
	_rebuild_sorted()
	queue_redraw()


func prop_count() -> int:
	var n: int = 0
	for key in props_by_tile:
		n += (props_by_tile[key] as Array).size()
	return n


# ============================================================================
# Integration with world-light (shared FX config / sky / relief / clock)
# ============================================================================

func bind_light_layer(l) -> void:
	light_layer = l
	light = l


## World-light's shadow composite samples this (R = cast, G = contact; 480x270 view-space).
func shadow_mask_texture() -> Texture2D:
	if not _init_done:
		_ensure_init()
	return _shadow_viewport.get_texture()


## Planar sprite reflection target (480x270, linear colour, alpha = coverage).
func reflection_texture() -> Texture2D:
	if not _init_done:
		_ensure_init()
	return _reflection_viewport.get_texture()


func set_shadow_mask_enabled(on: bool) -> void:
	shadow_mask_enabled = on
	if _shadow_viewport != null:
		_shadow_viewport.render_target_update_mode = SubViewport.UPDATE_ALWAYS if on else SubViewport.UPDATE_DISABLED


func set_reflection_enabled(on: bool) -> void:
	reflection_enabled = on
	if _reflection_viewport != null:
		_reflection_viewport.render_target_update_mode = SubViewport.UPDATE_ALWAYS if on else SubViewport.UPDATE_DISABLED


func set_occlusion_enabled(on: bool) -> void:
	occlusion_enabled = on


## Explicit relief elevation view (used when not bound to a light layer; world-light
## supplies the same data through `relief_texture()` / `relief_view_rect()`).
func set_relief(tex: Texture2D, view_rect: Vector4) -> void:
	_relief_tex = tex
	_relief_view = view_rect


# ---- local FX config setters (when a light layer is bound its `fx` wins) ----

func bind_fx_config_to_light() -> void:
	var fx = _light_fx()
	if fx == null:
		return
	_cfg["sway_mode"] = int(fx.get("sway_mode"))
	_cfg["shadow_mode"] = int(fx.get("shadow_mode"))
	_cfg["bloom_mode"] = int(fx.get("bloom_mode"))
	_cfg["rim_light"] = bool(fx.get("rim_light"))
	_cfg["point_lights"] = bool(fx.get("point_lights"))
	_cfg["all_fx"] = bool(fx.get("all_fx"))
	_cfg["wind_strength"] = float(fx.get("wind_strength"))
	_cfg["weather_wind"] = float(fx.get("weather_wind"))
	_cfg["shadow_softness"] = float(fx.get("shadow_softness"))


func _mirror_to_light(key: String, value) -> void:
	var fx = _light_fx()
	if fx != null:
		fx.set(key, value)


func set_sway_mode(mode: int) -> void:
	_cfg["sway_mode"] = clampi(mode, 0, 2)
	_mirror_to_light("sway_mode", clampi(mode, 0, 2))


func set_shadow_mode(mode: int) -> void:
	_cfg["shadow_mode"] = clampi(mode, 0, 2)
	_mirror_to_light("shadow_mode", clampi(mode, 0, 2))


func set_fx_enabled(on: bool) -> void:
	_cfg["all_fx"] = on
	_mirror_to_light("all_fx", on)


func set_wind(strength: float) -> void:
	_cfg["wind_strength"] = clampf(strength, 0.0, 3.0)
	_mirror_to_light("wind_strength", clampf(strength, 0.0, 3.0))


func set_weather_wind(f: float) -> void:
	_cfg["weather_wind"] = maxf(f, 0.0)
	_mirror_to_light("weather_wind", maxf(f, 0.0))


func set_bloom_mode(mode: int) -> void:
	_cfg["bloom_mode"] = clampi(mode, 0, 2)
	_mirror_to_light("bloom_mode", clampi(mode, 0, 2))


func set_rim_light(on: bool) -> void:
	_cfg["rim_light"] = on
	_mirror_to_light("rim_light", on)


func set_point_lights(on: bool) -> void:
	_cfg["point_lights"] = on
	_mirror_to_light("point_lights", on)


func set_shadow_softness(v: float) -> void:
	_cfg["shadow_softness"] = clampf(v, 0.3, 4.5)
	_mirror_to_light("shadow_softness", _cfg["shadow_softness"])


func set_time_of_day(t: float) -> void:
	_time_of_day = fposmod(t, 1.0)


func set_weather_light(v: float) -> void:
	_weather_light = clampf(v, 0.0, 1.0)


## Override the local shader clock (seconds); pass a negative value to resume auto-advance.
func set_elapsed(seconds: float) -> void:
	_elapsed_override = seconds


## Local FX config mirror (`TerrainFxConfig` fields plus effective values computed on read).
func get_fx_config() -> Dictionary:
	return _cfg.duplicate()


func get_stats() -> Dictionary:
	_stats["records"] = _records.size()
	return _stats.duplicate()


func _light_fx():
	if light_layer == null or not is_instance_valid(light_layer):
		return null
	var fx = light_layer.get("fx")
	if fx == null:
		return null
	return fx


func _has_light() -> bool:
	return light_layer != null and is_instance_valid(light_layer)


# ============================================================================
# Environment (shared sky / config / camera / relief)
# ============================================================================

func _camera_tf() -> Transform2D:
	# world.gd applies the camera transform to `entity_root` (our parent): scale = zoom,
	# origin = VIEW_CENTER - snapped * zoom. Deriving snapped/zoom from it keeps this node
	# in sync without needing the rig.
	var p = get_parent()
	if p is Node2D:
		return (p as Node2D).transform
	return Transform2D.IDENTITY


func _read_env() -> void:
	var cfg: Dictionary = _cfg
	var sway_eff: float = 0.0
	var shadow_eff: float = 0.0
	var bloom_boost: float = 0.0
	var rim_on: float = 0.0
	var point_on: float = 0.0
	var wind: float = 0.0
	var softness: float = float(cfg.get("shadow_softness", 0.75))
	var all_fx: bool = bool(cfg.get("all_fx", true))

	var fx = _light_fx()
	if fx != null:
		all_fx = bool(fx.get("all_fx"))
		if fx.has_method("sway_mode_effective"):
			sway_eff = float(fx.sway_mode_effective())
		else:
			sway_eff = float(fx.get("sway_mode")) if all_fx else 0.0
		if fx.has_method("shadow_mode_effective"):
			shadow_eff = float(fx.shadow_mode_effective())
		else:
			shadow_eff = float(fx.get("shadow_mode")) if all_fx else 0.0
		if fx.has_method("bloom_boost"):
			bloom_boost = float(fx.bloom_boost())
		else:
			var bm: int = int(fx.get("bloom_mode"))
			bloom_boost = (0.0 if bm == 0 else (0.65 if bm == 1 else 1.15)) if all_fx else 0.0
		rim_on = 1.0 if (all_fx and bool(fx.get("rim_light"))) else 0.0
		point_on = 1.0 if (all_fx and bool(fx.get("point_lights"))) else 0.0
		if fx.has_method("effective_wind_strength"):
			wind = clampf(float(fx.effective_wind_strength()), 0.0, 3.0)
		else:
			wind = clampf(float(fx.get("wind_strength")) * float(fx.get("weather_wind")), 0.0, 3.0)
		softness = float(fx.get("shadow_softness"))
	else:
		sway_eff = float(cfg.get("sway_mode", 1)) if all_fx else 0.0
		shadow_eff = float(cfg.get("shadow_mode", 1)) if all_fx else 0.0
		var bm2: int = int(cfg.get("bloom_mode", 1))
		bloom_boost = (0.0 if bm2 == 0 else (0.65 if bm2 == 1 else 1.15)) if all_fx else 0.0
		rim_on = 1.0 if (all_fx and bool(cfg.get("rim_light", true))) else 0.0
		point_on = 1.0 if (all_fx and bool(cfg.get("point_lights", true))) else 0.0
		wind = clampf(float(cfg.get("wind_strength", 1.0)) * float(cfg.get("weather_wind", 1.0)), 0.0, 3.0)

	# Sky / light (SkyState getters when bound, else the local clock + noon default).
	var light_dir: Vector3 = Vector3(0.0, 0.812324, -0.583207)
	var lstr: float = 1.0
	var day: float = 1.0
	var tw: float = 0.0
	var night: float = 0.0
	var sky_obj = null
	if _has_light() and light_layer.has_method("sky_state"):
		sky_obj = light_layer.sky_state()
	if sky_obj != null:
		light_dir = sky_obj.light_dir()
		lstr = float(sky_obj.light_strength())
		day = float(sky_obj.day_factor())
		tw = float(sky_obj.twilight_factor())
		night = float(sky_obj.night_factor())
	else:
		var sk: Dictionary = PropFx.sky_light(_time_of_day, _weather_light)
		light_dir = sk["light_dir"]
		lstr = float(sk["light_strength"])
		day = float(sk["day"])
		tw = float(sk["twilight"])
		night = float(sk["night"])

	# Clock: Bevy steps the shader clock at 10 Hz in Pixel/Off sway modes, continuous in
	# Smooth, and freezes it when all FX are off.
	var raw_t: float = 0.0
	if _has_light() and light_layer.has_method("elapsed"):
		raw_t = float(light_layer.elapsed())
	elif _elapsed_override >= 0.0:
		raw_t = _elapsed_override
	else:
		raw_t = _elapsed_local
	var t: float = raw_t
	if not all_fx:
		t = 0.0
	elif sway_eff < 1.5:
		t = floor(raw_t * 10.0) / 10.0
	var wind_gust: float = 0.65 + 0.35 * sin(t * 0.45)
	var pulse: float = 0.86 + 0.14 * sin(t * 2.8)
	# Mood-tinted shadow colour (rich slate-blue day, mauve-indigo dusk, midnight night).
	var sh_col: Vector3 = Vector3(0.07, 0.11, 0.22) * day + Vector3(0.14, 0.08, 0.18) * tw + Vector3(0.03, 0.05, 0.14) * night

	# Relief elevation view (prop + player occlusion). World-light owns it; it is ready
	# before this node runs (process_priority 10 vs its <= 0).
	var occ_tex: Texture2D = null
	var occ_view: Vector4 = Vector4.ZERO
	if occlusion_enabled:
		if _has_light() and light_layer.has_method("relief_texture"):
			var rt = light_layer.relief_texture()
			if rt != null and rt is Texture2D and light_layer.has_method("relief_view_rect"):
				var rv: Vector4 = light_layer.relief_view_rect()
				if rv.z > 0.0 and rv.w > 0.0:
					occ_tex = rt
					occ_view = rv
		elif _relief_tex != null and _relief_view.z > 0.0 and _relief_view.w > 0.0:
			occ_tex = _relief_tex
			occ_view = _relief_view

	# Camera: world-screen -> view transform is our parent Node2D transform.
	var cam_tf: Transform2D = _camera_tf()
	var zoom: float = cam_tf.get_scale().x
	if absf(zoom) < 0.0001:
		zoom = 1.0
	var snapped: Vector2 = (VIEW_CENTER - cam_tf.origin) / zoom
	var view_cam := Vector4(snapped.x, snapped.y, zoom, 0.0)

	_env = {
		"t": t, "raw_t": raw_t, "wind": wind, "wind_gust": wind_gust, "pulse": pulse,
		"sway_mode": sway_eff, "shadow_mode": shadow_eff, "bloom_boost": bloom_boost,
		"rim_on": rim_on, "point_on": point_on, "all_fx": all_fx,
		"light": Vector4(light_dir.x, light_dir.y, light_dir.z, lstr),
		"lstr": lstr, "day": day, "tw": tw, "night": night, "sh_col": sh_col,
		"softness": softness,
		"occ_tex": occ_tex, "occ_view": occ_view, "occluder_on": 1.0 if occ_tex != null else 0.0,
		"view_cam": view_cam, "snapped": snapped, "zoom": zoom, "cam_tf": cam_tf,
	}


# ============================================================================
# Prop records
# ============================================================================

func _make_record(item: Dictionary) -> Dictionary:
	var tex = item.get("tex")
	var src: Rect2 = item.get("src", Rect2())
	var dst: Rect2 = item.get("dst", Rect2())
	var sort_depth: float = float(item.get("key", 0.0))
	var entry: Dictionary = _fx.entry_for_item(tex, src)
	if entry.is_empty() or tex == null:
		return _make_plain_record(item)
	var kind: int = int(entry.get("kind", 0))
	var kind_name: String = str(entry.get("kind_name", _fx.kind_names[kind] if kind < _fx.kind_names.size() else ""))
	var atlas_file: String = str(entry.get("sprite", ""))
	var w: float = float(entry.get("width", src.size.x))
	var h: float = float(entry.get("height", src.size.y))
	var bo_manifest: float = float(entry.get("base_offset_y", 0.0))
	var base_x: float = dst.position.x + w * 0.5
	var base_y: float = dst.position.y + (h - bo_manifest)
	var variant: int = int(entry.get("variant", 0))
	var is_rock: bool = bool(entry.get("is_rock", kind == PropFx.KIND_ROCK))
	var look: Dictionary = PropFx.prop_look(kind_name, w, h)
	var sway_kind: float = float(look["sway_kind"])
	var amp: float = float(look["sway_amp"])
	var freq: float = float(look["sway_freq"])
	var foot_radius: float = float(look["foot_radius"])
	var emissive: bool = bool(look["emissive"])
	var phase: float = PropFx.prop_phase(base_x, base_y)
	# Raw world row estimate from the sort depth (sort_depth = 2*y - screen_y):
	var base_world_y: float = (sort_depth + base_y) * 0.5
	var base_ground_z: float = sort_depth - base_world_y
	# Deterministic rock burial (effective base offset raises the ground line).
	var bury: float = 0.0
	if is_rock:
		bury = PropFx.rock_bury_rows(base_x, base_world_y, variant, h - bo_manifest)
	var bo_eff: float = bo_manifest + bury
	var foot_offset: float = minf(bo_eff, h * 0.6)
	var pads: Vector2 = PropFx.quad_pads(sway_kind)
	var qw: float = w + pads.x * 2.0
	var qh: float = h + pads.y

	# Visible sprite texture (cropped from the atlas; rocks get the baked shadow band
	# stripped) + rock shading data (computed in GDScript on first use, cached).
	var vis_tex: Texture2D = _fx.sprite_texture(tex, atlas_file, src, entry)
	if vis_tex == null:
		return _make_plain_record(item)
	var rock: Dictionary = {}
	var shadow_src_tex: Texture2D = vis_tex
	if is_rock:
		rock = _fx.rock_shade_for(tex, atlas_file, src, entry)
		if rock["cast_tex"] != null:
			shadow_src_tex = rock["cast_tex"]
		_stats["rocks"] = int(_stats["rocks"]) + 1
		if bool(rock["has_bake"]):
			_stats["rocks_baked"] = int(_stats["rocks_baked"]) + 1
		_stats["rock_bake_ms"] = float(_fx.rock_bake_total_ms)
	var split_y: float = float(entry.get("canopy_split_y", -1))
	var is_tree: bool = bool(entry.get("is_tree", false))
	var has_front: bool = is_tree and split_y >= 0.0 and sway_kind > 0.5 and sway_kind < 1.5
	var shadow_mode: float = float(entry.get("shadow_mode", 3 if (is_rock and bool(entry.get("rock_split_feet", false))) else (2 if is_rock else 1)))

	# --- enriched item (shared with world-light's glow pools; keeps world.gd's fields) ---
	var it: Dictionary = item.duplicate()
	it["kind"] = kind
	it["kind_name"] = kind_name
	it["biome"] = int(entry.get("biome", 0))
	it["variant"] = variant
	it["emissive"] = emissive
	it["is_rock"] = is_rock
	it["shadow_mode"] = int(shadow_mode)
	it["base_x"] = base_x
	it["base_y"] = base_y
	it["entry"] = entry

	# --- geometry ---
	var quad_pos := Vector2(base_x - qw * 0.5, base_y - foot_offset)
	var quad_scale := Vector2(qw / w, qh / h)
	var sq: Vector2 = PropFx.shadow_quad_size(w, h)
	var shadow_pos := Vector2(base_x - sq.x * 0.5, base_y - sq.y * 0.5)
	var shadow_scale := Vector2(sq.x / w, sq.y / h)
	var body_h: float = maxf(h - foot_offset, 1.0)
	var ref_h: float = body_h * REFL_SCALE_Y
	var refl_pos := Vector2(base_x, base_y + ref_h * 0.5)
	var refl_scale := Vector2(qw / w, ref_h / h)

	var rec: Dictionary = {
		"plain": false, "item": it, "entry": entry,
		"tex": vis_tex, "atlas_src_tex": tex, "src": src, "atl_file": atlas_file,
		"w": w, "h": h, "bo_manifest": bo_manifest, "bo_eff": bo_eff, "bury": bury,
		"base_x": base_x, "base_y": base_y, "sort_depth": sort_depth,
		"base_world_y": base_world_y, "base_ground_z": base_ground_z,
		"kind": kind, "kind_name": kind_name, "is_rock": is_rock, "emissive": emissive,
		"sway_kind": sway_kind, "amp": amp, "freq": freq, "foot_radius": foot_radius,
		"phase": phase, "phase_seed": phase * 0.0, "qw": qw, "qh": qh,
		"foot_offset": foot_offset, "quad_pos": quad_pos, "quad_scale": quad_scale,
		"shadow_mode": shadow_mode, "rock": rock,
		"shadow_tex": shadow_src_tex, "shadow_pos": shadow_pos, "shadow_scale": shadow_scale,
		"refl_pos": refl_pos, "refl_scale": refl_scale, "ref_h": ref_h,
		"has_front": has_front, "split_y": split_y if has_front else 0.0,
		"wave_phase": PropFx.front_wave_phase(w, h) if has_front else 0.0,
		"visible": null, "front": null, "mat": null, "front_mat": null,
		"shadow": null, "shadow_mat": null, "refl": null, "refl_mat": null,
		"cache": {}, "front_cache": {}, "shadow_cache": {}, "refl_cache": {},
	}

	# --- visible quad ---
	rec["mat"] = _make_foliage_material(rec, false)
	rec["visible"] = _make_sprite(vis_tex, rec["mat"], false, quad_pos, quad_scale, self, "Prop")
	if has_front:
		rec["front_mat"] = _make_foliage_material(rec, true)
		rec["front"] = _make_sprite(vis_tex, rec["front_mat"], false, quad_pos, quad_scale, self, "PropFrontCrown")
		rec["front"].z_index = 0
		_stats["front_layers"] = int(_stats["front_layers"]) + 1

	# --- shadow emitter ---
	rec["shadow_mat"] = _new_material(_shadow_shader)
	var sm: ShaderMaterial = rec["shadow_mat"]
	sm.set_shader_parameter("sprite_tex", shadow_src_tex)
	sm.set_shader_parameter("u_size_info", Vector4(w, h, sq.x, sq.y))
	sm.set_shader_parameter("u_anchor_info", Vector4(bo_eff, 0.0, 1.0, shadow_mode))
	rec["shadow"] = _make_sprite(shadow_src_tex, sm, false, shadow_pos, shadow_scale, _shadow_root, "Shadow")
	_stats["shadow_nodes"] = int(_stats["shadow_nodes"]) + 1

	# --- reflection emitter ---
	rec["refl_mat"] = _new_material(_reflection_shader)
	var rm: ShaderMaterial = rec["refl_mat"]
	rm.set_shader_parameter("sprite_tex", vis_tex)
	rm.set_shader_parameter("u_size_info", Vector4(w, h, qw, bo_eff))
	rm.set_shader_parameter("u_refl_params", Vector4(1.0, 1.15, float(_env.get("bloom_boost", 0.65)) if emissive else 0.0, 0.0))
	rec["refl"] = _make_sprite(vis_tex, rm, true, refl_pos, refl_scale, _reflection_root, "Reflection")
	_stats["reflection_nodes"] = int(_stats["reflection_nodes"]) + 1
	return rec


## Fallback for an item whose (tex, src) has no manifest entry: plain cropped sprite at
## `dst`, no FX, no shadow/reflection.
func _make_plain_record(item: Dictionary) -> Dictionary:
	var tex = item.get("tex")
	var src: Rect2 = item.get("src", Rect2())
	var dst: Rect2 = item.get("dst", Rect2())
	var crop: Texture2D = _fx.crop_texture(tex, src)
	var rec: Dictionary = {
		"plain": true, "item": item.duplicate(), "entry": {},
		"tex": crop, "src": src, "sort_depth": float(item.get("key", 0.0)),
		"base_x": dst.position.x + dst.size.x * 0.5, "base_y": dst.position.y + dst.size.y,
		"w": dst.size.x, "h": dst.size.y, "bo_manifest": 0.0, "bo_eff": 0.0,
		"visible": null, "front": null, "mat": null, "front_mat": null,
		"shadow": null, "shadow_mat": null, "refl": null, "refl_mat": null,
		"cache": {}, "front_cache": {}, "shadow_cache": {}, "refl_cache": {},
	}
	if crop != null:
		rec["visible"] = _make_sprite(crop, null, false, dst.position, Vector2.ONE, self, "PropPlain")
	_stats["plain"] = int(_stats["plain"]) + 1
	return rec


func _make_sprite(tex: Texture2D, mat: Material, centered: bool, pos: Vector2, scl: Vector2, parent: Node, node_name: String) -> Sprite2D:
	var s := Sprite2D.new()
	s.name = node_name
	s.centered = centered
	s.texture = tex
	s.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	s.material = mat
	s.position = pos
	s.scale = scl
	parent.add_child(s)
	return s


func _make_foliage_material(rec: Dictionary, front: bool) -> ShaderMaterial:
	var m: ShaderMaterial = _new_material(_foliage_shader)
	var w: float = rec["w"]
	var h: float = rec["h"]
	m.set_shader_parameter("sprite_tex", rec["tex"])
	m.set_shader_parameter("occlusion_tex", _dummy_tex)
	var rock: Dictionary = rec["rock"]
	if not front and not rock.is_empty() and bool(rock["has_bake"]):
		m.set_shader_parameter("rock_data_tex", rock["data_tex"])
		m.set_shader_parameter("u_rock_ramp", rock["ramp"])
		m.set_shader_parameter("u_rock_info", Vector4(float(rock["ramp_len"]), 0.0, 0.0, 0.0))
	else:
		m.set_shader_parameter("rock_data_tex", _dummy_rock_tex())
		var zeros: PackedVector4Array = PackedVector4Array()
		zeros.resize(8)
		for i in 8:
			zeros[i] = Vector4.ZERO
		m.set_shader_parameter("u_rock_ramp", zeros)
		m.set_shader_parameter("u_rock_info", Vector4.ZERO)
	m.set_shader_parameter("u_sway_params", Vector4(
		float(rec["amp"]) * (FRONT_CROWN_AMP if front else 1.0),
		float(rec["freq"]), float(rec["phase"]), float(rec["sway_kind"])))
	m.set_shader_parameter("u_size_info", Vector4(w, h, float(rec["qw"]), float(rec["qh"])))
	m.set_shader_parameter("u_tint", Vector4(1.0, 1.0, 1.0, 1.0))
	m.set_shader_parameter("u_layer_info", Vector4(
		1.0 if front else 0.0,
		float(rec["split_y"]) if front else 0.0,
		float(rec["wave_phase"]) if front else 0.0,
		float(rec["bo_eff"])))
	m.set_shader_parameter("u_view_cam", Vector4(0.0, 0.0, 1.0, 0.0))
	return m


func _dummy_rock_tex() -> Texture2D:
	return _fx.dummy_rock_data_tex()


func _discard_node(n) -> void:
	if n != null and is_instance_valid(n):
		var p = n.get_parent()
		if p != null:
			p.remove_child(n)
		n.queue_free()


func _free_tile(key: Vector2i) -> void:
	if not _tile_records.has(key):
		return
	for rec in _tile_records[key]:
		_discard_node(rec.get("visible"))
		_discard_node(rec.get("front"))
		_discard_node(rec.get("shadow"))
		_discard_node(rec.get("refl"))
	_tile_records.erase(key)


func _rebuild_records() -> void:
	_records.clear()
	_stats["records"] = 0
	_stats["plain"] = 0
	_stats["front_layers"] = 0
	_stats["rocks"] = 0
	_stats["rocks_baked"] = 0
	_stats["shadow_nodes"] = 0
	_stats["reflection_nodes"] = 0
	for key in _tile_records:
		for rec in _tile_records[key]:
			_records.append(rec)
	_stats["records"] = _records.size()


# ============================================================================
# Draw order (Bevy sort keys via child order)
# ============================================================================

func _rebuild_sorted() -> void:
	_sorted.clear()
	_order_tie = 0
	for rec in _records:
		if rec.get("visible") != null:
			_sorted.append({"key": float(rec["sort_depth"]), "node": rec["visible"], "tie": _order_tie})
			_order_tie += 1
		if rec.get("front") != null:
			_sorted.append({"key": float(rec["sort_depth"]) + FRONT_LAYER_SORT_EPS, "node": rec["front"], "tie": _order_tie})
			_order_tie += 1
	if _player_draw != null:
		_sorted.append({"key": _player_key, "node": _player_draw, "tie": _order_tie, "player": true})
		_order_tie += 1
	_sorted.sort_custom(_sort_less)
	_order_dirty = false


static func _sort_less(a: Dictionary, b: Dictionary) -> bool:
	if float(a["key"]) != float(b["key"]):
		return float(a["key"]) < float(b["key"])
	return int(a["tie"]) < int(b["tie"])


func _rebuild_sorted_if_needed() -> void:
	if _order_dirty or _player_key != _applied_player_key:
		_rebuild_sorted()


func _apply_child_order() -> void:
	if _sorted.is_empty():
		return
	var base: int = _children_base
	var n: int = _sorted.size()
	# Keep the child count equal to base + n (viewports first, then visual nodes).
	for i in n:
		var node: Node = _sorted[i]["node"]
		if not is_instance_valid(node):
			continue
		if get_child(base + i) != node:
			move_child(node, base + i)
	_applied_player_key = _player_key


# ============================================================================
# Player
# ============================================================================

func _sync_player_refs() -> void:
	if player != _seen_player or player_atlas != _seen_atlas:
		_seen_player = player
		_seen_atlas = player_atlas
		_player_refs_dirty = true
	if _player_draw != null:
		_player_draw.visible = true


func _sync_player(_delta: float) -> void:
	_player_has_frame = false
	if player == null or not is_instance_valid(player) or player_atlas == null:
		_player_key = -1.0e9
		_player_frame = {}
		if _player_draw != null:
			_player_draw.queue_redraw()
		return
	if not player.has_method("frame_out") or not player.has_method("frame_region_rect"):
		_player_key = -1.0e9
		return
	var f: Dictionary = player.frame_out()
	if f.is_empty() or not f.has("screen_feet") or not f.has("wade_rows") or not f.has("facing"):
		_player_key = -1.0e9
		return
	_player_frame = f
	_player_has_frame = true
	var feet: Vector2 = f["screen_feet"]
	var wade: int = int(f["wade_rows"])
	# Existing world_visuals contract: body key = screen_feet.y + 0.5, and while wading the
	# whole player item sorts 0.2 px earlier (so submerged rows draw just under the body).
	_player_key = feet.y + PLAYER_Z_BIAS - (SUBMERGED_SORT_BIAS if wade > 0 else 0.0)
	if _player_draw != null:
		_player_draw.queue_redraw()


## Called by `PlayerDraw._draw()`: the old `WorldVisuals._draw` body/submerged slice code.
func _draw_player_item(canvas: CanvasItem) -> void:
	if not _player_has_frame or player_atlas == null or player == null:
		return
	var f: Dictionary = _player_frame
	var feet: Vector2 = f["screen_feet"]
	var wade: int = int(f["wade_rows"])
	var reg: Rect2 = player.frame_region_rect(int(f["clip"]), int(f["facing"]), int(f["frame"]))
	if reg.size.x <= 0.0:
		return
	var cell_w: float = reg.size.x
	var cell_h: float = reg.size.y
	# Body: rows 0..(H - wade_rows), bottom-centre pinned at the feet row.
	var body_h: float = cell_h - float(wade)
	canvas.draw_texture_rect_region(
		player_atlas,
		Rect2(feet.x - cell_w * 0.5, feet.y - body_h, cell_w, body_h),
		Rect2(reg.position.x, reg.position.y, cell_w, body_h))
	# Hidden bottom rows below the water surface, tinted with the depth-band water colour.
	if wade > 0:
		var tint: Color = f["tint"]
		canvas.draw_texture_rect_region(
			player_atlas,
			Rect2(feet.x - cell_w * 0.5, feet.y + 1.0, cell_w, float(wade)),
			Rect2(reg.position.x, reg.position.y + body_h, cell_w, float(wade)),
			tint)


func _sync_player_materials() -> void:
	if _player_shadow == null or _player_refl == null:
		return
	if not _player_has_frame:
		_player_shadow.visible = false
		_player_refl.visible = false
		_player_occ_bound = false
		_player_draw.material = null
		return
	var env: Dictionary = _env
	var f: Dictionary = _player_frame
	var reg: Rect2 = player.frame_region_rect(int(f["clip"]), int(f["facing"]), int(f["frame"]))
	if reg.size.x <= 0.0:
		_player_shadow.visible = false
		_player_refl.visible = false
		return
	var frame_tex: Texture2D = _fx.crop_texture(player_atlas, reg)
	var feet: Vector2 = f["screen_feet"]
	var gfeet: Vector2 = f["ground_feet"]
	var lift: float = float(f.get("lift", 0.0))
	var swimming: bool = bool(f.get("swimming", false))
	var gp: Vector3 = f.get("ground_pose", Vector3.ZERO)
	var gy: float = gp.y if f.has("ground_pose") else float((f.get("pos", Vector2.ZERO) as Vector2).y)
	var gz_est: float = gy - gfeet.y
	var view_cam: Vector4 = env["view_cam"]
	var sh_col: Vector3 = env["sh_col"]

	# --- projected shadow emitter (20x32 current frame, 129.6 x 96.8 quad at the feet) ---
	var sw: float = 20.0
	var sh: float = 32.0
	var sq: Vector2 = PropFx.shadow_quad_size(sw, sh)
	_apply_uniforms(_player_shadow_mat, _player_caches()[0], {
		"sprite_tex": frame_tex,
		"u_shadow_params": Vector4(float(env["shadow_mode"]), float(env["softness"]), 0.44 + 0.10 * float(env["day"]), 0.64),
		"u_light_dir": env["light"],
		"u_size_info": Vector4(sw, sh, sq.x, sq.y),
		"u_anchor_info": Vector4(0.0, lift, 1.0, 1.0),
		"u_sway_info": Vector4.ZERO,
		"u_sway_meta": Vector4.ZERO,
		"u_shadow_color": Vector4(sh_col.x, sh_col.y, sh_col.z, 7.0),
		"u_view_cam": view_cam,
	})
	_player_shadow.texture = frame_tex
	_player_shadow.position = Vector2(feet.x - sq.x * 0.5, gfeet.y - sq.y * 0.5)
	_player_shadow.scale = Vector2(sq.x / sw, sq.y / sh)
	_player_shadow.visible = frame_tex != null and not swimming and float(env["shadow_mode"]) > 0.5

	# --- mirrored reflection emitter (stays 24.96 px tall below the feet) ---
	var pref_h: float = sh * REFL_SCALE_Y
	_apply_uniforms(_player_refl_mat, _player_caches()[1], {
		"sprite_tex": frame_tex,
		"u_sway_info": Vector4.ZERO,
		"u_sway_meta": Vector4(0.0, 0.0, 0.0, 1.0),
		"u_size_info": Vector4(sw, sh, sw, 0.0),
		"u_refl_params": Vector4(1.0, 1.05, 0.0, 0.0),
		"u_view_cam": view_cam,
	})
	_player_refl.texture = frame_tex
	_player_refl.position = Vector2(feet.x, gfeet.y + lift * 0.55 + pref_h * 0.5)
	_player_refl.scale = Vector2(1.0, pref_h / sh)
	_player_refl.visible = frame_tex != null and reflection_enabled

	# --- terrain occlusion material on the player draw item ---
	var occ_on: float = float(env["occluder_on"])
	if occ_on > 0.5:
		_apply_uniforms(_player_occ_mat, _player_caches()[2], {
			"u_view_rect": env["occ_view"],
			"u_anchor": Vector4(gy, TERRAIN_OCCLUSION_BIAS_PX, 1.0, 0.0),
			"u_ground": Vector4(gz_est, 0.0, 0.0, 0.0),
			"u_view_cam": view_cam,
			"occlusion_tex": env["occ_tex"],
		})
	if _player_occ_bound != (occ_on > 0.5):
		_player_occ_bound = occ_on > 0.5
		_player_draw.material = _player_occ_mat if _player_occ_bound else null


var _player_cache_list: Array = [{}, {}, {}, {}]


func _player_caches() -> Array:
	return _player_cache_list


# ============================================================================
# Per-prop uniform sync
# ============================================================================

func _apply_uniforms(mat: ShaderMaterial, cache: Dictionary, values: Dictionary) -> void:
	for k in values:
		var v = values[k]
		var prev = cache.get(k)
		if prev == null or prev != v:
			mat.set_shader_parameter(k, v)
			cache[k] = v


func _sync_props() -> void:
	if _records.is_empty():
		return
	var env: Dictionary = _env
	var t_eff: float = env["t"]
	var wind: float = env["wind"]
	var sway_mode: float = env["sway_mode"]
	var shadow_mode: float = env["shadow_mode"]
	var rim_on: float = env["rim_on"]
	var point_on: float = env["point_on"]
	var bloom_boost: float = env["bloom_boost"]
	var night: float = env["night"]
	var lstr: float = env["lstr"]
	var view_cam: Vector4 = env["view_cam"]
	var occ_view: Vector4 = env["occ_view"]
	var occ_tex: Texture2D = env["occ_tex"]
	var occluder_on: float = env["occluder_on"]
	var occ_tex_or_dummy: Texture2D = occ_tex if occ_tex != null else _dummy_tex
	var time_and_wind := Vector4(t_eff, wind, float(env["wind_gust"]), sway_mode)
	var fx_flags_base := Vector4(rim_on, 0.0, night, 0.0)
	var pulse: float = env["pulse"]

	# Emissive props (glowcaps) act as cyan bounce lights for every prop within 92 px.
	var bounce: Array = []
	if point_on > 0.5:
		for rec in _records:
			if rec.get("plain") or not bool(rec.get("emissive", false)):
				continue
			var h: float = float(rec["h"])
			var lx: float = float(rec["base_x"])
			var ly: float = float(rec["base_y"]) + float(rec["bo_manifest"]) - h * 0.55
			bounce.append(Vector2(lx, ly))

	# Player anchor (snapped sprite x, snapped ground row) for the foliage brush.
	var push_on: bool = _player_has_frame and sway_mode > 0.5
	var px_x: float = 0.0
	var px_ground_sy: float = 0.0
	if _player_has_frame:
		px_x = (_player_frame["screen_feet"] as Vector2).x
		px_ground_sy = (_player_frame["ground_feet"] as Vector2).y

	for rec in _records:
		if rec.get("plain"):
			continue
		var base_x: float = rec["base_x"]
		var base_y: float = rec["base_y"]
		var sway_kind: float = rec["sway_kind"]
		var emissive: bool = rec["emissive"]
		var bo_manifest: float = rec["bo_manifest"]

		var push := Vector4.ZERO
		if push_on and sway_kind > 1.5 and sway_kind < 2.5:
			var pdx: float = px_x - base_x
			var pdy: float = base_y - px_ground_sy
			if pdx * pdx + pdy * pdy < PLAYER_PUSH_RADIUS * PLAYER_PUSH_RADIUS:
				push = Vector4(pdx, pdy, PLAYER_PUSH_RADIUS, PLAYER_PUSH_STRENGTH)

		var point_light := Vector4.ZERO
		var point_color := Vector4(0.28, 0.86, 1.0, 0.0)
		if point_on > 0.5 and not bounce.is_empty():
			var best: Vector2 = Vector2.ZERO
			var best_d: float = 1.0e30
			for bl in bounce:
				var dx0: float = bl.x - base_x
				var dy0: float = bl.y - base_y
				var d2: float = dx0 * dx0 + dy0 * dy0
				if d2 < best_d:
					best_d = d2
					best = bl
			var dx: float = best.x - base_x
			var dy: float = base_y - best.y
			if dx * dx + dy * dy < BOUNCE_RADIUS * BOUNCE_RADIUS:
				var p_dy: float = base_y + bo_manifest - best.y
				point_light = Vector4(dx, p_dy, BOUNCE_ATTEN_RADIUS, (0.38 + 0.44 * night) * pulse)
				point_color = Vector4(0.28, 0.86, 1.0, 0.0)

		# Foliage back layer.
		_apply_uniforms(rec["mat"], rec["cache"], {
			"u_time_and_wind": time_and_wind,
			"u_player_push": push,
			"u_light_dir": env["light"],
			"u_fx_flags": Vector4(fx_flags_base.x, bloom_boost if emissive else 0.0, night, 0.0),
			"u_point_light": point_light,
			"u_point_color": point_color,
			"u_occlusion_view": occ_view,
			"u_occlusion_params": Vector4(float(rec["base_world_y"]), TERRAIN_OCCLUSION_BIAS_PX, occluder_on, float(rec["base_ground_z"])),
			"u_view_cam": view_cam,
			"occlusion_tex": occ_tex_or_dummy,
		})
		# Front crown layer (trees): same sway data, calmer amp, lagged layer in shader;
		# no shadow/reflection emitters; no emissive.
		if rec["front_mat"] != null:
			_apply_uniforms(rec["front_mat"], rec["front_cache"], {
				"u_time_and_wind": time_and_wind,
				"u_player_push": Vector4.ZERO,
				"u_light_dir": env["light"],
				"u_fx_flags": Vector4(fx_flags_base.x, 0.0, night, 0.0),
				"u_point_light": point_light,
				"u_point_color": point_color,
				"u_occlusion_view": occ_view,
				"u_occlusion_params": Vector4(float(rec["base_world_y"]), TERRAIN_OCCLUSION_BIAS_PX, occluder_on, float(rec["base_ground_z"])),
				"u_view_cam": view_cam,
				"occlusion_tex": occ_tex_or_dummy,
			})
		# Shadow emitter.
		var sh_col: Vector3 = env["sh_col"]
		_apply_uniforms(rec["shadow_mat"], rec["shadow_cache"], {
			"u_shadow_params": Vector4(shadow_mode, float(env["softness"]), 0.40 + 0.10 * float(env["day"]), 0.64),
			"u_light_dir": env["light"],
			"u_sway_info": Vector4(t_eff, wind, float(rec["amp"]), float(rec["phase"])),
			"u_sway_meta": Vector4(float(rec["freq"]), sway_kind, 0.85, sway_mode),
			"u_shadow_color": Vector4(sh_col.x, sh_col.y, sh_col.z, float(rec["foot_radius"])),
			"u_view_cam": view_cam,
		})
		# Reflection emitter.
		_apply_uniforms(rec["refl_mat"], rec["refl_cache"], {
			"u_sway_info": Vector4(t_eff, wind, float(rec["amp"]), float(rec["phase"])),
			"u_sway_meta": Vector4(float(rec["freq"]), sway_kind, sway_mode, 1.0),
			"u_view_cam": view_cam,
		})


# ============================================================================
# Offscreen target camera sync
# ============================================================================

func _sync_targets() -> void:
	var cam_tf: Transform2D = _env.get("cam_tf", Transform2D.IDENTITY)
	if _shadow_root != null:
		_shadow_root.transform = cam_tf
	if _reflection_root != null:
		_reflection_root.transform = cam_tf
	var s_on: bool = shadow_mask_enabled
	if _shadow_viewport != null:
		var want_shadow: int = SubViewport.UPDATE_ALWAYS if s_on else SubViewport.UPDATE_DISABLED
		if _shadow_viewport.render_target_update_mode != want_shadow:
			_shadow_viewport.render_target_update_mode = want_shadow
	if _reflection_viewport != null:
		var want_refl: int = SubViewport.UPDATE_ALWAYS if reflection_enabled else SubViewport.UPDATE_DISABLED
		if _reflection_viewport.render_target_update_mode != want_refl:
			_reflection_viewport.render_target_update_mode = want_refl
