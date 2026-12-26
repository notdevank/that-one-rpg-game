//! Existing water-simulation entry point — behavior intentionally unchanged:
//! defaults to Sunlit Cove Beach, keys 1/2/3 + Tab cycle the original three scenes,
//! and keys 4/5/6 select the isolated Pond, Swamp and Open Ocean scenes. For the dedicated
//! scenes run `cargo run --release --bin pond`, `--bin swamp` or `--bin ocean`.

use bevy::prelude::AppExit;
use pixel_water_sim::{app, water::WaterSceneKind};

fn main() -> AppExit {
    app::run(WaterSceneKind::default())
}
