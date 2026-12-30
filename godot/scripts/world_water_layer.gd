extends Node
class_name WorldWaterLayer
## Live open-world water overlay for the smooth-terrain world (Godot 4.8 port of Bevy's
## `src/smooth_terrain/water_world.rs` + `world_water.wesl` overlay). Pure GDScript +
## GDShader: no GDExtension.
##
## Wiring (lead, in world.gd):
##     var water = preload("res://scripts/world_water_layer.gd").new()
##     add_child(water)
##     water.setup(self)            # host = world.gd node (fields: core, rig, player, visuals, light)
##
## It creates a `CanvasLayer` (layer 1, above the terrain tiles on layer 0 and below the
## relief/shadow/props layers) holding one `ColorRect` with `shaders/world_water.gdshader`.
## The rect is placed/scaled so UV 0..1 spans the whole water view texture (world-aligned):
## at the smoothed zoom the rect is `view_w × view_h` world px, which always covers the
## 480×270 design view. Per frame it:
##   * computes the view size from `rig.coverage_zoom()` (Bevy `desired_view_extents`:
##     grows immediately when zooming out, shrinks when the zoom tween settles, min
##     480×270, even sizes) and the view origin `round(rig.snapped) - view/2`;
##   * asks `WorldWaterField` for the scene/meta/flow buffers (classification is cached and
##     only new strips are computed when the camera moves) and uploads the ImageTextures;
##   * steps the fixed 60 Hz water clock and the wake trail, updates all shader uniforms
##     (sky from `host.light`, character from `host.player`, weather hooks, wake trail);
##   * binds `scene_tex/meta_tex/flow_tex` (view-sized), `sim_tex` (half-res or the 1×1
##     calm texture while the PDE is idle), `sky_tex` (from `host.light.sky_texture()` or a
##     private 512×256 `sky_pass.gdshader` SubViewport fallback) and `cloud_tex`
##     (`host.visuals.reflection_texture()` when available, else a 1×1 transparent texture);
##   * hides the quad when no water/swash is in view (`field.has_water == false`).
##
## Public hooks: `set_weather_params(rain, snow, wind_x, wind_y)`,
## `set_sky_state(sky)`, `inject_ripple(view_x, view_y, radius_px, strength)`,
## `elapsed()`, `debug_state()`.

const VIEW_W: int = 480
const VIEW_H: int = 270
const VIEW_CENTER := Vector2(240.0, 135.0)
const FIXED_DT: float = 1.0 / 60.0
const MAX_WADE_DEPTH: float = 0.36
const WAKE_TRAIL_POINTS: int = 14
const WAKE_TRAIL_SPACING: float = 4.0
const WATER_CFG_Y_SCALE: float = 0.64
const WATER_CFG_SLOPE_LIGHT: float = 1.95
const WATER_CFG_CAUSTICS: float = 1.0
const WATER_CFG_SHORE_FOAM: float = 0.042
const WATER_CFG_CREST_FOAM: float = 0.44
const WATER_CFG_SPARKLE: float = 0.36
const WATER_CFG_AMBIENT: float = 0.085
const SHADER_WATER := "res://shaders/world_water.gdshader"
const SHADER_SKY := "res://shaders/sky_pass.gdshader"
const SkyStateScript := preload("res://scripts/sky_state.gd")

var host: Variant = null
var core: Variant = null
var rig: Variant = null
var player: Variant = null
var light: Variant = null
var visuals: Variant = null

## Layer nodes / material (exposed for tests + wiring).
var canvas_layer: CanvasLayer = null
var quad: ColorRect = null
var material: ShaderMaterial = null
## Water field (classification + view buffers) and GPU sim.
var field: WorldWaterField = null
var sim: WorldWaterSim = null

var _seed: int = -1
var _elapsed: float = 0.0
var _step_acc: float = 0.0
var _last_ticks: int = 0
var _view_meta_tex: ImageTexture = null
var _view_flow_tex: ImageTexture = null
var _view_scene_tex: ImageTexture = null
var _meta_img: Image = null
var _flow_img: Image = null
var _sim_tex: Texture2D = null
var _sky_tex: Texture2D = null
var _cloud_tex: Texture2D = null
var _fallback_cloud_tex: ImageTexture = null
var _own_sky: SkyState = null
var _own_sky_used: bool = false
var _sky_vp: SubViewport = null
var _sky_mat: ShaderMaterial = null
var _forced_sky: Variant = null
var _weather := Vector4(0.0, 0.0, 7.0, 2.5)
var _weather_set: bool = false
var _char_info := Vector4.ZERO
var _char_anim := Vector4.ZERO
var _trail: Array = []
var _trail_last_valid: bool = false
var _trail_last := Vector2.ZERO

