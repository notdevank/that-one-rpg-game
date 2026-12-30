//! Baked rock-shading data for the scatter rock sprites.
//!
//! Pixel-art rocks are painted as a handful of flat, hue-shifted stone tones (a ramp) over
//! a hard 1 px outline. To relight them with the live sun/moon without inventing muddy
//! colours, the bake runs once per rock sprite (at `PropArt` build time) and produces:
//!
//! * **A tangent-space normal per texel** — a rounded silhouette bevel from an exact
//!   Euclidean distance field ([`edt_1d`], distance to the nearest transparent texel),
//!   plus a light painted-luminance emboss so carved facets and seams catch the light too.
//!   The runtime adds the broad across-sprite volume tilt and the live light.
//! * **A ridge / cavity bias** — the painted luminance against its 3×3 neighbourhood:
//!   convex ridges lighten, crevices darken.
//! * **A stone ramp + per-pixel tone code** — the sprite's own stone colours sorted dark →
//!   light. Outline (silhouette ring) colours, moss / foliage greens and hue-foreign accents
//!   (crystals, ore, snow caps on non-stone families) keep tone code 0 and are never
//!   recoloured; stone pixels carry their ramp index so the shader can *select the next
//!   ramp swatch* instead of multiplying a colour (the palette-locked lighting recipe).
//!
//! Data texture layout (`Rgba8Unorm`, same dimensions as the sprite):
//! `R,G` = tangent normal xy packed `n * 0.5 + 0.5` (clamped to ±1),
//! `B` = ridge/cavity bias packed `0.5 + 0.5 * bias`,
//! `A` = stone tone code `index + 1` (`0` = outline / accent / transparent).
//!
//! The math is mirrored 1:1 in `shaders/foliage_sway.wesl`; the constants there and here
//! must stay in sync (`EMBOSS_GAIN`, `BEVEL_GAIN`, `CAVITY_GAIN`, `ROCK_RAMP_MAX`).

use bevy::math::Vec4;
use std::collections::HashMap;

/// Maximum stone-ramp swatches a rock can carry (matches `rock_ramp` in `FoliageUniforms`).
pub const ROCK_RAMP_MAX: usize = 8;
/// Silhouette bevel radius as a fraction of the shorter sprite side (px, clamped 3..=14).
pub const BEVEL_RADIUS_FRACTION: f32 = 0.18;
const BEVEL_RADIUS_MIN: f32 = 3.0;
const BEVEL_RADIUS_MAX: f32 = 14.0;
/// Tangent-normal strength at the silhouette edge (the distance-field slope).
const BEVEL_GAIN: f32 = 1.15;
/// Painted-luminance emboss strength (multiplied into the cube-root luminance gradient).
const EMBOSS_GAIN: f32 = 0.65;
/// Cavity / ridge extraction strength against the 3×3 luminance blur.
const CAVITY_GAIN: f32 = 5.0;

/// One baked shading payload for a rock sprite.
pub struct RockShadeBake {
    /// `Rgba8Unorm` bytes, `width * height * 4`, layout documented at the module top.
    pub data: Vec<u8>,
    /// Linear-RGB ramp swatches, darkest → lightest (unused slots are zero).
    pub ramp: [Vec4; ROCK_RAMP_MAX],
    pub ramp_len: usize,
}

/// sRGB byte → linear float (matches the GPU's sRGB texture decode).
fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Cube-root-of-luminance perceptual height of a painted texel (what the emboss uses).
fn paint_height(rgb: [u8; 3]) -> f32 {
    let l = 0.2126 * srgb_to_linear(rgb[0])
        + 0.7152 * srgb_to_linear(rgb[1])
        + 0.0722 * srgb_to_linear(rgb[2]);
    l.max(0.0).cbrt()
}

/// OKLab lightness of an sRGB colour (the ramp ordering + outline darkness test).
fn oklab_l(rgb: [u8; 3]) -> f32 {
    let r = srgb_to_linear(rgb[0]);
    let g = srgb_to_linear(rgb[1]);
    let b = srgb_to_linear(rgb[2]);
    let l = 0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_99 * b;
    let m = 0.211_903_50 * r + 0.680_699_55 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_84 * g + 0.629_978_70 * b;
    let cbrt = |x: f32| x.signum() * x.abs().cbrt();
    0.210_454_26 * cbrt(l) + 0.793_617_78 * cbrt(m) - 0.004_072_05 * cbrt(s)
}

