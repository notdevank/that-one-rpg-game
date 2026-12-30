extends Node
class_name WorldLightLayer
## World lighting / sky / terrain-relief overlay stack for the smooth-terrain main world.
##
## Port of the Bevy smooth-terrain overlay passes (reference only, never edited):
##   src/smooth_terrain/sky.rs       — SkyState clock, equirect sky pass (512x256), world-anchored
##                                     cloud-shadow map (512x288), cloud-shadow multiply overlay,
##                                     night tint, HDR fireflies, hotkeys P [ ] \ T J O
##   src/smooth_terrain/relief.rs    — TerrainRelief view composite (1 texel = 1 world px),
##                                     relief surface overlay, offscreen heightfield shadow mask
##   src/smooth_terrain/shader_fx.rs — TerrainFxConfig + defaults + hotkeys, shadow composite
##                                     uniforms, atmosphere shade/add passes, glow pools
##
## Wiring (lead-owned world.gd, after `_build_layers()` / `_boot_seed()`):
##     var light_layer = preload("res://scripts/world_light_layer.gd").new()
##     add_child(light_layer)
##     light_layer.setup(self)          # host = the world node
## Full wiring notes, uniform tables, keys, deviations: godot/docs/research/10-world-light.md.
##
## CanvasLayers used (everything else left alone): 3 relief surface overlay (under entities),
## 4 shadow composite multiply (under entities), 7 cloud-shadow multiply (above entities),
## 8 night tint, 9 atmosphere shade + additive (and fireflies above them).
## Offscreen SubViewports (plain children): sky 512x256, cloud map 512x288, relief mask
## view-sized. The relief elevation view is an Image/ImageTexture recomposited only when the
## camera origin/dims or the loaded tile set changes.

const LMath := preload("res://scripts/world_light_math.gd")
const SkyStateScript := preload("res://scripts/sky_state.gd")

const VIEW_W: int = 480
const VIEW_H: int = 270
const VIEW_CENTER := Vector2(240.0, 135.0)
const TILE_PX: int = 256
const TILE_RELIEF_BYTES: int = 256 * 256 * 4

const SKY_SHADER := "res://shaders/sky_pass.gdshader"
const NIGHT_SHADER := "res://shaders/night_tint.gdshader"
const RELIEF_SHADER := "res://shaders/world_terrain_relief.gdshader"
const RELIEF_MASK_SHADER := "res://shaders/world_terrain_relief_mask.gdshader"
const SHADOW_COMPOSITE_SHADER := "res://shaders/world_shadow_composite.gdshader"
const CLOUD_SHADOW_SHADER := "res://shaders/world_cloud_shadow.gdshader"
const ATMOSPHERE_SHADER := "res://shaders/world_atmosphere.gdshader"

const LAYER_RELIEF: int = 3
const LAYER_SHADOW: int = 4
const LAYER_CLOUD_SHADOW: int = 7
const LAYER_NIGHT: int = 8
const LAYER_ATMOSPHERE: int = 9

## ReliefConfig::default() (relief.rs:78-86): enabled, shadow, ao, form, sun_catch.
const RELIEF_DEFAULT_ENABLED: bool = true
const RELIEF_DEFAULT_SHADOW: float = 0.56
const RELIEF_DEFAULT_AO: float = 0.38
const RELIEF_DEFAULT_FORM: float = 0.45
const RELIEF_DEFAULT_SUN_CATCH: float = 0.38

## Parked light coordinates (atmosphere pass): far off-screen so no pool/core is drawn.
const PARKED_LIGHT: float = -9999.0

## Glowcap kind index in `terrain_smooth::PropKind` (manifest `kind`).
const PROP_KIND_GLOWCAP: int = 13

## Live-tunable TerrainFxConfig (shader_fx.rs:482-601), single source of truth for the FX keys.
## Peers (world_visuals.gd / world_water_layer.gd) read `light.fx` instead of handling keys.
class FxConfig extends RefCounted:
	var sway_mode: int = 1          ## 0 off, 1 crisp pixel sway, 2 smooth sway (Q)
	var shadow_mode: int = 1        ## 0 off, 1 crisp pixel-locked, 2 dithered penumbra (E)
	var bloom_mode: int = 1         ## 0 off, 1 cozy, 2 lush (G; bloom boost feeds u_bonfire.w)
	var cloud_mode: int = 1         ## 0 off, 1 subtle, 2 soft (J)
	var god_rays: bool = false      ## L
	var point_lights: bool = true   ## K (glowcap pools + cores)
	var rim_light: bool = true      ## U (rim light on props; owned here, consumed by prop FX)
	var grade: bool = false         ## I (atmosphere shade/vignette pass)
	var fireflies: bool = true      ## O
	var all_fx: bool = true         ## Z
	var wind_strength: float = 1.0  ## Y / M (±0.2, clamped 0..3)
	var weather_wind: float = 1.0   ## weather multiplier (no weather system in Godot -> 1.0)
	var shadow_softness: float = 0.75  ## , / . (±0.3, clamped 0.3..4.5)

	func sway_mode_effective() -> float:
		return float(sway_mode) if all_fx else 0.0

	func shadow_mode_effective() -> float:
		return float(shadow_mode) if all_fx else 0.0

	func bloom_boost() -> float:
		if not all_fx:
			return 0.0
		if bloom_mode == 0:
			return 0.0
		if bloom_mode == 1:
			return 0.65
		return 1.15

	func cloud_mode_effective() -> int:
		return mini(cloud_mode, 2) if all_fx else 0

	func effective_wind_strength() -> float:
		return clampf(wind_strength * weather_wind, 0.0, 3.0)

	func cloud_strength() -> float:
		var m: int = cloud_mode_effective()
		if m <= 0:
			return 0.0
		if m == 1:
			return 0.52
		return 0.78

	## Mirror of `TerrainFxConfig::hud_summary()` (shader_fx.rs:585-601).
	func hud_summary() -> String:
		var sway_arr: Array = ["Off", "Pixel", "Smooth"]
		var shadow_arr: Array = ["Off", "Crisp", "Soft"]
		var bloom_arr: Array = ["Off", "Cozy", "Lush"]
		var cloud_arr: Array = ["Off", "Subtle", "Soft"]
		var on_s: String = "on" if god_rays else "off"
		var on_g: String = "on" if point_lights else "off"
		var on_f: String = "on" if fireflies else "off"
		var on_r: String = "on" if rim_light else "off"
		var on_gr: String = "on" if grade else "off"
		var prefix: String = "" if all_fx else "ALL FX OFF · "
		return "%sFX: sway %s · shadows %s · clouds %s · bloom %s · rays %s · glows %s · fireflies %s · form %s · grade %s · wind %.1f\nQ sway · E shadows · J clouds · G bloom · L rays · K glows · O fireflies · U form/rim · I grade · Y/M wind · ,/. softness · Z all FX · [ ] time · \\ noon · P cycle · T mood" % [
			prefix, str(sway_arr[clampi(sway_mode, 0, 2)]), str(shadow_arr[clampi(shadow_mode, 0, 2)]),
			str(cloud_arr[clampi(cloud_mode, 0, 2)]), str(bloom_arr[clampi(bloom_mode, 0, 2)]),
			on_s, on_g, on_f, on_r, on_gr, wind_strength]


