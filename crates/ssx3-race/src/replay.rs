//! Replaying a trace of the game (`ssx3-probe trace`) through the port
//! (`docs/traces.md`): the trace's rows, the riders seated as the game had
//! them at its start, each row's steps with the pads the game sampled, and
//! the comparison with the game's riders where the port parts from them
//! (with `resync`, the port taking the game's state there), and the
//! partings counted by kind ([`Score`]). `ride-trace` reports on it, the
//! trace test keeps its score, the game crate's trace view draws it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::error::Error;
use std::sync::Arc;

use glam::{Quat, Vec3};
use ssx3_formats::world::{World, names::Names};

use ssx3_rider::board::{Board, Tuning};
use ssx3_rider::collide::{self, CollisionWorld};
use crate::race::Race;
use crate::save_state::{SaveState, Setup};
use crate::{line, pad};

/// What the trace shows of a rider at a row.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Seen {
    pub pos: Vec3,
    pub vel: Vec3,
    pub fwd: Vec3,
    pub up: Vec3,
    /// The root's rotation (`+0x120`, `rot0`–`rot3`), when the trace has it
    /// (the player's).
    pub rot: Option<glam::Quat>,
    pub normal: Vec3,
    pub lean: f32,
    pub crouch: f32,
    pub brake: f32,
    pub scale: f32,
    pub height: f32,
    pub rock: f32,
    pub mode: u32,
    pub state: u32,
    pub left: Option<i32>,
    /// The stance flag (`+0x320`: the model turned round, its clips
    /// mirrored; riding switch toggles it), when the trace has it.
    pub flag: Option<bool>,
    pub hidden: Hidden,
    /// The anim layer 2 plays (its id), when the trace has it.
    pub anim: Option<u16>,
    /// The crash's, the reset's and the finish's objects, when the trace
    /// has them.
    pub objects: Objects,
    /// The landing predictor's status, search time and time now, when the
    /// trace has them ([`Row::pred`]).
    pub pred: Option<(u32, f32, f32)>,
}

/// What the trace holds of the states' objects (each keeps its last values
/// outside its state), for resyncing in them: the crash's (`machine+0x2C0`,
/// `docs/code/crash.md`) phase (`+0x00`), the crash anim's share saved with
/// the root's transform (`+0x50`, saved while short of 0.95 of it), the hit
/// flag and its velocity (`+0x54`, `+0x60`) and the recover meter
/// (`+0x70`); the reset's (`machine+0x350`) kind not 0 (`+0x00`) and
/// progress (`+0x04`); the finish's phase (`machine+0x360`); and the
/// transforms the crash anim saved (`+0x10`–`+0x4C`). The other riders'
/// columns hold the crash's (its phase, meter, saved share, hit and
/// transforms, from `det-f.csv` on) and the reset's progress only.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Objects {
    pub crash: Option<u32>,
    pub crash_share: Option<f32>,
    pub hit: Option<Option<Vec3>>,
    pub recover: Option<f32>,
    pub reset_kind: Option<bool>,
    pub reset_progress: Option<f32>,
    pub finish: Option<u32>,
    /// The hips' and `board_childg`'s world transforms saved in the crash
    /// anim (`+0x10`–`+0x4C`: each a place with w 1, then a rotation x y z
    /// w), when the trace has them (`crash_saved0`–`15`).
    pub saved: Option<[f32; 16]>,
    /// The tumble's turn in the air and the lost board, when the trace has
    /// them (recordings after det-g).
    pub tumble: Tumble,
}

/// What `phys_tumble_air` (`0x137750`) turns the root toward and the lost
/// board, each when the trace has it: the predictor's landing point,
/// normal and incoming velocity (`pred_point`, `pred_normal`, `pred_dir`:
/// `+0x00`, `+0x20`, `+0x10` with its fourth word, which `air_orient`'s
/// test for no direction reads), the tumble object's (`machine+0x30`) "in
/// the air" and spin vector (`tumble_air`, `tumble_spin`: `+0x00`,
/// `+0x30`), and the lost board (`lost_board_on`, `_pos`, `_rot`:
/// `Rider+0x150`, `+0x130`, `+0x140`; `tumble_board_vel`, `_spin`: the
/// tumble object's `+0x10`, `+0x20`).
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Tumble {
    pub landing: Option<(Vec3, Vec3, [f32; 4])>,
    pub air: Option<bool>,
    pub spin: Option<Vec3>,
    pub board: Option<ssx3_rider::board::LostBoard>,
    pub board_on: Option<bool>,
}

impl Objects {
    /// The crash's saved transforms ([`Objects::saved`]): the hips' and
    /// `board_childg`'s place and rotation, once a crash has saved them
    /// (the places' w 1).
    pub fn saved_transforms(&self) -> Option<((Vec3, Quat), (Vec3, Quat))> {
        let s = self.saved.filter(|s| s[3] == 1.0)?;
        let at = |k: usize| (Vec3::new(s[k], s[k + 1], s[k + 2]), Quat::from_xyzw(s[k + 4], s[k + 5], s[k + 6], s[k + 7]));
        Some((at(0), at(8)))
    }
}

/// A sub-clip of an instance: its clip (the key's high bits), time and
/// length (s), weight, and whether it is active.
pub type SubClip = (u32, f32, f32, f32, bool);

/// An anim layer's instance as the trace holds it (`anim_track_instances`,
/// traces from 13 on).
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Instance {
    /// Its three sub-clips.
    pub clips: [SubClip; 3],
    /// The playback rate (`+0x90`).
    pub rate: f32,
    /// The fade (`anim_fade_step`): the weight, its goal, the seconds left.
    pub fade: [f32; 3],
}

/// What the trace holds of a rider's state beyond what it shows, which
/// seating and resyncing take with it, each part when the trace has it.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Hidden {
    /// The lean's, the brake's and the crouch's rate and target (`+0x1F4`,
    /// `+0x218`, `+0x224`), and the riding anim's lean, its rate and its
    /// aim (`+0x1FC`).
    pub lean: Option<[f32; 2]>,
    pub brake: Option<[f32; 2]>,
    pub crouch: Option<[f32; 2]>,
    pub lean_anim: Option<[f32; 3]>,
    /// The pitch's and the board alignment's value, rate and target
    /// (`+0x208`, `+0x2BC`).
    pub pitch: Option<[f32; 3]>,
    pub align: Option<[f32; 3]>,
    /// The spring's two lengths (`machine+0x04`).
    pub spring: Option<[f32; 2]>,
    /// The speed cap (`+0x2E4`), the boost (`+0x2FC`), the meter
    /// (`+0x2F8`), and the pads' speed and trick boosts' time left
    /// (`+0x2E8`, `+0x2EC`).
    pub cap: Option<f32>,
    pub boost: Option<f32>,
    pub meter: Option<f32>,
    pub boosts: Option<[f32; 2]>,
    /// The spin carried onto the ground (`+0x2DC`).
    pub ground_spin: Option<f32>,
    /// The step the board last came on to the ground (`machine+0x10`).
    pub touched: Option<i32>,
    /// The trick level (`+0x2F4`) and its timer (`+0x2F0`), the tricks'.
    pub level: Option<u8>,
    pub level_timer: Option<f32>,
    /// The grind stance (`+0x328`), which a rail's crouch and takeoff read.
    pub grind: Option<u8>,
    /// The ground's forward and side as the last probe set them (`+0x3A0`,
    /// `+0x3B0`), which traces from 2026-10-11 on hold: before the up's
    /// turn, so not the frame's at the row's end.
    pub ground: Option<[[f32; 3]; 2]>,
    /// The board's normal (`+0x390`, `bnormal`), which the bump
    /// absorption's drop and the pose's board alignment read; the
    /// player's, and the other riders' from traces that hold it.
    pub board_normal: Option<[f32; 3]>,
    /// The body's bump absorption (`+0x2C8`: value, rate, target; the
    /// player's from trace 13 on, the other riders' from `det-c.csv` on).
    pub absorb: Option<[f32; 3]>,
}

impl Hidden {
    /// Into a board (the meter is the tricks', `take_meter`).
    fn apply(&self, b: &mut Board) {
        let smoothed = |v: [f32; 3]| ssx3_rider::lean::Smoothed { value: v[0], rate: v[1], target: v[2] };
        if let Some([f, s]) = self.ground {
            (b.ground.fwd, b.ground.side) = (Vec3::from(f), Vec3::from(s));
        }
        if let Some([rate, target]) = self.lean {
            (b.smooth.lean.rate, b.smooth.lean.target) = (rate, target);
        }
        if let Some([rate, target]) = self.brake {
            (b.smooth.brake.rate, b.smooth.brake.target) = (rate, target);
        }
        if let Some([rate, target]) = self.crouch {
            (b.smooth.crouch.rate, b.smooth.crouch.target) = (rate, target);
        }
        if let Some([value, rate, target]) = self.lean_anim {
            (b.smooth.lean.anim, b.smooth.lean.anim_rate, b.smooth.lean.anim_target) = (value, rate, target);
        }
        if let Some(v) = self.pitch {
            b.smooth.pitch = smoothed(v);
        }
        if let Some(v) = self.align {
            b.smooth.align = smoothed(v);
        }
        if let Some(s) = self.spring {
            b.ground_mode.spring = s;
        }
        if let Some(c) = self.cap {
            b.boosts.cap = c;
        }
        if let Some(v) = self.boost {
            b.boosts.boost = v;
        }
        if let Some([speed, trick]) = self.boosts {
            (b.boosts.speed_boost, b.boosts.trick_boost) = (speed, trick);
        }
        if let Some(s) = self.ground_spin {
            b.ground_spin = s;
        }
        if let Some(t) = self.touched {
            b.ground_mode.touched = t;
        }
        if let Some(g) = self.grind {
            b.rails.grind_kept = g;
        }
        if let Some(n) = self.board_normal {
            b.take_board_normal(Vec3::from(n));
        }
    }
}

/// Another rider at a row (`r{slot}_…`): what it shows, its character's
/// style mask (`+0x364`), its own stance (`+0x324`) and its index in the
/// race (`+0x86C`).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Other {
    pub seen: Seen,
    pub style: u32,
    pub stance: u32,
    pub index: u32,
    /// The model's size (`[rider+0x780]+0x140`), when the trace has it.
    pub size: Option<f32>,
    /// The glance timer (`+0x35C`) and the AI controller's recorded fields
    /// (as [`crate::ai::Brain::recorded`] names them), when the trace has
    /// them.
    pub glance: Option<f32>,
    pub ai: Option<[f32; 13]>,
    /// Its posed board root, hips and sphere tree's spheres in the world
    /// (`r{slot}_board`, `_hips`, `_tree0_`…), when the trace has them
    /// (October 2026 on), as the player's ([`Row::board`], [`Row::tree`]).
    pub board: Option<Vec3>,
    pub hips: Option<Vec3>,
    pub tree: Option<[Vec3; 10]>,
    /// The distance along its AI path and the path's heading there
    /// (`+0x4C4`, `+0x4CC`), when the trace has them.
    pub path: Option<(f32, f32)>,
    /// Its near set's rail segments, as `ssx3-probe` counts them
    /// (`near_rails`, `near_rail_ids`: [`ssx3_rider::rail::Rails::near_rails`]),
    /// when the trace has them.
    pub near_rails: Option<(u32, u32)>,
    /// Layer 1's newest instance and layers 0–2's instances, as the
    /// player's ([`Row::inst1`], [`Row::layers`]), when the trace has them
    /// (`det-e.csv` on).
    pub inst1: Option<Option<Instance>>,
    pub layers: Layers,
    /// The drawn rider's matrix's side and forward (`r{slot}_model_side`,
    /// `_model_fwd`: `+0x160`, `+0x170`), as the player's [`Row::model`],
    /// when the trace has them (2026-10-15 on).
    pub model: Option<(Vec3, Vec3)>,
    /// Its revenge target (`r{slot}_revenge0`: `+0xF8`, the slot
    /// `riders_revenge` set, −1 for none), when the trace has it
    /// (2026-10-15 on).
    pub revenge: Option<i32>,
    /// Its rail step (`machine+0xB0`) and smoothed balance, reach and grind
    /// blend (`r{slot}_rail_dir`…, as the player's [`Row::rail`]), when the
    /// trace has them.
    pub rail: Option<RailRow>,
}

/// A rider's anim layers 0–2 (the controller's tracks, `[[rider+0x784]+0x50]`),
/// each its newest instances, newest first (`layer{l}_{i}_…`).
pub type Layers = [[Option<Instance>; 3]; 3];

