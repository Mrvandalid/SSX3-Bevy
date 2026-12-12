//! The overlay's hold on the input: while it's open the game below sees no
//! key, mouse button, pad button or stick (the keyboard's `ButtonInput`,
//! the mouse's, every `Gamepad`'s, a Pro Controller's among them,
//! `crate::procon`), and what was held as it closed stays hidden until it
//! is let go, so the press that closes it never reaches the game.
//!
//! The true state is kept aside each frame it is hidden and put back
//! before Bevy reads the frame's input events ([`restore`]), so the press
//! and release counts stay right; a frame with nothing hidden touches
//! nothing.
//!
//! The overlay's own presses are read here from the true state: F1 or L3 +
//! Select (on any pad; L3 + Minus on a Pro Controller) opens and closes it;
//! the arrows, the D-pad or the left stick move (held, they repeat);
//! Enter / Space or Cross change; Backspace or Circle go back (the mods
//! tab's focus one column left, else close); Esc or Start close; Tab /
//! Page Up / Page Down or L1 / R1 switch tabs. While `input-remap`'s
//! press-to-bind waits (`Overlay::capture`), the pads' buttons go to it
//! instead (Start cancels, as Esc does; L3 + Select still closes). While a
//! text is typed the pads type on the on-screen keyboard (`super::osk`).

use std::collections::{HashMap, HashSet};

use bevy::input::gamepad::GamepadInput;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;

use ssx3_mods::input_remap as remap;

use super::{Intent, Overlay};

/// An input that can be held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Held {
    Key(KeyCode),
    Mouse(MouseButton),
    Pad(Entity, GamepadButton),
}

/// A pad's buttons and axes, put aside.
type PadState = (ButtonInput<GamepadButton>, Vec<(GamepadInput, f32)>);

/// The state put aside while hidden, and what stays hidden after closing.
#[derive(Resource, Default)]
pub struct Gate {
    keys: Option<ButtonInput<KeyCode>>,
    mouse: Option<ButtonInput<MouseButton>>,
    pads: HashMap<Entity, PadState>,
    swallow: HashSet<Held>,
    /// The Select layer's presses (`crate::ui::select_layer`), kept from
    /// the game until let go: read and hidden on the pads as the remap
    /// leaves them.
    layer_swallow: HashSet<(Entity, GamepadButton)>,
    was_open: bool,
    /// The input was hidden last frame (the overlay open, or the
    /// `photo-mode` mod's camera flying).
    was_held: bool,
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
            // `type=<text>` keeps its text's case.
            .filter_map(|(t, k)| {
                let k = k.trim();
                let k = match k.split_once('=') {
                    Some((a, b)) => format!("{}={b}", a.to_ascii_lowercase()),
                    None => k.to_ascii_lowercase(),
                };
                Some((t.trim().parse().ok()?, k))
            })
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
pub fn restore(mut gate: ResMut<Gate>, mut keys: ResMut<ButtonInput<KeyCode>>, mut mouse: ResMut<ButtonInput<MouseButton>>, mut pads: Query<(Entity, &mut Gamepad)>) {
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
    args: Res<crate::Args>,
    time: Res<Time<Real>>,
    photo: Option<Res<crate::mods::camera::Photo>>,
    mut typed: MessageReader<bevy::input::keyboard::KeyboardInput>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    (mut layer, settings): (ResMut<crate::ui::select_layer::SelectLayer>, Option<Res<crate::settings::Settings>>),
) {
    let gate = &mut *gate;
    // The Select layer's frame begins: the mods' offers taken (it runs
    // below, after the remap, only while riding with an action offered).
    let latch = crate::ui::select_layer::begin(&mut layer);
    // The keyboard's characters this frame (read every frame, so none
    // waits for a typing to start).
    let typed: Vec<bevy::input::keyboard::KeyboardInput> = typed.read().filter(|k| k.state.is_pressed()).cloned().collect();
    let mut script_typed = String::new();
    let mut script_key = false;
    gate.frame += 1;
    let no_pad = args.no_pad;
    // The window not focused (`--background-input` reads it anyway): the
    // devices' input hidden from everything, the overlay's own reading
    // too, as under the overlay; the scripts (`SSX3_OVERLAY_KEYS` here,
    // the others outside the device state) still play.
    let unfocused = !args.background_input && windows.single().is_ok_and(|w| !w.focused);
    if unfocused {
        gate.keys = Some(keys.clone());
        gate.mouse = Some(mouse.clone());
        for (e, pad) in &pads {
            gate.pads.insert(e, (pad.digital().clone(), pad.analog().all_axes_and_values().map(|(k, v)| (*k, v)).collect()));
        }
        keys.reset_all();
        mouse.reset_all();
        motion.delta = Vec2::ZERO;
        scroll.delta = Vec2::ZERO;
        for (_, mut pad) in &mut pads {
            pad.digital_mut().reset_all();
            *pad.analog_mut() = Axis::default();
        }
    }
    let typed: Vec<_> = if unfocused { Vec::new() } else { typed };

    // The opener: F1 (Shift+F1 is the passes' list), or L3 + Select.
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let mut toggle = overlay.allowed && keys.just_pressed(KeyCode::F1) && !shift;
    if overlay.allowed && !no_pad {
        for (_, pad) in &pads {
            let (l3, select) = (GamepadButton::LeftThumb, GamepadButton::Select);
            toggle |= pad.pressed(l3) && pad.pressed(select) && (pad.just_pressed(l3) || pad.just_pressed(select));
        }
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
            "back" => intents.push(Intent::Back),
            "tab" => intents.push(Intent::Tab(1)),
            "prevtab" => intents.push(Intent::Tab(-1)),
            "look" => intents.push(Intent::Look),
            // The on-screen keyboard's key under its cursor, as Cross types it.
            "key" => script_key = true,
            k if k.starts_with("type=") => script_typed += &k["type=".len()..],
            _ => {}
        }
    }
    if toggle {
        overlay.open = !overlay.open;
        overlay.pause = true;
        // The opener (F1, L3 + Select) is never captured: it ends a capture.
        if overlay.capture.take().is_some() {
            overlay.status = "Binding cancelled".into();
        }
        if let Some(e) = overlay.edit.take() {
            overlay.edited = Some((e, false));
        }
    }

