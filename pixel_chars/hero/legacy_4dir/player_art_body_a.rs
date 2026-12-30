//! World Build Character Pack explorer sprite set (`Body_A`, Anokolisa).
//!
//! The player is now assembled from the **World Build - Character Pack - 0.2**
//! modular character (Anokolisa, `assets/World Build - Character Pack - 0.2/`), replacing
//! the earlier hand-drawn "Wayfarer". The pack ships Body_A as separate Idle / Walk / Run
//! parts for Down, Side and Top/Up; this module composites those parts (embedded at compile
//! time with `include_bytes!`, decoded, layered and smart-downsampled) into one compact 20×32 sprite cell
//! and derives the game's full clip catalogue from them.
//!
//! ## Cell & assembly
//! * Source sheets are 96×128 cells. We crop `x=28..68, y=32..96` (40×64) and then apply a
//!   deterministic 2×2 smart downsample to a **20×32** cell so the 58-px pack character fits
//!   the 16-px world (the full-size sprite was too big on screen). Content sits at x≈1..18,
//!   y≈2..31. Outline/blue-eye pixels win over transparent blocks; ties prefer darker linework.
//! * Down / Up layer order: `Legs → Arm_L → Arm_R → Chest → Head`.
//!   Side (pack Side faces **Right**) layer order: `Legs → Arm_R (far) → Chest → Head →
//!   Arm_L (near)`. Left is the horizontal mirror of the finished Right frame.
//! * Backgrounds are transparent; every pixel is alpha 0 or 255. The pack art has no baked
//!   shadow; the three contact shadows are drawn separately by [`shadow_frame`].
//! * Pack direction names are inconsistent: Idle/Walk use `Top` for the back view while Run
//!   uses `Up`; the embedded table below normalizes that.
//!
//! ## Eight-way facing
//! The pack only ships Down, Side (faces **Right**) and Top/Up art. The four diagonal
//! directions are composed from the pack's own parts: a **Side body** (Side stride for
//! legs/arms/chest) with the **front or back head** of the same animation frame:
//! `DownRight` = Side body + Down (front) head, `UpRight` = Side body + Up (back) head.
//! Each frame's replacement head is translated so its **neck anchor** (bottom opaque row
//! and centre) matches the native Side head's anchor in that frame — the pack's Down/Up
//! heads bob at different heights than the Side art, so a fixed offset left the head
//! floating above the shoulders in some Walk/Run frames.
//!
//! For the down diagonals the front head is also turned into a **3/4 face**: only the near
//! (facing-side) eye stays visible, the far eye is hidden, and its eye-socket/cheek gets one
//! shade pixel. The near eye is left exactly where the anchored head places it, so it moves
//! 1:1 with the head's lean/bob and keeps a stable column within each cycle (no eye jitter).
//! The raw Down head's two symmetric eyes read as a straight stare on a side body; the
//! turned face looks along the diagonal instead. `DownLeft` / `UpLeft` are exact horizontal
//! mirrors of `DownRight` / `UpRight`; `Left` mirrors `Right`. Diagonal poses read as true
//! 8-way movement while staying 100% pack art.
//!
//! ## Clip catalogue (per facing; 39 frames × 8 facings = 312 frames)
//! | clip | frames | source |
//! |---|---|---|
//! | `Idle` | 4 | pack Idle (breathing loop) |
//! | `IdleBlink` | 1 | pack Idle[0] with the visible blue eye pixel(s) cleared (back views: Idle[1]; runtime skips blink when facing away) |
//! | `IdleLook` | 2 | pack Idle[0] with the visible blue eye pixel(s) shifted ±1 px (front diagonals show one near eye; back views: Idle[1]/Idle[2], runtime skips) |
//! | `Walk` | 6 | pack Walk (contact / down / passing / up, both sides) |
//! | `Run` | 6 | pack Run (lean, pumping arms, flight beats) |
//! | `Turn` | 2 | pack Walk[1] / Walk[4] as a quick two-frame pivot (no pack turn art) |
//! | `JumpTakeoff` | 2 | pack Walk[1] (gather) → Run[0] (drive/push-off) |
//! | `JumpRise` | 1 | best Run drive frame per view: Down Run[0], Side Run[2], Up Run[2] |
//! | `JumpApex` | 1 | compact Run frame per view: Down Run[2], Side Run[4], Up Run[0] |
//! | `JumpFall` | 2 | Run flutter per view: Down [1,4], Side [5,2], Up [4,2] |
//! | `Land` | 2 | pack Walk[3] contact → Idle[0] recovery |
//! | `SwimIdle` | 4 | buoyant pack float: Idle upper body/arms + Walk legs (frames 1/2/5/2, `dy=-1` px) with a gentle 0→1→2→1 px surface bob |
//! | `Swim` | 6 | buoyant paddling float: Walk head/chest + Run paddling arms + Walk legs (`dy=-1` px) with a 0→1→2→1→0→1 px surface bob |
//!
//! The pack has no jump/turn/land/blink/glance/swim clips, so those are best-fit poses from
//! the pack's own frames (and tiny eye-pixel edits) rather than foreign art. The swim clips
//! stay 100% upright World Build `Body_A` composites — no custom limb blobs or rotated
//! bodies — paired with the runtime's 11-row waterline crop (`FLOAT_SUBMERGE_PX`) and
//! `PlayerSubmergedSprite` water-tinted underwater leg slice, while the water shader's
//! ring/reflection and PDE splashes own the waterline.
//!
//! ## Provenance
//! Anokolisa — *World Build - Character Pack - 0.2* (Body_A, `Character/Terms.txt`: may be
//! used and altered in commercial products; assets may not be resold/redistributed as a
//! standalone product). The extracted pack stays under `assets/World Build - Character Pack - 0.2/`.
//!
//! Only the contact shadows use soft alpha; all character pixels are alpha 0 or 255.

use std::sync::OnceLock;

use crate::terrain::art::{Facing, SpriteImage};

pub const PLAYER_W: u32 = 20;
pub const PLAYER_H: u32 = 32;

const SRC_W: u32 = 96;
const SRC_H: u32 = 128;
const CROP_X: u32 = 28;
const CROP_Y: u32 = 32;
/// Intermediate pack crop before the 2×2 smart downsample (40×64 → 20×32).
const HI_W: u32 = 40;
const HI_H: u32 = 64;

type Rgba = [u8; 4];

/// Skin / eye colours used by the pack's Idle frame (only for the blink + glance edits at
/// the downsampled 20×32 resolution).
const SKIN: Rgba = [217, 160, 102, 255];
const SHADE: Rgba = [162, 101, 67, 255];
const EYE_BLUE: Rgba = [33, 129, 178, 255];

// ============================================================================
// PUBLIC CLIPS
// ============================================================================

/// Every animation clip the explorer can play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerAnim {
    Idle,
    IdleBlink,
    IdleLook,
    Walk,
    Run,
    Turn,
    JumpTakeoff,
    JumpRise,
    JumpApex,
    JumpFall,
    Land,
    SwimIdle,
    Swim,
}

impl PlayerAnim {
    pub const ALL: [PlayerAnim; 13] = [
        PlayerAnim::Idle,
        PlayerAnim::IdleBlink,
        PlayerAnim::IdleLook,
        PlayerAnim::Walk,
        PlayerAnim::Run,
        PlayerAnim::Turn,
        PlayerAnim::JumpTakeoff,
        PlayerAnim::JumpRise,
        PlayerAnim::JumpApex,
        PlayerAnim::JumpFall,
        PlayerAnim::Land,
        PlayerAnim::SwimIdle,
        PlayerAnim::Swim,
    ];

    pub const fn frame_count(self) -> usize {
        match self {
            PlayerAnim::Idle => 4,
            PlayerAnim::IdleBlink => 1,
            PlayerAnim::IdleLook => 2,
            // World Build Body_A ships 6-frame Walk and Run cycles.
            PlayerAnim::Walk => 6,
            PlayerAnim::Run => 6,
            PlayerAnim::Turn => 2,
            PlayerAnim::JumpTakeoff => 2,
            PlayerAnim::JumpRise => 1,
            PlayerAnim::JumpApex => 1,
            PlayerAnim::JumpFall => 2,
            PlayerAnim::Land => 2,
            PlayerAnim::SwimIdle => 4,
            PlayerAnim::Swim => 6,
        }
    }

    pub const fn looping(self) -> bool {
        matches!(
            self,
            PlayerAnim::Idle
                | PlayerAnim::Walk
                | PlayerAnim::Run
                | PlayerAnim::JumpRise
                | PlayerAnim::JumpApex
                | PlayerAnim::JumpFall
                | PlayerAnim::SwimIdle
                | PlayerAnim::Swim
        )
    }

    pub const fn name(self) -> &'static str {
        match self {
            PlayerAnim::Idle => "Idle",
            PlayerAnim::IdleBlink => "IdleBlink",
            PlayerAnim::IdleLook => "IdleLook",
            PlayerAnim::Walk => "Walk",
            PlayerAnim::Run => "Run",
            PlayerAnim::Turn => "Turn",
            PlayerAnim::JumpTakeoff => "JumpTakeoff",
            PlayerAnim::JumpRise => "JumpRise",
            PlayerAnim::JumpApex => "JumpApex",
            PlayerAnim::JumpFall => "JumpFall",
            PlayerAnim::Land => "Land",
            PlayerAnim::SwimIdle => "SwimIdle",
            PlayerAnim::Swim => "Swim",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            PlayerAnim::Idle => 0,
            PlayerAnim::IdleBlink => 1,
            PlayerAnim::IdleLook => 2,
            PlayerAnim::Walk => 3,
            PlayerAnim::Run => 4,
            PlayerAnim::Turn => 5,
            PlayerAnim::JumpTakeoff => 6,
            PlayerAnim::JumpRise => 7,
            PlayerAnim::JumpApex => 8,
            PlayerAnim::JumpFall => 9,
            PlayerAnim::Land => 10,
            PlayerAnim::SwimIdle => 11,
            PlayerAnim::Swim => 12,
        }
    }
}

