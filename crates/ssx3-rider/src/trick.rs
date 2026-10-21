//! Tricks on top of the board: spins, flips and grabs in the air, scored at
//! the landing, filling the adrenaline meter that boost drains. PLAN.md §4,
//! Phase 4 step 3.
//!
//! The rules are the game's (`docs/code/tricks.md`). The controls come from
//! its control map: hold jump to crouch, and a D-pad direction held with it
//! prewinds a spin (left/right), a flip (up front, down back) or both. In the
//! air the D-pad spins by half turns and flips by whole ones and the stick
//! adjusts ([`crate::air`]); the shoulder buttons grab, alone or together,
//! and Square tweaks the grab or, with a full meter, starts its Uber. A grab
//! follows its anim (`grab_state`, `0x1352A8`): the trick starts when the
//! hands reach the board, holds while the buttons do, and the rider lets go
//! along the rest of the anim. Landing before a grab has been let go far
//! enough, upside down, or pitched too far from a whole flip, crashes, as
//! does a hard hit on a wall ([`crate::crash`]). The scoring: the grabs'
//! points and rates, the rotation counted as it turns, the milestones, the
//! meter gaining the jump's points / 10,000, the repeat penalty, the combos
//! and the trick levels.

use std::f32::consts::{FRAC_PI_2, PI, TAU};


use crate::air::{self, AirControls, AirPlay, Prewind, Rotation};
use crate::anim::Layer1;
use crate::board::{Board, Events, Input, PuffAsk};
use crate::crash::{self, Axes, Grabbing};
use crate::press::{self, Press};
use crate::rules::{RiderRules, drain, gain};
use crate::reaction::{self, Pending};
use crate::trick_name::{Descriptor, Jump};

/// What a peak challenge's handler shows as the run passes a station
/// (`gamemode_checkpoint`, the handler's `+0x34`): the time against the
/// split (message 0x2A, `trick_split_time` `0x1195A8`), or the score
/// against it (0x2B, `trick_split_points` `0x1195D8`), each for 5 s on
/// the first rider's trick object ([`Tricks::split`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Split {
    /// Whole seconds over the split (negative: under it).
    Time(i32),
    /// Points over the split (negative: short of it).
    Points(i32),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TrickTuning {
    /// Meter boost uses per second.
    pub boost_drain: f32,
    /// Meter lost per second all the time (`rider_meter_tick`, drain mode 1).
    pub meter_decay: f32,
    /// Leak Adrenaline's (drain mode 2, `0x49B128`).
    pub meter_leak: f32,
}

impl Default for TrickTuning {
    /// The game's rates.
    fn default() -> Self {
        TrickTuning {
            // `rider_boost`: 0.0015068 of the meter per 60 Hz step.
            boost_drain: 0.090408,
            meter_decay: 0.005,
            meter_leak: 0.023_986_11,
        }
    }
}

/// The game's trick table (`0x530000`): (points when the trick starts,
/// points per second while it's held), by trick id: 3–17 the grabs, 19–33
/// the same grabs tweaked, 35–70 the Ubers.
const TRICKS: [(u32, u32); 81] = {
    let mut t = [(0, 0); 81];
    let grabs = [200, 200, 200, 200, 250, 250, 250, 300, 300, 300, 300, 350, 300, 300, 300];
    let mut i = 0;
    while i < 15 {
        t[3 + i] = (grabs[i], 400);
        t[19 + i] = (200, 500);
        i += 1;
    }
    let mut u = 35;
    while u < 71 {
        // In pairs: level-1, level-2 and level-3 Ubers.
        t[u] = ([1000, 2000, 2500][(u - 35) / 2 % 3], 3000);
        u += 1;
    }
    // Nosegrab's and Tailgrab's last five each.
    while u < 81 {
        t[u] = (3000, 4000);
        u += 1;
    }
    t
};

/// The tricks' names (`0x43CD60`), by id.
pub(crate) const NAMES: [&str; 81] = [
    "", "Combo Grab", "", "Indy", "Method", "Mute", "Stalefish", "Nosegrab", "Tailgrab", "Stiffy", "Chicken Salad", "Lein", "Melancholy", "Seatbelt", "Shifty",
    "Spaghetti", "Stalemasky", "Swiss Cheese", "", "SINFUL Indy", "Method MADNESS", "MUTATION", "FILET O'Stalefish", "NOSEBLEED", "Tail WAG", "IFFY Stiffy",
    "RUBBER Chicken Salad", "MEAN Lein", "GLEEFUL Melancholy", "BUCKLED Seatbelt", "NIFTY Shifty", "MEATBALLED Spaghetti", "FRESH Stalemasky", "RIPE Swiss Cheese",
    "", "Springer", "Tricky Flicky", "G-Money", "Superman", "Smithereen", "Torpedo", "Extended Play", "Can Opener", "Mattrickulater", "Karolicker", "Judo",
    "dnL BOOST", "Reach Around", "Mahogany", "jib O", "Indian", "Hand in Hand", "Kort Martial", "Clean Sweep", "Counter Point", "Bar Hop", "SSXorcist",
    "dnL FlipIt", "Katana", "Amazing Spenco", "Jay Tear", "Morgan Grinder", "Slinger", "Svelton", "Lukeloo", "Big Unit", "Kickin A", "Madonna", "Vacation",
    "Footloose", "Trickitello", "Acrobat", "Superman Barspin", "Capo", "Banger", "Pommel Me", "Walking the Dog", "Sugar Rush", "LaLaLa Lock Step",
    "Pirouette Grind", "Guillotine",
];

/// The grab for a shoulder-button combination ([`L1`] … [`R2`] bits): the
/// game's control map (`DATA/CONFIG/INPUT.MAP`, Trick1–Trick15) orders them
/// L1, L2, R1, R2, L1+L2, L1+R1, L1+R2, L2+R1, L2+R2, R1+R2, L1+L2+R1,
/// L1+L2+R2, L1+R1+R2, L2+R1+R2, all four.
fn grab_index(buttons: u8) -> Option<usize> {
    const ORDER: [u8; 15] = [1, 2, 4, 8, 3, 5, 9, 6, 10, 12, 7, 11, 13, 14, 15];
    ORDER.iter().position(|&b| b == buttons & 15)
}

/// Landed backwards (`rider_switch_if_backwards`, `0x114CC0`): no brake,
/// and the velocity along the board's forward −111.1 cm/s or less.
fn landed_backwards(board: &Board) -> bool {
    board.smooth.brake.value == 0.0 && board.vel.dot(board.heading) <= -111.111115
}

/// Each grab's trick id (`0x45AADC`, 20 bytes per grab): L1 Method, L2 Mute,
/// R1 Stalefish, R2 Indy, … all four Shifty. Tweaked, the id is 16 more.
const GRAB_TRICKS: [usize; 15] = [4, 5, 6, 3, 7, 12, 9, 11, 17, 8, 16, 13, 10, 15, 14];

/// An Uber: its trick id, its anim and its layer-1 overlay (clip, frames).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Uber {
    trick: usize,
    clip: GrabClip,
    overlay: (usize, u16),
}

const fn uber(trick: usize, clip: GrabClip, overlay: (usize, u16)) -> Uber {
    Uber { trick, clip, overlay }
}

/// The Uber lists (grab record +0xC count, +0x10 pointer; 8 bytes each:
/// anim, layer-1 anim, trick id), for Method, Mute, Stalefish, Indy,
/// Nosegrab and Tailgrab; the anims resolved through the tables in RAM.
const UBERS: [&[Uber]; 6] = [
    &[uber(47, clip(231, 50, [10, 20, 38, 28]), (281, 30)), uber(48, clip(234, 45, [10, 20, 33, 25]), (284, 30)), uber(49, clip(232, 69, [4, 38, 56, 50]), (282, 30)), uber(50, clip(235, 61, [13, 26, 50, 43]), (285, 34)), uber(51, clip(233, 81, [12, 32, 65, 55]), (283, 30)), uber(52, clip(236, 91, [5, 29, 73, 52]), (286, 30))],
    &[uber(53, clip(237, 51, [5, 21, 35, 29]), (287, 31)), uber(54, clip(240, 50, [10, 22, 40, 28]), (290, 40)), uber(55, clip(238, 67, [10, 33, 58, 45]), (288, 30)), uber(56, clip(241, 61, [4, 27, 49, 47]), (291, 33)), uber(57, clip(239, 65, [5, 33, 53, 49]), (289, 31)), uber(58, clip(242, 89, [5, 40, 66, 65]), (292, 25))],
    &[uber(35, clip(243, 50, [5, 20, 46, 48]), (293, 31)), uber(36, clip(246, 51, [8, 26, 38, 32]), (296, 31)), uber(37, clip(244, 80, [10, 33, 60, 55]), (294, 30)), uber(38, clip(247, 61, [2, 27, 51, 44]), (297, 39)), uber(39, clip(245, 70, [0, 45, 55, 50]), (295, 31)), uber(40, clip(248, 81, [5, 42, 72, 63]), (298, 9))],
    &[uber(41, clip(225, 48, [4, 21, 34, 27]), (275, 31)), uber(42, clip(228, 41, [3, 18, 37, 28]), (278, 35)), uber(43, clip(226, 56, [0, 30, 45, 37]), (276, 31)), uber(44, clip(229, 61, [8, 29, 45, 40]), (279, 25)), uber(45, clip(227, 89, [1, 39, 72, 60]), (277, 33)), uber(46, clip(230, 88, [1, 52, 73, 65]), (280, 36))],
    &[
        uber(65, clip(249, 61, [10, 23, 47, 35]), (299, 30)), uber(66, clip(252, 50, [10, 22, 42, 27]), (302, 38)), uber(67, clip(250, 51, [6, 18, 40, 35]), (300, 39)), uber(68, clip(253, 73, [0, 42, 69, 63]), (303, 35)), uber(69, clip(251, 66, [1, 33, 52, 48]), (301, 14)),
        uber(70, clip(254, 91, [10, 52, 83, 63]), (304, 34)), uber(71, clip(266, 104, [5, 62, 83, 65]), (316, 10)), uber(72, clip(267, 106, [15, 55, 92, 80]), (317, 30)), uber(73, clip(268, 91, [6, 50, 84, 60]), (318, 32)), uber(74, clip(269, 111, [5, 74, 100, 100]), (319, 24)),
        uber(75, clip(270, 106, [0, 86, 100, 100]), (320, 31)),
    ],
    &[
        uber(59, clip(255, 37, [5, 6, 32, 33]), (305, 31)), uber(60, clip(258, 41, [6, 8, 36, 38]), (308, 21)), uber(61, clip(256, 51, [5, 29, 38, 35]), (306, 31)), uber(62, clip(259, 68, [2, 34, 60, 47]), (309, 35)), uber(63, clip(257, 106, [13, 49, 95, 80]), (307, 15)),
        uber(64, clip(260, 87, [0, 58, 74, 70]), (310, 35)), uber(76, clip(261, 92, [5, 63, 73, 76]), (311, 28)), uber(77, clip(262, 90, [5, 50, 85, 65]), (312, 19)), uber(78, clip(263, 101, [15, 45, 62, 90]), (313, 12)), uber(79, clip(264, 101, [4, 25, 75, 65]), (314, 12)),
        uber(80, clip(265, 93, [7, 44, 86, 55]), (315, 33)),
    ],
];

/// Which Uber of each list a character does (`grab_uber_index`, `0x14FF18`:
/// the table at `0x5308C0`, 0x1FE bytes a character, 6 a grab): (at trick
/// levels up to 4, above 4), by character (0 Moby, 1 Kaori, 2 Allegra, 3 Mac,
/// 4 Zoe, 5 Griff, 6 Elise, 7 Nate, 8 Psymon, 9 Viggo) and by the six grabs
/// with Ubers.
const CHARACTER_UBERS: [[(u8, u8); 6]; 10] = [
    [(1, 3), (0, 2), (0, 2), (1, 2), (0, 7), (1, 3)],
    [(0, 2), (0, 2), (1, 3), (0, 3), (1, 2), (0, 9)],
    [(1, 3), (1, 3), (0, 2), (0, 2), (0, 8), (1, 3)],
    [(1, 2), (0, 3), (0, 3), (1, 2), (0, 2), (1, 6)],
    [(1, 3), (1, 2), (0, 2), (1, 2), (1, 10), (1, 3)],
    [(0, 2), (0, 3), (0, 2), (0, 2), (0, 3), (1, 7)],
    [(0, 2), (0, 2), (1, 3), (0, 3), (1, 2), (0, 8)],
    [(1, 3), (1, 2), (0, 2), (1, 3), (0, 9), (0, 2)],
    [(1, 3), (1, 2), (0, 3), (1, 2), (0, 3), (0, 10)],
    [(0, 2), (1, 3), (0, 3), (1, 3), (1, 6), (1, 2)],
];

/// A grab's Uber for a character at a trick level, if it has any.
fn uber_of(grab: usize, character: usize, level: u8) -> Option<Uber> {
    let list = [0, 1, 2, 3, 4, 9].iter().position(|&g| g == grab)?;
    let (low, high) = CHARACTER_UBERS.get(character).unwrap_or(&CHARACTER_UBERS[0])[list];
    UBERS[list].get(usize::from(if level > 4 { high } else { low })).copied()
}

/// The grabs' layer-1 overlays, all 30 frames (record +2 and +8, anims
/// 86–91 and 107–112): the held grab's loop and the held tweak's, for
/// Method, Mute, Stalefish, Indy, Nosegrab and Tailgrab.
fn overlays(grab: usize) -> Option<(usize, usize)> {
    match grab {
        0 => Some((178, 199)),
        1 => Some((179, 200)),
        2 => Some((180, 201)),
        3 => Some((177, 198)),
        4 => Some((181, 202)),
        9 => Some((182, 203)),
        _ => None,
    }
}

/// A grab anim's clip in `basic.afl`, its frame count, and its first four
/// markers (frames; `anim_start_clip` reads them from the clip's record,
/// and passing one sets its bit): the hands reach the board, the pose to
/// hold, safe to land again, done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GrabClip {
    pub clip: usize,
    frames: u16,
    markers: [u16; 4],
}

const fn clip(clip: usize, frames: u16, markers: [u16; 4]) -> GrabClip {
    GrabClip { clip, frames, markers }
}

/// Each grab's start anim (record +0, anims 71–85), and its tweak (+6,
/// anims 92–106), by grab index; resolved through the anim → clip tables in RAM.
const START_CLIPS: [GrabClip; 15] = [
    clip(166, 29, [7, 14, 20, 21]),
    clip(167, 29, [6, 14, 20, 21]),
    clip(172, 29, [7, 14, 20, 20]),
    clip(163, 29, [7, 14, 22, 20]),
    clip(168, 32, [7, 15, 21, 21]),
    clip(165, 29, [7, 15, 21, 21]),
    clip(174, 29, [6, 15, 21, 21]),
    clip(164, 29, [7, 15, 21, 21]),
    clip(175, 29, [7, 15, 21, 21]),
    clip(176, 29, [7, 14, 22, 20]),
    clip(173, 29, [6, 15, 21, 21]),
    clip(169, 29, [7, 14, 20, 21]),
    clip(162, 29, [8, 14, 20, 21]),
    clip(171, 29, [7, 15, 21, 21]),
    clip(170, 29, [7, 16, 20, 21]),
];
const TWEAK_CLIPS: [GrabClip; 15] = [
    clip(187, 27, [6, 12, 19, 18]),
    clip(188, 26, [7, 11, 19, 18]),
    clip(193, 27, [6, 14, 22, 20]),
    clip(184, 25, [6, 13, 19, 19]),
    clip(189, 27, [4, 13, 20, 20]),
    clip(186, 24, [7, 11, 17, 16]),
    clip(195, 27, [6, 14, 21, 20]),
    clip(185, 26, [6, 13, 19, 18]),
    clip(196, 27, [7, 15, 21, 21]),
    clip(197, 25, [5, 12, 19, 18]),
    clip(194, 27, [7, 15, 20, 21]),
    clip(190, 27, [7, 13, 19, 19]),
    clip(183, 26, [6, 13, 19, 19]),
    clip(192, 27, [6, 14, 20, 20]),
    clip(191, 26, [7, 12, 17, 17]),
];

/// The buttons for a grab index (Trick1–Trick15, [`grab_index`]'s order).
pub fn grab_buttons(grab: usize) -> u8 {
    const ORDER: [u8; 15] = [1, 2, 4, 8, 3, 5, 9, 6, 10, 12, 7, 11, 13, 14, 15];
    ORDER.get(grab).copied().unwrap_or(0)
}

/// For the AI (`ai_choose_grab`): markers 1's and 2's times (s, at the grab
/// rate) of a grab's start anim, its tweak, or this character's Uber at
/// this trick level, if it has one.
pub fn grab_markers(grab: usize, kind: GrabKind, character: usize, level: u8, rate: f32) -> Option<(f32, f32)> {
    let c = match kind {
        GrabKind::Start => *START_CLIPS.get(grab)?,
        GrabKind::Tweak => *TWEAK_CLIPS.get(grab)?,
        GrabKind::Uber => uber_of(grab, character, level)?.clip,
    };
    Some((f32::from(c.markers[1]) / 30.0 / rate, f32::from(c.markers[2]) / 30.0 / rate))
}

/// A grab anim's playback rate (`rider_trick_anim_rate`, `0x120038`): the
/// rider's tricks stat (`0x149690`) × 0.29988325 (`gp−0x7960`) + 1, by
/// `mul.s` and `add.s`.
pub fn grab_rate(stats: &crate::stats::Stats) -> f32 {
    crate::fpu::fadd(crate::fpu::mul(stats.tricks(), 0.299_883_25), 1.0)
}

/// How long the air state's exit, a stall's start and an Uber grind's
/// start take to stop layer 1 (`anim_layer_stop`: gp−0x73A0, gp−0x7568,
/// gp−0x72DC, all 0.33 s).
pub const AIR_EXIT_STOP: f32 = 0.33;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GrabKind {
    Start,
    Tweak,
    Uber,
}

/// A grab anim playing on the rider's top layer (categories 0x12–0x14).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GrabAnim {
    pub grab: usize,
    pub kind: GrabKind,
    pub clip: GrabClip,
    /// Seconds into the clip.
    pub time: f32,
    rate: f32,
    /// The markers passed, as bits.
    passed: u8,
}

impl GrabAnim {
    fn new(grab: usize, kind: GrabKind, clip: GrabClip, rate: f32) -> Self {
        GrabAnim { grab, kind, clip, time: 0.0, rate, passed: 0 }
    }

    fn passed(&self, marker: usize) -> bool {
        self.passed & 1 << marker != 0
    }

    /// Played out (forward) to its end, where its end behaviour (5)
    /// crossfades to the air idle.
    /// Its clip's length: the frames less one × 1/30 (`mul.s` by
    /// 0.033333335, as the track instance's `+0x10`).
    fn length(&self) -> f32 {
        crate::fpu::mul(f32::from(self.clip.frames - 1), crate::anim::FRAME_TIME)
    }

    fn played_out(&self) -> bool {
        self.rate > 0.0 && self.time >= self.length()
    }

    /// Its instance's rate (`+0x90`: the grab rate set after its start, 0
    /// while it holds its pose), which it fades out at too.
    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// Revived by its start (`anim_start_clip`): the old instance's time
    /// at `t`, and of the markers only those exactly there (`anim_track_advance`
    /// fires them for a time set, `0x313660`); the rest as it passes them.
    pub(crate) fn revived_at(&mut self, t: f32) {
        self.time = t;
        self.passed = 0;
        for (i, &m) in self.clip.markers.iter().enumerate() {
            if f32::from(m) / 30.0 == t {
                self.passed |= 1 << i;
            }
        }
    }

    /// Plays on by `dt`, held at the ends (a clip's length is its frame
    /// count less one, over 30).
    fn advance(&mut self, dt: f32) {
        let length = self.length();
        // As `anim_track_advance` sums it, in the EE's arithmetic.
        let (from, to) = (self.time, crate::fpu::add(self.time, crate::fpu::mul(self.rate, dt)).clamp(0.0, length));
        for (i, &m) in self.clip.markers.iter().enumerate() {
            let at = f32::from(m) / 30.0;
            if from < at && at <= to || to <= at && at < from {
                self.passed |= 1 << i;
            }
        }
        self.time = to;
    }

    /// Landing now is a crash (`air_touchdown`): a grab between reaching the
    /// board and safe again, a tweak or an Uber before safe.
    fn crashes(&self) -> bool {
        match self.kind {
            GrabKind::Start => self.passed(0) && !self.passed(2),
            GrabKind::Tweak | GrabKind::Uber => !self.passed(2),
        }
    }
}

/// A message for the HUD's queue (`trick_message`, `0x117B88`: the slots on
/// the trick object, `docs/code/ui.md`, *The trick messages*), or one taken
/// off (`0x1179E0`), or a call to the sound object. Posted in a step;
/// whoever draws the HUD or plays the sounds drains them.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Post {
    /// An id with its duration (s) and its two values (the slot's `+0x14`
    /// and `+0x0C`).
    Show { id: u8, duration: f32, points: i32, value: i32 },
    /// An id's own slot held (`trickmsg_hold`, `0x1171A8`: no duration) at
    /// progress `p`; `points: None` keeps the points it shows (0 when not
    /// showing), as `trick_combo_add` does.
    Hold { id: u8, p: f32, points: Option<i32>, value: i32 },
    Clear(u8),
    /// The trick's name (`trick_name_message`, `0x118FF8`: message 0 for
    /// 3 s, its text the name spelled, its value whether a repeat).
    Name { name: String, repeat: bool },
    /// A call to the sound object ([`TrickSound`]).
    Sound(TrickSound),
}

/// The trick object's calls to the sound object (each plays for a local
/// human rider only: `docs/code/sound.md`, *More one-shots*).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TrickSound {
    /// `sound_trick_sequence_end` (`0x29B158`, from `trick_sequence_end`
    /// for a scored jump that landed Ubers): the jump's Ubers (`trick+0x54`)
    /// and those landed before it (`trick+0x114`).
    Ubers { jump: u32, before: u32 },
    /// `sound_trick_piece_end` (`0x29B508`): a named combination posted
    /// (`trick_piece_end`, `trick_sequence_end`).
    NamedCombo,
    /// `sound_rail_uber` (`0x299898`, from `rail_uber_check`): a new trick
    /// button on a rail without the trick level's timer.
    RailRefused,
    /// `meter_pitch_reset` (`0x29A830`, from `rider_meter_add`): the meter
    /// gained or lost, so the next tenth's sound starts at 0x1000 again.
    MeterChanged,
    /// `sound_rider_effect` (`0x29CC00`) of a pickup: kind 2 a multiplier
    /// (its amount the multiplier), kind 3 points.
    Effect { kind: u8, amount: f32 },
    /// `sound_landing` (`0x2945F8`, from `rider_land_tricks`): a clean
    /// landing's meter gain (what `trick_land` returns), by which the
    /// crowd cheers (`ssx3_audio::crowd`).
    Landed(f32),
    /// `crowd_crash_reaction` (`0x295F18`, from `rider_crash`): the crash's
    /// severity, `trick_crash`'s return: −0.25 when the sequence had points,
    /// else 0.
    Crashed(f32),
    /// `arcade_checkpoint_line` with 1 (`0x2A3A10`, from `trick_checkpoint`
    /// for a local human): the announcer's checkpoint line.
    Checkpoint,
}

/// The message ids posted here (`docs/code/ui.md`, *Trick messages drawn*).
pub mod msg {
    /// The sequence's multiplier, held (`trick_multiplier`).
    pub const MULTIPLIER: u8 = 4;
    /// The milestones: big air, long rail, long press, long plant, long grab.
    pub const BIG_AIR: u8 = 0x1C;
    pub const LONG_RAIL: u8 = 0x1D;
    pub const LONG_PRESS: u8 = 0x1E;
    pub const LONG_PLANT: u8 = 0x1F;
    pub const LONG_GRAB: u8 = 0x20;
    pub const RECOVERED: u8 = 0x21;
    /// A landed jump's points (0x24 when the trick was a repeat).
    pub const LANDED: u8 = 0x23;
    pub const LANDED_REPEAT: u8 = 0x24;
    /// The sequence's points, the combo's pot and the bonuses, banked.
    pub const BANKED: u8 = 0x25;
    pub const COMBO: u8 = 0x26;
    pub const BANKED_COMBO: u8 = 0x27;
    pub const BANKED_BONUS: u8 = 0x28;
    pub const NAMED_COMBO: u8 = 0x32;
    /// The points' pop.
    pub const POP: u8 = 0x18;
    /// The combo under way (held while it lasts).
    pub const COMBO_RUN: u8 = 3;
    /// A timed checkpoint passed (`trick_checkpoint`, `0x1194C0`).
    pub const CHECKPOINT: u8 = 0x29;
    /// Another rider punched into a crash (`0x119400`, the puncher's).
    pub const KNOCKDOWN: u8 = 0x2C;
    /// Knocked into a crash by another rider (`trick_crash` with the
    /// knocker, 1.5 s; drawn as nothing).
    pub const KNOCKED: u8 = 0x2D;
    /// "Wrong Way!" (`0x11A088`): sent back to the path off the course
    /// (`rider_reset_to_path` kinds 1 and 4), shown as `Off Limits`.
    pub const WRONG_WAY: u8 = 0x33;
    /// A collectable's money, "Collect +%s" (`trick_reward` kind 3).
    pub const COLLECT: u8 = 0x31;
}

