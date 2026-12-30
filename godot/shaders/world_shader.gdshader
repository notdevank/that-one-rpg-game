// ============================================================================
// world_shader.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/world_shader.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader world
// Uniform map / notes: godot/docs/research/02b-shader-port-notes.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// ---- Uniforms: struct WorldFxUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// World-FX shader, rendered as TWO alpha-blended overlay passes sharing one material/shader.
// `fx_light.w` selects the pass:
//   pass 0 (surface layer, z below sprites): soft neutral contact AO, wet-sand / wet-rock /
//           puddle skybox reflections, and neutral form shading + direct sun/moon light catch
//           on elevated objects.
//   pass 1 (shadow layer, z above sprites): contact-hardening soft Gaussian composite of the
//           dense offscreen world shadow mask, broad feathered cumulus cloud shadows and
//           neutral far-edge haze.
// All shadow/AO/cloud/night overlays darken toward black so the scene palette keeps its hues;
// only the wet-surface sky reflections carry sky colour. Pass 1 legitimately darkens
// characters/fish/particles standing in shade; pass 0 stays under sprites so reflections/AO/
// object lighting never paint over them.

// (elapsed, view_width, view_height, perspective_y_scale)
uniform vec4 u_time_and_screen = vec4(0.0, 480.0, 270.0, 0.64);

// (light_dir_x, light_dir_y, light_dir_z, light_strength) — sun by day, moon by night
uniform vec4 u_sun_dir = vec4(0.0, 1.0, 0.0, 0.0);

// (1.0, 0.0, world_fx_active, night_factor) — identity sky rotation, overlay flag, night grade
uniform vec4 u_sky_rot = vec4(1.0, 0.0, 0.0, 0.0);

// (pond_cx, pond_cy, pond_rx, pond_ry)
uniform vec4 u_pond_bounds = vec4(240.0, 152.0, 104.0, 48.0);

// (shadow_strength, ao_strength, cloud_shadow_strength, haze_strength)
uniform vec4 u_fx_strength = vec4(0.0, 0.0, 0.0, 0.0);

// (wet_reflection_strength, sky_fill_strength, dapple_strength, pass: 0 surface / 1 shadow)
uniform vec4 u_fx_light = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: world_tex
uniform sampler2D world_tex : filter_nearest, repeat_disable;

// binding 3: sky_tex
uniform sampler2D sky_tex : filter_linear, repeat_enable;

// binding 5: cloud_shadow_tex
uniform sampler2D cloud_shadow_tex : filter_linear, repeat_disable;

// binding 7: shadow_mask_tex
uniform sampler2D shadow_mask_tex : filter_linear, repeat_disable;

float srgb_to_linear_ch(float c) {
    if ((c <= 0.04045)) {
        return (c / 12.92);
    }
    return pow(((c + 0.055) / 1.055), 2.4);
}

vec3 srgb_rgb(float r, float g, float b) {
    return vec3(srgb_to_linear_ch((r / 255.0)), srgb_to_linear_ch((g / 255.0)), srgb_to_linear_ch((b / 255.0)));
}

float ramp(float e0, float e1, float x) {
    return clamp(((x - e0) / (e1 - e0)), 0.0, 1.0);
}

float hash21(vec2 p) {
    vec3 p3 = fract((vec3(p.x, p.y, p.x) * 0.1031));
    p3 = (p3 + dot(p3, (p3.yzx + 33.33)));
    return fract(((p3.x + p3.y) * p3.z));
}

float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 w = ((f * f) * (3.0 - (2.0 * f)));
    float a = hash21(i);
    float b = hash21((i + vec2(1.0, 0.0)));
    float c = hash21((i + vec2(0.0, 1.0)));
    float d = hash21((i + vec2(1.0, 1.0)));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

