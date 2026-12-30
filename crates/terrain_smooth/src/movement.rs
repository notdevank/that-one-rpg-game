//! Continuous traversal: `try_step`, `advance_explorer` and the [`HeightField`] trait.
//!
//! There are no cells or faces here: everything is decided from the continuous height
//! field and the field's own structural **wall classification** ([`HeightField::is_cliff_at`]).
//!
//! * **Walls are structural.** [`HeightField::is_cliff_at`] is the single authority for
//!   "this ground is a cliff face the walker cannot climb". Synthetic test fields inherit
//!   a slope-based default; the generated world overrides it with [`is_cliff_sample`] —
//!   crisp cliff transitions and waterfall lips are walls, while wide hidden shoulders,
//!   trail ramps, soft-hill blends and gorge banks are walkable slopes. Cliffness is no
//!   longer inferred from a raw gradient threshold, so a smooth ramp/soft bank can never
//!   turn into an invisible wall because its local slope crossed a cutoff.
//! * **Walkable slopes** are allowed up to the field's continuous walk slope limit
//!   ([`HeightField::slope_limit_at`], [`WALK_SLOPE_MAX`] on generated terrain). Height
//!   tolerances scale with it: a step may rise `STEP_UP + limit · length`, and a walk may
//!   descend `STEP_DOWN + limit · length`, so a steep-but-walkable soft bank is neither
//!   refused as a wall nor turned into a fall.
//! * [`try_step`] — substep-agnostic rule for one movement query `from → to`:
//!   * an endpoint or interior sample that is a wall ([`is_cliff_at`]) is `Blocked` when
//!     climbed or sidestepped and `Drop` when entered downhill (a controlled slide to the
//!     cliff base);
//!   * a rise above `STEP_UP + slope_limit · length` (or an abrupt fall above
//!     `STEP_DOWN + slope_limit · length` without a wall) is `Blocked` / `Drop` even
//!     without a wall classification — a discontinuity safety net;
//!   * a drop resolves through [`slide_to_rest`] to a feet-box-clear landing that is not a
//!     wall and has at least one legal walking exit; a drop with no such landing (a narrow
//!     pit) is refused like a wall;
//!   * otherwise → `Walk`.
//!
//! [`advance_explorer`] — axis-separated substepping (≤ 2 px per substep) with a 9×5
//! feet box: a blocked axis stops only itself (slide), a drop ends the move at the
//! landing point, and a corner only vetoes a step when it is *newly* blocked (so a
//! corner that already hung over a higher wall never freezes movement away from it).

use crate::field::{STEP_DOWN, STEP_UP, SmoothTerrain, is_cliff_sample};

/// Default gradient magnitude (px of z per px) above which synthetic height fields count
/// as a cliff face. Generated terrain decides cliffs structurally ([`is_cliff_sample`]);
/// this default only governs simple test fields.
pub const SLOPE_MAX: f32 = 1.15;
/// Legacy ramp-aware limit for synthetic fields whose [`HeightField::ramp_mask_at`] is at
/// least [`RAMP_SLOPE_MASK`]. Generated terrain uses the continuous [`WALK_SLOPE_MAX`]
/// allowance instead (a ramp is not the only walkable steep blend).
pub const RAMP_SLOPE_MAX: f32 = 1.8;
/// Ramp-corridor mask at which [`RAMP_SLOPE_MAX`] replaces [`SLOPE_MAX`] for synthetic
/// fields (kept for compatibility; generated terrain no longer uses a mask cutoff).
pub const RAMP_SLOPE_MASK: f32 = 0.4;
/// Maximum continuous ground gradient (px of z per px) the walker crosses on non-wall
/// terrain. Generated terrain's walkable blends (soft-hill fringes, ramp shoulders, hidden
/// cliff shoulders, gorge banks) peak around 2–4 px/px, so this allowance covers them,
/// while crisp cliff faces stay walls structurally at any gradient. This is a *walk
/// allowance*, never a cliff detector: [`HeightField::is_cliff_at`] decides cliffs.
pub const WALK_SLOPE_MAX: f32 = 4.5;

/// A point in world pixels (`x` right, `y` DOWN).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Px {
    pub x: f32,
    pub y: f32,
}

