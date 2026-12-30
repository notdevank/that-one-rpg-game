//! Minimal stand-in for `pixel_water_sim::terrain` covering the prop-art path.
//!
//! Every child module is the **unmodified** Bevy source file, included via `#[path]`.
//! Unlike the real `src/terrain/mod.rs`, the generated data modules are made `pub` here so
//! the baker can read atlas rects/IDs directly (the Bevy code keeps them private).

#[path = "../../../../../src/terrain/art.rs"]
pub mod art;

#[path = "../../../../../src/terrain/flora_atlas.rs"]
pub mod flora_atlas;

#[path = "../../../../../src/terrain/flora_data.rs"]
pub mod flora_data;

#[path = "../../../../../src/terrain/grass_atlas.rs"]
pub mod grass_atlas;

#[path = "../../../../../src/terrain/grass_data.rs"]
pub mod grass_data;

#[path = "../../../../../src/terrain/rock_atlas.rs"]
pub mod rock_atlas;

#[path = "../../../../../src/terrain/rock_data.rs"]
pub mod rock_data;

#[path = "../../../../../src/terrain/rock_import.rs"]
pub mod rock_import;

#[path = "../../../../../src/terrain/rock_import_data.rs"]
pub mod rock_import_data;
