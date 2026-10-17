//! The rider against the instances' untagged parts (`docs/code/scripts.md`,
//! *Contact*; `docs/code/crash.md`, *Solid objects*). The world's queries
//! never meet these parts (the ground, the body's walls: tagged parts only,
//! [`crate::collide::OBJECT`]); after each step the rider's sphere tree does
//! (`rider_instance_contact`, `0x105398`), one hit is taken
//! (`rider_instance_query`, `0x104E70`), a touch part fires its instance's
//! event 2 and a solid one pushes the rider out (`rider_instance_push`,
//! `0x1057B8`); then any hit on an instance without flag 0x2000 asks the
//! sound for its impact (`0x295DB0`, [`Events::impact`]). Not resetting
//! (state 9).

use glam::Vec3;

use crate::board::{Board, Events, Tuning};
use crate::collide::{CollisionWorld, Contact, Source, TOUCH, TRIGGER};
use crate::rand::Rand;

/// The anim categories (layer 2) of the plain air anims, in which a rider
/// coming down on an object lands on it: the takeoffs and the idle (9, 2),
/// the landing approach (11) and 1.
const LANDING_CATEGORIES: [u8; 4] = [9, 2, 11, 1];

/// A force told to a world object (its vtable's `+0x15C`, with the hit
/// and the force): the scripts take it after the riders' step
/// (`ssx3_race::scripted::Scripts::push_objects`). Of the classes in a race
/// only the AnimTeeter's does anything (`teeter_push`, `0x342000`: a torque
/// on its animation, for a force over 100); the wrappers ask their motion
/// modifier's `+0xCC`, which every modifier answers with none
/// (`0x352AE8`, `0x3606B8`), and the rest are stubs.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ObjectPush {
    pub on: Pushed,
    /// The hit's point.
    pub point: Vec3,
    pub force: Vec3,
}

/// What a push names: a rail a RailModifier made (its hit's instance and
/// model object, [`crate::rail::Rails::owner`]) or an instance's part.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Pushed {
    Rail(usize),
    Part(Source),
}

/// What the contact did.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Push {
    /// No solid part touched.
    None,
    /// A part without mass: only a bump (`rider_bump`).
    Bumped,
    /// Pushed out, the speed into it turned into a bounce; a wall hit
    /// (`rider_hit_wall`: the wall count, a crash by the hit) reported in
    /// the events.
    Pushed,
    /// Come down on top in the air: bounced up off it (anim 0x10C), the jump
    /// landed at this speed (cm/s) and a new one started.
    Landed(f32),
}

/// The rider's sphere tree: the body's spheres from the last pose (all ten,
/// the mask full outside the body's own collisions), or the port's one
/// sphere without a pose; and the tree's bound.
pub fn spheres(board: &Board, t: &Tuning) -> (Vec<(Vec3, f32)>, (Vec3, f32)) {
    match board.tree_now() {
        Some(tree) => {
            let spheres: Vec<_> = tree.iter().zip(crate::pose::SPHERES).map(|(c, (_, r))| (*c, r)).collect();
            let bound = (spheres[0].0, crate::fpu::mul(crate::pose::BOUND, board.size()));
            (spheres, bound)
        }
        None => {
            let c = board.pos + board.normal * t.body_height;
            (vec![(c, t.body_radius)], (c, t.body_radius))
        }
    }
}

