//! A rider's seven stats as the riding reads them: the back end's Stats
//! interface (id 3; `docs/code/backend.md`, *Characters and stats*).
//!
//! The race reads them from the working table `0x534F38` [profile 0–2]
//! [character][7], loaded from the profiles' character records (`+0xBDF`,
//! `stats_load` `0x148098`). A human's are its profile's (profile 0 for the
//! first player, in World Circuit and Quick Play alike: `rider_profile`
//! `0x14A0E0` takes the slot's flag bit 0, which `0x1472C8` sets from the
//! slot's parity); an AI rider's sit in profile 2's row for its character,
//! which `riders_create_ai` overwrites for each race by the event's peak
//! (`ai_set_be_level`, `0x10C9A8`; [`Stats::ai`]).
//!
//! The getters (one function per use, `0x148D80`–`0x149690`) give stat k
//! as its level ÷ its maximum: the level `Rider+0xB34` when positive (the
//! rule cheats only), else the stat ÷ 5 (integer); the maximum the byte at
//! `0x5302D8` + character × 15 + 8 + k (`chardb_load`: all 11). A rider
//! whose slot is a computer's (flag bit 2, only free ride's extra rider,
//! `0x147828`) gets 0.5 for every stat.

/// The stats' order in the table (the getters' `lb` offsets; the
/// character select's `NumAttr0`–`6` show 1, 3, 0, 4, 6, 5, 2, the
/// alphabetical order of the names below).
pub const SPEED: usize = 0;
pub const ACCELERATION: usize = 1;
pub const TRICKS: usize = 2;
pub const EDGING: usize = 3;
pub const SPIN: usize = 4;
pub const TOUGHNESS: usize = 5;
pub const STABILITY: usize = 6;

/// A new career's stat (`0x440B00`, all 0, + 5), level 1.
pub const NEW: u8 = 5;
/// Every stat's maximum level (`0x5302E0` + character × 15 + k, filled by
/// `chardb_load`).
pub const MAXIMUM: i32 = 11;

/// The events' peaks (the events table `0x43D550`, 23 records of 100
/// bytes: the code at `+0x34`, the peak at `+0x54`), for the 17 events.
pub const EVENT_PEAKS: [(&str, u32); 17] = [
    ("ARA1", 0),
    ("BRA2", 0),
    ("CRA3", 1),
    ("DRA4", 1),
    ("ERA5", 2),
    ("ASS1", 0),
    ("DSS2", 1),
    ("ESS3", 2),
    ("ABA1", 0),
    ("CBA2", 1),
    ("EBA3", 2),
    ("BHP1", 0),
    ("CHP2", 1),
    ("EHP3", 2),
    ("ABC1", 0),
    ("DBC2", 1),
    ("EBC3", 2),
];

/// The peak of the event whose code is `code` (`0x144C98` reads it for
/// the set-up's event); 0 for any other.
pub fn event_peak(code: &str) -> u32 {
    EVENT_PEAKS.iter().find(|(c, _)| *c == code).map_or(0, |&(_, p)| p)
}

/// The index of the event whose code is `code` in the events table
/// (`0x43D550`, [`EVENT_PEAKS`]' order), what `newrace_event` (`0x144BE0`,
/// `[0x535608]`) returns for its set-up; none for any other.
pub fn event_index(code: &str) -> Option<usize> {
    EVENT_PEAKS.iter().position(|(c, _)| *c == code)
}

/// A rider's stats in a race.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stats {
    /// The seven stats, 5–55 (the table's signed bytes).
    pub points: [u8; 7],
    /// The slot is a computer's (`player_slot_is_computer`, `0x1477E8`).
    pub computer: bool,
    /// `Rider+0xB34`: every stat's level when positive (`rider_apply_cheats`
    /// sets 1 for a player with the bragging rights' base character, 8 on
    /// a networked session's flag `0x534534`), else 0.
    pub level: i32,
}

