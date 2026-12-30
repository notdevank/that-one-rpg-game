// ============================================================================
// world_weather_flash.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/weather_flash.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader weather_flash
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded, blend_mul;

// ---- Uniforms: struct WeatherFlashUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Lightning exposure-lift pass (Multiply blend: dst * factor).
//
// A plain overlay quad cannot read the finished world colour, so instead of an additive
// white wash (which flattens warm-umber ink) this multiplies the frame by a blue-biased
// factor slightly above 1. Dark pixel art ink scales proportionally and stays dark, while
// midtones lift just enough to read as a flash. At the peak envelope (0.34) the factor is
// about (1.10, 1.14, 1.24) — under 10% luminance change on a midtone and no colour inversion.

// (flash 0..0.34, unused, unused, unused)
uniform vec4 u_flash = vec4(0.0, 0.0, 0.0, 0.0);

vec4 render_pixel(vec2 uv_in) {
    float f = clamp(u_flash.x, 0.0, 0.34);
    vec3 factor = (vec3(1.0) + (vec3(0.294, 0.412, 0.706) * f));
    return vec4(factor, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
