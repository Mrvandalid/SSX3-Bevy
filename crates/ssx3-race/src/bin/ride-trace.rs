//! Replays a trace of the game (`ssx3-probe trace`) through the port and
//! reports where they part (PLAN.md §4, *Verification*).
//!
//! ```text
//! ride-trace <bam.ssb> <location> <trace.csv> [--from TICK] [--ticks N] [--rider zoe] [--csv out.csv]
//! ```
//! The port's player starts from the trace's state at `--from` (else the
//! first tick riding after the gate or a reset, else the first riding): its position, velocity, frame, ground
//! normal, lean, time scale and the random state. Each tick after it, the
//! pad as the game sampled it goes through the game's button states and
//! input map (`data/config/input.map`, `ssx3_race::pad`) into the port, and
//! the port's rider is compared with the game's. The first tick off by more
//! than 1 cm or 5 cm/s names the code to look at. `--csv` writes both
//! sides every tick; `--left` gives the step the board last left the ground
//! for a trace without it. The save state beside the trace
//! (`<trace>.state.toml`, `ssx3_race::save_state`; or `--state FILE`)
//! sets up the race;
//! `--stats`, `--difficulty` and `--world-circuit` override its fields (for
//! a trace recorded without one). `--show FROM-TO` prints, each compared tick in
//! that range, the game's state, mode and layer-2 anim beside the port's
//! board flags and air anim (id, time). `--ulps K` prints rider K's (0 the
//! player) gaps to each row in floats (bit patterns apart, per lane:
//! velocity, place, normal; the frame and the ground's axes), and `--every`
//! resyncs every row on the snow, so each gap is one step's (with
//! `WALLS` set, `--ulps 0` also prints each row's last wall normal, port
//! beside game: `WALL tick state [port] [game]`)
//! (`docs/traces.md`, *Bit by bit*). With `TREEX` set the player's sphere
//! tree is compared with the game's in floats (`TREEX` lines, the rows
//! apart, with whether the blender's instances are the game's; `INSTS`
//! lists both); with `POSEX` (`=all` for every row) the game's own anim
//! layers are posed in the game's arithmetic and the bones compared
//! (`posex`). `--also LOCATION` adds that location's event's
//! locations, their collision and scripts (a trace that rode into
//! another event, `Options::streamed`). With `PADX` each step whose pad words, packed from the
//! samples, aren't the game's own (a trace with `pad_run…`) is printed;
//! with `OBONES=CM` each row where another rider's posed bone is off the
//! game's by more than CM; with `OBONEX` and `--ulps K` (K another rider)
//! each row where rider K's posed bones aren't the game's to the bit, each
//! bone's largest lane apart in floats; with `OINSTS=K,FROM,TO` rider K's
//! blender instances beside the game's (as `INSTS`) on those ticks. The
//! replay itself is `ssx3_race::replay`.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use ssx3_formats::world::{World, names::Names};
use ssx3_race::pad;
use ssx3_race::replay::{self, Options, Replay};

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
    let usage = "usage: ride-trace <bam.ssb> <location> <trace.csv> [--from TICK] [--ticks N] [--rider zoe] [--csv out.csv] [--left STEP] [--resync] [--every] [--ulps K] [--free K@TICK] [--alone] [--chop] [--size K=SIZE]... [--stats S0,...,S6] [--difficulty D] [--world-circuit KIND,TYPE,EVENT] [--state FILE] [--show FROM-TO] [--also LOCATION]... [--iso <SSX 3.iso>]";
    let mut args = std::env::args().skip(1);
    let mut ssb = PathBuf::from(args.next().ok_or(usage)?);
    let location: u8 = args.next().ok_or(usage)?.parse()?;
    let trace = PathBuf::from(args.next().ok_or(usage)?);
    let (mut opts, mut ticks, mut csv) = (Options::default(), usize::MAX, None);
    let (mut show, mut state, mut also) = (None, None, Vec::new());
    while let Some(flag) = args.next() {
        if flag == "--resync" || flag == "--alone" {
            *(if flag == "--resync" { &mut opts.resync } else { &mut opts.alone }) = true;
            continue;
        }
        if flag == "--every" {
            (opts.resync, opts.every) = (true, true);
            continue;
        }
        if flag == "--chop" {
            chop_rounding();
            continue;
        }
        let value = args.next().ok_or(usage)?;
        match flag.as_str() {
            "--from" => opts.from = Some(value.parse::<u32>()?),
            "--ulps" => opts.ulps = Some(value.parse::<usize>()?),
            "--iso" => ssb = ssx3_formats::data::install_iso(std::path::Path::new(&value), &ssb)?,
            "--free" => {
                let (k, t) = value.split_once('@').ok_or(usage)?;
                (opts.resync, opts.free) = (true, Some((k.parse()?, t.parse()?)));
            }
            "--ticks" => ticks = value.parse()?,
            "--rider" => opts.rider = value,
            "--csv" => csv = Some(PathBuf::from(value)),
            "--left" => opts.left = Some(value.parse::<i32>()?),
            "--show" => {
                let (a, b) = value.split_once('-').ok_or(usage)?;
                show = Some(a.parse::<u32>()?..=b.parse::<u32>()?);
            }
            "--stats" => {
                let points: Vec<u8> = value.split(',').map(str::parse).collect::<Result<_, _>>()?;
                opts.stats = Some(points.try_into().map_err(|_| usage)?);
            }
            "--difficulty" => opts.difficulty = Some(value.parse()?),
            "--state" => state = Some(PathBuf::from(value)),
            "--also" => also.push(value.parse::<u8>()?),
            "--world-circuit" => {
                let v: Vec<i32> = value.split(',').map(str::parse).collect::<Result<_, _>>()?;
                let [kind, event_type, event] = v[..] else { return Err(usage.into()) };
                opts.world_circuit = Some(ssx3_race::replay::WorldCircuit { kind: kind as u8, event_type: event_type as u8, event });
            }
            "--size" => {
                let (k, v) = value.split_once('=').ok_or(usage)?;
                opts.sizes.push((k.parse()?, v.parse()?));
            }
            _ => return Err(usage.into()),
        }
    }
    let rows = Arc::new(replay::parse(&std::fs::read_to_string(&trace)?)?);
    // The save state the trace was ridden with (`--state`, else the one
    // beside it); the flags above override its fields.
    opts.save = match &state {
        Some(p) => Some(ssx3_race::save_state::SaveState::load(p)?),
        None => ssx3_race::save_state::SaveState::beside(&trace)?,
    };
    match &opts.save {
        Some(s) => println!(
            "the save state ({}): set-up {:?}, stats {:?}, difficulty {:?}, rules {}, rivalries {}, collectables {}",
            s.source.as_deref().unwrap_or("?"),
            s.setup,
            s.stats,
            s.difficulty(),
            if s.rules.is_some() { "recorded" } else { "none" },
            if s.rivalries.is_some() { "recorded" } else { "a new career's" },
            s.collected.as_ref().map_or("none".into(), |m| format!("{} found", m.iter().map(|m| m.count_ones()).sum::<u32>())),
        ),
        None => println!("no save state beside the trace: a new career's Quick Play race"),
    }
    let w = World::load(&ssx3_formats::data::read(&ssb)?, |_| true)?;
    // The race's collision holds only its event's locations (and with
    // `--also`, another event's too, streamed in as the trace rode on).
    opts.locations = replay::race_locations(std::path::Path::new(&ssb), location);
    opts.arrivals = replay::race_arrivals(std::path::Path::new(&ssb), location);
    opts.streamed = replay::streamed_locations(std::path::Path::new(&ssb), &also);
    let mut names = Names::parse(&ssx3_formats::data::read(ssb.with_extension("psm"))?, &ssx3_formats::data::read(ssb.with_extension("phm"))?)?;
    names.locations = ssx3_formats::world::sdb::location_names(&ssx3_formats::data::read(ssb.with_extension("sdb"))?)?;
    let map_path = ssb.ancestors().nth(5).ok_or("no DATA folder above the world")?.join("CONFIG/INPUT.MAP");
    let map = pad::InputMap::parse(&ssx3_formats::data::read_to_string(&map_path)?);
    let anims = ssb.ancestors().nth(6).and_then(|x| ssx3_rider::anim::Library::load(&x.join("DATA/CHAR"))).map(Arc::new);
    let (mut replay, mut race, mut world) = Replay::new(&w, &names, location, Arc::clone(&rows), map, anims, &opts)?;
    let (start, others, resync) = (replay.start, replay.others, replay.resync);
    let s = &rows[start];
    println!("from tick {} (state {}, mode {}) at {:.0?}, {others} other riders", s.tick, s.state, s.mode, s.pos);
    let code = ssx3_rider::rivals::course_code(&world, location);
    println!("the course's event {code:?} (index {:?})", code.as_deref().and_then(ssx3_rider::stats::event_index));

    let mut out = match &csv {
        Some(p) => {
            let mut f = std::io::BufWriter::new(std::fs::File::create(p)?);
            writeln!(f, "tick,game_x,game_y,game_z,port_x,port_y,port_z,game_vx,game_vy,game_vz,port_vx,port_vy,port_vz,game_mode,port_mode,game_state,game_lean,port_lean,game_crouch,port_crouch,game_brake,port_brake,game_height,port_height,board_apart,game_aim,port_aim,game_pred_status,port_pred_status,game_pred_time,port_pred_time,game_pred_now,port_pred_now,game_board_x,game_board_y,game_board_z,port_board_x,port_board_y,port_board_z,game_fwd_x,game_fwd_y,game_fwd_z,game_up_x,game_up_y,game_up_z,port_lean_anim,game_pitch,port_pitch,game_align,port_align,game_absorb,port_absorb,game_surface,port_surface,game_normal_x,game_normal_y,game_normal_z,port_normal_x,port_normal_y,port_normal_z,port_fwd_x,port_fwd_y,port_fwd_z,port_up_x,port_up_y,port_up_z,game_cap,port_cap,game_meter,port_meter,game_boost,port_boost,game_bnormal_x,game_bnormal_y,game_bnormal_z,port_bnormal_x,port_bnormal_y,port_bnormal_z,port_drop")?;
            Some(f)
        }
        None => None,
    };
    let mut first: Option<u32> = None;
    let mut partings = 0;
    let mut ai: Vec<Apart> = (0..others).map(|_| Apart::default()).collect();
    let mut rand_apart: Option<String> = None;
    let mut rand_partings = 0;
    // Where each of the player's air state fields first parts from the
    // game's while both are in the air state, and how many air ticks do.
    let mut air_apart: [(Option<(u32, String)>, usize); 13] = Default::default();
    let mut air_ticks = 0;
    // The air state's anim (layer 2) against the game's: the ticks alike,
    // and the pairs (game, port) where they differ.
    let mut air_anims = (0, std::collections::BTreeMap::<(u16, u16), (usize, u32)>::new());
    // Layer 2 against the game's newest instance, by the game's state: rows,
    // the clip alike, and over those the time's and the weight's gaps.
    let mut layer2: std::collections::BTreeMap<u32, (usize, usize, f32, f32)> = std::collections::BTreeMap::new();
    // Layer 1 (overlays, reactions, glances) against the game's newest
    // instance: rows both empty, the clip alike (and the time's gap over
    // those), only the game's, only the port's, two clips; and where a
    // run of them apart starts (tick, game, port).
    let mut layer1 = ([0usize; 5], 0.0f32, Vec::<(u32, Option<usize>, Option<usize>)>::new(), true);
    let mut worst = (0.0f32, 0u32);
    let mut compared = 0;
    let mut score = ssx3_race::replay::Score::default();
    // The pose against the game's bones, by the game's state: each bone's
    // summed distance (cm, both from the rider's place) and the rows.
    let mut pose: std::collections::BTreeMap<u32, (Vec<f32>, usize, glam::Vec3)> = std::collections::BTreeMap::new();
    // The drawn rider's matrix against the game's, by state: the summed
    // angles (degrees) of the up and the forward, and the rows.
    let mut matrix: std::collections::BTreeMap<u32, (f32, f32, usize, f32)> = std::collections::BTreeMap::new();
    // The body's spheres against the game's sphere tree, by state: each
    // sphere's summed distance (cm, from each rider's place) and the rows.
    let mut spheres: std::collections::BTreeMap<u32, ([f32; 10], usize)> = std::collections::BTreeMap::new();
    // The other riders' spheres and posed board roots against the game's
    // (from a trace with their pose columns), by the game's state: the
    // spheres' and the board root's summed distances (cm, from each
    // rider's place; the board root's in the world) and the rows.
    let mut others_pose: std::collections::BTreeMap<u32, ([f32; 10], f32, glam::Vec3, usize)> = std::collections::BTreeMap::new();
    // The other riders' pose against their bones (a trace with
    // `r{slot}_bone…`, 2026-10-15 on), by the game's state, as the
    // player's: each bone's summed distance (cm, from each rider's place)
    // and the rows; and their drawn forward (`r{slot}_model_fwd`) against
    // the port's, the summed angles (degrees) and the rows.
    let mut others_bones: std::collections::BTreeMap<u32, (Vec<f32>, usize)> = std::collections::BTreeMap::new();
    let mut others_fwd: std::collections::BTreeMap<u32, (f32, usize)> = std::collections::BTreeMap::new();
    // Riding, the drawn matrix's place off the game's in the board's frame
    // (side, forward, up), by the game's lean in eighths and the stance
    // flag: summed, and the rows.
    let mut places: std::collections::BTreeMap<(bool, i32), (glam::Vec3, usize)> = std::collections::BTreeMap::new();
    for _ in 0..ticks {
        match replay.advance(&mut race, &mut world) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                println!("{e}: stopped there");
                score.stopped(replay.row().tick);
                break;
            }
        }
        let row = &rows[replay.at];
        let b = &race.racers[0].board;
        let mode = b.physics_mode() as u32;
        if let Some(f) = &mut out {
            writeln!(
                f,
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                row.tick,
                row.pos.x,
                row.pos.y,
                row.pos.z,
                b.pos.x,
                b.pos.y,
                b.pos.z,
                row.vel.x,
                row.vel.y,
                row.vel.z,
                b.vel.x,
                b.vel.y,
                b.vel.z,
                row.mode,
                mode,
                row.state,
                row.lean,
                b.smooth.lean.value,
                row.crouch,
                b.smooth.crouch.value,
                row.brake,
                b.smooth.brake.value,
                row.height,
                b.ground_mode.height,
                // How far the port's posed board root is from the game's.
                row.board.zip(b.drawn_board_place()).map_or(f32::NAN, |(g, q)| g.distance(q)),
                row.aim.unwrap_or(f32::NAN),
                b.ai.line_dir.map_or(f32::NAN, |d| d.y.atan2(d.x)),
                row.pred.map_or(-1, |p| p.0 as i64),
                b.landing.predictor.status,
                row.pred.map_or(f32::NAN, |p| p.1),
                b.landing.predictor.time,
                row.pred.map_or(f32::NAN, |p| p.2),
                b.landing.predictor.now,
                row.board.map_or(f32::NAN, |v| v.x),
                row.board.map_or(f32::NAN, |v| v.y),
                row.board.map_or(f32::NAN, |v| v.z),
                b.drawn_board_place().map_or(f32::NAN, |v| v.x),
                b.drawn_board_place().map_or(f32::NAN, |v| v.y),
                b.drawn_board_place().map_or(f32::NAN, |v| v.z),
                row.fwd.x,
                row.fwd.y,
                row.fwd.z,
                row.up.x,
                row.up.y,
                row.up.z,
                b.smooth.lean.anim,
                row.pitch.unwrap_or(f32::NAN),
                b.smooth.pitch.value,
                row.align.unwrap_or(f32::NAN),
                b.smooth.align.value,
                row.absorb.unwrap_or(f32::NAN),
                race.racers[0].anim.body,
                row.surface.map_or(-1, i32::from),
                b.ground.surface,
                row.normal.x,
                row.normal.y,
                row.normal.z,
                b.normal.x,
                b.normal.y,
                b.normal.z,
                b.heading.x,
                b.heading.y,
                b.heading.z,
                b.up.x,
                b.up.y,
                b.up.z,
                row.hidden.cap.unwrap_or(f32::NAN),
                b.boosts.cap,
                row.hidden.meter.unwrap_or(f32::NAN),
                race.racers[0].tricks.meter,
                row.hidden.boost.unwrap_or(f32::NAN),
                b.boosts.boost,
                row.hidden.board_normal.map_or(f32::NAN, |n| n[0]),
                row.hidden.board_normal.map_or(f32::NAN, |n| n[1]),
                row.hidden.board_normal.map_or(f32::NAN, |n| n[2]),
                b.ground.board_normal.x,
                b.ground.board_normal.y,
                b.ground.board_normal.z,
                b.ground_mode.drop
            )?;
        }
        // The comparison, and with --resync the game's state taken where
        // they part (`Replay::compare`).
        let Some(c) = replay.compare(&mut race, &world) else { continue };
        compared += 1;
        score.add(row, &c);
        // With POSEX set: the player's bones posed in the game's arithmetic
        // (`ssx3_rider::model`) from the game's own anim layers at the row,
        // against its bones, in floats (`POSEX` lines; `POSEX=all` every
        // row, else those apart).
        // With TREEX set: the player's sphere tree as the port posed it
        // against the game's, in floats (`TREEX` lines, those apart).
        if std::env::var_os("TREEX").is_some() && let Some(tree) = race.racers[0].board.posed.tree && row.tree.len() == 10 {
            let key = |x: f32| if x.to_bits() >> 31 == 1 { -i64::from(x.to_bits() & 0x7FFF_FFFF) } else { i64::from(x.to_bits()) };
            let gaps: Vec<i64> = tree.iter().zip(&row.tree).map(|(p, g)| [key(p.x) - key(g.x), key(p.y) - key(g.y), key(p.z) - key(g.z)].iter().map(|v| v.abs()).max().unwrap_or(0)).collect();
            if gaps.iter().any(|&g| g != 0) {
                // Whether the port's blender instances (those of weight
                // 0.03 or more) are the game's, bit for bit.
                let same = race.anims.as_ref().map(|lib| {
                    let bank = lib.bank();
                    let port: Vec<(u8, usize, u32, u32)> = race.racers[0].anim.insts(lib, &bank).iter().filter(|x| x.weight >= 0.03).map(|x| (x.layer, x.clip, x.time.to_bits(), x.weight.to_bits())).collect();
                    let mut game = Vec::new();
                    for (l, layer) in row.layers.iter().enumerate() {
                        for inst in layer.iter().flatten() {
                            for sc in inst.clips.iter().filter(|c| c.4) {
                                let w = game_weight(inst, sc, l);
                                if w >= 0.03 {
                                    game.push((3 - l as u8, sc.0 as usize, sc.1.to_bits(), w.to_bits()));
                                }
                            }
                        }
                    }
                    let clips = |v: &Vec<(u8, usize, u32, u32)>| v.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>();
                    let times = |v: &Vec<(u8, usize, u32, u32)>| v.iter().map(|x| x.2).collect::<Vec<_>>();
                    let full = row.layers.iter().any(|l| l[2].is_some());
                    if port == game { "same" } else if full && port.len() > game.len() { "more" } else if clips(&port) != clips(&game) { "clips" } else if times(&port) != times(&game) { "time" } else { "weight" }
                });
                println!("TREEX {} state {} {:?} insts {}", row.tick, row.state, gaps, same.unwrap_or("?"));
                if std::env::var_os("INSTS").is_some() && let Some(lib) = race.anims.as_ref() {
                    let bank = lib.bank();
                    for x in race.racers[0].anim.insts(lib, &bank) {
                        println!("    port layer {} clip {} time {:e} weight {:e} mirror {} rot {:?}", x.layer, x.clip, x.time, x.weight, x.mirror, x.rot);
                    }
                    for (l, layer) in row.layers.iter().enumerate() {
                        for inst in layer.iter().flatten() {
                            for sc in inst.clips.iter().filter(|c| c.4) {
                                println!("    game layer {} clip {} time {:e} weight {:e} (inst {:e} sub {:e})", 3 - l, sc.0, sc.1, game_weight(inst, sc, l), inst.fade[0], sc.3);
                            }
                        }
                    }
                }
            }
        }
        if let Ok(spec) = std::env::var("OINSTS") {
            let v: Vec<u32> = spec.split(',').filter_map(|s| s.parse().ok()).collect();
            if let (&[k, a, b], Some(lib)) = (&v[..], race.anims.as_ref()) && (a..=b).contains(&row.tick) && let Some(o) = row.others.get(k as usize - 1) {
                let bank = lib.bank();
                println!("OINSTS {}", row.tick);
                for x in race.racers[k as usize].anim.insts(lib, &bank) {
                    println!("    port layer {} clip {} time {:e} weight {:e} mirror {} rot {:?}", x.layer, x.clip, x.time, x.weight, x.mirror, x.rot);
                }
                for (l, layer) in o.layers.iter().enumerate() {
                    for inst in layer.iter().flatten() {
                        for sc in inst.clips.iter().filter(|c| c.4) {
                            println!("    game layer {} clip {} time {:e} weight {:e} (inst {:e} sub {:e})", 3 - l, sc.0, sc.1, game_weight(inst, sc, l), inst.fade[0], sc.3);
                        }
                    }
                }
            }
        }
        if let Some(how) = std::env::var_os("POSEX") {
            posex(&race, row, rows.get(replay.at.wrapping_sub(1)), how == "all");
        }
        for (k, o) in row.others.iter().enumerate() {
            let Some(r) = race.racers.get(k + 1) else { continue };
            let game = row.other_bones.get(k).filter(|b| !b.is_empty());
            if let Some(port) = game.and_then(|g| race.anims.as_ref().and_then(|lib| lib.bones(&r.anim, &r.board)).filter(|p| g.len() >= p.len())) {
                let g = game.unwrap();
                let (sums, rows) = others_bones.entry(o.seen.state).or_insert_with(|| (vec![0.0; port.len()], 0));
                for (i, p) in port.iter().enumerate().take(sums.len()) {
                    sums[i] += (g[i] - o.seen.pos).distance(*p);
                }
                *rows += 1;
                // `OBONES=CM`: each row whose worst bone is off by more.
                if let Some(cm) = std::env::var("OBONES").ok().and_then(|v| v.parse::<f32>().ok()) {
                    let (i, d) = port.iter().enumerate().map(|(i, p)| (i, (g[i] - o.seen.pos).distance(*p))).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
                    if d > cm {
                        println!("OBONES {} rider {} state {} bone {i} {d:.2} cm", row.tick, k + 1, o.seen.state);
                    }
                }
            }
            if let (Some((_, fwd)), Some(q)) = (o.model, r.board.posed.model_rot) {
                let e = others_fwd.entry(o.seen.state).or_default();
                (e.0, e.1) = (e.0 + fwd.dot(q * glam::Vec3::Y).clamp(-1.0, 1.0).acos().to_degrees(), e.1 + 1);
            }
            let (Some(tree), Some(body), Some(gb), Some(pb)) = (o.tree, r.board.posed.body, o.board, r.board.drawn_board_place()) else { continue };
            let e = others_pose.entry(o.seen.state).or_insert(([0.0; 10], 0.0, glam::Vec3::ZERO, 0));
            for ((sum, g), p) in e.0.iter_mut().zip(tree).zip(body) {
                *sum += (g - o.seen.pos).distance(p);
            }
            // The port's board root off the game's, each from its rider's
            // place, in the game's frame (side, forward, up).
            let miss = (pb - r.board.pos) - (gb - o.seen.pos);
            let side = o.seen.fwd.cross(o.seen.up).normalize_or_zero();
            (e.1, e.2, e.3) = (e.1 + gb.distance(pb), e.2 + glam::Vec3::new(miss.dot(side), miss.dot(o.seen.fwd), miss.dot(o.seen.up)), e.3 + 1);
        }
        // After the resync: the frame, lean and pitch are the game's, the
        // anims' pose the port's.
        if let Some(port) = race.anims.as_ref().and_then(|lib| lib.bones(&race.racers[0].anim, &race.racers[0].board)).filter(|p| row.bones.len() >= p.len()) {
            // Riding, split by whether the game's layer 1 plays (an overlay).
            let key = if row.state == 0 && row.inst1.is_some_and(|i| i.is_some()) { 100 } else { row.state };
            let (sums, rows, hips) = pose.entry(key).or_insert_with(|| (vec![0.0; port.len()], 0, glam::Vec3::ZERO));
            for (i, o) in port.iter().enumerate() {
                sums[i] += (row.bones[i] - row.pos).distance(*o);
            }
            *rows += 1;
            // The hips' miss in the board's frame: side, forward, up.
            let b = &race.racers[0].board;
            let miss = port[0] - (row.bones[0] - row.pos);
            let side = b.heading.cross(b.normal).normalize_or_zero();
            *hips += glam::Vec3::new(miss.dot(side), miss.dot(b.heading), miss.dot(b.normal));
            if show.as_ref().is_some_and(|s| s.contains(&row.tick)) {
                let d: Vec<f32> = port.iter().enumerate().map(|(i, o)| (row.bones[i] - row.pos).distance(*o)).collect();
                let worst = d.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or((0, 0.0), |(i, v)| (i, *v));
                let world = b.pos + port[0] - row.bones[0];
                println!("    pose: mean {:.1} cm, hips (side, forward, up) ({:.1}, {:.1}, {:.1}), worst bone {} {:.1} cm, hips in the world {:.1} cm", d.iter().sum::<f32>() / d.len() as f32, miss.dot(side), miss.dot(b.heading), miss.dot(b.normal), worst.0, worst.1, world.length());
                if std::env::var_os("CLIPS").is_some() {
                    let c = &race.racers[0].anim.clips;
                    println!("    layer 2: current {:?} weight {} fade in {}; fading {:?}", c.current, c.weight, c.fade_in, c.fading);
                }
                if std::env::var_os("BONES").is_some() {
                    let d: Vec<String> = d.iter().map(|v| format!("{v:.0}")).collect();
                    println!("    bones: {}", d.join(" "));
                }
            }
        }
        if let (Some(up), Some((_, fwd)), Some(q)) = (row.drawn, row.model, race.racers[0].board.posed.model_rot) {
            let angle = |a: glam::Vec3, b: glam::Vec3| a.dot(b).clamp(-1.0, 1.0).acos().to_degrees();
            let m = matrix.entry(row.state).or_default();
            (m.0, m.1, m.2) = (m.0 + angle(up, q * glam::Vec3::Z), m.1 + angle(fwd, q * glam::Vec3::Y), m.2 + 1);
            if let (Some(p), Some(at)) = (row.model_pos, race.racers[0].board.posed.model_at) {
                m.3 += p.distance(at);
                let bd = &race.racers[0].board;
                let off = at - p;
                if row.state == 0 && off.length() < 100.0 {
                    let side = bd.heading.cross(bd.normal).normalize_or_zero();
                    let e = places.entry((row.flag == Some(true), ((row.lean * 4.0).floor() as i32).clamp(-4, 3))).or_insert((glam::Vec3::ZERO, 0));
                    (e.0, e.1) = (e.0 + glam::Vec3::new(off.dot(side), off.dot(bd.heading), off.dot(bd.normal)), e.1 + 1);
                }
            }
        }
        if let Some(body) = race.racers[0].board.posed.body.filter(|_| row.tree.len() == 10) {
            // Riding, also by the game's lean in quarters (keys 200–203).
            let lean = 200 + ((row.lean.abs() * 4.0) as u32).min(3);
            let keys = if row.state == 0 { vec![row.state, lean] } else { vec![row.state] };
            for key in keys {
                let s = spheres.entry(key).or_insert(([0.0; 10], 0));
                for ((sum, game), port) in s.0.iter_mut().zip(&row.tree).zip(body) {
                    *sum += (*game - row.pos).distance(port);
                }
                s.1 += 1;
            }
        }
        let (dp, dv, mode) = (c.player.dp, c.player.dv, c.player.mode);
        if dp > worst.0 {
            worst = (dp, row.tick);
        }
        if first.is_none() && c.player.apart {
            first = Some(row.tick);
            println!(
                "first apart at tick {} (+{}): position off {dp:.2} cm, velocity off {dv:.2} cm/s, mode game {} port {mode}, game state {}",
                row.tick,
                row.tick - s.tick,
                row.mode,
                row.state
            );
            println!("  game pos {:.1?} vel {:.1?}", row.pos, row.vel);
            println!("  port pos {:.1?} vel {:.1?}", c.port_pos, c.port_vel);
        }
        if c.player.resynced {
            partings += 1;
            if partings <= 40 {
                if c.on_rail {
                    println!("  {} apart: {dp:.1} cm, {dv:.1} cm/s, mode game 4 port {mode}, game state {}; resynced on the rail", row.tick, row.state);
                } else {
                    println!("  {} apart: {dp:.1} cm, {dv:.1} cm/s, mode game {} port {mode}, game state {}; resynced", row.tick, row.mode, row.state);
                }
            }
        }
        // The player's air state against the game's (state 5, the port in
        // the air and not falling).
        let b = &race.racers[0].board;
        if show.as_ref().is_some_and(|s| s.contains(&row.tick)) {
            if let Some((point, st)) = row.ground_hit {
                println!("    ground: point off {:.4?} (along the normal {:.4}), patch port {:?} game {st:?}, height port {:.4} game {:.4}", b.ground.point - point, (b.ground.point - point).dot(row.normal), b.ground.patch, b.ground_mode.height, row.height);
            }
            let t = &race.racers[0].tricks;
            let flags = [(b.grounded, "ground"), (b.fall.falling, "falling"), (b.states.crouch_air, "crouch"), (b.rail.is_some(), "rail"), (b.rails.off.is_some(), "rail_off"), (b.anim.wobble.is_some(), "wobble"), (b.crash.is_some(), "crash"), (t.anim.is_some(), "grab"), (t.uber_grind.is_some(), "uber")];
            let mut on: Vec<String> = flags.iter().filter(|f| f.0).map(|f| f.1.to_string()).collect();
            if let Some(k) = b.crash {
                on.push(format!("{:#X}", k.anim));
            }
            // The lost board, off the rider's root.
            if let Some(l) = b.lost_board {
                on.push(format!("board off {:.0} v {:.0} spin {:.1}", l.pos - b.pos, l.vel, l.spin.length()));
            }
            if b.fall.falling {
                on.push(format!("wait {} capture {:?} lead {:?} attacks {} attacking {}", b.fall.wait, b.fall.grab, b.fall.lead, b.fall.attacks, b.states.attacking));
            }
            // The playing motion's mirror against the stance flag, when apart.
            let mirror = race.racers[0].anim.clips.current.mirror;
            if mirror != b.stance() {
                on.push(format!("mirror {} stance {}", u8::from(mirror), u8::from(b.stance())));
            }
            // The last wall's normal (`+0x3E0`, fading), the port's and the
            // game's, while either is fresh.
            let game_wall = row.last_wall.unwrap_or(glam::Vec3::ZERO);
            if b.contacts.last_wall.length() > 0.5 || game_wall.length() > 0.5 {
                on.push(format!("wall port ({:.2}, {:.2}, {:.2}) game ({:.2}, {:.2}, {:.2})", b.contacts.last_wall.x, b.contacts.last_wall.y, b.contacts.last_wall.z, game_wall.x, game_wall.y, game_wall.z));
            }
            // The drawn matrix's up and forward against the game's (°).
            let angle = |a: glam::Vec3, b: glam::Vec3| a.dot(b).clamp(-1.0, 1.0).acos().to_degrees();
            let matrix = match (row.drawn, row.model, b.posed.model_rot) {
                (Some(up), Some((_, fwd)), Some(q)) => {
                    let side = b.heading.cross(b.normal).normalize_or_zero();
                    let place = row.model_pos.zip(b.posed.model_at).map_or(String::new(), |(g, p)| {
                        let o = p - g;
                        format!(" place {:.1} cm ({:.1}, {:.1}, {:.1})", g.distance(p), o.dot(side), o.dot(b.heading), o.dot(b.normal))
                    });
                    format!(" | matrix {:.1}° {:.1}°{place}", angle(up, q * glam::Vec3::Z), angle(fwd, q * glam::Vec3::Y))
                }
                _ => String::new(),
            };
            // Layer 2: the game's newest instance and the one before (clip
            // time weight), the port's current clip and the fading ones.
            let inst = |i: Option<replay::Instance>| i.map_or("-".into(), |i| format!("{} {:.3} {:.2}", i.clips[0].0, i.clips[0].1, i.fade[0]));
            let c = &race.racers[0].anim.clips;
            let fading: Vec<String> = c.fading.iter().map(|f| format!("{} {:.2}", f.playing.clip, f.weight)).collect();
            let mut layers = if row.inst2[0].is_some() {
                format!(" | game L2 [{}] [{}] port [{} {:.3} {:.2}] [{}]", inst(row.inst2[0]), inst(row.inst2[1]), c.current.clip, c.current.time, c.weight, fading.join(", ")) + &if std::env::var_os("LANDING").is_some() { format!(" landing {:?} {:?} {:?} gt {:.3} plays {} align {:.2}", b.anim.landing_clip, b.anim.landing_id, b.anim.landing_anim, b.ground_time, b.landing_plays(), b.smooth.align.value) } else { String::new() }
            } else {
                format!(" | port [{} {:.3} {:.2}] [{}] crouch {:.3} charge {:.3}", c.current.clip, c.current.time, c.weight, fading.join(", "), b.smooth.crouch.value, b.charge)
            };
            // Layer 1: the game's newest instance; the port's reaction or
            // glance (its weight `+0x94` fading out), its overlays (clip
            // time weight, `out` fading out), and the reaction asked for
            // (kind, seconds since).
            if let Some(i1) = row.inst1 {
                let r = c.reaction.map_or("-".into(), |r| format!("{} {:.3}{}", r.clip, r.time, r.out.map_or(String::new(), |(w, _)| format!(" out {w:.2}"))));
                let r = c.overlays.iter().fold(r, |r, o| format!("{r} overlay {} {:.3} {:.2}{}", o.clip, o.time, o.weight, if o.out { " out" } else { "" }));
                let r = match b.fight {
                    Some(f) => format!("{r} fight {:#X} {:.3} w {:.2}{}{}", f.anim, f.time, f.weight(), if f.frozen { " held" } else { "" }, f.hold.map_or(String::new(), |h| format!(" over {:#X} {:.3} w {:.2}", h.anim, h.time, h.weight))),
                    None => r,
                };
                let asked = t.reaction.map_or("-".into(), |p| format!("{} {:.3}", p.kind, p.age));
                layers += &format!(" | game L1 [{}] port [{r}] asked [{asked}] timer {:.3}", inst(i1), race.racers[0].glance.timer);
            }
            // With SPHERES set: the two colliding spheres (lower spine and
            // head), the game's (its tree) and the port's, in the world.
            if std::env::var_os("SPHERES").is_some() && let Some(body) = b.posed.body && row.tree.len() >= 2 {
                let tree = &row.tree;
                for k in 0..2 {
                    let p = b.pos + body[k];
                    println!("    sphere {k}: game ({:.1}, {:.1}, {:.1}) port ({:.1}, {:.1}, {:.1}) off {:.1} cm", tree[k].x, tree[k].y, tree[k].z, p.x, p.y, p.z, p.distance(tree[k]));
                }
            }
            // The riders near the player (within 4 m in the game): the
            // distance between the positions in the game and the port, the
            // port's rider off the game's, its state, and the gap between
            // the port's two bodies (nearest spheres, less their radii; a
            // contact below 0).
            for (k, o) in row.others.iter().enumerate() {
                let Some(r) = race.racers.get(k + 1) else { continue };
                let gd = row.pos.distance(o.seen.pos);
                if gd > 400.0 {
                    continue;
                }
                let spheres = |bd: &ssx3_rider::board::Board| -> Vec<(glam::Vec3, f32)> {
                    bd.posed.body.map_or_else(Vec::new, |body| body.iter().zip(ssx3_rider::pose::SPHERES).map(|(c, (_, rad))| (bd.pos + *c, rad)).collect())
                };
                let (sa, sb) = (spheres(b), spheres(&r.board));
                let gap = sa.iter().flat_map(|&(ca, ra)| sb.iter().map(move |&(cb, rb)| ca.distance(cb) - ra - rb)).fold(f32::INFINITY, f32::min);
                println!(
                    "    rider {}: game {:.0} cm port {:.0} cm, off {:.0} cm, game state {} port {}, bodies' gap {:.1} cm",
                    k + 1,
                    gd,
                    b.pos.distance(r.board.pos),
                    r.board.pos.distance(o.seen.pos),
                    o.seen.state,
                    if r.board.crash.is_some() { "crash" } else if r.board.grounded { "ground" } else { "air" },
                    gap
                );
            }
            // With SUBCLIPS set: the game's newest layer-2 instance's
            // sub-clips (clip time weight, active ones) and the port's blend
            // pair (first, second, first's weight).
            if std::env::var_os("SUBCLIPS").is_some() && let Some(i) = row.inst2[0] {
                let g: Vec<String> = i.clips.iter().filter(|c| c.4).map(|c| format!("{} {:.3} {:.2}", c.0, c.1, c.3)).collect();
                let p = c.current.blend.map(|m| m.pair(&race.racers[0].anim.inputs));
                println!("    sub-clips game [{}] port {:?} anim lean {:.3} game {:.3}", g.join(", "), p, race.racers[0].anim.inputs.anim, row.hidden.lean_anim.map_or(f32::NAN, |l| l[0]));
            }
            if std::env::var_os("AIR_DEBUG").is_some() && let Some(g) = row.air {
                let p: Vec<String> = race.racers[0].tricks.rotation.recorded().iter().map(|(_, v)| format!("{v:?}")).collect();
                let gs: Vec<String> = g.iter().map(|v| format!("{v:?}")).collect();
                println!("    AIR game [{}]
        port [{}] trick_boost {} speed_boost {}", gs.join(" "), p.join(" "), b.boosts.trick_boost, b.boosts.speed_boost);
            }
            println!(
                "  {} game state {} mode {} anim {} | port {} anim {}{matrix}{layers}",
                row.tick,
                row.state,
                row.mode,
                row.layer2.map_or("?".into(), |a| format!("{a:#X}")),
                on.join(","),
                t.air_anim.map_or("-".into(), |a| format!("{:#X} {:.3}", a.id, a.time))
            );
        }
        if let (Some(game), Some(lib)) = (row.inst2[0], race.anims.as_ref()) {
            // After the step's end has chosen: an anim started in the
            // post-step shows at the game's row, one the next state step
            // starts a row early.
            let (current, weight) = (race.racers[0].anim.clips.current, race.racers[0].anim.clips.weight);
            let e = layer2.entry(row.state).or_default();
            e.0 += 1;
            if game.clips[0].0 as usize == current.clip {
                // The port's time from its start, wrapped for a loop.
                let length = ssx3_rider::anim::clip_length(&lib.bank(), current.clip);
                let t = if current.looping && length > 0.0 { current.time.rem_euclid(length) } else { current.time };
                e.1 += 1;
                e.2 += (t - game.clips[0].1).abs();
                e.3 += (weight - game.fade[0]).abs();
            }
        }
        if let Some(inst) = row.inst1 {
            let game = inst.map(|i| (i.clips[0].0 as usize, i.clips[0].1));
            let r = &race.racers[0];
            // The port's before the resync took the game's: newest a
            // reaction not fading out, else an overlay (one started over a
            // reaction fades it out), else a punch or block.
            let reaction = r.anim.clips.reaction.filter(|x| x.out.is_none() || r.anim.clips.overlays.is_empty());
            let port = match c.layer1 {
                Some((_, before)) => before.map(|clip| (clip, f32::NAN)),
                None => reaction.map(|x| (x.clip, x.time)),
            }
            .or(r.anim.clips.overlays.first().map(|o| (o.clip, o.time)))
            .or(r.anim.inputs.fight[0].map(|f| (f.0, f.1)));
            let k = match (game, port) {
                (None, None) => 0,
                (Some(g), Some(p)) if g.0 == p.0 => {
                    layer1.1 += (g.1 - p.1).abs();
                    1
                }
                (Some(g), Some(p)) if p.1.is_nan() && g.0 == p.0 => 1,
                (Some(_), None) => 2,
                (None, Some(_)) => 3,
                _ => 4,
            };
            layer1.0[k] += 1;
            if k >= 2 && layer1.3 && layer1.2.len() < 16 {
                layer1.2.push((row.tick, game.map(|g| g.0), port.map(|p| p.0)));
            }
            layer1.3 = k < 2;
        }
        if let Some(g) = row.air.filter(|_| row.state == 5 && !b.grounded && !b.fall.falling && b.crash.is_none()) {
            air_ticks += 1;
            if let (Some(game), Some(port)) = (row.layer2, race.racers[0].tricks.air_anim.filter(|_| race.racers[0].tricks.anim.is_none())) {
                if game == port.id {
                    air_anims.0 += 1;
                } else {
                    air_anims.1.entry((game, port.id)).or_insert((0, row.tick)).0 += 1;
                }
            }
            for (i, &(name, v)) in race.racers[0].tricks.rotation.recorded().iter().enumerate() {
                // The game's sub-state 3 (a grab playing) isn't the rotation's.
                if i == 0 && g[0] >= 2.0 {
                    continue;
                }
                if (g[i] - v).abs() > 2e-3 * g[i].abs().max(1.0) {
                    let a = &mut air_apart[i];
                    a.1 += 1;
                    a.0.get_or_insert_with(|| (row.tick, format!("{name} (game {} port {v})", g[i])));
                }
            }
        }
        // The random state against the game's: where it first parts, and
        // how many draws each made since the last row; with --resync each
        // parting is listed (the port has taken the game's state).
        if let Some(r) = &c.rand {
            let at = format!("tick {}: since the last row the port drew {}, the game {}", row.tick, r.port.map_or("?".into(), |n| n.to_string()), r.game.map_or("?".into(), |n| n.to_string()));
            if resync {
                rand_partings += 1;
                if rand_partings <= 40 || show.as_ref().is_some_and(|s| s.contains(&row.tick)) {
                    let drawn: Vec<String> = r.draws.iter().map(|&(t, k, site, n)| if k == usize::MAX { format!("{t} {site} {n}") } else { format!("{t} rider {k} {site} {n}") }).collect();
                    // The riders whose physics mode isn't the game's.
                    let off: Vec<String> = r.off.iter().map(|(k, state, mode, port)| format!("rider {k} state {state} mode {mode} port {port}")).collect();
                    println!("  random state apart at {at}; resynced (the port's: {}){}", drawn.join(", "), if off.is_empty() { String::new() } else { format!("; {}", off.join(", ")) });
                }
            }
            rand_apart.get_or_insert(at);
        }
        // The other riders: the first parting of each, the furthest apart,
        // and with --resync how many times each took the game's state.
        for (k, (o, p)) in row.others.iter().zip(&c.others).enumerate() {
            let (dp, dv, mode) = (p.dp, p.dv, p.mode);
            // `--free K@T`: rider K's own run from T, a line a row beside
            // the game's (state, mode, layer-2 anim, crash phase and
            // meter; place, speed).
            if opts.free.is_some_and(|(f, t)| f == k + 1 && row.tick >= t) {
                let b = &race.racers[k + 1].board;
                let crash = b.crash.map(|c| format!("{:?} {:#x} {:.3} r{:.2}", c.phase, c.anim, c.time, c.recover));
                let g = &o.seen;
                println!(
                    "FREE {} game st {} m {} anim {:?} crash {:?} rec {:?} pos {:.0?} spd {:.0} | port m {mode} {} pos {:.0?} spd {:.0} | apart {dp:.1} cm, fwd {:.2}°, up {:.2}°, normal z game {:.4} port {:.4}",
                    row.tick,
                    g.state,
                    g.mode,
                    g.anim.map(|a| format!("{a:#x}")),
                    g.objects.crash,
                    g.objects.recover.map(|r| (r * 1000.0).round() / 1000.0),
                    g.pos,
                    g.vel.length(),
                    crash.unwrap_or_else(|| if b.grounded { "ground".into() } else { "air".into() }),
                    b.pos,
                    b.vel.length(),
                    b.heading.angle_between(g.fwd).to_degrees(),
                    b.up.angle_between(g.up).to_degrees(),
                    g.normal.z,
                    b.normal.z,
                );
            }
            let a = &mut ai[k];
            if dp > a.worst.0 {
                a.worst = (dp, row.tick);
            }
            if p.apart && a.first.is_none() {
                a.first = Some(format!("tick {}: {dp:.2} cm, {dv:.2} cm/s, mode game {} port {mode}, game state {}", row.tick, o.seen.mode, o.seen.state));
            }
            // With OTHER=k, rider k at each row of the shown span.
            if show.as_ref().is_some_and(|s| s.contains(&row.tick)) && std::env::var("OTHER").ok().and_then(|v| v.parse::<usize>().ok()) == Some(k + 1) {
                let b = &race.racers[k + 1].board;
                let port = if b.crash.is_some() { "crash" } else if b.rail.is_some() { "rail" } else if b.grounded { "ground" } else { "air" };
                let (d, anim) = (b.pos - o.seen.pos, b.crash.map(|c| c.anim));
                let drawn = ssx3_rider::crash::Axes::drawn(b.rail_model_heading(), b.up, b.air.drawn[0], b.air.drawn[1], b.air.drawn_share).up;
                println!("    other {}: drawn up {drawn:.3} ({:.2}, {:.2}, share {:.2}) heading {:.6} game fwd {:.6} line {:.6?}", k + 1, b.air.drawn[0], b.air.drawn[1], b.air.drawn_share, b.heading, o.seen.fwd, b.ai.line_dir);
                let pr = &b.landing.predictor;
                println!("    other {}: predictor port ({}, {:.6}, {:.6}) game {:?}", k + 1, pr.status, pr.time, pr.now, o.seen.pred);
                if std::env::var_os("INSTBITS").is_some() {
                    println!("    other {}: exact drawn {:?} share {:?} rates {:?} game {:?} pitch {:?} game {:?} lean {:?} brake {:?} posed drawn up {:?}", k + 1, b.air.drawn, b.air.drawn_share, race.racers[k + 1].tricks.rotation.rate, o.seen.hidden.ground_spin, b.smooth.pitch, o.seen.hidden.pitch, b.smooth.lean.value, b.smooth.brake.value, b.posed.drawn_up);
                }
                let x = &race.racers[k + 1];
                println!("    other {}: air anim port {:?} (layer 2 clip {} at {:.4}) game anim {:?}; hips from the place port {:.2?} game {:.2?}", k + 1, x.tricks.air_anim.map(|a| a.id), x.anim.clips.current.clip, x.anim.clips.current.time, o.seen.anim, b.posed.hips.map(|h| h.0 + b.pos - b.posed.at), o.hips.map(|h| h - o.seen.pos));
                println!("    other {}: riding {} glance timer port {:.4} game {:?} layer 1 {:?} {:?} crouch_air {} press {} finish {:?} finished {:?} reset {} stall {} wobble {} asked {:?} lean anim {:.4}", k + 1, b.states.riding_state,racer_glance(&race.racers[k + 1]), o.glance, race.racers[k + 1].anim.clips.reaction.as_ref().map(|r| (r.clip, r.time, r.out)), race.racers[k + 1].anim.clips.overlays.iter().map(|o| (o.clip, o.weight, o.out)).collect::<Vec<_>>(), b.states.crouch_air, b.press, b.finish.is_some(), race.racers[k + 1].finished, b.reset.is_some(), b.stall.is_some(), b.anim.wobble.is_some(), race.racers[k + 1].tricks.reaction, b.smooth.lean.anim);
                println!(
                    "    other {}: lean port {:.4} game {:.4} (aim {:.4}/{:.4} game {:?}) crouch {:.4}/{:.4} brake {:.4}/{:.4} cap {:.2} game {:?}",
                    k + 1,
                    b.smooth.lean.value,
                    o.seen.lean,
                    b.smooth.lean.target,
                    b.smooth.lean.rate,
                    o.seen.hidden.lean,
                    b.smooth.crouch.value,
                    o.seen.crouch,
                    b.smooth.brake.value,
                    o.seen.brake,
                    b.boosts.cap,
                    o.seen.hidden.cap
                );
                println!("    other {}: board root port {:.1?} game {:.1?} (from the place: port {:.1?} game {:.1?}); absorption port {:.4} (next tick's) game {:?}", k + 1, b.drawn_board_place(), o.board, b.drawn_board_place().map(|p| p - b.pos), o.board.map(|g| g - o.seen.pos), race.racers[k + 1].anim.body, o.seen.hidden.absorb);
                if let ssx3_race::race::Control::Ai(brain) = &race.racers[k + 1].control {
                    let d = brain.path_dir();
                    println!("    other {}: path along port {:.3} game {:?} heading port {:.6} target {:?}", k + 1, brain.s, o.path, d.y.atan2(d.x), brain.target);
                }
                // The blender's instances, the port's against the game's
                // (its layers, `det-e.csv` on): layer clip time weight.
                if o.layers.iter().flatten().any(Option::is_some) && let Some(lib) = race.anims.as_ref() {
                    let bank = lib.bank();
                    let port: Vec<(u8, usize, f32, f32)> = race.racers[k + 1].anim.insts(lib, &bank).iter().map(|x| (x.layer, x.clip, x.time, x.weight)).collect();
                    let mut game = Vec::new();
                    for (l, layer) in o.layers.iter().enumerate() {
                        for inst in layer.iter().flatten() {
                            for sc in inst.clips.iter().filter(|c| c.4) {
                                game.push((3 - l as u8, sc.0 as usize, sc.1, game_weight(inst, sc, l)));
                            }
                        }
                    }
                    // Bit for bit, those the blender keeps (0.03 and over).
                    let kept = |v: &[(u8, usize, f32, f32)]| v.iter().filter(|x| x.3 >= 0.03).map(|x| (x.0, x.1, x.2.to_bits(), x.3.to_bits())).collect::<Vec<_>>();
                    let show = |v: &[(u8, usize, f32, f32)]| v.iter().map(|x| if std::env::var_os("INSTBITS").is_some() { format!("{} {} {:e} {:e}", x.0, x.1, x.2, x.3) } else { format!("{} {} {:.4} {:.3}", x.0, x.1, x.2, x.3) }).collect::<Vec<_>>().join(", ");
                    println!("    other {}: insts {} port [{}] game [{}]", k + 1, if kept(&port) == kept(&game) { "same" } else { "apart" }, show(&port), show(&game));
                }
                if std::env::var_os("FULL").is_some() {
                    println!("    other {}: full pos port {:?} game {:?} vel port {:?} game {:?} normal port {:?} game {:?} height port {:?} game {:?}", k + 1, b.pos, o.seen.pos, b.vel, o.seen.vel, b.normal, o.seen.normal, b.ground_mode.height, o.seen.height);
                }
                println!("    other {}: height port {:.4} game {:.4} surface {} normal port {:.5} game {:.5} vel port {:.4} game {:.4}", k + 1, b.ground_mode.height, o.seen.height, b.ground.surface, b.normal, o.seen.normal, b.vel, o.seen.vel);
                println!("    other {}: {} game state {} mode {} | port {port} mode {mode} anim {anim:?} up {:.3} | off {dp:.3} cm ({:.3}, {:.3}, {:.3}; along the normal {:.4}), {dv:.1} cm/s{}", k + 1, row.tick, o.seen.state, o.seen.mode, b.up, d.x, d.y, d.z, d.dot(o.seen.normal), if p.resynced { "; resynced" } else { "" });
            }
            // Its AI's own fields and its glance timer against the game's.
            let racer = &race.racers[k + 1];
            if let (Some(g), ssx3_race::race::Control::Ai(brain)) = (o.ai, &racer.control) {
                for (i, &(name, v)) in brain.recorded().iter().enumerate() {
                    // The flags (plan … tweak) are words the game tests for
                    // non-zero (the hold flag can hold a stale float).
                    let apart = if (2..=7).contains(&i) { (g[i] != 0.0) != (v != 0.0) } else { (g[i] - v).abs() > 1e-3 * g[i].abs().max(1.0) };
                    if a.fields[i].is_none() && apart {
                        a.fields[i] = Some((row.tick, format!("{name} (game {} port {v})", g[i])));
                    }
                }
            }
            if let Some(g) = o.glance
                && a.fields[13].is_none()
                && (g - racer.glance.timer).abs() > 1e-4
            {
                a.fields[13] = Some((row.tick, format!("glance timer (game {g} port {})", racer.glance.timer)));
            }
            a.partings += usize::from(p.resynced);
        }
    }
    if let Some(f) = &mut out {
        f.flush()?;
    }
    if resync {
        println!("{partings} partings resynced, {rand_partings} of the random state");
    }
    println!("random state: {}", rand_apart.as_deref().map_or("as the game's throughout".into(), |r| format!("first apart at {r}")));
    if !layer2.is_empty() {
        println!("layer 2 against the game's newest instance (clip alike; over those the mean time and weight gaps), by the game's state:");
        for (state, (rows, alike, dt, dw)) in &layer2 {
            let n = (*alike).max(1) as f32;
            println!("  state {state:2}, {rows:5} rows: clip alike {:5.1}%, time {:.3} s, weight {:.3}", 100.0 * *alike as f32 / *rows as f32, dt / n, dw / n);
        }
    }
    if layer1.0.iter().sum::<usize>() > 0 {
        let [none, alike, game, port, other] = layer1.0;
        let runs = layer1.2.iter().map(|(t, g, p)| format!("{t} ({}/{})", g.map_or("-".into(), |c| c.to_string()), p.map_or("-".into(), |c| c.to_string()))).collect::<Vec<_>>().join(", ");
        println!("layer 1 against the game's newest instance: {none} rows both empty, {alike} the clip alike (time {:.3} s), {game} only the game's, {port} only the port's, {other} two clips; apart from (game/port clip) {runs}", layer1.1 / alike.max(1) as f32);
    }
    if air_ticks > 0 {
        let mut firsts: Vec<(u32, String, usize)> = air_apart.iter().filter_map(|(f, n)| f.as_ref().map(|(t, w)| (*t, w.clone(), *n))).collect();
        firsts.sort_by_key(|f| f.0);
        println!("air state, {air_ticks} ticks: {}", if firsts.is_empty() { "as the game's".into() } else { firsts.iter().map(|(t, w, n)| format!("{w} first at {t}, {n} ticks apart")).collect::<Vec<_>>().join("; ") });
        let mut pairs: Vec<_> = air_anims.1.iter().collect();
        pairs.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
        let apart: usize = pairs.iter().map(|(_, (n, _))| n).sum();
        let top: Vec<String> = pairs.iter().take(8).map(|((g, p), (n, t))| format!("game {g:#X} port {p:#X} {n} (first {t})")).collect();
        println!("  its anim (no grab): {} ticks as the game's, {apart} not; {}", air_anims.0, top.join(", "));
    }
    for (k, a) in ai.iter().enumerate() {
        let o = &rows[start].others[k];
        println!(
            "rider {} (slot {k}, {}): first apart {}; furthest {:.1} cm at tick {}{}",
            k + 1,
            replay::character_of(o.style).map_or("?", |c| replay::CHARACTERS[c]),
            a.first.as_deref().unwrap_or("never"),
            a.worst.0,
            a.worst.1,
            if resync { format!(", {} partings resynced", a.partings) } else { String::new() }
        );
        let mut fields: Vec<&(u32, String)> = a.fields.iter().flatten().collect();
        fields.sort_by_key(|f| f.0);
        if !fields.is_empty() {
            println!("  first apart: {}", fields.iter().map(|(t, w)| format!("{w} at {t}")).collect::<Vec<_>>().join(", "));
        }
    }
    match first {
        None => println!("{compared} ticks compared, all within 1 cm and 5 cm/s"),
        Some(_) => println!("{compared} ticks compared; furthest apart {:.1} cm at tick {}", worst.0, worst.1),
    }
    if !pose.is_empty() {
        println!("the pose against the game's bones (mean cm from the rider's place, after the resync), by the game's state:");
        for (state, (sums, rows, hips)) in &pose {
            let means: Vec<String> = sums.iter().map(|s| format!("{:.0}", s / *rows as f32)).collect();
            let h = *hips / *rows as f32;
            println!("  state {state:>2}, {rows:>5} rows: {}   hips off by side {:.1} forward {:.1} up {:.1}", means.join(" "), h.x, h.y, h.z);
        }
    }
    if !matrix.is_empty() {
        println!("the drawn rider's matrix against the game's (`+0x160`–`+0x190`; mean degrees, its place mean cm), by the game's state:");
        for (state, (up, fwd, rows, at)) in &matrix {
            println!("  state {state:>2}, {rows:>5} rows: up {:.1}, forward {:.1}, place {:.1}", up / *rows as f32, fwd / *rows as f32, at / *rows as f32);
        }
    }
    if !places.is_empty() {
        println!("riding, the drawn matrix's place off the game's in the board's frame (side, forward, up; cm), by the stance flag and the game's lean:");
        for ((turned, q), (sum, rows)) in &places {
            let m = *sum / *rows as f32;
            println!("  stance flag {} lean {:+.2}..{:+.2}, {rows:>5} rows: ({:.1}, {:.1}, {:.1})", u8::from(*turned), *q as f32 / 4.0, (*q + 1) as f32 / 4.0, m.x, m.y, m.z);
        }
    }
    if !spheres.is_empty() {
        println!("the body's spheres against the game's sphere tree (mean cm from the rider's place: lower spine, head, arms, legs), by the game's state:");
        for (state, (sums, rows)) in &spheres {
            let means: Vec<String> = sums.iter().map(|s| format!("{:.1}", s / *rows as f32)).collect();
            println!("  state {state:>2}, {rows:>5} rows: {}", means.join(" "));
        }
    }
    if !others_pose.is_empty() {
        println!("the other riders' spheres against the game's sphere trees (mean cm from the rider's place: lower spine, head, arms, legs) and posed board roots (mean cm), by the game's state:");
        for (state, (sums, board, miss, rows)) in &others_pose {
            let means: Vec<String> = sums.iter().map(|s| format!("{:.1}", s / *rows as f32)).collect();
            let m = *miss / *rows as f32;
            println!("  state {state:>2}, {rows:>5} rows: {}   board root {:.1} (from the place, off by side {:.1} forward {:.1} up {:.1})", means.join(" "), board / *rows as f32, m.x, m.y, m.z);
        }
    }
    if !others_bones.is_empty() {
        println!("the other riders' pose against the game's bones (mean cm from the rider's place), by the game's state:");
        for (state, (sums, rows)) in &others_bones {
            let means: Vec<String> = sums.iter().map(|s| format!("{:.0}", s / *rows as f32)).collect();
            println!("  state {state:>2}, {rows:>5} rows: {}", means.join(" "));
        }
    }
    if !others_fwd.is_empty() {
        println!("the other riders' drawn forward against the game's (`+0x170`; mean degrees), by the game's state:");
        for (state, (sum, rows)) in &others_fwd {
            println!("  state {state:>2}, {rows:>5} rows: {:.1}", sum / *rows as f32);
        }
    }
    print!("partings by kind (`replay::Score`):
{score}");
    Ok(())
}

