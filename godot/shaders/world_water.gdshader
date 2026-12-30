// ============================================================================
// world_water.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/world_water.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader world_water
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// ---- Uniforms: struct WaterUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Dedicated Open-World Water Shader for `smooth_terrain` (`--bin terrain`).
// Extracted from the 4,276-line `water_pixel.wesl` megashader (which took 10+ s on
// NVIDIA Vulkan to JIT-compile dead code for the 6 fixed scenes!). This focused shader
// compiles in milliseconds and implements the full research-backed pixel-art water stack:
//   - Beer-Lambert per-channel absorption (`clear=(2.20,0.65,0.28)`, `est=(0.95,0.78,0.55)`)
//   - 5-stop day/night scatter ramps + smooth depth grading
//   - Sparse crossing Voronoi caustics multiplied into bed pre-absorption (inland only)
//   - Art-directed Fresnel sky sheen (equirect `sky_tex`)
//   - Stepped 8-fps integer X-only row-shear bank/cliff & planar sprite reflections (`cloud_tex`)
//   - 6-fps SDF-style shoreline foam rim + 1px dark waterline contact line
//   - Beach swash + glistening wet-sand residue, swamp duckweed, river flow dashes.
//   - Inland water: world-anchored 4x4 ordered Bayer dither on depth contours, scatter ramp,
//     swash/wet-sand alpha, reflection fades, foam edge and sky sheen.
//   - Rivers: sparse flow-advected 4x4 ordered-dither dashes so the current reads as small
//     moving dithered streaks (no bright glint patches, no solid current threads).
//   - Open ocean: one calm base tone (no depth gradient); ordered-dither wave trains
//     rolling shoreward; smooth sky sheen + sparse glints.

uniform vec4 u_time_and_params = vec4(0.0, 0.64, 1.95, 1.0);

uniform vec4 u_visual_params = vec4(0.042, 0.44, 0.36, 1.0);

uniform vec4 u_ambient_and_grid = vec4(0.085, 1.0, 480.0, 270.0);

uniform vec4 u_cenote_bounds = vec4(240.0, 135.0, 240.0, 135.0);

uniform vec4 u_waterfall = vec4(0.0, 0.0, 0.0, 0.0);

uniform vec4 u_char_info = vec4(0.0, 0.0, 0.0, 0.0);

uniform vec4 u_char_anim = vec4(0.0, 0.0, 0.0, 0.0);

uniform vec4 u_sun_info = vec4(0.0, 1.0, 0.0, 1.0);

uniform vec4 u_flow_params = vec4(6.0, 32.0, 0.85, 0.0);

uniform vec4 u_sky_params = vec4(1.0, 0.62, 0.55, 1.0);

uniform vec4 u_sky_rot = vec4(1.0, 0.0, 1.0, 0.0);

uniform vec4 u_sky_mood = vec4(1.0, 0.0, 0.0, 0.53);

uniform vec4 u_sky_wind = vec4(7.0, 2.5, 0.0, 0.0);

uniform vec4 u_world_origin = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Additional uniform buffers (WGSL var<uniform> <buffer>: <Struct>),
//      flattened as <buffer>_<field> in struct order ----

// (world_screen_x, world_screen_y, age 0..1, strength); strength 0 = empty slot.
uniform vec4 wake_trail_points[14];

// (rain 0..1, snow 0..1, wind_x, wind_y)
uniform vec4 weather_params = vec4(0.0, 0.0, 7.0, 2.5);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: scene_tex
uniform sampler2D scene_tex : source_color, filter_nearest, repeat_disable;

// binding 3: meta_tex
uniform sampler2D meta_tex : filter_nearest, repeat_disable;

// binding 5: sim_tex
uniform sampler2D sim_tex : filter_nearest, repeat_disable;

// binding 7: flow_tex
uniform sampler2D flow_tex : filter_nearest, repeat_disable;

// binding 9: sky_tex -- sky_pass mode 0 equirect (linear values, 512x256); no source_color
uniform sampler2D sky_tex : filter_linear, repeat_enable;

// binding 11: cloud_tex -- renamed binding: planar sprite-reflection target in the open world (384x64 cloud atlas is unused here)
uniform sampler2D cloud_tex : filter_nearest, repeat_disable;

float srgb_to_linear_ch(float c) {
    if ((c <= 0.04045)) {
        return (c / 12.92);
    }
    return pow(((c + 0.055) / 1.055), 2.4);
}

