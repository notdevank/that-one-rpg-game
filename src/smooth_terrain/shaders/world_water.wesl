import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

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

struct WaterUniforms {
    time_and_params: vec4<f32>,
    visual_params: vec4<f32>,
    ambient_and_grid: vec4<f32>,
    cenote_bounds: vec4<f32>,
    waterfall: vec4<f32>,
    char_info: vec4<f32>,
    char_anim: vec4<f32>,
    sun_info: vec4<f32>,
    flow_params: vec4<f32>,
    sky_params: vec4<f32>,
    sky_rot: vec4<f32>,
    sky_mood: vec4<f32>,
    sky_wind: vec4<f32>,
    world_origin: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: WaterUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var scene_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var scene_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var meta_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var meta_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var sim_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var sim_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var flow_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var flow_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var sky_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var sky_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var cloud_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var cloud_sampler: sampler;

struct WakeTrailUniforms {
    // (world_screen_x, world_screen_y, age 0..1, strength); strength 0 = empty slot.
    points: array<vec4<f32>, 14>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(13) var<uniform> wake_trail: WakeTrailUniforms;

struct WaterWeatherUniforms {
    // (rain 0..1, snow 0..1, wind_x, wind_y)
    params: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(14) var<uniform> weather: WaterWeatherUniforms;

fn srgb_to_linear_ch(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn srgb_rgb(r: f32, g: f32, b: f32) -> vec3<f32> {
    return vec3<f32>(
        srgb_to_linear_ch(r / 255.0),
        srgb_to_linear_ch(g / 255.0),
        srgb_to_linear_ch(b / 255.0),
    );
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels so the
// pixel-art halftone stays locked to the water surface while the camera scrolls.
fn bayer4(p: vec2<i32>) -> f32 {
    var m = array<f32, 16>(
        0.0, 8.0, 2.0, 10.0,
        12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0,
        15.0, 7.0, 13.0, 5.0,
    );
    let idx = (p.y & 3) * 4 + (p.x & 3);
    return (m[idx] + 0.5) / 16.0;
}

// Unbiased ordered-dither quantiser: snaps `x` to steps of `q` with a Bayer threshold so
// smooth gradients read as crisp pixel-art stipple (solid core -> dotted fade).
fn dither_q(x: f32, q: f32, b: f32) -> f32 {
    let s = max(x, 0.0) / max(q, 0.0001);
    let lo = floor(s);
    return clamp((lo + step(b, s - lo)) * q, 0.0, 1.0);
}

fn hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    let d = dot(p3, vec3<f32>(p3.y + 33.33, p3.z + 33.33, p3.x + 33.33));
    return fract((p3.x + p3.y) * d);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    let k = vec2<f32>(0.3183099, 0.3678794);
    let x = p * k + k.yx;
    return fract(16.0 * k * fract(x.x * x.y * (x.x + x.y)));
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

fn sample_sky(dir: vec3<f32>) -> vec3<f32> {
    let d = normalize(dir);
    let su = atan2(d.x, -d.z) / 6.2831853 + 0.5;
    let sv = acos(clamp(d.y, -1.0, 1.0)) / 3.14159265;
    return textureSampleLevel(sky_tex, sky_sampler, vec2<f32>(su, sv), 0.0).rgb;
}

// 5-stop day/night scatter colours (rich jewel tones, never muddy grey or flat white).
fn scatter_stop(i_in: u32, night: f32) -> vec3<f32> {
    let day = array<vec3<f32>, 5>(
        srgb_rgb(79.0, 157.0, 146.0),  // #4f9d92
        srgb_rgb(52.0, 135.0, 138.0),  // #34878a
        srgb_rgb(37.0, 111.0, 128.0),  // #256f80
        srgb_rgb(26.0, 85.0, 113.0),   // #1a5571
        srgb_rgb(16.0, 58.0, 88.0),    // #103a58
    );
    let nights = array<vec3<f32>, 5>(
        srgb_rgb(43.0, 76.0, 94.0),    // #2b4c5e
        srgb_rgb(35.0, 63.0, 84.0),    // #233f54
        srgb_rgb(27.0, 51.0, 72.0),    // #1b3348
        srgb_rgb(18.0, 40.0, 60.0),    // #12283c
        srgb_rgb(10.0, 26.0, 43.0),    // #0a1a2b
    );
    let i = min(i_in, 4u);
    return mix(day[i], nights[i], clamp(night, 0.0, 1.0));
}

// 5-stop day/night scatter ramp (rich jewel tones, never muddy grey or flat white).
// Ordered-dithered between adjacent stops so inland water shows classic 4x4 halftone stipple.
fn scatter_ramp(depth01: f32, night: f32, bayer: f32) -> vec3<f32> {
    let d = clamp(depth01, 0.0, 1.0);
    let v = d * 4.0;
    let i = min(u32(floor(v)), 3u);
    let fr = clamp(v - f32(i), 0.0, 1.0);
    let idx = select(i, i + 1u, fr > bayer);
    return scatter_stop(idx, night);
}

fn ocean_palette(band: i32) -> vec3<f32> {
    if (band <= 0) { return srgb_rgb(120.0, 228.0, 210.0); }
    if (band == 1) { return srgb_rgb(62.0, 200.0, 208.0); }
    if (band == 2) { return srgb_rgb(28.0, 152.0, 200.0); }
    if (band == 3) { return srgb_rgb(18.0, 100.0, 166.0); }
    return srgb_rgb(11.0, 58.0, 122.0);
}

fn river_palette(band: i32) -> vec3<f32> {
    if (band <= 0) { return srgb_rgb(146.0, 240.0, 220.0); }
    if (band == 1) { return srgb_rgb(64.0, 200.0, 194.0); }
    if (band == 2) { return srgb_rgb(32.0, 152.0, 182.0); }
    if (band == 3) { return srgb_rgb(20.0, 100.0, 152.0); }
    return srgb_rgb(14.0, 58.0, 112.0);
}

fn world_swamp_palette(band: i32) -> vec3<f32> {
    if (band <= 0) { return srgb_rgb(86.0, 150.0, 118.0); }
    if (band == 1) { return srgb_rgb(52.0, 114.0, 94.0); }
    if (band == 2) { return srgb_rgb(34.0, 82.0, 72.0); }
    if (band == 3) { return srgb_rgb(22.0, 56.0, 54.0); }
    return srgb_rgb(14.0, 38.0, 42.0);
}

fn lake_palette(band: i32) -> vec3<f32> {
    if (band <= 0) { return srgb_rgb(148.0, 240.0, 220.0); }
    if (band == 1) { return srgb_rgb(60.0, 194.0, 200.0); }
    if (band == 2) { return srgb_rgb(27.0, 138.0, 184.0); }
    if (band == 3) { return srgb_rgb(20.0, 80.0, 144.0); }
    return srgb_rgb(11.0, 36.0, 84.0);
}

fn world_style_palette(style: i32, band: i32) -> vec3<f32> {
    if (style == 0 || style == 1) { return ocean_palette(band); }
    if (style == 4) { return river_palette(band); }
    if (style == 5) { return world_swamp_palette(band); }
    return lake_palette(band);
}

fn depth_band(d: f32) -> i32 {
    var b = 0;
    if (d >= 0.15) { b = 1; }
    if (d >= 0.34) { b = 2; }
    if (d >= 0.56) { b = 3; }
    if (d >= 0.77) { b = 4; }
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
fn ocean_dither_waves(
    col_in: vec3<f32>,
    wpos: vec2<f32>,
    depth: f32,
    t: f32,
    bayer: f32,
    night: f32,
    sea_f: f32,
    ocean_base: vec3<f32>,
) -> vec3<f32> {
    var col = col_in;
    // 10-fps stepping keeps the halftone advancing in crisp ~1px increments (no stipple boil).
    let tw = floor(t * 10.0) / 10.0;
    // Broad meander + slow drift: crests arc around headlands instead of tracing raw isobaths.
    let warp = (vnoise(wpos * 0.0085 + vec2<f32>(3.1, 1.7)) - 0.5) * 0.80
        + (vnoise(wpos * 0.022 + vec2<f32>(7.3, -2.1)) - 0.5) * 0.30;
    // Crests roll shoreward (depth decreases toward land), meeting the shore at a slight angle.
    let phase = depth * 9.0 + tw * 0.21 + warp + 0.0028 * wpos.x + 0.0010 * wpos.y;
    let pf = phase - floor(phase);
    let row = floor(phase);
    let near = 1.0 - smoothstep(0.10, 0.75, depth);
    // Wave-set packets: long calm gaps between sets, and each crest breaks into staggered arcs.
    // The gates open up nearer shore so breakers keep reaching the beach even where the
    // open-sea swell packet is between sets; the far offshore fades back to the calm base tone.
    let g_big = vnoise(wpos * 0.010 + vec2<f32>(1.3 + tw * 0.010, -4.1 - tw * 0.007));
    let g_seg = vnoise(wpos * 0.030 + vec2<f32>(row * 13.7 - 2.7 + tw * 0.020, row * 7.1 + 8.3 + tw * 0.026));
    let gate = smoothstep(0.44 - 0.16 * near, 0.60 - 0.16 * near, g_big)
        * smoothstep(0.42 - 0.12 * near, 0.58 - 0.12 * near, g_seg);
    let far = 1.0 - smoothstep(0.50, 0.86, depth);
    let strength = gate * sea_f * (0.56 + 0.52 * near) * smoothstep(0.016, 0.050, depth) * far;
    // Phase profile: crest at pf ~ 0 (wrapped), lit front face 0.52..0.96, back slope 0.04..0.42.
    let front = smoothstep(0.52, 0.90, pf) * (1.0 - smoothstep(0.955, 1.0, pf));
    let crest = max(smoothstep(0.955, 0.985, pf), 1.0 - smoothstep(0.025, 0.06, pf));
    let back = (1.0 - smoothstep(0.06, 0.42, pf)) * step(0.04, pf);
    // Tones ride the sea body's own day/night scatter ramp.
    let wave_lo = mix(ocean_palette(0), scatter_stop(0u, night), 0.36);
    let wave_mid = mix(ocean_palette(1), scatter_stop(1u, night), 0.36);
    let wave_deep = mix(ocean_palette(3), scatter_stop(3u, night), 0.36);
    let face_lit = mix(ocean_base, mix(wave_mid, wave_lo, 0.35), 0.72);
    let crest_mid = mix(wave_mid, wave_lo, 0.50);
    let crest_core = mix(mix(wave_mid, wave_lo, 0.65), srgb_rgb(230.0, 253.0, 247.0), 0.35 * (1.0 - night));
    let back_dk = mix(ocean_base, wave_deep, 0.48);
    // Ordered-dither halftone layers: 25% coverage steps, densest at the crest; the pale core
    // only solidifies inside strong packets so crests read as dashed foam, never solid strokes.
    let a_back = dither_q(back * strength * 1.15, 0.25, bayer);
    col = mix(col, back_dk, a_back * 0.66);
    let a_front = dither_q(front * strength * 1.20, 0.25, bayer);
    col = mix(col, face_lit, a_front * 0.92);
    let a_crest = dither_q(crest * strength * 1.45, 0.25, bayer);
    col = mix(col, crest_mid, a_crest * 0.95);
    if (crest > 0.45 && strength > 0.45 && bayer < 0.72) {
        col = crest_core;
    }
    return col;
}

fn voronoi_edge(p: vec2<f32>, t: f32) -> f32 {
    let n = floor(p);
    let f = fract(p);
    var d1 = 8.0;
    var d2 = 8.0;
    for (var j = -1; j <= 1; j = j + 1) {
        for (var i = -1; i <= 1; i = i + 1) {
            let g = vec2<f32>(f32(i), f32(j));
            let rnd = hash22(n + g);
            let off = 0.5 + 0.34 * sin(t + 6.2831 * rnd);
            let r = g + off - f;
            let d = dot(r, r);
            if (d < d1) {
                d2 = d1;
                d1 = d;
            } else if (d < d2) {
                d2 = d;
            }
        }
    }
    return sqrt(d2) - sqrt(d1);
}

// Sparse crossing Voronoi caustic intersections (24-px cells, subtle pre-absorption web).
fn caustic_web(p: vec2<f32>, t: f32, seed: f32, y_scale: f32) -> f32 {
    let pp = vec2<f32>(p.x, p.y / max(y_scale, 0.5)) / 24.0;
    let e1 = voronoi_edge(pp + vec2<f32>(t * 0.08, -t * 0.05) + seed, t * 0.72);
    let e2 = voronoi_edge(pp * 1.18 + vec2<f32>(-t * 0.06, t * 0.07) + seed + 3.7, t * 0.65 + 1.9);
    let l1 = 1.0 - smoothstep(0.025, 0.085, e1);
    let l2 = 1.0 - smoothstep(0.025, 0.085, e2);
    // Keep primarily intersections & tight filaments so shallow water stays glassy, not busy.
    return max(min(l1, l2) * 1.35, max(l1, l2) * 0.28);
}

fn world_shimmer_offset(p: vec2<f32>, t: f32, fdir: vec2<f32>, fspd: f32, is_flow: bool) -> vec2<f32> {
    var p1 = p + vec2<f32>(t * 2.6, t * 1.1);
    var p2 = p - vec2<f32>(t * 1.7, -t * 2.1);
    if (is_flow) {
        p1 = p - fdir * (t * (10.0 + 14.0 * fspd));
        p2 = p - fdir * (t * (17.0 + 20.0 * fspd)) + vec2<f32>(13.7, 7.3);
    }
    let n1 = vec2<f32>(vnoise(p1 * 0.11 + vec2<f32>(1.3, 4.1)), vnoise(p1 * 0.11 + vec2<f32>(7.7, 2.3))) - 0.5;
    let n2 = vec2<f32>(vnoise(p2 * 0.19 + vec2<f32>(3.1, 9.7)), vnoise(p2 * 0.19 + vec2<f32>(8.3, 5.9))) - 0.5;
    return n1 * 0.72 + n2 * 0.38;
}

// Moving ordered-dither flow dashes for rivers: sparse, thin streaks aligned with the
// local current and advected downstream, stepped at 8 fps like the other pixel-water
// animations. Returns a 0..~0.6 threshold density so the dashes render as small ordered-
// dither marks rather than solid bright patches.
fn river_flow_dash_density(wpos: vec2<f32>, fdir: vec2<f32>, t: f32, fspd: f32) -> f32 {
    let td = floor(t * 8.0) / 8.0;
    let speed = 18.0 + 18.0 * fspd;
    let q = wpos - fdir * (td * speed);
    let perp = vec2<f32>(-fdir.y, fdir.x);
    let u = dot(q, fdir);
    let v = dot(q, perp);
    // Gently meandering rows across the flow; only 1-2 px around each row centre is used.
    let row_f = v / 8.0 + (vnoise(vec2<f32>(u * 0.035, 5.3)) - 0.5) * 1.1;
    let row = floor(row_f);
    let ry = abs(fract(row_f) - 0.5);
    if (ry > 0.18) { return 0.0; }
    // Sparse dashes along the row.
    let sl = 22.0;
    let su = u / sl + hash21(vec2<f32>(row, 3.7)) * 5.0;
    let seg = floor(su);
    let sf = fract(su);
    let sr = hash21(vec2<f32>(seg, row + 11.3));
    if (sr < 0.58) { return 0.0; }
    let l0 = 0.18 + 0.10 * hash21(vec2<f32>(seg + 7.0, row + 2.1));
    let l1 = l0 + 0.30 + 0.16 * sr;
    if (sf < l0 || sf > l1) { return 0.0; }
    let env = smoothstep(l0, l0 + 0.07, sf) * (1.0 - smoothstep(l1 - 0.07, l1, sf));
    let taper = 1.0 - smoothstep(0.09, 0.18, ry);
    return env * taper * 0.55;
}

fn world_shore_lap(p: vec2<f32>, t: f32) -> vec2<f32> {
    let phase = t * 1.15
        + 1.9 * sin(p.x * 0.028 + p.y * 0.021 + 1.7)
        + 0.9 * sin(p.x * 0.061 - p.y * 0.037 + 0.4);
    let lap = 0.5 + 0.5 * sin(phase);
    let rise = smoothstep(0.30, 0.78, lap);
    let lobe = clamp(
        0.55 + 0.28 * sin(p.x * 0.025 + p.y * 0.018 + 1.3) + 0.17 * sin(p.x * 0.055 - p.y * 0.030 - 0.6),
        0.25,
        1.0,
    );
    return vec2<f32>(rise, lobe);
}

fn beach_lace(px: vec2<f32>, tg: f32) -> f32 {
    let cell = floor(px);
    let n1 = vnoise(cell * 0.125 + vec2<f32>(tg * 0.20, -tg * 0.10));
    let n2 = vnoise(cell * 0.31 + vec2<f32>(-tg * 0.35 + 13.0, tg * 0.15 + 7.0));
    let n3 = vnoise(cell * 0.05 + vec2<f32>(tg * 0.06 + 3.7, 11.3));
    return 0.46 * n1 + 0.34 * n2 + 0.20 * n3;
}

fn world_lace_px(p: vec2<f32>) -> vec2<f32> {
    return p + vec2<f32>(vnoise(p * 0.045 + vec2<f32>(1.7, 4.3)), vnoise(p * 0.045 + vec2<f32>(5.1, 2.7))) * 7.0;
}

// Minimal world-anchored water movement trail. Each point left behind the moving
// wading/swimming explorer is just a tiny 3/4-projected dab (about 2-3 px) whose coverage
// fades with age; the fragment quantises it through the world-anchored Bayer matrix so the
// trail breaks into sparse ordered-dither specks. No rings, arcs or expanding bands.
fn trail_density(wpos: vec2<f32>) -> f32 {
    var density = 0.0;
    for (var i = 0; i < 14; i = i + 1) {
        let wp = wake_trail.points[i];
        if (wp.w > 0.01 && wp.z < 0.999) {
            let age = clamp(wp.z, 0.0, 1.0);
            let strength = clamp(wp.w, 0.0, 1.0);
            let d = wpos - wp.xy;
            // 3/4 perspective: a slightly flattened dab, wider than tall.
            let e = vec2<f32>(d.x, d.y * 1.7);
            let body = 1.0 - smoothstep(0.30, 1.70, length(e));
            density = max(density, body * (1.0 - age) * strength);
        }
    }
    return density;
}

fn sample_bed(px_i: vec2<i32>, depth: f32) -> vec4<f32> {
    // Bed art is sampled 1:1 at the pixel's own texel. The old wave/shimmer offset was
    // rounded to whole texels and jumped by 1 px along noise/depth contours, shearing the
    // bed row and making the riverbed crawl; the bed now stays put and seam-free.
    let raw = textureLoad(scene_tex, px_i, 0).rgb;
    // Keep subtle pebbles/shells visible in shallows without overpowering the jewel water hue.
    let fade = 1.0 - smoothstep(0.10, 0.42, depth);
    return vec4<f32>(raw, fade * 0.78);
}

// Weather-driven rain rings on lakes, rivers, marsh and the sea (hash cells, no PDE cost).
// Returns (colour, alpha); quantised stages and the world-anchored Bayer edge keep it pixel-crisp.
fn weather_rain_ring(wpos: vec2<f32>, t: f32, bayer: f32, amount: f32) -> vec4<f32> {
    let cell = vec2<f32>(22.0, 15.0);
    let c = floor(wpos / cell);
    let f = fract(wpos / cell);
    let h = hash21(c + vec2<f32>(4.7, 9.3));
    // Sparse, calm rain rings: ~1/5 of cells active in steady rain (never a shimmer carpet).
    let gate = amount * clamp(0.22 + 0.22 * amount, 0.0, 0.50);
    if (h > gate) {
        return vec4<f32>(0.0);
    }
    let ax = 0.22 + 0.56 * hash21(c + vec2<f32>(1.3, 6.8));
    let ay = 0.26 + 0.48 * hash21(c + vec2<f32>(7.9, 2.4));
    let ph = fract(t * 0.85 + hash21(c + vec2<f32>(5.1, 3.6)) * 3.0);
    let rel = (f - vec2<f32>(ax, ay)) * cell;
    // 3/4 view: rings are shallow ellipses, not flat circles.
    let d = length(rel / vec2<f32>(1.0, 0.62));
    let rad = mix(1.0, 5.6, ph);
    let ring = step(abs(d - rad), 0.58) * step(0.06, ph) * step(ph, 0.90);
    let fade = (1.0 - ph) * (0.55 + 0.45 * amount);
    let mask = ring * fade * amount * step(bayer, 0.86);
    let col = mix(srgb_rgb(176.0, 232.0, 236.0), srgb_rgb(240.0, 253.0, 252.0), 1.0 - ph);
    return vec4<f32>(col, clamp(mask, 0.0, 0.42));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let view_w = i32(u.ambient_and_grid.z);
    let view_h = i32(u.ambient_and_grid.w);
    let view_size = vec2<f32>(f32(view_w), f32(view_h));
    let px = floor(in.uv * view_size);
    let pos = px + 0.5;
    let px_i = clamp(vec2<i32>(px), vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));

    let t = u.time_and_params.x;
    let y_scale = u.time_and_params.y;
    let caustics_strength = u.time_and_params.w;
    let night = clamp(u.sky_mood.z, 0.0, 1.0);
    let m_exact = textureLoad(meta_tex, px_i, 0);
    let is_solid = m_exact.r > 0.5;
    let wpos = pos + u.world_origin.xy;
    let wpx = px + u.world_origin.xy;
    let wpx_i = vec2<i32>(floor(wpx));
    let bayer = bayer4(wpx_i);

    // Floating lily pads stay crisp above water.
    if (!is_solid && m_exact.b > 0.93 && m_exact.b < 0.97) {
        let lily_rgb = textureSampleLevel(scene_tex, scene_sampler, pos / view_size, 0.0).rgb;
        return vec4<f32>(lily_rgb, 1.0);
    }

    // Solid land: transparent except calm beach swash & wet-sand residue.
    if (is_solid) {
        if (m_exact.a > 0.5) {
            let f_sand = textureLoad(flow_tex, px_i, 0);
            let wet_here = f_sand.a;
            let dist_up = m_exact.b * 255.0;
            let t_foam = floor(t * 6.0) / 6.0;
            let raw_to_w = f_sand.rg * 2.0 - 1.0;
            var to_w = vec2<f32>(1.0, 0.0);
            if (length(raw_to_w) > 0.20) {
                to_w = normalize(raw_to_w);
            }
            let lap_res = world_shore_lap(wpos, t);
            let rise = lap_res.x;
            let lobe = lap_res.y;
            let rm = 2.0 + 8.5 * lobe;
            let reach = 1.0 + (rm - 1.0) * rise;
            let d_eff = dist_up + (vnoise(wpos * 0.14) - 0.5) * 1.4;
            let lace = beach_lace(world_lace_px(wpx - to_w * (t * 2.5)), t_foam);

            if (rise > 0.28 && d_eff <= reach && dist_up <= 12.0) {
                let edge_dist = reach - d_eff;
                let t_in = clamp(edge_dist / max(reach, 1.0), 0.0, 1.0);
                let advancing = rise > 0.52;
                let foam_hi = mix(srgb_rgb(242.0, 253.0, 251.0), srgb_rgb(217.0, 237.0, 248.0), night);
                let foam_mid = mix(srgb_rgb(196.0, 244.0, 242.0), srgb_rgb(169.0, 198.0, 216.0), night);
                let sheet_tip = srgb_rgb(174.0, 236.0, 228.0);
                let sheet_body = mix(srgb_rgb(108.0, 218.0, 208.0), scatter_ramp(0.08, night, bayer), 0.52);
                if (edge_dist < 1.5) {
                    if (lace > select(0.58, 0.42, advancing)) {
                        return vec4<f32>(select(foam_mid, foam_hi, advancing && edge_dist < 1.0), 0.78);
                    }
                    return vec4<f32>(sheet_tip, dither_q(0.36, 0.20, bayer));
                }
                if (edge_dist < 3.2 && lace > select(0.72, 0.60, advancing)) {
                    return vec4<f32>(foam_mid, dither_q(select(0.32, 0.54, advancing), 0.20, bayer));
                }
                return vec4<f32>(
                    mix(sheet_tip, sheet_body, smoothstep(0.08, 0.58, t_in)),
                    dither_q(mix(0.28, 0.58, smoothstep(0.0, 0.65, t_in)), 0.10, bayer),
                );
            }
            if (wet_here <= 0.04) {
                return vec4<f32>(0.0, 0.0, 0.0, 0.0);
            }
            // Ordered-dithered wet-sand residue alpha (4x4 stipple fade instead of flat bands).
            let wet_mix = dither_q(0.14 + 0.30 * clamp(wet_here, 0.0, 1.0), 0.075, bayer);
            return vec4<f32>(srgb_rgb(108.0, 84.0, 58.0), wet_mix);
        }
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    // ---- Water pixel ----
    let f_tex = textureLoad(flow_tex, px_i, 0);
    let style = i32(round(f_tex.a * 5.0));
    let is_flow = style == 4;
    let is_sea = style == 0 || style == 1;
    let is_cenote = style == 3;
    let is_swamp = style == 5;

    let world_alpha = m_exact.a;
    let world_estuary = clamp(m_exact.b * (255.0 / 230.0), 0.0, 1.0);
    let depth_raw = clamp(m_exact.g, 0.01, 1.0);

    // Light 4-tap water-only depth smoothing so bands contour smoothly around the shoreline.
    var d_sum = depth_raw * 2.0;
    var d_cnt = 2.0;
    for (var k = 0; k < 4; k = k + 1) {
        var off = vec2<i32>(6, 0);
        if (k == 1) { off = vec2<i32>(-6, 0); }
        else if (k == 2) { off = vec2<i32>(0, 6); }
        else if (k == 3) { off = vec2<i32>(0, -6); }
        let sp = clamp(px_i + off, vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
        let sm = textureLoad(meta_tex, sp, 0);
        if (sm.r <= 0.5) {
            d_sum += sm.g;
            d_cnt += 1.0;
        }
    }
    let d_wob = (vnoise(wpos * 0.018) - 0.5) * 0.030;
    let depth = clamp(mix(depth_raw, d_sum / d_cnt, smoothstep(0.03, 0.16, depth_raw)) + d_wob, 0.01, 1.0);

    let sim_s = textureSampleLevel(sim_tex, sim_sampler, pos / view_size, 0.0);
    let phys_h = (sim_s.r - 0.5) * 3.0;
    let dh_dx = (sim_s.g - 0.5) / 0.45;
    let dh_dy = (sim_s.b - 0.5) / 0.45;
    let foam_val = sim_s.a;

    let fraw = vec2<f32>(f_tex.r * 2.0 - 1.0, f_tex.g * 2.0 - 1.0);
    let flen = length(fraw);
    let fspd = f_tex.b;
    let fdir = select(vec2<f32>(0.0, 1.0), fraw / max(flen, 0.0001), flen > 0.08);
    let flow_on = is_flow && flen > 0.08;

    let surf_off = world_shimmer_offset(wpos, t, fdir, fspd, flow_on);
    let shim_x = dh_dx + surf_off.x * 0.55;
    let shim_y = dh_dy + surf_off.y * 0.55;

    // 1. Water body scatter (blends style palette with rich Beer-Lambert day/night ramp).
    // Inland water uses dithered depth-band contours (4x4 halftone between steps).
    // Open ocean uses a single calm base tone (no depth gradient or flat cel bands).
    // Neighborhood style weights blend any sea/river/lake/swamp seam with 4x4 Bayer stipple.
    var sea_w = select(0.0, 2.0, is_sea);
    var flow_w = select(0.0, 2.0, is_flow);
    var lake_w = select(0.0, 2.0, style == 2 || style == 3);
    var swamp_w = select(0.0, 2.0, is_swamp);
    var style_tot = 2.0;
    let s_offs = array<vec2<i32>, 8>(
        vec2<i32>(4, 0), vec2<i32>(-4, 0), vec2<i32>(0, 4), vec2<i32>(0, -4),
        vec2<i32>(8, 8), vec2<i32>(-8, 8), vec2<i32>(8, -8), vec2<i32>(-8, -8),
    );
    for (var k = 0; k < 8; k = k + 1) {
        let sp = clamp(px_i + s_offs[k], vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
        if (textureLoad(meta_tex, sp, 0).r <= 0.5) {
            let n_st = i32(round(textureLoad(flow_tex, sp, 0).a * 5.0));
            let wt = select(1.0, 0.7, k >= 4);
            if (n_st == 0 || n_st == 1) { sea_w += wt; }
            else if (n_st == 4) { flow_w += wt; }
            else if (n_st == 5) { swamp_w += wt; }
            else { lake_w += wt; }
            style_tot += wt;
        }
    }
    let sea_f = sea_w / style_tot;
    let flow_f = flow_w / style_tot;
    let lake_f = lake_w / style_tot;
    let swamp_f = swamp_w / style_tot;
    let swamp_d = dither_q(swamp_f, 0.25, bayer);

    let d_inland = clamp(depth + (bayer - 0.5) * 0.055, 0.0, 1.0);
    let band = depth_band(d_inland);
    let inland_sc = scatter_ramp(depth, night, bayer);
    let ocean_base = mix(ocean_palette(2), scatter_stop(2u, night), 0.36);
    let river_body = mix(river_palette(band), inland_sc, 0.36);
    let lake_body = mix(lake_palette(band), inland_sc, 0.36);
    let swamp_body = mix(world_swamp_palette(band), inland_sc, 0.28);

    let bd_sea = dither_q(sea_f, 0.25, bayer);
    let bd_flow = dither_q(flow_f, 0.25, bayer);
    let bd_lake = dither_q(lake_f, 0.25, bayer);
    let bd_sum = bd_sea + bd_flow + bd_lake + swamp_d;
    let raw_body = ocean_base * sea_f + river_body * flow_f + lake_body * lake_f + swamp_body * swamp_f;
    var water_body = select(
        raw_body,
        (ocean_base * bd_sea + river_body * bd_flow + lake_body * bd_lake + swamp_body * swamp_d) / max(bd_sum, 0.001),
        bd_sum > 0.001,
    );
    // River <-> ocean palette hand-over through the river mouth. `world_estuary` is ~1
    // across the mouth, ramps in over the last coast stretch on the river side and fades
    // out offshore. In the mouth zone the body colour is a smooth blend of the two
    // palettes (ocean_base <-> river_body) instead of the 8-tap style split, and the
    // hand-over is continuous across the river/sea style boundary (both branches meet at
    // the same 50/50 mix), so the river tints into the sea and the sea carries the river
    // tone out over a broad band with no step at the coast contour. Outside the mouth
    // zone (mouth_mix -> 0) the old dithered style blend is untouched.
    let estuary_w = clamp(world_estuary, 0.0, 1.0);
    let mouth_mix = smoothstep(0.0, 0.85, estuary_w);
    let fresh_river = 1.0 - 0.5 * mouth_mix;
    let fresh_sea = 0.5 * mouth_mix;
    let fresh = select(fresh_sea, fresh_river, is_flow);
    let mouth_body = mix(ocean_base, river_body, fresh);
    let mouth_on = select(select(0.0, 1.0, is_sea), 1.0, is_flow);
    water_body = mix(water_body, mouth_body, mouth_mix * mouth_on);

    // 2. Bed + pre-absorption inland Voronoi caustics -> Beer-Lambert per-channel extinction.
    let bed = sample_bed(px_i, depth);
    var bed_lit = bed.rgb;
    if (!is_sea && caustics_strength > 0.01) {
        let c_p = select(wpos, wpos - fdir * (t * (12.0 + 16.0 * fspd)), flow_on);
        let cw = caustic_web(c_p, t, select(1.3, 5.3, is_cenote), y_scale);
        let c_dmax = mix(0.38, 0.20, swamp_f);
        let c_fade = (1.0 - smoothstep(c_dmax * 0.55, c_dmax, depth)) * smoothstep(0.03, 0.08, depth);
        let c_amt = c_fade * mix(0.32, 0.14, swamp_f) * (1.0 - 0.4 * world_estuary) * clamp(caustics_strength, 0.0, 1.0);
        if (c_amt > 0.01) {
            let c_hi = mix(srgb_rgb(206.0, 248.0, 238.0), srgb_rgb(152.0, 196.0, 148.0), swamp_d);
            bed_lit = mix(bed_lit, bed_lit * 0.72 + c_hi * 0.58, clamp(cw * c_amt, 0.0, 0.48));
        }
    }
    // Strong red extinction + shallow optical floor turns beige seabed into glassy mint-turquoise
    // immediately at the waterline while keeping dark stones & shells readable underneath.
    // Open ocean fades the seabed out tightly past the lapping rim so no depth gradient appears.
    let L_opt = max(pow(depth, 1.05) * mix(4.20, 5.50, swamp_f), mix(0.18, 0.26, swamp_f));
    let sigma_clear = vec3<f32>(3.60, 0.95, 0.34);
    let sigma_est = vec3<f32>(1.65, 1.10, 0.65);
    let sigma_w = mix(sigma_clear, sigma_est, clamp(world_estuary + swamp_f * 0.65, 0.0, 1.0));
    let T_abs = exp(-sigma_w * L_opt);
    let absorbed = bed_lit * T_abs + water_body * (1.0 - T_abs);
    let sea_bed_fade = mix(1.0, (1.0 - smoothstep(0.02, 0.09, depth)) * 0.55, sea_f);
    var col = mix(water_body, absorbed, bed.a * mix(0.76, 0.62, swamp_f) * sea_bed_fade);

    // 3. Art-directed Fresnel equirect sky sheen.
    let refl_elev = mix(0.62, 1.24, clamp(in.uv.y, 0.0, 1.0));
    let ndv = clamp(sin(refl_elev), 0.0, 1.0);
    let fresnel = clamp(0.18 + 2.0 * pow(1.0 - ndv, 2.0), 0.18, 0.72);
    let sky_dir = normalize(vec3<f32>(shim_x * 0.25, clamp(0.32 + (1.0 - in.uv.y) * 0.42, 0.10, 0.85), -0.82 + shim_y * 0.22));
    let sky_c = sample_sky(sky_dir);
    let sky_raw = fresnel * mix(0.18, 0.10, swamp_f) * (1.0 - 0.15 * world_estuary);
    let sky_amt = dither_q(sky_raw, 0.04, bayer);
    col = mix(col, sky_c, clamp(sky_amt, 0.0, 0.24));

    // 3b. Open-ocean dither waves: ordered-dither halftone wave trains rolling toward the shore.
    if (sea_f > 0.02) {
        col = ocean_dither_waves(col, wpos, depth, t, bayer, night, sea_f, ocean_base);
    }

    // 4. Stepped 8-fps integer X-only row shear reflections (bank + planar sprites).
    let t_refl = floor(t * 8.0) / 8.0;
    let shear_raw = sin(px.y * select(0.42, 0.52, is_flow) + t_refl * select(2.2, 3.2, is_flow) + wpos.x * 0.025) * select(1.0, 1.4, is_flow) + dh_dx * 2.0;
    let refl_wx = clamp(round(shear_raw), -2.0, 2.0);
    let refl_slice = 0.86 + 0.14 * sin(px.y * 1.35 + t_refl * 3.0);

    // Bank/cliff mirror (attenuates shear near waterline so bank contact stays anchored).
    var shore_d = 0;
    for (var sd = 1; sd <= 24; sd = sd + 1) {
        let ny = px_i.y - sd;
        if (ny < 0) { break; }
        if (textureLoad(meta_tex, vec2<i32>(px_i.x, ny), 0).r > 0.5) {
            shore_d = sd;
            break;
        }
    }
    if (shore_d > 0) {
        let s_shear = round(refl_wx * clamp(f32(shore_d) / 6.0, 0.0, 1.0));
        let mir_y = px_i.y - shore_d * 2;
        let mir_x = px_i.x + i32(s_shear);
        if (mir_x >= 0 && mir_x < view_w && mir_y >= 0 && mir_y < view_h) {
            if (textureLoad(meta_tex, vec2<i32>(mir_x, mir_y), 0).r > 0.5) {
                let bank_tint = mix(vec3<f32>(0.68, 0.84, 0.94), vec3<f32>(0.76, 0.88, 0.72), swamp_d);
                let s_rgb = textureLoad(scene_tex, vec2<i32>(mir_x, mir_y), 0).rgb * bank_tint;
                let s_fade = dither_q((1.0 - f32(shore_d) / 25.0) * 0.40 * refl_slice * (0.65 + 0.35 * fresnel), 0.06, bayer);
                col = mix(col, s_rgb, clamp(s_fade, 0.0, 0.42));
            }
        }
    }

    // Planar above-water sprite/rock/tree/player reflections (sampled from `cloud_tex`).
    let refl_uv = clamp(in.uv + vec2<f32>(refl_wx / view_size.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0));
    let r_samp = textureSampleLevel(cloud_tex, cloud_sampler, refl_uv, 0.0);
    if (r_samp.a > 0.02) {
        let sil_tint = mix(vec3<f32>(0.70, 0.84, 0.96), vec3<f32>(0.80, 0.88, 0.74), swamp_d);
        let sil_col = mix(r_samp.rgb * sil_tint * 0.78, scatter_ramp(depth, night, bayer), 0.25);
        let sil_alpha = dither_q(r_samp.a * select(0.62, 0.48, is_flow) * refl_slice * (0.72 + 0.28 * fresnel), 0.08, bayer);
        col = mix(col, sil_col, sil_alpha);
    }

    // 5. Calm shimmer, river flowstreams & sparse 3x3 glints (rivers keep only flow dither).
    let shimmer = (vnoise((wpos + vec2<f32>(t * 3.0, t * 1.2)) * 0.08) - 0.5) * 0.03;
    col = col * (1.0 + shimmer);
    if (flow_on) {
        let fg = smoothstep(0.12, 0.36, fspd);
        let dd = river_flow_dash_density(wpos, fdir, t, fspd);
        if (dd > bayer) {
            // Lighten the water body's own colour so the dash reads clearly without ever
            // popping as a fixed bright glint; the moving signal is the dithered streak.
            let light = col * 1.45 + vec3<f32>(0.012, 0.030, 0.030);
            col = mix(col, light, 0.90 * fg);
        }
    }
    if (!is_swamp && !is_flow && depth > 0.14 && night < 0.7) {
        let tq7 = floor(t * 7.0);
        let gcell = floor(wpx / 3.0);
        let gl = hash21(gcell + vec2<f32>(95.0, 31.0));
        let bl = hash21(gcell + vec2<f32>(tq7 * 13.0, tq7 * 17.0));
        if (gl > 0.9990 && bl > 0.72 && all((wpx - gcell * 3.0) < vec2<f32>(1.5))) {
            col = mix(col, srgb_rgb(196.0, 242.0, 232.0), 0.38 * (1.0 - night));
        }
    }

    // Explorer water-interaction frame (view px): waterline feet, depth, wading/swimming.
    let feet_x = round(u.char_info.x);
    let feet_y = round(u.char_info.y + u.char_anim.z * 0.35);
    let char_depth = u.char_anim.w;
    let char_swim = char_depth > 0.36;
    let char_in_water = u.char_info.z > 0.5 && u.char_anim.z < 1.5;

    // Foam colours (night-aware, swamp-green) shared by the shoreline rim.
    let foam_mid = mix(mix(srgb_rgb(206.0, 236.0, 228.0), srgb_rgb(169.0, 198.0, 216.0), night), srgb_rgb(150.0, 174.0, 122.0), swamp_d);
    let foam_hi = mix(mix(srgb_rgb(244.0, 253.0, 246.0), srgb_rgb(217.0, 237.0, 248.0), night), srgb_rgb(196.0, 208.0, 148.0), swamp_d);

    // Swamp duckweed mats (parted around the explorer floating in them).
    if (is_swamp && f_tex.r > 0.28 && swamp_d > 0.01) {
        let cdx = (px.x - feet_x) / select(6.0, 9.5, char_swim);
        let cdy = (px.y - (feet_y - select(1.0, 3.0, char_swim))) / select(3.0, 4.6, char_swim);
        let parted = char_in_water && (cdx * cdx + cdy * cdy) < 1.0;
        if (!parted) {
            let dcol = select(srgb_rgb(82.0, 114.0, 64.0), srgb_rgb(148.0, 184.0, 96.0), f_tex.g > 0.62);
            col = mix(col, dcol, 0.82 * swamp_d);
        }
    }

    // 6. Local splash froth & ripples from PDE.
    let t_foam = floor(t * 6.0) / 6.0;
    let lace = beach_lace(world_lace_px(wpx), t_foam);
    if (foam_val > 0.08) {
        let sc = select(srgb_rgb(206.0, 242.0, 240.0), srgb_rgb(246.0, 254.0, 253.0), foam_val > 0.48);
        col = mix(col, sc, smoothstep(0.08, 0.42, foam_val) * select(0.55, 0.95, lace > 0.30));
    }
    if (!is_swamp && abs(phys_h) > 0.10) {
        col = mix(col, srgb_rgb(188.0, 246.0, 240.0), smoothstep(0.10, 0.36, abs(phys_h)) * 0.26);
    }

    // 6a. Minimal movement trail: tiny ordered-dither specks behind a moving wading/swimming
    // explorer. No rings, arcs or bands; standing still emits no points.
    let trail_d = trail_density(wpos);
    if (trail_d > 0.02) {
        let td = dither_q(trail_d, 0.25, bayer);
        if (td > 0.0) {
            col = mix(col, mix(foam_mid, foam_hi, td), td * 0.40);
        }
    }

    // 7. 6-fps SDF-style shoreline foam rim + 1px dark waterline contact line.
    let shore_breath = 0.5 + 0.5 * sin(t_foam * 1.25 + 4.8 * vnoise(wpos * 0.032));
    let shore_reach = (0.012 + 0.008 * shore_breath) * (1.0 - 0.22 * world_estuary) * mix(1.0, 0.72, swamp_f);
    // Ordered-dithered foam lacing threshold (world-anchored stipple edge, never crawls).
    let rim_thr = mix(0.42, 0.68, clamp(depth_raw / shore_reach, 0.0, 1.0)) + (bayer - 0.5) * 0.14;
    let in_shore_rim = depth_raw < shore_reach && lace > rim_thr;
    if (depth_raw < 0.006 && !in_shore_rim) {
        let contact_c = mix(srgb_rgb(40.0, 28.0, 13.0), scatter_ramp(0.65, night, bayer), 0.42);
        col = mix(col, contact_c, 0.56);
    }
    if (in_shore_rim) {
        col = select(foam_mid, foam_hi, depth_raw < shore_reach * 0.55 || shore_breath > 0.62);
    }

    // Weather: rain rings on the water surface (world-hashed, never touching the PDE).
    let rain_w = clamp(weather.params.x, 0.0, 1.0);
    if (rain_w > 0.04) {
        let wr = weather_rain_ring(wpos, t, bayer, rain_w);
        if (wr.a > 0.01) {
            col = mix(col, wr.rgb, wr.a);
        }
    }

    return vec4<f32>(col, world_alpha);
}
