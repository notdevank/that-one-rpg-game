//! Standalone Shader Lab experiment binary (`cargo run --release --bin shader_lab`).
//!
//! Runs directly on the game's OWN created assets, `WaterPlugin` (Pond by default, switchable
//! with `1-6` / `Tab`), `SkyPassPlugin`, `WorldFxPlugin`, `FishPlugin`, `CrittersPlugin`,
//! `WaterParticlesPlugin`, and `PlayerPlugin` — layered with our live-toggleable Shader Lab
//! WESL effects (tree sway, dynamic sprite shadows, contact-hardening soft shadows, HDR bloom,
//! soft cloud shadows, god rays, Glowcap bioluminescence, rim light, grade & fireflies).

use bevy::{prelude::*, window::WindowResolution};
use pixel_water_sim::{
    critters::CrittersPlugin,
    particles::WaterParticlesPlugin,
    player::PlayerPlugin,
    shader_lab::ShaderLabPlugin,
    sky_pass::SkyPassPlugin,
    water::{DEFAULT_PIXEL_SCALE, StartupScene, VIEW_HEIGHT, VIEW_WIDTH, WaterPlugin, WaterSceneKind},
    waterflock::FishPlugin,
    world_fx::WorldFxPlugin,
};

fn main() -> AppExit {
    let win_w = (VIEW_WIDTH as u32) * DEFAULT_PIXEL_SCALE;
    let win_h = (VIEW_HEIGHT as u32) * DEFAULT_PIXEL_SCALE;

    App::new()
        .insert_resource(ClearColor(Color::srgb(0.025, 0.068, 0.11)))
        .insert_resource(StartupScene(WaterSceneKind::Pond))
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "RPG Shader Lab — Q Sway · E Shadows · G Bloom · J Clouds · L Rays · K Glow · N Mood · H HUD".into(),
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
            CrittersPlugin,
            WaterParticlesPlugin,
            PlayerPlugin,
            SkyPassPlugin,
            WorldFxPlugin,
            ShaderLabPlugin,
        ))
        .run()
}
