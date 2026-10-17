//! The `online` mod's ghosts' board effects (`docs/online.md`): each
//! ghost's snow trail, spray and shadow, drawn as the game draws an AI
//! rider's. The sender's tick gives what its board's effects read of it
//! ([`board_fx`]: the physics mode, the surface, the ground, the trail's
//! corners, the ground colour, the puffs; `ssx3_online::msg::BoardFx`,
//! with each snapshot); here each ghost's own `ssx3_fx` trail and spray
//! are stepped every tick from it and the ghost's drawn bones, on
//! generators of their own (the racers' effects draw exactly what they
//! drew without ghosts), and handed to the racers' passes at their seams
//! (`crate::fx::trail::Trails::more`, `crate::fx::spray::MoreSprites`,
//! `crate::render::shadow::ExtraShadow`). Presentation only: nothing here
//! reaches the race.

use std::collections::HashMap;

use bevy::prelude::*;
use ssx3_fx::snow::WeatherQuery;
use ssx3_fx::spray::{BODY_BONES, Mode, Spray};
use ssx3_fx::trail::{FxRand, Trail};
use ssx3_online::lobby::PeerKey;
use ssx3_online::msg::{BoardFx, MAX_PUFFS};

use crate::fx::spray::{Sprite, bone, game};
use crate::rider::Rider;

/// The puffs this machine's rider asked for since the last snapshot sent
/// (each tick's, collected as the tick ends).
#[derive(Resource, Default)]
pub(crate) struct PuffsToSend(pub(crate) Vec<(f32, Vec3, Vec3)>);

/// Each tick: our rider's puffs, for the next snapshot.
pub(crate) fn collect_puffs(ride: Option<Res<crate::ride::Ride>>, mut puffs: ResMut<PuffsToSend>) {
    let Some(r) = ride.as_deref().and_then(crate::ride::Ride::yours) else { return };
    for p in &r.board.outbox.puffs {
        if puffs.0.len() < MAX_PUFFS {
            puffs.0.push((p.strength, p.place, p.normal));
        }
    }
}

/// What racer `k`'s trail and spray read of its tick, for a snapshot.
pub(crate) fn board_fx(ride: &crate::ride::Ride, k: usize, trails: &crate::fx::trail::Trails, ribbons: &crate::fx::ribbon::Ribbons, holds: &crate::fx::ribbon::PressHolds, puffs: Vec<(f32, Vec3, Vec3)>) -> Option<BoardFx> {
    use ssx3_race::camera::Mode as M;
    let racer = ride.race.racers.get(k)?;
    let b = &racer.board;
    let colour = trails.colours.get(k).map_or(ssx3_fx::ground::OFF_TERRAIN, |c| c.0);
    let trail = crate::fx::trail::racer_input(ride, ribbons, k, colour)?;
    let mode = match b.physics_mode() {
        M::Ground => 0,
        M::Air => 1,
        M::Tumble => 2,
        M::Frozen => 3,
        M::Rail => 4,
        M::Arc => 5,
    };
    Some(BoardFx {
        mode,
        marking: trail.marking,
        surface: b.ground.surface,
        stance: b.stance(),
        resetting: b.reset.is_some(),
        getting_up: b.crash.as_ref().is_some_and(|c| (0x185..=0x198).contains(&c.anim)),
        press: racer.tricks.press.filter(|_| b.press != 0).map(|p| p.anim),
        lean: b.smooth.lean.value,
        brake: b.smooth.brake.value,
        hold: holds.get(k),
        height: trail.height,
        velocity: b.vel,
        normal: b.normal,
        side: b.ground.side,
        up: b.up,
        ground: trail.ground,
        corners: trail.corners,
        colour,
        wake: ribbons.wakes.get(k).and_then(|w| w.newest_outer_fan()),
        puffs,
    })
}

/// A ghost's effects: its spray and the weather at it, its joints found
/// by name, the snapshot whose puffs were last asked for.
struct One {
    key: PeerKey,
    spray: Spray,
    weather: WeatherQuery,
    joints: Option<Joints>,
    puffed: u32,
}

#[derive(Clone, Copy)]
struct Joints {
    head: Option<Entity>,
    hips: Option<Entity>,
    body: [Option<Entity>; 30],
}

/// The ghosts' effects, their trails in `Trails::more` in the same order,
/// and their own generators.
#[derive(Resource)]
pub(crate) struct GhostFx {
    ones: Vec<One>,
    rand: FxRand,
    clock: ssx3_script::rand::Rand,
    epoch: u32,
}

impl Default for GhostFx {
    fn default() -> Self {
        GhostFx { ones: Vec::new(), rand: FxRand::default(), clock: ssx3_script::rand::Rand::seeded(0x5333_4F4E), epoch: u32::MAX }
    }
}

/// A ghost as its effects read it: its model's root, its board, its
/// effects' state as last sampled and that snapshot's number.
pub(crate) struct GhostView<'a> {
    pub(crate) key: PeerKey,
    pub(crate) root: Entity,
    pub(crate) board: Entity,
    pub(crate) fx: Option<&'a BoardFx>,
    pub(crate) seq: u32,
}

fn mode_of(m: u8) -> Mode {
    match m {
        0 => Mode::Ground,
        1 => Mode::Air,
        2 => Mode::Tumble,
        4 => Mode::Rail,
        5 => Mode::Arc,
        _ => Mode::Frozen,
    }
}

