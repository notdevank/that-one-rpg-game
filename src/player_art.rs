//! 8-direction base-mannequin hero sprite set.
//!
//! The production sheets in `assets/hero/` are embedded at compile time:
//! `hero_{idle,walk,run,jump,float}_8dir.png`. Each sheet is a grid of native
//! 20×32 cells: eight direction rows (S, SE, E, NE, N, NW, W, SW — mapped onto
//! [`Dir8`] below) and 4/6/6/8/8 playback columns for idle/walk/run/jump/float.
//!
//! Every cell is already authored at 20×32 with binary alpha and the locked
//! 10-colour palette, so [`frame`] slices the requested cell directly with no
//! resampling. The left-facing rows are exact per-cell mirrors of the right-facing
//! rows; the right-side extraction/pose pipeline lives in `pixel_chars/hero/tools/`.
//!
//! ## Runtime clip mapping
//! * `Idle`, `Walk`, `Run` come straight from their sheets (4 / 6 / 6 frames).
//! * `JumpTakeoff` (frames 0–1), `JumpRise` (2), `JumpApex` (3), `JumpFall` (4–5) and
//!   `Land` (6–7) are the eight phases of the hand-posed jump sheet; `Land[1]` is the
//!   exact idle frame so landing recovers cleanly.
//! * `SwimIdle` (4) and `Swim` (6) are sampled from the 8-frame head+shoulders float
//!   loop. Float cells keep only rows 0–15 (row 15 is the waterline; rows 16–31 are
//!   transparent, so no legs or water are baked in).
//! * `IdleBlink` is a 1-frame closed-eye edit of idle frame 0; `IdleLook` samples idle
//!   frames 1/3; `Turn` samples walk frames 1/4 as a quick two-frame pivot.
//!
//! ## Shadows
//! Contact shadows use soft alpha and are drawn separately (`shadow_frame`); character
//! pixels themselves are strictly binary alpha (0 or 255).
//!
//! Source art: Gemini-generated 8-direction base-mannequin board supplied by the project
//! owner, deterministically extracted to 20×32, plus hand-posed jump and derived float
//! (see `assets/hero/README.md` and `pixel_chars/hero/STATUS.md`).

use std::sync::OnceLock;

use crate::terrain::art::{Facing, SpriteImage};

pub const PLAYER_W: u32 = 20;
pub const PLAYER_H: u32 = 32;

/// Number of visible rows in a Float cell: rows 0..15 (head + shoulders), row 15 being
/// the waterline. The runtime crops the float sprite to this height so row 15 sits on
/// the water surface; rows 16..31 of the source cells are transparent.
pub const FLOAT_VISIBLE_ROWS: u32 = 16;

// Palette colours used for the single 1-frame IdleBlink eye close (the sheets' locked
// palette plus the local fill candidates). RGB only; alpha is preserved.
const OUTLINE: [u8; 3] = [43, 25, 24];
const DEEP: [u8; 3] = [90, 53, 40];

type Rgba = [u8; 4];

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

/// Eight-way facing for the explorer.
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

/// Sheet row for a facing. The hero sheets store rows in the source board order
/// S, SE, E, NE, N, NW, W, SW; `Dir8` is ordered clockwise from Down (S).
const fn sheet_row(facing: Dir8) -> usize {
    match facing {
        Dir8::Down => 0,      // S
        Dir8::DownRight => 1, // SE
        Dir8::Right => 2,     // E
        Dir8::UpRight => 3,   // NE
        Dir8::Up => 4,        // N
        Dir8::UpLeft => 5,    // NW
        Dir8::Left => 6,      // W
        Dir8::DownLeft => 7,  // SW
    }
}

// ============================================================================
// EMBEDDED 8-DIRECTION SHEETS
// ============================================================================

#[derive(Clone, Copy)]
enum SheetId {
    Idle,
    Walk,
    Run,
    Jump,
    Float,
}

impl SheetId {
    fn bytes(self) -> &'static [u8] {
        match self {
            SheetId::Idle => include_bytes!("../assets/hero/hero_idle_8dir.png"),
            SheetId::Walk => include_bytes!("../assets/hero/hero_walk_8dir.png"),
            SheetId::Run => include_bytes!("../assets/hero/hero_run_8dir.png"),
            SheetId::Jump => include_bytes!("../assets/hero/hero_jump_8dir.png"),
            SheetId::Float => include_bytes!("../assets/hero/hero_float_8dir.png"),
        }
    }

    fn frames(self) -> usize {
        match self {
            SheetId::Idle => 4,
            SheetId::Walk | SheetId::Run => 6,
            SheetId::Jump | SheetId::Float => 8,
        }
    }
}

