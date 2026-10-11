//! EA's Huffman codex (`HUFF`, "Huffman", FrANK G. Barchard): the packing
//! of saved replays. Spec: `docs/formats/huff.md`; the game's code:
//! `docs/code/network.md`, *Tools: the Huffman codex*.
//!
//! [`encode`] is the game's encoder as the replay save calls it
//! (`huff_encode` `0x2C9E28` with option 0, `huff_encode_core` `0x2C9C88`,
//! `huff_build_codes(0x39, 15)` `0x2C8B70`, the writer `0x2C9770`), so its
//! output is the game's byte for byte; [`decode`] reads what the game's
//! decoder (`0x2C73E8`) reads.

use crate::{Result, bad};

const FORMAT: &str = "HUFF";

/// True if `data` starts with a codex header (`huff_is`, `0x2C81C8`:
/// 0x30FB–0x35FB).
pub fn is_huff(data: &[u8]) -> bool {
    data.len() >= 5 && data[1] == 0xFB && (0x30..=0x35).contains(&data[0])
}

/// The unpacked size (`huff_size`, `0x2C8278`): the three bytes after the
/// header, after five when bit 0x100 is set.
pub fn unpacked_size(data: &[u8]) -> Option<usize> {
    if !is_huff(data) {
        return None;
    }
    let at = if data[0] & 1 != 0 { 5 } else { 2 };
    let b = data.get(at..at + 3)?;
    Some(b.iter().fold(0usize, |a, &x| a << 8 | usize::from(x)))
}

/// The bit writer (`0x2C8328`): most significant bit first through a
/// 24-bit window; a value wider than 16 bits goes as its high part, then
/// its low 16. Bits short of a byte at the end are never written.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    count: u32,
    acc: u32,
}

impl Bits {
    fn put(&mut self, value: u32, n: u32) {
        if n > 16 {
            self.put(value >> 16, n - 16);
            self.put(value, 16);
            return;
        }
        let mask = (1u32 << n) - 1;
        self.count += n;
        self.acc = self.acc.wrapping_add((value & mask) << ((24 - self.count) & 31));
        while self.count > 7 {
            self.out.push((self.acc >> 16) as u8);
            self.count -= 8;
            self.acc <<= 8;
        }
    }

    /// A number (`0x2C87A0`): its class `c` as `c` zero bits and a one,
    /// then the number less the class's base in `c + 2` bits.
    fn number(&mut self, n: u32) {
        let (c, base) = class(n);
        self.put(1, c + 1);
        self.put(n.wrapping_sub(base), c + 2);
    }
}

/// A number's class and base (`0x2C87A0`; below 0xFC the table
/// `0x2C8A20` sets up): class `c` holds 2^(c+2) numbers from
/// 2^(c+2) − 4. From 0x80000 the bases (0x80000, 0x100000) aren't the
/// decoder's (2^(c+2) − 4): the game's numbers never get there (a run is at
/// most 0x7530, a count at most 256).
fn class(n: u32) -> (u32, u32) {
    const TOP: [(u32, u32, u32); 17] = [
        (4, 0, 0),
        (12, 1, 4),
        (28, 2, 12),
        (60, 3, 28),
        (124, 4, 60),
        (252, 5, 124),
        (0x1FC, 6, 0xFC),
        (0x3FC, 7, 0x1FC),
        (0x7FC, 8, 0x3FC),
        (0xFFC, 9, 0x7FC),
        (0x1FFC, 10, 0xFFC),
        (0x3FFC, 11, 0x1FFC),
        (0x7FFC, 12, 0x3FFC),
        (0xFFFC, 13, 0x7FFC),
        (0x1_FFFC, 14, 0xFFFC),
        (0x3_FFFC, 15, 0x1_FFFC),
        (0x8_0000, 16, 0x3_FFFC),
    ];
    for &(below, c, base) in &TOP {
        if n < below {
            return (c, base);
        }
    }
    if n < 0x10_0000 { (17, 0x8_0000) } else { (18, 0x10_0000) }
}

/// The class of a run's length as the cost estimate reads it (the table at
/// the context's `+0xD44`, filled for 0–0xFB).
fn class_small(n: u32) -> u32 {
    class(n).0
}

/// No length (`0x2C8498` marks every symbol 99 before the tree).
const NO_LENGTH: u32 = 99;
/// How far a run reaches (`+0x7531` from the run's first byte).
const RUN_REACH: usize = 0x7531;