# Stats.
var frames: int = 0
var texture_uploads: int = 0
var last_update_ms: float = 0.0
var last_wetness_ms: float = 0.0
var last_upload_ms: float = 0.0
var last_uniform_ms: float = 0.0


func setup(host_: Variant) -> void:
	host = host_
	core = null
	if host != null:
		var c: Variant = host.get("core")
		if c != null:
			core = c
		light = host.get("light")
		visuals = host.get("visuals")
	if field == null:
		field = WorldWaterField.new()
	field.setup(core, host)
	if sim == null:
		sim = WorldWaterSim.new()
	_build_nodes()


func _build_nodes() -> void:
	if canvas_layer != null:
		return
	canvas_layer = CanvasLayer.new()
	canvas_layer.name = "WaterLayer"
	canvas_layer.layer = 1
	add_child(canvas_layer)
	quad = ColorRect.new()
	quad.name = "WaterQuad"
	quad.color = Color.WHITE
	quad.position = Vector2.ZERO
	quad.size = Vector2(VIEW_W, VIEW_H)
	quad.mouse_filter = Control.MOUSE_FILTER_IGNORE
	quad.focus_mode = Control.FOCUS_NONE
	quad.visible = false
	material = ShaderMaterial.new()
	material.shader = load(SHADER_WATER)
	quad.material = material
	canvas_layer.add_child(quad)
	# 1×1 transparent fallback for `cloud_tex` (planar reflection target not present).
	var img := Image.create(1, 1, false, Image.FORMAT_RGBA8)
	img.set_pixel(0, 0, Color(0, 0, 0, 0))
	_fallback_cloud_tex = ImageTexture.create_from_image(img)
	_cloud_tex = _fallback_cloud_tex
	material.set_shader_parameter("cloud_tex", _fallback_cloud_tex)
	_set_initial_uniforms()


func _set_initial_uniforms() -> void:
	material.set_shader_parameter("u_time_and_params", Vector4(0.0, WATER_CFG_Y_SCALE, WATER_CFG_SLOPE_LIGHT, WATER_CFG_CAUSTICS))
	material.set_shader_parameter("u_visual_params", Vector4(WATER_CFG_SHORE_FOAM, WATER_CFG_CREST_FOAM, WATER_CFG_SPARKLE, 1.0))
	material.set_shader_parameter("u_ambient_and_grid", Vector4(WATER_CFG_AMBIENT, 1.0, float(VIEW_W), float(VIEW_H)))
	material.set_shader_parameter("u_cenote_bounds", Vector4(VIEW_W * 0.5, VIEW_H * 0.5, VIEW_W * 0.5, VIEW_H * 0.5))
	material.set_shader_parameter("u_waterfall", Vector4.ZERO)
	material.set_shader_parameter("u_char_info", Vector4.ZERO)
	material.set_shader_parameter("u_char_anim", Vector4.ZERO)
	material.set_shader_parameter("u_sun_info", Vector4(0.0, 1.0, 0.0, 1.0))
	material.set_shader_parameter("u_flow_params", Vector4(6.0, 32.0, 0.85, 0.0))
	material.set_shader_parameter("u_sky_params", Vector4(1.0, 0.62, 0.55, 1.0))
	material.set_shader_parameter("u_sky_rot", Vector4(1.0, 0.0, 1.0, 0.0))
	material.set_shader_parameter("u_sky_mood", Vector4(1.0, 0.0, 0.0, 0.53))
	material.set_shader_parameter("u_sky_wind", Vector4(7.0, 2.5, 0.0, 0.0))
	material.set_shader_parameter("u_world_origin", Vector4.ZERO)
	material.set_shader_parameter("weather_params", Vector4(0.0, 0.0, 7.0, 2.5))
	var wake := PackedVector4Array()
	wake.resize(WAKE_TRAIL_POINTS)
	material.set_shader_parameter("wake_trail_points", wake)