/// A tick of the trace.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub tick: u32,
    pub torn: bool,
    /// The pad cache's read index (one slot a step, of 30).
    pub slot: u32,
    /// The pad samples the step took and the two before it (the pad
    /// cache's), the step's first.
    pub samples: [[f32; pad::VALUES]; 3],
    pub held: [bool; pad::VALUES],
    pub pos: Vec3,
    pub vel: Vec3,
    pub fwd: Vec3,
    pub up: Vec3,
    /// The root's rotation (`+0x120`), when the trace has it.
    pub rot: Option<glam::Quat>,
    pub normal: Vec3,
    pub lean: f32,
    pub scale: f32,
    /// The crouch and the brake (`+0x220`, `+0x214`), for the comparison.
    pub crouch: f32,
    pub brake: f32,
    /// The board's height above the ground (`+0x454`).
    pub height: f32,
    /// The surface type (`+0x438`: the ground's, a rail's on one), when the
    /// trace has it.
    pub surface: Option<u16>,
    /// The anim layer 2 plays (its id, the anim controller's third word),
    /// when the trace has it.
    pub layer2: Option<u16>,
    /// Layer 2's newest instance and the one before it, when the trace has
    /// them (from 13 on).
    pub inst2: [Option<Instance>; 2],
    /// Layers 0–2's newest instances each (`layer{l}_{i}_…`), newest
    /// first, when the trace has them: two deep, three from `det-e.csv` on.
    pub layers: Layers,
    /// The glance timer (`+0x35C`), when the trace has it.
    pub glance: Option<f32>,
    /// The last wall's normal (`+0x3E0`, fading), when the trace has it.
    pub last_wall: Option<Vec3>,
    /// Layer 1's newest instance (an overlay, a reaction, a glance), when
    /// the trace has the layers: None inside if the layer is empty.
    pub inst1: Option<Option<Instance>>,
    /// The posed board root in the world, when the trace has it.
    pub board: Option<Vec3>,
    /// The heading along the rider's AI path (`+0x4CC`, rad), when the
    /// trace has it.
    pub aim: Option<f32>,
    /// The landing predictor's status (`+0xAC`), its search's or landing's
    /// time (`+0x98`) and the time now (`+0xA0`), when the trace has them.
    pub pred: Option<(u32, f32, f32)>,
    /// The air state's fields (`machine+0x230`, as
    /// [`ssx3_rider::air::Rotation::recorded`] orders them), when the trace has
    /// them.
    pub air: Option<[f32; 13]>,
    pub mode: u32,
    pub state: u32,
    /// The race's state (4 the countdown, 5 the race) and its countdown
    /// (ticks), and the gate's rock, when the trace has them.
    pub race: Option<(u32, i32)>,
    pub rock: f32,
    /// The step the board last left the ground (the machine's `+0x14`).
    pub left: Option<i32>,
    /// The stance flag (`+0x320`), when the trace has it.
    pub flag: Option<bool>,
    pub hidden: Hidden,
    /// The states' objects ([`Objects`]).
    pub objects: Objects,
    pub rand: [u32; 6],
    /// The player's style mask and model size, when the trace has them.
    pub style: Option<u32>,
    pub size: Option<f32>,
    /// The rail step's state, the pitch and the board's alignment weight,
    /// when the trace has them.
    pub rail: Option<RailRow>,
    pub pitch: Option<f32>,
    pub align: Option<f32>,
    /// The other riders, by their slot in the race.
    pub others: Vec<Other>,
    /// The player's posed bones in the world, as the last pose left them
    /// (the model's `+0x2C`, by its bone indices; [`bone_parents`] gives
    /// their tree), when the trace has them.
    pub bones: Vec<Vec3>,
    /// The drawn rider's up (`+0x180`: the model's, the trick's rotation
    /// in it), which the air's touchdown looks along.
    pub drawn: Option<Vec3>,
    /// The drawn rider's matrix's side and forward (`+0x160`, `+0x170`;
    /// `drawn` its up), when the trace has them.
    pub model: Option<(Vec3, Vec3)>,
    /// The drawn rider's matrix's translation (`+0x190`), when the trace
    /// has it.
    pub model_pos: Option<Vec3>,
    /// The body's bump absorption (`+0x2C8`), when the trace has it.
    pub absorb: Option<f32>,
    /// The game's sphere tree's spheres in the world (`RiderSphereTree`,
    /// in [`ssx3_rider::pose::SPHERES`]' order), when the trace has them.
    pub tree: Vec<Vec3>,
    /// The predicted landing's point and normal (the predictor's `+0x00`,
    /// `+0x20`): where the game's own query met the world.
    pub pred_hit: Option<(Vec3, Vec3)>,
    /// The last ground probe's point (`+0x460`) and its place on the curved
    /// patch (`+0xAAC`, `+0xAB0`), when the trace has them (2026-10-11 on).
    pub ground_hit: Option<(Vec3, [f32; 2])>,
    /// The player's near set's rail segments, as the other riders'
    /// ([`Other::near_rails`]).
    pub near_rails: Option<(u32, u32)>,
    /// The other riders' posed bones in the world (`r{slot}_bone{i}p{parent}_{w}`),
    /// in [`Row::others`]' order, as the player's [`Row::bones`]; empty
    /// for a rider the trace hasn't them for (2026-10-15 on).
    pub other_bones: Vec<Vec<Vec3>>,
    /// The player's pad words as its state step took them (its replay
    /// channel's newest runs, [`PadRuns`]), when the trace has them
    /// (2026-10-15 on).
    pub pad_runs: Option<PadRuns>,
}

/// The newest runs of the player's replay channel (`machine+0xDF8`;
/// `replay_pad` `0x26CEA0` records the pad words `player_make_input`
/// `0x127998` built each tick the replay records), as `ssx3-probe` reads
/// them with a row: the runs' count (`pad_runs0`) and the newest three,
/// newest first (`pad_run{j}_0`, `_1`: word 0's low 12 bits the run's
/// length in ticks).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct PadRuns {
    pub count: u32,
    pub runs: [Option<ssx3_rider::pad_word::Words>; 3],
}

impl PadRuns {
    /// The pad words of the `steps` ticks from `prev`'s row to this one,
    /// oldest first, where the channel recorded every one of them (the
    /// runs that grew since `prev` add up to `steps`, the oldest of them
    /// `prev`'s newest); `None` otherwise (the replay not recording, held,
    /// or more runs than the row holds).
    pub fn words_since(&self, prev: &PadRuns, steps: usize) -> Option<Vec<ssx3_rider::pad_word::Words>> {
        let len = |w: ssx3_rider::pad_word::Words| (w[0] & 0xfff) as usize;
        let bare = |w: ssx3_rider::pad_word::Words| [w[0] & !0xfff, w[1]];
        let d = self.count.checked_sub(prev.count)? as usize;
        let last = prev.runs[0]?;
        let old = (*self.runs.get(d)?)?;
        if bare(old) != bare(last) || len(old) < len(last) {
            return None;
        }
        let mut out = vec![bare(old); len(old) - len(last)];
        for j in (0..d).rev() {
            let w = self.runs[j]?;
            out.extend(std::iter::repeat_n(bare(w), len(w)));
        }
        (out.len() == steps).then_some(out)
    }
}

/// The game's rail step (`machine+0xB0`) and the rail's smoothed values
/// (value, rate, target), for resyncing on a rail.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct RailRow {
    pub dir: Vec3,
    pub tilt: f32,
    pub time: f32,
    pub share: f32,
    pub yaw: f32,
    pub stance: u32,
    pub balance: [f32; 3],
    pub reach: [f32; 3],
    pub blend: [f32; 3],
}

impl Row {
    /// The player as the trace shows it.
    pub fn seen(&self) -> Seen {
        Seen {
            pos: self.pos,
            vel: self.vel,
            fwd: self.fwd,
            up: self.up,
            rot: self.rot,
            normal: self.normal,
            lean: self.lean,
            crouch: self.crouch,
            brake: self.brake,
            scale: self.scale,
            height: self.height,
            rock: self.rock,
            mode: self.mode,
            state: self.state,
            left: self.left,
            flag: self.flag,
            hidden: self.hidden,
            anim: self.layer2,
            objects: self.objects,
            pred: self.pred,
        }
    }
}

/// The characters by index, as [`ssx3_rider::board::character`] numbers them.
pub const CHARACTERS: [&str; 10] = ["moby", "kaori", "arielle", "mac", "zoe", "grommet", "elise", "rocco", "psymon", "deiter"];

/// The character a style mask names (`+0x364`: one bit per character,
/// set in the rider's setup from its index).
pub fn character_of(style: u32) -> Option<usize> {
    [1, 4, 0x20, 2, 8, 0x100, 0x200, 0x80, 0x10, 0x40].iter().position(|&m| m == style)
}

/// The posed bones' columns (`bone{i}p{parent}_{w}`, the parent −1 for a
/// root), by bone: its parent and its three coordinates' columns.
fn bone_columns(header: &HashMap<&str, usize>, prefix: &str) -> Vec<(Option<usize>, [usize; 3])> {
    let mut bones: Vec<(usize, Option<usize>, [usize; 3])> = header
        .iter()
        .filter_map(|(n, &x)| {
            let (i, parent) = n.strip_prefix(prefix)?.strip_prefix("bone")?.strip_suffix("_0")?.split_once('p')?;
            let c = |w: usize| header.get(format!("{prefix}bone{i}p{parent}_{w}").as_str()).copied();
            Some((i.parse().ok()?, parent.parse().ok(), [x, c(1)?, c(2)?]))
        })
        .collect();
    bones.sort_unstable_by_key(|b| b.0);
    bones.into_iter().map(|(_, parent, c)| (parent, c)).collect()
}

/// Each of the player's posed bones' parent (`None` for a root), as a
/// trace's [`Row::bones`] hold them; empty for a trace without them.
pub fn bone_parents(text: &str) -> Vec<Option<usize>> {
    let header: HashMap<&str, usize> = text.lines().next().unwrap_or("").split(',').enumerate().map(|(i, n)| (n, i)).collect();
    bone_columns(&header, "").into_iter().map(|(parent, _)| parent).collect()
}

