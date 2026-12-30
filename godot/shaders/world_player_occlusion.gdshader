// ============================================================================
// world_player_occlusion.gdshader -- GENERATED FILE, do not edit by hand.
// Source: src/smooth_terrain/shaders/player_occlusion.wesl (WESL/WGSL, Bevy)
// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader player_occlusion
// Uniform map / notes: godot/docs/research/09c-world-shaders.md
// ============================================================================

shader_type canvas_item;
render_mode unshaded;

// VertexOutput.world_position (Bevy mesh2d world px, Y up).
// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).
varying vec4 v_world_position;

// ---- Uniforms: struct PlayerOcclusionUniforms flattened, one uniform per field,
//      in the exact declaration order of the Rust struct. GDScript:
//      material.set_shader_parameter("u_<field>", Vector4(x, y, z, w)) ----

// Terrain occlusion for SpriteMaterial-extended sprites (the explorer's body, submerged
// silhouette and contact shadow).
//
// `occlusion_tex` is the view-space terrain relief map (1 texel = 1 world px): its R
// channel holds the elevation (world z in px, 0..=255) of the FRONTMOST painted terrain
// surface at that screen pixel. In the 3/4 projection `screen_y = world_y − z`, the view
// depth toward the camera is `world_y + z`, so at the same screen row a terrain pixel of
// elevation h is in front of a sprite fragment of elevation z exactly when `h > z`.
// Discarding those fragments hides the explorer behind a mountain / cliff per pixel
// while keeping everything in front of it untouched.
//
//   billboard (body, submerged silhouette): z = base_world_y + world_y_up
//     (clamped to the ground elevation below the feet so wading legs / hidden rows drawn
//      under the waterline are not eaten by the terrain pixel they overlap)
//   decal     (contact shadow)            : z = fixed ground elevation

// (view_origin_x, view_origin_y, view_w, view_h) in screen px (y down)
uniform vec4 u_view_rect = vec4(0.0, 0.0, 0.0, 0.0);

// (anchor, depth_bias_px, enabled 0/1, decal_mode 0/1)
uniform vec4 u_anchor = vec4(0.0, 1.0, 0.0, 0.0);

// (ground_z, unused, unused, unused)
uniform vec4 u_ground = vec4(0.0, 0.0, 0.0, 0.0);

// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----

// binding 21: occlusion_tex
uniform sampler2D occlusion_tex : filter_nearest, repeat_disable;

// Camera view -> world conversion for world_position: (snapped.x, snapped.y, zoom, 0).
uniform vec4 u_view_cam = vec4(0.0, 0.0, 1.0, 0.0);

vec4 render_pixel(vec2 uv_in, vec4 in_color) {
    vec4 color = in_color;
    if ((color.a <= 0.0)) {
        discard;
    }

    if ((u_anchor.z > 0.5)) {
        vec2 screen_pos = vec2(v_world_position.x, (-v_world_position.y));
        vec2 rel = (screen_pos - u_view_rect.xy);
        ivec2 dims = ivec2(int(u_view_rect.z), int(u_view_rect.w));
        ivec2 texel = ivec2(floor(rel));
        if (((((texel.x >= 0) && (texel.y >= 0)) && (texel.x < dims.x)) && (texel.y < dims.y))) {
            float terrain_z = (texelFetch(occlusion_tex, texel, 0).r * 255.0);
            float sprite_z = max((u_anchor.x + v_world_position.y), u_ground.x);
            if ((u_anchor.w > 0.5)) {
                sprite_z = u_anchor.x;
            }
            if ((terrain_z > (sprite_z + u_anchor.y))) {
                discard;
            }
        }
    }

    return color;
}

void vertex() {
    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;
    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);
    v_world_position = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);
}

void fragment() {
    COLOR = render_pixel(UV, COLOR);
}
