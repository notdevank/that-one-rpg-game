// ============================================================================
// world_terrain_relief.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/terrain_relief.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader terrain_relief
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// ---- Uniforms: struct TerrainReliefUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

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

// (elapsed, view_w, view_h, y_scale = 1.0)
uniform vec4 u_time_and_screen = vec4(0.0, 0.0, 0.0, 0.0);

// (light_x, light_y, light_z, light_strength) — sun by day, moon by night
uniform vec4 u_sun_dir = vec4(0.0, 0.0, 0.0, 0.0);

// (day_factor, twilight_factor, night_factor, unused)
uniform vec4 u_mood = vec4(0.0, 0.0, 0.0, 0.0);

// (shadow_strength, ao_strength, form_strength, sun_catch_strength)
uniform vec4 u_fx_strength = vec4(0.0, 0.0, 0.0, 0.0);

// (active 0/1, pass_id 0 surface / 1 unused, view_origin_x, view_origin_y)
uniform vec4 u_params = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 1: world_tex
uniform sampler2D world_tex : filter_nearest, repeat_disable;

// binding 3: shadow_mask_tex
uniform sampler2D shadow_mask_tex : filter_nearest, repeat_disable;

float height_at(ivec2 p, ivec2 dims) {
    if (((((p.x < 0) || (p.y < 0)) || (p.x >= dims.x)) || (p.y >= dims.y))) {
        return 0.0;
    }
    return (texelFetch(world_tex, p, 0).r * 255.0);
}

// 4x4 ordered-dither threshold matrix (0.03125..0.96875), anchored to world pixels so the
// pixel-art halftone stays locked to the cliff while the camera scrolls.
float bayer4(ivec2 p) {
    float m[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

    int idx = (((p.y & 3) * 4) + (p.x & 3));
    return ((m[idx] + 0.5) / 16.0);
}

// Unbiased ordered-dither quantiser: snaps `x` to steps of `q` with a Bayer threshold.
float dither_q(float x, float q, float b) {
    float s = (max(x, 0.0) / max(q, 0.0001));
    float lo = floor(s);
    return clamp(((lo + step(b, (s - lo))) * q), 0.0, 1.0);
}

vec4 render_pixel(vec2 uv_in) {
    if (((u_params.x < 0.5) || (u_params.y >= 0.5))) {
        discard;
    }

    vec2 view_size = vec2(u_time_and_screen.y, u_time_and_screen.z);
    ivec2 dims = ivec2(int(u_time_and_screen.y), int(u_time_and_screen.z));
    vec2 px = floor((uv_in * view_size));
    ivec2 px_i = clamp(ivec2(px), ivec2(0, 0), (dims - ivec2(1, 1)));
    float y_scale = u_time_and_screen.w;
    // World-anchored screen-pixel coords for camera-independent ordered dither.
    ivec2 wpx = (px_i + ivec2(int(round(u_params.z)), int(round(u_params.w))));
    float bayer = bayer4(wpx);

    vec3 sun = normalize(u_sun_dir.xyz);
    float lstr = clamp(u_sun_dir.w, 0.0, 1.0);
    float day = clamp(u_mood.x, 0.0, 1.0);

    vec4 self_w = texelFetch(world_tex, px_i, 0);
    float h = (self_w.r * 255.0);
    float kind = (self_w.b * 255.0);
    float elevated = step(0.5, self_w.a);
    bool is_rock = ((kind > 1.5) && (kind < 2.5));

    vec3 premul = vec3(0.0);
    float trans = 1.0;

    // Subtle crisp cliff-base contact AO (8 dirs x 2 tight radii — hugs walls without blotching open grass).
    float ao_strength = u_fx_strength.y;
    if ((ao_strength > 0.01)) {
        vec2 dirs[8] = vec2[8](vec2(1.0, 0.0), vec2(0.707, 0.707), vec2(0.0, 1.0), vec2((-0.707), 0.707), vec2((-1.0), 0.0), vec2((-0.707), (-0.707)), vec2(0.0, (-1.0)), vec2(0.707, (-0.707)));

        float occ = 0.0;
        for (int i = 0; (i < 8); i = (i + 1)) {
            vec2 d = dirs[i];
            ivec2 p1 = (px_i + ivec2(int(round((d.x * 2.0))), int(round((d.y * 2.0)))));
            ivec2 p2 = (px_i + ivec2(int(round((d.x * 5.0))), int(round((d.y * 5.0)))));
            float dh1 = max((height_at(p1, dims) - h), 0.0);
            float dh2 = max((height_at(p2, dims) - h), 0.0);
            occ += (clamp(((dh1 - 1.5) / 14.0), 0.0, 1.0) * 0.65);
            occ += (clamp(((dh2 - 3.0) / 22.0), 0.0, 1.0) * 0.35);
        }
        float ao = clamp((occ / 8.0), 0.0, 1.0);
        // Ordered-dither AO into 4 halftone levels (classic stippled rock-base shade).
        float ao_q = dither_q(ao, (1.0 / 3.0), bayer);
        float ao_a = ((ao_q * ao_strength) * 0.24);
        if ((ao_a > 0.004)) {
            // Cool indigo-umber shadow instead of flat black mud.
            vec3 ao_col = vec3(0.04, 0.05, 0.11);
            premul += ((trans * ao_col) * ao_a);
            trans *= (1.0 - ao_a);
        }
    }

    // Gentle stepped rock/cliff-face normal shading & warm sun / cool moon catch ONLY on cliffs.
    if (((is_rock && (elevated > 0.5)) && ((u_fx_strength.z > 0.01) || (u_fx_strength.w > 0.01)))) {
        float hx = (height_at((px_i + ivec2(1, 0)), dims) - height_at((px_i - ivec2(1, 0)), dims));
        float hy = (height_at((px_i + ivec2(0, 1)), dims) - height_at((px_i - ivec2(0, 1)), dims));
        vec3 n = normalize(vec3(((-hx) * 0.55), 1.0, (((-hy) * 0.55) * y_scale)));
        float ndl = dot(n, sun);
        // Ordered-dithered form shade on faces turned away from the sun.
        float away = smoothstep((-0.08), (-0.58), ndl);
        float away_q = dither_q(away, (1.0 / 3.0), bayer);
        float form_a = ((away_q * u_fx_strength.z) * (0.14 + (0.10 * lstr)));
        if ((form_a > 0.004)) {
            vec3 shade_col = vec3(0.06, 0.07, 0.16);
            premul += ((trans * shade_col) * form_a);
            trans *= (1.0 - form_a);
        }
        // Subtle stepped warm sun / cool moon rim catch on sunlit rock crests.
        float catch_t = smoothstep(0.50, 0.80, ndl);
        float catch_q = dither_q(catch_t, 0.5, bayer);
        float catch_a = (((catch_q * u_fx_strength.w) * lstr) * 0.16);
        if ((catch_a > 0.004)) {
            vec3 catch_col = mix(vec3(0.55, 0.72, 1.0), vec3(1.0, 0.88, 0.62), day);
            premul += ((trans * catch_col) * catch_a);
            trans *= (1.0 - catch_a);
        }
    }

    float total_a = (1.0 - trans);
    if ((total_a < 0.002)) {
        discard;
    }
    return vec4((premul / total_a), total_a);
}

void fragment() {
    COLOR = render_pixel(UV);
}
