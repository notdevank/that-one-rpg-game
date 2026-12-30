//! Minimal stand-in for `pixel_water_sim::terrain` covering what `player_art.rs` needs.
//!
//! `art.rs` is included unmodified from the Bevy repo. It calls three embedded-atlas helpers
//! from `prop_sprite` only; those helpers are stubbed here with the same signatures and
//! panic if called (the dumper never calls `prop_sprite`).

#[path = "../../../../../src/terrain/art.rs"]
pub mod art;

use crate::terrain::art::SpriteImage;
use terrain_engine::{Biome, PropKind};

pub mod rock_atlas {
    use super::*;

    /// Stub for the R1 rock atlas (only used by `art::prop_sprite`, never called here).
    pub fn rock_sprite_for<B>(_variant: u8, _biome: B) -> SpriteImage {
        panic!("rock_atlas is not included in the ref_dump minimal library")
    }
}

pub mod grass_atlas {
    use super::*;

    /// Stub for the G1 grass atlas (only used by `art::prop_sprite`, never called here).
    pub fn grass_sprite_for(_variant: u8, _biome: Biome) -> Option<SpriteImage> {
        None
    }
}

pub mod flora_atlas {
    use super::*;

    /// Stub for the ArtCraft flora atlas (only used by `art::prop_sprite`, never called here).
    pub fn flora_sprite_for(_kind: PropKind, _variant: u8, _biome: Biome) -> Option<SpriteImage> {
        None
    }
}
