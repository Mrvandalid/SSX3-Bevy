//! The releases of SSX 3 for the PS2 the port reads (`docs/releases.md`):
//! PAL 1.00 (the port's reference: its traces, literals and addresses),
//! PAL 2.00 and NTSC-U, told apart by the executable `SYSTEM.CNF` boots
//! and PCSX2's CRC of it ([`elf_crc`]).
//!
//! The port names every place in the executable by its PAL 1.00 address
//! (`docs/code/`). The other releases' code and data lie elsewhere, a few
//! hundred bytes on: [`Release::at`] finds a PAL 1.00 address in another
//! release's executable through its address map (ranges of PAL 1.00
//! addresses and how far on they lie there; `release_maps.rs`, made by
//! `ssx3-extract release-map`, which matches the executables' functions and
//! data; addresses only, no bytes of the game). [`crate::elf::Image`] knows
//! its release and reads by PAL 1.00 address through it
//! ([`crate::elf::Image::fixed`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::elf;

#[path = "release_maps.rs"]
mod maps;

/// A release of SSX 3 for the PS2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum Release {
    /// The European release, version 1.00 (`SLES-51697`): the port's
    /// reference.
    #[default]
    PalV1,
    /// The European release, version 2.00 (`SLES-51697`, `VER=2.00`).
    PalV2,
    /// The North American release (`SLUS-20772`).
    NtscU,
}

/// The executables the releases boot.
pub const PAL_EXE: &str = "SLES_516.97";
pub const NTSC_EXE: &str = "SLUS_207.72";

/// PCSX2's CRC of a PS2 executable: the XOR of its little-endian words
/// (the name of its cheat and patch files).
pub fn elf_crc(bytes: &[u8]) -> u32 {
    bytes.chunks_exact(4).fold(0, |c, w| c ^ u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
}

impl Release {
    pub const ALL: [Release; 3] = [Release::PalV1, Release::PalV2, Release::NtscU];

    /// The executable `SYSTEM.CNF` boots, at the disc's root.
    pub fn exe(self) -> &'static str {
        match self {
            Release::PalV1 | Release::PalV2 => PAL_EXE,
            Release::NtscU => NTSC_EXE,
        }
    }

    /// PCSX2's CRC of the executable.
    pub fn crc(self) -> u32 {
        match self {
            Release::PalV1 => 0xCE94_2B2A,
            Release::PalV2 => 0x2326_C5C8,
            Release::NtscU => 0x08FF_F00D,
        }
    }

    /// The disc's serial.
    pub fn serial(self) -> &'static str {
        match self {
            Release::PalV1 | Release::PalV2 => "SLES-51697",
            Release::NtscU => "SLUS-20772",
        }
    }

    /// Its name for people: region and version.
    pub fn name(self) -> &'static str {
        match self {
            Release::PalV1 => "PAL 1.00",
            Release::PalV2 => "PAL 2.00",
            Release::NtscU => "NTSC-U 1.00",
        }
    }

    /// A short name for flags and file names.
    pub fn id(self) -> &'static str {
        match self {
            Release::PalV1 => "pal1",
            Release::PalV2 => "pal2",
            Release::NtscU => "ntsc",
        }
    }

    pub fn from_id(id: &str) -> Option<Release> {
        Release::ALL.into_iter().find(|r| r.id().eq_ignore_ascii_case(id))
    }

    /// The release whose executable has this CRC.
    pub fn from_crc(crc: u32) -> Option<Release> {
        Release::ALL.into_iter().find(|r| r.crc() == crc)
    }

    /// An NTSC release: the console's display at 60 Hz, the 512 × 448
    /// frame.
    pub fn is_ntsc(self) -> bool {
        self == Release::NtscU
    }

    /// The display's frames a second, which the main loop's passes follow
    /// (`ssx3_audio::frame`); the logic ticks at 60 Hz on both (its timer,
    /// `timer_install(60)`, is the same code in all three).
    pub fn display_hz(self) -> u32 {
        if self.is_ntsc() { 60 } else { 50 }
    }

    /// The frame buffer's height (`renderer_video_modes_init`'s table,
    /// `0x44B040`: 512 on PAL, 448 on NTSC; 512 wide on both).
    pub fn frame_height(self) -> u32 {
        if self.is_ntsc() { 448 } else { 512 }
    }

    /// The languages on the disc, by the options word's language (bits
    /// 22–24): American, French, German, Spanish on the PAL discs;
    /// American alone on NTSC (its `DATA/LOCALE` holds only the `AMER`
    /// tables, `DATA/AUDIO` only `ENGLISH.BIG`).
    pub fn languages(self) -> &'static [&'static str] {
        if self.is_ntsc() { &["AMER"] } else { &["AMER", "FREN", "GRMN", "SPAN"] }
    }

    /// What an install of the disc writes (`GameData::files`): its files
    /// and their bytes (`tests/data_retail.rs` checks them).
    pub fn install_size(self) -> (usize, u64) {
        match self {
            Release::PalV1 => (10120, 3_491_837_295),
            Release::PalV2 => (10120, 3_491_837_755),
            Release::NtscU => (9931, 3_176_371_754),
        }
    }

    /// The address map's ranges: PAL 1.00's `[start, end)` found `delta`
    /// bytes on in this release (none for PAL 1.00 itself).
    pub fn map(self) -> &'static [(u32, u32, i32)] {
        match self {
            Release::PalV1 => &[],
            Release::PalV2 => maps::PAL_V2,
            Release::NtscU => maps::NTSC_U,
        }
    }

    /// A PAL 1.00 address in this release's executable: itself on PAL
    /// 1.00; else through the map, `None` where the map has no range (code
    /// that changed, or nothing matched).
    pub fn at(self, pal: u32) -> Option<u32> {
        if self == Release::PalV1 {
            return Some(pal);
        }
        let map = self.map();
        let k = map.partition_point(|r| r.0 <= pal).checked_sub(1)?;
        let (start, end, delta) = map[k];
        (pal >= start && pal < end).then(|| pal.wrapping_add_signed(delta))
    }

    /// [`Self::at`] for `len` bytes, all in one range of the map.
    pub fn at_range(self, pal: u32, len: usize) -> Option<u32> {
        let a = self.at(pal)?;
        if len > 1 {
            let last = pal.checked_add(len as u32 - 1)?;
            (self.at(last)? == a.wrapping_add(len as u32 - 1)).then_some(a)
        } else {
            Some(a)
        }
    }
}

