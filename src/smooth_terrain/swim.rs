//! Depth-based wading and swimming rules for the smooth-terrain explorer.
//!
//! The open-world water keeps one normalized depth field (`0.0` at the waterline,
//! `1.0` in the deepest ocean / river channel). This module turns the depth under the
//! explorer's feet into a single [`WaterPosture`] and derives every water rule from it:
//! movement speed, hop power, current drag, how far the body sinks under the waterline
//! and which water tint colours the submerged silhouette. Keeping these rules pure and
//! free of Bevy types lets the runtime, the renderer and the animation tests agree on
//! exactly the same thresholds.
//!
//! The thresholds intentionally match the water shader's world branch
//! (`water_pixel.wesl`: `char_swim = char_depth > 0.36`) and the fixed-scene player
//! (`crate::player::WaterPosture`), so the rendered swim ring/reflection switches to its
//! swim look on the same frame the mechanics start swimming.

use crate::water::{
    COLOR_ABYSS, COLOR_DEEP, COLOR_MID, COLOR_SHALLOW, COLOR_SHOAL, MAX_WADE_DEPTH,
    RIVER_FLOW_MAX_PX_PER_SEC,
};

/// Depths at or below this are dry land (the tile renderer's entry-splash threshold).
pub const WATER_DRY_MAX: f32 = 0.02;
/// Up to here water only covers the boots / ankles.
pub const WADE_ANKLE_MAX: f32 = 0.14;
/// Up to here water reaches the knees / shins.
pub const WADE_KNEE_MAX: f32 = 0.25;
/// Up to here the explorer can still wade (waist / lower chest). Deeper than this the
/// feet leave the bed and the explorer swims. Matches the shader's swim cutoff.
pub const SWIM_DEPTH: f32 = MAX_WADE_DEPTH;
/// Swim speed as a fraction of the base walk/sprint speed (same feel as the fixed scenes).
pub const SWIM_SPEED_MULT: f32 = 0.68;
/// How many rows of the 32-px explorer cell can be hidden under the waterline while
/// wading; at [`SWIM_DEPTH`] the water reaches the waist / lower chest.
pub const MAX_WADE_SUBMERGE_PX: f32 = 10.0;
/// How many rows of the 32-px explorer cell sit below the waterline while floating in
/// deep water (`Swim` / `SwimIdle`): one row deeper than waist wading so the upper chest,
/// paddling arms and head bob cleanly above the surface while the legs kick underneath.
pub const FLOAT_SUBMERGE_PX: u8 = 11;

/// Posture derived from the normalized water depth at the explorer's feet.
///
/// Order is shallow → deep: `Dry < Ankle < Knee < Waist < Swim`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WaterPosture {
    Dry,
    Ankle,
    Knee,
    Waist,
    Swim,
}

impl WaterPosture {
    /// Classify a normalized depth (`0.0`..`1.0`). NaN and negative depths count as dry.
    #[inline]
    pub fn from_depth(depth: f32) -> Self {
        if !(depth > WATER_DRY_MAX) {
            WaterPosture::Dry
        } else if depth <= WADE_ANKLE_MAX {
            WaterPosture::Ankle
        } else if depth <= WADE_KNEE_MAX {
            WaterPosture::Knee
        } else if depth <= SWIM_DEPTH {
            WaterPosture::Waist
        } else {
            WaterPosture::Swim
        }
    }

    /// True for every posture standing in water (wading or swimming).
    #[inline]
    pub fn is_in_water(self) -> bool {
        self != WaterPosture::Dry
    }

    /// True while standing/walking in shallow water (ankle, knee or waist deep).
    #[inline]
    pub fn is_wading(self) -> bool {
        matches!(
            self,
            WaterPosture::Ankle | WaterPosture::Knee | WaterPosture::Waist
        )
    }

    /// True once the water is deep enough to float and swim.
    #[inline]
    pub fn is_swimming(self) -> bool {
        self == WaterPosture::Swim
    }

