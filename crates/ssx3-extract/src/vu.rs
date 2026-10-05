//! The executable's VU microprograms (`docs/formats/vu.md`).

use std::path::Path;

use ssx3_formats::{elf, vu};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

/// Lists every microprogram (VIF `MPG` uploads joined): where it is,
/// where it loads, how many pairs, the pairs that end it (the E bit), and
/// any branch that leaves it.
pub fn programs(exe: &Path) -> Result {
    let image = elf::Image::parse(&std::fs::read(exe)?)?;
    for p in vu::programs(&image) {
        let end = p.start + p.pairs.len() as u32;
        let ends = p.pairs.iter().enumerate().filter(|(_, (_, up))| up >> 30 & 1 != 0).count();
        let stray = p.stray_branches();
        println!("MPG at {:#08x}: pairs {}..{} ({}), {ends} ends, {} stray branches {:?}", p.at, p.start, end, p.pairs.len(), stray.len(), &stray[..stray.len().min(4)]);
    }
    Ok(())
}

/// Disassembles the program whose first `MPG` is at `at` (hex), its pairs
/// numbered by their micro-memory index.
pub fn disassemble(exe: &Path, at: &str) -> Result {
    let image = elf::Image::parse(&std::fs::read(exe)?)?;
    let at = u32::from_str_radix(at.trim_start_matches("0x"), 16)?;
    let p = vu::programs(&image).into_iter().find(|p| p.at == at).ok_or("no microprogram there")?;
    for (k, (lo, up)) in p.pairs.iter().enumerate() {
        let pc = p.start + k as u32;
        println!("{pc:4}  {}", vu::pair(*lo, *up, pc));
    }
    Ok(())
}
