//! The reference traces replayed through the port with resyncing, each
//! scored by kind (`replay::Score`) against `trace_scores.txt`. Any change,
//! better or worse, fails until it's accepted (`TRACE_SCORES=accept`), so
//! each one is seen and explained in its commit. A change that follows the
//! game's code stays even when a count rises (a second bug may have hidden
//! behind the first); its commit accepts the new score and says why.
//! Skips without the extraction (`extracted/`) or the traces
//! (`reference/traces/`), which stay out of the repository; `SSX3_ROOT`
//! names the checkout that has them (from a worktree).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;

use ssx3_formats::world::{World, names::Names};
use ssx3_ride::pad;
use ssx3_ride::replay::{self, Options};

/// The traces, each with its location, the player's character (for a trace
/// without the style mask) and the model sizes it doesn't hold (`--size`).
/// Snow Jam (location 8) as Zoe: Trace 7 (from the gate, with grinding, crashes, a
/// reset and riding switch) holds what the replay took then; trace 8
/// adds the trick level and its timer, and an Uber grind; traces 9 and 10
/// the bones and crash fields through air crashes into trees, and an Uber
/// grind started during a rail spin (10, at 5396); trace 11 the drawn
/// rider's whole matrix and the last wall's normal, through carves, wall
/// hits and crashes; trace 12 the sphere tree and the anim layers, with an
/// Uber grind and a long boosted spin; trace 13 the layers' instances and
/// the absorption; trace 14 punches, rider contact and crashes. Metro City
/// (location 16) as Allegra: trace 2, a whole race against five AI riders
/// (`metrocity-allegra-2.csv` cut to its race, ticks 0–11932). Zoe on a
/// career with every stat at 25: Peak 1's top race (location 6), solo, and
/// the Intimidator race on Peak 2 (location 32) against five AI riders.
/// A trace's file, location, character, model sizes, the player's seven
/// stats (`0x534F38`'s order; `None`, a new career's) and the AI's
/// difficulty (`newplayer_difficulty`; `None`, a new career's 1). The
/// Intimidator career's is 2: at 1 or 0 its slot-5 AI's skill (14.0, 7.95)
/// is under the 20 the tuck needs, and the game's tucks off the gate.
type Trace = (&'static str, u8, &'static str, &'static [(usize, f32)], Option<[u8; 7]>, Option<u32>);

/// Every stat bought to 25.
const ALL_25: Option<[u8; 7]> = Some([25; 7]);

const TRACES: [Trace; 13] = [
    ("snowjam-zoe-5.csv", 8, "zoe", &[(2, 1.0)], None, None),
    ("snowjam-zoe-6.csv", 8, "zoe", &[(2, 1.0)], None, None),
    ("snowjam-zoe-7.csv", 8, "zoe", &[], None, None),
    ("snowjam-zoe-8.csv", 8, "zoe", &[], None, None),
    ("snowjam-zoe-9.csv", 8, "zoe", &[], None, None),
    ("snowjam-zoe-10.csv", 8, "zoe", &[], None, None),
    ("snowjam-zoe-11.csv", 8, "zoe", &[], None, None),
    ("snowjam-zoe-12.csv", 8, "zoe", &[], None, None),
    ("snowjam-zoe-13.csv", 8, "zoe", &[], None, None),
    ("snowjam-zoe-14.csv", 8, "zoe", &[], None, None),
    ("metrocity-allegra-2-race.csv", 16, "allegra", &[], None, None),
    ("peak1-race-a.csv", 6, "zoe", &[], ALL_25, None),
    ("intimidator-zoe-race.csv", 32, "zoe", &[], ALL_25, Some(2)),
];

#[test]
fn reference_traces_keep_their_score() {
    // The checkout holding `extracted/` and `reference/` (`SSX3_ROOT`, for a
    // worktree without them), else this one.
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), std::path::PathBuf::from);
    let ssb = root.join("extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb");
    let traces = root.join("reference/traces");
    if !ssb.is_file() || !traces.is_dir() {
        eprintln!("no extraction or no traces; skipping");
        return;
    }
    let w = World::load(&std::fs::read(&ssb).unwrap(), |_| true).unwrap();
    let mut names = Names::parse(&std::fs::read(ssb.with_extension("psm")).unwrap(), &std::fs::read(ssb.with_extension("phm")).unwrap()).unwrap();
    names.locations = ssx3_formats::world::sdb::location_names(&std::fs::read(ssb.with_extension("sdb")).unwrap()).unwrap();
    let map = pad::InputMap::parse(&std::fs::read_to_string(root.join("extracted/DATA/CONFIG/INPUT.MAP")).unwrap());
    let anims = ssx3_ride::anim::Library::load(&root.join("extracted/DATA/CHAR")).map(Arc::new);
    let mut now = String::new();
    let mut present = BTreeSet::new();
    for (name, location, rider, sizes, stats, difficulty) in TRACES {
        let Ok(text) = std::fs::read_to_string(traces.join(name)) else {
            eprintln!("{name} missing; not scored");
            continue;
        };
        present.insert(name.to_string());
        let rows = Arc::new(replay::parse(&text).unwrap());
        let opts = Options { resync: true, rider: rider.to_string(), sizes: sizes.to_vec(), stats, difficulty, ..Options::default() };
        let score = replay::score(&w, &names, location, rows, map.clone(), anims.clone(), &opts).unwrap();
        for (kind, k) in &score.kinds {
            writeln!(now, "{name}\t{kind}\t{}\t{}", k.rows, k.stretches).unwrap();
        }
    }
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/trace_scores.txt");
    if std::env::var_os("TRACE_SCORES").is_some_and(|v| v == "accept") {
        std::fs::write(&file, &now).unwrap();
        return;
    }
    // Each trace's kinds: (rows, stretches).
    let read = |s: &str| -> BTreeMap<(String, String), (usize, usize)> {
        s.lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                Some(((f.first()?.to_string(), f.get(1)?.to_string()), (f.get(2)?.parse().ok()?, f.get(3)?.parse().ok()?)))
            })
            .filter(|((name, _), _)| present.contains(name))
            .collect()
    };
    let (was, now) = (read(&std::fs::read_to_string(&file).unwrap_or_default()), read(&now));
    let show = |v: Option<&(usize, usize)>| v.map_or("-".into(), |(rows, stretches)| format!("{rows} rows, {stretches} stretches"));
    let changes: Vec<String> = was
        .keys()
        .chain(now.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|k| was.get(k) != now.get(k))
        .map(|k| format!("  {} {}: {} -> {}", k.0, k.1, show(was.get(k)), show(now.get(k))))
        .collect();
    assert!(
        changes.is_empty(),
        "the traces' score changed; if the change follows the game's code, accept it (TRACE_SCORES=accept cargo test --release -p ssx3-ride --test traces) and say why in the commit:\n{}",
        changes.join("\n")
    );
}
