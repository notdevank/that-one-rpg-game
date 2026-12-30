//! Terrain-aware camera follow for the 3/4 height-projected world.
//!
//! The game renders ground and sprites with `screen = (x, y - z)`: climbing lifts the
//! player *up-screen*, while descending or dropping off a cliff moves them down-screen.
//! The camera must follow that projected feet position, not the ground-plane `y`.
//!
//! This module keeps the follow state and math pure (`Vec2` only) so the feel can be
//! unit-tested without a window or renderer. [`super::runtime::CameraRig`] owns the
//! whole-pixel presentation, zoom tween and resource wiring.
//!
//! Behavior:
//! * Target = the player's projected feet `(world_x, world_y - ground_z)`.
//! * Cosmetic `lift` (Space hop / cliff-fall arc) is ignored: the camera frames the ground
//!   path, so hops never bob the view and a fall's ground projection leads the eye.
//! * A small **vertical deadband** absorbs rolling-hill micro-relief and height steps; the
//!   horizontal axis stays centered on the projected player.
//! * Focus uses separate **critically damped springs** (x faster than y), giving
//!   frame-rate-independent, overshoot-free follow with smooth velocity continuity.
//! * **Look-ahead** is driven by the deadband-filtered anchor's screen velocity: 0.25 s
//!   horizontal (capped 24 px), 0.18 s vertical for climbs/falls (capped 12 px), smoothed
//!   at 7/s so direction changes ease instead of whipping.
//! * A **leash** caps how far the player can trail the camera (96 px horizontally,
//!   64 px vertically at 1×) so a big cliff drop drags the camera and never loses the
//!   sprite. A single-frame jump farther than 360 px is treated as an unannounced
//!   teleport and hard-cuts the rig.
//! * Framing offsets and spring time constants scale with `zoom_scale = 1 / smoothed_zoom`,
//!   keeping bias, deadband, look-ahead, trailing lag and leash a constant fraction of
//!   the viewport through the zoom tween and across zoom stops.
//! * State stays in floats; whole-pixel rounding happens only for presentation.

use bevy::math::Vec2;

/// Camera anchor sits this many virtual pixels north (above) of the explorer at 1× zoom:
/// the feet rest slightly below centre, leaving extra headroom above for cliff faces and
/// climbs. Scaled by `1 / zoom` so it stays constant on screen.
pub const CAMERA_Y_BIAS: f32 = 12.0;

/// Critically damped horizontal follow time (seconds at 1× zoom; scaled by `1 / zoom`).
/// Steady-state trailing at sprint speed (104 px/s) is about `104 * 0.10 ≈ 10 px` world,
/// which stays the same fraction of the viewport at every zoom stop.
pub const FOLLOW_SMOOTH_TIME_X: f32 = 0.10;
/// Critically damped vertical follow time (seconds at 1× zoom; scaled by `1 / zoom`).
/// Slightly slower than horizontal so rolling terrain and height steps do not pump the
/// view, while a steep climb still keeps the player well inside the 270 px view
/// (`224 px/s * 0.13 ≈ 29 px` at the extreme 104 px/s grounded climb with slope ≈ 1.15).
pub const FOLLOW_SMOOTH_TIME_Y: f32 = 0.13;

/// Half-height of the vertical deadband at 1× zoom (screen y, world px). Small terrain
/// undulations and sub-8 px height changes move the player inside the band without
/// dragging the camera; anything larger pushes the band and is followed.
pub const VERTICAL_DEADBAND: f32 = 8.0;

/// Horizontal look-ahead time: `vx * 0.25 s` leads the walk (17 px) and saturates at the
/// cap below during a sprint.
pub const LOOK_AHEAD_TIME_X: f32 = 0.25;
/// Horizontal look-ahead cap at 1× zoom (px).
pub const LOOK_AHEAD_MAX_X: f32 = 24.0;
/// Vertical look-ahead time for climbs and drops (shorter than horizontal: elevation
/// changes direction at ridges and cliff lips and should not whip the view).
pub const LOOK_AHEAD_TIME_Y: f32 = 0.18;
/// Vertical look-ahead cap at 1× zoom (px).
pub const LOOK_AHEAD_MAX_Y: f32 = 12.0;

/// Maximum horizontal distance (at 1× zoom) the player may trail the camera centre.
pub const LEASH_X: f32 = 96.0;
/// Maximum vertical distance (at 1× zoom) the player may trail the camera centre: ~24 %
/// of the 270 px view, so even a 168 px cliff drop keeps the sprite comfortably on screen.
pub const LEASH_Y: f32 = 64.0;

