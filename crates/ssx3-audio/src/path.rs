//! EA's PATH interactive music engine (`0x3CF780`–`0x3D5FE0`, "V4.04.10";
//! `docs/code/sound.md`, *PATH*), playing one map on the game's streams.
//!
//! The engine keeps, per stream slot, the node it last queued and picks the
//! next segment from that node's branches by the stream's control value
//! (the game's music intensity), the loop counter or a random value; it
//! runs the events the game posts (its cues), which branch, wait, save and
//! return to places, and fade. What it queues goes to a [`Platform`]: the
//! game's `pathxSND` layer (`0x2ADCF0`–`0x2AF5D0`) over EA's sound driver,
//! here the port's mixer.
//!
//! Time is PATH's clock, milliseconds from the 60 Hz timer (`pathx_time_ms`
//! `0x2AF098`: count × 1000 / 60). The service runs in two passes: the main
//! one 12 times a second (EA's periodic list, every 5 timer ticks), which
//! runs the events and serves the normal streams, and the sound driver's,
//! 100 times a second, which serves the low-latency ones (lookahead under
//! 50 ms). The clock only moves at the timer's ticks, so a driver pass on
//! every tick sees every clock value the game's 100 Hz passes see.
//!
//! Only one instance (one map) plays at a time in the game's music, so the
//! instance bits of the actions' slot words and the event slots of the
//! posted numbers aren't modelled.

use ssx3_formats::path_map::{Action, Map, Node};

/// The leads (ms) by which a pass looks past the lookahead: the instance's
/// `+0x0C` (main pass) and `+0x10` (driver pass).
pub const MAIN_LEAD: u32 = 50;
pub const DRIVER_LEAD: u32 = 10;

/// A service pass (`path_service` `0x3D4C78`, from `0x3D5018` on EA's
/// periodic list and `0x3D5038` on the driver's tick list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    Main,
    Driver,
}

/// What a stream queues on the platform (`pathx_queue` `0x2AE4D0`'s
/// arguments).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Queue {
    /// Nothing was queued or playing: held until [`Platform::play`] (the
    /// pending start, `+0x4C`).
    pub immediate: bool,
    /// The sample-table entry (the segment's kind − 1).
    pub sample: usize,
    /// The entry's offset word: a bank stream plays its bank's sample
    /// `offset & 0xFFFF` + `beat` − 1.
    pub offset: u32,
    pub ms: u32,
    /// The volume to set (0–127), none to keep the platform's.
    pub volume: Option<u8>,
    /// The beat counter (−1 none; a bank stream's sample offset).
    pub beat: i32,
}

/// The game's platform layer as PATH sees it.
pub trait Platform {
    /// The time left (ms) of everything queued on the slot's stream, the
    /// playing segment's rest included (`path_time_queued` `0x3D44A0` over
    /// `pathx_time_left`); 0 or less when idle.
    fn time_queued(&self, slot: usize) -> i32;
    /// The playing segment's elapsed time and time left (ms; `0x2AE980`).
    fn position(&self, slot: usize) -> (f32, f32);
    /// Whether the platform stream wants data (`pathx_wants_data`
    /// `0x2AE8F8`, its `+0x58` as `pathx_refresh` and `pathx_position`
    /// leave it): fewer requests than its queue's size, none queued behind
    /// the one sounding (state 1), and the sounding one's rest all
    /// buffered. Yes unless the platform says otherwise.
    fn wants_data(&self, _slot: usize) -> bool {
        true
    }
    /// Queues (or, for a bank stream, starts) a segment; its id, or −1 if
    /// it couldn't.
    fn queue(&mut self, slot: usize, q: Queue) -> i32;
    /// A held start fires (`0x2AE720`).
    fn play(&mut self, slot: usize);
    /// Drops what's queued and playing (`0x2AF560`): the change is heard
    /// at once.
    fn flush(&mut self, slot: usize);
    /// The stream's volume (0–127; `pathx_set_volume` `0x2AF3E8`, which
    /// the game makes silent for every song but the peaks' ambient ones).
    fn set_volume(&mut self, slot: usize, volume: u8);
    fn volume(&self, slot: usize) -> u8;
    /// The stream paused (action 5, `0x2AF4C8`).
    fn pause(&mut self, slot: usize, on: bool);
}

/// A volume ramp (`path_volume_ramp_start` `0x3D5EC8`): from, curve, to,
/// and when it began.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ramp {
    start: u32,
    from: u8,
    curve: u8,
    to: u8,
}

/// A stream (`path_stream_open` `0x3D2140`'s 0x110-byte record).
#[derive(Debug, Clone, PartialEq)]
struct Stream {
    /// `+0x01` the control value.
    control: u8,
    /// `+0x03` paused by an action.
    paused: bool,
    /// `+0x04` the master volume, 0–100.
    master: u8,
    /// `+0x0C`… the volume ramp.
    ramp: Option<Ramp>,
    /// `+0x20` bits 0–3: the loop counter (signed 4 bits).
    loop_counter: i32,
    /// Bits 4–8: the beat counter (signed 5 bits; −1 none).
    beat: i32,
    /// `+0x24` the lookahead (ms); `+0x2F` below 50: low-latency.
    lookahead: u32,
    /// `+0x2C` the loop node (−1 none).
    loop_node: i32,
    /// `+0x30` the current part node.
    part: Option<usize>,
    /// `+0x34` the level (0–127; −1 after a fade, not modelled).
    level: i32,
    /// `+0x36` the node last queued (−1 none).
    node: i32,
    /// `+0x40`, `+0x44` the segment's length and its bar's (per beat and
    /// per bar for a beat-synced bank stream).
    seg_len: u32,
    bar_len: u32,
    /// `+0x48` the sync time, `+0x4C` a held start (0 none), `+0x10C` a
    /// beat-synced start waiting for its beat.
    sync: u32,
    pending: u32,
    beat_start: u32,
    /// `+0x58` the last queue id.
    last_id: i32,
}

