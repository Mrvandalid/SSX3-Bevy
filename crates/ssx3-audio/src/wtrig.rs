//! The world's sound triggers (`WorldTriggerManager`,
//! `docs/code/worldpainter.md`): volumes about world instances whose weight
//! at a view sets a sound's volume, the sound a rider's touch makes on an
//! instance's part, and the crowd's instances the CROWD volumes play
//! through (`sound_emitter_update`, `docs/code/sound.md`, *The crowd*; their
//! cheers, falls and anticipation in `crate::crowd`).
//! Plain Rust: what plays goes through a [`Player`], which `ssx3-game`'s
//! `world_sound` is.
//!
//! Each tick, per view ([`Manager::update_view`], `wtrig_update_view`
//! `0x2B7570`): the entries the octree lists near the view, each volume
//! holding it touching its record with a weight. Each frame
//! ([`Manager::frame`], `wtrig_instances_update` `0x2B5AA0`): a record not
//! touched since is released, a touched one starts its sound or sets its
//! volume to the weight × 127.

use std::collections::HashMap;

use ssx3_formats::watrig::{Infos, Kind};
use ssx3_formats::world::model::ObjectId;
use ssx3_formats::world::sndtrig::{Shape, Volume};

use crate::crowd::{Levels, SequenceStart};

/// A point or vector in game space (cm).
pub type V3 = [f32; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: V3) -> f32 {
    dot(a, a).sqrt()
}

/// The records (`m_aWorldTriggerInstances`, 0x70 bytes each).
pub const RECORDS: usize = 40;
/// The enabled list's room (`+0x004`–`+0x320`).
const ENABLED: usize = 200;
/// A view keeps its list while within this of where it last gathered (cm).
const REGATHER: f32 = 10.0;
/// What a cell grows by, of its side, on every face: the gather's
/// (`0x49E53C`) and the key's (gp−0x2DFC), both 0.2.
const CELL_MARGIN: f32 = 0.2;
/// `octree_key`'s level: the exponent of this × the box's largest extent
/// (gp−0x2E00, 0x3F36DB6E).
const KEY_SCALE: f32 = 0.714_285_73;
/// No cell below this level (2,048 cm).
const MIN_LEVEL: i32 = 11;
/// The mix categories: the volumes' sounds and the crowd's (5), the
/// impacts' (7).
pub const CAT_TRIGGER: usize = 5;
pub const CAT_IMPACT: usize = 7;
/// The bank an ambience's name is loaded into (`zone_bank_load`).
pub const ZONE_BANK: u32 = 3;
/// The CROWD bank: an info of it plays through the crowd
/// (`wtrig_info_is_stream`), whose instances play bank 5 (`crowd_create`).
pub const CROWD_BANK: u32 = 5;

/// `wtrig_falloff` (`0x2B7FE0`): a weight from t, 0 at the centre and 1 at
/// the edge, by the curve's number (the volume's float, truncated).
pub fn falloff(curve: f32, t: f32) -> f32 {
    match curve as i32 {
        0 => 1.0 - t * t,
        1 => 1.0 - t / (1.5 - t * 0.5),
        2 => 1.0 - t,
        3 => (1.0 - t) / (1.5 - (1.0 - t) * 0.5),
        4 => (1.0 - t) * (1.0 - t),
        5 if t <= 0.7 => 1.0,
        5 => (1.0 - t) * 3.333_333_3,
        _ => 0.0,
    }
}

/// What a volume makes of a view inside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub weight: f32,
    /// Whether its sound is placed at the centre (all but the fixed sphere).
    pub positional: bool,
    /// The instance's position plus the offset.
    pub centre: V3,
}

/// One volume of an instance at `at` against a view (`wtrig_test_volumes`,
/// `0x2B7630`); none when the view is outside.
pub fn test(v: &Volume, at: V3, view: V3) -> Option<Hit> {
    let centre = add(at, v.offset);
    let d = sub(view, centre);
    let hit = |weight, positional| Some(Hit { weight, positional, centre });
    match v.shape {
        Shape::Sphere { radius, curve } => {
            let dist = length(d).abs();
            if dist < radius { hit(falloff(curve, dist / radius), true) } else { None }
        }
        Shape::Ellipsoid { radii, axis: a, curve } => {
            // The side (0, 0, 1) × axis, normalised, and axis × side.
            let side = [a[2] * 0.0 - a[1], a[0] - a[2] * 0.0, a[1] * 0.0 - a[0] * 0.0];
            let k = 1.0 / length(side);
            let s = [side[0] * k, side[1] * k, side[2] * k];
            let up = [a[1] * s[2] - a[2] * s[1], a[2] * s[0] - a[0] * s[2], a[0] * s[1] - a[1] * s[0]];
            let term = |along: f32, r: f32| if r == 0.0 { 0.0 } else { (along * along) / (r * r) };
            let sum = term(dot(a, d), radii[0]) + term(dot(s, d), radii[1]) + term(dot(up, d), radii[2]);
            if sum < 1.0 { hit(falloff(curve, sum), true) } else { None }
        }
        Shape::Cone { radius, direction, curve, cos, angle_curve } => {
            let dist = length(d).abs();
            if dist >= radius {
                return None;
            }
            let k = 1.0 / dist;
            let along = dot([d[0] * k, d[1] * k, d[2] * k], direction);
            if cos >= along {
                return None;
            }
            // The angles as π/2 − asin (the game's own asin, `0x31BBF0`).
            let half = std::f32::consts::FRAC_PI_2 - cos.asin();
            let angle = std::f32::consts::FRAC_PI_2 - along.asin();
            hit(falloff(curve, dist / radius) * falloff(angle_curve, angle / half), true)
        }
        Shape::FixedSphere { radius } => {
            // The distance in cm, not over the radius: negative past 0.9
            // cm, as the game has it.
            let dist = length(d).abs();
            if dist < radius { hit(if 0.9 < dist { (1.0 - dist) * 10.0 } else { 1.0 }, false) } else { None }
        }
    }
}

