//! The `online` mod's protocol (`docs/online.md`): players riding together
//! over the network, each simulating only its own rider and sending what it
//! looks like; the others drawn as ghosts. This crate is the part that
//! needs neither a network nor Bevy, tested as it is:
//!
//! - [`circuit`]: World Circuit's race events raced together, heat by heat;
//! - [`msg`]: the messages and their encoding, versioned ([`msg::PROTOCOL`]);
//! - [`wire`]: the bytes (numbers, strings, packed rotations);
//! - [`interp`]: a remote rider drawn between its snapshots, a short delay
//!   behind, over lost and late packets;
//! - [`lobby`]: the room's state machine (who is in it, the host, ready
//!   flags, the event pick, the synchronized start, the scores);
//! - [`data_hash`]: what makes two players' game data the same;
//! - [`netpad`]: a race's pads, exactly as the riders' controllers make them;
//! - [`session`]: a race over the network with rollback (GGRS), its costs,
//!   its socket;
//! - [`netsim`]: a bad network on purpose, for testing on one machine;
//! - [`padlog`]: a race's pads tick by tick, sent to a player taking its
//!   rider back mid-race.
//!
//! The game's side (Matchbox's WebRTC socket, the ghosts, the panel) is in
//! `ssx3-game`'s `mods/online.rs`, acting only with the mod on.

pub mod bump;
pub mod circuit;
pub mod interp;
pub mod invite;
pub mod lobby;
pub mod msg;
pub mod netpad;
pub mod netsim;
pub mod padlog;
pub mod pause;
#[cfg(feature = "server")]
pub mod serve;
pub mod session;
pub mod statewire;
pub mod wire;

use std::io::Read;
use std::path::Path;

/// Files hashed whole up to this size; larger ones by their length and
/// their first and last [`SAMPLE`] bytes.
const WHOLE: u64 = 16 << 20;
const SAMPLE: u64 = 1 << 20;

/// FNV-1a, 64 bits.
fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

/// The hash of the game's data that two players must share to ride
/// together: each file's name (as given, `/`-separated, lower case), its
/// length and its bytes (whole up to 16 MB; a larger one's first and last
/// MB), in order; a missing file counts as missing. The protocol's version
/// goes in too, so one number says "same build, same data".
pub fn data_hash(root: &Path, files: &[&str]) -> u64 {
    let mut h = fnv(0xCBF2_9CE4_8422_2325, &msg::PROTOCOL.to_le_bytes());
    for name in files {
        h = fnv(h, name.to_lowercase().replace('\\', "/").as_bytes());
        let Ok(mut f) = std::fs::File::open(root.join(name)) else {
            h = fnv(h, b"missing");
            continue;
        };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        h = fnv(h, &len.to_le_bytes());
        let mut buf = Vec::new();
        if len <= WHOLE {
            let _ = f.read_to_end(&mut buf);
            h = fnv(h, &buf);
        } else {
            use std::io::{Seek, SeekFrom};
            buf.resize(SAMPLE as usize, 0);
            if f.read_exact(&mut buf).is_ok() {
                h = fnv(h, &buf);
            }
            if f.seek(SeekFrom::End(-(SAMPLE as i64))).is_ok() && f.read_exact(&mut buf).is_ok() {
                h = fnv(h, &buf);
            }
        }
    }
    h
}

/// The files [`data_hash`] reads, relative to `extracted/`: the
/// executable (the game's code and tables), the world and its index, the
/// riders' animations and the events' configuration.
pub const KEY_FILES: [&str; 5] = ["SLES_516.97", "DATA/CHAR/ANM.BIG", "DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb", "DATA/WORLDS/BAM.BIG/data/worlds/bam.sdb", "DATA/CONFIG/INPUT.MAP"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_follows_the_bytes_and_the_names() {
        let dir = std::env::temp_dir().join(format!("ssx3-online-hash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.bin"), b"one").unwrap();
        let h1 = data_hash(&dir, &["a.bin", "b.bin"]);
        assert_eq!(h1, data_hash(&dir, &["a.bin", "b.bin"]));
        std::fs::write(dir.join("a.bin"), b"two").unwrap();
        let h2 = data_hash(&dir, &["a.bin", "b.bin"]);
        assert_ne!(h1, h2);
        std::fs::write(dir.join("b.bin"), b"").unwrap();
        assert_ne!(h2, data_hash(&dir, &["a.bin", "b.bin"]), "an empty file isn't a missing one");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
