//! Fast no-props corridor preview for blending/paint iteration (PPM output).
use std::fs::File;
use std::io::Write;
use terrain_smooth::{SmoothTerrain, TILE_PX};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let seed: u64 = a.get(1).and_then(|s| s.parse().ok()).unwrap_or(7);
    let cx: i32 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let cy: i32 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
    let nx: i32 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(2);
    let ny: i32 = a.get(5).and_then(|s| s.parse().ok()).unwrap_or(2);
    let scale: usize = a.get(6).and_then(|s| s.parse().ok()).unwrap_or(2);
    let out = a.get(7).cloned().unwrap_or_else(|| "/tmp/biome_preview.ppm".into());
    if std::env::var("CLASSIC").is_ok() {
        terrain_smooth::set_g1_ground_enabled(false);
    }
    if std::env::var("G1").is_ok() {
        terrain_smooth::set_g1_ground_enabled(true);
    }
    let t = SmoothTerrain::new(seed);
    let tpx = TILE_PX as usize;
    let w = nx as usize * tpx;
    let h = ny as usize * tpx;
    let mut img = vec![0u8; w * h * 3];
    for ty in 0..ny {
        for tx in 0..nx {
            let tile = t.bake_pixels(cx + tx, cy + ty);
            for row in 0..tpx {
                for col in 0..tpx {
                    let s = (row * tpx + col) * 4;
                    let d = ((ty as usize * tpx + row) * w + tx as usize * tpx + col) * 3;
                    img[d..d + 3].copy_from_slice(&tile[s..s + 3]);
                }
            }
        }
    }
    let mut f = File::create(&out).unwrap();
    if scale == 1 {
        write!(f, "P6\n{} {}\n255\n", w, h).unwrap();
        f.write_all(&img).unwrap();
    } else {
        let (sw, sh) = (w * scale, h * scale);
        let mut big = vec![0u8; sw * sh * 3];
        for y in 0..sh {
            for x in 0..sw {
                let sx = x / scale;
                let sy = y / scale;
                let s = (sy * w + sx) * 3;
                let d = (y * sw + x) * 3;
                big[d..d + 3].copy_from_slice(&img[s..s + 3]);
            }
        }
        write!(f, "P6\n{} {}\n255\n", sw, sh).unwrap();
        f.write_all(&big).unwrap();
    }
    println!("wrote {out}");
}
