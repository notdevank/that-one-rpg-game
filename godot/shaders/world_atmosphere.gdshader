// ============================================================================
// world_atmosphere.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/atmosphere.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader atmosphere
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// VertexOutput.world_position (Bevy mesh2d world px, Y up).
// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).
varying vec4 v_world_position;

// ---- Uniforms: struct AtmosphereUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Atmospheric & Local Light Pass (clean, research-backed pixel-art lighting).
//   - Pass 0 (`mood_and_pass.w < 0.5`): optional golden-hour warmth & vignette (OFF by default —
//     Mytheria/Pixeli rule: never muddy pixel art with full-screen filters).
//   - Pass 1 (`mood_and_pass.w >= 0.5`): localized, non-HDR light pools (6-step quantized!)
//     around glowcaps and lanterns, plus TINY HDR emissive cores (>1.0) so ONLY the glowing
//     cores bloom. No light pool is attached to the explorer (no player-following glow).

// (elapsed_secs, view_w, view_h, vis_w/cover_w)
uniform vec4 u_time_and_screen = vec4(0.0, 0.0, 0.0, 0.0);

// (light_x, light_y, light_z, light_strength)
uniform vec4 u_light_dir = vec4(0.0, 0.0, 0.0, 0.0);

// (unused, unused, cloud_coverage, cloud_mode: 0 off / 1 subtle / 2 soft)
uniform vec4 u_cloud_params = vec4(0.0, 0.0, 0.0, 0.0);

// (day_factor, twilight_factor, night_factor, pass_id: 0 shade / 1 additive)
uniform vec4 u_mood_and_pass = vec4(0.0, 0.0, 0.0, 0.0);

// (god_rays_on, point_lights_on, grade_on, vis_h/cover_h)
uniform vec4 u_fx_flags = vec4(0.0, 0.0, 0.0, 0.0);

// (lantern_a_x, lantern_a_y, pulse, bloom_boost)
uniform vec4 u_bonfire = vec4(0.0, 0.0, 0.0, 0.0);

// (glowcap_a_x, glowcap_a_y, glowcap_b_x, glowcap_b_y)
uniform vec4 u_lights_a = vec4(0.0, 0.0, 0.0, 0.0);

// (lantern_b_x, lantern_b_y, unused, unused)
uniform vec4 u_lights_b = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: cloud_shadow_tex
uniform sampler2D cloud_shadow_tex : filter_nearest, repeat_disable;

// Camera view -> world conversion for world_position: (snapped.x, snapped.y, zoom, 0).
uniform vec4 u_view_cam = vec4(0.0, 0.0, 1.0, 0.0);

float srgb_ch(float c) {
    if ((c <= 0.04045)) {
        return (c / 12.92);
    }
    return pow(((c + 0.055) / 1.055), 2.4);
}

