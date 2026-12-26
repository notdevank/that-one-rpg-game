//! Temporary placeholder skybox for the isolated Pond water test scene.
//!
//! The Pond scene reflects a real cubemap in `water_pixel.wesl`: for every water pixel the
//! shader builds a reflection vector from the 3/4-top-down view ray and the live wave normal,
//! then samples this cube. Until the game's real skybox exists, [`build_placeholder_sky_cubemap`]
//! generates a complete six-face sky in code (zenith → horizon gradient, pixel clouds, sun disc
//! with glow, and a muted lower dome) so sky reflections are available at any time of day.
//! Swapping in the real skybox later only means binding a different cube [`Image`] handle to
//! `WaterPixelMaterial::sky_cube`; the shader and scene need no changes.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{
        Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
    },
};

/// Edge length (texels) of each face in the placeholder sky cubemap.
pub const SKY_CUBEMAP_FACE_SIZE: u32 = 64;

/// Cube layer order mandated by WebGPU: `+X, -X, +Y, -Y, +Z, -Z`.
pub const SKY_FACE_ORDER: [&str; 6] = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"];

/// Direction of the placeholder sun in cube space (`+X` east, `+Y` up, `+Z` south / toward camera).
pub const PLACEHOLDER_SUN_DIR: [f32; 3] = [-0.30, 0.66, -0.69];

/// WebGPU cube-map lookup inverse: face index (`0..6`, order [`SKY_FACE_ORDER`]) plus face UV
/// (`u` right, `v` down, both `0..=1`) → unit direction the shader would sample that texel with.
pub fn cube_face_direction(face: usize, u: f32, v: f32) -> Vec3 {
    let s = 2.0 * u - 1.0;
    let t = 2.0 * v - 1.0;
    let d = match face {
        0 => Vec3::new(1.0, -t, -s),  // +X
        1 => Vec3::new(-1.0, -t, s),  // -X
        2 => Vec3::new(s, 1.0, t),    // +Y
        3 => Vec3::new(s, -1.0, -t),  // -Y
        4 => Vec3::new(s, -t, 1.0),   // +Z
        5 => Vec3::new(-s, -t, -1.0), // -Z
        _ => Vec3::NEG_Y,
    };
    d.normalize()
}

