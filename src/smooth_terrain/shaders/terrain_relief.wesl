import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Terrain Relief Surface Pass (under every sprite, above water).
//
// Research-backed cleanup:
//   - Cliff shadows now feed into the SINGLE linear Multiply union in `shadow_composite.wesl`
//     (zero double-darkening puddles); the composite quantises the mask with a world-anchored
//     4-level ordered Bayer halftone so the shadow edge reads as classic pixel-art stipple.
//   - Surface pass keeps crisp cliff-base contact AO and stepped rock/cliff form + sun-catch
//     shading strictly on elevated rock/cliff pixels, quantised with a world-anchored 4x4
//     Bayer dither so rock shading gets that chunky pixel-art halftone ramp (flat grass/sand
//     keep their clean painted palette untouched).

struct TerrainReliefUniforms {
    // (elapsed, view_w, view_h, y_scale = 1.0)
    time_and_screen: vec4<f32>,
    // (light_x, light_y, light_z, light_strength) — sun by day, moon by night
    sun_dir: vec4<f32>,
    // (day_factor, twilight_factor, night_factor, unused)
    mood: vec4<f32>,
    // (shadow_strength, ao_strength, form_strength, sun_catch_strength)
    fx_strength: vec4<f32>,
    // (active 0/1, pass_id 0 surface / 1 unused, view_origin_x, view_origin_y)
    params: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: TerrainReliefUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var world_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var world_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var shadow_mask_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var shadow_mask_sampler: sampler;

fn height_at(p: vec2<i32>, dims: vec2<i32>) -> f32 {
    if (p.x < 0 || p.y < 0 || p.x >= dims.x || p.y >= dims.y) {
        return 0.0;
    }
    return textureLoad(world_tex, p, 0).r * 255.0;
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels so the
// pixel-art halftone stays locked to the cliff while the camera scrolls.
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
    if (u.params.x < 0.5 || u.params.y >= 0.5) {
        discard;
    }

    let view_size = vec2<f32>(u.time_and_screen.y, u.time_and_screen.z);
    let dims = vec2<i32>(i32(u.time_and_screen.y), i32(u.time_and_screen.z));
    let px = floor(in.uv * view_size);
    let px_i = clamp(vec2<i32>(px), vec2<i32>(0, 0), dims - vec2<i32>(1, 1));
    let y_scale = u.time_and_screen.w;
    // World-anchored screen-pixel coords for camera-independent ordered dither.
    let wpx = px_i + vec2<i32>(i32(round(u.params.z)), i32(round(u.params.w)));
    let bayer = bayer4(wpx);

    let sun = normalize(u.sun_dir.xyz);
    let lstr = clamp(u.sun_dir.w, 0.0, 1.0);
    let day = clamp(u.mood.x, 0.0, 1.0);

    let self_w = textureLoad(world_tex, px_i, 0);
    let h = self_w.r * 255.0;
    let kind = self_w.b * 255.0;
    let elevated = step(0.5, self_w.a);
    let is_rock = kind > 1.5 && kind < 2.5;

    var premul = vec3<f32>(0.0);
    var trans = 1.0;

    // Subtle crisp cliff-base contact AO (8 dirs x 2 tight radii — hugs walls without blotching open grass).
    let ao_strength = u.fx_strength.y;
    if (ao_strength > 0.01) {
        var dirs = array<vec2<f32>, 8>(
            vec2<f32>(1.0, 0.0), vec2<f32>(0.707, 0.707),
            vec2<f32>(0.0, 1.0), vec2<f32>(-0.707, 0.707),
            vec2<f32>(-1.0, 0.0), vec2<f32>(-0.707, -0.707),
            vec2<f32>(0.0, -1.0), vec2<f32>(0.707, -0.707),
        );
        var occ = 0.0;
        for (var i: i32 = 0; i < 8; i = i + 1) {
            let d = dirs[i];
            let p1 = px_i + vec2<i32>(i32(round(d.x * 2.0)), i32(round(d.y * 2.0)));
            let p2 = px_i + vec2<i32>(i32(round(d.x * 5.0)), i32(round(d.y * 5.0)));
            let dh1 = max(height_at(p1, dims) - h, 0.0);
            let dh2 = max(height_at(p2, dims) - h, 0.0);
            occ += clamp((dh1 - 1.5) / 14.0, 0.0, 1.0) * 0.65;
            occ += clamp((dh2 - 3.0) / 22.0, 0.0, 1.0) * 0.35;
        }
        let ao = clamp(occ / 8.0, 0.0, 1.0);
        // Ordered-dither AO into 4 halftone levels (classic stippled rock-base shade).
        let ao_q = dither_q(ao, 1.0 / 3.0, bayer);
        let ao_a = ao_q * ao_strength * 0.24;
        if (ao_a > 0.004) {
            // Cool indigo-umber shadow instead of flat black mud.
            let ao_col = vec3<f32>(0.04, 0.05, 0.11);
            premul += trans * ao_col * ao_a;
            trans *= 1.0 - ao_a;
        }
    }

    // Gentle stepped rock/cliff-face normal shading & warm sun / cool moon catch ONLY on cliffs.
    if (is_rock && elevated > 0.5 && (u.fx_strength.z > 0.01 || u.fx_strength.w > 0.01)) {
        let hx = height_at(px_i + vec2<i32>(1, 0), dims) - height_at(px_i - vec2<i32>(1, 0), dims);
        let hy = height_at(px_i + vec2<i32>(0, 1), dims) - height_at(px_i - vec2<i32>(0, 1), dims);
        let n = normalize(vec3<f32>(-hx * 0.55, 1.0, -hy * 0.55 * y_scale));
        let ndl = dot(n, sun);
        // Ordered-dithered form shade on faces turned away from the sun.
        let away = smoothstep(-0.08, -0.58, ndl);
        let away_q = dither_q(away, 1.0 / 3.0, bayer);
        let form_a = away_q * u.fx_strength.z * (0.14 + 0.10 * lstr);
        if (form_a > 0.004) {
            let shade_col = vec3<f32>(0.06, 0.07, 0.16);
            premul += trans * shade_col * form_a;
            trans *= 1.0 - form_a;
        }
        // Subtle stepped warm sun / cool moon rim catch on sunlit rock crests.
        let catch_t = smoothstep(0.50, 0.80, ndl);
        let catch_q = dither_q(catch_t, 0.5, bayer);
        let catch_a = catch_q * u.fx_strength.w * lstr * 0.16;
        if (catch_a > 0.004) {
            let catch_col = mix(vec3<f32>(0.55, 0.72, 1.0), vec3<f32>(1.0, 0.88, 0.62), day);
            premul += trans * catch_col * catch_a;
            trans *= 1.0 - catch_a;
        }
    }

    let total_a = 1.0 - trans;
    if (total_a < 0.002) {
        discard;
    }
    return vec4<f32>(premul / total_a, total_a);
}
