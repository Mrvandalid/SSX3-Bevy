//! PS2 Vector Unit microcode: a disassembler for the 64-bit instruction
//! pairs (`docs/formats/vu.md`), and a finder for the microprograms an
//! executable uploads with VIF `MPG`.

/// A field selector's components, `dest` bits x (8), y, z, w (1).
fn dest(d: u32) -> String {
    let mut s = String::new();
    for (bit, c) in [(8, 'x'), (4, 'y'), (2, 'z'), (1, 'w')] {
        if d & bit != 0 {
            s.push(c);
        }
    }
    s
}

const BC: [char; 4] = ['x', 'y', 'z', 'w'];

/// One component (`fsf`/`ftf`, two bits).
fn comp(c: u32) -> char {
    BC[(c & 3) as usize]
}

fn sext(v: u32, bits: u32) -> i32 {
    let shift = 32 - bits;
    ((v << shift) as i32) >> shift
}

/// The upper (FMAC) instruction of a pair, without its flag bits.
pub fn upper(w: u32) -> String {
    let d = dest((w >> 21) & 0xF);
    let (ft, fs, fd) = ((w >> 16) & 31, (w >> 11) & 31, (w >> 6) & 31);
    let bc = BC[(w & 3) as usize];
    let op = w & 0x3F;
    let three = |name: &str| format!("{name}.{d} vf{fd}, vf{fs}, vf{ft}");
    match op {
        0x00..=0x1B => {
            let name = ["add", "sub", "madd", "msub", "max", "mini", "mul"][(op >> 2) as usize];
            format!("{name}{bc}.{d} vf{fd}, vf{fs}, vf{ft}{bc}")
        }
        0x1C..=0x27 => {
            let (name, src) = match op {
                0x1C => ("mul", "q"),
                0x1D => ("max", "i"),
                0x1E => ("mul", "i"),
                0x1F => ("mini", "i"),
                0x20 => ("add", "q"),
                0x21 => ("madd", "q"),
                0x22 => ("add", "i"),
                0x23 => ("madd", "i"),
                0x24 => ("sub", "q"),
                0x25 => ("msub", "q"),
                0x26 => ("sub", "i"),
                _ => ("msub", "i"),
            };
            format!("{name}{src}.{d} vf{fd}, vf{fs}, {}", src.to_uppercase())
        }
        0x28 => three("add"),
        0x29 => three("madd"),
        0x2A => three("mul"),
        0x2B => three("max"),
        0x2C => three("sub"),
        0x2D => three("msub"),
        0x2E => three("opmsub"),
        0x2F => three("mini"),
        0x3C..=0x3F => {
            let op2 = (((w >> 6) & 0x1F) << 2) | (w & 3);
            let acc = |name: &str| format!("{name}.{d} ACC, vf{fs}, vf{ft}");
            match op2 {
                0x00..=0x0F => {
                    let name = ["adda", "suba", "madda", "msuba"][(op2 >> 2) as usize];
                    format!("{name}{bc}.{d} ACC, vf{fs}, vf{ft}{bc}")
                }
                0x10..=0x13 => format!("itof{}.{d} vf{ft}, vf{fs}", [0, 4, 12, 15][(op2 & 3) as usize]),
                0x14..=0x17 => format!("ftoi{}.{d} vf{ft}, vf{fs}", [0, 4, 12, 15][(op2 & 3) as usize]),
                0x18..=0x1B => format!("mula{bc}.{d} ACC, vf{fs}, vf{ft}{bc}"),
                0x1C => format!("mulaq.{d} ACC, vf{fs}, Q"),
                0x1D => format!("abs.{d} vf{ft}, vf{fs}"),
                0x1E => format!("mulai.{d} ACC, vf{fs}, I"),
                0x1F => format!("clipw.xyz vf{fs}, vf{ft}w"),
                0x20 => format!("addaq.{d} ACC, vf{fs}, Q"),
                0x21 => format!("maddaq.{d} ACC, vf{fs}, Q"),
                0x22 => format!("addai.{d} ACC, vf{fs}, I"),
                0x23 => format!("maddai.{d} ACC, vf{fs}, I"),
                0x24 => format!("subaq.{d} ACC, vf{fs}, Q"),
                0x25 => format!("msubaq.{d} ACC, vf{fs}, Q"),
                0x26 => format!("subai.{d} ACC, vf{fs}, I"),
                0x27 => format!("msubai.{d} ACC, vf{fs}, I"),
                0x28 => acc("adda"),
                0x29 => acc("madda"),
                0x2A => acc("mula"),
                0x2C => acc("suba"),
                0x2D => acc("msuba"),
                0x2E => acc("opmula"),
                0x2F => "nop".to_string(),
                _ => format!("?upper {w:08x}"),
            }
        }
        _ => format!("?upper {w:08x}"),
    }
}

