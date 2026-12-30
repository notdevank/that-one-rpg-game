// ============================================================================
// world_weather_ground.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/weather_ground.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader weather_ground
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded, blend_premul_alpha;

// VertexOutput.world_position (Bevy mesh2d world px, Y up).
// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).
varying vec4 v_world_position;

// ---- Uniforms: struct WeatherGroundUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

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

// (elapsed_secs, view_w_world_px, view_h_world_px, zoom)
uniform vec4 u_time_view = vec4(0.0, 0.0, 0.0, 0.0);

// (wetness, snow_cover, dust, rain)
uniform vec4 u_weather = vec4(0.0, 0.0, 0.0, 0.0);

// (day_factor, twilight_factor, night_factor, unused)
uniform vec4 u_mood = vec4(0.0, 0.0, 0.0, 0.0);

// (wind_x, wind_y, storm, unused)
uniform vec4 u_wind = vec4(0.0, 0.0, 0.0, 0.0);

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

float dither_q(float x, float q, float b) {
    float s = (max(x, 0.0) / max(q, 0.0001));
    float lo = floor(s);
    return clamp(((lo + step(b, (s - lo))) * q), 0.0, 1.0);
}

// Unbiased ordered-dither quantiser into `bands` halftone steps (matches atmosphere.wesl).
float quantize_dither(float x, float bands, float b) {
    float s = (clamp(x, 0.0, 1.0) * bands);
    float lo = floor(s);
    return clamp(((lo + step(b, (s - lo))) / bands), 0.0, 1.0);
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

vec4 render_pixel(vec2 uv_in) {
    vec2 world_px = vec2(v_world_position.x, (-v_world_position.y));
    vec2 wpos = (floor(world_px) + vec2(0.5));
    ivec2 wpx = ivec2(int(floor(world_px.x)), int(floor(world_px.y)));
    float bayer = bayer4(wpx);
    float t = u_time_view.x;
    float wet = clamp(u_weather.x, 0.0, 1.0);
    float snow = clamp(u_weather.y, 0.0, 1.0);
    float dust = clamp(u_weather.z, 0.0, 1.0);
    float rain = clamp(u_weather.w, 0.0, 1.0);
    float tw = clamp(u_mood.y, 0.0, 1.0);
    if (((((wet + snow) + dust) + rain) < 0.015)) {
        return vec4(0.0);
    }

    vec3 premul = vec3(0.0);
    float trans = 1.0;

    // ---- Wet ground: blue-biased cool tint in 5 halftone coverage steps ----
    if ((wet > 0.01)) {
        float wet_cov = quantize_dither(wet, 5.0, bayer);
        vec3 wet_col = mix(srgb(143.0, 169.0, 204.0), srgb(141.0, 138.0, 184.0), (tw * 0.85));
        float wet_a = (wet_cov * 0.20);
        premul += ((trans * wet_col) * wet_a);
        trans *= (1.0 - wet_a);

        // Puddles: irregular sky-holes that grow once the ground is properly soaked.
        float puddle_t = smoothstep(0.56, 0.84, wet);
        if ((puddle_t > 0.01)) {
            float pn = ((vnoise(((wpos * vec2(0.034, 0.047)) + vec2(3.7, 9.1))) * 0.64) + (vnoise(((wpos * vec2(0.090, 0.118)) + vec2(17.3, 1.2))) * 0.36));

            // Patches, not a flood: at full wetness only ~1/3 of the ground is a sky-hole.
            float threshold = (0.68 - (0.14 * puddle_t));
            bool inside = ((pn + ((bayer - 0.5) * 0.055)) > threshold);
            if (inside) {
                vec3 body = mix(srgb(157.0, 184.0, 210.0), srgb(129.0, 140.0, 184.0), (tw * 0.7));
                float body_a = (0.25 * smoothstep(0.0, 0.40, puddle_t));
                premul += ((trans * body) * body_a);
                trans *= (1.0 - body_a);
                // Sparse 1 px sky glint, world-anchored to small cells.
                vec2 gc = floor((wpos / vec2(9.0, 6.0)));
                float gh = hash21((gc + vec2(4.2, 7.4)));
                vec2 gf = fract((wpos / vec2(9.0, 6.0)));
                if ((((gh > 0.80) && (abs((gf.x - 0.30)) < 0.11)) && (abs((gf.y - 0.34)) < 0.12))) {
                    vec3 glint_col = mix(srgb(227.0, 242.0, 251.0), srgb(243.0, 214.0, 184.0), (tw * 0.7));
                    float ga = 0.34;
                    premul += ((trans * glint_col) * ga);
                    trans *= (1.0 - ga);
                }
                // Dashed 8 fps ripple ring inside larger pools (readable rain-on-puddle life).
                float rt = (floor((t * 8.0)) / 8.0);
                vec2 rc = floor((wpos / vec2(13.0, 9.0)));
                float rh = hash21((rc + vec2(8.6, 3.1)));
                if (((rh > 0.55) && (rain > 0.08))) {
                    vec2 rf = (fract((wpos / vec2(13.0, 9.0))) - vec2(0.5, 0.5));
                    float rad = (2.2 + (2.6 * fract(((rt * 1.3) + (rh * 3.0)))));
                    float d = length(((rf * vec2(13.0, 9.0)) / vec2(1.0, 0.65)));
                    if ((abs((d - rad)) < 0.58)) {
                        vec3 ring_col = mix(srgb(207.0, 228.0, 241.0), srgb(134.0, 165.0, 194.0), 0.35);
                        float ra = (0.32 * clamp((rain * 1.2), 0.0, 1.0));
                        premul += ((trans * ring_col) * ra);
                        trans *= (1.0 - ra);
                    }
                }
            }
        }
    }

    // ---- Blowing dust film on the ground ----
    if ((dust > 0.02)) {
        float da = dither_q((dust * 0.085), 0.028, bayer);
        vec3 dust_col = mix(srgb(217.0, 179.0, 124.0), srgb(205.0, 152.0, 116.0), (tw * 0.8));
        premul += ((trans * dust_col) * da);
        trans *= (1.0 - da);
    }

    // ---- Snow cover: 5-step Bayer-halftoned pale dusting ----
    if ((snow > 0.01)) {
        float sc = quantize_dither(smoothstep(0.04, 0.86, snow), 5.0, bayer);
        float sn = ((vnoise(((wpos * 0.045) + vec2(8.1, 3.3))) * 0.60) + (vnoise(((wpos * 0.130) + vec2(1.9, 7.7))) * 0.40));

        vec3 snow_col = mix(srgb(214.0, 227.0, 240.0), srgb(239.0, 245.0, 250.0), smoothstep(0.35, 0.70, sn));
        vec3 snow_col_t = mix(snow_col, srgb(232.0, 212.0, 216.0), (tw * 0.35));
        // Never a flat white sheet: cap the blend so the biome palette still breathes through.
        float snow_a = ((sc * 0.82) * (0.74 + (0.26 * smoothstep(0.25, 0.75, sn))));
        premul += ((trans * snow_col_t) * snow_a);
        trans *= (1.0 - snow_a);
    }

    // ---- Rain splash ticks / broken 1 px rings on land (world cells) ----
    if (((rain > 0.12) && (trans > 0.03))) {
        vec2 cell = vec2(24.0, 18.0);
        vec2 c = floor((wpos / cell));
        vec2 f = fract((wpos / cell));
        float h = hash21((c + vec2(5.3, 12.7)));
        float h2 = hash21((c + vec2(9.1, 2.6)));
        float h3 = hash21((c + vec2(3.3, 8.8)));
        float amount = clamp(((rain - 0.06) * 0.55), 0.0, 0.50);
        if ((h < amount)) {
            vec2 anchor = vec2((0.25 + (0.50 * h2)), (0.28 + (0.44 * h3)));
            float phase = fract(((t * 1.35) + (h2 * 3.0)));
            vec2 rel = ((f - anchor) * cell);
            if ((phase < 0.36)) {
                // 1-2 px impact tick.
                if ((length((rel - vec2(0.0, (phase * 2.4)))) < 0.85)) {
                    vec3 sc_2 = srgb(207.0, 228.0, 241.0);
                    float sa = (0.66 * amount);
                    premul += ((trans * sc_2) * sa);
                    trans *= (1.0 - sa);
                }
            } else {
                // Expanding broken ellipse ring, quantised through Bayer.
                float rad_2 = mix(1.1, 4.4, ((phase - 0.36) / 0.64));
                float d_2 = length((rel / vec2(1.0, 0.62)));
                if (((abs((d_2 - rad_2)) < 0.58) && (bayer < 0.82))) {
                    vec3 sc_3 = mix(srgb(207.0, 228.0, 241.0), srgb(134.0, 165.0, 194.0), (((phase - 0.36) / 0.64) * 0.7));
                    float sa_2 = ((0.44 * amount) * (1.0 - (((phase - 0.36) / 0.64) * 0.45)));
                    premul += ((trans * sc_3) * sa_2);
                    trans *= (1.0 - sa_2);
                }
            }
        }
    }

    float total_a = (1.0 - trans);
    if ((total_a < 0.002)) {
        return vec4(0.0);
    }
    return vec4(premul, total_a);
}

void vertex() {
    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;
    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);
    v_world_position = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
