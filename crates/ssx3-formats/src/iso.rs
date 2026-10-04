//! ISO 9660 reader for the disc image. Spec: `docs/formats/iso.md`.
//!
//! Only what the SSX 3 discs need: 2048-byte sectors, the primary volume
//! descriptor, and directory records. No Joliet, no UDF, no multi-extent files.

use std::io::{Read, Seek, SeekFrom};

use crate::{Result, bad};

pub const SECTOR: u64 = 2048;
const FORMAT: &str = "ISO 9660";

/// A file or directory on the disc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Full path with `/` separators and no version suffix, e.g. `DATA/WORLDS/ALOHA.BIG`.
    pub path: String,
    /// First sector of the data.
    pub lba: u32,
    pub size: u32,
    pub is_dir: bool,
}

impl Entry {
    pub fn offset(&self) -> u64 {
        u64::from(self.lba) * SECTOR
    }
}

/// An open disc image.
pub struct Iso<R> {
    reader: R,
    root: Entry,
    pub volume_id: String,
}

impl<R: Read + Seek> Iso<R> {
    pub fn open(mut reader: R) -> Result<Self> {
        // Volume descriptors start at sector 16; type 1 is the primary one, 255 ends the set.
        for sector in 16..32 {
            let mut vd = [0u8; SECTOR as usize];
            reader.seek(SeekFrom::Start(sector * SECTOR))?;
            reader.read_exact(&mut vd)?;
            if &vd[1..6] != b"CD001" {
                return Err(bad(FORMAT, format!("no volume descriptor at sector {sector}")));
            }
            match vd[0] {
                1 => {
                    let volume_id = String::from_utf8_lossy(&vd[40..72]).trim_end_matches([' ', '\0']).to_string();
                    let (mut root, _) = parse_record(&vd[156..190])?
                        .ok_or_else(|| bad(FORMAT, "empty root directory record"))?;
                    root.path.clear();
                    return Ok(Self { reader, root, volume_id });
                }
                255 => break,
                _ => {}
            }
        }
        Err(bad(FORMAT, "no primary volume descriptor"))
    }

    /// Every file and directory on the disc, depth first, in directory order.
    pub fn walk(&mut self) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let children = self.read_dir(&dir)?;
            // Push subdirectories in reverse so they come out in directory order.
            for child in children.iter().rev().filter(|c| c.is_dir) {
                stack.push(child.clone());
            }
            out.extend(children);
        }
        Ok(out)
    }

    /// The entry at `path` (case-insensitive, `/` separators), if it exists.
    pub fn find(&mut self, path: &str) -> Result<Option<Entry>> {
        let mut current = self.root.clone();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if !current.is_dir {
                return Ok(None);
            }
            let children = self.read_dir(&current)?;
            match children.into_iter().find(|c| c.path.rsplit('/').next().unwrap().eq_ignore_ascii_case(part)) {
                Some(child) => current = child,
                None => return Ok(None),
            }
        }
        Ok(Some(current))
    }

    /// The whole contents of a file.
    pub fn read(&mut self, entry: &Entry) -> Result<Vec<u8>> {
        self.read_range(entry, 0, entry.size as usize)
    }

    /// `len` bytes from `offset` within a file, clamped to the file's end.
    pub fn read_range(&mut self, entry: &Entry, offset: u64, len: usize) -> Result<Vec<u8>> {
        let len = len.min((u64::from(entry.size).saturating_sub(offset)) as usize);
        let mut buf = vec![0u8; len];
        self.reader.seek(SeekFrom::Start(entry.offset() + offset))?;
        self.reader.read_exact(&mut buf)?;
        Ok(buf)
    }

    fn read_dir(&mut self, dir: &Entry) -> Result<Vec<Entry>> {
        let data = self.read(dir)?;
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos < data.len() {
            match parse_record(&data[pos..])? {
                Some((mut entry, len)) => {
                    pos += len;
                    // The first two records are `.` and `..`, named 0x00 and 0x01.
                    if entry.path == "\0" || entry.path == "\u{1}" {
                        continue;
                    }
                    entry.path = if dir.path.is_empty() { entry.path } else { format!("{}/{}", dir.path, entry.path) };
                    out.push(entry);
                }
                // A zero length byte pads to the end of the sector.
                None => pos = (pos / SECTOR as usize + 1) * SECTOR as usize,
            }
        }
        Ok(out)
    }

    pub fn into_inner(self) -> R {
        self.reader
    }
}

