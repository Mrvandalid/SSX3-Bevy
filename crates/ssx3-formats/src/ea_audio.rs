//! EA audio block streams (`SCHl` … `SCEl`). Spec: `docs/formats/ea-audio.md`.
//!
//! Only the container: finding where each stream starts and ends. Decoding the
//! samples (EA-XA ADPCM) is left to vgmstream.

use std::ops::Range;

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "EA audio";

/// The byte ranges of every stream in `data`: each runs from an `SCHl` block
/// to the end of its `SCEl` block. Zero padding between streams is skipped.
pub fn split_streams(data: &[u8]) -> Result<Vec<Range<usize>>> {
    let mut streams = Vec::new();
    let mut pos = 0;
    loop {
        while data.get(pos) == Some(&0) {
            pos += 1;
        }
        if pos >= data.len() {
            return Ok(streams);
        }
        if data.get(pos..pos + 4) != Some(b"SCHl") {
            return Err(bad(FORMAT, format!("expected SCHl or padding at {pos:#x}")));
        }
        let start = pos;
        loop {
            let mut r = Reader::new(data, FORMAT);
            r.seek(pos)?;
            let tag = r.array::<4>()?;
            let size = r.u32_le()? as usize;
            if size < 8 || pos + size > data.len() {
                return Err(bad(FORMAT, format!("block {:?} at {pos:#x} has size {size}", String::from_utf8_lossy(&tag))));
            }
            pos += size;
            if &tag == b"SCEl" {
                break;
            }
        }
        streams.push(start..pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = tag.to_vec();
        b.extend_from_slice(&((8 + body.len()) as u32).to_le_bytes());
        b.extend_from_slice(body);
        b
    }

    fn stream(samples: &[u8]) -> Vec<u8> {
        [block(b"SCHl", b"PT\0\0"), block(b"SCCl", &[1, 0, 0, 0]), block(b"SCDl", samples), block(b"SCEl", &[])].concat()
    }

    #[test]
    fn splits_padded_streams() {
        let (a, b) = (stream(&[1, 2, 3]), stream(&[4; 9]));
        let data = [a.clone(), vec![0; 13], b.clone(), vec![0; 5]].concat();
        let ranges = split_streams(&data).unwrap();
        assert_eq!(ranges.len(), 2);
        assert_eq!(&data[ranges[0].clone()], &a[..]);
        assert_eq!(&data[ranges[1].clone()], &b[..]);
    }

    #[test]
    fn rejects_garbage_and_truncation() {
        assert!(split_streams(b"SCHl\x40\0\0\0").is_err());
        let mut data = stream(&[1]);
        data.push(0xAA);
        assert!(split_streams(&data).is_err());
    }

    /// Every speech file splits cleanly; the first one holds 30 streams.
    #[test]
    fn retail_speech_splits() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/AUDIO/SPEECH.BIG").unwrap().unwrap();
        let first = iso.read_range(&e, 0, 16).unwrap();
        let header = iso.read_range(&e, 0, crate::big::header_len(&first).unwrap()).unwrap();
        let index = crate::big::parse_index(&header).unwrap();
        let mut total = 0;
        for m in index.members.iter().filter(|m| m.name.ends_with(".dat")) {
            let data = iso.read_range(&e, m.offset.into(), m.size as usize).unwrap();
            let n = split_streams(&data).unwrap_or_else(|err| panic!("{}: {err}", m.name)).len();
            if m.name.ends_with("Aggression_Response_ari.dat") {
                assert_eq!(n, 30);
            }
            total += n;
        }
        assert!(total > 1000, "{total}");
    }
}
