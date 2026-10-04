//! The autopilot rides real courses from the disc. Skips without `SSX3_ISO`.
//! A regression check for the physics and the collision together: these two
//! courses finished with at most two resets when the test was written.

use ssx3_formats::world::{Files, World, names::Names};
use ssx3_ride::{board::Tuning, collide, line, sim};

#[test]
fn autopilot_finishes_courses_6_and_8() {
    let Some(path) = std::env::var_os("SSX3_ISO").map(std::path::PathBuf::from).filter(|p| p.is_file()) else {
        eprintln!("SSX3_ISO not set or not a file; skipping");
        return;
    };
    let files = Files::from_iso(&path).unwrap();
    let w = World::load(&files.ssb, |_| true).unwrap();
    let names = Names::parse(&files.psm, &files.phm).unwrap();
    let world = collide::from_world(&w, &names, 6);
    for location in [6, 8] {
        let course = line::course(&w, location).unwrap();
        let report = sim::ride(&world, course, &Tuning::default(), 400.0, |_| {});
        assert!(report.finished && report.resets.len() <= 5, "location {location}: {report}");
    }
}
