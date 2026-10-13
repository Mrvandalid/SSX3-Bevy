//! `ssx3-probe`: reads the original game's memory from a running PCSX2 over
//! PINE, to measure the numbers the port's physics is tuned to
//! (`docs/tuning/board.md` §2). Needs `EnablePINE = true` in `PCSX2.ini`.
//!
//! The usual way in: dump RAM twice a second apart while the rider moves, list
//! the float triplets that moved like a rider (`moving`), watch the candidates
//! (`peek`), then log the right one every frame (`log`).

mod keys;
mod pine;
mod state;
mod trace;

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use pine::{Pine, RAM_SIZE, Result};

const USAGE: &str = "\
usage: ssx3-probe [--slot 28011] <command>
  status                         emulator version, game, state
  dump <out.bin>                 write the EE's 32 MB of RAM
  moving <a.bin> <b.bin> [min] [max]
                                 float triplets inside the mountain's bounds that moved
                                 between min and max cm from dump a to dump b (100, 10000)
  find [out_dir]                 while a rider moves: three dumps 0.5 s apart, the triplets
                                 that moved steadily like a rider, and nearby triplets that
                                 match their velocity (cm/s or cm per 50 Hz frame)
  burst <dir> [count] [interval_ms]
                                 a series of dumps (default 25, 150 ms apart) with their times
  correlate <dir> <pos_addr>     every float in a burst scored against the speed and velocity
                                 worked out from the position at pos_addr (Pearson r, slope)
  near <dump.bin> <x,y,z> <radius>
                                 float triplets within radius cm of a point (game cm, Z up)
  peek <addr> [count]            count floats (and words) from addr, live (hex address)
  log <out.csv> <seconds> <addr:count[:u]>...
                                 polls the ranges (count words each; `u` logs them as integers,
                                 else floats) every millisecond or so and writes a row, with the
                                 host time, whenever any value changes
  run <script.txt> <out.csv> <addr:count[:u]>...
                                 plays a script of key presses into PCSX2 (SSX3-Keyboard profile),
                                 timed by the game's 60 Hz tick, logging the ranges every tick
  keys <button> [ticks]          one press, to check the profile (default 6 ticks)
  trace <out.csv> <seconds>      a row per logic tick of the player's pad, rider and the
                                 random state, for ride-trace to replay (reads only), and
                                 the save state the race was set up with (<out>.state.toml)

Script lines (one step each; # starts a comment; times in 60 Hz game ticks):
  press <button> [ticks]   hold <button> <ticks>   down <button>   up <button>
  wait <ticks>             mark <label>             dump <name>   (RAM to <out>.<name>.bin)
Buttons: cross square circle triangle start select l1 r1 l2 r2
         stick_up stick_down stick_left stick_right dpad_up dpad_down dpad_left dpad_right";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut slot = 28011;
    if args.first().is_some_and(|a| a == "--slot") {
        slot = args.get(1).ok_or(USAGE)?.parse()?;
        args.drain(..2);
    }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["status"] => status(slot),
        ["dump", out] => dump(slot, Path::new(out)),
        ["moving", x, y, rest @ ..] => {
            let min = rest.first().map(|s| s.parse()).transpose()?.unwrap_or(100.0);
            let max = rest.get(1).map(|s| s.parse()).transpose()?.unwrap_or(10_000.0);
            moving(Path::new(x), Path::new(y), min, max)
        }
        ["near", d, p, r] => near(Path::new(d), parse_point(p)?, r.parse()?),
        ["burst", dir, rest @ ..] => {
            let count = rest.first().map(|s| s.parse()).transpose()?.unwrap_or(25);
            let interval = rest.get(1).map(|s| s.parse()).transpose()?.unwrap_or(150);
            burst(slot, Path::new(dir), count, interval)
        }
        ["correlate", dir, addr] => correlate(Path::new(dir), parse_addr(addr)? as usize),
        ["find", rest @ ..] => find(slot, Path::new(rest.first().copied().unwrap_or("reference/ram"))),
        ["peek", addr, rest @ ..] => peek(slot, parse_addr(addr)?, rest.first().map(|s| s.parse()).transpose()?.unwrap_or(16)),
        ["log", out, seconds, ranges @ ..] if !ranges.is_empty() => log(slot, Path::new(out), seconds.parse()?, ranges),
        ["run", script, out, ranges @ ..] if !ranges.is_empty() => run_script(slot, Path::new(script), Path::new(out), ranges),
        ["trace", out, seconds] => trace::record(slot, Path::new(out), seconds.parse()?),
        ["keys", b, rest @ ..] => {
            let ticks = rest.first().map(|s| s.parse()).transpose()?.unwrap_or(6);
            let tmp = std::env::temp_dir();
            std::fs::write(tmp.join("ssx3-probe-keys.txt"), format!("press {b} {ticks}\nwait 10\n"))?;
            run_script(slot, &tmp.join("ssx3-probe-keys.txt"), &tmp.join("ssx3-probe-keys.csv"), &["4509cc:1:u"])
        }
        _ => Err(USAGE.into()),
    }
}

