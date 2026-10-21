//! The editor's course check: `ride-sim`'s solo run (`ssx3_race::sim::ride`,
//! the autopilot on the race line) on the world the edits make, on a thread
//! of its own, so an edit's effect on the course is known without riding it:
//! whether the line can still be finished, how long it takes, where the
//! rider was held up.

use ssx3_formats::world::World;
use ssx3_formats::world::names::Names;
use ssx3_mods::map_edit::Edits;
use ssx3_rider::board::Tuning;
use ssx3_rider::collide;

/// The longest run (s) before the check gives up, as `ride-sim`'s default.
const MAX_TIME: f32 = 400.0;

/// Rides `location`'s race line through the world at `world_path` with
/// `edits` applied, and says how it went.
pub fn run(world_path: &str, edits: &Edits, location: u8) -> String {
    match ride(world_path, edits, location) {
        Ok(s) => s,
        Err(e) => format!("the check failed: {e}"),
    }
}

fn ride(world_path: &str, edits: &Edits, location: u8) -> Result<String, Box<dyn std::error::Error>> {
    let started = std::time::Instant::now();
    let ssb = std::path::Path::new(world_path);
    let mut w = World::load(&ssx3_formats::data::read(ssb)?, |_| true)?;
    let r = edits.apply(&mut w);
    let mut names = Names::parse(&ssx3_formats::data::read(ssb.with_extension("psm"))?, &ssx3_formats::data::read(ssb.with_extension("phm"))?)?;
    names.locations = ssx3_formats::world::sdb::location_names(&ssx3_formats::data::read(ssb.with_extension("sdb"))?)?;
    // The race's locations and their order, as `ride-sim` loads them.
    let loaded = ssx3_race::replay::race_locations(ssb, location);
    let held = |l: u8| loaded.as_ref().is_none_or(|k| k.get(usize::from(l)).copied().unwrap_or(false));
    let mut world = collide::from_world_in(&w, &names, held);
    for (l, &a) in ssx3_race::replay::race_arrivals(ssb, location).unwrap_or_default().iter().enumerate() {
        world.set_arrival(l as u8, a);
    }
    let scripted = |l: u8| if loaded.is_some() { held(l) } else { l == location };
    let mut scripts = ssx3_race::scripted::Scripts::new_with_rules(&w, scripted, [0, 1, 0], ssx3_rider::rules::Rules::default().race);
    let course = ssx3_race::line::course(&w, location).ok_or("this location has no race line")?;
    let to_finish = course.finish / 100.0;
    let anims = ssb.ancestors().nth(6).and_then(|x| ssx3_rider::anim::Library::load(&x.join("DATA/CHAR")));
    let report = ssx3_race::sim::ride(&mut world, Some(&mut scripts), anims.as_ref(), course, &Tuning::default(), MAX_TIME, |_| {});
    let refused = if r.refused.is_empty() { String::new() } else { format!("refused: {}\n", r.refused.join("; ")) };
    Ok(format!("race line {to_finish:.0} m to the finish\n{refused}{report}checked in {:.1?}", started.elapsed()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_mods::map_edit::{Edit, Line, PathEdit};

    /// Snow Jam rides to the finish as the disc has it, and its race line
    /// grows by a piece bent out: the check sees the edits.
    #[test]
    fn the_check_rides_the_edited_course() {
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        let ssb = root.join("DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb");
        let Ok(bytes) = ssx3_formats::data::read(&ssb) else {
            eprintln!("skipped: no dump at {}", root.display());
            return;
        };
        let path = ssb.to_string_lossy().into_owned();
        let disc = run(&path, &Edits::default(), 8);
        assert!(disc.contains("finished"), "{disc}");
        let w = World::load(&bytes, |t| t == 8).unwrap();
        let (_, _, paths) = w.paths.iter().find(|(l, r, _)| *l == 8 && *r == 0).unwrap();
        let mut points: Vec<bevy::math::Vec3> = paths.track[5].points.iter().map(|&p| bevy::math::Vec3::from(p)).collect();
        let mid = points.len() / 2;
        points[mid] += bevy::math::Vec3::new(2000.0, 2000.0, 0.0);
        let edits = Edits { edits: vec![Edit::Path(PathEdit { block: (8, 0), line: Line::Race, index: 5, points })] };
        let bent = run(&path, &edits, 8);
        let metres = |s: &str| s.lines().next().and_then(|l| l.split_whitespace().nth(2)).and_then(|m| m.parse::<f32>().ok()).unwrap();
        assert!(metres(&bent) > metres(&disc) + 30.0, "{disc}\n{bent}");
    }
}
