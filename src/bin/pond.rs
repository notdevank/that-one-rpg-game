//! Isolated Pond sky-reflection test binary (`cargo run --release --bin pond`).
//!
//! Boots directly into `WaterSceneKind::Pond` so the existing `pixel_water_sim` binary
//! (default Beach boot, scenes 1/2/3 + Tab cycle) is untouched. The Pond scene uses the
//! same wave PDE / pixel-art water pipeline plus real cubemap sky reflections (placeholder
//! sky generated in `pixel_water_sim::sky` until the game's real skybox is bound).

use bevy::prelude::AppExit;
use pixel_water_sim::{app, water::WaterSceneKind};

fn main() -> AppExit {
    app::run(WaterSceneKind::Pond)
}
