//! Minimal stand-in for `pixel_water_sim::smooth_terrain` covering the prop-art bridge.
//!
//! `art.rs` is included unmodified from the Bevy repo. Its `prop_sprite` is exactly what
//! `PropArt::build` calls for every (smooth Biome, smooth PropKind, variant).

#[path = "../../../../../src/smooth_terrain/art.rs"]
pub mod art;