impl Px {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Result of a single traversal query.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepOutcome {
    /// The point is reachable at (about) the same height.
    Walk,
    /// The point is below a ledge / on a cliff face: move there and fall to
    /// `landing_px` at the base.
    Drop { landing_px: Px },
    /// Higher than the step tolerance, a cliff face, or a wall in the way.
    Blocked,
}

/// Anything that can answer `z(x, y)` and its local gradient for traversal.
pub trait HeightField {
    fn height_at(&self, x: f32, y: f32) -> f32;

    /// Height gradient `(dz/dx, dz/dy)`. Default: central differences.
    fn gradient_at(&self, x: f32, y: f32) -> (f32, f32) {
        let e = 0.25f32;
        let gx = (self.height_at(x + e, y) - self.height_at(x - e, y)) / (2.0 * e);
        let gy = (self.height_at(x, y + e) - self.height_at(x, y - e)) / (2.0 * e);
        (gx, gy)
    }

    /// Gradient magnitude.
    #[inline]
    fn slope_at(&self, x: f32, y: f32) -> f32 {
        let (gx, gy) = self.gradient_at(x, y);
        (gx * gx + gy * gy).sqrt()
    }

    /// Ramp strip mask at world `(x, y)` (`0..=1`); used for reach statistics and by
    /// [`slope_limit_at`](Self::slope_limit_at) in ramp-aware fields.
    fn ramp_mask_at(&self, _x: f32, _y: f32) -> f32 {
        0.0
    }

    /// Local walk slope limit (px of z per px): non-wall ground may be traversed up to
    /// this gradient, and the step-up/drop tolerances scale with it. Synthetic fields
    /// default to [`SLOPE_MAX`] (raised to [`RAMP_SLOPE_MAX`] where
    /// [`ramp_mask_at`](Self::ramp_mask_at) reaches [`RAMP_SLOPE_MASK`]); generated
    /// terrain overrides this with the continuous [`WALK_SLOPE_MAX`] allowance.
    #[inline]
    fn slope_limit_at(&self, x: f32, y: f32) -> f32 {
        if self.ramp_mask_at(x, y) >= RAMP_SLOPE_MASK {
            RAMP_SLOPE_MAX
        } else {
            SLOPE_MAX
        }
    }

    /// True when `(x, y)` is a cliff face / wall the walker cannot climb or sidestep.
    ///
    /// This is the single wall predicate used by [`try_step`], the feet-box corners, drop
    /// clearance and reachability. Default (synthetic fields): the local gradient exceeds
    /// both [`SLOPE_MAX`] and [`slope_limit_at`](Self::slope_limit_at). Generated terrain
    /// overrides this with the structural [`is_cliff_sample`] classification plus the
    /// [`WALK_SLOPE_MAX`] cap, so walls never depend on where a smooth slope happens to
    /// cross a fixed gradient cutoff.
    #[inline]
    fn is_cliff_at(&self, x: f32, y: f32) -> bool {
        let slope = self.slope_at(x, y);
        slope > SLOPE_MAX && slope > self.slope_limit_at(x, y)
    }
}

impl HeightField for SmoothTerrain {
    #[inline]
    fn height_at(&self, x: f32, y: f32) -> f32 {
        SmoothTerrain::height_at(self, x, y)
    }

    #[inline]
    fn ramp_mask_at(&self, x: f32, y: f32) -> f32 {
        SmoothTerrain::ramp_mask_at(self, x, y)
    }

    /// Generated terrain walks every non-wall slope up to [`WALK_SLOPE_MAX`]; crisp
    /// cliff faces and lips are walls via [`is_cliff_at`](Self::is_cliff_at), never via a
    /// gradient cutoff, so soft/ramp blend banks cannot become invisible walls.
    #[inline]
    fn slope_limit_at(&self, x: f32, y: f32) -> f32 {
        let _ = (x, y);
        WALK_SLOPE_MAX
    }

    #[inline]
    fn is_cliff_at(&self, x: f32, y: f32) -> bool {
        let s = self.sample_at(x, y);
        is_cliff_sample(&s) || self.slope_at(x, y) > WALK_SLOPE_MAX
    }
}

/// Height-field view backed by a precomputed [`crate::field::NodeGrid`] (fast sampling).
pub struct GridField<'a> {
    pub nodes: &'a crate::field::NodeGrid,
}

