import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Planar Sprite Reflection Emitter — rendered into the offscreen reflection target
// (`REFLECTION_LAYER = 7`, normal alpha blend, clear transparent) directly underneath every
// prop, water rock, shore stone, reed clump, and the explorer.
//
// Shares the EXACT same world-space travelling-wave wind + gust formula and continuous clock
// as `foliage_sway.wesl` and `sprite_shadow.wesl` so reflections sway in lockstep with trees
// and reeds above water.

struct SpriteReflectionUniforms {
    // (elapsed_secs, wind_strength, sway_amp_px, sway_phase)
    sway_info: vec4<f32>,
    // (sway_freq, sway_kind: 0 rigid / 1 tree / 2 bush, sway_mode, enabled 0/1)
    sway_meta: vec4<f32>,
    // (sprite_w_px, sprite_h_px, quad_w_px, base_offset_y_px)
    size_info: vec4<f32>,
    // (flip_x, fade_power, emissive_boost, unused)
    refl_params: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: SpriteReflectionUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sprite_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var sprite_sampler: sampler;

const TAU: f32 = 6.2831853;

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + vec3<f32>(33.33));
    return fract((q.x + q.y) * q.z);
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

fn wind_disp_x(world_base: vec2<f32>, t: f32, amp_px: f32, wind: f32, kind: f32, freq: f32) -> f32 {
    let wdir = normalize(vec2<f32>(0.94, 0.34));
    let lambda = select(175.0, 225.0, kind < 1.5);
    let speed = select(52.0, 66.0, kind < 1.5) * max(freq, 0.05);
    let k = TAU / lambda;
    let phase = dot(wdir, world_base) * k - t * speed * k;
    let jitter = (hash21(floor(world_base * 0.25)) - 0.5) * 0.4;
    let wave = sin(phase + jitter);
    let perp = vec2<f32>(-wdir.y, wdir.x);
    let ripple = sin(phase * 2.17 + jitter * 2.0 + dot(perp, world_base) * k * 1.5);
    let gust_scale = 1.0 / 380.0;
    let gp = world_base * gust_scale - wdir * (t * 110.0 * gust_scale);
    let g = vnoise(gp) * 0.75 + vnoise(gp * 2.03 + vec2<f32>(19.7, 7.3)) * 0.25;
    let gust = smoothstep(0.42, 0.80, g);
    let drive = clamp(0.55 * wave + 0.15 * ripple + 0.55 * gust, -1.0, 1.0);
    return wdir.x * (amp_px * wind * drive);
}

fn bend_weight(h: f32, h0: f32) -> f32 {
    let x = clamp((h - h0) / max(1.0 - h0, 0.0001), 0.0, 1.0);
    return x * x * (3.0 - 2.0 * x);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if (u.sway_meta.w < 0.5) {
        discard;
    }

    let sw = max(u.size_info.x, 1.0);
    let sh = max(u.size_info.y, 1.0);
    let qw = max(u.size_info.z, sw);
    let base_off = clamp(u.size_info.w, 0.0, sh * 0.6);
    // Start 1.5 px above `base_off` so water rocks don't mirror their 1px white foam row.
    let body_h = max(sh - base_off - 1.5, 1.0);
    let v_base = body_h / sh;

    // 0 at waterline contact line (top of quad), 1 at mirrored peak (bottom of quad).
    let h_norm = clamp(in.uv.y, 0.0, 1.0);
    let pad_x = (qw - sw) * 0.5;
    let qpx_x = in.uv.x * qw;
    let spx_x = qpx_x - pad_x;

    // Recover sprite waterline anchor in world Y-up coords (`uv.y = 0` is top of reflection quad).
    let world_base = vec2<f32>(
        in.world_position.x - (in.uv.x - 0.5) * qw,
        in.world_position.y + in.uv.y * (body_h * 0.78),
    );

    let t = u.sway_info.x;
    let wind = u.sway_info.y;
    let amp_px = u.sway_info.z;
    let freq = max(u.sway_meta.x, 0.05);
    let kind = u.sway_meta.y;
    let sway_mode = u.sway_meta.z;

    var dx = 0.0;
    if (sway_mode > 0.5 && kind > 0.5 && kind < 2.5) {
        let h0 = select(0.0, 0.32, kind < 1.5);
        dx = wind_disp_x(world_base, t, amp_px, wind, kind, freq) * bend_weight(h_norm, h0);
        if (sway_mode < 1.5) {
            dx = round(dx);
        }
    }

    let flip = select(1.0, -1.0, u.refl_params.x < 0.0);
    let su = ((spx_x - dx) - sw * 0.5) * flip / sw + 0.5;
    let sv = (1.0 - h_norm) * v_base;

    if (su < 0.0 || su > 1.0 || sv < 0.0 || sv > v_base) {
        discard;
    }

    let s = textureSampleLevel(sprite_tex, sprite_sampler, vec2<f32>(su, sv), 0.0);
    if (s.a < 0.85) {
        discard;
    }

    // Contact-strong vertical fade with subtle dark undercut right at the waterline.
    let fade_pow = max(u.refl_params.y, 0.5);
    let dist_fade = mix(1.0, 0.22, pow(h_norm, fade_pow));
    let undercut = mix(0.76, 1.0, smoothstep(0.0, 0.09, h_norm));
    let col = s.rgb * undercut * (1.0 + u.refl_params.z * 0.28);
    return vec4<f32>(col, dist_fade);
}
