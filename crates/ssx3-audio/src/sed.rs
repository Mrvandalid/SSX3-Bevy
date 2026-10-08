//! EA's speech library (`0x3D5FE8`–`0x3DB520`, `docs/code/speech.md`): it
//! turns a request (an event id and its argument words) into the lines to
//! play, one header's line per part. Requests wait in a queue of sixteen;
//! a channel that falls idle takes the best one, tries the event's rules in
//! a weighted random order, picks among each part's candidate lines, and on
//! the next idle frame hands the parts to the game's callback to stream.
//!
//! What the shipped data uses is followed (`ssx3_formats::speech` tests it):
//! headers by id (part kind 0), columns tested against arguments, the
//! history rings, the follow-up list, the keep flag. The branches it never
//! reaches (rule flag words, global bytes, the callbacks the game never
//! installs, channel modes, header sets and play-once lines) are described
//! in the doc and refuse here.
//!
//! The library has its own random numbers ([`Rand`]); the game seeds them
//! from its clock, so a run's choice of lines is not repeatable on the
//! console either.

use ssx3_formats::speech::{EventDb, Header, Part, Rule, flag};

/// The request queue's slots (`0x44FC5C`, 0x60 bytes each).
pub const SLOTS: usize = 16;
/// The channels the library keeps state for (`0x44FBF8`…).
pub const CHANNELS: usize = 8;
/// The most candidate lines a resolution collects (`+0x61`).
const CANDIDATES: usize = 200;
/// The most events one resolution holds (`0x450304`).
const PENDING: usize = 8;

/// The library's random numbers (`0x3DB020`, six words added with carries)
/// and their anti-repeat history (`0x3DB110`: 32 recent values with tags).
#[derive(Debug, Clone, PartialEq)]
pub struct Rand {
    w: [u32; 6],
    history: [(u16, u16); 32],
    cursor: usize,
}

impl Rand {
    /// `0x3DB2E0`: the words from a seed, the history emptied.
    pub fn seed(s: u32) -> Self {
        let mut w = [0u32; 6];
        w[0] = s.wrapping_add(s << 16).wrapping_add(0xF22D_0E56);
        for (i, k) in [0x9604_1893u32, 0x3DF3_B646, 0x40DD_E76D, 0x9732_7AE1, 0xD1A9_FBE7].into_iter().enumerate() {
            w[i + 1] = w[i].wrapping_add(k);
        }
        Rand { w, history: [(0xFFFF, 0xFFFF); 32], cursor: 0 }
    }

    /// `0x3DB020`: the next word. Each word but the counter (`w[5]`) takes
    /// the one after it plus the carry out of that addition; the counter
    /// counts, and when it wraps the others step by one in turn.
    pub fn word(&mut self) -> u32 {
        let w = &mut self.w;
        let a = w[5].wrapping_add(w[4]);
        let c = u32::from(a < w[5] || a < w[4]);
        let b = a.wrapping_add(w[3]).wrapping_add(c);
        let c = u32::from(b < w[3]);
        let d = b.wrapping_add(w[2]).wrapping_add(c);
        let c = u32::from(d < w[2]);
        let e = d.wrapping_add(w[1]).wrapping_add(c);
        let c = u32::from(e < w[1]);
        let f = e.wrapping_add(w[0]).wrapping_add(c);
        (w[4], w[3], w[2], w[1], w[0]) = (a, b, d, e, f);
        w[5] = w[5].wrapping_add(1);
        if w[5] == 0 {
            for i in (0..5).rev() {
                w[i] = w[i].wrapping_add(1);
                if w[i] != 0 {
                    break;
                }
            }
        }
        w[0]
    }

    /// The top half of a draw scaled to `0..n` (the EE's 32-bit product).
    fn scaled(&mut self, n: i32) -> u32 {
        (self.word() >> 16).wrapping_mul(n as u32) >> 16
    }