impl Stream {
    fn low_latency(&self) -> bool {
        self.lookahead < 50
    }
}

/// An event posted and not yet done (a copy in the instance's pool).
#[derive(Debug, Clone, PartialEq)]
struct Active {
    /// Header `+0`: when posted; `+4`: its timeout (0 none); `+8`: when its
    /// last action finished.
    start: u32,
    timeout: u32,
    last: u32,
    cursor: usize,
    actions: Vec<Action>,
}

/// An action's done flag (word 2 bit 26) and its condition bits.
const DONE: u32 = 0x400_0000;

/// What a stream's beat looks like (`path_beat_info` `0x3D2E08`'s output).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct BeatInfo {
    /// The beat's index in the segment (negative before it).
    idx: i32,
    beats: u32,
    beat: i32,
    next: i32,
    left: i32,
}

/// The engine with one map loaded (`path_load_map` `0x3D1EA0`).
#[derive(Debug, Clone)]
pub struct Engine {
    map: Map,
    streams: Vec<Option<Stream>>,
    /// `+0xBC` sixteen registers (events save nodes in them).
    registers: [i16; 16],
    /// `+0xDC` the active events (16 at most).
    events: Vec<Active>,
    /// `+0x14`/`+0x18`: the volume ramps' time (ms) and curve.
    ramp_time: u32,
    ramp_curve: u8,
    /// `0x44F02D`, `path_pause(−1, …)`.
    paused: bool,
    /// `0x44F39C`: when a beat-synced bank stream last queued a sample.
    last_beat_queue: u32,
    /// The clock (`0x44F038`, ms).
    now: u32,
    /// The leader (`path_find_leader`): the playing stream with the
    /// longest lookahead.
    leader: Option<usize>,
}

/// The node a branch target names, if it's one of the map's.
fn node_of(map: &Map, n: i32) -> Option<&Node> {
    usize::try_from(n).ok().and_then(|i| map.nodes.get(i))
}

impl Engine {
    pub fn new(map: Map) -> Self {
        Engine { map, streams: vec![None; 24], registers: [0; 16], events: Vec::new(), ramp_time: 1000, ramp_curve: 1, paused: false, last_beat_queue: 0, now: 0, leader: None }
    }

    pub fn map(&self) -> &Map {
        &self.map
    }

    /// Opens a stream on a slot (`path_stream_open`): the game's main
    /// stream lookahead 500 ms, the loops' 10 ms.
    pub fn open(&mut self, slot: usize, lookahead: u32) {
        self.streams[slot] = Some(Stream {
            control: 0,
            paused: false,
            master: 100,
            ramp: None,
            loop_counter: 0,
            beat: -1,
            lookahead,
            loop_node: -1,
            part: None,
            level: 127,
            node: -1,
            seg_len: 0,
            bar_len: 0,
            sync: 0,
            pending: 0,
            beat_start: 0,
            last_id: -1,
        });
    }

    pub fn is_open(&self, slot: usize) -> bool {
        self.streams.get(slot).is_some_and(Option::is_some)
    }

    /// The control value (`path_set_control` `0x3D08C0`, 0–127).
    pub fn set_control(&mut self, slot: usize, v: u8) {
        if let Some(s) = self.streams.get_mut(slot).and_then(Option::as_mut) {
            s.control = v;
        }
    }

    /// The master volume (`path_set_master` `0x3D5058`, 0–100), passed on
    /// as the volume (`path_stream_set_master`).
    pub fn set_master(&mut self, slot: usize, v: u8, platform: &mut dyn Platform) {
        if let Some(s) = self.streams.get_mut(slot).and_then(Option::as_mut) {
            s.master = v;
            if let Some(vol) = volume(s.master, s.level) {
                platform.set_volume(slot, vol);
            }
        }
    }

    /// `path_pause(−1, on)` (`0x3D0B88`): no service while paused.
    pub fn set_paused(&mut self, on: bool) {
        self.paused = on;
    }

    /// Whether a stream is still playing a part (`path_status`, which
    /// `song_path_status` turns into −1 when not).
    pub fn playing(&self, slot: usize, platform: &dyn Platform) -> bool {
        self.streams.get(slot).and_then(Option::as_ref).is_some_and(|s| (s.node >= 0 && s.part.is_some()) || platform.time_queued(slot) > 0)
    }

    /// The node a stream last queued (−1 none).
    pub fn node(&self, slot: usize) -> i32 {
        self.streams.get(slot).and_then(Option::as_ref).map_or(-1, |s| s.node)
    }

