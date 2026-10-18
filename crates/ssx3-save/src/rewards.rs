//! The career's rewards (`Reward`, interface 13; `docs/code/backend.md`,
//! *The career: paths, milestones, rewards*): the four paths of each peak,
//! the milestones and their cascade, what an event's result grants
//! (`reward_event_result`), the prize money and its earnings goals
//! (`reward_pay_prize`). Read 2026-10-11.
//!
//! What a milestone gives beyond its bit: the passes to peaks 2 and 3, the
//! characters, the cards, posters, art and figures (`reward_pick_unowned`,
//! read 2026-10-11) and the outfit items (`reward_pick_peak_bolt`,
//! `reward_pick_bonus_bolt`, `bolt_unlock`). The PDA's messages they send
//! too ([`crate::messages`]); `draw` is `rand_clock`, which the picks and
//! some messages draw with.

use super::{Economy, EventAt, Profile, RECORD, Unlock, put, reward_meets};

/// What the rewards read from the executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewardTables {
    /// `0x45A6F8`: each peak's four paths (0 race, 1 freestyle, 2
    /// explore, 3 earnings), five (type, event) pairs each, a negative type
    /// ending the list (the explore path's two pairs are placeholders, each
    /// asking the tiers; the earnings path's list is empty).
    pub paths: [[[(i8, u8); 5]; 4]; 3],
    /// `0x45AC68`: the lifetime earnings each peak's earnings path needs.
    pub earnings: [u32; 3],
    /// `0x45AC08`, `0x45AC38`: each peak's four tiers (0 the best) of
    /// collectibles found and big challenges done.
    pub collectible_tiers: [[i32; 4]; 3],
    pub challenge_tiers: [[i32; 4]; 3],
    /// Each event's peak (the events table's `+0x54`, `0x43D5A4` + event ×
    /// 100; 23 events).
    pub event_peaks: Vec<i32>,
    /// Each big challenge's event (`0x43EA10`'s 88 records of 36 bytes,
    /// their `+0x10`).
    pub challenge_events: Vec<i32>,
    /// Each event's collectibles (`0x43F670`, a byte each, 22 events),
    /// which `0x153400` sums by peak.
    pub collectible_totals: Vec<i32>,
    /// The rewards file's counts (`rewards_table`'s `+0x3C`…: posters,
    /// cards, art, videos, figures; `0x157280`), set from
    /// `DATA/BE/RWRDPS2.DAT` (0 until then).
    pub item_counts: [usize; 5],
    /// The outfit items (`BOLTPS2.DAT`, the bolt manager's): character, id,
    /// flags (`+0x34`) and price (`+0x0E`, ÷ 10), for the outfit picks.
    pub bolts: Vec<(u8, i16, u32, i16)>,
}

impl RewardTables {
    pub fn read(exe: &ssx3_formats::elf::Image) -> Option<RewardTables> {
        let i = |d: &[u8], o: usize| i32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
        let p = exe.fixed(0x45A6F8, 3 * 0x28)?;
        let paths = std::array::from_fn(|peak| std::array::from_fn(|path| std::array::from_fn(|k| {
            let o = peak * 0x28 + path * 10 + 2 * k;
            (p[o] as i8, p[o + 1])
        })));
        let e = exe.fixed(0x45AC68, 12)?;
        let earnings = std::array::from_fn(|k| i(e, 4 * k) as u32);
        let tiers = |at: u32| -> Option<[[i32; 4]; 3]> {
            let d = exe.fixed(at, 0x30)?;
            Some(std::array::from_fn(|peak| std::array::from_fn(|k| i(d, 0x10 * peak + 4 * k))))
        };
        let event_peaks = (0..23).map(|e| exe.fixed(0x43D5A4 + 100 * e, 4).map(|d| i(d, 0))).collect::<Option<Vec<_>>>()?;
        let challenge_events = (0..88).map(|k| exe.fixed(0x43EA20 + 36 * k, 4).map(|d| i(d, 0))).collect::<Option<Vec<_>>>()?;
        let collectible_totals = exe.fixed(0x43F670, 22)?.iter().map(|&b| i32::from(b as i8)).collect();
        Some(RewardTables { paths, earnings, collectible_tiers: tiers(0x45AC08)?, challenge_tiers: tiers(0x45AC38)?, event_peaks, challenge_events, collectible_totals, item_counts: [0; 5], bolts: Vec::new() })
    }

    /// `reward_event_peak` (`0x15A408`): an event's peak.
    pub fn event_peak(&self, event: i32) -> i32 {
        usize::try_from(event).ok().and_then(|e| self.event_peaks.get(e)).copied().unwrap_or(-1)
    }

