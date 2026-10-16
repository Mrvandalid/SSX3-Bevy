//! The `coyote-time` mod on Snow Jam's (8) lips and kickers. `ride-sim`'s
//! ride finds where the board leaves the snow without a jump and flies at
//! least 0.4 s; a player rider is sent straight at each such lip, 6 m back
//! at the speed the ride had there, the jump held, and let go on the
//! leave's step (on time) or 3 steps after it, with the mod off (the game)
//! and on (its defaults): the apex above the leave and the time in the air.
//! Skips without `SSX3_EXTRACTED` (or `SSX3_ROOT`'s `extracted/`).

use glam::Vec3;
use ssx3_formats::world::{World, names::Names};
use ssx3_race::{line, race::Race, sim};
use ssx3_rider::board::{Board, CoyoteTime, Input, Tuning};
use ssx3_rider::collide::{self, CollisionWorld};

#[derive(Clone, Copy)]
struct Lip {
    pos: Vec3,
    dir: Vec3,
    speed: f32,
}

/// The race with a player rider 6 m back from `lip`, moving at its speed.
fn start(world: &CollisionWorld, race0: &Race, lip: Lip, coyote: Option<CoyoteTime>) -> Option<Race> {
    let mut race = race0.clone();
    race.tuning.coyote = coyote;
    let mut b = Board::spawn_below(world, lip.pos - lip.dir * 600.0 + Vec3::Z * 100.0, lip.dir, 300.0);
    if b.pos.distance(lip.pos) > 1000.0 {
        return None;
    }
    (b.human, b.goofy, b.character) = (true, race.racers[0].board.goofy, race.racers[0].board.character);
    b.vel = b.heading * lip.speed;
    race.racers[0].board = b;
    Some(race)
}

/// One step of the race, the player's jump `jump`: its board, unless on a
/// rail or crashed.
fn step<'a>(world: &CollisionWorld, race: &'a mut Race, jump: bool) -> Option<&'a Board> {
    race.step(world, &Input { jump, ..Input::default() }, &ssx3_rider::trick::TrickInput::default());
    let b = &race.racers[0].board;
    (b.rail.is_none() && b.crash.is_none()).then_some(b)
}

/// A rider sent at `lip` with the jump held, let go on the step it leaves
/// the snow on (`late` 0: on time, before that step's physics) or `late`
/// steps after: the apex above the leave and the air time (s); `None` if
/// it doesn't leave within 2 m of the lip, or catches a rail, crashes or
/// hasn't landed in 10 s.
fn send(world: &CollisionWorld, race0: &Race, lip: Lip, late: i32, coyote: Option<CoyoteTime>) -> Option<(f32, f32)> {
    // The leave's step, riding with the jump held.
    let mut race = start(world, race0, lip, None)?;
    let mut leave = None;
    for k in 0..600 {
        let (was, z) = (race.racers[0].board.grounded, race.racers[0].board.pos.z);
        let b = step(world, &mut race, true)?;
        if was && !b.grounded {
            leave = (b.pos.distance(lip.pos) < 200.0).then_some((k, z));
            break;
        }
    }
    let (l, z0) = leave?;
    let mut race = start(world, race0, lip, coyote)?;
    let (mut top, mut air) = (f32::MIN, 0);
    for k in 0..l + 600 {
        let b = step(world, &mut race, k < l + late)?;
        if l <= k {
            if b.grounded {
                return Some((top - z0, air as f32 / 60.0));
            }
            top = top.max(b.pos.z);
            air += 1;
        }
    }
    None
}

