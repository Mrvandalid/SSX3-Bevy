//! What the `online` mod's races with rollback rest on (`docs/online.md`,
//! *Races*), on Snow Jam (location 8, from `extracted/`; skipped without
//! it): two human players and four AI riders, the players' pads the
//! autopilot's, recorded once and fed again.
//!
//! - A race stepped twice from the same pads agrees in every group of its
//!   checksum ([`ssx3_race::checksum`]) on every tick, start to finish.
//! - A snapshot (the race, the collision world's changes, the scripts) put
//!   back is the state it was taken from.
//! - Rolled back: stepped on with wrong pads for the remote player (the
//!   last one repeated, as GGRS predicts), then put back and stepped again
//!   with the right ones, the race is the race stepped straight through.
//!
//! `SSX3_ONLINE_CHAIN=<file>` writes each tick's packed checksum, one per
//! line, so a debug and a release build can be compared.

use ssx3_formats::world::{World, names::Names};
use ssx3_race::checksum::Checksum;
use ssx3_race::race::Race;
use ssx3_race::{ai::Brain, line, scripted::Scripts};
use ssx3_rider::board::Input;
use ssx3_rider::collide::{self, CollisionWorld, Dynamics};
use ssx3_rider::trick::TrickInput;

type Pad = (Input, TrickInput, bool);

/// The world's files, less their extension, in the checkout holding
/// `extracted/` (`SSX3_ROOT`, for a worktree, else this one).
fn bam() -> std::path::PathBuf {
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), std::path::PathBuf::from);
    root.join("extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam")
}

struct Course {
    w: World,
    names: Names,
}

fn load() -> Option<Course> {
    let dir = bam();
    let ssb = std::fs::read(dir.with_extension("ssb")).ok()?;
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).ok()?, &std::fs::read(dir.with_extension("phm")).ok()?).ok()?;
    Some(Course { w: World::load(&ssb, |_| true).ok()?, names })
}

/// The race as `ride-sim --race` sets it up, with two human players.
struct Sim {
    race: Race,
    world: CollisionWorld,
    scripts: Scripts,
}

/// A snapshot: what the game's replay keeps (`snapshot_save`).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    race: Race,
    world: Dynamics,
    scripts: Scripts,
}

impl Sim {
    fn new(c: &Course) -> Sim {
        let world = collide::from_world(&c.w, &c.names);
        let scripts = Scripts::new(&c.w, |_| true);
        let mut race = Race::new_players(&world, line::course(&c.w, 8).unwrap(), Default::default(), 6, 2, 3.0);
        race.rand = scripts.rand;
        race.restart_riders(&world);
        let mut s = Sim { race, world, scripts };
        s.world.mark_built();
        s.scripts.with_rand(&mut s.race.rand, |sc| sc.fire("StartlightBegin"));
        s
    }

    fn save(&self) -> Saved {
        Saved { race: self.race.clone(), world: self.world.dynamics(), scripts: self.scripts.saved() }
    }

    fn load(&mut self, s: &Saved) {
        self.race = s.race.clone();
        self.world.set_dynamics(&s.world);
        self.scripts.load(&s.scripts);
    }

    /// A tick: the riders with the players' pads, then the scripts, as the
    /// game's step runs them (both players' riders activate the scripts).
    fn tick(&mut self, pads: &[Pad; 2]) {
        let race = &mut self.race;
        race.scripted = true;
        let ev = race.step_words(&self.world, &mut |k, state| pads.get(k).map_or([0, 0], |(i, t, reset)| ssx3_rider::pad_word::pack(state, i, t, *reset)));
        let world = &mut self.world;
        self.scripts.with_rand(&mut race.rand, |s| {
            if ev.started {
                s.fire("StartgateOpen");
            }
        });
        self.scripts.apply_boosts(world, race.racers.iter_mut().map(|r| &mut r.board));
        self.scripts.push_objects(world, race.racers.iter_mut().map(|r| &mut r.board));
        let riders: Vec<glam::Vec3> = race.racers.iter().map(|r| r.board.pos).collect();
        let you = [riders[0], riders[1]];
        self.scripts.with_rand(&mut race.rand, |s| {
            s.step_riders(&you, &riders, Some(world));
            for (k, src, touch) in &ev.touches {
                s.touch_with(*src, *k, *k < 2, *touch);
            }
        });
        self.scripts.apply_effects(race);
    }

    fn checksum(&self) -> u128 {
        Checksum::of(&self.race, Some(&self.scripts)).packed()
    }

    fn over(&self) -> bool {
        self.race.results().is_some()
    }
}

/// The autopilot on a player's rider (as `ssx3-game`'s `--auto`, its own
/// random numbers): the pads a race is fed.
struct Pilots {
    brains: [Option<Brain>; 2],
    rand: ssx3_rider::rand::Rand,
}

