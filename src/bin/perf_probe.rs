//! Dev-only frame-time probe (`cargo run --release --bin perf_probe`).
//!
//! Boots the exact same app as `--bin terrain` and measures wall-clock frame intervals
//! (the same cadence the HUD FPS is derived from), then prints a stats summary and exits.
//! No effect on the normal game binaries.
//!
//! Env:
//!   PROBE_FRAMES=300        frames sampled after warmup
//!   PROBE_WARMUP=120        frames skipped after the window setup frame
//!   PROBE_FULLSCREEN=1      1 = borderless fullscreen (like the play window), 0 = 960x540
//!   PROBE_VSYNC=1           0 -> AutoNoVsync present mode, 1 = default (AutoVsync)
//!   PROBE_OUT=/tmp/perf_probe.txt   summary output path (also printed to stdout)
//!   PROBE_SERIES=<path>     optional: one frame-ms value per line
//!   PROBE_TAG=name          optional: label echoed in the summary
//!   PROBE_EMPTY=1           boot only Bevy (one bare 2D camera) to measure the engine floor
//!   PROBE_HIDE=sprite|mesh|all  hide those renderables every frame to isolate their cost
//!   PROBE_ALLOW_INPUT=1     do not clear keyboard/mouse state (default clears it so stray
//!                           focus-stealing keystrokes cannot walk the explorer mid-run)
//!   toggles: PROBE_FX=0|1, PROBE_SWAY=0..2, PROBE_SHADOW=0..2, PROBE_BLOOM=0..2,
//!            PROBE_CLOUD=0..2, PROBE_FIREFLIES=0|1, PROBE_POINT_LIGHTS=0|1,
//!            PROBE_RIM=0|1, PROBE_RAYS=0|1, PROBE_GRADE=0|1, PROBE_RELIEF=0|1
//!
//! Also adds `bevy::render::diagnostic::RenderDiagnosticsPlugin` when the game is loaded,
//! so the summary carries `DIAG render/<pass>/elapsed_gpu` lines (Vulkan timestamps in ms)
//! for the built-in render passes.

use std::io::Write;
use std::time::Instant;

use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode, WindowResolution};

use pixel_water_sim::smooth_terrain::relief::ReliefConfig;
use pixel_water_sim::smooth_terrain::runtime::{SmoothTerrainPlugin, VIEW_H, VIEW_W, WINDOW_SCALE};
use pixel_water_sim::smooth_terrain::shader_fx::{PropFx, PropShadowEmitter, TerrainFxConfig};

fn env_parse<T: std::str::FromStr>(key: &str) -> Option<T> {
    std::env::var(key).ok().and_then(|v| v.parse().ok())
}

#[derive(Resource)]
struct ProbeCfg {
    frames: usize,
    warmup: u32,
    fullscreen: bool,
    out: String,
    series: Option<String>,
    tag: String,
}

#[derive(Default)]
struct ProbeRun {
    last: Option<Instant>,
    frame: u32,
    samples: Vec<f32>,
    cpu_start_ticks: Option<u64>,
    window_second: f32,
    window_frames: u32,
}

/// Whole-process CPU time (all threads) in clock ticks (100 Hz on Linux).
fn proc_cpu_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let rest = stat.rsplit_once(") ")?.1;
    let mut it = rest.split_whitespace();
    // rest starts at field 3 (state); utime is field 14, stime is field 15.
    let utime: u64 = it.nth(11)?.parse().ok()?;
    let stime: u64 = it.next()?.parse().ok()?;
    Some(utime + stime)
}

