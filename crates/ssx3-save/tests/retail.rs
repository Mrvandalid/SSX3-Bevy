//! A new career and the global save from the retail executable (skipped
//! without `extracted/`).

use std::path::PathBuf;

/// The checkout holding `extracted/` (`SSX3_ROOT`, for a worktree, else
/// this one).
fn exe() -> Option<ssx3_formats::elf::Image> {
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), PathBuf::from);
    let d = std::fs::read(root.join("extracted/SLES_516.97")).ok()?;
    ssx3_formats::elf::Image::parse(&d).ok()
}

#[test]
fn a_new_career_and_the_disc_records_round_trip() {
    let Some(exe) = exe() else {
        eprintln!("no extracted/SLES_516.97; skipped");
        return;
    };
    let tables = ssx3_save::CareerTables::read(&exe).expect("tables");
    // Every default stat is 5 (`0x440B00` all zero, + 5).
    assert!(tables.stats.iter().all(|s| *s == [5; 7]));
    let p = ssx3_save::Profile::new_career("PLAYER 1", &tables);
    assert_eq!(ssx3_save::Profile::from_card(&p.to_card()), Some(p));

    let records = ssx3_hud::records::Records::defaults(&exe).expect("records");
    let g = ssx3_save::Global::new(&records);
    let back = ssx3_save::Global::from_card(&g.to_card()).expect("checksum");
    let mut r = ssx3_hud::records::Records::defaults(&exe).unwrap();
    r.rows.clear();
    assert!(r.load_bytes(&back.records));
    assert_eq!(r.rows, records.rows);
    assert_eq!(r.value(0, 0, 0), 177);
}
