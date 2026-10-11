//! Movies (`DATA/MOVIES/*.MPC`): EA chunk files interleaving an MPEG-2
//! video elementary stream (`MPCh` chunks) with an optional EA audio
//! stream (`SCHl`, `SCCl`, `SCDl`, `SCEl`). Spec: `docs/formats/movie.md`.
//!
//! The game's AV stream (`av_stream_init`, `0x3ADA18`) keeps chunks whose
//! tag starts with `M` for the video and those of type `SC` for the audio;
//! [`Chunks`] reads them the same way, one at a time, from any reader.

use std::io::Read;

use crate::{Result, bad};

const FORMAT: &str = "movie";

/// What a chunk carries, by its tag (`av_stream_init`'s two filters).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A tag starting with `M` (`MPCh`): MPEG-2 video bytes.
    Video,
    /// A tag starting with `SC` (`SCHl`, `SCCl`, `SCDl`, `SCEl`): EA audio.
    Audio,
    /// Anything else (none on the disc).
    Other,
}

/// One chunk: its tag and its body (the bytes after the 8-byte header).
#[derive(Debug, Clone)]
pub struct Chunk {
    pub tag: [u8; 4],
    pub body: Vec<u8>,
}

impl Chunk {
    pub fn kind(&self) -> Kind {
        match self.tag {
            [b'M', ..] => Kind::Video,
            [b'S', b'C', ..] => Kind::Audio,
            _ => Kind::Other,
        }
    }

    /// The chunk as it sits in the file (header and body), for the audio
    /// chunks handed to an EA stream decoder whole.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.body.len());
        out.extend_from_slice(&self.tag);
        out.extend_from_slice(&(self.body.len() as u32 + 8).to_le_bytes());
        out.extend_from_slice(&self.body);
        out
    }
}

/// The chunks of a movie file in order: a tag, a little-endian u32 size
/// counting the 8-byte header, then the body.
pub struct Chunks<R> {
    reader: R,
}

impl<R: Read> Chunks<R> {
    pub fn new(reader: R) -> Self {
        Self { reader }
    }

    /// The next chunk, or `None` at the end of the file.
    pub fn next_chunk(&mut self) -> Result<Option<Chunk>> {
        let mut head = [0u8; 8];
        let mut got = 0;
        while got < 8 {
            let n = self.reader.read(&mut head[got..])?;
            if n == 0 {
                return if got == 0 { Ok(None) } else { Err(bad(FORMAT, "a chunk header cut short")) };
            }
            got += n;
        }
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if size < 8 {
            return Err(bad(FORMAT, format!("a chunk of {size} bytes")));
        }
        let mut body = vec![0u8; size - 8];
        self.reader.read_exact(&mut body)?;
        Ok(Some(Chunk { tag: [head[0], head[1], head[2], head[3]], body }))
    }
}

/// The audio chunks of a whole movie (`SCHl` … `SCEl`) back to back: an EA
/// audio stream as `docs/formats/ea-audio.md` gives it, or empty when the
/// movie has none.
pub fn audio_stream(data: &[u8]) -> Result<Vec<u8>> {
    let mut chunks = Chunks::new(data);
    let mut out = Vec::new();
    while let Some(c) = chunks.next_chunk()? {
        if c.kind() == Kind::Audio {
            out.extend_from_slice(&c.bytes());
        }
    }
    Ok(out)
}

/// The video's sequence header (`00 00 01 B3`): its size and its frame
/// rate (frames a second, from the MPEG frame-rate code), when `es` starts
/// one.
pub fn sequence_header(es: &[u8]) -> Option<(u16, u16, f32)> {
    let at = es.windows(4).position(|w| w == [0, 0, 1, 0xB3])?;
    let h = es.get(at + 4..at + 8)?;
    let width = (u16::from(h[0]) << 4) | u16::from(h[1] >> 4);
    let height = (u16::from(h[1] & 0xF) << 8) | u16::from(h[2]);
    let rate = match h[3] & 0xF {
        1 => 24000.0 / 1001.0,
        2 => 24.0,
        3 => 25.0,
        4 => 30000.0 / 1001.0,
        5 => 30.0,
        6 => 50.0,
        7 => 60000.0 / 1001.0,
        8 => 60.0,
        _ => return None,
    };
    Some((width, height, rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
        Chunk { tag: *tag, body: body.to_vec() }.bytes()
    }

    #[test]
    fn splits_video_and_audio() {
        let seq = [0, 0, 1, 0xB3, 0x20, 0x01, 0xC0, 0x13];
        let data = [chunk(b"MPCh", &seq), chunk(b"SCHl", b"GSTR"), chunk(b"MPCh", &[1, 2]), chunk(b"SCDl", &[3]), chunk(b"SCEl", &[])].concat();
        let mut c = Chunks::new(&data[..]);
        let first = c.next_chunk().unwrap().unwrap();
        assert_eq!(first.kind(), Kind::Video);
        assert_eq!(sequence_header(&first.body), Some((512, 448, 25.0)));
        assert_eq!(c.next_chunk().unwrap().unwrap().kind(), Kind::Audio);
        let audio = audio_stream(&data).unwrap();
        assert_eq!(audio, [chunk(b"SCHl", b"GSTR"), chunk(b"SCDl", &[3]), chunk(b"SCEl", &[])].concat());
        assert!(audio_stream(&data[..data.len() - 3]).is_err());
    }

    /// Every movie on the disc: its chunks, its video's header, and which
    /// carry audio (`SSX3_EXTRACTED`, the dump's root).
    #[test]
    fn disc_movies() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let dir = root.join("DATA/MOVIES");
        let Ok(list) = std::fs::read_dir(&dir) else { return };
        let mut with_audio = Vec::new();
        for e in list.flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mpc")) {
                continue;
            }
            let mut c = Chunks::new(std::io::BufReader::new(std::fs::File::open(&p).unwrap()));
            let first = c.next_chunk().unwrap().unwrap();
            let name = p.file_stem().unwrap().to_string_lossy().to_ascii_uppercase();
            // EA's logo alone runs at 29.97 a second (75 frames over its
            // 2.5 s of audio); every other movie at 25.
            let rate = if name == "EABIG" { 30000.0 / 1001.0 } else { 25.0 };
            assert_eq!(sequence_header(&first.body), Some((512, 448, rate)), "{name}");
            let mut audio = false;
            while let Some(ch) = c.next_chunk().unwrap() {
                audio |= ch.kind() == Kind::Audio;
                assert_ne!(ch.kind(), Kind::Other);
            }
            if audio {
                with_audio.push(name);
            }
        }
        with_audio.sort();
        // All but `ABC1`, `DBC2`, `EBC3` and their widescreen copies.
        assert_eq!(with_audio, ["EABIG", "INTRO", "INTRO_DJ", "MTNALIVE", "NFLXSELL", "NFSXSELL", "ST3XSELL", "THX"]);
    }
}