/// What `trick_hud_tick` (`0x117FE0`) reads of the air state for the HUD's
/// modifier message (0xE), as the air state's step left it: whether the
/// rotation has turned (`air_rotation_dir`), whether the D-pad is held
/// (`air_dpad_dir`), and the modifier they make ([`modifier`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AirHud {
    pub turning: bool,
    pub dpad: bool,
    #[serde(deserialize_with = "ssx3_formats::wire::opt_static_str_u32")]
    pub modifier: Option<(&'static str, u32)>,
}

/// The first Uber's trick id (`trick_start`, `trick_end`: ids from 0x23).
const FIRST_UBER: usize = 0x23;

/// `trick_rating` (`0x119310`): the points' rating word (under 1,000 0,
/// 2,500 1, 4,000 2, 7,500 3, 11,500 4, else 5).
fn rating(points: u32) -> i32 {
    [1000, 2500, 4000, 7500, 11500].iter().take_while(|&&t| points >= t).count() as i32
}

/// Milestones (`0x119210`): (threshold, bonus points).
const AIR_MILESTONES: [(f32, u32); 3] = [(6.0, 5000), (8.0, 5000), (10.0, 10000)];
const HOLD_MILESTONES: [(f32, u32); 3] = [(3.0, 4000), (6.0, 2000), (9.0, 1000)];
/// Along a rail (cm).
const RAIL_MILESTONES: [(f32, u32); 11] = [
    (10000.0, 1000), (12000.0, 3000), (14000.0, 5000), (16000.0, 7000), (18000.0, 9000), (20000.0, 12000), (22000.0, 16000), (24000.0, 20000), (26000.0, 30000),
    (28000.0, 40000), (30000.0, 50000),
];

/// The next milestone from `next`, if `value` has passed it, as bonus
/// points, with its message (`trick_milestone`, `0x119210`: one a call;
/// those showing taken off, this one's `id` for 1.5 s with its bonus × the
/// points scale, rounded, and threshold).
fn milestones(value: f32, table: &[(f32, u32)], next: &mut usize, posts: &mut Vec<Post>, id: u8, scale: f32) -> u32 {
    let Some(&(at, points)) = table.get(*next) else { return 0 };
    if value < at {
        return 0;
    }
    let points = (points as f32 * scale + 0.5) as u32;
    *next += 1;
    posts.extend((msg::BIG_AIR..=msg::LONG_GRAB).map(Post::Clear));
    posts.push(Post::Show { id, duration: 1.5, points: points as i32, value: at as i32 });
    points
}

/// The points scale a rider's rules give ([`Tricks::scale`]).
fn points_scale(rules: &RiderRules) -> f32 {
    if rules.half_points { 0.5 } else { 1.0 }
}

/// Points from the meter accumulator as the game rounds them (`0x117990`):
/// × 10,000, to the nearest point, down to a multiple of 10.
fn points_of(acc: f32) -> u32 {
    let p = (acc * 10_000.0 + 5.0).max(0.0) as u32;
    p - p % 10
}

/// The shoulder buttons, as bits of [`TrickInput::grabs`].
pub const L1: u8 = 1;
pub const L2: u8 = 2;
pub const R1: u8 = 4;
pub const R2: u8 = 8;

/// The trick controls for a step.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TrickInput {
    /// −1 to 1, the direction pad's left/right: spins (right is clockwise from
    /// above).
    pub spin: f32,
    /// −1 to 1, its up/down: up front-flips, down back-flips.
    pub flip: f32,
    /// The stick in the air (`AirAdjRotLR`, `AirAdjRotFB`), −1 to 1: adjusts
    /// the rotation.
    pub adjust: [f32; 2],
    /// The shoulder buttons held ([`L1`], [`L2`], [`R1`], [`R2`]).
    pub grabs: u8,
    /// Square: tweaks a grab, or with a full meter starts an Uber.
    pub tweak: bool,
    /// The right stick (`BoardPivot`, `BoardPress`), −1 to 1: presses the
    /// nose (up) or tail (down) and pivots ([`crate::press`]).
    pub press: [f32; 2],
    /// `OllieHeld` (R3): held then let go during a press, the ollie out.
    pub ollie: bool,
    /// `BoardPress` as the air state's pad word has it, −1, 0 or 1
    /// ([`air::press_field`], from the stick before its 6-bit field).
    pub air_press: i8,
    /// `AttackLeft` and `AttackRight` as `player_make_input` (`0x128534`)
    /// tests them for the riding state's pad bits 18 and 19 and the fall's
    /// 14 and 15 (`input_test` 5 and 6: `MAX(L1, L2)` and `MAX(R1, R2)` on
    /// the buttons' values, so a press counts on the tick its sample comes,
    /// before the button's debounced held state takes it), when the input
    /// map gives them; without one, the shoulder buttons held ([`grabs`]).
    ///
    /// [`grabs`]: TrickInput::grabs
    pub attack: Option<[bool; 2]>,
}

impl TrickInput {
    /// The attack buttons, left and right ([`TrickInput::attack`]).
    pub fn attack_buttons(&self) -> (bool, bool) {
        self.attack.map_or((self.grabs & (L1 | L2) != 0, self.grabs & (R1 | R2) != 0), |[l, r]| (l, r))
    }

    /// The analogue controls through the pad's fields
    /// ([`crate::board::pad_field`]); the air's press from the stick as it
    /// was.
    pub fn pad_fields(self) -> TrickInput {
        use crate::board::pad_field;
        let air_press = air::press_field(self.press[1]);
        TrickInput { spin: pad_field(self.spin), flip: pad_field(self.flip), adjust: self.adjust.map(pad_field), press: self.press.map(pad_field), air_press, ..self }
    }
}

/// How a landing went.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Landing {
    /// Points scored, and the trick's name.
    Clean(u32, String),
    Wipeout,
    /// A combo paid out: its bonus points and how many tricks it ran to.
    Combo(u32, u32),
}

/// What the run's statistics hold (the trick object's 0xAC bytes from
/// `+0xFC`, cleared at the race's start by `0x1175B8`; `score_submit`
/// copies them for a human at the finish, and FELoad's `100QPStat` shows
/// them, `feload_qpstat_object` `0x247478`). The fields the port keeps, by
/// their offset in the block (the trick object's less 0xFC).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RunStats {
    /// `+0x0C`: handplants scored (`trick_stall_end`'s `+0x80`).
    pub handplants: u32,
    /// `+0x14`: sequences scored (`trick_sequence_end` with points).
    pub sequences: u32,
    /// `+0x18`: Ubers scored (`trick+0x114`, each scored sequence's `+0x54`).
    pub uber_tricks: u32,
    /// `+0x20`: Uber grinds scored (`trick_uber_grind_end`'s `+0x74`).
    pub uber_grinds: u32,
    /// `+0x28`: crashes (`trick_crash` without a knocker).
    pub wipeouts: u32,
    /// `+0x2C`: riders punched into a crash (`trick_knockdown`, `0x119400`).
    pub knockdowns: u32,
    /// `+0x30`: crashes from another rider's knock (`trick_crash` with the
    /// knocking rider, `0x119B08`).
    pub knocked: u32,
    /// `+0x1C`: Ubers ended at a trick level of 6 or more (each scored
    /// sequence's `trick+0x58`, which `trick_end` counts).
    pub high_ubers: u32,
    /// `+0x48`: seconds tricks were held in scored sequences.
    pub grab_time: f32,
    /// `+0x50`–`+0x5C`: the longest of the scored sequences' air time
    /// (`trick+0x30`, s), trick held (`+0x48`, s), rail (`+0x24`, cm) and
    /// stall (`+0x78`, s), each kept as the larger (`trick_sequence_end`;
    /// `score_update_bests` reads three of them).
    pub longest_air: f32,
    pub longest_hold: f32,
    pub longest_rail: f32,
    pub longest_stall: f32,
    /// `+0x88`: the most tricks in a combo paid (`trick_combo_end`).
    pub best_combo: u32,
    /// `+0x00`, `+0x04`: the spins' and flips' degrees, each scored
    /// sequence's spin and flip total (`trick+0x34`, `+0x38`, rad) in
    /// degrees (× 57.295776, truncated) to the nearest 180, made positive
    /// and summed (`trick_sequence_end`).
    pub spin_degrees: i32,
    pub flip_degrees: i32,
    /// `+0x08`: tricks ended with ids below 0x13 (each scored sequence's
    /// `trick+0x4C`, which `trick_end` counts; 0x13–0x22 go to `+0x50`,
    /// which isn't summed).
    pub grabs: u32,
    /// `+0x38`: the tricks in the combos paid (`trick_combo_end`).
    pub combo_tricks: u32,
    /// `+0x70` + rating × 4: the scored sequences by their points' rating
    /// (`trick_rating` of the points so far, 0–5).
    pub by_rating: [u32; 6],
    /// `+0x8C`: the largest combo pot paid (`trick_combo_end`).
    pub largest_pot: u32,
    /// `+0x90`, `+0x94`: the best sequence's points so far and its
    /// descriptor (`+0x90` −1 for none, `0x1175B8`; taken when beaten).
    pub best_sequence: Option<(u32, Descriptor)>,
    /// `+0xA0` (the trick object's `+0x19C`): the bonus paid with each
    /// scored sequence (`trick_bonus_points`, `trick+0x1C`), summed
    /// (`trick_sequence_end`); the missions' `rider_predicate` kind 17.
    pub bonus_points: u32,
    /// `+0xA4` (the trick object's `+0x1A0`): the points lost to crashes,
    /// each crash's sequence points so far (`trick_crash` `0x119B08` adds
    /// `trick_sequence_bank`'s return).
    pub crash_points: u32,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Tricks {
    /// This tick's jump already entered the air state in the state step
    /// ([`Tricks::state_takeoff`]).
    pub took_off: bool,
    /// The drawn rider's rotation about the board's up axis from the travel
    /// direction (rad, clockwise from above negative), and about its side
    /// axis (positive a front flip, nose down): the air state's
    /// [`Rotation::drawn`].
    pub spin: f32,
    pub flip: f32,
    /// The crouch's prewind, and the rotation in the air.
    pub prewind: Prewind,
    pub rotation: Rotation,
    /// The grab state machine (`0x1352A8`): its phase (0–5), the grab held
    /// (its index), and the grab anim on the rider's top layer; once one has
    /// played it holds its last frame there for the rest of the jump.
    phase: u8,
    grab: Option<usize>,
    pub anim: Option<GrabAnim>,
    /// Whether a grab's anim was current when the grab state machine had
    /// run this step (`grab_state`'s answer: layer 2 in categories
    /// 0x12–0x14, before the anims move on), which the wall turn reads.
    grab_layer: bool,
    /// What this step did to the rider's layer 1 (a grab's overlay started,
    /// the layer stopped), in order, for the race to hand its anims
    /// ([`crate::anim::Clips::layer1`]).
    pub layer1: Vec<Layer1>,
    /// Layer 2 stopped this step (`anim_layer_stop`: the tweak's), for
    /// the race to hand the rider's anims ([`crate::anim::Clips::stop`]).
    pub layer2_stop: Option<f32>,
    /// In the air state, as its last step ([`Tricks::air_step`]) left it:
    /// once the rider is out of it at a step's end (however it left, a
    /// resync's teleport included), its exit (`state_air_exit`) stops
    /// layer 1.
    air_state: bool,
    /// The air state's anim on the top layer when no grab's is there: the
    /// takeoff, a spin's start, loop and finish, a tilt, the landing
    /// ([`Rotation::choose`]).
    pub air_anim: Option<AirPlay>,
    /// A grab's start anim let go before its marker 0 this step
    /// (`grab_state`: its instance's rate `+0x90` set to −1), for the
    /// anim pick to play it backwards as the air idle fades it out.
    pub grab_let_go: bool,
    /// A grab's anim reached its pose this step (`grab_state` at marker 1:
    /// its instance's rate `+0x90` set to 0), for the anim pick to hold the
    /// instance there, even if a tweak starts over it this step.
    #[serde(default)]
    pub grab_held: bool,
    /// The landing the touchdown made in the post-step ([`Tricks::touchdown`]),
    /// or the crash a surface or a wall started there, for this step to take.
    touched_down: Option<Landing>,
    /// The post-step's checks ran this tick ([`Tricks::touchdown`]).
    post_checked: bool,
    /// This tick's state step landed the jump on to a rail
    /// ([`Tricks::catch_landing`]): the touchdown doesn't land it again.
    caught_landed: bool,
    /// The air state was entered in this tick's state step (off a rail with
    /// `RailSpin` held): its first step is the next tick's.
    air_entered: bool,
    /// The trick being held (its id), and for how long (s): from its start,
    /// on through a tweak, to its end (`trick+0x40`).
    pub held: Option<usize>,
    held_for: Option<f32>,
    /// Every trick held this jump, by id (bits); the first three grabs ended
    /// (`trick+0x60`, `0x119068`: the same one again in a row counts once);
    /// the Ubers ended.
    used: u128,
    grabs: Vec<usize>,
    ubers: u8,
    /// Of those, the ones ended at a trick level of 6 or more
    /// (`trick+0x58`), and the longest trick held this sequence
    /// (`trick+0x48`): `trick_end`'s, for the run's statistics.
    high_ubers: u8,
    longest_hold: f32,
    /// The tricks ended this sequence with ids below 0x13 (`trick+0x4C`,
    /// `trick_end`).
    grab_ends: u8,
    /// The Ubers landed so far (`trick+0x114`, each scored jump's added).
    ubers_total: u32,
    /// The run's other statistics (`trick+0xFC`…, [`RunStats`]), and the
    /// tricks' held time this sequence (`trick+0x44`, `trick_end` adding
    /// each one's `+0x40`), which a scored sequence adds to them.
    stats: RunStats,
    held_total: f32,
    /// The trick button last seen by `rail_uber_check` (its `+0x04`).
    rail_button: Option<usize>,
    /// The sequence's multiplier from pickups (`trick+0x18`, 1 at each
    /// sequence's reset `0x117838`: held here as 0 for 1).
    multiplier: f32,
    /// Riding switch when the jump (or its late rotation) started, and a
    /// late rotation (`trick+0x00`, `+0x08`).
    switched: bool,
    late: bool,
    /// The combo (`trick+0x9C`, `+0xA0`, `+0xA4`): tricks in it, its pot,
    /// and the seconds left on the ground to keep it going (negative: none).
    combo: (u32, u32),
    /// The HUD's messages posted since they were last drained ([`Post`]).
    pub posts: Vec<Post>,
    /// The tricks named since they were last drained (`trick_name_message`
    /// `0x118FF8` posts each to the world scripts, `wscript_post_trick`).
    pub named: Vec<Descriptor>,
    /// The air state as the HUD's feed reads it, set by its step (none
    /// outside it).
    pub air_hud: Option<AirHud>,
    combo_timer: f32,
    /// The game's trick accumulator (`trick+0x14`): the jump's points /
    /// 10,000, which the meter gains at a clean landing.
    pub acc: f32,
    /// The trick level (`Rider+0x2F4`, 0–10) and its timer (`+0x2F0`, s):
    /// Ubers can start while it runs.
    pub level: u8,
    pub level_timer: f32,
    /// Milestone bonus points this jump (`trick+0x84`), and the next of each.
    bonus: u32,
    /// The jump's other bonus (`trick+0x1C`), in 10,000s of points: the trick
    /// modifiers' ([`modifier`]) and a rail ridden upside down; added to the
    /// jump's or the rail's points at its end, undivided by its repeats.
    extra: f32,
    air_next: usize,
    hold_next: usize,
    air: f32,
    /// The rail being ground, as the tricks keep it (`docs/code/rails.md`).
    pub rail: Option<RailPiece>,
    /// The rail's piece as its leave took it, for a resync on the rail the
    /// tick after (`ssx3_race::replay`); nothing in the port reads it.
    rail_left: Option<RailPiece>,
    /// The jump left a rail ("Rail To").
    rail_to: bool,
    /// A board press under way, and its piece once it scores
    /// (`docs/code/presses.md`); the jump left one ("Nose/Tail Press To").
    pub press: Option<Press>,
    /// State 1 left for the finish, retaining its animation blend values.
    press_left: bool,
    pub press_piece: Option<PressPiece>,
    press_to: u8,
    /// An Uber grind under way (state 0xC).
    pub uber_grind: Option<UberGrind>,
    /// A stall planted (state 0xB): its kind (`trick+0x7C`), seconds on the
    /// spot (`trick+0x78`) with its next milestone and their bonus.
    pub stall: Option<StallPiece>,
    /// The last ten tricks landed, for the repeat penalty.
    history: std::collections::VecDeque<Descriptor>,
    /// The run's score (`trick+0x198`), an int as the game keeps it, its
    /// sums wrapping as `addu`'s do.
    pub score: i32,
    /// The base the run score follows (`trick+0x1C8`, [`Tricks::set_base`]).
    base: i32,
    /// The points of sequences cut short by a reset (`trick+0x1A4`,
    /// `trick_reset_to_path`): banked here, not in the score, and read
    /// nowhere found.
    pub reset_banked: u32,
    /// 0 to 1.
    pub meter: f32,
    pub last: Option<Landing>,
    /// A reaction asked for and not yet played ([`crate::reaction`]).
    pub reaction: Option<Pending>,
    /// The human player's tricks (`Rider+0x874`): only its landings react.
    pub player: bool,
    /// What the race's rules set in the rider (`crate::rules`): the drain
    /// mode, the meter's start and mask, the Uber flags; a race's without
    /// rules.
    pub rules: RiderRules,
    /// World Circuit's free ride (the kind byte `0x535610` 4 and the mode
    /// `0x535611` 0): a sequence, a combo and a script's points pay money
    /// (`trick_reward`) in place of their points' messages.
    pub free_ride_money: bool,
    /// The money `trick_reward` credited the rider's character since last
    /// drained (`msg_earnings_pass`, `reward_pay_rider`: the caller's),
    /// one entry a call; kinds 0–2 (the collectables' and the missions'
    /// callers pay their own).
    pub earned: Vec<i32>,
}

/// A rail as the tricks keep it: the grind stance it scores as
/// (`trick+0x20`), the distance along it (`trick+0x24`, cm) with its next
/// milestone and their bonus, the rail spins' total (rad, `trick+0x34`),
/// a rail spin's anim (0x31–0x36) and its time, and riding switch at the
/// catch (`trick+0x00`).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RailPiece {
    pub kind: u8,
    pub dist: f32,
    next: usize,
    bonus: u32,
    pub spin: f32,
    pub anim: Option<(u16, f32)>,
    switched: bool,
    /// The share of the distance already paid: an Uber grind ending on the
    /// rail pays the sequence, and the rail goes on with its distance
    /// (`trick_uber_grind_end` restores `+0x24`) but the accumulator from 0.
    paid: f32,
    /// The sequence the rail was in ended with a press's takeoff
    /// (`trick_takeoff_end` with the press on the rail): leaving the rail
    /// then pays nothing more.
    taken_off: bool,
}

impl RailPiece {
    /// What the rail has added to the accumulator (`trick+0x14`) since the
    /// sequence began: its distance at 5×10⁻⁵ a cm and its spins.
    fn acc(&self) -> f32 {
        (self.dist - self.paid) * RAIL_ACC + self.spin.abs() * SPIN_ACC
    }
}

/// A stall as the tricks keep it (`trick_stall_start`, `0x119BF0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StallPiece {
    pub kind: u8,
    pub time: f32,
    next: usize,
    bonus: u32,
}

/// The stall's milestones (`0x459B08`): 2,000 points each second from 2 to
/// 12 s.
const STALL_MILESTONES: [(f32, u32); 11] = [(2.0, 2000), (3.0, 2000), (4.0, 2000), (5.0, 2000), (6.0, 2000), (7.0, 2000), (8.0, 2000), (9.0, 2000), (10.0, 2000), (11.0, 2000), (12.0, 2000)];

/// A press as the tricks keep it: its end (`trick+0x28`), the time pressed
/// (`trick+0x2C`) with its next milestone and their bonus, its pivots' spin,
/// on a rail.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PressPiece {
    pub kind: u8,
    pub time: f32,
    next: usize,
    bonus: u32,
    pub spin: f32,
    on_rail: bool,
}

impl PressPiece {
    /// What the press has added to the accumulator (`trick+0x14`): its
    /// time at 0.01 a second (`0x1199F8`) and its pivots' spin.
    fn acc(&self) -> f32 {
        self.time * PRESS_ACC + self.spin.abs() * SPIN_ACC
    }
}

/// An Uber grind (state 0xC, `state_uber_grind`, `0x136508`;
/// `docs/code/rails.md`): which (0–3: L1 "Handstand", L2 "Edge Grind", R1
/// "Butt Stand", R2 "Foot Surf"), its phase (0 starting, 1 holding, 2
/// ending), its anim (0xD5 + 8 × which + …), seconds into it and its rate,
/// the grind stance it started from (`trick+0x20`), and seconds held
/// (`trick+0x6C`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UberGrind {
    pub which: usize,
    pub phase: u8,
    pub anim: u16,
    pub anim_time: f32,
    /// The anim's rate (`+0x90`): the controller's as it started, but 1
    /// for the hold the start goes on to and for the end (`state_uber_grind`
    /// sets them, `0x13665C`, `0x1366D0`).
    rate: f32,
    from: u8,
    pub held: f32,
    /// What the sequence holds besides the Uber grind's own time: a rail
    /// left during it pays nothing (`trick_takeoff_end`), so its distance
    /// and spins stay in the accumulator (`trick+0x14`) and its milestones
    /// in `+0x84`, paid with the Uber grind's end (`trick_uber_grind_end`,
    /// `0x119958`, through `trick_sequence_end`).
    carried: f32,
    carried_bonus: u32,
}

/// An Uber grind's clips (from `0x459C38`, 9 words each: the anims), as
/// (clip, frames): the start by grind stance 4, 3, 2, 1, the looping hold,
/// the held pose for a positive and a negative grind blend, the rail
/// catch's (word 6: anims 0xDB, 0xE3, 0xEB, 0xF3, their clips by the
/// variant map and clip keys in RAM, `reference/ram/anim/ride.bin`), and
/// the end with its marker 0's frame.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct UberGrindClips {
    pub start: [(usize, u16); 4],
    pub hold: (usize, u16),
    pub pose: [(usize, u16); 2],
    pub catch: (usize, u16),
    pub end: (usize, u16, u16),
}

pub const UBER_GRINDS: [UberGrindClips; 4] = [
    UberGrindClips { start: [(347, 29), (350, 26), (349, 27), (348, 35)], hold: (351, 72), pose: [(352, 21), (353, 18)], catch: (355, 20), end: (354, 46, 19) },
    UberGrindClips { start: [(356, 30), (359, 30), (358, 31), (357, 27)], hold: (360, 95), pose: [(361, 16), (362, 16)], catch: (364, 25), end: (363, 30, 19) },
    UberGrindClips { start: [(365, 37), (368, 30), (367, 31), (366, 32)], hold: (369, 35), pose: [(370, 11), (371, 11)], catch: (373, 30), end: (372, 31, 15) },
    UberGrindClips { start: [(374, 26), (377, 31), (376, 25), (375, 30)], hold: (378, 54), pose: [(379, 16), (380, 16)], catch: (382, 20), end: (381, 26, 14) },
];

/// Per second of an Uber grind (`trick+0x6C`): 500 points a second.
const UBER_GRIND_ACC: f32 = 0.05;

/// The press time's milestones (`0x459A40`): 5 s 1,000, 10 s 2,000, then
/// 4,000 every 5 s to 120 s.
const PRESS_MILESTONES: [(f32, u32); 24] = {
    let mut t = [(0.0, 4000); 24];
    let mut i = 0;
    while i < 24 {
        t[i].0 = 5.0 * (i + 1) as f32;
        i += 1;
    }
    t[0].1 = 1000;
    t[1].1 = 2000;
    t
};
/// Per second pressed (`trick_tick`, `trick+0x2C`): 100 points a second.
const PRESS_ACC: f32 = 0.01;

/// The rail spins' anims 0x31–0x36: frames and marker 0's frame (clips
/// 219–224).
pub(crate) const RAIL_SPIN_FRAMES: [(u16, u16); 6] = [(20, 11), (20, 11), (20, 9), (22, 9), (20, 11), (20, 8)];

/// A rail spin anim's clip in `basic.afl`.
pub fn rail_spin_clip(anim: u16) -> usize {
    219 + usize::from(anim - 0x31)
}