impl std::fmt::Display for Release {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} ({})", self.name(), self.serial())
    }
}

/// The executable under a dump or the data's root (`root`): the PAL one,
/// else the NTSC one, through the installed data (`crate::data`); the PAL
/// path when neither is there.
pub fn exe_path(root: &Path) -> PathBuf {
    let pal = root.join(PAL_EXE);
    if crate::data::is_file(&pal) {
        return pal;
    }
    let ntsc = root.join(NTSC_EXE);
    if crate::data::is_file(&ntsc) { ntsc } else { pal }
}

/// Releases found, by root and the image the data was installed from (an
/// image's root is always `<disc>`).
type Found = HashMap<(PathBuf, Option<PathBuf>), Option<Release>>;
static DETECTED: Mutex<Option<Found>> = Mutex::new(None);

/// The release of the data at `root` (a dump or the data's root), from
/// its executable's CRC; `None` for an executable the port doesn't know or
/// none. Remembered by root (and image).
pub fn detect(root: &Path) -> Option<Release> {
    let key = (root.to_path_buf(), crate::data::current().and_then(|d| d.iso_path().map(Path::to_path_buf)));
    if let Some(r) = DETECTED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&key).copied()) {
        return r;
    }
    let r = crate::data::read(exe_path(root)).ok().and_then(|d| Release::from_crc(elf_crc(&d)));
    DETECTED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(key, r);
    r
}

/// The executable under `root`, parsed (its release known: [`elf::Image::release`]).
pub fn load_exe(root: &Path) -> Option<elf::Image> {
    crate::data::read(exe_path(root)).ok().and_then(|d| elf::Image::parse(&d).ok())
}

/// The release of the installed data (`crate::data::root`), else of a dump
/// at `extracted/`; PAL 1.00 when neither says.
pub fn current() -> Release {
    let root = crate::data::root().unwrap_or_else(|| PathBuf::from("extracted"));
    detect(&root).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_are_sorted_and_disjoint() {
        for r in Release::ALL {
            let m = r.map();
            for w in m.windows(2) {
                assert!(w[0].0 < w[0].1 && w[0].1 <= w[1].0, "{r:?}: {:x?} then {:x?}", w[0], w[1]);
            }
        }
    }

    #[test]
    fn addresses_found() {
        assert_eq!(Release::PalV1.at(0x43EA10), Some(0x43EA10));
        // `.data` lies 0x80 on in PAL 2.00, 0x400 in NTSC-U.
        assert_eq!(Release::PalV2.at(0x43EA10), Some(0x43EA90));
        assert_eq!(Release::NtscU.at(0x43EA10), Some(0x43EE10));
        // Below the first range, or in a changed function's gap.
        assert_eq!(Release::PalV2.at(0x100000), None);
        assert_eq!(Release::from_crc(0xCE94_2B2A), Some(Release::PalV1));
        assert_eq!(Release::from_id("ntsc"), Some(Release::NtscU));
    }
}
