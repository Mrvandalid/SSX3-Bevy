//! The race's rules (the front end's rules screen, `docs/code/frontend.md`,
//! *What the race reads of the rules*): the words at `0x5302B8`–`0x5302D4`
//! as the riders' set-up reads them (`rider_apply_cheats`, `0x12B498`, for
//! a player; `ai_apply_cheats`, `0x12B698`, for an AI rider; `ai_init`,
//! `0x10C758`) and the riding's readers after it. All clear, the race is
//! the game's ordinary one.

/// The rules' words. Quick Play fills player 0's record only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rules {
    /// Player 0's word (`0x5302B8`): bit 3 Start Event Full Boost, bit 4
    /// No Uber Tricks, bit 5 Leak Adrenaline (the bragging rights' other
    /// bits, 0 fast recovery, 1 base character, 2 half points, aren't set
    /// by the rules screen and aren't read here).
    pub flags: u32,
    /// The global flags (`0x5302D0`): bit 0 Unlimited Boost, 1 No Uber
    /// Rails, 2 Super AI, 3 No Boost, 4 KO Boost Only, 5 No Knockdowns, 6
    /// Multipliers, 7 No Point Icons, 8 Power-ups, 9 No Checkpoints.
    pub race: u32,
    /// The rules' Head Start (`0x5302D4`), whole seconds: positive, the
    /// players wait that long after the start; negative, the AI riders do.
    pub head_start: i32,
    /// Player 1's word (`0x5302C4`, the second record's `+0x00`), which
    /// only Multiplayer's bragging rights set; bit 0 fast recovery, 1 base
    /// character, 2 half points besides `flags`' bits.
    pub second: u32,
    /// Each player's record's `+0x04`: the points it starts with
    /// (`trick_set_base`, `0x117520`; the bragging rights' start in a hole).
    pub hole: [i32; 2],
    /// Each player's record's `+0x08`: the head start it was given (the
    /// bragging rights', whole seconds).
    pub ahead: [i32; 2],
}

/// The meter's drain modes (`Rider+0x304`, `rider_meter_tick`).
pub mod drain {
    /// Always full (Unlimited Boost).
    pub const FULL: u8 = 0;
    /// A race's: 0.005 a second.
    pub const RACE: u8 = 1;
    /// Leak Adrenaline: 0.024 a second.
    pub const LEAK: u8 = 2;
    /// No Boost: the meter frozen (at 0 from the start).
    pub const FROZEN: u8 = 3;
}

/// The meter's gains by kind (`rider_meter_add`'s third argument; a gain
/// counts only if its kind is in the rider's mask, `Rider+0xB28`, 0x1F as
/// the rider is built): 1 tricks, landings, recoveries and the rest; 2 a
/// rider punched into a crash (`rivalry_punch_crash`, `0x10E468`); 4 a
/// multiplier picked up; 8 the world's (native 27 kind 4); 0x10 points
/// picked up (`0x10E8B8`).
pub mod gain {
    pub const TRICK: u32 = 1;
    pub const KNOCKDOWN: u32 = 2;
    pub const WORLD: u32 = 8;
    /// The mask as the rider's constructor sets it (`0x11B698`).
    pub const ALL: u32 = 0x1F;
}

/// What the set-up writes into one rider from the rules
/// (`rider_apply_cheats` / `ai_apply_cheats`), over the constructor's
/// values (`0x11B698`: drain mode 1, meter start 0, mask 0x1F, Uber flags
/// 3, start delay 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RiderRules {
    /// `+0x304`.
    pub drain: u8,
    /// `+0xB24`: the meter starts full.
    pub full_start: bool,
    /// `+0xB28`.
    pub mask: u32,
    /// `+0xB2C` (`rider_set_uber_levels`, `0x125958`): bit 0 the meter
    /// raises the trick level (Uber tricks), bit 1 Uber grinds.
    pub uber: u32,
    /// `+0xB30`: whole seconds the rider waits at the gate after the start
    /// (`race_go`, `0x12C028`).
    pub start_delay: i32,
    /// `+0xB20`: the recover difficulty (1; 2 with fast recovery).
    pub recover: u8,
    /// `+0xB34`: every stat's level when positive (1 with base character
    /// offline), else 0.
    pub level: i32,
    /// `trick+0x1C4` 0.5 (half points), else the trick object's own.
    pub half_points: bool,
    /// The record's `+0x04`, given `trick_set_base` (`0x117520`): the
    /// points the player starts with.
    pub start_points: i32,
}

