//! The executable's code (PLAN.md §4): every function found in the EE's
//! code, what calls what, references to an address, and the coverage map
//! that joins them to the catalogue in `docs/code/`.
//!
//! Functions are found without symbols (the ELF has none): the entry, every
//! `jal` target, the named C++ sections, and, where they look like the start
//! of a function (a stack frame opened, or just after another function's
//! return), the addresses that data words, `lui` pairs and `j` instructions
//! point at. Jump tables (runs of pointers close together) are left out.
//! A function runs to the next one found.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use ssx3_formats::elf;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// `jr $ra`.
const JR_RA: u32 = 0x03E0_0008;
/// The global pointer (`entry` at `0x100008`).
pub const GP: u32 = 0x004A_2A70;

pub(crate) fn op(w: u32) -> u32 {
    w >> 26
}

pub(crate) fn rs(w: u32) -> u32 {
    (w >> 21) & 31
}

pub(crate) fn rt(w: u32) -> u32 {
    (w >> 16) & 31
}

pub(crate) fn imm(w: u32) -> i32 {
    i32::from((w & 0xFFFF) as u16 as i16)
}

/// A `jal` or `j` target from the instruction at `pc`.
pub(crate) fn jump_target(pc: u32, w: u32) -> u32 {
    ((pc + 4) & 0xF000_0000) | ((w & 0x03FF_FFFF) << 2)
}

/// `addiu $sp, $sp, -n`: a stack frame opened.
fn is_prologue(w: u32) -> bool {
    w >> 16 == 0x27BD && w & 0x8000 != 0
}

/// Whether instruction `w` (an I-type load, store or ALU op) reads its base
/// or source register `rs` as an address or value to add to.
pub(crate) fn uses_base(w: u32) -> bool {
    matches!(op(w), 0x08 | 0x09 | 0x0D | 0x18 | 0x19 | 0x1A..=0x1F | 0x20..=0x2F | 0x31 | 0x36 | 0x37 | 0x39 | 0x3E | 0x3F)
}

/// The register an instruction writes, as far as the `lui` pair scan needs.
fn writes(w: u32) -> Option<u32> {
    match op(w) {
        0 => Some((w >> 11) & 31),
        0x08..=0x0F | 0x18 | 0x19 | 0x1A | 0x1B | 0x1E | 0x20..=0x27 | 0x37 => Some(rt(w)),
        _ => None,
    }
}

/// The EE's code as words, and the data sections, for pointers into it.
pub struct Code {
    pub base: u32,
    pub words: Vec<u32>,
    pub entry: u32,
    /// The named C++ sections (`.gnu.linkonce.t.*`): one function each.
    pub named: Vec<(u32, String)>,
    pub(crate) data: Vec<(u32, Vec<u32>)>,
}

impl Code {
    pub fn load(path: &Path) -> Result<Code> {
        let image = elf::Image::parse(&std::fs::read(path)?)?;
        let code: Vec<&elf::Section> = image.code_sections().collect();
        let base = code.iter().map(|s| s.addr).min().ok_or("no code sections")?;
        let end = code.iter().map(|s| s.end()).max().unwrap_or(base);
        let mut words = vec![0u32; ((end - base) / 4) as usize];
        for s in &code {
            let bytes = image.read(s.addr, s.size as usize).ok_or("a code section past the file")?;
            for (k, c) in bytes.chunks_exact(4).enumerate() {
                words[((s.addr - base) / 4) as usize + k] = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
            }
        }
        let named = code.iter().filter_map(|s| s.name.strip_prefix(".gnu.linkonce.t.").map(|n| (s.addr, n.to_string()))).collect();
        let data = image
            .data_sections()
            .filter_map(|s| {
                let bytes = image.read(s.addr, s.size as usize)?;
                Some((s.addr, bytes.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()))
            })
            .collect();
        Ok(Code { base, words, entry: image.entry, named, data })
    }

    pub fn end(&self) -> u32 {
        self.base + 4 * self.words.len() as u32
    }

    pub fn contains(&self, a: u32) -> bool {
        a.is_multiple_of(4) && a >= self.base && a < self.end()
    }

    pub fn word(&self, a: u32) -> Option<u32> {
        self.contains(a).then(|| self.words[((a - self.base) / 4) as usize])
    }

    fn pcs(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.words.iter().enumerate().map(|(k, &w)| (self.base + 4 * k as u32, w))
    }

