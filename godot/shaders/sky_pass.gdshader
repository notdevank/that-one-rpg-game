// ============================================================================
// sky_pass.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/sky_pass.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader sky
// Uniform map / notes: godot/docs/research/02b-shader-port-notes.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// ---- Uniforms: struct SkyPassUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Dynamic procedural sky + unified 2-layer cloud & cloud-shadow pass (offscreen, GPU).
//   mode 0: equirectangular sky (512x256) — Rayleigh/Mie atmospheric scattering gradient with
//           Belt of Venus anti-solar twilight, smooth Mie sun corona, cratered moon with lunar
//           aureole, multi-hue twinkling starfield + faint Milky Way band, wispy high cirrus
//           veils, and domain-warped cumulus cloud banks lit by the live sun/moon vector
//           (Henyey-Greenstein forward scattering + sunlit silver lining).
//   mode 1: cloud-shadow map (480x270) — projects each ground point along the active light
//           direction onto the EXACT SAME cumulus cloud field at `CLOUD_ALTITUDE`, producing
//           broad, soft-edged sweeping shadows locked 1:1 to the sky & water reflections.
//
// IMPORTANT: `sky_direction`, `sky_cumulus_density`, `sky_fbm`, `sky_vnoise`, `sky_hg`, and
// `sky_hash21` are mirrored 1:1 in `water_pixel.wesl`, which evaluates the sky directly along
// each water reflection ray for crisp real-time reflected sun / moon / stars / clouds.
// Keep both files in lockstep!

// (time_secs, mode 0=sky 1=cloud-shadow, target_width, target_height)
uniform vec4 u_time_and_mode = vec4(0.0, 0.0, 512.0, 256.0);

// (sun_dir_x, sun_dir_y, sun_dir_z, sun_visibility)
uniform vec4 u_sun_dir = vec4(0.0, 1.0, 0.0, 1.0);

// (moon_dir_x, moon_dir_y, moon_dir_z, moon_visibility)
uniform vec4 u_moon_dir = vec4(0.0, -1.0, 0.0, 0.0);

// (light_dir_x, light_dir_y, light_dir_z, light_strength)   sun by day / moon by night
uniform vec4 u_light_dir = vec4(0.0, 1.0, 0.0, 1.0);

// (cloud_coverage, density_scale, wind_x, wind_z)
uniform vec4 u_cloud_params = vec4(0.46, 1.0, 7.0, 2.5);

// (day_factor, twilight_factor, night_factor, unused)
uniform vec4 u_mood = vec4(1.0, 0.0, 0.0, 0.0);

// (view_width, view_height, perspective_y_scale, unused)
uniform vec4 u_map_params = vec4(480.0, 270.0, 0.64, 0.0);

// World-plane origin (x, z) of the cloud-shadow map at uv = 0.5 (open-world camera anchor;
// zero for the fixed scenes).
uniform vec4 u_map_origin = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: cloud_tex -- unused by the shader body; kept so binding slots match src/sky_pass.rs
uniform sampler2D cloud_tex : source_color, filter_nearest, repeat_disable;

// ---- Constants ----
const float SKY_TAU = 6.2831853;
const float SKY_PI = 3.14159265;
// Unified cloud plane geometry: cumulus banks ~110-160 world units across so 2-4 sweeping banks
// cross the 480x270 Pond clearing and match the water reflection scale naturally.
const float CLOUD_ALTITUDE = 64.0;
const float CLOUD_SCALE = 0.0072;
// 1 / ~139 world units
const float CIRRUS_ALTITUDE = 128.0;
const float CIRRUS_SCALE = 0.0046;

float sky_srgb_ch(float c) {
    if ((c <= 0.04045)) {
        return (c / 12.92);
    }
    return pow(((c + 0.055) / 1.055), 2.4);
}

