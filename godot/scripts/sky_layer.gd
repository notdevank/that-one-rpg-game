extends Node
class_name SkyLayer
## Offscreen sky + cloud-shadow passes (Bevy src/sky_pass.rs equivalent).
## Two SubViewports render the ported `sky_pass.gdshader`:
##   - sky_pass_vp  : 512x256 equirect sky (mode 0), sampled by water/world reflections
##   - cloud_shadow_vp : 480x270 cloud-shadow map (mode 1), sampled by the world-FX shadow pass
## Textures are linear data (no source_color), matching Bevy's Rgba8Unorm targets.

const SKY_W: int = 512
const SKY_H: int = 256
const VIEW_W: int = 480
const VIEW_H: int = 270

var sky_viewport: SubViewport
var cloud_viewport: SubViewport
var _sky_mat: ShaderMaterial
var _cloud_mat: ShaderMaterial


func _ready() -> void:
	if sky_viewport == null:
		_build()


func _make_viewport(w: int, h: int, mode: float, mat_out: Array) -> SubViewport:
	var vp := SubViewport.new()
	vp.size = Vector2i(w, h)
	vp.disable_3d = true
	vp.transparent_bg = false
	vp.handle_input_locally = false
	vp.gui_disable_input = true
	vp.msaa_2d = Viewport.MSAA_DISABLED
	vp.use_hdr_2d = false  # Bevy sky target is 8-bit linear; kept Linear (no source_color in consumers)
	vp.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	add_child(vp)

	var rect := ColorRect.new()
	rect.position = Vector2.ZERO
	rect.size = Vector2(w, h)
	rect.color = Color.WHITE
	rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	rect.focus_mode = Control.FOCUS_NONE
	rect.set_anchors_preset(Control.PRESET_TOP_LEFT)
	var mat := ShaderMaterial.new()
	mat.shader = load("res://shaders/sky_pass.gdshader")
	mat.set_shader_parameter("u_time_and_mode", Vector4(0.0, mode, float(w), float(h)))
	rect.material = mat
	vp.add_child(rect)
	mat_out.append(mat)
	return vp


func _build() -> void:
	var mats: Array = []
	sky_viewport = _make_viewport(SKY_W, SKY_H, 0.0, mats)
	_sky_mat = mats[0]
	mats.clear()
	cloud_viewport = _make_viewport(VIEW_W, VIEW_H, 1.0, mats)
	_cloud_mat = mats[0]

	# cloud_tex sampler exists in the shader interface (unused in the body). Bind a tiny
	# transparent 1x1 so the sampler is never unset.
	var img := Image.create(1, 1, false, Image.FORMAT_RGBA8)
	img.fill(Color(0, 0, 0, 0))
	var placeholder := ImageTexture.create_from_image(img)
	_sky_mat.set_shader_parameter("cloud_tex", placeholder)


func get_sky_texture() -> ViewportTexture:
	if sky_viewport == null:
		_build()
	return sky_viewport.get_texture()


func get_cloud_shadow_texture() -> ViewportTexture:
	if cloud_viewport == null:
		_build()
	return cloud_viewport.get_texture()


## Push the day/night state into both passes — mirrors `sync_sky_pass_uniforms`
## (src/sky_pass.rs:379-414). `cloud_t` is the simulation clock (`WaterCore.elapsed()`).
func update(sky, cloud_t: float, y_scale: float) -> void:
	if sky_viewport == null:
		_build()
	var sun: Vector3 = sky.sun_dir()
	var moon: Vector3 = sky.moon_dir()
	var light: Vector3 = sky.light_dir()
	var ys: float = clampf(y_scale, 0.35, 1.0)
	var sun_vis: float = sky.sun_visibility()
	var moon_vis: float = sky.moon_visibility()
	var light_strength: float = sky.light_strength()
	var mood := Vector4(sky.day_factor(), sky.twilight_factor(), sky.night_factor(), 0.0)
	var cloud_params := Vector4(sky.cloud_coverage, 1.0, sky.cloud_wind.x, sky.cloud_wind.y)
	var map_params := Vector4(float(VIEW_W), float(VIEW_H), ys, 0.0)
	for entry in [[_sky_mat, 0.0, float(SKY_W), float(SKY_H)], [_cloud_mat, 1.0, float(VIEW_W), float(VIEW_H)]]:
		var mat: ShaderMaterial = entry[0]
		mat.set_shader_parameter("u_time_and_mode", Vector4(cloud_t, entry[1], entry[2], entry[3]))
		mat.set_shader_parameter("u_sun_dir", Vector4(sun.x, sun.y, sun.z, sun_vis))
		mat.set_shader_parameter("u_moon_dir", Vector4(moon.x, moon.y, moon.z, moon_vis))
		mat.set_shader_parameter("u_light_dir", Vector4(light.x, light.y, light.z, light_strength))
		mat.set_shader_parameter("u_cloud_params", cloud_params)
		mat.set_shader_parameter("u_mood", mood)
		mat.set_shader_parameter("u_map_params", map_params)
		mat.set_shader_parameter("u_map_origin", Vector4(0.0, 0.0, 0.0, 0.0))
