//! A race's state hashed by field group, for keeping races on several
//! machines together (`docs/online.md`, *The desync check*): each group a
//! 64-bit FNV-1a hash of its fields as `Debug` writes them (every float as
//! the shortest text that reads back to its bits), packed into the 16-bit
//! lanes of one `u128` that GGRS carries between the players. A mismatch
//! names the first group whose lanes differ.
//!
//! Only the race's public state is read; what it keeps privately (the
//! bump cool-downs, a teleport asked for, the player's tracked AI path)
//! shows in the groups a tick later, in the riders it moves.

use std::fmt::Write;

use crate::race::{Control, Race};
use crate::scripted::Scripts;

/// The groups, in lane order.
pub const GROUPS: [&str; 8] = ["race", "boards", "anims", "tricks", "ai", "places", "scripts", "game"];

/// The lane of the game's own state (the flow, the HUD, the cinematics:
/// what the game crate keeps around the race), filled by the caller.
pub const GAME: usize = 7;

/// FNV-1a, 64 bits: the same everywhere, unlike the standard library's
/// hasher, whose algorithm may change between versions.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Fnv(pub u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xCBF2_9CE4_8422_2325)
    }
}

impl Fnv {
    pub fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= u64::from(x);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01B3);
        }
    }

    pub fn u32(&mut self, x: u32) {
        self.bytes(&x.to_le_bytes());
    }

    pub fn u64(&mut self, x: u64) {
        self.bytes(&x.to_le_bytes());
    }

    pub fn f32(&mut self, x: f32) {
        self.u32(x.to_bits());
    }

    /// A value as `Debug` writes it, without making the string.
    pub fn debug(&mut self, v: &impl std::fmt::Debug) {
        let _ = write!(self, "{v:?}");
    }
}

impl Write for Fnv {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.bytes(s.as_bytes());
        Ok(())
    }
}

/// The groups' hashes ([module docs](self)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Checksum(pub [u64; 8]);

impl Checksum {
    /// The race's groups and the scripts' (the game's lane left clear).
    pub fn of(race: &Race, scripts: Option<&Scripts>) -> Checksum {
        let mut g = [Fnv::default(); 8];
        let h = &mut g[0];
        h.u64(race.tick as u64);
        h.f32(race.clock);
        h.u32(u32::from(race.counting));
        h.debug(&race.game_racing);
        h.debug(&race.rand);
        h.u32(race.code_switch_off as u32);
        h.debug(&race.painter);
        h.debug(&race.nis_location);
        h.debug(&race.taken);
        h.debug(&race.time_limit);
        h.debug(&race.checkpoint_counts);
        h.debug(&race.rows);
        h.debug(&race.relations);
        h.debug(&race.rival_character);
        h.u64(race.actors_on as u64);
        for r in race.racers.iter().chain(&race.actors) {
            g[1].debug(&r.board);
            g[2].debug(&r.anim);
            g[3].debug(&r.tricks);
            g[3].debug(&r.glance);
            match &r.control {
                Control::Player => g[4].u32(0),
                Control::Ai(b) => g[4].debug(b),
            }
            let h = &mut g[5];
            h.debug(&r.tracking);
            h.u64(r.place as u64);
            h.f32(r.progress);
            h.f32(r.length);
            h.debug(&r.finished);
            h.u32(u32::from(r.dnf));
            h.u64(r.resets as u64);
            h.u32(u32::from(r.shade));
        }
        if let Some(s) = scripts {
            let h = &mut g[6];
            h.debug(&s.rand);
            let mut locations: Vec<u8> = s.runtimes.keys().copied().collect();
            locations.sort_unstable();
            for l in locations {
                h.u32(u32::from(l));
                if let Some(rt) = s.runtimes.get(&l) {
                    h.u64(rt.objects.len() as u64);
                }
            }
        }
        Checksum(g.map(|h| h.0))
    }

    /// Each group folded to 16 bits, group 0 in the low lane.
    pub fn packed(&self) -> u128 {
        self.0.iter().enumerate().fold(0u128, |acc, (i, &h)| acc | u128::from(fold16(h)) << (16 * i))
    }

    /// The first group whose lanes differ in two packed checksums.
    pub fn first_differing(a: u128, b: u128) -> Option<usize> {
        (0..GROUPS.len()).find(|&i| (a >> (16 * i)) & 0xFFFF != (b >> (16 * i)) & 0xFFFF)
    }
}

fn fold16(h: u64) -> u16 {
    (h ^ h >> 16 ^ h >> 32 ^ h >> 48) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lanes_name_the_first_group_that_differs() {
        let mut a = Checksum([1, 2, 3, 4, 5, 6, 7, 8]);
        let p = a.packed();
        assert_eq!(Checksum::first_differing(p, p), None);
        a.0[5] = 99;
        assert_eq!(Checksum::first_differing(p, a.packed()), Some(5));
        a.0[2] = 1234;
        assert_eq!(Checksum::first_differing(p, a.packed()), Some(2));
    }

    #[test]
    fn the_hash_is_fnv1a() {
        let mut h = Fnv::default();
        h.bytes(b"a");
        assert_eq!(h.0, 0xAF63_DC4C_8601_EC8C);
        let mut d = Fnv::default();
        d.debug(&"a");
        let mut s = Fnv::default();
        s.bytes(b"\"a\"");
        assert_eq!(d.0, s.0);
    }
}