    /// Human-readable lower-case name (HUD, docs, test messages).
    pub const fn name(self) -> &'static str {
        match self {
            WaterPosture::Dry => "dry",
            WaterPosture::Ankle => "ankle-deep",
            WaterPosture::Knee => "knee-deep",
            WaterPosture::Waist => "waist-deep",
            WaterPosture::Swim => "swimming",
        }
    }

    /// Movement speed multiplier for a walk/sprint at this depth.
    ///
    /// Dry land is 1.0. Wading slows step by step (ankles 0.86 → knees 0.72 → waist
    /// 0.66 → 0.55 just before the swim threshold). Swimming stays at the same 0.68
    /// multiplier as the fixed water scenes, so a fast swim (sprint held) is a clear
    /// speed tier between walking and running.
    #[inline]
    pub fn speed_multiplier(self, depth: f32) -> f32 {
        match self {
            WaterPosture::Dry => 1.0,
            WaterPosture::Ankle => 0.86,
            WaterPosture::Knee => 0.72,
            WaterPosture::Waist => {
                let t = ((depth - WADE_KNEE_MAX) / (SWIM_DEPTH - WADE_KNEE_MAX)).clamp(0.0, 1.0);
                0.66 - 0.11 * t
            }
            WaterPosture::Swim => SWIM_SPEED_MULT,
        }
    }

    /// Fraction of the normal hop power available at this posture (`0.0` = hopping is
    /// refused). Ankles and knees still allow a damped hop to splash across the
    /// shallows; once the water reaches the waist or deeper, there is nothing solid to
    /// push off from, so Space does nothing.
    #[inline]
    pub fn hop_power(self) -> f32 {
        match self {
            WaterPosture::Dry => 1.0,
            WaterPosture::Ankle => 0.85,
            WaterPosture::Knee => 0.65,
            WaterPosture::Waist | WaterPosture::Swim => 0.0,
        }
    }

    /// True when Space may start a hop at this posture.
    #[inline]
    pub fn can_hop(self) -> bool {
        self.hop_power() > 0.0
    }

    /// How strongly a current pushes a grounded, in-water explorer. Wading drag grows
    /// with depth (a gentle ankle tug → a steady pull at the waist); a swimmer floating
    /// in the channel is carried much more strongly. Dry land is never pushed.
    #[inline]
    pub fn current_factor(self, depth: f32) -> f32 {
        match self {
            WaterPosture::Dry => 0.0,
            WaterPosture::Swim => 0.56,
            _ => 0.18 + 0.28 * (depth / SWIM_DEPTH).clamp(0.0, 1.0),
        }
    }

    /// Rows of the 32-px character hidden under the waterline while wading (0 for dry
    /// land and for `Swim`; see [`WaterPosture::submerge_px`] for the full water crop
    /// including [`FLOAT_SUBMERGE_PX`]). Rounded to whole pixels because the sprite is pixel
    /// art.
    ///
    /// The mapping is linear in depth: the first pixels cover the boots (ankles), the
    /// knee band hides the shins, and the waist band ends at the hide-10-rows torso cut
    /// just before the swim clip takes over.
    #[inline]
    pub fn wade_submerge_px(self, depth: f32) -> u8 {
        if !self.is_wading() {
            return 0;
        }
        let t = (depth / SWIM_DEPTH).clamp(0.0, 1.0);
        (t * MAX_WADE_SUBMERGE_PX)
            .round()
            .clamp(1.0, MAX_WADE_SUBMERGE_PX) as u8
    }

    /// Total rows of the 32-px explorer cell hidden under the waterline (0 on dry land,
    /// `1..=10` while wading, and [`FLOAT_SUBMERGE_PX`] = 11 while floating in deep water).
    #[inline]
    pub fn submerge_px(self, depth: f32) -> u8 {
        match self {
            WaterPosture::Swim => FLOAT_SUBMERGE_PX,
            _ => self.wade_submerge_px(depth),
        }
    }
}

/// Speed multiplier for a walk/sprint at `depth` (convenience wrapper).
#[inline]
pub fn speed_multiplier(depth: f32) -> f32 {
    WaterPosture::from_depth(depth).speed_multiplier(depth)
}

/// Whether Space starts a hop at `depth`.
#[inline]
pub fn can_hop(depth: f32) -> bool {
    WaterPosture::from_depth(depth).can_hop()
}