vec3 srgb(float r, float g, float b) {
    return vec3(srgb_ch((r / 255.0)), srgb_ch((g / 255.0)), srgb_ch((b / 255.0)));
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels so the
// halftone light pools stay locked to the world while the camera scrolls (no screen crawl).
float bayer4(ivec2 p) {
    float m[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

    int idx = (((p.y & 3) * 4) + (p.x & 3));
    return ((m[idx] + 0.5) / 16.0);
}

// Unbiased ordered-dither quantiser: snaps `x` into `bands` halftone steps with a Bayer
// threshold so light pools read as crisp pixel-art stipple rings (solid core -> dotted rim).
float quantize_dither(float x, float bands, ivec2 p) {
    float s = (clamp(x, 0.0, 1.0) * bands);
    float lo = floor(s);
    return clamp(((lo + step(bayer4(p), (s - lo))) / bands), 0.0, 1.0);
}

vec4 render_pixel(vec2 uv_in) {
    float t = u_time_and_screen.x;
    vec2 view = u_time_and_screen.yz;
    vec2 px = (floor((uv_in * view)) + vec2(0.5));
    // World-anchored pixel grid for ordered-dither light pools (camera-independent pattern).
    ivec2 wpx = ivec2(int(floor(v_world_position.x)), int(floor((-v_world_position.y))));
    float day = u_mood_and_pass.x;
    float tw = u_mood_and_pass.y;
    float night = u_mood_and_pass.z;
    float pass_id = u_mood_and_pass.w;

    if ((pass_id < 0.5)) {
        // Optional screen-filter grade/vignette (OFF by default).
        vec3 premul = vec3(0.0);
        float trans = 1.0;

        if ((u_fx_flags.z > 0.5)) {
            float tw_a = (tw * 0.10);
            vec3 tw_col = srgb(242.0, 126.0, 62.0);
            premul += ((trans * tw_col) * tw_a);
            trans *= (1.0 - tw_a);

            vec2 vc = ((uv_in - vec2(0.5)) * vec2(1.62, 1.80));
            float vig = smoothstep(0.72, 1.44, length(vc));
            vec3 vig_col = mix(srgb(10.0, 14.0, 28.0), srgb(20.0, 16.0, 14.0), day);
            float vig_a = (vig * (0.14 + (night * 0.08)));
            premul += ((trans * vig_col) * vig_a);
            trans *= (1.0 - vig_a);
        }

        float total_a = (1.0 - trans);
        if ((total_a < 0.001)) {
            discard;
        }
        return vec4((premul / total_a), total_a);
    }

    // ==================== ADDITIVE LOCAL LIGHT & HDR CORE PASS ====================
    vec3 add = vec3(0.0);
    float bloom = u_bonfire.w;

    // 1. Optional subtle cloud-occluded shafts (OFF by default; mostly golden-hour).
    if ((u_fx_flags.x > 0.5)) {
        vec3 ldir = normalize(u_light_dir.xyz);
        vec2 cloud_uv = (vec2(0.5) + ((uv_in - vec2(0.5)) * vec2(u_time_and_screen.w, u_fx_flags.w)));
        float cloud_occ = (((u_cloud_params.w > 0.5)) ? (texture(cloud_shadow_tex, cloud_uv).r) : (0.0));

        float sun_clear = clamp((1.0 - (cloud_occ * 0.85)), 0.15, 1.0);
        float ray_angle = atan((0.52 + (ldir.x * 0.36)), 1.0);
        float ca = cos(ray_angle);
        float sa = sin(ray_angle);
        vec2 rp = vec2(((uv_in.x * ca) - (uv_in.y * sa)), ((uv_in.x * sa) + (uv_in.y * ca)));
        float drift = ((sin(((rp.x * 13.0) + (t * 0.24))) * 0.5) + 0.5);
        float streak = pow(max(drift, 0.0001), 3.4);
        float band = (floor((streak * 3.0)) / 3.0);
        float fade_y = (1.0 - smoothstep(0.0, 0.82, uv_in.y));
        float fade_x = (smoothstep(0.0, 0.20, uv_in.x) * (1.0 - smoothstep(0.70, 1.0, uv_in.x)));
        vec3 ray_col = mix(vec3(0.52, 0.65, 1.0), vec3(0.85, 0.45, 0.18), clamp((day + tw), 0.0, 1.0));
        add += (((((ray_col * band) * fade_y) * fade_x) * sun_clear) * (0.04 + (0.06 * tw)));
    }

    // 2. Local quantized diffuse pools (non-HDR!) + tiny HDR emissive cores (>1.0 blooms only cores).
    if ((u_fx_flags.y > 0.5)) {
        float pool_gain = ((0.08 + (0.92 * night)) + (0.45 * tw));
        float pulse = (0.90 + (0.10 * sin((t * 2.4))));

        // Warm shore lantern A (pool radius 44 vpx, non-HDR; tiny 3-vpx HDR core).
        float bf_d = length((px - u_bonfire.xy));
        float bf_fall = pow(clamp((1.0 - (bf_d / 44.0)), 0.0, 1.0), 2.0);
        float bf_q = quantize_dither(bf_fall, 6.0, wpx);
        float bf_core = clamp((1.0 - (bf_d / 3.2)), 0.0, 1.0);
        add += ((((vec3(1.00, 0.58, 0.22) * bf_q) * 0.14) * u_bonfire.z) * pool_gain);
        add += ((((vec3(2.10, 1.25, 0.45) * (bf_core * bf_core)) * (0.45 + (bloom * 0.55))) * u_bonfire.z) * (night + (tw * 0.55)));

        // Bioluminescent Glowcap cluster A (cyan-teal quantized pool + tiny HDR cap core).
        float cr_d = length((px - u_lights_a.xy));
        float cr_fall = pow(clamp((1.0 - (cr_d / 30.0)), 0.0, 1.0), 2.0);
        float cr_q = quantize_dither(cr_fall, 6.0, wpx);
        float cr_core = clamp((1.0 - (cr_d / 3.5)), 0.0, 1.0);
        add += ((((vec3(0.22, 0.85, 1.00) * cr_q) * 0.15) * pulse) * pool_gain);
        add += ((((vec3(0.30, 1.60, 2.10) * (cr_core * cr_core)) * (0.45 + (bloom * 0.65))) * pulse) * ((0.25 + (0.75 * night)) + (0.35 * tw)));

        // Bioluminescent Glowcap cluster B.
        float l1_d = length((px - u_lights_a.zw));
        float l1_f = (0.90 + (0.10 * sin(((t * 2.8) + 1.4))));
        float l1_fall = pow(clamp((1.0 - (l1_d / 30.0)), 0.0, 1.0), 2.0);
        float l1_q = quantize_dither(l1_fall, 6.0, wpx);
        float l1_core = clamp((1.0 - (l1_d / 3.5)), 0.0, 1.0);
        add += ((((vec3(0.22, 0.85, 1.00) * l1_q) * 0.15) * l1_f) * pool_gain);
        add += ((((vec3(0.30, 1.60, 2.10) * (l1_core * l1_core)) * (0.45 + (bloom * 0.65))) * l1_f) * ((0.25 + (0.75 * night)) + (0.35 * tw)));

        // Second warm light: shore lantern B in the lab (z = 0, its own slow pulse) or the
        // second campfire in the open world (z = flicker × weather × time-of-day strength).
        float l2_d = length((px - u_lights_b.xy));
        float l2_f = (((u_lights_b.z > 0.001)) ? (u_lights_b.z) : ((0.92 + (0.08 * sin(((t * 5.2) + 4.3))))));
        float l2_fall = pow(clamp((1.0 - (l2_d / 44.0)), 0.0, 1.0), 2.0);
        float l2_q = quantize_dither(l2_fall, 6.0, wpx);
        float l2_core = clamp((1.0 - (l2_d / 3.2)), 0.0, 1.0);
        add += ((((vec3(1.00, 0.60, 0.24) * l2_q) * 0.14) * l2_f) * pool_gain);
        add += ((((vec3(2.10, 1.25, 0.45) * (l2_core * l2_core)) * (0.45 + (bloom * 0.55))) * l2_f) * (night + (tw * 0.55)));
    }

    return vec4(add, 1.0);
}

void vertex() {
    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;
    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);
    v_world_position = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
