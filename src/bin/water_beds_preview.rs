//! Static preview / review kit for the procedural **water beds** crate
//! (`crates/water_beds`) — the visual review channel for the bed art (project rule: no
//! GUI playtests; the user reviews the PNGs and gives feedback after playing the game).
//!
//! ```text
//! cargo run --release --bin water_beds_preview -- [--out-dir <dir>] [--seed <u64>] [--scale <u32>]
//! ```
//!
//! Defaults: out-dir `target/water_beds_previews`, seed 7, scale 3.
//!
//! Outputs (all under `--out-dir`):
//! * `water_beds_sheet.png` (+ `water_beds_sheet_<scale>x.png`) — 4×4 contact sheet: title
//!   cell, 14 bed tiles (240×168 at the showroom depth 0.26), legend cell.
//! * `tiles/<slug>.png` (+ `_<scale>x`) — 256×256 full tiles at depth 0.26.
//! * `water_beds_depth_strips.png` (+ `_<scale>x`) — 14 rows of 432×21 strips whose depth
//!   ramps 0.0 → 0.9 left to right along world x.
//! * `water_beds_seeds.png` — 14 rows × columns for seeds 7 / 42 / 1337, 144×88 crops at
//!   depth 0.26 (same crop origin per kind, so only the world seed changes).
//! * `water_beds_chunks.png` (+ `_<scale>x`) — seam proof: a 512×512 world region painted
//!   as four independent 256×256 `paint_rect` chunks, one panel for Riverbed and one for
//!   Beach Shore. The composition is also checked pixel-for-pixel against a single
//!   `paint_rect` of the whole region and the mismatch count is printed.
//! * `dioramas/<slug>.png` (+ `_<scale>x`) — 480×270 in-water diorama per bed kind.
//! * `water_beds_dioramas.png` — 2×7 sheet of the 1× dioramas (flagships first).
//!
//! Rendering rules:
//! * Bytes are deterministic for a given seed/scale: no RNG state, no timestamps in the
//!   PNGs, no anti-aliasing, no smoothing. The only resampling is an integer
//!   nearest-neighbour upscale of whole 1× canvases for the `_<scale>x` siblings.
//! * Labels are drawn 1:1 on the 1× canvases with a hand-written 5×7 bitmap font
//!   ([`draw_text`]) and then upscaled with the rest of the canvas.
//! * The water tint in the dioramas is **preview-only**, computed right here in
//!   [`tint_pixel`]. The real game draws water with its own depth-aware shader; this tint
//!   only previews how a depth-driven reveal will sit over the bed, and its strength is
//!   capped (see [`tint_pixel`]) so the bed art stays readable through it.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use water_beds::{BedKind, paint_rect};

// ============================================================================
// Preview chrome palette (RGBA, opaque, 1× sheet pixels)
// ============================================================================

/// Dark neutral ink behind every sheet.
const INK: [u8; 4] = [20, 23, 27, 255];
/// Warm cream for primary labels.
const CREAM: [u8; 4] = [236, 226, 202, 255];
/// Dimmer warm grey for secondary labels (water body, explanatory notes).
const CREAM_DIM: [u8; 4] = [152, 144, 128, 255];
/// Muted teal accent (rules, headers, captions).
const TEAL: [u8; 4] = [86, 150, 146, 255];
/// Thin border ring drawn around every tile, strip and diorama.
const BORDER: [u8; 4] = [66, 74, 80, 255];

/// Showroom depth of every bed-only sample (contact sheet, full tiles, seeds, chunks).
const SAMPLE_DEPTH: f32 = 0.26;

// ============================================================================
// CLI
// ============================================================================

const DEFAULT_OUT_DIR: &str = "target/water_beds_previews";
const DEFAULT_SEED: u64 = 7;
const DEFAULT_SCALE: u32 = 3;
/// Upper bound for `--scale` so a typo cannot ask for a gigapixel sheet.
const MAX_SCALE: u32 = 8;

struct Opts {
    out_dir: String,
    seed: u64,
    scale: u32,
}

fn usage() -> String {
    format!(
        "water_beds_preview — static review kit for the procedural water-beds library.\n\
         No GUI: the PNGs are the review channel (the user plays the game afterwards).\n\
         \n\
         usage: water_beds_preview [--out-dir <dir>] [--seed <u64>] [--scale <u32>]\n\
         \x20      water_beds_preview -h | --help\n\
         \n\
         options:\n\
         \x20 --out-dir <dir>  output directory (default: {DEFAULT_OUT_DIR})\n\
         \x20 --seed <u64>     world seed (default: {DEFAULT_SEED})\n\
         \x20 --scale <u32>    integer nearest-neighbour upscale for the _<scale>x PNGs\n\
         \x20                  (default: {DEFAULT_SCALE}, allowed 1..={MAX_SCALE}; 1 skips the duplicates)\n\
         \n\
         writes (under --out-dir):\n\
         \x20 water_beds_sheet.png (+ _<scale>x)    4x4 contact sheet: title, 14 bed tiles\n\
         \x20                                       (240x168 at depth 0.26), legend\n\
         \x20 tiles/<slug>.png (+ _<scale>x)        256x256 full bed tiles at depth 0.26\n\
         \x20 water_beds_depth_strips.png (+ ...)   14 rows of 432x21 strips, depth 0.0 -> 0.9\n\
         \x20 water_beds_seeds.png                 14 rows x seeds 7, 42, 1337, 144x88 crops\n\
         \x20 water_beds_chunks.png (+ _<scale>x)   seam proof: 512x512 painted as 4 chunks\n\
         \x20                                       (Riverbed and Beach Shore panels)\n\
         \x20 dioramas/<slug>.png (+ _<scale>x)    480x270 in-water diorama per bed kind\n\
         \x20 water_beds_dioramas.png              2x7 sheet of the 1x dioramas\n\
         \n\
         The water tint in the dioramas is preview-only and computed in this binary; the\n\
         game draws water with its own depth-aware shader. Labels use a hand-written 5x7\n\
         pixel font drawn 1:1; the _<scale>x files are exact nearest-neighbour upscales.\n"
    )
}

fn parse_args() -> Result<Opts, String> {
    let mut opts = Opts {
        out_dir: DEFAULT_OUT_DIR.to_string(),
        seed: DEFAULT_SEED,
        scale: DEFAULT_SCALE,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-dir" => {
                i += 1;
                opts.out_dir = args
                    .get(i)
                    .ok_or("missing value for --out-dir")?
                    .clone();
            }
            "--seed" => {
                i += 1;
                let v = args.get(i).ok_or("missing value for --seed")?;
                opts.seed = v
                    .parse()
                    .map_err(|_| format!("bad --seed value {v:?} (expected an unsigned 64-bit integer)"))?;
            }
            "--scale" => {
                i += 1;
                let v = args.get(i).ok_or("missing value for --scale")?;
                opts.scale = v
                    .parse()
                    .map_err(|_| format!("bad --scale value {v:?} (expected an integer)"))?;
            }
            "-h" | "--help" => {
                print!("{}", usage());
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other:?} (try --help)")),
        }
        i += 1;
    }
    if !(1..=MAX_SCALE).contains(&opts.scale) {
        return Err(format!(
            "--scale must be in 1..={MAX_SCALE} (got {})",
            opts.scale
        ));
    }
    if opts.out_dir.is_empty() {
        return Err("--out-dir must not be empty".to_string());
    }
    Ok(opts)
}