/// One directory record, or `None` for sector padding. Returns the entry and the record length.
fn parse_record(data: &[u8]) -> Result<Option<(Entry, usize)>> {
    let len = usize::from(*data.first().ok_or_else(|| bad(FORMAT, "truncated directory"))?);
    if len == 0 {
        return Ok(None);
    }
    if len < 34 || len > data.len() {
        return Err(bad(FORMAT, format!("directory record of length {len}")));
    }
    let lba = u32::from_le_bytes(data[2..6].try_into().unwrap());
    let size = u32::from_le_bytes(data[10..14].try_into().unwrap());
    let is_dir = data[25] & 0x02 != 0;
    let name_len = usize::from(data[32]);
    let name = data.get(33..33 + name_len).ok_or_else(|| bad(FORMAT, "name overruns record"))?;
    let mut name = String::from_utf8_lossy(name).into_owned();
    if let Some(semi) = name.find(';') {
        name.truncate(semi);
    }
    // A file with no extension is stored as `NAME.`.
    if !is_dir && name.ends_with('.') {
        name.pop();
    }
    Ok(Some((Entry { path: name, lba, size, is_dir }, len)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    fn record(name: &[u8], lba: u32, size: u32, dir: bool) -> Vec<u8> {
        let len = 33 + name.len() + (name.len() + 1) % 2;
        let mut r = vec![0u8; len];
        r[0] = len as u8;
        r[2..6].copy_from_slice(&lba.to_le_bytes());
        r[6..10].copy_from_slice(&lba.to_be_bytes());
        r[10..14].copy_from_slice(&size.to_le_bytes());
        r[14..18].copy_from_slice(&size.to_be_bytes());
        r[25] = if dir { 2 } else { 0 };
        r[32] = name.len() as u8;
        r[33..33 + name.len()].copy_from_slice(name);
        r
    }

    /// A tiny synthetic disc: `README.TXT` at the root and `DATA/X.BIN`.
    pub fn tiny_iso() -> Vec<u8> {
        let s = SECTOR as usize;
        let mut img = vec![0u8; 22 * s];
        let pvd = &mut img[16 * s..17 * s];
        pvd[0] = 1;
        pvd[1..6].copy_from_slice(b"CD001");
        pvd[40..44].copy_from_slice(b"TEST");
        pvd[156..190].copy_from_slice(&record(&[0], 18, s as u32, true));
        let term = &mut img[17 * s..18 * s];
        term[0] = 255;
        term[1..6].copy_from_slice(b"CD001");
        let root = [
            record(&[0], 18, s as u32, true),
            record(&[1], 18, s as u32, true),
            record(b"DATA", 19, s as u32, true),
            record(b"README.TXT;1", 20, 5, false),
        ]
        .concat();
        img[18 * s..18 * s + root.len()].copy_from_slice(&root);
        let data = [record(&[0], 19, s as u32, true), record(&[1], 18, s as u32, true), record(b"X.BIN;1", 21, 3, false)].concat();
        img[19 * s..19 * s + data.len()].copy_from_slice(&data);
        img[20 * s..20 * s + 5].copy_from_slice(b"hello");
        img[21 * s..21 * s + 3].copy_from_slice(&[1, 2, 3]);
        img
    }

    #[test]
    fn walks_and_reads_synthetic_disc() {
        let mut iso = Iso::open(Cursor::new(tiny_iso())).unwrap();
        assert_eq!(iso.volume_id, "TEST");
        let paths: Vec<_> = iso.walk().unwrap().into_iter().map(|e| e.path).collect();
        assert_eq!(paths, ["DATA", "README.TXT", "DATA/X.BIN"]);
        let x = iso.find("data/x.bin").unwrap().unwrap();
        assert_eq!(iso.read(&x).unwrap(), [1, 2, 3]);
        assert_eq!(iso.read_range(&x, 1, 100).unwrap(), [2, 3]);
        assert!(iso.find("DATA/NOPE").unwrap().is_none());
    }

    #[test]
    fn rejects_non_iso() {
        assert!(Iso::open(Cursor::new(vec![0u8; 40 * SECTOR as usize])).is_err());
    }

    #[test]
    fn retail_disc_lists_data() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = Iso::open(std::fs::File::open(path).unwrap()).unwrap();
        let entries = iso.walk().unwrap();
        assert!(entries.iter().any(|e| e.path.eq_ignore_ascii_case("SLES_516.97")));
        assert!(entries.iter().any(|e| e.is_dir && e.path.eq_ignore_ascii_case("DATA/WORLDS")));
    }
}
