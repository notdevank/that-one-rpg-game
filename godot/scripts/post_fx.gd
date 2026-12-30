extends RefCounted
## Helpers for the final post-process material (res://shaders/post_process.gdshader).
## Use via: const PostFx := preload("res://scripts/post_fx.gd")
##
## Bevy reference (src/app.rs :: configure_main_camera_hdr_bloom):
##   Hdr, Tonemapping::KhronosPbrNeutral, DebandDither::Enabled,
##   Bloom { intensity 0.30, low_frequency_boost 0.40,
##           low_frequency_boost_curvature 0.55, high_pass_frequency 0.90,
##           prefilter { threshold 1.02, threshold_softness 0.28 },
##           composite_mode: Additive, max_mip_dimension: 512, scale: ONE }
## The shader computes Bevy's bloom pyramid weights itself from these uniforms
## (see the `blend_factor` function), so they stay live-tunable.

const BLOOM_INTENSITY := 0.30
const BLOOM_THRESHOLD := 1.02
const BLOOM_THRESHOLD_SOFTNESS := 0.28
const BLOOM_LOW_FREQUENCY_BOOST := 0.40
const BLOOM_LOW_FREQUENCY_BOOST_CURVATURE := 0.55
const BLOOM_HIGH_PASS_FREQUENCY := 0.90
const BLOOM_MAX_MIP := 7.0
const BLOOM_LODS := 7        # Godot LOD 1..7 <-> Bevy bloom mips 0..6 (LOD 8 samples NaN on this driver)

## Diagnostic modes selectable with `--post <mode>`:
const MODE_FINAL := "final"          # bloom + tonemap (the real pipeline)
const MODE_RAW := "raw"              # linear HDR screen passthrough (no bloom, no tonemap)
const MODE_TONEMAP := "tonemap"      # tonemap only (bloom off)
const MODE_BLOOM := "bloom"          # bloom only, no tonemap (HDR values can exceed 1)
const MODES := [MODE_FINAL, MODE_RAW, MODE_TONEMAP, MODE_BLOOM]


## Sets the post material to one of the diagnostic/final modes. Returns false for
## an unknown mode (the material is left untouched).
static func apply_mode(material: ShaderMaterial, mode: String) -> bool:
	if material == null or not MODES.has(mode):
		return false
	match mode:
		MODE_FINAL:
			material.set_shader_parameter("tonemap_enabled", true)
			material.set_shader_parameter("bloom_intensity", BLOOM_INTENSITY)
		MODE_RAW:
			material.set_shader_parameter("tonemap_enabled", false)
			material.set_shader_parameter("bloom_intensity", 0.0)
		MODE_TONEMAP:
			material.set_shader_parameter("tonemap_enabled", true)
			material.set_shader_parameter("bloom_intensity", 0.0)
		MODE_BLOOM:
			material.set_shader_parameter("tonemap_enabled", false)
			material.set_shader_parameter("bloom_intensity", BLOOM_INTENSITY)
	return true


## One-line description of the current post parameters, for capture diagnostics.
static func describe(material: ShaderMaterial) -> String:
	if material == null:
		return "<no material>"
	return "tonemap=%s exposure=%.3f bloom_mode=%s intensity=%.3f threshold=%.3f softness=%.3f lods=%s" % [
		str(material.get_shader_parameter("tonemap_enabled")),
		float(material.get_shader_parameter("exposure")),
		"taps" if int(material.get_shader_parameter("bloom_mode")) == 0 else "mips",
		float(material.get_shader_parameter("bloom_intensity")),
		float(material.get_shader_parameter("bloom_threshold")),
		float(material.get_shader_parameter("bloom_threshold_softness")),
		str(material.get_shader_parameter("bloom_lods")),
	]