/// The trace's rows, from its CSV.
pub fn parse(text: &str) -> Result<Vec<Row>, Box<dyn Error>> {
    let mut lines = text.lines();
    let header: HashMap<&str, usize> = lines.next().ok_or("empty trace")?.split(',').enumerate().map(|(i, n)| (n, i)).collect();
    let bones = bone_columns(&header, "");
    let col = |n: &str| header.get(n).copied().ok_or_else(|| format!("no column {n}"));
    // The other riders' slots, from their columns (`r{slot}_pos0`).
    let mut slots: Vec<u32> = header.keys().filter_map(|n| n.strip_prefix('r')?.strip_suffix("_pos0")?.parse().ok()).collect();
    slots.sort_unstable();
    let other_bones: Vec<_> = slots.iter().map(|k| bone_columns(&header, &format!("r{k}_"))).collect();
    let mut rows = Vec::new();
    let mut lines = lines.peekable();
    while let Some(line) = lines.next() {
        let f: Vec<&str> = line.split(',').collect();
        // A recording stopped part-way through writing its last row.
        if lines.peek().is_none() && f.len() < header.len() {
            break;
        }
        let num = |n: &str| -> Result<f32, Box<dyn Error>> { Ok(f.get(col(n)?).ok_or("short row")?.parse()?) };
        let int = |n: &str| -> Result<u32, Box<dyn Error>> { Ok(f.get(col(n)?).ok_or("short row")?.parse()?) };
        // A recording left running past the race reads the race's freed
        // memory: its ticks leap ahead (det-h's last three rows, 7188 →
        // 4801560); the race ended at the row before.
        if let (Some(last), Ok(tick)) = (rows.last().map(|r: &Row| r.tick), int("tick"))
            && tick > last + 600
        {
            break;
        }
        let v3 = |n: &str| -> Result<Vec3, Box<dyn Error>> { Ok(Vec3::new(num(&format!("{n}0"))?, num(&format!("{n}1"))?, num(&format!("{n}2"))?)) };
        // A rider's hidden state, by its columns' prefix.
        let hidden = |p: &str| {
            let words = |n: &str, k: usize| (0..k).map(|w| num(&format!("{p}{n}{w}")).ok()).collect::<Option<Vec<f32>>>();
            let two = |n: &str| words(n, 2).map(|v| [v[0], v[1]]);
            let three = |n: &str| words(n, 3).map(|v| [v[0], v[1], v[2]]);
            let one = |n: &str| words(n, 1).map(|v| v[0]);
            Hidden {
                lean: two("lean_aim"),
                brake: two("brake_aim"),
                crouch: two("crouch_aim"),
                lean_anim: three("lean_anim"),
                pitch: three("pitch"),
                align: three("align"),
                spring: two("spring"),
                cap: one("cap"),
                boost: one("boost"),
                meter: one("meter"),
                boosts: two("boosts"),
                ground_spin: one("rates"),
                touched: one("touched").map(|t| t as i32),
                level: one("level").map(|l| l as u8),
                level_timer: one("level_timer"),
                grind: one("grind").map(|g| g as u8),
                ground: three("ground_fwd").zip(three("ground_side")).map(|(f, s)| [f, s]),
                board_normal: three("bnormal"),
                absorb: three("absorb"),
            }
        };
        // A rider's states' objects, by its columns' prefix.
        let objects = |p: &str| {
            let one = |n: &str| num(&format!("{p}{n}0")).ok();
            Objects {
                crash: one("crash").map(|v| v as u32),
                crash_share: one("crash_time"),
                hit: one("crash_hit").and_then(|h| Some((h != 0.0).then_some(v3(&format!("{p}crash_hit_vel")).ok()?))),
                recover: one("recover"),
                reset_kind: one("reset_kind").map(|k| k != 0.0),
                reset_progress: one("reset_progress"),
                finish: one("finish").map(|v| v as u32),
                saved: (0..16).map(|k| num(&format!("{p}crash_saved{k}")).ok()).collect::<Option<Vec<_>>>().map(|v| std::array::from_fn(|k| v[k])),
                tumble: {
                    let v = |n: &str| v3(&format!("{p}{n}")).ok();
                    let four = |n: &str| (0..4).map(|k| num(&format!("{p}{n}{k}")).ok()).collect::<Option<Vec<_>>>().map(|v| [v[0], v[1], v[2], v[3]]);
                    Tumble {
                        landing: v("pred_point").zip(v("pred_normal")).zip(four("pred_dir")).map(|((a, n), d)| (a, n, d)),
                        air: one("tumble_air").map(|a| a != 0.0),
                        spin: v("tumble_spin"),
                        board: v("lost_board_pos").zip(four("lost_board_rot")).zip(v("tumble_board_vel").zip(v("tumble_board_spin"))).map(|((pos, r), (vel, spin))| ssx3_rider::board::LostBoard { pos, rot: Quat::from_xyzw(r[0], r[1], r[2], r[3]), vel, spin }),
                        board_on: one("lost_board_on").map(|o| o != 0.0),
                    }
                },
            }
        };
        let mut samples = [[0.0; pad::VALUES]; 3];
        let mut held = [false; pad::VALUES];
        for k in 0..pad::VALUES {
            held[k] = int(&format!("held{k}"))? != 0;
            for (j, s) in samples.iter_mut().enumerate() {
                s[k] = num(&format!("s{j}_{k}"))?;
            }
        }
        let mut rand = [0; 6];
        for (w, r) in rand.iter_mut().enumerate() {
            *r = int(&format!("rand{w}"))?;
        }
        // Posed bones by their columns ([`bone_columns`]).
        let posed = |bones: &[(Option<usize>, [usize; 3])]| -> Result<Vec<Vec3>, Box<dyn Error>> {
            let at = |c: usize| -> Result<f32, Box<dyn Error>> { Ok(f.get(c).ok_or("short row")?.parse()?) };
            bones.iter().map(|(_, c)| Ok(Vec3::new(at(c[0])?, at(c[1])?, at(c[2])?))).collect()
        };
        // A layer's instance (`layer<L>_<i>_…`), when it holds one.
        let instance = |p: &str| -> Option<Instance> {
            let p = |n: &str| format!("{p}_{n}");
            let clip = |s: usize| -> Result<SubClip, Box<dyn Error>> {
                Ok((int(&p(&format!("clip{s}_0")))? >> 8, num(&p(&format!("time{s}_0")))?, num(&p(&format!("time{s}_1")))?, num(&p(&format!("weight{s}_0")))?, int(&p(&format!("active{s}_0")))? != 0))
            };
            (|| -> Result<Instance, Box<dyn Error>> {
                // Before trace 13 no rate, and the fade's first two only.
                // An unused sub-clip may hold leftovers that don't parse
                // (a negative key): inactive.
                let unused = |s: usize| clip(s).unwrap_or((0, 0.0, 0.0, 0.0, false));
                Ok(Instance { clips: [clip(0)?, unused(1), unused(2)], rate: num(&p("rate0")).unwrap_or(1.0), fade: [num(&p("fade0"))?, num(&p("fade1"))?, num(&p("fade2")).unwrap_or(0.0)] })
            })()
            .ok()
        };
        // A rider's layers 0–2, newest first (`{p}layer<L>_<i>_…`).
        let layers = |p: &str| [0, 1, 2].map(|l| [0, 1, 2].map(|i| instance(&format!("{p}layer{l}_{i}"))));
        // The rail step and the rail's smoothed values (`{p}rail_dir`…).
        let rail = |p: &str| -> Option<RailRow> {
            let three = |n: &str| -> Result<[f32; 3], Box<dyn Error>> { Ok([num(&format!("{p}{n}0"))?, num(&format!("{p}{n}1"))?, num(&format!("{p}{n}2"))?]) };
            (|| -> Result<RailRow, Box<dyn Error>> {
                Ok(RailRow {
                    dir: v3(&format!("{p}rail_dir"))?,
                    tilt: num(&format!("{p}rail_tilt0"))?,
                    time: num(&format!("{p}rail_time0"))?,
                    share: num(&format!("{p}rail_share0"))?,
                    yaw: num(&format!("{p}rail_yaw0"))?,
                    stance: int(&format!("{p}grind0"))?,
                    balance: three("balance")?,
                    reach: three("reach")?,
                    blend: three("grind_blend")?,
                })
            })()
            .ok()
        };
        rows.push(Row {
            tick: int("tick")?,
            torn: int("torn")? != 0,
            slot: int("slot")?,
            samples,
            held,
            pos: v3("pos")?,
            vel: v3("vel")?,
            fwd: v3("fwd")?,
            up: v3("up")?,
            rot: (|| -> Result<glam::Quat, Box<dyn Error>> { Ok(glam::Quat::from_xyzw(num("rot0")?, num("rot1")?, num("rot2")?, num("rot3")?)) })().ok(),
            normal: v3("normal")?,
            lean: num("lean0")?,
            scale: num("scale0")?,
            crouch: num("crouch0").unwrap_or(0.0),
            brake: num("brake0").unwrap_or(0.0),
            height: num("height0").unwrap_or(0.0),
            surface: int("surface0").ok().map(|s| s as u16),
            layer2: int("anim2").ok().map(|a| a as u16),
            glance: num("glance0").ok(),
            last_wall: v3("last_wall").ok(),
            inst1: col("layer1_0_clip0_0").ok().map(|_| instance("layer1_0")),
            inst2: [0, 1].map(|i| instance(&format!("layer2_{i}"))),
            layers: layers(""),
            board: v3("board").ok(),
            aim: num("aim0").ok(),
            pred: int("pred_status0").and_then(|s| Ok((s, num("pred_times0")?, num("pred_times2")?))).ok(),
            air: (|| -> Result<[f32; 13], Box<dyn Error>> {
                let names = ["air_sub0", "air_phase0", "air_target0", "air_target1", "air_angle0", "air_angle1", "air_turned0", "air_turned1", "air_adjust0", "air_adjust1", "air_speed0", "air_speed1", "air_share0"];
                let mut v = [0.0; 13];
                for (o, n) in v.iter_mut().zip(names) {
                    *o = num(n)?;
                }
                Ok(v)
            })()
            .ok(),
            mode: int("mode")?,
            state: int("state")?,
            race: match (int("race"), num("countdown")) {
                (Ok(r), Ok(c)) => Some((r, c as i32)),
                _ => None,
            },
            rock: num("rock").unwrap_or(0.0),
            left: f.get(col("left").unwrap_or(usize::MAX)).and_then(|v| v.parse().ok()),
            flag: int("stance_flag0").ok().map(|v| v != 0),
            hidden: hidden(""),
            objects: objects(""),
            rand,
            style: int("style0").ok(),
            size: num("size0").ok(),
            rail: rail(""),
            pitch: num("pitch0").ok(),
            align: num("align0").ok(),
            drawn: v3("drawn").ok(),
            model: v3("model_side").and_then(|s| Ok((s, v3("model_fwd")?))).ok(),
            model_pos: v3("model_pos").ok(),
            absorb: num("absorb0").ok(),
            tree: (0..10).map_while(|k| v3(&format!("tree{k}_")).ok()).collect(),
            pred_hit: v3("pred_point").ok().zip(v3("pred_normal").ok()),
            near_rails: int("near_rails0").and_then(|n| Ok((n, int("near_rail_ids0")?))).ok(),
            ground_hit: v3("ground_point").ok().zip(num("ground_st0").ok().zip(num("ground_st1").ok()).map(|(s, t)| [s, t])),
            bones: posed(&bones)?,
            other_bones: other_bones.iter().map(|b| posed(b)).collect::<Result<_, _>>()?,
            pad_runs: int("pad_runs0").ok().map(|count| PadRuns { count, runs: [0, 1, 2].map(|j| int(&format!("pad_run{j}_0")).ok().zip(int(&format!("pad_run{j}_1")).ok()).map(|(a, b)| [a, b])) }),
            others: slots
                .iter()
                .map(|k| -> Result<Other, Box<dyn Error>> {
                    let n = |s: &str| format!("r{k}_{s}");
                    Ok(Other {
                        seen: Seen {
                            pos: v3(&n("pos"))?,
                            vel: v3(&n("vel"))?,
                            fwd: v3(&n("fwd"))?,
                            up: v3(&n("up"))?,
                            rot: (|| -> Result<glam::Quat, Box<dyn Error>> { Ok(glam::Quat::from_xyzw(num(&n("rot0"))?, num(&n("rot1"))?, num(&n("rot2"))?, num(&n("rot3"))?)) })().ok(),
                            normal: v3(&n("normal"))?,
                            lean: num(&n("lean0"))?,
                            crouch: num(&n("crouch0"))?,
                            brake: num(&n("brake0"))?,
                            scale: num(&n("scale0"))?,
                            height: num(&n("height0"))?,
                            rock: num(&n("rock0"))?,
                            mode: int(&n("mode0"))?,
                            state: int(&n("state0"))?,
                            left: num(&n("left0")).ok().map(|v| v as i32),
                            flag: int(&n("stance_flag0")).ok().map(|v| v != 0),
                            hidden: hidden(&n("")),
                            anim: int(&n("anim0")).ok().map(|a| a as u16),
                            objects: objects(&n("")),
                            pred: int(&n("pred_status0")).and_then(|s| Ok((s, num(&n("pred_times0"))?, num(&n("pred_times2"))?))).ok(),
                        },
                        style: int(&n("style0"))?,
                        stance: int(&n("stance0"))?,
                        index: int(&n("index0"))?,
                        size: num(&n("size0")).ok(),
                        glance: num(&n("glance0")).ok(),
                        ai: (|| -> Result<[f32; 13], Box<dyn Error>> {
                            let f = |s: &str| num(&n(s));
                            Ok([
                                f("ai_desired0")?,
                                f("ai_flags0")?,
                                f("ai_flags1")?,
                                f("ai_flags2")?,
                                f("ai_flags3")?,
                                f("ai_flags5")?,
                                f("ai_flags6")?,
                                f("ai_flags7")?,
                                f("ai_times0")?,
                                f("ai_times1")?,
                                f("ai_times2")?,
                                f("ai_spin0")?,
                                f("ai_spin1")?,
                            ])
                        })()
                        .ok(),
                        board: v3(&n("board")).ok(),
                        hips: v3(&n("hips")).ok(),
                        tree: (0..10).map(|i| v3(&n(&format!("tree{i}_"))).ok()).collect::<Option<Vec<_>>>().and_then(|t| t.try_into().ok()),
                        path: num(&n("along0")).ok().zip(num(&n("aim0")).ok()),
                        near_rails: int(&n("near_rails0")).and_then(|c| Ok((c, int(&n("near_rail_ids0"))?))).ok(),
                        inst1: col(&n("layer1_0_clip0_0")).ok().map(|_| instance(&n("layer1_0"))),
                        layers: layers(&n("")),
                        model: v3(&n("model_side")).and_then(|s| Ok((s, v3(&n("model_fwd"))?))).ok(),
                        revenge: num(&n("revenge0")).ok().map(|r| r as i32),
                        rail: rail(&n("")),
                    })
                })
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(rows)
}

/// How to replay.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Options {
    /// The tick to start from (else just after the gate or a reset, else
    /// the first riding the snow).
    pub from: Option<u32>,
    /// The player alone, without the other riders.
    pub alone: bool,
    /// Take the game's state where the port parts from it.
    pub resync: bool,
    /// With `resync`, take it at every row on the snow (riding, wobbling or pushing
    /// off), so each row's gap is one step's (`ride-trace --every`).
    pub every: bool,
    /// Print rider k's gaps to the game's rows in floats (0 the player,
    /// [`print_ulps`]; `ride-trace --ulps K`).
    pub ulps: Option<usize>,
    /// With `resync`, other rider k (1–5) left to the port from the row of
    /// tick T on (`ride-trace --free K@T`): resynced up to T, then free, so
    /// what follows a state the game had (a crash's slide and get-up) is
    /// the port's own.
    pub free: Option<(usize, u32)>,
    /// The player's character when the trace has no style mask.
    pub rider: String,
    /// The step the board last left the ground, for a trace without it.
    pub left: Option<i32>,
    /// Model sizes the trace doesn't hold (a rider in an outfit), by racer.
    pub sizes: Vec<(usize, f32)>,
    /// The save state the trace was ridden with (its `<trace>.state.toml`,
    /// [`SaveState`]): the set-up, the player's stats, the difficulty, the
    /// rules, the rivalries and the collectables found; each a new
    /// career's Quick Play race's where the state doesn't hold it.
    pub save: Option<SaveState>,
    /// The player's seven stats (`0x534F38`'s bytes for its profile and
    /// character), over the state's (for a trace recorded without one).
    pub stats: Option<[u8; 7]>,
    /// The AI's difficulty (`newplayer_difficulty`, 0–2), over the
    /// state's; else a new career's ([`crate::ai::DIFFICULTY`]).
    pub difficulty: Option<u32>,
    /// A World Circuit set-up (the set-up's mode `0x535611` 0), over the
    /// state's: its kind (`0x535610`) and event type (`0x535612`), the
    /// mode bytes the scripts read (World Circuit keeps the challenge
    /// group's collectables, native 38), and its event's index, which says
    /// whether the track's finish event finishes the rider
    /// ([`crate::event::finishes_at_line`]). Without either, a Quick Play
    /// race (0, 1, 0), which finishes at the line.
    pub world_circuit: Option<WorldCircuit>,
    /// The locations the race's load leaves loaded, by location
    /// ([`race_locations`]): the collision's. `None`: every location.
    pub locations: Option<Vec<bool>>,
    /// When each of [`Self::locations`] arrived in the race's load
    /// ([`race_arrivals`]), the order their patches and instances are filed
    /// in the octree's lists. `None`: by location.
    pub arrivals: Option<Vec<u64>>,
    /// Locations another event's change streamed in as the trace rode on
    /// (native 68's zones: the game loads them and starts their scripts
    /// part-way, [`race_locations`] of that event's location), whose
    /// collision and scripts the replay holds from the start: their
    /// scripts hide collision the rider meets (the free ride
    /// `fr2ev-a-free.csv` stops dead at 3321 in Peak 2's slope style
    /// without them), and draw on activations the game makes only once
    /// they're in. `None`: none.
    pub streamed: Option<Vec<bool>>,
}

/// The locations a race on `location` loads (the event's sections,
/// `ssx3_fx::stream::Streaming::race_locations`), from the stream index
/// beside the world `ssb` (its `.sdb`); `None` without it, or when the
/// location is no event's.
pub fn race_locations(ssb: &std::path::Path, location: u8) -> Option<Vec<bool>> {
    let index = ssx3_formats::world::sdb::parse(&ssx3_formats::data::read(ssb.with_extension("sdb")).ok()?).ok()?;
    ssx3_fx::stream::Streaming::race_locations(index, location)
}

/// When each location's blocks arrived in the race's load on `location`
/// (`ssx3_fx::stream::Streaming::race_arrivals`); `None` as for
/// [`race_locations`].
pub fn race_arrivals(ssb: &std::path::Path, location: u8) -> Option<Vec<u64>> {
    let index = ssx3_formats::world::sdb::parse(&ssx3_formats::data::read(ssb.with_extension("sdb")).ok()?).ok()?;
    ssx3_fx::stream::Streaming::race_arrivals(index, location)
}

/// The locations of `also`'s events' loads together ([`race_locations`]
/// of each): [`Options::streamed`] for a trace that rode from one event
/// into others.
pub fn streamed_locations(ssb: &std::path::Path, also: &[u8]) -> Option<Vec<bool>> {
    let mut held: Option<Vec<bool>> = None;
    for &l in also {
        let more = race_locations(ssb, l)?;
        held = Some(match held {
            Some(h) => h.into_iter().zip(more).map(|(a, b)| a || b).collect(),
            None => more,
        });
    }
    held
}

/// A World Circuit set-up ([`Options::world_circuit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorldCircuit {
    pub kind: u8,
    pub event_type: u8,
    pub event: i32,
}

impl Default for Options {
    fn default() -> Self {
        Options { from: None, alone: false, resync: false, every: false, ulps: None, free: None, rider: "zoe".into(), left: None, sizes: Vec::new(), save: None, stats: None, difficulty: None, world_circuit: None, locations: None, arrivals: None, streamed: None }
    }
}

impl Options {
    /// The set-up the race is made in: `world_circuit`, else the state's.
    pub fn setup(&self) -> Option<Setup> {
        let wc = self.world_circuit.map(|wc| Setup { event: wc.event, kind: wc.kind, mode: 0, event_type: wc.event_type });
        wc.or(self.save.as_ref().and_then(|s| s.setup))
    }
}

/// A replay under way: the rows, where it stands, and what steps it.
pub struct Replay {
    pub rows: Arc<Vec<Row>>,
    /// The row the race was seated at, and the row it now stands at.
    pub start: usize,
    pub at: usize,
    /// How many other riders race with the player.
    pub others: usize,
    pub resync: bool,
    /// [`Options::every`], [`Options::ulps`].
    pub every: bool,
    pub ulps: Option<usize>,
    /// [`Options::free`].
    pub free: Option<(usize, u32)>,
    scripts: crate::scripted::Scripts,
    map: pad::InputMap,
    buttons: pad::Buttons,
    /// The pad cache's commonest lead over the tick: a row read in the
    /// middle of a step leads by more, and isn't compared.
    offset: u32,
    at_gate: bool,
    /// The riders' tick the race starts at, from the countdown.
    go: Option<i64>,
}

/// How a rider at a compared row stands against the game's.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Apart {
    /// The distance (cm), the velocity's difference (cm/s) and the port's
    /// physics mode, before any resync.
    pub dp: f32,
    pub dv: f32,
    pub mode: u32,
    /// Over 1 cm, over 5 cm/s, or in another physics mode.
    pub apart: bool,
    /// The port took the game's state.
    pub resynced: bool,
}

