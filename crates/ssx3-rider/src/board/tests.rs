#[test]
fn coming_back_to_the_ground_costs_speed() {
    assert_eq!(super::ground_return_factor(1), 0.7);
    assert_eq!(super::ground_return_factor(40), 0.7);
    assert!((super::ground_return_factor(55) - 0.85).abs() < 1e-6);
    assert_eq!(super::ground_return_factor(70), 1.0);
    assert_eq!(super::ground_return_factor(500), 1.0);
    // A leave step ahead of the count (the game's restart): just now.
    assert_eq!(super::ground_return_factor(-8000), 0.7);
}

use super::*;
use crate::collide::Builder;
use crate::surface::KMH;

const DT: f32 = 1.0 / 60.0;

/// `rider_rail_jump` (`0x1162C8`): riding, the jump held hands over
/// to the crouch only on its press or the state's first step; the
/// crouch goes on holding it; without `JumpPressed` (the AI) the
/// jump's own rise stands in.
#[test]
fn the_riding_state_crouches_on_the_press_or_its_first_step() {
    let mut b = Board::fresh(Vec3::ZERO, Vec3::X);
    (b.grounded, b.states.snow_last) = (true, true);
    let held = Input { jump: true, jump_pressed: Some(false), ..Input::default() };
    assert!(!b.rider_rail_jump(held, false).jump);
    assert!(b.rider_rail_jump(Input { jump_pressed: Some(true), ..held }, false).jump);
    assert!(b.rider_rail_jump(Input { jump_pressed: None, ..held }, false).jump);
    b.states.snow_last = false;
    assert!(b.rider_rail_jump(held, false).jump);
    (b.states.snow_last, b.states.jump_held) = (true, true);
    assert!(b.rider_rail_jump(held, false).jump);
}

/// The press and grind states call `rider_rail_jump` too: the jump
/// held hands over on their first step (their entry clears
/// `Rider+0x360`), later only on a press.
#[test]
fn the_press_and_grind_crouch_on_the_press_or_their_first_step() {
    let mut b = Board::fresh(Vec3::ZERO, Vec3::X);
    b.grounded = true;
    b.press = 1;
    let held = Input { jump: true, jump_pressed: Some(false), ..Input::default() };
    let free = Input { jump: false, jump_pressed: Some(false), ..Input::default() };
    assert!(b.rider_rail_jump(held, false).jump);
    assert!(!b.rider_rail_jump(free, false).jump);
    assert!(!b.rider_rail_jump(held, false).jump);
    assert!(b.rider_rail_jump(Input { jump_pressed: Some(true), ..held }, false).jump);
    // The press ends into the riding state, then the rider presses
    // again: a new entry.
    b.press = 0;
    b.states.snow_last = true;
    let _ = b.rider_rail_jump(free, false);
    b.press = 2;
    assert!(b.rider_rail_jump(held, false).jump);
    // The Uber grind doesn't call it.
    b.press = 0;
    b.rail = Some(Grind { rail: 0, s: 0.0, dir: Vec3::X, time: 0.0, tilt: 0.0, share: 0.0, yaw: 0.0, stance: 1, from_air: false });
    let _ = b.rider_rail_jump(free, true);
    assert!(b.rider_rail_jump(held, false).jump);
    let _ = b.rider_rail_jump(free, false);
    assert!(!b.rider_rail_jump(held, false).jump);
}

#[test]
fn the_kept_grind_stance_turns_the_model_off_the_rail() {
    let world = Builder::default().build(2000.0);
    let mut board = Board::spawn(&world, Vec3::ZERO, Vec3::X);
    let plain = board.rail_model_heading();
    board.rails.grind_kept = 3;
    assert!(board.rail_model_heading().dot(plain).abs() < 1e-5);
    assert!(board.rail_model_heading().cross(plain).dot(board.up) < 0.0);
    board.rails.grind_kept = 0;
    assert_eq!(board.rail_model_heading(), plain);
}