/// −1, 0 or 1: the D-pad is digital.
/// The trick modifier the D-pad makes against the rotation, and its worth
/// (`trick_hud_tick`, `0x117FE0`; `docs/code/tricks.md`). r is the
/// rotation's direction, atan2 of the signs of the flip and the spin turned
/// so far (`air_rotation_dir`, `0x135F70`); p the D-pad's, atan2(flip, spin)
/// of the snapped D-pad (none while let go); d = r − p within ±π. Held
/// against the rotation (|d| > 157.5°): STALLED!, worth 1, 2 off the pure
/// axes, 5 for a pure flip. Across it (67.5° < |d| ≤ 157.5°, d and r of the
/// same sign with |r| > 90° or opposite with |r| < 90°): OFF-AXIS! (3) when
/// the spin's sideways share passes 0.1, else INVERTED! (2) when the flip's
/// does. Nearly along it (22.5° < |d| ≤ 67.5°): LATE SPIN! (1) with p within
/// 45° of the spin's axis, else LATE FLIP! (2).
pub fn modifier(turned: [f32; 2], dpad: [f32; 2]) -> Option<(&'static str, u32)> {
    let sign = |v: f32| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
    let (s, f) = (sign(turned[0]), sign(turned[1]));
    if (s, f) == (0.0, 0.0) || dpad == [0.0; 2] {
        return None;
    }
    let r = crate::fpu::atan2(f, s);
    let p = crate::fpu::atan2(dpad[1], dpad[0]);
    let mut d = r - p;
    if d > PI {
        d -= TAU;
    } else if d <= -PI {
        d += TAU;
    }
    let (ad, ar, ap) = (d.abs().to_degrees(), r.abs().to_degrees(), p.abs().to_degrees());
    if ad > 157.5 {
        Some(("STALLED!", if ar > 67.5 && ar < 112.5 { 5 } else if ar > 22.5 && ar < 157.5 { 2 } else { 1 }))
    } else if ad > 67.5 {
        if (d * r > 0.0 && ar > 90.0) || (d * r < 0.0 && ar < 90.0) {
            if offaxis_share(turned[0]) > 0.1 {
                Some(("OFF-AXIS!", 3))
            } else if inverted_share(turned[1]) > 0.1 {
                Some(("INVERTED!", 2))
            } else {
                None
            }
        } else {
            None
        }
    } else if ad > 22.5 {
        Some(if !(45.0..=135.0).contains(&ap) { ("LATE SPIN!", 1) } else { ("LATE FLIP!", 2) })
    } else {
        None
    }
}

/// The spin's sideways share (`air_offaxis_share`, `0x136168`): the spin
/// folded to 0–1 (1 at 90° and 270°), less 0.25, × 4/3, at least 0.
fn offaxis_share(spin: f32) -> f32 {
    let a = (spin - (spin / TAU + 0.5).floor() * TAU).abs() * (2.0 / PI);
    let a = if a > 1.0 { 2.0 - a } else { a };
    (a - 0.25).max(0.0) * (4.0 / 3.0)
}

/// The flip's upside-down share (`air_inverted_share`, `0x136100`): 0 up to
/// 90° of flip, 1 at 180°.
fn inverted_share(flip: f32) -> f32 {
    let a = (flip - (flip / TAU + 0.5).floor() * TAU).abs() / PI - 0.5;
    a.max(0.0) * 2.0
}

fn digital(x: f32) -> f32 {
    if x > 0.5 {
        1.0
    } else if x < -0.5 {
        -1.0
    } else {
        0.0
    }
}

/// The meter accumulator per radian of spin and of flip (`0x119898`,
/// `0x1198D8`): 0.1 and 0.18 a whole turn, 1,000 and 1,800 points.
const SPIN_ACC: f32 = 0.015_915_493;
const FLIP_ACC: f32 = 0.028_647_885;
/// Per cm along a rail (`trick_tick`, `trick+0x24`): 50 points a metre.
const RAIL_ACC: f32 = 5e-5;
/// Per cm along a rail upside down, into the bonus `trick+0x1C`
/// (`trick_tick`): 200 points a metre.
const RAIL_UPSIDE_DOWN: f32 = 2e-4;

impl Tricks {
    /// Follows the board through a step and returns how a landing went, if it
    /// landed. Call after [`Board::step`] with that step's events.
    pub fn step(&mut self, board: &mut Board, events: &Events, input: &TrickInput, dt: f32, rand: &mut crate::rand::Rand) -> Option<Landing> {
        if let Some(p) = &mut self.reaction {
            p.age += dt;
        }
        // Out of the air state this tick (the touchdown, a rail caught, a
        // stall, a crash): its exit (`state_air_exit`, `0x134CB0`) stops
        // layer 1 over 0.33 s (gp−0x73A0).
        if self.air_state && !self.in_air_state(board) {
            self.air_state = false;
            self.layer1.push(Layer1::Stop(AIR_EXIT_STOP));
            // It clears the prewind, its aims and rates, and aims the
            // tilt's shares at 0.
            self.prewind = Prewind::default();
            self.rotation.exit_shares();
        }
        // Getting up (or sent back) recovered (by the button or past the
        // finish), as it starts:
        // the meter gains 0.1 (`rider_recover_bonus`, `0x10F280`).
        if events.recover_bonus {
            self.meter_add(0.1, gain::TRICK);
            // `trick_recover_bonus` (`0x119BB0`): "RECOVERED!" for 1.5 s.
            self.show(msg::RECOVERED, 1.5, 0, 0);
        }
        // (A wipeout at this step's touchdown is taken below first.)
        if board.crash.is_some() && self.touched_down.is_none() {
            // Down: no tricks; the crash ended the sequence and the combo.
            let keep = (self.score, self.meter, self.last.take(), std::mem::take(&mut self.history), self.level, self.level_timer, (self.reaction, self.player));
            let posts = std::mem::take(&mut self.posts);
            let layer1 = std::mem::take(&mut self.layer1);
            *self = Tricks { free_ride_money: self.free_ride_money, earned: std::mem::take(&mut self.earned), posts, named: std::mem::take(&mut self.named), layer1, rotation: self.rotation.kept(), prewind: self.prewind, ubers_total: self.ubers_total, stats: self.stats, rail_button: self.rail_button, rules: self.rules, base: self.base, score: keep.0, meter: keep.1, last: keep.2, history: keep.3, level: keep.4, level_timer: keep.5, combo_timer: -1.0, reaction: keep.6.0, player: keep.6.1, ..Tricks::default() };
            return None;
        }
        // A stall (state 0xB): planted, it scores 500 and then 500 a second
        // with its milestones; off the spot the sequence ends, named by the
        // jump and the stall ("BS 360 Handplant"). Meanwhile no air tricks
        // and no touchdown.
        if events.stalled {
            let mut landing = None;
            match events.stall {
                Some(crate::stall::Event::Planted(kind)) => {
                    self.acc += 0.05;
                    self.stall = Some(StallPiece { kind, ..StallPiece::default() });
                }
                Some(crate::stall::Event::Ended) => {
                    if let Some(piece) = self.stall.take() {
                        self.bonus += piece.bonus;
                        let (l, gain) = self.score_jump(board, Some((piece.kind, piece.time)), 0);
                        self.meter_add(gain, gain::TRICK);
                        let keep = (self.prewind, self.score, self.meter, std::mem::take(&mut self.history), self.level, self.level_timer, (self.combo, self.combo_timer), (self.reaction, self.player));
                        let posts = std::mem::take(&mut self.posts);
                        *self = Tricks {
                            free_ride_money: self.free_ride_money,
                            earned: std::mem::take(&mut self.earned),
                            posts,
                            rotation: self.rotation.kept(),
                            named: std::mem::take(&mut self.named),
                            layer1: std::mem::take(&mut self.layer1),
                            ubers_total: self.ubers_total, stats: self.stats,
                            rail_button: self.rail_button, rules: self.rules, base: self.base,
                            prewind: keep.0,
                            score: keep.1,
                            meter: keep.2,
                            history: keep.3,
                            level: keep.4,
                            level_timer: keep.5,
                            combo: keep.6.0,
                            combo_timer: keep.6.1,
                            reaction: keep.7.0,
                            player: keep.7.1,
                            ..Tricks::default()
                        };
                        landing = Some(l);
                    }
                }
                _ => {}
            }
            if let Some(piece) = &mut self.stall {
                piece.time += dt;
                self.acc += 0.05 * dt;
                piece.bonus += milestones(piece.time, &STALL_MILESTONES, &mut piece.next, &mut self.posts, msg::LONG_PLANT, points_scale(&self.rules));
            }
            if landing.is_some() {
                self.last.clone_from(&landing);
            }
            (board.air.drawn, board.air.drawn_share) = ([0.0; 2], 0.0);
            board.anim.grabbing = false;
            return landing;
        }
        if events.got_up.is_some() && !board.grounded {
            // Up in the air (`0x12D848`): the air state with its idle.
            self.switched = board.switch;
            self.rotation.restart([0.0; 2]);
            self.air_anim = Some(AirPlay::new(air::anim::IDLE, board.anim.rate));
        }
        if !self.took_off {
            self.prewind_step(board, events, input);
        }
        // Off the ground without a jump: the fall state (4) first, no air
        // tricks; once it gives way, the air state with its idle. Off the
        // snow mid-press, the air state at once with the press's anim
        // (`press_air`).
        if events.launched {
            self.switched = board.switch;
            self.rotation.restart([0.0; 2]);
            // A pivot under way settles first, its own anim playing.
            self.air_anim = self.press.filter(|p| !p.pivoting()).map(|p| AirPlay::new(p.air_anim(board), board.anim.rate));
        }
        // The fall gives way to the air state with its idle, unless the idle
        // or a category-9 anim (a takeoff, a rail's way off) plays.
        if events.fall_ended && !self.air_anim.is_some_and(|a| a.id == air::anim::IDLE || a.category() == 9) {
            self.air_anim = Some(AirPlay::new(air::anim::IDLE, board.anim.rate));
        }
        // Come down on an object (`rider_instance_push`, `crate::object`):
        // unless its bounce anim (0x10C) is still in its first 0.2 s, the
        // jump lands, scored without the touchdown's checks, the sequence
        // ends (`trick_takeoff_end`) and the air state starts again
        // (states 0xD, then 5) with anim 0x10C.
        if events.object_landed.is_some() && !self.air_anim.is_some_and(|a| a.id == air::anim::TAKEOFF && a.time <= 0.2) {
            // The surface (`Rider+0x438`) is cleared first (`0x105C54`, `0x105C78`):
            // the jump goes on from no ground's.
            board.ground.surface = 0;
            self.touched_down = None;
            let landing = self.land_tricks(board, events.object_puff, 0);
            // Out of the air state (to 0xD) and back: its exit
            // (`state_air_exit`) stops layer 1 and turns the root by the
            // drawn rotation.
            if self.air_state {
                self.layer1.push(Layer1::Stop(AIR_EXIT_STOP));
                board.air_exit();
                self.prewind = Prewind::default();
                self.rotation.exit_shares();
            }
            let keep = (self.prewind, self.score, self.meter, std::mem::take(&mut self.history), self.level, self.level_timer, (self.combo, self.combo_timer), (self.reaction, self.player));
            let posts = std::mem::take(&mut self.posts);
            *self = Tricks {
                free_ride_money: self.free_ride_money,
                earned: std::mem::take(&mut self.earned),
                posts,
                rotation: self.rotation.kept(),
                named: std::mem::take(&mut self.named),
                layer1: std::mem::take(&mut self.layer1),
                ubers_total: self.ubers_total, stats: self.stats,
                rail_button: self.rail_button, rules: self.rules, base: self.base,
                prewind: keep.0,
                score: keep.1,
                meter: keep.2,
                history: keep.3,
                level: keep.4,
                level_timer: keep.5,
                combo: keep.6.0,
                combo_timer: keep.6.1,
                reaction: keep.7.0,
                player: keep.7.1,
                ..Tricks::default()
            };
            self.switched = board.switch;
            self.rotation.restart([0.0; 2]);
            self.air_anim = Some(AirPlay::new(air::anim::TAKEOFF, board.anim.rate));
            self.last = Some(landing.clone());
            (board.air.drawn, board.air.drawn_share) = ([0.0; 2], 0.0);
            board.anim.grabbing = false;
            return Some(landing);
        }
        if events.jumped && !std::mem::take(&mut self.took_off) {
            self.take_off(board);
        }
        // The air state steps in the state step (`Tricks::state_input`).
        // The fall's own steps: an anim from the rail's way off plays on.
        if events.falling && board.fall.wait == 0 && !board.grounded
            && let Some(a) = &mut self.air_anim
        {
            a.advance(dt, board.anim.rate);
        }
        // The touchdown (`air_touchdown`) checks no state: from the fall as
        // from the air, its crash checks, the jump scored, switched round if
        // backwards; crouching (state 2) it keeps the crouch, unswitched.
        // (In a race the post-step made them, [`Tricks::touchdown`].)
        let mut landing = self.touched_down.take();
        if !std::mem::take(&mut self.post_checked) {
            landing = events.landed.map(|into| self.land(board, into, events.landing_puff, events.crouching, rand));
            landing = self.post_crash(board, events, landing, rand);
        }
        // A rail caught off the air's touchdown (from the snow, state 0, or
        // a stall's flight) with `Rider+0x330` still set lands into the
        // press as one caught from the air does (`rider_catch_rail`
        // `0x106CDC`, `trick_land` with the press; state 1 with 0x1A/0x22
        // from states 0, 4, 5 and 0xB, `0x106D9C`).
        if events.rail_caught.is_some() && events.landed.is_none() && board.rail.is_some() && board.air.press != 0 && self.press.is_none() && self.uber_grind.is_none() && !board.states.jump_held {
            let press = board.air.press;
            self.press_piece = Some(PressPiece { kind: press, on_rail: true, ..PressPiece::default() });
            self.press = Some(Press::land(board, press));
        }
        // A board press (`state_press`; an Uber grind runs in the state
        // step, `Tricks::state_input`).
        if self.uber_grind.is_none()
            && let Some(l) = self.press_step(board, events, dt)
        {
            landing = Some(l);
        }
        // On a rail (`state_grind`): its distance, milestones and rail spins;
        // with the rider's up pointing down (`Rider+0x1C8` < 0, caught
        // upside down), the bonus `trick+0x1C` gains 2×10⁻⁴ a cm.
        if board.finish.is_none() && let Some(g) = board.rail {
            let piece = self.rail.get_or_insert(RailPiece { kind: g.stance, switched: board.switch, ..RailPiece::default() });
            piece.dist += board.speed() * dt;
            if board.normal.z < 0.0 {
                self.extra += board.speed() * dt * RAIL_UPSIDE_DOWN;
            }
            piece.bonus += milestones(piece.dist, &RAIL_MILESTONES, &mut piece.next, &mut self.posts, msg::LONG_RAIL, points_scale(&self.rules));
            // A rail spin plays out (its end behaviour 6: the grind anim; in
            // the anim update, its time summed as the EE sums it). Spins
            // start in the state step ([`Tricks::state_input`]).
            // At the controller's rate it started at (`rail_spin` sets none
            // of its own; on a rail nothing changes the controller's).
            if let Some((anim, t)) = &mut piece.anim {
                *t = crate::fpu::add(*t, crate::fpu::mul(board.anim.rate, dt));
                if *t >= f32::from(RAIL_SPIN_FRAMES[usize::from(*anim - 0x31)].0 - 1) / 30.0 {
                    piece.anim = None;
                }
            }
        }
        // Leaving it (`trick_takeoff_end`, through `trick_sequence_end`): it
        // scores by its length and rail spins, plus the bonus `trick+0x1C`,
        // named by its stance and spins (`Descriptor::rail`); the combo goes
        // on without its timer; the next jump is "Rail To".
        let step = crate::fpu::mul(board.anim.rate, dt);
        if let Some((_, Some((_, t)))) = &mut board.rails.off
            && self.rail.is_none()
        {
            *t = crate::fpu::add(*t, step);
        }
        // With an Uber grind on (`trick+0x70`) the leave pays nothing: the
        // rail's spin, distance and kind are cleared (`+0x34`, `+0x24` = −1,
        // `+0x20`), the bonus `+0x1C` kept; the next jump is "Rail To" still.
        // What the rail added to the accumulator and its milestones stay in
        // the sequence, paid at the Uber grind's end.
        if board.rail.is_none()
            && let Some(u) = self.uber_grind.as_mut()
            && let Some(piece) = self.rail.take()
        {
            self.rail_left = Some(piece);
            if let Some(off) = &mut board.rails.off {
                off.1 = piece.anim;
            }
            u.carried += piece.acc();
            u.carried_bonus += piece.bonus;
            self.rail_to = true;
        }
        if board.rail.is_none()
            && let Some(piece) = self.rail.take()
        {
            self.rail_left = Some(piece);
            if let Some(off) = &mut board.rails.off {
                off.1 = piece.anim;
            }
            self.rail_to = true;
            if !piece.taken_off {
                let named = Descriptor::rail(piece.kind, piece.spin, piece.dist, board.goofy, piece.switched);
                // `trick_takeoff_end`'s sequence has the rail kind (`+0x20`,
                // a grind stance 1–4): the combo's timer waits.
                let (points, _) = self.pay_piece(piece.acc(), piece.bonus, piece.dist, named, [piece.spin, 0.0], true);
                landing = Some(Landing::Clean(points, named.name()));
            }
        }
        // The combo's timer runs down on the ground, not on a rail or in the
        // air, nor in the press state (`trick_tick` `0x117C28`: physics
        // mode 0 and state ≠ 1); when it runs out the combo ends.
        if landing.is_none() && self.combo_timer >= 0.0 && board.grounded && board.rail.is_none() && self.press.is_none() {
            self.combo_timer -= dt;
            if self.combo_timer <= 0.0 {
                landing = self.combo_end();
            }
        }
        // On the snow the grind stance is gone (the touchdown's
        // `rail_off_stance`).
        if board.grounded && board.rail.is_none() {
            // Across a rail the root turns back a quarter, what plays with
            // it (`rail_off_stance` on the snow).
            board.rail_off_roots(board.rails.grind_kept, true);
            board.rails.grind_kept = 0;
        }
        if board.grounded {
            let keep = (
                self.prewind,
                self.score,
                self.meter,
                self.last.take(),
                std::mem::take(&mut self.history),
                self.level,
                self.level_timer,
                (self.combo, self.combo_timer),
                self.rail,
                (self.press, self.press_piece, self.uber_grind),
                (self.reaction, self.player),
                // The rail's share of the bonus waits for its end, or the Uber grind's.
                if board.rail.is_some() || self.uber_grind.is_some() { self.extra } else { 0.0 },
            );
            let posts = std::mem::take(&mut self.posts);
            *self = Tricks {
                free_ride_money: self.free_ride_money,
                earned: std::mem::take(&mut self.earned),
                posts,
                rotation: self.rotation.kept(),
                named: std::mem::take(&mut self.named),
                ubers_total: self.ubers_total, stats: self.stats,
                rail_button: self.rail_button, rules: self.rules, base: self.base,
                prewind: keep.0,
                score: keep.1,
                meter: keep.2,
                last: keep.3,
                history: keep.4,
                level: keep.5,
                level_timer: keep.6,
                combo: keep.7.0,
                combo_timer: keep.7.1,
                rail: keep.8,
                press: keep.9.0,
                press_piece: keep.9.1,
                uber_grind: keep.9.2,
                reaction: keep.10.0,
                player: keep.10.1,
                extra: keep.11,
                layer1: std::mem::take(&mut self.layer1),
                ..Tricks::default()
            };
        }
        if landing.is_some() {
            self.last.clone_from(&landing);
        }
        // An air anim started this tick outside the air state's step (the
        // takeoff, the wall turn, a rail's way off, the fall's idle) plays
        // its first step now, as the anim update follows the state step.
        if let Some(a) = &mut self.air_anim
            && a.fresh()
        {
            a.advance(dt, board.anim.rate);
        }
        // What the board needs of the tricks next step: the drawn rotation
        // (its axes in the air) and whether a grab forbids a rail.
        self.tell_board(board);
        landing
    }

    /// After the state step: the air tilt's shares (`+0x28C`, `+0x298`)
    /// step toward their last aim (`rider_smooth_values` steps them in
    /// every state; the air state's step only aims them).
    pub fn smooth_shares(&mut self) {
        self.rotation.smooth_shares();
    }

    /// The pose's part of the air's rotation (`rider_pose` in state 5,
    /// `air_apply_rotation`, `0x134DD0`): the share of the flip's axis
    /// eases toward the rates' diagonal by a thirtieth of the gap, and the
    /// rotation is then drawn with the eased share, so the board takes it
    /// before the pose.
    /// A jump taken in the state step (the crouch's ollie, out of a press:
    /// `state_crouch_input`, `press_ollie`): the air state's entry there
    /// (`state_air_enter`), its takeoff anim started before this tick's
    /// pose; [`Tricks::step`] then leaves it.
    pub fn state_takeoff(&mut self, board: &mut Board, events: &Events, input: &TrickInput) -> bool {
        if !events.jumped || self.took_off {
            return false;
        }
        // The crouch's last prewind step comes first (`state_crouch_input`:
        // `snap_to_eight`, then the anim by the prewind).
        self.prewind_step(board, events, input);
        self.take_off(board);
        self.took_off = true;
        true
    }

    /// The prewind's step while crouching (on the snow charging, or the
    /// crouch carried into the air).
    fn prewind_step(&mut self, board: &Board, events: &Events, input: &TrickInput) {
        // The step that hands over to the crouch (the riding or grind
        // state's `rider_rail_jump`) returns there: the crouch's own step,
        // and its prewind, come from the next tick (`state_grind` step 3,
        // `state_crouch_enter` only plays the anim by the prewind).
        if board.states.crouch_entered {
            return;
        }
        if board.finish.is_none() && (board.grounded && board.charge > 0.0 || events.crouching) {
            if events.crouch_switched {
                self.prewind.coast();
            } else if board.anim.turning.is_some() || board.landing_plays() {
                self.prewind.settle();
            } else {
                self.prewind.crouch(input.spin, input.flip, board.rail.is_some());
            }
        }
    }

    /// The air state's entry at a jump: the prewind released into the
    /// rotation, the takeoff anim by the prewind's direction at the prewound
    /// rotation's pace (`state_air_enter`); out of a press, its own
    /// (`press_ollie`). (With none it keeps the controller's,
    /// `anim_start_clip`.)
    fn take_off(&mut self, board: &mut Board) {
        self.switched = board.switch;
        let prewind = self.prewind.release();
        self.rotation.restart(prewind);
        self.rotation.stats = board.stats;
        let rate = if prewind == [0.0; 2] { board.anim.rate } else { air::spin_anim_rate(board.stats.spin(), self.rotation.rate) };
        let id = self.press.map_or_else(|| air::takeoff_anim(prewind, board.stance(), board.grind_stance()), |p| p.anim);
        // The grind stance has had its say: off a rail's crouch
        // (`state_crouch_input`, `0x12EA20`) across it the controller's
        // root is none again, what plays keeping its turn.
        board.rail_off_roots(board.rails.grind_kept, false);
        board.rails.grind_kept = 0;
        self.air_anim = Some(AirPlay::new(id, rate));
    }

    pub fn pose_step(&mut self, board: &mut Board) {
        // `rider_pose` turns the root by the drawn rotation in state 5,
        // whatever it is (`air_apply_rotation`, `0x11EBE4`).
        board.air.posed = !board.grounded && board.crash.is_none() && self.in_air_state(board);
        if self.in_air_state(board) {
            self.rotation.ease_share();
            self.tell_board(board);
        }
    }

    /// Whether the rider is in the air state (5), whose step
    /// ([`Tricks::air_step`]) the state step runs: off the ground, and not
    /// falling, crouching, on or just off a rail, wobbling, pressing, in an
    /// Uber grind, down, stalled, resetting, at the gate or past the finish.
    fn in_air_state(&self, board: &Board) -> bool {
        let free = board.crash.is_none() && board.gate.is_none() && board.reset.is_none() && board.stall.is_none() && board.finish.is_none();
        free && !board.grounded && !board.fall.falling && !board.states.crouch_air && board.rail.is_none() && board.rails.off.is_none() && board.anim.wobble.is_none() && self.press.is_none() && self.uber_grind.is_none()
    }

    /// What the board reads of the tricks: the drawn rotation (its axes in
    /// the air), whether a grab forbids a rail or grabs, and whether the
    /// spin's adjustment is past 5°.
    fn tell_board(&self, board: &mut Board) {
        // The air's rotation is posed in the air state alone (`rider_pose`:
        // `air_apply_rotation` in state 5); crashed, the frame holds it all.
        let drawn = !board.grounded && board.crash.is_none() && self.in_air_state(board);
        board.air.drawn = if drawn { self.rotation.drawn() } else { [0.0; 2] };
        board.air.drawn_share = if drawn { self.rotation.share } else { 0.0 };
        board.air.exit_share = if drawn {
            let mut r = self.rotation.clone();
            r.ease_share();
            r.share
        } else {
            0.0
        };
        board.anim.rail_block = self.anim.is_some_and(|a| a.crashes());
        board.anim.grabbing = self.anim.is_some();
        board.air.spinning = self.rotation.adjust[0].abs() > 0.087_266_475;
    }

