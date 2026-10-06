//! Traces of the game for the port to replay (PLAN.md §4, *Verification*):
//! each logic tick, the player's pad as the game's button states hold it,
//! the player rider's state and the random state, one row per tick.
//!
//! The pointers are the game's (`docs/code/main.md`): the game manager at
//! `0x4A5564`, its pad 0 button states at `+0xA8` (`InputPad`: a count,
//! then 24 records of 28 bytes: value, pressed, released, held, …); the
//! GameModule at `[gp−0x848]` = `[0x4A2228]`, its riders' manager at
//! `+0x0C`, the first player at `+0x40`; the rider's state machine at
//! `Rider+0x77C` (physics mode `+0xDE0`, state `+0xDE4`); `rand`'s six
//! words at `0x4FEA30`.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::pine::{Pine, Result};

/// The logic tick counter (+1 per 60 Hz step).
const TICK: u32 = 0x004509cc;
const GAME_MANAGER: u32 = 0x004a5564;
const GAME_MODULE: u32 = 0x004a2228;
const RAND: u32 = 0x004fea30;

/// The rider's fields a row holds: (name, offset, words, integer).
const RIDER: [(&str, u32, u32, bool); 16] = [
    ("pos", 0x110, 3, false),
    ("rot", 0x120, 4, false),
    ("side", 0x1a0, 3, false),
    ("fwd", 0x1b0, 3, false),
    ("up", 0x1c0, 3, false),
    ("vel", 0x1e0, 3, false),
    ("lean", 0x1f0, 1, false),
    ("pitch", 0x208, 1, false),
    ("brake", 0x214, 1, false),
    ("flags", 0x2d4, 1, true),
    ("meter", 0x2f8, 1, false),
    ("scale", 0x300, 1, false),
    ("normal", 0x370, 3, false),
    ("walls", 0x3f0, 2, false),
    ("surface", 0x438, 1, true),
    ("height", 0x454, 1, false),
];

/// Records `seconds` of the game, a row per logic tick, to `out` (CSV).
/// Reading only: PCSX2's window is left alone, so the run is ridden by
/// hand (or by a script played separately).
pub fn record(slot: u16, out: &Path, seconds: f32) -> Result<()> {
    let mut p = Pine::connect(slot)?;
    let word = |p: &mut Pine, a: u32| -> Result<u32> { Ok(p.read_words(&[a])?[0]) };
    let manager = word(&mut p, GAME_MANAGER)?;
    let pad = word(&mut p, manager + 0xa8)?;
    let module = word(&mut p, GAME_MODULE)?;
    let riders = word(&mut p, module + 0x0c)?;
    let rider = word(&mut p, riders + 0x40)?;
    if pad == 0 || rider == 0 {
        return Err(format!("no race under way (pad {pad:#x}, rider {rider:#x})").into());
    }
    let machine = word(&mut p, rider + 0x77c)?;
    eprintln!("pad states {pad:#x}, rider {rider:#x}, machine {machine:#x}");
    // One message a tick: the tick, the pad's 24 records (value, pressed,
    // released, held), the rider's fields, the machine's mode and state,
    // rand, and the tick again (a row read across a tick boundary is torn).
    let mut addrs = vec![TICK];
    for k in 0..24 {
        for w in 0..4 {
            addrs.push(pad + 4 + 28 * k + 4 * w);
        }
    }
    for &(_, off, n, _) in &RIDER {
        for w in 0..n {
            addrs.push(rider + off + 4 * w);
        }
    }
    addrs.extend([machine + 0xde0, machine + 0xde4]);
    addrs.extend((0..6).map(|w| RAND + 4 * w));
    addrs.push(TICK);
    let mut f = std::io::BufWriter::new(std::fs::File::create(out)?);
    write!(f, "tick,torn")?;
    for k in 0..24 {
        write!(f, ",pad{k},pressed{k},released{k},held{k}")?;
    }
    for &(name, _, n, _) in &RIDER {
        for w in 0..n {
            write!(f, ",{name}{w}")?;
        }
    }
    write!(f, ",mode,state")?;
    for w in 0..6 {
        write!(f, ",rand{w}")?;
    }
    writeln!(f)?;
    let started = Instant::now();
    let mut last = u32::MAX;
    let mut rows = 0usize;
    let mut torn = 0usize;
    while started.elapsed().as_secs_f32() < seconds {
        let tick = word(&mut p, TICK)?;
        if tick == last {
            std::thread::sleep(Duration::from_micros(300));
            continue;
        }
        let v = p.read_words(&addrs)?;
        let is_torn = v[0] != v[v.len() - 1];
        torn += usize::from(is_torn);
        write!(f, "{},{}", v[0], u8::from(is_torn))?;
        let mut i = 1;
        for _ in 0..24 {
            write!(f, ",{},{},{},{}", f32::from_bits(v[i]), v[i + 1], v[i + 2], v[i + 3])?;
            i += 4;
        }
        for &(_, _, n, int) in &RIDER {
            for _ in 0..n {
                if int {
                    write!(f, ",{}", v[i])?;
                } else {
                    write!(f, ",{}", f32::from_bits(v[i]))?;
                }
                i += 1;
            }
        }
        write!(f, ",{},{}", v[i], v[i + 1])?;
        i += 2;
        for _ in 0..6 {
            write!(f, ",{}", v[i])?;
            i += 1;
        }
        writeln!(f)?;
        rows += 1;
        if last != u32::MAX && v[0] > last + 1 {
            eprintln!("skipped {} ticks at {}", v[0] - last - 1, last);
        }
        last = v[0];
    }
    f.flush()?;
    println!("{rows} ticks in {:.1?}, {torn} torn", started.elapsed());
    Ok(())
}
