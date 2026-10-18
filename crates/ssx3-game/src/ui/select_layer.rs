//! The Select layer (`docs/mods.md`, *Select layer*): the mods' pad
//! actions behind Select, shared by every mod that has one, instead of each
//! reading Select itself. None of it is the game's: with no mod offering an
//! action, it does nothing (Select and every button pass as before).
//!
//! **The registry.** Each frame a mod that is on offers its actions
//! ([`SelectLayer::offer`]: an id, the pad button, a label, whether it
//! applies now) and takes the ones fired ([`SelectLayer::take`]); the
//! overlay's gate (`super::overlay::gate`) runs the layer on the pads as the
//! game will read them (after `input-remap`) with the actions offered the
//! frame before.
//!
//! **Latch:** a tap of Select (pressed and let go with no other button)
//! turns the layer on for the next press: that press runs the action on its
//! button, if one applies, and the layer turns off; another Select, or the
//! timeout, turns it off with nothing done. The press is swallowed (the
//! riding never sees it); the sticks go on working. **Hold:** Select held
//! and a button pressed runs its action at once, the button swallowed until
//! let go (a button an action of a mod that's on claims is swallowed even
//! when its action doesn't apply now, as the mods hid them before). The
//! settings' `[input] select_layer` picks latch, hold or both.
//!
//! **Only while riding:** the race's flow riding with no game screen over
//! the HUD (no pause, map, results), no replay, no overlay, no photo mode
//! ([`context`]). In the front end and the game's own screens Select is the
//! game's. While latched the HUD shows the strip of the actions that apply
//! (`ssx3_hud::online_ui::tips`, drawn by `super::hud`'s draw).
//!
//! `SSX3_SELECT_KEYS=frame:tap=<button>|hold=<button>|release=<button>,…`
//! (a tool's, counted in the gate's frames) feeds the layer presses as if a
//! pad made them (the buttons' names as `input-remap`'s: `select`, `cross`,
//! `down`…); they reach only the layer, not the game, and work with
//! `--no-pad`.

use bevy::prelude::*;

use crate::settings::SelectMode;

/// A mod's action on the layer, offered for a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    /// What the mod takes it back by.
    pub id: &'static str,
    pub button: GamepadButton,
    /// Its words on the strip.
    pub label: String,
    /// Whether it applies now (its mod's conditions): shown and run only
    /// then; offered while it doesn't, its button is still kept from the
    /// riding while Select is held.
    pub applies: bool,
    /// The strip's order: lower first (an invitation's answers 0).
    pub order: u8,
}

impl Action {
    pub fn new(id: &'static str, button: GamepadButton, label: impl Into<String>, applies: bool, order: u8) -> Action {
        Action { id, button, label: label.into(), applies, order }
    }
}

/// One frame of the pads as the layer reads them (every pad's together).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadFrame {
    /// Select held, pressed this frame, let go this frame.
    pub select: bool,
    pub select_pressed: bool,
    pub select_released: bool,
    /// Other buttons pressed this frame (a pad's index and the button).
    pub pressed: Vec<(usize, GamepadButton)>,
    /// Any other button held.
    pub others_held: bool,
}

/// What a frame of the layer did: the actions run, the presses to keep
/// from the game (until let go).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    pub fired: Vec<&'static str>,
    pub swallow: Vec<(usize, GamepadButton)>,
}

/// The layer's state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Latch {
    #[default]
    Idle,
    /// Select down; `clean` while nothing else has been pressed with it
    /// (its release is then a tap).
    Down { clean: bool },
    /// Latched: the next press is the layer's; `left` s to the timeout.
    Latched { left: f32 },
}

