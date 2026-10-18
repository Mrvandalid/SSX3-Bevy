//! Releases of the game compared (`docs/releases.md`): two disc images'
//! files by hash, through the data layer, and two executables' functions
//! and data matched, which gives the address map the port reads another
//! release's executable through (`ssx3_formats::release`).
//!
//! Functions are found in each executable as the code map finds them, and
//! matched by their code with the relocated parts masked (`jal`/`j`
//! targets, the `lui` pairs that make an address in the image, gp-relative
//! offsets): first the bodies that occur once in each, then the calls from
//! matched identical bodies (the n-th `jal` of one is the n-th of the
//! other), then the functions between two matches, in order, where both
//! sides have as many. A matched pair whose masked bodies differ is a real
//! code change. Data is matched from the addresses matched identical
//! bodies make at the same instruction (a `lui` pair or a gp offset): runs
//! of those with one displacement make the data's ranges, and where two
//! runs meet the split is where the words agree best.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::hash::{Hash, Hasher as _};
use std::path::Path;

use ssx3_formats::data::GameData;
use ssx3_formats::elf;
use ssx3_formats::installer::Hasher;

use crate::code::{self, Catalogue, Code, Map};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

// ---------------------------------------------------------------------------
// The disc's files.

/// `release-files <iso a> <iso b>`: every file of the two images' data (as
/// `extract` lays them out) by size and hash: the same, different, only in
/// one; counted by folder, the different and missing ones listed (capped).
pub fn files(a: &Path, b: &Path) -> Result {
    let hashes = |p: &Path| -> Result<BTreeMap<String, (u64, u64)>> {
        let data = GameData::iso(p)?;
        let mut out = BTreeMap::new();
        for f in data.files() {
            let bytes = data.read_rel(&f.path)?;
            let mut h = Hasher::default();
            h.update(&bytes);
            out.insert(f.path.to_ascii_uppercase(), (bytes.len() as u64, h.finish()));
        }
        Ok(out)
    };
    let (ha, hb) = (hashes(a)?, hashes(b)?);
    // Folder: the first two components (`DATA/WORLDS`), or the file at the root.
    let folder = |p: &str| -> String {
        let parts: Vec<&str> = p.split('/').collect();
        if parts.len() > 2 { format!("{}/{}", parts[0], parts[1]) } else { parts[0].to_string() }
    };
    let mut by: BTreeMap<String, [u64; 5]> = BTreeMap::new();
    let mut listed: Vec<String> = Vec::new();
    for (p, (len, h)) in &ha {
        let e = by.entry(folder(p)).or_default();
        match hb.get(p) {
            Some((l2, h2)) if l2 == len && h2 == h => e[0] += 1,
            Some((l2, _)) => {
                e[1] += 1;
                listed.push(format!("differs  {p}  {len} -> {l2}"));
            }
            None => {
                e[2] += 1;
                listed.push(format!("only a   {p}  {len}"));
            }
        }
        e[4] += len;
    }
    for (p, (len, _)) in &hb {
        if !ha.contains_key(p) {
            by.entry(folder(p)).or_default()[3] += 1;
            listed.push(format!("only b   {p}  {len}"));
        }
    }
    println!("files: a {} ({} bytes), b {} ({} bytes)", ha.len(), ha.values().map(|v| v.0).sum::<u64>(), hb.len(), hb.values().map(|v| v.0).sum::<u64>());
    println!("{:<28} {:>6} {:>6} {:>6} {:>6} {:>14}", "folder", "same", "diff", "only a", "only b", "bytes in a");
    for (f, [s, d, oa, ob, bytes]) in &by {
        println!("{f:<28} {s:>6} {d:>6} {oa:>6} {ob:>6} {bytes:>14}");
    }
    let n = listed.len();
    listed.sort_by(|x, y| x[9..].cmp(&y[9..]));
    for l in listed.iter().take(400) {
        println!("{l}");
    }
    if n > 400 {
        println!("… {} more", n - 400);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The executables.

/// One executable: its code and functions, global pointer, the relocated
/// instructions (`pc` → the address they make) and each function's masked
/// body's hash.
struct Side {
    code: Code,
    map: Map,
    image: elf::Image,
    gp: u32,
    /// Instructions making an address in the image: `lui`s and the
    /// instructions completing them, with the address.
    relocs: HashMap<u32, u32>,
    sigs: Vec<u64>,
    lo: u32,
    hi: u32,
}

impl Side {
    fn load(path: &Path) -> Result<Side> {
        let bytes = std::fs::read(path)?;
        let image = elf::Image::parse(&bytes)?;
        let code = Code::load(path)?;
        let map = Map::build(&code);
        let lo = image.segments().map(|(a, _)| a).min().unwrap_or(0);
        let hi = image.sections.iter().filter(|s| s.flags & elf::Section::ALLOC != 0).map(|s| s.end()).max().unwrap_or(0);
        let gp = find_gp(&code).ok_or("no global pointer set at the entry")?;
        let relocs = relocations(&code, &map, lo, hi);
        let mut side = Side { code, map, image, gp, relocs, sigs: Vec::new(), lo, hi };
        side.sigs = (0..side.map.starts.len()).map(|k| side.signature(k)).collect();
        Ok(side)
    }

    fn words(&self, k: usize) -> impl Iterator<Item = (u32, u32)> + '_ {
        (self.map.starts[k]..self.map.ends[k]).step_by(4).map(|pc| (pc, self.code.word(pc).unwrap_or(0)))
    }

    fn masked(&self, pc: u32, w: u32) -> u32 {
        let o = code::op(w);
        if o == 2 || o == 3 {
            w & 0xFC00_0000
        } else if self.relocs.contains_key(&pc) || (code::uses_base(w) && code::rs(w) == 28) {
            w & 0xFFFF_0000
        } else {
            w
        }
    }

    fn signature(&self, k: usize) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (pc, w) in self.words(k) {
            self.masked(pc, w).hash(&mut h);
        }
        h.finish()
    }

    /// The address an instruction makes, if it's relocated: a `lui` pair's
    /// or a gp-relative one's.
    fn target(&self, pc: u32, w: u32) -> Option<u32> {
        if code::op(w) == 0x0F {
            return None;
        }
        if let Some(&v) = self.relocs.get(&pc) {
            return Some(v);
        }
        (code::uses_base(w) && code::rs(w) == 28).then(|| self.gp.wrapping_add(code::imm(w) as u32))
    }

    fn in_data(&self, a: u32) -> bool {
        self.image.data_sections().chain(self.image.sections.iter().filter(|s| s.nobits)).any(|s| a >= s.addr && a < s.end())
    }

    fn data_word(&self, a: u32) -> Option<u32> {
        self.image.u32(a)
    }
}