    /// Whether `a` follows the end of a function: over a few nops back, a
    /// `jr $ra` or a tail-call `j`, or the delay slot after one.
    fn after_end(&self, a: u32) -> bool {
        let (mut p, mut zeros) = (a, 0);
        loop {
            p = p.wrapping_sub(4);
            match self.word(p) {
                Some(0) if zeros < 8 => zeros += 1,
                Some(0) | None => return false,
                Some(_) => break,
            }
        }
        let (w, prev) = (self.word(p).unwrap_or(0), self.word(p.wrapping_sub(4)).unwrap_or(0));
        (zeros >= 1 && (w == JR_RA || op(w) == 2)) || prev == JR_RA || op(prev) == 2
    }

    fn looks_like_start(&self, a: u32) -> bool {
        self.contains(a) && (self.word(a).is_some_and(is_prologue) || self.after_end(a))
    }

    /// Every `lui` pair: the instruction completing it and the address or
    /// value it makes (`lui` then `addiu`/`ori` or a load or store on the
    /// same register within ten instructions).
    pub fn lui_pairs(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for (k, &w) in self.words.iter().enumerate() {
            if op(w) != 0x0F {
                continue;
            }
            let (reg, hi) = (rt(w), (w & 0xFFFF) << 16);
            for (j, &x) in self.words.iter().enumerate().skip(k + 1).take(10) {
                if uses_base(x) && rs(x) == reg {
                    let value = if op(x) == 0x0D { hi | (x & 0xFFFF) } else { hi.wrapping_add(imm(x) as u32) };
                    out.push((self.base + 4 * j as u32, value));
                }
                if writes(x) == Some(reg) && !(uses_base(x) && rs(x) == reg && op(x) == 0x09) {
                    break;
                }
            }
        }
        out
    }

    /// Data words pointing into the code, with where they are, leaving out
    /// jump tables: runs of three or more consecutive pointers within 16 KB
    /// of each other.
    pub fn data_pointers(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for (at, words) in &self.data {
            let mut k = 0;
            while k < words.len() {
                if !self.contains(words[k]) {
                    k += 1;
                    continue;
                }
                let mut end = k + 1;
                while end < words.len() && self.contains(words[end]) {
                    end += 1;
                }
                let run = &words[k..end];
                let (lo, hi) = (run.iter().min().copied().unwrap_or(0), run.iter().max().copied().unwrap_or(0));
                if run.len() < 3 || hi - lo > 0x4000 {
                    out.extend(run.iter().enumerate().map(|(j, &v)| (at + 4 * (k + j) as u32, v)));
                }
                k = end;
            }
        }
        out
    }

    /// Data words equal to `value`, jump tables included.
    pub fn data_words(&self, value: u32) -> Vec<u32> {
        self.data.iter().flat_map(|(at, words)| words.iter().enumerate().filter(move |(_, w)| **w == value).map(move |(k, _)| at + 4 * k as u32)).collect()
    }
}

/// Where each function was found from.
#[derive(Debug, Default, Clone, Copy)]
pub struct Found {
    pub called: usize,
    pub pointed: usize,
    pub framed: usize,
}

/// The functions found and the calls between them.
pub struct Map {
    pub starts: Vec<u32>,
    pub ends: Vec<u32>,
    /// Per function, the `jal` sites calling it.
    pub callers: Vec<Vec<u32>>,
    /// Per function, the functions it calls (by index).
    pub callees: Vec<BTreeSet<usize>>,
    /// Per function, how many data words and `lui` pairs point at it.
    pub taken: Vec<usize>,
    /// Per function, how it was found: `c` called (or the entry, or a
    /// named section), `p` pointed at, `j` a jump to a frame, `f` a frame
    /// after a return.
    pub source: Vec<char>,
    pub found: Found,
}