    // The pads as the remap's tables take them (`crate::mods::remap::apply`'s
    // order: pad 1 the first entity), and each table's first pad's labels.
    let mut order: Vec<Entity> = if no_pad { Vec::new() } else { pads.iter().map(|(e, _)| e).collect() };
    order.sort();
    if overlay.open {
        let mut labels = [None; remap::PADS];
        for (t, l) in labels.iter_mut().enumerate() {
            *l = order.get(t).and_then(|&e| pads.get(e).ok()).and_then(|(_, p)| p.vendor_id()).and_then(remap::labels);
        }
        overlay.pad_labels = labels;
    }

    if overlay.open && !toggle && let Some(mut c) = overlay.capture {
        // `input-remap`'s press-to-bind: the table's pads' raw buttons (the
        // remap is applied only after this, and not while open), Esc to
        // cancel; nothing else of the overlay's moves meanwhile.
        let (mut pressed, mut held) = (Vec::new(), Vec::new());
        for (k, &e) in order.iter().enumerate() {
            let Ok((_, pad)) = pads.get(e) else { continue };
            if k.min(remap::PADS - 1) != c.table {
                continue;
            }
            for (b, &button) in crate::mods::remap::BUTTONS.iter().enumerate() {
                if pad.just_pressed(button) {
                    pressed.push(b);
                }
                if pad.pressed(button) {
                    held.push(b);
                }
            }
        }
        pressed.sort();
        pressed.dedup();
        held.sort();
        held.dedup();
        match c.frame(&pressed, &held, keys.just_pressed(KeyCode::Escape), time.delta_secs()) {
            Some(end) => {
                overlay.capture = None;
                overlay.captured = Some((c, end));
            }
            None => overlay.capture = Some(c),
        }
        intents.clear();
        // What's held as it ends (a D-pad direction just bound) doesn't move.
        gate.dirs = [true; 4];
        gate.repeat = REPEAT_FIRST;
    } else if overlay.open && !toggle && let Some(mut e) = overlay.edit.take() {
        // A text being typed: the keyboard's characters, Backspace, Enter
        // to keep it, Esc to drop it (Cross keeps, Circle drops on a pad;
        // the script's `type=`, `confirm` and `back` too).
        use bevy::input::keyboard::Key;
        let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
        let mut end = None;
        for k in &typed {
            match &k.logical_key {
                Key::Enter => end = Some(true),
                Key::Escape => end = Some(false),
                Key::Backspace => _ = e.text.pop(),
                Key::Space => super::model::typed(&mut e.text, " "),
                Key::Character(c) if !ctrl => super::model::typed(&mut e.text, c),
                _ => {}
            }
        }
        super::model::typed(&mut e.text, &script_typed);
        // The pads type on the on-screen keyboard (`osk`): Cross its key,
        // Square deletes, Triangle shifts, Start keeps, Circle drops; the
        // directions (the arrows too) move its cursor.
        let mut osk = overlay.osk;
        if !no_pad {
            for (_, pad) in &pads {
                if pad.just_pressed(GamepadButton::South)
                    && let Some(keep) = osk.press(&mut e.text)
                {
                    end = Some(keep);
                }
                if pad.just_pressed(GamepadButton::West) {
                    e.text.pop();
                }
                if pad.just_pressed(GamepadButton::North) {
                    osk.shift = !osk.shift;
                }
                if pad.just_pressed(GamepadButton::Start) {
                    end = Some(true);
                }
                if pad.just_pressed(GamepadButton::East) {
                    end = Some(false);
                }
            }
        }
        for i in directions(gate, &keys, &pads, no_pad, time.delta_secs()) {
            osk.step(i);
        }
        if script_key && let Some(keep) = osk.press(&mut e.text) {
            end = Some(keep);
        }
        for i in intents.drain(..) {
            match i {
                Intent::Confirm => end = Some(true),
                Intent::Back | Intent::Close => end = Some(false),
                Intent::Up | Intent::Down | Intent::Left | Intent::Right => osk.step(i),
                _ => {}
            }
        }
        overlay.osk = osk;
        match end {
            Some(keep) => {
                overlay.edited = Some((e, keep));
                // What's held as it ends (Enter) doesn't move.
                gate.dirs = [true; 4];
                gate.repeat = REPEAT_FIRST;
            }
            None => overlay.edit = Some(e),
        }
    } else if overlay.open && !toggle {
        let mut press = |cond: bool, i: Intent| {
            if cond {
                intents.push(i);
            }
        };
        press(keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]), Intent::Confirm);
        press(keys.just_pressed(KeyCode::Escape), Intent::Close);
        press(keys.just_pressed(KeyCode::F2), Intent::Look);
        press(keys.just_pressed(KeyCode::Backspace), Intent::Back);
        press(keys.just_pressed(KeyCode::Tab) && !shift || keys.just_pressed(KeyCode::PageDown), Intent::Tab(1));
        press(keys.just_pressed(KeyCode::Tab) && shift || keys.just_pressed(KeyCode::PageUp), Intent::Tab(-1));
        if !no_pad {
            for (_, pad) in &pads {
                press(pad.just_pressed(GamepadButton::South), Intent::Confirm);
                press(pad.just_pressed(GamepadButton::East), Intent::Back);
                press(pad.just_pressed(GamepadButton::Start), Intent::Close);
                press(pad.just_pressed(GamepadButton::RightThumb), Intent::Look);
                press(pad.just_pressed(GamepadButton::RightTrigger), Intent::Tab(1));
                press(pad.just_pressed(GamepadButton::LeftTrigger), Intent::Tab(-1));
            }
        }
        intents.extend(directions(gate, &keys, &pads, no_pad, time.delta_secs()));
    } else {
        gate.dirs = [false; 4];
    }
    for i in intents {
        if i == Intent::Close || i == Intent::Back && overlay.back_closes() {
            overlay.open = false;
        } else if overlay.open {
            overlay.intents.push(i);
            overlay.follow = true;
        }
    }

    // The `photo-mode` mod's seam: while its camera flies (it read its
    // keys from the true state before this), the game sees nothing, as
    // under the overlay; nor while the updater's notice asks (`crate::update`).
    let held = overlay.open || photo.is_some_and(|p| p.on) || crate::update::modal();
    // Closed this frame (or by the mouse last frame): what's held stays
    // hidden until let go.
    if gate.was_held && !held {
        gate.swallow.extend(keys.get_pressed().map(|&k| Held::Key(k)));
        gate.swallow.extend(mouse.get_pressed().map(|&m| Held::Mouse(m)));
        for (e, pad) in &pads {
            gate.swallow.extend(pad.get_pressed().map(|&b| Held::Pad(e, b)));
        }
    }
    if gate.was_open != overlay.open {
        info!("settings overlay {} (frame {})", if overlay.open { "open" } else { "shut" }, gate.frame);
    }
    gate.was_open = overlay.open;
    // Focused again: what's held as it comes back stays hidden until let go.
    gate.was_held = held || unfocused;
    if unfocused {
        return;
    }
    // The `input-remap` mod's seam (`crate::mods::remap`): the pads rewritten
    // after the overlay's own keys were read above, from the true state,
    // which goes aside with the rest and back before the next frame.
    let remap = crate::mods::remap::active(&args);
    // The Select layer: riding, with a mod's action offered (none with
    // every mod off, so this frame's input then goes untouched as before).
    let armed = !held && layer.armed();
    if !armed {
        crate::ui::select_layer::unarmed(&layer, gate.frame);
    }
    if !armed {
        gate.layer_swallow.clear();
    }
    if !held && gate.swallow.is_empty() && remap.is_none() && !armed {
        return;
    }

    // Put the true state aside, then hide it.
    gate.keys = Some(keys.clone());
    gate.mouse = Some(mouse.clone());
    for (e, pad) in &pads {
        gate.pads.insert(e, (pad.digital().clone(), pad.analog().all_axes_and_values().map(|(k, v)| (*k, v)).collect()));
    }
    if held {
        keys.reset_all();
        mouse.reset_all();
        motion.delta = Vec2::ZERO;
        scroll.delta = Vec2::ZERO;
        for (_, mut pad) in &mut pads {
            pad.digital_mut().reset_all();
            *pad.analog_mut() = Axis::default();
        }
        return;
    }
    let pad_held: HashSet<(Entity, GamepadButton)> = pads.iter().flat_map(|(e, p)| p.get_pressed().map(move |&b| (e, b))).collect();
    gate.swallow.retain(|h| match *h {
        Held::Key(k) => keys.pressed(k),
        Held::Mouse(m) => mouse.pressed(m),
        Held::Pad(e, b) => pad_held.contains(&(e, b)),
    });
    // What closed the overlay stays hidden: let go of before the mapping.
    swallow(&gate.swallow, &mut keys, &mut mouse, &mut pads);
    if let Some(r) = remap {
        crate::mods::remap::apply(&r, &mut pads);
    }
    if armed {
        // On the pads as the game reads them (remapped): its presses kept
        // from the game while held.
        let input = crate::settings::Settings::default().input;
        let input = settings.as_deref().map_or(input, |s| s.input);
        let mut list: Vec<(Entity, &Gamepad)> = if no_pad { Vec::new() } else { pads.iter().collect() };
        list.sort_by_key(|(e, _)| *e);
        let new = crate::ui::select_layer::frame(&mut layer, latch, &list, gate.frame, time.delta_secs(), input.select_layer, input.timeout());
        gate.layer_swallow.retain(|&(e, b)| pads.get(e).is_ok_and(|(_, p)| p.pressed(b)));
        gate.layer_swallow.extend(new);
        for &(e, b) in &gate.layer_swallow {
            if let Ok((_, mut pad)) = pads.get_mut(e) {
                pad.digital_mut().reset(b);
                pad.analog_mut().set(GamepadInput::Button(b), 0.0);
            }
        }
    }
}

