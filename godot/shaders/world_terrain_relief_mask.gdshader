// ============================================================================
// world_terrain_relief_mask.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/terrain_relief_mask.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader terrain_relief_mask
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded, blend_disabled;

// ---- Uniforms: struct ReliefMaskUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Offscreen terrain heightfield shadow mask (`Rgba8Unorm`, 1 texel = 1 world px, nearest).
//
// Research-backed screen-px-bounded ray march for the smooth-terrain 3/4 projection
// `screen_y = world_y - z` (z = elevation px, light = (x east, y up, z south)):
//   - Steps by 1 virtual pixel in screen space (bounded by view diameter, max 384 steps).
//   - Start bias `1.5 px` prevents self-shadow acne.
//   - Early-out when `deficit > 2.0 px` (already fully occluded).
//   - Outputs smooth 0..1 coverage; `shadow_composite.wesl` quantises it with a world-anchored
//     4-level ordered Bayer halftone and unions it with sprite shadows in ONE linear multiply.

// (elapsed_secs, view_w, view_h, y_scale = 1.0)
uniform vec4 u_time_and_screen = vec4(0.0, 0.0, 0.0, 0.0);

// (light_x, light_y, light_z, light_strength) — sun by day, moon by night
uniform vec4 u_light_dir = vec4(0.0, 0.0, 0.0, 0.0);

// (max_height_px, unused, unused, unused)
uniform vec4 u_params = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: world_tex
uniform sampler2D world_tex : filter_nearest, repeat_disable;

float height_px(ivec2 p, ivec2 dims) {
    if (((((p.x < 0) || (p.y < 0)) || (p.x >= dims.x)) || (p.y >= dims.y))) {
        return 0.0;
    }
    return (texelFetch(world_tex, p, 0).r * 255.0);
}

vec4 render_pixel(vec2 uv_in) {
    vec2 view_size = vec2(u_time_and_screen.y, u_time_and_screen.z);
    ivec2 dims = ivec2(int(u_time_and_screen.y), int(u_time_and_screen.z));
    vec2 px = floor((uv_in * view_size));
    vec2 pos = (px + vec2(0.5));
    ivec2 px_i = clamp(ivec2(px), ivec2(0, 0), (dims - ivec2(1, 1)));

    vec3 light = normalize(u_light_dir.xyz);
    float lstr = u_light_dir.w;
    if (((lstr < 0.02) || (light.y < 0.05))) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }

    float z0 = height_px(px_i, dims);
    float ly = max(light.y, 0.05);
    // Screen px moved per 1 px of vertical rise toward the light.
    vec2 march = vec2((light.x / ly), ((light.z / ly) - 1.0));
    float inv = (1.0 / max(length(march), 0.001));
    // vertical height gain per 1 px of screen travel
    vec2 dir = (march * inv);
    // unit screen direction toward light
    float deficit = 0.0;
    float s = 1.5;
    // start bias: avoids self-hit / acne
    for (int i = 0; (i < 384); i = (i + 1)) {
        vec2 q = (pos + (dir * s));
        if (((((q.x < 0.0) || (q.y < 0.0)) || (q.x >= view_size.x)) || (q.y >= view_size.y))) {
            break;
        }
        float zq = height_px(ivec2(floor(q)), dims);
        deficit = max(deficit, (zq - (z0 + (s * inv))));
        if ((deficit > 2.0)) {
            break;
        }
        s += 1.0;
    }

    // Smooth 0..1 coverage; the composite applies the world-anchored 4x4 Bayer dither so the
    // halftone edge stays crisp and camera-independent.
    float cov = clamp((deficit / 2.0), 0.0, 1.0);
    return vec4(cov, cov, 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
