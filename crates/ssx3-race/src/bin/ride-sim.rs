//! Rides a location's race line with the autopilot and prints how it went.
//! Collision comes from every location: races start in small neighbouring ones.
//!
//! ```text
//! ride-sim <bam.ssb> <location> [--time 400] [--csv out.csv] [--race [--player] [--rules super-ai,…]]
//! ```
//! `--race` runs six riders from the grid instead (`ssx3_race::race`), all on
//! autopilot, pacing themselves against rider 0, and prints the result;
//! `--rules` races under the rules (`ssx3_rider::rules::Rules::parse`);
//! `--player` makes rider 0 a human player driven by the autopilot, as
//! `ssx3-game --ride <location> --auto` drives you ([`ssx3_race::race::pilot_input`]).
//! The race lists where each rider went down, got up and was reset.
//! `bam.psm` and `bam.phm` are read from beside `bam.ssb`. The CSV has one row
//! per step (`ssx3_race::sim::Sample::csv`).

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use ssx3_formats::world::{World, names::Names};
use ssx3_race::{line, sim};
use ssx3_rider::{board::Tuning, collide};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: ride-sim <bam.ssb> <location> [--time 400] [--csv out.csv] [--race [--player] [--rules <rule,…>]] [--iso <SSX 3.iso>]";
    let mut ssb = PathBuf::from(args.next().ok_or(usage)?);
    let location: u8 = args.next().ok_or(usage)?.parse()?;
    let (mut max_time, mut csv, mut race, mut player, mut rules) = (400.0, None, false, false, ssx3_rider::rules::Rules::default());
    while let Some(flag) = args.next() {
        if flag == "--race" || flag == "--player" {
            *(if flag == "--race" { &mut race } else { &mut player }) = true;
            continue;
        }
        let value = args.next().ok_or(usage)?;
        match flag.as_str() {
            "--time" => max_time = value.parse()?,
            "--csv" => csv = Some(PathBuf::from(value)),
            "--rules" => rules = ssx3_rider::rules::Rules::parse(&value)?,
            "--iso" => ssb = ssx3_formats::data::install_iso(std::path::Path::new(&value), &ssb)?,
            _ => return Err(usage.into()),
        }
    }
    let started = std::time::Instant::now();
    let w = World::load(&ssx3_formats::data::read(&ssb)?, |_| true)?;
    let mut names = Names::parse(&ssx3_formats::data::read(ssb.with_extension("psm"))?, &ssx3_formats::data::read(ssb.with_extension("phm"))?)?;
    names.locations = ssx3_formats::world::sdb::location_names(&ssx3_formats::data::read(ssb.with_extension("sdb"))?)?;
    // The race's collision: its event's locations, as the race's load
    // leaves them loaded (every one when the location is no event's).
    let loaded = ssx3_race::replay::race_locations(&ssb, location);
    if let Some(k) = &loaded {
        let held: Vec<&str> = (0..k.len()).filter(|&l| k[l]).filter_map(|l| names.locations.get(l).map(String::as_str)).collect();
        println!("the event's locations: {held:?}");
    }
    let held = |l: u8| loaded.as_ref().is_none_or(|k| k.get(usize::from(l)).copied().unwrap_or(false));
    let mut world = collide::from_world_in(&w, &names, held);
    // Filed in the octree in the order the race's load brought them in.
    for (l, &a) in ssx3_race::replay::race_arrivals(&ssb, location).unwrap_or_default().iter().enumerate() {
        world.set_arrival(l as u8, a);
    }
    // The loaded locations' scripts (the course's alone without them):
    // what they hide stops colliding.
    let scripted = |l: u8| if loaded.is_some() { held(l) } else { l == location };
    let mut scripts = ssx3_race::scripted::Scripts::new_with_rules(&w, scripted, [0, 1, 0], rules.race);
    let course = line::course(&w, location).ok_or("this location has no race line")?;
    println!(
        "location {location}: race line {:.0} m to the finish{} ({:.0} m drawn); {} triangles; loaded in {:.1?}",
        course.finish / 100.0,
        if course.finish_line { "" } else { " (no finish line: the race won't end)" },
        course.line.length() / 100.0,
        world.tris.len(),
        started.elapsed()
    );
    if race {
        let anims = ssb.ancestors().nth(6).and_then(|x| ssx3_rider::anim::Library::load(&x.join("DATA/CHAR")));
        return run_race(&mut world, &mut scripts, anims, course, location, max_time, rules, player);
    }
    let mut out = match &csv {
        Some(p) => {
            let mut f = std::io::BufWriter::new(std::fs::File::create(p)?);
            writeln!(f, "{}", sim::Sample::CSV_HEADER)?;
            Some(f)
        }
        None => None,
    };
    let started = std::time::Instant::now();
    // Seconds spent per 50 m of the line, and the hulls hit there.
    let mut dwell = std::collections::BTreeMap::<u32, (f32, std::collections::BTreeSet<collide::Source>)>::new();
    let mut contacts = Vec::new();
    let anims = ssb.ancestors().nth(6).and_then(|x| ssx3_rider::anim::Library::load(&x.join("DATA/CHAR")));
    if anims.is_none() {
        println!("no anims (DATA/CHAR): the touchdown tests the root");
    }
    let report = sim::ride(&mut world, Some(&mut scripts), anims.as_ref(), course, &Tuning::default(), max_time, |x| {
        let bin = dwell.entry((x.s / 5000.0) as u32).or_default();
        bin.0 += sim::DT;
        if x.events.wall.is_some() {
            x.world.overlap_sphere(x.board.pos + x.board.normal * 90.0, 40.0, &mut contacts);
            bin.1.extend(contacts.iter().filter_map(|c| x.world.source(c.tri)));
        }
        if let Some(f) = out.as_mut() {
            let _ = writeln!(f, "{}", x.csv());
        }
    });
    print!("{report}");
    let hull_names = names.by_id(ssx3_formats::world::names::list::COLLISION);
    let instance_names = names.by_id(ssx3_formats::world::names::list::INSTANCES);
    let mut slow: Vec<_> = dwell.iter().filter(|(_, (t, _))| *t > 15.0).collect();
    slow.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    for (bin, (t, hulls)) in slow.iter().take(5) {
        let named: Vec<&str> = hulls.iter().map(|h| h.block.and_then(|id| hull_names.get(&id)).or_else(|| instance_names.get(&h.instance)).copied().unwrap_or("?")).collect();
        println!("  {t:.0} s spent at {}-{} m; walls hit: {}", *bin * 50, *bin * 50 + 50, if named.is_empty() { "terrain only".to_string() } else { named.join(", ") });
    }
    println!("simulated in {:.1?}", started.elapsed());
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_race(world: &mut collide::CollisionWorld, scripts: &mut ssx3_race::scripted::Scripts, anims: Option<ssx3_rider::anim::Library>, course: line::Course, location: u8, max_time: f32, rules: ssx3_rider::rules::Rules, player: bool) -> Result<(), Box<dyn std::error::Error>> {
    use ssx3_race::race::Race;
    let started = std::time::Instant::now();
    let mut race = Race::new(world, course, Tuning::default(), 6, player, 3.0);
    race.set_rules(rules);
    // The game's random numbers go on from where the start scripts left them.
    race.rand = scripts.rand;
    race.anims = anims.map(std::sync::Arc::new);
    // The game's riders (the player's Zoe and its five AI), and the event's
    // rival, who punches.
    for (r, name) in race.racers.iter_mut().zip(["zoe", "mac", "kaori", "moby", "elise", "psymon"]) {
        r.board.goofy = ssx3_rider::board::goofy(name);
        r.board.character = ssx3_rider::board::character(name).unwrap_or(0);
    }
    // Each placed on its slot by its size, as the set-up leaves them, and
    // their rivalries decayed (`aggression_decay`).
    race.restart_riders(world);
    race.decay_rivalries();
    let code = ssx3_rider::rivals::course_code(world, location);
    race.rival_character = code.as_deref().map(|c| ssx3_rider::rivals::event_rival(c, 4));
    // The AI's stats by the event's peak (`ai_set_be_level`).
    race.set_ai_stats(code.as_deref().map_or(0, ssx3_rider::stats::event_peak));
    race.set_ai_skill(ssx3_race::ai::DIFFICULTY, code.as_deref().and_then(ssx3_rider::stats::event_index), race.start.kind);
    let mut wipeouts = [0; 6];
    let (mut downs, mut log) = ([None::<f32>; 6], Vec::<String>::new());
    let (mut pilot, mut pilot_rand) = (None, ssx3_race::rand::Rand::default());
    // The scripts draw from the race's random numbers (`native_random`).
    scripts.with_rand(&mut race.rand, |s| s.fire("StartlightBegin"));
    while !race.over() && race.clock < max_time {
        race.scripted = true;
        // The autopilot takes your rider once the countdown is over, as
        // the game's `--auto` does.
        if player && pilot.is_none() && race.clock >= 0.0 {
            pilot = Some(ssx3_race::ai::Brain::new(&race.course.ai, &race.racers[0].board, 0));
        }
        let first = pilot.as_mut().map(|p| ssx3_race::race::pilot_input(p, &mut pilot_rand, &race, 0));
        let ev = race.step_words(world, &mut |k, state| match first {
            Some((i, t, reset)) if k == 0 => ssx3_rider::pad_word::pack(state, &i, &t, reset),
            _ => [0, 0],
        });
        scripts.with_rand(&mut race.rand, |s| {
            if ev.started {
                s.fire("StartgateOpen");
            }
        });
        // What the riders told the scripts' objects (a teeter's rails), then
        // activation around rider 0, as around the player, and the scripts'
        // tick; then what the riders touched raises its event 2, at the
        // start of the next riders' step.
        scripts.push_objects(world, race.racers.iter_mut().map(|r| &mut r.board));
        let riders: Vec<glam::Vec3> = race.racers.iter().map(|r| r.board.pos).collect();
        let you = race.racers[0].board.pos;
        scripts.with_rand(&mut race.rand, |s| {
            s.step_riders(&[you], &riders, Some(world));
            for (k, src, touch) in &ev.touches {
                s.touch_with(*src, *k, false, *touch);
            }
        });
        scripts.apply_effects(&mut race);
        for (k, landing) in ev.landings {
            wipeouts[k] += usize::from(landing == ssx3_rider::trick::Landing::Wipeout);
        }
        // Where each rider went down (a crash's start) and was put back.
        for (k, r) in race.racers.iter().enumerate() {
            let down = r.board.crash.map(|c| c.anim);
            if down.is_some() && downs[k].is_none() {
                downs[k] = Some(race.clock);
                log.push(format!("  {:6.1} s rider {k}: down at {:.0} m, {:.0} cm/s, anim {:#x}, at ({:.0}, {:.0}, {:.0})", race.clock, r.progress / 100.0, r.board.speed(), down.unwrap_or(0), r.board.pos.x, r.board.pos.y, r.board.pos.z));
            } else if down.is_none() && let Some(t) = downs[k].take() {
                log.push(format!("  {:6.1} s rider {k}: up after {:.1} s", race.clock, race.clock - t));
            }
        }
        for k in ev.reset {
            log.push(format!("  {:6.1} s rider {k}: reset to {:.0} m", race.clock, race.racers[k].progress / 100.0));
        }
    }
    for line in &log {
        println!("{line}");
    }
    for (place, k) in race.standings().into_iter().enumerate() {
        let r = &race.racers[k];
        let time = r.finished.map_or("did not finish".to_string(), |t| format!("{}:{:05.2}", (t / 60.0) as u32, t % 60.0));
        println!("{}. rider {k}: {time}, {} resets, {} wipeouts, {:.0} m, {} points, meter {:.0}%", place + 1, r.resets, wipeouts[k], r.progress / 100.0, r.tricks.score, r.tricks.meter * 100.0);
    }
    println!("simulated in {:.1?}", started.elapsed());
    Ok(())
}
