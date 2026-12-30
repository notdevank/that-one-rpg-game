extends Node2D
class_name WaterCanvas
## The water canvas: 480x270 full-rect ColorRect running `water_pixel.gdshader`
## (direct port of src/water_pixel.wesl) fed by the Rust `WaterCore` (WaterSim).
## Mirrors Bevy's WaterPixelMaterial + setup_water_scene + sync_water_shader_and_textures.

const VIEW_W: int = 480
const VIEW_H: int = 270
const SIM_W: int = 240
const SIM_H: int = 135

# WaterConfig::default() + constants (src/water.rs:2446-2556)
const PERSPECTIVE_Y_SCALE: float = 0.64
const WAVE_SLOPE_LIGHT_STRENGTH: float = 1.95
const CAUSTICS_STRENGTH: float = 1.0
const SHORE_FOAM_DEPTH: float = 0.042
const CREST_FOAM_THRESHOLD: float = 0.44
const SPARKLE_THRESHOLD: float = 0.36
const AMBIENT_SWELL_AMPLITUDE: float = 0.085
const WATERFALL_X: float = 314.0
const WATERFALL_TOP_Y: float = 18.0
const WATERFALL_BOT_Y: float = 57.0
const WATERFALL_HALF_W: float = 16.0

# Runtime toggles (Bevy WaterConfig bools; keys C / B / T).
var caustics_enabled: bool = true
var bayer_dither_enabled: bool = true
var ambient_enabled: bool = true

var rect: ColorRect
var shader_material: ShaderMaterial

var _scene_img: Image
var _meta_img: Image
var _flow_img: Image
var _world_img: Image
var _sim_img: Image
var _scene_tex: ImageTexture
var _meta_tex: ImageTexture
var _flow_tex: ImageTexture
var _world_tex: ImageTexture
var _sim_tex: ImageTexture

var _char_info: Vector4 = Vector4.ZERO
var _char_anim: Vector4 = Vector4.ZERO


func _ready() -> void:
	if rect == null:
		_build_material()


func _build_material() -> void:
	shader_material = ShaderMaterial.new()
	shader_material.shader = load("res://shaders/water_pixel.gdshader")
	rect = ColorRect.new()
	rect.name = "WaterRect"
	rect.position = Vector2.ZERO
	rect.size = Vector2(VIEW_W, VIEW_H)
	rect.color = Color.WHITE
	rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	rect.focus_mode = Control.FOCUS_NONE
	rect.material = shader_material
	add_child(rect)


## Build textures + uniforms from the core's current scene. Call once after construction
## and again (reload_scene) after `core.start()`/`core.switch_scene()`.
func bind_core(core) -> void:
	if rect == null:
		_build_material()
	_scene_img = _image_from(core.scene_rgba(), VIEW_W, VIEW_H)
	_meta_img = _image_from(core.meta_rgba(), VIEW_W, VIEW_H)
	_flow_img = _image_from(core.flow_rgba(), VIEW_W, VIEW_H)
	_world_img = _image_from(core.world_rgba(), VIEW_W, VIEW_H)
	_sim_img = _image_from(core.sim_rgba(), SIM_W, SIM_H)
	if _scene_tex == null:
		_scene_tex = ImageTexture.create_from_image(_scene_img)
		_meta_tex = ImageTexture.create_from_image(_meta_img)
		_flow_tex = ImageTexture.create_from_image(_flow_img)
		_world_tex = ImageTexture.create_from_image(_world_img)
		_sim_tex = ImageTexture.create_from_image(_sim_img)
	else:
		_scene_tex.update(_scene_img)
		_meta_tex.update(_meta_img)
		_flow_tex.update(_flow_img)
		_world_tex.update(_world_img)
		_sim_tex.update(_sim_img)
		shader_material.set_shader_parameter("scene_tex", _scene_tex)
		shader_material.set_shader_parameter("meta_tex", _meta_tex)
		shader_material.set_shader_parameter("flow_tex", _flow_tex)
		shader_material.set_shader_parameter("sim_tex", _sim_tex)
	shader_material.set_shader_parameter("world_tex", _world_tex)
	# Static uniforms for the scene.
	shader_material.set_shader_parameter("cenote_bounds", _vec4(core.cenote_bounds()))
	shader_material.set_shader_parameter("waterfall", Vector4(WATERFALL_X, WATERFALL_TOP_Y, WATERFALL_BOT_Y, WATERFALL_HALF_W))
	shader_material.set_shader_parameter("world_origin", Vector4.ZERO)