impl HeightField for GridField<'_> {
    #[inline]
    fn height_at(&self, x: f32, y: f32) -> f32 {
        self.nodes.height_at(x, y)
    }

    /// Analytic slope magnitude from the lattice sample (hill gradient + tier
    /// transitions): much cheaper than four finite-difference height samples.
    #[inline]
    fn slope_at(&self, x: f32, y: f32) -> f32 {
        crate::field::slope_mag_of(&self.nodes.sample_xy(x, y))
    }

    #[inline]
    fn ramp_mask_at(&self, x: f32, y: f32) -> f32 {
        crate::field::ramp_mask_from_trail(self.nodes.sample_xy(x, y).trail)
    }

    #[inline]
    fn slope_limit_at(&self, _x: f32, _y: f32) -> f32 {
        WALK_SLOPE_MAX
    }

    #[inline]
    fn is_cliff_at(&self, x: f32, y: f32) -> bool {
        let s = self.nodes.sample_xy(x, y);
        is_cliff_sample(&s) || crate::field::slope_mag_of(&s) > WALK_SLOPE_MAX
    }
}

/// Sample offsets covering the 9×5 feet box: four corners, four edge midpoints and four
/// quarter-diagonal points. Sampling more than the corners catches a narrow cliff band
/// crossing the box without touching a corner exactly.
fn feet_offsets() -> [(f32, f32); 12] {
    let w = FEET_HALF_W;
    let h = FEET_HALF_H;
    [
        (-w, -h),
        (w, -h),
        (-w, h),
        (w, h),
        (-w, 0.0),
        (w, 0.0),
        (0.0, -h),
        (0.0, h),
        (-w * 0.5, -h * 0.5),
        (w * 0.5, -h * 0.5),
        (-w * 0.5, h * 0.5),
        (w * 0.5, h * 0.5),
    ]
}

/// True when `(x, y)` is a cliff wall for traversal: the field's structural wall
/// predicate ([`HeightField::is_cliff_at`]). Synthetic fields default to a gradient
/// rule; generated terrain uses crisp cliff transitions / lips plus the walk-slope cap.
#[inline]
fn is_cliff_slope<H: HeightField + ?Sized>(field: &H, x: f32, y: f32) -> bool {
    field.is_cliff_at(x, y)
}

/// True when the segment from `a` to `b` crosses a wall sample at any of the sampled
/// fractions (used by the drop-landing solver, which must keep its feet box off walls).
fn segment_steep<H: HeightField + ?Sized>(field: &H, a: Px, b: Px) -> bool {
    for f in [0.25f32, 0.5, 0.75, 1.0] {
        let x = a.x + (b.x - a.x) * f;
        let y = a.y + (b.y - a.y) * f;
        if is_cliff_slope(field, x, y) {
            return true;
        }
    }
    false
}

/// Like [`segment_steep`] but using the local walkable-aware wall predicate
/// ([`is_cliff_slope`]): used when deciding whether a feet-box corner would enter a wall
/// while walking, so a steep-but-walkable ramp or soft bank never vetoes the step.
fn segment_cliff_wall<H: HeightField + ?Sized>(field: &H, a: Px, b: Px) -> bool {
    segment_steep(field, a, b)
}

/// True when the 9×5 feet box centred on `p` clears all walls: neither the centre nor any
/// sampled point across the box is a cliff face ([`is_cliff_slope`]); walkable slopes
/// (soft-hill banks, ramps, hidden shoulders) pass regardless of their gradient. This is
/// the clearance a drop landing needs so the walker cannot be wedged into a narrow pocket
/// or against a wall where every move is vetoed.
fn landing_clear<H: HeightField + ?Sized>(field: &H, p: Px) -> bool {
    if is_cliff_slope(field, p.x, p.y) {
        return false;
    }
    for (dx, dy) in feet_offsets() {
        let x = p.x + dx;
        let y = p.y + dy;
        if is_cliff_slope(field, x, y) {
            return false;
        }
    }
    true
}

/// Step length used to verify that a landing is not boxed in: a full walking frame at
/// 60 fps moves ~1.13 px, so at least one 8-way move of this length must be a legal walk
/// (very slight rounding margin included).
const EXIT_STEP_PX: f32 = 1.2;