fn main() -> AppExit {
    let cfg = ProbeCfg {
        frames: env_parse("PROBE_FRAMES").unwrap_or(300),
        warmup: env_parse("PROBE_WARMUP").unwrap_or(120),
        fullscreen: env_parse::<u8>("PROBE_FULLSCREEN").unwrap_or(1) != 0,
        out: std::env::var("PROBE_OUT").unwrap_or_else(|_| "/tmp/perf_probe.txt".into()),
        series: std::env::var("PROBE_SERIES").ok(),
        tag: std::env::var("PROBE_TAG").unwrap_or_else(|_| "default".into()),
    };
    let vsync = env_parse::<u8>("PROBE_VSYNC").unwrap_or(1);
    let empty = std::env::var_os("PROBE_EMPTY").is_some();
    let mut window = Window {
        title: "perf probe".into(),
        resolution: WindowResolution::new(VIEW_W * WINDOW_SCALE, VIEW_H * WINDOW_SCALE),
        resizable: true,
        ..default()
    };
    if vsync == 0 {
        window.present_mode = PresentMode::AutoNoVsync;
    }

    let mut app = App::new();
    app.insert_resource(ClearColor(Color::srgb(0.07, 0.10, 0.10)))
        .insert_resource(cfg)
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(window),
                    ..default()
                })
                .set(ImagePlugin::default_nearest()),
        );
    if empty {
        // Bevy-only floor: a bare 2D camera clearing the window, no game plugins.
        app.add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Camera2d);
        });
    } else {
        app.add_plugins(SmoothTerrainPlugin);
        // Vulkan timestamp/pipeline diagnostics for every built-in render pass
        // (main pass, bloom, tonemapping, ...); dumped at the end of the measured window.
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    }

    // FX toggles: applied after the plugins inserted their config resources, before Startup.
    if app.world().contains_resource::<TerrainFxConfig>() {
        let mut fx = app.world_mut().resource_mut::<TerrainFxConfig>();
        if let Some(v) = env_parse::<u8>("PROBE_FX") {
            fx.all_fx = v != 0;
        }
        if let Some(v) = env_parse::<u8>("PROBE_SWAY") {
            fx.sway_mode = v;
        }
        if let Some(v) = env_parse::<u8>("PROBE_SHADOW") {
            fx.shadow_mode = v;
        }
        if let Some(v) = env_parse::<u8>("PROBE_BLOOM") {
            fx.bloom_mode = v;
        }
        if let Some(v) = env_parse::<u8>("PROBE_CLOUD") {
            fx.cloud_mode = v;
        }
        if let Some(v) = env_parse::<u8>("PROBE_FIREFLIES") {
            fx.fireflies = v != 0;
        }
        if let Some(v) = env_parse::<u8>("PROBE_POINT_LIGHTS") {
            fx.point_lights = v != 0;
        }
        if let Some(v) = env_parse::<u8>("PROBE_RIM") {
            fx.rim_light = v != 0;
        }
        if let Some(v) = env_parse::<u8>("PROBE_RAYS") {
            fx.god_rays = v != 0;
        }
        if let Some(v) = env_parse::<u8>("PROBE_GRADE") {
            fx.grade = v != 0;
        }
    }
    if let Some(v) = env_parse::<u8>("PROBE_RELIEF")
        && app.world().contains_resource::<ReliefConfig>()
    {
        app.world_mut().resource_mut::<ReliefConfig>().enabled = v != 0;
    }

    // The probe window is fullscreen and steals focus; keystrokes meant for other apps
    // must never walk the explorer during a measurement. Clear the input state right
    // after Bevy's input systems (opt out with PROBE_ALLOW_INPUT=1).
    if std::env::var_os("PROBE_ALLOW_INPUT").is_none() {
        app.add_systems(
            PreUpdate,
            probe_clear_input.after(bevy::input::InputSystems),
        );
    }
    app.add_systems(Update, probe_setup_window)
        .add_systems(Last, probe_tick);

    app.run()
}

fn probe_clear_input(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
) {
    keys.reset_all();
    buttons.reset_all();
}

