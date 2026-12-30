// ============================================================================
// world_foliage_sway.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/foliage_sway.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader foliage_sway
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// VertexOutput.world_position (Bevy mesh2d world px, Y up).
// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).
varying vec4 v_world_position;

// ---- Uniforms: struct FoliageUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Terrain Foliage & Prop Shader (research-backed ground-up rebuild)
//   - World-space coherent travelling-wave breeze + 2-octave gust field (continuous time,
//     single spatial pixel-snap so neighbours sway together like one wind field).
//   - Smooth C1 `bend_weight(h, h0)` (fixed tree trunks, zero kink at crown join).
//   - Smooth C1 player proximity brush (no `sign()` flip discontinuity).
//   - Per-pixel terrain occlusion depth test against the relief heightfield.
//   - Ordered-dithered 3-band rock silhouette bevel ONLY on rocks (pixel-art halftone facets;
//     preserves hand-painted foliage art!).
//   - OKLab outline-gated 1px rim light on canopies only (never on trunks, `#281c0d` outlines
//     or bright highlights!).
//   - Two-layer tree crowns: a front-layer quad (same sprite texture) only draws pixels below
//     a wavy tier-groove cut row, sways with a lagged phase and a calmer amplitude, so the
//     upper crown leads and the lower boughs trail behind it.
//   - Crisp HDR emissive strictly on glowcap caps / fire cores (drives tight bloom).

// (elapsed_secs, wind_strength, wind_gust, sway_mode: 0 off / 1 pixel / 2 smooth)
uniform vec4 u_time_and_wind = vec4(0.0, 0.0, 0.0, 0.0);

// (sway_amp_px, sway_freq, phase_seed, kind: 0 rigid / 1 tree / 2 bush / 3 crystal / 4 fire)
uniform vec4 u_sway_params = vec4(0.0, 0.0, 0.0, 0.0);

// (sprite_w_px, sprite_h_px, quad_w_px, quad_h_px)
uniform vec4 u_size_info = vec4(0.0, 0.0, 0.0, 0.0);

// (player_rel_x_px, player_rel_y_px, push_radius_px, push_strength)
uniform vec4 u_player_push = vec4(0.0, 0.0, 0.0, 0.0);

// (light_x, light_y, light_z, light_strength)
uniform vec4 u_light_dir = vec4(0.0, 0.0, 0.0, 0.0);

// (rim_enabled, emissive_boost, night_factor, unused)
uniform vec4 u_fx_flags = vec4(0.0, 0.0, 0.0, 0.0);

// (r, g, b, alpha)
uniform vec4 u_tint = vec4(0.0, 0.0, 0.0, 0.0);

// (light_dx_px, light_dy_px, radius_px, intensity)
uniform vec4 u_point_light = vec4(0.0, 0.0, 0.0, 0.0);

// (r, g, b, unused)
uniform vec4 u_point_color = vec4(0.0, 0.0, 0.0, 0.0);

// (view_origin_x, view_origin_y, view_w, view_h) of the terrain elevation view
uniform vec4 u_occlusion_view = vec4(0.0, 0.0, 0.0, 0.0);

// (base_world_y, depth_bias_px, occluder_enabled, base_ground_z)
uniform vec4 u_occlusion_params = vec4(0.0, 0.0, 0.0, 0.0);

// (layer: 0 normal/back, 1 front crown layer, split_row_px, wave_phase, ground_rows)
uniform vec4 u_layer_info = vec4(0.0, 0.0, 0.0, 0.0);

// Stone-ramp swatches for the baked rock shading (linear RGB, darkest -> lightest).
uniform vec4 u_rock_ramp[8];

// (ramp_len, 0, 0, 0): 0 hands a rock to the analytic fallback shading.
uniform vec4 u_rock_info = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: sprite_tex
uniform sampler2D sprite_tex : source_color, filter_nearest, repeat_disable;

// binding 3: occlusion_tex
uniform sampler2D occlusion_tex : filter_nearest, repeat_disable;

// binding 5: rock_data_tex
uniform sampler2D rock_data_tex : filter_nearest, repeat_disable;

