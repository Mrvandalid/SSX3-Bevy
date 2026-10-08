//! Rides a location's race line with the autopilot and prints how it went.
//! Collision comes from every location: races start in small neighbouring ones.
//!
//! ```text
//! ride-sim <bam.ssb> <location> [--time 400] [--csv out.csv] [--race]
//! ```
//! `--race` runs six riders from the grid instead (`ssx3_ride::race`), all on
//! autopilot, pacing themselves against rider 0, and prints the result.
//! `bam.psm` and `bam.phm` are read from beside `bam.ssb`. The CSV has one row
//! per step (`ssx3_ride::sim::Sample::csv`).

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use ssx3_formats::world::{World, names::Names};
use ssx3_ride::{board::Tuning, collide, line, sim};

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
    let usage = "usage: ride-sim <bam.ssb> <location> [--time 400] [--csv out.csv] [--race]";
    let ssb = PathBuf::from(args.next().ok_or(usage)?);
    let location: u8 = args.next().ok_or(usage)?.parse()?;
    let (mut max_time, mut csv, mut race) = (400.0, None, false);
    while let Some(flag) = args.next() {
        if flag == "--race" {
            race = true;
            continue;
        }
        let value = args.next().ok_or(usage)?;
        match flag.as_str() {
            "--time" => max_time = value.parse()?,
            "--csv" => csv = Some(PathBuf::from(value)),
            _ => return Err(usage.into()),
        }
    }
    let started = std::time::Instant::now();
    let w = World::load(&std::fs::read(&ssb)?, |_| true)?;
    let names = Names::parse(&std::fs::read(ssb.with_extension("psm"))?, &std::fs::read(ssb.with_extension("phm"))?)?;
    let mut world = collide::from_world(&w, &names);
    // The course's scripts: what they hide stops colliding.
    let mut scripts = ssx3_ride::scripted::Scripts::new(&w, |l| l == location);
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
        let anims = ssb.ancestors().nth(6).and_then(|x| ssx3_ride::anim::Library::load(&x.join("DATA/CHAR")));
        return run_race(&mut world, &mut scripts, anims, course, location, max_time);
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
    let anims = ssb.ancestors().nth(6).and_then(|x| ssx3_ride::anim::Library::load(&x.join("DATA/CHAR")));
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

fn run_race(world: &mut collide::CollisionWorld, scripts: &mut ssx3_ride::scripted::Scripts, anims: Option<ssx3_ride::anim::Library>, course: line::Course, location: u8, max_time: f32) -> Result<(), Box<dyn std::error::Error>> {
    use ssx3_ride::race::Race;
    let started = std::time::Instant::now();
    let mut race = Race::new(world, course, Tuning::default(), 6, false, 3.0);
    // The game's random numbers go on from where the start scripts left them.
    race.rand = scripts.rand;
    race.anims = anims.map(std::sync::Arc::new);
    // The game's riders (the player's Zoe and its five AI), and the event's
    // rival, who punches.
    for (r, name) in race.racers.iter_mut().zip(["zoe", "mac", "kaori", "moby", "elise", "psymon"]) {
        r.board.goofy = ssx3_ride::board::goofy(name);
        r.board.character = ssx3_ride::board::character(name).unwrap_or(0);
    }
    race.rival_character = ssx3_ride::rivals::course_code(world, location).map(|c| ssx3_ride::rivals::event_rival(&c, 4));
    let mut wipeouts = [0; 6];
    // The scripts draw from the race's random numbers (`native_random`).
    scripts.with_rand(&mut race.rand, |s| s.fire("StartlightBegin"));
    let mut bs: Vec<ssx3_ride::sound::BoardSounds> = race.racers.iter().enumerate().map(|(k, r)| ssx3_ride::sound::BoardSounds::start(&r.board, k == 0)).collect();
    let mut restarts = vec![std::collections::BTreeMap::<(u8, u16), u32>::new(); 6];
    let mut silent_runs = vec![0u32; 6];
    let mut last_vol = vec![0i32; 6];
    let mut flips = vec![0u32; 6];
    let mut was_ground = vec![false; 6];
    while !race.over() && race.clock < max_time {
        let ev = race.step(world, &ssx3_ride::board::Input::default(), &ssx3_ride::trick::TrickInput::default());
        for (k, r) in race.racers.iter().enumerate() {
            if r.board.physics_mode() == ssx3_ride::camera::Mode::Ground { bs[k].felt(&r.board); }
            bs[k].tick(&r.board, false);
            for l in &bs[k].loops { if l.restart { *restarts[k].entry((l.bank, l.slot)).or_default() += 1; } }
            let v = bs[k].loops.iter().map(|l| l.volume).max().unwrap_or(0);
            let ground = r.board.physics_mode() == ssx3_ride::camera::Mode::Ground;
            if (v == 0) != (last_vol[k] == 0) && ground && was_ground[k] { flips[k] += 1; if k == 1 && flips[k] < 12 { println!("  rider 1 tick {:.2}: vol {} -> {v}, press {:.3} lean {:.3} brake {:.3} speed {:.3}", race.clock, last_vol[k], bs[k].feel.press, bs[k].feel.lean, bs[k].feel.brake, bs[k].feel.speed); } }
            was_ground[k] = ground;
            if v == 0 { silent_runs[k] += 1; }
            last_vol[k] = v;
        }
        scripts.with_rand(&mut race.rand, |s| {
            if ev.started {
                s.fire("StartgateOpen");
            }
            for (k, src, touch) in &ev.touches {
                s.touch_with(*src, *k, false, *touch);
            }
        });
        scripts.apply_effects(&mut race);
        // The riders' weight on the scripts' rails, then activation around
        // rider 0, as around the player.
        scripts.rail_weights(world, race.racers.iter().filter_map(|r| r.board.rail.map(|g| (g.rail, g.s))));
        let riders: Vec<glam::Vec3> = race.racers.iter().map(|r| r.board.pos).collect();
        let you = race.racers[0].board.pos;
        scripts.with_rand(&mut race.rand, |s| s.step_riders(&[you], &riders, Some(world)));
        for (k, landing) in ev.landings {
            wipeouts[k] += usize::from(landing == ssx3_ride::trick::Landing::Wipeout);
        }
    }
    for k in 0..6 { let total: u32 = restarts[k].values().sum(); println!("rider {k}: {total} loop restarts over {:.0} s ({:?}); silent ticks {}, silent/sounding flips {}", race.clock, restarts[k].iter().take(6).collect::<Vec<_>>(), silent_runs[k], flips[k]); }
    for (place, k) in race.standings().into_iter().enumerate() {
        let r = &race.racers[k];
        let time = r.finished.map_or("did not finish".to_string(), |t| format!("{}:{:05.2}", (t / 60.0) as u32, t % 60.0));
        println!("{}. rider {k}: {time}, {} resets, {} wipeouts, {:.0} m, {} points, meter {:.0}%", place + 1, r.resets, wipeouts[k], r.progress / 100.0, r.tricks.score, r.tricks.meter * 100.0);
    }
    println!("simulated in {:.1?}", started.elapsed());
    Ok(())
}