# ============================================================================
# Public state
# ============================================================================

var host = null                  ## the world node (world.gd)
var sky = SkyStateScript.new()   ## owned day/night clock (sky_state.gd)
var fx: FxConfig = FxConfig.new()  ## live TerrainFxConfig
var input_enabled: bool = true   ## set false while a seed prompt owns the keyboard

## ReliefConfig (relief.rs) — independent of `fx.all_fx` like in Bevy.
var relief_enabled: bool = RELIEF_DEFAULT_ENABLED
var relief_shadow_strength: float = RELIEF_DEFAULT_SHADOW
var relief_ao_strength: float = RELIEF_DEFAULT_AO
var relief_form_strength: float = RELIEF_DEFAULT_FORM
var relief_sun_catch_strength: float = RELIEF_DEFAULT_SUN_CATCH

## Mood preset index (`T`), default Noon (Bevy `TerrainMood::default`).
var mood_index: int = 1

## Weather hooks (no weather system ported): storm 0..1, precip 0..1 (dims the moon disc),
## firefly weather factor (calm-mild-night occupancy multiplier; 1 = every night).
var storm: float = 0.0
var weather_precip: float = 0.0
var firefly_weather_factor: float = 1.0

## Sky/cloud SubViewport redraw policy: 0.0 = UPDATE_ALWAYS every frame (default, as briefed);
## > 0 mirrors Bevy's 20 Hz throttle (SKY_REDRAW_INTERVAL) plus jump detection.
var sky_redraw_interval: float = 0.0
## Render the 512x256 equirect sky target (consumed by the water layer for reflections).
var sky_equirect_enabled: bool = true

# --- Nodes / materials (public for tests / inspection) ---
var sky_viewport: SubViewport
var cloud_viewport: SubViewport
var mask_viewport: SubViewport
var relief_layer: CanvasLayer
var shadow_layer: CanvasLayer
var cloud_shadow_layer: CanvasLayer
var night_layer: CanvasLayer
var atmosphere_layer: CanvasLayer
var relief_root: Node2D
var shadow_root: Node2D
var cloud_root: Node2D
var atmo_root: Node2D
var relief_rect: ColorRect
var shadow_rect: ColorRect
var cloud_overlay_rect: ColorRect
var night_rect: ColorRect
var atmo_shade_rect: ColorRect
var atmo_add_rect: ColorRect
var firefly_item: Node2D
var sky_rect: ColorRect
var cloud_map_rect: ColorRect
var mask_rect: ColorRect
var sky_material: ShaderMaterial
var cloud_material: ShaderMaterial
var relief_material: ShaderMaterial
var mask_material: ShaderMaterial
var shadow_material: ShaderMaterial
var cloud_overlay_material: ShaderMaterial
var night_material: ShaderMaterial
var atmo_shade_material: ShaderMaterial
var atmo_add_material: ShaderMaterial
var relief_tex: ImageTexture
var relief_image: Image

# --- Diagnostics / tests ---
var relief_compositions: int = 0
var mask_updates: int = 0
var fireflies_visible: bool = false

# --- Internals ---
var _built: bool = false
var _elapsed: float = 0.0
var _relief_origin: Vector2i = Vector2i.ZERO
var _relief_dims: Vector2i = Vector2i(VIEW_W, VIEW_H)
var _have_composed: bool = false
var _last_tiles_sig: int = 0
var _last_mask_key: Array = []
var _mask_tick: int = 0
var _mask_first: bool = true
var _prev_relief_enabled: bool = RELIEF_DEFAULT_ENABLED
var _sky_since_draw: float = 0.0
var _last_sky_draw: Array = []
var _cloud_atlas_dummy: ImageTexture
var _shadow_mask_fallback: ImageTexture
var _bound_shadow_mask_tex: Texture2D = null
var _bound_visuals = null
var _glow_rects: Dictionary = {}
var _glow_rects_built: bool = false
var _affinity_cache: Dictionary = {}
var _affinity_seed: int = -2147483647
var _firefly_spots: Array = []
var _firefly_were_visible: bool = false
var _atmo_names: Array = ["u_time_and_screen", "u_light_dir", "u_cloud_params", "u_mood_and_pass",
	"u_fx_flags", "u_bonfire", "u_lights_a", "u_lights_b"]


func _ready() -> void:
	if not _built:
		_build()


func _process(delta: float) -> void:
	if host == null:
		return
	_update(delta)


## Bind the world host node and build/refresh everything once. See the wiring snippet above.
func setup(world_host) -> void:
	host = world_host
	if not _built:
		_build()
	_bind_visuals()
	_update(0.0)


# ============================================================================
# Public accessors (HUD, peers, tests)
# ============================================================================

func sky_state():
	return sky

func get_time() -> float:
	return sky.time_of_day

func clock_label() -> String:
	return sky.clock_label()

func cycle_on() -> bool:
	return sky.auto_cycle

func mood_label() -> String:
	return LMath.mood_label(mood_index)

func elapsed() -> float:
	return _elapsed

## Shader clock / sky state setters for captures and HUD wiring.
func set_time(t: float) -> void:
	sky.time_of_day = fposmod(t, 1.0)

func set_mood(index: int) -> void:
	mood_index = ((index % LMath.MOOD_TIMES.size()) + LMath.MOOD_TIMES.size()) % LMath.MOOD_TIMES.size()
	sky.time_of_day = LMath.mood_time(mood_index)

func reset_noon() -> void:
	sky.reset_noon()

## Relief elevation view (RGBA8: R elevation px, G gloss, B kind, A elevated; 1 texel = 1 world
## px, top-left origin) — also used by prop / player occlusion materials.
func relief_texture() -> Texture2D:
	if not _built:
		_build()
	return relief_tex

## `(origin_x, origin_y, width, height)` in screen px (y down) — 09c `u_occlusion_view` /
## `view_rect`. Use `relief_view_origin()` + `relief_view_dims()` for the packed form.
func relief_view_rect() -> Vector4:
	return Vector4(float(_relief_origin.x), float(_relief_origin.y), float(_relief_dims.x), float(_relief_dims.y))