impl Map {
    pub fn build(code: &Code) -> Map {
        let mut called = BTreeSet::new();
        let mut sites = Vec::new();
        let mut jumps = Vec::new();
        for (pc, w) in code.pcs() {
            match op(w) {
                3 => {
                    let t = jump_target(pc, w);
                    if code.contains(t) {
                        called.insert(t);
                        sites.push((pc, t));
                    }
                }
                2 => jumps.push(jump_target(pc, w)),
                _ => {}
            }
        }
        called.insert(code.entry);
        called.extend(code.named.iter().map(|(a, _)| *a));
        let mut pointers: HashMap<u32, usize> = HashMap::new();
        for (_, v) in code.data_pointers().into_iter().chain(code.lui_pairs()) {
            if code.contains(v) {
                *pointers.entry(v).or_default() += 1;
            }
        }
        let mut starts = called.clone();
        let mut pointed = BTreeSet::new();
        for &a in pointers.keys() {
            if !starts.contains(&a) && code.looks_like_start(a) {
                pointed.insert(a);
            }
        }
        starts.extend(&pointed);
        let mut jumped = BTreeSet::new();
        for t in jumps {
            if code.word(t).is_some_and(is_prologue) && starts.insert(t) {
                jumped.insert(t);
            }
        }
        // Functions nothing points at: a stack frame opened just after a
        // return.
        let mut framed = 0;
        for (pc, w) in code.pcs() {
            if w == JR_RA {
                let mut a = pc + 8;
                while code.word(a) == Some(0) {
                    a += 4;
                }
                if code.word(a).is_some_and(is_prologue) && starts.insert(a) {
                    framed += 1;
                }
            }
        }
        let starts: Vec<u32> = starts.into_iter().collect();
        let ends: Vec<u32> = starts.iter().skip(1).copied().chain(std::iter::once(code.end())).collect();
        let n = starts.len();
        let index = |a: u32| starts.partition_point(|&s| s <= a).checked_sub(1);
        let mut callers = vec![Vec::new(); n];
        let mut callees = vec![BTreeSet::new(); n];
        for (pc, t) in sites {
            if let (Some(f), Ok(g)) = (index(pc), starts.binary_search(&t)) {
                callers[g].push(pc);
                callees[f].insert(g);
            }
        }
        let taken = starts.iter().map(|a| pointers.get(a).copied().unwrap_or(0)).collect();
        let source = starts
            .iter()
            .map(|a| if called.contains(a) { 'c' } else if pointed.contains(a) { 'p' } else if jumped.contains(a) { 'j' } else { 'f' })
            .collect();
        let found = Found { called: called.len(), pointed: pointed.len(), framed };
        Map { starts, ends, callers, callees, taken, source, found }
    }

    /// The function holding `a`.
    pub fn containing(&self, a: u32) -> Option<usize> {
        let k = self.starts.partition_point(|&s| s <= a).checked_sub(1)?;
        (a < self.ends[k]).then_some(k)
    }
}

/// A catalogued function (`docs/code/<subsystem>.md`, a table row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: Option<String>,
    pub status: String,
    pub subsystem: String,
}

/// The catalogue: table rows by address, addresses only mentioned in the
/// prose (with the file), and labelled ranges (`README.md`, rows whose
/// first cell is `` `0xA`–`0xB` ``).
#[derive(Debug, Default)]
pub struct Catalogue {
    pub rows: HashMap<u32, Entry>,
    /// Families catalogued as a run of addresses (`` `0xA`–`0xB` (n) `` in
    /// a row's first cell): every function from A to B, both included.
    pub row_ranges: Vec<(u32, u32, Entry)>,
    pub mentioned: HashMap<u32, String>,
    pub ranges: Vec<(u32, u32, String)>,
}

/// How far a status has come: ported, read, partly read, skimmed, else.
fn status_rank(status: &str) -> u8 {
    let s = status.to_ascii_lowercase();
    if s.contains("ported") {
        4
    } else if s.starts_with("read") || s.contains(", read") {
        3
    } else if s.contains("partly") {
        2
    } else if s.contains("skim") {
        1
    } else {
        0
    }
}

/// The `0x…` hex numbers in `text`.
fn hex_numbers(text: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(k) = rest.find("0x") {
        let digits: String = rest[k + 2..].chars().take_while(char::is_ascii_hexdigit).collect();
        if let Ok(v) = u32::from_str_radix(&digits, 16)
            && !digits.is_empty()
        {
            out.push(v);
        }
        rest = &rest[k + 2 + digits.len()..];
    }
    out
}