struct Sheet {
    frames: usize,
    pixels: Vec<u8>,
}

impl Sheet {
    fn load(id: SheetId) -> Self {
        let img = decode_png(id.bytes());
        let frames = id.frames();
        assert_eq!(
            img.dimensions(),
            (PLAYER_W * frames as u32, PLAYER_H * 8),
            "hero sheet {:?} has unexpected dimensions",
            id as u8
        );
        Self {
            frames,
            pixels: img.into_raw(),
        }
    }

    fn cell(&self, facing: Dir8, column: usize) -> SpriteImage {
        let row = sheet_row(facing);
        let col = column % self.frames;
        let w = PLAYER_W as usize;
        let h = PLAYER_H as usize;
        let row_stride = self.frames * w * 4;
        let stride = w * 4;
        let mut pixels = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            let off = (row * h + y) * row_stride + col * stride;
            pixels.extend_from_slice(&self.pixels[off..off + stride]);
        }
        SpriteImage {
            width: PLAYER_W,
            height: PLAYER_H,
            pixels,
            base_offset_y: 0,
        }
    }
}

fn decode_png(bytes: &'static [u8]) -> image::RgbaImage {
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .expect("embedded hero sheet must be a valid PNG")
        .to_rgba8()
}

fn sheets() -> &'static [Sheet; 5] {
    static SHEETS: OnceLock<[Sheet; 5]> = OnceLock::new();
    SHEETS.get_or_init(|| {
        [
            Sheet::load(SheetId::Idle),
            Sheet::load(SheetId::Walk),
            Sheet::load(SheetId::Run),
            Sheet::load(SheetId::Jump),
            Sheet::load(SheetId::Float),
        ]
    })
}

fn sheet(id: SheetId) -> &'static Sheet {
    &sheets()[id as usize]
}

fn base_cell(id: SheetId, facing: Dir8, column: usize) -> SpriteImage {
    sheet(id).cell(facing, column)
}

// ============================================================================
// SMALL FRAME EDITS (blink)
// ============================================================================

/// Close the visible eyes in a front/side idle frame by replacing the deep eye pixels in
/// the head band with neighbouring skin. Back views have no deep eye pixels, so they pass
/// through unchanged.
fn close_eyes(img: &mut SpriteImage) {
    let w = img.width as usize;
    let pixel = |img: &SpriteImage, x: usize, y: usize| -> Rgba {
        let i = (y * w + x) * 4;
        [img.pixels[i], img.pixels[i + 1], img.pixels[i + 2], img.pixels[i + 3]]
    };
    let mut edits: Vec<(usize, usize, Rgba)> = Vec::new();
    for y in 3..=11usize {
        for x in 0..w {
            let p = pixel(img, x, y);
            if p[3] == 255 && p[..3] == DEEP {
                // Fill with the closest non-outline, non-deep neighbour (skin tone).
                let mut fill = [229, 176, 138, 255];
                'search: for (dx, dy) in [
                    (0i32, -1i32),
                    (-1, 0),
                    (1, 0),
                    (0, 1),
                    (-2, 0),
                    (2, 0),
                ] {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= img.width as i32 || ny >= img.height as i32 {
                        continue;
                    }
                    let q = pixel(img, nx as usize, ny as usize);
                    if q[3] == 255 && q[..3] != OUTLINE && q[..3] != DEEP {
                        fill = q;
                        break 'search;
                    }
                }
                edits.push((x, y, fill));
            }
        }
    }
    for (x, y, fill) in edits {
        let i = (y * w + x) * 4;
        img.pixels[i..i + 4].copy_from_slice(&fill);
    }
}

// ============================================================================
// PUBLIC FRAME API
// ============================================================================