/// The global pointer the entry sets: registers followed through `lui`,
/// `addiu`/`ori` until one is moved to `$gp` (`daddu $gp, $a0, $zero` in
/// SSX 3) or made there.
fn find_gp(code: &Code) -> Option<u32> {
    let mut regs = [None::<u32>; 32];
    for k in 0..512 {
        let w = code.word(code.entry + 4 * k)?;
        let (o, s, t, d) = (code::op(w), code::rs(w) as usize, code::rt(w) as usize, ((w >> 11) & 31) as usize);
        match o {
            0x0F => regs[t] = Some((w & 0xFFFF) << 16),
            0x09 => regs[t] = regs[s].map(|v| v.wrapping_add(code::imm(w) as u32)),
            0x0D => regs[t] = regs[s].map(|v| v | (w & 0xFFFF)),
            // addu/daddu/or rd, rs, $zero
            0 if matches!(w & 0x3F, 0x21 | 0x2D | 0x25) && t == 0 => regs[d] = regs[s],
            _ => {}
        }
        if let Some(gp) = regs[28] {
            return Some(gp);
        }
    }
    None
}

/// The `lui` pairs making an address in `[lo, hi)`: both instructions,
/// with the address. Each function read straight through, a register
/// holding a `lui`'s value until something else is written to it (a
/// register kept across a loop, `lui $s3` then `addiu $a0, $s3, lo`
/// further on, is common).
fn relocations(code: &Code, map: &Map, lo: u32, hi: u32) -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    for (&start, &end) in map.starts.iter().zip(&map.ends) {
        let mut regs: [Option<(u32, u32)>; 32] = [None; 32];
        for pc in (start..end).step_by(4) {
            let w = code.word(pc).unwrap_or(0);
            let o = code::op(w);
            if code::uses_base(w)
                && let Some((at, high)) = regs[code::rs(w) as usize]
            {
                let value = if o == 0x0D { high | (w & 0xFFFF) } else { high.wrapping_add(code::imm(w) as u32) };
                if value >= lo && value < hi {
                    out.insert(pc, value);
                    out.insert(at, value);
                }
            }
            let written = match o {
                0x0F => {
                    regs[code::rt(w) as usize] = Some((pc, (w & 0xFFFF) << 16));
                    None
                }
                0 | 0x1C => Some((w >> 11) & 31),
                0x08..=0x0E | 0x18..=0x1B | 0x1E | 0x20..=0x27 | 0x37 => Some(code::rt(w)),
                0x10..=0x12 if code::rs(w) == 0 => Some(code::rt(w)),
                3 => Some(31),
                _ => None,
            };
            if let Some(r) = written {
                regs[r as usize] = None;
            }
        }
    }
    out
}