    /// `0x3DB110`: a number below `n`. Untagged, one draw. Tagged, a first
    /// draw is made and dropped, then draws are made until one is not among
    /// the last min(n / 2, 10) values of the same tag in the history (32
    /// tries at most, keeping the one seen longest ago); that value goes
    /// into the history, but the last draw is what comes back.
    pub fn below(&mut self, n: i32, tag: Option<u16>) -> u32 {
        let first = self.scaled(n);
        let Some(tag) = tag else { return first };
        let depth = (n / 2).min(10);
        let (mut kept, mut kept_age, mut tries) = (first, -1i32, 0);
        loop {
            let draw = self.scaled(n);
            tries += 1;
            let (mut at, mut seen, mut scanned, mut found) = (self.cursor, 0, 0, -1i32);
            loop {
                let mut stop = false;
                if seen < depth {
                    let (value, t) = self.history[at];
                    if t == tag {
                        seen += 1;
                        if u32::from(value) == draw {
                            stop = true;
                            found = seen - 1;
                        }
                    }
                } else {
                    stop = true;
                }
                at = (at + 31) % 32;
                scanned += 1;
                if stop || scanned >= 33 {
                    break;
                }
            }
            let done = found == -1;
            if done || kept_age < found {
                kept = draw;
                if !done {
                    kept_age = found;
                }
            }
            if done || tries >= 32 {
                self.cursor = (self.cursor + 1) % 32;
                self.history[self.cursor] = (kept as u16, tag);
                return draw;
            }
        }
    }
}

/// A loaded header and its history ring (the cursor and `+6` bytes the
/// library keeps inside the header's memory).
#[derive(Debug, Clone, PartialEq)]
pub struct Bank {
    pub header: Header,
    ring: Vec<u8>,
    cursor: u8,
}

impl Bank {
    pub fn new(header: Header) -> Self {
        let ring = vec![0xFF; usize::from(header.history)];
        Bank { header, ring, cursor: 0 }
    }

    /// `0x3D6980`: how recently a line played (1 the last; 0 not in the
    /// ring, or no ring).
    fn recency(&self, line: usize) -> usize {
        let h = self.ring.len();
        let mut c = usize::from(self.cursor);
        for n in 0..h {
            c = if c == 0 { h - 1 } else { c - 1 };
            if usize::from(self.ring[c]) == line {
                return n + 1;
            }
        }
        0
    }

    /// `0x3D6A38`: a line played goes into the ring.
    fn remember(&mut self, line: usize) {
        let h = self.ring.len();
        if h == 0 {
            return;
        }
        let c = usize::from(self.cursor);
        if c < h {
            self.ring[c] = line as u8;
        }
        self.cursor = if c + 1 < h { (c + 1) as u8 } else { 0 };
    }

    /// `0x3DB388`: a line's place in the `.dat` (its offset to the next
    /// line's, or to the end).
    fn place(&self, line: usize) -> Option<(u32, u32)> {
        let h = &self.header;
        let start = h.lines.get(line)?.offset;
        let end = h.lines.get(line + 1).map_or(h.dat_size(), |l| l.offset);
        Some((start, end.wrapping_sub(start)))
    }
}

/// A queued request (`0x44FC5C` + 0x60 × slot).
#[derive(Debug, Clone, PartialEq)]
struct Slot {
    channel: u8,
    /// `+0`, `+4`: the library's clock when queued, and how many came
    /// before it in the same clock tick.
    time: u32,
    seq: u16,
    /// `+8`, `+0xA`: a follow-up request chained to another (flag bit 5;
    /// none on the disc).
    follow_up: bool,
    next: Option<usize>,
    event: usize,
    /// `+0x10`: the handle, then the arguments (twenty words).
    words: [u32; 20],
}

/// One part chosen: the header (its index among the loaded ones) and the
/// line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub bank: usize,
    pub line: usize,
}

/// An event resolved and waiting to play (`0x45048C` + 0x5C each).
#[derive(Debug, Clone, PartialEq)]
struct Resolved {
    words: [u32; 20],
    parts: Vec<Pick>,
}

/// A part handed to the game to play (`0x3D9380`'s record for the
/// callback): the header and line, the line's place in its `.dat`, and the
/// request's handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Played {
    pub pick: Pick,
    pub offset: u32,
    pub size: u32,
    pub handle: u32,
}