/// HSV hue (0..360) and chroma (0..255) of an sRGB byte colour.
fn hue_chroma(rgb: [u8; 3]) -> (f32, f32) {
    let (r, g, b) = (rgb[0] as f32, rgb[1] as f32, rgb[2] as f32);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let chroma = mx - mn;
    if chroma <= 0.0 {
        return (0.0, 0.0);
    }
    let h = if (mx - r).abs() < 1e-4 {
        60.0 * ((g - b) / chroma).rem_euclid(6.0)
    } else if (mx - g).abs() < 1e-4 {
        60.0 * ((b - r) / chroma + 2.0)
    } else {
        60.0 * ((r - g) / chroma + 4.0)
    };
    (h.rem_euclid(360.0), chroma)
}

fn hue_diff(a: f32, b: f32) -> f32 {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d)
}

/// Exact 1D squared Euclidean distance transform (Felzenszwalb & Huttenlocher lower
/// envelope). `f` holds squared costs, `d` receives the transformed values.
fn edt_1d(f: &[f64], out: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        let mut s;
        loop {
            let fq = f[q] + (q * q) as f64;
            let fv = f[v[k]] + (v[k] * v[k]) as f64;
            s = (fq - fv) / (2.0 * (q as f64 - v[k] as f64));
            if s <= z[k] && k > 0 {
                k -= 1;
            } else {
                break;
            }
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f64::INFINITY;
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let dq = q as f64 - v[k] as f64;
        out[q] = dq * dq + f[v[k]];
    }
}

/// Euclidean distance (px) from every masked texel of a `w × h` grid to the nearest
/// unmasked texel (the area outside the grid counts as unmasked). Values at unmasked texels
/// are 0.
fn distance_field(mask: &[bool], w: usize, h: usize) -> Vec<f32> {
    const BIG: f64 = 1.0e12;
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let (pw, ph) = (w + 2, h + 2);
    let mut grid = vec![0.0f64; pw * ph];
    for py in 0..ph {
        for px in 0..pw {
            let x = px as isize - 1;
            let y = py as isize - 1;
            let inside = x >= 0
                && y >= 0
                && (x as usize) < w
                && (y as usize) < h
                && mask[y as usize * w + x as usize];
            grid[py * pw + px] = if inside { BIG } else { 0.0 };
        }
    }
    let max_side = pw.max(ph);
    let mut f = vec![0.0f64; max_side];
    let mut out = vec![0.0f64; max_side];
    let mut v = vec![0usize; max_side];
    let mut z = vec![0.0f64; max_side + 1];
    // Columns first.
    for px in 0..pw {
        for py in 0..ph {
            f[py] = grid[py * pw + px];
        }
        edt_1d(&f[..ph], &mut out[..ph], &mut v, &mut z);
        for py in 0..ph {
            grid[py * pw + px] = out[py];
        }
    }
    // Then rows.
    for py in 0..ph {
        f[..pw].copy_from_slice(&grid[py * pw..py * pw + pw]);
        edt_1d(&f[..pw], &mut out[..pw], &mut v, &mut z);
        grid[py * pw..py * pw + pw].copy_from_slice(&out[..pw]);
    }
    let mut d = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] {
                d[y * w + x] = grid[(y + 1) * pw + (x + 1)].max(0.0).sqrt() as f32;
            }
        }
    }
    d
}