/// `rider_instance_query`: of the hits (`centre` the tree's), a solid part
/// with a mass wins over the rest; then one whose normal faces the centre
/// ((point − centre) · n < 0); then the depth nearest the query's own
/// value, −1 (`0x32F118` with 1 clears the query's `+0x00`), so the
/// shallowest, by `sub.s`; ties to the lower instance id. With more than one hit its normal becomes the mean
/// direction of the hits on solid parts with a mass. Last the hit's object
/// is asked its motion at the point (its `+0x154`, into the hit's `+0x20`:
/// [`Contact::vel`]).
pub fn pick(world: &CollisionWorld, hits: &[Contact], centre: Vec3) -> Option<(Source, Contact)> {
    let weighty = |c: &Contact| world.flags(c.tri) & TRIGGER == 0 && world.source(c.tri).is_some_and(|s| world.body(s).mass != 0.0);
    let facing = |c: &Contact| crate::fpu::dot3(crate::fpu::sub3(c.point, centre), c.normal) < 0.0;
    // How far the depth lies from the query's value (`sub.s`, `abs.s`):
    // −1, the query made with 1, which clears its `+0x00` (`0x32F118`:
    // `sltiu`), so `0x32F388` answers −1 and the shallowest is nearest.
    let far = |c: &Contact| crate::fpu::fsub(c.depth, -1.0).abs();
    let first = hits.first()?;
    let (mut best, mut best_weighty, mut best_facing) = (0, weighty(first), facing(first));
    for (i, h) in hits.iter().enumerate().skip(1) {
        let w = weighty(h);
        if w != best_weighty {
            // The game leaves its facing flag as it was when a weighty hit
            // takes over.
            if w {
                (best, best_weighty) = (i, true);
            }
            continue;
        }
        let f = facing(h);
        if f != best_facing {
            if f {
                (best, best_facing) = (i, true);
            }
            continue;
        }
        let b = &hits[best];
        let id = |c: &Contact| world.source(c.tri).map(|s| s.instance);
        let (dh, db) = (far(h), far(b));
        if dh < db || (dh == db && id(h) < id(b)) {
            best = i;
        }
    }
    let mut chosen = hits[best];
    if hits.len() > 1 {
        // Summed by `vadd` in the hits' order from the zero vector, over
        // its length by `vsqrt`, `vdiv` (`0x105250`–`0x10531C`).
        let sum = hits.iter().filter(|c| weighty(c)).fold(Vec3::ZERO, |s, c| crate::fpu::add3(s, c.normal));
        let len = crate::fpu::vlen(sum);
        if 0.001 < len {
            chosen.normal = crate::fpu::scale3(sum, crate::fpu::vrecip(len));
        }
    }
    chosen.vel = world.motion(chosen.tri, chosen.copy, chosen.point);
    Some((world.source(chosen.tri)?, chosen))
}

/// The rail post-step's sphere mask for the instance contact
/// (`rail_post_step`, `0x13BFA8`: the tree's `+0x28`): 0x16 (the head and
/// both biceps), or in an Uber grind (state 0xC) by its button (its
/// object's `+0x394`) from the table at `0x457E30`.
pub fn rail_contact_mask(uber_button: Option<usize>) -> u16 {
    const UBER: [u16; 4] = [0x141, 0x16, 0x2, 0x2];
    uber_button.and_then(|k| UBER.get(k).copied()).unwrap_or(0x16)
}

