//! The outfit file cache (`BoltFileIndexManager`, the FEModule's `+0x1A70`;
//! `docs/code/fe-screens-1.md`, *The outfit file cache*, read 2026-10-14
//! from `boltcache_request` `0x19DA48`, `boltcache_tick` `0x19D288`,
//! `boltcache_start_oldest` `0x19D178`, `boltcache_queue_models`
//! `0x19DF58`, `boltcache_start_load` `0x19D8F0`, `boltcache_make_room`
//! `0x19D5B0`, `boltcache_free_entry` `0x19D3E8`, `boltcache_release`
//! `0x19DC58`): ten characters' 256 entries, the rider views' part and
//! texture files read one at a time, a file's room made within 10,000,000
//! bytes by clearing idle ones.
//!
//! The reads are the IOP's: one started on a tick is taken as ended by the
//! cache's next tick (the drive's own time is the console's: the PC's files
//! are there at once). A file's size is its unpacked one (the extraction
//! keeps no packed size), counted from its read's start.

/// An entry's state (`+0x00`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum State {
    /// 0: idle (its data may still be held).
    #[default]
    Idle,
    /// 1: loaded.
    Loaded,
    /// 2: reading.
    Reading,
    /// 3: queued.
    Queued,
}

/// A file's entry (0x120 bytes).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct Entry {
    state: State,
    /// `+0x04`: the file's name (empty: a free entry).
    name: String,
    /// `+0x104`: the data held (from the read's start).
    data: bool,
    /// `+0x10C`: read asynchronously.
    asynchronous: bool,
    /// `+0x110`: the kind (8 the part files, 0xB the textures, 9 the
    /// shop's).
    kind: u8,
    /// `+0x114`: the references.
    refs: i32,
    /// `+0x118`: the data's size.
    size: u32,
    /// `+0x11C`: the stamp (0 not yet ordered).
    stamp: u32,
    /// The cache tick its read started on.
    read_at: u64,
}

/// Characters and entries a character (`+character × 0x12000 + entry ×
/// 0x120`).
const CHARACTERS: usize = 10;
const ENTRIES: usize = 256;
/// The most its files may hold (`boltcache_make_room`: past 9,999,999).
const LIMIT: u64 = 10_000_000;

/// The cache.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OutfitCache {
    entries: Vec<Vec<Entry>>,
    /// `+0xB4000`: the bytes held; `+0xB4004` the reads pending;
    /// `+0xB4008` each character's next stamp (from 1).
    total: u64,
    pending: i32,
    stamps: [u32; CHARACTERS],
    /// The cache's ticks so far (a read ends on a later one).
    ticks: u64,
}

impl Default for OutfitCache {
    /// `boltcache_reset` (`0x19CEA0`): every entry cleared, the totals 0,
    /// the stamps 1.
    fn default() -> OutfitCache {
        OutfitCache { entries: vec![vec![Entry::default(); ENTRIES]; CHARACTERS], total: 0, pending: 0, stamps: [1; CHARACTERS], ticks: 0 }
    }
}

impl OutfitCache {
    fn entry(&mut self, c: usize, e: usize) -> &mut Entry {
        &mut self.entries[c][e]
    }

    /// `boltcache_find` (`0x19D460`): an entry of the character by its
    /// name, case and all.
    fn find(&self, c: usize, name: &str) -> Option<usize> {
        self.entries[c].iter().position(|e| !e.name.is_empty() && e.name == name)
    }

    /// `boltcache_free_entry` (`0x19D3E8`): the first idle entry holding
    /// nothing, else the idle one with the oldest stamp (a later one at the
    /// same stamp not taken).
    fn free_entry(&self, c: usize) -> Option<usize> {
        let mut best: Option<(usize, u32)> = None;
        for (k, e) in self.entries[c].iter().enumerate() {
            if e.state != State::Idle {
                continue;
            }
            if !e.data {
                return Some(k);
            }
            if best.is_none_or(|(_, s)| s > e.stamp) {
                best = Some((k, e.stamp));
            }
        }
        best.map(|b| b.0)
    }

    /// `boltcache_clear` (`0x19D4F0`): the entry emptied, its data no
    /// longer counted.
    fn clear(&mut self, c: usize, e: usize) {
        let entry = self.entry(c, e);
        let held = if entry.data { u64::from(entry.size) } else { 0 };
        *entry = Entry::default();
        self.total = self.total.saturating_sub(held);
    }