func _process(delta: float) -> void:
	if host == null:
		return
	if core == null:
		core = host.get("core")
		if core == null:
			return
	var t0: int = Time.get_ticks_usec()
	rig = host.get("rig")
	if rig == null:
		return
	player = host.get("player")
	light = host.get("light")
	visuals = host.get("visuals")
	frames += 1
	var dt: float = clampf(delta, 0.0, 0.1)
	# Seed change: drop cached classification/tiles.
	var s: int = int(core.seed()) if core.has_method("seed") else 0
	if s != _seed:
		_seed = s
		field.reset_for_seed(s)
		_trail.clear()
		_trail_last_valid = false
	# View rect from the camera coverage zoom (Bevy desired_view_extents).
	var aspect: float = float(VIEW_W) / float(VIEW_H)
	var cov_zoom: float = _coverage_zoom()
	var ext: Vector2i = WorldWaterField.desired_view_extents(aspect, cov_zoom)
	var snapped: Vector2 = _snapped()
	var ox: int = int(round(snapped.x)) - ext.x / 2
	var oy: int = int(round(snapped.y)) - ext.y / 2
	var upd: Dictionary = field.update(ox, oy, ext.x, ext.y)
	var vw: int = field.view_w
	var vh: int = field.view_h
	if bool(upd.get("resized", false)):
		_rebuild_textures(vw, vh)
	# Fixed 60 Hz stepped water clock (Bevy `WorldWater::update`: sim.elapsed).
	_step_clock(dt)
	# Explorer state.
	var ps: Dictionary = _player_state()
	var ex_vx: float = float(ps["px"]) - float(ox)
	var ex_vy: float = float(ps["screen_y"]) - float(oy)
	var wade_depth: float = field.wade_depth_at_view(ex_vx, ex_vy) if field.has_water else 0.0
	var in_water: bool = wade_depth > 0.02
	# Live beach-sand wetness (round-robin CPU update; only when swash sand exists).
	if field.swash_count > 0:
		var wade: Variant = null
		if in_water and wade_depth < MAX_WADE_DEPTH:
			wade = Vector3(ex_vx, ex_vy, wade_depth)
		var tw: int = Time.get_ticks_usec()
		if field.update_wetness(dt, _elapsed, wade):
			field.flow_dirty = true
		last_wetness_ms = float(Time.get_ticks_usec() - tw) / 1000.0
	_upload_dirty()
	# Wake trail + character uniforms.
	_update_trail(ps, in_water, wade_depth)
	var char_depth: float = float(ps["depth"])
	_char_info = Vector4(ex_vx, ex_vy, 1.0 if char_depth > 0.02 else 0.0, float(int(ps["facing"])))
	_char_anim = Vector4(1.0 if bool(ps["moving"]) else 0.0, float(ps["phase"]), float(ps["lift"]), char_depth)
	# GPU water PDE (idle unless something injected).
	sim.advance(_last_ticks, dt)
	var st: Texture2D = sim.sim_texture()
	if st != _sim_tex:
		_sim_tex = st
		material.set_shader_parameter("sim_tex", st)
	# Quad placement: view texture rect at the smoothed zoom (always covers 480×270).
	var zoom: float = _smoothed_zoom()
	var qsize := Vector2(float(vw), float(vh)) * zoom
	quad.size = qsize
	quad.position = VIEW_CENTER - qsize * 0.5
	quad.visible = field.has_water
	# Sky / reflection / weather / uniforms.
	_sync_sky(dt)
	_sync_cloud_texture()
	_update_uniforms(ox, oy, vw, vh, ps)
	last_uniform_ms = float(Time.get_ticks_usec() - t0) / 1000.0
	last_update_ms = last_uniform_ms


func _step_clock(dt: float) -> void:
	_step_acc += dt
	var ticks: int = 0
	while _step_acc >= FIXED_DT and ticks < 4:
		_step_acc -= FIXED_DT
		ticks += 1
	if ticks == 4 and _step_acc > FIXED_DT:
		_step_acc = FIXED_DT
	if ticks > 0:
		_elapsed += float(ticks) * FIXED_DT
	_last_ticks = ticks


func _coverage_zoom() -> float:
	if rig == null:
		return 1.0
	if rig.has_method("coverage_zoom"):
		return float(rig.coverage_zoom())
	var cz: Variant = rig.get("cover_zoom")
	if cz != null:
		return clampf(float(cz), 0.5, 2.0)
	return _smoothed_zoom()


