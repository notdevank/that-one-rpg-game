//! Normalized open-world water depth + flow, lifted from the Bevy smooth-terrain adapter's
//! `src/smooth_terrain/water_world.rs` (`classify_water` / `water_at`).
//!
//! The Bevy adapter is the only place the "world water" rules live; `terrain_smooth` itself
//! only carries the raw fields (`Sample::coast`, `Sample::river`, flow vector, `.seed()`).
//! This module re-implements the **depth** and **flow** parts of `classify_water` against
//! the same public `terrain_smooth` API, line for line:
//!
//! * `SmoothTerrain::sample_at(x, y)` (bilinear node sample: coast + river + flow),
//! * the same world-anchored value-noise shoreline wobble (`seed ^ 0x5EA1_7E57`, octaves at
//!   0.035 / 0.11 px⁻¹, estuary-front noise `seed ^ 0xE57A_1CE5`),
//! * the adaptive coast cover (`STATIC_COLLAR` + `1.35 × |d coast / d y|` within
//!   `coast ∈ (-0.06, 0.06)`),
//! * the coast branch (`base_depth = coast·4.2 + 0.012`, estuary shoaling `× (1 − 0.22 e)`)
//!   and the river branch (`river_depth` from `river < river_edge`, the `t·0.06` rim term
//!   and the river-mouth estuary blend toward the shallow sea depth),
//! * the flow vector + speed: river branch `speed = clamp(0.30 + 0.70·river_depth, 0.25, 1)`
//!   along the normalized `Sample` flow vector; coast branch only inside a river-mouth
//!   estuary plume (`estuary > 0.02`, `speed = clamp(0.32 + 0.68·(1 − river/0.94), 0.25, 1)`),
//!   still water elsewhere.
//!
//! Only the water *presence*, normalized *depth* and *flow* are reproduced here. The
//! per-pixel water style (0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp), shoreline
//! fade alpha, estuary scalar and bed art are not part of `WorldCore` — see
//! `09-world-core-api.md` caveats.

use terrain_smooth::{SmoothTerrain, hash01};

/// One water sample at a world point: normalized depth and current.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterSample {
    /// Normalized depth: `0.01..=1.0` (0 waterline → 1 deepest).
    pub depth: f32,
    /// Unit-ish flow direction `(fx, fy)` in world axes (0, 0 when still water).
    pub fx: f32,
    /// See [`WaterSample::fx`].
    pub fy: f32,
    /// Normalized flow strength `0.0..=1.0` (0 on still water).
    pub speed: f32,
}

/// Smooth 2D value noise in `0..1` (same function as `water_world.rs::value_noise2`).
#[inline]
fn value_noise2(seed: u64, x: f32, y: f32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash01(seed, ix, iy);
    let b = hash01(seed, ix + 1, iy);
    let c = hash01(seed, ix, iy + 1);
    let d = hash01(seed, ix + 1, iy + 1);
    let l1 = a + (b - a) * ux;
    let l2 = c + (d - c) * ux;
    l1 + (l2 - l1) * uy
}