    /// A step of the air state (`state_air_input`): the grab, the rotation,
    /// the rotation's and the held trick's points, the milestones, the grab
    /// anim playing on.
    fn air_step(&mut self, input: &TrickInput, board: &mut Board, dt: f32) {
        self.air_state = true;
        // The landing's time left as the predictor counts it (`+0x98` less
        // `+0xA0`), with a landing found (status 1 or 3).
        let landing_in = matches!(board.landing.predictor.status, 1 | 3).then(|| board.landing.predictor.time_left());
        let stance = board.stance();
        // Played out, a grab's anim gives way to the air idle (its end
        // behaviour, 5), and the air state's anims take over again. The
        // anim update does that as the instance reaches its end
        // (`anim_controller_tick`), after the instances' step: the pose
        // that holds the grab at its end starts the idle (at 0, its weight
        // 0), which the state step after it finds playing.
        if self.anim.is_some_and(|a| a.played_out()) {
            self.anim = None;
            self.air_anim = Some(AirPlay::new(air::anim::IDLE, board.anim.rate));
        }
        self.grab_step(grab_index(input.grabs), input.tweak, board.character, board.anim.rate, grab_rate(&board.stats));
        self.grab_layer = self.anim.is_some();
        let before = self.rotation.piece;
        let controls = AirControls { spin: digital(input.spin), flip: digital(input.flip), adjust: input.adjust, boosted: board.boosts.trick_boost > 0.0, press: input.air_press != 0 };
        self.rotation.stats = board.stats;
        // The wall turn (`air_wall_turn`) turns the rider round to come down
        // facing the landing, with anim 0x120: asked among the phases, not
        // while a grab's anim plays on layer 2 (categories 0x12–0x14, its
        // release included: `grab_state`'s answer) nor 0x120 itself.
        let turning = self.air_anim.is_some_and(|a| a.id == air::anim::WALL_TURN);
        let mut wall = || {
            let turn = !turning && board.wall_turn_check();
            if turn {
                board.wall_turn_round();
            }
            turn
        };
        let started = self.rotation.step_walled(&controls, self.anim.is_some(), dt, &mut wall);
        if self.rotation.walled {
            self.air_anim = Some(AirPlay::new(air::anim::WALL_TURN, board.anim.rate));
        }
        let before = if started {
            // A new rotation (`trick_air_start`): the jump so far goes into
            // the history, with any named combination's bonus, and with
            // points already the new one is a late trick: its own stance,
            // spin, flips and grabs (what the last scored stays).
            if let Some(mut d) = self.descriptor(before, board, false, 0) {
                // `trick_piece_end` (`0x11A168`): a named combination's
                // bonus, its message for 1.5 s and the announcer; then the
                // repeats and the name.
                let named = d.named_combo();
                if named > 0 {
                    self.acc += named as f32 * 1e-4;
                    self.posts.push(Post::Show { id: msg::NAMED_COMBO, duration: 1.5, points: named as i32, value: 0 });
                    self.posts.push(Post::Sound(TrickSound::NamedCombo));
                }
                let repeats = self.repeats(d, self.late);
                self.name_message(d, repeats > 0);
            }
            if self.acc > 0.0 {
                (self.switched, self.late) = (board.switch, true);
                self.grabs.clear();
                (self.held, self.held_for) = (None, None);
            }
            [0.0; 2]
        } else {
            before
        };
        // The game scores the rotation as it turns (turning back unscores it).
        let piece = self.rotation.piece;
        self.acc = (self.acc + (piece[0].abs() - before[0].abs()) * SPIN_ACC + (piece[1].abs() - before[1].abs()) * FLIP_ACC).max(0.0);
        let [spin, flip] = self.rotation.drawn();
        (self.spin, self.flip) = (-spin, flip);
        if let (Some(id), Some(held_for)) = (self.held, &mut self.held_for) {
            *held_for += dt;
            self.acc += TRICKS[id].1 as f32 * 1e-4 * dt;
            self.bonus += milestones(*held_for, &HOLD_MILESTONES, &mut self.hold_next, &mut self.posts, msg::LONG_GRAB, points_scale(&self.rules));
        }
        self.air += dt;
        self.bonus += milestones(self.air, &AIR_MILESTONES, &mut self.air_next, &mut self.posts, msg::BIG_AIR, points_scale(&self.rules));
        // The trick modifiers (`trick_hud_tick`, `0x117FE0`): the human
        // player's alone (only its trick object has a HUD block), worth
        // 0.000833333354 × their value a tick (500 points a second per unit).
        let dpad = [controls.spin, controls.flip];
        let found = modifier(self.rotation.angle(), dpad);
        if self.player
            && let Some((_, value)) = found
        {
            self.extra += value as f32 * 0.000_833_333_4 * dt * 60.0;
        }
        self.air_hud = Some(AirHud { turning: self.rotation.angle().iter().any(|&a| a != 0.0), dpad: dpad != [0.0; 2], modifier: found });
        if self.anim.is_none()
            && let Some((id, rate)) = self.rotation.choose_at(self.air_anim.as_ref(), landing_in, stance, &mut board.anim.rate)
        {
            self.air_anim = Some(AirPlay::new(id, rate));
        }
        if let Some(a) = &mut self.anim {
            a.advance(dt);
        }
        if let Some(a) = &mut self.air_anim {
            a.advance(dt, board.anim.rate);
        }
    }

    /// The grab's part the air state's object is at (`0x135EB0`,
    /// `0x135EF0`, `0x135F30` on the machine's `+0x230`): held (phase 2
    /// with layer 2's anim of category 0x12, the start's), or posed in a
    /// tweak (phase 4, 0x13) or an Uber (phase 4, 0x14).
    pub fn grab_part(&self) -> Option<GrabKind> {
        let kind = self.anim?.kind;
        match (self.phase, kind) {
            (2, GrabKind::Start) | (4, GrabKind::Tweak | GrabKind::Uber) => Some(kind),
            _ => None,
        }
    }

    /// A grab under way: reaching for the board, holding it, or the tweak.
    pub fn grabbing(&self) -> bool {
        self.grab.is_some() && self.phase <= 4
    }

    /// The grab state machine (`grab_state`, `0x1352A8`), on the grab index
    /// held and Square. 0: the start anim plays; let go before the hands
    /// reach the board and the grab is dropped. 1: at its second marker the
    /// trick starts and the pose holds. 2: held; Square plays the tweak (or,
    /// with a full meter, the Uber); let go, the trick ends and the anim
    /// plays on. 3, 4: the same for the tweak. 5: once the anim is done, the
    /// next grab can start (an Uber with Square still held chains another).
    fn grab_step(&mut self, grab: Option<usize>, tweak: bool, character: usize, controller: f32, rate: f32) {
        // Ubers while the trick level's timer runs (and the rider may,
        // `Rider+0xB2C` bit 0, set in a race).
        let uber_ready = self.level_timer > 0.0 && self.rules.uber & 1 != 0;
        let level = self.level;
        let uber_of = |g: usize| uber_of(g, character, level);
        if self.phase == 0 {
            match grab {
                None => {
                    if self.grab.take().is_some() {
                        // The start anim's rate goes to −1 (it plays
                        // backwards as it fades out) and the air idle
                        // (0x11F, at the controller's rate) starts over it.
                        self.anim = None;
                        self.grab_let_go = true;
                        self.air_anim = Some(AirPlay::new(air::anim::IDLE, controller));
                    }
                }
                Some(g) if self.grab == Some(g) => {
                    if self.anim.is_some_and(|a| a.passed(0)) {
                        self.phase = 1;
                    }
                }
                Some(g) => {
                    self.grab = Some(g);
                    self.anim = Some(GrabAnim::new(g, GrabKind::Start, START_CLIPS[g], rate));
                }
            }
        }
        let (Some(g), Some(mut anim)) = (self.grab, self.anim) else {
            if self.phase == 5 {
                (self.phase, self.grab) = (0, None);
            }
            return;
        };
        if self.phase == 1 && anim.passed(1) {
            self.trick_start(GRAB_TRICKS[g]);
            anim.rate = 0.0;
            self.grab_held = true;
            if let Some((held, _)) = overlays(g) {
                self.start_overlay((held, 30), rate);
            }
            self.phase = 2;
        }
        if self.phase == 2 {
            if grab != Some(g) {
                self.trick_end(GRAB_TRICKS[g]);
                anim.rate = rate;
                self.fade_overlay(0.33);
                self.phase = 5;
            } else if tweak {
                anim = match uber_of(g) {
                    Some(u) if uber_ready => GrabAnim::new(g, GrabKind::Uber, u.clip, rate),
                    _ => GrabAnim::new(g, GrabKind::Tweak, TWEAK_CLIPS[g], rate),
                };
                // Layers 1 and 2 stop over 0.1 s (gp−0x7358) before the
                // tweak's anim starts on layer 2.
                self.fade_overlay(0.1);
                self.layer2_stop = Some(0.1);
                self.phase = 3;
            }
        }
        let id = match anim.kind {
            GrabKind::Uber => uber_of(g).map_or(GRAB_TRICKS[g], |u| u.trick),
            _ => GRAB_TRICKS[g] + 16,
        };
        if self.phase == 3 {
            if grab == Some(g) && tweak {
                if anim.passed(1) {
                    anim.rate = 0.0;
                    self.grab_held = true;
                    self.trick_start(id);
                    let over = match anim.kind {
                        GrabKind::Uber => uber_of(g).map(|u| u.overlay),
                        _ => overlays(g).map(|(_, tweaked)| (tweaked, 30)),
                    };
                    if let Some(over) = over {
                        self.start_overlay(over, rate);
                    }
                    self.phase = 4;
                }
            } else if anim.passed(1) || anim.passed(2) || anim.passed(3) {
                // Let go before the pose: the tweak counts, and ends.
                self.trick_start(id);
                self.trick_end(id);
                self.phase = 5;
            }
        } else if self.phase == 4 && (grab != Some(g) || !tweak) {
            self.trick_end(id);
            anim.rate = rate;
            self.fade_overlay(0.33);
            self.phase = 5;
        }
        self.anim = Some(anim);
        if self.phase == 5 && anim.passed(3) {
            match grab.and_then(|g| uber_of(g).map(|u| (g, u.clip))) {
                Some((g, clip)) if anim.kind == GrabKind::Uber && tweak => {
                    self.fade_overlay(0.33);
                    self.grab = Some(g);
                    self.anim = Some(GrabAnim::new(g, GrabKind::Uber, clip, rate));
                    self.phase = 3;
                }
                _ => (self.phase, self.grab) = (0, None),
            }
        }
    }

    /// Stops layer 1 over `over` seconds (`anim_layer_stop`, `0x311BB0`):
    /// whatever plays there fades out.
    fn fade_overlay(&mut self, over: f32) {
        self.layer1.push(Layer1::Stop(over));
    }

    /// A grab's overlay (clip, frames) started on layer 1 at the grab rate
    /// (`grab_state`: `anim_play_id`, then the rate into its `+0x90`).
    fn start_overlay(&mut self, (clip, frames): (usize, u16), rate: f32) {
        self.layer1.push(Layer1::Overlay { clip, frames, rate });
    }

    /// `trick_start` (`0x119708`): the trick's points, and its rate while
    /// held; the hold time carries on from a grab into its tweak.
    fn trick_start(&mut self, id: usize) {
        self.acc += TRICKS[id].0 as f32 * 1e-4;
        self.held = Some(id);
        self.held_for.get_or_insert(0.0);
        self.used |= 1 << id;
    }

    /// `trick_end` (`0x1197D8`): remembered for the name (the first three,
    /// `0x119068`), an Uber counted; the hold stops.
    fn trick_end(&mut self, id: usize) {
        if self.grabs.last() != Some(&id) && self.grabs.len() < 3 {
            self.grabs.push(id);
        }
        if id < 0x13 {
            self.grab_ends += 1;
        }
        if id >= FIRST_UBER {
            self.ubers += 1;
            // `Rider+0x2F4`, the trick level, 6 or more (`+0x58`).
            if self.level >= 6 {
                self.high_ubers += 1;
            }
        }
        // The longest held (`+0x48`, kept as the larger) and its time held
        // into the sequence's (`+0x44` += `+0x40`).
        let held = self.held_for.unwrap_or(0.0);
        if held > self.longest_hold {
            self.longest_hold = held;
        }
        self.held_total = crate::fpu::add(self.held_total, self.held_for.unwrap_or(0.0));
        (self.held, self.held_for, self.hold_next) = (None, None, 0);
    }

    /// The jump's descriptor (`0x11A8C8`) from a rotation's turn (the trick
    /// keeps the spin with a goofy rider's sign flipped); `press` the
    /// landing's (`trick_land`'s press: "To Nose Press", "To Tail Press").
    fn descriptor(&self, piece: [f32; 2], board: &Board, landed: bool, press: u8) -> Option<Descriptor> {
        let (d, counts) = self.descriptor_words(piece, board, landed, press);
        counts.then_some(d)
    }

    /// [`Tricks::descriptor`]'s buffer whether or not there is one
    /// ([`Descriptor::words`]).
    fn descriptor_words(&self, piece: [f32; 2], board: &Board, landed: bool, press: u8) -> (Descriptor, bool) {
        let spin = if board.goofy { -piece[0] } else { piece[0] };
        Descriptor::words(&Jump { spin, flip: piece[1], switched: self.switched, late: self.late, landed_switch: landed && board.switch, grabs: &self.grabs, rail_to: self.rail_to, to_rail: landed && board.rail.is_some(), press_to: self.press_to, to_press: press })
    }

    /// `trick_repeats` (`0x1190F0`): with a late rotation (`trick+0x08`,
    /// set by `trick_air_start` `0x119C98`), a handplant (`+0x7C`) or an
    /// Uber grind (`+0x70`) in the sequence (`uncounted`, with the Uber
    /// grind's here) none are counted and the jump goes unrecorded; with
    /// the second grab field 1 or the named rotation 1 none are counted,
    /// but it is recorded into the last ten.
    fn repeats(&mut self, d: Descriptor, uncounted: bool) -> u32 {
        if uncounted || self.uber_grind.is_some() {
            return 0;
        }
        let [w0, w1] = d.0;
        let counted = w1 & 0x3_F800 != 0x800 && w0 & 0xFC0_0000 != 0x40_0000;
        let repeats = if counted { self.history.iter().filter(|&&h| h == d).count() as u32 } else { 0 };
        self.history.push_back(d);
        if self.history.len() > 10 {
            self.history.pop_front();
        }
        repeats
    }

    /// `trick_name_message` (`0x118FF8`): the trick's name for 3 s (its
    /// value whether it was a repeat), and posted to the world scripts
    /// (`wscript_post_trick`).
    fn name_message(&mut self, d: Descriptor, repeat: bool) {
        self.named.push(d);
        self.posts.push(Post::Name { name: d.name(), repeat });
    }

    /// A scored landing joins the combo (`0x117638`): its points over the
    /// repeats plus one, × (tricks + 10) × 0.05 within 0.5–2, go in the pot,
    /// and the combo's message pops again with the new count.
    fn combo_add(&mut self, points: u32) {
        if points > 0 {
            self.combo.0 += 1;
            let factor = ((self.combo.0 as f32 + 10.0) * 0.05).clamp(0.5, 2.0);
            self.combo.1 += (points as f32 * factor) as u32;
            self.combo_timer = -1.0;
            self.posts.push(Post::Hold { id: msg::COMBO_RUN, p: 0.0, points: None, value: self.combo.0 as i32 });
        }
    }

    /// `trick_combo_reset` (`0x1175F8`): the combo's message off.
    fn combo_reset(&mut self) {
        self.combo = (0, 0);
        self.combo_timer = -1.0;
        self.posts.push(Post::Clear(msg::COMBO_RUN));
    }

    /// `trick_combo_end` (`0x117718`): with more than one trick, the pot
    /// pays; then the combo resets.
    fn combo_end(&mut self) -> Option<Landing> {
        let (tricks, pot) = self.combo;
        let paid = (tricks > 1 && pot > 0).then(|| {
            self.score = self.score.wrapping_add(pot as i32);
            // The longest combo paid, for the results (`+0x184`).
            self.stats.best_combo = self.stats.best_combo.max(tricks);
            // Its tricks (`+0x134`) and the largest pot (`+0x188`).
            self.stats.combo_tricks += tricks;
            self.stats.largest_pot = self.stats.largest_pot.max(pot);
            // Its message, 1.5 s, and the pop; in World Circuit's free ride
            // money instead (`trick_reward(2, min(pot / 500, 20))`).
            if self.free_ride_money {
                self.reward(2, (pot as i32 / 500).min(20));
            } else {
                self.show(msg::COMBO, 1.5, pot as i32, tricks as i32);
                self.show(msg::POP, 0.7, pot as i32, 0);
            }
            Landing::Combo(pot, tricks)
        });
        self.combo_reset();
        paid
    }

    /// The touchdown's part (`air_touchdown`, in the rider's post-step after
    /// the pose, before its contacts): the crash checks, the landing scored
    /// and its anim, with their draws in that place among the tick's; the
    /// step after the contacts takes the result.
    pub fn touchdown(&mut self, board: &mut Board, events: &Events, rand: &mut crate::rand::Rand) {
        self.touchdown_land(board, events, rand);
        self.touchdown_walls(board, events, rand);
    }

    /// [`Tricks::touchdown`]'s landing: its tricks and crash checks, which
    /// `air_touchdown` runs before the body meets the walls
    /// ([`Board::air_touchdown`]).
    pub fn touchdown_land(&mut self, board: &mut Board, events: &Events, rand: &mut crate::rand::Rand) {
        // A rail caught in the state step landed there ([`Tricks::catch_landing`]).
        if let Some(into) = events.landed.filter(|_| !std::mem::take(&mut self.caught_landed)) {
            self.touched_down = Some(self.land(board, into, events.landing_puff, events.crouching, rand));
        }
    }

    /// [`Tricks::touchdown`] after the walls: the post-step's crashes
    /// ([`Tricks::post_crash`]).
    pub fn touchdown_walls(&mut self, board: &mut Board, events: &Events, rand: &mut crate::rand::Rand) {
        let landed = self.touched_down.take();
        self.touched_down = self.post_crash(board, events, landed, rand);
        self.post_checked = true;
    }

    /// A rail caught from the air at the state step's start
    /// ([`Board::state_catch`]): the jump lands on to it there
    /// (`rider_catch_rail` calls `rider_land_tricks`, whose air state's
    /// exit turns the frame before the rail's physics); the post-step's
    /// touchdown passes it on.
    pub fn catch_landing(&mut self, board: &mut Board, caught: &Events, rand: &mut crate::rand::Rand) {
        if let Some(into) = caught.landed {
            self.touched_down = Some(self.land(board, into, caught.landing_puff, caught.crouching, rand));
            self.caught_landed = true;
        }
    }

    /// A solid object's push met as a wall (`rider_instance_push` calls
    /// `rider_hit_wall`, in `rider_instance_contact` after the body's
    /// collision), or the rail's body hit after it (`rail_body_collide`,
    /// [`Board::rail_body_collide`]): its crash or bump, unless the rider
    /// has landed or crashed already this post-step.
    pub fn object_wall(&mut self, board: &mut Board, events: &Events, rand: &mut crate::rand::Rand) {
        if self.touched_down.is_none() && board.crash.is_none() {
            let surface = Events { surface_crash: false, ..*events };
            self.touched_down = self.post_crash(board, &surface, None, rand);
        }
    }

    /// The post-step's crashes after the touchdown's `landing`: on surface
    /// 0x12, anim 0x168 (`ground_post_step`, `0x13F178`); not landed, a wall
    /// the body met (`rider_hit_wall`, from the body's collision in the air
    /// and on the ground) crashes the rider by its own rules, or bumps it.
    /// They come in the post-step, so the crash's move is this tick's and
    /// its draws come before the contacts'.
    fn post_crash(&mut self, board: &mut Board, events: &Events, landing: Option<Landing>, rand: &mut crate::rand::Rand) -> Option<Landing> {
        if events.surface_crash && board.crash.is_none() {
            // Its record: the root and the ground's normal, strength 0 (so
            // the spray takes no puff from it).
            let puff = PuffAsk { strength: 0.0, place: board.pos, normal: board.normal };
            self.crash(board, 0x168, puff);
            return Some(Landing::Wipeout);
        }
        // `rider_hit_wall`'s rules: nothing in a reset (state 9), and no
        // crash or bump while handplanting (state 0xB). The body meets the
        // wall after the touchdown whatever it did (`air_touchdown`'s end,
        // `0x13A724`): after a clean landing its rules are the snow's, after
        // a crash it only counts for the tumble.
        if board.crash.is_none()
            && board.stall.is_none()
            && board.reset.is_none()
            && let Some(into) = events.wall
        {
            if let Some(anim) = self.wall_crash(board, events, into, rand) {
                // The hit's record: its point, normal and speed into it.
                self.crash(board, anim, PuffAsk { strength: into, place: events.wall_point, normal: events.wall_normal });
                return Some(Landing::Wipeout);
            }
            if board.crash.is_none() {
                // No crash anim: `rider_hit_wall` bumps the rider instead.
                crate::rivals::bump(board, events.wall_normal, into, rand);
            }
        }
        landing
    }

    /// A landing (`air_touchdown`, then `trick_sequence_end`, `0x11A228`).
    /// The air state's exit turns the board by the drawn spin (`0x134CB0`):
    /// after a 180 it lands backwards and rides on switch, and a part turn
    /// lands sideways for the ground's turn to straighten. Upside down, or with a grab anim not
    /// yet safe, it's a wipeout. Clean, the meter gains the accumulator and
    /// the score its points (rounded down to tens) plus the milestones, both
    /// divided by one more than the times the same trick was landed among the
    /// last ten.
    fn land(&mut self, board: &mut Board, into: f32, puff: Option<PuffAsk>, crouching: bool, rand: &mut crate::rand::Rand) -> Landing {
        // On to a rail (`rider_catch_rail`): the jump lands, scored, without
        // the touchdown's checks; the rail faces the rider.
        // `Rider+0x330` as the touchdown (or the catch) finds it: the press
        // state's, or the one the air state left (`BoardPress` held).
        let press = board.press_side();
        if board.rail.is_none() && let Some(crashed) = self.touch_down(board, into, puff, crouching, press, rand) {
            return crashed;
        }
        let landing = self.land_tricks(board, puff, press);
        // Scored, then, landed backwards, the stance turns round (`0x114CC0`,
        // from the touchdown after `rider_land_tricks`; not crouching, nor
        // with a press).
        if board.rail.is_none() && !crouching && press == 0 && landed_backwards(board) {
            board.turn_round();
        }
        // With a press it lands into it (`trick_land`: the press piece
        // `trick+0x28` from now, its time `+0x2C` from 0), into the press
        // state (anim 0x1A/0x22, state 1) unless already in it, where the
        // pivot settling in the air goes on (`air_touchdown` `0x13A5D4`,
        // `rider_catch_rail` `0x106D9C`). Crouching (state 2) it stays
        // crouching, the piece started all the same (`trick_land` starts
        // it whatever the state), and paid at the takeoff; an Uber grind
        // stays one.
        if press != 0 && self.uber_grind.is_none() {
            self.press_piece = Some(PressPiece { kind: press, on_rail: board.rail.is_some(), ..PressPiece::default() });
            if self.press.is_none() && !crouching {
                self.press = Some(Press::land(board, press));
            }
        }
        // No crash: physics mode 0 (`ground_enter`), the speed lost by the
        // time away from it.
        board.touchdown_enter();
        landing
    }

    /// `rider_land_tricks`: the jump scored (with the board press it lands
    /// into, `press`); a snow puff asked of the spray (`0x111AA0` at
    /// `0x10EA08`, with the speed and contact its caller passes); the human
    /// player's landing reacts, by what it raised: a combo paid (kind 3;
    /// combos end only in `trick_tick`, so never here), an Uber, else enough
    /// points.
    fn land_tricks(&mut self, board: &mut Board, puff: Option<PuffAsk>, press: u8) -> Landing {
        let ubers = self.ubers;
        let (landing, gain) = self.score_jump(board, None, press);
        // A gain clears the trick boost's timer (`+0x2EC`).
        if gain > 0.0 {
            board.boosts.trick_boost = 0.0;
        }
        self.posts.push(Post::Sound(TrickSound::Landed(gain)));
        board.outbox.puffs.extend(puff);
        if self.player {
            if ubers > 0 {
                self.ask(reaction::UBER);
            } else if let Landing::Clean(points, _) = &landing
                && *points >= reaction::CHEER_POINTS[board.stats.average_level() - 1]
            {
                self.ask(reaction::CHEER);
            }
        }
        // `rider_meter_add` after the ask: a gain that fills the meter asks
        // its own reaction (kind 5) in the cheer's place.
        self.meter_add(gain, gain::TRICK);
        landing
    }

    /// The layer-2 anim's category (`anim_current_category(…, 2)`): a
    /// grab's (0x12 on), else the air anim's; 0 with none.
    pub fn body_category(&self) -> u8 {
        if self.anim.is_some() { 0x12 } else { self.air_anim.map_or(0, |a| a.category()) }
    }

    /// The drawn rider's up (the model matrix's, `Rider+0x180`): the
    /// board's frame turned by the drawn spin and flip in the air.
    pub fn drawn_up(&self, board: &Board) -> glam::Vec3 {
        let ([spin, flip], share) = if board.grounded { ([0.0; 2], 0.0) } else { (self.rotation.drawn(), self.rotation.share) };
        Axes::drawn(board.heading, board.normal, spin, flip, share).up
    }

    /// New tricks, the human player's if `player`.
    pub fn for_player(player: bool) -> Self {
        Tricks { player, ..Tricks::default() }
    }

    /// A reaction asked for (`0x10E028`, no delay), replacing any waiting.
    pub fn ask(&mut self, kind: u8) {
        self.reaction = Some(Pending::new(kind));
    }