/// Builds the procedural six-face placeholder sky cubemap as a `TextureViewDimension::Cube`
/// image bound by the water material (nearest-filtered to match the pixel-art pipeline).
pub fn build_placeholder_sky_cubemap() -> Image {
    let size = SKY_CUBEMAP_FACE_SIZE;
    let face_bytes = (size * size * 4) as usize;
    let mut data = vec![0u8; face_bytes * 6];
    for face in 0..6usize {
        let layer = &mut data[face * face_bytes..(face + 1) * face_bytes];
        for py in 0..size {
            for px in 0..size {
                let u = (px as f32 + 0.5) / size as f32;
                let v = (py as f32 + 0.5) / size as f32;
                let dir = cube_face_direction(face, u, v);
                let rgba = placeholder_sky_color(dir);
                let off = ((py * size + px) * 4) as usize;
                layer[off..off + 4].copy_from_slice(&rgba);
            }
        }
    }

    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("placeholder_sky_cubemap_nearest".to_string()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    image
}

/// sRGB8 sky color for one unit direction of the placeholder dome.
pub fn placeholder_sky_color(dir: Vec3) -> [u8; 4] {
    let dir = dir.normalize_or(Vec3::Y);
    let y = dir.y;
    if y >= 0.0 {
        // Zenith → mid-sky → warm horizon gradient.
        let t = y.clamp(0.0, 1.0).powf(0.56);
        let horizon = [212.0_f32, 236.0, 250.0];
        let mid = [122.0, 186.0, 244.0];
        let zenith = [48.0, 112.0, 220.0];
        let mut c = if t < 0.42 {
            mix_rgb(horizon, mid, t / 0.42)
        } else {
            mix_rgb(mid, zenith, (t - 0.42) / 0.58)
        };
        // Warm haze hugging the horizon line all around the dome.
        let haze = 1.0 - smoothstep_f(0.0, 0.16, y);
        c = mix_rgb(c, [255.0, 236.0, 208.0], haze * 0.22);

        // Pixel clouds from seamless 3D value fbm (no cube-edge seams).
        let n = fbm3(dir * Vec3::new(2.7, 4.2, 2.7) + Vec3::new(3.7, 1.3, -2.1), 4);
        let band = smoothstep_f(0.03, 0.16, y) * (1.0 - 0.55 * smoothstep_f(0.74, 0.98, y));
        let cov = (n - 0.53) * 3.6 * band;
        if cov > 0.62 {
            c = [252.0, 253.0, 255.0]; // sunlit cloud top
        } else if cov > 0.26 {
            c = mix_rgb(c, [228.0, 240.0, 252.0], 0.62); // cloud body
        } else if cov > 0.14 {
            c = mix_rgb(c, [196.0, 216.0, 240.0], 0.34); // soft underside fringe
        }

        // Sun: warm glow, then a crisp three-step pixel disc.
        let sun = Vec3::from_array(PLACEHOLDER_SUN_DIR).normalize_or(Vec3::Y);
        let ang = dir.dot(sun).clamp(-1.0, 1.0).acos();
        let glow = (-(ang * ang) / (0.34 * 0.34)).exp();
        c = mix_rgb(c, [255.0, 236.0, 186.0], (glow * 0.42).min(1.0));
        if ang < 0.082 {
            c = [255.0, 240.0, 196.0];
        }
        if ang < 0.054 {
            c = [255.0, 250.0, 226.0];
        }
        if ang < 0.034 {
            c = [255.0, 255.0, 248.0];
        }
        to_rgba(c)
    } else {
        // Lower dome: muted reflected bank / tree-line so down-tilted ripples never show a void.
        let t = (-y).clamp(0.0, 1.0);
        let near = [104.0_f32, 138.0, 108.0];
        let far = [30.0_f32, 58.0, 52.0];
        let mut c = mix_rgb(near, far, t.powf(0.62));
        let n = fbm3(dir * 4.1 + Vec3::new(-1.4, 2.2, 0.6), 2);
        c = mix_rgb(
            c,
            [70.0, 104.0, 84.0],
            ((n - 0.45) * 1.3).clamp(0.0, 1.0) * (1.0 - t),
        );
        to_rgba(c)
    }
}

fn to_rgba(c: [f32; 3]) -> [u8; 4] {
    [
        c[0].round().clamp(0.0, 255.0) as u8,
        c[1].round().clamp(0.0, 255.0) as u8,
        c[2].round().clamp(0.0, 255.0) as u8,
        255,
    ]
}

fn mix_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn smoothstep_f(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash3(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b58f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x1b87_3593);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn value_noise3(p: Vec3) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (ix, iy, iz) = (i.x as i32, i.y as i32, i.z as i32);
    let c000 = hash3(ix, iy, iz);
    let c100 = hash3(ix + 1, iy, iz);
    let c010 = hash3(ix, iy + 1, iz);
    let c110 = hash3(ix + 1, iy + 1, iz);
    let c001 = hash3(ix, iy, iz + 1);
    let c101 = hash3(ix + 1, iy, iz + 1);
    let c011 = hash3(ix, iy + 1, iz + 1);
    let c111 = hash3(ix + 1, iy + 1, iz + 1);
    let x00 = c000 + (c100 - c000) * u.x;
    let x10 = c010 + (c110 - c010) * u.x;
    let x01 = c001 + (c101 - c001) * u.x;
    let x11 = c011 + (c111 - c011) * u.x;
    let y0 = x00 + (x10 - x00) * u.y;
    let y1 = x01 + (x11 - x01) * u.y;
    y0 + (y1 - y0) * u.z
}

fn fbm3(p: Vec3, octaves: u32) -> f32 {
    let mut amp = 0.5_f32;
    let mut freq = 1.0_f32;
    let mut sum = 0.0_f32;
    let mut norm = 0.0_f32;
    for _ in 0..octaves {
        sum += value_noise3(p * freq) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_cubemap_is_six_square_faces() {
        let img = build_placeholder_sky_cubemap();
        assert_eq!(img.texture_descriptor.size.width, SKY_CUBEMAP_FACE_SIZE);
        assert_eq!(img.texture_descriptor.size.height, SKY_CUBEMAP_FACE_SIZE);
        assert_eq!(img.texture_descriptor.size.depth_or_array_layers, 6);
        assert_eq!(img.texture_descriptor.format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(
            img.texture_view_descriptor
                .as_ref()
                .and_then(|v| v.dimension),
            Some(TextureViewDimension::Cube)
        );
        assert_eq!(
            img.data.as_ref().map(|d| d.len()),
            Some((SKY_CUBEMAP_FACE_SIZE * SKY_CUBEMAP_FACE_SIZE * 4 * 6) as usize)
        );
    }

    #[test]
    fn cube_face_centers_map_to_their_axis() {
        let axes = [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ];
        for (face, axis) in axes.iter().enumerate() {
            let d = cube_face_direction(face, 0.5, 0.5);
            assert!(
                d.distance(*axis) < 1e-5,
                "face {face} ({}) center should map to {axis:?}, got {d:?}",
                SKY_FACE_ORDER[face]
            );
        }
    }

    #[test]
    fn adjacent_faces_share_edge_directions() {
        // Direction (1, 0.4, 1) lies on the shared edge of +X (u = 0) and +Z (u = 1).
        let from_x = cube_face_direction(0, 0.0, 0.3);
        let from_z = cube_face_direction(4, 1.0, 0.3);
        assert!(from_x.distance(from_z) < 1e-4, "{from_x:?} vs {from_z:?}");
        assert_eq!(placeholder_sky_color(from_x), placeholder_sky_color(from_z));
    }

    #[test]
    fn cube_faces_pin_webgpu_v_down_orientation() {
        // Top row (v = 0) of +X is the +Y edge → normalize(1, 1, 0); top row of +Y is the
        // -Z edge → normalize(0, 1, -1). A vertical face flip would break these.
        let plus_x_top = cube_face_direction(0, 0.5, 0.0);
        assert!(
            plus_x_top.distance(Vec3::new(1.0, 1.0, 0.0).normalize()) < 1e-5,
            "+X top row should map to (1, 1, 0), got {plus_x_top:?}"
        );
        let plus_y_top = cube_face_direction(2, 0.5, 0.0);
        assert!(
            plus_y_top.distance(Vec3::new(0.0, 1.0, -1.0).normalize()) < 1e-5,
            "+Y top row should map to (0, 1, -1), got {plus_y_top:?}"
        );
        let plus_y_bottom = cube_face_direction(2, 0.5, 1.0);
        assert!(
            plus_y_bottom.distance(Vec3::new(0.0, 1.0, 1.0).normalize()) < 1e-5,
            "+Y bottom row should map to (0, 1, 1), got {plus_y_bottom:?}"
        );
    }

    #[test]
    fn placeholder_sky_is_blue_above_grounded_below_and_sunny() {
        let zenith = placeholder_sky_color(Vec3::Y);
        assert!(
            zenith[2] > zenith[0] + 80,
            "zenith should read blue: {zenith:?}"
        );
        let ground = placeholder_sky_color(Vec3::NEG_Y);
        assert!(
            ground[1] > ground[0],
            "lower dome should read as greenery: {ground:?}"
        );
        let sun = placeholder_sky_color(Vec3::from_array(PLACEHOLDER_SUN_DIR).normalize());
        assert!(
            sun[0] > 240 && sun[1] > 240 && sun[2] > 200,
            "sun disc should be bright warm white: {sun:?}"
        );
        let away = placeholder_sky_color(Vec3::new(0.0, 0.25, 0.97));
        assert_ne!(sun, away, "sun direction must stand out from the rest of the sky");
    }
}
