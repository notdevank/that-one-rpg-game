import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Terrain Foliage & Prop Shader (research-backed ground-up rebuild)
//   - World-space coherent travelling-wave breeze + 2-octave gust field (continuous time,
//     single spatial pixel-snap so neighbours sway together like one wind field).
//   - Smooth C1 `bend_weight(h, h0)` (fixed tree trunks, zero kink at crown join).
//   - Smooth C1 player proximity brush (no `sign()` flip discontinuity).
//   - Per-pixel terrain occlusion depth test against the relief heightfield.
//   - Ordered-dithered 3-band rock silhouette bevel ONLY on rocks (pixel-art halftone facets;
//     preserves hand-painted foliage art!).
//   - OKLab outline-gated 1px rim light on canopies only (never on trunks, `#281c0d` outlines
//     or bright highlights!).
//   - Two-layer tree crowns: a front-layer quad (same sprite texture) only draws pixels below
//     a wavy tier-groove cut row, sways with a lagged phase and a calmer amplitude, so the
//     upper crown leads and the lower boughs trail behind it.
//   - Crisp HDR emissive strictly on glowcap caps / fire cores (drives tight bloom).

struct FoliageUniforms {
    // (elapsed_secs, wind_strength, wind_gust, sway_mode: 0 off / 1 pixel / 2 smooth)
    time_and_wind: vec4<f32>,
    // (sway_amp_px, sway_freq, phase_seed, kind: 0 rigid / 1 tree / 2 bush / 3 crystal / 4 fire)
    sway_params: vec4<f32>,
    // (sprite_w_px, sprite_h_px, quad_w_px, quad_h_px)
    size_info: vec4<f32>,
    // (player_rel_x_px, player_rel_y_px, push_radius_px, push_strength)
    player_push: vec4<f32>,
    // (light_x, light_y, light_z, light_strength)
    light_dir: vec4<f32>,
    // (rim_enabled, emissive_boost, night_factor, unused)
    fx_flags: vec4<f32>,
    // (r, g, b, alpha)
    tint: vec4<f32>,
    // (light_dx_px, light_dy_px, radius_px, intensity)
    point_light: vec4<f32>,
    // (r, g, b, unused)
    point_color: vec4<f32>,
    // (view_origin_x, view_origin_y, view_w, view_h) of the terrain elevation view
    occlusion_view: vec4<f32>,
    // (base_world_y, depth_bias_px, occluder_enabled, base_ground_z)
    occlusion_params: vec4<f32>,
    // (layer: 0 normal/back, 1 front crown layer, split_row_px, wave_phase, ground_rows)
    layer_info: vec4<f32>,
    // Stone-ramp swatches for the baked rock shading (linear RGB, darkest -> lightest).
    rock_ramp: array<vec4<f32>, 8>,
    // (ramp_len, 0, 0, 0): 0 hands a rock to the analytic fallback shading.
    rock_info: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: FoliageUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sprite_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var sprite_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var occlusion_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var occlusion_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var rock_data_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var rock_data_sampler: sampler;

const TAU: f32 = 6.2831853;
// Light pivot = 0.5 + 0.5 * (0.60 / sqrt(0.95^2 + 0.60^2)) - 0.01: maps a camera-facing rock
// face to ramp shift 0 (clean, un-dithered face) while balancing the outward-leaning bevel
// normals so sun-facing and shaded sides get equal ramp response.
const ROCK_LIGHT_LEVEL: f32 = 0.747033;

fn cbrt_s(x: f32) -> f32 {
    return sign(x) * pow(abs(x), 1.0 / 3.0);
}

fn oklab_l(c: vec3<f32>) -> f32 {
    let l = 0.4122214708 * c.r + 0.5363325363 * c.g + 0.0514459929 * c.b;
    let m = 0.2119034982 * c.r + 0.6806995451 * c.g + 0.1073969566 * c.b;
    let s = 0.0883024619 * c.r + 0.2817188376 * c.g + 0.6299787005 * c.b;
    return 0.2104542553 * cbrt_s(l) + 0.7936177850 * cbrt_s(m) - 0.0040720468 * cbrt_s(s);
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to sprite-local pixels so
// the dithered rock facet pattern stays locked to the rock (never shimmers or scrolls).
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

// Plateau-preserving ordered-dither quantiser: `x` snaps to one of `steps + 1` flat tones,
// and only values in a narrow window (`width` either side of halfway) get the 4x4 halftone
// stipple that bridges two neighbouring tones. Keeps flat painted faces clean while light
// transitions read as crisp pixel-art dithering.
fn dither_flat(x: f32, steps: f32, width: f32, b: f32) -> f32 {
    let s = clamp(x, 0.0, 1.0) * steps;
    let lo = min(floor(s), steps - 1.0);
    let f = s - lo;
    let steep = smoothstep(0.5 - width, 0.5 + width, f);
    return (lo + step(b, steep)) / steps;
}

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + dot(p3, p3.yzx + vec3<f32>(33.33));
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

// World-space travelling-wave breeze + 2-octave gust field (continuous time, zero 10Hz stutter).
// `freq` is the species' stiffness/tempo (pines slow and stiff, acacias light and quick) and
// `phase_lag` is the front-crown layer's delay relative to the back layer.
fn wind_disp_px(world_base: vec2<f32>, t: f32, amp_px: f32, wind: f32, kind: f32, freq: f32, phase_lag: f32) -> vec2<f32> {
    let wdir = normalize(vec2<f32>(0.94, 0.34));
    let lambda = select(175.0, 225.0, kind < 1.5);
    let speed = select(52.0, 66.0, kind < 1.5) * max(freq, 0.05);
    let k = TAU / lambda;
    let phase = dot(wdir, world_base) * k - t * speed * k + phase_lag;
    let jitter = (hash21(floor(world_base * 0.25)) - 0.5) * 0.4;
    let wave = sin(phase + jitter);
    let perp = vec2<f32>(-wdir.y, wdir.x);
    let ripple = sin(phase * 2.17 + jitter * 2.0 + dot(perp, world_base) * k * 1.5);
    let gust_scale = 1.0 / 380.0;
    let gp = world_base * gust_scale - wdir * (t * 110.0 * gust_scale);
    let g = vnoise(gp) * 0.75 + vnoise(gp * 2.03 + vec2<f32>(19.7, 7.3)) * 0.25;
    let gust = smoothstep(0.42, 0.80, g);
    let drive = clamp(0.55 * wave + 0.15 * ripple + 0.55 * gust, -1.0, 1.0);
    return wdir * (amp_px * wind * drive);
}

fn bend_weight(h: f32, h0: f32) -> f32 {
    let x = clamp((h - h0) / max(1.0 - h0, 0.0001), 0.0, 1.0);
    return x * x * (3.0 - 2.0 * x);
}

fn sample_padded(suv: vec2<f32>) -> vec4<f32> {
    if (suv.x < 0.0 || suv.x > 1.0 || suv.y < 0.0 || suv.y > 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return textureSampleLevel(sprite_tex, sprite_sampler, suv, 0.0);
}

// Perceptual painted height of a rock texel for the facet-emboss normal: cube-root of
// linear luminance so bright painted planes read high and dark seams read low. Transparent
// neighbours fall back to the centre height so the silhouette edge only feeds the dome.
fn rock_paint_height(suv: vec2<f32>, fallback: f32) -> f32 {
    let s = sample_padded(suv);
    if (s.a < 0.5) {
        return fallback;
    }
    let l = max(dot(s.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
    return pow(l, 0.3333333);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = u.time_and_wind.x;
    let wind = u.time_and_wind.y;
    let sway_mode = u.time_and_wind.w;

    let amp_px = u.sway_params.x;
    let freq = max(u.sway_params.y, 0.05);
    let seed = u.sway_params.z;
    let kind = u.sway_params.w;
    let layer = u.layer_info.x;
    let split_y = u.layer_info.y;
    let wave_phase = u.layer_info.z;
    let ground_rows = u.layer_info.w;

    let sw = max(u.size_info.x, 1.0);
    let sh = max(u.size_info.y, 1.0);
    let qw = max(u.size_info.z, sw);
    let qh = max(u.size_info.w, sh);

    // Map padded quad UV into unpadded sprite UV (bottom-anchored so feet/trunk stay pinned).
    let pad_x = (qw - sw) * 0.5;
    let pad_top = qh - sh;
    let qpx = vec2<f32>(in.uv.x * qw, in.uv.y * qh);
    let spx = vec2<f32>(qpx.x - pad_x, qpx.y - pad_top);
    let h_norm = clamp(1.0 - (spx.y / sh), 0.0, 1.0);

    // Rocks planted partially into the ground: `ground_rows` carries the buried row count
    // (the effective base offset), so everything below the ground line stays hidden.
    if (kind < 0.5 && layer < 0.5 && ground_rows > 0.5 && spx.y >= sh - ground_rows) {
        discard;
    }

    // Recover prop ground anchor in world Y-up coords so wind sweeps coherently across the world.
    let world_base = vec2<f32>(
        in.world_position.x - (in.uv.x - 0.5) * qw,
        in.world_position.y - (1.0 - in.uv.y) * qh,
    );

    // ---- Summed wind + player brush, snapped ONCE in virtual pixels ----
    var disp = vec2<f32>(0.0, 0.0);
    if (sway_mode > 0.5 && kind > 0.5 && kind < 2.5) {
        let h0 = select(0.0, 0.32, kind < 1.5);
        let w = bend_weight(h_norm, h0);
        let layer_lag = select(0.0, 1.15, layer > 0.5);
        let wd = wind_disp_px(world_base, t, amp_px, wind, kind, freq, layer_lag);
        let lean = wd.x * w;
        disp.x += lean;
        // Inverted-pendulum arc: the crown dips a touch as it leans instead of sliding flat.
        disp.y -= abs(lean) * 0.22;
        if (kind < 1.5) {
            disp.y += sin(t * 1.6 + spx.x * 0.14 + world_base.x * 0.03) * 0.35 * wind * w;
        }
    }

    // Smooth C1 player brush on bushes, reeds & grass (no sign() flip discontinuity).
    if (kind > 1.5 && kind < 2.5 && u.player_push.w > 0.01) {
        let d = -u.player_push.xy; // vector from player to prop base (x right, y up)
        let dist = length(d);
        let rad = max(u.player_push.z, 1.0);
        let x = clamp(1.0 - dist / rad, 0.0, 1.0);
        let fall = x * x * (3.0 - 2.0 * x);
        let dir_x = d.x / max(dist, 4.0);
        disp.x += dir_x * fall * u.player_push.w * bend_weight(h_norm, 0.0);
        disp.y -= fall * 0.6 * bend_weight(h_norm, 0.0);
    }

    // Animated flame sway for fire sprites.
    if (kind > 3.5) {
        disp.x += sin(t * 7.5 + h_norm * 5.0 + seed * 3.0) * 1.25 * h_norm + wind * 1.6 * h_norm;
    }

    if (sway_mode > 0.5 && sway_mode < 1.5) {
        disp.x = round(disp.x);
        disp.y = round(disp.y);
    }

    // Front crown layer: keep only the sprite pixels below a wavy cut row through a dark
    // canopy tier groove (never the baked ground-shadow rows). The cut is anchored to the
    // swayed source pixel so the mask travels with the layer's own art.
    if (layer > 0.5) {
        let sx = spx.x - disp.x;
        let sy = spx.y + disp.y;
        let cut_y = split_y
            + round(1.6 * sin(sx * 0.23 + wave_phase) + 0.9 * sin(sx * 0.61 + wave_phase * 1.9));
        let body_bottom = sh - clamp(ground_rows, 0.0, sh * 0.35);
        if (sy < cut_y || sy >= body_bottom) {
            discard;
        }
    }

    let suv = vec2<f32>((spx.x - disp.x) / sw, (spx.y + disp.y) / sh);
    let base = sample_padded(suv);
    if (base.a < 0.05) {
        discard;
    }

    // ---- Per-pixel terrain occlusion depth test against relief heightfield ----
    if (u.occlusion_params.z > 0.5) {
        let screen_pos = vec2<f32>(in.world_position.x, -in.world_position.y);
        let rel = screen_pos - u.occlusion_view.xy;
        let dims = vec2<i32>(i32(u.occlusion_view.z), i32(u.occlusion_view.w));
        let texel = vec2<i32>(floor(rel));
        if (texel.x >= 0 && texel.y >= 0 && texel.x < dims.x && texel.y < dims.y) {
            let terrain_z = textureLoad(occlusion_tex, texel, 0).r * 255.0;
            let sprite_z = max(u.occlusion_params.x + in.world_position.y, u.occlusion_params.w);
            if (terrain_z > sprite_z + u.occlusion_params.y) {
                discard;
            }
        }
    }

    let day_lin = base.rgb * u.tint.rgb;
    var col = day_lin;
    let sun = normalize(u.light_dir.xyz);
    let lstr = clamp(u.light_dir.w, 0.0, 1.0);
    let night = clamp(u.fx_flags.z, 0.0, 1.0);
    let L_ok = oklab_l(day_lin);
    // Gate extra lighting/rim OFF dark painted outlines (#281c0d) and bright highlights!
    let not_outline = smoothstep(0.26, 0.40, L_ok);
    let not_overbright = 1.0 - smoothstep(0.72, 0.90, L_ok);

    // ---- Light-driven rock shading (ONLY rocks; preserves painted foliage) ----
    // Two paths share the same idea: light the rock with the live sun/moon projected onto
    // the billboard plane and quantise the illumination into ordered-dither bands.
    //
    // Scatter rocks carry a baked data texture (see `rock_shade.rs`): a tangent normal from an
    // exact silhouette distance field + painted-luminance emboss, a ridge/cavity bias and a
    // per-pixel index into the sprite's own stone ramp. The light value picks a ramp SWATCH
    // (darkest -> lightest) with a plateau-preserving 4x4 Bayer dither only across band
    // transitions, so shaded rocks stay inside their authored palette (cool shadows, warm
    // lights) and flat painted faces stay clean. Light outline / moss / accent pixels keep
    // their painted colour.
    //
    // Ground world-life rocks (no baked data) fall back to the analytic path: silhouette dome
    // (8 directions x 3 occupancy rings) + painted emboss + a multiplicative cool/warm band.
    if (u.fx_flags.x > 0.5 && kind < 0.5) {
        let rock_body_h = max(sh - ground_rows, 1.0);
        let uv_n = vec2<f32>(
            (spx.x + 0.5) / sw * 2.0 - 1.0,
            clamp((spx.y + 0.5) / rock_body_h, 0.0, 1.0) * 2.0 - 1.0,
        );
        let bayer = bayer4(vec2<i32>(floor(spx)));
        if (u.rock_info.x > 1.5) {
            let rock_px = floor(spx);
            let data_uv = (rock_px + vec2<f32>(0.5, 0.5)) / vec2<f32>(sw, sh);
            let data = textureSampleLevel(rock_data_tex, rock_data_sampler, data_uv, 0.0);
            let tone_code = i32(round(data.a * 255.0));
            if (tone_code > 0) {
                // Baked tangent normal (bevel + painted emboss) + broad across-body volume tilt.
                let nxy = (data.rg * 2.0 - 1.0) + uv_n * 0.55;
                let n = normalize(vec3<f32>(nxy, 1.0));
                // Live sun/moon ground direction blended with the art's painted top-left key;
                // the fixed up-axis component keeps a flat face at a constant light level all day.
                let planar = normalize(vec2<f32>(sun.x, sun.z));
                let key_xz = normalize(planar * 0.85 + vec2<f32>(-0.7071, -0.7071) * 0.15);
                let key = normalize(vec3<f32>(key_xz.x * 0.95, key_xz.y * 0.95, 0.60));
                let ndl = dot(n, key);
                // Ridge/cavity bias: painted ridges catch more light, crevices fall into shade.
                let bias = (data.b - 0.5) * 2.0;
                let tlit = clamp(
                    0.5 + (ndl * 0.5 + 0.5 + bias * 0.10 - ROCK_LIGHT_LEVEL) * 2.2,
                    0.0,
                    1.0,
                );
                // Narrow dithered transitions: flat faces snap to a tone, the terminator between
                // two tones is bridged by the 4x4 halftone stipple (sprite-locked, never shimmers).
                let band = dither_flat(tlit, 4.0, 0.09, bayer);
                let shift = i32(round(band * 4.0)) - 2;
                let ramp_len = i32(round(u.rock_info.x));
                let idx = clamp(tone_code - 1 + shift, 0, ramp_len - 1);
                col = u.rock_ramp[idx].rgb * u.tint.rgb;
            } else {
                // Outline ink, moss caps, crystals and other accents keep their painted colour.
                col = day_lin;
            }
        } else {
        let texel = vec2<f32>(1.0 / sw, 1.0 / sh);
        let r1 = clamp(min(sw, sh) * 0.09, 2.0, 4.5);
        var dirs = array<vec2<f32>, 8>(
            vec2<f32>(1.0, 0.0), vec2<f32>(0.7071, 0.7071),
            vec2<f32>(0.0, 1.0), vec2<f32>(-0.7071, 0.7071),
            vec2<f32>(-1.0, 0.0), vec2<f32>(-0.7071, -0.7071),
            vec2<f32>(0.0, -1.0), vec2<f32>(0.7071, -0.7071),
        );
        var dome_out = vec2<f32>(0.0);
        for (var i: i32 = 0; i < 8; i = i + 1) {
            let d = dirs[i];
            let e1 = select(1.0, 0.0, sample_padded(suv + d * (r1 * texel)).a > 0.65);
            let e2 = select(1.0, 0.0, sample_padded(suv + d * (r1 * 2.0 * texel)).a > 0.65);
            let e3 = select(1.0, 0.0, sample_padded(suv + d * (r1 * 3.0 * texel)).a > 0.65);
            dome_out += d * (e1 + e2 * 0.55 + e3 * 0.30);
        }
        // Broad volume tilt: pixels near the sprite's right/top lean their normal outward,
        // so the whole rock (not just its silhouette edge) receives a sun-facing gradient.
        // Volume tilt spans the visible (unburied) body, not the hidden rows.
        let rock_body_h = max(sh - ground_rows, 1.0);
        let uv_n = vec2<f32>(
            (spx.x + 0.5) / sw * 2.0 - 1.0,
            clamp((spx.y + 0.5) / rock_body_h, 0.0, 1.0) * 2.0 - 1.0,
        );
        let bevel = (dome_out / 1.85) * 0.85 + uv_n * 0.42;

        // Painted facet emboss: central differences of the art's own luminance at 1-2 px.
        let re = clamp(round(min(sw, sh) * 0.05), 1.0, 2.0);
        let lum_c = max(dot(day_lin, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
        let h0 = pow(lum_c, 0.3333333);
        let dhx = rock_paint_height(suv + vec2<f32>(re * texel.x, 0.0), h0)
            - rock_paint_height(suv - vec2<f32>(re * texel.x, 0.0), h0);
        let dhy = rock_paint_height(suv + vec2<f32>(0.0, re * texel.y), h0)
            - rock_paint_height(suv - vec2<f32>(0.0, re * texel.y), h0);
        let emboss = vec2<f32>(-dhx, -dhy) * 3.4;

        // Tangent-space normal (x right, y down, z toward the viewer).
        let n = normalize(vec3<f32>(bevel.x + emboss.x, bevel.y + emboss.y, 1.0));

        // Billboards live in screen x / screen y; the sun's ground direction is (sun.x, sun.z)
        // with +z = south = down-screen, so the plane light is (sun.x, sun.z). A little up-axis
        // bias keeps front faces readable from high noon through low sunset.
        let planar = normalize(vec2<f32>(sun.x, sun.z));
        let key = normalize(vec3<f32>(
            planar.x * 0.95,
            planar.y * 0.95,
            0.45 + 0.55 * max(sun.y, 0.0),
        ));
        let ndl = dot(n, key);
        let tlit = clamp((ndl * 0.5 + 0.5 - 0.42) / 0.56, 0.0, 1.0);

        // Sprite-locked 4x4 Bayer quantiser with flat plateaus: lit values snap to the nearest
        // of the 4 tones unless they sit around a halfway transition, where the halftone
        // stipple bridges the two tones (clean painted faces, dithered light transitions).
        let bayer = bayer4(vec2<i32>(floor(spx)));
        let band = dither_flat(tlit, 4.0, 0.18, bayer);
        let shade = mix(0.80, 1.12, band);
        let band_tint = mix(
            vec3<f32>(0.86, 0.93, 1.10),
            vec3<f32>(1.08, 1.02, 0.93),
            band,
        );
        // Painted moss / foliage caps keep their own colours (dither noise would break them);
        // outline pixels never lighten.
        let moss = smoothstep(0.015, 0.07, base.g - max(base.r, base.b));
        // Stronger in daylight, gentler under the dimmer moon.
        let amp = (0.62 + 0.32 * lstr) * not_outline * (1.0 - 0.85 * moss);
        let raw = band_tint * shade;
        let dark_mul = min(raw, vec3<f32>(1.0));
        let bright_mul = (max(raw, vec3<f32>(1.0)) - vec3<f32>(1.0)) * not_overbright;
        col *= mix(vec3<f32>(1.0), dark_mul, amp) + bright_mul * amp;
        }
    }

    // ---- OKLab outline-gated 1px rim light (never on outlines or painted highlights!) ----
    if (u.fx_flags.x > 0.5 && kind < 2.5) {
        let texel = vec2<f32>(1.0 / sw, 1.0 / sh);
        // Rocks use the same plane light as their form shading (sun.x, sun.z); trees keep
        // the original upward-biased rim direction.
        let rim_dir = select(
            vec2<f32>(sun.x, -max(sun.y, 0.25)),
            vec2<f32>(sun.x, sun.z),
            kind < 0.5,
        );
        let sun_step = normalize(rim_dir);
        let a_sun = sample_padded(suv + sun_step * texel).a;
        let a_top = sample_padded(suv + vec2<f32>(0.0, -texel.y)).a;
        let edge_sun = clamp(1.0 - a_sun, 0.0, 1.0);
        let edge_top = clamp(1.0 - a_top, 0.0, 1.0) * 0.55;
        // Trees: only canopy catches rim light — the low central trunk column (bottom 42 %
        // of the sprite's centre) stays solid, while side boughs near the ground still catch.
        let cx_dist = abs(spx.x - sw * 0.5) / max(sw, 1.0);
        let trunk_core = (1.0 - smoothstep(0.22, 0.42, h_norm))
            * (1.0 - smoothstep(0.10, 0.22, cx_dist));
        let canopy_gate = select(1.0, 1.0 - trunk_core, kind < 1.5);
        let rim = max(edge_sun, edge_top) * (0.35 + 0.65 * h_norm) * canopy_gate * not_outline * not_overbright;
        // Cool moon blue at night, warm amber-gold at low sun, subtle at noon.
        let low_sun = clamp(1.0 - (sun.y - 0.15) / 0.55, 0.0, 1.0);
        let rim_strength = select(mix(0.03, 0.13, low_sun), 0.16, night > 0.35);
        let rim_col = mix(vec3<f32>(1.00, 0.62, 0.28), vec3<f32>(0.30, 0.50, 0.98), night);
        let cap = select(0.14, 0.18, kind < 0.5);
        col += rim_col * min(rim * lstr * rim_strength, cap);
    }

    // ---- Dynamic point-light bounce (6-step quantized, strictly non-HDR) ----
    let p_rad = u.point_light.z;
    let p_int = u.point_light.w;
    if (p_rad > 1.0 && p_int > 0.001) {
        let px_local = vec2<f32>(spx.x - sw * 0.5, sh - spx.y);
        let d = length(px_local - u.point_light.xy);
        let fall = pow(clamp(1.0 - d / p_rad, 0.0, 1.0), 2.0);
        let qfall = ceil(fall * 6.0) / 6.0;
        let k_mat = select(0.16, 0.28, kind < 0.5);
        col += day_lin * u.point_color.rgb * qfall * min(p_int, 0.65) * k_mat * not_outline;
    }

    // ---- HDR emissive glow (strictly glowcap caps / fire cores > 1.0 for tight Bloom) ----
    let e_boost = u.fx_flags.y;
    if (kind > 2.5 && kind < 3.5 && e_boost > 0.01) {
        let pulse = 0.90 + 0.10 * sin(t * 2.6 + seed * 9.0);
        let glow_sig = max(base.b, base.g * 0.9);
        let mask = smoothstep(0.22, 0.58, glow_sig);
        let phase_gain = mix(0.20, 1.0, night);
        col += vec3<f32>(0.30, 1.60, 2.10) * mask * e_boost * pulse * phase_gain * 1.45;
    } else if (kind > 3.5 && e_boost > 0.01) {
        let flick = 0.86 + 0.14 * sin(t * 17.0) + 0.08 * sin(t * 29.0 + 1.4);
        let core = smoothstep(0.28, 0.72, base.r);
        let flame_hdr = mix(vec3<f32>(1.8, 0.75, 0.18), vec3<f32>(2.4, 1.85, 0.85), core);
        col += flame_hdr * core * e_boost * flick;
    }

    return vec4<f32>(col, base.a * u.tint.a);
}