func _smoothed_zoom() -> float:
	if rig == null:
		return 1.0
	var z: Variant = rig.get("smoothed_zoom")
	if z != null:
		return clampf(float(z), 0.5, 2.0)
	return 1.0


func _snapped() -> Vector2:
	if rig == null:
		return Vector2.ZERO
	var sn: Variant = rig.get("snapped")
	if sn is Vector2:
		return sn
	return Vector2.ZERO


# ---------------------------------------------------------------------------------------
# Textures
# ---------------------------------------------------------------------------------------

func _rebuild_textures(vw: int, vh: int) -> void:
	if vw <= 0 or vh <= 0:
		return
	_meta_img = Image.create(vw, vh, false, Image.FORMAT_RGBA8)
	_meta_img.fill(Color8(255, 0, 0, 0))
	_flow_img = Image.create(vw, vh, false, Image.FORMAT_RGBA8)
	_flow_img.fill(Color8(128, 128, 0, 0))
	_view_meta_tex = ImageTexture.create_from_image(_meta_img)
	_view_flow_tex = ImageTexture.create_from_image(_flow_img)
	_view_scene_tex = ImageTexture.create_from_image(field.scene_img)
	material.set_shader_parameter("scene_tex", _view_scene_tex)
	material.set_shader_parameter("meta_tex", _view_meta_tex)
	material.set_shader_parameter("flow_tex", _view_flow_tex)
	field.meta_dirty = true
	field.flow_dirty = true
	field.scene_dirty = true
	sim.configure(self, vw, vh, _view_meta_tex, _view_flow_tex)
	_sim_tex = null
	_upload_dirty()


func _upload_dirty() -> void:
	if field == null or _meta_img == null or field.view_w <= 0:
		return
	var t0: int = Time.get_ticks_usec()
	var vw: int = field.view_w
	var vh: int = field.view_h
	if _meta_img.get_width() != vw or _meta_img.get_height() != vh:
		return
	if field.meta_dirty:
		_meta_img.set_data(vw, vh, false, Image.FORMAT_RGBA8, field.meta.to_byte_array())
		_view_meta_tex.update(_meta_img)
		field.meta_dirty = false
		texture_uploads += 1
	if field.flow_dirty:
		_flow_img.set_data(vw, vh, false, Image.FORMAT_RGBA8, field.flow.to_byte_array())
		_view_flow_tex.update(_flow_img)
		field.flow_dirty = false
		texture_uploads += 1
	if field.scene_dirty:
		_view_scene_tex.update(field.scene_img)
		field.scene_dirty = false
		texture_uploads += 1
	last_upload_ms = float(Time.get_ticks_usec() - t0) / 1000.0


func _sync_cloud_texture() -> void:
	var tex: Texture2D = _fallback_cloud_tex
	if visuals != null and visuals.has_method("reflection_texture"):
		var t: Variant = visuals.reflection_texture()
		if t is Texture2D:
			tex = t
	if tex != _cloud_tex:
		_cloud_tex = tex
		material.set_shader_parameter("cloud_tex", tex)


# ---------------------------------------------------------------------------------------
# Sky (host.light owns the SkyState + equirect sky texture; private fallback otherwise)
# ---------------------------------------------------------------------------------------

func _get_sky() -> Variant:
	if _forced_sky != null:
		return _forced_sky
	if light != null:
		if light.has_method("sky_state"):
			var s: Variant = light.sky_state()
			if s != null:
				return s
		var s2: Variant = light.get("sky")
		if s2 != null:
			return s2
	if _own_sky == null:
		_own_sky = SkyStateScript.new()
	_own_sky_used = true
	return _own_sky


func _sync_sky(dt: float) -> void:
	_own_sky_used = false
	var sky: Variant = _get_sky()
	if sky == null:
		return
	if _own_sky_used and _own_sky != null:
		_own_sky.advance(dt)
	var tex: Texture2D = null
	if light != null and light.has_method("sky_texture"):
		var t: Variant = light.sky_texture()
		if t is Texture2D:
			tex = t
	if tex == null:
		tex = _ensure_own_sky_texture(sky)
	if tex != null and tex != _sky_tex:
		_sky_tex = tex
		material.set_shader_parameter("sky_tex", tex)