/// `rider_instance_contact` after a step: the touch it found, if its part
/// fires touches (the scripts' event 2), and what the push did; the part
/// taken, after the push, in [`Events::impact`] when its instance lacks
/// flag 0x2000 (whatever the part's own flags). On the
/// ground the contact's normal is taken square to the ground's (the ground
/// itself if nothing is left). After the rail step (`Rails::post`),
/// the query has only the spheres of `rail_mask` ([`rail_contact_mask`];
/// the bound stays the tree's) and the normal is the rail step's direction,
/// turned to the side the hit's lies (`0x105398` with no up given, in
/// physics mode 4). `drawn_up` is the drawn rider's up (the
/// model matrix's, `+0x180`, the air rotation included) and `category` the
/// layer-2 anim's.
#[allow(clippy::too_many_arguments)]
pub fn contact(board: &mut Board, world: &CollisionWorld, t: &Tuning, drawn_up: Vec3, category: u8, rail_mask: u16, ev: &mut Events, rand: &mut Rand) -> (Option<(Source, ssx3_script::world::Touch)>, Push) {
    if board.reset.is_some() {
        return (None, Push::None);
    }
    // A rail it can't catch first (`rider_rail_obstacle`).
    board.rail_obstacle(world, ev, rand);
    let (mut spheres, bound) = spheres(board, t);
    if board.rails.post.is_some() && board.posed.body.is_some() {
        spheres = spheres.into_iter().enumerate().filter(|(k, _)| rail_mask >> k & 1 != 0).map(|(_, s)| s).collect();
    }
    let mut hits = Vec::new();
    world.near_instance_hits(&board.contacts.near, &spheres, bound, &mut hits);
    // The instances hit, kept for the rider's interface (`Rider+0x5B8`).
    board.contacts.hit_instances = hits.iter().filter_map(|c| world.source(c.tri).map(|s| s.instance)).collect();
    board.contacts.hit_instances.sort_unstable();
    board.contacts.hit_instances.dedup();
    let Some((source, mut c)) = pick(world, &hits, bound.0) else { return (None, Push::None) };
    // In the game's arithmetic (`0x105420`–`0x105578`): the part along
    // the ground's normal (`+0x370`) taken away, over its length (`vsqrt`,
    // `vdiv`; the normal itself under 0.001); on the rail the rail step's
    // direction, or its negation (`vmulx` by −1) unless n · d > 0.
    {
        use crate::fpu::{dot3, scale3, sub3, vlen, vrecip};
        if board.on_ground() {
            let g = board.normal;
            let flat = sub3(c.normal, scale3(g, dot3(c.normal, g)));
            let l = vlen(flat);
            c.normal = if l < 0.001 { g } else { scale3(flat, vrecip(l)) };
        } else if let Some(d) = board.rails.post {
            c.normal = if 0.0 < dot3(c.normal, d) { d } else { scale3(d, -1.0) };
        }
    }
    let flags = world.flags(c.tri);
    // A touch keeps the hit for the next step as it is now, before the
    // push: its point, the rider's travel, the normal and the speed into it
    // (`Rider+0x9E0`…`+0xA90`).
    let touch = (flags & TOUCH != 0).then(|| (source, touch_record(board, &c)));
    let body = world.body(source);
    let pushed = if flags & TRIGGER != 0 {
        Push::None
    } else {
        let moving = world.is_rolling(source.instance);
        push(board, body, moving, &c, drawn_up, category, ev, rand)
    };
    if !body.quiet {
        ev.impact = Some(Impact { source, at: board.pos, speed: board.vel.length() });
    }
    (touch, pushed)
}

/// An impact for the sound (`0x295DB0(sound, rider, instance, part)`): the
/// part, and the rider's place and speed after the push (its movement
/// object's `+0x2C` and `+0x14`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Impact {
    pub source: Source,
    pub at: Vec3,
    pub speed: f32,
}

