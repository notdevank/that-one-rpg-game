//! Dedicated Open Ocean binary (`cargo run --release --bin ocean`).
//!
//! Boots straight into `WaterSceneKind::Ocean`: a water-only open-sea shot with no shore,
//! islands or props in frame. Full-frame depth bands, rolling swell arcs, live PDE ground
//! swells, sparse whitecaps, glints and sparkles on the shared wave pipeline.

use bevy::prelude::AppExit;
use pixel_water_sim::{app, water::WaterSceneKind};

fn main() -> AppExit {
    app::run(WaterSceneKind::Ocean)
}
