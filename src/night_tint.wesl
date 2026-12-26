import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Night darkness overlay: darkens the world, water reflections and sprites at night (driven
// by `SkyState`'s night / twilight factors), drawn above world sprites and the world-FX
// overlay and below the HUD UI pass. Completely transparent during the day.

struct NightTintUniforms {
    // (night_factor, twilight_factor, unused, unused)
    mood: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: NightTintUniforms;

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

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let night = clamp(u.mood.x, 0.0, 1.0);
    let tw = clamp(u.mood.y, 0.0, 1.0);
    if (night + tw * 0.25 < 0.01) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    // Deep blue night shade, warming to dusk mauve during golden hour.
    let night_col = srgb_rgb(8.0, 12.0, 34.0);
    let dusk_col = srgb_rgb(40.0, 26.0, 52.0);
    let col = mix(night_col, dusk_col, clamp(tw * 0.7, 0.0, 1.0));
    let a = clamp(night * 0.60 + tw * 0.10, 0.0, 0.80);
    return vec4<f32>(col, a);
}