func _image_from(bytes: PackedByteArray, w: int, h: int) -> Image:
	return Image.create_from_data(w, h, false, Image.FORMAT_RGBA8, bytes)


func _vec4(a: PackedFloat32Array) -> Vector4:
	return Vector4(a[0], a[1], a[2], a[3])


## Per-tick texture + uniform sync. Mirrors `sync_water_shader_and_textures`
## (src/water.rs:10922-11013) plus the FixedUpdate-advanced sim state.
func update_frame(core, sky, world_fx_on: bool) -> void:
	# sim texture every frame
	_sim_img = Image.create_from_data(SIM_W, SIM_H, false, Image.FORMAT_RGBA8, core.pack_sim())
	_sim_tex.update(_sim_img)
	# flow texture only when the swash wetness / waterfall flow advanced
	var flow_bytes: PackedByteArray = core.pack_flow_if_dirty()
	if flow_bytes.size() == VIEW_W * VIEW_H * 4:
		_flow_img = Image.create_from_data(VIEW_W, VIEW_H, false, Image.FORMAT_RGBA8, flow_bytes)
		_flow_tex.update(_flow_img)

	var elapsed: float = core.elapsed()
	var sun: Vector3 = sky.sun_dir()
	shader_material.set_shader_parameter("u_time_and_params", Vector4(
		elapsed, PERSPECTIVE_Y_SCALE, WAVE_SLOPE_LIGHT_STRENGTH,
		1.0 if caustics_enabled else 0.0))
	shader_material.set_shader_parameter("u_visual_params", Vector4(
		SHORE_FOAM_DEPTH, CREST_FOAM_THRESHOLD, SPARKLE_THRESHOLD,
		1.0 if bayer_dither_enabled else 0.0))
	shader_material.set_shader_parameter("u_ambient_and_grid", Vector4(
		AMBIENT_SWELL_AMPLITUDE, 1.0 if ambient_enabled else 0.0, float(VIEW_W), float(VIEW_H)))
	shader_material.set_shader_parameter("u_cenote_bounds", _vec4(core.cenote_bounds()))
	shader_material.set_shader_parameter("u_waterfall", Vector4(WATERFALL_X, WATERFALL_TOP_Y, WATERFALL_BOT_Y, WATERFALL_HALF_W))
	shader_material.set_shader_parameter("u_char_info", _char_info)
	shader_material.set_shader_parameter("u_char_anim", _char_anim)
	shader_material.set_shader_parameter("u_sun_info", Vector4(sun.x, sun.y, sun.z, sky.sun_visibility()))
	shader_material.set_shader_parameter("u_flow_params", _vec4(core.flow_params()))
	shader_material.set_shader_parameter("u_sky_params", _vec4(core.sky_params()))
	shader_material.set_shader_parameter("u_sky_rot", Vector4(1.0, 0.0, 1.0 if world_fx_on else 0.0, 0.0))
	shader_material.set_shader_parameter("u_sky_mood", Vector4(
		sky.day_factor(), sky.twilight_factor(), sky.night_factor(), sky.cloud_coverage))
	shader_material.set_shader_parameter("u_sky_wind", Vector4(
		sky.cloud_wind.x, sky.cloud_wind.y, elapsed, sky.moon_visibility()))


## Character values written to the water shader (Bevy CharReflectionUniform):
##   char_info = (view_x, view_y, in_water ? 1 : 0, facing 0..3)
##   char_anim = (bob_px, walk_phase, jump_height, wade_depth)
func set_char(char_info: Vector4, char_anim: Vector4) -> void:
	_char_info = char_info
	_char_anim = char_anim


## World-FX input texture (480x270 RGBA8 data: height_px, gloss, kind_code, canopy_density).
func get_world_texture() -> ImageTexture:
	return _world_tex