    /// Posts event `n`'s low byte (`path_post_event(−1, n)` `0x3D1240`):
    /// one past the map's count is an error (−13), a disabled one is
    /// ignored, a seventeenth active one is refused.
    pub fn post(&mut self, n: i32) -> Result<(), i32> {
        let e = (n & 0xFF) as usize;
        let Some(ev) = self.map.events.get(e) else { return Err(-13) };
        if ev.header[3] & 0x2000_0000 != 0 {
            return Ok(());
        }
        if self.events.len() >= 16 {
            return Err(-13);
        }
        self.events.push(Active { start: self.now, timeout: ev.header[1], last: self.now, cursor: 0, actions: ev.actions.clone() });
        Ok(())
    }

    /// One service pass at time `now` (ms): `path_service` and
    /// `path_instance_service` (`0x3D4A60`).
    pub fn service(&mut self, now: u32, pass: Pass, platform: &mut dyn Platform) {
        self.now = now;
        if self.paused {
            return;
        }
        self.leader = self.find_leader();
        let driver = pass == Pass::Driver;
        let lead = if driver { DRIVER_LEAD } else { MAIN_LEAD };
        if !driver {
            self.events_tick(platform);
        }
        for slot in 0..self.streams.len() {
            let Some(s) = self.streams[slot].as_ref() else { continue };
            if s.paused {
                continue;
            }
            let active = s.node >= 0 && s.part.is_some();
            if active && s.ramp.is_some() {
                self.ramp_tick(slot, platform);
            }
            let s = self.streams[slot].as_ref().expect("open");
            if s.low_latency() != driver || !active {
                continue;
            }
            if s.pending == 0 && platform.wants_data(slot) {
                let queued = platform.time_queued(slot);
                let wait = if s.sync == 0 { (s.lookahead as i32) < queued } else { now + s.lookahead + lead < s.sync };
                if !wait {
                    self.schedule_next(slot, platform);
                }
            } else if s.pending <= now + lead / 2 {
                platform.play(slot);
                self.streams[slot].as_mut().expect("open").pending = 0;
            }
        }
        if !driver {
            while self.events_tick(platform) != 0 {}
        }
    }

    /// The playing stream with the longest lookahead.
    fn find_leader(&self) -> Option<usize> {
        let mut best: Option<(usize, u32)> = None;
        for (slot, s) in self.streams.iter().enumerate() {
            let Some(s) = s else { continue };
            if s.node >= 0 && s.part.is_some() && best.is_none_or(|(_, l)| s.lookahead > l) {
                best = Some((slot, s.lookahead));
            }
        }
        best.map(|(slot, _)| slot)
    }

    /// `path_choose_branch` (`0x3D32F0`): the first branch whose range
    /// holds `v`, else the one whose bound lies nearest (the first at the
    /// least distance; the first if every distance is 127 or more), −1 with
    /// none. On its stream's loop node `v` is the loop counter, which a
    /// counted loop node (count above 0) takes down by one, letting go of
    /// the loop node at −1.
    fn choose_branch(&mut self, n: i32, mut v: i32) -> i32 {
        let Some(node) = node_of(&self.map, n) else { return -1 };
        let count = node.loop_count();
        let slot = node.slot();
        if let Some(s) = self.streams.get_mut(slot).and_then(Option::as_mut)
            && s.loop_node == n
        {
            v = s.loop_counter & 0x7F;
            if count > 0 {
                s.loop_counter = sign4(s.loop_counter - 1);
                if s.loop_counter == -1 {
                    s.loop_node = -1;
                }
            }
        }
        let node = &self.map.nodes[n as usize];
        if let Some(b) = node.branches.iter().find(|b| i32::from(b.min) <= v && v <= i32::from(b.max)) {
            return i32::from(b.target);
        }
        let Some(first) = node.branches.first() else { return -1 };
        let mut best = (first, 127);
        for b in &node.branches {
            let d = (i32::from(b.min) - v).abs().min((i32::from(b.max) - v).abs());
            if d < best.1 {
                best = (b, d);
            }
        }
        i32::from(best.0.target as u16)
    }

    /// `path_route` (`0x3D37E0`): the leaving node's router may rename the
    /// target. No map on the disc has routers.
    fn route(&self, from: i32, to: i32) -> i32 {
        let Some(r) = node_of(&self.map, from).map(|n| n.router()).filter(|&r| r >= 1) else { return to };
        let mut to = to;
        if let Some(pairs) = self.map.routers.get(usize::from(r) - 1) {
            for &(a, b) in pairs {
                if i32::from(a) == to {
                    to = i32::from(b);
                }
            }
        }
        to
    }

    /// `path_walk` (`0x3D3450`): from `to`, through parts, loop nodes and
    /// the rest, to a segment (−1 to stop). A part becomes its stream's
    /// part and, if it picks at random, makes the next choice with
    /// (now / 23) & 0x7F; a counted loop node met anew becomes its stream's
    /// loop node with its count; a −2 node picks at random; a −3 posts its
    /// event.
    fn walk(&mut self, from: i32, to: i32, v: i32) -> i32 {
        let mut n = self.route(from, to);
        let Some(first) = node_of(&self.map, n) else { return -1 };
        let slot = first.slot();
        loop {
            let Some(node) = node_of(&self.map, n) else { return -1 };
            let kind = node.kind();
            if kind >= 1 {
                return n;
            }
            let mut choice = v;
            match kind {
                0 => {
                    let random = node.random();
                    if let Some(s) = self.streams.get_mut(slot).and_then(Option::as_mut) {
                        s.part = Some(n as usize);
                    }
                    if random {
                        choice = ((self.now / 23) & 0x7F) as i32;
                    }
                }
                -1 => {
                    let bits = node.loop_bits();
                    if let Some(s) = self.streams.get_mut(slot).and_then(Option::as_mut)
                        && bits != 0
                        && s.loop_node != n
                    {
                        s.loop_node = n;
                        s.loop_counter = sign4(bits as i32);
                    }
                }
                -2 => choice = ((self.now / 23) & 0x7F) as i32,
                -3 => {
                    let e = node.event();
                    let _ = self.post(e as i32);
                }
                _ => {}
            }
            let next = self.choose_branch(n, choice);
            n = self.route(from, next);
        }
    }