    /// `boltcache_make_room` (`0x19D5B0`): while `size` more would pass
    /// 9,999,999, the other characters' idle unreferenced entries with data
    /// cleared in order, then this one's, the oldest stamp first.
    fn make_room(&mut self, c: usize, size: u32) {
        let over = |total: u64| total + u64::from(size) >= LIMIT;
        if !over(self.total) {
            return;
        }
        for other in (0..CHARACTERS).filter(|&o| o != c) {
            for k in 0..ENTRIES {
                let e = &self.entries[other][k];
                if e.data && e.refs == 0 && e.state == State::Idle {
                    self.clear(other, k);
                    if !over(self.total) {
                        return;
                    }
                }
            }
        }
        loop {
            let mut best: Option<(usize, u32)> = None;
            for (k, e) in self.entries[c].iter().enumerate() {
                if e.data && e.state == State::Idle && e.refs == 0 && best.is_none_or(|(_, s)| s > e.stamp) {
                    best = Some((k, e.stamp));
                }
            }
            let Some((k, _)) = best else { return };
            self.clear(c, k);
            if !over(self.total) {
                return;
            }
        }
    }

    /// `boltcache_start_load` (`0x19D8F0`): room made for the file, its
    /// size counted; a synchronous one read at once (loaded), an
    /// asynchronous one reading, one more read pending.
    fn start_load(&mut self, c: usize, e: usize, size: &dyn Fn(&str) -> u32) {
        let bytes = size(&self.entries[c][e].name);
        self.make_room(c, bytes);
        self.total += u64::from(bytes);
        let ticks = self.ticks;
        let entry = self.entry(c, e);
        entry.data = true;
        entry.size = bytes;
        if entry.asynchronous {
            entry.state = State::Reading;
            entry.read_at = ticks;
            self.pending += 1;
        } else {
            entry.state = State::Loaded;
        }
    }

    /// `boltcache_request` (`0x19DA48`): character `c`'s file `name` of
    /// `kind`, read asynchronously or not, ordered now or (`unordered`)
    /// by the queue's sort; one more reference. Found: a new stamp (0
    /// unordered); a synchronous ask waits out its read or reads it now,
    /// loaded; an asynchronous one on an idle entry makes it loaded.
    /// Not found: an entry taken and cleared, its load started at once when
    /// ordered and synchronous or nothing reads, else queued. Its index,
    /// or `None` with none free.
    pub fn request(&mut self, c: usize, name: &str, kind: u8, asynchronous: bool, unordered: bool, size: &dyn Fn(&str) -> u32) -> Option<usize> {
        let c = c.min(CHARACTERS - 1);
        let stamp = |s: &mut [u32; CHARACTERS]| {
            if unordered {
                0
            } else {
                s[c] += 1;
                s[c] - 1
            }
        };
        let Some(k) = self.find(c, name) else {
            let k = self.free_entry(c)?;
            self.clear(c, k);
            let st = stamp(&mut self.stamps);
            let entry = self.entry(c, k);
            entry.stamp = st;
            entry.name = name.to_string();
            entry.kind = kind;
            entry.asynchronous = asynchronous;
            entry.refs += 1;
            if !unordered && (!asynchronous || self.pending < 1) {
                self.start_load(c, k, size);
            } else {
                self.entry(c, k).state = State::Queued;
            }
            return Some(k);
        };
        let st = stamp(&mut self.stamps);
        self.entry(c, k).stamp = st;
        if !asynchronous {
            self.entry(c, k).asynchronous = false;
            match self.entries[c][k].state {
                // `0x3DF528`: the read waited out (not counted off).
                State::Reading => {}
                State::Queued => self.start_load(c, k, size),
                _ => {}
            }
            self.entry(c, k).state = State::Loaded;
        } else if self.entries[c][k].state == State::Idle {
            self.entry(c, k).state = State::Loaded;
        }
        self.entry(c, k).refs += 1;
        Some(k)
    }

    /// `boltcache_release` (`0x19DC58`): one reference fewer; at none a
    /// read that has ended taken in (one still running stays reading), then
    /// an entry without data cleared, one with data idle.
    pub fn release(&mut self, c: usize, e: usize) {
        let c = c.min(CHARACTERS - 1);
        let ticks = self.ticks;
        let entry = self.entry(c, e);
        entry.refs -= 1;
        if entry.refs >= 1 {
            return;
        }
        if entry.state == State::Reading {
            if entry.read_at >= ticks {
                return;
            }
            entry.asynchronous = false;
            entry.state = State::Idle;
            self.pending -= 1;
        }
        if self.entries[c][e].data {
            self.entry(c, e).state = State::Idle;
        } else {
            self.clear(c, e);
        }
    }

    /// `boltcache_ready` (`0x19E270`): the entry loaded.
    pub fn ready(&self, c: usize, e: usize) -> bool {
        self.entries[c.min(CHARACTERS - 1)][e].state == State::Loaded
    }