/// The functions matched: `a`'s index → `b`'s.
fn match_functions(a: &Side, b: &Side) -> HashMap<usize, usize> {
    let count = |sigs: &[u64]| {
        let mut m: HashMap<u64, Vec<usize>> = HashMap::new();
        for (k, &s) in sigs.iter().enumerate() {
            m.entry(s).or_default().push(k);
        }
        m
    };
    let (ca, cb) = (count(&a.sigs), count(&b.sigs));
    let mut pairs: HashMap<usize, usize> = HashMap::new();
    let mut taken: HashMap<usize, usize> = HashMap::new();
    for (s, ka) in &ca {
        if let (1, Some(kb)) = (ka.len(), cb.get(s))
            && kb.len() == 1
        {
            pairs.insert(ka[0], kb[0]);
            taken.insert(kb[0], ka[0]);
        }
    }
    loop {
        let before = pairs.len();
        // Calls from identical bodies.
        let same: Vec<(usize, usize)> = pairs.iter().filter(|(x, y)| a.sigs[**x] == b.sigs[**y]).map(|(x, y)| (*x, *y)).collect();
        for (x, y) in same {
            for ((pa, wa), (pb, wb)) in a.words(x).zip(b.words(y)) {
                if code::op(wa) != 3 || code::op(wb) != 3 {
                    continue;
                }
                let (ta, tb) = (code::jump_target(pa, wa), code::jump_target(pb, wb));
                if let (Ok(fa), Ok(fb)) = (a.map.starts.binary_search(&ta), b.map.starts.binary_search(&tb))
                    && !pairs.contains_key(&fa)
                    && !taken.contains_key(&fb)
                {
                    pairs.insert(fa, fb);
                    taken.insert(fb, fa);
                }
            }
        }
        // The functions between two matches, in order, where both sides have as many.
        let mut sorted: Vec<(usize, usize)> = pairs.iter().map(|(x, y)| (*x, *y)).collect();
        sorted.sort();
        let mut bounded = vec![(usize::MAX, usize::MAX)];
        bounded.extend(sorted);
        bounded.push((a.map.starts.len(), b.map.starts.len()));
        for w in bounded.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let (x0, y0) = (x0.wrapping_add(1), y0.wrapping_add(1));
            if x1 < x0 || y1 < y0 || x1 - x0 != y1 - y0 || x1 == x0 {
                continue;
            }
            for (x, y) in (x0..x1).zip(y0..y1) {
                if !pairs.contains_key(&x) && !taken.contains_key(&y) {
                    pairs.insert(x, y);
                    taken.insert(y, x);
                }
            }
        }
        if pairs.len() == before {
            break;
        }
    }
    pairs
}

/// A range of `a`'s addresses found at `delta` bytes further on in `b`.
#[derive(Debug, Clone, Copy)]
pub struct Range {
    pub start: u32,
    pub end: u32,
    pub delta: i32,
}