/// A volume's box about the instance (`wtrig_volume_bounds`, `0x2B6C68`):
/// centre ± radius, the ellipsoid's ± (axis·r₀ + side·r₁ + up·r₂) with the
/// signs kept (too small where they differ).
fn volume_box(v: &Volume) -> (V3, V3) {
    let o = v.offset;
    let r = match v.shape {
        Shape::Sphere { radius, .. } | Shape::Cone { radius, .. } | Shape::FixedSphere { radius } => [radius; 3],
        Shape::Ellipsoid { radii, axis: a, .. } => {
            let side = [a[2] * 0.0 - a[1] * 1.0, a[0] * 1.0 - a[2] * 0.0, a[1] * 0.0 - a[0] * 0.0];
            let k = 1.0 / length(side);
            let s = [side[0] * k, side[1] * k, side[2] * k];
            let up = [a[1] * s[2] - a[2] * s[1], a[2] * s[0] - a[0] * s[2], a[0] * s[1] - a[1] * s[0]];
            std::array::from_fn(|i| a[i] * radii[0] + s[i] * radii[1] + up[i] * radii[2])
        }
    };
    (sub(o, r), add(o, r))
}

/// 2^level as the game makes it (the exponent's bits).
fn cell_size(level: i32) -> f32 {
    f32::from_bits(((level + 127) as u32) << 23)
}

/// ⌊q⌋ as the game takes it: truncated, one less when that's above.
fn floor(q: f32) -> i32 {
    let i = q as i32;
    if q < i as f32 { i - 1 } else { i }
}

/// `octree_key` (`0x3289F0`): a box's cell, its level from 0.7143 × the
/// largest extent (at least 11), up a level while the box doesn't fit the
/// cell grown by 0.2 a side.
fn octree_key(lo: V3, hi: V3) -> (i32, [i32; 3]) {
    let ext = sub(hi, lo);
    let centre = [lo[0] + ext[0] * 0.5, lo[1] + ext[1] * 0.5, lo[2] + ext[2] * 0.5];
    let mut m = ext[1];
    if m <= ext[0] {
        m = ext[0];
    }
    if m < ext[2] {
        m = ext[2];
    }
    let level = (((m * KEY_SCALE).to_bits() >> 23) & 0xFF) as i32 - 127;
    let mut level = level.max(MIN_LEVEL);
    let s = cell_size(level);
    let mut c = centre.map(|x| floor(x / s));
    loop {
        let s = cell_size(level);
        let fits = (0..3).all(|k| (c[k] as f32 - CELL_MARGIN) * s <= lo[k] && hi[k] <= ((c[k] + 1) as f32 + CELL_MARGIN) * s);
        if fits {
            return (level, c);
        }
        level += 1;
        c = c.map(|v| v >> 1);
    }
}

/// An instance's sound-trigger entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub instance: ObjectId,
    /// The instance's position (`+0x40`) as its location loaded, which
    /// placed its box in the octree.
    pub at: V3,
    /// The info each part of its model plays when touched.
    pub impacts: Vec<u32>,
    pub volumes: Vec<Volume>,
}

/// One entry in the octree: the region a view must be in for the gather to
/// list it (its cell grown by 0.2 a side), and its place in the gather's
/// order.
#[derive(Debug, Clone)]
struct Listed {
    entry: usize,
    lo: V3,
    hi: V3,
}

/// The world's sound-trigger entries, as the blocks link and insert them.
#[derive(Debug, Clone, Default)]
pub struct Triggers {
    entries: Vec<Entry>,
    /// An instance's entry (its back-link `+0x8C`: the last to name it).
    by_instance: HashMap<ObjectId, usize>,
    /// The entries the octree holds (those with a volume), in the order
    /// the gather finds them.
    octree: Vec<Listed>,
}

impl Triggers {
    /// From the entries with an instance, in load order (each block's in
    /// its order; the port takes the locations in order).
    ///
    /// The gather walks the octree's eight roots in turn, each node's own
    /// entries before its children, the children in the order 0, 4, 6, 2,
    /// 3, 7, 5, 1 (`wtrig_octree_gather`), and a node lists its entries
    /// last inserted first. An entry sits at its box's key
    /// (`wtrig_insert`, `octree_key`), and the walk reaches it exactly
    /// when the view is within that cell grown by 0.2 a side.
    pub fn new(entries: Vec<Entry>) -> Self {
        let mut by_instance = HashMap::new();
        for (k, e) in entries.iter().enumerate() {
            by_instance.insert(e.instance, k);
        }
        const RANK: [u8; 8] = [0, 7, 3, 4, 1, 6, 2, 5];
        let mut keyed = Vec::new();
        for (k, e) in entries.iter().enumerate() {
            if e.volumes.is_empty() {
                continue;
            }
            // `wtrig_bounds`: the volumes' boxes' union, about the instance,
            // the low starting at 10,000 and the high at −10,000 (gp−0x454C,
            // gp−0x4548): a box lying past ±100 m on an axis is stretched
            // back to it.
            let (mut lo, mut hi): (V3, V3) = ([10_000.0; 3], [-10_000.0; 3]);
            for v in &e.volumes {
                let (a, b) = volume_box(v);
                for i in 0..3 {
                    if a[i] < lo[i] {
                        lo[i] = a[i];
                    }
                    if hi[i] < b[i] {
                        hi[i] = b[i];
                    }
                }
            }
            let (lo, hi) = (add(lo, e.at), add(hi, e.at));
            let (level, c) = octree_key(lo, hi);
            let s = cell_size(level);
            let lo_cell = c.map(|c| (c as f32 - CELL_MARGIN) * s);
            let hi_cell = c.map(|c| ((c + 1) as f32 + CELL_MARGIN) * s);
            let root = 4 * u8::from(c[0] < 0) + 2 * u8::from(c[1] < 0) + u8::from(c[2] < 0);
            // The path from a level above every root down to the key's.
            let mut path = vec![root];
            for l in (level..31).rev() {
                let a = c.map(|c| c >> (l - level));
                path.push(RANK[(4 * (a[0] & 1) + 2 * (a[1] & 1) + (a[2] & 1)) as usize]);
            }
            keyed.push((path, std::cmp::Reverse(k), Listed { entry: k, lo: lo_cell, hi: hi_cell }));
        }
        keyed.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        Triggers { entries, by_instance, octree: keyed.into_iter().map(|(_, _, l)| l).collect() }
    }

