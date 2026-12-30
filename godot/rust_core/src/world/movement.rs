//! Explorer movement for the Godot world core.
//!
//! This mirrors what the Bevy adapter (`src/smooth_terrain/runtime.rs`) composes around the
//! crate's walker:
//!
//! * the pure terrain step is `terrain_smooth::advance_explorer` on the `HeightField` impl
//!   of `SmoothTerrain` (axis-separated ≤ 2 px substeps, 9×5 feet box, structural cliff
//!   walls, drops resolve to a landing at the cliff base);
//! * the adapter's `solid_blocked` test keeps the explorer out of prop-footprint ellipses
//!   (the 9×5 feet box tested against the ellipse expanded by the feet half extents;
//!   moving *away* from an ellipse is always allowed);
//! * the adapter's `advance_explorer_smooth` strategy: direct x-then-y step first (a clean
//!   drop is authoritative), then the alternate y-then-x order for diagonals, then a
//!   ±16°/±32° steering fan with axis-separated fallbacks, scored by progress along the
//!   intended direction minus an angle penalty.
//!
//! `terrain_smooth`'s `advance_explorer` is used unchanged; `steer_candidates`,
//! `solid_blocked`, `FEET_HALF_X/Y`, `STEER_ANGLES`, `STEER_ANGLE_PENALTY` and
//! `STEER_DIRECT_ACCEPT` are replicated from the Bevy adapter (they live in
//! `locomotion.rs` / `runtime.rs`, outside the std-only crate). Passing `steer = false`
//! collapses the strategy to exactly `advance_explorer` (plus collider refusal).

use terrain_smooth::{DropStart, MoveOutcome, Px, SmoothTerrain, advance_explorer};

/// Feet-box half extents used to expand prop collider ellipses (Bevy runtime `FEET_HALF_X/Y`).
pub const FEET_HALF_X: f32 = 4.5;
/// See [`FEET_HALF_X`].
pub const FEET_HALF_Y: f32 = 2.6;
/// Steering fan angles (radians): ±16° and ±32° (Bevy `STEER_ANGLES`).
pub const STEER_ANGLES: [f32; 4] = [0.28, -0.28, 0.56, -0.56];
/// Score penalty at the widest steer angle (Bevy `STEER_ANGLE_PENALTY`).
pub const STEER_ANGLE_PENALTY: f32 = 0.20;
/// Fraction of the requested step a clean direct step must cover to skip the fallbacks.
pub const STEER_DIRECT_ACCEPT: f32 = 0.90;

/// A solid prop footprint ellipse in world px (`x`, `y` = world base point, `rx`/`ry` =
/// radii before the feet-box expansion). Mirrors `SolidCollider` in the Bevy runtime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collider {
    pub x: f32,
    pub y: f32,
    pub rx: f32,
    pub ry: f32,
}

/// Result of one `move_explorer` call. See `WorldCore.move_explorer` for the GDScript
/// dictionary keys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveResult {
    /// Position the move started from.
    pub from: Px,
    /// Final feet point (after any drop landing).
    pub pos: Px,
    /// Requested displacement `(dx, dy)`.
    pub requested: (f32, f32),
    /// Cliff drop that ended the move early, if any.
    pub drop: Option<DropStart>,
    /// True when the exact requested displacement was not achieved (obstacle, wall, prop
    /// collider or a steering slide); false for a clean full step and for a drop.
    pub blocked: bool,
    /// Bitmask of axes whose requested displacement was not completed: bit 0 = x, bit 1 = y.
    pub blocked_axes: u8,
    /// True when at least one candidate step was refused because it entered (or pressed
    /// deeper into) a prop-footprint ellipse.
    pub collider_blocked: bool,
    /// True when the accepted move came from the alternate-order / steering-fan fallback
    /// rather than a clean direct step.
    pub steered: bool,
}

/// True when moving from `from` to `to` would enter (or press deeper into) a solid prop
/// footprint — exact copy of the Bevy runtime's `solid_blocked`: the player's feet box is
/// tested as the footprint ellipse expanded by the feet half extents. Moving *away* from
/// a footprint is always allowed, so spawning or teleporting inside a trunk can never trap
/// the explorer.
pub fn solid_blocked(colliders: &[Collider], from: Px, to: Px) -> bool {
    for c in colliders {
        if !(c.rx > 0.0 && c.ry > 0.0) {
            continue;
        }
        let rx = c.rx + FEET_HALF_X;
        let ry = c.ry + FEET_HALF_Y;
        let nx = (to.x - c.x) / rx;
        let ny = (to.y - c.y) / ry;
        let n2 = nx * nx + ny * ny;
        if n2 >= 1.0 {
            continue;
        }
        let ox = (from.x - c.x) / rx;
        let oy = (from.y - c.y) / ry;
        let o2 = ox * ox + oy * oy;
        if o2 >= 1.0 || n2 < o2 - 1e-6 {
            return true;
        }
    }
    false
}

