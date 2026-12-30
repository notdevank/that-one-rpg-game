//! Procedural ground locomotion for the rough heightfield explorer.
//!
//! Pure math (no ECS or world queries): `runtime::move_explorer` samples the terrain and
//! feeds this model, then lets the engine's continuous walker resolve collisions.
//!
//! * **Velocity, not instant steps**: keys set a desired ground velocity; the actual
//!   velocity follows it exponentially. Acceleration (`18 /s`, ~95 % in 0.17 s) makes
//!   starts and 90°/180° turns lean into motion, and braking (`26 /s`, ~0.12 s) lets the
//!   explorer settle instead of stopping on a dime. Everything is frame-rate independent.
//! * **Slope-aware pacing**: the terrain gradient along the travel direction gives an
//!   uphill slowdown and a small downhill boost, smoothed at `7 /s` so rough slopes never
//!   chatter the speed.
//! * **Airborne momentum**: a hop keeps the launch horizontal velocity. Held input only
//!   steers gently (`9 /s`; from rest it eases toward 70 % of base speed), no input just
//!   applies light `0.6 /s` air drag, and ground slope/water multipliers never boost or
//!   clamp the speed mid-air.
//! * **Procedural gait**: Walk ↔ Run follows the actual input-driven speed with
//!   hysteresis (enter Run at 86 px/s, leave at 80 px/s — above the 76.2 px/s fastest
//!   possible downhill walk, so releasing Shift down a slope can never latch Run).
//!   Sprinting from rest starts in Walk and eases into Run; steep climbs or deep wading
//!   drop back to Walk instead of playing a slow-motion run.
//! * **Terrain-aware stride**: [`stride_distance`] weights the vertical part of the
//!   actual path so a climb advances the distance-synced 6-frame stride faster (shorter,
//!   quicker steps on a ramp), while a descent only lightens the weight (longer strides,
//!   not a frantic spin). Footfalls and dust follow the same surface-aware cadence.
//! * **Rough-contour steering**: [`steer_candidates`] offers the direct step first, then
//!   ±16° / ±32° rotations and axis-slide fallbacks. `runtime` tries these through the
//!   normal walker only when the direct step is clipped, scoring progress along the
//!   intended direction against a small angle penalty. Cliffs/drops stay one-way walls:
//!   only the direct step may start a fall, never an auto-steered candidate.

use bevy::math::Vec2;

/// Velocity approach rate while accelerating or turning (1/s). 95 % of the target speed
/// is reached in `ln(20) / 18 ≈ 0.17 s`.
pub const ACCEL_RATE: f32 = 18.0;
/// Velocity decay rate with no input (1/s). 95 % of the momentum is gone in ~0.12 s.
pub const BRAKE_RATE: f32 = 26.0;
/// Air control rate while hopping with input held (1/s): steering eases direction and
/// builds from-rest drift without snapping the launch momentum.
pub const AIR_CONTROL_RATE: f32 = 9.0;
/// Minimum airborne target speed as a fraction of base speed when starting from rest.
pub const AIR_START_SPEED_FRACTION: f32 = 0.70;
/// Light air drag with no input (1/s): a hop carries its horizontal momentum.
pub const AIR_DRAG_RATE: f32 = 0.6;
/// Low-pass rate for the terrain slope speed factor (1/s).
pub const SLOPE_RATE: f32 = 7.0;
/// Uphill speed loss per unit of gradient along the travel direction.
pub const UPHILL_SLOWDOWN: f32 = 0.26;
/// Downhill speed gain per unit of gradient along the travel direction.
pub const DOWNHILL_BOOST: f32 = 0.08;
/// Slowest slope speed factor (steep uphill).
pub const SLOPE_SPEED_MIN: f32 = 0.68;
/// Fastest slope speed factor (steep downhill).
pub const SLOPE_SPEED_MAX: f32 = 1.12;
/// Actual input-driven speed at which a held sprint enters the Run gait.
pub const RUN_ENTER_SPEED: f32 = 86.0;
/// Actual speed below which the Run gait falls back to Walk. Must stay above the fastest
/// possible downhill walk (`WALK_SPEED * SLOPE_SPEED_MAX = 76.16 px/s`).
pub const RUN_EXIT_SPEED: f32 = 80.0;
/// Speeds below this snap to rest while braking, so the explorer never creeps forever.
pub const STOP_SPEED: f32 = 0.5;
/// Extra stride distance from descending (fraction of the surface-minus-ground excess);
/// uphill uses the full excess, downhill only this weight.
pub const DOWNHILL_STRIDE_WEIGHT: f32 = 0.35;