fn parse_addr(s: &str) -> Result<u32> {
    Ok(u32::from_str_radix(s.trim_start_matches("0x"), 16)?)
}

fn parse_point(s: &str) -> Result<[f32; 3]> {
    let v: Vec<f32> = s.split(',').map(|x| x.trim().parse()).collect::<std::result::Result<_, _>>()?;
    v.try_into().map_err(|_| "expected x,y,z".into())
}

fn status(slot: u16) -> Result<()> {
    let mut p = Pine::connect(slot)?;
    println!("PCSX2 {}", p.version()?);
    let state = ["running", "paused", "shut down"].get(p.status()? as usize).copied().unwrap_or("unknown");
    println!("state: {state}");
    if state != "shut down" {
        println!("game: {} ({}, version {})", p.title()?, p.id()?, p.game_version()?);
    }
    Ok(())
}

fn dump(slot: u16, out: &Path) -> Result<()> {
    let mut p = Pine::connect(slot)?;
    let started = Instant::now();
    let ram = p.read(0, RAM_SIZE as usize)?;
    std::fs::write(out, &ram)?;
    println!("{} MB in {:.1?}", ram.len() >> 20, started.elapsed());
    Ok(())
}

/// The mountain's extent in game cm with some margin (`ssx3-extract world-patches`).
fn in_world(v: [f32; 3]) -> bool {
    (-400_000.0..250_000.0).contains(&v[0]) && (-350_000.0..350_000.0).contains(&v[1]) && (-700_000.0..800_000.0).contains(&v[2])
        // Every course lies more than 200 m from the origin horizontally; this
        // rules out audio and video buffers whose values merely fit the box.
        && v[0].abs().max(v[1].abs()) > 20_000.0
}

fn triplet(ram: &[u8], at: usize) -> [f32; 3] {
    std::array::from_fn(|k| f32::from_le_bytes(ram[at + 4 * k..at + 4 * k + 4].try_into().unwrap()))
}

fn moving(a: &Path, b: &Path, min: f32, max: f32) -> Result<()> {
    let (ra, rb) = (std::fs::read(a)?, std::fs::read(b)?);
    let mut hits = Vec::new();
    for at in (0..ra.len().min(rb.len()) - 12).step_by(4) {
        let (p, q) = (triplet(&ra, at), triplet(&rb, at));
        if !in_world(p) || !in_world(q) {
            continue;
        }
        let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
        if (min..=max).contains(&d) {
            hits.push((at, p, q, d));
        }
    }
    println!("{} triplets moved {min}-{max} cm", hits.len());
    for (at, p, q, d) in hits.iter().take(60) {
        println!("  {at:#09x}: ({:.0}, {:.0}, {:.0}) -> ({:.0}, {:.0}, {:.0}), {d:.0} cm", p[0], p[1], p[2], q[0], q[1], q[2]);
    }
    Ok(())
}