impl Latch {
    /// One frame: `actions` are those offered, `mode` and `timeout` (s)
    /// the setting's.
    pub fn frame(&mut self, f: &PadFrame, dt: f32, mode: SelectMode, timeout: f32, actions: &[Action]) -> Out {
        let mut out = Out::default();
        let applies = |b: GamepadButton| actions.iter().find(|a| a.applies && a.button == b).map(|a| a.id);
        let claimed = |b: GamepadButton| actions.iter().any(|a| a.button == b);
        let latch_ok = mode != SelectMode::Hold;
        let hold_ok = mode != SelectMode::Latch;
        if let Latch::Latched { left } = self {
            *left -= dt;
            if f.select_pressed {
                // Cancelled; this Select's release is no tap.
                *self = Latch::Down { clean: false };
                return out;
            }
            if let Some(&(_, b)) = f.pressed.first() {
                *self = Latch::Idle;
                out.swallow.extend(f.pressed.iter().copied());
                out.fired.extend(applies(b));
                return out;
            }
            if *left <= 0.0 {
                *self = Latch::Idle;
            }
            return out;
        }
        if *self == Latch::Idle && f.select {
            // Held as the layer came on (or pressed now): a tap only from
            // a fresh press with nothing else held.
            *self = Latch::Down { clean: f.select_pressed && !f.others_held };
        }
        if let Latch::Down { clean } = self {
            if !f.pressed.is_empty() {
                *clean = false;
                if hold_ok && f.select {
                    for &(pad, b) in &f.pressed {
                        if claimed(b) {
                            out.swallow.push((pad, b));
                        }
                        out.fired.extend(applies(b));
                    }
                }
            }
            if !f.select {
                let tap = *clean && f.select_released && latch_ok && actions.iter().any(|a| a.applies);
                *self = if tap { Latch::Latched { left: timeout } } else { Latch::Idle };
            }
        }
        out
    }

    pub fn latched(self) -> bool {
        matches!(self, Latch::Latched { .. })
    }
}

/// How the strip names the buttons: the pad that tapped Select's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Glyphs {
    /// PlayStation: the HUD's glyphs for the face buttons and L1, R1.
    #[default]
    PlayStation,
    /// A pad whose labels `input_remap::labels` knows (Xbox, a Switch Pro
    /// Controller), by its vendor id.
    Labelled(u16),
}

/// A button as the strip writes it (a glyph text, `ssx3_hud::online_ui::glyph_text`).
pub fn button_text(b: GamepadButton, g: Glyphs) -> String {
    button_text_with(b, g, false)
}

/// [`button_text`], with `port` (the `crisp-ui` mod's glyphs,
/// `ssx3_hud::draw::PORT_BUTTONS`) the PlayStation pad's other buttons as
/// glyphs too, L1 and R1 as named.
pub fn button_text_with(b: GamepadButton, g: Glyphs, port: bool) -> String {
    if port && g == Glyphs::PlayStation {
        let name = match b {
            GamepadButton::LeftTrigger => "@pl1",
            GamepadButton::RightTrigger => "@pr1",
            GamepadButton::LeftTrigger2 => "@pl2",
            GamepadButton::RightTrigger2 => "@pr2",
            GamepadButton::LeftThumb => "@pl3",
            GamepadButton::RightThumb => "@pr3",
            GamepadButton::Select => "@select",
            GamepadButton::Start => "@start",
            GamepadButton::DPadUp => "@up",
            GamepadButton::DPadDown => "@down",
            GamepadButton::DPadLeft => "@left",
            GamepadButton::DPadRight => "@right",
            _ => "",
        };
        if !name.is_empty() {
            return name.into();
        }
    }
    if let Glyphs::Labelled(v) = g
        && let Some(labels) = ssx3_mods::input_remap::labels(v)
        && let Some(k) = crate::mods::remap::BUTTONS.iter().position(|&x| x == b)
    {
        return labels[k].to_ascii_uppercase();
    }
    match b {
        GamepadButton::South => "@x",
        GamepadButton::East => "@circle",
        GamepadButton::West => "@square",
        GamepadButton::North => "@tri",
        GamepadButton::LeftTrigger => "@l1",
        GamepadButton::RightTrigger => "@r1",
        GamepadButton::LeftTrigger2 => "L2",
        GamepadButton::RightTrigger2 => "R2",
        GamepadButton::LeftThumb => "L3",
        GamepadButton::RightThumb => "R3",
        GamepadButton::Select => "SELECT",
        GamepadButton::Start => "START",
        GamepadButton::DPadUp => "UP",
        GamepadButton::DPadDown => "DOWN",
        GamepadButton::DPadLeft => "LEFT",
        GamepadButton::DPadRight => "RIGHT",
        _ => "?",
    }
    .into()
}

