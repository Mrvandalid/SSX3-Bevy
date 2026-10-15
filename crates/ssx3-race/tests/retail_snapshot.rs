//! A replay's snapshot on Snow Jam (location 8, from `extracted/`; skipped
//! without it): the race, what it changed in the collision world and the
//! world scripts, saved a while into a race and put back, ride on exactly as
//! they did (`ssx3-game`'s `game_replay`, `snapshot_save` `0x26D540`).

use ssx3_formats::world::{World, names::Names};
use ssx3_rider::board::Input;
use ssx3_race::race::Race;
use ssx3_rider::trick::TrickInput;
use ssx3_race::{line, scripted::Scripts};
use ssx3_rider::collide;

/// The world's files, less their extension, in the checkout holding
/// `extracted/` (`SSX3_ROOT`, for a worktree, else this one).
fn bam() -> std::path::PathBuf {
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), std::path::PathBuf::from);
    root.join("extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam")
}

/// A tick as `ride-sim --race` steps it: the riders, then the scripts.
fn tick(race: &mut Race, world: &mut collide::CollisionWorld, scripts: &mut Scripts) {
    race.scripted = true;
    let ev = race.step(world, &Input::default(), &TrickInput::default());
    scripts.with_rand(&mut race.rand, |s| {
        if ev.started {
            s.fire("StartgateOpen");
        }
    });
    scripts.push_objects(world, race.racers.iter_mut().map(|r| &mut r.board));
    let riders: Vec<glam::Vec3> = race.racers.iter().map(|r| r.board.pos).collect();
    let you = race.racers[0].board.pos;
    scripts.with_rand(&mut race.rand, |s| {
        s.step_riders(&[you], &riders, Some(world));
        for (k, src, touch) in &ev.touches {
            s.touch_with(*src, *k, false, *touch);
        }
    });
    scripts.apply_effects(race);
}

/// The riders' places and the random state, each tick for `n` ticks.
fn ride(race: &mut Race, world: &mut collide::CollisionWorld, scripts: &mut Scripts, n: usize) -> Vec<(Vec<[u32; 3]>, [u32; 6])> {
    (0..n)
        .map(|_| {
            tick(race, world, scripts);
            (race.racers.iter().map(|r| r.board.pos.to_array().map(f32::to_bits)).collect(), race.rand.x)
        })
        .collect()
}

#[test]
fn a_snapshot_put_back_rides_the_same() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |_| true).unwrap();
    let mut world = collide::from_world(&w, &names);
    let mut scripts = Scripts::new(&w, |_| true);
    let mut race = Race::new(&world, line::course(&w, 8).unwrap(), Default::default(), 6, false, 3.0);
    race.rand = scripts.rand;
    race.restart_riders(&world);
    scripts.with_rand(&mut race.rand, |s| s.fire("StartlightBegin"));
    ride(&mut race, &mut world, &mut scripts, 900);
    // A keyframe as the replay takes it (`replay_tick`, every 60 ticks),
    // and the race ridden on from it, then again from it put back.
    let saved = (race.clone(), world.dynamics(), scripts.saved());
    let first = ride(&mut race, &mut world, &mut scripts, 13_000);
    race = saved.0.clone();
    world.set_dynamics(&saved.1);
    scripts.load(&saved.2);
    let again = ride(&mut race, &mut world, &mut scripts, 13_000);
    let parted = first.iter().zip(&again).position(|(a, b)| a != b);
    assert_eq!(parted, None, "parted that many ticks after the keyframe");
}
