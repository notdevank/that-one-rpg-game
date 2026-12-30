//! Pure player animation state machine for the smooth-terrain explorer.
//!
//! The runtime tells this state machine what the body did this frame (moved, sprinted,
//! jumped, landed, walked off a cliff, ...) and gets back the sprite clip/frame to draw
//! plus gameplay-facing timing events (footfalls, skids, bump scuffs, jump apex, landing)
//! that drive the particle FX. Keeping it free of Bevy types makes every transition
//! unit-testable without a window.
//!
//! Design notes:
//! * Walk and Run are **distance-synced** instead of clock-synced: the stride phase
//!   advances by actual moved pixels, so boots do not slide and the dust footfall fires
//!   on the same half-cycle as the contact frame even when speed changes.
//! * Jump is phase-split (takeoff → rise → apex → fall → land), with one-way phases
//!   picked from vertical speed, never a single looping clip.
//! * Idle is alive: 4-frame breathing loop plus scheduled blink and glance beats; the
//!   glance is skipped when the explorer's back is toward the camera (Up/UpLeft/UpRight).
//! * A sharp direction reversal triggers a short Turn/skid one-shot; holding movement
//!   into a cliff/wall produces periodic Bump scuffs while the braced contact pose plays.

use std::f32::consts::{PI, TAU};

use crate::player_art::{Dir8, PlayerAnim};

/// One 6-frame stride cycle of the pack Walk covers this many world pixels (2 steps).
pub const WALK_CYCLE_PX: f32 = 32.0;
/// One 6-frame stride cycle of the pack Run covers this many world pixels.
pub const RUN_CYCLE_PX: f32 = 44.0;
/// Takeoff push-off frames hold this long before vertical speed picks the air clip.
pub const TAKEOFF_TIME: f32 = 0.10;
/// Vertical speed band around the hop apex that shows the compact apex pose.
pub const APEX_BAND: f32 = 24.0;
/// Flip-book cadence of the looping fall flutter (2 pre-drawn frames).
pub const FALL_FRAME_TIME: f32 = 0.10;
/// Idle breathing frame duration (4 frames → 0.88 s loop).
pub const IDLE_FRAME_TIME: f32 = 0.22;
/// Blink hold.
pub const BLINK_TIME: f32 = 0.13;
/// Each glance frame duration (2 frames: glance one way, then the other).
pub const LOOK_FRAME_TIME: f32 = 0.32;
/// Turn/skid one-shot frames (2 frames total).
pub const TURN_TIME: f32 = 0.11;
/// Minimum time between skid triggers so direction wiggling cannot spam dust.
pub const TURN_COOLDOWN: f32 = 0.28;
/// Holding into a wall/cliff emits a bump scuff at this interval.
pub const BUMP_INTERVAL: f32 = 0.36;
/// A direction reversal still reads as a skid if the explorer resumes within this short
/// window after releasing the keys (tap-reverse is two key events, often a frame apart).
pub const DIR_REVERSAL_MEMORY: f32 = 0.16;
/// One 6-frame swim stroke cycle (`Swim`) covers this many world pixels. Distance-synced
/// like Walk/Run, so the arm catch/pull happens in step with real swimming speed: a
/// relaxed swim stroked slower than a fast (Shift) swim.
pub const SWIM_CYCLE_PX: f32 = 30.0;
/// `SwimIdle` treading flip-book cadence: 4 frames × 0.26 s ≈ a gentle 1.04 s loop.
pub const SWIM_IDLE_FRAME_TIME: f32 = 0.26;

/// Which foot produced a footfall event. Purely a gameplay cue for particle placement;
/// the sprite art owns its own left/right stride.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepSide {
    Left,
    Right,
}

impl StepSide {
    pub fn flip(self) -> Self {
        match self {
            StepSide::Left => StepSide::Right,
            StepSide::Right => StepSide::Left,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepEvent {
    pub run: bool,
    pub side: StepSide,
}

/// Landing report echoed to the runtime for FX. `impact` is 0..=1; `heavy` marks a
/// cliff drop (vs a Space hop).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandEvent {
    pub impact: f32,
    pub heavy: bool,
}

/// Timing events produced by one [`PlayerAnimator::update`] call.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimEvents {
    pub footstep: Option<StepEvent>,
    pub skid: bool,
    pub bump: bool,
    pub takeoff: bool,
    pub apex: bool,
    pub landed: Option<LandEvent>,
    /// A swim-stroke half cycle was crossed this frame (alternating arm catch side).
    pub swim_stroke: Option<StepSide>,
}

/// What the explorer body did this frame. The runtime owns physics and passes facts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimInput {
    pub facing: Dir8,
    /// Actual ground movement happened this frame (moved > 0).
    pub moving: bool,
    pub sprinting: bool,
    /// Normalised movement intent (dx, dy), may be zero when standing.
    pub dir: [f32; 2],
    /// Actual distance that advances the stride this frame (px): ground movement with the
    /// surface-aware vertical weighting on slopes (`locomotion::stride_distance`).
    pub moved: f32,
    /// Intended ground distance (`speed * dt`) this frame (px); used to tell "blocked"
    /// from "idle".
    pub intended: f32,
    /// Space was pressed and the hop launched this frame.
    pub jump_started: bool,
    /// Current vertical speed (positive = rising).
    pub jump_vel: f32,
    /// A scripted cliff drop is currently animating.
    pub cliff_falling: bool,
    /// The hop or cliff drop ended this frame.
    pub landed: Option<LandEvent>,
    /// The explorer is floating / swimming in deep water (grounded, not airborne). Swim
    /// owns the body: it takes priority over landings, jumps, turns and ground idle.
    pub swimming: bool,
}

impl AnimInput {
    /// Convenience constructor for a grounded, standing frame (tests + callers).
    pub fn idle(facing: Dir8) -> Self {
        Self {
            facing,
            moving: false,
            sprinting: false,
            dir: [0.0, 0.0],
            moved: 0.0,
            intended: 0.0,
            jump_started: false,
            jump_vel: 0.0,
            cliff_falling: false,
            landed: None,
            swimming: false,
        }
    }

