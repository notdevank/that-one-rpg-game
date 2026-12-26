use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::water::{
    CENOTE_CX, CENOTE_CY, CharReflectionUniform, FishStartleQueue, PERSPECTIVE_Y_SCALE, POND_CX,
    POND_CY, SIM_FIXED_HZ, VIEW_HEIGHT, SWAMP_CX, SWAMP_CY, VIEW_WIDTH, WaterCanvasSprite,
    WaterSceneKind, WaterSim,
};

// ============================================================================
// NATURAL POND FISH SIMULATION (Territorial Cruisers + Small Loose Minnow Group)
// Strictly pixel-locked ImageFilterMode::Nearest rendering
// ============================================================================

const FISH_CANVAS_Z: f32 = 0.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FishSpecies {
    /// Solitary / loosely wandering koi cruising distinct coves around the pond.
    ShallowKoi,
    /// Small loose group of sunlit minnows that drift together near one shelf edge.
    Minnow,
    /// Calm deep cobalt koi drifting lazily through the deep cenote heart.
    DeepKoi,
}

#[derive(Clone, Copy, Debug)]
pub struct FishBoid {
    pub pos: Vec2,
    pub vel: Vec2,
    /// Soft personal territory anchor (spread around the whole lagoon so fish never clump!).
    pub home: Vec2,
    pub species: FishSpecies,
    pub variant: u8,
    pub phase: f32,
    /// Calm glide <-> lazy hover/turn rhythm like real pond fish.
    pub turn_timer: f32,
    pub hover_timer: f32,
    pub target_dir: Vec2,
    pub panic_timer: f32,
    pub ripple_cooldown: f32,
    pub length_px: f32,
}

#[derive(Resource)]
pub struct FishSchool {
    pub scene_revision: u64,
    pub fish: Vec<FishBoid>,
    pub elapsed: f32,
    pub rng_state: u64,
    pub image_handle: Handle<Image>,
}

#[derive(Component)]
pub struct FishCanvasSprite;

pub struct FishPlugin;

impl Plugin for FishPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, setup_fish_school)
            .add_systems(FixedUpdate, step_fish_simulation)
            .add_systems(Update, render_fish_pixel_layer);
    }
}

fn next_rand(rng: &mut u64) -> f32 {
    let mut x = *rng;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *rng = x;
    ((x >> 40) as f32) / ((1u64 << 24) as f32)
}

