//! The `checkpoint` mod (`docs/mods.md`): a respawn point to retry a line.
//! Select + D-pad Down (`;`) keeps your rider as it is in the slot picked
//! ([`ssx3_mods::checkpoint::store`], only in the states
//! [`ssx3_mods::checkpoint::can_set`] allows); Select + D-pad Up (`'`)
//! takes you back to it through the game's own reset (state 9 entered as
//! the reset button enters it: its fade, its placing half way, where the
//! camera snaps behind), the checkpoint put in place of the path's point at
//! the placing and held there until the reset lets go, then the rider rides
//! on as it was there ([`ssx3_mods::checkpoint::put_back`]); Select + D-pad
//! Left and Right (`\`) pick the slot. The race's clock and score are left
//! alone; the reset's count and its meter share are put back.
//!
//! It acts at two seams of `crate::ride`'s `step`, [`before_step`] and
//! [`after_step`], which return at once with the mod off; the D-pad held
//! back from the game while Select is held ([`hides_dpad`], `read_input`);
//! and the HUD's note ([`Checkpoints::note`], `crate::ui::hud`'s `draw`).
//! Free ride only unless `in_events`; never in an online race (the race
//! together's `NetTick`); a replay playing back takes none. A replay
//! recorded with a return in it doesn't record the jump.
//!
//! `SSX3_CHECKPOINT_KEYS=frame:set|return|slot,…` presses them at frames
//! of the race (counted from its start), for agents' runs.

use bevy::prelude::*;
use ssx3_mods::checkpoint::{self as cp, Meters, Saved, Settings};

use crate::Args;
use crate::mode::RaceApp;
use crate::mods::Mod;
use crate::ride::Ride;

/// How long a note stays (s), and its fade at the end.
const NOTE_SECONDS: f32 = 2.0;
const NOTE_FADE: f32 = 0.4;

pub struct CheckpointPlugin;

impl Plugin for CheckpointPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<Checkpoints>().add_systems(Update, buttons.in_set(crate::mode::RaceSystems));
    }
}

/// A slot's checkpoint: the rider, and its place along the course.
struct Kept {
    saved: Saved,
    progress: f32,
    tracking: ssx3_race::track::Tracking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Set,
    Return,
}

/// A return under way: the slot, and what the reset would change that is
/// put back (the meters as they were at the press, the resets' count).
struct Returning {
    slot: usize,
    meters: Meters,
    resets: usize,
    placed: bool,
}

/// The slots and what the buttons asked, for the race (made afresh with
/// each race).
#[derive(Resource, Default)]
pub struct Checkpoints {
    on: bool,
    settings: Option<Settings>,
    slots: [Option<Box<Kept>>; 3],
    slot: usize,
    ask: Option<Ask>,
    returning: Option<Returning>,
    note: Option<(String, f32)>,
    /// The race's frames, and the scripted presses.
    frame: u32,
    script: Option<Vec<(u32, String)>>,
}

impl Checkpoints {
    fn say(&mut self, text: impl Into<String>) {
        let text = text.into();
        info!("checkpoint: {text}");
        self.note = Some((text, NOTE_SECONDS));
    }

    fn slot_name(&self) -> String {
        match self.settings {
            Some(s) if s.slots > 1 => format!(" {}", self.slot + 1),
            _ => String::new(),
        }
    }

