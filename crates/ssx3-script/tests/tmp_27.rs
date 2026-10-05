use ssx3_formats::world::{World, names::Names};
use ssx3_script::vm::{self, Arg, FuncRef, Host, Value};
struct Log(Vec<(u8, Vec<Arg>)>);
impl Host for Log { fn native(&mut self, index: u8, args: &[Arg]) -> Value { self.0.push((index, args.to_vec())); Value::Nil } }
#[test]
fn tmp_27() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam");
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else { return };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let inames = names.by_id(ssx3_formats::world::names::list::INSTANCES);
    let s = &w.scripts[0].1;
    let mut st = std::collections::BTreeMap::<String, usize>::new();
    for (i, e) in s.instance_events.iter().enumerate() {
        let Some(e) = e else { continue };
        for (ev, k) in s.events[*e as usize].iter().enumerate() {
            let Some(k) = k else { continue };
            let mut log = Log(Vec::new());
            vm::call(&s.scripts, FuncRef { script: *k as usize, func: 0 }, &Value::new_table(), Value::Nil, &mut log);
            for (n, a) in &log.0 {
                if ![27u8, 106, 99, 77].contains(n) { continue }
                let nm = inames.get(&(8, i as u32)).map(|n| n.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_')).unwrap_or("?");
                let key = format!("n{n} ev{ev} {nm} {:?}", a.iter().map(|x| (x.tag, match x.value { Value::Float(f) => format!("{f}"), Value::Int(v) => format!("{v}"), _ => format!("{:?}", x.value) })).collect::<Vec<_>>());
                *st.entry(key).or_default() += 1;
            }
        }
    }
    for (k, n) in st.iter().take(16) { eprintln!("x{n} {k}"); }
}