// 4x4 ordered-dither threshold matrix (values 0..15 -> 0.03125..0.96875), anchored to the
// virtual pixel grid so the pixel-art shadow stipple never shimmers frame to frame.
float bayer4(ivec2 p) {
    float m[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

    int idx = (((p.y & 3) * 4) + (p.x & 3));
    return ((m[idx] + 0.5) / 16.0);
}

float height_at(ivec2 p, ivec2 dims) {
    if (((((p.x < 0) || (p.y < 0)) || (p.x >= dims.x)) || (p.y >= dims.y))) {
        return 0.0;
    }
    return (texelFetch(world_tex, p, 0).r * 255.0);
}

// Inverse-yaw rotation: world direction -> sky sample direction (identity now that the sky
// texture is rendered live in world space; kept so a global sky yaw offset stays available).
vec3 sky_sample_dir(vec3 dir) {
    float c = u_sky_rot.x;
    float s = u_sky_rot.y;
    return vec3(((dir.x * c) - (dir.z * s)), dir.y, ((dir.x * s) + (dir.z * c)));
}

// Equirect sky lookup (must match `equirect_dir` / `sky_uv` in the water & sky-pass shaders):
//   u = atan2(dir.x, -dir.z) / TAU + 0.5  (north is centred at u = 0.5)
//   v = acos(dir.y) / PI                  (zenith at v = 0, nadir at v = 1)
vec3 sample_sky(vec3 dir) {
    vec3 d = normalize(dir);
    float u = ((atan(d.x, (-d.z)) / 6.2831853) + 0.5);
    float v = (acos(clamp(d.y, (-1.0), 1.0)) / 3.14159265);
    return texture(sky_tex, vec2(u, v)).rgb;
}

float luma(vec3 c) {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

vec4 render_pixel(vec2 uv_in) {
    if ((u_sky_rot.z < 0.5)) {
        return vec4(0.0, 0.0, 0.0, 0.0);
    }

    vec2 view_size = vec2(u_time_and_screen.y, u_time_and_screen.z);
    ivec2 dims = ivec2(int(u_time_and_screen.y), int(u_time_and_screen.z));
    vec2 px = floor((uv_in * view_size));
    vec2 pos = (px + 0.5);
    ivec2 px_i = clamp(ivec2(px), ivec2(0, 0), (dims - ivec2(1, 1)));
    float t = u_time_and_screen.x;
    float y_scale = u_time_and_screen.w;
    float pass_id = u_fx_light.w;

    vec3 sun = normalize(u_sun_dir.xyz);
    float day = u_sun_dir.w;

    vec4 self_w = texelFetch(world_tex, px_i, 0);
    float h = (self_w.r * 255.0);
    float gloss = self_w.g;
    float kind = (self_w.b * 255.0);
    bool is_canopy = ((kind > 0.5) && (kind < 1.5));
    float elevated = step(0.5, h);

    // Live sky colours drive the wet reflections (and the neutral haze brightness).
    vec3 sky_up = sample_sky(vec3(0.0, 1.0, 0.0));
    vec3 horizon_dir = sky_sample_dir(normalize(vec3(0.0, 0.12, (-1.0))));
    vec3 sky_hor = sample_sky(horizon_dir);
    // Tint-free overlay: shadows, AO, cloud shade and night dim blend toward black so they
    // only change luminance and keep the scene palette's hues intact. Only the wet-surface
    // sky reflections carry sky colour.
    vec3 haze_col = vec3(((luma(sky_hor) * 0.72) + (luma(sky_up) * 0.08)));

    // Premultiplied "over" accumulation: final (premul / A, A) matches sequential mixes over the
    // already-rendered world under standard alpha blending.
    vec3 premul = vec3(0.0);
    float trans = 1.0;

    if ((pass_id < 0.5)) {
        // ===================== SURFACE PASS (below sprites) =====================
        bool is_puddle = ((kind > 3.5) && (kind < 4.5));

        // ---- Soft contact ambient occlusion from the height field ----
        // 12 directions x 3 radii approximate the horizon angle smoothly so contact shade
        // hugs the base of rocks/trees without blobby dark rings. Ground/water only.
        float ao_acc = 0.0;
        if ((elevated < 0.5)) {
            for (int i = 0; (i < 12); i = (i + 1)) {
                float ang = ((float(i) * 0.5235988) + 0.2617994);
                vec2 dir = vec2(cos(ang), sin(ang));
                float h_a = height_at(ivec2(floor((pos + (dir * 2.0)))), dims);
                float h_b = height_at(ivec2(floor((pos + (dir * 3.8)))), dims);
                float h_c = height_at(ivec2(floor((pos + (dir * 6.2)))), dims);
                float e_a = clamp((((h_a - h) - 0.35) / 5.5), 0.0, 1.0);
                float e_b = clamp((((h_b - h) - 0.35) / 8.5), 0.0, 1.0);
                float e_c = clamp((((h_c - h) - 0.35) / 13.0), 0.0, 1.0);
                ao_acc += max(e_a, max(e_b, e_c));
            }
        }
        float ao_raw = clamp((ao_acc / 12.0), 0.0, 1.0);
        float ao = ((ao_raw * ao_raw) * (3.0 - (2.0 * ao_raw)));
        float ao_a = clamp((ao * u_fx_strength.y), 0.0, 0.72);
        trans *= (1.0 - ao_a);

        // ---- Skybox reflections on wet surfaces and puddles ----
        float elev_sin = clamp(y_scale, 0.12, 0.96);
        float elev_cos = sqrt(max((1.0 - (elev_sin * elev_sin)), 0.0001));
        vec4 pb = u_pond_bounds;
        vec2 rel = ((pos - pb.xy) / max(pb.zw, vec2(1.0, 1.0)));
        vec3 view_dir = normalize(vec3(((-rel.x) * 0.34), elev_sin, (elev_cos - (rel.y * 0.24))));

        float tf = (floor((t * 8.0)) / 8.0);
        float film_x = ((sin((((pos.y * 0.43) + (tf * 2.3)) + (pos.x * 0.11))) * 0.050) + (sin((((pos.y * 0.17) - (tf * 1.1)) + 0.7)) * 0.035));

        float film_z = ((cos(((pos.x * 0.31) + (tf * 1.7))) * 0.050) + (sin((((pos.x * 0.13) + (pos.y * 0.21)) + (tf * 0.9))) * 0.025));

        vec2 grain = ((vec2(hash21((floor((pos * 0.5)) + vec2(1.3, 4.7))), hash21((floor((pos * 0.5)) + vec2(9.1, 2.3)))) - vec2(0.5)) * 0.09);

        vec3 wet_n = normalize(vec3((film_x + grain.x), 1.0, (film_z + grain.y)));
        vec3 wet_r = reflect((-view_dir), wet_n);
        vec3 sky_wet = sample_sky(sky_sample_dir(wet_r));
        float wet_ndv = clamp(dot(wet_n, view_dir), 0.0, 1.0);
        float wet_fres = (0.06 + (0.94 * pow((1.0 - wet_ndv), 5.0)));
        float film_patch = (((vnoise((floor((pos * 0.5)) + vec2((tf * 0.8), ((-tf) * 0.35)))) > 0.42)) ? (1.0) : (0.55));

        float wet_a = 0.0;
        if ((gloss > 0.02)) {
            wet_a = (((gloss * (0.24 + (wet_fres * 2.2))) * film_patch) * u_fx_light.x);
            if (is_puddle) {
                wet_a = ((0.46 + (wet_fres * 2.5)) * u_fx_light.x);
            }
            wet_a = clamp(wet_a, 0.0, 0.88);
        }
        premul += ((trans * sky_wet) * wet_a);
        trans *= (1.0 - wet_a);

        // ---- Neutral form shading + direct sun catch on elevated objects ----
        // No sky-coloured fill/rim: slopes turned away from the live light darken neutrally
        // (hue stays true), while slopes facing the sun pick up a crisp warm/cool light catch.
        if ((elevated > 0.5)) {
            float hx = (height_at((px_i + ivec2(1, 0)), dims) - height_at((px_i - ivec2(1, 0)), dims));

            float hy = (height_at((px_i + ivec2(0, 1)), dims) - height_at((px_i - ivec2(0, 1)), dims));

            vec3 n = normalize(vec3(((-hx) * 0.55), 1.0, (((-hy) * 0.55) * y_scale)));
            float up = clamp(n.y, 0.0, 1.0);
            float nl = dot(n, sun);
            float away = (clamp((-nl), 0.0, 1.0) * day);
            float slope = clamp((1.0 - up), 0.0, 1.0);
            float shade = clamp(((0.55 * away) + (0.45 * slope)), 0.0, 1.0);
            float form_a = clamp((u_fx_light.y * (0.02 + (0.30 * shade))), 0.0, 0.55);
            trans *= (1.0 - form_a);
            float ndl = (max(nl, 0.0) * day);
            float crown = ((step(0.28, ndl) * 0.5) + (step(0.62, ndl) * 0.5));
            vec3 sun_col = mix(srgb_rgb(176.0, 202.0, 255.0), srgb_rgb(255.0, 232.0, 168.0), clamp(((day * 1.5) - 0.15), 0.0, 1.0));

            float sun_a = (u_fx_light.z * ((ndl * 0.08) + (crown * ((is_canopy) ? (0.18) : (0.07)))));
            premul += ((trans * sun_col) * sun_a);
            trans *= (1.0 - sun_a);
        }
    } else {
        // ===================== SHADOW PASS (above sprites) =====================
        // ---- Contact-hardening soft sun/moon shadow composite ----
        // `world_shadow_mask.wesl` rendered dense, continuous heightfield occlusion at 480x270
        // (R = coverage, G = contact closeness). One deterministic 17-tap Gaussian tent filter
        // hardens the penumbra at ground contact (~0.9 px) and widens it toward tall crown/peak
        // tips (~5.5 px), so shadows read silky-soft before the ordered dither below turns the
        // gradient into crisp halftone stipple. The wider kernel melts the mask's 1 px silhouette
        // steps into smooth edges.
        vec2 stex = vec2((1.0 / view_size.x), (1.0 / view_size.y));
        vec2 suv = ((px + 0.5) / view_size);
        vec4 center = texture(shadow_mask_tex, suv);
        float soft = 4.2;
        vec2 p_off = ((soft * 1.4) * stex);
        vec4 c1 = texture(shadow_mask_tex, (suv + vec2(p_off.x, 0.0)));
        vec4 c2 = texture(shadow_mask_tex, (suv - vec2(p_off.x, 0.0)));
        vec4 c3 = texture(shadow_mask_tex, (suv + vec2(0.0, p_off.y)));
        vec4 c4 = texture(shadow_mask_tex, (suv - vec2(0.0, p_off.y)));
        float local_contact = max((center.g * center.r), max(max((c1.g * c1.r), (c2.g * c2.r)), max((c3.g * c3.r), (c4.g * c4.r))));

        float far = (1.0 - clamp(local_contact, 0.0, 1.0));
        float radius_px = (soft * (0.22 + ((far * far) * 1.10)));
        vec2 r = (radius_px * stex);
        vec2 r1 = (r * 0.5);
        vec2 r1d = (r1 * 0.70710678);
        vec2 rd = (r * 0.70710678);
        float smask = (center.r * 0.16);
        // Inner ring (0.5 r): axial + diagonal, 8 taps.
        smask += (texture(shadow_mask_tex, (suv + vec2(r1.x, 0.0))).r * 0.075);
        smask += (texture(shadow_mask_tex, (suv - vec2(r1.x, 0.0))).r * 0.075);
        smask += (texture(shadow_mask_tex, (suv + vec2(0.0, r1.y))).r * 0.075);
        smask += (texture(shadow_mask_tex, (suv - vec2(0.0, r1.y))).r * 0.075);
        smask += (texture(shadow_mask_tex, (suv + vec2(r1d.x, r1d.y))).r * 0.075);
        smask += (texture(shadow_mask_tex, (suv + vec2((-r1d.x), r1d.y))).r * 0.075);
        smask += (texture(shadow_mask_tex, (suv + vec2(r1d.x, (-r1d.y)))).r * 0.075);
        smask += (texture(shadow_mask_tex, (suv + vec2((-r1d.x), (-r1d.y)))).r * 0.075);
        // Outer ring (1.0 r): axial + diagonal, 8 taps.
        smask += (texture(shadow_mask_tex, (suv + vec2(r.x, 0.0))).r * 0.03);
        smask += (texture(shadow_mask_tex, (suv - vec2(r.x, 0.0))).r * 0.03);
        smask += (texture(shadow_mask_tex, (suv + vec2(0.0, r.y))).r * 0.03);
        smask += (texture(shadow_mask_tex, (suv - vec2(0.0, r.y))).r * 0.03);
        smask += (texture(shadow_mask_tex, (suv + vec2(rd.x, rd.y))).r * 0.03);
        smask += (texture(shadow_mask_tex, (suv + vec2((-rd.x), rd.y))).r * 0.03);
        smask += (texture(shadow_mask_tex, (suv + vec2(rd.x, (-rd.y)))).r * 0.03);
        smask += (texture(shadow_mask_tex, (suv + vec2((-rd.x), (-rd.y)))).r * 0.03);
        float shadow_mask = clamp(smask, 0.0, 1.0);

        // ---- Broad soft cloud shade from the live cumulus cloud field ----
        // `sky_pass.wesl` (mode 1) projects the live cumulus layer along the active light into
        // `cloud_shadow_tex`. A very wide 13-tap low-pass in virtual-pixel space (30 px radius)
        // integrates over several meadow patches so ground cloud shade reads as broad, coherent
        // drifting light changes instead of detached shadow patches over grass. Darkened neutrally.
        vec2 ctex = vec2((1.0 / view_size.x), (1.0 / view_size.y));
        vec2 cuv = ((px + 0.5) / view_size);
        vec2 cr = (30.0 * ctex);
        float cloud_s = (texture(cloud_shadow_tex, cuv).r * 0.22);
        cloud_s += ((((texture(cloud_shadow_tex, (cuv + vec2((cr.x * 0.45), 0.0))).r + texture(cloud_shadow_tex, (cuv - vec2((cr.x * 0.45), 0.0))).r) + texture(cloud_shadow_tex, (cuv + vec2(0.0, (cr.y * 0.45)))).r) + texture(cloud_shadow_tex, (cuv - vec2(0.0, (cr.y * 0.45)))).r) * 0.10);

        cloud_s += ((((texture(cloud_shadow_tex, (cuv + vec2(cr.x, 0.0))).r + texture(cloud_shadow_tex, (cuv - vec2(cr.x, 0.0))).r) + texture(cloud_shadow_tex, (cuv + vec2(0.0, cr.y))).r) + texture(cloud_shadow_tex, (cuv - vec2(0.0, cr.y))).r) * 0.065);

        vec2 cd = (cr * 0.72);
        cloud_s += ((((texture(cloud_shadow_tex, (cuv + vec2(cd.x, cd.y))).r + texture(cloud_shadow_tex, (cuv + vec2((-cd.x), cd.y))).r) + texture(cloud_shadow_tex, (cuv + vec2(cd.x, (-cd.y)))).r) + texture(cloud_shadow_tex, (cuv + vec2((-cd.x), (-cd.y)))).r) * 0.03);

        float cloud = clamp(cloud_s, 0.0, 1.0);
        float cloud_a = clamp((cloud * u_fx_strength.z), 0.0, 0.40);
        trans *= (1.0 - cloud_a);

        // ---- Direct sun/moon shadows (neutral darkening, ordered-dither halftone) ----
        // The contact-hardening Gaussian produces a smooth soft alpha; a 4x4 Bayer ordered
        // dither quantises it into 4 crisp pixel-art shade levels (0 / 25 / 50 / 75 / 100 %
        // halftone dot patterns). Shadows read as classic dithered pixel-art falloff — solid
        // core, dotted penumbra, sparse dots as the light fades toward dusk. The pattern is
        // anchored to the virtual pixel grid, so it never shimmers between frames.
        float raw_shadow = clamp(((shadow_mask * u_fx_strength.x) * day), 0.0, 0.85);
        float dither_levels = 4.0;
        float scaled = (raw_shadow * dither_levels);
        float base = floor(scaled);
        float frac = (scaled - base);
        float shadow_a = clamp(((base + step(bayer4(px_i), frac)) / dither_levels), 0.0, 0.85);
        trans *= (1.0 - shadow_a);

        // ---- Neutral horizon haze toward the far (top) edge of the world ----
        float top_t = (1.0 - clamp((pos.y / view_size.y), 0.0, 1.0));
        float haze_a = ((u_fx_strength.w * 0.085) * ramp(0.50, 1.0, top_t));
        premul += ((trans * haze_col) * haze_a);
        trans *= (1.0 - haze_a);

        // ---- Night dim: neutral; the dedicated night-tint pass owns the night colour grade ----
        float night = clamp(u_sky_rot.w, 0.0, 1.0);
        float night_a = (night * 0.35);
        trans *= (1.0 - night_a);
    }

    float total_a = (1.0 - trans);
    if ((total_a < 0.0005)) {
        return vec4(0.0, 0.0, 0.0, 0.0);
    }
    return vec4((premul / total_a), total_a);
}

void fragment() {
    COLOR = render_pixel(UV);
}
