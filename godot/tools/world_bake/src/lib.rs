//! Minimal library for the world prop baker.
//!
//! The Bevy game crate (`pixel_water_sim` at the repo root) is not linked: its library
//! target is huge and currently has an unrelated compile error in
//! `src/smooth_terrain/water_world.rs`. Instead this crate `#[path]`-includes the
//! **unmodified** original source files that produce prop art, exactly like
//! `godot/tools/ref_dump`:
//!
//! * `src/terrain/art.rs` — `SpriteImage` + the procedural pack fallbacks (unused for the
//!   smooth world, whose 1215 sprites all come from the four embedded atlases)
//! * `src/terrain/flora_atlas.rs`, `flora_data.rs` — V9/V6 hero flora atlas lookup
//! * `src/terrain/grass_atlas.rs`, `grass_data.rs` — G1 grass atlas lookup
//! * `src/terrain/rock_atlas.rs`, `rock_data.rs` — R3 rock atlas + scatter slots
//! * `src/terrain/rock_import.rs`, `rock_import_data.rs` — imported Klyssilla/Yavuz rocks
//! * `src/smooth_terrain/art.rs` — the smooth-biome / smooth-kind → classic mapping and
//!   `prop_sprite(kind, variant, biome)` that `PropArt::build` calls
//!
//! All files stay at their original location; `include_bytes!` inside them resolves
//! relative to the original source file, so the embedded atlas bytes are still found.
//! `src/player_art.rs` is only referenced by the unused player wrappers of
//! `smooth_terrain/art.rs`, so it is stubbed (see [`player_art`]).

pub mod terrain;

pub mod smooth_terrain;

/// Stub for the two player-art functions `smooth_terrain/art.rs` mentions. The world prop
/// bake never calls them (player assets are dumped separately by `godot/tools/ref_dump`).
pub mod player_art {
    use crate::terrain::art::{Facing, SpriteImage};

    pub fn legacy_frame(_facing: Facing, _frame_index: u8) -> SpriteImage {
        panic!("player_art is not included in world_bake")
    }

    pub fn shadow_frame(_level: u8) -> SpriteImage {
        panic!("player_art is not included in world_bake")
    }
}