struct SteerCandidate {
    step: (f32, f32),
    penalty: f32,
}

/// Mirror of the Bevy adapter's `steer_candidates`: the direct step first, then the ±16°/
/// ±32° fan, then axis-separated slide fallbacks for diagonal steps. Step lengths are
/// preserved; penalties are normalised so a full-length rotated step scores
/// `progress_fraction − penalty`.
fn steer_candidates(delta: (f32, f32)) -> Vec<SteerCandidate> {
    let len = (delta.0 * delta.0 + delta.1 * delta.1).sqrt();
    if !len.is_finite() || len <= 1.0e-6 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(7);
    out.push(SteerCandidate {
        step: delta,
        penalty: 0.0,
    });
    let max_angle = STEER_ANGLES
        .iter()
        .fold(0.0f32, |m, &a| m.max(a.abs()))
        .max(1.0e-3);
    for &angle in &STEER_ANGLES {
        let (s, c) = angle.sin_cos();
        let step = (delta.0 * c - delta.1 * s, delta.0 * s + delta.1 * c);
        out.push(SteerCandidate {
            step,
            penalty: STEER_ANGLE_PENALTY * angle.abs() / max_angle,
        });
    }
    if delta.0.abs() > 1.0e-6 && delta.1.abs() > 1.0e-6 {
        for step in [(delta.0, 0.0), (0.0, delta.1)] {
            let sl = (step.0 * step.0 + step.1 * step.1).sqrt();
            let cos = ((step.0 * delta.0 + step.1 * delta.1) / (sl * len)).clamp(-1.0, 1.0);
            let angle = cos.acos();
            out.push(SteerCandidate {
                step,
                penalty: STEER_ANGLE_PENALTY * (angle / max_angle).min(1.6),
            });
        }
    }
    out
}

/// Score `outcome` as a non-drop walk candidate (Bevy `consider_smooth_walk`).
fn consider(
    outcome: MoveOutcome,
    penalty: f32,
    colliders: &[Collider],
    from: Px,
    ref_dir: (f32, f32),
    len: f32,
    best: &mut Option<(f32, MoveOutcome)>,
    collider_blocked: &mut bool,
) {
    if outcome.drop.is_some() {
        return;
    }
    if solid_blocked(colliders, from, outcome.pos) {
        *collider_blocked = true;
        return;
    }
    let moved = (outcome.pos.x - from.x, outcome.pos.y - from.y);
    let score = (moved.0 * ref_dir.0 + moved.1 * ref_dir.1) / len - penalty;
    let replace = match *best {
        None => true,
        Some((best_score, _)) => score > best_score + 1.0e-4,
    };
    if replace {
        *best = Some((score, outcome));
    }
}

/// Complete a [`MoveResult`] from the accepted crate outcome.
fn finish(
    from: Px,
    delta: (f32, f32),
    outcome: MoveOutcome,
    steered: bool,
    collider_blocked: bool,
) -> MoveResult {
    let (blocked, blocked_axes) = if outcome.drop.is_some() {
        // A drop is a deliberate move ending in a fall, never a blocked step.
        (false, 0u8)
    } else {
        let mut axes = 0u8;
        if delta.0.abs() > 1.0e-6 && ((outcome.pos.x - from.x) - delta.0).abs() > 0.05 {
            axes |= 1;
        }
        if delta.1.abs() > 1.0e-6 && ((outcome.pos.y - from.y) - delta.1).abs() > 0.05 {
            axes |= 2;
        }
        (axes != 0, axes)
    };
    MoveResult {
        from,
        pos: outcome.pos,
        requested: delta,
        drop: outcome.drop,
        blocked,
        blocked_axes,
        collider_blocked,
        steered,
    }
}