    /// `path_schedule_next` (`0x3D3870`): the stream's next segment, queued
    /// (the stream restored if queuing fails). A segment replayed beat by
    /// beat stays until its counter passes beats × bars.
    fn schedule_next(&mut self, slot: usize, platform: &mut dyn Platform) {
        let saved = self.streams[slot].clone();
        let events = self.events.len();
        let s = self.streams[slot].as_ref().expect("open");
        let cur = s.node;
        let control = i32::from(s.control);
        let mut beat = if s.low_latency() { 1 } else { -1 };
        let replaying = s.beat >= 1
            && node_of(&self.map, cur).is_some_and(|n| n.replay() && s.beat <= (n.beats() * n.bars()) as i32);
        let mut next = cur;
        if replaying {
            beat = s.beat;
        } else {
            next = if cur >= 0 { self.choose_branch(cur, control) } else { -1 };
        }
        if next >= 0 {
            next = self.walk(cur, next, control);
        }
        let other = node_of(&self.map, next).map(Node::slot).filter(|&o| o != slot && self.is_open(o));
        let s = self.streams[slot].as_mut().expect("open");
        s.beat = beat;
        if let Some(other) = other {
            s.node = -1;
            self.hand_over(other, next, platform);
            return;
        }
        s.node = next;
        let r = self.queue_segment(slot, platform);
        if r < 0 && r != WAIT {
            self.streams[slot] = saved;
            self.events.truncate(events);
        }
    }

    /// `path_hand_over` (`0x3D3BA0`): a segment of another slot's stream
    /// goes to that stream (a made-up event waiting the leader's time left
    /// less 10 ms, then branching there). Not used by the disc's maps: here
    /// it branches at once.
    fn hand_over(&mut self, slot: usize, node: i32, platform: &mut dyn Platform) {
        if let Some(s) = self.streams[slot].as_mut() {
            s.node = node;
            self.queue_segment(slot, platform);
        }
    }

    /// `path_queue_segment` (`0x3D3CF8`).
    fn queue_segment(&mut self, slot: usize, platform: &mut dyn Platform) -> i32 {
        let now = self.now;
        let leader = self.leader;
        let s = self.streams[slot].as_mut().expect("open");
        if s.node < 0 {
            s.part = None;
            s.node = -1;
            s.beat = 0;
            s.last_id = -1;
            return 0;
        }
        let node = self.map.nodes[s.node as usize].clone();
        let mut immediate = false;
        let mut fresh = None;
        if !s.low_latency() {
            if platform.time_queued(slot) < 1 {
                immediate = true;
                if s.pending == 0 {
                    s.pending = now;
                }
            }
            s.beat = -1;
        } else if s.beat < 1 {
            let (b, info) = self.sync_beat(&node, leader, platform);
            let s = self.streams[slot].as_mut().expect("open");
            s.beat = sign5(b);
            fresh = Some((sign5(b), info));
            if s.beat < 1 {
                s.beat = 1;
            }
        }
        let s = self.streams[slot].as_mut().expect("open");
        let beat_now = s.beat;
        let vol = volume(s.master, s.level);
        let part = usize::try_from(node.part()).ok().filter(|&p| p < self.map.nodes.len());
        s.part = part;
        let sample = self.map.sample(node.kind()).unwrap_or_default();
        s.seg_len = sample.ms;
        s.bar_len = sample.ms;
        let q = |immediate| Queue { immediate, sample: (node.kind() - 1) as usize, offset: sample.offset, ms: sample.ms, volume: vol, beat: beat_now };
        if !s.low_latency() {
            s.last_id = platform.queue(slot, q(immediate));
            return s.last_id;
        }
        // A bank stream: one sample per beat, on the leader's beats.
        let sync_mode = part.map_or(0, |p| self.map.nodes[p].sync());
        let leader = leader.filter(|&l| l != slot);
        let Some(l) = leader.filter(|_| sync_mode != 0) else {
            s.sync = 0;
            s.last_id = platform.queue(slot, q(false));
            s.pending = 0;
            return s.last_id;
        };
        if node.bars() != 0 {
            s.bar_len /= node.bars();
        }
        if node.beats() != 0 && node.bars() != 0 {
            s.seg_len /= node.beats() * node.bars();
        }
        let per_beat = s.seg_len;
        let mut queued = false;
        let next = if let Some((b, info)) = fresh {
            if sync_mode == 0x100 || sync_mode == 0x300 {
                let s = self.streams[slot].as_mut().expect("open");
                s.sync = 0;
                let t = (info.next as u32).wrapping_add(now);
                s.beat_start = t - t % 10;
                return WAIT;
            }
            let mut next = info.next;
            if b < 0 {
                next += -b * info.beat;
            }
            Some(next)
        } else if s.beat_start == 0 {
            let info = self.beat_info(l, platform).filter(|i| i.idx >= 0).unwrap_or(BeatInfo { next: -1, ..BeatInfo::default() });
            let mut next = info.next;
            if next <= per_beat as i32 / 2 {
                next += info.beat;
            }
            Some(next)
        } else if now + 5 <= s.beat_start {
            return WAIT;
        } else {
            s.beat_start = 0;
            let info = self.beat_info(l, platform).filter(|i| i.idx >= 0).unwrap_or(BeatInfo { next: -1, ..BeatInfo::default() });
            let mut next = info.next;
            if next <= info.beat / 2 {
                next += info.beat;
            }
            Some(next)
        };
        let s = self.streams[slot].as_mut().expect("open");
        if let Some(next) = next {
            s.sync = now.wrapping_add(next as u32);
        }
        if per_beat / 2 <= now.wrapping_sub(self.last_beat_queue) {
            queued = true;
            s.last_id = platform.queue(slot, q(false));
            self.last_beat_queue = now;
        }
        s.pending = 0;
        if queued {
            let old = s.beat;
            s.beat = sign5(old + 1);
            if !(old < (node.beats() * node.bars()) as i32 && node.replay()) {
                s.beat = 0;
            }
        }
        s.last_id
    }

