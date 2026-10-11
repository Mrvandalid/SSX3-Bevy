//! The Big Challenges' missions on Snow Jam (location 8, from
//! `extracted/`; skipped without it): a challenge offered, started, its
//! stages passed by touching their gates, completed.

use ssx3_formats::world::{World, names::Names};
use ssx3_ride::{collide, scripted::Scripts};
use ssx3_script::world::mission::{ChallengeInfo, MissionOutput, Progress};

fn root() -> std::path::PathBuf {
    std::env::var_os("SSX3_ROOT").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), std::path::PathBuf::from)
}

#[test]
fn a_challenge_runs_its_stages_to_its_end() {
    let dir = root().join("extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam");
    let (Ok(ssb), Ok(exe)) = (std::fs::read(dir.with_extension("ssb")), std::fs::read(root().join("extracted/SLES_516.97"))) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let exe = ssx3_formats::elf::Image::parse(&exe).unwrap();
    let table = ChallengeInfo::table(exe.read(0x43EA10, 88 * 36).unwrap());
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let mut world = collide::from_world(&w, &names);
    // World Circuit's free ride: kind 4, mode 0, type 12.
    let mut scripts = Scripts::new_in(&w, |l| l == 8, [4, 0, 12]);
    // Every challenge open and offered (bits 0 and 4).
    let progress = Progress { words: vec![0x11; 88], table, changed: false };
    scripts.start_missions(progress, true);
    let ms = scripts.missions.as_ref().unwrap();
    assert_eq!(ms.list.len(), 10);
    // The first, 0x0472BFB2: two stages, gates 0x770 and 0x210.
    let id = 0x0472_BFB2;
    let k = ms.list.iter().position(|m| m.id() == id).unwrap();
    assert_eq!(ms.list[k].record.stages.len(), 2);
    // Its start chosen (overlay 29's Yes, `0x30B268`): the next tick ends
    // the choice (`challenge_end`) by starting it.
    scripts.missions.as_mut().unwrap().choose(1, Some(id));
    scripts.step(&[], Some(&mut world));
    let ms = scripts.missions.as_ref().unwrap();
    assert_eq!(ms.list[k].state, ssx3_script::world::mission::RUNNING);
    let out = scripts.take_mission_outputs();
    assert!(out.contains(&MissionOutput::Started { rider: 0 }));
    // Its start script put the rider at the challenge's start.
    assert!(scripts.take_effects().iter().any(|(r, e)| *r == 0 && matches!(e, ssx3_script::world::RiderEffect::Respawn(_))));
    // The first gate, then the second.
    scripts.touch(collide::Source { instance: (8, 0x770), part: 0, block: None });
    scripts.step(&[], Some(&mut world));
    assert_eq!(scripts.missions.as_ref().unwrap().list[k].stage, 1);
    scripts.touch(collide::Source { instance: (8, 0x210), part: 0, block: None });
    scripts.step(&[], Some(&mut world));
    let ms = scripts.missions.as_ref().unwrap();
    assert_eq!(ms.list[k].state, ssx3_script::world::mission::ENDED);
    assert!(ms.progress.bit(id, 3), "done");
    assert_eq!(ms.under_way, -1);
    let out = scripts.take_mission_outputs();
    assert!(out.contains(&MissionOutput::Completed { rider: 0, money: 2000 }), "{out:?}");
    assert!(out.contains(&MissionOutput::SoundSuccess));
}
