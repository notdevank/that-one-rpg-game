import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Unified Shadow Mask Emitter — rendered into the offscreen `Rgba8Unorm` shadow-mask target
// (one pass per view, `BlendOperation::Max`, `Msaa::Off`, nearest-sampled).
//
// Research-backed design:
//   - Per-pixel affine (sheared) silhouette projection of each sprite's actual opaque art
//     (skipping baked `base_offset_y` ground-shadow rows) — the analytic 2D equivalent of
//     Mytheria's upright shadow-only volumes.
//   - Smooth C1 `tanh`-saturated reach (`R_MAX=1.15`, `R_MIN=0.28`, `LENGTH=0.90`) with a
//     `0.24` vertical squash floor so sunrise/sunset shadows never collapse to 1-px needles
//     and moon handover flips direction cleanly while `light_strength` fades through 0.
//   - Channel packing (both Max-unioned across all emitters so overlapping shadows never
//     double-darken!):
//       R = cast silhouette coverage (0..1; rock cast masks keep soft interior arch fill)
//       G = soft analytic grounding contact ellipse (0..1; fades & shrinks with hop `lift`)
//   - Wind sway matches `foliage_sway.wesl` and `sprite_reflection.wesl` (world-space
//     travelling wave + 2-octave gust, continuous time, spatial-only pixel snap).
//
// Compositing runs ONCE in `shadow_composite.wesl` with a single linear Multiply pass.

