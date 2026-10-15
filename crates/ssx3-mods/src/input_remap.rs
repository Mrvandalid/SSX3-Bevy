//! The `input-remap` mod (`docs/mods.md`): the pad's buttons remapped to
//! the game's actions, and the sticks' dead zone and response curve, as a
//! player sets them in the overlay or the settings file. The game reads
//! the same actions it always does; the mod only changes which of the
//! controller's buttons stands for each, as a different controller would.
//!
//! The actions are the PS2 pad's sixteen buttons (what the game's control
//! map, `DATA/CONFIG/INPUT.MAP`, binds its actions to), and so are the
//! buttons they're mapped to: a controller's buttons by their place on a
//! PS2's pad (cross is the bottom face button, a pad's South). Each action
//! takes one button, or none; two actions may take the same button (one
//! press does both). There is a table for the first gamepad and one for
//! the second (in the order the port reads them); any further pad takes
//! the second's.
//!
//! The sticks: a radial dead zone and a power curve on what's past it,
//! `((r − dead zone) / (1 − dead zone))^curve`, handed on through the
//! port's own dead zone so that what the riding reads is that response.
//! With the port's dead zone and curve 1 (linear, the defaults) the sticks
//! pass untouched.

use crate::{Mod, ModOption, OptionKind, Options};

/// The buttons, by their place on a PS2 pad, then `none`: an option's
/// value is its place in this list.
pub const BUTTONS: [&str; 17] = ["cross", "circle", "square", "triangle", "l1", "l2", "r1", "r2", "l3", "r3", "select", "start", "up", "down", "left", "right", "none"];

/// The game's actions: the first sixteen [`BUTTONS`].
pub const ACTIONS: usize = 16;

/// The pads with a table of their own.
pub const PADS: usize = 2;

/// The stick's dead zone's default (%): the port's own (`ssx3-game`
/// `ride.rs`, `STICK_DEADZONE`), at which the mod leaves the sticks alone.
pub const DEAD_ZONE: f32 = 20.0;

macro_rules! button {
    // `$key` a token tree, so that `place!` can match it.
    ($pad:literal, $key:tt, $label:literal, $k:literal) => {
        ModOption {
            key: concat!("pad", $pad, "_", $key),
            label: concat!("Pad ", $pad, ": ", $label),
            about: concat!("The button for the game's ", $label, " on gamepad ", $pad, ", by its place on a PlayStation pad (", $key, ": ", place!($key), ")."),
            unit: "",
            kind: OptionKind::Named(&BUTTONS),
            default: $k as f32,
        }
    };
}

/// Where each of [`BUTTONS`] sits on a PlayStation pad, for the options'
/// text.
macro_rules! place {
    ("cross") => { "the bottom face button" };
    ("circle") => { "the right face button" };
    ("square") => { "the left face button" };
    ("triangle") => { "the top face button" };
    ("l1") => { "the left shoulder button" };
    ("l2") => { "the left trigger" };
    ("r1") => { "the right shoulder button" };
    ("r2") => { "the right trigger" };
    ("l3") => { "the left stick pressed in" };
    ("r3") => { "the right stick pressed in" };
    ("select") => { "the left of the middle buttons" };
    ("start") => { "the right of the middle buttons" };
    ("up") => { "the D-pad's up" };
    ("down") => { "the D-pad's down" };
    ("left") => { "the D-pad's left" };
    ("right") => { "the D-pad's right" };
}