/// True when a landing has a way out: at least one 8-way move of roughly one walking
/// frame is legal under the same axis-separated centre + feet-box corner rules the mover
/// uses ([`walk_local`]). This rejects shelves/pockets where the feet box technically
/// fits on flat ground but every neighbouring step puts a corner into a wall (the
/// "landed and cannot move" trap).
fn landing_has_exit<H: HeightField + ?Sized>(field: &H, p: Px) -> bool {
    if !landing_clear(field, p) {
        return false;
    }
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let delta = (a.cos() * EXIT_STEP_PX, a.sin() * EXIT_STEP_PX);
        if let Some(q) = walk_local(field, p, delta) {
            if (q.x - p.x).hypot(q.y - p.y) > EXIT_STEP_PX * 0.5 {
                return true;
            }
        }
    }
    false
}

/// Clear feet box **and** at least one legal exit step. What a drop landing must satisfy.
fn landing_ready<H: HeightField + ?Sized>(field: &H, p: Px) -> bool {
    landing_clear(field, p) && landing_has_exit(field, p)
}

/// One normalized downhill gradient step at `p` (returns the descent direction and its
/// slope magnitude). Zero when `p` is already gentle.
fn downhill_dir<H: HeightField + ?Sized>(field: &H, p: Px) -> (f32, f32, f32) {
    let (gx, gy) = field.gradient_at(p.x, p.y);
    let g = (gx * gx + gy * gy).sqrt();
    if !g.is_finite() || g <= 1e-4 {
        (0.0, 0.0, 0.0)
    } else {
        (-gx / g, -gy / g, g)
    }
}

/// Slide downhill from `start` until the ground is gentle enough to stand on
/// (gradient ≤ 1) **and** the 9×5 feet box is clear of steep faces. Returns the resting
/// landing, or `None` when no clear landing exists nearby (e.g. a narrow vertical pit
/// narrower than the feet box) — callers must refuse the drop rather than strand the
/// walker on a cliff face or at the bottom of an inescapable hole.
fn slide_to_rest<H: HeightField + ?Sized>(field: &H, start: Px) -> Option<Px> {
    let mut p = start;
    // Steep cliff faces (gradient 15..40+) shrink a normalized step to a fraction of a
    // pixel; use a fixed 0.7 px descent step so a 22 px tier is cleared in ~40 iterations.
    let descend = |field: &H, p: &mut Px, max_steps: usize| {
        for _ in 0..max_steps {
            let (dx, dy, g) = downhill_dir(field, *p);
            if g <= 1.0 {
                break;
            }
            // A fixed path step avoids stalling on very steep faces; the direction is the
            // normalized negative gradient.
            p.x += dx * 0.7;
            p.y += dy * 0.7;
        }
    };
    descend(field, &mut p, 2400);

    // Feet-box clearance: if any sampled point in the box still sits on a steep face,
    // push away from every steep contact along its downhill direction and descend again.
    for _ in 0..128 {
        if landing_ready(field, p) {
            return Some(p);
        }
        let mut vx = 0.0f32;
        let mut vy = 0.0f32;
        for (dx, dy) in feet_offsets() {
            let c = Px::new(p.x + dx, p.y + dy);
            if !segment_steep(field, p, c) {
                continue;
            }
            // Push along the downhill direction at the steepest point on this segment.
            let mut best = (0.0f32, 0.0f32, 0.0f32);
            for f in [0.25f32, 0.5, 0.75, 1.0] {
                let m = Px::new(p.x + dx * f, p.y + dy * f);
                let (gx, gy, g) = downhill_dir(field, m);
                if g > best.2 {
                    best = (gx, gy, g);
                }
            }
            if best.2 > 0.0 {
                vx += best.0;
                vy += best.1;
            } else {
                // Degenerate steep contact: move directly away from it.
                let l = (dx * dx + dy * dy).sqrt().max(1e-3);
                vx -= dx / l;
                vy -= dy / l;
            }
        }
        let len = (vx * vx + vy * vy).sqrt();
        if len < 1e-4 {
            // No local push: nudge along the centre downhill if any, else scan a ring.
            let (dx, dy, g) = downhill_dir(field, p);
            if g > 0.0 {
                vx = dx;
                vy = dy;
            } else {
                break;
            }
        } else {
            vx /= len;
            vy /= len;
        }
        p.x += vx * 0.6;
        p.y += vy * 0.6;
        descend(field, &mut p, 128);
    }
    if landing_ready(field, p) {
        return Some(p);
    }

    // Final safety net: scan outward for the nearest clear landing spot. Prefer spots at
    // or below the current height so a fall never lands uphill.
    let z_here = field.height_at(p.x, p.y);
    for ring in 1..=40 {
        let r = ring as f32 * 0.75;
        let n = (ring * 6).max(8);
        let mut best: Option<(f32, Px)> = None;
        for i in 0..n {
            let a = i as f32 * std::f32::consts::TAU / n as f32;
            let q = Px::new(p.x + a.cos() * r, p.y + a.sin() * r);
            if landing_ready(field, q) && field.height_at(q.x, q.y) <= z_here + STEP_UP {
                if let Some((bz, _)) = best {
                    let z = field.height_at(q.x, q.y);
                    if z < bz {
                        best = Some((z, q));
                    }
                } else {
                    best = Some((field.height_at(q.x, q.y), q));
                }
            }
        }
        if let Some((_, q)) = best {
            return Some(q);
        }
    }
    None
}

