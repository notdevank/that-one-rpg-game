// ============================================================================
// world_sprite_shadow.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/sprite_shadow.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader sprite_shadow
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded, blend_add;

// VertexOutput.world_position (Bevy mesh2d world px, Y up).
// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).
varying vec4 v_world_position;

// ---- Uniforms: struct SpriteShadowUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Unified Shadow Mask Emitter — rendered into the offscreen `Rgba8Unorm` shadow-mask target
// (one pass per view, `BlendOperation::Max`, `Msaa::Off`, nearest-sampled).
//
// Research-backed design:
//   - Per-pixel affine (sheared) silhouette projection of each sprite's actual opaque art
//     (skipping baked `base_offset_y` ground-shadow rows) — the analytic 2D equivalent of
//     Mytheria's upright shadow-only volumes.
//   - Smooth C1 `tanh`-saturated reach (`R_MAX=1.15`, `R_MIN=0.28`, `LENGTH=0.90`) with a
//     `0.24` vertical squash floor so sunrise/sunset shadows never collapse to 1-px needles
//     and moon handover flips direction cleanly while `light_strength` fades through 0.
//   - Channel packing (both Max-unioned across all emitters so overlapping shadows never
//     double-darken!):
//       R = cast silhouette coverage (0..1; rock cast masks keep soft interior arch fill)
//       G = soft analytic grounding contact ellipse (0..1; fades & shrinks with hop `lift`)
//   - Wind sway matches `foliage_sway.wesl` and `sprite_reflection.wesl` (world-space
//     travelling wave + 2-octave gust, continuous time, spatial-only pixel snap).
//
// Compositing runs ONCE in `shadow_composite.wesl` with a single linear Multiply pass.

// (shadow_mode, softness_px, opacity, perspective_y_scale)
uniform vec4 u_shadow_params = vec4(0.0, 0.0, 0.0, 0.0);

// (light_x, light_y, light_z, light_strength)
uniform vec4 u_light_dir = vec4(0.0, 0.0, 0.0, 0.0);

// (sprite_w_px, sprite_h_px, quad_w_px, quad_h_px)
uniform vec4 u_size_info = vec4(0.0, 0.0, 0.0, 0.0);

// (base_offset_y_px, hover_height_px, scale_x_flip, shadow_mode)
// shadow_mode: 1 = visible-sprite silhouette (alpha cutoff 0.85) + contact ellipse;
//              2 = rock cast mask (alpha IS coverage) + contact ellipse;
//              3 = rock cast mask without central contact ellipse (split-foot arch).
uniform vec4 u_anchor_info = vec4(0.0, 0.0, 0.0, 0.0);

// (elapsed_secs, wind_strength, sway_amp_px, sway_phase)
uniform vec4 u_sway_info = vec4(0.0, 0.0, 0.0, 0.0);

// (sway_freq, sway_kind: 0 rigid / 1 tree / 2 bush, contact_ao_strength, sway_mode)
uniform vec4 u_sway_meta = vec4(0.0, 0.0, 0.0, 0.0);

// (shadow_r, shadow_g, shadow_b, foot_radius_px)
uniform vec4 u_shadow_color = vec4(0.0, 0.0, 0.0, 0.0);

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

// World-space coherent breeze + 2-octave gust (identical to `foliage_sway.wesl`).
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

// Dappled canopy shadows: clumped leaf-gap holes anchored in sprite space (static over
// time, riding the sway with the tree) punched into tree cast shadows. The painted bright
// leaf clusters let more sun through and the trunk/base stays solid so the tree reads
// grounded. Returns 0.0 where a gap lets sunlight through, 1.0 where the shadow stays.
float leaf_gap(vec2 px, float h_norm, float lum, float seed) {
    float crown = smoothstep(0.24, 0.58, h_norm);
    float bright = smoothstep(0.16, 0.42, lum);
    vec2 q = ((px / 6.0) + vec2((seed * 37.0), (seed * 17.0)));
    float clump = ((vnoise(q) * 0.72) + (vnoise(((q * 2.1) + vec2(5.3, 9.1))) * 0.28));
    float threshold = (crown * mix(0.30, 0.47, bright));
    return (((clump < threshold)) ? (0.0) : (1.0));
}

// Returns (sx, sy): shadow offset in screen px per 1 px of sprite height above the foot.
// +x right, +y down. Smoothly saturates at horizon via tanh while keeping vertical squash >= 0.24.
vec2 shadow_offset_per_px(vec3 L) {
    float ly = max(L.y, 0.04);
    float hlen = max(length(L.xz), 0.0001);
    float cot = (hlen / ly);

    float R_MAX = 1.45;
    float R_MIN = 0.32;
    float LENGTH = 1.08;
    float reach = (clamp((R_MAX * tanh((cot / R_MAX))), R_MIN, R_MAX) * LENGTH);

    vec2 away = ((-L.xz) / hlen);
    vec2 v = (away * reach);
    v.x = clamp(v.x, (-1.25), 1.25);
    float sgn = (((v.y >= 0.0)) ? (1.0) : ((-1.0)));
    v.y = (sgn * clamp(abs(v.y), 0.28, 1.05));
    return v;
}

