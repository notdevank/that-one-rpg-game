//! Shared Bevy app bootstrap used by the existing `pixel_water_sim` binary and the
//! isolated `pond`, `swamp` and `ocean` binaries, so plugin wiring (including any future
//! real-skybox loader) stays identical between them.

use bevy::{
    camera::Hdr,
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
    prelude::*,
    window::WindowResolution,
};

use crate::{
    critters::CrittersPlugin,
    hud::HudPlugin,
    particles::WaterParticlesPlugin,
    player::PlayerPlugin,
    sky_pass::{SkyPassCamera, SkyPassPlugin},
    water::{
        DEFAULT_PIXEL_SCALE, StartupScene, VIEW_HEIGHT, VIEW_WIDTH, WaterPlugin, WaterSceneKind,
    },
    waterflock::FishPlugin,
    world_fx::{WorldFxPlugin, WorldShadowMaskQuad},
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
            CrittersPlugin,
            WaterParticlesPlugin,
            PlayerPlugin,
            SkyPassPlugin,
            WorldFxPlugin,
            HudPlugin,
        ))
        .add_systems(Update, configure_main_camera_hdr_bloom)
        .run()
}

/// Adds HDR + Khronos neutral tonemapping + additive bloom to the main 2D camera. The water
/// shader pushes foam crests, waterfall whitewater and glints above 1.0, so they bloom softly
/// while the painted terrain palette (mostly below 0.8 linear) stays crisp and hue-accurate.
/// Offscreen sky / cloud-shadow / world-shadow-mask cameras are left untouched.
fn configure_main_camera_hdr_bloom(
    mut commands: Commands,
    mut configured: Local<bool>,
    cam_q: Query<
        Entity,
        (
            With<Camera2d>,
            Without<SkyPassCamera>,
            Without<WorldShadowMaskQuad>,
        ),
    >,
) {
    if *configured {
        return;
    }
    let Ok(entity) = cam_q.single() else { return };
    commands.entity(entity).insert((
        Hdr,
        Tonemapping::KhronosPbrNeutral,
        DebandDither::Enabled,
        Bloom {
            intensity: 0.30,
            low_frequency_boost: 0.40,
            low_frequency_boost_curvature: 0.55,
            high_pass_frequency: 0.90,
            prefilter: BloomPrefilter {
                threshold: 1.02,
                threshold_softness: 0.28,
            },
            composite_mode: BloomCompositeMode::Additive,
            max_mip_dimension: 512,
            scale: Vec2::ONE,
        },
    ));
    *configured = true;
}