/// Hop launch velocity at `depth`: full power on dry land, damped in ankle/knee water
/// and zero in waist-deep water or while swimming.
#[inline]
pub fn hop_velocity(base: f32, depth: f32) -> f32 {
    base * WaterPosture::from_depth(depth).hop_power()
}

/// Displacement `(dx, dy)` added this frame by the local current. `flow` is the water's
/// flow direction (any length; normalized here) and `flow_speed` is its normalized
/// strength (`0.0..=1.0`, as stored in the world flow field). Only in-water postures
/// drift; dry land is never moved by a current.
#[inline]
pub fn current_push(
    posture: WaterPosture,
    depth: f32,
    flow: [f32; 2],
    flow_speed: f32,
    dt: f32,
) -> [f32; 2] {
    if !posture.is_in_water() || !(flow_speed > 0.05) || !(dt > 0.0) {
        return [0.0, 0.0];
    }
    let len = (flow[0] * flow[0] + flow[1] * flow[1]).sqrt();
    if !(len > 1e-4) || !len.is_finite() {
        return [0.0, 0.0];
    }
    let speed = RIVER_FLOW_MAX_PX_PER_SEC
        * flow_speed.clamp(0.0, 1.0)
        * posture.current_factor(depth);
    [flow[0] / len * speed * dt, flow[1] / len * speed * dt]
}

