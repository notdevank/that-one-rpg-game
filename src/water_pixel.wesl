import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct WaterUniforms {
    // (elapsed, perspective_y_scale, wave_slope_light_strength, caustics_strength)
    time_and_params: vec4<f32>,
    // (shore_foam_depth, crest_foam_threshold, sparkle_threshold, bayer_dither_enabled)
    visual_params: vec4<f32>,
    // (ambient_swell_amp, ambient_enabled, view_width, view_height)
    ambient_and_grid: vec4<f32>,
    // (cenote_cx, cenote_cy, cenote_rx, cenote_ry)
    cenote_bounds: vec4<f32>,
    // (waterfall_x, waterfall_top_y, waterfall_bot_y, waterfall_half_w)
    waterfall: vec4<f32>,
    // (char_x, char_y, char_in_water, char_facing) — fixed scenes: facing 0..3;
    // world unified branch: Dir8 index 0..7 (0=Down, 1=DownLeft, ..., 7=DownRight).
    char_info: vec4<f32>,
    // (bob_px, walk_phase, jump_height, char_wade_depth) — fixed scenes keep bob_px;
    // world unified branch uses (moving 0/1, stride_phase radians, jump_height, wade_depth).
    char_anim: vec4<f32>,
    // (sun_dir_x, sun_dir_y, sun_dir_z, unused)
    sun_info: vec4<f32>,
    // (scene_mode: 0=Cenote 1=River 2=Beach 3=Pond 4=Swamp 5=Ocean, flow_uv_speed, flow_phase_freq, unused)
    flow_params: vec4<f32>,
    // (sky_reflection_enabled, reflection_strength, wave_normal_tilt, perspective_strength)
    sky_params: vec4<f32>,
    // (cos_sky_yaw, sin_sky_yaw, unused, unused) — co-rotates sky reflections with the sun sweep.
    sky_rot: vec4<f32>,
    // (day_factor, twilight_factor, night_factor, cloud_coverage)
    sky_mood: vec4<f32>,
    // (wind_x, wind_z, cloud_time_secs, moon_visibility)
    sky_wind: vec4<f32>,
    // (world_origin_x, world_origin_y, unused, unused) — view top-left in world screen px.
    // World-anchored surface patterns (caustics, streaks, wavelets, flora, sparkles) add this
    // so they stay fixed in the world while the camera scrolls. Zero in the fixed scenes.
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

// Equirect sky lookup (must match `equirect_dir` / `sky_uv` in sky_pass.wesl & world_shader.wesl):
//   u = atan2(dir.x, -dir.z) / TAU + 0.5  (north centred at u = 0.5)
//   v = acos(dir.y) / PI                  (zenith at v = 0)
fn sample_sky(dir: vec3<f32>) -> vec3<f32> {
    let d = normalize(dir);
    let u = atan2(d.x, -d.z) / 6.2831853 + 0.5;
    let v = acos(clamp(d.y, -1.0, 1.0)) / 3.14159265;
    return textureSampleLevel(sky_tex, sky_sampler, vec2<f32>(u, v), 0.0).rgb;
}

// ---- Mirrored from `sky_pass.wesl` (keep in sync): procedural sky + 2-layer FBM clouds ----
const SKY_TAU: f32 = 6.2831853;
const SKY_PI: f32 = 3.14159265;
const CLOUD_ALTITUDE: f32 = 64.0;
const CLOUD_SCALE: f32 = 0.0072; // 1 / ~139 world units
const CIRRUS_ALTITUDE: f32 = 128.0;
const CIRRUS_SCALE: f32 = 0.0046;

fn sky_hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.x + p3.y) * p3.z);
}

fn sky_vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = sky_hash21(i);
    let b = sky_hash21(i + vec2<f32>(1.0, 0.0));
    let c = sky_hash21(i + vec2<f32>(0.0, 1.0));
    let d = sky_hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

fn sky_fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var val = 0.0;
    var amp = 0.5;
    let rot = mat2x2<f32>(0.80, -0.60, 0.60, 0.80);
    for (var i: i32 = 0; i < 4; i = i + 1) {
        val += amp * sky_vnoise(p);
        p = rot * p * 2.03 + vec2<f32>(17.1, 31.7);
        amp *= 0.5;
    }
    return val;
}

fn sky_hg(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = max(1.0 + g2 - 2.0 * g * cos_theta, 0.001);
    return (1.0 - g2) / (4.0 * SKY_PI * pow(denom, 1.5));
}

fn sky_cumulus_density(wx: f32, wz: f32, t: f32, coverage: f32, wind: vec2<f32>) -> f32 {
    let adv = vec2<f32>(wx, wz) - wind * t;
    let p = adv * CLOUD_SCALE;
    let roil = vec2<f32>(t * 0.010, -t * 0.007);
    let warp = vec2<f32>(
        sky_vnoise(p * 1.15 + roil + vec2<f32>(3.2, 7.4)),
        sky_vnoise(p * 1.15 - roil + vec2<f32>(9.1, 1.9)),
    ) - vec2<f32>(0.5);
    let n = sky_fbm(p + warp * 0.58 + roil * 0.4);
    let cov = clamp(coverage, 0.0, 1.0);
    let thresh = mix(0.76, 0.28, cov);
    return smoothstep(thresh - 0.06, thresh + 0.18, n);
}

fn sky_cirrus_density(wx: f32, wz: f32, t: f32, coverage: f32, wind: vec2<f32>) -> f32 {
    let adv = vec2<f32>(wx, wz) - wind * (t * 1.35);
    let p = adv * CIRRUS_SCALE;
    let stretch = vec2<f32>(p.x * 0.52 + p.y * 0.22, p.y * 1.65 - p.x * 0.18);
    let w = sky_vnoise(stretch * 0.9 + vec2<f32>(t * 0.004, 2.3)) - 0.5;
    let n = sky_fbm(stretch + vec2<f32>(w * 0.65, -w * 0.35));
    let thresh = mix(0.74, 0.46, clamp(coverage, 0.0, 1.0));
    return smoothstep(thresh, thresh + 0.22, n);
}