impl Pilots {
    fn pads(&mut self, race: &Race) -> [Pad; 2] {
        std::array::from_fn(|k| {
            if race.clock < 0.0 {
                return Default::default();
            }
            let p = self.brains[k].get_or_insert_with(|| Brain::new(&race.course.ai, &race.racers[k].board, k as u32));
            ssx3_race::race::pilot_input(p, &mut self.rand, race, k)
        })
    }
}

/// The longest race ridden (a Snow Jam race is about 2.5 minutes).
const MAX_TICKS: usize = 20_000;

/// The straight race: the pads recorded, the checksum of every tick.
fn straight(c: &Course) -> (Vec<[Pad; 2]>, Vec<u128>, Sim) {
    let mut sim = Sim::new(c);
    let mut pilots = Pilots { brains: [None, None], rand: ssx3_rider::rand::Rand::default() };
    let (mut pads, mut sums) = (Vec::new(), Vec::new());
    while !sim.over() && pads.len() < MAX_TICKS {
        let p = pilots.pads(&sim.race);
        sim.tick(&p);
        pads.push(p);
        sums.push(sim.checksum());
    }
    (pads, sums, sim)
}

#[test]
fn two_races_from_the_same_pads_agree_every_tick() {
    let Some(c) = load() else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let t = std::time::Instant::now();
    let (pads, sums, a) = straight(&c);
    let ticks = pads.len();
    let per_tick = t.elapsed().as_secs_f64() / ticks as f64;
    eprintln!("race: {ticks} ticks, {:.3} ms a tick; results {:?}", per_tick * 1e3, a.race.results().map(|r| r.iter().map(|&(k, t, _)| (k, (t * 100.0).round() / 100.0)).collect::<Vec<_>>()));
    assert!(a.over(), "the race isn't over after {ticks} ticks");
    let mut b = Sim::new(&c);
    for (n, p) in pads.iter().enumerate() {
        b.tick(p);
        let s = b.checksum();
        if s != sums[n] {
            let g = Checksum::first_differing(sums[n], s).map_or("?", |g| ssx3_race::checksum::GROUPS[g]);
            panic!("parted at tick {n}: group {g}");
        }
    }
    assert_eq!(a.race.results(), b.race.results());
    if let Some(path) = std::env::var_os("SSX3_ONLINE_CHAIN") {
        let text: String = sums.iter().map(|s| format!("{s:032x}\n")).collect();
        std::fs::write(path, text).unwrap();
    }
}

#[test]
fn a_snapshot_put_back_is_the_state_taken() {
    let Some(c) = load() else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let mut sim = Sim::new(&c);
    let mut pilots = Pilots { brains: [None, None], rand: ssx3_rider::rand::Rand::default() };
    for _ in 0..1500 {
        let p = pilots.pads(&sim.race);
        sim.tick(&p);
    }
    let before = sim.checksum();
    let boards: Vec<_> = sim.race.racers.iter().map(|r| r.board.clone()).collect();
    // What a snapshot costs (each tick of an online race takes one).
    let t = std::time::Instant::now();
    let n = 200;
    let mut saved = sim.save();
    for _ in 1..n {
        saved = sim.save();
    }
    let save_cost = t.elapsed().as_secs_f64() / f64::from(n);
    let t = std::time::Instant::now();
    let race_only: Vec<Race> = (0..n).map(|_| sim.race.clone()).collect();
    let race_cost = t.elapsed().as_secs_f64() / f64::from(n);
    drop(race_only);
    let t = std::time::Instant::now();
    let world_only: Vec<Dynamics> = (0..n).map(|_| sim.world.dynamics()).collect();
    let world_cost = t.elapsed().as_secs_f64() / f64::from(n);
    drop(world_only);
    let t = std::time::Instant::now();
    let sum = (0..n).map(|_| sim.checksum()).fold(0, |a, s| a.max(s));
    let sum_cost = t.elapsed().as_secs_f64() / f64::from(n);
    eprintln!("the collision world's changes {:.1} µs, the checksum {:.1} µs ({sum:x})", world_cost * 1e6, sum_cost * 1e6);
    for _ in 0..300 {
        let p = pilots.pads(&sim.race);
        sim.tick(&p);
    }
    assert_ne!(sim.checksum(), before);
    let t = std::time::Instant::now();
    sim.load(&saved);
    let load_cost = t.elapsed().as_secs_f64();
    eprintln!("snapshot: save {:.1} µs (the race alone {:.1} µs), load {:.1} µs", save_cost * 1e6, race_cost * 1e6, load_cost * 1e6);
    assert_eq!(sim.checksum(), before);
    assert!(sim.race.racers.iter().zip(&boards).all(|(r, b)| r.board == *b));
}