/// The mod's options: each pad's table, then the sticks' dead zone and
/// curve.
pub const OPTIONS: [ModOption; 2 * ACTIONS + 2] = [
    button!(1, "cross", "Cross", 0),
    button!(1, "circle", "Circle", 1),
    button!(1, "square", "Square", 2),
    button!(1, "triangle", "Triangle", 3),
    button!(1, "l1", "L1", 4),
    button!(1, "l2", "L2", 5),
    button!(1, "r1", "R1", 6),
    button!(1, "r2", "R2", 7),
    button!(1, "l3", "L3", 8),
    button!(1, "r3", "R3", 9),
    button!(1, "select", "Select", 10),
    button!(1, "start", "Start", 11),
    button!(1, "up", "Up", 12),
    button!(1, "down", "Down", 13),
    button!(1, "left", "Left", 14),
    button!(1, "right", "Right", 15),
    button!(2, "cross", "Cross", 0),
    button!(2, "circle", "Circle", 1),
    button!(2, "square", "Square", 2),
    button!(2, "triangle", "Triangle", 3),
    button!(2, "l1", "L1", 4),
    button!(2, "l2", "L2", 5),
    button!(2, "r1", "R1", 6),
    button!(2, "r2", "R2", 7),
    button!(2, "l3", "L3", 8),
    button!(2, "r3", "R3", 9),
    button!(2, "select", "Select", 10),
    button!(2, "start", "Start", 11),
    button!(2, "up", "Up", 12),
    button!(2, "down", "Down", 13),
    button!(2, "left", "Left", 14),
    button!(2, "right", "Right", 15),
    ModOption {
        key: "dead_zone",
        label: "Stick dead zone",
        about: "How far a stick moves before it counts (20%: the port's).",
        unit: "%",
        kind: OptionKind::Range { min: 0.0, max: 60.0, step: 5.0 },
        default: DEAD_ZONE,
    },
    ModOption {
        key: "curve",
        label: "Stick response",
        about: "The stick's response past the dead zone: 1 linear (the game's); above 1 a power curve, finer near the centre.",
        unit: "",
        kind: OptionKind::Range { min: 1.0, max: 3.0, step: 0.25 },
        default: 1.0,
    },
];

/// The mod's settings for a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Remap {
    /// Per pad, each action's button ([`BUTTONS`]; 16 none).
    pub pads: [[u8; ACTIONS]; PADS],
    /// The sticks' dead zone (of full deflection, 0–0.6).
    pub dead_zone: f32,
    /// The power past it (1 linear).
    pub curve: f32,
}

impl Default for Remap {
    /// Every action on its own button, the port's dead zone, linear.
    fn default() -> Self {
        Remap { pads: [std::array::from_fn(|k| k as u8); PADS], dead_zone: DEAD_ZONE / 100.0, curve: 1.0 }
    }
}

impl Remap {
    /// The run's settings, from its options.
    pub fn of(options: &Options) -> Remap {
        let get = |key: &str| options.get(Mod::InputRemap, key);
        let mut pads = [[0; ACTIONS]; PADS];
        for (p, pad) in pads.iter_mut().enumerate() {
            for (a, b) in pad.iter_mut().enumerate() {
                *b = get(OPTIONS[p * ACTIONS + a].key) as u8;
            }
        }
        Remap { pads, dead_zone: get("dead_zone") / 100.0, curve: get("curve") }
    }

    /// The button that does action `action` on pad `pad` (counted from 0;
    /// past the tables, the last), none if unbound.
    pub fn source(&self, pad: usize, action: usize) -> Option<usize> {
        let b = usize::from(self.pads[pad.min(PADS - 1)][action]);
        (b < ACTIONS).then_some(b)
    }

    /// Whether the buttons are every pad's own.
    pub fn buttons_are_own(&self) -> bool {
        *self == Remap { dead_zone: self.dead_zone, curve: self.curve, ..Remap::default() }
    }

    /// Whether the sticks pass untouched, `port` being the port's dead zone.
    pub fn sticks_are_own(&self, port: f32) -> bool {
        self.dead_zone == port && self.curve == 1.0
    }

    /// The actions' states on pad `pad` from the buttons' (`held(b)` for
    /// button `b`): each action's button's, false when unbound.
    pub fn actions(&self, pad: usize, held: impl Fn(usize) -> bool) -> [bool; ACTIONS] {
        std::array::from_fn(|a| self.source(pad, a).is_some_and(&held))
    }

    /// A stick's position `v` as the riding should read it after the
    /// port's radial dead zone `port` (which takes `r` to
    /// `(r − port) / (1 − port)`): the mod's dead zone and curve, the
    /// result put back where the port's dead zone gives it out.
    pub fn stick(&self, v: [f32; 2], port: f32) -> [f32; 2] {
        if self.sticks_are_own(port) {
            return v;
        }
        let r = (v[0] * v[0] + v[1] * v[1]).sqrt();
        if r <= self.dead_zone || r == 0.0 {
            return [0.0, 0.0];
        }
        let out = ((r - self.dead_zone) / (1.0 - self.dead_zone)).min(1.0).powf(self.curve);
        let r2 = port + (1.0 - port) * out;
        [v[0] / r * r2, v[1] / r * r2]
    }
}

