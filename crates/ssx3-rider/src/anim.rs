//! The riders' animation choice and timing (`docs/code/anim.md`): what each
//! rider plays on its layers as the game's states pick it, the crossfades,
//! and where the pose puts the board, which the air touchdown tests
//! (`air_contact`, `0x13A7B0`, through the posed `board_rootg`). The race
//! keeps a rider's [`Anim`] and steps it with the physics; the viewer poses
//! the skeletons from it.

use std::path::Path;

use glam::{Quat, Vec3};
use ssx3_formats::rider::{afl, mpf};

use crate::board::Board;
use crate::trick::Tricks;

/// What the blends read: the rider's lean, −1 (hard left) to 1, as `crate::lean` keeps it:
/// `tilt` (the game's `Rider+0x1F0`) tilts the rider about the board's root
/// bone, and `anim` (`+0x1FC`, trailing it) picks the blend of carving clips.
/// It also carries the brake (`+0x214`, signed by the lean's side), which
/// blends the brake clips.
#[derive(Default, Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Inputs {
    pub tilt: f32,
    /// Air adjustment share used by fading kind-11 instances too.
    pub air_tilt: f32,
    pub anim: f32,
    pub brake: f32,
    /// Riding switch: the clips play mirrored (the game copies `Rider+0x320`
    /// to its controller's mirror flag, `rider_switch_stance`).
    pub mirror: bool,
    /// A punch or block on layer 1 and its hold on layer 0 over it, each
    /// (clip, time, weight), over the spine and arms
    /// ([`crate::rivals::fight_layers`]).
    pub fight: [Option<(usize, f32, f32)>; 2],
    /// The punches and blocks it started over, fading out on layer 1
    /// beneath it (newest first), likewise.
    pub fight_faded: [Option<(usize, f32, f32)>; 2],
    /// Each one's mirror flag as it started ([`crate::rivals::fight_mirrors`]).
    pub fight_mirror: [bool; 2],
    pub fight_faded_mirror: [bool; 2],
    /// Where each started on layer 1's track ([`Clips::next_layer1`]):
    /// the punch or block, then those fading out beneath it.
    pub fight_seq: [u32; 3],
    /// The grind anim's blend (`Rider+0x238`), and a press hold's
    /// (clamp(2 × `+0x274` − 1, ±1)).
    pub grind: f32,
    pub press: f32,
}

/// The game's riding animations: `(clip in basic.afl, blend time into it in s,
/// loops)`. Read from the game (`docs/formats/rider.md` §9): the anim id a
/// rider state plays was read from the animation controller in RAM snapshots
/// of each state, and resolved to a clip through the game's tables (anim id →
/// variant records at `0x449560` → clip key table at `[gp+0xDA4] + 0x1030`);
/// blend times from the anim records at `0x446590` (+0x10). Whether a clip
/// loops isn't decoded: riding and carving loop, the crouch and the air hold.
pub mod clips {
    use super::Motion;

    /// Anim 5, riding, with its default crossfade (s). It is the game's update
    /// kind 4, a lean blend of five clips (`docs/code/anim.md`): 35 straight,
    /// 36 and 37 leaning left (back on the heel edge in a regular stance), 38
    /// and 39 leaning right (over the toes). The five are the anim's indices
    /// 9, 8, 5, 6, 7 through the game's index → clip table in memory.
    pub const RIDE: (Motion, f32) = (Motion::Lean([37, 36, 35, 38, 39]), 0.23);
    /// Anim 245: crouching, charging an ollie (41 frames, update kind 2: looping).
    pub const CROUCH: (Motion, f32) = (Motion::Clip { clip: 73, looping: true }, 0.23);
    /// The tuck (`state_ride_input`, when the crouch passes (1 − |lean|)/2):
    /// anim 8 while boosting, anim 6 from 60 km/h off powder, else anim 7.
    pub const TUCK_BOOST: (Motion, f32) = (Motion::Lean([50, 49, 48, 51, 52]), 0.23);
    pub const TUCK_FAST: (Motion, f32) = (Motion::Lean([42, 41, 40, 43, 44]), 0.23);
    pub const TUCK: (Motion, f32) = (Motion::Lean3([46, 45, 47]), 0.23);
    /// On surface 4 (`state_ride_input`): riding is anim 0xE, past the
    /// crouch's (1 − |lean|)/2 anim 0xF, both five-clip lean blends (kind
    /// 4's indices (32, 31, 27, 29, 30) and (32, 31, 28, 29, 30) through the
    /// clip-key table at `[gp+0xDA4] + 0x1030`, read in RAM).
    pub const RIDE_0E: (Motion, f32) = (Motion::Lean([62, 61, 57, 59, 60]), 0.23);
    pub const RIDE_0F: (Motion, f32) = (Motion::Lean([62, 61, 58, 59, 60]), 0.23);
    /// Anim 0x16: skating, riding slowly and steering hard (update kind 0,
    /// played once; the board ends it, [`crate::board::Anims::skate`]).
    pub const SKATE: (Motion, f32) = (Motion::Clip { clip: 64, looping: false }, 0.23);
    /// Anim 0xB: braking, update kind 6 (clips 66, 65, 68 by the brake).
    pub const BRAKE: (Motion, f32) = (Motion::Brake([66, 65, 68]), 0.23);
    /// Anims 0xD and 0xC: stopping hard, by the brake's side (positive, negative).
    pub const STOP: [(Motion, f32); 2] = [(Motion::Clip { clip: 67, looping: false }, 0.4), (Motion::Clip { clip: 69, looping: false }, 0.4)];
    /// Anim 268: in the air (19 frames).
    pub const AIR: (Motion, f32) = (Motion::Clip { clip: 96, looping: false }, 0.1);
    /// Anims 0x10 and 0x11: the flourish while carving hard across a steep
    /// slope, by the lean's side (21 frames, played out, then riding: their
    /// end behaviour 4).
    pub const FLOURISH: [(Motion, f32); 2] = [(Motion::Clip { clip: 70, looping: false }, 0.1), (Motion::Clip { clip: 71, looping: false }, 0.1)];
}


/// The flap anims (`rider_cloth_flap`, `0x120378`; anim ids 0x19B–0x1AF,
/// update kind 2, looping, blended in over [`FLAP_BLEND`]): seven clips for
/// each of layers 3, 4 and 5, which drive the accessories hung on the head
/// (hair, antennae: parts 15–29), the middle spine (backpacks, wings:
/// 30–34) and the hips (36–42). Each layer's first clip; [`flap_pick`]
/// says which of the seven.
pub const FLAP_CLIPS: [usize; 3] = [476, 483, 490];
/// The flap anims' blend time (their records' default).
pub const FLAP_BLEND: f32 = 0.23;
/// `anim_pick_variant` (`0x311438`): which of an anim's variant records
/// (weight, style mask; at `0x449560`) plays for a rider of `style`. With
/// one, it; with more, one draw even if one alone covers the style: r =
/// `rand` % the summed weight of those covering it (unsigned), then each
/// covering record in turn takes its weight off and the first leaving r
/// below 1 is the one.
pub fn pick_variant(records: &[(u32, u32)], style: u32, rand: &mut crate::rand::Rand) -> usize {
    if records.len() <= 1 {
        return 0;
    }
    let covers = |m: u32| m & style == style;
    let total: u32 = records.iter().filter(|r| covers(r.1)).map(|r| r.0).sum();
    let mut r = (rand.draw() % total.max(1)) as i64;
    for (i, &(weight, mask)) in records.iter().enumerate() {
        if covers(mask) {
            r -= i64::from(weight);
            if r < 1 {
                return i;
            }
        }
    }
    records.len() - 1
}

/// The game picks the flaps every sixth tick, each rider on its own
/// (the tick mod 6 against the character index).
pub const FLAP_EVERY: f32 = 6.0 / 60.0;

/// The flap anims' playback rate: the speed through the air over 60 km/h,
/// between 0.5 and 2.
pub fn flap_rate(speed: f32) -> f32 {
    (speed / 1666.6667).clamp(0.5, 2.0)
}

/// Which of a layer's seven flap clips plays: 0 still (slower than 5 km/h
/// and not stalled), 1 or 2 the wind along the frame's Z (up, down), 3 or 4
/// along X (forward, back), 5 or 6 along Y. `wind` is the rider's velocity
/// (cm/s) relative to the ground's, 1000 cm/s added upward in a stall, in
/// the layer bone's frame relative to its pose at setup (the riding clip's
/// first frame): with the bone as at setup, the model's axes. Up or down
/// wins past 32 km/h when it is the larger of it and X; otherwise X past 15
/// km/h; otherwise Y.
pub fn flap_pick(speed: f32, stall: bool, wind: Vec3) -> usize {
    if !stall && speed <= 138.888_89 {
        0
    } else if wind.z.abs() > 888.888_9 && wind.z.abs() > wind.x.abs() {
        if wind.z > 0.0 { 1 } else { 2 }
    } else if wind.x.abs() > 416.666_7 {
        if wind.x < 0.0 { 4 } else { 3 }
    } else if wind.y < 0.0 {
        6
    } else {
        5
    }
}

/// What the riding state's choice of anim reads (`state_ride_input`).
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct RideState {
    pub air: bool,
    /// Charging an ollie.
    pub charging: bool,
    pub skating: bool,
    /// The brake, signed by the lean's side.
    pub brake: f32,
    /// The crouch (`Rider+0x220`), the lean, boosting, on powder.
    pub crouch: f32,
    pub lean: f32,
    pub boosting: bool,
    pub powder: bool,
    /// On surface 4 (`Rider+0x438`), which has riding anims of its own.
    pub surface_4: bool,
    /// cm/s.
    pub speed: f32,
    /// The animation's lean (`Rider+0x1FC`, negated with the stance flag),
    /// and the flourish the riding state started ([`crate::board::Anims::flourish`]).
    pub anim_lean: f32,
    pub flourish: Option<u16>,
    /// The landing's clip and the seconds since the touchdown.
    pub landing: Option<(usize, f32)>,
}

/// A landing anim's length (s): clips 151 and 155 have 26 frames, the
/// others (152–154, 156, 160, 161) 31.
pub fn landing_length(clip: usize) -> f32 {
    if matches!(clip, 151 | 155) { 25.0 / 30.0 } else { 1.0 }
}

/// The motion for a rider's state: the air, the crouch while charging an
/// ollie, braking (a hard stop when slow, with some hysteresis while
/// stopping), skating, otherwise riding (whose lean blend carves). As the
/// riding state chooses (`state_ride_input`); [`choose`] and the animation
/// viewer both use it. `current` is what plays now.
pub fn pick_motion(s: RideState, current: &Playing) -> (Motion, f32) {
    if s.air {
        clips::AIR
    } else if let Some((clip, _)) = s.landing.filter(|&(c, t)| t < landing_length(c)) {
        // The landing anim plays out (category 10, then riding: end 4).
        (Motion::Clip { clip, looping: false }, 0.1)
    } else if s.charging {
        clips::CROUCH
    } else if s.brake != 0.0 {
        let stopping = current.blend.is_none() && clips::STOP.iter().any(|(m, _)| m.pair(&Inputs::default()).0 == current.clip);
        let slow = if stopping { 972.2222 } else { 694.44446 };
        if s.speed <= slow && s.brake.abs() >= 0.8 {
            clips::STOP[usize::from(s.brake < 0.0)]
        } else {
            clips::BRAKE
        }
    } else if s.skating {
        clips::SKATE
    } else if let Some(id) = s.flourish {
        // The flourish the riding state started plays out.
        clips::FLOURISH[usize::from(id == 0x11)]
    } else if s.surface_4 {
        // Surface 4's own riding and crouch; boosting with the lean within
        // 0.3, the boost's tuck (anim 8).
        if (1.0 - s.lean.abs()) * 0.5 < s.crouch {
            if s.boosting && s.lean.abs() < 0.3 { clips::TUCK_BOOST } else { clips::RIDE_0F }
        } else {
            clips::RIDE_0E
        }
    } else if (1.0 - s.lean.abs()) * 0.5 < s.crouch {
        if s.boosting {
            clips::TUCK_BOOST
        } else if s.speed >= 1666.6667 && !s.powder {
            clips::TUCK_FAST
        } else {
            clips::TUCK
        }
    } else {
        clips::RIDE
    }
}

/// A name for the clips riding uses, for the viewer.
pub fn clip_name(clip: usize) -> Option<&'static str> {
    [
        (35, "riding"),
        (36, "leaning left"),
        (37, "leaning hard left"),
        (38, "leaning right"),
        (39, "leaning hard right"),
        (64, "skating"),
        (65, "braking"),
        (66, "braking, heel"),
        (67, "stopping"),
        (68, "braking, toe"),
        (69, "stopping"),
        (73, "crouch"),
        (96, "air"),
        (151, "landing"),
    ]
        .iter()
        .find(|(c, _)| *c == clip)
        .map(|(_, n)| *n)
}

/// A rider's animation (layer 2, [`choose`] picks it): what plays, and
/// what it is fading from; and a reaction or glance on layer 1. As the game's layer
/// track holds its instances (`anim_start_clip`, `0x311C28`): a new motion
/// fades in from 0 over its blend time while every one already on the
/// layer fades out to 0 on its own from where it stands (`0x313748`: one
/// already fading out keeps the shorter time left), each still playing,
/// and gone when it gets there (`anim_fade_step`, `0x313528`); the layer's
/// pose is their average by weight ([`average`]). Layer 1 holds the grabs'
/// overlays and the reactions and glances the same way ([`Clips::layer1`],
/// [`Clips::start_reaction`]); the punches and blocks on it are the
/// board's (`crate::rivals::Fight`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Clips {
    /// No layer-2 instance or ID after `anim_controller_reset` (0x311778).
    /// `current` is storage only while this is true.
    pub empty: bool,
    /// Placement's source ID 0x11F, until another state takes its instance.
    placement_idle: bool,
    pub current: Playing,
    /// The current motion's weight (`+0x94`) and the seconds left of its
    /// fade in (`+0x9C`, toward 1).
    pub weight: f32,
    pub fade_in: f32,
    /// The motions it fades from, newest first.
    pub fading: Vec<Fading>,
    /// A reaction (`crate::reaction`) or glance (`crate::glance`) playing
    /// on layer 1.
    pub reaction: Option<Reaction>,
    /// One a later reaction or glance started over as it faded out (after
    /// the layer stopped), fading out beneath it.
    pub reaction_faded: Option<Reaction>,
    /// The grabs' overlays on layer 1 (`grab_state`), newest first: the
    /// one started last, then those fading out.
    pub overlays: Vec<Overlay>,
    /// The controller's mirror flag, which a motion started takes
    /// ([`Playing::mirror`]).
    pub mirror: bool,
    /// The controller's root transform, which a motion started takes
    /// ([`Playing::root`]).
    pub root: Root,
    /// The controller's rate (`+0x1C`, [`crate::board::Anims::rate`]),
    /// which a motion started takes ([`Playing::rate`]).
    pub rate: f32,
    /// The layer stopped this step (`anim_layer_stop`, `0x311BB0`: the
    /// tweak's, 0.1 s): what is on it fades out over this time, or the
    /// shorter one a fade under way has left, beneath the motion started
    /// next ([`Clips::switch`]).
    pub stop: Option<f32>,
    /// The count of instances put at the front of layer 1's track (the
    /// newest: started, or an old one come back in its place), which
    /// orders the layer's instances for the blend, newest first.
    pub layer1_seq: u32,
    /// The roots hold the stance flag's half turn (`rider_switch_stance`,
    /// `0x115168`: `anim_turn_roots(π)` on what plays, the controller's
    /// root the turn), as [`Clips::follow_stance`] last left them.
    pub turned: bool,
    /// The current motion played out in the last step (a clip that doesn't
    /// loop at its end, `anim_track_at_end`): its end behaviour (`rider_anim_end`, `0x103918`) is answered
    /// in the next pick ([`pick`]).
    #[serde(default)]
    pub played_out: bool,
    /// A driven motion of one clip by the step (`plain_driven`) revived by
    /// its start (`anim_start_clip`: the oldest one of its anim fading out
    /// comes back with its times): its key and the time it came back at,
    /// for its owner to take up ([`adopt_revival`]).
    #[serde(default)]
    pub revived: Option<(u32, f32)>,
    /// Every turn put before what plays so far ([`Clips::transform_roots`]:
    /// the rotations of `rail_face`'s quarter, the stance flag's half turn,
    /// a crash's D⁻¹ …), composed newest on the left: the turns of the
    /// rider's frame the roots took back, so the frame times this is the
    /// model's own facing, which none of them moves. Not the game's state:
    /// what the drawing between two ticks keeps still
    /// (`ssx3-game`'s `ride::pose`).
    #[serde(default)]
    pub held: Quat,
}

impl Default for Clips {
    fn default() -> Self {
        Clips { empty: false, placement_idle: false, current: Playing::default(), weight: 1.0, fade_in: 0.0, fading: Vec::new(), reaction: None, reaction_faded: None, overlays: Vec::new(), mirror: false, root: Root::IDENTITY, rate: 1.0, stop: None, layer1_seq: 0, turned: false, played_out: false, revived: None, held: Quat::IDENTITY }
    }
}

/// What the tricks do to layer 1 in a step (`crate::trick`), which the
/// race hands the rider's [`Clips`] ([`Clips::layer1`]).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Layer1 {
    /// A grab's overlay started (`grab_state`: `anim_play_id` with the
    /// record's blend, then the grab rate into the instance's `+0x90`):
    /// its clip, frame count and rate.
    Overlay { clip: usize, frames: u16, rate: f32 },
    /// The layer stopped (`anim_layer_stop`, `0x311BB0`): whatever is on it
    /// fades out over this time (s), its end marker gone, and the layer's
    /// id is none.
    Stop(f32),
}

impl Layer1 {
    /// The time over which what was on the layer fades out: the overlay's
    /// blend, or the stop's.
    pub fn fade_time(self) -> f32 {
        match self {
            Layer1::Overlay { .. } => OVERLAY_BLEND,
            Layer1::Stop(over) => over,
        }
    }
}

/// The blend time of the overlays' records (0x56–0x5B, 0x6B–0x70 and the
/// Ubers' layer-1 anims, `0x446590` +0x10).
pub const OVERLAY_BLEND: f32 = 0.23;

/// The most overlays kept on layer 1 at once; past it the oldest goes
/// (they start a grab's marker 1 apart, and fade out within 0.33 s).
const MAX_OVERLAYS: usize = 4;