/// A part being resolved (the 8-byte entries of `0x3D8BD8`'s buffer): its
/// header, its first candidate and their count, the one picked.
#[derive(Debug, Clone, Copy, Default)]
struct Entry {
    bank: usize,
    first: usize,
    count: usize,
    pick: usize,
}

/// The library's state.
#[derive(Debug, Clone)]
pub struct Library {
    pub db: EventDb,
    /// The channel the database was registered for (`0x3D6210`).
    channel: u8,
    pub banks: Vec<Bank>,
    pub rand: Rand,
    slots: [Option<Slot>; SLOTS],
    /// Per channel: requests waiting (`0x44FBF8`), the last one queued
    /// (`0x44FC18`) and the last that wasn't a follow-up (`0x44FC38`).
    waiting: [i32; CHANNELS],
    last: [Option<usize>; CHANNELS],
    last_main: [Option<usize>; CHANNELS],
    /// gp+0x1768, gp+0x176C: the clock of the last request and its count
    /// within that tick.
    last_time: u32,
    seq: u16,
    /// Per channel (`0x450260`): the handle of the last event played and how
    /// many times in a row (`0xFFFF` in the id: none yet).
    played: [(u32, u32); CHANNELS],
    /// The resolution waiting to play (`0x450300`: its channel; at most
    /// eight events).
    pending: Option<(u8, Vec<Resolved>)>,
}

impl Library {
    /// `0x3D6390` and the registrations: the database for a channel, the
    /// headers in load order, the generator seeded.
    pub fn new(db: EventDb, channel: u8, headers: Vec<Header>, seed: u32) -> Self {
        Library {
            db,
            channel,
            banks: headers.into_iter().map(Bank::new).collect(),
            rand: Rand::seed(seed),
            slots: Default::default(),
            waiting: [0; CHANNELS],
            last: [None; CHANNELS],
            last_main: [None; CHANNELS],
            last_time: 0,
            seq: 0,
            played: [(0xFFFF, 0); CHANNELS],
            pending: None,
        }
    }

    /// `0x3D7B58`: a request's handle (the database's key bytes, the id).
    pub fn handle(a: u8, b: u8, id: u16) -> u32 {
        u32::from(a) << 24 | u32::from(b) << 16 | u32::from(id)
    }

    /// `0x3D6C60`: the event a handle names, when its key bytes are the
    /// database's.
    fn event(&self, handle: u32) -> Option<usize> {
        ((handle >> 24) as u8 == self.db.key.0 && (handle >> 16) as u8 == self.db.key.1).then(|| self.db.find(handle as u16)).flatten()
    }

    /// `0x3D68A0`: a header's index by its id (the first loaded).
    pub fn bank(&self, id: u16) -> Option<usize> {
        self.banks.iter().position(|b| b.header.id == id)
    }

    /// Requests waiting on a channel.
    pub fn waiting(&self, channel: usize) -> i32 {
        self.waiting[channel]
    }

    /// The function at gp+0x1754 (`0x3D7240` → `0x3D6F68`): a request, the
    /// handle and up to nineteen argument words, at the library's clock
    /// `now`. It is taken with the event's probability (a draw), into a
    /// free slot, else one whose request is older than its event's limit,
    /// else one of the channel's of no higher priority; false if none.
    pub fn say(&mut self, handle: u32, args: &[u32], now: u32) -> bool {
        let Some(e) = self.event(handle) else { return false };
        let ev = &self.db.events[e];
        let ch = usize::from(self.channel);
        let follow_up = ev.flags & flag::FOLLOW_UP != 0;
        let (priority, chain) = if follow_up {
            let (Some(main), Some(last)) = (self.last_main[ch], self.last[ch]) else { return false };
            let Some(s) = self.slots[main].as_ref() else { return false };
            (self.db.events[s.event].priority, Some((main, last)))
        } else {
            let r = self.rand.below(100, None) as u8 as i8;
            if (ev.probability as i8) < r {
                return false;
            }
            (ev.priority, None)
        };
        let Some(slot) = self.allocate(priority, ch, chain.map(|c| c.0), now) else {
            if let Some((main, _)) = chain {
                self.free(main);
            }
            return false;
        };
        self.seq = if now == self.last_time { self.seq.wrapping_add(1) } else { 0 };
        let mut words = [0u32; 20];
        words[0] = handle;
        for (w, a) in words[1..].iter_mut().zip(args) {
            *w = *a;
        }
        self.slots[slot] = Some(Slot { channel: ch as u8, time: now, seq: self.seq, follow_up, next: None, event: e, words });
        if let Some((_, last)) = chain {
            if let Some(s) = self.slots[last].as_mut() {
                s.next = Some(slot);
            }
        } else {
            self.waiting[ch] += 1;
            self.last_main[ch] = Some(slot);
        }
        self.last[ch] = Some(slot);
        self.last_time = now;
        true
    }

