//! The Big Challenges' missions on Snow Jam (location 8, from
//! `extracted/`; skipped without it): a challenge offered, started, its
//! stages passed by touching their gates, completed.

use ssx3_formats::world::{World, names::Names};
use ssx3_race::scripted::Scripts;
use ssx3_rider::collide;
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
    let words = ms.progress.words.clone();
    let out = scripts.take_mission_outputs();
    assert!(out.contains(&MissionOutput::Completed { rider: 0, money: 2000 }), "{out:?}");
    assert!(out.contains(&MissionOutput::SoundSuccess));
    // The replay begins again from here, and the music's challenge end came
    // with the start (`challenge_end`'s result 1).
    assert!(out.contains(&MissionOutput::ReplayRestart));

    // The words written back, as the save keeps them, made into a new run's
    // missions: the challenge is done, so riding it again pays nothing.
    let table = ChallengeInfo::table(exe.read(0x43EA10, 88 * 36).unwrap());
    let mut scripts = Scripts::new_in(&w, |l| l == 8, [4, 0, 12]);
    scripts.start_missions(Progress { words, table, changed: false }, true);
    assert!(scripts.missions.as_ref().unwrap().progress.bit(id, 3));
    scripts.missions.as_mut().unwrap().choose(1, Some(id));
    scripts.step(&[], Some(&mut world));
    scripts.take_mission_outputs();
    scripts.touch(collide::Source { instance: (8, 0x770), part: 0, block: None });
    scripts.step(&[], Some(&mut world));
    scripts.touch(collide::Source { instance: (8, 0x210), part: 0, block: None });
    scripts.step(&[], Some(&mut world));
    let out = scripts.take_mission_outputs();
    assert!(out.contains(&MissionOutput::Completed { rider: 0, money: 0 }), "{out:?}");
}

/// An event entered from free ride (`section_enter_event`, state 1 and its
/// leave, `0x234628`): the mode bytes become the event's and every mission
/// is destroyed (`wscript_lists_clear`) before `challenges_start`, which
/// outside free ride makes none and puts every challenge's objects away:
/// the Big Challenges' green markers are drawn as in the event loaded
/// directly.
#[test]
fn an_event_entered_from_free_ride_puts_the_challenges_away() {
    let dir = root().join("extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam");
    let (Ok(ssb), Ok(exe)) = (std::fs::read(dir.with_extension("ssb")), std::fs::read(root().join("extracted/SLES_516.97"))) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let exe = ssx3_formats::elf::Image::parse(&exe).unwrap();
    let table = ChallengeInfo::table(exe.read(0x43EA10, 88 * 36).unwrap());
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let progress = || Progress { words: vec![0x11; 88], table: table.clone(), changed: false };
    // The markers: mdl_EHP3_bigchal_green_ext_01 and _int_01.
    let markers = |s: &Scripts| {
        let rt = &s.runtimes[&8];
        (0..20_000u32).filter(|&id| matches!(rt.instance_model(id), Some((8, 66 | 468)))).map(|id| rt.drawn(id)).collect::<Vec<_>>()
    };
    let mut scripts = Scripts::new_in(&w, |l| l == 8, [4, 0, 12]);
    scripts.start_missions(progress(), true);
    let free = markers(&scripts);    assert_eq!(free.len(), 12);
    // Snow Jam's race entered: kind 0, World Circuit, type 0.
    scripts.set_modes([0, 0, 0]);
    scripts.clear_missions();
    scripts.start_missions(progress(), false);
    assert!(scripts.missions.as_ref().is_some_and(|ms| ms.list.is_empty() && !ms.mission_mode));
    let entered = markers(&scripts);
    // The race loaded directly.
    let mut direct = Scripts::new_in(&w, |l| l == 8, [0, 0, 0]);
    direct.start_missions(progress(), false);
    assert!(free.iter().all(|&d| d) && entered.iter().all(|&d| !d), "free ride {free:?}, entered {entered:?}");
    assert_eq!(entered, markers(&direct));
}

/// The challenge records' music kinds (`+0x22`, `big_challenge_music`):
/// each 0–4.
#[test]
fn the_challenges_music_kinds() {
    let Ok(exe) = std::fs::read(root().join("extracted/SLES_516.97")) else {
        eprintln!("no executable: skipped");
        return;
    };
    let exe = ssx3_formats::elf::Image::parse(&exe).unwrap();
    let table = ChallengeInfo::table(exe.read(0x43EA10, 88 * 36).unwrap());
    let mut counts = [0; 5];
    for c in &table {
        assert!((0..5).contains(&c.music), "{:08X}: {}", c.id, c.music);
        counts[c.music as usize] += 1;
    }
    eprintln!("music kinds 0–4: {counts:?}");
}