fn main() {
    if let Err(err) = run() {
        eprintln!("water_beds_preview: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let opts = parse_args()?;
    let run_start = Instant::now();
    fs::create_dir_all(&opts.out_dir)
        .map_err(|e| format!("creating out-dir {}: {e}", opts.out_dir))?;

    println!(
        "water_beds_preview · seed {} · scale {} · out-dir {}",
        opts.seed, opts.scale, opts.out_dir
    );
    if opts.scale == 1 {
        println!("note: --scale 1 writes only the 1x files (the _1x siblings would be identical copies)");
    }
    let mut out = Output::new(&opts.out_dir, opts.scale);

    // --- in-water dioramas (the heart of the review) -------------------------
    println!(
        "\n[dioramas] {} in-water 480x270 frames with the preview-only water tint",
        BedKind::COUNT
    );
    let mut frames: Vec<Vec<u8>> = vec![Vec::new(); BedKind::COUNT];
    let mut timings: Vec<(BedKind, FrameTiming)> = Vec::with_capacity(BedKind::COUNT);
    for kind in BedKind::ALL {
        let (px, timing) = render_diorama(opts.seed, kind);
        let canvas = Canvas {
            w: FRAME_W,
            h: FRAME_H,
            px,
        };
        out.save_with_scale(&format!("dioramas/{}.png", kind.slug()), &canvas)?;
        frames[kind.index()] = canvas.px;
        timings.push((kind, timing));
    }
    print_frame_timing(&timings);
    let diorama_sheet = build_diorama_sheet(&frames, opts.seed);
    out.save("water_beds_dioramas.png", &diorama_sheet)?;

    // --- contact sheet -------------------------------------------------------
    println!(
        "\n[contact sheet] 4x4: title, 14 bed tiles (240x168 at depth {SAMPLE_DEPTH:.2}), legend"
    );
    let contact_sheet = build_contact_sheet(opts.seed);
    out.save_with_scale("water_beds_sheet.png", &contact_sheet)?;

    // --- full tiles ----------------------------------------------------------
    println!(
        "\n[tiles] {} full 256x256 beds at depth {SAMPLE_DEPTH:.2}",
        BedKind::COUNT
    );
    for kind in BedKind::ALL {
        let (x0, y0) = tile_origin(kind);
        let px = paint_rect(opts.seed, kind, x0, y0, TILE_FULL, TILE_FULL, |_, _| {
            SAMPLE_DEPTH
        });
        let canvas = Canvas {
            w: TILE_FULL,
            h: TILE_FULL,
            px,
        };
        out.save_with_scale(&format!("tiles/{}.png", kind.slug()), &canvas)?;
    }

    // --- depth strips --------------------------------------------------------
    println!(
        "\n[depth strips] {} rows of {STRIP_W}x{STRIP_H}, depth 0.0 -> 0.9 left to right",
        BedKind::COUNT
    );
    let strips = build_depth_strips(opts.seed);
    out.save_with_scale("water_beds_depth_strips.png", &strips)?;

    // --- seed variety --------------------------------------------------------
    println!(
        "\n[seed variety] {} rows x seeds {} / {} / {}, {SEED_CELL_W}x{SEED_CELL_H} crops at depth {SAMPLE_DEPTH:.2}",
        BedKind::COUNT, SEED_SHEET_SEEDS[0], SEED_SHEET_SEEDS[1], SEED_SHEET_SEEDS[2]
    );
    let seeds_sheet = build_seed_sheet();
    out.save("water_beds_seeds.png", &seeds_sheet)?;

    // --- seam proof ----------------------------------------------------------
    println!(
        "\n[seam proof] 2 panels of {CHUNK_PANEL}x{CHUNK_PANEL} painted as four independent {CHUNK}x{CHUNK} paint_rect calls"
    );
    let (chunk_sheet, seam_checks) = build_chunk_sheet(opts.seed);
    out.save_with_scale("water_beds_chunks.png", &chunk_sheet)?;
    for check in &seam_checks {
        println!(
            "  seam check {}: {} of {} pixels differ from a single {CHUNK_PANEL}x{CHUNK_PANEL} paint_rect call",
            check.kind.slug(),
            check.mismatches,
            CHUNK_PANEL * CHUNK_PANEL
        );
    }
    if let Some(bad) = seam_checks.iter().find(|c| c.mismatches > 0) {
        return Err(format!(
            "seam check failed for {}: {} mismatching pixels — paint_rect is not world-anchored across chunk borders",
            bad.kind.slug(),
            bad.mismatches
        ));
    }

    // --- summary -------------------------------------------------------------
    let total_ms = run_start.elapsed().as_secs_f64() * 1e3;
    println!(
        "\n[done] wrote {} files, {:.1} KiB in {:.2} s ({:.0} ms) — seed {}, scale {}, out-dir {}",
        out.files,
        out.bytes as f64 / 1024.0,
        total_ms / 1000.0,
        total_ms,
        opts.seed,
        opts.scale,
        opts.out_dir
    );
    Ok(())
}

// ============================================================================
// Canvas
// ============================================================================

/// Opaque RGBA pixel canvas in row-major order. Every write is exact (no blending, no
/// filtering); the only way pixels get smoothed is if a caller resamples them, and the
/// only resampler in this file is the integer nearest-neighbour [`Canvas::upscaled`].
struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize, bg: [u8; 4]) -> Self {
        assert!(w > 0 && h > 0, "canvas must be non-empty");
        let mut px = vec![0u8; w * h * 4];
        for c in px.as_chunks_mut::<4>().0 {
            *c = bg;
        }
        Self { w, h, px }
    }

    /// Write one opaque pixel; out-of-bounds writes are ignored (clipping).
    #[inline]
    fn put(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let o = (y as usize * self.w + x as usize) * 4;
        self.px[o..o + 4].copy_from_slice(&c);
    }

    /// Solid axis-aligned rectangle; out-of-bounds parts are clipped.
    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w as i32);
        let y1 = (y + h).min(self.h as i32);
        for yy in y0..y1 {
            let row = yy as usize * self.w;
            for xx in x0..x1 {
                let o = (row + xx as usize) * 4;
                self.px[o..o + 4].copy_from_slice(&c);
            }
        }
    }

    /// 1px outline along the inside edge of the rectangle `(x, y, w, h)`.
    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, c);
        self.fill_rect(x, y + h - 1, w, 1, c);
        self.fill_rect(x, y, 1, h, c);
        self.fill_rect(x + w - 1, y, 1, h, c);
    }

    /// Blit an opaque RGBA buffer (`sw × sh`, row-major) 1:1 with its top-left at
    /// `(dx, dy)`. Out-of-bounds parts are clipped.
    fn blit(&mut self, dx: i32, dy: i32, src: &[u8], sw: usize, sh: usize) {
        for (row, line) in src.chunks_exact(sw * 4).take(sh).enumerate() {
            let ty = dy + row as i32;
            if ty < 0 || ty >= self.h as i32 {
                continue;
            }
            for (col, p) in line.as_chunks::<4>().0.iter().enumerate() {
                let tx = dx + col as i32;
                if tx < 0 || tx >= self.w as i32 {
                    continue;
                }
                let o = (ty as usize * self.w + tx as usize) * 4;
                self.px[o..o + 4].copy_from_slice(p);
            }
        }
    }

    /// Exact integer nearest-neighbour upscale of the whole canvas: every source pixel
    /// becomes an `s × s` block of identical pixels. No filtering, no anti-aliasing.
    fn upscaled(&self, s: u32) -> Canvas {
        let s = s.max(1) as usize;
        let (w, h) = (self.w * s, self.h * s);
        let mut px = vec![0u8; w * h * 4];
        for (row, line) in self.px.chunks_exact(self.w * 4).enumerate() {
            for (col, p) in line.as_chunks::<4>().0.iter().enumerate() {
                for sy in 0..s {
                    let base = ((row * s + sy) * w + col * s) * 4;
                    for sx in 0..s {
                        let o = base + sx * 4;
                        px[o..o + 4].copy_from_slice(p);
                    }
                }
            }
        }
        Canvas { w, h, px }
    }
}

