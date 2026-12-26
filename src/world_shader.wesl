import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// World-FX shader (Pond testbed), rendered as TWO alpha-blended overlay passes sharing one
// material/shader. `fx_light.w` selects the pass:
//   pass 0 (surface layer, z below sprites): contact AO, wet-sand / wet-rock / puddle skybox
//           reflections, cool sky fill + horizon rim + warm sun dapple on elevated objects.
//   pass 1 (shadow layer, z above sprites): real height-field sun shadows (with leaf-gap dapple
//           and wind sway), drifting cloud shadows and far-edge sky-horizon haze.
// Pass 1 legitimately darkens characters/fish/particles standing in shade; pass 0 stays under
// sprites so reflections/AO/object lighting never paint over them.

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

fn height_at(p: vec2<i32>, dims: vec2<i32>) -> f32 {
    if (p.x < 0 || p.y < 0 || p.x >= dims.x || p.y >= dims.y) {
        return 0.0;
    }
    return textureLoad(world_tex, p, 0).r * 255.0;
}

// Leaf-gap + wind pattern inside a tree canopy (2px clusters, 6 FPS steps).
fn canopy_gaps(p: vec2<f32>, t: f32) -> f32 {
    let tq = floor(t * 6.0) / 6.0;
    let sway = vec2<f32>(
        sin(tq * 1.35 + p.y * 0.085) * 1.7 + sin(tq * 0.65 + p.y * 0.04 + 1.7) * 1.0,
        0.0,
    );
    let q = floor(p + sway);
    let a = hash21(floor(q * 0.5) + vec2<f32>(3.1, 7.7));
    let b = hash21(floor(q * 0.25) + vec2<f32>(11.3, 5.9));
    return a * 0.66 + b * 0.34;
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

    // Sky-derived ambient colours shared by both passes.
    let sky_up = sample_sky(vec3<f32>(0.0, 1.0, 0.0));
    let horizon_dir = sky_sample_dir(normalize(vec3<f32>(0.0, 0.12, -1.0)));
    let sky_hor = sample_sky(horizon_dir);
    let shadow_col = sky_up * 0.20 + sky_hor * 0.045;
    // Cloud shade is the same dark sky-ambient family as tree shadows (never lit sky blue).
    let cloud_col = sky_up * 0.16 + sky_hor * 0.035;

    // Premultiplied "over" accumulation: final (premul / A, A) matches sequential mixes over the
    // already-rendered world under standard alpha blending.
    var premul = vec3<f32>(0.0);
    var trans = 1.0;

    if (pass_id < 0.5) {
        // ===================== SURFACE PASS (below sprites) =====================
        let is_puddle = kind > 3.5 && kind < 4.5;

        // ---- Contact ambient occlusion from the height field ----
        var ao_acc = 0.0;
        for (var i: i32 = 0; i < 8; i = i + 1) {
            let ang = f32(i) * 0.7853982 + 0.3926991;
            let dir = vec2<f32>(cos(ang), sin(ang));
            let h_near = height_at(vec2<i32>(floor(pos + dir * 2.5)), dims);
            let h_far = height_at(vec2<i32>(floor(pos + dir * 5.5)), dims);
            let o_near = clamp((h_near - h - 0.5) / 7.5, 0.0, 1.0);
            let o_far = clamp((h_far - h - 0.5) / 16.5, 0.0, 1.0);
            ao_acc += max(o_near, o_far);
        }
        // Mainly a grounding cue on the ground/water below raised geometry.
        let ao = clamp(ao_acc / 8.0, 0.0, 1.0) * (1.0 - 0.65 * elevated);
        let ao_a = clamp(ao * u.fx_strength.y, 0.0, 0.85);
        premul += trans * (shadow_col * 0.85) * ao_a;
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

        // ---- Cool sky fill + horizon rim + warm sun dapple on elevated objects ----
        if (elevated > 0.5) {
            let hx =
                height_at(px_i + vec2<i32>(1, 0), dims) - height_at(px_i - vec2<i32>(1, 0), dims);
            let hy =
                height_at(px_i + vec2<i32>(0, 1), dims) - height_at(px_i - vec2<i32>(0, 1), dims);
            let n = normalize(vec3<f32>(-hx * 0.55, 1.0, -hy * 0.55 * y_scale));
            let up = clamp(n.y, 0.0, 1.0);
            let rim = pow(1.0 - up, 2.0);
            var obj_col = mix(sky_up * 0.92, sky_hor * 0.86, clamp(rim * 1.25, 0.0, 1.0));
            var obj_a = u.fx_light.y * (0.03 + 0.10 * up + 0.13 * rim);
            // Warm sunlit crown: clean stepped highlight on sun-facing slopes (self-shadowing and
            // its dappled ground shadows come from the shadow pass) — no speckle on the crowns.
            let ndl = max(dot(n, sun), 0.0) * day;
            let crown = step(0.28, ndl) * 0.5 + step(0.62, ndl) * 0.5;
            let sun_col = mix(
                srgb_rgb(176.0, 202.0, 255.0),
                srgb_rgb(255.0, 232.0, 168.0),
                clamp(day * 1.5 - 0.15, 0.0, 1.0),
            );
            let sun_a = u.fx_light.z * (ndl * 0.08 + crown * select(0.07, 0.18, is_canopy));
            obj_col = mix(
                obj_col,
                sun_col,
                clamp(sun_a / max(obj_a + sun_a, 0.001), 0.0, 1.0),
            );
            obj_a = clamp(obj_a + sun_a, 0.0, 0.80);
            premul += trans * obj_col * obj_a;
            trans *= 1.0 - obj_a;
        }
    } else {
        // ===================== SHADOW PASS (above sprites) =====================
        // ---- Real-time sun shadow: march the height field toward the sun ----
        var shadow = 0.0;
        if (day > 0.01) {
            let sun_up = max(sun.y, 0.12);
            let march = vec2<f32>(sun.x, sun.z * y_scale) / sun_up;
            // Max baked height is ~19px (tree canopies); 32 steps leaves headroom for future props.
            for (var i: i32 = 1; i <= 32; i = i + 1) {
                let th = f32(i);
                let sp = pos + march * th;
                if (sp.x < 0.0 || sp.y < 0.0 || sp.x >= view_size.x || sp.y >= view_size.y) {
                    break;
                }
                let sw = textureLoad(world_tex, vec2<i32>(floor(sp)), 0);
                let sh = sw.r * 255.0;
                if (sh > h + th) {
                    let skind = sw.b * 255.0;
                    if (skind > 0.5 && skind < 1.5 && h < 0.5) {
                        // Leaf gaps only dapple shadows that land on ground / water / low props.
                        // Elevated pixels (canopy crowns, boulders) self-shadow as solid volumes
                        // so crowns keep their clean cel-shaded lobes. Thicker canopy (A) = fewer gaps.
                        let gap_thresh = 0.66 + 0.24 * sw.a;
                        if (canopy_gaps(sp, t) > gap_thresh) {
                            continue;
                        }
                    }
                    shadow = 1.0;
                    break;
                }
            }
        }
        shadow *= day;

        // ---- Real-time cloud shadows: cast by the SAME 3D cloud volume rendered in the sky ----
        // `sky_pass.wesl` (mode 1) marches the volumetric cloud field along the sun/moon light
        // direction from every ground point into `cloud_shadow_tex`, so these shadows track the
        // moving 3D clouds visible in sky & water reflections exactly (and fade with the light).
        let cloud = textureSampleLevel(
            cloud_shadow_tex,
            cloud_shadow_sampler,
            (px + 0.5) / view_size,
            0.0,
        ).r;
        let cloud_a = clamp(cloud * u.fx_strength.z, 0.0, 0.90);
        premul += trans * cloud_col * cloud_a;
        trans *= 1.0 - cloud_a;

        // ---- Direct sun shadows ----
        let shadow_a = shadow * u.fx_strength.x;
        premul += trans * shadow_col * shadow_a;
        trans *= 1.0 - shadow_a;

        // ---- Horizon haze toward the far (top) edge of the world ----
        let top_t = 1.0 - clamp(pos.y / view_size.y, 0.0, 1.0);
        let haze_a = u.fx_strength.w * 0.115 * ramp(0.50, 1.0, top_t);
        let haze_col = sky_hor * 0.92 + sky_up * 0.12;
        premul += trans * haze_col * haze_a;
        trans *= 1.0 - haze_a;

        // ---- Night ambience: the world dims to cool moonlit blues under the night sky ----
        // Water reflections, stars, moon glints and the lit sky are dimmed together by the same
        // grade so the night scene stays coherent while the bright moon/stars still read through.
        let night = clamp(u.sky_rot.w, 0.0, 1.0);
        let night_a = night * 0.58;
        let night_col = sky_hor * 0.10 + sky_up * 0.35;
        premul += trans * night_col * night_a;
        trans *= 1.0 - night_a;
    }

    let total_a = 1.0 - trans;
    if (total_a < 0.0005) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return vec4<f32>(premul / total_a, total_a);
}