fn sky_direction(
    dir_in: vec3<f32>,
    t: f32,
    sun_in: vec3<f32>,
    sun_vis: f32,
    moon_in: vec3<f32>,
    moon_vis: f32,
    day: f32,
    tw: f32,
    night: f32,
    coverage: f32,
    wind: vec2<f32>,
) -> vec3<f32> {
    let dir = normalize(dir_in);
    let sun = normalize(sun_in);
    let moon = normalize(moon_in);
    let y = dir.y;

    let d_h = srgb_rgb(206.0, 232.0, 250.0);
    let d_m = srgb_rgb(104.0, 170.0, 238.0);
    let d_z = srgb_rgb(38.0, 92.0, 192.0);

    let t_h_sun = srgb_rgb(255.0, 152.0, 82.0);
    let t_h_opp = srgb_rgb(152.0, 114.0, 156.0);
    let t_m = srgb_rgb(122.0, 86.0, 138.0);
    let t_z = srgb_rgb(32.0, 44.0, 102.0);

    let n_h = srgb_rgb(24.0, 38.0, 74.0);
    let n_m = srgb_rgb(12.0, 20.0, 48.0);
    let n_z = srgb_rgb(5.0, 9.0, 24.0);

    let sun_az = normalize(vec2<f32>(sun.x, sun.z) + vec2<f32>(0.0001, 0.0));
    let dir_az = normalize(vec2<f32>(dir.x, dir.z) + vec2<f32>(0.0001, 0.0));
    let az_align = clamp(dot(dir_az, sun_az) * 0.5 + 0.5, 0.0, 1.0);
    let t_h = mix(t_h_opp, t_h_sun, pow(max(az_align, 0.0001), 1.6));

    let horizon_col = d_h * day + t_h * tw + n_h * night;

    if (y < 0.0) {
        let g_fade = smoothstep(0.0, -0.35, y);
        let g_near = mix(horizon_col * 0.52, srgb_rgb(34.0, 62.0, 56.0) * day
            + srgb_rgb(44.0, 36.0, 54.0) * tw + srgb_rgb(10.0, 16.0, 28.0) * night, 0.58);
        let g_deep = srgb_rgb(18.0, 36.0, 36.0) * day + srgb_rgb(22.0, 20.0, 36.0) * tw
            + srgb_rgb(5.0, 9.0, 16.0) * night;
        return mix(g_near, g_deep, g_fade);
    }

    let eh = pow(max(clamp(y, 0.0, 1.0), 0.0001), 0.52);
    var c_day = mix(d_h, d_m, smoothstep(0.0, 0.44, eh));
    c_day = mix(c_day, d_z, smoothstep(0.32, 0.96, eh));
    let hor_haze = exp(-y * 7.5);
    c_day = mix(c_day, srgb_rgb(242.0, 236.0, 224.0), hor_haze * (0.14 + 0.16 * az_align));

    var c_tw = mix(t_h, t_m, smoothstep(0.0, 0.36, eh));
    c_tw = mix(c_tw, t_z, smoothstep(0.28, 0.92, eh));
    c_tw += srgb_rgb(255.0, 128.0, 52.0) * (exp(-y * 5.8) * pow(max(az_align, 0.0001), 2.8) * 0.34);

    var c_nt = mix(n_h, n_m, smoothstep(0.0, 0.42, eh));
    c_nt = mix(c_nt, n_z, smoothstep(0.34, 0.96, eh));

    var col = c_day * day + c_tw * tw + c_nt * night;

    let sun_cos = clamp(dot(dir, sun), -1.0, 1.0);
    let moon_cos = clamp(dot(dir, moon), -1.0, 1.0);
    if (sun_vis > 0.01) {
        let mie_broad = sky_hg(sun_cos, 0.62) * 0.22;
        let mie_tight = sky_hg(sun_cos, 0.88) * 0.035;
        let s_col = mix(srgb_rgb(255.0, 182.0, 102.0), srgb_rgb(255.0, 244.0, 214.0), day);
        col += s_col * (mie_broad + mie_tight) * sun_vis * (0.45 + 0.55 * tw + 0.12 * day);
    }
    if (moon_vis > 0.01) {
        let m_glow = sky_hg(moon_cos, 0.72) * 0.18 + sky_hg(moon_cos, 0.91) * 0.025;
        col += srgb_rgb(138.0, 168.0, 228.0) * m_glow * moon_vis * (0.42 + 0.58 * night);
    }

    // Keep in lockstep with sky_pass.wesl: overcast decks hide the stars; clear nights and
    // the fixed scenes' default coverage stay bright.
    let star_vis = clamp(night * 1.15 + tw * 0.22, 0.0, 1.0)
        * (1.0 - 0.92 * smoothstep(0.35, 0.95, clamp(coverage, 0.0, 1.0)));
    if (star_vis > 0.01) {
        let mw_axis = normalize(vec3<f32>(0.42, 0.62, -0.66));
        let mw_plane = abs(dot(dir, mw_axis));
        let mw_band = exp(-(mw_plane * mw_plane) * 18.0) * smoothstep(0.05, 0.32, y);
        let mw_n = sky_fbm(vec2<f32>(atan2(dir.x, -dir.z) * 2.2, y * 4.2));
        let mw = mw_band * smoothstep(0.32, 0.78, mw_n);
        col += mix(srgb_rgb(56.0, 74.0, 128.0), srgb_rgb(112.0, 102.0, 152.0), mw_n)
            * (mw * night * 0.18);

        let azn = atan2(dir.x, -dir.z);
        let eln = asin(clamp(dir.y, -1.0, 1.0));
        let g1 = vec2<f32>(azn, eln) * 30.0;
        let c1 = floor(g1);
        let f1 = fract(g1) - vec2<f32>(0.5);
        let h1 = sky_hash21(c1 + vec2<f32>(0.37, 0.11));
        if (h1 > 0.94) {
            let off = (vec2<f32>(
                sky_hash21(c1 + vec2<f32>(7.1, 3.3)),
                sky_hash21(c1 + vec2<f32>(13.7, 5.9)),
            ) - vec2<f32>(0.5)) * 0.58;
            let dist = length(f1 - off);
            let core = smoothstep(0.42, 0.14, dist);
            let temp = sky_hash21(c1 + vec2<f32>(5.4, 9.8));
            let s_tint = mix(
                srgb_rgb(176.0, 208.0, 255.0),
                mix(srgb_rgb(255.0, 250.0, 242.0), srgb_rgb(255.0, 214.0, 168.0), smoothstep(0.55, 1.0, temp)),
                smoothstep(0.0, 0.65, temp),
            );
            let twinkle = 0.72 + 0.28 * sin(t * (1.1 + temp * 2.4) + h1 * 90.0);
            let bright = (0.55 + 0.95 * fract(h1 * 37.3)) * twinkle;
            col += s_tint * (core * bright * star_vis * smoothstep(0.03, 0.18, y));
        }
        let g2 = vec2<f32>(azn, eln) * 68.0;
        let c2 = floor(g2);
        let f2 = fract(g2) - vec2<f32>(0.5);
        let h2 = sky_hash21(c2 + vec2<f32>(19.2, 4.7));
        if (h2 > 0.955) {
            let d2 = length(f2);
            let dot2 = smoothstep(0.16, 0.04, d2);
            col += srgb_rgb(214.0, 226.0, 255.0) * (dot2 * 0.36 * star_vis * smoothstep(0.05, 0.25, y));
        }
    }

    if (sun_vis > 0.01) {
        let s_ang = acos(sun_cos);
        let disc = smoothstep(0.024, 0.017, s_ang);
        let limb = smoothstep(0.024, 0.0, s_ang);
        let sun_col = mix(srgb_rgb(255.0, 212.0, 138.0), srgb_rgb(255.0, 250.0, 228.0), pow(max(limb, 0.0001), 0.6));
        let sun_core = sun_col * mix(1.15, 1.45, day) * sun_vis;
        col = mix(col, sun_core, disc);
    }

    if (moon_vis > 0.01) {
        let m_ang = acos(moon_cos);
        let m_disc = smoothstep(0.028, 0.021, m_ang);
        if (m_disc > 0.001) {
            let up_axis = select(
                vec3<f32>(0.0, 1.0, 0.0),
                vec3<f32>(1.0, 0.0, 0.0),
                abs(moon.y) > 0.99,
            );
            let mU = normalize(cross(up_axis, moon));
            let mV = cross(moon, mU);
            let rel = dir - moon * dot(dir, moon);
            let mq = vec2<f32>(dot(rel, mU), dot(rel, mV)) / 0.026;
            let maria = smoothstep(0.42, 0.68, sky_fbm(mq * 2.1 + vec2<f32>(4.1, 1.7)));
            let mc = mix(srgb_rgb(232.0, 238.0, 255.0), srgb_rgb(162.0, 174.0, 206.0), maria * 0.62);
            let m_limb = 0.80 + 0.20 * sqrt(max(1.0 - clamp(dot(mq, mq), 0.0, 1.0), 0.0));
            col = mix(col, mc * m_limb * 1.18 * moon_vis, m_disc);
        }
    }

    if (y > 0.03) {
        let cir_fade = smoothstep(0.03, 0.22, y);
        let cp_hi = dir.xz * (CIRRUS_ALTITUDE / max(y, 0.05));
        let cd = sky_cirrus_density(cp_hi.x, cp_hi.y, t, coverage, wind) * cir_fade * 0.34;
        if (cd > 0.005) {
            let c_hi_col = mix(
                srgb_rgb(84.0, 102.0, 146.0),
                mix(srgb_rgb(255.0, 200.0, 166.0), srgb_rgb(246.0, 250.0, 255.0), day),
                clamp(day + tw * 0.85, 0.0, 1.0),
            );
            let cir_silver = sky_hg(sun_cos, 0.70) * 0.28 * sun_vis;
            col = mix(col, c_hi_col + srgb_rgb(255.0, 230.0, 186.0) * cir_silver, cd);
        }
    }

    if (y > 0.02) {
        let cl_fade = smoothstep(0.02, 0.22, y);
        let cp = dir.xz * (CLOUD_ALTITUDE / max(y, 0.05));
        let d = sky_cumulus_density(cp.x, cp.y, t, coverage, wind);
        if (d > 0.005) {
            let active_l = normalize(select(moon, sun, sun_vis >= moon_vis));
            let active_vis = max(sun_vis, moon_vis);
            let l_cos = clamp(dot(dir, active_l), -1.0, 1.0);
            let l_off = active_l.xz * 26.0;
            let d_sun = sky_cumulus_density(cp.x + l_off.x, cp.y + l_off.y, t, coverage, wind);
            let self_lit = clamp(0.62 - (d_sun - d) * 1.45, 0.14, 1.0);

            let c_top_day = srgb_rgb(252.0, 253.0, 255.0);
            let c_shd_day = srgb_rgb(138.0, 162.0, 198.0);
            let c_top_tw = srgb_rgb(255.0, 206.0, 146.0);
            let c_shd_tw = srgb_rgb(92.0, 74.0, 118.0);
            let c_top_nt = srgb_rgb(76.0, 96.0, 142.0);
            let c_shd_nt = srgb_rgb(20.0, 28.0, 56.0);

            let c_top = c_top_day * day + c_top_tw * tw + c_top_nt * night;
            let c_shd = c_shd_day * day + c_shd_tw * tw + c_shd_nt * night;
            var cloud_col = mix(c_shd, c_top, self_lit);

            let rim = (1.0 - smoothstep(0.18, 0.86, d)) * smoothstep(0.02, 0.20, d);
            let silver = sky_hg(l_cos, 0.72) * rim * active_vis * 0.55;
            let silver_col = mix(
                srgb_rgb(168.0, 198.0, 255.0),
                mix(srgb_rgb(255.0, 214.0, 138.0), srgb_rgb(255.0, 248.0, 224.0), day),
                clamp(day + tw, 0.0, 1.0),
            );
            cloud_col += silver_col * silver;

            let cloud_a = clamp(smoothstep(0.01, 0.62, d) * cl_fade * 0.94, 0.0, 0.94);
            let final_cloud = mix(horizon_col, cloud_col, smoothstep(0.04, 0.30, y));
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
fn reflected_sky(dir_in: vec3<f32>) -> vec3<f32> {
    if (u.flow_params.x > 5.5) {
        return sample_sky(dir_in);
    }
    let sun_dir = normalize(u.sun_info.xyz);
    let moon_dir = -sun_dir;
    return sky_direction(
        dir_in,
        u.sky_wind.z,
        sun_dir,
        u.sun_info.w,
        moon_dir,
        u.sky_wind.w,
        u.sky_mood.x,
        u.sky_mood.y,
        u.sky_mood.z,
        u.sky_mood.w,
        vec2<f32>(u.sky_wind.x, u.sky_wind.y),
    );
}

// Stylized 3/4-top-down sky-dome mirror for water reflections.
// A flat top-down mirror only reflects one fixed sky direction (~40 deg up, due north), so the
// sun, moon, cloud banks and stars almost never landed in the water. Instead the reflected dome
// sweeps the sky across each water body: far (north / top-of-screen) water mirrors low sky near
// the horizon, nearer water mirrors higher sky, and the left/right fan sweeps the azimuth across
// the full solar arc — so sun, moon, clouds and stars all pass through every reflection.
// `rel` is the water pixel in basin bounds (-1..1), `persp` scales the azimuth fan.
// Returns (reflected sky direction after live wave tilt, N·V for Fresnel).
fn sky_mirror_ray(rel: vec2<f32>, persp: f32, slope_x: f32, slope_z: f32) -> vec4<f32> {
    // Far/north rim (rel.y = -1) -> low sky (0.12); near/south rim (rel.y = +1) -> high sky (0.98).
    // The power curve keeps the high-sky half compressed toward the near rim so the midday
    // sun (54 deg) and the midnight moon reflect in deep water, not just the shallow south shelf.
    let t = clamp(0.5 - rel.y * 0.5, 0.0, 1.0);
    let elev_sin = 0.98 - 0.86 * pow(t, 1.2);
    let ce = sqrt(max(1.0 - elev_sin * elev_sin, 0.0001));
    // Wide azimuth fan across the solar arc (sunrise east -> noon north -> sunset west).
    let yaw = clamp(rel.x * 2.1 * persp, -1.55, 1.55);
    let base_sky = vec3<f32>(sin(yaw) * ce, elev_sin, -cos(yaw) * ce);
    // View ray from the surface back to the camera that would mirror to `base_sky` on flat water.
    let view_from_surface = vec3<f32>(-base_sky.x, base_sky.y, -base_sky.z);
    let surf_n = normalize(vec3<f32>(-slope_x, 1.0, -slope_z));
    let ndv = clamp(dot(surf_n, view_from_surface), 0.0, 1.0);
    // Live PDE wave slopes bend the mirror ray so reflected bands, clouds, sun/moon and stars
    // ripple and break across the actual waves (no noise overlay).
    let sky_n = normalize(vec3<f32>(-slope_x * 0.80, 1.0, -slope_z * 0.80));
    let r = reflect(-view_from_surface, sky_n);
    let sky_dir = normalize(vec3<f32>(r.x, max(r.y, 0.04), r.z));
    return vec4<f32>(sky_dir, ndv);
}

// Shared real-time sky reflection for every water scene. `sky_mirror_ray()` maps the water
// body across the sky dome (low horizon at the far rim, high sky near the camera, azimuth across
// the solar arc), the live PDE wave slopes + ambient swell bend the ray, the analytic pixel sky
// (`sky_direction`: Rayleigh/Mie gradient, sun disc, cratered moon, stars, cirrus & cumulus) is
// evaluated along it, and the result is graded into deep-water tones and mixed with Schlick
// Fresnel + depth fade. Flat calm Pond water (scene 3) keeps a near-literal, fuller mirror.
// `sky_params = (enabled, strength, wave tilt, persp)`.
fn sky_reflect(
    base_col: vec3<f32>,
    p: vec2<f32>,
    dep: f32,
    sx: f32,
    sy: f32,
    tt: f32,
    ys: f32,
    view_size: vec2<f32>,
) -> vec3<f32> {
    if (u.sky_params.x < 0.5) {
        return base_col;
    }
    let scene = i32(round(u.flow_params.x));
    let use_basin = scene == 3 || scene == 4;
    let vc = vec2<f32>(view_size.x * 0.5, view_size.y * 0.5);
    let fc = select(vc, u.cenote_bounds.xy, use_basin);
    let fr = max(select(vc, u.cenote_bounds.zw, use_basin), vec2<f32>(1.0, 1.0));
    let rel = (p - fc) / fr;
    let se = 1.5;
    let sw_dx = (swell_height(p + vec2<f32>(se, 0.0), tt, ys)
        - swell_height(p - vec2<f32>(se, 0.0), tt, ys)) / (2.0 * se);
    let sw_dy = (swell_height(p + vec2<f32>(0.0, se), tt, ys)
        - swell_height(p - vec2<f32>(0.0, se), tt, ys)) / (2.0 * se);
    let swell_gain = select(0.0, 3.0, u.ambient_and_grid.y > 0.5);
    let tilt = u.sky_params.z;
    let slope_x = sx * tilt + sw_dx * u.ambient_and_grid.x * swell_gain;
    let slope_z = sy * tilt + sw_dy * u.ambient_and_grid.x * swell_gain;
    let mirror = sky_mirror_ray(rel, u.sky_params.w, slope_x, slope_z);
    let rc = u.sky_rot.x;
    let rs = u.sky_rot.y;
    let sky_dir_raw = mirror.xyz;
    let sky_dir = vec3<f32>(
        sky_dir_raw.x * rc - sky_dir_raw.z * rs,
        sky_dir_raw.y,
        sky_dir_raw.x * rs + sky_dir_raw.z * rc,
    );
    let sky_raw = reflected_sky(sky_dir);
    // Deep-water mirror grade (linear): the reflected sky is darker and bluer than the sky
    // itself, so it stays a saturated reflection rather than a bright glossy coat. The calm
    // Pond keeps a near-literal sky mirror.
    let mirror_col = sky_raw * select(
        vec3<f32>(0.30, 0.44, 0.66),
        vec3<f32>(0.82, 0.90, 0.98),
        scene == 3,
    );
    let fresnel = 0.06 + 0.94 * pow(1.0 - mirror.w, 5.0);
    if (scene == 6) {
        // Open world: mirror the live equirect skybox (sun/moon, clouds, twilight glow, stars)
        // with subtle horizontal wave ripples so sky reflections read clearly without washing out
        // the water's palette or shore foam.
        let r_x = sin(p.y * 0.34 + tt * 2.1 + (p.x + u.world_origin.x) * 0.035) * 0.045
            + sin(p.y * 0.72 - tt * 1.6 + (p.x + u.world_origin.x) * 0.09) * 0.022;
        let r_y = cos((p.x + u.world_origin.x) * 0.06 + tt * 1.5 + p.y * 0.14) * 0.028;
        let rip_dir = normalize(vec3<f32>(sky_dir.x + r_x, max(sky_dir.y + r_y, 0.04), sky_dir.z));
        let world_sky_raw = reflected_sky(rip_dir);
        let day_f = clamp(u.sky_mood.x, 0.0, 1.0);
        let tw_f = clamp(u.sky_mood.y, 0.0, 1.0);
        let night_f = clamp(u.sky_mood.z, 0.0, 1.0);
        let sky_grade = mix(
            mix(vec3<f32>(0.62, 0.74, 0.96), vec3<f32>(0.92, 0.80, 0.72), tw_f),
            vec3<f32>(0.76, 0.88, 1.00),
            day_f,
        );
        let world_sky = world_sky_raw * sky_grade;
        // Crisp Fresnel + depth ramp: clear shallows still catch soft sky shimmer while open
        // water mirrors clouds, blue sky, sunset warmth and stars cleanly (softer at night).
        let wave_kick = clamp(length(vec2<f32>(sx, sy)) * 0.28, 0.0, 0.09);
        let depth_ramp = smoothstep(0.012, 0.20, dep);
        let world_amt = clamp(
            (0.24 + wave_kick + fresnel * 0.34) * depth_ramp * mix(1.0, 0.72, night_f),
            0.0,
            0.52,
        );
        // Specular sun/moon glint shimmer stretched horizontally across wave ripples.
        let lum = dot(world_sky_raw, vec3<f32>(0.2126, 0.7152, 0.0722));
        let glint = smoothstep(0.98, 1.32, lum) * depth_ramp * 0.45;
        return mix(base_col, world_sky, world_amt) + world_sky_raw * glint;
    }
    var refl_amt = u.sky_params.y * (0.34 + fresnel * 2.4);
    if (scene == 3) {
        // Flat calm Pond facets keep a fuller mirror (the pond is the sky-mirror test scene).
        let flat = 1.0 - smoothstep(0.025, 0.11, length(vec2<f32>(slope_x, slope_z)));
        refl_amt += u.sky_params.y * flat * 0.22;
    }
    refl_amt = clamp(refl_amt * smoothstep(0.05, 0.30, dep), 0.0, 0.72);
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
fn reflect_shoreline_art(
    px_i: vec2<i32>,
    view_size: vec2<f32>,
    t: f32,
    dh_dx: f32,
    scan_shift: f32,
    tint: vec3<f32>,
) -> vec4<f32> {
    if (u.flow_params.x > 5.5) {
        return vec4<f32>(0.0);
    }
    let code = textureLoad(meta_tex, px_i, 0).b;
    if (code < 0.002 || code > 0.92) {
        return vec4<f32>(0.0);
    }
    // Decode `code` (0..230 packed as byte/255) back to a distance in virtual pixels.
    let d = i32(round(code * (255.0 / 230.0) * 96.0));
    if (d < 1) {
        return vec4<f32>(0.0);
    }
    // Smooth water-mirror distortion: a slow vertical ripple + the row-wise wave shift and
    // live PDE slope offset wobble the reflected shapes like water — no scanline stripes.
    let ripple_y = i32(round(sin(f32(px_i.x) * 0.27 + t * 2.6) * 0.8));
    let src_y = px_i.y - d * 2 + ripple_y;
    let dims = vec2<i32>(i32(view_size.x), i32(view_size.y));
    if (src_y < 0 || src_y >= dims.y) {
        return vec4<f32>(0.0);
    }
    let wave_x = i32(scan_shift) + i32(round(dh_dx * 2.0));
    let mir_i = clamp(
        vec2<i32>(px_i.x + wave_x, src_y),
        vec2<i32>(0),
        dims - vec2<i32>(1, 1),
    );
    let mir_meta = textureLoad(meta_tex, mir_i, 0);
    if (mir_meta.r < 0.5) {
        return vec4<f32>(0.0);
    }
    // Distant mirror samples fade softly so far-bank reflections stay airy.
    let far = clamp(f32(d) / 96.0, 0.0, 1.0);
    let alpha = 0.36 * (1.0 - 0.35 * smoothstep(0.45, 0.95, far));
    let env_c = textureLoad(scene_tex, mir_i, 0).rgb * tint;
    return vec4<f32>(env_c, alpha);
}

// ---- Underwater bed rendering helpers ----
// Every water scene bakes rich pixel-art bed detail into `scene_tex` (sand ripples,
// pebbles, worn stones, weeds, leaves / shells). These helpers reveal that bed through
// the live water with whole-pixel refraction, depth absorption and cast-shadow grading.

/// How much of the baked bed shows through the water column (0 deep .. 0.70 at the waterline).
fn bed_visibility(depth: f32) -> f32 {
    let absorb = smoothstep(0.03, 0.30, depth);
    let fade = 1.0 - smoothstep(0.12, 0.46, depth);
    return fade * mix(0.70, 0.30, absorb);
}

/// Refracted bed sample pixel: whole-pixel PDE slope offset plus a slow 1px underwater
/// sway (drifting downstream with `flow_dir` on flowing scenes, breathing in place on still
/// water) so the bed reads as seen through moving water even when the surface is calm.
fn bed_sample_px(
    px_i: vec2<i32>,
    dh_dx: f32,
    dh_dy: f32,
    depth: f32,
    t: f32,
    view_size: vec2<f32>,
    flow_dir: vec2<f32>,
) -> vec2<i32> {
    let pf = vec2<f32>(f32(px_i.x), f32(px_i.y));
    let sway_phase = dot(pf, flow_dir) * 0.11 + pf.y * 0.37 - t * 2.4;
    let sway = vec2<f32>(round(sin(sway_phase) * 0.62), round(cos(sway_phase * 0.7 + 1.3) * 0.45));
    let off = vec2<f32>(round(dh_dx * 2.0), round(dh_dy * 2.0 + depth * 3.0)) + sway;
    return clamp(
        px_i + vec2<i32>(i32(off.x), i32(off.y)),
        vec2<i32>(0),
        vec2<i32>(i32(view_size.x) - 1, i32(view_size.y) - 1),
    );
}

/// Samples the baked bed under the water: returns `(absorbed rgb, visibility 0..~0.7)`.
/// A zero alpha means the refracted sample landed on land / solid pixels (no bed there).
fn sample_water_bed(
    px_i: vec2<i32>,
    dh_dx: f32,
    dh_dy: f32,
    depth: f32,
    shadow_hit: f32,
    t: f32,
    view_size: vec2<f32>,
    flow_dir: vec2<f32>,
    deep_tint: vec3<f32>,
) -> vec4<f32> {
    var bp = bed_sample_px(px_i, dh_dx, dh_dy, depth, t, view_size, flow_dir);
    var bed_meta = textureLoad(meta_tex, bp, 0);
    if (bed_meta.r > 0.5) {
        // Refraction slid onto land / a solid prop near the bank: fall back to the
        // unrefracted pixel so the bed still reaches the waterline.
        bp = px_i;
        bed_meta = textureLoad(meta_tex, bp, 0);
        if (bed_meta.r > 0.5) {
            return vec4<f32>(0.0, 0.0, 0.0, 0.0);
        }
    }
    let raw = textureLoad(scene_tex, bp, 0).rgb;
    let absorb = smoothstep(0.03, 0.30, depth);
    let tint = mix(vec3<f32>(1.0, 1.0, 0.96), deep_tint, absorb);
    var col = raw * tint;
    // Cast shadows grade the sand toward cool shade instead of hiding the bed.
    col = mix(col, col * vec3<f32>(0.56, 0.66, 0.76), clamp(shadow_hit, 0.0, 1.0));
    return vec4<f32>(col, bed_visibility(depth));
}

/// Toon wave shading that stays readable when the bed shows through: open water swaps to
/// the palette step colour, visible bed is instead lit / darkened by `bed_tint`.
fn wave_step_color(
    cur: vec3<f32>,
    water_c: vec3<f32>,
    bed_amt: f32,
    bed_tint: vec3<f32>,
    amount: f32,
) -> vec3<f32> {
    let blend_c = mix(water_c, cur * bed_tint, clamp(bed_amt, 0.0, 1.0));
    return mix(cur, blend_c, amount);
}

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

// 5-band Sea of Stars / Eastward water palette lookup (0=Shoal .. 4=Abyss).
fn depth_palette(band: i32) -> vec3<f32> {
    if (band <= 0) {
        return srgb_rgb(148.0, 240.0, 220.0); // Shoal: luminous mint-aqua
    } else if (band == 1) {
        return srgb_rgb(60.0, 194.0, 200.0);  // Shallow: vibrant turquoise
    } else if (band == 2) {
        return srgb_rgb(27.0, 138.0, 184.0);  // Mid: sunlit cerulean
    } else if (band == 3) {
        return srgb_rgb(20.0, 80.0, 144.0);   // Deep: jewel cobalt-sapphire
    }
    return srgb_rgb(11.0, 36.0, 84.0);        // Abyss: midnight indigo
}

// 5-band sunlit Emerald Gorge River palette: clearer mint-emerald shallows grading into
// lively teal-cerulean and cool sapphire troughs (brighter & warmer than Cenote's abyss).
fn river_palette(band: i32) -> vec3<f32> {
    if (band <= 0) {
        return srgb_rgb(146.0, 240.0, 220.0); // Shoal: clear luminous mint-aqua
    } else if (band == 1) {
        return srgb_rgb(64.0, 200.0, 194.0);  // Shallow: sunlit emerald-turquoise
    } else if (band == 2) {
        return srgb_rgb(32.0, 152.0, 182.0);  // Mid: crisp river teal-cerulean
    } else if (band == 3) {
        return srgb_rgb(20.0, 100.0, 152.0);  // Deep channel: jewel sapphire-teal
    }
    return srgb_rgb(14.0, 58.0, 112.0);       // Deepest shadow/chute: cool slate-blue
}

// 5-band murky swamp palette (hue-shifted: warm silty shoal -> olive -> teal-green -> teal -> blackwater).
fn swamp_palette(band: i32) -> vec3<f32> {
    if (band <= 0) { return srgb_rgb(166.0, 150.0, 86.0); }  // warm silty shoal
    if (band == 1) { return srgb_rgb(120.0, 142.0, 80.0); }  // olive-moss shallows
    if (band == 2) { return srgb_rgb(78.0, 118.0, 86.0); }   // murky green-teal
    if (band == 3) { return srgb_rgb(46.0, 84.0, 82.0); }    // deep teal
    return srgb_rgb(24.0, 46.0, 54.0);                        // blackwater blue-black
}

// Harmonized open-world swamp/marsh palette matching `crates/terrain_smooth/src/paint.rs`
// (rich jade-moss shallows grading into deep peaty teal blackwater).
fn world_swamp_palette(band: i32) -> vec3<f32> {
    if (band <= 0) { return srgb_rgb(86.0, 150.0, 118.0); }  // moss-jade shoal
    if (band == 1) { return srgb_rgb(52.0, 114.0, 94.0); }   // sunlit jade-moss
    if (band == 2) { return srgb_rgb(34.0, 82.0, 72.0); }    // deep marsh teal
    if (band == 3) { return srgb_rgb(22.0, 56.0, 54.0); }    // peaty teal
    return srgb_rgb(14.0, 38.0, 42.0);                        // blackwater
}

// 5-band sunlit coastal ocean palette (even shore-distance stripes; foam stays the brightest).
fn ocean_palette(band: i32) -> vec3<f32> {
    if (band <= 0) { return srgb_rgb(120.0, 228.0, 210.0); } // shoal: clear mint-aqua
    if (band == 1) { return srgb_rgb(62.0, 200.0, 208.0); }  // shallow: bright turquoise
    if (band == 2) { return srgb_rgb(28.0, 152.0, 200.0); }  // mid: cerulean
    if (band == 3) { return srgb_rgb(18.0, 100.0, 166.0); }  // deep: azure
    return srgb_rgb(11.0, 58.0, 122.0);                       // abyss: marine blue
}

fn ocean_shoal_hi() -> vec3<f32> {
    return srgb_rgb(196.0, 248.0, 238.0);
}

// One step sunlit (swell body / wave-mark highlight): half-way toward the shallower band.
fn ocean_lit(band: i32) -> vec3<f32> {
    let base = ocean_palette(band);
    var up = ocean_palette(max(band - 1, 0));
    if (band <= 0) {
        up = ocean_shoal_hi();
    }
    return base * 0.5 + up * 0.5;
}

// One step shaded (trough ahead of a breaker / shaded edge): half-way toward the deeper band.
fn ocean_shade(band: i32) -> vec3<f32> {
    let base = ocean_palette(band);
    var dn = ocean_palette(min(band + 1, 4));
    if (band >= 4) {
        dn = srgb_rgb(8.0, 44.0, 100.0);
    }
    return base * 0.48 + dn * 0.52;
}

// Open-world per-pixel palette dispatch (scene_mode 6): style 0 = sea/ocean,
// 1 = lake/pond/tarn/cenote, 2 = river, 3 = swamp. Uses the exact scene palettes so
// world water matches the fixed pond/river/swamp/beach/ocean scenes.
fn world_palette(style: i32, band: i32) -> vec3<f32> {
    if (style == 0) {
        return ocean_palette(band);
    }
    if (style == 2) {
        return river_palette(band);
    }
    if (style == 3) {
        return swamp_palette(band);
    }
    return depth_palette(band);
}

// Open-world water revamp palette dispatch. Style byte layout:
// 0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp.
fn world_style_palette(style: i32, band: i32) -> vec3<f32> {
    if (style == 0 || style == 1) {
        return ocean_palette(band);
    }
    if (style == 4) {
        return river_palette(band);
    }
    if (style == 5) {
        return world_swamp_palette(band);
    }
    return depth_palette(band);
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

fn bayer2x2_ordered(px: vec2<f32>) -> f32 {
    let ix = i32(px.x) & 1;
    let iy = i32(px.y) & 1;
    if (iy == 0 && ix == 0) { return -0.25; }
    if (iy == 0 && ix == 1) { return  0.08; }
    if (iy == 1 && ix == 0) { return  0.25; }
    return -0.08;
}

fn voronoi_caustic(p: vec2<f32>, t: f32) -> f32 {
    let n = floor(p);
    let f = fract(p);
    var min_d1 = 8.0;
    var min_d2 = 8.0;
    for (var j = -1; j <= 1; j = j + 1) {
        for (var i = -1; i <= 1; i = i + 1) {
            let g = vec2<f32>(f32(i), f32(j));
            let rnd = hash22(n + g);
            let offset = 0.5 + 0.34 * sin(t + 6.2831 * rnd);
            let r = g + offset - f;
            let d = dot(r, r);
            if (d < min_d1) {
                min_d2 = min_d1;
                min_d1 = d;
            } else if (d < min_d2) {
                min_d2 = d;
            }
        }
    }
    return sqrt(min_d2) - sqrt(min_d1);
}

// Clean Sea-of-Stars / Eastward pixel-art caustic light-net for the open world:
// One cohesive gently-warped Voronoi web in 3/4 perspective (no overlapping spaghetti,
// no jagged square hole-punching). A slow drifting sun-dapple envelope fades webs softly
// across sunlit shallows. Returns (knot, net) in 0..1.
fn world_caustic(p: vec2<f32>, t: f32, seed: f32, y_scale: f32) -> vec2<f32> {
    let pp = vec2<f32>(p.x, p.y / max(y_scale, 0.5));
    let warp = vec2<f32>(
        vnoise(pp * 0.018 + vec2<f32>(seed * 1.7, t * 0.035)),
        vnoise(pp * 0.018 + vec2<f32>(seed * 2.3 + 5.1, -t * 0.028)),
    ) - 0.5;
    let q = pp + warp * 8.5;
    let e = voronoi_caustic(q * 0.052 + vec2<f32>(t * 0.075, -t * 0.045) + seed, t * 0.85);
    // Crisp cellular web edge (tight, airy filaments — never thick solid ribbons).
    let net = 1.0 - smoothstep(0.048, 0.088, e);
    // Brighter sunlit junction knots right along the sharpest caustic ridges.
    let knot = 1.0 - smoothstep(0.022, 0.042, e);
    // Smooth drifting sunlight dapple (no hard square cutout!).
    let dapple = smoothstep(0.32, 0.64, vnoise(pp * 0.026 + vec2<f32>(t * 0.12, -t * 0.09) + seed * 3.1));
    let env = 0.35 + 0.65 * dapple;
    return vec2<f32>(knot * env, net * env);
}

// Dual-phase flow-advected world caustic for curving rivers: blends two staggered cycles
// along `fdir` so caustics always travel downstream with zero `dot(wpos, fdir)` bend tearing.
fn world_flow_caustic(p: vec2<f32>, fdir: vec2<f32>, t: f32, seed: f32, y_scale: f32) -> vec2<f32> {
    let cycle = 2.6;
    let dist = 28.0;
    let p0 = fract(t / cycle);
    let p1 = fract(t / cycle + 0.5);
    let w0 = 1.0 - abs(2.0 * p0 - 1.0);
    let w1 = 1.0 - w0;
    let c0 = world_caustic(p - fdir * (p0 * dist), t * 0.7, seed, y_scale);
    let c1 = world_caustic(p - fdir * (p1 * dist) + vec2<f32>(19.3, 11.7), t * 0.7, seed + 2.9, y_scale);
    return vec2<f32>(max(c0.x * w0, c1.x * w1), max(c0.y * w0, c1.y * w1));
}

// Crisp 2-layer pixel-art caustic web for clear open-world shallows (lakes, cenotes,
// shallow ponds, river shelves, swamp margins — never the ocean): two Voronoi scales at
// different scroll rates combine into one cohesive sunlit light-net (crisp thin filaments
// with bright junction knots, zero blur / wobble smears).
fn world_caustic_web(p: vec2<f32>, t: f32, seed: f32, y_scale: f32) -> f32 {
    let a = world_caustic(p, t, seed, y_scale);
    let b = world_caustic(
        p * 1.83 + vec2<f32>(19.7, 7.3),
        t * 1.37 + 3.1,
        seed + 3.7,
        y_scale,
    );
    let web = max(a.y, b.y * 0.82);
    let knots = max(a.x, b.x * 0.75);
    return clamp(max(web * 0.92, knots), 0.0, 1.0);
}

// Gentle open-world depth luminance grading: keeps jewel hues true while adding subtle
// clarity in the shallows and richness in deep basins.
fn world_depth_grade(c: vec3<f32>, depth: f32) -> vec3<f32> {
    let deep_t = smoothstep(0.45, 0.98, depth);
    let shallow_t = 1.0 - smoothstep(0.0, 0.18, depth);
    var out = mix(c, c * vec3<f32>(0.90, 0.94, 1.02), deep_t * 0.35);
    out = mix(out, out * vec3<f32>(1.04, 1.04, 1.02), shallow_t * 0.30);
    return out;
}

fn swell_height(pos: vec2<f32>, t: f32, y_scale: f32) -> f32 {
    let p = vec2<f32>(pos.x, pos.y / y_scale);
    let w1 = sin(p.x * 0.065 + p.y * 0.085 - t * 1.6) * 0.45;
    let w2 = sin(p.x * 0.115 - p.y * 0.065 - t * 1.2 + 1.9) * 0.28;
    let w3 = cos(p.x * 0.042 + p.y * 0.125 + t * 0.9 + 3.4) * 0.20;
    return w1 + w2 + w3;
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Drifting pixel-art surface wavelets: wavy 1px highlight dashes that slide sideways.
fn wave_ribbon(px: vec2<f32>, t: f32, seed: f32, spacing: f32, speed: f32, density: f32) -> f32 {
    let ph = seed * 6.2831;
    let warp_y = px.y
        + sin(px.x * 0.052 + t * 1.1 + ph) * 2.1
        + sin(px.x * 0.118 - t * 0.8 + ph * 1.7) * 0.9;
    let row_f = warp_y / spacing;
    let row = floor(row_f);
    let center_dist = abs(fract(row_f) - 0.5) * spacing;
    if (center_dist > 0.52) {
        return 0.0;
    }
    let row_rnd = hash21(vec2<f32>(row, seed + 3.7));
    let row_speed = speed * (0.72 + 0.56 * row_rnd);
    let sx = px.x + t * row_speed + row_rnd * 43.0;
    let seg_len = 24.0 + row_rnd * 20.0;
    let seg = floor(sx / seg_len);
    let sf = fract(sx / seg_len);
    let sr = hash21(vec2<f32>(seg, row + seed * 7.1));
    let dash_on = step(sr, density);
    let dash_len = 0.20 + 0.34 * fract(sr * 17.3);
    let edge = 0.6 / seg_len;
    let in_dash = step(edge, sf) * step(sf, dash_len - edge);
    return dash_on * in_dash;
}

// Mirrors `river_center_y` / `river_half_width` in `src/water.rs` so all animated river
// layers flow along smooth, tear-free curvilinear channel coordinates (no dot(pos, fdir)
// rotation artifacts and no t * fspd phase scrambling over time).
fn river_center_y_wgsl(fx: f32, view_w: f32) -> f32 {
    let u = fx / max(view_w, 1.0);
    return 112.0 + 42.0 * u + 28.0 * sin(u * 3.14159265 * 2.15 - 0.55)
        - 10.0 * cos(u * 3.14159265 * 3.8 + 0.4);
}

fn river_channel_slope_wgsl(fx: f32, view_w: f32) -> f32 {
    let eps = 1.0;
    return (river_center_y_wgsl(fx + eps, view_w) - river_center_y_wgsl(fx - eps, view_w))
        / (2.0 * eps);
}

fn river_half_width_wgsl(fx: f32) -> f32 {
    let a = (fx - 130.0) / 76.0;
    let b = (fx - 295.0) / 62.0;
    let bend_pool = 12.0 * exp(-(a * a));
    let rapids_chute = -10.5 * exp(-(b * b));
    let organic = 4.0 * sin(fx * 0.024 + 0.6);
    return clamp(48.0 + bend_pool + rapids_chute + organic, 32.0, 66.0);
}

// Smooth curvilinear pixel-art river current ribbons in channel coordinates `(u_flow, v_flow)`.
// Every lane scrolls downstream at its own constant speed (never `t * varying_fspd`), so
// ribbons stay crisp and cohesive indefinitely and bend gracefully around boulders.
fn river_streak_layer(
    u_flow: f32,
    v_flow: f32,
    t: f32,
    spacing_perp: f32,
    seg_len: f32,
    speed_px: f32,
    seed: f32,
    density: f32,
) -> f32 {
    let v_wave = v_flow + sin(u_flow * 0.048 + seed * 6.2831) * 1.15;
    let row_f = v_wave / spacing_perp;
    let row = floor(row_f);
    let row_dist = abs(fract(row_f) - 0.5) * spacing_perp;
    if (row_dist > 0.55) {
        return 0.0;
    }
    let row_rnd = hash21(vec2<f32>(row, seed * 3.17));
    let lane_speed = speed_px * (0.82 + 0.36 * row_rnd);
    let u_shift = u_flow - t * lane_speed + row_rnd * seg_len;
    let seg = floor(u_shift / seg_len);
    let sf = fract(u_shift / seg_len);
    let s_rnd = hash21(vec2<f32>(seg, row + seed * 7.31));
    let dash_on = step(1.0 - density, s_rnd);
    let dash_len = 0.22 + 0.32 * fract(s_rnd * 13.7);
    let pad = 0.10;
    let in_dash = step(pad, sf) * step(sf, pad + dash_len);
    return dash_on * in_dash;
}

// Long flowing streamlines for open-world rivers: gently meandering bright threads that
// travel downstream along the real flow field, with a tapered tail and a foam head.
// `u` = along-flow world px, `v` = cross-flow world px. Returns (thread, foam_head).
fn world_flowstream(u: f32, v: f32, t: f32, seed: f32) -> vec2<f32> {
    let lane_f = v / 6.0;
    let lane = floor(lane_f);
    let lane_rnd = hash21(vec2<f32>(lane, seed * 2.13));
    let lane_center = (lane + 0.5) * 6.0 + sin(u * 0.030 + lane_rnd * 6.2831) * 2.0;
    let dv = abs(v - lane_center);
    if (dv > 1.0) {
        return vec2<f32>(0.0, 0.0);
    }
    let speed = 24.0 + 20.0 * lane_rnd;
    let uu = u - t * speed + lane_rnd * 37.0;
    let seg_len = 52.0 + 34.0 * hash21(vec2<f32>(lane, seed * 5.7));
    let seg = floor(uu / seg_len);
    let sf = fract(uu / seg_len);
    let s_rnd = hash21(vec2<f32>(seg, lane + seed * 3.1));
    let on = step(0.40, s_rnd);
    let thread = (1.0 - smoothstep(0.30, 1.0, dv)) * smoothstep(0.0, 0.12, sf)
        * (1.0 - smoothstep(0.92, 1.0, sf)) * on;
    let head = (1.0 - smoothstep(0.0, 1.2, dv)) * smoothstep(0.86, 0.98, sf)
        * (1.0 - smoothstep(0.98, 1.0, sf)) * on;
    return vec2<f32>(thread, head);
}

// Tear-free dual-phase flowing streamlines for curving open-world rivers.
// Never uses `dot(wpos, fdir)` (which stretches into moire at bends when wpos is large).
// Returns (streak_alpha, glint_head).
fn world_flowstream_dir(wpos: vec2<f32>, fdir: vec2<f32>, t: f32, fspd: f32, seed: f32) -> vec2<f32> {
    let cycle = 2.0;
    let drift = 24.0 + 22.0 * fspd;
    let p0 = fract(t / cycle);
    let p1 = fract(t / cycle + 0.5);
    let w0 = 1.0 - abs(2.0 * p0 - 1.0);
    let w1 = 1.0 - w0;
    let perp = vec2<f32>(-fdir.y, fdir.x);
    let freq = 0.145;

    // Directional line-integral ridge filter: averages 4 taps along ±fdir and compares against
    // perpendicular flank taps. Produces crisp 1-2 px flowing ribbons aligned with the exact
    // local river tangent at ANY world coordinate — zero `dot(wpos, fdir)` bend moire!
    let q0 = wpos - fdir * (p0 * drift) + vec2<f32>(seed * 3.1, 1.7);
    let a0 = (vnoise(q0 * freq)
        + vnoise((q0 - fdir * 4.5) * freq)
        + vnoise((q0 + fdir * 4.5) * freq)
        + vnoise((q0 - fdir * 9.0) * freq)) * 0.25;
    let s0 = (vnoise((q0 + perp * 2.6) * freq) + vnoise((q0 - perp * 2.6) * freq)) * 0.5;
    let r0 = smoothstep(0.065, 0.145, a0 - s0) * smoothstep(0.46, 0.62, a0);

    let q1 = wpos - fdir * (p1 * drift) + vec2<f32>(37.0 + seed * 1.9, 23.0);
    let a1 = (vnoise(q1 * freq)
        + vnoise((q1 - fdir * 4.5) * freq)
        + vnoise((q1 + fdir * 4.5) * freq)
        + vnoise((q1 - fdir * 9.0) * freq)) * 0.25;
    let s1 = (vnoise((q1 + perp * 2.6) * freq) + vnoise((q1 - perp * 2.6) * freq)) * 0.5;
    let r1 = smoothstep(0.065, 0.145, a1 - s1) * smoothstep(0.46, 0.62, a1);

    let thread = clamp(r0 * w0 + r1 * w1, 0.0, 1.0);
    let head = smoothstep(0.58, 0.88, max(r0 * w0, r1 * w1));
    return vec2<f32>(thread, head);
}

// Calm world-anchored shimmer offset (sub-pixel, no generated ocean waves). Drifts
// slowly for lakes/ocean/swamp and is advected downstream along `fdir` in rivers.
fn world_shimmer_offset(
    p: vec2<f32>,
    t: f32,
    fdir: vec2<f32>,
    fspd: f32,
    is_flow: bool,
) -> vec2<f32> {
    var p1 = p + vec2<f32>(t * 2.6, t * 1.1);
    var p2 = p - vec2<f32>(t * 1.7, -t * 2.1);
    if (is_flow) {
        p1 = p - fdir * (t * (10.0 + 14.0 * fspd));
        p2 = p - fdir * (t * (17.0 + 20.0 * fspd)) + vec2<f32>(13.7, 7.3);
    }
    let n1 = vec2<f32>(
        vnoise(p1 * 0.11 + vec2<f32>(1.3, 4.1)),
        vnoise(p1 * 0.11 + vec2<f32>(7.7, 2.3)),
    ) - 0.5;
    let n2 = vec2<f32>(
        vnoise(p2 * 0.19 + vec2<f32>(3.1, 9.7)),
        vnoise(p2 * 0.19 + vec2<f32>(8.3, 5.9)),
    ) - 0.5;
    return n1 * 0.72 + n2 * 0.38;
}

// Sparse crisp pixel-art ripple tips: short horizontal dashes that drift calmly with the
// current (world-anchored, row-locked like classic top-down water). Returns 0 or 1.
fn world_ripple_dash(
    p: vec2<f32>,
    t: f32,
    fdir: vec2<f32>,
    fspd: f32,
    is_flow: bool,
    seed: f32,
) -> f32 {
    let drift = select(
        vec2<f32>(t * 3.2, 0.0),
        fdir * (t * (14.0 + 16.0 * fspd)),
        is_flow,
    );
    let q = p - drift;
    let row_f = q.y / 11.0 + sin(q.x * 0.06 + seed * 1.7) * 0.25;
    let row = floor(row_f);
    let ry = abs(fract(row_f) - 0.5) * 11.0;
    if (ry > 0.55) {
        return 0.0;
    }
    let rnd = hash21(vec2<f32>(row, seed * 3.7));
    let dash_len = 8.0 + 10.0 * rnd;
    let sx = q.x / dash_len + rnd * 7.0;
    let seg = floor(sx);
    let sf = fract(sx);
    let sr = hash21(vec2<f32>(seg, row + seed * 5.1));
    if (sr > 0.72 && sf > 0.18 && sf < 0.52) {
        return 1.0;
    }
    return 0.0;
}

// Calm shore-lap rhythm shared with `shore_lap` in `src/smooth_terrain/water_world.rs`.
// Uses only plain sins of world screen coordinates so Rust (wet sand) and the shader
// (visible swash tongue) agree exactly. Returns (rise 0..1, lobe 0.25..1).
fn world_shore_lap(p: vec2<f32>, t: f32) -> vec2<f32> {
    let phase = t * 1.15
        + 1.9 * sin(p.x * 0.028 + p.y * 0.021 + 1.7)
        + 0.9 * sin(p.x * 0.061 - p.y * 0.037 + 0.4);
    let lap = 0.5 + 0.5 * sin(phase);
    let rise = smoothstep(0.30, 0.78, lap);
    let lobe = clamp(
        0.55
            + 0.28 * sin(p.x * 0.025 + p.y * 0.018 + 1.3)
            + 0.17 * sin(p.x * 0.055 - p.y * 0.030 - 0.6),
        0.25,
        1.0,
    );
    return vec2<f32>(rise, lobe);
}

// Two-tone swaying aquatic flora tuft (kelp / hornwort / seagrass).
// Returns vec2(mask, height_01) so callers shade the root darker and tips sunlit.
fn eval_kelp_tuft(
    px: vec2<f32>,
    anchor: vec2<f32>,
    blades: i32,
    height_px: f32,
    t: f32,
    phase: f32,
) -> vec2<f32> {
    let dx = px.x - anchor.x;
    let dy = anchor.y - px.y;
    if (dy < -1.0 || dy > height_px + 2.0 || abs(dx) > 18.0) {
        return vec2<f32>(0.0, 0.0);
    }
    var mask = 0.0;
    var best_h = 0.0;
    for (var i = 0; i < blades; i = i + 1) {
        let fi = f32(i) - f32(blades - 1) * 0.5;
        let bl_h = floor(height_px * (0.72 + 0.28 * fract(sin(fi * 17.3 + phase) * 4375.5)));
        if (dy < 0.0 || dy > bl_h) {
            continue;
        }
        let h_norm = dy / max(bl_h, 1.0);
        let sway = round(sin(t * 2.0 + phase + fi * 1.2 + h_norm * 2.4) * (h_norm * h_norm * 3.2));
        let cx = round(fi * 3.6 + sway + h_norm * fi * 1.2);
        let half_w = step(h_norm, 0.72) * 1.0;
        let m = step(abs(dx - cx), half_w * 0.65);
        if (m > 0.5) {
            mask = 1.0;
            best_h = max(best_h, h_norm);
        }
    }
    return vec2<f32>(mask, best_h);
}

// Streamlined downstream-bent emerald river-crowfoot / eelgrass ribbons.
// Uses constant-speed sine sway in channel coordinates (zero phase tearing over time).
fn eval_river_ribbon_weed(
    px: vec2<f32>,
    anchor: vec2<f32>,
    dir: vec2<f32>,
    strands: i32,
    length_px: f32,
    t: f32,
    phase: f32,
) -> vec2<f32> {
    let rel = px - anchor;
    let perp = vec2<f32>(-dir.y, dir.x);
    let along = dot(rel, dir);
    let across = dot(rel, perp);
    if (along < -1.0 || along > length_px + 2.0 || abs(across) > 10.0) {
        return vec2<f32>(0.0, 0.0);
    }
    var mask = 0.0;
    var best_u = 0.0;
    for (var i = 0; i < strands; i = i + 1) {
        let fi = f32(i) - f32(strands - 1) * 0.5;
        let st_len = floor(length_px * (0.70 + 0.30 * fract(sin(fi * 13.7 + phase) * 2841.3)));
        if (along < 0.0 || along > st_len) {
            continue;
        }
        let u = along / max(st_len, 1.0);
        let sway = sin(t * 3.1 - u * 4.2 + phase + fi * 1.4) * (u * u * 2.2);
        let cy = round(fi * 2.4 + sway);
        let half_w = select(0.55, 0.95, u < 0.55);
        if (abs(across - cy) <= half_w) {
            mask = 1.0;
            best_u = max(best_u, u);
        }
    }
    return vec2<f32>(mask, best_u);
}

// Procedural jittered-cell generator for swaying submerged kelp / hornwort / seagrass tufts.
// Reads live `meta_tex` (depth, solid, lily) and optionally `flow_tex.b` (wave exposure on
// Beach) so vegetation automatically tracks any procedural shoreline, depth shelf, or cove.
fn procedural_swaying_tufts(
    px: vec2<f32>,
    t: f32,
    cell_w: f32,
    cell_h: f32,
    prob: f32,
    blades: i32,
    max_h: f32,
    depth_min: f32,
    depth_max: f32,
    max_exposure: f32,
    use_exposure_gate: bool,
    seed: f32,
    vw: i32,
    vh: i32,
) -> vec2<f32> {
    let wpx = px + u.world_origin.xy;
    let base_cx = floor(wpx.x / cell_w);
    let base_cy = floor(wpx.y / cell_h);
    var best = vec2<f32>(0.0, 0.0);
    for (var oy = 0; oy <= 1; oy = oy + 1) {
        for (var ox = -1; ox <= 1; ox = ox + 1) {
            let cx = base_cx + f32(ox);
            let cy = base_cy + f32(oy);
            let cs = vec2<f32>(cx, cy) + vec2<f32>(seed, seed * 0.61);
            if (hash21(cs) > prob) {
                continue;
            }
            let jx = 0.18 + 0.64 * hash21(cs + vec2<f32>(11.3, 4.7));
            let jy = 0.18 + 0.64 * hash21(cs + vec2<f32>(2.9, 19.1));
            let anchor = vec2<f32>((cx + jx) * cell_w, (cy + jy) * cell_h) - u.world_origin.xy;
            let ai = clamp(vec2<i32>(floor(anchor)), vec2<i32>(0), vec2<i32>(vw - 1, vh - 1));
            let am = textureLoad(meta_tex, ai, 0);
            let is_water = am.r <= 0.5 && !(am.b > 0.93 && am.b < 0.97);
            if (!is_water || am.g < depth_min || am.g > depth_max) {
                continue;
            }
            if (use_exposure_gate) {
                let af = textureLoad(flow_tex, ai, 0);
                if (af.b > max_exposure) {
                    continue;
                }
            }
            let h = max_h * (0.68 + 0.32 * hash21(cs + vec2<f32>(7.7, 13.3)));
            let phase = hash21(cs + vec2<f32>(23.1, 3.7)) * 6.2831853;
            let res = eval_kelp_tuft(px, anchor, blades, h, t, phase);
            if (res.x > best.x || (res.x > 0.5 && res.y > best.y)) {
                best = res;
            }
        }
    }
    return best;
}

// Procedural jittered-cell generator for downstream-bent river eelgrass / crowfoot ribbons.
// Uses constant-speed channel sway (zero `t * fspd` phase tearing) and gates on live river
// depth + flow speed from `meta_tex` and `flow_tex`.
fn procedural_river_ribbons(
    px: vec2<f32>,
    dir: vec2<f32>,
    t: f32,
    cell_w: f32,
    cell_h: f32,
    prob: f32,
    strands: i32,
    max_len: f32,
    depth_min: f32,
    depth_max: f32,
    min_flow: f32,
    max_flow: f32,
    seed: f32,
    vw: i32,
    vh: i32,
) -> vec2<f32> {
    let wpx = px + u.world_origin.xy;
    let base_cx = floor(wpx.x / cell_w);
    let base_cy = floor(wpx.y / cell_h);
    var best = vec2<f32>(0.0, 0.0);
    for (var oy = -1; oy <= 1; oy = oy + 1) {
        for (var ox = -1; ox <= 0; ox = ox + 1) {
            let cx = base_cx + f32(ox);
            let cy = base_cy + f32(oy);
            let cs = vec2<f32>(cx, cy) + vec2<f32>(seed, seed * 0.73);
            if (hash21(cs) > prob) {
                continue;
            }
            let jx = 0.16 + 0.68 * hash21(cs + vec2<f32>(5.3, 17.9));
            let jy = 0.16 + 0.68 * hash21(cs + vec2<f32>(13.1, 8.7));
            let anchor = vec2<f32>((cx + jx) * cell_w, (cy + jy) * cell_h) - u.world_origin.xy;
            let ai = clamp(vec2<i32>(floor(anchor)), vec2<i32>(0), vec2<i32>(vw - 1, vh - 1));
            let am = textureLoad(meta_tex, ai, 0);
            let is_water = am.r <= 0.5 && !(am.b > 0.93 && am.b < 0.97);
            if (!is_water || am.g < depth_min || am.g > depth_max) {
                continue;
            }
            let af = textureLoad(flow_tex, ai, 0);
            if (af.b < min_flow || af.b > max_flow) {
                continue;
            }
            let len_px = max_len * (0.72 + 0.28 * hash21(cs + vec2<f32>(9.1, 21.3)));
            let phase = hash21(cs + vec2<f32>(19.7, 2.3)) * 6.2831853;
            let res = eval_river_ribbon_weed(px, anchor, dir, strands, len_px, t, phase);
            if (res.x > best.x || (res.x > 0.5 && res.y > best.y)) {
                best = res;
            }
        }
    }
    return best;
}

// Procedural Bull Kelp (Nereocystis luetkeana): amber-olive swaying stipe rising to a
// bobbing golden pneumatocyst float bulb and trailing fronds, gated on live depth & exposure.
// Returns vec2(mask, part_code: 0=stipe, 0.5=blade, 1.0=golden float bulb).
fn procedural_bull_kelp(
    px: vec2<f32>,
    t: f32,
    cell_w: f32,
    cell_h: f32,
    prob: f32,
    depth_min: f32,
    depth_max: f32,
    max_exposure: f32,
    seed: f32,
    vw: i32,
    vh: i32,
) -> vec2<f32> {
    let wpx = px + u.world_origin.xy;
    let base_cx = floor(wpx.x / cell_w);
    let base_cy = floor(wpx.y / cell_h);
    var best = vec2<f32>(0.0, 0.0);
    for (var oy = 0; oy <= 1; oy = oy + 1) {
        for (var ox = -1; ox <= 1; ox = ox + 1) {
            let cx = base_cx + f32(ox);
            let cy = base_cy + f32(oy);
            let cs = vec2<f32>(cx, cy) + vec2<f32>(seed, seed * 0.59);
            if (hash21(cs) > prob) {
                continue;
            }
            let jx = 0.22 + 0.56 * hash21(cs + vec2<f32>(6.1, 14.3));
            let jy = 0.22 + 0.56 * hash21(cs + vec2<f32>(17.3, 3.9));
            let anchor = vec2<f32>((cx + jx) * cell_w, (cy + jy) * cell_h) - u.world_origin.xy;
            let ai = clamp(vec2<i32>(floor(anchor)), vec2<i32>(0), vec2<i32>(vw - 1, vh - 1));
            let am = textureLoad(meta_tex, ai, 0);
            let is_water = am.r <= 0.5 && !(am.b > 0.93 && am.b < 0.97);
            if (!is_water || am.g < depth_min || am.g > depth_max) {
                continue;
            }
            let af = textureLoad(flow_tex, ai, 0);
            if (af.b > max_exposure) {
                continue;
            }
            let h = 11.0 + 7.0 * hash21(cs + vec2<f32>(2.7, 9.5));
            let phase = hash21(cs + vec2<f32>(19.1, 5.3)) * 6.2831853;
            let dy = anchor.y - px.y;
            let dx = px.x - anchor.x;
            if (dy < -1.0 || dy > h + 5.0 || abs(dx) > 10.0) {
                continue;
            }
            let tip_sway = round(sin(t * 1.65 + phase) * 2.6);
            let bulb_pos = vec2<f32>(anchor.x + tip_sway, anchor.y - h);
            let bdist = length(px - bulb_pos);
            if (bdist <= 1.55) {
                return vec2<f32>(1.0, 1.0);
            }
            if (dy >= 0.0 && dy <= h) {
                let hn = dy / max(h, 1.0);
                let sx = round(sin(t * 1.65 + phase + hn * 1.8) * (hn * hn * 2.6));
                if (abs(dx - sx) <= 0.55) {
                    best = vec2<f32>(1.0, 0.0);
                }
            }
            // Two drifting canopy blades trailing slightly sideways from the float bulb
            let blade_dir = select(-1.0, 1.0, hash21(cs + vec2<f32>(8.3, 1.1)) > 0.5);
            let bd_x = (px.x - bulb_pos.x) * blade_dir;
            let bd_y = px.y - (bulb_pos.y + sin(t * 2.1 + phase + bd_x * 0.45) * 1.1);
            if (bd_x >= 1.5 && bd_x <= 7.5 && abs(bd_y) <= 0.75) {
                best = vec2<f32>(1.0, 0.5);
            }
        }
    }
    return best;
}

// Grounded 1px cool-teal contact shadow cast beneath broad floating lily pads (ignores thin
// 1px reed stalks by requiring two adjacent pad pixels directly north-west / north).
fn lily_pad_shadow(px_i: vec2<i32>, vw: i32, vh: i32) -> f32 {
    let p_n = clamp(px_i + vec2<i32>(0, -1), vec2<i32>(0), vec2<i32>(vw - 1, vh - 1));
    let p_nw = clamp(px_i + vec2<i32>(-1, -1), vec2<i32>(0), vec2<i32>(vw - 1, vh - 1));
    let mn = textureLoad(meta_tex, p_n, 0);
    let mnw = textureLoad(meta_tex, p_nw, 0);
    let n_is_lily = mn.r <= 0.5 && mn.b > 0.93 && mn.b < 0.97;
    let nw_is_lily = mnw.r <= 0.5 && mnw.b > 0.93 && mnw.b < 0.97;
    if (n_is_lily && nw_is_lily) {
        return 1.0;
    }
    return 0.0;
}

// Mirrors `beach_shore_y` in `src/water.rs` so ocean waves & wet-sand swash align seamlessly.
fn beach_shore_y_wgsl(fx: f32) -> f32 {
    let t = (fx - 216.0) / 230.0;
    let cove = 112.0 + 18.0 * min(t * t, 1.5);
    let scallop = sin(fx * 0.022 + 0.4) * 5.2 + sin(fx * 0.056 - 1.1) * 2.4;
    return cove + scallop;
}

// Pixel-art foam lace field: two moving value-noise octaves + one slow billow gate.
// Sampled once per pixel so holes stay connected, never per-frame random static.
fn beach_lace(px: vec2<f32>, tg: f32) -> f32 {
    let cell = floor(px);
    let n1 = vnoise(cell * 0.125 + vec2<f32>(tg * 0.20, -tg * 0.10));
    let n2 = vnoise(cell * 0.31 + vec2<f32>(-tg * 0.35 + 13.0, tg * 0.15 + 7.0));
    let n3 = vnoise(cell * 0.05 + vec2<f32>(tg * 0.06 + 3.7, 11.3));
    return 0.46 * n1 + 0.34 * n2 + 0.20 * n3;
}

// World-anchored lace coordinate warp: breaks the grid-aligned triangular value-noise
// cells of `beach_lace` into organic, wavy foam patches (open-world foam only).
fn world_lace_px(p: vec2<f32>) -> vec2<f32> {
    return p + vec2<f32>(
        vnoise(p * 0.045 + vec2<f32>(1.7, 4.3)),
        vnoise(p * 0.045 + vec2<f32>(5.1, 2.7)),
    ) * 7.0;
}

// Shared surf-boulder crash helper mirroring BEACH_SURF_BOULDERS & BEACH_BOULDER_SMASH_SPEC in src/water.rs.
// Returns (period_secs, phase_offset) for boulder index 0..3.
fn boulder_smash_spec(idx: i32) -> vec2<f32> {
    if (idx == 0) { return vec2<f32>(3.60, 0.42); }
    if (idx == 1) { return vec2<f32>(3.10, 0.12); }
    if (idx == 2) { return vec2<f32>(3.40, 0.68); }
    return vec2<f32>(3.90, 0.88);
}

fn boulder_geom(idx: i32) -> vec4<f32> {
    if (idx == 0) { return vec4<f32>(78.0, 182.0, 16.0, 10.2); }
    if (idx == 1) { return vec4<f32>(128.0, 212.0, 11.5, 7.4); }
    if (idx == 2) { return vec4<f32>(292.0, 194.0, 14.5, 9.2); }
    return vec4<f32>(404.0, 174.0, 13.5, 8.4);
}

// Animated splash sheet climbing UP the seaward face of solid surf boulders on impact (3D height cue!).
// Returns vec2(splash_intensity_01, wet_band_01).
fn eval_boulder_smash_on_rock(pos: vec2<f32>, t: f32) -> vec2<f32> {
    var splash = 0.0;
    var wet = 0.0;
    for (var i = 0; i < 4; i = i + 1) {
        let g = boulder_geom(i);
        let sp = boulder_smash_spec(i);
        let ux = (pos.x - g.x) / g.z;
        let uy = (pos.y - g.y) / g.w;
        if (ux * ux + uy * uy > 1.35 || uy < -0.55) {
            continue;
        }
        // Darkened glistening wet-rock band wrapping the lower surf line
        if (uy > 0.32) {
            wet = max(wet, smoothstep(0.32, 0.78, uy));
        }
        let u = fract(t / sp.x + sp.y);
        if (u > 0.36) {
            continue;
        }
        // Fast explosive climb up the rock face (0..0.09), then drip/slide back down (0.09..0.36)
        let climb = select(
            pow(1.0 - (u - 0.09) / 0.27, 1.45),
            pow(u / 0.09, 0.55),
            u < 0.09,
        );
        // Jagged vertical water tongues along the rock width
        let col = sin(ux * 7.2 + f32(i) * 1.7) * 0.18 + sin(ux * 13.0 - u * 9.0) * 0.09;
        let top_y = 0.88 - climb * (1.28 - abs(ux) * 0.38) + col;
        if (uy >= top_y) {
            let depth_in = uy - top_y;
            let is_draining = u >= 0.12;
            let streak = hash21(vec2<f32>(floor(pos.x), floor(pos.y * 0.5 - t * 6.0) + f32(i) * 3.1));
            if (depth_in < 0.22) {
                splash = max(splash, 1.0); // crisp pure white splash crown lip climbing the stone!
            } else if (!is_draining || streak > (u - 0.08) * 2.1) {
                splash = max(splash, select(0.65, 1.0, streak > 0.58));
            }
        }
    }
    return vec2<f32>(splash, wet);
}

fn sparkle_hit(
    p: vec2<i32>,
    view_w: i32,
    view_h: i32,
    qt: f32,
    sparkle_thresh: f32,
) -> f32 {
    if (p.x < 1 || p.y < 1 || p.x >= view_w - 1 || p.y >= view_h - 1) {
        return 0.0;
    }
    let mp = textureLoad(meta_tex, p, 0);
    if (mp.r > 0.5 || mp.g < 0.08) {
        return 0.0;
    }
    let uv = (vec2<f32>(f32(p.x), f32(p.y)) + 0.5) / vec2<f32>(f32(view_w), f32(view_h));
    let sp = textureSampleLevel(sim_tex, sim_sampler, uv, 0.0);
    let dh_dx = abs((sp.g - 0.5) / 0.45);
    if (dh_dx < sparkle_thresh) {
        return 0.0;
    }
    let wp = p + vec2<i32>(i32(round(u.world_origin.x)), i32(round(u.world_origin.y)));
    let rnd = hash21(vec2<f32>(f32(wp.x), f32(wp.y)) + vec2<f32>(qt * 3.17, qt * 5.41));
    return step(0.985, rnd) * (1.0 + step(0.996, rnd));
}

// ============================================================================
// Cenote waterfall — carved stone spring on the cliff-top, a bright bulging
// crest, a falling sheet driven by the live sim flow field (`flow_tex` R) and
// rendered in the same depth-palette bands + lacy foam tones as the pool water.
// Integer-pixel, 8/10/12 FPS quantised; the plunge-pool churn itself is the
// live sim foam drawn by the water shader (no overlay blob / fake rings).
// ============================================================================
fn wf_tile_half_w(pos_y: f32) -> f32 {
    let top = u.waterfall.y;
    let bot = u.waterfall.z;
    let rel = clamp((pos_y - top) / max(bot - top, 1.0), 0.0, 1.0);
    return floor(u.waterfall.w * (0.86 + 0.20 * rel));
}

fn wf_face_half_w(py: f32) -> f32 {
    let top = u.waterfall.y;
    let lip = top + 10.0;
    let bot = u.waterfall.z;
    if (py < lip) {
        return 9.4 + (py - top) * 0.44;
    }
    let fall = clamp((py - lip) / max(bot - lip, 1.0), 0.0, 1.0);
    return 12.6 + 3.1 * fall;
}

fn wf_stone(px: f32, py: f32, dx: f32, near_edge: bool, top: f32, lip: f32) -> vec3<f32> {
    let rn = hash21(vec2<f32>(floor(px / 2.0) + 11.0, floor(py / 2.0) + 5.0));
    // Wet cliff stone in the same warm slate family as the surrounding Cenote rock face.
    var col = srgb_rgb(92.0, 88.0, 88.0);
    if (rn > 0.70) {
        col = srgb_rgb(58.0, 56.0, 64.0);
    } else if (rn < 0.26) {
        col = srgb_rgb(126.0, 120.0, 114.0);
    }
    if (near_edge) {
        if (py >= lip + 1.0) {
            col = srgb_rgb(34.0, 42.0, 52.0);
        } else {
            col = srgb_rgb(52.0, 54.0, 62.0);
        }
    }
    if (py <= top && dx < -2.0 && rn < 0.5) {
        col = srgb_rgb(150.0, 140.0, 124.0);
    }
    return col;
}

// Procedural Cenote waterfall: carved spring mouth, bulging lip, a falling sheet driven by
// the LIVE sim flow field (`flow_tex` R: 0..1 stream energy advected down the face each tick),
// and lacy whitewater at the foot. Colours come from the same `depth_palette` bands and foam
// tones as the pool water, so the cascade and the water read as one body.
fn cenote_waterfall_box(pos: vec2<f32>, px: vec2<f32>, t: f32) -> vec4<f32> {
    let cx = u.waterfall.x;
    let top = u.waterfall.y;
    let bot = u.waterfall.z;
    let lip = top + 10.0;
    let dx = pos.x - cx;
    let ax = abs(dx);
    let py = px.y;
    let thw = wf_tile_half_w(pos.y);
    if (py < top - 2.0 || py > bot + 1.0 || ax > thw) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    // ---- silhouette / rock frame ----
    var hw = wf_face_half_w(py);
    if (py >= lip) {
        let side = select(-1.0, 1.0, dx > 0.0);
        let extra = select(0.0, 1.3, dx > 0.0);
        hw = hw + 0.95 * sin((py + 0.5) * 0.40 + side * 2.8 + extra)
            + 0.40 * sin((py + 0.5) * 0.93 + side * 1.1);
    }
    hw = min(hw, thw - 1.0);
    let inside = hw - ax;

    if (!(inside >= 0.0 && py >= top)) {
        if (py < top) {
            // carved stone lintel + shadowed spring mouth above the water
            if (ax < 6.0) {
                if (py == top - 2.0 && ax < 3.0) {
                    return vec4<f32>(depth_palette(2), 1.0);
                }
                return vec4<f32>(depth_palette(3), 1.0);
            }
            return vec4<f32>(wf_stone(px.x, py, dx, false, top, lip), 1.0);
        }
        return vec4<f32>(wf_stone(px.x, py, dx, inside > -1.2, top, lip), 1.0);
    }

    let edge = inside;
    // Same water palette as the pool: flat depth-palette steps + shared whitewater tones.
    // HDR whitewater tones: >1.0 linear so the main camera's bloom catches spray & crests.
    let c_foam = srgb_rgb(235.0, 253.0, 251.0) * 1.5;  // color_foam
    let c_hi = srgb_rgb(198.0, 250.0, 244.0) * 1.25;   // color_crest_hi
    let c_shoal = depth_palette(0);
    let c_shallow = depth_palette(1);
    let c_mid = depth_palette(2);
    let c_deep = depth_palette(3);
    let c_abyss = depth_palette(4);
    let wf_px = clamp(
        vec2<i32>(px),
        vec2<i32>(0),
        vec2<i32>(i32(u.ambient_and_grid.z) - 1, i32(u.ambient_and_grid.w) - 1),
    );
    // Live falling-water flow (0..1): broad smooth streams fed at the lip and advected down.
    let flow = textureLoad(flow_tex, wf_px, 0).r;
    let fl = clamp(flow, 0.0, 1.0);
    let tg8 = floor(t * 8.0) / 8.0;
    let lace = beach_lace(px, tg8);

    if (py < lip) {
        // ===== spring stream running over the cliff-top toward the lip =====
        var col = c_shallow;
        if (fl > 0.48) { col = c_shoal; }
        if (fl > 0.70) { col = c_hi; }
        let run = py - top;
        let sy = (py + 0.5) - t * (42.0 + 2.0 * run);
        let ry = floor(sy / 2.0);
        let cw = floor((px.x + floor(hash21(vec2<f32>(ry + 1.0, 3.7)) * 4.0)) / 3.0);
        let rh = hash21(vec2<f32>(ry, cw));
        if (rh > 0.86) { col = c_hi; }
        if (rh > 0.96) { col = c_foam; }
        if (edge < 1.2) {
            col = select(c_foam, c_hi, (i32(px.y) & 1) == 0);
        } else if (edge < 2.2) {
            col = mix(col, c_deep, 0.5);
        }
        if (py == top) {
            col = select(c_hi, c_foam, ax < 4.6);
        }
        if (py == top + 1.0) {
            col = c_hi;
        }
        if (py == top + 8.0 || py == top + 9.0) {
            if (ax <= wf_face_half_w(py) - 1.5) { col = c_hi; }
        }
        return vec4<f32>(col, 1.0);
    }

    // ===== crest: white bulging spill, then the dark overhang shadow =====
    if (py == lip) {
        let scallop = hash21(vec2<f32>(floor((px.x - cx + 40.0) / 2.0) + 3.0, 2.0));
        return vec4<f32>(select(c_foam, c_hi, scallop > 0.8), 1.0);
    }
    if (py == lip + 1.0) {
        var col = c_deep;
        let th = hash21(vec2<f32>(floor((px.x - cx + 40.0) / 3.0) + 2.0, floor(t * 6.0) + 7.0));
        if (th > 0.62) { col = c_hi; }
        if (th > 0.82) { col = c_foam; }
        if (edge < 1.2) { col = c_abyss; }
        return vec4<f32>(col, 1.0);
    }
    if (py == lip + 2.0) {
        var col = c_mid;
        if (edge < 1.2) { col = c_abyss; }
        return vec4<f32>(col, 1.0);
    }

    // ===== falling sheet: the pool's water palette, streaming down =====
    // 1. Broad live streams: deep gaps -> turquoise body -> shoal fast threads -> crest tint.
    let fall = clamp((py - lip) / max(bot - lip, 1.0), 0.0, 1.0);
    var tone = 1;
    if (fl < 0.30) { tone = 0; } else if (fl > 0.80) { tone = 3; } else if (fl > 0.56) { tone = 2; }
    // 2. Toon wave steps of the falling water: wavy bright crest lines, a lifted lit face and a
    //    shaded trough that slide down the sheet like the pool's surface waves. Tone steps:
    //    0 = cerulean, 1 = turquoise, 2 = shoal, 3 = crest tint.
    let warp = 2.6 * sin((px.x - cx) * 0.24 + py * 0.05 - t * 3.0)
        + 1.2 * sin((px.x - cx) * 0.52 - py * 0.10 - t * 4.2);
    let ph = (py - t * 66.0 + warp + fl * 6.0) / 11.0;
    let fr = fract(ph);
    if (fr < 0.14 && fl > 0.28) {
        tone = select(2, 3, fl > 0.46);
    } else if (fr < 0.34) {
        tone = min(tone + 1, 3);
    } else if (fr >= 0.64 && fr < 0.86) {
        tone = max(tone - 1, 0);
    }
    var col = c_shallow;
    if (tone == 0) { col = c_mid; }
    else if (tone == 2) { col = c_shoal; }
    else if (tone == 3) { col = c_hi; }

    // 3. Lit rim on the left, shaded rim on the right (matches the top-left world light).
    if (edge < 1.2 && fall < 0.80) {
        col = select(c_deep, c_hi, dx < 0.0);
    } else if (edge < 2.2 && fall < 0.80 && dx > 0.0) {
        col = mix(col, c_mid, 0.55);
    }
    // under-lip shadow
    if (py <= lip + 5.0) {
        let shd = (lip + 6.0 - (py + 0.5)) / 4.0;
        col = mix(col, c_deep, clamp(shd * 0.5, 0.0, 0.55));
    }
    // 4. Whitewater builds at the foot in coherent lacy patches (shared lace field, same
    //    white core -> mint fringe language as the pool foam and beach breakers).
    let foot = smoothstep(bot - 13.0, bot - 2.0, py + 2.5 * sin((px.x - cx) * 0.30 + fl * 5.0));
    let aer = foot * (0.55 + 0.45 * fl);
    let foam_lace = smoothstep(0.36, 0.64, lace);
    let ff = aer * (0.22 + 0.98 * foam_lace);
    if (ff > 0.42) { col = c_hi; }
    if (ff > 0.60) { col = c_foam; }
    // ragged white foam lip right at the impact line
    let tf = floor(t * 12.0) / 12.0;
    if (py >= bot && fl > 0.40) {
        if (hash21(vec2<f32>(floor((px.x - cx + 64.0) / 2.0) + 8.0, tf + 1.0)) > 0.30) {
            col = c_foam;
        }
    }
    // 5. Sparse fast droplet dashes sliding down the strongest streams (motion accent).
    let dxi = floor(px.x);
    let h0 = hash21(vec2<f32>(dxi, 17.0));
    if (h0 > 0.52 && fl > 0.38 && py > lip + 3.0 && py < bot - 2.0) {
        let spd = 78.0 + 44.0 * hash21(vec2<f32>(dxi, 5.0));
        let dph = (py - t * spd + h0 * 23.0) / 9.0;
        let dseg = floor(dph);
        let dsf = dph - dseg;
        if (hash21(vec2<f32>(dxi, dseg + 3.0)) > 0.64 && dsf < 0.30) {
            col = select(c_hi, c_foam, hash21(vec2<f32>(dxi, dseg + 9.0)) > 0.75);
        }
    }
    return vec4<f32>(col, 1.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let view_w = i32(u.ambient_and_grid.z);
    let view_h = i32(u.ambient_and_grid.w);
    let view_size = vec2<f32>(f32(view_w), f32(view_h));

    let px = floor(in.uv * view_size);
    let pos = px + 0.5;
    let snapped_uv = pos / view_size;
    let px_i = clamp(vec2<i32>(px), vec2<i32>(0, 0), vec2<i32>(view_w - 1, view_h - 1));

    let t = u.time_and_params.x;
    let qt = floor(t * 8.0);
    let y_scale = u.time_and_params.y;
    let caustics_strength = u.time_and_params.w;

    let shore_foam_base = u.visual_params.x;
    let crest_thresh = u.visual_params.y;
    let sparkle_thresh = u.visual_params.z;
    let bayer_on = u.visual_params.w > 0.5;

    let ambient_amp = u.ambient_and_grid.x;
    let ambient_on = u.ambient_and_grid.y > 0.5;

    let m_exact = textureLoad(meta_tex, px_i, 0);
    let is_solid = m_exact.r > 0.5;

    let scene_mode = i32(round(u.flow_params.x));
    let is_world = scene_mode == 6;
    // HDR highlight palette in fixed bloom scenes; non-clipped crisp aqua-white in open world
    // (`terrain` uses plain Camera2d without Bloom/Tonemapping, so >1.0 clips hues to flat white).
    let bloom_foam = select(1.4, 1.0, is_world);
    let bloom_crest = select(1.2, 1.0, is_world);
    let bloom_spark = select(2.2, 1.0, is_world);
    let color_foam = srgb_rgb(235.0, 253.0, 251.0) * bloom_foam;
    let color_crest_hi = srgb_rgb(198.0, 250.0, 244.0) * bloom_crest;
    let color_sparkle = srgb_rgb(255.0, 255.0, 255.0) * bloom_spark;
    // Open-world per-pixel water style from `flow_tex.a`:
    // 0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp.
    // Each style routes to the exact original per-scene shader branch below, so every
    // water body keeps its own palette, wave style, caustics, flora and reflections.
    var world_style = -1;
    if (is_world) {
        let wf = textureLoad(flow_tex, px_i, 0);
        world_style = i32(round(wf.a * 5.0));
    }
    let is_cenote = scene_mode == 0 || (is_world && world_style == 3);
    let is_river = scene_mode == 1 || (is_world && world_style == 4);
    let is_beach = scene_mode == 2 || (is_world && world_style == 1);
    let is_pond = scene_mode == 3 || (is_world && world_style == 2);
    let is_swamp = scene_mode == 4 || (is_world && world_style == 5);
    let is_ocean = scene_mode == 5 || (is_world && world_style == 0);
    let wpos = pos + u.world_origin.xy;
    let wpx = px + u.world_origin.xy;
    let is_lily = !is_solid && m_exact.b > 0.93 && m_exact.b < 0.97;

    if (is_lily) {
        // Floating lily pads & lotus blossoms stay crisp above water in both scenes
        let lily_rgb = textureSampleLevel(scene_tex, scene_sampler, snapped_uv, 0.0).rgb;
        return vec4<f32>(lily_rgb, 1.0);
    }

    if (is_solid) {
        if (is_world) {
            if (m_exact.a > 0.5) {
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
                let f_sand = textureLoad(flow_tex, px_i, 0);
                let wet_here = f_sand.a;
                let dist_up = m_exact.b * 255.0;
                let tg = floor(t * 8.0) / 8.0;

                // Exact unit direction toward nearest water (packed in flow_tex.rg).
                let raw_to_w = f_sand.rg * 2.0 - 1.0;
                var to_w = vec2<f32>(1.0, 0.0);
                if (length(raw_to_w) > 0.20) {
                    to_w = normalize(raw_to_w);
                }

                // Calm world-anchored shore lap (shared bit-for-bit with `shore_lap` in
                // `src/smooth_terrain/water_world.rs`; no PDE wave energy involved).
                let lap_res = world_shore_lap(wpos, t);
                let rise = lap_res.x;
                let lobe = lap_res.y;
                let rm = 2.0 + 8.5 * lobe;
                let reach = 1.0 + (rm - 1.0) * rise;
                let edge_wob = (vnoise(wpos * 0.14) - 0.5) * 1.4;
                let d_eff = dist_up + edge_wob;
                let lace = beach_lace(world_lace_px(wpx - to_w * (t * 2.5)), tg);

                // A. Active swash water sheet gliding up over the sand (only while surging).
                if (rise > 0.28 && d_eff <= reach && dist_up <= 12.0) {
                    let edge_dist = reach - d_eff;
                    let t_in = clamp(edge_dist / max(reach, 1.0), 0.0, 1.0);
                    let advancing = rise > 0.52;
                    let foam_hi = srgb_rgb(242.0, 253.0, 251.0);
                    let foam_mid = srgb_rgb(196.0, 244.0, 242.0);
                    let sheet_tip = srgb_rgb(174.0, 236.0, 228.0);
                    let sheet_body = mix(srgb_rgb(108.0, 218.0, 208.0), ocean_palette(0), 0.48);

                    // Crisp delicate lacy leading lip (never a solid thick ribbon or hatch lines).
                    if (edge_dist < 1.5) {
                        let lip_thr = select(0.58, 0.42, advancing);
                        if (lace > lip_thr) {
                            return vec4<f32>(select(foam_mid, foam_hi, advancing && edge_dist < 1.0), 0.88);
                        }
                        return vec4<f32>(sheet_tip, 0.50);
                    }
                    // Trailing broken lace right behind the advancing lip.
                    if (edge_dist < 3.4 && lace > select(0.72, 0.60, advancing)) {
                        return vec4<f32>(foam_mid, select(0.42, 0.68, advancing));
                    }
                    // Clear translucent aqua water tongue deepening smoothly toward the waterline.
                    let s_col = mix(sheet_tip, sheet_body, smoothstep(0.08, 0.58, t_in));
                    let s_alpha = mix(0.42, 0.82, smoothstep(0.0, 0.65, t_in));
                    return vec4<f32>(s_col, s_alpha);
                }

                // B. Persistent glistening wet-sand residue left behind the retreating swash.
                if (wet_here <= 0.04) {
                    return vec4<f32>(0.0, 0.0, 0.0, 0.0);
                }
                let d_here = m_exact.b;
                var wet_mix = 0.14;
                if (wet_here > 0.72) {
                    wet_mix = 0.44;
                } else if (wet_here > 0.46) {
                    wet_mix = 0.33;
                } else if (wet_here > 0.22) {
                    wet_mix = 0.23;
                }
                let pn = clamp(px_i + vec2<i32>(0, -1), vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
                let ps = clamp(px_i + vec2<i32>(0,  1), vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
                let pw = clamp(px_i + vec2<i32>(-1, 0), vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
                let pe = clamp(px_i + vec2<i32>( 1, 0), vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
                let land_dry = (textureLoad(meta_tex, pn, 0).b >= d_here && textureLoad(flow_tex, pn, 0).a <= 0.04)
                    || (textureLoad(meta_tex, ps, 0).b >= d_here && textureLoad(flow_tex, ps, 0).a <= 0.04)
                    || (textureLoad(meta_tex, pw, 0).b >= d_here && textureLoad(flow_tex, pw, 0).a <= 0.04)
                    || (textureLoad(meta_tex, pe, 0).b >= d_here && textureLoad(flow_tex, pe, 0).a <= 0.04);
                let wet_tint = srgb_rgb(108.0, 84.0, 58.0);
                let rim_tint = srgb_rgb(142.0, 114.0, 80.0);
                // Delicate stranded foam specks at the retreating high-water mark.
                if (land_dry && wet_here > 0.22 && lace > 0.66) {
                    return vec4<f32>(srgb_rgb(228.0, 248.0, 246.0), 0.50);
                }
                if (land_dry) {
                    return vec4<f32>(rim_tint, 0.26);
                }
                // Subtle cool sky-sheen glints on freshly soaked wet sand.
                if (wet_here > 0.72) {
                    let sg = hash21(wpx + vec2<f32>(floor(t * 6.0) * 1.7, 3.3));
                    if (sg > 0.986) {
                        return vec4<f32>(srgb_rgb(224.0, 244.0, 244.0), 0.42);
                    }
                }
                return vec4<f32>(wet_tint, wet_mix);
            }
            // Open-world overlay: terrain tiles & sprites draw beneath; solid land stays
            // transparent so cliffs, grass, sand, props and the explorer show through.
            return vec4<f32>(0.0, 0.0, 0.0, 0.0);
        }
        var rgb = textureSampleLevel(scene_tex, scene_sampler, snapped_uv, 0.0).rgb;

        if (is_cenote) {
            let wf = cenote_waterfall_box(pos, px, t);
            if (wf.a > 0.5) {
                rgb = wf.rgb;
            }
        }

        if (m_exact.b > 0.88) {
            if (is_beach) {
                // Swash driven by the LIVE wave field: the run-up reads the PDE height + foam
                // just off the beach, so real waves chase up the sand, surge with the sets and
                // drain back; the persistent wetness field keeps the covered sand dark and
                // damp after the backwash, drying out slowly with stranded high-water lace.
                let tg = floor(t * 8.0) / 8.0;
                let shore_y = beach_shore_y_wgsl(pos.x);
                let dist_up = max(shore_y - pos.y, 0.0);
                let sp_uv = vec2<f32>(pos.x, shore_y + 3.0) / view_size;
                let probe = textureSampleLevel(sim_tex, sim_sampler, sp_uv, 0.0);
                let sp_h = (probe.r - 0.5) * 3.0;
                let sp_f = probe.a;
                let sp_dy = (probe.b - 0.5) / 0.45;
                let rise = clamp(0.20 + 2.0 * sp_h + 0.55 * sp_f, 0.0, 1.0);
                let lobe = clamp(
                    0.60 + 0.26 * sin(pos.x * 0.026 + 1.9) + 0.15 * sin(pos.x * 0.057 - 0.4)
                        + 0.24 * (vnoise(vec2<f32>(pos.x * 0.033, 6.3)) - 0.5),
                    0.28, 1.0);
                let in_cove = smoothstep(338.0, 354.0, pos.x)
                    * (1.0 - smoothstep(436.0, 452.0, pos.x));
                let calm = 1.0 - 0.58 * in_cove;
                let rm = 2.5 + 16.0 * lobe * calm;
                let reach = 2.0 + (rm - 2.0) * rise;
                // Shoreward water slope at the probe: > 0 while a crest is still pushing in,
                // < 0 once the backwash has taken over the waterline.
                let adv = rise > 0.45 && sp_dy > -0.018;
                let recede = sp_dy < -0.018 && rise > 0.12;
                let surge = smoothstep(0.35, 0.92, rise);
                let edge = reach - dist_up;
                let lace = beach_lace(px, tg);
                let foam_hi = srgb_rgb(248.0, 253.0, 251.0) * 1.5;
                let foam_mid = srgb_rgb(208.0, 244.0, 244.0) * 1.2;
                let wet_tint = srgb_rgb(112.0, 86.0, 60.0);
                let dry_tint = srgb_rgb(150.0, 118.0, 82.0);
                let sheet = dist_up <= reach;

                // 1. Persistent swash-soaked sand: the live wetness field (flow_tex alpha,
                //    advanced every sim tick) remembers how far the water reached, so sand
                //    stays dark and damp after the backwash drains and dries back out step
                //    by step (three crisp tones, no smooth alpha slide).
                let wet_here = textureLoad(flow_tex, px_i, 0).a;
                let above_i = vec2<i32>(px_i.x, max(px_i.y - 1, 0));
                let wet_above = textureLoad(flow_tex, above_i, 0).a;
                var wet_mix = 0.0;
                if (wet_here > 0.66) {
                    wet_mix = 0.56;
                } else if (wet_here > 0.33) {
                    wet_mix = 0.36;
                } else if (wet_here > 0.03) {
                    wet_mix = 0.18;
                }
                if (wet_mix > 0.0) {
                    rgb = mix(rgb, wet_tint, wet_mix);
                }
                // Pale dry-out rim along the outermost still-damp row.
                let wet_rim = wet_here > 0.03 && wet_above <= 0.03;
                if (wet_rim) {
                    rgb = mix(rgb, dry_tint, 0.20);
                }
                // 2. Swash sheet: the same toon palette as the surf — a pale thin film at the
                //    leading edge, the film body a step deeper, slightly deeper water behind
                //    it — and the thinnest front frays into lace holes where it runs out.
                let lipn = vnoise(vec2<f32>(pos.x * 0.17 + 3.0, 1.7 + floor(tg * 10.0) * 0.37));
                let lipw = 0.8 + 0.7 * lipn + 0.5 * surge;
                let film_hi = ocean_shoal_hi();
                let film_mid = ocean_lit(0);
                let film_lo = mix(ocean_palette(0), ocean_palette(1), 0.35);
                if (sheet) {
                    var film = mix(rgb, film_mid, 0.84);
                    if (edge > 4.4) {
                        film = mix(rgb, film_lo, 0.88);
                    } else if (edge < 1.8) {
                        film = mix(rgb, film_hi, 0.78);
                    }
                    // Frayed front: the thinnest 1-2 px breaks into lace holes over the sand.
                    if (!(edge <= 1.2 && lace < 0.40)) {
                        rgb = film;
                    }
                    // 2b. One broken foam thread races up the sheet behind a strong surge.
                    if (adv && surge > 0.2 && edge > lipw + 0.8) {
                        let rl = abs(edge - (lipw + 1.8 + 0.7 * sin(pos.x * 0.11 + tg * 2.0)));
                        if (rl < 0.55 && lace > 0.52) {
                            rgb = foam_mid;
                        }
                    }
                }
                // 3. Thin lacy foam lip (same language as the breaking crest foam): a ragged
                //    white leading line, one mint fringe pixel behind it, sparse foam flecks
                //    riding the sheet, and a dotted fringe when the backwash takes over.
                if (sheet) {
                    if (edge <= lipw && lace > 0.32) {
                        rgb = foam_hi;
                    } else if (edge <= lipw + 1.2 && lace > 0.48) {
                        rgb = foam_mid;
                    }
                    if (edge > lipw + 1.2 && edge < lipw + 6.0 && lace > 0.82) {
                        rgb = foam_mid;
                    }
                    if (recede && edge <= 1.8 && lace > 0.58) {
                        rgb = foam_mid;
                    }
                }
                // 4. Stranded high-water lace left behind as the backwash drains.
                if (wet_rim && dist_up > reach + 0.6 && rise < 0.42 && lace > 0.62) {
                    rgb = foam_mid;
                }
            } else {
                let sim_s = textureSampleLevel(sim_tex, sim_sampler, snapped_uv, 0.0);
                let h_here = (sim_s.r - 0.5) * 3.0;
                let lap = step(0.18, h_here);
                let lap_foam = select(color_foam, srgb_rgb(232.0, 228.0, 176.0), is_swamp);
                rgb = select(rgb, lap_foam, lap > 0.5);
            }
        }

        if (is_beach && m_exact.b <= 0.88) {
            // Animated whitewater splash tongues climbing UP the seaward face of surf boulders!
            let r_fx = eval_boulder_smash_on_rock(pos, t);
            if (r_fx.y > 0.02) {
                rgb = mix(rgb, srgb_rgb(28.0, 38.0, 48.0), r_fx.y * 0.36);
            }
            if (r_fx.x > 0.8) {
                rgb = srgb_rgb(248.0, 254.0, 255.0) * 1.5;
            } else if (r_fx.x > 0.3) {
                rgb = srgb_rgb(198.0, 240.0, 246.0);
            }
        }

        return vec4<f32>(rgb, 1.0);
    }

    let depth_raw = clamp(m_exact.g, 0.01, 1.0);
    // Open-world depth comes from the coarse macro hydrology grid (40 px cells). Smooth it
    // with a water-only 13-tap disc blur and compute the smooth offshore gradient vector
    // `offshore_dir` so ocean/beach waves light and break toward ANY shoreline angle.
    var depth = depth_raw;
    var offshore_dir = vec2<f32>(0.0, 1.0);
    if (is_world) {
        var d_sum = depth_raw * 2.0;
        var d_cnt = 2.0;
        var g_acc = vec2<f32>(0.0, 0.0);
        // Inner 4 cardinal taps (±6 px) + outer 8 ring taps (±12 px)
        for (var oy = -1; oy <= 1; oy = oy + 1) {
            for (var ox = -1; ox <= 1; ox = ox + 1) {
                if (ox == 0 && oy == 0) {
                    continue;
                }
                let off_o = vec2<i32>(ox * 12, oy * 12);
                let sp_o = clamp(px_i + off_o, vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
                let sm_o = textureLoad(meta_tex, sp_o, 0);
                if (sm_o.r <= 0.5) {
                    d_sum += sm_o.g;
                    d_cnt += 1.0;
                    g_acc += vec2<f32>(f32(ox), f32(oy)) * sm_o.g;
                }
            }
        }
        for (var k = 0; k < 4; k = k + 1) {
            var dir_k = vec2<i32>(6, 0);
            if (k == 1) { dir_k = vec2<i32>(-6, 0); }
            else if (k == 2) { dir_k = vec2<i32>(0, 6); }
            else if (k == 3) { dir_k = vec2<i32>(0, -6); }
            let sp_i = clamp(px_i + dir_k, vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
            let sm_i = textureLoad(meta_tex, sp_i, 0);
            if (sm_i.r <= 0.5) {
                d_sum += sm_i.g * 1.5;
                d_cnt += 1.5;
                g_acc += vec2<f32>(f32(dir_k.x), f32(dir_k.y)) * (sm_i.g / 6.0);
            }
        }
        let d_smooth = d_sum / max(d_cnt, 1.0);
        // Preserve the true shallow gradient right at the waterline (where water-only blur
        // only averages deeper offshore taps and would otherwise push band 0 / foam away).
        let d_blend = mix(depth_raw, d_smooth, smoothstep(0.03, 0.18, depth_raw));
        let d_wob = (vnoise(wpos * 0.018) - 0.5) * 0.036
            + (vnoise(wpos * 0.048 + vec2<f32>(3.1, 7.7)) - 0.5) * 0.018;
        depth = clamp(d_blend + d_wob, 0.01, 1.0);
        let gl = length(g_acc);
        if (gl > 0.02) {
            offshore_dir = g_acc / gl;
        }
    }
    // Open-world shoreline blend: water pixels carry their fade alpha in meta.a (1 = opaque
    // over the terrain's static water, 0..1 = the wavy expanded edge blending onto sand/bank).
    let world_alpha = select(1.0, m_exact.a, is_world);
    // Open-world estuary / river-mouth blend packed in `meta.b` (0..230 → 0..0.90) for
    // water pixels (fixed scenes keep 0 and never use the world overlay path).
    let world_estuary = select(0.0, clamp(m_exact.b * (255.0 / 230.0), 0.0, 1.0), is_world);
    // The Pond scene's baked static shadow flag is superseded by the real-time height-field
    // shadows drawn by `world_shader.wesl` while the world-FX overlay is active (`sky_rot.z`).
    // With FX toggled off, or in the original scenes, the baked shadows remain in charge.
    let world_fx_on = u.sky_rot.z > 0.5;
    let shadow_hit = select(step(0.28, m_exact.a), 0.0, world_fx_on);

    let sim_s = textureSampleLevel(sim_tex, sim_sampler, snapped_uv, 0.0);
    let phys_h = (sim_s.r - 0.5) * 3.0;
    let dh_dx = (sim_s.g - 0.5) / 0.45;
    let dh_dy = (sim_s.b - 0.5) / 0.45;
    let foam_val = sim_s.a;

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
        let style = world_style;
        let is_flow = style == 4;
        let is_sea = style == 0 || style == 1;
        let is_lake = style == 2 || style == 3;
        let is_cenote_s = style == 3;
        let is_swamp_s = style == 5;
        let view_size_w = vec2<f32>(f32(view_w), f32(view_h));

        // ---- River current / estuary flow vector from flow_tex ----
        let f_tex = textureLoad(flow_tex, px_i, 0);
        let fraw = vec2<f32>(f_tex.r * 2.0 - 1.0, f_tex.g * 2.0 - 1.0);
        let flen = length(fraw);
        let fspd = f_tex.b;
        let fdir = select(vec2<f32>(0.0, 1.0), fraw / max(flen, 0.0001), flen > 0.08);
        let flow_on = is_flow && flen > 0.08;

        // ---- Calm surface shimmer (sub-pixel, advected downstream in rivers) ----
        let surf_off = world_shimmer_offset(wpos, t, fdir, fspd, is_flow && flow_on);
        let shim_x = dh_dx + surf_off.x * 0.55;
        let shim_y = dh_dy + surf_off.y * 0.55;

        // ---- 1. Depth bands & style palette ----
        let band_wob = (vnoise(wpos * 0.022 + vec2<f32>(t * 0.03, -t * 0.024)) - 0.5) * 0.030
            + (vnoise(wpos * 0.065 + vec2<f32>(3.7, 1.9)) - 0.5) * 0.012;
        let d_band = clamp(depth + band_wob, 0.0, 1.0);
        var t0 = 0.14;
        var t1 = 0.32;
        var t2 = 0.54;
        var t3 = 0.76;
        if (is_lake) {
            t0 = 0.16; t1 = 0.35; t2 = 0.56; t3 = 0.77;
        } else if (is_flow) {
            t0 = 0.15; t1 = 0.34; t2 = 0.55; t3 = 0.76;
        } else if (is_swamp_s) {
            t0 = 0.07; t1 = 0.17; t2 = 0.29; t3 = 0.46;
        }
        var band = 0;
        if (d_band >= t0) { band = 1; }
        if (d_band >= t1) { band = 2; }
        if (d_band >= t2) { band = 3; }
        if (d_band >= t3) { band = 4; }
        var col = world_style_palette(style, band);
        col = world_depth_grade(col, depth);

        // Painterly crisp band contours: subtle 1px lighter rim on the deep side of each step.
        let edge_d = min(min(abs(d_band - t0), abs(d_band - t1)), min(abs(d_band - t2), abs(d_band - t3)));
        let band_edge = (1.0 - smoothstep(0.0, 0.010, edge_d)) * step(t0 * 0.7, d_band);
        let edge_col = mix(col, srgb_rgb(190.0, 244.0, 236.0), 0.14);
        col = mix(col, edge_col, band_edge * select(0.16, 0.26, is_sea || is_lake));

        // ---- 2. Calm sky sheen ----
        col = sky_reflect(col, pos, depth, shim_x * 0.6, shim_y * 0.6, t, y_scale, view_size_w);

        // ---- 3. Beer-Lambert per-channel absorption + pre-absorption inland caustics ----
        let bed_flow = select(vec2<f32>(1.0, 0.0), fdir, flow_on);
        var bed_tint = vec3<f32>(0.42, 0.84, 0.92);
        if (is_lake) { bed_tint = vec3<f32>(0.46, 0.86, 0.94); }
        else if (is_cenote_s) { bed_tint = vec3<f32>(0.40, 0.84, 0.94); }
        else if (is_flow) { bed_tint = vec3<f32>(0.44, 0.86, 0.90); }
        else if (is_swamp_s) { bed_tint = vec3<f32>(0.68, 0.82, 0.66); }
        let bed = sample_water_bed(
            px_i, shim_x, shim_y, depth, shadow_hit, t, view_size_w, bed_flow, bed_tint,
        );
        var bed_lit = bed.rgb;
        if (!is_sea && caustics_strength > 0.01 && shadow_hit < 0.5) {
            let c_p = select(wpos, wpos - fdir * (t * (12.0 + 16.0 * fspd)), flow_on);
            var c_seed = 1.3;
            if (is_cenote_s) { c_seed = 5.3; }
            else if (is_flow) { c_seed = 2.7; }
            else if (is_swamp_s) { c_seed = 7.1; }
            let cw = world_caustic_web(c_p, t, c_seed, y_scale);
            var c_dmax = 0.36;
            var c_gain = 0.28;
            if (is_cenote_s) { c_dmax = 0.44; c_gain = 0.38; }
            else if (is_flow) { c_dmax = 0.32; c_gain = 0.22; }
            else if (is_swamp_s) { c_dmax = 0.18; c_gain = 0.12; }
            let c_fade = (1.0 - smoothstep(c_dmax * 0.58, c_dmax, depth)) * smoothstep(0.03, 0.08, depth);
            // Keep only crisp intersecting lines; apply pre-absorption so deep water never glows cyan.
            let c_sharp = smoothstep(0.56, 0.86, cw);
            let c_amt = c_sharp * c_fade * c_gain * clamp(caustics_strength, 0.0, 1.0);
            if (c_amt > 0.01) {
                let c_hi = select(
                    srgb_rgb(206.0, 248.0, 238.0),
                    srgb_rgb(152.0, 196.0, 148.0),
                    is_swamp_s,
                );
                bed_lit = mix(bed_lit, bed_lit * 0.65 + c_hi * 0.65, clamp(c_amt, 0.0, 0.52));
            }
        }
        // Per-channel extinction (red dies first, blue survives deepest) -> glassy jewel-toned shallows.
        let L_opt = pow(clamp(depth, 0.0, 1.0), 1.1) * select(1.45, 2.15, is_swamp_s);
        let sigma_clear = vec3<f32>(2.20, 0.65, 0.28);
        let sigma_est = vec3<f32>(0.95, 0.78, 0.55);
        let sigma_w = mix(sigma_clear, sigma_est, clamp(world_estuary + select(0.0, 0.65, is_swamp_s), 0.0, 1.0));
        let T_abs = exp(-sigma_w * L_opt);
        let absorbed = bed_lit * T_abs + col * (1.0 - T_abs);
        if (is_swamp_s) {
            let sw_fade = 1.0 - smoothstep(0.08, 0.24, depth);
            col = mix(col, absorbed, bed.a * clamp(sw_fade * 0.85, 0.0, 0.78));
        } else {
            col = mix(col, absorbed, bed.a * 0.88);
        }

        // ---- 5. Calm surface life ----
        let shim_p = select(
            wpos + vec2<f32>(t * 3.0, t * 1.2),
            wpos - fdir * (t * (12.0 + 12.0 * fspd)),
            flow_on,
        );
        let sh1 = vnoise(shim_p * 0.075 + vec2<f32>(1.7, 4.3));
        let sh2 = vnoise(shim_p * 0.165 + vec2<f32>(8.1, 2.9));
        let shimmer = (sh1 - 0.5) * 0.70 + (sh2 - 0.5) * 0.40;
        col = col * (1.0 + shimmer * select(0.065, 0.038, is_swamp_s));

        // Sparse crisp calm ripple tips (short row-locked dashes).
        if (depth > 0.07 && !is_swamp_s) {
            let dash = world_ripple_dash(wpos, t, fdir, fspd, flow_on, 1.9);
            if (dash > 0.5) {
                let ripple_c = mix(
                    world_style_palette(style, band),
                    srgb_rgb(214.0, 252.0, 244.0),
                    select(0.38, 0.55, band <= 1),
                );
                col = mix(col, ripple_c, select(0.28, 0.24, is_flow));
            }
        }

        // River directional flowstreams + soft foam heads (world-advected along fdir).
        if (flow_on) {
            let fs_a = world_flowstream_dir(wpos, fdir, t, fspd, 3.7);
            let fs_b = world_flowstream_dir(wpos, fdir, t * 0.85 + 1.7, fspd, 9.1);
            let fg = smoothstep(0.10, 0.32, fspd);
            let s_base = world_style_palette(style, max(band - 1, 0));
            if (fs_a.x > 0.05) {
                let s_col = mix(s_base, srgb_rgb(198.0, 246.0, 236.0), 0.45);
                col = mix(col, s_col, clamp(fs_a.x * 0.52 * fg, 0.0, 0.58));
            }
            if (fs_b.x > 0.05) {
                let s_col2 = mix(s_base, srgb_rgb(176.0, 236.0, 224.0), 0.35);
                col = mix(col, s_col2, clamp(fs_b.x * 0.34 * fg, 0.0, 0.40));
            }
            if (fs_a.y > 0.20 && fspd > 0.42) {
                col = mix(col, srgb_rgb(204.0, 246.0, 238.0), clamp(fs_a.y * 0.42 * fg, 0.0, 0.50));
            }
        }

        // Sunlit glints: sparse warm dashes drifting with the current + rare 1px twinkles.
        let tw = floor(t * 12.0) / 12.0;
        let tq7 = floor(t * 7.0);
        if (!is_swamp_s && band >= 2) {
            let lf_q = select(wpos, wpos - fdir * (t * 10.0), flow_on);
            let lf = (lf_q.y + 1.8 * sin(lf_q.x * 0.021 + 1.0) + tw * 1.4) / 34.0;
            let lane = floor(lf);
            let lpos = (lf - lane) * 34.0;
            if (abs(lpos - 3.0) < 0.55) {
                let alloc = hash21(vec2<f32>(lane, 93.0));
                let sf = (lf_q.x + alloc * 40.0 + tw * 3.5) / 8.0;
                let seg = floor(sf);
                let sfr = sf - seg;
                let shh = hash21(vec2<f32>(seg, lane) + vec2<f32>(94.0, 0.0));
                if (shh > 0.66 && fract(t / 0.90 + shh * 7.0) < 0.36 && sfr > 0.25 && sfr < 0.75) {
                    col = mix(col, srgb_rgb(255.0, 246.0, 206.0), 0.85);
                }
            }
            let twk = hash21(wpx + vec2<f32>(95.0, 31.0));
            let bl = hash21(wpx + vec2<f32>(95.0, 31.0) + vec2<f32>(tq7 * 13.0, tq7 * 17.0));
            if (twk > 0.9972 && bl > 0.58) {
                col = srgb_rgb(232.0, 250.0, 244.0);
            }
        }

        // Swamp duckweed / algae mats baked into flow_tex (R=density, G=highlight, B=algae).
        if (is_swamp_s) {
            let duck_sun = srgb_rgb(206.0, 224.0, 128.0);
            let duck_hi = srgb_rgb(170.0, 198.0, 102.0);
            let duck_mid = srgb_rgb(128.0, 162.0, 82.0);
            let duck_shad = srgb_rgb(82.0, 114.0, 64.0);
            let duck_deep = srgb_rgb(56.0, 84.0, 56.0);
            let algae_col = srgb_rgb(98.0, 128.0, 78.0);
            let veg_off = vec2<i32>(i32(round(shim_x * 0.6)), i32(round(shim_y * 0.6)));
            let v_px = clamp(px_i + veg_off, vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
            let veg = textureLoad(flow_tex, v_px, 0);
            // Wading / swimming parts the duckweed mat around the explorer's feet so the
            // scum ring reads over open blackwater instead of drawing on top of the mat.
            let char_in_w = u.char_info.z > 0.5 && u.char_anim.z < 1.5;
            let char_w = vec2<f32>(u.char_info.x, u.char_info.y + u.char_anim.z * 0.35)
                + u.world_origin.xy;
            let cdk = clamp(u.char_anim.w / 0.36, 0.0, 1.0);
            let part_rx = select(mix(7.2, 8.8, cdk), 10.4, u.char_anim.w > 0.36);
            let part_ry = part_rx * 0.42;
            let pdx = (wpx.x + 0.5 - char_w.x) / part_rx;
            let pdy = (wpx.y + 0.5 - char_w.y) / part_ry;
            let scum_parted = char_in_w && (pdx * pdx + pdy * pdy) < 1.0;
            if (!scum_parted && veg.b > 0.24) {
                col = mix(col, algae_col, select(0.20, 0.40, veg.b > 0.55));
            }
            if (!scum_parted && veg.r > 0.22) {
                let v_world = vec2<f32>(v_px) + u.world_origin.xy;
                let spk = hash21(v_world);
                let cell2 = hash21(floor(v_world * 0.5) + vec2<f32>(3.1, 7.7));
                if (veg.r > 0.30) {
                    var dcol = duck_shad;
                    if (veg.r > 0.78) { dcol = duck_hi; }
                    else if (veg.r > 0.52) { dcol = duck_mid; }
                    else if (veg.r > 0.40) { dcol = duck_shad; }
                    else { dcol = duck_deep; }
                    if (veg.g > 0.66 && cell2 > 0.30) { dcol = duck_hi; }
                    if (veg.g > 0.84 && cell2 > 0.42) { dcol = duck_sun; }
                    if (!(cell2 < 0.10 && veg.r < 0.70)) {
                        if (cell2 > 0.96) { dcol = duck_sun; }
                        else if (cell2 > 0.90 && veg.r > 0.45) { dcol = duck_hi; }
                        col = dcol;
                    }
                } else if (spk > 0.35) {
                    col = select(duck_shad, duck_mid, spk > 0.62);
                }
            }
        }

        // Shared world-anchored lacy foam pattern (8 FPS; shoreline rim + splash breakup).
        let tg = floor(t * 8.0) / 8.0;
        let lace = beach_lace(world_lace_px(wpx), tg);

        // Local splash froth + subtle local ripple highlight from the PDE (walk-in, hop and
        // cliff-drop landings only — no ocean swell is ever injected). Entry bursts seed
        // foam around 0.2–0.34 and height ~1.3, so these thresholds catch them crisply.
        if (foam_val > 0.08) {
            let splash_c = select(
                srgb_rgb(206.0, 242.0, 240.0),
                srgb_rgb(246.0, 254.0, 253.0),
                foam_val > 0.48,
            );
            let splash_amt = smoothstep(0.08, 0.42, foam_val)
                * select(0.58, 1.0, lace > 0.30);
            col = mix(col, splash_c, splash_amt * 0.86);
        }
        if (!is_swamp_s) {
            let local_rip = smoothstep(0.10, 0.36, abs(phys_h));
            if (local_rip > 0.01) {
                col = mix(col, srgb_rgb(188.0, 246.0, 240.0), local_rip * 0.26);
            }
        }

        // ---- 6b. Rippled shoreline bank/cliff + planar rock/tree/player reflections ----
        // Stepped integer virtual-pixel X-only row shear (coherent per row, zero sandy static).
        let t_refl = floor(t * 8.0) / 8.0;
        let refl_freq = select(0.42, 0.52, is_flow);
        let refl_speed = select(2.2, 3.2, is_flow);
        let refl_amp = select(1.0, 1.4, is_flow);
        let shear_raw = sin(px.y * refl_freq + t_refl * refl_speed + wpos.x * 0.025) * refl_amp
            + dh_dx * 2.0;
        let refl_wx = clamp(round(shear_raw), -2.0, 2.0);
        let refl_wy = 0.0;
        let bank_tint = select(
            mix(world_style_palette(style, 2), vec3<f32>(1.0), 0.36),
            mix(world_style_palette(style, 1), vec3<f32>(0.84, 0.94, 0.78), 0.34),
            is_swamp_s,
        );
        // Subtle cool water tint for mirrored sprite/rock silhouettes (darken & tint ~25% toward water).
        let sil_tint = select(
            vec3<f32>(0.70, 0.84, 0.96),
            vec3<f32>(0.80, 0.88, 0.74),
            is_swamp_s,
        );
        // Art-directed Fresnel (row-varying grazing angle gives far mirror / near clarity).
        let refl_elev = mix(0.66, 1.25, clamp(in.uv.y, 0.0, 1.0));
        let refl_ndv = clamp(sin(refl_elev), 0.0, 1.0);
        let refl_fresnel = clamp(0.24 + 1.8 * pow(1.0 - refl_ndv, 2.0), 0.24, 0.78);
        let refl_slice = 0.86 + 0.14 * sin(px.y * 1.35 + t_refl * 3.0);

        // Shoreline bank/cliff silhouette mirror: scan north for the nearest solid land row.
        var shore_d = 0;
        for (var sd = 1; sd <= 28; sd = sd + 1) {
            let ny = px_i.y - sd;
            if (ny < 0) {
                break;
            }
            if (textureLoad(meta_tex, vec2<i32>(px_i.x, ny), 0).r > 0.5) {
                shore_d = sd;
                break;
            }
        }
        if (shore_d > 0) {
            // Attenuate shear near waterline so bank reflections stay anchored to the shore!
            let shore_shear = round(refl_wx * clamp(f32(shore_d) / 6.0, 0.0, 1.0));
            let mir_y = px_i.y - shore_d * 2;
            let mir_x = px_i.x + i32(shore_shear);
            if (mir_x >= 0 && mir_x < view_w && mir_y >= 0 && mir_y < view_h) {
                let mir_m = textureLoad(meta_tex, vec2<i32>(mir_x, mir_y), 0);
                if (mir_m.r > 0.5) {
                    let s_rgb = textureLoad(scene_tex, vec2<i32>(mir_x, mir_y), 0).rgb * bank_tint;
                    let s_fade = (1.0 - f32(shore_d) / 29.0) * 0.44 * refl_slice * (0.65 + 0.35 * refl_fresnel);
                    col = mix(col, s_rgb, clamp(s_fade, 0.0, 0.48));
                }
            }
        }

        // Real planar silhouette reflections of water rocks, shore stones, boulders, trees,
        // reeds, bushes, flowers, glowcaps, and the explorer (sampled from `cloud_tex`).
        let refl_uv = clamp(
            in.uv + vec2<f32>(refl_wx / view_size_w.x, refl_wy / view_size_w.y),
            vec2<f32>(0.0),
            vec2<f32>(1.0),
        );
        let r_samp = textureSampleLevel(cloud_tex, cloud_sampler, refl_uv, 0.0);
        if (r_samp.a > 0.02) {
            let sil_col = mix(r_samp.rgb * sil_tint * 0.78, world_style_palette(style, max(band, 1)), 0.22);
            let sil_alpha = clamp(r_samp.a * select(0.68, 0.52, is_flow) * refl_slice * (0.72 + 0.28 * refl_fresnel), 0.0, 0.72);
            col = mix(col, sil_col, sil_alpha);
        }

        // ---- 6. Crisp 6-fps SDF-style shoreline foam rim + 1px dark waterline contact ----
        let t_foam = floor(t * 6.0) / 6.0;
        let shore_breath = 0.5 + 0.5 * sin(t_foam * 1.25 + 4.8 * vnoise(wpos * 0.032));
        let shore_reach = (0.013 + 0.009 * shore_breath) * (1.0 - 0.22 * world_estuary)
            * select(1.0, 0.72, is_swamp_s);
        let in_shore_rim = depth_raw < shore_reach
            && lace > mix(0.38, 0.62, clamp(depth_raw / shore_reach, 0.0, 1.0));
        let in_shore_outer = depth_raw >= shore_reach && depth_raw < shore_reach * 1.38
            && shore_breath > 0.58 && lace > 0.72;
        var foam_mid = mix(srgb_rgb(169.0, 198.0, 216.0), srgb_rgb(206.0, 236.0, 228.0), 1.0 - u.sky_mood.z);
        var foam_hi = mix(srgb_rgb(217.0, 237.0, 248.0), srgb_rgb(244.0, 253.0, 246.0), 1.0 - u.sky_mood.z);
        if (is_swamp_s) {
            foam_mid = srgb_rgb(150.0, 174.0, 122.0);
            foam_hi = srgb_rgb(196.0, 208.0, 148.0);
        }
        // Subtle 1px dark shoreline contact line grounds the water against the bank.
        if (depth_raw < 0.006 && !in_shore_rim) {
            let contact_c = mix(srgb_rgb(40.0, 28.0, 13.0), world_style_palette(style, 3), 0.45);
            col = mix(col, contact_c, 0.48);
        }
        if (is_swamp_s) {
            foam_mid = srgb_rgb(150.0, 174.0, 122.0);
            foam_hi = srgb_rgb(196.0, 208.0, 148.0);
        }
        if (in_shore_outer) {
            col = foam_mid;
        }
        if (in_shore_rim) {
            col = select(foam_mid, foam_hi, depth_raw < shore_reach * 0.52 || shore_breath > 0.62);
        }

        // ---- 7. Estuary / river-mouth plume: soft palette blend ONLY ----
        // No foam "front" contour, no flow-foam dashes and no plume lining in the open
        // ocean: the fresh/salt meeting reads purely through colour and the river's own
        // channel current, so no broken ring ever appears where rivers merge into the sea.
        if (world_estuary > 0.02) {
            let est_mid = mix(river_palette(band), ocean_palette(band), 0.45);
            col = mix(col, est_mid, clamp(world_estuary * 0.62, 0.0, 0.70));
        }

        // ---- 8. Wading ring, moving wake & step ripples (real player mirror is in 6b) ----
        let scan_shift = round(sin(px.y * 0.42 + t * 4.4 - wpos.x * 0.04) * 1.5);
        let feet_x = round(u.char_info.x);
        let feet_y = round(u.char_info.y + u.char_anim.z * 0.35);
        let char_depth = u.char_anim.w;
        let char_swim = char_depth > 0.36;
        let char_in_water = u.char_info.z > 0.5 && u.char_anim.z < 1.5;
        let char_moving = u.char_anim.x > 0.5;
        if (char_in_water) {
            let cdk = clamp(char_depth / 0.36, 0.0, 1.0);
            let ring_rx = select(mix(5.5, 7.2, cdk), 8.2, char_swim);
            let ring_ry = select(mix(2.6, 3.4, cdk), 4.1, char_swim);
            let ring_cy = feet_y + select(-1.0, -3.0, char_swim);

            // Moving wading wake: two staggered expanding step ripples trail behind the
            // facing direction (Dir8 index in char_info.w: 0=Down, 1=DownLeft, ..., 7=DownRight)
            // and fade out — drawn in the shader, world-space, with zero PDE wake following
            // the player. Idle water keeps only the calm breathing ring below.
            if (char_moving && abs(px.x - feet_x) < 24.0 && abs(px.y - feet_y) < 14.0) {
                let f_idx = f32(i32(round(u.char_info.w)) & 7);
                let f_ang = 1.5707963 + f_idx * 0.78539816;
                let move_dir = vec2<f32>(cos(f_ang), sin(f_ang));
                let stride = u.char_anim.y;
                var wake_a = 0.0;
                var wake_c = foam_mid;
                for (var ri = 0; ri < 2; ri = ri + 1) {
                    let ph = fract(stride / 6.2831853 + f32(ri) * 0.5);
                    let rr = (2.4 + 8.2 * ph) * select(1.0, 1.16, char_swim);
                    let rry = rr * 0.42;
                    let trail = ph * select(5.5, 7.5, char_swim);
                    var cx = feet_x - move_dir.x * trail;
                    var cy = feet_y - move_dir.y * trail * 0.45;
                    // River current carries the wake a little downstream.
                    if (flow_on) {
                        cx = cx + fdir.x * ph * 3.5;
                        cy = cy + fdir.y * ph * 1.8;
                    }
                    let dx_w = (px.x - cx) / rr;
                    let dy_w = (px.y - cy) / rry;
                    let d_w = sqrt(dx_w * dx_w + dy_w * dy_w);
                    if (abs(d_w - 1.0) < 0.15) {
                        let arc = atan2(dy_w, dx_w);
                        let arc_gap = hash21(vec2<f32>(
                            floor(arc * 2.6 + f32(ri) * 4.1),
                            floor(t * 6.0) + f32(ri) * 1.7,
                        ));
                        if (arc_gap > 0.26) {
                            let cand = (1.0 - ph) * select(0.48, 0.38, ri == 1);
                            if (cand > wake_a) {
                                wake_a = cand;
                                wake_c = select(foam_mid, foam_hi, ph < 0.36);
                            }
                        }
                    }
                }
                if (wake_a > 0.01) {
                    col = mix(col, wake_c, clamp(wake_a, 0.0, 0.64));
                }
            }

            let dx_r = (px.x - feet_x) / ring_rx;
            let dy_r = (px.y - ring_cy) / ring_ry;
            let dist_r = sqrt(dx_r * dx_r + dy_r * dy_r);
            let pulse_r = 1.0 + 0.07 * sin(t * 4.4 + atan2(dy_r, dx_r) * 2.0);
            let ring_band = step(abs(dist_r - pulse_r), 0.14);
            let ring_gap = step(0.28, hash21(vec2<f32>(floor(px.x), floor(px.y) + floor(t * 6.0))));
            if (ring_band > 0.5 && ring_gap > 0.5) {
                col = select(foam_mid, foam_hi, dy_r > 0.18 || char_swim);
            }
        }

        return vec4<f32>(col, world_alpha);
    }

    if (is_river) {
        let f_tex = textureLoad(flow_tex, px_i, 0);
        let fvec = vec2<f32>(f_tex.r * 2.0 - 1.0, f_tex.g * 2.0 - 1.0);
        let fspd = f_tex.b;
        // Fixed River scene: flow_tex.a carries obstacle foam. Open world: flow_tex.a is
        // the per-pixel water style, so there is no baked obstacle-foam map (live PDE foam
        // and boulder wakes drive the whitewater instead).
        let obs_foam = select(f_tex.a, 0.0, is_world);
        let fmag = max(length(fvec), 0.001);
        let fdir = select(vec2<f32>(1.0, 0.0), fvec / fmag, length(fvec) > 0.02);
        let fperp = vec2<f32>(-fdir.y, fdir.x);

        // Tear-free curvilinear river coordinates matching `src/water.rs`.
        // Fixed scenes follow the authored S-curve; the open world's rivers meander
        // arbitrarily, so the real per-pixel flow field defines the along-flow (`u_flow`)
        // and cross-flow (`v_flow`) coordinates and every animated layer flows downstream.
        var r_tan = fdir;
        var v_signed_px = 0.0;
        var u_chan = 0.0;
        var u_flow = 0.0;
        var v_flow = 0.0;
        if (is_world) {
            // Keep world coordinates bounded locally (never `dot(large_wpos, fdir)` which tears
            // around river bends into giant stretched moire stripes!).
            let w_loc = fract(wpos / 256.0) * 256.0;
            u_flow = wpos.x;
            v_flow = wpos.y;
            u_chan = dot(w_loc, fdir);
            v_signed_px = dot(w_loc, fperp);
            r_tan = fdir;
        } else {
            let r_cy = river_center_y_wgsl(pos.x, view_size.x);
            let r_slope = river_channel_slope_wgsl(pos.x, view_size.x);
            let r_tlen = sqrt(1.0 + r_slope * r_slope);
            r_tan = vec2<f32>(1.0 / r_tlen, r_slope / r_tlen);
            v_signed_px = (pos.y - r_cy) / r_tlen;
            u_chan = pos.x;
            let defl = fvec - r_tan * fspd;
            u_flow = u_chan - defl.x * 4.0;
            v_flow = v_signed_px - defl.y * 5.0;
        }

        let foam_hi = srgb_rgb(240.0, 253.0, 251.0) * select(1.45, 1.0, is_world);
        let foam_fringe = srgb_rgb(198.0, 246.0, 242.0);
        let crest_hi = color_crest_hi;

        // 1. Clean emerald-teal depth bands with slow downstream swell wobble (no Bayer checker).
        let r_wob_p = select(vec2<f32>(u_flow - t * 12.0, v_flow), wpos - fdir * (t * 10.0), is_world);
        let r_swell = (vnoise(r_wob_p * 0.034) - 0.5) * 0.048
            + (vnoise(r_wob_p * 0.068 + vec2<f32>(4.3, 1.7)) - 0.5) * 0.020;
        let rd_band = clamp(depth - r_swell, 0.0, 1.0);
        var r_band = 0;
        r_band += i32(step(0.15, rd_band));
        r_band += i32(step(0.34, rd_band));
        r_band += i32(step(0.55, rd_band));
        r_band += i32(step(0.76, rd_band));
        r_band = min(r_band, 4);
        var r_col = river_palette(r_band);
        if (shadow_hit > 0.5) {
            r_col = river_palette(min(r_band + 1, 4));
        }
        // Subtle sunlit sky reflection across calm stretches; rapids foam below keeps full contrast.
        r_col = sky_reflect(
            r_col,
            pos,
            depth,
            dh_dx,
            dh_dy,
            t,
            y_scale,
            vec2<f32>(f32(view_w), f32(view_h)),
        );
        if (is_world) {
            r_col = world_depth_grade(r_col, depth);
        }

        // 2. Clear refracted riverbed in the shallow shelves (golden sand, pebbles, mossy stones).
        //    Pass channel tangent `r_tan` (not volatile `fdir`) so bed refraction never jitters
        //    around boulders. Cap world bed visibility so rivers stay vibrant emerald-turquoise.
        let bed = sample_water_bed(
            px_i,
            dh_dx,
            dh_dy,
            depth,
            shadow_hit,
            t,
            vec2<f32>(f32(view_w), f32(view_h)),
            r_tan,
            vec3<f32>(0.48, 0.88, 0.90),
        );
        let bed_amt = bed.a;
        r_col = mix(r_col, bed.rgb, bed_amt);

        // 2b. Procedural downstream-bent emerald river-crowfoot / eelgrass ribbons waving
        //     smoothly in calm-to-mid gravel shelves (tear-free `r_tan`, seeded by flow_params.w).
        if (depth > 0.08 && depth < 0.48) {
            let rw_px = px + vec2<f32>(round(dh_dx * 1.1), round(dh_dy * 1.1));
            let rw = procedural_river_ribbons(
                rw_px, r_tan, t, 34.0, 22.0, 0.34, 3, 19.0,
                0.09, 0.44, 0.14, 0.66, 17.3 + u.flow_params.w * 0.17, view_w, view_h,
            );
            if (rw.x > 0.5) {
                let rw_col = select(
                    select(srgb_rgb(26.0, 96.0, 84.0), srgb_rgb(54.0, 148.0, 110.0), rw.y > 0.34),
                    srgb_rgb(106.0, 196.0, 136.0),
                    rw.y > 0.72,
                );
                let rw_alpha = (1.0 - smoothstep(0.32, 0.48, depth)) * 0.80;
                r_col = mix(r_col, rw_col, rw_alpha);
            }
        }

        // 3. Flat toon wave steps from the live PDE (splashes, boulder ripples, player wakes).
        //    Open-world rivers flow (streaks, ribbons, advected caustics) but do not carry
        //    ocean-style wave crests; only the fixed River scene keeps its toon wave steps.
        let wh = phys_h;
        let flow_rise = -(dh_dx * fdir.x + dh_dy * fdir.y);
        if (!is_world && flow_rise < -0.06 && wh < 0.04) {
            r_col = wave_step_color(
                r_col,
                river_palette(min(r_band + 1, 4)),
                bed_amt,
                vec3<f32>(0.72, 0.82, 0.88),
                0.85,
            );
        }
        if (!is_world && wh < -0.14) {
            r_col = wave_step_color(
                r_col,
                river_palette(min(r_band + 1, 4)),
                bed_amt,
                vec3<f32>(0.64, 0.76, 0.84),
                0.85,
            );
        }
        if (!is_world && flow_rise > 0.06 && wh > 0.015) {
            r_col = wave_step_color(
                r_col,
                river_palette(max(r_band - 1, 0)),
                bed_amt,
                vec3<f32>(1.16, 1.12, 1.02),
                0.82,
            );
        }
        if (!is_world && flow_rise > 0.14 && wh > 0.07) {
            let rim_c = select(
                crest_hi,
                river_palette(max(r_band - 1, 0)) * 0.5 + crest_hi * 0.5,
                r_band <= 1,
            );
            r_col = wave_step_color(r_col, rim_c, bed_amt, vec3<f32>(1.26, 1.20, 1.08), 0.90);
        }
        if (!is_world && wh > 0.32) {
            let high_c = select(
                crest_hi,
                river_palette(max(r_band - 1, 0)) * 0.6 + crest_hi * 0.4,
                r_band <= 1,
            );
            r_col = wave_step_color(r_col, high_c, bed_amt, vec3<f32>(1.22, 1.16, 1.06), 0.86);
        }

        // 4. Glassy shallow Voronoi caustics drifting smoothly downstream over sunlit sand shelves.
        if (caustics_strength > 0.01 && depth < 0.40 && shadow_hit < 0.5) {
            let c_water = select(
                river_palette(0) * 0.45 + crest_hi * 0.55,
                river_palette(max(r_band - 1, 0)),
                r_band > 0,
            );
            let c_bed = bed.rgb * 0.58 + crest_hi * 0.50;
            let c_col = mix(c_water, c_bed, clamp(bed_amt * 1.4, 0.0, 1.0));
            if (is_world) {
                let wc = world_flow_caustic(wpos, fdir, t, 2.7, y_scale);
                let c_fade = (1.0 - smoothstep(0.18, 0.38, depth)) * smoothstep(0.02, 0.06, depth);
                let c_amt = c_fade * clamp(caustics_strength, 0.0, 1.0);
                if (wc.y > 0.10 && c_amt > 0.01) {
                    let lift_c = select(river_palette(max(r_band - 1, 0)), river_palette(0), r_band <= 0);
                    r_col = mix(r_col, lift_c, clamp(wc.y * 0.62 * c_amt, 0.0, 0.62));
                }
                if (wc.x > 0.18 && c_amt > 0.01) {
                    let hi_c = mix(river_palette(0), crest_hi, 0.55);
                    r_col = mix(r_col, hi_c, clamp(wc.x * 0.52 * c_amt, 0.0, 0.52));
                }
            } else if (depth < 0.32) {
                let cp = vec2<f32>((u_flow - t * 15.0) * 0.056, v_flow * 0.088);
                let ce = voronoi_caustic(cp, t * 1.45);
                let cpatch = vnoise(vec2<f32>((u_flow - t * 10.0) * 0.028, v_flow * 0.038 + 2.1));
                let c_fade = 1.0 - smoothstep(0.14, 0.32, depth);
                if (ce < 0.095 && cpatch > 0.36 && c_fade > 0.08) {
                    r_col = mix(r_col, c_col, 0.56 * c_fade * clamp(caustics_strength, 0.0, 1.0));
                }
            }
        }

        // 5. Clean scanline reflections of the north cut cliff, boulders, trees & shoreline.
        let scan_shift = round(sin(px.y * 0.45 + t * 4.8 - u_chan * 0.06) * 1.5);
        let shore_refl = reflect_shoreline_art(
            px_i,
            vec2<f32>(f32(view_w), f32(view_h)),
            t,
            dh_dx,
            scan_shift,
            vec3<f32>(0.86, 0.95, 0.88),
        );
        r_col = mix(r_col, shore_refl.rgb, shore_refl.a);

        let feet_x = round(u.char_info.x);
        let feet_y = round(u.char_info.y + u.char_anim.z * 0.35);
        let char_depth = u.char_anim.w;
        let char_swim = char_depth > 0.36;
        let char_in_water = u.char_info.z > 0.5 && u.char_anim.z < 1.5;
        let char_ry = px.y - feet_y;
        let refl_max_y = select(16.0, 9.0, char_swim);
        if (char_ry >= 1.0 && char_ry <= refl_max_y + 2.0) {
            let rx_c = (px.x - feet_x) - scan_shift;
            let half_w = select(
                mix(5.5, 3.0, char_ry / 18.0),
                mix(6.5, 4.0, char_ry / 11.0),
                char_swim,
            );
            let in_char_refl = step(abs(rx_c), half_w) * step(1.0, char_ry) * step(char_ry, refl_max_y);
            let scan_band = step(0.0, sin(char_ry * 1.4 + t * 5.8));
            if (in_char_refl > 0.5 && scan_band > 0.5) {
                let cloak_c = srgb_rgb(52.0, 128.0, 96.0);
                let hood_c = select(srgb_rgb(156.0, 134.0, 102.0), srgb_rgb(64.0, 138.0, 128.0), char_swim);
                let c_refl = select(cloak_c, hood_c, char_ry > select(8.0, 4.5, char_swim));
                r_col = mix(r_col, c_refl, select(0.34, 0.20, char_swim));
            }
        }
        // Crisp 1px broken waterline ring anchoring the wading/swimming character
        if (char_in_water) {
            let ring_rx = select(mix(5.5, 7.2, clamp(char_depth / 0.36, 0.0, 1.0)), 8.2, char_swim);
            let ring_ry = select(mix(2.6, 3.4, clamp(char_depth / 0.36, 0.0, 1.0)), 4.1, char_swim);
            let ring_cy = feet_y + select(-1.0, -3.0, char_swim);
            let dx_r = (px.x - feet_x) / ring_rx;
            let dy_r = (px.y - ring_cy) / ring_ry;
            let dist_r = sqrt(dx_r * dx_r + dy_r * dy_r);
            let pulse_r = 1.0 + 0.07 * sin(t * 4.4 + atan2(dy_r, dx_r) * 2.0);
            let ring_band = step(abs(dist_r - pulse_r), 0.14);
            let ring_gap = step(0.28, hash21(vec2<f32>(floor(px.x), floor(px.y) + floor(t * 6.0))));
            if (ring_band > 0.5 && ring_gap > 0.5) {
                r_col = select(color_crest_hi, color_foam, dy_r > 0.18 || char_swim);
            }
        }

        // 6. Clean, graceful curvilinear current ribbons (no dense straight bars or tearing).
        if (!is_world) {
            let speed_boost = clamp((fspd - 0.16) / 0.68, 0.0, 1.0);
            let rib_slow = river_streak_layer(
                u_flow, v_flow, t, 18.0, 48.0, 18.0, 2.83, 0.22 + 0.14 * speed_boost,
            );
            let rib_main = river_streak_layer(
                u_flow, v_flow, t, 12.5, 34.0, 28.0, 1.17, 0.28 + 0.18 * speed_boost,
            );
            let rib_fast = river_streak_layer(
                u_flow, v_flow, t, 9.5, 22.0, 40.0, 4.41, 0.26,
            );
            let rib_gate = smoothstep(0.12, 0.24, fspd) * (1.0 - shadow_hit * 0.68);
            if (rib_slow * rib_gate > 0.5) {
                let s_col = select(
                    river_palette(max(r_band - 1, 0)),
                    river_palette(0) * 0.55 + crest_hi * 0.45,
                    r_band <= 0,
                );
                r_col = mix(r_col, s_col, 0.55);
            }
            if (rib_main * rib_gate > 0.5) {
                let m_col = select(
                    river_palette(max(r_band - 1, 0)),
                    river_palette(0) * 0.45 + crest_hi * 0.55,
                    r_band <= 0,
                );
                r_col = mix(r_col, m_col, 0.85);
            }
            if (rib_fast > 0.5 && fspd > 0.56 && r_band >= 1 && shadow_hit < 0.5) {
                r_col = select(crest_hi, foam_fringe, fspd > 0.72);
            }
        } else {
            // Open world: tear-free dual-phase streamlines drifting smoothly along `fdir`.
            let fs = world_flowstream_dir(wpos, fdir, t, fspd, 3.7);
            let s_col = select(
                river_palette(max(r_band - 1, 0)),
                mix(river_palette(0), crest_hi, 0.45),
                r_band <= 0,
            );
            let fg = smoothstep(0.10, 0.26, fspd) * (1.0 - shadow_hit * 0.5);
            if (fs.x > 0.05 && fg > 0.05) {
                r_col = mix(r_col, s_col, clamp(fs.x * 0.50 * fg, 0.0, 0.55));
            }
            if (fs.y > 0.15 && fspd > 0.42 && r_band >= 1 && shadow_hit < 0.5) {
                r_col = mix(r_col, foam_fringe, clamp(fs.y * 0.55 * fg, 0.0, 0.65));
            }
        }

        // 7. Subtle curved standing wavelets in the fast narrows chute (replaces harsh V-chevrons).
        var standing_foam = 0.0;
        if (!is_world && fspd > 0.58 && r_band >= 1 && r_band <= 3) {
            let wu_cell = floor((u_flow - t * 2.0) / 18.0);
            let wv_cell = floor(v_flow / 11.0);
            let w_rnd = hash21(vec2<f32>(wu_cell, wv_cell + 5.7));
            if (w_rnd > 0.58) {
                let lu = fract((u_flow - t * 2.0) / 18.0) - 0.5;
                let lv = fract(v_flow / 11.0) - 0.5;
                let arc_x = lu - 0.14 * (1.0 - (lv * 2.6) * (lv * 2.6));
                let bob = sin(t * 6.5 + w_rnd * 12.566) * 0.08;
                let in_arc = step(abs(arc_x - bob), 0.075) * step(abs(lv), 0.28);
                if (in_arc > 0.5) {
                    r_col = crest_hi;
                    standing_foam = step(0.70, fspd) * step(abs(lv), 0.16);
                }
            }
        }

        // 8. Sculpted two-tone whitewater around boulders (smooth curvilinear lace, zero tearing)
        //    plus a calm breathing shoreline meniscus (no per-pixel flickering hash confetti).
        let aw_u = u_flow - t * 30.0;
        let aw_v = v_flow;
        let lace = 0.60 * vnoise(vec2<f32>(aw_u * 0.095, aw_v * 0.28) + vec2<f32>(0.0, 2.0))
            + 0.40 * vnoise(vec2<f32>(aw_u * 0.24, aw_v * 0.48) + vec2<f32>(13.0, 0.0));
        let fo_core = smoothstep(0.50, 0.78, obs_foam);
        let fo_tail = smoothstep(0.10, 0.36, obs_foam);
        let fld = max(fo_core * 0.96, fo_tail * (0.22 + 0.78 * lace));

        let bank_phase = t * 1.9 + u_chan * 0.055 + vnoise(vec2<f32>(u_chan * 0.04, v_signed_px * 0.05)) * 3.8;
        let bank_surge = 0.5 + 0.5 * sin(bank_phase);
        let calm_scale = smoothstep(0.08, 0.32, fspd);
        let est_bank_mute = select(1.0, max(1.0 - 0.85 * world_estuary, 0.12), is_world);
        let bank_reach_full = shore_foam_base * (0.34 + 0.22 * bank_surge * calm_scale + fspd * 0.14)
            + select(min(max(phys_h, 0.0), 0.8) * 0.012, 0.0, is_world);
        let bank_reach = bank_reach_full * est_bank_mute;
        let r_shore_d = select(depth, depth_raw, is_world);
        let shore_rim = r_shore_d < bank_reach
            && (!is_world || beach_lace(world_lace_px(wpx), floor(t * 8.0) / 8.0) > 0.34);
        let shore_wisp = calm_scale > 0.35 && bank_surge > 0.62
            && depth < bank_reach * 1.38
            && (!is_world || world_estuary < 0.35)
            && vnoise(vec2<f32>((u_chan - t * 14.0) * 0.16, v_signed_px * 0.22)) > 0.66;
        let splash = foam_val > select(crest_thresh + 0.35 * world_estuary, crest_thresh + 0.22, is_world);
        var any_foam = fld > 0.48;
        if (shore_rim || shore_wisp || standing_foam > 0.5 || splash) {
            any_foam = true;
        }
        if (fld > 0.46) {
            r_col = foam_fringe;
        }
        if (fld > 0.66) {
            r_col = foam_hi;
        }
        if (shore_wisp) {
            r_col = foam_fringe;
        }
        if (shore_rim) {
            r_col = select(foam_fringe, foam_hi, bank_surge > 0.45 || fspd > 0.38);
        }
        if (standing_foam > 0.5 || splash) {
            r_col = foam_hi;
        }

        // 9. Sparse 8 FPS sunlit sparkles on flowing open water (never over foam or shadow).
        if (!any_foam) {
            let sp_p = select(px, wpx, is_world);
            let sp_rnd = hash21(
                vec2<f32>(floor(sp_p.x / 2.0), sp_p.y) + vec2<f32>(qt * 2.13, qt * 4.37),
            );
            let rapid_glint = step(0.32, fspd) * (1.0 - shadow_hit) * step(0.9965, sp_rnd);
            let pde_glint = select(sparkle_hit(px_i, view_w, view_h, qt, sparkle_thresh), 0.0, is_world);
            if (rapid_glint > 0.5 || pde_glint > 0.5) {
                r_col = color_sparkle;
            }
        }

        // Subtle grounded contact shadow beneath broad floating lily pads.
        if (!any_foam && lily_pad_shadow(px_i, view_w, view_h) > 0.5) {
            r_col = r_col * 0.72;
        }

        // 10. Open-world estuary / river-mouth blending: fade the river look into the
        //     receiving ocean palette and let ocean swell + lacy whitewater enter the mouth.
        if (is_world && world_estuary > 0.02) {
            let est_mid = mix(river_palette(r_band), ocean_palette(r_band), 0.45);
            r_col = mix(r_col, est_mid, clamp(world_estuary * 0.62, 0.0, 0.70));
            // (No ocean wave shading in the mouth: the sea is calm now; palette + current blend only.)
        }

        return vec4<f32>(r_col, world_alpha);
    }

    // ------------------------------------------------------------------
    // UNIFIED OPEN-WORLD SEA & COASTAL BEACH (STYLE_OCEAN + STYLE_BEACH)
    // One continuous shader from the waterline to the deep abyss — zero hard seam
    // at depth 0.30, waves always orient & break toward ANY shoreline angle using
    // `offshore_dir`, sky reflection sits beneath foam/player, and bands stay crisp.
    // ------------------------------------------------------------------
    if (is_world && (is_beach || is_ocean)) {
        let tg = floor(t * 8.0) / 8.0;
        let tw = floor(t * 12.0) / 12.0;
        let tq7 = floor(t * 7.0);
        // Calm shoreline lace (world-anchored, no surf drift).
        let lace = beach_lace(world_lace_px(wpx), tg);
        // Estuary river-current data (flow_tex.rgb carries river dir/speed in plume cells).
        let f_tex = textureLoad(flow_tex, px_i, 0);
        let fvec = vec2<f32>(f_tex.r * 2.0 - 1.0, f_tex.g * 2.0 - 1.0);
        let fspd = f_tex.b;
        let est_flow_on = world_estuary > 0.03 && length(fvec) > 0.15;
        let fdir = select(
            vec2<f32>(0.0, 1.0),
            normalize(fvec + vec2<f32>(0.0001, 0.0001)),
            est_flow_on,
        );

        let foam_hi = srgb_rgb(242.0, 253.0, 251.0);
        let foam_mid = srgb_rgb(196.0, 244.0, 242.0);
        let crest_hi = srgb_rgb(188.0, 246.0, 238.0);
        let glint_warm = srgb_rgb(255.0, 246.0, 206.0);
        let spark_col = srgb_rgb(236.0, 252.0, 248.0);

        // 1. Clean 5-band Sea-of-Stars / Eastward ocean palette (organic wobble, no Bayer checker).
        let sea_wob = (vnoise(wpos * 0.018 + vec2<f32>(t * 0.025, -t * 0.020)) - 0.5) * 0.028
            + (vnoise(wpos * 0.044 + vec2<f32>(3.7, 1.9)) - 0.5) * 0.012;
        let sea_d = clamp(depth + sea_wob, 0.0, 1.0);
        var band = 0;
        band += i32(step(0.14, sea_d));
        band += i32(step(0.32, sea_d));
        band += i32(step(0.54, sea_d));
        band += i32(step(0.76, sea_d));
        var col = ocean_palette(band);
        col = world_depth_grade(col, depth);

        // 2. Subtle wave-modulated sky sheen FIRST (never washes out bed, foam, glints or player).
        col = sky_reflect(
            col,
            pos,
            depth,
            dh_dx,
            dh_dy,
            t,
            y_scale,
            vec2<f32>(f32(view_w), f32(view_h)),
        );

        // 3. Clear refracted seabed silhouettes only in the shallowest coastal water (never muddy soup).
        let bed = sample_water_bed(
            px_i,
            dh_dx,
            dh_dy,
            depth,
            shadow_hit,
            t,
            vec2<f32>(f32(view_w), f32(view_h)),
            offshore_dir,
            vec3<f32>(0.48, 0.88, 0.94),
        );
        let bed_amt = bed.a;
        col = mix(col, bed.rgb, bed_amt);

        // (Open ocean has no generated waves: calm water, palette bands, sky sheen, bed & thin shore foam.)

        // Breathing shoreline foam collar right at the waterline (thin organic lace, calm lapping).
        let shore_surge = 0.5 + 0.5 * sin(t * 1.35 + vnoise(wpos * 0.032) * 5.2);
        // Shoal-adjusted rim so the mouth bar does not bloat the shoreline foam band.
        let shore_reach = (0.016 + 0.010 * shore_surge) * (1.0 - 0.22 * world_estuary);
        let in_shore_rim = depth_raw < shore_reach
            && lace > mix(0.38, 0.62, clamp(depth_raw / shore_reach, 0.0, 1.0));
        let in_shore_outer = depth_raw >= shore_reach && depth_raw < shore_reach * 1.35
            && shore_surge > 0.58 && lace > 0.72;

        // Estuary / river-mouth plume fields (world only): ragged front where fresh river
        // water meets the calm salt sea.
        let est_front_wob = (vnoise(wpx * 0.085 + vec2<f32>(t * 0.10, 3.1)) - 0.5) * 0.24;
        let est_front = (1.0 - smoothstep(0.0, 0.055, abs(world_estuary - 0.45 + est_front_wob)))
            * step(0.06, world_estuary) * step(world_estuary, 0.94);
        let est_lace = beach_lace(world_lace_px(wpx + fdir * (t * 4.0)), tg);
        var est_fs = vec2<f32>(0.0, 0.0);
        if (est_flow_on) {
            est_fs = world_flowstream_dir(wpos, fdir, t, fspd, 3.7);
        }
        let est_foam_on = (est_front > 0.40 && est_lace > 0.50)
            || (est_flow_on && est_fs.y > 0.20);
        let any_foam = in_shore_rim || in_shore_outer || est_foam_on;

        // 6. Calm surface sun-sheen: sparse wind-driven breeze dashes over open deep sea.
        if (!any_foam) {
            if (band >= 2 && depth > 0.26) {
                let breeze_p = wpos + vec2<f32>(t * 9.0, sin(wpos.x * 0.025 + t * 0.9) * 2.2);
                let row = floor(breeze_p.y / 11.0);
                let ry = abs(fract(breeze_p.y / 11.0) - 0.5) * 11.0;
                if (ry < 0.55) {
                    let row_r = hash21(vec2<f32>(row, 13.7));
                    let seg_len = 22.0 + 18.0 * row_r;
                    let sx = (breeze_p.x + t * (4.0 + 5.0 * row_r) + row_r * 31.0) / seg_len;
                    let seg = floor(sx);
                    let sf = fract(sx);
                    let sr = hash21(vec2<f32>(seg, row + 7.1));
                    let dash_len = 0.18 + 0.22 * fract(sr * 11.3);
                    if (sr > 0.62 && sf > 0.12 && sf < 0.12 + dash_len) {
                        col = mix(col, ocean_lit(band), 0.58);
                    }
                }
            }
        }

        // 6b. Estuary / river-mouth base plume: fresh emerald-teal river water fades into
        //     the coastal ocean palette, carrying downstream river streamlines into the sea.
        if (world_estuary > 0.02) {
            let est_mid = mix(river_palette(band), ocean_palette(band), 0.45);
            col = mix(col, est_mid, clamp(world_estuary * 0.62, 0.0, 0.70));
            if (est_flow_on && est_fs.x > 0.05) {
                let fs_w = world_estuary * smoothstep(0.16, 0.42, fspd);
                let s_col = select(
                    river_palette(max(band - 1, 0)),
                    mix(river_palette(0), crest_hi, 0.45),
                    band <= 0,
                );
                col = mix(col, s_col, clamp(est_fs.x * 0.52 * fs_w, 0.0, 0.55));
            }
        }

        // 7. Apply calm two-tone shoreline foam (lacquered mint fringe -> aqua-white lip).
        if (in_shore_outer) {
            col = foam_mid;
        }
        if (in_shore_rim) {
            col = select(foam_mid, foam_hi, depth_raw < shore_reach * 0.52 || shore_surge > 0.62);
        }

        // 7b. Estuary front, flow foam heads and mouth churn (thin, lacy, never a solid sheet).
        if (world_estuary > 0.02) {
            if (est_flow_on && est_fs.y > 0.20) {
                let fs_w = world_estuary * smoothstep(0.16, 0.42, fspd);
                col = mix(col, foam_mid, clamp(est_fs.y * 0.40 * fs_w, 0.0, 0.45));
            }
            if (est_front > 0.40 && est_lace > 0.50) {
                col = mix(col, foam_mid, clamp(est_front * 0.85, 0.0, 0.85));
            }
            if (est_front > 0.65 && est_lace > 0.66) {
                col = mix(col, foam_hi, 0.88);
            }
        }

        // 8. Warm sunlit glints & rare 1px twinkles on open water (strictly off foam).
        if (!any_foam) {
            if (band >= 2) {
                let lf = (wpos.y + 1.8 * sin(wpos.x * 0.021 + 1.0) + tw * 1.4) / 34.0;
                let lane = floor(lf);
                let lpos = (lf - lane) * 34.0;
                if (abs(lpos - 3.0) < 0.55) {
                    let alloc = hash21(vec2<f32>(lane, 93.0));
                    let sf = (wpos.x + alloc * 40.0 + tw * 3.5) / 8.0;
                    let seg = floor(sf);
                    let sfr = sf - seg;
                    let shh = hash21(vec2<f32>(seg, lane) + vec2<f32>(94.0, 0.0));
                    if (shh > 0.64 && fract(t / 0.90 + shh * 7.0) < 0.38
                        && sfr > 0.25 && sfr < 0.75)
                    {
                        col = glint_warm;
                    }
                }
            }
            if (band >= 2) {
                let twk = hash21(wpx + vec2<f32>(95.0, 31.0));
                let bl = hash21(wpx + vec2<f32>(tq7 * 13.0, tq7 * 17.0) + vec2<f32>(96.0, 17.0));
                if (twk > 0.9968 && bl > 0.56) {
                    col = spark_col;
                }
            }
            if (sparkle_hit(px_i, view_w, view_h, qt, sparkle_thresh) > 0.5) {
                col = spark_col;
            }
        }

        // 9. Wading / swimming character reflection + crisp broken waterline ring (ON TOP!).
        let scan_shift = round(sin(px.y * 0.42 + t * 4.4 - wpos.x * 0.04) * 1.5);
        let feet_x = round(u.char_info.x);
        let feet_y = round(u.char_info.y + u.char_anim.z * 0.35);
        let char_depth = u.char_anim.w;
        let char_swim = char_depth > 0.36;
        let char_in_water = u.char_info.z > 0.5 && u.char_anim.z < 1.5;
        let char_ry = px.y - feet_y;
        let refl_max_y = select(16.0, 9.0, char_swim);
        if (char_ry >= 1.0 && char_ry <= refl_max_y + 2.0) {
            let rx_c = (px.x - feet_x) - scan_shift;
            let half_w = select(
                mix(5.5, 3.0, char_ry / 18.0),
                mix(6.5, 4.0, char_ry / 11.0),
                char_swim,
            );
            let in_char_refl = step(abs(rx_c), half_w) * step(1.0, char_ry) * step(char_ry, refl_max_y);
            let scan_band = step(0.0, sin(char_ry * 1.4 + t * 5.4));
            if (in_char_refl > 0.5 && scan_band > 0.5) {
                let cloak_c = srgb_rgb(52.0, 128.0, 96.0);
                let hood_c = select(srgb_rgb(156.0, 134.0, 102.0), srgb_rgb(64.0, 138.0, 128.0), char_swim);
                let c_refl = select(cloak_c, hood_c, char_ry > select(8.0, 4.5, char_swim));
                col = mix(col, c_refl, select(0.32, 0.20, char_swim));
            }
        }
        if (char_in_water) {
            let ring_rx = select(mix(5.5, 7.2, clamp(char_depth / 0.36, 0.0, 1.0)), 8.2, char_swim);
            let ring_ry = select(mix(2.6, 3.4, clamp(char_depth / 0.36, 0.0, 1.0)), 4.1, char_swim);
            let ring_cy = feet_y + select(-1.0, -3.0, char_swim);
            let dx_r = (px.x - feet_x) / ring_rx;
            let dy_r = (px.y - ring_cy) / ring_ry;
            let dist_r = sqrt(dx_r * dx_r + dy_r * dy_r);
            let pulse_r = 1.0 + 0.07 * sin(t * 4.4 + atan2(dy_r, dx_r) * 2.0);
            let ring_band = step(abs(dist_r - pulse_r), 0.14);
            let ring_gap = step(0.28, hash21(vec2<f32>(floor(px.x), floor(px.y) + floor(t * 6.0))));
            if (ring_band > 0.5 && ring_gap > 0.5) {
                col = select(foam_mid, foam_hi, dy_r > 0.18 || char_swim);
            }
        }

        return vec4<f32>(col, world_alpha);
    }

    if (is_beach) {
        let f_tex = textureLoad(flow_tex, px_i, 0);
        let exposure = f_tex.b;
        // Fixed Beach scene: authored shoreline curve. Open world: shore distance comes from
        // the per-pixel depth field (depth 1 ≈ 110 px offshore), so the surf bands follow
        // any coastline; `flow_tex.b` carries the procedural wave exposure.
        let d_s = select(pos.y - beach_shore_y_wgsl(pos.x), depth * 110.0, is_world);
        let tw = floor(t * 12.0) / 12.0;
        let tg = floor(t * 8.0) / 8.0;
        let tc = floor(t * 6.0) / 6.0;
        let lace = beach_lace(select(px, world_lace_px(wpx), is_world), tg);

        let foam_hi = srgb_rgb(250.0, 254.0, 252.0) * 1.45;
        let foam_mid = srgb_rgb(212.0, 246.0, 246.0) * 1.18;
        let foam_lo = srgb_rgb(166.0, 226.0, 236.0);
        let crest_hi = srgb_rgb(206.0, 250.0, 242.0);
        let glint_warm = srgb_rgb(255.0, 246.0, 206.0);
        let spark_col = srgb_rgb(238.0, 252.0, 248.0);

        // 1. Shore-distance depth bands: even stripes parallel to the waterline, ±3px wobble only.
        let wob = (vnoise(vec2<f32>(wpos.x * 0.020 + 1.3, wpos.y * 0.022)) - 0.5) * 7.0
            + (vnoise(vec2<f32>(wpos.x * 0.050 + 4.0, wpos.y * 0.050)) - 0.5) * 3.2;
        let bd = d_s + wob + select(0.0, bayer2x2_ordered(px) * 10.0, is_world);
        var band = 0;
        band += i32(step(10.0, bd));
        band += i32(step(28.0, bd));
        band += i32(step(52.0, bd));
        band += i32(step(86.0, bd));
        band = min(band, 4);
        var b_col = ocean_palette(band);

        // 1b. Cast shadows from palms / headland / boulders deepen the water one step.
        if (shadow_hit > 0.5) {
            b_col = ocean_palette(min(band + 1, 4));
        }

        // 2. Sheltered east tide pool: an organic, noise-warped shallow basin — no hard oval
        //    edge and no rim line. Its water follows the real basin depth: clear pale aqua over
        //    the shallow sandy edge stepping down to a mint-turquoise heart.
        let tp_dx = (pos.x - u.cenote_bounds.x) / u.cenote_bounds.z;
        let tp_dy = (pos.y - u.cenote_bounds.y) / u.cenote_bounds.w;
        let tp_r = sqrt(tp_dx * tp_dx + tp_dy * tp_dy);
        let tp_wob = (vnoise(pos * 0.075 + vec2<f32>(7.3, 2.1)) - 0.5) * 0.42
            + (vnoise(pos * 0.17 + vec2<f32>(3.7, 9.2)) - 0.5) * 0.16;
        let tp_w = tp_r + tp_wob;
        // The fixed Beach scene's sheltered tide pool is an authored feature; the open
        // world has no fixed pool, so it is disabled there.
        let pool_m = select(1.0 - smoothstep(0.62, 1.05, tp_w), 0.0, is_world);
        let pool_shallow = srgb_rgb(176.0, 240.0, 224.0);
        let pool_mid = srgb_rgb(126.0, 230.0, 214.0);
        let pool_deep = srgb_rgb(88.0, 212.0, 206.0);
        var pool_tone = pool_mid;
        if (depth < 0.10) {
            pool_tone = pool_shallow;
        } else if (depth < 0.17) {
            pool_tone = pool_mid;
        } else {
            pool_tone = pool_deep;
        }
        b_col = mix(b_col, pool_tone, pool_m);
        // Sky mirror on the base water body only; seabed, wave steps, caustics, foam and
        // reflections are layered on top so shallow beds and whitewater stay crisp.
        b_col = sky_reflect(
            b_col,
            pos,
            depth,
            dh_dx,
            dh_dy,
            t,
            y_scale,
            vec2<f32>(f32(view_w), f32(view_h)),
        );
        // (open-world sea uses the unified coastal+ocean branch above)

        // 3. Refracted / absorbed seabed: golden sand ripples, pebbles, shells, seagrass,
        //    reef stones and the tide-pool starfish, revealed through clear shallow water.
        let bed = sample_water_bed(
            px_i,
            dh_dx,
            dh_dy,
            depth,
            shadow_hit,
            t,
            vec2<f32>(f32(view_w), f32(view_h)),
            vec2<f32>(0.0, 1.0),
            vec3<f32>(0.52, 0.86, 0.92),
        );
        let bed_amt = clamp(bed.a * (1.0 + 0.22 * pool_m), 0.0, 0.90);
        b_col = mix(b_col, bed.rgb, bed_amt);

        // 3b. Procedural swaying coastal seagrass / eelgrass gated on shallow depth and low
        //     wave exposure (`flow_tex.b`), so it naturally fills any calm cove or tide pool.
        //     Open-world beaches stay clean: no seagrass or bull kelp there (crabs only).
        if (!is_world && depth > 0.06 && depth < 0.46) {
            let sg_px = px + vec2<f32>(round(dh_dx * 1.2), round(dh_dy * 1.2));
            let sg = procedural_swaying_tufts(
                sg_px, t * 0.9, 26.0, 20.0, 0.36, 3, 12.0,
                0.06, 0.34, 0.56, true, 31.7 + u.flow_params.w * 0.19, view_w, view_h,
            );
            if (sg.x > 0.5) {
                let sg_col = select(
                    select(srgb_rgb(28.0, 100.0, 86.0), srgb_rgb(56.0, 148.0, 104.0), sg.y > 0.34),
                    srgb_rgb(104.0, 188.0, 124.0),
                    sg.y > 0.72,
                );
                b_col = mix(b_col, sg_col, 0.82);
            }
            // Amber-olive Bull Kelp (Nereocystis) with bobbing golden float bulbs on calm shelves
            let bk = procedural_bull_kelp(
                sg_px, t, 46.0, 34.0, 0.34,
                0.14, 0.42, 0.68, 61.7 + u.flow_params.w * 0.29, view_w, view_h,
            );
            if (bk.x > 0.5) {
                let bk_col = select(
                    select(srgb_rgb(92.0, 88.0, 44.0), srgb_rgb(132.0, 134.0, 58.0), bk.y > 0.25),
                    srgb_rgb(228.0, 198.0, 96.0),
                    bk.y > 0.75,
                );
                b_col = mix(b_col, bk_col, 0.86);
            }
        }

        let ex_f = smoothstep(0.32, 0.72, exposure);

        // 4. Restrained caustic light-veins (winding threads, shoal + tide pool only).
        var caustic_vein = false;
        var beach_wc = vec2<f32>(0.0, 0.0);
        if (caustics_strength > 0.01 && shadow_hit < 0.5) {
            if (depth < 0.16 || (pool_m > 0.30 && depth < 0.27)) {
                let cn = 0.60 * vnoise(vec2<f32>(wpos.x * 0.10 + tc * 0.05,
                            (wpos.y / y_scale) * 0.10 - tc * 0.03))
                    + 0.40 * vnoise(vec2<f32>(wpos.x * 0.23 - tc * 0.07,
                            (wpos.y / y_scale) * 0.23 + 4.0));
                let cpatch = vnoise(vec2<f32>(wpos.x * 0.045 + 2.0, wpos.y * 0.045 + 1.0));
                caustic_vein = abs(cn - 0.52) < 0.030 && cpatch > 0.42;
            }
        }

        // 5. LIVE WAVE SHADING — flat toon steps read straight off the 2D wave PDE.
        //    Back slopes darken one step, troughs deepen, rising (shoreward) faces lighten one
        //    step, steep crest fronts get a 1px bright rim, and high crests lighten further.
        //    In the shallow surf shelf the swell visibly shoals: heights and faces amplify as
        //    the water shallows, so incoming crests read taller and break harder near the sand.
        let wave_scale = 1.0 - 0.45 * pool_m;
        let shoal = 1.0 + 0.85 * (1.0 - smoothstep(0.10, 0.34, depth));
        let wh = phys_h * wave_scale * shoal;
        let wgx = dh_dx * wave_scale * shoal;
        let wgy = dh_dy * wave_scale * shoal;
        if (wgy < -0.055 && wh < 0.07) {
            b_col = wave_step_color(
                b_col,
                ocean_shade(band) * 0.45 + ocean_palette(band) * 0.55,
                bed_amt,
                vec3<f32>(0.70, 0.80, 0.86),
                0.92,
            );
        }
        if (wh < -0.16) {
            b_col = wave_step_color(
                b_col,
                ocean_shade(band) * 0.58 + ocean_palette(band) * 0.42,
                bed_amt,
                vec3<f32>(0.62, 0.74, 0.82),
                0.92,
            );
        }
        if (wgy > 0.05 && wh > 0.015) {
            b_col = wave_step_color(
                b_col,
                ocean_lit(band),
                bed_amt,
                vec3<f32>(1.18, 1.12, 1.02),
                0.86,
            );
        }
        if (wgy > 0.125 && wh > 0.07) {
            let rim_c = select(
                select(
                    ocean_lit(band) * 0.75 + crest_hi * 0.25,
                    ocean_lit(band) * 0.45 + crest_hi * 0.55,
                    band == 2,
                ),
                crest_hi,
                band <= 1,
            );
            b_col = wave_step_color(b_col, rim_c, bed_amt, vec3<f32>(1.30, 1.22, 1.08), 0.92);
        }
        if (wh > 0.34) {
            let high_c = select(
                ocean_lit(band),
                ocean_lit(band) * 0.55 + crest_hi * 0.45,
                band <= 2,
            );
            b_col = wave_step_color(b_col, high_c, bed_amt, vec3<f32>(1.22, 1.16, 1.05), 0.86);
        }

        // 5b. Caustic light-veins dance over the visible seabed / tide pool (palette tint on
        //     open water, sunlit veins over sand, shells and starfish).
        if (is_world) {
            let c_fade = (1.0 - smoothstep(0.18, 0.32, depth)) * smoothstep(0.02, 0.07, depth);
            let c_amt = c_fade * clamp(caustics_strength, 0.0, 1.0);
            if (beach_wc.y > 0.5 && c_amt > 0.01) {
                let c_water = ocean_lit(band) * 0.5 + ocean_palette(band) * 0.5;
                let c_bed = bed.rgb * 0.50 + crest_hi * 0.60;
                let c_col = mix(c_water, c_bed, clamp(bed_amt * 1.45, 0.0, 1.0));
                b_col = mix(b_col, c_col, 0.42 * c_amt);
                if (beach_wc.x > 0.5) {
                    b_col = mix(b_col, c_col, 0.55 * c_amt);
                }
            }
        } else if (caustic_vein) {
            let c_water = select(
                ocean_lit(band) * 0.5 + ocean_palette(band) * 0.5,
                crest_hi * 0.55 + pool_tone * 0.45,
                pool_m > 0.35,
            );
            let c_bed = bed.rgb * 0.50 + crest_hi * 0.60;
            b_col = mix(b_col, mix(c_water, c_bed, clamp(bed_amt * 1.45, 0.0, 1.0)), 0.90);
        }

        // 6. Foam: live PDE whitewater (breaking crests, rock collisions, splashes) in two crisp
        //    tones, eroded into broken lace by the shared lace field so it never fills a flat
        //    pale sheet. Break masks read the RAW wave field (no shoal boost) and only hug the
        //    steep shoreward faces of crests tall enough to actually break.
        let raw_h = phys_h * wave_scale;
        let raw_gy = dh_dy * wave_scale;
        let surf_m = (1.0 - smoothstep(0.12, 0.30, depth)) * (1.0 - pool_m);
        let crest_face = smoothstep(0.14, 0.26, raw_gy) * smoothstep(0.14, 0.28, raw_h) * surf_m;
        let lip_core = smoothstep(0.22, 0.36, raw_gy) * smoothstep(0.22, 0.38, raw_h) * surf_m;
        let fs = smoothstep(0.52, 0.86, foam_val);
        let brk = smoothstep(0.15, 0.30, raw_h) * (1.0 - smoothstep(0.16, 0.30, depth))
            * smoothstep(0.08, 0.18, raw_gy);
        let amt = max(max(fs * 0.90, brk * 0.78), crest_face * 0.82);
        let lace_g = smoothstep(0.30, 0.60, lace);
        let field = amt * lace_g;

        // 7. Scanline reflections of palms, headlands & boulders across the shallows and swell
        //    (upright objects only, kept off active foam).
        let scan_shift = round(sin(px.y * 0.42 + t * 4.4 - wpos.x * 0.04) * 1.5);
        if (field <= 0.40) {
            let shore_refl = reflect_shoreline_art(
                px_i,
                vec2<f32>(f32(view_w), f32(view_h)),
                t,
                dh_dx,
                scan_shift,
                vec3<f32>(0.86, 0.95, 0.90),
            );
            b_col = mix(b_col, shore_refl.rgb, shore_refl.a * select(0.62, 0.90, exposure < 0.35));
        }

        // 8. Warm glint lanes + rare 1px twinkles over open water (quantized, off foam).
        if (band >= 3 && d_s > 52.0 && ex_f > 0.5 && field < 0.30) {
            let lf = (d_s + 1.8 * sin(wpos.x * 0.021 + 1.0) + tw * 1.6) / 32.0;
            let lane = floor(lf);
            let lpos = (lf - lane) * 32.0;
            if (abs(lpos - 3.0) < 0.55) {
                let alloc = hash21(vec2<f32>(lane, 93.0));
                let sf = (wpos.x + alloc * 40.0 + tw * 4.0) / 8.0;
                let seg = floor(sf);
                let sfr = sf - seg;
                let shh = hash21(vec2<f32>(seg, lane) + vec2<f32>(94.0, 0.0));
                if (shh > 0.58 && fract(t / 0.85 + shh * 7.0) < 0.42
                    && sfr > 0.25 && sfr < 0.75)
                {
                    b_col = glint_warm;
                }
            }
        }
        let tq7 = floor(t * 7.0);
        if (band >= 2 && d_s > 30.0 && ex_f > 0.4 && field < 0.30) {
            let twp = select(px, wpx, is_world);
            let twk = hash21(twp + vec2<f32>(95.0, 31.0));
            let bl = hash21(twp + vec2<f32>(tq7 * 13.0, tq7 * 17.0) + vec2<f32>(96.0, 17.0));
            if (twk > 0.9962 && bl > 0.55) {
                b_col = spark_col;
            }
        }

        // 9. Foam tones (white core -> mint fringe; lacy holes everywhere, no flat fill).
        if (field > 0.30) {
            b_col = foam_mid;
        }
        if (field > 0.62) {
            b_col = foam_hi;
        }
        // Breaking front: a lacy bright cap on the steepest crest faces, with a thinner
        // froth fringe spilling down the face ahead of it.
        if (lip_core > 0.50 && lace > 0.36) {
            b_col = foam_hi;
        } else if (crest_face > 0.45 && (1.0 - lip_core) > 0.30 && lace > 0.48) {
            b_col = foam_mid;
        }

        // 10. Wading / swimming character: scanline reflection + broken foam ring at the waist.
        let feet_x = round(u.char_info.x);
        let feet_y = round(u.char_info.y + u.char_anim.z * 0.35);
        let char_depth = u.char_anim.w;
        let char_swim = char_depth > 0.36;
        let char_in_water = u.char_info.z > 0.5 && u.char_anim.z < 1.5;
        let char_ry = px.y - feet_y;
        let refl_max_y = select(16.0, 9.0, char_swim);
        if (char_ry >= 1.0 && char_ry <= refl_max_y + 2.0) {
            let rx_c = (px.x - feet_x) - scan_shift;
            let half_w = select(
                mix(5.5, 3.0, char_ry / 18.0),
                mix(6.5, 4.0, char_ry / 11.0),
                char_swim);
            let in_char_refl = step(abs(rx_c), half_w) * step(1.0, char_ry) * step(char_ry, refl_max_y);
            let scan_band = step(0.0, sin(char_ry * 1.4 + t * 5.4));
            if (in_char_refl > 0.5 && scan_band > 0.5) {
                let cloak_c = srgb_rgb(52.0, 128.0, 96.0);
                let hood_c = select(srgb_rgb(156.0, 134.0, 102.0), srgb_rgb(64.0, 138.0, 128.0), char_swim);
                let c_refl = select(cloak_c, hood_c, char_ry > select(8.0, 4.5, char_swim));
                b_col = mix(b_col, c_refl, select(0.32, 0.20, char_swim));
            }
        }
        if (char_in_water) {
            let ring_rx = select(mix(5.5, 7.2, clamp(char_depth / 0.36, 0.0, 1.0)), 8.2, char_swim);
            let ring_ry = select(mix(2.6, 3.4, clamp(char_depth / 0.36, 0.0, 1.0)), 4.1, char_swim);
            let ring_cy = feet_y + select(-1.0, -3.0, char_swim);
            let dx_r = (px.x - feet_x) / ring_rx;
            let dy_r = (px.y - ring_cy) / ring_ry;
            let dist_r = sqrt(dx_r * dx_r + dy_r * dy_r);
            let pulse_r = 1.0 + 0.07 * sin(t * 4.4 + atan2(dy_r, dx_r) * 2.0);
            let ring_band = step(abs(dist_r - pulse_r), 0.14);
            let ring_gap = step(0.28, hash21(vec2<f32>(floor(px.x), floor(px.y) + floor(t * 6.0))));
            if (ring_band > 0.5 && ring_gap > 0.5) {
                b_col = select(foam_mid, foam_hi, dy_r > 0.18 || char_swim);
            }
        }
        return vec4<f32>(b_col, world_alpha);
    }

    if (is_ocean) {
        // ------------------------------------------------------------------
        // OPEN OCEAN: dedicated water-only shot — full-frame mid/deep sea with
        // no shore, bounded only by depth contours, rolling swells and whitecaps.
        // ------------------------------------------------------------------
        let tw = floor(t * 12.0) / 12.0;
        let tg = floor(t * 8.0) / 8.0;
        let foam_hi = srgb_rgb(250.0, 254.0, 252.0) * 1.45;
        let foam_mid = srgb_rgb(212.0, 246.0, 246.0) * 1.18;
        let crest_hi = srgb_rgb(206.0, 250.0, 242.0);
        let glint_warm = srgb_rgb(255.0, 246.0, 206.0);
        let spark_col = srgb_rgb(238.0, 252.0, 248.0);

        // 1. Baked open-sea bathymetry: a mid → deep → abyss gradient with drifting wobble.
        let sea_wob = (vnoise(wpos * 0.020 + vec2<f32>(t * 0.035, -t * 0.028)) - 0.5) * 0.022;
        let sea_depth = clamp(
            depth + sea_wob + select(0.0, bayer2x2_ordered(px) * 0.08, is_world),
            0.0,
            1.0,
        );
        var band = 0;
        band += i32(step(0.16, sea_depth));
        band += i32(step(0.35, sea_depth));
        band += i32(step(0.56, sea_depth));
        band += i32(step(0.77, sea_depth));
        var b_col = ocean_palette(band);

        let d_s = wpos.y + 150.0;

        // 2. Live PDE swell shading — the same flat toon steps as the beach surf.
        let wh = phys_h;
        let wgy = dh_dy;
        if (wgy < -0.055 && wh < 0.07) {
            b_col = ocean_shade(band) * 0.45 + ocean_palette(band) * 0.55;
        }
        if (wh < -0.16) {
            b_col = ocean_shade(band) * 0.58 + ocean_palette(band) * 0.42;
        }
        if (wgy > 0.05 && wh > 0.015) {
            b_col = ocean_lit(band);
        }
        if (wgy > 0.125 && wh > 0.07) {
            if (band <= 1) {
                b_col = crest_hi;
            } else if (band == 2) {
                b_col = ocean_lit(band) * 0.45 + crest_hi * 0.55;
            } else {
                b_col = ocean_lit(band) * 0.75 + crest_hi * 0.25;
            }
        }
        if (wh > 0.34) {
            if (band <= 2) {
                b_col = ocean_lit(band) * 0.55 + crest_hi * 0.45;
            } else {
                b_col = ocean_lit(band);
            }
        }

        // 3. Sparse whitecaps on the steepest live crests, eroded through the lace field.
        let lace = beach_lace(select(px, world_lace_px(wpx), is_world), tg);
        let fs = smoothstep(0.46, 0.80, foam_val);
        let cap = smoothstep(0.46, 0.68, wh) * smoothstep(0.10, 0.22, wgy);
        let amt = max(fs, cap * 0.72);
        let field = amt + 0.58 * (lace - 0.5);

        // 4. Warm glint lanes + rare 1px twinkles over open water (quantized, off foam).
        if (band >= 3 && field < 0.30) {
            let lf = (d_s + 1.8 * sin(wpos.x * 0.021 + 1.0) + tw * 1.6) / 32.0;
            let lane = floor(lf);
            let lpos = (lf - lane) * 32.0;
            if (abs(lpos - 3.0) < 0.55) {
                let alloc = hash21(vec2<f32>(lane, 93.0));
                let sf = (wpos.x + alloc * 40.0 + tw * 4.0) / 8.0;
                let seg = floor(sf);
                let sfr = sf - seg;
                let shh = hash21(vec2<f32>(seg, lane) + vec2<f32>(94.0, 0.0));
                if (shh > 0.58 && fract(t / 0.85 + shh * 7.0) < 0.42
                    && sfr > 0.25 && sfr < 0.75)
                {
                    b_col = glint_warm;
                }
            }
        }
        let tq7 = floor(t * 7.0);
        if (band >= 2 && field < 0.30) {
            let twp = select(px, wpx, is_world);
            let twk = hash21(twp + vec2<f32>(95.0, 31.0));
            let bl = hash21(twp + vec2<f32>(tq7 * 13.0, tq7 * 17.0) + vec2<f32>(96.0, 17.0));
            if (twk > 0.9962 && bl > 0.55) {
                b_col = spark_col;
            }
        }
        if (field < 0.30) {
            let pde_glint = sparkle_hit(px_i, view_w, view_h, qt, sparkle_thresh);
            if (pde_glint > 0.5) {
                b_col = spark_col;
            }
        }

        // 5. Foam tones (white core -> mint fringe).
        if (field > 0.44) {
            b_col = foam_mid;
        }
        if (field > 0.62) {
            b_col = foam_hi;
        }

        // 6. Swimming character: scanline reflection + broken foam ring.
        let scan_shift = round(sin(px.y * 0.42 + t * 4.4 - wpos.x * 0.04) * 1.5);
        let feet_x = round(u.char_info.x);
        let feet_y = round(u.char_info.y + u.char_anim.z * 0.35);
        let char_depth = u.char_anim.w;
        let char_swim = char_depth > 0.36;
        let char_in_water = u.char_info.z > 0.5 && u.char_anim.z < 1.5;
        let char_ry = px.y - feet_y;
        let refl_max_y = select(16.0, 9.0, char_swim);
        if (char_ry >= 1.0 && char_ry <= refl_max_y + 2.0) {
            let rx_c = (px.x - feet_x) - scan_shift;
            let half_w = select(
                mix(5.5, 3.0, char_ry / 18.0),
                mix(6.5, 4.0, char_ry / 11.0),
                char_swim);
            let in_char_refl = step(abs(rx_c), half_w) * step(1.0, char_ry) * step(char_ry, refl_max_y);
            let scan_band = step(0.0, sin(char_ry * 1.4 + t * 5.4));
            if (in_char_refl > 0.5 && scan_band > 0.5) {
                let cloak_c = srgb_rgb(52.0, 128.0, 96.0);
                let hood_c = select(srgb_rgb(156.0, 134.0, 102.0), srgb_rgb(64.0, 138.0, 128.0), char_swim);
                let c_refl = select(cloak_c, hood_c, char_ry > select(8.0, 4.5, char_swim));
                b_col = mix(b_col, c_refl, select(0.32, 0.20, char_swim));
            }
        }
        if (char_in_water) {
            let ring_rx = select(mix(5.5, 7.2, clamp(char_depth / 0.36, 0.0, 1.0)), 8.2, char_swim);
            let ring_ry = select(mix(2.6, 3.4, clamp(char_depth / 0.36, 0.0, 1.0)), 4.1, char_swim);
            let ring_cy = feet_y + select(-1.0, -3.0, char_swim);
            let dx_r = (px.x - feet_x) / ring_rx;
            let dy_r = (px.y - ring_cy) / ring_ry;
            let dist_r = sqrt(dx_r * dx_r + dy_r * dy_r);
            let pulse_r = 1.0 + 0.07 * sin(t * 4.4 + atan2(dy_r, dx_r) * 2.0);
            let ring_band = step(abs(dist_r - pulse_r), 0.14);
            let ring_gap = step(0.28, hash21(vec2<f32>(floor(px.x), floor(px.y) + floor(t * 6.0))));
            if (ring_band > 0.5 && ring_gap > 0.5) {
                b_col = select(foam_mid, foam_hi, dy_r > 0.18 || char_swim);
            }
        }
        // 6b. Broken shoreline reflections (headland cliffs, palms, boulders) across the swell.
        let shore_refl = reflect_shoreline_art(
            px_i,
            vec2<f32>(f32(view_w), f32(view_h)),
            t,
            dh_dx,
            scan_shift,
            vec3<f32>(0.86, 0.95, 1.0),
        );
        b_col = mix(b_col, shore_refl.rgb, shore_refl.a);
        b_col = sky_reflect(
            b_col,
            pos,
            depth,
            dh_dx,
            dh_dy,
            t,
            y_scale,
            vec2<f32>(f32(view_w), f32(view_h)),
        );
        // (open-world ocean uses the unified coastal+ocean branch above)
        return vec4<f32>(b_col, world_alpha);
    }

    if (is_swamp) {
        // ------------------------------------------------------------------
        // GLOAMFEN SWAMP: warm silty shoals sinking into peaty teal blackwater.
        // Layers: hue-shifted depth bands -> refracted silt -> toon ripple
        // steps -> tea-stained sky reflection -> broken tree reflections ->
        // baked duckweed/algae mats (flow_tex) -> sunlit wavelets -> character
        // reflection & scum ring -> thin shore meniscus + wake foam -> glints.
        // ------------------------------------------------------------------
        let tc = floor(t * 6.0) / 6.0;
        let qt8 = floor(t * 8.0) / 8.0;
        let foam_hi = srgb_rgb(232.0, 228.0, 176.0);   // pale sunlit froth
        let foam_mid = srgb_rgb(190.0, 190.0, 138.0);
        let crest_hi = srgb_rgb(214.0, 219.0, 144.0);  // sunlit ripple crest
        let glint_col = srgb_rgb(244.0, 240.0, 190.0);
        let shore_hi = srgb_rgb(196.0, 190.0, 128.0);
        let duck_sun = srgb_rgb(206.0, 224.0, 128.0);
        let duck_hi = srgb_rgb(170.0, 198.0, 102.0);
        let duck_mid = srgb_rgb(128.0, 162.0, 82.0);
        let duck_shad = srgb_rgb(82.0, 114.0, 64.0);
        let duck_deep = srgb_rgb(56.0, 84.0, 56.0);
        let algae_col = srgb_rgb(98.0, 128.0, 78.0);
        // Swamps are still blackwater in the open world: no ambient swell, no PDE wave
        // band wobble and no ripple steps (the fixed Swamp scene keeps its slow swell).
        let swamp_amp = select(select(0.02, ambient_amp * 0.62, ambient_on), 0.0, is_world);
        let sw = select(swell_height(wpos, t, y_scale), 0.0, is_world);
        let total_h = phys_h + sw * swamp_amp;

        // 1. Murky depth bands: silt-olive shoal -> olive -> green-teal -> teal -> blackwater.
        let contour_drift = (vnoise(wpos * 0.020 + vec2<f32>(t * 0.020, -t * 0.016)) - 0.5) * 0.030;
        let live_contour = select((sw * swamp_amp * 4.0 + phys_h * 0.85) * 0.085, 0.0, is_world)
            + contour_drift;
        let dither = select(
            select(0.0, bayer2x2_ordered(px) * 0.036, bayer_on),
            0.0,
            is_world,
        );
        let d_band = clamp(depth - live_contour + dither, 0.0, 1.0);
        var band = 0;
        band += i32(step(0.07, d_band));
        band += i32(step(0.17, d_band));
        band += i32(step(0.29, d_band));
        band += i32(step(0.46, d_band));
        band = min(band, 4);

        var water_col = select(swamp_palette(band), world_swamp_palette(band), is_world);
        if (shadow_hit > 0.5) {
            water_col = select(
                swamp_palette(min(band + 1, 4)),
                world_swamp_palette(min(band + 1, 4)),
                is_world,
            );
        }

        // 2. Shallow bed: warm sandy silt, pebbles, roots & weeds show through the two
        //    shallowest bands with murky tea-stained absorption.
        let bed = sample_water_bed(
            px_i,
            dh_dx,
            dh_dy,
            depth,
            shadow_hit,
            t,
            vec2<f32>(f32(view_w), f32(view_h)),
            vec2<f32>(1.0, 0.0),
            vec3<f32>(0.72, 0.84, 0.68),
        );
        let murk = select(0.62, 0.30, band == 0);
        let sw_fade = 1.0 - smoothstep(0.10, 0.26, depth);
        let bed_amt = select(
            clamp(bed.a * murk * sw_fade * 1.6, 0.0, 0.80),
            clamp(bed.a * murk * sw_fade * 1.35, 0.0, 0.62),
            is_world,
        );
        let sw_shoal_tint = select(swamp_palette(0), world_swamp_palette(0), is_world);
        water_col = mix(water_col, mix(bed.rgb, sw_shoal_tint, 0.30), bed_amt);

        // 3. Flat toon ripple steps from the live PDE (crisp whole-band steps).
        if (!is_world && dh_dy < -0.045 && phys_h < 0.05) {
            water_col = swamp_palette(min(band + 1, 4));
        }
        if (!is_world && phys_h < -0.11) {
            water_col = swamp_palette(min(band + 1, 4));
        }
        if (!is_world && dh_dy > 0.045 && phys_h > 0.01) {
            water_col = swamp_palette(max(band - 1, 0));
        }
        if (!is_world && dh_dy > 0.11 && phys_h > 0.06) {
            water_col = select(
                crest_hi,
                mix(swamp_palette(max(band - 1, 0)), crest_hi, 0.55),
                band <= 1,
            );
        }
        let is_crest = step(0.28, -dh_dy) + step(0.34, total_h);
        if (is_crest > 0.5 && band > 0 && !is_world) {
            water_col = select(
                mix(water_col, crest_hi, 0.55),
                crest_hi,
                band == 1 && total_h > 0.40,
            );
        }

        // 4. Real sky reflection: a tea-stained mirror over open deep water.
        if (u.sky_params.x > 0.5) {
            let pond_r = max(u.cenote_bounds.zw, vec2<f32>(1.0, 1.0));
            let rel = (pos - u.cenote_bounds.xy) / pond_r;
            let persp = u.sky_params.w;
            let se = 1.5;
            let sw_dx = select(
                (swell_height(wpos + vec2<f32>(se, 0.0), t, y_scale)
                    - swell_height(wpos - vec2<f32>(se, 0.0), t, y_scale)) / (2.0 * se),
                0.0,
                is_world,
            );
            let sw_dy = select(
                (swell_height(wpos + vec2<f32>(0.0, se), t, y_scale)
                    - swell_height(wpos - vec2<f32>(0.0, se), t, y_scale)) / (2.0 * se),
                0.0,
                is_world,
            );
            let swell_gain = select(0.0, 3.0, ambient_on);
            let tilt = u.sky_params.z;
            let slope_x = dh_dx * tilt + sw_dx * swamp_amp * swell_gain;
            let slope_z = dh_dy * tilt + sw_dy * swamp_amp * swell_gain;
            let mirror = sky_mirror_ray(rel, persp, slope_x, slope_z);
            let rc = u.sky_rot.x;
            let rs = u.sky_rot.y;
            let sky_dir_raw = mirror.xyz;
            let sky_dir = vec3<f32>(
                sky_dir_raw.x * rc - sky_dir_raw.z * rs,
                sky_dir_raw.y,
                sky_dir_raw.x * rs + sky_dir_raw.z * rc,
            );
            let sky_raw = reflected_sky(sky_dir);
            let sky_l = dot(sky_raw, vec3<f32>(0.2126, 0.7152, 0.0722));
            let sky_tinted = mix(sky_raw, vec3<f32>(sky_l) * vec3<f32>(0.82, 1.0, 0.86), 0.45)
                * vec3<f32>(0.86, 0.96, 0.90);
            let fresnel = 0.06 + 0.94 * pow(1.0 - mirror.w, 5.0);
            let refl_amt = clamp(
                u.sky_params.y * (0.30 + fresnel * 2.1) * smoothstep(0.09, 0.38, depth),
                0.0,
                0.66,
            );
            water_col = mix(water_col, sky_tinted, refl_amt);
        }
        if (is_world) {
            water_col = world_depth_grade(water_col, depth);
        }
        // 4b. Open-world subtle jade-olive caustic glints in the shallowest silt.
        if (is_world && caustics_strength > 0.01 && depth < 0.22 && shadow_hit < 0.5) {
            let wc = world_caustic(wpos, t * 0.6, 5.3, y_scale);
            let c_fade = (1.0 - smoothstep(0.10, 0.22, depth)) * smoothstep(0.02, 0.06, depth);
            let c_amt = c_fade * clamp(caustics_strength, 0.0, 1.0);
            if (wc.y > 0.14 && c_amt > 0.01) {
                let c_col = mix(world_swamp_palette(max(band - 1, 0)), srgb_rgb(138.0, 188.0, 142.0), 0.35);
                water_col = mix(water_col, c_col, clamp(wc.y * 0.34 * c_amt, 0.0, 0.34));
            }
        }

        // 5. Broken scanline reflections of cypress/willow/snag & mossy rocks, tinted green-teal.
        let scan_shift = round(sin(px.y * 0.42 + t * 3.6) * 1.5);
        let shore_refl = reflect_shoreline_art(
            px_i,
            vec2<f32>(f32(view_w), f32(view_h)),
            t,
            dh_dx,
            scan_shift,
            vec3<f32>(0.66, 0.80, 0.68),
        );
        water_col = mix(
            water_col,
            shore_refl.rgb,
            shore_refl.a * smoothstep(0.05, 0.16, depth) * 0.90,
        );

        // 6. Baked duckweed / algae mats from `flow_tex` (R=density, G=highlight, B=algae).
        let v_off = vec2<i32>(i32(round(dh_dx * 1.2)), i32(round(dh_dy * 1.2)));
        let v_px = clamp(px_i + v_off, vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1));
        let veg = textureLoad(flow_tex, v_px, 0);
        var on_scum = 0.0;
        if (veg.b > 0.24) {
            let alg_amt = select(0.20, 0.40, veg.b > 0.55);
            water_col = mix(water_col, algae_col, alg_amt);
        }
        if (veg.r > 0.22) {
            let v_world = vec2<f32>(v_px) + u.world_origin.xy;
            let spk = hash21(v_world);
            let cell = floor(v_world * 0.5);
            let cell2 = hash21(cell + vec2<f32>(3.1, 7.7));
            if (veg.r > 0.30) {
                var dcol = duck_shad;
                if (veg.r > 0.78) {
                    dcol = duck_hi;
                } else if (veg.r > 0.52) {
                    dcol = duck_mid;
                } else if (veg.r > 0.40) {
                    dcol = duck_shad;
                } else {
                    dcol = duck_deep;
                }
                if (veg.g > 0.66 && cell2 > 0.30) {
                    dcol = duck_hi;
                }
                if (veg.g > 0.84 && cell2 > 0.42) {
                    dcol = duck_sun;
                }
                if (cell2 < 0.10 && veg.r < 0.70) {
                    // tiny open-water pinhole inside the mat
                } else {
                    if (cell2 > 0.96) {
                        dcol = duck_sun;
                    } else if (cell2 > 0.90 && veg.r > 0.45) {
                        dcol = duck_hi;
                    }
                    water_col = dcol;
                    on_scum = 1.0;
                }
            } else if (spk > 0.35) {
                // Stray fringe specks drifting around the mats.
                water_col = select(duck_shad, duck_mid, spk > 0.62);
                on_scum = 1.0;
            }
        }

        // 7. Slow sunlit wavelets drifting across open water (skip under mats/shadow).
        if (on_scum < 0.5 && shadow_hit < 0.5 && band >= 1 && !is_world) {
            let dens1 = select(0.16, 0.26, band >= 2);
            let r1 = wave_ribbon(wpos, t, 1.37, 10.0, 4.2, dens1);
            let r2 = wave_ribbon(wpos, t, 2.91, 14.0, 2.8, dens1 * 0.8);
            if (max(r1, r2) > 0.5) {
                water_col = select(crest_hi, duck_sun, band <= 1 && r1 > 0.5);
                let tip = hash21(
                    vec2<f32>(floor(wpx.x / 2.0), floor(wpx.y / 2.0))
                        + vec2<f32>(qt8 * 1.31, qt8 * 0.73),
                );
                if (tip > 0.986) {
                    water_col = glint_col;
                }
            }
        }

        // 8. Character reflection + crisp broken waterline ring in scum tones.
        let feet_x = round(u.char_info.x);
        let feet_y = round(u.char_info.y + u.char_anim.z * 0.35);
        let char_depth = u.char_anim.w;
        let char_swim = char_depth > 0.36;
        let char_in_water = u.char_info.z > 0.5 && u.char_anim.z < 1.5;
        let rel_y = px.y - feet_y;
        let refl_max_y = select(16.0, 9.0, char_swim);
        if (rel_y >= 1.0 && rel_y <= refl_max_y + 2.0) {
            let rx_c = (px.x - feet_x) - scan_shift;
            let half_w = select(
                mix(5.5, 3.0, rel_y / 18.0),
                mix(6.5, 4.0, rel_y / 11.0),
                char_swim,
            );
            let in_char_refl = step(abs(rx_c), half_w) * step(1.0, rel_y) * step(rel_y, refl_max_y);
            let scan_band = step(0.0, sin(rel_y * 1.4 + t * 4.6));
            if (in_char_refl > 0.5 && scan_band > 0.5) {
                let mire_tint = vec3<f32>(0.74, 0.84, 0.68);
                let cloak_c = srgb_rgb(52.0, 128.0, 96.0) * mire_tint;
                let hood_c = select(
                    srgb_rgb(156.0, 134.0, 102.0),
                    srgb_rgb(64.0, 138.0, 128.0),
                    char_swim,
                ) * mire_tint;
                let c_refl = select(cloak_c, hood_c, rel_y > select(8.0, 4.5, char_swim));
                water_col = mix(water_col, c_refl, select(0.34, 0.20, char_swim));
            }
        }
        if (char_in_water) {
            let ring_rx = select(mix(5.5, 7.2, clamp(char_depth / 0.36, 0.0, 1.0)), 8.2, char_swim);
            let ring_ry = select(mix(2.6, 3.4, clamp(char_depth / 0.36, 0.0, 1.0)), 4.1, char_swim);
            let ring_cy = feet_y + select(-1.0, -3.0, char_swim);
            let dx_r = (px.x - feet_x) / ring_rx;
            let dy_r = (px.y - ring_cy) / ring_ry;
            let dist_r = sqrt(dx_r * dx_r + dy_r * dy_r);
            let pulse_r = 1.0 + 0.07 * sin(t * 4.4 + atan2(dy_r, dx_r) * 2.0);
            let ring_band = step(abs(dist_r - pulse_r), 0.14);
            let ring_gap = step(0.28, hash21(vec2<f32>(floor(px.x), floor(px.y) + floor(t * 6.0))));
            if (ring_band > 0.5 && ring_gap > 0.5) {
                water_col = select(crest_hi, foam_hi, dy_r > 0.18 || char_swim);
            }
        }

        // 9. Thin, slow shoreline meniscus + live-PDE wake/splash foam (no broad pale ring).
        let shore_angle = atan2(pos.y - u.cenote_bounds.y, pos.x - u.cenote_bounds.x);
        let shore_phase = t * 1.05 + select(shore_angle * 2.0, 0.0, is_world)
            + vnoise(wpos * 0.055) * 5.2;
        let surge = 0.5 + 0.5 * sin(shore_phase);
        let wave_surge = select(min(max(phys_h, 0.0), 0.8) * 0.010, 0.0, is_world);
        let reach = shore_foam_base * (0.26 + 0.14 * surge) + wave_surge;
        let sw_shore_d = select(depth, depth_raw, is_world);
        let main_rim = step(sw_shore_d, reach)
            * select(1.0, step(0.34, beach_lace(world_lace_px(wpx), floor(t * 8.0) / 8.0)), is_world);
        let lace_cell = floor(select(px, wpx, is_world) * 0.5) + vec2<f32>(floor(t * 2.0), 0.0);
        let lace = step(0.56, surge) * step(sw_shore_d, reach * 1.25) * step(0.62, hash21(lace_cell));
        let ripple_foam = step(select(crest_thresh, crest_thresh + 0.34, is_world), foam_val);
        if (main_rim > 0.5) {
            water_col = select(shore_hi, foam_mid, surge > 0.63);
        } else if (lace > 0.5) {
            water_col = shore_hi;
        }
        if (ripple_foam > 0.5) {
            water_col = select(foam_mid, foam_hi, foam_val > crest_thresh + 0.15);
        }

        // 10. Rare bright sun glints on clean open water.
        if (main_rim < 0.5 && lace < 0.5 && ripple_foam < 0.5 && on_scum < 0.5
            && shadow_hit < 0.5 && band >= 1 && depth < 0.62)
        {
            let gp = hash21(vec2<f32>(floor(wpx.x / 2.0), wpx.y) + vec2<f32>(tc * 2.13, tc * 4.37));
            if (gp > 0.9968) {
                water_col = glint_col;
            }
        }
        // Subtle grounded contact shadow beneath broad floating lily pads.
        if (on_scum < 0.5 && ripple_foam < 0.5 && lily_pad_shadow(px_i, view_w, view_h) > 0.5) {
            water_col = water_col * 0.74;
        }
        return vec4<f32>(water_col, world_alpha);
    }

    // Lakes / ponds / cenotes are calm in the open world: no ocean swell and no PDE wave
    // band wobble (the fixed Pond/Cenote scenes keep their ambient swell).
    let sw_amp = select(select(0.02, ambient_amp, ambient_on), 0.0, is_world);
    let sw = select(swell_height(wpos, t, y_scale), 0.0, is_world);
    let total_h = phys_h + sw * sw_amp;

    // Living depth contour: ambient swell + live PDE wave height push band boundaries around,
    // and a slow low-frequency drift keeps the deep cenote edge breathing organically.
    let contour_drift = (vnoise(wpos * 0.022 + vec2<f32>(t * 0.03, -t * 0.025)) - 0.5) * 0.028;
    let live_contour = select((sw * sw_amp * 4.5 + phys_h * 0.85) * 0.095, 0.0, is_world)
        + contour_drift;
    let dither = select(
        select(0.0, bayer2x2_ordered(px) * 0.048, bayer_on),
        0.0,
        is_world,
    );
    let d_band = clamp(depth - live_contour + dither, 0.0, 1.0);

    var band = 0;
    band += i32(step(0.16, d_band));
    band += i32(step(0.35, d_band));
    band += i32(step(0.56, d_band));
    band += i32(step(0.77, d_band));

    let r_n = textureLoad(meta_tex, clamp(px_i + vec2<i32>(0, -1), vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1)), 0).g;
    let r_s = textureLoad(meta_tex, clamp(px_i + vec2<i32>(0,  1), vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1)), 0).g;
    let r_w = textureLoad(meta_tex, clamp(px_i + vec2<i32>(-1, 0), vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1)), 0).g;
    let r_e = textureLoad(meta_tex, clamp(px_i + vec2<i32>( 1, 0), vec2<i32>(0), vec2<i32>(view_w - 1, view_h - 1)), 0).g;
    let shelf_slope = max(abs(r_e - r_w), abs(r_s - r_n));
    let on_ledge = select(
        step(0.032, shelf_slope) * step(0.24, depth) * step(depth, 0.65),
        0.0,
        is_world,
    );

    var is_caustic = 0.0;
    var wc = vec2<f32>(0.0, 0.0);
    if (caustics_strength > 0.01 && shadow_hit < 0.5) {
        if (is_world) {
            if (depth < 0.44) {
                let c_shift = vec2<f32>(round(dh_dx * 2.0), round(dh_dy * 2.0));
                wc = world_caustic(wpos + c_shift, t, 1.3, y_scale);
            }
        } else if (depth < 0.35) {
            let c_shift = vec2<f32>(round(dh_dx * 2.0), round(dh_dy * 2.0));
            let c_uv = vec2<f32>((wpos.x + c_shift.x) * 0.048, ((wpos.y + c_shift.y) / y_scale) * 0.048);
            let v1 = voronoi_caustic(c_uv + vec2<f32>(t * 0.14, -t * 0.08), t * 1.1);
            let v2 = voronoi_caustic(c_uv * 1.38 + vec2<f32>(-t * 0.10, t * 0.12) + 3.1, t * 0.9);
            let edge_v = min(v1, v2);
            is_caustic = step(edge_v, 0.08) * (1.0 - step(0.35, depth)) * step(0.04, depth) * (1.0 - shadow_hit);
        }
    }

    var water_col = depth_palette(band);
    if (shadow_hit > 0.5 || on_ledge > 0.5) {
        water_col = depth_palette(min(band + 1, 4));
    }
    // Sky mirror sits on the base water body only: bed, caustics, kelp, ribbons, reflections
    // and shore foam are layered on top so the mirror stays a deep-water effect.
    if (u.sky_params.x > 0.5) {
        water_col = sky_reflect(
            water_col,
            pos,
            depth,
            dh_dx,
            dh_dy,
            t,
            y_scale,
            vec2<f32>(f32(view_w), f32(view_h)),
        );
    }
    if (is_world) {
        water_col = world_depth_grade(water_col, depth);
    }

    // 3. Refracted / absorbed underwater bed (sand ripples, pebbles, stones, weeds).
    let bed = sample_water_bed(
        px_i,
        dh_dx,
        dh_dy,
        depth,
        shadow_hit,
        t,
        vec2<f32>(f32(view_w), f32(view_h)),
        vec2<f32>(1.0, 0.0),
        vec3<f32>(0.52, 0.86, 0.92),
    );
    let bed_amt = bed.a;
    water_col = mix(water_col, bed.rgb, bed_amt);

    // 4. Depth-stepped caustic light-net: crisp +1 palette lift with soft sunlit knots.
    if (is_world) {
        let c_fade = (1.0 - smoothstep(0.24, 0.44, depth)) * smoothstep(0.02, 0.06, depth);
        let c_amt = c_fade * clamp(caustics_strength, 0.0, 1.0);
        if (wc.y > 0.10 && c_amt > 0.01) {
            let c_water = select(depth_palette(max(band - 1, 0)), color_crest_hi, band == 0);
            water_col = mix(water_col, c_water, clamp(wc.y * 0.66 * c_amt, 0.0, 0.66));
        }
        if (wc.x > 0.18 && c_amt > 0.01) {
            let hi_c = mix(depth_palette(0), color_crest_hi, 0.60);
            water_col = mix(water_col, hi_c, clamp(wc.x * 0.56 * c_amt, 0.0, 0.56));
        }
    } else if (is_caustic > 0.5) {
        let c_water = select(depth_palette(max(band - 1, 0)), color_crest_hi, band == 0);
        let c_bed = bed.rgb * 0.52 + color_crest_hi * 0.58;
        water_col = mix(water_col, mix(c_water, c_bed, clamp(bed_amt * 1.4, 0.0, 1.0)), 0.92);
    }

    // Procedural two-tone swaying submerged flora driven by live `meta_tex` depth & `flow_params.w`
    // (emerald kelp plumes in Cenote; softer olive-emerald hornwort / pondweed tufts in Pond).
    if (is_cenote) {
        let k_px = px + vec2<f32>(round(dh_dx * 1.5), round(dh_dy * 1.5));
        let kelp = procedural_swaying_tufts(
            k_px, t, 34.0, 26.0, 0.30, 4, 19.0,
            0.12, 0.46, 1.0, false, 7.3 + u.flow_params.w * 0.13, view_w, view_h,
        );
        if (kelp.x > 0.5 && band <= 2) {
            let warm_tint = hash21(floor(k_px / 34.0) + vec2<f32>(3.1, 9.7)) > 0.72;
            let k_lo = select(srgb_rgb(24.0, 98.0, 90.0), srgb_rgb(16.0, 72.0, 78.0), band == 2);
            let k_mid = select(srgb_rgb(44.0, 146.0, 114.0), srgb_rgb(26.0, 108.0, 98.0), band == 2);
            let k_hi = select(
                select(srgb_rgb(92.0, 192.0, 134.0), srgb_rgb(56.0, 146.0, 118.0), band == 2),
                srgb_rgb(198.0, 138.0, 142.0),
                warm_tint && band <= 1,
            );
            water_col = select(select(k_lo, k_mid, kelp.y > 0.34), k_hi, kelp.y > 0.72);
        }
    } else if (is_pond) {
        let p_px = px + vec2<f32>(round(dh_dx * 1.2), round(dh_dy * 1.2));
        let pw = procedural_swaying_tufts(
            p_px, t * 0.8, 32.0, 24.0, 0.28, 3, 13.0,
            0.08, 0.36, 1.0, false, 43.1 + u.flow_params.w * 0.23, view_w, view_h,
        );
        if (pw.x > 0.5 && band <= 2) {
            let p_lo = select(srgb_rgb(30.0, 96.0, 82.0), srgb_rgb(20.0, 72.0, 72.0), band == 2);
            let p_mid = select(srgb_rgb(56.0, 144.0, 98.0), srgb_rgb(34.0, 106.0, 88.0), band == 2);
            let p_hi = select(srgb_rgb(108.0, 188.0, 118.0), srgb_rgb(66.0, 144.0, 108.0), band == 2);
            water_col = mix(water_col, select(select(p_lo, p_mid, pw.y > 0.34), p_hi, pw.y > 0.72), 0.82);
        }
    }

    // Shoreline & object mirror (Pond / Cenote): baked trees, rocks, cliffs and bank grass
    // across the shore row are reflected in the deep water as well as the shallows.
    let scan_shift = round(sin(px.y * 0.4 + t * 4.0) * 1.5);
    let shore_refl = reflect_shoreline_art(
        px_i,
        vec2<f32>(f32(view_w), f32(view_h)),
        t,
        dh_dx,
        scan_shift,
        vec3<f32>(0.88, 0.96, 0.92),
    );
    water_col = mix(water_col, shore_refl.rgb, shore_refl.a);

    // Fish are now simulated with boids schooling, fleeing, and live ripples in src/waterflock.rs!

    let feet_x = round(u.char_info.x);
    let feet_y = round(u.char_info.y + u.char_anim.z * 0.35);
    let char_depth = u.char_anim.w;
    let char_swim = char_depth > 0.36;
    let char_in_water = u.char_info.z > 0.5 && u.char_anim.z < 1.5;
    let rel_y = px.y - feet_y;
    let refl_max_y = select(16.0, 9.0, char_swim);
    if (rel_y >= 1.0 && rel_y <= refl_max_y + 2.0) {
        let rx_c = (px.x - feet_x) - scan_shift;
        let half_w = select(
            mix(5.5, 3.0, rel_y / 18.0),
            mix(6.5, 4.0, rel_y / 11.0),
            char_swim,
        );
        let in_char_refl = step(abs(rx_c), half_w) * step(1.0, rel_y) * step(rel_y, refl_max_y);
        let scan_band = step(0.0, sin(rel_y * 1.4 + t * 5.0));
        if (in_char_refl > 0.5 && scan_band > 0.5) {
            let cloak_c = srgb_rgb(52.0, 128.0, 96.0);
            let hood_c = select(srgb_rgb(156.0, 134.0, 102.0), srgb_rgb(64.0, 138.0, 128.0), char_swim);
            let c_refl = select(cloak_c, hood_c, rel_y > select(8.0, 4.5, char_swim));
            water_col = mix(water_col, c_refl, select(0.36, 0.20, char_swim));
        }
    }
    // Crisp 1px broken waterline ring anchoring the wading/swimming character
    if (char_in_water) {
        let ring_rx = select(mix(5.5, 7.2, clamp(char_depth / 0.36, 0.0, 1.0)), 8.2, char_swim);
        let ring_ry = select(mix(2.6, 3.4, clamp(char_depth / 0.36, 0.0, 1.0)), 4.1, char_swim);
        let ring_cy = feet_y + select(-1.0, -3.0, char_swim);
        let dx_r = (px.x - feet_x) / ring_rx;
        let dy_r = (px.y - ring_cy) / ring_ry;
        let dist_r = sqrt(dx_r * dx_r + dy_r * dy_r);
        let pulse_r = 1.0 + 0.07 * sin(t * 4.4 + atan2(dy_r, dx_r) * 2.0);
        let ring_band = step(abs(dist_r - pulse_r), 0.14);
        let ring_gap = step(0.28, hash21(vec2<f32>(floor(px.x), floor(px.y) + floor(t * 6.0))));
        if (ring_band > 0.5 && ring_gap > 0.5) {
            water_col = select(color_crest_hi, color_foam, dy_r > 0.18 || char_swim);
        }
    }

    // --- Drifting pixel-art surface wave ribbons (keeps mid/deep water visibly alive) ---
    if (band >= 2 && !is_world) {
        let rich_band = band == 2 || band == 3;
        let dens1 = select(0.42, 0.54, rich_band);
        let dens2 = select(0.28, 0.38, rich_band);
        let r1 = wave_ribbon(wpos, t, 1.37, 9.0, 6.5, dens1);
        let r2 = wave_ribbon(wpos, t, 2.91, 13.0, 4.5, dens2);
        let ribbon = max(r1, r2) * (1.0 - shadow_hit);
        if (ribbon > 0.5) {
            water_col = depth_palette(band - 1);
            // 8 FPS glint on the leading tip of a few ribbons
            let tip = hash21(
                vec2<f32>(floor(wpx.x / 2.0), floor(wpx.y / 2.0))
                    + vec2<f32>(qt * 1.31, qt * 0.73),
            );
            if (tip > 0.982) {
                water_col = color_sparkle;
            }
        }
    }

    let is_crest = step(0.28, -dh_dy) + step(0.32, total_h);
    if (is_crest > 0.5 && band > 0 && !is_world) {
        let crest_c = select(depth_palette(max(band - 1, 0)), color_crest_hi, band == 1 && total_h > 0.42);
        water_col = wave_step_color(water_col, crest_c, bed_amt, vec3<f32>(1.16, 1.12, 1.02), 0.85);
    }

    // --- Breathing, broken pixel-art shoreline foam (expand/contract edge animation) ---
    let shore_angle = atan2(pos.y - u.cenote_bounds.y, pos.x - u.cenote_bounds.x);
    let shore_phase = t * 1.65 + select(shore_angle * 2.0, 0.0, is_world)
        + vnoise(wpos * 0.055) * 5.2;
    let surge = 0.5 + 0.5 * sin(shore_phase);
    let wave_surge = select(min(max(phys_h, 0.0), 0.8) * 0.014, 0.0, is_world);
    let reach = shore_foam_base * (0.57 + 0.24 * surge) + wave_surge;
    let p_shore_d = select(depth, depth_raw, is_world);
    let main_rim = step(p_shore_d, reach)
        * select(1.0, step(0.34, beach_lace(world_lace_px(wpx), floor(t * 8.0) / 8.0)), is_world);
    // Lace fringe of sparse 1px chunks just outside the main foam rim during each surge
    let lace_gate = step(0.48, surge);
    let lace_cell = floor(select(px, wpx, is_world) * 0.5) + vec2<f32>(floor(t * 2.6), 0.0);
    let lace = lace_gate * step(0.38, hash21(lace_cell)) * step(p_shore_d, reach * 1.18);
    // Receding surge leaves crisp detached foam dots behind
    let recede = step(cos(shore_phase), 0.0);
    let dots_phase = floor(t * 3.0);
    let dots = recede * step(p_shore_d, reach * 1.40)
        * step(0.64, hash21(select(px, wpx, is_world) + vec2<f32>(dots_phase * 1.7, dots_phase * 0.6)));
    let shore_foam = max(max(main_rim, lace * (1.0 - main_rim)), dots * (1.0 - main_rim));

    // Live foam (splashes, wakes, waterfall foot): lacy toon foam in the same language as
    // the beach breakers — white core with a mint fringe, carved by the shared lace field
    // so the plunge pool boils in broken patches instead of a flat white blob.
    let foam_lace = smoothstep(0.36, 0.64, beach_lace(select(px, world_lace_px(wpx), is_world), floor(t * 8.0) / 8.0));
    let p_crest_t = select(crest_thresh, crest_thresh + 0.26, is_world);
    let foam_amt = smoothstep(p_crest_t, p_crest_t + 0.30, foam_val);
    let foam_field = foam_amt * (0.22 + 0.95 * foam_lace);
    let ripple_foam = select(0.0, 1.0, foam_field > 0.42);
    let any_foam = max(shore_foam, ripple_foam);
    if (any_foam > 0.5) {
        water_col = color_foam;
        if (ripple_foam > 0.5 && foam_field < 0.60) {
            water_col = color_crest_hi;
        }
    }

    if (any_foam < 0.5 && !is_world) {
        let c_hit = sparkle_hit(px_i, view_w, view_h, qt, sparkle_thresh);
        let l_hit = step(1.5, sparkle_hit(px_i + vec2<i32>(-1, 0), view_w, view_h, qt, sparkle_thresh));
        let r_hit = step(1.5, sparkle_hit(px_i + vec2<i32>( 1, 0), view_w, view_h, qt, sparkle_thresh));
        let u_hit = step(1.5, sparkle_hit(px_i + vec2<i32>(0, -1), view_w, view_h, qt, sparkle_thresh));
        let d_hit = step(1.5, sparkle_hit(px_i + vec2<i32>(0,  1), view_w, view_h, qt, sparkle_thresh));
        if (c_hit > 0.5 || l_hit > 0.5 || r_hit > 0.5 || u_hit > 0.5 || d_hit > 0.5) {
            water_col = color_sparkle;
        }
    }

    // Cenote plunge churn: a froth apron born exactly where the fall lands. The pool surface
    // under the cascade is whipped into a wide ragged band of lacy foam (white core + mint
    // fringe, carved by the shared beach_lace field like every other foam) that swells and
    // shrinks on each surge — strongest directly under the falling column.
    if (is_cenote && !is_world) {
        let wf_lx = pos.x - u.waterfall.x;
        let wf_ly = pos.y - (u.waterfall.z + 2.6);
        let swell = 0.5 + 0.5 * sin(t * 2.1 + wf_lx * 0.06);
        let wf_rx = u.waterfall.w + 8.0 + 2.5 * swell;
        let wf_ry = 5.0 + 1.7 * swell;
        let wf_nd = vnoise(pos * 0.14 + vec2<f32>(0.0, -t * 1.6)) - 0.5;
        let wf_wob = 0.7 * sin(wf_lx * 0.32 + t * 3.2);
        let wf_dy = wf_ly - wf_wob;
        let wf_r = sqrt((wf_lx / wf_rx) * (wf_lx / wf_rx) + (wf_dy / wf_ry) * (wf_dy / wf_ry))
            + wf_nd * 0.55;
        let wf_core = 1.0 - smoothstep(0.32, 1.02, wf_r);
        let wf_arc = 1.0 - smoothstep(0.0, u.waterfall.w * 1.15, abs(wf_lx));
        let wf_src = wf_core * (0.55 + 0.45 * wf_arc)
            * (0.86 + 0.14 * sin(t * 6.0 + wf_lx * 0.08));
        let wf_lace_raw = beach_lace(px, floor(t * 8.0) / 8.0);
        let wf_lace = smoothstep(0.34, 0.62, wf_lace_raw);
        let wf_f = wf_src * (0.24 + 0.98 * wf_lace);
        if (wf_f > 0.42) {
            water_col = color_crest_hi;
        }
        if (wf_f > 0.60) {
            water_col = color_foam;
        }
        // Loose lacy froth specks thrown just outside the apron edge.
        if (wf_f <= 0.42 && wf_r < 1.34 && wf_lace_raw > 0.63) {
            water_col = color_crest_hi;
        }
    }

    // Subtle grounded contact shadow beneath broad floating lily pads (Cenote & Pond).
    if ((is_cenote || is_pond) && lily_pad_shadow(px_i, view_w, view_h) > 0.5) {
        water_col = water_col * 0.72;
    }

    return vec4<f32>(water_col, world_alpha);
}