/// A plane through the origin sloping down along +X by `degrees`, 4 km square.
fn slope(degrees: f32) -> CollisionWorld {
    let (s, c) = degrees.to_radians().sin_cos();
    let h = 200_000.0;
    let p = |x: f32, y: f32| Vec3::new(x * c, y, -x * s);
    let mut b = Builder::default();
    b.add_mesh(&[p(-h, -h), p(h, -h), p(h, h), p(-h, h)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    b.build(2000.0)
}

#[test]
fn placing_takes_the_ground_nearest_half_a_metre_up() {
    // On a slope: the ground under the point, 2 m over it, the nose
    // turned down the slope with the frame.
    let w = slope(20.0);
    let b = Board::placed(&w, Vec3::new(0.0, 0.0, 100.0), Vec3::new(3.0, 0.0, 1.0), 200.0);
    assert!((b.pos - Vec3::new(0.0, 0.0, 200.0)).length() < 0.5, "{:?}", b.pos);
    assert!((b.heading - Vec3::new(20f32.to_radians().cos(), 0.0, -20f32.to_radians().sin())).length() < 1e-3, "{:?}", b.heading);
    assert!(!b.grounded);
    // A ledge 80 cm above the point beats the floor 1 m below it; with
    // nothing in reach the point itself.
    let mut bl = Builder::default();
    let sq = |z: f32, h: f32| [Vec3::new(-h, -h, z), Vec3::new(h, -h, z), Vec3::new(h, h, z), Vec3::new(-h, h, z)];
    bl.add_mesh(&sq(0.0, 5000.0), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    bl.add_mesh(&sq(180.0, 100.0), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    let w = bl.build(1000.0);
    let b = Board::placed(&w, Vec3::new(0.0, 0.0, 100.0), Vec3::X, 0.0);
    assert!((b.pos.z - 180.0).abs() < 0.5 && b.grounded, "{:?}", b.pos);
    let b = Board::placed(&w, Vec3::new(0.0, 0.0, -300.0), Vec3::X, 0.0);
    assert!((b.pos.z + 300.0).abs() < 0.5 && !b.grounded, "{:?}", b.pos);
}

/// Snow's forward deceleration at speed `v` (cm/s) along the board, no lean,
/// no brake (`ground_friction`).
fn snow_friction(v: f32) -> f32 {
    let m = (v / 1666.6667).min(1.0);
    let soft = 1.0 / (1.0 + 0.31941402 * Stats::default().acceleration());
    v * surface::surface(0).friction.at(v * KMH) * (soft * (1.0 - m) + m)
}

#[test]
fn crouch_switch_keeps_the_old_lean_aim_until_the_next_tick() {
    let w = slope(0.0);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::NEG_X * 1500.0;
    b.states.jump_held = true;
    b.states.snow_last = true;
    (b.smooth.lean.value, b.smooth.lean.target, b.smooth.lean.rate) = (0.5, 1.0, 0.1);
    let input = Input { jump: true, charge_turn: Some(1.0), ..Input::default() };
    let ev = b.step(&input, &w, &Tuning::default(), DT);
    assert!(ev.crouch_switched && b.anim.turning.is_some());
    assert_eq!(b.smooth.lean.target, -1.0);
    assert_eq!(b.smooth.lean.rate, 0.1);
    assert!(b.smooth.lean.value < -0.5);
    let mut expected = b.smooth.lean;
    expected.release(b.ground.surface);
    let ev = b.step(&input, &w, &Tuning::default(), DT);
    assert!(!ev.crouch_switched);
    assert_eq!(b.smooth.lean.target, expected.target);
    assert_eq!(b.smooth.lean.rate, expected.rate);
}

#[test]
fn crouching_backwards_waits_for_the_landing_clip_before_switching() {
    let w = slope(0.0);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::NEG_X * 1500.0;
    b.states.jump_held = true;
    b.states.snow_last = true;
    b.anim.landing_clip = Some(151);
    let ev = b.step(&Input { jump: true, ..Input::default() }, &w, &Tuning::default(), DT);
    assert!(!ev.crouch_switched && b.anim.turning.is_none() && !b.switch);
}

#[test]
fn later_sections_suppress_crouch_push_away_from_the_line() {
    // Same snow, same crouch, opposite push heading: section 17
    // disables the entire push, including crouch (0x13CB10).
    let run = |section, tuck| {
        let w = slope(0.0);
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.ground.section = section;
        b.vel = Vec3::X * 1500.0;
        b.ai.line_dir = Some(Vec3::NEG_X);
        b.ai.line_angle = Some(std::f32::consts::PI);
        b.smooth.crouch.value = tuck;
        b.smooth.crouch.target = tuck;
        b.step(&Input { tuck, ..Input::default() }, &w, &Tuning::default(), DT);
        b.vel.x
    };
    assert!(run(16, 1.0) > run(16, 0.0));
    assert_eq!(run(17, 1.0), run(17, 0.0));
}

#[test]
fn air_normal_takes_the_last_pose_without_turning_the_physics_frame() {
    let w = slope(0.0);
    let mut b = Board::fresh(Vec3::Z * 2000.0, Vec3::X);
    let drawn = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    b.posed.model_rot = Some(drawn);
    b.vel = Vec3::X * 1500.0;
    b.step(&Input::default(), &w, &Tuning::default(), DT);
    assert!(!b.grounded);
    assert_eq!(b.normal, drawn * Vec3::Z);
    // The frame only renormalised (`rider_sync_frame`), not turned.
    assert!(b.up.abs_diff_eq(Vec3::Z, 1e-6), "{}", b.up);
    assert!(b.heading.abs_diff_eq(Vec3::X, 1e-6), "{}", b.heading);
}

/// A speed boost (a pad's, `Rider+0x2E8`) pushes on flat snow with no
/// button held, heading along the push direction, and runs out.
#[test]
fn a_speed_boost_pushes_until_it_runs_out() {
    let (w, t) = (slope(0.0), Tuning::default());
    let run = |boost: f32| {
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.ai.line_dir = Some(Vec3::X);
        b.ai.line_angle = Some(0.0);
        b.boosts.speed_boost = boost;
        for _ in 0..60 {
            b.step(&Input::default(), &w, &t, DT);
        }
        (b.vel.length(), b.boosts.speed_boost)
    };
    let ((plain, _), (boosted, left)) = (run(0.0), run(5.0));
    assert!(boosted > plain + 100.0, "{plain} → {boosted}");
    assert!((left - 4.0).abs() < 0.02, "{left}");
}

#[test]
fn frozen_reset_smooths_old_aims_once_on_each_handover_and_restart() {
    let (w, t) = (slope(0.0), Tuning::default());
    // Normal progress, input entry, wall re-entry and blocked completion.
    for case in 0..4 {
        let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
        if case == 1 {
            b.reset_from_input();
        } else {
            b.reset_to_path(0);
            b.reset.as_mut().unwrap().progress = if case == 3 { 1.0 } else { 0.25 };
        }
        b.contacts.wall_count = if case == 2 { 5.0 } else { 0.0 };
        b.contacts.object_count = if case == 3 { 6.0 } else { 0.0 };
        b.time_scale = 0.5;
        b.smooth.lean.value = 0.5;
        b.smooth.lean.target = 1.0;
        b.smooth.lean.rate = 0.025;
        b.smooth.lean.anim = 0.5;
        b.smooth.lean.anim_target = 1.0;
        b.smooth.lean.anim_rate = 0.025;
        let aim = Smoothed { value: 0.5, target: 1.0, rate: 0.025 };
        b.smooth.pitch = aim;
        b.smooth.brake = aim;
        b.smooth.crouch = aim;
        b.smooth.balance = aim;
        b.smooth.grind_lean = aim;
        b.smooth.reach = aim;
        b.smooth.align = aim;
        let (at, vel, air_time) = (b.pos, b.vel, b.air_time);
        let ev = b.step_physics(&Input { steer: -1.0, jump: true, boost: true, ..Input::default() }, &w, &t, DT * 0.5);
        assert!(b.reset.is_some() && !ev.placing);
        assert_eq!(ev.respawn, case >= 2);
        assert_eq!((b.pos, b.vel, b.air_time), (at, vel, air_time));
        assert!(!b.air.post && !b.ground_mode.post);
        let expected = crate::lean::approach(0.5, 1.0, 0.025);
        assert_eq!((b.smooth.lean.value, b.smooth.lean.anim), (expected, expected));
        assert_eq!((b.smooth.lean.target, b.smooth.lean.anim_target), (1.0, 1.0));
        for field in [b.smooth.pitch, b.smooth.brake, b.smooth.crouch, b.smooth.balance, b.smooth.grind_lean, b.smooth.reach, b.smooth.align] {
            assert_eq!(field.value, expected);
            assert_eq!((field.target, field.rate), (1.0, 0.025));
        }
    }
}

#[test]
fn reset_midpoint_smooths_the_placed_records_instead_of_the_old_aims() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
    b.reset_to_path(0);
    b.reset.as_mut().unwrap().progress = 0.5;
    b.smooth.lean.value = 0.5;
    b.smooth.lean.target = 1.0;
    b.smooth.lean.rate = 0.025;
    b.smooth.crouch = Smoothed { value: 0.5, target: 1.0, rate: 0.025 };
    let old = (b.smooth.lean, b.smooth.crouch);
    let ev = b.step_physics(&Input::default(), &w, &t, DT);
    assert!(ev.placing);
    assert_eq!((b.smooth.lean, b.smooth.crouch), old);
    b.place_on_path(&w, Vec3::ZERO, Vec3::X);
    assert_eq!(b.smooth.lean, Lean::default());
    for field in [b.smooth.pitch, b.smooth.brake, b.smooth.crouch, b.smooth.balance, b.smooth.grind_lean, b.smooth.align] {
        assert_eq!(field, Smoothed::default());
    }
    assert_eq!(b.smooth.reach, Smoothed { value: 1.0, target: 1.0, rate: 0.0 });
    assert!(!b.step_physics(&Input::default(), &w, &t, DT).placing);
    assert_eq!(b.smooth.lean, Lean::default());
    assert_eq!(b.smooth.reach.value, 1.0);
}

#[test]
fn walls_restart_an_active_reset_until_the_count_decays() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.reset_to_path(0);
    b.reset.as_mut().unwrap().progress = 0.25;
    b.contacts.wall_count = 5.0;
    let at = b.pos;
    for _ in 0..2 {
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert!(ev.respawn && !ev.placing);
        assert!(b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
        assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
        assert_eq!(b.pos, at);
    }
    assert!(!b.step(&Input::default(), &w, &t, DT).respawn);
    assert_eq!(b.reset.unwrap().progress, 0.025);
}

#[test]
fn walls_restart_the_input_reset_handover() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.contacts.wall_count = 5.0;
    b.reset_from_input();
    assert!(b.step(&Input::default(), &w, &t, DT).respawn);
    assert!(b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
    b.contacts.wall_count = 4.5;
    assert!(!b.step(&Input::default(), &w, &t, DT).respawn);
    assert_eq!(b.reset.unwrap().progress, 0.025);
}

#[test]
fn walls_restart_a_reset_that_has_just_finished() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.reset_to_path(0);
    b.reset.as_mut().unwrap().progress = 1.0 - 0.025;
    b.contacts.wall_count = 5.0;
    let (at, vel) = (b.pos, b.vel);
    let ev = b.step(&Input::default(), &w, &t, DT);
    assert!(ev.reset_over && ev.launched && ev.respawn);
    assert!(b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
    assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
    assert_eq!((b.pos, b.vel), (at, vel));
}

#[test]
fn object_stuck_check_uses_the_mode_after_reset_completion() {
    let (w, t) = (slope(0.0), Tuning::default());
    for (progress, count, restarted) in [(0.25, 6.0, false), (1.0 - 0.025, 6.0, true), (1.0 - 0.025, 5.0, false)] {
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.reset_to_path(0);
        b.reset.as_mut().unwrap().progress = progress;
        b.contacts.object_count = count;
        let (at, vel, air_time) = (b.pos, b.vel, b.air_time);
        let ev = b.step_physics(&Input::default(), &w, &t, DT);
        assert_eq!(ev.respawn, restarted);
        assert_eq!(ev.reset_over, progress > 0.5);
        if restarted {
            assert!(b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
            assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
            assert_eq!((b.pos, b.vel, b.air_time), (at, vel, air_time));
            assert!(!b.ground_mode.post && ev.wall.is_none() && ev.landed.is_none());
        } else if ev.reset_over {
            assert!(b.reset.is_none());
            assert_eq!(b.physics_mode(), crate::board::Mode::Air);
        } else {
            assert!(b.reset.is_some_and(|r| r.kind == 0 && r.progress > progress));
        }
    }
}

#[test]
fn reset_completion_clears_the_old_prediction_before_stuck_checks() {
    let (w, t) = (slope(0.0), Tuning::default());
    for status in [1, 3] {
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.reset_to_path(0);
        b.reset.as_mut().unwrap().progress = 1.0 - 0.025;
        b.landing.predictor.status = status;
        b.landing.predictor.time = 60.0;
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert!(ev.reset_over && ev.launched && !ev.respawn);
        assert!(b.reset.is_none());
        assert_eq!(b.landing.predictor.now, DT);
        assert!(b.landing.predictor.time_left() < 45.0);
    }
}

#[test]
fn reset_completion_runs_air_physics_and_old_aims_once_without_state_input() {
    let (w, t) = (slope(0.0), Tuning::default());
    let dt = DT * 0.5;
    let run = |input: Input| {
        let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
        b.reset_to_path(0);
        b.reset.as_mut().unwrap().progress = 1.0;
        b.time_scale = 0.5;
        b.vel = Vec3::X * 1500.0;
        b.smooth.lean.value = 0.5;
        b.smooth.lean.target = 1.0;
        b.smooth.lean.rate = 0.025;
        b.smooth.crouch = Smoothed { value: 0.5, target: 1.0, rate: 0.025 };
        b.smooth.brake = b.smooth.crouch;
        b.smooth.balance = b.smooth.crouch;
        let (at, vel) = (b.pos, b.vel);
        let ev = b.step_physics(&input, &w, &t, dt);
        assert!(ev.reset_over && ev.launched && !ev.respawn);
        assert!(!ev.falling && !ev.fall_ended && !ev.jumped && !ev.crouching);
        assert!(b.reset.is_none() && b.fall.falling && b.air.post);
        // Half a step left of the flight's, under 0.01 s: the flight
        // as it started (`air_predictor_step`).
        assert_eq!((b.pos, b.vel), (at, vel));
        assert_eq!(b.air_time, dt);
        assert_eq!(b.landing.predictor.now, dt);
        assert!(b.landing.predictor.time > 0.0);
        assert_eq!(b.smooth.lean.value, crate::lean::approach(0.5, 1.0, 0.025));
        assert_eq!(b.smooth.crouch.value, b.smooth.lean.value);
        assert_eq!(b.smooth.brake.value, b.smooth.lean.value);
        assert_eq!(b.smooth.balance.value, b.smooth.lean.value);
        assert_eq!((b.smooth.lean.target, b.smooth.crouch.target, b.smooth.brake.target), (1.0, 1.0, 1.0));
        assert_eq!(b.fall.lead.unwrap().1, 0.5);
        assert_eq!(b.boosts.boost, 0.0);
        assert_eq!(b.ground_time, 0.0);
        (b.pos, b.vel, b.heading, b.up, b.normal, b.landing.predictor, b.smooth.lean.value, b.smooth.crouch.value, b.smooth.brake.value)
    };
    assert_eq!(run(Input::default()), run(Input { steer: 1.0, tuck: 1.0, jump: true, boost: true, plant: true, ..Input::default() }));
}

#[test]
fn reset_completion_can_touch_down_in_the_same_ticks_post_step() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.reset_to_path(0);
    b.reset.as_mut().unwrap().progress = 1.0;
    let mut ev = b.step_physics(&Input::default(), &w, &t, DT);
    assert!(ev.reset_over && b.air.post && !b.grounded);
    b.air_post_step(&w, &t, DT, &mut ev);
    assert!(b.grounded && !b.air.post && ev.landed.is_some());
    assert_eq!(b.air_time, 0.0);
}

#[test]
fn stuck_riding_freezes_before_movement_and_contacts() {
    let (w, t) = (slope(0.0), Tuning::default());
    for grounded in [true, false] {
        let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
        b.grounded = grounded;
        b.vel = Vec3::X * 1500.0;
        b.contacts.wall_count = 5.0;
        let (at, vel, air_time) = (b.pos, b.vel, b.air_time);
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert!(ev.respawn && b.reset.is_some_and(|r| r.kind == 2 && r.progress == 0.0));
        assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
        assert_eq!((b.pos, b.vel, b.air_time), (at, vel, air_time));
        assert!(!b.ground_mode.post && ev.wall.is_none() && ev.landed.is_none());
        b.contacts.wall_count = 0.0;
        b.step(&Input::default(), &w, &t, DT);
        assert_eq!(b.reset.unwrap().progress, 0.025);
    }
}

#[test]
fn stuck_checks_can_replace_the_finish_state() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.finish = Some(Finish { phase: 0, braking: false, turning: None, standing: 0.0, rate: 1.0 });
    b.contacts.wall_count = 5.0;
    b.step(&Input::default(), &w, &t, DT);
    assert!(b.reset.is_some() && b.finish.is_none());
    assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
}

#[test]
fn stuck_check_reads_air_mode_after_the_ollie_state_step() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1500.0;
    b.contacts.object_count = 6.0;
    b.states.jump_held = true;
    b.charge = 0.5;
    let at = b.pos;
    let ev = b.step(&Input::default(), &w, &t, DT);
    assert!(ev.jumped && b.reset.is_some());
    assert_eq!(b.pos, at);
    assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
}

#[test]
fn ground_stuck_check_ignores_the_air_object_threshold() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1500.0;
    b.contacts.object_count = 6.0;
    let at = b.pos;
    b.step(&Input::default(), &w, &t, DT);
    assert!(b.reset.is_none() && b.pos.x > at.x);
}