    /// `0x3D6DF0`: a slot for a new request: a free one; else the first
    /// whose request has waited longer than its event allows (freed); else
    /// the first of the channel's whose event's priority is no higher
    /// (dropped). `keep` is a follow-up's head, never taken.
    fn allocate(&mut self, priority: u16, ch: usize, keep: Option<usize>, now: u32) -> Option<usize> {
        if let Some(i) = self.slots.iter().position(Option::is_none) {
            return Some(i);
        }
        let stale = (0..SLOTS).find(|&i| {
            let s = self.slots[i].as_ref().expect("every slot in use");
            let max = self.db.events[s.event].max_age;
            !s.follow_up && max != 0 && now.wrapping_sub(s.time) > u32::from(max) && Some(i) != keep
        });
        if let Some(i) = stale {
            self.free(i);
            return Some(i);
        }
        let lower = (0..SLOTS).find(|&i| {
            let s = self.slots[i].as_ref().expect("every slot in use");
            !s.follow_up && self.db.events[s.event].priority <= priority && usize::from(s.channel) == ch && Some(i) != keep
        })?;
        let c = usize::from(self.slots[lower].take().expect("in use").channel);
        self.waiting[c] -= 1;
        Some(lower)
    }

    /// `0x3D7788`: a request leaves the queue with its chain of follow-ups
    /// (a follow-up itself is never freed alone).
    fn free(&mut self, i: usize) {
        let Some(s) = self.slots.get(i).and_then(Option::as_ref) else { return };
        if s.follow_up {
            return;
        }
        let (ch, mut next) = (usize::from(s.channel), s.next);
        self.slots[i] = None;
        if self.last_main[ch] == Some(i) {
            self.last_main[ch] = None;
        }
        if self.last[ch] == Some(i) {
            self.last[ch] = None;
        }
        while let Some(j) = next.filter(|&j| j < SLOTS) {
            match self.slots[j].as_ref() {
                Some(f) if f.follow_up => {
                    if self.last[ch] == Some(j) {
                        self.last[ch] = None;
                    }
                    next = f.next;
                    self.slots[j] = None;
                }
                _ => next = None,
            }
        }
        self.waiting[ch] = (self.waiting[ch] - 1).max(0);
    }

    /// `0x3D72B0`: the request a channel plays next: of its own (not
    /// follow-ups), those whose event is in `only` if given, the highest
    /// priority, then the newest (the least age, then the latest in its
    /// tick). Requests older than their event allows are freed on the way.
    fn best(&mut self, only: Option<&[u16]>, ch: usize, now: u32) -> Option<usize> {
        let (mut best, mut best_age, mut best_priority, mut best_seq) = (None, u32::MAX, 0u16, 0u16);
        for i in 0..SLOTS {
            let Some(s) = self.slots[i].as_ref() else { continue };
            if usize::from(s.channel) != ch || s.follow_up {
                continue;
            }
            let ev = &self.db.events[s.event];
            let wanted = only.is_none_or(|ids| ids.contains(&ev.id));
            let age = now.wrapping_sub(s.time);
            if ev.max_age != 0 && age > u32::from(ev.max_age) {
                self.free(i);
                continue;
            }
            let p = ev.priority;
            if wanted && (best_priority < p || (p == best_priority && (age < best_age || (age == best_age && best_seq < s.seq)))) {
                (best, best_age, best_priority, best_seq) = (Some(i), age, p, s.seq);
            }
        }
        best
    }