/// The layer: the registry, its state and what the strip shows.
#[derive(Resource, Default)]
pub struct SelectLayer {
    /// Riding now ([`context`]), the frame before.
    pub riding: bool,
    /// This frame's offers (the mods', in `Update`).
    offers: Vec<Action>,
    /// The last frame's, which the gate runs on.
    actions: Vec<Action>,
    fired: Vec<&'static str>,
    pub latch: Latch,
    pub glyphs: Glyphs,
    /// `SSX3_SELECT_KEYS`: (frame, verb, button); the buttons it holds.
    script: Vec<(u32, String, GamepadButton)>,
    script_held: Vec<GamepadButton>,
    script_read: bool,
}

impl SelectLayer {
    /// A mod's action for this frame.
    pub fn offer(&mut self, a: Action) {
        self.offers.push(a);
    }

    /// Whether the action `id` was run this frame (taken once).
    pub fn take(&mut self, id: &str) -> bool {
        let before = self.fired.len();
        self.fired.retain(|&f| f != id);
        self.fired.len() != before
    }

    /// The strip's rows while latched: each action that applies, its
    /// button's text and its label, in their order.
    pub fn strip(&self, port: bool) -> Option<Vec<(String, String)>> {
        if !self.latch.latched() {
            return None;
        }
        let mut a: Vec<&Action> = self.actions.iter().filter(|a| a.applies).collect();
        a.sort_by_key(|a| a.order);
        let rows: Vec<(String, String)> = a.into_iter().map(|a| (button_text_with(a.button, self.glyphs, port), a.label.clone())).collect();
        (!rows.is_empty()).then_some(rows)
    }

    /// The strip's heading: Select as the pad names it.
    pub fn heading(&self) -> String {
        button_text(GamepadButton::Select, self.glyphs)
    }

    /// Whether the gate has the layer to run this frame (after
    /// [`begin`]): riding, with an action offered.
    pub fn armed(&self) -> bool {
        self.riding && !self.actions.is_empty()
    }

    fn read_script(&mut self) {
        if self.script_read {
            return;
        }
        self.script_read = true;
        self.script = std::env::var("SSX3_SELECT_KEYS")
            .unwrap_or_default()
            .split(',')
            .filter_map(|s| {
                let (f, rest) = s.split_once(':')?;
                let (verb, name) = rest.trim().split_once('=')?;
                let k = ssx3_mods::input_remap::BUTTONS.iter().position(|n| n.eq_ignore_ascii_case(name.trim())).filter(|&k| k < crate::mods::remap::BUTTONS.len())?;
                Some((f.trim().parse().ok()?, verb.trim().to_ascii_lowercase(), crate::mods::remap::BUTTONS[k]))
            })
            .collect();
    }
}

/// The start of the gate's frame (`super::overlay::gate`): last frame's
/// runs dropped, the offers made since taken as the actions, the layer off
/// unless [`frame`] runs this frame.
pub(crate) fn begin(layer: &mut SelectLayer) -> Latch {
    layer.fired.clear();
    layer.actions = std::mem::take(&mut layer.offers);
    layer.read_script();
    std::mem::take(&mut layer.latch)
}

/// A tool's press due on a frame the layer doesn't run (not riding, or no
/// action offered): said in the log, so a script's timing can be checked.
pub(crate) fn unarmed(layer: &SelectLayer, frame: u32) {
    for (_, verb, b) in layer.script.iter().filter(|(f, ..)| *f == frame) {
        info!("select layer: {verb} {b:?} at frame {frame} not taken ({})", if layer.riding { "no action offered" } else { "not riding" });
    }
}

