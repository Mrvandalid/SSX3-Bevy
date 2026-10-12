//! The PDA's messages in the career (`docs/code/ui.md`, *The message
//! center*; read 2026-10-11): the store and the message center's flags in
//! a character's record ([`ssx3_hud::mail::Mailbox`]), and the game's
//! reasons to send a message, from `score_event_finished`,
//! `reward_event_result` and `reward_grant_milestone`. `draw` is
//! `rand_clock`, which some of them pick with.
//!
//! The record: `+0xE38` 25 entries of 8 bytes (the message's id, `+4` its
//! variant; the other three bytes left as they were), `+0xF00` a bit per
//! entry once read, `+0xF04` the count (a byte), `+0xF08` the flags (eight
//! words).
//!
//! Every sender checks that the GameModule's start sequence is over (its
//! `+0x28` record's word 0 or past 9), which it is wherever the port calls
//! them (an event's results).

use super::{Profile, RECORD};
use ssx3_hud::mail::{KINDS, MAX, MESSAGES, Mailbox, first};

const STORE: usize = 0xE38;
const READ: usize = 0xF00;
const COUNT: usize = 0xF04;
const FLAGS: usize = 0xF08;

/// The records' rows (`result_slot`), for whether an event was played.
pub type Slot<'a> = &'a dyn Fn(i32, u8) -> usize;

