import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Atmospheric & Local Light Pass (clean, research-backed pixel-art lighting).
//   - Pass 0 (`mood_and_pass.w < 0.5`): optional golden-hour warmth & vignette (OFF by default —
//     Mytheria/Pixeli rule: never muddy pixel art with full-screen filters).
//   - Pass 1 (`mood_and_pass.w >= 0.5`): localized, non-HDR light pools (6-step quantized!)
//     around glowcaps and lanterns, plus TINY HDR emissive cores (>1.0) so ONLY the glowing
//     cores bloom. No light pool is attached to the explorer (no player-following glow).

struct AtmosphereUniforms {
    // (elapsed_secs, view_w, view_h, vis_w/cover_w)
    time_and_screen: vec4<f32>,
    // (light_x, light_y, light_z, light_strength)
    light_dir: vec4<f32>,
    // (unused, unused, cloud_coverage, cloud_mode: 0 off / 1 subtle / 2 soft)
    cloud_params: vec4<f32>,
    // (day_factor, twilight_factor, night_factor, pass_id: 0 shade / 1 additive)
    mood_and_pass: vec4<f32>,
    // (god_rays_on, point_lights_on, grade_on, vis_h/cover_h)
    fx_flags: vec4<f32>,
    // (lantern_a_x, lantern_a_y, pulse, bloom_boost)
    bonfire: vec4<f32>,
    // (glowcap_a_x, glowcap_a_y, glowcap_b_x, glowcap_b_y)
    lights_a: vec4<f32>,
    // (lantern_b_x, lantern_b_y, unused, unused)
    lights_b: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: AtmosphereUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var cloud_shadow_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var cloud_shadow_sampler: sampler;

fn srgb_ch(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn srgb(r: f32, g: f32, b: f32) -> vec3<f32> {
    return vec3<f32>(srgb_ch(r / 255.0), srgb_ch(g / 255.0), srgb_ch(b / 255.0));
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels so the
// halftone light pools stay locked to the world while the camera scrolls (no screen crawl).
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

// Unbiased ordered-dither quantiser: snaps `x` into `bands` halftone steps with a Bayer
// threshold so light pools read as crisp pixel-art stipple rings (solid core -> dotted rim).
fn quantize_dither(x: f32, bands: f32, p: vec2<i32>) -> f32 {
    let s = clamp(x, 0.0, 1.0) * bands;
    let lo = floor(s);
    return clamp((lo + step(bayer4(p), s - lo)) / bands, 0.0, 1.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = u.time_and_screen.x;
    let view = u.time_and_screen.yz;
    let px = floor(in.uv * view) + vec2<f32>(0.5);
    // World-anchored pixel grid for ordered-dither light pools (camera-independent pattern).
    let wpx = vec2<i32>(i32(floor(in.world_position.x)), i32(floor(-in.world_position.y)));
    let day = u.mood_and_pass.x;
    let tw = u.mood_and_pass.y;
    let night = u.mood_and_pass.z;
    let pass_id = u.mood_and_pass.w;

    if (pass_id < 0.5) {
        // Optional screen-filter grade/vignette (OFF by default).
        var premul = vec3<f32>(0.0);
        var trans = 1.0;

        if (u.fx_flags.z > 0.5) {
            let tw_a = tw * 0.10;
            let tw_col = srgb(242.0, 126.0, 62.0);
            premul += trans * tw_col * tw_a;
            trans *= 1.0 - tw_a;

            let vc = (in.uv - vec2<f32>(0.5)) * vec2<f32>(1.62, 1.80);
            let vig = smoothstep(0.72, 1.44, length(vc));
            let vig_col = mix(srgb(10.0, 14.0, 28.0), srgb(20.0, 16.0, 14.0), day);
            let vig_a = vig * (0.14 + night * 0.08);
            premul += trans * vig_col * vig_a;
            trans *= 1.0 - vig_a;
        }

        let total_a = 1.0 - trans;
        if (total_a < 0.001) {
            discard;
        }
        return vec4<f32>(premul / total_a, total_a);
    }

    // ==================== ADDITIVE LOCAL LIGHT & HDR CORE PASS ====================
    var add = vec3<f32>(0.0);
    let bloom = u.bonfire.w;

    // 1. Optional subtle cloud-occluded shafts (OFF by default; mostly golden-hour).
    if (u.fx_flags.x > 0.5) {
        let ldir = normalize(u.light_dir.xyz);
        let cloud_uv = vec2<f32>(0.5) + (in.uv - vec2<f32>(0.5)) * vec2<f32>(u.time_and_screen.w, u.fx_flags.w);
        let cloud_occ = select(
            0.0,
            textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cloud_uv, 0.0).r,
            u.cloud_params.w > 0.5,
        );
        let sun_clear = clamp(1.0 - cloud_occ * 0.85, 0.15, 1.0);
        let ray_angle = atan2(0.52 + ldir.x * 0.36, 1.0);
        let ca = cos(ray_angle);
        let sa = sin(ray_angle);
        let rp = vec2<f32>(in.uv.x * ca - in.uv.y * sa, in.uv.x * sa + in.uv.y * ca);
        let drift = sin(rp.x * 13.0 + t * 0.24) * 0.5 + 0.5;
        let streak = pow(max(drift, 0.0001), 3.4);
        let band = floor(streak * 3.0) / 3.0;
        let fade_y = 1.0 - smoothstep(0.0, 0.82, in.uv.y);
        let fade_x = smoothstep(0.0, 0.20, in.uv.x) * (1.0 - smoothstep(0.70, 1.0, in.uv.x));
        let ray_col = mix(vec3<f32>(0.52, 0.65, 1.0), vec3<f32>(0.85, 0.45, 0.18), clamp(day + tw, 0.0, 1.0));
        add += ray_col * band * fade_y * fade_x * sun_clear * (0.04 + 0.06 * tw);
    }

    // 2. Local quantized diffuse pools (non-HDR!) + tiny HDR emissive cores (>1.0 blooms only cores).
    if (u.fx_flags.y > 0.5) {
        let pool_gain = 0.08 + 0.92 * night + 0.45 * tw;
        let pulse = 0.90 + 0.10 * sin(t * 2.4);

        // Warm shore lantern A (pool radius 44 vpx, non-HDR; tiny 3-vpx HDR core).
        let bf_d = length(px - u.bonfire.xy);
        let bf_fall = pow(clamp(1.0 - bf_d / 44.0, 0.0, 1.0), 2.0);
        let bf_q = quantize_dither(bf_fall, 6.0, wpx);
        let bf_core = clamp(1.0 - bf_d / 3.2, 0.0, 1.0);
        add += vec3<f32>(1.00, 0.58, 0.22) * bf_q * 0.14 * u.bonfire.z * pool_gain;
        add += vec3<f32>(2.10, 1.25, 0.45) * (bf_core * bf_core) * (0.45 + bloom * 0.55) * u.bonfire.z * (night + tw * 0.55);

        // Bioluminescent Glowcap cluster A (cyan-teal quantized pool + tiny HDR cap core).
        let cr_d = length(px - u.lights_a.xy);
        let cr_fall = pow(clamp(1.0 - cr_d / 30.0, 0.0, 1.0), 2.0);
        let cr_q = quantize_dither(cr_fall, 6.0, wpx);
        let cr_core = clamp(1.0 - cr_d / 3.5, 0.0, 1.0);
        add += vec3<f32>(0.22, 0.85, 1.00) * cr_q * 0.15 * pulse * pool_gain;
        add += vec3<f32>(0.30, 1.60, 2.10) * (cr_core * cr_core) * (0.45 + bloom * 0.65) * pulse * (0.25 + 0.75 * night + 0.35 * tw);

        // Bioluminescent Glowcap cluster B.
        let l1_d = length(px - u.lights_a.zw);
        let l1_f = 0.90 + 0.10 * sin(t * 2.8 + 1.4);
        let l1_fall = pow(clamp(1.0 - l1_d / 30.0, 0.0, 1.0), 2.0);
        let l1_q = quantize_dither(l1_fall, 6.0, wpx);
        let l1_core = clamp(1.0 - l1_d / 3.5, 0.0, 1.0);
        add += vec3<f32>(0.22, 0.85, 1.00) * l1_q * 0.15 * l1_f * pool_gain;
        add += vec3<f32>(0.30, 1.60, 2.10) * (l1_core * l1_core) * (0.45 + bloom * 0.65) * l1_f * (0.25 + 0.75 * night + 0.35 * tw);

        // Second warm light: shore lantern B in the lab (z = 0, its own slow pulse) or the
        // second campfire in the open world (z = flicker × weather × time-of-day strength).
        let l2_d = length(px - u.lights_b.xy);
        let l2_f = select(0.92 + 0.08 * sin(t * 5.2 + 4.3), u.lights_b.z, u.lights_b.z > 0.001);
        let l2_fall = pow(clamp(1.0 - l2_d / 44.0, 0.0, 1.0), 2.0);
        let l2_q = quantize_dither(l2_fall, 6.0, wpx);
        let l2_core = clamp(1.0 - l2_d / 3.2, 0.0, 1.0);
        add += vec3<f32>(1.00, 0.60, 0.24) * l2_q * 0.14 * l2_f * pool_gain;
        add += vec3<f32>(2.10, 1.25, 0.45) * (l2_core * l2_core) * (0.45 + bloom * 0.55) * l2_f * (night + tw * 0.55);

    }

    return vec4<f32>(add, 1.0);
}