/// What a compared row found.
#[derive(Clone, Debug, Default)]
pub struct Compared {
    pub player: Apart,
    /// The player's place and velocity before any resync.
    pub port_pos: Vec3,
    pub port_vel: Vec3,
    /// Resynced on a rail (with the trace's rail step).
    pub on_rail: bool,
    /// The random state parted: how many draws each made since the last
    /// row (when found), who drew in the port (step, racer or `usize::MAX`
    /// for the scripts, where, how many; when logged), and the riders then
    /// in another physics mode (racer, the game's state and mode, the
    /// port's mode).
    pub rand: Option<RandApart>,
    pub others: Vec<Apart>,
    /// The player's values parted from the game's beyond their thresholds
    /// ([`Score`]), before any resync.
    pub fields: Vec<&'static str>,
    /// Each other rider's pose parted from the game's, before any resync
    /// ([`other_fields`]).
    pub others_fields: Vec<Vec<&'static str>>,
    /// Layer 1's reaction or glance taken from the game's, as (the game's
    /// clip, the port's before), when they differed ([`take_layer1`]).
    pub layer1: Option<(Option<usize>, Option<usize>)>,
}

#[derive(Clone, Debug, Default)]
pub struct RandApart {
    pub port: Option<usize>,
    pub game: Option<usize>,
    pub draws: Vec<(i64, usize, &'static str, u32)>,
    pub off: Vec<(usize, u32, u32, u32)>,
}

impl Replay {
    /// A replay of `rows` on location `location`: the start row chosen, the
    /// collision world built, the race made and its riders seated as the
    /// game had them, the scripts' first tick run.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        w: &World,
        names: &Names,
        location: u8,
        rows: Arc<Vec<Row>>,
        map: pad::InputMap,
        anims: Option<Arc<ssx3_rider::anim::Library>>,
        opts: &Options,
    ) -> Result<(Replay, Race, CollisionWorld), Box<dyn Error>> {
        let start = match opts.from {
            Some(t) => rows.iter().position(|r| r.tick == t).ok_or("no such tick in the trace")?,
            // Best just after the gate or a reset (states 6 and 9), which set
            // the rider's hidden state; else the first tick riding the snow.
            // At the gate, if the trace starts there and has the countdown.
            None if rows.first().is_some_and(|r| r.state == 6 && r.race.is_some()) => 0,
            None => {
                let riding = |r: &Row| !r.torn && r.mode == 0 && r.state == 0;
                let fresh = (1..rows.len()).find(|&i| riding(&rows[i]) && matches!(rows[i - 1].state, 6 | 9));
                fresh.or_else(|| rows.iter().position(riding)).ok_or("the trace never rides the snow")?
            }
        };
        // The race's collision: its event's locations (every one without
        // them).
        let loaded = opts.locations.clone();
        let held = |l: u8| loaded.as_ref().is_none_or(|k| k.get(usize::from(l)).copied().unwrap_or(false));
        let streamed = |l: u8| opts.streamed.as_ref().is_some_and(|k| k.get(usize::from(l)).copied().unwrap_or(false));
        let mut world = collide::from_world_in(w, names, |l| held(l) || streamed(l));
        // The race's load filed its locations in the order they arrived;
        // those another event streamed in came after.
        if let Some(a) = &opts.arrivals {
            for l in 0..=u8::MAX {
                if held(l) {
                    world.set_arrival(l, a.get(usize::from(l)).copied().unwrap_or(0));
                } else if streamed(l) {
                    world.set_arrival(l, (1 << 32) + u64::from(l));
                }
            }
        }
        // The set-up and the save the race reads (the trace's state): the
        // scripts' mode bytes, the rules' global flags (native 99) and the
        // collectables found (native 38).
        let save = opts.save.as_ref();
        let setup = opts.setup();
        let modes = setup.map_or([0, 1, 0], |s| s.modes());
        let rules = save.and_then(SaveState::rules);
        let collected = save.and_then(SaveState::collected).unwrap_or_default();
        // The loaded locations' scripts (`wscript_tables_make`), the
        // course's alone without them.
        let scripted = |l: u8| if loaded.is_some() { held(l) || streamed(l) } else { l == location };
        let mut scripts = crate::scripted::Scripts::new_with_save(w, scripted, modes, rules.map_or(0, |r| r.race), &collected);
        let course = line::course(w, location).ok_or("this location has no race line")?;
        // The player, and the other riders unless alone, placed as the game
        // had them.
        let s = &rows[start];
        let others = if opts.alone { 0 } else { s.others.len() };
        let mut race = Race::new(&world, course, Tuning::default(), 1 + others, true, 0.0);
        race.anims = anims;
        race.clock = 1.0;
        // The scripts' first tick, which draws (their set-up), the game ran
        // before the trace began (the scripts tick through the pre-race); the
        // random state is then the trace's.
        let at: Vec<Vec3> = std::iter::once(s.pos).chain(s.others.iter().map(|o| o.seen.pos)).collect();
        // That tick is the game's step before the row's; the activation
        // (`world_activate`) had queried every 20 ticks from the
        // countdown's first, its last at the multiple of 20 at or before it.
        let before = i64::from(s.tick) - 1;
        scripts.set_tick(before);
        scripts.step_riders(&at[..1], &at, Some(&mut world));
        scripts.set_last_activation(before - before.rem_euclid(20));
        race.rand = crate::rand::Rand { x: s.rand };
        // The trace's riders have ridden the course before (its ground
        // object `+0x430` carries over restarts, [`Racer::at_start`]), so
        // each starts in its section: the push is full from the first
        // riding tick, as the traces show, where a rider from boot halves it.
        for r in &mut race.racers {
            r.board.ground.location = location;
            r.board.ground.section = world.section(location);
        }
        // The riders' tick of the next step (the row's).
        race.tick = i64::from(s.tick);
        {
            let b = &mut race.racers[0].board;
            let character = s.style.and_then(character_of).or_else(|| ssx3_rider::board::character(&opts.rider));
            b.character = character.unwrap_or(0);
            b.goofy = ssx3_rider::board::goofy(CHARACTERS[b.character]);
            seat(b, &s.seen(), s.tick, opts.left.or(s.left));
            if s.state == 0 && s.mode == 0 {
                b.seat_riding();
            }
            b.outfit_size = s.size;
        }
        take_meter(&mut race.racers[0], &s.hidden);
        // Its glance timer as the game had it, and seated in the riding
        // state (0) that state already entered, so its first step doesn't
        // clear the timer (`state_ride_enter`): a trace started mid-run
        // glances on the game's ticks.
        race.racers[0].glance = ssx3_rider::glance::Glance { timer: s.glance.unwrap_or(0.0), riding: s.state == 0 };
        for (k, o) in s.others.iter().take(others).enumerate() {
            let r = &mut race.racers[k + 1];
            r.board.character = character_of(o.style).unwrap_or(0);
            r.board.goofy = o.stance != 0;
            seat(&mut r.board, &o.seen, s.tick, o.seen.left);
            r.board.outfit_size = o.size;
            r.board.index = o.index;
            take_meter(r, &o.seen.hidden);
            r.glance = ssx3_rider::glance::Glance { timer: o.glance.unwrap_or(0.0), riding: o.seen.state == 0 };
            // Its grid slot the race's index. At the gate its path is its
            // start record's (`rider_paths_start`); seated later, the brain
            // picks one from where the rider now is.
            let path = (o.seen.state == 6).then(|| race.course.start_path(o.index as usize)).flatten();
            r.control = crate::race::Control::Ai(Box::new(crate::ai::Brain::at_start(&race.course.ai, &r.board, o.index, path)));
            // Its AI's own fields as the game had them (kept from the last race).
            if let (Some(g), crate::race::Control::Ai(brain)) = (o.ai, &mut r.control) {
                brain.take_recorded(&g);
            }
        }
        // The rules as the riders' set-up read them (`rider_apply_cheats`,
        // `ai_apply_cheats`), the meters then the trace's again (the set-up
        // starts them from the rules).
        if let Some(rules) = rules {
            race.set_rules(rules);
            take_meter(&mut race.racers[0], &s.hidden);
            for (k, o) in s.others.iter().take(others).enumerate() {
                take_meter(&mut race.racers[k + 1], &o.seen.hidden);
            }
        }
        // The AI's stats by the event's peak (`ai_set_be_level`); the
        // player's its profile's (the state's, else a new career's).
        let code = ssx3_rider::rivals::course_code(&world, location);
        race.set_ai_stats(code.as_deref().map_or(0, ssx3_rider::stats::event_peak));
        // Their skills by the difficulty and the event (`ai_init`).
        let difficulty = opts.difficulty.or(save.and_then(SaveState::difficulty));
        race.set_ai_skill(difficulty.unwrap_or(crate::ai::DIFFICULTY), code.as_deref().and_then(ssx3_rider::stats::event_index), race.start.kind);
        if let Some(points) = opts.stats.or(save.and_then(|s| s.stats)) {
            race.racers[0].board.stats = ssx3_rider::stats::Stats::of(points);
        }
        // The event's rival character (`location_rival`, by the set-up's
        // event's peak and the player's character), which `ai_aggression`
        // and `rider_relation` read before the table.
        let event_code = setup.and_then(|s| ssx3_rider::stats::EVENT_PEAKS.get(usize::try_from(s.event).ok()?)).map(|e| e.0.to_string()).or(code.clone());
        race.rival_character = event_code.map(|c| ssx3_rider::rivals::event_rival(&c, race.racers[0].board.character));
        match save.and_then(|s| s.rivalries.clone()) {
            // The rivalries as the game's set-up left them (its decay done).
            Some(r) => race.relations = r,
            // A new career's, as the set-up's leave decays them outside
            // World Circuit (`aggression_decay`), on the riders as the trace
            // has them.
            None => {
                if !setup.is_some_and(|s| s.world_circuit()) {
                    race.decay_rivalries();
                }
            }
        }
        // The set-up's finish line (`rider_track_event`).
        if let Some(s) = setup {
            race.finish_line = crate::event::finishes_at_line(s.kind, s.mode, s.event, false);
        }
        // Sizes the trace doesn't hold (a rider in an outfit).
        for &(k, v) in &opts.sizes {
            if let Some(r) = race.racers.get_mut(k) {
                r.board.outfit_size = Some(v);
            }
        }
        // Each rider's box and near set where it is seated (the game's were
        // gathered on a tick before the trace's, which it doesn't hold).
        for r in &mut race.racers {
            r.board.mark_bounds();
            r.board.gather_near(&world);
        }
        let at_gate = s.state == 6;
        // At the gate the race's clock follows the game's ticks: the riders'
        // tick at which the race starts (a countdown row's tick and countdown;
        // a step's own `game_tick` is its row's tick less one).
        let go = rows[start..].iter().find(|r| r.race.is_some_and(|(state, _)| state == 4)).map(|r| r.tick as i64 + i64::from(r.race.map_or(0, |(_, c)| c)));
        if at_gate && go.is_some() {
            race.counting = true;
            // Each rider in the gate stands in its anim 0 from its restart
            // (`state_gate_enter`, as [`Race::restart_riders`] seats them):
            // alone at full weight, as the trace's layer 2 has it, not
            // faded in from nothing on the first step.
            let states = std::iter::once(s.state).chain(s.others.iter().take(others).map(|o| o.seen.state));
            for (r, state) in race.racers.iter_mut().zip(states) {
                if state == 6 {
                    let stance = r.board.stance();
                    r.anim.gate_enter(stance);
                }
            }
        }
        let buttons = pad::Buttons::settled(&s.held);
        // The pad cache's slot runs a fixed number of steps ahead of the
        // tick (the commonest lead); a row whose slot is further on was read
        // in the middle of a step (the sample taken, the tick not yet
        // advanced): its state isn't compared.
        let mut leads = [0usize; 30];
        for r in rows.iter() {
            leads[lead(r) as usize] += 1;
        }
        let offset = (0..30).max_by_key(|&k| leads[k]).unwrap_or(0) as u32;
        // Resyncing, who drew and where, for the report at each parting.
        if opts.resync {
            race.draws = Some(Vec::new());
        }
        let replay = Replay { rows, start, at: start, others, resync: opts.resync, every: opts.every, ulps: opts.ulps, free: opts.free, scripts, map, buttons, offset, at_gate, go };
        Ok((replay, race, world))
    }