/// Stable, human-readable clip order for preview sheets and docs.
pub fn clip_names() -> Vec<(&'static str, PlayerAnim)> {
    PlayerAnim::ALL.iter().map(|a| (a.name(), *a)).collect()
}

/// Eight-way facing for the explorer. The pack ships Down / Side (Right) / Up art; the
/// four diagonal directions are assembled from the pack's Side body with a front/back head
/// and the left-facing half is an exact mirror of the right-facing half.
///
/// Order runs clockwise on screen (y down) starting from Down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir8 {
    Down,
    DownLeft,
    Left,
    UpLeft,
    Up,
    UpRight,
    Right,
    DownRight,
}

impl Dir8 {
    pub const ALL: [Dir8; 8] = [
        Dir8::Down,
        Dir8::DownLeft,
        Dir8::Left,
        Dir8::UpLeft,
        Dir8::Up,
        Dir8::UpRight,
        Dir8::Right,
        Dir8::DownRight,
    ];

    pub const fn index(self) -> usize {
        match self {
            Dir8::Down => 0,
            Dir8::DownLeft => 1,
            Dir8::Left => 2,
            Dir8::UpLeft => 3,
            Dir8::Up => 4,
            Dir8::UpRight => 5,
            Dir8::Right => 6,
            Dir8::DownRight => 7,
        }
    }

    /// Facing for a screen-space movement vector (x right, y down). Eight 45° sectors
    /// centred on the eight directions; a zero/tiny vector returns `None`.
    pub fn from_vec(x: f32, y: f32) -> Option<Dir8> {
        if !x.is_finite() || !y.is_finite() || x * x + y * y < 1e-6 {
            return None;
        }
        // Sector 0 points Right; sectors run clockwise on screen (y down).
        const SECTORS: [Dir8; 8] = [
            Dir8::Right,
            Dir8::DownRight,
            Dir8::Down,
            Dir8::DownLeft,
            Dir8::Left,
            Dir8::UpLeft,
            Dir8::Up,
            Dir8::UpRight,
        ];
        let k = (y.atan2(x) / std::f32::consts::FRAC_PI_4).round() as i32;
        Some(SECTORS[k.rem_euclid(8) as usize])
    }

    /// True for back-facing views where only the back of the head is visible (no eyes), so
    /// the idle blink/glance beats are skipped.
    pub const fn is_back(self) -> bool {
        matches!(self, Dir8::Up | Dir8::UpLeft | Dir8::UpRight)
    }

    pub const fn is_diagonal(self) -> bool {
        matches!(
            self,
            Dir8::DownLeft | Dir8::UpLeft | Dir8::UpRight | Dir8::DownRight
        )
    }

    pub const fn name(self) -> &'static str {
        match self {
            Dir8::Down => "down",
            Dir8::DownLeft => "down_left",
            Dir8::Left => "left",
            Dir8::UpLeft => "up_left",
            Dir8::Up => "up",
            Dir8::UpRight => "up_right",
            Dir8::Right => "right",
            Dir8::DownRight => "down_right",
        }
    }
}

/// One 20×32 assembled frame, bottom-centre anchored. `frame_index` wraps modulo the
/// clip's frame count.
pub fn frame(anim: PlayerAnim, facing: Dir8, frame_index: usize) -> SpriteImage {
    frame_cached(anim, facing, frame_index % anim.frame_count()).clone()
}

/// Back-compat for the legacy 2-frame cell-terrain runtime + previews: frame 0 is the
/// resting idle, frame 1 is a mid-stride walk contact pose (Walk frame 2).
pub fn legacy_frame(facing: Facing, frame_index: u8) -> SpriteImage {
    let facing = match facing {
        Facing::Down => Dir8::Down,
        Facing::Up => Dir8::Up,
        Facing::Left => Dir8::Left,
        Facing::Right => Dir8::Right,
    };
    match frame_index & 1 {
        0 => frame(PlayerAnim::Idle, facing, 0),
        _ => frame(PlayerAnim::Walk, facing, 2),
    }
}

/// Contact shadows for the 20×32 pack character: 0 = grounded (18×6), 1 = mid-air
/// (14×5), 2 = high air (10×4). Soft alpha bands 104/76/44 of `[12, 18, 28]` — the only
/// soft alpha in the player set.
pub fn shadow_frame(level: u8) -> SpriteImage {
    let (w, h) = match level {
        0 => (18u32, 6u32),
        1 => (14, 5),
        _ => (10, 4),
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 + 0.5 - cx) / (cx + 0.4);
            let dy = (y as f32 + 0.5 - cy) / (cy + 0.32);
            let d = dx * dx + dy * dy;
            if d <= 1.0 {
                let a = if d < 0.42 {
                    104
                } else if d < 0.78 {
                    76
                } else {
                    44
                };
                let i = ((y * w + x) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&[12, 18, 28, a]);
            }
        }
    }
    SpriteImage {
        width: w,
        height: h,
        pixels,
        base_offset_y: 0,
    }
}

// ============================================================================
// EMBEDDED WORLD BUILD PACK PARTS
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BaseAnim {
    Idle,
    Walk,
    Run,
}

impl BaseAnim {
    const ALL: [BaseAnim; 3] = [BaseAnim::Idle, BaseAnim::Walk, BaseAnim::Run];
    fn index(self) -> usize {
        match self {
            BaseAnim::Idle => 0,
            BaseAnim::Walk => 1,
            BaseAnim::Run => 2,
        }
    }
    fn frame_count(self) -> usize {
        match self {
            BaseAnim::Idle => 4,
            BaseAnim::Walk | BaseAnim::Run => 6,
        }
    }
}

/// Normalized pack view direction. `Up` maps Idle/Walk to the pack's `Top` files and Run
/// to its `Up` files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BaseDir {
    Down,
    Side,
    Up,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Legs,
    ArmL,
    Chest,
    Head,
    ArmR,
}

fn part_bytes(anim: BaseAnim, dir: BaseDir, part: Part) -> &'static [u8] {
    match (anim, dir, part) {
        (BaseAnim::Idle, BaseDir::Down, Part::Legs) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Legs/Idle/Idle_Down.png"),
        (BaseAnim::Idle, BaseDir::Down, Part::ArmL) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_L/Idle/Idle_Down.png"),
        (BaseAnim::Idle, BaseDir::Down, Part::Chest) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Chest/Idle/Idle_Down.png"),
        (BaseAnim::Idle, BaseDir::Down, Part::Head) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Head/Idle/Idle_Down.png"),
        (BaseAnim::Idle, BaseDir::Down, Part::ArmR) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_R/Idle/Idle_Down.png"),
        (BaseAnim::Idle, BaseDir::Side, Part::Legs) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Legs/Idle/Idle_Side.png"),
        (BaseAnim::Idle, BaseDir::Side, Part::ArmL) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_L/Idle/Idle_Side.png"),
        (BaseAnim::Idle, BaseDir::Side, Part::Chest) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Chest/Idle/Idle_Side.png"),
        (BaseAnim::Idle, BaseDir::Side, Part::Head) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Head/Idle/Idle_Side.png"),
        (BaseAnim::Idle, BaseDir::Side, Part::ArmR) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_R/Idle/Idle_Side.png"),
        (BaseAnim::Idle, BaseDir::Up, Part::Legs) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Legs/Idle/Idle_Top.png"),
        (BaseAnim::Idle, BaseDir::Up, Part::ArmL) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_L/Idle/Idle_Top.png"),
        (BaseAnim::Idle, BaseDir::Up, Part::Chest) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Chest/Idle/Idle_Top.png"),
        (BaseAnim::Idle, BaseDir::Up, Part::Head) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Head/Idle/Idle_Top.png"),
        (BaseAnim::Idle, BaseDir::Up, Part::ArmR) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_R/Idle/Idle_Top.png"),
        (BaseAnim::Walk, BaseDir::Down, Part::Legs) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Legs/Walk/Walk_Down.png"),
        (BaseAnim::Walk, BaseDir::Down, Part::ArmL) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_L/Walk/Walk_Down.png"),
        (BaseAnim::Walk, BaseDir::Down, Part::Chest) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Chest/Walk/Walk_Down.png"),
        (BaseAnim::Walk, BaseDir::Down, Part::Head) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Head/Walk/Walk_Down.png"),
        (BaseAnim::Walk, BaseDir::Down, Part::ArmR) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_R/Walk/Walk_Down.png"),
        (BaseAnim::Walk, BaseDir::Side, Part::Legs) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Legs/Walk/Walk_Side.png"),
        (BaseAnim::Walk, BaseDir::Side, Part::ArmL) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_L/Walk/Walk_Side.png"),
        (BaseAnim::Walk, BaseDir::Side, Part::Chest) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Chest/Walk/Walk_Side.png"),
        (BaseAnim::Walk, BaseDir::Side, Part::Head) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Head/Walk/Walk_Side.png"),
        (BaseAnim::Walk, BaseDir::Side, Part::ArmR) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_R/Walk/Walk_Side.png"),
        (BaseAnim::Walk, BaseDir::Up, Part::Legs) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Legs/Walk/Walk_Top.png"),
        (BaseAnim::Walk, BaseDir::Up, Part::ArmL) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_L/Walk/Walk_Top.png"),
        (BaseAnim::Walk, BaseDir::Up, Part::Chest) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Chest/Walk/Walk_Top.png"),
        (BaseAnim::Walk, BaseDir::Up, Part::Head) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Head/Walk/Walk_Top.png"),
        (BaseAnim::Walk, BaseDir::Up, Part::ArmR) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_R/Walk/Walk_Top.png"),
        (BaseAnim::Run, BaseDir::Down, Part::Legs) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Legs/Run/Run_Down.png"),
        (BaseAnim::Run, BaseDir::Down, Part::ArmL) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_L/Run/Run_Down.png"),
        (BaseAnim::Run, BaseDir::Down, Part::Chest) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Chest/Run/Run_Down.png"),
        (BaseAnim::Run, BaseDir::Down, Part::Head) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Head/Run/Run_Down.png"),
        (BaseAnim::Run, BaseDir::Down, Part::ArmR) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_R/Run/Run_Down.png"),
        (BaseAnim::Run, BaseDir::Side, Part::Legs) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Legs/Run/Run_Side.png"),
        (BaseAnim::Run, BaseDir::Side, Part::ArmL) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_L/Run/Run_Side.png"),
        (BaseAnim::Run, BaseDir::Side, Part::Chest) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Chest/Run/Run_Side.png"),
        (BaseAnim::Run, BaseDir::Side, Part::Head) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Head/Run/Run_Side.png"),
        (BaseAnim::Run, BaseDir::Side, Part::ArmR) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_R/Run/Run_Side.png"),
        (BaseAnim::Run, BaseDir::Up, Part::Legs) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Legs/Run/Run_Up.png"),
        (BaseAnim::Run, BaseDir::Up, Part::ArmL) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_L/Run/Run_Up.png"),
        (BaseAnim::Run, BaseDir::Up, Part::Chest) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Chest/Run/Run_Up.png"),
        (BaseAnim::Run, BaseDir::Up, Part::Head) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Head/Run/Run_Up.png"),
        (BaseAnim::Run, BaseDir::Up, Part::ArmR) => include_bytes!("../assets/World Build - Character Pack - 0.2/Character/Body_A/Arm_R/Run/Run_Up.png"),
    }
}

