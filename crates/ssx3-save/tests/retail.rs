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

/// The peak 1 race path (`reward_event_result`, `reward_grant_milestone`):
/// golds at Snow Jam and Metro-City open the rival challenge's notice; the
/// rival time challenge at Happiness the peak challenge's; a medal in the
/// time challenge too makes the path done: milestone 5, the peak 2 pass.
#[test]
fn the_peak_1_race_path_gives_the_peak_2_pass() {
    let Some(exe) = exe() else { return };
    let t = ssx3_save::RewardTables::read(&exe).expect("rewards");
    assert_eq!(t.paths[0][0], [(0, 0), (0, 1), (4, 14), (6, 1), (-1, 0)]);
    assert_eq!(t.paths[0][1], [(1, 5), (3, 8), (2, 11), (5, 14), (9, 5)]);
    assert_eq!(t.earnings, [100_000, 250_000, 1_000_000]);
    assert_eq!(t.collectible_tiers[0], [155, 100, 70, 40]);
    assert_eq!(t.challenge_tiers[2], [21, 18, 16, 12]);
    assert_eq!((t.event_peak(0), t.event_peak(4), t.event_peak(15)), (0, 2, 1));
    assert_eq!((t.path_of(0, 1), t.path_of(5, 14), t.path_of(10, 3)), (Some(0), Some(1), Some(1)));
    let tables = ssx3_save::CareerTables::read(&exe).unwrap();
    let econ = ssx3_save::Economy::read(&exe).unwrap();
    let records = ssx3_hud::records::Records::defaults(&exe).unwrap();
    let slot = |e: i32, ty: u8| records.slot(e, ty);
    let mut p = ssx3_save::Profile::new_career("PLAYER 1", &tables);
    let zoe = 4;
    let mut s = ssx3_save::Session { earnings_goal: p.next_earnings_goal(zoe, &t), ..Default::default() };
    let at = |event: i32, ty: u8| ssx3_save::EventAt { event, event_type: ty, slot: records.slot(event, ty), peak: t.event_peak(event).max(0) as usize };
    let f0 = p.flags(zoe);
    assert_eq!(f0 >> 6 & 1, 1);
    p.event_result_full(zoe, &econ, &t, &slot, at(0, 0), 1, &mut s, &mut || 0);
    // Snow Jam's gold: the peak's first gold in a race (17).
    assert!(p.milestone_granted(zoe, 17));
    assert_eq!(p.flags(zoe) >> 6 & 1, 1);
    p.event_result_full(zoe, &econ, &t, &slot, at(1, 0), 2, &mut s, &mut || 0);
    assert_eq!(p.flags(zoe) >> 6 & 1, 0, "the rival challenge's notice");
    assert_eq!(p.flags(zoe) >> 14 & 1, 1);
    p.event_result_full(zoe, &econ, &t, &slot, at(14, 4), 1, &mut s, &mut || 0);
    assert_eq!(p.flags(zoe) >> 14 & 1, 0, "the peak challenge's notice");
    assert!(p.milestone_granted(zoe, 20));
    assert!(!p.milestone_granted(zoe, 5));
    assert_eq!(p.flags(zoe) >> 12 & 1, 1);
    p.event_result_full(zoe, &econ, &t, &slot, at(1, 6), 3, &mut s, &mut || 0);
    assert!(p.milestone_granted(zoe, 5), "the path's milestone");
    assert_eq!(p.flags(zoe) >> 12 & 1, 0, "the peak 2 pass");
    assert!(s.log.iter().any(|g| g.milestone == 5 && g.kind == 2));
}

/// The milestones' picks (`reward_pick_unowned`, the bolt picks): the
/// peak 1 race path gives four cards and a poster, each a different one
/// not owned, logged; the first gold on peak 1 one of Zoe's peak 1 items,
/// owned after.
#[test]
fn the_milestones_pick_their_items() {
    let Some(exe) = exe() else { return };
    let Some(root) = std::env::var_os("SSX3_ROOT") else { return };
    let ext = std::path::Path::new(&root).join("extracted");
    let Ok(boltd) = std::fs::read(ext.join("DATA/CHAR/BOLTPS2.DAT")) else { return };
    let bolt = ssx3_formats::rider::bolt::parse(&boltd).unwrap();
    let mut t = ssx3_save::RewardTables::read(&exe).expect("rewards");
    t.item_counts = [43, 116, 100, 2, 28];
    t.bolts = bolt.items.iter().map(|i| (i.character, i.id, i.flags, i.price)).collect();
    let tables = ssx3_save::CareerTables::read(&exe).unwrap().with_outfits(&bolt);
    let records = ssx3_hud::records::Records::defaults(&exe).unwrap();
    let slot = |e: i32, ty: u8| records.slot(e, ty);
    let mut p = ssx3_save::Profile::new_career("PLAYER 1", &tables);
    let zoe = 4;
    let mut s = ssx3_save::Session::default();
    let mut n = 7u32;
    let mut draw = || {
        n = n.wrapping_mul(1103515245).wrapping_add(12345);
        n >> 16 & 0x7FFF
    };
    p.grant_milestone(zoe, &t, &slot, 5, &mut s, &mut draw);
    let cards: Vec<u32> = s.log.iter().filter(|g| g.kind == 4).map(|g| g.value).collect();
    assert_eq!(cards.len(), 4);
    assert!(cards.iter().all(|&i| p.owns(zoe, ssx3_save::Unlock::Cards, i as usize)));
    let mut uniq = cards.clone();
    uniq.sort_unstable();
    uniq.dedup();
    assert_eq!(uniq.len(), 4);
    assert_eq!(s.log.iter().filter(|g| g.kind == 3).count(), 1);
    p.grant_milestone(zoe, &t, &slot, 17, &mut s, &mut draw);
    let item = s.log.iter().find(|g| g.kind == 9).expect("an item of peak 1").value as u16 as i16;
    assert!(p.outfit_items(zoe).iter().any(|i| i.id as i16 == item && i.owned()));
}
