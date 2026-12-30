extends SceneTree
## Headless compile check for the eighteen ported shaders (Godot 4.8):
## the five water/fixed-scene shaders plus the thirteen smooth_terrain world overlays.
##
##     godot --headless --path godot --script tests/check_shaders.gd
##
## Godot prints "SHADER ERROR: ..." to the log when a shader fails to compile, but
## `load()` still returns a Shader object and script code cannot catch the engine error.
## A failed compile leaves the shader with no usable uniforms, so this check forces the
## compile (`get_shader_uniform_list()`) and compares the resulting uniform interface
## (names, order and types) against the expected list below. Any mismatch, missing file
## or load failure is reported on stderr and exits with code 1. CI should *also* grep the
## log for "SHADER ERROR" / "Shader compilation failed" because the engine only prints
## compile diagnostics to stdout/stderr, not to script.
##
## The expected lists double as the GDScript-facing API of the shaders: the names here are
## exactly the strings passed to `ShaderMaterial.set_shader_parameter(name, value)`.
## Uniform map documentation: docs/research/02b-shader-port-notes.md (five original)
## and docs/research/09c-world-shaders.md (thirteen world/smooth_terrain overlays).
##
## Regenerate the .gdshader files after editing the .wesl sources with:
##     python3 godot/tools/wesl_to_gdshader.py --all

