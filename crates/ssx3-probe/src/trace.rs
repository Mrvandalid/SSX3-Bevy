//! Traces of the game for the port to replay (PLAN.md §4, *Verification*):
//! each logic tick, the player's pad as the game's button states hold it,
//! the player rider's state and the random state, one row per tick.
//!
//! A row is read once the riders' update has advanced the riders' tick
//! (the manager's `+0x08`, at the end of `riders_tick`). On PAL the main
//! loop draws 50 frames a second and runs one or two 60 Hz steps in each,
//! so a second step can come and go before a read: the row then follows a
//! gap, and the pad samples the steps took are read from the pad cache's
//! ring (`[gp−0x850]` = `[0x4A2220]`: 30 slots of 400 bytes, pad 0 at each
//! slot's `+0x04`, the read index at `+0x2EE0`, one slot taken per step),
//! the last three of them in each row.
//!
//! The pointers are the game's (`docs/code/main.md`): the game manager at
//! `0x4A5564`, its pad 0 button states at `+0xA8` (`InputPad`: a count,
//! then 24 records of 28 bytes: value, pressed, released, held, …); the
//! GameModule at `[[gp−0x848] + 0x84]` (`[gp−0x848]` = `[0x4A2228]`), its
//! riders' manager at `+0x0C`, whose players' list at `+0x40` holds their
//! state machines (physics mode `+0xDE0`, state `+0xDE4`), each with its
//! rider at `+0x18` (and the rider's `+0x77C` back at it); `rand`'s six
//! words at `0x4FEA30`.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::pine::{Pine, Result};

/// The pad cache's pointer (`[gp−0x850]`).
const PAD_CACHE: u32 = 0x004a2220;
/// The samples of the pad cache a row holds: the step's and the two before.
const SAMPLES: u32 = 3;
const GAME_MANAGER: u32 = 0x004a5564;
const GAME: u32 = 0x004a2228;
const RAND: u32 = 0x004fea30;

/// The rider's fields a row holds: (name, offset, words, integer).
const RIDER: [(&str, u32, u32, bool); 23] = [
    ("pos", 0x110, 3, false),
    ("rot", 0x120, 4, false),
    ("side", 0x1a0, 3, false),
    ("fwd", 0x1b0, 3, false),
    ("up", 0x1c0, 3, false),
    ("vel", 0x1e0, 3, false),
    ("lean", 0x1f0, 1, false),
    ("pitch", 0x208, 1, false),
    ("brake", 0x214, 1, false),
    ("flags", 0x2d4, 1, true),
    ("meter", 0x2f8, 1, false),
    ("scale", 0x300, 1, false),
    ("normal", 0x370, 3, false),
    ("walls", 0x3f0, 2, false),
    ("surface", 0x438, 1, true),
    ("height", 0x454, 1, false),
    ("crouch", 0x220, 1, false),
    ("boosts", 0x2e8, 2, false),
    ("boost", 0x2fc, 1, false),
    ("cap", 0x2e4, 1, false),
    ("nearest", 0x490, 3, false),
    ("along", 0x4c4, 1, false),
    ("aim", 0x4cc, 1, false),
];

/// Where a further field is read from: the rider, its state machine, its
/// anim controller (`[rider+0x784]`) or its landing predictor
/// (`[rider+0x788]`).
#[derive(Clone, Copy)]
enum Base {
    Rider,
    Machine,
    Anim,
    Predictor,
    Model,
    /// The rider's near set (`[rider+0x860]`, `world_collect_near`).
    Near,
}