/// A grab's overlay on layer 1, over the held pose (`grab_state`; update
/// kind 2, looping): its clip and frame count, its time at its rate, and
/// its weight (`+0x94`) with the seconds left of its fade (`+0x9C`): toward
/// 1 as it fades in over its blend (started over others,
/// [`Clips::layer1`]), toward 0 once fading out (`+0xA0`).
/// Its record has no fade-in or fade-out time (`+0x14`, `+0x18`), so its
/// weight is `+0x94` alone (`anim_sub_weight`). The blender lays it over
/// layer 2 by its weight (`anim_blend`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Overlay {
    pub clip: usize,
    frames: u16,
    pub time: f32,
    rate: f32,
    pub weight: f32,
    left: f32,
    pub out: bool,
    /// Played mirrored, and its root transform: the controller's when it
    /// started (`+0x18`, `+0x30`, `+0x40` into the instance), the root
    /// then turned with the others' (`anim_transform_roots`: a crash's
    /// turn of the frame while it fades out), as [`Playing`]'s.
    pub mirror: bool,
    pub root: Root,
    /// Where it was put at the front of layer 1's track ([`Clips::next_layer1`]).
    pub seq: u32,
}

impl Overlay {
    /// Started over others (`anim_start_clip`): at 0, fading in from 0 over
    /// its blend.
    pub fn new(clip: usize, frames: u16, rate: f32) -> Self {
        Overlay { clip, frames, time: 0.0, rate, weight: 0.0, left: OVERLAY_BLEND, out: false, mirror: false, root: Root::IDENTITY, seq: 0 }
    }

    /// Fades out over `over` s, or over what a fade-out under way has
    /// left when that is shorter (`0x313748`).
    pub fn fade_out(&mut self, over: f32) {
        self.left = if self.out { self.left.min(over) } else { over };
        self.out = true;
    }

    /// A step of `dt` s (`anim_track_advance`, `anim_fade_step`): its time
    /// at its rate, wrapped at its length, then its weight; false once it
    /// has faded out.
    pub fn step(&mut self, dt: f32) -> bool {
        self.time = crate::fpu::add(self.time, crate::fpu::mul(self.rate, dt));
        let length = crate::fpu::mul(f32::from(self.frames.max(2) - 1), FRAME_TIME);
        if self.time >= length {
            self.time = crate::fpu::add(self.time, -length);
        }
        let goal = if self.out { 0.0 } else { 1.0 };
        !(fade_step(&mut self.weight, &mut self.left, goal, dt) && self.out)
    }
}

impl Clips {
    /// `anim_controller_reset` (0x311778): remove all represented tracks,
    /// pending fades and IDs, with identity root, no mirror and rate one.
    /// The next instance at the front of layer 1's track.
    pub fn next_layer1(&mut self) -> u32 {
        self.layer1_seq = self.layer1_seq.wrapping_add(1);
        self.layer1_seq
    }

    pub fn reset(&mut self) {
        *self = Clips { empty: true, weight: 0.0, ..Clips::default() };
    }

    /// Layer 1's id is set (`anim_current_category(1)` is not 0): its
    /// newest overlay, reaction or glance has started and has neither
    /// faded under a newer one, been stopped, nor (a reaction) played out.
    /// What `rider_reaction`, `rider_glances` and `state_finish` test, with
    /// a punch or block ([`layer1_busy`]).
    pub fn layer1_id(&self) -> bool {
        self.overlays.first().is_some_and(|o| !o.out) || self.reaction.is_some_and(|r| r.out.is_none())
    }

    /// Everything on layer 1 here fades out over `over` s, a fade-out
    /// under way keeping the shorter time left (`0x313748`).
    pub fn fade_layer1(&mut self, over: f32) {
        for o in &mut self.overlays {
            o.fade_out(over);
        }
        for r in self.reaction.iter_mut().chain(self.reaction_faded.iter_mut()) {
            r.fade_out(over);
        }
    }

    /// The tricks' doings on layer 1. An overlay starts as `anim_start_clip`
    /// starts an instance: alone on the layer it plays at once at its full
    /// weight (its record has no fade-in time: trace 14 at 4779, at 1 from
    /// its first tick); over others it fades in from 0 over its blend while
    /// they fade out beneath it (or over the shorter time a fade-out has
    /// left: trace 14 at 3881, over a glance), and the oldest overlay
    /// fading out that is the same clip, mirror flag and root comes back in
    /// its place, with its time and weight, fading in over the blend ×
    /// what it lacks (`grab_state` passes no flag against it). It takes
    /// the controller's mirror flag and root transform. `fight`: a punch or
    /// block is on the layer, playing or fading out ([`crate::rivals`],
    /// which [`crate::rivals::fade_layer1`] fades with the rest).
    pub fn layer1(&mut self, cmd: Layer1, fight: bool) {
        match cmd {
            Layer1::Stop(over) => self.fade_layer1(over),
            Layer1::Overlay { clip, frames, rate } => {
                let mut new = Overlay { mirror: self.mirror, root: self.root, ..Overlay::new(clip, frames, rate) };
                if self.overlays.is_empty() && self.reaction.is_none() && self.reaction_faded.is_none() && !fight {
                    (new.weight, new.left) = (1.0, 0.0);
                }
                self.fade_layer1(OVERLAY_BLEND);
                if let Some(k) = self.overlays.iter().rposition(|o| o.clip == clip && o.mirror == new.mirror && o.root == new.root) {
                    let old = self.overlays.remove(k);
                    (new.time, new.weight) = (old.time, old.weight);
                    new.left = if old.weight < 1.0 { crate::fpu::mul(OVERLAY_BLEND, crate::fpu::fsub(1.0, old.weight)) } else { 0.0 };
                }
                new.seq = self.next_layer1();
                self.overlays.insert(0, new);
                self.overlays.truncate(MAX_OVERLAYS);
            }
        }
    }

    /// A reaction or glance started on layer 1 (`anim_play_id` with its
    /// record's blend, 0.23 s), with the controller's mirror flag and root
    /// transform: what is there fades out beneath it (a punch or block too,
    /// [`crate::rivals::fade_layer1`]), and the oldest reaction there that
    /// is the same clip, mask, mirror flag and root comes back in its place
    /// (its time, and its weight fading in from where it stood), as
    /// [`Clips::layer1`] has it. One fading out stays beneath it.
    pub fn start_reaction(&mut self, mut r: Reaction) {
        use crate::reaction::FADE_IN;
        (r.mirror, r.root) = (self.mirror, self.root);
        self.fade_layer1(FADE_IN);
        // Oldest first.
        let mut olds = [self.reaction_faded.take(), self.reaction.take()];
        if let Some(old) = olds.iter_mut().find(|o| o.is_some_and(|o| o.clip == r.clip && o.mask == r.mask && o.mirror == r.mirror && o.root == r.root)).and_then(Option::take) {
            // Its weight `+0x94` fades in over the blend × (1 − it), in the
            // EE's arithmetic (`anim_start_clip`).
            let w = old.fade_weight();
            (r.time, r.fade_in) = (old.time, (w, if w < 1.0 { crate::fpu::mul(FADE_IN, crate::fpu::fsub(1.0, w)) } else { 0.0 }));
        }
        self.reaction_faded = olds[1].or(olds[0]);
        r.seq = self.next_layer1();
        self.reaction = Some(r);
    }
}

/// Layer 1 is busy (its category not 0): an overlay, reaction or glance
/// as its id ([`Clips::layer1_id`]), or a punch or block.
pub fn layer1_busy(clips: &Clips, b: &Board) -> bool {
    clips.layer1_id() || b.fight.is_some_and(|f| f.on_layer())
}

/// A motion fading out: its weight and the seconds left until it is 0.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fading {
    pub playing: Playing,
    pub weight: f32,
    pub left: f32,
}

/// The most motions kept fading at once (the game's controller gathers 64
/// instances over all its layers); past it the oldest goes.
pub const MAX_FADING: usize = 8;

/// `anim_sub_weight` (`0x313A98`): a sub-clip's weight `w` (the instance's
/// `+0x94` × the sub-clip's), held under time ÷ fade-in while the time is
/// under the fade-in (`+0xA8`) and under (length − time) ÷ fade-out while
/// what's left is under the fade-out (`+0xA4`), each by the EE's `sub.s`,
/// `div.s` and `min.s` (no clamp).
pub fn sub_weight(w: f32, time: f32, length: f32, fade_in: f32, fade_out: f32) -> f32 {
    let mut w = w;
    if time < fade_in {
        w = crate::fpu::fdiv(time, fade_in).min(w);
    }
    let left = crate::fpu::fsub(length, time);
    if left < fade_out {
        w = crate::fpu::fdiv(left, fade_out).min(w);
    }
    w
}

/// `anim_fade_step` (`0x313528`): `weight` moved toward `goal` by `dt` over
/// the `left` seconds still to go; true when it gets there this step.
pub fn fade_step(weight: &mut f32, left: &mut f32, goal: f32, dt: f32) -> bool {
    if *left <= 0.0 {
        return false;
    }
    if *left <= dt {
        (*weight, *left) = (goal, 0.0);
        return true;
    }
    // In the EE's arithmetic: w + (dt ÷ left) × (goal − w).
    let f = crate::fpu::fdiv(dt, *left);
    *left = crate::fpu::fsub(*left, dt);
    *weight = crate::fpu::fadd(*weight, crate::fpu::mul(f, crate::fpu::fsub(goal, *weight)));
    false
}

/// The blender's average of a layer's motions (`anim_blend`): in order
/// (newest first), each lerped in by its weight over the weights so far,
/// snapped below 0.03 and from 0.97 ([`snap`]); motions with no weight are
/// left out. None if none has any.
pub fn average<T>(layer: impl IntoIterator<Item = (f32, T)>, lerp: impl Fn(T, T, f32) -> T) -> Option<T> {
    let mut sum = 0.0;
    let mut acc = None;
    for (w, v) in layer {
        if w <= 0.0 {
            continue;
        }
        sum += w;
        acc = Some(match acc {
            None => v,
            Some(a) => lerp(a, v, snap(w / sum)),
        });
    }
    acc
}

/// A pose as the blender writes it, value by value (`anim_blend`): each
/// bone's rotation, the root's translation, the board's bones.
pub trait Slots: Clone {
    /// How many values it has.
    fn slots(&self) -> usize;
    /// Whether an instance over the bones of `mask` writes value `i`.
    fn in_mask(&self, i: usize, mask: &[bool]) -> bool;
    /// Value `i` lerped toward `to`'s by `f` (a rotation's by normalised
    /// lerp the short way round).
    fn lerp_slot(&mut self, i: usize, to: &Self, f: f32);
    /// Value `i` set to `from`'s.
    fn copy_slot(&mut self, i: usize, from: &Self);
    /// Whether this pose has value `i` at all: a clip without a part's
    /// channels doesn't write its bones (`anim_blend`), as if masked off.
    fn writes(&self, _i: usize) -> bool {
        true
    }
}

/// One of the blender's instances: its track's layer (layer 0's lie over
/// layer 1's, which lie over layer 2's: `0x48D178`), its weight, its pose
/// and the bones it covers (every value without a mask).
pub struct Instance<'a, P> {
    pub layer: u8,
    pub weight: f32,
    pub pose: P,
    pub mask: Option<&'a [bool]>,
}

/// `anim_blend` (`0x30EFD8`) over `instances`, layer 0's first and each
/// layer's newest first. Value by value: an instance under 0.03 counts
/// for nothing; each covering one, with `c` the share the layers above
/// cover and `s` its layer's weight so far (its own in it), sets the value
/// toward its own by (1 − c) × w / s, snapped ([`snap`]: 1 sets it
/// outright); after a layer, c grows by (1 − c) × the layer's weight, at
/// most 1. So a layer's instances average by weight and cover what lies
/// beneath by their sum. A value no instance covers keeps the bottom
/// instance's (the game's is the model's value, from the last pose; layer
/// 2's motions cover every one, but for a part their clips lack: see
/// [`Slots::writes`]). None without an instance of any weight.
pub fn blend<P: Slots>(instances: &[Instance<'_, P>]) -> Option<P> {
    let mut out = instances.iter().rev().find(|x| x.weight >= 0.03)?.pose.clone();
    for i in 0..out.slots() {
        let mut cover = 0.0f32;
        let mut k = 0;
        while let Some(first) = instances.get(k) {
            let layer = first.layer;
            let mut sum = 0.0;
            while let Some(x) = instances.get(k).filter(|x| x.layer == layer) {
                k += 1;
                if x.weight < 0.03 || x.mask.is_some_and(|m| !out.in_mask(i, m)) || !x.pose.writes(i) {
                    continue;
                }
                sum += x.weight;
                let f = snap((1.0 - cover) * x.weight / sum);
                if f == 1.0 {
                    out.copy_slot(i, &x.pose);
                } else if f > 0.0 {
                    out.lerp_slot(i, &x.pose, f);
                }
            }
            cover = (cover + (1.0 - cover) * sum).min(1.0);
        }
    }
    Some(out)
}

/// The board root's place (`Anim::board_root`): a value only the
/// instances without a mask write.
impl Slots for Vec3 {
    fn slots(&self) -> usize {
        1
    }
    fn in_mask(&self, _: usize, _: &[bool]) -> bool {
        false
    }
    fn lerp_slot(&mut self, _: usize, to: &Self, f: f32) {
        *self = self.lerp(*to, f);
    }
    fn copy_slot(&mut self, _: usize, from: &Self) {
        *self = *from;
    }
}

/// A reaction or glance on layer 1: its clip, its time (s) and rate, the
/// seconds since it started, and the bones it covers. It goes at its end
/// (end behaviour 0), once its time, summed a step at a time in the EE's
/// arithmetic, reaches its length by an exact test (`anim_track_advance`,
/// `0x3132D8`): 1/60 eighty times falls just short of 40/30, so a 41-frame
/// clip holds 81 steps. Anything started over it on layer 1 (a punch or
/// block, an overlay, another reaction) or the layer stopping fades it out
/// (`out`), and it goes when that's done: its end marker gone
/// (`0x313748`), it holds its last frame until then.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Reaction {
    pub clip: usize,
    pub time: f32,
    pub rate: f32,
    /// Fading in (`anim_fade_step` toward 1): its weight `+0x94` and the
    /// seconds left (from 0 over the blend, 0.23 s; a revived one from its
    /// weight over the blend × what it lacks, `anim_start_clip`).
    pub fade_in: (f32, f32),
    pub mask: crate::pose::BoneMask,
    /// Fading out (`0x313748`): its weight `+0x94` and the seconds left
    /// until it is 0 (`anim_fade_step`).
    pub out: Option<(f32, f32)>,
    /// Played mirrored, and its root transform: the controller's when it
    /// started ([`Clips::start_reaction`]), the root then turned with the
    /// others' (`anim_transform_roots`), as [`Overlay`]'s.
    pub mirror: bool,
    pub root: Root,
    /// The time its markers were last looked at, as [`Playing::marked`].
    pub marked: Option<f32>,
    /// Where it was put at the front of layer 1's track ([`Clips::next_layer1`]).
    pub seq: u32,
}

impl Reaction {
    pub fn new(clip: usize, rate: f32, mask: crate::pose::BoneMask) -> Self {
        Reaction { clip, time: 0.0, rate, fade_in: (0.0, crate::reaction::FADE_IN), mask, out: None, mirror: false, root: Root::IDENTITY, marked: None, seq: 0 }
    }

    /// Its weight (`anim_sub_weight`, `0x313A98`): the instance's `+0x94`,
    /// faded in from 0 over the record's blend (0.23 s) or fading out,
    /// held under time / 0.23 near the start and (length − time) / 0.33
    /// near the end (every layer-1 anim's record has these, 0x13A–0x147).
    pub fn weight(&self, length: f32) -> f32 {
        use crate::reaction::{FADE_IN, FADE_OUT};
        sub_weight(self.fade_weight(), self.time, length, FADE_IN, FADE_OUT)
    }

    /// Its weight `+0x94` alone: faded in over the blend from its start,
    /// or fading out.
    pub fn fade_weight(&self) -> f32 {
        self.out.map_or(self.fade_in.0, |(w, _)| w)
    }

    /// Faded out from its weight now over `blend` s, or the shorter time a
    /// fade-out under way has left (`0x313748`, from `anim_start_clip` and
    /// `anim_layer_stop`).
    pub fn fade_out(&mut self, blend: f32) {
        self.out = Some(match self.out {
            Some((w, left)) => (w, left.min(blend)),
            None => (self.fade_weight(), blend),
        });
    }

    /// A step of `dt` s (update kind 0): its time at its rate, summed as
    /// the EE sums it (`anim_track_advance`), then its fade-out
    /// (`anim_fade_step`). False once it goes: at its end, or, fading out
    /// (its end marker gone), held at its end until faded out.
    pub fn step(&mut self, dt: f32, length: f32) -> bool {
        self.time = crate::fpu::add(self.time, crate::fpu::mul(self.rate, dt));
        match &mut self.out {
            Some((w, left)) => {
                self.time = self.time.min(length);
                !fade_step(w, left, 0.0, dt)
            }
            None => {
                fade_step(&mut self.fade_in.0, &mut self.fade_in.1, 1.0, dt);
                self.time < length
            }
        }
    }
}

/// What a rider plays: one clip, or a lean blend of five.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Motion {
    Clip { clip: usize, looping: bool },
    /// The game's update kind 4 (`docs/code/anim.md`): five clips from hard
    /// left to hard right, two neighbours blended by the animation's lean ([`lean_pair`]).
    Lean([usize; 5]),
    /// Update kind 6: three clips (negative, centre, positive) blended by the
    /// brake, negated in a regular stance ([`brake_pair`]).
    Brake([usize; 3]),
    /// Update kind 5: three clips (negative, centre, positive) by the grind
    /// blend `Rider+0x238`, negated with the stance flag (`0x104238`).
    Grind([usize; 3]),
    /// Update kind 15: a press hold's three clips by its depth (`0x1046B0`).
    Hold([usize; 3]),
    /// Update kind 3: three clips (negative, centre, positive) blended by the
    /// animation's lean the same way.
    Lean3([usize; 3]),
}

impl Motion {
    /// A blend's centre clip, where it starts.
    pub fn centre(&self) -> usize {
        match *self {
            Motion::Clip { clip, .. } => clip,
            Motion::Lean(c) => c[2],
            Motion::Brake(c) | Motion::Lean3(c) | Motion::Grind(c) | Motion::Hold(c) => c[1],
        }
    }