/// The codes `huff_build_codes` makes and the writer uses.
struct Codes {
    /// `+0x100`: the symbols' counts (0–255), the deltas' (256–511) and the
    /// runs' by length (512–767; runs of 0xFF or more at 512).
    counts: Vec<u32>,
    /// `+0x2564`: each symbol's code length.
    lens: [u32; 256],
    /// `+0x2964`: each symbol's code.
    codes: [u32; 256],
    /// `+0xD00`: the symbols of each length (0–16).
    per_len: [u32; 17],
    /// `+0x2DEC`: the coded symbols, by length then value.
    sorted: Vec<usize>,
    /// `+0x2DC0`: the longest code's length.
    max_len: u32,
    /// `+0x2DC4`: how many symbols are coded.
    coded: usize,
    /// `+0x2DCC`: the clue, the symbol that escapes a run or itself.
    clue: usize,
    /// `+0x2DD4`: how many clues (1 with the replay's options).
    clues: u32,
}

/// The code lengths of a count table (`0x2C8498`): the two lightest
/// weights merged until one is left (`0x2C8420` then hands out the
/// depths). The weights sit in a list from 1 (0 a sentinel), the merged
/// node in the heavier's place and the last entry moved into the
/// lighter's; the search runs down the list.
fn lengths(counts: &[u32], lens: &mut [u32; 256]) -> usize {
    let mut w = vec![0u32];
    let mut ids = vec![0usize];
    for s in 0..256 {
        lens[s] = NO_LENGTH;
        if counts[s] != 0 {
            w.push(counts[s]);
            ids.push(s);
        }
    }
    let coded = w.len() - 1;
    let mut child0 = Vec::new();
    let mut child1 = Vec::new();
    if w.len() < 3 {
        depths(lens, &child0, &child1, ids[w.len() - 1], 1);
        return coded;
    }
    let mut node = 0x100usize;
    let mut t5 = w.len();
    loop {
        let last = t5 - 1;
        let m = t5 - 2;
        // The lighter (min1) and the heavier (min2) of the last two.
        let (mut min1, mut min1_at, mut min2, mut min2_at) = if w[last] < w[m] { (w[last], last, w[m], m) } else { (w[m], m, w[last], last) };
        let mut t = m;
        while t != 0 {
            t -= 1;
            while min2 < w[t] {
                t -= 1;
            }
            if t == 0 {
                break;
            }
            let v = w[t];
            if min1 < v {
                (min2, min2_at) = (v, t);
            } else {
                (min2, min2_at) = (min1, min1_at);
                (min1, min1_at) = (v, t);
            }
        }
        let (c0, c1) = (ids[min2_at], ids[min1_at]);
        w[min2_at] = min1.wrapping_add(min2);
        ids[min2_at] = node;
        child0.push(c0);
        child1.push(c1);
        w[min1_at] = w[last];
        ids[min1_at] = ids[last];
        node += 1;
        if last < 3 {
            break;
        }
        t5 = last;
    }
    depths(lens, &child0, &child1, node - 1, 0);
    coded
}

/// `0x2C8420`: a symbol's length is its depth.
fn depths(lens: &mut [u32; 256], child0: &[usize], child1: &[usize], id: usize, depth: u32) {
    if id < 0x100 {
        lens[id] = depth;
    } else {
        depths(lens, child0, child1, child0[id - 0x100], depth + 1);
        depths(lens, child0, child1, child1[id - 0x100], depth + 1);
    }
}

/// A run at `p` (whose byte is the one before): the bytes read after it up
/// to and including the first that differs, within its reach; and the
/// last byte read (the one that differs, or the run's own at the reach).
fn run(data: &[u8], p: usize, prev: u32) -> (u32, u32, usize) {
    let limit = (p + RUN_REACH).min(data.len());
    let (mut n, mut q, mut cur) = (0u32, p + 1, prev);
    while q < limit {
        let c = u32::from(data[q]);
        n += 1;
        q += 1;
        cur = c;
        if c != prev {
            break;
        }
    }
    (n, cur, q)
}