/// The player's further fields, after the pad samples: (name, base,
/// offset, words, integer). A smoothed value is the value, its rate, its
/// target, so an aim is (rate, target).
const MORE: [(&str, Base, u32, u32, bool); 81] = [
    ("drawn", Base::Rider, 0x180, 3, false),
    ("rates", Base::Rider, 0x2dc, 2, false),
    ("lean_aim", Base::Rider, 0x1f4, 2, false),
    ("lean_anim", Base::Rider, 0x1fc, 3, false),
    ("brake_aim", Base::Rider, 0x218, 2, false),
    ("crouch_aim", Base::Rider, 0x224, 2, false),
    ("friction", Base::Rider, 0x3f8, 1, false),
    ("bnormal", Base::Rider, 0x390, 3, false),
    ("path", Base::Rider, 0xab8, 1, true),
    ("target", Base::Rider, 0x4a0, 3, false),
    ("style", Base::Rider, 0x364, 1, true),
    ("stance", Base::Rider, 0x324, 1, true),
    ("stance_flag", Base::Rider, 0x320, 1, true),
    ("index", Base::Rider, 0x86c, 1, true),
    ("spring", Base::Machine, 0x04, 2, false),
    ("air_sub", Base::Machine, 0x230, 1, true),
    ("air_phase", Base::Machine, 0x23c, 1, true),
    ("air_target", Base::Machine, 0x240, 2, false),
    ("air_angle", Base::Machine, 0x248, 2, false),
    ("air_turned", Base::Machine, 0x250, 2, false),
    ("air_adjust", Base::Machine, 0x258, 2, false),
    ("air_speed", Base::Machine, 0x268, 2, false),
    ("air_share", Base::Machine, 0x270, 1, false),
    ("anim", Base::Anim, 0x00, 6, true),
    ("pred_status", Base::Predictor, 0xac, 1, true),
    ("pred_flags", Base::Predictor, 0x94, 1, true),
    ("pred_times", Base::Predictor, 0x98, 3, false),
    ("pred_point", Base::Predictor, 0x00, 3, false),
    ("pred_normal", Base::Predictor, 0x20, 3, false),
    ("glance", Base::Rider, 0x35c, 1, false),
    ("size", Base::Model, 0x140, 1, false),
    // The rail step's object (`machine+0xB0`: the direction, the tilt, the
    // time on the rail, the offset share, the yaw, the rail's id), the
    // grind stance, and the smoothed balance, reach and grind blend (value,
    // rate, target), for resyncing on a rail; the pitch and the board's
    // alignment weight likewise.
    ("rail_dir", Base::Machine, 0xb0, 3, false),
    ("rail_tilt", Base::Machine, 0xc0, 1, false),
    ("rail_time", Base::Machine, 0xc4, 1, false),
    ("rail_share", Base::Machine, 0xc8, 1, false),
    ("rail_yaw", Base::Machine, 0xcc, 1, false),
    ("rail_id", Base::Machine, 0xd4, 1, true),
    ("grind", Base::Rider, 0x328, 1, true),
    ("balance", Base::Rider, 0x22c, 3, false),
    ("reach", Base::Rider, 0x25c, 3, false),
    ("grind_blend", Base::Rider, 0x238, 3, false),
    ("pitch", Base::Rider, 0x208, 3, false),
    ("align", Base::Rider, 0x2bc, 3, false),
    // The step the board last came on to the ground (`ground_enter`).
    ("touched", Base::Machine, 0x10, 1, true),
    // The states' objects, for resyncing in them: the crash's
    // (`machine+0x2C0`: the phase, the anim time saved, the hit flag and
    // its velocity, the recover meter), the reset's (`+0x350`: the kind
    // wasn't 0, the progress), the finish's phase (`+0x360`), the stall's
    // phase (`Rider+0x32C`) and object (`+0x370`: time, stick; fast, the
    // spot's flag, facing back), and the arc's T/2 and time (`+0x110`'s
    // `+0x84`, `+0x88`).
    ("crash", Base::Machine, 0x2c0, 1, true),
    ("crash_time", Base::Machine, 0x310, 1, false),
    ("crash_hit", Base::Machine, 0x314, 1, true),
    ("crash_hit_vel", Base::Machine, 0x320, 3, false),
    ("recover", Base::Machine, 0x330, 1, false),
    // The crash object's (`+0x2C0`, docs/code/crash.md) root and board
    // bones' transforms saved during the crash anim (`+0x10`–`+0x4C`),
    // the anim time saved with them (`+0x50`), the hit flag (`+0x54`) and
    // its velocity (`+0x60`).
    ("crash_saved", Base::Machine, 0x2d0, 16, false),
    ("crash_time", Base::Machine, 0x310, 1, false),
    ("crash_hit", Base::Machine, 0x314, 1, true),
    ("crash_hit_vel", Base::Machine, 0x320, 3, false),
    ("reset_kind", Base::Machine, 0x350, 1, true),
    ("reset_progress", Base::Machine, 0x354, 1, false),
    ("finish", Base::Machine, 0x360, 1, true),
    ("stall_phase", Base::Rider, 0x32c, 1, true),
    ("stall", Base::Machine, 0x370, 2, false),
    ("stall_flags", Base::Machine, 0x378, 3, true),
    ("arc_time", Base::Machine, 0x194, 2, false),
    // The trick level and its timer (Ubers start while it runs).
    ("level", Base::Rider, 0x2f4, 1, true),
    ("level_timer", Base::Rider, 0x2f0, 1, false),
    // The drawn rider's matrix's side and forward rows (`+0x160`, `+0x170`,
    // as `rider_pose` writes it; its up is `drawn`), which `rider_hit_wall`
    // judges a hit by, and the last wall's normal (`+0x3E0`, the wall
    // count's), the normal of the last hit it took.
    ("model_side", Base::Rider, 0x160, 3, false),
    ("model_fwd", Base::Rider, 0x170, 3, false),
    ("last_wall", Base::Rider, 0x3e0, 3, false),
    // The drawn matrix's translation (`+0x190`, the feet a wall hit's height
    // is measured from) and the anim override's position (`+0x9D0`, which
    // the rail's reach adds to the board bone).
    ("model_pos", Base::Rider, 0x190, 3, false),
    ("override", Base::Rider, 0x9d0, 3, false),
    // The body's bump absorption: its value, rate and target (`+0x2C8`–`+0x2D0`).
    ("absorb", Base::Rider, 0x2c8, 3, false),
    // The ground's frame as the last probe set it (`+0x3A0` forward, `+0x3B0`
    // side), which the ground step splits the velocity along and the next
    // probe's point leans along; set before the up's turn, so not the
    // frame's at the row's end. Then the probe's hit point (`+0x460`), the
    // ground's patch (`+0x430`) and its (s, t) there (`+0xAAC`, `+0xAB0`).
    ("ground_fwd", Base::Rider, 0x3a0, 3, false),
    ("ground_side", Base::Rider, 0x3b0, 3, false),
    ("ground_point", Base::Rider, 0x460, 3, false),
    ("ground_patch", Base::Rider, 0x430, 1, true),
    ("ground_st", Base::Rider, 0xaac, 2, false),
    // The tumble's turn in the air and the lost board (from the next
    // recording on; det-g's rider 1 from 6089, docs/traces.md):
    // `phys_tumble_air` (`0x137750`) turns the root by `air_orient`
    // (`0x121AA0`) onto the predictor's normal (`+0x20`, `pred_normal`) and
    // its landing's incoming velocity (`+0x10`, all four words: `air_orient`
    // takes the direction only when they aren't all zero), at f = the time
    // scale / (`+0x98` − `+0xA0`). The tumble object (physics mode 2's,
    // inline at `machine+0x30`): "in the air" (`+0x00`), the lost board's
    // velocity and spin (`+0x10`, `+0x20`, `lost_board_launch`) and the
    // tumble's spin vector (`+0x30`); the lost board's place and rotation
    // and its flag (`Rider+0x130`, `+0x140`, `+0x150`).
    ("pred_dir", Base::Predictor, 0x10, 4, false),
    ("tumble_air", Base::Machine, 0x30, 1, true),
    ("tumble_board_vel", Base::Machine, 0x40, 3, false),
    ("tumble_board_spin", Base::Machine, 0x50, 3, false),
    ("tumble_spin", Base::Machine, 0x60, 3, false),
    ("lost_board_pos", Base::Rider, 0x130, 3, false),
    ("lost_board_rot", Base::Rider, 0x140, 4, false),
    ("lost_board_on", Base::Rider, 0x150, 1, true),
];

