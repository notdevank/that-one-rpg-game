// ============================================================================
// world_shadow_composite.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/shadow_composite.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader shadow_composite
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded, blend_mul;

// VertexOutput.world_position (Bevy mesh2d world px, Y up).
// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).
varying vec4 v_world_position;

// ---- Uniforms: struct ShadowCompositeUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Single-Pass Unified Shadow Composite (Linear Multiply Blend)
// Combines THREE shadow sources into ONE union opacity before multiplying ONCE onto the
// linear scene target (zero double-darkening puddles!) and quantises soft masks with a
// world-anchored 4x4 ordered Bayer dither for classic pixel-art halftone penumbrae:
//   - R of `shadow_mask_tex`: sprite/prop/explorer cast silhouette (Max-unioned)
//   - G of `shadow_mask_tex`: soft analytic contact ellipse (~0.14 AO, independent of sun)
//   - R of `relief_mask_tex`: screen-px-bounded terrain/cliff heightfield shadow (soft coverage)
//
// Formula: a = min(1 - (1 - a_cast)(1 - a_contact)(1 - a_cliff), 0.82)
//          out = mix(vec3(1.0), shadow_tint_linear, a)
//
// Modes (shadow_params.x):
//   0.0 = Off
//   1.0 = Crisp pixel-locked (default — snapped to virtual pixel centers, nearest taps)
//   2.0 = Dithered penumbra (5-tap micro-softening quantised by the 4x4 Bayer halftone)

// (shadow_mode, softness_px, cast_alpha, cliff_enabled 0/1)
uniform vec4 u_shadow_params = vec4(0.0, 0.0, 0.0, 0.0);

// (mask_w, mask_h, light_strength, unused)
uniform vec4 u_view_info = vec4(0.0, 0.0, 0.0, 0.0);

// (shadow_tint_r, shadow_tint_g, shadow_tint_b, unused) — LINEAR multiply color
// (authored in sRGB for hue-shifted shade preserving warm-umber outlines, converted once).
uniform vec4 u_shadow_tint = vec4(0.0, 0.0, 0.0, 0.0);

// (relief_origin_x, relief_origin_y, relief_w, relief_h) in screen px (y down).
// When relief_w <= 0, cliff shadows are skipped (e.g. shader_lab or relief off).
uniform vec4 u_relief_rect = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: shadow_mask_tex
uniform sampler2D shadow_mask_tex : filter_nearest, repeat_disable;

// binding 3: relief_mask_tex
uniform sampler2D relief_mask_tex : filter_nearest, repeat_disable;