    /// The instance's entry, if it has one.
    pub fn entry(&self, instance: ObjectId) -> Option<&Entry> {
        Some(&self.entries[*self.by_instance.get(&instance)?])
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The info a touched part plays (`0x295DB0`): part k's (part 0's when
    /// k is past the list or its id is 0); none for an instance without an
    /// entry.
    pub fn impact_info(&self, instance: ObjectId, part: usize) -> Option<u32> {
        let e = self.entry(instance)?;
        let k = if part < e.impacts.len() { part } else { 0 };
        let id = *e.impacts.get(k)?;
        if id != 0 { Some(id) } else { e.impacts.first().copied() }
    }
}

/// A view's list (`wtrig_views_init`: the count, up to 67 entries, the
/// position at the last gather).
#[derive(Debug, Clone, Default)]
pub struct View {
    list: Vec<usize>,
    at: Option<V3>,
}

impl View {
    /// `wtrig_gather_view` (`0x2B72F8`): the old list kept while within
    /// 10 cm of where it last gathered; otherwise every entry whose grown
    /// cell holds the view, in the walk's order.
    fn gather(&mut self, t: &Triggers, p: V3) {
        if let Some(last) = self.at
            && length(sub(p, last)) <= REGATHER
        {
            return;
        }
        self.list = t.octree.iter().filter(|l| (0..3).all(|k| l.lo[k] <= p[k] && p[k] <= l.hi[k])).map(|l| l.entry).collect();
        self.at = Some(p);
    }

    /// The entries listed.
    pub fn list(&self) -> &[usize] {
        &self.list
    }
}

/// A sound for the player to start (`sound_start` on a request frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Start {
    pub bank: u32,
    pub slot: u32,
    /// The volume (0–127 once the 3D update clamps it).
    pub volume: i32,
    /// The mix category whose scalar it takes.
    pub cat: usize,
    /// Its place, followed by the 3D update; none for no 3D.
    pub at: Option<V3>,
    /// The 3D update's falloff over distance: the impacts' (30 m, no
    /// cutoff); the volumes' and the crowd's play unattenuated (`+0x24C`),
    /// only turned to their direction.
    pub attenuate: bool,
    pub view: usize,
}

/// What plays the triggers' sounds (the sound object).
pub trait Player {
    /// Starts a sound; its voice, none if it couldn't (the game keeps the
    /// error as the handle: the record stays, silent).
    fn start(&mut self, s: Start) -> Option<u32>;
    /// Whether the voice still plays (`0x2AD278` finds it).
    fn playing(&self, voice: u32) -> bool;
    /// The voice's volume (`+0x64`, which the 3D update clamps).
    fn set_volume(&mut self, voice: u32, volume: i32);
    /// The voice's place (the crowd's voices move with their sources).
    fn place(&mut self, voice: u32, at: V3);
    /// Stops it (`0x2AD318` with 0.25 s: the library's fade over 25 ticks).
    fn stop(&mut self, voice: u32);
    /// `zone_bank_load` (`0x29B540`): true once bank 3 holds `<name>.bnk`;
    /// a new name unloads the last and loads it, false meanwhile.
    fn zone_bank(&mut self, name: &str) -> bool;
    /// `pa_rider_line(sound, 0, 1, view)` for id 77; whether it took.
    fn pa_line(&mut self, view: usize) -> bool;
    /// The view of the focused rider (`sound_focus_rider(−1)`, `+0x870`).
    fn focus_view(&self) -> usize;
    /// The sound object's generator (`0x2ADC88`), for a random info.
    fn rand(&mut self) -> u32;
    /// Starts a MIDI sequence (`0x2A8178` → `0x2A83E0`: a voice of kind 2
    /// on the library's sequencer); its voice, none if it couldn't.
    fn start_sequence(&mut self, s: SequenceStart) -> Option<u32>;
    /// `voice_set_pitch` (`0x2ABBA0`): a voice's pitch (4.12).
    fn set_pitch(&mut self, voice: u32, pitch: i32);
    /// `0x3BC208` on a voice: its bend (64 none).
    fn bend(&mut self, voice: u32, bend: i32);
    /// The sound object's `+0x0C` vtable `+0x14` (`0x290CF8`) for a view:
    /// the anticipation's level (0–2), 3 for none yet.
    fn anticipation(&self, view: usize) -> usize;
}

/// A record's sound (`+0x30`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Handle {
    /// −1: not started.
    None,
    /// −9999: nothing to keep (id 77's).
    Nothing,
    /// A voice (none: the start failed).
    Voice(Option<u32>),
    /// A source of a view's crowd instance.
    Crowd(usize, usize),
}

/// A record (`wtrig_instance_init` `0x2B4898`, 0x70 bytes).
#[derive(Debug, Clone)]
struct Record {
    live: bool,
    instance: ObjectId,
    volume: usize,
    info: u32,
    weight: f32,
    positional: bool,
    centre: V3,
    handle: Handle,
    touched: bool,
    view: usize,
    /// An ambience's name while it holds one.
    name: String,
}

impl Default for Record {
    fn default() -> Self {
        Record { live: false, instance: (0, 0), volume: 0, info: 0, weight: 0.0, positional: false, centre: [0.0; 3], handle: Handle::None, touched: false, view: 0, name: String::new() }
    }
}

