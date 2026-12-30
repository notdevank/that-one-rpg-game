use std::fs::File;
use std::io::Write;
use terrain_smooth::{Biome, SmoothTerrain, biome::biome_weights};
fn main() {
    let t = SmoothTerrain::new(7);
    let (x0, y0, w, h) = (768i32, -512i32, 1024usize, 512usize);
    let cols: [[u8;3];9] = [[80,170,80],[200,120,50],[40,120,110],[220,230,250],[70,110,80],[220,190,80],[240,200,130],[30,100,60],[150,150,150]];
    let mut img = vec![0u8; w*h*3];
    for j in 0..h { for i in 0..w {
        let x = (x0 + i as i32) as f32; let y = (y0 + j as i32) as f32;
        let s = t.sample_at(x, y);
        let (tt, mm) = t.climate_point(x, y);
        let we = biome_weights(tt, mm, s.elev);
        let mut hi=0; for k in 1..9 { if we[k] > we[hi] { hi=k; } }
        let b = Biome::ALL[hi];
        let frac = { let mut v=we; v.sort_by(|a,b| b.partial_cmp(a).unwrap()); v[1]/(v[0]+v[1]).max(1e-5) };
        let tone = if s.soft > 0.5 { 0.65 + 0.35*( (x*0.02).sin()*0.5+0.5) } else { 0.8 + 0.4*frac };
        let c = if s.coast > 0.0 { [40,100,160] } else if s.coast > -0.078 { [226,196,130] } else if s.river < 1.0 { [70,150,220] } else { cols[b.index()] };
        let o = (j*w+i)*3;
        for k in 0..3 { img[o+k] = (c[k] as f32 * tone).min(255.0) as u8; }
    }}
    let mut f = File::create("/tmp/corridor_worldmap.ppm").unwrap();
    write!(f, "P6\n{} {}\n255\n", w, h).unwrap(); f.write_all(&img).unwrap();
    println!("wrote /tmp/corridor_worldmap.ppm");
}