/// Extract the sprite's stone ramp (dark → light) and the per-colour tone index.
/// Returns `(ramp, ramp_len, stone_index_by_colour)` or `None` when the sprite has no
/// recognizable stone family (outline-only / single-colour / all-accent art) and should
/// keep the analytic fallback shading.
fn extract_stone_ramp(
    w: usize,
    h: usize,
    base_row: usize,
    pixels: &[u8],
) -> Option<([Vec4; ROCK_RAMP_MAX], usize, HashMap<[u8; 3], usize>)> {
    let masked = |x: usize, y: usize| -> bool {
        y <= base_row && pixels[(y * w + x) * 4 + 3] >= 128
    };
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    let mut total = 0usize;
    for y in 0..=base_row.min(h - 1) {
        for x in 0..w {
            if !masked(x, y) {
                continue;
            }
            let o = (y * w + x) * 4;
            *counts.entry([pixels[o], pixels[o + 1], pixels[o + 2]]).or_default() += 1;
            total += 1;
        }
    }
    if total == 0 {
        return None;
    }
    // Silhouette ring colours = the sprite's outline ink (the 1 px ink line).
    let mut ring: HashMap<[u8; 3], usize> = HashMap::new();
    let mut ring_total = 0usize;
    for y in 0..=base_row.min(h - 1) {
        for x in 0..w {
            if !masked(x, y) {
                continue;
            }
            let boundary = [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                nx < 0
                    || ny < 0
                    || nx >= w as isize
                    || ny > base_row as isize
                    || !masked(nx as usize, ny as usize)
            });
            if boundary {
                let o = (y * w + x) * 4;
                *ring
                    .entry([pixels[o], pixels[o + 1], pixels[o + 2]])
                    .or_default() += 1;
                ring_total += 1;
            }
        }
    }
    let mut ring_sorted: Vec<([u8; 3], usize)> = ring.into_iter().collect();
    ring_sorted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut outline: Vec<[u8; 3]> = Vec::new();
    for (c, n) in &ring_sorted {
        if outline.len() >= 3 {
            break;
        }
        if *n >= 2 && *n * 100 >= ring_total.max(1) * 18 && oklab_l(*c) < 0.50 {
            outline.push(*c);
        }
    }

    // Candidate stone colours: not the outline ink, not a saturated moss green.
    let mut colours: Vec<([u8; 3], usize)> = counts
        .iter()
        .map(|(c, n)| (*c, *n))
        .filter(|(c, _)| !outline.contains(c))
        .filter(|(c, _)| {
            let (_, chroma) = hue_chroma(*c);
            !(c[1] > c[0].saturating_add(3)
                && c[1] > c[2].saturating_add(2)
                && chroma >= 32.0)
        })
        .collect();
    colours.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    // Dominant hue family (30° buckets, weighted by pixel count; chroma >= 14 only).
    let mut buckets = [0usize; 12];
    for (c, n) in &colours {
        let (hue, chroma) = hue_chroma(*c);
        if chroma >= 14.0 {
            buckets[((hue / 30.0).floor() as usize).min(11)] += *n;
        }
    }
    let mut peak: Option<usize> = None;
    for (i, n) in buckets.iter().enumerate() {
        if *n > 0 && peak.is_none_or(|p| *n > buckets[p]) {
            peak = Some(i);
        }
    }
    let peak_hue = peak.map(|b| (b as f32 + 0.5) * 30.0);

    // Neutral pixels (achromatic greys) outvote the chromatic ones on moss-capped grey
    // rocks; in that case the chromatic peak is the moss, not the stone. Only treat a green
    // peak as the stone family when chromatic pixels dominate the candidates.
    let neutral_total: usize = colours
        .iter()
        .filter(|(c, _)| hue_chroma(*c).1 <= 12.0)
        .map(|(_, n)| *n)
        .sum();
    let chroma_total: usize = colours.iter().map(|(_, n)| *n).sum::<usize>() - neutral_total;
    let peak_green = peak_hue.is_some_and(|p| (70.0..=170.0).contains(&p))
        && neutral_total * 2 < chroma_total;

    // Stone family: low-chroma neutrals + colours within 60° of the dominant hue (75° for
    // green-dominant stone like the rainforest rocks). Green-hued colours on a non-green
    // stone family are moss / foliage accents and stay outside the ramp.
    let mut stone: HashMap<[u8; 3], usize> = HashMap::new();
    for (c, n) in &colours {
        let (hue, chroma) = hue_chroma(*c);
        let green_accent = (70.0..=170.0).contains(&hue) && chroma >= 10.0;
        if green_accent && !peak_green {
            continue;
        }
        let tolerance = if peak_green { 75.0 } else { 60.0 };
        if chroma <= 12.0 || peak_hue.is_none_or(|p| hue_diff(hue, p) <= tolerance) {
            stone.insert(*c, *n);
        }
    }
    // Drop chroma outliers (gems / ore veins on an otherwise grey rock).
    let mut chromas: Vec<f32> = stone.keys().map(|c| hue_chroma(*c).1).collect();
    chromas.sort_by(|a, b| a.total_cmp(b));
    if !chromas.is_empty() {
        let median = chromas[chromas.len() / 2];
        let limit = (median * 2.4).max(50.0);
        stone.retain(|c, _| hue_chroma(*c).1 <= limit);
    }
    let stone_total: usize = stone.values().sum();
    if stone.len() < 2 || stone_total * 100 < total * 30 {
        return None;
    }

    // Ramp = up to ROCK_RAMP_MAX most-used stone colours, ordered dark → light.
    let mut stone_sorted: Vec<([u8; 3], usize)> = stone.iter().map(|(c, n)| (*c, *n)).collect();
    stone_sorted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    stone_sorted.truncate(ROCK_RAMP_MAX);
    stone_sorted.sort_by(|a, b| oklab_l(a.0).total_cmp(&oklab_l(b.0)).then(a.0.cmp(&b.0)));
    let ramp_len = stone_sorted.len();
    let ramp_colours: Vec<[u8; 3]> = stone_sorted.iter().map(|(c, _)| *c).collect();
    let ramp_l: Vec<f32> = ramp_colours.iter().map(|c| oklab_l(*c)).collect();
    let mut ramp = [Vec4::ZERO; ROCK_RAMP_MAX];
    for (i, c) in ramp_colours.iter().enumerate() {
        ramp[i] = Vec4::new(
            srgb_to_linear(c[0]),
            srgb_to_linear(c[1]),
            srgb_to_linear(c[2]),
            1.0,
        );
    }

    // Every stone colour (including rare ones beyond the 8-swatch cap) maps to the nearest
    // ramp swatch by OKLab lightness.
    let mut stone_index: HashMap<[u8; 3], usize> = HashMap::new();
    for c in stone.keys() {
        let l = oklab_l(*c);
        let idx = (0..ramp_len)
            .min_by(|&a, &b| {
                (ramp_l[a] - l)
                    .abs()
                    .total_cmp(&(ramp_l[b] - l).abs())
                    .then(a.cmp(&b))
            })
            .unwrap_or(0);
        stone_index.insert(*c, idx);
    }
    Some((ramp, ramp_len, stone_index))
}