/// One 20×32 hero frame, bottom-centre anchored. `frame_index` wraps modulo the clip's
/// frame count.
pub fn frame(anim: PlayerAnim, facing: Dir8, frame_index: usize) -> SpriteImage {
    let idx = frame_index % anim.frame_count();
    match anim {
        PlayerAnim::Idle => base_cell(SheetId::Idle, facing, idx),
        PlayerAnim::IdleBlink => {
            let mut f = base_cell(SheetId::Idle, facing, 0);
            close_eyes(&mut f);
            f
        }
        PlayerAnim::IdleLook => base_cell(SheetId::Idle, facing, [1, 3][idx % 2]),
        PlayerAnim::Walk => base_cell(SheetId::Walk, facing, idx),
        PlayerAnim::Run => base_cell(SheetId::Run, facing, idx),
        // No dedicated turn art: two walk passing poses read as a quick pivot while the
        // animator's Turn one-shot plays and the skid FX carries the slide.
        PlayerAnim::Turn => base_cell(SheetId::Walk, facing, [1, 4][idx % 2]),
        PlayerAnim::JumpTakeoff => base_cell(SheetId::Jump, facing, idx % 2), // phases 0,1
        PlayerAnim::JumpRise => base_cell(SheetId::Jump, facing, 2),         // phase 2
        PlayerAnim::JumpApex => base_cell(SheetId::Jump, facing, 3),         // phase 3
        PlayerAnim::JumpFall => base_cell(SheetId::Jump, facing, 4 + idx % 2), // phases 4,5
        PlayerAnim::Land => base_cell(SheetId::Jump, facing, 6 + idx % 2),   // phases 6,7
        // The float loop is 8 frames; sample it over the runtime's 4/6 frame counts.
        PlayerAnim::SwimIdle => base_cell(SheetId::Float, facing, [0, 2, 4, 6][idx % 4]),
        PlayerAnim::Swim => base_cell(SheetId::Float, facing, [0, 1, 2, 4, 5, 6][idx % 6]),
    }
}

/// Back-compat for the legacy 2-frame cell-terrain runtime + previews: frame 0 is the
/// resting idle, frame 1 is a mid-stride walk pose (Walk frame 2).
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

