// ============================================================================
// world_weather_overlay.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/weather_overlay.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader weather_overlay
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded, blend_premul_alpha;

// VertexOutput.world_position (Bevy mesh2d world px, Y up).
// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).
varying vec4 v_world_position;

// ---- Uniforms: struct WeatherOverlayUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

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

// (elapsed_secs, view_w_world_px, view_h_world_px, zoom)
uniform vec4 u_time_view = vec4(0.0, 480.0, 270.0, 1.0);

// (rain, snow, storm, fog)
uniform vec4 u_precip = vec4(0.0, 0.0, 0.0, 0.0);

// (dust, leaves, wind_x_world_px_s, wind_y_world_px_s)
uniform vec4 u_air = vec4(0.0, 0.0, 7.0, 2.5);

// (gust 0..1, wetness, snow_cover, lightning_flash 0..LIGHTNING_FLASH_MAX)
uniform vec4 u_surface = vec4(0.0, 0.0, 0.0, 0.0);

// (bolt_x 0..1, bolt_seed 0..1, bolt 0..1, unused)
uniform vec4 u_lightning = vec4(0.0, 0.0, 0.0, 0.0);

// (day_factor, twilight_factor, night_factor, pass_id 0 fog / 1 precip)
uniform vec4 u_mood_pass = vec4(1.0, 0.0, 0.0, 1.0);

// sRGB 0..255 fog colour + unused
uniform vec4 u_fog_tint = vec4(199.0, 213.0, 212.0, 0.0);

// sRGB 0..255 primary leaf/petal colour
uniform vec4 u_leaf_a = vec4(250.0, 246.0, 232.0, 0.0);

// sRGB 0..255 secondary leaf/petal colour
uniform vec4 u_leaf_b = vec4(244.0, 196.0, 208.0, 0.0);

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

