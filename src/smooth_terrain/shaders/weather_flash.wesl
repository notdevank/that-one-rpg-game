import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

// Lightning exposure-lift pass (Multiply blend: dst * factor).
//
// A plain overlay quad cannot read the finished world colour, so instead of an additive
// white wash (which flattens warm-umber ink) this multiplies the frame by a blue-biased
// factor slightly above 1. Dark pixel art ink scales proportionally and stays dark, while
// midtones lift just enough to read as a flash. At the peak envelope (0.34) the factor is
// about (1.10, 1.14, 1.24) — under 10% luminance change on a midtone and no colour inversion.

struct WeatherFlashUniforms {
    // (flash 0..0.34, unused, unused, unused)
    flash: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: WeatherFlashUniforms;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let f = clamp(u.flash.x, 0.0, 0.34);
    let factor = vec3<f32>(1.0) + vec3<f32>(0.294, 0.412, 0.706) * f;
    return vec4<f32>(factor, 1.0);
}