/// Contact shadows for the 20×32 hero: 0 = grounded (18×6), 1 = mid-air (14×5),
/// 2 = high air (10×4). Soft alpha bands 104/76/44 of `[12, 18, 28]` — the only soft
/// alpha in the player set.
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
// TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const PALETTE: [[u8; 3]; 10] = [
        [43, 25, 24],
        [90, 53, 40],
        [122, 78, 60],
        [145, 104, 84],
        [168, 121, 97],
        [190, 140, 109],
        [214, 161, 123],
        [229, 176, 138],
        [238, 189, 148],
        [246, 207, 170],
    ];

    fn opaque_count(img: &SpriteImage) -> usize {
        img.pixels.chunks_exact(4).filter(|p| p[3] != 0).count()
    }

    fn opaque_in_rows(img: &SpriteImage, rows: std::ops::Range<usize>) -> usize {
        let w = img.width as usize;
        rows.map(|y| img.pixels[y * w * 4..(y + 1) * w * 4].chunks_exact(4).filter(|p| p[3] != 0).count())
            .sum()
    }

    fn mirrored(mut img: SpriteImage) -> SpriteImage {
        let w = img.width as usize;
        let h = img.height as usize;
        for y in 0..h {
            for x in 0..w / 2 {
                for k in 0..4 {
                    let a = (y * w + x) * 4 + k;
                    let b = (y * w + (w - 1 - x)) * 4 + k;
                    img.pixels.swap(a, b);
                }
            }
        }
        img
    }

    #[test]
    fn every_frame_is_20x32_binary_palette_and_non_empty() {
        for anim in PlayerAnim::ALL {
            for facing in Dir8::ALL {
                for f in 0..anim.frame_count() {
                    let img = frame(anim, facing, f);
                    assert_eq!((img.width, img.height), (20, 32), "{} {facing:?} {f}", anim.name());
                    assert_eq!(img.pixels.len(), 20 * 32 * 4);
                    assert_eq!(img.base_offset_y, 0);
                    assert!(img.pixels.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255));
                    let opaque = opaque_count(&img);
                    assert!(
                        (40..=360).contains(&opaque),
                        "{} {facing:?} {f} opaque count {opaque}",
                        anim.name()
                    );
                    for p in img.pixels.chunks_exact(4).filter(|p| p[3] == 255) {
                        assert!(
                            PALETTE.iter().any(|c| *c == [p[0], p[1], p[2]]),
                            "{} {facing:?} {f}: off-palette pixel {:?}",
                            anim.name(),
                            [p[0], p[1], p[2]]
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn left_facings_mirror_right_facings() {
        for anim in [
            PlayerAnim::Idle,
            PlayerAnim::Walk,
            PlayerAnim::Run,
            PlayerAnim::JumpApex,
            PlayerAnim::Land,
            PlayerAnim::SwimIdle,
            PlayerAnim::Swim,
        ] {
            for f in 0..anim.frame_count() {
                let pairs = [
                    (Dir8::Right, Dir8::Left),
                    (Dir8::DownRight, Dir8::DownLeft),
                    (Dir8::UpRight, Dir8::UpLeft),
                ];
                for (right, left) in pairs {
                    let a = frame(anim, left, f);
                    let b = mirrored(frame(anim, right, f));
                    assert_eq!(a.pixels, b.pixels, "{} {left:?}/{right:?} frame {f}", anim.name());
                }
            }
        }
    }

    #[test]
    fn jump_phases_land_back_on_idle() {
        for facing in Dir8::ALL {
            let takeoff0 = frame(PlayerAnim::JumpTakeoff, facing, 0);
            let takeoff1 = frame(PlayerAnim::JumpTakeoff, facing, 1);
            assert_ne!(takeoff0.pixels, takeoff1.pixels);
            for anim in [
                PlayerAnim::JumpRise,
                PlayerAnim::JumpApex,
                PlayerAnim::JumpFall,
                PlayerAnim::Land,
            ] {
                assert!(opaque_count(&frame(anim, facing, 0)) > 40);
            }
            assert_eq!(
                frame(PlayerAnim::Land, facing, 1).pixels,
                frame(PlayerAnim::Idle, facing, 0).pixels,
                "Land[1] must be the idle frame for {facing:?}"
            );
        }
    }

    #[test]
    fn float_keeps_only_head_and_shoulders() {
        for facing in Dir8::ALL {
            for anim in [PlayerAnim::SwimIdle, PlayerAnim::Swim] {
                for f in 0..anim.frame_count() {
                    let img = frame(anim, facing, f);
                    assert_eq!(opaque_in_rows(&img, 16..32), 0, "{} {facing:?} {f}", anim.name());
                    assert_eq!(opaque_in_rows(&img, 0..1), 0, "top row clear");
                    assert!(opaque_in_rows(&img, 15..16) > 0, "waterline row 15 must have pixels");
                }
            }
        }
    }

    #[test]
    fn blink_closes_eyes_without_touching_back_views() {
        for facing in [Dir8::Down, Dir8::DownRight, Dir8::Right] {
            let open = frame(PlayerAnim::Idle, facing, 0);
            let blink = frame(PlayerAnim::IdleBlink, facing, 0);
            assert_ne!(open.pixels, blink.pixels, "front/side blink should edit eyes for {facing:?}");
            let deep_before = open
                .pixels
                .chunks_exact(4)
                .filter(|p| p[3] == 255 && p[..3] == DEEP)
                .count();
            let deep_after = blink
                .pixels
                .chunks_exact(4)
                .filter(|p| p[3] == 255 && p[..3] == DEEP)
                .count();
            assert!(deep_after < deep_before);
        }
        for facing in [Dir8::Up, Dir8::UpLeft, Dir8::UpRight] {
            assert_eq!(
                frame(PlayerAnim::IdleBlink, facing, 0).pixels,
                frame(PlayerAnim::Idle, facing, 0).pixels,
                "back-view blink should not alter art for {facing:?}"
            );
        }
    }

    #[test]
    fn legacy_wrapper_and_shadow_sizes() {
        assert_eq!(
            legacy_frame(Facing::Down, 0).pixels,
            frame(PlayerAnim::Idle, Dir8::Down, 0).pixels
        );
        assert_eq!(
            legacy_frame(Facing::Down, 1).pixels,
            frame(PlayerAnim::Walk, Dir8::Down, 2).pixels
        );
        for (level, (w, h)) in [(0u8, (18u32, 6u32)), (1, (14, 5)), (2, (10, 4))] {
            let s = shadow_frame(level);
            assert_eq!((s.width, s.height), (w, h));
        }
    }

    #[test]
    fn dir8_from_vec_covers_all_eight_sectors() {
        let cases = [
            (1.0, 0.0, Dir8::Right),
            (1.0, 1.0, Dir8::DownRight),
            (0.0, 1.0, Dir8::Down),
            (-1.0, 1.0, Dir8::DownLeft),
            (-1.0, 0.0, Dir8::Left),
            (-1.0, -1.0, Dir8::UpLeft),
            (0.0, -1.0, Dir8::Up),
            (1.0, -1.0, Dir8::UpRight),
        ];
        for (x, y, want) in cases {
            assert_eq!(Dir8::from_vec(x, y), Some(want));
        }
        assert_eq!(Dir8::from_vec(0.0, 0.0), None);
    }
}
