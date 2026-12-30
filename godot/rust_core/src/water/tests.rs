    use super::*;

    fn test_sim(w: usize, h: usize) -> WaterSim {
        WaterSim::new(
            w * 2,
            h * 2,
            w,
            h,
        )
    }

    #[test]
    fn disturbance_propagates_to_neighbors() {
        let mut sim = test_sim(64, 64);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        let cfg = WaterConfig::default();
        assert!(sim.inject_disturbance(32.0, 32.0, 2.5, -2.0));

        let ring_idx = sim.idx(37, 32);
        assert_eq!(sim.curr[ring_idx], 0.0);

        for _ in 0..16 {
            sim.step_physics_substep(&cfg);
        }

        assert!(
            sim.curr[ring_idx].abs() > 0.02,
            "expected wave to propagate to (37, 32), got {}",
            sim.curr[ring_idx]
        );
    }

    #[test]
    fn shoreline_reflects_wave_energy() {
        let mut sim = test_sim(48, 48);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        for y in 0..48 {
            for x in 28..48 {
                let idx = sim.idx(x, y);
                sim.solid[idx] = true;
            }
        }

        let cfg = WaterConfig {
            damping: 0.996,
            boundary_reflectivity: 1.0,
            ..Default::default()
        };

        sim.inject_disturbance(23.0, 24.0, 2.2, -3.0);

        let wall_adj = sim.idx(27, 24);
        let mut max_at_wall = 0.0_f32;
        for _ in 0..30 {
            sim.step_physics_substep(&cfg);
            max_at_wall = max_at_wall.max(sim.curr[wall_adj].abs());
        }

        assert!(
            max_at_wall > 0.12,
            "expected wave to reach & reflect at solid shoreline (max_at_wall = {max_at_wall})"
        );
        assert_eq!(sim.curr[sim.idx(28, 24)], 0.0);
    }

    #[test]
    fn damping_decays_wave_energy_over_time() {
        let mut sim = test_sim(48, 48);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        let cfg = WaterConfig {
            damping: 0.97,
            ..Default::default()
        };
        sim.inject_disturbance(24.0, 24.0, 3.0, -3.0);
        let initial_energy = sim.total_wave_energy();

        for _ in 0..160 {
            sim.step_physics_substep(&cfg);
        }

        let final_energy = sim.total_wave_energy();
        assert!(
            final_energy < initial_energy * 0.25,
            "expected damping to decay energy: initial={initial_energy}, final={final_energy}"
        );
    }

    #[test]
    fn headless_fixed_update_steps_simulation() {
        // Port of the Bevy App-based test: instead of driving a Bevy `App` with a fixed
        // timestep, drive the lifted `tick` (emit + step, the FixedUpdate chain) directly.
        let mut sim = test_sim(64, 64);
        let cfg = WaterConfig::default();
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();
        sim.inject_disturbance(32.0, 44.0, 3.0, -2.5);

        for _ in 0..8 {
            sim.tick(1.0 / SIM_FIXED_HZ as f32, &cfg);
        }

        assert!(sim.elapsed > 0.10, "expected simulation time to advance, got {}", sim.elapsed);
        assert!(
            sim.curr[sim.idx(37, 44)].abs() > 0.005,
            "expected fixed tick to propagate disturbance, got {}",
            sim.curr[sim.idx(37, 44)]
        );
    }

    #[test]
    fn wake_segment_creates_continuous_disturbance() {
        let mut sim = test_sim(64, 64);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        sim.inject_wake_segment(12, 32, 40, 32, DRAG_WAKE_RADIUS, DRAG_WAKE_STRENGTH);
        for x in 12..=40 {
            let idx = sim.idx(x, 32);
            assert!(
                sim.curr[idx] < -0.05,
                "expected continuous wake at x={x}, got {}",
                sim.curr[idx]
            );
        }
    }

    #[test]
    fn elliptical_3_4_wave_propagation_foreshortens_y() {
        let mut sim = test_sim(64, 64);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        let cfg = WaterConfig::default();
        assert!(sim.inject_disturbance(32.0, 32.0, 2.5, -2.5));

        for _ in 0..14 {
            sim.step_physics_substep(&cfg);
        }

        let horiz = sim.curr[sim.idx(40, 32)].abs();
        let vert = sim.curr[sim.idx(32, 40)].abs();
        assert!(
            horiz > vert + 0.02,
            "expected 3/4 elliptical propagation (horiz={horiz}, vert={vert})"
        );
    }

    #[test]
    fn cenote_lagoon_walkability_and_depth_tiers() {
        let sim = WaterSim::new(
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
        );

        assert!(sim.can_player_stand(PLAYER_START_X, PLAYER_START_Y));
        assert_eq!(sim.wading_depth(PLAYER_START_X, PLAYER_START_Y), 0.0);

        let cenote_d = sim.wading_depth(CENOTE_CX, CENOTE_CY);
        assert!(
            cenote_d >= 0.72,
            "expected deep sapphire cenote heart >= 0.72, got {cenote_d}"
        );
        assert!(!sim.can_player_stand(CENOTE_CX, CENOTE_CY));

        let mut found_wadeable = false;
        for wx in 80..180 {
            let d = sim.wading_depth(wx as f32, 162.0);
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(wx as f32, 162.0) {
                found_wadeable = true;
                break;
            }
        }
        assert!(found_wadeable, "expected a walkable shallow sandy ramp into the lagoon");

        assert!(!sim.can_player_stand(WATERFALL_X, WATERFALL_BOT_Y - 10.0));
        assert!(sim.can_player_enter(CENOTE_CX, CENOTE_CY));
        assert!(!sim.can_player_enter(WATERFALL_X, WATERFALL_BOT_Y - 10.0));
    }

    #[test]
    fn cenote_waterfall_plunge_gully_and_live_foam() {
        let mut sim = WaterSim::new(
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
        );

        // The falls stay solid down the cliff face, while the pool now meets the foot
        // across the full cascade width (gully carved at rows 59-60).
        let x = WATERFALL_X as usize;
        assert!(sim.view_solid[52 * VIEW_WIDTH + x]);
        assert!(sim.view_solid[58 * VIEW_WIDTH + x]);
        for gx in (WATERFALL_X as usize - 15)..=(WATERFALL_X as usize + 14) {
            assert_eq!(
                sim.view_kinds[59 * VIEW_WIDTH + gx],
                TileKind::Water,
                "plunge gully closed at row 59, x={gx}"
            );
            assert_eq!(
                sim.view_kinds[60 * VIEW_WIDTH + gx],
                TileKind::Water,
                "plunge gully closed at row 60, x={gx}"
            );
        }

        // Seeding the plunge apron puts live foam at the foot and leaves the open pool calm.
        sim.seed_waterfall_foam();
        let (sx, sy) = sim.view_to_sim(WATERFALL_X, WATERFALL_BOT_Y + 3.5);
        let foot = sim.idx(sx.round() as usize, sy.round() as usize);
        assert!(
            sim.foam[foot] > 0.45,
            "expected churning foam at the foot, got {}",
            sim.foam[foot]
        );
        // The froth apron spreads across the full landing width and a few rows into the pool.
        for (vx, vy, what) in [
            (WATERFALL_X - 11.0, WATERFALL_BOT_Y + 5.5, "west froth apron"),
            (WATERFALL_X + 11.0, WATERFALL_BOT_Y + 5.5, "east froth apron"),
            (WATERFALL_X, WATERFALL_BOT_Y + 5.5, "centre froth apron"),
        ] {
            let (px, py) = sim.view_to_sim(vx, vy);
            let idx = sim.idx(px.floor() as usize, py.floor() as usize);
            assert!(!sim.solid[idx], "{what} probe should be open plunge water");
            assert!(
                sim.foam[idx] > 0.12,
                "{what} should hold churned foam, got {}",
                sim.foam[idx]
            );
        }
        let (fx, fy) = sim.view_to_sim(WATERFALL_X, WATERFALL_BOT_Y + 40.0);
        assert_eq!(sim.foam[sim.idx(fx.round() as usize, fy.round() as usize)], 0.0);
    }

    #[test]
    fn cenote_waterfall_flow_field_is_live_and_packed() {
        let mut sim = test_cenote_sim();
        let cx = WATERFALL_X as usize;
        let y0 = WATERFALL_TOP_Y as usize;
        let y1 = WATERFALL_BOT_Y as usize;

        // One second of fixed ticks fills the fall face with live, moving rivulets.
        let mut peak = 0.0_f32;
        for _ in 0..60 {
            sim.elapsed += 1.0 / 60.0;
            sim.advance_waterfall_flow(1.0 / 60.0);
            for y in y0..=y1 {
                for x in (cx - 14)..=(cx + 14) {
                    peak = peak.max(sim.wf_flow[y * VIEW_WIDTH + x]);
                }
            }
        }
        assert!(
            peak > 0.6,
            "expected live rivulets on the fall face, peak={peak}"
        );
        assert!(
            sim.wf_flow[(y0 + 15) * VIEW_WIDTH + cx] > 0.05,
            "expected water running down the centre column, got {}",
            sim.wf_flow[(y0 + 15) * VIEW_WIDTH + cx]
        );
        // The flow field stays inside the carved fall box.
        assert_eq!(sim.wf_flow[y0 * VIEW_WIDTH + 10], 0.0);
        assert_eq!(sim.wf_flow[(y1 - 3) * VIEW_WIDTH + cx + 40], 0.0);

        // Advection: an isolated pulse on the face moves one row down per fixed tick.
        sim.wf_flow.fill(0.0);
        let probe_y = y0 + 8;
        sim.wf_flow[probe_y * VIEW_WIDTH + cx] = 1.0;
        sim.advance_waterfall_flow(1.0 / 60.0);
        let row = (probe_y + 1) * VIEW_WIDTH;
        let passed = [row + cx - 1, row + cx, row + cx + 1]
            .iter()
            .map(|&i| sim.wf_flow[i])
            .fold(0.0_f32, f32::max);
        assert!(
            passed > 0.5,
            "expected the pulse to advect one row down, got {passed}"
        );
        assert!(
            sim.wf_flow[probe_y * VIEW_WIDTH + cx] < 0.25,
            "the advected row should clear behind the pulse, got {}",
            sim.wf_flow[probe_y * VIEW_WIDTH + cx]
        );

        // Packing: the flow lives in flow_tex R (alpha 255) across the waterfall box only.
        sim.wf_flow.fill(0.0);
        let fx = cx;
        let fy = y0 + 10;
        sim.wf_flow[fy * VIEW_WIDTH + fx] = 0.75;
        let mut packed = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_flow_rgba(&mut packed);
        let i = fy * VIEW_WIDTH + fx;
        assert_eq!(
            packed[i * 4 + 3],
            255,
            "waterfall flow cell should carry alpha 255"
        );
        assert!(
            (i32::from(packed[i * 4]) - 191).abs() <= 1,
            "expected 0.75 flow in R, got {}",
            packed[i * 4]
        );
        let far = fy * VIEW_WIDTH + 20;
        assert_eq!(
            &packed[far * 4..far * 4 + 4],
            &[0, 0, 0, 0],
            "flow_tex should stay clear away from the fall"
        );
        // The particle system reads the same live field through the view helper.
        assert!(
            (sim.waterfall_flow_view(fx as f32 + 0.5, fy as f32 + 0.5) - 0.75).abs() < 1e-6,
            "waterfall_flow_view should expose the live flow at the fall"
        );
        assert_eq!(sim.waterfall_flow_view(10.0, 10.0), 0.0);
    }

    fn test_river_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::River,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
        )
    }

    #[test]
    fn river_walkability_depth_and_venturi_speedup() {
        let sim = test_river_sim();

        // Player starts on the dry sandy south-west gravel bar
        assert!(sim.can_player_stand(RIVER_PLAYER_START_X, RIVER_PLAYER_START_Y));
        assert_eq!(
            sim.wading_depth(RIVER_PLAYER_START_X, RIVER_PLAYER_START_Y),
            0.0
        );

        // Shallow wadeable ramp exists walking north into the bend pool
        let mut found_wadeable = false;
        for wy in 150..220 {
            let d = sim.wading_depth(132.0, wy as f32);
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(132.0, wy as f32) {
                found_wadeable = true;
                break;
            }
        }
        assert!(found_wadeable, "expected walkable wading ramp into river bend");

        // Mid-stream hero boulder is solid and non-walkable / non-swimmable
        let (bx, by, _, _) = RIVER_STREAM_BOULDERS[3];
        assert!(!sim.can_player_stand(bx, by));
        assert!(!sim.can_player_enter(bx, by));
        // Deep river channel beside the hero boulder is swimmable
        let deep_y = river_center_y(300.0) - 20.0;
        assert!(sim.can_player_enter(300.0, deep_y));

        // Average channel speed in the tight rapids chute beats the wide calm pool
        let (_, _, pool_spd) = sim.sample_flow_view(132.0, river_center_y(132.0));
        let (_, _, chute_spd) = sim.sample_flow_view(300.0, river_center_y(300.0) - 20.0);
        assert!(
            chute_spd > pool_spd,
            "expected Venturi speedup in rapids chute (pool={pool_spd}, chute={chute_spd})"
        );
    }

    #[test]
    fn river_potential_flow_deflects_and_foams_around_hero_boulder() {
        let sim = test_river_sim();
        let (bx, by, brx, bry) = RIVER_STREAM_BOULDERS[3]; // hero boulder (302, 134)

        // Upstream stagnation nose carries strong directional foam cushion
        let up_x = (bx - brx - 2.0).round() as usize;
        let up_y = by.round() as usize;
        let up_idx = sim.vidx(up_x, up_y);
        assert!(
            sim.view_obstacle_foam[up_idx] > 0.30,
            "expected upstream boulder foam cushion > 0.30, got {}",
            sim.view_obstacle_foam[up_idx]
        );

        // Flow immediately northwest & southwest of the boulder nose deflects around it (opposite vy)
        let (_, vy_north, _) = sim.sample_flow_view(bx - brx * 1.15, by - bry * 0.75);
        let (_, vy_south, _) = sim.sample_flow_view(bx - brx * 1.15, by + bry * 0.75);
        assert!(
            vy_north < vy_south - 0.12,
            "expected flow to split north/south around hero boulder (vy_north={vy_north}, vy_south={vy_south})"
        );

        // Leeward shelter immediately downstream slows down compared to flanking rapids lane
        let (_, _, lee_spd) = sim.sample_flow_view(bx + brx + 8.0, by);
        let (_, _, flank_spd) = sim.sample_flow_view(bx, by - bry - 8.0);
        assert!(
            lee_spd < flank_spd,
            "expected calm eddy behind boulder (lee={lee_spd}, flank={flank_spd})"
        );
    }

    #[test]
    fn river_pde_advects_ripple_downstream() {
        let mut sim = test_river_sim();
        sim.solid.fill(false);
        sim.depth.fill(0.8);
        sim.flow_x.fill(0.85);
        sim.flow_y.fill(0.0);
        sim.flow_speed.fill(0.85);
        sim.reset_waves();

        let cfg = WaterConfig::default();
        sim.inject_disturbance(80.0, 67.0, 2.5, -2.5);
        for _ in 0..24 {
            sim.step_physics_substep(&cfg);
        }

        let up_energy: f32 = (60..76).map(|x| sim.curr[sim.idx(x, 67)].abs()).sum();
        let down_energy: f32 = (84..100).map(|x| sim.curr[sim.idx(x, 67)].abs()).sum();
        assert!(
            down_energy > up_energy * 1.15,
            "expected ripple energy to advect downstream (up={up_energy}, down={down_energy})"
        );
    }

    fn test_beach_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Beach,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
        )
    }

    #[test]
    fn beach_walkability_bathymetry_and_tide_pool() {
        let sim = test_beach_sim();

        // Scene cycling loops cleanly through all three scenes
        assert_eq!(WaterSceneKind::Cenote.toggled(), WaterSceneKind::River);
        assert_eq!(WaterSceneKind::River.toggled(), WaterSceneKind::Beach);
        assert_eq!(WaterSceneKind::Beach.toggled(), WaterSceneKind::Cenote);
        // The Pond and Swamp scenes stay out of the original Tab cycle and return to Cenote.
        assert_eq!(WaterSceneKind::Pond.toggled(), WaterSceneKind::Cenote);
        assert_eq!(WaterSceneKind::Swamp.toggled(), WaterSceneKind::Cenote);
        assert_eq!(WaterSceneKind::Ocean.toggled(), WaterSceneKind::Cenote);

        // Player starts on open dry golden sand
        assert!(sim.can_player_stand(BEACH_PLAYER_START_X, BEACH_PLAYER_START_Y));
        assert_eq!(
            sim.wading_depth(BEACH_PLAYER_START_X, BEACH_PLAYER_START_Y),
            0.0
        );

        // Walking south crosses a WetSand swash apron and enters a wadeable shallow ramp
        let mut found_wet = false;
        let mut found_wadeable = false;
        for wy in 84..160 {
            let idx = sim.vidx(216, wy);
            if sim.view_kinds[idx] == TileKind::WetSand {
                found_wet = true;
            }
            let d = sim.wading_depth(216.0, wy as f32);
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(216.0, wy as f32) {
                found_wadeable = true;
            }
        }
        assert!(found_wet, "expected glistening WetSand swash apron on beach");
        assert!(found_wadeable, "expected walkable wading ramp into beach surf");

        // Open deep ocean is deeper and freely swimmable
        let shallow_d = sim.wading_depth(216.0, beach_shore_y(216.0) + 12.0);
        let deep_d = sim.wading_depth(216.0, 240.0);
        assert!(deep_d > MAX_WADE_DEPTH && deep_d > shallow_d + 0.35);
        assert!(sim.can_player_enter(216.0, 240.0));

        // Exposed surf boulder is solid and has strong seaward splash whitewash
        let (bx, by, _, bry) = BEACH_SURF_BOULDERS[0];
        assert!(!sim.can_player_enter(bx, by));
        let sea_y = (by + bry + 2.0).round() as usize;
        let sea_idx = sim.vidx(bx.round() as usize, sea_y);
        assert!(
            sim.view_obstacle_foam[sea_idx] > 0.30,
            "expected seaward whitewash collar > 0.30, got {}",
            sim.view_obstacle_foam[sea_idx]
        );

        // East tide pool is shallow, calm, and sheltered relative to exposed surf
        let tp_d = sim.wading_depth(BEACH_TIDE_POOL_CX, BEACH_TIDE_POOL_CY);
        assert!(
            tp_d > 0.05 && tp_d <= MAX_WADE_DEPTH,
            "expected wadeable shallow tide pool depth, got {tp_d}"
        );
        let (_, _, tp_exp) = sim.sample_flow_view(BEACH_TIDE_POOL_CX, BEACH_TIDE_POOL_CY);
        let (_, open_vy, open_exp) = sim.sample_flow_view(216.0, 220.0);
        assert!(
            tp_exp < 0.30 && open_exp > 0.80,
            "expected sheltered tide pool vs exposed surf (tp={tp_exp}, open={open_exp})"
        );
        assert!(
            open_vy < -0.5,
            "expected shoreward surf vector pointing north (vy={open_vy})"
        );
    }

    fn test_pond_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Pond,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
        )
    }

    #[test]
    fn pond_scene_bathymetry_walkability_and_scene_mode() {
        let sim = test_pond_sim();

        // Pond is its own shader mode so existing scenes never enter the sky-reflection path.
        assert_eq!(WaterSceneKind::Pond.shader_mode(), 3.0);
        assert_eq!(WaterSceneKind::Pond.display_name(), "Stillwater Pond");
        assert_eq!(WaterSceneKind::default(), WaterSceneKind::Beach);
        assert_eq!(
            WaterSceneKind::Pond.player_start(),
            Vec2::new(POND_PLAYER_START_X, POND_PLAYER_START_Y)
        );

        // Player starts dry on the south meadow/beach apron and can walk to the water.
        assert!(
            sim.can_player_stand(POND_PLAYER_START_X, POND_PLAYER_START_Y),
            "expected dry, walkable pond player start"
        );
        assert_eq!(sim.wading_depth(POND_PLAYER_START_X, POND_PLAYER_START_Y), 0.0);

        // A wadeable shallow sandy ramp exists along the south bank below the start.
        let mut found_wadeable = false;
        for wy in 190..POND_PLAYER_START_Y as i32 {
            let d = sim.wading_depth(POND_CX, wy as f32);
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(POND_CX, wy as f32) {
                found_wadeable = true;
                break;
            }
        }
        assert!(found_wadeable, "expected a walkable shallow ramp into the pond");

        // Deep mirror heart is swimmable and deeper than the shallow shoreline shelf.
        let deep = sim.wading_depth(POND_CX, POND_CY);
        assert!(
            deep >= 0.70,
            "expected deep pond heart >= 0.70, got {deep}"
        );
        assert!(!sim.can_player_stand(POND_CX, POND_CY));
        assert!(sim.can_player_enter(POND_CX, POND_CY));
        let shallow = sim.wading_depth(180.0, POND_CY);
        assert!(
            deep > shallow + 0.3,
            "expected depth to drop from shelf to heart (shallow={shallow}, deep={deep})"
        );

        // The pond is enclosed: outer meadow is solid, and the bank right around it is not water.
        assert!(sim.view_solid[sim.vidx(10, 10)]);
        assert!(!sim.view_solid[sim.vidx(POND_CX as usize, (POND_CY - 40.0) as usize)]);
        assert!(sim.view_solid[sim.vidx(20, 120)]);
        // No flow field: still-water pond behaves like the Cenote (no river/beach advection).
        assert_eq!(sim.sample_flow_view(POND_CX, POND_CY), (0.0, 0.0, 0.0));
    }

    #[test]
    fn beach_wave_train_reaches_shore_and_breaks_on_rocks() {
        let mut sim = test_beach_sim();
        let cfg = WaterConfig::default();
        // Nine seconds of surf: wave-train sets keep arriving through the live PDE.
        let mut peak_shore = 0.0_f32;
        let probe_shore = {
            let vx = 230.0_f32;
            let (sx, sy) = sim.view_to_sim(vx, beach_shore_y(vx) + 4.0);
            sim.idx(sx.round() as usize, sy.round() as usize)
        };
        for _ in 0..(60 * 9) {
            sim.advance_beach_surf_clock(1.0 / 60.0);
            for _ in 0..SIM_SUBSTEPS {
                sim.step_physics_substep(&cfg);
            }
            peak_shore = peak_shore.max((sim.curr[probe_shore] / 2.0).abs());
        }
        assert!(
            peak_shore > 0.15,
            "expected live surf to reach the beach, peak phys_h={peak_shore}"
        );

        // A boulder smash disturbs the PDE next to the rock; the collision must foam.
        let (bx, by, _brx, bry) = BEACH_SURF_BOULDERS[0];
        sim.inject_disturbance_view(bx, by + bry + 1.5, 4.6, -2.0);
        let (sx, sy) = sim.view_to_sim(bx, by + bry + 3.0);
        let rock_probe = sim.idx(sx.round() as usize, sy.round() as usize);
        let mut peak_foam = 0.0_f32;
        for _ in 0..90 {
            sim.step_physics_substep(&cfg);
            peak_foam = peak_foam.max(sim.foam[rock_probe]);
        }
        assert!(
            peak_foam > 0.2,
            "expected rock collision whitewater, peak foam={peak_foam}"
        );
    }

    #[test]
    fn beach_swash_soaks_sand_and_keeps_it_wet_after_backwash() {
        let mut sim = test_beach_sim();
        let cfg = WaterConfig::default();
        let x = 230usize;
        let fx = x as f32 + 0.5;
        let shore_y = beach_shore_y(fx);
        let wy = (shore_y - 7.0).floor() as usize;
        let wet_idx = sim.vidx(x, wy);
        assert_eq!(sim.view_kinds[wet_idx], TileKind::WetSand);
        assert_eq!(sim.view_wetness[wet_idx], 0.0, "sand starts dry");

        // Run the real surf clock + PDE: waves wash up the apron and soak this row.
        let mut peak_reach = 0.0_f32;
        let mut peak_wet = 0.0_f32;
        for _ in 0..(60 * 15) {
            sim.advance_beach_surf_clock(1.0 / 60.0);
            for _ in 0..SIM_SUBSTEPS {
                sim.step_physics_substep(&cfg);
            }
            sim.advance_beach_wetness(1.0 / 60.0);
            peak_reach = peak_reach.max(sim.beach_swash_reach_at(fx));
            peak_wet = peak_wet.max(sim.view_wetness[wet_idx]);
        }
        assert!(peak_reach > 7.0, "expected surf run-up past 7px, got {peak_reach}");
        assert!(peak_wet > 0.99, "expected swash to soak the sand, got {peak_wet}");

        // Calm the sea: the instantaneous swash reach collapses back to the waterline, yet the
        // sand the wave covered must stay wet for a while (the old shader dried it immediately).
        sim.reset_waves();
        for _ in 0..4 {
            sim.step_physics_substep(&cfg);
            sim.advance_beach_wetness(1.0 / 60.0);
        }
        let quiet_reach = sim.beach_swash_reach_at(fx);
        assert!(
            quiet_reach < 5.0,
            "expected collapsed swash reach, got {quiet_reach}"
        );
        let held = sim.view_wetness[wet_idx];
        assert!(held > 0.9, "wet sand must persist after backwash, got {held}");

        // Keep ticking: it lingers for a couple of seconds, then dries out completely.
        let mut quiet = 0.0_f32;
        while sim.view_wetness[wet_idx] > 0.0 && quiet < 12.0 {
            sim.step_physics_substep(&cfg);
            sim.advance_beach_wetness(1.0 / 60.0);
            quiet += 1.0 / 60.0;
        }
        assert_eq!(sim.view_wetness[wet_idx], 0.0, "expected the sand to dry out");
        assert!(quiet > 2.0, "wet sand should linger before drying, dried in {quiet}s");

        // The shader reads wetness from flow_tex alpha on solid sand cells.
        sim.view_wetness[wet_idx] = 0.75;
        let mut packed = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_flow_rgba(&mut packed);
        assert_eq!(packed[wet_idx * 4 + 3], 191, "expected 0.75 wetness in flow alpha");
    }

    #[test]
    fn beach_sets_build_a_stronger_shore_break() {
        let mut sim = test_beach_sim();
        let cfg = WaterConfig::default();
        let x = 230usize;
        let fx = x as f32 + 0.5;
        let shore_y = beach_shore_y(fx);
        let probe_idx = {
            let sx = (fx * (SIM_WIDTH as f32 / VIEW_WIDTH as f32)).floor() as usize;
            let sy = ((shore_y + 3.0) * (SIM_HEIGHT as f32 / VIEW_HEIGHT as f32)).floor() as usize;
            sim.idx(sx.min(SIM_WIDTH - 1), sy.min(SIM_HEIGHT - 1))
        };

        let mut peak_reach = 0.0_f32;
        let mut peak_probe_foam = 0.0_f32;
        for _ in 0..(60 * 15) {
            sim.advance_beach_surf_clock(1.0 / 60.0);
            for _ in 0..SIM_SUBSTEPS {
                sim.step_physics_substep(&cfg);
            }
            sim.advance_beach_wetness(1.0 / 60.0);
            peak_reach = peak_reach.max(sim.beach_swash_reach_at(fx));
            peak_probe_foam = peak_probe_foam.max(sim.foam[probe_idx]);
        }
        assert!(
            peak_reach > BEACH_WET_MAX_REACH * 0.65,
            "expected set waves to run well up the apron, peak reach={peak_reach}"
        );
        assert!(
            peak_probe_foam > 0.30,
            "expected breaking crests to churn foam at the waterline, peak={peak_probe_foam}"
        );
        assert!(
            sim.depth[probe_idx] < 0.30,
            "waterline probe should sit on the shallow shelf, depth={}",
            sim.depth[probe_idx]
        );
    }

    #[test]
    fn pond_world_fx_inputs_cover_heights_gloss_kinds_and_puddles() {
        let sim = test_pond_sim();

        // Tall canopy + boulder heights exist (sun-shadow occluders).
        let max_height = sim.world_rgba.iter().map(|p| p[0]).max().unwrap_or(0);
        assert!(
            max_height >= 14,
            "expected tree canopy heights >= 14px for the shadow march, got {max_height}"
        );
        let canopy_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_CANOPY).count();
        let rock_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_ROCK).count();
        let puddle_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_PUDDLE).count();
        let lily_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_LILY).count();
        assert!(canopy_px > 500, "expected tree canopy pixels, got {canopy_px}");
        assert!(rock_px > 200, "expected rock/stone pixels, got {rock_px}");
        assert!(puddle_px > 150, "expected puddle pixels, got {puddle_px}");
        assert!(lily_px > 50, "expected lily pad pixels, got {lily_px}");

        // Wet-sand apron is fully glossy; the pond's deep heart itself is flat water (no height/gloss).
        let mut wet_gloss_px = 0;
        for y in 0..sim.view_h {
            for x in 0..sim.view_w {
                let idx = sim.vidx(x, y);
                if sim.view_kinds[idx] == TileKind::WetSand
                    && sim.world_rgba[idx][1] >= 250
                {
                    wet_gloss_px += 1;
                }
            }
        }
        assert!(wet_gloss_px > 200, "expected glossy WetSand apron, got {wet_gloss_px}");

        let heart = sim.vidx(POND_CX as usize, POND_CY as usize);
        assert_eq!(sim.world_rgba[heart], [0, 0, WORLD_KIND_GROUND, 0]);

        // Puddles sit on dry land and carry full gloss + no height.
        for y in 0..sim.view_h {
            for x in 0..sim.view_w {
                let idx = sim.vidx(x, y);
                let p = sim.world_rgba[idx];
                if p[2] == WORLD_KIND_PUDDLE {
                    assert_eq!(p[0], 0, "puddles must be flat (no shadow height)");
                    assert_eq!(p[1], 255, "puddles must carry full gloss");
                    assert!(matches!(sim.view_kinds[idx], TileKind::Grass | TileKind::DrySand | TileKind::WetSand));
                }
            }
        }

        // Tree canopies carry positive density for leaf gaps; heights line up with the pixels.
        let mut canopy_density_ok = 0;
        let mut canopy_with_height = 0;
        for (idx, p) in sim.world_rgba.iter().enumerate() {
            if p[2] == WORLD_KIND_CANOPY {
                assert_eq!(sim.view_kinds[idx], TileKind::Tree);
                if p[0] > 0 {
                    canopy_with_height += 1;
                }
                if p[3] > 0 {
                    canopy_density_ok += 1;
                }
            }
        }
        assert!(
            canopy_with_height > 300,
            "expected canopy pixels with height, got {canopy_with_height}"
        );
        assert!(canopy_density_ok > 300);

        // Pack helper mirrors world_rgba byte-for-byte.
        let mut out = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_world_rgba(&mut out);
        for (i, p) in sim.world_rgba.iter().enumerate().take(513) {
            assert_eq!(&out[i * 4..i * 4 + 4], p);
        }
    }

    fn test_cenote_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Cenote,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
        )
    }

    #[test]
    fn original_scenes_bake_world_fx_inputs() {
        for (name, sim) in [
            ("cenote", test_cenote_sim()),
            ("river", test_river_sim()),
            ("beach", test_beach_sim()),
        ] {
            let max_height = sim.world_rgba.iter().map(|p| p[0]).max().unwrap_or(0);
            assert!(max_height >= 12, "{name}: expected tall casters, got {max_height}");
            let canopy_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_CANOPY).count();
            let rock_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_ROCK).count();
            let lily_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_LILY).count();
            assert!(canopy_px > 100, "{name}: expected tree/palm canopy pixels, got {canopy_px}");
            assert!(rock_px > 200, "{name}: expected rock/cliff pixels, got {rock_px}");
            let mut wet_gloss_px = 0;
            for idx in 0..sim.world_rgba.len() {
                // Gentle wet-sand sheen (baked well below the Pond's mirror gloss so the
                // tuned scene palettes keep their contrast).
                if sim.view_kinds[idx] == TileKind::WetSand && sim.world_rgba[idx][1] >= 24 {
                    wet_gloss_px += 1;
                }
            }
            assert!(wet_gloss_px > 100, "{name}: expected damp WetSand sheen, got {wet_gloss_px}");
            // Water cells stay flat ground (the water shader draws the surface itself).
            let mut water_bad = 0;
            for idx in 0..sim.world_rgba.len() {
                if sim.view_kinds[idx] == TileKind::Water {
                    let p = sim.world_rgba[idx];
                    if p[0] != 0 || p[1] != 0 || p[2] != WORLD_KIND_GROUND || p[3] != 0 {
                        water_bad += 1;
                    }
                }
            }
            assert_eq!(water_bad, 0, "{name}: water cells must stay flat");
            if name == "cenote" || name == "river" {
                assert!(lily_px > 20, "{name}: expected lily pad pixels, got {lily_px}");
            }
        }
    }

    fn test_ocean_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Ocean,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
        )
    }

    #[test]
    fn ocean_scene_is_water_only_and_has_depth_gradient() {
        let sim = test_ocean_sim();
        assert_eq!(WaterSceneKind::Ocean.shader_mode(), 5.0);
        assert_eq!(WaterSceneKind::Ocean.display_name(), "Open Ocean");
        assert_eq!(WaterSceneKind::Ocean.toggled(), WaterSceneKind::Cenote);
        assert_eq!(
            WaterSceneKind::Ocean.player_start(),
            Vec2::new(OCEAN_PLAYER_START_X, OCEAN_PLAYER_START_Y)
        );

        // Whole frame is open water: no land, rocks, props or solid cells anywhere.
        assert!(sim.view_kinds.iter().all(|&k| k == TileKind::Water));
        assert!(sim.view_solid.iter().all(|&s| !s));
        assert!(sim.solid.iter().all(|&s| !s));
        assert!(sim.view_refl_dist.iter().all(|&d| d == 0));

        // Depth field spans mid-ocean blue down to the abyss across the frame.
        let top = sim.view_depth[sim.vidx(240, 6)];
        let bottom = sim.view_depth[sim.vidx(240, 264)];
        let (mut lo, mut hi) = (1.0_f32, 0.0_f32);
        for &d in &sim.view_depth {
            lo = lo.min(d);
            hi = hi.max(d);
        }
        assert!(lo >= 0.37, "ocean depth should stay in deep water, min={lo}");
        assert!(hi <= 0.98, "ocean depth should stay below the clamp cap, max={hi}");
        assert!(
            bottom > top + 0.25,
            "expected top-to-bottom deepening ({top} -> {bottom})"
        );
        assert!(
            lo < 0.56 && hi > 0.77,
            "expected mid, deep and abyss bands (lo={lo}, hi={hi})"
        );

        // The swimmer starts in deep water and can move freely across the view.
        assert!(sim.wading_depth(OCEAN_PLAYER_START_X, OCEAN_PLAYER_START_Y) > MAX_WADE_DEPTH);
        assert!(sim.can_player_enter(OCEAN_PLAYER_START_X, OCEAN_PLAYER_START_Y));
        assert!(!sim.can_player_stand(OCEAN_PLAYER_START_X, OCEAN_PLAYER_START_Y));
        // No currents/exposure: the open ocean is not a flow scene.
        assert_eq!(sim.sample_flow_view(240.0, 140.0), (0.0, 0.0, 0.0));
        // No world-FX props baked (flat water only).
        assert!(sim.world_rgba.iter().all(|p| p == &[0, 0, 0, 0]));
    }

    #[test]
    fn ocean_swell_rolls_upward_across_the_frame() {
        let mut sim = test_ocean_sim();
        let cfg = WaterConfig::default();
        sim.reset_waves();
        sim.inject_ocean_swell(40.0, 40.0, OCEAN_SWELL_AMPLITUDE, 1);
        let peak_row = |sim: &WaterSim, col: usize| -> usize {
            (0..sim.height)
                .max_by(|&a, &b| {
                    sim.curr[sim.idx(col, a)]
                        .abs()
                        .partial_cmp(&sim.curr[sim.idx(col, b)].abs())
                        .unwrap()
                })
                .unwrap()
        };
        let row0 = peak_row(&sim, 60);
        assert!(
            row0 > 100,
            "expected the injected crest near the bottom, got row {row0}"
        );
        for _ in 0..120 {
            sim.step_physics_substep(&cfg);
        }
        let row1 = peak_row(&sim, 60);
        assert!(
            row1 + 12 < row0,
            "expected the open-ocean swell to roll upward (start row {row0}, now {row1})"
        );
    }

    fn test_swamp_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Swamp,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
        )
    }

    #[test]
    fn swamp_scene_bathymetry_walkability_and_scene_mode() {
        let sim = test_swamp_sim();

        // The swamp has its own shader mode so the original scenes never enter its water path.
        assert_eq!(WaterSceneKind::Swamp.shader_mode(), 4.0);
        assert_eq!(WaterSceneKind::Swamp.display_name(), "Gloamfen Swamp");
        assert_eq!(WaterSceneKind::Swamp.toggled(), WaterSceneKind::Cenote);
        assert_eq!(WaterSceneKind::default(), WaterSceneKind::Beach);
        assert_eq!(
            WaterSceneKind::Swamp.player_start(),
            Vec2::new(SWAMP_PLAYER_START_X, SWAMP_PLAYER_START_Y)
        );

        // Player starts dry on the south mud bank and can walk straight into the mire.
        assert!(
            sim.can_player_stand(SWAMP_PLAYER_START_X, SWAMP_PLAYER_START_Y),
            "expected dry, walkable swamp player start"
        );
        assert_eq!(
            sim.wading_depth(SWAMP_PLAYER_START_X, SWAMP_PLAYER_START_Y),
            0.0
        );

        // A wadeable shallow shelf exists along the south approach.
        let mut found_wadeable = false;
        let mut min_water_depth = f32::MAX;
        for wy in 150..SWAMP_PLAYER_START_Y as i32 {
            let d = sim.wading_depth(SWAMP_CX, wy as f32);
            if d > 0.03 {
                min_water_depth = min_water_depth.min(d);
            }
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(SWAMP_CX, wy as f32) {
                found_wadeable = true;
            }
        }
        assert!(
            found_wadeable,
            "expected a walkable shallow wading shelf into the swamp"
        );

        // Deep blackwater hollow at the heart is swimmable and deeper than the shelf.
        let deep_x = SWAMP_CX + 10.0;
        let deep_y = SWAMP_CY + 4.0;
        let deep = sim.wading_depth(deep_x, deep_y);
        assert!(
            deep >= 0.65,
            "expected deep blackwater hollow >= 0.65, got {deep}"
        );
        assert!(!sim.can_player_stand(deep_x, deep_y));
        assert!(sim.can_player_enter(deep_x, deep_y));
        assert!(
            deep > min_water_depth + 0.30,
            "expected depth to drop from shelf to hollow (shelf={min_water_depth}, deep={deep})"
        );

        // The mire is enclosed by solid banks; hummock islets break up the surface.
        assert!(sim.view_solid[sim.vidx(10, 10)]);
        assert!(sim.view_solid[sim.vidx(20, 120)]);
        assert!(!sim.view_solid[sim.vidx(deep_x as usize, deep_y as usize)]);
        assert!(sim.view_solid[sim.vidx(168, 142)]);

        // No flow field: stagnant swamp behaves like the Pond (no river/beach advection).
        assert_eq!(sim.sample_flow_view(deep_x, deep_y), (0.0, 0.0, 0.0));
    }

    #[test]
    fn swamp_world_fx_inputs_cover_heights_gloss_kinds_and_puddles() {
        let sim = test_swamp_sim();

        let max_height = sim.world_rgba.iter().map(|p| p[0]).max().unwrap_or(0);
        assert!(
            max_height >= 14,
            "expected tree canopy heights >= 14px for the shadow march, got {max_height}"
        );
        let canopy_px = sim
            .world_rgba
            .iter()
            .filter(|p| p[2] == WORLD_KIND_CANOPY)
            .count();
        let rock_px = sim
            .world_rgba
            .iter()
            .filter(|p| p[2] == WORLD_KIND_ROCK)
            .count();
        let puddle_px = sim
            .world_rgba
            .iter()
            .filter(|p| p[2] == WORLD_KIND_PUDDLE)
            .count();
        let lily_px = sim
            .world_rgba
            .iter()
            .filter(|p| p[2] == WORLD_KIND_LILY)
            .count();
        assert!(canopy_px > 500, "expected swamp canopy pixels, got {canopy_px}");
        assert!(rock_px > 200, "expected swamp rock pixels, got {rock_px}");
        assert!(puddle_px > 150, "expected bog puddle pixels, got {puddle_px}");
        assert!(lily_px > 50, "expected lily pad pixels, got {lily_px}");

        // The deep blackwater hollow itself is flat water (no height/gloss).
        let heart = sim.vidx((SWAMP_CX + 10.0) as usize, (SWAMP_CY + 4.0) as usize);
        assert_eq!(sim.world_rgba[heart], [0, 0, WORLD_KIND_GROUND, 0]);

        // Puddles sit on bank tiles and carry full gloss + no height.
        let mut puddle_on_bank = 0;
        for y in 0..sim.view_h {
            for x in 0..sim.view_w {
                let idx = sim.vidx(x, y);
                let p = sim.world_rgba[idx];
                if p[2] == WORLD_KIND_PUDDLE {
                    puddle_on_bank += 1;
                    assert_eq!(p[0], 0, "puddles must be flat (no shadow height)");
                    assert_eq!(p[1], 255, "puddles must carry full gloss");
                    assert!(matches!(
                        sim.view_kinds[idx],
                        TileKind::Grass | TileKind::DrySand | TileKind::WetSand
                    ));
                }
            }
        }
        assert!(puddle_on_bank > 100, "expected bank puddle pixels, got {puddle_on_bank}");

        // Tree canopies carry positive density for leaf gaps; heights line up with the pixels.
        let mut canopy_with_height = 0;
        let mut canopy_density_ok = 0;
        for (idx, p) in sim.world_rgba.iter().enumerate() {
            if p[2] == WORLD_KIND_CANOPY {
                assert_eq!(sim.view_kinds[idx], TileKind::Tree);
                if p[0] > 0 {
                    canopy_with_height += 1;
                }
                if p[3] > 0 {
                    canopy_density_ok += 1;
                }
            }
        }
        assert!(
            canopy_with_height > 300,
            "expected swamp canopy pixels with height, got {canopy_with_height}"
        );
        assert!(canopy_density_ok > 300);

        // Pack helper mirrors world_rgba byte-for-byte.
        let mut out = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_world_rgba(&mut out);
        for (i, p) in sim.world_rgba.iter().enumerate().take(513) {
            assert_eq!(&out[i * 4..i * 4 + 4], p);
        }
    }
    #[test]
    fn swamp_surface_art_and_duckweed_map() {
        let sim = test_swamp_sim();

        // The plank boardwalk is walkable from the mud bank out over the mire.
        assert_eq!(sim.view_kinds[sim.vidx(240, 230)], TileKind::FlatShoreStone);
        assert_eq!(sim.view_kinds[sim.vidx(240, 194)], TileKind::FlatShoreStone);
        assert!(sim.can_player_stand(240.0, 230.0));
        assert!(sim.can_player_stand(240.0, 194.0));

        // Painted surface vegetation (lily pads, lotus, reeds/cattails, hanging moss strands)
        // rides the raw pixel path above water while staying passable.
        let lily_px = sim
            .view_kinds
            .iter()
            .filter(|k| **k == TileKind::LilyPad)
            .count();
        assert!(
            lily_px > 250,
            "expected painted lily/reeds/moss pixels, got {lily_px}"
        );

        // Deep blackwater hollow stays clear of duckweed so it mirrors the sky.
        let center = sim.vidx((SWAMP_CX + 10.0) as usize, (SWAMP_CY + 4.0) as usize);
        assert_eq!(sim.view_swamp_veg[center], [0, 0, 0, 0]);

        // Duckweed/algae map is baked into `flow_tex` for the swamp shader.
        let water_px = sim
            .view_kinds
            .iter()
            .filter(|k| **k == TileKind::Water)
            .count();
        let covered = sim
            .view_kinds
            .iter()
            .enumerate()
            .filter(|(i, k)| **k == TileKind::Water && sim.view_swamp_veg[*i][0] > 76)
            .count();
        let frac = covered as f32 / water_px.max(1) as f32;
        assert!(
            (0.12..=0.40).contains(&frac),
            "duckweed coverage should stay restrained (0.12..=0.40), got {frac:.3}"
        );
        let mut packed = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_flow_rgba(&mut packed);
        for (i, p) in sim.view_swamp_veg.iter().enumerate().take(1024) {
            assert_eq!(&packed[i * 4..i * 4 + 4], p);
        }
    }

    #[test]
    fn procedural_flora_varies_by_seed_and_respects_habitat() {
        for (scene, min_lily_px) in [
            (WaterSceneKind::River, 100usize),
            (WaterSceneKind::Pond, 120usize),
            (WaterSceneKind::Cenote, 120usize),
        ] {
            let mut sim = WaterSim::new_with_scene(
                scene,
                VIEW_WIDTH,
                VIEW_HEIGHT,
                SIM_WIDTH,
                SIM_HEIGHT,
            );
            sim.rebuild_with_flora_seed(111);
            let kinds_a = sim.view_kinds.clone();
            let lily_a = kinds_a.iter().filter(|k| **k == TileKind::LilyPad).count();
            assert!(
                lily_a >= min_lily_px,
                "{scene:?}: expected >= {min_lily_px} procedural flora pixels, got {lily_a}"
            );
            // Same seed must be strictly deterministic.
            sim.rebuild_with_flora_seed(111);
            assert_eq!(sim.view_kinds, kinds_a, "{scene:?}: same seed should be deterministic");

            // Different seed produces a genuinely different layout.
            sim.rebuild_with_flora_seed(999);
            assert_ne!(sim.view_kinds, kinds_a, "{scene:?}: different seeds should shift flora");

            // Player start stays walkable after procedural generation.
            let start = scene.player_start();
            assert!(sim.can_player_stand(start.x, start.y), "{scene:?}: player start blocked");
        }

        // Beach procedural sea-oats & tide-pool flora must vary by seed too.
        let mut beach = test_beach_sim();
        beach.rebuild_with_flora_seed(101);
        let rgba_a = beach.terrain_rgba.clone();
        beach.rebuild_with_flora_seed(202);
        assert_ne!(beach.terrain_rgba, rgba_a, "Beach procedural flora should vary by seed");
    }

    #[test]
    fn pond_reflection_map_mirrors_first_land_row_including_deep_water() {
        let sim = test_pond_sim();
        let heart = sim.vidx(POND_CX as usize, POND_CY as usize);
        let d = sim.view_refl_dist[heart];
        assert!(
            d > 28,
            "deep pond heart should mirror the far bank, not stop at the old 28px limit (got {d})"
        );
        assert!(
            (d as usize) <= REFL_DIST_MAX,
            "reflection distance {d} must fit the 96px packing range"
        );

        // Packed meta byte round-trips through the shader's decode to the same distance.
        let mut meta = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_meta_rgba(&mut meta);
        let code = meta[heart * 4 + 2];
        assert!(code > 0, "water reflection code must be non-zero");
        let decoded = ((code as f32 / 255.0) * (255.0 / REFL_DIST_PACK) * REFL_DIST_MAX as f32)
            .round() as usize;
        assert_eq!(decoded, d as usize, "meta.b must decode back to the baked distance");

        // Mirroring across the north shoreline lands on solid bank art (trees/grass), so the
        // shader's reflected source is a real land pixel rather than water.
        let src_y = POND_CY as isize - 2 * d as isize;
        assert!(src_y >= 0, "mirror source above the map: {src_y}");
        let src = sim.vidx(POND_CX as usize, src_y as usize);
        assert!(
            sim.view_solid[src],
            "mirrored bank pixel should be solid land art at y={src_y}"
        );
        assert_ne!(sim.view_kinds[src], TileKind::Water);

        // Every water pixel in the pond has a first-land row north of it (reflection code > 0).
        let mut water_px = 0usize;
        let mut with_refl = 0usize;
        for y in 0..VIEW_HEIGHT {
            for x in 0..VIEW_WIDTH {
                let idx = sim.vidx(x, y);
                if sim.view_kinds[idx] == TileKind::Water {
                    water_px += 1;
                    if sim.view_refl_dist[idx] > 0 {
                        with_refl += 1;
                    }
                }
            }
        }
        assert!(water_px > 1000, "expected a substantial pond, got {water_px}px");
        assert_eq!(
            with_refl, water_px,
            "every pond water pixel should find a shoreline/land row to mirror"
        );
    }

    #[test]
    fn pixel_crawler_rock_library_covers_variety_and_preserves_gully() {
        let mut seen_kinds = std::collections::HashSet::new();
        let mut seen_shapes = std::collections::HashSet::new();
        let all_scenes = [
            WaterSceneKind::Cenote,
            WaterSceneKind::Pond,
            WaterSceneKind::River,
            WaterSceneKind::Beach,
            WaterSceneKind::Swamp,
        ];
        for scene in all_scenes {
            for seed in 0..200 {
                let k = pick_water_rock_kind(scene, seed);
                seen_kinds.insert(format!("{k:?}"));
                for rx in [8.0_f32, 14.0, 22.0] {
                    let s = pick_water_rock_shape(k, rx, seed);
                    seen_shapes.insert(format!("{s:?}"));
                }
            }
        }
        assert_eq!(seen_kinds.len(), 14, "expected all 14 Pixel Crawler rock archetypes reachable");
        assert_eq!(seen_shapes.len(), 7, "expected all 7 Pixel Crawler rock shapes reachable");

        let mut seen_shore = std::collections::HashSet::new();
        for scene in all_scenes {
            for seed in 0..100 {
                seen_shore.insert(format!("{:?}", pick_shore_stone_kind(scene, seed)));
            }
        }
        assert_eq!(seen_shore.len(), 6, "expected all 6 Pixel Crawler shore stone kinds reachable");

        // Ensure painting rocks never alters the open Cenote waterfall plunge gully.
        let sim = WaterSim::new_with_scene(
            WaterSceneKind::Cenote,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
        );
        for gx in (WATERFALL_X as usize - 15)..=(WATERFALL_X as usize + 14) {
            assert_eq!(sim.view_kinds[59 * VIEW_WIDTH + gx], TileKind::Water);
            assert_eq!(sim.view_kinds[60 * VIEW_WIDTH + gx], TileKind::Water);
        }
    }