    /// The touchdown (`air_touchdown`): the drawn spin turns the board, the
    /// crash checks, switching if backwards, the landing anim. A crash ends it.
    /// With a board press (`Rider+0x330`, `press`) the pitch isn't checked
    /// and no landing anim plays: it lands into the press ([`Tricks::land`]).
    fn touch_down(&mut self, board: &mut Board, into: f32, puff: Option<PuffAsk>, crouching: bool, press: u8, rand: &mut crate::rand::Rand) -> Option<Landing> {
        board.ground_spin = self.rotation.landing_spin();
        // The rider's frame as it comes down, the drawn spin and flip in it
        // (`Board::air_exit`), its axes against the ground's normal
        // (`+0x1A0`–`+0x1C0` · `+0x370`): its up against it (upside down),
        // or along the board's forward in the ground (`+0x3A0`) past 0.7 ×
        // (1 + 0.3 × the stability, `0x149120`) (pitched nose down or up: anims 0x15C/0x15D;
        // `air_touchdown`), or a grab's anim not safe yet: a crash.
        let axes = Axes::drawn(board.heading, board.up, 0.0, 0.0, 0.0);
        let n = board.normal;
        let ahead = (board.heading - n * board.heading.dot(n)).normalize_or(board.heading);
        let pitch = axes.up.dot(ahead);
        let upside = axes.up.dot(n) < 0.0;
        let tipped = press == 0 && pitch.abs() > 0.6999623 * (1.0 + 0.299991 * board.stats.stability());
        let unsafe_grab = self.anim.filter(|a| a.crashes());
        // `air_touchdown` (0x139C88): layer 2's current anim of category
        // 0x15 needs its newest instance past marker 3, ahead of every other
        // check. Every Uber grind anim (0xD5–0xF4) is 0x15 and none has a
        // marker 3 in `basic.afl` (the starts at most two, the holds and
        // poses none, the ends three), so any touchdown while one plays,
        // in any phase, crashes; the end's state leaves at its marker 0.
        let unsafe_grind_end = self.uber_grind.is_some();
        if upside || tipped || unsafe_grab.is_some() || unsafe_grind_end {
            // The crash anim: an Uber's own; by the axis that meets the
            // ground; or pitched forward (up along the board's travel) 0x15C,
            // back 0x15D.
            let anim = if unsafe_grind_end || unsafe_grab.is_some_and(|a| a.kind == GrabKind::Uber) {
                0x169
            } else if upside || unsafe_grab.is_some() {
                crash::landing_anim(&axes, n, board.speed(), rand)
            } else if pitch > 0.0 {
                0x15C
            } else {
                0x15D
            };
            // In the air's mode still: the ground's (`rider_set_physics_mode(0)`)
            // is the clean landing's, so the tumble starts in the air.
            board.grounded = false;
            // The touchdown's record: the contact, the speed into the ground.
            let at = puff.unwrap_or(PuffAsk { strength: 0.0, place: board.pos, normal: board.normal });
            self.crash(board, anim, PuffAsk { strength: into, ..at });
            return Some(Landing::Wipeout);
        }
        // The landing's anim (`air_touchdown` after `rider_land_tricks`).
        // Crouching (state 2), the table below only if harder than 1,388.9
        // cm/s, which plays out (the crouch leaves a category-10 anim
        // alone, `state_crouch_input`). Landed backwards, it rides
        // switch with its own (`0x13A8F8`): past 2,222.2 cm/s 0x41 (clip
        // 156), which stops the ground spin, else 0x40 (clip 155). Otherwise
        // the table (`0x13A968`): past 2,222.2 cm/s into the ground the hard
        // landing (0x3F, which stops the ground spin); with a ground spin past
        // π rad/s its own (0x42, 0x43); past 1,250 one of three (0x3E, drawn
        // as `anim_pick_variant` draws: records 84–86, weighted 100 each for
        // every style); else the soft one (0x3D).
        let anim = if crouching && into <= 1388.8889 || !crouching && press != 0 {
            None
        } else if !crouching && landed_backwards(board) {
            if into > 2222.2222 {
                board.ground_spin = 0.0;
                Some((0x41, 156))
            } else {
                Some((0x40, 155))
            }
        } else if into > 2222.2222 {
            board.ground_spin = 0.0;
            Some((0x3F, 154))
        } else if board.ground_spin < -PI {
            Some((0x42, 160))
        } else if board.ground_spin > PI {
            Some((0x43, 161))
        } else if into > 1250.0 {
            Some((0x3E, 151 + crate::anim::pick_variant(&[(100, !0); 3], crate::glance::style(board.character), rand)))
        } else {
            Some((0x3D, 151))
        };
        (board.anim.landing_id, board.anim.landing_clip) = (anim.map(|a| a.0), anim.map(|a| a.1));
        // A new landing, not yet played.
        board.anim.landing_anim = None;
        None
    }

    /// Scores a landed jump, or one ended by a stall of that kind
    /// (`rider_land_tricks`, `trick_sequence_end`); with the meter's gain.
    fn score_jump(&mut self, board: &Board, stall: Option<(u8, f32)>, press: u8) -> (Landing, f32) {
        let stall_time = stall.map_or(0.0, |s| s.1);
        let stall = stall.map(|s| s.0);
        // The named combination's bonus joins the points; the repeats are
        // counted among the last ten (`trick_repeats`, `0x1190F0`).
        let (mut words, counts) = self.descriptor_words(self.rotation.piece, board, stall.is_none(), press);
        let mut descriptor = counts.then_some(words);
        if let Some(kind) = stall {
            descriptor = Some(descriptor.unwrap_or_default().with_stall(kind));
            words = descriptor.unwrap_or_default();
        }
        // `trick_sequence_end` (`0x11A228`) takes off the jump's messages
        // and, with points, posts the named combination's bonus.
        self.posts.extend([1, 2, 4].into_iter().chain(msg::BIG_AIR..=msg::LONG_GRAB).map(Post::Clear));
        let scoring = self.points_so_far(self.acc) > 0;
        let mut repeats = 0;
        if let Some(d) = &mut descriptor {
            let named = d.named_combo();
            self.acc += named as f32 * 1e-4;
            if scoring && named > 0 {
                self.posts.push(Post::Show { id: msg::NAMED_COMBO, duration: 1.5, points: named as i32, value: 0 });
                self.posts.push(Post::Sound(TrickSound::NamedCombo));
            }
            // The repeats and the name, only with points so far
            // (`trick_sequence_end`).
            if scoring {
                let d = *d;
                repeats = self.repeats(d, self.late || stall.is_some());
                self.name_message(d, repeats > 0);
            }
        }
        let base = self.points_so_far(self.acc);
        // The score's points by the multiplier (`0x117990`: the points
        // scale × the multiplier × the accumulator × 10,000, down to
        // tens); the combo's without it.
        let scored = points_of(self.scale() * self.multiplier.max(1.0) * self.acc);
        let points = scored / (repeats + 1);
        // The bonus `+0x1C` paid with it, and gone (a rail landed on pays
        // only what it gathers itself).
        let extra = points_of(std::mem::take(&mut self.extra));
        let points = points - points % 10 + self.bonus + extra;
        // The landing's points with their rating, 2.5 s (a repeat's own
        // id), and the pop.
        // In World Circuit's free ride the points pay money instead
        // (`trick_reward(0, min(points / 500, 20))`, `0x11A6D4`).
        if scoring && self.free_ride_money {
            self.reward(0, (points as i32 / 500).min(20));
        } else if scoring {
            self.show(if repeats > 0 { msg::LANDED_REPEAT } else { msg::LANDED }, 2.5, points as i32, rating(base));
            self.show(msg::POP, 0.7, points as i32, 0);
        }
        self.score = self.score.wrapping_add(points as i32);
        self.combo_add(base / (repeats + 1));
        // The jump's Ubers to the sound object, then into the total.
        if scoring {
            if self.ubers > 0 {
                self.posts.push(Post::Sound(TrickSound::Ubers { jump: u32::from(self.ubers), before: self.ubers_total }));
            }
            self.ubers_total += u32::from(self.ubers);
            // The run's statistics (`trick_sequence_end`): the tricks' time
            // held (`+0x144` += `+0x44`) and the handplant that ended it
            // (`+0x108` += `+0x80`, which `trick_stall_end` raised).
            self.stats.grab_time = crate::fpu::add(self.stats.grab_time, self.held_total);
            self.stats.handplants += u32::from(stall.is_some());
            // `+0x110`: the sequences scored; `+0x19C` their bonus.
            self.stats.sequences += 1;
            self.stats.bonus_points += extra;
            let rail = self.rail.map_or(-1.0, |p| p.dist);
            self.sequence_stats(rail, stall_time);
            self.sequence_record(base, words, self.rotation.piece);
        }
        // Landed on a rail or into a press, the combo's timer waits
        // (`trick_sequence_end` returns before it with `trick_land`'s rail
        // or press).
        let onto = stall.is_none() && (board.rail.is_some() || press != 0);
        self.combo_timer_after(onto, self.acc);
        // `rider_land_tricks`: each Uber landed raises the trick level, to 10
        // at most, where its timer runs a minute.
        if self.ubers > 0 && self.level < 10 {
            self.level += self.ubers.min(10 - self.level);
            if self.level == 10 {
                self.level_timer = 60.0;
            }
        }
        // The meter's gain, added by the caller (`rider_land_tricks` adds
        // it after the landing's reaction is asked).
        let gain = self.acc / (repeats + 1) as f32;
        (Landing::Clean(points, descriptor.map_or("Air".into(), |d| d.name())), gain)
    }

    /// A scored sequence's part of the run's statistics in
    /// `trick_sequence_end` (`0x11A228`): its Ubers at a trick level of 6
    /// or more (`+0x118` += `+0x58`), and the longest air time, trick held,
    /// rail (cm; −1 without one, as `+0x24` is cleared) and stall
    /// (`+0x14C`–`+0x158`, each the larger, the old kept on a tie).
    fn sequence_stats(&mut self, rail: f32, stall: f32) {
        self.stats.high_ubers += u32::from(self.high_ubers);
        let s = &mut self.stats;
        for (best, v) in [(&mut s.longest_air, self.air), (&mut s.longest_hold, self.longest_hold), (&mut s.longest_rail, rail), (&mut s.longest_stall, stall)] {
            if *best < v {
                *best = v;
            }
        }
    }

    /// The rest of a scored sequence's part in `trick_sequence_end`
    /// (`0x11A228`): its rating counted (`+0x16C` + rating × 4), the best
    /// sequence's points so far and descriptor (`+0x18C`, `+0x190`) when
    /// beaten, the spin and flip totals (`trick+0x34`, `+0x38`) in degrees
    /// to the nearest 180, made positive, into `+0xFC` and `+0x100`, and
    /// the tricks below 0x13 (`+0x104` += `+0x4C`).
    fn sequence_record(&mut self, points: u32, descriptor: Descriptor, [spin, flip]: [f32; 2]) {
        let s = &mut self.stats;
        s.by_rating[rating(points) as usize] += 1;
        if s.best_sequence.is_none_or(|(best, _)| best < points) {
            s.best_sequence = Some((points, descriptor));
        }
        let degrees = |r: f32| crate::trick_name::to_half_turns((r * 57.295_776) as i32).abs();
        s.spin_degrees = s.spin_degrees.wrapping_add(degrees(spin));
        s.flip_degrees = s.flip_degrees.wrapping_add(degrees(flip));
        s.grabs += u32::from(self.grab_ends);
    }

    /// `trick_sequence_end` (`0x11A228`) for a sequence that ends in a
    /// rail, a press or an Uber grind (from `trick_takeoff_end`, the press's
    /// end, `trick_uber_grind_end`): with the rail kind, the press or the
    /// Uber grind set in it, `trick_repeats` counts none and records
    /// nothing, and no named combination matches. The jump's messages
    /// taken off; the points, round to tens of the accumulator × 10,000 ×
    /// the multiplier (`+0x18`) × the points scale, plus the bonus
    /// (`+0x1C`) and the milestones; with points so far, the landing's
    /// message (0x23, 2.5 s) and the pop, the run's statistics; the score,
    /// the combo and the meter gain it; then, unless the sequence ends on a
    /// rail or a press (`held`), the combo's timer (below). The points and
    /// the points so far.
    fn pay_piece(&mut self, acc: f32, milestones: u32, rail: f32, name: Descriptor, rotation: [f32; 2], held: bool) -> (u32, u32) {
        self.posts.extend([1, 2, 4].into_iter().chain(msg::BIG_AIR..=msg::LONG_GRAB).map(Post::Clear));
        let base = self.points_so_far(acc);
        // With points so far, the name (no repeats counted).
        if base > 0 {
            self.name_message(name, false);
        }
        let extra = points_of(std::mem::take(&mut self.extra));
        let points = points_of(self.scale() * self.multiplier.max(1.0) * acc) + milestones + extra;
        if base > 0 {
            if self.free_ride_money {
                self.reward(0, (points as i32 / 500).min(20));
            } else {
                self.show(msg::LANDED, 2.5, points as i32, rating(base));
                self.show(msg::POP, 0.7, points as i32, 0);
            }
            self.stats.grab_time = crate::fpu::add(self.stats.grab_time, self.held_total);
            self.stats.sequences += 1;
            self.stats.bonus_points += extra;
            self.sequence_stats(rail, 0.0);
            self.sequence_record(base, name, rotation);
        }
        self.score = self.score.wrapping_add(points as i32);
        self.combo_add(base);
        self.combo_timer_after(held, acc);
        self.meter_add(acc, gain::TRICK);
        (points, base)
    }

    /// The end of `trick_sequence_end` (`0x11A764`): unless it returns
    /// first (`held`: with its takeoff flag, the sequence's rail kind
    /// `+0x20` or press `+0x28` set; without, the rail or press it was
    /// given), with points in the accumulator or no timer running, the
    /// combo's timer is at least 1.5 s (`trick_combo_timer_at_least`,
    /// `0x117708`).
    fn combo_timer_after(&mut self, held: bool, acc: f32) {
        if !held && (acc > 0.0 || self.combo_timer < 0.0) {
            self.combo_timer = self.combo_timer.max(1.5);
        }
    }

    /// A step of an Uber grind (`state_uber_grind`, `0x136508`): started on a
    /// rail by a single trick button while the trick level's timer runs
    /// (`rail_uber_check`); it turns the rider across the rail, plays its
    /// start, holds while the button does (its pose by the board's offset),
    /// then its end; scored 500 a second and named by the rail and the trick
    /// ("FS Rail Handstand"); each raises the trick level.
    /// The game's Uber grind at a resync (`ssx3_race::replay`): its phase and
    /// anim from layer 2's anim (`0xD5 + 8 × button + word`: the starts,
    /// the hold, the held pose, the end), with the anim's time (`time`)
    /// where the port plays another; the port's own must be the same trick.
    /// False where it can't be.
    /// Through a resync on a rail (`ssx3_race::replay`) the port had left the
    /// step before: the rail's piece as it left (its distance, spins and
    /// milestones, which the game's rail still holds), and the rail spin's
    /// anim the game plays (`spin`: 0x31–0x36 and its time), so that leaving
    /// the rail waits for its marker 0 as the grind state does.
    pub fn take_rail_left(&mut self, board: &Board, left: bool, spin: Option<(u16, f32)>) {
        let Some(g) = board.rail else { return };
        if left && let Some(p) = self.rail_left.take() {
            self.rail = Some(p);
        }
        if let Some(spin) = spin {
            let piece = self.rail.get_or_insert(RailPiece { kind: g.stance, switched: board.switch, ..RailPiece::default() });
            piece.anim = Some(spin);
        }
    }

    pub fn take_uber_grind(&mut self, anim: u16, time: Option<f32>, anim_rate: f32) -> bool {
        let Some(u) = self.uber_grind.as_mut() else { return false };
        if !(0xD5..0xD5 + 32).contains(&anim) {
            return false;
        }
        let (which, word) = (usize::from(anim - 0xD5) / 8, (anim - 0xD5) % 8);
        if which != u.which {
            return false;
        }
        if u.anim == anim {
            return true;
        }
        // The held pose is scrubbed by the grind blend, its time unread.
        let Some(time) = time.or((word == 5).then_some(0.0)) else { return false };
        // The rates `uber_grind_step` gives them: the start the controller's,
        // the hold the start goes on to and the end 1, a change between the
        // hold and the pose the controller's.
        let (phase, rate) = match word {
            0..=3 => (0, anim_rate),
            4 if u.phase == 0 => (1, 1.0),
            4..=6 => (1, anim_rate),
            7 => (2, 1.0),
            _ => return false,
        };
        if phase == 0 {
            u.from = [4, 3, 2, 1][usize::from(word)];
        }
        (u.phase, u.anim, u.anim_time, u.rate) = (phase, anim, time, rate);
        true
    }

    fn uber_grind_step(&mut self, board: &mut Board, input: &TrickInput, dt: f32) -> Option<Landing> {
        let button = grab_index(input.grabs).filter(|&i| i < 4);
        let Some(mut u) = self.uber_grind.take() else {
            // `rail_uber_check`, from the grind state (step 4, before its
            // rail spins: a spin playing doesn't stop it, and its anim gives
            // way to the start's).
            let g = board.rail?;
            // Without the timer (or with No Uber Rails, `+0xB2C` bit 1 clear)
            // a trick button new since the last check
            // sounds the refusal (`sound_rail_uber`); the button is noted
            // unless an Uber starts.
            let index = grab_index(input.grabs);
            let ready = self.level_timer > 0.0 && self.rules.uber & 2 != 0;
            if !ready || self.press.is_some() {
                if !ready && index.is_some() && index != self.rail_button {
                    self.posts.push(Post::Sound(TrickSound::RailRefused));
                }
                self.rail_button = index;
                return None;
            }
            let Some(which) = button else {
                self.rail_button = index;
                return None;
            };
            if let Some(r) = self.rail.as_mut() {
                r.anim = None;
            }
            let from = g.stance;
            let slot = match from { 4 => 0, 3 => 1, 2 => 2, _ => 3 };
            // The rider faces across the rail, as grind stance 3 (`0x136268`):
            // the controller's root set to stance 3's quarter
            // (`math_sincos(π/4)` about Z; from 3 as it is), from 2 the
            // stance flag cleared; what plays keeps its own.
            if from != 3 {
                let turned = (from == 2).then_some(false);
                board.anim.roots.push(crate::anim::RootOp { flag: board.stance(), turn: None, controller: crate::anim::Root::turn(-FRAC_PI_2), turned });
            }
            if from == 2 && board.stance() {
                board.switch = !board.switch;
            }
            if let Some(g) = board.rail.as_mut() {
                g.stance = 3;
                g.yaw = 0.0;
            }
            // Layers 1 and 0 stop over 0.33 s (`state_uber_grind_enter`;
            // a punch's hold on layer 0 stops as the riding state is left,
            // over 0.1 s).
            self.layer1.push(Layer1::Stop(AIR_EXIT_STOP));
            // Its start anim, stepped by this tick's anim update.
            let rate = board.anim.rate;
            self.uber_grind = Some(UberGrind { which, phase: 0, anim: 0xD5 + 8 * which as u16 + slot, anim_time: crate::fpu::mul(rate, dt), rate, from, held: 0.0, carried: 0.0, carried_bonus: 0 });
            return None;
        };
        u.held = crate::fpu::add(u.held, dt);
        if let Some(g) = board.rail.as_mut() {
            g.yaw = 0.0;
        }
        let UberGrindClips { start, catch, end, .. } = UBER_GRINDS[u.which];
        let base = 0xD5 + 8 * u.which as u16;
        // The grind blend (`+0x238`), aimed in the state step after the
        // phase's change: 0 starting and ending, the rail step's offset share
        // holding on a rail (else 0), at 3.5/s. The phases follow on in one
        // tick, as `state_uber_grind` runs them.
        let share = board.rail.map_or(0.0, |g| g.share);
        let mut aim = Some(0.0);
        if u.phase == 0 {
            let frames = start[usize::from(u.anim - base)].1;
            if u.anim_time >= f32::from(frames - 1) / 30.0 {
                (u.phase, u.anim, u.anim_time, u.rate) = (1, base + 4, 0.0, 1.0);
            }
        }
        if u.phase == 1 {
            if button != Some(u.which) || (board.rail.is_none() && board.grounded) {
                (u.phase, u.anim, u.anim_time, u.rate) = (2, base + 7, 0.0, 1.0);
            } else if u.anim == base + 6 && u.anim_time < f32::from(catch.1 - 1) / 30.0 {
                // The rail catch's anim playing on: nothing aimed, no hold.
                aim = None;
            } else {
                aim = Some(if board.rail.is_some() { share } else { 0.0 });
                let high = board.smooth.grind_lean.value.abs() >= 0.1;
                let anim = if high { base + 5 } else { base + 4 };
                if anim != u.anim {
                    (u.anim, u.anim_time, u.rate) = (anim, 0.0, board.anim.rate);
                }
            }
        }
        if let Some(aim) = aim {
            board.smooth.grind_lean.aim(aim, 0.058333);
        }
        if u.phase == 2 && u.anim_time >= f32::from(end.2) / 30.0 {
            // Back to the grind (anim 0x13: its end behaviour 8),
            // riding or the air; scored; an Uber more.
            // The whole sequence: the rail it was started on (its part so
            // far, if still on it: the rail then goes on, its distance kept,
            // its spins and milestones paid) or left, and the bonus `+0x1C`.
            let mut acc = u.carried + u.held * UBER_GRIND_ACC;
            let mut bonus = u.carried_bonus;
            let rail = self.rail.map_or(-1.0, |p| p.dist);
            // The rail's spins so far are `trick+0x34` at the end.
            let rotation = [self.rail.map_or(0.0, |p| p.spin), 0.0];
            if let Some(piece) = self.rail.as_mut() {
                acc += piece.acc();
                bonus += std::mem::take(&mut piece.bonus);
                piece.paid = piece.dist;
                piece.spin = 0.0;
                // The reset clears the milestones' index (`+0x98`); the
                // restored distance passes them again.
                piece.next = 0;
            }
            let named = Descriptor::uber_grind(u.from, u.which as u8 + 1);
            // `trick_uber_grind_end` ends the sequence with no takeoff flag,
            // rail or press: the combo's timer is checked.
            let (points, base_points) = self.pay_piece(acc, bonus, rail, named, rotation, false);
            // `trick_uber_grind_end` (`0x119958`): an Uber and an Uber
            // grind more (`+0x54`, `+0x74`), which its `trick_sequence_end`
            // adds to the run's (`+0x114`, `+0x11C`) when it scores.
            if base_points > 0 {
                self.ubers_total += 1;
                self.stats.uber_grinds += 1;
            }
            if self.level < 10 {
                self.level += 1;
                if self.level == 10 {
                    self.level_timer = 60.0;
                }
            }
            let name = named.name();
            // Ended in the air: the air state (`state_air_enter`, no
            // prewind: everything cleared, nothing turning).
            if board.rail.is_none() && !board.grounded {
                self.rotation.restart([0.0; 2]);
                // `rail_off_stance`'s anim by the grind stance.
                if let Some(id) = air::rail_off_anim(board.grind_stance()) {
                    self.air_anim = Some(AirPlay::new(id, board.anim.rate));
                }
                board.rail_off_roots(board.grind_stance(), false);
                (board.rails.off, board.rails.grind_kept) = (None, 0);
            }
            return Some(Landing::Clean(points, name));
        }
        // The anim update after the state step: the anim's time at its rate
        // (one the step started stepped at once), whose end the next step
        // reads.
        u.anim_time = crate::fpu::add(u.anim_time, crate::fpu::mul(u.rate, dt));
        self.uber_grind = Some(u);
        None
    }

    /// Whether the rider is in the press state (state 1): a press under way
    /// and not left for the finish state ([`Board::smooth_press_stall`]
    /// aims its records as the state's leave does once it isn't).
    pub fn in_press_state(&self) -> bool {
        self.press.is_some() && !self.press_left
    }

    /// The state step's part that `Tricks` keeps, before the board's step:
    /// the press state (`state_press`, `docs/code/presses.md`), a press's
    /// start from the riding or grind state (`rider_board_press`), and the
    /// grind state's rail spins (`state_grind`, step 6). The board's step
    /// is left the press's lean, the ollie out ([`crate::board::StateFlags::ollie_out`]), a
    /// crash, and whether a rail spin plays ([`crate::board::Anims::rail_spin`]).
    pub fn state_input(&mut self, board: &mut Board, input: &Input, tricks: &TrickInput, dt: f32) -> Option<Landing> {
        let was = crate::pad_word::rider_state(board, self.uber_grind.is_some());
        let landing = self.state_input_states(board, input, tricks, dt);
        board.grind_state_left(was, self.uber_grind.is_some());
        landing
    }

