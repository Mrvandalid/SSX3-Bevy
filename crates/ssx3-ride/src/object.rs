//! The rider against the instances' untagged parts (`docs/code/scripts.md`,
//! *Contact*; `docs/code/crash.md`, *Solid objects*). The world's queries
//! never meet these parts (the ground, the body's walls: tagged parts only,
//! [`crate::collide::OBJECT`]); after each step the rider's sphere tree does
//! (`rider_instance_contact`, `0x105398`), one hit is taken
//! (`rider_instance_query`, `0x104E70`), a touch part fires its instance's
//! event 2 and a solid one pushes the rider out (`rider_instance_push`,
//! `0x1057B8`). Not resetting (state 9).

use glam::Vec3;

use crate::board::{Board, Events, Tuning};
use crate::collide::{CollisionWorld, Contact, Source, TOUCH, TRIGGER};
use crate::rand::Rand;

/// The anim categories (layer 2) of the plain air anims, in which a rider
/// coming down on an object lands on it: the takeoffs and the idle (9, 2),
/// the landing approach (11) and 1.
const LANDING_CATEGORIES: [u8; 4] = [9, 2, 11, 1];

/// What the contact did.
#[derive(Debug, Clone, Copy, PartialEq)]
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
    match board.body {
        Some(body) => {
            let spheres: Vec<_> = body.iter().zip(crate::pose::SPHERES).map(|(o, (_, r))| (board.pos + *o, r)).collect();
            let bound = (spheres[0].0, crate::pose::BOUND * crate::board::MODEL_SCALE);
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
/// ((point − centre) · n < 0); then the deepest (the query's own value is
/// the human flag's, set for this query, `0x32F118` with 1); ties to the
/// lower instance id. With more than one hit its normal becomes the mean
/// direction of the hits on solid parts with a mass.
pub fn pick(world: &CollisionWorld, hits: &[Contact], centre: Vec3) -> Option<(Source, Contact)> {
    let weighty = |c: &Contact| world.flags(c.tri) & TRIGGER == 0 && world.source(c.tri).is_some_and(|s| world.body(s).mass != 0.0);
    let facing = |c: &Contact| (c.point - centre).dot(c.normal) < 0.0;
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
        if h.depth > b.depth || (h.depth == b.depth && id(h) < id(b)) {
            best = i;
        }
    }
    let mut chosen = hits[best];
    if hits.len() > 1 {
        let sum: Vec3 = hits.iter().filter(|c| weighty(c)).map(|c| c.normal).sum();
        if sum.length() > 0.001 {
            chosen.normal = sum.normalize();
        }
    }
    Some((world.source(chosen.tri)?, chosen))
}

/// `rider_instance_contact` after a step: the touch it found, if its part
/// fires touches (the scripts' event 2), and what the push did. On the
/// ground the contact's normal is taken square to the ground's (the ground
/// itself if nothing is left). `drawn_up` is the drawn rider's up (the
/// model matrix's, `+0x180`, the air rotation included) and `category` the
/// layer-2 anim's.
pub fn contact(board: &mut Board, world: &CollisionWorld, t: &Tuning, drawn_up: Vec3, category: u8, ev: &mut Events, rand: &mut Rand) -> (Option<(Source, Contact)>, Push) {
    if board.reset.is_some() {
        return (None, Push::None);
    }
    // A rail it can't catch first (`rider_rail_obstacle`).
    board.rail_obstacle(world, ev, rand);
    let (spheres, bound) = spheres(board, t);
    let mut hits = Vec::new();
    world.instance_hits(&spheres, bound, &mut hits);
    let Some((source, mut c)) = pick(world, &hits, bound.0) else { return (None, Push::None) };
    if on_ground(board) {
        let g = board.normal;
        let flat = c.normal - g * c.normal.dot(g);
        c.normal = if flat.length() < 0.001 { g } else { flat.normalize() };
    }
    let flags = world.flags(c.tri);
    let touch = (flags & TOUCH != 0).then_some((source, c));
    if flags & TRIGGER != 0 {
        return (touch, Push::None);
    }
    (touch, push(board, world.body(source), &c, drawn_up, category, ev, rand))
}

/// `rider_on_ground` (`0x1231A8`): riding the snow, or tumbling on it.
fn on_ground(board: &Board) -> bool {
    match board.crash {
        Some(c) => c.phase == crate::crash::Phase::Ground,
        None => board.grounded && board.rail.is_none(),
    }
}

/// `rider_instance_push` against a part that doesn't move (the port's
/// objects never do): out by 1.1 × the depth along n; the closing speed c
/// (into it, 0 when parting) becomes a change Δv = c + clamp(e × c, 55.56,
/// 1,388.9) along n; on the ground the rider turns off it
/// (`rider_wall_turn`). In the air below 833.3 cm/s the object count grows
/// by (2.5 − d) × max(n.z, 0.2), d the drawn up · n. Then, coming down on it
/// in the air in a plain air anim with d > 0.3, it lands on it: the
/// velocity with n × c added keeps its direction at (its length + 555.6)/2
/// (over at least 27.78), plus n × max(Δv − c, 277.8). Otherwise the
/// velocity gains n × Δv and it's a wall hit (`rider_hit_wall`).
fn push(board: &mut Board, body: crate::collide::Body, c: &Contact, drawn_up: Vec3, category: u8, ev: &mut Events, rand: &mut Rand) -> Push {
    let n = c.normal;
    let closing = (-n.dot(board.vel)).max(0.0);
    if body.mass == 0.0 {
        crate::rivals::bump(board, n, closing, rand);
        return Push::Bumped;
    }
    let e = body.bounce.clamp(0.0, 1.0);
    board.pos += n * (c.depth * 1.1);
    let dv = closing + (e * closing).clamp(55.555_6, 1_388.889);
    if board.physics_mode() == crate::camera::Mode::Ground {
        board.wall_turn(n);
    }
    let d = drawn_up.dot(n);
    let airborne = board.physics_mode() == crate::camera::Mode::Air;
    let tumbling_in_air = board.crash.is_some_and(|k| k.phase == crate::crash::Phase::Air);
    if (airborne || tumbling_in_air) && board.speed() < 833.333_4 {
        board.object_count += (2.5 - d) * n.z.max(0.2);
    }
    if airborne && LANDING_CATEGORIES.contains(&category) && d > 0.3 {
        let w = board.vel + n * closing;
        let len = w.length();
        board.vel = w * ((len + 555.555_5) * 0.5 / len.max(27.777_8)) + n * (dv - closing).max(277.777_8);
        board.predict();
        return Push::Landed(len);
    }
    board.vel += n * dv;
    // `rider_hit_wall`: the wall count, then the crash rules by the speed
    // into it (`Events::wall`); in the air the landing predictor restarts.
    board.wall_count += 1.0 - n.dot(board.last_wall).max(0.0);
    board.last_wall = n;
    // (Parting, nothing can crash: the bump at once.)
    if closing == 0.0 {
        crate::rivals::bump(board, n, 0.0, rand);
    } else if closing >= ev.wall.unwrap_or(0.0) {
        ev.wall = Some(closing);
        ev.wall_normal = n;
        ev.wall_height = (c.point - board.pos).dot(board.up);
        ev.wall_landable = false;
    }
    if airborne {
        board.predict();
    }
    Push::Pushed
}