#[test]
fn rolled_back_and_stepped_again_is_the_straight_race() {
    let Some(c) = load() else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let (pads, sums, a) = straight(&c);
    // Player 1's pads arrive `late` ticks late: until then player 0's
    // machine steps on the last pad it had (GGRS's prediction), and when
    // one arrives that differs it loads the state of that tick and steps
    // again to now with what it knows. The rollbacks' depths vary.
    let mut sim = Sim::new(&c);
    let mut saved: std::collections::VecDeque<(usize, Saved)> = Default::default();
    let mut used: Vec<[Pad; 2]> = Vec::new();
    let (mut rollbacks, mut deepest, mut resim) = (0usize, 0usize, 0usize);
    let t = std::time::Instant::now();
    for now in 0..pads.len() {
        let late = 1 + now / 97 % 8;
        // Known of player 1: its pads up to `now - late`.
        let known = (now + 1).saturating_sub(late);
        // The earliest tick stepped with a predicted pad that was wrong.
        let wrong = (0..used.len().min(known)).find(|&n| used[n][1] != pads[n][1]);
        if let Some(from) = wrong {
            let at = saved.iter().position(|(n, _)| *n == from).expect("a rollback deeper than kept");
            sim.load(&saved[at].1);
            saved.truncate(at);
            used.truncate(from);
            rollbacks += 1;
            deepest = deepest.max(now - from);
            resim += now - from;
        }
        // Step on to `now` inclusive: player 1's pad known, else predicted.
        while used.len() <= now {
            let n = used.len();
            saved.push_back((n, sim.save()));
            if saved.len() > 9 {
                saved.pop_front();
            }
            let p1 = if n < known { pads[n][1] } else { used.last().map_or_else(Default::default, |u| u[1]) };
            let p = [pads[n][0], p1];
            sim.tick(&p);
            used.push(p);
        }
    }
    // The last ticks confirmed.
    let wrong = (0..used.len()).find(|&n| used[n][1] != pads[n][1]);
    if let Some(from) = wrong {
        let at = saved.iter().position(|(n, _)| *n == from).expect("a rollback deeper than kept");
        sim.load(&saved[at].1);
        used.truncate(from);
        while used.len() < pads.len() {
            let n = used.len();
            sim.tick(&pads[n]);
            used.push(pads[n]);
        }
    }
    eprintln!("rollbacks: {rollbacks} over {} ticks, the deepest {deepest}, {resim} ticks stepped again, {:.1} s", pads.len(), t.elapsed().as_secs_f64());
    assert!(rollbacks > 0);
    assert_eq!(sim.checksum(), *sums.last().unwrap());
    assert_eq!(sim.race.results(), a.race.results());
}

/// The mean time of `f` over `n` calls, in µs.
fn us<R>(n: u32, mut f: impl FnMut() -> R) -> f64 {
    let t = std::time::Instant::now();
    for _ in 0..n {
        std::hint::black_box(f());
    }
    t.elapsed().as_secs_f64() / f64::from(n) * 1e6
}

/// What a rollback costs, by part (`docs/online.md`, *Costs*), at three
/// points of the race: printed, never asserted
/// (`cargo test --release --test retail_online -- rollback_costs --nocapture`).
/// The 8 ticks after each point are stepped plain, then again from a load
/// of the point's snapshot: they end as the plain ones did.
#[test]
fn rollback_costs() {
    let Some(c) = load() else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let mut sim = Sim::new(&c);
    let mut pilots = Pilots { brains: [None, None], rand: ssx3_rider::rand::Rand::default() };
    let n = if cfg!(debug_assertions) { 3 } else { 200 };
    for at in [300i64, 1500, 4000] {
        while sim.race.tick < at {
            let p = pilots.pads(&sim.race);
            sim.tick(&p);
        }
        let saved = sim.save();
        let mut pads = Vec::new();
        let t = std::time::Instant::now();
        for _ in 0..8 {
            let p = pilots.pads(&sim.race);
            sim.tick(&p);
            pads.push(p);
        }
        let plain = t.elapsed().as_secs_f64() / 8.0 * 1e6;
        let after = sim.checksum();
        let r = &saved.race;
        eprintln!(
            "tick {}: save {:.1} µs (the race {:.1}: its racers {:.1}; the collision world {:.1}; the scripts {:.1})",
            r.tick,
            us(n, || sim.save()),
            us(n, || r.clone()),
            us(n, || r.racers.clone()),
            us(n, || sim.world.dynamics()),
            us(n, || sim.scripts.saved())
        );
        eprintln!(
            "  load {:.1} µs (the race {:.1}, the collision world {:.1}, the scripts {:.1})",
            us(n, || sim.load(&saved)),
            us(n, || sim.race = saved.race.clone()),
            us(n, || sim.world.set_dynamics(&saved.world)),
            us(n, || sim.scripts.load(&saved.scripts))
        );
        // The 8 ticks again from a load: the step alone, then with each
        // tick's save as a session takes it.
        let reps = n.min(20);
        let (mut again, mut with_saves) = (0.0, 0.0);
        for _ in 0..reps {
            sim.load(&saved);
            let t = std::time::Instant::now();
            for p in &pads {
                sim.tick(p);
            }
            again += t.elapsed().as_secs_f64();
            sim.load(&saved);
            let t = std::time::Instant::now();
            for p in &pads {
                std::hint::black_box(sim.save());
                sim.tick(p);
            }
            with_saves += t.elapsed().as_secs_f64();
        }
        let per = |s: f64| s / f64::from(reps) / 8.0 * 1e6;
        eprintln!("  a tick: plain {plain:.1} µs, stepped again {:.1} µs, with its save {:.1} µs", per(again), per(with_saves));
        assert_eq!(sim.checksum(), after);
    }
}