    fn state_input_states(&mut self, board: &mut Board, input: &Input, tricks: &TrickInput, dt: f32) -> Option<Landing> {
        self.air_hud = None;
        // A finish state's clean touchdown returns to riding. The old
        // press blend no longer represents a live press state.
        if board.finish.is_none() && std::mem::take(&mut self.press_left) {
            self.press = None;
        }
        if board.finish_pending() {
            // State 1 leaves before state 10 enters (`0x12FE98`): its
            // records' aims change ([`Tricks::in_press_state`]), their values
            // go on, and its anim plays on.
            if board.press != 0 && self.press.is_some() {
                self.press_left = true;
            }
            return None;
        }
        if board.finish.is_some() {
            return None;
        }
        // A rail caught first in this state step (`rider_catch_rail` from
        // `state_air_input`): the state is the grind's, whose step comes
        // next tick.
        if board.states.caught_now {
            // Out of the air state: its rotation is no longer drawn.
            self.tell_board(board);
            // In an Uber grind's phase 1 the catch plays word 6's anim
            // (`state_uber_grind`, which then returns), stepped by this
            // tick's anim update.
            if let Some(u) = self.uber_grind.as_mut()
                && u.phase == 1
            {
                (u.anim, u.rate) = (0xD5 + 8 * u.which as u16 + 6, board.anim.rate);
                u.anim_time = crate::fpu::mul(u.rate, dt);
            }
            return None;
        }
        // The Uber grind (state 0xC, `state_uber_grind`), and its start from
        // the grind state (`rail_uber_check`, step 4: after the jump's hand
        // over to the crouch, before the press and the rail spins).
        let free = board.crash.is_none() && board.gate.is_none() && board.reset.is_none() && board.stall.is_none() && board.finish.is_none();
        let grinding = free && board.rail.is_some() && !input.jump && !board.states.jump_held && self.press.is_none();
        if self.uber_grind.is_some() || grinding {
            let was = self.uber_grind.is_some();
            let landing = self.uber_grind_step(board, tricks, dt);
            if was || self.uber_grind.is_some() {
                board.anim.rail_spin = false;
                return landing;
            }
        }
        // Off the rail in the air (`0x132770`, the grind state's step once
        // the rail step has let go): once a rail spin's anim has passed its
        // marker 0, `rail_off_stance` plays the grind stance's anim and the
        // rider falls: the air state with `RailSpin` held, else the fall
        // (state 4), whose hand-over is this step.
        if let Some((stance, spin)) = board.rails.off {
            if board.grounded || board.rail.is_some() || !free || self.press.is_some() {
                board.rails.off = None;
            } else if !spin.is_some_and(|(anim, t)| t < f32::from(RAIL_SPIN_FRAMES[usize::from(anim - 0x31)].1) / 30.0) {
                // `rail_off_stance` in the air: across the rail the
                // controller's root back to none.
                board.rail_off_roots(stance, false);
                (board.rails.off, board.rails.grind_kept) = (None, 0);
                if let Some(id) = air::rail_off_anim(stance) {
                    self.air_anim = Some(AirPlay::new(id, board.anim.rate));
                }
                if tricks.spin == 0.0 {
                    (board.fall.falling, board.fall.wait) = (true, 2);
                } else {
                    self.air_entered = true;
                }
            } else if input.jump && !board.states.jump_held {
                // Waiting on the spin, the grind state goes on to its jump
                // (`rider_rail_jump`): pressed, the crouch, in the air, the
                // grind stance kept for its anims.
                board.rails.off = None;
                board.states.crouch_air = true;
            }
        }
        // The fall's grab capture (`state_fall`): its entry leaves it
        // pending; its first step takes the grab combination held (none:
        // over at once), and it holds until that changes or is let go.
        if board.fall.falling {
            if board.fall.wait == 2 {
                board.fall.grab = (true, None);
            } else if board.fall.grab.0 && !board.states.attacking {
                let held = grab_index(tricks.grabs).map_or(-1, |g| g as i8);
                let taken = *board.fall.grab.1.get_or_insert(held);
                if held != taken || held == -1 {
                    board.fall.grab.0 = false;
                }
            }
        }
        // The air state (5, `state_air_input`), in the state step before the
        // physics and the pose, on this tick's pad and the board as the last
        // tick left it: from the tick after the takeoff (or the state's
        // entry) to the touchdown's, not falling, crouching, off a rail
        // still in the grind state, pressing nor in an Uber grind.
        let entered = std::mem::take(&mut self.air_entered);
        if self.in_air_state(board) && !entered {
            // `BoardPress` held: the board press a touchdown lands into
            // (`Rider+0x330`, by the flip's adjustment as the last tick
            // left it), and the flip's adjustment held to 20°.
            board.air.press = air::press_side(tricks.air_press, self.rotation.adjust[1]);
            self.air_step(tricks, board, dt);
            self.tell_board(board);
        }
        // Off the snow mid-pivot (`press_air`, phase 2): the pivot settles,
        // then scores in a sequence of its own (`trick_press_pivot`, paid by
        // `0x119A38`, whose reset loses the jump's "Press To" and "Switch"),
        // and the air state starts with its idle. Back on the snow (or a
        // rail) first, the touchdown has landed into the press (`air_touchdown`
        // with the press state's `Rider+0x330`), and its phase 2 goes back
        // to holding ([`Press::step`]) with the pivot where it got to.
        if let Some(mut p) = self.press.filter(|p| p.phase == press::Phase::Air && !board.grounded && board.rail.is_none()) {
            board.anim.rail_spin = false;
            let side = board.press;
            if p.air_step(board, dt) != press::Event::None {
                self.press_piece = Some(PressPiece { kind: side, spin: PI, ..PressPiece::default() });
                let landing = self.press_end(board, false);
                (board.press, self.press) = (0, None);
                (self.press_to, self.switched) = (0, false);
                self.rotation.restart([0.0; 2]);
                self.air_anim = Some(AirPlay::new(air::anim::IDLE, board.anim.rate));
                return landing;
            }
            self.press = Some(p);
            return None;
        }
        let landing = self.press_input(board, input, tricks, dt);
        // On a rail in the grind state (not crouching on it, which is the
        // crouch state's): while a rail spin plays (category 14) nothing
        // until its marker 0, then `BoardPress` may press and `RailSpin`
        // spins again; otherwise `BoardPress` presses (stance 1 or 2) or,
        // with `RailSpin` (or `BoardPress` alone), spins, the grind blend
        // aimed at 0.
        let free = board.crash.is_none() && board.gate.is_none() && board.reset.is_none() && board.stall.is_none() && board.finish.is_none();
        if free && board.rail.is_some() && !input.jump && !board.states.jump_held && self.press.is_none()
            && let Some(piece) = &self.rail
        {
            if let Some((anim, t)) = piece.anim {
                if t >= f32::from(RAIL_SPIN_FRAMES[usize::from(anim - 0x31)].1) / 30.0 && tricks.spin != 0.0 {
                    self.rail_spin(board, tricks.spin < 0.0);
                }
            } else {
                let spin = if tricks.spin != 0.0 { tricks.spin } else { tricks.press[1] };
                if spin != 0.0 {
                    board.smooth.grind_lean.aim(0.0, 1.0 / 15.0);
                    self.rail_spin(board, spin < 0.0);
                }
            }
        }
        board.anim.rail_spin = board.rail.is_some() && self.rail.is_some_and(|r| r.anim.is_some());
        landing
    }

    /// Whether this step's grind state starts an Uber grind
    /// (`rail_uber_check`, its step 4: grinding, a single trick button with
    /// the trick level's timer running and Ubers allowed), which hands over
    /// before the boost, the reaction and the glances (step 5).
    pub fn uber_starts(&self, board: &Board, input: &Input, tricks: &TrickInput) -> bool {
        let free = board.crash.is_none() && board.gate.is_none() && board.reset.is_none() && board.stall.is_none() && board.finish.is_none();
        let grinding = free && board.rail.is_some() && !input.jump && !board.states.jump_held && self.press.is_none();
        grinding && self.uber_grind.is_none() && self.level_timer > 0.0 && self.rules.uber & 2 != 0 && grab_index(tricks.grabs).is_some_and(|i| i < 4)
    }

    /// Whether this step's riding or grind state starts a press
    /// (`rider_board_press`): the press stick off centre, not while a rail
    /// spin plays short of its marker 0.
    pub fn press_starts(&self, board: &Board, input: &Input, tricks: &TrickInput) -> bool {
        if self.press.is_some() {
            return false;
        }
        let free = board.crash.is_none() && board.gate.is_none() && board.reset.is_none() && board.stall.is_none() && board.finish.is_none();
        let grinding = free && board.rail.is_some() && !input.jump && !board.states.jump_held;
        let spinning = self.rail.is_some_and(|r| r.anim.is_some_and(|(anim, t)| t < f32::from(RAIL_SPIN_FRAMES[usize::from(anim - 0x31)].1) / 30.0));
        tricks.press[1] != 0.0 && (board.riding(input) || grinding) && Press::may_start(board) && !spinning
    }

    /// The press state's step and a press's start (in the state step). The
    /// jump pressed (`JumpPressed`, `rider_rail_jump`) takes the step first:
    /// riding or grinding it's the crouch's, and in a press it ends the
    /// press (`press_end_pivot`: the pivot settles and ends, the piece is
    /// paid) into the crouch.
    fn press_input(&mut self, board: &mut Board, input: &Input, tricks: &TrickInput, dt: f32) -> Option<Landing> {
        let Some(mut p) = self.press else {
            if self.press_starts(board, input, tricks) {
                self.press = Some(Press::start(board, tricks.press[1] > 0.0));
            }
            return None;
        };
        if !board.grounded || board.crash.is_some() {
            return None;
        }
        if input.jump && !board.states.jump_held {
            if let press::Event::Pivoted(side) = p.end_pivot(board)
                && let Some(piece) = &mut self.press_piece
            {
                piece.spin += PI;
                piece.kind = side;
            }
            board.press = 0;
            self.press = None;
            return self.press_end(board, false);
        }
        let event = p.step(board, tricks.press, tricks.ollie, dt);
        self.press = Some(p);
        match event {
            press::Event::Scoring => self.press_piece = Some(PressPiece { kind: board.press, on_rail: board.rail.is_some(), ..PressPiece::default() }),
            press::Event::Pivoted(side) | press::Event::Ollie(Some(side)) => {
                if let Some(piece) = &mut self.press_piece {
                    piece.spin += PI;
                    piece.kind = side;
                }
            }
            press::Event::Ended => {
                self.press = None;
                return self.press_end(board, false);
            }
            press::Event::Crash(anim) => {
                (board.press, self.press, self.press_piece) = (0, None, None);
                // Its record: the root, straight down, the speed.
                let puff = PuffAsk { strength: board.vel.length(), place: board.pos, normal: glam::Vec3::NEG_Z };
                self.crash(board, anim, puff);
                return Some(Landing::Wipeout);
            }
            press::Event::Ollie(None) | press::Event::None => {}
        }
        if let press::Event::Ollie(_) = event {
            board.states.ollie_out = true;
        }
        None
    }

    /// The press after the board's step: its piece's time (`trick_tick`),
    /// and its end at a bump, a crash, a takeoff or leaving the snow.
    fn press_step(&mut self, board: &mut Board, events: &Events, dt: f32) -> Option<Landing> {
        if board.finish.is_some() {
            return None;
        }
        let Some(mut p) = self.press else {
            // A piece with no press state (a crouch's touchdown with the
            // press, `trick_land`): its time runs all the same (`trick_tick`
            // advances `+0x2C` whatever the state), and the takeoff pays it
            // (`trick_takeoff_end`); a crash's reset discards it.
            if self.press_piece.is_some() {
                if events.jumped || events.launched {
                    return self.press_end(board, true);
                }
                if board.crash.is_some() {
                    self.press_piece = None;
                } else if let Some(piece) = &mut self.press_piece {
                    piece.time += dt;
                    piece.bonus += milestones(piece.time, &PRESS_MILESTONES, &mut piece.next, &mut self.posts, msg::LONG_PRESS, points_scale(&self.rules));
                }
            }
            return None;
        };
        // Settling off the snow: only a crash ends it.
        if p.phase == press::Phase::Air {
            if board.crash.is_some() {
                (board.press, self.press) = (0, None);
            }
            return None;
        }
        // Bumped (`rider_bump` ends a press first, `press_end_pivot`): the
        // pivot settles and ends, and the piece ends, scored.
        if board.anim.wobble.is_some() {
            if let press::Event::Pivoted(side) = p.end_pivot(board)
                && let Some(piece) = &mut self.press_piece
            {
                piece.spin += PI;
                piece.kind = side;
            }
            (board.press, self.press) = (0, None);
            return self.press_end(board, false);
        }
        if board.crash.is_some() || !board.grounded || events.jumped || events.launched {
            // The takeoff pays the piece as it stands (`trick_takeoff_end`);
            // off the snow mid-pivot (`press_air`) the pivot goes on to
            // settle in the air (phase 2).
            if events.launched && p.pivoting() {
                let landing = self.press_end(board, true);
                p.phase = press::Phase::Air;
                self.press = Some(p);
                return landing;
            }
            (board.press, self.press) = (0, None);
            return self.press_end(board, events.jumped || events.launched);
        }
        if let Some(piece) = &mut self.press_piece {
            piece.time += dt;
            piece.bonus += milestones(piece.time, &PRESS_MILESTONES, &mut piece.next, &mut self.posts, msg::LONG_PRESS, points_scale(&self.rules));
        }
        None
    }

    /// A press's piece ends (`0x119A38`; at a takeoff `trick_takeoff_end`,
    /// after which the jump's name starts "Nose/Tail Press To").
    /// The combo's timer: `trick_takeoff_end` has the press (`+0x28`) in
    /// its sequence, as has `0x119A38` in the air (its takeoff flag the air
    /// time `+0x30` ≥ 0, after `trick_press_pivot` set `+0x28`); on the
    /// snow or a rail (the air time −1 since the landing's reset) it passes
    /// only the rail kind (`+0x20`): on a rail the timer waits, on the snow
    /// it's checked.
    fn press_end(&mut self, board: &Board, takeoff: bool) -> Option<Landing> {
        let piece = self.press_piece.take()?;
        let named = Descriptor::press(piece.kind, piece.spin, piece.time, piece.on_rail);
        let held = takeoff || self.rail.is_some() || self.press.is_some_and(|p| p.phase == press::Phase::Air);
        // One accumulator (`trick+0x14`): on a rail the sequence holds the
        // rail's share so far too, its spins (`+0x34`) and its milestones
        // (`+0x84`), all paid here. `0x119A38` then restores the rail's
        // distance (`+0x24`) and kind but not its spins nor its milestones'
        // index (`+0x98`, which `trick_sequence_reset` clears: `trick_tick`
        // pays them again from the first, one a tick, the distance being
        // past them); a takeoff ends the rail's sequence with it.
        let (mut acc, mut bonus) = (piece.acc(), piece.bonus);
        let rail = self.rail.map_or(-1.0, |p| p.dist);
        if let Some(r) = self.rail.as_mut() {
            acc += r.acc();
            bonus += std::mem::take(&mut r.bonus);
            (r.paid, r.spin, r.next, r.taken_off) = (r.dist, 0.0, 0, takeoff);
        }
        let (points, _) = self.pay_piece(acc, bonus, rail, named, [piece.spin, 0.0], held);
        if takeoff {
            self.press_to = piece.kind;
        }
        let _ = board;
        Some(Landing::Clean(points, named.name()))
    }

    /// A rail spin (`rail_spin`, `0x132060`): a quarter turn of the grind
    /// stance with its anim; through stance 2 the stance flag sets or
    /// clears (the grind blend changing sides with it); the spin total
    /// ± π/2 scored as a spin, the rail kind now the new stance.
    fn rail_spin(&mut self, board: &mut Board, negative: bool) {
        let (Some(g), Some(piece)) = (board.rail.as_mut(), self.rail.as_mut()) else { return };
        // (next stance, anim, the stance flag after, if it changes)
        // (next stance, anim, the stance flag after, if it sets it, and the
        // controller's root: `math_sincos(−a / 2)` about Z, [`Root::turn`])
        use crate::anim::Root;
        use std::f32::consts::PI;
        let (stance, anim, flag, root) = match (negative, g.stance) {
            (true, 1) => (3, 0x31, None, Root::turn(-FRAC_PI_2)),
            (true, 3) => (2, 0x33, Some(true), Root::turn(PI)),
            (true, 2) => (4, 0x35, Some(false), Root::turn(FRAC_PI_2)),
            (true, _) => (1, 0x36, None, Root::turn(0.0)),
            (false, 1) => (4, 0x32, None, Root::turn(FRAC_PI_2)),
            (false, 4) => (2, 0x36, Some(true), Root::turn(PI)),
            (false, 2) => (3, 0x34, Some(false), Root::turn(-FRAC_PI_2)),
            (false, _) => (1, 0x33, None, Root::turn(0.0)),
        };
        g.stance = stance;
        piece.kind = stance;
        piece.spin += if negative { -FRAC_PI_2 } else { FRAC_PI_2 };
        piece.anim = Some((anim, 0.0));
        // The controller's root set (what plays keeps its own); through
        // stance 2 the stance flag and the controller's mirror set as said,
        // the grind blend (`+0x238`, `+0x240`) negated whatever they were.
        board.anim.roots.push(crate::anim::RootOp { flag: board.stance(), turn: None, controller: root, turned: flag });
        if let Some(flag) = flag {
            if board.stance() != flag {
                board.switch = !board.switch;
            }
            board.smooth.grind_lean.value = -board.smooth.grind_lean.value;
            board.smooth.grind_lean.target = -board.smooth.grind_lean.target;
        }
    }

    /// A message for the HUD ([`Post::Show`]).
    fn show(&mut self, id: u8, duration: f32, points: i32, value: i32) {
        self.posts.push(Post::Show { id, duration, points, value });
    }

    /// "Wrong Way!" for 1.5 s (`0x11A088`, from `rider_reset_to_path`
    /// with kind 1 or 4: off the course).
    pub fn wrong_way(&mut self) {
        self.show(msg::WRONG_WAY, 1.5, 0, 0);
    }

    /// A timed checkpoint the back end let through (`trick_checkpoint`,
    /// `0x1194C0`, after `gamemode_checkpoint` said yes): message 0x29 for
    /// 2.5 s with the seconds it added, and for a local human
    /// (`Rider+0x874` and `+0x87C`: every player the port's race has) the
    /// announcer's line, `arcade_checkpoint_line(…, 1)`
    /// ([`TrickSound::Checkpoint`]). Its return to the meter is 0.
    pub fn checkpoint(&mut self, seconds: u32) {
        self.show(msg::CHECKPOINT, 2.5, seconds as i32, 0);
        self.posts.push(Post::Sound(TrickSound::Checkpoint));
    }

    /// Another rider punched into a crash (`0x119400`, from
    /// `rivalry_punch_crash`, on the puncher's tricks): its message, 1.5 s,
    /// and its return, 1.0, to the meter (`rider_meter_add` with kind 2,
    /// which a race's mask 0x1F takes): a knockdown fills the meter.
    pub fn knockdown(&mut self) {
        self.stats.knockdowns += 1;
        self.show(msg::KNOCKDOWN, 1.5, 0, 0);
        self.meter_add(1.0, gain::KNOCKDOWN);
    }

    /// The run's statistics so far (`trick+0xFC`, what `score_submit`
    /// copies at the finish).
    pub fn run_stats(&self) -> RunStats {
        RunStats { uber_tricks: self.ubers_total, ..self.stats }
    }

    /// `trick_stats_reset` (`0x1175B8`): the run's statistics cleared (the
    /// 0xAC bytes from `trick+0xFC`, the Ubers' total among them, and the
    /// best sequence's points −1).
    pub fn stats_reset(&mut self) {
        (self.stats, self.ubers_total) = (RunStats::default(), 0);
    }

    /// What the HUD's feed (`trick_hud_tick`) reads of the sequence: its
    /// points so far (`0x117948`), its bonus (`trick+0x1C`, `0x117908`) and
    /// milestones (`+0x84`).
    pub fn hud_points(&self) -> (u32, u32, u32) {
        let milestones = self.bonus + self.rail.map_or(0, |r| r.bonus) + self.press_piece.map_or(0, |p| p.bonus) + self.uber_grind.map_or(0, |u| u.carried_bonus);
        (self.points_so_far(self.sequence_acc()), points_of(self.extra), milestones)
    }

    /// The accumulator as the game holds it (`trick+0x14`): the port keeps
    /// a rail's, a press's and an Uber grind's shares in their pieces until
    /// they're paid, and the jump's in [`Tricks::acc`].
    pub fn sequence_acc(&self) -> f32 {
        self.acc + self.rail.map_or(0.0, |r| r.acc()) + self.press_piece.map_or(0.0, |p| p.acc()) + self.uber_grind.map_or(0.0, |u| u.carried + u.held * UBER_GRIND_ACC)
    }

    /// The combo (`trick+0x9C`, `+0xA0`, `+0xA4`): tricks, pot and timer.
    pub fn hud_combo(&self) -> (u32, u32, f32) {
        (self.combo.0, self.combo.1, self.combo_timer)
    }

    /// The Ubers ended this sequence (`trick+0x54`) and whether one is under
    /// way (`+0x5C`: an Uber's trick held, or an Uber grind).
    pub fn hud_ubers(&self) -> (u8, bool) {
        (self.ubers, self.held.is_some_and(|id| id >= FIRST_UBER) || self.uber_grind.is_some())
    }

    /// `trick_sequence_bank`'s messages (`0x11A7A8`), each for 1.5 s in
    /// place of what it sums: the sequence's points, the combo's pot, and
    /// the bonuses (the milestones' and the rail's).
    fn bank_messages(&mut self) {
        let points = self.points_so_far(self.acc);
        if points > 0 {
            self.posts.push(Post::Clear(1));
            self.show(msg::BANKED, 1.5, points as i32, 0);
        }
        if self.combo.1 > 0 {
            self.posts.push(Post::Clear(3));
            self.show(msg::BANKED_COMBO, 1.5, self.combo.1 as i32, 0);
        }
        let bonus = self.bonus + points_of(self.extra);
        if bonus > 0 {
            self.posts.extend([2].into_iter().chain(msg::BIG_AIR..=msg::LONG_GRAB).map(Post::Clear));
            self.show(msg::BANKED_BONUS, 1.5, bonus as i32, 0);
        }
        self.posts.push(Post::Clear(4));
    }

    /// Placed on the path after a reset (`0x119368`, from `0x12F398`): the
    /// sequence's points so far are banked (`0x11A7A8`), the sequence and
    /// the combo end unpaid, and the meter loses a tenth of itself (seven
    /// tenths for a reset by request, kind 0).
    pub fn reset_to_path(&mut self, kind: u8) {
        self.bank_messages();
        self.reset_banked += points_of(self.acc);
        (self.acc, self.bonus, self.extra) = (0.0, 0, 0.0);
        self.combo_reset();
        let share = if kind != 0 { -0.1 } else { -0.7 };
        self.meter_add(self.meter * share, gain::TRICK);
    }

    /// What `rider_place` (`0x11D660`) clears of the rider's words the
    /// port keeps here: the air tilt's shares and the prewind, their aims
    /// and rates (`+0x28C`–`+0x2B8`), and a reaction asked for and not yet
    /// started (`+0x358` 0, `+0x354` −1). For a reset's and a teleport's
    /// placing (a restart makes the tricks anew).
    pub fn placed(&mut self) {
        self.rotation.clear_shares();
        self.prewind = Prewind::default();
        self.reaction = None;
    }

    /// A teleport (`rider_teleport`: `trick_reset_to_path(1)`, its meter
    /// share unused, as the finish's): the sequence banked apart, the
    /// sequence and the combo ended unpaid.
    pub fn teleported(&mut self) {
        self.finish();
    }

    /// Into the finish state (its entry calls `0x119368` too, its meter
    /// share left unused): the sequence's points banked apart, as a
    /// reset's (`trick+0x1A4`, not the score), the sequence and the combo
    /// ended unpaid.
    pub fn finish(&mut self) {
        self.bank_messages();
        self.reset_banked += points_of(self.acc);
        (self.acc, self.bonus, self.extra) = (0.0, 0, 0.0);
        // `trick_sequence_reset` (`0x117838`) clears the pressed end
        // (+0x28), its time (+0x2C), spin and milestones, without paying it.
        self.press_piece = None;
        // The same reset clears the rail distance (+0x24 = -1).
        self.rail = None;
        self.combo_reset();
    }

    /// A crash (`0x10EB30`, its trick side `0x119B08`): the meter loses a
    /// quarter if the jump had points, and the sequence and the combo end
    /// unpaid.
    /// `puff` is the caller's record, whose place, normal and strength the
    /// crash asks a snow puff with (`0x111AA0` at `0x10EC04`).
    fn crash(&mut self, board: &mut Board, anim: u16, puff: PuffAsk) {
        board.outbox.puffs.push(puff);
        self.crash_trick_side(false);
        board.start_crash(anim);
    }

    /// A knock's crash (`rider_knock`'s `rider_crash` with the knocking
    /// rider, `0x107E70`): the trick side as any crash's, counted as
    /// knocked and with message 0x2D ([`crate::rivals`] starts the crash).
    pub fn knocked_crash(&mut self) {
        self.crash_trick_side(true);
    }

    /// `rider_crash`'s trick side (`0x10EB30`): `trick_crash` (`0x119B08`:
    /// a wipeout counted, `+0x124`, or with a knocking rider `+0x12C` and
    /// message 0x2D for 1.5 s; the sequence's points banked as lost,
    /// `0x11A7A8`; the sequence and the combo reset), the crowd's reaction
    /// by its return, and the meter's quarter lost if the jump had points.
    fn crash_trick_side(&mut self, knocked: bool) {
        if knocked {
            self.stats.knocked += 1;
            self.show(msg::KNOCKED, 1.5, 0, 0);
        } else {
            self.stats.wipeouts += 1;
        }
        self.bank_messages();
        self.stats.crash_points = self.stats.crash_points.wrapping_add(self.points_so_far(self.sequence_acc()));
        let severity = self.crash_severity();
        self.posts.push(Post::Sound(TrickSound::Crashed(severity)));
        if self.acc > 0.0 {
            self.meter_add(-0.25, gain::TRICK);
        }
        self.combo_reset();
    }