impl Default for RiderRules {
    fn default() -> Self {
        RiderRules { drain: drain::RACE, full_start: false, mask: gain::ALL, uber: 3, start_delay: 0, recover: 1, level: 0, half_points: false, start_points: 0 }
    }
}

impl RiderRules {
    /// The meter at the start (`rider_meter_start`, `0x120D58`, from
    /// `rider_restart`): 0 frozen, 1 always full, else `+0xB24`.
    pub fn meter_start(&self) -> f32 {
        match self.drain {
            drain::FROZEN => 0.0,
            drain::FULL => 1.0,
            _ => f32::from(u8::from(self.full_start)),
        }
    }
}

/// Each rule's name for the command line, its word (`true` the player's)
/// and bit.
pub const NAMES: [(&str, bool, u32); 13] = [
    ("super-ai", false, 2),
    ("full-boost", true, 3),
    ("unlimited-boost", false, 0),
    ("no-boost", false, 3),
    ("ko-boost-only", false, 4),
    ("no-uber-tricks", true, 4),
    ("no-uber-rails", false, 1),
    ("no-knockdowns", false, 5),
    ("multipliers", false, 6),
    ("no-point-icons", false, 7),
    ("power-ups", false, 8),
    ("no-checkpoints", false, 9),
    ("leak-adrenaline", true, 5),
];