/// The directions held, from every device (the arrows, the D-pads, the
/// left sticks): a new one moves at once; one held repeats.
fn directions(gate: &mut Gate, keys: &ButtonInput<KeyCode>, pads: &Query<(Entity, &mut Gamepad)>, no_pad: bool, dt: f32) -> Vec<Intent> {
    let mut dirs = [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight].map(|k| keys.pressed(k));
    if !no_pad {
        for (_, pad) in pads {
            stick(&mut dirs, pad.left_stick());
            for (d, b) in [GamepadButton::DPadUp, GamepadButton::DPadDown, GamepadButton::DPadLeft, GamepadButton::DPadRight].into_iter().enumerate() {
                dirs[d] |= pad.pressed(b);
            }
        }
    }
    let fresh = (0..4).any(|d| dirs[d] && !gate.dirs[d]);
    gate.repeat -= dt;
    let fire = if fresh {
        gate.repeat = REPEAT_FIRST;
        true
    } else if dirs.iter().any(|&d| d) && gate.repeat <= 0.0 {
        gate.repeat = REPEAT_NEXT;
        true
    } else {
        false
    };
    let mut out = Vec::new();
    if fire {
        for (d, i) in [Intent::Up, Intent::Down, Intent::Left, Intent::Right].into_iter().enumerate() {
            if dirs[d] && (!fresh || !gate.dirs[d]) {
                out.push(i);
            }
        }
    }
    gate.dirs = dirs;
    out
}

/// Hides what `held` holds.
fn swallow(held: &HashSet<Held>, keys: &mut ButtonInput<KeyCode>, mouse: &mut ButtonInput<MouseButton>, pads: &mut Query<(Entity, &mut Gamepad)>) {
    for h in held.iter().copied() {
        match h {
            Held::Key(k) => keys.reset(k),
            Held::Mouse(m) => mouse.reset(m),
            Held::Pad(e, b) => {
                if let Ok((_, mut pad)) = pads.get_mut(e) {
                    pad.digital_mut().reset(b);
                    pad.analog_mut().set(GamepadInput::Button(b), 0.0);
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