/// An info's bank and slot, and whether it was id 77 (`wtrig_info_get`,
/// `0x2B60F8`); none when there's nothing (an id past the table, ids 0 and
/// 1, a special other than 77, or the PA refusing 77's line).
fn info_get(infos: &Infos, id: u32, special: bool, view: usize, p: &mut impl Player) -> Option<(u32, u32, bool)> {
    let info = infos.infos.get(id as usize)?;
    match info.as_ref().map(|i| &i.kind) {
        Some(Kind::Ambience(_)) => Some((ZONE_BANK, 0, false)),
        Some(Kind::Sound { bank, slot }) => Some((*bank, *slot, false)),
        Some(Kind::Random { bank, slots, weights, total }) => {
            let r = ((p.rand() & 0x7FFF) as i32 * total) / 0x7FFF;
            let [a, b, c] = *weights;
            let slot = if r < a {
                slots[0]
            } else if r < b + a {
                slots[1]
            } else if r < c + b + a {
                slots[2]
            } else {
                slots[3]
            };
            Some((*bank, slot, false))
        }
        // `wtrig_info_special` (`0x2B6278`).
        _ if !special => None,
        _ if id == 0x4D => p.pa_line(view).then_some((0, 0, true)),
        _ => None,
    }
}

/// The world triggers' manager (`WorldTriggerManager`, 0x344 bytes).
#[derive(Debug, Clone)]
pub struct Manager {
    records: Vec<Record>,
    /// The instances gated infos play on (`+0x004`, up to 200).
    enabled: Vec<ObjectId>,
    /// The instance the last impact played on (`+0x328`).
    last_impact: Option<ObjectId>,
    /// Triggers on (`+0x334`; `wtrig_set_enabled`).
    pub on: bool,
    /// The two view blocks (the GameModule's `+0x4C`).
    pub views: [View; 2],
}

impl Default for Manager {
    fn default() -> Self {
        Manager { records: vec![Record::default(); RECORDS], enabled: Vec::new(), last_impact: None, on: true, views: Default::default() }
    }
}

impl Manager {
    /// `wtrig_update_view` (`0x2B7570`): a view's tick at its position (the
    /// camera object's eye, `+0x20`). `place` gives an instance's position
    /// now (`+0x40`), else its entry's.
    pub fn update_view(&mut self, t: &Triggers, view: usize, at: V3, place: impl Fn(ObjectId) -> Option<V3>) {
        self.views[view].gather(t, at);
        let list = self.views[view].list.clone();
        for e in list {
            let entry = &t.entries[e];
            let pos = place(entry.instance).unwrap_or(entry.at);
            for (k, v) in entry.volumes.iter().enumerate() {
                if let Some(h) = test(v, pos, at) {
                    self.touch(entry.instance, k, v.info, h, view);
                }
            }
        }
    }

    /// `wtrig_touch_instance` (`0x2B5990`): the record for the instance,
    /// volume and view takes the weight, or a free one starts (none free:
    /// nothing, where the game writes through a null record).
    fn touch(&mut self, instance: ObjectId, volume: usize, info: u32, h: Hit, view: usize) {
        if !self.on {
            return;
        }
        let k = match self.records.iter().position(|r| r.live && r.instance == instance && r.volume == volume && r.view == view) {
            Some(k) => {
                self.records[k].weight = h.weight;
                k
            }
            None => {
                let Some(k) = self.records.iter().position(|r| !r.live) else { return };
                let r = &mut self.records[k];
                (r.live, r.instance, r.volume, r.view, r.info, r.weight, r.positional, r.centre) = (true, instance, volume, view, info, h.weight, h.positional, h.centre);
                k
            }
        };
        self.records[k].touched = true;
    }

    /// `wtrig_instances_update` (`0x2B5AA0`): each live record in turn,
    /// released if untouched since the last frame, else played; then
    /// untouched.
    pub fn frame(&mut self, infos: &Infos, crowds: &mut [Crowd], p: &mut impl Player) {
        for k in 0..RECORDS {
            if !self.records[k].live {
                continue;
            }
            if self.records[k].touched {
                self.play(k, infos, crowds, p);
            } else {
                // The ambience's name to `0x29B688`, an empty stub.
                self.records[k].live = false;
                self.stop(k, crowds, p);
            }
            self.records[k].touched = false;
        }
    }

    /// `wtrig_keep_all` (`0x2B6790`, from the audio's resume `0x29CB98`):
    /// every live record marked touched, so the frame after the pause
    /// releases none.
    pub fn keep_all(&mut self) {
        for r in self.records.iter_mut().filter(|r| r.live) {
            r.touched = true;
        }
    }

    /// `wtrig_instance_stop` (`0x2B5480`): its sound stopped with 0.25 s.
    fn stop(&mut self, k: usize, crowds: &mut [Crowd], p: &mut impl Player) {
        let r = &mut self.records[k];
        match r.handle {
            Handle::Voice(Some(v)) => p.stop(v),
            Handle::Crowd(view, s) => {
                if let Some(c) = crowds.get_mut(view) {
                    c.remove(s, 0.25, p);
                }
            }
            _ => {}
        }
        r.handle = Handle::None;
        r.name.clear();
    }

    /// `wtrig_instance_clear` (`0x2B55C0`): free again, nothing stopped.
    fn clear(&mut self, k: usize) {
        let r = &mut self.records[k];
        (r.live, r.handle, r.touched) = (false, Handle::None, false);
        r.name.clear();
    }