/// Each other rider's fields, as `r{slot}_{name}{word}` (its slot in the
/// race's riders, `+0x28`). An AI rider's machine is its AI controller:
/// `+0xDF0` the desired speed; `+0xE0C`… the grab, the plan, sloppy, the
/// fall's first air step, hold-to-end, hold, Uber, tweak; `+0xE2C`… the
/// grab's lead, the time left when chosen, the slack; `+0xE38`, `+0xE3C`
/// the planned spin and flip.
const OTHER: [(&str, Base, u32, u32, bool); 86] = [
    // The rail step's object (`machine+0xB0`: the direction, the tilt, the
    // time on the rail, the offset share, the yaw, the rail's id), the
    // grind stance and the smoothed balance, reach and grind blend, as the
    // player's: the riders' first rail steps on det-h (1673, 1688, 1931).
    ("rail_dir", Base::Machine, 0xb0, 3, false),
    ("rail_tilt", Base::Machine, 0xc0, 1, false),
    ("rail_time", Base::Machine, 0xc4, 1, false),
    ("rail_share", Base::Machine, 0xc8, 1, false),
    ("rail_yaw", Base::Machine, 0xcc, 1, false),
    ("rail_id", Base::Machine, 0xd4, 1, true),
    ("grind", Base::Rider, 0x328, 1, true),
    ("balance", Base::Rider, 0x22c, 3, false),
    ("reach", Base::Rider, 0x25c, 3, false),
    ("grind_blend", Base::Rider, 0x238, 3, false),
    ("pos", Base::Rider, 0x110, 3, false),
    // The root's rotation, which the frame's axes give only to a float
    // (October 2026 on).
    ("rot", Base::Rider, 0x120, 4, false),
    ("vel", Base::Rider, 0x1e0, 3, false),
    ("fwd", Base::Rider, 0x1b0, 3, false),
    ("up", Base::Rider, 0x1c0, 3, false),
    ("normal", Base::Rider, 0x370, 3, false),
    ("drawn", Base::Rider, 0x180, 3, false),
    // The drawn rider's matrix's side and forward rows (`+0x160`, `+0x170`,
    // as `rider_pose` writes it; `drawn` its up), as the player's
    // `model_side`, `model_fwd` (2026-10-15 on).
    ("model_side", Base::Rider, 0x160, 3, false),
    ("model_fwd", Base::Rider, 0x170, 3, false),
    ("lean", Base::Rider, 0x1f0, 1, false),
    ("crouch", Base::Rider, 0x220, 1, false),
    ("brake", Base::Rider, 0x214, 1, false),
    ("boost", Base::Rider, 0x2fc, 1, false),
    ("meter", Base::Rider, 0x2f8, 1, false),
    ("scale", Base::Rider, 0x300, 1, false),
    ("height", Base::Rider, 0x454, 1, false),
    ("surface", Base::Rider, 0x438, 1, true),
    ("path", Base::Rider, 0xab8, 1, true),
    ("along", Base::Rider, 0x4c4, 1, false),
    ("aim", Base::Rider, 0x4cc, 1, false),
    ("style", Base::Rider, 0x364, 1, true),
    ("stance", Base::Rider, 0x324, 1, true),
    ("stance_flag", Base::Rider, 0x320, 1, true),
    ("index", Base::Rider, 0x86c, 1, true),
    ("mode", Base::Machine, 0xde0, 1, true),
    ("state", Base::Machine, 0xde4, 1, true),
    ("rock", Base::Machine, 0x2a0, 1, false),
    ("left", Base::Machine, 0x14, 1, true),
    ("anim", Base::Anim, 0x08, 1, true),
    ("glance", Base::Rider, 0x35c, 1, false),
    ("pred_status", Base::Predictor, 0xac, 1, true),
    ("pred_times", Base::Predictor, 0x98, 3, false),
    ("ai_desired", Base::Machine, 0xdf0, 1, false),
    ("ai_flags", Base::Machine, 0xe0c, 8, true),
    ("ai_times", Base::Machine, 0xe2c, 3, false),
    ("ai_spin", Base::Machine, 0xe38, 2, false),
    ("size", Base::Model, 0x140, 1, false),
    // The hidden state a resync takes (`replay::Hidden`), as the player's.
    ("lean_aim", Base::Rider, 0x1f4, 2, false),
    ("lean_anim", Base::Rider, 0x1fc, 3, false),
    ("brake_aim", Base::Rider, 0x218, 2, false),
    ("crouch_aim", Base::Rider, 0x224, 2, false),
    ("pitch", Base::Rider, 0x208, 3, false),
    ("align", Base::Rider, 0x2bc, 3, false),
    ("spring", Base::Machine, 0x04, 2, false),
    ("cap", Base::Rider, 0x2e4, 1, false),
    ("boosts", Base::Rider, 0x2e8, 2, false),
    ("rates", Base::Rider, 0x2dc, 2, false),
    ("touched", Base::Machine, 0x10, 1, true),
    // The crash's phase and recover meter, the reset's progress.
    ("crash", Base::Machine, 0x2c0, 1, true),
    ("recover", Base::Machine, 0x330, 1, false),
    // The crash object's (`+0x2C0`, docs/code/crash.md) root and board
    // bones' transforms saved during the crash anim (`+0x10`–`+0x4C`),
    // the anim time saved with them (`+0x50`), the hit flag (`+0x54`) and
    // its velocity (`+0x60`).
    ("crash_saved", Base::Machine, 0x2d0, 16, false),
    ("crash_time", Base::Machine, 0x310, 1, false),
    ("crash_hit", Base::Machine, 0x314, 1, true),
    ("crash_hit_vel", Base::Machine, 0x320, 3, false),
    ("reset_progress", Base::Machine, 0x354, 1, false),
    ("level", Base::Rider, 0x2f4, 1, true),
    ("level_timer", Base::Rider, 0x2f0, 1, false),
    // The ground's frame from the last probe, as the player's.
    ("ground_fwd", Base::Rider, 0x3a0, 3, false),
    ("ground_side", Base::Rider, 0x3b0, 3, false),
    // The body's bump absorption (value, rate, target), which moves the
    // posed root and board along the root's Z (`rider_pose`), as the
    // player's `absorb`.
    ("absorb", Base::Rider, 0x2c8, 3, false),
    // The board's normal, which the absorption's drop and the board's
    // alignment read (as the player's `bnormal`), and how many spline
    // segments the near set's third list holds (`+0x210`), which the rail
    // queries search (`world_spline_nearest`): rider 4's post at det-c's
    // 4060.
    ("bnormal", Base::Rider, 0x390, 3, false),
    ("near_splines", Base::Near, 0x210, 1, true),
    // The nearest point on its AI path and the target 796 cm on (`+0x490`,
    // `+0x4A0`), which `ai_steer` aims at pulled back toward the path
    // (`0x100610`), as the player's `nearest`, `target`.
    ("nearest", Base::Rider, 0x490, 3, false),
    ("target", Base::Rider, 0x4a0, 3, false),
    // Its revenge target (2026-10-15 on): `riders_revenge` (`0x10F878`,
    // every sixth tick) clears `+0xF0` and sets `+0xF8` to −1, then sets
    // `+0xF0` to 1 and `+0xF8` to the slot of the last rider toward whom
    // `ai_aggression` answers 4 (the rider who last hit it, in effect),
    // which `ai_is_revenge` (`0x10D9E8`) and the revenge strategy read.
    ("revenge_on", Base::Rider, 0xf0, 1, true),
    ("revenge", Base::Rider, 0xf8, 1, true),
    // The tumble's turn in the air and the lost board, as the player's
    // (from the next recording on): the predictor's landing point, normal
    // and incoming velocity (`+0x00`, `+0x20`, `+0x10`), the tumble
    // object's (`machine+0x30`) "in the air", lost board velocity and spin
    // and spin vector, the lost board's place, rotation and flag.
    ("pred_point", Base::Predictor, 0x00, 3, false),
    ("pred_normal", Base::Predictor, 0x20, 3, false),
    ("pred_dir", Base::Predictor, 0x10, 4, false),
    ("tumble_air", Base::Machine, 0x30, 1, true),
    ("tumble_board_vel", Base::Machine, 0x40, 3, false),
    ("tumble_board_spin", Base::Machine, 0x50, 3, false),
    ("tumble_spin", Base::Machine, 0x60, 3, false),
    ("lost_board_pos", Base::Rider, 0x130, 3, false),
    ("lost_board_rot", Base::Rider, 0x140, 4, false),
    ("lost_board_on", Base::Rider, 0x150, 1, true),
];

