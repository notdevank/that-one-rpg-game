// ============================================================================
// night_tint.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/night_tint.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader night
// Uniform map / notes: godot/docs/research/02b-shader-port-notes.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// ---- Uniforms: struct NightTintUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Night/twilight atmosphere overlay (hue-shifted indigo night via Blue Hour, never flat grey).
// Kept restrained so silhouettes, warm-umber outlines, and local glow pools stay readable.

// (night_factor, twilight_factor, unused, unused)
uniform vec4 u_mood = vec4(0.0, 0.0, 0.0, 0.0);

float srgb_to_linear_ch(float c) {
    if ((c <= 0.04045)) {
        return (c / 12.92);
    }
    return pow(((c + 0.055) / 1.055), 2.4);
}

vec3 srgb_rgb(float r, float g, float b) {
    return vec3(srgb_to_linear_ch((r / 255.0)), srgb_to_linear_ch((g / 255.0)), srgb_to_linear_ch((b / 255.0)));
}

vec4 render_pixel(vec2 uv_in) {
    float night = clamp(u_mood.x, 0.0, 1.0);
    float tw = clamp(u_mood.y, 0.0, 1.0);
    if (((night + (tw * 0.25)) < 0.01)) {
        return vec4(0.0, 0.0, 0.0, 0.0);
    }
    // Smooth 3-stop dusk mauve -> Blue Hour violet -> deep royal indigo night.
    // Linear-space alpha is higher than sRGB perceptual darkening, so 0.72 reads as cozy night.
    vec3 dusk_col = srgb_rgb(92.0, 40.0, 62.0);
    vec3 blue_hr = srgb_rgb(28.0, 30.0, 88.0);
    vec3 night_col = srgb_rgb(10.0, 16.0, 56.0);
    vec3 col = mix(mix(dusk_col, blue_hr, smoothstep(0.05, 0.52, night)), night_col, smoothstep(0.45, 0.92, night));

    float a = clamp(((night * 0.72) + (tw * 0.14)), 0.0, 0.76);
    return vec4(col, a);
}

void fragment() {
    COLOR = render_pixel(UV);
}
