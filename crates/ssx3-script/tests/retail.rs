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
}
