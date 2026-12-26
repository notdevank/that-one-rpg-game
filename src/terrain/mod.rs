//! Terrain pillar: procedural terrain generation, pixel-art chunk painting, prop/player
//! sprites and the Bevy 0.20 showcase adapter.
//!
//! * [`art`] — pure procedural pixel-art sprites (props + the explorer player) shared by
//!   the Bevy adapter and the static `terrain_preview` tool.
//! * [`author`] — authored pixel-map pipeline for hero fantasy objects (shared high-fantasy
//!   palette, outline/shadow helpers, [`AuthoredProp`] registry) and its `author_preview` tool.
//! * [`runtime`] — the Bevy showcase: chunk streaming, traversal-driven movement, camera
//!   follow, y-sorted props and HUD. Runs in `--bin terrain`.
//!
//! The generation, painting and traversal engine itself is the std-only
//! `crates/terrain_engine` crate.

pub mod art;
pub mod author;
pub mod runtime;

pub use author::{AuthoredProp, authored_prop, authored_props};

pub use runtime::{
    CameraRig, ChunkCache, DropStart, Explorer, MoveOutcome, PlayerArt, PropArt, SEEDS, TerrainHud,
    TerrainPlugin, TerrainWorld, VIEW_H, VIEW_HEIGHT, VIEW_W, WINDOW_SCALE, advance_explorer,
    boot_seed,
};
