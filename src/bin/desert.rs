//! Dedicated Sunbaked Desert boot (`cargo run --release --bin desert`).
//!
//! Same procedural terrain showcase and live sand physics as `--bin terrain`, but the
//! explorer starts on the seed's Sunbaked Desert sample chunk so dunes, drifting wind
//! grains, boot prints and landing craters are immediately in view. Keys are unchanged:
//! WASD/Arrows move, Shift sprint, Space hop, B next biome, N next seed, H HUD.

use bevy::prelude::*;
use bevy::window::WindowResolution;
use pixel_water_sim::terrain::{StartBiome, TerrainPlugin, VIEW_H, VIEW_W, WINDOW_SCALE};
use terrain_engine::Biome;

fn main() -> AppExit {
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.10, 0.065, 0.04)))
        .insert_resource(StartBiome(Biome::SunbakedDesert))
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Sunbaked Desert — procedural dunes · footprint sand physics · wind grains · WASD move · Space hop · B biome · N seed · H HUD".into(),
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