fn make_fish_image() -> Image {
    let mut img = Image::new_fill(
        Extent3d {
            width: VIEW_WIDTH as u32,
            height: VIEW_HEIGHT as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("fish_layer_nearest".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    img
}

impl FishSchool {
    pub fn spawn_default(sim: &WaterSim, image_handle: Handle<Image>) -> Self {
        let mut rng = 0x7A4B_3C2D_1E0F_9B8D_u64;
        let mut fish = Vec::with_capacity(14);

        let snap_valid = |x: f32, y: f32| -> Vec2 {
            let ix = x.round() as i32;
            let iy = y.round() as i32;
            if sim.in_view_bounds(ix, iy) && !sim.view_solid[sim.vidx(ix as usize, iy as usize)] {
                return Vec2::new(x, y);
            }
            // Search outward slightly for nearest open water cell
            for r in 2..=28 {
                for a in 0..12 {
                    let ang = (a as f32 / 12.0) * std::f32::consts::TAU;
                    let cx = x + ang.cos() * r as f32;
                    let cy = y + ang.sin() * r as f32;
                    let cix = cx.round() as i32;
                    let ciy = cy.round() as i32;
                    if sim.in_view_bounds(cix, ciy)
                        && !sim.view_solid[sim.vidx(cix as usize, ciy as usize)]
                    {
                        return Vec2::new(cx, cy);
                    }
                }
            }
            match sim.scene_kind {
                WaterSceneKind::Swamp => Vec2::new(SWAMP_CX, SWAMP_CY),
                WaterSceneKind::Pond => Vec2::new(POND_CX, POND_CY),
                _ => Vec2::new(CENOTE_CX, CENOTE_CY),
            }
        };

        if sim.scene_kind == WaterSceneKind::River {
            return Self {
                scene_revision: sim.scene_revision,
                fish: Vec::new(),
                elapsed: 0.0,
                rng_state: rng,
                image_handle,
            };
        }

        if sim.scene_kind == WaterSceneKind::Ocean {
            // Dedicated open-water shot: no schools or shallow fish clutter the sea.
            return Self {
                scene_revision: sim.scene_revision,
                fish: Vec::new(),
                elapsed: 0.0,
                rng_state: rng,
                image_handle,
            };
        }

        if sim.scene_kind == WaterSceneKind::Beach {
            // Beach has no fish: the surf, swash and east tide pool stay free of schools.
            return Self {
                scene_revision: sim.scene_revision,
                fish: Vec::new(),
                elapsed: 0.0,
                rng_state: rng,
                image_handle,
            };
        }

        if sim.scene_kind == WaterSceneKind::Pond {
            // Stillwater Pond: four territorial koi around the mirror pool, a small loose
            // minnow group over the deep heart, and one calm deep koi in the middle.
            let koi_homes: [(f32, f32, u8, f32); 4] = [
                (192.0, 128.0, 0, 10.5),
                (296.0, 140.0, 2, 11.0),
                (218.0, 178.0, 1, 9.5),
                (312.0, 174.0, 0, 10.0),
            ];
            for &(hx, hy, variant, len) in &koi_homes {
                let home = snap_valid(hx, hy);
                let ang = next_rand(&mut rng) * std::f32::consts::TAU;
                let dir =
                    Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE).normalize_or(Vec2::X);
                fish.push(FishBoid {
                    pos: home,
                    vel: dir * 11.0,
                    home,
                    species: FishSpecies::ShallowKoi,
                    variant,
                    phase: next_rand(&mut rng) * std::f32::consts::TAU,
                    turn_timer: 1.6 + next_rand(&mut rng) * 3.0,
                    hover_timer: 0.0,
                    target_dir: dir,
                    panic_timer: 0.0,
                    ripple_cooldown: 0.9 + next_rand(&mut rng) * 1.4,
                    length_px: len,
                });
            }
            let minnow_home = snap_valid(POND_CX + 26.0, POND_CY + 8.0);
            for i in 0..5u8 {
                let ox = (next_rand(&mut rng) - 0.5) * 30.0;
                let oy = (next_rand(&mut rng) - 0.5) * 14.0;
                let p = snap_valid(minnow_home.x + ox, minnow_home.y + oy);
                let ang = next_rand(&mut rng) * std::f32::consts::TAU;
                let dir =
                    Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE).normalize_or(Vec2::X);
                fish.push(FishBoid {
                    pos: p,
                    vel: dir * 18.0,
                    home: minnow_home,
                    species: FishSpecies::Minnow,
                    variant: i % 2,
                    phase: next_rand(&mut rng) * std::f32::consts::TAU,
                    turn_timer: 1.2 + next_rand(&mut rng) * 2.0,
                    hover_timer: 0.0,
                    target_dir: dir,
                    panic_timer: 0.0,
                    ripple_cooldown: 0.9 + next_rand(&mut rng) * 1.5,
                    length_px: 6.5,
                });
            }
            let deep_home = snap_valid(POND_CX, POND_CY);
            let ang = 0.7_f32;
            let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE).normalize_or(Vec2::X);
            fish.push(FishBoid {
                pos: deep_home,
                vel: dir * 9.0,
                home: deep_home,
                species: FishSpecies::DeepKoi,
                variant: 0,
                phase: next_rand(&mut rng) * std::f32::consts::TAU,
                turn_timer: 2.5 + next_rand(&mut rng) * 2.5,
                hover_timer: 0.0,
                target_dir: dir,
                panic_timer: 0.0,
                ripple_cooldown: 2.0,
                length_px: 13.0,
            });
            return Self {
                scene_revision: sim.scene_revision,
                fish,
                elapsed: 0.0,
                rng_state: rng,
                image_handle,
            };
        }

        if sim.scene_kind == WaterSceneKind::Swamp {
            // Gloamfen Swamp: two sluggish deep bog koi haunting the peat hollows and a small
            // loose minnow group dawdling along the central shelf.
            let koi_homes: [(f32, f32, u8, f32); 2] = [
                (SWAMP_CX + 14.0, SWAMP_CY + 6.0, 0, 12.5),
                (392.0, 178.0, 1, 11.5),
            ];
            for &(hx, hy, variant, len) in &koi_homes {
                let home = snap_valid(hx, hy);
                let ang = next_rand(&mut rng) * std::f32::consts::TAU;
                let dir =
                    Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE).normalize_or(Vec2::X);
                fish.push(FishBoid {
                    pos: home,
                    vel: dir * 8.0,
                    home,
                    species: FishSpecies::DeepKoi,
                    variant,
                    phase: next_rand(&mut rng) * std::f32::consts::TAU,
                    turn_timer: 2.4 + next_rand(&mut rng) * 3.0,
                    hover_timer: 0.4,
                    target_dir: dir,
                    panic_timer: 0.0,
                    ripple_cooldown: 1.4 + next_rand(&mut rng) * 1.8,
                    length_px: len,
                });
            }
            let minnow_home = snap_valid(SWAMP_CX - 34.0, SWAMP_CY + 24.0);
            for i in 0..5u8 {
                let ox = (next_rand(&mut rng) - 0.5) * 28.0;
                let oy = (next_rand(&mut rng) - 0.5) * 13.0;
                let p = snap_valid(minnow_home.x + ox, minnow_home.y + oy);
                let ang = next_rand(&mut rng) * std::f32::consts::TAU;
                let dir =
                    Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE).normalize_or(Vec2::X);
                fish.push(FishBoid {
                    pos: p,
                    vel: dir * 14.0,
                    home: minnow_home,
                    species: FishSpecies::Minnow,
                    variant: i % 2,
                    phase: next_rand(&mut rng) * std::f32::consts::TAU,
                    turn_timer: 1.4 + next_rand(&mut rng) * 2.2,
                    hover_timer: 0.0,
                    target_dir: dir,
                    panic_timer: 0.0,
                    ripple_cooldown: 1.1 + next_rand(&mut rng) * 1.7,
                    length_px: 6.5,
                });
            }
            return Self {
                scene_revision: sim.scene_revision,
                fish,
                elapsed: 0.0,
                rng_state: rng,
                image_handle,
            };
        }

        // 1. 7 Solitary Koi with DISTINCT home territories spaced cleanly all around the lagoon!
        let koi_homes: [(f32, f32, u8); 7] = [
            (184.0, 118.0, 0), // upper-left sandy shelf near lily pads
            (176.0, 186.0, 2), // lower-left shallow cove
            (242.0, 88.0, 1),  // north clear shallows
            (324.0, 96.0, 0),  // below waterfall plunge apron
            (366.0, 128.0, 2), // east lily pad cove
            (344.0, 206.0, 1), // south-east shallow shelf
            (242.0, 218.0, 0), // south-west rim
        ];
        for (i, &(hx, hy, variant)) in koi_homes.iter().enumerate() {
            let home = snap_valid(hx, hy);
            let ang = next_rand(&mut rng) * std::f32::consts::TAU;
            let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE).normalize_or(Vec2::X);
            fish.push(FishBoid {
                pos: home,
                vel: dir * 13.0,
                home,
                species: FishSpecies::ShallowKoi,
                variant,
                phase: next_rand(&mut rng) * std::f32::consts::TAU,
                turn_timer: 1.5 + next_rand(&mut rng) * 3.0,
                hover_timer: if i % 3 == 0 { 0.8 } else { 0.0 },
                target_dir: dir,
                panic_timer: 0.0,
                ripple_cooldown: 0.8 + next_rand(&mut rng) * 1.4,
                length_px: if i % 2 == 0 { 11.0 } else { 9.5 },
            });
        }

        // 2. Small Loose Trio/Quintet of 5 Minnows drifting lazily along the north-east shelf
        let minnow_home = snap_valid(318.0, 124.0);
        for i in 0..5u8 {
            let ox = (next_rand(&mut rng) - 0.5) * 26.0;
            let oy = (next_rand(&mut rng) - 0.5) * 16.0;
            let p = snap_valid(minnow_home.x + ox, minnow_home.y + oy);
            let dir = Vec2::new(-0.92, 0.38).normalize();
            fish.push(FishBoid {
                pos: p,
                vel: dir * 20.0,
                home: minnow_home,
                species: FishSpecies::Minnow,
                variant: i % 2,
                phase: next_rand(&mut rng) * std::f32::consts::TAU,
                turn_timer: 1.2 + next_rand(&mut rng) * 2.0,
                hover_timer: 0.0,
                target_dir: dir,
                panic_timer: 0.0,
                ripple_cooldown: 0.9 + next_rand(&mut rng) * 1.5,
                length_px: 6.5,
            });
        }

        // 3. 2 Calm Deep Shadow Koi gliding independently inside the deep cenote heart
        for (i, &(hx, hy)) in [(262.0, 146.0), (298.0, 168.0)].iter().enumerate() {
            let home = snap_valid(hx, hy);
            let ang = i as f32 * std::f32::consts::PI + 0.4;
            let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE).normalize_or(Vec2::X);
            fish.push(FishBoid {
                pos: home,
                vel: dir * 9.5,
                home,
                species: FishSpecies::DeepKoi,
                variant: i as u8,
                phase: next_rand(&mut rng) * std::f32::consts::TAU,
                turn_timer: 2.5 + next_rand(&mut rng) * 2.5,
                hover_timer: 0.0,
                target_dir: dir,
                panic_timer: 0.0,
                ripple_cooldown: 2.0,
                length_px: 13.0,
            });
        }

        Self {
            scene_revision: sim.scene_revision,
            fish,
            elapsed: 0.0,
            rng_state: rng,
            image_handle,
        }
    }

    /// Steps natural pond fish: territorial lazy cruising + hovering for koi, loose gentle schooling
    /// only for the small minnow group, tangential shore avoidance (never pulls to center!),
    /// wading/splash fleeing, and subtle tail ripples.
    pub fn step_boids(
        &mut self,
        dt: f32,
        sim: &mut WaterSim,
        player_pos: Vec2,
        player_wading: bool,
        startles: &[(f32, f32, f32)],
    ) {
        self.elapsed += dt;
        let n = self.fish.len();
        if n == 0 {
            return;
        }
        let inv_y = 1.0 / PERSPECTIVE_Y_SCALE;
        let snapshot: Vec<FishBoid> = self.fish.clone();

        for i in 0..n {
            let me = &snapshot[i];
            let (
                sep_r,
                nbr_r,
                cruise_spd,
                flee_spd,
                min_d,
                max_d,
                w_sep,
                w_ali,
                w_coh,
                home_leash,
            ) = match me.species {
                // Koi are mostly solitary cruisers with generous personal space & zero flock clumping!
                FishSpecies::ShallowKoi => {
                    (24.0, 32.0, 14.0, 56.0, 0.11, 0.56, 2.2, 0.0, 0.0, 48.0)
                }
                // Only the small minnow group gently schools together!
                FishSpecies::Minnow => {
                    (13.0, 36.0, 22.0, 74.0, 0.12, 0.52, 1.8, 0.95, 0.55, 76.0)
                }
                FishSpecies::DeepKoi => {
                    (26.0, 34.0, 9.5, 34.0, 0.52, 1.05, 1.9, 0.0, 0.0, 36.0)
                }
            };

            let mut sep = Vec2::ZERO;
            let mut ali = Vec2::ZERO;
            let mut coh_sum = Vec2::ZERO;
            let mut sep_count = 0.0_f32;
            let mut nbr_count = 0.0_f32;

            for (j, other) in snapshot.iter().enumerate() {
                if i == j {
                    continue;
                }
                let diff = me.pos - other.pos;
                let dist = (diff.x * diff.x + (diff.y * inv_y) * (diff.y * inv_y)).sqrt();
                if dist < 0.001 {
                    continue;
                }
                if dist < sep_r && other.species == me.species {
                    sep += diff.normalize() * ((sep_r - dist) / sep_r);
                    sep_count += 1.0;
                }
                if w_coh > 0.0 && other.species == me.species && dist < nbr_r {
                    ali += other.vel;
                    coh_sum += other.pos;
                    nbr_count += 1.0;
                }
            }

            // Lazy glide <-> brief hover/turn rhythm (authentic serene pond koi!)
            let mut turn_timer = me.turn_timer - dt;
            let mut hover_timer = (me.hover_timer - dt).max(0.0);
            let mut target_dir = me.target_dir;
            let mut panic = (me.panic_timer - dt).max(0.0);

            if turn_timer <= 0.0 {
                turn_timer = match me.species {
                    FishSpecies::ShallowKoi => 2.0 + next_rand(&mut self.rng_state) * 3.5,
                    FishSpecies::Minnow => 1.4 + next_rand(&mut self.rng_state) * 2.4,
                    FishSpecies::DeepKoi => 3.0 + next_rand(&mut self.rng_state) * 3.5,
                };
                // Gently pick a fresh natural heading (occasionally hover briefly for koi!)
                let ang = next_rand(&mut self.rng_state) * std::f32::consts::TAU;
                target_dir =
                    Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE).normalize_or(Vec2::X);
                if me.species == FishSpecies::ShallowKoi && next_rand(&mut self.rng_state) < 0.35 {
                    hover_timer = 0.7 + next_rand(&mut self.rng_state) * 1.1;
                }
            }

            let mut steer = Vec2::ZERO;
            // Smooth heading cruise force toward personal target_dir
            let desired_spd = if hover_timer > 0.0 && panic <= 0.0 {
                cruise_spd * 0.25
            } else {
                cruise_spd
            };
            steer += (target_dir * desired_spd - me.vel) * 1.15;

            // Gentle separation keeps everyone cleanly spaced across the lagoon
            if sep_count > 0.0 {
                steer += (sep / sep_count) * w_sep * 44.0;
            }
            // Loose schooling ONLY for minnows
            if nbr_count > 0.0 {
                let avg_vel = ali / nbr_count;
                if avg_vel.length_squared() > 0.01 {
                    steer += (avg_vel.normalize() * cruise_spd - me.vel) * w_ali;
                }
                let center = coh_sum / nbr_count;
                let to_center = center - me.pos;
                if to_center.length_squared() > 4.0 {
                    steer += to_center.normalize() * w_coh * 18.0;
                }
            }

            // Soft leash toward each fish's OWN cove/home territory (NOT the pond center!)
            let to_home = me.home - me.pos;
            let home_dist = (to_home.x * to_home.x + (to_home.y * inv_y) * (to_home.y * inv_y)).sqrt();
            if home_dist > home_leash && home_dist > 0.001 {
                let pull = ((home_dist - home_leash) / 40.0).clamp(0.0, 1.0);
                steer += to_home.normalize() * (22.0 + pull * 36.0);
                if panic <= 0.0 {
                    target_dir = target_dir.lerp(to_home.normalize(), 0.04).normalize_or(Vec2::X);
                }
            }

            // Flee from wading player!
            let mut escape_dir = Vec2::ZERO;
            if player_wading {
                let diff = me.pos - player_pos;
                let p_dist = (diff.x * diff.x + (diff.y * inv_y) * (diff.y * inv_y)).sqrt();
                let flee_r = match me.species {
                    FishSpecies::Minnow => 52.0,
                    FishSpecies::ShallowKoi => 46.0,
                    FishSpecies::DeepKoi => 34.0,
                };
                if p_dist < flee_r && p_dist > 0.001 {
                    let urgency = 1.0 - (p_dist / flee_r);
                    let away = diff.normalize();
                    escape_dir += away * (1.0 + urgency);
                    steer += away * (260.0 + urgency * 360.0);
                    panic = panic.max(0.65 + urgency * 0.85);
                    hover_timer = 0.0;
                    target_dir = away;
                }
            }

            // Flee from water click / jump splash startles!
            for &(sx, sy, srad) in startles {
                let diff = me.pos - Vec2::new(sx, sy);
                let s_dist = (diff.x * diff.x + (diff.y * inv_y) * (diff.y * inv_y)).sqrt();
                if s_dist < srad && s_dist > 0.001 {
                    let urgency = 1.0 - (s_dist / srad);
                    let away = diff.normalize();
                    escape_dir += away * (1.0 + urgency);
                    steer += away * (300.0 + urgency * 380.0);
                    panic = panic.max(0.85 + urgency * 0.90);
                    hover_timer = 0.0;
                    target_dir = away;
                }
            }

            // Tangential shoreline / boulder avoidance — curves smoothly ALONG the bank instead
            // of funneling every fish straight into the middle of the cenote!
            let heading = if me.vel.length_squared() > 0.05 {
                me.vel.normalize()
            } else {
                target_dir
            };
            let is_bad = |p: Vec2| -> bool {
                let ix = p.x.round() as i32;
                let iy = p.y.round() as i32;
                if !sim.in_view_bounds(ix, iy) {
                    return true;
                }
                let idx = sim.vidx(ix as usize, iy as usize);
                sim.view_solid[idx] || sim.view_depth[idx] < min_d || sim.view_depth[idx] > max_d
            };
            let rot = |v: Vec2, a: f32| -> Vec2 {
                let (s, c) = a.sin_cos();
                Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
            };
            let look_dist = if panic > 0.0 { 16.0 } else { 20.0 };
            let fwd_pt = me.pos + heading * Vec2::new(look_dist, look_dist * PERSPECTIVE_Y_SCALE);
            let left_dir = rot(heading, -0.82);
            let right_dir = rot(heading, 0.82);
            let left_pt = me.pos + left_dir * Vec2::new(look_dist, look_dist * PERSPECTIVE_Y_SCALE);
            let right_pt =
                me.pos + right_dir * Vec2::new(look_dist, look_dist * PERSPECTIVE_Y_SCALE);

            let bad_f = is_bad(fwd_pt);
            let bad_l = is_bad(left_pt);
            let bad_r = is_bad(right_pt);
            if bad_f || bad_l || bad_r {
                let turn_dir = if !bad_l && bad_r {
                    left_dir
                } else if bad_l && !bad_r {
                    right_dir
                } else if !bad_l && !bad_r {
                    // Pick whichever tangent keeps it closer to its own home cove
                    let dl = (left_pt - me.home).length_squared();
                    let dr = (right_pt - me.home).length_squared();
                    if dl <= dr { left_dir } else { right_dir }
                } else {
                    // Completely cornered: gently steer back toward its own home cove
                    (me.home - me.pos).normalize_or(Vec2::new(-heading.x, -heading.y))
                };
                steer += turn_dir * 165.0;
                if panic <= 0.0 {
                    target_dir = turn_dir;
                }
            }

            // Integrate velocity & clamp speeds
            let mut vel = me.vel + steer * dt;
            let spd_cap = if panic > 0.0 {
                flee_spd
            } else if hover_timer > 0.0 {
                cruise_spd * 0.45
            } else {
                cruise_spd * 1.25
            };
            let fleeing_away = escape_dir.length_squared() > 0.001
                && vel.normalize_or_zero().dot(escape_dir.normalize()) > 0.1;
            let spd_floor = if panic > 0.0 && fleeing_away {
                cruise_spd * 1.5
            } else if hover_timer > 0.0 {
                1.5
            } else {
                cruise_spd * 0.55
            };

            let raw_len = vel.length();
            if raw_len > spd_cap {
                vel = vel * (spd_cap / raw_len);
            } else if raw_len < spd_floor && raw_len > 0.001 {
                vel = vel * (spd_floor / raw_len);
            } else if raw_len <= 0.001 {
                vel = heading * spd_floor;
            }

            let candidate = me.pos + vel * dt;
            let c_ix = candidate.x.round() as i32;
            let c_iy = candidate.y.round() as i32;
            let valid_cell = |x: i32, y: i32| -> bool {
                sim.in_view_bounds(x, y) && {
                    let idx = sim.vidx(x as usize, y as usize);
                    !sim.view_solid[idx] && sim.view_depth[idx] >= 0.06
                }
            };

            let mut final_pos = me.pos;
            if valid_cell(c_ix, c_iy) {
                final_pos = candidate;
            } else {
                let to_home = (me.home - me.pos).normalize_or(-heading);
                vel = to_home * spd_floor.max(8.0);
                let slide = me.pos + vel * dt;
                if valid_cell(slide.x.round() as i32, slide.y.round() as i32) {
                    final_pos = slide;
                }
            }

            // Subtle live surface ripples when darting/fleeing or gently flicking tail in shallows
            let mut rc = (me.ripple_cooldown - dt).max(0.0);
            if rc <= 0.0 && me.species != FishSpecies::DeepKoi {
                let d_here = sim.wading_depth(final_pos.x, final_pos.y);
                let speed_now = vel.length();
                if d_here > 0.08 && d_here < 0.50 {
                    if panic > 0.15 && speed_now > cruise_spd * 1.4 {
                        sim.inject_disturbance_view(final_pos.x, final_pos.y, 1.8, -0.32);
                        rc = 0.28 + next_rand(&mut self.rng_state) * 0.20;
                    } else if hover_timer <= 0.0 && next_rand(&mut self.rng_state) < 0.06 {
                        sim.inject_disturbance_view(final_pos.x, final_pos.y, 1.4, -0.16);
                        rc = 2.0 + next_rand(&mut self.rng_state) * 2.2;
                    }
                }
            }

            let target = &mut self.fish[i];
            target.pos = final_pos;
            target.vel = vel;
            target.turn_timer = turn_timer;
            target.hover_timer = hover_timer;
            target.target_dir = target_dir;
            target.panic_timer = panic;
            target.ripple_cooldown = rc;
        }
    }
}