vec3 sky_rgb(float r, float g, float b) {
    return vec3(sky_srgb_ch((r / 255.0)), sky_srgb_ch((g / 255.0)), sky_srgb_ch((b / 255.0)));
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

// 4-octave rotated FBM for organic, non-grid cloud shapes.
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

// Henyey-Greenstein scattering phase approximation for solar/lunar Mie corona & cloud silver lining.
float sky_hg(float cos_theta, float g) {
    float g2 = (g * g);
    float denom = max(((1.0 + g2) - ((2.0 * g) * cos_theta)), 0.001);
    return ((1.0 - g2) / ((4.0 * SKY_PI) * pow(denom, 1.5)));
}

// Unified cumulus density at world plane position (wx, wz).
// Shared identically between the sky dome, water reflections, and the ground cloud-shadow map.
float sky_cumulus_density(float wx, float wz, float t, float coverage, vec2 wind) {
    vec2 adv = (vec2(wx, wz) - (wind * t));
    vec2 p = (adv * CLOUD_SCALE);
    // Gentle domain warp + slow roiling so silhouettes morph organically while drifting.
    vec2 roil = vec2((t * 0.010), ((-t) * 0.007));
    vec2 warp = (vec2(sky_vnoise((((p * 1.15) + roil) + vec2(3.2, 7.4))), sky_vnoise((((p * 1.15) - roil) + vec2(9.1, 1.9)))) - vec2(0.5));

    float n = sky_fbm(((p + (warp * 0.58)) + (roil * 0.4)));
    // Coverage 0..1 maps threshold smoothly: 0.53 -> distinct fluffy banks with sunny gaps.
    float cov = clamp(coverage, 0.0, 1.0);
    float thresh = mix(0.76, 0.28, cov);
    return smoothstep((thresh - 0.06), (thresh + 0.18), n);
}

// Wispy high-altitude cirrus streaks (sky & water reflections only, no dark ground shadows).
float sky_cirrus_density(float wx, float wz, float t, float coverage, vec2 wind) {
    vec2 adv = (vec2(wx, wz) - (wind * (t * 1.35)));
    vec2 p = (adv * CIRRUS_SCALE);
    vec2 stretch = vec2(((p.x * 0.52) + (p.y * 0.22)), ((p.y * 1.65) - (p.x * 0.18)));
    float w = (sky_vnoise(((stretch * 0.9) + vec2((t * 0.004), 2.3))) - 0.5);
    float n = sky_fbm((stretch + vec2((w * 0.65), ((-w) * 0.35))));
    float thresh = mix(0.74, 0.46, clamp(coverage, 0.0, 1.0));
    return smoothstep(thresh, (thresh + 0.22), n);
}

// Full procedural atmospheric sky colour for one unit direction.
// Shared verbatim with `water_pixel.wesl` (where `srgb_rgb` is the existing sRGB helper).
vec3 sky_direction(vec3 dir_in, float t, vec3 sun_in, float sun_vis, vec3 moon_in, float moon_vis, float day, float tw, float night, float coverage, vec2 wind) {

    vec3 dir = normalize(dir_in);
    vec3 sun = normalize(sun_in);
    vec3 moon = normalize(moon_in);
    float y = dir.y;

    // Horizon palette used for atmospheric fade & below-horizon bounce.
    vec3 d_h = sky_rgb(206.0, 232.0, 250.0);
    vec3 d_m = sky_rgb(104.0, 170.0, 238.0);
    vec3 d_z = sky_rgb(38.0, 92.0, 192.0);

    vec3 t_h_sun = sky_rgb(255.0, 152.0, 82.0);
    vec3 t_h_opp = sky_rgb(152.0, 114.0, 156.0);
    // Belt of Venus anti-solar horizon
    vec3 t_m = sky_rgb(122.0, 86.0, 138.0);
    vec3 t_z = sky_rgb(32.0, 44.0, 102.0);

    vec3 n_h = sky_rgb(24.0, 38.0, 74.0);
    vec3 n_m = sky_rgb(12.0, 20.0, 48.0);
    vec3 n_z = sky_rgb(5.0, 9.0, 24.0);

    vec2 sun_az = normalize((vec2(sun.x, sun.z) + vec2(0.0001, 0.0)));
    vec2 dir_az = normalize((vec2(dir.x, dir.z) + vec2(0.0001, 0.0)));
    float az_align = clamp(((dot(dir_az, sun_az) * 0.5) + 0.5), 0.0, 1.0);
    vec3 t_h = mix(t_h_opp, t_h_sun, pow(max(az_align, 0.0001), 1.6));

    vec3 horizon_col = (((d_h * day) + (t_h * tw)) + (n_h * night));

    // Below the horizon: smooth muted ground-bounce fade (no hard flat cliff in grazing reflections).
    if ((y < 0.0)) {
        float g_fade = smoothstep(0.0, (-0.35), y);
        vec3 g_near = mix((horizon_col * 0.52), (((sky_rgb(34.0, 62.0, 56.0) * day) + (sky_rgb(44.0, 36.0, 54.0) * tw)) + (sky_rgb(10.0, 16.0, 28.0) * night)), 0.58);

        vec3 g_deep = (((sky_rgb(18.0, 36.0, 36.0) * day) + (sky_rgb(22.0, 20.0, 36.0) * tw)) + (sky_rgb(5.0, 9.0, 16.0) * night));

        return mix(g_near, g_deep, g_fade);
    }

    // ---- Smooth Rayleigh atmospheric elevation gradient ----
    float eh = pow(max(clamp(y, 0.0, 1.0), 0.0001), 0.52);
    vec3 c_day = mix(d_h, d_m, smoothstep(0.0, 0.44, eh));
    c_day = mix(c_day, d_z, smoothstep(0.32, 0.96, eh));
    // Subtle warm sunlit air-mass haze near the horizon.
    float hor_haze = exp(((-y) * 7.5));
    c_day = mix(c_day, sky_rgb(242.0, 236.0, 224.0), (hor_haze * (0.14 + (0.16 * az_align))));

    vec3 c_tw = mix(t_h, t_m, smoothstep(0.0, 0.36, eh));
    c_tw = mix(c_tw, t_z, smoothstep(0.28, 0.92, eh));
    // Bright amber-gold glow hugging the solar horizon during sunrise/sunset.
    c_tw += (sky_rgb(255.0, 128.0, 52.0) * ((exp(((-y) * 5.8)) * pow(max(az_align, 0.0001), 2.8)) * 0.34));

    vec3 c_nt = mix(n_h, n_m, smoothstep(0.0, 0.42, eh));
    c_nt = mix(c_nt, n_z, smoothstep(0.34, 0.96, eh));

    vec3 col = (((c_day * day) + (c_tw * tw)) + (c_nt * night));

    // ---- Smooth Mie forward-scattering solar & lunar corona ----
    float sun_cos = clamp(dot(dir, sun), (-1.0), 1.0);
    float moon_cos = clamp(dot(dir, moon), (-1.0), 1.0);
    if ((sun_vis > 0.01)) {
        float mie_broad = (sky_hg(sun_cos, 0.62) * 0.22);
        float mie_tight = (sky_hg(sun_cos, 0.88) * 0.035);
        vec3 s_col = mix(sky_rgb(255.0, 182.0, 102.0), sky_rgb(255.0, 244.0, 214.0), day);
        col += (((s_col * (mie_broad + mie_tight)) * sun_vis) * ((0.45 + (0.55 * tw)) + (0.12 * day)));
    }
    if ((moon_vis > 0.01)) {
        float m_glow = ((sky_hg(moon_cos, 0.72) * 0.18) + (sky_hg(moon_cos, 0.91) * 0.025));
        col += (((sky_rgb(138.0, 168.0, 228.0) * m_glow) * moon_vis) * (0.42 + (0.58 * night)));
    }

    // ---- Milky Way dust band + multi-hue twinkling stars (night/dusk) ----
    // Overcast decks hide the stars; the ramp starts above fair-weather coverage (0.35) so
    // clear nights (weather coverage ~0.13) and the fixed scenes' default 0.53 barely dim.
    float star_vis = (clamp(((night * 1.15) + (tw * 0.22)), 0.0, 1.0) * (1.0 - (0.92 * smoothstep(0.35, 0.95, clamp(coverage, 0.0, 1.0)))));

    if ((star_vis > 0.01)) {
        vec3 mw_axis = normalize(vec3(0.42, 0.62, (-0.66)));
        float mw_plane = abs(dot(dir, mw_axis));
        float mw_band = (exp(((-(mw_plane * mw_plane)) * 18.0)) * smoothstep(0.05, 0.32, y));
        float mw_n = sky_fbm(vec2((atan(dir.x, (-dir.z)) * 2.2), (y * 4.2)));
        float mw = (mw_band * smoothstep(0.32, 0.78, mw_n));
        col += (mix(sky_rgb(56.0, 74.0, 128.0), sky_rgb(112.0, 102.0, 152.0), mw_n) * ((mw * night) * 0.18));

        float azn = atan(dir.x, (-dir.z));
        float eln = asin(clamp(dir.y, (-1.0), 1.0));
        // Primary bright colored stars
        vec2 g1 = (vec2(azn, eln) * 30.0);
        vec2 c1 = floor(g1);
        vec2 f1 = (fract(g1) - vec2(0.5));
        float h1 = sky_hash21((c1 + vec2(0.37, 0.11)));
        if ((h1 > 0.94)) {
            vec2 off = ((vec2(sky_hash21((c1 + vec2(7.1, 3.3))), sky_hash21((c1 + vec2(13.7, 5.9)))) - vec2(0.5)) * 0.58);

            float dist = length((f1 - off));
            float core = smoothstep(0.42, 0.14, dist);
            float temp = sky_hash21((c1 + vec2(5.4, 9.8)));
            vec3 s_tint = mix(sky_rgb(176.0, 208.0, 255.0), mix(sky_rgb(255.0, 250.0, 242.0), sky_rgb(255.0, 214.0, 168.0), smoothstep(0.55, 1.0, temp)), smoothstep(0.0, 0.65, temp));

            float twinkle = (0.72 + (0.28 * sin(((t * (1.1 + (temp * 2.4))) + (h1 * 90.0)))));
            float bright = ((0.55 + (0.95 * fract((h1 * 37.3)))) * twinkle);
            col += (s_tint * (((core * bright) * star_vis) * smoothstep(0.03, 0.18, y)));
        }
        // Subtle fine background star dust
        vec2 g2 = (vec2(azn, eln) * 68.0);
        vec2 c2 = floor(g2);
        vec2 f2 = (fract(g2) - vec2(0.5));
        float h2 = sky_hash21((c2 + vec2(19.2, 4.7)));
        if ((h2 > 0.955)) {
            float d2 = length(f2);
            float dot2 = smoothstep(0.16, 0.04, d2);
            col += (sky_rgb(214.0, 226.0, 255.0) * (((dot2 * 0.36) * star_vis) * smoothstep(0.05, 0.25, y)));
        }
    }

    // ---- Radiant Sun Disc (soft limb darkening + sane HDR peak for clean Bloom) ----
    if ((sun_vis > 0.01)) {
        float s_ang = acos(sun_cos);
        float disc = smoothstep(0.024, 0.017, s_ang);
        float limb = smoothstep(0.024, 0.0, s_ang);
        vec3 sun_col = mix(sky_rgb(255.0, 212.0, 138.0), sky_rgb(255.0, 250.0, 228.0), pow(max(limb, 0.0001), 0.6));
        vec3 sun_core = ((sun_col * mix(1.15, 1.45, day)) * sun_vis);
        col = mix(col, sun_core, disc);
    }

    // ---- Cratered Moon Disc with soft lunar aureole ----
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
            vec3 mc = mix(sky_rgb(232.0, 238.0, 255.0), sky_rgb(162.0, 174.0, 206.0), (maria * 0.62));
            float m_limb = (0.80 + (0.20 * sqrt(max((1.0 - clamp(dot(mq, mq), 0.0, 1.0)), 0.0))));
            col = mix(col, (((mc * m_limb) * 1.18) * moon_vis), m_disc);
        }
    }

    // ---- High-altitude wispy cirrus veils (behind cumulus, fades near horizon) ----
    if ((y > 0.03)) {
        float cir_fade = smoothstep(0.03, 0.22, y);
        vec2 cp_hi = (dir.xz * (CIRRUS_ALTITUDE / max(y, 0.05)));
        float cd = ((sky_cirrus_density(cp_hi.x, cp_hi.y, t, coverage, wind) * cir_fade) * 0.34);
        if ((cd > 0.005)) {
            vec3 c_hi_col = mix(sky_rgb(84.0, 102.0, 146.0), mix(sky_rgb(255.0, 200.0, 166.0), sky_rgb(246.0, 250.0, 255.0), day), clamp((day + (tw * 0.85)), 0.0, 1.0));

            float cir_silver = ((sky_hg(sun_cos, 0.70) * 0.28) * sun_vis);
            col = mix(col, (c_hi_col + (sky_rgb(255.0, 230.0, 186.0) * cir_silver)), cd);
        }
    }

    // ---- Lower Cumulus Cloud Banks (domain-warped FBM, self-shadowed & silver-lined!) ----
    if ((y > 0.02)) {
        float cl_fade = smoothstep(0.02, 0.22, y);
        vec2 cp = (dir.xz * (CLOUD_ALTITUDE / max(y, 0.05)));
        float d = sky_cumulus_density(cp.x, cp.y, t, coverage, wind);
        if ((d > 0.005)) {
            // Directional light sample toward sun/moon for volumetric crown vs underside shading!
            vec3 active_l = normalize((((sun_vis >= moon_vis)) ? (sun) : (moon)));
            float active_vis = max(sun_vis, moon_vis);
            float l_cos = clamp(dot(dir, active_l), (-1.0), 1.0);
            vec2 l_off = (active_l.xz * 26.0);
            float d_sun = sky_cumulus_density((cp.x + l_off.x), (cp.y + l_off.y), t, coverage, wind);
            float self_lit = clamp((0.62 - ((d_sun - d) * 1.45)), 0.14, 1.0);

            // Cloud palette tracks Day / Golden-Hour Twilight / Moonlit Night harmoniously.
            vec3 c_top_day = sky_rgb(252.0, 253.0, 255.0);
            vec3 c_shd_day = sky_rgb(138.0, 162.0, 198.0);
            vec3 c_top_tw = sky_rgb(255.0, 206.0, 146.0);
            vec3 c_shd_tw = sky_rgb(92.0, 74.0, 118.0);
            vec3 c_top_nt = sky_rgb(76.0, 96.0, 142.0);
            vec3 c_shd_nt = sky_rgb(20.0, 28.0, 56.0);

            vec3 c_top = (((c_top_day * day) + (c_top_tw * tw)) + (c_top_nt * night));
            vec3 c_shd = (((c_shd_day * day) + (c_shd_tw * tw)) + (c_shd_nt * night));
            vec3 cloud_col = mix(c_shd, c_top, self_lit);

            // Thin-rim silver lining via Henyey-Greenstein forward scattering.
            float rim = ((1.0 - smoothstep(0.18, 0.86, d)) * smoothstep(0.02, 0.20, d));
            float silver = (((sky_hg(l_cos, 0.72) * rim) * active_vis) * 0.55);
            vec3 silver_col = mix(sky_rgb(168.0, 198.0, 255.0), mix(sky_rgb(255.0, 214.0, 138.0), sky_rgb(255.0, 248.0, 224.0), day), clamp((day + tw), 0.0, 1.0));

            cloud_col += (silver_col * silver);

            // Perspective aerial fade melts far clouds smoothly into the horizon haze.
            float cloud_a = clamp(((smoothstep(0.01, 0.62, d) * cl_fade) * 0.94), 0.0, 0.94);
            vec3 final_cloud = mix(horizon_col, cloud_col, smoothstep(0.04, 0.30, y));
            col = mix(col, final_cloud, cloud_a);
        }
    }

    return col;
}

