import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// World-FX shader, rendered as TWO alpha-blended overlay passes sharing one material/shader.
// `fx_light.w` selects the pass:
//   pass 0 (surface layer, z below sprites): soft neutral contact AO, wet-sand / wet-rock /
//           puddle skybox reflections, and neutral form shading + direct sun/moon light catch
//           on elevated objects.
//   pass 1 (shadow layer, z above sprites): contact-hardening soft Gaussian composite of the
//           dense offscreen world shadow mask, broad feathered cumulus cloud shadows and
//           neutral far-edge haze.
// All shadow/AO/cloud/night overlays darken toward black so the scene palette keeps its hues;
// only the wet-surface sky reflections carry sky colour. Pass 1 legitimately darkens
// characters/fish/particles standing in shade; pass 0 stays under sprites so reflections/AO/
// object lighting never paint over them.

struct WorldFxUniforms {
    // (elapsed, view_width, view_height, perspective_y_scale)
    time_and_screen: vec4<f32>,
    // (light_dir_x, light_dir_y, light_dir_z, light_strength) — sun by day, moon by night
    sun_dir: vec4<f32>,
    // (1.0, 0.0, world_fx_active, night_factor) — identity sky rotation, overlay flag, night grade
    sky_rot: vec4<f32>,
    // (pond_cx, pond_cy, pond_rx, pond_ry)
    pond_bounds: vec4<f32>,
    // (shadow_strength, ao_strength, cloud_shadow_strength, haze_strength)
    fx_strength: vec4<f32>,
    // (wet_reflection_strength, sky_fill_strength, dapple_strength, pass: 0 surface / 1 shadow)
    fx_light: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: WorldFxUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var world_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var world_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sky_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sky_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var cloud_shadow_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var cloud_shadow_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var shadow_mask_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var shadow_mask_sampler: sampler;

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

fn ramp(e0: f32, e1: f32, x: f32) -> f32 {
    return clamp((x - e0) / (e1 - e0), 0.0, 1.0);
}

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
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

// 4x4 ordered-dither threshold matrix (values 0..15 -> 0.03125..0.96875), anchored to the
// virtual pixel grid so the pixel-art shadow stipple never shimmers frame to frame.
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

fn height_at(p: vec2<i32>, dims: vec2<i32>) -> f32 {
    if (p.x < 0 || p.y < 0 || p.x >= dims.x || p.y >= dims.y) {
        return 0.0;
    }
    return textureLoad(world_tex, p, 0).r * 255.0;
}

// Inverse-yaw rotation: world direction -> sky sample direction (identity now that the sky
// texture is rendered live in world space; kept so a global sky yaw offset stays available).
fn sky_sample_dir(dir: vec3<f32>) -> vec3<f32> {
    let c = u.sky_rot.x;
    let s = u.sky_rot.y;
    return vec3<f32>(dir.x * c - dir.z * s, dir.y, dir.x * s + dir.z * c);
}

// Equirect sky lookup (must match `equirect_dir` / `sky_uv` in the water & sky-pass shaders):
//   u = atan2(dir.x, -dir.z) / TAU + 0.5  (north is centred at u = 0.5)
//   v = acos(dir.y) / PI                  (zenith at v = 0, nadir at v = 1)
fn sample_sky(dir: vec3<f32>) -> vec3<f32> {
    let d = normalize(dir);
    let u = atan2(d.x, -d.z) / 6.2831853 + 0.5;
    let v = acos(clamp(d.y, -1.0, 1.0)) / 3.14159265;
    return textureSampleLevel(sky_tex, sky_sampler, vec2<f32>(u, v), 0.0).rgb;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if (u.sky_rot.z < 0.5) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    let view_size = vec2<f32>(u.time_and_screen.y, u.time_and_screen.z);
    let dims = vec2<i32>(i32(u.time_and_screen.y), i32(u.time_and_screen.z));
    let px = floor(in.uv * view_size);
    let pos = px + 0.5;
    let px_i = clamp(vec2<i32>(px), vec2<i32>(0, 0), dims - vec2<i32>(1, 1));
    let t = u.time_and_screen.x;
    let y_scale = u.time_and_screen.w;
    let pass_id = u.fx_light.w;

    let sun = normalize(u.sun_dir.xyz);
    let day = u.sun_dir.w;

    let self_w = textureLoad(world_tex, px_i, 0);
    let h = self_w.r * 255.0;
    let gloss = self_w.g;
    let kind = self_w.b * 255.0;
    let is_canopy = kind > 0.5 && kind < 1.5;
    let elevated = step(0.5, h);

    // Live sky colours drive the wet reflections (and the neutral haze brightness).
    let sky_up = sample_sky(vec3<f32>(0.0, 1.0, 0.0));
    let horizon_dir = sky_sample_dir(normalize(vec3<f32>(0.0, 0.12, -1.0)));
    let sky_hor = sample_sky(horizon_dir);
    // Tint-free overlay: shadows, AO, cloud shade and night dim blend toward black so they
    // only change luminance and keep the scene palette's hues intact. Only the wet-surface
    // sky reflections carry sky colour.
    let haze_col = vec3<f32>(luma(sky_hor) * 0.72 + luma(sky_up) * 0.08);

    // Premultiplied "over" accumulation: final (premul / A, A) matches sequential mixes over the
    // already-rendered world under standard alpha blending.
    var premul = vec3<f32>(0.0);
    var trans = 1.0;

    if (pass_id < 0.5) {
        // ===================== SURFACE PASS (below sprites) =====================
        let is_puddle = kind > 3.5 && kind < 4.5;

        // ---- Soft contact ambient occlusion from the height field ----
        // 12 directions x 3 radii approximate the horizon angle smoothly so contact shade
        // hugs the base of rocks/trees without blobby dark rings. Ground/water only.
        var ao_acc = 0.0;
        if (elevated < 0.5) {
            for (var i: i32 = 0; i < 12; i = i + 1) {
                let ang = f32(i) * 0.5235988 + 0.2617994;
                let dir = vec2<f32>(cos(ang), sin(ang));
                let h_a = height_at(vec2<i32>(floor(pos + dir * 2.0)), dims);
                let h_b = height_at(vec2<i32>(floor(pos + dir * 3.8)), dims);
                let h_c = height_at(vec2<i32>(floor(pos + dir * 6.2)), dims);
                let e_a = clamp((h_a - h - 0.35) / 5.5, 0.0, 1.0);
                let e_b = clamp((h_b - h - 0.35) / 8.5, 0.0, 1.0);
                let e_c = clamp((h_c - h - 0.35) / 13.0, 0.0, 1.0);
                ao_acc += max(e_a, max(e_b, e_c));
            }
        }
        let ao_raw = clamp(ao_acc / 12.0, 0.0, 1.0);
        let ao = ao_raw * ao_raw * (3.0 - 2.0 * ao_raw);
        let ao_a = clamp(ao * u.fx_strength.y, 0.0, 0.72);
        trans *= 1.0 - ao_a;

        // ---- Skybox reflections on wet surfaces and puddles ----
        let elev_sin = clamp(y_scale, 0.12, 0.96);
        let elev_cos = sqrt(max(1.0 - elev_sin * elev_sin, 0.0001));
        let pb = u.pond_bounds;
        let rel = (pos - pb.xy) / max(pb.zw, vec2<f32>(1.0, 1.0));
        let view_dir = normalize(vec3<f32>(
            -rel.x * 0.34,
            elev_sin,
            elev_cos - rel.y * 0.24,
        ));
        let tf = floor(t * 8.0) / 8.0;
        let film_x = sin(pos.y * 0.43 + tf * 2.3 + pos.x * 0.11) * 0.050
            + sin(pos.y * 0.17 - tf * 1.1 + 0.7) * 0.035;
        let film_z = cos(pos.x * 0.31 + tf * 1.7) * 0.050
            + sin(pos.x * 0.13 + pos.y * 0.21 + tf * 0.9) * 0.025;
        let grain = (vec2<f32>(
            hash21(floor(pos * 0.5) + vec2<f32>(1.3, 4.7)),
            hash21(floor(pos * 0.5) + vec2<f32>(9.1, 2.3)),
        ) - vec2<f32>(0.5)) * 0.09;
        let wet_n = normalize(vec3<f32>(film_x + grain.x, 1.0, film_z + grain.y));
        let wet_r = reflect(-view_dir, wet_n);
        let sky_wet = sample_sky(sky_sample_dir(wet_r));
        let wet_ndv = clamp(dot(wet_n, view_dir), 0.0, 1.0);
        let wet_fres = 0.06 + 0.94 * pow(1.0 - wet_ndv, 5.0);
        let film_patch = select(
            0.55,
            1.0,
            vnoise(floor(pos * 0.5) + vec2<f32>(tf * 0.8, -tf * 0.35)) > 0.42,
        );
        var wet_a = 0.0;
        if (gloss > 0.02) {
            wet_a = gloss * (0.24 + wet_fres * 2.2) * film_patch * u.fx_light.x;
            if (is_puddle) {
                wet_a = (0.46 + wet_fres * 2.5) * u.fx_light.x;
            }
            wet_a = clamp(wet_a, 0.0, 0.88);
        }
        premul += trans * sky_wet * wet_a;
        trans *= 1.0 - wet_a;

        // ---- Neutral form shading + direct sun catch on elevated objects ----
        // No sky-coloured fill/rim: slopes turned away from the live light darken neutrally
        // (hue stays true), while slopes facing the sun pick up a crisp warm/cool light catch.
        if (elevated > 0.5) {
            let hx =
                height_at(px_i + vec2<i32>(1, 0), dims) - height_at(px_i - vec2<i32>(1, 0), dims);
            let hy =
                height_at(px_i + vec2<i32>(0, 1), dims) - height_at(px_i - vec2<i32>(0, 1), dims);
            let n = normalize(vec3<f32>(-hx * 0.55, 1.0, -hy * 0.55 * y_scale));
            let up = clamp(n.y, 0.0, 1.0);
            let nl = dot(n, sun);
            let away = clamp(-nl, 0.0, 1.0) * day;
            let slope = clamp(1.0 - up, 0.0, 1.0);
            let shade = clamp(0.55 * away + 0.45 * slope, 0.0, 1.0);
            let form_a = clamp(u.fx_light.y * (0.02 + 0.30 * shade), 0.0, 0.55);
            trans *= 1.0 - form_a;
            let ndl = max(nl, 0.0) * day;
            let crown = step(0.28, ndl) * 0.5 + step(0.62, ndl) * 0.5;
            let sun_col = mix(
                srgb_rgb(176.0, 202.0, 255.0),
                srgb_rgb(255.0, 232.0, 168.0),
                clamp(day * 1.5 - 0.15, 0.0, 1.0),
            );
            let sun_a = u.fx_light.z * (ndl * 0.08 + crown * select(0.07, 0.18, is_canopy));
            premul += trans * sun_col * sun_a;
            trans *= 1.0 - sun_a;
        }
    } else {
        // ===================== SHADOW PASS (above sprites) =====================
        // ---- Contact-hardening soft sun/moon shadow composite ----
        // `world_shadow_mask.wesl` rendered dense, continuous heightfield occlusion at 480x270
        // (R = coverage, G = contact closeness). One deterministic 17-tap Gaussian tent filter
        // hardens the penumbra at ground contact (~0.9 px) and widens it toward tall crown/peak
        // tips (~5.5 px), so shadows read silky-soft before the ordered dither below turns the
        // gradient into crisp halftone stipple. The wider kernel melts the mask's 1 px silhouette
        // steps into smooth edges.
        let stex = vec2<f32>(1.0 / view_size.x, 1.0 / view_size.y);
        let suv = (px + 0.5) / view_size;
        let center = textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv, 0.0);
        let soft = 4.2;
        let p_off = soft * 1.4 * stex;
        let c1 = textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(p_off.x, 0.0), 0.0);
        let c2 = textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv - vec2<f32>(p_off.x, 0.0), 0.0);
        let c3 = textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(0.0, p_off.y), 0.0);
        let c4 = textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv - vec2<f32>(0.0, p_off.y), 0.0);
        let local_contact = max(
            center.g * center.r,
            max(max(c1.g * c1.r, c2.g * c2.r), max(c3.g * c3.r, c4.g * c4.r)),
        );
        let far = 1.0 - clamp(local_contact, 0.0, 1.0);
        let radius_px = soft * (0.22 + far * far * 1.10);
        let r = radius_px * stex;
        let r1 = r * 0.5;
        let r1d = r1 * 0.70710678;
        let rd = r * 0.70710678;
        var smask = center.r * 0.16;
        // Inner ring (0.5 r): axial + diagonal, 8 taps.
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(r1.x, 0.0), 0.0).r * 0.075;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv - vec2<f32>(r1.x, 0.0), 0.0).r * 0.075;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(0.0, r1.y), 0.0).r * 0.075;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv - vec2<f32>(0.0, r1.y), 0.0).r * 0.075;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(r1d.x, r1d.y), 0.0).r * 0.075;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(-r1d.x, r1d.y), 0.0).r * 0.075;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(r1d.x, -r1d.y), 0.0).r * 0.075;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(-r1d.x, -r1d.y), 0.0).r * 0.075;
        // Outer ring (1.0 r): axial + diagonal, 8 taps.
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(r.x, 0.0), 0.0).r * 0.03;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv - vec2<f32>(r.x, 0.0), 0.0).r * 0.03;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(0.0, r.y), 0.0).r * 0.03;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv - vec2<f32>(0.0, r.y), 0.0).r * 0.03;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(rd.x, rd.y), 0.0).r * 0.03;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(-rd.x, rd.y), 0.0).r * 0.03;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(rd.x, -rd.y), 0.0).r * 0.03;
        smask += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, suv + vec2<f32>(-rd.x, -rd.y), 0.0).r * 0.03;
        let shadow_mask = clamp(smask, 0.0, 1.0);

        // ---- Broad soft cloud shade from the live cumulus cloud field ----
        // `sky_pass.wesl` (mode 1) projects the live cumulus layer along the active light into
        // `cloud_shadow_tex`. A very wide 13-tap low-pass in virtual-pixel space (30 px radius)
        // integrates over several meadow patches so ground cloud shade reads as broad, coherent
        // drifting light changes instead of detached shadow patches over grass. Darkened neutrally.
        let ctex = vec2<f32>(1.0 / view_size.x, 1.0 / view_size.y);
        let cuv = (px + 0.5) / view_size;
        let cr = 30.0 * ctex;
        var cloud_s = textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv, 0.0).r * 0.22;
        cloud_s += (
            textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv + vec2<f32>(cr.x * 0.45, 0.0), 0.0).r
            + textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv - vec2<f32>(cr.x * 0.45, 0.0), 0.0).r
            + textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv + vec2<f32>(0.0, cr.y * 0.45), 0.0).r
            + textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv - vec2<f32>(0.0, cr.y * 0.45), 0.0).r
        ) * 0.10;
        cloud_s += (
            textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv + vec2<f32>(cr.x, 0.0), 0.0).r
            + textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv - vec2<f32>(cr.x, 0.0), 0.0).r
            + textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv + vec2<f32>(0.0, cr.y), 0.0).r
            + textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv - vec2<f32>(0.0, cr.y), 0.0).r
        ) * 0.065;
        let cd = cr * 0.72;
        cloud_s += (
            textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv + vec2<f32>(cd.x, cd.y), 0.0).r
            + textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv + vec2<f32>(-cd.x, cd.y), 0.0).r
            + textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv + vec2<f32>(cd.x, -cd.y), 0.0).r
            + textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv + vec2<f32>(-cd.x, -cd.y), 0.0).r
        ) * 0.03;
        let cloud = clamp(cloud_s, 0.0, 1.0);
        let cloud_a = clamp(cloud * u.fx_strength.z, 0.0, 0.40);
        trans *= 1.0 - cloud_a;

        // ---- Direct sun/moon shadows (neutral darkening, ordered-dither halftone) ----
        // The contact-hardening Gaussian produces a smooth soft alpha; a 4x4 Bayer ordered
        // dither quantises it into 4 crisp pixel-art shade levels (0 / 25 / 50 / 75 / 100 %
        // halftone dot patterns). Shadows read as classic dithered pixel-art falloff — solid
        // core, dotted penumbra, sparse dots as the light fades toward dusk. The pattern is
        // anchored to the virtual pixel grid, so it never shimmers between frames.
        let raw_shadow = clamp(shadow_mask * u.fx_strength.x * day, 0.0, 0.85);
        let dither_levels = 4.0;
        let scaled = raw_shadow * dither_levels;
        let base = floor(scaled);
        let frac = scaled - base;
        let shadow_a = clamp((base + step(bayer4(px_i), frac)) / dither_levels, 0.0, 0.85);
        trans *= 1.0 - shadow_a;

        // ---- Neutral horizon haze toward the far (top) edge of the world ----
        let top_t = 1.0 - clamp(pos.y / view_size.y, 0.0, 1.0);
        let haze_a = u.fx_strength.w * 0.085 * ramp(0.50, 1.0, top_t);
        premul += trans * haze_col * haze_a;
        trans *= 1.0 - haze_a;

        // ---- Night dim: neutral; the dedicated night-tint pass owns the night colour grade ----
        let night = clamp(u.sky_rot.w, 0.0, 1.0);
        let night_a = night * 0.35;
        trans *= 1.0 - night_a;
    }

    let total_a = 1.0 - trans;
    if (total_a < 0.0005) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return vec4<f32>(premul / total_a, total_a);
}
