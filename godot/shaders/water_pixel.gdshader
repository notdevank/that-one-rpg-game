// ============================================================================
// water_pixel.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/water_pixel.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader water
// Uniform map / notes: godot/docs/research/02b-shader-port-notes.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// ---- Uniforms: struct WaterUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// (elapsed, perspective_y_scale, wave_slope_light_strength, caustics_strength)
uniform vec4 u_time_and_params = vec4(0.0, 0.64, 1.95, 1.0);

// (shore_foam_depth, crest_foam_threshold, sparkle_threshold, bayer_dither_enabled)
uniform vec4 u_visual_params = vec4(0.042, 0.44, 0.36, 1.0);

// (ambient_swell_amp, ambient_enabled, view_width, view_height)
uniform vec4 u_ambient_and_grid = vec4(0.085, 1.0, 480.0, 270.0);

// (cenote_cx, cenote_cy, cenote_rx, cenote_ry)
uniform vec4 u_cenote_bounds = vec4(392.0, 142.0, 34.0, 17.0);

// (waterfall_x, waterfall_top_y, waterfall_bot_y, waterfall_half_w)
uniform vec4 u_waterfall = vec4(314.0, 18.0, 57.0, 16.0);

// (char_x, char_y, char_in_water, char_facing) — fixed scenes: facing 0..3;
// world unified branch: Dir8 index 0..7 (0=Down, 1=DownLeft, ..., 7=DownRight).
uniform vec4 u_char_info = vec4(0.0, 0.0, 0.0, 0.0);

// (bob_px, walk_phase, jump_height, char_wade_depth) — fixed scenes keep bob_px;
// world unified branch uses (moving 0/1, stride_phase radians, jump_height, wade_depth).
uniform vec4 u_char_anim = vec4(0.0, 0.0, 0.0, 0.0);

// (sun_dir_x, sun_dir_y, sun_dir_z, unused)
uniform vec4 u_sun_info = vec4(0.0, 1.0, 0.0, 1.0);

// (scene_mode: 0=Cenote 1=River 2=Beach 3=Pond 4=Swamp 5=Ocean, flow_uv_speed, flow_phase_freq, unused)
uniform vec4 u_flow_params = vec4(2.0, 32.0, 0.85, 672.0);

// (sky_reflection_enabled, reflection_strength, wave_normal_tilt, perspective_strength)
uniform vec4 u_sky_params = vec4(1.0, 0.78, 0.44, 1.0);

// (cos_sky_yaw, sin_sky_yaw, unused, unused) — co-rotates sky reflections with the sun sweep.
uniform vec4 u_sky_rot = vec4(1.0, 0.0, 0.0, 0.0);

// (day_factor, twilight_factor, night_factor, cloud_coverage)
uniform vec4 u_sky_mood = vec4(1.0, 0.0, 0.0, 0.53);

// (wind_x, wind_z, cloud_time_secs, moon_visibility)
uniform vec4 u_sky_wind = vec4(7.0, 2.5, 0.0, 0.0);

// (world_origin_x, world_origin_y, unused, unused) — view top-left in world screen px.
// World-anchored surface patterns (caustics, streaks, wavelets, flora, sparkles) add this
// so they stay fixed in the world while the camera scrolls. Zero in the fixed scenes.
uniform vec4 u_world_origin = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: scene_tex
uniform sampler2D scene_tex : source_color, filter_nearest, repeat_disable;

// binding 3: meta_tex
uniform sampler2D meta_tex : filter_nearest, repeat_disable;

// binding 5: sim_tex
uniform sampler2D sim_tex : filter_nearest, repeat_disable;

// binding 7: flow_tex
uniform sampler2D flow_tex : filter_nearest, repeat_disable;

// binding 9: sky_tex
uniform sampler2D sky_tex : filter_linear, repeat_enable;

// binding 11: cloud_tex -- unused legacy cloud atlas in fixed scenes; planar silhouette-reflection target in the world build
uniform sampler2D cloud_tex : source_color, filter_nearest, repeat_disable;

// ---- Constants ----
// ---- Mirrored from `sky_pass.wesl` (keep in sync): procedural sky + 2-layer FBM clouds ----
const float SKY_TAU = 6.2831853;
const float SKY_PI = 3.14159265;
const float CLOUD_ALTITUDE = 64.0;
const float CLOUD_SCALE = 0.0072;
// 1 / ~139 world units
const float CIRRUS_ALTITUDE = 128.0;
const float CIRRUS_SCALE = 0.0046;

// Equirect sky lookup (must match `equirect_dir` / `sky_uv` in sky_pass.wesl & world_shader.wesl):
//   u = atan2(dir.x, -dir.z) / TAU + 0.5  (north centred at u = 0.5)
//   v = acos(dir.y) / PI                  (zenith at v = 0)
vec3 sample_sky(vec3 dir) {
    vec3 d = normalize(dir);
    float u = ((atan(d.x, (-d.z)) / 6.2831853) + 0.5);
    float v = (acos(clamp(d.y, (-1.0), 1.0)) / 3.14159265);
    return texture(sky_tex, vec2(u, v)).rgb;
}

float sky_hash21(vec2 p) {
    vec3 p3 = fract((vec3(p.x, p.y, p.x) * 0.1031));
    p3 = (p3 + dot(p3, (p3.yzx + vec3(33.33))));
    return fract(((p3.x + p3.y) * p3.z));
}

float sky_vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 w = ((f * f) * (3.0 - (2.0 * f)));
    float a = sky_hash21(i);
    float b = sky_hash21((i + vec2(1.0, 0.0)));
    float c = sky_hash21((i + vec2(0.0, 1.0)));
    float d = sky_hash21((i + vec2(1.0, 1.0)));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

float sky_fbm(vec2 p_in) {
    vec2 p = p_in;
    float val = 0.0;
    float amp = 0.5;
    mat2 rot = mat2(vec2(0.80, (-0.60)), vec2(0.60, 0.80));
    for (int i = 0; (i < 4); i = (i + 1)) {
        val += (amp * sky_vnoise(p));
        p = (((rot * p) * 2.03) + vec2(17.1, 31.7));
        amp *= 0.5;
    }
    return val;
}

float sky_hg(float cos_theta, float g) {
    float g2 = (g * g);
    float denom = max(((1.0 + g2) - ((2.0 * g) * cos_theta)), 0.001);
    return ((1.0 - g2) / ((4.0 * SKY_PI) * pow(denom, 1.5)));
}

float sky_cumulus_density(float wx, float wz, float t, float coverage, vec2 wind) {
    vec2 adv = (vec2(wx, wz) - (wind * t));
    vec2 p = (adv * CLOUD_SCALE);
    vec2 roil = vec2((t * 0.010), ((-t) * 0.007));
    vec2 warp = (vec2(sky_vnoise((((p * 1.15) + roil) + vec2(3.2, 7.4))), sky_vnoise((((p * 1.15) - roil) + vec2(9.1, 1.9)))) - vec2(0.5));

    float n = sky_fbm(((p + (warp * 0.58)) + (roil * 0.4)));
    float cov = clamp(coverage, 0.0, 1.0);
    float thresh = mix(0.76, 0.28, cov);
    return smoothstep((thresh - 0.06), (thresh + 0.18), n);
}

float sky_cirrus_density(float wx, float wz, float t, float coverage, vec2 wind) {
    vec2 adv = (vec2(wx, wz) - (wind * (t * 1.35)));
    vec2 p = (adv * CIRRUS_SCALE);
    vec2 stretch = vec2(((p.x * 0.52) + (p.y * 0.22)), ((p.y * 1.65) - (p.x * 0.18)));
    float w = (sky_vnoise(((stretch * 0.9) + vec2((t * 0.004), 2.3))) - 0.5);
    float n = sky_fbm((stretch + vec2((w * 0.65), ((-w) * 0.35))));
    float thresh = mix(0.74, 0.46, clamp(coverage, 0.0, 1.0));
    return smoothstep(thresh, (thresh + 0.22), n);
}

float srgb_to_linear_ch(float c) {
    if ((c <= 0.04045)) {
        return (c / 12.92);
    }
    return pow(((c + 0.055) / 1.055), 2.4);
}

vec3 srgb_rgb(float r, float g, float b) {
    return vec3(srgb_to_linear_ch((r / 255.0)), srgb_to_linear_ch((g / 255.0)), srgb_to_linear_ch((b / 255.0)));
}
vec3 sky_direction(vec3 dir_in, float t, vec3 sun_in, float sun_vis, vec3 moon_in, float moon_vis, float day, float tw, float night, float coverage, vec2 wind) {
    vec3 dir = normalize(dir_in);
    vec3 sun = normalize(sun_in);
    vec3 moon = normalize(moon_in);
    float y = dir.y;

    vec3 d_h = srgb_rgb(206.0, 232.0, 250.0);
    vec3 d_m = srgb_rgb(104.0, 170.0, 238.0);
    vec3 d_z = srgb_rgb(38.0, 92.0, 192.0);

    vec3 t_h_sun = srgb_rgb(255.0, 152.0, 82.0);
    vec3 t_h_opp = srgb_rgb(152.0, 114.0, 156.0);
    vec3 t_m = srgb_rgb(122.0, 86.0, 138.0);
    vec3 t_z = srgb_rgb(32.0, 44.0, 102.0);

    vec3 n_h = srgb_rgb(24.0, 38.0, 74.0);
    vec3 n_m = srgb_rgb(12.0, 20.0, 48.0);
    vec3 n_z = srgb_rgb(5.0, 9.0, 24.0);

    vec2 sun_az = normalize((vec2(sun.x, sun.z) + vec2(0.0001, 0.0)));
    vec2 dir_az = normalize((vec2(dir.x, dir.z) + vec2(0.0001, 0.0)));
    float az_align = clamp(((dot(dir_az, sun_az) * 0.5) + 0.5), 0.0, 1.0);
    vec3 t_h = mix(t_h_opp, t_h_sun, pow(max(az_align, 0.0001), 1.6));

    vec3 horizon_col = (((d_h * day) + (t_h * tw)) + (n_h * night));

    if ((y < 0.0)) {
        float g_fade = smoothstep(0.0, (-0.35), y);
        vec3 g_near = mix((horizon_col * 0.52), (((srgb_rgb(34.0, 62.0, 56.0) * day) + (srgb_rgb(44.0, 36.0, 54.0) * tw)) + (srgb_rgb(10.0, 16.0, 28.0) * night)), 0.58);

        vec3 g_deep = (((srgb_rgb(18.0, 36.0, 36.0) * day) + (srgb_rgb(22.0, 20.0, 36.0) * tw)) + (srgb_rgb(5.0, 9.0, 16.0) * night));

        return mix(g_near, g_deep, g_fade);
    }

    float eh = pow(max(clamp(y, 0.0, 1.0), 0.0001), 0.52);
    vec3 c_day = mix(d_h, d_m, smoothstep(0.0, 0.44, eh));
    c_day = mix(c_day, d_z, smoothstep(0.32, 0.96, eh));
    float hor_haze = exp(((-y) * 7.5));
    c_day = mix(c_day, srgb_rgb(242.0, 236.0, 224.0), (hor_haze * (0.14 + (0.16 * az_align))));

    vec3 c_tw = mix(t_h, t_m, smoothstep(0.0, 0.36, eh));
    c_tw = mix(c_tw, t_z, smoothstep(0.28, 0.92, eh));
    c_tw += (srgb_rgb(255.0, 128.0, 52.0) * ((exp(((-y) * 5.8)) * pow(max(az_align, 0.0001), 2.8)) * 0.34));

    vec3 c_nt = mix(n_h, n_m, smoothstep(0.0, 0.42, eh));
    c_nt = mix(c_nt, n_z, smoothstep(0.34, 0.96, eh));

    vec3 col = (((c_day * day) + (c_tw * tw)) + (c_nt * night));

    float sun_cos = clamp(dot(dir, sun), (-1.0), 1.0);
    float moon_cos = clamp(dot(dir, moon), (-1.0), 1.0);
    if ((sun_vis > 0.01)) {
        float mie_broad = (sky_hg(sun_cos, 0.62) * 0.22);
        float mie_tight = (sky_hg(sun_cos, 0.88) * 0.035);
        vec3 s_col = mix(srgb_rgb(255.0, 182.0, 102.0), srgb_rgb(255.0, 244.0, 214.0), day);
        col += (((s_col * (mie_broad + mie_tight)) * sun_vis) * ((0.45 + (0.55 * tw)) + (0.12 * day)));
    }
    if ((moon_vis > 0.01)) {
        float m_glow = ((sky_hg(moon_cos, 0.72) * 0.18) + (sky_hg(moon_cos, 0.91) * 0.025));
        col += (((srgb_rgb(138.0, 168.0, 228.0) * m_glow) * moon_vis) * (0.42 + (0.58 * night)));
    }

    // Keep in lockstep with sky_pass.wesl: overcast decks hide the stars; clear nights and
    // the fixed scenes' default coverage stay bright.
    float star_vis = (clamp(((night * 1.15) + (tw * 0.22)), 0.0, 1.0) * (1.0 - (0.92 * smoothstep(0.35, 0.95, clamp(coverage, 0.0, 1.0)))));

    if ((star_vis > 0.01)) {
        vec3 mw_axis = normalize(vec3(0.42, 0.62, (-0.66)));
        float mw_plane = abs(dot(dir, mw_axis));
        float mw_band = (exp(((-(mw_plane * mw_plane)) * 18.0)) * smoothstep(0.05, 0.32, y));
        float mw_n = sky_fbm(vec2((atan(dir.x, (-dir.z)) * 2.2), (y * 4.2)));
        float mw = (mw_band * smoothstep(0.32, 0.78, mw_n));
        col += (mix(srgb_rgb(56.0, 74.0, 128.0), srgb_rgb(112.0, 102.0, 152.0), mw_n) * ((mw * night) * 0.18));

        float azn = atan(dir.x, (-dir.z));
        float eln = asin(clamp(dir.y, (-1.0), 1.0));
        vec2 g1 = (vec2(azn, eln) * 30.0);
        vec2 c1 = floor(g1);
        vec2 f1 = (fract(g1) - vec2(0.5));
        float h1 = sky_hash21((c1 + vec2(0.37, 0.11)));
        if ((h1 > 0.94)) {
            vec2 off = ((vec2(sky_hash21((c1 + vec2(7.1, 3.3))), sky_hash21((c1 + vec2(13.7, 5.9)))) - vec2(0.5)) * 0.58);

            float dist = length((f1 - off));
            float core = smoothstep(0.42, 0.14, dist);
            float temp = sky_hash21((c1 + vec2(5.4, 9.8)));
            vec3 s_tint = mix(srgb_rgb(176.0, 208.0, 255.0), mix(srgb_rgb(255.0, 250.0, 242.0), srgb_rgb(255.0, 214.0, 168.0), smoothstep(0.55, 1.0, temp)), smoothstep(0.0, 0.65, temp));

            float twinkle = (0.72 + (0.28 * sin(((t * (1.1 + (temp * 2.4))) + (h1 * 90.0)))));
            float bright = ((0.55 + (0.95 * fract((h1 * 37.3)))) * twinkle);
            col += (s_tint * (((core * bright) * star_vis) * smoothstep(0.03, 0.18, y)));
        }
        vec2 g2 = (vec2(azn, eln) * 68.0);
        vec2 c2 = floor(g2);
        vec2 f2 = (fract(g2) - vec2(0.5));
        float h2 = sky_hash21((c2 + vec2(19.2, 4.7)));
        if ((h2 > 0.955)) {
            float d2 = length(f2);
            float dot2 = smoothstep(0.16, 0.04, d2);
            col += (srgb_rgb(214.0, 226.0, 255.0) * (((dot2 * 0.36) * star_vis) * smoothstep(0.05, 0.25, y)));
        }
    }

    if ((sun_vis > 0.01)) {
        float s_ang = acos(sun_cos);
        float disc = smoothstep(0.024, 0.017, s_ang);
        float limb = smoothstep(0.024, 0.0, s_ang);
        vec3 sun_col = mix(srgb_rgb(255.0, 212.0, 138.0), srgb_rgb(255.0, 250.0, 228.0), pow(max(limb, 0.0001), 0.6));
        vec3 sun_core = ((sun_col * mix(1.15, 1.45, day)) * sun_vis);
        col = mix(col, sun_core, disc);
    }

    if ((moon_vis > 0.01)) {
        float m_ang = acos(moon_cos);
        float m_disc = smoothstep(0.028, 0.021, m_ang);
        if ((m_disc > 0.001)) {
            vec3 up_axis = (((abs(moon.y) > 0.99)) ? (vec3(1.0, 0.0, 0.0)) : (vec3(0.0, 1.0, 0.0)));

            vec3 mU = normalize(cross(up_axis, moon));
            vec3 mV = cross(moon, mU);
            vec3 rel = (dir - (moon * dot(dir, moon)));
            vec2 mq = (vec2(dot(rel, mU), dot(rel, mV)) / 0.026);
            float maria = smoothstep(0.42, 0.68, sky_fbm(((mq * 2.1) + vec2(4.1, 1.7))));
            vec3 mc = mix(srgb_rgb(232.0, 238.0, 255.0), srgb_rgb(162.0, 174.0, 206.0), (maria * 0.62));
            float m_limb = (0.80 + (0.20 * sqrt(max((1.0 - clamp(dot(mq, mq), 0.0, 1.0)), 0.0))));
            col = mix(col, (((mc * m_limb) * 1.18) * moon_vis), m_disc);
        }
    }

    if ((y > 0.03)) {
        float cir_fade = smoothstep(0.03, 0.22, y);
        vec2 cp_hi = (dir.xz * (CIRRUS_ALTITUDE / max(y, 0.05)));
        float cd = ((sky_cirrus_density(cp_hi.x, cp_hi.y, t, coverage, wind) * cir_fade) * 0.34);
        if ((cd > 0.005)) {
            vec3 c_hi_col = mix(srgb_rgb(84.0, 102.0, 146.0), mix(srgb_rgb(255.0, 200.0, 166.0), srgb_rgb(246.0, 250.0, 255.0), day), clamp((day + (tw * 0.85)), 0.0, 1.0));

            float cir_silver = ((sky_hg(sun_cos, 0.70) * 0.28) * sun_vis);
            col = mix(col, (c_hi_col + (srgb_rgb(255.0, 230.0, 186.0) * cir_silver)), cd);
        }
    }

    if ((y > 0.02)) {
        float cl_fade = smoothstep(0.02, 0.22, y);
        vec2 cp = (dir.xz * (CLOUD_ALTITUDE / max(y, 0.05)));
        float d = sky_cumulus_density(cp.x, cp.y, t, coverage, wind);
        if ((d > 0.005)) {
            vec3 active_l = normalize((((sun_vis >= moon_vis)) ? (sun) : (moon)));
            float active_vis = max(sun_vis, moon_vis);
            float l_cos = clamp(dot(dir, active_l), (-1.0), 1.0);
            vec2 l_off = (active_l.xz * 26.0);
            float d_sun = sky_cumulus_density((cp.x + l_off.x), (cp.y + l_off.y), t, coverage, wind);
            float self_lit = clamp((0.62 - ((d_sun - d) * 1.45)), 0.14, 1.0);

            vec3 c_top_day = srgb_rgb(252.0, 253.0, 255.0);
            vec3 c_shd_day = srgb_rgb(138.0, 162.0, 198.0);
            vec3 c_top_tw = srgb_rgb(255.0, 206.0, 146.0);
            vec3 c_shd_tw = srgb_rgb(92.0, 74.0, 118.0);
            vec3 c_top_nt = srgb_rgb(76.0, 96.0, 142.0);
            vec3 c_shd_nt = srgb_rgb(20.0, 28.0, 56.0);

            vec3 c_top = (((c_top_day * day) + (c_top_tw * tw)) + (c_top_nt * night));
            vec3 c_shd = (((c_shd_day * day) + (c_shd_tw * tw)) + (c_shd_nt * night));
            vec3 cloud_col = mix(c_shd, c_top, self_lit);

            float rim = ((1.0 - smoothstep(0.18, 0.86, d)) * smoothstep(0.02, 0.20, d));
            float silver = (((sky_hg(l_cos, 0.72) * rim) * active_vis) * 0.55);
            vec3 silver_col = mix(srgb_rgb(168.0, 198.0, 255.0), mix(srgb_rgb(255.0, 214.0, 138.0), srgb_rgb(255.0, 248.0, 224.0), day), clamp((day + tw), 0.0, 1.0));

            cloud_col += (silver_col * silver);

            float cloud_a = clamp(((smoothstep(0.01, 0.62, d) * cl_fade) * 0.94), 0.0, 0.94);
            vec3 final_cloud = mix(horizon_col, cloud_col, smoothstep(0.04, 0.30, y));
            col = mix(col, final_cloud, cloud_a);
        }
    }

    return col;
}

// Evaluate the pixel-art sky (banded sky, sphere sun/moon/stars, 2D pixel cloud sprites)
// exactly along a reflected ray so fixed-scene reflections stay crisp at virtual pixels.
// The open-world terrain path (`flow_params.x == 6`) instead samples the live equirect
// skybox texture rendered every frame by the sky pass (`sky_pass.wesl` mode 0): the sky
// pass and the world water share `SkyState` (sun/moon/stars/clouds/mood/cloud wind+time),
// so terrain water mirrors the exact skybox shown in the sky, day and night.
vec3 reflected_sky(vec3 dir_in) {
    if ((u_flow_params.x > 5.5)) {
        return sample_sky(dir_in);
    }
    vec3 sun_dir = normalize(u_sun_info.xyz);
    vec3 moon_dir = (-sun_dir);
    return sky_direction(dir_in, u_sky_wind.z, sun_dir, u_sun_info.w, moon_dir, u_sky_wind.w, u_sky_mood.x, u_sky_mood.y, u_sky_mood.z, u_sky_mood.w, vec2(u_sky_wind.x, u_sky_wind.y));
}

// Stylized 3/4-top-down sky-dome mirror for water reflections.
// A flat top-down mirror only reflects one fixed sky direction (~40 deg up, due north), so the
// sun, moon, cloud banks and stars almost never landed in the water. Instead the reflected dome
// sweeps the sky across each water body: far (north / top-of-screen) water mirrors low sky near
// the horizon, nearer water mirrors higher sky, and the left/right fan sweeps the azimuth across
// the full solar arc — so sun, moon, clouds and stars all pass through every reflection.
// `rel` is the water pixel in basin bounds (-1..1), `persp` scales the azimuth fan.
// Returns (reflected sky direction after live wave tilt, N·V for Fresnel).
vec4 sky_mirror_ray(vec2 rel, float persp, float slope_x, float slope_z) {
    // Far/north rim (rel.y = -1) -> low sky (0.12); near/south rim (rel.y = +1) -> high sky (0.98).
    // The power curve keeps the high-sky half compressed toward the near rim so the midday
    // sun (54 deg) and the midnight moon reflect in deep water, not just the shallow south shelf.
    float t = clamp((0.5 - (rel.y * 0.5)), 0.0, 1.0);
    float elev_sin = (0.98 - (0.86 * pow(t, 1.2)));
    float ce = sqrt(max((1.0 - (elev_sin * elev_sin)), 0.0001));
    // Wide azimuth fan across the solar arc (sunrise east -> noon north -> sunset west).
    float yaw = clamp(((rel.x * 2.1) * persp), (-1.55), 1.55);
    vec3 base_sky = vec3((sin(yaw) * ce), elev_sin, ((-cos(yaw)) * ce));
    // View ray from the surface back to the camera that would mirror to `base_sky` on flat water.
    vec3 view_from_surface = vec3((-base_sky.x), base_sky.y, (-base_sky.z));
    vec3 surf_n = normalize(vec3((-slope_x), 1.0, (-slope_z)));
    float ndv = clamp(dot(surf_n, view_from_surface), 0.0, 1.0);
    // Live PDE wave slopes bend the mirror ray so reflected bands, clouds, sun/moon and stars
    // ripple and break across the actual waves (no noise overlay).
    vec3 sky_n = normalize(vec3(((-slope_x) * 0.80), 1.0, ((-slope_z) * 0.80)));
    vec3 r = reflect((-view_from_surface), sky_n);
    vec3 sky_dir = normalize(vec3(r.x, max(r.y, 0.04), r.z));
    return vec4(sky_dir, ndv);
}

float swell_height(vec2 pos, float t, float y_scale) {
    vec2 p = vec2(pos.x, (pos.y / y_scale));
    float w1 = (sin((((p.x * 0.065) + (p.y * 0.085)) - (t * 1.6))) * 0.45);
    float w2 = (sin(((((p.x * 0.115) - (p.y * 0.065)) - (t * 1.2)) + 1.9)) * 0.28);
    float w3 = (cos(((((p.x * 0.042) + (p.y * 0.125)) + (t * 0.9)) + 3.4)) * 0.20);
    return ((w1 + w2) + w3);
}
// Shared real-time sky reflection for every water scene. `sky_mirror_ray()` maps the water
// body across the sky dome (low horizon at the far rim, high sky near the camera, azimuth across
// the solar arc), the live PDE wave slopes + ambient swell bend the ray, the analytic pixel sky
// (`sky_direction`: Rayleigh/Mie gradient, sun disc, cratered moon, stars, cirrus & cumulus) is
// evaluated along it, and the result is graded into deep-water tones and mixed with Schlick
// Fresnel + depth fade. Flat calm Pond water (scene 3) keeps a near-literal, fuller mirror.
// `sky_params = (enabled, strength, wave tilt, persp)`.
vec3 sky_reflect(vec3 base_col, vec2 p, float dep, float sx, float sy, float tt, float ys, vec2 view_size) {
    if ((u_sky_params.x < 0.5)) {
        return base_col;
    }
    int scene = int(round(u_flow_params.x));
    bool use_basin = ((scene == 3) || (scene == 4));
    vec2 vc = vec2((view_size.x * 0.5), (view_size.y * 0.5));
    vec2 fc = ((use_basin) ? (u_cenote_bounds.xy) : (vc));
    vec2 fr = max(((use_basin) ? (u_cenote_bounds.zw) : (vc)), vec2(1.0, 1.0));
    vec2 rel = ((p - fc) / fr);
    float se = 1.5;
    float sw_dx = ((swell_height((p + vec2(se, 0.0)), tt, ys) - swell_height((p - vec2(se, 0.0)), tt, ys)) / (2.0 * se));

    float sw_dy = ((swell_height((p + vec2(0.0, se)), tt, ys) - swell_height((p - vec2(0.0, se)), tt, ys)) / (2.0 * se));

    float swell_gain = (((u_ambient_and_grid.y > 0.5)) ? (3.0) : (0.0));
    float tilt = u_sky_params.z;
    float slope_x = ((sx * tilt) + ((sw_dx * u_ambient_and_grid.x) * swell_gain));
    float slope_z = ((sy * tilt) + ((sw_dy * u_ambient_and_grid.x) * swell_gain));
    vec4 mirror = sky_mirror_ray(rel, u_sky_params.w, slope_x, slope_z);
    float rc = u_sky_rot.x;
    float rs = u_sky_rot.y;
    vec3 sky_dir_raw = mirror.xyz;
    vec3 sky_dir = vec3(((sky_dir_raw.x * rc) - (sky_dir_raw.z * rs)), sky_dir_raw.y, ((sky_dir_raw.x * rs) + (sky_dir_raw.z * rc)));

    vec3 sky_raw = reflected_sky(sky_dir);
    // Deep-water mirror grade (linear): the reflected sky is darker and bluer than the sky
    // itself, so it stays a saturated reflection rather than a bright glossy coat. The calm
    // Pond keeps a near-literal sky mirror.
    vec3 mirror_col = (sky_raw * (((scene == 3)) ? (vec3(0.82, 0.90, 0.98)) : (vec3(0.30, 0.44, 0.66))));

    float fresnel = (0.06 + (0.94 * pow((1.0 - mirror.w), 5.0)));
    if ((scene == 6)) {
        // Open world: mirror the live equirect skybox (sun/moon, clouds, twilight glow, stars)
        // with subtle horizontal wave ripples so sky reflections read clearly without washing out
        // the water's palette or shore foam.
        float r_x = ((sin((((p.y * 0.34) + (tt * 2.1)) + ((p.x + u_world_origin.x) * 0.035))) * 0.045) + (sin((((p.y * 0.72) - (tt * 1.6)) + ((p.x + u_world_origin.x) * 0.09))) * 0.022));

        float r_y = (cos(((((p.x + u_world_origin.x) * 0.06) + (tt * 1.5)) + (p.y * 0.14))) * 0.028);
        vec3 rip_dir = normalize(vec3((sky_dir.x + r_x), max((sky_dir.y + r_y), 0.04), sky_dir.z));
        vec3 world_sky_raw = reflected_sky(rip_dir);
        float day_f = clamp(u_sky_mood.x, 0.0, 1.0);
        float tw_f = clamp(u_sky_mood.y, 0.0, 1.0);
        float night_f = clamp(u_sky_mood.z, 0.0, 1.0);
        vec3 sky_grade = mix(mix(vec3(0.62, 0.74, 0.96), vec3(0.92, 0.80, 0.72), tw_f), vec3(0.76, 0.88, 1.00), day_f);

        vec3 world_sky = (world_sky_raw * sky_grade);
        // Crisp Fresnel + depth ramp: clear shallows still catch soft sky shimmer while open
        // water mirrors clouds, blue sky, sunset warmth and stars cleanly (softer at night).
        float wave_kick = clamp((length(vec2(sx, sy)) * 0.28), 0.0, 0.09);
        float depth_ramp = smoothstep(0.012, 0.20, dep);
        float world_amt = clamp(((((0.24 + wave_kick) + (fresnel * 0.34)) * depth_ramp) * mix(1.0, 0.72, night_f)), 0.0, 0.52);

        // Specular sun/moon glint shimmer stretched horizontally across wave ripples.
        float lum = dot(world_sky_raw, vec3(0.2126, 0.7152, 0.0722));
        float glint = ((smoothstep(0.98, 1.32, lum) * depth_ramp) * 0.45);
        return (mix(base_col, world_sky, world_amt) + (world_sky_raw * glint));
    }
    float refl_amt = (u_sky_params.y * (0.34 + (fresnel * 2.4)));
    if ((scene == 3)) {
        // Flat calm Pond facets keep a fuller mirror (the pond is the sky-mirror test scene).
        float flat_w = (1.0 - smoothstep(0.025, 0.11, length(vec2(slope_x, slope_z))));
        refl_amt += ((u_sky_params.y * flat_w) * 0.22);
    }
    refl_amt = clamp((refl_amt * smoothstep(0.05, 0.30, dep)), 0.0, 0.72);
    return mix(base_col, mirror_col, refl_amt);
}