func relief_view_origin() -> Vector2i:
	return _relief_origin

func relief_view_dims() -> Vector2i:
	return _relief_dims

## 512x256 equirect sky (sky_pass mode 0, linear values, no source_color) for world water.
func sky_texture() -> Texture2D:
	if not _built:
		_build()
	return sky_viewport.get_texture()

## 512x288 cloud-shadow map (sky_pass mode 1, R = coverage).
func cloud_texture() -> Texture2D:
	if not _built:
		_build()
	return cloud_viewport.get_texture()

## Relief heightfield mask (same dims as the relief view, R = coverage).
func mask_texture() -> Texture2D:
	if not _built:
		_build()
	return mask_viewport.get_texture()

## World-plane size of the cloud map = camera cover rect (sky.rs `cloud_cover`).
func cloud_cover() -> Vector2:
	return _last_cloud_cover

## Order-independent marker for tests/tools: recompute the relief view on the next update.
func invalidate_relief() -> void:
	_have_composed = false
	_last_mask_key = []

var _last_cloud_cover: Vector2 = Vector2(480.0, 270.0)
var _last_vis: Vector2 = Vector2(480.0, 270.0)


# ============================================================================
# Hotkeys (keys owned by this layer; none collide with world.gd's H/N/R/B/wheel/MMB)
# ============================================================================

func _unhandled_input(event: InputEvent) -> void:
	if not input_enabled or host == null:
		return
	if not (event is InputEventKey):
		return
	var ke: InputEventKey = event
	if not ke.pressed or ke.echo:
		return
	match ke.keycode:
		KEY_P:
			sky.toggle_cycle()
		KEY_BRACKETLEFT:
			sky.time_of_day = fposmod(sky.time_of_day - sky.scrub_step, 1.0)
		KEY_BRACKETRIGHT:
			sky.time_of_day = fposmod(sky.time_of_day + sky.scrub_step, 1.0)
		KEY_BACKSLASH:
			sky.reset_noon()
		KEY_T:
			mood_index = LMath.mood_next(mood_index)
			sky.time_of_day = LMath.mood_time(mood_index)
		KEY_F:
			relief_enabled = not relief_enabled
		KEY_J:
			fx.cloud_mode = (fx.cloud_mode + 1) % 3
		KEY_L:
			fx.god_rays = not fx.god_rays
		KEY_K:
			fx.point_lights = not fx.point_lights
		KEY_U:
			fx.rim_light = not fx.rim_light
		KEY_I:
			fx.grade = not fx.grade
		KEY_O:
			fx.fireflies = not fx.fireflies
		KEY_Y:
			fx.wind_strength = maxf(fx.wind_strength - 0.2, 0.0)
		KEY_M:
			fx.wind_strength = minf(fx.wind_strength + 0.2, 3.0)
		KEY_COMMA:
			fx.shadow_softness = maxf(fx.shadow_softness - 0.3, 0.3)
		KEY_PERIOD:
			fx.shadow_softness = minf(fx.shadow_softness + 0.3, 4.5)
		KEY_Z:
			fx.all_fx = not fx.all_fx
		KEY_Q:
			fx.sway_mode = (fx.sway_mode + 1) % 3
		KEY_E:
			fx.shadow_mode = (fx.shadow_mode + 1) % 3
		KEY_G:
			fx.bloom_mode = (fx.bloom_mode + 1) % 3
		_:
			return
	get_viewport().set_input_as_handled()


# ============================================================================
# Build
# ============================================================================

func _make_subviewport(w: int, h: int, vp_name: String, mode: int) -> SubViewport:
	var vp := SubViewport.new()
	vp.name = vp_name
	vp.size = Vector2i(w, h)
	vp.disable_3d = true
	vp.transparent_bg = false
	vp.handle_input_locally = false
	vp.gui_disable_input = true
	vp.msaa_2d = Viewport.MSAA_DISABLED
	vp.use_hdr_2d = false  # linear 8-bit data targets (no source_color decode on sampling)
	vp.render_target_update_mode = mode
	add_child(vp)
	return vp


func _make_pass_material(shader_path: String, params: Dictionary = {}) -> ShaderMaterial:
	var mat := ShaderMaterial.new()
	mat.shader = load(shader_path)
	for k in params:
		mat.set_shader_parameter(k, params[k])
	return mat


func _make_rect(rect_name: String, mat: Material, w: float, h: float) -> ColorRect:
	var r := ColorRect.new()
	r.name = rect_name
	r.position = Vector2.ZERO
	r.size = Vector2(w, h)
	r.color = Color.WHITE
	r.mouse_filter = Control.MOUSE_FILTER_IGNORE
	r.focus_mode = Control.FOCUS_NONE
	r.material = mat
	return r


func _make_layer(layer_num: int, layer_name: String) -> CanvasLayer:
	var layer := CanvasLayer.new()
	layer.name = layer_name
	layer.layer = layer_num
	add_child(layer)
	return layer


func _make_world_root(layer: CanvasLayer) -> Node2D:
	var root := Node2D.new()
	root.name = "WorldRoot"
	layer.add_child(root)
	return root