/// The lower instruction of a pair at instruction index `pc` (branch
/// targets are given as instruction indices).
pub fn lower(w: u32, pc: u32) -> String {
    let d = dest((w >> 21) & 0xF);
    let (it, is, id) = ((w >> 16) & 31, (w >> 11) & 31, (w >> 6) & 31);
    let (fsf, ftf) = (comp(w >> 21), comp(w >> 23));
    let imm11 = sext(w & 0x7FF, 11);
    // VU1's 16 KB holds 2048 pairs; the PC wraps.
    let target = (pc as i32 + 1 + imm11) as u32 & 0x7FF;
    match w >> 25 {
        0x40 => match w & 0x3F {
            0x30 => format!("iadd vi{id}, vi{is}, vi{it}"),
            0x31 => format!("isub vi{id}, vi{is}, vi{it}"),
            0x32 => format!("iaddi vi{it}, vi{is}, {}", sext(id, 5)),
            0x34 => format!("iand vi{id}, vi{is}, vi{it}"),
            0x35 => format!("ior vi{id}, vi{is}, vi{it}"),
            0x3C..=0x3F => {
                let op2 = (((w >> 6) & 0x1F) << 2) | (w & 3);
                match op2 {
                    0x30 if w == 0x8000_033C => "nop".to_string(),
                    0x30 => format!("move.{d} vf{it}, vf{is}"),
                    0x31 => format!("mr32.{d} vf{it}, vf{is}"),
                    0x34 => format!("lqi.{d} vf{it}, (vi{is}++)"),
                    0x35 => format!("sqi.{d} vf{is}, (vi{it}++)"),
                    0x36 => format!("lqd.{d} vf{it}, (--vi{is})"),
                    0x37 => format!("sqd.{d} vf{is}, (--vi{it})"),
                    0x38 => format!("div Q, vf{is}{fsf}, vf{it}{ftf}"),
                    0x39 => format!("sqrt Q, vf{it}{ftf}"),
                    0x3A => format!("rsqrt Q, vf{is}{fsf}, vf{it}{ftf}"),
                    0x3B => "waitq".to_string(),
                    0x3C => format!("mtir vi{it}, vf{is}{fsf}"),
                    0x3D => format!("mfir.{d} vf{it}, vi{is}"),
                    0x3E => format!("ilwr.{d} vi{it}, (vi{is})"),
                    0x3F => format!("iswr.{d} vi{it}, (vi{is})"),
                    0x40 => format!("rnext.{d} vf{it}, R"),
                    0x41 => format!("rget.{d} vf{it}, R"),
                    0x42 => format!("rinit R, vf{is}{fsf}"),
                    0x43 => format!("rxor R, vf{is}{fsf}"),
                    0x64 => format!("mfp.{d} vf{it}, P"),
                    0x68 => format!("xtop vi{it}"),
                    0x69 => format!("xitop vi{it}"),
                    0x6C => format!("xgkick vi{is}"),
                    0x70 => format!("esadd P, vf{is}"),
                    0x71 => format!("ersadd P, vf{is}"),
                    0x72 => format!("eleng P, vf{is}"),
                    0x73 => format!("erleng P, vf{is}"),
                    0x74 => format!("eatanxy P, vf{is}"),
                    0x75 => format!("eatanxz P, vf{is}"),
                    0x76 => format!("esum P, vf{is}"),
                    0x78 => format!("esqrt P, vf{is}{fsf}"),
                    0x79 => format!("ersqrt P, vf{is}{fsf}"),
                    0x7A => format!("ercpr P, vf{is}{fsf}"),
                    0x7B => "waitp".to_string(),
                    0x7C => format!("esin P, vf{is}{fsf}"),
                    0x7D => format!("eatan P, vf{is}{fsf}"),
                    0x7E => format!("eexp P, vf{is}{fsf}"),
                    _ => format!("?lower {w:08x}"),
                }
            }
            _ => format!("?lower {w:08x}"),
        },
        0x00 => format!("lq.{d} vf{it}, {imm11}(vi{is})"),
        0x01 => format!("sq.{d} vf{is}, {imm11}(vi{it})"),
        0x04 => format!("ilw.{d} vi{it}, {imm11}(vi{is})"),
        0x05 => format!("isw.{d} vi{it}, {imm11}(vi{is})"),
        0x08 => format!("iaddiu vi{it}, vi{is}, {}", ((w >> 10) & 0x7800) | (w & 0x7FF)),
        0x09 => format!("isubiu vi{it}, vi{is}, {}", ((w >> 10) & 0x7800) | (w & 0x7FF)),
        0x10 => format!("fceq vi1, 0x{:06x}", w & 0xFF_FFFF),
        0x11 => format!("fcset 0x{:06x}", w & 0xFF_FFFF),
        0x12 => format!("fcand vi1, 0x{:06x}", w & 0xFF_FFFF),
        0x13 => format!("fcor vi1, 0x{:06x}", w & 0xFF_FFFF),
        0x14 => format!("fseq vi{it}, 0x{:03x}", ((w >> 10) & 0x800) | (w & 0x7FF)),
        0x15 => format!("fsset 0x{:03x}", ((w >> 10) & 0x800) | (w & 0x7FF)),
        0x16 => format!("fsand vi{it}, 0x{:03x}", ((w >> 10) & 0x800) | (w & 0x7FF)),
        0x17 => format!("fsor vi{it}, 0x{:03x}", ((w >> 10) & 0x800) | (w & 0x7FF)),
        0x18 => format!("fmeq vi{it}, vi{is}"),
        0x1A => format!("fmand vi{it}, vi{is}"),
        0x1B => format!("fmor vi{it}, vi{is}"),
        0x1C => format!("fcget vi{it}"),
        0x20 => format!("b {target}"),
        0x21 => format!("bal vi{it}, {target}"),
        0x24 => format!("jr vi{is}"),
        0x25 => format!("jalr vi{it}, vi{is}"),
        0x28 => format!("ibeq vi{it}, vi{is}, {target}"),
        0x29 => format!("ibne vi{it}, vi{is}, {target}"),
        0x2C => format!("ibltz vi{is}, {target}"),
        0x2D => format!("ibgtz vi{is}, {target}"),
        0x2E => format!("iblez vi{is}, {target}"),
        0x2F => format!("ibgez vi{is}, {target}"),
        _ => format!("?lower {w:08x}"),
    }
}