    /// `trick_crash`'s return (`0x119B08`), the crash's severity for the
    /// crowd: −0.25 when the sequence had points, else 0.
    pub fn crash_severity(&self) -> f32 {
        if self.acc > 0.0 { -0.25 } else { 0.0 }
    }

    /// The crash a wall hit starts, if it's hard enough (`0x105D98`), with
    /// the rider's frame as drawn. In the air the board's touchdown comes
    /// first in the post-step (`air_touchdown`), so the body meets only what
    /// the board didn't land on.
    fn wall_crash(&self, board: &Board, events: &Events, into: f32, rand: &mut crate::rand::Rand) -> Option<u16> {
        // `rider_hit_wall` judges by the drawn rider's matrix (without a
        // pose, the frame turned by the air's rotation).
        let ([spin, flip], share) = if board.grounded { ([0.0; 2], 0.0) } else { (self.rotation.drawn(), self.rotation.share) };
        let axes = board.posed.model_rot.map_or_else(|| Axes::drawn(board.heading, board.normal, spin, flip, share), Axes::model);
        // All Uber-grind records (0xD5–0xF4) are category 0x15;
        // `rider_hit_wall` (0x105D98) has no marker safety gate here.
        let grabbing = if self.uber_grind.is_some() {
            Grabbing::Uber
        } else {
            match self.anim {
                Some(a) if a.kind == GrabKind::Uber => Grabbing::Uber,
                Some(_) => Grabbing::Grab,
                None => Grabbing::No,
            }
        };
        let hit = crash::Hit { normal: events.wall_normal, into, height: events.wall_height };
        // The air's rules in physics mode 1 only (a rail's hits take the
        // ground's, the tick it lets go too: [`Board::post_mode`]); the
        // ground's factor from the frame's up (`+0x1C8`).
        let airborne = board.post_mode() == crate::board::Mode::Air;
        crash::wall_anim(&axes, board.up.z, &hit, board.speed(), airborne, grabbing, rand)
    }

    /// Takes meter for a step of boost (`rider_boost`; none at trick level
    /// 10, nor while a speed boost runs, `Rider+0x2E8`); false (no boost)
    /// when it's empty.
    pub fn boost(&mut self, t: &TrickTuning, dt: f32) -> bool {
        self.boost_free(t, dt, false)
    }

    /// [`Tricks::boost`], free while `speed_boost` (a pad's) runs.
    pub fn boost_free(&mut self, t: &TrickTuning, dt: f32, speed_boost: bool) -> bool {
        if self.meter <= 0.0 {
            return false;
        }
        if self.level <= 9 && !speed_boost && self.rules.drain != drain::FULL {
            self.meter = (self.meter - t.boost_drain * dt).max(0.0);
        }
        true
    }

    /// `rider_meter_add` (`0x10E098`): the meter within 0–1. Filled by a
    /// gain, the trick level is at least 1 and, below 10, its timer runs at
    /// least 20 s more; a loss below level 10 stops the timer.
    /// A trick multiplier picked up (native 27 kind 3, `0x10E830`, in the
    /// air or on a rail: `trick_multiplier` `0x119448`, which also counts
    /// it at `+0x130`, read by nothing ported): above the
    /// sequence's multiplier it becomes it, message 4 held with it; the
    /// meter gains nothing (`rider_meter_add` of 0); the sound either way.
    pub fn multiplier_pickup(&mut self, value: f32) {
        if self.multiplier.max(1.0) < value {
            self.posts.push(Post::Hold { id: msg::MULTIPLIER, p: 0.0, points: Some(value as i32), value: 0 });
            self.multiplier = value;
        }
        self.posts.push(Post::Sound(TrickSound::Effect { kind: 2, amount: value }));
    }

    /// Points picked up (native 27 kind 6, `0x10E8B8` → `trick_add_points`
    /// `0x119608`): the value × the points scale, rounded, into
    /// the score with the landing's message (0x23, 2.5 s) and the pop (0.7
    /// s); the meter gains nothing; the sound.
    pub fn add_points(&mut self, value: f32) {
        let points = (value * self.scale() + 0.5) as i32;
        // In World Circuit's free ride money instead (`trick_reward(1,
        // min(points / 500, 20))`).
        if self.free_ride_money {
            self.reward(1, (points / 500).min(20));
        } else {
            self.show(msg::LANDED, 2.5, points, 0);
            self.show(msg::POP, 0.7, points, 0);
        }
        self.score = self.score.wrapping_add(points);
        self.posts.push(Post::Sound(TrickSound::Effect { kind: 3, amount: 1.0 }));
    }

    /// `trick_reward` (`0x119EF8`)'s messages, `kind` 3 (a collectable,
    /// from `rider_collectible_found` `0x10F338`) with `count` the money
    /// (`econ_collectible_value`): nothing for 0 or while a replay plays
    /// (the race's `+0x28` 1–9, the caller's); the pop (0x18, 0.7 s,
    /// `gp−0x79FC`) with it, then by the kind 0x2F (0), 0x2E (1), 0x30 (2,
    /// with the combo's count) at 2.5 s, or 0x31 (3) at 1.5 s with it as its
    /// value too ("Collect +%s"). The character's credit (`msg_earnings_pass`,
    /// `reward_pay_rider`) is the caller's: kinds 0–2, from the tricks
    /// themselves, kept in [`Tricks::earned`] for it.
    pub fn reward(&mut self, kind: u8, count: i32) {
        if count == 0 {
            return;
        }
        if kind <= 2 {
            self.earned.push(count);
        }
        self.show(msg::POP, 0.7, count, 0);
        match kind {
            0 => self.show(0x2F, 2.5, count, 0),
            1 => self.show(0x2E, 2.5, count, 0),
            2 => self.show(0x30, 2.5, count, self.combo.0 as i32),
            3 => self.show(msg::COLLECT, 1.5, count, count),
            _ => {}
        }
    }

    /// A Big Challenge started (`trick_mission_started` `0x11A0E0`):
    /// message 0x1A, 1 s.
    pub fn mission_started(&mut self) {
        self.show(0x1A, 1.0, 0, 0);
    }

    /// A Big Challenge done (`trick_mission_done` `0x11A110`): message
    /// 0x1B, 1.5 s, with its money, then `trick_reward(4, money)` (the pop;
    /// the pay is the caller's).
    pub fn mission_done(&mut self, money: i32) {
        self.show(0x1B, 1.5, money, 0);
        self.reward(4, money);
    }

    /// A peak challenge's split as the run passes a station: message 0x2A
    /// (`trick_split_time` `0x1195A8`: the seconds over the split) or 0x2B
    /// (`trick_split_points` `0x1195D8`: the points over it), 5 s, as its
    /// points ([`Split`]).
    pub fn split(&mut self, split: Split) {
        match split {
            Split::Time(s) => self.show(0x2A, 5.0, s, 0),
            Split::Points(p) => self.show(0x2B, 5.0, p, 0),
        }
    }

    /// The points scale (`trick+0x1C4`, set by `rider_apply_cheats`
    /// `0x12B498`): 0.5 with the player's half points handicap (the
    /// bragging rights' bit 2), else 1. Read only by the points so far
    /// (`0x117948`), the scored points (`0x117990`), the milestones
    /// (`0x119210`) and the scripts' awards (`0x119608`).
    pub fn scale(&self) -> f32 {
        points_scale(&self.rules)
    }

    /// `trick_points_so_far` (`0x117948`): the points scale × the
    /// accumulator × 10,000 + 5, down to tens.
    fn points_so_far(&self, acc: f32) -> u32 {
        points_of(self.scale() * acc)
    }

    /// `trick_set_base` (`0x117520`, the cheats' starting points, the
    /// bragging rights' start in a hole): the run score moves with the new
    /// base (`+0x198` += base − `+0x1C8`); the base kept (`+0x1C8`), which
    /// `trick_stats_reset` (`0x1175B8`) puts the score back to.
    pub fn set_base(&mut self, base: i32) {
        self.score = self.score.wrapping_add(base.wrapping_sub(self.base));
        self.base = base;
    }

    /// A meter gain from the world (native 27 kind 4: `rider_meter_add`
    /// with kind 8, which a race's mask takes).
    pub fn world_meter(&mut self, amount: f32) {
        self.meter_add(amount, gain::WORLD);
    }

    ///
    /// Nothing with the meter frozen (drain mode 3, No Boost); a gain of a
    /// `kind` outside the rider's mask (`+0xB28`, [`gain`]; KO Boost Only's
    /// 2) is dropped; a full meter raises the level only while the rider may
    /// (`+0xB2C` bit 0, cleared by No Uber Tricks).
    fn meter_add(&mut self, amount: f32, kind: u32) {
        if self.rules.drain == drain::FROZEN || amount == 0.0 || (amount > 0.0 && kind & self.rules.mask == 0) {
            return;
        }
        self.posts.push(Post::Sound(TrickSound::MeterChanged));
        self.meter = (self.meter + amount).clamp(0.0, 1.0);
        if self.meter == 1.0 && amount > 0.0 && self.rules.uber & 1 != 0 {
            if self.level_timer == 0.0 {
                self.ask(reaction::METER);
            }
            self.level = self.level.max(1);
            if self.level <= 9 {
                self.level_timer = self.level_timer.max(20.0);
            }
        } else if amount < 0.0 && self.level <= 9 {
            self.level_timer = 0.0;
        }
    }