func _build() -> void:
	if _built:
		return
	_built = true

	# 1x1 opaque white dummy for unused / interface-only samplers (`cloud_tex`, relief's
	# unused `shadow_mask_tex`), mirroring Bevy's `make_flat_image()`.
	var flat := Image.create(1, 1, false, Image.FORMAT_RGBA8)
	flat.fill(Color(1, 1, 1, 1))
	_cloud_atlas_dummy = ImageTexture.create_from_image(flat)

	# ---- Sky pass (512x256 equirect, mode 0) + cloud-shadow map (512x288, mode 1) ----
	sky_viewport = _make_subviewport(LMath.SKY_TEX_W, LMath.SKY_TEX_H, "SkyPassViewport", SubViewport.UPDATE_ALWAYS)
	sky_material = _make_pass_material(SKY_SHADER, {
		"u_time_and_mode": Vector4(0.0, 0.0, float(LMath.SKY_TEX_W), float(LMath.SKY_TEX_H)),
		"cloud_tex": _cloud_atlas_dummy,
	})
	sky_rect = _make_rect("SkyPassRect", sky_material, float(LMath.SKY_TEX_W), float(LMath.SKY_TEX_H))
	sky_viewport.add_child(sky_rect)

	cloud_viewport = _make_subviewport(LMath.CLOUD_TEX_W, LMath.CLOUD_TEX_H, "CloudShadowMapViewport", SubViewport.UPDATE_ALWAYS)
	cloud_material = _make_pass_material(SKY_SHADER, {
		"u_time_and_mode": Vector4(0.0, 1.0, float(LMath.CLOUD_TEX_W), float(LMath.CLOUD_TEX_H)),
		"cloud_tex": _cloud_atlas_dummy,
	})
	cloud_map_rect = _make_rect("CloudShadowMapRect", cloud_material, float(LMath.CLOUD_TEX_W), float(LMath.CLOUD_TEX_H))
	cloud_viewport.add_child(cloud_map_rect)

	# ---- Relief elevation view texture (Image/ImageTexture, recomposited on change) ----
	_relief_origin = Vector2i.ZERO
	_relief_dims = Vector2i(VIEW_W, VIEW_H)
	relief_image = Image.create(VIEW_W, VIEW_H, false, Image.FORMAT_RGBA8)
	relief_image.fill(Color(0, 0, 0, 0))
	relief_tex = ImageTexture.create_from_image(relief_image)

	# ---- Offscreen relief heightfield shadow mask (view-sized, clear handled by shader) ----
	mask_viewport = _make_subviewport(VIEW_W, VIEW_H, "ReliefMaskViewport", SubViewport.UPDATE_DISABLED)
	mask_material = _make_pass_material(RELIEF_MASK_SHADER, {
		"world_tex": relief_tex,
		"u_time_and_screen": Vector4(0.0, float(VIEW_W), float(VIEW_H), 1.0),
		"u_params": Vector4(LMath.MAX_RELIEF_HEIGHT_PX, 0.0, 0.0, 0.0),
	})
	mask_rect = _make_rect("ReliefMaskRect", mask_material, float(VIEW_W), float(VIEW_H))
	mask_viewport.add_child(mask_rect)

	# ---- Layer 3: terrain relief surface overlay (under entities) ----
	relief_material = _make_pass_material(RELIEF_SHADER, {
		"world_tex": relief_tex,
		"shadow_mask_tex": _cloud_atlas_dummy,
		"u_params": Vector4(0.0, 0.0, 0.0, 0.0),
	})
	relief_layer = _make_layer(LAYER_RELIEF, "ReliefSurfaceLayer")
	relief_root = _make_world_root(relief_layer)
	relief_rect = _make_rect("ReliefSurfaceRect", relief_material, float(VIEW_W), float(VIEW_H))
	relief_rect.visible = false
	relief_root.add_child(relief_rect)

	# ---- Layer 4: unified shadow composite (multiply, under entities like Bevy z=1.0) ----
	var black := Image.create(VIEW_W, VIEW_H, false, Image.FORMAT_RGBA8)
	black.fill(Color(0, 0, 0, 1))
	_shadow_mask_fallback = ImageTexture.create_from_image(black)
	_bound_shadow_mask_tex = _shadow_mask_fallback
	shadow_material = _make_pass_material(SHADOW_COMPOSITE_SHADER, {
		"shadow_mask_tex": _shadow_mask_fallback,
		"relief_mask_tex": mask_viewport.get_texture(),
		"u_shadow_params": Vector4(0.0, 0.0, 0.0, 0.0),
	})
	shadow_layer = _make_layer(LAYER_SHADOW, "ShadowCompositeLayer")
	shadow_root = _make_world_root(shadow_layer)
	shadow_rect = _make_rect("ShadowCompositeRect", shadow_material, float(VIEW_W), float(VIEW_H))
	shadow_root.add_child(shadow_rect)

	# ---- Layer 7: cloud-shadow multiply overlay (above entities like Bevy z=4.3) ----
	cloud_overlay_material = _make_pass_material(CLOUD_SHADOW_SHADER, {
		"cloud_shadow_tex": cloud_viewport.get_texture(),
		"u_params": Vector4(0.0, 0.0, 0.0, 0.0),
		"u_view_info": Vector4(float(LMath.CLOUD_TEX_W), float(LMath.CLOUD_TEX_H), 0.0, 0.0),
	})
	cloud_shadow_layer = _make_layer(LAYER_CLOUD_SHADOW, "CloudShadowLayer")
	cloud_root = _make_world_root(cloud_shadow_layer)
	cloud_overlay_rect = _make_rect("CloudShadowRect", cloud_overlay_material, float(VIEW_W), float(VIEW_H))
	cloud_root.add_child(cloud_overlay_rect)

	# ---- Layer 8: night tint (screen-fixed full view, below atmosphere like Bevy z=5.0) ----
	night_material = _make_pass_material(NIGHT_SHADER, {"u_mood": Vector4(0.0, 0.0, 0.0, 0.0)})
	night_layer = _make_layer(LAYER_NIGHT, "NightTintLayer")
	night_rect = _make_rect("NightTintRect", night_material, float(VIEW_W), float(VIEW_H))
	night_rect.visible = false
	night_layer.add_child(night_rect)

	# ---- Layer 9: atmosphere shade (pass 0) + additive lights (pass 1) + HDR fireflies ----
	atmo_shade_material = _make_pass_material(ATMOSPHERE_SHADER, {
		"cloud_shadow_tex": cloud_viewport.get_texture(),
		"u_mood_and_pass": Vector4(0.0, 0.0, 0.0, 0.0),
	})
	atmo_add_material = _make_pass_material(ATMOSPHERE_SHADER, {
		"cloud_shadow_tex": cloud_viewport.get_texture(),
		"u_mood_and_pass": Vector4(0.0, 0.0, 0.0, 1.0),
	})
	# Bevy's AtmosphereAddMaterial uses additive colour blending (One/One/Add) while the
	# translated WGSL shader carries the default `render_mode unshaded` (blend_mix), which
	# would REPLACE the screen with the additive colour (black at noon). Build the
	# additive variant from the generated source for the add pass only.
	var atmo_base: Shader = load(ATMOSPHERE_SHADER)
	if atmo_base != null and atmo_base.code.contains("render_mode unshaded;"):
		var add_shader := Shader.new()
		add_shader.code = atmo_base.code.replace("render_mode unshaded;", "render_mode unshaded, blend_add;")
		atmo_add_material.shader = add_shader
	atmosphere_layer = _make_layer(LAYER_ATMOSPHERE, "AtmosphereLayer")
	atmo_root = _make_world_root(atmosphere_layer)
	atmo_shade_rect = _make_rect("AtmosphereShadeRect", atmo_shade_material, float(VIEW_W), float(VIEW_H))
	atmo_shade_rect.visible = false
	atmo_root.add_child(atmo_shade_rect)
	atmo_add_rect = _make_rect("AtmosphereAddRect", atmo_add_material, float(VIEW_W), float(VIEW_H))
	atmo_root.add_child(atmo_add_rect)
	firefly_item = Node2D.new()
	firefly_item.name = "Fireflies"
	atmo_root.add_child(firefly_item)
	firefly_item.draw.connect(_draw_fireflies)