/// Collects the files written under `out_dir`, prints each one (path, dimensions, size)
/// and keeps the totals for the closing summary.
struct Output {
    out_dir: PathBuf,
    scale: u32,
    files: usize,
    bytes: u64,
}

impl Output {
    fn new(out_dir: &str, scale: u32) -> Self {
        Self {
            out_dir: PathBuf::from(out_dir),
            scale,
            files: 0,
            bytes: 0,
        }
    }

    fn save(&mut self, rel: &str, canvas: &Canvas) -> Result<(), String> {
        let path = self.out_dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
        }
        let img = image::RgbaImage::from_raw(canvas.w as u32, canvas.h as u32, canvas.px.clone())
            .ok_or_else(|| format!("internal: bad RGBA buffer for {rel}"))?;
        img.save(&path)
            .map_err(|e| format!("saving {}: {e}", path.display()))?;
        let bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        println!(
            "  wrote {} ({}x{}, {:.1} KiB)",
            path.display(),
            canvas.w,
            canvas.h,
            bytes as f64 / 1024.0
        );
        self.files += 1;
        self.bytes += bytes;
        Ok(())
    }

    /// Save the 1× canvas at `rel` and, when `--scale` > 1, its nearest-upscaled sibling
    /// `<stem>_<scale>x.png` in the same directory.
    fn save_with_scale(&mut self, rel: &str, canvas: &Canvas) -> Result<(), String> {
        self.save(rel, canvas)?;
        if self.scale > 1 {
            let up = canvas.upscaled(self.scale);
            self.save(&scaled_sibling(rel, self.scale), &up)?;
        }
        Ok(())
    }
}

/// `"sheet.png"` → `"sheet_3x.png"`; names without `.png` get the suffix appended.
fn scaled_sibling(rel: &str, scale: u32) -> String {
    match rel.strip_suffix(".png") {
        Some(stem) => format!("{stem}_{scale}x.png"),
        None => format!("{rel}_{scale}x"),
    }
}

// ============================================================================
// Hand-written 5×7 pixel font + text drawing (always 1:1 on the 1× canvas)
// ============================================================================

const GLYPH_W: i32 = 5;
const GLYPH_H: i32 = 7;
const TRACKING: i32 = 1;
const ADVANCE: i32 = GLYPH_W + TRACKING;

const BLANK_GLYPH: [u8; 7] = [0; 7];
/// Rendered for any character the font does not know (should never appear on a sheet).
const FALLBACK_GLYPH: [u8; 7] = [
    0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100,
];

/// 5×7 glyph lookup, uppercase. Rows run top → bottom; bit 4 (`0b10000`) of a row is its
/// leftmost pixel. Covers A–Z, 0–9, space, `·`, `/`, `-`, `+`, `.`, `:` and, beyond the
/// required set, the few extras the labels need (`→`, `=`, `,`, `(`, `)`, `?`).
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b01010],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        ' ' => BLANK_GLYPH,
        '·' => [0b00000, 0b00000, 0b00000, 0b00100, 0b00000, 0b00000, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100],
        ':' => [0b00000, 0b00100, 0b00000, 0b00000, 0b00000, 0b00100, 0b00000],
        // Extras needed by the sheet legends.
        '→' => [0b00000, 0b00100, 0b00010, 0b11111, 0b00010, 0b00100, 0b00000],
        '=' => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b01000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        _ => FALLBACK_GLYPH,
    }
}

/// Width in pixels of `s` when drawn with [`draw_text`].
fn text_width(s: &str) -> i32 {
    let n = s.chars().count() as i32;
    if n == 0 { 0 } else { n * ADVANCE - TRACKING }
}

/// Draw `s` with its top-left at `(x, y)` in `color`; returns the x coordinate where a
/// following run of text would continue (after the tracking gap).
fn draw_text(canvas: &mut Canvas, x: i32, y: i32, s: &str, color: [u8; 4]) -> i32 {
    let mut cx = x;
    for ch in s.chars() {
        if ch != ' ' {
            let g = glyph(ch);
            for (row, &bits) in g.iter().enumerate() {
                for col in 0..GLYPH_W {
                    if bits & (0b10000u8 >> col) != 0 {
                        canvas.put(cx + col, y + row as i32, color);
                    }
                }
            }
        }
        cx += ADVANCE;
    }
    cx
}

/// Draw `s` horizontally centred inside `[x, x + w)`.
fn draw_text_centered(canvas: &mut Canvas, x: i32, y: i32, w: i32, s: &str, color: [u8; 4]) {
    draw_text(canvas, x + (w - text_width(s)) / 2, y, s, color);
}

/// Draw `s` right-aligned so its last pixel column ends at `x_right`.
fn draw_text_right(canvas: &mut Canvas, x_right: i32, y: i32, s: &str, color: [u8; 4]) {
    draw_text(canvas, x_right - text_width(s), y, s, color);
}

// ============================================================================
// World origins (world-anchored samples; origins differ per kind and per output so no
// two outputs show the exact same patch)
// ============================================================================

