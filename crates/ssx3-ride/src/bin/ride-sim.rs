//! Rides a location's race line with the autopilot and prints how it went.
//! Collision comes from every location: races start in small neighbouring ones.
//!
//! ```text
//! ride-sim <bam.ssb> <location> [--time 400] [--subdiv 6] [--csv out.csv]
//! ```
//! `bam.psm` and `bam.phm` are read from beside `bam.ssb`. The CSV has one row
//! per step (`ssx3_ride::sim::Sample::csv`).

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use ssx3_formats::world::{World, names::Names};
use ssx3_ride::{board::Tuning, collide, line, sim};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: ride-sim <bam.ssb> <location> [--time 400] [--subdiv 6] [--csv out.csv]";
    let ssb = PathBuf::from(args.next().ok_or(usage)?);
    let location: u8 = args.next().ok_or(usage)?.parse()?;
    let (mut max_time, mut subdiv, mut csv) = (400.0, 6, None);
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(usage)?;
        match flag.as_str() {
            "--time" => max_time = value.parse()?,
            "--subdiv" => subdiv = value.parse()?,
            "--csv" => csv = Some(PathBuf::from(value)),
            _ => return Err(usage.into()),
        }
    }
    let started = std::time::Instant::now();
    let w = World::load(&std::fs::read(&ssb)?, |_| true)?;
    let names = Names::parse(&std::fs::read(ssb.with_extension("psm"))?, &std::fs::read(ssb.with_extension("phm"))?)?;
    let world = collide::from_world(&w, &names, subdiv);
    let course = line::course(&w, location).ok_or("this location has no race line")?;
    println!(
        "location {location}: race line {:.0} m to the finish ({:.0} m drawn); {} triangles; loaded in {:.1?}",
        course.finish / 100.0,
        course.line.length() / 100.0,
        world.tris.len(),
        started.elapsed()
    );
    let mut out = match &csv {
        Some(p) => {
            let mut f = std::io::BufWriter::new(std::fs::File::create(p)?);
            writeln!(f, "{}", sim::Sample::CSV_HEADER)?;
            Some(f)
        }
        None => None,
    };
    let started = std::time::Instant::now();
    // Seconds spent per 50 m of the line, and the hulls hit there.
    let mut dwell = std::collections::BTreeMap::<u32, (f32, std::collections::BTreeSet<ssx3_formats::world::model::ObjectId>)>::new();
    let mut contacts = Vec::new();
    let report = sim::ride(&world, course, &Tuning::default(), max_time, |x| {
        let bin = dwell.entry((x.s / 5000.0) as u32).or_default();
        bin.0 += sim::DT;
        if x.events.wall.is_some() {
            world.overlap_sphere(x.board.pos + x.board.normal * 90.0, 40.0, &mut contacts);
            bin.1.extend(contacts.iter().filter_map(|c| world.source(c.tri)));
        }
        if let Some(f) = out.as_mut() {
            let _ = writeln!(f, "{}", x.csv());
        }
    });
    print!("{report}");
    let hull_names = names.by_id(ssx3_formats::world::names::list::COLLISION);
    let mut slow: Vec<_> = dwell.iter().filter(|(_, (t, _))| *t > 15.0).collect();
    slow.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    for (bin, (t, hulls)) in slow.iter().take(5) {
        let named: Vec<&str> = hulls.iter().map(|id| hull_names.get(id).copied().unwrap_or("?")).collect();
        println!("  {t:.0} s spent at {}-{} m; walls hit: {}", *bin * 50, *bin * 50 + 50, if named.is_empty() { "terrain only".to_string() } else { named.join(", ") });
    }
    println!("simulated in {:.1?}", started.elapsed());
    Ok(())
}