/// Bake one rock sprite's shading data. `pixels` is the original atlas sprite (RGBA,
/// including any baked contact-shadow rows below the base line, which are ignored).
pub fn bake_rock_shade(
    width: u32,
    height: u32,
    base_offset_y: u32,
    pixels: &[u8],
) -> Option<RockShadeBake> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || pixels.len() < w * h * 4 {
        return None;
    }
    let base_row = h.saturating_sub(1 + base_offset_y as usize).min(h - 1);
    let (ramp, ramp_len, stone_index) = extract_stone_ramp(w, h, base_row, pixels)?;

    let inside = |x: usize, y: usize| -> bool {
        y <= base_row && x < w && y < h && pixels[(y * w + x) * 4 + 3] >= 128
    };
    let mut mask = vec![false; w * h];
    for y in 0..=base_row {
        for x in 0..w {
            mask[y * w + x] = inside(x, y);
        }
    }
    let dist = distance_field(&mask, w, h);
    let d_at = |x: isize, y: isize| -> f32 {
        if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
            0.0
        } else {
            dist[y as usize * w + x as usize]
        }
    };

    // Perceived painted luminance (cube-root luminance) for the emboss + cavity maps.
    let mut lum = vec![0.0f32; w * h];
    for y in 0..=base_row {
        for x in 0..w {
            if inside(x, y) {
                let o = (y * w + x) * 4;
                lum[y * w + x] = paint_height([pixels[o], pixels[o + 1], pixels[o + 2]]);
            }
        }
    }
    let lum_at = |x: isize, y: isize, fallback: f32| -> f32 {
        if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
            fallback
        } else if inside(x as usize, y as usize) {
            lum[y as usize * w + x as usize]
        } else {
            fallback
        }
    };

    let r = (w.min(h) as f32 * BEVEL_RADIUS_FRACTION)
        .clamp(BEVEL_RADIUS_MIN, BEVEL_RADIUS_MAX);
    let re = ((w.min(h) as f32 * 0.05).round() as isize).clamp(1, 2);
    let mut data = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            if !inside(x, y) || !mask[y * w + x] {
                data[o] = 128;
                data[o + 1] = 128;
                data[o + 2] = 128;
                data[o + 3] = 0;
                continue;
            }
            let xi = x as isize;
            let yi = y as isize;
            // Rounded silhouette bevel: outward = -grad(distance), weight falls to 0 at r.
            let gx = (d_at(xi + 1, yi) - d_at(xi - 1, yi)) * 0.5;
            let gy = (d_at(xi, yi + 1) - d_at(xi, yi - 1)) * 0.5;
            let gl = (gx * gx + gy * gy).sqrt();
            let d = dist[y * w + x];
            let weight = (1.0 - (d / r).min(1.0)).max(0.0);
            let mut nx = 0.0f32;
            let mut ny = 0.0f32;
            if gl > 1e-4 {
                nx += -(gx / gl) * weight * weight * BEVEL_GAIN;
                ny += -(gy / gl) * weight * weight * BEVEL_GAIN;
            }
            // Painted facet emboss: central differences of the cube-root luminance.
            let h0 = lum[y * w + x];
            let dhx = lum_at(xi + re, yi, h0) - lum_at(xi - re, yi, h0);
            let dhy = lum_at(xi, yi + re, h0) - lum_at(xi, yi - re, h0);
            nx -= dhx * EMBOSS_GAIN;
            ny -= dhy * EMBOSS_GAIN;
            // Normal xy is packed in [-1, 1]; the runtime adds the across-body volume tilt.
            let nlen = (nx * nx + ny * ny).sqrt();
            if nlen > 1.0 {
                nx /= nlen;
                ny /= nlen;
            }
            data[o] = ((nx * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            data[o + 1] = ((ny * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;

            // Ridge / cavity bias against the 3×3 neighbourhood.
            let mut sum = 0.0;
            let mut cnt: f32 = 0.0;
            for dy in -1..=1isize {
                for dx in -1..=1isize {
                    let nx_ = xi + dx;
                    let ny_ = yi + dy;
                    if nx_ >= 0
                        && ny_ >= 0
                        && (nx_ as usize) < w
                        && (ny_ as usize) <= base_row
                        && inside(nx_ as usize, ny_ as usize)
                    {
                        sum += lum[ny_ as usize * w + nx_ as usize];
                        cnt += 1.0;
                    }
                }
            }
            let local = sum / cnt.max(1.0);
            let cavity = ((local - h0) * CAVITY_GAIN).clamp(0.0, 1.0);
            let ridge = ((h0 - local) * CAVITY_GAIN).clamp(0.0, 1.0);
            let bias = ridge - cavity;
            data[o + 2] = ((0.5 + 0.5 * bias).clamp(0.0, 1.0) * 255.0).round() as u8;

            let rgb = [pixels[o], pixels[o + 1], pixels[o + 2]];
            let tone = stone_index.get(&rgb).map_or(0, |idx| (*idx + 1) as u8);
            data[o + 3] = tone;
        }
    }
    Some(RockShadeBake {
        data,
        ramp,
        ramp_len,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smooth_terrain::art::prop_sprite;
    use terrain_smooth::{Biome, PropKind};

    fn panel(data: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
        let o = (y * w + x) * 4;
        [data[o], data[o + 1], data[o + 2], data[o + 3]]
    }

    #[test]
    fn snow_pile_bakes_normal_ramp_and_tone_map() {
        let art = prop_sprite(PropKind::Rock, 17, Biome::SnowyAlpine);
        let (w, h) = (art.width as usize, art.height as usize);
        let bake = bake_rock_shade(art.width, art.height, art.base_offset_y, &art.pixels)
            .expect("the snowy pile has a stone ramp");
        assert_eq!(bake.data.len(), w * h * 4);
        assert!(
            (3..=ROCK_RAMP_MAX).contains(&bake.ramp_len),
            "pile ramp {}",
            bake.ramp_len
        );
        // Ramp swatches ascend in OKLab lightness and are linear RGB.
        for i in 1..bake.ramp_len {
            assert!(
                bake.ramp[i].x + bake.ramp[i].y + bake.ramp[i].z
                    > bake.ramp[i - 1].x + bake.ramp[i - 1].y + bake.ramp[i - 1].z,
                "ramp must run dark → light"
            );
        }
        // Some opaque pixels get a stone tone; transparent pixels and the baked band stay 0.
        let mut stone = 0usize;
        let mut alpha_nonzero_outside = 0usize;
        for y in 0..h {
            for x in 0..w {
                let p = panel(&bake.data, w, x, y);
                let o = (y * w + x) * 4;
                if p[3] > 0 {
                    assert!(art.pixels[o + 3] >= 128, "only opaque art gets a tone");
                    assert!(p[3] as usize <= bake.ramp_len, "tone code inside ramp");
                    stone += 1;
                }
                if art.pixels[o + 3] < 128 && p[3] != 0 {
                    alpha_nonzero_outside += 1;
                }
            }
        }
        assert!(stone > 500, "most pile pixels belong to the stone ramp ({stone})");
        assert_eq!(alpha_nonzero_outside, 0, "transparent/baked-band pixels keep tone 0");
        // Deterministic bake.
        let again = bake_rock_shade(art.width, art.height, art.base_offset_y, &art.pixels).unwrap();
        assert_eq!(bake.data, again.data);
        assert_eq!(bake.ramp_len, again.ramp_len);
    }

    #[test]
    fn outline_ink_never_receives_a_stone_tone() {
        let art = prop_sprite(PropKind::Rock, 2, Biome::EmeraldMeadow);
        let (w, h) = (art.width as usize, art.height as usize);
        let base_row = h - 1 - art.base_offset_y as usize;
        let bake = bake_rock_shade(art.width, art.height, art.base_offset_y, &art.pixels).unwrap();
        // Dominant silhouette-ring colour = the outline ink.
        let mut ring: HashMap<[u8; 3], usize> = HashMap::new();
        for y in 0..=base_row {
            for x in 0..w {
                let o = (y * w + x) * 4;
                if art.pixels[o + 3] < 128 {
                    continue;
                }
                let boundary = [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    nx < 0
                        || ny < 0
                        || nx >= w as isize
                        || ny > base_row as isize
                        || art.pixels[(ny as usize * w + nx as usize) * 4 + 3] < 128
                });
                if boundary {
                    *ring.entry([art.pixels[o], art.pixels[o + 1], art.pixels[o + 2]])
                        .or_default() += 1;
                }
            }
        }
        let ink = ring.into_iter().max_by_key(|(_, n)| *n).unwrap().0;
        let mut ink_pixels = 0usize;
        for y in 0..=base_row {
            for x in 0..w {
                let o = (y * w + x) * 4;
                if [art.pixels[o], art.pixels[o + 1], art.pixels[o + 2]] == ink
                    && art.pixels[o + 3] >= 128
                {
                    ink_pixels += 1;
                    assert_eq!(
                        panel(&bake.data, w, x, y)[3],
                        0,
                        "outline ink at ({x},{y}) must stay outside the stone ramp"
                    );
                }
            }
        }
        assert!(ink_pixels > 50, "boulder outline ink found ({ink_pixels} px)");
    }

    #[test]
    fn scatter_rocks_mostly_bake_a_ramp() {
        let mut ok = 0;
        let mut total = 0;
        for biome in Biome::ALL {
            for v in 0..20u8 {
                total += 1;
                let art = prop_sprite(PropKind::Rock, v, biome);
                if let Some(bake) =
                    bake_rock_shade(art.width, art.height, art.base_offset_y, &art.pixels)
                {
                    ok += 1;
                    assert!(bake.ramp_len >= 2 && bake.ramp_len <= ROCK_RAMP_MAX);
                }
            }
        }
        assert!(
            ok * 100 >= total * 95,
            "baked ramp for {ok}/{total} scatter rocks (expect ≥ 95 %; the rest keep the analytic fallback)"
        );
    }
}