/// Rotation offsets (radians) tried after the direct step when it is clipped or blocked:
/// ±16° and ±32°. Small enough to feel like sliding along a rough contour, not pathing.
pub const STEER_ANGLES: [f32; 4] = [0.28, -0.28, 0.56, -0.56];
/// Score penalty at the widest steer angle; scaled linearly by angle.
pub const STEER_ANGLE_PENALTY: f32 = 0.20;
/// Fraction of the requested step length a clean direct step must cover to be returned
/// immediately without trying any steered candidates or alternate axis order.
pub const STEER_DIRECT_ACCEPT: f32 = 0.90;

/// One candidate movement step for rough-terrain steering.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SteerCandidate {
    /// World-plane step to hand to the walker.
    pub step: Vec2,
    /// Score penalty for how far this candidate turns away from the direct input.
    pub penalty: f32,
    /// True only for the direct (unrotated) step; a drop is allowed only from this one.
    pub direct: bool,
}

/// One frame of tentative displacement `delta` produces the direct step followed by the
/// rotated steering fan and, for diagonal input, x-only / y-only prop-slide fallbacks.
/// Step lengths are preserved; the penalty is normalized so a full-speed rotated step
/// scores `progress_fraction - penalty`.
pub fn steer_candidates(delta: Vec2) -> Vec<SteerCandidate> {
    let len = delta.length();
    if !len.is_finite() || len <= 1.0e-6 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(7);
    out.push(SteerCandidate {
        step: delta,
        penalty: 0.0,
        direct: true,
    });
    let max_angle = STEER_ANGLES
        .iter()
        .fold(0.0f32, |m, &a| m.max(a.abs()))
        .max(1.0e-3);
    for &angle in &STEER_ANGLES {
        let (s, c) = angle.sin_cos();
        let step = Vec2::new(delta.x * c - delta.y * s, delta.x * s + delta.y * c);
        out.push(SteerCandidate {
            step,
            penalty: STEER_ANGLE_PENALTY * angle.abs() / max_angle,
            direct: false,
        });
    }
    // Axis-separated slide fallback (the old controller's prop slide): only meaningful
    // for diagonal steps, where one axis may be free while the other is blocked.
    if delta.x.abs() > 1.0e-6 && delta.y.abs() > 1.0e-6 {
        for step in [Vec2::new(delta.x, 0.0), Vec2::new(0.0, delta.y)] {
            let cos = (step.dot(delta) / (step.length() * len)).clamp(-1.0, 1.0);
            let angle = cos.acos();
            out.push(SteerCandidate {
                step,
                penalty: STEER_ANGLE_PENALTY * (angle / max_angle).min(1.6),
                direct: false,
            });
        }
    }
    out
}

/// Slope speed factor for a terrain gradient (`dz/dx`, `dz/dy`) and normalized travel
/// direction: slower uphill, slightly faster downhill, clamped to
/// [`SLOPE_SPEED_MIN`]..[`SLOPE_SPEED_MAX`].
pub fn slope_factor_target(gradient: Vec2, dir: Vec2) -> f32 {
    if !gradient.is_finite() || !dir.is_finite() || dir.length_squared() <= 1.0e-8 {
        return 1.0;
    }
    let dir = dir.normalize();
    let along = gradient.dot(dir).clamp(-1.5, 1.5);
    let factor = if along >= 0.0 {
        1.0 - UPHILL_SLOWDOWN * along
    } else {
        1.0 + DOWNHILL_BOOST * (-along)
    };
    factor.clamp(SLOPE_SPEED_MIN, SLOPE_SPEED_MAX)
}