/// The anim controller's layers (`Controller+0x50`).
const LAYERS: u32 = 6;

/// How many of each layer's instances are read, newest first: a layer
/// fading between two clips while a third fades out holds three.
const DEPTH: usize = 3;

/// An anim layer instance's fields (`anim_track_instances`, `0x314140`):
/// three sub-clips from `+0x04`, 28 bytes each (the clip key, `clip << 8 |
/// bank`; the time and length in seconds, `time…_0` and `_1`; the weight;
/// whether active), then the playback rate (`+0x90`), the fade
/// (`anim_fade_step`: the weight `+0x94`, its goal `+0x98`, the time left
/// `+0x9C`, a fade-out `+0xA0`) and `+0xC0` (at its end): (name, integer,
/// words), read in this order.
const INSTANCE: [(&str, bool, u32); 16] = [
    ("clip0_", true, 1),
    ("time0_", false, 2),
    ("weight0_", false, 1),
    ("active0_", true, 1),
    ("clip1_", true, 1),
    ("time1_", false, 2),
    ("weight1_", false, 1),
    ("active1_", true, 1),
    ("clip2_", true, 1),
    ("time2_", false, 2),
    ("weight2_", false, 1),
    ("active2_", true, 1),
    ("rate", false, 1),
    ("fade", false, 3),
    ("out", true, 1),
    ("end", true, 1),
];

/// Each instance's [`INSTANCE`] words (`None` for none), and the instance
/// before each (`+0xC8`), in one read; a read that ends on another tick
/// marks the row torn.
type Instances = (Vec<Option<Vec<u32>>>, Vec<u32>);
fn instances(p: &mut Pine, at: &[u32], poll: [u32; 2], (tick, slot): (u32, u32), torn: &mut bool) -> Result<Instances> {
    let live = |a: u32| a != 0 && a < 0x0200_0000;
    let offsets: Vec<u32> = (0..3).flat_map(|s| [4 + 28 * s, 8 + 28 * s, 0x10 + 28 * s, 0x14 + 28 * s, 0x18 + 28 * s]).chain([0x90, 0x94, 0x98, 0x9c, 0xa0, 0xc0, 0xc8]).collect();
    let mut addrs: Vec<u32> = at.iter().filter(|&&a| live(a)).flat_map(|&a| offsets.iter().map(move |o| a + o)).collect();
    addrs.extend(poll);
    let v = p.read_words(&addrs)?;
    *torn |= v[v.len() - 2] != tick || v[v.len() - 1] != slot;
    let (mut words, mut next) = (Vec::new(), Vec::new());
    let mut k = 0;
    for &a in at {
        if live(a) {
            let w = &v[k..k + offsets.len()];
            // The clip key, time, length, weight, active (×3), the rate, the
            // fade and the end.
            words.push(Some(w[..offsets.len() - 1].to_vec()));
            next.push(w[offsets.len() - 1]);
            k += offsets.len();
        } else {
            words.push(None);
            next.push(0);
        }
    }
    Ok((words, next))
}

/// The columns [`near_kinds`] gives each rider's near set.
const NEAR_KINDS: [&str; 5] = ["near_rails", "near_rail_ids", "near_unrailed", "near_railmods", "near_flexrails"];