struct SpriteShadowUniforms {
    // (shadow_mode, softness_px, opacity, perspective_y_scale)
    shadow_params: vec4<f32>,
    // (light_x, light_y, light_z, light_strength)
    light_dir: vec4<f32>,
    // (sprite_w_px, sprite_h_px, quad_w_px, quad_h_px)
    size_info: vec4<f32>,
    // (base_offset_y_px, hover_height_px, scale_x_flip, shadow_mode)
    // shadow_mode: 1 = visible-sprite silhouette (alpha cutoff 0.85) + contact ellipse;
    //              2 = rock cast mask (alpha IS coverage) + contact ellipse;
    //              3 = rock cast mask without central contact ellipse (split-foot arch).
    anchor_info: vec4<f32>,
    // (elapsed_secs, wind_strength, sway_amp_px, sway_phase)
    sway_info: vec4<f32>,
    // (sway_freq, sway_kind: 0 rigid / 1 tree / 2 bush, contact_ao_strength, sway_mode)
    sway_meta: vec4<f32>,
    // (shadow_r, shadow_g, shadow_b, foot_radius_px)
    shadow_color: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: SpriteShadowUniforms;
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

// World-space coherent breeze + 2-octave gust (identical to `foliage_sway.wesl`).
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

// Dappled canopy shadows: clumped leaf-gap holes anchored in sprite space (static over
// time, riding the sway with the tree) punched into tree cast shadows. The painted bright
// leaf clusters let more sun through and the trunk/base stays solid so the tree reads
// grounded. Returns 0.0 where a gap lets sunlight through, 1.0 where the shadow stays.
fn leaf_gap(px: vec2<f32>, h_norm: f32, lum: f32, seed: f32) -> f32 {
    let crown = smoothstep(0.24, 0.58, h_norm);
    let bright = smoothstep(0.16, 0.42, lum);
    let q = px / 6.0 + vec2<f32>(seed * 37.0, seed * 17.0);
    let clump = vnoise(q) * 0.72 + vnoise(q * 2.1 + vec2<f32>(5.3, 9.1)) * 0.28;
    let threshold = crown * mix(0.30, 0.47, bright);
    return select(1.0, 0.0, clump < threshold);
}

// Returns (sx, sy): shadow offset in screen px per 1 px of sprite height above the foot.
// +x right, +y down. Smoothly saturates at horizon via tanh while keeping vertical squash >= 0.24.
fn shadow_offset_per_px(L: vec3<f32>) -> vec2<f32> {
    let ly = max(L.y, 0.04);
    let hlen = max(length(L.xz), 0.0001);
    let cot = hlen / ly;

    let R_MAX = 1.45;
    let R_MIN = 0.32;
    let LENGTH = 1.08;
    let reach = clamp(R_MAX * tanh(cot / R_MAX), R_MIN, R_MAX) * LENGTH;

    let away = -L.xz / hlen;
    var v = away * reach;
    v.x = clamp(v.x, -1.25, 1.25);
    let sgn = select(-1.0, 1.0, v.y >= 0.0);
    v.y = sgn * clamp(abs(v.y), 0.28, 1.05);
    return v;
}

// Analytic soft contact ellipse; shrinks and fades smoothly as the sprite lifts (hop/fall).
fn contact_coverage(p: vec2<f32>, lift: f32, foot_rx: f32) -> f32 {
    let rx_base = max(foot_rx, 2.5);
    let grow = clamp(lift / (2.0 * rx_base), 0.0, 1.0);
    let rx = rx_base * mix(1.0, 0.70, grow);
    let ry = rx_base * 0.42 * mix(1.0, 0.70, grow);
    let d = length(vec2<f32>(p.x / rx, p.y / ry));
    if (d > 1.0) {
        return 0.0;
    }
    let soft = 1.0 - smoothstep(0.55, 1.0, d);
    return soft * mix(1.0, 0.40, grow);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let mode = u.shadow_params.x;
    if (mode < 0.5) {
        discard;
    }

    let sw = max(u.size_info.x, 1.0);
    let sh = max(u.size_info.y, 1.0);
    let qw = max(u.size_info.z, 1.0);
    let qh = max(u.size_info.w, 1.0);

    let base_off = clamp(u.anchor_info.x, 0.0, sh * 0.35);
    let hover = u.anchor_info.y;
    let flip = u.anchor_info.z;

    // Ground offset in virtual pixels from sprite's true ground line (+x right, +y DOWN).
    let gx = (in.uv.x - 0.5) * qw;
    let gy = (in.uv.y - 0.5) * qh;
    // Recover the sprite's ground anchor in world Y-up coordinates for coherent wind.
    let world_base = in.world_position.xy - vec2<f32>(gx, -gy);

    let light = normalize(u.light_dir.xyz);
    let k = shadow_offset_per_px(light);
    let body_h = max(sh - base_off, 1.0);

    // Inverse affine transform: ground = foot + (src_x + h_total * k.x, h_total * k.y).
    var cast_hit = 0.0;
    let h_total = gy / k.y;
    let h_local = h_total - hover;

    if (h_local >= 0.0 && h_local <= body_h) {
        let h_norm = clamp(h_local / body_h, 0.0, 1.0);

        let t = u.sway_info.x;
        let wind = u.sway_info.y;
        let amp_px = u.sway_info.z;
        let freq = max(u.sway_meta.x, 0.05);
        let kind = u.sway_meta.y;
        let sway_mode = u.sway_meta.w;

        var sway_dx = 0.0;
        if (sway_mode > 0.5 && kind > 0.5 && kind < 2.5) {
            let h0 = select(0.0, 0.32, kind < 1.5);
            sway_dx = wind_disp_x(world_base, t, amp_px, wind, kind, freq) * bend_weight(h_norm, h0);
            if (sway_mode < 1.5) {
                sway_dx = round(sway_dx);
            }
        }

        let src_x = (gx - h_total * k.x) - sway_dx;
        let su = (src_x * flip) / sw + 0.5;
        // Skip baked translucent ground-shadow rows below `base_off`.
        let sv = (sh - base_off - h_local) / sh;

        if (su >= 0.0 && su <= 1.0 && sv >= 0.0 && sv <= 1.0) {
            let spr = textureSampleLevel(sprite_tex, sprite_sampler, vec2<f32>(su, sv), 0.0);
            let a = spr.a;
            if (u.anchor_info.w > 1.5) {
                // Rock cast mask: alpha IS the shadow coverage (opaque shell = 1, soft arch fill < 1).
                if (a > 0.004) {
                    cast_hit = a;
                }
            } else if (a >= 0.85) {
                var hit = 1.0;
                if (kind > 0.5 && kind < 1.5) {
                    let lum = dot(spr.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
                    let seed = hash21(floor(world_base * 0.25));
                    hit = leaf_gap(vec2<f32>(su * sw, sv * sh), h_norm, lum, seed);
                }
                cast_hit = hit;
            }
        }
    }

    // Rock ground-contact lip: just above the base line (`gy < 0`), grounded footprint
    // columns (mask solid 255 at the base row) keep full cast coverage so rounded bottoms
    // and buried cut edges show the shadow right up to the silhouette instead of a bright
    // gap. Arch / split-foot openings (soft 128 fill at the base row) are skipped.
    if (gy < 0.0 && u.anchor_info.w > 1.5) {
        let lip_rows = max(8.0, round(body_h * 0.16));
        if (gy >= -lip_rows) {
            let su_b = gx / sw + 0.5;
            let sv_b = (sh - base_off - 0.5) / sh;
            if (su_b >= 0.0 && su_b <= 1.0) {
                let base_a = textureSampleLevel(sprite_tex, sprite_sampler, vec2<f32>(su_b, sv_b), 0.0).a;
                if (base_a >= 0.99) {
                    cast_hit = max(cast_hit, base_a);
                }
            }
        }
    }

    // Soft analytic contact ellipse in channel G (separate from R so composite applies ~0.14 AO).
    var contact_hit = 0.0;
    if (u.sway_meta.z > 0.05 && u.anchor_info.w < 2.5) {
        let foot_rx = max(u.shadow_color.w, 2.0) * 0.72;
        contact_hit = contact_coverage(vec2<f32>(gx, gy), hover, foot_rx);
    }

    if (cast_hit <= 0.001 && contact_hit <= 0.001) {
        discard;
    }

    // R = union cast coverage, G = union soft contact coverage (`BlendOperation::Max`).
    return vec4<f32>(cast_hit, contact_hit, 0.0, 1.0);
}