/// Water tint for the submerged body silhouette, matched to the water depth bands of
/// the water shader (clear shoal → abyss blue). Same thresholds as the fixed scenes.
#[inline]
pub fn depth_water_tint(depth: f32) -> [u8; 4] {
    if depth >= 0.74 {
        COLOR_ABYSS
    } else if depth >= 0.54 {
        COLOR_DEEP
    } else if depth >= 0.34 {
        COLOR_MID
    } else if depth >= 0.16 {
        COLOR_SHALLOW
    } else {
        COLOR_SHOAL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posture_thresholds_match_the_water_depth_bands() {
        assert_eq!(WaterPosture::from_depth(0.0), WaterPosture::Dry);
        assert_eq!(WaterPosture::from_depth(0.02), WaterPosture::Dry);
        assert_eq!(WaterPosture::from_depth(0.021), WaterPosture::Ankle);
        assert_eq!(WaterPosture::from_depth(WADE_ANKLE_MAX), WaterPosture::Ankle);
        assert_eq!(WaterPosture::from_depth(0.141), WaterPosture::Knee);
        assert_eq!(WaterPosture::from_depth(WADE_KNEE_MAX), WaterPosture::Knee);
        assert_eq!(WaterPosture::from_depth(0.251), WaterPosture::Waist);
        assert_eq!(WaterPosture::from_depth(SWIM_DEPTH), WaterPosture::Waist);
        assert_eq!(WaterPosture::from_depth(0.361), WaterPosture::Swim);
        assert_eq!(WaterPosture::from_depth(1.0), WaterPosture::Swim);
        // Defensive: NaN / negative depths are dry, never "swimming".
        assert_eq!(WaterPosture::from_depth(f32::NAN), WaterPosture::Dry);
        assert_eq!(WaterPosture::from_depth(-0.5), WaterPosture::Dry);
        // Shader parity: `char_swim = char_depth > 0.36` in water_pixel.wesl.
        assert!((SWIM_DEPTH - 0.36).abs() < 1e-6);
    }

    #[test]
    fn posture_predicates_partition_the_water_states() {
        let states = [
            WaterPosture::Dry,
            WaterPosture::Ankle,
            WaterPosture::Knee,
            WaterPosture::Waist,
            WaterPosture::Swim,
        ];
        for p in states {
            assert_eq!(p.is_in_water(), p != WaterPosture::Dry, "{p:?}");
            assert_eq!(p.is_swimming(), p == WaterPosture::Swim, "{p:?}");
            assert_eq!(
                p.is_wading(),
                matches!(
                    p,
                    WaterPosture::Ankle | WaterPosture::Knee | WaterPosture::Waist
                ),
                "{p:?}"
            );
            assert!(!p.name().is_empty());
        }
        assert_eq!(
            states.map(|p| p.name()),
            ["dry", "ankle-deep", "knee-deep", "waist-deep", "swimming"]
        );
    }

    #[test]
    fn speed_drops_with_depth_and_swimming_has_its_own_tier() {
        assert_eq!(speed_multiplier(0.0), 1.0);
        assert_eq!(speed_multiplier(0.10), 0.86);
        assert_eq!(speed_multiplier(0.20), 0.72);
        let waist_shallow = speed_multiplier(0.26);
        let waist_deep = speed_multiplier(0.36);
        assert!(waist_shallow <= 0.66 + 1e-6 && waist_shallow > 0.60);
        assert!(waist_deep <= 0.56 + 1e-6 && waist_deep >= 0.55 - 1e-6);
        assert!(waist_shallow > waist_deep, "waist wading keeps slowing with depth");
        let swim = speed_multiplier(0.60);
        assert_eq!(swim, SWIM_SPEED_MULT);
        assert!(swim > waist_deep, "floating is faster than slogging at waist depth");
        assert_eq!(speed_multiplier(1.0), SWIM_SPEED_MULT);
        // Tiers: swimming is faster than the deepest waist-deep wading, a touch slower
        // than knee-deep walking, and a fast swim (sprint held) edges out a dry walk.
        let walk = 68.0_f32;
        let sprint = 104.0_f32;
        assert!(swim > speed_multiplier(0.36));
        assert!(swim < speed_multiplier(0.20));
        assert!(sprint * swim < sprint);
        assert!(sprint * swim > walk * swim);
        assert!(sprint * swim > walk);
    }

    #[test]
    fn hop_power_fades_with_depth_and_stops_at_waist() {
        assert_eq!(hop_velocity(78.0, 0.0), 78.0);
        assert!((hop_velocity(78.0, 0.10) - 78.0 * 0.85).abs() < 1e-4);
        assert!((hop_velocity(78.0, 0.20) - 78.0 * 0.65).abs() < 1e-4);
        assert_eq!(hop_velocity(78.0, 0.30), 0.0);
        assert_eq!(hop_velocity(78.0, 0.50), 0.0);
        assert!(can_hop(0.0));
        assert!(can_hop(0.14));
        assert!(can_hop(0.25));
        assert!(!can_hop(0.26));
        assert!(!can_hop(0.36));
        assert!(!can_hop(0.361));
        // A knee-deep hop cannot reach as high as a dry hop (v² / 2g).
        let dry_apex = 78.0_f32.powi(2) / (2.0 * 250.0);
        let knee_apex = hop_velocity(78.0, 0.20).powi(2) / (2.0 * 250.0);
        assert!(knee_apex < dry_apex * 0.5);
        assert!(knee_apex > 0.0);
    }

    #[test]
    fn wade_submerge_rows_grow_with_depth_and_never_exceed_the_torso_cut() {
        assert_eq!(WaterPosture::from_depth(0.0).wade_submerge_px(0.0), 0);
        assert_eq!(WaterPosture::Dry.wade_submerge_px(0.02), 0);
        let shore = WaterPosture::Ankle.wade_submerge_px(0.03);
        assert_eq!(shore, 1, "just inside the waterline hides one boot row");
        let ankle = WaterPosture::Ankle.wade_submerge_px(0.14);
        let knee = WaterPosture::Knee.wade_submerge_px(0.25);
        let waist = WaterPosture::Waist.wade_submerge_px(0.36);
        assert_eq!(ankle, 4);
        assert_eq!(knee, 7);
        assert_eq!(waist, 10);
        for d in [0.03, 0.10, 0.14, 0.20, 0.25, 0.30, 0.36] {
            let p = WaterPosture::from_depth(d);
            let rows = p.wade_submerge_px(d);
            assert!((1..=10).contains(&rows), "depth {d} rows {rows}");
        }
        let mut prev = 0u8;
        let mut d = 0.03_f32;
        while d <= 0.36 {
            let p = WaterPosture::from_depth(d);
            let rows = p.wade_submerge_px(d);
            assert!(rows >= prev, "submerge rows must not shrink as depth grows ({d})");
            prev = rows;
            d += 0.01;
        }
        // Swimming and dry land return 0 from `wade_submerge_px`; `submerge_px` adds
        // `FLOAT_SUBMERGE_PX` (11) for deep-water floating.
        assert_eq!(WaterPosture::Swim.wade_submerge_px(0.6), 0);
        assert_eq!(WaterPosture::Dry.wade_submerge_px(0.0), 0);
        assert_eq!(WaterPosture::Dry.submerge_px(0.0), 0);
        assert_eq!(WaterPosture::Waist.submerge_px(0.36), 10);
        assert_eq!(WaterPosture::Swim.submerge_px(0.361), FLOAT_SUBMERGE_PX);
        assert_eq!(WaterPosture::Swim.submerge_px(1.0), FLOAT_SUBMERGE_PX);
    }

    #[test]
    fn current_push_scales_with_depth_and_swimming_and_keeps_direction() {
        let flow = [0.6, 0.8];
        assert_eq!(current_push(WaterPosture::Dry, 0.0, flow, 0.8, 0.016), [0.0, 0.0]);
        assert_eq!(
            current_push(WaterPosture::Swim, 0.6, flow, 0.0, 0.016),
            [0.0, 0.0],
            "still water never pushes"
        );
        assert_eq!(
            current_push(WaterPosture::Swim, 0.6, [0.0, 0.0], 0.8, 0.016),
            [0.0, 0.0],
            "a zero flow vector never pushes"
        );
        let ankle = current_push(WaterPosture::Ankle, 0.10, flow, 0.8, 0.016);
        let waist = current_push(WaterPosture::Waist, 0.35, flow, 0.8, 0.016);
        let swim = current_push(WaterPosture::Swim, 0.60, flow, 0.8, 0.016);
        let mag = |v: [f32; 2]| (v[0] * v[0] + v[1] * v[1]).sqrt();
        assert!(mag(ankle) > 0.0);
        assert!(mag(waist) > mag(ankle), "waist wading is pulled harder than ankles");
        assert!(mag(swim) > mag(waist), "swimming is carried hardest");
        for v in [ankle, waist, swim] {
            let m = mag(v);
            assert!((v[0] / m - 0.6).abs() < 1e-3 && (v[1] / m - 0.8).abs() < 1e-3);
        }
        // Double dt = double displacement; non-unit flow vectors are normalized.
        let doubled = current_push(WaterPosture::Swim, 0.60, flow, 0.8, 0.032);
        assert!((mag(doubled) - mag(swim) * 2.0).abs() < 1e-4);
        let scaled_flow = current_push(WaterPosture::Swim, 0.60, [3.0, 4.0], 0.8, 0.016);
        assert!((scaled_flow[0] - swim[0]).abs() < 1e-4);
        assert!((scaled_flow[1] - swim[1]).abs() < 1e-4);
        // A full-strength river moves a swimmer ~19 px/s (0.56 × 34), never faster than
        // swimming itself: the current assists/hinders, it does not hijack control.
        assert!(RIVER_FLOW_MAX_PX_PER_SEC * 0.56 < SWIM_SPEED_MULT * 68.0);
    }

    #[test]
    fn depth_tint_steps_through_the_water_palette() {
        assert_eq!(depth_water_tint(0.05), COLOR_SHOAL);
        assert_eq!(depth_water_tint(0.30), COLOR_SHALLOW);
        assert_eq!(depth_water_tint(0.36), COLOR_MID);
        assert_eq!(depth_water_tint(0.60), COLOR_DEEP);
        assert_eq!(depth_water_tint(0.80), COLOR_ABYSS);
        // The tint actually darkens with depth (luminance falls band by band).
        let lum = |c: [u8; 4]| c[0] as u32 + c[1] as u32 + c[2] as u32;
        assert!(lum(COLOR_SHOAL) > lum(COLOR_SHALLOW));
        assert!(lum(COLOR_SHALLOW) > lum(COLOR_MID));
        assert!(lum(COLOR_MID) > lum(COLOR_DEEP));
        assert!(lum(COLOR_DEEP) > lum(COLOR_ABYSS));
    }
}