#[test]
fn finish_check_precedes_an_input_reset() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.finished = true;
    b.reset_from_input();
    assert!(b.reset.is_none());
    assert!(b.step(&Input::default(), &w, &t, DT).finishing);
    b.reset_from_input();
    assert!(b.reset.is_none() && b.finish.is_some());
}

#[test]
fn input_reset_enters_frozen_without_advancing_the_new_state() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1500.0;
    b.reset_from_input();
    assert_eq!(b.physics_mode(), crate::board::Mode::Frozen);
    let at = b.pos;
    let ev = b.step(&Input { jump: true, ..Input::default() }, &w, &t, DT);
    assert!(!ev.placing && !ev.reset_over && !ev.jumped);
    assert_eq!(b.reset.unwrap().progress, 0.0);
    assert_eq!(b.pos, at);
    for tick in 1..=41 {
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert_eq!(ev.placing, tick == 21, "{tick}");
        assert_eq!(ev.reset_over, tick == 41, "{tick}");
        if ev.placing {
            b.place_on_path(&w, Vec3::new(5000.0, 0.0, 0.0), Vec3::X);
        }
    }
}

/// State 9 places on progress step 21 and falls from step 41. The
/// game's f32 sums toward zero: 20 × 0.025 is just under 0.5.
#[test]
fn a_reset_places_half_way_and_falls_at_the_end() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1500.0;
    b.reset_to_path(2);
    let start = b.pos;
    for tick in 1..=41 {
        let ev = b.step(&Input::default(), &w, &t, DT);
        // Summed toward zero, the progress passes 0.5 on the 21st tick
        // (trace 7's reset: 0.49999973, then 0.5249997).
        assert_eq!(ev.placing, tick == 21, "{tick}");
        assert_eq!(ev.reset_over, tick == 41, "{tick}");
        if tick < 41 {
            assert!(b.reset.is_some());
        }
        if tick < 21 {
            assert_eq!(b.pos, start);
        }
        if ev.placing {
            b.place_on_path(&w, Vec3::new(5000.0, 0.0, 0.0), Vec3::Y);
            assert!((b.pos - Vec3::new(5000.0, 0.0, 200.0)).length() < 1.0, "{:?}", b.pos);
            assert!((b.vel - Vec3::Y * 833.3334).length() < 0.1);
            assert_eq!(b.reset.map(|r| r.kind), Some(2));
        }
    }
    // Falling, the first flight step and search already ran on the
    // completion tick; the landing is found within a few ticks.
    assert!(b.reset.is_none() && b.fall.falling && !b.grounded);
    assert_eq!(b.landing.predictor.now, DT);
    let mut found = b.landing.at.map(|at| (0, at));
    for tick in 1..=15 {
        if found.is_some() {
            break;
        }
        b.step(&Input::default(), &w, &t, DT);
        if let Some(at) = b.landing.at {
            found = Some((tick, at));
            break;
        }
    }
    let (tick, at) = found.expect("a landing predicted");
    assert!(tick < 15, "{tick}");
    assert!((at - (400.0 / t.gravity_fall).sqrt()).abs() < 0.05, "{at}");
}

/// State 10 can take over before the riding state enters the fall,
/// or while the crouch is already in physics mode 1.
#[test]
fn airborne_riding_and_crouch_enter_finish_without_changing_physics() {
    let (w, t) = (slope(0.0), Tuning::default());
    for crouching in [false, true] {
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.pos = Vec3::Z * 1000.0;
        b.grounded = false;
        b.vel = Vec3::X * 1500.0;
        b.states.crouch_air = crouching;
        b.fall.falling = !crouching;
        b.fall.wait = if crouching { 0 } else { 2 };
        b.finished = true;
        (b.smooth.lean.target, b.smooth.lean.rate) = (0.5, 0.1);
        b.smooth.crouch.aim(1.0, 0.1);
        let ev = b.step(&Input { jump: true, ..Input::default() }, &w, &t, DT);
        assert!(ev.finishing && !ev.jumped && !ev.falling && !ev.crouching);
        assert_eq!(b.physics_mode(), crate::board::Mode::Air);
        assert!(!b.fall.falling && !b.states.crouch_air);
        assert_eq!((b.smooth.lean.target, b.smooth.lean.rate), (0.5, 0.1));
        assert_eq!(b.smooth.crouch.target, 1.0);
        // Phase 0 in mode 1 sets only the animation lean aim.
        let previous = b.smooth.lean.value;
        b.step(&Input::default(), &w, &t, DT);
        assert_eq!(b.smooth.lean.target, 0.5);
        assert_eq!(b.smooth.crouch.target, 1.0);
        assert_eq!(b.smooth.lean.anim_target, previous);
        let mut landed = false;
        for _ in 0..120 {
            let ev = b.step(&Input::default(), &w, &t, DT);
            if ev.landed.is_some() {
                assert!(b.grounded && b.finish.is_none());
                landed = true;
                break;
            }
        }
        assert!(landed);
        assert!(b.step(&Input::default(), &w, &t, DT).finishing);
    }
}

#[test]
fn airborne_finish_settling_aims_before_one_smoothing_step() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.pos = Vec3::Z * 1000.0;
    b.grounded = false;
    b.finish = Some(Finish { phase: 1, braking: false, turning: None, standing: 0.0, rate: 1.0 });
    b.smooth.lean.value = 0.5;
    b.smooth.lean.anim = 0.0;
    b.smooth.crouch.value = 1.0;
    let mut expected = b.smooth.lean;
    expected.release(b.ground.surface);
    (expected.anim_target, expected.anim_rate) = (0.5, 1.0 / 30.0);
    expected.coast();
    b.step(&Input::default(), &w, &t, DT);
    assert_eq!(b.smooth.lean, expected);
    assert_eq!(b.smooth.crouch.target, 0.0);
}

