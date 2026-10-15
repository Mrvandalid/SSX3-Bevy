//! The cinematics' files and Snow Jam's NIS table (from `extracted/`;
//! skipped without it).

use std::path::PathBuf;

use ssx3_formats::nis;
use ssx3_formats::world::{nis as table, ssb};

/// The checkout holding `extracted/` (`SSX3_ROOT`, for a worktree, else
/// this one).
fn extracted() -> PathBuf {
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), PathBuf::from);
    root.join("extracted")
}

fn scripts_dir() -> PathBuf {
    extracted().join("DATA/SCRIPTS/SCDAT.BIG/data/scripts")
}

#[test]
fn every_script_parses_and_snow_jams_intros_are_its_choice() {
    let dir = scripts_dir();
    let Ok(master) = std::fs::read(dir.join("scmaster.dat")) else {
        eprintln!("no extracted scripts: skipped");
        return;
    };
    let master = nis::parse_master(&master).unwrap();
    assert_eq!(master.len(), 167);
    let names = nis::master_names(&master, &std::fs::read(dir.join("scmasterdbg.dat")).unwrap());
    assert_eq!(names[89], "race\\ra_sgb_var1");
    let mut kinds = [0usize; 8];
    for k in 0..master.len() {
        let path = dir.join(format!("{k:08}.big/scr{k:08}.isb"));
        let s = nis::parse_script(&std::fs::read(&path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(s.header.map(|h| h.id), Some(k as u32));
        for o in &s.objects {
            kinds[o.kind as usize] += 1;
        }
    }
    // Manual, target and subject cameras, directors, riders and cue lists.
    assert_eq!(kinds, [102, 69, 87, 0, 167, 447, 0, 136]);
    // Snow Jam (ARA1): Quick Play's riders at the gate, either of two
    // (situation 4), then the gate (5).
    let filter = nis::parse_filter(&std::fs::read(dir.join("scfilterARA1.dat")).unwrap()).unwrap();
    let picks = |s: usize| filter.situations[s].iter().map(|c| c.script).collect::<Vec<_>>();
    assert_eq!((picks(4), picks(5)), (vec![89, 96], vec![73]));
    // The riders' script: 420 frames, a fade from black over a second, a
    // manual camera (number 2) at mark 1 on the ground, turned about.
    let var1 = nis::parse_script(&std::fs::read(dir.join("00000089.big/scr00000089.isb")).unwrap()).unwrap();
    assert_eq!(var1.length(), 420);
    let h = var1.header.unwrap();
    assert_eq!((h.start.kind, h.start.colour, h.start.fade_in, h.start.hold, h.start.fade_out), (1, 0, 0, 0, 60));
    let cam = var1.objects.iter().find(|o| o.kind == 0).unwrap();
    let ext = nis::CameraExt::parse(&cam.ext).unwrap();
    assert_eq!((ext.reference, ext.number, ext.turn[0], ext.near, ext.far), (0x19, 2, 180.0, 5.0, 50000.0));
    // The gate's: a second on a target camera (number 1).
    let gate = nis::parse_script(&std::fs::read(dir.join("00000073.big/scr00000073.isb")).unwrap()).unwrap();
    assert_eq!(gate.length(), 60);
    assert!(gate.objects.iter().any(|o| o.kind == 1 && nis::CameraExt::parse(&o.ext).is_some_and(|e| e.number == 1)));
}

#[test]
fn snow_jams_nis_table_marks_its_start_gate() {
    let path = extracted().join("DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb");
    let Ok(file) = std::fs::read(path) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let mut marks = None;
    for g in ssb::groups(&file).unwrap() {
        for b in ssb::blocks(&g).unwrap() {
            if b.kind == ssb::kind::NIS_TABLE && b.track == 8 && marks.is_none() {
                marks = Some(table::parse(b.data).unwrap());
            }
        }
    }
    let marks = marks.expect("location 8's table");
    assert_eq!(marks.len(), 18);
    let dir = extracted().join("DATA/WORLDS/BAM.BIG/data/worlds/bam");
    let names = ssx3_formats::world::names::Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    // Marks by the instance's id within its location: the start gate (1,
    // where the intros are set), the podium's steps and floor (0, 8) and
    // the jumbotron (10); the rest none.
    let by_id = names.by_id(1);
    let named: Vec<_> = marks.iter().enumerate().filter_map(|(k, m)| Some((k, *by_id.get(&(*m)?)?))).collect();
    assert_eq!(
        named,
        [(0, "mdl_ARA1_end_bdlg_podium_steps_1000"), (1, "mdl_ARA1_startgate_mainmodules_1000"), (8, "mdl_ARA1_end_bdlg_podium_floor_1000"), (10, "mdl_ARA1_start_bldg_jumbotron")]
    );
}

#[test]
fn the_transports_fly_from_section_43s_marks() {
    let dir = scripts_dir();
    let Ok(d) = std::fs::read(dir.join("scfilterARA1.dat")) else {
        eprintln!("no extracted scripts: skipped");
        return;
    };
    let f = nis::parse_filter(&d).unwrap();
    // A course has no departure (12, 18: the peaks' own); the helicopter's
    // transition (13) and flight (14) and the gondola's (19, 20).
    assert!(f.situations[12].is_empty() && f.situations[18].is_empty());
    for s in [13usize, 14, 19, 20] {
        assert!(!f.situations[s].is_empty());
        for c in &f.situations[s] {
            let k = c.script as usize;
            let sc = nis::parse_script(&std::fs::read(dir.join(format!("{k:08}.big/scr{k:08}.isb"))).unwrap()).unwrap();
            let h = sc.header.unwrap();
            // Their own marks (section 43's), each camera on 0x1D (the
            // helicopter's) or 0x1E (the gondola's), and a black fade as
            // they end (in 30, out 30).
            assert_eq!(h.own, 1);
            assert_eq!((h.end.kind, h.end.fade_in, h.end.hold, h.end.fade_out), (1, 30, 0, 30));
            let reference = if s < 19 { 0x1D } else { 0x1E };
            assert!(sc.objects.iter().filter(|o| o.kind <= 2).filter_map(|o| nis::CameraExt::parse(&o.ext)).all(|e| e.reference == reference));
        }
    }
}
