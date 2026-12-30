// ============================================================================
// world_cloud_shadow.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/cloud_shadow.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader cloud_shadow
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded, blend_mul;

// VertexOutput.world_position (Bevy mesh2d world px, Y up).
// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).
varying vec4 v_world_position;

// ---- Uniforms: struct CloudShadowUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Terrain Cloud Shadows — crisp cool-tinted translucent multiply (NO neutral grey mud,
// NO 13-tap blur haze!). Reads the raw `Rgba8Unorm` cloud-shadow map rendered by
// `sky_pass.wesl` mode 1 using snapped pixel-center lookups, quantises the coverage with a
// world-anchored 4-level ordered Bayer halftone (classic stippled cloud-shadow edges) and
// applies a cool linear multiply factor (`#9EC2F0` in sRGB -> `(0.342, 0.538, 0.870)`
// linear), reducing red most and blue least so grass, sand, and stone keep rich color.

// (cloud_mode 0 off / 1 subtle / 2 soft, peak_opacity, overall_opacity, storm 0..1)
uniform vec4 u_params = vec4(0.0, 0.0, 0.0, 0.0);

// (cloud-map target_w, target_h, unused, unused)
uniform vec4 u_view_info = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: cloud_shadow_tex
uniform sampler2D cloud_shadow_tex : filter_nearest, repeat_disable;

// Camera view -> world conversion for world_position: (snapped.x, snapped.y, zoom, 0).
uniform vec4 u_view_cam = vec4(0.0, 0.0, 1.0, 0.0);

float srgb_to_linear_ch(float c) {
    if ((c <= 0.04045)) {
        return (c / 12.92);
    }
    return pow(((c + 0.055) / 1.055), 2.4);
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels.
float bayer4(ivec2 p) {
    float m[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

    int idx = (((p.y & 3) * 4) + (p.x & 3));
    return ((m[idx] + 0.5) / 16.0);
}

// Unbiased ordered-dither quantiser: snaps `x` to steps of `q` with a Bayer threshold.
float dither_q(float x, float q, float b) {
    float s = (max(x, 0.0) / max(q, 0.0001));
    float lo = floor(s);
    return clamp(((lo + step(b, (s - lo))) * q), 0.0, 1.0);
}

vec4 render_pixel(vec2 uv_in) {
    if ((((u_params.x < 0.5) || (u_params.y < 0.001)) || (u_params.z < 0.001))) {
        return vec4(1.0, 1.0, 1.0, 1.0);
    }

    vec2 view = max(u_view_info.xy, vec2(1.0, 1.0));
    vec2 texel = vec2((1.0 / view.x), (1.0 / view.y));
    vec2 cuv = clamp(((floor((uv_in * view)) + vec2(0.5)) * texel), vec2(0.0), vec2(1.0));
    float cloud = clamp(texture(cloud_shadow_tex, cuv).r, 0.0, 1.0);
    ivec2 wpx = ivec2(int(floor(v_world_position.x)), int(floor((-v_world_position.y))));
    float cloud_d = dither_q(cloud, 0.25, bayer4(wpx));

    // Cool sky-shade multiply tint: sRGB #9EC2F0 -> linear (0.342, 0.538, 0.870).
    vec3 clear_tint = vec3(srgb_to_linear_ch(0.62), srgb_to_linear_ch(0.76), srgb_to_linear_ch(0.94));

    // Storm deck tint: sRGB #7E8EAB (slate) replaces the clear-day blue and adds a broad
    // low-opacity multiply shade so storms read across the whole ground even between clouds.
    float storm = clamp(u_params.w, 0.0, 1.0);
    vec3 storm_tint = vec3(srgb_to_linear_ch(0.494), srgb_to_linear_ch(0.557), srgb_to_linear_ch(0.671));

    vec3 tint = mix(clear_tint, storm_tint, storm);
    float cov = clamp((((cloud_d * clamp(u_params.y, 0.0, 0.85)) * clamp(u_params.z, 0.0, 1.0)) + (storm * 0.26)), 0.0, 0.84);

    // Multiply blend: 1.0 leaves sunlit pixels untouched; tint cools & darkens cleanly.
    return vec4(mix(vec3(1.0), tint, cov), 1.0);
}

void vertex() {
    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;
    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);
    v_world_position = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