// Camera view -> world conversion for world_position: (snapped.x, snapped.y, zoom, 0).
uniform vec4 u_view_cam = vec4(0.0, 0.0, 1.0, 0.0);

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels so the
// halftone sticks to the ground instead of crawling as the camera scrolls.
float bayer4(ivec2 p) {
    float m[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

    int idx = (((p.y & 3) * 4) + (p.x & 3));
    return ((m[idx] + 0.5) / 16.0);
}

// Unbiased ordered-dither quantiser: snaps `x` to steps of `q` with a Bayer threshold so
// smooth shadow falloff turns into crisp 0 / 25 / 50 / 75 / 100 % pixel-art halftone dots.
float dither_q(float x, float q, float b) {
    float s = (max(x, 0.0) / max(q, 0.0001));
    float lo = floor(s);
    return clamp(((lo + step(b, (s - lo))) * q), 0.0, 1.0);
}

vec4 render_pixel(vec2 uv_in) {
    float mode = u_shadow_params.x;
    if ((mode < 0.5)) {
        return vec4(1.0, 1.0, 1.0, 1.0);
    }

    float lstr = clamp(u_view_info.z, 0.0, 1.0);
    vec2 view = max(u_view_info.xy, vec2(1.0, 1.0));
    vec2 texel = vec2((1.0 / view.x), (1.0 / view.y));
    vec2 px_uv = ((floor((uv_in * view)) + vec2(0.5)) * texel);
    vec2 screen_pos = vec2(v_world_position.x, (-v_world_position.y));
    float bayer = bayer4(ivec2(floor(screen_pos)));

    float cast_mask = 0.0;
    float contact_mask = 0.0;
    if ((mode < 1.5)) {
        // Crisp pixel-locked unified shadow silhouette (default).
        vec4 s = texture(shadow_mask_tex, px_uv);
        cast_mask = s.r;
        contact_mask = s.g;
    } else {
        // Gentle pixel-friendly 5-tap micro-softening on the cast channel only;
        // contact stays crisp and grounded underneath feet/roots/rocks.
        float soft = clamp(u_shadow_params.y, 0.25, 1.5);
        vec2 r = (max(round(soft), 1.0) * texel);
        vec4 center = texture(shadow_mask_tex, px_uv);
        float sum = (center.r * 0.44);
        sum += (texture(shadow_mask_tex, (px_uv + vec2(r.x, 0.0))).r * 0.14);
        sum += (texture(shadow_mask_tex, (px_uv - vec2(r.x, 0.0))).r * 0.14);
        sum += (texture(shadow_mask_tex, (px_uv + vec2(0.0, r.y))).r * 0.14);
        sum += (texture(shadow_mask_tex, (px_uv - vec2(0.0, r.y))).r * 0.14);
        // Ordered-dither the softened penumbra into crisp halftone levels.
        cast_mask = dither_q(clamp(sum, 0.0, 1.0), 0.25, bayer);
        contact_mask = center.g;
    }
    // Contact ellipse falls off smoothly; dither it into 4 halftone steps (grounding AO).
    contact_mask = dither_q(contact_mask, 0.25, bayer);

    // Terrain/cliff heightfield shadow sampled in world screen pixels, then quantised with
    // the same 4x4 ordered halftone (classic stippled cliff shadow edge).
    float cliff_mask = 0.0;
    if ((((u_shadow_params.w > 0.5) && (u_relief_rect.z > 1.0)) && (u_relief_rect.w > 1.0))) {
        vec2 r_uv = ((screen_pos - u_relief_rect.xy) / u_relief_rect.zw);
        if (((((r_uv.x >= 0.0) && (r_uv.y >= 0.0)) && (r_uv.x <= 1.0)) && (r_uv.y <= 1.0))) {
            vec2 r_dims = u_relief_rect.zw;
            vec2 r_snapped = ((floor((r_uv * r_dims)) + vec2(0.5)) / r_dims);
            cliff_mask = dither_q(texture(relief_mask_tex, r_snapped).r, 0.25, bayer);
        }
    }

    float cast_alpha = clamp(u_shadow_params.z, 0.0, 0.85);
    // Gate cast & cliff shadows by `light_strength` so the sun<->moon flip at L.y=0 never pops.
    // Keep morning/golden-hour shadows rich and readable while still fading cleanly through 0.
    float light_gate = (smoothstep(0.02, 0.16, lstr) * (0.58 + (0.42 * lstr)));
    float a_cast = ((cast_mask * cast_alpha) * light_gate);
    float a_cliff = (((cliff_mask * cast_alpha) * 0.78) * light_gate);
    // Subtle grounding contact shadow independent of sun angle/strength.
    float a_contact = (contact_mask * 0.22);

    // 3-way union alpha: NEVER double-darkens overlapping cast + contact + cliff!
    float a = (1.0 - (((1.0 - a_cast) * (1.0 - a_contact)) * (1.0 - a_cliff)));
    a = min(a, 0.82);

    if ((a < 0.002)) {
        return vec4(1.0, 1.0, 1.0, 1.0);
    }

    vec3 mult = mix(vec3(1.0), u_shadow_tint.rgb, a);
    return vec4(mult, 1.0);
}

void vertex() {
    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;
    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);
    v_world_position = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
