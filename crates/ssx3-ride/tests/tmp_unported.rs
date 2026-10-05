use ssx3_formats::world::{World, names::Names};
use ssx3_ride::{board::Tuning, collide, line};
#[test]
fn tmp_unported() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam");
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else { return };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let mut world = collide::from_world(&w, &names);
    let mut scripts = ssx3_ride::scripted::Scripts::new(&w, |l| l == 8);
    let course = line::course(&w, 8).unwrap();
    let mut race = ssx3_ride::race::Race::new(&world, course, Tuning::default(), 6, false, 3.0);
    scripts.fire("StartlightBegin");
    while !race.over() && race.clock < 300.0 {
        let ev = race.step(&world, &ssx3_ride::board::Input::default(), &ssx3_ride::trick::TrickInput::default());
        if ev.started { scripts.fire("StartgateOpen"); }
        for (k, t) in &ev.touches { scripts.touch_by(*t, *k, *k == 0); }
        let riders: Vec<glam::Vec3> = race.racers.iter().map(|r| r.board.pos).collect();
        scripts.step_riders(&[race.racers[0].board.pos], &riders, Some(&mut world));
    }
    let rt = &scripts.runtimes[&8];
    let mut u: Vec<_> = rt.unported.iter().collect();
    u.sort();
    eprintln!("unported {u:?}; emitters {} halos {} flags {} magnets {}", rt.emitters.len(), rt.halos.len(), rt.flags.len(), rt.magnets.len());
}
