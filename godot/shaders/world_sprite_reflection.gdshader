// ============================================================================
// world_sprite_reflection.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/sprite_reflection.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader sprite_reflection
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// VertexOutput.world_position (Bevy mesh2d world px, Y up).
// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).
varying vec4 v_world_position;

// ---- Uniforms: struct SpriteReflectionUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Planar Sprite Reflection Emitter — rendered into the offscreen reflection target
// (`REFLECTION_LAYER = 7`, normal alpha blend, clear transparent) directly underneath every
// prop, water rock, shore stone, reed clump, and the explorer.
//
// Shares the EXACT same world-space travelling-wave wind + gust formula and continuous clock
// as `foliage_sway.wesl` and `sprite_shadow.wesl` so reflections sway in lockstep with trees
// and reeds above water.

// (elapsed_secs, wind_strength, sway_amp_px, sway_phase)
uniform vec4 u_sway_info = vec4(0.0, 0.0, 0.0, 0.0);

// (sway_freq, sway_kind: 0 rigid / 1 tree / 2 bush, sway_mode, enabled 0/1)
uniform vec4 u_sway_meta = vec4(0.0, 0.0, 0.0, 0.0);

// (sprite_w_px, sprite_h_px, quad_w_px, base_offset_y_px)
uniform vec4 u_size_info = vec4(0.0, 0.0, 0.0, 0.0);

// (flip_x, fade_power, emissive_boost, unused)
uniform vec4 u_refl_params = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: sprite_tex
uniform sampler2D sprite_tex : source_color, filter_nearest, repeat_disable;

// Camera view -> world conversion for world_position: (snapped.x, snapped.y, zoom, 0).
uniform vec4 u_view_cam = vec4(0.0, 0.0, 1.0, 0.0);

// ---- Constants ----
const float TAU_w = 6.2831853;

float hash21(vec2 p) {
    vec3 q = fract((vec3(p.x, p.y, p.x) * 0.1031));
    q += dot(q, (q.yzx + vec3(33.33)));
    return fract(((q.x + q.y) * q.z));
}

float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 w = ((f * f) * (3.0 - (2.0 * f)));
    float a = hash21(i);
    float b = hash21((i + vec2(1.0, 0.0)));
    float c = hash21((i + vec2(0.0, 1.0)));
    float d = hash21((i + vec2(1.0, 1.0)));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

float wind_disp_x(vec2 world_base, float t, float amp_px, float wind, float kind, float freq) {
    vec2 wdir = normalize(vec2(0.94, 0.34));
    float lambda = (((kind < 1.5)) ? (225.0) : (175.0));
    float speed = ((((kind < 1.5)) ? (66.0) : (52.0)) * max(freq, 0.05));
    float k = (TAU_w / lambda);
    float phase = ((dot(wdir, world_base) * k) - ((t * speed) * k));
    float jitter = ((hash21(floor((world_base * 0.25))) - 0.5) * 0.4);
    float wave = sin((phase + jitter));
    vec2 perp = vec2((-wdir.y), wdir.x);
    float ripple = sin((((phase * 2.17) + (jitter * 2.0)) + ((dot(perp, world_base) * k) * 1.5)));
    float gust_scale = (1.0 / 380.0);
    vec2 gp = ((world_base * gust_scale) - (wdir * ((t * 110.0) * gust_scale)));
    float g = ((vnoise(gp) * 0.75) + (vnoise(((gp * 2.03) + vec2(19.7, 7.3))) * 0.25));
    float gust = smoothstep(0.42, 0.80, g);
    float drive = clamp((((0.55 * wave) + (0.15 * ripple)) + (0.55 * gust)), (-1.0), 1.0);
    return (wdir.x * ((amp_px * wind) * drive));
}

float bend_weight(float h, float h0) {
    float x = clamp(((h - h0) / max((1.0 - h0), 0.0001)), 0.0, 1.0);
    return ((x * x) * (3.0 - (2.0 * x)));
}

vec4 render_pixel(vec2 uv_in) {
    if ((u_sway_meta.w < 0.5)) {
        discard;
    }

    float sw = max(u_size_info.x, 1.0);
    float sh = max(u_size_info.y, 1.0);
    float qw = max(u_size_info.z, sw);
    float base_off = clamp(u_size_info.w, 0.0, (sh * 0.6));
    // Start 1.5 px above `base_off` so water rocks don't mirror their 1px white foam row.
    float body_h = max(((sh - base_off) - 1.5), 1.0);
    float v_base = (body_h / sh);

    // 0 at waterline contact line (top of quad), 1 at mirrored peak (bottom of quad).
    float h_norm = clamp(uv_in.y, 0.0, 1.0);
    float pad_x = ((qw - sw) * 0.5);
    float qpx_x = (uv_in.x * qw);
    float spx_x = (qpx_x - pad_x);

    // Recover sprite waterline anchor in world Y-up coords (`uv.y = 0` is top of reflection quad).
    vec2 world_base = vec2((v_world_position.x - ((uv_in.x - 0.5) * qw)), (v_world_position.y + (uv_in.y * (body_h * 0.78))));

    float t = u_sway_info.x;
    float wind = u_sway_info.y;
    float amp_px = u_sway_info.z;
    float freq = max(u_sway_meta.x, 0.05);
    float kind = u_sway_meta.y;
    float sway_mode = u_sway_meta.z;

    float dx = 0.0;
    if ((((sway_mode > 0.5) && (kind > 0.5)) && (kind < 2.5))) {
        float h0 = (((kind < 1.5)) ? (0.32) : (0.0));
        dx = (wind_disp_x(world_base, t, amp_px, wind, kind, freq) * bend_weight(h_norm, h0));
        if ((sway_mode < 1.5)) {
            dx = round(dx);
        }
    }

    float flip = (((u_refl_params.x < 0.0)) ? ((-1.0)) : (1.0));
    float su = (((((spx_x - dx) - (sw * 0.5)) * flip) / sw) + 0.5);
    float sv = ((1.0 - h_norm) * v_base);

    if (((((su < 0.0) || (su > 1.0)) || (sv < 0.0)) || (sv > v_base))) {
        discard;
    }

    vec4 s = texture(sprite_tex, vec2(su, sv));
    if ((s.a < 0.85)) {
        discard;
    }

    // Contact-strong vertical fade with subtle dark undercut right at the waterline.
    float fade_pow = max(u_refl_params.y, 0.5);
    float dist_fade = mix(1.0, 0.22, pow(h_norm, fade_pow));
    float undercut = mix(0.76, 1.0, smoothstep(0.0, 0.09, h_norm));
    vec3 col = ((s.rgb * undercut) * (1.0 + (u_refl_params.z * 0.28)));
    return vec4(col, dist_fade);
}

void vertex() {
    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;
    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);
    v_world_position = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