func _bind_visuals() -> void:
	if host == null:
		return
	var v = host.get("visuals")
	if v == null or v == _bound_visuals:
		return
	_bound_visuals = v
	if v.has_method("bind_light_layer"):
		v.bind_light_layer(self)
	else:
		v.set("light_layer", self)
		v.set("light", self)


# ============================================================================
# Per-frame update (uniform updates only; composites cached)
# ============================================================================

func _update(delta: float) -> void:
	if host == null or not _built:
		return
	_elapsed += delta
	sky.advance(delta)

	var rig = host.rig
	if rig == null:
		return
	if host.visuals != _bound_visuals:
		_bind_visuals()

	var aspect: float = float(VIEW_W) / float(VIEW_H)
	var zoom: float = clampf(float(rig.smoothed_zoom), LMath.ZOOM_MIN, LMath.ZOOM_MAX)
	var cover_zoom: float = clampf(float(rig.coverage_zoom()), LMath.ZOOM_MIN, LMath.ZOOM_MAX)
	var m: Vector4 = LMath.view_metrics(zoom, cover_zoom, aspect)
	var vis_w: float = m.x
	var vis_h: float = m.y
	var cover_w: float = m.z
	var cover_h: float = m.w
	var cam: Vector2 = rig.snapped
	_last_cloud_cover = Vector2(maxf(cover_w, 1.0), maxf(cover_h, 1.0))
	_last_vis = Vector2(vis_w, vis_h)

	# ---- Shared sky values (SkyState, same getters every sync uses) ----
	var sun: Vector3 = sky.sun_dir()
	var moon: Vector3 = sky.moon_dir()
	var light: Vector3 = sky.light_dir()
	var lstr: float = sky.light_strength()
	var day: float = sky.day_factor()
	var tw: float = sky.twilight_factor()
	var night: float = sky.night_factor()

	# ---- Sky pass (mode 0 512x256) + world-anchored cloud-shadow map (mode 1 512x288) ----
	var cloud: float = clampf(sky.cloud_coverage, 0.0, 1.0)
	var sun_vis: float = LMath.sun_visibility_occluded(sky.sun_visibility(), cloud)
	var moon_vis: float = LMath.moon_visibility_occluded(sky.moon_visibility(), cloud, weather_precip)
	var mood4 := Vector4(day, tw, night, storm)
	var cloud_params := Vector4(sky.cloud_coverage, 1.0, sky.cloud_wind.x, sky.cloud_wind.y)
	var map_params := Vector4(cover_w, cover_h, LMath.CLOUD_MAP_Y_SCALE, 0.0)
	var map_origin := Vector4(cam.x, cam.y, 0.0, 0.0)

	var draw_sky: bool = true
	if sky_redraw_interval > 0.0:
		var cur: Array = [sky.time_of_day, sky.cloud_time, sky.cloud_coverage,
			sky.cloud_wind.x, sky.cloud_wind.y, day, tw, night]
		if _last_sky_draw.is_empty():
			draw_sky = true
		else:
			_sky_since_draw += delta
			var p: Array = _last_sky_draw
			draw_sky = _sky_since_draw >= sky_redraw_interval \
				or absf(cur[0] - p[0]) > 0.004 or absf(cur[1] - p[1]) > 0.25 \
				or absf(cur[2] - p[2]) > 0.02 or absf(cur[3] - p[3]) > 0.05 \
				or absf(cur[4] - p[4]) > 0.05 or absf(cur[5] - p[5]) > 0.03 \
				or absf(cur[6] - p[6]) > 0.03 or absf(cur[7] - p[7]) > 0.03
		if draw_sky:
			_last_sky_draw = cur
			_sky_since_draw = 0.0
	if draw_sky:
		_apply_sky_materials(sun, sun_vis, moon, moon_vis, light, lstr, cloud_params, mood4, map_params, map_origin)
	if sky_redraw_interval <= 0.0:
		cloud_viewport.render_target_update_mode = SubViewport.UPDATE_ALWAYS
		sky_viewport.render_target_update_mode = SubViewport.UPDATE_ALWAYS if sky_equirect_enabled else SubViewport.UPDATE_DISABLED
	else:
		var vp_mode: int = SubViewport.UPDATE_ONCE if draw_sky else SubViewport.UPDATE_DISABLED
		cloud_viewport.render_target_update_mode = vp_mode
		sky_viewport.render_target_update_mode = vp_mode if sky_equirect_enabled else SubViewport.UPDATE_DISABLED

	# ---- Relief elevation view composite (cached: origin / dims / tile set) ----
	var dims: Vector2i = LMath.relief_view_dims(cover_w, cover_h)
	var origin: Vector2i = LMath.relief_view_origin(cam, cover_w, cover_h)
	var dims_changed: bool = dims != _relief_dims
	var origin_changed: bool = origin != _relief_origin
	var sig: int = _tile_signature(origin, dims)
	var tiles_changed: bool = (_have_composed and sig != _last_tiles_sig)
	if dims_changed:
		_relief_dims = dims
		relief_image = Image.create(dims.x, dims.y, false, Image.FORMAT_RGBA8)
		relief_image.fill(Color(0, 0, 0, 0))
		relief_tex = ImageTexture.create_from_image(relief_image)
		relief_material.set_shader_parameter("world_tex", relief_tex)
		mask_material.set_shader_parameter("world_tex", relief_tex)
		mask_viewport.size = dims
		mask_rect.size = Vector2(dims)
		_have_composed = false
	if dims_changed or origin_changed or not _have_composed or sig != _last_tiles_sig:
		_relief_origin = origin
		_compose_relief(origin, dims)
		relief_tex.update(relief_image)
		_last_tiles_sig = sig
		_have_composed = true
		relief_compositions += 1
	if dims_changed or origin_changed:
		# the mask must match the new view before the composite samples it
		_mask_first = true

	# ---- Relief surface overlay (layer 3) + mask pass uniforms ----
	var active: float = 1.0 if relief_enabled else 0.0
	relief_material.set_shader_parameter("u_time_and_screen", Vector4(_elapsed, float(dims.x), float(dims.y), 1.0))
	relief_material.set_shader_parameter("u_sun_dir", Vector4(light.x, light.y, light.z, lstr))
	relief_material.set_shader_parameter("u_mood", Vector4(day, tw, night, 0.0))
	relief_material.set_shader_parameter("u_fx_strength", Vector4(relief_shadow_strength, relief_ao_strength, relief_form_strength, relief_sun_catch_strength))
	relief_material.set_shader_parameter("u_params", Vector4(active, 0.0, float(origin.x), float(origin.y)))
	relief_rect.position = Vector2(origin)
	relief_rect.size = Vector2(dims)
	relief_rect.visible = relief_enabled

	mask_material.set_shader_parameter("u_time_and_screen", Vector4(_elapsed, float(dims.x), float(dims.y), 1.0))
	mask_material.set_shader_parameter("u_light_dir", Vector4(light.x, light.y, light.z, lstr))
	mask_material.set_shader_parameter("u_params", Vector4(LMath.MAX_RELIEF_HEIGHT_PX, 0.0, 0.0, 0.0))

	# Offscreen heightfield mask: only when relief is on and its inputs changed; ~30 Hz
	# parity for smooth sun/moon drift, immediate for view/tile/config changes.
	var mask_key: Array = [origin.x, origin.y, dims.x, dims.y, sig,
		roundi(light.x * 4096.0), roundi(light.y * 4096.0), roundi(light.z * 4096.0), roundi(lstr * 1024.0)]
	var relief_toggled: bool = relief_enabled != _prev_relief_enabled
	if not relief_enabled:
		mask_viewport.render_target_update_mode = SubViewport.UPDATE_DISABLED
	elif mask_key != _last_mask_key:
		var hard_change: bool = _mask_first or dims_changed or origin_changed or tiles_changed or relief_toggled
		if hard_change or (_mask_tick & 1) == 0:
			mask_viewport.render_target_update_mode = SubViewport.UPDATE_ONCE
			_last_mask_key = mask_key
			_mask_first = false
			mask_updates += 1
		else:
			mask_viewport.render_target_update_mode = SubViewport.UPDATE_DISABLED
	else:
		mask_viewport.render_target_update_mode = SubViewport.UPDATE_DISABLED
	_mask_tick += 1
	_prev_relief_enabled = relief_enabled

	# ---- Unified shadow composite (layer 4) ----
	var cast_alpha: float = LMath.shadow_opacity(day, tw, night)
	var tint: Vector3 = LMath.shadow_tint_linear(day, tw, night)
	var mask_tex: Texture2D = _resolve_shadow_mask()
	if mask_tex != _bound_shadow_mask_tex:
		shadow_material.set_shader_parameter("shadow_mask_tex", mask_tex)
		_bound_shadow_mask_tex = mask_tex
	var mask_sz: Vector2 = mask_tex.get_size()
	var mask_w: float = maxf(mask_sz.x, 1.0)
	var mask_h: float = maxf(mask_sz.y, 1.0)
	var soft_texels: float = LMath.shadow_softness_texels(fx.shadow_softness, mask_h, vis_h)
	shadow_material.set_shader_parameter("u_shadow_params", Vector4(
		fx.shadow_mode_effective(), soft_texels, cast_alpha, 1.0 if relief_enabled else 0.0))
	shadow_material.set_shader_parameter("u_view_info", Vector4(mask_w, mask_h, lstr, 0.0))
	shadow_material.set_shader_parameter("u_shadow_tint", Vector4(tint.x, tint.y, tint.z, 1.0))
	shadow_material.set_shader_parameter("u_relief_rect", Vector4(float(origin.x), float(origin.y), float(dims.x), float(dims.y)))
	shadow_rect.position = Vector2(cam.x - vis_w * 0.5, cam.y - vis_h * 0.5)
	shadow_rect.size = Vector2(vis_w, vis_h)

	# ---- Cloud-shadow overlay (layer 7): spans the cloud map's cover rect ----
	var cmode: int = fx.cloud_mode_effective()
	cloud_overlay_material.set_shader_parameter("u_params", Vector4(float(cmode), fx.cloud_strength(), 1.0, storm))
	cloud_overlay_material.set_shader_parameter("u_view_info", Vector4(
		float(LMath.CLOUD_TEX_W), float(LMath.CLOUD_TEX_H),
		30.0 * float(LMath.CLOUD_TEX_W) / maxf(cover_w, 1.0),
		30.0 * float(LMath.CLOUD_TEX_H) / maxf(cover_h, 1.0)))
	cloud_overlay_rect.position = Vector2(cam.x - cover_w * 0.5, cam.y - cover_h * 0.5)
	cloud_overlay_rect.size = Vector2(cover_w, cover_h)
	cloud_overlay_rect.visible = cmode > 0

	# ---- Night tint (layer 8) ----
	night_material.set_shader_parameter("u_mood", Vector4(night, tw, 0.0, 0.0))
	night_rect.visible = night > 0.01 or tw > 0.05

	# ---- Atmosphere shade + additive passes (layer 9) ----
	var active_fx: bool = fx.all_fx
	var bloom_boost: float = fx.bloom_boost()
	var god_rays_on: float = 1.0 if (active_fx and fx.god_rays) else 0.0
	var point_on: float = 1.0 if (active_fx and fx.point_lights) else 0.0
	var grade_on: float = 1.0 if (active_fx and fx.grade) else 0.0
	var cloud_mode_f: float = float(fx.cloud_mode_effective())
	var left: float = cam.x - vis_w * 0.5
	var top: float = cam.y - vis_h * 0.5
	var pulse: float = 0.86 + 0.14 * sin(_elapsed * 2.8)
	var glows: Array = _collect_glow_pools(left, top, vis_w, vis_h)
	var g0x: float = PARKED_LIGHT
	var g0y: float = PARKED_LIGHT
	var g1x: float = PARKED_LIGHT
	var g1y: float = PARKED_LIGHT
	if glows.size() >= 1:
		g0x = float(glows[0][0]); g0y = float(glows[0][1])
	if glows.size() >= 2:
		g1x = float(glows[1][0]); g1y = float(glows[1][1])
	var cloud_sx: float = LMath.cloud_ratio(vis_w, cover_w)
	var cloud_sy: float = LMath.cloud_ratio(vis_h, cover_h)
	var atmo_vals: Array = [
		Vector4(_elapsed, vis_w, vis_h, cloud_sx),                       # u_time_and_screen
		Vector4(light.x, light.y, light.z, lstr),                        # u_light_dir
		Vector4(sky.cloud_wind.x, sky.cloud_wind.y, sky.cloud_coverage, cloud_mode_f),  # u_cloud_params
		Vector4(day, tw, night, 0.0),                                    # u_mood_and_pass (pass 0)
		Vector4(god_rays_on, point_on, grade_on, cloud_sy),              # u_fx_flags
		Vector4(PARKED_LIGHT, PARKED_LIGHT, pulse, bloom_boost),         # u_bonfire (no campfires)
		Vector4(g0x, g0y, g1x, g1y),                                     # u_lights_a
		Vector4(PARKED_LIGHT, PARKED_LIGHT, 0.0, 0.0),                   # u_lights_b
	]
	for i in _atmo_names.size():
		atmo_shade_material.set_shader_parameter(_atmo_names[i], atmo_vals[i])
		atmo_add_material.set_shader_parameter(_atmo_names[i], atmo_vals[i])
	atmo_add_material.set_shader_parameter("u_mood_and_pass", Vector4(day, tw, night, 1.0))
	atmo_shade_rect.position = Vector2(left, top)
	atmo_shade_rect.size = Vector2(vis_w, vis_h)
	atmo_add_rect.position = Vector2(left, top)
	atmo_add_rect.size = Vector2(vis_w, vis_h)
	atmo_shade_rect.visible = grade_on > 0.5
	atmo_add_rect.visible = true

	# ---- HDR fireflies (above the additive pass, below HUD) ----
	var glow: float = clampf(night + tw * 0.55, 0.0, 1.0)
	var base_density: float = LMath.FIREFLY_DENSITY * firefly_weather_factor
	var show_ff: bool = active_fx and fx.fireflies and glow > 0.08 and base_density > 0.002
	if show_ff:
		_firefly_spots = _firefly_spots_for(cam, vis_w, vis_h, base_density)
	else:
		_firefly_spots = []
	fireflies_visible = show_ff
	if show_ff or _firefly_were_visible:
		_firefly_were_visible = show_ff
		firefly_item.queue_redraw()

	# ---- Camera view -> world conversion for vertex shaders' world_position ----
	# Overlay roots carry the camera transform, so MODEL_MATRIX*VERTEX is in view pixels;
	# every material whose shader reads world_position converts back with this uniform.
	var view_cam := Vector4(cam.x, cam.y, clampf(rig.smoothed_zoom, 0.25, 8.0), 0.0)
	for cam_mat in [shadow_material, cloud_overlay_material, atmo_shade_material, atmo_add_material]:
		if cam_mat != null:
			cam_mat.set_shader_parameter("u_view_cam", view_cam)

	# ---- Camera transform on the world-anchored overlay roots (world_position) ----
	if rig.has_method("apply_to"):
		rig.apply_to(relief_root, VIEW_CENTER)
		rig.apply_to(shadow_root, VIEW_CENTER)
		rig.apply_to(cloud_root, VIEW_CENTER)
		rig.apply_to(atmo_root, VIEW_CENTER)