    /// `reward_path_of_event` (`0x15A428`): the path whose list holds (type,
    /// event), any peak's; a peak challenge (types 6–11) by its type alone.
    /// None when no list holds it.
    pub fn path_of(&self, event_type: u8, event: i32) -> Option<usize> {
        for peak in &self.paths {
            for (path, list) in peak.iter().enumerate() {
                if list.iter().any(|&(t, e)| t as u8 == event_type && (i32::from(e) == event || (6..12).contains(&event_type))) {
                    return Some(path);
                }
            }
        }
        None
    }
}

/// `reward_path_milestone` (`0x1590F0`): a path's milestone, 5 + peak + 3 ×
/// path.
pub fn path_milestone(peak: usize, path: usize) -> u32 {
    (5 + peak + 3 * path) as u32
}

/// An entry of the rewards' log (`0x15A698` into `0x4C38F0`, which the
/// rewards' list after the results reads): the milestone, the kind (2 a
/// pass, 8 a character; 3–7 and 9, the pictures and outfit items, aren't
/// granted) and its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Granted {
    pub milestone: u32,
    pub kind: u32,
    pub value: u32,
}

/// What the rewards keep between calls: the earnings goal (gp−0x1E90,
/// `reward_event_start` `0x158EA0` sets it as an event starts), the
/// session's total (the log's first word) and the log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Session {
    pub earnings_goal: u32,
    pub total: u32,
    pub log: Vec<Granted>,
    /// The explore path's live goals by peak (`0x440B48`, `0x440B58`): the
    /// collectibles and the big challenges the next tier needs, 0 past the
    /// best (`reward_collectible_goal`, `reward_challenge_goal`, set by
    /// `reward_event_start`).
    pub collectible_goals: [i32; 3],
    pub challenge_goals: [i32; 3],
}

/// `reward_collectible_goal` (`0x158CF0`), `reward_challenge_goal`
/// (`0x158DC8`): of the four tiers those better than `tier` (any, below them
/// all: `reward_meets` with −1 held), the smallest threshold; 0 when none.
fn next_goal(thresholds: &[i32; 4], tier: i32) -> i32 {
    let mut goal = 0;
    for (k, &th) in thresholds.iter().enumerate() {
        let meets = tier == -1 || (k as i32) < tier;
        if meets && (goal == 0 || th < goal) {
            goal = th;
        }
    }
    goal
}

impl Profile {
    /// `reward_medal` (`0x158980`): a character's best medal for (type,
    /// event) by its result record (`slot`, `result_slot`); none without
    /// one.
    pub fn medal_at(&self, c: usize, slot: usize) -> u8 {
        if slot >= 26 { 0xFF } else { self.result(c, slot).1 }
    }

    /// `mission_collectibles` (`0x153778`) outside a race: the bits set in
    /// the 64-bit masks of the peak's events (0–21).
    pub fn peak_collectibles(&self, c: usize, t: &RewardTables, peak: usize) -> i32 {
        (0..22).filter(|&e| t.event_peak(e as i32) == peak as i32).map(|e| self.collectibles(c, e).count_ones() as i32).sum()
    }

    /// `mission_big_challenges` (`0x154540`) outside a race: the peak's big
    /// challenges done (bit 3 of each word). `mission_peak_challenges_done`
    /// (`0x154450`) takes each word by its challenge's id
    /// (`charsave_big_challenge_done` → `challenge_index` `0x1542B0`), which
    /// is the table's own index: its 88 ids are distinct.
    pub fn peak_big_challenges(&self, c: usize, t: &RewardTables, peak: usize) -> i32 {
        (0..88).filter(|&k| t.challenge_events.get(k).is_some_and(|&e| t.event_peak(e) == peak as i32)).map(|k| (self.big_challenge(c, k) >> 3 & 1) as i32).sum()
    }

    /// `0x153630` (profile 0): the collectibles found on a peak's events,
    /// the count byte of each event's record (`+0x004` + event × 12).
    pub fn peak_collectibles_found(&self, c: usize, t: &RewardTables, peak: usize) -> i32 {
        (0..22).filter(|&e| t.event_peak(e as i32) == peak as i32).map(|e| i32::from(self.record(c)[0x004 + 12 * e] as i8)).sum()
    }

    /// `reward_collectible_tier` (`0x158A20`), `reward_challenge_tier`
    /// (`0x158AC0`): the first of the peak's four thresholds the count
    /// reaches (0 the best), none (−1) below them all.
    pub fn collectible_tier(&self, c: usize, t: &RewardTables, peak: usize) -> i32 {
        tier(&t.collectible_tiers[peak], self.peak_collectibles(c, t, peak))
    }

    pub fn challenge_tier(&self, c: usize, t: &RewardTables, peak: usize) -> i32 {
        tier(&t.challenge_tiers[peak], self.peak_big_challenges(c, t, peak))
    }