impl Rules {
    /// Rules from a list such as `super-ai,unlimited-boost,head-start=-5`
    /// ([`NAMES`], and `head-start=<seconds>`).
    pub fn parse(list: &str) -> Result<Rules, String> {
        let mut rules = Rules::default();
        for name in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(v) = name.strip_prefix("head-start=") {
                rules.head_start = v.parse().map_err(|_| format!("head-start: {v} isn't a whole number of seconds"))?;
                continue;
            }
            let &(_, player, bit) = NAMES.iter().find(|(n, _, _)| *n == name).ok_or_else(|| format!("no rule {name:?} (rules: {}, head-start=<s>)", NAMES.map(|n| n.0).join(", ")))?;
            *(if player { &mut rules.flags } else { &mut rules.race }) |= 1 << bit;
        }
        Ok(rules)
    }

    fn global(&self, bit: u32) -> bool {
        self.race >> bit & 1 != 0
    }

    /// Global bit 9, No Checkpoints, which also stops an event's time
    /// limit (`rider_time_limit`, the HUD's clock, `time_warning_tick`).
    pub fn no_checkpoints(&self) -> bool {
        self.global(9)
    }

    /// `rules_any_set` (`0x14F880`): any word set, and then no records are
    /// kept (`score_records_allowed`).
    pub fn any(&self) -> bool {
        self.flags != 0 || self.hole[0] != 0 || self.ahead[0] != 0 || self.race != 0 || self.head_start != 0
    }

    /// Super AI (`ai_init`).
    pub fn super_ai(&self) -> bool {
        self.global(2)
    }

    /// No Knockdowns (`rider_knock`, `0x107E70`: a knock's size taken as
    /// its crash threshold, so it only wobbles).
    pub fn no_knockdowns(&self) -> bool {
        self.global(5)
    }

    /// `rules_head_start_most` (`0x14F8E0`): the largest of the rules' Head
    /// Start and the two players' (their records' `+8`, the bragging
    /// rights').
    fn head_start_most(&self) -> i32 {
        self.head_start.max(self.ahead[0]).max(self.ahead[1])
    }

    /// A player's word (`0x5302B8` + 12 × slot).
    fn word(&self, slot: usize) -> u32 {
        if slot == 0 { self.flags } else { self.second }
    }

    /// `rider_apply_cheats` (a player, `slot` 0) or `ai_apply_cheats` (an
    /// AI rider): the drain mode (frozen with No Boost, else full with
    /// Unlimited Boost, else Leak Adrenaline's or a race's), the meter's
    /// start (Start Event Full Boost), the mask (2, knockdowns only, with
    /// KO Boost Only), the Uber flags (a player's No Uber Tricks clears
    /// them, else No Uber Rails leaves bit 0 alone; an AI rider reads only
    /// No Uber Rails), and the start delay (`rules_player_start_delay`,
    /// `0x14F818`: the largest less the player's own `+8`;
    /// `rules_ai_start_delay`, `0x14F858`: less the rules' Head Start). The
    /// AI's reads player 0's word for Leak Adrenaline and Full Boost too.
    /// Player 0's ([`Rules::rider_slot`]).
    pub fn rider(&self, player: bool) -> RiderRules {
        self.rider_slot(player.then_some(0))
    }

    /// The same for the player in `slot` (0 or 1: its record, `0x5302B8`
    /// plus 12 × slot), or an AI rider (`None`). A player's record also
    /// gives (`rider_apply_cheats`) fast recovery (bit 0: the recover
    /// difficulty 2), base character (bit 1: every stat at level 1,
    /// offline), half points (bit 2) and the starting points (`+4`).
    pub fn rider_slot(&self, slot: Option<usize>) -> RiderRules {
        let own = |b: u32| self.word(slot.unwrap_or(0).min(1)) >> b & 1 != 0;
        let mut r = RiderRules {
            drain: if self.global(3) {
                drain::FROZEN
            } else if self.global(0) {
                drain::FULL
            } else if own(5) {
                drain::LEAK
            } else {
                drain::RACE
            },
            ..RiderRules::default()
        };
        r.full_start = own(3);
        if self.global(4) {
            r.mask = gain::KNOCKDOWN;
        }
        if slot.is_some() && own(4) {
            r.uber = 0;
        } else if self.global(1) {
            r.uber = 1;
        }
        let most = self.head_start_most();
        r.start_delay = match slot {
            Some(s) => most - self.ahead[s.min(1)],
            None => most - self.head_start,
        };
        if let Some(s) = slot {
            if own(0) {
                r.recover = 2;
            }
            if own(1) {
                r.level = 1;
            }
            r.half_points = own(2);
            r.start_points = self.hole[s.min(1)];
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_rules_is_a_race() {
        let r = Rules::default();
        assert_eq!(r.rider(true), RiderRules::default());
        assert_eq!(r.rider(false), RiderRules::default());
        assert!(!r.any());
    }

    #[test]
    fn head_start_holds_back_one_side() {
        let r = Rules { head_start: 5, ..Rules::default() };
        assert_eq!((r.rider(true).start_delay, r.rider(false).start_delay), (5, 0));
        let r = Rules { head_start: -10, ..Rules::default() };
        assert_eq!((r.rider(true).start_delay, r.rider(false).start_delay), (0, 10));
    }

    /// The bragging rights' records: a head start given to player 2 holds
    /// player 1 back by it (and the AI too, the most less the rules'
    /// 0); player 2's own word gives its handicaps alone.
    #[test]
    fn each_player_its_record() {
        let r = Rules { second: 1 | 1 << 1 | 1 << 4, ahead: [0, 10], hole: [0, 5000], ..Rules::default() };
        let (p1, p2, ai) = (r.rider_slot(Some(0)), r.rider_slot(Some(1)), r.rider_slot(None));
        assert_eq!((p1.start_delay, p2.start_delay, ai.start_delay), (10, 0, 10));
        assert_eq!((p1.recover, p1.level, p1.uber), (1, 0, 3));
        assert_eq!((p2.recover, p2.level, p2.uber, p2.start_points), (2, 1, 0, 5000));
        assert_eq!((ai.recover, ai.uber), (1, 3));
        assert!(!r.any());
    }

    #[test]
    fn the_rules_parse() {
        let r = Rules::parse("super-ai,no-uber-tricks,head-start=-5").unwrap();
        assert_eq!(r, Rules { flags: 1 << 4, race: 1 << 2, head_start: -5, ..Rules::default() });
        assert!(Rules::parse("nonsense").is_err());
        // No Boost wins over Unlimited Boost; the AI keeps its Ubers.
        let r = Rules::parse("no-boost,unlimited-boost,no-uber-tricks").unwrap();
        assert_eq!(r.rider(true).drain, drain::FROZEN);
        assert_eq!((r.rider(true).uber, r.rider(false).uber), (0, 3));
    }
}