const EXPECTED := {
	# 14 vec4 uniforms (src/water.rs WaterUniforms, same order) + 6 sampler2D
	"water_pixel": [
		["u_time_and_params", TYPE_VECTOR4],
		["u_visual_params", TYPE_VECTOR4],
		["u_ambient_and_grid", TYPE_VECTOR4],
		["u_cenote_bounds", TYPE_VECTOR4],
		["u_waterfall", TYPE_VECTOR4],
		["u_char_info", TYPE_VECTOR4],
		["u_char_anim", TYPE_VECTOR4],
		["u_sun_info", TYPE_VECTOR4],
		["u_flow_params", TYPE_VECTOR4],
		["u_sky_params", TYPE_VECTOR4],
		["u_sky_rot", TYPE_VECTOR4],
		["u_sky_mood", TYPE_VECTOR4],
		["u_sky_wind", TYPE_VECTOR4],
		["u_world_origin", TYPE_VECTOR4],
		["scene_tex", TYPE_OBJECT],
		["meta_tex", TYPE_OBJECT],
		["sim_tex", TYPE_OBJECT],
		["flow_tex", TYPE_OBJECT],
		["sky_tex", TYPE_OBJECT],
		["cloud_tex", TYPE_OBJECT],
	],
	# 8 vec4 uniforms (src/sky_pass.rs SkyPassUniforms) + legacy cloud_tex binding
	"sky_pass": [
		["u_time_and_mode", TYPE_VECTOR4],
		["u_sun_dir", TYPE_VECTOR4],
		["u_moon_dir", TYPE_VECTOR4],
		["u_light_dir", TYPE_VECTOR4],
		["u_cloud_params", TYPE_VECTOR4],
		["u_mood", TYPE_VECTOR4],
		["u_map_params", TYPE_VECTOR4],
		["u_map_origin", TYPE_VECTOR4],
		["cloud_tex", TYPE_OBJECT],
	],
	# 6 vec4 uniforms (src/world_fx.rs WorldFxUniforms) + 4 sampler2D
	"world_shader": [
		["u_time_and_screen", TYPE_VECTOR4],
		["u_sun_dir", TYPE_VECTOR4],
		["u_sky_rot", TYPE_VECTOR4],
		["u_pond_bounds", TYPE_VECTOR4],
		["u_fx_strength", TYPE_VECTOR4],
		["u_fx_light", TYPE_VECTOR4],
		["world_tex", TYPE_OBJECT],
		["sky_tex", TYPE_OBJECT],
		["cloud_shadow_tex", TYPE_OBJECT],
		["shadow_mask_tex", TYPE_OBJECT],
	],
	# 4 vec4 uniforms (src/world_fx.rs WorldShadowMaskUniforms) + world_tex
	"world_shadow_mask": [
		["u_time_and_screen", TYPE_VECTOR4],
		["u_light_dir", TYPE_VECTOR4],
		["u_params", TYPE_VECTOR4],
		["u_player_info", TYPE_VECTOR4],
		["world_tex", TYPE_OBJECT],
	],
	# 1 vec4 uniform (src/sky_pass.rs NightTintUniforms)
	"night_tint": [
		["u_mood", TYPE_VECTOR4],
	],
	# ---- smooth_terrain overlays: src/smooth_terrain/shaders/*.wesl ----------------
	# 8 vec4 uniforms (shader_fx.rs AtmosphereUniforms) + cloud_shadow_tex
	"world_atmosphere": [
		["u_time_and_screen", TYPE_VECTOR4],
		["u_light_dir", TYPE_VECTOR4],
		["u_cloud_params", TYPE_VECTOR4],
		["u_mood_and_pass", TYPE_VECTOR4],
		["u_fx_flags", TYPE_VECTOR4],
		["u_bonfire", TYPE_VECTOR4],
		["u_lights_a", TYPE_VECTOR4],
		["u_lights_b", TYPE_VECTOR4],
		["cloud_shadow_tex", TYPE_OBJECT],
		["u_view_cam", TYPE_VECTOR4],
	],
	# 2 vec4 uniforms (shader_fx.rs CloudShadowUniforms) + cloud_shadow_tex
	"world_cloud_shadow": [
		["u_params", TYPE_VECTOR4],
		["u_view_info", TYPE_VECTOR4],
		["cloud_shadow_tex", TYPE_OBJECT],
		["u_view_cam", TYPE_VECTOR4],
	],
	# 13 vec4 + 1 uniform array vec4[8] (shader_fx.rs FoliageUniforms) + 3 textures
	"world_foliage_sway": [
		["u_time_and_wind", TYPE_VECTOR4],
		["u_sway_params", TYPE_VECTOR4],
		["u_size_info", TYPE_VECTOR4],
		["u_player_push", TYPE_VECTOR4],
		["u_light_dir", TYPE_VECTOR4],
		["u_fx_flags", TYPE_VECTOR4],
		["u_tint", TYPE_VECTOR4],
		["u_point_light", TYPE_VECTOR4],
		["u_point_color", TYPE_VECTOR4],
		["u_occlusion_view", TYPE_VECTOR4],
		["u_occlusion_params", TYPE_VECTOR4],
		["u_layer_info", TYPE_VECTOR4],
		["u_rock_ramp", TYPE_PACKED_VECTOR4_ARRAY],
		["u_rock_info", TYPE_VECTOR4],
		["sprite_tex", TYPE_OBJECT],
		["occlusion_tex", TYPE_OBJECT],
		["rock_data_tex", TYPE_OBJECT],
		["u_view_cam", TYPE_VECTOR4],
	],
	# 3 vec4 uniforms (occlusion.rs PlayerOcclusionUniforms) + occlusion_tex
	"world_player_occlusion": [
		["u_view_rect", TYPE_VECTOR4],
		["u_anchor", TYPE_VECTOR4],
		["u_ground", TYPE_VECTOR4],
		["occlusion_tex", TYPE_OBJECT],
		["u_view_cam", TYPE_VECTOR4],
	],
	# 4 vec4 uniforms (shader_fx.rs ShadowCompositeUniforms) + 2 textures
	"world_shadow_composite": [
		["u_shadow_params", TYPE_VECTOR4],
		["u_view_info", TYPE_VECTOR4],
		["u_shadow_tint", TYPE_VECTOR4],
		["u_relief_rect", TYPE_VECTOR4],
		["shadow_mask_tex", TYPE_OBJECT],
		["relief_mask_tex", TYPE_OBJECT],
		["u_view_cam", TYPE_VECTOR4],
	],
	# 4 vec4 uniforms (shader_fx.rs SpriteReflectionUniforms) + sprite_tex
	"world_sprite_reflection": [
		["u_sway_info", TYPE_VECTOR4],
		["u_sway_meta", TYPE_VECTOR4],
		["u_size_info", TYPE_VECTOR4],
		["u_refl_params", TYPE_VECTOR4],
		["sprite_tex", TYPE_OBJECT],
		["u_view_cam", TYPE_VECTOR4],
	],
	# 7 vec4 uniforms (shader_fx.rs SpriteShadowUniforms) + sprite_tex
	"world_sprite_shadow": [
		["u_shadow_params", TYPE_VECTOR4],
		["u_light_dir", TYPE_VECTOR4],
		["u_size_info", TYPE_VECTOR4],
		["u_anchor_info", TYPE_VECTOR4],
		["u_sway_info", TYPE_VECTOR4],
		["u_sway_meta", TYPE_VECTOR4],
		["u_shadow_color", TYPE_VECTOR4],
		["sprite_tex", TYPE_OBJECT],
		["u_view_cam", TYPE_VECTOR4],
	],
	# 3 vec4 uniforms (relief.rs ReliefMaskUniforms) + world_tex
	"world_terrain_relief_mask": [
		["u_time_and_screen", TYPE_VECTOR4],
		["u_light_dir", TYPE_VECTOR4],
		["u_params", TYPE_VECTOR4],
		["world_tex", TYPE_OBJECT],
	],
	# 5 vec4 uniforms (relief.rs ReliefUniforms) + 2 textures
	"world_terrain_relief": [
		["u_time_and_screen", TYPE_VECTOR4],
		["u_sun_dir", TYPE_VECTOR4],
		["u_mood", TYPE_VECTOR4],
		["u_fx_strength", TYPE_VECTOR4],
		["u_params", TYPE_VECTOR4],
		["world_tex", TYPE_OBJECT],
		["shadow_mask_tex", TYPE_OBJECT],
	],
	# 1 vec4 uniform (weather.rs WeatherFlashUniforms)
	"world_weather_flash": [
		["u_flash", TYPE_VECTOR4],
	],
	# 4 vec4 uniforms (weather.rs WeatherGroundUniforms)
	"world_weather_ground": [
		["u_time_view", TYPE_VECTOR4],
		["u_weather", TYPE_VECTOR4],
		["u_mood", TYPE_VECTOR4],
		["u_wind", TYPE_VECTOR4],
		["u_view_cam", TYPE_VECTOR4],
	],
	# 9 vec4 uniforms (weather.rs WeatherOverlayUniforms)
	"world_weather_overlay": [
		["u_time_view", TYPE_VECTOR4],
		["u_precip", TYPE_VECTOR4],
		["u_air", TYPE_VECTOR4],
		["u_surface", TYPE_VECTOR4],
		["u_lightning", TYPE_VECTOR4],
		["u_mood_pass", TYPE_VECTOR4],
		["u_fog_tint", TYPE_VECTOR4],
		["u_leaf_a", TYPE_VECTOR4],
		["u_leaf_b", TYPE_VECTOR4],
		["u_view_cam", TYPE_VECTOR4],
	],
	# 14 vec4 + uniform array vec4[14] + 1 vec4 (water.rs WaterUniforms,
	# water_world.rs WakeTrailUniforms / WaterWeatherUniforms) + 6 textures
	"world_water": [
		["u_time_and_params", TYPE_VECTOR4],
		["u_visual_params", TYPE_VECTOR4],
		["u_ambient_and_grid", TYPE_VECTOR4],
		["u_cenote_bounds", TYPE_VECTOR4],
		["u_waterfall", TYPE_VECTOR4],
		["u_char_info", TYPE_VECTOR4],
		["u_char_anim", TYPE_VECTOR4],
		["u_sun_info", TYPE_VECTOR4],
		["u_flow_params", TYPE_VECTOR4],
		["u_sky_params", TYPE_VECTOR4],
		["u_sky_rot", TYPE_VECTOR4],
		["u_sky_mood", TYPE_VECTOR4],
		["u_sky_wind", TYPE_VECTOR4],
		["u_world_origin", TYPE_VECTOR4],
		["wake_trail_points", TYPE_PACKED_VECTOR4_ARRAY],
		["weather_params", TYPE_VECTOR4],
		["scene_tex", TYPE_OBJECT],
		["meta_tex", TYPE_OBJECT],
		["sim_tex", TYPE_OBJECT],
		["flow_tex", TYPE_OBJECT],
		["sky_tex", TYPE_OBJECT],
		["cloud_tex", TYPE_OBJECT],
	],
}


