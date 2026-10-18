//! The simulation's float constants (`ssx3-rider`'s and `ssx3-race`'s)
//! are the game's own: a literal the executable doesn't hold (either
//! sign), within 64 ulps of one it does, is a value copied from a
//! decompiler's shortened display (Ghidra shows six or seven digits) and
//! rounds to a different float. Runs when
//! `extracted/SLES_516.97` is there (`AGENTS.md`), else passes.
//!
//! The other releases (`docs/releases.md`): where `SSX3_ISO_PAL_V2` or
//! `SSX3_ISO_NTSC_U` names the image, each literal PAL 1.00 holds in its
//! data is looked for at the same places in that release's executable,
//! through its address map: a constant the release changed is named.

use std::collections::HashSet;
use std::path::Path;

/// Every word of the executable, and the floats `lui` loads whole.
fn game_words(exe: &[u8]) -> HashSet<u32> {
    let mut words: HashSet<u32> = exe.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let lui: Vec<u32> = words.iter().filter(|&&w| w & 0xFFFF_0000 == 0x3C01_0000).map(|&w| (w & 0xFFFF) << 16).collect();
    words.extend(lui);
    words
}

/// The float literals of a line outside its comment, as written.
fn literals(line: &str) -> Vec<&str> {
    let code = line.split("//").next().unwrap_or("");
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let starts = b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'.'));
        if !starts {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'_') {
            j += 1;
        }
        if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
            j += 1;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'_') {
                j += 1;
            }
            if j == b.len() || !(b[j].is_ascii_alphanumeric() || b[j] == b'.') {
                out.push(&code[i..j]);
            }
        }
        i = j.max(i + 1);
    }
    out
}

fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn float_constants_are_the_games() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    // The checkout `SSX3_ROOT` names (a worktree has no `extracted/`), else
    // this one.
    let data = std::env::var_os("SSX3_ROOT").map_or_else(|| root.join("../.."), std::path::PathBuf::from);
    let Ok(exe) = std::fs::read(data.join("extracted/SLES_516.97")) else { return };
    let words = game_words(&exe);
    let mut files = Vec::new();
    // Both simulation crates: this one and `ssx3-race`, beside it.
    let crates = root.join("..");
    for krate in ["ssx3-rider", "ssx3-race"] {
        sources(&crates.join(krate).join("src"), &mut files);
    }
    let held = |bits: u32| words.contains(&bits) || words.contains(&(bits | 0x8000_0000));
    let mut off = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        for (n, line) in text.lines().enumerate() {
            for lit in literals(line) {
                let v: f32 = lit.replace('_', "").parse().unwrap();
                if v == v.trunc() {
                    continue;
                }
                let bits = v.to_bits();
                if held(bits) {
                    continue;
                }
                if let Some(k) = (1..=64).flat_map(|k| [k, -k]).find(|&k| held(bits.wrapping_add_signed(k))) {
                    let game = f32::from_bits(bits.wrapping_add_signed(k));
                    off.push(format!("{}:{}: {lit} (the game's {game:?}, {k:+} ulp)", path.strip_prefix(&crates).unwrap().display(), n + 1));
                }
            }
        }
    }
    assert!(off.is_empty(), "literals a few ulps off the game's constants:\n{}", off.join("\n"));
}

/// The literals' values the port takes from PAL 1.00's data, found in the
/// other releases' executables at the mapped places (each place PAL 1.00
/// holds the value at, in its data sections: one of them must still hold
/// it), or named.
#[test]
fn other_releases_hold_the_same_constants() {
    use ssx3_formats::release::Release;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let data = std::env::var_os("SSX3_ROOT").map_or_else(|| root.join("../.."), std::path::PathBuf::from);
    let Ok(pal) = std::fs::read(data.join("extracted/SLES_516.97")) else { return };
    let pal = ssx3_formats::elf::Image::parse(&pal).unwrap();
    // Every data word of PAL 1.00, by value.
    let mut places: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for s in pal.data_sections() {
        let Some(bytes) = pal.read(s.addr, s.size as usize) else { continue };
        for (k, c) in bytes.chunks_exact(4).enumerate() {
            places.entry(u32::from_le_bytes([c[0], c[1], c[2], c[3]])).or_default().push(s.addr + 4 * k as u32);
        }
    }
    let crates = root.join("..");
    let mut files = Vec::new();
    for krate in ["ssx3-rider", "ssx3-race"] {
        sources(&crates.join(krate).join("src"), &mut files);
    }
    let mut values = std::collections::BTreeSet::new();
    for path in &files {
        for line in std::fs::read_to_string(path).unwrap().lines() {
            for lit in literals(line) {
                let v: f32 = lit.replace('_', "").parse().unwrap();
                if v != v.trunc() {
                    values.insert(v.to_bits());
                }
            }
        }
    }
    for (var, release) in [("SSX3_ISO_PAL_V2", Release::PalV2), ("SSX3_ISO_NTSC_U", Release::NtscU)] {
        let Some(iso) = std::env::var_os(var).map(std::path::PathBuf::from).filter(|p| p.is_file()) else { continue };
        let disc = ssx3_formats::data::GameData::iso(&iso).unwrap();
        let exe = ssx3_formats::elf::Image::parse(&disc.read_rel(release.exe()).unwrap()).unwrap();
        assert_eq!(exe.release, Some(release));
        let (mut checked, mut changed) = (0, Vec::new());
        for &bits in &values {
            let Some(at) = places.get(&bits).or_else(|| places.get(&(bits | 0x8000_0000))) else { continue };
            let want = |w: u32| w == bits || w == bits | 0x8000_0000;
            let mapped: Vec<u32> = at.iter().filter_map(|&a| exe.fixed_u32(a)).collect();
            if mapped.is_empty() {
                continue;
            }
            checked += 1;
            if !mapped.into_iter().any(want) {
                changed.push(format!("{} ({:#x}…)", f32::from_bits(bits), at[0]));
            }
        }
        eprintln!("{}: {checked} of the port's constants found where PAL 1.00 keeps them", release.name());
        assert!(changed.is_empty(), "{}: constants the release holds differently:\n{}", release.name(), changed.join("\n"));
        assert!(checked > 100, "{}: only {checked} constants mapped", release.name());
    }
}