float bayer4(ivec2 p) {
    float m[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

    int idx = (((p.y & 3) * 4) + (p.x & 3));
    return ((m[idx] + 0.5) / 16.0);
}

// Unbiased ordered-dither quantiser (Bayer threshold, 6-band stipple).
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

float fbm2(vec2 p_in) {
    vec2 p = p_in;
    float val = 0.0;
    float amp = 0.55;
    mat2 rot = mat2(vec2(0.80, (-0.60)), vec2(0.60, 0.80));
    for (int i = 0; (i < 3); i = (i + 1)) {
        val += (amp * vnoise(p));
        p = (((rot * p) * 2.07) + vec2(13.7, 7.3));
        amp *= 0.5;
    }
    return val;
}

// Weighted day / dusk / night sRGB colour picker (weights are sky factors).
vec3 mood_col(vec3 day_c, vec3 dusk_c, vec3 night_c, float day, float tw, float night) {

    float sum = max(((day + tw) + night), 0.001);
    return ((((day_c * day) + (dusk_c * tw)) + (night_c * night)) / sum);
}

// ---------------------------------------------------------------------------
// Fog / mist pass (pass 0)
// ---------------------------------------------------------------------------
vec4 fog_layer(vec2 wpos, float t, vec2 wind, float fog, float bayer, vec2 uv) {
    if ((fog < 0.01)) {
        return vec4(0.0, 0.0, 0.0, 0.0);
    }
    // World-anchored mist banks drift slowly with the same wind as the clouds/foliage.
    vec2 drift = (vec2((wind.x * 0.34), (wind.y * 0.34)) * t);
    vec2 p = ((wpos - drift) * vec2((1.0 / 156.0), (1.0 / 92.0)));
    vec2 roil = vec2((t * 0.007), ((-t) * 0.005));
    float n1 = fbm2(((p + vec2(3.1, 7.7)) + roil));
    float n2 = vnoise((((p * 2.15) + vec2(11.3, 2.4)) - (roil * 2.0)));
    // Two patch families: broad glowing banks + thinner wind-combed wisps.
    float bank = smoothstep(0.44, 0.72, n1);
    float wisp = (smoothstep(0.50, 0.80, n2) * (0.55 + (0.45 * n1)));
    float dense = clamp((((bank * 0.86) + (wisp * 0.44)) + ((bank * wisp) * 0.40)), 0.0, 1.15);
    // Keep the very edge of the view from reading like a rectangular fog card.
    float edge = (((smoothstep(0.0, 0.07, uv.x) * smoothstep(1.0, 0.93, uv.x)) * smoothstep(0.0, 0.07, uv.y)) * smoothstep(1.0, 0.93, uv.y));

    float raw_a = (clamp(((fog * dense) * 0.40), 0.0, 0.34) * (0.55 + (0.45 * edge)));
    float a = min(dither_q(raw_a, 0.045, bayer), 0.30);
    vec3 tint = srgb(u_fog_tint.x, u_fog_tint.y, u_fog_tint.z);
    // Subtle warm lift at dawn/dusk (night tint handles the blue hour below this pass).
    vec3 col = mix(tint, (tint * vec3(1.06, 1.02, 0.97)), (clamp(u_mood_pass.y, 0.0, 1.0) * 0.5));
    return vec4((col * a), a);
}

// ---------------------------------------------------------------------------
// Rain: 1 px stair-stepped diagonal streaks in world-anchored lanes.
// Returns (coverage 0..1 with head-bright envelope, cell hash).
// ---------------------------------------------------------------------------
vec2 rain_lane(vec2 wpos, float t, vec2 vel, vec2 cell, float length_w, float density, float seed) {

    vec2 p = (wpos - (vel * t));
    vec2 c = floor((p / cell));
    vec2 f = fract((p / cell));
    float h = hash21((c + vec2(seed, ((seed * 1.7) + 3.3))));
    if ((h >= density)) {
        return vec2(0.0, h);
    }
    float dx = (0.18 + (0.64 * hash21((c + vec2((seed + 4.3), 8.1)))));
    float dy = (0.38 + (0.46 * hash21((c + vec2((seed + 9.7), 2.2)))));
    float rel_x = ((f.x - dx) * cell.x);
    float up = ((dy - f.y) * cell.y);
    float slope = (vel.x / max(vel.y, 0.001));
    // The tail trails up-screen, shifted opposite the wind by `slope` px per row.
    float off = (rel_x + (slope * up));
    bool on_line = (abs(off) < 0.62);
    bool in_len = ((up >= 0.0) && (up < length_w));
    float head = (1.0 - (up / max(length_w, 0.001)));
    float m = (((on_line && in_len)) ? (1.0) : (0.0));
    return vec2((m * mix(0.34, 1.0, clamp(head, 0.0, 1.0))), h);
}

// Snow: 1 px (far/mid) or 2x2 diamond (near) flakes, each with a deterministic sway.
vec2 snow_lane(vec2 wpos, float t, vec2 vel, vec2 cell, float density, float seed, float sway_px, float sway_freq, float radius) {

    vec2 p = (wpos - (vel * t));
    vec2 c = floor((p / cell));
    vec2 f = fract((p / cell));
    float h = hash21((c + vec2(seed, ((seed * 1.7) + 1.3))));
    if ((h >= density)) {
        return vec2(0.0, h);
    }
    float ph = (hash21((c + vec2((seed + 6.1), 3.7))) * 6.2831853);
    float dx = ((0.22 + (0.56 * hash21((c + vec2((seed + 2.9), 9.4))))) + ((sway_px / cell.x) * sin(((t * sway_freq) + ph))));

    float dy = (0.22 + (0.56 * hash21((c + vec2((seed + 8.2), 4.1)))));
    vec2 rel = ((f - vec2(dx, dy)) * cell);
    float dist = length(rel);
    return vec2((((dist < radius)) ? (1.0) : (0.0)), h);
}

// Short wind-aligned dust dashes (2-5 px) in world cells.
vec2 dust_lane(vec2 wpos, float t, vec2 vel, vec2 cell, float length_w, float density, float seed) {

    vec2 p = (wpos - (vel * t));
    vec2 c = floor((p / cell));
    vec2 f = fract((p / cell));
    float h = hash21((c + vec2(seed, ((seed * 1.3) + 5.7))));
    if ((h >= density)) {
        return vec2(0.0, h);
    }
    float dx = (0.10 + (0.40 * hash21((c + vec2((seed + 3.1), 8.4)))));
    float dy = (0.30 + (0.40 * hash21((c + vec2((seed + 7.6), 1.9)))));
    vec2 rel = ((f - vec2(dx, dy)) * cell);
    bool on_line = (((abs(rel.y) < 0.62) && (rel.x >= 0.0)) && (rel.x < length_w));
    return vec2((((on_line) ? (1.0) : (0.0)) * (1.0 - (clamp((rel.x / max(length_w, 0.001)), 0.0, 1.0) * 0.55))), h);
}

// Thin procedural lightning bolt from the top edge down to ~38% of the view.
vec3 bolt_glow(vec2 uv, vec2 view, float bolt_x, float seed) {
    vec2 p = (uv * view);
    float seg_h = ((view.y * 0.38) / 10.0);
    float base_x = (bolt_x * view.x);
    float start_j = ((hash21(vec2((seed + 1.7), 4.2)) - 0.5) * 16.0);
    vec2 prev = vec2((base_x + start_j), (-4.0));
    float core = 0.0;
    float halo = 0.0;
    for (int i = 1; (i <= 10); i = (i + 1)) {
        float fi = float(i);
        float wob = (((hash21(vec2((seed + (fi * 7.31)), (fi * 1.93))) - 0.5) * 30.0) * (fi / 10.0));
        vec2 cur = vec2((base_x + wob), (fi * seg_h));
        vec2 ab = (cur - prev);
        vec2 ap = (p - prev);
        float h = clamp((dot(ap, ab) / max(dot(ab, ab), 0.0001)), 0.0, 1.0);
        float d = length((ap - (ab * h)));
        core = max(core, (1.0 - smoothstep(0.45, 1.15, d)));
        halo = max(halo, ((1.0 - smoothstep(1.1, 5.5, d)) * 0.30));
        prev = cur;
    }
    // One short fork off the fourth node.
    vec2 fork_a = vec2((base_x + ((hash21(vec2((seed + 9.3), 2.1)) - 0.5) * 18.0)), (4.0 * seg_h));
    vec2 fork_b = (fork_a + vec2(((hash21(vec2((seed + 3.4), 6.6)) - 0.5) * 42.0), ((-seg_h) * 2.2)));
    vec2 fab = (fork_b - fork_a);
    vec2 fap = (p - fork_a);
    float fh = clamp((dot(fap, fab) / max(dot(fab, fab), 0.0001)), 0.0, 1.0);
    float fd = length((fap - (fab * fh)));
    core = max(core, ((1.0 - smoothstep(0.4, 1.05, fd)) * 0.75));
    halo = max(halo, ((1.0 - smoothstep(1.0, 4.5, fd)) * 0.22));
    vec3 inner = srgb(215.0, 222.0, 255.0);
    vec3 white = srgb(255.0, 255.0, 255.0);
    vec3 rim = srgb(147.0, 165.0, 242.0);
    return ((((white * core) * 0.78) + ((inner * core) * 0.22)) + (rim * halo));
}

// ---------------------------------------------------------------------------
// Precipitation pass (pass 1)
// ---------------------------------------------------------------------------
vec4 precip_layer(vec2 wpos, vec2 wind, float t, vec2 view, vec2 uv, float bayer, float day, float tw, float night) {

    float rain = clamp(u_precip.x, 0.0, 1.0);
    float snow = clamp(u_precip.y, 0.0, 1.0);
    float storm = clamp(u_precip.z, 0.0, 1.0);
    float dust = clamp(u_air.x, 0.0, 1.0);
    float leaves = clamp(u_air.y, 0.0, 1.0);
    float gust = clamp(u_surface.x, 0.0, 1.2);
    vec3 premul = vec3(0.0);
    float alpha = 0.0;
    float edge = (((smoothstep(0.0, 0.04, uv.x) * smoothstep(1.0, 0.96, uv.x)) * smoothstep(0.0, 0.04, uv.y)) * smoothstep(1.0, 0.96, uv.y));

    // ---- Warm dust veil + wind-combed sand streaks ----
    if ((dust > 0.01)) {
        vec2 dp = ((wpos - (vec2((wind.x * 1.8), (wind.y * 1.1)) * t)) * vec2((1.0 / 132.0), (1.0 / 84.0)));
        float dn = fbm2(((dp + vec2(1.7, 9.2)) + vec2((t * 0.012), ((-t) * 0.008))));
        float veil = clamp((dust * (0.10 + (0.11 * smoothstep(0.32, 0.78, dn)))), 0.0, 0.20);
        float va = (dither_q(veil, 0.035, bayer) * (0.65 + (0.35 * edge)));
        vec3 dust_col = mood_col(srgb(217.0, 179.0, 124.0), srgb(205.0, 152.0, 116.0), srgb(120.0, 108.0, 132.0), day, tw, night);

        premul += (dust_col * va);
        alpha = (1.0 - ((1.0 - alpha) * (1.0 - va)));

        vec2 svel = (vec2(((wind.x * 14.0) + 34.0), ((wind.y * 9.0) + 6.0)) * (0.85 + (0.35 * gust)));
        float sdens = clamp((dust * 0.32), 0.0, 0.45);
        vec2 d1 = dust_lane(wpos, t, svel, vec2(38.0, 15.0), 4.5, sdens, 21.3);
        vec2 d2 = dust_lane(wpos, t, (svel * 0.70), vec2(54.0, 21.0), 5.5, (sdens * 0.75), 47.1);
        vec3 sand_col = mood_col(srgb(250.0, 226.0, 170.0), srgb(240.0, 200.0, 150.0), srgb(150.0, 128.0, 140.0), day, tw, night);
        float da = clamp((((d1.x * 0.26) + (d2.x * 0.16)) * dust), 0.0, 0.36);
        premul += (sand_col * da);
        alpha = (1.0 - ((1.0 - alpha) * (1.0 - da)));
    }

    // ---- Engraved rain: far / mid / near layers ----
    if ((rain > 0.01)) {
        vec3 far_col = mood_col(srgb(180.0, 200.0, 218.0), srgb(178.0, 184.0, 216.0), srgb(113.0, 133.0, 184.0), day, tw, night);
        vec3 mid_col = mood_col(srgb(205.0, 222.0, 238.0), srgb(224.0, 203.0, 200.0), srgb(140.0, 162.0, 218.0), day, tw, night);
        vec3 near_col = mood_col(srgb(230.0, 241.0, 250.0), srgb(255.0, 225.0, 200.0), srgb(169.0, 191.0, 236.0), day, tw, night);
        // Occupancy depends only on intensity so gust pulses brighten the rain instead of
        // switching whole cells on/off (which read as blinking drops).
        float gust_gain = (0.82 + (0.30 * gust));
        float density = clamp((rain * 1.15), 0.0, 1.0);
        vec2 v_far = vec2((wind.x * 5.0), (200.0 + (35.0 * rain)));
        vec2 v_mid = vec2((wind.x * 9.0), (315.0 + (45.0 * rain)));
        vec2 v_near = vec2((wind.x * 14.0), (430.0 + (70.0 * rain)));
        vec2 l_far = rain_lane(wpos, t, v_far, vec2(22.0, 24.0), 4.6, clamp((0.30 * density), 0.0, 1.0), 2.3);
        vec2 l_mid = rain_lane(wpos, t, v_mid, vec2(32.0, 44.0), 8.5, clamp((0.50 * density), 0.0, 1.0), 17.1);
        float near_on = clamp(((rain - 0.24) * 1.8), 0.0, 1.0);
        vec2 l_near = rain_lane(wpos, t, v_near, vec2(56.0, 80.0), 12.5, clamp((0.55 * near_on), 0.0, 1.0), 31.7);
        float raw_weights = (((l_far.x * 0.30) + (l_mid.x * 0.46)) + (l_near.x * 0.68));
        float ra = clamp((raw_weights * gust_gain), 0.0, 0.84);
        vec3 rcol = ((((far_col * (l_far.x * 0.30)) + (mid_col * (l_mid.x * 0.46))) + (near_col * (l_near.x * 0.68))) / max(raw_weights, 0.0001));

        premul += (rcol * ra);
        alpha = (1.0 - ((1.0 - alpha) * (1.0 - ra)));
    }

    // ---- Snow: three drifting, swaying layers ----
    if ((snow > 0.01)) {
        vec3 far_col_2 = mood_col(srgb(201.0, 221.0, 245.0), srgb(214.0, 208.0, 236.0), srgb(150.0, 170.0, 224.0), day, tw, night);
        vec3 mid_col_2 = mood_col(srgb(232.0, 244.0, 255.0), srgb(240.0, 226.0, 238.0), srgb(188.0, 204.0, 244.0), day, tw, night);
        vec3 near_col_2 = mood_col(srgb(255.0, 255.0, 255.0), srgb(255.0, 239.0, 224.0), srgb(220.0, 230.0, 252.0), day, tw, night);
        float density_2 = clamp((snow * 1.05), 0.0, 1.15);
        vec2 v_far_2 = vec2((wind.x * 2.6), 34.0);
        vec2 v_mid_2 = vec2((wind.x * 4.1), 60.0);
        vec2 v_near_2 = vec2((wind.x * 5.6), 86.0);
        vec2 f_far = snow_lane(wpos, t, v_far_2, vec2(18.0, 18.0), clamp((0.35 * density_2), 0.0, 1.0), 5.3, 1.6, 1.8, 0.86);
        vec2 f_mid = snow_lane(wpos, t, v_mid_2, vec2(26.0, 26.0), clamp((0.35 * density_2), 0.0, 1.0), 23.9, 3.0, 1.5, 1.02);
        vec2 f_near = snow_lane(wpos, t, v_near_2, vec2(44.0, 48.0), clamp((0.25 * density_2), 0.0, 1.0), 41.7, 5.2, 1.2, 1.48);
        float sa = clamp((((f_far.x * 0.44) + (f_mid.x * 0.66)) + (f_near.x * 0.90)), 0.0, 0.95);
        vec3 scol = ((((far_col_2 * (f_far.x * 0.44)) + (mid_col_2 * (f_mid.x * 0.66))) + (near_col_2 * (f_near.x * 0.90))) / max((((f_far.x * 0.44) + (f_mid.x * 0.66)) + (f_near.x * 0.90)), 0.0001));

        premul += (scol * sa);
        alpha = (1.0 - ((1.0 - alpha) * (1.0 - sa)));
    }

    // ---- Wind-blown leaves / petals (world-anchored cells, same wind as foliage) ----
    if ((leaves > 0.04)) {
        vec2 cell = vec2(48.0, 38.0);
        vec2 vel = vec2(((wind.x * 3.6) + 14.0), (22.0 + (wind.y * 1.4)));
        vec2 p = (wpos - (vel * t));
        vec2 c = floor((p / cell));
        vec2 f = fract((p / cell));
        float h = hash21((c + vec2(3.7, 17.9)));
        float d = clamp((leaves * 0.34), 0.0, 0.38);
        if ((h < d)) {
            float ph = (hash21((c + vec2(11.2, 5.4))) * 6.2831853);
            float dx = ((0.24 + (0.52 * hash21((c + vec2(2.1, 8.3))))) + ((3.6 / cell.x) * sin(((t * 1.9) + ph))));

            float dy = ((0.22 + (0.56 * hash21((c + vec2(7.4, 1.6))))) + ((2.0 / cell.y) * cos(((t * 2.7) + (ph * 1.7)))));

            vec2 rel = ((f - vec2(dx, dy)) * cell);
            float tumble = (0.35 + (0.65 * abs(sin(((t * 7.5) + ph)))));
            bool inside = ((abs(rel.x) < (1.55 * tumble)) && (abs(rel.y) < 1.45));
            if (inside) {
                vec3 col = (((h > (d * 0.55))) ? (srgb(u_leaf_b.x, u_leaf_b.y, u_leaf_b.z)) : (srgb(u_leaf_a.x, u_leaf_a.y, u_leaf_a.z)));
                vec3 lc = mix(col, mood_col(col, (col * vec3(0.90, 0.82, 0.96)), (col * vec3(0.56, 0.63, 0.86)), day, tw, night), 0.55);
                float la = 0.82;
                premul += (lc * la);
                alpha = (1.0 - ((1.0 - alpha) * (1.0 - la)));
            }
        }
    }

    // ---- Lightning bolt (the full-screen flash is the multiply exposure quad) ----
    float bolt = clamp(u_lightning.z, 0.0, 1.0);
    vec3 add = vec3(0.0);
    if ((bolt > 0.001)) {
        add += (bolt_glow(uv, view, clamp(u_lightning.x, 0.05, 0.95), (u_lightning.y * 97.0)) * bolt);
    }
    return vec4((premul + add), alpha);
}

vec4 render_pixel(vec2 uv_in) {
    // World-anchored pixel grid (same phase as atmosphere.wesl / cloud_shadow.wesl).
    vec2 world_px = vec2(v_world_position.x, (-v_world_position.y));
    vec2 wpos = (floor(world_px) + vec2(0.5));
    ivec2 wpx = ivec2(int(floor(world_px.x)), int(floor(world_px.y)));
    float bayer = bayer4(wpx);
    float t = u_time_view.x;
    vec2 view = u_time_view.yz;
    float day = clamp(u_mood_pass.x, 0.0, 1.0);
    float tw = clamp(u_mood_pass.y, 0.0, 1.0);
    float night = clamp(u_mood_pass.z, 0.0, 1.0);
    // Precipitation lanes live in zoom-scaled view coordinates: p = world_px * zoom, so
    // the visible p-space stays ~480x270 virtual pixels at every zoom stop (constant
    // on-screen density and 1 virtual-pixel streaks) while lanes stay pinned to the world.
    float zoom = max(u_time_view.w, 0.1);
    // Use the unfloored world position for p-space: flooring to world pixels before the
    // zoom multiply would sample at 2 px / 3 px steps at 1.5x / 2x zoom (streak aliasing).
    vec2 ppos = (world_px * zoom);
    vec2 wind_p = (u_air.zw * zoom);
    if ((u_mood_pass.w < 0.5)) {
        // Fog banks use the same virtual-pixel scale, so one bank stays one bank at every zoom.
        return fog_layer(ppos, t, wind_p, clamp(u_precip.w, 0.0, 1.0), bayer, uv_in);
    }
    vec2 pview = (view * zoom);
    return precip_layer(ppos, wind_p, t, pview, uv_in, bayer, day, tw, night);
}

void vertex() {
    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;
    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);
    v_world_position = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