    /// `path_sync_beat` (`0x3D31A8`): where a beat-synced segment starts
    /// counting, by its part's sync mode and the leader: 0x100 the beat
    /// after the leader's within its bar, 0x200 so that it ends with the
    /// leader's segment, 0x300 from 1.
    fn sync_beat(&self, seg: &Node, leader: Option<usize>, platform: &dyn Platform) -> (i32, BeatInfo) {
        let mode = node_of(&self.map, seg.part() as i32).map_or(0, Node::sync);
        let Some(l) = leader.filter(|&l| self.streams[l].as_ref().is_some_and(|s| s.part.is_some())) else {
            return (i32::from(mode == 0), BeatInfo::default());
        };
        let info = self.beat_info(l, platform).unwrap_or_default();
        let idx = info.idx;
        let b = match mode {
            0x200 if info.beat != 0 => (seg.beats() * seg.bars()) as i32 - info.left / info.beat + 1,
            0x100 if info.beats != 0 => {
                let b = (idx + 1) % info.beats as i32 + 1;
                if b == 0 { info.beats as i32 } else { b }
            }
            0x300 => 1,
            _ => 0,
        };
        (b, info)
    }

    /// `path_beat_info` (`0x3D2E08`) on a stream: its segment's beat
    /// (length / (beats × bars)) and the time to the next one from the
    /// platform's play position (`idx` negative before the segment).
    fn beat_info(&self, slot: usize, platform: &dyn Platform) -> Option<BeatInfo> {
        let s = self.streams[slot].as_ref()?;
        let node = node_of(&self.map, s.node)?;
        let len = self.map.sample(node.kind())?.ms as f32;
        let total = node.beats() * node.bars();
        let beat = if node.beats() != 0 { len / total as f32 } else { len };
        let (elapsed, left) = platform.position(slot);
        let (el, left) = if s.beat < 1 || !node.replay() {
            (elapsed, left)
        } else {
            let left = left + s.seg_len as f32 * (total as i32 + 1 - s.beat) as f32;
            (len - left, left)
        };
        let idx = (el / beat) as i32;
        Some(BeatInfo { idx, beats: node.beats(), beat: beat as i32, next: ((idx + 1) as f32 * beat - el) as i32, left: left as i32 })
    }

    /// `path_events_tick` (`0x3D19D0`): runs each active event, dropping
    /// those done or past their timeout; the count of actions it ran.
    fn events_tick(&mut self, platform: &mut dyn Platform) -> usize {
        let mut ran = 0;
        let mut i = 0;
        while i < self.events.len() {
            let e = &self.events[i];
            let finished = e.cursor >= e.actions.len() || (e.timeout != 0 && e.start + e.timeout < self.now);
            if finished {
                self.events.remove(i);
                continue;
            }
            ran += self.event_run(i, platform);
            i += 1;
        }
        ran
    }

    /// `path_event_run` (`0x3D1878`): from the cursor, each action whose
    /// deadline passed is marked done; the next not done runs, and holds
    /// the event if it isn't finished. Each one passed stamps the event's
    /// last-action time.
    fn event_run(&mut self, i: usize, platform: &mut dyn Platform) -> usize {
        let mut ran = 0;
        loop {
            let Some(e) = self.events.get_mut(i) else { return ran };
            if e.cursor >= e.actions.len() {
                return ran;
            }
            let c = e.cursor;
            let a = &mut e.actions[c];
            if a.0[1] != 0 {
                if a.0[1] < e.start {
                    a.0[1] += self.now;
                }
                if a.0[1] < self.now {
                    a.0[2] |= DONE;
                }
            }
            if a.0[2] & DONE == 0 {
                let a = *a;
                let last = e.last;
                if !self.action_run(a, last, platform) {
                    return ran;
                }
            }
            let Some(e) = self.events.get_mut(i) else { return ran };
            e.cursor += 1;
            e.last = self.now;
            ran += 1;
        }
    }