#[test]
fn finish_keeps_an_already_playing_turn_round_before_braking() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1500.0;
    b.anim.turning = Some(0.1);
    b.finished = true;
    assert!(b.step(&Input::default(), &w, &t, DT).finishing);
    assert!(b.finish.is_some_and(|f| f.turning == Some(0.1) && !f.braking));
    b.step(&Input::default(), &w, &t, DT);
    assert!(b.finish.is_some_and(|f| f.turning.is_some() && !f.braking));
}

#[test]
fn finish_entry_keeps_the_old_aims_and_does_not_ollie() {
    let (w, t) = (slope(0.0), Tuning::default());
    for held in [false, true] {
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        b.finished = true;
        b.states.jump_held = held;
        b.charge = 0.5;
        b.smooth.lean.target = 0.5;
        b.smooth.lean.rate = 0.1;
        b.smooth.crouch.aim(1.0, 0.1);
        b.smooth.brake.aim(0.0, 0.1);
        let ev = b.step(&Input { jump: true, steer: -1.0, ..Input::default() }, &w, &t, DT);
        assert!(ev.finishing && !ev.jumped && b.grounded);
        assert_eq!((b.smooth.lean.target, b.smooth.lean.rate), (0.5, 0.1));
        assert_eq!(b.smooth.crouch.target, 1.0);
        assert_eq!(b.smooth.brake.target, 0.0);
        assert_eq!(b.charge, 0.5);
        assert_eq!(b.smooth.lean.value, 0.1);
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert!(!ev.finishing && !ev.jumped && b.grounded);
        assert_eq!(b.smooth.crouch.target, 0.0);
        assert_eq!(b.smooth.lean.target, 0.1);
    }
}

/// Past the finish on flat snow at 15 m/s: the finish state brakes to
/// a stop within a few seconds and stands still.
#[test]
fn past_the_finish_the_rider_brakes_to_a_stop() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1500.0;
    b.finished = true;
    let ev = b.step(&Input { tuck: 1.0, ..Input::default() }, &w, &t, DT);
    assert!(ev.finishing && b.finish.is_some_and(|f| f.phase == 0));
    let mut stopped = None;
    for tick in 0..600 {
        b.step(&Input { tuck: 1.0, ..Input::default() }, &w, &t, DT);
        // Phase 2, stopped (phase 3 follows the reaction, `Race`).
        if b.finish.is_some_and(|f| f.phase >= 2) {
            stopped = Some(tick);
            break;
        }
    }
    assert!(stopped.is_some_and(|t| t < 300), "{stopped:?} {:?} {}", b.finish, b.speed());
    // Standing, once the brake has let go (what is left of it pushes
    // back, `ground_friction`'s 1000 × the brake): within a second.
    for _ in 0..60 {
        b.step(&Input::default(), &w, &t, DT);
    }
    assert!(b.smooth.brake.value == 0.0 && b.speed() < 1.0, "{} {}", b.smooth.brake.value, b.speed());
}

#[test]
fn a_ground_spin_turns_the_board_on_to_its_travel() {
    let (w, t) = (slope(0.0), Tuning::default());
    // Moving along +X, the nose 60° to the left, spinning clockwise.
    let mut b = Board::spawn(&w, Vec3::ZERO, Quat::from_rotation_z(std::f32::consts::FRAC_PI_3) * Vec3::X);
    b.vel = Vec3::X * 1500.0;
    b.ground_spin = std::f32::consts::FRAC_PI_2;
    for _ in 0..60 {
        b.step(&Input::default(), &w, &t, DT);
    }
    assert_eq!(b.ground_spin, 0.0);
    let off = b.vel.truncate().angle_to(b.heading.truncate()).abs();
    assert!(off < 0.3, "{off}");
}

#[test]
fn goofy_riders_have_the_stance_flag_until_they_ride_switch() {
    assert!(goofy("moby") && goofy("Psymon") && !goofy("zoe") && !goofy("mac"));
    let w = slope(0.0);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.goofy = true;
    assert!(b.stance());
    b.switch_stance();
    assert!(b.switch && !b.stance());
}