    /// Convenience constructor for a stationary swimming frame (tests + callers).
    pub fn swim_idle(facing: Dir8) -> Self {
        Self {
            facing,
            swimming: true,
            ..Self::idle(facing)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Ground,
    Turn,
    Takeoff,
    Air,
    Cliff,
    Land,
    Swim,
}

/// Stateful animation selector. Create one per explorer, call [`update`](Self::update)
/// every frame (even during falls/landings), and draw [`current`](Self::current).
#[derive(Clone, Debug)]
pub struct PlayerAnimator {
    mode: Mode,
    clip: PlayerAnim,
    frame: usize,
    takeoff_timer: f32,
    air_clock: f32,
    apex_emitted: bool,
    land_timer: f32,
    land_total: f32,
    turn_timer: f32,
    turn_cooldown: f32,
    bump_cooldown: f32,
    stride_phase: f32,
    last_dir: Option<[f32; 2]>,
    last_move_age: f32,
    next_step_side: StepSide,
    idle_active: bool,
    idle_clock: f32,
    blink_timer: f32,
    look_timer: f32,
    look_total: f32,
    next_blink_at: f32,
    next_look_at: f32,
    rng: u32,
    /// Distance-synced swim stroke phase in radians (drives `Swim` frame + wake).
    swim_phase: f32,
    /// Time-synced treading clock for `SwimIdle`.
    swim_idle_clock: f32,
    /// Which arm catches next (alternates every half stroke cycle).
    next_stroke_side: StepSide,
}

impl Default for PlayerAnimator {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerAnimator {
    pub fn new() -> Self {
        Self {
            mode: Mode::Ground,
            clip: PlayerAnim::Idle,
            frame: 0,
            takeoff_timer: 0.0,
            air_clock: 0.0,
            apex_emitted: false,
            land_timer: 0.0,
            land_total: 0.0,
            turn_timer: 0.0,
            turn_cooldown: 0.0,
            bump_cooldown: 0.0,
            stride_phase: 0.0,
            last_dir: None,
            last_move_age: 0.0,
            next_step_side: StepSide::Left,
            idle_active: false,
            idle_clock: 0.0,
            blink_timer: 0.0,
            look_timer: 0.0,
            look_total: 0.0,
            next_blink_at: 1.8,
            next_look_at: 5.0,
            rng: 0x9E37_79B9,
            swim_phase: 0.0,
            swim_idle_clock: 0.0,
            next_stroke_side: StepSide::Left,
        }
    }

    /// Full reset (seed / biome teleport).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Clip + frame index to draw this frame (facing is applied by the caller).
    pub fn current(&self) -> (PlayerAnim, usize) {
        (self.clip, self.frame)
    }

    /// True while a scripted cliff drop or hop is in its air phases.
    pub fn is_airborne(&self) -> bool {
        matches!(self.mode, Mode::Takeoff | Mode::Air | Mode::Cliff)
    }

    /// True while the landing squash/recover one-shot holds input animation.
    pub fn is_landing(&self) -> bool {
        self.mode == Mode::Land
    }

    /// True while the swim state owns the body (deep water, grounded).
    pub fn is_swimming(&self) -> bool {
        self.mode == Mode::Swim
    }

    /// Swim stroke phase in radians (distance-synced; `Swim` maps TAU onto its 6 frames).
    pub fn swim_phase(&self) -> f32 {
        self.swim_phase
    }

    /// Stride phase in radians (distance-synced; Walk/Run map TAU onto their 6 pack frames). Exposed for tests
    /// and preview tooling; `current()` is the authority for what to draw.
    pub fn stride_phase(&self) -> f32 {
        self.stride_phase
    }

    fn set(&mut self, clip: PlayerAnim, frame: usize) {
        self.clip = clip;
        self.frame = frame % clip.frame_count();
    }

    fn rand01(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x & 0x00FF_FFFF) as f32 / 16_777_216.0
    }

    /// Advance the state machine one frame. `dt` is clamped to 0.05 s so a hitch cannot
    /// skip half a stride cycle or an airborne phase.
    pub fn update(&mut self, dt: f32, input: &AnimInput) -> AnimEvents {
        let dt = dt.clamp(0.0, 0.05);
        let mut ev = AnimEvents::default();
        self.turn_cooldown = (self.turn_cooldown - dt).max(0.0);
        self.bump_cooldown = (self.bump_cooldown - dt).max(0.0);

        // Cliff-fall and landing are discrete facts from the runtime: they win over any
        // ground/idle state so the first frame is never swallowed. If both flags ever
        // arrive together (a hop that landed on the same frame it stepped off a ledge),
        // the cliff flight owns the body and the landing must wait for touchdown.
        if input.cliff_falling {
            if self.mode != Mode::Cliff {
                self.mode = Mode::Cliff;
                self.air_clock = 0.0;
            }
            self.idle_active = false;
            self.idle_clock = 0.0;
            self.last_dir = None;
            self.last_move_age = 0.0;
            self.air_clock += dt;
            let f = ((self.air_clock / FALL_FRAME_TIME).floor() as usize)
                % PlayerAnim::JumpFall.frame_count();
            self.set(PlayerAnim::JumpFall, f);
            return ev;
        }

        // Swimming owns the body while the explorer floats in deep water: it beats landings,
        // takeoff, turns and the ground idle. Leaving the water hands control straight back
        // to the ground machine (below) on the same frame so there is no dropped input.
        if input.swimming {
            if self.mode != Mode::Swim {
                self.mode = Mode::Swim;
                self.idle_active = false;
                self.idle_clock = 0.0;
                self.last_dir = None;
                self.last_move_age = 0.0;
                self.turn_timer = 0.0;
                self.land_timer = 0.0;
                self.takeoff_timer = 0.0;
                self.swim_idle_clock = 0.0;
                self.swim_phase = 0.0;
            }
            self.blink_timer = 0.0;
            self.look_timer = 0.0;
            if input.moving && input.moved > 0.0001 {
                self.swim_idle_clock = 0.0;
                let before = self.swim_phase;
                self.swim_phase += input.moved * (TAU / SWIM_CYCLE_PX);
                if self.swim_phase > TAU * 1024.0 {
                    self.swim_phase -= TAU * 1024.0;
                }
                // One catch per half cycle (two per stroke cycle), alternating arms.
                let a = (before / PI).floor() as i64;
                let b = (self.swim_phase / PI).floor() as i64;
                if b > a {
                    let side = self.next_stroke_side;
                    self.next_stroke_side = side.flip();
                    ev.swim_stroke = Some(side);
                }
                let f = Self::frame_from_phase(PlayerAnim::Swim, self.swim_phase);
                self.set(PlayerAnim::Swim, f);
            } else {
                self.swim_idle_clock += dt;
                let count = PlayerAnim::SwimIdle.frame_count().max(1);
                let f = ((self.swim_idle_clock / SWIM_IDLE_FRAME_TIME).floor() as usize) % count;
                self.set(PlayerAnim::SwimIdle, f);
            }
            return ev;
        }
        if self.mode == Mode::Swim {
            // Stepped out of deep water: the ground machine resumes immediately.
            self.mode = Mode::Ground;
            self.idle_active = false;
            self.idle_clock = 0.0;
            self.blink_timer = 0.0;
            self.look_timer = 0.0;
        }

        if let Some(land) = input.landed {
            let impact = land.impact.clamp(0.0, 1.0);
            let total = if land.heavy {
                0.20 + 0.10 * impact
            } else {
                0.12 + 0.10 * impact
            };
            self.mode = Mode::Land;
            self.land_total = total;
            self.land_timer = total;
            self.turn_timer = 0.0;
            self.idle_active = false;
            self.idle_clock = 0.0;
            self.last_dir = None;
            self.last_move_age = 0.0;
            ev.landed = Some(LandEvent { impact, heavy: land.heavy });
            self.set(PlayerAnim::Land, 0);
            return ev;
        }

        if input.jump_started {
            self.mode = Mode::Takeoff;
            self.takeoff_timer = TAKEOFF_TIME;
            self.air_clock = 0.0;
            self.apex_emitted = false;
            self.turn_timer = 0.0;
            self.idle_active = false;
            self.idle_clock = 0.0;
            self.last_dir = None;
            self.last_move_age = 0.0;
            ev.takeoff = true;
            self.set(PlayerAnim::JumpTakeoff, 0);
            return ev;
        }

        match self.mode {
            Mode::Cliff => {
                // The runtime stopped reporting a cliff fall without a landing event
                // (e.g. teleport). Fall back to standing safely.
                self.mode = Mode::Ground;
                self.idle_active = false;
                self.ground_update(dt, input, &mut ev);
            }
            Mode::Takeoff => {
                self.takeoff_timer -= dt;
                self.air_clock += dt;
                if self.takeoff_timer > 0.0 {
                    let f = if self.takeoff_timer > TAKEOFF_TIME * 0.5 {
                        0
                    } else {
                        1
                    };
                    self.set(PlayerAnim::JumpTakeoff, f);
                } else {
                    self.mode = Mode::Air;
                    self.select_air_clip(input, &mut ev);
                }
            }
            Mode::Air => {
                self.air_clock += dt;
                self.select_air_clip(input, &mut ev);
            }
            Mode::Land => {
                self.land_timer -= dt;
                if self.land_timer <= 0.0 {
                    self.mode = Mode::Ground;
                    self.idle_active = false;
                    self.ground_update(dt, input, &mut ev);
                } else {
                    let elapsed = self.land_total - self.land_timer;
                    let f = if elapsed < self.land_total * 0.55 { 0 } else { 1 };
                    self.set(PlayerAnim::Land, f);
                }
            }
            Mode::Turn => {
                self.turn_timer -= dt;
                if input.moving && input.moved > 0.0001 {
                    self.advance_stride(input, false, &mut ev);
                    if let Some(d) = normalized_dir(input.dir) {
                        self.last_dir = Some(d);
                    }
                }
                if self.turn_timer > 0.0 && input.moving {
                    let f = if self.turn_timer > TURN_TIME * 0.5 { 0 } else { 1 };
                    self.set(PlayerAnim::Turn, f);
                } else {
                    self.mode = Mode::Ground;
                    self.ground_update(dt, input, &mut ev);
                }
            }
            Mode::Ground => self.ground_update(dt, input, &mut ev),
            Mode::Swim => {
                // Unreachable: the swimming branch above returns early. Recover safely.
                self.mode = Mode::Ground;
                self.idle_active = false;
                self.ground_update(dt, input, &mut ev);
            }
        }
        ev
    }

    /// Pick rise / apex / fall from vertical speed. Apex fires once per hop.
    fn select_air_clip(&mut self, input: &AnimInput, ev: &mut AnimEvents) {
        if input.jump_vel > APEX_BAND {
            self.set(PlayerAnim::JumpRise, 0);
        } else if input.jump_vel >= -APEX_BAND {
            if !self.apex_emitted {
                self.apex_emitted = true;
                ev.apex = true;
            }
            self.set(PlayerAnim::JumpApex, 0);
        } else {
            let f = ((self.air_clock / FALL_FRAME_TIME).floor() as usize)
                % PlayerAnim::JumpFall.frame_count();
            self.set(PlayerAnim::JumpFall, f);
        }
    }

    fn ground_update(&mut self, dt: f32, input: &AnimInput, ev: &mut AnimEvents) {
        let dir = normalized_dir(input.dir);

        if input.moving && input.moved > 0.0001 {
            self.last_move_age = 0.0;
            self.idle_active = false;
            self.idle_clock = 0.0;
            self.blink_timer = 0.0;
            self.look_timer = 0.0;

            // Sharp reversal: play the short Turn/skid one-shot while still moving.
            if let (Some(prev), Some(cur)) = (self.last_dir, dir) {
                let dot = prev[0] * cur[0] + prev[1] * cur[1];
                if dot < -0.45 && self.turn_cooldown <= 0.0 {
                    self.mode = Mode::Turn;
                    self.turn_timer = TURN_TIME;
                    self.turn_cooldown = TURN_COOLDOWN;
                    self.advance_stride(input, false, ev);
                    self.last_dir = Some(cur);
                    ev.skid = true;
                    self.set(PlayerAnim::Turn, 0);
                    return;
                }
            }
            if let Some(cur) = dir {
                self.last_dir = Some(cur);
            }

            let run = input.sprinting;
            self.advance_stride(input, true, ev);
            let clip = if run { PlayerAnim::Run } else { PlayerAnim::Walk };
            let f = self.frame_from_stride(clip);
            self.set(clip, f);
            return;
        }

        // No actual movement this frame. Keep the previous direction briefly so a
        // human tap-reverse (release one key, press the opposite a frame or two later)
        // still triggers the Turn/skid one-shot instead of needing both keys in one frame.
        self.last_move_age += dt;
        if self.last_move_age > DIR_REVERSAL_MEMORY {
            self.last_dir = None;
        }

        // Holding movement into a cliff/wall: braced contact pose + periodic bump scuff.
        if input.intended > 0.02 && input.moved < input.intended * 0.25 {
            self.idle_active = false;
            self.idle_clock = 0.0;
            self.blink_timer = 0.0;
            self.look_timer = 0.0;
            if self.bump_cooldown <= 0.0 {
                self.bump_cooldown = BUMP_INTERVAL;
                ev.bump = true;
            }
            self.set(PlayerAnim::Walk, 0);
            return;
        }

        self.idle_update(dt, input.facing);
    }

    /// Advance stride phase by actual moved distance. Returns true when a half-cycle
    /// contact was crossed. When `emit` is true a footstep event is recorded (and the
    /// side alternates L/R).
    fn advance_stride(&mut self, input: &AnimInput, emit: bool, ev: &mut AnimEvents) -> bool {
        let cycle = if input.sprinting {
            RUN_CYCLE_PX
        } else {
            WALK_CYCLE_PX
        };
        let before = self.stride_phase;
        self.stride_phase += input.moved * (TAU / cycle);
        if self.stride_phase > TAU * 1024.0 {
            self.stride_phase -= TAU * 1024.0;
        }
        if !emit {
            return false;
        }
        let a = (before / PI).floor() as i64;
        let b = (self.stride_phase / PI).floor() as i64;
        if b > a {
            let side = self.next_step_side;
            self.next_step_side = side.flip();
            ev.footstep = Some(StepEvent {
                run: input.sprinting,
                side,
            });
            true
        } else {
            false
        }
    }

    fn frame_from_phase(clip: PlayerAnim, phase: f32) -> usize {
        let count = clip.frame_count().max(1);
        let p = phase.rem_euclid(TAU);
        ((p / TAU) * count as f32).floor() as usize % count
    }

    fn frame_from_stride(&self, clip: PlayerAnim) -> usize {
        Self::frame_from_phase(clip, self.stride_phase)
    }

    fn idle_update(&mut self, dt: f32, facing: Dir8) {
        if !self.idle_active {
            self.idle_active = true;
            self.idle_clock = 0.0;
            self.blink_timer = 0.0;
            self.look_timer = 0.0;
            self.next_blink_at = 1.8 + self.rand01() * 1.6;
            self.next_look_at = 5.2 + self.rand01() * 3.0;
        }
        self.idle_clock += dt;
        self.blink_timer = (self.blink_timer - dt).max(0.0);
        self.look_timer = (self.look_timer - dt).max(0.0);

        if self.blink_timer <= 0.0 && self.idle_clock >= self.next_blink_at {
            if facing.is_back() {
                // No visible eyes when the back is turned: an unseen 0.13 s blink would
                // only risk reading as a one-frame hitch, so skip it and re-arm.
                self.next_blink_at = self.idle_clock + 2.6 + self.rand01() * 2.8;
            } else {
                self.blink_timer = BLINK_TIME;
                self.next_blink_at = self.idle_clock + 2.6 + self.rand01() * 2.8;
            }
        }

        if self.look_timer <= 0.0 && self.idle_clock >= self.next_look_at {
            if facing.is_back() {
                // Eyes are hidden when the back is turned: skip the glance, re-arm.
                self.next_look_at = self.idle_clock + 6.5 + self.rand01() * 4.5;
            } else {
                self.look_total = LOOK_FRAME_TIME * 2.0;
                self.look_timer = self.look_total;
                self.next_look_at = self.idle_clock + 6.5 + self.rand01() * 4.5;
            }
        }

        if self.blink_timer > 0.0 {
            self.set(PlayerAnim::IdleBlink, 0);
        } else if self.look_timer > 0.0 {
            let elapsed = self.look_total - self.look_timer;
            let f = if elapsed < LOOK_FRAME_TIME { 0 } else { 1 };
            self.set(PlayerAnim::IdleLook, f);
        } else {
            let count = PlayerAnim::Idle.frame_count().max(1);
            let f = ((self.idle_clock / IDLE_FRAME_TIME).floor() as usize) % count;
            self.set(PlayerAnim::Idle, f);
        }
    }
}

fn normalized_dir(dir: [f32; 2]) -> Option<[f32; 2]> {
    let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
    if len > 0.0001 && len.is_finite() {
        Some([dir[0] / len, dir[1] / len])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smooth_terrain::swim::SWIM_SPEED_MULT;

    const DT: f32 = 1.0 / 60.0;

    fn moving_input(dir: [f32; 2], facing: Dir8, sprinting: bool, speed: f32) -> AnimInput {
        let moved = speed * DT;
        AnimInput {
            facing,
            moving: true,
            sprinting,
            dir,
            moved,
            intended: moved,
            jump_started: false,
            jump_vel: 0.0,
            cliff_falling: false,
            landed: None,
            swimming: false,
        }
    }

    #[test]
    fn idle_plays_breath_blink_and_glance() {
        let mut a = PlayerAnimator::new();
        let mut idle_frames = [false; 4];
        let mut saw_blink = false;
        let mut saw_look = [false; 2];
        let input = AnimInput::idle(Dir8::Down);
        // 14 simulated seconds covers blink and at least one glance.
        for _ in 0..(14 * 60) {
            let ev = a.update(DT, &input);
            assert!(ev.footstep.is_none());
            assert!(!ev.skid && !ev.bump && !ev.takeoff && !ev.apex);
            assert!(ev.landed.is_none());
            let (clip, frame) = a.current();
            match clip {
                PlayerAnim::Idle => idle_frames[frame] = true,
                PlayerAnim::IdleBlink => saw_blink = true,
                PlayerAnim::IdleLook => saw_look[frame] = true,
                other => panic!("unexpected idle clip {other:?}"),
            }
        }
        assert!(idle_frames.iter().all(|&s| s), "all 4 breathing frames should play");
        assert!(saw_blink, "idle must blink eventually");
        assert!(saw_look[0] && saw_look[1], "both glance frames should play");
    }

    #[test]
    fn idle_glance_is_skipped_when_back_is_turned() {
        // Back views hide the eyes: Up and the two back diagonals skip blink/glance.
        for facing in [Dir8::Up, Dir8::UpLeft, Dir8::UpRight] {
            let mut a = PlayerAnimator::new();
            let input = AnimInput::idle(facing);
            for _ in 0..(14 * 60) {
                a.update(DT, &input);
                let (clip, _) = a.current();
                assert_ne!(clip, PlayerAnim::IdleLook, "no visible glance when facing {facing:?}");
                assert_ne!(
                    clip,
                    PlayerAnim::IdleBlink,
                    "no invisible blink hitch when facing {facing:?}"
                );
            }
        }
        // The front diagonal shows the face, so blink and glance still play.
        let mut a = PlayerAnimator::new();
        let input = AnimInput::idle(Dir8::DownRight);
        let mut saw_blink = false;
        let mut saw_look = false;
        for _ in 0..(14 * 60) {
            a.update(DT, &input);
            match a.current().0 {
                PlayerAnim::IdleBlink => saw_blink = true,
                PlayerAnim::IdleLook => saw_look = true,
                _ => {}
            }
        }
        assert!(saw_blink, "DownRight shows eyes and should blink");
        assert!(saw_look, "DownRight shows eyes and should glance");
    }

    #[test]
    fn diagonal_movement_plays_the_diagonal_facing() {
        for (dir, facing) in [
            ([1.0, 1.0], Dir8::DownRight),
            ([-1.0, 1.0], Dir8::DownLeft),
            ([-1.0, -1.0], Dir8::UpLeft),
            ([1.0, -1.0], Dir8::UpRight),
        ] {
            let mut a = PlayerAnimator::new();
            let input = moving_input(dir, facing, false, 68.0);
            let ev = a.update(DT, &input);
            assert_eq!(a.current().0, PlayerAnim::Walk);
            assert!(ev.footstep.is_none(), "first frame is below the footfall stride");
            // Idle retains the diagonal facing (no facing reset in the state machine).
            let idle = AnimInput::idle(facing);
            a.update(DT, &idle);
            assert_eq!(a.current().0, PlayerAnim::Idle);
        }
    }

    #[test]
    fn walk_is_distance_synced_and_emits_alternating_footsteps() {
        let mut a = PlayerAnimator::new();
        let input = moving_input([1.0, 0.0], Dir8::Right, false, 68.0);
        let mut frames = [false; 6];
        let mut steps = Vec::new();
        let mut dist = 0.0f32;
        for _ in 0..(2 * 60) {
            let ev = a.update(DT, &input);
            dist += input.moved;
            let (clip, f) = a.current();
            assert_eq!(clip, PlayerAnim::Walk);
            frames[f] = true;
            if let Some(s) = ev.footstep {
                assert!(!s.run);
                steps.push(s);
            }
        }
        assert!(frames.iter().all(|&s| s), "all 6 walk frames should appear");
        // One footfall per 16px (half of a 32px 2-step cycle).
        let expected = (dist / 16.0).floor() as usize;
        assert!(
            (steps.len() as i32 - expected as i32).abs() <= 1,
            "got {} steps over {:.1}px (expected ~{})",
            steps.len(),
            dist,
            expected
        );
        for pair in steps.windows(2) {
            assert_ne!(pair[0].side, pair[1].side, "footfalls alternate sides");
        }
    }

    #[test]
    fn run_uses_run_clip_and_faster_footfalls_than_walk() {
        let mut walk = PlayerAnimator::new();
        let mut run = PlayerAnimator::new();
        let wi = moving_input([0.0, 1.0], Dir8::Down, false, 68.0);
        let ri = moving_input([0.0, 1.0], Dir8::Down, true, 104.0);
        let mut walk_steps = 0;
        let mut run_steps = 0;
        let mut run_frames = [false; 6];
        for _ in 0..(2 * 60) {
            if walk.update(DT, &wi).footstep.is_some() {
                walk_steps += 1;
            }
            let ev = run.update(DT, &ri);
            if let Some(step) = ev.footstep {
                assert!(step.run);
                run_steps += 1;
            }
            let (clip, f) = run.current();
            assert_eq!(clip, PlayerAnim::Run);
            run_frames[f] = true;
        }
        assert!(run_frames.iter().all(|&s| s), "all 6 run frames should appear");
        assert!(
            run_steps > walk_steps,
            "run should fire more footfalls in the same time ({run_steps} vs {walk_steps})"
        );
    }

    #[test]
    fn jump_plays_split_phases_then_lands_and_returns_to_idle() {
        let mut a = PlayerAnimator::new();
        let mut z = 0.0f32;
        let mut vel = 78.0f32;
        let mut started = true;
        let mut seen: Vec<PlayerAnim> = Vec::new();
        let pushes = |a: &PlayerAnimator, seen: &mut Vec<PlayerAnim>| {
            let (c, _) = a.current();
            if seen.last() != Some(&c) {
                seen.push(c);
            }
        };
        let mut apex_events = 0;
        let mut takeoff_events = 0;
        let mut land_events = 0;
        let mut landed_reported = false;
        for _ in 0..240 {
            let input = AnimInput {
                facing: Dir8::Down,
                moving: false,
                sprinting: false,
                dir: [0.0, 0.0],
                moved: 0.0,
                intended: 0.0,
                jump_started: started,
                jump_vel: vel,
                cliff_falling: false,
                landed: None,
                swimming: false,
            };
            let ev = a.update(DT, &input);
            if ev.takeoff {
                takeoff_events += 1;
            }
            if ev.apex {
                apex_events += 1;
            }
            pushes(&a, &mut seen);
            if started {
                started = false;
            } else if z > 0.0 || vel > 0.0 {
                z += vel * DT;
                vel -= 250.0 * DT;
                if z <= 0.0 {
                    z = 0.0;
                    let impact = (vel.abs() / 78.0).clamp(0.15, 1.0);
                    vel = 0.0;
                    let land = AnimInput {
                        facing: Dir8::Down,
                        landed: Some(LandEvent { impact, heavy: false }),
                        ..AnimInput::idle(Dir8::Down)
                    };
                    let ev = a.update(DT, &land);
                    assert!(ev.landed.is_some());
                    land_events += 1;
                    landed_reported = true;
                    pushes(&a, &mut seen);
                }
            }
            if landed_reported && !a.is_airborne() && !a.is_landing() {
                let (clip, _) = a.current();
                if clip == PlayerAnim::Idle {
                    break;
                }
            }
        }
        assert_eq!(takeoff_events, 1);
        assert_eq!(apex_events, 1, "apex fires exactly once per hop");
        assert_eq!(land_events, 1);
        let pos = |p: PlayerAnim| seen.iter().position(|&c| c == p);
        for must in [
            PlayerAnim::JumpTakeoff,
            PlayerAnim::JumpRise,
            PlayerAnim::JumpApex,
            PlayerAnim::JumpFall,
            PlayerAnim::Land,
            PlayerAnim::Idle,
        ] {
            assert!(pos(must).is_some(), "missing {must:?} in {seen:?}");
        }
        assert!(pos(PlayerAnim::JumpTakeoff) < pos(PlayerAnim::JumpRise));
        assert!(pos(PlayerAnim::JumpRise) < pos(PlayerAnim::JumpApex));
        assert!(pos(PlayerAnim::JumpApex) < pos(PlayerAnim::JumpFall));
        assert!(pos(PlayerAnim::JumpFall) < pos(PlayerAnim::Land));
        assert!(pos(PlayerAnim::Land) < pos(PlayerAnim::Idle));
    }

    #[test]
    fn landing_takes_priority_and_jump_can_cancel_land_recovery() {
        let mut a = PlayerAnimator::new();
        let land = AnimInput {
            landed: Some(LandEvent { impact: 0.8, heavy: true }),
            ..AnimInput::idle(Dir8::Down)
        };
        let ev = a.update(DT, &land);
        assert_eq!(ev.landed, Some(LandEvent { impact: 0.8, heavy: true }));
        assert_eq!(a.current().0, PlayerAnim::Land);
        assert!(a.is_landing());
        // Jump pressed immediately during the recovery cancels into takeoff.
        let jump = AnimInput {
            jump_started: true,
            jump_vel: 78.0,
            ..AnimInput::idle(Dir8::Down)
        };
        let ev = a.update(DT, &jump);
        assert!(ev.takeoff);
        assert_eq!(a.current().0, PlayerAnim::JumpTakeoff);
        assert!(a.is_airborne());
    }

    #[test]
    fn cliff_fall_flutters_then_heavy_land_recovers() {
        let mut a = PlayerAnimator::new();
        let mut fall = AnimInput::idle(Dir8::Left);
        fall.cliff_falling = true;
        let mut fall_frames = [false; 2];
        for _ in 0..20 {
            a.update(DT, &fall);
            let (clip, f) = a.current();
            assert_eq!(clip, PlayerAnim::JumpFall);
            fall_frames[f] = true;
        }
        assert!(fall_frames[0] && fall_frames[1], "both fall flutter frames play");
        let land = AnimInput {
            landed: Some(LandEvent { impact: 0.95, heavy: true }),
            ..AnimInput::idle(Dir8::Left)
        };
        a.update(DT, &land);
        assert_eq!(a.current().0, PlayerAnim::Land);
        let idle = AnimInput::idle(Dir8::Left);
        let mut clips = Vec::new();
        let mut land_frames = [false; 2];
        for _ in 0..40 {
            a.update(DT, &idle);
            let (c, f) = a.current();
            if c == PlayerAnim::Land {
                land_frames[f] = true;
            }
            if clips.last() != Some(&c) {
                clips.push(c);
            }
        }
        // Land 0 -> Land 1 -> Idle.
        assert_eq!(clips.first(), Some(&PlayerAnim::Land));
        assert_eq!(clips.last(), Some(&PlayerAnim::Idle));
        assert!(
            land_frames[0] && land_frames[1],
            "both Land frames must play during the heavy recovery"
        );
    }

    #[test]
    fn cliff_flight_wins_over_a_same_frame_landing_flag() {
        let mut a = PlayerAnimator::new();
        let both = AnimInput {
            cliff_falling: true,
            landed: Some(LandEvent { impact: 0.4, heavy: false }),
            ..AnimInput::idle(Dir8::Down)
        };
        let ev = a.update(DT, &both);
        assert!(
            ev.landed.is_none(),
            "a landing flag on the drop frame must not emit a phantom landing"
        );
        assert_eq!(a.current().0, PlayerAnim::JumpFall);
        assert!(!a.is_landing());
        // Touchdown still lands normally once cliff_falling clears.
        let touch = AnimInput {
            landed: Some(LandEvent { impact: 0.9, heavy: true }),
            ..AnimInput::idle(Dir8::Down)
        };
        let ev = a.update(DT, &touch);
        assert_eq!(ev.landed, Some(LandEvent { impact: 0.9, heavy: true }));
        assert_eq!(a.current().0, PlayerAnim::Land);
    }

    #[test]
    fn sharp_reversal_skids_once_and_then_resumes_walk() {
        let mut a = PlayerAnimator::new();
        let right = moving_input([1.0, 0.0], Dir8::Right, false, 68.0);
        for _ in 0..30 {
            a.update(DT, &right);
        }
        let left = moving_input([-1.0, 0.0], Dir8::Left, false, 68.0);
        let ev = a.update(DT, &left);
        assert!(ev.skid, "reversal triggers the skid one-shot");
        assert_eq!(a.current().0, PlayerAnim::Turn);
        // Keep moving left: no second skid during the cooldown, then Walk resumes.
        let mut skids = 0;
        let mut saw_walk = false;
        for _ in 0..40 {
            let ev = a.update(DT, &left);
            if ev.skid {
                skids += 1;
            }
            let (c, _) = a.current();
            if c == PlayerAnim::Walk {
                saw_walk = true;
            }
        }
        assert_eq!(skids, 0, "no repeated skid on continuous left movement");
        assert!(saw_walk, "walk resumes after the turn one-shot");
    }

    #[test]
    fn tiny_direction_noise_does_not_skid() {
        let mut a = PlayerAnimator::new();
        let right = moving_input([1.0, 0.0], Dir8::Right, false, 68.0);
        for _ in 0..20 {
            a.update(DT, &right);
        }
        // 90-degree turn: facing changes, but no skid one-shot.
        let down = moving_input([0.0, 1.0], Dir8::Down, false, 68.0);
        let ev = a.update(DT, &down);
        assert!(!ev.skid);
        assert_eq!(a.current().0, PlayerAnim::Walk);
    }

    #[test]
    fn skid_reads_a_quick_tap_reverse_but_not_a_late_one() {
        // Tap-reverse: release, a couple of neutral frames, then press the other way.
        let mut quick = PlayerAnimator::new();
        let right = moving_input([1.0, 0.0], Dir8::Right, false, 68.0);
        let idle = AnimInput::idle(Dir8::Right);
        for _ in 0..20 {
            quick.update(DT, &right);
        }
        for _ in 0..3 {
            quick.update(DT, &idle);
        }
        let left = moving_input([-1.0, 0.0], Dir8::Left, false, 68.0);
        let ev = quick.update(DT, &left);
        assert!(ev.skid, "a tap-reverse within the memory window should skid");
        assert_eq!(quick.current().0, PlayerAnim::Turn);

        // A longer pause first: no stale skid.
        let mut slow = PlayerAnimator::new();
        for _ in 0..20 {
            slow.update(DT, &right);
        }
        for _ in 0..20 {
            slow.update(DT, &idle);
        }
        let ev = slow.update(DT, &left);
        assert!(!ev.skid, "a reversal after standing for 0.3 s must not skid");
        assert_eq!(slow.current().0, PlayerAnim::Walk);
    }

    #[test]
    fn pushing_into_a_wall_bumps_periodically_without_footsteps() {
        let mut a = PlayerAnimator::new();
        let push = AnimInput {
            facing: Dir8::Right,
            moving: false,
            sprinting: false,
            dir: [1.0, 0.0],
            moved: 0.0,
            intended: 68.0 * DT,
            jump_started: false,
            jump_vel: 0.0,
            cliff_falling: false,
            landed: None,
            swimming: false,
        };
        let mut bumps = 0;
        for _ in 0..(60 * 2) {
            let ev = a.update(DT, &push);
            assert!(ev.footstep.is_none());
            if ev.bump {
                bumps += 1;
            }
            assert_eq!(a.current().0, PlayerAnim::Walk);
            assert_eq!(a.current().1, 0);
        }
        // Bump at t≈0, 0.36, 0.72, 1.08, 1.44, 1.80 → 6 in 2 s.
        assert!((5..=7).contains(&bumps), "expected periodic bumps, got {bumps}");
    }

    #[test]
    fn walking_again_after_landing_does_not_skid_from_stale_direction() {
        let mut a = PlayerAnimator::new();
        let right = moving_input([1.0, 0.0], Dir8::Right, false, 68.0);
        for _ in 0..20 {
            a.update(DT, &right);
        }
        let land = AnimInput {
            landed: Some(LandEvent { impact: 0.4, heavy: false }),
            ..AnimInput::idle(Dir8::Right)
        };
        a.update(DT, &land);
        let idle = AnimInput::idle(Dir8::Right);
        for _ in 0..20 {
            a.update(DT, &idle);
        }
        let left = moving_input([-1.0, 0.0], Dir8::Left, false, 68.0);
        let ev = a.update(DT, &left);
        assert!(!ev.skid, "landing/idle clears the previous travel direction");
    }

    #[test]
    fn reset_returns_to_initial_idle_state() {
        let mut a = PlayerAnimator::new();
        let run = moving_input([0.0, -1.0], Dir8::Up, true, 104.0);
        for _ in 0..40 {
            a.update(DT, &run);
        }
        a.reset();
        let (clip, frame) = a.current();
        assert_eq!(clip, PlayerAnim::Idle);
        assert_eq!(frame, 0);
        assert!(!a.is_airborne());
        assert!(!a.is_landing());
        assert_eq!(a.stride_phase(), 0.0);
    }

    #[test]
    fn swimming_plays_distance_synced_stroke_cycle_and_idle_tread() {
        let mut a = PlayerAnimator::new();
        // Idle treading: SwimIdle loops through all 4 frames over ~1.04 s.
        let idle = AnimInput::swim_idle(Dir8::Down);
        let mut frames = [false; 4];
        for _ in 0..90 {
            let ev = a.update(DT, &idle);
            let (clip, f) = a.current();
            assert_eq!(clip, PlayerAnim::SwimIdle);
            frames[f] = true;
            assert!(ev.footstep.is_none() && ev.landed.is_none() && ev.swim_stroke.is_none());
        }
        assert!(frames.iter().all(|&s| s), "all 4 SwimIdle frames should play");
        assert!(a.is_swimming());

        // Moving: Swim clip, distance-synced; a 30 px cycle is 6 frames and 2 strokes.
        let speed = 68.0 * SWIM_SPEED_MULT;
        let moving = AnimInput {
            moving: true,
            sprinting: false,
            dir: [1.0, 0.0],
            moved: speed * DT,
            intended: speed * DT,
            ..AnimInput::swim_idle(Dir8::Right)
        };
        let mut swim_frames = [false; 6];
        let mut strokes = Vec::new();
        let mut dist = 0.0f32;
        for _ in 0..(3 * 60) {
            let ev = a.update(DT, &moving);
            dist += moving.moved;
            let (clip, f) = a.current();
            assert_eq!(clip, PlayerAnim::Swim);
            swim_frames[f] = true;
            if let Some(side) = ev.swim_stroke {
                strokes.push(side);
            }
            assert!(ev.footstep.is_none(), "swimming emits no footstep events");
        }
        assert!(swim_frames.iter().all(|&s| s), "all 6 Swim frames should play");
        let expected = (dist / (SWIM_CYCLE_PX * 0.5)).floor() as usize; // 2 strokes / cycle
        assert!(
            (strokes.len() as i32 - expected as i32).abs() <= 1,
            "got {} strokes over {:.1}px (expected ~{})",
            strokes.len(),
            dist,
            expected
        );
        for pair in strokes.windows(2) {
            assert_ne!(pair[0], pair[1], "stroke arms alternate");
        }

        // Distance sync: one 30 px cycle visits frames 0..5 in order regardless of dt,
        // then wraps back to frame 0 on the pixel that completes the cycle.
        let mut b = PlayerAnimator::new();
        let fast = AnimInput {
            moving: true,
            sprinting: true,
            moved: 1.0,
            intended: 1.0,
            ..AnimInput::swim_idle(Dir8::Left)
        };
        let mut order = Vec::new();
        // 32 px of travel: one full 30 px cycle plus a bit, so frame 0 wraps back in.
        for _ in 0..SWIM_CYCLE_PX as usize + 2 {
            b.update(DT, &fast);
            let (clip, f) = b.current();
            assert_eq!(clip, PlayerAnim::Swim);
            if order.last() != Some(&f) {
                order.push(f);
            }
        }
        assert_eq!(order, vec![0, 1, 2, 3, 4, 5, 0]);
        // A frame without movement while still swimming treads immediately.
        let ev = b.update(DT, &AnimInput::swim_idle(Dir8::Left));
        assert!(ev.swim_stroke.is_none());
        assert_eq!(b.current(), (PlayerAnim::SwimIdle, 0));
    }

    #[test]
    fn swimming_beats_landing_and_leaving_water_resumes_ground_clips() {
        let mut a = PlayerAnimator::new();
        // A hop that lands in deep water reports both landing + swimming; swimming wins.
        let touch = AnimInput {
            landed: Some(LandEvent { impact: 0.45, heavy: false }),
            ..AnimInput::swim_idle(Dir8::Up)
        };
        let ev = a.update(DT, &touch);
        assert!(ev.landed.is_none(), "deep-water touchdown must not emit a dry landing");
        assert_eq!(a.current(), (PlayerAnim::SwimIdle, 0));
        assert!(a.is_swimming());
        // A Space press while swimming is ignored (the swim state owns the body).
        let hop = AnimInput {
            jump_started: true,
            ..AnimInput::swim_idle(Dir8::Up)
        };
        a.update(DT, &hop);
        assert!(matches!(a.current().0, PlayerAnim::SwimIdle | PlayerAnim::Swim));
        assert!(a.is_swimming());
        // Leaving the water hands control back to the ground machine on the same frame.
        let walk = moving_input([0.0, 1.0], Dir8::Down, false, 68.0);
        let ev = a.update(DT, &walk);
        assert!(!a.is_swimming());
        assert_eq!(a.current().0, PlayerAnim::Walk);
        assert!(ev.swim_stroke.is_none());
        let ev = a.update(DT, &AnimInput::idle(Dir8::Down));
        assert_eq!(a.current().0, PlayerAnim::Idle);
        assert!(ev.footstep.is_none());
        // Re-entering water starts a fresh stroke session from frame 0 / phase 0.
        let swim = AnimInput {
            moving: true,
            moved: 1.0,
            intended: 1.0,
            dir: [1.0, 0.0],
            ..AnimInput::swim_idle(Dir8::Right)
        };
        a.update(DT, &swim);
        assert_eq!(a.current(), (PlayerAnim::Swim, 0));
        assert!(a.is_swimming());
    }

    #[test]
    fn swimming_has_no_turn_skid_or_footsteps() {
        let mut a = PlayerAnimator::new();
        let right = AnimInput {
            moving: true,
            moved: 2.0,
            intended: 2.0,
            dir: [1.0, 0.0],
            ..AnimInput::swim_idle(Dir8::Right)
        };
        for _ in 0..10 {
            a.update(DT, &right);
        }
        let left = AnimInput {
            moving: true,
            moved: 2.0,
            intended: 2.0,
            dir: [-1.0, 0.0],
            ..AnimInput::swim_idle(Dir8::Left)
        };
        let mut saw_turn = false;
        for _ in 0..10 {
            let ev = a.update(DT, &left);
            assert!(!ev.skid, "no skid while swimming");
            assert!(ev.footstep.is_none());
            if a.current().0 == PlayerAnim::Turn {
                saw_turn = true;
            }
        }
        assert!(!saw_turn, "swimming reverses smoothly without a Turn one-shot");
    }
}