    /// `path_action_run` (`0x3CF780`) for each stream its slots name: true
    /// when done. Types the disc's maps don't use (conditions, beat waits,
    /// channel levels and effect sends, and their fades) count as done.
    fn action_run(&mut self, a: Action, last: u32, platform: &mut dyn Platform) -> bool {
        let mut done = false;
        for slot in 0..24 {
            if a.slots() & 1 << slot == 0 || !self.is_open(slot) {
                continue;
            }
            match a.kind() {
                2 => done |= a.arg() <= self.now.wrapping_sub(last),
                4 => done |= self.branch(slot, a.arg(), platform),
                5 => {
                    let on = a.arg() & 1 != 0;
                    platform.pause(slot, on);
                    self.streams[slot].as_mut().expect("open").paused = on;
                    done = true;
                }
                6 => {
                    self.ramp_time = a.arg() >> 16;
                    self.ramp_curve = ((a.arg() >> 8) & 0x7F) as u8;
                    self.ramp_start(slot, a.arg() as u8, platform);
                    done = true;
                }
                9 => {
                    let s = self.streams[slot].as_mut().expect("open");
                    s.level = i32::from(a.arg() as u8 as i8);
                    if let Some(v) = volume(s.master, s.level) {
                        platform.set_volume(slot, v);
                    }
                    done = true;
                }
                10 => {
                    let reg = (a.arg() >> 16 & 0xFF) as usize;
                    if reg < 16 {
                        let v = a.arg() as u16 as i16;
                        self.registers[reg] = match v {
                            -33 => self.streams[slot].as_ref().map_or(-1, |s| s.node as i16),
                            -32 => self.leader_section() as i16,
                            v => v,
                        };
                    }
                    done = true;
                }
                12 => {
                    let _ = self.post((a.arg() & 0xFF) as i32);
                    done = true;
                }
                13..=15 => {
                    let e = a.arg() as u8 as i8;
                    let on = (a.arg() >> 8) as u8 as i8 != 0;
                    let events = &mut self.map.events;
                    let flip = |ev: &mut ssx3_formats::path_map::Event| {
                        ev.header[3] = if on { ev.header[3] & !0x2000_0000 } else { ev.header[3] | 0x2000_0000 }
                    };
                    if e == -1 {
                        events.iter_mut().for_each(|ev| ev.header[3] &= !0x2000_0000);
                    } else if let Some(ev) = events.get_mut(e as u8 as usize) {
                        flip(ev);
                    }
                    done = true;
                }
                _ => done = true,
            }
        }
        done
    }

    /// The leader's part's section (instance `+0x08`).
    fn leader_section(&self) -> i32 {
        self.leader
            .and_then(|l| self.streams[l].as_ref())
            .and_then(|s| s.part)
            .map_or(-1, |p| self.map.nodes[p].section() as i32)
    }

    /// Action 4, a branch (PATHACTION_BRANCHTO): the target node (the
    /// argument's low s16: −16 … −31 a register; anything outside the map
    /// stops the stream) or, with a section (byte 2; −16 … −31 a register,
    /// −32 the leader's) of 0 or more, the n-th part of that section; bit
    /// 24 flushes what's queued first, otherwise a held start must fire
    /// before the branch is taken. Then the walk and the queue, queued
    /// behind what plays; on failure the stream is restored and the action
    /// tried again.
    fn branch(&mut self, slot: usize, arg: u32, platform: &mut dyn Platform) -> bool {
        let mut node = i32::from(arg as u16 as i16);
        let mut section = i32::from((arg >> 16) as u8 as i8);
        if (-31..=-16).contains(&node) {
            node = i32::from(self.registers[(-node & 15) as usize]);
        }
        if section < -15 && node > -32 {
            section = i32::from(self.registers[(-section & 15) as usize]);
        }
        let count = self.map.nodes.len() as i32;
        if node < 0 || node >= count {
            node = -1;
        } else if section == -32 {
            section = self.leader_section();
        }
        if section >= 0 {
            let mut n = node;
            let mut found = -1;
            for (i, nd) in self.map.nodes.iter().enumerate() {
                if nd.section() as i32 == section && nd.kind() == 0 {
                    n -= 1;
                    if n == 0 {
                        found = i as i32;
                        break;
                    }
                }
            }
            node = found;
        }
        let saved = self.streams[slot].clone();
        let events = self.events.len();
        let s = self.streams[slot].as_ref().expect("open");
        if arg & 0x100_0000 != 0 {
            platform.flush(slot);
        } else if s.pending != 0 && !s.low_latency() {
            return false;
        }
        let s = self.streams[slot].as_ref().expect("open");
        let (cur, control) = (s.node, i32::from(s.control));
        let to = if node >= 0 { self.walk(cur, node, control) } else { -1 };
        self.streams[slot].as_mut().expect("open").node = to;
        let r = self.queue_segment(slot, platform);
        if r >= 0 {
            return true;
        }
        if r != WAIT {
            self.streams[slot] = saved;
            self.events.truncate(events);
        }
        false
    }

    /// `path_volume_ramp_start`: from the stream's volume now to `to` over
    /// the instance's time, by its curve.
    fn ramp_start(&mut self, slot: usize, to: u8, platform: &dyn Platform) {
        let from = platform.volume(slot);
        let curve = self.ramp_curve;
        let start = self.now;
        if let Some(s) = self.streams[slot].as_mut() {
            s.ramp = Some(Ramp { start, from, curve, to });
        }
    }