fn setup_fish_school(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    sim: Res<WaterSim>,
    canvas_q: Query<Entity, With<WaterCanvasSprite>>,
) {
    let image_handle = images.add(make_fish_image());
    let school = FishSchool::spawn_default(&sim, image_handle.clone());

    if let Ok(canvas) = canvas_q.single() {
        commands.entity(canvas).with_children(|parent| {
            parent.spawn((
                FishCanvasSprite,
                Sprite::from_image(image_handle),
                Transform::from_xyz(0.0, 0.0, FISH_CANVAS_Z),
            ));
        });
    }
    commands.insert_resource(school);
}

fn step_fish_simulation(
    time: Res<Time<Fixed>>,
    mut sim: ResMut<WaterSim>,
    char_refl: Res<CharReflectionUniform>,
    mut startle_q: ResMut<FishStartleQueue>,
    school: Option<ResMut<FishSchool>>,
) {
    let Some(mut school) = school else {
        startle_q.events.clear();
        return;
    };
    if school.scene_revision != sim.scene_revision {
        let img = school.image_handle.clone();
        *school = FishSchool::spawn_default(&sim, img);
        startle_q.events.clear();
        return;
    }
    let dt = time.delta_secs().min(1.0 / SIM_FIXED_HZ as f32 * 2.0);
    let startles: Vec<_> = startle_q.events.drain(..).collect();
    school.step_boids(
        dt,
        &mut sim,
        Vec2::new(char_refl.view_x, char_refl.view_y),
        char_refl.wading,
        &startles,
    );
}