impl Catalogue {
    pub fn parse(file_stem: &str, text: &str, cat: &mut Catalogue) {
        for line in text.lines() {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let first = cells.get(1).copied().unwrap_or("");
            if line.starts_with("| `0x") && cells.len() >= 5 {
                let addrs = hex_numbers(first);
                if file_stem == "README" && addrs.len() == 2 && first.contains('–') {
                    cat.ranges.push((addrs[0], addrs[1], cells[2].to_string()));
                    continue;
                }
                let names: Vec<Option<String>> = cells[2]
                    .split(',')
                    .map(|n| n.trim().trim_matches('`').to_string())
                    .map(|n| (!n.is_empty() && n != "—" && n != "-").then_some(n))
                    .collect();
                let entry = |name| Entry { name, status: cells[3].to_string(), subsystem: file_stem.to_string() };
                for piece in first.split(',') {
                    let ends = hex_numbers(piece);
                    if ends.len() == 2 && piece.contains('–') {
                        cat.row_ranges.push((ends[0], ends[1], entry(None)));
                    }
                }
                for (k, a) in addrs.iter().enumerate() {
                    let name = if names.len() == addrs.len() { names[k].clone() } else { names.first().cloned().flatten() };
                    // Where several docs list a function, the most advanced
                    // status stands (a later doc's read over an earlier skim).
                    let new = entry(name);
                    match cat.rows.get(a) {
                        Some(old) if status_rank(&old.status) >= status_rank(&new.status) => {}
                        _ => {
                            cat.rows.insert(*a, new);
                        }
                    }
                }
            } else {
                for a in hex_numbers(line) {
                    cat.mentioned.entry(a).or_insert_with(|| file_stem.to_string());
                }
            }
        }
    }

    pub fn load(dir: &Path) -> Result<Catalogue> {
        let mut cat = Catalogue::default();
        let mut files: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "md")).collect();
        files.sort();
        for path in files {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_string();
            Catalogue::parse(&stem, &std::fs::read_to_string(&path)?, &mut cat);
        }
        Ok(cat)
    }

    fn range_label(&self, a: u32) -> Option<&str> {
        self.ranges.iter().find(|(lo, hi, _)| a >= *lo && a < *hi).map(|(_, _, l)| l.as_str())
    }
}

/// Addresses written in the port's sources (`crates/**/*.rs`): what is
/// cited as transcribed.
fn cited(dir: &Path, out: &mut BTreeSet<u32>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n != "target") {
                cited(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs")
            && let Ok(text) = std::fs::read_to_string(&p)
        {
            out.extend(hex_numbers(&text));
        }
    }
}

/// The status a function has in the map, its subsystem in `docs/code/`
/// and its name there. A function nothing catalogues is a library's when
/// its area is (`library…`).
pub(crate) fn status(cat: &Catalogue, a: u32) -> (&str, &str, Option<&str>) {
    if let Some(e) = cat.rows.get(&a) {
        let s = if e.status.starts_with("read") { "read" } else { e.status.as_str() };
        (s, e.subsystem.as_str(), e.name.as_deref())
    } else if let Some((_, _, e)) = cat.row_ranges.iter().find(|(lo, hi, _)| a >= *lo && a <= *hi) {
        (if e.status.starts_with("read") { "read" } else { e.status.as_str() }, e.subsystem.as_str(), None)
    } else if let Some(sub) = cat.mentioned.get(&a) {
        ("mentioned", sub.as_str(), None)
    } else if cat.range_label(a).is_some_and(|l| l.starts_with("library")) {
        ("library", "", None)
    } else {
        ("unread", "", None)
    }
}