/// What each near set's third list (`+0x210` entries, their pointers from
/// `+0x214`; `world_spline_nearest` `0x334148`) holds, by the entry's
/// kind (`+0x08`): spline segments (kind 1) whose spline (`+0x68`) has the
/// rail flag (its `+0x1C` & 1), with the wrapping sum of their splines' ids
/// (the spline's `+0x00`, index << 8 | location), and those without the
/// flag; RailModifiers (2); flex rails (3). Three reads, each after the
/// last; one that ends on another tick marks the row torn.
fn near_kinds(p: &mut Pine, nears: &[u32], poll: [u32; 2], (tick, slot): (u32, u32), torn: &mut bool) -> Result<Vec<u32>> {
    let live = |a: u32| a != 0 && a < 0x0200_0000;
    let mut at: Vec<u32> = nears.iter().filter(|&&n| live(n)).map(|n| n + 0x210).collect();
    at.extend(poll);
    let counts = p.read_words(&at)?;
    *torn |= counts[counts.len() - 2] != tick || counts[counts.len() - 1] != slot;
    let mut lists = Vec::new();
    let mut k = 0;
    for &n in nears {
        if live(n) {
            lists.push((0..counts[k].min(512)).map(|i| n + 0x214 + 4 * i).collect::<Vec<_>>());
            k += 1;
        } else {
            lists.push(Vec::new());
        }
    }
    let mut at: Vec<u32> = lists.iter().flatten().copied().collect();
    at.extend(poll);
    let entries = p.read_words(&at)?;
    *torn |= entries[entries.len() - 2] != tick || entries[entries.len() - 1] != slot;
    let mut at: Vec<u32> = entries[..entries.len() - 2].iter().flat_map(|&e| [e + 0x08, e + 0x68]).collect();
    at.extend(poll);
    let kinds = p.read_words(&at)?;
    *torn |= kinds[kinds.len() - 2] != tick || kinds[kinds.len() - 1] != slot;
    let segments: Vec<u32> = kinds[..kinds.len() - 2].chunks(2).filter(|w| w[0] == 1 && live(w[1])).map(|w| w[1]).collect();
    let mut at: Vec<u32> = segments.iter().flat_map(|&s| [s, s + 0x1c]).collect();
    at.extend(poll);
    let splines = p.read_words(&at)?;
    *torn |= splines[splines.len() - 2] != tick || splines[splines.len() - 1] != slot;
    let mut out = Vec::new();
    let (mut e, mut s) = (0, 0);
    for list in &lists {
        let mut v = [0u32; 5];
        for _ in list {
            let (kind, spline) = (kinds[2 * e], kinds[2 * e + 1]);
            e += 1;
            match kind {
                1 if live(spline) => {
                    let (id, flags) = (splines[2 * s], splines[2 * s + 1]);
                    s += 1;
                    if flags & 1 != 0 {
                        v[0] += 1;
                        v[1] = v[1].wrapping_add(id);
                    } else {
                        v[2] += 1;
                    }
                }
                2 => v[3] += 1,
                3 => v[4] += 1,
                _ => {}
            }
        }
        out.extend(v);
    }
    Ok(out)
}

/// A rider's pose: its posed hips and board root in the world (the model's
/// bone array, `[[rider+0x780]+0x2C]`, 0x20 bytes a bone, at the indices
/// `+0x89C` and `+0x8A0`) and its sphere tree (`[rider+0xAA0]`: the bound's
/// centre `+0x10`, each sphere's centre `+0x30`, 0x20 apart, `+0x2C` of
/// them), as columns `{prefix}hips{w}`, `{prefix}board{w}`,
/// `{prefix}tree_bound{w}` and `{prefix}tree{k}_{w}`.
fn pose_words(p: &mut Pine, rider: u32, prefix: &str, names: &mut Vec<String>) -> Result<Vec<(u32, bool)>> {
    let word = |p: &mut Pine, a: u32| -> Result<u32> { Ok(p.read_words(&[a])?[0]) };
    let live = |a: u32| a != 0 && a < 0x0200_0000;
    let mut out = Vec::new();
    let model = word(p, rider + 0x780)?;
    if live(model) {
        let bones = word(p, model + 0x2c)?;
        let (hips, board) = (word(p, rider + 0x89c)?, word(p, rider + 0x8a0)?);
        if live(bones) && hips < 64 && board < 64 {
            for (name, i) in [("hips", hips), ("board", board)] {
                for w in 0..3 {
                    out.push((bones + 0x20 * i + 4 * w, false));
                    names.push(format!("{prefix}{name}{w}"));
                }
            }
            // The hips' rotation (the bone's quaternion, `+0x10`), whose Y
            // axis `rider_rail_obstacle` moves the hips along.
            for w in 0..4 {
                out.push((bones + 0x20 * hips + 0x10 + 4 * w, false));
                names.push(format!("{prefix}hips_rot{w}"));
            }
            // The hips' place's fourth word (`+0x0C`): `rider_rail_obstacle`
            // measures the hips from the rail point in four components.
            out.push((bones + 0x20 * hips + 0x0c, false));
            names.push(format!("{prefix}hips_w0"));
        }
    }
    let tree = word(p, rider + 0xaa0)?;
    if live(tree) {
        let count = word(p, tree + 0x2c)?.min(16);
        for w in 0..3 {
            out.push((tree + 0x10 + 4 * w, false));
            names.push(format!("{prefix}tree_bound{w}"));
        }
        for k in 0..count {
            for w in 0..3 {
                out.push((tree + 0x30 + 0x20 * k + 4 * w, false));
                names.push(format!("{prefix}tree{k}_{w}"));
            }
        }
    }
    Ok(out)
}

/// The addresses of `fields` for a rider, and whether each word is an
/// integer; the column names go to `names`.
fn field_words(p: &mut Pine, fields: &[(&str, Base, u32, u32, bool)], rider: u32, machine: u32, prefix: &str, names: &mut Vec<String>) -> Result<Vec<(u32, bool)>> {
    let anim = p.read_words(&[rider + 0x784])?[0];
    let predictor = p.read_words(&[rider + 0x788])?[0];
    let model = p.read_words(&[rider + 0x780])?[0];
    let near = p.read_words(&[rider + 0x860])?[0];
    let mut out = Vec::new();
    for &(name, base, off, n, int) in fields {
        let at = match base {
            Base::Rider => rider,
            Base::Machine => machine,
            Base::Anim => anim,
            Base::Predictor => predictor,
            Base::Model => model,
            Base::Near => near,
        };
        for w in 0..n {
            out.push((at + off + 4 * w, int));
            names.push(format!("{prefix}{name}{w}"));
        }
    }
    Ok(out)
}