/// Surface-aware stride distance for the distance-synced Walk/Run/Swim cycles. Uphill
/// uses the full 3D path length; downhill only [`DOWNHILL_STRIDE_WEIGHT`] of the excess
/// over ground distance. `dz` is the signed height change in px.
pub fn stride_distance(ground_delta: Vec2, dz: f32) -> f32 {
    let ground = ground_delta.length();
    if !ground.is_finite() || ground <= 1.0e-6 {
        return 0.0;
    }
    let dz = if dz.is_finite() {
        dz.clamp(-64.0, 64.0)
    } else {
        0.0
    };
    let surface = (ground * ground + dz * dz).sqrt();
    let extra = (surface - ground).max(0.0);
    let weighted = if dz >= 0.0 {
        extra
    } else {
        extra * DOWNHILL_STRIDE_WEIGHT
    };
    ground + weighted
}

/// Procedural ground-locomotion state carried by the explorer. Teleports, landings and
/// fall starts call [`stop`](Self::stop); normal movement calls [`integrate`](Self::integrate)
/// and then [`confirm_walk`](Self::confirm_walk) with the actual input-driven displacement.
#[derive(Clone, Copy, Debug)]
pub struct LocomotionState {
    /// Input-driven ground velocity in world px/s (collision-reflected). River drift is
    /// applied separately by the runtime so currents never accumulate here.
    pub velocity: Vec2,
    /// Smoothed terrain slope speed factor (`1.0` on flat ground).
    pub slope_factor: f32,
    /// Run/Walk gait hysteresis flag (see [`update_gait`](Self::update_gait)).
    pub running: bool,
}

impl Default for LocomotionState {
    fn default() -> Self {
        Self {
            velocity: Vec2::ZERO,
            slope_factor: 1.0,
            running: false,
        }
    }
}

