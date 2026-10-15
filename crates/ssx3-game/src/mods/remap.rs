//! The `input-remap` mod's seam (`docs/mods.md`; its tables and curves are
//! `ssx3_mods::input_remap`): each frame, after the settings overlay has
//! read its own keys from the true state (`crate::ui::overlay`'s gate, which
//! puts that state aside and back), every gamepad's buttons and sticks are
//! rewritten as the mod's tables give them, so that everything of the
//! game's reading a `Gamepad` (the riding, the front end, the HUD's
//! screens, the replays) reads the remapped pad. With the mod off, or its
//! tables and sticks the pad's own, nothing is touched.

use bevy::input::gamepad::GamepadInput;
use bevy::prelude::*;
use ssx3_mods::input_remap::{ACTIONS, Remap};

/// The PS2 pad's buttons as Bevy's (`ssx3_mods::input_remap::BUTTONS`'
/// order): a button by its place on the pad.
pub const BUTTONS: [GamepadButton; ACTIONS] = [
    GamepadButton::South,
    GamepadButton::East,
    GamepadButton::West,
    GamepadButton::North,
    GamepadButton::LeftTrigger,
    GamepadButton::LeftTrigger2,
    GamepadButton::RightTrigger,
    GamepadButton::RightTrigger2,
    GamepadButton::LeftThumb,
    GamepadButton::RightThumb,
    GamepadButton::Select,
    GamepadButton::Start,
    GamepadButton::DPadUp,
    GamepadButton::DPadDown,
    GamepadButton::DPadLeft,
    GamepadButton::DPadRight,
];

/// The run's tables when the mod is on and changes something.
pub fn active(args: &crate::Args) -> Option<Remap> {
    if args.no_pad || !crate::mods::on(args, crate::mods::Mod::InputRemap) {
        return None;
    }
    let r = Remap::of(&args.mod_options);
    (!r.buttons_are_own() || !r.sticks_are_own(crate::ride::STICK_DEADZONE)).then_some(r)
}

/// Rewrites the pads (in the order the port reads them, by entity: pad 1
/// the first) as `remap` gives them.
pub fn apply(remap: &Remap, pads: &mut Query<(Entity, &mut Gamepad)>) {
    let mut order: Vec<Entity> = pads.iter().map(|(e, _)| e).collect();
    order.sort();
    for (k, e) in order.into_iter().enumerate() {
        let Ok((_, mut pad)) = pads.get_mut(e) else { continue };
        if !remap.buttons_are_own() {
            buttons(remap, k, &mut pad);
        }
        if !remap.sticks_are_own(crate::ride::STICK_DEADZONE) {
            for (x, y) in [(GamepadAxis::LeftStickX, GamepadAxis::LeftStickY), (GamepadAxis::RightStickX, GamepadAxis::RightStickY)] {
                let v = [pad.get(x).unwrap_or(0.0), pad.get(y).unwrap_or(0.0)];
                let [vx, vy] = remap.stick(v, crate::ride::STICK_DEADZONE);
                let a = pad.analog_mut();
                a.set(GamepadInput::Axis(x), vx);
                a.set(GamepadInput::Axis(y), vy);
            }
        }
    }
}

/// Pad `k`'s sixteen buttons each from its action's button: held, just
/// pressed and just released as that button is, and its analog value
/// (the triggers').
fn buttons(remap: &Remap, k: usize, pad: &mut Gamepad) {
    let was = pad.digital().clone();
    let values: Vec<Option<f32>> = BUTTONS.iter().map(|&b| pad.get(b)).collect();
    let d = pad.digital_mut();
    for b in BUTTONS {
        d.reset(b);
    }
    for (a, &to) in BUTTONS.iter().enumerate() {
        let Some(s) = remap.source(k, a) else { continue };
        let from = BUTTONS[s];
        if was.pressed(from) {
            d.press(to);
            if !was.just_pressed(from) {
                d.clear_just_pressed(to);
            }
        } else if was.just_released(from) {
            d.press(to);
            d.release(to);
            d.clear_just_pressed(to);
        }
    }
    let analog = pad.analog_mut();
    for (a, &to) in BUTTONS.iter().enumerate() {
        let v = remap.source(k, a).and_then(|s| values[s]).unwrap_or(0.0);
        analog.set(GamepadInput::Button(to), v);
    }
}
