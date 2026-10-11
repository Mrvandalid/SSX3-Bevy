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
    let mut tables = ssx3_save::CareerTables::read(&exe).expect("tables");
    // Every default stat is 5 (`0x440B00` all zero, + 5).
    assert!(tables.stats.iter().all(|s| *s == [5; 7]));
    if let Some(bolt) = bolt() {
        tables = tables.with_outfits(&bolt);
    }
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

/// The outfit data (`extracted/DATA/CHAR/BOLTPS2.DAT`).
fn bolt() -> Option<ssx3_formats::rider::bolt::Bolt> {
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), PathBuf::from);
    let d = std::fs::read(root.join("extracted/DATA/CHAR/BOLTPS2.DAT")).ok()?;
    ssx3_formats::rider::bolt::parse(&d).ok()
}

#[test]
fn a_new_careers_outfits() {
    let (Some(exe), Some(bolt)) = (exe(), bolt()) else {
        eprintln!("no extracted/; skipped");
        return;
    };
    let tables = ssx3_save::CareerTables::read(&exe).expect("tables").with_outfits(&bolt);
    let p = ssx3_save::Profile::new_career("PLAYER 1", &tables);
    // Moby wears his defaults (the top, 46, and the T-shirt it brings, 48)
    // and his items priced −1 ("Sleekers", 133; 166; 568).
    let moby = p.worn(0);
    for id in [46, 48, 133, 166, 568] {
        assert!(moby.contains(&id), "Moby's {id} not worn: {moby:?}");
    }
    // Mac's three "II" suits (priced −1) go on in turn and come off again
    // by the links they set off; he keeps his default suit, "Sheath" (49),
    // and wears the other two items priced −1 (151, 406).
    let mac = p.worn(3);
    assert!(mac.contains(&49) && mac.contains(&151) && mac.contains(&406) && ![60, 61, 62].iter().any(|i| mac.contains(i)), "{mac:?}");
    // Every item listed; the worn ones owned.
    let items = p.outfit_items(3);
    assert_eq!(items.len(), bolt.items_of(3).count());
    assert!(items.iter().filter(|i| i.worn()).all(|i| i.owned()));
}