/// Non-drop step classification shared by [`try_step`] and the feet-box corner probes.
/// [`LocalStep::Drop`] means the segment enters/ends on ground that is lower than the
/// starting point; resolving where it lands is left to [`try_step`] via [`slide_to_rest`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LocalStep {
    Walk,
    Drop,
    Blocked,
}

fn try_step_local<H: HeightField + ?Sized>(field: &H, from: Px, to: Px) -> LocalStep {
    let z0 = field.height_at(from.x, from.y);
    let z1 = field.height_at(to.x, to.y);
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = (dx * dx + dy * dy).sqrt();
    // Height tolerances scale with the local walk slope limit: a step may rise a curb
    // (STEP_UP) plus the walkable slope over its length. Steep-but-walkable soft/ramp
    // banks therefore never stall on the old absolute STEP_UP rule, while abrupt steps
    // and real walls still block.
    let walk_to = field.slope_limit_at(to.x, to.y);
    if z1 > z0 + STEP_UP + walk_to * len {
        return LocalStep::Blocked;
    }
    if is_cliff_slope(field, to.x, to.y) {
        // Structural wall: only a fall into it is allowed (never climbing or sidestepping
        // along it). Any downward entry slides to the base, so a cliff shoulder still
        // triggers a controlled drop.
        return if z1 < z0 - 0.05 {
            LocalStep::Drop
        } else {
            LocalStep::Blocked
        };
    }
    if len > 0.55 {
        // Interior probe: a wall band inside the segment blocks unless the movement
        // falls into it cleanly.
        let n = (len / 0.5).ceil() as i32;
        let mut prev = z0;
        let mut falling = z1 < z0 - 0.75;
        let mut steep_inner: Option<Px> = None;
        for i in 1..n {
            let t = i as f32 / n as f32;
            let px = from.x + dx * t;
            let py = from.y + dy * t;
            let zi = field.height_at(px, py);
            let walk_i = field.slope_limit_at(px, py);
            if zi > z0 + STEP_UP + walk_i * len * t {
                return LocalStep::Blocked;
            }
            if zi > prev + 0.02 {
                falling = false;
            }
            prev = zi;
            if is_cliff_slope(field, px, py) {
                steep_inner = Some(Px::new(px, py));
            }
        }
        if steep_inner.is_some() {
            return if falling {
                LocalStep::Drop
            } else {
                LocalStep::Blocked
            };
        }
    }
    // Discontinuity safety net: a fall larger than a curb plus the walkable slope over
    // this segment is a drop even when the wall predicate did not flag it.
    if z1 < z0 - (STEP_DOWN + walk_to * len) {
        return LocalStep::Drop;
    }
    LocalStep::Walk
}

/// Decide one movement query `from → to` (see module docs for the rule).
pub fn try_step<H: HeightField + ?Sized>(field: &H, from: Px, to: Px) -> StepOutcome {
    match try_step_local(field, from, to) {
        LocalStep::Walk => StepOutcome::Walk,
        LocalStep::Drop => match slide_to_rest(field, to) {
            Some(landing_px) => StepOutcome::Drop { landing_px },
            // Never drop into a pit/hole with no clear, escapable feet-box landing:
            // treat it as a wall instead of stranding the walker.
            None => StepOutcome::Blocked,
        },
        LocalStep::Blocked => StepOutcome::Blocked,
    }
}