fn csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// `code-map <SLES_516.97> <out.csv>`: every function found, with its
/// area (`docs/code/README.md`, *Areas*), callers, callees and status from
/// `docs/code/` (run from the repository's root); a summary to stdout and
/// next to the CSV (`.md`).
pub fn map(exe: &Path, out: &Path) -> Result {
    let code = Code::load(exe)?;
    let map = Map::build(&code);
    let cat = Catalogue::load(Path::new("docs/code"))?;
    let mut cites = BTreeSet::new();
    cited(Path::new("crates"), &mut cites);

    let mut csv = String::from("address,end,size,area,status,subsystem,name,callers,callees,taken,cited,source\n");
    let mut by_status: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_sub: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    // Per area, in address order: its first address, functions, read or
    // skimmed, mentioned.
    let mut by_area: Vec<(&str, u32, usize, usize, usize)> = Vec::new();
    let mut unread = Vec::new();
    for (k, &a) in map.starts.iter().enumerate() {
        let (st, sub, name) = status(&cat, a);
        let area = cat.range_label(a).unwrap_or("unknown");
        let size = map.ends[k] - a;
        let c = cites.contains(&a);
        let _ = writeln!(csv, "{a:#08x},{:#08x},{size},{},{},{},{},{},{},{},{},{}", map.ends[k], csv_field(area), csv_field(st), csv_field(sub), csv_field(name.unwrap_or("")), map.callers[k].len(), map.callees[k].len(), map.taken[k], u8::from(c), map.source[k]);
        *by_status.entry(st).or_default() += 1;
        if !sub.is_empty() {
            let e = by_sub.entry(sub).or_default();
            e.0 += 1;
            e.1 += usize::from(st == "read");
        }
        if by_area.last().is_none_or(|l| l.0 != area) {
            by_area.push((area, a, 0, 0, 0));
        }
        if let Some(l) = by_area.last_mut() {
            l.2 += 1;
            l.3 += usize::from(st == "read" || st == "skim");
            l.4 += usize::from(st == "mentioned");
        }
        if st == "unread" {
            unread.push((map.callers[k].len(), a, size, area));
        }
    }
    std::fs::write(out, csv)?;

    let mut md = String::new();
    let f = map.found;
    let _ = writeln!(md, "{} functions in {:#x}–{:#x}: {} called or named, {} more pointed at, {} more opening a frame after a return.\n", map.starts.len(), code.base, code.end(), f.called, f.pointed, f.framed);
    let _ = writeln!(md, "| Status | Functions |\n|---|---|");
    for (s, n) in &by_status {
        let _ = writeln!(md, "| {s} | {n} |");
    }
    let _ = writeln!(md, "\n{} cited in the port's sources.\n", map.starts.iter().filter(|a| cites.contains(a)).count());
    let _ = writeln!(md, "| Area | From | Functions | Read or skimmed | Mentioned |\n|---|---|---|---|---|");
    for (area, a, n, r, m) in &by_area {
        let _ = writeln!(md, "| {area} | `{a:#08x}` | {n} | {r} | {m} |");
    }
    let _ = writeln!(md, "\n| Subsystem (`docs/code/`) | Functions | Read |\n|---|---|---|");
    for (s, (n, r)) in &by_sub {
        let _ = writeln!(md, "| {s} | {n} | {r} |");
    }
    let stray: Vec<u32> = cat.rows.keys().copied().filter(|a| code.contains(*a) && map.starts.binary_search(a).is_err()).collect();
    let _ = writeln!(md, "\n{} catalogued addresses aren't at a function found (inside one, or a start missed).", stray.len());
    unread.sort_by(|a, b| b.cmp(a));
    let _ = writeln!(md, "\nMost-called unread functions:\n\n| Function | Area | Size | Callers |\n|---|---|---|---|");
    for (n, a, size, area) in unread.iter().take(25) {
        let _ = writeln!(md, "| `{a:#08x}` | {area} | {size} | {n} |");
    }
    print!("{md}");
    std::fs::write(out.with_extension("md"), md)?;
    Ok(())
}

fn parse_addr(s: &str) -> Result<u32> {
    Ok(u32::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16)?)
}

fn describe(map: &Map, cat: &Catalogue, k: usize) -> String {
    let a = map.starts[k];
    let (st, sub, name) = status(cat, a);
    let label = match (name, sub) {
        (Some(n), s) => format!("{n} ({s}, {st})"),
        (None, "") => st.to_string(),
        (None, s) => format!("{s}, {st}"),
    };
    format!("{a:#08x} [{}] {label}", map.ends[k] - a)
}

/// `code-calls <SLES_516.97> <address>`: the function holding the address,
/// its callers and what it calls.
pub fn calls(exe: &Path, at: &str) -> Result {
    let code = Code::load(exe)?;
    let map = Map::build(&code);
    let cat = Catalogue::load(Path::new("docs/code")).unwrap_or_default();
    let a = parse_addr(at)?;
    let k = map.containing(a).ok_or("not in a function found")?;
    println!("{}", describe(&map, &cat, k));
    println!("taken by {} pointers; {} callers:", map.taken[k], map.callers[k].len());
    for &site in map.callers[k].iter().take(40) {
        if let Some(f) = map.containing(site) {
            println!("  {site:#08x} in {}", describe(&map, &cat, f));
        }
    }
    println!("calls {}:", map.callees[k].len());
    for &g in map.callees[k].iter().take(60) {
        println!("  {}", describe(&map, &cat, g));
    }
    Ok(())
}

