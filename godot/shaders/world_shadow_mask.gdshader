// ============================================================================
// world_shadow_mask.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/world_shadow_mask.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader mask
// Uniform map / notes: godot/docs/research/02b-shader-port-notes.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// ---- Uniforms: struct WorldShadowMaskUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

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

// (elapsed_secs, view_w, view_h, perspective_y_scale)
uniform vec4 u_time_and_screen = vec4(0.0, 480.0, 270.0, 0.64);

// (light_x, light_y, light_z, light_strength) — sun by day, moon by night
uniform vec4 u_light_dir = vec4(0.0, 1.0, 0.0, 1.0);

// (max_height_px, unused, unused, unused)
uniform vec4 u_params = vec4(24.0, 0.0, 0.0, 0.0);

// (view_x, view_y, body_height_px, footprint_radius_px) — explorer cast shadow; height 0 off
uniform vec4 u_player_info = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: world_tex
uniform sampler2D world_tex : filter_nearest, repeat_disable;

vec4 render_pixel(vec2 uv_in) {
    vec2 view_size = vec2(u_time_and_screen.y, u_time_and_screen.z);
    vec2 px = floor((uv_in * view_size));
    vec2 pos = (px + 0.5);
    ivec2 dims = ivec2(int(u_time_and_screen.y), int(u_time_and_screen.z));
    ivec2 px_i = clamp(ivec2(px), ivec2(0, 0), (dims - ivec2(1, 1)));
    float y_scale = u_time_and_screen.w;

    vec3 light = normalize(u_light_dir.xyz);
    float lstr = u_light_dir.w;
    if (((lstr < 0.01) || (light.y < 0.02))) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }

    vec4 self_w = texelFetch(world_tex, px_i, 0);
    float h = (self_w.r * 255.0);
    float max_h = max(u_params.x, 1.0);

    // Ground-projected travel per 1 px of ray height: a blocker `th` px above the ground is
    // reached `th * march` away along the sun direction (with the 3/4 y foreshortening).
    float sun_up = max(light.y, 0.12);
    vec2 march = (vec2(light.x, (light.z * y_scale)) / sun_up);
    float step_px = length(march);
    // Sub-sample each height unit so no ray step exceeds 1.5 virtual px. The old single step
    // per height unit jumped ~6 px at low sun, aliasing long shadows into dotted holes and
    // detached patches. Work per pixel is capped; at very low sun the light strength already
    // fades shadows out.
    float subs = clamp(ceil((step_px / 1.5)), 1.0, 8.0);
    float dt = (1.0 / subs);
    int total_steps = min(int(ceil((max_h * subs))), 144);

    float hit = 0.0;
    float closeness = 0.0;
    for (int i = 1; (i <= total_steps); i = (i + 1)) {
        float th = (float(i) * dt);
        vec2 sp = (pos + (march * th));
        if (((((sp.x < 0.0) || (sp.y < 0.0)) || (sp.x >= view_size.x)) || (sp.y >= view_size.y))) {
            break;
        }
        vec4 sw = texelFetch(world_tex, ivec2(floor(sp)), 0);
        float sh = (sw.r * 255.0);
        float ray_h = (h + th);
        if ((sh > ray_h)) {
            // Fractional coverage over ~1.5 px of penetration softens the silhouette before
            // the composite blur so edges are silky instead of binary stair-steps.
            hit = clamp(((sh - ray_h) / 1.5), 0.0, 1.0);
            float rise = clamp(((sh - h) / max_h), 0.0, 1.0);
            float reach = clamp((th / max_h), 0.0, 1.0);
            closeness = (1.0 - clamp(((0.70 * rise) + (0.40 * reach)), 0.0, 1.0));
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
    vec4 pi = u_player_info;
    if (((pi.z > 0.5) && (pi.w > 0.5))) {
        float march_len = max(length(march), 0.0001);
        float travel = min(pi.z, (64.0 / march_len));
        vec2 dir = (march / march_len);
        vec2 origin = (pi.xy - (dir * 3.0));
        vec2 seg = (-(march * travel));
        float seg_len2 = max(dot(seg, seg), 0.0001);
        float tt = clamp((dot((pos - origin), seg) / seg_len2), 0.0, 1.0);
        vec2 center = (origin + (seg * tt));
        vec2 d = (pos - center);
        // Ground footprint ellipse (3/4 top-down view: wider than deep).
        vec2 rr = vec2(pi.w, (pi.w * 0.52));
        float q = length((d / rr));
        float p_cov = clamp(((1.04 - q) * 3.0), 0.0, 1.0);
        if ((p_cov > 0.001)) {
            float p_close = (1.0 - (tt * 0.72));
            if ((p_cov > hit)) {
                hit = p_cov;
                closeness = p_close;
            } else {
                closeness = max(closeness, p_close);
            }
        }
    }
    return vec4(hit, clamp(closeness, 0.0, 1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV);
}
