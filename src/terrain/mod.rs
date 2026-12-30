//! Terrain pillar: procedural terrain generation, pixel-art chunk painting, prop/player
//! sprites and the Bevy 0.20 showcase adapter.
//!
//! * [`art`] — pure procedural pixel-art sprites (props + the explorer player) shared by
//!   the Bevy adapter and the static `terrain_cells_preview` tool.
//! * [`author`] — authored pixel-map pipeline for hero fantasy objects (shared high-fantasy
//!   palette, outline/shadow helpers, [`AuthoredProp`] registry) and its `author_preview` tool.
//! * [`runtime`] — the Bevy showcase: chunk streaming, traversal-driven movement, camera
//!   follow, y-sorted props and HUD. Runs in `--bin terrain_cells` (legacy cell show;
//!   `--bin terrain` is the smooth heightfield showcase).
//! * [`sand`] — the live desert sand layer: procedural dune overlay, footprint physics,
//!   wind particles and the desert-boot binary support.
//!
//! The generation, painting and traversal engine itself is the std-only
//! `crates/terrain_engine` crate.

pub mod art;
pub mod author;
pub mod flora_atlas;
mod flora_data;
pub mod grass_atlas;
#[allow(dead_code)]
mod grass_data;
pub mod rock_atlas;
mod rock_data;
pub mod rock_import;
mod rock_import_data;
pub mod runtime;
pub mod sand;

pub use author::{AuthoredProp, authored_prop, authored_props};

pub use runtime::{
    CameraRig, ChunkCache, DropStart, Explorer, MoveOutcome, PlayerArt, PropArt, SEEDS, StartBiome,
    TerrainHud, TerrainPlugin, TerrainWorld, VIEW_H, VIEW_HEIGHT, VIEW_W, WINDOW_SCALE,
    advance_explorer, boot_seed,
};
pub use sand::SandPhysics;