/// `rider_instance_push`: the closing speed c is n · (the object's velocity
/// at the hit, [`Contact::vel`], − the rider's), 0 when parting. Against a
/// part that doesn't move, out by 1.1 × the depth along n; c becomes a
/// change Δv = c + clamp(e × c, 55.56, 1,388.9) along n; on the ground the
/// rider turns off it (`rider_wall_turn`). Against one that moves
/// (`moving`, a kicked crash bag), no push out, and with q = 1/(100 / its
/// mass + 1), Δv = √max(0, (c q)² − (1 − e) q) − c q. In the air below
/// 833.3 cm/s the object count grows by (2.5 − d) × max(n.z, 0.2), d the
/// drawn up · n. Then, coming down on it in the air in a plain air anim
/// with d > 0.3, it lands on it: the velocity relative to the object's,
/// with n × c added, keeps its direction at (its length + 555.6)/2 (over
/// at least 27.78), plus n × max(Δv − c, 277.8) (the object's velocity
/// isn't added back). Otherwise the velocity gains n × Δv and it's a wall
/// hit (`rider_hit_wall`).
#[allow(clippy::too_many_arguments)]
fn push(board: &mut Board, body: crate::collide::Body, moving: bool, c: &Contact, drawn_up: Vec3, category: u8, ev: &mut Events, rand: &mut Rand) -> Push {
    // In the game's arithmetic (`0x1057B8`): the dots the VU0's, the
    // response's terms by `mul.s`/`add.s`/`sub.s`/`div.s`/`sqrt.s`.
    use crate::fpu::{add3, dot3, fadd, fdiv, fsqrt, fsub, mul, scale3, sub3, vlen};
    let n = c.normal;
    let closing = dot3(n, sub3(c.vel, board.vel)).max(0.0);
    if body.mass == 0.0 {
        crate::rivals::bump(board, n, closing, rand);
        return Push::Bumped;
    }
    let e = if 0.0 <= body.bounce { body.bounce.min(1.0) } else { 0.0 };
    let dv = if moving {
        let q = fdiv(1.0, fadd(fdiv(100.0, body.mass), 1.0));
        let cq = mul(closing, q);
        fsub(fsqrt(fsub(mul(cq, cq), mul(fsub(1.0, e), q)).max(0.0)), cq)
    } else {
        board.rider_move(scale3(n, mul(c.depth, 1.1)));
        if board.physics_mode() == crate::board::Mode::Ground {
            board.wall_turn(n);
        } else {
            // `rider_sync_frame` after the push either way (`0x10599C`).
            board.sync_frame(board.frame_quat());
        }
        let b = mul(e, closing);
        fadd(closing, if 55.555_557 <= b { b.min(1_388.888_9) } else { 55.555_557 })
    };
    let d = dot3(drawn_up, n);
    // In mode 1 (the rail's post-step keeps mode 4 the tick it lets go).
    let airborne = board.post_mode() == crate::board::Mode::Air;
    // The tumble's own in-air flag (the machine's `+0x30`), not the crash
    // state's phase.
    let tumbling_in_air = board.crash.is_some() && !board.grounded;
    if (airborne || tumbling_in_air) && vlen(board.vel) < 833.333_4 {
        board.contacts.object_count = fadd(board.contacts.object_count, mul(fsub(2.5, d), if 0.2 <= n.z { n.z } else { 0.2 }));
    }
    if airborne && LANDING_CATEGORIES.contains(&category) && 0.3 < d {
        let w = add3(sub3(board.vel, c.vel), scale3(n, closing));
        let len = vlen(w);
        let up = fsub(dv, closing);
        let up = if 277.777_77 < up { up } else { 277.777_77 };
        let k = mul(fadd(len, 555.555_54), 0.5);
        let k = if len <= 27.777_779 { fdiv(k, 27.777_779) } else { fdiv(k, len) };
        board.vel = add3(scale3(w, k), scale3(n, up));
        board.predict();
        // The landing's tricks ask a puff of that speed at the hit
        // (`rider_land_tricks(len, …, hit)`; `crate::trick` decides whether
        // they run).
        ev.object_puff = Some(crate::board::PuffAsk { strength: len, place: c.point, normal: n });
        return Push::Landed(len);
    }
    board.vel = add3(board.vel, scale3(n, dv));
    // `rider_hit_wall`: the wall count, then the crash rules by the speed
    // into it (`Events::wall`); in the air the landing predictor restarts.
    board.contacts.wall_count += 1.0 - n.dot(board.contacts.last_wall).max(0.0);
    board.contacts.last_wall = n;
    // Mode 2's hit is a state flag and post-response velocity snapshot,
    // independent of which contact wins the event's largest-speed slot.
    board.record_tumble_hit();
    // Zero closing speed still reaches the air's floor crash rules
    // (`rider_instance_push`, `0x1057B8`). Their fallback bumps afterward.
    let height = board.hit_height(c.point, board.pos);
    ev.wall_hits[1] = Some(crate::board::WallHit { into: closing, normal: n, point: c.point, height });
    if closing >= ev.wall.unwrap_or(0.0) {
        (ev.wall, ev.wall_normal, ev.wall_point, ev.wall_height, ev.wall_landable) = (Some(closing), n, c.point, height, false);
    }
    // In the air, and in the tumble's air (the machine's `+0x30`), the
    // landing's search starts again.
    if airborne || tumbling_in_air {
        board.predict();
    }
    Push::Pushed
}