/// Consecutive matched functions with one displacement merged.
fn code_ranges(a: &Side, b: &Side, pairs: &HashMap<usize, usize>) -> Vec<Range> {
    let mut sorted: Vec<(usize, usize)> = pairs.iter().map(|(x, y)| (*x, *y)).collect();
    sorted.sort();
    let mut out: Vec<Range> = Vec::new();
    for (x, y) in sorted {
        let (sa, ea, sb) = (a.map.starts[x], a.map.ends[x], b.map.starts[y]);
        let eb = b.map.ends[y];
        let delta = sb.wrapping_sub(sa) as i32;
        // A body of another length only maps its start.
        let end = if ea - sa == eb - sb { ea } else { sa + 4 };
        match out.last_mut() {
            Some(r) if r.delta == delta && r.end == sa => r.end = end,
            _ => out.push(Range { start: sa, end, delta }),
        }
    }
    out
}

/// Whether two data words agree: equal, or both addresses in their images.
fn agree(a: &Side, b: &Side, x: Option<u32>, y: Option<u32>) -> bool {
    match (x, y) {
        (Some(x), Some(y)) => x == y || (x >= a.lo && x < a.hi && y >= b.lo && y < b.hi && x != 0),
        _ => false,
    }
}

/// The data's ranges from the anchors (an address in `a`'s data and the
/// one in `b`'s the same instruction of an identical body makes).
fn data_ranges(a: &Side, b: &Side, pairs: &HashMap<usize, usize>) -> (Vec<Range>, usize) {
    let mut votes: BTreeMap<u32, HashMap<u32, usize>> = BTreeMap::new();
    for (&x, &y) in pairs {
        if a.sigs[x] != b.sigs[y] {
            continue;
        }
        for ((pa, wa), (pb, wb)) in a.words(x).zip(b.words(y)) {
            if let (Some(ta), Some(tb)) = (a.target(pa, wa), b.target(pb, wb))
                && a.in_data(ta)
            {
                *votes.entry(ta).or_default().entry(tb).or_default() += 1;
            }
        }
    }
    // A constant that only looks like an address (`lui`/`ori` of a round
    // number) makes the same value in both: in a section that moved, a
    // displacement of 0 is one of those.
    let moved = |t: u32| {
        a.image.sections.iter().find(|s| t >= s.addr && t < s.end() && s.size > 0).and_then(|s| b.image.sections.iter().find(|o| o.name == s.name)).is_some_and(|o| o.addr != a.image.sections.iter().find(|s| t >= s.addr && t < s.end() && s.size > 0).map_or(o.addr, |s| s.addr))
    };
    votes.retain(|&ta, v| {
        if moved(ta) {
            v.remove(&ta);
        }
        !v.is_empty()
    });
    let anchors: Vec<(u32, i32)> = votes.iter().map(|(&ta, v)| (ta, v.iter().max_by_key(|(_, n)| **n).map(|(tb, _)| tb.wrapping_sub(ta) as i32).unwrap_or(0))).collect();
    let n = anchors.len();
    // Per section, runs of one delta; splits between runs where the words agree best.
    let mut out: Vec<Range> = Vec::new();
    let sections: Vec<(u32, u32)> = a.image.data_sections().chain(a.image.sections.iter().filter(|s| s.nobits)).map(|s| (s.addr, s.end())).collect();
    for (s0, s1) in sections {
        let here: Vec<(u32, i32)> = anchors.iter().copied().filter(|(t, _)| *t >= s0 && *t < s1).collect();
        if here.is_empty() {
            continue;
        }
        let mut runs: Vec<(u32, u32, i32)> = Vec::new();
        for (t, d) in here {
            match runs.last_mut() {
                Some(r) if r.2 == d => r.1 = t,
                _ => runs.push((t, t, d)),
            }
        }
        let mut start = s0 & !3;
        for k in 0..runs.len() {
            let (_, last, d) = runs[k];
            let end = if let Some(&(next, _, d2)) = runs.get(k + 1) {
                // Split in (last, next]: words before under d, after under d2.
                let lo = (last & !3) + 4;
                let hi = next & !3;
                let mut best = (i64::MIN, hi);
                if lo <= hi {
                    let words: Vec<(bool, bool)> = (lo..hi)
                        .step_by(4)
                        .map(|x| {
                            let wa = a.data_word(x);
                            (agree(a, b, wa, b.data_word(x.wrapping_add(d as u32))), agree(a, b, wa, b.data_word(x.wrapping_add(d2 as u32))))
                        })
                        .collect();
                    let total2: i64 = words.iter().filter(|w| w.1).count() as i64;
                    let (mut s1c, mut s2c) = (0i64, total2);
                    for (j, w) in words.iter().enumerate() {
                        let score = s1c + s2c;
                        if score > best.0 {
                            best = (score, lo + 4 * j as u32);
                        }
                        s1c += i64::from(w.0);
                        s2c -= i64::from(w.1);
                    }
                    if s1c > best.0 {
                        best = (s1c, hi);
                    }
                }
                best.1
            } else {
                s1
            };
            if end > start {
                out.push(Range { start, end, delta: d });
            }
            start = end;
        }
    }
    (out, n)
}

