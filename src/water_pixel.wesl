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
    // (char_x, char_y, char_in_water, char_facing)
    char_info: vec4<f32>,
    // (bob_px, walk_phase, jump_height, char_wade_depth)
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

// ---- Mirrored from `sky_pass.wesl` (keep in sync): pixel sky + 2D pixel cloud layer ----
const SKY_TAU: f32 = 6.2831853;
const SKY_PI: f32 = 3.14159265;
const CLOUD_ALTITUDE: f32 = 64.0;
const CLOUD_TILE: f32 = 22.0;
const CLOUD_SPRITE_FRAC: f32 = 0.82;
const CLOUD_VARIANTS: f32 = 6.0;

fn sky_hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.x + p3.y) * p3.z);
}

fn sky_cloud_at(wx: f32, wz: f32, t: f32, coverage: f32, wind: vec2<f32>) -> vec4<f32> {
    let q = vec2<f32>(wx, wz) + wind * t;
    let cell = floor(q / CLOUD_TILE);
    let occupied = step(
        1.0 - clamp(coverage, 0.0, 1.0) * 0.92,
        sky_hash21(cell + vec2<f32>(0.37, 0.11)),
    );
    if (occupied < 0.5) {
        return vec4<f32>(0.0);
    }
    let variant = i32(floor(sky_hash21(cell + vec2<f32>(7.1, 3.3)) * CLOUD_VARIANTS)) % 6;
    let local = q - cell * CLOUD_TILE;
    let su = ((local.x / CLOUD_TILE) - 0.5) / CLOUD_SPRITE_FRAC + 0.5;
    let sv = ((local.y / CLOUD_TILE) - 0.5) / CLOUD_SPRITE_FRAC + 0.5;
    if (su < 0.0 || su >= 1.0 || sv < 0.0 || sv >= 1.0) {
        return vec4<f32>(0.0);
    }
    let atlas_uv = vec2<f32>((f32(variant) + su) / CLOUD_VARIANTS, sv);
    // Explicit LOD 0 with a nearest-filtered atlas keeps every cloud pixel crisp.
    let c = textureSampleLevel(cloud_tex, cloud_sampler, atlas_uv, 0.0);
    return vec4<f32>(c.rgb, step(0.5, c.a));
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

    // Below the horizon: two flat muted ground-reflection tones.
    if (y < 0.0) {
        let g1 = srgb_rgb(30.0, 56.0, 52.0) * day + srgb_rgb(38.0, 34.0, 54.0) * tw
            + srgb_rgb(8.0, 14.0, 22.0) * night;
        let g2 = srgb_rgb(20.0, 40.0, 38.0) * day + srgb_rgb(26.0, 24.0, 40.0) * tw
            + srgb_rgb(4.0, 8.0, 14.0) * night;
        if (y < -0.16) {
            return g2;
        }
        return g1;
    }

    // ---- Banded pixel-art sky: 7 flat palette steps from horizon to zenith ----
    var band = i32(floor(y * 7.0));
    if (band > 6) {
        band = 6;
    }
    let yc = (f32(band) + 0.5) / 7.0;
    let d_h = srgb_rgb(196.0, 226.0, 248.0);
    let d_m = srgb_rgb(126.0, 180.0, 242.0);
    let d_z = srgb_rgb(58.0, 112.0, 208.0);
    let t_h = srgb_rgb(255.0, 176.0, 112.0);
    let t_m = srgb_rgb(146.0, 104.0, 146.0);
    let t_z = srgb_rgb(46.0, 56.0, 118.0);
    let n_h = srgb_rgb(22.0, 34.0, 68.0);
    let n_m = srgb_rgb(10.0, 18.0, 44.0);
    let n_z = srgb_rgb(4.0, 8.0, 22.0);
    var col = mix(d_h, d_m, smoothstep(0.0, 0.42, yc));
    col = mix(col, d_z, smoothstep(0.38, 0.95, yc));
    var c_tw = mix(t_h, t_m, smoothstep(0.0, 0.42, yc));
    c_tw = mix(c_tw, t_z, smoothstep(0.38, 0.95, yc));
    var c_nt = mix(n_h, n_m, smoothstep(0.0, 0.42, yc));
    c_nt = mix(c_nt, n_z, smoothstep(0.38, 0.95, yc));
    col = col * day + c_tw * tw + c_nt * night;

    // Stepped directional glow around the sun/moon azimuth (hard palette thresholds).
    let sun_cos = max(dot(dir, sun), 0.0);
    let moon_cos = max(dot(dir, moon), 0.0);
    if (tw > 0.05) {
        if (sun_cos > 0.90) {
            col = col * (1.0 - 0.35 * tw) + srgb_rgb(255.0, 196.0, 128.0) * (0.35 * tw);
        }
        if (sun_cos > 0.975) {
            col = col * (1.0 - 0.55 * tw) + srgb_rgb(255.0, 226.0, 160.0) * (0.55 * tw);
        }
    }
    if (day > 0.05) {
        if (sun_cos > 0.93) {
            col = col * (1.0 - 0.22 * day) + srgb_rgb(222.0, 236.0, 252.0) * (0.22 * day);
        }
        if (sun_cos > 0.985) {
            col = col * (1.0 - 0.30 * day) + srgb_rgb(255.0, 244.0, 216.0) * (0.30 * day);
        }
    }
    if (night > 0.05) {
        if (moon_cos > 0.90) {
            col += srgb_rgb(96.0, 118.0, 176.0) * (0.30 * night);
        }
        if (moon_cos > 0.975) {
            col += srgb_rgb(150.0, 172.0, 226.0) * (0.35 * night);
        }
    }

    // ---- Stars: crisp point pixels on an (azimuth, elevation) cell grid ----
    if (night > 0.01) {
        let azn = atan2(dir.x, -dir.z);
        let eln = asin(clamp(dir.y, -1.0, 1.0));
        let sc3 = vec2<f32>(azn, eln) * 34.0;
        let sc = floor(sc3);
        let sf = fract(sc3) - vec2<f32>(0.5);
        let present = step(0.925, sky_hash21(sc + vec2<f32>(0.37, 0.11)));
        let off = (vec2<f32>(
            sky_hash21(sc + vec2<f32>(7.1, 3.3)),
            sky_hash21(sc + vec2<f32>(13.7, 5.9)),
        ) - vec2<f32>(0.5)) * 0.62;
        let dist = length(sf - off);
        let twinkle = 0.68
            + 0.32 * sin(t * (1.2 + sky_hash21(sc + vec2<f32>(4.4, 8.8)) * 2.6)
                + sky_hash21(sc + vec2<f32>(9.2, 1.4)) * 40.0);
        let star = present * step(dist, 0.085)
            * (0.80 + 2.1 * sky_hash21(sc + vec2<f32>(2.7, 6.1))) * twinkle;
        col += vec3<f32>(0.88, 0.92, 1.0) * (star * night * step(0.03, y) * 2.4);
    }

    // ---- Pixel sun: small hard-stepped disc (0.37 deg) + 2 tight halo steps ----
    if (sun_vis > 0.01) {
        let s_ang = acos(clamp(dot(dir, sun), -1.0, 1.0));
        if (s_ang < 0.026) {
            col = col * (1.0 - 0.22 * sun_vis) + srgb_rgb(255.0, 228.0, 166.0) * (0.22 * sun_vis);
        }
        if (s_ang < 0.013) {
            col = col * (1.0 - 0.50 * sun_vis) + srgb_rgb(255.0, 238.0, 190.0) * (0.50 * sun_vis);
        }
        if (s_ang < 0.0065) {
            col = srgb_rgb(255.0, 248.0, 216.0) * (2.0 * sun_vis) + col * (1.0 - sun_vis);
        }
    }

    // ---- Pixel moon: small hard disc (0.66 deg) with 2-tone crater pixels + 2 halo steps ----
    if (moon_vis > 0.01) {
        let m_ang = acos(clamp(dot(dir, moon), -1.0, 1.0));
        if (m_ang < 0.040) {
            col += srgb_rgb(96.0, 118.0, 176.0) * (0.18 * moon_vis);
        }
        if (m_ang < 0.022) {
            col = col * (1.0 - 0.35 * moon_vis) + srgb_rgb(140.0, 160.0, 206.0) * (0.35 * moon_vis);
        }
        if (m_ang < 0.0115) {
            let up_axis = select(
                vec3<f32>(0.0, 1.0, 0.0),
                vec3<f32>(1.0, 0.0, 0.0),
                abs(moon.y) > 0.99,
            );
            let mU = normalize(cross(up_axis, moon));
            let mV = cross(moon, mU);
            let rel = dir - moon * dot(dir, moon);
            let mq = vec2<f32>(dot(rel, mU), dot(rel, mV));
            let crater = sky_hash21(floor(mq / 0.0030) + vec2<f32>(3.7, 8.1));
            var mc = srgb_rgb(236.0, 240.0, 255.0) * 1.8;
            if (crater > 0.62) {
                mc = srgb_rgb(170.0, 180.0, 214.0) * 1.3;
            }
            col = mc * moon_vis + col * (1.0 - moon_vis);
        }
    }

    // ---- 2D pixel-art cloud layer: project the view ray onto the cloud plane and sample the
    //      drifting cloud-sprite atlas. Clouds cover sun / moon / stars behind them. ----
    if (y > 0.09) {
        let cp = dir.xz * (CLOUD_ALTITUDE / y);
        let cc = sky_cloud_at(cp.x, cp.y, t, coverage, wind);
        if (cc.a > 0.5) {
            // The atlas holds day-white clouds; tint them through golden hour / night.
            let tint = vec3<f32>(
                day + tw * 1.04 + night * 0.20,
                day + tw * 0.76 + night * 0.26,
                day + tw * 0.66 + night * 0.44,
            );
            return cc.rgb * tint;
        }
    }

    return col;
}