/// Layer order for one view. Pack Side faces **Right**; Arm_R is the far arm behind the
/// chest and Arm_L is the near arm drawn over the torso/head.
fn layer_order(dir: BaseDir) -> [Part; 5] {
    match dir {
        BaseDir::Side => [Part::Legs, Part::ArmR, Part::Chest, Part::Head, Part::ArmL],
        _ => [Part::Legs, Part::ArmL, Part::ArmR, Part::Chest, Part::Head],
    }
}

fn decode_png(bytes: &'static [u8]) -> image::RgbaImage {
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .expect("embedded World Build Character Pack part must be a valid PNG")
        .to_rgba8()
}

fn put_over(dst: &mut [Rgba], w: usize, x: usize, y: usize, src: Rgba) {
    if src[3] == 0 || x >= w || y >= dst.len() / w {
        return;
    }
    let i = y * w + x;
    if src[3] == 255 {
        dst[i] = src;
        return;
    }
    let d = dst[i];
    let sa = src[3] as u32;
    let da = d[3] as u32;
    let oa = sa + (da * (255 - sa) + 127) / 255;
    let mix = |s: u8, t: u8| -> u8 {
        let num = s as u32 * sa * 255 + t as u32 * da * (255 - sa);
        ((num + (oa * 255) / 2) / (oa * 255).max(1)).min(255) as u8
    };
    dst[i] = [
        mix(src[0], d[0]),
        mix(src[1], d[1]),
        mix(src[2], d[2]),
        oa as u8,
    ];
}

fn to_sprite(w: usize, h: usize, px: &[Rgba]) -> SpriteImage {
    let mut pixels = Vec::with_capacity(px.len() * 4);
    for p in px {
        pixels.extend_from_slice(p);
    }
    SpriteImage {
        width: w as u32,
        height: h as u32,
        pixels,
        base_offset_y: 0,
    }
}

/// Native assembled view. The left-facing half of [`Dir8`] is a horizontal mirror of one
/// of these right-facing views, so only five recipes are composed and cached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NativeView {
    Down,
    Up,
    Right,
    DownRight,
    UpRight,
}

impl NativeView {
    const ALL: [NativeView; 5] = [
        NativeView::Down,
        NativeView::Up,
        NativeView::Right,
        NativeView::DownRight,
        NativeView::UpRight,
    ];

    fn index(self) -> usize {
        match self {
            NativeView::Down => 0,
            NativeView::Up => 1,
            NativeView::Right => 2,
            NativeView::DownRight => 3,
            NativeView::UpRight => 4,
        }
    }

    /// Pack direction of the legs, arms and chest.
    fn body_dir(self) -> BaseDir {
        match self {
            NativeView::Down => BaseDir::Down,
            NativeView::Up => BaseDir::Up,
            NativeView::Right | NativeView::DownRight | NativeView::UpRight => BaseDir::Side,
        }
    }

    /// Pack direction of the head layer. Diagonals use the Side body with the front/back
    /// head of the matching animation frame to read as a slanted 3/4 view. Each head frame
    /// is anchored to the native Side head's neck position so the head stays attached.
    fn head_dir(self) -> BaseDir {
        match self {
            NativeView::Down => BaseDir::Down,
            NativeView::Up => BaseDir::Up,
            NativeView::Right => BaseDir::Side,
            NativeView::DownRight => BaseDir::Down,
            NativeView::UpRight => BaseDir::Up,
        }
    }

    /// DownRight / UpRight: Side body + a front/back head anchored to Side's neck anchor.
    fn is_diagonal(self) -> bool {
        matches!(self, NativeView::DownRight | NativeView::UpRight)
    }

    fn layer_order(self) -> [Part; 5] {
        match self {
            NativeView::Right | NativeView::DownRight | NativeView::UpRight => {
                layer_order(BaseDir::Side)
            }
            _ => layer_order(BaseDir::Down),
        }
    }

    fn dir8(self) -> Dir8 {
        match self {
            NativeView::Down => Dir8::Down,
            NativeView::Up => Dir8::Up,
            NativeView::Right => Dir8::Right,
            NativeView::DownRight => Dir8::DownRight,
            NativeView::UpRight => Dir8::UpRight,
        }
    }

}

/// Neck anchor of a head sheet frame, in 40×64 crop coordinates: the bottom-most opaque
/// row and twice the centre x of that row. Aligning a replacement head's anchor to the
/// native Side head's anchor keeps the head resting on the shoulders in every frame (the
/// pack's Down/Up heads bob at different heights than the Side head, so a fixed offset
/// left the head floating in Run frames).
fn head_anchor(img: &image::RgbaImage, frame: usize) -> Option<(i32, i32)> {
    let fx = SRC_W * frame as u32;
    for y in (0..HI_H).rev() {
        let sy = CROP_Y + y;
        let mut xmin = i32::MAX;
        let mut xmax = -1;
        for x in 0..HI_W {
            if img.get_pixel(fx + CROP_X + x, sy).0[3] != 0 {
                xmin = xmin.min(x as i32);
                xmax = xmax.max(x as i32);
            }
        }
        if xmax >= 0 {
            return Some((y as i32, xmin + xmax));
        }
    }
    None
}

/// One assembled pack sheet (part layers decoded and size-checked) that can render any
/// frame, optionally moving whole layers by an extra (dx, dy) shift in the 40×64 crop.
struct PackSheet {
    order: [Part; 5],
    layers: Vec<image::RgbaImage>,
    side_head: Option<image::RgbaImage>,
}

impl PackSheet {
    fn new(anim: BaseAnim, view: NativeView) -> Self {
        Self::with_parts(view, |_| anim, anim)
    }

    fn with_parts(
        view: NativeView,
        anim_for_part: impl Fn(Part) -> BaseAnim,
        side_head_anim: BaseAnim,
    ) -> Self {
        let order = view.layer_order();
        let layers: Vec<image::RgbaImage> = (0..5)
            .map(|slot| {
                let part = order[slot];
                let anim = anim_for_part(part);
                let source = if part == Part::Head {
                    view.head_dir()
                } else {
                    view.body_dir()
                };
                let img = decode_png(part_bytes(anim, source, part));
                assert_eq!(
                    (img.width(), img.height()),
                    (SRC_W * anim.frame_count() as u32, SRC_H),
                    "unexpected {anim:?} {view:?} {part:?} sheet size"
                );
                img
            })
            .collect();
        // Diagonal views need the native Side head sheet as the neck-anchor reference.
        let side_head = view.is_diagonal().then(|| {
            let img = decode_png(part_bytes(side_head_anim, BaseDir::Side, Part::Head));
            assert_eq!(
                (img.width(), img.height()),
                (SRC_W * side_head_anim.frame_count() as u32, SRC_H),
                "unexpected {side_head_anim:?} Side head sheet size"
            );
            img
        });
        Self {
            order,
            layers,
            side_head,
        }
    }

    /// Composite frame `f` into the 40×64 crop and smart-downsample it to 20×32.
    /// `extra(part)` adds a whole-pixel shift for that layer in the 40×64 crop (`+x`
    /// toward the facing side, `+y` down); diagonal heads are always neck-anchored on top
    /// of it. The plain land clips pass a zero shift.
    fn frame(&self, f: usize, extra: &dyn Fn(Part) -> (i32, i32)) -> SpriteImage {
        self.frame_indexed(&|_| f, extra)
    }

    fn frame_indexed(
        &self,
        frame_of: &dyn Fn(Part) -> usize,
        extra: &dyn Fn(Part) -> (i32, i32),
    ) -> SpriteImage {
        let hw = HI_W as usize;
        let hh = HI_H as usize;
        let mut hi = vec![[0u8; 4]; hw * hh];
        for (layer, part) in self.layers.iter().zip(self.order.iter()) {
            let f = frame_of(*part);
            let fx = SRC_W * f as u32;
            let (mut shift_x, mut shift_y) = extra(*part);
            if *part == Part::Head {
                if let Some(reference) = self.side_head.as_ref() {
                    let (side_bottom, side_sum) =
                        head_anchor(reference, f).expect("Side head frame has pixels");
                    let (head_bottom, head_sum) =
                        head_anchor(layer, f).expect("diagonal head frame has pixels");
                    let dx = ((side_sum - head_sum) as f32 * 0.5).round() as i32;
                    shift_x += dx;
                    shift_y += side_bottom - head_bottom;
                }
            }
            for dy in 0..hh {
                let src_dy = dy as i32 - shift_y;
                if src_dy < 0 || src_dy >= hh as i32 {
                    continue;
                }
                let sy = CROP_Y + src_dy as u32;
                for dx in 0..hw {
                    // Positive shifts move the layer toward the facing (right) side / down.
                    let src_dx = dx as i32 - shift_x;
                    if src_dx < 0 || src_dx >= hw as i32 {
                        continue;
                    }
                    let sx = fx + CROP_X + src_dx as u32;
                    let p = layer.get_pixel(sx, sy).0;
                    put_over(&mut hi, hw, dx, dy, p);
                }
            }
        }
        let lo = downsample_smart(&hi);
        to_sprite(PLAYER_W as usize, PLAYER_H as usize, &lo)
    }
}