/// Where a drop started and where it lands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropStart {
    pub from: Px,
    pub landing: Px,
}

/// Result of moving the explorer by a delta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveOutcome {
    pub pos: Px,
    pub drop: Option<DropStart>,
}

/// Half extents of the explorer's **9×5 px** feet box (matches the 20×32 pack sprite's
/// boots better than the old 8×4 box; walls now stop the feet at the visible boot edge).
pub const FEET_HALF_W: f32 = 4.5;
pub const FEET_HALF_H: f32 = 2.5;
/// Longest walker substep per axis in px (keeps rise/drop checks local; walls are caught
/// structurally, not by step size).
pub const MAX_SUBSTEP_PX: f32 = 2.0;

/// A feet-box corner vetoes a step only when the candidate step would bring it into
/// contact with a **cliff face** (a wall point by [`HeightField::is_cliff_at`]): some point
/// on the segment from the centre to the corner is a wall and `try_step` to the corner is
/// `Blocked`.
///
/// Walkable slopes (soft-hill banks, ramps, rolling hills) may lift a corner several
/// pixels above the centre; those are walkable ground, not walls, so they never stall the
/// walker. The centre's own [`try_step`] remains the authority for walls, cliffs, drops
/// and the step tolerance.
#[inline]
fn corner_wall<H: HeightField + ?Sized>(field: &H, centre: Px, corner: Px) -> bool {
    // A corner only vetoes when the feet box would climb into higher steep ground (a
    // wall). A corner hanging over a cliff edge (lower ground) is allowed to overhang:
    // the centre's own step resolves walking off the lip as a drop.
    if field.height_at(corner.x, corner.y) <= field.height_at(centre.x, centre.y) + 0.05 {
        return false;
    }
    if !segment_cliff_wall(field, centre, corner) {
        return false;
    }
    matches!(try_step_local(field, centre, corner), LocalStep::Blocked)
}

/// True when the four feet-box corners pass the newly-blocked-only rule for a `Walk`
/// centre step `from → candidate`: a corner vetoes only when it is a cliff-wall contact
/// at the candidate and the same relative corner was not already blocked at the old spot.
fn corners_clean<H: HeightField + ?Sized>(field: &H, from: Px, candidate: Px) -> bool {
    for (ox, oy) in [
        (-FEET_HALF_W, -FEET_HALF_H),
        (FEET_HALF_W, -FEET_HALF_H),
        (-FEET_HALF_W, FEET_HALF_H),
        (FEET_HALF_W, FEET_HALF_H),
    ] {
        let corner = Px::new(candidate.x + ox, candidate.y + oy);
        if !corner_wall(field, candidate, corner) {
            continue;
        }
        // A corner that was already blocked at the old centre (e.g. it overhung the high
        // ground above a cliff) never vetoes: moving away from a cliff must always stay
        // possible.
        let old_corner = Px::new(from.x + ox, from.y + oy);
        if !matches!(try_step_local(field, from, old_corner), LocalStep::Blocked) {
            return false;
        }
    }
    true
}

/// Axis-separated walking move without drops: the same centre + feet-box rules as
/// [`advance_explorer`]'s `Walk` substeps, stopping an axis when it is blocked. Returns
/// `None` if neither axis moved. Used to prove a landing has an exit.
fn walk_local<H: HeightField + ?Sized>(field: &H, from: Px, delta: (f32, f32)) -> Option<Px> {
    let mut pos = from;
    let mut walked = false;
    for (ax, ay) in [(delta.0, 0.0f32), (0.0, delta.1)] {
        let total = if ax != 0.0 { ax } else { ay };
        if total == 0.0 {
            continue;
        }
        let steps = ((total.abs() / MAX_SUBSTEP_PX).ceil() as i32).max(1);
        let step = total / steps as f32;
        for _ in 0..steps {
            let candidate = Px::new(
                pos.x + if ax != 0.0 { step } else { 0.0 },
                pos.y + if ay != 0.0 { step } else { 0.0 },
            );
            if !matches!(try_step_local(field, pos, candidate), LocalStep::Walk) {
                break;
            }
            if !corners_clean(field, pos, candidate) {
                break;
            }
            pos = candidate;
            walked = true;
        }
    }
    if walked { Some(pos) } else { None }
}