    /// A blend's two clips and the first one's weight now (`Motion::Clip`: the
    /// clip alone). The handlers negate the lean with the stance flag
    /// (`Rider+0x320`), and the brake without it.
    pub fn pair(&self, lean: &Inputs) -> (usize, usize, f32) {
        let side = if lean.mirror { -1.0 } else { 1.0 };
        match *self {
            Motion::Clip { clip, .. } => (clip, clip, 1.0),
            Motion::Lean(c) => lean_pair(c, side * lean.anim),
            Motion::Brake(c) => brake_pair(c, -side * lean.brake),
            Motion::Lean3(c) => brake_pair(c, side * lean.anim),
            Motion::Grind(c) => brake_pair(c, side * lean.grind),
            Motion::Hold(c) => brake_pair(c, lean.press),
        }
    }

    /// Sub-clip 1's weight: the rest for a five-clip blend (`anim_kind_lean5`:
    /// 1 − w₀), |p| itself for the three-clip ones (`anim_kind_lean3`,
    /// `0x103CC8`: p if positive, else −p, so −0 at 0), not 1 − (1 − |p|).
    pub fn second_weight(&self, lean: &Inputs) -> f32 {
        let side = if lean.mirror { -1.0 } else { 1.0 };
        let p = match *self {
            Motion::Clip { .. } => return 0.0,
            Motion::Lean(_) => return crate::fpu::fsub(1.0, self.pair(lean).2),
            Motion::Brake(_) => -side * lean.brake,
            Motion::Lean3(_) => side * lean.anim,
            Motion::Grind(_) => side * lean.grind,
            Motion::Hold(_) => lean.press,
        };
        if p > 0.0 { p } else { -p }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Playing {
    /// The clip, or for a lean blend its sub-clip 0, whose time `time` is.
    pub clip: usize,
    /// Its playback rate (`+0x90`): the controller's when it started
    /// (`+0x1C`, [`Clips::rate`]); its time goes at it ([`Clips::step`]).
    pub rate: f32,
    /// Seconds since it started.
    pub time: f32,
    /// Loops, or holds its last frame.
    pub looping: bool,
    /// The blend (`Motion::Lean` or `Motion::Brake`), if it is one.
    pub blend: Option<Motion>,
    /// Its time is set from outside ([`Clips::drive`]) rather than advanced,
    /// under this key (which anim it is).
    pub driven: Option<u32>,
    /// A second clip blended under it at its own time and weight (the
    /// game's update kind 11), when driven.
    pub second: Option<(usize, f32, f32)>,
    /// Played mirrored: the controller's flag when it started (`+0x18`,
    /// the stance flag; `anim_start_clip` copies it into the instance,
    /// `+0x80`), kept as it plays and fades.
    pub mirror: bool,
    /// Its root transform: the controller's when it started (`+0x30`,
    /// `+0x40` into the instance's `+0x60`, `+0x70`), then as
    /// `anim_transform_roots` turns the playing ones ([`Root`]).
    pub root: Root,
    /// The game's anim id, where the port tells apart anims that play the
    /// same clip (the landings 0x3D and 0x3E both play clip 151), which
    /// `anim_start_clip` doesn't revive for each other.
    pub anim: Option<u16>,
    /// The time its markers were last looked at ([`Anim::advance`]'s
    /// [`passed_sounds`]); none while new, when a marker at its start
    /// counts too (`+0xC4`, `0x313660`).
    pub marked: Option<f32>,
}

impl Default for Playing {
    fn default() -> Self {
        Playing { clip: 0, rate: 1.0, time: 0.0, looping: false, blend: None, driven: None, second: None, mirror: false, root: Root::IDENTITY, anim: None, marked: None }
    }
}

/// A transform put before a motion's root bones (the blender: t′ = q·t +
/// offset, r′ = q ⊗ r, after mirroring), the offset in the model's units
/// (before its scale).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Root {
    pub offset: Vec3,
    pub rot: Quat,
}

impl Default for Root {
    fn default() -> Self {
        Root::IDENTITY
    }
}

impl Root {
    pub const IDENTITY: Root = Root { offset: Vec3::ZERO, rot: Quat::IDENTITY };

    /// `self` with `before` put before it (`anim_transform_roots`,
    /// `0x311918`, in the VU0's arithmetic): offset′ = q·offset + o, rot′ =
    /// q ⊗ rot.
    pub fn after(self, before: Root) -> Root {
        use crate::fpu::{add3, quat_mul, quat_rotate};
        let q = glam::Vec4::from(before.rot);
        Root { offset: add3(quat_rotate(q, self.offset), before.offset), rot: Quat::from_vec4(quat_mul(q, glam::Vec4::from(self.rot))) }
    }

    /// `anim_turn_roots`'s transform (`0x311870`): a turn about Z by
    /// −`angle`, (0, 0, s, c) from `math_sincos(−angle × 0.5)`, no offset.
    pub fn turn(angle: f32) -> Root {
        let (s, c) = crate::fpu::sincos(crate::fpu::mul(-angle, 0.5));
        Root { offset: Vec3::ZERO, rot: Quat::from_xyzw(crate::fpu::mul(s, 0.0), crate::fpu::mul(s, 0.0), s, c) }
    }

    /// A root bone's translation and rotation through it.
    pub fn apply(&self, t: Vec3, r: Quat) -> (Vec3, Quat) {
        (self.rot * t + self.offset, self.rot * r)
    }
}

impl Clips {
    /// Starts `motion`, crossfading over `fade_time` seconds; nothing if it's already playing.
    pub fn start(&mut self, motion: Motion, fade_time: f32) {
        self.start_anim(motion, fade_time, None);
    }

    /// [`Clips::start`] under the game's anim id `anim` (`None` where the
    /// port doesn't tell anims apart by more than their clips).
    pub fn start_anim(&mut self, motion: Motion, fade_time: f32, anim: Option<u16>) {
        let next = match motion {
            Motion::Clip { clip, looping } => Playing { clip, looping, anim, ..Playing::default() },
            m => Playing { clip: m.centre(), looping: true, blend: Some(m), anim, ..Playing::default() },
        };
        let same = self.current.anim == next.anim && match next.blend {
            Some(_) => self.current.blend == next.blend,
            None => self.current.blend.is_none() && self.current.clip == next.clip && self.current.driven.is_none(),
        };
        if same && !self.empty {
            return;
        }
        self.switch(next, fade_time);
    }

    /// `next` on the layer (`anim_start_clip`): faded in from 0 over
    /// `blend` seconds while what's there fades out (over the shorter of
    /// that and a stop's time, [`Clips::stop`]); at once (the layer
    /// cleared) with no blend. It takes the controller's mirror flag, root
    /// and rate.
    pub fn switch(&mut self, next: Playing, blend: f32) {
        self.placement_idle = false;
        let next = Playing { mirror: self.mirror, root: self.root, rate: self.rate, ..next };
        let out = self.stop.take().map_or(blend, |s| s.min(blend));
        if self.empty || blend <= 0.0 {
            self.empty = false;
            self.fading.clear();
            (self.current, self.weight, self.fade_in) = (next, 1.0, 0.0);
            return;
        }
        for f in &mut self.fading {
            f.left = f.left.min(out);
        }
        self.fading.insert(0, Fading { playing: self.current, weight: self.weight, left: out });
        // One fading out that is the same motion (`anim_start_clip`: the
        // same anim, clip and placement; the oldest found) comes back in
        // the new one's place: its times and its weight, faded in over the
        // blend × what it lacks; the old instance goes.
        if let Some((playing, weight)) = self.revive(next) {
            (self.current, self.weight, self.fade_in) = (playing, weight, if weight < 1.0 { crate::fpu::mul(blend, crate::fpu::fsub(1.0, weight)) } else { 0.0 });
        } else {
            (self.current, self.weight, self.fade_in) = (next, 0.0, blend);
        }
        self.fading.truncate(MAX_FADING);
    }

    /// The oldest motion fading out that is `next` (`anim_start_clip`: the
    /// same anim, clip and placement), taken off the layer: what plays on
    /// in its place (its times for ordinary motions and mapped air IDs;
    /// the new instance's rate)
    /// and its weight.
    fn revive(&mut self, next: Playing) -> Option<(Playing, f32)> {
        let k = self.revival_index(next)?;
        let old = self.fading.remove(k);
        let air = next.driven.is_some_and(crate::air::AirPlay::known_key);
        // A driven motion of one clip by the step comes back with its time
        // too, which its owner takes up ([`adopt_revival`]: a grab's with
        // the markers its new instance has passed); the other owners'
        // kinds, which read the rider, still supply their own.
        let plain = next.driven.filter(|&key| plain_driven(key).is_some());
        if let Some(key) = plain {
            self.revived = Some((key, old.playing.time));
        }
        Some((if next.driven.is_some() && !air && plain.is_none() { next } else { Playing { rate: next.rate, ..old.playing } }, old.weight))
    }

    fn revival_index(&self, next: Playing) -> Option<usize> {
        let same = |p: &Playing| p.driven == next.driven && p.anim == next.anim && p.mirror == next.mirror && p.root == next.root && match (p.blend, next.blend) {
            (Some(a), Some(b)) => a == b,
            (None, None) => p.clip == next.clip || next.driven.is_some_and(crate::air::AirPlay::revival_ignores_clip),
            _ => false,
        };
        self.fading.iter().rposition(|f| same(&f.playing))
    }

    /// `next` straight on in place of what plays (`anim_swap`, `0x312840`:
    /// the end behaviours 1–3, 7 and 8): the old motion goes, `next` starts
    /// as [`Clips::switch`] starts it over `blend` (what's fading keeps the
    /// shorter time left; a motion fading out that is `next` comes back),
    /// and it takes the old one's weight and the rest of its fade in.
    pub fn swap(&mut self, next: Playing, blend: f32) {
        self.placement_idle = false;
        if self.empty {
            self.switch(next, blend);
            return;
        }
        let next = Playing { mirror: self.mirror, root: self.root, rate: self.rate, ..next };
        let (weight, fade_in) = (self.weight, self.fade_in);
        if blend <= 0.0 {
            self.fading.clear();
        }
        for f in &mut self.fading {
            f.left = f.left.min(blend);
        }
        let playing = self.revive(next).map_or(next, |(p, _)| p);
        (self.current, self.weight, self.fade_in) = (playing, weight, fade_in);
    }

    /// The layer's motions and their weights, newest first.
    pub fn layer(&self) -> impl Iterator<Item = (f32, &Playing)> {
        (!self.empty).then_some((self.weight, &self.current)).into_iter().chain(self.fading.iter().map(|f| (f.weight, &f.playing)))
    }

    /// A step of `dt` s: every motion's time ([`advance`]; its own rate ×
    /// `rate` × `dt`, `anim_track_advance`: the instance's rate times the
    /// step) and every weight (`anim_fade_step`, by `dt`), the faded out
    /// dropped.
    pub fn step(&mut self, bank: &afl::Bank, dt: f32, rate: f32, lean: &Inputs) {
        if self.empty {
            return;
        }
        // The step (`Rider+0x300`) × 1/60, × the instance's rate (and its
        // sub-clip's, 1), as `anim_track_advance` takes it.
        let dt_step = crate::fpu::mul(rate, dt);
        let step = crate::fpu::mul(self.current.rate, dt_step);
        advance(bank, &mut self.current, step, lean);
        let p = &self.current;
        self.played_out = p.blend.is_none() && !p.looping && p.driven.is_none() && p.time >= clip_length(bank, p.clip);
        for f in &mut self.fading {
            let step = crate::fpu::mul(f.playing.rate, dt_step);
            if let Some((clip, time, second)) = f.playing.driven.and_then(|key| crate::air::AirPlay::advance_fading(key, f.playing.clip, f.playing.time, f.playing.second, step, lean.air_tilt)) {
                (f.playing.clip, f.playing.time, f.playing.second) = (clip, time, second);
            } else if f.playing.driven.is_some_and(|key| key >> 16 == 0x2) {
                // A crouch's prewind pose fading out: its update kind 7
                // still holds it at the prewind ([`pick`] sets it).
            } else if let Some(looping) = f.playing.driven.and_then(plain_driven) {
                // Fading, its owner gone: the instance plays on by its
                // own update kind, one clip by the step.
                f.playing.time = track_advance(f.playing.time, step, clip_length(bank, f.playing.clip), looping);
            } else {
                advance(bank, &mut f.playing, step, lean);
            }
        }
        fade_step(&mut self.weight, &mut self.fade_in, 1.0, dt_step);
        self.fading.retain_mut(|f| !fade_step(&mut f.weight, &mut f.left, 0.0, dt_step));
    }
}

/// A change a state step makes to the anim controller's roots: the stance
/// flag's half turn as the flag then stood ([`Clips::follow_stance`]),
/// then every playing motion's root turned (`anim_turn_roots`, `0x311870`,
/// [`Root::turn`]) by `turn`, then the controller's own root (`+0x30`,
/// `+0x40`) set to `controller`: `rail_face`'s quarter across a rail
/// (grind stances 3 and 4), `rail_off_stance`'s and the rail ollie's way
/// back (`0x115640`, `0x12E9B8`), an Uber grind's and a rail spin's
/// (`0x136268`, `0x132060`). Those last set the stance flag themselves,
/// what plays not turned: `turned`, the flag the roots now stand for.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RootOp {
    pub flag: bool,
    pub turn: Option<f32>,
    pub controller: Root,
    pub turned: Option<bool>,
}

impl Clips {
    /// [`RootOp`] on what plays and the controller.
    pub fn apply(&mut self, op: RootOp) {
        self.follow_stance(op.flag);
        if let Some(a) = op.turn {
            self.transform_roots(Root::turn(a));
        }
        self.root = op.controller;
        if let Some(t) = op.turned {
            self.turned = t;
        }
    }

    /// The stance flag's half turn in the roots (`rider_switch_stance`):
    /// when the flag isn't as the roots were last turned for, what plays
    /// and the controller's root turn by π (`anim_turn_roots`), so each
    /// root holds the turn for the flag as it stands (two half turns are
    /// the identity's negation, which turns nothing).
    pub fn follow_stance(&mut self, stance: bool) {
        if self.turned != stance {
            let xf = Root::turn(std::f32::consts::PI);
            self.transform_roots(xf);
            self.root = self.root.after(xf);
            self.turned = stance;
        }
    }

    /// `xf` put before every playing motion's root (`anim_transform_roots`,
    /// `0x311918`), not the controller's: what plays stays where it is as
    /// the rider's frame moves under it.
    pub fn transform_roots(&mut self, xf: Root) {
        self.held = (xf.rot * self.held).normalize();
        self.current.root = self.current.root.after(xf);
        for f in &mut self.fading {
            f.playing.root = f.playing.root.after(xf);
        }
        for o in &mut self.overlays {
            o.root = o.root.after(xf);
        }
        for r in self.reaction.iter_mut().chain(self.reaction_faded.iter_mut()) {
            r.root = r.root.after(xf);
        }
    }

    /// The time of a driven motion playing under `key`, as its owner's
    /// timer moves in the anim update.
    pub fn set_driven_time(&mut self, key: u32, time: f32) {
        if self.current.driven == Some(key) {
            self.current.time = time;
        }
    }

    /// [`Clips::set_driven_time`] for the instances of `key` fading out:
    /// an update kind that reads the rider goes on reading it as it fades.
    pub fn set_fading_driven_time(&mut self, key: u32, time: f32) {
        for f in self.fading.iter_mut().filter(|f| f.playing.driven == Some(key)) {
            f.playing.time = time;
        }
    }

    /// As [`Clips::drive`], but for an anim that follows the one playing
    /// straight on (`anim_swap`): when `key` changes it takes the old one's
    /// place ([`Clips::swap`] over its record's `blend`).
    pub fn drive_swapped(&mut self, key: u32, clip: usize, time: f32, second: Option<(usize, f32, f32)>, blend: f32) {
        let next = Playing { clip, time, looping: false, blend: None, driven: Some(key), second, mirror: self.current.mirror, root: self.current.root, rate: self.current.rate, anim: None, marked: None };
        if self.empty || self.current.driven != Some(key) {
            self.swap(next, blend);
        } else {
            self.current = Playing { marked: self.current.marked, ..next };
        }
    }

    /// Plays `clip` at `time` seconds (with `second` blended under it), as
    /// something else keeps the time (a grab's or the air state's anim,
    /// `crate::trick`), crossfading over `fade_time` when `key` (the
    /// anim) changes.
    pub fn drive(&mut self, key: u32, clip: usize, time: f32, second: Option<(usize, f32, f32)>, fade_time: f32) {
        let next = Playing { clip, time, looping: false, blend: None, driven: Some(key), second, mirror: self.current.mirror, root: self.current.root, rate: self.current.rate, anim: None, marked: None };
        if self.empty || self.current.driven != Some(key) {
            self.switch(next, fade_time);
        } else {
            self.current = Playing { marked: self.current.marked, ..next };
        }
    }

    /// Air's external timer adopts the subclips copied by `anim_start_clip`
    /// (0x311C28), only when this start actually revives an old instance.
    fn drive_air(&mut self, play: &mut crate::air::AirPlay, tilt: f32) -> bool {
        let (clip, time, second) = play.clips(tilt);
        let key = u32::from(play.id);
        let next = Playing { clip, driven: Some(key), mirror: self.mirror, root: self.root, ..Playing::default() };
        let revived = !self.empty && self.current.driven != Some(key) && play.blend() > 0.0 && self.revival_index(next).is_some();
        if play.swapped {
            self.drive_swapped(key, clip, time, second, play.blend());
        } else {
            self.drive(key, clip, time, second, play.blend());
        }
        if revived {
            play.adopt_subclips(self.current.clip, self.current.time, self.current.second);
        }
        // Air entry can write the instance's rate after starting it
        // (prewound takeoff, 0x133128); fading must retain that rate too.
        self.current.rate = play.rate;
        revived
    }
}

/// Update kind 4 (`0x103E28`): the two neighbouring clips of five (hard left
/// … hard right) for the animation's lean `p`, −1 to 1, as (sub-clip 0,
/// sub-clip 1, sub-clip 0's weight). Sub-clip 1 weighs the rest.
pub fn lean_pair(c: [usize; 5], p: f32) -> (usize, usize, f32) {
    use crate::fpu::{fadd, fsub};
    // In the EE's arithmetic: 2(p − ½), 2p, 2p + 1, 2(p + 1).
    if p > 0.5 {
        let d = fsub(p, 0.5);
        (c[4], c[3], fadd(d, d))
    } else if p > 0.0 {
        (c[3], c[2], fadd(p, p))
    } else if p > -0.5 {
        (c[2], c[1], fadd(fadd(p, p), 1.0))
    } else {
        let d = fadd(p, 1.0);
        (c[1], c[0], fadd(d, d))
    }
}