    /// `0x3D75A0`: the next request, preferring the follow-up list of the
    /// event the channel played last (flag bit 4).
    fn pick(&mut self, ch: usize, now: u32) -> Option<usize> {
        let (handle, _) = self.played[ch];
        let only = (handle as u16 != 0xFFFF).then(|| self.event(handle)).flatten().map(|e| &self.db.events[e]).filter(|e| e.flags & flag::FOLLOW_UPS != 0).map(|e| e.follow_ups.clone());
        match only {
            Some(ids) => self.best(Some(ids.as_slice()), ch, now).or_else(|| self.best(None, ch, now)),
            None => self.best(None, ch, now),
        }
    }

    /// `0x3D78A8`: a request picked; the channel's requests queued before it
    /// go, unless their event keeps them (flag bit 2).
    fn purge(&mut self, picked: usize) {
        let Some(p) = self.slots[picked].as_ref() else { return };
        let (ch, time, seq) = (p.channel, p.time, p.seq);
        for i in 0..SLOTS {
            let Some(s) = self.slots[i].as_ref() else { continue };
            if i == picked || s.channel != ch || s.follow_up {
                continue;
            }
            let older = s.time < time || (s.time == time && s.seq < seq);
            if older && self.db.events[s.event].flags & flag::KEEP == 0 {
                self.free(i);
            }
        }
    }

    /// `0x3D9F40`: a resolution is waiting for this channel.
    pub fn pending(&self, channel: usize) -> bool {
        self.pending.as_ref().is_some_and(|(c, r)| usize::from(*c) == channel && !r.is_empty())
    }

    /// `0x3D7A18`: the channel's best request resolved into lines (the
    /// older ones purged, the request freed whatever comes of it); true if
    /// lines are now waiting to play.
    pub fn resolve(&mut self, channel: usize, now: u32) -> bool {
        if self.waiting[channel] == 0 {
            return false;
        }
        let Some(i) = self.pick(channel, now) else { return false };
        self.purge(i);
        self.pending = None;
        let mut j = Some(i);
        let mut got = false;
        while let Some(k) = j {
            let Some(s) = self.slots[k].as_ref() else { break };
            let (words, next) = (s.words, s.next);
            got = self.evaluate(&words);
            j = next;
            if !got {
                break;
            }
        }
        self.free(i);
        got
    }

    /// `0x3D9B00` (through `0x3D9F68`, whose fallback callback the game
    /// never sets): a request's event resolved. Refused when the channel
    /// has just played it as often in a row as it allows. The rules are
    /// tried in [`Library::rule_order`]; for each a draw against its
    /// probability, its masks against the arguments, then its parts'
    /// candidates and the picks. The first that works is recorded.
    fn evaluate(&mut self, words: &[u32; 20]) -> bool {
        let Some(e) = self.event(words[0]) else { return false };
        let ch = usize::from(self.channel);
        let ev = &self.db.events[e];
        let (last, count) = self.played[ch];
        if last as u16 == ev.id && ev.repeat_limit > 0 && i64::from(ev.repeat_limit) <= i64::from(count) {
            return false;
        }
        // `0x3DAD58` asks a callback about the event's queries; with none
        // installed every answer is unknown, which a rule's gate ignores.
        let unknown: u8 = ev.queries.iter().enumerate().filter(|(_, q)| q[1] < 20).fold(0, |m, (j, _)| m | 1u8.wrapping_shl(7u32.wrapping_sub(j as u32)));
        let order = self.rule_order(e);
        let ev = &self.db.events[e];
        if ev.flags & flag::ARG_MASKS != 0 {
            return false;
        }
        for &r in &order {
            let draw = self.rand.below(100, None);
            let rule = &self.db.events[e].rules[r];
            if draw >= u32::from(rule.probability) || !self.conditions_match(e, rule, words) {
                continue;
            }
            let Some((mut entries, cands)) = self.build(rule, words, unknown) else { continue };
            if !self.choose(&mut entries) {
                continue;
            }
            let parts = entries.iter().map(|en| Pick { bank: en.bank, line: usize::from(cands[en.pick]) }).collect();
            self.record(ch, *words, parts);
            return true;
        }
        false
    }