// Evaluate the pixel-art sky (banded sky, sphere sun/moon/stars, 2D pixel cloud sprites)
// exactly along a reflected ray so water reflections stay crisp at the virtual pixel resolution.
fn reflected_sky(dir_in: vec3<f32>) -> vec3<f32> {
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

// Shared real-time sky reflection for every water scene: builds the 3/4 top-down view ray
// (perspective fan from the Pond/Swamp basin bounds, or the view centre elsewhere), perturbs
// it with the live PDE wave slopes + ambient swell, samples the pixel sky (banded sky, small
// pixel sun/moon, stars, drifting 2D pixel clouds) along the reflected ray and mixes it in:
//   - the mirrored sky is graded down into deep-water tones (darker and bluer: water absorbs
//     red and returns only a fraction of the sky light), so it reads as a rich reflection
//     instead of a bright milky gloss over the painted water;
//   - the live wave slopes bend the mirror ray, so the reflected sky bands and pixel clouds
//     ripple and break across the actual waves (no noise overlay);
//   - Schlick Fresnel + depth fade set the amount; flat calm Pond water (scene 3) keeps a
//     near-literal, fuller sky mirror.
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
    let elev_sin = clamp(ys, 0.12, 0.96);
    let elev_cos = sqrt(max(1.0 - elev_sin * elev_sin, 0.0001));
    let persp = u.sky_params.w;
    let view_dir = normalize(vec3<f32>(
        -rel.x * 0.34 * persp,
        elev_sin,
        elev_cos - rel.y * 0.24 * persp,
    ));
    let se = 1.5;
    let sw_dx = (swell_height(p + vec2<f32>(se, 0.0), tt, ys)
        - swell_height(p - vec2<f32>(se, 0.0), tt, ys)) / (2.0 * se);
    let sw_dy = (swell_height(p + vec2<f32>(0.0, se), tt, ys)
        - swell_height(p - vec2<f32>(0.0, se), tt, ys)) / (2.0 * se);
    let swell_gain = select(0.0, 3.0, u.ambient_and_grid.y > 0.5);
    let tilt = u.sky_params.z;
    let slope_x = sx * tilt + sw_dx * u.ambient_and_grid.x * swell_gain;
    let slope_z = sy * tilt + sw_dy * u.ambient_and_grid.x * swell_gain;
    let surf_n = normalize(vec3<f32>(-slope_x, 1.0, -slope_z));
    // Live wave slopes bend the mirror ray so reflected bands / clouds ripple with the waves.
    let sky_n = normalize(vec3<f32>(-slope_x * 0.40, 1.0, -slope_z * 0.40));
    let refl_dir = reflect(-view_dir, sky_n);
    let rc = u.sky_rot.x;
    let rs = u.sky_rot.y;
    let sky_dir = vec3<f32>(
        refl_dir.x * rc - refl_dir.z * rs,
        refl_dir.y,
        refl_dir.x * rs + refl_dir.z * rc,
    );
    let sky_raw = reflected_sky(sky_dir);
    // Deep-water mirror grade (linear): the reflected sky is darker and bluer than the sky
    // itself, so it stays a saturated reflection rather than a bright glossy coat. The calm
    // Pond keeps a near-literal sky mirror.
    let mirror_col = sky_raw * select(
        vec3<f32>(0.22, 0.36, 0.60),
        vec3<f32>(0.74, 0.84, 0.95),
        scene == 3,
    );
    let ndv = clamp(dot(surf_n, view_dir), 0.0, 1.0);
    let fresnel = 0.06 + 0.94 * pow(1.0 - ndv, 5.0);
    var refl_amt = u.sky_params.y * (0.34 + fresnel * 2.4);
    if (scene == 3) {
        // Flat calm Pond facets keep a fuller mirror (the pond is the sky-mirror test scene).
        let flat = 1.0 - smoothstep(0.025, 0.11, length(vec2<f32>(slope_x, slope_z)));
        refl_amt += u.sky_params.y * flat * 0.22;
    }
    refl_amt = clamp(refl_amt * smoothstep(0.05, 0.30, dep), 0.0, 0.68);
    return mix(base_col, mirror_col, refl_amt);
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

// 5-band murky swamp palette (hue-shifted: warm silty shoal -> olive -> teal-green -> teal -> blackwater).
fn swamp_palette(band: i32) -> vec3<f32> {
    if (band <= 0) { return srgb_rgb(166.0, 150.0, 86.0); }  // warm silty shoal
    if (band == 1) { return srgb_rgb(120.0, 142.0, 80.0); }  // olive-moss shallows
    if (band == 2) { return srgb_rgb(78.0, 118.0, 86.0); }   // murky green-teal
    if (band == 3) { return srgb_rgb(46.0, 84.0, 82.0); }    // deep teal
    return srgb_rgb(24.0, 46.0, 54.0);                        // blackwater blue-black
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

// Elongated pixel-art river current dashes aligned with local flow direction `fdir`.
// The dash field lives in flow-aligned coordinates and scrolls downstream with the local
// current speed, so every dash visibly travels with the water and bends around boulders.
fn river_streak_layer(
    pos: vec2<f32>,
    fdir: vec2<f32>,
    fspd: f32,
    t: f32,
    spacing_perp: f32,
    seg_len: f32,
    seed: f32,
    density: f32,
) -> f32 {
    let perp = vec2<f32>(-fdir.y, fdir.x);
    let travel = t * (14.0 + 36.0 * fspd);
    let adv = pos - fdir * travel;
    let u_along = dot(adv, fdir);
    let v_perp = dot(adv, perp) + sin(u_along * 0.085 + seed * 6.2831) * 0.85;

    let row_f = v_perp / spacing_perp;
    let row = floor(row_f);
    let row_dist = abs(fract(row_f) - 0.5) * spacing_perp;
    if (row_dist > 0.56) {
        return 0.0;
    }
    let row_rnd = hash21(vec2<f32>(row, seed * 3.1));
    let u_shift = u_along + row_rnd * seg_len;
    let seg = floor(u_shift / seg_len);
    let sf = fract(u_shift / seg_len);
    let s_rnd = hash21(vec2<f32>(seg, row + seed * 7.3));
    let dash_on = step(s_rnd, density);
    let dash_len = 0.22 + 0.42 * fract(s_rnd * 13.7);
    let in_dash = step(0.045, sf) * step(sf, 0.045 + dash_len);
    return dash_on * in_dash;
}

fn eval_kelp_tuft(
    px: vec2<f32>,
    anchor: vec2<f32>,
    blades: i32,
    height_px: f32,
    t: f32,
    phase: f32,
) -> f32 {
    let dx = px.x - anchor.x;
    let dy = anchor.y - px.y;
    if (dy < -1.0 || dy > height_px + 2.0 || abs(dx) > 18.0) {
        return 0.0;
    }
    var mask = 0.0;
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
        mask = max(mask, m);
    }
    return mask;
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
    let rnd = hash21(vec2<f32>(f32(p.x), f32(p.y)) + vec2<f32>(qt * 3.17, qt * 5.41));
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
    let c_foam = srgb_rgb(235.0, 253.0, 251.0);  // color_foam
    let c_hi = srgb_rgb(198.0, 250.0, 244.0);    // color_crest_hi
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

    let color_foam = srgb_rgb(235.0, 253.0, 251.0);
    let color_crest_hi = srgb_rgb(198.0, 250.0, 244.0);
    let color_sparkle = srgb_rgb(255.0, 255.0, 255.0);
    let scene_mode = i32(round(u.flow_params.x));
    let is_cenote = scene_mode == 0;
    let is_river = scene_mode == 1;
    let is_beach = scene_mode == 2;
    let is_pond = scene_mode == 3;
    let is_swamp = scene_mode == 4;
    let is_ocean = scene_mode == 5;
    let is_lily = !is_solid && m_exact.b > 0.93 && m_exact.b < 0.97;

    if (is_lily) {
        // Floating lily pads & lotus blossoms stay crisp above water in both scenes
        let lily_rgb = textureSampleLevel(scene_tex, scene_sampler, snapped_uv, 0.0).rgb;
        return vec4<f32>(lily_rgb, 1.0);
    }

    if (is_solid) {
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
                let foam_hi = srgb_rgb(248.0, 253.0, 251.0);
                let foam_mid = srgb_rgb(208.0, 244.0, 244.0);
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
                rgb = srgb_rgb(248.0, 254.0, 255.0);
            } else if (r_fx.x > 0.3) {
                rgb = srgb_rgb(198.0, 240.0, 246.0);
            }
        }

        return vec4<f32>(rgb, 1.0);
    }

    let depth = clamp(m_exact.g, 0.01, 1.0);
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

    if (is_river) {
        let f_tex = textureLoad(flow_tex, px_i, 0);
        let fvec = vec2<f32>(f_tex.r * 2.0 - 1.0, f_tex.g * 2.0 - 1.0);
        let fspd = f_tex.b;
        let obs_foam = f_tex.a;
        let fmag = max(length(fvec), 0.001);
        let fdir = select(vec2<f32>(1.0, 0.0), fvec / fmag, length(fvec) > 0.02);
        let perp = vec2<f32>(-fdir.y, fdir.x);
        let tc = floor(t * 6.0) / 6.0;
        let foam_hi = srgb_rgb(235.0, 253.0, 251.0);
        let foam_fringe = srgb_rgb(205.0, 247.0, 243.0);
        let crest_hi = color_crest_hi;

        // 1. Clean river depth bands: two flow-advected wobbles (a broad slow swell plus a
        //    faster comber) make the flat band contours travel downstream visibly.
        let drift_a = -fdir * (t * (10.0 + 18.0 * fspd));
        let drift_b = -fdir * (t * (24.0 + 30.0 * fspd));
        let r_swell = (vnoise((pos + drift_a) * 0.042) - 0.5) * 0.065
            + (vnoise((pos + drift_b) * 0.095) - 0.5) * 0.028;
        let rd_band = clamp(depth - r_swell, 0.0, 1.0);
        var r_band = 0;
        r_band += i32(step(0.16, rd_band));
        r_band += i32(step(0.35, rd_band));
        r_band += i32(step(0.56, rd_band));
        r_band += i32(step(0.77, rd_band));
        r_band = min(r_band, 4);
        var r_col = depth_palette(r_band);
        if (shadow_hit > 0.5) {
            r_col = depth_palette(min(r_band + 1, 4));
        }
        // Base water body mirrors the live pixel sky; every crisp detail layer below
        // (toon wave steps, caustics, streaks, whitewater, glints, character ring) is drawn
        // on top so the cobalt bands and white foam keep their full contrast.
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

        // 2. Refracted / absorbed riverbed in the shallow shelves (sand ripples, pebbles,
        //    mossy slabs, weeds) with whole-pixel refraction drifting with the current.
        let bed = sample_water_bed(
            px_i,
            dh_dx,
            dh_dy,
            depth,
            shadow_hit,
            t,
            vec2<f32>(f32(view_w), f32(view_h)),
            fdir,
            vec3<f32>(0.52, 0.86, 0.92),
        );
        let bed_amt = bed.a;
        r_col = mix(r_col, bed.rgb, bed_amt);

        // 3. Flat toon wave steps from the live PDE (same language as the beach surf): shaded
        //    back slopes and troughs darken one step, rising faces lighten one step, steep crest
        //    fronts get a crisp rim and high crests lighten further. River waves travel along
        //    the local current, so project the PDE gradient onto `fdir` (rising faces have
        //    height decreasing downstream: `flow_rise > 0`) rather than reading only dh_dy,
        //    which is the cross-stream axis here. On visible bed the steps tint the sand
        //    instead of replacing it with palette colours.
        let wh = phys_h;
        let flow_rise = -(dh_dx * fdir.x + dh_dy * fdir.y);
        if (flow_rise < -0.05 && wh < 0.05) {
            r_col = wave_step_color(
                r_col,
                depth_palette(min(r_band + 1, 4)),
                bed_amt,
                vec3<f32>(0.70, 0.80, 0.86),
                0.90,
            );
        }
        if (wh < -0.12) {
            r_col = wave_step_color(
                r_col,
                depth_palette(min(r_band + 1, 4)),
                bed_amt,
                vec3<f32>(0.62, 0.74, 0.82),
                0.90,
            );
        }
        if (flow_rise > 0.05 && wh > 0.01) {
            r_col = wave_step_color(
                r_col,
                depth_palette(max(r_band - 1, 0)),
                bed_amt,
                vec3<f32>(1.18, 1.12, 1.02),
                0.86,
            );
        }
        if (flow_rise > 0.12 && wh > 0.06) {
            let rim_c = select(
                crest_hi,
                depth_palette(max(r_band - 1, 0)) * 0.5 + crest_hi * 0.5,
                r_band <= 1,
            );
            r_col = wave_step_color(r_col, rim_c, bed_amt, vec3<f32>(1.30, 1.22, 1.08), 0.92);
        }
        if (wh > 0.30) {
            let high_c = select(
                crest_hi,
                depth_palette(max(r_band - 1, 0)) * 0.6 + crest_hi * 0.4,
                r_band <= 1,
            );
            r_col = wave_step_color(r_col, high_c, bed_amt, vec3<f32>(1.24, 1.18, 1.06), 0.88);
        }

        // 4. Restrained caustic light-veins advected downstream (shallow shelves only):
        //    sunlit veins dance across the visible riverbed, palette step-up on open water.
        if (caustics_strength > 0.01 && depth < 0.26 && shadow_hit < 0.5) {
            let ad = pos - fdir * (tc * (16.0 + 30.0 * fspd));
            let p2 = vec2<f32>(ad.x, ad.y / y_scale);
            let cn = 0.60 * vnoise(p2 * 0.10) + 0.40 * vnoise(p2 * 0.23 + vec2<f32>(4.0, 0.0));
            let cpatch = vnoise(ad * 0.045 + vec2<f32>(2.0, 1.0));
            if (abs(cn - 0.52) < 0.030 && cpatch > 0.45) {
                let c_water = select(
                    depth_palette(0) * 0.45 + crest_hi * 0.55,
                    depth_palette(max(r_band - 1, 0)),
                    r_band > 0,
                );
                let c_bed = bed.rgb * 0.50 + crest_hi * 0.60;
                r_col = mix(r_col, mix(c_water, c_bed, clamp(bed_amt * 1.5, 0.0, 1.0)), 0.90);
            }
        }

        // 5. Scanline reflections of north cut cliff, boulders, trees & wading player.
        let m_refl_code = m_exact.b;
        let scan_shift = round(sin(px.y * 0.45 + t * 5.2 - pos.x * 0.08) * 1.5);
        if (m_refl_code > 0.04 && m_refl_code < 0.92 && r_band <= 2) {
            let refl_dy = i32(round(m_refl_code * 33.3));
            let wave_x = i32(scan_shift + round(dh_dx * 2.0));
            let mirror_px = clamp(
                vec2<i32>(px_i.x + wave_x, px_i.y - refl_dy * 2),
                vec2<i32>(0),
                vec2<i32>(view_w - 1, view_h - 1),
            );
            let mirror_meta = textureLoad(meta_tex, mirror_px, 0);
            let scan_keep = step(m_refl_code * 0.88, 0.40 + 0.14 * f32(i32(px.y) & 1));
            if (mirror_meta.r > 0.5 && scan_keep > 0.5) {
                let env_c = textureLoad(scene_tex, mirror_px, 0).rgb;
                r_col = mix(r_col, env_c, 0.34);
            }
        }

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

        // 6. Streaming current streaks: two flow-aligned dash layers scrolled downstream at the
        //    local current speed — crisp light dashes plus longer faint ones; fast lanes flash
        //    white crests so the direction of the current reads at a glance.
        let speed_boost = clamp((fspd - 0.14) / 0.72, 0.0, 1.0);
        let st1 = river_streak_layer(pos, fdir, fspd, t, 7.5, 26.0, 1.17,
            0.42 + 0.34 * speed_boost);
        let st2 = river_streak_layer(pos, fdir, fspd, t, 11.5, 38.0, 2.83,
            0.28 + 0.24 * speed_boost);
        let streak_gate = step(0.10, fspd) * (1.0 - shadow_hit * 0.75);
        if (st2 * streak_gate > 0.5) {
            r_col = depth_palette(max(r_band - 1, 0));
        }
        if (st1 * streak_gate > 0.5) {
            if (r_band <= 0) {
                r_col = r_col * 0.4 + crest_hi * 0.6;
            } else if (fspd > 0.58) {
                r_col = crest_hi;
            } else {
                r_col = depth_palette(r_band - 1);
            }
        }

        // 7. Sparse standing V crests in the fast narrows chute (never floods the river).
        var standing_foam = 0.0;
        if (fspd > 0.52 && r_band >= 1 && r_band <= 3) {
            let su = dot(pos, fdir);
            let sv = dot(pos, perp);
            let v_cell = floor(sv / 11.0);
            let cell_off = hash21(vec2<f32>(v_cell, 9.3));
            let local_v = fract(sv / 11.0) - 0.5;
            let pulse = sin(su * 0.24 - t * 9.5 + cell_off * 6.2831);
            let v_shape = abs(su * 0.14 - abs(local_v) * 2.2 - floor(su * 0.14));
            let chevron_gate = step(0.86, hash21(vec2<f32>(floor(su / 18.0), v_cell)));
            let in_rapid = step(0.58, fspd) * step(0.66, pulse) * step(v_shape, 0.18)
                * chevron_gate;
            if (in_rapid > 0.5) {
                r_col = crest_hi;
                standing_foam = step(0.72, fspd) * step(0.86, pulse);
            }
        }

        // 8. Whitewater: solid nose cushions and tight collars where the current slams a
        //    boulder; the trailing wakes are eroded by a flow-advected anisotropic lace field
        //    so foam streams and dissolves downstream instead of sitting as static arrows.
        //    A thin pulsing bank rim and live PDE splash foam complete the crisp two-tone white.
        let sc = t * (16.0 + 34.0 * fspd);
        let aw = pos - fdir * sc;
        let aw_u = dot(aw, fdir);
        let aw_v = dot(aw, vec2<f32>(-fdir.y, fdir.x));
        let lace = 0.58 * vnoise(vec2<f32>(aw_u * 0.11, aw_v * 0.34) + vec2<f32>(0.0, 2.0))
            + 0.42 * vnoise(vec2<f32>(aw_u * 0.30, aw_v * 0.55) + vec2<f32>(13.0, 0.0));
        let fo_core = smoothstep(0.52, 0.80, obs_foam);
        let fo_tail = smoothstep(0.10, 0.34, obs_foam);
        let fld = max(fo_core * 0.90, fo_tail * (0.20 + 0.80 * lace));
        let bank_phase = t * 2.4 + pos.x * 0.075 + vnoise(pos * 0.07) * 4.2;
        let bank_surge = 0.5 + 0.5 * sin(bank_phase);
        let bank_reach = shore_foam_base * (0.48 + 0.28 * bank_surge + fspd * 0.16)
            + min(max(phys_h, 0.0), 0.8) * 0.014;
        let shore_rim = depth < bank_reach;
        let shore_lace = bank_surge > 0.52 && depth < bank_reach * 1.24
            && hash21(floor(px * 0.5) - fdir * floor(t * 6.0)) > 0.58;
        let splash = foam_val > crest_thresh;
        var any_foam = fld > 0.50;
        if (shore_rim || shore_lace || standing_foam > 0.5 || splash) {
            any_foam = true;
        }
        if (fld > 0.50) {
            r_col = foam_fringe;
        }
        if (fld > 0.68) {
            r_col = foam_hi;
        }
        if (shore_rim || shore_lace || standing_foam > 0.5 || splash) {
            r_col = foam_hi;
        }

        // 9. Sparse 8 FPS sun sparkles in sunny fast lanes (never over foam).
        if (!any_foam) {
            let sp_rnd = hash21(
                vec2<f32>(floor(px.x / 2.0), px.y) + vec2<f32>(qt * 2.13, qt * 4.37),
            );
            let rapid_glint = step(0.35, fspd) * (1.0 - shadow_hit) * step(0.997, sp_rnd);
            let pde_glint = sparkle_hit(px_i, view_w, view_h, qt, sparkle_thresh);
            if (rapid_glint > 0.5 || pde_glint > 0.5) {
                r_col = color_sparkle;
            }
        }

        return vec4<f32>(r_col, 1.0);
    }

    if (is_beach) {
        let f_tex = textureLoad(flow_tex, px_i, 0);
        let exposure = f_tex.b;
        let shore_y = beach_shore_y_wgsl(pos.x);
        let d_s = pos.y - shore_y;
        let tw = floor(t * 12.0) / 12.0;
        let tg = floor(t * 8.0) / 8.0;
        let tc = floor(t * 6.0) / 6.0;
        let lace = beach_lace(px, tg);

        let foam_hi = srgb_rgb(250.0, 254.0, 252.0);
        let foam_mid = srgb_rgb(212.0, 246.0, 246.0);
        let foam_lo = srgb_rgb(166.0, 226.0, 236.0);
        let crest_hi = srgb_rgb(206.0, 250.0, 242.0);
        let glint_warm = srgb_rgb(255.0, 246.0, 206.0);
        let spark_col = srgb_rgb(238.0, 252.0, 248.0);

        // 1. Shore-distance depth bands: even stripes parallel to the waterline, ±3px wobble only.
        let wob = (vnoise(vec2<f32>(pos.x * 0.020 + 1.3, pos.y * 0.022)) - 0.5) * 7.0
            + (vnoise(vec2<f32>(pos.x * 0.050 + 4.0, pos.y * 0.050)) - 0.5) * 3.2;
        let bd = d_s + wob;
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
        let pool_m = 1.0 - smoothstep(0.62, 1.05, tp_w);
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

        let ex_f = smoothstep(0.32, 0.72, exposure);

        // 4. Restrained caustic light-veins (winding threads, shoal + tide pool only).
        var caustic_vein = false;
        if (caustics_strength > 0.01 && shadow_hit < 0.5
            && (depth < 0.16 || (pool_m > 0.30 && depth < 0.27)))
        {
            let cn = 0.60 * vnoise(vec2<f32>(pos.x * 0.10 + tc * 0.05,
                        (pos.y / y_scale) * 0.10 - tc * 0.03))
                + 0.40 * vnoise(vec2<f32>(pos.x * 0.23 - tc * 0.07,
                        (pos.y / y_scale) * 0.23 + 4.0));
            let cpatch = vnoise(vec2<f32>(pos.x * 0.045 + 2.0, pos.y * 0.045 + 1.0));
            caustic_vein = abs(cn - 0.52) < 0.030 && cpatch > 0.42;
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
        if (caustic_vein) {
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

        // 7. Scanline reflections of palms, headlands & boulders (upright objects only, off foam).
        let scan_shift = round(sin(px.y * 0.42 + t * 4.4 - pos.x * 0.04) * 1.5);
        let m_refl_code = m_exact.b;
        if (field <= 0.40 && m_refl_code > 0.04 && m_refl_code < 0.92 && band <= 2) {
            let refl_dy = i32(round(m_refl_code * 33.3));
            let wave_x = i32(scan_shift + round(dh_dx * 2.0));
            let mirror_px = clamp(
                vec2<i32>(px_i.x + wave_x, px_i.y - refl_dy * 2),
                vec2<i32>(0),
                vec2<i32>(view_w - 1, view_h - 1));
            let mirror_meta = textureLoad(meta_tex, mirror_px, 0);
            let scan_keep = step(m_refl_code * 0.86, 0.42 + 0.14 * f32(i32(px.y) & 1));
            if (mirror_meta.r > 0.5 && scan_keep > 0.5) {
                let env_c = textureLoad(scene_tex, mirror_px, 0).rgb;
                b_col = mix(b_col, env_c, select(0.22, 0.32, exposure < 0.35));
            }
        }

        // 8. Warm glint lanes + rare 1px twinkles over open water (quantized, off foam).
        if (band >= 3 && d_s > 52.0 && ex_f > 0.5 && field < 0.30) {
            let lf = (d_s + 1.8 * sin(pos.x * 0.021 + 1.0) + tw * 1.6) / 32.0;
            let lane = floor(lf);
            let lpos = (lf - lane) * 32.0;
            if (abs(lpos - 3.0) < 0.55) {
                let alloc = hash21(vec2<f32>(lane, 93.0));
                let sf = (pos.x + alloc * 40.0 + tw * 4.0) / 8.0;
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
            let twk = hash21(px + vec2<f32>(95.0, 31.0));
            let bl = hash21(px + vec2<f32>(tq7 * 13.0, tq7 * 17.0) + vec2<f32>(96.0, 17.0));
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
        return vec4<f32>(b_col, 1.0);
    }

    if (is_ocean) {
        // ------------------------------------------------------------------
        // OPEN OCEAN: dedicated water-only shot — full-frame mid/deep sea with
        // no shore, bounded only by depth contours, rolling swells and whitecaps.
        // ------------------------------------------------------------------
        let tw = floor(t * 12.0) / 12.0;
        let tg = floor(t * 8.0) / 8.0;
        let foam_hi = srgb_rgb(250.0, 254.0, 252.0);
        let foam_mid = srgb_rgb(212.0, 246.0, 246.0);
        let crest_hi = srgb_rgb(206.0, 250.0, 242.0);
        let glint_warm = srgb_rgb(255.0, 246.0, 206.0);
        let spark_col = srgb_rgb(238.0, 252.0, 248.0);

        // 1. Baked open-sea bathymetry: a mid → deep → abyss gradient with drifting wobble.
        let sea_wob = (vnoise(pos * 0.020 + vec2<f32>(t * 0.035, -t * 0.028)) - 0.5) * 0.022;
        let sea_depth = clamp(depth + sea_wob, 0.0, 1.0);
        var band = 0;
        band += i32(step(0.16, sea_depth));
        band += i32(step(0.35, sea_depth));
        band += i32(step(0.56, sea_depth));
        band += i32(step(0.77, sea_depth));
        var b_col = ocean_palette(band);

        let d_s = pos.y + 150.0;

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
        let lace = beach_lace(px, tg);
        let fs = smoothstep(0.46, 0.80, foam_val);
        let cap = smoothstep(0.46, 0.68, wh) * smoothstep(0.10, 0.22, wgy);
        let amt = max(fs, cap * 0.72);
        let field = amt + 0.58 * (lace - 0.5);

        // 4. Warm glint lanes + rare 1px twinkles over open water (quantized, off foam).
        if (band >= 3 && field < 0.30) {
            let lf = (d_s + 1.8 * sin(pos.x * 0.021 + 1.0) + tw * 1.6) / 32.0;
            let lane = floor(lf);
            let lpos = (lf - lane) * 32.0;
            if (abs(lpos - 3.0) < 0.55) {
                let alloc = hash21(vec2<f32>(lane, 93.0));
                let sf = (pos.x + alloc * 40.0 + tw * 4.0) / 8.0;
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
            let twk = hash21(px + vec2<f32>(95.0, 31.0));
            let bl = hash21(px + vec2<f32>(tq7 * 13.0, tq7 * 17.0) + vec2<f32>(96.0, 17.0));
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
        let scan_shift = round(sin(px.y * 0.42 + t * 4.4 - pos.x * 0.04) * 1.5);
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
        return vec4<f32>(b_col, 1.0);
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
        let swamp_amp = select(0.02, ambient_amp * 0.62, ambient_on);
        let sw = swell_height(pos, t, y_scale);
        let total_h = phys_h + sw * swamp_amp;

        // 1. Murky depth bands: silt-olive shoal -> olive -> green-teal -> teal -> blackwater.
        let contour_drift = (vnoise(pos * 0.020 + vec2<f32>(t * 0.020, -t * 0.016)) - 0.5) * 0.030;
        let live_contour = (sw * swamp_amp * 4.0 + phys_h * 0.85) * 0.085 + contour_drift;
        let dither = select(0.0, bayer2x2_ordered(px) * 0.036, bayer_on);
        let d_band = clamp(depth - live_contour + dither, 0.0, 1.0);
        var band = 0;
        band += i32(step(0.07, d_band));
        band += i32(step(0.17, d_band));
        band += i32(step(0.29, d_band));
        band += i32(step(0.46, d_band));
        band = min(band, 4);

        var water_col = swamp_palette(band);
        if (shadow_hit > 0.5) {
            water_col = swamp_palette(min(band + 1, 4));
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
        let bed_amt = clamp(bed.a * murk * sw_fade * 1.6, 0.0, 0.80);
        water_col = mix(water_col, mix(bed.rgb, swamp_palette(0), 0.22), bed_amt);

        // 3. Flat toon ripple steps from the live PDE (crisp whole-band steps).
        if (dh_dy < -0.045 && phys_h < 0.05) {
            water_col = swamp_palette(min(band + 1, 4));
        }
        if (phys_h < -0.11) {
            water_col = swamp_palette(min(band + 1, 4));
        }
        if (dh_dy > 0.045 && phys_h > 0.01) {
            water_col = swamp_palette(max(band - 1, 0));
        }
        if (dh_dy > 0.11 && phys_h > 0.06) {
            water_col = select(
                crest_hi,
                mix(swamp_palette(max(band - 1, 0)), crest_hi, 0.55),
                band <= 1,
            );
        }
        let is_crest = step(0.28, -dh_dy) + step(0.34, total_h);
        if (is_crest > 0.5 && band > 0) {
            water_col = select(
                mix(water_col, crest_hi, 0.55),
                crest_hi,
                band == 1 && total_h > 0.40,
            );
        }

        // 4. Real sky reflection: a tea-stained mirror over open deep water.
        if (u.sky_params.x > 0.5) {
            let elev_sin = clamp(y_scale, 0.12, 0.96);
            let elev_cos = sqrt(max(1.0 - elev_sin * elev_sin, 0.0001));
            let pond_r = max(u.cenote_bounds.zw, vec2<f32>(1.0, 1.0));
            let rel = (pos - u.cenote_bounds.xy) / pond_r;
            let persp = u.sky_params.w;
            let view_dir = normalize(vec3<f32>(
                -rel.x * 0.34 * persp,
                elev_sin,
                elev_cos - rel.y * 0.24 * persp,
            ));
            let se = 1.5;
            let sw_dx = (swell_height(pos + vec2<f32>(se, 0.0), t, y_scale)
                - swell_height(pos - vec2<f32>(se, 0.0), t, y_scale)) / (2.0 * se);
            let sw_dy = (swell_height(pos + vec2<f32>(0.0, se), t, y_scale)
                - swell_height(pos - vec2<f32>(0.0, se), t, y_scale)) / (2.0 * se);
            let swell_gain = select(0.0, 3.0, ambient_on);
            let tilt = u.sky_params.z;
            let slope_x = dh_dx * tilt + sw_dx * swamp_amp * swell_gain;
            let slope_z = dh_dy * tilt + sw_dy * swamp_amp * swell_gain;
            let surf_n = normalize(vec3<f32>(-slope_x, 1.0, -slope_z));
            // Calmer normal for the sky lookup: keeps pixel-sky / voxel-cloud reflections coherent
            // (ripples still wobble it, at reduced amplitude); Fresnel keeps the full normal.
            let sky_n = normalize(vec3<f32>(-slope_x * 0.35, 1.0, -slope_z * 0.35));
            let refl_dir = reflect(-view_dir, sky_n);
            let rc = u.sky_rot.x;
            let rs = u.sky_rot.y;
            let sky_dir = vec3<f32>(
                refl_dir.x * rc - refl_dir.z * rs,
                refl_dir.y,
                refl_dir.x * rs + refl_dir.z * rc,
            );
            let sky_raw = reflected_sky(sky_dir);
            let sky_l = dot(sky_raw, vec3<f32>(0.2126, 0.7152, 0.0722));
            let sky_tinted = mix(sky_raw, vec3<f32>(sky_l) * vec3<f32>(0.82, 1.0, 0.86), 0.45)
                * vec3<f32>(0.78, 0.90, 0.84);
            let ndv = clamp(dot(surf_n, view_dir), 0.0, 1.0);
            let fresnel = 0.06 + 0.94 * pow(1.0 - ndv, 5.0);
            let refl_amt = clamp(
                u.sky_params.y * (0.30 + fresnel * 2.1) * smoothstep(0.09, 0.38, depth),
                0.0,
                0.62,
            );
            water_col = mix(water_col, sky_tinted, refl_amt);
        }

        // 5. Broken scanline reflections of cypress/willow/snag & mossy rocks, tinted green-teal.
        let m_refl_code = m_exact.b;
        let scan_shift = round(sin(px.y * 0.42 + t * 3.6) * 1.5);
        if (m_refl_code > 0.04 && m_refl_code < 0.92 && band <= 3) {
            let refl_dy = i32(round(m_refl_code * 33.3));
            let wave_x = i32(scan_shift + round(dh_dx * 2.0));
            let mirror_px = clamp(
                vec2<i32>(px_i.x + wave_x, px_i.y - refl_dy * 2),
                vec2<i32>(0),
                vec2<i32>(view_w - 1, view_h - 1),
            );
            let mirror_meta = textureLoad(meta_tex, mirror_px, 0);
            let scan_keep = step(m_refl_code * 0.92, 0.40 + 0.14 * f32(i32(px.y) & 1));
            if (mirror_meta.r > 0.5 && scan_keep > 0.5) {
                let env_c = textureLoad(scene_tex, mirror_px, 0).rgb;
                let refl_tint = vec3<f32>(0.60, 0.74, 0.62);
                let refl_amt = 0.36 * smoothstep(0.05, 0.16, depth) * (1.0 - 0.22 * f32(band));
                water_col = mix(water_col, env_c * refl_tint, refl_amt);
            }
        }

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
            let spk = hash21(vec2<f32>(v_px));
            let cell = floor(vec2<f32>(v_px) * 0.5);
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
        if (on_scum < 0.5 && shadow_hit < 0.5 && band >= 1) {
            let dens1 = select(0.16, 0.26, band >= 2);
            let r1 = wave_ribbon(pos, t, 1.37, 10.0, 4.2, dens1);
            let r2 = wave_ribbon(pos, t, 2.91, 14.0, 2.8, dens1 * 0.8);
            if (max(r1, r2) > 0.5) {
                water_col = select(crest_hi, duck_sun, band <= 1 && r1 > 0.5);
                let tip = hash21(
                    vec2<f32>(floor(px.x / 2.0), floor(px.y / 2.0))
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
        let shore_phase = t * 1.05 + shore_angle * 2.0 + vnoise(pos * 0.055) * 5.2;
        let surge = 0.5 + 0.5 * sin(shore_phase);
        let wave_surge = min(max(phys_h, 0.0), 0.8) * 0.010;
        let reach = shore_foam_base * (0.26 + 0.14 * surge) + wave_surge;
        let main_rim = step(depth, reach);
        let lace_cell = floor(px * 0.5) + vec2<f32>(floor(t * 2.0), 0.0);
        let lace = step(0.56, surge) * step(depth, reach * 1.25) * step(0.62, hash21(lace_cell));
        let ripple_foam = step(crest_thresh, foam_val);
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
            let gp = hash21(vec2<f32>(floor(px.x / 2.0), px.y) + vec2<f32>(tc * 2.13, tc * 4.37));
            if (gp > 0.9968) {
                water_col = glint_col;
            }
        }
        return vec4<f32>(water_col, 1.0);
    }

    let sw_amp = select(0.02, ambient_amp, ambient_on);
    let sw = swell_height(pos, t, y_scale);
    let total_h = phys_h + sw * sw_amp;

    // Living depth contour: ambient swell + live PDE wave height push band boundaries around,
    // and a slow low-frequency drift keeps the deep cenote edge breathing organically.
    let contour_drift = (vnoise(pos * 0.022 + vec2<f32>(t * 0.03, -t * 0.025)) - 0.5) * 0.028;
    let live_contour = (sw * sw_amp * 4.5 + phys_h * 0.85) * 0.095 + contour_drift;
    let dither = select(0.0, bayer2x2_ordered(px) * 0.048, bayer_on);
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
    let on_ledge = step(0.032, shelf_slope) * step(0.24, depth) * step(depth, 0.65);

    var is_caustic = 0.0;
    if (caustics_strength > 0.01 && depth < 0.35) {
        let c_shift = vec2<f32>(round(dh_dx * 2.0), round(dh_dy * 2.0));
        let c_uv = vec2<f32>((pos.x + c_shift.x) * 0.048, ((pos.y + c_shift.y) / y_scale) * 0.048);
        let v1 = voronoi_caustic(c_uv + vec2<f32>(t * 0.14, -t * 0.08), t * 1.1);
        let v2 = voronoi_caustic(c_uv * 1.38 + vec2<f32>(-t * 0.10, t * 0.12) + 3.1, t * 0.9);
        let edge_v = min(v1, v2);
        is_caustic = step(edge_v, 0.08) * (1.0 - step(0.35, depth)) * step(0.04, depth) * (1.0 - shadow_hit);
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

    // 4. Depth-stepped caustic light-net: palette step-up on open water, sunlit veins on the bed.
    if (is_caustic > 0.5) {
        let c_water = select(depth_palette(max(band - 1, 0)), color_crest_hi, band == 0);
        let c_bed = bed.rgb * 0.52 + color_crest_hi * 0.58;
        water_col = mix(water_col, mix(c_water, c_bed, clamp(bed_amt * 1.4, 0.0, 1.0)), 0.92);
    }

    // Cenote kelp tufts are authored for the lagoon; other still-water scenes skip them.
    if (is_cenote) {
        let k_px = px + vec2<f32>(round(dh_dx * 1.5), round(dh_dy * 1.5));
        var kelp = 0.0;
        kelp = max(kelp, eval_kelp_tuft(k_px, vec2<f32>(154.0, 152.0), 4, 18.0, t, 0.4));
        kelp = max(kelp, eval_kelp_tuft(k_px, vec2<f32>(172.0, 188.0), 4, 21.0, t, 1.8));
        kelp = max(kelp, eval_kelp_tuft(k_px, vec2<f32>(196.0, 216.0), 3, 17.0, t, 3.0));
        kelp = max(kelp, eval_kelp_tuft(k_px, vec2<f32>(348.0, 112.0), 4, 19.0, t, 4.1));
        kelp = max(kelp, eval_kelp_tuft(k_px, vec2<f32>(368.0, 158.0), 4, 20.0, t, 5.2));
        kelp = max(kelp, eval_kelp_tuft(k_px, vec2<f32>(248.0, 92.0),  3, 16.0, t, 0.9));
        if (kelp > 0.5 && band <= 2) {
            water_col = select(srgb_rgb(38.0, 134.0, 108.0), srgb_rgb(20.0, 90.0, 88.0), band == 2);
        }
    }

    let m_refl_code = m_exact.b;
    let scan_shift = round(sin(px.y * 0.4 + t * 4.0) * 1.5);
    if (m_refl_code > 0.04 && m_refl_code < 0.92 && band <= 2) {
        let refl_dy = i32(round(m_refl_code * 33.3));
        let wave_x = i32(scan_shift + round(dh_dx * 2.0));
        let mirror_px = clamp(
            vec2<i32>(px_i.x + wave_x, px_i.y - refl_dy * 2),
            vec2<i32>(0),
            vec2<i32>(view_w - 1, view_h - 1),
        );
        let mirror_meta = textureLoad(meta_tex, mirror_px, 0);
        let scan_keep = step(m_refl_code * 0.85, 0.42 + 0.14 * f32(i32(px.y) & 1));
        if (mirror_meta.r > 0.5 && scan_keep > 0.5) {
            let env_c = textureLoad(scene_tex, mirror_px, 0).rgb;
            water_col = mix(water_col, env_c, 0.36);
        }
    }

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
    if (band >= 2) {
        let rich_band = band == 2 || band == 3;
        let dens1 = select(0.42, 0.54, rich_band);
        let dens2 = select(0.28, 0.38, rich_band);
        let r1 = wave_ribbon(pos, t, 1.37, 9.0, 6.5, dens1);
        let r2 = wave_ribbon(pos, t, 2.91, 13.0, 4.5, dens2);
        let ribbon = max(r1, r2) * (1.0 - shadow_hit);
        if (ribbon > 0.5) {
            water_col = depth_palette(band - 1);
            // 8 FPS glint on the leading tip of a few ribbons
            let tip = hash21(
                vec2<f32>(floor(px.x / 2.0), floor(px.y / 2.0))
                    + vec2<f32>(qt * 1.31, qt * 0.73),
            );
            if (tip > 0.982) {
                water_col = color_sparkle;
            }
        }
    }

    let is_crest = step(0.28, -dh_dy) + step(0.32, total_h);
    if (is_crest > 0.5 && band > 0) {
        let crest_c = select(depth_palette(max(band - 1, 0)), color_crest_hi, band == 1 && total_h > 0.42);
        water_col = wave_step_color(water_col, crest_c, bed_amt, vec3<f32>(1.16, 1.12, 1.02), 0.85);
    }

    // --- Breathing, broken pixel-art shoreline foam (expand/contract edge animation) ---
    let shore_angle = atan2(pos.y - u.cenote_bounds.y, pos.x - u.cenote_bounds.x);
    let shore_phase = t * 1.65 + shore_angle * 2.0 + vnoise(pos * 0.055) * 5.2;
    let surge = 0.5 + 0.5 * sin(shore_phase);
    let wave_surge = min(max(phys_h, 0.0), 0.8) * 0.014;
    let reach = shore_foam_base * (0.57 + 0.24 * surge) + wave_surge;
    let main_rim = step(depth, reach);
    // Lace fringe of sparse 1px chunks just outside the main foam rim during each surge
    let lace_gate = step(0.48, surge);
    let lace_cell = floor(px * 0.5) + vec2<f32>(floor(t * 2.6), 0.0);
    let lace = lace_gate * step(0.38, hash21(lace_cell)) * step(depth, reach * 1.18);
    // Receding surge leaves crisp detached foam dots behind
    let recede = step(cos(shore_phase), 0.0);
    let dots_phase = floor(t * 3.0);
    let dots = recede * step(depth, reach * 1.40)
        * step(0.64, hash21(px + vec2<f32>(dots_phase * 1.7, dots_phase * 0.6)));
    let shore_foam = max(max(main_rim, lace * (1.0 - main_rim)), dots * (1.0 - main_rim));

    // Live foam (splashes, wakes, waterfall foot): lacy toon foam in the same language as
    // the beach breakers — white core with a mint fringe, carved by the shared lace field
    // so the plunge pool boils in broken patches instead of a flat white blob.
    let foam_lace = smoothstep(0.36, 0.64, beach_lace(px, floor(t * 8.0) / 8.0));
    let foam_amt = smoothstep(crest_thresh, crest_thresh + 0.32, foam_val);
    let foam_field = foam_amt * (0.22 + 0.95 * foam_lace);
    let ripple_foam = select(0.0, 1.0, foam_field > 0.42);
    let any_foam = max(shore_foam, ripple_foam);
    if (any_foam > 0.5) {
        water_col = color_foam;
        if (ripple_foam > 0.5 && foam_field < 0.60) {
            water_col = color_crest_hi;
        }
    }

    if (any_foam < 0.5) {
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
    if (is_cenote) {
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

    return vec4<f32>(water_col, 1.0);
}