/// Low-pass rate (1/s) applied to the anchor's screen velocity before deriving look-ahead.
const ANCHOR_VELOCITY_RATE: f32 = 7.0;
/// Raw anchor velocity clamps (px/s) to keep a cliff-edge height step or frame hitch from
/// spiking the look-ahead.
const ANCHOR_VELOCITY_MAX: Vec2 = Vec2::new(240.0, 420.0);
/// Focus spring speed caps (px/s); generous enough for any walk, climb or cliff drop,
/// while preventing a huge error from building a runaway spring velocity.
const FOCUS_VELOCITY_MAX: Vec2 = Vec2::new(420.0, 640.0);
/// A target jump larger than this in one frame is treated as a teleport and hard-cuts.
/// Fallback only: real teleports call `CameraRig::snap_to`. 360 px is above the largest
/// single-step cliff-fall target move at the 0.1 s dt clamp, so a drop can never auto-cut.
const TELEPORT_SNAP_DISTANCE: f32 = 360.0;
/// Longest simulation step fed to the follow math (same clamp as the old camera).
const MAX_STEP_SECS: f32 = 0.1;

/// Camera focus at rest for a projected player position (`screen_target`, y DOWN).
/// The bias scales with `zoom_scale` (`1 / smoothed_zoom`).
pub fn rest_focus(screen_target: Vec2, zoom_scale: f32) -> Vec2 {
    screen_target - Vec2::new(0.0, CAMERA_Y_BIAS * zoom_scale)
}

/// Pure follow state for the terrain-aware camera.
#[derive(Clone, Copy, Debug)]
pub struct FollowState {
    /// Continuous camera centre in projected screen coordinates (y DOWN), including
    /// bias and look-ahead.
    focus: Vec2,
    /// Deadband-filtered projected player anchor (before bias and look-ahead).
    anchor: Vec2,
    /// Previous step's anchor, used to derive screen-space velocity.
    last_anchor: Vec2,
    /// Low-passed anchor velocity (px/s).
    anchor_velocity: Vec2,
    /// Critically damped spring velocity of the camera focus (px/s).
    focus_velocity: Vec2,
}

impl FollowState {
    /// Start focused on `screen_target` with all history cleared.
    pub fn new(screen_target: Vec2, zoom_scale: f32) -> Self {
        let focus = rest_focus(screen_target, zoom_scale);
        Self {
            focus,
            anchor: screen_target,
            last_anchor: screen_target,
            anchor_velocity: Vec2::ZERO,
            focus_velocity: Vec2::ZERO,
        }
    }

    /// Current continuous camera centre (projected screen coordinates).
    pub fn focus(&self) -> Vec2 {
        self.focus
    }

    /// Hard-cut to `screen_target` and clear all follow history (seed / biome teleport).
    pub fn snap(&mut self, screen_target: Vec2, zoom_scale: f32) {
        self.focus = rest_focus(screen_target, zoom_scale);
        self.anchor = screen_target;
        self.last_anchor = screen_target;
        self.anchor_velocity = Vec2::ZERO;
        self.focus_velocity = Vec2::ZERO;
    }