// ---- Shoreline / object reflections ------------------------------------------------
// `meta_tex.b` packs the vertical distance (virtual pixels, up to `REFL_DIST_MAX = 96`) from
// a water pixel north to the first land row (`d`). A water pixel at `y` mirrors scene art
// across that shoreline at `y - 2*d`, so baked grass, sand, trees, rocks and cliffs standing
// on the bank are all reflected in the water. Returns `(reflected rgb, mix alpha)`; alpha is
// 0 when there is no valid land pixel across the shore (so the caller can skip the mix).
// The mirror is a clean continuous image: a slow vertical ripple and row-wise wave wobble
// break it organically — no scanline bars or stripe pattern over the reflected shapes.
vec4 reflect_shoreline_art(ivec2 px_i, vec2 view_size, float t, float dh_dx, float scan_shift, vec3 tint) {

    if ((u_flow_params.x > 5.5)) {
        return vec4(0.0);
    }
    float code = texelFetch(meta_tex, px_i, 0).b;
    if (((code < 0.002) || (code > 0.92))) {
        return vec4(0.0);
    }
    // Decode `code` (0..230 packed as byte/255) back to a distance in virtual pixels.
    int d = int(round(((code * (255.0 / 230.0)) * 96.0)));
    if ((d < 1)) {
        return vec4(0.0);
    }
    // Smooth water-mirror distortion: a slow vertical ripple + the row-wise wave shift and
    // live PDE slope offset wobble the reflected shapes like water — no scanline stripes.
    int ripple_y = int(round((sin(((float(px_i.x) * 0.27) + (t * 2.6))) * 0.8)));
    int src_y = ((px_i.y - (d * 2)) + ripple_y);
    ivec2 dims = ivec2(int(view_size.x), int(view_size.y));
    if (((src_y < 0) || (src_y >= dims.y))) {
        return vec4(0.0);
    }
    int wave_x = (int(scan_shift) + int(round((dh_dx * 2.0))));
    ivec2 mir_i = clamp(ivec2((px_i.x + wave_x), src_y), ivec2(0), (dims - ivec2(1, 1)));

    vec4 mir_meta = texelFetch(meta_tex, mir_i, 0);
    if ((mir_meta.r < 0.5)) {
        return vec4(0.0);
    }
    // Distant mirror samples fade softly so far-bank reflections stay airy.
    float far = clamp((float(d) / 96.0), 0.0, 1.0);
    float alpha = (0.36 * (1.0 - (0.35 * smoothstep(0.45, 0.95, far))));
    vec3 env_c = (texelFetch(scene_tex, mir_i, 0).rgb * tint);
    return vec4(env_c, alpha);
}

// ---- Underwater bed rendering helpers ----
// Every water scene bakes rich pixel-art bed detail into `scene_tex` (sand ripples,
// pebbles, worn stones, weeds, leaves / shells). These helpers reveal that bed through
// the live water with whole-pixel refraction, depth absorption and cast-shadow grading.
/// How much of the baked bed shows through the water column (0 deep .. 0.70 at the waterline).
float bed_visibility(float depth) {
    float absorb = smoothstep(0.03, 0.30, depth);
    float fade = (1.0 - smoothstep(0.12, 0.46, depth));
    return (fade * mix(0.70, 0.30, absorb));
}

/// Refracted bed sample pixel: whole-pixel PDE slope offset plus a slow 1px underwater
/// sway (drifting downstream with `flow_dir` on flowing scenes, breathing in place on still
/// water) so the bed reads as seen through moving water even when the surface is calm.
ivec2 bed_sample_px(ivec2 px_i, float dh_dx, float dh_dy, float depth, float t, vec2 view_size, vec2 flow_dir) {

    vec2 pf = vec2(float(px_i.x), float(px_i.y));
    float sway_phase = (((dot(pf, flow_dir) * 0.11) + (pf.y * 0.37)) - (t * 2.4));
    vec2 sway = vec2(round((sin(sway_phase) * 0.62)), round((cos(((sway_phase * 0.7) + 1.3)) * 0.45)));
    vec2 off = (vec2(round((dh_dx * 2.0)), round(((dh_dy * 2.0) + (depth * 3.0)))) + sway);
    return clamp((px_i + ivec2(int(off.x), int(off.y))), ivec2(0), ivec2((int(view_size.x) - 1), (int(view_size.y) - 1)));
}

/// Samples the baked bed under the water: returns `(absorbed rgb, visibility 0..~0.7)`.
/// A zero alpha means the refracted sample landed on land / solid pixels (no bed there).
vec4 sample_water_bed(ivec2 px_i, float dh_dx, float dh_dy, float depth, float shadow_hit, float t, vec2 view_size, vec2 flow_dir, vec3 deep_tint) {

    ivec2 bp = bed_sample_px(px_i, dh_dx, dh_dy, depth, t, view_size, flow_dir);
    vec4 bed_meta = texelFetch(meta_tex, bp, 0);
    if ((bed_meta.r > 0.5)) {
        // Refraction slid onto land / a solid prop near the bank: fall back to the
        // unrefracted pixel so the bed still reaches the waterline.
        bp = px_i;
        bed_meta = texelFetch(meta_tex, bp, 0);
        if ((bed_meta.r > 0.5)) {
            return vec4(0.0, 0.0, 0.0, 0.0);
        }
    }
    vec3 raw = texelFetch(scene_tex, bp, 0).rgb;
    float absorb = smoothstep(0.03, 0.30, depth);
    vec3 tint = mix(vec3(1.0, 1.0, 0.96), deep_tint, absorb);
    vec3 col = (raw * tint);
    // Cast shadows grade the sand toward cool shade instead of hiding the bed.
    col = mix(col, (col * vec3(0.56, 0.66, 0.76)), clamp(shadow_hit, 0.0, 1.0));
    return vec4(col, bed_visibility(depth));
}

/// Toon wave shading that stays readable when the bed shows through: open water swaps to
/// the palette step colour, visible bed is instead lit / darkened by `bed_tint`.
vec3 wave_step_color(vec3 cur, vec3 water_c, float bed_amt, vec3 bed_tint, float amount) {

    vec3 blend_c = mix(water_c, (cur * bed_tint), clamp(bed_amt, 0.0, 1.0));
    return mix(cur, blend_c, amount);
}

// 5-band Sea of Stars / Eastward water palette lookup (0=Shoal .. 4=Abyss).
vec3 depth_palette(int band) {
    if ((band <= 0)) {
        return srgb_rgb(148.0, 240.0, 220.0);
        // Shoal: luminous mint-aqua
    } else if ((band == 1)) {
        return srgb_rgb(60.0, 194.0, 200.0);
        // Shallow: vibrant turquoise
    } else if ((band == 2)) {
        return srgb_rgb(27.0, 138.0, 184.0);
        // Mid: sunlit cerulean
    } else if ((band == 3)) {
        return srgb_rgb(20.0, 80.0, 144.0);
        // Deep: jewel cobalt-sapphire
    }
    return srgb_rgb(11.0, 36.0, 84.0);
    // Abyss: midnight indigo
}

// 5-band sunlit Emerald Gorge River palette: clearer mint-emerald shallows grading into
// lively teal-cerulean and cool sapphire troughs (brighter & warmer than Cenote's abyss).
vec3 river_palette(int band) {
    if ((band <= 0)) {
        return srgb_rgb(146.0, 240.0, 220.0);
        // Shoal: clear luminous mint-aqua
    } else if ((band == 1)) {
        return srgb_rgb(64.0, 200.0, 194.0);
        // Shallow: sunlit emerald-turquoise
    } else if ((band == 2)) {
        return srgb_rgb(32.0, 152.0, 182.0);
        // Mid: crisp river teal-cerulean
    } else if ((band == 3)) {
        return srgb_rgb(20.0, 100.0, 152.0);
        // Deep channel: jewel sapphire-teal
    }
    return srgb_rgb(14.0, 58.0, 112.0);
    // Deepest shadow/chute: cool slate-blue
}

// 5-band murky swamp palette (hue-shifted: warm silty shoal -> olive -> teal-green -> teal -> blackwater).
vec3 swamp_palette(int band) {
    if ((band <= 0)) {
        return srgb_rgb(166.0, 150.0, 86.0);
    }
    // warm silty shoal
    if ((band == 1)) {
        return srgb_rgb(120.0, 142.0, 80.0);
    }
    // olive-moss shallows
    if ((band == 2)) {
        return srgb_rgb(78.0, 118.0, 86.0);
    }
    // murky green-teal
    if ((band == 3)) {
        return srgb_rgb(46.0, 84.0, 82.0);
    }
    // deep teal
    return srgb_rgb(24.0, 46.0, 54.0);
    // blackwater blue-black
}

// Harmonized open-world swamp/marsh palette matching `crates/terrain_smooth/src/paint.rs`
// (rich jade-moss shallows grading into deep peaty teal blackwater).
vec3 world_swamp_palette(int band) {
    if ((band <= 0)) {
        return srgb_rgb(86.0, 150.0, 118.0);
    }
    // moss-jade shoal
    if ((band == 1)) {
        return srgb_rgb(52.0, 114.0, 94.0);
    }
    // sunlit jade-moss
    if ((band == 2)) {
        return srgb_rgb(34.0, 82.0, 72.0);
    }
    // deep marsh teal
    if ((band == 3)) {
        return srgb_rgb(22.0, 56.0, 54.0);
    }
    // peaty teal
    return srgb_rgb(14.0, 38.0, 42.0);
    // blackwater
}

// 5-band sunlit coastal ocean palette (even shore-distance stripes; foam stays the brightest).
vec3 ocean_palette(int band) {
    if ((band <= 0)) {
        return srgb_rgb(120.0, 228.0, 210.0);
    }
    // shoal: clear mint-aqua
    if ((band == 1)) {
        return srgb_rgb(62.0, 200.0, 208.0);
    }
    // shallow: bright turquoise
    if ((band == 2)) {
        return srgb_rgb(28.0, 152.0, 200.0);
    }
    // mid: cerulean
    if ((band == 3)) {
        return srgb_rgb(18.0, 100.0, 166.0);
    }
    // deep: azure
    return srgb_rgb(11.0, 58.0, 122.0);
    // abyss: marine blue
}

vec3 ocean_shoal_hi() {
    return srgb_rgb(196.0, 248.0, 238.0);
}

// One step sunlit (swell body / wave-mark highlight): half-way toward the shallower band.
vec3 ocean_lit(int band) {
    vec3 base = ocean_palette(band);
    vec3 up = ocean_palette(max((band - 1), 0));
    if ((band <= 0)) {
        up = ocean_shoal_hi();
    }
    return ((base * 0.5) + (up * 0.5));
}

// One step shaded (trough ahead of a breaker / shaded edge): half-way toward the deeper band.
vec3 ocean_shade(int band) {
    vec3 base = ocean_palette(band);
    vec3 dn = ocean_palette(min((band + 1), 4));
    if ((band >= 4)) {
        dn = srgb_rgb(8.0, 44.0, 100.0);
    }
    return ((base * 0.48) + (dn * 0.52));
}

// Open-world per-pixel palette dispatch (scene_mode 6): style 0 = sea/ocean,
// 1 = lake/pond/tarn/cenote, 2 = river, 3 = swamp. Uses the exact scene palettes so
// world water matches the fixed pond/river/swamp/beach/ocean scenes.
vec3 world_palette(int style, int band) {
    if ((style == 0)) {
        return ocean_palette(band);
    }
    if ((style == 2)) {
        return river_palette(band);
    }
    if ((style == 3)) {
        return swamp_palette(band);
    }
    return depth_palette(band);
}

// Open-world water revamp palette dispatch. Style byte layout:
// 0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp.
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
    return depth_palette(band);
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

float bayer2x2_ordered(vec2 px) {
    int ix = (int(px.x) & 1);
    int iy = (int(px.y) & 1);
    if (((iy == 0) && (ix == 0))) {
        return (-0.25);
    }
    if (((iy == 0) && (ix == 1))) {
        return 0.08;
    }
    if (((iy == 1) && (ix == 0))) {
        return 0.25;
    }
    return (-0.08);
}

float voronoi_caustic(vec2 p, float t) {
    vec2 n = floor(p);
    vec2 f = fract(p);
    float min_d1 = 8.0;
    float min_d2 = 8.0;
    for (int j = (-1); (j <= 1); j = (j + 1)) {
        for (int i = (-1); (i <= 1); i = (i + 1)) {
            vec2 g = vec2(float(i), float(j));
            vec2 rnd = hash22((n + g));
            vec2 offset = (0.5 + (0.34 * sin((t + (6.2831 * rnd)))));
            vec2 r = ((g + offset) - f);
            float d = dot(r, r);
            if ((d < min_d1)) {
                min_d2 = min_d1;
                min_d1 = d;
            } else if ((d < min_d2)) {
                min_d2 = d;
            }
        }
    }
    return (sqrt(min_d2) - sqrt(min_d1));
}

float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = ((f * f) * (3.0 - (2.0 * f)));
    float a = hash21(i);
    float b = hash21((i + vec2(1.0, 0.0)));
    float c = hash21((i + vec2(0.0, 1.0)));
    float d = hash21((i + vec2(1.0, 1.0)));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}
// Clean Sea-of-Stars / Eastward pixel-art caustic light-net for the open world:
// One cohesive gently-warped Voronoi web in 3/4 perspective (no overlapping spaghetti,
// no jagged square hole-punching). A slow drifting sun-dapple envelope fades webs softly
// across sunlit shallows. Returns (knot, net) in 0..1.
vec2 world_caustic(vec2 p, float t, float seed, float y_scale) {
    vec2 pp = vec2(p.x, (p.y / max(y_scale, 0.5)));
    vec2 warp = (vec2(vnoise(((pp * 0.018) + vec2((seed * 1.7), (t * 0.035)))), vnoise(((pp * 0.018) + vec2(((seed * 2.3) + 5.1), ((-t) * 0.028))))) - 0.5);

    vec2 q = (pp + (warp * 8.5));
    float e = voronoi_caustic((((q * 0.052) + vec2((t * 0.075), ((-t) * 0.045))) + seed), (t * 0.85));
    // Crisp cellular web edge (tight, airy filaments — never thick solid ribbons).
    float net = (1.0 - smoothstep(0.048, 0.088, e));
    // Brighter sunlit junction knots right along the sharpest caustic ridges.
    float knot = (1.0 - smoothstep(0.022, 0.042, e));
    // Smooth drifting sunlight dapple (no hard square cutout!).
    float dapple = smoothstep(0.32, 0.64, vnoise((((pp * 0.026) + vec2((t * 0.12), ((-t) * 0.09))) + (seed * 3.1))));
    float env = (0.35 + (0.65 * dapple));
    return vec2((knot * env), (net * env));
}

// Dual-phase flow-advected world caustic for curving rivers: blends two staggered cycles
// along `fdir` so caustics always travel downstream with zero `dot(wpos, fdir)` bend tearing.
vec2 world_flow_caustic(vec2 p, vec2 fdir, float t, float seed, float y_scale) {
    float cycle = 2.6;
    float dist = 28.0;
    float p0 = fract((t / cycle));
    float p1 = fract(((t / cycle) + 0.5));
    float w0 = (1.0 - abs(((2.0 * p0) - 1.0)));
    float w1 = (1.0 - w0);
    vec2 c0 = world_caustic((p - (fdir * (p0 * dist))), (t * 0.7), seed, y_scale);
    vec2 c1 = world_caustic(((p - (fdir * (p1 * dist))) + vec2(19.3, 11.7)), (t * 0.7), (seed + 2.9), y_scale);
    return vec2(max((c0.x * w0), (c1.x * w1)), max((c0.y * w0), (c1.y * w1)));
}

// Crisp 2-layer pixel-art caustic web for clear open-world shallows (lakes, cenotes,
// shallow ponds, river shelves, swamp margins — never the ocean): two Voronoi scales at
// different scroll rates combine into one cohesive sunlit light-net (crisp thin filaments
// with bright junction knots, zero blur / wobble smears).
float world_caustic_web(vec2 p, float t, float seed, float y_scale) {
    vec2 a = world_caustic(p, t, seed, y_scale);
    vec2 b = world_caustic(((p * 1.83) + vec2(19.7, 7.3)), ((t * 1.37) + 3.1), (seed + 3.7), y_scale);

    float web = max(a.y, (b.y * 0.82));
    float knots = max(a.x, (b.x * 0.75));
    return clamp(max((web * 0.92), knots), 0.0, 1.0);
}

// Gentle open-world depth luminance grading: keeps jewel hues true while adding subtle
// clarity in the shallows and richness in deep basins.
vec3 world_depth_grade(vec3 c, float depth) {
    float deep_t = smoothstep(0.45, 0.98, depth);
    float shallow_t = (1.0 - smoothstep(0.0, 0.18, depth));
    vec3 out_w = mix(c, (c * vec3(0.90, 0.94, 1.02)), (deep_t * 0.35));
    out_w = mix(out_w, (out_w * vec3(1.04, 1.04, 1.02)), (shallow_t * 0.30));
    return out_w;
}

// Drifting pixel-art surface wavelets: wavy 1px highlight dashes that slide sideways.
float wave_ribbon(vec2 px, float t, float seed, float spacing, float speed, float density) {
    float ph = (seed * 6.2831);
    float warp_y = ((px.y + (sin((((px.x * 0.052) + (t * 1.1)) + ph)) * 2.1)) + (sin((((px.x * 0.118) - (t * 0.8)) + (ph * 1.7))) * 0.9));

    float row_f = (warp_y / spacing);
    float row = floor(row_f);
    float center_dist = (abs((fract(row_f) - 0.5)) * spacing);
    if ((center_dist > 0.52)) {
        return 0.0;
    }
    float row_rnd = hash21(vec2(row, (seed + 3.7)));
    float row_speed = (speed * (0.72 + (0.56 * row_rnd)));
    float sx = ((px.x + (t * row_speed)) + (row_rnd * 43.0));
    float seg_len = (24.0 + (row_rnd * 20.0));
    float seg = floor((sx / seg_len));
    float sf = fract((sx / seg_len));
    float sr = hash21(vec2(seg, (row + (seed * 7.1))));
    float dash_on = step(sr, density);
    float dash_len = (0.20 + (0.34 * fract((sr * 17.3))));
    float edge = (0.6 / seg_len);
    float in_dash = (step(edge, sf) * step(sf, (dash_len - edge)));
    return (dash_on * in_dash);
}

// Mirrors `river_center_y` / `river_half_width` in `src/water.rs` so all animated river
// layers flow along smooth, tear-free curvilinear channel coordinates (no dot(pos, fdir)
// rotation artifacts and no t * fspd phase scrambling over time).
float river_center_y_wgsl(float fx, float view_w) {
    float u = (fx / max(view_w, 1.0));
    return (((112.0 + (42.0 * u)) + (28.0 * sin((((u * 3.14159265) * 2.15) - 0.55)))) - (10.0 * cos((((u * 3.14159265) * 3.8) + 0.4))));
}

float river_channel_slope_wgsl(float fx, float view_w) {
    float eps = 1.0;
    return ((river_center_y_wgsl((fx + eps), view_w) - river_center_y_wgsl((fx - eps), view_w)) / (2.0 * eps));
}

float river_half_width_wgsl(float fx) {
    float a = ((fx - 130.0) / 76.0);
    float b = ((fx - 295.0) / 62.0);
    float bend_pool = (12.0 * exp((-(a * a))));
    float rapids_chute = ((-10.5) * exp((-(b * b))));
    float organic = (4.0 * sin(((fx * 0.024) + 0.6)));
    return clamp((((48.0 + bend_pool) + rapids_chute) + organic), 32.0, 66.0);
}

// Smooth curvilinear pixel-art river current ribbons in channel coordinates `(u_flow, v_flow)`.
// Every lane scrolls downstream at its own constant speed (never `t * varying_fspd`), so
// ribbons stay crisp and cohesive indefinitely and bend gracefully around boulders.
float river_streak_layer(float u_flow, float v_flow, float t, float spacing_perp, float seg_len, float speed_px, float seed, float density) {

    float v_wave = (v_flow + (sin(((u_flow * 0.048) + (seed * 6.2831))) * 1.15));
    float row_f = (v_wave / spacing_perp);
    float row = floor(row_f);
    float row_dist = (abs((fract(row_f) - 0.5)) * spacing_perp);
    if ((row_dist > 0.55)) {
        return 0.0;
    }
    float row_rnd = hash21(vec2(row, (seed * 3.17)));
    float lane_speed = (speed_px * (0.82 + (0.36 * row_rnd)));
    float u_shift = ((u_flow - (t * lane_speed)) + (row_rnd * seg_len));
    float seg = floor((u_shift / seg_len));
    float sf = fract((u_shift / seg_len));
    float s_rnd = hash21(vec2(seg, (row + (seed * 7.31))));
    float dash_on = step((1.0 - density), s_rnd);
    float dash_len = (0.22 + (0.32 * fract((s_rnd * 13.7))));
    float pad = 0.10;
    float in_dash = (step(pad, sf) * step(sf, (pad + dash_len)));
    return (dash_on * in_dash);
}

// Long flowing streamlines for open-world rivers: gently meandering bright threads that
// travel downstream along the real flow field, with a tapered tail and a foam head.
// `u` = along-flow world px, `v` = cross-flow world px. Returns (thread, foam_head).
vec2 world_flowstream(float u, float v, float t, float seed) {
    float lane_f = (v / 6.0);
    float lane = floor(lane_f);
    float lane_rnd = hash21(vec2(lane, (seed * 2.13)));
    float lane_center = (((lane + 0.5) * 6.0) + (sin(((u * 0.030) + (lane_rnd * 6.2831))) * 2.0));
    float dv = abs((v - lane_center));
    if ((dv > 1.0)) {
        return vec2(0.0, 0.0);
    }
    float speed = (24.0 + (20.0 * lane_rnd));
    float uu = ((u - (t * speed)) + (lane_rnd * 37.0));
    float seg_len = (52.0 + (34.0 * hash21(vec2(lane, (seed * 5.7)))));
    float seg = floor((uu / seg_len));
    float sf = fract((uu / seg_len));
    float s_rnd = hash21(vec2(seg, (lane + (seed * 3.1))));
    float on = step(0.40, s_rnd);
    float thread = ((((1.0 - smoothstep(0.30, 1.0, dv)) * smoothstep(0.0, 0.12, sf)) * (1.0 - smoothstep(0.92, 1.0, sf))) * on);

    float head = ((((1.0 - smoothstep(0.0, 1.2, dv)) * smoothstep(0.86, 0.98, sf)) * (1.0 - smoothstep(0.98, 1.0, sf))) * on);

    return vec2(thread, head);
}

// Tear-free dual-phase flowing streamlines for curving open-world rivers.
// Never uses `dot(wpos, fdir)` (which stretches into moire at bends when wpos is large).
// Returns (streak_alpha, glint_head).
vec2 world_flowstream_dir(vec2 wpos, vec2 fdir, float t, float fspd, float seed) {
    float cycle = 2.0;
    float drift = (24.0 + (22.0 * fspd));
    float p0 = fract((t / cycle));
    float p1 = fract(((t / cycle) + 0.5));
    float w0 = (1.0 - abs(((2.0 * p0) - 1.0)));
    float w1 = (1.0 - w0);
    vec2 perp = vec2((-fdir.y), fdir.x);
    float freq = 0.145;

    // Directional line-integral ridge filter: averages 4 taps along ±fdir and compares against
    // perpendicular flank taps. Produces crisp 1-2 px flowing ribbons aligned with the exact
    // local river tangent at ANY world coordinate — zero `dot(wpos, fdir)` bend moire!
    vec2 q0 = ((wpos - (fdir * (p0 * drift))) + vec2((seed * 3.1), 1.7));
    float a0 = ((((vnoise((q0 * freq)) + vnoise(((q0 - (fdir * 4.5)) * freq))) + vnoise(((q0 + (fdir * 4.5)) * freq))) + vnoise(((q0 - (fdir * 9.0)) * freq))) * 0.25);

    float s0 = ((vnoise(((q0 + (perp * 2.6)) * freq)) + vnoise(((q0 - (perp * 2.6)) * freq))) * 0.5);
    float r0 = (smoothstep(0.065, 0.145, (a0 - s0)) * smoothstep(0.46, 0.62, a0));

    vec2 q1 = ((wpos - (fdir * (p1 * drift))) + vec2((37.0 + (seed * 1.9)), 23.0));
    float a1 = ((((vnoise((q1 * freq)) + vnoise(((q1 - (fdir * 4.5)) * freq))) + vnoise(((q1 + (fdir * 4.5)) * freq))) + vnoise(((q1 - (fdir * 9.0)) * freq))) * 0.25);

    float s1 = ((vnoise(((q1 + (perp * 2.6)) * freq)) + vnoise(((q1 - (perp * 2.6)) * freq))) * 0.5);
    float r1 = (smoothstep(0.065, 0.145, (a1 - s1)) * smoothstep(0.46, 0.62, a1));

    float thread = clamp(((r0 * w0) + (r1 * w1)), 0.0, 1.0);
    float head = smoothstep(0.58, 0.88, max((r0 * w0), (r1 * w1)));
    return vec2(thread, head);
}

// Calm world-anchored shimmer offset (sub-pixel, no generated ocean waves). Drifts
// slowly for lakes/ocean/swamp and is advected downstream along `fdir` in rivers.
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

// Sparse crisp pixel-art ripple tips: short horizontal dashes that drift calmly with the
// current (world-anchored, row-locked like classic top-down water). Returns 0 or 1.
float world_ripple_dash(vec2 p, float t, vec2 fdir, float fspd, bool is_flow, float seed) {

    vec2 drift = ((is_flow) ? ((fdir * (t * (14.0 + (16.0 * fspd))))) : (vec2((t * 3.2), 0.0)));

    vec2 q = (p - drift);
    float row_f = ((q.y / 11.0) + (sin(((q.x * 0.06) + (seed * 1.7))) * 0.25));
    float row = floor(row_f);
    float ry = (abs((fract(row_f) - 0.5)) * 11.0);
    if ((ry > 0.55)) {
        return 0.0;
    }
    float rnd = hash21(vec2(row, (seed * 3.7)));
    float dash_len = (8.0 + (10.0 * rnd));
    float sx = ((q.x / dash_len) + (rnd * 7.0));
    float seg = floor(sx);
    float sf = fract(sx);
    float sr = hash21(vec2(seg, (row + (seed * 5.1))));
    if ((((sr > 0.72) && (sf > 0.18)) && (sf < 0.52))) {
        return 1.0;
    }
    return 0.0;
}

// Calm shore-lap rhythm shared with `shore_lap` in `src/smooth_terrain/water_world.rs`.
// Uses only plain sins of world screen coordinates so Rust (wet sand) and the shader
// (visible swash tongue) agree exactly. Returns (rise 0..1, lobe 0.25..1).
vec2 world_shore_lap(vec2 p, float t) {
    float phase = (((t * 1.15) + (1.9 * sin((((p.x * 0.028) + (p.y * 0.021)) + 1.7)))) + (0.9 * sin((((p.x * 0.061) - (p.y * 0.037)) + 0.4))));

    float lap = (0.5 + (0.5 * sin(phase)));
    float rise = smoothstep(0.30, 0.78, lap);
    float lobe = clamp(((0.55 + (0.28 * sin((((p.x * 0.025) + (p.y * 0.018)) + 1.3)))) + (0.17 * sin((((p.x * 0.055) - (p.y * 0.030)) - 0.6)))), 0.25, 1.0);

    return vec2(rise, lobe);
}

// Two-tone swaying aquatic flora tuft (kelp / hornwort / seagrass).
// Returns vec2(mask, height_01) so callers shade the root darker and tips sunlit.
vec2 eval_kelp_tuft(vec2 px, vec2 anchor, int blades, float height_px, float t, float phase) {

    float dx = (px.x - anchor.x);
    float dy = (anchor.y - px.y);
    if ((((dy < (-1.0)) || (dy > (height_px + 2.0))) || (abs(dx) > 18.0))) {
        return vec2(0.0, 0.0);
    }
    float mask = 0.0;
    float best_h = 0.0;
    for (int i = 0; (i < blades); i = (i + 1)) {
        float fi = (float(i) - (float((blades - 1)) * 0.5));
        float bl_h = floor((height_px * (0.72 + (0.28 * fract((sin(((fi * 17.3) + phase)) * 4375.5))))));
        if (((dy < 0.0) || (dy > bl_h))) {
            continue;
        }
        float h_norm = (dy / max(bl_h, 1.0));
        float sway = round((sin(((((t * 2.0) + phase) + (fi * 1.2)) + (h_norm * 2.4))) * ((h_norm * h_norm) * 3.2)));
        float cx = round((((fi * 3.6) + sway) + ((h_norm * fi) * 1.2)));
        float half_w = (step(h_norm, 0.72) * 1.0);
        float m = step(abs((dx - cx)), (half_w * 0.65));
        if ((m > 0.5)) {
            mask = 1.0;
            best_h = max(best_h, h_norm);
        }
    }
    return vec2(mask, best_h);
}

