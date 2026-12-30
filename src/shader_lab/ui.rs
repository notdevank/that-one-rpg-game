//! Minimal, crisp in-game HUD for the Shader Lab experiment scene.
//! Non-conflicting hotkeys so all native water/sky/world-fx keys keep working alongside.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;

use super::{LabConfig, MoodPreset};
use crate::sky_pass::SkyState;
use crate::water::WaterSim;
use crate::world_fx::WorldFxConfig;

#[derive(Component)]
pub struct LabHudRoot;

#[derive(Component)]
pub struct LabHudText;

pub fn spawn_lab_hud(mut commands: Commands) {
    commands
        .spawn((
            LabHudRoot,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                left: Val::Px(12.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(9.0)),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.08, 0.06, 0.05, 0.80)),
            BorderColor::all(Color::srgba(0.68, 0.54, 0.34, 0.65)),
        ))
        .with_children(|parent| {
            parent.spawn((
                LabHudText,
                Text::new("SHADER LAB"),
                TextFont {
                    font_size: 12.5.into(),
                    ..default()
                },
                TextColor(Color::srgb(0.96, 0.90, 0.78)),
            ));
        });
}

fn on_off(v: bool) -> &'static str {
    if v { "ON" } else { "OFF" }
}

pub fn update_lab_hud(
    cfg: Res<LabConfig>,
    sky: Res<SkyState>,
    fx: Res<WorldFxConfig>,
    sim: Option<Res<WaterSim>>,
    diagnostics: Res<DiagnosticsStore>,
    mut root_q: Query<&mut Visibility, With<LabHudRoot>>,
    mut text_q: Query<&mut Text, With<LabHudText>>,
) {
    for mut vis in &mut root_q {
        *vis = if cfg.show_hud {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if !cfg.show_hud {
        return;
    }

    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let scene_name = sim
        .as_deref()
        .map(|s| s.scene_kind.display_name())
        .unwrap_or("Loading");

    let sway_lbl = match cfg.sway_mode {
        0 => "OFF",
        1 => "PIXEL",
        _ => "SMOOTH",
    };
    let shadow_lbl = match cfg.shadow_mode {
        0 => "OFF",
        1 => "CRISP",
        _ => "SOFT GAUSS",
    };
    let bloom_lbl = match cfg.bloom_mode {
        0 => "OFF",
        1 => "COZY",
        _ => "LUSH",
    };
    let cloud_lbl = match cfg.cloud_mode {
        0 => "OFF",
        1 => "SUBTLE",
        _ => "SOFT",
    };
    let mood_lbl = match cfg.mood {
        MoodPreset::Morning => "Golden Morning",
        MoodPreset::Noon => "Bright Noon",
        MoodPreset::Sunset => "Sunset Ember",
        MoodPreset::Twilight => "Twilight Magic",
        MoodPreset::Night => "Moonlit Night",
    };

    let body = format!(
        "SHADER LAB · {} · {} ({}) · {:.0} FPS\n\
         [Q] Tree Sway: {}   ([Y]/[M] wind {:.1}x)\n\
         [E] Sprite Shadows: {}   ([,]/[.] soft {:.1})\n\
         [G] HDR Bloom: {}   [J] Soft Clouds: {}\n\
         [L] God Rays: {}   [K] Glow Lights: {}\n\
         [U] Rim Light: {}   [I] Grade/Vig: {}   [O] Fireflies: {}\n\
         [F] Native WorldFX: {}   [C] Caustics   [1-6/Tab] Water\n\
         [N] Mood   [ [/] ] Sun Arc   [\\] Noon   [P] Cycle {}\n\
         [Z] All Lab FX: {}   [H] HUD   WASD/Shift/Space/Click",
        scene_name,
        mood_lbl,
        sky.clock_label(),
        fps,
        sway_lbl,
        cfg.wind_strength,
        shadow_lbl,
        cfg.shadow_softness,
        bloom_lbl,
        cloud_lbl,
        on_off(cfg.god_rays),
        on_off(cfg.point_lights),
        on_off(cfg.rim_light),
        on_off(cfg.grade),
        on_off(cfg.fireflies),
        on_off(fx.enabled),
        on_off(sky.auto_cycle),
        on_off(cfg.all_fx),
    );

    for mut txt in &mut text_q {
        txt.0 = body.clone();
    }
}