#[test]
fn coyote_time_on_snow_jams_lips() {
    let Some(ex) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).or_else(|| std::env::var_os("SSX3_ROOT").map(|r| std::path::PathBuf::from(r).join("extracted"))) else {
        eprintln!("SSX3_EXTRACTED not set; skipping");
        return;
    };
    let ssb = ex.join("DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb");
    if !ssb.is_file() {
        eprintln!("no bam.ssb under SSX3_EXTRACTED; skipping");
        return;
    }
    let w = World::load(&std::fs::read(&ssb).unwrap(), |_| true).unwrap();
    let names = Names::parse(&std::fs::read(ssb.with_extension("psm")).unwrap(), &std::fs::read(ssb.with_extension("phm")).unwrap()).unwrap();
    let anims = ssx3_rider::anim::Library::load(&ex.join("DATA/CHAR")).map(std::sync::Arc::new);
    let mut world = collide::from_world(&w, &names);
    // The lips: a leave without a jump, off the snow (not a rail) at least
    // 0.4 s, from the ride's last step on the snow.
    let mut lips: Vec<Lip> = Vec::new();
    let (mut last, mut flying): (Option<Lip>, Option<(Lip, f32)>) = (None, None);
    sim::ride(&mut world, None, None, line::course(&w, 8).unwrap(), &Tuning::default(), 400.0, |s| {
        let b = s.board;
        if b.grounded {
            if let Some((lip, t0)) = flying.take()
                && s.time - t0 >= 0.4
                && lips.iter().all(|l| l.pos.distance(lip.pos) > 1000.0)
            {
                lips.push(lip);
            }
            let dir = Vec3::new(b.vel.x, b.vel.y, 0.0).normalize_or_zero();
            last = (dir != Vec3::ZERO).then_some(Lip { pos: b.pos, dir, speed: b.speed() });
        } else if let Some(lip) = last.take() {
            if !s.events.jumped && b.rail.is_none() && b.crash.is_none() {
                flying = Some((lip, s.time));
            }
        } else if b.rail.is_some() || b.crash.is_some() {
            flying = None;
        }
    });
    let course = line::course(&w, 8).unwrap();
    let mut race = Race::new(&world, course, Tuning::default(), 1, true, 0.0);
    race.anims = anims;
    race.racers[0].board.goofy = ssx3_rider::board::goofy("zoe");
    race.racers[0].board.character = ssx3_rider::board::character("zoe").unwrap_or(0);
    let on = ssx3_mods::coyote_time::coyote(&ssx3_mods::Options::default());
    // Sums over the lips every run reached: apex and air for on time off,
    // on time on, 3 late off, 3 late on.
    let mut sum = [[0f32; 2]; 4];
    let mut n = 0;
    for &lip in &lips {
        let runs = [(0, None), (0, Some(on)), (3, None), (3, Some(on))];
        let got: Vec<_> = runs.iter().map(|&(late, c)| send(&world, &race, lip, late, c)).collect();
        if got.iter().any(Option::is_none) {
            continue;
        }
        let got: Vec<(f32, f32)> = got.into_iter().flatten().collect();
        // On time the mod changes nothing.
        assert_eq!(got[0], got[1], "on time at {:?}", lip.pos);
        for (k, g) in got.iter().enumerate() {
            sum[k][0] += g.0;
            sum[k][1] += g.1;
        }
        n += 1;
    }
    let nf = n.max(1) as f32;
    let mean = |k: usize| (sum[k][0] / nf, sum[k][1] / nf);
    eprintln!(
        "Snow Jam: {} lips found, {n} ridden at; apex cm / air s (means): on time {:.0}/{:.2}, 3 late off {:.0}/{:.2}, 3 late on {:.0}/{:.2}",
        lips.len(),
        mean(0).0,
        mean(0).1,
        mean(2).0,
        mean(2).1,
        mean(3).0,
        mean(3).1
    );
    assert!(n >= 3, "too few lips ridden at: {n} of {}", lips.len());
    // Late with the mod: close to on time; without it, lower and shorter.
    assert!((mean(3).0 - mean(0).0).abs() < 0.15 * mean(0).0 && (mean(3).1 - mean(0).1).abs() < 0.15 * mean(0).1);
    assert!(mean(2).0 < mean(3).0 && mean(2).1 < mean(3).1);
}