// Equirect UV -> unit direction. Must match `sky_uv(dir)` in water/world shaders:
//   u = atan2(dir.x, -dir.z) / TAU + 0.5,  v = acos(dir.y) / PI   (v = 0 is the zenith)
vec3 sky_equirect_dir(vec2 uv) {
    float az = ((uv.x - 0.5) * SKY_TAU);
    float el = ((0.5 - uv.y) * SKY_PI);
    float cos_el = cos(el);
    return normalize(vec3((sin(az) * cos_el), sin(el), ((-cos(az)) * cos_el)));
}

/// Real-time soft cloud-shadow coverage at a world ground point: projects the ground point
/// along the active light direction onto the EXACT SAME cumulus plane used by the skybox
/// and water reflections, with smooth feathered penumbra edges.
float cloud_shadow(vec2 uv, float t) {
    vec3 light = normalize(u_light_dir.xyz);
    float lstr = u_light_dir.w;
    if (((lstr < 0.01) || (light.y < 0.06))) {
        return 0.0;
    }
    float elev_fade = smoothstep(0.06, 0.24, light.y);
    float wx = (((uv.x - 0.5) * u_map_params.x) + u_map_origin.x);
    float wz = ((((uv.y - 0.5) * u_map_params.y) / max(u_map_params.z, 0.2)) + u_map_origin.y);
    // Clamp light.y away from grazing singularities so dusk shadows elongate gracefully.
    float k = (CLOUD_ALTITUDE / max(light.y, 0.16));
    float cpx = (wx + (light.x * k));
    float cpz = (wz + (light.z * k));
    vec2 wind = vec2(u_cloud_params.z, u_cloud_params.w);
    // Clean 2-octave world-anchored field with a SINGLE crisp threshold so <=30% of the
    // ground is in shadow and sunny regions stay vibrant (no double-softening mud).
    vec2 adv = (vec2(cpx, cpz) - (wind * t));
    vec2 p = ((adv * CLOUD_SCALE) * 0.78);
    vec2 roil = vec2((t * 0.008), ((-t) * 0.006));
    float n = ((0.70 * sky_vnoise((p + roil))) + (0.30 * sky_vnoise((((p * 2.03) + vec2(17.3, 4.1)) - (roil * 0.5)))));

    // Map coverage 0..1 -> cutoff keeping ~70% clear sky at default coverage ~0.53.
    float cov = clamp((u_cloud_params.x * 0.55), 0.0, 1.0);
    float cutoff = mix(0.76, 0.56, cov);
    float edge = 0.055;
    return ((smoothstep((cutoff - edge), (cutoff + edge), n) * elev_fade) * lstr);
}

