//! Temporary diagnostic: biome layout, run lengths and transition density.
use std::fs::File;
use std::io::Write;
use terrain_smooth::{Biome, SmoothTerrain, biome::biome_weights};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(7);
    let terrain = SmoothTerrain::new(seed);
    let ext: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1800.0);
    let step: f32 = 8.0;
    let n = ((2.0 * ext) / step) as usize;
    let mut labels = vec![0u8; n * n];
    let mut tints = vec![0u8; n * n];
    let colors: [[u8; 3]; 9] = [
        [86, 160, 86], [196, 128, 48], [40, 110, 100], [210, 226, 246], [74, 110, 80],
        [220, 180, 80], [236, 196, 130], [30, 100, 64], [140, 140, 140],
    ];
    let mut map = vec![0u8; n * n * 3];
    for j in 0..n {
        for i in 0..n {
            let x = -ext + i as f32 * step;
            let y = -ext + j as f32 * step;
            let b = terrain.biome_at(x, y);
            let (t, m, e) = terrain.climate_and_elev_at(x, y);
            let w = biome_weights(t, m, e);
            let mut sorted = w;
            sorted.sort_by(|a, b| b.partial_cmp(a).unwrap());
            let second = sorted[1];
            labels[j * n + i] = b as u8;
            tints[j * n + i] = (second.min(0.5) * 2.0 * 255.0) as u8;
            let c = colors[b.index()];
            let f = 0.70 + 0.30 * (second * 2.0).min(1.0);
            let o = (j * n + i) * 3;
            map[o] = (c[0] as f32 * f) as u8;
            map[o + 1] = (c[1] as f32 * f) as u8;
            map[o + 2] = (c[2] as f32 * f) as u8;
        }
    }
    // run lengths along rows/columns (only interior land not filtered; climate labels).
    let mut runs = Vec::new();
    for j in (0..n).step_by(4) {
        let mut start = 0usize;
        for i in 1..n {
            if labels[j * n + i] != labels[j * n + i - 1] {
                runs.push((i - start) as f32 * step);
                start = i;
            }
        }
    }
    runs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mean: f32 = runs.iter().sum::<f32>() / runs.len() as f32;
    let median = runs[runs.len() / 2];
    let p10 = runs[runs.len() / 10];
    let p25 = runs[runs.len() / 4];
    println!("seed {seed} extent ±{ext} step {step}: {} runs, mean run {:.0}px, median {:.0}px, p10 {:.0}px, p25 {:.0}px", runs.len(), mean, median, p10, p25);
    // transitions count per 512px window
    let mut cell_trans = Vec::new();
    let win = 512.0f32;
    let wcells = ((2.0 * ext) / win) as usize;
    for wy in 0..wcells {
        for wx in 0..wcells {
            let i0 = (wx as f32 * win / step) as usize;
            let j0 = (wy as f32 * win / step) as usize;
            let i1 = (((wx as f32 + 1.0) * win) / step) as usize;
            let j1 = (((wy as f32 + 1.0) * win) / step) as usize;
            let mut set = [false; 9];
            for j in j0..j1.min(n) {
                for i in i0..i1.min(n) {
                    set[labels[j * n + i] as usize] = true;
                }
            }
            cell_trans.push(set.iter().filter(|&&b| b).count());
        }
    }
    let avg_kinds: f32 = cell_trans.iter().sum::<usize>() as f32 / cell_trans.len() as f32;
    println!("avg distinct biomes per 512×512px window: {:.2} (max {})", avg_kinds, cell_trans.iter().max().unwrap());
    // sample transect
    print!("transect y=0: ");
    let mut last = 255u8;
    let mut run_start = -ext;
    for i in 0..n {
        let x = -ext + i as f32 * step;
        let b = terrain.biome_at(x, 0.0).index() as u8;
        if b != last {
            if last != 255 { print!("{}[{:.0}..{:.0}] ", Biome::from_index(last as usize).name(), run_start, x); }
            last = b; run_start = x;
        }
    }
    println!("{}[{:.0}..{:.0}]", Biome::from_index(last as usize).name(), run_start, ext);
    // write PPM (RGB)
    let path = format!("/tmp/biome_diag_{seed}.ppm");
    let mut f = File::create(&path).unwrap();
    write!(f, "P6\n{} {}\n255\n", n, n).unwrap();
    f.write_all(&map).unwrap();
    println!("wrote {path} ({n}x{n})");
}