/// A pair as text: the upper instruction with its flags, then the lower
/// (or the I bit's immediate).
pub fn pair(lower_word: u32, upper_word: u32, pc: u32) -> String {
    let mut flags = String::new();
    for (bit, c) in [(31, 'I'), (30, 'E'), (29, 'M'), (28, 'D'), (27, 'T')] {
        if upper_word >> bit & 1 != 0 {
            flags.push(c);
        }
    }
    let low = if upper_word >> 31 != 0 { format!("loi {}", f32::from_bits(lower_word)) } else { lower(lower_word, pc) };
    format!("{:<36} {:<3} {}", upper(upper_word), flags, low)
}

/// Whether a pair decodes to known instructions.
pub fn known(lower_word: u32, upper_word: u32) -> bool {
    !upper(upper_word).starts_with('?') && (upper_word >> 31 != 0 || !lower(lower_word, 0).starts_with('?'))
}

/// A microprogram an executable uploads: where its `MPG` VIFcode is, the
/// VU micro-memory address it loads to (bytes), and its instruction pairs
/// `(lower, upper)`.
#[derive(Debug, Clone)]
pub struct Upload {
    pub at: u32,
    pub vu_addr: u32,
    pub pairs: Vec<(u32, u32)>,
}

/// Every `MPG` VIFcode (`0x4A`: NUM pairs, 256 for 0, to IMMEDIATE × 8;
/// ps2tek *VIF Commands*) of at least 8 pairs that all decode.
pub fn uploads(image: &crate::elf::Image) -> Vec<Upload> {
    let mut out = Vec::new();
    for (base, bytes) in image.segments() {
        let words = bytes.len() / 4;
        let word = |k: usize| u32::from_le_bytes([bytes[4 * k], bytes[4 * k + 1], bytes[4 * k + 2], bytes[4 * k + 3]]);
        let mut k = 0;
        while k < words {
            let w = word(k);
            if (w >> 24) & 0x7F == 0x4A {
                let num = match (w >> 16) & 0xFF {
                    0 => 256,
                    n => n as usize,
                };
                if k + 1 + 2 * num <= words {
                    let pairs: Vec<(u32, u32)> = (0..num).map(|i| (word(k + 1 + 2 * i), word(k + 2 + 2 * i))).collect();
                    // At least 8 pairs: a few EE instructions can look like
                    // a short upload.
                    if num >= 8 && pairs.iter().all(|&(l, u)| known(l, u)) && pairs.iter().any(|&(l, u)| l != 0 || u != 0) {
                        out.push(Upload { at: base + 4 * k as u32, vu_addr: (w & 0xFFFF) * 8, pairs });
                        k += 1 + 2 * num;
                        continue;
                    }
                }
            }
            k += 1;
        }
    }
    out
}