    /// The row the race stands at.
    pub fn row(&self) -> &Row {
        &self.rows[self.at]
    }

    /// Whether the replay has reached the trace's last row.
    pub fn done(&self) -> bool {
        self.at + 1 >= self.rows.len()
    }

    /// The race through the next row's steps, each with the pad the game
    /// sampled (by its slot among the row's last three) and the scripts'
    /// tick. `Ok(false)` at the trace's end; an error where the row's pads
    /// aren't all in the trace.
    pub fn advance(&mut self, race: &mut Race, world: &mut CollisionWorld) -> Result<bool, String> {
        if self.done() {
            return Ok(false);
        }
        let rows = Arc::clone(&self.rows);
        let (prev, row) = (&rows[self.at], &rows[self.at + 1]);
        let offset = self.offset;
        let sample = |t: u32| ((row.slot + 60 - (t + offset) % 30) % 30) as usize;
        let steps: Vec<(u32, usize)> = (prev.tick + 1..=row.tick).map(|t| (t, sample(t))).collect();
        if steps.is_empty() || steps.iter().any(|&(_, j)| j >= row.samples.len()) {
            return Err(format!("{} steps from tick {} to {}, their pads not all in the trace", steps.len(), prev.tick, row.tick));
        }
        // The player's pad words as the game's step took them, where the
        // trace has them for every step (its replay channel's runs): fed to
        // the step as they are, in place of words packed from the buttons
        // the samples rebuild (deviations.md, *The crouch's entry*).
        let words = match (prev.pad_runs, row.pad_runs) {
            (Some(a), Some(b)) if !prev.torn && !row.torn => b.words_since(&a, steps.len()),
            _ => None,
        };
        for (n, (t, j)) in steps.into_iter().enumerate() {
            // From the gate the port's race clock is the game's ticks to
            // the start, until the race has started.
            if self.at_gate
                && race.counting
                && let Some(go) = self.go
            {
                race.clock = -((go - (i64::from(t) - 1)) as f32) / 60.0;
            }
            self.buttons.update(&row.samples[j]);
            let (input, tricks) = self.map.controls(&self.buttons);
            race.scripted = true;
            let ev = match &words {
                Some(w) => race.step_words(world, &mut |k, state| {
                    if k != 0 {
                        return [0, 0];
                    }
                    // `PADX`: where the words packed from the samples
                    // aren't the game's (the bits apart, by word).
                    if std::env::var_os("PADX").is_some() {
                        let ours = ssx3_rider::pad_word::pack(state, &input, &tricks, false);
                        if ours != w[n] {
                            println!("PADX {t} state {state}: game {:08x} {:08x} samples {:08x} {:08x} (apart {:08x} {:08x})", w[n][0], w[n][1], ours[0], ours[1], w[n][0] ^ ours[0], w[n][1] ^ ours[1]);
                        }
                    }
                    w[n]
                }),
                None => {
                    if std::env::var_os("PADX").is_some() {
                        println!("PADX {t} no words");
                    }
                    race.step(world, &input, &tricks)
                }
            };
            let before = race.rand;
            // The scripts' tick (group 1 after the riders), then what the
            // riders touched raises its event 2, at the start of the next
            // riders' step (`rider_step_touch_and_tick`).
            let (at, all): (Vec3, Vec<Vec3>) = (race.racers[0].board.pos, race.racers.iter().map(|r| r.board.pos).collect());
            let tick = race.tick - 1;
            // What the riders did to world objects: the Boosts' pushes
            // and the forces on the teeters, as the game's group 1 takes
            // them.
            self.scripts.apply_boosts(world, race.racers.iter_mut().map(|r| &mut r.board));
            self.scripts.push_objects(world, race.racers.iter_mut().map(|r| &mut r.board));
            let people: Vec<bool> = race.racers.iter().map(|r| r.board.human).collect();
            self.scripts.with_rand(&mut race.rand, |sc| {
                sc.set_tick(tick);
                sc.step_riders(&[at], &all, Some(world));
                for (k, src, touch) in &ev.touches {
                    sc.touch_with(*src, *k, people[*k], *touch);
                }
            });
            self.scripts.apply_effects(race);
            if let Some(log) = race.draws.as_mut().filter(|_| race.rand.x != before.x) {
                let mut r = before;
                let n = (1..=256).find(|_| {
                    r.draw();
                    r.x == race.rand.x
                });
                log.push((race.tick - 1, usize::MAX, "scripts", n.unwrap_or(0)));
            }
        }
        self.at += 1;
        Ok(true)
    }

    /// The port against the game at the row the race stands at, and with
    /// `resync` the game's state taken where they part: the player
    /// (riding, crouching, falling or in the air, or on a rail with the
    /// trace's rail step), the random state, the other riders. `None` for a
    /// row that isn't compared (torn, or read in the middle of a step).
    pub fn compare(&mut self, race: &mut Race, world: &CollisionWorld) -> Option<Compared> {
        let rows = Arc::clone(&self.rows);
        let (prev, row) = (&rows[self.at - 1], &rows[self.at]);
        if self.at == self.start || row.torn || lead(row) != self.offset {
            return None;
        }
        let mut out = Compared::default();
        let b = &race.racers[0].board;
        let mode = b.physics_mode() as u32;
        let (dp, dv) = (b.pos.distance(row.pos), b.vel.distance(row.vel));
        let apart = dp > 1.0 || dv > 5.0 || mode != row.mode;
        (out.port_pos, out.port_vel) = (b.pos, b.vel);
        out.player = Apart { dp, dv, mode, apart, resynced: false };
        out.fields = fields(race, row, &world.rails);
        // On a rail (grinding or crouching on it), with the trace's rail
        // step: the port takes it too, on its nearest rail.
        let on_rail = row.mode == 4 && matches!(row.state, 2 | 7) && b.crash.is_none() && b.stall.is_none() && b.reset.is_none() && b.gate.is_none() && race.racers[0].tricks.uber_grind.is_none();
        if self.ulps == Some(0) {
            print_ulps(row.tick, b, &row.seen());
            if std::env::var_os("WALLS").is_some()
                && let Some(g) = row.last_wall
            {
                println!("WALL {} {} {:?} {:?}", row.tick, row.state, b.contacts.last_wall.to_array(), g.to_array());
            }
            // On a rail, the rail step's own values too (`RAIL`: direction,
            // time, tilt, share, yaw, the balance and the grind blend).
            print_rail(row.tick, b, row.rail.as_ref());
        }
        // `--every`: on the snow, riding or pushing off, the game's state
        // taken at every row, so each row's gap is one step's.
        if self.every && self.resync && row.mode == 0 && b.grounded && matches!(row.state, 0 | 3 | 6) {
            take_state(&mut race.racers[0].board, &row.seen());
        }
        // Tumbling with the port's crash too: the place, velocity and frame
        // (and on the ground its normal), the crash's own state the port's.
        if self.every && self.resync && row.mode == 2 && row.state == 8 && race.racers[0].board.crash.is_some() {
            take_tumble(&mut race.racers[0].board, &row.seen());
        }
        let inst = row.inst2[0];
        if let (true, true, true, Some(r)) = (apart, self.resync, on_rail, row.rail) {
            out.player.resynced = true;
            out.on_rail = true;
            // A rail the port left a step early (its piece paid and gone,
            // with a rail spin the game's grind still plays).
            let off = race.racers[0].board.rails.off;
            take_state(&mut race.racers[0].board, &row.seen());
            take_landing(&mut race.racers[0].board, &row.seen(), inst);
            take_rail(&mut race.racers[0].board, world, &r);
            take_catch_anim(&mut race.racers[0].board, row.layer2, inst);
            take_rail_left(&mut race.racers[0], row.layer2, inst, off);
            take_meter(&mut race.racers[0], &row.hidden);
        } else if apart && self.resync && riding(&race.racers[0], &row.seen()) {
            out.player.resynced = true;
            // Put in the air state without its takeoff, the rotation the
            // game has too.
            let b = &race.racers[0].board;
            let missed = b.grounded || b.fall.falling || b.states.crouch_air || b.crash.is_some() || b.reset.is_some();
            race.racers[0].board.clear_down();
            take_state(&mut race.racers[0].board, &row.seen());
            take_landing(&mut race.racers[0].board, &row.seen(), inst);
            take_meter(&mut race.racers[0], &row.hidden);
            if let Some(g) = row.air.filter(|_| row.state == 5 && missed) {
                race.racers[0].tricks.rotation.take_recorded(&g);
            }
        } else if apart && self.resync && take_down(&mut race.racers[0], &row.seen(), inst, row.rail.as_ref(), world, prev.state != 8) {
            out.player.resynced = true;
            if matches!(row.state, 3 | 12) {
                take_landing(&mut race.racers[0].board, &row.seen(), inst);
            }
        }
        // Its path's projection where it was taken (the game's phase 8 ran
        // there).
        if out.player.resynced {
            race.path_taken(0);
        }
        // Layer 1's reactions and glances, and the glance timer: resyncing,
        // the game's.
        if self.resync && let Some(game) = row.inst1 {
            out.layer1 = take_layer1(&mut race.racers[0], game);
        }
        if self.resync && let Some(t) = row.glance {
            race.racers[0].glance.timer = t;
        }
        // The other riders' glance timers too, when the trace has them:
        // whether a glance draws this tick hangs on them.
        for (k, o) in row.others.iter().take(self.others).enumerate() {
            if self.resync && let Some(t) = o.glance {
                race.racers[k + 1].glance.timer = t;
            }
        }
        // The random state: how many draws each made since the last row;
        // resyncing, the port takes the game's.
        if race.rand.x != row.rand {
            let count = |to: [u32; 6]| {
                let mut r = crate::rand::Rand { x: prev.rand };
                (0..2000).find(|_| {
                    let hit = r.x == to;
                    r.draw();
                    hit
                })
            };
            let seen = std::iter::once(row.seen()).chain(row.others.iter().take(self.others).map(|o| o.seen));
            let off = seen.zip(&race.racers).enumerate().filter(|(_, (g, r))| r.board.physics_mode() as u32 != g.mode).map(|(k, (g, r))| (k, g.state, g.mode, r.board.physics_mode() as u32)).collect();
            out.rand = Some(RandApart { port: count(race.rand.x), game: count(row.rand), draws: race.draws.clone().unwrap_or_default(), off });
            if self.resync {
                race.rand = crate::rand::Rand { x: row.rand };
            }
        }
        if let Some(log) = race.draws.as_mut() {
            log.clear();
        }
        // The other riders, each taking the game's state where it parts.
        for (k, o) in row.others.iter().take(self.others).enumerate() {
            let b = &race.racers[k + 1].board;
            out.others_fields.push(other_fields(b, o, &world.rails));
            let mode = b.physics_mode() as u32;
            let (dp, dv) = (b.pos.distance(o.seen.pos), b.vel.distance(o.seen.vel));
            let apart = dp > 1.0 || dv > 5.0 || mode != o.seen.mode;
            let r = &mut race.racers[k + 1];
            if self.ulps == Some(k + 1) {
                print_ulps(row.tick, &r.board, &o.seen);
                print_rail(row.tick, &r.board, o.rail.as_ref());
                // With `OBONEX` set, its posed bones' gaps to the game's
                // (`r{slot}_bone…`), the largest lane of each in floats.
                if std::env::var_os("OBONEX").is_some()
                    && let (Some(pb), Some(gb)) = (r.board.posed.bones.as_ref(), row.other_bones.get(k))
                {
                    let key = |x: f32| if x.to_bits() >> 31 == 1 { -i64::from(x.to_bits() & 0x7FFF_FFFF) } else { i64::from(x.to_bits()) };
                    let gaps: Vec<i64> = pb.bones.iter().zip(gb).map(|(p, g)| {
                        let a = r.board.pos + p.0;
                        [key(a.x) - key(g.x), key(a.y) - key(g.y), key(a.z) - key(g.z)].iter().map(|v| v.abs()).max().unwrap_or(0)
                    }).collect();
                    if gaps.iter().any(|&g| g != 0) {
                        println!("OBONEX {} state {} {gaps:?}", row.tick, o.seen.state);
                    }
                }
            }
            let every = self.every && o.seen.mode == 0 && r.board.grounded && matches!(o.seen.state, 0 | 3 | 6);
            let held = self.resync && self.free.is_none_or(|(f, t)| f != k + 1 || row.tick < t);
            let resynced = (apart && riding(r, &o.seen) || every) && held;
            // Layer 2's newest instance, when the trace has the others'
            // layers (`det-e.csv` on), as the player's.
            let inst = o.layers[2][0];
            if resynced {
                r.board.clear_down();
                take_state(&mut r.board, &o.seen);
                take_landing(&mut r.board, &o.seen, inst);
                take_meter(r, &o.seen.hidden);
            }
            // On a rail, with the trace's rail step (the probe's
            // `r{slot}_rail_*`, det-i on): the rider takes it as the player
            // does, with its landing, catch anim, rail left and meter.
            let b = &r.board;
            let on_rail = o.seen.mode == 4 && matches!(o.seen.state, 2 | 7) && b.crash.is_none() && b.stall.is_none() && b.reset.is_none() && b.gate.is_none() && r.tricks.uber_grind.is_none();
            let railed = !resynced && apart && held && on_rail && o.rail.is_some_and(|rr| {
                let off = r.board.rails.off;
                take_state(&mut r.board, &o.seen);
                take_landing(&mut r.board, &o.seen, inst);
                take_rail(&mut r.board, world, &rr);
                take_catch_anim(&mut r.board, o.seen.anim, inst);
                take_rail_left(r, o.seen.anim, inst, off);
                take_meter(r, &o.seen.hidden);
                true
            });
            let resynced = resynced || railed;
            let down = !resynced && apart && held && take_down(r, &o.seen, inst, o.rail.as_ref(), world, prev.others.get(k).is_none_or(|p| p.seen.state != 8));
            if down && matches!(o.seen.state, 3 | 12) {
                take_landing(&mut r.board, &o.seen, inst);
            }
            if held && let Some(game) = o.inst1 {
                take_layer1(r, game);
            }
            let resynced = resynced || down;
            if resynced {
                race.path_taken(k + 1);
            }
            out.others.push(Apart { dp, dv, mode, apart, resynced });
        }
        Some(out)
    }
}

