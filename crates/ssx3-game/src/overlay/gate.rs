//! The overlay's hold on the input: while it's open the game below sees no
//! key, mouse button, pad button or stick (the keyboard's `ButtonInput`,
//! the mouse's, every `Gamepad` and the Pro Controller read directly,
//! `crate::procon`), and what was held as it closed stays hidden until it
//! is let go, so the press that closes it never reaches the game.
//!
//! The true state is kept aside each frame it is hidden and put back
//! before Bevy reads the frame's input events ([`restore`]), so the press
//! and release counts stay right; a frame with nothing hidden touches
//! nothing.
//!
//! The overlay's own presses are read here from the true state: F1 or L3 +
//! Select (on any pad; Minus on the Pro Controller) opens and closes it;
//! the arrows, the D-pad or the left stick move (held, they repeat);
//! Enter / Space or Cross change; Esc / Backspace, Circle or Start close;
//! Tab / Page Up / Page Down or L1 / R1 switch tabs.

use std::collections::{HashMap, HashSet};

use bevy::input::gamepad::GamepadInput;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;

use super::{Intent, Overlay};
use crate::procon::{self, ProCon, button};

/// An input that can be held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Held {
    Key(KeyCode),
    Mouse(MouseButton),
    Pad(Entity, GamepadButton),
    Pro((usize, u8)),
}

/// The Pro Controller's buttons the overlay looks at or may hide.
const PRO_BUTTONS: [(usize, u8); 15] = [
    button::SOUTH,
    button::EAST,
    button::WEST,
    crate::hud::PRO_NORTH,
    button::R,
    button::ZR,
    button::L,
    button::ZL,
    button::UP,
    button::DOWN,
    button::LEFT,
    button::RIGHT,
    button::RSTICK,
    button::LSTICK,
    button::MINUS,
];

/// A pad's buttons and axes, put aside.
type PadState = (ButtonInput<GamepadButton>, Vec<(GamepadInput, f32)>);

/// The state put aside while hidden, and what stays hidden after closing.
#[derive(Resource, Default)]
pub struct Gate {
    keys: Option<ButtonInput<KeyCode>>,
    mouse: Option<ButtonInput<MouseButton>>,
    pads: HashMap<Entity, PadState>,
    pro: Option<procon::State>,
    swallow: HashSet<Held>,
    was_open: bool,
    /// The Pro Controller's buttons last frame, for its presses.
    pro_last: [u8; 3],
    /// The directions held (up, down, left, right) and the time to the next repeat.
    dirs: [bool; 4],
    repeat: f32,
    /// `SSX3_OVERLAY_KEYS`: (frame, key) to press, a tool's.
    script: Vec<(u32, String)>,
    frame: u32,
}

impl Gate {
    pub fn new() -> Gate {
        let script = std::env::var("SSX3_OVERLAY_KEYS")
            .unwrap_or_default()
            .split(',')
            .filter_map(|s| s.split_once(':'))
            .filter_map(|(t, k)| Some((t.trim().parse().ok()?, k.trim().to_ascii_lowercase())))
            .collect();
        Gate { script, ..Gate::default() }
    }
}

/// The first press of a held direction moves at once; held, it repeats.
const REPEAT_FIRST: f32 = 0.4;
const REPEAT_NEXT: f32 = 0.09;
/// How far a stick goes to count as a direction.
const STICK: f32 = 0.6;

/// Puts the true state back before the frame's input is read.
pub fn restore(mut gate: ResMut<Gate>, mut keys: ResMut<ButtonInput<KeyCode>>, mut mouse: ResMut<ButtonInput<MouseButton>>, mut pads: Query<(Entity, &mut Gamepad)>, procon: Option<ResMut<ProCon>>) {
    if let Some(k) = gate.keys.take() {
        *keys = k;
    }
    if let Some(m) = gate.mouse.take() {
        *mouse = m;
    }
    let mut saved = std::mem::take(&mut gate.pads);
    for (e, mut pad) in &mut pads {
        if let Some((digital, analog)) = saved.remove(&e) {
            *pad.digital_mut() = digital;
            let a = pad.analog_mut();
            *a = Axis::default();
            for (k, v) in analog {
                a.set(k, v);
            }
        }
    }
    if let (Some(s), Some(mut p)) = (gate.pro.take(), procon) {
        p.set_state(s);
    }
}