vec3 srgb_rgb(float r, float g, float b) {
    return vec3(srgb_to_linear_ch((r / 255.0)), srgb_to_linear_ch((g / 255.0)), srgb_to_linear_ch((b / 255.0)));
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels so the
// pixel-art halftone stays locked to the water surface while the camera scrolls.
float bayer4(ivec2 p) {
    float m[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

    int idx = (((p.y & 3) * 4) + (p.x & 3));
    return ((m[idx] + 0.5) / 16.0);
}

// Unbiased ordered-dither quantiser: snaps `x` to steps of `q` with a Bayer threshold so
// smooth gradients read as crisp pixel-art stipple (solid core -> dotted fade).
float dither_q(float x, float q, float b) {
    float s = (max(x, 0.0) / max(q, 0.0001));
    float lo = floor(s);
    return clamp(((lo + step(b, (s - lo))) * q), 0.0, 1.0);
}

float hash21(vec2 p) {
    vec3 p3 = fract((vec3(p.x, p.y, p.x) * 0.1031));
    float d = dot(p3, vec3((p3.y + 33.33), (p3.z + 33.33), (p3.x + 33.33)));
    return fract(((p3.x + p3.y) * d));
}

vec2 hash22(vec2 p) {
    vec2 k = vec2(0.3183099, 0.3678794);
    vec2 x = ((p * k) + k.yx);
    return fract(((16.0 * k) * fract(((x.x * x.y) * (x.x + x.y)))));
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

vec3 sample_sky(vec3 dir) {
    vec3 d = normalize(dir);
    float su = ((atan(d.x, (-d.z)) / 6.2831853) + 0.5);
    float sv = (acos(clamp(d.y, (-1.0), 1.0)) / 3.14159265);
    return texture(sky_tex, vec2(su, sv)).rgb;
}

// 5-stop day/night scatter colours (rich jewel tones, never muddy grey or flat white).
vec3 scatter_stop(uint i_in, float night) {
    vec3 day[5] = vec3[5](srgb_rgb(79.0, 157.0, 146.0), srgb_rgb(52.0, 135.0, 138.0), srgb_rgb(37.0, 111.0, 128.0), srgb_rgb(26.0, 85.0, 113.0), srgb_rgb(16.0, 58.0, 88.0));

    vec3 nights[5] = vec3[5](srgb_rgb(43.0, 76.0, 94.0), srgb_rgb(35.0, 63.0, 84.0), srgb_rgb(27.0, 51.0, 72.0), srgb_rgb(18.0, 40.0, 60.0), srgb_rgb(10.0, 26.0, 43.0));

    uint i = min(i_in, 4u);
    return mix(day[i], nights[i], clamp(night, 0.0, 1.0));
}

// 5-stop day/night scatter ramp (rich jewel tones, never muddy grey or flat white).
// Ordered-dithered between adjacent stops so inland water shows classic 4x4 halftone stipple.
vec3 scatter_ramp(float depth01, float night, float bayer) {
    float d = clamp(depth01, 0.0, 1.0);
    float v = (d * 4.0);
    uint i = min(uint(floor(v)), 3u);
    float fr = clamp((v - float(i)), 0.0, 1.0);
    uint idx = (((fr > bayer)) ? ((i + 1u)) : (i));
    return scatter_stop(idx, night);
}

vec3 ocean_palette(int band) {
    if ((band <= 0)) {
        return srgb_rgb(120.0, 228.0, 210.0);
    }
    if ((band == 1)) {
        return srgb_rgb(62.0, 200.0, 208.0);
    }
    if ((band == 2)) {
        return srgb_rgb(28.0, 152.0, 200.0);
    }
    if ((band == 3)) {
        return srgb_rgb(18.0, 100.0, 166.0);
    }
    return srgb_rgb(11.0, 58.0, 122.0);
}

vec3 river_palette(int band) {
    if ((band <= 0)) {
        return srgb_rgb(146.0, 240.0, 220.0);
    }
    if ((band == 1)) {
        return srgb_rgb(64.0, 200.0, 194.0);
    }
    if ((band == 2)) {
        return srgb_rgb(32.0, 152.0, 182.0);
    }
    if ((band == 3)) {
        return srgb_rgb(20.0, 100.0, 152.0);
    }
    return srgb_rgb(14.0, 58.0, 112.0);
}

vec3 world_swamp_palette(int band) {
    if ((band <= 0)) {
        return srgb_rgb(86.0, 150.0, 118.0);
    }
    if ((band == 1)) {
        return srgb_rgb(52.0, 114.0, 94.0);
    }
    if ((band == 2)) {
        return srgb_rgb(34.0, 82.0, 72.0);
    }
    if ((band == 3)) {
        return srgb_rgb(22.0, 56.0, 54.0);
    }
    return srgb_rgb(14.0, 38.0, 42.0);
}

vec3 lake_palette(int band) {
    if ((band <= 0)) {
        return srgb_rgb(148.0, 240.0, 220.0);
    }
    if ((band == 1)) {
        return srgb_rgb(60.0, 194.0, 200.0);
    }
    if ((band == 2)) {
        return srgb_rgb(27.0, 138.0, 184.0);
    }
    if ((band == 3)) {
        return srgb_rgb(20.0, 80.0, 144.0);
    }
    return srgb_rgb(11.0, 36.0, 84.0);
}

vec3 world_style_palette(int style, int band) {
    if (((style == 0) || (style == 1))) {
        return ocean_palette(band);
    }
    if ((style == 4)) {
        return river_palette(band);
    }
    if ((style == 5)) {
        return world_swamp_palette(band);
    }
    return lake_palette(band);
}

int depth_band(float d) {
    int b = 0;
    if ((d >= 0.15)) {
        b = 1;
    }
    if ((d >= 0.34)) {
        b = 2;
    }
    if ((d >= 0.56)) {
        b = 3;
    }
    if ((d >= 0.77)) {
        b = 4;
    }
    return b;
}

// Open oceans keep one calm base tone (no depth gradient or flat cel depth bands) and layer
// ordered-dither wave trains rolling shoreward on top; inland water keeps dithered depth bands.
// Shoreward ocean dither waves. `depth` grows offshore, so a phase of
// `depth * K + t * f` leaves crests fixed in phase while they advance toward lower depth —
// i.e. toward the shore. Wave-set gates open calm gaps and break each row into staggered
// arcs; every tone step (lit face, crest, back slope) is cut through the world-anchored
// 4x4 Bayer matrix so the waves read as crisp ordered-dither halftone, not a smooth gradient.
// `sea_f` weights the neighborhood style blend (pure ocean/beach = 1, never inland water).
vec3 ocean_dither_waves(vec3 col_in, vec2 wpos, float depth, float t, float bayer, float night, float sea_f, vec3 ocean_base) {

    vec3 col = col_in;
    // 10-fps stepping keeps the halftone advancing in crisp ~1px increments (no stipple boil).
    float tw = (floor((t * 10.0)) / 10.0);
    // Broad meander + slow drift: crests arc around headlands instead of tracing raw isobaths.
    float warp = (((vnoise(((wpos * 0.0085) + vec2(3.1, 1.7))) - 0.5) * 0.80) + ((vnoise(((wpos * 0.022) + vec2(7.3, (-2.1)))) - 0.5) * 0.30));

    // Crests roll shoreward (depth decreases toward land), meeting the shore at a slight angle.
    float phase = (((((depth * 9.0) + (tw * 0.21)) + warp) + (0.0028 * wpos.x)) + (0.0010 * wpos.y));
    float pf = (phase - floor(phase));
    float row = floor(phase);
    float near = (1.0 - smoothstep(0.10, 0.75, depth));
    // Wave-set packets: long calm gaps between sets, and each crest breaks into staggered arcs.
    // The gates open up nearer shore so breakers keep reaching the beach even where the
    // open-sea swell packet is between sets; the far offshore fades back to the calm base tone.
    float g_big = vnoise(((wpos * 0.010) + vec2((1.3 + (tw * 0.010)), ((-4.1) - (tw * 0.007)))));
    float g_seg = vnoise(((wpos * 0.030) + vec2((((row * 13.7) - 2.7) + (tw * 0.020)), (((row * 7.1) + 8.3) + (tw * 0.026)))));
    float gate = (smoothstep((0.44 - (0.16 * near)), (0.60 - (0.16 * near)), g_big) * smoothstep((0.42 - (0.12 * near)), (0.58 - (0.12 * near)), g_seg));

    float far = (1.0 - smoothstep(0.50, 0.86, depth));
    float strength = ((((gate * sea_f) * (0.56 + (0.52 * near))) * smoothstep(0.016, 0.050, depth)) * far);
    // Phase profile: crest at pf ~ 0 (wrapped), lit front face 0.52..0.96, back slope 0.04..0.42.
    float front = (smoothstep(0.52, 0.90, pf) * (1.0 - smoothstep(0.955, 1.0, pf)));
    float crest = max(smoothstep(0.955, 0.985, pf), (1.0 - smoothstep(0.025, 0.06, pf)));
    float back = ((1.0 - smoothstep(0.06, 0.42, pf)) * step(0.04, pf));
    // Tones ride the sea body's own day/night scatter ramp.
    vec3 wave_lo = mix(ocean_palette(0), scatter_stop(0u, night), 0.36);
    vec3 wave_mid = mix(ocean_palette(1), scatter_stop(1u, night), 0.36);
    vec3 wave_deep = mix(ocean_palette(3), scatter_stop(3u, night), 0.36);
    vec3 face_lit = mix(ocean_base, mix(wave_mid, wave_lo, 0.35), 0.72);
    vec3 crest_mid = mix(wave_mid, wave_lo, 0.50);
    vec3 crest_core = mix(mix(wave_mid, wave_lo, 0.65), srgb_rgb(230.0, 253.0, 247.0), (0.35 * (1.0 - night)));
    vec3 back_dk = mix(ocean_base, wave_deep, 0.48);
    // Ordered-dither halftone layers: 25% coverage steps, densest at the crest; the pale core
    // only solidifies inside strong packets so crests read as dashed foam, never solid strokes.
    float a_back = dither_q(((back * strength) * 1.15), 0.25, bayer);
    col = mix(col, back_dk, (a_back * 0.66));
    float a_front = dither_q(((front * strength) * 1.20), 0.25, bayer);
    col = mix(col, face_lit, (a_front * 0.92));
    float a_crest = dither_q(((crest * strength) * 1.45), 0.25, bayer);
    col = mix(col, crest_mid, (a_crest * 0.95));
    if ((((crest > 0.45) && (strength > 0.45)) && (bayer < 0.72))) {
        col = crest_core;
    }
    return col;
}

float voronoi_edge(vec2 p, float t) {
    vec2 n = floor(p);
    vec2 f = fract(p);
    float d1 = 8.0;
    float d2 = 8.0;
    for (int j = (-1); (j <= 1); j = (j + 1)) {
        for (int i = (-1); (i <= 1); i = (i + 1)) {
            vec2 g = vec2(float(i), float(j));
            vec2 rnd = hash22((n + g));
            vec2 off = (0.5 + (0.34 * sin((t + (6.2831 * rnd)))));
            vec2 r = ((g + off) - f);
            float d = dot(r, r);
            if ((d < d1)) {
                d2 = d1;
                d1 = d;
            } else if ((d < d2)) {
                d2 = d;
            }
        }
    }
    return (sqrt(d2) - sqrt(d1));
}

// Sparse crossing Voronoi caustic intersections (24-px cells, subtle pre-absorption web).
float caustic_web(vec2 p, float t, float seed, float y_scale) {
    vec2 pp = (vec2(p.x, (p.y / max(y_scale, 0.5))) / 24.0);
    float e1 = voronoi_edge(((pp + vec2((t * 0.08), ((-t) * 0.05))) + seed), (t * 0.72));
    float e2 = voronoi_edge(((((pp * 1.18) + vec2(((-t) * 0.06), (t * 0.07))) + seed) + 3.7), ((t * 0.65) + 1.9));
    float l1 = (1.0 - smoothstep(0.025, 0.085, e1));
    float l2 = (1.0 - smoothstep(0.025, 0.085, e2));
    // Keep primarily intersections & tight filaments so shallow water stays glassy, not busy.
    return max((min(l1, l2) * 1.35), (max(l1, l2) * 0.28));
}

vec2 world_shimmer_offset(vec2 p, float t, vec2 fdir, float fspd, bool is_flow) {
    vec2 p1 = (p + vec2((t * 2.6), (t * 1.1)));
    vec2 p2 = (p - vec2((t * 1.7), ((-t) * 2.1)));
    if (is_flow) {
        p1 = (p - (fdir * (t * (10.0 + (14.0 * fspd)))));
        p2 = ((p - (fdir * (t * (17.0 + (20.0 * fspd))))) + vec2(13.7, 7.3));
    }
    vec2 n1 = (vec2(vnoise(((p1 * 0.11) + vec2(1.3, 4.1))), vnoise(((p1 * 0.11) + vec2(7.7, 2.3)))) - 0.5);
    vec2 n2 = (vec2(vnoise(((p2 * 0.19) + vec2(3.1, 9.7))), vnoise(((p2 * 0.19) + vec2(8.3, 5.9)))) - 0.5);
    return ((n1 * 0.72) + (n2 * 0.38));
}

// Moving ordered-dither flow dashes for rivers: sparse, thin streaks aligned with the
// local current and advected downstream, stepped at 8 fps like the other pixel-water
// animations. Returns a 0..~0.6 threshold density so the dashes render as small ordered-
// dither marks rather than solid bright patches.
float river_flow_dash_density(vec2 wpos, vec2 fdir, float t, float fspd) {
    float td = (floor((t * 8.0)) / 8.0);
    float speed = (18.0 + (18.0 * fspd));
    vec2 q = (wpos - (fdir * (td * speed)));
    vec2 perp = vec2((-fdir.y), fdir.x);
    float u = dot(q, fdir);
    float v = dot(q, perp);
    // Gently meandering rows across the flow; only 1-2 px around each row centre is used.
    float row_f = ((v / 8.0) + ((vnoise(vec2((u * 0.035), 5.3)) - 0.5) * 1.1));
    float row = floor(row_f);
    float ry = abs((fract(row_f) - 0.5));
    if ((ry > 0.18)) {
        return 0.0;
    }
    // Sparse dashes along the row.
    float sl = 22.0;
    float su = ((u / sl) + (hash21(vec2(row, 3.7)) * 5.0));
    float seg = floor(su);
    float sf = fract(su);
    float sr = hash21(vec2(seg, (row + 11.3)));
    if ((sr < 0.58)) {
        return 0.0;
    }
    float l0 = (0.18 + (0.10 * hash21(vec2((seg + 7.0), (row + 2.1)))));
    float l1 = ((l0 + 0.30) + (0.16 * sr));
    if (((sf < l0) || (sf > l1))) {
        return 0.0;
    }
    float env = (smoothstep(l0, (l0 + 0.07), sf) * (1.0 - smoothstep((l1 - 0.07), l1, sf)));
    float taper = (1.0 - smoothstep(0.09, 0.18, ry));
    return ((env * taper) * 0.55);
}

vec2 world_shore_lap(vec2 p, float t) {
    float phase = (((t * 1.15) + (1.9 * sin((((p.x * 0.028) + (p.y * 0.021)) + 1.7)))) + (0.9 * sin((((p.x * 0.061) - (p.y * 0.037)) + 0.4))));

    float lap = (0.5 + (0.5 * sin(phase)));
    float rise = smoothstep(0.30, 0.78, lap);
    float lobe = clamp(((0.55 + (0.28 * sin((((p.x * 0.025) + (p.y * 0.018)) + 1.3)))) + (0.17 * sin((((p.x * 0.055) - (p.y * 0.030)) - 0.6)))), 0.25, 1.0);

    return vec2(rise, lobe);
}

float beach_lace(vec2 px, float tg) {
    vec2 cell = floor(px);
    float n1 = vnoise(((cell * 0.125) + vec2((tg * 0.20), ((-tg) * 0.10))));
    float n2 = vnoise(((cell * 0.31) + vec2((((-tg) * 0.35) + 13.0), ((tg * 0.15) + 7.0))));
    float n3 = vnoise(((cell * 0.05) + vec2(((tg * 0.06) + 3.7), 11.3)));
    return (((0.46 * n1) + (0.34 * n2)) + (0.20 * n3));
}

vec2 world_lace_px(vec2 p) {
    return (p + (vec2(vnoise(((p * 0.045) + vec2(1.7, 4.3))), vnoise(((p * 0.045) + vec2(5.1, 2.7)))) * 7.0));
}

// Minimal world-anchored water movement trail. Each point left behind the moving
// wading/swimming explorer is just a tiny 3/4-projected dab (about 2-3 px) whose coverage
// fades with age; the fragment quantises it through the world-anchored Bayer matrix so the
// trail breaks into sparse ordered-dither specks. No rings, arcs or expanding bands.
float trail_density(vec2 wpos) {
    float density = 0.0;
    for (int i = 0; (i < 14); i = (i + 1)) {
        vec4 wp = wake_trail_points[i];
        if (((wp.w > 0.01) && (wp.z < 0.999))) {
            float age = clamp(wp.z, 0.0, 1.0);
            float strength = clamp(wp.w, 0.0, 1.0);
            vec2 d = (wpos - wp.xy);
            // 3/4 perspective: a slightly flattened dab, wider than tall.
            vec2 e = vec2(d.x, (d.y * 1.7));
            float body = (1.0 - smoothstep(0.30, 1.70, length(e)));
            density = max(density, ((body * (1.0 - age)) * strength));
        }
    }
    return density;
}

vec4 sample_bed(ivec2 px_i, float depth) {
    // Bed art is sampled 1:1 at the pixel's own texel. The old wave/shimmer offset was
    // rounded to whole texels and jumped by 1 px along noise/depth contours, shearing the
    // bed row and making the riverbed crawl; the bed now stays put and seam-free.
    vec3 raw = texelFetch(scene_tex, px_i, 0).rgb;
    // Keep subtle pebbles/shells visible in shallows without overpowering the jewel water hue.
    float fade = (1.0 - smoothstep(0.10, 0.42, depth));
    return vec4(raw, (fade * 0.78));
}

// Weather-driven rain rings on lakes, rivers, marsh and the sea (hash cells, no PDE cost).
// Returns (colour, alpha); quantised stages and the world-anchored Bayer edge keep it pixel-crisp.
vec4 weather_rain_ring(vec2 wpos, float t, float bayer, float amount) {
    vec2 cell = vec2(22.0, 15.0);
    vec2 c = floor((wpos / cell));
    vec2 f = fract((wpos / cell));
    float h = hash21((c + vec2(4.7, 9.3)));
    // Sparse, calm rain rings: ~1/5 of cells active in steady rain (never a shimmer carpet).
    float gate = (amount * clamp((0.22 + (0.22 * amount)), 0.0, 0.50));
    if ((h > gate)) {
        return vec4(0.0);
    }
    float ax = (0.22 + (0.56 * hash21((c + vec2(1.3, 6.8)))));
    float ay = (0.26 + (0.48 * hash21((c + vec2(7.9, 2.4)))));
    float ph = fract(((t * 0.85) + (hash21((c + vec2(5.1, 3.6))) * 3.0)));
    vec2 rel = ((f - vec2(ax, ay)) * cell);
    // 3/4 view: rings are shallow ellipses, not flat circles.
    float d = length((rel / vec2(1.0, 0.62)));
    float rad = mix(1.0, 5.6, ph);
    float ring = ((step(abs((d - rad)), 0.58) * step(0.06, ph)) * step(ph, 0.90));
    float fade = ((1.0 - ph) * (0.55 + (0.45 * amount)));
    float mask = (((ring * fade) * amount) * step(bayer, 0.86));
    vec3 col = mix(srgb_rgb(176.0, 232.0, 236.0), srgb_rgb(240.0, 253.0, 252.0), (1.0 - ph));
    return vec4(col, clamp(mask, 0.0, 0.42));
}

vec4 render_pixel(vec2 uv_in) {
    int view_w = int(u_ambient_and_grid.z);
    int view_h = int(u_ambient_and_grid.w);
    vec2 view_size = vec2(float(view_w), float(view_h));
    vec2 px = floor((uv_in * view_size));
    vec2 pos = (px + 0.5);
    ivec2 px_i = clamp(ivec2(px), ivec2(0), ivec2((view_w - 1), (view_h - 1)));

    float t = u_time_and_params.x;
    float y_scale = u_time_and_params.y;
    float caustics_strength = u_time_and_params.w;
    float night = clamp(u_sky_mood.z, 0.0, 1.0);
    vec4 m_exact = texelFetch(meta_tex, px_i, 0);
    bool is_solid = (m_exact.r > 0.5);
    vec2 wpos = (pos + u_world_origin.xy);
    vec2 wpx = (px + u_world_origin.xy);
    ivec2 wpx_i = ivec2(floor(wpx));
    float bayer = bayer4(wpx_i);

    // Floating lily pads stay crisp above water.
    if ((((!is_solid) && (m_exact.b > 0.93)) && (m_exact.b < 0.97))) {
        vec3 lily_rgb = texture(scene_tex, (pos / view_size)).rgb;
        return vec4(lily_rgb, 1.0);
    }

    // Solid land: transparent except calm beach swash & wet-sand residue.
    if (is_solid) {
        if ((m_exact.a > 0.5)) {
            vec4 f_sand = texelFetch(flow_tex, px_i, 0);
            float wet_here = f_sand.a;
            float dist_up = (m_exact.b * 255.0);
            float t_foam = (floor((t * 6.0)) / 6.0);
            vec2 raw_to_w = ((f_sand.rg * 2.0) - 1.0);
            vec2 to_w = vec2(1.0, 0.0);
            if ((length(raw_to_w) > 0.20)) {
                to_w = normalize(raw_to_w);
            }
            vec2 lap_res = world_shore_lap(wpos, t);
            float rise = lap_res.x;
            float lobe = lap_res.y;
            float rm = (2.0 + (8.5 * lobe));
            float reach = (1.0 + ((rm - 1.0) * rise));
            float d_eff = (dist_up + ((vnoise((wpos * 0.14)) - 0.5) * 1.4));
            float lace = beach_lace(world_lace_px((wpx - (to_w * (t * 2.5)))), t_foam);

            if ((((rise > 0.28) && (d_eff <= reach)) && (dist_up <= 12.0))) {
                float edge_dist = (reach - d_eff);
                float t_in = clamp((edge_dist / max(reach, 1.0)), 0.0, 1.0);
                bool advancing = (rise > 0.52);
                vec3 foam_hi = mix(srgb_rgb(242.0, 253.0, 251.0), srgb_rgb(217.0, 237.0, 248.0), night);
                vec3 foam_mid = mix(srgb_rgb(196.0, 244.0, 242.0), srgb_rgb(169.0, 198.0, 216.0), night);
                vec3 sheet_tip = srgb_rgb(174.0, 236.0, 228.0);
                vec3 sheet_body = mix(srgb_rgb(108.0, 218.0, 208.0), scatter_ramp(0.08, night, bayer), 0.52);
                if ((edge_dist < 1.5)) {
                    if ((lace > ((advancing) ? (0.42) : (0.58)))) {
                        return vec4((((advancing && (edge_dist < 1.0))) ? (foam_hi) : (foam_mid)), 0.78);
                    }
                    return vec4(sheet_tip, dither_q(0.36, 0.20, bayer));
                }
                if (((edge_dist < 3.2) && (lace > ((advancing) ? (0.60) : (0.72))))) {
                    return vec4(foam_mid, dither_q(((advancing) ? (0.54) : (0.32)), 0.20, bayer));
                }
                return vec4(mix(sheet_tip, sheet_body, smoothstep(0.08, 0.58, t_in)), dither_q(mix(0.28, 0.58, smoothstep(0.0, 0.65, t_in)), 0.10, bayer));
            }
            if ((wet_here <= 0.04)) {
                return vec4(0.0, 0.0, 0.0, 0.0);
            }
            // Ordered-dithered wet-sand residue alpha (4x4 stipple fade instead of flat bands).
            float wet_mix = dither_q((0.14 + (0.30 * clamp(wet_here, 0.0, 1.0))), 0.075, bayer);
            return vec4(srgb_rgb(108.0, 84.0, 58.0), wet_mix);
        }
        return vec4(0.0, 0.0, 0.0, 0.0);
    }

    // ---- Water pixel ----
    vec4 f_tex = texelFetch(flow_tex, px_i, 0);
    int style = int(round((f_tex.a * 5.0)));
    bool is_flow = (style == 4);
    bool is_sea = ((style == 0) || (style == 1));
    bool is_cenote = (style == 3);
    bool is_swamp = (style == 5);

    float world_alpha = m_exact.a;
    float world_estuary = clamp((m_exact.b * (255.0 / 230.0)), 0.0, 1.0);
    float depth_raw = clamp(m_exact.g, 0.01, 1.0);

    // Light 4-tap water-only depth smoothing so bands contour smoothly around the shoreline.
    float d_sum = (depth_raw * 2.0);
    float d_cnt = 2.0;
    for (int k = 0; (k < 4); k = (k + 1)) {
        ivec2 off = ivec2(6, 0);
        if ((k == 1)) {
            off = ivec2((-6), 0);
        } else if ((k == 2)) {
            off = ivec2(0, 6);
        } else if ((k == 3)) {
            off = ivec2(0, (-6));
        }
        ivec2 sp = clamp((px_i + off), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
        vec4 sm = texelFetch(meta_tex, sp, 0);
        if ((sm.r <= 0.5)) {
            d_sum += sm.g;
            d_cnt += 1.0;
        }
    }
    float d_wob = ((vnoise((wpos * 0.018)) - 0.5) * 0.030);
    float depth = clamp((mix(depth_raw, (d_sum / d_cnt), smoothstep(0.03, 0.16, depth_raw)) + d_wob), 0.01, 1.0);

    vec4 sim_s = texture(sim_tex, (pos / view_size));
    float phys_h = ((sim_s.r - 0.5) * 3.0);
    float dh_dx = ((sim_s.g - 0.5) / 0.45);
    float dh_dy = ((sim_s.b - 0.5) / 0.45);
    float foam_val = sim_s.a;

    vec2 fraw = vec2(((f_tex.r * 2.0) - 1.0), ((f_tex.g * 2.0) - 1.0));
    float flen = length(fraw);
    float fspd = f_tex.b;
    vec2 fdir = (((flen > 0.08)) ? ((fraw / max(flen, 0.0001))) : (vec2(0.0, 1.0)));
    bool flow_on = (is_flow && (flen > 0.08));

    vec2 surf_off = world_shimmer_offset(wpos, t, fdir, fspd, flow_on);
    float shim_x = (dh_dx + (surf_off.x * 0.55));
    float shim_y = (dh_dy + (surf_off.y * 0.55));

    // 1. Water body scatter (blends style palette with rich Beer-Lambert day/night ramp).
    // Inland water uses dithered depth-band contours (4x4 halftone between steps).
    // Open ocean uses a single calm base tone (no depth gradient or flat cel bands).
    // Neighborhood style weights blend any sea/river/lake/swamp seam with 4x4 Bayer stipple.
    float sea_w = ((is_sea) ? (2.0) : (0.0));
    float flow_w = ((is_flow) ? (2.0) : (0.0));
    float lake_w = ((((style == 2) || (style == 3))) ? (2.0) : (0.0));
    float swamp_w = ((is_swamp) ? (2.0) : (0.0));
    float style_tot = 2.0;
    ivec2 s_offs[8] = ivec2[8](ivec2(4, 0), ivec2((-4), 0), ivec2(0, 4), ivec2(0, (-4)), ivec2(8, 8), ivec2((-8), 8), ivec2(8, (-8)), ivec2((-8), (-8)));

    for (int k_2 = 0; (k_2 < 8); k_2 = (k_2 + 1)) {
        ivec2 sp_2 = clamp((px_i + s_offs[k_2]), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
        if ((texelFetch(meta_tex, sp_2, 0).r <= 0.5)) {
            int n_st = int(round((texelFetch(flow_tex, sp_2, 0).a * 5.0)));
            float wt = (((k_2 >= 4)) ? (0.7) : (1.0));
            if (((n_st == 0) || (n_st == 1))) {
                sea_w += wt;
            } else if ((n_st == 4)) {
                flow_w += wt;
            } else if ((n_st == 5)) {
                swamp_w += wt;
            } else {
                lake_w += wt;
            }
            style_tot += wt;
        }
    }
    float sea_f = (sea_w / style_tot);
    float flow_f = (flow_w / style_tot);
    float lake_f = (lake_w / style_tot);
    float swamp_f = (swamp_w / style_tot);
    float swamp_d = dither_q(swamp_f, 0.25, bayer);

    float d_inland = clamp((depth + ((bayer - 0.5) * 0.055)), 0.0, 1.0);
    int band = depth_band(d_inland);
    vec3 inland_sc = scatter_ramp(depth, night, bayer);
    vec3 ocean_base = mix(ocean_palette(2), scatter_stop(2u, night), 0.36);
    vec3 river_body = mix(river_palette(band), inland_sc, 0.36);
    vec3 lake_body = mix(lake_palette(band), inland_sc, 0.36);
    vec3 swamp_body = mix(world_swamp_palette(band), inland_sc, 0.28);

    float bd_sea = dither_q(sea_f, 0.25, bayer);
    float bd_flow = dither_q(flow_f, 0.25, bayer);
    float bd_lake = dither_q(lake_f, 0.25, bayer);
    float bd_sum = (((bd_sea + bd_flow) + bd_lake) + swamp_d);
    vec3 raw_body = ((((ocean_base * sea_f) + (river_body * flow_f)) + (lake_body * lake_f)) + (swamp_body * swamp_f));
    vec3 water_body = (((bd_sum > 0.001)) ? ((((((ocean_base * bd_sea) + (river_body * bd_flow)) + (lake_body * bd_lake)) + (swamp_body * swamp_d)) / max(bd_sum, 0.001))) : (raw_body));

    // River <-> ocean palette hand-over through the river mouth. `world_estuary` is ~1
    // across the mouth, ramps in over the last coast stretch on the river side and fades
    // out offshore. In the mouth zone the body colour is a smooth blend of the two
    // palettes (ocean_base <-> river_body) instead of the 8-tap style split, and the
    // hand-over is continuous across the river/sea style boundary (both branches meet at
    // the same 50/50 mix), so the river tints into the sea and the sea carries the river
    // tone out over a broad band with no step at the coast contour. Outside the mouth
    // zone (mouth_mix -> 0) the old dithered style blend is untouched.
    float estuary_w = clamp(world_estuary, 0.0, 1.0);
    float mouth_mix = smoothstep(0.0, 0.85, estuary_w);
    float fresh_river = (1.0 - (0.5 * mouth_mix));
    float fresh_sea = (0.5 * mouth_mix);
    float fresh = ((is_flow) ? (fresh_river) : (fresh_sea));
    vec3 mouth_body = mix(ocean_base, river_body, fresh);
    float mouth_on = ((is_flow) ? (1.0) : (((is_sea) ? (1.0) : (0.0))));
    water_body = mix(water_body, mouth_body, (mouth_mix * mouth_on));

    // 2. Bed + pre-absorption inland Voronoi caustics -> Beer-Lambert per-channel extinction.
    vec4 bed = sample_bed(px_i, depth);
    vec3 bed_lit = bed.rgb;
    if (((!is_sea) && (caustics_strength > 0.01))) {
        vec2 c_p = ((flow_on) ? ((wpos - (fdir * (t * (12.0 + (16.0 * fspd)))))) : (wpos));
        float cw = caustic_web(c_p, t, ((is_cenote) ? (5.3) : (1.3)), y_scale);
        float c_dmax = mix(0.38, 0.20, swamp_f);
        float c_fade = ((1.0 - smoothstep((c_dmax * 0.55), c_dmax, depth)) * smoothstep(0.03, 0.08, depth));
        float c_amt = (((c_fade * mix(0.32, 0.14, swamp_f)) * (1.0 - (0.4 * world_estuary))) * clamp(caustics_strength, 0.0, 1.0));
        if ((c_amt > 0.01)) {
            vec3 c_hi = mix(srgb_rgb(206.0, 248.0, 238.0), srgb_rgb(152.0, 196.0, 148.0), swamp_d);
            bed_lit = mix(bed_lit, ((bed_lit * 0.72) + (c_hi * 0.58)), clamp((cw * c_amt), 0.0, 0.48));
        }
    }
    // Strong red extinction + shallow optical floor turns beige seabed into glassy mint-turquoise
    // immediately at the waterline while keeping dark stones & shells readable underneath.
    // Open ocean fades the seabed out tightly past the lapping rim so no depth gradient appears.
    float L_opt = max((pow(depth, 1.05) * mix(4.20, 5.50, swamp_f)), mix(0.18, 0.26, swamp_f));
    vec3 sigma_clear = vec3(3.60, 0.95, 0.34);
    vec3 sigma_est = vec3(1.65, 1.10, 0.65);
    vec3 sigma_w = mix(sigma_clear, sigma_est, clamp((world_estuary + (swamp_f * 0.65)), 0.0, 1.0));
    vec3 T_abs = exp(((-sigma_w) * L_opt));
    vec3 absorbed = ((bed_lit * T_abs) + (water_body * (1.0 - T_abs)));
    float sea_bed_fade = mix(1.0, ((1.0 - smoothstep(0.02, 0.09, depth)) * 0.55), sea_f);
    vec3 col = mix(water_body, absorbed, ((bed.a * mix(0.76, 0.62, swamp_f)) * sea_bed_fade));

    // 3. Art-directed Fresnel equirect sky sheen.
    float refl_elev = mix(0.62, 1.24, clamp(uv_in.y, 0.0, 1.0));
    float ndv = clamp(sin(refl_elev), 0.0, 1.0);
    float fresnel = clamp((0.18 + (2.0 * pow((1.0 - ndv), 2.0))), 0.18, 0.72);
    vec3 sky_dir = normalize(vec3((shim_x * 0.25), clamp((0.32 + ((1.0 - uv_in.y) * 0.42)), 0.10, 0.85), ((-0.82) + (shim_y * 0.22))));
    vec3 sky_c = sample_sky(sky_dir);
    float sky_raw = ((fresnel * mix(0.18, 0.10, swamp_f)) * (1.0 - (0.15 * world_estuary)));
    float sky_amt = dither_q(sky_raw, 0.04, bayer);
    col = mix(col, sky_c, clamp(sky_amt, 0.0, 0.24));

    // 3b. Open-ocean dither waves: ordered-dither halftone wave trains rolling toward the shore.
    if ((sea_f > 0.02)) {
        col = ocean_dither_waves(col, wpos, depth, t, bayer, night, sea_f, ocean_base);
    }

    // 4. Stepped 8-fps integer X-only row shear reflections (bank + planar sprites).
    float t_refl = (floor((t * 8.0)) / 8.0);
    float shear_raw = ((sin((((px.y * ((is_flow) ? (0.52) : (0.42))) + (t_refl * ((is_flow) ? (3.2) : (2.2)))) + (wpos.x * 0.025))) * ((is_flow) ? (1.4) : (1.0))) + (dh_dx * 2.0));
    float refl_wx = clamp(round(shear_raw), (-2.0), 2.0);
    float refl_slice = (0.86 + (0.14 * sin(((px.y * 1.35) + (t_refl * 3.0)))));

    // Bank/cliff mirror (attenuates shear near waterline so bank contact stays anchored).
    int shore_d = 0;
    for (int sd = 1; (sd <= 24); sd = (sd + 1)) {
        int ny = (px_i.y - sd);
        if ((ny < 0)) {
            break;
        }
        if ((texelFetch(meta_tex, ivec2(px_i.x, ny), 0).r > 0.5)) {
            shore_d = sd;
            break;
        }
    }
    if ((shore_d > 0)) {
        float s_shear = round((refl_wx * clamp((float(shore_d) / 6.0), 0.0, 1.0)));
        int mir_y = (px_i.y - (shore_d * 2));
        int mir_x = (px_i.x + int(s_shear));
        if (((((mir_x >= 0) && (mir_x < view_w)) && (mir_y >= 0)) && (mir_y < view_h))) {
            if ((texelFetch(meta_tex, ivec2(mir_x, mir_y), 0).r > 0.5)) {
                vec3 bank_tint = mix(vec3(0.68, 0.84, 0.94), vec3(0.76, 0.88, 0.72), swamp_d);
                vec3 s_rgb = (texelFetch(scene_tex, ivec2(mir_x, mir_y), 0).rgb * bank_tint);
                float s_fade = dither_q(((((1.0 - (float(shore_d) / 25.0)) * 0.40) * refl_slice) * (0.65 + (0.35 * fresnel))), 0.06, bayer);
                col = mix(col, s_rgb, clamp(s_fade, 0.0, 0.42));
            }
        }
    }

    // Planar above-water sprite/rock/tree/player reflections (sampled from `cloud_tex`).
    vec2 refl_uv = clamp((uv_in + vec2((refl_wx / view_size.x), 0.0)), vec2(0.0), vec2(1.0));
    vec4 r_samp = texture(cloud_tex, refl_uv);
    if ((r_samp.a > 0.02)) {
        vec3 sil_tint = mix(vec3(0.70, 0.84, 0.96), vec3(0.80, 0.88, 0.74), swamp_d);
        vec3 sil_col = mix(((r_samp.rgb * sil_tint) * 0.78), scatter_ramp(depth, night, bayer), 0.25);
        float sil_alpha = dither_q((((r_samp.a * ((is_flow) ? (0.48) : (0.62))) * refl_slice) * (0.72 + (0.28 * fresnel))), 0.08, bayer);
        col = mix(col, sil_col, sil_alpha);
    }

    // 5. Calm shimmer, river flowstreams & sparse 3x3 glints (rivers keep only flow dither).
    float shimmer = ((vnoise(((wpos + vec2((t * 3.0), (t * 1.2))) * 0.08)) - 0.5) * 0.03);
    col = (col * (1.0 + shimmer));
    if (flow_on) {
        float fg = smoothstep(0.12, 0.36, fspd);
        float dd = river_flow_dash_density(wpos, fdir, t, fspd);
        if ((dd > bayer)) {
            // Lighten the water body's own colour so the dash reads clearly without ever
            // popping as a fixed bright glint; the moving signal is the dithered streak.
            vec3 light = ((col * 1.45) + vec3(0.012, 0.030, 0.030));
            col = mix(col, light, (0.90 * fg));
        }
    }
    if (((((!is_swamp) && (!is_flow)) && (depth > 0.14)) && (night < 0.7))) {
        float tq7 = floor((t * 7.0));
        vec2 gcell = floor((wpx / 3.0));
        float gl = hash21((gcell + vec2(95.0, 31.0)));
        float bl = hash21((gcell + vec2((tq7 * 13.0), (tq7 * 17.0))));
        if ((((gl > 0.9990) && (bl > 0.72)) && all(lessThan((wpx - (gcell * 3.0)), vec2(1.5))))) {
            col = mix(col, srgb_rgb(196.0, 242.0, 232.0), (0.38 * (1.0 - night)));
        }
    }

    // Explorer water-interaction frame (view px): waterline feet, depth, wading/swimming.
    float feet_x = round(u_char_info.x);
    float feet_y = round((u_char_info.y + (u_char_anim.z * 0.35)));
    float char_depth = u_char_anim.w;
    bool char_swim = (char_depth > 0.36);
    bool char_in_water = ((u_char_info.z > 0.5) && (u_char_anim.z < 1.5));

    // Foam colours (night-aware, swamp-green) shared by the shoreline rim.
    vec3 foam_mid_2 = mix(mix(srgb_rgb(206.0, 236.0, 228.0), srgb_rgb(169.0, 198.0, 216.0), night), srgb_rgb(150.0, 174.0, 122.0), swamp_d);
    vec3 foam_hi_2 = mix(mix(srgb_rgb(244.0, 253.0, 246.0), srgb_rgb(217.0, 237.0, 248.0), night), srgb_rgb(196.0, 208.0, 148.0), swamp_d);

    // Swamp duckweed mats (parted around the explorer floating in them).
    if (((is_swamp && (f_tex.r > 0.28)) && (swamp_d > 0.01))) {
        float cdx = ((px.x - feet_x) / ((char_swim) ? (9.5) : (6.0)));
        float cdy = ((px.y - (feet_y - ((char_swim) ? (3.0) : (1.0)))) / ((char_swim) ? (4.6) : (3.0)));
        bool parted = (char_in_water && (((cdx * cdx) + (cdy * cdy)) < 1.0));
        if ((!parted)) {
            vec3 dcol = (((f_tex.g > 0.62)) ? (srgb_rgb(148.0, 184.0, 96.0)) : (srgb_rgb(82.0, 114.0, 64.0)));
            col = mix(col, dcol, (0.82 * swamp_d));
        }
    }

    // 6. Local splash froth & ripples from PDE.
    float t_foam_2 = (floor((t * 6.0)) / 6.0);
    float lace_2 = beach_lace(world_lace_px(wpx), t_foam_2);
    if ((foam_val > 0.08)) {
        vec3 sc = (((foam_val > 0.48)) ? (srgb_rgb(246.0, 254.0, 253.0)) : (srgb_rgb(206.0, 242.0, 240.0)));
        col = mix(col, sc, (smoothstep(0.08, 0.42, foam_val) * (((lace_2 > 0.30)) ? (0.95) : (0.55))));
    }
    if (((!is_swamp) && (abs(phys_h) > 0.10))) {
        col = mix(col, srgb_rgb(188.0, 246.0, 240.0), (smoothstep(0.10, 0.36, abs(phys_h)) * 0.26));
    }

    // 6a. Minimal movement trail: tiny ordered-dither specks behind a moving wading/swimming
    // explorer. No rings, arcs or bands; standing still emits no points.
    float trail_d = trail_density(wpos);
    if ((trail_d > 0.02)) {
        float td = dither_q(trail_d, 0.25, bayer);
        if ((td > 0.0)) {
            col = mix(col, mix(foam_mid_2, foam_hi_2, td), (td * 0.40));
        }
    }

    // 7. 6-fps SDF-style shoreline foam rim + 1px dark waterline contact line.
    float shore_breath = (0.5 + (0.5 * sin(((t_foam_2 * 1.25) + (4.8 * vnoise((wpos * 0.032)))))));
    float shore_reach = (((0.012 + (0.008 * shore_breath)) * (1.0 - (0.22 * world_estuary))) * mix(1.0, 0.72, swamp_f));
    // Ordered-dithered foam lacing threshold (world-anchored stipple edge, never crawls).
    float rim_thr = (mix(0.42, 0.68, clamp((depth_raw / shore_reach), 0.0, 1.0)) + ((bayer - 0.5) * 0.14));
    bool in_shore_rim = ((depth_raw < shore_reach) && (lace_2 > rim_thr));
    if (((depth_raw < 0.006) && (!in_shore_rim))) {
        vec3 contact_c = mix(srgb_rgb(40.0, 28.0, 13.0), scatter_ramp(0.65, night, bayer), 0.42);
        col = mix(col, contact_c, 0.56);
    }
    if (in_shore_rim) {
        col = ((((depth_raw < (shore_reach * 0.55)) || (shore_breath > 0.62))) ? (foam_hi_2) : (foam_mid_2));
    }

    // Weather: rain rings on the water surface (world-hashed, never touching the PDE).
    float rain_w = clamp(weather_params.x, 0.0, 1.0);
    if ((rain_w > 0.04)) {
        vec4 wr = weather_rain_ring(wpos, t, bayer, rain_w);
        if ((wr.a > 0.01)) {
            col = mix(col, wr.rgb, wr.a);
        }
    }

    return vec4(col, world_alpha);
}

void fragment() {
    COLOR = render_pixel(UV);
}
