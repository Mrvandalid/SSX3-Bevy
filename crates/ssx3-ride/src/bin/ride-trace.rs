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
//! input map (`data/config/input.map`, `ssx3_ride::pad`) into the port, and
//! the port's rider is compared with the game's. The first tick off by more
//! than 1 cm or 5 cm/s names the code to look at. `--csv` writes both
//! sides every tick; `--left` gives the step the board last left the ground
//! for a trace without it.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use glam::Vec3;
use ssx3_formats::world::{World, names::Names};
use ssx3_ride::{board::Tuning, collide, line, pad, race::Race};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// What the trace shows of a rider at a row.
#[derive(Clone, Copy)]
struct Seen {
    pos: Vec3,
    vel: Vec3,
    fwd: Vec3,
    up: Vec3,
    normal: Vec3,
    lean: f32,
    crouch: f32,
    brake: f32,
    scale: f32,
    height: f32,
    rock: f32,
    mode: u32,
    state: u32,
    left: Option<i32>,
}

/// Another rider at a row (`r{slot}_…`): what it shows, its character's
/// style mask (`+0x364`), its own stance (`+0x324`) and its index in the
/// race (`+0x86C`).
#[derive(Clone, Copy)]
struct Other {
    seen: Seen,
    style: u32,
    stance: u32,
    index: u32,
    /// The model's size (`[rider+0x780]+0x140`), when the trace has it.
    size: Option<f32>,
    /// The glance timer (`+0x35C`) and the AI controller's recorded fields
    /// (as [`ssx3_ride::ai::Brain::recorded`] names them), when the trace
    /// has them.
    glance: Option<f32>,
    ai: Option<[f32; 13]>,
}

/// A tick of the trace.
struct Row {
    tick: u32,
    torn: bool,
    /// The pad cache's read index (one slot a step, of 30).
    slot: u32,
    /// The pad samples the step took and the two before it (the pad
    /// cache's), the step's first.
    samples: [[f32; pad::VALUES]; 3],
    held: [bool; pad::VALUES],
    pos: Vec3,
    vel: Vec3,
    fwd: Vec3,
    up: Vec3,
    normal: Vec3,
    lean: f32,
    scale: f32,
    /// The crouch and the brake (`+0x220`, `+0x214`), for the comparison.
    crouch: f32,
    brake: f32,
    /// The board's height above the ground (`+0x454`).
    height: f32,
    /// The posed board root in the world, when the trace has it.
    board: Option<Vec3>,
    /// The heading along the rider's AI path (`+0x4CC`, rad), when the
    /// trace has it.
    aim: Option<f32>,
    /// The landing predictor's status (`+0xAC`), its search's or landing's
    /// time (`+0x98`) and the time now (`+0xA0`), when the trace has them.
    pred: Option<(u32, f32, f32)>,
    /// The air state's fields (`machine+0x230`, as
    /// [`ssx3_ride::air::Rotation::recorded`] orders them), when the trace
    /// has them.
    air: Option<[f32; 13]>,
    mode: u32,
    state: u32,
    /// The race's state (4 the countdown, 5 the race) and its countdown
    /// (ticks), and the gate's rock, when the trace has them.
    race: Option<(u32, i32)>,
    rock: f32,
    /// The step the board last left the ground (the machine's `+0x14`).
    left: Option<i32>,
    rand: [u32; 6],
    /// The player's style mask and model size, when the trace has them.
    style: Option<u32>,
    size: Option<f32>,
    /// The rail step's state, the pitch and the board's alignment weight,
    /// when the trace has them.
    rail: Option<RailRow>,
    pitch: Option<f32>,
    align: Option<f32>,
    /// The other riders, by their slot in the race.
    others: Vec<Other>,
}

/// The game's rail step (`machine+0xB0`) and the rail's smoothed values
/// (value, rate, target), for resyncing on a rail.
#[derive(Clone, Copy)]
struct RailRow {
    dir: Vec3,
    tilt: f32,
    time: f32,
    share: f32,
    yaw: f32,
    stance: u32,
    balance: [f32; 3],
    reach: [f32; 3],
    blend: [f32; 3],
}

