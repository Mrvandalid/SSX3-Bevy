//! Runs the retail world's scripts (from `extracted/`, skipped without it).

use std::path::Path;

use ssx3_formats::world::World;
use ssx3_script::vm::{self, Arg, FuncRef, Host, Value};

struct Log(Vec<(u8, Vec<Arg>)>);

impl Host for Log {
    fn native(&mut self, index: u8, args: &[Arg]) -> Value {
        self.0.push((index, args.to_vec()));
        Value::Nil
    }
}

fn world() -> Option<World> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb");
    let ssb = std::fs::read(path).ok()?;
    Some(World::load(&ssb, |l| l == 8).unwrap())
}

#[test]
fn retail_location_8_scripts_run() {
    let Some(w) = world() else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let s = &w.scripts.iter().find(|(l, _)| *l == 8).unwrap().1;
    let env = Value::new_table();
    let mut log = Log(Vec::new());
    for &k in &s.startup {
        vm::call(&s.scripts, FuncRef { script: k as usize, func: 0 }, &env, Value::Nil, &mut log);
    }
    // Script 3 defines two handlers in the environment; script 20 makes one
    // big object (native 105, 52 parameters); script 26 lists checkpoints.
    assert!(log.0.iter().any(|(i, a)| *i == 105 && a.len() == 52));
    assert_eq!(log.0.iter().filter(|(i, _)| *i == 38).count(), 2);

    // The cable car's event 1: AnimObject on itself, a sound, a UV scroll.
    let mut log = Log(Vec::new());
    let script = s.events[s.instance_events[1592].unwrap() as usize][1].unwrap();
    vm::call(&s.scripts, FuncRef { script: script as usize, func: 0 }, &env, Value::Nil, &mut log);
    let natives: Vec<u8> = log.0.iter().map(|(i, _)| *i).collect();
    assert_eq!(natives, vec![3, 31, 20]);
    let scroll = &log.0[2].1;
    let tagged = |t: u8| scroll.iter().find(|a| a.tag == t).and_then(|a| a.value.as_float());
    assert_eq!((tagged(1), tagged(3), tagged(4), tagged(11)), (Some(1544.0), Some(35.0), Some(90.0), Some(3.0)));

    // Every instance's event-1 script runs.
    let mut log = Log(Vec::new());
    for e in s.instance_events.iter().flatten() {
        if let Some(k) = s.events[*e as usize][1] {
            vm::call(&s.scripts, FuncRef { script: k as usize, func: 0 }, &env, Value::Nil, &mut log);
        }
    }
    assert!(log.0.len() > 100);

    // Running it: near the cable car, its event 1 gives it an AnimObject
    // (its sway, 2.667 s) and three copies along spline 6 at 35 km/h.
    use ssx3_script::world::Runtime;
    let mut rt = Runtime::from_world(&w, 8).unwrap();
    // The challenges' off scripts have run: the gate run's 22 gates and
    // flags (mdl_ARA1_BigCGate_1001 is instance 2342) are hidden, their
    // collision off.
    assert_eq!(s.challenges.len(), 10);
    assert!(s.challenges.iter().any(|c| c.off == Some(183) && c.scripts.first() == Some(&184)));
    assert!(!rt.drawn(2342) && rt.collision_off().any(|id| id == 2342));
    rt.step(&[glam::Vec3::new(-139_919.0, 13_165.0, -230_501.0)]);
    let anim = rt.anims[&1592];
    assert!((anim.end - 8.0 / 3.0).abs() < 1e-4 && (anim.rate - 1.0 / 60.0).abs() < 1e-6 && anim.mode == 1);
    let m = rt.splines_moving[&1592].clone();
    assert_eq!(m.count, 3);
    // Parameters 6–10 left at their defaults: its cable drawn, opaque black.
    assert_eq!(m.line, Some([1.0, 0.0, 0.0, 0.0]));
    assert!((m.speed - 972.22).abs() < 0.1 && (rt.splines_moving[&2780].speed + 972.22).abs() < 0.1);
    let copies = rt.copies(1592).unwrap();
    assert_eq!(copies.len(), 3);
    // And its hum (native 31, sound 217: TRANSPORT 17) held on it.
    use ssx3_script::world::ScriptSound;
    assert!(rt.sounds.contains(&ScriptSound::Attach { instance: 1592, object: -1, sound: 217 }), "{:?}", rt.sounds);
    // A minute on, the cars have run 583 m: round the 316 m line and on.
    for _ in 0..3600 {
        rt.step(&[]);
    }
    assert!((rt.splines_moving[&1592].s - (972.22 * 60.0) % m.length).abs() < 50.0);

    // At the go the course's start gates open: twelve AnimObjects.
    assert_eq!(ssx3_script::world::name_hash("StartgateOpen"), 234_574_462);
    let before = rt.anims.len();
    rt.fire("StartgateOpen");
    assert_eq!(rt.anims.len(), before + 12);

    // Touching the hub's info sign (instance 22, event 2): it goes
    // (RestoreNode: hidden, no collision) and its broken copy, instance
    // 1175, flies apart (MeshAnim: up 700 cm/s more) for 2 s.
    use ssx3_script::world::ObjectKind;
    rt.touch(22);
    assert_eq!((rt.objects.get(&22), rt.objects.get(&1175)), (Some(&ObjectKind::RestoreNode), Some(&ObjectKind::MeshAnim)));
    assert_eq!(rt.collision_off().filter(|&i| i == 22 || i == 1175).count(), 2);
    let start = rt.pieces(1175).unwrap();
    assert!(!start.is_empty());
    // Up at 700 cm/s and more, against 6 g (the game's 0.1 × 980 cm/s
    // added each tick to a speed per tick): five ticks on every piece is
    // higher, half a second on every one has fallen below its start.
    for _ in 0..5 {
        rt.step(&[]);
    }
    let up = rt.pieces(1175).unwrap();
    assert!(up.iter().zip(&start).all(|(a, b)| a.w_axis.z > b.w_axis.z));
    for _ in 0..25 {
        rt.step(&[]);
    }
    let down = rt.pieces(1175).unwrap();
    assert!(down.iter().zip(&start).all(|(a, b)| a.w_axis.z < b.w_axis.z));
    for _ in 0..100 {
        rt.step(&[]);
    }
    // Over after 2 s: the copy's event 4 makes it a RestoreNode.
    assert!(rt.pieces(1175).is_none());
    assert_eq!(rt.objects.get(&1175), Some(&ObjectKind::RestoreNode));
    assert!(!rt.drawn(22) && !rt.drawn(1175));
    rt.touch(22);
    assert!(!rt.mesh_anims.contains_key(&1175), "a hidden sign takes no touches");

    // The start's fire trigger (instance 644): a Debounce on itself for a
    // second, then (native 44) another instance becomes the current one and
    // gets the AnimObject; the trigger takes touches again after the second.
    rt.touch(644);
    assert!(rt.debounces.contains_key(&644) && rt.objects.get(&644) == Some(&ObjectKind::Debounce));
    let lit: Vec<u32> = rt.anims.keys().copied().filter(|&k| k != 644).collect();
    assert!(!lit.is_empty());
    rt.touch(644);
    for _ in 0..60 {
        rt.step(&[]);
    }
    assert!(!rt.debounces.contains_key(&644), "the second is over");

    // The flags' wind wanders within 0–1, a step a second of at most 0.15
    // on Peak 1.
    let mut winds = Vec::new();
    for _ in 0..600 {
        rt.step(&[]);
        winds.push(rt.wind.now);
    }
    assert!(winds.iter().all(|w| (0.0..=1.0).contains(w)));
    assert!(winds.windows(60).all(|w| (w[59] - w[0]).abs() <= 0.15 + 1e-4));
    assert!(winds.iter().any(|w| *w > 0.0));
}
