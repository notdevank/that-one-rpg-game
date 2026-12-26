use terrain_engine::*;
use std::collections::{HashMap, HashSet};

fn stats(seed: u64, half: i32) -> (usize, usize, f64, usize, usize) {
    let e = TerrainEngine::new(seed);
    let sp = e.find_spawn();
    let (sx, sy) = (cell_x(sp.x), cell_y(sp.y));
    let (x0, y0, side) = (sx - half, sy - half, half * 2);
    let map = e.reach_map(x0, y0, side, side);
    let reach: HashSet<(i32,i32)> = map.reachable_cells((sx, sy)).into_iter().collect();
    let mut walkable = 0usize; let mut unreach = vec![];
    for cy in y0..y0+side { for cx in x0..x0+side { if let Some(c) = map.cell(cx, cy) { if c.is_walkable() { walkable += 1; if !reach.contains(&(cx,cy)) { unreach.push((cx,cy)); } } } } }
    let uset: HashSet<(i32,i32)> = unreach.into_iter().collect();
    let mut seen: HashSet<(i32,i32)> = HashSet::new();
    let mut max_interior = 0usize; let mut clipped = 0usize;
    for &(ux,uy) in &uset {
        if seen.contains(&(ux,uy)) { continue; }
        let mut st = vec![(ux,uy)]; seen.insert((ux,uy)); let mut n = 0; let mut edge = false;
        while let Some((cx,cy)) = st.pop() {
            n += 1;
            if cx == x0 || cy == y0 || cx == x0+side-1 || cy == y0+side-1 { edge = true; }
            for (dx,dy) in [(1,0),(-1,0),(0,1),(0,-1)] { let q=(cx+dx,cy+dy); if uset.contains(&q) && seen.insert(q) { st.push(q); } }
        }
        if edge { clipped += 1; } else { max_interior = max_interior.max(n); }
    }
    (reach.len(), walkable, reach.len() as f64/walkable as f64, max_interior, clipped)
}

#[test]
fn scratch() {
    let seeds = [7u64, 42, 1337, 2025, 31, 9001, 123456, 5, 33, 1, 2, 3, 99, 10, 11, 77, 8, 9, 13, 21, 55, 64, 101, 256, 512, 1024];
    let mut min_ratio = (1.0f64, 0u64); let mut min_reach = (usize::MAX, 0u64); let mut max_int = (0usize, 0u64); let mut total = 0usize;
    let t = std::time::Instant::now();
    for &s in &seeds {
        let (r, w, ratio, mi, cl) = stats(s, 48);
        total += 1;
        println!("seed {s:>6}: reach {r}/{w} ratio {ratio:.4} max interior island {mi} clipped-at-edge comps {cl}");
        if ratio < min_ratio.0 { min_ratio = (ratio, s); }
        if r < min_reach.0 { min_reach = (r, s); }
        if mi > max_int.0 { max_int = (mi, s); }
    }
    println!("SUMMARY {} seeds, 96x96 window: min ratio {:.4} (seed {}), min reachable {} (seed {}), max interior island {} (seed {}), {:.1} ms/seed", total, min_ratio.0, min_ratio.1, min_reach.0, min_reach.1, max_int.0, max_int.1, t.elapsed().as_secs_f64()*1000.0/total as f64);
    // B samples worst reachable across 11 seeds
    let mut worst = (u32::MAX, 0u64, "");
    let t = std::time::Instant::now();
    for &s in &[7u64, 42, 1337, 2025, 31, 9001, 123456, 5, 33, 1, 99] {
        let e = TerrainEngine::new(s);
        for b in Biome::ALL {
            let smp = e.find_biome_sample(b, (0, 0), 400).unwrap_or_else(|| panic!("no sample for {} seed {s}", b.name()));
            if smp.reachable_cells < worst.0 { worst = (smp.reachable_cells, s, b.name()); }
        }
    }
    println!("B samples: worst reachable_cells {} (seed {}, {}) over 11 seeds x 9 biomes; {:.0} ms total", worst.0, worst.1, worst.2, t.elapsed().as_secs_f64()*1000.0);
    let _ = HashMap::<i32,i32>::new();
}
