//! Pixel-art game library shared by:
//! - the existing `pixel_water_sim` binary (default Beach boot, scenes 1/2/3 + Tab cycle), and
//! - the isolated `pond` binary (boots straight into the Pond sky-reflection test scene), and
//! - the isolated `swamp` binary (boots straight into the Gloamfen Swamp scene), and
//! - the isolated `ocean` binary (boots straight into the Open Ocean water-only shot), and
//! - the smooth heightfield terrain showcase (`src/smooth_terrain`, `crates/terrain_smooth`,
//!   `--bin terrain`, `--bin terrain_preview`), and
//! - the legacy cell terrain + desert sand / authored-object pipeline (`src/terrain`,
//!   `crates/terrain_engine`, `--bin terrain_cells`, `--bin terrain_cells_preview`).

pub mod app;
pub mod critters;
pub mod hud;
pub mod particles;
pub mod player;
pub mod player_art;
pub mod shader_lab;
pub mod sky;
pub mod sky_pass;
pub mod smooth_terrain;
pub mod terrain;
pub mod water;
pub mod weather;
pub mod waterflock;
pub mod world_fx;