    /// `path_volume_ramp_tick` (`0x3D55E8`): t = elapsed / time; u = t
    /// falling, 1 − t rising; curve 1 f = 1 − u, 2 f = 1 − u², 3 f = 1 / 25u;
    /// the volume min + |to − from| × f while 0 ≤ f ≤ 1; at t ≥ 1 the target.
    fn ramp_tick(&mut self, slot: usize, platform: &mut dyn Platform) {
        let Some(s) = self.streams[slot].as_mut() else { return };
        let Some(r) = s.ramp else { return };
        let t = if self.ramp_time == 0 { 1.0 } else { self.now.wrapping_sub(r.start) as f32 / self.ramp_time as f32 };
        if t >= 1.0 {
            platform.set_volume(slot, r.to);
            s.ramp = None;
            return;
        }
        let u = if r.to < r.from { t } else { 1.0 - t };
        let f = match r.curve {
            1 => 1.0 - u,
            2 => 1.0 - u * u,
            3 => 1.0 / (25.0 * u),
            _ => return,
        };
        if (0.0..=1.0).contains(&f) {
            let v = f32::from(r.from.min(r.to)) + f32::from(r.to.abs_diff(r.from)) * f;
            platform.set_volume(slot, v as u8);
        }
    }
}

/// `path_queue_segment`'s "wait for the beat" (−9999).
const WAIT: i32 = -9999;

/// The volume a stream queues at: master × 0.01 × level (doubles, as the
/// EE's soft-float helpers `0x412140`, `0x411BC8`, `0x4121F8`); none when
/// negative (the platform's own stays).
fn volume(master: u8, level: i32) -> Option<u8> {
    let v = (f64::from(master) * 0.01 * f64::from(level)) as i32;
    (v >= 0).then(|| v.min(255) as u8)
}

fn sign4(v: i32) -> i32 {
    (v << 28) >> 28
}