/// How many words of a matched pair differ beyond relocation: a `jal` to
/// a function matched to the other's target, a relocated instruction, an
/// offset off by one of the map's displacements (a `lui`'s register kept
/// where the reading above doesn't follow it), a `lui` making the same
/// high half once carried, all count as the same; a different length
/// counts the words over.
fn differing(a: &Side, b: &Side, x: usize, y: usize, pairs: &HashMap<usize, usize>, starts_b: &HashMap<u32, usize>, deltas: &std::collections::BTreeSet<u32>) -> usize {
    let (na, nb) = (a.words(x).count(), b.words(y).count());
    let mut n = na.abs_diff(nb);
    for ((pa, wa), (pb, wb)) in a.words(x).zip(b.words(y)) {
        if wa == wb || a.masked(pa, wa) == b.masked(pb, wb) && code::op(wa) != 3 {
            continue;
        }
        let o = code::op(wa);
        if o != code::op(wb) {
            n += 1;
            continue;
        }
        let ok = match o {
            3 => {
                let ta = code::jump_target(pa, wa);
                let tb = code::jump_target(pb, wb);
                match (a.map.starts.binary_search(&ta), starts_b.get(&tb)) {
                    (Ok(fa), Some(&fb)) => pairs.get(&fa) == Some(&fb),
                    _ => false,
                }
            }
            2 => true,
            0x0F => wa >> 16 == wb >> 16 && (wb & 0xFFFF).wrapping_sub(wa & 0xFFFF) & 0xFFFF <= 1,
            _ if code::uses_base(wa) => wa >> 16 == wb >> 16 && deltas.contains(&((wb & 0xFFFF).wrapping_sub(wa & 0xFFFF) & 0xFFFF)),
            _ => false,
        };
        if !ok {
            n += 1;
        }
    }
    n
}

