import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Offscreen terrain heightfield shadow mask (`Rgba8Unorm`, 1 texel = 1 world px, nearest).
//
// Research-backed screen-px-bounded ray march for the smooth-terrain 3/4 projection
// `screen_y = world_y - z` (z = elevation px, light = (x east, y up, z south)):
//   - Steps by 1 virtual pixel in screen space (bounded by view diameter, max 384 steps).
//   - Start bias `1.5 px` prevents self-shadow acne.
//   - Early-out when `deficit > 2.0 px` (already fully occluded).
//   - Outputs smooth 0..1 coverage; `shadow_composite.wesl` quantises it with a world-anchored
//     4-level ordered Bayer halftone and unions it with sprite shadows in ONE linear multiply.

struct ReliefMaskUniforms {
    // (elapsed_secs, view_w, view_h, y_scale = 1.0)
    time_and_screen: vec4<f32>,
    // (light_x, light_y, light_z, light_strength) — sun by day, moon by night
    light_dir: vec4<f32>,
    // (max_height_px, unused, unused, unused)
    params: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: ReliefMaskUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var world_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var world_sampler: sampler;

fn height_px(p: vec2<i32>, dims: vec2<i32>) -> f32 {
    if (p.x < 0 || p.y < 0 || p.x >= dims.x || p.y >= dims.y) {
        return 0.0;
    }
    return textureLoad(world_tex, p, 0).r * 255.0;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let view_size = vec2<f32>(u.time_and_screen.y, u.time_and_screen.z);
    let dims = vec2<i32>(i32(u.time_and_screen.y), i32(u.time_and_screen.z));
    let px = floor(in.uv * view_size);
    let pos = px + vec2<f32>(0.5);
    let px_i = clamp(vec2<i32>(px), vec2<i32>(0, 0), dims - vec2<i32>(1, 1));

    let light = normalize(u.light_dir.xyz);
    let lstr = u.light_dir.w;
    if (lstr < 0.02 || light.y < 0.05) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let z0 = height_px(px_i, dims);
    let ly = max(light.y, 0.05);
    // Screen px moved per 1 px of vertical rise toward the light.
    let march = vec2<f32>(light.x / ly, light.z / ly - 1.0);
    let inv = 1.0 / max(length(march), 0.001); // vertical height gain per 1 px of screen travel
    let dir = march * inv;                     // unit screen direction toward light

    var deficit = 0.0;
    var s = 1.5; // start bias: avoids self-hit / acne
    for (var i: i32 = 0; i < 384; i = i + 1) {
        let q = pos + dir * s;
        if (q.x < 0.0 || q.y < 0.0 || q.x >= view_size.x || q.y >= view_size.y) {
            break;
        }
        let zq = height_px(vec2<i32>(floor(q)), dims);
        deficit = max(deficit, zq - (z0 + s * inv));
        if (deficit > 2.0) {
            break;
        }
        s += 1.0;
    }

    // Smooth 0..1 coverage; the composite applies the world-anchored 4x4 Bayer dither so the
    // halftone edge stays crisp and camera-independent.
    let cov = clamp(deficit / 2.0, 0.0, 1.0);
    return vec4<f32>(cov, cov, 0.0, 1.0);
}
