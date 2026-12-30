//! Minimal reference library for the golden dumper.
//!
//! The Bevy game crate (`pixel_water_sim` at the repo root) currently has a broken library
//! target: `src/smooth_terrain/water_world.rs` (an untracked module) fails to compile with
//! E0599 (`in_set` on `update_world_water`). Rather than touch the Bevy repo, this crate
//! `#[path]`-includes **only the original source files needed by the water simulation and
//! the player art**, unmodified, and builds them as the `ref_dump` library:
//!
//! * `src/water.rs`        — WaterSim, scene builders, packing, physics
//! * `src/sky_pass.rs`     — referenced by water.rs
//! * `src/world_fx.rs`     — referenced by water.rs
//! * `src/sky.rs`          — sky state helpers (kept for completeness; not referenced by the above)
//! * `src/player_art.rs`   — procedural player frames
//! * `src/terrain/art.rs`  — SpriteImage + embedded prop art; its three atlas helpers
//!   (`rock_atlas`, `grass_atlas`, `flora_atlas`) are stubbed out here because they are only
//!   called by `prop_sprite`, which the dumper never calls. `player_art` only needs
//!   `SpriteImage`/`Facing`.
//!
//! All files stay at their original location; `include_bytes!`/`include_str!` inside them
//! resolve relative to the original source file, so embedded assets are still found.

#[path = "../../../../src/water.rs"]
pub mod water;

#[path = "../../../../src/sky_pass.rs"]
pub mod sky_pass;

#[path = "../../../../src/world_fx.rs"]
pub mod world_fx;

#[path = "../../../../src/sky.rs"]
pub mod sky;

#[path = "../../../../src/player_art.rs"]
pub mod player_art;

pub mod terrain;
