//! Smooth heightfield terrain showcase (`cargo run --release --bin terrain`) — an
//! infinite, Minecraft-like seeded world of endless macro regions.
//!
//! Continuous height field + height-projected pixel painting: rolling hills, organic
//! cliffs with biome skins, smooth walkable ramp paths cutting the cliffs, nine
//! climate-driven biomes with organic borders, procedural props and the explorer,
//! y-sorted by projected base row. No gameplay or visual cell grid anywhere.
//!
//! Controls: WASD/Arrows move, Shift sprint / fast swim, Space hop (open ground and shallow
//! water only — depth slows, damps hops, then floats the explorer into a swim), wheel zoom,
//! middle mouse button reset zoom, N next curated seed, C type any seed, R random world,
//! B next biome, H hide HUD. The legacy cell terrain (`--bin terrain_cells`) and the
//! water scenes are kept separately.

use bevy::prelude::*;
use bevy::window::WindowResolution;
use pixel_water_sim::smooth_terrain::runtime::{SmoothTerrainPlugin, VIEW_H, VIEW_W, WINDOW_SCALE};

fn main() -> AppExit {
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.07, 0.10, 0.10)))
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Infinite Terrain — WASD move · Shift sprint / fast swim · Space hop · N seed · C type seed · R random world · B biome · V grass ground · X weather · H HUD".into(),
                        resolution: WindowResolution::new(VIEW_W * WINDOW_SCALE, VIEW_H * WINDOW_SCALE),
                        resizable: true,
                        ..default()
                    }),
                    ..default()
                })
                .set(ImagePlugin::default_nearest()),
        )
        .add_plugins(SmoothTerrainPlugin)
        .run()
}