// Analytic soft contact ellipse; shrinks and fades smoothly as the sprite lifts (hop/fall).
float contact_coverage(vec2 p, float lift, float foot_rx) {
    float rx_base = max(foot_rx, 2.5);
    float grow = clamp((lift / (2.0 * rx_base)), 0.0, 1.0);
    float rx = (rx_base * mix(1.0, 0.70, grow));
    float ry = ((rx_base * 0.42) * mix(1.0, 0.70, grow));
    float d = length(vec2((p.x / rx), (p.y / ry)));
    if ((d > 1.0)) {
        return 0.0;
    }
    float soft = (1.0 - smoothstep(0.55, 1.0, d));
    return (soft * mix(1.0, 0.40, grow));
}

vec4 render_pixel(vec2 uv_in) {
    float mode = u_shadow_params.x;
    if ((mode < 0.5)) {
        discard;
    }

    float sw = max(u_size_info.x, 1.0);
    float sh = max(u_size_info.y, 1.0);
    float qw = max(u_size_info.z, 1.0);
    float qh = max(u_size_info.w, 1.0);

    float base_off = clamp(u_anchor_info.x, 0.0, (sh * 0.35));
    float hover = u_anchor_info.y;
    float flip = u_anchor_info.z;

    // Ground offset in virtual pixels from sprite's true ground line (+x right, +y DOWN).
    float gx = ((uv_in.x - 0.5) * qw);
    float gy = ((uv_in.y - 0.5) * qh);
    // Recover the sprite's ground anchor in world Y-up coordinates for coherent wind.
    vec2 world_base = (v_world_position.xy - vec2(gx, (-gy)));

    vec3 light = normalize(u_light_dir.xyz);
    vec2 k = shadow_offset_per_px(light);
    float body_h = max((sh - base_off), 1.0);

    // Inverse affine transform: ground = foot + (src_x + h_total * k.x, h_total * k.y).
    float cast_hit = 0.0;
    float h_total = (gy / k.y);
    float h_local = (h_total - hover);

    if (((h_local >= 0.0) && (h_local <= body_h))) {
        float h_norm = clamp((h_local / body_h), 0.0, 1.0);

        float t = u_sway_info.x;
        float wind = u_sway_info.y;
        float amp_px = u_sway_info.z;
        float freq = max(u_sway_meta.x, 0.05);
        float kind = u_sway_meta.y;
        float sway_mode = u_sway_meta.w;

        float sway_dx = 0.0;
        if ((((sway_mode > 0.5) && (kind > 0.5)) && (kind < 2.5))) {
            float h0 = (((kind < 1.5)) ? (0.32) : (0.0));
            sway_dx = (wind_disp_x(world_base, t, amp_px, wind, kind, freq) * bend_weight(h_norm, h0));
            if ((sway_mode < 1.5)) {
                sway_dx = round(sway_dx);
            }
        }

        float src_x = ((gx - (h_total * k.x)) - sway_dx);
        float su = (((src_x * flip) / sw) + 0.5);
        // Skip baked translucent ground-shadow rows below `base_off`.
        float sv = (((sh - base_off) - h_local) / sh);

        if (((((su >= 0.0) && (su <= 1.0)) && (sv >= 0.0)) && (sv <= 1.0))) {
            vec4 spr = texture(sprite_tex, vec2(su, sv));
            float a = spr.a;
            if ((u_anchor_info.w > 1.5)) {
                // Rock cast mask: alpha IS the shadow coverage (opaque shell = 1, soft arch fill < 1).
                if ((a > 0.004)) {
                    cast_hit = a;
                }
            } else if ((a >= 0.85)) {
                float hit = 1.0;
                if (((kind > 0.5) && (kind < 1.5))) {
                    float lum = dot(spr.rgb, vec3(0.2126, 0.7152, 0.0722));
                    float seed = hash21(floor((world_base * 0.25)));
                    hit = leaf_gap(vec2((su * sw), (sv * sh)), h_norm, lum, seed);
                }
                cast_hit = hit;
            }
        }
    }

    // Rock ground-contact lip: just above the base line (`gy < 0`), grounded footprint
    // columns (mask solid 255 at the base row) keep full cast coverage so rounded bottoms
    // and buried cut edges show the shadow right up to the silhouette instead of a bright
    // gap. Arch / split-foot openings (soft 128 fill at the base row) are skipped.
    if (((gy < 0.0) && (u_anchor_info.w > 1.5))) {
        float lip_rows = max(8.0, round((body_h * 0.16)));
        if ((gy >= (-lip_rows))) {
            float su_b = ((gx / sw) + 0.5);
            float sv_b = (((sh - base_off) - 0.5) / sh);
            if (((su_b >= 0.0) && (su_b <= 1.0))) {
                float base_a = texture(sprite_tex, vec2(su_b, sv_b)).a;
                if ((base_a >= 0.99)) {
                    cast_hit = max(cast_hit, base_a);
                }
            }
        }
    }

    // Soft analytic contact ellipse in channel G (separate from R so composite applies ~0.14 AO).
    float contact_hit = 0.0;
    if (((u_sway_meta.z > 0.05) && (u_anchor_info.w < 2.5))) {
        float foot_rx = (max(u_shadow_color.w, 2.0) * 0.72);
        contact_hit = contact_coverage(vec2(gx, gy), hover, foot_rx);
    }

    if (((cast_hit <= 0.001) && (contact_hit <= 0.001))) {
        discard;
    }

    // R = union cast coverage, G = union soft contact coverage (`BlendOperation::Max`).
    return vec4(cast_hit, contact_hit, 0.0, 1.0);
}

void vertex() {
    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;
    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);
    v_world_position = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