/// Update kind 6's blend (`anim_kind_lean3`, `0x103CC8`): the centre at
/// weight 1 − |p|, with the positive clip for p > 0, else the negative one.
pub fn brake_pair(c: [usize; 3], p: f32) -> (usize, usize, f32) {
    (c[1], if p > 0.0 { c[2] } else { c[0] }, crate::fpu::fsub(1.0, p.abs()))
}

/// `anim_track_advance` (`0x3132D8`) on a sub-clip's time: on by `step`
/// (the sub-clip's rate × the instance's × the step, by the caller) in the
/// EE's `add.s`; a looping one out of [0, length) brought back by the
/// floor of time ÷ length (`div.s`, cut to an integer, one less when that
/// overshot) lengths, `sub.s`/`mul.s`. One that doesn't loop is held at
/// its ends: at 0 once at or below it, at its length once at or past it
/// (`0x313330`–`0x313370`).
pub fn track_advance(time: f32, step: f32, length: f32, looping: bool) -> f32 {
    use crate::fpu::{fadd, fdiv, fsub, mul};
    let t = fadd(time, step);
    if !looping {
        return if t <= 0.0 { 0.0 } else if length <= t { length } else { t };
    }
    if length <= 0.0 || (0.0 <= t && t < length) {
        return t;
    }
    let q = fdiv(t, length);
    let mut k = (q as i32) as f32;
    if q < k {
        k = fsub(k, 1.0);
    }
    fsub(t, mul(length, (k as i32) as f32))
}

/// The seconds a frame lasts, as the game's lengths take it (gp−0x322C,
/// gp−0x3238).
pub const FRAME_TIME: f32 = 0.033_333_335;

/// A clip's length in seconds as the game counts it: its loop period, from
/// the first frame to the last, (frames − 1) × [`FRAME_TIME`] in the EE's
/// arithmetic (a sub-clip's length, `0x313978`; `anim_length`,
/// `0x3124B8`). For some frame counts (26, 28, 30, …) it is an ulp below
/// the quotient by 30, which an exact end test (`anim_track_advance`)
/// feels.
pub fn clip_length(bank: &afl::Bank, clip: usize) -> f32 {
    bank.clips.get(clip).map_or(1.0, |c| crate::fpu::mul(f32::from(c.frames.max(2) - 1), FRAME_TIME))
}

/// A driven motion whose anim plays one clip by the step (update kinds
/// 0–2: `0x1048C0`, `0x104940`, `0x1049C0`), and whether it loops (kind 2):
/// the crashes (`crate::crash::clip`, by their anim id), the riding
/// turn round and stop (anims 0x15 and 4, kind 0), the wobble (kind 1),
/// the rail catch, the rail spins and the grabs (kind 0). Its owner sets its time
/// while it is the track's newest; fading out under a newer one, the
/// game's instance goes on by its kind, from the step (`anim_track_advance`
/// at its own rate). The other driven owners' kinds read the rider (the
/// press's blends, the prewind's hold, the gate's rock, the grabs' starts
/// and holds) and stay as they were left, but the crouch's prewind pose,
/// which kind 7 holds at the prewind as the rider has it ([`pick`]), and
/// the gate's, at the rock its state left (the race sets it).
fn plain_driven(key: u32) -> Option<bool> {
    match key >> 16 {
        0x3 => crate::crash::clip(key as u16).map(|c| c.looping),
        0xB if matches!(key & 0xFFFF, 0x15 | 0x4) => Some(false),
        // The press's landings into it (0x1A, 0x22: clips 331, 340, update
        // kind 1) and its switches (0x17, 0x1F: 325, 326, kind 0); its
        // scrubbed clips follow the rider's records instead.
        0x6 if matches!(key & 0xFFFF, 331 | 340 | 325 | 326) => Some(false),
        // The wobble's anims (0x37–0x3C, clips 204–209: update kind 1,
        // `0x104940`, records at `0x446B94`), the rail catches (0x44–0x46,
        // clips 157–159) and the rail spins (0x31–0x36, clips 219–224),
        // both kind 0 (records at `0x446D00`, `0x446AEC`), and the grabs'
        // starts and tweaks (anims 71–85, 92–106: kind 0, records at
        // `0x446D54`, `0x446FA0`), at their instance's rate (−1 for a start
        // let go early, held at 0).
        0x1 | 0x4 | 0x5 | 0x8 => Some(false),
        _ => None,
    }
}

/// Advances `p` by `dt` seconds. For a lean blend, sub-clip 0 changes with
/// the lean, keeping its phase (`0x103E28`).
pub fn advance(bank: &afl::Bank, p: &mut Playing, dt: f32, lean: &Inputs) {
    if p.driven.is_some() {
        // Its owner keeps its time, but a grab's start let go plays on
        // backwards by itself (rate −1, `grab_state`), held at 0 as
        // `anim_track_advance` holds a clip that isn't looping.
        if p.rate < 0.0 {
            p.time = crate::fpu::add(p.time, dt).max(0.0);
        }
        return;
    }
    if let Some(blend) = p.blend {
        let (first, _, _) = blend.pair(lean);
        if first != p.clip {
            // Sub-clip 0 set to the new clip at its phase (`0x103EF4`):
            // the new length × (time ÷ the old length).
            p.time = crate::fpu::mul(clip_length(bank, first), crate::fpu::fdiv(p.time, clip_length(bank, p.clip)));
            p.clip = first;
        }
    }
    // As the EE sums it, a loop wrapped at its length
    // (`anim_track_advance`), so a clip plays out on the game's step.
    p.time = track_advance(p.time, dt, clip_length(bank, p.clip), p.looping);
}

/// An Uber grind's clip and time on the top layer: its start, hold and
/// end at the piece's anim time, and the held pose (update kind 10,
/// `anim_kind_pose`) one of two clips by the grind blend's sign (`+0x238`,
/// `grind_lean`), scrubbed by its size.
pub fn uber_grind_clip(u: &crate::trick::UberGrind, grind_lean: f32) -> (usize, f32) {
    let crate::trick::UberGrindClips { start, hold, pose, catch, end } = crate::trick::UBER_GRINDS[u.which];
    let k = usize::from(u.anim - (0xD5 + 8 * u.which as u16));
    match k {
        0..=3 => (start[k].0, u.anim_time),
        4 => (hold.0, u.anim_time % (f32::from(hold.1 - 1) / 30.0)),
        5 => {
            let (clip, frames) = pose[usize::from(grind_lean < 0.0)];
            (clip, grind_lean.abs().min(1.0) * f32::from(frames - 1) / 30.0)
        }
        6 => (catch.0, u.anim_time),
        _ => (end.0, u.anim_time),
    }
}

/// The gate's anim 0 (clip 32, 35 frames) held at the rock × its length
/// (update kind 8, `anim_kind_gate_rock`, `0x1045D8`).
pub fn gate_rock_time(rock: f32) -> f32 {
    rock * 34.0 / 30.0
}

/// A clip's frame at `time` seconds, looped or held at its end.
pub fn frame_at(bank: &afl::Bank, clip: usize, time: f32, looping: bool) -> Option<f32> {
    let c = bank.clips.get(clip)?;
    let last = f32::from(c.frames.max(1) - 1);
    let frame = time * afl::FPS;
    Some(if looping && last > 0.0 { frame.rem_euclid(last) } else { frame.min(last) })
}

/// A marker's time: its frame × 1/30 (`anim_start_clip`, `0x311C28`).
pub fn marker_time(frame: u16) -> f32 {
    crate::fpu::mul(f32::from(frame), FRAME_TIME)
}

/// The ids of `clip`'s sound markers (`afl::Marker::sound`) an instance
/// passed going from `from` to `to` (`anim_track_advance`, `0x3132D8`,
/// through `anim_markers_between`, `0x313590`): forward those in
/// (`from`, `to`], backward in [`to`, `from`); a looping clip that wrapped
/// once, from `from` to its end (or start) and on from the other end
/// (excluded). A new instance (`from` none) counts from 0 and takes a
/// marker at 0 too (`+0xC4`'s `0x313660`, set as a sub-clip is started).
pub fn passed_sounds(bank: &afl::Bank, clip: usize, from: Option<f32>, to: f32, looping: bool, rate: f32, length: f32) -> Vec<u16> {
    let markers = bank.markers(clip);
    if markers.iter().all(|m| m.sound().is_none()) {
        return Vec::new();
    }
    passed_markers(bank, clip, from, to, looping, rate, length).into_iter().filter_map(|k| markers[k].sound()).collect()
}

/// The bits of `clip`'s markers an instance passed going from `from` to
/// `to`, as [`passed_sounds`] counts them: `anim_start_clip` (`0x311C28`)
/// gives the clip's i-th marker bit i, and `anim_markers_between`
/// (`0x313590`) sets the bits passed in the instance's `+0xB0` and, new
/// there, `+0xB8`.
pub fn passed_markers(bank: &afl::Bank, clip: usize, from: Option<f32>, to: f32, looping: bool, rate: f32, length: f32) -> Vec<usize> {
    let markers = bank.markers(clip);
    let between = |a: f32, b: f32, t: f32| if a < b { a < t && t <= b } else { b <= t && t < a };
    let start = from.is_none();
    let t0 = from.unwrap_or(0.0);
    let wrapped = looping && !start && if rate >= 0.0 { to < t0 } else { to > t0 };
    markers
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            let t = marker_time(m.frame);
            if wrapped {
                if rate >= 0.0 { between(t0, length, t) || between(0.0, to, t) } else { between(t0, 0.0, t) || between(length, to, t) }
            } else {
                (start && t == t0) || between(t0, to, t)
            }
        })
        .map(|(k, _)| k)
        .collect()
}

/// A rider's animation: its clips and what the blends read.
#[derive(Default, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Anim {
    pub clips: Clips,
    pub inputs: Inputs,
    /// The body's bump absorption (`Rider+0x2C8`, cm, the model's scale
    /// in it): `rider_pose` moves the root along its Z by it, the board bone
    /// with it; and the target it eases to at 100 cm/s (`+0x2D0`).
    pub body: f32,
    body_target: f32,
    /// [`Anim::body`] before its last easing.
    body_was: f32,
    /// The sound markers its instances passed in the last step, by id
    /// (`anim_marker_sounds`, [`Anim::advance`]).
    pub sounds: Vec<u16>,
    /// The board bones' locals the last pose left in the model
    /// (`Model+0x24`), which a pose whose instances lack the board's part
    /// keeps ([`crate::pose::Body::board_local`]).
    pub board_kept: Option<crate::pose::BoardPose>,
    /// The feet's places on the board for the model's scale they were
    /// taken at ([`crate::model::Model::feet`], `Rider+0x8F0`–`+0x930`).
    pub feet: Option<(f32, [crate::model::World; 2])>,
}

/// A rider posed in the game's arithmetic ([`Library::pose_exact`]).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Exact {
    /// The blender's locals (`Model+0x24`, `+0x28`).
    pub locals: crate::model::Locals,
    /// Every bone in the world (`Model+0x2C`).
    pub world: [crate::model::World; crate::model::BONES],
    /// The leaned root (`rider_pose`'s, the drawn matrix's: `+0x160`).
    pub root: (Vec3, glam::Vec4),
    /// The board root's and the hips' local places × the scale lanes.
    pub board_local: Vec3,
    pub hips_local: Vec3,
}

/// The blender's weight snap: below 0.03 counts as 0, from 0.97 as 1.
pub fn snap(w: f32) -> f32 {
    if w < 0.03 {
        0.0
    } else if w >= 0.97 {
        1.0
    } else {
        w
    }
}

impl Anim {
    /// `rider_place` (0x11D660): clear the controller, install the placement
    /// motion at full weight, and reset the cleared rider pose inputs.
    /// Stance's root turn is represented by `Board::pose_frame` here.
    pub fn placed(&mut self, motion: Motion, mirror: bool) {
        *self = Anim::default();
        self.clips.reset();
        self.clips.mirror = mirror;
        self.inputs.mirror = mirror;
        self.clips.start(motion, 0.23);
        self.clips.placement_idle = matches!(motion, Motion::Clip { clip: 115, .. });
    }

    /// The gate's entry as `rider_restart` (`0x11D390`) makes it:
    /// `rider_set_state(6)` enters the gate at once (`state_gate_enter`,
    /// `0x12BE20`), which resets the anim controller, takes the stance into
    /// its mirror flag and plays anim 0 (clip 32, update kind 8) with no
    /// blend: alone, at full weight, held at the cleared rock (0). The rider stands in it from its restart,
    /// through the intro's handover and the screen before the race, whose
    /// paused step (`0x120ED8`) poses it without moving the rock.
    pub fn gate_enter(&mut self, mirror: bool) {
        *self = Anim::default();
        self.clips.reset();
        self.clips.mirror = mirror;
        self.inputs.mirror = mirror;
        self.clips.drive(0x9_0020, 32, gate_rock_time(0.0), None, 0.23);
    }

    /// A step of `dt` s (the blender's): the motions' times (a lean blend's
    /// sub-clip following the lean) and fades ([`Clips::step`]); on layer 1
    /// the reactions' time and age (each goes at its end or faded out) and
    /// the overlays' ([`Overlay::step`]).
    ///
    /// Then, as `rider_anim_update_kind` (`0x1036A0`) follows each
    /// instance's update with `anim_marker_sounds` (`0x103AA0`): the sound
    /// markers each passed since it was last looked at, into
    /// [`Anim::sounds`] (the caller keeps a local human's, as the game
    /// asks only for those). A reaction that plays out this step has its
    /// markers looked at first. The grabs' overlays aren't looked at (no
    /// overlay clip has a sound marker).
    pub fn advance(&mut self, bank: &afl::Bank, dt: f32) {
        let lean = self.inputs;
        let c = &mut self.clips;
        c.step(bank, dt, 1.0, &lean);
        self.sounds.clear();
        let length = |clip| clip_length(bank, clip);
        if !c.empty {
            for p in std::iter::once(&mut c.current).chain(c.fading.iter_mut().map(|f| &mut f.playing)) {
                self.sounds.extend(passed_sounds(bank, p.clip, p.marked, p.time, p.looping, p.rate, length(p.clip)));
                p.marked = Some(p.time);
            }
        }
        for slot in [&mut c.reaction, &mut c.reaction_faded] {
            if let Some(mut r) = *slot {
                let keep = r.step(dt, length(r.clip));
                self.sounds.extend(passed_sounds(bank, r.clip, r.marked, r.time, false, r.rate, length(r.clip)));
                r.marked = Some(r.time);
                *slot = keep.then_some(r);
            }
        }
        c.overlays.retain_mut(|o| o.step(dt));
    }

    /// `board_rootg`'s place in the model (cm, Z up, before the model's
    /// scale) as the blender poses it (`anim_blend`): each motion's part-1
    /// channel, mirrored riding switch, the layer's motions averaged by
    /// weight ([`average`]), then the layer-1 overlay and a full-body
    /// reaction over it by their weights. A board root bone, its local
    /// place is its model place. An instance whose clip has no board part
    /// (part 1: the crash 0x169's clip 426, the cloth's, …) doesn't write
    /// the board's bones, which the others then pose alone; with none
    /// writing them, `None`: the model keeps what it had (`Model+0x24`).
    pub fn board_root(&self, lib: &Library) -> Option<Vec3> {
        let bank = lib.bank();
        let playing = |p: &Playing| -> Option<Vec3> {
            // Through its root transform, a root bone.
            let at = |clip: usize, frame: f32| lib.board_at(&bank, clip, frame, p.mirror).map(|v| p.root.apply(v, Quat::IDENTITY).0);
            // Two sub-clips weighed as the blender does; one without the
            // part leaves the other's.
            let pair = |a: Option<Vec3>, b: Option<Vec3>, w0: f32, w1: f32| match (a, b) {
                (Some(a), Some(b)) => Some(if w0 > 0.0 { a.lerp(b, w1 / (w0 + w1)) } else { b }),
                (a, b) => a.or(b),
            };
            let Some(blend) = p.blend else {
                let a = at(p.clip, frame_at(&bank, p.clip, p.time, p.looping)?);
                return match p.second {
                    Some((clip, time, w)) => {
                        let (w0, w1) = (snap(1.0 - w), snap(w));
                        if w1 == 0.0 {
                            return a;
                        }
                        let b = frame_at(&bank, clip, time, true).and_then(|f| at(clip, f));
                        pair(a, b, w0, w1)
                    }
                    None => a,
                };
            };
            let (first, second, w) = blend.pair(&self.inputs);
            let (w0, w1) = (snap(w), snap(1.0 - w));
            let phase = (p.time / clip_length(&bank, first)).rem_euclid(1.0);
            let a = at(first, phase * clip_length(&bank, first) * afl::FPS);
            if w1 == 0.0 {
                return a;
            }
            let b = at(second, phase * clip_length(&bank, second) * afl::FPS);
            pair(a, b, w0, w1)
        };
        let c = &self.clips;
        // Layer 1's overlays and full-body reactions over layer 2's motions;
        // the masked ones (a punch's spine and arms) leave the board be.
        let mut xs = Vec::new();
        for o in &c.overlays {
            if let Some(pose) = frame_at(&bank, o.clip, o.time, true).and_then(|f| lib.board_at(&bank, o.clip, f, o.mirror)) {
                xs.push(Instance { layer: 1, weight: o.weight, pose: o.root.apply(pose, Quat::IDENTITY).0, mask: None });
            }
        }
        for r in c.reaction.iter().chain(&c.reaction_faded).filter(|r| r.mask == crate::pose::BoneMask::All) {
            // Its own mirror flag and root transform, as an overlay's.
            if let Some(pose) = frame_at(&bank, r.clip, r.time, false).and_then(|f| lib.board_at(&bank, r.clip, f, r.mirror)) {
                xs.push(Instance { layer: 1, weight: r.weight(clip_length(&bank, r.clip)), pose: r.root.apply(pose, Quat::IDENTITY).0, mask: None });
            }
        }
        // Each motion's sub-clips as instances of their own, as the body's
        // pose takes them (`anim_track_instances`, `anim_sub_weight`: the
        // motion's weight × the sub-clip's, so a fading motion's sub-clip
        // under 0.03 drops out of the blend on its own).
        let subs = |p: &Playing| -> Vec<(f32, Vec3)> {
            let at = |clip: usize, frame: f32| lib.board_at(&bank, clip, frame, p.mirror).map(|v| p.root.apply(v, Quat::IDENTITY).0);
            let mut out = Vec::with_capacity(2);
            let mut push = |w: f32, v: Option<Vec3>| out.extend(v.map(|v| (w, v)));
            match p.blend {
                None => {
                    let a = frame_at(&bank, p.clip, p.time, p.looping).and_then(|f| at(p.clip, f));
                    match p.second {
                        Some((clip, time, w)) => {
                            push(1.0 - w, a);
                            push(w, frame_at(&bank, clip, time, true).and_then(|f| at(clip, f)));
                        }
                        None => push(1.0, a),
                    }
                }
                Some(blend) => {
                    let (first, second, w) = blend.pair(&self.inputs);
                    let phase = (p.time / clip_length(&bank, first)).rem_euclid(1.0);
                    push(w, at(first, phase * clip_length(&bank, first) * afl::FPS));
                    push(1.0 - w, at(second, phase * clip_length(&bank, second) * afl::FPS));
                }
            }
            out
        };
        for (w, p) in c.layer().filter(|(w, _)| *w >= 0.03) {
            xs.extend(subs(p).into_iter().map(|(sub, pose)| Instance { layer: 2, weight: w * sub, pose, mask: None }));
        }
        blend(&xs).or_else(|| if c.empty { Some(lib.rest) } else { playing(&c.current) })
    }
}