// ----------------------------------------------------------------------------
// Golden parity against the unmodified Bevy reference dump (godot/tests/golden,
// produced by godot/tools/ref_dump from the original `pixel_water_sim` crate).
// The test degrades to internal invariants when the golden directory is absent,
// so `cargo test` works stand-alone.
// ----------------------------------------------------------------------------

fn golden_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/golden")
}

fn assert_matches_golden(path: &std::path::Path, got: &[u8], what: &str) {
    let want = std::fs::read(path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    if want != got {
        let n = want.len().min(got.len());
        let first = (0..n).find(|&i| want[i] != got[i]);
        let mut count = want.len().abs_diff(got.len());
        for i in 0..n {
            if want[i] != got[i] {
                count += 1;
            }
        }
        panic!(
            "{what}: differs from {} (first diff at byte {:?}, {count} bytes differ, got {} bytes / want {} bytes)",
            path.display(),
            first,
            got.len(),
            want.len()
        );
    }
}

fn pack_scene(sim: &WaterSim) -> Vec<u8> {
    let mut out = Vec::with_capacity(sim.terrain_rgba.len() * 4);
    for px in &sim.terrain_rgba {
        out.extend_from_slice(px);
    }
    out
}

fn pack_meta(sim: &WaterSim) -> Vec<u8> {
    let mut out = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
    sim.pack_meta_rgba(&mut out);
    out
}

fn pack_flow(sim: &WaterSim) -> Vec<u8> {
    let mut out = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
    sim.pack_flow_rgba(&mut out);
    out
}

fn pack_world(sim: &WaterSim) -> Vec<u8> {
    let mut out = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
    sim.pack_world_rgba(&mut out);
    out
}

fn pack_sim(sim: &WaterSim) -> Vec<u8> {
    let mut out = vec![0u8; SIM_WIDTH * SIM_HEIGHT * 4];
    sim.pack_sim_rgba(&mut out);
    out
}

#[test]
fn beach_startup_pack_sizes_and_determinism() {
    // Always-on internal invariants for the Beach vertical slice.
    let cfg = WaterConfig::default();
    assert_eq!(cfg.perspective_y_scale, PERSPECTIVE_Y_SCALE);
    let a = WaterSim::started(WaterSceneKind::Beach);
    let b = WaterSim::started(WaterSceneKind::Beach);
    assert_eq!(pack_scene(&a).len(), VIEW_WIDTH * VIEW_HEIGHT * 4);
    assert_eq!(pack_meta(&a).len(), VIEW_WIDTH * VIEW_HEIGHT * 4);
    assert_eq!(pack_flow(&a).len(), VIEW_WIDTH * VIEW_HEIGHT * 4);
    assert_eq!(pack_world(&a).len(), VIEW_WIDTH * VIEW_HEIGHT * 4);
    assert_eq!(pack_sim(&a).len(), SIM_WIDTH * SIM_HEIGHT * 4);
    assert_eq!(pack_scene(&a), pack_scene(&b), "scene baking must be deterministic");
    assert_eq!(pack_meta(&a), pack_meta(&b));
    assert_eq!(pack_flow(&a), pack_flow(&b));
    assert_eq!(pack_sim(&a), pack_sim(&b));
    assert_eq!(a.scene_revision, 1);
    assert_eq!(a.flora_seed, default_flora_seed(WaterSceneKind::Beach));
    // Stable fingerprints of the lifted Beach startup buffers (FNV-1a 64). These guard
    // against accidental drift when the golden reference dump is not available; the
    // `parity_with_bevy_golden_when_available` test does the authoritative byte compare.
    for (name, bytes, want) in [
        ("scene", pack_scene(&a), 0x95fca0a3d99dfa84_u64),
        ("meta", pack_meta(&a), 0xf07755c8680d7ac1_u64),
        ("flow", pack_flow(&a), 0x5ddd10cd3452d6ee_u64),
        ("world", pack_world(&a), 0xacd8f74cfcff155d_u64),
        ("sim", pack_sim(&a), 0xdab058af7f026fd7_u64),
    ] {
        assert_eq!(
            fnv1a64(&bytes),
            want,
            "{name} Beach startup checksum drifted (len={})",
            bytes.len()
        );
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

#[test]
fn parity_with_bevy_golden_when_available() {
    let golden = golden_dir();
    if !golden.join("manifest.json").exists() {
        eprintln!(
            "[parity] {} not found — skipping Bevy golden comparison (only internal invariants checked)",
            golden.display()
        );
        return;
    }
    let cfg = WaterConfig::default();
    let scenes = [
        (WaterSceneKind::Cenote, "cenote"),
        (WaterSceneKind::River, "river"),
        (WaterSceneKind::Beach, "beach"),
        (WaterSceneKind::Pond, "pond"),
        (WaterSceneKind::Swamp, "swamp"),
        (WaterSceneKind::Ocean, "ocean"),
    ];
    for (kind, name) in scenes {
        let mut sim = WaterSim::started(kind);
        let dir = golden.join(name);
        assert_matches_golden(&dir.join("scene.rgba"), &pack_scene(&sim), &format!("{name} scene t=0"));
        assert_matches_golden(&dir.join("meta.rgba"), &pack_meta(&sim), &format!("{name} meta t=0"));
        assert_matches_golden(&dir.join("flow.rgba"), &pack_flow(&sim), &format!("{name} flow t=0"));
        assert_matches_golden(&dir.join("world.rgba"), &pack_world(&sim), &format!("{name} world t=0"));
        assert_matches_golden(&dir.join("sim.rgba"), &pack_sim(&sim), &format!("{name} sim t=0"));
        for tick in 1..=180 {
            sim.tick(1.0 / SIM_FIXED_HZ as f32, &cfg);
            if tick == 60 || tick == 180 {
                assert_matches_golden(
                    &dir.join(format!("flow_t{tick}.rgba")),
                    &pack_flow(&sim),
                    &format!("{name} flow t={tick}"),
                );
                assert_matches_golden(
                    &dir.join(format!("sim_t{tick}.rgba")),
                    &pack_sim(&sim),
                    &format!("{name} sim t={tick}"),
                );
            }
        }
    }
}
