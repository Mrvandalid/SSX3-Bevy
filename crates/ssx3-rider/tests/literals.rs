//! The simulation's float constants (`ssx3-rider`'s and `ssx3-race`'s)
//! are the game's own: a literal the executable doesn't hold (either
//! sign), within 64 ulps of one it does, is a value copied from a
//! decompiler's shortened display (Ghidra shows six or seven digits) and
//! rounds to a different float. Runs when
//! `extracted/SLES_516.97` is there (`AGENTS.md`), else passes.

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