func _apply_sky_materials(sun: Vector3, sun_vis: float, moon: Vector3, moon_vis: float,
		light: Vector3, lstr: float, cloud_params: Vector4, mood: Vector4,
		map_params: Vector4, map_origin: Vector4) -> void:
	var ct: float = sky.cloud_time
	sky_material.set_shader_parameter("u_time_and_mode", Vector4(ct, 0.0, float(LMath.SKY_TEX_W), float(LMath.SKY_TEX_H)))
	cloud_material.set_shader_parameter("u_time_and_mode", Vector4(ct, 1.0, float(LMath.CLOUD_TEX_W), float(LMath.CLOUD_TEX_H)))
	var sun4 := Vector4(sun.x, sun.y, sun.z, sun_vis)
	var moon4 := Vector4(moon.x, moon.y, moon.z, moon_vis)
	var light4 := Vector4(light.x, light.y, light.z, lstr)
	for mat in [sky_material, cloud_material]:
		mat.set_shader_parameter("u_sun_dir", sun4)
		mat.set_shader_parameter("u_moon_dir", moon4)
		mat.set_shader_parameter("u_light_dir", light4)
		mat.set_shader_parameter("u_cloud_params", cloud_params)
		mat.set_shader_parameter("u_mood", mood)
		mat.set_shader_parameter("u_map_params", map_params)
		mat.set_shader_parameter("u_map_origin", map_origin)