/// Reads the overlay's presses and hides the input from the game while
/// it's open (and what it closed with until let go).
#[allow(clippy::too_many_arguments)]
pub fn gate(
    mut gate: ResMut<Gate>,
    mut overlay: ResMut<Overlay>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    mut pads: Query<(Entity, &mut Gamepad)>,
    mut procon: Option<ResMut<ProCon>>,
    args: Res<crate::Args>,
    time: Res<Time<Real>>,
) {
    let gate = &mut *gate;
    gate.frame += 1;
    let no_pad = args.no_pad;
    // The Pro Controller shows up as a Bevy gamepad too, garbled: skip it
    // there, as the game does.
    let is_pro = |pad: &Gamepad| procon.is_some() && pad.vendor_id() == Some(procon::VENDOR) && pad.product_id() == Some(procon::PRODUCT);
    let pro_now = procon.as_deref().filter(|_| !no_pad).map(|p| p.state().0).unwrap_or([0; 3]);
    let pro_held = |b: (usize, u8)| pro_now[b.0 - 3] & b.1 != 0;
    let pro_pressed = |b: (usize, u8)| pro_held(b) && gate.pro_last[b.0 - 3] & b.1 == 0;

    // The opener: F1 (Shift+F1 is the passes' list), or L3 + Select.
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let mut toggle = overlay.allowed && keys.just_pressed(KeyCode::F1) && !shift;
    if overlay.allowed && !no_pad {
        for (_, pad) in &pads {
            if is_pro(pad) {
                continue;
            }
            let (l3, select) = (GamepadButton::LeftThumb, GamepadButton::Select);
            toggle |= pad.pressed(l3) && pad.pressed(select) && (pad.just_pressed(l3) || pad.just_pressed(select));
        }
        toggle |= pro_held(button::LSTICK) && pro_held(button::MINUS) && (pro_pressed(button::LSTICK) || pro_pressed(button::MINUS));
    }
    let mut intents = Vec::new();
    for (_, k) in gate.script.iter().filter(|(f, _)| *f == gate.frame) {
        match k.as_str() {
            "open" if !overlay.open => toggle = true,
            "close" if overlay.open => toggle = true,
            "toggle" => toggle = true,
            "up" => intents.push(Intent::Up),
            "down" => intents.push(Intent::Down),
            "left" => intents.push(Intent::Left),
            "right" => intents.push(Intent::Right),
            "confirm" => intents.push(Intent::Confirm),
            "back" => intents.push(Intent::Close),
            "tab" => intents.push(Intent::Tab(1)),
            "prevtab" => intents.push(Intent::Tab(-1)),
            _ => {}
        }
    }
    if toggle {
        overlay.open = !overlay.open;
        overlay.pause = true;
    }

    if overlay.open && !toggle {
        // The directions held, from every device.
        let mut dirs = [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight].map(|k| keys.pressed(k));
        let mut press = |cond: bool, i: Intent| {
            if cond {
                intents.push(i);
            }
        };
        press(keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]), Intent::Confirm);
        press(keys.any_just_pressed([KeyCode::Escape, KeyCode::Backspace]), Intent::Close);
        press(keys.just_pressed(KeyCode::Tab) && !shift || keys.just_pressed(KeyCode::PageDown), Intent::Tab(1));
        press(keys.just_pressed(KeyCode::Tab) && shift || keys.just_pressed(KeyCode::PageUp), Intent::Tab(-1));
        if !no_pad {
            for (_, pad) in &pads {
                if is_pro(pad) {
                    continue;
                }
                stick(&mut dirs, pad.left_stick());
                for (d, b) in [GamepadButton::DPadUp, GamepadButton::DPadDown, GamepadButton::DPadLeft, GamepadButton::DPadRight].into_iter().enumerate() {
                    dirs[d] |= pad.pressed(b);
                }
                press(pad.just_pressed(GamepadButton::South), Intent::Confirm);
                press(pad.any_just_pressed([GamepadButton::East, GamepadButton::Start]), Intent::Close);
                press(pad.just_pressed(GamepadButton::RightTrigger), Intent::Tab(1));
                press(pad.just_pressed(GamepadButton::LeftTrigger), Intent::Tab(-1));
            }
            if let Some(p) = procon.as_deref() {
                stick(&mut dirs, p.left);
                for (d, b) in [button::UP, button::DOWN, button::LEFT, button::RIGHT].into_iter().enumerate() {
                    dirs[d] |= pro_held(b);
                }
                press(pro_pressed(button::SOUTH), Intent::Confirm);
                press(pro_pressed(button::EAST) || pro_pressed(button::PLUS), Intent::Close);
                press(pro_pressed(button::R), Intent::Tab(1));
                press(pro_pressed(button::L), Intent::Tab(-1));
            }
        }
        // A new direction moves at once; one held repeats.
        let fresh = (0..4).any(|d| dirs[d] && !gate.dirs[d]);
        gate.repeat -= time.delta_secs();
        let fire = if fresh {
            gate.repeat = REPEAT_FIRST;
            true
        } else if dirs.iter().any(|&d| d) && gate.repeat <= 0.0 {
            gate.repeat = REPEAT_NEXT;
            true
        } else {
            false
        };
        if fire {
            for (d, i) in [Intent::Up, Intent::Down, Intent::Left, Intent::Right].into_iter().enumerate() {
                if dirs[d] && (!fresh || !gate.dirs[d]) {
                    intents.push(i);
                }
            }
        }
        gate.dirs = dirs;
    } else {
        gate.dirs = [false; 4];
    }
    gate.pro_last = pro_now;
    for i in intents {
        if i == Intent::Close {
            overlay.open = false;
        } else if overlay.open {
            overlay.intents.push(i);
        }
    }

    // Closed this frame (or by the mouse last frame): what's held stays
    // hidden until let go.
    if gate.was_open && !overlay.open {
        gate.swallow.extend(keys.get_pressed().map(|&k| Held::Key(k)));
        gate.swallow.extend(mouse.get_pressed().map(|&m| Held::Mouse(m)));
        for (e, pad) in &pads {
            gate.swallow.extend(pad.get_pressed().map(|&b| Held::Pad(e, b)));
        }
        gate.swallow.extend(PRO_BUTTONS.into_iter().filter(|&b| pro_held(b)).map(Held::Pro));
    }
    if gate.was_open != overlay.open {
        info!("settings overlay {} (frame {})", if overlay.open { "open" } else { "shut" }, gate.frame);
    }
    gate.was_open = overlay.open;
    if !overlay.open && gate.swallow.is_empty() {
        return;
    }

    // Put the true state aside, then hide it.
    gate.keys = Some(keys.clone());
    gate.mouse = Some(mouse.clone());
    for (e, pad) in &pads {
        gate.pads.insert(e, (pad.digital().clone(), pad.analog().all_axes_and_values().map(|(k, v)| (*k, v)).collect()));
    }
    gate.pro = procon.as_deref().map(|p| p.state());
    if overlay.open {
        keys.reset_all();
        mouse.reset_all();
        motion.delta = Vec2::ZERO;
        scroll.delta = Vec2::ZERO;
        for (_, mut pad) in &mut pads {
            pad.digital_mut().reset_all();
            *pad.analog_mut() = Axis::default();
        }
        if let Some(p) = procon.as_deref_mut() {
            p.set_state(([0; 3], Vec2::ZERO, Vec2::ZERO));
        }
        return;
    }
    let pad_held: HashSet<(Entity, GamepadButton)> = pads.iter().flat_map(|(e, p)| p.get_pressed().map(move |&b| (e, b))).collect();
    gate.swallow.retain(|h| match *h {
        Held::Key(k) => keys.pressed(k),
        Held::Mouse(m) => mouse.pressed(m),
        Held::Pad(e, b) => pad_held.contains(&(e, b)),
        Held::Pro(b) => pro_held(b),
    });
    for h in gate.swallow.iter().copied() {
        match h {
            Held::Key(k) => keys.reset(k),
            Held::Mouse(m) => mouse.reset(m),
            Held::Pad(e, b) => {
                if let Ok((_, mut pad)) = pads.get_mut(e) {
                    pad.digital_mut().reset(b);
                    pad.analog_mut().set(GamepadInput::Button(b), 0.0);
                }
            }
            Held::Pro(b) => {
                if let Some(p) = procon.as_deref_mut() {
                    p.release(b);
                }
            }
        }
    }
}

/// A stick past [`STICK`] as directions (up, down, left, right).
fn stick(dirs: &mut [bool; 4], s: Vec2) {
    dirs[0] |= s.y > STICK;
    dirs[1] |= s.y < -STICK;
    dirs[2] |= s.x < -STICK;
    dirs[3] |= s.x > STICK;
}