/// The gate's part: one frame of the layer on the pads as the game will
/// read them (`latch` what [`begin`] took). Returns the presses to keep
/// from the game, by pad entity.
pub(crate) fn frame(layer: &mut SelectLayer, latch: Latch, pads: &[(Entity, &Gamepad)], frame: u32, dt: f32, mode: SelectMode, timeout: f32) -> Vec<(Entity, GamepadButton)> {
    layer.latch = latch;
    // The tool's presses this frame.
    let mut s_pressed = Vec::new();
    let mut s_released = Vec::new();
    for (_, verb, b) in layer.script.iter().filter(|(f, ..)| *f == frame) {
        match verb.as_str() {
            "tap" | "hold" => s_pressed.push(*b),
            "release" => s_released.push(*b),
            _ => {}
        }
    }
    // A tap is let go the frame after.
    let taps: Vec<GamepadButton> = layer.script.iter().filter(|(f, v, _)| *f + 1 == frame && v == "tap").map(|(.., b)| *b).collect();
    s_released.extend(taps);
    for b in &s_pressed {
        if !layer.script_held.contains(b) {
            layer.script_held.push(*b);
        }
    }
    let script_held_now = layer.script_held.clone();
    layer.script_held.retain(|b| !s_released.contains(b));
    let select = GamepadButton::Select;
    let mut f = PadFrame::default();
    for (k, (_, p)) in pads.iter().enumerate() {
        f.select |= p.pressed(select);
        f.select_pressed |= p.just_pressed(select);
        f.select_released |= p.just_released(select);
        if p.just_pressed(select) {
            layer.glyphs = p.vendor_id().filter(|&v| ssx3_mods::input_remap::labels(v).is_some()).map_or(Glyphs::PlayStation, Glyphs::Labelled);
        }
        for b in crate::mods::remap::BUTTONS.iter().copied().filter(|&b| b != select) {
            if p.just_pressed(b) {
                f.pressed.push((k, b));
            }
            f.others_held |= p.pressed(b);
        }
    }
    // The tool's (as pad index `usize::MAX`: nothing to swallow).
    f.select |= layer.script_held.contains(&select);
    f.select_pressed |= s_pressed.contains(&select);
    f.select_released |= s_released.contains(&select) && script_held_now.contains(&select);
    f.pressed.extend(s_pressed.iter().filter(|&&b| b != select).map(|&b| (usize::MAX, b)));
    f.others_held |= layer.script_held.iter().any(|&b| b != select);
    let was = layer.latch;
    let out = layer.latch.frame(&f, dt, mode, timeout, &layer.actions);
    if was.latched() != layer.latch.latched() || !out.fired.is_empty() {
        info!("select layer: {} (frame {frame}){}", if layer.latch.latched() { "latched" } else { "off" }, if out.fired.is_empty() { String::new() } else { format!(", ran {}", out.fired.join(", ")) });
    }
    layer.fired = out.fired;
    out.swallow.into_iter().filter_map(|(k, b)| pads.get(k).map(|(e, _)| (*e, b))).collect()
}

/// Whether the player rides now, for the next frame's layer: the race's
/// flow riding (state 4) with no game screen over the HUD and no pause, not
/// a replay playing, not leaving.
#[allow(clippy::type_complexity)]
pub(crate) fn context(
    mut layer: ResMut<SelectLayer>,
    state: Res<State<crate::mode::AppState>>,
    (ride, hud, replay, leaving): (Option<Res<crate::ride::Ride>>, Option<Res<crate::ui::hud::GameHud>>, Option<Res<crate::game_replay::GameReplay>>, Option<Res<crate::mode::RaceLeave>>),
) {
    let racing = *state.get() == crate::mode::AppState::Race && ride.is_some() && leaving.is_none();
    let flow = hud.as_deref().is_none_or(|h| h.flow.state == 4 && h.flow.overlays.hide == 0 && !h.flow.overlays.paused());
    let replaying = replay.is_some_and(|r| r.replay.playing());
    layer.riding = racing && flow && !replaying;
}

/// The layer's resource and its context; the gate runs it, the HUD draws it.
pub struct SelectLayerPlugin;

