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
use ssx3_race::pad;
use ssx3_race::replay::{self, Options};
use ssx3_race::save_state::SaveState;

/// The traces. Snow Jam (location 8) as Zoe: Trace 7 (from the gate, with
/// grinding, crashes, a reset and riding switch) holds what the replay
/// took then; trace 8 adds the trick level and its timer, and an Uber
/// grind; traces 9 and 10 the bones and crash fields through air crashes
/// into trees, and an Uber grind started during a rail spin (10, at 5396);
/// trace 11 the drawn rider's whole matrix and the last wall's normal,
/// through carves, wall hits and crashes; trace 12 the sphere tree and the
/// anim layers, with an Uber grind and a long boosted spin; trace 13 the
/// layers' instances and the absorption; trace 14 punches, rider contact
/// and crashes. Metro City (location 16) as Allegra: trace 2, a whole race
/// against five AI riders (`metrocity-allegra-2.csv` cut to its race, ticks
/// 0–11932). Zoe on a World Circuit career with every stat at 25: Peak 1's
/// back country (location 6, the course `ABC1`, event 14) in free ride,
/// solo; and the Intimidator race on Peak 2 (location 32, `DRA4`, event 3)
/// against five AI riders; and that race again in Quick Play from a save
/// state PCSX2 can replay its inputs from (`reference/recordings/det-i.csv`,
/// ticks 0–7188, the whole race, its state read by the probe). On that
/// career too, solo, a free ride into an event (`fr2ev-a.csv`, a PCSX2
/// input recording replayed): the free ride on Peak 2's lodge area D
/// (location 27, event 20; ticks 203–3628, into the slope style's start,
/// whose locations native 68 streamed in on the way, `also`) and the slope
/// style it entered (DSS2, location 35, event 6; ticks 0–12417, its state
/// the event's set-up). The career and set-up a
/// trace was ridden on come from its save state beside it
/// (`<trace>.state.toml`; the first two World Circuit traces' written by
/// hand, `docs/traces.md`); a trace without one is a new
/// career's Quick Play race.
struct Trace {
    file: &'static str,
    location: u8,
    /// The player's character, for a trace without the style mask.
    rider: &'static str,
    /// The model sizes the trace doesn't hold (`--size`).
    sizes: &'static [(usize, f32)],
    /// The locations of the events the trace rode into, streamed in under
    /// it (`ride-trace --also`, `Options::streamed`).
    also: &'static [u8],
}

const fn new(file: &'static str, location: u8, rider: &'static str, sizes: &'static [(usize, f32)]) -> Trace {
    Trace { file, location, rider, sizes, also: &[] }
}

const TRACES: [Trace; 16] = [
    new("snowjam-zoe-5.csv", 8, "zoe", &[(2, 1.0)]),
    new("snowjam-zoe-6.csv", 8, "zoe", &[(2, 1.0)]),
    new("snowjam-zoe-7.csv", 8, "zoe", &[]),
    new("snowjam-zoe-8.csv", 8, "zoe", &[]),
    new("snowjam-zoe-9.csv", 8, "zoe", &[]),
    new("snowjam-zoe-10.csv", 8, "zoe", &[]),
    new("snowjam-zoe-11.csv", 8, "zoe", &[]),
    new("snowjam-zoe-12.csv", 8, "zoe", &[]),
    new("snowjam-zoe-13.csv", 8, "zoe", &[]),
    new("snowjam-zoe-14.csv", 8, "zoe", &[]),
    new("metrocity-allegra-2-race.csv", 16, "allegra", &[]),
    new("peak1-race-a.csv", 6, "zoe", &[]),
    new("intimidator-zoe-race.csv", 32, "zoe", &[]),
    new("det-i.csv", 32, "zoe", &[]),
    Trace { file: "fr2ev-a-free.csv", location: 27, rider: "zoe", sizes: &[], also: &[35] },
    new("fr2ev-a-event.csv", 35, "zoe", &[]),
];

/// A trace's save state: the one beside it, else the repository's copy
/// (`tests/states/`: the states written by hand for traces recorded
/// before the probe read them); none, a new career's Quick Play race.
fn save_state(trace: &Path) -> Option<SaveState> {
    SaveState::beside(trace).unwrap().or_else(|| {
        let ours = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/states").join(trace.file_name()?).with_extension("state.toml");
        ours.is_file().then(|| SaveState::load(&ours).unwrap())
    })
}

/// Every state kept in the repository parses.
#[test]
fn the_kept_states_parse() {
    for e in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/states")).unwrap() {
        let path = e.unwrap().path();
        let s = SaveState::load(&path).unwrap();
        assert!(s.source.is_some(), "{}: say where it came from", path.display());
    }
}

#[test]
fn reference_traces_keep_their_score() {
    // The checkout holding `extracted/` and `reference/` (`SSX3_ROOT`, for a
    // worktree without them), else this one.
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), std::path::PathBuf::from);
    // The game's data: the dump, or with `SSX3_TRACES_FROM_ISO` set, the
    // disc image `SSX3_ISO` names, read in place (`ssx3_formats::data`).
    let data = match (std::env::var_os("SSX3_TRACES_FROM_ISO"), std::env::var_os("SSX3_ISO")) {
        (Some(_), Some(iso)) => ssx3_formats::data::install(ssx3_formats::data::GameData::iso(iso).unwrap()).root().to_path_buf(),
        _ => root.join("extracted"),
    };
    let ssb = data.join("DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb");
    let traces = root.join("reference/traces");
    if !ssx3_formats::data::is_file(&ssb) || !traces.is_dir() {
        eprintln!("no extraction or no traces; skipping");
        return;
    }
    let read = |p: &Path| ssx3_formats::data::read(p).unwrap();
    let w = World::load(&read(&ssb), |_| true).unwrap();
    let mut names = Names::parse(&read(&ssb.with_extension("psm")), &read(&ssb.with_extension("phm"))).unwrap();
    names.locations = ssx3_formats::world::sdb::location_names(&read(&ssb.with_extension("sdb"))).unwrap();
    let map = pad::InputMap::parse(&ssx3_formats::data::read_to_string(data.join("DATA/CONFIG/INPUT.MAP")).unwrap());
    let anims = ssx3_rider::anim::Library::load(&data.join("DATA/CHAR")).map(Arc::new);
    let mut now = String::new();
    let mut present = BTreeSet::new();
    for Trace { file: name, location, rider, sizes, also } in TRACES {
        // The recorded races (`reference/recordings/`) beside the traces.
        let path = [traces.join(name), root.join("reference/recordings").join(name)].into_iter().find(|p| p.is_file()).unwrap_or_else(|| traces.join(name));
        let Ok(text) = std::fs::read_to_string(&path) else {
            eprintln!("{name} missing; not scored");
            continue;
        };
        present.insert(name.to_string());
        let rows = Arc::new(replay::parse(&text).unwrap());
        let opts = Options {
            resync: true,
            rider: rider.to_string(),
            sizes: sizes.to_vec(),
            save: save_state(&path),
            locations: replay::race_locations(&ssb, location),
            arrivals: replay::race_arrivals(&ssb, location),
            streamed: replay::streamed_locations(&ssb, also),
            ..Options::default()
        };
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
        "the traces' score changed; if the change follows the game's code, accept it (TRACE_SCORES=accept cargo test --release -p ssx3-race --test traces) and say why in the commit:\n{}",
        changes.join("\n")
    );
}