vec4 render_pixel(vec2 uv_in) {
    vec2 uv = uv_in;
    float t = u_time_and_mode.x;
    if ((u_time_and_mode.y < 0.5)) {
        vec3 dir = sky_equirect_dir(uv);
        vec3 base_col = sky_direction(dir, t, u_sun_dir.xyz, u_sun_dir.w, u_moon_dir.xyz, u_moon_dir.w, u_mood.x, u_mood.y, u_mood.z, u_cloud_params.x, vec2(u_cloud_params.z, u_cloud_params.w));

        // Storm cloud deck: weather passes `storm` in mood.w. Cool-slate compression keeps the
        // sky/cloud reflections dark and heavy without crushing the scene to black, and caps
        // sun/moon highlights so the disc cannot punch through the overcast.
        float storm = clamp(u_mood.w, 0.0, 1.0);
        vec3 col = base_col;
        if ((storm > 0.001)) {
            float lum = dot(base_col, vec3(0.2126, 0.7152, 0.0722));
            vec3 ceiling = (vec3(0.045, 0.062, 0.105) + (vec3(0.17, 0.21, 0.30) * lum));
            col = mix(base_col, mix((base_col * vec3(0.62, 0.68, 0.84)), ceiling, 0.55), (storm * 0.82));
            vec3 cap = (vec3(0.62, 0.68, 0.82) * (0.28 + (0.45 * max(lum, 0.15))));
            col = min(col, cap);
        }
        return vec4(col, 1.0);
    }
    float sh = cloud_shadow(uv, t);
    return vec4(sh, sh, sh, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
