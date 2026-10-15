//! The autopilot rides real courses from the disc. Skips without `SSX3_ISO`.
//! A regression check for the physics, the collision and the rails together:
//! every course finishes, and 6 and 8 with at most five resets. Location 45
//! crosses a gap on a bridge rail that starts flush with the snow. The others
//! may reset up to 40 times in 600 s: in the air the board loses 1/300 of its
//! horizontal speed a tick (the game's, measured), so some jumps on the
//! stand-in race line fall short where a player would ollie or boost, and the
//! game's spring lets the board fly off lips the line runs over (on 32 a
//! kicker into a bridge's side).

use ssx3_formats::world::{Files, World, names::Names};
use ssx3_race::{line, sim};
use ssx3_rider::{board::Tuning, collide};

#[test]
fn autopilot_finishes_every_course() {
    let Some(path) = std::env::var_os("SSX3_ISO").map(std::path::PathBuf::from).filter(|p| p.is_file()) else {
        eprintln!("SSX3_ISO not set or not a file; skipping");
        return;
    };
    let files = Files::from_iso(&path).unwrap();
    let w = World::load(&files.ssb, |_| true).unwrap();
    let names = Names::parse(&files.psm, &files.phm).unwrap();
    let mut world = collide::from_world(&w, &names);
    // The anims, from the extraction if there is one (the touchdown's pose):
    // the checkout `SSX3_ROOT` names (a worktree has no `extracted/`), else
    // this one. Without them the autopilot rides a one-sphere body.
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), std::path::PathBuf::from);
    let anims = ssx3_rider::anim::Library::load(&root.join("extracted/DATA/CHAR"));
    for location in [6, 8, 11, 16, 24, 30, 32, 35, 42, 45, 48] {
        let course = line::course(&w, location).unwrap();
        let mut scripts = ssx3_race::scripted::Scripts::new(&w, |l| l == location);
        let report = sim::ride(&mut world, Some(&mut scripts), anims.as_ref(), course, &Tuning::default(), 600.0, |_| {});
        let resets = if matches!(location, 6 | 8) { 5 } else { 40 };
        assert!(report.finished && report.resets.len() <= resets, "location {location}: {report}");
    }
}