/// Move the explorer feet point by `delta` (dx, dy in world px), axis-separated with
/// substeps of at most [`MAX_SUBSTEP_PX`] per axis.
///
/// * A `Blocked` centre step ends only that axis, so the other axis still slides.
/// * A centre `Drop` ends the whole move at the landing point (`drop = Some`).
/// * After a `Walk` centre step the four feet-box corners are probed from the new
///   centre: a corner vetoes the substep only when it is a **newly** blocked cliff-face
///   corner ([`corner_wall`] at the candidate centre, and the same relative corner was
///   not already blocked at the old centre). Corners over lower ground or above
///   walkable slopes never veto.
pub fn advance_explorer<H: HeightField + ?Sized>(
    field: &H,
    from: Px,
    delta: (f32, f32),
) -> MoveOutcome {
    let mut pos = from;
    let mut drop = None;
    let axes = [(delta.0, 0.0f32), (0.0, delta.1)];
    'axes: for (ax, ay) in axes {
        let total = if ax != 0.0 { ax } else { ay };
        if total == 0.0 {
            continue;
        }
        let steps = ((total.abs() / MAX_SUBSTEP_PX).ceil() as i32).max(1);
        let step = total / steps as f32;
        for _ in 0..steps {
            let candidate = Px::new(
                pos.x + if ax != 0.0 { step } else { 0.0 },
                pos.y + if ay != 0.0 { step } else { 0.0 },
            );
            match try_step(field, pos, candidate) {
                StepOutcome::Blocked => break,
                StepOutcome::Drop { landing_px } => {
                    drop = Some(DropStart {
                        from: pos,
                        landing: landing_px,
                    });
                    pos = landing_px;
                    break 'axes;
                }
                StepOutcome::Walk => {
                    if corners_clean(field, pos, candidate) {
                        pos = candidate;
                    } else {
                        break;
                    }
                }
            }
        }
    }
    MoveOutcome { pos, drop }
}

// ============================================================================
// Synthetic test fields
// ============================================================================

/// `z = 0` everywhere.
pub struct FlatField;

impl HeightField for FlatField {
    fn height_at(&self, _x: f32, _y: f32) -> f32 {
        0.0
    }
}

/// A south-facing cliff at `y = y_cliff`: high ground north of it (z = height), low
/// ground south of it (z = 0), with a smooth `width` px transition.
pub struct CliffField {
    pub y_cliff: f32,
    pub height: f32,
    pub width: f32,
}

impl HeightField for CliffField {
    fn height_at(&self, x: f32, y: f32) -> f32 {
        let bend = 0.6 * (x * 0.07).sin();
        let t = ((y - self.y_cliff - bend) / self.width + 0.5).clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        self.height * (1.0 - s)
    }
}

/// A west-facing wall: walkable for x < x_wall, rises steeply at x = x_wall, with a
/// gentle cross slope so movement is never trivially flat.
pub struct SideWallField {
    pub x_wall: f32,
    pub height: f32,
    pub width: f32,
}

impl HeightField for SideWallField {
    fn height_at(&self, x: f32, y: f32) -> f32 {
        let t = ((x - self.x_wall) / self.width + 0.5).clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        s * self.height - 0.25 * y
    }
}

/// A walkable ramp: `z = slope · (plateau_y − y)` rising north, capped at `top`.
pub struct RampField {
    pub slope: f32,
    pub plateau_y: f32,
    pub top: f32,
}

impl HeightField for RampField {
    fn height_at(&self, _x: f32, y: f32) -> f32 {
        let rise = (self.plateau_y - y).max(0.0) * self.slope;
        rise.min(self.top)
    }
}

/// Rolling-hill field: smooth undulation with bounded gradient.
pub struct HillField {
    pub amp: f32,
    pub k: f32,
}

impl HeightField for HillField {
    fn height_at(&self, x: f32, y: f32) -> f32 {
        self.amp * (x * self.k).sin() * (y * self.k * 0.8).cos()
    }
}