func _ensure_own_sky_texture(sky: Variant) -> Texture2D:
	if _sky_vp == null:
		_sky_vp = SubViewport.new()
		_sky_vp.name = "WaterSkyFallback"
		_sky_vp.size = Vector2i(512, 256)
		_sky_vp.disable_3d = true
		_sky_vp.transparent_bg = false
		_sky_vp.handle_input_locally = false
		_sky_vp.gui_disable_input = true
		_sky_vp.msaa_2d = Viewport.MSAA_DISABLED
		_sky_vp.use_hdr_2d = false
		_sky_vp.render_target_update_mode = SubViewport.UPDATE_ALWAYS
		add_child(_sky_vp)
		var rect := ColorRect.new()
		rect.name = "SkyRect"
		rect.position = Vector2.ZERO
		rect.size = Vector2(512, 256)
		rect.color = Color.WHITE
		rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
		rect.focus_mode = Control.FOCUS_NONE
		_sky_mat = ShaderMaterial.new()
		_sky_mat.shader = load(SHADER_SKY)
		_sky_mat.set_shader_parameter("u_time_and_mode", Vector4(0.0, 0.0, 512.0, 256.0))
		rect.material = _sky_mat
		_sky_vp.add_child(rect)
		var ph := Image.create(1, 1, false, Image.FORMAT_RGBA8)
		ph.fill(Color(0, 0, 0, 0))
		_sky_mat.set_shader_parameter("cloud_tex", ImageTexture.create_from_image(ph))
	if _sky_mat != null and sky != null:
		# Mirrors sky_layer.gd: mode 0 equirect sky uniforms.
		var sun: Vector3 = sky.sun_dir()
		var moon: Vector3 = sky.moon_dir()
		var ldir: Vector3 = sky.light_dir()
		_sky_mat.set_shader_parameter("u_time_and_mode", Vector4(float(sky.cloud_time), 0.0, 512.0, 256.0))
		_sky_mat.set_shader_parameter("u_sun_dir", Vector4(sun.x, sun.y, sun.z, float(sky.sun_visibility())))
		_sky_mat.set_shader_parameter("u_moon_dir", Vector4(moon.x, moon.y, moon.z, float(sky.moon_visibility())))
		_sky_mat.set_shader_parameter("u_light_dir", Vector4(ldir.x, ldir.y, ldir.z, float(sky.light_strength())))
		_sky_mat.set_shader_parameter("u_cloud_params", Vector4(float(sky.cloud_coverage), 1.0, float(sky.cloud_wind.x), float(sky.cloud_wind.y)))
		_sky_mat.set_shader_parameter("u_mood", Vector4(float(sky.day_factor()), float(sky.twilight_factor()), float(sky.night_factor()), 0.0))
		_sky_mat.set_shader_parameter("u_map_params", Vector4(float(VIEW_W), float(VIEW_H), WATER_CFG_Y_SCALE, 0.0))
		_sky_mat.set_shader_parameter("u_map_origin", Vector4.ZERO)
	return _sky_vp.get_texture()


# ---------------------------------------------------------------------------------------
# Player state, wake trail, uniforms
# ---------------------------------------------------------------------------------------

func _player_state() -> Dictionary:
	var out := {
		"px": 0.0, "py": 0.0, "pz": 0.0, "screen_y": 0.0, "lift": 0.0,
		"posture": 0, "depth": 0.0, "moving": false, "wading": false, "swimming": false,
		"facing": 0, "phase": 0.0, "ok": false,
	}
	if player == null:
		return out
	var gp := Vector3.ZERO
	if player.has_method("ground_pose"):
		gp = player.ground_pose()
	else:
		var pos: Variant = player.get("pos")
		if pos is Vector2:
			gp = Vector3(pos.x, pos.y, 0.0)
	var pz: float = 0.0
	if core != null and core.has_method("height_at"):
		pz = float(core.height_at(gp.x, gp.y))
	var posture: int = int(player.get("posture")) if player.get("posture") != null else 0
	var in_water_posture: bool = posture >= 1
	var depth: float = 0.0
	if in_water_posture and player.get("water_depth") != null:
		depth = float(player.water_depth)
	var moving: bool = bool(player.get("moving")) if player.get("moving") != null else false
	var wading: bool = bool(player.get("wading")) if player.get("wading") != null else false
	var swimming: bool = bool(player.get("swimming")) if player.get("swimming") != null else false
	var facing: int = int(player.get("facing")) if player.get("facing") != null else 0
	var phase: float = 0.0
	var anim: Variant = player.get("anim")
	if anim != null:
		if swimming and anim.has_method("swim_phase_rad"):
			phase = float(anim.swim_phase_rad())
		elif anim.has_method("stride_phase_rad"):
			phase = float(anim.stride_phase_rad())
	out["px"] = gp.x
	out["py"] = gp.y
	out["pz"] = pz
	out["screen_y"] = gp.y - pz
	out["lift"] = gp.z
	out["posture"] = posture
	out["depth"] = depth
	out["moving"] = moving
	out["wading"] = wading
	out["swimming"] = swimming
	out["facing"] = facing
	out["phase"] = phase
	out["ok"] = true
	return out