/// How an other rider parted from the game's: the first parting, the
/// furthest apart (cm, tick), and the partings resynced.
#[derive(Default)]
struct Apart {
    first: Option<String>,
    worst: (f32, u32),
    partings: usize,
    /// Where each recorded AI field, then the glance timer, first parted
    /// from the game's: (tick, what).
    fields: [Option<(u32, String)>; 14],
}

/// `--chop`: this thread's float arithmetic rounds toward zero, as the EE's
/// does (MXCSR's rounding control set to 11), to see how far the port's
/// round-to-nearest takes it from the game.
fn chop_rounding() {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let mut csr: u32 = 0;
        std::arch::asm!("stmxcsr [{}]", in(reg) &mut csr);
        csr |= 0x6000;
        std::arch::asm!("ldmxcsr [{}]", in(reg) &csr);
    }
}

/// A racer's glance timer (`Rider+0x35C`).
fn racer_glance(r: &ssx3_race::race::Racer) -> f32 {
    r.glance.timer
}

/// The `POSEX` check: the game's layers 0–2 (each instance's active
/// sub-clips, the instance's weight × the sub-clip's, all bones, mirrored
/// and turned by the stance flag; with `PORTROOTS` set the port's root
/// transforms and mirror flags for the clips it plays too), blended,
/// posed and compared bone by bone with the game's (`bone{i}`), each
/// lane's floats apart: the pose's arithmetic apart from the port's anim
/// state.
/// A game sub-clip's weight as the blender takes it (`anim_sub_weight`,
/// `0x313A98`): the instance's `+0x94` × the sub-clip's, and on the
/// layer-1 track (the trace's layer index 1) capped near its ends by the
/// fades every layer-1 record has (0.23 s in, 0.33 s out; the trace holds
/// neither record's, nor the other layers', which the port leaves uncapped).
fn game_weight(inst: &ssx3_race::replay::Instance, sc: &ssx3_race::replay::SubClip, l: usize) -> f32 {
    let w = ssx3_rider::fpu::mul(inst.fade[0], sc.3);
    if l == 1 { ssx3_rider::anim::sub_weight(w, sc.1, sc.2, ssx3_rider::reaction::FADE_IN, ssx3_rider::reaction::FADE_OUT) } else { w }
}

