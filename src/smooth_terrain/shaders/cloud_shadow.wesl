import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Terrain Cloud Shadows — crisp cool-tinted translucent multiply (NO neutral grey mud,
// NO 13-tap blur haze!). Reads the raw `Rgba8Unorm` cloud-shadow map rendered by
// `sky_pass.wesl` mode 1 using snapped pixel-center lookups, quantises the coverage with a
// world-anchored 4-level ordered Bayer halftone (classic stippled cloud-shadow edges) and
// applies a cool linear multiply factor (`#9EC2F0` in sRGB -> `(0.342, 0.538, 0.870)`
// linear), reducing red most and blue least so grass, sand, and stone keep rich color.

struct CloudShadowUniforms {
    // (cloud_mode 0 off / 1 subtle / 2 soft, peak_opacity, overall_opacity, storm 0..1)
    params: vec4<f32>,
    // (cloud-map target_w, target_h, unused, unused)
    view_info: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: CloudShadowUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var cloud_shadow_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var cloud_shadow_sampler: sampler;

fn srgb_to_linear_ch(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels.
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

// Unbiased ordered-dither quantiser: snaps `x` to steps of `q` with a Bayer threshold.
fn dither_q(x: f32, q: f32, b: f32) -> f32 {
    let s = max(x, 0.0) / max(q, 0.0001);
    let lo = floor(s);
    return clamp((lo + step(b, s - lo)) * q, 0.0, 1.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if (u.params.x < 0.5 || u.params.y < 0.001 || u.params.z < 0.001) {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }

    let view = max(u.view_info.xy, vec2<f32>(1.0, 1.0));
    let texel = vec2<f32>(1.0 / view.x, 1.0 / view.y);
    let cuv = clamp((floor(in.uv * view) + vec2<f32>(0.5)) * texel, vec2<f32>(0.0), vec2<f32>(1.0));
    let cloud = clamp(textureSampleLevel(cloud_shadow_tex, cloud_shadow_sampler, cuv, 0.0).r, 0.0, 1.0);
    let wpx = vec2<i32>(i32(floor(in.world_position.x)), i32(floor(-in.world_position.y)));
    let cloud_d = dither_q(cloud, 0.25, bayer4(wpx));

    // Cool sky-shade multiply tint: sRGB #9EC2F0 -> linear (0.342, 0.538, 0.870).
    let clear_tint = vec3<f32>(
        srgb_to_linear_ch(0.62),
        srgb_to_linear_ch(0.76),
        srgb_to_linear_ch(0.94),
    );
    // Storm deck tint: sRGB #7E8EAB (slate) replaces the clear-day blue and adds a broad
    // low-opacity multiply shade so storms read across the whole ground even between clouds.
    let storm = clamp(u.params.w, 0.0, 1.0);
    let storm_tint = vec3<f32>(
        srgb_to_linear_ch(0.494),
        srgb_to_linear_ch(0.557),
        srgb_to_linear_ch(0.671),
    );
    let tint = mix(clear_tint, storm_tint, storm);
    let cov = clamp(
        cloud_d * clamp(u.params.y, 0.0, 0.85) * clamp(u.params.z, 0.0, 1.0) + storm * 0.26,
        0.0,
        0.84,
    );
    // Multiply blend: 1.0 leaves sunlit pixels untouched; tint cools & darkens cleanly.
    return vec4<f32>(mix(vec3<f32>(1.0), tint, cov), 1.0);
}