/// Each bone of a model with its parent's index (`None` for a root), in
/// the order of the model's posed bones (`Model+0x2C`): part by part
/// (`Model+0x0C`, `+0x08` of them, 0x58 bytes: the first bone `+0x04`, the
/// bone records `+0x38`, 0x50 bytes each, their count `+0x44`), a record's
/// parent the index of its posed bone (`+0x12`, 0xFFFF for none; `+0x10`
/// is the parent's part id), as `model_fk` reads it.
fn bone_parents(p: &mut Pine, model: u32) -> Result<Vec<Option<u32>>> {
    let head = p.read_words(&[model + 0x08, model + 0x0c])?;
    let (count, parts) = (head[0].min(64), head[1]);
    let part = |k: u32| [parts + 0x58 * k + 0x04, parts + 0x58 * k + 0x38, parts + 0x58 * k + 0x44];
    let parts = p.read_words(&(0..count).flat_map(part).collect::<Vec<_>>())?;
    let mut out = Vec::new();
    for w in parts.chunks(3) {
        let (start, records, n) = (w[0] as usize, w[1], w[2].min(64));
        let links = p.read_words(&(0..n).map(|j| records + 0x50 * j + 0x10).collect::<Vec<_>>())?;
        for (j, &link) in links.iter().enumerate() {
            if out.len() <= start + j {
                out.resize(start + j + 1, None);
            }
            out[start + j] = Some(link >> 16).filter(|&b| b != 0xffff);
        }
    }
    Ok(out)
}