/// The game's layer-1 reaction or glance (its newest instance, `game`) into
/// a racer's anims where the port's differs: another clip, or one playing
/// and not the other. What starts them (a reaction asked for at a crash's
/// end, a glance's timer) may hang on state a resync took, and the pose
/// is compared on the game's. The punches and blocks (clips 0–5) stay the
/// port's. The game's clip and the port's before, when taken.
fn take_layer1(r: &mut crate::race::Racer, game: Option<Instance>) -> Option<(Option<usize>, Option<usize>)> {
    use ssx3_rider::pose::BoneMask;
    // The bones by clip: the reactions 0x13A and 0x13B (18–27) the upper
    // body, 0x13E (72) all of it; the head checks (28, 29) the neck, head
    // and clavicles; the taunts (6–17) the spine and arms.
    let mask = |clip: usize| match clip {
        18..=27 => Some(BoneMask::Upper),
        72 => Some(BoneMask::All),
        28 | 29 => Some(BoneMask::Head),
        6..=17 => Some(BoneMask::Spine),
        _ => None,
    };
    let newest = game.map(|i| (i.clips[0].0 as usize, i.clips[0].1, i.rate, i.fade));
    let game = newest.filter(|g| mask(g.0).is_some());
    // The trace holds no mirror flag or root transform: the controller's,
    // as a reaction started now takes them.
    let (mirror, root) = (r.anim.clips.mirror, r.anim.clips.root);
    let port = &mut r.anim.clips.reaction;
    let before = port.map(|p| p.clip);
    if game.map(|g| g.0) == before {
        return None;
    }
    // Under an overlay, punch or block started over it, the port's own
    // fades out as the game's does: left be.
    if newest.is_some() && game.is_none() && port.is_some_and(|p| p.out.is_some()) {
        return None;
    }
    *port = game.map(|(clip, time, rate, [weight, goal, left])| {
        let rate = if rate > 0.0 { rate } else { 1.0 };
        // Fading out (its goal 0, time left), as a punch started over it has it.
        let out = (goal == 0.0 && left > 0.0).then_some((weight, left));
        // Fading in (its goal 1), its weight and time left as the game's.
        let fade_in = if out.is_none() { (weight, if goal == 1.0 { left.max(0.0) } else { 0.0 }) } else { (weight, 0.0) };
        ssx3_rider::anim::Reaction { clip, time, rate, fade_in, mask: mask(clip).unwrap_or(BoneMask::All), out, mirror, root, marked: Some(time), seq: {
            r.anim.clips.layer1_seq = r.anim.clips.layer1_seq.wrapping_add(1);
            r.anim.clips.layer1_seq
        } }
    });
    Some((game.map(|g| g.0), before))
}

/// The game's meter, trick level and its timer into a racer's tricks, as
/// far as the trace has them (copying the meter skips the fill that
/// raises the level and starts its timer).
fn take_meter(r: &mut crate::race::Racer, h: &Hidden) {
    if let Some(m) = h.meter {
        r.tricks.meter = m;
    }
    if let Some(l) = h.level {
        r.tricks.level = l;
    }
    if let Some(t) = h.level_timer {
        r.tricks.level_timer = t;
    }
    if let Some([value, rate, target]) = h.absorb {
        r.anim.take_body(value, rate, target);
    }
}

/// The game riding, crouching, falling or in the air (states 0, 2, 4, 5 in
/// physics mode 0 or 1), and the port neither on a rail, stalled, at the
/// gate nor in an Uber grind: the port takes the game's state, out of a
/// crash or a reset of its own if it is in one.
fn riding(r: &crate::race::Racer, s: &Seen) -> bool {
    let b = &r.board;
    matches!(s.state, 0 | 2 | 4 | 5) && matches!(s.mode, 0 | 1) && b.rail.is_none() && b.stall.is_none() && b.gate.is_none() && r.tricks.uber_grind.is_none()
}

/// The game down: crashed (state 8, the tumble's physics mode 2), resetting
/// (9, mode 3), or finishing (10, mode 0 or 1, the port finishing too), with
/// the trace's objects for it ([`Objects`]), the port not on a rail,
/// stalled, at the gate or in an Uber grind; or in a state the trace shows
/// by its anim: the wobble (3, [`take_wobble`]) or the Uber grind (12,
/// [`take_uber_grind`]), on the ground, in the air or on a rail (mode 4,
/// with the trace's rail step `rail`). The game's state taken into the
/// port's, as far as the trace holds it; false where it can't be.
fn take_down(r: &mut crate::race::Racer, s: &Seen, inst: Option<Instance>, rail: Option<&RailRow>, world: &CollisionWorld, begun: bool) -> bool {
    match (s.state, s.mode) {
        (3, 0 | 1 | 4) => return take_wobble(r, s, inst, rail, world),
        (12, 0 | 1 | 4) => return take_uber_grind(r, s, inst, rail, world),
        _ => {}
    }
    let o = &s.objects;
    let b = &mut r.board;
    if b.rail.is_some() || b.stall.is_some() || b.gate.is_some() || r.tricks.uber_grind.is_some() {
        return false;
    }
    match (s.state, s.mode) {
        (8, 2) => {
            if !take_crash(b, s, inst, begun) {
                return false;
            }
        }
        (9, 3) => {
            let Some(progress) = o.reset_progress else { return false };
            // The kind isn't recorded beyond whether it was 0, and nothing
            // the port runs reads it: the port's own, else 0 or 1.
            if b.reset.is_none() {
                b.reset_to_path(o.reset_kind.map_or(0, u8::from));
            }
            let grounded = b.grounded;
            take_state(b, s);
            b.grounded = grounded;
            if let Some(reset) = b.reset.as_mut() {
                reset.progress = progress;
            }
        }
        (10, 0 | 1) => {
            let (Some(phase), Some(_)) = (o.finish, b.finish) else { return false };
            b.clear_down();
            take_state(b, s);
            if let Some(f) = b.finish.as_mut() {
                f.phase = phase as u8;
            }
        }
        _ => return false,
    }
    take_meter(r, &s.hidden);
    true
}

/// The game's wobble (state 3, `state_wobble`) into the port's: its anim
/// (layer 2's, 0x37–0x3C) with the anim's time from layer 2's instance
/// (traces 13 on), else only where the port plays the same anim, its own
/// time going on; out of a crash or a reset of the port's own. On a rail
/// (mode 4) the trace's rail step too, else off the port's rail. The
/// port not stalled, at the gate or in an Uber grind.
fn take_wobble(r: &mut crate::race::Racer, s: &Seen, inst: Option<Instance>, rail: Option<&RailRow>, world: &CollisionWorld) -> bool {
    let b = &mut r.board;
    let Some(anim) = s.anim.filter(|a| (0x37..=0x3C).contains(a)) else { return false };
    if b.stall.is_some() || b.gate.is_some() || r.tricks.uber_grind.is_some() || s.mode == 4 && rail.is_none() {
        return false;
    }
    let clip = ssx3_rider::rivals::wobble_clip(anim).0;
    let time = inst.filter(|i| i.clips[0].0 as usize == clip).map(|i| i.clips[0].1);
    let Some(time) = time.or_else(|| b.anim.wobble.filter(|w| w.0 == anim).map(|w| w.1)) else { return false };
    b.clear_down();
    b.finish = None;
    // A punch or block on layer 1 plays on through the wobble (`rider_bump`
    // starts layer 2 alone); leaving the riding state lets its hold go
    // (`state_ride_leave`).
    b.leave_riding(false);
    // The anim's end flag (`+0xC0`, which the trace doesn't hold): the
    // port's own where it plays the same at the same time (a wobble revived
    // at its end has none till its first advance), else whether the time
    // has reached the end.
    let end = f32::from(ssx3_rider::rivals::wobble_clip(anim).1 - 1) / 30.0;
    let same = b.anim.wobble.is_some_and(|w| w.0 == anim && w.1.to_bits() == time.to_bits());
    b.anim.wobble_end = if same { b.anim.wobble_end } else { time >= end };
    b.anim.wobble = Some((anim, time));
    b.charge = 0.0;
    if s.mode != 4 {
        b.leave_rail();
    }
    take_state(b, s);
    if let (4, Some(rail)) = (s.mode, rail) {
        take_rail(b, world, rail);
    }
    take_meter(r, &s.hidden);
    true
}

/// The game's Uber grind (state 12, `state_uber_grind`) into the port's
/// own, the same trick ([`ssx3_rider::trick::Tricks::take_uber_grind`]: its
/// phase and anim from layer 2's, the time from its instance where the
/// port plays another), with the rider's state: on a rail (mode 4) the
/// trace's rail step, off it (the air, or the snow it ends on) off the
/// port's rail. What the traces don't hold stays the port's: the button,
/// the time held and the stance it started from (but in its start anim).
fn take_uber_grind(r: &mut crate::race::Racer, s: &Seen, inst: Option<Instance>, rail: Option<&RailRow>, world: &CollisionWorld) -> bool {
    let b = &mut r.board;
    let Some(anim) = s.anim else { return false };
    if b.crash.is_some() || b.reset.is_some() || b.stall.is_some() || b.gate.is_some() || s.mode == 4 && rail.is_none() {
        return false;
    }
    let clip = |a: u16| {
        let (which, word) = (usize::from(a.wrapping_sub(0xD5)) / 8, usize::from(a.wrapping_sub(0xD5)) % 8);
        let g = ssx3_rider::trick::UBER_GRINDS.get(which)?;
        match word {
            0..=3 => Some(g.start[word].0),
            4 => Some(g.hold.0),
            7 => Some(g.end.0),
            _ => None,
        }
    };
    let time = clip(anim).and_then(|c| inst.filter(|i| i.clips[0].0 as usize == c)).map(|i| i.clips[0].1);
    if !r.tricks.take_uber_grind(anim, time, b.anim.rate) {
        return false;
    }
    if s.mode != 4 {
        b.leave_rail();
    }
    take_state(b, s);
    if let (4, Some(rail)) = (s.mode, rail) {
        take_rail(b, world, rail);
    }
    take_meter(r, &s.hidden);
    true
}

/// The game's crash into the port's board: the rider's place, velocity and
/// frame, the crash's phase, meter and pending hit, and its anim with the
/// anim's time, from layer 2's instance where the trace has one, else in
/// the crash anim (phase 0) from the share saved with the root (`+0x50`);
/// else only if the port plays the same anim, its own time going on. On
/// the ground in the ground tumble (phase 2), in the air in the air's (1),
/// else as the port is (the tumble's own `+0x00` isn't recorded). In the
/// crash anim, the hips' and board bone's transforms it saved
/// (`+0x10`–`+0x4C`) with their share (`+0x50`), which the tumble's spin is
/// launched from, when the trace has them. What the trace lacks stays the
/// port's: the tumble's spin (its `+0x30`).
fn take_crash(b: &mut Board, s: &Seen, inst: Option<Instance>, begun: bool) -> bool {
    let o = &s.objects;
    let (Some(phase), Some(anim)) = (o.crash, s.anim) else { return false };
    let Some(clip) = ssx3_rider::crash::clip(anim) else { return false };
    // Without the anim's time in the trace (the AI riders'), a crash the
    // game began this row (the row before not in state 8, its first phase)
    // stands at its start: begun in a post-step (a touchdown, a knock, a
    // wall), its anim first plays on the next tick.
    let time = inst
        .filter(|i| i.clips[0].0 as usize == clip.clip)
        .map(|i| i.clips[0].1)
        .or_else(|| o.crash_share.filter(|_| phase == 0).map(|share| share * clip.length()))
        .or_else(|| (begun && phase == 0).then_some(0.0));
    let same = b.crash.is_some_and(|c| c.anim == anim);
    if time.is_none() && !same {
        return false;
    }
    let grounded = match phase {
        1 => false,
        2 => true,
        _ => b.grounded,
    };
    if b.crash.is_none() {
        // Into the crash state as `rider_crash` leaves the one before it;
        // the place and frame are the game's, taken below.
        b.leave_rail();
        b.clear_down();
        (b.fight, b.anim.wobble, b.finish, b.anim.skate, b.anim.landing_clip) = (None, None, None, None, None);
        (b.boosts.boost, b.charge, b.ground_spin, b.boosts.speed_boost, b.boosts.trick_boost) = (0.0, 0.0, 0.0, 0.0, 0.0);
        b.crash = Some(ssx3_rider::crash::Crash::at_rate(anim, b.anim.rate));
    }
    take_state(b, s);
    b.grounded = grounded;
    if grounded {
        b.normal = s.normal;
        b.set_ground_side();
    }
    b.tumble_mode.air = !grounded;
    if let Some(c) = b.crash.as_mut() {
        c.take_recorded(phase, o.recover.unwrap_or(c.recover), o.hit, time.map(|t| (anim, t)));
        // In the crash anim, the transforms and share it saved
        // (`crash_phase_anim`), which the tumble's spin and a lost board's
        // launch are taken from.
        if let (0, Some((hips, board)), Some(share)) = (phase, o.saved_transforms(), o.crash_share) {
            (c.saved, c.saved_board) = (Some((share, hips)), Some(board));
        }
    }
    true
}

