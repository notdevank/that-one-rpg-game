//! Pixel-art water simulation library shared by:
//! - the existing `pixel_water_sim` binary (default Beach boot, scenes 1/2/3 + Tab cycle), and
//! - the isolated `pond` binary (boots straight into the Pond sky-reflection test scene), and
//! - the isolated `swamp` binary (boots straight into the Gloamfen Swamp scene), and
//! - the isolated `ocean` binary (boots straight into the Open Ocean water-only shot), and
//! - the terrain showcase library (`src/terrain`, `--bin terrain`, `--bin terrain_preview`).

pub mod app;
pub mod hud;
pub mod particles;
pub mod player;
pub mod sky;
pub mod sky_pass;
pub mod terrain;
pub mod water;
pub mod waterflock;
pub mod world_fx;