/// Records `seconds` of the game, a row per logic tick, to `out` (CSV).
/// Reading only: PCSX2's window is left alone, so the run is ridden by
/// hand (or by a script played separately).
pub fn record(slot: u16, out: &Path, seconds: f32) -> Result<()> {
    let mut p = Pine::connect(slot)?;
    let word = |p: &mut Pine, a: u32| -> Result<u32> { Ok(p.read_words(&[a])?[0]) };
    let manager = word(&mut p, GAME_MANAGER)?;
    let pad = word(&mut p, manager + 0xa8)?;
    let game = word(&mut p, GAME)?;
    let module = word(&mut p, game + 0x84)?;
    let riders = if module == 0 { 0 } else { word(&mut p, module + 0x0c)? };
    let machine = if riders == 0 { 0 } else { word(&mut p, riders + 0x40)? };
    let rider = if machine == 0 { 0 } else { word(&mut p, machine + 0x18)? };
    if pad == 0 || rider == 0 || word(&mut p, rider + 0x77c)? != machine {
        return Err(format!("no race under way (pad {pad:#x}, machine {machine:#x}, rider {rider:#x})").into());
    }
    // The save state the race was set up with, once, beside the trace
    // (`<trace>.state.toml`), for the player's character (its style bit,
    // `+0x364`).
    let style = word(&mut p, rider + 0x364)?;
    let character = [1, 4, 0x20, 2, 8, 0x100, 0x200, 0x80, 0x10, 0x40].iter().position(|&m| m == style);
    let state = out.with_extension("state.toml");
    std::fs::write(&state, crate::state::read(&mut p, character)?)?;
    eprintln!("the save state ({}) in {}", character.map_or("no character".into(), |c| format!("character {c}")), state.display());
    let cache = word(&mut p, PAD_CACHE)?;
    eprintln!("pad states {pad:#x}, pad cache {cache:#x}, rider {rider:#x}, machine {machine:#x}");
    // The riders' tick and the pad cache's read index, polled.
    let poll = [riders + 0x08, cache + 0x2ee0];
    // Then one message a step: the pad's 24 records (value, pressed,
    // released, held), the rider's fields, the machine's mode and state,
    // rand; the last samples taken; and the poll again (a row read across
    // a step is torn).
    let mut addrs = Vec::new();
    for k in 0..24 {
        for w in 0..4 {
            addrs.push(pad + 4 + 28 * k + 4 * w);
        }
    }
    for &(_, off, n, _) in &RIDER {
        for w in 0..n {
            addrs.push(rider + off + 4 * w);
        }
    }
    addrs.extend([machine + 0xde0, machine + 0xde4]);
    // The race's state, its elapsed ticks and countdown (the riders'
    // manager's `+0x04`, `+0x0C`, `+0x1C`), and the gate's rock (state 6's
    // object, `machine+0x290`, its `+0x10`).
    addrs.extend([riders + 0x04, riders + 0x0c, riders + 0x1c, machine + 0x290 + 0x10]);
    // The ground's physics object (the machine's first): the step the board
    // came on to the ground and last left it (`+0x10`, `+0x14`).
    addrs.extend([machine + 0x10, machine + 0x14]);
    // The posed hips and board root in the world (the model's bone array,
    // `[[rider+0x780]+0x2C]`, 0x20 bytes a bone, at the indices `+0x89C`
    // and `+0x8A0`), as the last pose left them.
    let model = word(&mut p, rider + 0x780)?;
    let bones = word(&mut p, model + 0x2c)?;
    let (hips, board) = (word(&mut p, rider + 0x89c)?, word(&mut p, rider + 0x8a0)?);
    addrs.extend((0..3).map(|w| bones + 0x20 * hips + 4 * w));
    addrs.extend((0..3).map(|w| bones + 0x20 * board + 4 * w));
    addrs.extend((0..6).map(|w| RAND + 4 * w));
    // After the samples: the player's further fields, then each other
    // rider's (the race's riders, `+0x28`, six slots of riders or their
    // machines: the rider's `+0x77C` is its machine, the machine's `+0x18`
    // its rider).
    let mut names = Vec::new();
    let mut more = field_words(&mut p, &MORE, rider, machine, "", &mut names)?;
    // The player's hips' rotation (the bone's quaternion, `+0x10`) and its
    // near set's spline count, as the other riders' `hips_rot`,
    // `near_splines`.
    for w in 0..4 {
        more.push((bones + 0x20 * hips + 0x10 + 4 * w, false));
        names.push(format!("hips_rot{w}"));
    }
    let near = word(&mut p, rider + 0x860)?;
    more.push((near + 0x210, true));
    names.push("near_splines0".into());
    more.push((bones + 0x20 * hips + 0x0c, false));
    names.push("hips_w0".into());
    // Each rider's near set (`+0x860`), whose third list's entries are
    // sorted by kind each row ([`near_kinds`]).
    let mut nears = vec![(String::new(), near)];
    // Each rider's anim controller (`+0x784`), whose layers are read after.
    let mut anims = vec![(String::new(), word(&mut p, rider + 0x784)?)];
    let mut others = 0;
    for k in 0..6u32 {
        let e = word(&mut p, riders + 0x28 + 4 * k)?;
        if e == 0 {
            continue;
        }
        let (r, m) = {
            let m = word(&mut p, e + 0x77c)?;
            if m != 0 && m < 0x0200_0000 && word(&mut p, m + 0x18)? == e {
                (e, m)
            } else {
                let r = word(&mut p, e + 0x18)?;
                if r != 0 && r < 0x0200_0000 && word(&mut p, r + 0x77c)? == e { (r, e) } else { continue }
            }
        };
        if r == rider {
            continue;
        }
        more.extend(field_words(&mut p, &OTHER, r, m, &format!("r{k}_"), &mut names)?);
        // Its pose as the last pose left it, for the contacts between riders
        // (`r{slot}_hips`, `_board`: the posed hips and board root; then its
        // sphere tree's bound and spheres, as the player's).
        more.extend(pose_words(&mut p, r, &format!("r{k}_"), &mut names)?);
        // Its posed bones in the world, as the player's
        // (`r{slot}_bone{i}p{parent}_{w}`; 2026-10-15 on).
        let model = word(&mut p, r + 0x780)?;
        if model != 0 && model < 0x0200_0000 {
            let bones = word(&mut p, model + 0x2c)?;
            if bones != 0 && bones < 0x0200_0000 {
                for (i, parent) in bone_parents(&mut p, model)?.into_iter().enumerate() {
                    for w in 0..3 {
                        more.push((bones + 0x20 * i as u32 + 4 * w, false));
                        names.push(format!("r{k}_bone{i}p{}_{w}", parent.map_or(-1, |p| p as i64)));
                    }
                }
            }
        }
        nears.push((format!("r{k}_"), word(&mut p, r + 0x860)?));
        anims.push((format!("r{k}_"), word(&mut p, r + 0x784)?));
        others += 1;
    }
    // Last, the player's posed bones in the world (position first), each
    // column naming the bone and its parent (`bone{i}p{parent}_{w}`, −1
    // for a root).
    for (i, parent) in bone_parents(&mut p, model)?.into_iter().enumerate() {
        for w in 0..3 {
            more.push((bones + 0x20 * i as u32 + 4 * w, false));
            names.push(format!("bone{i}p{}_{w}", parent.map_or(-1, |p| p as i64)));
        }
    }
    // The rider's sphere tree (`[rider+0xAA0]`, `RiderSphereTree`): its
    // bound's centre (`+0x10`) and each sphere's centre (`+0x30`, 0x20
    // each: centre, radius `+0x40`, bone `+0x44`), as the last pose left
    // them: the spheres the contacts test.
    let tree = word(&mut p, rider + 0xaa0)?;
    if tree != 0 && tree < 0x0200_0000 {
        let count = word(&mut p, tree + 0x2c)?.min(16);
        for w in 0..3 {
            more.push((tree + 0x10 + 4 * w, false));
            names.push(format!("tree_bound{w}"));
        }
        for k in 0..count {
            for w in 0..3 {
                more.push((tree + 0x30 + 0x20 * k + 4 * w, false));
                names.push(format!("tree{k}_{w}"));
            }
        }
    }
    // Every rider's anim layers' tracks (`[[rider+0x784]+0x50]`, 8 bytes a
    // layer, `+4` its newest instance): read each row, then their newest
    // [`DEPTH`] instances (`layer{l}_{i}_`, the others' `r{slot}_`).
    let mut heads = Vec::new();
    let mut layer_names = Vec::new();
    for (prefix, anim) in &anims {
        let tracks = word(&mut p, anim + 0x50)?;
        heads.extend((0..LAYERS).map(|l| tracks + 8 * l + 4));
        for l in 0..LAYERS {
            for i in 0..DEPTH {
                for &(field, _, n) in &INSTANCE {
                    for w in 0..n {
                        layer_names.push(format!("{prefix}layer{l}_{i}_{field}{w}"));
                    }
                }
            }
        }
    }
    // The player's pad words as its state step took them: the machine's
    // replay channel (`+0xDF8`, `replay_channel_take`; docs/code/replays.md),
    // which `replay_pad` (`0x26CEA0`, the end of `player_make_input`
    // `0x127998`) lengthens each tick the replay records (state 0): runs of
    // 8 bytes from `+0x0C`, `+0x00` of them, word 0's low 12 bits the run's
    // length (`replay_channel_record` `0x26CFD8`). The count is polled with
    // the tick and the last [`SAMPLES`] runs read with the row
    // (`pad_runs0`, `pad_run{j}_{w}`, newest first); the replay's state,
    // tick and hold (the GameModule's `+0x28`: `+0x00`, `+0x3C8`, `+0x610`)
    // say whether it recorded.
    let channel = word(&mut p, machine + 0xdf8)?;
    let channel = (channel != 0 && channel < 0x0200_0000).then_some(channel);
    let runs_at = match channel {
        Some(c) => word(&mut p, c + 0x0c)?,
        None => 0,
    };
    let replay = word(&mut p, module + 0x28)?;
    if replay != 0 && replay < 0x0200_0000 {
        for (name, off) in [("replay_state0", 0x00), ("replay_tick0", 0x3c8), ("replay_held0", 0x610)] {
            more.push((replay + off, true));
            names.push(name.into());
        }
    }
    let pad_words = if channel.is_some() { 1 + 2 * SAMPLES as usize } else { 0 };
    let near_names: Vec<String> = nears.iter().flat_map(|(prefix, _)| NEAR_KINDS.iter().map(move |n| format!("{prefix}{n}0"))).collect();
    let nears: Vec<u32> = nears.into_iter().map(|(_, n)| n).collect();
    eprintln!("{others} other riders, {} words a row", addrs.len() + 3 * 24 + more.len() + heads.len() * DEPTH * 21 + 2 + pad_words);
    let mut f = std::io::BufWriter::new(std::fs::File::create(out)?);
    write!(f, "tick,torn,slot")?;
    for k in 0..24 {
        write!(f, ",pad{k},pressed{k},released{k},held{k}")?;
    }
    for &(name, _, n, _) in &RIDER {
        for w in 0..n {
            write!(f, ",{name}{w}")?;
        }
    }
    write!(f, ",mode,state,race,elapsed,countdown,rock,entered,left,hips0,hips1,hips2,board0,board1,board2")?;
    for w in 0..6 {
        write!(f, ",rand{w}")?;
    }
    for j in 0..SAMPLES {
        for k in 0..24 {
            write!(f, ",s{j}_{k}")?;
        }
    }
    for n in names.iter().chain(&layer_names).chain(&near_names) {
        write!(f, ",{n}")?;
    }
    if channel.is_some() {
        write!(f, ",pad_runs0")?;
        for j in 0..SAMPLES {
            write!(f, ",pad_run{j}_0,pad_run{j}_1")?;
        }
    }
    writeln!(f)?;
    let started = Instant::now();
    let mut last = u32::MAX;
    let mut rows = 0usize;
    let mut torn = 0usize;
    while started.elapsed().as_secs_f32() < seconds {
        let polled = match channel {
            Some(c) => p.read_words(&[poll[0], poll[1], c])?,
            None => p.read_words(&poll)?,
        };
        let (tick, slot) = (polled[0], polled[1]);
        let runs = polled.get(2).copied().unwrap_or(0);
        if tick == last {
            // Gently: PINE requests are served by the emulator, and polling
            // hard slows it down (the riders' tick then runs under 60 Hz).
            std::thread::sleep(Duration::from_micros(1500));
            continue;
        }
        let mut all = addrs.clone();
        for j in 0..SAMPLES {
            let s = (slot + 30 - j) % 30;
            all.extend((0..24).map(|k| cache + 400 * s + 4 + 4 * k));
        }
        all.extend(more.iter().map(|m| m.0));
        if let Some(c) = channel {
            // The runs' count again (a row whose count moved is torn), then
            // the newest runs (the buffer's start for one not there).
            all.push(c);
            for j in 0..SAMPLES {
                let at = if runs > j && runs <= 4096 { runs_at + 8 * (runs - 1 - j) } else { runs_at };
                all.extend([at, at + 4]);
            }
        }
        all.extend(&heads);
        all.extend(poll);
        let v = p.read_words(&all)?;
        let mut is_torn = v[v.len() - 2] != tick || v[v.len() - 1] != slot;
        let pads = v.len() - 2 - heads.len() - pad_words;
        let pads = &v[pads..pads + pad_words];
        is_torn |= pads.first().is_some_and(|&n| n != runs);
        // Each layer's newest instance and those before it (`+0xC8`).
        let mut at: Vec<u32> = v[v.len() - 2 - heads.len()..v.len() - 2].to_vec();
        let mut depths = Vec::new();
        for _ in 0..DEPTH {
            let (words, next) = instances(&mut p, &at, poll, (tick, slot), &mut is_torn)?;
            depths.push(words);
            at = next;
        }
        let kinds = near_kinds(&mut p, &nears, poll, (tick, slot), &mut is_torn)?;
        torn += usize::from(is_torn);
        write!(f, "{tick},{},{slot}", u8::from(is_torn))?;
        let mut i = 0;
        for _ in 0..24 {
            write!(f, ",{},{},{},{}", f32::from_bits(v[i]), v[i + 1], v[i + 2], v[i + 3])?;
            i += 4;
        }
        for &(_, _, n, int) in &RIDER {
            for _ in 0..n {
                if int {
                    write!(f, ",{}", v[i])?;
                } else {
                    write!(f, ",{}", f32::from_bits(v[i]))?;
                }
                i += 1;
            }
        }
        write!(f, ",{},{},{},{},{},{},{},{}", v[i], v[i + 1], v[i + 2], v[i + 3], v[i + 4] as i32, f32::from_bits(v[i + 5]), v[i + 6] as i32, v[i + 7] as i32)?;
        i += 8;
        for _ in 0..6 {
            write!(f, ",{}", f32::from_bits(v[i]))?;
            i += 1;
        }
        for _ in 0..6 {
            write!(f, ",{}", v[i])?;
            i += 1;
        }
        for _ in 0..SAMPLES * 24 {
            write!(f, ",{}", f32::from_bits(v[i]))?;
            i += 1;
        }
        for &(_, int) in &more {
            if int {
                write!(f, ",{}", v[i] as i32)?;
            } else {
                write!(f, ",{}", f32::from_bits(v[i]))?;
            }
            i += 1;
        }
        for l in 0..heads.len() {
            for words in depths.iter().map(|d| &d[l]) {
                let mut j = 0;
                for &(_, int, n) in &INSTANCE {
                    for _ in 0..n {
                        match words {
                            Some(w) if int => write!(f, ",{}", w[j] as i32)?,
                            Some(w) => write!(f, ",{}", f32::from_bits(w[j]))?,
                            None => write!(f, ",")?,
                        }
                        j += 1;
                    }
                }
            }
        }
        for k in &kinds {
            write!(f, ",{k}")?;
        }
        if let Some((&n, entries)) = pads.split_first() {
            write!(f, ",{n}")?;
            for (j, e) in entries.chunks(2).enumerate() {
                if (j as u32) < n && n <= 4096 {
                    write!(f, ",{},{}", e[0], e[1])?;
                } else {
                    write!(f, ",,")?;
                }
            }
        }
        writeln!(f)?;
        rows += 1;
        if last != u32::MAX && tick > last + SAMPLES {
            eprintln!("{} steps passed unread after {last}: their pads are lost", tick - last - 1);
        }
        last = tick;
    }
    f.flush()?;
    println!("{rows} ticks in {:.1?}, {torn} torn", started.elapsed());
    Ok(())
}