# ============================================================================
# Relief composite (relief.rs composite_relief_view)
# ============================================================================

func _tile_coord_range(origin: Vector2i, dims: Vector2i) -> Array:
	var tx0: int = int(floor(float(origin.x) / float(TILE_PX)))
	var tx1: int = int(floor(float(origin.x + dims.x - 1) / float(TILE_PX)))
	var ty0: int = int(floor(float(origin.y) / float(TILE_PX)))
	var ty1: int = int(floor(float(origin.y + dims.y - 1) / float(TILE_PX)))
	return [tx0, tx1, ty0, ty1]


## Cheap signature of the loaded relief tiles inside the view rect (key set + a few sample
## bytes per tile, so a re-baked tile with the same key still invalidates the composite).
func _tile_signature(origin: Vector2i, dims: Vector2i) -> int:
	var tile_relief: Dictionary = host.tile_relief
	var r: Array = _tile_coord_range(origin, dims)
	var sig: int = 17
	for ty in range(int(r[2]), int(r[3]) + 1):
		for tx in range(int(r[0]), int(r[1]) + 1):
			var key := Vector2i(tx, ty)
			if not tile_relief.has(key):
				continue
			sig = (sig * 131 + tx * 7919 + ty * 104729 + 1) & 0x7FFFFFFF
			var data: PackedByteArray = tile_relief[key]
			if data.size() == TILE_RELIEF_BYTES:
				sig = ((sig * 131) + int(data[0]) + (int(data[65536]) << 8)
					+ (int(data[131072]) << 16) + (int(data[262143]) << 24)) & 0x7FFFFFFF
			else:
				sig = (sig * 131 + 3) & 0x7FFFFFFF
	return sig


## Composite the visible cover rect from the loaded tiles' relief bytes (1 byte = world px).
func _compose_relief(origin: Vector2i, dims: Vector2i) -> void:
	var tile_relief: Dictionary = host.tile_relief
	relief_image.fill(Color(0, 0, 0, 0))
	var r: Array = _tile_coord_range(origin, dims)
	for ty in range(int(r[2]), int(r[3]) + 1):
		for tx in range(int(r[0]), int(r[1]) + 1):
			var data = tile_relief.get(Vector2i(tx, ty), null)
			if data == null:
				continue
			var bytes: PackedByteArray = data
			if bytes.size() != TILE_RELIEF_BYTES:
				continue
			var tile_x: int = tx * TILE_PX
			var tile_y: int = ty * TILE_PX
			var x0: int = maxi(origin.x, tile_x)
			var x1: int = mini(origin.x + dims.x, tile_x + TILE_PX)
			var y0: int = maxi(origin.y, tile_y)
			var y1: int = mini(origin.y + dims.y, tile_y + TILE_PX)
			if x0 >= x1 or y0 >= y1:
				continue
			var tile_img: Image = Image.create_from_data(TILE_PX, TILE_PX, false, Image.FORMAT_RGBA8, bytes)
			relief_image.blit_rect(tile_img, Rect2i(x0 - tile_x, y0 - tile_y, x1 - x0, y1 - y0),
				Vector2i(x0 - origin.x, y0 - origin.y))