    /// `0x3D8800`: the order the rules are tried in: drawn by weight, each
    /// taken out once drawn, then the rules of no weight in their order.
    fn rule_order(&mut self, e: usize) -> Vec<usize> {
        let mut weights: Vec<u32> = self.db.events[e].rules.iter().map(Rule::weight).collect();
        let mut total: i32 = weights.iter().map(|&w| w as i32).sum();
        let mut order = Vec::with_capacity(weights.len());
        while total >= 1 {
            let mut r = self.rand.below(total, None) as i32;
            let mut i = 0;
            if !weights.is_empty() {
                r -= weights[0] as i32;
                if r >= 0 {
                    i = 1;
                    while i < weights.len() {
                        r -= weights[i] as i32;
                        if r < 0 {
                            break;
                        }
                        i += 1;
                    }
                }
            }
            order.push(i);
            total -= weights.get(i).map_or(0, |&w| w as i32);
            if let Some(w) = weights.get_mut(i) {
                *w = 0;
            }
        }
        order.extend(self.db.events[e].rules.iter().enumerate().filter(|(_, r)| r.weight() == 0).map(|(i, _)| i));
        order
    }

    /// `0x3D9A20`: each of the rule's masks shares a bit with its
    /// condition's argument word (a mask of 0 passes).
    fn conditions_match(&self, e: usize, rule: &Rule, words: &[u32; 20]) -> bool {
        self.db.events[e].conditions.iter().zip(&rule.masks).all(|(c, &m)| m == 0 || m & words.get(usize::from(c[1])).copied().unwrap_or(0) != 0)
    }

    /// `0x3D8BD8`: a rule's parts each given their header and candidate
    /// lines; none if the rule doesn't apply (its mode, its gate), a header
    /// is missing or a part has no line. Rules with flag words, parts of
    /// kind 2 and the global bytes (none on the disc) refuse.
    fn build(&self, rule: &Rule, words: &[u32; 20], unknown: u8) -> Option<(Vec<Entry>, Vec<u8>)> {
        if rule.parts.len() >= 13 || rule.mode == 1 || rule.mode == 3 || rule.vars != 0 {
            return None;
        }
        let (mask, value) = rule.gate;
        if value & mask & !unknown != 0 {
            return None;
        }
        let mut cands: Vec<u8> = Vec::new();
        let mut entries = Vec::with_capacity(rule.parts.len());
        for part in &rule.parts {
            let bank = match part.kind {
                0 => self.bank(part.header)?,
                1 => {
                    let sub = words.get(usize::from(part.arg)).map(|&w| w as u16)?;
                    self.banks.iter().position(|b| b.header.id == part.header && b.header.sub == sub)?
                }
                _ => return None,
            };
            let first = cands.len();
            let count = self.candidates(part, words, bank, &mut cands)?;
            entries.push(Entry { bank, first, count, pick: first });
        }
        Some((entries, cands))
    }

    /// `0x3D8418`: a part's candidate lines appended (at most 200 in all):
    /// none if a column reading an argument finds no bit of the header's
    /// mask in it; else the lines that fit the columns (`0x3D8118`) and
    /// aren't in the header's history, or failing any, the one played
    /// longest ago.
    fn candidates(&self, part: &Part, words: &[u32; 20], bank: usize, cands: &mut Vec<u8>) -> Option<usize> {
        let b = &self.banks[bank];
        for (k, &m) in b.header.masks.iter().enumerate() {
            let src = part.source(k);
            if !matches!(src, 0 | 0xFE | 0xFF) && m & words.get(usize::from(src)).copied().unwrap_or(0) == 0 {
                return Some(0);
            }
        }
        let (mut got, mut oldest, mut oldest_age) = (0, None, 0);
        for (i, line) in b.header.lines.iter().enumerate() {
            if !fits(part, words, &line.attrs)? {
                continue;
            }
            let age = b.recency(i);
            if age < 1 {
                if cands.len() < CANDIDATES {
                    cands.push(i as u8);
                    got += 1;
                }
            } else if oldest_age < age {
                (oldest, oldest_age) = (Some(i), age);
            }
        }
        if got == 0
            && let Some(i) = oldest
            && cands.len() < CANDIDATES
        {
            cands.push(i as u8);
            got = 1;
        }
        Some(got)
    }

