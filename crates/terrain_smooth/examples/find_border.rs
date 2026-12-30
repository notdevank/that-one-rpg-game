use terrain_smooth::{Biome, SmoothTerrain, biome::biome_weights};
fn main() {
    let t = SmoothTerrain::new(7);
    let mut n = 0;
    for iy in 0..90 {
        for ix in 0..90 {
            let x = -1800.0 + ix as f32 * 40.0 + 20.0;
            let y = -1800.0 + iy as f32 * 40.0 + 20.0;
            let s = t.sample_at(x, y);
            if s.coast > -0.2 || s.river < 1.5 || s.soft > 0.3 { continue; }
            let (tt, mm) = t.climate_point(x, y);
            let w = biome_weights(tt, mm, s.elev);
            let mut idx: Vec<usize> = (0..9).collect();
            idx.sort_by(|&a, &b| w[b].partial_cmp(&w[a]).unwrap());
            let b1 = Biome::ALL[idx[0]]; let b2 = Biome::ALL[idx[1]];
            let frac = w[idx[1]] / (w[idx[0]] + w[idx[1]]).max(1e-5);
            if !(0.25..=0.40).contains(&frac) || s.elev > 0.55 { continue; }
            let tx = (x / 256.0).floor() as i32;
            let ty = ((y - t.height_at(x, y)) / 256.0).floor() as i32;
            println!("({x:.0},{y:.0}) screen tile ({tx},{ty}) soft {:.2} elev {:.2} frac {:.2} {} / {} share {:.2}",
                s.soft, s.elev, frac, b1.name(), b2.name(), w[idx[0]]);
            n += 1;
            if n >= 12 { return; }
        }
    }
}
