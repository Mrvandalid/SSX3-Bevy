//! The world scripts and the riding together on Snow Jam (location 8, from
//! `extracted/`; skipped without it).

use ssx3_formats::world::{World, names::Names};
use ssx3_ride::{collide, scripted::Scripts};

#[test]
fn the_falling_billboard_becomes_a_rail() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam");
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let mut world = collide::from_world(&w, &names);
    let mut scripts = Scripts::new(&w, |l| l == 8);
    // Riding into the backcountry volume beside it (instance 2467): the
    // billboard (1643) falls over 1.33 s, and two splines become rails on
    // it (91, its top edge, and 90).
    let source = collide::Source { instance: (8, 2467), part: 0, block: None };
    scripts.touch(source);
    scripts.step(&[], Some(&mut world));
    let edge = world.rails.attached((8, 91)).expect("the top edge is a rail");
    assert!(world.rails.attached((8, 90)).is_some());
    let before = world.rails.rails[edge].points.clone();
    for _ in 0..100 {
        scripts.step(&[], Some(&mut world));
    }
    let after = &world.rails.rails[edge].points;
    let drop = before.iter().zip(after).map(|(a, b)| a.z - b.z).fold(0.0, f32::max);
    assert!(drop > 300.0, "the edge came down {drop} cm");
}