impl Default for Stats {
    /// A new career's: every stat 5.
    fn default() -> Self {
        Stats { points: [NEW; 7], computer: false, level: 0 }
    }
}

impl Stats {
    /// A profile's stats for a character (`+0xBDF`).
    pub fn of(points: [u8; 7]) -> Self {
        Stats { points, computer: false, level: 0 }
    }

    /// An AI rider's (`ai_set_be_level`, `0x10C9A8`, through `0x148AA8`,
    /// which writes level × 5 to all seven): level 7 when the set-up's
    /// event is on peak 2 (the events table's `+0x54` for `0x535608`,
    /// `0x144C98`), 4 on peak 1, else 1.
    pub fn ai(peak: u32) -> Self {
        let level: u8 = match peak {
            2 => 7,
            1 => 4,
            _ => 1,
        };
        Stats::of([level * 5; 7])
    }

    /// Stat `k` as the getters give it: level ÷ maximum, 0.5 for a computer.
    pub fn level(&self, k: usize) -> f32 {
        if self.computer {
            return 0.5;
        }
        let level = if self.level > 0 { self.level } else { i32::from(self.points[k] as i8) / 5 };
        level as f32 / MAXIMUM as f32
    }

    /// `0x1494C0`: the speed cap's blend (`rider_speed_cap`).
    pub fn speed(&self) -> f32 {
        self.level(SPEED)
    }

    /// `0x1493D8`: the forward friction's low-speed part (`ground_friction`).
    pub fn acceleration(&self) -> f32 {
        self.level(ACCELERATION)
    }

    /// `0x149690`: the grab anims' rate (`rider_trick_anim_rate`).
    pub fn tricks(&self) -> f32 {
        self.level(TRICKS)
    }

    /// `0x148D80`, `0x148E68`: the brake's friction, the edge angle.
    pub fn edging(&self) -> f32 {
        self.level(EDGING)
    }

    /// `0x1495A8`: the air's spin and flip rates.
    pub fn spin(&self) -> f32 {
        self.level(SPIN)
    }

    /// `0x148F50`, `0x149038`: the mass, a punch's knock.
    pub fn toughness(&self) -> f32 {
        self.level(TOUGHNESS)
    }

    /// `0x149120`, `0x149208`: the touchdown's pitch, the rail's balance.
    pub fn stability(&self) -> f32 {
        self.level(STABILITY)
    }

    /// `stats_average_level` (`0x148950`): each stat ÷ 5, summed, ÷ 7, at
    /// least 1 (the raw table, a computer's too).
    pub fn average_level(&self) -> usize {
        let sum: i32 = self.points.iter().map(|&p| i32::from(p as i8) / 5).sum();
        (sum / 7).max(1) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_career_rides_at_level_one_of_eleven() {
        let s = Stats::default();
        assert_eq!(s.speed(), 1.0 / 11.0);
        assert_eq!(s.stability(), 1.0 / 11.0);
        assert_eq!(s.average_level(), 1);
    }

    #[test]
    fn levels_are_whole_fifths() {
        let s = Stats::of([9, 10, 54, 55, 5, 14, 15]);
        assert_eq!(s.level(0), 1.0 / 11.0);
        assert_eq!(s.level(1), 2.0 / 11.0);
        assert_eq!(s.level(2), 10.0 / 11.0);
        assert_eq!(s.level(3), 1.0);
        assert_eq!(s.average_level(), 4);
        assert_eq!(Stats { computer: true, ..s }.level(3), 0.5);
    }

    #[test]
    fn the_ai_by_peak() {
        assert_eq!(Stats::ai(0).points, [5; 7]);
        assert_eq!(Stats::ai(1).spin(), 4.0 / 11.0);
        assert_eq!(Stats::ai(2).points, [35; 7]);
        assert_eq!(Stats::ai(7).points, [5; 7]);
        assert_eq!(event_peak("ERA5"), 2);
        assert_eq!(event_peak("BRA2"), 0);
    }
}