/// Contact-sheet and depth-strip origin: `x0 = 2048 + kind.index()*733`,
/// `y0 = 1536 + kind.index()*917`.
fn sheet_origin(kind: BedKind) -> (f32, f32) {
    let i = kind.index() as f32;
    (2048.0 + i * 733.0, 1536.0 + i * 917.0)
}

/// Full-tile origin (a different patch than the contact-sheet crop).
fn tile_origin(kind: BedKind) -> (f32, f32) {
    let i = kind.index() as f32;
    (6144.0 + i * 941.0, 5120.0 + i * 577.0)
}

/// Seed-variety origin: one crop location per kind, shared by all three seed columns so
/// the columns differ only by world seed.
fn seed_origin(kind: BedKind) -> (f32, f32) {
    let i = kind.index() as f32;
    (9000.0 + i * 613.0, 7000.0 + i * 421.0)
}

/// In-water diorama origin.
fn diorama_origin(kind: BedKind) -> (f32, f32) {
    let i = kind.index() as f32;
    (1024.0 + i * 733.0, 768.0 + i * 457.0)
}

// ============================================================================
// 1. Contact sheet
// ============================================================================

const SHEET_TILE_W: usize = 240;
const SHEET_TILE_H: usize = 168;
const SHEET_COLS: usize = 4;
const SHEET_ROWS: usize = 4;
const SHEET_MARGIN: usize = 24;
const SHEET_GUTTER_X: usize = 18;
const SHEET_GUTTER_Y: usize = 20;
/// Label block above each tile: name line (7) + 4 gap + water-body line (7) + 7 gap.
const SHEET_LABEL_H: usize = 25;
const SHEET_CELL_H: usize = SHEET_LABEL_H + SHEET_TILE_H;
/// World origin of the legend's depth-swatch patch (Pond Floor).
const LEGEND_SWATCH_X: f32 = 3000.0;
const LEGEND_SWATCH_Y: f32 = 3000.0;

/// 4×4 sheet: cell 0 is the title, cells 1..=14 are the beds in `BedKind::ALL` order and
/// cell 15 is the legend. Every bed cell is a 240×168 world-anchored crop at depth 0.26.
fn build_contact_sheet(seed: u64) -> Canvas {
    let w = SHEET_MARGIN * 2 + SHEET_COLS * SHEET_TILE_W + (SHEET_COLS - 1) * SHEET_GUTTER_X;
    let h = SHEET_MARGIN * 2 + SHEET_ROWS * SHEET_CELL_H + (SHEET_ROWS - 1) * SHEET_GUTTER_Y;
    let mut sheet = Canvas::new(w, h, INK);
    for slot in 0..SHEET_COLS * SHEET_ROWS {
        let x = (SHEET_MARGIN + (slot % SHEET_COLS) * (SHEET_TILE_W + SHEET_GUTTER_X)) as i32;
        let y = (SHEET_MARGIN + (slot / SHEET_COLS) * (SHEET_CELL_H + SHEET_GUTTER_Y)) as i32;
        if slot == 0 {
            draw_title_cell(&mut sheet, x, y, seed);
        } else if slot <= BedKind::COUNT {
            draw_bed_cell(&mut sheet, x, y, seed, BedKind::ALL[slot - 1]);
        } else {
            draw_legend_cell(&mut sheet, x, y, seed);
        }
    }
    sheet
}

fn draw_bed_cell(sheet: &mut Canvas, x: i32, y: i32, seed: u64, kind: BedKind) {
    let (x0, y0) = sheet_origin(kind);
    let tile = paint_rect(seed, kind, x0, y0, SHEET_TILE_W, SHEET_TILE_H, |_, _| {
        SAMPLE_DEPTH
    });
    draw_text(sheet, x, y, kind.name(), CREAM);
    draw_text(sheet, x, y + 11, kind.water_body(), CREAM_DIM);
    let ty = y + SHEET_LABEL_H as i32;
    sheet.blit(x, ty, &tile, SHEET_TILE_W, SHEET_TILE_H);
    sheet.stroke_rect(
        x - 1,
        ty - 1,
        SHEET_TILE_W as i32 + 2,
        SHEET_TILE_H as i32 + 2,
        BORDER,
    );
}

/// Title cell: the kit's name, the showroom depth, the seed and what a tile is.
fn draw_title_cell(sheet: &mut Canvas, x: i32, y: i32, seed: u64) {
    sheet.fill_rect(x, y + 6, 36, 3, TEAL);
    draw_text(sheet, x, y + 18, "WATER BEDS", CREAM);
    draw_text(sheet, x, y + 33, "PROCEDURAL PIXEL ART", CREAM_DIM);
    draw_text(sheet, x, y + 52, &format!("14 BED FAMILIES · SEED {seed}"), TEAL);
    draw_text(sheet, x, y + 72, "SHALLOW 0.26", CREAM);
    draw_text(sheet, x, y + 86, "240 X 168 CROP · DEPTH 0.26", CREAM_DIM);
    draw_text(sheet, x, y + 98, "WORLD-ANCHORED · 1X SHEET", CREAM_DIM);
    sheet.fill_rect(x, y + 118, SHEET_TILE_W as i32, 1, BORDER);
    draw_text(sheet, x, y + 131, "EVERY TILE IS A 240 X 168 PIXEL CROP", CREAM_DIM);
    draw_text(sheet, x, y + 143, "SAMPLED AT DEPTH 0.26", CREAM_DIM);
    draw_text(sheet, x, y + 161, "BED ART ONLY · NO WATER TINT", TEAL);
}

/// Legend cell: how to read the depth, an 8-step raw-bed depth swatch (Pond Floor, no
/// water tint) and the note that the diorama tint is a preview-only stand-in.
fn draw_legend_cell(sheet: &mut Canvas, x: i32, y: i32, seed: u64) {
    const SWATCH_W: usize = 27;
    const SWATCH_H: usize = 26;
    const SWATCH_GAP: i32 = 3;
    const SWATCH_STEPS: usize = 8;

    sheet.fill_rect(x, y + 6, 36, 3, TEAL);
    draw_text(sheet, x, y + 18, "HOW TO READ", CREAM);
    draw_text(sheet, x, y + 33, "SHALLOW 0.26 = TILE DEPTH", CREAM_DIM);
    draw_text(sheet, x, y + 45, "0.0 WATERLINE · 0.9 DEEP", CREAM_DIM);
    draw_text(sheet, x, y + 61, "DEPTH SWATCH · POND FLOOR", CREAM_DIM);

    let sw_y = y + 73;
    for i in 0..SWATCH_STEPS {
        let depth = i as f32 / (SWATCH_STEPS - 1) as f32 * 0.9;
        let sx = x + i as i32 * (SWATCH_W as i32 + SWATCH_GAP);
        // The same 27×26 world patch at every step, so the only thing that changes across
        // the swatch is the depth handed to the painter (tone cap, detail fade, wet edge).
        let swatch = paint_rect(
            seed,
            BedKind::PondFloor,
            LEGEND_SWATCH_X,
            LEGEND_SWATCH_Y,
            SWATCH_W,
            SWATCH_H,
            |_, _| depth,
        );
        sheet.blit(sx, sw_y, &swatch, SWATCH_W, SWATCH_H);
        sheet.stroke_rect(
            sx - 1,
            sw_y - 1,
            SWATCH_W as i32 + 2,
            SWATCH_H as i32 + 2,
            BORDER,
        );
    }
    let labels_y = sw_y + SWATCH_H as i32 + 6;
    draw_text(sheet, x, labels_y, "0.0", CREAM_DIM);
    draw_text_centered(sheet, x, labels_y, SHEET_TILE_W as i32, "0.45", CREAM_DIM);
    draw_text_right(sheet, x + SHEET_TILE_W as i32, labels_y, "0.9", CREAM_DIM);

    draw_text(sheet, x, y + 122, "DIORAMA WATER TINT IS", CREAM_DIM);
    draw_text(sheet, x, y + 134, "PREVIEW-ONLY · THE GAME", CREAM_DIM);
    draw_text(sheet, x, y + 146, "USES ITS OWN WATER SHADER", CREAM_DIM);
    draw_text(sheet, x, y + 164, &format!("SEED {seed} · NO AA · NEAREST"), TEAL);
}