    /// The note in the HUD's style (`loadtext_draw`'s: `fefont` at 0.7
    /// with a (3, 3) shadow, its grey), centred near the top, fading out.
    pub fn note(&self, font: &ssx3_hud::Metrics) -> Vec<ssx3_hud::draw::Quad> {
        use ssx3_hud::draw::{FontId, Quad, Source};
        const SCALE: [f32; 2] = [0.7, 0.7];
        const SHADOW: [f32; 2] = [3.0, 3.0];
        const TOP: f32 = 96.0;
        // The loading text's layer, over the HUD.
        const LAYER: i32 = 31;
        const GREY: f32 = 204.0 / 255.0;
        let Some((text, left)) = self.note.as_ref().filter(|_| self.on) else { return Vec::new() };
        let alpha = (left / NOTE_FADE).min(1.0);
        let width = font.measure_codes(text.encode_utf16(), SCALE, SHADOW, false)[2];
        let pen = [320.0 - width / 2.0 + f32::from(font.origin[0]) * SCALE[0], TOP + f32::from(font.origin[1]) * SCALE[1]];
        let [aw, ah] = [font.atlas[0] as f32, font.atlas[1] as f32];
        let mut out = Vec::new();
        for (offset, rgba, layer) in [(SHADOW, [0.0, 0.0, 0.0, alpha], LAYER - 1), ([0.0, 0.0], [GREY, GREY, GREY, alpha], LAYER)] {
            for (pos, size, g) in font.layout_codes(text.encode_utf16(), pen[0] + offset[0], pen[1] + offset[1], SCALE) {
                let uv = [f32::from(g.x) / aw, f32::from(g.y) / ah, (f32::from(g.x) + f32::from(g.width)) / aw, (f32::from(g.y) + f32::from(g.height)) / ah];
                out.push(Quad { source: Source::Font(FontId::Fe), uv, pos, size, rgba, layer, anchor: ssx3_hud::draw::CENTRE });
            }
        }
        out
    }
}

/// Whether the D-pad is kept from the game this frame: Select held on a
/// pad, with the mod on (its buttons are Select + the D-pad).
pub fn hides_dpad(args: &Args, pad: &Gamepad) -> bool {
    crate::mods::on(args, Mod::Checkpoint) && pad.pressed(GamepadButton::Select)
}

/// The buttons (from the input as the overlay's gate leaves it: hidden
/// while the overlay or photo mode has it, remapped by `input-remap`).
fn buttons(args: Res<Args>, mut cp: ResMut<Checkpoints>, keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, time: Res<Time<Real>>) {
    let cp = &mut *cp;
    cp.on = crate::mods::on(&args, Mod::Checkpoint);
    if !cp.on {
        if cp.settings.is_some() {
            *cp = Checkpoints::default();
        }
        return;
    }
    let s = Settings::of(&args.mod_options);
    cp.settings = Some(s);
    cp.slot = cp.slot.min(s.slots - 1);
    if let Some((_, left)) = cp.note.as_mut() {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            cp.note = None;
        }
    }
    cp.frame += 1;
    let script = cp.script.get_or_insert_with(|| {
        std::env::var("SSX3_CHECKPOINT_KEYS")
            .unwrap_or_default()
            .split(',')
            .filter_map(|x| x.split_once(':'))
            .filter_map(|(f, a)| Some((f.trim().parse().ok()?, a.trim().to_ascii_lowercase())))
            .collect()
    });
    let now: Vec<String> = script.iter().filter(|(f, _)| *f == cp.frame).map(|(_, a)| a.clone()).collect();
    let has = |a: &str| now.iter().any(|x| x == a);
    let pads: Vec<&Gamepad> = pads.iter().filter(|_| !args.no_pad).collect();
    let combo = |b| pads.iter().any(|p| p.pressed(GamepadButton::Select) && p.just_pressed(b));
    let set = keys.just_pressed(KeyCode::Semicolon) || combo(GamepadButton::DPadDown) || has("set");
    let back = keys.just_pressed(KeyCode::Quote) || combo(GamepadButton::DPadUp) || has("return");
    let next = keys.just_pressed(KeyCode::Backslash) || combo(GamepadButton::DPadRight) || has("slot");
    let previous = combo(GamepadButton::DPadLeft);
    if (next || previous) && s.slots > 1 {
        cp.slot = if next { (cp.slot + 1) % s.slots } else { (cp.slot + s.slots - 1) % s.slots };
        let state = if cp.slots[cp.slot].is_some() { "set" } else { "empty" };
        cp.say(format!("Checkpoint {} of {} ({state})", cp.slot + 1, s.slots));
    }
    if set {
        cp.ask = Some(Ask::Set);
    } else if back {
        cp.ask = Some(Ask::Return);
    }
}