// Streamlined downstream-bent emerald river-crowfoot / eelgrass ribbons.
// Uses constant-speed sine sway in channel coordinates (zero phase tearing over time).
vec2 eval_river_ribbon_weed(vec2 px, vec2 anchor, vec2 dir, int strands, float length_px, float t, float phase) {

    vec2 rel = (px - anchor);
    vec2 perp = vec2((-dir.y), dir.x);
    float along = dot(rel, dir);
    float across = dot(rel, perp);
    if ((((along < (-1.0)) || (along > (length_px + 2.0))) || (abs(across) > 10.0))) {
        return vec2(0.0, 0.0);
    }
    float mask = 0.0;
    float best_u = 0.0;
    for (int i = 0; (i < strands); i = (i + 1)) {
        float fi = (float(i) - (float((strands - 1)) * 0.5));
        float st_len = floor((length_px * (0.70 + (0.30 * fract((sin(((fi * 13.7) + phase)) * 2841.3))))));
        if (((along < 0.0) || (along > st_len))) {
            continue;
        }
        float u = (along / max(st_len, 1.0));
        float sway = (sin(((((t * 3.1) - (u * 4.2)) + phase) + (fi * 1.4))) * ((u * u) * 2.2));
        float cy = round(((fi * 2.4) + sway));
        float half_w = (((u < 0.55)) ? (0.95) : (0.55));
        if ((abs((across - cy)) <= half_w)) {
            mask = 1.0;
            best_u = max(best_u, u);
        }
    }
    return vec2(mask, best_u);
}

// Procedural jittered-cell generator for swaying submerged kelp / hornwort / seagrass tufts.
// Reads live `meta_tex` (depth, solid, lily) and optionally `flow_tex.b` (wave exposure on
// Beach) so vegetation automatically tracks any procedural shoreline, depth shelf, or cove.
vec2 procedural_swaying_tufts(vec2 px, float t, float cell_w, float cell_h, float prob, int blades, float max_h, float depth_min, float depth_max, float max_exposure, bool use_exposure_gate, float seed, int vw, int vh) {

    vec2 wpx = (px + u_world_origin.xy);
    float base_cx = floor((wpx.x / cell_w));
    float base_cy = floor((wpx.y / cell_h));
    vec2 best = vec2(0.0, 0.0);
    for (int oy = 0; (oy <= 1); oy = (oy + 1)) {
        for (int ox = (-1); (ox <= 1); ox = (ox + 1)) {
            float cx = (base_cx + float(ox));
            float cy = (base_cy + float(oy));
            vec2 cs = (vec2(cx, cy) + vec2(seed, (seed * 0.61)));
            if ((hash21(cs) > prob)) {
                continue;
            }
            float jx = (0.18 + (0.64 * hash21((cs + vec2(11.3, 4.7)))));
            float jy = (0.18 + (0.64 * hash21((cs + vec2(2.9, 19.1)))));
            vec2 anchor = (vec2(((cx + jx) * cell_w), ((cy + jy) * cell_h)) - u_world_origin.xy);
            ivec2 ai = clamp(ivec2(floor(anchor)), ivec2(0), ivec2((vw - 1), (vh - 1)));
            vec4 am = texelFetch(meta_tex, ai, 0);
            bool is_water = ((am.r <= 0.5) && (!((am.b > 0.93) && (am.b < 0.97))));
            if ((((!is_water) || (am.g < depth_min)) || (am.g > depth_max))) {
                continue;
            }
            if (use_exposure_gate) {
                vec4 af = texelFetch(flow_tex, ai, 0);
                if ((af.b > max_exposure)) {
                    continue;
                }
            }
            float h = (max_h * (0.68 + (0.32 * hash21((cs + vec2(7.7, 13.3))))));
            float phase = (hash21((cs + vec2(23.1, 3.7))) * 6.2831853);
            vec2 res = eval_kelp_tuft(px, anchor, blades, h, t, phase);
            if (((res.x > best.x) || ((res.x > 0.5) && (res.y > best.y)))) {
                best = res;
            }
        }
    }
    return best;
}

// Procedural jittered-cell generator for downstream-bent river eelgrass / crowfoot ribbons.
// Uses constant-speed channel sway (zero `t * fspd` phase tearing) and gates on live river
// depth + flow speed from `meta_tex` and `flow_tex`.
vec2 procedural_river_ribbons(vec2 px, vec2 dir, float t, float cell_w, float cell_h, float prob, int strands, float max_len, float depth_min, float depth_max, float min_flow, float max_flow, float seed, int vw, int vh) {

    vec2 wpx = (px + u_world_origin.xy);
    float base_cx = floor((wpx.x / cell_w));
    float base_cy = floor((wpx.y / cell_h));
    vec2 best = vec2(0.0, 0.0);
    for (int oy = (-1); (oy <= 1); oy = (oy + 1)) {
        for (int ox = (-1); (ox <= 0); ox = (ox + 1)) {
            float cx = (base_cx + float(ox));
            float cy = (base_cy + float(oy));
            vec2 cs = (vec2(cx, cy) + vec2(seed, (seed * 0.73)));
            if ((hash21(cs) > prob)) {
                continue;
            }
            float jx = (0.16 + (0.68 * hash21((cs + vec2(5.3, 17.9)))));
            float jy = (0.16 + (0.68 * hash21((cs + vec2(13.1, 8.7)))));
            vec2 anchor = (vec2(((cx + jx) * cell_w), ((cy + jy) * cell_h)) - u_world_origin.xy);
            ivec2 ai = clamp(ivec2(floor(anchor)), ivec2(0), ivec2((vw - 1), (vh - 1)));
            vec4 am = texelFetch(meta_tex, ai, 0);
            bool is_water = ((am.r <= 0.5) && (!((am.b > 0.93) && (am.b < 0.97))));
            if ((((!is_water) || (am.g < depth_min)) || (am.g > depth_max))) {
                continue;
            }
            vec4 af = texelFetch(flow_tex, ai, 0);
            if (((af.b < min_flow) || (af.b > max_flow))) {
                continue;
            }
            float len_px = (max_len * (0.72 + (0.28 * hash21((cs + vec2(9.1, 21.3))))));
            float phase = (hash21((cs + vec2(19.7, 2.3))) * 6.2831853);
            vec2 res = eval_river_ribbon_weed(px, anchor, dir, strands, len_px, t, phase);
            if (((res.x > best.x) || ((res.x > 0.5) && (res.y > best.y)))) {
                best = res;
            }
        }
    }
    return best;
}

// Procedural Bull Kelp (Nereocystis luetkeana): amber-olive swaying stipe rising to a
// bobbing golden pneumatocyst float bulb and trailing fronds, gated on live depth & exposure.
// Returns vec2(mask, part_code: 0=stipe, 0.5=blade, 1.0=golden float bulb).
vec2 procedural_bull_kelp(vec2 px, float t, float cell_w, float cell_h, float prob, float depth_min, float depth_max, float max_exposure, float seed, int vw, int vh) {

    vec2 wpx = (px + u_world_origin.xy);
    float base_cx = floor((wpx.x / cell_w));
    float base_cy = floor((wpx.y / cell_h));
    vec2 best = vec2(0.0, 0.0);
    for (int oy = 0; (oy <= 1); oy = (oy + 1)) {
        for (int ox = (-1); (ox <= 1); ox = (ox + 1)) {
            float cx = (base_cx + float(ox));
            float cy = (base_cy + float(oy));
            vec2 cs = (vec2(cx, cy) + vec2(seed, (seed * 0.59)));
            if ((hash21(cs) > prob)) {
                continue;
            }
            float jx = (0.22 + (0.56 * hash21((cs + vec2(6.1, 14.3)))));
            float jy = (0.22 + (0.56 * hash21((cs + vec2(17.3, 3.9)))));
            vec2 anchor = (vec2(((cx + jx) * cell_w), ((cy + jy) * cell_h)) - u_world_origin.xy);
            ivec2 ai = clamp(ivec2(floor(anchor)), ivec2(0), ivec2((vw - 1), (vh - 1)));
            vec4 am = texelFetch(meta_tex, ai, 0);
            bool is_water = ((am.r <= 0.5) && (!((am.b > 0.93) && (am.b < 0.97))));
            if ((((!is_water) || (am.g < depth_min)) || (am.g > depth_max))) {
                continue;
            }
            vec4 af = texelFetch(flow_tex, ai, 0);
            if ((af.b > max_exposure)) {
                continue;
            }
            float h = (11.0 + (7.0 * hash21((cs + vec2(2.7, 9.5)))));
            float phase = (hash21((cs + vec2(19.1, 5.3))) * 6.2831853);
            float dy = (anchor.y - px.y);
            float dx = (px.x - anchor.x);
            if ((((dy < (-1.0)) || (dy > (h + 5.0))) || (abs(dx) > 10.0))) {
                continue;
            }
            float tip_sway = round((sin(((t * 1.65) + phase)) * 2.6));
            vec2 bulb_pos = vec2((anchor.x + tip_sway), (anchor.y - h));
            float bdist = length((px - bulb_pos));
            if ((bdist <= 1.55)) {
                return vec2(1.0, 1.0);
            }
            if (((dy >= 0.0) && (dy <= h))) {
                float hn = (dy / max(h, 1.0));
                float sx = round((sin((((t * 1.65) + phase) + (hn * 1.8))) * ((hn * hn) * 2.6)));
                if ((abs((dx - sx)) <= 0.55)) {
                    best = vec2(1.0, 0.0);
                }
            }
            // Two drifting canopy blades trailing slightly sideways from the float bulb
            float blade_dir = (((hash21((cs + vec2(8.3, 1.1))) > 0.5)) ? (1.0) : ((-1.0)));
            float bd_x = ((px.x - bulb_pos.x) * blade_dir);
            float bd_y = (px.y - (bulb_pos.y + (sin((((t * 2.1) + phase) + (bd_x * 0.45))) * 1.1)));
            if ((((bd_x >= 1.5) && (bd_x <= 7.5)) && (abs(bd_y) <= 0.75))) {
                best = vec2(1.0, 0.5);
            }
        }
    }
    return best;
}

// Grounded 1px cool-teal contact shadow cast beneath broad floating lily pads (ignores thin
// 1px reed stalks by requiring two adjacent pad pixels directly north-west / north).
float lily_pad_shadow(ivec2 px_i, int vw, int vh) {
    ivec2 p_n = clamp((px_i + ivec2(0, (-1))), ivec2(0), ivec2((vw - 1), (vh - 1)));
    ivec2 p_nw = clamp((px_i + ivec2((-1), (-1))), ivec2(0), ivec2((vw - 1), (vh - 1)));
    vec4 mn = texelFetch(meta_tex, p_n, 0);
    vec4 mnw = texelFetch(meta_tex, p_nw, 0);
    bool n_is_lily = (((mn.r <= 0.5) && (mn.b > 0.93)) && (mn.b < 0.97));
    bool nw_is_lily = (((mnw.r <= 0.5) && (mnw.b > 0.93)) && (mnw.b < 0.97));
    if ((n_is_lily && nw_is_lily)) {
        return 1.0;
    }
    return 0.0;
}

// Mirrors `beach_shore_y` in `src/water.rs` so ocean waves & wet-sand swash align seamlessly.
float beach_shore_y_wgsl(float fx) {
    float t = ((fx - 216.0) / 230.0);
    float cove = (112.0 + (18.0 * min((t * t), 1.5)));
    float scallop = ((sin(((fx * 0.022) + 0.4)) * 5.2) + (sin(((fx * 0.056) - 1.1)) * 2.4));
    return (cove + scallop);
}

// Pixel-art foam lace field: two moving value-noise octaves + one slow billow gate.
// Sampled once per pixel so holes stay connected, never per-frame random static.
float beach_lace(vec2 px, float tg) {
    vec2 cell = floor(px);
    float n1 = vnoise(((cell * 0.125) + vec2((tg * 0.20), ((-tg) * 0.10))));
    float n2 = vnoise(((cell * 0.31) + vec2((((-tg) * 0.35) + 13.0), ((tg * 0.15) + 7.0))));
    float n3 = vnoise(((cell * 0.05) + vec2(((tg * 0.06) + 3.7), 11.3)));
    return (((0.46 * n1) + (0.34 * n2)) + (0.20 * n3));
}

// World-anchored lace coordinate warp: breaks the grid-aligned triangular value-noise
// cells of `beach_lace` into organic, wavy foam patches (open-world foam only).
vec2 world_lace_px(vec2 p) {
    return (p + (vec2(vnoise(((p * 0.045) + vec2(1.7, 4.3))), vnoise(((p * 0.045) + vec2(5.1, 2.7)))) * 7.0));
}

// Shared surf-boulder crash helper mirroring BEACH_SURF_BOULDERS & BEACH_BOULDER_SMASH_SPEC in src/water.rs.
// Returns (period_secs, phase_offset) for boulder index 0..3.
vec2 boulder_smash_spec(int idx) {
    if ((idx == 0)) {
        return vec2(3.60, 0.42);
    }
    if ((idx == 1)) {
        return vec2(3.10, 0.12);
    }
    if ((idx == 2)) {
        return vec2(3.40, 0.68);
    }
    return vec2(3.90, 0.88);
}

vec4 boulder_geom(int idx) {
    if ((idx == 0)) {
        return vec4(78.0, 182.0, 16.0, 10.2);
    }
    if ((idx == 1)) {
        return vec4(128.0, 212.0, 11.5, 7.4);
    }
    if ((idx == 2)) {
        return vec4(292.0, 194.0, 14.5, 9.2);
    }
    return vec4(404.0, 174.0, 13.5, 8.4);
}

// Animated splash sheet climbing UP the seaward face of solid surf boulders on impact (3D height cue!).
// Returns vec2(splash_intensity_01, wet_band_01).
vec2 eval_boulder_smash_on_rock(vec2 pos, float t) {
    float splash = 0.0;
    float wet = 0.0;
    for (int i = 0; (i < 4); i = (i + 1)) {
        vec4 g = boulder_geom(i);
        vec2 sp = boulder_smash_spec(i);
        float ux = ((pos.x - g.x) / g.z);
        float uy = ((pos.y - g.y) / g.w);
        if (((((ux * ux) + (uy * uy)) > 1.35) || (uy < (-0.55)))) {
            continue;
        }
        // Darkened glistening wet-rock band wrapping the lower surf line
        if ((uy > 0.32)) {
            wet = max(wet, smoothstep(0.32, 0.78, uy));
        }
        float u = fract(((t / sp.x) + sp.y));
        if ((u > 0.36)) {
            continue;
        }
        // Fast explosive climb up the rock face (0..0.09), then drip/slide back down (0.09..0.36)
        float climb = (((u < 0.09)) ? (pow((u / 0.09), 0.55)) : (pow((1.0 - ((u - 0.09) / 0.27)), 1.45)));

        // Jagged vertical water tongues along the rock width
        float col = ((sin(((ux * 7.2) + (float(i) * 1.7))) * 0.18) + (sin(((ux * 13.0) - (u * 9.0))) * 0.09));
        float top_y = ((0.88 - (climb * (1.28 - (abs(ux) * 0.38)))) + col);
        if ((uy >= top_y)) {
            float depth_in = (uy - top_y);
            bool is_draining = (u >= 0.12);
            float streak = hash21(vec2(floor(pos.x), (floor(((pos.y * 0.5) - (t * 6.0))) + (float(i) * 3.1))));
            if ((depth_in < 0.22)) {
                splash = max(splash, 1.0);
                // crisp pure white splash crown lip climbing the stone!
            } else if (((!is_draining) || (streak > ((u - 0.08) * 2.1)))) {
                splash = max(splash, (((streak > 0.58)) ? (1.0) : (0.65)));
            }
        }
    }
    return vec2(splash, wet);
}

float sparkle_hit(ivec2 p, int view_w, int view_h, float qt, float sparkle_thresh) {

    if (((((p.x < 1) || (p.y < 1)) || (p.x >= (view_w - 1))) || (p.y >= (view_h - 1)))) {
        return 0.0;
    }
    vec4 mp = texelFetch(meta_tex, p, 0);
    if (((mp.r > 0.5) || (mp.g < 0.08))) {
        return 0.0;
    }
    vec2 uv = ((vec2(float(p.x), float(p.y)) + 0.5) / vec2(float(view_w), float(view_h)));
    vec4 sp = texture(sim_tex, uv);
    float dh_dx = abs(((sp.g - 0.5) / 0.45));
    if ((dh_dx < sparkle_thresh)) {
        return 0.0;
    }
    ivec2 wp = (p + ivec2(int(round(u_world_origin.x)), int(round(u_world_origin.y))));
    float rnd = hash21((vec2(float(wp.x), float(wp.y)) + vec2((qt * 3.17), (qt * 5.41))));
    return (step(0.985, rnd) * (1.0 + step(0.996, rnd)));
}

// ============================================================================
// Cenote waterfall — carved stone spring on the cliff-top, a bright bulging
// crest, a falling sheet driven by the live sim flow field (`flow_tex` R) and
// rendered in the same depth-palette bands + lacy foam tones as the pool water.
// Integer-pixel, 8/10/12 FPS quantised; the plunge-pool churn itself is the
// live sim foam drawn by the water shader (no overlay blob / fake rings).
// ============================================================================
float wf_tile_half_w(float pos_y) {
    float top = u_waterfall.y;
    float bot = u_waterfall.z;
    float rel = clamp(((pos_y - top) / max((bot - top), 1.0)), 0.0, 1.0);
    return floor((u_waterfall.w * (0.86 + (0.20 * rel))));
}

float wf_face_half_w(float py) {
    float top = u_waterfall.y;
    float lip = (top + 10.0);
    float bot = u_waterfall.z;
    if ((py < lip)) {
        return (9.4 + ((py - top) * 0.44));
    }
    float fall = clamp(((py - lip) / max((bot - lip), 1.0)), 0.0, 1.0);
    return (12.6 + (3.1 * fall));
}

vec3 wf_stone(float px, float py, float dx, bool near_edge, float top, float lip) {
    float rn = hash21(vec2((floor((px / 2.0)) + 11.0), (floor((py / 2.0)) + 5.0)));
    // Wet cliff stone in the same warm slate family as the surrounding Cenote rock face.
    vec3 col = srgb_rgb(92.0, 88.0, 88.0);
    if ((rn > 0.70)) {
        col = srgb_rgb(58.0, 56.0, 64.0);
    } else if ((rn < 0.26)) {
        col = srgb_rgb(126.0, 120.0, 114.0);
    }
    if (near_edge) {
        if ((py >= (lip + 1.0))) {
            col = srgb_rgb(34.0, 42.0, 52.0);
        } else {
            col = srgb_rgb(52.0, 54.0, 62.0);
        }
    }
    if ((((py <= top) && (dx < (-2.0))) && (rn < 0.5))) {
        col = srgb_rgb(150.0, 140.0, 124.0);
    }
    return col;
}

// Procedural Cenote waterfall: carved spring mouth, bulging lip, a falling sheet driven by
// the LIVE sim flow field (`flow_tex` R: 0..1 stream energy advected down the face each tick),
// and lacy whitewater at the foot. Colours come from the same `depth_palette` bands and foam
// tones as the pool water, so the cascade and the water read as one body.
vec4 cenote_waterfall_box(vec2 pos, vec2 px, float t) {
    float cx = u_waterfall.x;
    float top = u_waterfall.y;
    float bot = u_waterfall.z;
    float lip = (top + 10.0);
    float dx = (pos.x - cx);
    float ax = abs(dx);
    float py = px.y;
    float thw = wf_tile_half_w(pos.y);
    if ((((py < (top - 2.0)) || (py > (bot + 1.0))) || (ax > thw))) {
        return vec4(0.0, 0.0, 0.0, 0.0);
    }

    // ---- silhouette / rock frame ----
    float hw = wf_face_half_w(py);
    if ((py >= lip)) {
        float side = (((dx > 0.0)) ? (1.0) : ((-1.0)));
        float extra = (((dx > 0.0)) ? (1.3) : (0.0));
        hw = ((hw + (0.95 * sin(((((py + 0.5) * 0.40) + (side * 2.8)) + extra)))) + (0.40 * sin((((py + 0.5) * 0.93) + (side * 1.1)))));
    }
    hw = min(hw, (thw - 1.0));
    float inside = (hw - ax);

    if ((!((inside >= 0.0) && (py >= top)))) {
        if ((py < top)) {
            // carved stone lintel + shadowed spring mouth above the water
            if ((ax < 6.0)) {
                if (((py == (top - 2.0)) && (ax < 3.0))) {
                    return vec4(depth_palette(2), 1.0);
                }
                return vec4(depth_palette(3), 1.0);
            }
            return vec4(wf_stone(px.x, py, dx, false, top, lip), 1.0);
        }
        return vec4(wf_stone(px.x, py, dx, (inside > (-1.2)), top, lip), 1.0);
    }

    float edge = inside;
    // Same water palette as the pool: flat depth-palette steps + shared whitewater tones.
    // HDR whitewater tones: >1.0 linear so the main camera's bloom catches spray & crests.
    vec3 c_foam = (srgb_rgb(235.0, 253.0, 251.0) * 1.5);
    // color_foam
    vec3 c_hi = (srgb_rgb(198.0, 250.0, 244.0) * 1.25);
    // color_crest_hi
    vec3 c_shoal = depth_palette(0);
    vec3 c_shallow = depth_palette(1);
    vec3 c_mid = depth_palette(2);
    vec3 c_deep = depth_palette(3);
    vec3 c_abyss = depth_palette(4);
    ivec2 wf_px = clamp(ivec2(px), ivec2(0), ivec2((int(u_ambient_and_grid.z) - 1), (int(u_ambient_and_grid.w) - 1)));

    // Live falling-water flow (0..1): broad smooth streams fed at the lip and advected down.
    float flow = texelFetch(flow_tex, wf_px, 0).r;
    float fl = clamp(flow, 0.0, 1.0);
    float tg8 = (floor((t * 8.0)) / 8.0);
    float lace = beach_lace(px, tg8);

    if ((py < lip)) {
        // ===== spring stream running over the cliff-top toward the lip =====
        vec3 col = c_shallow;
        if ((fl > 0.48)) {
            col = c_shoal;
        }
        if ((fl > 0.70)) {
            col = c_hi;
        }
        float run = (py - top);
        float sy = ((py + 0.5) - (t * (42.0 + (2.0 * run))));
        float ry = floor((sy / 2.0));
        float cw = floor(((px.x + floor((hash21(vec2((ry + 1.0), 3.7)) * 4.0))) / 3.0));
        float rh = hash21(vec2(ry, cw));
        if ((rh > 0.86)) {
            col = c_hi;
        }
        if ((rh > 0.96)) {
            col = c_foam;
        }
        if ((edge < 1.2)) {
            col = ((((int(px.y) & 1) == 0)) ? (c_hi) : (c_foam));
        } else if ((edge < 2.2)) {
            col = mix(col, c_deep, 0.5);
        }
        if ((py == top)) {
            col = (((ax < 4.6)) ? (c_foam) : (c_hi));
        }
        if ((py == (top + 1.0))) {
            col = c_hi;
        }
        if (((py == (top + 8.0)) || (py == (top + 9.0)))) {
            if ((ax <= (wf_face_half_w(py) - 1.5))) {
                col = c_hi;
            }
        }
        return vec4(col, 1.0);
    }

    // ===== crest: white bulging spill, then the dark overhang shadow =====
    if ((py == lip)) {
        float scallop = hash21(vec2((floor((((px.x - cx) + 40.0) / 2.0)) + 3.0), 2.0));
        return vec4((((scallop > 0.8)) ? (c_hi) : (c_foam)), 1.0);
    }
    if ((py == (lip + 1.0))) {
        vec3 col_2 = c_deep;
        float th = hash21(vec2((floor((((px.x - cx) + 40.0) / 3.0)) + 2.0), (floor((t * 6.0)) + 7.0)));
        if ((th > 0.62)) {
            col_2 = c_hi;
        }
        if ((th > 0.82)) {
            col_2 = c_foam;
        }
        if ((edge < 1.2)) {
            col_2 = c_abyss;
        }
        return vec4(col_2, 1.0);
    }
    if ((py == (lip + 2.0))) {
        vec3 col_3 = c_mid;
        if ((edge < 1.2)) {
            col_3 = c_abyss;
        }
        return vec4(col_3, 1.0);
    }

    // ===== falling sheet: the pool's water palette, streaming down =====
    // 1. Broad live streams: deep gaps -> turquoise body -> shoal fast threads -> crest tint.
    float fall = clamp(((py - lip) / max((bot - lip), 1.0)), 0.0, 1.0);
    int tone = 1;
    if ((fl < 0.30)) {
        tone = 0;
    } else if ((fl > 0.80)) {
        tone = 3;
    } else if ((fl > 0.56)) {
        tone = 2;
    }
    // 2. Toon wave steps of the falling water: wavy bright crest lines, a lifted lit face and a
    //    shaded trough that slide down the sheet like the pool's surface waves. Tone steps:
    //    0 = cerulean, 1 = turquoise, 2 = shoal, 3 = crest tint.
    float warp = ((2.6 * sin(((((px.x - cx) * 0.24) + (py * 0.05)) - (t * 3.0)))) + (1.2 * sin(((((px.x - cx) * 0.52) - (py * 0.10)) - (t * 4.2)))));

    float ph = ((((py - (t * 66.0)) + warp) + (fl * 6.0)) / 11.0);
    float fr = fract(ph);
    if (((fr < 0.14) && (fl > 0.28))) {
        tone = (((fl > 0.46)) ? (3) : (2));
    } else if ((fr < 0.34)) {
        tone = min((tone + 1), 3);
    } else if (((fr >= 0.64) && (fr < 0.86))) {
        tone = max((tone - 1), 0);
    }
    vec3 col_4 = c_shallow;
    if ((tone == 0)) {
        col_4 = c_mid;
    } else if ((tone == 2)) {
        col_4 = c_shoal;
    } else if ((tone == 3)) {
        col_4 = c_hi;
    }

    // 3. Lit rim on the left, shaded rim on the right (matches the top-left world light).
    if (((edge < 1.2) && (fall < 0.80))) {
        col_4 = (((dx < 0.0)) ? (c_hi) : (c_deep));
    } else if ((((edge < 2.2) && (fall < 0.80)) && (dx > 0.0))) {
        col_4 = mix(col_4, c_mid, 0.55);
    }
    // under-lip shadow
    if ((py <= (lip + 5.0))) {
        float shd = (((lip + 6.0) - (py + 0.5)) / 4.0);
        col_4 = mix(col_4, c_deep, clamp((shd * 0.5), 0.0, 0.55));
    }
    // 4. Whitewater builds at the foot in coherent lacy patches (shared lace field, same
    //    white core -> mint fringe language as the pool foam and beach breakers).
    float foot = smoothstep((bot - 13.0), (bot - 2.0), (py + (2.5 * sin((((px.x - cx) * 0.30) + (fl * 5.0))))));
    float aer = (foot * (0.55 + (0.45 * fl)));
    float foam_lace = smoothstep(0.36, 0.64, lace);
    float ff = (aer * (0.22 + (0.98 * foam_lace)));
    if ((ff > 0.42)) {
        col_4 = c_hi;
    }
    if ((ff > 0.60)) {
        col_4 = c_foam;
    }
    // ragged white foam lip right at the impact line
    float tf = (floor((t * 12.0)) / 12.0);
    if (((py >= bot) && (fl > 0.40))) {
        if ((hash21(vec2((floor((((px.x - cx) + 64.0) / 2.0)) + 8.0), (tf + 1.0))) > 0.30)) {
            col_4 = c_foam;
        }
    }
    // 5. Sparse fast droplet dashes sliding down the strongest streams (motion accent).
    float dxi = floor(px.x);
    float h0 = hash21(vec2(dxi, 17.0));
    if (((((h0 > 0.52) && (fl > 0.38)) && (py > (lip + 3.0))) && (py < (bot - 2.0)))) {
        float spd = (78.0 + (44.0 * hash21(vec2(dxi, 5.0))));
        float dph = (((py - (t * spd)) + (h0 * 23.0)) / 9.0);
        float dseg = floor(dph);
        float dsf = (dph - dseg);
        if (((hash21(vec2(dxi, (dseg + 3.0))) > 0.64) && (dsf < 0.30))) {
            col_4 = (((hash21(vec2(dxi, (dseg + 9.0))) > 0.75)) ? (c_foam) : (c_hi));
        }
    }
    return vec4(col_4, 1.0);
}