fn sign5(v: i32) -> i32 {
    (v << 27) >> 27
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::path_map::{Branch, Event, Sample};

    /// A platform that plays queued segments back to back on a clock.
    #[derive(Default)]
    struct Fake {
        /// Per slot: (sample, ms, started at) in order; a held one has no start.
        queues: Vec<Vec<(usize, u32, Option<u32>)>>,
        now: u32,
        played: Vec<(usize, usize, u32)>,
    }

    impl Fake {
        fn new() -> Self {
            Fake { queues: vec![Vec::new(); 24], ..Fake::default() }
        }
        /// Moves the clock: finished segments drop and the next starts.
        fn advance(&mut self, now: u32) {
            self.now = now;
            for (slot, q) in self.queues.iter_mut().enumerate() {
                while let Some(&(s, ms, Some(at))) = q.first() {
                    if at + ms > now {
                        break;
                    }
                    q.remove(0);
                    if let Some(next) = q.first_mut()
                        && next.2.is_none()
                    {
                        next.2 = Some(at + ms);
                        self.played.push((slot, next.0, at + ms));
                    }
                    let _ = s;
                }
            }
        }
    }

    impl Platform for Fake {
        fn time_queued(&self, slot: usize) -> i32 {
            self.queues[slot].iter().map(|&(_, ms, at)| at.map_or(ms as i32, |at| (at + ms) as i32 - self.now as i32)).sum()
        }
        fn position(&self, slot: usize) -> (f32, f32) {
            match self.queues[slot].first() {
                Some(&(_, ms, Some(at))) => ((self.now - at) as f32, (at + ms - self.now) as f32),
                _ => (0.0, 0.0),
            }
        }
        fn queue(&mut self, slot: usize, q: Queue) -> i32 {
            let start = if q.immediate { None } else if self.queues[slot].is_empty() { Some(self.now) } else { None };
            if start.is_some() {
                self.played.push((slot, q.sample, self.now));
            }
            self.queues[slot].push((q.sample, q.ms, start));
            0
        }
        fn play(&mut self, slot: usize) {
            if let Some(f) = self.queues[slot].first_mut()
                && f.2.is_none()
            {
                f.2 = Some(self.now);
                self.played.push((slot, f.0, self.now));
            }
        }
        fn flush(&mut self, slot: usize) {
            self.queues[slot].clear();
        }
        fn set_volume(&mut self, _: usize, _: u8) {}
        fn volume(&self, _: usize) -> u8 {
            127
        }
        fn pause(&mut self, _: usize, _: bool) {}
    }

    fn node(kind: i16, words1: u32, branches: &[(i8, i8, i16)]) -> Node {
        let w1 = words1 | (branches.len() as u32) << 12;
        Node { words: [kind as u16 as u32, w1, 0, 0], branches: branches.iter().map(|&(min, max, target)| Branch { min, max, target }).collect() }
    }

    fn branch_action(slot_mask: u32, arg: u32) -> Action {
        Action([slot_mask, 0, 4 << 8, arg])
    }

    /// Part 0 → segments 1 (calm) or 2 (busy) by the control value, each
    /// back to the part; a stop part 3 → segment 4 (ends: no branches).
    fn map() -> Map {
        let seg = 1 << 20 | 4 << 24;
        let mut nodes = vec![
            node(0, 0, &[(0, 63, 1), (64, 127, 2)]),
            node(1, seg, &[(0, 127, 0)]),
            node(2, seg, &[(0, 127, 0)]),
            node(0, 0, &[(0, 127, 4)]),
            node(3, seg, &[]),
        ];
        // Segments' part node: word 2 bits 20–31.
        for n in [1, 2] {
            nodes[n].words[2] = 0 << 20;
        }
        nodes[4].words[2] = 3 << 20;
        let events = vec![
            Event { header: [0, 0, 0, 1 << 16], actions: vec![branch_action(1, 0xFF_0000)] },
            Event { header: [0, 0, 0, 2 << 16], actions: vec![Action([1, 0, 10 << 8, 1 << 16 | 0xFFDF]), branch_action(1, 0xFF_0003)] },
            Event { header: [0, 0, 0, 2 << 16], actions: vec![Action([1, 0, 2 << 8, 1000]), branch_action(1, 0xFF_FFEF)] },
            Event { header: [0, 0, 0, 1 << 16], actions: vec![branch_action(1, 1 << 24)] },
        ];
        let samples = vec![Sample { offset: 0, ms: 1000 }, Sample { offset: 8, ms: 1000 }, Sample { offset: 16, ms: 1000 }];
        Map { map_byte: 0, sections: 1, nodes, events, routers: Vec::new(), tracks: std::iter::once(0..3).collect(), samples }
    }

    /// Runs the engine like the game: a main pass every 5 ticks of 60 Hz.
    fn run(e: &mut Engine, p: &mut Fake, from: u32, to: u32) {
        for tick in from..to {
            let now = tick * 1000 / 60;
            p.advance(now);
            if tick % 5 == 0 {
                e.service(now, Pass::Main, p);
            }
            e.service(now, Pass::Driver, p);
        }
    }

    #[test]
    fn segments_follow_the_control_value_back_to_back() {
        let (mut e, mut p) = (Engine::new(map()), Fake::new());
        e.open(0, 500);
        e.post(0).unwrap();
        run(&mut e, &mut p, 1, 60);
        // The start is held until the next main pass; then segment 0 (calm).
        assert_eq!(p.played.first(), Some(&(0, 0, 83)));
        e.set_control(0, 100);
        run(&mut e, &mut p, 60, 300);
        let segs: Vec<usize> = p.played.iter().map(|x| x.1).collect();
        // Chosen ~500 ms ahead: the next after the change is the busy one.
        assert_eq!(&segs[..4], &[0, 0, 1, 1]);
        // Gapless: each starts where the last ended.
        assert!(p.played.windows(2).all(|w| w[1].2 == w[0].2 + 1000), "{:?}", p.played);
    }

    #[test]
    fn events_save_a_place_wait_and_come_back() {
        let (mut e, mut p) = (Engine::new(map()), Fake::new());
        e.open(0, 500);
        e.post(0).unwrap();
        run(&mut e, &mut p, 1, 30);
        // Event 1: register 1 = the node now (segment 1), then part 3.
        e.post(1).unwrap();
        run(&mut e, &mut p, 30, 35);
        assert_eq!(e.registers[1], 1);
        assert_eq!(e.node(0), 4);
        // Segment 4 ends the stream (no branches) once it has played.
        run(&mut e, &mut p, 35, 300);
        assert_eq!(p.played.last().map(|x| x.1), Some(2));
        assert!(!e.playing(0, &p));
        // Event 2 waits a second from its posting, then returns to register 1.
        e.post(2).unwrap();
        run(&mut e, &mut p, 300, 330);
        assert_eq!(e.node(0), -1);
        run(&mut e, &mut p, 330, 400);
        assert_eq!(e.node(0), 1);
    }

    #[test]
    fn a_flushed_stop_is_heard_at_once() {
        let (mut e, mut p) = (Engine::new(map()), Fake::new());
        e.open(0, 500);
        e.post(0).unwrap();
        run(&mut e, &mut p, 1, 30);
        e.post(3).unwrap();
        run(&mut e, &mut p, 30, 31);
        assert_eq!((e.node(0), p.time_queued(0)), (-1, 0));
    }

    #[test]
    fn loop_counts_and_the_nearest_bound() {
        let mut m = map();
        // Node 5: a loop node counting 2 (to node 1 twice, then node 2).
        let mut n = node(-1, 0, &[(0, 0, 2), (1, 127, 1)]);
        n.words[0] |= 2 << 28;
        m.nodes.push(n);
        let mut e = Engine::new(m);
        e.open(0, 500);
        // Entering it sets the counter to 2; its first choice takes it to 1.
        assert_eq!(e.walk(-1, 5, 0), 1);
        assert_eq!(e.streams[0].as_ref().unwrap().loop_counter, 1);
        assert_eq!(e.choose_branch(5, 0), 1);
        assert_eq!(e.choose_branch(5, 0), 2);
        assert_eq!(e.streams[0].as_ref().unwrap().loop_node, -1);
        // No range holds 127 in part 0's first branch alone: nearest bound.
        e.map.nodes[0].branches = vec![Branch { min: 0, max: 50, target: 1 }, Branch { min: 60, max: 100, target: 2 }];
        assert_eq!(e.choose_branch(0, 127), 2);
        assert_eq!(e.choose_branch(0, 55), 1);
    }
}
