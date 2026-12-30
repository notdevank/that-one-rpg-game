import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Night/twilight atmosphere overlay (hue-shifted indigo night via Blue Hour, never flat grey).
// Kept restrained so silhouettes, warm-umber outlines, and local glow pools stay readable.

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
    // Smooth 3-stop dusk mauve -> Blue Hour violet -> deep royal indigo night.
    // Linear-space alpha is higher than sRGB perceptual darkening, so 0.72 reads as cozy night.
    let dusk_col = srgb_rgb(92.0, 40.0, 62.0);
    let blue_hr = srgb_rgb(28.0, 30.0, 88.0);
    let night_col = srgb_rgb(10.0, 16.0, 56.0);
    let col = mix(
        mix(dusk_col, blue_hr, smoothstep(0.05, 0.52, night)),
        night_col,
        smoothstep(0.45, 0.92, night),
    );
    let a = clamp(night * 0.72 + tw * 0.14, 0.0, 0.76);
    return vec4<f32>(col, a);
}