/// `code-refs <SLES_516.97> <address>`: everything that refers to an
/// address: calls and jumps, data words, `lui` pairs, gp-relative accesses.
pub fn refs(exe: &Path, at: &str) -> Result {
    let code = Code::load(exe)?;
    let map = Map::build(&code);
    let cat = Catalogue::load(Path::new("docs/code")).unwrap_or_default();
    let a = parse_addr(at)?;
    let in_fn = |pc: u32| map.containing(pc).map_or_else(|| "?".to_string(), |f| describe(&map, &cat, f));
    let mut lines = Vec::new();
    for (pc, w) in code.pcs() {
        if matches!(op(w), 2 | 3) && jump_target(pc, w) == a {
            lines.push(format!("{} {pc:#08x} in {}", if op(w) == 3 { "jal" } else { "j  " }, in_fn(pc)));
        }
        let gp_offset = i64::from(a) - i64::from(GP);
        if op(w) >= 0x08 && rs(w) == 28 && i64::from(imm(w)) == gp_offset && uses_base(w) {
            lines.push(format!("gp  {pc:#08x} (op {:#04x}) in {}", op(w), in_fn(pc)));
        }
    }
    for (pc, v) in code.lui_pairs() {
        if v == a {
            lines.push(format!("lui {pc:#08x} in {}", in_fn(pc)));
        }
    }
    for at in code.data_words(a) {
        lines.push(format!("word at {at:#08x}"));
    }
    println!("{} references to {a:#08x}", lines.len());
    for l in lines.iter().take(60) {
        println!("  {l}");
    }
    Ok(())
}

/// `code-field <SLES_516.97> <offset> [loads|stores]`: the loads and stores
/// with that offset from any base register (a struct field: who writes
/// `Rider+0x2C8`), by function; both kinds by default.
pub fn field(exe: &Path, offset: &str, kind: Option<&str>) -> Result {
    let code = Code::load(exe)?;
    let map = Map::build(&code);
    let cat = Catalogue::load(Path::new("docs/code")).unwrap_or_default();
    let off = i32::try_from(parse_addr(offset)?)?;
    let (loads, stores) = match kind {
        Some("loads") => (true, false),
        Some("stores") => (false, true),
        _ => (true, true),
    };
    let mut by_fn: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (pc, w) in code.pcs() {
        let o = op(w);
        let is_load = matches!(o, 0x1A | 0x1B | 0x1E | 0x20..=0x27 | 0x31 | 0x36 | 0x37);
        let is_store = matches!(o, 0x1F | 0x28..=0x2F | 0x39 | 0x3E | 0x3F);
        if imm(w) == off && ((loads && is_load) || (stores && is_store))
            && let Some(f) = map.containing(pc)
        {
            by_fn.entry(f).or_default().push(format!("{pc:#08x} {}", if is_store { "store" } else { "load" }));
        }
    }
    println!("{} functions use offset {off:#x}", by_fn.len());
    for (f, sites) in by_fn.iter().take(60) {
        println!("{}: {}", describe(&map, &cat, *f), sites.join(", "));
    }
    Ok(())
}

/// The C string at `a` in the data sections, if it looks like text (four or
/// more printable characters, then a NUL).
fn string_at(code: &Code, a: u32) -> Option<String> {
    let (at, words) = code.data.iter().find(|(at, w)| a >= *at && a < at + 4 * w.len() as u32)?;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).skip((a - at) as usize).take(120).collect();
    let end = bytes.iter().position(|&b| b == 0)?;
    let s = &bytes[..end];
    (s.len() >= 4 && s.iter().all(|&b| (0x20..0x7F).contains(&b) || b == b'\n' || b == b'\t')).then(|| String::from_utf8_lossy(s).replace('\n', "\\n"))
}

/// `code-strings <SLES_516.97> <from> <to> [per-function]`: for each
/// function in the range, the strings it refers to (through `lui` pairs),
/// to tell what the code is; at most `per-function` strings each (3).
pub fn strings(exe: &Path, from: &str, to: &str, per: Option<&str>) -> Result {
    let code = Code::load(exe)?;
    let map = Map::build(&code);
    let cat = Catalogue::load(Path::new("docs/code")).unwrap_or_default();
    let (lo, hi) = (parse_addr(from)?, parse_addr(to)?);
    let per: usize = per.map_or(Ok(3), str::parse)?;
    let mut by_fn: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (pc, v) in code.lui_pairs() {
        if pc < lo || pc >= hi {
            continue;
        }
        if let (Some(f), Some(s)) = (map.containing(pc), string_at(&code, v)) {
            let list = by_fn.entry(f).or_default();
            if !list.contains(&s) {
                list.push(s);
            }
        }
    }
    let total = map.starts.iter().filter(|&&a| a >= lo && a < hi).count();
    println!("{} of {total} functions in {lo:#08x}–{hi:#08x} refer to strings", by_fn.len());
    for (f, list) in &by_fn {
        let shown: Vec<String> = list.iter().take(per).map(|s| format!("{s:?}")).collect();
        println!("{} {}", describe(&map, &cat, *f), shown.join(" "));
    }
    Ok(())
}

