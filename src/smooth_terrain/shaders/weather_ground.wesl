import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Weather ground pass (z 0.08: above painted terrain, below the water overlay at 0.15 and
// below every sprite/shadow). Premultiplied blend (One / OneMinusSrcAlpha).
//
//   * Wet ground: cool blue-biased ground tint in 5 ordered-dither steps (spotty -> soaked).
//   * Puddles: irregular world-anchored "sky-holes" that grow after wetness ~0.6, with
//     sparse 1 px sky glints.
//   * Snow cover: 5-step Bayer-halftoned pale snow dusting (never a flat white sheet; the
//     night tint above colours it blue after dark).
//   * Dust film + animated 1 px rain splash ticks/rings (world cells, quantised stages).
//
// Like every other world overlay, the pattern grid is world-anchored (`world_position`),
// so it scrolls with the terrain and never follows the explorer.

struct WeatherGroundUniforms {
    // (elapsed_secs, view_w_world_px, view_h_world_px, zoom)
    time_view: vec4<f32>,
    // (wetness, snow_cover, dust, rain)
    weather: vec4<f32>,
    // (day_factor, twilight_factor, night_factor, unused)
    mood: vec4<f32>,
    // (wind_x, wind_y, storm, unused)
    wind: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: WeatherGroundUniforms;

fn srgb_ch(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn srgb(r: f32, g: f32, b: f32) -> vec3<f32> {
    return vec3<f32>(srgb_ch(r / 255.0), srgb_ch(g / 255.0), srgb_ch(b / 255.0));
}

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

fn dither_q(x: f32, q: f32, b: f32) -> f32 {
    let s = max(x, 0.0) / max(q, 0.0001);
    let lo = floor(s);
    return clamp((lo + step(b, s - lo)) * q, 0.0, 1.0);
}

// Unbiased ordered-dither quantiser into `bands` halftone steps (matches atmosphere.wesl).
fn quantize_dither(x: f32, bands: f32, b: f32) -> f32 {
    let s = clamp(x, 0.0, 1.0) * bands;
    let lo = floor(s);
    return clamp((lo + step(b, s - lo)) / bands, 0.0, 1.0);
}

fn hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    let d = dot(p3, vec3<f32>(p3.y + 33.33, p3.z + 33.33, p3.x + 33.33));
    return fract((p3.x + p3.y) * d);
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

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let world_px = vec2<f32>(in.world_position.x, -in.world_position.y);
    let wpos = floor(world_px) + vec2<f32>(0.5);
    let wpx = vec2<i32>(i32(floor(world_px.x)), i32(floor(world_px.y)));
    let bayer = bayer4(wpx);
    let t = u.time_view.x;
    let wet = clamp(u.weather.x, 0.0, 1.0);
    let snow = clamp(u.weather.y, 0.0, 1.0);
    let dust = clamp(u.weather.z, 0.0, 1.0);
    let rain = clamp(u.weather.w, 0.0, 1.0);
    let tw = clamp(u.mood.y, 0.0, 1.0);
    if (wet + snow + dust + rain < 0.015) {
        return vec4<f32>(0.0);
    }

    var premul = vec3<f32>(0.0);
    var trans = 1.0;

    // ---- Wet ground: blue-biased cool tint in 5 halftone coverage steps ----
    if (wet > 0.01) {
        let wet_cov = quantize_dither(wet, 5.0, bayer);
        let wet_col = mix(srgb(143.0, 169.0, 204.0), srgb(141.0, 138.0, 184.0), tw * 0.85);
        let wet_a = wet_cov * 0.20;
        premul += trans * wet_col * wet_a;
        trans *= 1.0 - wet_a;

        // Puddles: irregular sky-holes that grow once the ground is properly soaked.
        let puddle_t = smoothstep(0.56, 0.84, wet);
        if (puddle_t > 0.01) {
            let pn = vnoise(wpos * vec2<f32>(0.034, 0.047) + vec2<f32>(3.7, 9.1)) * 0.64
                + vnoise(wpos * vec2<f32>(0.090, 0.118) + vec2<f32>(17.3, 1.2)) * 0.36;
            // Patches, not a flood: at full wetness only ~1/3 of the ground is a sky-hole.
            let threshold = 0.68 - 0.14 * puddle_t;
            let inside = pn + (bayer - 0.5) * 0.055 > threshold;
            if (inside) {
                let body = mix(srgb(157.0, 184.0, 210.0), srgb(129.0, 140.0, 184.0), tw * 0.7);
                let body_a = 0.25 * smoothstep(0.0, 0.40, puddle_t);
                premul += trans * body * body_a;
                trans *= 1.0 - body_a;
                // Sparse 1 px sky glint, world-anchored to small cells.
                let gc = floor(wpos / vec2<f32>(9.0, 6.0));
                let gh = hash21(gc + vec2<f32>(4.2, 7.4));
                let gf = fract(wpos / vec2<f32>(9.0, 6.0));
                if (gh > 0.80 && abs(gf.x - 0.30) < 0.11 && abs(gf.y - 0.34) < 0.12) {
                    let glint_col = mix(srgb(227.0, 242.0, 251.0), srgb(243.0, 214.0, 184.0), tw * 0.7);
                    let ga = 0.34;
                    premul += trans * glint_col * ga;
                    trans *= 1.0 - ga;
                }
                // Dashed 8 fps ripple ring inside larger pools (readable rain-on-puddle life).
                let rt = floor(t * 8.0) / 8.0;
                let rc = floor(wpos / vec2<f32>(13.0, 9.0));
                let rh = hash21(rc + vec2<f32>(8.6, 3.1));
                if (rh > 0.55 && rain > 0.08) {
                    let rf = fract(wpos / vec2<f32>(13.0, 9.0)) - vec2<f32>(0.5, 0.5);
                    let rad = 2.2 + 2.6 * fract(rt * 1.3 + rh * 3.0);
                    let d = length(rf * vec2<f32>(13.0, 9.0) / vec2<f32>(1.0, 0.65));
                    if (abs(d - rad) < 0.58) {
                        let ring_col = mix(srgb(207.0, 228.0, 241.0), srgb(134.0, 165.0, 194.0), 0.35);
                        let ra = 0.32 * clamp(rain * 1.2, 0.0, 1.0);
                        premul += trans * ring_col * ra;
                        trans *= 1.0 - ra;
                    }
                }
            }
        }
    }

    // ---- Blowing dust film on the ground ----
    if (dust > 0.02) {
        let da = dither_q(dust * 0.085, 0.028, bayer);
        let dust_col = mix(srgb(217.0, 179.0, 124.0), srgb(205.0, 152.0, 116.0), tw * 0.8);
        premul += trans * dust_col * da;
        trans *= 1.0 - da;
    }

    // ---- Snow cover: 5-step Bayer-halftoned pale dusting ----
    if (snow > 0.01) {
        let sc = quantize_dither(smoothstep(0.04, 0.86, snow), 5.0, bayer);
        let sn = vnoise(wpos * 0.045 + vec2<f32>(8.1, 3.3)) * 0.60
            + vnoise(wpos * 0.130 + vec2<f32>(1.9, 7.7)) * 0.40;
        let snow_col = mix(srgb(214.0, 227.0, 240.0), srgb(239.0, 245.0, 250.0), smoothstep(0.35, 0.70, sn));
        let snow_col_t = mix(snow_col, srgb(232.0, 212.0, 216.0), tw * 0.35);
        // Never a flat white sheet: cap the blend so the biome palette still breathes through.
        let snow_a = sc * 0.82 * (0.74 + 0.26 * smoothstep(0.25, 0.75, sn));
        premul += trans * snow_col_t * snow_a;
        trans *= 1.0 - snow_a;
    }

    // ---- Rain splash ticks / broken 1 px rings on land (world cells) ----
    if (rain > 0.12 && trans > 0.03) {
        let cell = vec2<f32>(24.0, 18.0);
        let c = floor(wpos / cell);
        let f = fract(wpos / cell);
        let h = hash21(c + vec2<f32>(5.3, 12.7));
        let h2 = hash21(c + vec2<f32>(9.1, 2.6));
        let h3 = hash21(c + vec2<f32>(3.3, 8.8));
        let amount = clamp((rain - 0.06) * 0.55, 0.0, 0.50);
        if (h < amount) {
            let anchor = vec2<f32>(0.25 + 0.50 * h2, 0.28 + 0.44 * h3);
            let phase = fract(t * 1.35 + h2 * 3.0);
            let rel = (f - anchor) * cell;
            if (phase < 0.36) {
                // 1-2 px impact tick.
                if (length(rel - vec2<f32>(0.0, phase * 2.4)) < 0.85) {
                    let sc = srgb(207.0, 228.0, 241.0);
                    let sa = 0.66 * amount;
                    premul += trans * sc * sa;
                    trans *= 1.0 - sa;
                }
            } else {
                // Expanding broken ellipse ring, quantised through Bayer.
                let rad = mix(1.1, 4.4, (phase - 0.36) / 0.64);
                let d = length(rel / vec2<f32>(1.0, 0.62));
                if (abs(d - rad) < 0.58 && bayer < 0.82) {
                    let sc = mix(srgb(207.0, 228.0, 241.0), srgb(134.0, 165.0, 194.0), (phase - 0.36) / 0.64 * 0.7);
                    let sa = 0.44 * amount * (1.0 - (phase - 0.36) / 0.64 * 0.45);
                    premul += trans * sc * sa;
                    trans *= 1.0 - sa;
                }
            }
        }
    }

    let total_a = 1.0 - trans;
    if (total_a < 0.002) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(premul, total_a);
}
