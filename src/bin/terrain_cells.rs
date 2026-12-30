//! Legacy cell terrain showcase (`cargo run --release --bin terrain_cells`).
//!
//! The original cell-based terrain: seeded 9-biome world streamed in 256×256 chunks
//! around a following camera at a strict 480×270 virtual grid (2× = 960×540), with
//! terraced cell cliffs, stair/ramp columns and drop-down ledges. Kept for the
//! parallel sand / authored-object work; `--bin terrain` is now the smooth heightfield
//! showcase.
//!
//! Controls: WASD/Arrows move, Shift sprint, Space hop (visual), N next seed, B next
//! biome, H hide HUD. The existing water scenes and binaries are untouched.

use bevy::prelude::*;
use bevy::window::WindowResolution;
use pixel_water_sim::terrain::{TerrainPlugin, VIEW_H, VIEW_W, WINDOW_SCALE};

fn main() -> AppExit {
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.045, 0.065, 0.085)))
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Legacy Cell Terrain Showcase — WASD move · Shift sprint · Space hop · N seed · B biome · H HUD".into(),
                        resolution: WindowResolution::new(VIEW_W * WINDOW_SCALE, VIEW_H * WINDOW_SCALE),
                        resizable: true,
                        ..default()
                    }),
                    ..default()
                })
                .set(ImagePlugin::default_nearest()),
        )
        .add_plugins(TerrainPlugin)
        .run()
}