    /// `reward_path_done` (`0x157C60`): the race and freestyle paths when
    /// every event on the list has a medal; the explore path when both
    /// tiers are reached; the earnings path when the lifetime earnings
    /// reach the peak's goal (`reward_earnings_tier`, `0x158B60`).
    pub fn path_done(&self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, peak: usize, path: usize) -> bool {
        match path {
            2 => self.collectible_tier(c, t, peak) >= 0 && self.challenge_tier(c, t, peak) >= 0,
            3 => self.money(c).1 as u32 >= t.earnings[peak],
            0 | 1 => t.paths[peak][path].iter().take_while(|&&(ty, _)| ty >= 0).all(|&(ty, e)| self.medal_at(c, slot(i32::from(e), ty as u8)) != 0xFF),
            _ => false,
        }
    }

    /// `reward_peak_conquered` (`0x157AE8`): the peak's four paths done.
    pub fn peak_conquered(&self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, peak: usize) -> bool {
        (0..4).all(|path| self.path_done(c, t, slot, peak, path))
    }

    /// `reward_peak_mastered` (`0x157990`): on its paths' lists every race
    /// and trick event (types 0–3) gold or platinum and every challenge
    /// (types 4–11) a medal; the explore path's entries both tiers at the
    /// best; the earnings path not asked.
    pub fn peak_mastered(&self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, peak: usize) -> bool {
        for (path, list) in t.paths[peak].iter().enumerate() {
            for &(ty, e) in list.iter().take_while(|&&(ty, _)| ty >= 0) {
                match path {
                    3 => {}
                    2 => {
                        if self.collectible_tier(c, t, peak) != 0 || self.challenge_tier(c, t, peak) != 0 {
                            return false;
                        }
                    }
                    _ => {
                        let m = self.medal_at(c, slot(i32::from(e), ty as u8));
                        let ok = if (4..12).contains(&ty) { m != 0xFF } else { m <= 1 };
                        if !ok {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// `reward_mountain_mastered` (`0x157850`): the three peaks mastered and
    /// the eight career-best levels (`score_best_level_of`, `0x155320`:
    /// profile 0's record of rider 0's character) summing past 23.
    pub fn mountain_mastered(&self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize) -> bool {
        (0..3).all(|p| self.peak_mastered(c, t, slot, p)) && self.best_levels(c).iter().map(|&l| u32::from(l)).sum::<u32>() > 23
    }

    /// `reward_milestone_granted` (`0x15A350` → `0x15A390`): bit `m` of
    /// `+0xF28`.
    pub fn milestone_granted(&self, c: usize, m: u32) -> bool {
        m < 32 && self.milestones(c) >> m & 1 != 0
    }

    fn set_flag_bits(&mut self, c: usize, clear: u64) {
        let f = self.flags(c) & !clear;
        let r = &mut self.bank[RECORD * c..RECORD * (c + 1)];
        put(r, 0x278, f as u32);
        put(r, 0x27C, (f >> 32) as u32);
    }

    /// `reward_grant_passes` (`0x158FD0`): with 2 the peak 3 pass (the
    /// flags' bit 13 cleared, logged as character × 3 + 2), then with 1 or
    /// 2 the peak 2 pass (bit 12, character × 3 + 1); each only when not
    /// yet given.
    fn grant_passes(&mut self, c: usize, m: u32, n: u32, s: &mut Session) {
        if n == 2 && self.flags(c) >> 13 & 1 != 0 {
            self.set_flag_bits(c, 1 << 13);
            s.log.push(Granted { milestone: m, kind: 2, value: 3 * c as u32 + 2 });
        }
        if (1..=2).contains(&n) && self.flags(c) >> 12 & 1 != 0 {
            self.set_flag_bits(c, 1 << 12);
            s.log.push(Granted { milestone: m, kind: 2, value: 3 * c as u32 + 1 });
        }
    }

    /// `reward_grant_milestone` (`0x159D40`): unless granted already (17–19,
    /// a peak's first gold in a race or trick event, are granted each
    /// time), its reward (0–4, 7, 10, 13, 16 a character; the peaks' first
    /// paths the passes), its bit, the character unlocked
    /// (`reward_unlock_character` `0x158688` without paying: bit character
    /// − 10 from `+0xF57`), then the cascade: the mountain mastered (0),
    /// all peaks conquered (1), each peak conquered (2 + peak), each path
    /// done (`reward_grant_path`).
    pub fn grant_milestone(&mut self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, m: u32, s: &mut Session, draw: &mut dyn FnMut() -> u32) {
        if !(17..20).contains(&m) && self.milestone_granted(c, m) {
            return;
        }
        // The PDA's message of the mountain, the peaks (`0x1E25C0`,
        // `0x1E2560`, `0x1E2470`).
        self.mail_milestone(c, m, draw);
        let character = match m {
            0 => 0x1D,
            1 => 0x18,
            2 => 0x12,
            3 => 0x19,
            4 => 0x1A,
            7 => 0x1B,
            10 => 0x17,
            13 => 0x1C,
            16 => 0x15,
            _ => 0,
        };
        // The explore paths' (11, 12) message before their pass
        // (`0x1E3900`, after the picks).
        if m == 11 || m == 12 {
            let done = [self.path_done(c, t, slot, 0, 2), self.path_done(c, t, slot, 1, 2)];
            self.mail_explore_pass(c, done, draw);
        }
        // The picks (`reward_pick_unowned`): four cards and a poster for
        // the first paths, a figure and two pieces of art for the second;
        // an outfit item of the peak's for 17–19
        // (`reward_pick_peak_bolt`) and a bonus one for 20–31
        // (`reward_pick_bonus_bolt`).
        let mut bolt = None;
        match m {
            5 | 8 | 11 | 14 => {
                for _ in 0..4 {
                    let Some(i) = self.pick_unowned(c, t, Unlock::Cards, draw) else { break };
                    self.grant_item(c, t, Unlock::Cards, i);
                    s.log.push(Granted { milestone: m, kind: 4, value: i as u32 });
                }
                if let Some(i) = self.pick_unowned(c, t, Unlock::Posters, draw) {
                    self.grant_item(c, t, Unlock::Posters, i);
                    s.log.push(Granted { milestone: m, kind: 3, value: i as u32 });
                }
            }
            6 | 9 | 12 | 15 => {
                if let Some(i) = self.pick_unowned(c, t, Unlock::Figures, draw) {
                    self.grant_item(c, t, Unlock::Figures, i);
                    s.log.push(Granted { milestone: m, kind: 7, value: i as u32 });
                }
                for _ in 0..2 {
                    let Some(i) = self.pick_unowned(c, t, Unlock::Art, draw) else { break };
                    self.grant_item(c, t, Unlock::Art, i);
                    s.log.push(Granted { milestone: m, kind: 5, value: i as u32 });
                }
            }
            17..=19 => bolt = self.pick_bolt(c, t, Some(m - 17), draw),
            20..=31 => bolt = self.pick_bolt(c, t, None, draw),
            _ => {}
        }
        match m {
            5 | 8 | 11 | 14 => self.grant_passes(c, m, 1, s),
            6 | 9 | 12 | 15 => self.grant_passes(c, m, 2, s),
            _ => {}
        }
        if m < 32 {
            let r = &mut self.bank[RECORD * c..RECORD * (c + 1)];
            r[0xF28 + m as usize / 8] |= 1 << (m % 8);
        }
        if character != 0 {
            s.log.push(Granted { milestone: m, kind: 8, value: character });
            self.unlock_character(c, character);
        }
        // `bolt_unlock(…, 0)`: the item owned, and those whose price is
        // its id negated with it (`charsave_set_item_owned`).
        if let Some(id) = bolt {
            s.log.push(Granted { milestone: m, kind: 9, value: id as u16 as u32 });
            self.set_item_owned(c, id);
            for &(ch, other, _, price) in &t.bolts {
                let price = if price > 0 { i32::from(price) * 10 } else { i32::from(price) };
                if usize::from(ch) == c && price == -i32::from(id) {
                    self.set_item_owned(c, other);
                }
            }
        }
        if self.mountain_mastered(c, t, slot) && !self.milestone_granted(c, 0) {
            self.grant_milestone(c, t, slot, 0, s, draw);
        }
        if (0..3).all(|p| self.peak_conquered(c, t, slot, p)) && !self.milestone_granted(c, 1) {
            self.grant_milestone(c, t, slot, 1, s, draw);
        }
        for peak in 0..3 {
            if self.peak_conquered(c, t, slot, peak) && !self.milestone_granted(c, 2 + peak as u32) {
                self.grant_milestone(c, t, slot, 2 + peak as u32, s, draw);
            }
        }
        for peak in 0..3 {
            for path in 0..4 {
                let pm = path_milestone(peak, path);
                if self.path_done(c, t, slot, peak, path) && !self.milestone_granted(c, pm) {
                    self.grant_path(c, t, slot, peak, path, s, draw);
                }
            }
        }
    }

    /// `reward_unlock_character` (`0x158688`) without paying: bit
    /// character − 10 from `+0xF57`.
    fn unlock_character(&mut self, c: usize, character: u32) {
        let bit = character as usize - 10;
        let r = &mut self.bank[RECORD * c..RECORD * (c + 1)];
        r[0xF57 + bit / 8] |= 1 << (bit % 8);
    }

    /// `0x157588` (`0x157400` over the kind's bits): how many of a kind are
    /// owned, of the first `total` bits.
    fn owned_count(&self, c: usize, kind: Unlock, total: usize) -> usize {
        (0..total).filter(|&i| self.owns(c, kind, i)).count()
    }

    /// `reward_kind_owned` (`0x157588`) of kinds 3–8: how many are owned of
    /// the kind's total (`reward_kind_total`; the extra characters, 8, the
    /// 20 bits from `+0xF57`, `0x157810`).
    pub fn kind_owned(&self, c: usize, t: &RewardTables, kind: u32) -> usize {
        let unlock = match kind {
            3 => Unlock::Posters,
            4 => Unlock::Cards,
            5 => Unlock::Art,
            6 => Unlock::Videos,
            7 => Unlock::Figures,
            8 => {
                let r = &self.bank[RECORD * c..RECORD * (c + 1)];
                return (0..0x14).filter(|&i| r[0xF57 + i / 8] >> (i % 8) & 1 != 0).count();
            }
            _ => return 0,
        };
        self.owned_count(c, unlock, Self::total(t, unlock))
    }

    /// The extra characters owned, a bit per id from 10 (`+0xF57`, 20
    /// bits; `0x157F50` tests one).
    pub fn extra_characters(&self, c: usize) -> u32 {
        let r = &self.bank[RECORD * c..RECORD * (c + 1)];
        (0..0x14).filter(|&i| r[0xF57 + i / 8] >> (i % 8) & 1 != 0).fold(0, |m, i| m | 1 << i)
    }

    /// `fe_goal_medal` (`0x1CEDD8`): the explore path's goal 0 the
    /// collectibles' tier, any other its big challenges' tier; the earnings
    /// path 1 once the lifetime earnings reach the peak's goal, else −1
    /// (`reward_earnings_tier` `0x158B60`); else the medal held in the
    /// listed event (`reward_medal`, −1 none).
    pub fn goal_medal(&self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, peak: usize, path: usize, goal: usize) -> i32 {
        match path {
            2 if goal == 0 => self.collectible_tier(c, t, peak),
            2 => self.challenge_tier(c, t, peak),
            3 => {
                if self.money(c).1 as u32 >= t.earnings[peak] {
                    1
                } else {
                    -1
                }
            }
            _ => {
                let (ty, e) = t.paths[peak][path][goal];
                i32::from(self.medal_at(c, slot(i32::from(e), ty as u8)) as i8)
            }
        }
    }

    fn total(t: &RewardTables, kind: Unlock) -> usize {
        match kind {
            Unlock::Posters => t.item_counts[0],
            Unlock::Cards => t.item_counts[1],
            Unlock::Art => t.item_counts[2],
            Unlock::Videos => t.item_counts[3],
            Unlock::Figures => t.item_counts[4],
        }
    }

    /// `reward_pick_unowned` (`0x1570F0`): with some of the kind not owned,
    /// `rand_clock` % (all − owned) counts that many unowned bits on from
    /// the first; none when all are owned.
    fn pick_unowned(&self, c: usize, t: &RewardTables, kind: Unlock, draw: &mut dyn FnMut() -> u32) -> Option<usize> {
        let total = Self::total(t, kind);
        let owned = self.owned_count(c, kind, total);
        if owned >= total {
            return None;
        }
        let mut r = (draw() % (total - owned) as u32) as usize;
        (0..0x400).find(|&i| {
            if self.owns(c, kind, i) {
                return false;
            }
            if r == 0 {
                return true;
            }
            r -= 1;
            false
        })
    }

    /// `reward_grant_poster` (`0x158040`), `reward_grant_card` (`0x158168`),
    /// `reward_grant_art` (`0x158290`), `reward_grant_figure` (`0x1583B8`),
    /// without paying: the bit set; the kind all owned unlocks its
    /// character (posters Stretch, 20; cards Hiro, 17; art Bunny San, 22;
    /// figures Svelte Luther, 19).
    fn grant_item(&mut self, c: usize, t: &RewardTables, kind: Unlock, i: usize) {
        let at = kind.offset() + i / 8;
        self.bank[RECORD * c + at] |= 1 << (i % 8);
        let character = match kind {
            Unlock::Posters => 20,
            Unlock::Cards => 17,
            Unlock::Art => 22,
            Unlock::Figures => 19,
            Unlock::Videos => return,
        };
        let total = Self::total(t, kind);
        if self.owned_count(c, kind, total) == total {
            self.unlock_character(c, character);
        }
    }

    /// Each reward of kind 3–8 owned (`0x1574D8`), by index: kinds 3–7 the
    /// kind's bits over its total, 8 the 20 extra characters' bits.
    pub fn kind_items(&self, c: usize, t: &RewardTables, kind: u32) -> Vec<bool> {
        let unlock = match kind {
            3 => Unlock::Posters,
            4 => Unlock::Cards,
            5 => Unlock::Art,
            6 => Unlock::Videos,
            7 => Unlock::Figures,
            8 => return (0..0x14).map(|i| self.extra_characters(c) >> i & 1 != 0).collect(),
            _ => return Vec::new(),
        };
        (0..Self::total(t, unlock)).map(|i| self.owns(c, unlock, i)).collect()
    }

    /// A gallery's purchase (`reward_grant_kind(…, index, 1)`, `0x157F90`):
    /// kinds 3–7 the reward granted (`grant_item`, which unlocks the kind's
    /// character once all are owned), 8 the extra character index + 10; the
    /// price is the caller's to take from the money.
    pub fn grant_reward(&mut self, c: usize, t: &RewardTables, kind: u32, index: usize) {
        let unlock = match kind {
            3 => Unlock::Posters,
            4 => Unlock::Cards,
            5 => Unlock::Art,
            6 => Unlock::Videos,
            7 => Unlock::Figures,
            8 => return self.unlock_character(c, index as u32 + 10),
            _ => return,
        };
        self.grant_item(c, t, unlock, index);
    }

    /// The cheat codes' grants (`fe_cheat_code`, `0x187DA8`) for character
    /// `c`: an extra character (`reward_unlock_character(…, 0)`, 10–29).
    pub fn cheat_unlock_character(&mut self, c: usize, character: u32) {
        if (10..30).contains(&character) {
            self.unlock_character(c, character);
        }
    }

    /// Every reward of kind 3–7 (posters, cards, art, videos, figures),
    /// each granted in turn as `fe_cheat_code` does (the kind's count,
    /// `0x157320`…).
    pub fn cheat_grant_all(&mut self, c: usize, t: &RewardTables, kind: u32) {
        let unlock = match kind {
            3 => Unlock::Posters,
            4 => Unlock::Cards,
            5 => Unlock::Art,
            6 => Unlock::Videos,
            7 => Unlock::Figures,
            _ => return,
        };
        for i in 0..Self::total(t, unlock) {
            self.grant_item(c, t, unlock, i);
        }
    }

    /// The outfit cheats' grant (`fe_cheat_code`, `0x187DA8`): item `id`
    /// of character `c` owned (`charsave_set_item_owned`).
    pub fn cheat_own_item(&mut self, c: usize, id: i16) {
        self.set_item_owned(c, id);
    }

    /// `charsave_set_item_owned` (`0x151CB8`): the item's state owned (its
    /// flag 2); nothing for an item without a state.
    fn set_item_owned(&mut self, c: usize, id: i16) {
        let mut items = self.outfit_items(c);
        if let Some(it) = items.iter_mut().find(|it| it.id as i16 == id) {
            it.flags |= 2;
            self.set_outfit_items(c, &items);
        }
    }

    /// `reward_pick_peak_bolt` (`0x156CE0`, a peak's: the item's flags 0x100,
    /// 0x200, 0x400) and `reward_pick_bonus_bolt` (`0x156F50`, `peak` none:
    /// 0x800): of the character's items so flagged and not owned, one by
    /// `rand_clock`; none when there is none. (An item without a state in
    /// the record would be read through a null pointer; the port passes it
    /// over.)
    fn pick_bolt(&self, c: usize, t: &RewardTables, peak: Option<u32>, draw: &mut dyn FnMut() -> u32) -> Option<i16> {
        let mask = match peak {
            Some(0) => 0x100,
            Some(1) => 0x200,
            Some(2) => 0x400,
            Some(_) => return None,
            None => 0x800,
        };
        let items = self.outfit_items(c);
        let open: Vec<i16> = t
            .bolts
            .iter()
            .filter(|&&(ch, _, flags, _)| usize::from(ch) == c && flags & mask != 0)
            .filter(|&&(_, id, _, _)| items.iter().find(|it| it.id as i16 == id).is_some_and(|it| it.flags & 2 == 0))
            .map(|&(_, id, _, _)| id)
            .collect();
        if open.is_empty() {
            return None;
        }
        Some(open[(draw() % open.len() as u32) as usize])
    }

    /// `reward_grant_path` (`0x1591E0`): the path's milestone, once.
    #[allow(clippy::too_many_arguments)]
    pub fn grant_path(&mut self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, peak: usize, path: usize, s: &mut Session, draw: &mut dyn FnMut() -> u32) {
        let m = path_milestone(peak, path);
        if !self.milestone_granted(c, m) {
            self.grant_milestone(c, t, slot, m, s, draw);
        }
    }

    /// `reward_collectible_goal` (`0x158CF0`): the collectibles found the
    /// peak's next tier needs (0 at the best).
    pub fn collectible_goal(&self, c: usize, t: &RewardTables, peak: usize) -> i32 {
        next_goal(&t.collectible_tiers[peak], self.collectible_tier(c, t, peak))
    }

    /// `reward_challenge_goal` (`0x158DC8`): the big challenges done the
    /// peak's next tier needs (0 at the best).
    pub fn challenge_goal(&self, c: usize, t: &RewardTables, peak: usize) -> i32 {
        next_goal(&t.challenge_tiers[peak], self.challenge_tier(c, t, peak))
    }

    /// `reward_event_start`'s explore goals (`0x158EA0`: each peak's
    /// collectible goal into `0x440B48`, its challenge goal into
    /// `0x440B58`), of profile 0's record of rider 0's character.
    pub fn explore_goals(&self, c: usize, t: &RewardTables, s: &mut Session) {
        s.collectible_goals = std::array::from_fn(|p| self.collectible_goal(c, t, p));
        s.challenge_goals = std::array::from_fn(|p| self.challenge_goal(c, t, p));
    }

    /// `reward_collectible_found` (`0x159A10`, from `rider_collectible_found`
    /// `0x10F338` with the race's current peak): with the peak's goal set
    /// and the collectibles found on it (`mission_peak_collectibles_found`,
    /// the record's count bytes) at or past it, the goal moved to the next
    /// tier; when the explore path was done before (`reward_path_done` read
    /// first) and the count is exactly the lowest tier's threshold
    /// (`0x45AC14` + peak × 16), the path granted (`reward_grant_path`);
    /// then the mountain mastered, milestone 0, once.
    #[allow(clippy::too_many_arguments)]
    pub fn collectible_found(&mut self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, peak: usize, s: &mut Session, draw: &mut dyn FnMut() -> u32) {
        self.explore_found(c, t, slot, peak, false, s, draw);
    }

    /// `reward_challenge_done` (`0x159B78`): the same for a big challenge
    /// done, against the challenge goal (`0x440B58`) and `0x45AC44`.
    #[allow(clippy::too_many_arguments)]
    pub fn challenge_done(&mut self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, peak: usize, s: &mut Session, draw: &mut dyn FnMut() -> u32) {
        self.explore_found(c, t, slot, peak, true, s, draw);
    }

    #[allow(clippy::too_many_arguments)]
    fn explore_found(&mut self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, peak: usize, challenge: bool, s: &mut Session, draw: &mut dyn FnMut() -> u32) {
        if peak >= 3 {
            return;
        }
        let (count, goal, lowest) = if challenge {
            (self.peak_big_challenges(c, t, peak), s.challenge_goals[peak], t.challenge_tiers[peak][3])
        } else {
            (self.peak_collectibles_found(c, t, peak), s.collectible_goals[peak], t.collectible_tiers[peak][3])
        };
        if goal <= 0 || count < goal {
            return;
        }
        let done = self.path_done(c, t, slot, peak, 2);
        if challenge {
            s.challenge_goals[peak] = self.challenge_goal(c, t, peak);
        } else {
            s.collectible_goals[peak] = self.collectible_goal(c, t, peak);
        }
        if done && count == lowest {
            self.grant_path(c, t, slot, peak, 2, s, draw);
        }
        if self.mountain_mastered(c, t, slot) && !self.milestone_granted(c, 0) {
            self.grant_milestone(c, t, slot, 0, s, draw);
        }
    }

    /// `reward_next_earnings_goal` (`0x158C50`): the first peak's goal the
    /// lifetime earnings haven't reached; 0 past them all.
    pub fn next_earnings_goal(&self, c: usize, t: &RewardTables) -> u32 {
        let earned = self.money(c).1 as u32;
        t.earnings.iter().copied().find(|&g| earned < g).unwrap_or(0)
    }

    /// `reward_pay_prize` (`0x159888`): the session's total and the
    /// character's money and earnings (`econ_add_money`); when the goal is
    /// set and this crosses it, the earnings paths not done before granted
    /// as they become done, the goal moved on.
    pub fn pay_prize(&mut self, c: usize, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, amount: u32, s: &mut Session, draw: &mut dyn FnMut() -> u32) {
        s.total = s.total.wrapping_add(amount);
        let earned = self.money(c).1 as u32;
        if s.earnings_goal == 0 || earned.wrapping_add(amount) < s.earnings_goal {
            self.add_money(c, amount as i32);
            return;
        }
        let before: [bool; 3] = std::array::from_fn(|p| self.path_done(c, t, slot, p, 3));
        self.add_money(c, amount as i32);
        s.earnings_goal = self.next_earnings_goal(c, t);
        for (peak, was) in before.into_iter().enumerate() {
            if !was && self.path_done(c, t, slot, peak, 3) {
                self.grant_path(c, t, slot, peak, 3, s, draw);
            }
        }
    }

    /// `reward_event_result` (`0x159258`) in full, in World Circuit, its
    /// PDA's messages too (`0x1E1E18`, `0x1E1C58`, `0x1E23B8`, below):
    /// the event's path
    /// and peak (the peak challenges' by their type); a first gold or
    /// platinum (the record's gold count still 0) grants the event's
    /// milestone (types 0–3 17 + peak, 4 20 + peak, 5 23 + peak, 6–8 26 +
    /// peak, 9–11 29 + peak); a medal no better than the one held recorded
    /// and half the prize paid; a better one the full prize, recorded, and
    /// the path's milestone when that made the path done; the mountain's
    /// milestone when mastered. With a medal, the path's list walked: every
    /// race or trick event before its rival challenge with a medal clears
    /// the path's rival-challenge notice (`+0x278` bits 6–8 for the race
    /// path by peak, 9–11 for the freestyle path), and the rival challenge
    /// with one too the peak-challenge notice (bits 14–16, 17–19). Returns
    /// the prize paid (the Reward interface's `+0x10`). The messages: a peak
    /// challenge's bronze or silver its word to come
    /// ([`Profile::mail_challenge_pending`]); the walk ending at the list's
    /// end, or at an event without a medal before the rival challenge, the
    /// peak's rival reminder ([`Profile::mail_rival_reminder`]); the events
    /// before it all with a medal, its reminders done
    /// ([`Profile::mail_rival_done`]).
    #[allow(clippy::too_many_arguments)]
    pub fn event_result_full(&mut self, c: usize, econ: &Economy, t: &RewardTables, slot: &dyn Fn(i32, u8) -> usize, at: EventAt, medal: u8, s: &mut Session, draw: &mut dyn FnMut() -> u32) -> u32 {
        let ty = at.event_type;
        let path = t.path_of(ty, at.event);
        let peak = match ty {
            6 | 9 => 0,
            7 | 10 => 1,
            8 | 11 => 2,
            _ => t.event_peak(at.event),
        };
        let p = peak.clamp(0, 2) as usize;
        let rec = at.slot;
        let held = self.medal_at(c, rec);
        let mut prize = econ.prize(medal, at.event, ty);
        let milestone = match ty {
            0..=3 => Some(17 + peak),
            4 => Some(20 + peak),
            5 => Some(23 + peak),
            6..=8 => Some(26 + peak),
            9..=11 => Some(29 + peak),
            _ => None,
        };
        if medal < 2 {
            if rec < 26
                && u16::from_le_bytes([self.record(c)[0xAD0 + 8 * rec + 2], self.record(c)[0xAD0 + 8 * rec + 3]]) == 0
                && let Some(m) = milestone
            {
                self.grant_milestone(c, t, slot, m as u32, s, draw);
            }
        } else if (6..12).contains(&ty) && (medal == 2 || medal == 3) {
            // `0x1E1E18` with silver (2) or bronze (3).
            self.mail_challenge_pending(c, ty, medal == 2);
        }
        if !reward_meets(held, medal) {
            self.set_medal(c, rec, ty, at.peak, medal);
            prize >>= 1;
            self.pay_prize(c, t, slot, prize, s, draw);
        } else {
            let before = path.is_some_and(|q| self.path_done(c, t, slot, p, q));
            self.pay_prize(c, t, slot, prize, s, draw);
            self.set_medal(c, rec, ty, at.peak, medal);
            if let Some(q) = path
                && self.path_done(c, t, slot, p, q)
                && !before
            {
                self.grant_path(c, t, slot, p, q, s, draw);
            }
        }
        if self.mountain_mastered(c, t, slot) && !self.milestone_granted(c, 0) {
            self.grant_milestone(c, t, slot, 0, s, draw);
        }
        if medal == 0xFF {
            return prize;
        }
        let Some(q) = path else { return prize };
        let (mut rival_seen, mut events_done, mut all_done) = (false, true, true);
        for &(et, e) in &t.paths[p][q] {
            if et < 0 {
                self.mail_rival_reminder(c, p as i32, draw);
                break;
            }
            let m = self.medal_at(c, slot(i32::from(e), et as u8));
            if (4..6).contains(&et) {
                rival_seen = true;
                if m == 0xFF {
                    all_done = false;
                    break;
                }
            } else if m == 0xFF {
                if !rival_seen {
                    self.mail_rival_reminder(c, p as i32, draw);
                    events_done = false;
                    all_done = false;
                }
                break;
            }
        }
        let base = if q == 0 { 0 } else { 3 };
        if events_done {
            self.set_flag_bits(c, 1 << (6 + base + p));
            self.mail_rival_done(c, p as i32);
        }
        if all_done {
            self.set_flag_bits(c, 1 << (14 + base + p));
        }
        prize
    }
}

impl RewardTables {
    /// `0x153400`: a peak's collectibles in all.
    pub fn peak_collectibles_total(&self, peak: usize) -> i32 {
        (0..22).filter(|&e| self.event_peak(e as i32) == peak as i32).map(|e| self.collectible_totals.get(e).copied().unwrap_or(0)).sum()
    }

    /// `0x1543D8`: a peak's big challenges in all (those whose event is
    /// one of the peak's 22).
    pub fn peak_challenges_total(&self, peak: usize) -> i32 {
        self.challenge_events.iter().filter(|&&e| (0..22).contains(&e) && self.event_peak(e) == peak as i32).count() as i32
    }
}

fn tier(thresholds: &[i32; 4], count: i32) -> i32 {
    thresholds.iter().position(|&t| t <= count).map_or(-1, |k| k as i32)
}