fn probe_setup_window(
    mut done: Local<bool>,
    cfg: Res<ProbeCfg>,
    mut win_q: Query<&mut Window, With<PrimaryWindow>>,
) {
    if *done {
        return;
    }
    *done = true;
    if let Ok(mut win) = win_q.single_mut() {
        if cfg.fullscreen {
            win.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
        } else {
            win.mode = WindowMode::Windowed;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn probe_tick(
    cfg: Res<ProbeCfg>,
    mut run: Local<ProbeRun>,
    entities_q: Query<Entity>,
    props_q: Query<(), With<PropFx>>,
    shadows_q: Query<(), With<PropShadowEmitter>>,
    sprites_q: Query<(), With<Sprite>>,
    meshes_q: Query<(), With<Mesh2d>>,
    nodes_q: Query<(), With<Node>>,
    cams_q: Query<(&Transform, &Camera)>,
    diagnostics: Option<Res<DiagnosticsStore>>,
    mut diag_acc: Local<std::collections::BTreeMap<String, (f64, u64)>>,
    mut hide_q_sprites: Query<&mut Visibility, (With<Sprite>, Without<Mesh2d>)>,
    mut hide_q_meshes: Query<&mut Visibility, (With<Mesh2d>, Without<Sprite>)>,
) {
    let hide = std::env::var("PROBE_HIDE").unwrap_or_default();
    if hide == "sprite" || hide == "all" {
        for mut v in &mut hide_q_sprites {
            if *v != Visibility::Hidden {
                *v = Visibility::Hidden;
            }
        }
    }
    if hide == "mesh" || hide == "all" {
        for mut v in &mut hide_q_meshes {
            if *v != Visibility::Hidden {
                *v = Visibility::Hidden;
            }
        }
    }

    let now = Instant::now();
    let dt_ms = match run.last {
        Some(prev) => now.duration_since(prev).as_secs_f32() * 1000.0,
        None => 0.0,
    };
    run.last = Some(now);
    run.frame += 1;
    if run.frame <= cfg.warmup + 2 {
        return;
    }
    if dt_ms > 0.0 {
        if run.cpu_start_ticks.is_none() {
            run.cpu_start_ticks = proc_cpu_ticks();
        }
        run.samples.push(dt_ms);
        if let Some(store) = &diagnostics {
            for d in store.iter() {
                if let Some(v) = d.value() {
                    let e = diag_acc
                        .entry(d.path().as_str().to_string())
                        .or_insert((0.0, 0));
                    e.0 += v;
                    e.1 += 1;
                }
            }
        }
    }

    // Per-second live sample so external GPU/CPU samples can be aligned by timestamp.
    run.window_frames += 1;
    run.window_second += dt_ms / 1000.0;
    if run.window_second >= 1.0 {
        let fps = run.window_frames as f32 / run.window_second;
        let cam = cams_q
            .iter()
            .find(|(_, c)| c.order == 0)
            .map(|(t, _)| format!("{:.1},{:.1}", t.translation.x, t.translation.y))
            .unwrap_or_default();
        println!(
            "PROBE_LIVE tag={} sec_frame={:.0} fps={:.1} cam={} entities={} props={} sprites={} meshes={} nodes={}",
            cfg.tag,
            run.frame,
            fps,
            cam,
            entities_q.iter().count(),
            props_q.iter().count(),
            sprites_q.iter().count(),
            meshes_q.iter().count(),
            nodes_q.iter().count()
        );
        run.window_second = 0.0;
        run.window_frames = 0;
    }

    if run.samples.len() >= cfg.frames {
        let mut sorted = run.samples.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = sorted.len();
        let pct = |p: f32| -> f32 {
            let idx = ((n as f32 - 1.0) * p).round() as usize;
            sorted[idx.min(n - 1)]
        };
        let mean = sorted.iter().sum::<f32>() / n as f32;
        let cpu_ms = match (run.cpu_start_ticks, proc_cpu_ticks()) {
            (Some(a), Some(b)) => (b.saturating_sub(a)) as f32 * 10.0 / n as f32,
            _ => f32::NAN,
        };
        let summary = format!(
            "PERF tag={} frames={} mean_ms={:.2} p50_ms={:.2} p90_ms={:.2} p95_ms={:.2} p99_ms={:.2} max_ms={:.2} fps_mean={:.1} fps_1pct={:.1} cpu_ms_per_frame={:.2} entities={} props={} shadow_emitters={}",
            cfg.tag,
            n,
            mean,
            pct(0.50),
            pct(0.90),
            pct(0.95),
            pct(0.99),
            sorted[n - 1],
            1000.0 / mean,
            1000.0 / pct(0.99).max(0.001),
            cpu_ms,
            entities_q.iter().count(),
            props_q.iter().count(),
            shadows_q.iter().count(),
        );
        println!("{summary}");
        if let Some(path) = &cfg.series {
            if let Ok(mut f) = std::fs::File::create(path) {
                for v in &run.samples {
                    let _ = writeln!(f, "{v:.3}");
                }
            }
        }
        if let Ok(mut f) = std::fs::File::create(&cfg.out) {
            let _ = writeln!(f, "{summary}");
        }
        for (path, (sum, count)) in diag_acc.iter() {
            println!("DIAG {path} avg={:.4} n={count}", sum / *count as f64);
        }
        let _ = std::io::stdout().flush();
        std::process::exit(0);
    }
}