    /// Advance the follow by `dt` seconds toward the player's projected `screen_target`.
    ///
    /// `zoom_scale` is `1 / smoothed_zoom`: a value of `0.5` at 2× zoom, `2.0` at 0.5×.
    pub fn step(&mut self, dt: f32, screen_target: Vec2, zoom_scale: f32) {
        if !dt.is_finite() || !zoom_scale.is_finite() || zoom_scale <= 0.0 {
            return;
        }
        if !screen_target.is_finite() {
            return;
        }
        let dt = dt.clamp(0.0, MAX_STEP_SECS);
        if dt <= 0.0 {
            return;
        }

        // Safety hard cut for teleports/respawns that did not go through `snap`: no normal
        // walk, cliff drop or frame hitch moves the projected target this far in one step.
        if (screen_target - self.anchor).length_squared()
            > TELEPORT_SNAP_DISTANCE * TELEPORT_SNAP_DISTANCE
        {
            self.snap(screen_target, zoom_scale);
            return;
        }

        // Vertical deadband: only the overflow beyond the band moves the anchor. Small
        // height relief inside the band leaves the camera completely still.
        let deadband = VERTICAL_DEADBAND * zoom_scale;
        let dy = screen_target.y - self.anchor.y;
        if dy.abs() > deadband {
            self.anchor.y = screen_target.y - dy.signum() * deadband;
        }
        self.anchor.x = screen_target.x;

        // Eased look-ahead from the anchor's screen velocity (not the raw target): the
        // vertical deadband therefore also filters vertical look-ahead, and a cosmetic hop
        // or tiny terrain step never nudges the view.
        let raw_velocity = Vec2::new(
            ((self.anchor.x - self.last_anchor.x) / dt)
                .clamp(-ANCHOR_VELOCITY_MAX.x, ANCHOR_VELOCITY_MAX.x),
            ((self.anchor.y - self.last_anchor.y) / dt)
                .clamp(-ANCHOR_VELOCITY_MAX.y, ANCHOR_VELOCITY_MAX.y),
        );
        let velocity_k = 1.0 - (-ANCHOR_VELOCITY_RATE * dt).exp();
        self.anchor_velocity += (raw_velocity - self.anchor_velocity) * velocity_k;
        self.last_anchor = self.anchor;

        let lead = Vec2::new(
            (self.anchor_velocity.x * LOOK_AHEAD_TIME_X).clamp(
                -LOOK_AHEAD_MAX_X * zoom_scale,
                LOOK_AHEAD_MAX_X * zoom_scale,
            ),
            (self.anchor_velocity.y * LOOK_AHEAD_TIME_Y).clamp(
                -LOOK_AHEAD_MAX_Y * zoom_scale,
                LOOK_AHEAD_MAX_Y * zoom_scale,
            ),
        );
        let bias = CAMERA_Y_BIAS * zoom_scale;
        let goal = self.anchor + lead - Vec2::new(0.0, bias);

        // Separate critically damped springs per axis. The time constants scale with
        // `zoom_scale` too, so the world-space trailing lag halves at 2× (58 → 29 virtual-px
        // equivalent) and doubles at 0.5×: a sprint trails the same screen fraction at every
        // zoom stop, and the leash never nags during a max-slope descent when zoomed in.
        let smooth_time_x = FOLLOW_SMOOTH_TIME_X * zoom_scale;
        let smooth_time_y = FOLLOW_SMOOTH_TIME_Y * zoom_scale;
        self.focus.x = critically_damped(
            self.focus.x,
            goal.x,
            &mut self.focus_velocity.x,
            smooth_time_x,
            dt,
        );
        self.focus.y = critically_damped(
            self.focus.y,
            goal.y,
            &mut self.focus_velocity.y,
            smooth_time_y,
            dt,
        );
        self.focus_velocity = Vec2::new(
            self.focus_velocity
                .x
                .clamp(-FOCUS_VELOCITY_MAX.x, FOCUS_VELOCITY_MAX.x),
            self.focus_velocity
                .y
                .clamp(-FOCUS_VELOCITY_MAX.y, FOCUS_VELOCITY_MAX.y),
        );

        // Leash around the player's actual projected position: even a long cliff drop or
        // frame hitch can never push the sprite farther than this from the camera centre.
        let leash = Vec2::new(LEASH_X * zoom_scale, LEASH_Y * zoom_scale);
        self.focus.x = self
            .focus
            .x
            .clamp(screen_target.x - leash.x, screen_target.x + leash.x);
        self.focus.y = self
            .focus
            .y
            .clamp(screen_target.y - leash.y, screen_target.y + leash.y);
    }
}

