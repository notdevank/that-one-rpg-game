extends Node
class_name WorldFxLayer
## World-FX overlay (Bevy src/world_fx.rs + world_shader.wesl + world_shadow_mask.wesl).
## - Offscreen 480x270 shadow-mask SubViewport renders the heightfield silhouette mask.
## - Two overlay ColorRects share `world_shader.gdshader`; `u_fx_light.w` selects
##   pass 0 (surface: AO, wet/puddle reflections, form shading) or pass 1 (shadows, cloud
##   shadows, haze). The main scene adds `surface_rect` below sprites and `shadow_rect`
##   above sprites, mirroring Bevy z = 0.05 / 50.

const VIEW_W: int = 480
const VIEW_H: int = 270

# Defaults from `WorldFxConfig::default()` (src/world_fx.rs:225-238).
var enabled: bool = true
var shadow_strength: float = 0.58
var ao_strength: float = 0.24
var cloud_shadow_strength: float = 0.36
var haze_strength: float = 0.35
var wet_reflection_strength: float = 0.95
var sky_fill_strength: float = 0.60
var dapple_strength: float = 0.50

var surface_rect: ColorRect
var shadow_rect: ColorRect
var mask_viewport: SubViewport

var _surface_mat: ShaderMaterial
var _shadow_mat: ShaderMaterial
var _mask_mat: ShaderMaterial


func _ready() -> void:
	if surface_rect == null:
		build()


func build() -> void:
	var shader: Shader = load("res://shaders/world_shader.gdshader")
	_surface_mat = ShaderMaterial.new()
	_surface_mat.shader = shader
	_surface_mat.set_shader_parameter("u_fx_light", Vector4(wet_reflection_strength, sky_fill_strength, dapple_strength, 0.0))
	_shadow_mat = ShaderMaterial.new()
	_shadow_mat.shader = shader
	_shadow_mat.set_shader_parameter("u_fx_light", Vector4(wet_reflection_strength, sky_fill_strength, dapple_strength, 1.0))

	surface_rect = ColorRect.new()
	surface_rect.name = "WorldFxSurface"
	surface_rect.position = Vector2.ZERO
	surface_rect.size = Vector2(VIEW_W, VIEW_H)
	surface_rect.color = Color.WHITE
	surface_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	surface_rect.material = _surface_mat

	shadow_rect = ColorRect.new()
	shadow_rect.name = "WorldFxShadow"
	shadow_rect.position = Vector2.ZERO
	shadow_rect.size = Vector2(VIEW_W, VIEW_H)
	shadow_rect.color = Color.WHITE
	shadow_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	shadow_rect.material = _shadow_mat

	# Offscreen shadow-mask pass (480x270).
	mask_viewport = SubViewport.new()
	mask_viewport.size = Vector2i(VIEW_W, VIEW_H)
	mask_viewport.disable_3d = true
	mask_viewport.transparent_bg = false
	mask_viewport.handle_input_locally = false
	mask_viewport.gui_disable_input = true
	mask_viewport.msaa_2d = Viewport.MSAA_DISABLED
	mask_viewport.use_hdr_2d = false
	mask_viewport.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	add_child(mask_viewport)

	var mask_rect := ColorRect.new()
	mask_rect.position = Vector2.ZERO
	mask_rect.size = Vector2(VIEW_W, VIEW_H)
	mask_rect.color = Color.WHITE
	mask_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_mask_mat = ShaderMaterial.new()
	_mask_mat.shader = load("res://shaders/world_shadow_mask.gdshader")
	mask_rect.material = _mask_mat
	mask_viewport.add_child(mask_rect)
	apply_visibility()


func get_mask_texture() -> ViewportTexture:
	if mask_viewport == null:
		build()
	return mask_viewport.get_texture()


func apply_visibility() -> void:
	if surface_rect == null:
		build()
	surface_rect.visible = enabled
	shadow_rect.visible = enabled
	if mask_viewport != null:
		mask_viewport.render_target_update_mode = (
			SubViewport.UPDATE_ALWAYS if enabled else SubViewport.UPDATE_DISABLED
		)


## Push per-frame uniforms — mirrors `sync_world_fx_uniforms` (src/world_fx.rs:367-458).
## `player_info` = (view_x, view_y, body_height_px, foot_radius_px); (0,0,0,0) disables.
## `scene_kind`: 0 Cenote, 1 River, 2 Beach, 3 Pond, 4 Swamp, 5 Ocean.
func update(
	sky,
	elapsed: float,
	y_scale: float,
	scene_kind: int,
	player_info: Vector4,
	world_tex: Texture2D,
	sky_tex: Texture2D,
	cloud_shadow_tex: Texture2D,
) -> void:
	if surface_rect == null:
		build()
	var sun: Vector3 = sky.light_dir()
	var day: float = sky.light_strength()
	var night: float = sky.night_factor()
	var active: float = 1.0 if enabled else 0.0
	var time_screen := Vector4(elapsed, float(VIEW_W), float(VIEW_H), y_scale)
	var sun_dir := Vector4(sun.x, sun.y, sun.z, day)
	var sky_rot := Vector4(1.0, 0.0, active, night)
	# Pond/Swamp use their basin ellipse as the reflection fan; other scenes use the full view.
	var fx_bounds: Vector4
	match scene_kind:
		3:
			fx_bounds = Vector4(240.0, 152.0, 104.0, 48.0)
		4:
			fx_bounds = Vector4(240.0, 162.0, 152.0, 62.0)
		_:
			fx_bounds = Vector4(float(VIEW_W) * 0.5, float(VIEW_H) * 0.5, float(VIEW_W) * 0.5, float(VIEW_H) * 0.5)
	var fx_strength := Vector4(shadow_strength, ao_strength, cloud_shadow_strength, haze_strength)

	for pair in [[_surface_mat, 0.0], [_shadow_mat, 1.0]]:
		var mat: ShaderMaterial = pair[0]
		var pass_id: float = pair[1]
		mat.set_shader_parameter("world_tex", world_tex)
		mat.set_shader_parameter("sky_tex", sky_tex)
		mat.set_shader_parameter("cloud_shadow_tex", cloud_shadow_tex)
		mat.set_shader_parameter("shadow_mask_tex", get_mask_texture())
		mat.set_shader_parameter("u_time_and_screen", time_screen)
		mat.set_shader_parameter("u_sun_dir", sun_dir)
		mat.set_shader_parameter("u_sky_rot", sky_rot)
		mat.set_shader_parameter("u_pond_bounds", fx_bounds)
		mat.set_shader_parameter("u_fx_strength", fx_strength)
		mat.set_shader_parameter("u_fx_light", Vector4(wet_reflection_strength, sky_fill_strength, dapple_strength, pass_id))

	_mask_mat.set_shader_parameter("world_tex", world_tex)
	_mask_mat.set_shader_parameter("u_time_and_screen", time_screen)
	_mask_mat.set_shader_parameter("u_light_dir", sun_dir)
	_mask_mat.set_shader_parameter("u_params", Vector4(24.0, 0.0, 0.0, 0.0))
	_mask_mat.set_shader_parameter("u_player_info", player_info)