# ============================================================================
# Sprite shadow mask interface / glow pools / fireflies
# ============================================================================

## Sprite shadow mask from world_visuals (`shadow_mask_texture()`), else the black fallback.
func _resolve_shadow_mask() -> Texture2D:
	var v = host.get("visuals")
	if v != null and v.has_method("shadow_mask_texture"):
		var t = v.shadow_mask_texture()
		if t != null and t is Texture2D:
			return t
	return _shadow_mask_fallback


func _item_is_glowcap(it) -> bool:
	if not (it is Dictionary):
		return false
	var d: Dictionary = it
	if d.has("emissive"):
		return bool(d["emissive"])
	if d.has("kind"):
		return int(d["kind"]) == PROP_KIND_GLOWCAP
	if d.has("src") and _glow_rects.has(d["src"]):
		return true
	return false


## Legacy fallback: map manifest Glowcap atlas rects (current world.gd prop items carry no kind).
func _ensure_glow_rects() -> void:
	if _glow_rects_built:
		return
	_glow_rects_built = true
	var entries = host.get("prop_entries")
	if not (entries is Dictionary):
		return
	for e in (entries as Dictionary).values():
		if not (e is Dictionary):
			continue
		var ed: Dictionary = e
		if int(ed.get("kind", -1)) != PROP_KIND_GLOWCAP:
			continue
		var rr: Array = ed.get("rect", [])
		if rr.size() != 4:
			continue
		_glow_rects[Rect2(float(rr[0]), float(rr[1]), float(rr[2]), float(rr[3]))] = true


## Up to two glowcap additive pools nearest the view centre, in view-local px (y down),
## mirroring sync_atmosphere_fx. Returns [[vx, vy, dist2], ...].
func _collect_glow_pools(left: float, top: float, vis_w: float, vis_h: float) -> Array:
	var out: Array = []
	var visuals = host.get("visuals")
	if visuals == null:
		return out
	var by_tile = visuals.props_by_tile
	if by_tile == null:
		return out
	var loaded: Dictionary = host.tiles
	for key in loaded:
		var items = by_tile.get(key)
		if items == null:
			continue
		for it in items:
			if not _item_is_glowcap(it):
				continue
			var vx: float = 0.0
			var vy: float = 0.0
			if it is Dictionary and (it as Dictionary).has("base_x") and (it as Dictionary).has("entry") \
					and ((it as Dictionary)["entry"] is Dictionary):
				var d: Dictionary = it
				var entry: Dictionary = d["entry"]
				var h: float = float(entry.get("height", 0.0))
				var bo: float = float(entry.get("base_offset_y", 0.0))
				vx = float(d["base_x"]) - left
				vy = float(d["base_y"]) + bo - h * 0.55 - top
			elif it is Dictionary and (it as Dictionary).has("dst"):
				var dst: Rect2 = (it as Dictionary)["dst"]
				vx = dst.position.x + dst.size.x * 0.5 - left
				vy = dst.position.y + dst.size.y - dst.size.y * 0.55 - top
			else:
				continue
			if vx >= -24.0 and vx <= vis_w + 24.0 and vy >= -24.0 and vy <= vis_h + 24.0:
				var dx: float = vx - vis_w * 0.5
				var dy: float = vy - vis_h * 0.5
				out.append([vx, vy, dx * dx + dy * dy])
	out.sort_custom(func(a, b): return float(a[2]) < float(b[2]))
	if out.size() > 2:
		out.resize(2)
	return out


func _firefly_affinity(cx: int, cy: int) -> float:
	var core = host.core
	if core == null or not core.has_method("biome_at"):
		return 1.0
	var seed_v: int = 0
	if core.has_method("seed"):
		seed_v = int(core.seed())
	if seed_v != _affinity_seed:
		_affinity_cache.clear()
		_affinity_seed = seed_v
	var key := Vector2i(cx, cy)
	if _affinity_cache.has(key):
		return float(_affinity_cache[key])
	var bx: float = (float(cx) + 0.5) * LMath.FIREFLY_CELL
	var by: float = (float(cy) + 0.5) * LMath.FIREFLY_CELL
	var a: float = LMath.firefly_affinity(int(core.biome_at(bx, by)))
	_affinity_cache[key] = a
	return a


## Deterministic world-anchored pool around the camera (sky.rs sync_fireflies).
func _firefly_spots_for(cam: Vector2, vis_w: float, vis_h: float, base_density: float) -> Array:
	var cell: float = LMath.FIREFLY_CELL
	var left: float = cam.x - vis_w * 0.5 - cell
	var right: float = cam.x + vis_w * 0.5 + cell
	var top: float = cam.y - vis_h * 0.5 - cell
	var bottom: float = cam.y + vis_h * 0.5 + cell
	var t: float = _elapsed
	var out: Array = []
	var cx0: int = int(floor(left / cell))
	var cx1: int = int(ceil(right / cell))
	var cy0: int = int(floor(top / cell))
	var cy1: int = int(ceil(bottom / cell))
	for cy in range(cy0, cy1 + 1):
		for cx in range(cx0, cx1 + 1):
			var affinity: float = _firefly_affinity(cx, cy)
			var density: float = minf(base_density * affinity, 0.62)
			var cand: Array = LMath.firefly_candidate(cx, cy, t, density)
			if cand.is_empty():
				continue
			var wx: float = float(cand[0])
			var sy: float = float(cand[1])
			if wx < left or wx > right or sy < top or sy > bottom:
				continue
			out.append(cand)
			if out.size() >= LMath.FIREFLY_POOL:
				return out
	return out


func _draw_fireflies() -> void:
	if _firefly_spots.is_empty() or firefly_item == null:
		return
	var t: float = _elapsed
	var glow: float = clampf(sky.night_factor() + sky.twilight_factor() * 0.55, 0.0, 1.0)
	for s in _firefly_spots:
		var c: Vector3 = LMath.firefly_linear_color(float(s[3]), float(s[2]), t, glow, firefly_weather_factor)
		# Vertex colours are treated as sRGB by the HDR 2D canvas; pre-encode so the linear
		# output equals Bevy's `Color::linear_rgb(3.65.., 2.75.., 0.65..) * intensity` (HDR).
		var col: Color = Color(c.x, c.y, c.z, 1.0).linear_to_srgb()
		col.a = 1.0
		firefly_item.draw_rect(Rect2(float(s[0]) - 1.0, float(s[1]) - 1.0, 2.0, 2.0), col)