/// Exact closed-form step of a critically damped spring toward a (piecewise-constant)
/// target. `smooth_time` is the time constant from the family used by Unity's SmoothDamp:
/// steady-state trailing under a ramp is `velocity * smooth_time`, and the motion settles
/// in roughly `3 * smooth_time` with no overshoot.
///
/// Solving the ODE exactly makes convergence identical at 30, 60, 144 or any other dt:
/// `x(t) = (x0 + (v0 + ω·x0)·t)·e^(−ω·t)`, `v(t) = (v0 − ω·(v0 + ω·x0)·t)·e^(−ω·t)`,
/// with `ω = 2 / smooth_time`.
fn critically_damped(
    current: f32,
    target: f32,
    velocity: &mut f32,
    smooth_time: f32,
    dt: f32,
) -> f32 {
    let smooth_time = smooth_time.max(1.0e-4);
    let omega = 2.0 / smooth_time;
    let x0 = current - target;
    let v0 = *velocity;
    let b = v0 + omega * x0;
    let decay = (-omega * dt).exp();
    let x = (x0 + b * dt) * decay;
    let v = (v0 - omega * b * dt) * decay;
    if x.is_finite() && v.is_finite() {
        *velocity = v;
        target + x
    } else {
        *velocity = 0.0;
        target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_to_rest(follow: &mut FollowState, target: Vec2, zoom_scale: f32, seconds: f32) {
        let steps = (seconds * 60.0).round() as usize;
        for _ in 0..steps {
            follow.step(1.0 / 60.0, target, zoom_scale);
        }
    }

    #[test]
    fn critically_damped_spring_is_frame_rate_independent() {
        let mut slow_x = 100.0f32;
        let mut slow_v = 0.0f32;
        for _ in 0..30 {
            slow_x = critically_damped(slow_x, 0.0, &mut slow_v, 0.13, 1.0 / 30.0);
        }
        let mut fast_x = 100.0f32;
        let mut fast_v = 0.0f32;
        for _ in 0..144 {
            fast_x = critically_damped(fast_x, 0.0, &mut fast_v, 0.13, 1.0 / 144.0);
        }
        assert!(
            (slow_x - fast_x).abs() < 1.0e-3,
            "same elapsed time must converge identically: 30 Hz {slow_x}, 144 Hz {fast_x}"
        );
        // Critically damped: never crosses the target from rest.
        assert!(slow_x >= 0.0, "no overshoot past target: {slow_x}");
    }

    #[test]
    fn follows_projected_climb_and_rests_within_the_bias_band() {
        let mut follow = FollowState::new(Vec2::ZERO, 1.0);
        let mut target = Vec2::ZERO;
        // 2 s climbing north at walk speed up a 1:1 ramp: ground y falls 68 px/s and z
        // rises 68 px/s, so the projected screen row falls 136 px/s (not 68).
        let steps = 120;
        for _ in 0..steps {
            target.y -= 136.0 / 60.0;
            follow.step(1.0 / 60.0, target, 1.0);
        }
        let mid_offset = (target.y - follow.focus().y).abs();
        assert!(
            mid_offset <= LEASH_Y + 0.01,
            "climb must stay inside the vertical leash: {mid_offset}"
        );
        assert!(
            follow.focus().y < target.y + CAMERA_Y_BIAS,
            "camera should be above the ground-plane position, following -z"
        );
        run_to_rest(&mut follow, target, 1.0, 2.0);
        let rest_offset = target.y - follow.focus().y;
        assert!(
            (CAMERA_Y_BIAS - VERTICAL_DEADBAND - 0.05..=CAMERA_Y_BIAS + VERTICAL_DEADBAND + 0.05)
                .contains(&rest_offset),
            "after a climb the player rests in the bias±deadband band, got {rest_offset}"
        );
    }

    #[test]
    fn vertical_deadband_absorbs_small_height_steps() {
        let start = Vec2::new(40.0, 120.0);
        let mut follow = FollowState::new(start, 1.0);
        let settled = follow.focus();
        // A 4 px vertical shift stays inside the 8 px deadband: neither the anchor, the
        // look-ahead nor the spring may move.
        let nudged = start + Vec2::new(0.0, -4.0);
        for _ in 0..60 {
            follow.step(1.0 / 60.0, nudged, 1.0);
        }
        assert_eq!(
            follow.focus(),
            settled,
            "4 px step must not move the camera"
        );
        // A 20 px step exceeds the band and is followed (anchored 8 px behind).
        let much_higher = start + Vec2::new(0.0, -20.0);
        run_to_rest(&mut follow, much_higher, 1.0, 2.0);
        assert!(
            (much_higher.y - follow.focus().y).abs() <= CAMERA_Y_BIAS + VERTICAL_DEADBAND + 0.1
        );
        assert!(
            follow.focus().y < start.y - 10.0,
            "a real climb must move the camera up-screen: {}",
            follow.focus().y
        );
    }

    #[test]
    fn cliff_drop_is_followed_without_losing_the_player_or_overshooting() {
        let plateau = 100.0;
        let start = Vec2::new(200.0, 300.0 - plateau);
        let mut follow = FollowState::new(start, 1.0);
        let mut target = start;
        let fall_px = 168.0;
        let fall_steps = 21; // 0.35 s at 60 Hz
        let mut max_offset = 0.0f32;
        for i in 1..=fall_steps {
            let t = i as f32 / fall_steps as f32;
            let eased = t * t * (3.0 - 2.0 * t);
            target.y = start.y + fall_px * eased;
            follow.step(1.0 / 60.0, target, 1.0);
            let offset = target.y - follow.focus().y;
            max_offset = max_offset.max(offset.abs());
            assert!(
                offset.abs() <= LEASH_Y + 0.01,
                "player left the vertical leash at fall step {i}: {offset}"
            );
        }
        assert!(
            follow.focus().y > start.y + 80.0,
            "camera must travel down with the fall, focus y {} (start {})",
            follow.focus().y,
            start.y
        );
        assert!(
            max_offset > 10.0,
            "a 168 px drop should visibly stretch the camera but stay leashed: {max_offset}"
        );
        run_to_rest(&mut follow, target, 1.0, 2.0);
        let rest_offset = target.y - follow.focus().y;
        assert!(
            (CAMERA_Y_BIAS - VERTICAL_DEADBAND - 0.05..=CAMERA_Y_BIAS + VERTICAL_DEADBAND + 0.05)
                .contains(&rest_offset),
            "after landing the player rests in the bias band, got {rest_offset}"
        );
        // No lingering bob or oscillation once settled.
        let settled = follow.focus();
        for _ in 0..30 {
            follow.step(1.0 / 60.0, target, 1.0);
        }
        assert!(
            (follow.focus() - settled).length() < 0.01,
            "camera must settle without residual oscillation: {:?} -> {:?}",
            settled,
            follow.focus()
        );
    }

    #[test]
    fn look_ahead_leads_motion_and_decays_after_stopping() {
        let mut follow = FollowState::new(Vec2::ZERO, 1.0);
        let mut target = Vec2::ZERO;
        for _ in 0..120 {
            target.x += 104.0 / 60.0;
            follow.step(1.0 / 60.0, target, 1.0);
        }
        let lead_x = follow.focus().x - target.x;
        assert!(lead_x > 2.0, "sprint should lead the player: {lead_x}");
        assert!(
            lead_x <= LOOK_AHEAD_MAX_X + 0.01,
            "horizontal lead must stay capped: {lead_x}"
        );
        // Reverse the input: the look-ahead velocity itself must ease across zero rather
        // than flipping sign in a single frame.
        let velocity_before = follow.anchor_velocity.x;
        target.x -= 104.0 / 60.0;
        follow.step(1.0 / 60.0, target, 1.0);
        let velocity_after = follow.anchor_velocity.x;
        assert!(
            velocity_after < velocity_before && velocity_after > 0.0,
            "reversal must ease the lead velocity, not snap it: {velocity_before} -> {velocity_after}"
        );
        assert!(
            (velocity_before - velocity_after).abs() < velocity_before * 0.5,
            "one frame of reversal should only ease the lead partway"
        );
        // Keep holding the reverse direction until the lead has crossed zero and the
        // camera is genuinely following the new direction.
        for _ in 0..90 {
            target.x -= 104.0 / 60.0;
            follow.step(1.0 / 60.0, target, 1.0);
        }
        assert!(
            follow.focus().x < target.x,
            "camera must lead in the reversed direction after easing: focus {} target {}",
            follow.focus().x,
            target.x
        );
        // Standing still eventually removes the look-ahead offset.
        run_to_rest(&mut follow, target, 1.0, 2.0);
        assert!((follow.focus().x - target.x).abs() < 0.1);
    }

    #[test]
    fn snap_resets_history_and_far_jumps_hard_cut() {
        let mut follow = FollowState::new(Vec2::ZERO, 1.0);
        let mut target = Vec2::ZERO;
        for _ in 0..60 {
            target.x += 1.0;
            follow.step(1.0 / 60.0, target, 1.0);
        }
        // Explicit teleport: instant rest focus, zero leftover velocity.
        let teleport_target = Vec2::new(-800.0, 420.0);
        follow.snap(teleport_target, 1.0);
        assert_eq!(follow.focus(), rest_focus(teleport_target, 1.0));
        let snapped = follow.focus();
        for _ in 0..30 {
            follow.step(1.0 / 60.0, teleport_target, 1.0);
        }
        assert_eq!(follow.focus(), snapped, "no drift after an explicit snap");

        // Unannounced jump > 360 px in one frame: auto hard-cut, no cross-map glide.
        let far = Vec2::new(900.0, -900.0);
        follow.step(1.0 / 60.0, far, 1.0);
        assert_eq!(follow.focus(), rest_focus(far, 1.0));

        // Zoom scale halves the bias at 2× zoom.
        follow.snap(Vec2::new(10.0, 20.0), 0.5);
        assert_eq!(follow.focus(), Vec2::new(10.0, 20.0 - CAMERA_Y_BIAS * 0.5));
    }

    #[test]
    fn zoom_scale_keeps_framing_proportional() {
        // At 2× zoom the view is half as tall in world px, so the leash and deadband must
        // halve too; the player still stays the same fraction of the viewport away.
        let mut follow = FollowState::new(Vec2::new(0.0, 0.0), 0.5);
        assert_eq!(follow.focus(), Vec2::new(0.0, -CAMERA_Y_BIAS * 0.5));
        let mut target = Vec2::new(0.0, 0.0);
        let mut moved = 0.0f32;
        for _ in 0..21 {
            target.y += 168.0 / 21.0;
            follow.step(1.0 / 60.0, target, 0.5);
            assert!(
                (target.y - follow.focus().y).abs() <= LEASH_Y * 0.5 + 0.01,
                "leash must scale by 1/zoom"
            );
            moved = moved.max((follow.focus().y + CAMERA_Y_BIAS * 0.5).abs());
        }
        assert!(
            moved > 80.0,
            "camera must follow the drop at 2× zoom: moved {moved}"
        );
        // A 2 px nudge stays inside the 4 px deadband at 2× (whereas at 1× it is 8 px).
        let mut zoomed = FollowState::new(Vec2::ZERO, 0.5);
        let rest = zoomed.focus();
        zoomed.step(1.0 / 60.0, Vec2::new(0.0, -2.0), 0.5);
        assert_eq!(zoomed.focus(), rest, "2 px stays inside the 2× deadband");
        // At 0.5× zoom the deadband doubles (16 px), so a 10 px step is absorbed.
        let mut wide = FollowState::new(Vec2::ZERO, 2.0);
        let wide_rest = wide.focus();
        wide.step(1.0 / 60.0, Vec2::new(0.0, -10.0), 2.0);
        assert_eq!(
            wide.focus(),
            wide_rest,
            "10 px stays inside the 0.5× deadband"
        );
    }

    #[test]
    fn zoom_scaling_keeps_screen_trailing_constant_on_a_sprint_descent() {
        // Sprint-descending: projected feet move +200 px/s down-screen. Measure how far the
        // player trails the camera in *virtual pixels* (`world px / zoom_scale`) at 1×, 2×
        // and 0.5× zoom. The deadband, look-ahead, spring lag and leash must all keep the
        // same screen fraction, so the virtual-pixel trailing stays nearly identical.
        fn trailing_virtual_px(zoom_scale: f32) -> f32 {
            let mut follow = FollowState::new(Vec2::ZERO, zoom_scale);
            let mut target = Vec2::ZERO;
            for _ in 0..180 {
                target.y += 200.0 / 60.0;
                follow.step(1.0 / 60.0, target, zoom_scale);
            }
            (target.y - follow.focus().y) / zoom_scale
        }
        let at_1x = trailing_virtual_px(1.0);
        let at_2x = trailing_virtual_px(0.5);
        let at_half = trailing_virtual_px(2.0);
        assert!(
            (at_1x - at_2x).abs() < 2.5,
            "2× trailing must match 1× on screen: 1× {at_1x}, 2× {at_2x}"
        );
        assert!(
            (at_1x - at_half).abs() < 2.5,
            "0.5× trailing must match 1× on screen: 1× {at_1x}, 0.5× {at_half}"
        );
        assert!(
            at_2x <= LEASH_Y + 0.1,
            "2× max-slope descent must stay inside the screen-proportional leash: {at_2x}"
        );
    }

    #[test]
    fn follow_is_frame_rate_independent_on_a_moving_climb() {
        fn simulate(dt: f32) -> Vec2 {
            let mut follow = FollowState::new(Vec2::ZERO, 1.0);
            let total = 2.0f32;
            let steps = (total / dt).round() as usize;
            let mut target = Vec2::ZERO;
            for _ in 0..steps {
                // Diagonal sprint across a slope: projected feet move (+90, -150) px/s.
                target += Vec2::new(90.0, -150.0) * dt;
                follow.step(dt, target, 1.0);
            }
            follow.focus() - target
        }
        let slow = simulate(1.0 / 30.0);
        let medium = simulate(1.0 / 60.0);
        let fast = simulate(1.0 / 144.0);
        assert!(
            (slow - fast).length() < 3.0,
            "30 Hz vs 144 Hz drift should be small: slow {slow:?}, fast {fast:?}"
        );
        assert!(
            (medium - fast).length() < 1.5,
            "60 Hz vs 144 Hz drift should be small: medium {medium:?}, fast {fast:?}"
        );
    }
}
