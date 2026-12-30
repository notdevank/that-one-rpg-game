use terrain_smooth::{Biome, SmoothTerrain, biome::biome_weights};
fn main() {
    let t = SmoothTerrain::new(7);
    // corridor: world x 768..1792, y -512..256
    for iy in 0..12 {
        let y = -512.0 + iy as f32 * 64.0 + 8.0;
        let mut line = String::new();
        for ix in 0..16 {
            let x = 768.0 + ix as f32 * 64.0 + 8.0;
            let s = t.sample_at(x, y);
            let (tt, mm) = t.climate_point(x, y);
            let w = biome_weights(tt, mm, s.elev);
            let mut idx: Vec<usize> = (0..9).collect();
            idx.sort_by(|&a, &b| w[b].partial_cmp(&w[a]).unwrap());
            let bi = Biome::ALL[idx[0]];
            let ch = match bi {
                Biome::EmeraldMeadow => 'M', Biome::AutumnWoodland => 'A', Biome::BorealTaiga => 'T',
                Biome::SnowyAlpine => 'S', Biome::GloamfenMarsh => 'G', Biome::SunlitSavanna => 'V',
                Biome::SunbakedDesert => 'D', Biome::Rainforest => 'R', Biome::HighlandRock => 'H',
            };
            let frac = w[idx[1]] / (w[idx[0]] + w[idx[1]]).max(1e-5);
            let soft = t.style_at(x, y).0;
            let ramp = t.ramp_mask_at(x, y);
            line.push(ch);
            line.push(if soft > 0.5 { 's' } else if ramp > 0.3 { 'r' } else if frac > 0.15 { '~' } else { '.' });
            line.push(' ');
        }
        println!("y={y:6.0}: {line}");
    }
    // print a few samples details
    for &(x, y) in &[(1000.0, -300.0), (1250.0, -100.0), (1500.0, 0.0), (1700.0, 120.0)] {
        let s = t.sample_at(x, y);
        let e = s.elev;
        let (tt, mm) = t.climate_point(x, y);
        let w = biome_weights(tt, mm, s.elev);
        let mut idx: Vec<usize> = (0..9).collect();
        idx.sort_by(|&a, &b| w[b].partial_cmp(&w[a]).unwrap());
        println!("({x:.0},{y:.0}) t={tt:.3} m={mm:.3} elev={e:.3} soft={:.2} ramp={:.2} top: {:?} {:.2}/{:.2}/{:.2}", s.soft, s.ramp,
            (Biome::ALL[idx[0]], Biome::ALL[idx[1]], Biome::ALL[idx[2]]), w[idx[0]], w[idx[1]], w[idx[2]]);
    }
}