vec4 render_pixel(vec2 uv_in) {
    int view_w = int(u_ambient_and_grid.z);
    int view_h = int(u_ambient_and_grid.w);
    vec2 view_size = vec2(float(view_w), float(view_h));

    vec2 px = floor((uv_in * view_size));
    vec2 pos = (px + 0.5);
    vec2 snapped_uv = (pos / view_size);
    ivec2 px_i = clamp(ivec2(px), ivec2(0, 0), ivec2((view_w - 1), (view_h - 1)));

    float t = u_time_and_params.x;
    float qt = floor((t * 8.0));
    float y_scale = u_time_and_params.y;
    float caustics_strength = u_time_and_params.w;

    float shore_foam_base = u_visual_params.x;
    float crest_thresh = u_visual_params.y;
    float sparkle_thresh = u_visual_params.z;
    bool bayer_on = (u_visual_params.w > 0.5);

    float ambient_amp = u_ambient_and_grid.x;
    bool ambient_on = (u_ambient_and_grid.y > 0.5);

    vec4 m_exact = texelFetch(meta_tex, px_i, 0);
    bool is_solid = (m_exact.r > 0.5);

    int scene_mode = int(round(u_flow_params.x));
    bool is_world = (scene_mode == 6);
    // HDR highlight palette in fixed bloom scenes; non-clipped crisp aqua-white in open world
    // (`terrain` uses plain Camera2d without Bloom/Tonemapping, so >1.0 clips hues to flat white).
    float bloom_foam = ((is_world) ? (1.0) : (1.4));
    float bloom_crest = ((is_world) ? (1.0) : (1.2));
    float bloom_spark = ((is_world) ? (1.0) : (2.2));
    vec3 color_foam = (srgb_rgb(235.0, 253.0, 251.0) * bloom_foam);
    vec3 color_crest_hi = (srgb_rgb(198.0, 250.0, 244.0) * bloom_crest);
    vec3 color_sparkle = (srgb_rgb(255.0, 255.0, 255.0) * bloom_spark);
    // Open-world per-pixel water style from `flow_tex.a`:
    // 0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp.
    // Each style routes to the exact original per-scene shader branch below, so every
    // water body keeps its own palette, wave style, caustics, flora and reflections.
    int world_style = (-1);
    if (is_world) {
        vec4 wf = texelFetch(flow_tex, px_i, 0);
        world_style = int(round((wf.a * 5.0)));
    }
    bool is_cenote = ((scene_mode == 0) || (is_world && (world_style == 3)));
    bool is_river = ((scene_mode == 1) || (is_world && (world_style == 4)));
    bool is_beach = ((scene_mode == 2) || (is_world && (world_style == 1)));
    bool is_pond = ((scene_mode == 3) || (is_world && (world_style == 2)));
    bool is_swamp = ((scene_mode == 4) || (is_world && (world_style == 5)));
    bool is_ocean = ((scene_mode == 5) || (is_world && (world_style == 0)));
    vec2 wpos = (pos + u_world_origin.xy);
    vec2 wpx = (px + u_world_origin.xy);
    bool is_lily = (((!is_solid) && (m_exact.b > 0.93)) && (m_exact.b < 0.97));

    if (is_lily) {
        // Floating lily pads & lotus blossoms stay crisp above water in both scenes
        vec3 lily_rgb = texture(scene_tex, snapped_uv).rgb;
        return vec4(lily_rgb, 1.0);
    }

    if (is_solid) {
        if (is_world) {
            if ((m_exact.a > 0.5)) {
                // --------------------------------------------------------------
                // OPEN-WORLD BEACH SWASH + WET-SAND RESIDUE:
                // 1) Calm translucent mint-aqua water tongue laps UP the sand and drains
                //    back on the shared world-anchored `world_shore_lap` rhythm (no PDE
                //    waves: the ocean stays calm; Rust wetness uses the identical formula).
                // 2) Crisp, delicate scalloped foam lip (carved by `world_lace_px`,
                //    zero diagonal hatch streaks).
                // 3) Persistent glistening dark wet sand (`flow_tex.a`) with subtle
                //    damp sheen glints and a 4-neighbor landward dry-out rim.
                // --------------------------------------------------------------
                vec4 f_sand = texelFetch(flow_tex, px_i, 0);
                float wet_here = f_sand.a;
                float dist_up = (m_exact.b * 255.0);
                float tg = (floor((t * 8.0)) / 8.0);

                // Exact unit direction toward nearest water (packed in flow_tex.rg).
                vec2 raw_to_w = ((f_sand.rg * 2.0) - 1.0);
                vec2 to_w = vec2(1.0, 0.0);
                if ((length(raw_to_w) > 0.20)) {
                    to_w = normalize(raw_to_w);
                }

                // Calm world-anchored shore lap (shared bit-for-bit with `shore_lap` in
                // `src/smooth_terrain/water_world.rs`; no PDE wave energy involved).
                vec2 lap_res = world_shore_lap(wpos, t);
                float rise = lap_res.x;
                float lobe = lap_res.y;
                float rm = (2.0 + (8.5 * lobe));
                float reach = (1.0 + ((rm - 1.0) * rise));
                float edge_wob = ((vnoise((wpos * 0.14)) - 0.5) * 1.4);
                float d_eff = (dist_up + edge_wob);
                float lace = beach_lace(world_lace_px((wpx - (to_w * (t * 2.5)))), tg);

                // A. Active swash water sheet gliding up over the sand (only while surging).
                if ((((rise > 0.28) && (d_eff <= reach)) && (dist_up <= 12.0))) {
                    float edge_dist = (reach - d_eff);
                    float t_in = clamp((edge_dist / max(reach, 1.0)), 0.0, 1.0);
                    bool advancing = (rise > 0.52);
                    vec3 foam_hi = srgb_rgb(242.0, 253.0, 251.0);
                    vec3 foam_mid = srgb_rgb(196.0, 244.0, 242.0);
                    vec3 sheet_tip = srgb_rgb(174.0, 236.0, 228.0);
                    vec3 sheet_body = mix(srgb_rgb(108.0, 218.0, 208.0), ocean_palette(0), 0.48);

                    // Crisp delicate lacy leading lip (never a solid thick ribbon or hatch lines).
                    if ((edge_dist < 1.5)) {
                        float lip_thr = ((advancing) ? (0.42) : (0.58));
                        if ((lace > lip_thr)) {
                            return vec4((((advancing && (edge_dist < 1.0))) ? (foam_hi) : (foam_mid)), 0.88);
                        }
                        return vec4(sheet_tip, 0.50);
                    }
                    // Trailing broken lace right behind the advancing lip.
                    if (((edge_dist < 3.4) && (lace > ((advancing) ? (0.60) : (0.72))))) {
                        return vec4(foam_mid, ((advancing) ? (0.68) : (0.42)));
                    }
                    // Clear translucent aqua water tongue deepening smoothly toward the waterline.
                    vec3 s_col = mix(sheet_tip, sheet_body, smoothstep(0.08, 0.58, t_in));
                    float s_alpha = mix(0.42, 0.82, smoothstep(0.0, 0.65, t_in));
                    return vec4(s_col, s_alpha);
                }

                // B. Persistent glistening wet-sand residue left behind the retreating swash.
                if ((wet_here <= 0.04)) {
                    return vec4(0.0, 0.0, 0.0, 0.0);
                }
                float d_here = m_exact.b;
                float wet_mix = 0.14;
                if ((wet_here > 0.72)) {
                    wet_mix = 0.44;
                } else if ((wet_here > 0.46)) {
                    wet_mix = 0.33;
                } else if ((wet_here > 0.22)) {
                    wet_mix = 0.23;
                }
                ivec2 pn = clamp((px_i + ivec2(0, (-1))), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
                ivec2 ps = clamp((px_i + ivec2(0, 1)), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
                ivec2 pw = clamp((px_i + ivec2((-1), 0)), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
                ivec2 pe = clamp((px_i + ivec2(1, 0)), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
                bool land_dry = (((((texelFetch(meta_tex, pn, 0).b >= d_here) && (texelFetch(flow_tex, pn, 0).a <= 0.04)) || ((texelFetch(meta_tex, ps, 0).b >= d_here) && (texelFetch(flow_tex, ps, 0).a <= 0.04))) || ((texelFetch(meta_tex, pw, 0).b >= d_here) && (texelFetch(flow_tex, pw, 0).a <= 0.04))) || ((texelFetch(meta_tex, pe, 0).b >= d_here) && (texelFetch(flow_tex, pe, 0).a <= 0.04)));

                vec3 wet_tint = srgb_rgb(108.0, 84.0, 58.0);
                vec3 rim_tint = srgb_rgb(142.0, 114.0, 80.0);
                // Delicate stranded foam specks at the retreating high-water mark.
                if (((land_dry && (wet_here > 0.22)) && (lace > 0.66))) {
                    return vec4(srgb_rgb(228.0, 248.0, 246.0), 0.50);
                }
                if (land_dry) {
                    return vec4(rim_tint, 0.26);
                }
                // Subtle cool sky-sheen glints on freshly soaked wet sand.
                if ((wet_here > 0.72)) {
                    float sg = hash21((wpx + vec2((floor((t * 6.0)) * 1.7), 3.3)));
                    if ((sg > 0.986)) {
                        return vec4(srgb_rgb(224.0, 244.0, 244.0), 0.42);
                    }
                }
                return vec4(wet_tint, wet_mix);
            }
            // Open-world overlay: terrain tiles & sprites draw beneath; solid land stays
            // transparent so cliffs, grass, sand, props and the explorer show through.
            return vec4(0.0, 0.0, 0.0, 0.0);
        }
        vec3 rgb = texture(scene_tex, snapped_uv).rgb;

        if (is_cenote) {
            vec4 wf_2 = cenote_waterfall_box(pos, px, t);
            if ((wf_2.a > 0.5)) {
                rgb = wf_2.rgb;
            }
        }

        if ((m_exact.b > 0.88)) {
            if (is_beach) {
                // Swash driven by the LIVE wave field: the run-up reads the PDE height + foam
                // just off the beach, so real waves chase up the sand, surge with the sets and
                // drain back; the persistent wetness field keeps the covered sand dark and
                // damp after the backwash, drying out slowly with stranded high-water lace.
                float tg_2 = (floor((t * 8.0)) / 8.0);
                float shore_y = beach_shore_y_wgsl(pos.x);
                float dist_up_2 = max((shore_y - pos.y), 0.0);
                vec2 sp_uv = (vec2(pos.x, (shore_y + 3.0)) / view_size);
                vec4 probe = texture(sim_tex, sp_uv);
                float sp_h = ((probe.r - 0.5) * 3.0);
                float sp_f = probe.a;
                float sp_dy = ((probe.b - 0.5) / 0.45);
                float rise_2 = clamp(((0.20 + (2.0 * sp_h)) + (0.55 * sp_f)), 0.0, 1.0);
                float lobe_2 = clamp((((0.60 + (0.26 * sin(((pos.x * 0.026) + 1.9)))) + (0.15 * sin(((pos.x * 0.057) - 0.4)))) + (0.24 * (vnoise(vec2((pos.x * 0.033), 6.3)) - 0.5))), 0.28, 1.0);

                float in_cove = (smoothstep(338.0, 354.0, pos.x) * (1.0 - smoothstep(436.0, 452.0, pos.x)));

                float calm = (1.0 - (0.58 * in_cove));
                float rm_2 = (2.5 + ((16.0 * lobe_2) * calm));
                float reach_2 = (2.0 + ((rm_2 - 2.0) * rise_2));
                // Shoreward water slope at the probe: > 0 while a crest is still pushing in,
                // < 0 once the backwash has taken over the waterline.
                bool adv = ((rise_2 > 0.45) && (sp_dy > (-0.018)));
                bool recede = ((sp_dy < (-0.018)) && (rise_2 > 0.12));
                float surge = smoothstep(0.35, 0.92, rise_2);
                float edge = (reach_2 - dist_up_2);
                float lace_2 = beach_lace(px, tg_2);
                vec3 foam_hi_2 = (srgb_rgb(248.0, 253.0, 251.0) * 1.5);
                vec3 foam_mid_2 = (srgb_rgb(208.0, 244.0, 244.0) * 1.2);
                vec3 wet_tint_2 = srgb_rgb(112.0, 86.0, 60.0);
                vec3 dry_tint = srgb_rgb(150.0, 118.0, 82.0);
                bool sheet = (dist_up_2 <= reach_2);

                // 1. Persistent swash-soaked sand: the live wetness field (flow_tex alpha,
                //    advanced every sim tick) remembers how far the water reached, so sand
                //    stays dark and damp after the backwash drains and dries back out step
                //    by step (three crisp tones, no smooth alpha slide).
                float wet_here_2 = texelFetch(flow_tex, px_i, 0).a;
                ivec2 above_i = ivec2(px_i.x, max((px_i.y - 1), 0));
                float wet_above = texelFetch(flow_tex, above_i, 0).a;
                float wet_mix_2 = 0.0;
                if ((wet_here_2 > 0.66)) {
                    wet_mix_2 = 0.56;
                } else if ((wet_here_2 > 0.33)) {
                    wet_mix_2 = 0.36;
                } else if ((wet_here_2 > 0.03)) {
                    wet_mix_2 = 0.18;
                }
                if ((wet_mix_2 > 0.0)) {
                    rgb = mix(rgb, wet_tint_2, wet_mix_2);
                }
                // Pale dry-out rim along the outermost still-damp row.
                bool wet_rim = ((wet_here_2 > 0.03) && (wet_above <= 0.03));
                if (wet_rim) {
                    rgb = mix(rgb, dry_tint, 0.20);
                }
                // 2. Swash sheet: the same toon palette as the surf — a pale thin film at the
                //    leading edge, the film body a step deeper, slightly deeper water behind
                //    it — and the thinnest front frays into lace holes where it runs out.
                float lipn = vnoise(vec2(((pos.x * 0.17) + 3.0), (1.7 + (floor((tg_2 * 10.0)) * 0.37))));
                float lipw = ((0.8 + (0.7 * lipn)) + (0.5 * surge));
                vec3 film_hi = ocean_shoal_hi();
                vec3 film_mid = ocean_lit(0);
                vec3 film_lo = mix(ocean_palette(0), ocean_palette(1), 0.35);
                if (sheet) {
                    vec3 film = mix(rgb, film_mid, 0.84);
                    if ((edge > 4.4)) {
                        film = mix(rgb, film_lo, 0.88);
                    } else if ((edge < 1.8)) {
                        film = mix(rgb, film_hi, 0.78);
                    }
                    // Frayed front: the thinnest 1-2 px breaks into lace holes over the sand.
                    if ((!((edge <= 1.2) && (lace_2 < 0.40)))) {
                        rgb = film;
                    }
                    // 2b. One broken foam thread races up the sheet behind a strong surge.
                    if (((adv && (surge > 0.2)) && (edge > (lipw + 0.8)))) {
                        float rl = abs((edge - ((lipw + 1.8) + (0.7 * sin(((pos.x * 0.11) + (tg_2 * 2.0)))))));
                        if (((rl < 0.55) && (lace_2 > 0.52))) {
                            rgb = foam_mid_2;
                        }
                    }
                }
                // 3. Thin lacy foam lip (same language as the breaking crest foam): a ragged
                //    white leading line, one mint fringe pixel behind it, sparse foam flecks
                //    riding the sheet, and a dotted fringe when the backwash takes over.
                if (sheet) {
                    if (((edge <= lipw) && (lace_2 > 0.32))) {
                        rgb = foam_hi_2;
                    } else if (((edge <= (lipw + 1.2)) && (lace_2 > 0.48))) {
                        rgb = foam_mid_2;
                    }
                    if ((((edge > (lipw + 1.2)) && (edge < (lipw + 6.0))) && (lace_2 > 0.82))) {
                        rgb = foam_mid_2;
                    }
                    if (((recede && (edge <= 1.8)) && (lace_2 > 0.58))) {
                        rgb = foam_mid_2;
                    }
                }
                // 4. Stranded high-water lace left behind as the backwash drains.
                if ((((wet_rim && (dist_up_2 > (reach_2 + 0.6))) && (rise_2 < 0.42)) && (lace_2 > 0.62))) {
                    rgb = foam_mid_2;
                }
            } else {
                vec4 sim_s = texture(sim_tex, snapped_uv);
                float h_here = ((sim_s.r - 0.5) * 3.0);
                float lap = step(0.18, h_here);
                vec3 lap_foam = ((is_swamp) ? (srgb_rgb(232.0, 228.0, 176.0)) : (color_foam));
                rgb = (((lap > 0.5)) ? (lap_foam) : (rgb));
            }
        }

        if ((is_beach && (m_exact.b <= 0.88))) {
            // Animated whitewater splash tongues climbing UP the seaward face of surf boulders!
            vec2 r_fx = eval_boulder_smash_on_rock(pos, t);
            if ((r_fx.y > 0.02)) {
                rgb = mix(rgb, srgb_rgb(28.0, 38.0, 48.0), (r_fx.y * 0.36));
            }
            if ((r_fx.x > 0.8)) {
                rgb = (srgb_rgb(248.0, 254.0, 255.0) * 1.5);
            } else if ((r_fx.x > 0.3)) {
                rgb = srgb_rgb(198.0, 240.0, 246.0);
            }
        }

        return vec4(rgb, 1.0);
    }

    float depth_raw = clamp(m_exact.g, 0.01, 1.0);
    // Open-world depth comes from the coarse macro hydrology grid (40 px cells). Smooth it
    // with a water-only 13-tap disc blur and compute the smooth offshore gradient vector
    // `offshore_dir` so ocean/beach waves light and break toward ANY shoreline angle.
    float depth = depth_raw;
    vec2 offshore_dir = vec2(0.0, 1.0);
    if (is_world) {
        float d_sum = (depth_raw * 2.0);
        float d_cnt = 2.0;
        vec2 g_acc = vec2(0.0, 0.0);
        // Inner 4 cardinal taps (±6 px) + outer 8 ring taps (±12 px)
        for (int oy = (-1); (oy <= 1); oy = (oy + 1)) {
            for (int ox = (-1); (ox <= 1); ox = (ox + 1)) {
                if (((ox == 0) && (oy == 0))) {
                    continue;
                }
                ivec2 off_o = ivec2((ox * 12), (oy * 12));
                ivec2 sp_o = clamp((px_i + off_o), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
                vec4 sm_o = texelFetch(meta_tex, sp_o, 0);
                if ((sm_o.r <= 0.5)) {
                    d_sum += sm_o.g;
                    d_cnt += 1.0;
                    g_acc += (vec2(float(ox), float(oy)) * sm_o.g);
                }
            }
        }
        for (int k = 0; (k < 4); k = (k + 1)) {
            ivec2 dir_k = ivec2(6, 0);
            if ((k == 1)) {
                dir_k = ivec2((-6), 0);
            } else if ((k == 2)) {
                dir_k = ivec2(0, 6);
            } else if ((k == 3)) {
                dir_k = ivec2(0, (-6));
            }
            ivec2 sp_i = clamp((px_i + dir_k), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
            vec4 sm_i = texelFetch(meta_tex, sp_i, 0);
            if ((sm_i.r <= 0.5)) {
                d_sum += (sm_i.g * 1.5);
                d_cnt += 1.5;
                g_acc += (vec2(float(dir_k.x), float(dir_k.y)) * (sm_i.g / 6.0));
            }
        }
        float d_smooth = (d_sum / max(d_cnt, 1.0));
        // Preserve the true shallow gradient right at the waterline (where water-only blur
        // only averages deeper offshore taps and would otherwise push band 0 / foam away).
        float d_blend = mix(depth_raw, d_smooth, smoothstep(0.03, 0.18, depth_raw));
        float d_wob = (((vnoise((wpos * 0.018)) - 0.5) * 0.036) + ((vnoise(((wpos * 0.048) + vec2(3.1, 7.7))) - 0.5) * 0.018));

        depth = clamp((d_blend + d_wob), 0.01, 1.0);
        float gl = length(g_acc);
        if ((gl > 0.02)) {
            offshore_dir = (g_acc / gl);
        }
    }
    // Open-world shoreline blend: water pixels carry their fade alpha in meta.a (1 = opaque
    // over the terrain's static water, 0..1 = the wavy expanded edge blending onto sand/bank).
    float world_alpha = ((is_world) ? (m_exact.a) : (1.0));
    // Open-world estuary / river-mouth blend packed in `meta.b` (0..230 → 0..0.90) for
    // water pixels (fixed scenes keep 0 and never use the world overlay path).
    float world_estuary = ((is_world) ? (clamp((m_exact.b * (255.0 / 230.0)), 0.0, 1.0)) : (0.0));
    // The Pond scene's baked static shadow flag is superseded by the real-time height-field
    // shadows drawn by `world_shader.wesl` while the world-FX overlay is active (`sky_rot.z`).
    // With FX toggled off, or in the original scenes, the baked shadows remain in charge.
    bool world_fx_on = (u_sky_rot.z > 0.5);
    float shadow_hit = ((world_fx_on) ? (0.0) : (step(0.28, m_exact.a)));

    vec4 sim_s_2 = texture(sim_tex, snapped_uv);
    float phys_h = ((sim_s_2.r - 0.5) * 3.0);
    float dh_dx = ((sim_s_2.g - 0.5) / 0.45);
    float dh_dy = ((sim_s_2.b - 0.5) / 0.45);
    float foam_val = sim_s_2.a;

    // ============================================================================
    // OPEN-WORLD WATER REVAMP (scene_mode 6) — ONE unified painterly model for all
    // six water styles (Sea of Stars / Eastward look):
    //   1. Clean 5-band depth palette per style (organic world-anchored band wobble)
    //   2. Subtle calm sky sheen (zero generated ocean waves)
    //   3. Refracted bed in clear shallows
    //   4. Crisp 2-layer cellular caustics in clear inland water only
    //      (ponds, cenotes, river shelves, swamp margins; never ocean/beach)
    //   5. Calm surface shimmer + sparse crisp ripple dashes; rivers add
    //      downstream-advected flowstreams and soft foam heads
    //   6. Thin lacy breathing shoreline foam rim (all styles)
    //   7. Estuary / river-mouth plume, ragged front and foam heads
    //   8. Character reflection + crisp broken wading ring
    // ============================================================================
    if (is_world) {
        int style = world_style;
        bool is_flow = (style == 4);
        bool is_sea = ((style == 0) || (style == 1));
        bool is_lake = ((style == 2) || (style == 3));
        bool is_cenote_s = (style == 3);
        bool is_swamp_s = (style == 5);
        vec2 view_size_w = vec2(float(view_w), float(view_h));

        // ---- River current / estuary flow vector from flow_tex ----
        vec4 f_tex = texelFetch(flow_tex, px_i, 0);
        vec2 fraw = vec2(((f_tex.r * 2.0) - 1.0), ((f_tex.g * 2.0) - 1.0));
        float flen = length(fraw);
        float fspd = f_tex.b;
        vec2 fdir = (((flen > 0.08)) ? ((fraw / max(flen, 0.0001))) : (vec2(0.0, 1.0)));
        bool flow_on = (is_flow && (flen > 0.08));

        // ---- Calm surface shimmer (sub-pixel, advected downstream in rivers) ----
        vec2 surf_off = world_shimmer_offset(wpos, t, fdir, fspd, (is_flow && flow_on));
        float shim_x = (dh_dx + (surf_off.x * 0.55));
        float shim_y = (dh_dy + (surf_off.y * 0.55));

        // ---- 1. Depth bands & style palette ----
        float band_wob = (((vnoise(((wpos * 0.022) + vec2((t * 0.03), ((-t) * 0.024)))) - 0.5) * 0.030) + ((vnoise(((wpos * 0.065) + vec2(3.7, 1.9))) - 0.5) * 0.012));

        float d_band = clamp((depth + band_wob), 0.0, 1.0);
        float t0 = 0.14;
        float t1 = 0.32;
        float t2 = 0.54;
        float t3 = 0.76;
        if (is_lake) {
            t0 = 0.16;
            t1 = 0.35;
            t2 = 0.56;
            t3 = 0.77;
        } else if (is_flow) {
            t0 = 0.15;
            t1 = 0.34;
            t2 = 0.55;
            t3 = 0.76;
        } else if (is_swamp_s) {
            t0 = 0.07;
            t1 = 0.17;
            t2 = 0.29;
            t3 = 0.46;
        }
        int band = 0;
        if ((d_band >= t0)) {
            band = 1;
        }
        if ((d_band >= t1)) {
            band = 2;
        }
        if ((d_band >= t2)) {
            band = 3;
        }
        if ((d_band >= t3)) {
            band = 4;
        }
        vec3 col = world_style_palette(style, band);
        col = world_depth_grade(col, depth);

        // Painterly crisp band contours: subtle 1px lighter rim on the deep side of each step.
        float edge_d = min(min(abs((d_band - t0)), abs((d_band - t1))), min(abs((d_band - t2)), abs((d_band - t3))));
        float band_edge = ((1.0 - smoothstep(0.0, 0.010, edge_d)) * step((t0 * 0.7), d_band));
        vec3 edge_col = mix(col, srgb_rgb(190.0, 244.0, 236.0), 0.14);
        col = mix(col, edge_col, (band_edge * (((is_sea || is_lake)) ? (0.26) : (0.16))));

        // ---- 2. Calm sky sheen ----
        col = sky_reflect(col, pos, depth, (shim_x * 0.6), (shim_y * 0.6), t, y_scale, view_size_w);

        // ---- 3. Beer-Lambert per-channel absorption + pre-absorption inland caustics ----
        vec2 bed_flow = ((flow_on) ? (fdir) : (vec2(1.0, 0.0)));
        vec3 bed_tint = vec3(0.42, 0.84, 0.92);
        if (is_lake) {
            bed_tint = vec3(0.46, 0.86, 0.94);
        } else if (is_cenote_s) {
            bed_tint = vec3(0.40, 0.84, 0.94);
        } else if (is_flow) {
            bed_tint = vec3(0.44, 0.86, 0.90);
        } else if (is_swamp_s) {
            bed_tint = vec3(0.68, 0.82, 0.66);
        }
        vec4 bed = sample_water_bed(px_i, shim_x, shim_y, depth, shadow_hit, t, view_size_w, bed_flow, bed_tint);

        vec3 bed_lit = bed.rgb;
        if ((((!is_sea) && (caustics_strength > 0.01)) && (shadow_hit < 0.5))) {
            vec2 c_p = ((flow_on) ? ((wpos - (fdir * (t * (12.0 + (16.0 * fspd)))))) : (wpos));
            float c_seed = 1.3;
            if (is_cenote_s) {
                c_seed = 5.3;
            } else if (is_flow) {
                c_seed = 2.7;
            } else if (is_swamp_s) {
                c_seed = 7.1;
            }
            float cw = world_caustic_web(c_p, t, c_seed, y_scale);
            float c_dmax = 0.36;
            float c_gain = 0.28;
            if (is_cenote_s) {
                c_dmax = 0.44;
                c_gain = 0.38;
            } else if (is_flow) {
                c_dmax = 0.32;
                c_gain = 0.22;
            } else if (is_swamp_s) {
                c_dmax = 0.18;
                c_gain = 0.12;
            }
            float c_fade = ((1.0 - smoothstep((c_dmax * 0.58), c_dmax, depth)) * smoothstep(0.03, 0.08, depth));
            // Keep only crisp intersecting lines; apply pre-absorption so deep water never glows cyan.
            float c_sharp = smoothstep(0.56, 0.86, cw);
            float c_amt = (((c_sharp * c_fade) * c_gain) * clamp(caustics_strength, 0.0, 1.0));
            if ((c_amt > 0.01)) {
                vec3 c_hi = ((is_swamp_s) ? (srgb_rgb(152.0, 196.0, 148.0)) : (srgb_rgb(206.0, 248.0, 238.0)));

                bed_lit = mix(bed_lit, ((bed_lit * 0.65) + (c_hi * 0.65)), clamp(c_amt, 0.0, 0.52));
            }
        }
        // Per-channel extinction (red dies first, blue survives deepest) -> glassy jewel-toned shallows.
        float L_opt = (pow(clamp(depth, 0.0, 1.0), 1.1) * ((is_swamp_s) ? (2.15) : (1.45)));
        vec3 sigma_clear = vec3(2.20, 0.65, 0.28);
        vec3 sigma_est = vec3(0.95, 0.78, 0.55);
        vec3 sigma_w = mix(sigma_clear, sigma_est, clamp((world_estuary + ((is_swamp_s) ? (0.65) : (0.0))), 0.0, 1.0));
        vec3 T_abs = exp(((-sigma_w) * L_opt));
        vec3 absorbed = ((bed_lit * T_abs) + (col * (1.0 - T_abs)));
        if (is_swamp_s) {
            float sw_fade = (1.0 - smoothstep(0.08, 0.24, depth));
            col = mix(col, absorbed, (bed.a * clamp((sw_fade * 0.85), 0.0, 0.78)));
        } else {
            col = mix(col, absorbed, (bed.a * 0.88));
        }

        // ---- 5. Calm surface life ----
        vec2 shim_p = ((flow_on) ? ((wpos - (fdir * (t * (12.0 + (12.0 * fspd)))))) : ((wpos + vec2((t * 3.0), (t * 1.2)))));

        float sh1 = vnoise(((shim_p * 0.075) + vec2(1.7, 4.3)));
        float sh2 = vnoise(((shim_p * 0.165) + vec2(8.1, 2.9)));
        float shimmer = (((sh1 - 0.5) * 0.70) + ((sh2 - 0.5) * 0.40));
        col = (col * (1.0 + (shimmer * ((is_swamp_s) ? (0.038) : (0.065)))));

        // Sparse crisp calm ripple tips (short row-locked dashes).
        if (((depth > 0.07) && (!is_swamp_s))) {
            float dash = world_ripple_dash(wpos, t, fdir, fspd, flow_on, 1.9);
            if ((dash > 0.5)) {
                vec3 ripple_c = mix(world_style_palette(style, band), srgb_rgb(214.0, 252.0, 244.0), (((band <= 1)) ? (0.55) : (0.38)));

                col = mix(col, ripple_c, ((is_flow) ? (0.24) : (0.28)));
            }
        }

        // River directional flowstreams + soft foam heads (world-advected along fdir).
        if (flow_on) {
            vec2 fs_a = world_flowstream_dir(wpos, fdir, t, fspd, 3.7);
            vec2 fs_b = world_flowstream_dir(wpos, fdir, ((t * 0.85) + 1.7), fspd, 9.1);
            float fg = smoothstep(0.10, 0.32, fspd);
            vec3 s_base = world_style_palette(style, max((band - 1), 0));
            if ((fs_a.x > 0.05)) {
                vec3 s_col_2 = mix(s_base, srgb_rgb(198.0, 246.0, 236.0), 0.45);
                col = mix(col, s_col_2, clamp(((fs_a.x * 0.52) * fg), 0.0, 0.58));
            }
            if ((fs_b.x > 0.05)) {
                vec3 s_col2 = mix(s_base, srgb_rgb(176.0, 236.0, 224.0), 0.35);
                col = mix(col, s_col2, clamp(((fs_b.x * 0.34) * fg), 0.0, 0.40));
            }
            if (((fs_a.y > 0.20) && (fspd > 0.42))) {
                col = mix(col, srgb_rgb(204.0, 246.0, 238.0), clamp(((fs_a.y * 0.42) * fg), 0.0, 0.50));
            }
        }

        // Sunlit glints: sparse warm dashes drifting with the current + rare 1px twinkles.
        float tw = (floor((t * 12.0)) / 12.0);
        float tq7 = floor((t * 7.0));
        if (((!is_swamp_s) && (band >= 2))) {
            vec2 lf_q = ((flow_on) ? ((wpos - (fdir * (t * 10.0)))) : (wpos));
            float lf = (((lf_q.y + (1.8 * sin(((lf_q.x * 0.021) + 1.0)))) + (tw * 1.4)) / 34.0);
            float lane = floor(lf);
            float lpos = ((lf - lane) * 34.0);
            if ((abs((lpos - 3.0)) < 0.55)) {
                float alloc = hash21(vec2(lane, 93.0));
                float sf = (((lf_q.x + (alloc * 40.0)) + (tw * 3.5)) / 8.0);
                float seg = floor(sf);
                float sfr = (sf - seg);
                float shh = hash21((vec2(seg, lane) + vec2(94.0, 0.0)));
                if (((((shh > 0.66) && (fract(((t / 0.90) + (shh * 7.0))) < 0.36)) && (sfr > 0.25)) && (sfr < 0.75))) {
                    col = mix(col, srgb_rgb(255.0, 246.0, 206.0), 0.85);
                }
            }
            float twk = hash21((wpx + vec2(95.0, 31.0)));
            float bl = hash21(((wpx + vec2(95.0, 31.0)) + vec2((tq7 * 13.0), (tq7 * 17.0))));
            if (((twk > 0.9972) && (bl > 0.58))) {
                col = srgb_rgb(232.0, 250.0, 244.0);
            }
        }

        // Swamp duckweed / algae mats baked into flow_tex (R=density, G=highlight, B=algae).
        if (is_swamp_s) {
            vec3 duck_sun = srgb_rgb(206.0, 224.0, 128.0);
            vec3 duck_hi = srgb_rgb(170.0, 198.0, 102.0);
            vec3 duck_mid = srgb_rgb(128.0, 162.0, 82.0);
            vec3 duck_shad = srgb_rgb(82.0, 114.0, 64.0);
            vec3 duck_deep = srgb_rgb(56.0, 84.0, 56.0);
            vec3 algae_col = srgb_rgb(98.0, 128.0, 78.0);
            ivec2 veg_off = ivec2(int(round((shim_x * 0.6))), int(round((shim_y * 0.6))));
            ivec2 v_px = clamp((px_i + veg_off), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
            vec4 veg = texelFetch(flow_tex, v_px, 0);
            // Wading / swimming parts the duckweed mat around the explorer's feet so the
            // scum ring reads over open blackwater instead of drawing on top of the mat.
            bool char_in_w = ((u_char_info.z > 0.5) && (u_char_anim.z < 1.5));
            vec2 char_w = (vec2(u_char_info.x, (u_char_info.y + (u_char_anim.z * 0.35))) + u_world_origin.xy);

            float cdk = clamp((u_char_anim.w / 0.36), 0.0, 1.0);
            float part_rx = (((u_char_anim.w > 0.36)) ? (10.4) : (mix(7.2, 8.8, cdk)));
            float part_ry = (part_rx * 0.42);
            float pdx = (((wpx.x + 0.5) - char_w.x) / part_rx);
            float pdy = (((wpx.y + 0.5) - char_w.y) / part_ry);
            bool scum_parted = (char_in_w && (((pdx * pdx) + (pdy * pdy)) < 1.0));
            if (((!scum_parted) && (veg.b > 0.24))) {
                col = mix(col, algae_col, (((veg.b > 0.55)) ? (0.40) : (0.20)));
            }
            if (((!scum_parted) && (veg.r > 0.22))) {
                vec2 v_world = (vec2(v_px) + u_world_origin.xy);
                float spk = hash21(v_world);
                float cell2 = hash21((floor((v_world * 0.5)) + vec2(3.1, 7.7)));
                if ((veg.r > 0.30)) {
                    vec3 dcol = duck_shad;
                    if ((veg.r > 0.78)) {
                        dcol = duck_hi;
                    } else if ((veg.r > 0.52)) {
                        dcol = duck_mid;
                    } else if ((veg.r > 0.40)) {
                        dcol = duck_shad;
                    } else {
                        dcol = duck_deep;
                    }
                    if (((veg.g > 0.66) && (cell2 > 0.30))) {
                        dcol = duck_hi;
                    }
                    if (((veg.g > 0.84) && (cell2 > 0.42))) {
                        dcol = duck_sun;
                    }
                    if ((!((cell2 < 0.10) && (veg.r < 0.70)))) {
                        if ((cell2 > 0.96)) {
                            dcol = duck_sun;
                        } else if (((cell2 > 0.90) && (veg.r > 0.45))) {
                            dcol = duck_hi;
                        }
                        col = dcol;
                    }
                } else if ((spk > 0.35)) {
                    col = (((spk > 0.62)) ? (duck_mid) : (duck_shad));
                }
            }
        }

        // Shared world-anchored lacy foam pattern (8 FPS; shoreline rim + splash breakup).
        float tg_3 = (floor((t * 8.0)) / 8.0);
        float lace_3 = beach_lace(world_lace_px(wpx), tg_3);

        // Local splash froth + subtle local ripple highlight from the PDE (walk-in, hop and
        // cliff-drop landings only — no ocean swell is ever injected). Entry bursts seed
        // foam around 0.2–0.34 and height ~1.3, so these thresholds catch them crisply.
        if ((foam_val > 0.08)) {
            vec3 splash_c = (((foam_val > 0.48)) ? (srgb_rgb(246.0, 254.0, 253.0)) : (srgb_rgb(206.0, 242.0, 240.0)));

            float splash_amt = (smoothstep(0.08, 0.42, foam_val) * (((lace_3 > 0.30)) ? (1.0) : (0.58)));

            col = mix(col, splash_c, (splash_amt * 0.86));
        }
        if ((!is_swamp_s)) {
            float local_rip = smoothstep(0.10, 0.36, abs(phys_h));
            if ((local_rip > 0.01)) {
                col = mix(col, srgb_rgb(188.0, 246.0, 240.0), (local_rip * 0.26));
            }
        }

        // ---- 6b. Rippled shoreline bank/cliff + planar rock/tree/player reflections ----
        // Stepped integer virtual-pixel X-only row shear (coherent per row, zero sandy static).
        float t_refl = (floor((t * 8.0)) / 8.0);
        float refl_freq = ((is_flow) ? (0.52) : (0.42));
        float refl_speed = ((is_flow) ? (3.2) : (2.2));
        float refl_amp = ((is_flow) ? (1.4) : (1.0));
        float shear_raw = ((sin((((px.y * refl_freq) + (t_refl * refl_speed)) + (wpos.x * 0.025))) * refl_amp) + (dh_dx * 2.0));

        float refl_wx = clamp(round(shear_raw), (-2.0), 2.0);
        float refl_wy = 0.0;
        vec3 bank_tint = ((is_swamp_s) ? (mix(world_style_palette(style, 1), vec3(0.84, 0.94, 0.78), 0.34)) : (mix(world_style_palette(style, 2), vec3(1.0), 0.36)));

        // Subtle cool water tint for mirrored sprite/rock silhouettes (darken & tint ~25% toward water).
        vec3 sil_tint = ((is_swamp_s) ? (vec3(0.80, 0.88, 0.74)) : (vec3(0.70, 0.84, 0.96)));

        // Art-directed Fresnel (row-varying grazing angle gives far mirror / near clarity).
        float refl_elev = mix(0.66, 1.25, clamp(uv_in.y, 0.0, 1.0));
        float refl_ndv = clamp(sin(refl_elev), 0.0, 1.0);
        float refl_fresnel = clamp((0.24 + (1.8 * pow((1.0 - refl_ndv), 2.0))), 0.24, 0.78);
        float refl_slice = (0.86 + (0.14 * sin(((px.y * 1.35) + (t_refl * 3.0)))));

        // Shoreline bank/cliff silhouette mirror: scan north for the nearest solid land row.
        int shore_d = 0;
        for (int sd = 1; (sd <= 28); sd = (sd + 1)) {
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
            // Attenuate shear near waterline so bank reflections stay anchored to the shore!
            float shore_shear = round((refl_wx * clamp((float(shore_d) / 6.0), 0.0, 1.0)));
            int mir_y = (px_i.y - (shore_d * 2));
            int mir_x = (px_i.x + int(shore_shear));
            if (((((mir_x >= 0) && (mir_x < view_w)) && (mir_y >= 0)) && (mir_y < view_h))) {
                vec4 mir_m = texelFetch(meta_tex, ivec2(mir_x, mir_y), 0);
                if ((mir_m.r > 0.5)) {
                    vec3 s_rgb = (texelFetch(scene_tex, ivec2(mir_x, mir_y), 0).rgb * bank_tint);
                    float s_fade = ((((1.0 - (float(shore_d) / 29.0)) * 0.44) * refl_slice) * (0.65 + (0.35 * refl_fresnel)));
                    col = mix(col, s_rgb, clamp(s_fade, 0.0, 0.48));
                }
            }
        }

        // Real planar silhouette reflections of water rocks, shore stones, boulders, trees,
        // reeds, bushes, flowers, glowcaps, and the explorer (sampled from `cloud_tex`).
        vec2 refl_uv = clamp((uv_in + vec2((refl_wx / view_size_w.x), (refl_wy / view_size_w.y))), vec2(0.0), vec2(1.0));

        vec4 r_samp = texture(cloud_tex, refl_uv);
        if ((r_samp.a > 0.02)) {
            vec3 sil_col = mix(((r_samp.rgb * sil_tint) * 0.78), world_style_palette(style, max(band, 1)), 0.22);
            float sil_alpha = clamp((((r_samp.a * ((is_flow) ? (0.52) : (0.68))) * refl_slice) * (0.72 + (0.28 * refl_fresnel))), 0.0, 0.72);
            col = mix(col, sil_col, sil_alpha);
        }

        // ---- 6. Crisp 6-fps SDF-style shoreline foam rim + 1px dark waterline contact ----
        float t_foam = (floor((t * 6.0)) / 6.0);
        float shore_breath = (0.5 + (0.5 * sin(((t_foam * 1.25) + (4.8 * vnoise((wpos * 0.032)))))));
        float shore_reach = (((0.013 + (0.009 * shore_breath)) * (1.0 - (0.22 * world_estuary))) * ((is_swamp_s) ? (0.72) : (1.0)));

        bool in_shore_rim = ((depth_raw < shore_reach) && (lace_3 > mix(0.38, 0.62, clamp((depth_raw / shore_reach), 0.0, 1.0))));

        bool in_shore_outer = ((((depth_raw >= shore_reach) && (depth_raw < (shore_reach * 1.38))) && (shore_breath > 0.58)) && (lace_3 > 0.72));

        vec3 foam_mid_3 = mix(srgb_rgb(169.0, 198.0, 216.0), srgb_rgb(206.0, 236.0, 228.0), (1.0 - u_sky_mood.z));
        vec3 foam_hi_3 = mix(srgb_rgb(217.0, 237.0, 248.0), srgb_rgb(244.0, 253.0, 246.0), (1.0 - u_sky_mood.z));
        if (is_swamp_s) {
            foam_mid_3 = srgb_rgb(150.0, 174.0, 122.0);
            foam_hi_3 = srgb_rgb(196.0, 208.0, 148.0);
        }
        // Subtle 1px dark shoreline contact line grounds the water against the bank.
        if (((depth_raw < 0.006) && (!in_shore_rim))) {
            vec3 contact_c = mix(srgb_rgb(40.0, 28.0, 13.0), world_style_palette(style, 3), 0.45);
            col = mix(col, contact_c, 0.48);
        }
        if (is_swamp_s) {
            foam_mid_3 = srgb_rgb(150.0, 174.0, 122.0);
            foam_hi_3 = srgb_rgb(196.0, 208.0, 148.0);
        }
        if (in_shore_outer) {
            col = foam_mid_3;
        }
        if (in_shore_rim) {
            col = ((((depth_raw < (shore_reach * 0.52)) || (shore_breath > 0.62))) ? (foam_hi_3) : (foam_mid_3));
        }

        // ---- 7. Estuary / river-mouth plume: soft palette blend ONLY ----
        // No foam "front" contour, no flow-foam dashes and no plume lining in the open
        // ocean: the fresh/salt meeting reads purely through colour and the river's own
        // channel current, so no broken ring ever appears where rivers merge into the sea.
        if ((world_estuary > 0.02)) {
            vec3 est_mid = mix(river_palette(band), ocean_palette(band), 0.45);
            col = mix(col, est_mid, clamp((world_estuary * 0.62), 0.0, 0.70));
        }

        // ---- 8. Wading ring, moving wake & step ripples (real player mirror is in 6b) ----
        float scan_shift = round((sin((((px.y * 0.42) + (t * 4.4)) - (wpos.x * 0.04))) * 1.5));
        float feet_x = round(u_char_info.x);
        float feet_y = round((u_char_info.y + (u_char_anim.z * 0.35)));
        float char_depth = u_char_anim.w;
        bool char_swim = (char_depth > 0.36);
        bool char_in_water = ((u_char_info.z > 0.5) && (u_char_anim.z < 1.5));
        bool char_moving = (u_char_anim.x > 0.5);
        if (char_in_water) {
            float cdk_2 = clamp((char_depth / 0.36), 0.0, 1.0);
            float ring_rx = ((char_swim) ? (8.2) : (mix(5.5, 7.2, cdk_2)));
            float ring_ry = ((char_swim) ? (4.1) : (mix(2.6, 3.4, cdk_2)));
            float ring_cy = (feet_y + ((char_swim) ? ((-3.0)) : ((-1.0))));

            // Moving wading wake: two staggered expanding step ripples trail behind the
            // facing direction (Dir8 index in char_info.w: 0=Down, 1=DownLeft, ..., 7=DownRight)
            // and fade out — drawn in the shader, world-space, with zero PDE wake following
            // the player. Idle water keeps only the calm breathing ring below.
            if (((char_moving && (abs((px.x - feet_x)) < 24.0)) && (abs((px.y - feet_y)) < 14.0))) {
                float f_idx = float((int(round(u_char_info.w)) & 7));
                float f_ang = (1.5707963 + (f_idx * 0.78539816));
                vec2 move_dir = vec2(cos(f_ang), sin(f_ang));
                float stride = u_char_anim.y;
                float wake_a = 0.0;
                vec3 wake_c = foam_mid_3;
                for (int ri = 0; (ri < 2); ri = (ri + 1)) {
                    float ph = fract(((stride / 6.2831853) + (float(ri) * 0.5)));
                    float rr = ((2.4 + (8.2 * ph)) * ((char_swim) ? (1.16) : (1.0)));
                    float rry = (rr * 0.42);
                    float trail = (ph * ((char_swim) ? (7.5) : (5.5)));
                    float cx = (feet_x - (move_dir.x * trail));
                    float cy = (feet_y - ((move_dir.y * trail) * 0.45));
                    // River current carries the wake a little downstream.
                    if (flow_on) {
                        cx = (cx + ((fdir.x * ph) * 3.5));
                        cy = (cy + ((fdir.y * ph) * 1.8));
                    }
                    float dx_w = ((px.x - cx) / rr);
                    float dy_w = ((px.y - cy) / rry);
                    float d_w = sqrt(((dx_w * dx_w) + (dy_w * dy_w)));
                    if ((abs((d_w - 1.0)) < 0.15)) {
                        float arc = atan(dy_w, dx_w);
                        float arc_gap = hash21(vec2(floor(((arc * 2.6) + (float(ri) * 4.1))), (floor((t * 6.0)) + (float(ri) * 1.7))));

                        if ((arc_gap > 0.26)) {
                            float cand = ((1.0 - ph) * (((ri == 1)) ? (0.38) : (0.48)));
                            if ((cand > wake_a)) {
                                wake_a = cand;
                                wake_c = (((ph < 0.36)) ? (foam_hi_3) : (foam_mid_3));
                            }
                        }
                    }
                }
                if ((wake_a > 0.01)) {
                    col = mix(col, wake_c, clamp(wake_a, 0.0, 0.64));
                }
            }

            float dx_r = ((px.x - feet_x) / ring_rx);
            float dy_r = ((px.y - ring_cy) / ring_ry);
            float dist_r = sqrt(((dx_r * dx_r) + (dy_r * dy_r)));
            float pulse_r = (1.0 + (0.07 * sin(((t * 4.4) + (atan(dy_r, dx_r) * 2.0)))));
            float ring_band = step(abs((dist_r - pulse_r)), 0.14);
            float ring_gap = step(0.28, hash21(vec2(floor(px.x), (floor(px.y) + floor((t * 6.0))))));
            if (((ring_band > 0.5) && (ring_gap > 0.5))) {
                col = ((((dy_r > 0.18) || char_swim)) ? (foam_hi_3) : (foam_mid_3));
            }
        }

        return vec4(col, world_alpha);
    }

    if (is_river) {
        vec4 f_tex_2 = texelFetch(flow_tex, px_i, 0);
        vec2 fvec = vec2(((f_tex_2.r * 2.0) - 1.0), ((f_tex_2.g * 2.0) - 1.0));
        float fspd_2 = f_tex_2.b;
        // Fixed River scene: flow_tex.a carries obstacle foam. Open world: flow_tex.a is
        // the per-pixel water style, so there is no baked obstacle-foam map (live PDE foam
        // and boulder wakes drive the whitewater instead).
        float obs_foam = ((is_world) ? (0.0) : (f_tex_2.a));
        float fmag = max(length(fvec), 0.001);
        vec2 fdir_2 = (((length(fvec) > 0.02)) ? ((fvec / fmag)) : (vec2(1.0, 0.0)));
        vec2 fperp = vec2((-fdir_2.y), fdir_2.x);

        // Tear-free curvilinear river coordinates matching `src/water.rs`.
        // Fixed scenes follow the authored S-curve; the open world's rivers meander
        // arbitrarily, so the real per-pixel flow field defines the along-flow (`u_flow`)
        // and cross-flow (`v_flow`) coordinates and every animated layer flows downstream.
        vec2 r_tan = fdir_2;
        float v_signed_px = 0.0;
        float u_chan = 0.0;
        float u_flow = 0.0;
        float v_flow = 0.0;
        if (is_world) {
            // Keep world coordinates bounded locally (never `dot(large_wpos, fdir)` which tears
            // around river bends into giant stretched moire stripes!).
            vec2 w_loc = (fract((wpos / 256.0)) * 256.0);
            u_flow = wpos.x;
            v_flow = wpos.y;
            u_chan = dot(w_loc, fdir_2);
            v_signed_px = dot(w_loc, fperp);
            r_tan = fdir_2;
        } else {
            float r_cy = river_center_y_wgsl(pos.x, view_size.x);
            float r_slope = river_channel_slope_wgsl(pos.x, view_size.x);
            float r_tlen = sqrt((1.0 + (r_slope * r_slope)));
            r_tan = vec2((1.0 / r_tlen), (r_slope / r_tlen));
            v_signed_px = ((pos.y - r_cy) / r_tlen);
            u_chan = pos.x;
            vec2 defl = (fvec - (r_tan * fspd_2));
            u_flow = (u_chan - (defl.x * 4.0));
            v_flow = (v_signed_px - (defl.y * 5.0));
        }

        vec3 foam_hi_4 = (srgb_rgb(240.0, 253.0, 251.0) * ((is_world) ? (1.0) : (1.45)));
        vec3 foam_fringe = srgb_rgb(198.0, 246.0, 242.0);
        vec3 crest_hi = color_crest_hi;

        // 1. Clean emerald-teal depth bands with slow downstream swell wobble (no Bayer checker).
        vec2 r_wob_p = ((is_world) ? ((wpos - (fdir_2 * (t * 10.0)))) : (vec2((u_flow - (t * 12.0)), v_flow)));
        float r_swell = (((vnoise((r_wob_p * 0.034)) - 0.5) * 0.048) + ((vnoise(((r_wob_p * 0.068) + vec2(4.3, 1.7))) - 0.5) * 0.020));

        float rd_band = clamp((depth - r_swell), 0.0, 1.0);
        int r_band = 0;
        r_band += int(step(0.15, rd_band));
        r_band += int(step(0.34, rd_band));
        r_band += int(step(0.55, rd_band));
        r_band += int(step(0.76, rd_band));
        r_band = min(r_band, 4);
        vec3 r_col = river_palette(r_band);
        if ((shadow_hit > 0.5)) {
            r_col = river_palette(min((r_band + 1), 4));
        }
        // Subtle sunlit sky reflection across calm stretches; rapids foam below keeps full contrast.
        r_col = sky_reflect(r_col, pos, depth, dh_dx, dh_dy, t, y_scale, vec2(float(view_w), float(view_h)));

        if (is_world) {
            r_col = world_depth_grade(r_col, depth);
        }

        // 2. Clear refracted riverbed in the shallow shelves (golden sand, pebbles, mossy stones).
        //    Pass channel tangent `r_tan` (not volatile `fdir`) so bed refraction never jitters
        //    around boulders. Cap world bed visibility so rivers stay vibrant emerald-turquoise.
        vec4 bed_2 = sample_water_bed(px_i, dh_dx, dh_dy, depth, shadow_hit, t, vec2(float(view_w), float(view_h)), r_tan, vec3(0.48, 0.88, 0.90));

        float bed_amt = bed_2.a;
        r_col = mix(r_col, bed_2.rgb, bed_amt);

        // 2b. Procedural downstream-bent emerald river-crowfoot / eelgrass ribbons waving
        //     smoothly in calm-to-mid gravel shelves (tear-free `r_tan`, seeded by flow_params.w).
        if (((depth > 0.08) && (depth < 0.48))) {
            vec2 rw_px = (px + vec2(round((dh_dx * 1.1)), round((dh_dy * 1.1))));
            vec2 rw = procedural_river_ribbons(rw_px, r_tan, t, 34.0, 22.0, 0.34, 3, 19.0, 0.09, 0.44, 0.14, 0.66, (17.3 + (u_flow_params.w * 0.17)), view_w, view_h);

            if ((rw.x > 0.5)) {
                vec3 rw_col = (((rw.y > 0.72)) ? (srgb_rgb(106.0, 196.0, 136.0)) : ((((rw.y > 0.34)) ? (srgb_rgb(54.0, 148.0, 110.0)) : (srgb_rgb(26.0, 96.0, 84.0)))));

                float rw_alpha = ((1.0 - smoothstep(0.32, 0.48, depth)) * 0.80);
                r_col = mix(r_col, rw_col, rw_alpha);
            }
        }

        // 3. Flat toon wave steps from the live PDE (splashes, boulder ripples, player wakes).
        //    Open-world rivers flow (streaks, ribbons, advected caustics) but do not carry
        //    ocean-style wave crests; only the fixed River scene keeps its toon wave steps.
        float wh = phys_h;
        float flow_rise = (-((dh_dx * fdir_2.x) + (dh_dy * fdir_2.y)));
        if ((((!is_world) && (flow_rise < (-0.06))) && (wh < 0.04))) {
            r_col = wave_step_color(r_col, river_palette(min((r_band + 1), 4)), bed_amt, vec3(0.72, 0.82, 0.88), 0.85);
        }
        if (((!is_world) && (wh < (-0.14)))) {
            r_col = wave_step_color(r_col, river_palette(min((r_band + 1), 4)), bed_amt, vec3(0.64, 0.76, 0.84), 0.85);
        }
        if ((((!is_world) && (flow_rise > 0.06)) && (wh > 0.015))) {
            r_col = wave_step_color(r_col, river_palette(max((r_band - 1), 0)), bed_amt, vec3(1.16, 1.12, 1.02), 0.82);
        }
        if ((((!is_world) && (flow_rise > 0.14)) && (wh > 0.07))) {
            vec3 rim_c = (((r_band <= 1)) ? (((river_palette(max((r_band - 1), 0)) * 0.5) + (crest_hi * 0.5))) : (crest_hi));

            r_col = wave_step_color(r_col, rim_c, bed_amt, vec3(1.26, 1.20, 1.08), 0.90);
        }
        if (((!is_world) && (wh > 0.32))) {
            vec3 high_c = (((r_band <= 1)) ? (((river_palette(max((r_band - 1), 0)) * 0.6) + (crest_hi * 0.4))) : (crest_hi));

            r_col = wave_step_color(r_col, high_c, bed_amt, vec3(1.22, 1.16, 1.06), 0.86);
        }

        // 4. Glassy shallow Voronoi caustics drifting smoothly downstream over sunlit sand shelves.
        if ((((caustics_strength > 0.01) && (depth < 0.40)) && (shadow_hit < 0.5))) {
            vec3 c_water = (((r_band > 0)) ? (river_palette(max((r_band - 1), 0))) : (((river_palette(0) * 0.45) + (crest_hi * 0.55))));

            vec3 c_bed = ((bed_2.rgb * 0.58) + (crest_hi * 0.50));
            vec3 c_col = mix(c_water, c_bed, clamp((bed_amt * 1.4), 0.0, 1.0));
            if (is_world) {
                vec2 wc = world_flow_caustic(wpos, fdir_2, t, 2.7, y_scale);
                float c_fade_2 = ((1.0 - smoothstep(0.18, 0.38, depth)) * smoothstep(0.02, 0.06, depth));
                float c_amt_2 = (c_fade_2 * clamp(caustics_strength, 0.0, 1.0));
                if (((wc.y > 0.10) && (c_amt_2 > 0.01))) {
                    vec3 lift_c = (((r_band <= 0)) ? (river_palette(0)) : (river_palette(max((r_band - 1), 0))));
                    r_col = mix(r_col, lift_c, clamp(((wc.y * 0.62) * c_amt_2), 0.0, 0.62));
                }
                if (((wc.x > 0.18) && (c_amt_2 > 0.01))) {
                    vec3 hi_c = mix(river_palette(0), crest_hi, 0.55);
                    r_col = mix(r_col, hi_c, clamp(((wc.x * 0.52) * c_amt_2), 0.0, 0.52));
                }
            } else if ((depth < 0.32)) {
                vec2 cp = vec2(((u_flow - (t * 15.0)) * 0.056), (v_flow * 0.088));
                float ce = voronoi_caustic(cp, (t * 1.45));
                float cpatch = vnoise(vec2(((u_flow - (t * 10.0)) * 0.028), ((v_flow * 0.038) + 2.1)));
                float c_fade_3 = (1.0 - smoothstep(0.14, 0.32, depth));
                if ((((ce < 0.095) && (cpatch > 0.36)) && (c_fade_3 > 0.08))) {
                    r_col = mix(r_col, c_col, ((0.56 * c_fade_3) * clamp(caustics_strength, 0.0, 1.0)));
                }
            }
        }

        // 5. Clean scanline reflections of the north cut cliff, boulders, trees & shoreline.
        float scan_shift_2 = round((sin((((px.y * 0.45) + (t * 4.8)) - (u_chan * 0.06))) * 1.5));
        vec4 shore_refl = reflect_shoreline_art(px_i, vec2(float(view_w), float(view_h)), t, dh_dx, scan_shift_2, vec3(0.86, 0.95, 0.88));

        r_col = mix(r_col, shore_refl.rgb, shore_refl.a);

        float feet_x_2 = round(u_char_info.x);
        float feet_y_2 = round((u_char_info.y + (u_char_anim.z * 0.35)));
        float char_depth_2 = u_char_anim.w;
        bool char_swim_2 = (char_depth_2 > 0.36);
        bool char_in_water_2 = ((u_char_info.z > 0.5) && (u_char_anim.z < 1.5));
        float char_ry = (px.y - feet_y_2);
        float refl_max_y = ((char_swim_2) ? (9.0) : (16.0));
        if (((char_ry >= 1.0) && (char_ry <= (refl_max_y + 2.0)))) {
            float rx_c = ((px.x - feet_x_2) - scan_shift_2);
            float half_w = ((char_swim_2) ? (mix(6.5, 4.0, (char_ry / 11.0))) : (mix(5.5, 3.0, (char_ry / 18.0))));

            float in_char_refl = ((step(abs(rx_c), half_w) * step(1.0, char_ry)) * step(char_ry, refl_max_y));
            float scan_band = step(0.0, sin(((char_ry * 1.4) + (t * 5.8))));
            if (((in_char_refl > 0.5) && (scan_band > 0.5))) {
                vec3 cloak_c = srgb_rgb(52.0, 128.0, 96.0);
                vec3 hood_c = ((char_swim_2) ? (srgb_rgb(64.0, 138.0, 128.0)) : (srgb_rgb(156.0, 134.0, 102.0)));
                vec3 c_refl = (((char_ry > ((char_swim_2) ? (4.5) : (8.0)))) ? (hood_c) : (cloak_c));
                r_col = mix(r_col, c_refl, ((char_swim_2) ? (0.20) : (0.34)));
            }
        }
        // Crisp 1px broken waterline ring anchoring the wading/swimming character
        if (char_in_water_2) {
            float ring_rx_2 = ((char_swim_2) ? (8.2) : (mix(5.5, 7.2, clamp((char_depth_2 / 0.36), 0.0, 1.0))));
            float ring_ry_2 = ((char_swim_2) ? (4.1) : (mix(2.6, 3.4, clamp((char_depth_2 / 0.36), 0.0, 1.0))));
            float ring_cy_2 = (feet_y_2 + ((char_swim_2) ? ((-3.0)) : ((-1.0))));
            float dx_r_2 = ((px.x - feet_x_2) / ring_rx_2);
            float dy_r_2 = ((px.y - ring_cy_2) / ring_ry_2);
            float dist_r_2 = sqrt(((dx_r_2 * dx_r_2) + (dy_r_2 * dy_r_2)));
            float pulse_r_2 = (1.0 + (0.07 * sin(((t * 4.4) + (atan(dy_r_2, dx_r_2) * 2.0)))));
            float ring_band_2 = step(abs((dist_r_2 - pulse_r_2)), 0.14);
            float ring_gap_2 = step(0.28, hash21(vec2(floor(px.x), (floor(px.y) + floor((t * 6.0))))));
            if (((ring_band_2 > 0.5) && (ring_gap_2 > 0.5))) {
                r_col = ((((dy_r_2 > 0.18) || char_swim_2)) ? (color_foam) : (color_crest_hi));
            }
        }

        // 6. Clean, graceful curvilinear current ribbons (no dense straight bars or tearing).
        if ((!is_world)) {
            float speed_boost = clamp(((fspd_2 - 0.16) / 0.68), 0.0, 1.0);
            float rib_slow = river_streak_layer(u_flow, v_flow, t, 18.0, 48.0, 18.0, 2.83, (0.22 + (0.14 * speed_boost)));

            float rib_main = river_streak_layer(u_flow, v_flow, t, 12.5, 34.0, 28.0, 1.17, (0.28 + (0.18 * speed_boost)));

            float rib_fast = river_streak_layer(u_flow, v_flow, t, 9.5, 22.0, 40.0, 4.41, 0.26);

            float rib_gate = (smoothstep(0.12, 0.24, fspd_2) * (1.0 - (shadow_hit * 0.68)));
            if (((rib_slow * rib_gate) > 0.5)) {
                vec3 s_col_3 = (((r_band <= 0)) ? (((river_palette(0) * 0.55) + (crest_hi * 0.45))) : (river_palette(max((r_band - 1), 0))));

                r_col = mix(r_col, s_col_3, 0.55);
            }
            if (((rib_main * rib_gate) > 0.5)) {
                vec3 m_col = (((r_band <= 0)) ? (((river_palette(0) * 0.45) + (crest_hi * 0.55))) : (river_palette(max((r_band - 1), 0))));

                r_col = mix(r_col, m_col, 0.85);
            }
            if (((((rib_fast > 0.5) && (fspd_2 > 0.56)) && (r_band >= 1)) && (shadow_hit < 0.5))) {
                r_col = (((fspd_2 > 0.72)) ? (foam_fringe) : (crest_hi));
            }
        } else {
            // Open world: tear-free dual-phase streamlines drifting smoothly along `fdir`.
            vec2 fs = world_flowstream_dir(wpos, fdir_2, t, fspd_2, 3.7);
            vec3 s_col_4 = (((r_band <= 0)) ? (mix(river_palette(0), crest_hi, 0.45)) : (river_palette(max((r_band - 1), 0))));

            float fg_2 = (smoothstep(0.10, 0.26, fspd_2) * (1.0 - (shadow_hit * 0.5)));
            if (((fs.x > 0.05) && (fg_2 > 0.05))) {
                r_col = mix(r_col, s_col_4, clamp(((fs.x * 0.50) * fg_2), 0.0, 0.55));
            }
            if (((((fs.y > 0.15) && (fspd_2 > 0.42)) && (r_band >= 1)) && (shadow_hit < 0.5))) {
                r_col = mix(r_col, foam_fringe, clamp(((fs.y * 0.55) * fg_2), 0.0, 0.65));
            }
        }

        // 7. Subtle curved standing wavelets in the fast narrows chute (replaces harsh V-chevrons).
        float standing_foam = 0.0;
        if (((((!is_world) && (fspd_2 > 0.58)) && (r_band >= 1)) && (r_band <= 3))) {
            float wu_cell = floor(((u_flow - (t * 2.0)) / 18.0));
            float wv_cell = floor((v_flow / 11.0));
            float w_rnd = hash21(vec2(wu_cell, (wv_cell + 5.7)));
            if ((w_rnd > 0.58)) {
                float lu = (fract(((u_flow - (t * 2.0)) / 18.0)) - 0.5);
                float lv = (fract((v_flow / 11.0)) - 0.5);
                float arc_x = (lu - (0.14 * (1.0 - ((lv * 2.6) * (lv * 2.6)))));
                float bob = (sin(((t * 6.5) + (w_rnd * 12.566))) * 0.08);
                float in_arc = (step(abs((arc_x - bob)), 0.075) * step(abs(lv), 0.28));
                if ((in_arc > 0.5)) {
                    r_col = crest_hi;
                    standing_foam = (step(0.70, fspd_2) * step(abs(lv), 0.16));
                }
            }
        }

        // 8. Sculpted two-tone whitewater around boulders (smooth curvilinear lace, zero tearing)
        //    plus a calm breathing shoreline meniscus (no per-pixel flickering hash confetti).
        float aw_u = (u_flow - (t * 30.0));
        float aw_v = v_flow;
        float lace_4 = ((0.60 * vnoise((vec2((aw_u * 0.095), (aw_v * 0.28)) + vec2(0.0, 2.0)))) + (0.40 * vnoise((vec2((aw_u * 0.24), (aw_v * 0.48)) + vec2(13.0, 0.0)))));

        float fo_core = smoothstep(0.50, 0.78, obs_foam);
        float fo_tail = smoothstep(0.10, 0.36, obs_foam);
        float fld = max((fo_core * 0.96), (fo_tail * (0.22 + (0.78 * lace_4))));

        float bank_phase = (((t * 1.9) + (u_chan * 0.055)) + (vnoise(vec2((u_chan * 0.04), (v_signed_px * 0.05))) * 3.8));
        float bank_surge = (0.5 + (0.5 * sin(bank_phase)));
        float calm_scale = smoothstep(0.08, 0.32, fspd_2);
        float est_bank_mute = ((is_world) ? (max((1.0 - (0.85 * world_estuary)), 0.12)) : (1.0));
        float bank_reach_full = ((shore_foam_base * ((0.34 + ((0.22 * bank_surge) * calm_scale)) + (fspd_2 * 0.14))) + ((is_world) ? (0.0) : ((min(max(phys_h, 0.0), 0.8) * 0.012))));

        float bank_reach = (bank_reach_full * est_bank_mute);
        float r_shore_d = ((is_world) ? (depth_raw) : (depth));
        bool shore_rim = ((r_shore_d < bank_reach) && ((!is_world) || (beach_lace(world_lace_px(wpx), (floor((t * 8.0)) / 8.0)) > 0.34)));

        bool shore_wisp = (((((calm_scale > 0.35) && (bank_surge > 0.62)) && (depth < (bank_reach * 1.38))) && ((!is_world) || (world_estuary < 0.35))) && (vnoise(vec2(((u_chan - (t * 14.0)) * 0.16), (v_signed_px * 0.22))) > 0.66));

        bool splash = (foam_val > ((is_world) ? ((crest_thresh + 0.22)) : ((crest_thresh + (0.35 * world_estuary)))));
        bool any_foam = (fld > 0.48);
        if ((((shore_rim || shore_wisp) || (standing_foam > 0.5)) || splash)) {
            any_foam = true;
        }
        if ((fld > 0.46)) {
            r_col = foam_fringe;
        }
        if ((fld > 0.66)) {
            r_col = foam_hi_4;
        }
        if (shore_wisp) {
            r_col = foam_fringe;
        }
        if (shore_rim) {
            r_col = ((((bank_surge > 0.45) || (fspd_2 > 0.38))) ? (foam_hi_4) : (foam_fringe));
        }
        if (((standing_foam > 0.5) || splash)) {
            r_col = foam_hi_4;
        }

        // 9. Sparse 8 FPS sunlit sparkles on flowing open water (never over foam or shadow).
        if ((!any_foam)) {
            vec2 sp_p = ((is_world) ? (wpx) : (px));
            float sp_rnd = hash21((vec2(floor((sp_p.x / 2.0)), sp_p.y) + vec2((qt * 2.13), (qt * 4.37))));

            float rapid_glint = ((step(0.32, fspd_2) * (1.0 - shadow_hit)) * step(0.9965, sp_rnd));
            float pde_glint = ((is_world) ? (0.0) : (sparkle_hit(px_i, view_w, view_h, qt, sparkle_thresh)));
            if (((rapid_glint > 0.5) || (pde_glint > 0.5))) {
                r_col = color_sparkle;
            }
        }

        // Subtle grounded contact shadow beneath broad floating lily pads.
        if (((!any_foam) && (lily_pad_shadow(px_i, view_w, view_h) > 0.5))) {
            r_col = (r_col * 0.72);
        }

        // 10. Open-world estuary / river-mouth blending: fade the river look into the
        //     receiving ocean palette and let ocean swell + lacy whitewater enter the mouth.
        if ((is_world && (world_estuary > 0.02))) {
            vec3 est_mid_2 = mix(river_palette(r_band), ocean_palette(r_band), 0.45);
            r_col = mix(r_col, est_mid_2, clamp((world_estuary * 0.62), 0.0, 0.70));
            // (No ocean wave shading in the mouth: the sea is calm now; palette + current blend only.)
        }

        return vec4(r_col, world_alpha);
    }

    // ------------------------------------------------------------------
    // UNIFIED OPEN-WORLD SEA & COASTAL BEACH (STYLE_OCEAN + STYLE_BEACH)
    // One continuous shader from the waterline to the deep abyss — zero hard seam
    // at depth 0.30, waves always orient & break toward ANY shoreline angle using
    // `offshore_dir`, sky reflection sits beneath foam/player, and bands stay crisp.
    // ------------------------------------------------------------------
    if ((is_world && (is_beach || is_ocean))) {
        float tg_4 = (floor((t * 8.0)) / 8.0);
        float tw_2 = (floor((t * 12.0)) / 12.0);
        float tq7_2 = floor((t * 7.0));
        // Calm shoreline lace (world-anchored, no surf drift).
        float lace_5 = beach_lace(world_lace_px(wpx), tg_4);
        // Estuary river-current data (flow_tex.rgb carries river dir/speed in plume cells).
        vec4 f_tex_3 = texelFetch(flow_tex, px_i, 0);
        vec2 fvec_2 = vec2(((f_tex_3.r * 2.0) - 1.0), ((f_tex_3.g * 2.0) - 1.0));
        float fspd_3 = f_tex_3.b;
        bool est_flow_on = ((world_estuary > 0.03) && (length(fvec_2) > 0.15));
        vec2 fdir_3 = ((est_flow_on) ? (normalize((fvec_2 + vec2(0.0001, 0.0001)))) : (vec2(0.0, 1.0)));

        vec3 foam_hi_5 = srgb_rgb(242.0, 253.0, 251.0);
        vec3 foam_mid_4 = srgb_rgb(196.0, 244.0, 242.0);
        vec3 crest_hi_2 = srgb_rgb(188.0, 246.0, 238.0);
        vec3 glint_warm = srgb_rgb(255.0, 246.0, 206.0);
        vec3 spark_col = srgb_rgb(236.0, 252.0, 248.0);

        // 1. Clean 5-band Sea-of-Stars / Eastward ocean palette (organic wobble, no Bayer checker).
        float sea_wob = (((vnoise(((wpos * 0.018) + vec2((t * 0.025), ((-t) * 0.020)))) - 0.5) * 0.028) + ((vnoise(((wpos * 0.044) + vec2(3.7, 1.9))) - 0.5) * 0.012));

        float sea_d = clamp((depth + sea_wob), 0.0, 1.0);
        int band_2 = 0;
        band_2 += int(step(0.14, sea_d));
        band_2 += int(step(0.32, sea_d));
        band_2 += int(step(0.54, sea_d));
        band_2 += int(step(0.76, sea_d));
        vec3 col_2 = ocean_palette(band_2);
        col_2 = world_depth_grade(col_2, depth);

        // 2. Subtle wave-modulated sky sheen FIRST (never washes out bed, foam, glints or player).
        col_2 = sky_reflect(col_2, pos, depth, dh_dx, dh_dy, t, y_scale, vec2(float(view_w), float(view_h)));

        // 3. Clear refracted seabed silhouettes only in the shallowest coastal water (never muddy soup).
        vec4 bed_3 = sample_water_bed(px_i, dh_dx, dh_dy, depth, shadow_hit, t, vec2(float(view_w), float(view_h)), offshore_dir, vec3(0.48, 0.88, 0.94));

        float bed_amt_2 = bed_3.a;
        col_2 = mix(col_2, bed_3.rgb, bed_amt_2);

        // (Open ocean has no generated waves: calm water, palette bands, sky sheen, bed & thin shore foam.)
        // Breathing shoreline foam collar right at the waterline (thin organic lace, calm lapping).
        float shore_surge = (0.5 + (0.5 * sin(((t * 1.35) + (vnoise((wpos * 0.032)) * 5.2)))));
        // Shoal-adjusted rim so the mouth bar does not bloat the shoreline foam band.
        float shore_reach_2 = ((0.016 + (0.010 * shore_surge)) * (1.0 - (0.22 * world_estuary)));
        bool in_shore_rim_2 = ((depth_raw < shore_reach_2) && (lace_5 > mix(0.38, 0.62, clamp((depth_raw / shore_reach_2), 0.0, 1.0))));

        bool in_shore_outer_2 = ((((depth_raw >= shore_reach_2) && (depth_raw < (shore_reach_2 * 1.35))) && (shore_surge > 0.58)) && (lace_5 > 0.72));

        // Estuary / river-mouth plume fields (world only): ragged front where fresh river
        // water meets the calm salt sea.
        float est_front_wob = ((vnoise(((wpx * 0.085) + vec2((t * 0.10), 3.1))) - 0.5) * 0.24);
        float est_front = (((1.0 - smoothstep(0.0, 0.055, abs(((world_estuary - 0.45) + est_front_wob)))) * step(0.06, world_estuary)) * step(world_estuary, 0.94));

        float est_lace = beach_lace(world_lace_px((wpx + (fdir_3 * (t * 4.0)))), tg_4);
        vec2 est_fs = vec2(0.0, 0.0);
        if (est_flow_on) {
            est_fs = world_flowstream_dir(wpos, fdir_3, t, fspd_3, 3.7);
        }
        bool est_foam_on = (((est_front > 0.40) && (est_lace > 0.50)) || (est_flow_on && (est_fs.y > 0.20)));

        bool any_foam_2 = ((in_shore_rim_2 || in_shore_outer_2) || est_foam_on);

        // 6. Calm surface sun-sheen: sparse wind-driven breeze dashes over open deep sea.
        if ((!any_foam_2)) {
            if (((band_2 >= 2) && (depth > 0.26))) {
                vec2 breeze_p = (wpos + vec2((t * 9.0), (sin(((wpos.x * 0.025) + (t * 0.9))) * 2.2)));
                float row = floor((breeze_p.y / 11.0));
                float ry = (abs((fract((breeze_p.y / 11.0)) - 0.5)) * 11.0);
                if ((ry < 0.55)) {
                    float row_r = hash21(vec2(row, 13.7));
                    float seg_len = (22.0 + (18.0 * row_r));
                    float sx = (((breeze_p.x + (t * (4.0 + (5.0 * row_r)))) + (row_r * 31.0)) / seg_len);
                    float seg_2 = floor(sx);
                    float sf_2 = fract(sx);
                    float sr = hash21(vec2(seg_2, (row + 7.1)));
                    float dash_len = (0.18 + (0.22 * fract((sr * 11.3))));
                    if ((((sr > 0.62) && (sf_2 > 0.12)) && (sf_2 < (0.12 + dash_len)))) {
                        col_2 = mix(col_2, ocean_lit(band_2), 0.58);
                    }
                }
            }
        }

        // 6b. Estuary / river-mouth base plume: fresh emerald-teal river water fades into
        //     the coastal ocean palette, carrying downstream river streamlines into the sea.
        if ((world_estuary > 0.02)) {
            vec3 est_mid_3 = mix(river_palette(band_2), ocean_palette(band_2), 0.45);
            col_2 = mix(col_2, est_mid_3, clamp((world_estuary * 0.62), 0.0, 0.70));
            if ((est_flow_on && (est_fs.x > 0.05))) {
                float fs_w = (world_estuary * smoothstep(0.16, 0.42, fspd_3));
                vec3 s_col_5 = (((band_2 <= 0)) ? (mix(river_palette(0), crest_hi_2, 0.45)) : (river_palette(max((band_2 - 1), 0))));

                col_2 = mix(col_2, s_col_5, clamp(((est_fs.x * 0.52) * fs_w), 0.0, 0.55));
            }
        }

        // 7. Apply calm two-tone shoreline foam (lacquered mint fringe -> aqua-white lip).
        if (in_shore_outer_2) {
            col_2 = foam_mid_4;
        }
        if (in_shore_rim_2) {
            col_2 = ((((depth_raw < (shore_reach_2 * 0.52)) || (shore_surge > 0.62))) ? (foam_hi_5) : (foam_mid_4));
        }

        // 7b. Estuary front, flow foam heads and mouth churn (thin, lacy, never a solid sheet).
        if ((world_estuary > 0.02)) {
            if ((est_flow_on && (est_fs.y > 0.20))) {
                float fs_w_2 = (world_estuary * smoothstep(0.16, 0.42, fspd_3));
                col_2 = mix(col_2, foam_mid_4, clamp(((est_fs.y * 0.40) * fs_w_2), 0.0, 0.45));
            }
            if (((est_front > 0.40) && (est_lace > 0.50))) {
                col_2 = mix(col_2, foam_mid_4, clamp((est_front * 0.85), 0.0, 0.85));
            }
            if (((est_front > 0.65) && (est_lace > 0.66))) {
                col_2 = mix(col_2, foam_hi_5, 0.88);
            }
        }

        // 8. Warm sunlit glints & rare 1px twinkles on open water (strictly off foam).
        if ((!any_foam_2)) {
            if ((band_2 >= 2)) {
                float lf_2 = (((wpos.y + (1.8 * sin(((wpos.x * 0.021) + 1.0)))) + (tw_2 * 1.4)) / 34.0);
                float lane_2 = floor(lf_2);
                float lpos_2 = ((lf_2 - lane_2) * 34.0);
                if ((abs((lpos_2 - 3.0)) < 0.55)) {
                    float alloc_2 = hash21(vec2(lane_2, 93.0));
                    float sf_3 = (((wpos.x + (alloc_2 * 40.0)) + (tw_2 * 3.5)) / 8.0);
                    float seg_3 = floor(sf_3);
                    float sfr_2 = (sf_3 - seg_3);
                    float shh_2 = hash21((vec2(seg_3, lane_2) + vec2(94.0, 0.0)));
                    if (((((shh_2 > 0.64) && (fract(((t / 0.90) + (shh_2 * 7.0))) < 0.38)) && (sfr_2 > 0.25)) && (sfr_2 < 0.75))) {

                        col_2 = glint_warm;
                    }
                }
            }
            if ((band_2 >= 2)) {
                float twk_2 = hash21((wpx + vec2(95.0, 31.0)));
                float bl_2 = hash21(((wpx + vec2((tq7_2 * 13.0), (tq7_2 * 17.0))) + vec2(96.0, 17.0)));
                if (((twk_2 > 0.9968) && (bl_2 > 0.56))) {
                    col_2 = spark_col;
                }
            }
            if ((sparkle_hit(px_i, view_w, view_h, qt, sparkle_thresh) > 0.5)) {
                col_2 = spark_col;
            }
        }

        // 9. Wading / swimming character reflection + crisp broken waterline ring (ON TOP!).
        float scan_shift_3 = round((sin((((px.y * 0.42) + (t * 4.4)) - (wpos.x * 0.04))) * 1.5));
        float feet_x_3 = round(u_char_info.x);
        float feet_y_3 = round((u_char_info.y + (u_char_anim.z * 0.35)));
        float char_depth_3 = u_char_anim.w;
        bool char_swim_3 = (char_depth_3 > 0.36);
        bool char_in_water_3 = ((u_char_info.z > 0.5) && (u_char_anim.z < 1.5));
        float char_ry_2 = (px.y - feet_y_3);
        float refl_max_y_2 = ((char_swim_3) ? (9.0) : (16.0));
        if (((char_ry_2 >= 1.0) && (char_ry_2 <= (refl_max_y_2 + 2.0)))) {
            float rx_c_2 = ((px.x - feet_x_3) - scan_shift_3);
            float half_w_2 = ((char_swim_3) ? (mix(6.5, 4.0, (char_ry_2 / 11.0))) : (mix(5.5, 3.0, (char_ry_2 / 18.0))));

            float in_char_refl_2 = ((step(abs(rx_c_2), half_w_2) * step(1.0, char_ry_2)) * step(char_ry_2, refl_max_y_2));
            float scan_band_2 = step(0.0, sin(((char_ry_2 * 1.4) + (t * 5.4))));
            if (((in_char_refl_2 > 0.5) && (scan_band_2 > 0.5))) {
                vec3 cloak_c_2 = srgb_rgb(52.0, 128.0, 96.0);
                vec3 hood_c_2 = ((char_swim_3) ? (srgb_rgb(64.0, 138.0, 128.0)) : (srgb_rgb(156.0, 134.0, 102.0)));
                vec3 c_refl_2 = (((char_ry_2 > ((char_swim_3) ? (4.5) : (8.0)))) ? (hood_c_2) : (cloak_c_2));
                col_2 = mix(col_2, c_refl_2, ((char_swim_3) ? (0.20) : (0.32)));
            }
        }
        if (char_in_water_3) {
            float ring_rx_3 = ((char_swim_3) ? (8.2) : (mix(5.5, 7.2, clamp((char_depth_3 / 0.36), 0.0, 1.0))));
            float ring_ry_3 = ((char_swim_3) ? (4.1) : (mix(2.6, 3.4, clamp((char_depth_3 / 0.36), 0.0, 1.0))));
            float ring_cy_3 = (feet_y_3 + ((char_swim_3) ? ((-3.0)) : ((-1.0))));
            float dx_r_3 = ((px.x - feet_x_3) / ring_rx_3);
            float dy_r_3 = ((px.y - ring_cy_3) / ring_ry_3);
            float dist_r_3 = sqrt(((dx_r_3 * dx_r_3) + (dy_r_3 * dy_r_3)));
            float pulse_r_3 = (1.0 + (0.07 * sin(((t * 4.4) + (atan(dy_r_3, dx_r_3) * 2.0)))));
            float ring_band_3 = step(abs((dist_r_3 - pulse_r_3)), 0.14);
            float ring_gap_3 = step(0.28, hash21(vec2(floor(px.x), (floor(px.y) + floor((t * 6.0))))));
            if (((ring_band_3 > 0.5) && (ring_gap_3 > 0.5))) {
                col_2 = ((((dy_r_3 > 0.18) || char_swim_3)) ? (foam_hi_5) : (foam_mid_4));
            }
        }

        return vec4(col_2, world_alpha);
    }

    if (is_beach) {
        vec4 f_tex_4 = texelFetch(flow_tex, px_i, 0);
        float exposure = f_tex_4.b;
        // Fixed Beach scene: authored shoreline curve. Open world: shore distance comes from
        // the per-pixel depth field (depth 1 ≈ 110 px offshore), so the surf bands follow
        // any coastline; `flow_tex.b` carries the procedural wave exposure.
        float d_s = ((is_world) ? ((depth * 110.0)) : ((pos.y - beach_shore_y_wgsl(pos.x))));
        float tw_3 = (floor((t * 12.0)) / 12.0);
        float tg_5 = (floor((t * 8.0)) / 8.0);
        float tc = (floor((t * 6.0)) / 6.0);
        float lace_6 = beach_lace(((is_world) ? (world_lace_px(wpx)) : (px)), tg_5);

        vec3 foam_hi_6 = (srgb_rgb(250.0, 254.0, 252.0) * 1.45);
        vec3 foam_mid_5 = (srgb_rgb(212.0, 246.0, 246.0) * 1.18);
        vec3 foam_lo = srgb_rgb(166.0, 226.0, 236.0);
        vec3 crest_hi_3 = srgb_rgb(206.0, 250.0, 242.0);
        vec3 glint_warm_2 = srgb_rgb(255.0, 246.0, 206.0);
        vec3 spark_col_2 = srgb_rgb(238.0, 252.0, 248.0);

        // 1. Shore-distance depth bands: even stripes parallel to the waterline, ±3px wobble only.
        float wob = (((vnoise(vec2(((wpos.x * 0.020) + 1.3), (wpos.y * 0.022))) - 0.5) * 7.0) + ((vnoise(vec2(((wpos.x * 0.050) + 4.0), (wpos.y * 0.050))) - 0.5) * 3.2));

        float bd = ((d_s + wob) + ((is_world) ? ((bayer2x2_ordered(px) * 10.0)) : (0.0)));
        int band_3 = 0;
        band_3 += int(step(10.0, bd));
        band_3 += int(step(28.0, bd));
        band_3 += int(step(52.0, bd));
        band_3 += int(step(86.0, bd));
        band_3 = min(band_3, 4);
        vec3 b_col = ocean_palette(band_3);

        // 1b. Cast shadows from palms / headland / boulders deepen the water one step.
        if ((shadow_hit > 0.5)) {
            b_col = ocean_palette(min((band_3 + 1), 4));
        }

        // 2. Sheltered east tide pool: an organic, noise-warped shallow basin — no hard oval
        //    edge and no rim line. Its water follows the real basin depth: clear pale aqua over
        //    the shallow sandy edge stepping down to a mint-turquoise heart.
        float tp_dx = ((pos.x - u_cenote_bounds.x) / u_cenote_bounds.z);
        float tp_dy = ((pos.y - u_cenote_bounds.y) / u_cenote_bounds.w);
        float tp_r = sqrt(((tp_dx * tp_dx) + (tp_dy * tp_dy)));
        float tp_wob = (((vnoise(((pos * 0.075) + vec2(7.3, 2.1))) - 0.5) * 0.42) + ((vnoise(((pos * 0.17) + vec2(3.7, 9.2))) - 0.5) * 0.16));

        float tp_w = (tp_r + tp_wob);
        // The fixed Beach scene's sheltered tide pool is an authored feature; the open
        // world has no fixed pool, so it is disabled there.
        float pool_m = ((is_world) ? (0.0) : ((1.0 - smoothstep(0.62, 1.05, tp_w))));
        vec3 pool_shallow = srgb_rgb(176.0, 240.0, 224.0);
        vec3 pool_mid = srgb_rgb(126.0, 230.0, 214.0);
        vec3 pool_deep = srgb_rgb(88.0, 212.0, 206.0);
        vec3 pool_tone = pool_mid;
        if ((depth < 0.10)) {
            pool_tone = pool_shallow;
        } else if ((depth < 0.17)) {
            pool_tone = pool_mid;
        } else {
            pool_tone = pool_deep;
        }
        b_col = mix(b_col, pool_tone, pool_m);
        // Sky mirror on the base water body only; seabed, wave steps, caustics, foam and
        // reflections are layered on top so shallow beds and whitewater stay crisp.
        b_col = sky_reflect(b_col, pos, depth, dh_dx, dh_dy, t, y_scale, vec2(float(view_w), float(view_h)));

        // (open-world sea uses the unified coastal+ocean branch above)
        // 3. Refracted / absorbed seabed: golden sand ripples, pebbles, shells, seagrass,
        //    reef stones and the tide-pool starfish, revealed through clear shallow water.
        vec4 bed_4 = sample_water_bed(px_i, dh_dx, dh_dy, depth, shadow_hit, t, vec2(float(view_w), float(view_h)), vec2(0.0, 1.0), vec3(0.52, 0.86, 0.92));

        float bed_amt_3 = clamp((bed_4.a * (1.0 + (0.22 * pool_m))), 0.0, 0.90);
        b_col = mix(b_col, bed_4.rgb, bed_amt_3);

        // 3b. Procedural swaying coastal seagrass / eelgrass gated on shallow depth and low
        //     wave exposure (`flow_tex.b`), so it naturally fills any calm cove or tide pool.
        //     Open-world beaches stay clean: no seagrass or bull kelp there (crabs only).
        if ((((!is_world) && (depth > 0.06)) && (depth < 0.46))) {
            vec2 sg_px = (px + vec2(round((dh_dx * 1.2)), round((dh_dy * 1.2))));
            vec2 sg_2 = procedural_swaying_tufts(sg_px, (t * 0.9), 26.0, 20.0, 0.36, 3, 12.0, 0.06, 0.34, 0.56, true, (31.7 + (u_flow_params.w * 0.19)), view_w, view_h);

            if ((sg_2.x > 0.5)) {
                vec3 sg_col = (((sg_2.y > 0.72)) ? (srgb_rgb(104.0, 188.0, 124.0)) : ((((sg_2.y > 0.34)) ? (srgb_rgb(56.0, 148.0, 104.0)) : (srgb_rgb(28.0, 100.0, 86.0)))));

                b_col = mix(b_col, sg_col, 0.82);
            }
            // Amber-olive Bull Kelp (Nereocystis) with bobbing golden float bulbs on calm shelves
            vec2 bk = procedural_bull_kelp(sg_px, t, 46.0, 34.0, 0.34, 0.14, 0.42, 0.68, (61.7 + (u_flow_params.w * 0.29)), view_w, view_h);

            if ((bk.x > 0.5)) {
                vec3 bk_col = (((bk.y > 0.75)) ? (srgb_rgb(228.0, 198.0, 96.0)) : ((((bk.y > 0.25)) ? (srgb_rgb(132.0, 134.0, 58.0)) : (srgb_rgb(92.0, 88.0, 44.0)))));

                b_col = mix(b_col, bk_col, 0.86);
            }
        }

        float ex_f = smoothstep(0.32, 0.72, exposure);

        // 4. Restrained caustic light-veins (winding threads, shoal + tide pool only).
        bool caustic_vein = false;
        vec2 beach_wc = vec2(0.0, 0.0);
        if (((caustics_strength > 0.01) && (shadow_hit < 0.5))) {
            if (((depth < 0.16) || ((pool_m > 0.30) && (depth < 0.27)))) {
                float cn = ((0.60 * vnoise(vec2(((wpos.x * 0.10) + (tc * 0.05)), (((wpos.y / y_scale) * 0.10) - (tc * 0.03))))) + (0.40 * vnoise(vec2(((wpos.x * 0.23) - (tc * 0.07)), (((wpos.y / y_scale) * 0.23) + 4.0)))));

                float cpatch_2 = vnoise(vec2(((wpos.x * 0.045) + 2.0), ((wpos.y * 0.045) + 1.0)));
                caustic_vein = ((abs((cn - 0.52)) < 0.030) && (cpatch_2 > 0.42));
            }
        }

        // 5. LIVE WAVE SHADING — flat toon steps read straight off the 2D wave PDE.
        //    Back slopes darken one step, troughs deepen, rising (shoreward) faces lighten one
        //    step, steep crest fronts get a 1px bright rim, and high crests lighten further.
        //    In the shallow surf shelf the swell visibly shoals: heights and faces amplify as
        //    the water shallows, so incoming crests read taller and break harder near the sand.
        float wave_scale = (1.0 - (0.45 * pool_m));
        float shoal = (1.0 + (0.85 * (1.0 - smoothstep(0.10, 0.34, depth))));
        float wh_2 = ((phys_h * wave_scale) * shoal);
        float wgx = ((dh_dx * wave_scale) * shoal);
        float wgy = ((dh_dy * wave_scale) * shoal);
        if (((wgy < (-0.055)) && (wh_2 < 0.07))) {
            b_col = wave_step_color(b_col, ((ocean_shade(band_3) * 0.45) + (ocean_palette(band_3) * 0.55)), bed_amt_3, vec3(0.70, 0.80, 0.86), 0.92);
        }
        if ((wh_2 < (-0.16))) {
            b_col = wave_step_color(b_col, ((ocean_shade(band_3) * 0.58) + (ocean_palette(band_3) * 0.42)), bed_amt_3, vec3(0.62, 0.74, 0.82), 0.92);
        }
        if (((wgy > 0.05) && (wh_2 > 0.015))) {
            b_col = wave_step_color(b_col, ocean_lit(band_3), bed_amt_3, vec3(1.18, 1.12, 1.02), 0.86);
        }
        if (((wgy > 0.125) && (wh_2 > 0.07))) {
            vec3 rim_c_2 = (((band_3 <= 1)) ? (crest_hi_3) : ((((band_3 == 2)) ? (((ocean_lit(band_3) * 0.45) + (crest_hi_3 * 0.55))) : (((ocean_lit(band_3) * 0.75) + (crest_hi_3 * 0.25))))));

            b_col = wave_step_color(b_col, rim_c_2, bed_amt_3, vec3(1.30, 1.22, 1.08), 0.92);
        }
        if ((wh_2 > 0.34)) {
            vec3 high_c_2 = (((band_3 <= 2)) ? (((ocean_lit(band_3) * 0.55) + (crest_hi_3 * 0.45))) : (ocean_lit(band_3)));

            b_col = wave_step_color(b_col, high_c_2, bed_amt_3, vec3(1.22, 1.16, 1.05), 0.86);
        }

        // 5b. Caustic light-veins dance over the visible seabed / tide pool (palette tint on
        //     open water, sunlit veins over sand, shells and starfish).
        if (is_world) {
            float c_fade_4 = ((1.0 - smoothstep(0.18, 0.32, depth)) * smoothstep(0.02, 0.07, depth));
            float c_amt_3 = (c_fade_4 * clamp(caustics_strength, 0.0, 1.0));
            if (((beach_wc.y > 0.5) && (c_amt_3 > 0.01))) {
                vec3 c_water_2 = ((ocean_lit(band_3) * 0.5) + (ocean_palette(band_3) * 0.5));
                vec3 c_bed_2 = ((bed_4.rgb * 0.50) + (crest_hi_3 * 0.60));
                vec3 c_col_2 = mix(c_water_2, c_bed_2, clamp((bed_amt_3 * 1.45), 0.0, 1.0));
                b_col = mix(b_col, c_col_2, (0.42 * c_amt_3));
                if ((beach_wc.x > 0.5)) {
                    b_col = mix(b_col, c_col_2, (0.55 * c_amt_3));
                }
            }
        } else if (caustic_vein) {
            vec3 c_water_3 = (((pool_m > 0.35)) ? (((crest_hi_3 * 0.55) + (pool_tone * 0.45))) : (((ocean_lit(band_3) * 0.5) + (ocean_palette(band_3) * 0.5))));

            vec3 c_bed_3 = ((bed_4.rgb * 0.50) + (crest_hi_3 * 0.60));
            b_col = mix(b_col, mix(c_water_3, c_bed_3, clamp((bed_amt_3 * 1.45), 0.0, 1.0)), 0.90);
        }

        // 6. Foam: live PDE whitewater (breaking crests, rock collisions, splashes) in two crisp
        //    tones, eroded into broken lace by the shared lace field so it never fills a flat
        //    pale sheet. Break masks read the RAW wave field (no shoal boost) and only hug the
        //    steep shoreward faces of crests tall enough to actually break.
        float raw_h = (phys_h * wave_scale);
        float raw_gy = (dh_dy * wave_scale);
        float surf_m = ((1.0 - smoothstep(0.12, 0.30, depth)) * (1.0 - pool_m));
        float crest_face = ((smoothstep(0.14, 0.26, raw_gy) * smoothstep(0.14, 0.28, raw_h)) * surf_m);
        float lip_core = ((smoothstep(0.22, 0.36, raw_gy) * smoothstep(0.22, 0.38, raw_h)) * surf_m);
        float fs_2 = smoothstep(0.52, 0.86, foam_val);
        float brk = ((smoothstep(0.15, 0.30, raw_h) * (1.0 - smoothstep(0.16, 0.30, depth))) * smoothstep(0.08, 0.18, raw_gy));

        float amt = max(max((fs_2 * 0.90), (brk * 0.78)), (crest_face * 0.82));
        float lace_g = smoothstep(0.30, 0.60, lace_6);
        float field = (amt * lace_g);

        // 7. Scanline reflections of palms, headlands & boulders across the shallows and swell
        //    (upright objects only, kept off active foam).
        float scan_shift_4 = round((sin((((px.y * 0.42) + (t * 4.4)) - (wpos.x * 0.04))) * 1.5));
        if ((field <= 0.40)) {
            vec4 shore_refl_2 = reflect_shoreline_art(px_i, vec2(float(view_w), float(view_h)), t, dh_dx, scan_shift_4, vec3(0.86, 0.95, 0.90));

            b_col = mix(b_col, shore_refl_2.rgb, (shore_refl_2.a * (((exposure < 0.35)) ? (0.90) : (0.62))));
        }

        // 8. Warm glint lanes + rare 1px twinkles over open water (quantized, off foam).
        if (((((band_3 >= 3) && (d_s > 52.0)) && (ex_f > 0.5)) && (field < 0.30))) {
            float lf_3 = (((d_s + (1.8 * sin(((wpos.x * 0.021) + 1.0)))) + (tw_3 * 1.6)) / 32.0);
            float lane_3 = floor(lf_3);
            float lpos_3 = ((lf_3 - lane_3) * 32.0);
            if ((abs((lpos_3 - 3.0)) < 0.55)) {
                float alloc_3 = hash21(vec2(lane_3, 93.0));
                float sf_4 = (((wpos.x + (alloc_3 * 40.0)) + (tw_3 * 4.0)) / 8.0);
                float seg_4 = floor(sf_4);
                float sfr_3 = (sf_4 - seg_4);
                float shh_3 = hash21((vec2(seg_4, lane_3) + vec2(94.0, 0.0)));
                if (((((shh_3 > 0.58) && (fract(((t / 0.85) + (shh_3 * 7.0))) < 0.42)) && (sfr_3 > 0.25)) && (sfr_3 < 0.75))) {

                    b_col = glint_warm_2;
                }
            }
        }
        float tq7_3 = floor((t * 7.0));
        if (((((band_3 >= 2) && (d_s > 30.0)) && (ex_f > 0.4)) && (field < 0.30))) {
            vec2 twp = ((is_world) ? (wpx) : (px));
            float twk_3 = hash21((twp + vec2(95.0, 31.0)));
            float bl_3 = hash21(((twp + vec2((tq7_3 * 13.0), (tq7_3 * 17.0))) + vec2(96.0, 17.0)));
            if (((twk_3 > 0.9962) && (bl_3 > 0.55))) {
                b_col = spark_col_2;
            }
        }

        // 9. Foam tones (white core -> mint fringe; lacy holes everywhere, no flat fill).
        if ((field > 0.30)) {
            b_col = foam_mid_5;
        }
        if ((field > 0.62)) {
            b_col = foam_hi_6;
        }
        // Breaking front: a lacy bright cap on the steepest crest faces, with a thinner
        // froth fringe spilling down the face ahead of it.
        if (((lip_core > 0.50) && (lace_6 > 0.36))) {
            b_col = foam_hi_6;
        } else if ((((crest_face > 0.45) && ((1.0 - lip_core) > 0.30)) && (lace_6 > 0.48))) {
            b_col = foam_mid_5;
        }

        // 10. Wading / swimming character: scanline reflection + broken foam ring at the waist.
        float feet_x_4 = round(u_char_info.x);
        float feet_y_4 = round((u_char_info.y + (u_char_anim.z * 0.35)));
        float char_depth_4 = u_char_anim.w;
        bool char_swim_4 = (char_depth_4 > 0.36);
        bool char_in_water_4 = ((u_char_info.z > 0.5) && (u_char_anim.z < 1.5));
        float char_ry_3 = (px.y - feet_y_4);
        float refl_max_y_3 = ((char_swim_4) ? (9.0) : (16.0));
        if (((char_ry_3 >= 1.0) && (char_ry_3 <= (refl_max_y_3 + 2.0)))) {
            float rx_c_3 = ((px.x - feet_x_4) - scan_shift_4);
            float half_w_3 = ((char_swim_4) ? (mix(6.5, 4.0, (char_ry_3 / 11.0))) : (mix(5.5, 3.0, (char_ry_3 / 18.0))));

            float in_char_refl_3 = ((step(abs(rx_c_3), half_w_3) * step(1.0, char_ry_3)) * step(char_ry_3, refl_max_y_3));
            float scan_band_3 = step(0.0, sin(((char_ry_3 * 1.4) + (t * 5.4))));
            if (((in_char_refl_3 > 0.5) && (scan_band_3 > 0.5))) {
                vec3 cloak_c_3 = srgb_rgb(52.0, 128.0, 96.0);
                vec3 hood_c_3 = ((char_swim_4) ? (srgb_rgb(64.0, 138.0, 128.0)) : (srgb_rgb(156.0, 134.0, 102.0)));
                vec3 c_refl_3 = (((char_ry_3 > ((char_swim_4) ? (4.5) : (8.0)))) ? (hood_c_3) : (cloak_c_3));
                b_col = mix(b_col, c_refl_3, ((char_swim_4) ? (0.20) : (0.32)));
            }
        }
        if (char_in_water_4) {
            float ring_rx_4 = ((char_swim_4) ? (8.2) : (mix(5.5, 7.2, clamp((char_depth_4 / 0.36), 0.0, 1.0))));
            float ring_ry_4 = ((char_swim_4) ? (4.1) : (mix(2.6, 3.4, clamp((char_depth_4 / 0.36), 0.0, 1.0))));
            float ring_cy_4 = (feet_y_4 + ((char_swim_4) ? ((-3.0)) : ((-1.0))));
            float dx_r_4 = ((px.x - feet_x_4) / ring_rx_4);
            float dy_r_4 = ((px.y - ring_cy_4) / ring_ry_4);
            float dist_r_4 = sqrt(((dx_r_4 * dx_r_4) + (dy_r_4 * dy_r_4)));
            float pulse_r_4 = (1.0 + (0.07 * sin(((t * 4.4) + (atan(dy_r_4, dx_r_4) * 2.0)))));
            float ring_band_4 = step(abs((dist_r_4 - pulse_r_4)), 0.14);
            float ring_gap_4 = step(0.28, hash21(vec2(floor(px.x), (floor(px.y) + floor((t * 6.0))))));
            if (((ring_band_4 > 0.5) && (ring_gap_4 > 0.5))) {
                b_col = ((((dy_r_4 > 0.18) || char_swim_4)) ? (foam_hi_6) : (foam_mid_5));
            }
        }
        return vec4(b_col, world_alpha);
    }

    if (is_ocean) {
        // ------------------------------------------------------------------
        // OPEN OCEAN: dedicated water-only shot — full-frame mid/deep sea with
        // no shore, bounded only by depth contours, rolling swells and whitecaps.
        // ------------------------------------------------------------------
        float tw_4 = (floor((t * 12.0)) / 12.0);
        float tg_6 = (floor((t * 8.0)) / 8.0);
        vec3 foam_hi_7 = (srgb_rgb(250.0, 254.0, 252.0) * 1.45);
        vec3 foam_mid_6 = (srgb_rgb(212.0, 246.0, 246.0) * 1.18);
        vec3 crest_hi_4 = srgb_rgb(206.0, 250.0, 242.0);
        vec3 glint_warm_3 = srgb_rgb(255.0, 246.0, 206.0);
        vec3 spark_col_3 = srgb_rgb(238.0, 252.0, 248.0);

        // 1. Baked open-sea bathymetry: a mid → deep → abyss gradient with drifting wobble.
        float sea_wob_2 = ((vnoise(((wpos * 0.020) + vec2((t * 0.035), ((-t) * 0.028)))) - 0.5) * 0.022);
        float sea_depth = clamp(((depth + sea_wob_2) + ((is_world) ? ((bayer2x2_ordered(px) * 0.08)) : (0.0))), 0.0, 1.0);

        int band_4 = 0;
        band_4 += int(step(0.16, sea_depth));
        band_4 += int(step(0.35, sea_depth));
        band_4 += int(step(0.56, sea_depth));
        band_4 += int(step(0.77, sea_depth));
        vec3 b_col_2 = ocean_palette(band_4);

        float d_s_2 = (wpos.y + 150.0);

        // 2. Live PDE swell shading — the same flat toon steps as the beach surf.
        float wh_3 = phys_h;
        float wgy_2 = dh_dy;
        if (((wgy_2 < (-0.055)) && (wh_3 < 0.07))) {
            b_col_2 = ((ocean_shade(band_4) * 0.45) + (ocean_palette(band_4) * 0.55));
        }
        if ((wh_3 < (-0.16))) {
            b_col_2 = ((ocean_shade(band_4) * 0.58) + (ocean_palette(band_4) * 0.42));
        }
        if (((wgy_2 > 0.05) && (wh_3 > 0.015))) {
            b_col_2 = ocean_lit(band_4);
        }
        if (((wgy_2 > 0.125) && (wh_3 > 0.07))) {
            if ((band_4 <= 1)) {
                b_col_2 = crest_hi_4;
            } else if ((band_4 == 2)) {
                b_col_2 = ((ocean_lit(band_4) * 0.45) + (crest_hi_4 * 0.55));
            } else {
                b_col_2 = ((ocean_lit(band_4) * 0.75) + (crest_hi_4 * 0.25));
            }
        }
        if ((wh_3 > 0.34)) {
            if ((band_4 <= 2)) {
                b_col_2 = ((ocean_lit(band_4) * 0.55) + (crest_hi_4 * 0.45));
            } else {
                b_col_2 = ocean_lit(band_4);
            }
        }

        // 3. Sparse whitecaps on the steepest live crests, eroded through the lace field.
        float lace_7 = beach_lace(((is_world) ? (world_lace_px(wpx)) : (px)), tg_6);
        float fs_3 = smoothstep(0.46, 0.80, foam_val);
        float cap = (smoothstep(0.46, 0.68, wh_3) * smoothstep(0.10, 0.22, wgy_2));
        float amt_2 = max(fs_3, (cap * 0.72));
        float field_2 = (amt_2 + (0.58 * (lace_7 - 0.5)));

        // 4. Warm glint lanes + rare 1px twinkles over open water (quantized, off foam).
        if (((band_4 >= 3) && (field_2 < 0.30))) {
            float lf_4 = (((d_s_2 + (1.8 * sin(((wpos.x * 0.021) + 1.0)))) + (tw_4 * 1.6)) / 32.0);
            float lane_4 = floor(lf_4);
            float lpos_4 = ((lf_4 - lane_4) * 32.0);
            if ((abs((lpos_4 - 3.0)) < 0.55)) {
                float alloc_4 = hash21(vec2(lane_4, 93.0));
                float sf_5 = (((wpos.x + (alloc_4 * 40.0)) + (tw_4 * 4.0)) / 8.0);
                float seg_5 = floor(sf_5);
                float sfr_4 = (sf_5 - seg_5);
                float shh_4 = hash21((vec2(seg_5, lane_4) + vec2(94.0, 0.0)));
                if (((((shh_4 > 0.58) && (fract(((t / 0.85) + (shh_4 * 7.0))) < 0.42)) && (sfr_4 > 0.25)) && (sfr_4 < 0.75))) {

                    b_col_2 = glint_warm_3;
                }
            }
        }
        float tq7_4 = floor((t * 7.0));
        if (((band_4 >= 2) && (field_2 < 0.30))) {
            vec2 twp_2 = ((is_world) ? (wpx) : (px));
            float twk_4 = hash21((twp_2 + vec2(95.0, 31.0)));
            float bl_4 = hash21(((twp_2 + vec2((tq7_4 * 13.0), (tq7_4 * 17.0))) + vec2(96.0, 17.0)));
            if (((twk_4 > 0.9962) && (bl_4 > 0.55))) {
                b_col_2 = spark_col_3;
            }
        }
        if ((field_2 < 0.30)) {
            float pde_glint_2 = sparkle_hit(px_i, view_w, view_h, qt, sparkle_thresh);
            if ((pde_glint_2 > 0.5)) {
                b_col_2 = spark_col_3;
            }
        }

        // 5. Foam tones (white core -> mint fringe).
        if ((field_2 > 0.44)) {
            b_col_2 = foam_mid_6;
        }
        if ((field_2 > 0.62)) {
            b_col_2 = foam_hi_7;
        }

        // 6. Swimming character: scanline reflection + broken foam ring.
        float scan_shift_5 = round((sin((((px.y * 0.42) + (t * 4.4)) - (wpos.x * 0.04))) * 1.5));
        float feet_x_5 = round(u_char_info.x);
        float feet_y_5 = round((u_char_info.y + (u_char_anim.z * 0.35)));
        float char_depth_5 = u_char_anim.w;
        bool char_swim_5 = (char_depth_5 > 0.36);
        bool char_in_water_5 = ((u_char_info.z > 0.5) && (u_char_anim.z < 1.5));
        float char_ry_4 = (px.y - feet_y_5);
        float refl_max_y_4 = ((char_swim_5) ? (9.0) : (16.0));
        if (((char_ry_4 >= 1.0) && (char_ry_4 <= (refl_max_y_4 + 2.0)))) {
            float rx_c_4 = ((px.x - feet_x_5) - scan_shift_5);
            float half_w_4 = ((char_swim_5) ? (mix(6.5, 4.0, (char_ry_4 / 11.0))) : (mix(5.5, 3.0, (char_ry_4 / 18.0))));

            float in_char_refl_4 = ((step(abs(rx_c_4), half_w_4) * step(1.0, char_ry_4)) * step(char_ry_4, refl_max_y_4));
            float scan_band_4 = step(0.0, sin(((char_ry_4 * 1.4) + (t * 5.4))));
            if (((in_char_refl_4 > 0.5) && (scan_band_4 > 0.5))) {
                vec3 cloak_c_4 = srgb_rgb(52.0, 128.0, 96.0);
                vec3 hood_c_4 = ((char_swim_5) ? (srgb_rgb(64.0, 138.0, 128.0)) : (srgb_rgb(156.0, 134.0, 102.0)));
                vec3 c_refl_4 = (((char_ry_4 > ((char_swim_5) ? (4.5) : (8.0)))) ? (hood_c_4) : (cloak_c_4));
                b_col_2 = mix(b_col_2, c_refl_4, ((char_swim_5) ? (0.20) : (0.32)));
            }
        }
        if (char_in_water_5) {
            float ring_rx_5 = ((char_swim_5) ? (8.2) : (mix(5.5, 7.2, clamp((char_depth_5 / 0.36), 0.0, 1.0))));
            float ring_ry_5 = ((char_swim_5) ? (4.1) : (mix(2.6, 3.4, clamp((char_depth_5 / 0.36), 0.0, 1.0))));
            float ring_cy_5 = (feet_y_5 + ((char_swim_5) ? ((-3.0)) : ((-1.0))));
            float dx_r_5 = ((px.x - feet_x_5) / ring_rx_5);
            float dy_r_5 = ((px.y - ring_cy_5) / ring_ry_5);
            float dist_r_5 = sqrt(((dx_r_5 * dx_r_5) + (dy_r_5 * dy_r_5)));
            float pulse_r_5 = (1.0 + (0.07 * sin(((t * 4.4) + (atan(dy_r_5, dx_r_5) * 2.0)))));
            float ring_band_5 = step(abs((dist_r_5 - pulse_r_5)), 0.14);
            float ring_gap_5 = step(0.28, hash21(vec2(floor(px.x), (floor(px.y) + floor((t * 6.0))))));
            if (((ring_band_5 > 0.5) && (ring_gap_5 > 0.5))) {
                b_col_2 = ((((dy_r_5 > 0.18) || char_swim_5)) ? (foam_hi_7) : (foam_mid_6));
            }
        }
        // 6b. Broken shoreline reflections (headland cliffs, palms, boulders) across the swell.
        vec4 shore_refl_3 = reflect_shoreline_art(px_i, vec2(float(view_w), float(view_h)), t, dh_dx, scan_shift_5, vec3(0.86, 0.95, 1.0));

        b_col_2 = mix(b_col_2, shore_refl_3.rgb, shore_refl_3.a);
        b_col_2 = sky_reflect(b_col_2, pos, depth, dh_dx, dh_dy, t, y_scale, vec2(float(view_w), float(view_h)));

        // (open-world ocean uses the unified coastal+ocean branch above)
        return vec4(b_col_2, world_alpha);
    }

    if (is_swamp) {
        // ------------------------------------------------------------------
        // GLOAMFEN SWAMP: warm silty shoals sinking into peaty teal blackwater.
        // Layers: hue-shifted depth bands -> refracted silt -> toon ripple
        // steps -> tea-stained sky reflection -> broken tree reflections ->
        // baked duckweed/algae mats (flow_tex) -> sunlit wavelets -> character
        // reflection & scum ring -> thin shore meniscus + wake foam -> glints.
        // ------------------------------------------------------------------
        float tc_2 = (floor((t * 6.0)) / 6.0);
        float qt8 = (floor((t * 8.0)) / 8.0);
        vec3 foam_hi_8 = srgb_rgb(232.0, 228.0, 176.0);
        // pale sunlit froth
        vec3 foam_mid_7 = srgb_rgb(190.0, 190.0, 138.0);
        vec3 crest_hi_5 = srgb_rgb(214.0, 219.0, 144.0);
        // sunlit ripple crest
        vec3 glint_col = srgb_rgb(244.0, 240.0, 190.0);
        vec3 shore_hi = srgb_rgb(196.0, 190.0, 128.0);
        vec3 duck_sun_2 = srgb_rgb(206.0, 224.0, 128.0);
        vec3 duck_hi_2 = srgb_rgb(170.0, 198.0, 102.0);
        vec3 duck_mid_2 = srgb_rgb(128.0, 162.0, 82.0);
        vec3 duck_shad_2 = srgb_rgb(82.0, 114.0, 64.0);
        vec3 duck_deep_2 = srgb_rgb(56.0, 84.0, 56.0);
        vec3 algae_col_2 = srgb_rgb(98.0, 128.0, 78.0);
        // Swamps are still blackwater in the open world: no ambient swell, no PDE wave
        // band wobble and no ripple steps (the fixed Swamp scene keeps its slow swell).
        float swamp_amp = ((is_world) ? (0.0) : (((ambient_on) ? ((ambient_amp * 0.62)) : (0.02))));
        float sw = ((is_world) ? (0.0) : (swell_height(wpos, t, y_scale)));
        float total_h = (phys_h + (sw * swamp_amp));

        // 1. Murky depth bands: silt-olive shoal -> olive -> green-teal -> teal -> blackwater.
        float contour_drift = ((vnoise(((wpos * 0.020) + vec2((t * 0.020), ((-t) * 0.016)))) - 0.5) * 0.030);
        float live_contour = (((is_world) ? (0.0) : (((((sw * swamp_amp) * 4.0) + (phys_h * 0.85)) * 0.085))) + contour_drift);

        float dither = ((is_world) ? (0.0) : (((bayer_on) ? ((bayer2x2_ordered(px) * 0.036)) : (0.0))));

        float d_band_2 = clamp(((depth - live_contour) + dither), 0.0, 1.0);
        int band_5 = 0;
        band_5 += int(step(0.07, d_band_2));
        band_5 += int(step(0.17, d_band_2));
        band_5 += int(step(0.29, d_band_2));
        band_5 += int(step(0.46, d_band_2));
        band_5 = min(band_5, 4);

        vec3 water_col = ((is_world) ? (world_swamp_palette(band_5)) : (swamp_palette(band_5)));
        if ((shadow_hit > 0.5)) {
            water_col = ((is_world) ? (world_swamp_palette(min((band_5 + 1), 4))) : (swamp_palette(min((band_5 + 1), 4))));
        }

        // 2. Shallow bed: warm sandy silt, pebbles, roots & weeds show through the two
        //    shallowest bands with murky tea-stained absorption.
        vec4 bed_5 = sample_water_bed(px_i, dh_dx, dh_dy, depth, shadow_hit, t, vec2(float(view_w), float(view_h)), vec2(1.0, 0.0), vec3(0.72, 0.84, 0.68));

        float murk = (((band_5 == 0)) ? (0.30) : (0.62));
        float sw_fade_2 = (1.0 - smoothstep(0.10, 0.26, depth));
        float bed_amt_4 = ((is_world) ? (clamp((((bed_5.a * murk) * sw_fade_2) * 1.35), 0.0, 0.62)) : (clamp((((bed_5.a * murk) * sw_fade_2) * 1.6), 0.0, 0.80)));

        vec3 sw_shoal_tint = ((is_world) ? (world_swamp_palette(0)) : (swamp_palette(0)));
        water_col = mix(water_col, mix(bed_5.rgb, sw_shoal_tint, 0.30), bed_amt_4);

        // 3. Flat toon ripple steps from the live PDE (crisp whole-band steps).
        if ((((!is_world) && (dh_dy < (-0.045))) && (phys_h < 0.05))) {
            water_col = swamp_palette(min((band_5 + 1), 4));
        }
        if (((!is_world) && (phys_h < (-0.11)))) {
            water_col = swamp_palette(min((band_5 + 1), 4));
        }
        if ((((!is_world) && (dh_dy > 0.045)) && (phys_h > 0.01))) {
            water_col = swamp_palette(max((band_5 - 1), 0));
        }
        if ((((!is_world) && (dh_dy > 0.11)) && (phys_h > 0.06))) {
            water_col = (((band_5 <= 1)) ? (mix(swamp_palette(max((band_5 - 1), 0)), crest_hi_5, 0.55)) : (crest_hi_5));
        }
        float is_crest = (step(0.28, (-dh_dy)) + step(0.34, total_h));
        if ((((is_crest > 0.5) && (band_5 > 0)) && (!is_world))) {
            water_col = ((((band_5 == 1) && (total_h > 0.40))) ? (crest_hi_5) : (mix(water_col, crest_hi_5, 0.55)));
        }

        // 4. Real sky reflection: a tea-stained mirror over open deep water.
        if ((u_sky_params.x > 0.5)) {
            vec2 pond_r = max(u_cenote_bounds.zw, vec2(1.0, 1.0));
            vec2 rel = ((pos - u_cenote_bounds.xy) / pond_r);
            float persp = u_sky_params.w;
            float se = 1.5;
            float sw_dx = ((is_world) ? (0.0) : (((swell_height((wpos + vec2(se, 0.0)), t, y_scale) - swell_height((wpos - vec2(se, 0.0)), t, y_scale)) / (2.0 * se))));

            float sw_dy = ((is_world) ? (0.0) : (((swell_height((wpos + vec2(0.0, se)), t, y_scale) - swell_height((wpos - vec2(0.0, se)), t, y_scale)) / (2.0 * se))));

            float swell_gain = ((ambient_on) ? (3.0) : (0.0));
            float tilt = u_sky_params.z;
            float slope_x = ((dh_dx * tilt) + ((sw_dx * swamp_amp) * swell_gain));
            float slope_z = ((dh_dy * tilt) + ((sw_dy * swamp_amp) * swell_gain));
            vec4 mirror = sky_mirror_ray(rel, persp, slope_x, slope_z);
            float rc = u_sky_rot.x;
            float rs = u_sky_rot.y;
            vec3 sky_dir_raw = mirror.xyz;
            vec3 sky_dir = vec3(((sky_dir_raw.x * rc) - (sky_dir_raw.z * rs)), sky_dir_raw.y, ((sky_dir_raw.x * rs) + (sky_dir_raw.z * rc)));

            vec3 sky_raw = reflected_sky(sky_dir);
            float sky_l = dot(sky_raw, vec3(0.2126, 0.7152, 0.0722));
            vec3 sky_tinted = (mix(sky_raw, (vec3(sky_l) * vec3(0.82, 1.0, 0.86)), 0.45) * vec3(0.86, 0.96, 0.90));

            float fresnel = (0.06 + (0.94 * pow((1.0 - mirror.w), 5.0)));
            float refl_amt = clamp(((u_sky_params.y * (0.30 + (fresnel * 2.1))) * smoothstep(0.09, 0.38, depth)), 0.0, 0.66);

            water_col = mix(water_col, sky_tinted, refl_amt);
        }
        if (is_world) {
            water_col = world_depth_grade(water_col, depth);
        }
        // 4b. Open-world subtle jade-olive caustic glints in the shallowest silt.
        if ((((is_world && (caustics_strength > 0.01)) && (depth < 0.22)) && (shadow_hit < 0.5))) {
            vec2 wc_2 = world_caustic(wpos, (t * 0.6), 5.3, y_scale);
            float c_fade_5 = ((1.0 - smoothstep(0.10, 0.22, depth)) * smoothstep(0.02, 0.06, depth));
            float c_amt_4 = (c_fade_5 * clamp(caustics_strength, 0.0, 1.0));
            if (((wc_2.y > 0.14) && (c_amt_4 > 0.01))) {
                vec3 c_col_3 = mix(world_swamp_palette(max((band_5 - 1), 0)), srgb_rgb(138.0, 188.0, 142.0), 0.35);
                water_col = mix(water_col, c_col_3, clamp(((wc_2.y * 0.34) * c_amt_4), 0.0, 0.34));
            }
        }

        // 5. Broken scanline reflections of cypress/willow/snag & mossy rocks, tinted green-teal.
        float scan_shift_6 = round((sin(((px.y * 0.42) + (t * 3.6))) * 1.5));
        vec4 shore_refl_4 = reflect_shoreline_art(px_i, vec2(float(view_w), float(view_h)), t, dh_dx, scan_shift_6, vec3(0.66, 0.80, 0.68));

        water_col = mix(water_col, shore_refl_4.rgb, ((shore_refl_4.a * smoothstep(0.05, 0.16, depth)) * 0.90));

        // 6. Baked duckweed / algae mats from `flow_tex` (R=density, G=highlight, B=algae).
        ivec2 v_off = ivec2(int(round((dh_dx * 1.2))), int(round((dh_dy * 1.2))));
        ivec2 v_px_2 = clamp((px_i + v_off), ivec2(0), ivec2((view_w - 1), (view_h - 1)));
        vec4 veg_2 = texelFetch(flow_tex, v_px_2, 0);
        float on_scum = 0.0;
        if ((veg_2.b > 0.24)) {
            float alg_amt = (((veg_2.b > 0.55)) ? (0.40) : (0.20));
            water_col = mix(water_col, algae_col_2, alg_amt);
        }
        if ((veg_2.r > 0.22)) {
            vec2 v_world_2 = (vec2(v_px_2) + u_world_origin.xy);
            float spk_2 = hash21(v_world_2);
            vec2 cell = floor((v_world_2 * 0.5));
            float cell2_2 = hash21((cell + vec2(3.1, 7.7)));
            if ((veg_2.r > 0.30)) {
                vec3 dcol_2 = duck_shad_2;
                if ((veg_2.r > 0.78)) {
                    dcol_2 = duck_hi_2;
                } else if ((veg_2.r > 0.52)) {
                    dcol_2 = duck_mid_2;
                } else if ((veg_2.r > 0.40)) {
                    dcol_2 = duck_shad_2;
                } else {
                    dcol_2 = duck_deep_2;
                }
                if (((veg_2.g > 0.66) && (cell2_2 > 0.30))) {
                    dcol_2 = duck_hi_2;
                }
                if (((veg_2.g > 0.84) && (cell2_2 > 0.42))) {
                    dcol_2 = duck_sun_2;
                }
                if (((cell2_2 < 0.10) && (veg_2.r < 0.70))) {
                    // tiny open-water pinhole inside the mat
                } else {
                    if ((cell2_2 > 0.96)) {
                        dcol_2 = duck_sun_2;
                    } else if (((cell2_2 > 0.90) && (veg_2.r > 0.45))) {
                        dcol_2 = duck_hi_2;
                    }
                    water_col = dcol_2;
                    on_scum = 1.0;
                }
            } else if ((spk_2 > 0.35)) {
                // Stray fringe specks drifting around the mats.
                water_col = (((spk_2 > 0.62)) ? (duck_mid_2) : (duck_shad_2));
                on_scum = 1.0;
            }
        }

        // 7. Slow sunlit wavelets drifting across open water (skip under mats/shadow).
        if (((((on_scum < 0.5) && (shadow_hit < 0.5)) && (band_5 >= 1)) && (!is_world))) {
            float dens1 = (((band_5 >= 2)) ? (0.26) : (0.16));
            float r1 = wave_ribbon(wpos, t, 1.37, 10.0, 4.2, dens1);
            float r2 = wave_ribbon(wpos, t, 2.91, 14.0, 2.8, (dens1 * 0.8));
            if ((max(r1, r2) > 0.5)) {
                water_col = ((((band_5 <= 1) && (r1 > 0.5))) ? (duck_sun_2) : (crest_hi_5));
                float tip = hash21((vec2(floor((wpx.x / 2.0)), floor((wpx.y / 2.0))) + vec2((qt8 * 1.31), (qt8 * 0.73))));

                if ((tip > 0.986)) {
                    water_col = glint_col;
                }
            }
        }

        // 8. Character reflection + crisp broken waterline ring in scum tones.
        float feet_x_6 = round(u_char_info.x);
        float feet_y_6 = round((u_char_info.y + (u_char_anim.z * 0.35)));
        float char_depth_6 = u_char_anim.w;
        bool char_swim_6 = (char_depth_6 > 0.36);
        bool char_in_water_6 = ((u_char_info.z > 0.5) && (u_char_anim.z < 1.5));
        float rel_y = (px.y - feet_y_6);
        float refl_max_y_5 = ((char_swim_6) ? (9.0) : (16.0));
        if (((rel_y >= 1.0) && (rel_y <= (refl_max_y_5 + 2.0)))) {
            float rx_c_5 = ((px.x - feet_x_6) - scan_shift_6);
            float half_w_5 = ((char_swim_6) ? (mix(6.5, 4.0, (rel_y / 11.0))) : (mix(5.5, 3.0, (rel_y / 18.0))));

            float in_char_refl_5 = ((step(abs(rx_c_5), half_w_5) * step(1.0, rel_y)) * step(rel_y, refl_max_y_5));
            float scan_band_5 = step(0.0, sin(((rel_y * 1.4) + (t * 4.6))));
            if (((in_char_refl_5 > 0.5) && (scan_band_5 > 0.5))) {
                vec3 mire_tint = vec3(0.74, 0.84, 0.68);
                vec3 cloak_c_5 = (srgb_rgb(52.0, 128.0, 96.0) * mire_tint);
                vec3 hood_c_5 = (((char_swim_6) ? (srgb_rgb(64.0, 138.0, 128.0)) : (srgb_rgb(156.0, 134.0, 102.0))) * mire_tint);

                vec3 c_refl_5 = (((rel_y > ((char_swim_6) ? (4.5) : (8.0)))) ? (hood_c_5) : (cloak_c_5));
                water_col = mix(water_col, c_refl_5, ((char_swim_6) ? (0.20) : (0.34)));
            }
        }
        if (char_in_water_6) {
            float ring_rx_6 = ((char_swim_6) ? (8.2) : (mix(5.5, 7.2, clamp((char_depth_6 / 0.36), 0.0, 1.0))));
            float ring_ry_6 = ((char_swim_6) ? (4.1) : (mix(2.6, 3.4, clamp((char_depth_6 / 0.36), 0.0, 1.0))));
            float ring_cy_6 = (feet_y_6 + ((char_swim_6) ? ((-3.0)) : ((-1.0))));
            float dx_r_6 = ((px.x - feet_x_6) / ring_rx_6);
            float dy_r_6 = ((px.y - ring_cy_6) / ring_ry_6);
            float dist_r_6 = sqrt(((dx_r_6 * dx_r_6) + (dy_r_6 * dy_r_6)));
            float pulse_r_6 = (1.0 + (0.07 * sin(((t * 4.4) + (atan(dy_r_6, dx_r_6) * 2.0)))));
            float ring_band_6 = step(abs((dist_r_6 - pulse_r_6)), 0.14);
            float ring_gap_6 = step(0.28, hash21(vec2(floor(px.x), (floor(px.y) + floor((t * 6.0))))));
            if (((ring_band_6 > 0.5) && (ring_gap_6 > 0.5))) {
                water_col = ((((dy_r_6 > 0.18) || char_swim_6)) ? (foam_hi_8) : (crest_hi_5));
            }
        }

        // 9. Thin, slow shoreline meniscus + live-PDE wake/splash foam (no broad pale ring).
        float shore_angle = atan((pos.y - u_cenote_bounds.y), (pos.x - u_cenote_bounds.x));
        float shore_phase = (((t * 1.05) + ((is_world) ? (0.0) : ((shore_angle * 2.0)))) + (vnoise((wpos * 0.055)) * 5.2));

        float surge_2 = (0.5 + (0.5 * sin(shore_phase)));
        float wave_surge = ((is_world) ? (0.0) : ((min(max(phys_h, 0.0), 0.8) * 0.010)));
        float reach_3 = ((shore_foam_base * (0.26 + (0.14 * surge_2))) + wave_surge);
        float sw_shore_d = ((is_world) ? (depth_raw) : (depth));
        float main_rim = (step(sw_shore_d, reach_3) * ((is_world) ? (step(0.34, beach_lace(world_lace_px(wpx), (floor((t * 8.0)) / 8.0)))) : (1.0)));

        vec2 lace_cell = (floor((((is_world) ? (wpx) : (px)) * 0.5)) + vec2(floor((t * 2.0)), 0.0));
        float lace_8 = ((step(0.56, surge_2) * step(sw_shore_d, (reach_3 * 1.25))) * step(0.62, hash21(lace_cell)));
        float ripple_foam = step(((is_world) ? ((crest_thresh + 0.34)) : (crest_thresh)), foam_val);
        if ((main_rim > 0.5)) {
            water_col = (((surge_2 > 0.63)) ? (foam_mid_7) : (shore_hi));
        } else if ((lace_8 > 0.5)) {
            water_col = shore_hi;
        }
        if ((ripple_foam > 0.5)) {
            water_col = (((foam_val > (crest_thresh + 0.15))) ? (foam_hi_8) : (foam_mid_7));
        }

        // 10. Rare bright sun glints on clean open water.
        if ((((((((main_rim < 0.5) && (lace_8 < 0.5)) && (ripple_foam < 0.5)) && (on_scum < 0.5)) && (shadow_hit < 0.5)) && (band_5 >= 1)) && (depth < 0.62))) {

            float gp = hash21((vec2(floor((wpx.x / 2.0)), wpx.y) + vec2((tc_2 * 2.13), (tc_2 * 4.37))));
            if ((gp > 0.9968)) {
                water_col = glint_col;
            }
        }
        // Subtle grounded contact shadow beneath broad floating lily pads.
        if ((((on_scum < 0.5) && (ripple_foam < 0.5)) && (lily_pad_shadow(px_i, view_w, view_h) > 0.5))) {
            water_col = (water_col * 0.74);
        }
        return vec4(water_col, world_alpha);
    }

    // Lakes / ponds / cenotes are calm in the open world: no ocean swell and no PDE wave
    // band wobble (the fixed Pond/Cenote scenes keep their ambient swell).
    float sw_amp = ((is_world) ? (0.0) : (((ambient_on) ? (ambient_amp) : (0.02))));
    float sw_2 = ((is_world) ? (0.0) : (swell_height(wpos, t, y_scale)));
    float total_h_2 = (phys_h + (sw_2 * sw_amp));

    // Living depth contour: ambient swell + live PDE wave height push band boundaries around,
    // and a slow low-frequency drift keeps the deep cenote edge breathing organically.
    float contour_drift_2 = ((vnoise(((wpos * 0.022) + vec2((t * 0.03), ((-t) * 0.025)))) - 0.5) * 0.028);
    float live_contour_2 = (((is_world) ? (0.0) : (((((sw_2 * sw_amp) * 4.5) + (phys_h * 0.85)) * 0.095))) + contour_drift_2);

    float dither_2 = ((is_world) ? (0.0) : (((bayer_on) ? ((bayer2x2_ordered(px) * 0.048)) : (0.0))));

    float d_band_3 = clamp(((depth - live_contour_2) + dither_2), 0.0, 1.0);

    int band_6 = 0;
    band_6 += int(step(0.16, d_band_3));
    band_6 += int(step(0.35, d_band_3));
    band_6 += int(step(0.56, d_band_3));
    band_6 += int(step(0.77, d_band_3));

    float r_n = texelFetch(meta_tex, clamp((px_i + ivec2(0, (-1))), ivec2(0), ivec2((view_w - 1), (view_h - 1))), 0).g;
    float r_s = texelFetch(meta_tex, clamp((px_i + ivec2(0, 1)), ivec2(0), ivec2((view_w - 1), (view_h - 1))), 0).g;
    float r_w = texelFetch(meta_tex, clamp((px_i + ivec2((-1), 0)), ivec2(0), ivec2((view_w - 1), (view_h - 1))), 0).g;
    float r_e = texelFetch(meta_tex, clamp((px_i + ivec2(1, 0)), ivec2(0), ivec2((view_w - 1), (view_h - 1))), 0).g;
    float shelf_slope = max(abs((r_e - r_w)), abs((r_s - r_n)));
    float on_ledge = ((is_world) ? (0.0) : (((step(0.032, shelf_slope) * step(0.24, depth)) * step(depth, 0.65))));

    float is_caustic = 0.0;
    vec2 wc_3 = vec2(0.0, 0.0);
    if (((caustics_strength > 0.01) && (shadow_hit < 0.5))) {
        if (is_world) {
            if ((depth < 0.44)) {
                vec2 c_shift = vec2(round((dh_dx * 2.0)), round((dh_dy * 2.0)));
                wc_3 = world_caustic((wpos + c_shift), t, 1.3, y_scale);
            }
        } else if ((depth < 0.35)) {
            vec2 c_shift_2 = vec2(round((dh_dx * 2.0)), round((dh_dy * 2.0)));
            vec2 c_uv = vec2(((wpos.x + c_shift_2.x) * 0.048), (((wpos.y + c_shift_2.y) / y_scale) * 0.048));
            float v1 = voronoi_caustic((c_uv + vec2((t * 0.14), ((-t) * 0.08))), (t * 1.1));
            float v2 = voronoi_caustic((((c_uv * 1.38) + vec2(((-t) * 0.10), (t * 0.12))) + 3.1), (t * 0.9));
            float edge_v = min(v1, v2);
            is_caustic = (((step(edge_v, 0.08) * (1.0 - step(0.35, depth))) * step(0.04, depth)) * (1.0 - shadow_hit));
        }
    }

    vec3 water_col_2 = depth_palette(band_6);
    if (((shadow_hit > 0.5) || (on_ledge > 0.5))) {
        water_col_2 = depth_palette(min((band_6 + 1), 4));
    }
    // Sky mirror sits on the base water body only: bed, caustics, kelp, ribbons, reflections
    // and shore foam are layered on top so the mirror stays a deep-water effect.
    if ((u_sky_params.x > 0.5)) {
        water_col_2 = sky_reflect(water_col_2, pos, depth, dh_dx, dh_dy, t, y_scale, vec2(float(view_w), float(view_h)));
    }
    if (is_world) {
        water_col_2 = world_depth_grade(water_col_2, depth);
    }

    // 3. Refracted / absorbed underwater bed (sand ripples, pebbles, stones, weeds).
    vec4 bed_6 = sample_water_bed(px_i, dh_dx, dh_dy, depth, shadow_hit, t, vec2(float(view_w), float(view_h)), vec2(1.0, 0.0), vec3(0.52, 0.86, 0.92));

    float bed_amt_5 = bed_6.a;
    water_col_2 = mix(water_col_2, bed_6.rgb, bed_amt_5);

    // 4. Depth-stepped caustic light-net: crisp +1 palette lift with soft sunlit knots.
    if (is_world) {
        float c_fade_6 = ((1.0 - smoothstep(0.24, 0.44, depth)) * smoothstep(0.02, 0.06, depth));
        float c_amt_5 = (c_fade_6 * clamp(caustics_strength, 0.0, 1.0));
        if (((wc_3.y > 0.10) && (c_amt_5 > 0.01))) {
            vec3 c_water_4 = (((band_6 == 0)) ? (color_crest_hi) : (depth_palette(max((band_6 - 1), 0))));
            water_col_2 = mix(water_col_2, c_water_4, clamp(((wc_3.y * 0.66) * c_amt_5), 0.0, 0.66));
        }
        if (((wc_3.x > 0.18) && (c_amt_5 > 0.01))) {
            vec3 hi_c_2 = mix(depth_palette(0), color_crest_hi, 0.60);
            water_col_2 = mix(water_col_2, hi_c_2, clamp(((wc_3.x * 0.56) * c_amt_5), 0.0, 0.56));
        }
    } else if ((is_caustic > 0.5)) {
        vec3 c_water_5 = (((band_6 == 0)) ? (color_crest_hi) : (depth_palette(max((band_6 - 1), 0))));
        vec3 c_bed_4 = ((bed_6.rgb * 0.52) + (color_crest_hi * 0.58));
        water_col_2 = mix(water_col_2, mix(c_water_5, c_bed_4, clamp((bed_amt_5 * 1.4), 0.0, 1.0)), 0.92);
    }

    // Procedural two-tone swaying submerged flora driven by live `meta_tex` depth & `flow_params.w`
    // (emerald kelp plumes in Cenote; softer olive-emerald hornwort / pondweed tufts in Pond).
    if (is_cenote) {
        vec2 k_px = (px + vec2(round((dh_dx * 1.5)), round((dh_dy * 1.5))));
        vec2 kelp = procedural_swaying_tufts(k_px, t, 34.0, 26.0, 0.30, 4, 19.0, 0.12, 0.46, 1.0, false, (7.3 + (u_flow_params.w * 0.13)), view_w, view_h);

        if (((kelp.x > 0.5) && (band_6 <= 2))) {
            bool warm_tint = (hash21((floor((k_px / 34.0)) + vec2(3.1, 9.7))) > 0.72);
            vec3 k_lo = (((band_6 == 2)) ? (srgb_rgb(16.0, 72.0, 78.0)) : (srgb_rgb(24.0, 98.0, 90.0)));
            vec3 k_mid = (((band_6 == 2)) ? (srgb_rgb(26.0, 108.0, 98.0)) : (srgb_rgb(44.0, 146.0, 114.0)));
            vec3 k_hi = (((warm_tint && (band_6 <= 1))) ? (srgb_rgb(198.0, 138.0, 142.0)) : ((((band_6 == 2)) ? (srgb_rgb(56.0, 146.0, 118.0)) : (srgb_rgb(92.0, 192.0, 134.0)))));

            water_col_2 = (((kelp.y > 0.72)) ? (k_hi) : ((((kelp.y > 0.34)) ? (k_mid) : (k_lo))));
        }
    } else if (is_pond) {
        vec2 p_px = (px + vec2(round((dh_dx * 1.2)), round((dh_dy * 1.2))));
        vec2 pw_2 = procedural_swaying_tufts(p_px, (t * 0.8), 32.0, 24.0, 0.28, 3, 13.0, 0.08, 0.36, 1.0, false, (43.1 + (u_flow_params.w * 0.23)), view_w, view_h);

        if (((pw_2.x > 0.5) && (band_6 <= 2))) {
            vec3 p_lo = (((band_6 == 2)) ? (srgb_rgb(20.0, 72.0, 72.0)) : (srgb_rgb(30.0, 96.0, 82.0)));
            vec3 p_mid = (((band_6 == 2)) ? (srgb_rgb(34.0, 106.0, 88.0)) : (srgb_rgb(56.0, 144.0, 98.0)));
            vec3 p_hi = (((band_6 == 2)) ? (srgb_rgb(66.0, 144.0, 108.0)) : (srgb_rgb(108.0, 188.0, 118.0)));
            water_col_2 = mix(water_col_2, (((pw_2.y > 0.72)) ? (p_hi) : ((((pw_2.y > 0.34)) ? (p_mid) : (p_lo)))), 0.82);
        }
    }

    // Shoreline & object mirror (Pond / Cenote): baked trees, rocks, cliffs and bank grass
    // across the shore row are reflected in the deep water as well as the shallows.
    float scan_shift_7 = round((sin(((px.y * 0.4) + (t * 4.0))) * 1.5));
    vec4 shore_refl_5 = reflect_shoreline_art(px_i, vec2(float(view_w), float(view_h)), t, dh_dx, scan_shift_7, vec3(0.88, 0.96, 0.92));

    water_col_2 = mix(water_col_2, shore_refl_5.rgb, shore_refl_5.a);

    // Fish are now simulated with boids schooling, fleeing, and live ripples in src/waterflock.rs!
    float feet_x_7 = round(u_char_info.x);
    float feet_y_7 = round((u_char_info.y + (u_char_anim.z * 0.35)));
    float char_depth_7 = u_char_anim.w;
    bool char_swim_7 = (char_depth_7 > 0.36);
    bool char_in_water_7 = ((u_char_info.z > 0.5) && (u_char_anim.z < 1.5));
    float rel_y_2 = (px.y - feet_y_7);
    float refl_max_y_6 = ((char_swim_7) ? (9.0) : (16.0));
    if (((rel_y_2 >= 1.0) && (rel_y_2 <= (refl_max_y_6 + 2.0)))) {
        float rx_c_6 = ((px.x - feet_x_7) - scan_shift_7);
        float half_w_6 = ((char_swim_7) ? (mix(6.5, 4.0, (rel_y_2 / 11.0))) : (mix(5.5, 3.0, (rel_y_2 / 18.0))));

        float in_char_refl_6 = ((step(abs(rx_c_6), half_w_6) * step(1.0, rel_y_2)) * step(rel_y_2, refl_max_y_6));
        float scan_band_6 = step(0.0, sin(((rel_y_2 * 1.4) + (t * 5.0))));
        if (((in_char_refl_6 > 0.5) && (scan_band_6 > 0.5))) {
            vec3 cloak_c_6 = srgb_rgb(52.0, 128.0, 96.0);
            vec3 hood_c_6 = ((char_swim_7) ? (srgb_rgb(64.0, 138.0, 128.0)) : (srgb_rgb(156.0, 134.0, 102.0)));
            vec3 c_refl_6 = (((rel_y_2 > ((char_swim_7) ? (4.5) : (8.0)))) ? (hood_c_6) : (cloak_c_6));
            water_col_2 = mix(water_col_2, c_refl_6, ((char_swim_7) ? (0.20) : (0.36)));
        }
    }
    // Crisp 1px broken waterline ring anchoring the wading/swimming character
    if (char_in_water_7) {
        float ring_rx_7 = ((char_swim_7) ? (8.2) : (mix(5.5, 7.2, clamp((char_depth_7 / 0.36), 0.0, 1.0))));
        float ring_ry_7 = ((char_swim_7) ? (4.1) : (mix(2.6, 3.4, clamp((char_depth_7 / 0.36), 0.0, 1.0))));
        float ring_cy_7 = (feet_y_7 + ((char_swim_7) ? ((-3.0)) : ((-1.0))));
        float dx_r_7 = ((px.x - feet_x_7) / ring_rx_7);
        float dy_r_7 = ((px.y - ring_cy_7) / ring_ry_7);
        float dist_r_7 = sqrt(((dx_r_7 * dx_r_7) + (dy_r_7 * dy_r_7)));
        float pulse_r_7 = (1.0 + (0.07 * sin(((t * 4.4) + (atan(dy_r_7, dx_r_7) * 2.0)))));
        float ring_band_7 = step(abs((dist_r_7 - pulse_r_7)), 0.14);
        float ring_gap_7 = step(0.28, hash21(vec2(floor(px.x), (floor(px.y) + floor((t * 6.0))))));
        if (((ring_band_7 > 0.5) && (ring_gap_7 > 0.5))) {
            water_col_2 = ((((dy_r_7 > 0.18) || char_swim_7)) ? (color_foam) : (color_crest_hi));
        }
    }

    // --- Drifting pixel-art surface wave ribbons (keeps mid/deep water visibly alive) ---
    if (((band_6 >= 2) && (!is_world))) {
        bool rich_band = ((band_6 == 2) || (band_6 == 3));
        float dens1_2 = ((rich_band) ? (0.54) : (0.42));
        float dens2 = ((rich_band) ? (0.38) : (0.28));
        float r1_2 = wave_ribbon(wpos, t, 1.37, 9.0, 6.5, dens1_2);
        float r2_2 = wave_ribbon(wpos, t, 2.91, 13.0, 4.5, dens2);
        float ribbon = (max(r1_2, r2_2) * (1.0 - shadow_hit));
        if ((ribbon > 0.5)) {
            water_col_2 = depth_palette((band_6 - 1));
            // 8 FPS glint on the leading tip of a few ribbons
            float tip_2 = hash21((vec2(floor((wpx.x / 2.0)), floor((wpx.y / 2.0))) + vec2((qt * 1.31), (qt * 0.73))));

            if ((tip_2 > 0.982)) {
                water_col_2 = color_sparkle;
            }
        }
    }

    float is_crest_2 = (step(0.28, (-dh_dy)) + step(0.32, total_h_2));
    if ((((is_crest_2 > 0.5) && (band_6 > 0)) && (!is_world))) {
        vec3 crest_c = ((((band_6 == 1) && (total_h_2 > 0.42))) ? (color_crest_hi) : (depth_palette(max((band_6 - 1), 0))));
        water_col_2 = wave_step_color(water_col_2, crest_c, bed_amt_5, vec3(1.16, 1.12, 1.02), 0.85);
    }

    // --- Breathing, broken pixel-art shoreline foam (expand/contract edge animation) ---
    float shore_angle_2 = atan((pos.y - u_cenote_bounds.y), (pos.x - u_cenote_bounds.x));
    float shore_phase_2 = (((t * 1.65) + ((is_world) ? (0.0) : ((shore_angle_2 * 2.0)))) + (vnoise((wpos * 0.055)) * 5.2));

    float surge_3 = (0.5 + (0.5 * sin(shore_phase_2)));
    float wave_surge_2 = ((is_world) ? (0.0) : ((min(max(phys_h, 0.0), 0.8) * 0.014)));
    float reach_4 = ((shore_foam_base * (0.57 + (0.24 * surge_3))) + wave_surge_2);
    float p_shore_d = ((is_world) ? (depth_raw) : (depth));
    float main_rim_2 = (step(p_shore_d, reach_4) * ((is_world) ? (step(0.34, beach_lace(world_lace_px(wpx), (floor((t * 8.0)) / 8.0)))) : (1.0)));

    // Lace fringe of sparse 1px chunks just outside the main foam rim during each surge
    float lace_gate = step(0.48, surge_3);
    vec2 lace_cell_2 = (floor((((is_world) ? (wpx) : (px)) * 0.5)) + vec2(floor((t * 2.6)), 0.0));
    float lace_9 = ((lace_gate * step(0.38, hash21(lace_cell_2))) * step(p_shore_d, (reach_4 * 1.18)));
    // Receding surge leaves crisp detached foam dots behind
    float recede_2 = step(cos(shore_phase_2), 0.0);
    float dots_phase = floor((t * 3.0));
    float dots = ((recede_2 * step(p_shore_d, (reach_4 * 1.40))) * step(0.64, hash21((((is_world) ? (wpx) : (px)) + vec2((dots_phase * 1.7), (dots_phase * 0.6))))));

    float shore_foam = max(max(main_rim_2, (lace_9 * (1.0 - main_rim_2))), (dots * (1.0 - main_rim_2)));

    // Live foam (splashes, wakes, waterfall foot): lacy toon foam in the same language as
    // the beach breakers — white core with a mint fringe, carved by the shared lace field
    // so the plunge pool boils in broken patches instead of a flat white blob.
    float foam_lace = smoothstep(0.36, 0.64, beach_lace(((is_world) ? (world_lace_px(wpx)) : (px)), (floor((t * 8.0)) / 8.0)));
    float p_crest_t = ((is_world) ? ((crest_thresh + 0.26)) : (crest_thresh));
    float foam_amt = smoothstep(p_crest_t, (p_crest_t + 0.30), foam_val);
    float foam_field = (foam_amt * (0.22 + (0.95 * foam_lace)));
    float ripple_foam_2 = (((foam_field > 0.42)) ? (1.0) : (0.0));
    float any_foam_3 = max(shore_foam, ripple_foam_2);
    if ((any_foam_3 > 0.5)) {
        water_col_2 = color_foam;
        if (((ripple_foam_2 > 0.5) && (foam_field < 0.60))) {
            water_col_2 = color_crest_hi;
        }
    }

    if (((any_foam_3 < 0.5) && (!is_world))) {
        float c_hit = sparkle_hit(px_i, view_w, view_h, qt, sparkle_thresh);
        float l_hit = step(1.5, sparkle_hit((px_i + ivec2((-1), 0)), view_w, view_h, qt, sparkle_thresh));
        float r_hit = step(1.5, sparkle_hit((px_i + ivec2(1, 0)), view_w, view_h, qt, sparkle_thresh));
        float u_hit = step(1.5, sparkle_hit((px_i + ivec2(0, (-1))), view_w, view_h, qt, sparkle_thresh));
        float d_hit = step(1.5, sparkle_hit((px_i + ivec2(0, 1)), view_w, view_h, qt, sparkle_thresh));
        if ((((((c_hit > 0.5) || (l_hit > 0.5)) || (r_hit > 0.5)) || (u_hit > 0.5)) || (d_hit > 0.5))) {
            water_col_2 = color_sparkle;
        }
    }

    // Cenote plunge churn: a froth apron born exactly where the fall lands. The pool surface
    // under the cascade is whipped into a wide ragged band of lacy foam (white core + mint
    // fringe, carved by the shared beach_lace field like every other foam) that swells and
    // shrinks on each surge — strongest directly under the falling column.
    if ((is_cenote && (!is_world))) {
        float wf_lx = (pos.x - u_waterfall.x);
        float wf_ly = (pos.y - (u_waterfall.z + 2.6));
        float swell = (0.5 + (0.5 * sin(((t * 2.1) + (wf_lx * 0.06)))));
        float wf_rx = ((u_waterfall.w + 8.0) + (2.5 * swell));
        float wf_ry = (5.0 + (1.7 * swell));
        float wf_nd = (vnoise(((pos * 0.14) + vec2(0.0, ((-t) * 1.6)))) - 0.5);
        float wf_wob = (0.7 * sin(((wf_lx * 0.32) + (t * 3.2))));
        float wf_dy = (wf_ly - wf_wob);
        float wf_r = (sqrt((((wf_lx / wf_rx) * (wf_lx / wf_rx)) + ((wf_dy / wf_ry) * (wf_dy / wf_ry)))) + (wf_nd * 0.55));

        float wf_core = (1.0 - smoothstep(0.32, 1.02, wf_r));
        float wf_arc = (1.0 - smoothstep(0.0, (u_waterfall.w * 1.15), abs(wf_lx)));
        float wf_src = ((wf_core * (0.55 + (0.45 * wf_arc))) * (0.86 + (0.14 * sin(((t * 6.0) + (wf_lx * 0.08))))));

        float wf_lace_raw = beach_lace(px, (floor((t * 8.0)) / 8.0));
        float wf_lace = smoothstep(0.34, 0.62, wf_lace_raw);
        float wf_f = (wf_src * (0.24 + (0.98 * wf_lace)));
        if ((wf_f > 0.42)) {
            water_col_2 = color_crest_hi;
        }
        if ((wf_f > 0.60)) {
            water_col_2 = color_foam;
        }
        // Loose lacy froth specks thrown just outside the apron edge.
        if ((((wf_f <= 0.42) && (wf_r < 1.34)) && (wf_lace_raw > 0.63))) {
            water_col_2 = color_crest_hi;
        }
    }

    // Subtle grounded contact shadow beneath broad floating lily pads (Cenote & Pond).
    if (((is_cenote || is_pond) && (lily_pad_shadow(px_i, view_w, view_h) > 0.5))) {
        water_col_2 = (water_col_2 * 0.72);
    }

    return vec4(water_col_2, world_alpha);
}

void fragment() {
    COLOR = render_pixel(UV);
}