func _update_trail(ps: Dictionary, in_water: bool, wade_depth: float) -> void:
	var grounded_in_water: bool = in_water and (bool(ps["wading"]) or bool(ps["swimming"]))
	var moving_in_water: bool = grounded_in_water and bool(ps["moving"])
	if moving_in_water:
		var swim: bool = bool(ps["swimming"])
		var depth_frac: float = clampf(wade_depth / MAX_WADE_DEPTH, 0.0, 1.0)
		var strength: float = 0.72 if swim else 0.36 + 0.46 * depth_frac
		strength = clampf(strength, 0.05, 1.0)
		var life: float = 1.30 if swim else 0.85 + 0.30 * depth_frac
		var fx: float = float(ps["px"])
		var fy: float = float(ps["screen_y"])
		var far: bool = true
		if _trail_last_valid:
			var dx: float = fx - _trail_last.x
			var dy: float = (fy - _trail_last.y) * 1.55
			far = dx * dx + dy * dy >= WAKE_TRAIL_SPACING * WAKE_TRAIL_SPACING
		if far:
			_trail_last_valid = true
			_trail_last = Vector2(fx, fy)
			_trail.append({"x": fx, "y": fy, "born": _elapsed, "life": maxf(life, 0.1), "strength": strength})
			if _trail.size() > WAKE_TRAIL_POINTS:
				_trail = _trail.slice(_trail.size() - WAKE_TRAIL_POINTS)
	else:
		_trail_last_valid = false
	# Age out expired points.
	var kept: Array = []
	for t in _trail:
		if _elapsed - float(t["born"]) < float(t["life"]):
			kept.append(t)
	_trail = kept


func _update_uniforms(ox: int, oy: int, vw: int, vh: int, ps: Dictionary) -> void:
	var t0: int = Time.get_ticks_usec()
	material.set_shader_parameter("u_time_and_params", Vector4(_elapsed, WATER_CFG_Y_SCALE, WATER_CFG_SLOPE_LIGHT, WATER_CFG_CAUSTICS))
	material.set_shader_parameter("u_visual_params", Vector4(WATER_CFG_SHORE_FOAM, WATER_CFG_CREST_FOAM, WATER_CFG_SPARKLE, 1.0))
	material.set_shader_parameter("u_ambient_and_grid", Vector4(WATER_CFG_AMBIENT, 1.0, float(vw), float(vh)))
	material.set_shader_parameter("u_cenote_bounds", Vector4(float(vw) * 0.5, float(vh) * 0.5, float(vw) * 0.5, float(vh) * 0.5))
	material.set_shader_parameter("u_waterfall", Vector4.ZERO)
	material.set_shader_parameter("u_char_info", _char_info)
	material.set_shader_parameter("u_char_anim", _char_anim)
	var flow_w: float = float(_seed & 0x3FF)
	material.set_shader_parameter("u_flow_params", Vector4(6.0, 32.0, 0.85, flow_w))
	material.set_shader_parameter("u_sky_params", Vector4(1.0, 0.62, 0.55, 1.0))
	material.set_shader_parameter("u_sky_rot", Vector4(1.0, 0.0, 1.0, 0.0))
	material.set_shader_parameter("u_world_origin", Vector4(float(ox), float(oy), 0.0, 0.0))
	var sky: Variant = _forced_sky if _forced_sky != null else _get_sky()
	if sky != null:
		var sun: Vector3 = sky.sun_dir()
		var wind: Vector2 = sky.cloud_wind
		material.set_shader_parameter("u_sun_info", Vector4(sun.x, sun.y, sun.z, float(sky.sun_visibility())))
		material.set_shader_parameter("u_sky_mood", Vector4(float(sky.day_factor()), float(sky.twilight_factor()), float(sky.night_factor()), float(sky.cloud_coverage)))
		material.set_shader_parameter("u_sky_wind", Vector4(wind.x, wind.y, float(sky.cloud_time), float(sky.moon_visibility())))
		if not _weather_set:
			_weather = Vector4(0.0, 0.0, wind.x, wind.y)
	material.set_shader_parameter("weather_params", _weather)
	# Wake trail slots (world screen coords, age 0..1, strength; empty slots zero).
	var wake := PackedVector4Array()
	wake.resize(WAKE_TRAIL_POINTS)
	for i in range(_trail.size()):
		var t: Dictionary = _trail[i]
		var age: float = clampf((_elapsed - float(t["born"])) / maxf(float(t["life"]), 0.1), 0.0, 1.0)
		wake[i] = Vector4(float(t["x"]), float(t["y"]), age, float(t["strength"]))
	material.set_shader_parameter("wake_trail_points", wake)
	last_uniform_ms = float(Time.get_ticks_usec() - t0) / 1000.0


