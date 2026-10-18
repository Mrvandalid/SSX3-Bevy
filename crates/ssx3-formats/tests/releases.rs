//! The other releases' executables against PAL 1.00's (`docs/releases.md`),
//! where `SSX3_ISO` (PAL 1.00) and `SSX3_ISO_PAL_V2` / `SSX3_ISO_NTSC_U`
//! name the images; else they pass.
//!
//! - Each release is told from its image (`release::detect` on the disc).
//! - Every table the port reads from the executable by its PAL 1.00
//!   address ([`ssx3_formats::elf::Image::fixed`]) is found through the
//!   address map, and its words agree with PAL 1.00's (equal, or both
//!   pointers into their images): the port reads the same tables from all
//!   three, or this names what differs.

use std::path::PathBuf;

use ssx3_formats::data::GameData;
use ssx3_formats::elf::Image;
use ssx3_formats::release::Release;

/// The tables the port reads by PAL 1.00 address, with their lengths (the
/// readers': `hud_layout`, `ssx3_hud::{records, session, rider_view,
/// ubertricks, overlay}`, `ssx3_race::event`, `ssx3_save`, the load screen,
/// the sounds).
const TABLES: &[(u32, usize, &str)] = &[
    (0x4764F0, 169 * 0x24, "hud layout"),
    (0x43F728, 0xA28, "records' defaults"),
    (0x459EF8, 17 * 16, "records' slots"),
    (0x440370, 22 * 0x2C, "session areas"),
    (0x440738, 30 * 16, "heat records"),
    (0x440918, 18 * 20, "peak challenges"),
    (0x440B00, 70, "career stats"),
    (0x43EA10, 88 * 36, "challenge info"),
    (0x45AAE4, 15 * 0x14, "uber trick slots"),
    (0x4401A0, 17 * 20, "prizes"),
    (0x440A80, 0x60, "targets"),
    (0x45A6F8, 3 * 0x28, "reward paths"),
    (0x45AC68, 12, "earnings"),
    (0x45AC08, 0x30, "collectible tiers"),
    (0x45AC38, 0x30, "challenge tiers"),
    (0x43D550, 23 * 100, "events"),
    (0x43F670, 22, "collectible totals"),
    (0x47A748, 0x7E0, "load screen shape"),
    (0x446590, 0x1B6 * 28, "anim records"),
    (0x4896D0, 472 * 4, "anim variant ids"),
    (0x449560, 472 * 12, "anim variants"),
    (0x48C930, 0x206 * 4, "anim index names"),
    (0x43CD60, 4, "trick names"),
    (0x44C080, 256, "sound table a"),
    (0x44C190, 256, "sound table b"),
];

fn image(var: &str) -> Option<GameData> {
    let path = PathBuf::from(std::env::var_os(var)?);
    path.is_file().then(|| GameData::iso(&path).ok()).flatten()
}

fn exe(disc: &GameData) -> Image {
    let root = disc.root().to_path_buf();
    ssx3_formats::data::install(GameData::iso(disc.iso_path().unwrap()).unwrap());
    let r = ssx3_formats::release::detect(&root).expect("a known release");
    assert_eq!(ssx3_formats::release::current(), r);
    let e = Image::parse(&disc.read_rel(r.exe()).unwrap()).unwrap();
    assert_eq!(e.release, Some(r));
    e
}

#[test]
fn the_tables_agree() {
    let Some(pal) = image("SSX3_ISO") else { return };
    let pal = exe(&pal);
    assert_eq!(pal.release, Some(Release::PalV1));
    let in_image = |e: &Image, w: u32| (0x10_0000..0x60_0000).contains(&w) && e.read(w, 1).is_some();
    for (var, release) in [("SSX3_ISO_PAL_V2", Release::PalV2), ("SSX3_ISO_NTSC_U", Release::NtscU)] {
        let Some(disc) = image(var) else { continue };
        let other = exe(&disc);
        assert_eq!(other.release, Some(release));
        let mut differ = Vec::new();
        for &(at, len, what) in TABLES {
            let a = pal.fixed(at, len).unwrap_or_else(|| panic!("PAL 1.00 lacks {what}"));
            let Some(b) = other.fixed(at, len) else {
                differ.push(format!("{what} ({at:#x}): not mapped"));
                continue;
            };
            let words = |d: &[u8]| d.chunks(4).map(|c| c.iter().rev().fold(0u32, |w, &x| w << 8 | u32::from(x))).collect::<Vec<_>>();
            let bad = words(a).iter().zip(words(b)).filter(|&(&x, y)| x != y && !(in_image(&pal, x) && in_image(&other, y))).count();
            if bad > 0 {
                differ.push(format!("{what} ({at:#x}): {bad} words differ"));
            }
        }
        eprintln!("{}: {} tables checked", release.name(), TABLES.len());
        assert!(differ.is_empty(), "{}:\n{}", release.name(), differ.join("\n"));
    }
}