// ============================================================================
// 2. Full tiles
// ============================================================================

const TILE_FULL: usize = 256;

// ============================================================================
// 3. Depth strips
// ============================================================================

const STRIP_W: usize = 432;
const STRIP_H: usize = 21;
const STRIP_LABEL_W: usize = 88;
const STRIP_MARGIN: usize = 18;
const STRIP_ROW_GAP: usize = 6;
const STRIP_HEADER_H: usize = 34;

/// One PNG: a header and 14 rows (`BedKind::ALL` order). Each row is a 432×21 world-anchored
/// strip sampled with `depth = col / 432 * 0.9`, so the leftmost column sits at the
/// waterline (0.0) and the rightmost at ~0.898. World y is constant within a strip.
fn build_depth_strips(seed: u64) -> Canvas {
    let content_w = STRIP_LABEL_W + STRIP_W;
    let w = STRIP_MARGIN * 2 + content_w;
    let rows_h = BedKind::COUNT * (STRIP_H + STRIP_ROW_GAP) - STRIP_ROW_GAP;
    let h = STRIP_HEADER_H + rows_h + STRIP_MARGIN;
    let mut c = Canvas::new(w, h, INK);

    let title_x = draw_text(&mut c, STRIP_MARGIN as i32, 12, "DEPTH STRIPS", CREAM);
    draw_text(&mut c, title_x, 12, &format!(" · SEED {seed}"), CREAM_DIM);
    draw_text_right(
        &mut c,
        (STRIP_MARGIN + content_w) as i32,
        12,
        "SHALLOW 0.0 → DEEP 0.9",
        TEAL,
    );
    c.fill_rect(
        STRIP_MARGIN as i32,
        26,
        content_w as i32,
        1,
        BORDER,
    );

    let strip_x = (STRIP_MARGIN + STRIP_LABEL_W) as i32;
    for (row, &kind) in BedKind::ALL.iter().enumerate() {
        let y = (STRIP_HEADER_H + row * (STRIP_H + STRIP_ROW_GAP)) as i32;
        let (x0, y0) = sheet_origin(kind);
        // Same world patch as the contact-sheet crop, shifted 60 px down in world y so the
        // strip's constant row is not the sheet's centre row.
        let y0 = y0 + 60.0;
        let strip = paint_rect(seed, kind, x0, y0, STRIP_W, STRIP_H, |x, _| {
            (x - x0) / STRIP_W as f32 * 0.9
        });
        draw_text(
            &mut c,
            STRIP_MARGIN as i32,
            y + (STRIP_H as i32 - GLYPH_H) / 2,
            kind.name(),
            CREAM,
        );
        c.blit(strip_x, y, &strip, STRIP_W, STRIP_H);
        c.stroke_rect(
            strip_x - 1,
            y - 1,
            STRIP_W as i32 + 2,
            STRIP_H as i32 + 2,
            BORDER,
        );
    }
    c
}

// ============================================================================
// 4. Seed variety
// ============================================================================

/// Fixed world seeds for the variety sheet (the run's `--seed` only drives the other
/// outputs; this sheet always compares these three worlds).
const SEED_SHEET_SEEDS: [u64; 3] = [7, 42, 1337];
const SEED_CELL_W: usize = 144;
const SEED_CELL_H: usize = 88;
const SEED_COL_GAP: usize = 10;
const SEED_ROW_GAP: usize = 8;
const SEED_LABEL_W: usize = 88;
const SEED_MARGIN: usize = 18;
const SEED_HEADER_H: usize = 46;
const SEED_HEADER_TEXT_Y: i32 = 12;
const SEED_COL_HEADER_Y: i32 = 30;

/// 14 rows × 3 columns (seeds 7 / 42 / 1337). Each cell is a 144×88 crop at depth 0.26;
/// the crop origin depends only on the bed kind, so each row shows the same patch of
/// three different worlds.
fn build_seed_sheet() -> Canvas {
    let cols = SEED_SHEET_SEEDS.len();
    let content_w = SEED_LABEL_W + cols * SEED_CELL_W + (cols - 1) * SEED_COL_GAP;
    let w = SEED_MARGIN * 2 + content_w;
    let rows_h = BedKind::COUNT * (SEED_CELL_H + SEED_ROW_GAP) - SEED_ROW_GAP;
    let h = SEED_HEADER_H + rows_h + SEED_MARGIN;
    let mut c = Canvas::new(w, h, INK);

    let tx = draw_text(&mut c, SEED_MARGIN as i32, SEED_HEADER_TEXT_Y, "SEED VARIETY", CREAM);
    draw_text(&mut c, tx, SEED_HEADER_TEXT_Y, " · SAME CROPS, DIFFERENT WORLDS", CREAM_DIM);
    for (j, &s) in SEED_SHEET_SEEDS.iter().enumerate() {
        let cx = col_x(j);
        draw_text_centered(&mut c, cx, SEED_COL_HEADER_Y, SEED_CELL_W as i32, &format!("SEED {s}"), TEAL);
    }
    for (row, &kind) in BedKind::ALL.iter().enumerate() {
        let y = (SEED_HEADER_H + row * (SEED_CELL_H + SEED_ROW_GAP)) as i32;
        draw_text(
            &mut c,
            SEED_MARGIN as i32,
            y + (SEED_CELL_H as i32 - GLYPH_H) / 2,
            kind.name(),
            CREAM,
        );
        let (x0, y0) = seed_origin(kind);
        for (j, &s) in SEED_SHEET_SEEDS.iter().enumerate() {
            let cx = col_x(j);
            let cell = paint_rect(s, kind, x0, y0, SEED_CELL_W, SEED_CELL_H, |_, _| {
                SAMPLE_DEPTH
            });
            c.blit(cx, y, &cell, SEED_CELL_W, SEED_CELL_H);
            c.stroke_rect(
                cx - 1,
                y - 1,
                SEED_CELL_W as i32 + 2,
                SEED_CELL_H as i32 + 2,
                BORDER,
            );
        }
    }
    c
}