    /// `wtrig_instance_play` (`0x2B4960`). Synced infos (none on the disc)
    /// play as the rest.
    fn play(&mut self, k: usize, infos: &Infos, crowds: &mut [Crowd], p: &mut impl Player) {
        let volume = (self.records[k].weight * 127.0) as i32;
        match self.records[k].handle {
            Handle::None => {}
            Handle::Nothing | Handle::Voice(None) => return,
            Handle::Voice(Some(v)) => {
                if p.playing(v) {
                    p.set_volume(v, volume);
                }
                return;
            }
            Handle::Crowd(view, s) => {
                if let Some(c) = crowds.get_mut(view) {
                    c.set_volume(s, volume);
                }
                return;
            }
        }
        let r = &self.records[k];
        let (id, view, instance, index) = (r.info, r.view, r.instance, r.volume);
        // A CROWD info (`+0x38`) plays through the view's crowd instance.
        let crowd = info_get(infos, id, false, 0, p).is_some_and(|(bank, _, _)| bank == CROWD_BANK);
        // One sound for both views: a volume already live for the other.
        if !crowd && self.records.iter().enumerate().any(|(j, o)| j != k && o.live && o.instance == instance && o.volume == index) {
            return self.clear(k);
        }
        let Some((bank, slot, special)) = info_get(infos, id, true, view, p) else { return self.clear(k) };
        if special {
            self.records[k].handle = Handle::Nothing;
            return;
        }
        if bank == ZONE_BANK {
            // An ambience: the focused rider's view only, one at a time.
            let others = self.records.iter().filter(|o| o.live && !o.name.is_empty() && o.info != id).count();
            if p.focus_view() != view || others > 0 {
                return self.clear(k);
            }
            if self.records[k].name.is_empty() {
                match infos.get(id).map(|i| &i.kind) {
                    Some(Kind::Ambience(name)) => self.records[k].name = name.clone(),
                    _ => return self.clear(k),
                }
            }
            let loaded = p.zone_bank(&self.records[k].name);
            if self.gated_off(infos, id, instance) {
                return self.clear(k);
            }
            if !loaded {
                return;
            }
        } else if self.gated_off(infos, id, instance) {
            return self.clear(k);
        }
        let r = &self.records[k];
        let at = r.positional.then_some(r.centre);
        self.records[k].handle = if crowd {
            match at.and_then(|at| crowds.get_mut(view).and_then(|c| c.add(slot, volume, at, view, p))) {
                Some(s) => Handle::Crowd(view, s),
                None => Handle::None,
            }
        } else {
            Handle::Voice(p.start(Start { bank, slot, volume, cat: CAT_TRIGGER, at, attenuate: false, view }))
        };
    }

    /// A gated info on an instance no impact has enabled.
    fn gated_off(&self, infos: &Infos, id: u32, instance: ObjectId) -> bool {
        infos.get(id).is_some_and(|i| i.gated) && !self.enabled.contains(&instance)
    }

    /// `wtrig_play_info` (`0x2B5C88`) for an impact: any info but an
    /// ambience, at the rider's place as the sound starts, mix 7; a new
    /// instance whose first four volumes name a gated info is enabled.
    #[allow(clippy::too_many_arguments)]
    pub fn impact(&mut self, t: &Triggers, infos: &Infos, instance: ObjectId, id: u32, volume: i32, at: V3, view: usize, p: &mut impl Player) -> Option<u32> {
        if matches!(infos.get(id).map(|i| &i.kind), Some(Kind::Ambience(_))) {
            return None;
        }
        if self.last_impact != Some(instance) {
            let gated = t.entry(instance).is_some_and(|e| e.volumes.iter().take(4).any(|v| infos.get(v.info).is_some_and(|i| i.gated)));
            if gated && !self.enabled.contains(&instance) && self.enabled.len() < ENABLED {
                self.enabled.push(instance);
            }
        }
        self.last_impact = Some(instance);
        let (bank, slot, special) = info_get(infos, id, true, 1, p)?;
        if special {
            return None;
        }
        p.start(Start { bank, slot, volume, cat: CAT_IMPACT, at: Some(at), attenuate: true, view })
    }

    /// `wtrig_reset` (`0x2B65F8`): every record stopped, the enabled list
    /// emptied.
    pub fn reset(&mut self, crowds: &mut [Crowd], p: &mut impl Player) {
        for k in 0..RECORDS {
            if self.records[k].live {
                self.stop(k, crowds, p);
            }
            self.records[k] = Record::default();
        }
        self.enabled.clear();
    }

    /// `wtrig_reset_enabled` (`0x2B6628`): the enabled list emptied alone
    /// (from `audio_race_sound_reset`).
    pub fn reset_enabled(&mut self) {
        self.enabled.clear();
    }

    /// The live records: instance, volume, info, weight (for a debug view
    /// and the tests).
    pub fn live(&self) -> impl Iterator<Item = (ObjectId, usize, u32, f32)> + '_ {
        self.records.iter().filter(|r| r.live).map(|r| (r.instance, r.volume, r.info, r.weight))
    }
}

/// A crowd source: a CROWD record's place and volume, and its voice.
#[derive(Debug, Clone, Copy)]
struct Source {
    at: V3,
    volume: i32,
    voice: usize,
}

/// One of an instance's three voices: its slot (−1 free), its voice, the
/// sources using it and its place.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CrowdVoice {
    slot: i64,
    pub(crate) voice: Option<u32>,
    users: u32,
    at: V3,
}

/// A view's crowd instance (400 bytes, `crowd_create`): up to 15 sources
/// (`+0x20`) blended into up to three voices (`+0xE0`), one per slot of
/// the CROWD bank, and its cheers, falls and anticipation: MIDI sequences
/// at the voices' blend (`crate::crowd`).
#[derive(Debug, Clone)]
pub struct Crowd {
    sources: [Option<Source>; 15],
    pub(crate) voices: [CrowdVoice; 3],
    /// `+0x170`: the voices in use.
    voice_count: usize,
    /// `+0x00`: the view, from the first source.
    pub(crate) view: usize,
    /// `+0x10`, `+0x178`: the blended place and volume last update.
    pub at: V3,
    pub volume: i32,
    /// `+0x174`: the sequence's voice.
    pub(crate) sequence: Option<u32>,
    /// `+0x180`: the anticipation: 0 none, 1 asked for, 2 playing.
    pub(crate) anticipation: u8,
    /// `+0x184`: the cheer's or fall's level (3 none yet), `+0x188` the time
    /// left of its ATTACK + DECAY (s), which bends the voices.
    pub(crate) level: usize,
    pub(crate) bend_left: f32,
    /// `+0x18C`: the last cue while its sequence plays: a cheer's level + 1,
    /// a fall's !level, the anticipation's level (1 or 2); 0 when it ends.
    pub(crate) cue: i32,
}