impl LocomotionState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Full reset for seed/biome teleport or respawn.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Hard stop for cliff-drop starts/landings, typing in the seed prompt, or a blocked
    /// hop: no residual velocity, slope factor or Run gait survives.
    pub fn stop(&mut self) {
        self.velocity = Vec2::ZERO;
        self.slope_factor = 1.0;
        self.running = false;
    }

    /// Current input-driven speed in px/s.
    pub fn speed(&self) -> f32 {
        self.velocity.length()
    }

    /// Integrate one frame of input-driven locomotion toward `dir * speed`.
    ///
    /// `gradient` is the terrain gradient at the feet and `grounded` is false during a
    /// cosmetic hop: airborne motion preserves the launch momentum, only steers gently
    /// toward held input, and ignores the ground slope / water speed multipliers (the
    /// caller still passes the dry base `speed`). Returns the tentative ground-plane
    /// displacement for this frame *before* collision resolution; call
    /// [`confirm_walk`](Self::confirm_walk) with what actually happened.
    pub fn integrate(
        &mut self,
        dt: f32,
        dir: Vec2,
        speed: f32,
        gradient: Vec2,
        grounded: bool,
    ) -> Vec2 {
        if !dt.is_finite() || dt <= 0.0 {
            return Vec2::ZERO;
        }
        let dt = dt.min(0.1);
        if !dir.is_finite() {
            return Vec2::ZERO;
        }
        let dir = if dir.length_squared() > 1.0e-8 {
            dir.normalize()
        } else {
            Vec2::ZERO
        };
        let speed = if speed.is_finite() {
            speed.max(0.0)
        } else {
            0.0
        };

        let slope_k = 1.0 - (-SLOPE_RATE * dt).exp();
        if !grounded {
            // Airborne: keep horizontal momentum. Held input rotates the velocity heading
            // toward the held direction at a gentle rate without shrinking its magnitude
            // (and only eases up to a small start-from-rest floor); no input applies light
            // air drag. Ground slope/water pacing never boosts or clamps mid-air speed.
            self.slope_factor += (1.0 - self.slope_factor) * slope_k;
            let steer_k = 1.0 - (-AIR_CONTROL_RATE * dt).exp();
            if dir != Vec2::ZERO {
                let speed_now = self.velocity.length();
                let floor = speed * AIR_START_SPEED_FRACTION;
                let target_mag = speed_now.max(floor);
                if speed_now > 1.0e-4 {
                    let heading = self.velocity / speed_now;
                    let angle = heading.perp_dot(dir).atan2(heading.dot(dir));
                    let (s, c) = (angle * steer_k).sin_cos();
                    let new_heading =
                        Vec2::new(heading.x * c - heading.y * s, heading.x * s + heading.y * c);
                    self.velocity = new_heading * (speed_now + (target_mag - speed_now) * steer_k);
                } else {
                    self.velocity = dir * (floor * steer_k);
                }
            } else {
                self.velocity *= (-AIR_DRAG_RATE * dt).exp();
            }
            return self.velocity * dt;
        }

        // Slope factor follows the intended heading, or the residual velocity heading
        // while braking, and is low-passed so rough micro-slopes do not chatter speed.
        let heading = if dir != Vec2::ZERO {
            dir
        } else if self.velocity.length_squared() > 1.0e-8 {
            self.velocity.normalize()
        } else {
            Vec2::ZERO
        };
        let target_factor = if heading != Vec2::ZERO && gradient.is_finite() {
            slope_factor_target(gradient, heading)
        } else {
            1.0
        };
        self.slope_factor += (target_factor - self.slope_factor) * slope_k;

        let desired = dir * (speed * self.slope_factor);
        let rate = if desired.length_squared() > 0.0 {
            ACCEL_RATE
        } else {
            BRAKE_RATE
        };
        let velocity_k = 1.0 - (-rate * dt).exp();
        self.velocity += (desired - self.velocity) * velocity_k;
        if desired == Vec2::ZERO && self.velocity.length_squared() < STOP_SPEED * STOP_SPEED {
            self.velocity = Vec2::ZERO;
        }
        self.velocity * dt
    }

    /// Reconcile the velocity with the actual input-driven displacement after collision
    /// and steering: a blocked step brings velocity toward zero, a clipped step becomes
    /// the true slide velocity, and an unimpeded step leaves the integrated velocity
    /// essentially unchanged. `walk_delta` must exclude river-current drift.
    pub fn confirm_walk(&mut self, dt: f32, walk_delta: Vec2) {
        if !dt.is_finite() || dt <= 0.0 || !walk_delta.is_finite() {
            return;
        }
        self.velocity = walk_delta / dt.max(1.0e-4);
        if self.velocity.length_squared() < STOP_SPEED * STOP_SPEED {
            self.velocity = Vec2::ZERO;
        }
    }

    /// Update the Walk/Run gait from actual input-driven speed and sprint intent.
    /// Run requires a held sprint and `speed >= RUN_ENTER_SPEED`; once running it holds
    /// until speed falls below `RUN_EXIT_SPEED` (even if Shift was released or a slope
    /// slowed the explorer), which gives a soft walk ↔ run handover without flicker.
    pub fn update_gait(&mut self, speed: f32, sprint_intent: bool) -> bool {
        if sprint_intent && speed >= RUN_ENTER_SPEED {
            self.running = true;
        }
        if speed < RUN_EXIT_SPEED {
            self.running = false;
        }
        self.running
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn run_moving(state: &mut LocomotionState, dir: Vec2, speed: f32, seconds: f32) -> f32 {
        let steps = (seconds / DT).round() as usize;
        let mut moved = 0.0f32;
        for _ in 0..steps {
            let step = state.integrate(DT, dir, speed, Vec2::ZERO, true);
            state.confirm_walk(DT, step);
            moved += step.length();
        }
        moved
    }

    #[test]
    fn acceleration_and_braking_are_smooth_and_frame_rate_independent() {
        fn speed_after(dt: f32, seconds: f32, input: bool) -> f32 {
            let mut state = LocomotionState::new();
            let steps = (seconds / dt).round() as usize;
            for _ in 0..steps {
                let dir = if input {
                    Vec2::new(1.0, 0.0)
                } else {
                    Vec2::ZERO
                };
                let step = state.integrate(dt, dir, 68.0, Vec2::ZERO, true);
                state.confirm_walk(dt, step);
            }
            state.speed()
        }
        // First frame is far below top speed: no instant snap to 68 px/s.
        let first = speed_after(DT, DT, true);
        assert!(first > 0.0 && first < 68.0 * 0.35, "first frame {first}");
        // 0.2 s in: still accelerating but most of the way there.
        let at_200ms = speed_after(DT, 0.20, true);
        assert!(
            at_200ms > 60.0 && at_200ms < 68.0,
            "200 ms speed {at_200ms}"
        );
        // Same elapsed time at 144 Hz vs 60 Hz gives the same speed.
        let slow = speed_after(1.0 / 60.0, 0.20, true);
        let fast = speed_after(1.0 / 144.0, 0.20, true);
        assert!(
            (slow - fast).abs() < 0.15,
            "frame-rate independence: 60 Hz {slow}, 144 Hz {fast}"
        );
        // Releasing input brakes to a complete stop (and stays there).
        let mut state = LocomotionState::new();
        run_moving(&mut state, Vec2::X, 68.0, 0.5);
        assert!((state.speed() - 68.0).abs() < 0.05);
        for _ in 0..30 {
            let step = state.integrate(DT, Vec2::ZERO, 68.0, Vec2::ZERO, true);
            state.confirm_walk(DT, step);
        }
        assert_eq!(state.velocity, Vec2::ZERO, "braking must settle at rest");
        let stop_distance = {
            let mut state = LocomotionState::new();
            run_moving(&mut state, Vec2::X, 104.0, 0.6);
            let mut dist = 0.0;
            for _ in 0..30 {
                let step = state.integrate(DT, Vec2::ZERO, 104.0, Vec2::ZERO, true);
                state.confirm_walk(DT, step);
                dist += step.length();
            }
            dist
        };
        assert!(
            stop_distance < 8.0,
            "sprint glide should be short (~4 px), got {stop_distance}"
        );
    }

    #[test]
    fn reversal_eases_through_zero_and_stays_bounded() {
        let mut state = LocomotionState::new();
        run_moving(&mut state, Vec2::X, 104.0, 0.6);
        assert!(state.velocity.x > 100.0);
        // Reverse input: the velocity must still point right for the first frame (no
        // instant flip), pass through zero, and never exceed the target speed.
        let step = state.integrate(DT, Vec2::new(-1.0, 0.0), 104.0, Vec2::ZERO, true);
        state.confirm_walk(DT, step);
        assert!(
            state.velocity.x > 0.0,
            "one frame must not flip velocity: {:?}",
            state.velocity
        );
        let mut crossed = false;
        for _ in 0..30 {
            let step = state.integrate(DT, Vec2::new(-1.0, 0.0), 104.0, Vec2::ZERO, true);
            state.confirm_walk(DT, step);
            assert!(state.velocity.x >= -104.1);
            if state.velocity.x < 0.0 {
                crossed = true;
            }
        }
        assert!(crossed, "velocity must reverse within half a second");
        assert!(
            (state.velocity.x + 104.0).abs() < 0.1,
            "settles at reverse speed"
        );
    }

    #[test]
    fn slope_factor_slows_uphill_boosts_downhill_and_smooths() {
        let uphill = Vec2::new(0.8, 0.0);
        assert!(
            (slope_factor_target(Vec2::new(0.8, 0.0), Vec2::X) - (1.0 - UPHILL_SLOWDOWN * 0.8))
                .abs()
                < 1e-5
        );
        assert!(
            (slope_factor_target(Vec2::new(0.8, 0.0), -Vec2::X) - (1.0 + DOWNHILL_BOOST * 0.8))
                .abs()
                < 1e-5
        );
        // Flat and invalid inputs stay neutral.
        assert_eq!(slope_factor_target(Vec2::ZERO, Vec2::X), 1.0);
        assert_eq!(slope_factor_target(Vec2::new(1.0, 0.0), Vec2::ZERO), 1.0);
        // Clamped at both extremes.
        assert_eq!(
            slope_factor_target(Vec2::new(10.0, 0.0), Vec2::X),
            SLOPE_SPEED_MIN
        );
        assert_eq!(
            slope_factor_target(Vec2::new(10.0, 0.0), -Vec2::X),
            SLOPE_SPEED_MAX
        );

        // The factor is low-passed (does not jump on the first uphill frame) and the
        // steady uphill speed is slower than flat.
        let mut flat = LocomotionState::new();
        let mut hill = LocomotionState::new();
        run_moving(&mut flat, Vec2::X, 68.0, 1.0);
        for _ in 0..60 {
            let step = hill.integrate(DT, Vec2::X, 68.0, uphill, true);
            hill.confirm_walk(DT, step);
        }
        assert!(
            hill.speed() < flat.speed() - 12.0,
            "uphill must slow the steady speed: flat {}, uphill {}",
            flat.speed(),
            hill.speed()
        );
        // At 60 Hz, after 0.2 s, the smoothed factor is near (not instantly at) the target
        // and lies between 1.0 and the raw target.
        let mut fresh = LocomotionState::new();
        let raw = slope_factor_target(uphill, Vec2::X);
        for _ in 0..12 {
            let step = fresh.integrate(DT, Vec2::X, 68.0, uphill, true);
            fresh.confirm_walk(DT, step);
        }
        assert!(fresh.slope_factor < 1.0 && fresh.slope_factor > raw);
        // Airborne hops ignore the slope factor.
        let mut air = LocomotionState::new();
        for _ in 0..30 {
            let step = air.integrate(DT, Vec2::X, 68.0, uphill, false);
            air.confirm_walk(DT, step);
        }
        assert!((air.slope_factor - 1.0).abs() < 1e-3);
    }

    #[test]
    fn walk_run_gait_uses_hysteresis() {
        let mut state = LocomotionState::new();
        assert!(
            !state.update_gait(85.9, true),
            "below enter threshold stays Walk"
        );
        assert!(
            state.update_gait(RUN_ENTER_SPEED, true),
            "enter Run at RUN_ENTER_SPEED"
        );
        assert!(
            state.update_gait(82.0, true),
            "hysteresis holds Run above exit"
        );
        assert!(
            state.update_gait(82.0, false),
            "releasing Shift holds Run until slow"
        );
        assert!(
            !state.update_gait(RUN_EXIT_SPEED - 0.1, false),
            "below exit threshold falls back to Walk"
        );
        assert!(
            !state.update_gait(90.0, false),
            "Run never enters without sprint intent"
        );
        assert!(state.update_gait(90.0, true));
        // Fastest possible downhill walk must always fall back to Walk, never latch Run.
        let fastest_walk = 68.0 * SLOPE_SPEED_MAX;
        assert!(fastest_walk < RUN_EXIT_SPEED);
        assert!(state.update_gait(fastest_walk, false) == false);
        state.stop();
        assert!(!state.running && state.velocity == Vec2::ZERO);
    }

    #[test]
    fn airborne_hop_preserves_momentum_and_steers_gently() {
        // Enter the air at a full sprint.
        let mut state = LocomotionState::new();
        run_moving(&mut state, Vec2::X, 104.0, 0.5);
        assert!((state.speed() - 104.0).abs() < 0.1);

        // No input in the air: momentum carries (light air drag, not the 26/s ground
        // brake), so a 0.3 s hop still travels most of its horizontal speed.
        let entry = state.velocity;
        for _ in 0..18 {
            let step = state.integrate(DT, Vec2::ZERO, 104.0, Vec2::new(0.4, 0.0), false);
            state.confirm_walk(DT, step);
        }
        let carried = state.speed();
        assert!(
            carried > entry.x * 0.80,
            "airborne hop must carry momentum: 104 -> {carried}"
        );
        assert!(state.velocity.x > 0.0 && state.velocity.y.abs() < 0.01);

        // Steering in the air rotates the momentum gently without changing its magnitude
        // much (and never boosts from the ground slope).
        let before = state.speed();
        for _ in 0..12 {
            let step = state.integrate(DT, Vec2::Y, 104.0, Vec2::new(0.4, 0.0), false);
            state.confirm_walk(DT, step);
        }
        assert!(
            state.velocity.y > 30.0,
            "air input should steer toward down: {:?}",
            state.velocity
        );
        assert!(
            (state.speed() - before).abs() < 1.0,
            "air steering should preserve momentum magnitude: {before} -> {}",
            state.speed()
        );

        // Hopping from rest with input eases toward 70 % of base speed, never snapping to
        // the full dry walk speed.
        let mut hop = LocomotionState::new();
        for _ in 0..30 {
            let step = hop.integrate(DT, Vec2::X, 68.0, Vec2::ZERO, false);
            hop.confirm_walk(DT, step);
        }
        assert!(
            hop.speed() > 30.0 && hop.speed() < 68.0,
            "from-rest hop drift should stay below walk speed: {}",
            hop.speed()
        );

        // A slow uphill/water launch speed is preserved, not raised to dry walk speed.
        let mut slow_launch = LocomotionState::new();
        slow_launch.velocity = Vec2::new(52.0, 0.0);
        for _ in 0..20 {
            let step = slow_launch.integrate(DT, Vec2::X, 68.0, Vec2::new(1.0, 0.0), false);
            slow_launch.confirm_walk(DT, step);
        }
        assert!(
            (slow_launch.speed() - 52.0).abs() < 0.5,
            "airborne steering must keep launch speed: {}",
            slow_launch.speed()
        );
    }

    #[test]
    fn stride_distance_weights_climbs_fully_and_descents_lightly() {
        let flat = stride_distance(Vec2::new(1.0, 0.0), 0.0);
        let up = stride_distance(Vec2::new(1.0, 0.0), 1.0);
        let down = stride_distance(Vec2::new(1.0, 0.0), -1.0);
        assert!((flat - 1.0).abs() < 1e-5);
        assert!(
            (up - 2.0f32.sqrt()).abs() < 1e-4,
            "uphill uses full surface distance"
        );
        assert!(
            (down - (1.0 + DOWNHILL_STRIDE_WEIGHT * (2.0f32.sqrt() - 1.0))).abs() < 1e-4,
            "downhill uses the lighter weight"
        );
        assert!(up > down && down > flat, "climb cadence > descent > flat");
        // No ground movement means no stride, even if dz is noisy.
        assert_eq!(stride_distance(Vec2::ZERO, 3.0), 0.0);
        // Absurd drop values are clamped and never NaN.
        assert!(stride_distance(Vec2::X, 1.0e9).is_finite());
        assert!(stride_distance(Vec2::X, f32::NAN) == 1.0);
    }

    #[test]
    fn steering_fan_orders_direct_rotations_and_axis_fallbacks() {
        let direct = Vec2::new(10.0, 0.0);
        let fan = steer_candidates(direct);
        assert_eq!(fan.len(), 5, "cardinal input: direct + four rotations");
        assert!(fan[0].direct && fan[0].step == direct && fan[0].penalty == 0.0);
        assert!(!fan[1..].iter().any(|c| c.direct));
        assert!(
            fan[1].step.y > 0.0,
            "+16° rotates clockwise in y-down screen space"
        );
        assert!(fan[2].step.y < 0.0);
        assert!((fan[1].step.length() - direct.length()).abs() < 1e-4);
        assert!(fan[1].penalty < fan[3].penalty, "wider angles cost more");
        assert!(
            (fan[1].step.x - 10.0 * 0.28f32.cos()).abs() < 1e-4,
            "+16° step x"
        );

        let diagonal = Vec2::new(6.0, 4.0);
        let fan = steer_candidates(diagonal);
        assert_eq!(
            fan.len(),
            7,
            "diagonal input adds x-only and y-only fallbacks"
        );
        assert!(fan[5].step.y == 0.0 && (fan[5].step.x - 6.0).abs() < 1e-6);
        assert!(fan[6].step.x == 0.0 && (fan[6].step.y - 4.0).abs() < 1e-6);
        assert!(steer_candidates(Vec2::ZERO).is_empty());
        assert!(steer_candidates(Vec2::new(f32::NAN, 1.0)).is_empty());
    }
}