fn posex(race: &ssx3_race::race::Race, row: &ssx3_race::replay::Row, prev: Option<&ssx3_race::replay::Row>, all: bool) {
    // The board's normal as the pose read it: the last row's (the
    // post-step writes it after the pose); its alignment the row's (the
    // smoothing, before the physics).
    let src = prev.unwrap_or(row);
    use glam::Vec4;
    use ssx3_rider::model::{BOARD_ROOT, BONES, Inst, Posing};
    let Some(lib) = race.anims.as_ref() else { return };
    let Some(m) = lib.model.as_ref() else { return };
    if row.bones.len() < BONES {
        return;
    }
    let r = &race.racers[0];
    let b = &r.board;
    let flag = row.flag.unwrap_or(false);
    let rot = if flag { Vec4::new(-0.0, -0.0, -1.0, 0.0) } else { Vec4::new(-0.0, -0.0, -0.0, 1.0) };
    let offset = Vec4::new(0.0, 0.0, 0.0, 1.0);
    let port = { let bank = lib.bank(); r.anim.insts(lib, &bank) };
    let mut insts = Vec::new();
    for (l, layer) in row.layers.iter().enumerate() {
        for inst in layer.iter().flatten() {
            for sc in inst.clips.iter().filter(|c| c.4) {
                // The layer-1 track's weights as the blender takes them
                // (`anim_sub_weight`: every layer-1 record fades in over
                // 0.23 s and out over 0.33 s), with the port's mask for
                // the clip (the trace holds none).
                let (weight, mask) = if l == 1 {
                    let port = port.iter().find(|x| x.layer == 2 && x.clip == sc.0 as usize);
                    (game_weight(inst, sc, 1), port.map_or(u64::MAX, |p| p.mask))
                } else {
                    (game_weight(inst, sc, 0), u64::MAX)
                };
                insts.push(Inst { clip: sc.0 as usize, time: sc.1, layer: 3 - l as u8, weight, mask, offset, rot, mirror: flag });
            }
        }
    }
    let bank = lib.bank();
    if std::env::var_os("PORTROOTS").is_some() {
        let port = r.anim.insts(lib, &bank);
        for x in &mut insts {
            if let Some(p) = port.iter().find(|p| p.clip == x.clip && p.layer == x.layer) {
                (x.offset, x.rot, x.mirror) = (p.offset, p.rot, p.mirror);
            }
        }
    }
    let l = m.blend(&bank, &insts);
    let s = b.size();
    let scale = Vec4::new(s, s, s, 1.0);
    let sc = |v: Vec4| glam::Vec3::new(ssx3_rider::fpu::mul(v.x, s), ssx3_rider::fpu::mul(v.y, s), ssx3_rider::fpu::mul(v.z, s));
    let (p, q) = b.posed_root(sc(l.t[BOARD_ROOT]), sc(l.t[0]));
    let setup = m.blend(&bank, &[Inst { clip: ssx3_rider::pose::SETUP_CLIP, time: 0.0, layer: 1, weight: 1.0, mask: u64::MAX, offset, rot: Vec4::new(-0.0, -0.0, -0.0, 1.0), mirror: false }]);
    let posing = Posing { root: (p.extend(1.0), q), absorb: row.absorb.unwrap_or(r.anim.body), lost_board: b.lost_board.map(|l| (l.pos.extend(1.0), Vec4::from(l.rot))), scale, align: row.align.unwrap_or(b.smooth.align.value), normal: src.hidden.board_normal.map_or(b.ground.board_normal, glam::Vec3::from), raise: b.ground_mode.raise, raise_dir: b.ground_normal(), ik: b.posed.ik_weight, feet: m.feet(&setup, scale) };
    let w = m.pose(&l, &posing);
    let key = |x: f32| if x.to_bits() >> 31 == 1 { -i64::from(x.to_bits() & 0x7FFF_FFFF) } else { i64::from(x.to_bits()) };
    let mut worst = (0i64, 0usize);
    let mut gaps = Vec::new();
    for (i, (&(at, _), g)) in w.iter().zip(&row.bones).enumerate() {
        let d = [key(at.x) - key(g.x), key(at.y) - key(g.y), key(at.z) - key(g.z)];
        let m = d.iter().map(|v| v.abs()).max().unwrap_or(0);
        if m > worst.0 {
            worst = (m, i);
        }
        gaps.push(m);
    }
    if all || worst.0 != 0 {
        let hips = [key(w[0].0.x) - key(row.bones[0].x), key(w[0].0.y) - key(row.bones[0].y), key(w[0].0.z) - key(row.bones[0].z)];
        println!("POSEX {} state {} insts {} worst {} at bone {} hips {:?} bones {:?} absorb {:?} {}", row.tick, row.state, insts.len(), worst.0, worst.1, hips, gaps, row.absorb, r.anim.body);
    }
}