/// What a rider's touch carries (`rider_instance_contact`, `0x105398`, into
/// `Rider+0xA60`): the contact's point, the rider's direction of travel,
/// the normal (made square to the ground's when grounded, unless that
/// leaves under 0.001) and the speed into it as it moves (relative to its
/// object's motion, [`crate::collide::Contact::vel`]; none moving away).
pub fn touch_record(board: &crate::board::Board, contact: &crate::collide::Contact) -> ssx3_script::world::Touch {
    let mut normal = contact.normal;
    if board.grounded {
        let square = normal - board.normal * normal.dot(board.normal);
        if square.length() >= 0.001 {
            normal = square.normalize();
        }
    }
    ssx3_script::world::Touch { point: contact.point, dir: board.vel.normalize_or_zero(), normal, speed: (-normal.dot(board.vel - contact.vel)).max(0.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collide::{Body, Builder, HULL, OBJECT};
    use glam::Mat4;

    #[test]
    fn zero_speed_object_hits_reach_air_floor_rules_before_the_bump() {
        use glam::Quat;
        use crate::trick::Tricks;
        let cases = [
            (Vec3::Z, Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), Some(0x165)),
            (Vec3::Z, Quat::from_rotation_x(std::f32::consts::PI), Some(0x15E)),
            (Vec3::Z, Quat::IDENTITY, None),
            (-Vec3::X, Quat::IDENTITY, None),
        ];
        for (normal, pose, anim) in cases {
            let mut board = Board::fresh(Vec3::ZERO, Vec3::X);
            board.posed.model_rot = Some(pose);
            board.vel = normal * 200.0; // moving away: closing clamps to zero
            let body = Body { mass: 1e30, bounce: 0.0, flags: HULL | OBJECT, quiet: false };
            let hit = Contact::new(Vec3::ZERO, normal, 1.0, 0);
            let (mut ev, mut rand) = (Events::default(), Rand::default());
            let before = rand;
            let wall = (ev.wall, ev.wall_normal);
            assert_eq!(push(&mut board, body, false, &hit, Vec3::Z, 0, &mut ev, &mut rand), Push::Pushed);
            assert_eq!(ev.wall, Some(0.0));
            assert_eq!(rand, before);
            assert!(board.crash.is_none() && board.anim.wobble.is_none());
            // The same event-change gate as Race's object-contact dispatch.
            assert_ne!((ev.wall, ev.wall_normal), wall);
            Tricks::default().object_wall(&mut board, &ev, &mut rand);
            assert_eq!(board.crash.map(|c| c.anim), anim);
            assert_eq!(rand, before); // these floor choices and air bumps draw none
        }
    }

    #[test]
    fn zero_speed_ground_bump_draws_only_after_object_wall_dispatch() {
        let mut board = Board::fresh(Vec3::ZERO, Vec3::X);
        board.grounded = true;
        board.vel = Vec3::Y * 2000.0;
        let body = Body { mass: 1e30, bounce: 0.0, flags: HULL | OBJECT, quiet: false };
        let hit = Contact::new(Vec3::ZERO, Vec3::Y, 1.0, 0);
        let (mut ev, mut rand) = (Events::default(), Rand::default());
        let before = rand;
        push(&mut board, body, false, &hit, Vec3::Z, 0, &mut ev, &mut rand);
        assert_eq!(rand, before);
        assert!(board.anim.wobble.is_none());
        let mut expected = before;
        expected.draw();
        crate::trick::Tricks::default().object_wall(&mut board, &ev, &mut rand);
        assert!(board.crash.is_none() && board.anim.wobble.is_some());
        assert_eq!(rand, expected);
    }

    #[test]
    fn an_object_hit_marks_each_tumble_phase_with_post_response_velocity() {
        use crate::crash::{Crash, Phase};
        for grounded in [false, true] {
            for phase in [Phase::Crash, Phase::Air, Phase::Ground, Phase::GetUp, Phase::Respawn] {
                let mut board = Board::fresh(Vec3::ZERO, Vec3::X);
                board.grounded = grounded;
                board.vel = Vec3::X * 200.0;
                let mut crash = Crash::new(0x15E);
                crash.phase = phase;
                crash.record_hit(Vec3::Y * 1000.0);
                board.crash = Some(crash);
                board.landing.predictor.status = 1;
                board.landing.predictor.time = 60.0;
                // The object's smaller hit must still mark the crash even
                // when an earlier contact owns the strongest event slot.
                let mut ev = Events { wall: Some(1000.0), wall_normal: Vec3::Y, ..Events::default() };
                let hit = Contact::new(Vec3::ZERO, -Vec3::X, 1.0, 0);
                let body = Body { mass: 1e30, bounce: 0.0, flags: HULL | OBJECT, quiet: false };
                let result = push(&mut board, body, false, &hit, Vec3::Z, 0, &mut ev, &mut Rand::default());
                assert_eq!(result, Push::Pushed);
                assert_eq!(board.crash.unwrap().impact, Some(board.vel));
                assert_eq!(board.crash.unwrap().phase, phase);
                assert!(board.vel.x < 0.0);
                assert_eq!((ev.wall, ev.wall_normal), (Some(1000.0), Vec3::Y));
                assert_eq!(board.landing.predictor.status, if grounded { 1 } else { 0 });
                assert_eq!(board.landing.predictor.time, if grounded { 60.0 } else { 0.0 });
            }
        }
    }

    /// A rider running into a log on flat snow: pushed out and bounced off
    /// it; once the object moves (a kicked crash bag), through it, its
    /// speed all but kept.
    #[test]
    fn a_standing_object_pushes_and_a_moving_one_hardly() {
        let run = |rolling: bool| {
            let mut b = Builder::default();
            let h = 5000.0;
            b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
            let log = (8, 3);
            b.source(Source { instance: log, part: 0, block: None }, Mat4::IDENTITY);
            let wall = [Vec3::new(100.0, -300.0, 0.0), Vec3::new(100.0, 300.0, 0.0), Vec3::new(100.0, 0.0, 400.0)];
            b.add_mesh(&wall, None, [[0, 2, 1]], 0, 0, HULL | OBJECT);
            let mass = 1e30;
            b.body(log, 0, Body { mass, bounce: 0.0, flags: HULL | OBJECT, quiet: false });
            let mut w = b.build(500.0);
            // Gathered into the rider's near set by its box as placed.
            w.set_static_box(log, Vec3::new(100.0, -300.0, 0.0), Vec3::new(100.0, 300.0, 400.0));
            w.set_rolling(log, rolling);
            let t = Tuning::default();
            let mut board = Board::spawn(&w, Vec3::new(80.0, 0.0, 0.0), Vec3::X);
            board.vel = Vec3::new(1000.0, 0.0, 0.0);
            let mut ev = Events::default();
            let mut rand = Rand::default();
            let before = board.pos;
            let (_, push) = contact(&mut board, &w, &t, Vec3::Z, 0, rail_contact_mask(None), &mut ev, &mut rand);
            (push, board.pos - before, board.vel)
        };
        let (push, moved, vel) = run(false);
        assert_eq!(push, Push::Pushed);
        assert!(moved.x < -1.0 && vel.x <= -55.0, "{moved:?} {vel:?}");
        let (push, moved, vel) = run(true);
        assert_eq!(push, Push::Pushed);
        assert!(moved.length() < 1e-3 && (vel.x - 1000.0).abs() < 1.0, "{moved:?} {vel:?}");
    }

    /// An object coming at the rider (its `+0x154`, a SplineModifier's
    /// motion) closes at its speed and the rider's together: a cable car
    /// at 500 cm/s meeting a rider at 200 throws it back at 555.6, where a
    /// still one throws it back at 55.6; the touch carries the same speed.
    #[test]
    fn a_moving_object_closes_at_both_speeds() {
        use ssx3_script::world::{Motion, ObjectMotion};
        let run = |speed: f32| {
            let mut b = Builder::default();
            let car = (8, 1592);
            b.source(Source { instance: car, part: 0, block: None }, Mat4::IDENTITY);
            let wall = [Vec3::new(100.0, -300.0, -100.0), Vec3::new(100.0, 300.0, -100.0), Vec3::new(100.0, 0.0, 400.0)];
            b.add_mesh(&wall, None, [[0, 2, 1]], 0, 0, HULL | OBJECT | TOUCH);
            b.body(car, 0, Body { mass: 1e30, bounce: 0.0, flags: HULL | OBJECT | TOUCH, quiet: false });
            let mut w = b.build(500.0);
            w.set_static_box(car, Vec3::new(100.0, -300.0, -100.0), Vec3::new(100.0, 300.0, 400.0));
            w.set_motion(car, Some(ObjectMotion { modifier: vec![Motion { linear: Vec3::new(-speed, 0.0, 0.0), ..Motion::default() }], ..ObjectMotion::default() }));
            let t = Tuning::default();
            let mut board = Board::spawn(&w, Vec3::new(80.0, 0.0, 0.0), Vec3::X);
            board.grounded = false;
            board.vel = Vec3::new(200.0, 0.0, 0.0);
            let (mut ev, mut rand) = (Events::default(), Rand::default());
            let (touch, push) = contact(&mut board, &w, &t, Vec3::Z, 0, rail_contact_mask(None), &mut ev, &mut rand);
            // The touch's record as the hit was, before the push.
            let (_, record) = touch.unwrap();
            (push, board.vel.x, record.speed)
        };
        let (push, vx, into) = run(500.0);
        assert_eq!(push, Push::Pushed);
        assert!((vx + 555.555_54).abs() < 0.01, "{vx}");
        assert!((into - 700.0).abs() < 0.01, "{into}");
        let (_, vx, into) = run(0.0);
        assert!((vx + 55.555_557).abs() < 0.01, "{vx}");
        assert!((into - 200.0).abs() < 0.01, "{into}");
    }

    /// After the rail step the contact's normal is the rail's direction,
    /// turned toward the hit's (`rider_instance_contact` in mode 4).
    #[test]
    fn on_a_rail_the_contact_runs_along_it() {
        let mut b = Builder::default();
        let post = (8, 5);
        b.source(Source { instance: post, part: 0, block: None }, Mat4::IDENTITY);
        let wall = [Vec3::new(100.0, -300.0, -100.0), Vec3::new(100.0, 300.0, -100.0), Vec3::new(100.0, 0.0, 400.0)];
        b.add_mesh(&wall, None, [[0, 2, 1]], 0, 0, HULL | OBJECT | TOUCH | TRIGGER);
        let mut w = b.build(500.0);
        w.set_static_box(post, Vec3::new(100.0, -300.0, -100.0), Vec3::new(100.0, 300.0, 400.0));
        let t = Tuning::default();
        let mut board = Board::spawn(&w, Vec3::new(80.0, 0.0, 0.0), Vec3::X);
        board.grounded = false;
        let d = Vec3::new(0.6, 0.8, 0.0);
        board.rails.post = Some(d);
        let (mut ev, mut rand) = (Events::default(), Rand::default());
        let (touch, _) = contact(&mut board, &w, &t, Vec3::Z, 0, rail_contact_mask(None), &mut ev, &mut rand);
        // The wall's normal faces −x: the rail's direction turned round.
        assert_eq!(touch.map(|(_, c)| c.normal), Some(-d));
        assert_eq!(rail_contact_mask(Some(0)), 0x141);
        assert_eq!(rail_contact_mask(None), 0x16);
    }
}