/// Compose one base (Idle / Walk / Run) × native view sheet with no extra layer shifts.
/// Diagonal views pull the body layers from Side and the head layer from Down/Up; each
/// frame's head is shifted so its neck anchor (bottom row + centre) matches the native
/// Side head's anchor.
fn assemble_base(anim: BaseAnim, view: NativeView) -> Vec<SpriteImage> {
    let sheet = PackSheet::new(anim, view);
    (0..anim.frame_count())
        .map(|f| sheet.frame(f, &|_| (0, 0)))
        .collect()
}

/// Deterministic 2×2 smart downsample from the 40×64 pack crop to the 20×32 game cell.
///
/// Per 2×2 block:
/// * all transparent → transparent;
/// * a silhouette block (some transparent, some opaque) → the darkest opaque pixel, so the
///   1 px contour survives instead of being replaced by skin;
/// * an opaque block containing a blue eye pixel → that blue pixel (eyes survive);
/// * otherwise the most frequent colour, ties resolved toward the darker linework.
fn downsample_smart(hi: &[Rgba]) -> Vec<Rgba> {
    let hw = HI_W as usize;
    let lum = |c: Rgba| c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114;
    let mut out = vec![[0u8; 4]; PLAYER_W as usize * PLAYER_H as usize];
    for y in 0..PLAYER_H as usize {
        for x in 0..PLAYER_W as usize {
            let mut blk = [[0u8; 4]; 4];
            let mut opaque = 0usize;
            for dy in 0..2 {
                for dx in 0..2 {
                    let c = hi[(y * 2 + dy) * hw + (x * 2 + dx)];
                    blk[dy * 2 + dx] = c;
                    if c[3] != 0 {
                        opaque += 1;
                    }
                }
            }
            let px = if opaque == 0 {
                [0, 0, 0, 0]
            } else if opaque < 4 {
                *blk
                    .iter()
                    .filter(|c| c[3] != 0)
                    .min_by_key(|c| (lum(**c), std::cmp::Reverse(c[3])))
                    .unwrap()
            } else if let Some(eye) = blk.iter().find(|c| c[2] as i32 > c[0] as i32 + 30) {
                *eye
            } else {
                // Mode over the four pixels; ties go to the darker pixel (linework/skin shade).
                let mut best = blk[0];
                let mut best_count = 0usize;
                for cand in blk {
                    let count = blk.iter().filter(|c| **c == cand).count();
                    if count > best_count
                        || (count == best_count
                            && (lum(cand) < lum(best)
                                || (lum(cand) == lum(best) && cand < best)))
                    {
                        best = cand;
                        best_count = count;
                    }
                }
                best
            };
            out[y * PLAYER_W as usize + x] = px;
        }
    }
    out
}

fn base_frames(anim: BaseAnim, view: NativeView) -> &'static [SpriteImage] {
    static CACHE: OnceLock<Vec<Vec<Vec<SpriteImage>>>> = OnceLock::new();
    let table = CACHE.get_or_init(|| {
        BaseAnim::ALL
            .iter()
            .map(|a| {
                NativeView::ALL
                    .iter()
                    .map(|v| assemble_base(*a, *v))
                    .collect()
            })
            .collect()
    });
    &table[anim.index()][view.index()]
}

fn base(anim: BaseAnim, view: NativeView, index: usize) -> SpriteImage {
    let frames = base_frames(anim, view);
    frames[index % frames.len()].clone()
}

/// True when the pixel at `(x, y)` is the pack's plain skin colour.
fn is_skin(img: &SpriteImage, x: i32, y: i32) -> bool {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 {
        return false;
    }
    let i = ((y as u32 * img.width + x as u32) * 4) as usize;
    img.pixels[i..i + 4] == SKIN
}

/// Turn the `DownRight` front head into a 3/4 face aimed down-right. The raw Down head has
/// two symmetric blue eyes and reads as a straight stare on a side body, so hide the far
/// (left) eye and mark its socket/cheek with one shadow pixel, keeping only the near
/// (facing-side) eye. The near eye stays exactly where the anchored head places it: it then
/// moves 1:1 with the head's lean/bob in every frame. (Nudging it one extra pixel toward
/// the outline only when that pixel was skin made the eye hop between x=12 and x=13 inside
/// the Run cycle — the eye-jitter bug.) `DownLeft` mirrors this.
fn turn_down_diagonal_face(img: &mut SpriteImage) {
    let mut eyes: Vec<(i32, i32)> = Vec::new();
    for y in 0..img.height as i32 {
        for x in 0..img.width as i32 {
            let i = ((y as u32 * img.width + x as u32) * 4) as usize;
            if img.pixels[i + 3] != 0 && img.pixels[i + 2] as i32 > img.pixels[i] as i32 + 30 {
                eyes.push((x, y));
            }
        }
    }
    if eyes.len() != 2 || eyes[0].1 != eyes[1].1 {
        return;
    }
    eyes.sort_unstable_by_key(|&(x, _)| x);
    let (far_x, far_y) = eyes[0];
    // Hide the far eye; shade the far cheek/eye socket if it is plain skin.
    set_px(img, far_x, far_y, SKIN);
    if is_skin(img, far_x, far_y + 1) {
        set_px(img, far_x, far_y + 1, SHADE);
    }
}

/// Base pose for `compose_clip`: assemble the frame, then turn the face for `DownRight`
/// (mirrored later for `DownLeft` when the facing cache is filled).
fn base_posed(anim: BaseAnim, view: NativeView, index: usize) -> SpriteImage {
    let mut f = base(anim, view, index);
    if view == NativeView::DownRight {
        turn_down_diagonal_face(&mut f);
    }
    f
}

// ============================================================================
// EYE EDITS + MIRRORING
// ============================================================================

fn set_px(img: &mut SpriteImage, x: i32, y: i32, c: Rgba) {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 {
        return;
    }
    let i = ((y as u32 * img.width + x as u32) * 4) as usize;
    img.pixels[i..i + 4].copy_from_slice(&c);
}

/// Blue eye pixel coordinates in the assembled 20×32 frame for each native view at
/// `Idle[0]`. `Down` shows two front eyes at x=8 and x=11; `Right` shows the one visible eye
/// at x=11; `DownRight` is a turned 3/4 face showing only its near (facing-side) eye at
/// x=11, where the anchored head places it. Back views (`Up`, `UpRight`) show no eyes.
fn eye_positions(view: NativeView) -> &'static [(i32, i32)] {
    match view {
        NativeView::Down => &[(8, 9), (11, 9)],
        NativeView::Right => &[(11, 9)],
        NativeView::DownRight => &[(11, 9)],
        NativeView::Up | NativeView::UpRight => &[],
    }
}

/// Close the visible eye pixel(s) by clearing them to skin. At this resolution an open eye
/// is a single blue pixel, so removing it reads as a blink without a separate lash row.
fn close_eyes(img: &mut SpriteImage, view: NativeView) {
    for &(x, y) in eye_positions(view) {
        set_px(img, x, y, SKIN);
    }
}

/// Shift the visible eye pixel(s) by `shift` px (Down/Right/DownRight; back views do
/// nothing), keeping the pack's brow pixels in place so the glance reads as eyes moving
/// under them.
fn glance_eyes(img: &mut SpriteImage, view: NativeView, shift: i32) {
    for &(x, y) in eye_positions(view) {
        set_px(img, x, y, SKIN);
        set_px(img, x + shift, y, EYE_BLUE);
    }
}

fn mirror_x(img: &mut SpriteImage) {
    let w = img.width as usize;
    let h = img.height as usize;
    for y in 0..h {
        for x in 0..w / 2 {
            let a = (y * w + x) * 4;
            let b = (y * w + (w - 1 - x)) * 4;
            for k in 0..4 {
                img.pixels.swap(a + k, b + k);
            }
        }
    }
}

// ============================================================================
// CLIP ASSEMBLY
// ============================================================================

/// Map a clip/frame to its pack-derived pose for one native view (Right-facing views
/// only; the cache mirrors Right/DownRight/UpRight into Left/DownLeft/UpLeft). Diagonal
/// views use the Side body frames for legs/arms/chest and the neck-anchored Down/Up head
/// frames for the face; `DownRight` gets the turned 3/4 face. Jump/turn/land pose picks
/// follow the body direction.
fn compose_clip(anim: PlayerAnim, view: NativeView, frame_index: usize) -> SpriteImage {
    let dir = view.body_dir();
    match anim {
        PlayerAnim::Idle => base_posed(BaseAnim::Idle, view, frame_index),
        PlayerAnim::IdleBlink => match view {
            NativeView::Up | NativeView::UpRight => base_posed(BaseAnim::Idle, view, 1),
            _ => {
                let mut f = base_posed(BaseAnim::Idle, view, 0);
                close_eyes(&mut f, view);
                f
            }
        },
        PlayerAnim::IdleLook => match view {
            NativeView::Up | NativeView::UpRight => base_posed(BaseAnim::Idle, view, 1 + frame_index),
            _ => {
                let mut f = base_posed(BaseAnim::Idle, view, 0);
                glance_eyes(&mut f, view, if frame_index % 2 == 0 { -1 } else { 1 });
                f
            }
        },
        PlayerAnim::Walk => base_posed(BaseAnim::Walk, view, frame_index),
        PlayerAnim::Run => base_posed(BaseAnim::Run, view, frame_index),
        // No turn art in the pack: two alternating walk passing poses read as a quick pivot
        // while the animator's Turn one-shot plays and the skid FX carries the slide.
        PlayerAnim::Turn => base_posed(BaseAnim::Walk, view, [1, 4][frame_index % 2]),
        PlayerAnim::JumpTakeoff => match frame_index % 2 {
            0 => base_posed(BaseAnim::Walk, view, 1),
            _ => base_posed(BaseAnim::Run, view, 0),
        },
        PlayerAnim::JumpRise => {
            let idx = match dir {
                BaseDir::Down => 0,
                BaseDir::Side => 2,
                BaseDir::Up => 2,
            };
            base_posed(BaseAnim::Run, view, idx)
        }
        PlayerAnim::JumpApex => {
            let idx = match dir {
                BaseDir::Down => 2,
                BaseDir::Side => 4,
                BaseDir::Up => 0,
            };
            base_posed(BaseAnim::Run, view, idx)
        }
        PlayerAnim::JumpFall => {
            let idx = match dir {
                BaseDir::Down => [1, 4][frame_index % 2],
                BaseDir::Side => [5, 2][frame_index % 2],
                BaseDir::Up => [4, 2][frame_index % 2],
            };
            base_posed(BaseAnim::Run, view, idx)
        }
        PlayerAnim::Land => match frame_index % 2 {
            0 => base_posed(BaseAnim::Walk, view, 3),
            _ => base_posed(BaseAnim::Idle, view, 0),
        },
        PlayerAnim::SwimIdle => swim_pose(view, frame_index % 4, true),
        PlayerAnim::Swim => swim_pose(view, frame_index % 6, false),
    }
}

