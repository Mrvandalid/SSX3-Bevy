//! The `rail-magnet` mod's aim (`docs/mods.md`, *Rail magnet*) on Snow Jam
//! (8): every pair of rails where one starts ahead of another's end (as
//! the aim looks for them), a player rider dropped on to the first 3 m
//! before its end at 1,000 to 3,000 cm/s, riding off it, with the mod on
//! and its aim off, then on: which rail it catches next (on 2026-12-14, 27
//! of 45 runs without the aim, 35 with it; the row of billboards, RAIL_3012
//! to 3015, all of them with it, at 1,000 cm/s alone without). Skips without
//! `SSX3_EXTRACTED` (or `SSX3_ROOT`'s `extracted/`).

use glam::Vec3;
use ssx3_formats::world::{World, names::Names};
use ssx3_race::{line, race::Race};
use ssx3_rider::board::{Board, RailMagnet, Tuning};
use ssx3_rider::collide::{self, CollisionWorld};

const SPEEDS: [f32; 5] = [1000.0, 1500.0, 2000.0, 2500.0, 3000.0];

/// What a rider dropped on to rail `a` 3 m before its end at `speed`
/// catches after leaving it: `None` if it never got on `a`, else the next
/// rail caught (if any) within 4 s.
fn ride_off(world: &CollisionWorld, race0: &Race, a: usize, speed: f32, magnet: Option<RailMagnet>) -> Option<Option<usize>> {
    let rail = &world.rails.rails[a];
    let s = (rail.length() - 300.0).max(0.0);
    let t = rail.tangent(s);
    let h = Vec3::new(t.x, t.y, 0.0).normalize_or_zero();
    let mut race = race0.clone();
    race.tuning.rail_magnet = magnet;
    let mut b = Board::fresh(rail.at(s) - h * 150.0 + Vec3::Z * 40.0, h);
    b.mark_bounds();
    b.gather_near(world);
    b.vel = h * speed;
    b.human = true;
    b.goofy = race.racers[0].board.goofy;
    b.character = race.racers[0].board.character;
    race.racers[0].board = b;
    let input = ssx3_rider::board::Input::default();
    let tricks = ssx3_rider::trick::TrickInput::default();
    let mut on_a = false;
    for _ in 0..360 {
        race.step(world, &input, &tricks);
        match race.racers[0].board.rail {
            Some(g) if g.rail == a => on_a = true,
            Some(g) if on_a => return Some(Some(g.rail)),
            Some(_) => return None,
            None if !on_a && race.racers[0].board.grounded => return None,
            None => {}
        }
    }
    on_a.then_some(None)
}

#[test]
fn the_aim_lands_on_the_rail_ahead() {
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
    let world = collide::from_world(&w, &names);
    let course = line::course(&w, 8).unwrap();
    let mut race = Race::new(&world, course, Tuning::default(), 1, true, 0.0);
    race.anims = anims;
    race.racers[0].board.goofy = ssx3_rider::board::goofy("zoe");
    race.racers[0].board.character = ssx3_rider::board::character("zoe").unwrap_or(0);
    let options = ssx3_mods::Options::default();
    let aim = ssx3_mods::rail_magnet::magnet(&options);
    let plain = RailMagnet { aim: None, ..aim };
    // The pairs: the rail the aim finds ahead of each rail's end, leaving
    // it along its last tangent.
    let mut pairs = Vec::new();
    for a in world.rails.available() {
        let rail = &world.rails.rails[a];
        if rail.location != 8 || rail.length() < 400.0 {
            continue;
        }
        let end = rail.at(rail.length());
        if let Some((b, _, _)) = aim.aim_at(&world, a, end, rail.tangent(rail.length()) * 2000.0) {
            pairs.push((a, b));
        }
    }
    let (mut caught_plain, mut caught_aim, mut runs) = (0, 0, 0);
    // The billboards by the course's first jump, RAIL_3012 to 3015 one
    // after another: each caught from the one before at every speed.
    let mut billboards = 0;
    for &(a, b) in &pairs {
        let mut row = String::new();
        for &speed in &SPEEDS {
            let (Some(p), Some(m)) = (ride_off(&world, &race, a, speed, Some(plain)), ride_off(&world, &race, a, speed, Some(aim))) else {
                row += " --";
                continue;
            };
            runs += 1;
            caught_plain += usize::from(p == Some(b));
            caught_aim += usize::from(m == Some(b));
            let name = |r: usize| world.rails.rails[r].name.clone();
            if ["spline_ARA1_RAIL_3012", "spline_ARA1_RAIL_3013", "spline_ARA1_RAIL_3014"].contains(&name(a).as_str()) {
                assert_eq!(m, Some(b), "{} to {} at {speed} cm/s with the aim", name(a), name(b));
                billboards += 1;
            }
            let mark = |c: Option<usize>| if c == Some(b) { 'Y' } else if c.is_some() { 'o' } else { '.' };
            row += &format!(" {}{}", mark(p), mark(m));
            if p.is_some_and(|c| c != b) || m.is_some_and(|c| c != b) {
                row += &format!("({:?}/{:?})", p, m);
            }
        }
        eprintln!("{a:>4} {:<24} -> {b:>4} {:<24}{row}", world.rails.rails[a].name, world.rails.rails[b].name);
    }
    eprintln!("{} pairs, {runs} runs: the next rail caught without the aim {caught_plain}, with it {caught_aim}", pairs.len());
    assert_eq!(billboards, 3 * SPEEDS.len(), "the billboards' rails not all found");
    assert!(caught_aim >= caught_plain, "the aim catches fewer: {caught_aim} < {caught_plain}");
}
