//! Shared Bevy app bootstrap used by the existing `pixel_water_sim` binary and the
//! isolated `pond`, `swamp` and `ocean` binaries, so plugin wiring (including any future
//! real-skybox loader) stays identical between them.

use bevy::{prelude::*, window::WindowResolution};

use crate::{
    hud::HudPlugin,
    particles::WaterParticlesPlugin,
    player::PlayerPlugin,
    water::{
        DEFAULT_PIXEL_SCALE, StartupScene, VIEW_HEIGHT, VIEW_WIDTH, WaterPlugin, WaterSceneKind,
    },
    sky_pass::SkyPassPlugin,
    waterflock::FishPlugin,
    world_fx::WorldFxPlugin,
};

/// Builds and runs the water-sim app booting directly into `scene`.
/// `WaterSceneKind::default()` reproduces the original Beach-booting app exactly.
pub fn run(scene: WaterSceneKind) -> AppExit {
    let win_w = (VIEW_WIDTH as u32) * DEFAULT_PIXEL_SCALE;
    let win_h = (VIEW_HEIGHT as u32) * DEFAULT_PIXEL_SCALE;

    App::new()
        .insert_resource(ClearColor(Color::srgb(0.025, 0.068, 0.11)))
        .insert_resource(StartupScene(scene))
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: scene.window_title().into(),
                        resolution: WindowResolution::new(win_w, win_h),
                        resizable: true,
                        ..default()
                    }),
                    ..default()
                })
                .set(ImagePlugin::default_nearest()),
        )
        .add_plugins((
            WaterPlugin,
            FishPlugin,
            WaterParticlesPlugin,
            PlayerPlugin,
            SkyPassPlugin,
            WorldFxPlugin,
            HudPlugin,
        ))
        .run()
}