/// The snapshot's wire form (`ssx3_formats::wire`; the `online` mod's
/// catch-up), written.
fn to_wire(s: &Saved, from: &Sim) -> Vec<u8> {
    let mut raw = Vec::new();
    collide::wire_base(&from.world, || ssx3_script::vm::wire_scope(|| bincode::serialize_into(&mut raw, s))).unwrap();
    raw
}

/// The snapshot read back into another machine's race (`into`, a race of
/// its own loaded alike), what it shares with the course its own.
fn from_wire(raw: &[u8], into: &Sim) -> Saved {
    collide::wire_base(&into.world, || ssx3_race::wire::Link::of(&into.race, Some(&into.scripts)).scope(|| bincode::deserialize(raw))).unwrap()
}

/// The race's state sent to another machine (`docs/online.md`, *Taking a
/// rider back*): a snapshot taken mid-race and late in it, written and read
/// back into a race of its own (another collision world, other scripts:
/// nothing shared with the first but what the disc gives), is the state
/// taken: the same checksum, written again the same bytes; and stepped on
/// from the same pads it is the same race to the finish, every tick's
/// checksum and the results.
#[test]
fn a_snapshot_sent_to_another_machine_is_the_race() {
    let Some(c) = load() else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let (pads, sums, a) = straight(&c);
    let mut sim = Sim::new(&c);
    for at in [3_000, pads.len() - 2_000] {
        while (sim.race.tick as usize) < at {
            let n = sim.race.tick as usize;
            sim.tick(&pads[n]);
        }
        let saved = sim.save();
        let t = std::time::Instant::now();
        let raw = to_wire(&saved, &sim);
        let write = t.elapsed();
        let packed = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        let deflate = t.elapsed() - write;
        let mut other = Sim::new(&c);
        let t = std::time::Instant::now();
        let back = from_wire(&raw, &other);
        let read = t.elapsed();
        other.load(&back);
        eprintln!(
            "tick {at}: {} KB written ({:.1} ms), {} KB deflated ({:.1} ms), read back {:.1} ms",
            raw.len() / 1024,
            write.as_secs_f64() * 1e3,
            packed.len() / 1024,
            deflate.as_secs_f64() * 1e3,
            read.as_secs_f64() * 1e3
        );
        assert_eq!(other.checksum(), sim.checksum(), "tick {at}: the state read back");
        assert_eq!(other.checksum(), sums[at - 1]);
        let part = |s: &Saved| -> [Vec<u8>; 3] {
            collide::wire_base(&sim.world, || ssx3_script::vm::wire_scope(|| [bincode::serialize(&s.race).unwrap(), bincode::serialize(&s.world).unwrap(), bincode::serialize(&s.scripts).unwrap()]))
        };
        let (pa, pb) = (part(&saved), part(&other.save()));
        for k in 0..3 {
            let first = pa[k].iter().zip(&pb[k]).position(|(x, y)| x != y);
            eprintln!("  part {k}: {} KB / {} KB, first difference at {first:?}", pa[k].len() / 1024, pb[k].len() / 1024);
        }
        assert!(to_wire(&other.save(), &other) == raw, "tick {at}: the state read back, written again, differs");
        for (n, p) in pads.iter().enumerate().skip(at) {
            other.tick(p);
            let s = other.checksum();
            if s != sums[n] {
                let g = Checksum::first_differing(sums[n], s).map_or("?", |g| ssx3_race::checksum::GROUPS[g]);
                panic!("from tick {at}: parted at tick {n}: group {g}");
            }
        }
        assert_eq!(other.race.results(), a.race.results());
    }
}
