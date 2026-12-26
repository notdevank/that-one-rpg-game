//! Isolated Gloamfen Swamp binary (`cargo run --release --bin swamp`).
//!
//! Boots directly into `WaterSceneKind::Swamp` so the existing `pixel_water_sim` binary
//! (default Beach boot, scenes 1/2/3 + Tab cycle) is untouched. The Swamp scene reuses
//! the shared wave PDE / pixel-art water pipeline, adding stagnant peaty water, duckweed
//! scum mats, marsh mist, fireflies and bog bubbles.

use bevy::prelude::AppExit;
use pixel_water_sim::{app, water::WaterSceneKind};

fn main() -> AppExit {
    app::run(WaterSceneKind::Swamp)
}