/// The buttons' names on a PlayStation pad, as the overlay shows them
/// ([`BUTTONS`]' order, `None` last).
pub const NAMES: [&str; 17] = ["Cross", "Circle", "Square", "Triangle", "L1", "L2", "R1", "R2", "L3", "R3", "Select", "Start", "Up", "Down", "Left", "Right", "None"];

/// The same places' labels on another maker's pad (by its USB vendor id),
/// when they differ from the PlayStation's: Microsoft's (Xbox) and
/// Nintendo's (a Switch Pro Controller: its B is the bottom face button).
pub fn labels(vendor: u16) -> Option<&'static [&'static str; ACTIONS]> {
    const XBOX: [&str; ACTIONS] = ["A", "B", "X", "Y", "LB", "LT", "RB", "RT", "LS", "RS", "View", "Menu", "Up", "Down", "Left", "Right"];
    const NINTENDO: [&str; ACTIONS] = ["B", "A", "Y", "X", "L", "ZL", "R", "ZR", "LS", "RS", "Minus", "Plus", "Up", "Down", "Left", "Right"];
    match vendor {
        0x045e => Some(&XBOX),
        0x057e => Some(&NINTENDO),
        _ => None,
    }
}

/// The option ([`OPTIONS`], by place) of pad table `table`'s action `action`.
pub fn option_of(table: usize, action: usize) -> usize {
    table * ACTIONS + action
}

/// Which table and action an option ([`OPTIONS`], by place) binds, if a button.
pub fn binding_of(option: usize) -> Option<(usize, usize)> {
    (option < PADS * ACTIONS).then_some((option / ACTIONS, option % ACTIONS))
}

/// What [`bind`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    pub table: usize,
    pub action: usize,
    pub button: usize,
    /// The action's button before (`None`: none).
    pub was: Option<usize>,
    /// The table's other actions that had `button`: they take `was`
    /// (swapped), or none when the action had none (cleared).
    pub others: Vec<usize>,
}

impl Bound {
    /// What it did, in words, for the overlay's status line.
    pub fn text(&self) -> String {
        let mut t = format!("Pad {}: {} on {}", self.table + 1, NAMES[self.action], NAMES[self.button]);
        for &o in &self.others {
            match self.was {
                Some(w) => t += &format!("; {} swapped onto {}", NAMES[o], NAMES[w]),
                None => t += &format!("; {} cleared (was {})", NAMES[o], NAMES[self.button]),
            }
        }
        t
    }
}

/// Binds `button` to pad table `table`'s action `action` in `options`.
/// The swap rule: any other action of the table on `button` takes the
/// action's old button, so no button is lost and none does two things;
/// when the action had none, they are cleared instead. Binding the button
/// it already has changes nothing.
pub fn bind(options: &mut Options, table: usize, action: usize, button: usize) -> Bound {
    let key = |a: usize| OPTIONS[option_of(table, a)].key;
    let now = |o: &Options, a: usize| {
        let b = o.get(Mod::InputRemap, key(a)) as usize;
        (b < ACTIONS).then_some(b)
    };
    let was = now(options, action);
    let mut others = Vec::new();
    if was != Some(button) {
        others = (0..ACTIONS).filter(|&a| a != action && now(options, a) == Some(button)).collect();
        for &a in &others {
            let _ = options.set(Mod::InputRemap, key(a), was.unwrap_or(ACTIONS) as f32);
        }
        let _ = options.set(Mod::InputRemap, key(action), button as f32);
    }
    Bound { table, action, button, was, others }
}

/// How long a capture waits for a press (s).
pub const CAPTURE_SECONDS: f32 = 5.0;
/// The buttons a capture treats apart: L3 and Select together open and
/// close the overlay; Start cancels.
const L3: usize = 8;
const SELECT: usize = 10;
const START: usize = 11;