func _initialize() -> void:
	var failed := 0
	var checked := 0
	for name in EXPECTED:
		var path := "res://shaders/%s.gdshader" % name
		checked += 1
		if not ResourceLoader.exists(path):
			printerr("SHADER CHECK FAIL: %s is missing" % path)
			failed += 1
			continue
		var shader := load(path) as Shader
		if shader == null:
			printerr("SHADER CHECK FAIL: %s did not load as a Shader" % path)
			failed += 1
			continue
		# Forces the GPU-side compile; a shader that failed to compile comes back with
		# an empty or partial uniform list.
		var got: Array = shader.get_shader_uniform_list()
		var expected: Array = EXPECTED[name]
		var ok: bool = got.size() == expected.size()
		if ok:
			for i in expected.size():
				if got[i]["name"] != expected[i][0] or got[i]["type"] != expected[i][1]:
					ok = false
					break
		if ok:
			print("OK   %-18s %2d uniforms" % [name, got.size()])
		else:
			failed += 1
			printerr(
				"SHADER CHECK FAIL: %s uniform interface mismatch (compiled %d, expected %d) -- see SHADER ERROR above"
				% [name, got.size(), expected.size()]
			)
			for u in got:
				printerr("    compiled: %s (type %d)" % [u["name"], u["type"]])
			for e in expected:
				printerr("    expected: %s (type %d)" % [e[0], e[1]])
	if failed == 0:
		print("SHADER CHECK PASS: %d/%d shaders compiled, uniform interface as expected" % [checked, checked])
		quit(0)
	else:
		printerr("SHADER CHECK FAILED: %d/%d shaders" % [failed, checked])
		quit(1)
