import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Dynamic weather air passes (premultiplied blend: One / OneMinusSrcAlpha).
//
// Two quads share this shader:
//   * pass_id 0 (z 4.9, below night tint): world-anchored, Bayer-dithered mist banks.
//   * pass_id 1 (z 5.2, above night tint): engraved rain, drifting snow, dust veil and
//     sand streaks, wind-blown leaves/petals and the storm lightning flash/bolt.
//
// All pattern phases live in world pixels (`in.world_position.x`, `-in.world_position.y`),
// so panning the camera moves the weather field with the world instead of gluing drops to
// the view. Precipitation is drawn in the 480x270 virtual-pixel scale of the art brief:
// 1 px stair-stepped streaks, 1 px flakes, density over opacity, palette-safe day / dusk /
// night colours. The lightning flash is a capped additive exposure lift (bulk weather stays
// <= 1.0 linear; only the thin bolt core is allowed to bloom).

struct WeatherOverlayUniforms {
    // (elapsed_secs, view_w_world_px, view_h_world_px, zoom)
    time_view: vec4<f32>,
    // (rain, snow, storm, fog)
    precip: vec4<f32>,
    // (dust, leaves, wind_x_world_px_s, wind_y_world_px_s)
    air: vec4<f32>,
    // (gust 0..1, wetness, snow_cover, lightning_flash 0..LIGHTNING_FLASH_MAX)
    surface: vec4<f32>,
    // (bolt_x 0..1, bolt_seed 0..1, bolt 0..1, unused)
    lightning: vec4<f32>,
    // (day_factor, twilight_factor, night_factor, pass_id 0 fog / 1 precip)
    mood_pass: vec4<f32>,
    // sRGB 0..255 fog colour + unused
    fog_tint: vec4<f32>,
    // sRGB 0..255 primary leaf/petal colour
    leaf_a: vec4<f32>,
    // sRGB 0..255 secondary leaf/petal colour
    leaf_b: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: WeatherOverlayUniforms;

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

// Unbiased ordered-dither quantiser (Bayer threshold, 6-band stipple).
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

fn fbm2(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var val = 0.0;
    var amp = 0.55;
    let rot = mat2x2<f32>(0.80, -0.60, 0.60, 0.80);
    for (var i: i32 = 0; i < 3; i = i + 1) {
        val += amp * vnoise(p);
        p = rot * p * 2.07 + vec2<f32>(13.7, 7.3);
        amp *= 0.5;
    }
    return val;
}

// Weighted day / dusk / night sRGB colour picker (weights are sky factors).
fn mood_col(
    day_c: vec3<f32>,
    dusk_c: vec3<f32>,
    night_c: vec3<f32>,
    day: f32,
    tw: f32,
    night: f32,
) -> vec3<f32> {
    let sum = max(day + tw + night, 0.001);
    return (day_c * day + dusk_c * tw + night_c * night) / sum;
}

// ---------------------------------------------------------------------------
// Fog / mist pass (pass 0)
// ---------------------------------------------------------------------------
fn fog_layer(wpos: vec2<f32>, t: f32, wind: vec2<f32>, fog: f32, bayer: f32, uv: vec2<f32>) -> vec4<f32> {
    if (fog < 0.01) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    // World-anchored mist banks drift slowly with the same wind as the clouds/foliage.
    let drift = vec2<f32>(wind.x * 0.34, wind.y * 0.34) * t;
    let p = (wpos - drift) * vec2<f32>(1.0 / 156.0, 1.0 / 92.0);
    let roil = vec2<f32>(t * 0.007, -t * 0.005);
    let n1 = fbm2(p + vec2<f32>(3.1, 7.7) + roil);
    let n2 = vnoise(p * 2.15 + vec2<f32>(11.3, 2.4) - roil * 2.0);
    // Two patch families: broad glowing banks + thinner wind-combed wisps.
    let bank = smoothstep(0.44, 0.72, n1);
    let wisp = smoothstep(0.50, 0.80, n2) * (0.55 + 0.45 * n1);
    let dense = clamp(bank * 0.86 + wisp * 0.44 + bank * wisp * 0.40, 0.0, 1.15);
    // Keep the very edge of the view from reading like a rectangular fog card.
    let edge = smoothstep(0.0, 0.07, uv.x) * smoothstep(1.0, 0.93, uv.x)
        * smoothstep(0.0, 0.07, uv.y) * smoothstep(1.0, 0.93, uv.y);
    let raw_a = clamp(fog * dense * 0.40, 0.0, 0.34) * (0.55 + 0.45 * edge);
    let a = min(dither_q(raw_a, 0.045, bayer), 0.30);
    let tint = srgb(u.fog_tint.x, u.fog_tint.y, u.fog_tint.z);
    // Subtle warm lift at dawn/dusk (night tint handles the blue hour below this pass).
    let col = mix(tint, tint * vec3<f32>(1.06, 1.02, 0.97), clamp(u.mood_pass.y, 0.0, 1.0) * 0.5);
    return vec4<f32>(col * a, a);
}

// ---------------------------------------------------------------------------
// Rain: 1 px stair-stepped diagonal streaks in world-anchored lanes.
// Returns (coverage 0..1 with head-bright envelope, cell hash).
// ---------------------------------------------------------------------------
fn rain_lane(
    wpos: vec2<f32>,
    t: f32,
    vel: vec2<f32>,
    cell: vec2<f32>,
    length: f32,
    density: f32,
    seed: f32,
) -> vec2<f32> {
    let p = wpos - vel * t;
    let c = floor(p / cell);
    let f = fract(p / cell);
    let h = hash21(c + vec2<f32>(seed, seed * 1.7 + 3.3));
    if (h >= density) {
        return vec2<f32>(0.0, h);
    }
    let dx = 0.18 + 0.64 * hash21(c + vec2<f32>(seed + 4.3, 8.1));
    let dy = 0.38 + 0.46 * hash21(c + vec2<f32>(seed + 9.7, 2.2));
    let rel_x = (f.x - dx) * cell.x;
    let up = (dy - f.y) * cell.y;
    let slope = vel.x / max(vel.y, 0.001);
    // The tail trails up-screen, shifted opposite the wind by `slope` px per row.
    let off = rel_x + slope * up;
    let on_line = abs(off) < 0.62;
    let in_len = up >= 0.0 && up < length;
    let head = 1.0 - up / max(length, 0.001);
    let m = select(0.0, 1.0, on_line && in_len);
    return vec2<f32>(m * mix(0.34, 1.0, clamp(head, 0.0, 1.0)), h);
}

// Snow: 1 px (far/mid) or 2x2 diamond (near) flakes, each with a deterministic sway.
fn snow_lane(
    wpos: vec2<f32>,
    t: f32,
    vel: vec2<f32>,
    cell: vec2<f32>,
    density: f32,
    seed: f32,
    sway_px: f32,
    sway_freq: f32,
    radius: f32,
) -> vec2<f32> {
    let p = wpos - vel * t;
    let c = floor(p / cell);
    let f = fract(p / cell);
    let h = hash21(c + vec2<f32>(seed, seed * 1.7 + 1.3));
    if (h >= density) {
        return vec2<f32>(0.0, h);
    }
    let ph = hash21(c + vec2<f32>(seed + 6.1, 3.7)) * 6.2831853;
    let dx = 0.22 + 0.56 * hash21(c + vec2<f32>(seed + 2.9, 9.4))
        + (sway_px / cell.x) * sin(t * sway_freq + ph);
    let dy = 0.22 + 0.56 * hash21(c + vec2<f32>(seed + 8.2, 4.1));
    let rel = (f - vec2<f32>(dx, dy)) * cell;
    let dist = length(rel);
    return vec2<f32>(select(0.0, 1.0, dist < radius), h);
}

// Short wind-aligned dust dashes (2-5 px) in world cells.
fn dust_lane(
    wpos: vec2<f32>,
    t: f32,
    vel: vec2<f32>,
    cell: vec2<f32>,
    length: f32,
    density: f32,
    seed: f32,
) -> vec2<f32> {
    let p = wpos - vel * t;
    let c = floor(p / cell);
    let f = fract(p / cell);
    let h = hash21(c + vec2<f32>(seed, seed * 1.3 + 5.7));
    if (h >= density) {
        return vec2<f32>(0.0, h);
    }
    let dx = 0.10 + 0.40 * hash21(c + vec2<f32>(seed + 3.1, 8.4));
    let dy = 0.30 + 0.40 * hash21(c + vec2<f32>(seed + 7.6, 1.9));
    let rel = (f - vec2<f32>(dx, dy)) * cell;
    let on_line = abs(rel.y) < 0.62 && rel.x >= 0.0 && rel.x < length;
    return vec2<f32>(select(0.0, 1.0, on_line) * (1.0 - clamp(rel.x / max(length, 0.001), 0.0, 1.0) * 0.55), h);
}

// Thin procedural lightning bolt from the top edge down to ~38% of the view.
fn bolt_glow(uv: vec2<f32>, view: vec2<f32>, bolt_x: f32, seed: f32) -> vec3<f32> {
    let p = uv * view;
    let seg_h = view.y * 0.38 / 10.0;
    let base_x = bolt_x * view.x;
    let start_j = (hash21(vec2<f32>(seed + 1.7, 4.2)) - 0.5) * 16.0;
    var prev = vec2<f32>(base_x + start_j, -4.0);
    var core = 0.0;
    var halo = 0.0;
    for (var i: i32 = 1; i <= 10; i = i + 1) {
        let fi = f32(i);
        let wob = (hash21(vec2<f32>(seed + fi * 7.31, fi * 1.93)) - 0.5) * 30.0 * (fi / 10.0);
        let cur = vec2<f32>(base_x + wob, fi * seg_h);
        let ab = cur - prev;
        let ap = p - prev;
        let h = clamp(dot(ap, ab) / max(dot(ab, ab), 0.0001), 0.0, 1.0);
        let d = length(ap - ab * h);
        core = max(core, 1.0 - smoothstep(0.45, 1.15, d));
        halo = max(halo, (1.0 - smoothstep(1.1, 5.5, d)) * 0.30);
        prev = cur;
    }
    // One short fork off the fourth node.
    let fork_a = vec2<f32>(base_x + (hash21(vec2<f32>(seed + 9.3, 2.1)) - 0.5) * 18.0, 4.0 * seg_h);
    let fork_b = fork_a + vec2<f32>((hash21(vec2<f32>(seed + 3.4, 6.6)) - 0.5) * 42.0, -seg_h * 2.2);
    let fab = fork_b - fork_a;
    let fap = p - fork_a;
    let fh = clamp(dot(fap, fab) / max(dot(fab, fab), 0.0001), 0.0, 1.0);
    let fd = length(fap - fab * fh);
    core = max(core, (1.0 - smoothstep(0.4, 1.05, fd)) * 0.75);
    halo = max(halo, (1.0 - smoothstep(1.0, 4.5, fd)) * 0.22);
    let inner = srgb(215.0, 222.0, 255.0);
    let white = srgb(255.0, 255.0, 255.0);
    let rim = srgb(147.0, 165.0, 242.0);
    return white * core * 0.78 + inner * core * 0.22 + rim * halo;
}

// ---------------------------------------------------------------------------
// Precipitation pass (pass 1)
// ---------------------------------------------------------------------------
fn precip_layer(
    wpos: vec2<f32>,
    wind: vec2<f32>,
    t: f32,
    view: vec2<f32>,
    uv: vec2<f32>,
    bayer: f32,
    day: f32,
    tw: f32,
    night: f32,
) -> vec4<f32> {
    let rain = clamp(u.precip.x, 0.0, 1.0);
    let snow = clamp(u.precip.y, 0.0, 1.0);
    let storm = clamp(u.precip.z, 0.0, 1.0);
    let dust = clamp(u.air.x, 0.0, 1.0);
    let leaves = clamp(u.air.y, 0.0, 1.0);
    let gust = clamp(u.surface.x, 0.0, 1.2);
    var premul = vec3<f32>(0.0);
    var alpha = 0.0;
    let edge = smoothstep(0.0, 0.04, uv.x) * smoothstep(1.0, 0.96, uv.x)
        * smoothstep(0.0, 0.04, uv.y) * smoothstep(1.0, 0.96, uv.y);

    // ---- Warm dust veil + wind-combed sand streaks ----
    if (dust > 0.01) {
        let dp = (wpos - vec2<f32>(wind.x * 1.8, wind.y * 1.1) * t) * vec2<f32>(1.0 / 132.0, 1.0 / 84.0);
        let dn = fbm2(dp + vec2<f32>(1.7, 9.2) + vec2<f32>(t * 0.012, -t * 0.008));
        let veil = clamp(dust * (0.10 + 0.11 * smoothstep(0.32, 0.78, dn)), 0.0, 0.20);
        let va = dither_q(veil, 0.035, bayer) * (0.65 + 0.35 * edge);
        let dust_col = mood_col(
            srgb(217.0, 179.0, 124.0),
            srgb(205.0, 152.0, 116.0),
            srgb(120.0, 108.0, 132.0),
            day, tw, night,
        );
        premul += dust_col * va;
        alpha = 1.0 - (1.0 - alpha) * (1.0 - va);

        let svel = vec2<f32>(wind.x * 14.0 + 34.0, wind.y * 9.0 + 6.0) * (0.85 + 0.35 * gust);
        let sdens = clamp(dust * 0.32, 0.0, 0.45);
        let d1 = dust_lane(wpos, t, svel, vec2<f32>(38.0, 15.0), 4.5, sdens, 21.3);
        let d2 = dust_lane(wpos, t, svel * 0.70, vec2<f32>(54.0, 21.0), 5.5, sdens * 0.75, 47.1);
        let sand_col = mood_col(srgb(250.0, 226.0, 170.0), srgb(240.0, 200.0, 150.0), srgb(150.0, 128.0, 140.0), day, tw, night);
        let da = clamp((d1.x * 0.26 + d2.x * 0.16) * dust, 0.0, 0.36);
        premul += sand_col * da;
        alpha = 1.0 - (1.0 - alpha) * (1.0 - da);
    }

    // ---- Engraved rain: far / mid / near layers ----
    if (rain > 0.01) {
        let far_col = mood_col(srgb(180.0, 200.0, 218.0), srgb(178.0, 184.0, 216.0), srgb(113.0, 133.0, 184.0), day, tw, night);
        let mid_col = mood_col(srgb(205.0, 222.0, 238.0), srgb(224.0, 203.0, 200.0), srgb(140.0, 162.0, 218.0), day, tw, night);
        let near_col = mood_col(srgb(230.0, 241.0, 250.0), srgb(255.0, 225.0, 200.0), srgb(169.0, 191.0, 236.0), day, tw, night);
        // Occupancy depends only on intensity so gust pulses brighten the rain instead of
        // switching whole cells on/off (which read as blinking drops).
        let gust_gain = 0.82 + 0.30 * gust;
        let density = clamp(rain * 1.15, 0.0, 1.0);
        let v_far = vec2<f32>(wind.x * 5.0, 200.0 + 35.0 * rain);
        let v_mid = vec2<f32>(wind.x * 9.0, 315.0 + 45.0 * rain);
        let v_near = vec2<f32>(wind.x * 14.0, 430.0 + 70.0 * rain);
        let l_far = rain_lane(wpos, t, v_far, vec2<f32>(22.0, 24.0), 4.6, clamp(0.30 * density, 0.0, 1.0), 2.3);
        let l_mid = rain_lane(wpos, t, v_mid, vec2<f32>(32.0, 44.0), 8.5, clamp(0.50 * density, 0.0, 1.0), 17.1);
        let near_on = clamp((rain - 0.24) * 1.8, 0.0, 1.0);
        let l_near = rain_lane(wpos, t, v_near, vec2<f32>(56.0, 80.0), 12.5, clamp(0.55 * near_on, 0.0, 1.0), 31.7);
        let raw_weights = l_far.x * 0.30 + l_mid.x * 0.46 + l_near.x * 0.68;
        let ra = clamp(raw_weights * gust_gain, 0.0, 0.84);
        let rcol = (far_col * (l_far.x * 0.30) + mid_col * (l_mid.x * 0.46) + near_col * (l_near.x * 0.68))
            / max(raw_weights, 0.0001);
        premul += rcol * ra;
        alpha = 1.0 - (1.0 - alpha) * (1.0 - ra);
    }

    // ---- Snow: three drifting, swaying layers ----
    if (snow > 0.01) {
        let far_col = mood_col(srgb(201.0, 221.0, 245.0), srgb(214.0, 208.0, 236.0), srgb(150.0, 170.0, 224.0), day, tw, night);
        let mid_col = mood_col(srgb(232.0, 244.0, 255.0), srgb(240.0, 226.0, 238.0), srgb(188.0, 204.0, 244.0), day, tw, night);
        let near_col = mood_col(srgb(255.0, 255.0, 255.0), srgb(255.0, 239.0, 224.0), srgb(220.0, 230.0, 252.0), day, tw, night);
        let density = clamp(snow * 1.05, 0.0, 1.15);
        let v_far = vec2<f32>(wind.x * 2.6, 34.0);
        let v_mid = vec2<f32>(wind.x * 4.1, 60.0);
        let v_near = vec2<f32>(wind.x * 5.6, 86.0);
        let f_far = snow_lane(wpos, t, v_far, vec2<f32>(18.0, 18.0), clamp(0.35 * density, 0.0, 1.0), 5.3, 1.6, 1.8, 0.86);
        let f_mid = snow_lane(wpos, t, v_mid, vec2<f32>(26.0, 26.0), clamp(0.35 * density, 0.0, 1.0), 23.9, 3.0, 1.5, 1.02);
        let f_near = snow_lane(wpos, t, v_near, vec2<f32>(44.0, 48.0), clamp(0.25 * density, 0.0, 1.0), 41.7, 5.2, 1.2, 1.48);
        let sa = clamp(f_far.x * 0.44 + f_mid.x * 0.66 + f_near.x * 0.90, 0.0, 0.95);
        let scol = (far_col * (f_far.x * 0.44) + mid_col * (f_mid.x * 0.66) + near_col * (f_near.x * 0.90))
            / max(f_far.x * 0.44 + f_mid.x * 0.66 + f_near.x * 0.90, 0.0001);
        premul += scol * sa;
        alpha = 1.0 - (1.0 - alpha) * (1.0 - sa);
    }

    // ---- Wind-blown leaves / petals (world-anchored cells, same wind as foliage) ----
    if (leaves > 0.04) {
        let cell = vec2<f32>(48.0, 38.0);
        let vel = vec2<f32>(wind.x * 3.6 + 14.0, 22.0 + wind.y * 1.4);
        let p = wpos - vel * t;
        let c = floor(p / cell);
        let f = fract(p / cell);
        let h = hash21(c + vec2<f32>(3.7, 17.9));
        let d = clamp(leaves * 0.34, 0.0, 0.38);
        if (h < d) {
            let ph = hash21(c + vec2<f32>(11.2, 5.4)) * 6.2831853;
            let dx = 0.24 + 0.52 * hash21(c + vec2<f32>(2.1, 8.3))
                + (3.6 / cell.x) * sin(t * 1.9 + ph);
            let dy = 0.22 + 0.56 * hash21(c + vec2<f32>(7.4, 1.6))
                + (2.0 / cell.y) * cos(t * 2.7 + ph * 1.7);
            let rel = (f - vec2<f32>(dx, dy)) * cell;
            let tumble = 0.35 + 0.65 * abs(sin(t * 7.5 + ph));
            let inside = abs(rel.x) < 1.55 * tumble && abs(rel.y) < 1.45;
            if (inside) {
                let col = select(srgb(u.leaf_a.x, u.leaf_a.y, u.leaf_a.z), srgb(u.leaf_b.x, u.leaf_b.y, u.leaf_b.z), h > d * 0.55);
                let lc = mix(col, mood_col(col, col * vec3<f32>(0.90, 0.82, 0.96), col * vec3<f32>(0.56, 0.63, 0.86), day, tw, night), 0.55);
                let la = 0.82;
                premul += lc * la;
                alpha = 1.0 - (1.0 - alpha) * (1.0 - la);
            }
        }
    }

    // ---- Lightning bolt (the full-screen flash is the multiply exposure quad) ----
    let bolt = clamp(u.lightning.z, 0.0, 1.0);
    var add = vec3<f32>(0.0);
    if (bolt > 0.001) {
        add += bolt_glow(uv, view, clamp(u.lightning.x, 0.05, 0.95), u.lightning.y * 97.0) * bolt;
    }
    return vec4<f32>(premul + add, alpha);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // World-anchored pixel grid (same phase as atmosphere.wesl / cloud_shadow.wesl).
    let world_px = vec2<f32>(in.world_position.x, -in.world_position.y);
    let wpos = floor(world_px) + vec2<f32>(0.5);
    let wpx = vec2<i32>(i32(floor(world_px.x)), i32(floor(world_px.y)));
    let bayer = bayer4(wpx);
    let t = u.time_view.x;
    let view = u.time_view.yz;
    let day = clamp(u.mood_pass.x, 0.0, 1.0);
    let tw = clamp(u.mood_pass.y, 0.0, 1.0);
    let night = clamp(u.mood_pass.z, 0.0, 1.0);
    // Precipitation lanes live in zoom-scaled view coordinates: p = world_px * zoom, so
    // the visible p-space stays ~480x270 virtual pixels at every zoom stop (constant
    // on-screen density and 1 virtual-pixel streaks) while lanes stay pinned to the world.
    let zoom = max(u.time_view.w, 0.1);
    // Use the unfloored world position for p-space: flooring to world pixels before the
    // zoom multiply would sample at 2 px / 3 px steps at 1.5x / 2x zoom (streak aliasing).
    let ppos = world_px * zoom;
    let wind_p = u.air.zw * zoom;
    if (u.mood_pass.w < 0.5) {
        // Fog banks use the same virtual-pixel scale, so one bank stays one bank at every zoom.
        return fog_layer(ppos, t, wind_p, clamp(u.precip.w, 0.0, 1.0), bayer, in.uv);
    }
    let pview = view * zoom;
    return precip_layer(ppos, wind_p, t, pview, in.uv, bayer, day, tw, night);
}