    /// `boltcache_queue_models` (`0x19DF58`) and `boltcache_queue_textures`
    /// (`0x19E0A8`): the character's queued entries of `kind` without a
    /// stamp, by name (case ignored; the comparators `0x19DD48`,
    /// `0x19DE50`), each given the next stamp and started while nothing
    /// reads.
    pub fn queue(&mut self, c: usize, kind: u8, size: &dyn Fn(&str) -> u32) {
        let c = c.min(CHARACTERS - 1);
        let first = |e: &Entry| e.state == State::Queued && e.kind == kind && e.stamp == 0;
        let mut order: Vec<usize> = (0..ENTRIES).collect();
        order.sort_by(|&a, &b| {
            let (ea, eb) = (&self.entries[c][a], &self.entries[c][b]);
            first(eb).cmp(&first(ea)).then_with(|| ea.name.to_ascii_lowercase().cmp(&eb.name.to_ascii_lowercase())).then(a.cmp(&b))
        });
        for k in order {
            let e = &self.entries[c][k];
            if e.stamp != 0 || e.kind != kind {
                return;
            }
            self.entries[c][k].stamp = self.stamps[c];
            self.stamps[c] += 1;
            if self.pending < 1 && self.entries[c][k].state == State::Queued {
                self.start_load(c, k, size);
            }
        }
    }

    /// `boltcache_start_oldest` (`0x19D178`): the character's queued entry
    /// with the oldest stamp (a later one at stamp 0, or older, taking its
    /// place), else the first other character's in turn, started.
    fn start_oldest(&mut self, c: usize, size: &dyn Fn(&str) -> u32) {
        let pick = |list: &[Entry]| {
            let mut best: Option<(usize, u32)> = None;
            for (k, e) in list.iter().enumerate() {
                if e.state == State::Queued && best.is_none_or(|(_, s)| s == 0 || s > e.stamp) {
                    best = Some((k, e.stamp));
                }
            }
            best.map(|b| b.0)
        };
        if let Some(k) = pick(&self.entries[c]) {
            self.start_load(c, k, size);
            return;
        }
        for other in (0..CHARACTERS).filter(|&o| o != c) {
            if let Some(k) = pick(&self.entries[other]) {
                self.start_load(other, k, size);
                return;
            }
        }
    }

    /// `boltcache_tick` (`0x19D288`, from `femodule_tick` before the views'
    /// tick): each entry in turn: a read that has ended taken in (loaded
    /// with references, else idle), one read fewer, and with none left the
    /// oldest queued one started; a queued entry started while nothing
    /// reads (at once when synchronous).
    pub fn tick(&mut self, size: &dyn Fn(&str) -> u32) {
        self.ticks += 1;
        for c in 0..CHARACTERS {
            for k in 0..ENTRIES {
                let e = &self.entries[c][k];
                if e.asynchronous && e.state == State::Reading {
                    if e.read_at < self.ticks {
                        let refs = e.refs;
                        let entry = self.entry(c, k);
                        entry.state = if refs == 0 { State::Idle } else { State::Loaded };
                        entry.asynchronous = false;
                        self.pending -= 1;
                        if self.pending < 1 {
                            self.start_oldest(c, size);
                        }
                    }
                } else if self.pending < 1 && e.state == State::Queued {
                    self.start_load(c, k, size);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rider's files are read one a tick in name order, and asked for
    /// again once released they are there at once.
    #[test]
    fn one_file_a_tick() {
        let mut cache = OutfitCache::default();
        let size = |_: &str| 1000;
        let a = cache.request(3, "b.mpf", 8, true, true, &size).unwrap();
        let b = cache.request(3, "a.mpf", 8, true, true, &size).unwrap();
        cache.queue(3, 8, &size);
        // `a.mpf` first by name.
        assert!(!cache.ready(3, a) && !cache.ready(3, b));
        cache.tick(&size);
        assert!(cache.ready(3, b) && !cache.ready(3, a));
        cache.tick(&size);
        assert!(cache.ready(3, a));
        cache.release(3, a);
        cache.release(3, b);
        let again = cache.request(3, "a.mpf", 8, true, true, &size).unwrap();
        assert_eq!(again, b);
        assert!(cache.ready(3, again));
    }

    /// Past the limit the other characters' idle files go first.
    #[test]
    fn room_made() {
        let mut cache = OutfitCache::default();
        let big = |_: &str| 6_000_000;
        let a = cache.request(0, "a.mpf", 8, false, false, &big).unwrap();
        cache.release(0, a);
        let b = cache.request(1, "b.mpf", 8, false, false, &big).unwrap();
        assert!(cache.ready(1, b));
        assert_eq!(cache.find(0, "a.mpf"), None);
    }
}