#[inline]
fn smoothstep_f(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Normalized water depth at world `(x, y)`: `0.0` on dry land, `0.01..=1.0` in water
/// (0.0 = waterline, 1.0 = deepest).
///
/// This is the depth the Bevy world uses for wading/swimming (`Explorer.water_depth`,
/// wade posture threshold `MAX_WADE_DEPTH = 0.36`) and for the rendered water bands.
pub fn water_depth_at(terrain: &SmoothTerrain, x: f32, y: f32) -> f32 {
    classify_water(terrain, x, y).map_or(0.0, |w| w.depth)
}

/// Water presence/depth/flow at world `(x, y)`, or `None` on dry land. Mirrors the Bevy
/// adapter's `water_at` depth + flow fields.
pub fn classify_water(terrain: &SmoothTerrain, x: f32, y: f32) -> Option<WaterSample> {
    let s = terrain.sample_at(x, y);
    let seed = terrain.seed() ^ 0x5EA1_7E57;
    let n1 = value_noise2(seed, x * 0.035, y * 0.035) - 0.5;
    let n2 = value_noise2(seed ^ 0x77, x * 0.11, y * 0.11) - 0.5;
    let est_n = value_noise2(seed ^ 0xE57A_1CE5, x * 0.085, y * 0.075) - 0.5;

    // Coast branch: adaptive cover of the terrain's static shoreline foam collar.
    const STATIC_COLLAR: f32 = 0.0086;
    let coast_cover = if s.coast > -0.06 && s.coast < 0.06 {
        let gy = (terrain.coast_signed_at(x, y + 1.0) - terrain.coast_signed_at(x, y - 1.0)).abs()
            * 0.5;
        STATIC_COLLAR + gy * 1.35
    } else {
        STATIC_COLLAR
    };
    // Wobble only expands the rim (never uncovers the static collar or shoreline lip).
    let wobble = (n1 * 0.004 + n2 * 0.0015 + 0.00275).max(0.0);
    let coast_n = s.coast + coast_cover + wobble;
    if coast_n > 0.0 {
        // River-mouth estuary/plume.
        let sr = s.river + est_n * 0.35;
        let estuary = (1.0 - smoothstep_f(0.90, 1.55, sr)).clamp(0.0, 1.0);
        let base_depth = (s.coast.max(0.0) * 4.2 + 0.012).clamp(0.01, 1.0);
        // Mouth-bar / deltaic shoal around a river mouth.
        let depth = (base_depth * (1.0 - 0.22 * estuary)).clamp(0.01, 1.0);
        let (fx, fy, speed) = if estuary > 0.02 {
            // Carry the downstream river flow direction + speed into the sea plume.
            let len = (s.flow_x * s.flow_x + s.flow_y * s.flow_y).sqrt();
            let (fx, fy) = if len > 0.01 {
                (s.flow_x / len, s.flow_y / len)
            } else {
                (0.0, 1.0)
            };
            let rd = (1.0 - s.river / 0.94).clamp(0.15, 1.0);
            (fx, fy, (0.32 + 0.68 * rd).clamp(0.25, 1.0))
        } else {
            (0.0, 0.0, 0.0)
        };
        return Some(WaterSample {
            depth,
            fx,
            fy,
            speed,
        });
    }

    // River branch: always reach past the terrain river-water edge (river < 0.94) plus a
    // wavy bank rim that only expands.
    let river_wobble = (n1 * 0.10 + n2 * 0.03 + 0.065).max(0.0);
    let river_edge = 0.98 + river_wobble;
    if s.river < river_edge {
        let t = ((river_edge - s.river) / (river_edge - 0.94)).clamp(0.0, 1.0);
        let river_depth = ((1.0 - s.river / 0.94).clamp(0.0, 1.0) + t * 0.06).clamp(0.01, 1.0);
        let len = (s.flow_x * s.flow_x + s.flow_y * s.flow_y).sqrt();
        let (fx, fy) = if len > 0.01 {
            (s.flow_x / len, s.flow_y / len)
        } else {
            (1.0, 0.0)
        };
        // River-side estuary fade toward the shallow coastal mouth.
        let coast_up = smoothstep_f(-0.16, 0.0, s.coast);
        let sr = s.river + est_n * 0.35;
        let estuary = (coast_up * (1.0 - smoothstep_f(0.90, 1.55, sr)).clamp(0.0, 1.0))
            .clamp(0.0, 1.0);
        let sea_depth =
            ((s.coast.max(0.0) * 4.2 + 0.012) * (1.0 - 0.22 * estuary)).clamp(0.01, 1.0);
        let depth = if estuary > 0.001 {
            (river_depth + (sea_depth.min(0.22) - river_depth) * estuary).clamp(0.01, 1.0)
        } else {
            river_depth
        };
        let speed = (0.30 + 0.70 * river_depth).clamp(0.25, 1.0);
        return Some(WaterSample {
            depth,
            fx,
            fy,
            speed,
        });
    }
    None
}