# ---------------------------------------------------------------------------------------
# Public hooks / debug API
# ---------------------------------------------------------------------------------------

## Weather parameters for the water shader (`weather_params` uniform): rain 0..1, snow 0..1,
## wind x/y. Call every frame while a weather system is active; otherwise the layer
## mirrors Bevy's fallback (rain=0, snow=0, wind = sky cloud wind).
func set_weather_params(rain: float, snow: float, wind_x: float, wind_y: float) -> void:
	_weather = Vector4(clampf(rain, 0.0, 1.0), clampf(snow, 0.0, 1.0), wind_x, wind_y)
	_weather_set = true


## Explicitly use `sky` (a SkyState) instead of `host.light.sky_state()`.
func set_sky_state(sky: Variant) -> void:
	_forced_sky = sky


## Inject a radial disturbance into the water PDE (view px centre/radius, Bevy
## `inject_disturbance_view` strength). Activates the GPU sim until it settles.
func inject_ripple(view_x: float, view_y: float, radius_px: float, strength: float) -> void:
	if sim == null:
		return
	if _meta_img == null:
		return
	sim.inject_view(view_x, view_y, radius_px, strength)


## Current water clock (`u_time_and_params.x`).
func elapsed() -> float:
	return _elapsed


func view_origin() -> Vector2i:
	return field.origin if field != null else Vector2i.ZERO


func view_size() -> Vector2i:
	return Vector2i(field.view_w, field.view_h) if field != null else Vector2i.ZERO


func has_water() -> bool:
	return field != null and field.has_water


## Snapshot for tests / HUD.
func debug_state() -> Dictionary:
	return {
		"provider": field.provider if field != null else "none",
		"view_w": field.view_w if field != null else 0,
		"view_h": field.view_h if field != null else 0,
		"origin_x": field.origin.x if field != null else 0,
		"origin_y": field.origin.y if field != null else 0,
		"has_water": field.has_water if field != null else false,
		"water_count": field.water_count if field != null else 0,
		"swash_count": field.swash_count if field != null else 0,
		"step": field.step if field != null else 0,
		"elapsed": _elapsed,
		"frames": frames,
		"texture_uploads": texture_uploads,
		"sim_active": sim.active if sim != null else false,
		"quad_visible": quad.visible if quad != null else false,
		"quad_rect": Rect2(quad.position, quad.size) if quad != null else Rect2(),
		"wake_points": _trail.size(),
		"last_update_ms": last_update_ms,
		"last_wetness_ms": last_wetness_ms,
		"last_upload_ms": last_upload_ms,
		"last_uniform_ms": last_uniform_ms,
		"sky_fallback": light == null or not light.has_method("sky_texture"),
		"field_full_rebuilds": field.full_rebuilds if field != null else 0,
		"field_strip_updates": field.strip_updates if field != null else 0,
		"field_last_update_ms": field.last_update_ms if field != null else 0.0,
	}