impl Row {
    fn seen(&self) -> Seen {
        Seen {
            pos: self.pos,
            vel: self.vel,
            fwd: self.fwd,
            up: self.up,
            normal: self.normal,
            lean: self.lean,
            crouch: self.crouch,
            brake: self.brake,
            scale: self.scale,
            height: self.height,
            rock: self.rock,
            mode: self.mode,
            state: self.state,
            left: self.left,
        }
    }
}

/// The character a style mask names (`+0x364`: one bit per character,
/// set in the rider's setup from its index).
fn character_of(style: u32) -> Option<usize> {
    [1, 4, 0x20, 2, 8, 0x100, 0x200, 0x80, 0x10, 0x40].iter().position(|&m| m == style)
}

fn parse(text: &str) -> Result<Vec<Row>, Box<dyn std::error::Error>> {
    let mut lines = text.lines();
    let header: HashMap<&str, usize> = lines.next().ok_or("empty trace")?.split(',').enumerate().map(|(i, n)| (n, i)).collect();
    let col = |n: &str| header.get(n).copied().ok_or_else(|| format!("no column {n}"));
    // The other riders' slots, from their columns (`r{slot}_pos0`).
    let mut slots: Vec<u32> = header.keys().filter_map(|n| n.strip_prefix('r')?.strip_suffix("_pos0")?.parse().ok()).collect();
    slots.sort_unstable();
    let mut rows = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').collect();
        let num = |n: &str| -> Result<f32, Box<dyn std::error::Error>> { Ok(f.get(col(n)?).ok_or("short row")?.parse()?) };
        let int = |n: &str| -> Result<u32, Box<dyn std::error::Error>> { Ok(f.get(col(n)?).ok_or("short row")?.parse()?) };
        let v3 = |n: &str| -> Result<Vec3, Box<dyn std::error::Error>> { Ok(Vec3::new(num(&format!("{n}0"))?, num(&format!("{n}1"))?, num(&format!("{n}2"))?)) };
        let mut samples = [[0.0; pad::VALUES]; 3];
        let mut held = [false; pad::VALUES];
        for k in 0..pad::VALUES {
            held[k] = int(&format!("held{k}"))? != 0;
            for (j, s) in samples.iter_mut().enumerate() {
                s[k] = num(&format!("s{j}_{k}"))?;
            }
        }
        let mut rand = [0; 6];
        for (w, r) in rand.iter_mut().enumerate() {
            *r = int(&format!("rand{w}"))?;
        }
        rows.push(Row {
            tick: int("tick")?,
            torn: int("torn")? != 0,
            slot: int("slot")?,
            samples,
            held,
            pos: v3("pos")?,
            vel: v3("vel")?,
            fwd: v3("fwd")?,
            up: v3("up")?,
            normal: v3("normal")?,
            lean: num("lean0")?,
            scale: num("scale0")?,
            crouch: num("crouch0").unwrap_or(0.0),
            brake: num("brake0").unwrap_or(0.0),
            height: num("height0").unwrap_or(0.0),
            board: v3("board").ok(),
            aim: num("aim0").ok(),
            pred: int("pred_status0").and_then(|s| Ok((s, num("pred_times0")?, num("pred_times2")?))).ok(),
            air: (|| -> Result<[f32; 13], Box<dyn std::error::Error>> {
                let names = ["air_sub0", "air_phase0", "air_target0", "air_target1", "air_angle0", "air_angle1", "air_turned0", "air_turned1", "air_adjust0", "air_adjust1", "air_speed0", "air_speed1", "air_share0"];
                let mut v = [0.0; 13];
                for (o, n) in v.iter_mut().zip(names) {
                    *o = num(n)?;
                }
                Ok(v)
            })()
            .ok(),
            mode: int("mode")?,
            state: int("state")?,
            race: match (int("race"), num("countdown")) {
                (Ok(r), Ok(c)) => Some((r, c as i32)),
                _ => None,
            },
            rock: num("rock").unwrap_or(0.0),
            left: f.get(col("left").unwrap_or(usize::MAX)).and_then(|v| v.parse().ok()),
            rand,
            style: int("style0").ok(),
            size: num("size0").ok(),
            rail: (|| -> Result<RailRow, Box<dyn std::error::Error>> {
                let three = |n: &str| -> Result<[f32; 3], Box<dyn std::error::Error>> { Ok([num(&format!("{n}0"))?, num(&format!("{n}1"))?, num(&format!("{n}2"))?]) };
                Ok(RailRow {
                    dir: v3("rail_dir")?,
                    tilt: num("rail_tilt0")?,
                    time: num("rail_time0")?,
                    share: num("rail_share0")?,
                    yaw: num("rail_yaw0")?,
                    stance: int("grind0")?,
                    balance: three("balance")?,
                    reach: three("reach")?,
                    blend: three("grind_blend")?,
                })
            })()
            .ok(),
            pitch: num("pitch0").ok(),
            align: num("align0").ok(),
            others: slots
                .iter()
                .map(|k| -> Result<Other, Box<dyn std::error::Error>> {
                    let n = |s: &str| format!("r{k}_{s}");
                    Ok(Other {
                        seen: Seen {
                            pos: v3(&n("pos"))?,
                            vel: v3(&n("vel"))?,
                            fwd: v3(&n("fwd"))?,
                            up: v3(&n("up"))?,
                            normal: v3(&n("normal"))?,
                            lean: num(&n("lean0"))?,
                            crouch: num(&n("crouch0"))?,
                            brake: num(&n("brake0"))?,
                            scale: num(&n("scale0"))?,
                            height: num(&n("height0"))?,
                            rock: num(&n("rock0"))?,
                            mode: int(&n("mode0"))?,
                            state: int(&n("state0"))?,
                            left: num(&n("left0")).ok().map(|v| v as i32),
                        },
                        style: int(&n("style0"))?,
                        stance: int(&n("stance0"))?,
                        index: int(&n("index0"))?,
                        size: num(&n("size0")).ok(),
                        glance: num(&n("glance0")).ok(),
                        ai: (|| -> Result<[f32; 13], Box<dyn std::error::Error>> {
                            let f = |s: &str| num(&n(s));
                            Ok([
                                f("ai_desired0")?,
                                f("ai_flags0")?,
                                f("ai_flags1")?,
                                f("ai_flags2")?,
                                f("ai_flags3")?,
                                f("ai_flags5")?,
                                f("ai_flags6")?,
                                f("ai_flags7")?,
                                f("ai_times0")?,
                                f("ai_times1")?,
                                f("ai_times2")?,
                                f("ai_spin0")?,
                                f("ai_spin1")?,
                            ])
                        })()
                        .ok(),
                    })
                })
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(rows)
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let usage = "usage: ride-trace <bam.ssb> <location> <trace.csv> [--from TICK] [--ticks N] [--rider zoe] [--csv out.csv] [--left STEP] [--resync] [--alone] [--chop] [--size K=SIZE]...";
    let mut args = std::env::args().skip(1);
    let ssb = PathBuf::from(args.next().ok_or(usage)?);
    let location: u8 = args.next().ok_or(usage)?.parse()?;
    let trace = PathBuf::from(args.next().ok_or(usage)?);
    let (mut from, mut ticks, mut rider, mut csv, mut left, mut resync, mut alone) = (None, usize::MAX, "zoe".to_string(), None, None, false, false);
    let mut sizes: Vec<(usize, f32)> = Vec::new();
    while let Some(flag) = args.next() {
        if flag == "--resync" || flag == "--alone" {
            *(if flag == "--resync" { &mut resync } else { &mut alone }) = true;
            continue;
        }
        if flag == "--chop" {
            chop_rounding();
            continue;
        }
        let value = args.next().ok_or(usage)?;
        match flag.as_str() {
            "--from" => from = Some(value.parse::<u32>()?),
            "--ticks" => ticks = value.parse()?,
            "--rider" => rider = value,
            "--csv" => csv = Some(PathBuf::from(value)),
            "--left" => left = Some(value.parse::<i32>()?),
            "--size" => {
                let (k, v) = value.split_once('=').ok_or(usage)?;
                sizes.push((k.parse()?, v.parse()?));
            }
            _ => return Err(usage.into()),
        }
    }
    let rows = parse(&std::fs::read_to_string(&trace)?)?;
    let start = match from {
        Some(t) => rows.iter().position(|r| r.tick == t).ok_or("no such tick in the trace")?,
        // Best just after the gate or a reset (states 6 and 9), which set
        // the rider's hidden state; else the first tick riding the snow.
        // At the gate, if the trace starts there and has the countdown.
        None if rows.first().is_some_and(|r| r.state == 6 && r.race.is_some()) => 0,
        None => {
            let riding = |r: &Row| !r.torn && r.mode == 0 && r.state == 0;
            let fresh = (1..rows.len()).find(|&i| riding(&rows[i]) && matches!(rows[i - 1].state, 6 | 9));
            fresh.or_else(|| rows.iter().position(riding)).ok_or("the trace never rides the snow")?
        }
    };
    let w = World::load(&std::fs::read(&ssb)?, |_| true)?;
    let names = Names::parse(&std::fs::read(ssb.with_extension("psm"))?, &std::fs::read(ssb.with_extension("phm"))?)?;
    let mut world = collide::from_world(&w, &names);
    let mut scripts = ssx3_ride::scripted::Scripts::new(&w, |l| l == location);
    let course = line::course(&w, location).ok_or("this location has no race line")?;
    let map_path = ssb.ancestors().nth(5).ok_or("no DATA folder above the world")?.join("CONFIG/INPUT.MAP");
    let map = pad::InputMap::parse(&std::fs::read_to_string(&map_path)?);
    let anims = ssb.ancestors().nth(6).and_then(|x| ssx3_ride::anim::Library::load(&x.join("DATA/CHAR")));

    // The player, and the other riders unless --alone, placed as the game
    // had them.
    let s = &rows[start];
    let others = if alone { 0 } else { s.others.len() };
    let mut race = Race::new(&world, course, Tuning::default(), 1 + others, true, 0.0);
    race.anims = anims.map(std::sync::Arc::new);
    race.clock = 1.0;
    // The scripts' first tick, which draws (their set-up), the game ran
    // before the trace began (the scripts tick through the pre-race); the
    // random state is then the trace's.
    let at: Vec<Vec3> = std::iter::once(s.pos).chain(s.others.iter().map(|o| o.seen.pos)).collect();
    scripts.step_riders(&at[..1], &at, Some(&mut world));
    race.rand = ssx3_ride::rand::Rand { x: s.rand };
    // The riders' tick of the next step (the row's).
    race.tick = i64::from(s.tick);
    {
        let b = &mut race.racers[0].board;
        let character = s.style.and_then(character_of).or_else(|| ssx3_ride::board::character(&rider));
        b.character = character.unwrap_or(0);
        b.goofy = ssx3_ride::board::goofy(["moby", "kaori", "arielle", "mac", "zoe", "grommet", "elise", "rocco", "psymon", "deiter"][b.character]);
        seat(b, &s.seen(), s.tick, left.or(s.left));
        b.outfit_size = s.size;
    }
    for (k, o) in s.others.iter().take(others).enumerate() {
        let r = &mut race.racers[k + 1];
        r.board.character = character_of(o.style).unwrap_or(0);
        r.board.goofy = o.stance != 0;
        seat(&mut r.board, &o.seen, s.tick, o.seen.left);
        r.board.outfit_size = o.size;
        r.glance.timer = o.glance.unwrap_or(0.0);
        // The brain picks its path from where the rider now is, its grid
        // slot the race's index.
        r.control = ssx3_ride::race::Control::Ai(Box::new(ssx3_ride::ai::Brain::new(&race.course.ai, &r.board, o.index)));
        // Its AI's own fields as the game had them (kept from the last race).
        if let (Some(g), ssx3_ride::race::Control::Ai(brain)) = (o.ai, &mut r.control) {
            brain.take_recorded(&g);
        }
    }
    // Sizes the trace doesn't hold (`--size`: a rider in an outfit).
    for &(k, v) in &sizes {
        if let Some(r) = race.racers.get_mut(k) {
            r.board.outfit_size = Some(v);
        }
    }
    let at_gate = s.state == 6;
    // At the gate the race's clock follows the game's ticks: the riders'
    // tick at which the race starts (a countdown row's tick and countdown;
    // a step's own `game_tick` is its row's tick less one).
    let go = rows[start..].iter().find(|r| r.race.is_some_and(|(state, _)| state == 4)).map(|r| r.tick as i64 + i64::from(r.race.map_or(0, |(_, c)| c)));
    if at_gate && go.is_some() {
        race.counting = true;
    }
    let mut buttons = pad::Buttons::settled(&s.held);
    println!("from tick {} (state {}, mode {}) at {:.0?}, {others} other riders", s.tick, s.state, s.mode, s.pos);

    let mut out = match &csv {
        Some(p) => {
            let mut f = std::io::BufWriter::new(std::fs::File::create(p)?);
            writeln!(f, "tick,game_x,game_y,game_z,port_x,port_y,port_z,game_vx,game_vy,game_vz,port_vx,port_vy,port_vz,game_mode,port_mode,game_state,game_lean,port_lean,game_crouch,port_crouch,game_brake,port_brake,game_height,port_height,board_apart,game_aim,port_aim,game_pred_status,port_pred_status,game_pred_time,port_pred_time,game_pred_now,port_pred_now,game_board_x,game_board_y,game_board_z,port_board_x,port_board_y,port_board_z,game_fwd_x,game_fwd_y,game_fwd_z,game_up_x,game_up_y,game_up_z,port_lean_anim,game_pitch,port_pitch,game_align,port_align")?;
            Some(f)
        }
        None => None,
    };
    // The pad cache's slot runs a fixed number of steps ahead of the tick
    // (the commonest lead); a row whose slot is further on was read in the
    // middle of a step (the sample taken, the tick not yet advanced): its
    // state isn't compared.
    let lead = |r: &Row| (r.slot + 30 - r.tick % 30) % 30;
    let mut leads = [0usize; 30];
    for r in &rows {
        leads[lead(r) as usize] += 1;
    }
    let offset = (0..30).max_by_key(|&k| leads[k]).unwrap_or(0) as u32;
    let mut first: Option<u32> = None;
    let mut partings = 0;
    let mut ai: Vec<Apart> = (0..others).map(|_| Apart::default()).collect();
    let mut rand_apart: Option<String> = None;
    let mut rand_partings = 0;
    // Where each of the player's air state fields first parts from the
    // game's while both are in the air state, and how many air ticks do.
    let mut air_apart: [(Option<(u32, String)>, usize); 13] = Default::default();
    let mut air_ticks = 0;
    // With --resync, who drew and where, shown at each parting.
    if resync {
        race.draws = Some(Vec::new());
    }
    let mut worst = (0.0f32, 0u32);
    let mut compared = 0;
    for pair in rows[start..].windows(2).take(ticks) {
        let (prev, row) = (&pair[0], &pair[1]);
        // The steps since the last row, each with the sample it took (by
        // its slot among the row's last three).
        let sample = |t: u32| ((row.slot + 60 - (t + offset) % 30) % 30) as usize;
        let steps: Vec<(u32, usize)> = (prev.tick + 1..=row.tick).map(|t| (t, sample(t))).collect();
        if steps.is_empty() || steps.iter().any(|&(_, j)| j >= row.samples.len()) {
            println!("{} steps from tick {} to {}, their pads not all in the trace: stopped there", steps.len(), prev.tick, row.tick);
            break;
        }
        for (t, j) in steps {
            // From the gate the port's race clock is the game's ticks to
            // the start, until the race has started.
            if at_gate && race.counting && let Some(go) = go {
                race.clock = -((go - (i64::from(t) - 1)) as f32) / 60.0;
            }
            buttons.update(&row.samples[j]);
            let (input, tricks) = map.controls(&buttons);
            let ev = race.step(&world, &input, &tricks);
            let before = race.rand;
            scripts.with_rand(&mut race.rand, |sc| {
                for (k, src, touch) in &ev.touches {
                    sc.touch_with(*src, *k, true, *touch);
                }
            });
            scripts.apply_effects(&mut race);
            let (at, all): (Vec3, Vec<Vec3>) = (race.racers[0].board.pos, race.racers.iter().map(|r| r.board.pos).collect());
            scripts.with_rand(&mut race.rand, |sc| sc.step_riders(&[at], &all, Some(&mut world)));
            if let Some(log) = race.draws.as_mut().filter(|_| race.rand.x != before.x) {
                let mut r = before;
                let n = (1..=256).find(|_| {
                    r.draw();
                    r.x == race.rand.x
                });
                log.push((race.tick - 1, usize::MAX, "scripts", n.unwrap_or(0)));
            }
        }
        let b = &race.racers[0].board;
        let mode = b.physics_mode() as u32;
        if let Some(f) = &mut out {
            writeln!(
                f,
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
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
                b.lean.value,
                row.crouch,
                b.crouch.value,
                row.brake,
                b.brake.value,
                row.height,
                b.height,
                // How far the port's posed board root is from the game's.
                row.board.zip(b.posed_board_root()).map_or(f32::NAN, |(g, q)| g.distance(q)),
                row.aim.unwrap_or(f32::NAN),
                b.line_dir.map_or(f32::NAN, |d| d.y.atan2(d.x)),
                row.pred.map_or(-1, |p| p.0 as i64),
                b.predictor.status,
                row.pred.map_or(f32::NAN, |p| p.1),
                b.predictor.time,
                row.pred.map_or(f32::NAN, |p| p.2),
                b.predictor.now,
                row.board.map_or(f32::NAN, |v| v.x),
                row.board.map_or(f32::NAN, |v| v.y),
                row.board.map_or(f32::NAN, |v| v.z),
                b.posed_board_root().map_or(f32::NAN, |v| v.x),
                b.posed_board_root().map_or(f32::NAN, |v| v.y),
                b.posed_board_root().map_or(f32::NAN, |v| v.z),
                row.fwd.x,
                row.fwd.y,
                row.fwd.z,
                row.up.x,
                row.up.y,
                row.up.z,
                b.lean.anim,
                row.pitch.unwrap_or(f32::NAN),
                b.pitch.value,
                row.align.unwrap_or(f32::NAN),
                b.align.value
            )?;
        }
        if row.torn || lead(row) != offset {
            continue;
        }
        compared += 1;
        let (dp, dv) = (b.pos.distance(row.pos), b.vel.distance(row.vel));
        if dp > worst.0 {
            worst = (dp, row.tick);
        }
        let apart = dp > 1.0 || dv > 5.0 || mode != row.mode;
        if first.is_none() && apart {
            first = Some(row.tick);
            println!(
                "first apart at tick {} (+{}): position off {dp:.2} cm, velocity off {dv:.2} cm/s, mode game {} port {mode}, game state {}",
                row.tick,
                row.tick - s.tick,
                row.mode,
                row.state
            );
            println!("  game pos {:.1?} vel {:.1?}", row.pos, row.vel);
            println!("  port pos {:.1?} vel {:.1?}", b.pos, b.vel);
        }
        // With --resync, each parting is listed and the port takes the
        // game's state there (riding, crouching, falling or in the air,
        // the port free of a crash, rail, stall, reset or gate), to go on
        // checking what follows.
        let free = b.crash.is_none() && b.rail.is_none() && b.stall.is_none() && b.reset.is_none() && b.gate.is_none();
        // On a rail (grinding or crouching on it), with the trace's rail
        // step: the port takes it too, on its nearest rail.
        let on_rail = row.mode == 4 && matches!(row.state, 2 | 7) && b.crash.is_none() && b.stall.is_none() && b.reset.is_none() && b.gate.is_none() && race.racers[0].tricks.uber_grind.is_none();
        if let (true, true, true, Some(r)) = (apart, resync, on_rail, row.rail) {
            partings += 1;
            if partings <= 40 {
                println!("  {} apart: {dp:.1} cm, {dv:.1} cm/s, mode game 4 port {mode}, game state {}; resynced on the rail", row.tick, row.state);
            }
            take_state(&mut race.racers[0].board, &row.seen());
            take_rail(&mut race.racers[0].board, &world, &r);
        } else if apart && resync && free && matches!(row.state, 0 | 2 | 4 | 5) && matches!(row.mode, 0 | 1) {
            partings += 1;
            if partings <= 40 {
                println!("  {} apart: {dp:.1} cm, {dv:.1} cm/s, mode game {} port {mode}, game state {}; resynced", row.tick, row.mode, row.state);
            }
            // Put in the air state without its takeoff, the rotation the
            // game has too.
            let b = &race.racers[0].board;
            let missed = b.grounded || b.falling || b.crouch_air;
            take_state(&mut race.racers[0].board, &row.seen());
            if let Some(g) = row.air.filter(|_| row.state == 5 && missed) {
                race.racers[0].tricks.rotation.take_recorded(&g);
            }
        }
        // The player's air state against the game's (state 5, the port in
        // the air and not falling).
        let b = &race.racers[0].board;
        if let Some(g) = row.air.filter(|_| row.state == 5 && !b.grounded && !b.falling && b.crash.is_none()) {
            air_ticks += 1;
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
        // parting is listed and the port takes the game's state.
        if race.rand.x != row.rand {
            let count = |to: [u32; 6]| {
                let mut r = ssx3_ride::rand::Rand { x: prev.rand };
                (0..2000).find(|_| {
                    let hit = r.x == to;
                    r.draw();
                    hit
                })
            };
            let at = format!("tick {}: since the last row the port drew {}, the game {}", row.tick, count(race.rand.x).map_or("?".into(), |n| n.to_string()), count(row.rand).map_or("?".into(), |n| n.to_string()));
            if resync {
                rand_partings += 1;
                if rand_partings <= 40 {
                    let drawn: Vec<String> = race.draws.iter().flatten().map(|&(t, k, site, n)| if k == usize::MAX { format!("{t} {site} {n}") } else { format!("{t} rider {k} {site} {n}") }).collect();
                    // The riders whose physics mode isn't the game's.
                    let seen = std::iter::once(row.seen()).chain(row.others.iter().take(others).map(|o| o.seen));
                    let off: Vec<String> = seen.zip(&race.racers).enumerate().filter(|(_, (g, r))| r.board.physics_mode() as u32 != g.mode).map(|(k, (g, r))| format!("rider {k} state {} mode {} port {}", g.state, g.mode, r.board.physics_mode() as u32)).collect();
                    println!("  random state apart at {at}; resynced (the port's: {}){}", drawn.join(", "), if off.is_empty() { String::new() } else { format!("; {}", off.join(", ")) });
                }
                race.rand = ssx3_ride::rand::Rand { x: row.rand };
            }
            rand_apart.get_or_insert(at);
        }
        if let Some(log) = race.draws.as_mut() {
            log.clear();
        }
        // The other riders: the first parting of each, the furthest apart,
        // and with --resync each taking the game's state where they part.
        for (k, o) in row.others.iter().take(others).enumerate() {
            let b = &race.racers[k + 1].board;
            let mode = b.physics_mode() as u32;
            let (dp, dv) = (b.pos.distance(o.seen.pos), b.vel.distance(o.seen.vel));
            let apart = dp > 1.0 || dv > 5.0 || mode != o.seen.mode;
            let a = &mut ai[k];
            if dp > a.worst.0 {
                a.worst = (dp, row.tick);
            }
            if apart && a.first.is_none() {
                a.first = Some(format!("tick {}: {dp:.2} cm, {dv:.2} cm/s, mode game {} port {mode}, game state {}", row.tick, o.seen.mode, o.seen.state));
            }
            // Its AI's own fields and its glance timer against the game's.
            let racer = &race.racers[k + 1];
            if let (Some(g), ssx3_ride::race::Control::Ai(brain)) = (o.ai, &racer.control) {
                for (i, &(name, v)) in brain.recorded().iter().enumerate() {
                    if a.fields[i].is_none() && (g[i] - v).abs() > 1e-3 * g[i].abs().max(1.0) {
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
            let free = b.crash.is_none() && b.rail.is_none() && b.stall.is_none() && b.reset.is_none() && b.gate.is_none();
            if apart && resync && free && matches!(o.seen.state, 0 | 2 | 4 | 5) && matches!(o.seen.mode, 0 | 1) {
                a.partings += 1;
                take_state(&mut race.racers[k + 1].board, &o.seen);
            }
        }
    }
    if let Some(f) = &mut out {
        f.flush()?;
    }
    if resync {
        println!("{partings} partings resynced, {rand_partings} of the random state");
    }
    println!("random state: {}", rand_apart.as_deref().map_or("as the game's throughout".into(), |r| format!("first apart at {r}")));
    if air_ticks > 0 {
        let mut firsts: Vec<(u32, String, usize)> = air_apart.iter().filter_map(|(f, n)| f.as_ref().map(|(t, w)| (*t, w.clone(), *n))).collect();
        firsts.sort_by_key(|f| f.0);
        println!("air state, {air_ticks} ticks: {}", if firsts.is_empty() { "as the game's".into() } else { firsts.iter().map(|(t, w, n)| format!("{w} first at {t}, {n} ticks apart")).collect::<Vec<_>>().join("; ") });
    }
    for (k, a) in ai.iter().enumerate() {
        let o = &rows[start].others[k];
        println!(
            "rider {} (slot {k}, {}): first apart {}; furthest {:.1} cm at tick {}{}",
            k + 1,
            character_of(o.style).map_or("?", |c| ["moby", "kaori", "arielle", "mac", "zoe", "grommet", "elise", "rocco", "psymon", "deiter"][c]),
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

/// The game's state at a row into a board, to start from: position,
/// velocity, frame, lean, time scale, height; at the gate (state 6, mode 3)
/// on the ground, with the rock as the game has it; the step count (the
/// next step's `game_tick`, the row's riders' tick) and the last leave
/// step, which coming back to the ground reads (`ground_enter`).
fn seat(b: &mut ssx3_ride::board::Board, s: &Seen, tick: u32, left: Option<i32>) {
    b.gate = None;
    (b.pos, b.vel, b.normal, b.up) = (s.pos, s.vel, s.normal, s.up);
    b.heading = (s.fwd - s.normal * s.fwd.dot(s.normal)).normalize_or(s.fwd);
    b.grounded = s.mode == 0 || s.mode == 4 || s.state == 6;
    (b.lean.value, b.time_scale, b.height) = (s.lean, s.scale, s.height);
    if s.state == 6 {
        b.gate_wait(0.0, 0.0);
        if let Some(g) = b.gate.as_mut() {
            g.rock = s.rock;
        }
    }
    b.ticks = tick as i32;
    if let Some(left) = left {
        b.left_ground = left;
    }
}

/// The game's state at a row, as far as the trace shows it, into the port's
/// board (`--resync`); the predictor starts again in the air.
fn take_state(b: &mut ssx3_ride::board::Board, r: &Seen) {
    // In the air the trace's normal is the drawn rider's up (`+0x180`, the
    // trick's turn in it); the port's air normal is the frame's up.
    let normal = if matches!(r.mode, 0 | 4) { r.normal } else { r.up };
    (b.pos, b.vel, b.normal, b.up) = (r.pos, r.vel, normal, r.up);
    b.heading = (r.fwd - normal * r.fwd.dot(normal)).normalize_or(r.fwd);
    (b.lean.value, b.crouch.value, b.brake.value, b.height) = (r.lean, r.crouch, r.brake, r.height);
    // Put on the ground from the air: touched down now (the machine's
    // `+0x10`, which the traces don't hold).
    if r.mode == 0 && !b.grounded {
        b.touched = b.ticks;
    }
    b.grounded = r.mode == 0;
    b.falling = r.state == 4;
    // Off the ground still in the crouch state (2).
    b.crouch_air = r.state == 2 && r.mode == 1;
    if !b.grounded {
        b.predict();
    }
    b.pose_bone(b.bone);
}

/// The game's rail step into the port's board (`--resync` on a rail): its
/// direction, time, tilt, share, yaw and grind stance on the port's
/// nearest rail, and the balance, reach and grind blend.
fn take_rail(b: &mut ssx3_ride::board::Board, world: &collide::CollisionWorld, r: &RailRow) {
    let Some(hit) = world.rails.nearest(b.pos, 300.0) else { return };
    let from_air = b.rail.is_some_and(|g| g.from_air);
    let stance = u8::try_from(r.stance).unwrap_or(1);
    b.rail = Some(ssx3_ride::board::Grind { rail: hit.rail, s: hit.s, dir: r.dir, time: r.time, tilt: r.tilt, share: r.share, yaw: r.yaw, stance, from_air });
    let smoothed = |v: [f32; 3]| ssx3_ride::lean::Smoothed { value: v[0], rate: v[1], target: v[2] };
    (b.balance, b.reach, b.grind_lean) = (smoothed(r.balance), smoothed(r.reach), smoothed(r.blend));
    (b.grounded, b.falling, b.crouch_air) = (true, false, false);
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