impl Anim {
    /// What the blender takes this tick (`anim_update`, `0x3122C0`:
    /// `anim_track_instances` over the six tracks), highest layer first:
    /// layer 0's hold of a wound-up punch or held block (the blender's
    /// layer 3, over the spine and arms); layer 1's overlays, punches,
    /// blocks, reactions and glances, newest first (2); layer 2's motions,
    /// newest first, each active sub-clip an instance of its own, its
    /// weight the motion's × the sub-clip's (`anim_sub_weight`) (1). Each
    /// with its clip's time, its mirror flag and its root transform (the
    /// stance flag's half turn in it, [`Clips::follow_stance`]).
    pub fn insts(&self, lib: &Library, bank: &afl::Bank) -> Vec<crate::model::Inst> {
        use crate::fpu::mul;
        use crate::model::Inst;
        let Some(skeleton) = lib.skeleton.as_ref() else { return Vec::new() };
        let mask = |m: crate::pose::BoneMask| m.index().map_or(u64::MAX, |k| skeleton.masks[k].iter().enumerate().filter(|(_, b)| **b).fold(0u64, |a, (i, _)| a | 1 << i));
        let spine = mask(crate::pose::BoneMask::Spine);
        let root = |r: &Root| (r.offset.extend(0.0), glam::Vec4::from(r.rot));
        let none = root(&self.clips.root);
        let inst = |layer: u8, clip: usize, time: f32, weight: f32, mask: u64, (offset, rot): (glam::Vec4, glam::Vec4), mirror: bool| Inst { clip, time, layer, weight, mask, offset, rot, mirror };
        // A looping clip's time within its length, as its track keeps it.
        let looped = |clip: usize, time: f32| {
            let length = clip_length(bank, clip);
            if length > 0.0 && time >= length { time.rem_euclid(length) } else { time }
        };
        let inputs = &self.inputs;
        let c = &self.clips;
        let mut xs = Vec::new();
        if let Some((clip, time, w)) = inputs.fight[1] {
            xs.push(inst(3, clip, looped(clip, time), w, spine, none, inputs.fight_mirror[1]));
        }
        let mut layer1 = Vec::new();
        for o in &c.overlays {
            layer1.push((o.seq, inst(2, o.clip, looped(o.clip, o.time), o.weight, u64::MAX, root(&o.root), o.mirror)));
        }
        let mirrors = [inputs.fight_mirror[0], inputs.fight_faded_mirror[0], inputs.fight_faded_mirror[1]];
        for ((&(clip, time, w), &mirror), &seq) in inputs.fight[..1].iter().chain(&inputs.fight_faded).zip(&mirrors).zip(&inputs.fight_seq).filter_map(|((x, m), s)| x.as_ref().map(|x| ((x, m), s))) {
            layer1.push((seq, inst(2, clip, time, w, spine, none, mirror)));
        }
        for r in c.reaction.iter().chain(&c.reaction_faded) {
            layer1.push((r.seq, inst(2, r.clip, r.time, r.weight(clip_length(bank, r.clip)), mask(r.mask), root(&r.root), r.mirror)));
        }
        layer1.sort_by_key(|&(seq, _)| std::cmp::Reverse(seq));
        xs.extend(layer1.into_iter().map(|(_, x)| x));
        for (w, p) in c.layer() {
            let rt = root(&p.root);
            let mut push = |clip: usize, time: f32, sub: f32| xs.push(inst(1, clip, time, mul(w, sub), u64::MAX, rt, p.mirror));
            match p.blend {
                None => {
                    let time = if p.looping { looped(p.clip, p.time) } else { p.time };
                    match p.second {
                        Some((clip, t2, sw)) => {
                            push(p.clip, time, crate::fpu::fsub(1.0, sw));
                            push(clip, looped(clip, t2), sw);
                        }
                        None => push(p.clip, time, 1.0),
                    }
                }
                Some(blend) => {
                    // Sub-clip 1 at sub-clip 0's phase of its own length
                    // (`0x103F8C`): (t₀ ÷ l₀) × l₁; weighing 1 − w.
                    let (first, second, sw) = blend.pair(inputs);
                    let t0 = if first == p.clip { p.time } else { crate::fpu::mul(clip_length(bank, first), crate::fpu::fdiv(p.time, clip_length(bank, p.clip))) };
                    push(first, t0, sw);
                    push(second, crate::fpu::mul(crate::fpu::fdiv(t0, clip_length(bank, first)), clip_length(bank, second)), blend.second_weight(inputs));
                }
            }
        }
        xs
    }
}

/// The animation bank (`basic.afl`) and `board_rootg`'s rest place and
/// mirror rule (the first bone of `board_BindingsA.mpf`: its partner's
/// channels, its translation scaled by the record's fourth vector).
pub struct Library {
    data: Vec<u8>,
    /// The bank's header and clips, parsed once.
    head: afl::Head,
    rest: Vec3,
    mirror: (usize, Vec3),
    /// The skeleton every rider shares (`crate::pose`), for the body's
    /// collision spheres.
    pub skeleton: Option<crate::pose::Skeleton>,
    /// The model in the game's arithmetic ([`crate::model::Model`]).
    pub model: Option<crate::model::Model>,
}

impl Library {
    /// From the bank's bytes and the bindings' (if any); none if the bank
    /// doesn't parse.
    pub fn new(afl_data: Vec<u8>, bindings: Option<&[u8]>, skeleton: Option<&[u8]>) -> Option<Self> {
        let binding_bones = bindings.and_then(|b| mpf::parse(b).ok()).and_then(|m| m.into_iter().next()).map(|m| m.bones);
        let bone = binding_bones.as_ref().and_then(|b| b.first());
        let (rest, mirror) = bone.map_or((Vec3::ZERO, (0, Vec3::ONE)), |b| {
            (Vec3::from(b.position), (usize::try_from(b.mirror_partner).unwrap_or(0), Vec3::new(b.scale[0], b.scale[1], b.scale[2])))
        });
        let bones = skeleton.and_then(|b| mpf::parse(b).ok()).and_then(|m| m.into_iter().find(|m| m.file_id == 0 && !m.bones.is_empty())).map(|m| m.bones);
        let model = bones.as_deref().zip(binding_bones.as_deref()).and_then(|(b, d)| crate::model::Model::new(b, d));
        let (skeleton, head) = {
            let bank = afl::parse(&afl_data).ok()?;
            (bones.map(|b| crate::pose::Skeleton::new(b, binding_bones.as_deref(), Some(&bank))), bank.head())
        };
        Some(Library { data: afl_data, head, rest, mirror, skeleton, model })
    }

    /// From the extracted `DATA/CHAR` folder: the bank, the board's
    /// bindings, and the skeleton (any rider's top; Zoe's).
    pub fn load(char_dir: &Path) -> Option<Self> {
        let afl_data = ssx3_formats::data::read(char_dir.join("ANM.BIG/data/char/basic.afl")).ok()?.to_vec();
        let bindings = ssx3_formats::data::read(char_dir.join("MDLPS2.BIG/board_BindingsA.mpf")).ok();
        let skeleton = ssx3_formats::data::read(char_dir.join("MDLPS2.BIG/zoe_TopA.mpf")).ok();
        Self::new(afl_data, bindings.as_deref(), skeleton.as_deref())
    }

    /// A rider posed as the game poses it, in its arithmetic
    /// ([`crate::model`]): the instances ([`Anim::insts`], the stance's half
    /// turn taken into the roots first) blended; the root leaned
    /// ([`Board::posed_root`]) about the board root's and the hips' local
    /// places as blended; then `rider_pose` (the absorption, `model_fk`,
    /// the board's alignment, the leg IK; `placing`, state 0xD, without
    /// the absorption and the IK). None without the model.
    pub fn pose_exact(&self, anim: &mut Anim, b: &Board, placing: bool) -> Option<Exact> {
        use crate::fpu::mul;
        use crate::model::{BOARD_ROOT, Inst, Posing};
        let m = self.model.as_ref()?;
        let bank = self.bank();
        anim.clips.follow_stance(b.stance());
        let insts = anim.insts(self, &bank);
        let locals = m.blend(&bank, &insts);
        let s = b.size();
        let scale = glam::Vec4::new(s, s, s, 1.0);
        let sc = |v: glam::Vec4| Vec3::new(mul(v.x, s), mul(v.y, s), mul(v.z, s));
        let (board_local, hips_local) = (sc(locals.t[BOARD_ROOT]), sc(locals.t[0]));
        let (p, q) = b.posed_root(board_local, hips_local);
        let feet = match anim.feet {
            Some((k, f)) if k == s => Some(f),
            _ => {
                let id = glam::Vec4::new(-0.0, -0.0, -0.0, 1.0);
                let setup = m.blend(&bank, &[Inst { clip: crate::pose::SETUP_CLIP, time: 0.0, layer: 1, weight: 1.0, mask: u64::MAX, offset: glam::Vec4::ZERO, rot: id, mirror: false }]);
                let f = m.feet(&setup, scale);
                anim.feet = f.map(|f| (s, f));
                f
            }
        };
        let posing = Posing {
            root: (p.extend(1.0), q),
            absorb: if placing { 0.0 } else { anim.body },
            lost_board: b.lost_board.map(|l| (l.pos.extend(1.0), glam::Vec4::from(l.rot))),
            scale,
            align: b.smooth.align.value,
            normal: b.ground.board_normal,
            raise: b.ground_mode.raise,
            raise_dir: b.ground_normal(),
            ik: if placing { 0.0 } else { b.posed.ik_weight },
            feet,
        };
        let world = m.pose(&locals, &posing);
        Some(Exact { locals, world, root: (p, q), board_local, hips_local })
    }

    /// The body's sphere centres for a rider ([`crate::pose::Skeleton::body`]),
    /// as offsets from its board's position: the model in the board's own
    /// frame (`Board::up`, the drawn spin and flip, turned round with the
    /// stance flag), at the lean's shift and the body's bump absorption,
    /// tilted by the lean, the board aligned to the ground (weight 1
    /// riding, 0.7 in the air).
    pub fn body(&self, anim: &Anim, b: &Board) -> Option<crate::pose::Body> {
        let skeleton = self.skeleton.as_ref()?;
        skeleton.body(&self.bank(), &anim.clips, &anim.inputs, &self.frame(anim, b))
    }

    /// The hips' (the root bone's) model transform, before the scale, in
    /// `clip` at `time` (`anim_pose_once`, `anim_sample_part_root`: the
    /// controller's root the identity).
    pub fn root_at(&self, clip: usize, time: f32, mirror: bool) -> Option<(Vec3, Quat)> {
        let skeleton = self.skeleton.as_ref()?;
        let bank = self.bank();
        let pose = skeleton.clip_pose(&bank, clip, frame_at(&bank, clip, time, false)?, mirror)?;
        skeleton.model(&pose).first().copied()
    }

    /// The hips (the root bone) as `anim_sample_part_root` (`0x30EA00`)
    /// gives them for `clip` at `time` played by the controller as it
    /// stands (`anim_pose_once`: its mirror flag and root transform, the
    /// stance flag's half turn in it), in the game's arithmetic: the
    /// translation unscaled and the rotation.
    pub fn part_root(&self, clips: &Clips, clip: usize, time: f32) -> Option<(Vec3, Quat)> {
        let m = self.model.as_ref()?;
        let bank = self.bank();
        let inst = crate::model::Inst { clip, time, layer: 1, weight: 1.0, mask: u64::MAX, offset: clips.root.offset.extend(0.0), rot: glam::Vec4::from(clips.root.rot), mirror: clips.mirror };
        let l = m.blend(&bank, &[inst]);
        Some((l.t[0].truncate(), Quat::from_vec4(l.r[0])))
    }

    /// Every bone of a rider's model as [`Library::body`] poses it, as
    /// offsets from its board's position.
    pub fn bones(&self, anim: &Anim, b: &Board) -> Option<Vec<Vec3>> {
        if let Some(e) = self.pose_exact(&mut anim.clone(), b, false) {
            return Some(e.world.iter().take(crate::model::BODY).map(|w| w.0.truncate() - b.pos).collect());
        }
        let skeleton = self.skeleton.as_ref()?;
        skeleton.posed(&self.bank(), &anim.clips, &anim.inputs, &self.frame(anim, b)).map(|p| p.places)
    }

    /// Where and how a rider's model stands ([`crate::pose::BodyFrame`]).
    fn frame(&self, anim: &Anim, b: &Board) -> crate::pose::BodyFrame {
        let p = b.pose_frame();
        crate::pose::BodyFrame {
            side: p.drawn.x_axis,
            forward: p.drawn.y_axis,
            up: p.drawn.z_axis,
            rest: p.rest,
            root: p.shift,
            absorb: anim.body,
            lean: p.lean,
            stand: p.stand,
            scale: b.size(),
            // The board aligns to the board's normal (`+0x390`) in every
            // state (`rider_pose`, `0x11EE08`): off the snow it keeps the
            // last ground's, which only the ground step and post-step write.
            normal: b.ground.board_normal,
            align: b.smooth.align.value,
            ik: b.posed.ik_weight,
            root_turn: p.root_turn,
            board_kept: anim.board_kept,
        }
    }

    /// `board_rootg`'s rest place (the bindings' first bone), where the
    /// model's board stands before any anim has posed it.
    pub fn rest(&self) -> Vec3 {
        self.rest
    }

    pub fn bank(&self) -> afl::Bank<'_> {
        afl::Bank::with_head(&self.data, &self.head)
    }

    /// `board_rootg`'s place in one clip at `frame`.
    fn board_at(&self, bank: &afl::Bank, clip: usize, frame: f32, mirror: bool) -> Option<Vec3> {
        match bank.sample_part(clip, 1, frame) {
            Some(v) if v.len() >= 12 => Some(if mirror {
                let s = &v[6 * self.mirror.0.min(1)..];
                Vec3::new(s[0], s[1], s[2]) * self.mirror.1
            } else {
                Vec3::new(v[0], v[1], v[2])
            }),
            _ => None,
        }
    }
}

/// A reaction (`rider_reaction`, `0x115B58`), from the riding, press,
/// grind and finish (phase 2 only) states' step, before the glances: unless
/// layer 2 plays a flourish (category 5) or a landing (10), or layer 1 is
/// busy ([`layer1_busy`]), one asked for within 179
/// ticks starts on layer 1, its clip drawn from the game's random numbers
/// (`anim_pick_variant`, [`pick_variant`]), and either way it's done with.
/// Kinds 5 and 6 only while riding with the anim lean under 0.75. The kind
/// started comes back: kinds 1 and 2 also speak (`speech_reaction_line`).
pub fn react(anim: &mut Anim, b: &Board, tricks: &mut Tricks, rand: &mut crate::rand::Rand) -> Option<u8> {
    // The riding, press and grind states return as `rider_rail_jump`
    // hands over to the crouch, before the reaction (`state_ride_input`).
    if b.finish_pending() || b.jump_handed() {
        return None;
    }
    let c = &mut anim.clips;
    let charging = (b.grounded || b.rail.is_some()) && b.charge > 0.0 || b.states.crouch_air;
    let riding = b.grounded && b.rail.is_none() && b.crash.is_none() && b.gate.is_none() && b.reset.is_none() && b.stall.is_none() && b.anim.wobble.is_none() && !charging;
    let calling = b.finish.map_or_else(|| riding || (b.rail.is_some() || b.grind_waiting()) && !charging && tricks.uber_grind.is_none(), |f| f.phase == 2);
    let flourish = !c.empty && c.current.blend.is_none() && c.current.driven.is_none() && matches!(c.current.clip, 70 | 71);
    // Rail catches (IDs 0x44–0x46) are category 10 too. Only the
    // active instance suppresses a reaction, not a catch fading beneath it.
    let landing = !c.empty && (c.current.driven.is_some_and(|key| key >> 16 == 4)
        || b.anim.landing_clip.filter(|_| b.grounded).is_some_and(|clip| c.current.clip == clip && c.current.time < landing_length(clip)));
    let busy = layer1_busy(c, b);
    let plain = riding && b.press == 0 && b.finish.is_none() && b.smooth.lean.anim.abs() < 0.75;
    if calling && !flourish && !landing && !busy
        && tricks.reaction.is_none_or(|p| p.age >= 0.0)
        && let Some(p) = tricks.reaction.take()
        && p.age <= crate::reaction::WINDOW
        && (p.kind < crate::reaction::METER || plain)
    {
        let (records, mask) = crate::reaction::records(p.kind);
        let masks: Vec<(u32, u32)> = records.iter().map(|r| (100, r.1)).collect();
        if !records.is_empty() {
            let clip = records[pick_variant(&masks, crate::glance::style(b.character), rand)].0;
            // At the controller's rate: `state_finish` sets it to 0.75
            // around its call (phase 2) and back to 1.
            let rate = if b.finish.is_some() { crate::reaction::FINISH_RATE } else { b.anim.rate };
            c.start_reaction(Reaction::new(clip, rate, mask));
            return Some(p.kind);
        }
    }
    None
}

/// The rail catch's clip by the grind stance: anims 0x44 (stances 1, 2),
/// 0x46 (3) and 0x45 (4), clips 157, 159 and 158.
pub fn catch_clip(stance: u8) -> usize {
    match stance {
        3 => 159,
        4 => 158,
        _ => 157,
    }
}