/// Left edge of seed column `j`.
fn col_x(j: usize) -> i32 {
    (SEED_MARGIN + SEED_LABEL_W + j * (SEED_CELL_W + SEED_COL_GAP)) as i32
}

// ============================================================================
// 5. Seam proof
// ============================================================================

const CHUNK: usize = 256;
const CHUNK_PANEL: usize = CHUNK * 2;
const CHUNK_MARGIN: usize = 20;
const CHUNK_PANEL_GAP: usize = 28;
const CHUNK_HEADER_H: usize = 54;
const CHUNK_CAPTION_H: usize = 30;

/// Panels: `(bed kind, world x0, world y0)` of each 512×512 region.
const CHUNK_PANELS: [(BedKind, f32, f32); 2] = [
    (BedKind::Riverbed, 3072.0, 2560.0),
    (BedKind::BeachShore, 5120.0, 3584.0),
];

/// Pixel-difference count between the 4-chunk composition and one single `paint_rect` of
/// the same 512×512 world region (0 proves continuity across both chunk seams).
struct SeamCheck {
    kind: BedKind,
    mismatches: usize,
}

/// Two panels side by side — Riverbed and Beach Shore — each a 512×512 world region at
/// depth 0.26 painted as four independent 256×256 chunks and stitched.
fn build_chunk_sheet(seed: u64) -> (Canvas, Vec<SeamCheck>) {
    let content_w = CHUNK_PANELS.len() * CHUNK_PANEL + (CHUNK_PANELS.len() - 1) * CHUNK_PANEL_GAP;
    let w = CHUNK_MARGIN * 2 + content_w;
    let h = CHUNK_HEADER_H + CHUNK_PANEL + CHUNK_CAPTION_H;
    let mut sheet = Canvas::new(w, h, INK);
    draw_text(
        &mut sheet,
        CHUNK_MARGIN as i32,
        12,
        "SEAM PROOF · 512 X 512 WORLD PAINTED AS 4 INDEPENDENT 256 X 256 CHUNKS",
        CREAM,
    );

    let mut checks = Vec::with_capacity(CHUNK_PANELS.len());
    let py = CHUNK_HEADER_H as i32;
    for (p, &(kind, x0, y0)) in CHUNK_PANELS.iter().enumerate() {
        let px = (CHUNK_MARGIN + p * (CHUNK_PANEL + CHUNK_PANEL_GAP)) as i32;
        let tx = draw_text(&mut sheet, px, py - 20, kind.name(), CREAM);
        draw_text(
            &mut sheet,
            tx,
            py - 20,
            &format!(" · DEPTH {SAMPLE_DEPTH:.2}"),
            CREAM_DIM,
        );

        let composed = paint_region_as_chunks(seed, kind, x0, y0);
        let whole = paint_rect(seed, kind, x0, y0, CHUNK_PANEL, CHUNK_PANEL, |_, _| {
            SAMPLE_DEPTH
        });
        let mismatches = composed
            .as_chunks::<4>()
            .0
            .iter()
            .zip(whole.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        checks.push(SeamCheck { kind, mismatches });

        sheet.blit(px, py, &composed, CHUNK_PANEL, CHUNK_PANEL);
        sheet.stroke_rect(
            px - 1,
            py - 1,
            CHUNK_PANEL as i32 + 2,
            CHUNK_PANEL as i32 + 2,
            BORDER,
        );
        draw_text_centered(
            &mut sheet,
            px,
            py + CHUNK_PANEL as i32 + 8,
            CHUNK_PANEL as i32,
            "4 CHUNKS · SEAMLESS",
            TEAL,
        );
    }
    (sheet, checks)
}

/// Paint a 2×2 block of 256×256 chunks — one `paint_rect` call per chunk, each with its
/// own world origin — and stitch them into a single 512×512 RGBA buffer the way a chunked
/// world renderer would.
fn paint_region_as_chunks(seed: u64, kind: BedKind, x0: f32, y0: f32) -> Vec<u8> {
    let mut composed = vec![0u8; CHUNK_PANEL * CHUNK_PANEL * 4];
    for cy in 0..2 {
        for cx in 0..2 {
            let chunk = paint_rect(
                seed,
                kind,
                x0 + (cx * CHUNK) as f32,
                y0 + (cy * CHUNK) as f32,
                CHUNK,
                CHUNK,
                |_, _| SAMPLE_DEPTH,
            );
            for (row, line) in chunk.as_chunks::<{ CHUNK * 4 }>().0.iter().enumerate() {
                let dst = ((cy * CHUNK + row) * CHUNK_PANEL + cx * CHUNK) * 4;
                composed[dst..dst + CHUNK * 4].copy_from_slice(line);
            }
        }
    }
    composed
}

// ============================================================================
// 6. In-water dioramas
// ============================================================================

const FRAME_W: usize = 480;
const FRAME_H: usize = 270;

/// Order of the combined 2×7 diorama sheet: the four flagship beds first (Riverbed, Pond
/// Floor, Swamp Bed, Beach Shore), then the remaining ten in `BedKind::ALL` order. Every
/// kind still gets its own `dioramas/<slug>.png` regardless of this order.
const DIORAMA_SHEET_ORDER: [BedKind; BedKind::COUNT] = [
    BedKind::Riverbed,
    BedKind::PondFloor,
    BedKind::SwampBed,
    BedKind::BeachShore,
    BedKind::Creekbed,
    BedKind::TarnBed,
    BedKind::MarshBed,
    BedKind::OceanSeabed,
    BedKind::TidePoolBed,
    BedKind::CenoteFloor,
    BedKind::OasisBed,
    BedKind::PlungePoolBed,
    BedKind::HotSpringBed,
    BedKind::FrozenLakeBed,
];
const DIORAMA_SHEET_COLS: usize = 2;
const DIORAMA_MARGIN: usize = 16;
const DIORAMA_GAP_X: usize = 16;
const DIORAMA_GAP_Y: usize = 12;
const DIORAMA_HEADER_H: usize = 30;
/// Label line above each diorama (7px glyphs + 8px gap).
const DIORAMA_LABEL_H: usize = 15;

/// How long one 480×270 diorama took: `bed_ms` is the `paint_rect` call alone,
/// `total_ms` adds the preview water tint.
struct FrameTiming {
    bed_ms: f64,
    total_ms: f64,
}

/// Depth at/below which a pixel is dry and receives no preview tint (the waterline).
const TINT_WATERLINE: f32 = 0.0;

/// Hard-edged `smoothstep(edge0, edge1, x)` used only by the preview tint.
#[inline]
fn smoothstep01(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Preview-only translucent water tint, computed in this binary — **not** the game's water
/// renderer (the game draws water with its own depth-aware shader). The dioramas use it
/// only to preview how a depth-driven reveal will sit over the bed:
///
/// ```text
/// out = mix(bed, water_rgb, t)
/// t   = (0.07 + 0.47 * clamp(depth * 1.6, 0, 1)^1.1) * smoothstep(0, 0.055, depth)
/// t   = 0                                              for depth <= 0.0
/// ```
///
/// The suggested preview strength (0.10 + 0.58·…) drowned the bed detail in deep water,
/// so the ceiling is lowered to 54 % water at depth ≥ 0.625. The first few hundredths of
/// depth fade the tint in through `smoothstep`, so a shoreline cools into the water instead
/// of showing a hard tint band (the wet-sand margin still reads through the eased edge).
/// Blending is fixed-point (1/256 steps) so the output bytes are reproducible.
fn tint_pixel(bed: [u8; 4], depth: f32, water: [u8; 3]) -> [u8; 4] {
    if depth <= TINT_WATERLINE {
        return bed;
    }
    let k = (depth * 1.6).clamp(0.0, 1.0);
    let edge = smoothstep01(0.0, 0.055, depth);
    let t = (0.07 + 0.47 * k.powf(1.1)) * edge;
    let tq = (t * 256.0).round() as u32;
    let mix = |b: u8, w: u8| -> u8 {
        (((b as u32) * (256 - tq) + (w as u32) * tq + 128) >> 8) as u8
    };
    [
        mix(bed[0], water[0]),
        mix(bed[1], water[1]),
        mix(bed[2], water[2]),
        255,
    ]
}

/// Per-kind preview water colour (only used by [`tint_pixel`]).
fn water_rgb(kind: BedKind) -> [u8; 3] {
    match kind {
        BedKind::Riverbed => [48, 122, 158],       // river teal-blue
        BedKind::Creekbed => [70, 150, 140],       // clear blue-green
        BedKind::PondFloor => [64, 150, 128],      // clear teal-green
        BedKind::TarnBed => [96, 150, 186],        // icy blue
        BedKind::SwampBed => [44, 52, 30],         // dark olive blackwater
        BedKind::MarshBed => [92, 104, 58],        // murky olive
        BedKind::BeachShore => [66, 176, 180],     // aqua-turquoise
        BedKind::OceanSeabed => [38, 110, 176],    // azure
        BedKind::TidePoolBed => [64, 186, 192],    // bright aqua
        BedKind::CenoteFloor => [48, 190, 184],    // luminous turquoise
        BedKind::OasisBed => [52, 160, 178],       // turquoise-blue
        BedKind::PlungePoolBed => [120, 168, 196], // pale blue
        BedKind::HotSpringBed => [128, 196, 188],  // milky aqua
        BedKind::FrozenLakeBed => [134, 170, 198], // pale steel-blue
    }
}

/// Clamp to the wet fraction range `0..=1`.
#[inline]
fn unit(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// Normalised radial coordinate in the basin ellipse `(cx, cy, rx, ry)`: 0 at the centre,
/// 1 on the rim.
#[inline]
fn basin_r(x: f32, y: f32, cx: f32, cy: f32, rx: f32, ry: f32) -> f32 {
    (((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2)).sqrt()
}

/// Depth field for an in-water diorama, in frame pixel coordinates (`0..480`, `0..270`):
/// 0.0 = dry / waterline, larger = deeper, clamped to `0.0..=0.9`. Pure function of the
/// frame position; the bed is still sampled world-anchored (frame position + world origin).
fn depth_at(kind: BedKind, x: f32, y: f32) -> f32 {
    let d = match kind {
        // River across the frame left→right; wet gravel bars outside the channel.
        BedKind::Riverbed => {
            let cy = 135.0 + 36.0 * (x * 0.011 + 0.6).sin() + 12.0 * (x * 0.031).sin();
            let hw = 56.0 + 16.0 * (x * 0.017 + 2.0).sin();
            let away = (y - cy).abs();
            let t = 1.0 - away / hw;
            if t > 0.0 {
                t.powf(0.8) * 0.82
            } else {
                // Wet gravel bars: 0.05 right at the bank, fading to dry (0.0) 1.6 channel
                // half-widths out, never above 0.05.
                let out = (away / hw - 1.0) / 1.6;
                0.05 * (1.0 - out).clamp(0.0, 1.0)
            }
        }
        // Narrower meandering stream with dry banks.
        BedKind::Creekbed => {
            let cy = 140.0
                + 56.0 * (x * 0.008 + 2.1).sin()
                + 18.0 * (x * 0.021 + 0.4).sin();
            let hw = 30.0 + 9.0 * (x * 0.019 + 1.0).sin();
            let t = 1.0 - (y - cy).abs() / hw;
            if t > 0.0 { t.powf(0.85) * 0.78 } else { 0.0 }
        }
        // Warped radial basin.
        BedKind::PondFloor => {
            let r = basin_r(x, y, 240.0, 140.0, 190.0, 108.0)
                + 0.09 * (x * 0.05).sin() * (y * 0.07).sin();
            unit(1.0 - r).powf(0.8) * 0.8
        }
        // Irregular alpine basin.
        BedKind::TarnBed => {
            let r = basin_r(x, y, 238.0, 138.0, 200.0, 112.0)
                + 0.12 * (x * 0.031 + 1.0).sin() * (y * 0.043).sin();
            unit(1.0 - r).powf(0.75) * 0.82
        }
        // Broad bog: peat bars (0.06) around open blackwater pools (~0.46).
        BedKind::SwampBed => {
            let v = 0.5
                + 0.5
                    * (x * 0.013 + (y * 0.017).sin() * 2.2).sin()
                    * (y * 0.021 + (x * 0.011).sin() * 1.8).cos();
            0.06 + 0.40 * v
        }
        // Flatter, wetter marsh with shallow pools and mud bars.
        BedKind::MarshBed => {
            let v = 0.5
                + 0.5 * (x * 0.016 + 0.8).sin() * (y * 0.024).cos()
                + 0.18 * ((x + y) * 0.03).sin();
            (0.04 + 0.30 * v).clamp(0.03, 0.42)
        }
        // Wavy shoreline near the top; dry sand above it, a 5px swash band, then the sea
        // floor deepening toward the bottom of the frame.
        BedKind::BeachShore => {
            let s = 78.0 + 15.0 * (x * 0.016 + 1.0).sin() + 5.0 * (x * 0.05).sin();
            let dy = y - s;
            if dy < -5.0 {
                0.0
            } else if dy <= 5.0 {
                // Swash band: 0.02 at its upper edge to 0.06 at its lower edge.
                0.02 + 0.04 * ((dy + 5.0) / 10.0).clamp(0.0, 1.0)
            } else {
                (dy / 185.0).clamp(0.0, 1.0).powf(0.85) * 0.80
            }
        }
        // Open sea floor getting gently deeper toward the bottom, with broad sandbank warps.
        BedKind::OceanSeabed => {
            (0.18
                + 0.52 * (y / 270.0).powf(0.9)
                + 0.10 * (x * 0.017 + 0.7).sin() * (y * 0.014).sin())
            .clamp(0.12, 0.86)
        }
        // Shallow rocky tide pool.
        BedKind::TidePoolBed => {
            let r = basin_r(x, y, 242.0, 140.0, 178.0, 100.0)
                + 0.10 * (x * 0.04 + 0.5).sin() * (y * 0.05).sin();
            unit(1.0 - r).powf(0.7) * 0.6
        }
        // Luminous round sinkhole pool.
        BedKind::CenoteFloor => {
            let r = basin_r(x, y, 240.0, 136.0, 188.0, 112.0)
                + 0.09 * (x * 0.035 + 0.4).sin() * (y * 0.045).sin();
            unit(1.0 - r).powf(0.85) * 0.82
        }
        // Small desert spring; everything outside the pool is dry warm sand (0.0).
        BedKind::OasisBed => {
            let r = basin_r(x, y, 240.0, 150.0, 130.0, 82.0)
                + 0.08 * (x * 0.04).sin() * (y * 0.05 + 0.7).sin();
            unit(1.0 - r).powf(0.8) * 0.72
        }
        // Round basin under a fall; the top strip below the lip stays wet rock (0.0).
        BedKind::PlungePoolBed => {
            if y < 26.0 {
                0.0
            } else {
                let r = basin_r(x, y, 240.0, 160.0, 200.0, 120.0);
                unit(1.0 - r).powf(0.7) * 0.8
            }
        }
        // Terraced rimstone pools: wavy bands of shallow pool water and terrace rims.
        BedKind::HotSpringBed => {
            0.03 + 0.14 * (0.5 + 0.5 * (y * 0.075 + 1.8 * (x * 0.022).sin()).sin())
        }
        // Frozen sheet over a broad lake basin.
        BedKind::FrozenLakeBed => {
            let r = basin_r(x, y, 240.0, 140.0, 210.0, 118.0)
                + 0.10 * (x * 0.03 + 1.3).sin() * (y * 0.04).sin();
            unit(1.0 - r).powf(0.8) * 0.8
        }
    };
    d.clamp(0.0, 0.9)
}

/// Render a 480×270 in-water diorama: the bed painted world-anchored with this kind's
/// depth field, then the preview-only water tint applied in place. Returns the RGBA frame
/// and its timing.
fn render_diorama(seed: u64, kind: BedKind) -> (Vec<u8>, FrameTiming) {
    let (x0, y0) = diorama_origin(kind);
    let t0 = Instant::now();
    let mut img = paint_rect(seed, kind, x0, y0, FRAME_W, FRAME_H, |x, y| {
        depth_at(kind, x - x0, y - y0)
    });
    let bed_ms = t0.elapsed().as_secs_f64() * 1e3;

    // Preview-only water tint; the depth is re-evaluated from frame coordinates.
    let water = water_rgb(kind);
    for (row, line) in img
        .as_chunks_mut::<{ FRAME_W * 4 }>()
        .0
        .iter_mut()
        .enumerate()
    {
        for (col, px) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let depth = depth_at(kind, col as f32, row as f32);
            *px = tint_pixel(*px, depth, water);
        }
    }
    let total_ms = t0.elapsed().as_secs_f64() * 1e3;
    (img, FrameTiming { bed_ms, total_ms })
}

/// Print the averaged 480×270 frame timing (plus fastest / slowest kind).
fn print_frame_timing(timings: &[(BedKind, FrameTiming)]) {
    if timings.is_empty() {
        return;
    }
    let n = timings.len() as f64;
    let avg_bed = timings.iter().map(|(_, t)| t.bed_ms).sum::<f64>() / n;
    let avg_total = timings.iter().map(|(_, t)| t.total_ms).sum::<f64>() / n;
    let Some((first_kind, first)) = timings.first() else {
        return;
    };
    let mut fastest = (first_kind, first.total_ms);
    let mut slowest = (first_kind, first.total_ms);
    for (kind, t) in timings {
        if t.total_ms < fastest.1 {
            fastest = (kind, t.total_ms);
        }
        if t.total_ms > slowest.1 {
            slowest = (kind, t.total_ms);
        }
    }
    println!(
        "  paint timing: one 480x270 frame averages {:.2} ms (bed paint {:.2} ms + preview tint {:.2} ms) · fastest {:.2} ms ({}) · slowest {:.2} ms ({})",
        avg_total,
        avg_bed,
        avg_total - avg_bed,
        fastest.1,
        fastest.0.slug(),
        slowest.1,
        slowest.0.slug()
    );
}

/// 2×7 sheet of the 1× diorama frames on ink, each with a name + water-body label above
/// it, flagships first (see [`DIORAMA_SHEET_ORDER`]).
fn build_diorama_sheet(frames: &[Vec<u8>], seed: u64) -> Canvas {
    let cols = DIORAMA_SHEET_COLS;
    let rows = BedKind::COUNT.div_ceil(cols);
    let cell_w = FRAME_W;
    let cell_h = DIORAMA_LABEL_H + FRAME_H;
    let content_w = cols * cell_w + (cols - 1) * DIORAMA_GAP_X;
    let w = DIORAMA_MARGIN * 2 + content_w;
    let rows_h = rows * cell_h + (rows - 1) * DIORAMA_GAP_Y;
    let h = DIORAMA_HEADER_H + rows_h + DIORAMA_MARGIN;
    let mut sheet = Canvas::new(w, h, INK);

    let tx = draw_text(&mut sheet, DIORAMA_MARGIN as i32, 12, "IN-WATER DIORAMAS", CREAM);
    draw_text(
        &mut sheet,
        tx,
        12,
        &format!(" · 480 X 270 FRAMES · PREVIEW WATER TINT · SEED {seed}"),
        CREAM_DIM,
    );

    for (slot, &kind) in DIORAMA_SHEET_ORDER.iter().enumerate() {
        let x = (DIORAMA_MARGIN + (slot % cols) * (cell_w + DIORAMA_GAP_X)) as i32;
        let y = (DIORAMA_HEADER_H + (slot / cols) * (cell_h + DIORAMA_GAP_Y)) as i32;
        let lx = draw_text(&mut sheet, x, y, kind.name(), CREAM);
        draw_text(&mut sheet, lx, y, &format!(" · {}", kind.water_body()), CREAM_DIM);
        let iy = y + DIORAMA_LABEL_H as i32;
        sheet.blit(x, iy, &frames[kind.index()], FRAME_W, FRAME_H);
        sheet.stroke_rect(
            x - 1,
            iy - 1,
            FRAME_W as i32 + 2,
            FRAME_H as i32 + 2,
            BORDER,
        );
    }
    sheet
}