impl Plugin for SelectLayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SelectLayer>().add_systems(Update, context);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GamepadButton as B;

    fn acts() -> Vec<Action> {
        vec![
            Action::new("set", B::DPadDown, "Set checkpoint", true, 5),
            Action::new("back", B::DPadUp, "Back to checkpoint", false, 5),
            Action::new("yes", B::South, "Join", true, 0),
        ]
    }

    fn sel(pressed: bool, released: bool, held: bool) -> PadFrame {
        PadFrame { select: held, select_pressed: pressed, select_released: released, ..Default::default() }
    }

    fn press(b: GamepadButton) -> PadFrame {
        PadFrame { pressed: vec![(0, b)], others_held: true, ..Default::default() }
    }

    fn tap(l: &mut Latch, mode: SelectMode) {
        let a = acts();
        assert_eq!(l.frame(&sel(true, false, true), 0.016, mode, 2.0, &a), Out::default());
        assert_eq!(l.frame(&sel(false, false, true), 0.016, mode, 2.0, &a), Out::default());
        assert_eq!(l.frame(&sel(false, true, false), 0.016, mode, 2.0, &a), Out::default());
    }

    #[test]
    fn tap_then_press_runs_the_action_and_swallows_it() {
        let mut l = Latch::default();
        tap(&mut l, SelectMode::Both);
        assert!(l.latched());
        let out = l.frame(&press(B::DPadDown), 0.016, SelectMode::Both, 2.0, &acts());
        assert_eq!(out.fired, vec!["set"]);
        assert_eq!(out.swallow, vec![(0, B::DPadDown)]);
        assert_eq!(l, Latch::Idle);
        // The next press is the riding's again.
        assert_eq!(l.frame(&press(B::DPadDown), 0.016, SelectMode::Both, 2.0, &acts()), Out::default());
    }

    #[test]
    fn a_press_with_nothing_on_it_is_swallowed_and_ends_the_latch() {
        let mut l = Latch::default();
        // Back doesn't apply now; Square has nothing.
        for b in [B::DPadUp, B::West] {
            tap(&mut l, SelectMode::Both);
            let out = l.frame(&press(b), 0.016, SelectMode::Both, 2.0, &acts());
            assert!(out.fired.is_empty());
            assert_eq!(out.swallow, vec![(0, b)]);
            assert_eq!(l, Latch::Idle);
        }
    }

    #[test]
    fn tap_then_timeout() {
        let mut l = Latch::default();
        tap(&mut l, SelectMode::Both);
        for _ in 0..119 {
            assert_eq!(l.frame(&PadFrame::default(), 1.0 / 60.0, SelectMode::Both, 2.0, &acts()), Out::default());
        }
        assert!(l.latched());
        l.frame(&PadFrame::default(), 1.0 / 60.0, SelectMode::Both, 2.0, &acts());
        l.frame(&PadFrame::default(), 1.0 / 60.0, SelectMode::Both, 2.0, &acts());
        assert_eq!(l, Latch::Idle);
        assert_eq!(l.frame(&press(B::DPadDown), 0.016, SelectMode::Both, 2.0, &acts()), Out::default());
    }

    #[test]
    fn a_second_tap_cancels() {
        let mut l = Latch::default();
        tap(&mut l, SelectMode::Both);
        let a = acts();
        l.frame(&sel(true, false, true), 0.016, SelectMode::Both, 2.0, &a);
        l.frame(&sel(false, true, false), 0.016, SelectMode::Both, 2.0, &a);
        assert_eq!(l, Latch::Idle, "the cancelling Select's release doesn't latch again");
        assert_eq!(l.frame(&press(B::DPadDown), 0.016, SelectMode::Both, 2.0, &a), Out::default());
    }

    #[test]
    fn hold_and_press_runs_at_once() {
        let a = acts();
        let mut l = Latch::default();
        l.frame(&sel(true, false, true), 0.016, SelectMode::Both, 2.0, &a);
        let f = PadFrame { select: true, pressed: vec![(1, B::DPadDown)], others_held: true, ..Default::default() };
        let out = l.frame(&f, 0.016, SelectMode::Both, 2.0, &a);
        assert_eq!(out, Out { fired: vec!["set"], swallow: vec![(1, B::DPadDown)] });
        // A claimed button whose action doesn't apply: kept from the riding, not run.
        let f = PadFrame { select: true, pressed: vec![(1, B::DPadUp)], others_held: true, ..Default::default() };
        assert_eq!(l.frame(&f, 0.016, SelectMode::Both, 2.0, &a), Out { fired: vec![], swallow: vec![(1, B::DPadUp)] });
        // Let go: no latch (Select was used with another button).
        l.frame(&sel(false, true, false), 0.016, SelectMode::Both, 2.0, &a);
        assert_eq!(l, Latch::Idle);
        // Held with Square (no action): the riding's.
        l.frame(&sel(true, false, true), 0.016, SelectMode::Both, 2.0, &a);
        let f = PadFrame { select: true, pressed: vec![(0, B::West)], others_held: true, ..Default::default() };
        assert_eq!(l.frame(&f, 0.016, SelectMode::Both, 2.0, &a), Out::default());
    }

    #[test]
    fn the_modes() {
        let a = acts();
        // Latch only: a hold runs nothing and keeps nothing.
        let mut l = Latch::default();
        l.frame(&sel(true, false, true), 0.016, SelectMode::Latch, 2.0, &a);
        let f = PadFrame { select: true, pressed: vec![(0, B::DPadDown)], others_held: true, ..Default::default() };
        assert_eq!(l.frame(&f, 0.016, SelectMode::Latch, 2.0, &a), Out::default());
        // Hold only: a tap doesn't latch.
        let mut l = Latch::default();
        tap(&mut l, SelectMode::Hold);
        assert_eq!(l, Latch::Idle);
    }

    #[test]
    fn nothing_offered_nothing_latches() {
        let mut l = Latch::default();
        let none: Vec<Action> = acts().into_iter().map(|a| Action { applies: false, ..a }).collect();
        l.frame(&sel(true, false, true), 0.016, SelectMode::Both, 2.0, &none);
        l.frame(&sel(false, true, false), 0.016, SelectMode::Both, 2.0, &none);
        assert_eq!(l, Latch::Idle);
        l.frame(&sel(true, false, true), 0.016, SelectMode::Both, 2.0, &[]);
        l.frame(&sel(false, true, false), 0.016, SelectMode::Both, 2.0, &[]);
        assert_eq!(l, Latch::Idle);
    }

    #[test]
    fn select_with_another_button_held_is_no_tap() {
        let a = acts();
        let mut l = Latch::default();
        // L3 held, then Select (the overlay's opener).
        let f = PadFrame { select: true, select_pressed: true, others_held: true, ..Default::default() };
        l.frame(&f, 0.016, SelectMode::Both, 2.0, &a);
        l.frame(&sel(false, true, false), 0.016, SelectMode::Both, 2.0, &a);
        assert_eq!(l, Latch::Idle);
    }

    #[test]
    fn the_strip_lists_what_applies_in_order() {
        let mut layer = SelectLayer { actions: acts(), latch: Latch::Latched { left: 1.0 }, ..Default::default() };
        assert_eq!(layer.strip(false), Some(vec![("@x".into(), "Join".into()), ("DOWN".into(), "Set checkpoint".into())]));
        // The `crisp-ui` mod's glyphs: the D-pad's too.
        assert_eq!(layer.strip(true).unwrap()[1].0, "@down");
        layer.glyphs = Glyphs::Labelled(0x057e);
        assert_eq!(layer.strip(false).unwrap()[0].0, "B");
        assert_eq!(layer.heading(), "MINUS");
        layer.latch = Latch::Idle;
        assert_eq!(layer.strip(false), None);
        layer.actions.iter_mut().for_each(|a| a.applies = false);
        layer.latch = Latch::Latched { left: 1.0 };
        assert_eq!(layer.strip(false), None);
    }

    #[test]
    fn take_is_once() {
        let mut layer = SelectLayer { fired: vec!["set"], ..Default::default() };
        assert!(!layer.take("back"));
        assert!(layer.take("set"));
        assert!(!layer.take("set"));
    }
}