/// Picks a rider's motion from its board ([`pick_motion`] and the states
/// that keep their own anims) and hands the blends the lean the race keeps
/// (`crate::lean`). Once a step, after it; the body's bump absorption
/// moves on here.
/// After the anims' choice, what the board's next step reads of the
/// landing's anim (`anim_current_category`, 10 while it plays): its clip's
/// own time while it is layer 2's current instance ([`crate::board::Anims::landing_anim`]).
pub fn note_landing(anim: &Anim, b: &mut Board) {
    let c = &anim.clips;
    let own = |clip: usize| !c.empty && c.current.clip == clip && c.current.blend.is_none() && c.current.driven.is_none();
    let now = b.anim.landing_clip.filter(|&clip| own(clip)).map(|_| c.current.time);
    // Played and then replaced (by riding as it played out, a crouch, a
    // fall), the landing is over: the category the game's states read is
    // the current instance's, and only a touchdown starts a landing again.
    // (The port's choice reads the time since the touchdown until the
    // landing plays, and would start it again.)
    if b.anim.landing_anim.is_some_and(|t| t.is_some()) && now.is_none() {
        (b.anim.landing_clip, b.anim.landing_id) = (None, None);
    }
    b.anim.landing_anim = Some(now);
}

impl Anim {
    /// Mode 0 left in this tick's state step ([`crate::board::Anims::left_in_state`]):
    /// `ground_leave` aimed the absorption at 0 before the tick's smoothing
    /// (`rider_smooth_values`), where the port eased it after the last step
    /// toward the ground's target: eased again from where it stood.
    pub fn absorb_left(&mut self, b: &Board) {
        self.body_target = 0.0;
        self.body = crate::lean::approach(self.body_was, 0.0, 100.0 * crate::board::DT * b.time_scale);
    }

    /// The game's bump absorption at a row (a resync): its value, rate and
    /// target after the row's step. The port's has moved on to the next
    /// tick's value by then (it smooths after the step, the game before
    /// the next), so it takes that.
    pub fn take_body(&mut self, value: f32, rate: f32, target: f32) {
        self.body = crate::lean::approach(value, target, rate);
        (self.body_target, self.body_was) = (target, value);
    }
}

/// A driven motion revived by its start ([`Clips::revived`]): its owner
/// takes up the time it came back at, as the game's instance goes on from
/// it (a grab's start or tweak, the wobble, the rail catch, a rail spin, a
/// crash's anim, the turn round). The race calls it after each pick.
pub fn adopt_revival(anim: &mut Anim, b: &mut Board, tricks: &mut Tricks) {
    let Some((key, t)) = anim.clips.revived.take() else { return };
    match key >> 16 {
        0x3 => {
            if let Some(cr) = b.crash.as_mut().filter(|cr| u32::from(cr.anim) == key & 0xFFFF) {
                cr.time = t;
            }
        }
        // A grab's start or tweak: the new instance's markers are none
        // (`0x313230`), its time set (`0x313A18`) fires those exactly
        // there at the next advance, then those it passes from there.
        0x1 => {
            if let Some(g) = tricks.anim.as_mut().filter(|g| g.clip.clip as u32 == key & 0xFFFF) {
                g.revived_at(t);
            }
        }
        0x4 => {
            if let Some((time, _)) = b.anim.catch_anim.as_mut() {
                *time = t;
            }
        }
        0x5 => {
            if let Some((_, time)) = tricks.rail.as_mut().and_then(|r| r.anim.as_mut()) {
                *time = t;
            }
        }
        0x8 => {
            if let Some((_, time)) = b.anim.wobble.as_mut() {
                *time = t;
            }
        }
        0xB if key == 0xB_0015 => {
            if let Some(time) = b.anim.turning.as_mut() {
                *time = t;
            }
        }
        _ => {}
    }
}

pub fn choose(anim: &mut Anim, b: &Board, tricks: &mut Tricks, clock: f32) {
    pick(anim, b, tricks, clock, true);
}

/// [`choose`] again after the tricks' state step, so what that step starts
/// (the air state's anims, a rail's way off) is drawn this tick, as the
/// game's state step chooses before the physics and the pose; the bump
/// absorption has moved already.
pub fn choose_in_state_step(anim: &mut Anim, b: &Board, tricks: &mut Tricks, clock: f32) {
    pick(anim, b, tricks, clock, false);
}