    /// `0x3D9108`, as the disc's rules take it (no flag words): each part's
    /// pick among its candidates, a draw tagged with its header so the same
    /// header doesn't soon repeat a line; false if a part has none.
    fn choose(&mut self, entries: &mut [Entry]) -> bool {
        for en in entries.iter_mut() {
            if en.count == 0 {
                return false;
            }
            let r = self.rand.below(en.count as u8 as i8 as i32, Some(en.bank as u16));
            en.pick = en.first + (r as u8 as usize);
        }
        true
    }

    /// `0x3D9618`: the resolution kept for the channel (eight at most, one
    /// channel at a time).
    fn record(&mut self, ch: usize, words: [u32; 20], parts: Vec<Pick>) {
        let (c, list) = self.pending.get_or_insert_with(|| (ch as u8, Vec::new()));
        if usize::from(*c) == ch && list.len() < PENDING {
            list.push(Resolved { words, parts });
        }
    }

    /// `0x3D9728` (and `0x3D9380`): the channel's waiting lines handed over
    /// to play, in order; each line goes into its header's history, and the
    /// first event counts toward its run on the channel.
    pub fn play(&mut self, channel: usize) -> Vec<Played> {
        let mut out = Vec::new();
        let Some((c, list)) = self.pending.take() else { return out };
        if usize::from(c) != channel {
            return out;
        }
        for (k, r) in list.iter().enumerate() {
            for p in &r.parts {
                let Some((offset, size)) = self.banks[p.bank].place(p.line) else { continue };
                out.push(Played { pick: *p, offset, size, handle: r.words[0] });
                self.banks[p.bank].remember(p.line);
            }
            if k == 0 {
                let played = &mut self.played[channel];
                if played.0 as u16 == r.words[0] as u16 {
                    played.1 += 1;
                } else {
                    *played = (r.words[0], 1);
                }
            }
        }
        out
    }

    /// `0x3D7B90`: lines for a channel to play now: those waiting, or a
    /// request resolved on the spot.
    pub fn poll(&mut self, channel: usize, now: u32) -> Vec<Played> {
        if self.pending(channel) || self.resolve(channel, now) { self.play(channel) } else { Vec::new() }
    }
}