/// `huff_build_codes` (`0x2C8B70`) with the replay's options (0x39: one
/// clue, no delta codes; the longest code 15).
fn build(data: &[u8], max_code: u32) -> Codes {
    let mut counts = vec![0u32; 0x300];
    // First count: the bytes, the deltas and the runs.
    let mut prev = 0x100u32;
    let mut p = 0;
    while p < data.len() {
        let b = u32::from(data[p]);
        let old = prev;
        let mut cur = b;
        if b == prev {
            let (n, c, q) = run(data, p, prev);
            cur = c;
            p = q;
            if n < 0xFF {
                counts[0x200 + n as usize] += 1;
            } else {
                counts[0x200] += 1;
            }
        } else {
            p += 1;
        }
        prev = cur;
        counts[cur as usize] += 1;
        counts[0x100 + (cur.wrapping_sub(old.wrapping_sub(0x100)) & 0xFF) as usize] += 1;
    }
    if counts[0x200] == 0 {
        counts[0x200] = 1;
    }
    // The clue: the start of the longest gap of unused symbols (the later
    // of equals); the gap's scan reads on into the deltas' first count and
    // skips the used symbol that ends it.
    let (mut best, mut best_n, mut second, mut second_n) = (0usize, 0u32, 0usize, 0u32);
    let mut least = 0usize;
    let mut i = 0;
    while i < 256 {
        let start = i;
        let mut gap = 0;
        if counts[i] < counts[least] {
            least = i;
        }
        if counts[i] == 0 {
            let mut j = i;
            loop {
                j += 1;
                gap += 1;
                if counts[j] != 0 || j >= 256 {
                    break;
                }
            }
            i = j;
        }
        if gap >= second_n {
            (second, second_n) = (start, gap);
            if gap >= best_n {
                (second, second_n) = (best, best_n);
                (best, best_n) = (start, gap);
            }
        }
        i += 1;
    }
    let _ = (second, second_n);
    // Option 0x20: none unused, the least used; option 2: one clue.
    if best_n == 0 {
        (best, best_n) = (least, 1);
    }
    if best_n >= 2 {
        best_n = 1;
    }
    let (clue, clues) = (best, best_n);
    // The clue's weight is the long runs'.
    for k in 0..clues as usize {
        counts[clue + k] = counts[0x200 + k];
    }
    let mut lens = [NO_LENGTH; 256];
    lengths(&counts, &mut lens);
    // Second count: a run escaped by the clue when its estimate is
    // cheaper than the bytes.
    let old: Vec<u32> = counts[..256].to_vec();
    counts.iter_mut().for_each(|c| *c = 0);
    let mut prev = 0x100u32;
    let mut p = 0;
    while p < data.len() {
        let b = u32::from(data[p]);
        let mut cur = b;
        if b == prev {
            let (n, c, q) = run(data, p, prev);
            cur = c;
            p = q;
            let bytes = n.wrapping_mul(lens[b as usize]);
            let (mut escape, many) = (32000u32, 32000u32);
            if clues != 0 && old[clue] != 0 {
                escape = if n < 0xFC { lens[clue] + class_small(n) * 2 + 3 } else { 0x14 };
            }
            if escape < bytes || many < bytes {
                if escape < many {
                    counts[clue] += 1;
                }
            } else {
                counts[b as usize] += n;
            }
        } else {
            p += 1;
        }
        counts[cur as usize] += 1;
        prev = cur;
    }
    counts[clue] += 1;
    let coded = lengths(&counts, &mut lens);
    // The longest code held to `max_code`: the deepest pair's last leaf
    // moved under the longest shorter code, its partner up a level.
    loop {
        let (mut top, mut a, mut b) = (0u32, 0usize, 0usize);
        for s in 0..256 {
            if counts[s] != 0 && lens[s] >= top {
                b = a;
                top = lens[s];
                a = s;
            }
        }
        if top <= max_code {
            break;
        }
        let start = if counts[0] != 0 && lens[0] < max_code { 0 } else { (1..256).find(|&s| counts[s] != 0 && lens[s] < max_code).unwrap_or(256) };
        let mut pick = start;
        for s in start..256 {
            if counts[s] != 0 && lens[s] < max_code && lens[pick] < lens[s] {
                pick = s;
            }
        }
        if pick >= 256 {
            break;
        }
        let l = lens[pick] + 1;
        lens[pick] = l;
        lens[a] = l;
        lens[b] -= 1;
    }
    let mut per_len = [0u32; 17];
    for &l in &lens {
        if l < 17 {
            per_len[l as usize] += 1;
        }
    }
    let mut sorted = Vec::new();
    let mut max_len = 0;
    for l in 1..17u32 {
        if per_len[l as usize] != 0 {
            sorted.extend((0..256).filter(|&s| lens[s] == l));
            max_len = l;
        }
    }
    // Canonical codes in that order.
    let mut codes = [0u32; 256];
    let (mut code, mut len) = (0u32, 0u32);
    for &s in sorted.iter().take(coded) {
        while len < lens[s] {
            len += 1;
            code <<= 1;
        }
        codes[s] = code;
        code += 1;
    }
    Codes { counts, lens, codes, per_len, sorted, max_len, coded, clue, clues }
}