#[test]
fn slides_down_a_slope_under_gravity_and_friction() {
    let (w, t) = (slope(20.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    assert!(b.grounded);
    let pull = surface::surface(0).gravity * 20f32.to_radians().sin();
    // The spring settles first (from rest, the speed into the ground it
    // takes away turns along the slope).
    for _ in 0..30 {
        b.step(&Input::default(), &w, &t, DT);
    }
    let mut expected = b.speed();
    for _ in 0..120 {
        b.step(&Input::default(), &w, &t, DT);
        expected += (pull - snow_friction(expected)) * DT;
    }
    assert!(b.grounded, "left the plane");
    assert!((b.speed() - expected).abs() < expected * 0.01, "speed {} vs {expected}", b.speed());
    let off = (b.pos.z + b.pos.x * 20f32.to_radians().tan()).abs();
    assert!(off < 0.5, "{off} cm off the plane");
}

#[test]
fn up_a_quarter_pipe_the_rider_turns_to_come_down_facing_it() {
    let (w, t) = (slope(70.0), Tuning::default());
    let (s, c) = 70f32.to_radians().sin_cos();
    let up_slope = Vec3::new(-c, 0.0, s);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    let n = Vec3::new(s, 0.0, c);
    (b.pos, b.heading, b.normal, b.vel, b.grounded) = (n * 20.0, up_slope, n, up_slope * 900.0 + n * 450.0, false);
    b.predict();
    let (mut found_at, mut turned_at) = (None, None);
    for i in 0..120 {
        // What `Board::step` keeps before the physics, which the check reads.
        b.states.before_physics = (b.heading, b.normal, b.vel, b.landing.predicted);
        b.ride_step(&Input::default(), &w, &t, DT);
        if b.grounded {
            break;
        }
        if b.landing.predicted.is_some() && found_at.is_none() {
            found_at = Some(i);
        }
        if b.wall_turn_check() {
            turned_at = Some(i);
            break;
        }
    }
    // The landing back on the wall is found as the search gets there,
    // and the turn comes once the rider falls back.
    assert!(found_at.is_some_and(|f| turned_at.is_some_and(|t| f <= t)), "{found_at:?} {turned_at:?}");
}

#[test]
fn the_gate_pushes_off_at_555_once_the_rock_passes_0_62() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    for _ in 0..180 {
        b.gate_wait(0.0, DT);
    }
    assert!((b.gate.unwrap().rock - 0.31).abs() < 1e-4);
    b.start();
    // At rest the rock needs (0.62 − 0.31) / 0.9 s to reach 0.62.
    let mut ticks = 0;
    while b.vel.length() == 0.0 {
        b.step(&Input::default(), &w, &t, DT);
        ticks += 1;
    }
    assert_eq!(ticks, 21);
    assert!((b.speed() - 555.6).abs() < 30.0, "{}", b.speed());
    while b.gate.is_some() {
        b.step(&Input::default(), &w, &t, DT);
        ticks += 1;
    }
    assert!((45..=50).contains(&ticks), "{ticks}");
}

#[test]
fn after_a_reset_the_rider_waits_for_the_stick() {
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.respawn();
    for _ in 0..60 {
        b.step(&Input::default(), &w, &t, DT);
    }
    assert_eq!(b.vel, Vec3::ZERO);
    let go = Input { tuck: 1.0, ..Input::default() };
    let mut ticks = 0;
    while b.vel.length() == 0.0 {
        b.step(&go, &w, &t, DT);
        ticks += 1;
    }
    assert!((52..=54).contains(&ticks), "{ticks}");
    while b.gate.is_some() {
        b.step(&go, &w, &t, DT);
    }
}

#[test]
fn below_the_push_speed_the_board_skates_toward_it_along_the_line() {
    let (w, t) = (slope(0.0), Tuning::default());
    // In a course's section (a fresh board has the constructor's 49,
    // past 16, until phase 9 sets it).
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.ground.section = 0;
    b.vel = Vec3::X * 500.0;
    b.ai.line_dir = Some(Vec3::X);
    b.ai.line_angle = Some(0.0);
    b.step(&Input::default(), &w, &t, DT);
    let gain = (b.speed() - 500.0) / DT;
    let push = surface::surface(0).push_gain * (surface::surface(0).push_speed / KMH - 500.0);
    assert!(gain > 0.8 * push && gain < 1.1 * push, "{gain} vs {push}");
    // Heading 90° off the line: no push, only friction.
    let mut c = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    c.ground.section = 0;
    c.vel = Vec3::X * 500.0;
    c.ai.line_dir = Some(Vec3::Y);
    c.ai.line_angle = Some(std::f32::consts::FRAC_PI_2);
    c.step(&Input::default(), &w, &t, DT);
    assert!((c.speed() - 500.0) / DT < 0.05 * push, "{}", c.speed());
}

#[test]
fn friction_gives_a_terminal_speed_below_the_cap() {
    let w = slope(8.0);
    let t = Tuning::default();
    let x = -150_000.0;
    let mut b = Board::spawn(&w, Vec3::new(x, 0.0, -x * 8f32.to_radians().tan()), Vec3::X);
    assert!(b.grounded);
    let mut last = 0.0;
    for i in 0..60 * 40 {
        b.step(&Input::default(), &w, &t, DT);
        if i == 60 * 30 {
            last = b.speed();
        }
    }
    // Where the friction balances the pull.
    let pull = surface::surface(0).gravity * 8f32.to_radians().sin();
    let (mut lo, mut hi) = (0.0, 3000.0);
    for _ in 0..50 {
        let mid = (lo + hi) / 2.0;
        if snow_friction(mid) < pull { lo = mid } else { hi = mid }
    }
    assert!(lo < surface::cap_target(surface::surface(0), 0.0, 0, Stats::default().speed()));
    assert!((b.speed() - lo).abs() < lo * 0.02, "{} vs {lo}", b.speed());
    assert!((b.speed() - last).abs() < lo * 0.01, "still accelerating");
}

#[test]
fn the_ground_caps_speed_and_bleeds_off_the_excess() {
    let t = Tuning::default();
    let cap = surface::cap_target(surface::surface(0), 0.0, 0, Stats::default().speed());
    // Steep enough to pass the cap without one.
    let w = slope(30.0);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    for _ in 0..60 * 10 {
        b.step(&Input::default(), &w, &t, DT);
    }
    // Held to the cap at the start of each step, as in the game; the step's
    // acceleration comes after.
    assert!((0.0..10.0).contains(&(b.speed() - cap)), "{} vs {cap}", b.speed());
    // Landing fast (the cap is the air's), the cap falls 3% of the gap a step.
    // Along the slope: the frame's forward trails the ground with its up.
    b.vel = flatten(b.heading, b.normal).unwrap() * 3000.0;
    b.boosts.cap = t.speed_cap;
    for _ in 0..30 {
        b.step(&Input::default(), &w, &t, DT);
    }
    let expected = cap + (t.speed_cap - cap) * 0.97f32.powi(30);
    assert!((b.speed() - expected).abs() < 15.0, "{} vs {expected}", b.speed());
}

#[test]
fn the_landing_search_finds_the_first_surface_the_flight_meets() {
    // Straight down past a ledge 10 m above the ground: one stretch
    // crosses both, and the flight meets the ledge first.
    let sq = |z: f32, h: f32| [Vec3::new(-h, -h, z), Vec3::new(h, -h, z), Vec3::new(h, h, z), Vec3::new(-h, h, z)];
    let mut bl = Builder::default();
    bl.add_mesh(&sq(-1000.0, 5000.0), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    bl.add_mesh(&sq(0.0, 300.0), None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    let w = bl.build(1000.0);
    let mut p = Predictor::start(Vec3::new(0.0, 0.0, 500.0), Vec3::new(0.0, 0.0, -3000.0));
    p.step(DT, &w, &Tuning::default(), Vec3::new(0.0, 0.0, 500.0), Vec3::new(0.0, 0.0, -3000.0));
    assert_eq!(p.status, 1);
    assert!(p.point.z.abs() < 1.0, "{:?}", p.point);
}

#[test]
fn a_teleport_from_the_ground_enters_it_again_and_pays() {
    let w = slope(0.0);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1000.0;
    b.ticks = 100;
    b.teleport(&w, Vec3::new(500.0, 0.0, 0.0), Vec3::X);
    // Left and entered on the same step: 0.7 of the speed kept.
    assert!((b.speed() - 700.0).abs() < 0.1, "{}", b.speed());
    assert_eq!((b.ground_mode.left_ground, b.ground_mode.touched, b.ticks), (100, 100, 100));
}

#[test]
fn a_clean_touchdown_enters_the_ground_and_pays_for_the_time_away() {
    let w = slope(0.0);
    let t = Tuning::default();
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1000.0;
    let (press, release) = (Input { jump: true, ..Input::default() }, Input::default());
    for _ in 0..30 {
        b.step(&press, &w, &t, DT);
    }
    // The first jump of the run pays too (`ground_new` leaves `+0x14` 0).
    assert!(b.step(&release, &w, &t, DT).jumped);
    let left = b.ground_mode.left_ground;
    assert_eq!(left, b.ticks - 1);
    let mut ev = Events::default();
    while ev.landed.is_none() {
        ev = b.step(&release, &w, &t, DT);
        assert!(b.ticks - left < 120, "never landed");
    }
    // 55 steps away: 0.85 of it kept.
    let (speed, away) = (b.speed(), b.ticks - 1 - left);
    assert_eq!(away, 55);
    b.touchdown_enter();
    let kept = speed * ground_return_factor(away);
    assert!((b.speed() - kept).abs() < 1e-3 && kept < speed * 0.86, "{} from {speed}", b.speed());
    assert_eq!(b.ground_mode.touched, b.ticks - 1);
    // Once a step.
    b.touchdown_enter();
    assert!((b.speed() - kept).abs() < 1e-3);
}

#[test]
fn ollie_height_and_air_time_follow_the_kick() {
    let w = slope(0.0);
    let t = Tuning::default();
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    let (press, release) = (Input { jump: true, ..Input::default() }, Input::default());
    // A full crouch (its push moves the board on), held long enough to
    // escape the penalty for jumping just after touching down.
    for _ in 0..120 {
        b.step(&press, &w, &t, DT);
    }
    let speed = b.speed();
    let ev = b.step(&release, &w, &t, DT);
    assert!(ev.jumped && !b.grounded);
    // The kick from the crouch as it stood, at that speed.
    // The camera's kick (`+0x5A4`): the velocity along the normal, the
    // kick along normalize(n + 0.2 × forward), plus what the spring
    // had along the normal (a few tenths of a cm/s).
    assert!((b.kick - (361.20312 + 0.35714668 * speed) / 1.04f32.sqrt()).abs() < 0.3, "{} at {speed}", b.kick);
    let (mut top, mut air) = (0f32, DT);
    while !b.grounded {
        top = top.max(b.pos.z);
        b.step(&release, &w, &t, DT);
        air += DT;
        assert!(air < 5.0);
    }
    // Along the normal tipped forward by 0.2: the vertical part.
    let v = b.kick / 1.04f32.sqrt();
    // Stepped as the game steps (the position takes the old velocity), the
    // apex is half a step's rise above the continuous one.
    let h = v * v / (2.0 * t.gravity_rise) + v * DT / 2.0;
    let flight = v / t.gravity_rise + (2.0 * h / t.gravity_fall).sqrt();
    assert!((top - h).abs() < h * 0.04, "apex {top} vs {h}");
    assert!((air - flight).abs() < 3.0 * DT, "air time {air} vs {flight}");
}

/// A full-crouch ollie on the flat under `t`: its apex (cm) and air time (s).
fn ollie_apex_and_air(t: &Tuning) -> (f32, f32) {
    let w = slope(0.0);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    let (press, release) = (Input { jump: true, ..Input::default() }, Input::default());
    for _ in 0..120 {
        b.step(&press, &w, t, DT);
    }
    b.step(&release, &w, t, DT);
    let (mut top, mut air) = (0f32, DT);
    while !b.grounded {
        top = top.max(b.pos.z);
        b.step(&release, &w, t, DT);
        air += DT;
        assert!(air < 10.0);
    }
    (top, air)
}

#[test]
fn tunings_gravity_reaches_the_flight_and_its_landing_search() {
    // Off: the game's step, constant for constant.
    let d = Tuning::default();
    assert_eq!(d.flight_step(), FlightStep::GAME);
    assert_eq!([d.gravity_rise, d.gravity_fall], Tuning::GAME_GRAVITY);
    // Half the gravity (the `low-gravity` mod's), composing with a finer step.
    let half = Tuning { gravity_rise: d.gravity_rise * 0.5, gravity_fall: d.gravity_fall * 0.5, ..d.clone() };
    let f = half.flight_step();
    assert!((f.rise * 2.0 - FlightStep::GAME.rise).abs() < 1e-5 && (f.fall * 2.0 - FlightStep::GAME.fall).abs() < 1e-5);
    let fine = Tuning { logic_rate: 120, ..half.clone() }.flight_step();
    assert!((fine.rise * 4.0 - FlightStep::GAME.rise).abs() < 1e-4 && (fine.fall * 4.0 - FlightStep::GAME.fall).abs() < 1e-4);
    // The same kick flies twice as high and twice as long (and the landing
    // search, stepping by the same step, finds the ground it comes down on).
    let ((top, air), (top2, air2)) = (ollie_apex_and_air(&d), ollie_apex_and_air(&half));
    assert!((top2 / top - 2.0).abs() < 0.08, "apex {top} → {top2}");
    assert!((air2 / air - 2.0).abs() < 0.08, "air {air} → {air2}");
}

#[test]
fn a_full_charge_at_speed_kicks_harder_and_an_early_ollie_loses_speed() {
    let w = slope(0.0);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.ground_time = 5.0;
    b.vel = b.heading * 1500.0;
    b.smooth.crouch.value = 1.0;
    assert!((b.ollie_kick_at(1.0, 1500.0) - 708.41425).abs() < 0.01);
    assert!((b.ollie_kick_at(1.0, 500.0) - (500.0 * 0.35714668 + 361.20312)).abs() < 0.01);
    assert_eq!(ollie_keep(0.3), 0.69398826);
    assert_eq!(ollie_keep(2.0), 1.0);
}

#[test]
fn flies_off_a_kicker_and_lands_below() {
    // A 30° ramp up to a lip 2 m high, then a drop to flat ground.
    let mut b = Builder::default();
    let ramp_len = 200.0 / 30f32.to_radians().tan();
    let p = [
        Vec3::new(-5000.0, -2000.0, 0.0),
        Vec3::new(0.0, -2000.0, 0.0),
        Vec3::new(0.0, 2000.0, 0.0),
        Vec3::new(-5000.0, 2000.0, 0.0),
        Vec3::new(ramp_len, -2000.0, 200.0),
        Vec3::new(ramp_len, 2000.0, 200.0),
    ];
    b.add_mesh(&p, None, [[0, 1, 2], [0, 2, 3], [1, 4, 5], [1, 5, 2]], 0, 0, 0);
    let floor = [Vec3::new(ramp_len, -2000.0, -300.0), Vec3::new(20_000.0, -2000.0, -300.0), Vec3::new(20_000.0, 2000.0, -300.0), Vec3::new(ramp_len, 2000.0, -300.0)];
    b.add_mesh(&floor, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    let w = b.build(1000.0);
    let t = Tuning::default();
    let mut b = Board::spawn(&w, Vec3::new(-3000.0, 0.0, 0.0), Vec3::X);
    b.vel = Vec3::X * 1500.0;
    let (mut launched_at, mut landed, mut fall_ticks, mut fall_ended) = (None, false, 0, false);
    b.smooth.crouch.value = 0.6;
    for _ in 0..600 {
        // Crouched up the ramp, the stick let go at the lip (held, it
        // would lead the crouch through the fall, `state_fall`).
        let tuck = if launched_at.is_some() { 0.0 } else { 0.6 };
        let ev = b.step(&Input { tuck, ..Input::default() }, &w, &t, DT);
        if ev.launched {
            launched_at = Some(b.pos);
        }
        // Off the lip without a jump: the fall state while the crouch
        // eases off at 3/s, then the air state.
        fall_ticks += usize::from(ev.falling);
        fall_ended |= ev.fall_ended;
        if ev.landed.is_some() {
            landed = true;
            break;
        }
    }
    assert!(fall_ended && (10..=40).contains(&fall_ticks), "{fall_ticks} ticks falling");
    let at = launched_at.expect("never left the ramp");
    assert!((at.x - ramp_len).abs() < 30.0, "launched at x = {}", at.x);
    assert!(landed && (b.pos.z + 300.0).abs() < 1.0, "landed at {:?}", b.pos);
    assert!(b.pos.x > ramp_len + 300.0, "the jump carried {} cm", b.pos.x - ramp_len);
}

#[test]
fn off_a_ledge_mid_press_is_the_air_not_the_fall() {
    let mut b = Builder::default();
    let top = [Vec3::new(-5000.0, -2000.0, 0.0), Vec3::new(1000.0, -2000.0, 0.0), Vec3::new(1000.0, 2000.0, 0.0), Vec3::new(-5000.0, 2000.0, 0.0)];
    b.add_mesh(&top, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    let floor = [Vec3::new(1000.0, -2000.0, -500.0), Vec3::new(20_000.0, -2000.0, -500.0), Vec3::new(20_000.0, 2000.0, -500.0), Vec3::new(1000.0, 2000.0, -500.0)];
    b.add_mesh(&floor, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    let w = b.build(1000.0);
    let t = Tuning::default();
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    (b.vel, b.press) = (Vec3::X * 1000.0, 1);
    let launched = (0..120).find(|_| b.step(&Input::default(), &w, &t, DT).launched);
    assert!(launched.is_some() && !b.grounded && !b.fall.falling, "{launched:?}");
}

#[test]
fn a_wall_stops_the_rider() {
    let mut b = Builder::default();
    let ground = [Vec3::new(-5000.0, -5000.0, 0.0), Vec3::new(5000.0, -5000.0, 0.0), Vec3::new(5000.0, 5000.0, 0.0), Vec3::new(-5000.0, 5000.0, 0.0)];
    b.add_mesh(&ground, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    let wall = [Vec3::new(1000.0, -5000.0, -100.0), Vec3::new(1000.0, 5000.0, -100.0), Vec3::new(1000.0, 5000.0, 1000.0), Vec3::new(1000.0, -5000.0, 1000.0)];
    b.add_mesh(&wall, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
    let w = b.build(1000.0);
    let t = Tuning::default();
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1000.0;
    let mut hit = false;
    for _ in 0..180 {
        hit |= b.step(&Input::default(), &w, &t, DT).wall.is_some();
    }
    assert!(hit, "no wall event");
    assert!(b.pos.x <= 1000.0 - t.body_radius + 1.0, "went through: x = {}", b.pos.x);
    assert!(b.vel.x <= 1.0, "still pushing into the wall: {}", b.vel.x);
}

#[test]
fn boost_lifts_the_ground_cap() {
    // Measured: boosting, the speed rose to 2,763–2,768 cm/s and held.
    let t = Tuning::default();
    let w = slope(30.0);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.boosts.boost = boost_strength(1.0);
    let boost = Input { boost: true, ..Input::default() };
    for _ in 0..60 * 10 {
        b.step(&boost, &w, &t, DT);
    }
    let lifted = surface::cap_target(surface::surface(0), 0.0, 3, Stats::default().speed());
    assert!((lifted - 2763.0).abs() < 1.0, "{lifted}");
    assert!((0.0..10.0).contains(&(b.speed() - lifted)), "boosting: {}", b.speed());
    b.boosts.boost = 0.0;
    for _ in 0..60 * 3 {
        b.step(&Input::default(), &w, &t, DT);
    }
    assert!(b.speed() < surface::cap_target(surface::surface(0), 0.0, 0, Stats::default().speed()) + 20.0, "after letting go: {}", b.speed());
}

#[test]
fn carving_turns_the_velocity_with_the_board() {
    let w = slope(10.0);
    let t = Tuning::default();
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = b.heading * 1500.0;
    let right = Input { steer: 1.0, ..Input::default() };
    for _ in 0..30 {
        b.step(&right, &w, &t, DT);
    }
    // Turning right on a slope facing +X swings the nose towards −Y.
    assert!(b.heading.y < -0.2, "heading {:?}", b.heading);
    let lag = b.vel.normalize().angle_between(b.heading);
    assert!(lag < 0.35, "velocity trails the board by {lag} rad");
    assert!(b.speed() > 1150.0, "carving lost too much: {}", b.speed());
}

#[test]
fn a_full_lock_carve_matches_the_measured_turn() {
    // Measured: ~2.1 rad/s at 20–22 m/s, the board ~11° inside the travel.
    let (w, t) = (slope(0.0), Tuning::default());
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = b.heading * 2100.0;
    let right = Input { steer: 1.0, ..Input::default() };
    for _ in 0..30 {
        b.step(&right, &w, &t, DT);
    }
    let (before, speed) = (b.vel.normalize(), b.speed());
    for _ in 0..30 {
        b.step(&right, &w, &t, DT);
    }
    let rate = before.angle_between(b.vel.normalize()) / 0.5;
    assert!(b.vel.cross(before).z > 0.0, "turned left");
    assert!((1.6..2.6).contains(&rate), "{rate} rad/s at {speed} cm/s");
    let inside = b.vel.normalize().angle_between(b.heading).to_degrees();
    assert!((6.0..16.0).contains(&inside), "board {inside}° inside the travel");
}

/// Flat ground with a 20 m rail along +X, 50 cm up, dropping `drop` cm
/// over its length.
fn railed(drop: f32) -> CollisionWorld {
    use crate::rail::{Rail, Rails};
    let mut w = slope(0.0);
    w.rails = Rails::new(vec![Rail::new("rail".into(), 0, vec![Vec3::new(0.0, 0.0, 50.0), Vec3::new(2000.0, 0.0, 50.0 - drop)])]);
    w
}

/// A board falling on to the rail's start from 1 m up at `vel`.
fn drop_on(w: &CollisionWorld, vel: Vec3) -> (Board, Events) {
    drop_facing(w, vel, Vec3::X)
}

fn drop_facing(w: &CollisionWorld, vel: Vec3, heading: Vec3) -> (Board, Events) {
    let mut b = Board::spawn(w, Vec3::new(-50.0, 0.0, 150.0), heading);
    b.grounded = false;
    b.pos = Vec3::new(100.0, 0.0, 150.0) - vel * 0.25;
    b.vel = vel;
    let t = Tuning::default();
    let mut caught = Events::default();
    for _ in 0..60 {
        let ev = b.step(&Input::default(), w, &t, DT);
        if b.rail.is_some() {
            caught = ev;
            break;
        }
    }
    (b, caught)
}

#[test]
fn finish_replaces_an_airborne_press_before_air_controls() {
    let w = crate::collide::Builder::default().build(2000.0);
    let mut b = Board::spawn(&w, Vec3::Z * 1000.0, Vec3::X);
    b.grounded = false;
    b.press = 1;
    b.finished = true;
    b.vel = Vec3::X * 1000.0;
    let ev = b.step(&Input { jump: true, steer: 1.0, ..Input::default() }, &w, &Tuning::default(), DT);
    assert!(ev.finishing && !ev.jumped && !ev.launched);
    assert!(b.finish.is_some() && !b.grounded && !b.fall.falling && !b.states.crouch_air);
    assert_eq!(b.press, 0);
}

#[test]
fn rail_finish_keeps_physics_and_aims_without_an_ollie() {
    let (w, t) = (railed(400.0), Tuning::default());
    for press in [0, 1] {
        let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
        b.vel = b.rail.unwrap().dir * 1000.0;
        b.press = press;
        b.states.jump_held = press == 0;
        b.finished = true;
        b.smooth.balance.aim(0.5, 0.1);
        b.smooth.crouch.aim(1.0, 0.1);
        b.smooth.grind_lean.aim(0.5, 0.1);
        let ev = b.step(&Input::default(), &w, &t, DT);
        assert!(ev.finishing && !ev.jumped && b.rail.is_some());
        assert_eq!((b.smooth.balance.target, b.smooth.crouch.target, b.smooth.grind_lean.target), (0.5, 1.0, 0.5));
        let mut tricks = crate::trick::Tricks::default();
        tricks.rail = Some(crate::trick::RailPiece::default());
        tricks.finish();
        tricks.step(&mut b, &ev, &crate::trick::TrickInput::default(), DT, &mut crate::rand::Rand::default());
        assert!(tricks.rail.is_none());
        assert_eq!(tricks.score, 0);
        let ev = b.step(&Input { jump: true, steer: -1.0, ..Input::default() }, &w, &t, DT);
        assert!(!ev.jumped && b.rail.is_some());
        assert_eq!((b.smooth.balance.target, b.smooth.crouch.target, b.smooth.grind_lean.target), (0.5, 1.0, 0.5));
        assert!(b.finish.is_some_and(|f| f.phase == 0 && !f.braking));
        b.pos.x = 3000.0;
        b.step(&Input::default(), &w, &t, DT);
        assert!(b.rail.is_none() && b.finish.is_some() && !b.grounded);
        assert!(b.rails.off.is_none() && !b.states.crouch_air && !b.fall.falling);
        b.step(&Input::default(), &w, &t, DT);
        assert!(b.finish.is_some() && !b.states.crouch_air && !b.fall.falling);
    }
}

#[test]
fn ordinary_grinding_does_not_check_the_finish() {
    let (w, t) = (railed(400.0), Tuning::default());
    let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
    b.finished = true;
    assert!(!b.step(&Input::default(), &w, &t, DT).finishing);
    assert!(b.finish.is_none() && b.rail.is_some());
}

#[test]
fn grinds_a_rail_and_leaves_at_its_end() {
    let (w, t) = (railed(400.0), Tuning::default());
    let (mut b, ev) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
    assert!(b.rail.is_some() && b.grounded && ev.landed.is_some(), "not caught: {b:?}");
    let speed = b.speed();
    let mut left = None;
    for k in 0..600 {
        let ev = b.step(&Input::default(), &w, &t, DT);
        if b.rail.is_none() {
            left = Some((k, ev));
            break;
        }
        assert!(b.pos.y.abs() < 2.5, "off the rail: {:?}", b.pos);
    }
    let (_, ev) = left.expect("never left the rail");
    assert!(ev.launched && !b.grounded && b.pos.x > 2000.0, "{ev:?} {:?}", b.pos);
    // Downhill at 11.5°, the slope pull outweighs the friction.
    assert!(b.speed() > speed, "{} -> {}", speed, b.speed());
}

#[test]
fn ollies_off_a_rail() {
    let (w, t) = (railed(0.0), Tuning::default());
    let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
    assert!(b.rail.is_some());
    // Last on the snow long before (a rail's catch isn't a touchdown,
    // so the ollie's keep counts from the snow).
    b.ground_mode.touched = b.ticks - 100;
    b.step(&Input { jump: true, ..Input::default() }, &w, &t, DT);
    let ev = b.step(&Input::default(), &w, &t, DT);
    assert!(ev.jumped && b.rail.is_none() && b.vel.z > 300.0, "{ev:?} {:?}", b.vel);
    // It doesn't catch the same rail again on the way down.
    for _ in 0..30 {
        b.step(&Input::default(), &w, &t, DT);
        assert!(b.rail.is_none());
    }
}

#[test]
fn the_board_across_a_rail_slides_it() {
    let w = railed(0.0);
    let (b, _) = drop_facing(&w, Vec3::new(1000.0, 0.0, -200.0), Vec3::Y);
    let g = b.rail.expect("not caught");
    assert!(g.stance >= 3, "{g:?}");
    // The frame faces along the rail, the model across it.
    assert!(b.frame_forward().dot(g.dir).abs() > 0.99, "{:?} {:?}", b.frame_forward(), g.dir);
    assert!(b.model_forward().dot(g.dir).abs() < 0.1, "{:?} {:?}", b.model_forward(), g.dir);
    // Along it: nose first.
    let (b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
    assert_eq!(b.rail.map(|g| g.stance), Some(1));
    // Crossing it, the speed along it is the least the game allows.
    let (b, _) = drop_on(&w, Vec3::new(0.0, 1000.0, -200.0));
    assert!(b.rail.is_some() && (b.speed() - 555.55554).abs() < 60.0, "{b:?}");
}

#[test]
fn the_catch_anim_plays_at_the_rate_it_started_at() {
    assert_eq!(crate::fpu::mul(25.0, crate::anim::FRAME_TIME), CATCH_TIME);
    let w = railed(0.0);
    let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
    assert!(b.rail.is_some() && b.anim.catch_anim == Some((0.0, 1.0)), "{:?}", b.anim.catch_anim);
    // At 1, summed as the EE sums 1/60: it plays out on its 51st step.
    let mut steps = 0;
    while b.anim.catch_anim.is_some() {
        b.catch_advance(DT, false);
        steps += 1;
    }
    assert_eq!(steps, 51);
    // Started at a spin's rate, it plays faster; a spin taking layer 2
    // ends it at once.
    b.anim.catch_anim = Some((0.0, 1.5));
    for _ in 0..34 {
        b.catch_advance(DT, false);
    }
    assert!(b.anim.catch_anim.is_none());
    b.anim.catch_anim = Some((0.0, 1.0));
    b.catch_advance(DT, true);
    assert!(b.anim.catch_anim.is_none());
}

#[test]
fn the_balance_holds_the_board_on_and_the_stick_pushes_it_off() {
    let (w, t) = (railed(0.0), Tuning::default());
    let (mut b, _) = drop_on(&w, Vec3::new(1000.0, 0.0, -200.0));
    b.vel = Vec3::X * 300.0;
    for _ in 0..240 {
        b.step(&Input::default(), &w, &t, DT);
    }
    assert!(b.rail.is_some(), "fell off untouched: {b:?}");
    let mut off = None;
    for k in 0..240 {
        b.step(&Input { steer: 1.0, ..Input::default() }, &w, &t, DT);
        if b.rail.is_none() {
            off = Some(k);
            break;
        }
    }
    assert!(off.is_some(), "held on: {b:?}");
}

#[test]
fn rides_on_to_a_rail_rising_out_of_the_snow() {
    use crate::rail::{Rail, Rails};
    let t = Tuning::default();
    let mut w = slope(0.0);
    // Flush with the snow at x = 500, 2 m up 10 m further on.
    w.rails = Rails::new(vec![Rail::new("rail".into(), 0, vec![Vec3::new(500.0, 0.0, -5.0), Vec3::new(1500.0, 0.0, 200.0)])]);
    let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
    b.vel = Vec3::X * 1500.0;
    for _ in 0..30 {
        b.step(&Input::default(), &w, &t, DT);
    }
    assert!(b.rail.is_some(), "rode past it: {b:?}");
    // Beside it, the board rides by.
    let mut b = Board::spawn(&w, Vec3::new(0.0, 150.0, 0.0), Vec3::X);
    b.vel = Vec3::X * 1500.0;
    for _ in 0..30 {
        b.step(&Input::default(), &w, &t, DT);
        assert!(b.rail.is_none());
    }
}

/// The lost board bouncing off an instance's part tells its object
/// (`lost_board_collide`'s `+0x15C`): the bounce's change of velocity
/// × 60 × −0.05; stopping dead, its velocity × 60 × 0.05.
#[test]
fn the_lost_board_tells_what_it_hits() {
    use crate::collide::{HULL, Source};
    use crate::object::{ObjectPush, Pushed};
    let deck = (8, 40);
    let source = Source { instance: deck, part: 1, block: None };
    let mut b = Builder::default();
    b.source(source, glam::Mat4::IDENTITY);
    let h = 1000.0;
    b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, HULL);
    let w = b.build(500.0);
    let mut board = Board::spawn(&w, Vec3::new(0.0, 0.0, 300.0), Vec3::X);
    let mut rand = crate::rand::Rand::default();
    board.lost_board = Some(LostBoard { pos: Vec3::new(0.0, 0.0, 10.0), rot: Quat::IDENTITY, vel: Vec3::new(0.0, 0.0, -600.0), spin: Vec3::ZERO });
    board.lost_board_collide(&w, &mut rand);
    let push = board.outbox.pushes.last().copied();
    assert!(matches!(push, Some(ObjectPush { on: Pushed::Part(s), .. }) if s == source), "{push:?}");
    let force = push.unwrap().force;
    assert!((force - Vec3::new(0.0, 0.0, -2700.0)).length() < 0.1, "{force}");
    board.outbox.pushes.clear();
    board.lost_board = Some(LostBoard { pos: Vec3::new(0.0, 0.0, 10.0), rot: Quat::IDENTITY, vel: Vec3::new(100.0, 0.0, -100.0), spin: Vec3::ZERO });
    board.lost_board_collide(&w, &mut rand);
    assert_eq!(board.outbox.pushes.len(), 1);
    assert!((board.outbox.pushes[0].force - Vec3::new(300.0, 0.0, -300.0)).length() < 0.1, "{:?}", board.outbox.pushes[0]);
    assert_eq!(board.lost_board.map(|l| l.vel), Some(Vec3::ZERO));
}

/// A wall at x = 20 facing −x, and a rider on a rail at the origin
/// whose sphere tree (in the world: the root at the origin) has its lower spine (25 cm) 70 cm up at x = 0, 5 cm into it;
/// its head (20 cm) 110 cm up, 10 cm back; its left bicep (15 cm)
/// `bicep` from the root.
fn rail_wall(bicep: Vec3) -> (CollisionWorld, Board) {
    let mut b = Builder::default();
    b.add_mesh(&[Vec3::new(20.0, -500.0, -500.0), Vec3::new(20.0, 500.0, -500.0), Vec3::new(20.0, 0.0, 1000.0)], None, [[0, 2, 1]], 0, 0, 0);
    let w = b.build(500.0);
    let mut board = Board::fresh(Vec3::ZERO, Vec3::Y);
    let mut body = [Vec3::new(-30.0, 0.0, 60.0); 10];
    (body[0], body[1], body[2]) = (Vec3::new(0.0, 0.0, 70.0), Vec3::new(-10.0, 0.0, 110.0), bicep);
    board.posed.tree = Some(body);
    (board.human, board.rails.normal, board.rails.post) = (true, Vec3::Z, Some(Vec3::Y));
    board.rails.stuck = (Vec3::new(0.0, 500.0, 0.0), 0.0);
    (w, board)
}

/// `rail_body_collide` (`0x13C140`): the lower spine 5 cm into a wall
/// moves the rider out 5.5 cm; at 300 cm/s into it the velocity gains
/// −x × (300 + 150) and the hit's speed for the crash rules is the
/// bounce's 150; the wall counted. Leaving it, the push alone.
#[test]
fn the_rail_body_pushes_out_and_bounces_off_walls() {
    let (w, mut board) = rail_wall(Vec3::new(-30.0, 0.0, 90.0));
    board.vel = Vec3::new(300.0, 50.0, 0.0);
    let hit = board.rail_body_collide(&w).expect("a hit");
    assert!((board.pos - Vec3::new(-5.5, 0.0, 0.0)).length() < 1e-3, "{}", board.pos);
    assert!((board.vel - Vec3::new(-150.0, 50.0, 0.0)).length() < 1e-2, "{}", board.vel);
    assert!((hit.wall.unwrap() - 150.0).abs() < 1e-3 && hit.wall_normal == Vec3::NEG_X, "{hit:?}");
    assert!((hit.wall_point.x - 20.0).abs() < 1e-3);
    assert_eq!((board.contacts.wall_count, board.contacts.last_wall), (1.0, Vec3::NEG_X));
    // The box the near set is gathered in moves with the root.
    let (w, mut board) = rail_wall(Vec3::new(-30.0, 0.0, 90.0));
    board.mark_bounds();
    let lo = board.contacts.bounds.0;
    board.vel = Vec3::new(-300.0, 0.0, 0.0);
    assert!(board.rail_body_collide(&w).is_none());
    assert!((board.pos.x + 5.5).abs() < 1e-3 && board.vel == Vec3::new(-300.0, 0.0, 0.0));
    assert!((board.contacts.bounds.0 - (lo + Vec3::new(-5.5, 0.0, 0.0))).length() < 1e-3);
    // Barely moving, the bounce's least, 27.8 cm/s.
    let (w, mut board) = rail_wall(Vec3::new(-30.0, 0.0, 90.0));
    board.vel = Vec3::new(10.0, 0.0, 0.0);
    let hit = board.rail_body_collide(&w).unwrap();
    assert!((hit.wall.unwrap() - 27.777_779).abs() < 1e-4 && (board.vel.x + 27.777_779).abs() < 1e-3, "{hit:?} {}", board.vel);
}

/// Only the lower spine and the head meet the world (mask 3): a bicep
/// in the wall with both clear is nothing; nor is a wall leaning right
/// over the ground's normal (a ceiling, · it < −0.9999), nor anything
/// in a reset, or without a pose. A wall leaning over is taken square
/// to the ground's normal.
#[test]
fn the_rail_body_meets_walls_with_its_spine_and_head() {
    let (w, mut board) = rail_wall(Vec3::new(10.0, 0.0, 90.0));
    board.posed.tree.as_mut().unwrap()[0].x = -10.0;
    board.vel = Vec3::X * 300.0;
    assert!(board.rail_body_collide(&w).is_none());
    assert_eq!((board.pos, board.vel), (Vec3::ZERO, Vec3::X * 300.0));
    let (w, mut board) = rail_wall(Vec3::ZERO);
    board.rails.normal = Vec3::X;
    assert!(board.rail_body_collide(&w).is_none());
    assert_eq!(board.pos, Vec3::ZERO);
    let (w, mut board) = rail_wall(Vec3::ZERO);
    board.reset = Some(Reset { kind: 2, progress: 0.0 });
    assert!(board.rail_body_collide(&w).is_none());
    let (w, mut board) = rail_wall(Vec3::ZERO);
    board.posed.tree = None;
    assert!(board.rail_body_collide(&w).is_none());
    // The ground's normal leaning toward +x: the wall's −x normal is
    // flattened against it.
    let (w, mut board) = rail_wall(Vec3::ZERO);
    let g = Vec3::new(0.5, 0.0, 1.0).normalize();
    board.rails.normal = g;
    board.vel = Vec3::X * 300.0;
    let hit = board.rail_body_collide(&w).unwrap();
    let n = (Vec3::NEG_X - g * g.dot(Vec3::NEG_X)).normalize();
    assert!((hit.wall_normal - n).length() < 1e-5 && hit.wall_normal.dot(g).abs() < 1e-5, "{hit:?}");
    assert!((board.pos - n * 5.5).length() < 1e-3, "{}", board.pos);
}

/// Held within 2 cm of the last hit's root, the rail body's stuck time
/// grows by 1/60 a hit; past 0.5 s the velocity becomes the forward at
/// 1,111.1 cm/s, along the wall (and off it by the bounce's least), or
/// straight on when the forward points into the wall.
#[test]
fn a_rider_stuck_on_a_rail_wall_is_sent_along_it() {
    let run = |heading: Vec3, hits: usize| {
        let (w, mut board) = rail_wall(Vec3::ZERO);
        board.heading = heading;
        for _ in 0..hits {
            (board.pos, board.vel) = (Vec3::ZERO, Vec3::new(30.0, 0.0, 0.0));
            board.rail_body_collide(&w);
        }
        (board.vel, board.rails.stuck)
    };
    // The first hit, far from the kept root, starts the time at 0.
    let (vel, stuck) = run(Vec3::Y, 1);
    assert_eq!(stuck, (Vec3::new(-5.5, 0.0, 0.0), 0.0));
    assert!((vel.x + 27.777_779).abs() < 1e-3, "{vel}");
    let (vel, stuck) = run(Vec3::Y, 30);
    assert!((stuck.1 - 29.0 / 60.0).abs() < 1e-5 && vel.y == 0.0, "{stuck:?} {vel}");
    let (vel, stuck) = run(Vec3::new(1.0, 1.0, 0.0).normalize(), 32);
    assert!(stuck.1 > 0.5);
    assert!((vel - Vec3::new(-27.777_779, 1_111.111_1, 0.0)).length() < 1e-2, "{vel}");
    // Facing into the wall: on into it, and thrown back by half again.
    let (vel, _) = run(Vec3::new(1.0, 0.01, 0.0).normalize(), 32);
    assert!((vel.x + 555.555_54).abs() < 1.0, "{vel}");
}

/// Leaving a rail, mode 1's entry comes at the post-step's end, after
/// its contacts and before the cap: the landing's search starts from
/// the speed the cap then takes away.
#[test]
fn leaving_a_rail_starts_the_search_before_the_cap() {
    let mut board = Board::fresh(Vec3::ZERO, Vec3::X);
    (board.rails.post, board.boosts.cap, board.vel) = (Some(Vec3::X), 1000.0, Vec3::new(1200.0, 0.0, 0.0));
    board.post_step();
    assert_eq!(board.landing.predictor.vel, Vec3::new(1200.0, 0.0, 0.0));
    // Held to the cap in the game's arithmetic (the VU0's length, `div.s`).
    let v = Vec3::new(1200.0, 0.0, 0.0);
    assert_eq!(board.vel, crate::fpu::scale3(v, crate::fpu::fdiv(1000.0, crate::fpu::vlen(v))));
    assert_eq!(board.post_mode(), crate::board::Mode::Rail);
}