/// `release-map <exe a> <exe b> [<out.rs> <name>]`: the functions matched,
/// the code changes (catalogued functions named), the data's ranges and how
/// well they agree; with `out`, the address map as a Rust table.
pub fn exes(a_path: &Path, b_path: &Path, out: Option<(&Path, &str)>) -> Result {
    let (a, b) = (Side::load(a_path)?, Side::load(b_path)?);
    let crc = |p: &Path| -> Result<u32> { Ok(ssx3_formats::installer::elf_crc(&std::fs::read(p)?)) };
    println!("a: {} bytes, CRC {:08X}, entry {:#x}, gp {:#x}", std::fs::metadata(a_path)?.len(), crc(a_path)?, a.code.entry, a.gp);
    println!("b: {} bytes, CRC {:08X}, entry {:#x}, gp {:#x}", std::fs::metadata(b_path)?.len(), crc(b_path)?, b.code.entry, b.gp);
    println!("sections (a / b):");
    let linkonce = |n: &str| n.starts_with(".gnu.linkonce");
    for s in &a.image.sections {
        if s.name.is_empty() || linkonce(&s.name) {
            continue;
        }
        let o = b.image.sections.iter().find(|t| t.name == s.name);
        println!("  {:<24} {:#09x} {:>8}  /  {}", s.name, s.addr, s.size, o.map_or("missing".into(), |t| format!("{:#09x} {:>8}", t.addr, t.size)));
    }
    let shifts: std::collections::BTreeSet<i64> = a
        .image
        .sections
        .iter()
        .filter(|s| linkonce(&s.name))
        .filter_map(|s| b.image.sections.iter().find(|t| t.name == s.name).map(|t| i64::from(t.addr) - i64::from(s.addr)))
        .collect();
    println!("  .gnu.linkonce.* ({} in a, {} in b), moved by {:?}", a.image.sections.iter().filter(|s| linkonce(&s.name)).count(), b.image.sections.iter().filter(|s| linkonce(&s.name)).count(), shifts);
    for t in &b.image.sections {
        if !t.name.is_empty() && !linkonce(&t.name) && !a.image.sections.iter().any(|s| s.name == t.name) {
            println!("  {:<24} only in b: {:#09x} {:>8}", t.name, t.addr, t.size);
        }
    }
    let mut pairs = match_functions(&a, &b);
    let (data, anchors) = data_ranges(&a, &b, &pairs);
    let starts_b: HashMap<u32, usize> = b.map.starts.iter().enumerate().map(|(k, &s)| (s, k)).collect();
    let mut deltas: std::collections::BTreeSet<u32> = code_ranges(&a, &b, &pairs).iter().chain(&data).map(|r| r.delta as u32 & 0xFFFF).collect();
    // Last, the functions left whose body is one of the other side's left
    // (the same length, no word differing): moved past the gaps' counts.
    let left_b: Vec<usize> = {
        let taken: std::collections::HashSet<usize> = pairs.values().copied().collect();
        (0..b.map.starts.len()).filter(|y| !taken.contains(y)).collect()
    };
    let left_a: Vec<usize> = (0..a.map.starts.len()).filter(|x| !pairs.contains_key(x)).collect();
    let mut used = std::collections::HashSet::new();
    for x in left_a {
        let len = a.map.ends[x] - a.map.starts[x];
        let found = left_b.iter().copied().find(|y| !used.contains(y) && b.map.ends[*y] - b.map.starts[*y] == len && differing(&a, &b, x, *y, &pairs, &starts_b, &deltas) == 0);
        if let Some(y) = found {
            used.insert(y);
            pairs.insert(x, y);
        }
    }
    let code = code_ranges(&a, &b, &pairs);
    deltas.extend(code.iter().map(|r| r.delta as u32 & 0xFFFF));
    if let Some(file) = std::env::var_os("SSX3_RELEASE_PAIRS") {
        let mut text = String::new();
        let mut sorted: Vec<(usize, usize)> = pairs.iter().map(|(x, y)| (*x, *y)).collect();
        sorted.sort();
        for (x, y) in sorted {
            writeln!(text, "{:#x},{:#x},{},{}", a.map.starts[x], b.map.starts[y], (a.map.ends[x] - a.map.starts[x]) / 4, (b.map.ends[y] - b.map.starts[y]) / 4)?;
        }
        std::fs::write(file, text)?;
    }
    let diffs: HashMap<usize, usize> = pairs.iter().map(|(&x, &y)| (x, differing(&a, &b, x, y, &pairs, &starts_b, &deltas))).collect();
    let same = diffs.values().filter(|d| **d == 0).count();
    let moved = pairs.iter().filter(|(x, y)| a.map.starts[**x] != b.map.starts[**y]).count();
    println!(
        "functions: a {}, b {}; matched {} ({} identical once relocated, {} changed), {} at another address; unmatched a {}, b {}",
        a.map.starts.len(),
        b.map.starts.len(),
        pairs.len(),
        same,
        pairs.len() - same,
        moved,
        a.map.starts.len() - pairs.len(),
        b.map.starts.len() - pairs.len()
    );
    let cat = Catalogue::load(Path::new("docs/code")).unwrap_or_default();
    let mut changed: Vec<usize> = diffs.iter().filter(|(_, d)| **d > 0).map(|(x, _)| *x).collect();
    changed.sort();
    let mut unmatched: Vec<usize> = (0..a.map.starts.len()).filter(|x| !pairs.contains_key(x)).collect();
    unmatched.sort();
    let describe = |x: usize| -> String {
        let (status, sub, name) = code::status(&cat, a.map.starts[x]);
        format!("{status} {sub} {}", name.unwrap_or(""))
    };
    println!("changed bodies (a's address, b's, sizes a/b in words, words differing, the catalogue):");
    for &x in &changed {
        let y = pairs[&x];
        let (na, nb) = ((a.map.ends[x] - a.map.starts[x]) / 4, (b.map.ends[y] - b.map.starts[y]) / 4);
        println!("  {:#08x} -> {:#08x}  {na}/{nb}  {}  {}", a.map.starts[x], b.map.starts[y], diffs[&x], describe(x));
    }
    println!("unmatched in a ({}):", unmatched.len());
    for &x in unmatched.iter().take(60) {
        println!("  {:#08x} {} words  {}", a.map.starts[x], (a.map.ends[x] - a.map.starts[x]) / 4, describe(x));
    }
    let matched_b: std::collections::HashSet<usize> = pairs.values().copied().collect();
    let unmatched_b: Vec<usize> = (0..b.map.starts.len()).filter(|y| !matched_b.contains(y)).collect();
    println!("unmatched in b ({}):", unmatched_b.len());
    for &y in unmatched_b.iter().take(60) {
        println!("  {:#08x} {} words", b.map.starts[y], (b.map.ends[y] - b.map.starts[y]) / 4);
    }
    // How well the data agrees under the map.
    let (mut agreeing, mut equal, mut total) = (0usize, 0usize, 0usize);
    let mut constant_changes = Vec::new();
    for r in &data {
        for x in (r.start..r.end).step_by(4) {
            let wa = a.data_word(x);
            if wa.is_none() {
                continue;
            }
            total += 1;
            let wb = b.data_word(x.wrapping_add(r.delta as u32));
            if wa == wb {
                equal += 1;
            }
            if agree(&a, &b, wa, wb) {
                agreeing += 1;
            } else if constant_changes.len() < 2000 {
                constant_changes.push((x, wa.unwrap_or(0), wb.unwrap_or(0)));
            }
        }
    }
    let data_words: usize = a.image.data_sections().map(|s| s.size as usize / 4).sum();
    println!(
        "code ranges {}, data ranges {} from {anchors} anchors; data words covered {total} of {data_words}: {equal} equal, {agreeing} agreeing (pointers), {} differ",
        code.len(),
        data.len(),
        total - agreeing
    );
    let mut runs: Vec<(u32, u32, usize)> = Vec::new();
    for &(x, _, _) in &constant_changes {
        match runs.last_mut() {
            Some(r) if x <= r.1 + 16 => {
                r.1 = x;
                r.2 += 1;
            }
            _ => runs.push((x, x, 1)),
        }
    }
    println!("differing data (runs: a's first and last address, words):");
    for r in runs.iter().take(80) {
        println!("  {:#08x}..{:#08x} {}", r.0, r.1, r.2);
    }
    if runs.len() > 80 {
        println!("  … {} more runs", runs.len() - 80);
    }
    if let Some((path, name)) = out {
        let mut all: Vec<Range> = code.iter().chain(data.iter()).copied().collect();
        all.sort_by_key(|r| r.start);
        // Merge neighbours with one delta.
        let mut merged: Vec<Range> = Vec::new();
        for r in all {
            match merged.last_mut() {
                Some(m) if m.delta == r.delta && m.end >= r.start => m.end = m.end.max(r.end),
                _ => merged.push(r),
            }
        }
        let mut text = String::new();
        writeln!(text, "/// `{name}`: PAL 1.00 addresses `[start, end)` found `delta` bytes on in this release's executable ({} ranges;", merged.len())?;
        writeln!(text, "/// `ssx3-extract release-map`, `docs/releases.md`). Addresses only, no bytes of the game.")?;
        writeln!(text, "pub const {name}: &[(u32, u32, i32)] = &[")?;
        for r in &merged {
            writeln!(text, "    ({:#08x}, {:#08x}, {}),", r.start, r.end, r.delta)?;
        }
        writeln!(text, "];")?;
        std::fs::write(path, text)?;
        println!("wrote {} ranges to {}", merged.len(), path.display());
    }
    Ok(())
}
