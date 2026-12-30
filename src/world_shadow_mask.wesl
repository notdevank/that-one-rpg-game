import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Offscreen world-heightfield shadow mask (480x270), rendered by `WorldFxPlugin` before the
// main camera. Channel packing:
//   R = shadow coverage (0 = lit, 1 = shadowed; fractional at penumbra edges)
//   G = contact closeness (1 = blocker right at ground contact / short reach, 0 = tall crown
//       or far blocker -> wider penumbra in the world-shader composite)
//   B = unused, A = 1
// The height field is marched densely along the sun/moon direction (<= 1.5 virtual px per
// sample) so long low-sun shadows stay continuous instead of breaking into step-sized dots.
// The world shader composites this mask ONCE with a contact-hardening Gaussian blur and then
// quantises the result with a 4-level ordered 4x4 Bayer dither so the penumbra reads as classic
// pixel-art halftone stipple.

struct WorldShadowMaskUniforms {
    // (elapsed_secs, view_w, view_h, perspective_y_scale)
    time_and_screen: vec4<f32>,
    // (light_x, light_y, light_z, light_strength) — sun by day, moon by night
    light_dir: vec4<f32>,
    // (max_height_px, unused, unused, unused)
    params: vec4<f32>,
    // (view_x, view_y, body_height_px, footprint_radius_px) — explorer cast shadow; height 0 off
    player_info: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: WorldShadowMaskUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var world_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var world_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let view_size = vec2<f32>(u.time_and_screen.y, u.time_and_screen.z);
    let px = floor(in.uv * view_size);
    let pos = px + 0.5;
    let dims = vec2<i32>(i32(u.time_and_screen.y), i32(u.time_and_screen.z));
    let px_i = clamp(vec2<i32>(px), vec2<i32>(0, 0), dims - vec2<i32>(1, 1));
    let y_scale = u.time_and_screen.w;

    let light = normalize(u.light_dir.xyz);
    let lstr = u.light_dir.w;
    if (lstr < 0.01 || light.y < 0.02) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let self_w = textureLoad(world_tex, px_i, 0);
    let h = self_w.r * 255.0;
    let max_h = max(u.params.x, 1.0);

    // Ground-projected travel per 1 px of ray height: a blocker `th` px above the ground is
    // reached `th * march` away along the sun direction (with the 3/4 y foreshortening).
    let sun_up = max(light.y, 0.12);
    let march = vec2<f32>(light.x, light.z * y_scale) / sun_up;
    let step_px = length(march);
    // Sub-sample each height unit so no ray step exceeds 1.5 virtual px. The old single step
    // per height unit jumped ~6 px at low sun, aliasing long shadows into dotted holes and
    // detached patches. Work per pixel is capped; at very low sun the light strength already
    // fades shadows out.
    let subs = clamp(ceil(step_px / 1.5), 1.0, 8.0);
    let dt = 1.0 / subs;
    let total_steps = min(i32(ceil(max_h * subs)), 144);

    var hit = 0.0;
    var closeness = 0.0;
    for (var i: i32 = 1; i <= total_steps; i = i + 1) {
        let th = f32(i) * dt;
        let sp = pos + march * th;
        if (sp.x < 0.0 || sp.y < 0.0 || sp.x >= view_size.x || sp.y >= view_size.y) {
            break;
        }
        let sw = textureLoad(world_tex, vec2<i32>(floor(sp)), 0);
        let sh = sw.r * 255.0;
        let ray_h = h + th;
        if (sh > ray_h) {
            // Fractional coverage over ~1.5 px of penetration softens the silhouette before
            // the composite blur so edges are silky instead of binary stair-steps.
            hit = clamp((sh - ray_h) / 1.5, 0.0, 1.0);
            let rise = clamp((sh - h) / max_h, 0.0, 1.0);
            let reach = clamp(th / max_h, 0.0, 1.0);
            closeness = 1.0 - clamp(0.70 * rise + 0.40 * reach, 0.0, 1.0);
            break;
        }
    }
    // ---- Dynamic player cast shadow --------------------------------------------
    // The explorer's ground footprint is swept from just behind the feet away from the
    // sun/moon along the same ground projection the heightfield march uses, forming a capsule
    // (short at noon, long at low sun, capped). It then goes through the same contact-hardening
    // blur + 4-level ordered dither as the world shadows, so the player's shadow swings with
    // the sun/moon and matches the world shadow style. Starting 3 px behind the feet keeps the
    // cast shadow off the player's own boots; the soft contact sprite grounds the feet.
    let pi = u.player_info;
    if (pi.z > 0.5 && pi.w > 0.5) {
        let march_len = max(length(march), 0.0001);
        let travel = min(pi.z, 64.0 / march_len);
        let dir = march / march_len;
        let origin = pi.xy - dir * 3.0;
        let seg = -(march * travel);
        let seg_len2 = max(dot(seg, seg), 0.0001);
        let tt = clamp(dot(pos - origin, seg) / seg_len2, 0.0, 1.0);
        let center = origin + seg * tt;
        let d = pos - center;
        // Ground footprint ellipse (3/4 top-down view: wider than deep).
        let rr = vec2<f32>(pi.w, pi.w * 0.52);
        let q = length(d / rr);
        let p_cov = clamp((1.04 - q) * 3.0, 0.0, 1.0);
        if (p_cov > 0.001) {
            let p_close = 1.0 - tt * 0.72;
            if (p_cov > hit) {
                hit = p_cov;
                closeness = p_close;
            } else {
                closeness = max(closeness, p_close);
            }
        }
    }
    return vec4<f32>(hit, clamp(closeness, 0.0, 1.0), 0.0, 1.0);
}