/// The seam before the race's step (`crate::ride`'s `step`, before the
/// pads' words): a set kept, a return begun (the game's reset entered, as
/// its button enters it). `kind` is the event's kind (none without the
/// HUD's flow), `online` a race together, `playing` a replay's play-back.
pub(crate) fn before_step(cp: Option<&mut Checkpoints>, ride: &mut Ride, kind: Option<u8>, online: bool, playing: bool) {
    let Some(cp) = cp else { return };
    let Some(s) = cp.settings.filter(|_| cp.on) else { return };
    let Some(ask) = cp.ask.take() else { return };
    if playing {
        return;
    }
    if online {
        cp.say("No checkpoints in an online race");
        return;
    }
    if !s.in_events && kind.is_some_and(|k| k != ssx3_race::event::kind::FREE_RIDE) {
        cp.say("Checkpoints: free ride only");
        return;
    }
    let you = ride.you;
    let Some(r) = ride.race.racers.get_mut(you) else { return };
    let name = cp.slot_name();
    match ask {
        Ask::Set => match cp::can_set(&r.board, &r.tricks, &s) {
            Ok(()) => {
                let p = r.board.pos;
                cp.slots[cp.slot] = Some(Box::new(Kept { saved: cp::store(&r.board, &r.anim, &r.tricks), progress: r.progress, tracking: r.tracking.clone() }));
                info!("checkpoint: slot {} at ({:.1}, {:.1}, {:.1}), {:.0} cm/s", cp.slot + 1, p.x, p.y, p.z, r.board.vel.length());
                cp.say(format!("Checkpoint{name} set"));
            }
            Err(why) => cp.say(why.note()),
        },
        Ask::Return => {
            if cp.returning.is_some() {
                return;
            }
            if cp.slots[cp.slot].is_none() {
                cp.say(format!("No checkpoint{name} set"));
                return;
            }
            if r.board.reset.is_some() {
                cp.say("Wait for the reset");
                return;
            }
            let (meters, resets) = (Meters::of(&r.tricks), r.resets);
            r.board.reset_from_input();
            if r.board.reset.is_none() {
                cp.say(cp::Refusal::Finished.note());
                return;
            }
            cp.returning = Some(Returning { slot: cp.slot, meters, resets, placed: false });
        }
    }
}

/// The seam after the race's step: at the reset's placing (your rider in
/// the step's `reset`, so the camera and the machine are reset there as for
/// any placing) the checkpoint in place of the path's point, held there
/// while the reset holds the rider; once it lets go, the rider as it was.
pub(crate) fn after_step(cp: Option<&mut Checkpoints>, ride: &mut Ride, ev: &ssx3_race::race::RaceEvents) {
    let Some(cp) = cp.filter(|c| c.on) else { return };
    let Some(s) = cp.settings else { return };
    let Some(ret) = cp.returning.as_mut() else { return };
    let you = ride.you;
    let (Some(kept), Some(r)) = (cp.slots[ret.slot].as_deref(), ride.race.racers.get_mut(you)) else {
        cp.returning = None;
        return;
    };
    let meters = if s.meters { kept.saved.meters } else { ret.meters };
    if !ret.placed {
        if ev.reset.contains(&you) {
            cp::hold(&kept.saved, &mut r.board, &mut r.anim);
            meters.put(&mut r.tricks);
            (r.progress, r.tracking, r.resets) = (kept.progress, kept.tracking.clone(), ret.resets);
            ret.placed = true;
            ride.race.path_taken(you);
        } else if r.board.reset.is_none() {
            // The reset ended some other way (a script's placing).
            cp.returning = None;
        }
        return;
    }
    if r.board.reset.is_some() {
        cp::hold(&kept.saved, &mut r.board, &mut r.anim);
        meters.put(&mut r.tricks);
        return;
    }
    cp::put_back(&kept.saved, &s, ret.meters, &mut r.board, &mut r.anim, &mut r.tricks);
    let (p, q) = (r.board.pos, kept.saved.board.pos);
    info!("checkpoint: back to slot {} at ({:.1}, {:.1}, {:.1}), kept at ({:.1}, {:.1}, {:.1}), {:.0} cm/s", ret.slot + 1, p.x, p.y, p.z, q.x, q.y, q.z, r.board.vel.length());
    ride.race.path_taken(you);
    if let Some(prev) = ride.prev.get_mut(you) {
        *prev = ride.race.racers[you].board.clone();
    }
    let name = cp.slot_name();
    cp.returning = None;
    cp.say(format!("Back to checkpoint{name}"));
}
