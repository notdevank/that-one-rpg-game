import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Pixel-art procedural sky + 2D pixel-cloud layer pass (offscreen, GPU).
//   mode 0: equirectangular pixel sky — flat palette-banded sky, hard-stepped sun / moon /
//           stars, and a drifting layer of 2D pixel-art CLOUD SPRITES sampled from the cloud
//           atlas (`assets/clouds/cloud_atlas.png`, 6 cloud cells side by side).
//   mode 1: cloud-shadow map over the 480x270 world — projects each ground point along the
//           active light direction onto the cloud plane and samples the SAME cloud sprite
//           layer, so shadows are exactly the pixel-cloud silhouettes drifting in real time.
//
// IMPORTANT: `sky_direction`, `sky_cloud_at` and `sky_hash21` are mirrored 1:1 in
// `water_pixel.wesl`, which evaluates the pixel sky directly along each water reflection ray
// for crisp reflected sun / moon / stars / pixel clouds. Keep them in sync.

struct SkyPassUniforms {
    // (time_secs, mode 0=sky 1=cloud-shadow, target_width, target_height)
    time_and_mode: vec4<f32>,
    // (sun_dir_x, sun_dir_y, sun_dir_z, sun_visibility)
    sun_dir: vec4<f32>,
    // (moon_dir_x, moon_dir_y, moon_dir_z, moon_visibility)
    moon_dir: vec4<f32>,
    // (light_dir_x, light_dir_y, light_dir_z, light_strength)   sun by day / moon by night
    light_dir: vec4<f32>,
    // (cloud_coverage, density_scale, wind_x, wind_z)
    cloud_params: vec4<f32>,
    // (day_factor, twilight_factor, night_factor, unused)
    mood: vec4<f32>,
    // (view_width, view_height, perspective_y_scale, unused)
    map_params: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: SkyPassUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var cloud_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var cloud_sampler: sampler;

const SKY_TAU: f32 = 6.2831853;
const SKY_PI: f32 = 3.14159265;
// 2D pixel-cloud layer: cloud plane altitude, world size of one cloud cell and how much of
// the cell the 64x64 sprite covers; the atlas holds 6 cloud sprites in a horizontal strip.
const CLOUD_ALTITUDE: f32 = 64.0;
const CLOUD_TILE: f32 = 22.0;
const CLOUD_SPRITE_FRAC: f32 = 0.82;
const CLOUD_VARIANTS: f32 = 6.0;

fn sky_srgb_ch(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn sky_rgb(r: f32, g: f32, b: f32) -> vec3<f32> {
    return vec3<f32>(
        sky_srgb_ch(r / 255.0),
        sky_srgb_ch(g / 255.0),
        sky_srgb_ch(b / 255.0),
    );
}

fn sky_hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.x + p3.y) * p3.z);
}

// Sample the drifting 2D pixel-cloud layer at a world (x, z) position on the cloud plane.
// Each CLOUD_TILE-sized cell holds one hashed cloud sprite (some cells empty according to
// coverage); wind drifts the whole layer in real time. Returns the sprite's sRGB colour (with
// its pixel-art shading baked in from the atlas) and a hard 0/1 alpha.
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