/// The ghosts' trails and sprays stepped, each tick after the racers'
/// (phase 11).
#[allow(clippy::too_many_arguments)]
pub(crate) fn step(
    online: Res<super::online::Online>,
    ride: Option<Res<crate::ride::Ride>>,
    mut fx: ResMut<GhostFx>,
    mut trails: ResMut<crate::fx::trail::Trails>,
    epoch: Res<crate::mode::RaceEpoch>,
    painters: Option<Res<crate::render::fog::Painters>>,
    before: Res<crate::render::fog::PainterBefore>,
    joints: Query<(&Name, &GlobalTransform)>,
    globals: Query<&GlobalTransform>,
    riders: Query<&Rider>,
) {
    let Some(ride) = ride else { return };
    let fx = &mut *fx;
    let views: Vec<GhostView> = online.ghost_views().filter(|g| g.fx.is_some()).collect();
    // A new race, or other ghosts: their effects made afresh.
    if fx.epoch != epoch.0 || fx.ones.len() != views.len() || trails.more.len() != fx.ones.len() || fx.ones.iter().zip(&views).any(|(o, v)| o.key != v.key) {
        if fx.epoch != epoch.0 {
            fx.ones.clear();
            fx.epoch = epoch.0;
        }
        let mut old: HashMap<PeerKey, (One, Trail)> = fx.ones.drain(..).zip(std::mem::take(&mut trails.more)).map(|(o, t)| (o.key, (o, t))).collect();
        for v in &views {
            let (one, trail) = old.remove(&v.key).unwrap_or_else(|| (One { key: v.key, spray: Spray::new(false, &mut fx.clock), weather: WeatherQuery::default(), joints: None, puffed: v.seq }, Trail::default()));
            fx.ones.push(one);
            trails.more.push(trail);
        }
    }
    let painter = painters.as_ref().and_then(|p| p.0.get(&before.for_racer(&ride, ride.you)));
    let GhostFx { ones, rand, clock, .. } = fx;
    for ((one, trail), v) in ones.iter_mut().zip(trails.more.iter_mut()).zip(&views) {
        let Some(f) = v.fx else { continue };
        if one.joints.is_none()
            && let Ok(r) = riders.get(v.root)
        {
            let named = |name: &str| r.joints.iter().copied().find(|&e| joints.get(e).is_ok_and(|(n, _)| n.as_str().eq_ignore_ascii_case(name)));
            one.joints = Some(Joints { head: named("head"), hips: named("hips"), body: BODY_BONES.map(named) });
        }
        let (Some(j), Ok(board_g), Ok(root_g)) = (one.joints, globals.get(v.board), globals.get(v.root)) else { continue };
        let at = |e: Option<Entity>| e.and_then(|e| globals.get(e).ok());
        // The ghost's bones as drawn: its board (`board_childg`: the board
        // is drawn where the sender's pose put it), head, hips and body.
        let board = bone(board_g, Quat::IDENTITY, Vec3::ZERO);
        let Some(head) = at(j.head).map(|g| bone(g, Quat::IDENTITY, Vec3::ZERO)) else { continue };
        let hips = at(j.hips).map_or(board[3], |g| game(g.translation()) * 100.0);
        let body = j.body.map(|e| at(e).map_or(hips, |g| game(g.translation()) * 100.0));
        // Each snapshot's puffs once, as it is reached.
        if v.seq != one.puffed {
            one.puffed = v.seq;
            for &(strength, place, normal) in &f.puffs {
                one.spray.request_puff(strength, place, normal, false);
            }
        }
        trail.step(&ssx3_fx::trail::Input { marking: f.marking, surface: f.surface, tumbling: f.mode == 2, corners: f.corners, velocity: f.velocity, normal: f.normal, ground: f.ground, height: f.height, colour: f.colour, interface: false }, rand);
        let root = game(root_g.translation()) * 100.0;
        let temperature = one.weather.at(painter, root.x, root.y)[5];
        let input = ssx3_fx::spray::Input {
            velocity: f.velocity,
            lean: f.lean,
            brake: f.brake,
            hold: f.hold,
            stance: f.stance,
            press: f.press,
            mode: mode_of(f.mode),
            resetting: f.resetting,
            normal: f.normal,
            side: f.side,
            surface: f.surface,
            board,
            head,
            hips,
            body,
            ground: f.colour,
            getting_up: f.getting_up,
            temperature,
            lod: 0,
            wake: f.wake,
            board_emitter: false,
        };
        // (A big puff's snow on the lens is the local rider's alone.)
        let _ = one.spray.step(&input, rand, clock);
    }
}

impl GhostFx {
    /// Some ghost's spray has particles out (for `SSX3_ONLINE_SHOTS`).
    pub(crate) fn spraying(&self) -> bool {
        self.ones.iter().any(|o| o.spray.particles().any(|(_, p)| !p.is_empty()))
    }
}

/// The ghosts' spray sprites for the racers' layer-7 pass.
pub(crate) fn lay_out(fx: Res<GhostFx>, mut more: ResMut<crate::fx::spray::MoreSprites>) {
    let sprites = more.0.entry("online ghosts").or_default();
    sprites.clear();
    for one in &fx.ones {
        for (texture, particles) in one.spray.particles() {
            sprites.extend(particles.iter().map(|p| Sprite::particle(p, texture, 128.0, false)));
        }
    }
}

