//! The `rail-magnet` mod against the game's catch, rail by rail, on Snow Jam
//! (8) and Metro City (16). A player rider is sent at each rail's start,
//! along its line and 30 and 60 cm to either side, three ways: riding in
//! from 8 m back on the snow, the same with an ollie released 3 m before the
//! start, and dropped in from the air (2.5 m back, 40 cm over the rail, at
//! 1,200 cm/s), with the mod off (the game's catch) and on (its defaults).
//! With it, a survey of each rail: its height above the snow and the share
//! of its length where, from the snow below it, another rail's point is
//! nearer (and so hides it from the catch's nearest-point search). Skips
//! without `SSX3_EXTRACTED` (or `SSX3_ROOT`'s `extracted/`); writes its
//! table to `$RAIL_SURVEY` if set (`docs/code/rails.md`, *Why some rails
//! are hard to catch*).

use glam::Vec3;
use ssx3_formats::world::{World, names::Names};
use ssx3_race::{line, race::Race};
use ssx3_rider::board::{Board, Input, RailMagnet, Tuning};
use ssx3_rider::collide::{self, CollisionWorld};

/// The lines a rider is sent along: the start line and beside it (cm).
const SIDE: [f32; 5] = [-60.0, -30.0, 0.0, 30.0, 60.0];

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Ride,
    Ollie,
    Drop,
}

/// What rail a rider sent at rail `r`'s start catches first, if any; `None`
/// when the snow 8 m back doesn't lead there (a roof, a drop).
fn send(world: &CollisionWorld, race0: &Race, r: usize, side: f32, way: Way, magnet: Option<RailMagnet>) -> Option<Option<usize>> {
    let rail = &world.rails.rails[r];
    let (s, t) = (rail.at(0.0), rail.tangent(0.0));
    let h = Vec3::new(t.x, t.y, 0.0).normalize_or_zero();
    if h == Vec3::ZERO {
        return None;
    }
    let s = s + Vec3::new(-h.y, h.x, 0.0) * side;
    let mut race = race0.clone();
    race.tuning.rail_magnet = magnet;
    let mut b = if way == Way::Drop {
        let mut b = Board::fresh(s - h * 250.0 + Vec3::Z * 40.0, h);
        b.mark_bounds();
        b.gather_near(world);
        b.vel = h * 1200.0;
        b
    } else {
        let b = Board::spawn_below(world, s - h * 800.0, h, 300.0);
        if b.pos.z > s.z + 800.0 || b.pos.z < s.z - 1000.0 {
            return None;
        }
        b
    };
    b.human = true;
    b.goofy = race.racers[0].board.goofy;
    b.character = race.racers[0].board.character;
    if way != Way::Drop {
        b.vel = b.heading * 1500.0;
    }
    race.racers[0].board = b;
    for _ in 0..120 {
        let before = (s - race.racers[0].board.pos).dot(h);
        let input = Input { jump: way == Way::Ollie && before > 300.0, ..Input::default() };
        race.step(world, &input, &ssx3_rider::trick::TrickInput::default());
        if let Some(g) = race.racers[0].board.rail {
            return Some(Some(g.rail));
        }
        if before < -400.0 {
            break;
        }
    }
    Some(None)
}

#[test]
fn rail_magnet_catches_what_the_game_does_and_more() {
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
    let on = ssx3_mods::rail_magnet::magnet(&ssx3_mods::Options::default());
    let ways = [Way::Ride, Way::Ollie, Way::Drop];
    let mut out = String::from("location,rail,name,length_cm,height_min,height_start,height_max,masked_share,sent,off_ride,off_ollie,off_drop,on_ride,on_ollie,on_drop,off_other,on_other\n");
    // By location: rails, rails sent at, the catches off and on (ride,
    // ollie, drop), another rail caught first off and on.
    let mut sums = Vec::new();
    for location in [8u8, 16] {
        let course = line::course(&w, location).unwrap();
        let mut race = Race::new(&world, course, Tuning::default(), 1, true, 0.0);
        race.anims = anims.clone();
        race.racers[0].board.goofy = ssx3_rider::board::goofy("zoe");
        race.racers[0].board.character = ssx3_rider::board::character("zoe").unwrap_or(0);
        let mut sum = [0usize; 11];
        for r in 0..world.rails.rails.len() {
            let rail = &world.rails.rails[r];
            if rail.location != location || rail.length() < 100.0 {
                continue;
            }
            let (mut hmin, mut hmax, mut masked, mut n, mut hstart) = (f32::NAN, f32::NAN, 0, 0, f32::NAN);
            let mut s = 0.0;
            while s <= rail.length() {
                let p = rail.at(s);
                if let Some(hit) = world.raycast(p - Vec3::Z * 10.0, Vec3::NEG_Z, 2000.0) {
                    let h = p.z - hit.point.z;
                    if s == 0.0 {
                        hstart = h;
                    }
                    (hmin, hmax) = (hmin.min(h), hmax.max(h));
                    n += 1;
                    masked += usize::from(world.rails.nearest(hit.point + Vec3::Z * 10.0, 300.0, None).is_some_and(|k| k.rail != r));
                }
                s += 50.0;
            }
            let mut row = [0usize; 9];
            for (k, m) in [None, Some(on)].into_iter().enumerate() {
                for (j, &way) in ways.iter().enumerate() {
                    for &side in &SIDE {
                        let Some(c) = send(&world, &race, r, side, way, m) else { continue };
                        if k == 0 && way == Way::Ride {
                            row[0] += 1;
                        }
                        row[1 + k * 3 + j] += usize::from(c == Some(r));
                        row[7 + k] += usize::from(c.is_some_and(|c| c != r));
                    }
                }
            }
            sum[0] += 1;
            sum[1] += usize::from(row[0] > 0);
            for k in 0..9 {
                sum[2 + k] += row[k];
            }
            let cols: Vec<String> = row.iter().map(usize::to_string).collect();
            out += &format!("{location},{r},{},{:.0},{hmin:.0},{hstart:.0},{hmax:.0},{:.2},{}\n", rail.name, rail.length(), masked as f32 / n.max(1) as f32, cols.join(","));
        }
        sums.push((location, sum));
    }
    for (location, s) in &sums {
        let line = format!("location {location}: {} rails, {} ridden at ({} runs a way); caught off ride {} ollie {} drop {}, on ride {} ollie {} drop {}; another rail first off {} on {}", s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], s[8], s[9], s[10]);
        eprintln!("{line}");
        out += &line;
        out.push('\n');
    }
    if let Some(p) = std::env::var_os("RAIL_SURVEY") {
        std::fs::write(p, &out).unwrap();
    }
    for (_, s) in &sums {
        assert!(s[6] >= s[3] && s[7] >= s[4] && s[8] >= s[5], "the mod catches less than the game: {s:?}");
    }
}