/// `elf-words <SLES_516.97> <address> [count]`: words in the executable's
/// image, as hex, signed and float.
pub fn words(exe: &Path, at: &str, count: Option<&str>) -> Result {
    let image = elf::Image::parse(&std::fs::read(exe)?)?;
    let a = parse_addr(at)?;
    let n: u32 = count.map_or(Ok(1), str::parse)?;
    for k in 0..n.min(256) {
        let p = a + 4 * k;
        match image.u32(p) {
            Some(w) => println!("{p:#08x}  {w:#010x}  {:>11}  {}", w as i32, f32::from_bits(w)),
            None => println!("{p:#08x}  (not in the file: bss or outside)"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(words: Vec<u32>) -> Code {
        Code { base: 0x100000, words, entry: 0x100000, named: Vec::new(), data: Vec::new() }
    }

    #[test]
    fn jumps_and_frames() {
        // jal 0x100010
        let jal = (3 << 26) | (0x100010 >> 2);
        assert_eq!(jump_target(0x100000, jal), 0x100010);
        assert!(is_prologue(0x27BD_FFE0));
        assert!(!is_prologue(0x27BD_0020));
    }

    #[test]
    fn starts_after_returns_and_calls() {
        // 0x100000: jal 0x100010; nop; jr ra; nop
        // 0x100010: (a leaf) addiu v0, zero, 1; jr ra; nop; nop (padding)
        // 0x100020: addiu sp, sp, -32 (nothing calls it)
        let jal = (3 << 26) | (0x100010 >> 2);
        let c = code(vec![jal, 0, JR_RA, 0, 0x2402_0001, JR_RA, 0, 0, 0x27BD_FFE0, JR_RA, 0x27BD_0020]);
        let m = Map::build(&c);
        assert_eq!(m.starts, vec![0x100000, 0x100010, 0x100020]);
        assert_eq!(m.callers[1], vec![0x100000]);
        assert!(m.callees[0].contains(&1));
        assert!(c.after_end(0x100010) && !c.after_end(0x100014));
        assert_eq!(m.containing(0x100024), Some(2));
    }

    #[test]
    fn lui_pairs_make_addresses() {
        // lui a0, 0x0030; addiu a0, a0, -0x10 → 0x2FFFF0; lui v0, 0x004A; lw v1, 0x10(v0)
        let c = code(vec![0x3C04_0030, 0x2484_FFF0, 0x3C02_004A, 0x8C43_0010]);
        assert_eq!(c.lui_pairs(), vec![(0x100004, 0x2F_FFF0), (0x10000C, 0x4A_0010)]);
    }

    #[test]
    fn catalogue_rows_ranges_and_mentions() {
        let mut cat = Catalogue::default();
        Catalogue::parse("crash", "| `0x13F488` | `ground_body_collide` | read | x `0x105D98` |\n| `0x12F230`, `0x12F398` | `a`, `b` | skim | y |\nprose `0x116120` here", &mut cat);
        Catalogue::parse("README", "| `0x3C0000`–`0x42DC20` | library: Sony | strings |", &mut cat);
        assert_eq!(cat.rows[&0x13F488].name.as_deref(), Some("ground_body_collide"));
        assert_eq!(cat.rows[&0x12F398], Entry { name: Some("b".into()), status: "skim".into(), subsystem: "crash".into() });
        assert_eq!(cat.mentioned.get(&0x116120).map(String::as_str), Some("crash"));
        assert!(!cat.rows.contains_key(&0x105D98), "only the first cell's addresses are rows");
        Catalogue::parse("backend", "| `0x156BE0`–`0x156CC0` (8), `0x157B78` | — | skim | a family |", &mut cat);
        assert_eq!(cat.row_ranges.len(), 1);
        assert_eq!(status(&cat, 0x156C00).0, "skim");
        assert_eq!(cat.range_label(0x400000), Some("library: Sony"));
    }
}