/// The bones the body's spheres sit on ([`ssx3_rider::pose::SPHERES`]: lower
/// spine, head, the biceps and forearms, thighs and shins), by their index
/// in the model's skeleton, as a trace's bones hold them.
const SPHERE_BONES: [usize; 10] = [1, 5, 7, 9, 12, 14, 16, 17, 19, 20];

/// The player's values parted from the game's, each beyond its own
/// threshold: the lean, crouch, brake, pitch and board alignment by 0.01,
/// the riding-air normal by 0.01 vector distance, the height by 0.5 cm,
/// the posed board root by 2 cm, the speed cap by
/// 1 cm/s, the spring by 0.5 cm, the meter by 0.005, the stance flag, and
/// the body (a sphere's bone over 5 cm from the game's, both from the
/// rider's place), and the near set's rail segments (their count and ids,
/// [`ssx3_rider::rail::Rails::near_rails`]), and the crash's saved transforms
/// ([`crash_saved_apart`]), each when the trace has it.
fn fields(race: &Race, row: &Row, rails: &ssx3_rider::rail::Rails) -> Vec<&'static str> {
    let r = &race.racers[0];
    let b = &r.board;
    let h = &row.hidden;
    let off = |a: f32, b: f32, by: f32| (a - b).abs() > by;
    [
        ("lean", Some(off(b.smooth.lean.value, row.lean, 0.01))),
        ("crouch", Some(off(b.smooth.crouch.value, row.crouch, 0.01))),
        ("brake", Some(off(b.smooth.brake.value, row.brake, 0.01))),
        ("air normal", (row.mode == 1).then_some(b.normal.distance(row.normal) > 0.01)),
        ("height", Some(off(b.ground_mode.height, row.height, 0.5))),
        ("surface", row.surface.map(|s| s != b.ground.surface)),
        ("pitch", row.pitch.map(|p| off(b.smooth.pitch.value, p, 0.01))),
        ("align", row.align.map(|a| off(b.smooth.align.value, a, 0.01))),
        ("board root", row.board.zip(b.drawn_board_place()).map(|(g, p)| g.distance(p) > 2.0)),
        ("speed cap", h.cap.map(|c| off(b.boosts.cap, c, 1.0))),
        ("spring", h.spring.map(|s| off(b.ground_mode.spring[0], s[0], 0.5) || off(b.ground_mode.spring[1], s[1], 0.5))),
        ("meter", h.meter.map(|m| off(r.tricks.meter, m, 0.005))),
        ("stance", row.flag.map(|f| f != b.stance())),
        ("body", b.posed.body.filter(|_| row.bones.len() > SPHERE_BONES[9]).map(|body| SPHERE_BONES.iter().zip(body).any(|(&i, o)| (row.bones[i] - row.pos).distance(o) > 5.0))),
        ("near rails", row.near_rails.map(|g| rails.near_rails(&b.contacts.near) != Some(g))),
        ("crash saved", crash_saved_apart(b, row.state, &row.objects)),
    ]
    .into_iter()
    .filter_map(|(name, apart)| apart.filter(|&a| a).map(|_| name))
    .collect()
}

/// Another rider's pose parted from the game's: its posed board root by
/// 2 cm (the lost board while it flies), and its body (any of its sphere
/// tree's spheres over 5 cm from the game's, both from the rider's place),
/// and its near set's rail segments, and its crash's saved transforms
/// ([`crash_saved_apart`]), each when the trace has it.
fn other_fields(b: &Board, o: &Other, rails: &ssx3_rider::rail::Rails) -> Vec<&'static str> {
    [
        ("board root", o.board.zip(b.drawn_board_place()).map(|(g, p)| g.distance(p) > 2.0)),
        ("body", b.posed.body.zip(o.tree).map(|(body, tree)| tree.iter().zip(body).any(|(g, p)| (*g - o.seen.pos).distance(p) > 5.0))),
        ("near rails", o.near_rails.map(|g| rails.near_rails(&b.contacts.near) != Some(g))),
        ("crash saved", crash_saved_apart(b, o.seen.state, &o.seen.objects)),
    ]
    .into_iter()
    .filter_map(|(name, apart)| apart.filter(|&a| a).map(|_| name))
    .collect()
}

/// The crash's saved transforms parted from the game's, while both play
/// the crash anim (the game's phase 0 in state 8, the port's
/// [`ssx3_rider::crash::Phase::Crash`]) and both have saved: the share by
/// 0.001, the hips' and the board bone's places by 2 cm, their rotations
/// by 0.01 (either sign); when the trace has them.
fn crash_saved_apart(b: &Board, state: u32, o: &Objects) -> Option<bool> {
    let (game, share) = (o.saved_transforms()?, o.crash_share?);
    let c = b.crash.filter(|c| state == 8 && o.crash == Some(0) && c.phase == ssx3_rider::crash::Phase::Crash)?;
    let ((port_share, hips), board) = (c.saved?, c.saved_board?);
    let apart = |p: (Vec3, Quat), g: (Vec3, Quat)| p.0.distance(g.0) > 2.0 || (p.1 - g.1).length().min((p.1 + g.1).length()) > 0.01;
    Some((port_share - share).abs() > 0.001 || apart(hips, game.0) || apart(board, game.1))
}

/// A replay's partings by kind, the scoreboard (`ride-trace`, the trace
/// test): the player apart (in another physics mode, else over 10 cm, else
/// within, by the game's state), each of its values apart
/// ([`Compared::fields`]), the random state, the other riders, and a
/// replay that stopped early. For each kind, the compared rows it parts
/// at, the stretches of consecutive ones, and the first tick.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Score {
    pub kinds: BTreeMap<String, Kind>,
    last: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Kind {
    pub rows: usize,
    pub stretches: usize,
    pub first: u32,
}

impl Score {
    /// A compared row's partings.
    pub fn add(&mut self, row: &Row, c: &Compared) {
        let mut now = BTreeSet::new();
        let p = c.player;
        if p.mode != row.mode {
            now.insert(format!("player: game mode {}, port {}, in state {}", row.mode, p.mode, row.state));
        } else if p.dp > 10.0 {
            now.insert(format!("player: over 10 cm, in state {}", row.state));
        } else if p.apart {
            now.insert(format!("player: within 10 cm, in state {}", row.state));
        }
        now.extend(c.fields.iter().map(|f| format!("value: {f}")));
        if c.rand.is_some() {
            now.insert("random state".into());
        }
        for fields in &c.others_fields {
            now.extend(fields.iter().map(|f| format!("others: value: {f}")));
        }
        for (o, g) in c.others.iter().zip(&row.others) {
            if o.mode != g.seen.mode {
                now.insert("others: in another physics mode".into());
            } else if o.dp > 10.0 {
                now.insert("others: over 10 cm".into());
            } else if o.apart {
                now.insert("others: within 10 cm".into());
            }
        }
        for k in &now {
            let kind = self.kinds.entry(k.clone()).or_insert(Kind { first: row.tick, ..Kind::default() });
            kind.rows += 1;
            kind.stretches += usize::from(!self.last.contains(k));
        }
        self.last = now;
    }

    /// A replay stopped before the trace's end.
    pub fn stopped(&mut self, tick: u32) {
        self.kinds.insert("replay stopped early".into(), Kind { rows: 1, stretches: 1, first: tick });
    }
}

impl std::fmt::Display for Score {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        writeln!(f, "{:>6} {:>9} {:>6}  kind", "rows", "stretches", "first")?;
        for (k, v) in &self.kinds {
            writeln!(f, "{:>6} {:>9} {:>6}  {k}", v.rows, v.stretches, v.first)?;
        }
        Ok(())
    }
}

/// A trace replayed to its end and scored.
#[allow(clippy::too_many_arguments)]
pub fn score(w: &World, names: &Names, location: u8, rows: Arc<Vec<Row>>, map: pad::InputMap, anims: Option<Arc<ssx3_rider::anim::Library>>, opts: &Options) -> Result<Score, Box<dyn Error>> {
    let (mut replay, mut race, mut world) = Replay::new(w, names, location, rows, map, anims, opts)?;
    let mut score = Score::default();
    loop {
        match replay.advance(&mut race, &mut world) {
            Ok(true) => {}
            Ok(false) => break,
            Err(_) => {
                score.stopped(replay.row().tick);
                break;
            }
        }
        if let Some(c) = replay.compare(&mut race, &world) {
            score.add(replay.row(), &c);
        }
    }
    Ok(score)
}

/// The pad cache's slot's lead over the row's tick.
fn lead(r: &Row) -> u32 {
    (r.slot + 30 - r.tick % 30) % 30
}

/// How far (floats a lane) a resync looks for the root's rotation that made
/// a row's frame, where the trace hasn't the rotation
/// ([`Board::root_of_frame`]).
const ROOT_ULPS: i32 = 3;

/// The game's state at a row into a board, to start from: position,
/// velocity, frame, lean, time scale, height; at the gate (state 6, mode 3)
/// on the ground, with the rock as the game has it; the step count (the
/// next step's `game_tick`, the row's riders' tick) and the last leave
/// step, which coming back to the ground reads (`ground_enter`).
fn seat(b: &mut Board, s: &Seen, tick: u32, left: Option<i32>) {
    b.gate = None;
    // Riding switch when the stance flag isn't the rider's own stance.
    if let Some(flag) = s.flag {
        b.switch = flag != b.goofy;
    }
    (b.pos, b.vel, b.normal, b.up) = (s.pos, s.vel, s.normal, s.up);
    // The flight flies on from the place and velocity taken (`air_predictor_step`).
    b.landing.predictor.flying = false;
    let frame_up = if s.mode == 1 { s.up } else { s.normal };
    b.heading = (s.fwd - frame_up * s.fwd.dot(frame_up)).normalize_or(s.fwd);
    // On the ground and at the gate the frame as it stands (`+0x1B0`,
    // `+0x120`), as [`take_state`] takes it.
    if matches!(s.mode, 0 | 3) {
        b.heading = s.fwd;
        b.rot = s.rot.or_else(|| Board::root_of_frame(s.fwd, s.up, ROOT_ULPS)).map(|q| (q, s.fwd, s.up));
    }
    b.grounded = s.mode == 0 || s.mode == 4 || s.state == 6;
    (b.smooth.lean.value, b.time_scale, b.ground_mode.height) = (s.lean, s.scale, s.height);
    if s.state == 6 {
        b.gate_wait(0.0, 0.0);
        if let Some(g) = b.gate.as_mut() {
            g.rock = s.rock;
        }
    }
    b.ticks = tick as i32;
    if let Some(left) = left {
        b.ground_mode.left_ground = left;
    }
    s.hidden.apply(b);
}

/// The landing anim through a resync as the game's layer 2 has it: none
/// unless it plays one (0x3D–0x43; else a landing of the port's own would
/// play again), else the game's: its clip as the trace has it (13 on), or
/// without it, when the port has none (seated on the snow without a
/// touchdown of its own), the anim's first.
fn take_landing(b: &mut Board, s: &Seen, inst: Option<Instance>) {
    let Some(anim) = s.anim else { return };
    if !(0x3D..=0x43).contains(&anim) {
        (b.anim.landing_clip, b.anim.landing_id) = (None, None);
    } else if s.mode == 0 {
        let first = [151, 151, 154, 155, 156, 160, 161][usize::from(anim - 0x3D)];
        match inst.map(|i| i.clips[0].0 as usize).filter(|c| matches!(c, 151..=156 | 160 | 161)) {
            // A landing new to the port is not yet played.
            Some(clip) => {
                if b.anim.landing_clip.is_none() {
                    b.anim.landing_anim = None;
                }
                (b.anim.landing_clip, b.anim.landing_id) = (Some(clip), Some(anim));
            }
            None if b.anim.landing_clip.is_none() => (b.anim.landing_clip, b.anim.landing_id, b.anim.landing_anim) = (Some(first), Some(anim), None),
            None => {}
        }
    }
}

/// The game's state at a row, as far as the trace shows it, into the port's
/// board (resyncing); the predictor starts again when put in the air (one
/// already in the air goes on, as the game's does).
/// `--ulps`: where a rider's values part from the game's row, by how many
/// floats apart each lane is (bit patterns, signed: the port's less the
/// game's), before any resync: the velocity, place and normal (`ULPS`),
/// then the frame's forward and up and the ground's forward and side
/// (`FRAME`).
/// On a rail, the rail step's own values against the trace's (`RAIL`:
/// direction, time, tilt, share, yaw, the balance and the grind blend, in
/// floats), when they part.
fn print_rail(tick: u32, b: &Board, rail: Option<&RailRow>) {
    if let (Some(g), Some(rr)) = (b.rail, rail) {
        let key = |x: f32| if x.to_bits() >> 31 == 1 { -i64::from(x.to_bits() & 0x7FFF_FFFF) } else { i64::from(x.to_bits()) };
        let d = |a: f32, g: f32| key(a) - key(g);
        let gaps = [d(g.dir.x, rr.dir.x), d(g.dir.y, rr.dir.y), d(g.dir.z, rr.dir.z), d(g.time, rr.time), d(g.tilt, rr.tilt), d(g.share, rr.share), d(g.yaw, rr.yaw), d(b.smooth.balance.value, rr.balance[0]), d(b.smooth.grind_lean.value, rr.blend[0])];
        if gaps != [0; 9] || u32::from(g.stance) != rr.stance {
            println!("RAIL {tick} stance {} game {} dir/time/tilt/share/yaw/balance/blend {gaps:?}", g.stance, rr.stance);
        }
    }
}