// ============================================================================
// FLOATING ART (SwimIdle / Swim) — 100% upright pack-part composites
// ============================================================================
//
// The player stays 100% upright World Build `Body_A` art in deep water and floats on the
// surface rather than rotating horizontally:
//
// * `SwimIdle` (4 frames — calm floating / treading): `Head`, `Chest`, `Arm_L`, `Arm_R`
//   from `Idle` [0, 1, 2, 3] with clean shoulder alignment; `Legs` from `Walk` [1, 2, 5, 2]
//   lifted `-2` hi-res px (`-1` px at 20×32) for a soft alternating flutter below the
//   waterline; and an even 40×64 buoyancy bob `[0, 2, 4, 2]` (`0, +1, +2, +1` px down at
//   20×32) so every frame snaps cleanly to the 2×2 downsample grid.
// * `Swim` (6 frames — upright gliding / paddling float when moving): `Head` and `Chest`
//   from `Walk` 0..6 (calm upright head, avoiding `Run`'s sprint crouch), `Arm_L` and
//   `Arm_R` from `Run` 0..6 (bent elbows paddling right at the waterline across all five
//   views), `Legs` from `Walk` 0..6 lifted `-2` hi-res px, and buoyancy bob
//   `[0, 2, 4, 2, 0, 2]`.
//
// The runtime crops the lowest `FLOAT_SUBMERGE_PX` (11) rows at the waterline and renders
// the hidden leg rows below it in `PlayerSubmergedSprite`, so the chest/shoulders/arms/
// head bob smoothly above the water while the legs softly kick underneath.

/// Gentle alternating `Walk` leg frames for the 4-frame `SwimIdle` float loop.
const SWIM_IDLE_LEG_FRAMES: [usize; 4] = [1, 2, 5, 2];
/// Buoyancy bob in 40×64 hi-res pixels (even offsets stay aligned with the 2×2 downsample).
const SWIM_IDLE_BOB_HI: [i32; 4] = [0, 2, 4, 2];
const SWIM_FLOAT_BOB_HI: [i32; 6] = [0, 2, 4, 2, 0, 2];
/// Underwater leg lift in 40×64 hi-res pixels (`-1` px in the 20×32 sprite cell).
const SWIM_LEG_LIFT_HI: i32 = -2;

fn compose_swim_frames(view: NativeView) -> (Vec<SpriteImage>, Vec<SpriteImage>) {
    let idle_sheet = PackSheet::with_parts(
        view,
        |part| {
            if part == Part::Legs {
                BaseAnim::Walk
            } else {
                BaseAnim::Idle
            }
        },
        BaseAnim::Idle,
    );
    let mut idle = Vec::with_capacity(4);
    for i in 0..4 {
        let bob = SWIM_IDLE_BOB_HI[i];
        let mut img = idle_sheet.frame_indexed(
            &|part| if part == Part::Legs { SWIM_IDLE_LEG_FRAMES[i] } else { i },
            &|part| {
                let lift = if part == Part::Legs { SWIM_LEG_LIFT_HI } else { 0 };
                (0, bob + lift)
            },
        );
        if view == NativeView::DownRight {
            turn_down_diagonal_face(&mut img);
        }
        idle.push(img);
    }

    let float_sheet = PackSheet::with_parts(
        view,
        |part| match part {
            Part::ArmL | Part::ArmR => BaseAnim::Run,
            _ => BaseAnim::Walk,
        },
        BaseAnim::Walk,
    );
    let mut swim = Vec::with_capacity(6);
    for f in 0..6 {
        let bob = SWIM_FLOAT_BOB_HI[f];
        let mut img = float_sheet.frame_indexed(
            &|_| f,
            &|part| {
                let lift = if part == Part::Legs { SWIM_LEG_LIFT_HI } else { 0 };
                (0, bob + lift)
            },
        );
        if view == NativeView::DownRight {
            turn_down_diagonal_face(&mut img);
        }
        swim.push(img);
    }

    (idle, swim)
}

/// Cached swim frames for the five native views: `[view]` = (SwimIdle frames, Swim
/// frames), indexed by `NativeView::index`.
fn swim_frames_all() -> &'static [(Vec<SpriteImage>, Vec<SpriteImage>); 5] {
    static CACHE: OnceLock<[(Vec<SpriteImage>, Vec<SpriteImage>); 5]> = OnceLock::new();
    CACHE.get_or_init(|| std::array::from_fn(|i| compose_swim_frames(NativeView::ALL[i])))
}

fn swim_pose(view: NativeView, frame_index: usize, idle: bool) -> SpriteImage {
    let (idle_frames, swim_frames) = &swim_frames_all()[view.index()];
    let frames = if idle { idle_frames } else { swim_frames };
    frames[frame_index % frames.len()].clone()
}

fn frame_cached(anim: PlayerAnim, facing: Dir8, frame_index: usize) -> &'static SpriteImage {
    static CACHE: OnceLock<Vec<Vec<Vec<SpriteImage>>>> = OnceLock::new();
    let table = CACHE.get_or_init(|| {
        let mut table: Vec<Vec<Vec<SpriteImage>>> = PlayerAnim::ALL
            .iter()
            .map(|_| vec![Vec::new(); Dir8::ALL.len()])
            .collect();
        // Compose the five right-facing native views once; fill the left-facing mirrors.
        for (ai, a) in PlayerAnim::ALL.iter().enumerate() {
            for view in NativeView::ALL {
                let frames: Vec<SpriteImage> = (0..a.frame_count())
                    .map(|i| compose_clip(*a, view, i))
                    .collect();
                let native = view.dir8();
                table[ai][native.index()] = frames.clone();
                let mirror_partner = match native {
                    Dir8::Right => Some(Dir8::Left),
                    Dir8::DownRight => Some(Dir8::DownLeft),
                    Dir8::UpRight => Some(Dir8::UpLeft),
                    _ => None,
                };
                if let Some(partner) = mirror_partner {
                    table[ai][partner.index()] = frames
                        .iter()
                        .map(|f| {
                            let mut mirrored = f.clone();
                            mirror_x(&mut mirrored);
                            mirrored
                        })
                        .collect();
                }
            }
        }
        table
    });
    &table[anim.index()][facing.index()][frame_index % anim.frame_count()]
}