/// Move the explorer feet point by `delta` from `from`, mirroring the Bevy adapter's
/// `advance_explorer_smooth` (terrain walker + prop-footprint colliders + steering fan).
///
/// * `colliders` — prop footprint ellipses in world px; an empty slice disables prop checks.
/// * `allow_fall` — when false, cliff drops are never taken (a Space hop in the air in the
///   Bevy runtime); the fallback search tries to slide along the ledge instead.
/// * `steer_dir` — optional intended direction `(x, y)` (world axes) for the steering fan
///   and score; defaults to the normalised `delta` (Bevy passes the held input direction).
/// * `steer` — false bypasses the steering composition entirely and returns exactly
///   `advance_explorer(terrain, from, delta)` (a landing/endpoint blocked by a collider is
///   refused and leaves the explorer at `from`).
///
/// Deterministic: pure functions of the terrain, the inputs and the collider list.
pub fn move_explorer(
    terrain: &SmoothTerrain,
    from: Px,
    delta: (f32, f32),
    colliders: &[Collider],
    allow_fall: bool,
    steer_dir: Option<(f32, f32)>,
    steer: bool,
) -> MoveResult {
    let len = (delta.0 * delta.0 + delta.1 * delta.1).sqrt();
    if !len.is_finite() || len <= 1.0e-6 || !from.x.is_finite() || !from.y.is_finite() {
        return MoveResult {
            from,
            pos: from,
            requested: delta,
            drop: None,
            blocked: false,
            blocked_axes: 0,
            collider_blocked: false,
            steered: false,
        };
    }

    if !steer {
        let direct = advance_explorer(terrain, from, delta);
        let dest = direct.drop.map_or(direct.pos, |d| d.landing);
        if solid_blocked(colliders, from, dest) {
            let blocked_axes = (if delta.0.abs() > 1.0e-6 { 1 } else { 0 })
                | (if delta.1.abs() > 1.0e-6 { 2 } else { 0 });
            return MoveResult {
                from,
                pos: from,
                requested: delta,
                drop: None,
                blocked: true,
                blocked_axes,
                collider_blocked: true,
                steered: false,
            };
        }
        if direct.drop.is_some() && !allow_fall {
            return MoveResult {
                from,
                pos: from,
                requested: delta,
                drop: None,
                blocked: false,
                blocked_axes: 0,
                collider_blocked: false,
                steered: false,
            };
        }
        return finish(from, delta, direct, false, false);
    }

    let ref_dir = match steer_dir {
        Some((sx, sy)) if sx.is_finite() && sy.is_finite() && sx * sx + sy * sy > 1.0e-8 => {
            let l = (sx * sx + sy * sy).sqrt();
            (sx / l, sy / l)
        }
        _ => (delta.0 / len, delta.1 / len),
    };

    let mut best: Option<(f32, MoveOutcome)> = None;
    let mut collider_blocked = false;

    // 1. Direct momentum step, x-then-y: a clear drop is authoritative.
    let direct = advance_explorer(terrain, from, delta);
    let direct_dest = direct.drop.map_or(direct.pos, |d| d.landing);
    let direct_clash = solid_blocked(colliders, from, direct_dest);
    if direct_clash {
        collider_blocked = true;
    }
    if direct.drop.is_some() {
        if allow_fall && !direct_clash {
            return finish(from, delta, direct, false, false);
        }
    } else if !direct_clash {
        let moved = ((direct.pos.x - from.x).powi(2) + (direct.pos.y - from.y).powi(2)).sqrt();
        if moved >= len * STEER_DIRECT_ACCEPT {
            return finish(from, delta, direct, false, false);
        }
        let score =
            ((direct.pos.x - from.x) * ref_dir.0 + (direct.pos.y - from.y) * ref_dir.1) / len;
        best = Some((score, direct));
    }

    // 2. Alternate y-then-x order for diagonal steps (drops never allowed here).
    if delta.0.abs() > 1.0e-6 && delta.1.abs() > 1.0e-6 {
        let first = advance_explorer(terrain, from, (0.0, delta.1));
        if first.drop.is_none() {
            let second = advance_explorer(terrain, first.pos, (delta.0, 0.0));
            consider(
                second,
                0.0,
                colliders,
                from,
                ref_dir,
                len,
                &mut best,
                &mut collider_blocked,
            );
        }
    }

    // 3. Steering fan around the intended direction at the same step length; every
    //    candidate is tried in both axis orders (drops are never selected here).
    for cand in steer_candidates((ref_dir.0 * len, ref_dir.1 * len)) {
        if cand.step.0 * cand.step.0 + cand.step.1 * cand.step.1 <= 1.0e-12 {
            continue;
        }
        let first = advance_explorer(terrain, from, cand.step);
        consider(
            first,
            cand.penalty,
            colliders,
            from,
            ref_dir,
            len,
            &mut best,
            &mut collider_blocked,
        );
        if cand.step.0.abs() > 1.0e-6 && cand.step.1.abs() > 1.0e-6 {
            let y_first = advance_explorer(terrain, from, (0.0, cand.step.1));
            if y_first.drop.is_none() {
                let second = advance_explorer(terrain, y_first.pos, (cand.step.0, 0.0));
                consider(
                    second,
                    cand.penalty,
                    colliders,
                    from,
                    ref_dir,
                    len,
                    &mut best,
                    &mut collider_blocked,
                );
            }
        }
    }

    match best {
        Some((_, outcome)) => finish(from, delta, outcome, true, collider_blocked),
        None => finish(
            from,
            delta,
            MoveOutcome { pos: from, drop: None },
            false,
            collider_blocked,
        ),
    }
}