impl Default for Crowd {
    fn default() -> Self {
        let free = CrowdVoice { slot: -1, voice: None, users: 0, at: [0.0; 3] };
        Crowd { sources: [None; 15], voices: [free; 3], voice_count: 0, view: 0, at: [0.0; 3], volume: 0, sequence: None, anticipation: 0, level: 3, bend_left: 0.0, cue: 0 }
    }
}

/// A source's share against the loudest so far (the game divides as the
/// EE does; a 0 / 0, a silent source on silence, is taken as no share).
fn share(volume: i32, with: i32) -> f32 {
    if with == 0 { 0.0 } else { volume as f32 / with as f32 }
}

fn lerp(a: V3, b: V3, f: f32) -> V3 {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

impl Crowd {
    pub(crate) fn count(&self) -> usize {
        self.sources.iter().flatten().count()
    }

    /// `0x2A5A30` (from `0x2A73A0`): a source in the first free place; a
    /// slot already playing takes it as another user, a new one starts a
    /// voice (bank 5, the source's place and volume, unattenuated, mix 5).
    pub(crate) fn add(&mut self, slot: u32, volume: i32, at: V3, view: usize, p: &mut impl Player) -> Option<usize> {
        if self.count() >= 15 {
            return None;
        }
        let k = self.sources.iter().position(Option::is_none)?;
        let existing = self.voices.iter().position(|v| v.slot == i64::from(slot));
        if self.count() == 0 {
            (self.view, self.at) = (view, at);
        }
        let j = match existing {
            Some(j) => {
                self.voices[j].users += 1;
                self.sources[k] = Some(Source { at, volume, voice: j });
                return Some(k);
            }
            None => self.voices.iter().position(|v| v.users == 0)?,
        };
        self.sources[k] = Some(Source { at, volume, voice: j });
        self.voice_count += 1;
        let view = self.view;
        let v = &mut self.voices[j];
        (v.slot, v.users, v.at) = (i64::from(slot), 1, at);
        v.voice = p.start(Start { bank: CROWD_BANK, slot, volume, cat: CAT_TRIGGER, at: Some(at), attenuate: false, view });
        Some(k)
    }

    /// `0x2A5A00` (from `0x2A7068`): a source's volume.
    fn set_volume(&mut self, k: usize, volume: i32) {
        if let Some(Some(s)) = self.sources.get_mut(k) {
            s.volume = volume;
        }
    }

    /// `0x2A6018` (from `0x2A7000`, with 0.25 s): a source gone; its
    /// voice's last user stops it (the fade) and clears the cue. The last
    /// source gone, the cheer's bend is cut to 0.25 s and the sequence let
    /// go: stopped only for a fade of 0, else left to play on where it is
    /// (an anticipation playing asked for again).
    pub(crate) fn remove(&mut self, k: usize, fade: f32, p: &mut impl Player) {
        let Some(s) = self.sources.get_mut(k).and_then(Option::take) else { return };
        let v = &mut self.voices[s.voice];
        v.users -= 1;
        if v.users == 0 {
            if let Some(id) = v.voice.take() {
                p.stop(id);
            }
            v.slot = -1;
            self.cue = 0;
            self.voice_count -= 1;
        }
        if self.count() == 0 {
            if self.bend_left > 0.25 {
                self.bend_left = 0.25;
            }
            if let Some(seq) = self.sequence.take() {
                if fade == 0.0 {
                    p.stop(seq);
                }
                if self.anticipation == 2 {
                    self.anticipation = 1;
                }
            }
            self.volume = 0;
        }
    }

    /// `sound_emitter_update` (`0x2A4BB0`, from `crowd_tick`), its voices:
    /// the sources in order, each moving the blended place toward it by its
    /// volume over the loudest so far plus its own, the quieter of the two
    /// adding a quarter to the volume; with one voice it takes the whole
    /// blend, with more each its own sources'. A voice that has ended is
    /// started again. Then the sequences ([`Crowd::sequences`]).
    pub fn update(&mut self, levels: &Levels, p: &mut impl Player) {
        let sources: Vec<Source> = self.sources.iter().flatten().copied().collect();
        let Some(first) = sources.first() else { return };
        let (mut pos, mut most, mut more) = ([[0.0; 3]; 3], [0i32; 3], [0i32; 3]);
        let (mut at, mut max, mut extra) = (first.at, first.volume, 0);
        pos[first.voice] = first.at;
        most[first.voice] = first.volume;
        let mut last = first.voice;
        for s in &sources[1..] {
            at = lerp(at, s.at, share(s.volume, max + s.volume));
            let (hi, lo) = if max < s.volume { (s.volume, max) } else { (max, s.volume) };
            (max, extra) = (hi, extra + (lo >> 2));
            if self.voice_count >= 2 {
                let j = s.voice;
                pos[j] = lerp(pos[j], s.at, share(s.volume, most[j] + s.volume));
                if most[j] < s.volume {
                    more[j] += most[j] >> 2;
                    most[j] = s.volume;
                } else {
                    more[j] += s.volume >> 2;
                }
            }
            last = s.voice;
        }
        let volume = max + extra;
        let view = self.view;
        let mut follow = |v: &mut CrowdVoice, place: V3, volume: i32| {
            let Some(id) = v.voice else { return };
            v.at = place;
            if p.playing(id) {
                p.set_volume(id, volume);
                p.place(id, place);
            } else {
                v.voice = p.start(Start { bank: CROWD_BANK, slot: v.slot as u32, volume, cat: CAT_TRIGGER, at: Some(place), attenuate: false, view });
            }
        };
        if self.voice_count == 1 {
            follow(&mut self.voices[last], at, volume);
        } else {
            for (j, v) in self.voices.iter_mut().enumerate() {
                if v.users != 0 {
                    follow(v, pos[j], most[j] + more[j]);
                }
            }
        }
        self.sequences(levels, at, volume, p);
        (self.at, self.volume) = (at, volume);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::watrig::Info;

    #[test]
    fn the_curves() {
        let at = |c: f32| [0.0, 0.25, 0.5, 0.8, 1.0].map(|t| falloff(c, t));
        assert_eq!(at(0.0), [1.0, 0.9375, 0.75, 1.0 - 0.8f32 * 0.8, 0.0]);
        assert_eq!(at(2.9), [1.0, 0.75, 0.5, 1.0 - 0.8f32, 0.0]);
        assert_eq!(at(5.0)[..3], [1.0; 3]);
        assert!((falloff(5.0, 0.85) - 0.5).abs() < 1e-6 && falloff(1.0, 0.0) == 1.0 && falloff(1.0, 1.0) == 0.0);
        assert!((falloff(3.0, 0.0) - 1.0).abs() < 1e-6 && falloff(3.0, 1.0) == 0.0 && falloff(6.0, 0.5) == 0.0);
    }

    fn sphere(info: u32, offset: V3, radius: f32) -> Volume {
        Volume { info, offset, shape: Shape::Sphere { radius, curve: 2.0 } }
    }

    #[test]
    fn the_volume_tests() {
        let s = sphere(41, [0.0, 0.0, 100.0], 1000.0);
        let h = test(&s, [500.0, 0.0, 0.0], [500.0, 500.0, 100.0]).unwrap();
        assert_eq!((h.weight, h.positional, h.centre), (0.5, true, [500.0, 0.0, 100.0]));
        assert!(test(&s, [0.0; 3], [0.0, 1000.0, 100.0]).is_none());
        // An ellipsoid along x: 200 along it, 100 to the side (y), 50 up.
        let e = Volume { info: 90, offset: [0.0; 3], shape: Shape::Ellipsoid { radii: [200.0, 100.0, 50.0], axis: [1.0, 0.0, 0.0], curve: 2.0 } };
        assert_eq!(test(&e, [0.0; 3], [100.0, 0.0, 0.0]).unwrap().weight, 0.75);
        assert_eq!(test(&e, [0.0; 3], [0.0, 50.0, 0.0]).unwrap().weight, 0.75);
        assert_eq!(test(&e, [0.0; 3], [0.0, 0.0, 25.0]).unwrap().weight, 0.75);
        assert!(test(&e, [0.0; 3], [0.0, 0.0, 60.0]).is_none());
        // Its box keeps the signs: (1, 0, 0)·200 + (0, 1, 0)·100 + (0, 0, 1)·50.
        assert_eq!(volume_box(&e), ([-200.0, -100.0, -50.0], [200.0, 100.0, 50.0]));
        let f = Volume { info: 2, offset: [0.0; 3], shape: Shape::FixedSphere { radius: 500.0 } };
        assert_eq!(test(&f, [0.0; 3], [0.5, 0.0, 0.0]).map(|h| (h.weight, h.positional)), Some((1.0, false)));
        assert_eq!(test(&f, [0.0; 3], [2.0, 0.0, 0.0]).unwrap().weight, -10.0);
    }

    /// The key's level and cell; the view finds an entry within the cell
    /// grown by 0.2 a side, which may reach past the volume.
    #[test]
    fn the_octree() {
        // A 166 m sphere about the origin: 0.714 × 332 m makes level 14
        // (163.84 m), and the box fits the cell grown by 0.2 only at 17.
        assert_eq!(octree_key([-16_600.0; 3], [16_600.0; 3]), (17, [0, 0, 0]));
        let (level, c) = octree_key([1000.0, 1000.0, 1000.0], [1100.0, 1100.0, 1100.0]);
        assert_eq!((level, c), (11, [0, 0, 0]));
        let t = Triggers::new(vec![
            Entry { instance: (8, 1), at: [1050.0, 1050.0, 1050.0], impacts: vec![16, 0, 17], volumes: vec![sphere(41, [0.0; 3], 50.0)] },
            Entry { instance: (8, 2), at: [0.0; 3], impacts: vec![0], volumes: vec![] },
        ]);
        let mut v = View::default();
        v.gather(&t, [1050.0, 1050.0, 1050.0]);
        assert_eq!(v.list(), [0]);
        // Within the grown cell (−0.2 × 2048 cm), beyond the sphere.
        let mut v = View::default();
        v.gather(&t, [-400.0, 0.0, 0.0]);
        assert_eq!(v.list(), [0]);
        let mut v = View::default();
        v.gather(&t, [-415.0, 0.0, 0.0]);
        assert!(v.list().is_empty());
        // The list holds while the view stays within 10 cm of its gather.
        v.gather(&t, [-406.0, 0.0, 0.0]);
        assert!(v.list().is_empty());
        v.gather(&t, [-404.0, 0.0, 0.0]);
        assert_eq!(v.list(), [0]);
        assert_eq!((t.impact_info((8, 1), 2), t.impact_info((8, 1), 1), t.impact_info((8, 1), 9), t.impact_info((8, 2), 0)), (Some(17), Some(16), Some(16), Some(0)));
    }

    #[derive(Default)]
    struct Log {
        started: Vec<Start>,
        volumes: Vec<(u32, i32)>,
        stopped: Vec<u32>,
        zone: Option<String>,
        loaded: bool,
    }

    impl Player for Log {
        fn start(&mut self, s: Start) -> Option<u32> {
            self.started.push(s);
            Some(self.started.len() as u32)
        }
        fn playing(&self, v: u32) -> bool {
            !self.stopped.contains(&v)
        }
        fn set_volume(&mut self, v: u32, volume: i32) {
            self.volumes.push((v, volume));
        }
        fn place(&mut self, _: u32, _: V3) {}
        fn stop(&mut self, v: u32) {
            self.stopped.push(v);
        }
        fn zone_bank(&mut self, name: &str) -> bool {
            if self.zone.as_deref() == Some(name) && self.loaded {
                return true;
            }
            self.zone = Some(name.into());
            false
        }
        fn pa_line(&mut self, _: usize) -> bool {
            true
        }
        fn focus_view(&self) -> usize {
            0
        }
        fn rand(&mut self) -> u32 {
            0
        }
        fn start_sequence(&mut self, _: SequenceStart) -> Option<u32> {
            None
        }
        fn set_pitch(&mut self, _: u32, _: i32) {}
        fn bend(&mut self, _: u32, _: i32) {}
        fn anticipation(&self, _: usize) -> usize {
            3
        }
    }

    fn infos() -> Infos {
        let sound = |bank, slot| Some(Info { gated: false, synced: false, kind: Kind::Sound { bank, slot } });
        let mut infos = vec![None; 94];
        infos[16] = sound(2, 49);
        infos[41] = sound(5, 0);
        infos[42] = sound(5, 1);
        infos[45] = sound(8, 45);
        infos[77] = Some(Info { gated: false, synced: false, kind: Kind::Special });
        infos[90] = Some(Info { gated: false, synced: false, kind: Kind::Ambience("PartyLodge".into()) });
        infos[26] = Some(Info { gated: false, synced: false, kind: Kind::Ambience("C_Gen_01".into()) });
        Infos { value: 1.2, infos }
    }

    /// A volume's sound starts as the view enters, follows the weight and
    /// stops as it leaves; an ambience waits for its bank, and one plays at a
    /// time; id 77 keeps nothing.
    #[test]
    fn the_records() {
        let t = Triggers::new(vec![
            Entry { instance: (8, 1), at: [0.0; 3], impacts: vec![16], volumes: vec![sphere(45, [0.0; 3], 1000.0), sphere(77, [0.0; 3], 1000.0)] },
            Entry { instance: (8, 2), at: [500.0, 0.0, 0.0], impacts: vec![16], volumes: vec![sphere(90, [0.0; 3], 1000.0), sphere(26, [0.0; 3], 1000.0)] },
        ]);
        let infos = infos();
        let (mut m, mut p, mut crowds) = (Manager::default(), Log::default(), [Crowd::default()]);
        let tick = |m: &mut Manager, p: &mut Log, crowds: &mut [Crowd], at: V3| {
            m.update_view(&t, 0, at, |_| None);
            m.frame(&infos, crowds, p);
        };
        tick(&mut m, &mut p, &mut crowds, [0.0, 500.0, 0.0]);
        // Bank 8's sound starts (at weight 0.5, unattenuated, placed); 77
        // is nothing; PartyLodge asks for its bank, C_Gen_01 waits its turn.
        assert_eq!(p.started.len(), 1);
        assert_eq!(p.started[0], Start { bank: 8, slot: 45, volume: 63, cat: CAT_TRIGGER, at: Some([0.0; 3]), attenuate: false, view: 0 });
        assert_eq!(p.zone.as_deref(), Some("PartyLodge"));
        assert_eq!(m.live().count(), 3);
        p.loaded = true;
        tick(&mut m, &mut p, &mut crowds, [0.0, 250.0, 0.0]);
        assert_eq!(p.started.len(), 2);
        assert_eq!((p.started[1].bank, p.started[1].slot), (ZONE_BANK, 0));
        assert_eq!(p.volumes, [(1, 95)]);
        // Out of every volume: both stopped, the records free. Both
        // entries' boxes key the same cell, which lists the later first:
        // the ambience's records come first.
        tick(&mut m, &mut p, &mut crowds, [0.0, 5000.0, 0.0]);
        assert_eq!(p.stopped, [2, 1]);
        assert_eq!(m.live().count(), 0);
    }

    /// The retail world (`SSX3_ISO`): every volume of an entry with an
    /// instance is found and touched at weight 1 by a view at its centre.
    #[test]
    fn retail_every_volume_is_found() {
        let Some(iso) = std::env::var_os("SSX3_ISO").map(std::path::PathBuf::from).filter(|p| p.is_file()) else { return };
        let files = ssx3_formats::world::Files::from_iso(&iso).unwrap();
        let w = ssx3_formats::world::World::load(&files.ssb, |_| true).unwrap();
        let places: HashMap<ObjectId, V3> = w.instances.iter().map(|(_, i)| (i.id, [i.matrix[3][0], i.matrix[3][1], i.matrix[3][2]])).collect();
        let entries: Vec<Entry> = w
            .sound_triggers
            .iter()
            .flat_map(|(_, t)| &t.entries)
            .filter_map(|e| Some(Entry { instance: e.instance?, at: *places.get(&e.instance?)?, impacts: e.impacts.clone(), volumes: e.volumes.clone() }))
            .collect();
        let t = Triggers::new(entries);
        assert_eq!(t.octree.len(), 287);
        let mut found = 0;
        for e in t.entries() {
            for (k, v) in e.volumes.iter().enumerate() {
                let mut m = Manager::default();
                m.update_view(&t, 0, add(e.at, v.offset), |_| None);
                assert!(m.live().any(|(i, j, id, weight)| i == e.instance && j == k && id == v.info && weight == 1.0), "{:?} volume {k}", e.instance);
                found += 1;
            }
        }
        assert_eq!(found, 290);
    }

    /// Two CROWD volumes of one slot share a voice, placed between them by
    /// their volumes; a third of another slot gets its own.
    #[test]
    fn the_crowd() {
        let (mut c, mut p) = (Crowd::default(), Log::default());
        let a = c.add(0, 100, [0.0; 3], 0, &mut p).unwrap();
        let b = c.add(0, 50, [300.0, 0.0, 0.0], 0, &mut p).unwrap();
        assert_eq!((a, b, p.started.len()), (0, 1, 1));
        c.update(&Levels::default(), &mut p);
        // 0 + (300 − 0) × 50 / 150; 100 + 50 / 4.
        assert_eq!((c.at, c.volume), ([100.0, 0.0, 0.0], 112));
        assert_eq!(p.volumes, [(1, 112)]);
        c.add(1, 40, [0.0, 400.0, 0.0], 0, &mut p).unwrap();
        p.volumes.clear();
        c.update(&Levels::default(), &mut p);
        assert_eq!(p.volumes, [(1, 112), (2, 40)]);
        c.remove(a, 0.25, &mut p);
        c.remove(b, 0.25, &mut p);
        assert_eq!(p.stopped, [1]);
    }
}