/// Strictly pixel-locked integer rasterizer for every fish + offset seabed drop shadow!
fn render_fish_pixel_layer(school: Option<Res<FishSchool>>, mut images: ResMut<Assets<Image>>) {
    let Some(school) = school else { return };
    let Some(mut img) = images.get_mut(&school.image_handle) else { return };
    let Some(rgba) = img.data.as_mut() else { return };

    rgba.fill(0);

    let set_px = |buf: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
        if x >= 0 && y >= 0 && (x as usize) < VIEW_WIDTH && (y as usize) < VIEW_HEIGHT {
            let idx = (y as usize * VIEW_WIDTH + x as usize) * 4;
            if c[3] == 255 || buf[idx + 3] == 0 {
                buf[idx..idx + 4].copy_from_slice(&c);
            } else {
                let a = c[3] as f32 / 255.0;
                buf[idx] = (buf[idx] as f32 * (1.0 - a) + c[0] as f32 * a).round() as u8;
                buf[idx + 1] = (buf[idx + 1] as f32 * (1.0 - a) + c[1] as f32 * a).round() as u8;
                buf[idx + 2] = (buf[idx + 2] as f32 * (1.0 - a) + c[2] as f32 * a).round() as u8;
                buf[idx + 3] = buf[idx + 3].max(c[3]);
            }
        }
    };

    let t = school.elapsed;

    // Pass 1: Offset seabed drop shadows
    for f in &school.fish {
        let dir = if f.vel.length_squared() > 0.01 {
            f.vel.normalize()
        } else {
            f.target_dir
        };
        let (sh_ox, sh_oy, sh_a) = match f.species {
            FishSpecies::DeepKoi => (5, 5, 65),
            FishSpecies::ShallowKoi => (4, 3, 95),
            FishSpecies::Minnow => (2, 2, 80),
        };
        let wag_spd = if f.panic_timer > 0.0 {
            18.0
        } else if f.hover_timer > 0.0 {
            4.5
        } else {
            7.5
        };
        let wag = (t * wag_spd + f.phase).sin();
        draw_pixel_fish(
            rgba,
            f.pos.x.round() as i32 + sh_ox,
            f.pos.y.round() as i32 + sh_oy,
            dir,
            f.length_px * 0.92,
            wag,
            [11, 36, 84, sh_a],
            [11, 36, 84, sh_a],
            [11, 36, 84, sh_a],
            &set_px,
        );
    }

    // Pass 2: Deep Koi -> Shallow Koi -> Minnows
    for target_species in [
        FishSpecies::DeepKoi,
        FishSpecies::ShallowKoi,
        FishSpecies::Minnow,
    ] {
        for f in &school.fish {
            if f.species != target_species {
                continue;
            }
            let dir = if f.vel.length_squared() > 0.01 {
                f.vel.normalize()
            } else {
                f.target_dir
            };
            let wag_spd = if f.panic_timer > 0.0 {
                19.0
            } else if f.hover_timer > 0.0 {
                4.5
            } else {
                8.0
            };
            let wag = (t * wag_spd + f.phase).sin();
            let (body_c, spot_c, fin_c) = match f.species {
                FishSpecies::DeepKoi => (
                    [44, 114, 164, 215],
                    [62, 146, 188, 215],
                    [28, 76, 128, 190],
                ),
                FishSpecies::ShallowKoi => match f.variant {
                    0 => ([244, 112, 54, 255], [252, 188, 78, 255], [252, 236, 198, 240]),
                    1 => ([248, 194, 68, 255], [255, 240, 172, 255], [252, 246, 224, 240]),
                    _ => ([252, 246, 232, 255], [238, 88, 48, 255], [235, 253, 251, 235]),
                },
                FishSpecies::Minnow => match f.variant {
                    0 => ([206, 244, 240, 245], [148, 240, 220, 245], [235, 253, 251, 210]),
                    _ => ([226, 234, 196, 245], [248, 198, 112, 245], [235, 253, 251, 210]),
                },
            };
            draw_pixel_fish(
                rgba,
                f.pos.x.round() as i32,
                f.pos.y.round() as i32,
                dir,
                f.length_px,
                wag,
                body_c,
                spot_c,
                fin_c,
                &set_px,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pixel_fish<F>(
    rgba: &mut [u8],
    cx: i32,
    cy: i32,
    dir: Vec2,
    len_px: f32,
    wag: f32,
    body_c: [u8; 4],
    spot_c: [u8; 4],
    fin_c: [u8; 4],
    set_px: &F,
) where
    F: Fn(&mut [u8], i32, i32, [u8; 4]),
{
    let fwd = dir.normalize_or(Vec2::X);
    let right = Vec2::new(-fwd.y, fwd.x);
    let half = (len_px * 0.5).ceil() as i32;
    let r_bound = half + 2;

    for dy in -r_bound..=r_bound {
        for dx in -r_bound..=r_bound {
            let along = dx as f32 * fwd.x + dy as f32 * fwd.y;
            let perp = dx as f32 * right.x + dy as f32 * right.y;
            let u = along / (len_px * 0.5);
            if u < -1.15 || u > 0.95 {
                continue;
            }
            let bend = if u < 0.0 { (-u).powf(1.5) } else { 0.0 };
            let wp = perp - wag * bend * (len_px * 0.16);

            let (half_w, is_fin) = if u > -0.45 {
                let ht = ((u + 0.45) / 1.4).clamp(0.0, 1.0);
                let bw = len_px * 0.24 * (ht.powf(0.65) * std::f32::consts::PI).sin();
                let pect = (u - 0.15).abs() < 0.22 && wp.abs() > bw && wp.abs() <= len_px * 0.36;
                (bw, pect)
            } else {
                let tt = ((-0.45 - u) / 0.7).clamp(0.0, 1.0);
                let bw = len_px * (0.05 + 0.15 * tt);
                let in_notch = u < -0.92 && wp.abs() < 0.75;
                (if in_notch { 0.0 } else { bw }, true)
            };

            if is_fin && wp.abs() <= len_px * 0.38 {
                set_px(rgba, cx + dx, cy + dy, fin_c);
            } else if wp.abs() <= half_w.max(0.55) {
                let col = if u > 0.05 && u < 0.55 && wp < 0.6 {
                    spot_c
                } else {
                    body_c
                };
                set_px(rgba, cx + dx, cy + dy, col);
            }
        }
    }
}

// ============================================================================
// HEADLESS POND FISH TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::water::{SIM_HEIGHT, SIM_WIDTH};

    fn test_water() -> WaterSim {
        WaterSim::new(
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

    #[test]
    fn koi_stay_spread_across_pond_territories() {
        let mut sim = test_water();
        let mut school = FishSchool::spawn_default(&sim, Handle::default());

        for _ in 0..480 {
            school.step_boids(1.0 / 60.0, &mut sim, Vec2::ZERO, false, &[]);
        }

        let koi: Vec<Vec2> = school
            .fish
            .iter()
            .filter(|f| f.species == FishSpecies::ShallowKoi)
            .map(|f| f.pos)
            .collect();
        let min_x = koi.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let max_x = koi.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
        let min_y = koi.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let max_y = koi.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);

        assert!(
            max_x - min_x > 90.0 && max_y - min_y > 60.0,
            "expected shallow koi to stay spread across the lagoon (x={min_x:.1}..{max_x:.1}, y={min_y:.1}..{max_y:.1})"
        );
    }

    #[test]
    fn fish_flees_wading_player() {
        let mut sim = test_water();
        let mut school = FishSchool {
            scene_revision: sim.scene_revision,
            fish: vec![FishBoid {
                pos: Vec2::new(210.0, 150.0),
                vel: Vec2::new(-14.0, 0.0),
                home: Vec2::new(210.0, 150.0),
                species: FishSpecies::ShallowKoi,
                variant: 0,
                phase: 0.0,
                turn_timer: 5.0,
                hover_timer: 0.0,
                target_dir: Vec2::NEG_X,
                panic_timer: 0.0,
                ripple_cooldown: 0.0,
                length_px: 10.0,
            }],
            elapsed: 0.0,
            rng_state: 7,
            image_handle: Handle::default(),
        };

        for _ in 0..12 {
            school.step_boids(1.0 / 60.0, &mut sim, Vec2::new(192.0, 150.0), true, &[]);
        }
        let f = &school.fish[0];
        assert!(
            f.vel.x > 0.0,
            "expected koi to reverse away from wading player (vel={:?})",
            f.vel
        );
        assert!(f.panic_timer > 0.0, "expected koi to enter panic flee state");
    }

    #[test]
    fn fish_stay_inside_water_bounds() {
        let mut sim = test_water();
        let mut school = FishSchool::spawn_default(&sim, Handle::default());

        for _ in 0..420 {
            school.step_boids(1.0 / 60.0, &mut sim, Vec2::new(132.0, 158.0), true, &[]);
        }

        for (i, f) in school.fish.iter().enumerate() {
            let ix = f.pos.x.round() as i32;
            let iy = f.pos.y.round() as i32;
            assert!(
                sim.in_view_bounds(ix, iy),
                "fish {i} left canvas at ({ix}, {iy})"
            );
            let idx = sim.vidx(ix as usize, iy as usize);
            assert!(
                !sim.view_solid[idx],
                "fish {i} beached on solid tile at ({ix}, {iy})"
            );
        }
    }

    #[test]
    fn river_spawns_no_fish() {
        let sim = WaterSim::new_with_scene(
            WaterSceneKind::River,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        );
        let school = FishSchool::spawn_default(&sim, Handle::default());
        assert!(school.fish.is_empty(), "expected no fish in River scene");
        assert_eq!(school.scene_revision, sim.scene_revision);
    }

    #[test]
    fn beach_spawns_no_fish() {
        let sim = WaterSim::new_with_scene(
            WaterSceneKind::Beach,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        );
        let school = FishSchool::spawn_default(&sim, Handle::default());
        assert!(school.fish.is_empty(), "expected no fish in Beach scene");
        assert_eq!(school.scene_revision, sim.scene_revision);
    }

    #[test]
    fn swamp_spawns_bog_fish_in_open_water() {
        let sim = WaterSim::new_with_scene(
            WaterSceneKind::Swamp,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        );
        let school = FishSchool::spawn_default(&sim, Handle::default());
        assert_eq!(school.fish.len(), 7, "expected 2 deep bog koi + 5 minnows");
        assert_eq!(school.scene_revision, sim.scene_revision);
        for (i, f) in school.fish.iter().enumerate() {
            let ix = f.pos.x.round() as i32;
            let iy = f.pos.y.round() as i32;
            assert!(
                sim.in_view_bounds(ix, iy) && !sim.view_solid[sim.vidx(ix as usize, iy as usize)],
                "swamp fish {i} spawned on solid tile at ({ix}, {iy})"
            );
        }
    }
}