// ============================================================================
// TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(img: &SpriteImage) -> impl Iterator<Item = [u8; 4]> + '_ {
        img.pixels.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]])
    }

    fn lowest_opaque_row(img: &SpriteImage) -> i32 {
        for y in (0..img.height as i32).rev() {
            for x in 0..img.width as i32 {
                let i = ((y as u32 * img.width + x as u32) * 4 + 3) as usize;
                if img.pixels[i] != 0 {
                    return y;
                }
            }
        }
        -1
    }

    fn content_bounds(img: &SpriteImage) -> (i32, i32, i32, i32) {
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (i32::MAX, -1, i32::MAX, -1);
        for y in 0..img.height as i32 {
            for x in 0..img.width as i32 {
                let i = ((y as u32 * img.width + x as u32) * 4 + 3) as usize;
                if img.pixels[i] != 0 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        (min_x, max_x, min_y, max_y)
    }

    fn px_at(img: &SpriteImage, x: i32, y: i32) -> Rgba {
        let i = ((y as u32 * img.width + x as u32) * 4) as usize;
        [img.pixels[i], img.pixels[i + 1], img.pixels[i + 2], img.pixels[i + 3]]
    }

    fn blue_pixels(img: &SpriteImage) -> usize {
        pixels(img)
            .filter(|p| p[3] != 0 && p[2] as i32 > p[0] as i32 + 30)
            .count()
    }

    /// Number of 4-connected opaque components (a detached head adds a component).
    fn opaque_components(img: &SpriteImage) -> usize {
        let w = img.width as i32;
        let h = img.height as i32;
        let opaque = |x: i32, y: i32| {
            img.pixels[((y * w + x) * 4 + 3) as usize] != 0
        };
        let mut seen = vec![false; (w * h) as usize];
        let mut count = 0;
        let mut stack = Vec::new();
        for sy in 0..h {
            for sx in 0..w {
                let start = (sy * w + sx) as usize;
                if !opaque(sx, sy) || seen[start] {
                    continue;
                }
                count += 1;
                seen[start] = true;
                stack.push((sx, sy));
                while let Some((x, y)) = stack.pop() {
                    for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                        if nx < 0 || ny < 0 || nx >= w || ny >= h {
                            continue;
                        }
                        let i = (ny * w + nx) as usize;
                        if !seen[i] && opaque(nx, ny) {
                            seen[i] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }
        }
        count
    }

    #[test]
    fn every_frame_is_20x32_rgba_and_non_empty() {
        for anim in PlayerAnim::ALL {
            for facing in Dir8::ALL {
                for f in 0..anim.frame_count() {
                    let img = frame(anim, facing, f);
                    assert_eq!((img.width, img.height), (20, 32), "{} {facing:?} {f}", anim.name());
                    assert_eq!(img.pixels.len(), 20 * 32 * 4);
                    assert_eq!(img.base_offset_y, 0);
                    assert!(pixels(&img).all(|p| p[3] == 0 || p[3] == 255), "binary alpha only");
                    let opaque = pixels(&img).filter(|p| p[3] == 255).count();
                    assert!(
                        (100..=450).contains(&opaque),
                        "{} {facing:?} {f} opaque count {opaque}",
                        anim.name()
                    );
                    let mut colors = std::collections::HashSet::new();
                    for p in pixels(&img).filter(|p| p[3] == 255) {
                        colors.insert([p[0], p[1], p[2]]);
                    }
                    // Every clip — including the upright pack-part float clips — comes
                    // straight from World Build Body_A parts and preserves >= 4 tones.
                    assert!(
                        colors.len() >= 4,
                        "{} {facing:?} {f} too few colours ({})",
                        anim.name(),
                        colors.len()
                    );
                    // The 2:1 downsample never introduces the magenta placeholder.
                    assert!(pixels(&img).all(|p| [p[0], p[1], p[2]] != [255, 0, 255]));
                }
            }
        }
    }

    #[test]
    fn pack_content_stays_inside_the_cell() {
        // The full 40×64 crop content is x≈2..35, y≈4..63; after the 2× downsample that is
        // x≈1..18, y≈2..31. Diagonal heads shift 1 px toward the facing side, so the right
        // diagonals may reach x=19; the cell is 20 wide and the left mirrors stay inside.
        for anim in PlayerAnim::ALL {
            for facing in Dir8::ALL {
                for f in 0..anim.frame_count() {
                    let img = frame(anim, facing, f);
                    let (min_x, max_x, min_y, max_y) = content_bounds(&img);
                    assert!(min_x >= 0, "{} {facing:?} {f}: content at x={min_x}", anim.name());
                    assert!(max_x <= 19, "{} {facing:?} {f}: content at x={max_x}", anim.name());
                    assert!(min_y >= 1, "{} {facing:?} {f}: content at y={min_y}", anim.name());
                    assert!(max_y <= 31, "{} {facing:?} {f}: content at y={max_y}", anim.name());
                }
            }
        }
    }

    #[test]
    fn grounded_clips_keep_feet_on_near_the_shared_baseline() {
        // Idle sits exactly on the last row in every view. Pack Walk/Turn/JumpTakeoff/Land
        // frames keep the feet in the bottom 4 rows (28..=31); one Up-facing Walk frame
        // lifts a foot a little more in the pack source (row 28 after downsampling).
        for facing in Dir8::ALL {
            for anim in [
                PlayerAnim::Idle,
                PlayerAnim::Walk,
                PlayerAnim::Turn,
                PlayerAnim::JumpTakeoff,
                PlayerAnim::Land,
            ] {
                for f in 0..anim.frame_count() {
                    let low = lowest_opaque_row(&frame(anim, facing, f));
                    assert!(
                        (28..=31).contains(&low),
                        "{} {facing:?} frame {f} bottom row {low} should sit in 28..=31",
                        anim.name()
                    );
                }
            }
            for f in 0..PlayerAnim::Idle.frame_count() {
                assert_eq!(lowest_opaque_row(&frame(PlayerAnim::Idle, facing, f)), 31);
            }
        }
    }

    #[test]
    fn clips_are_not_static_and_facings_are_distinct() {
        for anim in PlayerAnim::ALL {
            for facing in Dir8::ALL {
                let first = frame(anim, facing, 0);
                if anim.frame_count() > 1 {
                    let all_same = (0..anim.frame_count())
                        .all(|f| frame(anim, facing, f).pixels == first.pixels);
                    assert!(!all_same, "{} {facing:?} has identical frames", anim.name());
                }
            }
            // Every one of the 8 directions must be a visually distinct pose.
            for (i, a) in Dir8::ALL.iter().enumerate() {
                for b in &Dir8::ALL[i + 1..] {
                    assert_ne!(
                        frame(anim, *a, 0).pixels,
                        frame(anim, *b, 0).pixels,
                        "{} {a:?} vs {b:?} should be distinct",
                        anim.name()
                    );
                }
            }
        }
    }

    #[test]
    fn left_facings_are_exact_mirrors_of_their_right_partners() {
        // Pack Side art faces Right; Right/DownRight/UpRight use pack art natively (with
        // mirrored eye edits where visible) and their left partners are exact mirrors.
        for (right_dir, left_dir) in [
            (Dir8::Right, Dir8::Left),
            (Dir8::DownRight, Dir8::DownLeft),
            (Dir8::UpRight, Dir8::UpLeft),
        ] {
            for anim in PlayerAnim::ALL {
                for f in 0..anim.frame_count() {
                    let right = frame(anim, right_dir, f);
                    let mut expected = right.clone();
                    mirror_x(&mut expected);
                    assert_eq!(
                        frame(anim, left_dir, f).pixels,
                        expected.pixels,
                        "{} frame {f} {left_dir:?} must be the mirrored {right_dir:?}",
                        anim.name()
                    );
                }
            }
        }
        // Facing orientation sanity: the Right-facing native Idle differs from Left, and
        // the pack Side eye sits on the face's front (right) side at x=11.
        let right = frame(PlayerAnim::Idle, Dir8::Right, 0);
        assert_eq!(px_at(&right, 11, 9), EYE_BLUE, "Right-facing eye on the front side");
        let left = frame(PlayerAnim::Idle, Dir8::Left, 0);
        assert_eq!(px_at(&left, 8, 9), EYE_BLUE, "Left-facing eye mirrored to x=8");
    }

    #[test]
    fn diagonals_are_side_body_with_front_or_back_head() {
        // DownRight = Side body + an anchored, turned 3/4 front head: the near eye sits
        // toward the facing side and the far eye is hidden with a cheek shadow.
        let down = frame(PlayerAnim::Idle, Dir8::Down, 0);
        let right = frame(PlayerAnim::Idle, Dir8::Right, 0);
        let down_right = frame(PlayerAnim::Idle, Dir8::DownRight, 0);
        let down_left = frame(PlayerAnim::Idle, Dir8::DownLeft, 0);
        let up = frame(PlayerAnim::Idle, Dir8::Up, 0);
        let up_right = frame(PlayerAnim::Idle, Dir8::UpRight, 0);
        assert_eq!(blue_pixels(&down), 2);
        assert_eq!(blue_pixels(&right), 1);
        assert_eq!(
            blue_pixels(&down_right),
            1,
            "DownRight is a 3/4 face with only the near eye visible"
        );
        assert_eq!(blue_pixels(&down_left), 1, "DownLeft mirrors the turned face");
        assert_eq!(blue_pixels(&up), 0, "Up shows the back of the head");
        assert_eq!(blue_pixels(&up_right), 0, "UpRight shows the back of the head");
        assert_eq!(blue_pixels(&frame(PlayerAnim::Idle, Dir8::UpLeft, 0)), 0);
        // Facing-direction checks for the turned face: the near eye leads toward the facing
        // side, the far eye cell is cleared to skin and the far cheek carries a shade pixel.
        assert_eq!(px_at(&down_right, 11, 9), EYE_BLUE, "DownRight near eye stays on the anchored face");
        assert_eq!(px_at(&down_right, 9, 9), SKIN, "DownRight far eye is hidden");
        assert_eq!(px_at(&down_right, 9, 10), SHADE, "DownRight far cheek shadow");
        assert_eq!(px_at(&down_left, 8, 9), EYE_BLUE, "DownLeft near eye is mirrored");
        assert_eq!(px_at(&down_left, 10, 9), SKIN, "DownLeft far eye is hidden");
        assert_eq!(px_at(&down_left, 10, 10), SHADE, "DownLeft far cheek shadow");
        // The diagonal must not collapse to either cardinal neighbour.
        assert_ne!(down_right.pixels, down.pixels);
        assert_ne!(down_right.pixels, right.pixels);
        assert_ne!(up_right.pixels, up.pixels);
        assert_ne!(up_right.pixels, right.pixels);
        // Diagonal Walk/Run keep the pack's 6-frame stride, driven by the Side legs.
        for anim in [PlayerAnim::Walk, PlayerAnim::Run] {
            let mut seen = std::collections::HashSet::new();
            for f in 0..6 {
                let dr = frame(anim, Dir8::DownRight, f);
                seen.insert(dr.pixels.clone());
                assert_ne!(dr.pixels, frame(anim, Dir8::UpRight, f).pixels);
                assert_eq!(blue_pixels(&dr), 1, "{:?} DownRight frame {f} keeps one near eye", anim.name());
            }
            assert_eq!(seen.len(), 6, "{:?} DownRight must show all 6 frames", anim.name());
        }
        // is_back matches the eye-less views used by the animator.
        for dir in Dir8::ALL {
            assert_eq!(dir.is_back(), blue_pixels(&frame(PlayerAnim::Idle, dir, 0)) == 0, "{dir:?}");
            assert_eq!(
                dir.is_diagonal(),
                matches!(dir, Dir8::DownLeft | Dir8::UpLeft | Dir8::UpRight | Dir8::DownRight)
            );
        }
    }

    #[test]
    fn diagonal_eye_does_not_jitter_between_frames() {
        // Regression: nudging the near eye +1 only on frames where the next pixel was skin
        // made it hop between x=12 and x=13 inside the Run cycle. The turned face now leaves
        // the near eye on the anchored head, so its column stays stable across each cycle
        // and only the head's own bob moves it vertically.
        for facing in [Dir8::DownRight, Dir8::DownLeft] {
            for anim in [PlayerAnim::Idle, PlayerAnim::Walk, PlayerAnim::Run] {
                let mut eye_x = std::collections::BTreeSet::new();
                for f in 0..anim.frame_count() {
                    let img = frame(anim, facing, f);
                    assert_eq!(
                        blue_pixels(&img),
                        1,
                        "{} {facing:?} frame {f} must show exactly one near eye",
                        anim.name()
                    );
                    for y in 0..img.height as i32 {
                        for x in 0..img.width as i32 {
                            if px_at(&img, x, y) == EYE_BLUE {
                                eye_x.insert(x);
                            }
                        }
                    }
                }
                assert_eq!(
                    eye_x.len(),
                    1,
                    "{} {facing:?} near eye moved between frames (x = {eye_x:?})",
                    anim.name()
                );
            }
        }
    }

    #[test]
    fn diagonal_heads_stay_attached_to_the_body() {
        // Regression: the Down/Up heads bob at different heights than the Side head/body, so
        // a fixed horizontal offset left the head floating above the shoulders in several
        // frames (worst in Run). Each frame's head is now anchored to the native Side head's
        // neck anchor, so the whole silhouette stays one connected piece in every clip.
        for facing in Dir8::ALL.into_iter().filter(|d| d.is_diagonal()) {
            for anim in PlayerAnim::ALL {
                for f in 0..anim.frame_count() {
                    let comps = opaque_components(&frame(anim, facing, f));
                    assert_eq!(
                        comps,
                        1,
                        "{} {facing:?} frame {f} has {comps} disconnected pieces",
                        anim.name()
                    );
                }
            }
        }
        // The anchor itself is frame-dependent: the Run head must sit lower than the old
        // fixed offset (which was 2 px right, 0 px down in the 40×64 crop). Check that the
        // Run 0 head reaches the shoulder row at 20×32 instead of leaving a transparent gap.
        for facing in [Dir8::DownRight, Dir8::UpRight, Dir8::DownLeft, Dir8::UpLeft] {
            let run = frame(PlayerAnim::Run, facing, 0);
            // The body occupies rows up to the neck; scanning every row in the head column
            // range, the silhouette must never split into separate head and body bands.
            let mut gaps = 0;
            for y in 3..18 {
                let row_opaque = (4..16).any(|x| px_at(&run, x, y)[3] != 0);
                let prev_opaque = (4..16).any(|x| px_at(&run, x, y - 1)[3] != 0);
                if !row_opaque && prev_opaque {
                    gaps += 1;
                }
            }
            assert_eq!(gaps, 0, "Run frame 0 {facing:?} has a transparent neck gap");
        }
    }

    #[test]
    fn blink_and_glance_edit_only_the_visible_eye_pixels() {
        // Native front-facing views: (view, eye count, eye x positions).
        for (view, n_eyes, xs) in [
            (NativeView::Down, 2usize, [8i32, 11]),
            (NativeView::Right, 1, [11, 11]),
            // DownRight's turned 3/4 face shows a single near eye at x=11 (Idle[0]).
            (NativeView::DownRight, 1, [11, 11]),
        ] {
            let facing = view.dir8();
            let idle = frame(PlayerAnim::Idle, facing, 0);
            let blink = frame(PlayerAnim::IdleBlink, facing, 0);
            let look0 = frame(PlayerAnim::IdleLook, facing, 0);
            let look1 = frame(PlayerAnim::IdleLook, facing, 1);
            assert_eq!(blue_pixels(&idle), n_eyes, "{facing:?} idle must show {n_eyes} blue eye(s)");
            assert_eq!(blue_pixels(&blink), 0, "{facing:?} blink must clear the eye pixels");
            assert_eq!(blue_pixels(&look0), n_eyes, "{facing:?} glance keeps the eye count");
            assert_eq!(blue_pixels(&look1), n_eyes, "{facing:?} glance keeps the eye count");
            assert_ne!(look0.pixels, look1.pixels, "{facing:?} glance frames must differ");
            for (name, edited) in [("blink", &blink), ("look0", &look0), ("look1", &look1)] {
                let mut diffs = 0;
                for (i, (a, b)) in idle
                    .pixels
                    .chunks_exact(4)
                    .zip(edited.pixels.chunks_exact(4))
                    .enumerate()
                {
                    if a != b {
                        diffs += 1;
                        let x = (i as u32 % idle.width) as i32;
                        let y = (i as u32 / idle.width) as i32;
                        assert_eq!(y, 9, "{facing:?} {name}: edit touched row {y} (only eye row 9)");
                        let lo = xs[0] - 1;
                        let hi = xs[n_eyes - 1] + 1;
                        assert!(lo <= x && x <= hi, "{facing:?} {name}: edit touched x={x} outside {lo}..={hi}");
                    }
                }
                assert!(diffs >= n_eyes && diffs <= n_eyes * 2, "{facing:?} {name} changed {diffs} px");
            }
            // Exact eye positions before and after the glance shift, and after blink.
            for &x in &xs[..n_eyes] {
                assert_eq!(px_at(&idle, x, 9), EYE_BLUE, "{facing:?} open eye at x={x}");
                assert_eq!(px_at(&blink, x, 9), SKIN, "{facing:?} blink clears x={x}");
                assert_eq!(px_at(&look0, x - 1, 9), EYE_BLUE, "{facing:?} look0 at x={}", x - 1);
                assert_eq!(px_at(&look1, x + 1, 9), EYE_BLUE, "{facing:?} look1 at x={}", x + 1);
            }
        }
        // Left-facing mirrors of the native views: eye counts and blink clearing mirror too.
        for (facing, n_eyes) in [(Dir8::Left, 1), (Dir8::DownLeft, 1)] {
            let idle = frame(PlayerAnim::Idle, facing, 0);
            let blink = frame(PlayerAnim::IdleBlink, facing, 0);
            let look = frame(PlayerAnim::IdleLook, facing, 0);
            assert_eq!(blue_pixels(&idle), n_eyes, "{facing:?} idle");
            assert_eq!(blue_pixels(&blink), 0, "{facing:?} blink");
            assert_eq!(blue_pixels(&look), n_eyes, "{facing:?} glance");
        }
        let left = frame(PlayerAnim::IdleLook, Dir8::Left, 0);
        assert_eq!(px_at(&left, 9, 9), EYE_BLUE);
        let down_left_idle = frame(PlayerAnim::Idle, Dir8::DownLeft, 0);
        assert_eq!(px_at(&down_left_idle, 8, 9), EYE_BLUE, "DownLeft near eye is mirrored");
        assert_eq!(px_at(&down_left_idle, 10, 10), SHADE, "DownLeft cheek shadow mirrored");
        let down_left = frame(PlayerAnim::IdleLook, Dir8::DownLeft, 0);
        // Mirrors DownRight's look0 (near eye 11 → 10) → x = 19 − 10 = 9.
        assert_eq!(px_at(&down_left, 9, 9), EYE_BLUE);
        let down_left_blink = frame(PlayerAnim::IdleBlink, Dir8::DownLeft, 0);
        assert_eq!(px_at(&down_left_blink, 8, 9), SKIN);
        // Back views have no visible eyes; the runtime skips blink/look there (asserted in
        // smooth_terrain::anim). Their clips still vary via the pack's Idle frames 1..3.
        for facing in [Dir8::Up, Dir8::UpLeft, Dir8::UpRight] {
            let idle = frame(PlayerAnim::Idle, facing, 0);
            assert_eq!(blue_pixels(&idle), 0, "{facing:?} has no eyes");
            assert_ne!(frame(PlayerAnim::IdleBlink, facing, 0).pixels, idle.pixels);
            assert_ne!(frame(PlayerAnim::IdleLook, facing, 0).pixels, idle.pixels);
            assert_ne!(
                frame(PlayerAnim::IdleLook, facing, 0).pixels,
                frame(PlayerAnim::IdleLook, facing, 1).pixels
            );
        }
    }

    #[test]
    fn dir8_from_vec_maps_eight_sectors() {
        assert_eq!(Dir8::from_vec(1.0, 0.0), Some(Dir8::Right));
        assert_eq!(Dir8::from_vec(1.0, 1.0), Some(Dir8::DownRight));
        assert_eq!(Dir8::from_vec(0.0, 1.0), Some(Dir8::Down));
        assert_eq!(Dir8::from_vec(-1.0, 1.0), Some(Dir8::DownLeft));
        assert_eq!(Dir8::from_vec(-1.0, 0.0), Some(Dir8::Left));
        assert_eq!(Dir8::from_vec(-1.0, -1.0), Some(Dir8::UpLeft));
        assert_eq!(Dir8::from_vec(0.0, -1.0), Some(Dir8::Up));
        assert_eq!(Dir8::from_vec(1.0, -1.0), Some(Dir8::UpRight));
        assert_eq!(Dir8::from_vec(0.0, 0.0), None);
        assert_eq!(Dir8::from_vec(f32::NAN, 1.0), None);
        // Sector boundaries sit at 22.5° from a cardinal.
        assert_eq!(Dir8::from_vec(10.0, 3.9), Some(Dir8::Right));
        assert_eq!(Dir8::from_vec(10.0, 4.2), Some(Dir8::DownRight));
        assert_eq!(Dir8::from_vec(10.0, -4.2), Some(Dir8::UpRight));
        // Zero-vector and magnitude scaling behave.
        assert_eq!(Dir8::from_vec(0.0, -0.01), Some(Dir8::Up));
    }

    #[test]
    fn walk_and_run_use_all_six_pack_frames() {
        for facing in Dir8::ALL {
            let mut walk_seen = std::collections::HashSet::new();
            let mut run_seen = std::collections::HashSet::new();
            for f in 0..6 {
                walk_seen.insert(frame(PlayerAnim::Walk, facing, f).pixels.clone());
                run_seen.insert(frame(PlayerAnim::Run, facing, f).pixels.clone());
            }
            assert_eq!(walk_seen.len(), 6, "Walk {facing:?} must show 6 distinct pack frames");
            assert_eq!(run_seen.len(), 6, "Run {facing:?} must show 6 distinct pack frames");
            assert_eq!(
                frame(PlayerAnim::Walk, facing, 6).pixels,
                frame(PlayerAnim::Walk, facing, 0).pixels
            );
            assert_eq!(
                frame(PlayerAnim::Run, facing, 7).pixels,
                frame(PlayerAnim::Run, facing, 1).pixels
            );
        }
    }

    #[test]
    fn shadow_frames_have_documented_sizes_and_soft_alpha_only_in_bands() {
        let sizes = [(18, 6), (14, 5), (10, 4)];
        for (level, &(w, h)) in sizes.iter().enumerate() {
            let s = shadow_frame(level as u8);
            assert_eq!((s.width, s.height), (w, h));
            assert_eq!(s.pixels.len(), (w * h * 4) as usize);
            let mut saw_alpha = [false; 256];
            for p in pixels(&s) {
                if p[3] != 0 {
                    assert_eq!([p[0], p[1], p[2]], [12, 18, 28]);
                    assert!([44u8, 76, 104].contains(&p[3]), "shadow alpha {}", p[3]);
                    saw_alpha[p[3] as usize] = true;
                }
            }
            assert!(saw_alpha[104] && saw_alpha[76] && saw_alpha[44], "three shadow bands");
            if level > 0 {
                assert!(w < sizes[level - 1].0 && h < sizes[level - 1].1);
            }
        }
        let ground_px = pixels(&shadow_frame(0)).filter(|p| p[3] != 0).count();
        let high_px = pixels(&shadow_frame(2)).filter(|p| p[3] != 0).count();
        assert!(high_px * 2 < ground_px);
        assert_eq!((shadow_frame(9).width, shadow_frame(9).height), (10, 4));
    }

    #[test]
    fn legacy_frame_wraps_to_idle_and_walk() {
        for facing in Facing::ALL {
            let dir = match facing {
                Facing::Down => Dir8::Down,
                Facing::Up => Dir8::Up,
                Facing::Left => Dir8::Left,
                Facing::Right => Dir8::Right,
            };
            let f0 = legacy_frame(facing, 0);
            let f1 = legacy_frame(facing, 1);
            let f2 = legacy_frame(facing, 2);
            assert_eq!(f0.pixels, frame(PlayerAnim::Idle, dir, 0).pixels);
            assert_eq!(f1.pixels, frame(PlayerAnim::Walk, dir, 2).pixels);
            assert_eq!(f0.pixels, f2.pixels);
            assert_ne!(f0.pixels, f1.pixels);
        }
    }

    // ---- SwimIdle / Swim (buoyant upright pack-part float) ------------------

    #[test]
    fn swim_clips_show_distinct_frames_all_eight_facings_and_no_land_frame_reuse() {
        for anim in [PlayerAnim::SwimIdle, PlayerAnim::Swim] {
            for facing in Dir8::ALL {
                let mut seen = std::collections::HashSet::new();
                for f in 0..anim.frame_count() {
                    seen.insert(frame(anim, facing, f).pixels.clone());
                }
                assert_eq!(
                    seen.len(),
                    anim.frame_count(),
                    "{} {facing:?} must show all {} distinct frames",
                    anim.name(),
                    anim.frame_count()
                );
            }
            for f in 0..anim.frame_count() {
                for (i, a) in Dir8::ALL.iter().enumerate() {
                    for b in &Dir8::ALL[i + 1..] {
                        assert_ne!(
                            frame(anim, *a, f).pixels,
                            frame(anim, *b, f).pixels,
                            "{} frame {f}: {a:?} and {b:?} must differ",
                            anim.name()
                        );
                    }
                }
            }
            for facing in Dir8::ALL {
                for f in 0..anim.frame_count() {
                    let pixels = frame(anim, facing, f).pixels;
                    for other in PlayerAnim::ALL {
                        if other == anim {
                            continue;
                        }
                        for g in 0..other.frame_count() {
                            assert_ne!(
                                pixels,
                                frame(other, facing, g).pixels,
                                "{} {facing:?} frame {f} duplicates {} frame {g}",
                                anim.name(),
                                other.name()
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn swim_frames_are_one_attached_silhouette() {
        // Upright pack-part composites must stay one 4-connected opaque silhouette.
        for anim in [PlayerAnim::SwimIdle, PlayerAnim::Swim] {
            for facing in Dir8::ALL {
                for f in 0..anim.frame_count() {
                    let comps = opaque_components(&frame(anim, facing, f));
                    assert_eq!(
                        comps,
                        1,
                        "{} {facing:?} frame {f} has {comps} disconnected pieces",
                        anim.name()
                    );
                }
            }
        }
    }

    #[test]
    fn swim_frames_use_pack_palette_and_buoyant_bob() {
        // Only the six pack colours; full upright silhouette inside the 20×32 cell with a
        // visible 2-px surface bob (head/shoulders drop 1–2 rows on peak-sink frames).
        for anim in [PlayerAnim::SwimIdle, PlayerAnim::Swim] {
            for facing in Dir8::ALL {
                for f in 0..anim.frame_count() {
                    let img = frame(anim, facing, f);
                    for p in pixels(&img).filter(|p| p[3] != 0) {
                        assert_eq!(p[3], 255);
                        assert!(
                            matches!(
                                p,
                                [32, 32, 32, 255]
                                    | [217, 160, 102, 255]
                                    | [162, 101, 67, 255]
                                    | [251, 207, 160, 255]
                                    | [118, 61, 43, 255]
                                    | [33, 129, 178, 255]
                            ),
                            "{} {facing:?} frame {f}: foreign colour {p:?}",
                            anim.name()
                        );
                    }
                    let (x0, x1, y0, y1) = content_bounds(&img);
                    let w = x1 - x0 + 1;
                    let h = y1 - y0 + 1;
                    assert!(
                        (29..=31).contains(&y1),
                        "{} {facing:?} frame {f}: bottom row {y1} drifted out of water slice",
                        anim.name()
                    );
                    assert!(
                        (2..=7).contains(&y0),
                        "{} {facing:?} frame {f}: upright head top row {y0} out of range",
                        anim.name()
                    );
                    assert!(
                        w >= 9 && h >= 23,
                        "{} {facing:?} frame {f}: upright pack silhouette expected ({w}x{h})",
                        anim.name()
                    );
                }
            }
        }
        // Buoyancy bob check: peak-sink frame 2 (`bob_hi = 4`, +2 px at 20×32) sits lower
        // at its crown than frame 0 (`bob_hi = 0`) across every facing.
        for anim in [PlayerAnim::SwimIdle, PlayerAnim::Swim] {
            for facing in Dir8::ALL {
                let (_, _, top0, _) = content_bounds(&frame(anim, facing, 0));
                let (_, _, top2, _) = content_bounds(&frame(anim, facing, 2));
                assert!(
                    top2 >= top0 + 1,
                    "{} {facing:?}: frame 2 crown ({top2}) should bob below frame 0 ({top0})",
                    anim.name()
                );
            }
        }
    }

    #[test]
    fn swim_frames_keep_pack_eyes_per_view() {
        for anim in [PlayerAnim::SwimIdle, PlayerAnim::Swim] {
            for f in 0..anim.frame_count() {
                assert_eq!(
                    blue_pixels(&frame(anim, Dir8::Down, f)),
                    2,
                    "{} Down frame {f}",
                    anim.name()
                );
                assert_eq!(
                    blue_pixels(&frame(anim, Dir8::Right, f)),
                    1,
                    "{} Right frame {f}",
                    anim.name()
                );
                assert_eq!(
                    blue_pixels(&frame(anim, Dir8::Left, f)),
                    1,
                    "{} Left frame {f}",
                    anim.name()
                );
                assert_eq!(
                    blue_pixels(&frame(anim, Dir8::DownRight, f)),
                    1,
                    "{} DownRight frame {f}: turned 3/4 face",
                    anim.name()
                );
                assert_eq!(
                    blue_pixels(&frame(anim, Dir8::DownLeft, f)),
                    1,
                    "{} DownLeft frame {f}: turned 3/4 face",
                    anim.name()
                );
                for facing in [Dir8::Up, Dir8::UpLeft, Dir8::UpRight] {
                    assert_eq!(
                        blue_pixels(&frame(anim, facing, f)),
                        0,
                        "{} {facing:?} frame {f}: back view shows no eyes",
                        anim.name()
                    );
                }
            }
        }
    }

    #[test]
    fn clip_metadata_and_pack_totals_are_consistent() {
        let mut indexes = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for anim in PlayerAnim::ALL {
            assert!((1..=6).contains(&anim.frame_count()));
            indexes.insert(anim.index());
            names.insert(anim.name());
            assert_eq!(clip_names()[anim.index()].1, anim);
            for f in 0..anim.frame_count() {
                let _ = compose_clip(anim, NativeView::Down, f);
                let _ = compose_clip(anim, NativeView::DownRight, f);
            }
        }
        assert_eq!(indexes.len(), PlayerAnim::ALL.len());
        assert_eq!(names.len(), PlayerAnim::ALL.len());
        assert_eq!(indexes.len(), 13);
        // 13 clips, 39 frames per facing, 312 total across 8 facings.
        let total: usize = PlayerAnim::ALL.iter().map(|a| a.frame_count()).sum();
        assert_eq!(total, 39);
        assert_eq!(total * Dir8::ALL.len(), 312);
        assert_eq!(PLAYER_W, 20);
        assert_eq!(PLAYER_H, 32);
        // Base pack sheets carry the authored frame counts for every native recipe.
        assert_eq!(base_frames(BaseAnim::Idle, NativeView::Down).len(), 4);
        assert_eq!(base_frames(BaseAnim::Walk, NativeView::Right).len(), 6);
        assert_eq!(base_frames(BaseAnim::Run, NativeView::Up).len(), 6);
        assert_eq!(base_frames(BaseAnim::Run, NativeView::DownRight).len(), 6);
        assert_eq!(base_frames(BaseAnim::Walk, NativeView::UpRight).len(), 6);
    }
}