fn pick(anim: &mut Anim, b: &Board, tricks: &mut Tricks, clock: f32, absorb: bool) {
    let Anim { clips: c, inputs, body, body_target, body_was, .. } = anim;
    // What a motion started now plays mirrored by (the controller's flag),
    // and at the controller's rate.
    c.mirror = b.stance();
    c.rate = b.anim.rate;
    // A grab's start let go before its marker 0 (`grab_state`): its
    // instance's rate is −1, so it plays backwards, held at 0
    // (`anim_track_advance`), as the air idle fades it out.
    if std::mem::take(&mut tricks.grab_let_go) && !c.empty && c.current.driven.is_some_and(|k| k >> 16 == 1) {
        c.current.rate = -1.0;
    }
    // One at its pose holds there (rate 0), fading out under a tweak
    // started in the same step too.
    if std::mem::take(&mut tricks.grab_held) && !c.empty && c.current.driven.is_some_and(|k| k >> 16 == 1) {
        c.current.rate = 0.0;
    }
    {
        let state = RideState {
            air: !b.grounded && !b.states.crouch_air,
            charging: b.grounded && b.charge > 0.0 || b.states.crouch_air,
            skating: b.anim.skate.is_some(),
            brake: b.smooth.brake.value,
            speed: b.speed(),
            crouch: b.smooth.crouch.value,
            lean: b.smooth.lean.value,
            boosting: b.boosts.boost > 0.0,
            powder: matches!(b.ground.surface, 2 | 3),
            surface_4: b.ground.surface == 4,
            anim_lean: if b.stance() { -b.smooth.lean.anim } else { b.smooth.lean.anim },
            // The landing's own time once it plays (it ends as its clip
            // plays out), till then the time since the touchdown; played
            // (the last note had it current) and replaced, over.
            landing: b.anim.landing_clip.filter(|_| b.grounded).map(|clip| {
                let own = c.current.clip == clip && c.current.blend.is_none() && c.current.driven.is_none();
                let played = b.anim.landing_anim.is_some_and(|t| t.is_some());
                (clip, if own { c.current.time } else if played { landing_length(clip) } else { b.ground_time })
            }),
            flourish: b.anim.flourish.map(|f| f.0),
        };
        // In the air the trick keeps the top layer's anim: a grab's
        // (`grab_state`), else the air state's (`state_air_input`). Crouching
        // with a prewind, the crouch's clip leans its way (`0x12EE30`).
        let crouch = crate::air::crouch_clip(tricks.prewind.value, b.stance(), b.grind_stance());
        // A board press (`crate::press`): its anim on the top layer.
        let press = tricks.press.map(|p| p.clip(b));
        let takeoff_plays = tricks.air_anim.is_some_and(|a| a.category() == 9);
        // At the gate (state 6): anim 0 (clip 32, 35 frames) posed at the
        // rock; after a reset anim 1 (clip 33, looping) until the stick goes
        // forward, then anim 2 (clip 34), the push off.
        // What played out in the last anim update (`rider_anim_end`): a
        // landing (anims 0x3D–0x43) or a flourish (0x10, 0x11), end
        // behaviour 4, crossfades to riding (anim 5, `anim_crossfade`
        // `0x3128F8`); the turn round (0x15), end behaviour 3, goes straight
        // on to it at its weight (`anim_swap`). The state's pick then keeps
        // riding or starts another over it, leaving riding to fade from no
        // weight beside it (and come back with its times if riding is
        // picked while it does: `anim_start_clip`'s revival).
        // (The turn round's own clock is the board's, which ends it at its
        // clip's end, 14/30 s: its last tick's time past 13/30.)
        let p = c.current;
        let turned = !c.empty && p.driven == Some(0xB_0015) && p.time > 13.0 / 30.0 && b.anim.turning.is_none() && b.finish.is_none_or(|f| f.turning.is_none());
        if turned {
            let (ride, blend) = clips::RIDE;
            c.swap(Playing { clip: ride.centre(), looping: true, blend: Some(ride), ..Default::default() }, blend);
        } else if c.played_out && !c.empty {
            let landed = p.driven.is_none() && (state.landing.is_some_and(|(clip, _)| clip == p.clip) || p.anim.is_some_and(|id| (0x3D..=0x43).contains(&id)));
            let flourished = p.driven.is_none() && matches!(p.clip, 70 | 71);
            if landed || flourished {
                c.start(clips::RIDE.0, clips::RIDE.1);
                c.played_out = false;
            }
        }
        if let Some(g) = b.gate {
            match g.respawn {
                Some(Some(t)) => c.drive(0x9_0022, 34, t, None, 0.23),
                Some(None) => c.drive(0x9_0021, 33, clock.max(0.0) % (70.0 / 30.0), None, 0.23),
                None => c.drive(0x9_0020, 32, gate_rock_time(g.rock), None, 0.23),
            }
        } else if b.anim.gate_out {
            // The push off's end (`gate_push_off`, `0x12C408`, the rock at
            // 1): anim 6, the fast tuck's lean blend, started in its state
            // step; the riding state picks from the next tick.
            c.start_anim(clips::TUCK_FAST.0, clips::TUCK_FAST.1, None);
        } else if b.reset.is_some() {
            // `state_reset` (0x12F398) plays nothing before or after its
            // midpoint placement; the selected instance keeps running.
        } else if c.placement_idle && b.fall.falling && !absorb {
            // State 4 checks its zero values before choosing a fall anim.
            // Let its input step decide whether placement's ID survives.
        } else if let Some(s) = b.stall {
            // A stall (state 0xB): its anim by phase, the held one posed by
            // the balance (`crate::stall`).
            let (id, clip, t) = s.anim(b);
            let key = 0xA_0000 | (u32::from(id) << 9) | clip as u32;
            // A turning anim's start (`stall_play_anim`): what plays turns
            // back by π in its roots, as the rider has turned round.
            if s.turns() && c.current.driven != Some(key) {
                c.transform_roots(Root::turn(std::f32::consts::PI));
            }
            c.drive(key, clip, t, None, 0.23);
        } else {
            match (tricks.anim, tricks.air_anim, b.crash, b.rail, press, tricks.uber_grind) {
                // Down: the crash state's anim (`crate::crash`).
                (_, _, Some(cr), _, _, _) => c.drive(0x3_0000 | u32::from(cr.anim), cr.clip().clip, cr.time, None, cr.fade),
                _ if b.finish.is_some_and(|f| f.turning.is_some()) => {
                    let t = b.finish.and_then(|f| f.turning).unwrap_or(0.0);
                    c.drive(0xB_0015, 63, t, None, 0.23);
                }
                _ if b.finish.is_some_and(|f| f.phase >= 2) => {
                    let t = b.finish.map_or(0.0, |f| f.standing).min(14.0 / 30.0);
                    c.drive(0xB_0004, 31, t, None, 0.23);
                }
                _ if b.finish.is_some_and(|f| f.braking) => c.start(clips::BRAKE.0, clips::BRAKE.1),
                // Entry and settling without a new pick preserve layer 2.
                _ if b.finish.is_some() => {},
                (_, _, None, _, Some(crate::press::PressClip::At(clip, t)), _) => c.drive(0x6_0000 | clip as u32, clip, t, None, 0.23),
                (_, _, None, _, Some(crate::press::PressClip::Blend(clips, _)), _) => c.start(Motion::Hold(clips), 0.23),
                // On a rail (`state_grind`): from the air the catch anim (0x44,
                // 0x46, 0x45 by stance 1/2, 3, 4), then the grind anim's three
                // clips by its blend (0x12, 0x13, 0x14; update kind 5).
                // An Uber grind (state 0xC, on the rail or off it in the air):
                // its start, hold, held pose (by the grind blend's sign,
                // scrubbed by its size) and end.
                (_, _, None, _, None, Some(u)) => {
                    let (clip, t) = uber_grind_clip(&u, b.smooth.grind_lean.value);
                    c.drive(0x7_0000 | clip as u32, clip, t, None, 0.23);
                }
                // Crouching on a rail (state 2): the crouch's anim, its
                // column the grind stance (`rider_anim_by_prewind`).
                (_, _, None, Some(_), None, None) if b.charge > 0.0 => match crouch.1 {
                    Some(t) => c.drive(0x2_0000 | crouch.0 as u32, crouch.0, t, None, 0.23),
                    None => c.start(Motion::Clip { clip: crouch.0, looping: true }, 0.23),
                },
                (_, _, None, Some(g), None, None) => {
                    let catch = catch_clip(g.stance);
                    let grind = match g.stance {
                        3 => [215, 213, 214],
                        4 => [218, 216, 217],
                        _ => [212, 210, 211],
                    };
                    if let Some((anim, t)) = tricks.rail.and_then(|p| p.anim) {
                        // A rail spin's anim (0x31–0x36, played out).
                        let clip = crate::trick::rail_spin_clip(anim);
                        c.drive(0x5_0000 | clip as u32, clip, t, None, 0.23);
                    } else if let Some((t, _)) = b.anim.catch_anim {
                        c.drive(0x4_0000 | catch as u32, catch, t, None, 0.1);
                    } else {
                        c.start(Motion::Grind(grind), 0.23);
                    }
                }
                // A wobble after a knock (state 3; `rivals::wobble_clip`).
                _ if b.anim.wobble.is_some() && b.crash.is_none() => {
                    let (anim, t) = b.anim.wobble.unwrap_or_default();
                    let (clip, frames) = crate::rivals::wobble_clip(anim);
                    // Held at its end as the anim update holds a clip that
                    // doesn't loop (`anim_track_advance`), till the state
                    // step after ends the wobble.
                    let t = t.min(crate::fpu::mul(f32::from(frames - 1), FRAME_TIME));
                    c.drive(0x8_0000 | clip as u32, clip, t, None, 0.1);
                }
                // Let go by the rail, until the grind state's next step takes
                // it off: what plays goes on, a rail spin's anim to its
                // marker 0.
                _ if b.rails.off.is_some() && !b.grounded => {
                    if let Some((_, Some((anim, t)))) = b.rails.off {
                        let clip = crate::trick::rail_spin_clip(anim);
                        c.drive(0x5_0000 | clip as u32, clip, t, None, 0.23);
                    }
                }
                // Turning round after riding switch (anim 0x15, clip 63): the
                // riding and crouching states hold it as it plays.
                _ if b.anim.turning.is_some() && b.grounded => c.drive(0xB_0015, 63, b.anim.turning.unwrap_or(0.0), None, 0.23),
                // Off the ground, through the riding state's hand-over its
                // anim goes on (the hand-over plays none; `fall_wait` 1
                // stands for the fall's first step); a category-9 anim (a
                // rail's way off) plays on through it.
                _ if b.fall.falling && b.fall.wait > 1 && !b.grounded && !takeoff_plays => {}
                // The fall's first own step comes next: its anim is its
                // state step's, after `rider_attack` (a punch or block held
                // since the fall began keeps what plays), so it is picked
                // there ([`choose_in_state_step`]), not at this tick's end.
                _ if absorb && b.fall.falling && b.fall.wait == 1 && !b.grounded && !takeoff_plays => {}
                // A punch or block playing, the fall's step stops short of
                // its anim (`rider_attack` returned 1).
                _ if b.fall.falling && b.states.attacking && !b.grounded && !takeoff_plays => {}
                // Falling off a lip (state 4, `state_fall`): anim 9, or 10
                // crouched past (1 − |lean|) / 2, the three-clip lean blends.
                _ if b.fall.falling && !b.grounded && !takeoff_plays => {
                    let clips = if b.smooth.crouch.value <= (1.0 - b.smooth.lean.value.abs()) * 0.5 { [55, 54, 56] } else { [55, 53, 56] };
                    c.start(Motion::Lean3(clips), 0.23);
                }
                (Some(grab), _, _, _, _, _) if !b.grounded => {
                    c.drive(0x1_0000 | grab.clip.clip as u32, grab.clip.clip, grab.time, None, 0.23);
                    // At the grab rate, 0 while its pose holds (`grab_state`
                    // sets the instance's `+0x90`): fading out under a tweak
                    // it stays where it held.
                    c.current.rate = grab.rate();
                }
                (None, Some(mut play), _, _, _, _) if state.air => {
                    if c.placement_idle && play.id == crate::air::anim::IDLE {
                        // `state_fall` (0x12F730) keeps an already playing
                        // ID 0x11F. Adopt its time rather than start again.
                        play.time = c.current.time;
                        tricks.air_anim = Some(play);
                        c.current.driven = Some(u32::from(play.id));
                        c.placement_idle = false;
                    }
                    // Revived in the state step (the pick before the
                    // pose), the instance comes back with the times the
                    // last anim update left, and this tick's update moves
                    // it on from them, as the owner was moved already.
                    if c.drive_air(&mut play, tricks.rotation.tilt()) && !absorb {
                        play.advance(crate::board::DT * b.time_scale, b.anim.rate);
                        c.drive_air(&mut play, tricks.rotation.tilt());
                    }
                    tricks.air_anim = Some(play);
                }
                // Crouching with a prewind, its anim, unless a landing plays
                // (`state_crouch_input` leaves a category-10 anim alone).
                _ if state.charging && crouch.1.is_some() && !state.landing.is_some_and(|(clip, t)| t < landing_length(clip)) => c.drive(0x2_0000 | crouch.0 as u32, crouch.0, crouch.1.unwrap_or(0.0), None, 0.23),
                // Crouching in the air off a rail across it: its looping
                // crouch (0x107, 0x102).
                _ if state.charging && crouch.0 != 73 => c.start(Motion::Clip { clip: crouch.0, looping: true }, 0.23),
                _ => {
                    // The skate played out in the anim update (anim 0x16,
                    // end behaviour 3): straight on to riding at its weight
                    // (`anim_swap`), which the state's pick then keeps or
                    // crossfades from.
                    let skate = clips::SKATE.0.centre();
                    if !state.skating && c.current.blend.is_none() && c.current.driven.is_none() && c.current.clip == skate && c.current.time >= crate::board::SKATE_TIME {
                        let (ride, blend) = clips::RIDE;
                        c.swap(Playing { clip: ride.centre(), looping: true, blend: Some(ride), ..Default::default() }, blend);
                    }
                    let (motion, fade) = pick_motion(state, &c.current);
                    // A landing under its anim id (0x3D and 0x3E share clip 151).
                    let landing = matches!(motion, Motion::Clip { clip, looping: false } if state.landing.is_some_and(|(c, _)| c == clip));
                    c.start_anim(motion, fade, b.anim.landing_id.filter(|_| landing));
                }
            }
        }
        // A stop goes with the step that made it (the tweak's is followed
        // by its anim at once).
        c.stop = None;
        let flourish = c.current.blend.is_none() && c.current.driven.is_none() && matches!(c.current.clip, 70 | 71);
        let landing = state.landing.is_some_and(|(clip, t)| c.current.clip == clip && t < landing_length(clip));
        // The body's bump absorption (`ride_ground_step` step 8): each step
        // on the ground the target is (the shift + 10 × the root's drop
        // along the normal) × (1 − 20·dt), within [−20(1 − crouch),
        // 10·crouch], × the model's scale; 0 while layer 2 plays a landing
        // (category 10), a press (4), a flourish (5) or the skate (0x16).
        // Off the ground it aims at 0 (`0x13F410`); either way it moves at
        // 100 cm/s (`rider_smooth_values`). The game smooths before the
        // physics (`riders_tick`'s phase 4); this runs after the step, ahead
        // of the next tick's pose, which so reads the game's value, but a
        // row compared after the step holds the next tick's (`--csv`'s
        // absorb leads the game's by a tick).
        let dt = crate::board::DT * b.time_scale;
        if !absorb {
        } else if b.gate.is_some_and(|g| g.respawn.is_none()) {
            // At the gate, waiting and pushing off (`gate_wait`,
            // `gate_push_off`), the state step sets the shift, its target
            // and its rate (`+0x2C8`–`+0x2D0`) to 75 − 90 × the model's
            // size every tick (`0x115AB0`, size × −90 + 75 in the EE's
            // arithmetic): the rider leans on the bar.
            let v = crate::fpu::fadd(crate::fpu::mul(b.size(), -90.0), 75.0);
            (*body, *body_target) = (v, v);
        } else if b.grounded && b.rail.is_none() && b.stall.is_none() && b.gate.is_none() && b.crash.is_none() {
            let crouch = b.smooth.crouch.value;
            let still = landing || flourish || tricks.press.is_some() || b.anim.skate.is_some();
            // In the EE's arithmetic and order (`0x13E16C`–`0x13E214`).
            use crate::fpu::{add, mul, sub};
            let t = mul(add(*body, mul(b.ground_mode.drop, 10.0)), sub(1.0, mul(dt, 20.0)));
            let (lo, hi) = (mul(sub(1.0, crouch), -20.0), mul(crouch, 10.0));
            let t = if lo <= t { t.min(hi) } else { lo };
            *body_target = if still { 0.0 } else { mul(t, b.size()) };
        } else {
            // Out of physics mode 0 (`ground_leave`, `0x13F410`: the air, a
            // rail, a stall, a tumble) it aims at 0 until the ground step
            // sets it again.
            *body_target = 0.0;
        }
        if absorb {
            *body_was = *body;
            *body = crate::lean::approach(*body, *body_target, 100.0 * dt);
        }
        {
            // A crouch's prewind pose fading out under what plays now: its
            // update kind 7 (`anim_kind_prewind`, `0x104358`) still holds
            // it at the prewind as the rider has it, as the one playing.
            for f in c.fading.iter_mut().filter(|f| f.playing.driven.is_some_and(|key| key >> 16 == 0x2)) {
                f.playing.time = crate::air::prewind_time(f.playing.clip, tricks.prewind.value);
            }
            // So too a press's scrubbed clip fading out (update kinds 13
            // and 14): by the rider's depth and pivot as they go on moving
            // after the press (`Board::smooth_press_stall`).
            for f in c.fading.iter_mut().filter(|f| f.playing.driven.is_some_and(|key| key >> 16 == 0x6)) {
                if let Some(t) = crate::press::Press::scrub_time(f.playing.clip, b) {
                    f.playing.time = t;
                }
            }
            *inputs = Inputs {
                tilt: b.smooth.lean.value,
                air_tilt: tricks.rotation.tilt(),
                anim: b.smooth.lean.anim,
                brake: b.smooth.brake.value,
                mirror: b.stance(),
                // A punch or block (`rider_attack`) and its hold.
                fight: crate::rivals::fight_layers(b.fight).0,
                fight_faded: crate::rivals::fight_layers(b.fight).1,
                fight_mirror: crate::rivals::fight_mirrors(b.fight).0,
                fight_faded_mirror: crate::rivals::fight_mirrors(b.fight).1,
                fight_seq: crate::rivals::fight_seqs(b.fight),
                grind: b.smooth.grind_lean.value,
                // The holds' blend (update kind 15) by the rider's record,
                // which a hold fading out after the press follows too.
                press: (2.0 * b.smooth.press_hold.value - 1.0).clamp(-1.0, 1.0),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    /// A bank of one 31-frame clip with three markers: a sound 0x51 at frame
    /// 0, a sound 0x50 at frame 3, a trick marker at 6.
    fn marker_bank() -> Vec<u8> {
        let mut d = vec![0u8, 0];
        d.extend(1u16.to_le_bytes());
        d.extend([36u32, 36, 36].iter().flat_map(|v| v.to_le_bytes()));
        d.extend(0u32.to_le_bytes());
        d.extend(0u32.to_le_bytes());
        d.extend([0u16, 1, 31, 31, 0, 3].iter().flat_map(|v| v.to_le_bytes()));
        d.extend([0u16, 0x8051, 3, 0x8050, 6, 1].iter().flat_map(|v| v.to_le_bytes()));
        d
    }

    #[test]
    fn sound_markers_pass_once_each_way_and_on_a_wrap() {
        let data = marker_bank();
        let bank = super::afl::parse(&data).unwrap();
        let len = super::clip_length(&bank, 0);
        let at = |f: u16| super::marker_time(f);
        let passed = |from, to, looping, rate| super::passed_sounds(&bank, 0, from, to, looping, rate, len);
        // New: the marker at its start counts.
        assert_eq!(passed(None, at(3), false, 1.0), [0x51, 0x50]);
        assert_eq!(passed(Some(at(3)), at(5), false, 1.0), [] as [u16; 0]);
        assert_eq!(passed(Some(at(2)), at(3), false, 1.0), [0x50]);
        // Backward: [to, from).
        assert_eq!(passed(Some(at(4)), at(3), false, -1.0), [0x50]);
        // A loop wrapped from near its end past frame 3; frame 0 is its
        // other end, left out.
        assert_eq!(passed(Some(at(29)), at(4), true, 1.0), [0x50]);
    }

    #[test]
    fn a_landing_revives_only_its_own_anim_id() {
        // The soft landing (0x3D, clip 151) fading out under the fall: the
        // next landing on the same clip comes back to it only as 0x3D;
        // as 0x3E it starts afresh (`anim_start_clip` matches the id).
        for (id, revived) in [(0x3D, true), (0x3E, false)] {
            let mut c = Clips::default();
            c.reset();
            c.start_anim(Motion::Clip { clip: 151, looping: false }, 0.0, Some(0x3D));
            c.current.time = 0.8;
            c.start(Motion::Lean3([55, 54, 56]), 0.23);
            c.start_anim(Motion::Clip { clip: 151, looping: false }, 0.1, Some(id));
            assert_eq!((c.current.clip, c.current.time == 0.8), (151, revived));
        }
    }

    #[test]
    fn driven_air_revival_adopts_the_oldest_instances_time_and_new_rate() {
        let mut c = Clips::default();
        c.reset();
        let mut idle = crate::air::AirPlay::new(crate::air::anim::IDLE, 1.0);
        idle.time = 1.0;
        c.drive_air(&mut idle, 0.0);
        c.weight = 0.75;
        c.drive_air(&mut crate::air::AirPlay::new(0x121, 1.0), 0.0);
        // The oldest matching instance wins, even with a newer match.
        let old = c.fading[0];
        c.fading.insert(0, Fading { playing: Playing { time: 0.5, ..old.playing }, ..old });
        c.rate = 2.0;
        let mut resumed = crate::air::AirPlay::new(crate::air::anim::IDLE, 2.0);
        c.drive_air(&mut resumed, 0.0);
        assert_eq!((resumed.time, resumed.rate, c.current.time, c.current.rate, c.weight), (1.0, 2.0, 1.0, 2.0, 0.75));
        resumed.advance(crate::board::DT, 1.0);
        c.drive_air(&mut resumed, 0.0);
        assert_eq!(c.current.time, crate::fpu::add(1.0, crate::fpu::mul(2.0, crate::board::DT)));
    }

    #[test]
    fn driven_air_revival_keeps_idle_loop_and_tilt_second_subclip() {
        for (id, clip, time, second) in [(crate::air::anim::IDLE, 116, 0.5, None), (0x129, 135, 0.0, Some((143, 0.5, 0.25)))] {
            let mut c = Clips::default();
            c.reset();
            c.drive_air(&mut crate::air::AirPlay::new(id, 1.0), 0.0);
            (c.current.clip, c.current.time, c.current.second) = (clip, time, second);
            c.drive_air(&mut crate::air::AirPlay::new(0x121, 1.0), 0.0);
            let mut resumed = crate::air::AirPlay::new(id, 1.0);
            c.drive_air(&mut resumed, 0.0);
            assert_eq!(resumed.clips(0.0), (clip, time, second));
            resumed.advance(crate::board::DT, 1.0);
            c.drive_air(&mut resumed, 0.0);
            let drawn = resumed.clips(0.0);
            assert_eq!(drawn.1, if second.is_none() { crate::fpu::add(time, crate::board::DT) } else { time });
            if let Some(s) = drawn.2 {
                assert_eq!(s.1, crate::fpu::add(0.5, crate::board::DT));
            }
        }
    }

    #[test]
    fn fresh_air_starts_and_swaps_do_not_adopt_an_unrelated_time() {
        let mut c = Clips::default();
        c.reset();
        let mut play = crate::air::AirPlay::new(0x121, 1.0);
        play.time = crate::board::DT;
        c.drive_air(&mut play, 0.0);
        assert_eq!(play.time, crate::board::DT);
        play.rate = 2.0;
        c.drive_air(&mut play, 0.0);
        assert_eq!((c.rate, c.current.rate), (1.0, 2.0));
        c.current.time = 1.0;
        let mut fresh = crate::air::AirPlay::new(0x122, 1.0);
        fresh.swapped = true;
        c.drive_air(&mut fresh, 0.0);
        assert_eq!((fresh.time, c.current.time), (0.0, 0.0));
        // A different placement is not eligible for revival.
        c.mirror = true;
        c.drive_air(&mut crate::air::AirPlay::new(0x121, 1.0), 0.0);
        assert_eq!(c.current.time, 0.0);
        // A plain driven owner's instance revived comes back with its time,
        // which its owner takes up (`adopt_revival`), a grab's too.
        c.drive(0x4_0000 | 157, 157, 1.0, None, 0.23);
        c.drive(0x8_0000 | 97, 97, 0.0, None, 0.23);
        c.drive(0x4_0000 | 157, 157, 0.5, None, 0.23);
        assert_eq!((c.current.time, c.revived), (1.0, Some((0x4_0000 | 157, 1.0))));
        let w = crate::collide::Builder::default().build(2000.0);
        let mut b = crate::board::Board::spawn(&w, glam::Vec3::ZERO, glam::Vec3::X);
        b.anim.catch_anim = Some((0.5, 1.0));
        let mut a = Anim { clips: c, ..Anim::default() };
        adopt_revival(&mut a, &mut b, &mut crate::trick::Tricks::default());
        assert_eq!((b.anim.catch_anim, a.clips.revived), (Some((1.0, 1.0)), None));
        a.clips.drive(0x1_0000 | 80, 80, 0.7, None, 0.23);
        a.clips.drive(0x4_0000 | 157, 157, 0.0, None, 0.23);
        a.clips.revived = None;
        a.clips.drive(0x1_0000 | 80, 80, 0.1, None, 0.23);
        assert_eq!((a.clips.current.time, a.clips.revived), (0.7, Some((0x1_0000 | 80, 0.7))));
    }

    #[test]
    fn air_swap_revives_time_but_keeps_the_replaced_instances_fade() {
        let mut c = Clips::default();
        c.reset();
        let mut idle = crate::air::AirPlay::new(crate::air::anim::IDLE, 1.0);
        idle.time = 1.0;
        c.drive_air(&mut idle, 0.0);
        c.drive_air(&mut crate::air::AirPlay::new(0x121, 1.0), 0.0);
        (c.weight, c.fade_in) = (0.25, 0.1);
        let mut resumed = crate::air::AirPlay::new(crate::air::anim::IDLE, 1.0);
        resumed.swapped = true;
        c.drive_air(&mut resumed, 0.0);
        assert_eq!((resumed.time, c.current.time, c.weight, c.fade_in), (1.0, 1.0, 0.25, 0.1));
    }

    #[test]
    fn reset_removes_tracks_and_starting_the_same_clip_is_fresh() {
        let mut c = Clips::default();
        c.start(clips::SKATE.0, 0.23);
        c.current.time = 1.0;
        c.overlays.push(Overlay::new(64, 35, 1.0));
        c.stop = Some(0.23);
        c.mirror = true;
        c.root = Root { offset: Vec3::X, rot: Quat::from_rotation_z(0.5) };
        c.rate = 2.0;
        assert!(!c.fading.is_empty());
        c.reset();
        assert!(c.empty && c.layer().next().is_none());
        assert!(c.fading.is_empty() && c.overlays.is_empty());
        assert!(c.reaction.is_none() && c.reaction_faded.is_none() && c.stop.is_none());
        assert_eq!((c.mirror, c.root, c.rate, c.weight, c.fade_in), (false, Root::IDENTITY, 1.0, 0.0, 0.0));
        c.start(clips::SKATE.0, 0.23);
        assert!(!c.empty);
        assert_eq!((c.current.clip, c.current.time, c.current.rate, c.weight, c.fade_in), (64, 0.0, 1.0, 1.0, 0.0));
        assert!(c.fading.is_empty());
    }

    #[test]
    fn placement_clears_controller_and_pose_inputs_then_starts_at_full_weight() {
        let mut a = Anim::default();
        a.clips.start(clips::SKATE.0, 0.23);
        a.clips.mirror = false;
        a.clips.rate = 2.0;
        a.body = 10.0;
        a.body_target = 20.0;
        a.inputs.brake = 1.0;
        a.inputs.fight = [Some((64, 1.0, 1.0)); 2];
        a.placed(Motion::Clip { clip: 115, looping: false }, true);
        assert_eq!((a.clips.current.clip, a.clips.current.time, a.clips.current.rate), (115, 0.0, 1.0));
        assert!(a.clips.current.mirror && a.inputs.mirror);
        assert_eq!(a.clips.root, Root::IDENTITY);
        assert_eq!((a.clips.weight, a.clips.fade_in), (1.0, 0.0));
        assert!(a.clips.fading.is_empty());
        assert_eq!((a.body, a.body_target, a.inputs.brake), (0.0, 0.0, 0.0));
        assert_eq!(a.inputs.fight, [None; 2]);
    }

    use super::*;

    #[test]
    fn the_push_offs_end_plays_the_fast_tuck_and_the_gates_anim_fades_at_its_rock() {
        let world = crate::collide::Builder::default().build(2000.0);
        let mut b = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        let mut a = Anim::default();
        let mut t = Tricks::default();
        a.clips.reset();
        a.clips.drive(0x9_0020, 32, gate_rock_time(0.9), None, 0.23);
        // Crouched and slow: riding would pick the tuck (anim 7); the push
        // off's end starts anim 6.
        b.smooth.crouch.value = 1.0;
        (b.anim.gate_out, b.anim.gate_rock) = (true, 1.0);
        choose(&mut a, &b, &mut t, 0.0);
        assert_eq!(a.clips.current.blend, Some(clips::TUCK_FAST.0));
        a.clips.set_fading_driven_time(0x9_0020, gate_rock_time(b.anim.gate_rock));
        assert!(a.clips.fading.iter().any(|f| f.playing.driven == Some(0x9_0020) && f.playing.time == gate_rock_time(1.0)));
    }

    #[test]
    fn a_landing_played_and_replaced_is_over() {
        let world = crate::collide::Builder::default().build(2000.0);
        let mut b = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        let mut a = Anim::default();
        a.clips.reset();
        (b.anim.landing_clip, b.anim.landing_id, b.anim.landing_anim) = (Some(151), Some(0x3D), None);
        a.clips.start_anim(Motion::Clip { clip: 151, looping: false }, 0.1, Some(0x3D));
        note_landing(&a, &mut b);
        assert_eq!(b.anim.landing_anim, Some(Some(0.0)));
        // Riding over it as it plays out: the landing is over, and isn't
        // started again by the time since the touchdown.
        a.clips.start(clips::RIDE.0, 0.23);
        note_landing(&a, &mut b);
        assert_eq!((b.anim.landing_clip, b.anim.landing_anim), (None, Some(None)));
    }

    #[test]
    fn crouched_rail_and_active_catch_preserve_pending_reactions_and_random_state() {
        let world = crate::collide::Builder::default().build(2000.0);
        let mut b = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        b.rail = Some(crate::board::Grind { rail: 0, s: 0.0, dir: Vec3::X, time: 0.0, tilt: 0.0, share: 0.0, yaw: 0.0, stance: 1, from_air: true });
        let mut a = Anim::default();
        let mut tricks = Tricks::default();
        let mut rand = crate::rand::Rand::default();
        let before = rand;
        let pending = crate::reaction::Pending { kind: crate::reaction::CHEER, age: 0.0 };
        tricks.reaction = Some(pending);
        b.charge = crate::board::DT;
        assert_eq!(react(&mut a, &b, &mut tricks, &mut rand), None);
        assert_eq!((tricks.reaction, rand), (Some(pending), before));
        b.charge = 0.0;
        a.clips.drive(0x4_0000 | 157, 157, 0.0, None, 0.1);
        assert_eq!(react(&mut a, &b, &mut tricks, &mut rand), None);
        assert_eq!((tricks.reaction, rand), (Some(pending), before));
        a.clips.start(Motion::Grind([160, 161, 162]), 0.23);
        assert_eq!(react(&mut a, &b, &mut tricks, &mut rand), Some(crate::reaction::CHEER));
        assert!(tricks.reaction.is_none() && rand != before);
    }

    #[test]
    fn reaction_expiry_waits_for_eligibility_and_finish_calls_in_air() {
        let world = crate::collide::Builder::default().build(2000.0);
        let mut b = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        let mut a = Anim::default();
        let mut tricks = Tricks::default();
        let mut rand = crate::rand::Rand::default();
        let before = rand;
        tricks.reaction = Some(crate::reaction::Pending { kind: crate::reaction::CHEER, age: -crate::board::DT });
        b.grounded = true;
        assert_eq!(react(&mut a, &b, &mut tricks, &mut rand), None);
        assert!(tricks.reaction.is_some());
        tricks.reaction.as_mut().unwrap().age = 3.0;
        b.charge = crate::board::DT;
        assert_eq!(react(&mut a, &b, &mut tricks, &mut rand), None);
        assert!(tricks.reaction.is_some());
        b.charge = 0.0;
        assert_eq!(react(&mut a, &b, &mut tricks, &mut rand), None);
        assert_eq!((tricks.reaction, rand), (None, before));
        b.grounded = false;
        b.finish = Some(crate::board::Finish { phase: 1, braking: false, turning: None, standing: 0.0, rate: 1.0 });
        tricks.reaction = Some(crate::reaction::Pending { kind: crate::reaction::CHEER, age: 0.0 });
        assert_eq!(react(&mut a, &b, &mut tricks, &mut rand), None);
        assert!(tricks.reaction.is_some());
        b.finish.as_mut().unwrap().phase = 2;
        assert_eq!(react(&mut a, &b, &mut tricks, &mut rand), Some(crate::reaction::CHEER));
        assert_eq!(a.clips.reaction.unwrap().rate, crate::reaction::FINISH_RATE);
    }

    #[test]
    fn finish_keeps_its_explicit_brake_pick_through_settling() {
        let world = crate::collide::Builder::default().build(2000.0);
        let mut b = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        b.finish = Some(crate::board::Finish { phase: 0, braking: false, turning: None, standing: 0.0, rate: 1.0 });
        let mut tricks = Tricks::default();
        let mut a = Anim::default();
        a.clips.start(clips::SKATE.0, clips::SKATE.1);
        // Entry chooses nothing, even at a speed that riding would skate.
        choose_in_state_step(&mut a, &b, &mut tricks, 0.0);
        assert_eq!(a.clips.current.clip, 64);
        b.finish.as_mut().unwrap().braking = true;
        b.smooth.brake.value = 1.0;
        choose_in_state_step(&mut a, &b, &mut tricks, 0.0);
        assert_eq!(a.clips.current.blend, Some(clips::BRAKE.0));
        b.finish.as_mut().unwrap().phase = 1;
        b.smooth.brake.value = 0.0;
        b.smooth.crouch.value = 1.0;
        choose_in_state_step(&mut a, &b, &mut tricks, 0.0);
        assert_eq!(a.clips.current.blend, Some(clips::BRAKE.0));
        b.finish.as_mut().unwrap().phase = 2;
        choose_in_state_step(&mut a, &b, &mut tricks, 0.0);
        assert_eq!(a.clips.current.clip, 31);
    }

    #[test]
    fn a_new_motion_fades_over_the_others() {
        let clip = |clip| Playing { clip, looping: true, ..Default::default() };
        let mut c = Clips { current: clip(1), ..Default::default() };
        let dt = 1.0 / 60.0;
        c.switch(clip(2), 0.23);
        for _ in 0..7 {
            fade_step(&mut c.weight, &mut c.fade_in, 1.0, dt);
            c.fading.retain_mut(|f| !fade_step(&mut f.weight, &mut f.left, 0.0, dt));
        }
        let (w2, w1) = (c.weight, c.fading[0].weight);
        assert!((w2 + w1 - 1.0).abs() < 1e-4 && w2 > 0.4 && w2 < 0.6);
        // A third mid-fade: clip 2 fades out from where it stood, clip 1 keeps
        // its own (shorter) time left; nothing is dropped.
        c.switch(clip(3), 0.23);
        assert_eq!((c.current.clip, c.weight), (3, 0.0));
        assert_eq!(c.fading.iter().map(|f| f.playing.clip).collect::<Vec<_>>(), [2, 1]);
        assert!((c.fading[0].weight - w2).abs() < 1e-6 && c.fading[1].left < 0.23);
        // The average doesn't jump: still clip 2's and clip 1's mix.
        let v = |p: &Playing| Vec3::splat(p.clip as f32);
        let mix = average(c.layer().map(|(w, p)| (w, v(p))), Vec3::lerp).unwrap();
        assert!((mix.x - (2.0 * w2 + w1) / (w2 + w1)).abs() < 1e-3);
        for _ in 0..14 {
            fade_step(&mut c.weight, &mut c.fade_in, 1.0, dt);
            c.fading.retain_mut(|f| !fade_step(&mut f.weight, &mut f.left, 0.0, dt));
        }
        assert!(c.fading.is_empty() && c.weight == 1.0);
    }

    #[test]
    fn the_blender_averages_a_layer_and_covers_the_one_beneath_by_its_sum() {
        let x = |layer, weight, v: f32| Instance { layer, weight, pose: Vec3::splat(v), mask: None };
        // Alone, a layer's motions average by weight.
        assert_eq!(blend(&[x(2, 0.25, 4.0), x(2, 0.75, 0.0)]), Some(Vec3::splat(1.0)));
        // One over another covers it by its weight.
        assert_eq!(blend(&[x(1, 0.5, 2.0), x(2, 1.0, 0.0)]), Some(Vec3::splat(1.0)));
        // Two crossfading on layer 1 summing to 1 cover layer 2 wholly.
        assert_eq!(blend(&[x(1, 0.5, 2.0), x(1, 0.5, 4.0), x(2, 1.0, 0.0)]), Some(Vec3::splat(3.0)));
        // Under a partly covering layer, the second motion of a crossfade
        // lerps by (1 − c) w / s: 0.5·2 + 0.5·0 → then by 0.25 toward 4.
        assert_eq!(blend(&[x(1, 0.5, 2.0), x(2, 0.5, 0.0), x(2, 0.5, 4.0)]), Some(Vec3::splat(1.75)));
        // Under 0.03 counts for nothing; a masked instance leaves the board be.
        assert_eq!(blend(&[x(1, 0.02, 9.0), x(2, 1.0, 1.0)]), Some(Vec3::splat(1.0)));
        let masked = Instance { layer: 1, weight: 1.0, pose: Vec3::splat(9.0), mask: Some(&[true][..]) };
        assert_eq!(blend(&[masked, x(2, 1.0, 1.0)]), Some(Vec3::splat(1.0)));
        assert_eq!(blend::<Vec3>(&[x(2, 0.0, 1.0)]), None);
    }

    #[test]
    fn a_reaction_faded_out_goes_when_its_weight_is_gone() {
        let dt = 1.0 / 60.0;
        let mut r = Reaction::new(20, 1.0, crate::pose::BoneMask::Upper);
        for _ in 0..30 {
            assert!(r.step(dt, 2.0));
        }
        assert_eq!(r.weight(2.0), 1.0);
        r.fade_out(0.23);
        assert_eq!(r.out, Some((1.0, 0.23)));
        // A second start over it keeps the shorter time left.
        r.fade_out(0.5);
        assert_eq!(r.out, Some((1.0, 0.23)));
        for _ in 0..13 {
            assert!(r.step(dt, 2.0));
        }
        assert!(r.weight(2.0) < 0.1);
        assert!(!r.step(dt, 2.0));
        // At a slower rate its time caps its weight near the start.
        let mut slow = Reaction::new(20, 0.75, crate::pose::BoneMask::All);
        for _ in 0..6 {
            slow.step(dt, 2.0);
        }
        assert!((slow.weight(2.0) - slow.time / crate::reaction::FADE_IN).abs() < 1e-6 && slow.time < 6.0 * dt);
    }

    /// The turns what plays took hold across a rail: `rail_face`'s quarter
    /// goes into them, the controller's root set back in the air
    /// (`rail_off_stance`) leaves them, the way back on the snow takes the
    /// quarter out again.
    #[test]
    fn the_roots_hold_the_rails_quarter_until_the_frame_turns_back() {
        let a = std::f32::consts::FRAC_PI_2;
        let mut c = Clips::default();
        c.apply(RootOp { flag: false, turn: Some(a), controller: Root::turn(a), turned: None });
        assert!(c.held.angle_between(Root::turn(a).rot) < 1e-6 && c.current.root.rot.angle_between(c.held) < 1e-6);
        let held = c.held;
        c.apply(RootOp { flag: false, turn: None, controller: Root::turn(0.0), turned: None });
        assert_eq!(c.held, held);
        c.apply(RootOp { flag: false, turn: Some(-a), controller: Root::turn(0.0), turned: None });
        assert!(c.held.angle_between(Quat::IDENTITY) < 1e-6);
    }

    #[test]
    fn a_reaction_keeps_the_mirror_and_root_it_started_with() {
        let mut c = Clips { mirror: true, ..Clips::default() };
        c.start_reaction(Reaction::new(20, 1.0, crate::pose::BoneMask::Upper));
        // The stance turned round after it started: it plays on mirrored.
        c.mirror = false;
        let turn = Root { offset: Vec3::X, rot: Quat::from_rotation_z(0.5) };
        c.transform_roots(turn);
        let r = c.reaction.expect("playing");
        assert!(r.mirror && r.root == Root::IDENTITY.after(turn), "{r:?}");
        // Started again unmirrored, the mirrored one isn't revived.
        c.start_reaction(Reaction::new(20, 1.0, crate::pose::BoneMask::Upper));
        assert!(c.reaction.is_some_and(|r| !r.mirror) && c.reaction_faded.is_some_and(|r| r.mirror && r.out.is_some()));
    }

    #[test]
    fn an_overlay_fades_out_what_is_on_layer_1() {
        let dt = 1.0 / 60.0;
        let rate = 1.027_262_1;
        // Alone on the layer an overlay plays at its full weight at once;
        // over a punch or block it fades in over its blend.
        let mut alone = Clips::default();
        alone.layer1(Layer1::Overlay { clip: 180, frames: 30, rate }, false);
        assert_eq!((alone.overlays[0].weight, alone.overlays[0].left), (1.0, 0.0));
        let mut over_a_punch = Clips::default();
        over_a_punch.layer1(Layer1::Overlay { clip: 180, frames: 30, rate }, true);
        assert_eq!((over_a_punch.overlays[0].weight, over_a_punch.overlays[0].left), (0.0, OVERLAY_BLEND));
        let mut c = Clips::default();
        // A glance (clip 29, 41 frames) faded in, then a grab's overlay over
        // it (trace 14 at 3881): the glance from 1 over the overlay's blend.
        let length = crate::fpu::mul(40.0, FRAME_TIME);
        c.start_reaction(Reaction::new(29, 1.0, crate::pose::BoneMask::Head));
        for _ in 0..73 {
            c.reaction = c.reaction.and_then(|mut r| r.step(dt, length).then_some(r));
        }
        c.layer1(Layer1::Overlay { clip: 180, frames: 30, rate }, false);
        assert!(c.layer1_id());
        let step = |c: &mut Clips| {
            c.reaction = c.reaction.and_then(|mut r| r.step(dt, length).then_some(r));
            c.overlays.retain_mut(|o| o.step(dt));
        };
        step(&mut c);
        let r = c.reaction.expect("fading");
        assert!((r.out.unwrap().0 - 0.927_536_25).abs() < 1e-6 && (c.overlays[0].weight - 0.072_463_77).abs() < 1e-6);
        assert_eq!(c.overlays[0].time, crate::fpu::mul(rate, dt));
        // Past its end it holds its last frame (its end marker gone) until
        // faded out, 14 steps on.
        for _ in 0..12 {
            step(&mut c);
        }
        assert_eq!(c.reaction.map(|r| r.time), Some(length));
        step(&mut c);
        assert_eq!(c.reaction, None);
        // A tweak's overlay over it: the held one fades out over the
        // shorter of its stop (0.1 s) and the blend, the new one fades in.
        for _ in 0..20 {
            step(&mut c);
        }
        c.layer1(Layer1::Stop(0.1), false);
        assert!(!c.layer1_id());
        step(&mut c);
        c.layer1(Layer1::Overlay { clip: 201, frames: 30, rate }, false);
        assert_eq!(c.overlays.iter().map(|o| o.clip).collect::<Vec<_>>(), [201, 180]);
        assert!((c.overlays[1].left - (0.1 - dt)).abs() < 1e-6);
        // Back to the held one while it fades: it comes back with its time
        // and weight, fading in over the blend × what it lacks.
        let (time, weight) = (c.overlays[1].time, c.overlays[1].weight);
        c.layer1(Layer1::Overlay { clip: 180, frames: 30, rate }, false);
        assert_eq!(c.overlays.iter().map(|o| o.clip).collect::<Vec<_>>(), [180, 201]);
        let o = c.overlays[0];
        assert_eq!((o.time, o.weight, o.out), (time, weight, false));
        assert!((o.left - OVERLAY_BLEND * (1.0 - weight)).abs() < 1e-6);
    }

    #[test]
    fn after_a_stop_the_old_motion_fades_out_over_its_time() {
        let clip = |clip| Playing { clip, looping: true, ..Default::default() };
        // The tweak (trace 14 at 4794): layer 2 stopped over 0.1 s, then the
        // tweak's anim fading in over 0.23 s; the held grab's fades out
        // over 0.1 s beneath it.
        let mut c = Clips { current: clip(172), ..Default::default() };
        c.stop = Some(0.1);
        c.switch(clip(193), 0.23);
        assert_eq!((c.fading[0].left, c.fade_in, c.stop), (0.1, 0.23, None));
        // Without one, the blend's.
        c.switch(clip(194), 0.23);
        assert_eq!(c.fading[0].left, 0.23);
    }

    #[test]
    fn a_motion_plays_at_the_controllers_rate_as_it_started() {
        let clip = |clip| Playing { clip, looping: true, ..Default::default() };
        // The controller's rate left off 1 (the air state picking the spin
        // start already playing): what starts now takes it, and keeps it
        // once the controller is back at 1.
        let mut c = Clips { current: clip(1), rate: 1.25, ..Default::default() };
        c.switch(clip(2), 0.23);
        assert_eq!((c.current.rate, c.fading[0].playing.rate), (1.25, 1.0));
        c.rate = 1.0;
        c.swap(clip(3), 0.23);
        assert_eq!(c.current.rate, 1.0);
        // Coming back to one fading out: its time, the new instance's rate.
        c.rate = 0.5;
        c.switch(clip(2), 0.23);
        assert_eq!((c.current.clip, c.current.rate), (2, 0.5));
        // Its time goes at it (the instance's rate times the step).
        let (old, dt) = (c.current.time, 1.0 / 60.0);
        let mut p = c.current;
        p.time = crate::fpu::add(p.time, crate::fpu::mul(p.rate, dt));
        assert!((p.time - old - 0.5 * dt).abs() < 1e-7);
    }

    #[test]
    fn a_reaction_after_a_stop_starts_over_the_one_fading() {
        let dt = 1.0 / 60.0;
        let mut c = Clips::default();
        c.start_reaction(Reaction::new(20, 1.0, crate::pose::BoneMask::Upper));
        for _ in 0..30 {
            c.reaction = c.reaction.and_then(|mut r| r.step(dt, 2.0).then_some(r));
        }
        // The air state's exit: the layer's id gone, the reaction fading.
        c.layer1(Layer1::Stop(0.33), false);
        assert!(!c.layer1_id() && c.reaction.is_some());
        c.start_reaction(Reaction::new(72, 1.0, crate::pose::BoneMask::All));
        assert_eq!((c.reaction.map(|r| r.clip), c.reaction_faded.map(|r| r.clip)), (Some(72), Some(20)));
        assert!(c.reaction_faded.is_some_and(|r| r.out == Some((1.0, 0.23))));
        // The same one again comes back where it stood, at its weight.
        let mut d = Clips::default();
        d.start_reaction(Reaction::new(20, 1.0, crate::pose::BoneMask::Upper));
        for _ in 0..6 {
            d.reaction = d.reaction.and_then(|mut r| r.step(dt, 2.0).then_some(r));
        }
        d.layer1(Layer1::Stop(0.33), false);
        let was = d.reaction.unwrap();
        d.start_reaction(Reaction::new(20, 1.0, crate::pose::BoneMask::Upper));
        let r = d.reaction.unwrap();
        assert_eq!((r.time, r.out, d.reaction_faded), (was.time, None, None));
        assert!((r.fade_weight() - was.fade_weight()).abs() < 1e-6);
    }

    #[test]
    fn a_swap_takes_the_old_motions_weight() {
        let clip = |clip| Playing { clip, looping: true, ..Default::default() };
        let mut c = Clips { current: clip(1), ..Default::default() };
        c.switch(clip(2), 0.23);
        fade_step(&mut c.weight, &mut c.fade_in, 1.0, 0.1);
        let (w, left) = (c.weight, c.fade_in);
        c.swap(clip(3), 0.23);
        assert_eq!((c.current.clip, c.weight, c.fade_in), (3, w, left));
        assert_eq!(c.fading.iter().map(|f| f.playing.clip).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn the_skate_plays_out_on_its_seventy_first_step() {
        // Its length as the game takes it (35 × 0.033333335, toward zero)
        // and 1/60 summed as the EE sums it: 70 steps fall just short.
        assert_eq!(crate::fpu::mul(35.0, FRAME_TIME), crate::board::SKATE_TIME);
        let mut t = 0.0;
        for _ in 0..70 {
            t = crate::fpu::add(t, crate::board::DT);
        }
        assert!(t < crate::board::SKATE_TIME && crate::fpu::add(t, crate::board::DT) >= crate::board::SKATE_TIME);
    }

    #[test]
    fn flap_picks() {
        // Slow and not stalled: still, whatever the wind.
        assert_eq!(flap_pick(100.0, false, Vec3::new(0.0, 0.0, 2000.0)), 0);
        // A stall flaps however slow.
        assert_eq!(flap_pick(0.0, true, Vec3::new(0.0, 0.0, 1000.0)), 1);
        // Falling fast: down, unless forward is the larger.
        assert_eq!(flap_pick(1500.0, false, Vec3::new(500.0, 0.0, -1000.0)), 2);
        assert_eq!(flap_pick(1500.0, false, Vec3::new(-1200.0, 0.0, -1000.0)), 4);
        // Riding along the nose: Y's sign.
        assert_eq!(flap_pick(1500.0, false, Vec3::new(100.0, 1500.0, 0.0)), 5);
        assert_eq!(flap_pick(1500.0, false, Vec3::new(100.0, -1500.0, 0.0)), 6);
        assert_eq!(flap_pick(1500.0, false, Vec3::new(500.0, -1500.0, 0.0)), 3);
        assert_eq!(flap_rate(0.0), 0.5);
        assert_eq!(flap_rate(5000.0), 2.0);
    }
}