/// A symbol's code (`0x2C89D0`); the clue itself as the clue, a 0 and its
/// value in nine bits (`0x2C8958`).
fn symbol(bits: &mut Bits, c: &Codes, s: u32) {
    let s = s as usize;
    if s == c.clue {
        bits.put(c.codes[c.clue], c.lens[c.clue]);
        bits.number(0);
        bits.put(s as u32, 9);
    } else {
        bits.put(c.codes[s], c.lens[s]);
    }
}

/// The table and the data (`0x2C9770`).
fn write(bits: &mut Bits, c: &Codes, data: &[u8]) {
    bits.put(c.clue as u32, 8);
    for l in 1..=c.max_len as usize {
        bits.number(c.per_len[l]);
    }
    // Each symbol as how many unused symbols lie between it and the one
    // before, counting round from 0 after 255.
    let mut used = [false; 256];
    let mut u = 0xFFusize;
    for &s in c.sorted.iter().take(c.coded) {
        let mut skip = -1i32;
        loop {
            u = (u + 1) & 0xFF;
            if !used[u] {
                skip += 1;
            }
            if s == u {
                break;
            }
        }
        used[u] = true;
        bits.number(skip as u32);
    }
    let mut prev = 0x100u32;
    let mut p = 0;
    loop {
        if p >= data.len() {
            // The end: the clue, a 0 and 0x100 in nine bits.
            bits.put(c.codes[c.clue], c.lens[c.clue]);
            bits.number(0);
            bits.put(2, 2);
            bits.put(0, 7);
            return;
        }
        let b = u32::from(data[p]);
        let mut cur = b;
        if b == prev {
            let (n, last, q) = run(data, p, prev);
            cur = last;
            p = q;
            let bytes = n.wrapping_mul(c.lens[b as usize]);
            let (mut escape, many) = (32000u32, 32000u32);
            if c.clues != 0 && c.counts[c.clue] != 0 {
                escape = if n < 0xFC { c.lens[c.clue] + class_small(n) * 2 + 3 } else { 0x14 };
            }
            if escape < bytes || many < bytes {
                if escape < many {
                    bits.put(c.codes[c.clue], c.lens[c.clue]);
                    bits.number(n);
                }
            } else {
                for _ in 0..n {
                    symbol(bits, c, prev);
                }
            }
        } else {
            p += 1;
        }
        prev = cur;
        symbol(bits, c, cur);
    }
}

/// Packs `data` as the replay save does (`huff_encode`, `0x2C9E28`, option
/// 0: no delta coding): the header 0x30FB, the size in three bytes, the
/// table and the codes.
pub fn encode(data: &[u8]) -> Vec<u8> {
    let codes = build(data, 15);
    let mut bits = Bits::default();
    bits.put(0x30FB, 16);
    bits.put(data.len() as u32, 24);
    write(&mut bits, &codes, data);
    bits.out
}

/// The bit reader: most significant bit first, zeros past the end (the
/// game's decoder reads a halfword ahead).
struct Reader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl Reader<'_> {
    fn bit(&mut self) -> u32 {
        let byte = self.data.get(self.bit / 8).copied().unwrap_or(0);
        let b = u32::from(byte >> (7 - self.bit % 8)) & 1;
        self.bit += 1;
        b
    }

    fn bits(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |a, _| a << 1 | self.bit())
    }

    fn number(&mut self) -> Result<u32> {
        let mut zeros = 0;
        while self.bit() == 0 {
            zeros += 1;
            if zeros > 20 || self.bit > self.data.len() * 8 + 32 {
                return Err(bad(FORMAT, "bad number"));
            }
        }
        let k = zeros + 2;
        Ok(self.bits(k).wrapping_add(1 << k).wrapping_sub(4))
    }
}