fn word(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

impl Profile {
    /// A character's messages and flags (its record's `+0xE38`–`+0xF27`).
    pub fn mailbox(&self, c: usize) -> Mailbox {
        let r = self.record(c);
        let n = usize::from(r[COUNT]).min(MAX);
        Mailbox {
            entries: (0..n).map(|i| (word(r, STORE + 8 * i), r[STORE + 8 * i + 4])).collect(),
            read: word(r, READ),
            flags: std::array::from_fn(|k| word(r, FLAGS + 4 * k)),
        }
    }

    /// The messages and flags written back.
    pub fn set_mailbox(&mut self, c: usize, m: &Mailbox) {
        let r = &mut self.bank[RECORD * c..RECORD * (c + 1)];
        for (i, &(id, variant)) in m.entries.iter().take(MAX).enumerate() {
            r[STORE + 8 * i..STORE + 8 * i + 4].copy_from_slice(&id.to_le_bytes());
            r[STORE + 8 * i + 4] = variant;
        }
        r[READ..READ + 4].copy_from_slice(&m.read.to_le_bytes());
        r[COUNT] = m.count().min(MAX) as u8;
        for (k, w) in m.flags.iter().enumerate() {
            r[FLAGS + 4 * k..FLAGS + 4 * k + 4].copy_from_slice(&w.to_le_bytes());
        }
    }

    /// The character's radio mode (`0x158770`, `+0xF80`: 0 Radio BIG, 1 the
    /// playlist with the DJ, 2 BIG Mountain Ambience, 3 the playlist
    /// without) and its playlist (`0x1587C0`, the 64-bit mask at `+0xF78`).
    pub fn radio_mode(&self, c: usize) -> u32 {
        word(self.record(c), 0xF80)
    }

    /// `0x158868`.
    pub fn set_radio_mode(&mut self, c: usize, mode: u32) {
        self.bank[RECORD * c + 0xF80..RECORD * c + 0xF84].copy_from_slice(&mode.to_le_bytes());
    }

    pub fn playlist(&self, c: usize) -> u64 {
        let r = self.record(c);
        u64::from(word(r, 0xF78)) | u64::from(word(r, 0xF7C)) << 32
    }

    /// The songs the character owns (`reward_songs_owned` `0x158798`: the
    /// 64-bit mask at `+0xF70`).
    pub fn songs_owned(&self, c: usize) -> u64 {
        let r = self.record(c);
        u64::from(word(r, 0xF70)) | u64::from(word(r, 0xF74)) << 32
    }

    /// The radio's back (`fe_radio_event`, `0x197538`): the playlist
    /// (`reward_set_playlist` `0x1588B8`) and the songs owned
    /// (`reward_set_songs_owned` `0x158890`) stored.
    pub fn set_songs(&mut self, c: usize, owned: u64, playlist: u64) {
        let at = RECORD * c;
        self.bank[at + 0xF70..at + 0xF78].copy_from_slice(&owned.to_le_bytes());
        self.bank[at + 0xF78..at + 0xF80].copy_from_slice(&playlist.to_le_bytes());
    }

    fn with_mail<T>(&mut self, c: usize, f: impl FnOnce(&Profile, &mut Mailbox) -> T) -> T {
        let mut m = self.mailbox(c);
        let out = f(self, &mut m);
        self.set_mailbox(c, &m);
        out
    }

    /// `career_challenge_locked` (`0x1464D0`) for the character: the rival
    /// time challenge's notice (bit 6 + peak) or the points one's (9 +
    /// peak); none past peak 2.
    fn rival_locked(&self, c: usize, peak: u32, time: bool) -> bool {
        peak < 3 && self.flags(c) >> (if time { 6 } else { 9 } + peak) & 1 != 0
    }

    /// `0x145EF0`: (event, type) played (its result record's `+0`).
    fn played(&self, c: usize, slot: Slot, event: i32, ty: u8) -> bool {
        let s = slot(event, ty);
        s < 26 && self.result(c, s).0 != 0
    }

    /// `0x1E1598` (from `score_event_finished` in World Circuit, after an
    /// event with a medal other than a rival challenge): the reminders of
    /// the back country's rival challenges, the time challenges' (flags
    /// 1–3) then the points ones' (4–6), only the first peak whose flag is
    /// clear asked, while its challenge is open and not yet played: one of
    /// three by `rand_clock`, the peak's own rider's (Mac, Nate, Psymon)
    /// when the player rides them.
    pub fn mail_reminders(&mut self, c: usize, slot: Slot, draw: &mut dyn FnMut() -> u32) {
        let ch = c as u32;
        for (flags, time, ty) in [([1, 2, 3], true, 4), ([4, 5, 6], false, 5)] {
            let m = self.mailbox(c);
            let Some(peak) = (0..3).find(|&p| !m.flag(flags[p])) else { continue };
            let p = peak as u32;
            if self.rival_locked(c, p, time) || self.played(c, slot, 14 + peak as i32, ty) {
                continue;
            }
            self.with_mail(c, |_, m| {
                m.set_flag(flags[peak], true);
                let r = draw() % 3;
                let id = match (time, peak) {
                    (true, 0) => if ch == 3 { r + 3 } else { r },
                    (true, 1) => if ch == 7 { r + 9 } else { r + 6 },
                    (true, _) => if ch == 8 { r + 0xF } else { r | 0xC },
                    (false, 0) => if ch == 3 { r + 0x15 } else { r + 0x12 },
                    (false, 1) => if ch == 7 { r + 0x1B } else { r | 0x18 },
                    (false, _) => if ch == 8 { r + 0x21 } else { r + 0x1E },
                };
                m.add(id, 0, draw);
            });
        }
    }

    /// `0x1E1C58` (from `reward_event_result`'s walk of the path, in World
    /// Circuit): a peak's reminder of its rival challenge, unless its two
    /// flags (0x1C + 2 × peak, + 1) are set: from kind 28 + 2 × peak (+ 1
    /// when the player rides the peak's own rider, Mac, Nate, Psymon), one
    /// of the messages neither from the player's rider nor held, picked by
    /// `rand_clock` (`0x1E1B18`, `0x1E1A78`); none when there is none.
    pub fn mail_rival_reminder(&mut self, c: usize, peak: i32, draw: &mut dyn FnMut() -> u32) {
        let Ok(p @ 0..=2) = u32::try_from(peak) else { return };
        self.with_mail(c, |_, m| {
            if m.flag(0x1C + 2 * p) || m.flag(0x1D + 2 * p) {
                return;
            }
            let kind = 28 + 2 * p as usize + usize::from(c == [3, 7, 8][p as usize]);
            let from = first(kind);
            let pool: Vec<usize> = (from..from + usize::from(KINDS[kind].count)).filter(|&id| usize::from(MESSAGES[id].sender) != c && m.find(id as u32).is_none()).collect();
            if pool.is_empty() {
                return;
            }
            let id = pool[(draw() % pool.len() as u32) as usize];
            m.add(id as u32, 0, draw);
        });
    }

    /// `0x1E23B8`: a peak's rival challenge done, its reminders' two flags
    /// set.
    pub fn mail_rival_done(&mut self, c: usize, peak: i32) {
        if let Ok(p @ 0..=2) = u32::try_from(peak) {
            self.with_mail(c, |_, m| {
                m.set_flag(0x1C + 2 * p, true);
                m.set_flag(0x1D + 2 * p, true);
            });
        }
    }

    /// `0x1E1E18` (from `reward_event_result` in World Circuit, a peak
    /// challenge, types 6–11, with bronze or silver): the challenge's word
    /// to come (flag 0x28 + …, + 1 for silver), unless it was given.
    pub fn mail_challenge_pending(&mut self, c: usize, event_type: u8, silver: bool) {
        let (given, pending) = match event_type {
            6 => (0x22, 0x28),
            7 => (0x24, 0x2C),
            8 => (0x26, 0x30),
            9 => (0x23, 0x2A),
            10 => (0x25, 0x2E),
            11 => (0x27, 0x32),
            _ => return,
        };
        self.with_mail(c, |_, m| {
            if !m.flag(given) {
                m.set_flag(pending + u32::from(silver), true);
            }
        });
    }

    /// `0x1E1F00` (from `score_event_finished` in World Circuit, with a
    /// medal): each peak challenge's pending word sent and its flag
    /// cleared, the time challenges' (`0x1E2268`) then the points ones'
    /// (`0x1E2118`): nothing once given; bronze the kind's first message,
    /// silver its second and the word given.
    pub fn mail_challenge_words(&mut self, c: usize, draw: &mut dyn FnMut() -> u32) {
        self.with_mail(c, |_, m| {
            for (pending, given, kind) in [(0x28, 0x22, 34), (0x2C, 0x24, 36), (0x30, 0x26, 38), (0x2A, 0x23, 35), (0x2E, 0x25, 37), (0x32, 0x27, 39)] {
                let silver = if m.flag(pending) {
                    false
                } else if m.flag(pending + 1) {
                    true
                } else {
                    continue;
                };
                if !m.flag(given) {
                    if silver {
                        m.set_flag(given, true);
                    }
                    m.add((first(kind) + usize::from(silver)) as u32, 0, draw);
                }
                m.set_flag(pending + u32::from(silver), false);
            }
        });
    }

    /// `0x1E2620` (from `score_event_finished` in World Circuit, before the
    /// medal's check): a rival challenge's result (types 4 time, 5 points)
    /// at a back-country event (14–16), unless its flag (0x16 plus 3 ×
    /// points plus the peak) is set: its reminders taken out (the kind 1
    /// plus 3 × points plus the peak, and the flag's own), and won (place
    /// 0) the flag set and the won
    /// message, else the lost one, each the peak's own rider's when the
    /// player rides them (`0x1E2690`, `0x1E2870`).
    pub fn mail_rival_result(&mut self, c: usize, event_type: u8, event: i32, place: usize, draw: &mut dyn FnMut() -> u32) {
        let peak = match event {
            14..=16 => (event - 14) as u32,
            _ => return,
        };
        let points = match event_type {
            4 => 0,
            5 => 1,
            _ => return,
        };
        let flag = 0x16 + 3 * points + peak;
        self.with_mail(c, |_, m| {
            if m.flag(flag) {
                return;
            }
            m.remove_kind((1 + 3 * points + peak) as u8);
            m.remove_kind(flag as u8);
            let own = if c as u32 == [3, 7, 8][peak as usize] { 2 } else { 0 };
            let base = 0x73 + 0xC * points + 4 * peak;
            let id = if place == 0 {
                m.set_flag(flag, true);
                base + 1 + own
            } else {
                base + own
            };
            m.add(id, 0, draw);
        });
    }

    /// `reward_grant_milestone`'s messages: the mountain mastered (0,
    /// `0x1E25C0`: flag 0x38, 0xFB), all peaks conquered (1, `0x1E2560`:
    /// 0x3C, 0xFF), a peak conquered (2–4, `0x1E2470`: 0x39 and 0xFC, 0x3A
    /// and 0xFD, 0x3B and 0xFE; peak 2's sets 0x39, not its own 0x3A, as
    /// written), each once.
    pub fn mail_milestone(&mut self, c: usize, milestone: u32, draw: &mut dyn FnMut() -> u32) {
        let (check, set, id) = match milestone {
            0 => (0x38, 0x38, 0xFB),
            1 => (0x3C, 0x3C, 0xFF),
            2 => (0x39, 0x39, 0xFC),
            3 => (0x3A, 0x39, 0xFD),
            4 => (0x3B, 0x3B, 0xFE),
            _ => return,
        };
        self.with_mail(c, |_, m| {
            if !m.flag(check) {
                m.set_flag(set, true);
                m.add(id, 0, draw);
            }
        });
    }

    /// `msg_aggression` (`0x1E2A50`, from `aggression_tally` for player 1's
    /// rider and `aggression_decay`, in World Circuit, outside a replay's
    /// play-back) on the player's character `c`: about another character
    /// (`other`, not `c`) its kind's flag (`0x1E2B80`: kind 0xC + character,
    /// 0x3D past 9) clear, a draw of `rand_clock`, and with the points past
    /// (draw & 7) + 15 one of the kind's messages by a second draw, the flag
    /// set; the flag set and the points below 5, it is cleared.
    pub fn mail_aggression(&mut self, c: usize, other: usize, points: i32, draw: &mut dyn FnMut() -> u32) {
        if other == c {
            return;
        }
        let kind = if other < 10 { 0xC + other } else { 0x3D };
        self.with_mail(c, |_, m| {
            if !m.flag(kind as u32) {
                if ((draw() & 7) + 15) as i32 >= points {
                    return;
                }
                let n = u32::from(KINDS[kind.min(KINDS.len() - 1)].count).max(1);
                let id = first(kind) as u32 + draw() % n;
                m.add(id, 0, draw);
                m.set_flag(kind as u32, true);
            } else if points < 5 {
                m.set_flag(kind as u32, false);
            }
        });
    }

    /// `msg_earnings_pass` (`0x1E37A8`, from `trick_reward` before its pay,
    /// for player 0): with peak 2 shut (the flags' bit 12) and the lifetime
    /// earnings plus `amount` at or past peak 1's earnings goal
    /// (`reward_earnings_goal`, unsigned), 0xF7 (flag 0x34); with peak 3
    /// shut (bit 13) and past peak 2's goal, 0xF8 (0x35).
    pub fn mail_earnings_pass(&mut self, c: usize, goals: [u32; 2], amount: u32, draw: &mut dyn FnMut() -> u32) {
        let f = self.flags(c);
        let earned = self.money(c).1 as u32;
        self.with_mail(c, |_, m| {
            for (k, goal) in goals.into_iter().enumerate() {
                let flag = 0x34 + k as u32;
                if f >> (12 + k) & 1 != 0 && goal <= earned.wrapping_add(amount) && !m.flag(flag) {
                    m.set_flag(flag, true);
                    m.add(0xF7 + k as u32, 0, draw);
                }
            }
        });
    }

    /// `0x1E3900` (milestones 11 and 12, before their pass; profile 0):
    /// with peak 2 still shut (the flags' bit 12) and peak 1's explore
    /// path done, 0xF9 (flag 0x36); with peak 3 shut (bit 13) and peak 2's
    /// done, 0xFA (0x37).
    pub fn mail_explore_pass(&mut self, c: usize, explore_done: [bool; 2], draw: &mut dyn FnMut() -> u32) {
        let f = self.flags(c);
        self.with_mail(c, |_, m| {
            for (k, done) in explore_done.into_iter().enumerate() {
                let flag = 0x36 + k as u32;
                if f >> (12 + k) & 1 != 0 && done && !m.flag(flag) {
                    m.set_flag(flag, true);
                    m.add(0xF9 + k as u32, 0, draw);
                }
            }
        });
    }
}
