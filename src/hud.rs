//! Shared HUD overlay used by the main water-sim binary and the isolated `pond` test binary.

use bevy::prelude::*;

use crate::water::{
    WaterConfig, WaterScaleState, WaterSim, VIEW_HEIGHT, VIEW_WIDTH,
};
use crate::world_fx::{SkyState, WorldFxConfig};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudVisible>()
            .add_systems(Startup, setup_hud)
            .add_systems(Update, (toggle_hud, update_hud_text));
    }
}

#[derive(Resource)]
struct HudVisible(bool);

impl Default for HudVisible {
    fn default() -> Self {
        Self(true)
    }
}

#[derive(Component)]
struct HudPanel;

#[derive(Component)]
struct HudLabel;

fn setup_hud(mut commands: Commands) {
    commands.spawn((
        HudPanel,
        Node {
            position_type: PositionType::Absolute,
            bottom: px(10),
            left: px(10),
            right: px(10),
            max_width: px(780),
            padding: UiRect::axes(px(10), px(5)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(CornerRadius::circular(px(4))),
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.07, 0.12, 0.78)),
        BorderColor::all(Color::srgba(0.38, 0.86, 0.84, 0.35)),
        children![(
            HudLabel,
            Text::new("Initializing..."),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(Color::srgba(0.92, 0.99, 0.98, 0.95)),
        )],
    ));
}

fn toggle_hud(
    keys: Res<ButtonInput<KeyCode>>,
    mut visible: ResMut<HudVisible>,
    mut panel_q: Query<&mut Visibility, With<HudPanel>>,
) {
    if keys.just_pressed(KeyCode::KeyH) {
        visible.0 = !visible.0;
        if let Ok(mut vis) = panel_q.single_mut() {
            *vis = if visible.0 {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        }
    }
}

fn update_hud_text(
    visible: Res<HudVisible>,
    cfg: Res<WaterConfig>,
    sim: Res<WaterSim>,
    scale_state: Res<WaterScaleState>,
    fx: Res<WorldFxConfig>,
    sky: Res<SkyState>,
    mut text_q: Query<&mut Text, With<HudLabel>>,
) {
    if !visible.0 {
        return;
    }
    let Ok(mut text) = text_q.single_mut() else { return };
    let caustics = if cfg.caustics_enabled { "ON" } else { "OFF" };
    let bayer = if cfg.bayer_dither_enabled { "ON" } else { "OFF" };
    let ambient = if cfg.ambient_enabled { "ON" } else { "OFF" };
    let scene_name = sim.scene_kind.display_name();
    let base = format!(
        "{scene_name}  |  1/2/3/4/5/6 Scene  Tab Cycle  |  WASD Wade-Swim / Space Jump-Splash / Click Ripple  |  C({caustics}) B({bayer}) T({ambient}) R H"
    );
    let tail = format!(
        "{vw}x{vh} @ {s}x",
        s = scale_state.active_scale,
        vw = VIEW_WIDTH,
        vh = VIEW_HEIGHT,
    );

    // World-FX + dynamic sky controls work in every scene; Ocean's flat world field only
    // receives cloud shadows + haze while the land scenes add shadows, AO and reflections.
    let world_fx = if fx.enabled { "ON" } else { "OFF" };
    let cycle = if sky.auto_cycle { "ON" } else { "OFF" };
    **text = format!(
        "{base}  |  F(FX {world_fx})  P(Cycle {cycle})  [ ] Time {}  |  {tail}",
        sky.clock_label()
    );
}