/// The overlay's press-to-bind: waiting for the next button pressed on
/// table `table`'s pads, read raw (before the remap), for `action`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Capture {
    pub table: usize,
    pub action: usize,
    /// Seconds left before it gives up.
    pub left: f32,
    /// L3 or Select pressed alone: bound when let go, unless the other
    /// joins it (the overlay's opener, never bound).
    alone: Option<usize>,
}

/// How a capture ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Captured {
    Button(usize),
    /// Esc, Start, or the overlay's opener (L3 + Select).
    Cancelled,
    TimedOut,
}

impl Capture {
    pub fn new(table: usize, action: usize) -> Capture {
        Capture { table, action, left: CAPTURE_SECONDS, alone: None }
    }

    /// One frame: the buttons just pressed and those held on the table's
    /// pads ([`BUTTONS`]' places, in that order), whether a cancel key
    /// (Esc) was pressed, and the frame's time. Start cancels; L3 or Select
    /// alone waits to be let go (other presses meanwhile are ignored), and
    /// with the other is the opener (cancelled: the overlay closes on it as
    /// ever); any other button is bound at once.
    pub fn frame(&mut self, pressed: &[usize], held: &[usize], cancel: bool, dt: f32) -> Option<Captured> {
        if cancel || pressed.contains(&START) {
            return Some(Captured::Cancelled);
        }
        let opener = held.contains(&L3) && held.contains(&SELECT);
        if opener && (self.alone.is_some() || pressed.contains(&L3) || pressed.contains(&SELECT)) {
            return Some(Captured::Cancelled);
        }
        if let Some(b) = self.alone {
            if !held.contains(&b) {
                return Some(Captured::Button(b));
            }
        } else if let Some(&b) = pressed.iter().find(|&&b| b < ACTIONS && b != L3 && b != SELECT) {
            return Some(Captured::Button(b));
        } else if let Some(&b) = pressed.iter().find(|&&b| b == L3 || b == SELECT) {
            self.alone = Some(b);
        }
        self.left -= dt;
        (self.left <= 0.0).then_some(Captured::TimedOut)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The port's dead zone, as `ride.rs` has it.
    const PORT: f32 = 0.2;

    /// The port's radial dead zone (`ride.rs`, `dead_zone`).
    fn port(v: [f32; 2]) -> f32 {
        let r = (v[0] * v[0] + v[1] * v[1]).sqrt();
        if r < PORT { 0.0 } else { ((r - PORT) / (1.0 - PORT)).min(1.0) }
    }

    #[test]
    fn the_defaults_are_the_pad() {
        let r = Remap::of(&Options::default());
        assert_eq!(r, Remap::default());
        assert!(r.buttons_are_own() && r.sticks_are_own(PORT));
        let held = |b: usize| b == 0 || b == 13;
        let a = r.actions(0, held);
        assert!(a[0] && a[13] && a.iter().filter(|&&x| x).count() == 2);
        assert_eq!(r.actions(5, held), a);
        for v in [[0.1, 0.05], [0.5, -0.3], [1.0, 0.0], [-0.7, 0.7]] {
            assert_eq!(r.stick(v, PORT), v);
        }
        // Every option's default is its own button.
        for (k, o) in OPTIONS[..2 * ACTIONS].iter().enumerate() {
            assert_eq!(BUTTONS[o.default as usize], &o.key[5..], "{k}");
        }
    }

    #[test]
    fn each_row_describes_its_own_action() {
        let places: Vec<&str> = OPTIONS[..ACTIONS].iter().map(|o| o.about.rsplit_once('(').unwrap().1).collect();
        for (k, o) in OPTIONS[..2 * ACTIONS].iter().enumerate() {
            let (pad, button) = (k / ACTIONS + 1, BUTTONS[k % ACTIONS]);
            assert!(o.about.contains(&format!("game's {} on gamepad {pad},", &o.label[7..])), "{}", o.about);
            assert!(o.about.contains(&format!("({button}: ")), "{}", o.about);
            assert_eq!(o.about.rsplit_once('(').unwrap().1, places[k % ACTIONS]);
        }
        // No two actions share a place.
        let mut p = places.clone();
        p.sort();
        p.dedup();
        assert_eq!(p.len(), ACTIONS);
        assert!(OPTIONS[1].about.ends_with("(circle: the right face button)."));
    }

    #[test]
    fn a_table_moves_the_actions() {
        let mut o = Options::default();
        // Pad 1: jump (cross) on circle, boost (square) on R1, triangle unbound.
        o.set_named(Mod::InputRemap, "pad1_cross", "circle").unwrap();
        o.set_named(Mod::InputRemap, "pad1_square", "r1").unwrap();
        o.set_named(Mod::InputRemap, "pad1_triangle", "none").unwrap();
        let r = Remap::of(&o);
        assert!(!r.buttons_are_own());
        assert_eq!((r.source(0, 0), r.source(0, 2), r.source(0, 3), r.source(0, 1)), (Some(1), Some(6), None, Some(1)));
        // Circle held: both cross and circle; triangle held: nothing.
        let a = r.actions(0, |b| b == 1 || b == 3);
        assert_eq!(a.iter().enumerate().filter(|(_, x)| **x).map(|(k, _)| k).collect::<Vec<_>>(), [0, 1]);
        // R1 is square's and R1's.
        let a = r.actions(0, |b| b == 6);
        assert!(a[2] && a[6] && !a[0]);
        // Pad 2 and beyond keep their own.
        assert_eq!(r.actions(1, |b| b == 3), r.actions(7, |b| b == 3));
        assert!(r.actions(1, |b| b == 3)[3]);
        // In the file: by name, and back to the default as if never set.
        assert_eq!(OPTIONS[0].text(o.get(Mod::InputRemap, "pad1_cross")), "circle");
        for k in ["pad1_cross", "pad1_square", "pad1_triangle"] {
            let d = Mod::InputRemap.option(k).unwrap().default;
            o.set(Mod::InputRemap, k, d).unwrap();
        }
        assert!(o.is_default());
    }

    #[test]
    fn the_sticks_take_the_dead_zone_and_curve() {
        let r = Remap { dead_zone: 0.1, curve: 2.0, ..Remap::default() };
        // Within the dead zone: nothing.
        assert_eq!(r.stick([0.07, 0.07], PORT), [0.0, 0.0]);
        // Past it, the riding reads ((r − 0.1) / 0.9)², the direction kept.
        for (x, y) in [(0.3_f32, 0.0_f32), (0.0, -0.55), (0.4, 0.4), (1.0, 0.0), (0.8, 0.8)] {
            let s = r.stick([x, y], PORT);
            let len: f32 = (x * x + y * y).sqrt();
            let want = ((len - 0.1) / 0.9).min(1.0).powi(2);
            assert!((port(s) - want).abs() < 1e-5, "{x} {y}: {} {want}", port(s));
            assert!((s[0] * y - s[1] * x).abs() < 1e-6);
        }
        // Linear with no dead zone: the riding reads the stick's travel.
        let r = Remap { dead_zone: 0.0, curve: 1.0, ..Remap::default() };
        assert!((port(r.stick([0.05, 0.0], PORT)) - 0.05).abs() < 1e-6);
        // A larger dead zone than the port's.
        let r = Remap { dead_zone: 0.4, curve: 1.0, ..Remap::default() };
        assert_eq!(port(r.stick([0.35, 0.0], PORT)), 0.0);
        assert!((port(r.stick([0.7, 0.0], PORT)) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_capture_binds_the_next_press() {
        let mut c = Capture::new(0, 0);
        assert_eq!(c.frame(&[], &[], false, 0.1), None);
        assert_eq!(c.frame(&[1], &[1], false, 0.1), Some(Captured::Button(1)));
        // Several at once: the first in the pad's order.
        assert_eq!(Capture::new(0, 0).frame(&[2, 6], &[2, 6], false, 0.0), Some(Captured::Button(2)));
        // A button held from before (the Cross that started it) isn't a press.
        assert_eq!(Capture::new(0, 0).frame(&[], &[0], false, 0.0), None);
    }

    #[test]
    fn a_capture_cancels_and_times_out() {
        assert_eq!(Capture::new(0, 3).frame(&[], &[], true, 0.0), Some(Captured::Cancelled));
        assert_eq!(Capture::new(0, 3).frame(&[START], &[START], false, 0.0), Some(Captured::Cancelled));
        // Start with another button the same frame: still a cancel.
        assert_eq!(Capture::new(0, 3).frame(&[0, START], &[0, START], false, 0.0), Some(Captured::Cancelled));
        let mut c = Capture::new(1, 3);
        let mut t = 0.0;
        let end = loop {
            t += 1.0 / 60.0;
            if let Some(e) = c.frame(&[], &[], false, 1.0 / 60.0) {
                break e;
            }
        };
        assert_eq!(end, Captured::TimedOut);
        assert!((t - CAPTURE_SECONDS).abs() < 0.05, "{t}");
    }

    #[test]
    fn the_opener_is_never_captured() {
        // L3 then Select: the opener, not a binding.
        let mut c = Capture::new(0, 0);
        assert_eq!(c.frame(&[L3], &[L3], false, 0.0), None);
        assert_eq!(c.frame(&[SELECT], &[L3, SELECT], false, 0.0), Some(Captured::Cancelled));
        // Both the same frame.
        assert_eq!(Capture::new(0, 0).frame(&[L3, SELECT], &[L3, SELECT], false, 0.0), Some(Captured::Cancelled));
        // Select alone, let go: bound then; other presses meanwhile wait.
        let mut c = Capture::new(0, 0);
        assert_eq!(c.frame(&[SELECT], &[SELECT], false, 0.0), None);
        assert_eq!(c.frame(&[0], &[0, SELECT], false, 0.0), None);
        assert_eq!(c.frame(&[], &[0], false, 0.0), Some(Captured::Button(SELECT)));
        // L3 alone the same.
        let mut c = Capture::new(0, 0);
        assert_eq!(c.frame(&[L3], &[L3], false, 0.0), None);
        assert_eq!(c.frame(&[], &[], false, 0.0), Some(Captured::Button(L3)));
    }

    #[test]
    fn binding_swaps_or_clears() {
        let mut o = Options::default();
        // Cross onto circle: circle takes cross.
        let b = bind(&mut o, 0, 0, 1);
        assert_eq!((b.was, b.others.clone()), (Some(0), vec![1]));
        let r = Remap::of(&o);
        assert_eq!((r.source(0, 0), r.source(0, 1)), (Some(1), Some(0)));
        assert_eq!(b.text(), "Pad 1: Cross on Circle; Circle swapped onto Cross");
        // Pad 2 untouched.
        assert_eq!(r.pads[1], Remap::default().pads[1]);
        // The same button again: nothing.
        let before = o.clone();
        assert!(bind(&mut o, 0, 0, 1).others.is_empty());
        assert_eq!(o, before);
        // An unbound action takes R1: R1's own action is cleared.
        o.set_named(Mod::InputRemap, "pad2_square", "none").unwrap();
        let b = bind(&mut o, 1, 2, 6);
        assert_eq!((b.was, b.others.clone()), (None, vec![6]));
        let r = Remap::of(&o);
        assert_eq!((r.source(1, 2), r.source(1, 6)), (Some(6), None));
        assert_eq!(b.text(), "Pad 2: Square on R1; R1 cleared (was R1)");
        // Two actions sharing the button both take the old one.
        let mut o = Options::default();
        o.set_named(Mod::InputRemap, "pad1_triangle", "circle").unwrap();
        let b = bind(&mut o, 0, 0, 1);
        assert_eq!(b.others, vec![1, 3]);
        let r = Remap::of(&o);
        assert_eq!((r.source(0, 0), r.source(0, 1), r.source(0, 3)), (Some(1), Some(0), Some(0)));
        // Back to the pad's own: the defaults.
        bind(&mut o, 0, 1, 1);
        bind(&mut o, 0, 3, 3);
        assert!(o.is_default(), "{o:?}");
        assert_eq!((option_of(1, 2), binding_of(18), binding_of(32)), (18, Some((1, 2)), None));
        assert_eq!(labels(0x057e).map(|l| l[0]), Some("B"));
    }
}
