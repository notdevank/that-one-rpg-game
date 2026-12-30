import bevy_sprite_render::{
    mesh2d::vertex_output::VertexOutput,
    sprite_mesh::functions as sprite_fn,
};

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

struct PlayerOcclusionUniforms {
    // (view_origin_x, view_origin_y, view_w, view_h) in screen px (y down)
    view_rect: vec4<f32>,
    // (anchor, depth_bias_px, enabled 0/1, decal_mode 0/1)
    anchor: vec4<f32>,
    // (ground_z, unused, unused, unused)
    ground: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(20) var<uniform> u: PlayerOcclusionUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(21) var occlusion_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(22) var occlusion_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = sprite_fn::sample_final_color(in.uv, in.instance_index);
    if (color.a <= 0.0) {
        discard;
    }

    if (u.anchor.z > 0.5) {
        let screen_pos = vec2<f32>(in.world_position.x, -in.world_position.y);
        let rel = screen_pos - u.view_rect.xy;
        let dims = vec2<i32>(i32(u.view_rect.z), i32(u.view_rect.w));
        let texel = vec2<i32>(floor(rel));
        if (texel.x >= 0 && texel.y >= 0 && texel.x < dims.x && texel.y < dims.y) {
            let terrain_z = textureLoad(occlusion_tex, texel, 0).r * 255.0;
            var sprite_z = max(u.anchor.x + in.world_position.y, u.ground.x);
            if (u.anchor.w > 0.5) {
                sprite_z = u.anchor.x;
            }
            if (terrain_z > sprite_z + u.anchor.y) {
                discard;
            }
        }
    }

    return color;
}