/// `0x3D8118`: a line fits a part when, for each of the part's columns, the
/// line's attribute is one the column allows and, if the column reads an
/// argument, a bit of that word. None (a refusal) for the flag-word and
/// global-byte sources, which the disc never uses.
fn fits(part: &Part, words: &[u32; 20], attrs: &[u8]) -> Option<bool> {
    if part.columns.len() >= 5 {
        return Some(false);
    }
    for (j, col) in part.columns.iter().enumerate() {
        let a = attrs.get(j).copied().unwrap_or(0);
        if a > 31 {
            return Some(false);
        }
        let bit = 1u32 << a;
        if bit & col.mask == 0 {
            return Some(false);
        }
        let ok = match col.source {
            0 | 0xFE => true,
            0xFF => return None,
            s => bit & words.get(usize::from(s)).copied().unwrap_or(0) != 0,
        };
        if !ok {
            return Some(false);
        }
    }
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::speech::{Column, Event, Line};

    /// Values worked by hand from `0x3DB2E0` and `0x3DB020`.
    #[test]
    fn the_generator() {
        let mut r = Rand::seed(0);
        let w0 = 0xF22D_0E56u32;
        let w1 = w0.wrapping_add(0x9604_1893);
        let w2 = w1.wrapping_add(0x3DF3_B646);
        let w3 = w2.wrapping_add(0x40DD_E76D);
        let w4 = w3.wrapping_add(0x9732_7AE1);
        let w5 = w4.wrapping_add(0xD1A9_FBE7);
        assert_eq!(r.w, [w0, w1, w2, w3, w4, w5]);
        let a = w5.wrapping_add(w4);
        let c = u32::from(a < w5 || a < w4);
        let b = a.wrapping_add(w3).wrapping_add(c);
        let d = b.wrapping_add(w2).wrapping_add(u32::from(b < w3));
        let e = d.wrapping_add(w1).wrapping_add(u32::from(d < w2));
        let f = e.wrapping_add(w0).wrapping_add(u32::from(e < w1));
        assert_eq!(r.word(), f);
        assert_eq!(r.w[5], w5.wrapping_add(1));
    }

    /// A tagged draw avoids the tag's recent values while it can.
    #[test]
    fn tagged_draws_avoid_repeats() {
        let mut r = Rand::seed(7);
        for _ in 0..50 {
            let mut last = Vec::new();
            for _ in 0..4 {
                let v = r.below(8, Some(3));
                assert!(v < 8);
                last.push(v);
            }
            // Four values with a depth of 4: each differs from the three before.
            for i in 1..4 {
                assert!(!last[..i].contains(&last[i]) || r.history.iter().filter(|h| h.1 == 3).count() >= 32);
            }
        }
    }

    fn header(id: u16, attrs: &[u8], history: u8) -> Header {
        Header {
            id,
            sub: 0xFFFF,
            history,
            size: attrs.len() as u16,
            lines: attrs.iter().enumerate().map(|(i, &a)| Line { offset: i as u32 * 256, attrs: vec![a] }).collect(),
            masks: vec![0xFF],
            ..Header::default()
        }
    }

    fn library() -> Library {
        // Event 0x2077: a silence, then a line whose attribute must be in
        // argument 1's bits; one condition on argument 1.
        let part = |h: u16, cols: Vec<Column>| {
            let mut sources = [0; 8];
            for (s, c) in sources.iter_mut().zip(&cols) {
                *s = c.source;
            }
            Part { header: h, arg: 0, kind: 0, columns: cols, sources }
        };
        let rule = |mask: u32| Rule { weight: 0x39, probability: 100, masks: vec![mask], parts: vec![part(1, vec![]), part(2, vec![Column { source: 1, value: 0xFF, mask: 0xFF }])], ..Rule::default() };
        let ev = Event { id: 0x2077, max_age: 200, priority: 600, probability: 100, conditions: vec![[0xFF, 1, 4]], rules: vec![rule(1), rule(2)], ..Event::default() };
        let db = EventDb { key: (1, 0), events: vec![ev] };
        Library::new(db, 0, vec![header(1, &[0], 0), header(2, &[0, 1, 0, 1], 4)], 1)
    }

    #[test]
    fn a_request_resolves_and_plays() {
        let mut lib = library();
        let h = Library::handle(1, 0, 0x2077);
        assert!(!lib.say(Library::handle(1, 0, 0x2078), &[1], 0));
        assert!(lib.say(h, &[2], 10));
        assert_eq!(lib.waiting(0), 1);
        let played = lib.poll(0, 11);
        assert_eq!(played.len(), 2);
        assert_eq!(played[0].pick, Pick { bank: 0, line: 0 });
        // Argument 1 = 2: only attribute 1, lines 1 and 3.
        assert!(matches!(played[1].pick.line, 1 | 3));
        assert_eq!(played[1].offset, played[1].pick.line as u32 * 256);
        assert_eq!(lib.waiting(0), 0);
        // The other line next, the history keeping the first out.
        assert!(lib.say(h, &[2], 20));
        let again = lib.poll(0, 21);
        assert_ne!(again[1].pick.line, played[1].pick.line);
    }

    #[test]
    fn requests_expire_and_the_newest_plays() {
        let mut lib = library();
        let h = Library::handle(1, 0, 0x2077);
        assert!(lib.say(h, &[1], 0));
        // Past 200 ticks it is dropped when looked at.
        assert!(!lib.resolve(0, 201));
        assert_eq!(lib.waiting(0), 0);
        assert!(lib.say(h, &[1], 300));
        assert!(lib.say(h, &[1], 301));
        assert_eq!(lib.waiting(0), 2);
        // The newer one is picked and the older purged (no keep flag).
        assert!(lib.resolve(0, 302));
        assert_eq!(lib.waiting(0), 0);
    }

    #[test]
    fn a_speaker_with_no_rule_says_nothing() {
        let mut lib = library();
        assert!(lib.say(Library::handle(1, 0, 0x2077), &[4], 0));
        assert!(lib.poll(0, 1).is_empty());
        assert_eq!(lib.waiting(0), 0);
    }
}
