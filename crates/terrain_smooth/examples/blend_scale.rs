//! Diagnostic: compare biome hard-flip spacing and blend-band width between the old
//! narrow bands (0.014 / 0.014) and the new wide bands (0.040 / 0.110).
use terrain_smooth::{Biome, SmoothTerrain};

fn band(x: f32, center: f32, half: f32) -> f32 {
    let t = (x - center) / (2.0 * half) + 0.5;
    if t <= 0.0 { 0.0 } else if t >= 1.0 { 1.0 } else { t * t * (3.0 - 2.0 * t) }
}
fn weights(t: f32, m: f32, e: f32, cb: f32, eb: f32) -> [f32; 9] {
    let mut w = [0.0f32; 9];
    let we = band(e, 0.64, eb);
    let low = 1.0 - we;
    if we > 0.0 {
        let cold = 1.0 - band(t, 0.50, cb);
        w[Biome::SnowyAlpine.index()] += we * cold;
        w[Biome::HighlandRock.index()] += we * (1.0 - cold);
    }
    let t_cold = 1.0 - band(t, 0.40, cb);
    let t_hot = band(t, 0.60, cb);
    let t_mild = (1.0 - t_cold - t_hot).max(0.0);
    let m_dry = 1.0 - band(m, 0.40, cb);
    let m_wet = band(m, 0.60, cb);
    let m_mild = (1.0 - m_dry - m_wet).max(0.0);
    w[Biome::HighlandRock.index()] += low * t_cold * m_dry;
    w[Biome::BorealTaiga.index()] += low * t_cold * m_mild;
    w[Biome::SnowyAlpine.index()] += low * t_cold * m_wet;
    w[Biome::AutumnWoodland.index()] += low * t_mild * m_dry;
    w[Biome::EmeraldMeadow.index()] += low * t_mild * m_mild;
    w[Biome::GloamfenMarsh.index()] += low * t_mild * m_wet;
    w[Biome::SunbakedDesert.index()] += low * t_hot * m_dry;
    w[Biome::SunlitSavanna.index()] += low * t_hot * m_mild;
    w[Biome::Rainforest.index()] += low * t_hot * m_wet;
    let s: f32 = w.iter().sum();
    if s > 0.0 { for v in &mut w { *v /= s; } }
    w
}
fn arg_and_frac(w: &[f32; 9]) -> (usize, f32) {
    let mut hi = 0usize; let mut lo = 1usize;
    if w[lo] > w[hi] { std::mem::swap(&mut hi, &mut lo); }
    for k in 2..9 { if w[k] > w[hi] { lo = hi; hi = k; } else if w[k] > w[lo] { lo = k; } }
    let frac = w[lo] / (w[hi] + w[lo]).max(1e-5);
    (hi, frac)
}
fn measure(seed: u64, cb: f32, eb: f32, actual: bool) -> (f32, f32, f32, usize, usize) {
    let t = SmoothTerrain::new(seed);
    let step = 8.0f32;
    let xs: Vec<f32> = (-3000..=3000).step_by(8).map(|v| v as f32).collect();
    let mut widths = Vec::new();
    let mut flips = 0usize;
    let mut mountain_flips = 0usize;
    for yi in (-1600..=1600).step_by(160) {
        let y = yi as f32;
        let mut labels = Vec::with_capacity(xs.len());
        let mut fracs = Vec::with_capacity(xs.len());
        let mut land = Vec::with_capacity(xs.len());
        for &x in &xs {
            let land_here = t.coast_signed_at(x, y) < -0.16;
            land.push(land_here);
            if land_here {
                let s = t.sample_at(x, y);
                let (tt, mm) = t.climate_point(x, y);
                let w = if actual { terrain_smooth::biome_weights(tt, mm, s.elev) } else { weights(tt, mm, s.elev, cb, eb) };
                let (b, f) = arg_and_frac(&w);
                labels.push(b); fracs.push(f);
            } else { labels.push(usize::MAX); fracs.push(0.0); }
        }
        let n = xs.len();
        let mut i = 1;
        while i < n {
            if !land[i] || !land[i-1] { i += 1; continue; }
            if labels[i] != labels[i-1] {
                flips += 1;
                let is_mtn = |k: usize| matches!(Biome::ALL[k], Biome::SnowyAlpine | Biome::HighlandRock);
                if is_mtn(labels[i]) || is_mtn(labels[i-1]) { mountain_flips += 1; }
                // contiguous blended band around flip: runner-up share >= 0.04
                let mut l = i - 1;
                while l > 0 && land[l-1] && fracs[l-1] >= 0.04 { l -= 1; }
                let mut r = i;
                while r + 1 < n && land[r+1] && fracs[r+1] >= 0.04 { r += 1; }
                widths.push((r - l) as f32 * step);
            }
            i += 1;
        }
    }
    widths.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = widths.get(widths.len()/2).copied().unwrap_or(0.0);
    let mean = if widths.is_empty() {0.0} else { widths.iter().sum::<f32>() / widths.len() as f32 };
    let p90 = widths.get(widths.len()*9/10).copied().unwrap_or(0.0);
    (med, mean, p90, flips, mountain_flips)
}
fn main() {
    let seeds = [7u64, 42, 1337, 2025];
    for seed in seeds {
        let old = measure(seed, 0.014, 0.014, false);
        let new = measure(seed, 0.0, 0.0, true);
        println!("seed {seed}: OLD band med {:.0}px mean {:.0}px p90 {:.0}px, flips {} (mountain {}) | NEW band med {:.0}px mean {:.0}px p90 {:.0}px, flips {} (mountain {})",
            old.0, old.1, old.2, old.3, old.4, new.0, new.1, new.2, new.3, new.4);
    }
    let _ = (BlendProbe::dummy, 0);
}
struct BlendProbe;
impl BlendProbe { const dummy: f32 = 0.0; }
