import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Single-Pass Unified Shadow Composite (Linear Multiply Blend)
// Combines THREE shadow sources into ONE union opacity before multiplying ONCE onto the
// linear scene target (zero double-darkening puddles!) and quantises soft masks with a
// world-anchored 4x4 ordered Bayer dither for classic pixel-art halftone penumbrae:
//   - R of `shadow_mask_tex`: sprite/prop/explorer cast silhouette (Max-unioned)
//   - G of `shadow_mask_tex`: soft analytic contact ellipse (~0.14 AO, independent of sun)
//   - R of `relief_mask_tex`: screen-px-bounded terrain/cliff heightfield shadow (soft coverage)
//
// Formula: a = min(1 - (1 - a_cast)(1 - a_contact)(1 - a_cliff), 0.82)
//          out = mix(vec3(1.0), shadow_tint_linear, a)
//
// Modes (shadow_params.x):
//   0.0 = Off
//   1.0 = Crisp pixel-locked (default — snapped to virtual pixel centers, nearest taps)
//   2.0 = Dithered penumbra (5-tap micro-softening quantised by the 4x4 Bayer halftone)

struct ShadowCompositeUniforms {
    // (shadow_mode, softness_px, cast_alpha, cliff_enabled 0/1)
    shadow_params: vec4<f32>,
    // (mask_w, mask_h, light_strength, unused)
    view_info: vec4<f32>,
    // (shadow_tint_r, shadow_tint_g, shadow_tint_b, unused) — LINEAR multiply color
    // (authored in sRGB for hue-shifted shade preserving warm-umber outlines, converted once).
    shadow_tint: vec4<f32>,
    // (relief_origin_x, relief_origin_y, relief_w, relief_h) in screen px (y down).
    // When relief_w <= 0, cliff shadows are skipped (e.g. shader_lab or relief off).
    relief_rect: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: ShadowCompositeUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var shadow_mask_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var shadow_mask_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var relief_mask_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var relief_mask_sampler: sampler;

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels so the
// halftone sticks to the ground instead of crawling as the camera scrolls.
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

// Unbiased ordered-dither quantiser: snaps `x` to steps of `q` with a Bayer threshold so
// smooth shadow falloff turns into crisp 0 / 25 / 50 / 75 / 100 % pixel-art halftone dots.
fn dither_q(x: f32, q: f32, b: f32) -> f32 {
    let s = max(x, 0.0) / max(q, 0.0001);
    let lo = floor(s);
    return clamp((lo + step(b, s - lo)) * q, 0.0, 1.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let mode = u.shadow_params.x;
    if (mode < 0.5) {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }

    let lstr = clamp(u.view_info.z, 0.0, 1.0);
    let view = max(u.view_info.xy, vec2<f32>(1.0, 1.0));
    let texel = vec2<f32>(1.0 / view.x, 1.0 / view.y);
    let px_uv = (floor(in.uv * view) + vec2<f32>(0.5)) * texel;
    let screen_pos = vec2<f32>(in.world_position.x, -in.world_position.y);
    let bayer = bayer4(vec2<i32>(floor(screen_pos)));

    var cast_mask = 0.0;
    var contact_mask = 0.0;
    if (mode < 1.5) {
        // Crisp pixel-locked unified shadow silhouette (default).
        let s = textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, px_uv, 0.0);
        cast_mask = s.r;
        contact_mask = s.g;
    } else {
        // Gentle pixel-friendly 5-tap micro-softening on the cast channel only;
        // contact stays crisp and grounded underneath feet/roots/rocks.
        let soft = clamp(u.shadow_params.y, 0.25, 1.5);
        let r = max(round(soft), 1.0) * texel;
        let center = textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, px_uv, 0.0);
        var sum = center.r * 0.44;
        sum += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, px_uv + vec2<f32>(r.x, 0.0), 0.0).r * 0.14;
        sum += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, px_uv - vec2<f32>(r.x, 0.0), 0.0).r * 0.14;
        sum += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, px_uv + vec2<f32>(0.0, r.y), 0.0).r * 0.14;
        sum += textureSampleLevel(shadow_mask_tex, shadow_mask_sampler, px_uv - vec2<f32>(0.0, r.y), 0.0).r * 0.14;
        // Ordered-dither the softened penumbra into crisp halftone levels.
        cast_mask = dither_q(clamp(sum, 0.0, 1.0), 0.25, bayer);
        contact_mask = center.g;
    }
    // Contact ellipse falls off smoothly; dither it into 4 halftone steps (grounding AO).
    contact_mask = dither_q(contact_mask, 0.25, bayer);

    // Terrain/cliff heightfield shadow sampled in world screen pixels, then quantised with
    // the same 4x4 ordered halftone (classic stippled cliff shadow edge).
    var cliff_mask = 0.0;
    if (u.shadow_params.w > 0.5 && u.relief_rect.z > 1.0 && u.relief_rect.w > 1.0) {
        let r_uv = (screen_pos - u.relief_rect.xy) / u.relief_rect.zw;
        if (r_uv.x >= 0.0 && r_uv.y >= 0.0 && r_uv.x <= 1.0 && r_uv.y <= 1.0) {
            let r_dims = u.relief_rect.zw;
            let r_snapped = (floor(r_uv * r_dims) + vec2<f32>(0.5)) / r_dims;
            cliff_mask = dither_q(
                textureSampleLevel(relief_mask_tex, relief_mask_sampler, r_snapped, 0.0).r,
                0.25,
                bayer,
            );
        }
    }

    let cast_alpha = clamp(u.shadow_params.z, 0.0, 0.85);
    // Gate cast & cliff shadows by `light_strength` so the sun<->moon flip at L.y=0 never pops.
    // Keep morning/golden-hour shadows rich and readable while still fading cleanly through 0.
    let light_gate = smoothstep(0.02, 0.16, lstr) * (0.58 + 0.42 * lstr);
    let a_cast = cast_mask * cast_alpha * light_gate;
    let a_cliff = cliff_mask * cast_alpha * 0.78 * light_gate;
    // Subtle grounding contact shadow independent of sun angle/strength.
    let a_contact = contact_mask * 0.22;

    // 3-way union alpha: NEVER double-darkens overlapping cast + contact + cliff!
    var a = 1.0 - (1.0 - a_cast) * (1.0 - a_contact) * (1.0 - a_cliff);
    a = min(a, 0.82);

    if (a < 0.002) {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }

    let mult = mix(vec3<f32>(1.0), u.shadow_tint.rgb, a);
    return vec4<f32>(mult, 1.0);
}