/// The branch target of a lower instruction, if it is a branch
/// (`B`, `BAL`, `IBxx`): an instruction index.
pub fn branch_target(w: u32, pc: u32) -> Option<u32> {
    match w >> 25 {
        0x20 | 0x21 | 0x28 | 0x29 | 0x2C..=0x2F => Some((pc as i32 + 1 + sext(w & 0x7FF, 11)) as u32 & 0x7FF),
        _ => None,
    }
}

/// A microprogram: uploads that follow each other in the executable
/// (a word or a few of VIFcodes apart) and in micro memory.
#[derive(Debug, Clone)]
pub struct Program {
    /// The first upload's `MPG` VIFcode.
    pub at: u32,
    /// The micro-memory instruction index of the first pair.
    pub start: u32,
    pub pairs: Vec<(u32, u32)>,
}

impl Program {
    /// The pair at micro-memory index `pc`, if the program holds it.
    pub fn get(&self, pc: u32) -> Option<(u32, u32)> {
        self.pairs.get(pc.checked_sub(self.start)? as usize).copied()
    }

    /// The branches whose targets fall outside the program:
    /// `(pc, target)`, the I bit's immediates skipped.
    pub fn stray_branches(&self) -> Vec<(u32, u32)> {
        let end = self.start + self.pairs.len() as u32;
        (self.start..end)
            .filter_map(|pc| {
                let (lo, up) = self.get(pc)?;
                let t = if up >> 31 != 0 { None } else { branch_target(lo, pc) }?;
                (!(self.start..end).contains(&t)).then_some((pc, t))
            })
            .collect()
    }
}

/// The executable's uploads ([`uploads`]) joined into programs.
pub fn programs(image: &crate::elf::Image) -> Vec<Program> {
    let mut out: Vec<Program> = Vec::new();
    let mut last_end = 0;
    for u in uploads(image) {
        let start = u.vu_addr / 8;
        match out.last_mut() {
            Some(p) if u.at >= last_end && u.at - last_end <= 16 && start == p.start + p.pairs.len() as u32 => p.pairs.extend(&u.pairs),
            _ => out.push(Program { at: u.at, start, pairs: u.pairs.clone() }),
        }
        last_end = u.at + 4 + 8 * u.pairs.len() as u32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_decode() {
        // The usual end: an upper NOP with the E bit, a lower NOP.
        assert_eq!(upper(0x0000_02FF), "nop");
        assert_eq!(lower(0x8000_033C, 0), "nop");
        assert!(pair(0x8000_033C, 0x4000_02FF, 0).contains(" E "));
        // add.xyzw vf3, vf1, vf2; mulx.xyz vf4, vf5, vf6x.
        assert_eq!(upper((0xF << 21) | (2 << 16) | (1 << 11) | (3 << 6) | 0x28), "add.xyzw vf3, vf1, vf2");
        assert_eq!(upper((0xE << 21) | (6 << 16) | (5 << 11) | (4 << 6) | 0x18), "mulx.xyz vf4, vf5, vf6x");
        // lq.xyzw vf1, 2(vi3); a branch back two pairs from pair 10.
        assert_eq!(lower((0xF << 21) | (1 << 16) | (3 << 11) | 2, 0), "lq.xyzw vf1, 2(vi3)");
        assert_eq!(lower((0x20 << 25) | 0x7FD, 10), "b 8");
        // The I bit: the lower word is a float.
        assert!(pair(1.5f32.to_bits(), 0x8000_02FF, 0).ends_with("loi 1.5"));
    }
}