// Camera view -> world conversion for world_position: (snapped.x, snapped.y, zoom, 0).
uniform vec4 u_view_cam = vec4(0.0, 0.0, 1.0, 0.0);

// ---- Constants ----
const float TAU_w = 6.2831853;
// Light pivot = 0.5 + 0.5 * (0.60 / sqrt(0.95^2 + 0.60^2)) - 0.01: maps a camera-facing rock
// face to ramp shift 0 (clean, un-dithered face) while balancing the outward-leaning bevel
// normals so sun-facing and shaded sides get equal ramp response.
const float ROCK_LIGHT_LEVEL = 0.747033;

float cbrt_s(float x) {
    return (sign(x) * pow(abs(x), (1.0 / 3.0)));
}

float oklab_l(vec3 c) {
    float l = (((0.4122214708 * c.r) + (0.5363325363 * c.g)) + (0.0514459929 * c.b));
    float m = (((0.2119034982 * c.r) + (0.6806995451 * c.g)) + (0.1073969566 * c.b));
    float s = (((0.0883024619 * c.r) + (0.2817188376 * c.g)) + (0.6299787005 * c.b));
    return (((0.2104542553 * cbrt_s(l)) + (0.7936177850 * cbrt_s(m))) - (0.0040720468 * cbrt_s(s)));
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to sprite-local pixels so
// the dithered rock facet pattern stays locked to the rock (never shimmers or scrolls).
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

// Plateau-preserving ordered-dither quantiser: `x` snaps to one of `steps + 1` flat tones,
// and only values in a narrow window (`width` either side of halfway) get the 4x4 halftone
// stipple that bridges two neighbouring tones. Keeps flat painted faces clean while light
// transitions read as crisp pixel-art dithering.
float dither_flat(float x, float steps, float width, float b) {
    float s = (clamp(x, 0.0, 1.0) * steps);
    float lo = min(floor(s), (steps - 1.0));
    float f = (s - lo);
    float steep = smoothstep((0.5 - width), (0.5 + width), f);
    return ((lo + step(b, steep)) / steps);
}

float hash21(vec2 p) {
    vec3 p3 = fract((vec3(p.x, p.y, p.x) * 0.1031));
    p3 = (p3 + dot(p3, (p3.yzx + vec3(33.33))));
    return fract(((p3.x + p3.y) * p3.z));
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

// World-space travelling-wave breeze + 2-octave gust field (continuous time, zero 10Hz stutter).
// `freq` is the species' stiffness/tempo (pines slow and stiff, acacias light and quick) and
// `phase_lag` is the front-crown layer's delay relative to the back layer.
vec2 wind_disp_px(vec2 world_base, float t, float amp_px, float wind, float kind, float freq, float phase_lag) {
    vec2 wdir = normalize(vec2(0.94, 0.34));
    float lambda = (((kind < 1.5)) ? (225.0) : (175.0));
    float speed = ((((kind < 1.5)) ? (66.0) : (52.0)) * max(freq, 0.05));
    float k = (TAU_w / lambda);
    float phase = (((dot(wdir, world_base) * k) - ((t * speed) * k)) + phase_lag);
    float jitter = ((hash21(floor((world_base * 0.25))) - 0.5) * 0.4);
    float wave = sin((phase + jitter));
    vec2 perp = vec2((-wdir.y), wdir.x);
    float ripple = sin((((phase * 2.17) + (jitter * 2.0)) + ((dot(perp, world_base) * k) * 1.5)));
    float gust_scale = (1.0 / 380.0);
    vec2 gp = ((world_base * gust_scale) - (wdir * ((t * 110.0) * gust_scale)));
    float g = ((vnoise(gp) * 0.75) + (vnoise(((gp * 2.03) + vec2(19.7, 7.3))) * 0.25));
    float gust = smoothstep(0.42, 0.80, g);
    float drive = clamp((((0.55 * wave) + (0.15 * ripple)) + (0.55 * gust)), (-1.0), 1.0);
    return (wdir * ((amp_px * wind) * drive));
}

float bend_weight(float h, float h0) {
    float x = clamp(((h - h0) / max((1.0 - h0), 0.0001)), 0.0, 1.0);
    return ((x * x) * (3.0 - (2.0 * x)));
}

vec4 sample_padded(vec2 suv) {
    if (((((suv.x < 0.0) || (suv.x > 1.0)) || (suv.y < 0.0)) || (suv.y > 1.0))) {
        return vec4(0.0, 0.0, 0.0, 0.0);
    }
    return texture(sprite_tex, suv);
}

// Perceptual painted height of a rock texel for the facet-emboss normal: cube-root of
// linear luminance so bright painted planes read high and dark seams read low. Transparent
// neighbours fall back to the centre height so the silhouette edge only feeds the dome.
float rock_paint_height(vec2 suv, float fallback) {
    vec4 s = sample_padded(suv);
    if ((s.a < 0.5)) {
        return fallback;
    }
    float l = max(dot(s.rgb, vec3(0.2126, 0.7152, 0.0722)), 0.0);
    return pow(l, 0.3333333);
}

vec4 render_pixel(vec2 uv_in) {
    float t = u_time_and_wind.x;
    float wind = u_time_and_wind.y;
    float sway_mode = u_time_and_wind.w;

    float amp_px = u_sway_params.x;
    float freq = max(u_sway_params.y, 0.05);
    float seed = u_sway_params.z;
    float kind = u_sway_params.w;
    float layer = u_layer_info.x;
    float split_y = u_layer_info.y;
    float wave_phase = u_layer_info.z;
    float ground_rows = u_layer_info.w;

    float sw = max(u_size_info.x, 1.0);
    float sh = max(u_size_info.y, 1.0);
    float qw = max(u_size_info.z, sw);
    float qh = max(u_size_info.w, sh);

    // Map padded quad UV into unpadded sprite UV (bottom-anchored so feet/trunk stay pinned).
    float pad_x = ((qw - sw) * 0.5);
    float pad_top = (qh - sh);
    vec2 qpx = vec2((uv_in.x * qw), (uv_in.y * qh));
    vec2 spx = vec2((qpx.x - pad_x), (qpx.y - pad_top));
    float h_norm = clamp((1.0 - (spx.y / sh)), 0.0, 1.0);

    // Rocks planted partially into the ground: `ground_rows` carries the buried row count
    // (the effective base offset), so everything below the ground line stays hidden.
    if (((((kind < 0.5) && (layer < 0.5)) && (ground_rows > 0.5)) && (spx.y >= (sh - ground_rows)))) {
        discard;
    }

    // Recover prop ground anchor in world Y-up coords so wind sweeps coherently across the world.
    vec2 world_base = vec2((v_world_position.x - ((uv_in.x - 0.5) * qw)), (v_world_position.y - ((1.0 - uv_in.y) * qh)));

    // ---- Summed wind + player brush, snapped ONCE in virtual pixels ----
    vec2 disp = vec2(0.0, 0.0);
    if ((((sway_mode > 0.5) && (kind > 0.5)) && (kind < 2.5))) {
        float h0 = (((kind < 1.5)) ? (0.32) : (0.0));
        float w = bend_weight(h_norm, h0);
        float layer_lag = (((layer > 0.5)) ? (1.15) : (0.0));
        vec2 wd = wind_disp_px(world_base, t, amp_px, wind, kind, freq, layer_lag);
        float lean = (wd.x * w);
        disp.x += lean;
        // Inverted-pendulum arc: the crown dips a touch as it leans instead of sliding flat.
        disp.y -= (abs(lean) * 0.22);
        if ((kind < 1.5)) {
            disp.y += (((sin((((t * 1.6) + (spx.x * 0.14)) + (world_base.x * 0.03))) * 0.35) * wind) * w);
        }
    }

    // Smooth C1 player brush on bushes, reeds & grass (no sign() flip discontinuity).
    if ((((kind > 1.5) && (kind < 2.5)) && (u_player_push.w > 0.01))) {
        vec2 d = (-u_player_push.xy);
        // vector from player to prop base (x right, y up)
        float dist = length(d);
        float rad = max(u_player_push.z, 1.0);
        float x = clamp((1.0 - (dist / rad)), 0.0, 1.0);
        float fall = ((x * x) * (3.0 - (2.0 * x)));
        float dir_x = (d.x / max(dist, 4.0));
        disp.x += (((dir_x * fall) * u_player_push.w) * bend_weight(h_norm, 0.0));
        disp.y -= ((fall * 0.6) * bend_weight(h_norm, 0.0));
    }

    // Animated flame sway for fire sprites.
    if ((kind > 3.5)) {
        disp.x += (((sin((((t * 7.5) + (h_norm * 5.0)) + (seed * 3.0))) * 1.25) * h_norm) + ((wind * 1.6) * h_norm));
    }

    if (((sway_mode > 0.5) && (sway_mode < 1.5))) {
        disp.x = round(disp.x);
        disp.y = round(disp.y);
    }

    // Front crown layer: keep only the sprite pixels below a wavy cut row through a dark
    // canopy tier groove (never the baked ground-shadow rows). The cut is anchored to the
    // swayed source pixel so the mask travels with the layer's own art.
    if ((layer > 0.5)) {
        float sx = (spx.x - disp.x);
        float sy = (spx.y + disp.y);
        float cut_y = (split_y + round(((1.6 * sin(((sx * 0.23) + wave_phase))) + (0.9 * sin(((sx * 0.61) + (wave_phase * 1.9)))))));

        float body_bottom = (sh - clamp(ground_rows, 0.0, (sh * 0.35)));
        if (((sy < cut_y) || (sy >= body_bottom))) {
            discard;
        }
    }

    vec2 suv = vec2(((spx.x - disp.x) / sw), ((spx.y + disp.y) / sh));
    vec4 base = sample_padded(suv);
    if ((base.a < 0.05)) {
        discard;
    }

    // ---- Per-pixel terrain occlusion depth test against relief heightfield ----
    if ((u_occlusion_params.z > 0.5)) {
        vec2 screen_pos = vec2(v_world_position.x, (-v_world_position.y));
        vec2 rel = (screen_pos - u_occlusion_view.xy);
        ivec2 dims = ivec2(int(u_occlusion_view.z), int(u_occlusion_view.w));
        ivec2 texel = ivec2(floor(rel));
        if (((((texel.x >= 0) && (texel.y >= 0)) && (texel.x < dims.x)) && (texel.y < dims.y))) {
            float terrain_z = (texelFetch(occlusion_tex, texel, 0).r * 255.0);
            float sprite_z = max((u_occlusion_params.x + v_world_position.y), u_occlusion_params.w);
            if ((terrain_z > (sprite_z + u_occlusion_params.y))) {
                discard;
            }
        }
    }

    vec3 day_lin = (base.rgb * u_tint.rgb);
    vec3 col = day_lin;
    vec3 sun = normalize(u_light_dir.xyz);
    float lstr = clamp(u_light_dir.w, 0.0, 1.0);
    float night = clamp(u_fx_flags.z, 0.0, 1.0);
    float L_ok = oklab_l(day_lin);
    // Gate extra lighting/rim OFF dark painted outlines (#281c0d) and bright highlights!
    float not_outline = smoothstep(0.26, 0.40, L_ok);
    float not_overbright = (1.0 - smoothstep(0.72, 0.90, L_ok));

    // ---- Light-driven rock shading (ONLY rocks; preserves painted foliage) ----
    // Two paths share the same idea: light the rock with the live sun/moon projected onto
    // the billboard plane and quantise the illumination into ordered-dither bands.
    //
    // Scatter rocks carry a baked data texture (see `rock_shade.rs`): a tangent normal from an
    // exact silhouette distance field + painted-luminance emboss, a ridge/cavity bias and a
    // per-pixel index into the sprite's own stone ramp. The light value picks a ramp SWATCH
    // (darkest -> lightest) with a plateau-preserving 4x4 Bayer dither only across band
    // transitions, so shaded rocks stay inside their authored palette (cool shadows, warm
    // lights) and flat painted faces stay clean. Light outline / moss / accent pixels keep
    // their painted colour.
    //
    // Ground world-life rocks (no baked data) fall back to the analytic path: silhouette dome
    // (8 directions x 3 occupancy rings) + painted emboss + a multiplicative cool/warm band.
    if (((u_fx_flags.x > 0.5) && (kind < 0.5))) {
        float rock_body_h = max((sh - ground_rows), 1.0);
        vec2 uv_n = vec2(((((spx.x + 0.5) / sw) * 2.0) - 1.0), ((clamp(((spx.y + 0.5) / rock_body_h), 0.0, 1.0) * 2.0) - 1.0));

        float bayer = bayer4(ivec2(floor(spx)));
        if ((u_rock_info.x > 1.5)) {
            vec2 rock_px = floor(spx);
            vec2 data_uv = ((rock_px + vec2(0.5, 0.5)) / vec2(sw, sh));
            vec4 data = texture(rock_data_tex, data_uv);
            int tone_code = int(round((data.a * 255.0)));
            if ((tone_code > 0)) {
                // Baked tangent normal (bevel + painted emboss) + broad across-body volume tilt.
                vec2 nxy = (((data.rg * 2.0) - 1.0) + (uv_n * 0.55));
                vec3 n = normalize(vec3(nxy, 1.0));
                // Live sun/moon ground direction blended with the art's painted top-left key;
                // the fixed up-axis component keeps a flat face at a constant light level all day.
                vec2 planar = normalize(vec2(sun.x, sun.z));
                vec2 key_xz = normalize(((planar * 0.85) + (vec2((-0.7071), (-0.7071)) * 0.15)));
                vec3 key = normalize(vec3((key_xz.x * 0.95), (key_xz.y * 0.95), 0.60));
                float ndl = dot(n, key);
                // Ridge/cavity bias: painted ridges catch more light, crevices fall into shade.
                float bias = ((data.b - 0.5) * 2.0);
                float tlit = clamp((0.5 + (((((ndl * 0.5) + 0.5) + (bias * 0.10)) - ROCK_LIGHT_LEVEL) * 2.2)), 0.0, 1.0);

                // Narrow dithered transitions: flat faces snap to a tone, the terminator between
                // two tones is bridged by the 4x4 halftone stipple (sprite-locked, never shimmers).
                float band = dither_flat(tlit, 4.0, 0.09, bayer);
                int shift = (int(round((band * 4.0))) - 2);
                int ramp_len = int(round(u_rock_info.x));
                int idx = clamp(((tone_code - 1) + shift), 0, (ramp_len - 1));
                col = (u_rock_ramp[idx].rgb * u_tint.rgb);
            } else {
                // Outline ink, moss caps, crystals and other accents keep their painted colour.
                col = day_lin;
            }
        } else {
            vec2 texel_2 = vec2((1.0 / sw), (1.0 / sh));
            float r1 = clamp((min(sw, sh) * 0.09), 2.0, 4.5);
            vec2 dirs[8] = vec2[8](vec2(1.0, 0.0), vec2(0.7071, 0.7071), vec2(0.0, 1.0), vec2((-0.7071), 0.7071), vec2((-1.0), 0.0), vec2((-0.7071), (-0.7071)), vec2(0.0, (-1.0)), vec2(0.7071, (-0.7071)));

            vec2 dome_out = vec2(0.0);
            for (int i = 0; (i < 8); i = (i + 1)) {
                vec2 d_2 = dirs[i];
                float e1 = (((sample_padded((suv + (d_2 * (r1 * texel_2)))).a > 0.65)) ? (0.0) : (1.0));
                float e2 = (((sample_padded((suv + (d_2 * ((r1 * 2.0) * texel_2)))).a > 0.65)) ? (0.0) : (1.0));
                float e3 = (((sample_padded((suv + (d_2 * ((r1 * 3.0) * texel_2)))).a > 0.65)) ? (0.0) : (1.0));
                dome_out += (d_2 * ((e1 + (e2 * 0.55)) + (e3 * 0.30)));
            }
            // Broad volume tilt: pixels near the sprite's right/top lean their normal outward,
            // so the whole rock (not just its silhouette edge) receives a sun-facing gradient.
            // Volume tilt spans the visible (unburied) body, not the hidden rows.
            float rock_body_h_2 = max((sh - ground_rows), 1.0);
            vec2 uv_n_2 = vec2(((((spx.x + 0.5) / sw) * 2.0) - 1.0), ((clamp(((spx.y + 0.5) / rock_body_h_2), 0.0, 1.0) * 2.0) - 1.0));

            vec2 bevel = (((dome_out / 1.85) * 0.85) + (uv_n_2 * 0.42));

            // Painted facet emboss: central differences of the art's own luminance at 1-2 px.
            float re = clamp(round((min(sw, sh) * 0.05)), 1.0, 2.0);
            float lum_c = max(dot(day_lin, vec3(0.2126, 0.7152, 0.0722)), 0.0);
            float h0_2 = pow(lum_c, 0.3333333);
            float dhx = (rock_paint_height((suv + vec2((re * texel_2.x), 0.0)), h0_2) - rock_paint_height((suv - vec2((re * texel_2.x), 0.0)), h0_2));

            float dhy = (rock_paint_height((suv + vec2(0.0, (re * texel_2.y))), h0_2) - rock_paint_height((suv - vec2(0.0, (re * texel_2.y))), h0_2));

            vec2 emboss = (vec2((-dhx), (-dhy)) * 3.4);

            // Tangent-space normal (x right, y down, z toward the viewer).
            vec3 n_2 = normalize(vec3((bevel.x + emboss.x), (bevel.y + emboss.y), 1.0));

            // Billboards live in screen x / screen y; the sun's ground direction is (sun.x, sun.z)
            // with +z = south = down-screen, so the plane light is (sun.x, sun.z). A little up-axis
            // bias keeps front faces readable from high noon through low sunset.
            vec2 planar_2 = normalize(vec2(sun.x, sun.z));
            vec3 key_2 = normalize(vec3((planar_2.x * 0.95), (planar_2.y * 0.95), (0.45 + (0.55 * max(sun.y, 0.0)))));

            float ndl_2 = dot(n_2, key_2);
            float tlit_2 = clamp(((((ndl_2 * 0.5) + 0.5) - 0.42) / 0.56), 0.0, 1.0);

            // Sprite-locked 4x4 Bayer quantiser with flat plateaus: lit values snap to the nearest
            // of the 4 tones unless they sit around a halfway transition, where the halftone
            // stipple bridges the two tones (clean painted faces, dithered light transitions).
            float bayer_2 = bayer4(ivec2(floor(spx)));
            float band_2 = dither_flat(tlit_2, 4.0, 0.18, bayer_2);
            float shade = mix(0.80, 1.12, band_2);
            vec3 band_tint = mix(vec3(0.86, 0.93, 1.10), vec3(1.08, 1.02, 0.93), band_2);

            // Painted moss / foliage caps keep their own colours (dither noise would break them);
            // outline pixels never lighten.
            float moss = smoothstep(0.015, 0.07, (base.g - max(base.r, base.b)));
            // Stronger in daylight, gentler under the dimmer moon.
            float amp = (((0.62 + (0.32 * lstr)) * not_outline) * (1.0 - (0.85 * moss)));
            vec3 raw = (band_tint * shade);
            vec3 dark_mul = min(raw, vec3(1.0));
            vec3 bright_mul = ((max(raw, vec3(1.0)) - vec3(1.0)) * not_overbright);
            col *= (mix(vec3(1.0), dark_mul, amp) + (bright_mul * amp));
        }
    }

    // ---- OKLab outline-gated 1px rim light (never on outlines or painted highlights!) ----
    if (((u_fx_flags.x > 0.5) && (kind < 2.5))) {
        vec2 texel_3 = vec2((1.0 / sw), (1.0 / sh));
        // Rocks use the same plane light as their form shading (sun.x, sun.z); trees keep
        // the original upward-biased rim direction.
        vec2 rim_dir = (((kind < 0.5)) ? (vec2(sun.x, sun.z)) : (vec2(sun.x, (-max(sun.y, 0.25)))));

        vec2 sun_step = normalize(rim_dir);
        float a_sun = sample_padded((suv + (sun_step * texel_3))).a;
        float a_top = sample_padded((suv + vec2(0.0, (-texel_3.y)))).a;
        float edge_sun = clamp((1.0 - a_sun), 0.0, 1.0);
        float edge_top = (clamp((1.0 - a_top), 0.0, 1.0) * 0.55);
        // Trees: only canopy catches rim light — the low central trunk column (bottom 42 %
        // of the sprite's centre) stays solid, while side boughs near the ground still catch.
        float cx_dist = (abs((spx.x - (sw * 0.5))) / max(sw, 1.0));
        float trunk_core = ((1.0 - smoothstep(0.22, 0.42, h_norm)) * (1.0 - smoothstep(0.10, 0.22, cx_dist)));

        float canopy_gate = (((kind < 1.5)) ? ((1.0 - trunk_core)) : (1.0));
        float rim = ((((max(edge_sun, edge_top) * (0.35 + (0.65 * h_norm))) * canopy_gate) * not_outline) * not_overbright);
        // Cool moon blue at night, warm amber-gold at low sun, subtle at noon.
        float low_sun = clamp((1.0 - ((sun.y - 0.15) / 0.55)), 0.0, 1.0);
        float rim_strength = (((night > 0.35)) ? (0.16) : (mix(0.03, 0.13, low_sun)));
        vec3 rim_col = mix(vec3(1.00, 0.62, 0.28), vec3(0.30, 0.50, 0.98), night);
        float cap = (((kind < 0.5)) ? (0.18) : (0.14));
        col += (rim_col * min(((rim * lstr) * rim_strength), cap));
    }

    // ---- Dynamic point-light bounce (6-step quantized, strictly non-HDR) ----
    float p_rad = u_point_light.z;
    float p_int = u_point_light.w;
    if (((p_rad > 1.0) && (p_int > 0.001))) {
        vec2 px_local = vec2((spx.x - (sw * 0.5)), (sh - spx.y));
        float d_3 = length((px_local - u_point_light.xy));
        float fall_2 = pow(clamp((1.0 - (d_3 / p_rad)), 0.0, 1.0), 2.0);
        float qfall = (ceil((fall_2 * 6.0)) / 6.0);
        float k_mat = (((kind < 0.5)) ? (0.28) : (0.16));
        col += (((((day_lin * u_point_color.rgb) * qfall) * min(p_int, 0.65)) * k_mat) * not_outline);
    }

    // ---- HDR emissive glow (strictly glowcap caps / fire cores > 1.0 for tight Bloom) ----
    float e_boost = u_fx_flags.y;
    if ((((kind > 2.5) && (kind < 3.5)) && (e_boost > 0.01))) {
        float pulse = (0.90 + (0.10 * sin(((t * 2.6) + (seed * 9.0)))));
        float glow_sig = max(base.b, (base.g * 0.9));
        float mask = smoothstep(0.22, 0.58, glow_sig);
        float phase_gain = mix(0.20, 1.0, night);
        col += (((((vec3(0.30, 1.60, 2.10) * mask) * e_boost) * pulse) * phase_gain) * 1.45);
    } else if (((kind > 3.5) && (e_boost > 0.01))) {
        float flick = ((0.86 + (0.14 * sin((t * 17.0)))) + (0.08 * sin(((t * 29.0) + 1.4))));
        float core = smoothstep(0.28, 0.72, base.r);
        vec3 flame_hdr = mix(vec3(1.8, 0.75, 0.18), vec3(2.4, 1.85, 0.85), core);
        col += (((flame_hdr * core) * e_boost) * flick);
    }

    return vec4(col, (base.a * u_tint.a));
}

void vertex() {
    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;
    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);
    v_world_position = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