/// Finds the rider: positions that moved 1–60 m/s, in nearly the same
/// direction over both half-second intervals, then velocity triplets within
/// 512 bytes that match the motion.
fn find(slot: u16, dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut p = Pine::connect(slot)?;
    let mut dumps = Vec::new();
    let mut times = Vec::new();
    let started = Instant::now();
    for k in 0..3 {
        if k > 0 {
            std::thread::sleep(Duration::from_millis(500).saturating_sub(started.elapsed() - Duration::from_millis(500 * (k - 1))));
        }
        times.push(started.elapsed().as_secs_f32());
        dumps.push(p.read(0, RAM_SIZE as usize)?);
    }
    for (k, d) in dumps.iter().enumerate() {
        std::fs::write(dir.join(format!("find{k}.bin")), d)?;
    }
    let (dt1, dt2) = (times[1] - times[0], times[2] - times[1]);
    let sub = |a: [f32; 3], b: [f32; 3]| [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let mut found = Vec::new();
    for at in (0..RAM_SIZE as usize - 12).step_by(4) {
        let [a, b, c] = [0, 1, 2].map(|k| triplet(&dumps[k], at));
        if !in_world(a) || !in_world(b) || !in_world(c) {
            continue;
        }
        let (u, v) = (sub(a, b), sub(b, c));
        let (s1, s2) = (len(u) / dt1, len(v) / dt2);
        if !(100.0..6000.0).contains(&s1) || !(100.0..6000.0).contains(&s2) {
            continue;
        }
        let cos = (u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (len(u) * len(v));
        if cos < 0.8 {
            continue;
        }
        // Velocity: a triplet near `at` in the last dump along the last motion.
        let vel = v.map(|x| x / dt2);
        let mut matches = Vec::new();
        for off in (-512i64..=512).step_by(4) {
            let q = at as i64 + off;
            if q < 0 || q as usize + 12 > RAM_SIZE as usize || off == 0 {
                continue;
            }
            let w = triplet(&dumps[2], q as usize);
            for (unit, scale) in [("cm/s", 1.0), ("cm/frame", 50.0)] {
                let w = w.map(|x| x * scale);
                let err = len(sub(w, vel)) / len(vel);
                if err < 0.35 {
                    matches.push(format!("{off:+#x} {unit} ({:.0}, {:.0}, {:.0}) off by {:.0}%", w[0], w[1], w[2], err * 100.0));
                }
            }
        }
        found.push((at, c, (s1 + s2) / 2.0, matches));
    }
    println!("dumps at {:.2?} s; {} positions moved steadily at 1-60 m/s", times, found.len());
    for (at, c, speed, matches) in found.iter().take(40) {
        println!("  {at:#09x}: ({:.0}, {:.0}, {:.0}) at {:.1} m/s{}", c[0], c[1], c[2], speed / 100.0, if matches.is_empty() { String::new() } else { format!("; velocity? {}", matches.join("; ")) });
    }
    Ok(())
}

fn burst(slot: u16, dir: &Path, count: usize, interval_ms: u64) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut p = Pine::connect(slot)?;
    let started = Instant::now();
    let mut times = String::new();
    for k in 0..count {
        let due = Duration::from_millis(interval_ms * k as u64);
        if let Some(wait) = due.checked_sub(started.elapsed()) {
            std::thread::sleep(wait);
        }
        let t = started.elapsed().as_secs_f64();
        let ram = p.read(0, RAM_SIZE as usize)?;
        // The dump takes ~45 ms; stamp it with its middle.
        times.push_str(&format!("{:.4}
", (t + started.elapsed().as_secs_f64()) / 2.0));
        std::fs::write(dir.join(format!("burst_{k:03}.bin")), ram)?;
    }
    std::fs::write(dir.join("times.txt"), times)?;
    println!("{count} dumps in {:.1?}", started.elapsed());
    Ok(())
}

fn correlate(dir: &Path, pos: usize) -> Result<()> {
    let times: Vec<f64> = std::fs::read_to_string(dir.join("times.txt"))?.lines().map(|l| l.parse()).collect::<std::result::Result<_, _>>()?;
    let n = times.len();
    let load = |k: usize| std::fs::read(dir.join(format!("burst_{k:03}.bin")));
    let positions: Vec<[f32; 3]> = (0..n).map(|k| load(k).map(|r| triplet(&r, pos))).collect::<std::result::Result<_, _>>()?;
    // Targets at the inner dumps (central differences): speed, vx, vy, vz in cm/s.
    let mut targets: Vec<[f64; 4]> = Vec::new();
    for k in 1..n - 1 {
        let dt = times[k + 1] - times[k - 1];
        let v: [f64; 3] = std::array::from_fn(|i| f64::from(positions[k + 1][i] - positions[k - 1][i]) / dt);
        targets.push([(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(), v[0], v[1], v[2]]);
    }
    let m = targets.len() as f64;
    let mean: [f64; 4] = std::array::from_fn(|j| targets.iter().map(|t| t[j]).sum::<f64>() / m);
    let var: [f64; 4] = std::array::from_fn(|j| targets.iter().map(|t| (t[j] - mean[j]).powi(2)).sum::<f64>());
    println!("speed over the burst: {:.1?} m/s", targets.iter().map(|t| t[0] / 100.0).collect::<Vec<_>>());
    let words = RAM_SIZE as usize / 4;
    let (mut sx, mut sxx) = (vec![0f32; words], vec![0f32; words]);
    let mut sxy = vec![[0f32; 4]; words];
    let mut bad = vec![false; words];
    // Sums of each value minus its first sample, so f32 keeps its precision
    // for large values such as positions.
    let first = load(1)?;
    let shift: Vec<f32> = first.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    for k in 1..n - 1 {
        let ram = load(k)?;
        let t: [f32; 4] = std::array::from_fn(|j| (targets[k - 1][j] - mean[j]) as f32);
        for w in 0..words {
            let raw = f32::from_le_bytes(ram[4 * w..4 * w + 4].try_into()?);
            if !raw.is_finite() || raw.abs() > 1e7 || !shift[w].is_finite() {
                bad[w] = true;
                continue;
            }
            let x = raw - shift[w];
            sx[w] += x;
            sxx[w] += x * x;
            for j in 0..4 {
                sxy[w][j] += x * t[j];
            }
        }
    }
    for (j, name) in ["speed", "vx", "vy", "vz"].iter().enumerate() {
        let mut best: Vec<(f64, f64, usize)> = Vec::new();
        for w in 0..words {
            if bad[w] {
                continue;
            }
            let vx = f64::from(sxx[w]) - f64::from(sx[w]).powi(2) / m;
            if vx <= 1e-6 * m {
                continue;
            }
            let cov = f64::from(sxy[w][j]);
            let r = cov / (vx * var[j]).sqrt();
            if r.abs() > 0.9 {
                // Slope of x against the target: x ≈ slope · target + c.
                best.push((r, cov / var[j], 4 * w));
            }
        }
        best.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
        println!("{name}: {} floats with |r| > 0.9", best.len());
        for (r, slope, at) in best.iter().take(12) {
            println!("  {at:#09x}: r {r:+.3}, value = {slope:.5} x {name} (cm/s) + c");
        }
    }
    Ok(())
}

fn near(dump: &Path, point: [f32; 3], radius: f32) -> Result<()> {
    let ram = std::fs::read(dump)?;
    let mut n = 0;
    for at in (0..ram.len() - 12).step_by(4) {
        let p = triplet(&ram, at);
        let d = ((p[0] - point[0]).powi(2) + (p[1] - point[1]).powi(2) + (p[2] - point[2]).powi(2)).sqrt();
        if d <= radius {
            n += 1;
            if n <= 60 {
                println!("  {at:#09x}: ({:.0}, {:.0}, {:.0}), {d:.0} cm away", p[0], p[1], p[2]);
            }
        }
    }
    println!("{n} triplets within {radius} cm");
    Ok(())
}

fn peek(slot: u16, addr: u32, count: usize) -> Result<()> {
    let mut p = Pine::connect(slot)?;
    let base = addr & !7;
    let bytes = p.read(base, (((addr - base) as usize + 4 * count) + 7) & !7)?;
    for k in 0..count {
        let o = (addr - base) as usize + 4 * k;
        let w = u32::from_le_bytes(bytes[o..o + 4].try_into()?);
        println!("{:#09x}: {:>14.3}  {w:#010x}", addr as usize + 4 * k, f32::from_bits(w));
    }
    Ok(())
}

/// `addr:count[:u]` ranges as `(address, as integer)` per word.
fn parse_ranges(ranges: &[&str]) -> Result<Vec<(u32, bool)>> {
    let mut words = Vec::new();
    for r in ranges {
        let parts: Vec<&str> = r.split(':').collect();
        let (addr, count) = match parts.as_slice() {
            [a, c] | [a, c, _] => (parse_addr(a)?, c.parse::<u32>()?),
            _ => return Err(format!("{r}: expected addr:count[:u]").into()),
        };
        let int = parts.get(2) == Some(&"u");
        words.extend((0..count).map(|k| (addr + 4 * k, int)));
    }
    Ok(words)
}

fn write_values(f: &mut impl Write, values: &[u32], words: &[(u32, bool)]) -> std::io::Result<()> {
    for (v, (_, int)) in values.iter().zip(words) {
        if *int {
            write!(f, ",{v}")?;
        } else {
            write!(f, ",{}", f32::from_bits(*v))?;
        }
    }
    writeln!(f)
}

fn log(slot: u16, out: &Path, seconds: f32, ranges: &[&str]) -> Result<()> {
    let words = parse_ranges(ranges)?;
    let addrs: Vec<u32> = words.iter().map(|w| w.0).collect();
    let mut p = Pine::connect(slot)?;
    let mut f = std::io::BufWriter::new(std::fs::File::create(out)?);
    write!(f, "t")?;
    for (a, _) in &words {
        write!(f, ",{a:x}")?;
    }
    writeln!(f)?;
    let started = Instant::now();
    let (mut last, mut rows, mut polls) = (Vec::new(), 0, 0);
    while started.elapsed().as_secs_f32() < seconds {
        let values = p.read_words(&addrs)?;
        polls += 1;
        if values != last {
            write!(f, "{:.4}", started.elapsed().as_secs_f64())?;
            write_values(&mut f, &values, &words)?;
            rows += 1;
            last = values;
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    println!("{rows} rows from {polls} polls in {:.1?}", started.elapsed());
    Ok(())
}

/// The game's logic tick counter (PAL 1.0): +1 per 60 Hz step
/// (`docs/tuning/board.md` §2).
const TICK: u32 = 0x004509cc;

enum Step {
    Down(&'static str),
    Up(&'static str),
    Wait(u32),
    Mark(String),
    Dump(String),
}

fn parse_script(text: &str) -> Result<Vec<Step>> {
    let mut steps = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        let w: Vec<&str> = line.split_whitespace().collect();
        let key = |b: &str| keys::button(b).ok_or(format!("line {}: unknown button {b}", n + 1));
        match w.as_slice() {
            [] => {}
            ["press" | "hold", b, rest @ ..] => {
                let k = key(b)?;
                steps.push(Step::Down(k));
                steps.push(Step::Wait(rest.first().map(|t| t.parse()).transpose()?.unwrap_or(3)));
                steps.push(Step::Up(k));
            }
            ["down", b] => steps.push(Step::Down(key(b)?)),
            ["up", b] => steps.push(Step::Up(key(b)?)),
            ["wait", t] => steps.push(Step::Wait(t.parse()?)),
            ["mark", label @ ..] => steps.push(Step::Mark(label.join(" "))),
            ["dump", name] => steps.push(Step::Dump(name.to_string())),
            _ => return Err(format!("line {}: {line}", n + 1).into()),
        }
    }
    Ok(steps)
}

fn run_script(slot: u16, script: &Path, out: &Path, ranges: &[&str]) -> Result<()> {
    let steps = parse_script(&std::fs::read_to_string(script)?)?;
    let words = parse_ranges(ranges)?;
    let mut addrs = vec![TICK];
    addrs.extend(words.iter().map(|w| w.0));
    let mut p = Pine::connect(slot)?;
    if !keys::focus() {
        return Err(format!("could not bring PCSX2 (window {:?}) to the front", keys::WINDOW).into());
    }
    std::thread::sleep(Duration::from_millis(300));
    let mut f = std::io::BufWriter::new(std::fs::File::create(out)?);
    write!(f, "t,tick,keys,mark")?;
    for (a, _) in &words {
        write!(f, ",{a:x}")?;
    }
    writeln!(f)?;
    let started = Instant::now();
    let mut held: Vec<&str> = Vec::new();
    let (mut at, mut due, mut mark, mut last_tick) = (0usize, None::<u32>, String::new(), u32::MAX);
    let result: Result<()> = (|| {
        loop {
            let values = p.read_words(&addrs)?;
            let tick = values[0];
            // Run every step that is due at this tick.
            while at < steps.len() && due.is_none_or(|d| tick >= d) {
                match &steps[at] {
                    Step::Down(k) => {
                        keys::key(k, true)?;
                        held.push(k);
                    }
                    Step::Up(k) => {
                        keys::key(k, false)?;
                        held.retain(|h| h != k);
                    }
                    Step::Wait(t) => due = Some(tick + t),
                    Step::Mark(m) => mark = m.clone(),
                    Step::Dump(name) => {
                        let ram = p.read(0, RAM_SIZE as usize)?;
                        std::fs::write(out.with_extension(format!("{name}.bin")), ram)?;
                    }
                }
                at += 1;
            }
            if tick != last_tick {
                write!(f, "{:.4},{tick},{},{}", started.elapsed().as_secs_f64(), held.join("+"), mark)?;
                write_values(&mut f, &values[1..], &words)?;
                mark.clear();
                last_tick = tick;
            }
            if at >= steps.len() && due.is_none_or(|d| tick >= d) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_micros(500));
        }
    })();
    for k in held {
        let _ = keys::key(k, false);
    }
    f.flush()?;
    result?;
    println!("script done in {:.1?}", started.elapsed());
    Ok(())
}
