//! The world's streaming on the disc's stream index (`extracted/`, or the
//! checkout `SSX3_ROOT` names; skipped without it): a Snow Jam race's
//! locations and an eye run down its race line.

use std::path::{Path, PathBuf};

use glam::Vec3;
use ssx3_formats::world::{self, sdb, ssb};
use ssx3_fx::stream::{Cache, Eye, Page, Streaming, Zone};

fn worlds() -> Option<PathBuf> {
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), PathBuf::from);
    let dir = root.join("extracted/DATA/WORLDS/BAM.BIG/data/worlds");
    dir.join("bam.sdb").exists().then_some(dir)
}

fn streaming(dir: &Path) -> (Streaming, Vec<u8>) {
    let ssb_bytes = std::fs::read(dir.join("bam.ssb")).unwrap();
    let index = sdb::parse(&std::fs::read(dir.join("bam.sdb")).unwrap()).unwrap();
    let chunks = index.pages.iter().map(|p| ssb::group_chunks(&ssb_bytes, p.offset as usize).unwrap()).collect();
    (Streaming::new(Cache::new(index, chunks), 1), ssb_bytes)
}

#[test]
fn snow_jam_streams_down_its_race_line() {
    let Some(dir) = worlds() else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let (mut s, ssb_bytes) = streaming(&dir);
    let names: Vec<String> = s.cache.index().locations.iter().map(|l| l.name.clone()).collect();
    let at = |n: &str| names.iter().position(|x| x == n).unwrap();
    let w = world::World::load(&ssb_bytes, |t| usize::from(t) == at("ARA1")).unwrap();
    let line: Vec<Vec3> = w.paths.iter().filter(|(_, rid, _)| *rid == 0).flat_map(|(_, _, p)| p.track.iter().flat_map(|t| t.points.iter().map(|&q| Vec3::from(q)))).collect();
    assert!(line.len() > 10);
    let lift = Vec3::new(0.0, 0.0, 300.0);
    let eye = |p: Vec3| [Eye { eye: p + lift, far: 30_000.0 }];
    s.load_event(0, &eye(line[0]));
    // Snow Jam's sections, TRANSP and the sky: active; the rest not loaded.
    for n in ["ARA1", "A_ARA1", "ARA1_B", "TRANSP", "ASKY"] {
        assert_eq!(s.cache.zone(at(n)), Some(Zone::Active), "{n}");
    }
    assert_eq!(s.cache.zone(at("BRA2")), Some(Zone::Unloaded));
    // Down the line at 25 m/s: count the ticks held and the pages read.
    let (mut held, mut ticks, mut missing) = (0, 0, 0);
    let speed = 2500.0 / 60.0;
    let mut p = line[0];
    // The leaves of the active locations (a location's pages are the
    // run ending at its base page).
    let ix = s.cache.index();
    let active: Vec<usize> = (0..ix.locations.len()).filter(|&l| s.cache.zone(l) == Some(Zone::Active)).collect();
    let owned = |pg: usize| active.iter().any(|&l| (ix.locations[l].base_page as usize + 1 - ix.locations[l].page_count as usize..=ix.locations[l].base_page as usize).contains(&pg));
    let leaves: Vec<(Vec3, Vec3, usize)> = ix.nodes.iter().filter_map(|n| Some((Vec3::from(n.min), Vec3::from(n.max), usize::try_from(n.page).ok()?))).filter(|&(_, _, pg)| owned(pg)).collect();
    let mut nearest_missing = f32::MAX;
    for &next in &line[1..] {
        while p.distance(next) > speed {
            p += (next - p).normalize() * speed;
            let e = eye(p);
            if !s.tick(&e) {
                held += 1;
            }
            s.draw(&e);
            ticks += 1;
            // A page of an active location within the far plane not in.
            let gap = leaves
                .iter()
                .filter(|(_, _, pg)| s.cache.page(*pg) != Some(Page::Loaded))
                .map(|(lo, hi, _)| ssx3_fx::stream::box_distance(p + lift, *lo, *hi))
                .filter(|&d| d < 30_000.0)
                .fold(f32::MAX, f32::min);
            if gap < f32::MAX {
                missing += 1;
                nearest_missing = nearest_missing.min(gap);
            }
        }
    }
    let loaded = (0..s.cache.index().pages.len()).filter(|&k| s.cache.page(k) == Some(Page::Loaded)).count();
    eprintln!("{ticks} ticks, {held} held, {missing} with a page within 300 m out (nearest {nearest_missing}); {loaded} pages in at the end");
    assert!(held * 20 < ticks, "{held} of {ticks} ticks held");
}