/// Unpacks a codex stream, header included (the decoder `0x2C73E8`: the
/// clue, the counts of each length until the codes are complete, the
/// symbols, then the codes; the clue and a number n > 0 repeats the last
/// byte n times, the clue and 0 then a 0 bit and eight bits is a byte, a 1
/// bit the end; 0x32FB and 0x34FB undo one or two delta codings).
pub fn decode(data: &[u8]) -> Result<Vec<u8>> {
    if !is_huff(data) {
        return Err(bad(FORMAT, "missing 3x FB header"));
    }
    let kind = (u16::from(data[0]) << 8 | u16::from(data[1])) & 0xFEFF;
    let size = unpacked_size(data).ok_or_else(|| bad(FORMAT, "truncated header"))?;
    let start = if data[0] & 1 != 0 { 8 } else { 5 };
    let mut r = Reader { data: &data[start..], bit: 0 };
    let clue = r.bits(8);
    // The counts by length, until the code space is filled.
    let mut per_len = vec![0u32; 1];
    let mut next = 0u32;
    let mut total = 0usize;
    loop {
        let l = per_len.len() as u32;
        if l > 16 {
            return Err(bad(FORMAT, "code lengths past 16"));
        }
        let c = r.number()?;
        per_len.push(c);
        total += c as usize;
        next = next.wrapping_mul(2).wrapping_add(c);
        if c != 0 && (next << (16 - l)) & 0xFFFF == 0 {
            break;
        }
    }
    if total > 256 {
        return Err(bad(FORMAT, "too many symbols"));
    }
    let mut used = [false; 256];
    let mut u = 0xFFusize;
    let mut syms = Vec::with_capacity(total);
    for _ in 0..total {
        let mut left = r.number()? + 1;
        if left > 256 {
            return Err(bad(FORMAT, "bad symbol"));
        }
        loop {
            u = (u + 1) & 0xFF;
            if !used[u] {
                left -= 1;
                if left == 0 {
                    break;
                }
            }
        }
        used[u] = true;
        syms.push(u as u8);
    }
    let mut out = Vec::with_capacity(size);
    loop {
        // A canonical code: at each length, the codes from its first.
        let (mut code, mut first, mut index) = (0u32, 0u32, 0usize);
        let mut sym = None;
        for &c in &per_len[1..] {
            code = code << 1 | r.bit();
            first <<= 1;
            if code.wrapping_sub(first) < c {
                sym = Some(syms[index + (code - first) as usize]);
                break;
            }
            first += c;
            index += c as usize;
        }
        let s = sym.ok_or_else(|| bad(FORMAT, "bad code"))?;
        if u32::from(s) != clue {
            out.push(s);
            continue;
        }
        let n = r.number()?;
        if n != 0 {
            let last = *out.last().ok_or_else(|| bad(FORMAT, "a run before any byte"))?;
            out.extend(std::iter::repeat_n(last, n as usize));
        } else if r.bit() == 0 {
            out.push(r.bits(8) as u8);
        } else {
            break;
        }
        if out.len() > size.max(1) * 2 + 0x10000 {
            return Err(bad(FORMAT, "runs past the size"));
        }
    }
    match kind {
        0x32FB => {
            let mut a = 0u8;
            for b in &mut out {
                a = a.wrapping_add(*b);
                *b = a;
            }
        }
        0x34FB => {
            let (mut d, mut a) = (0u8, 0u8);
            for b in &mut out {
                d = d.wrapping_add(*b);
                a = a.wrapping_add(d);
                *b = a;
            }
        }
        _ => {}
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(data: &[u8]) {
        let packed = encode(data);
        assert!(is_huff(&packed));
        assert_eq!(unpacked_size(&packed), Some(data.len()));
        assert_eq!(decode(&packed).unwrap(), data, "{} bytes", data.len());
    }

    #[test]
    fn round_trips() {
        round(b"abracadabra, abracadabra");
        round(&[0u8; 5000]);
        round(&(0..=255u8).collect::<Vec<_>>());
        round(&(0..=255u8).cycle().take(4000).collect::<Vec<_>>());
        // A pseudo-random mix with runs and every byte value, the clue
        // among them.
        let mut x = 12345u32;
        let mut v = Vec::new();
        for _ in 0..20000 {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let b = (x >> 16) as u8;
            let n = if x & 0x7000 == 0 { (x >> 8) as usize % 300 } else { 1 };
            v.extend(std::iter::repeat_n(b, n));
        }
        round(&v);
        // Skewed: long codes held to 15 bits.
        let mut w = Vec::new();
        for k in 0..24u32 {
            w.extend(std::iter::repeat_n(k as u8, 1 << (k / 2).min(14)).flat_map(|b| [b, b ^ 0x80]));
        }
        round(&w);
        // A run past the reach.
        round(&[7u8; 0x10000]);
    }

    #[test]
    fn numbers() {
        let mut b = Bits::default();
        let ns = [0, 3, 4, 11, 12, 251, 252, 0x1FB, 0x1FC, 0xFFFF, 0x7_FFF0];
        for &n in &ns {
            b.number(n);
        }
        b.put(0, 16);
        let mut r = Reader { data: &b.out, bit: 0 };
        for &n in &ns {
            assert_eq!(r.number().unwrap(), n);
        }
    }
}