    /// `rider_meter_tick` (`0x1200D0`): the trick level's timer runs down,
    /// but not out in the air; at level 10 the meter stays full and, when
    /// the minute is up, the level drops to 5 with 20 s more. Otherwise by
    /// the drain mode: a race's (1) drains slowly, Leak Adrenaline's (2)
    /// faster, neither at the gate (state 6, `at_gate`); Unlimited Boost's
    /// (0) keeps the meter full, No Boost's (3) leaves it. In the tick's
    /// checks (`rider_tick_checks`), after the state step and before the
    /// physics.
    pub fn meter_tick(&mut self, airborne: bool, at_gate: bool, t: &TrickTuning, dt: f32) {
        if self.level_timer > 0.0 {
            self.level_timer = if airborne && self.level_timer <= dt { dt } else { (self.level_timer - dt).max(0.0) };
            if self.level_timer == 0.0 {
                self.ask(reaction::LEVEL_OVER);
            }
        }
        if self.level == 10 {
            self.meter = 1.0;
            if self.level_timer == 0.0 {
                (self.level, self.level_timer) = (5, 20.0);
            }
            return;
        }
        let rate = match self.rules.drain {
            drain::FULL => {
                self.meter = 1.0;
                return;
            }
            drain::RACE => t.meter_decay,
            drain::LEAK => t.meter_leak,
            _ => return,
        };
        if !at_gate {
            self.meter = (self.meter - rate * dt).max(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    /// A checkpoint taken: message 0x29 for 2.5 s with its seconds, and the
    /// announcer's line (`trick_checkpoint`).
    #[test]
    fn a_checkpoint_shows_its_seconds() {
        use super::*;
        let mut t = Tricks::default();
        t.checkpoint(15);
        assert_eq!(t.posts, [Post::Show { id: 0x29, duration: 2.5, points: 15, value: 0 }, Post::Sound(TrickSound::Checkpoint)]);
    }

    /// The run's statistics: a knockdown counts (`trick_knockdown`), a
    /// combo of more than one trick paid keeps its length (`trick_combo_end`)
    /// and a trick held adds its time to the sequence's (`trick_end`).
    #[test]
    fn run_stats_count() {
        use super::*;
        let mut t = Tricks::default();
        t.knockdown();
        t.combo = (3, 500);
        t.combo_end();
        t.combo = (2, 100);
        t.combo_end();
        t.held_for = Some(0.5);
        t.trick_end(0);
        let s = t.run_stats();
        assert_eq!((s.knockdowns, s.best_combo), (1, 3));
        assert_eq!((s.combo_tricks, s.largest_pot), (5, 500));
        assert_eq!(t.held_total, 0.5);
        assert_eq!(t.grab_ends, 1);
        // A sequence's record: 2,600 points rate 2; a spin of 1.4 turns
        // (504°) is 540, a flip of −0.4 turns (−144°) −180, both positive.
        let d = Descriptor([1, 2]);
        t.sequence_record(2_600, d, [1.4 * TAU, -0.4 * TAU]);
        t.sequence_record(900, Descriptor([3, 4]), [0.0, 0.0]);
        let s = t.run_stats();
        assert_eq!((s.spin_degrees, s.flip_degrees, s.grabs), (540, 180, 2));
        assert_eq!(s.by_rating, [1, 0, 1, 0, 0, 0]);
        assert_eq!(s.best_sequence, Some((2_600, d)));
        t.stats_reset();
        assert_eq!(t.run_stats(), RunStats::default());
    }

    /// In World Circuit's free ride a combo pays money (`trick_combo_end`'s
    /// `trick_reward(2, min(pot / 500, 20))`) in place of its messages, the
    /// score still taking the pot; outside it, none.
    #[test]
    fn free_ride_combos_pay_money() {
        use super::*;
        let mut t = Tricks { free_ride_money: true, ..Tricks::default() };
        t.combo = (3, 12_345);
        t.combo_end();
        assert_eq!((t.earned.as_slice(), t.score), (&[20][..], 12_345));
        assert!(t.posts.iter().any(|p| matches!(p, Post::Show { id: 0x30, points: 20, value: 3, .. })));
        let mut t = Tricks { combo: (3, 1_000), ..Tricks::default() };
        t.combo_end();
        assert!(t.earned.is_empty());
    }

    #[test]
    fn uber_grind_touchdown_is_unsafe_in_every_phase_until_the_state_leaves() {
        use super::*;
        for (which, grind) in UBER_GRINDS.iter().enumerate() {
            let world = crate::collide::Builder::default().build(2000.0);
            let mut rand = crate::rand::Rand::default();
            let before = rand;
            // The start, the hold (or the held pose) and the end: no marker 3.
            for (phase, anim) in [(0, 0xD5), (1, 0xD9), (1, 0xDA), (2, 0xDC)] {
                let mut board = Board::spawn(&world, Vec3::ZERO, Vec3::X);
                let mut tricks = Tricks { uber_grind: Some(UberGrind {
                    which, phase, anim: anim + 8 * which as u16,
                    anim_time: 0.0, rate: 1.0, from: 0, held: 0.0, carried: 0.0, carried_bonus: 0,
                }), ..Tricks::default() };
                assert_eq!(tricks.touch_down(&mut board, 0.0, None, false, 0, &mut rand), Some(Landing::Wipeout));
                assert_eq!(board.crash.as_ref().unwrap().anim, 0x169);
                assert_eq!(rand, before);
            }

            let mut board = Board::spawn(&world, Vec3::ZERO, Vec3::X);
            let mut tricks = Tricks { uber_grind: Some(UberGrind {
                which, phase: 2, anim: 0xDC + 8 * which as u16,
                anim_time: f32::from(grind.end.2) / 30.0,
                rate: 1.0, from: 0, held: 0.0, carried: 0.0, carried_bonus: 0,
            }), ..Tricks::default() };
            tricks.uber_grind_step(&mut board, &TrickInput::default(), DT);
            assert!(tricks.uber_grind.is_none());
            assert_ne!(tricks.touch_down(&mut board, 0.0, None, false, 0, &mut rand), Some(Landing::Wipeout));
            assert!(board.crash.is_none());
        }
    }

    #[test]
    fn uber_grind_wall_category_has_no_marker_gate_but_keeps_physics_gates() {
        use super::*;
        let world = crate::collide::Builder::default().build(2000.0);
        let mut board = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        let mut rand = crate::rand::Rand::default();
        let before = rand;
        for phase in 0..=2 {
            let tricks = Tricks { uber_grind: Some(UberGrind {
                which: 0, phase, anim: 0xD5 + if phase == 2 { 7 } else { 0 },
                anim_time: 0.0, rate: 1.0, from: 0, held: 0.0, carried: 0.0, carried_bonus: 0,
            }), ..Tricks::default() };
            let floor = Events { wall_normal: Vec3::Z, ..Events::default() };
            board.grounded = false;
            assert_eq!(tricks.wall_crash(&board, &floor, 0.0, &mut rand), Some(0x169));
            assert_eq!(rand, before);
            let side = Events { wall_normal: Vec3::Y, ..Events::default() };
            assert_eq!(tricks.wall_crash(&board, &side, 0.0, &mut rand), None);
            board.grounded = true;
            assert_eq!(tricks.wall_crash(&board, &floor, 0.0, &mut rand), None);
        }
        assert_eq!(rand, before);
    }

    #[test]
    fn finish_leaves_a_press_without_paying_or_continuing_it() {
        use super::*;
        let world = crate::collide::Builder::default().build(2000.0);
        let mut board = Board::spawn(&world, glam::Vec3::ZERO, glam::Vec3::X);
        board.grounded = true;
        board.finished = true;
        let p = Press::start(&mut board, true);
        board.smooth.press_hold.value = 1.0;
        board.smooth.press_depth.value = 1.0;
        board.smooth.pressing = true;
        let mut tricks = Tricks { press: Some(p), press_piece: Some(PressPiece { kind: 1, time: 4.0, ..PressPiece::default() }), acc: 0.1, score: 500, ..Tricks::default() };
        assert!(tricks.state_input(&mut board, &Input { jump: true, ..Input::default() }, &TrickInput { press: [0.0, 1.0], ..TrickInput::default() }, 1.0 / 60.0).is_none());
        board.smooth.in_press = tricks.in_press_state();
        assert!(board.step(&Input::default(), &world, &crate::board::Tuning::default(), 1.0 / 60.0).finishing);
        assert_eq!(board.press, 0);
        assert!(tricks.press.is_some());
        let s = board.smooth.clone();
        assert_eq!((s.press_hold.target, s.press_depth.target), (0.0, 0.0));
        assert_eq!((s.press_hold.value, s.press_depth.value), (crate::fpu::fsub(1.0, 1.0 / 60.0), crate::fpu::fsub(1.0, 1.0 / 30.0)));
        board.finish = Some(crate::board::Finish { phase: 0, braking: false, turning: None, standing: 0.0, rate: 1.0 });
        tricks.finish();
        assert_eq!((tricks.score, tricks.reset_banked), (500, 1000));
        assert!(tricks.press_piece.is_none());
        assert!(tricks.press_step(&mut board, &Events::default(), 1.0).is_none());
        tricks.state_input(&mut board, &Input::default(), &TrickInput::default(), 1.0 / 60.0);
        board.smooth_press_stall();
        assert!(board.smooth.press_hold.value < s.press_hold.value);
        board.finish = None;
        tricks.state_input(&mut board, &Input::default(), &TrickInput::default(), 1.0 / 60.0);
        assert!(tricks.press.is_none());
    }

    #[test]
    fn a_press_on_a_rail_pays_the_rails_share_with_it() {
        use super::*;
        let world = crate::collide::Builder::default().build(2000.0);
        let board = Board::spawn(&world, glam::Vec3::ZERO, glam::Vec3::X);
        // `0x119A38`: one accumulator, the rail's 120 m and its milestones
        // with the press's 4 s; the rail goes on from its distance with its
        // milestones' index cleared.
        let rail = RailPiece { kind: 1, dist: 12000.0, next: 2, bonus: 4000, ..RailPiece::default() };
        let mut tricks = Tricks { rail: Some(rail), press_piece: Some(PressPiece { kind: 1, time: 4.0, on_rail: true, ..PressPiece::default() }), ..Tricks::default() };
        assert!(matches!(tricks.press_end(&board, false), Some(Landing::Clean(10400, _))));
        let r = tricks.rail.unwrap();
        assert_eq!((r.paid, r.next, r.bonus, r.acc()), (12000.0, 0, 0, 0.0));
        let mut posts = Vec::new();
        let mut next = r.next;
        assert_eq!(milestones(r.dist, &RAIL_MILESTONES, &mut next, &mut posts, msg::LONG_RAIL, 1.0), 1000);
    }

    #[test]
    fn a_crash_counts_its_sequence_points_as_lost() {
        use super::*;
        // `trick_crash` (`0x119B08`): `+0x1A0` += `trick_sequence_bank`'s
        // points so far, the jump's and a rail's share alike.
        let mut tricks = Tricks { acc: 0.1, rail: Some(RailPiece { kind: 1, dist: 1000.0, ..RailPiece::default() }), ..Tricks::default() };
        let lost = tricks.points_so_far(tricks.sequence_acc());
        assert_eq!(lost, 1500);
        tricks.knocked_crash();
        assert_eq!(tricks.stats.crash_points, lost);
    }

    #[test]
    fn a_press_ended_on_the_snow_starts_the_combo_timer_and_a_takeoff_does_not() {
        use super::*;
        let world = crate::collide::Builder::default().build(2000.0);
        let mut board = Board::spawn(&world, glam::Vec3::ZERO, glam::Vec3::X);
        board.grounded = true;
        // `0x119A38` on the snow: the sequence's points start the timer.
        let mut tricks = Tricks { press_piece: Some(PressPiece { kind: 1, time: 4.0, ..PressPiece::default() }), ..Tricks::default() };
        assert!(tricks.press_end(&board, false).is_some());
        assert_eq!(tricks.combo_timer, 1.5);
        // `trick_takeoff_end` with the press in the sequence: it waits.
        let mut tricks = Tricks { press_piece: Some(PressPiece { kind: 1, time: 4.0, ..PressPiece::default() }), ..Tricks::default() };
        assert!(tricks.press_end(&board, true).is_some());
        assert_eq!(tricks.combo_timer, -1.0);
    }

    #[test]
    fn a_crouch_switch_smooths_the_kept_prewind_before_settling_next_tick() {
        use super::*;
        let world = crate::collide::Builder::default().build(2000.0);
        let mut board = Board::spawn(&world, glam::Vec3::ZERO, glam::Vec3::X);
        board.grounded = true;
        board.charge = 1.0;
        board.anim.turning = Some(0.0);
        let mut tricks = Tricks { prewind: Prewind { value: [0.5, -0.5], target: [1.0, -1.0], rate: [0.1; 2], stepped: false }, ..Tricks::default() };
        let mut rand = crate::rand::Rand::default();
        let ev = Events { crouch_switched: true, ..Events::default() };
        tricks.step(&mut board, &ev, &TrickInput::default(), 1.0 / 60.0, &mut rand);
        assert!(tricks.prewind.value[0] > 0.5 && tricks.prewind.value[1] < -0.5);
        assert_eq!(tricks.prewind.target, [1.0, -1.0]);
        assert_eq!(tricks.prewind.rate, [0.1; 2]);
        let before = tricks.prewind.value;
        tricks.step(&mut board, &Events::default(), &TrickInput::default(), 1.0 / 60.0, &mut rand);
        assert_eq!(tricks.prewind.target, [0.0; 2]);
        assert!(tricks.prewind.value[0] < before[0] && tricks.prewind.value[1] > before[1]);
    }

    #[test]
    fn the_dpad_against_the_rotation_makes_modifiers() {
        use super::modifier;
        use std::f32::consts::FRAC_PI_2;
        // Spinning right, the D-pad held left: STALLED!, 1 on the pure spin.
        assert_eq!(modifier([1.0, 0.0], [-1.0, 0.0]), Some(("STALLED!", 1)));
        // A pure front flip held down: STALLED!, 5.
        assert_eq!(modifier([0.0, 1.0], [0.0, -1.0]), Some(("STALLED!", 5)));
        // A spin of 90° with some flip, the D-pad across: OFF-AXIS!, 3.
        assert_eq!(modifier([FRAC_PI_2, 0.5], [-1.0, 1.0]), Some(("OFF-AXIS!", 3)));
        // Spin and flip together, the D-pad nearly along: LATE SPIN! on the
        // spin's axis, LATE FLIP! on the flip's.
        assert_eq!(modifier([1.0, 1.0], [1.0, 0.0]), Some(("LATE SPIN!", 1)));
        assert_eq!(modifier([1.0, 1.0], [0.0, 1.0]), Some(("LATE FLIP!", 2)));
        // Along the rotation, let go, or not rotating: none.
        assert_eq!(modifier([1.0, 0.0], [1.0, 0.0]), None);
        assert_eq!(modifier([1.0, 0.0], [0.0, 0.0]), None);
        assert_eq!(modifier([0.0, 0.0], [1.0, 0.0]), None);
    }

    use super::*;
    use crate::board::{Input, Tuning};
    use crate::collide::Builder;
    use glam::Vec3;

    #[test]
    fn an_uber_grind_holds_while_its_button_does_and_raises_the_level() {
        let mut rand = crate::rand::Rand::default();
        use crate::rail::{Rail, Rails};
        let h = 100_000.0;
        let mut b = Builder::default();
        b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let mut w = b.build(2000.0);
        w.rails = Rails::new(vec![Rail::new("rail".into(), 0, vec![Vec3::new(0.0, 0.0, 50.0), Vec3::new(40_000.0, 0.0, 50.0)])]);
        let t = Tuning::default();
        let mut board = Board::spawn(&w, Vec3::new(-50.0, 0.0, 150.0), Vec3::X);
        (board.grounded, board.pos, board.vel) = (false, Vec3::new(100.0, 0.0, 120.0), Vec3::new(1500.0, 0.0, -200.0));
        let mut tricks = Tricks { level: 1, level_timer: 20.0, ..Tricks::default() };
        let mut names = Vec::new();
        for k in 0..240 {
            // The state step (the Uber grind's), the board's, then the rest.
            let held = board.rail.is_some() && k < 150;
            let input = TrickInput { grabs: if held { L1 } else { 0 }, ..TrickInput::default() };
            if let Some(Landing::Clean(_, name)) = tricks.state_input(&mut board, &Input::default(), &input, DT) {
                names.push(name);
            }
            let ev = board.step(&Input::default(), &w, &t, DT);
            if let Some(Landing::Clean(_, name)) = tricks.step(&mut board, &ev, &input, DT, &mut rand) {
                names.push(name);
            }
        }
        assert!(names.iter().any(|n| n.ends_with("Handstand")), "{names:?}");
        assert_eq!(tricks.level, 2);
    }

    fn flat() -> crate::collide::CollisionWorld {
        let mut b = Builder::default();
        let h = 50_000.0;
        b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.build(5000.0)
    }

    /// A fully charged ollie on flat ground: `crouch` is held for the second of
    /// charging, then `air(seconds up)` each step until the landing.
    fn jump(tricks: Tricks, crouch: TrickInput, air: impl Fn(f32) -> TrickInput) -> (Landing, Tricks, Board) {
        let mut rand = crate::rand::Rand::default();
        let (w, t) = (flat(), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1500.0;
        let mut tricks = tricks;
        let charge = Input { jump: true, ..Input::default() };
        for _ in 0..60 {
            let ev = b.step(&charge, &w, &t, DT);
            tricks.step(&mut b, &ev, &crouch, DT, &mut rand);
            // The race takes the crouch's entry after the step.
            b.states.crouch_entered = false;
        }
        fly(&w, b, tricks, air)
    }

    /// From 40 m up, rising at 500 cm/s: 2.7 s of air.
    fn big_air(tricks: Tricks, air: impl Fn(f32) -> TrickInput) -> (Landing, Tricks, Board) {
        let w = flat();
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        (b.pos.z, b.grounded, b.vel) = (4000.0, false, Vec3::new(1500.0, 0.0, 500.0));
        fly(&w, b, tricks, air)
    }

    fn fly(w: &crate::collide::CollisionWorld, mut b: Board, mut tricks: Tricks, air: impl Fn(f32) -> TrickInput) -> (Landing, Tricks, Board) {
        let mut rand = crate::rand::Rand::default();
        let t = Tuning::default();
        for _ in 0..600 {
            let up = b.air_time;
            // The state step (the air state's), then the physics and the rest.
            let input = if b.grounded { TrickInput::default() } else { air(up + DT) };
            if let Some(l) = tricks.state_input(&mut b, &Input::default(), &input, DT) {
                return (l, tricks, b);
            }
            let ev = b.step(&Input::default(), w, &t, DT);
            let input = if b.grounded && ev.landed.is_none() { TrickInput::default() } else { air(up + DT) };
            if let Some(l) = tricks.step(&mut b, &ev, &input, DT, &mut rand) {
                return (l, tricks, b);
            }
        }
        panic!("never landed");
    }

    const DT: f32 = 1.0 / 60.0;
    const RIGHT: TrickInput = TrickInput { spin: 1.0, flip: 0.0, adjust: [0.0; 2], grabs: 0, tweak: false, press: [0.0; 2], ollie: false, air_press: 0, attack: None };
    const DOWN: TrickInput = TrickInput { spin: 0.0, flip: -1.0, adjust: [0.0; 2], grabs: 0, tweak: false, press: [0.0; 2], ollie: false, air_press: 0, attack: None };
    const NONE: TrickInput = TrickInput { spin: 0.0, flip: 0.0, adjust: [0.0; 2], grabs: 0, tweak: false, press: [0.0; 2], ollie: false, air_press: 0, attack: None };

    #[test]
    fn a_clean_spin_scores_and_fills_the_meter() {
        // A spin started in the air, let go to finish its 180, then a grab
        // tapped once the rotation is under way.
        let (landing, tricks, _) = jump(Tricks::default(), NONE, |up| TrickInput {
            spin: if up < 0.2 { 1.0 } else { 0.0 },
            grabs: if (0.25..0.6).contains(&up) { R1 } else { 0 },
            ..NONE
        });
        let Landing::Clean(points, name) = landing else { panic!("{landing:?}") };
        // R1 is Stalefish; a 180 is worth 500, the grab 200 and 400 a second held.
        assert_eq!(name, "BS 180 Stalefish To Fakie");
        assert!(points >= 700, "{points} points");
        assert!((tricks.meter - points as f32 / 10_000.0).abs() < 0.002, "meter {}", tricks.meter);
    }

    #[test]
    fn letting_go_turns_on_to_a_clean_landing() {
        // Prewound, held through the takeoff, then let go: the rider finishes the 180.
        let (landing, _, _) = jump(Tricks::default(), RIGHT, |up| if up < 0.05 { RIGHT } else { NONE });
        assert_eq!(landing, Landing::Clean(500, "BS 180 To Fakie".into()));
    }

    #[test]
    fn a_prewound_flip_starts_at_takeoff() {
        // A full crouch's ollie at speed, 1.2 s of air, finishes it. Held for
        // the first air steps (the step letting the jump go is the first),
        // then let go.
        let (landing, _, _) = jump(Tricks::default(), DOWN, |up| if up < 0.07 { DOWN } else { NONE });
        let Landing::Clean(points, name) = landing else { panic!("{landing:?}") };
        assert_eq!(name, "Back Flip");
        assert!((1700..=1800).contains(&points), "{points}");
    }

    #[test]
    fn a_flip_lands_clean_and_one_held_on_lands_upside_down() {
        let (landing, _, _) = big_air(Tricks::default(), |up| if up < 0.1 { DOWN } else { NONE });
        assert_eq!(landing, Landing::Clean(1800, "Back Flip".into()));
        // Held on, the flip extends past what the air allows.
        let (landing, _, b) = jump(Tricks::default(), NONE, |_| DOWN);
        assert_eq!(landing, Landing::Wipeout);
        assert!(b.crash.is_some());
    }

    #[test]
    fn landing_mid_spin_turns_the_heading() {
        let (landing, _, b) = jump(Tricks::default(), NONE, |_| RIGHT);
        assert!(matches!(landing, Landing::Clean(..)), "{landing:?}");
        // Clockwise from above by the spin's part turn (a 180 rides backwards).
        let off = b.vel.truncate().angle_to(b.heading.truncate());
        assert!(off.abs() > 0.3, "the heading follows the travel: {off}");
    }

    #[test]
    fn a_grab_holds_its_pose_and_must_be_let_go_to_land() {
        // L1 is Method: the trick starts as the hands reach the board.
        let method = |from: f32, to: f32| move |up: f32| TrickInput { grabs: if (from..to).contains(&up) { L1 } else { 0 }, ..NONE };
        let (landing, _, _) = big_air(Tricks::default(), method(0.1, 1.0));
        let Landing::Clean(points, name) = landing else { panic!("{landing:?}") };
        assert_eq!(name, "Method Air");
        // 200 and 400 a second from the pose (0.45 s in) to the release.
        assert!((350..=400).contains(&points), "{points}");
        // Still held at the landing.
        assert_eq!(big_air(Tricks::default(), method(0.1, 9.0)).0, Landing::Wipeout);
        // Let go before the hands got there: nothing.
        assert_eq!(big_air(Tricks::default(), method(0.1, 0.2)).0, Landing::Clean(0, "Air".into()));
    }

    #[test]
    fn a_bump_mid_press_ends_it_scored() {
        let mut rand = crate::rand::Rand::default();
        let (w, t) = (flat(), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let mut tricks = Tricks::default();
        let press = TrickInput { press: [0.0, 0.7], ..NONE };
        for _ in 0..90 {
            tricks.state_input(&mut b, &Input::default(), &press, DT);
            let ev = b.step(&Input::default(), &w, &t, DT);
            tricks.step(&mut b, &ev, &press, DT, &mut rand);
        }
        assert!(tricks.press.is_some() && b.press != 0, "{:?}", tricks.press);
        crate::rivals::bump(&mut b, Vec3::Y, 0.0, &mut rand);
        assert!(b.anim.wobble.is_some());
        let ev = b.step(&Input::default(), &w, &t, DT);
        let landing = tricks.step(&mut b, &ev, &press, DT, &mut rand);
        assert!(matches!(landing, Some(Landing::Clean(p, _)) if p > 0), "{landing:?}");
        assert!(tricks.press.is_none() && b.press == 0);
    }

    #[test]
    fn the_jump_mid_press_ends_it_into_the_crouch() {
        let mut rand = crate::rand::Rand::default();
        let (w, t) = (flat(), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        let mut tricks = Tricks::default();
        let press = TrickInput { press: [0.0, 0.7], ..NONE };
        for _ in 0..90 {
            tricks.state_input(&mut b, &Input::default(), &press, DT);
            let ev = b.step(&Input::default(), &w, &t, DT);
            tricks.step(&mut b, &ev, &press, DT, &mut rand);
        }
        assert!(tricks.press.is_some() && b.press != 0, "{:?}", tricks.press);
        let jump = Input { jump: true, ..Input::default() };
        let landing = tricks.state_input(&mut b, &jump, &press, DT);
        assert!(matches!(landing, Some(Landing::Clean(p, _)) if p > 0), "{landing:?}");
        assert!(tricks.press.is_none() && b.press == 0);
        b.step(&jump, &w, &t, DT);
        assert!(b.charge > 0.0 && b.grounded);
    }

    #[test]
    fn landing_with_the_press_stick_held_lands_into_the_press() {
        let mut rand = crate::rand::Rand::default();
        let (w, t) = (flat(), Tuning::default());
        // A grab, then the press stick held up (the nose) to the touchdown.
        let air = |up: f32| TrickInput { grabs: if (0.25..0.6).contains(&up) { R1 } else { 0 }, press: [0.0, if up > 0.7 { 1.0 } else { 0.0 }], ..NONE }.pad_fields();
        let (landing, mut tricks, mut b) = jump(Tricks::default(), NONE, air);
        let Landing::Clean(_, name) = landing else { panic!("{landing:?}") };
        assert_eq!(name, "Stalefish To Nose Press");
        // Into the press state with its landing anim; the press piece runs.
        let p = tricks.press.expect("into the press");
        assert_eq!((p.phase, p.anim, b.press, b.air.press), (press::Phase::In, 0x1A, 1, 0));
        assert!(tricks.press_piece.is_some_and(|q| q.kind == 1));
        assert_eq!(b.anim.landing_clip, None);
        // Held, it presses in; let go, it lets go and the press scores.
        let held = TrickInput { press: [0.0, 1.0], ..NONE }.pad_fields();
        let mut scored = None;
        for i in 0..120 {
            let input = if i < 60 { held } else { NONE };
            if i == 60 {
                let p = tricks.press.expect("pressed in");
                assert_eq!((p.phase, p.anim), (press::Phase::Hold, 0x1C));
            }
            scored = scored.or(tricks.state_input(&mut b, &Input::default(), &input, DT));
            let ev = b.step(&Input::default(), &w, &t, DT);
            scored = scored.or(tricks.step(&mut b, &ev, &input, DT, &mut rand));
        }
        assert!(matches!(&scored, Some(Landing::Clean(p, name)) if *p > 0 && name == "Nose Press"), "{scored:?}");
        assert!(tricks.press.is_none() && b.press == 0);
    }

    #[test]
    fn a_pivot_still_settling_at_the_touchdown_goes_on_in_the_press() {
        let mut rand = crate::rand::Rand::default();
        let (w, t) = (flat(), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        (b.pos.z, b.grounded, b.vel) = (b.pos.z + 5.0, false, Vec3::new(1000.0, 0.0, -300.0));
        // Off the snow half way round a nose pivot (phase 2).
        let mut p = Press::start(&mut b, true);
        (p.phase, p.anim, b.states.press_entered) = (press::Phase::Air, 0x1D, false);
        b.smooth.press_pivot = crate::lean::Smoothed { value: 0.5, target: 0.5, rate: 0.0 };
        let mut tricks = Tricks { press: Some(p), ..Tricks::default() };
        for _ in 0..10 {
            assert_eq!(tricks.state_input(&mut b, &Input::default(), &NONE, DT), None);
            b.smooth.in_press = tricks.in_press_state();
            let ev = b.step(&Input::default(), &w, &t, DT);
            let landing = tricks.step(&mut b, &ev, &NONE, DT, &mut rand);
            if b.grounded {
                // The touchdown lands into the press it's in: nothing of
                // the pivot scored, the press piece from now.
                assert!(matches!(&landing, Some(Landing::Clean(0, _))), "{landing:?}");
                break;
            }
        }
        assert!(b.grounded && b.press == 1);
        assert!(tricks.press_piece.is_some_and(|q| q.kind == 1 && q.spin == 0.0));
        // Its next step holds again, the pivot where it got to.
        tricks.state_input(&mut b, &Input::default(), &NONE, DT);
        let p = tricks.press.expect("still pressing");
        assert_eq!((p.phase, p.anim), (press::Phase::Hold, 0x1D));
        let pivot = b.smooth.press_pivot;
        assert!(pivot.value > 0.5 && pivot.value < 0.85, "{pivot:?}");
    }

    #[test]
    fn across_a_rail_the_press_stick_spins_but_not_crouching() {
        let spun = |jump: bool| {
            let mut rand = crate::rand::Rand::default();
            let w = flat();
            let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            let grind = crate::board::Grind { rail: 0, s: 0.0, dir: Vec3::X, time: 0.0, tilt: 0.0, share: 0.0, yaw: 0.0, stance: 3, from_air: false };
            (b.rail, b.grounded, b.vel) = (Some(grind), true, Vec3::new(1000.0, 0.0, 0.0));
            let mut tricks = Tricks::default();
            tricks.step(&mut b, &Events::default(), &NONE, DT, &mut rand);
            let input = Input { jump, ..Input::default() };
            tricks.state_input(&mut b, &input, &TrickInput { press: [0.0, 1.0], ..NONE }, DT);
            (b.rail.map(|g| g.stance), b.anim.rail_spin)
        };
        // Stance 3 can't press: `BoardPress` alone spins it, to 1.
        assert_eq!(spun(false), (Some(1), true));
        // Crouching on the rail (state 2) neither presses nor spins.
        assert_eq!(spun(true), (Some(3), false));
    }

    #[test]
    fn a_rail_ridden_upside_down_earns_its_bonus() {
        let rail = |up: Vec3| {
            let mut rand = crate::rand::Rand::default();
            let w = flat();
            let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            let grind = crate::board::Grind { rail: 0, s: 0.0, dir: Vec3::X, time: 0.0, tilt: 0.0, share: 0.0, yaw: 0.0, stance: 1, from_air: false };
            (b.rail, b.grounded, b.normal, b.vel) = (Some(grind), true, up, Vec3::new(1000.0, 0.0, 0.0));
            let mut tricks = Tricks::default();
            for _ in 0..60 {
                tricks.step(&mut b, &Events::default(), &NONE, DT, &mut rand);
            }
            (b.rail, b.grounded) = (None, false);
            tricks.step(&mut b, &Events::default(), &NONE, DT, &mut rand)
        };
        // 10 m: 50 points a metre, and 200 more upside down.
        assert!(matches!(rail(Vec3::Z), Some(Landing::Clean(500, _))), "{:?}", rail(Vec3::Z));
        assert!(matches!(rail(Vec3::NEG_Z), Some(Landing::Clean(2500, _))), "{:?}", rail(Vec3::NEG_Z));
    }

    #[test]
    fn a_held_grab_lays_its_overlay_over_the_pose() {
        let mut rand = crate::rand::Rand::default();
        let (w, t) = (flat(), Tuning::default());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        (b.pos.z, b.grounded, b.vel) = (4000.0, false, Vec3::new(1500.0, 0.0, 500.0));
        let mut tricks = Tricks::default();
        // Layer 1 as the race keeps it: the tricks' doings handed on, the
        // overlays stepped in the anim update.
        let mut clips = crate::anim::Clips::default();
        let mut step = |tricks: &mut Tricks, clips: &mut crate::anim::Clips, grabs: u8| {
            let input = TrickInput { grabs, ..NONE };
            tricks.state_input(&mut b, &Input::default(), &input, DT);
            for cmd in tricks.layer1.drain(..) {
                clips.layer1(cmd, false);
            }
            let ev = b.step(&Input::default(), &w, &t, DT);
            clips.overlays.retain_mut(|o| o.step(DT));
            tricks.step(&mut b, &ev, &input, DT, &mut rand);
            for cmd in tricks.layer1.drain(..) {
                clips.layer1(cmd, false);
            }
        };
        // Method held a second: its pose reached, the hold loop (clip 178) faded in.
        for _ in 0..60 {
            step(&mut tricks, &mut clips, L1);
        }
        let o = clips.overlays[0];
        assert_eq!((o.clip, o.weight, o.out), (178, 1.0, false));
        assert!(clips.layer1_id());
        // Let go: it fades out over a third of a second, the layer free.
        for _ in 0..12 {
            step(&mut tricks, &mut clips, 0);
        }
        assert!(clips.overlays[0].weight > 0.0 && clips.overlays[0].weight < 1.0 && !clips.layer1_id());
        for _ in 0..12 {
            step(&mut tricks, &mut clips, 0);
        }
        assert!(clips.overlays.is_empty());
    }

    #[test]
    fn a_tweak_and_with_a_full_meter_an_uber() {
        let tweak = |up: f32| TrickInput { grabs: if (0.1..1.5).contains(&up) { R1 } else { 0 }, tweak: (0.7..1.5).contains(&up), ..NONE };
        let (landing, _, _) = big_air(Tricks { meter: 0.9, ..Tricks::default() }, tweak);
        let Landing::Clean(_, name) = landing else { panic!("{landing:?}") };
        assert_eq!(name, "FILET O'Stalefish Air");
        let level = Tricks { meter: 1.0, level: 1, level_timer: 20.0, ..Tricks::default() };
        let (landing, after, _) = big_air(level.clone(), tweak);
        let Landing::Clean(points, name) = landing else { panic!("{landing:?}") };
        // Moby's first Stalefish Uber at levels up to 4.
        assert_eq!(name, "Springer Air");
        assert!(points > 1000, "{points}");
        // Landing an Uber raises the trick level.
        assert_eq!(after.level, 2);
        // An ollie is too short to finish one.
        let short = |up: f32| TrickInput { grabs: R1, tweak: up > 0.55, ..NONE };
        assert_eq!(jump(level, NONE, short).0, Landing::Wipeout);
    }

    #[test]
    fn a_full_meter_starts_the_trick_level_and_level_ten_keeps_it_full() {
        let tt = TrickTuning::default();
        let mut tricks = Tricks { meter: 0.95, ..Tricks::default() };
        tricks.meter_add(0.1, gain::TRICK);
        assert_eq!((tricks.meter, tricks.level, tricks.level_timer), (1.0, 1, 20.0));
        // Filled with no level running, the rider reacts (kind 5); not again
        // while it runs.
        assert_eq!(tricks.reaction.take().map(|p| p.kind), Some(crate::reaction::METER));
        tricks.meter_add(0.1, gain::TRICK);
        assert_eq!(tricks.reaction, None);
        // Boost doesn't stop the timer; any other loss does.
        assert!(tricks.boost(&tt, 1.0));
        assert_eq!(tricks.level_timer, 20.0);
        tricks.meter_add(-0.1, gain::TRICK);
        assert_eq!(tricks.level_timer, 0.0);
        // In the air the timer doesn't run out.
        tricks.level_timer = 0.01;
        tricks.meter_tick(true, false, &tt, 1.0 / 60.0);
        assert!(tricks.level_timer > 0.0);
        // Level 10 holds the meter full for its minute, then drops to 5.
        tricks = Tricks { meter: 0.2, level: 10, level_timer: 1.0 / 60.0, ..Tricks::default() };
        tricks.meter_tick(false, false, &tt, 1.0 / 60.0);
        assert_eq!((tricks.meter, tricks.level, tricks.level_timer), (1.0, 5, 20.0));
        // The timer running out is a reaction too (kind 6).
        assert_eq!(tricks.reaction.map(|p| p.kind), Some(crate::reaction::LEVEL_OVER));
        assert_eq!(uber_of(4, 4, 5).map(|u| NAMES[u.trick]), Some("Pommel Me"));
    }

    #[test]
    fn tricks_landed_in_a_row_make_a_combo() {
        let mut tricks = Tricks::default();
        // One trick alone is no combo.
        tricks.combo_add(500);
        assert_eq!(tricks.combo_end(), None);
        // Two in a row pay 0.55 and 0.6 of their points more.
        tricks.combo_add(500);
        tricks.combo_add(500);
        assert_eq!(tricks.combo_end(), Some(Landing::Combo(575, 2)));
        assert_eq!(tricks.score, 575);
    }

    #[test]
    fn the_same_trick_again_scores_less() {
        let mut tricks = Tricks::default();
        for expected in [500, 250, 160] {
            let (landing, after, _) = jump(tricks, RIGHT, |up| if up < 0.05 { RIGHT } else { NONE });
            assert_eq!(landing, Landing::Clean(expected, "BS 180 To Fakie".into()));
            tricks = after;
        }
    }

    #[test]
    fn half_points_and_a_hole() {
        let mut t = Tricks::default();
        t.rules.half_points = true;
        assert_eq!(t.scale(), 0.5);
        // Milestones and awards × 0.5, rounded; the points so far too.
        let (mut next, mut posts) = (0, Vec::new());
        assert_eq!(milestones(8.1, &AIR_MILESTONES, &mut next, &mut posts, msg::BIG_AIR, t.scale()), 2_500);
        assert_eq!(t.points_so_far(0.1234), 620);
        t.add_points(301.0);
        assert_eq!(t.score, 151);
        // The run score follows the base.
        t.set_base(3000);
        assert_eq!(t.score, 3151);
        t.set_base(1000);
        assert_eq!(t.score, 151 + 1000);
    }

    #[test]
    fn milestones_pay_for_long_air() {
        let (mut next, mut posts) = (0, Vec::new());
        assert_eq!(milestones(5.9, &AIR_MILESTONES, &mut next, &mut posts, msg::BIG_AIR, 1.0), 0);
        assert!(posts.is_empty());
        // One a call (`trick_milestone`), even past two.
        assert_eq!(milestones(8.1, &AIR_MILESTONES, &mut next, &mut posts, msg::BIG_AIR, 1.0), 5_000);
        assert_eq!(milestones(8.1, &AIR_MILESTONES, &mut next, &mut posts, msg::BIG_AIR, 1.0), 5_000);
        // Each crossing's message: those showing off, then "BIG AIR" with its
        // bonus and threshold.
        let shown: Vec<_> = posts.iter().filter_map(|p| match p { Post::Show { id, points, value, .. } => Some((*id, *points, *value)), _ => None }).collect();
        assert_eq!(shown, [(msg::BIG_AIR, 5000, 6), (msg::BIG_AIR, 5000, 8)]);
        assert_eq!(milestones(12.0, &AIR_MILESTONES, &mut next, &mut posts, msg::BIG_AIR, 1.0), 10_000);
        assert_eq!(grab_index(L1 | R2).map(|g| NAMES[GRAB_TRICKS[g]]), Some("Stiffy"));
    }

    #[test]
    fn a_combo_posts_its_message_and_the_pop() {
        let mut tricks = Tricks { combo: (3, 1200), ..Tricks::default() };
        assert_eq!(tricks.combo_end(), Some(Landing::Combo(1200, 3)));
        assert_eq!(
            tricks.posts,
            [Post::Show { id: msg::COMBO, duration: 1.5, points: 1200, value: 3 }, Post::Show { id: msg::POP, duration: 0.7, points: 1200, value: 0 }, Post::Clear(msg::COMBO_RUN)]
        );
        // A landing joins a combo: its message held again, the count new.
        tricks.posts.clear();
        tricks.combo_add(500);
        assert_eq!(tricks.posts, [Post::Hold { id: msg::COMBO_RUN, p: 0.0, points: None, value: 1 }]);
        assert_eq!(rating(999), 0);
        assert_eq!(rating(4000), 3);
        assert_eq!(rating(20000), 5);
    }

    #[test]
    fn boost_drains_the_meter() {
        let tt = TrickTuning::default();
        let mut tricks = Tricks { meter: 0.5, ..Tricks::default() };
        let mut boosted = 0;
        for _ in 0..600 {
            boosted += usize::from(tricks.boost(&tt, 1.0 / 60.0));
        }
        let expected = (0.5 / tt.boost_drain * 60.0).round() as usize;
        assert!(boosted.abs_diff(expected) <= 1, "{boosted} vs {expected}");
        assert_eq!(tricks.meter, 0.0);
    }

    #[test]
    fn pickups_score_and_hold_the_highest_multiplier() {
        let mut tricks = Tricks::default();
        tricks.add_points(3000.0);
        assert_eq!(tricks.score, 3000);
        assert!(tricks.posts.contains(&Post::Sound(TrickSound::Effect { kind: 3, amount: 1.0 })));
        // `trick_multiplier` takes a multiplier only above the one held,
        // with the sound either way.
        for value in [2.0, 2.0, 3.0] {
            tricks.multiplier_pickup(value);
        }
        let held = tricks.posts.iter().filter(|p| matches!(p, Post::Hold { id: msg::MULTIPLIER, .. })).count();
        let sounds = tricks.posts.iter().filter(|p| matches!(p, Post::Sound(TrickSound::Effect { kind: 2, .. }))).count();
        assert_eq!((held, sounds, tricks.multiplier), (2, 3, 3.0));
    }
}