fn print_ulps(tick: u32, b: &Board, s: &Seen) {
    let key = |x: f32| if x.to_bits() >> 31 == 1 { -i64::from(x.to_bits() & 0x7FFF_FFFF) } else { i64::from(x.to_bits()) };
    let d = |a: Vec3, g: Vec3| [key(a.x) - key(g.x), key(a.y) - key(g.y), key(a.z) - key(g.z)];
    // On a rail the game's normal is the ground's (`+0x370`, the rail's up).
    let normal = if s.mode == 4 { b.rails.normal } else { b.normal };
    // In the tumble's air the game's normal is the touchdown's, left
    // unread; the port's is its up (not compared).
    let normal = if s.mode == 2 && !b.grounded { s.normal } else { normal };
    let (dv, dp, dn) = (d(b.vel, s.vel), d(b.pos, s.pos), d(normal, s.normal));
    if dv != [0; 3] || dp != [0; 3] || dn != [0; 3] {
        println!("ULPS {tick} state {} mode {} vel {dv:?} pos {dp:?} normal {dn:?}", s.state, s.mode);
        if std::env::var_os("ULPS_VALUES").is_some() {
            println!("     port vel {:?} normal {:?} height {:?} game vel {:?} normal {:?} height {:?}", b.vel, normal, b.ground_mode.height, s.vel, s.normal, s.height);
            println!("     port falling {} crouch_air {} finish {} spin {:?} cap {:?} boost {:?} game spin {:?} cap {:?} boost {:?}", b.fall.falling, b.states.crouch_air, b.finish.is_some(), b.ground_spin, b.boosts.cap, b.boosts.boost, s.hidden.ground_spin, s.hidden.cap, s.hidden.boost);
            println!("     port lean {:?} {:?} brake {:?} crouch {:?} switch {} stance {} turning {:?} wobble {:?} game lean {:?} {:?} brake {:?} {:?} crouch {:?} {:?} flag {:?}", b.smooth.lean.value, b.smooth.lean.target, b.smooth.brake.value, b.smooth.crouch.value, b.switch, b.stance(), b.anim.turning, b.anim.wobble, s.lean, s.hidden.lean, s.brake, s.hidden.brake, s.crouch, s.hidden.crouch, s.flag);
        }
    }
    let (df, du) = (d(b.heading, s.fwd), d(b.up, s.up));
    let dg = s.hidden.ground.map(|[f, sd]| (d(b.ground.fwd, Vec3::from(f)), d(b.ground.side, Vec3::from(sd))));
    if df != [0; 3] || du != [0; 3] || dg.is_some_and(|g| g != ([0; 3], [0; 3])) {
        println!("FRAME {tick} state {} mode {} fwd {df:?} up {du:?} ground {dg:?}", s.state, s.mode);
    }
    // In the crash anim, the transforms it saved (`SAVED`: the hips' place
    // and rotation, the board bone's place and rotation, and the share).
    if let (Some((gh, gb)), Some(share), Some(c)) = (s.objects.saved_transforms(), s.objects.crash_share, b.crash.filter(|c| c.phase == ssx3_rider::crash::Phase::Crash))
        && s.state == 8
        && let (Some((ps, ph)), Some(pb)) = (c.saved, c.saved_board)
    {
        let q = |a: Quat, g: Quat| [key(a.x) - key(g.x), key(a.y) - key(g.y), key(a.z) - key(g.z), key(a.w) - key(g.w)];
        let (a, b2, c2, d2) = (d(ph.0, gh.0), q(ph.1, gh.1), d(pb.0, gb.0), q(pb.1, gb.1));
        if (a, b2, c2, d2) != ([0; 3], [0; 4], [0; 3], [0; 4]) || ps != share {
            println!("SAVED {tick} share {} hips {a:?} {b2:?} board {c2:?} {d2:?}", key(ps) - key(share));
        }
    }
    // Tumbling in the air with a landing predicted, what the turn turns
    // toward (`TUMBLE`: the predictor's normal and incoming velocity and
    // the time left, floats apart; the spin vector's length) and, while
    // the board is off, the lost board (`BOARD`), when the trace has them.
    let t = &s.objects.tumble;
    let p = &b.landing.predictor;
    if s.state == 8
        && s.mode == 2
        && !b.grounded
        && let (Some((_, gn, gd)), Some((status, time, now))) = (t.landing, s.pred)
        && matches!(status, 1 | 3)
    {
        let (dn, dd) = (d(p.normal, gn), d(p.dir, Vec3::new(gd[0], gd[1], gd[2])));
        let (left, game_left) = (p.time - p.now, time - now);
        if dn != [0; 3] || dd != [0; 3] || key(left) != key(game_left) || gd[3] != 0.0 {
            println!("TUMBLE {tick} normal {dn:?} dir {dd:?} dir_w {} left {left} game {game_left} spin {:?} game {:?}", gd[3], b.crash.map(|c| c.spin), t.spin.map(|v| v.length()));
        }
    }
    if let (Some(gb), Some(true), Some(pb)) = (t.board, t.board_on, b.lost_board) {
        let q = |a: Quat, g: Quat| [key(a.x) - key(g.x), key(a.y) - key(g.y), key(a.z) - key(g.z), key(a.w) - key(g.w)];
        let (dp, dr, dv, ds) = (d(pb.pos, gb.pos), q(pb.rot, gb.rot), d(pb.vel, gb.vel), d(pb.spin, gb.spin));
        if (dp, dr, dv, ds) != ([0; 3], [0; 4], [0; 3], [0; 3]) {
            println!("BOARD {tick} pos {dp:?} rot {dr:?} vel {dv:?} spin {ds:?}");
        }
    }
}

/// `--every` while tumbling (physics mode 2, state 8) with the port's crash
/// under way: the game's place, velocity and frame (its root rotation when
/// the trace has it), and on the ground the ground's normal (`+0x370`), so
/// each tumbling row's gap is one step's; the crash's phase, anim and spin
/// stay the port's.
fn take_tumble(b: &mut Board, r: &Seen) {
    (b.pos, b.vel, b.up, b.heading) = (r.pos, r.vel, r.up, r.fwd);
    // The flight flies on from the place and velocity taken (`air_predictor_step`).
    b.landing.predictor.flying = false;
    b.rot = r.rot.or_else(|| Board::root_of_frame(r.fwd, r.up, ROOT_ULPS)).map(|q| (q, r.fwd, r.up));
    b.normal = if b.grounded { r.normal } else { r.up };
}

fn take_state(b: &mut Board, r: &Seen) {
    let was_grounded = b.grounded;
    b.rails.off = None;
    // Riding air physics keeps the drawn-up normal separate from the
    // root frame. The tumble's air normal still follows its frame. On a
    // rail the port's normal is the frame's up (`+0x1C0`, which the rail
    // step turns), and the game's ground normal (`+0x370`, the rail's up)
    // is [`ssx3_rider::board::Rails::normal`].
    let normal = if matches!(r.mode, 0 | 1) { r.normal } else { r.up };
    (b.pos, b.vel, b.normal, b.up) = (r.pos, r.vel, normal, r.up);
    // The flight flies on from the place and velocity taken (`air_predictor_step`).
    b.landing.predictor.flying = false;
    if r.mode == 4 {
        b.rails.normal = r.normal;
    }
    let frame_up = if matches!(r.mode, 0 | 1) { r.up } else { normal };
    b.heading = (r.fwd - frame_up * r.fwd.dot(frame_up)).normalize_or(r.fwd);
    // On the ground and frozen (at the gate) the heading is the frame's
    // forward (`+0x1B0`) as it stands, with the root's rotation when the
    // trace has it.
    if matches!(r.mode, 0 | 3) {
        b.heading = r.fwd;
        b.rot = r.rot.or_else(|| Board::root_of_frame(r.fwd, r.up, ROOT_ULPS)).map(|q| (q, r.fwd, r.up));
    }
    (b.smooth.lean.value, b.smooth.crouch.value, b.smooth.brake.value, b.ground_mode.height) = (r.lean, r.crouch, r.brake, r.height);
    if let Some(flag) = r.flag {
        // A stance taken from the game turns the ground's side with it, as
        // `rider_switch_stance` (`0x115168`) does.
        if b.switch != (flag != b.goofy) {
            b.ground.side = -b.ground.side;
            b.ground.fwd = -b.ground.fwd;
        }
        b.switch = flag != b.goofy;
    }
    // The ground's side, which the trace doesn't hold, from its frame on
    // the ground. In the air and on a rail the game's is the last ground's
    // (only the ground probe, the touchdown and `rider_place` write
    // `+0x3B0`, and `rider_switch_stance` negates it), which the port's
    // own keeps: trace 7's flight off the rail at 940 leans the body along
    // it, 38 cm at full lean.
    if r.mode == 0 {
        b.set_ground_side();
    }
    // Put on the ground from the air: touched down now (the machine's
    // `+0x10`, which the traces don't hold).
    if r.mode == 0 && !b.grounded {
        b.ground_mode.touched = b.ticks;
    }
    b.grounded = r.mode == 0;
    // Falling, or just off the ground in the riding state: its post-step
    // put it in physics mode 1 (`rider_ollie(-1)`), and the next step's
    // riding state moves it into the fall, which the port's board enters
    // as it leaves the ground.
    b.fall.falling = r.state == 4 || r.state == 0 && r.mode == 1;
    b.fall.wait = if r.state == 0 && r.mode == 1 { 2 } else { 0 };
    // Off the ground still in the crouch state (2).
    b.states.crouch_air = r.state == 2 && r.mode == 1;
    r.hidden.apply(b);
    if !b.grounded && (was_grounded || b.landing.predicted.is_none()) {
        b.predict();
        // The game's predictor runs on from its takeoff: restarted here, it
        // takes the game's time now (`+0xA0`) and, still searching, its
        // search's time (`+0x98`), its flight carried on to there, so the
        // landing is found on the game's tick and the time to it (what the
        // AI's fall and air controllers, and the camera, read) is measured
        // on the game's clock, not from the resync.
        if let Some((status, time, now)) = r.pred.filter(|_| r.mode == 1) {
            let time = if status == 0 { time } else { now };
            b.landing.predictor.resume(b.pos, b.vel, now, time, &Tuning::default());
        }
    }
    b.pose_bone(b.posed.bone);
    // The box the game's post-step left (`rider_bounds`), which its next
    // gathering of the near set takes; the near set itself stays the
    // port's, gathered on its own ticks.
    b.mark_bounds();
}

/// The catch anim (0x44–0x46, clips 157–159, `rider_catch_rail` from the
/// air) through a resync on a rail, when the trace has layer 2's
/// instances: the game's newest instance's time and rate while it plays
/// one, else none. A catch the port made a tick after the game's, or
/// missed, otherwise comes in as the grind with no catch anim.
fn take_catch_anim(b: &mut Board, layer2: Option<u16>, inst: Option<Instance>) {
    let Some(inst) = inst else { return };
    let catching = layer2.is_some_and(|a| (0x44..=0x46).contains(&a)) && (157..=159).contains(&(inst.clips[0].0 as usize));
    b.anim.catch_anim = catching.then_some((inst.clips[0].1, inst.rate));
}

/// Resyncing on a rail the port had left (`off`, its way off as the step
/// left it): the rail's piece back as it left (`Tricks::take_rail_left`),
/// and the rail spin's anim (0x31–0x36, clips 219–224) the game plays,
/// with its instance's time when the trace has layer 2's instances, else
/// the port's own it left during when it is the game's anim.
fn take_rail_left(r: &mut crate::race::Racer, layer2: Option<u16>, inst: Option<Instance>, off: Option<(u8, Option<(u16, f32)>)>) {
    let spin = layer2.filter(|a| (0x31..=0x36).contains(a)).and_then(|anim| {
        let timed = inst.filter(|i| i.clips[0].0 == u32::from(anim - 0x31) + 219).map(|i| (anim, i.clips[0].1));
        timed.or(off.and_then(|o| o.1).filter(|s| s.0 == anim))
    });
    r.tricks.take_rail_left(&r.board, off.is_some(), spin);
}

/// The game's rail step into the port's board (resyncing on a rail): its
/// direction, time, tilt, share, yaw and grind stance on the port's
/// nearest rail, and the balance, reach and grind blend.
fn take_rail(b: &mut Board, world: &CollisionWorld, r: &RailRow) {
    let Some(hit) = world.rails.nearest(b.pos, 300.0, None) else { return };
    let from_air = b.rail.is_some_and(|g| g.from_air);
    let stance = u8::try_from(r.stance).unwrap_or(1);
    b.rail = Some(ssx3_rider::board::Grind { rail: hit.rail, s: hit.s, dir: r.dir, time: r.time, tilt: r.tilt, share: r.share, yaw: r.yaw, stance, from_air });
    let smoothed = |v: [f32; 3]| ssx3_rider::lean::Smoothed { value: v[0], rate: v[1], target: v[2] };
    (b.smooth.balance, b.smooth.reach, b.smooth.grind_lean) = (smoothed(r.balance), smoothed(r.reach), smoothed(r.blend));
    (b.grounded, b.fall.falling, b.states.crouch_air) = (true, false, false);
}

#[cfg(test)]
mod tests {
    use super::PadRuns;

    /// A run of `n` ticks of the word `w` (the length in word 0's low 12 bits).
    fn run(w: u32, n: u32) -> Option<[u32; 2]> {
        Some([w << 12 | n, 7])
    }

    #[test]
    fn pad_runs_give_each_steps_word() {
        let prev = PadRuns { count: 5, runs: [run(1, 3), run(2, 1), None] };
        // The same run grown by two ticks.
        let row = PadRuns { count: 5, runs: [run(1, 5), run(2, 1), None] };
        assert_eq!(row.words_since(&prev, 2), Some(vec![[1 << 12, 7]; 2]));
        // One more tick of it, then a new run of one.
        let row = PadRuns { count: 6, runs: [run(3, 1), run(1, 4), run(2, 1)] };
        assert_eq!(row.words_since(&prev, 2), Some(vec![[1 << 12, 7], [3 << 12, 7]]));
        // Two new runs, the old one not grown.
        let row = PadRuns { count: 7, runs: [run(4, 1), run(3, 1), run(1, 3)] };
        assert_eq!(row.words_since(&prev, 2), Some(vec![[3 << 12, 7], [4 << 12, 7]]));
        // Not recording (the count and the run as they were): none.
        assert_eq!(prev.words_since(&prev, 1), None);
        // More runs than the row holds: none.
        let row = PadRuns { count: 9, runs: [run(4, 1), run(3, 1), run(5, 1)] };
        assert_eq!(row.words_since(&prev, 4), None);
    }
}