// Full pixel-art sky colour for one unit direction: banded palette sky, stepped sun / moon /
// stars behind a drifting layer of 2D pixel cloud sprites. Shared verbatim with
// `water_pixel.wesl` (where `sky_rgb` is the existing sRGB helper).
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
        let g1 = sky_rgb(30.0, 56.0, 52.0) * day + sky_rgb(38.0, 34.0, 54.0) * tw
            + sky_rgb(8.0, 14.0, 22.0) * night;
        let g2 = sky_rgb(20.0, 40.0, 38.0) * day + sky_rgb(26.0, 24.0, 40.0) * tw
            + sky_rgb(4.0, 8.0, 14.0) * night;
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
    let d_h = sky_rgb(196.0, 226.0, 248.0);
    let d_m = sky_rgb(126.0, 180.0, 242.0);
    let d_z = sky_rgb(58.0, 112.0, 208.0);
    let t_h = sky_rgb(255.0, 176.0, 112.0);
    let t_m = sky_rgb(146.0, 104.0, 146.0);
    let t_z = sky_rgb(46.0, 56.0, 118.0);
    let n_h = sky_rgb(22.0, 34.0, 68.0);
    let n_m = sky_rgb(10.0, 18.0, 44.0);
    let n_z = sky_rgb(4.0, 8.0, 22.0);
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
            col = col * (1.0 - 0.35 * tw) + sky_rgb(255.0, 196.0, 128.0) * (0.35 * tw);
        }
        if (sun_cos > 0.975) {
            col = col * (1.0 - 0.55 * tw) + sky_rgb(255.0, 226.0, 160.0) * (0.55 * tw);
        }
    }
    if (day > 0.05) {
        if (sun_cos > 0.93) {
            col = col * (1.0 - 0.22 * day) + sky_rgb(222.0, 236.0, 252.0) * (0.22 * day);
        }
        if (sun_cos > 0.985) {
            col = col * (1.0 - 0.30 * day) + sky_rgb(255.0, 244.0, 216.0) * (0.30 * day);
        }
    }
    if (night > 0.05) {
        if (moon_cos > 0.90) {
            col += sky_rgb(96.0, 118.0, 176.0) * (0.30 * night);
        }
        if (moon_cos > 0.975) {
            col += sky_rgb(150.0, 172.0, 226.0) * (0.35 * night);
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
            col = col * (1.0 - 0.22 * sun_vis) + sky_rgb(255.0, 228.0, 166.0) * (0.22 * sun_vis);
        }
        if (s_ang < 0.013) {
            col = col * (1.0 - 0.50 * sun_vis) + sky_rgb(255.0, 238.0, 190.0) * (0.50 * sun_vis);
        }
        if (s_ang < 0.0065) {
            col = sky_rgb(255.0, 248.0, 216.0) * (2.0 * sun_vis) + col * (1.0 - sun_vis);
        }
    }

    // ---- Pixel moon: small hard disc (0.66 deg) with 2-tone crater pixels + 2 halo steps ----
    if (moon_vis > 0.01) {
        let m_ang = acos(clamp(dot(dir, moon), -1.0, 1.0));
        if (m_ang < 0.040) {
            col += sky_rgb(96.0, 118.0, 176.0) * (0.18 * moon_vis);
        }
        if (m_ang < 0.022) {
            col = col * (1.0 - 0.35 * moon_vis) + sky_rgb(140.0, 160.0, 206.0) * (0.35 * moon_vis);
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
            var mc = sky_rgb(236.0, 240.0, 255.0) * 1.8;
            if (crater > 0.62) {
                mc = sky_rgb(170.0, 180.0, 214.0) * 1.3;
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

// Equirect UV -> unit direction. Must match `sky_uv(dir)` in water/world shaders:
//   u = atan2(dir.x, -dir.z) / TAU + 0.5,  v = acos(dir.y) / PI   (v = 0 is the zenith)
fn sky_equirect_dir(uv: vec2<f32>) -> vec3<f32> {
    let az = (uv.x - 0.5) * SKY_TAU;
    let el = (0.5 - uv.y) * SKY_PI;
    let cos_el = cos(el);
    return normalize(vec3<f32>(sin(az) * cos_el, sin(el), -cos(az) * cos_el));
}

/// Pixel cloud-shadow coverage at a world ground point: project the ground point along the
/// active light direction onto the cloud plane and sample the SAME pixel-cloud layer — the
/// shadow silhouette is the cloud sprite seen from the light, drifting in real time.
fn cloud_shadow(uv: vec2<f32>, t: f32) -> f32 {
    let light = normalize(u.light_dir.xyz);
    let lstr = u.light_dir.w;
    if (lstr < 0.01 || light.y < 0.05) {
        return 0.0;
    }
    let wx = (uv.x - 0.5) * u.map_params.x;
    let wz = (uv.y - 0.5) * u.map_params.y / max(u.map_params.z, 0.2);
    let k = CLOUD_ALTITUDE / light.y;
    let cpx = wx + light.x * k;
    let cpz = wz + light.z * k;
    let cc = sky_cloud_at(
        cpx,
        cpz,
        t,
        u.cloud_params.x,
        vec2<f32>(u.cloud_params.z, u.cloud_params.w),
    );
    return cc.a * lstr;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let t = u.time_and_mode.x;
    if (u.time_and_mode.y < 0.5) {
        let dir = sky_equirect_dir(uv);
        let col = sky_direction(
            dir,
            t,
            u.sun_dir.xyz,
            u.sun_dir.w,
            u.moon_dir.xyz,
            u.moon_dir.w,
            u.mood.x,
            u.mood.y,
            u.mood.z,
            u.cloud_params.x,
            vec2<f32>(u.cloud_params.z, u.cloud_params.w),
        );
        return vec4<f32>(col, 1.0);
    }
    let sh = cloud_shadow(uv, t);
    return vec4<f32>(sh, sh, sh, 1.0);
}
