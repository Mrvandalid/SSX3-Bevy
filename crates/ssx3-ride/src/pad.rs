//! The game's input (`docs/code/system.md`, *The input maps*): each tick a
//! pad gives 24 values (`ps2pad_read`: the buttons, pressure or 0/1, and
//! each stick's two directions), the button states follow them
//! (`inputpad_update`, `0x320D60`: debounced edges and a repeat), and the
//! riding code asks the input map (`data/config/input.map`) for an action
//! by index, which runs that action's expression on the button states
//! (`inputvm_run`, `0x324F18`). This module evaluates the map's expressions
//! as the machine does, on a tree rather than compiled code.

use std::collections::HashMap;

use crate::board::Input;
use crate::trick::{L1, L2, R1, R2, TrickInput};

/// The values a pad gives (`ps2pad_read`).
pub const VALUES: usize = 24;

/// A stick axis's two values (`ps2pad_read`, `docs/code/system.md`, *The
/// sticks*): the axis byte `v` (0–255, 128 centred, small toward left or
/// up) gives (79 − v) × 255 / 79 and (v − 176) × 255 / 79, integer
/// division, each at least 0, then × 1/255: the dead zone 80–175 built in.
/// `toward_small` is the direction of the small bytes (left, up), from −1
/// to 1; the axis's byte is taken as the nearest of the 256.
pub fn stick_axis(toward_small: f32) -> (f32, f32) {
    let v = ((1.0 - toward_small.clamp(-1.0, 1.0)) * 127.5).round() as i32;
    let small = ((79 - v) * 255 / 79).max(0);
    let large = ((v - 176) * 255 / 79).max(0);
    (small as f32 * (1.0 / 255.0), large as f32 * (1.0 / 255.0))
}

/// One button's state (`InputPad`, 28 bytes): its value, this tick's
/// pressed and released edges, held, this tick's repeat, the repeat counter
/// and the debounce counter.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Button {
    pub value: f32,
    pub pressed: bool,
    pub released: bool,
    pub held: bool,
    pub repeat: bool,
    repeat_count: u32,
    debounce: u32,
}

/// The button states of one pad.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Buttons {
    pub buttons: Vec<Button>,
}

impl Buttons {
    /// States long settled, these buttons held (a trace's start: the edges
    /// past their debounce).
    pub fn settled(held: &[bool]) -> Self {
        Buttons { buttons: held.iter().map(|&h| Button { held: h, debounce: 3, ..Button::default() }).collect() }
    }

    /// A tick's sample (`inputpad_update`): new records start cleared; each
    /// value is stored; for 3 ticks after an edge none is seen, after that
    /// a change of (value > 0) against held is an edge (held takes it, and
    /// pressed or released is set for this tick); held, the repeat fires on
    /// the first tick, 24 ticks later, then every 12.
    pub fn update(&mut self, values: &[f32]) {
        self.buttons.resize(values.len(), Button::default());
        for (b, &v) in self.buttons.iter_mut().zip(values) {
            b.value = v;
            if b.debounce < 3 {
                (b.pressed, b.released) = (false, false);
                b.debounce += 1;
            } else {
                let on = v > 0.0;
                if on == b.held {
                    (b.pressed, b.released) = (false, false);
                } else {
                    b.held = on;
                    (b.pressed, b.released) = (on, !on);
                    b.debounce = 0;
                }
            }
            if !b.held {
                (b.repeat, b.repeat_count) = (false, 0);
            } else if b.repeat_count == 0 {
                (b.repeat, b.repeat_count) = (true, 24);
            } else {
                b.repeat_count -= 1;
                if b.repeat_count < 1 {
                    (b.repeat, b.repeat_count) = (true, 12);
                } else {
                    b.repeat = false;
                }
            }
        }
    }

    /// A button's state by modifier (beyond the sample's count, 0).
    fn read(&self, button: usize, m: Modifier) -> f32 {
        let Some(b) = self.buttons.get(button) else { return 0.0 };
        let flag = |f: bool| if f { 1.0 } else { 0.0 };
        match m {
            Modifier::Value => b.value,
            Modifier::Held => flag(b.held),
            Modifier::Pressed => flag(b.pressed),
            Modifier::Released => flag(b.released),
            Modifier::Repeat => flag(b.repeat),
        }
    }
}

/// What a button reference reads (`inputvm_operand`: 96 + 6 × button +
/// the modifier; with none, the frame's default, the value).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modifier {
    Value,
    Held,
    Pressed,
    Released,
    Repeat,
}

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Num(f32),
    /// A button, and its modifier if one was written.
    Button(usize, Option<Modifier>),
    Unary(char, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

impl Expr {
    /// A reference inlined with a modifier: it replaces the default of
    /// every button inside that has none.
    fn with_modifier(&self, m: Modifier) -> Expr {
        match self {
            Expr::Button(b, None) => Expr::Button(*b, Some(m)),
            Expr::Unary(op, a) => Expr::Unary(*op, Box::new(a.with_modifier(m))),
            Expr::Binary(op, a, b) => Expr::Binary(op, Box::new(a.with_modifier(m)), Box::new(b.with_modifier(m))),
            Expr::If(c, a, b) => Expr::If(Box::new(c.with_modifier(m)), Box::new(a.with_modifier(m)), Box::new(b.with_modifier(m))),
            Expr::Call(f, args) => Expr::Call(f.clone(), args.iter().map(|a| a.with_modifier(m)).collect()),
            e => e.clone(),
        }
    }

    /// The machine's arithmetic: comparisons and logic give 1 or 0, both
    /// sides of `||` and `&&` always evaluated; only `?:` skips.
    fn eval(&self, b: &Buttons) -> f32 {
        let flag = |f: bool| if f { 1.0 } else { 0.0 };
        match self {
            Expr::Num(v) => *v,
            Expr::Button(k, m) => b.read(*k, m.unwrap_or(Modifier::Value)),
            Expr::Unary(op, a) => {
                let a = a.eval(b);
                match op {
                    '-' => -a,
                    '!' => flag(a == 0.0),
                    _ => a,
                }
            }
            Expr::Binary(op, x, y) => {
                let (x, y) = (x.eval(b), y.eval(b));
                match *op {
                    "||" => flag(x != 0.0 || y != 0.0),
                    "&&" => flag(x != 0.0 && y != 0.0),
                    ">" => flag(x > y),
                    ">=" => flag(x >= y),
                    "<" => flag(x < y),
                    "<=" => flag(x <= y),
                    "==" => flag(x == y),
                    "!=" => flag(x != y),
                    "+" => x + y,
                    "-" => x - y,
                    "*" => x * y,
                    _ => x / y,
                }
            }
            Expr::If(c, x, y) => {
                if c.eval(b) != 0.0 {
                    x.eval(b)
                } else {
                    y.eval(b)
                }
            }
            Expr::Call(f, args) => {
                let a: Vec<f32> = args.iter().map(|e| e.eval(b)).collect();
                let (x, y) = (a.first().copied().unwrap_or(0.0), a.get(1).copied().unwrap_or(0.0));
                match f.as_str() {
                    "max" => x.max(y),
                    "min" => x.min(y),
                    "pow" => (x.ln() * y).exp(),
                    "atan2" => atan2(x, y),
                    "atan" => x.atan(),
                    "sin" => x.sin(),
                    "cos" => x.cos(),
                    "exp" => x.exp(),
                    "log" => x.ln(),
                    "floor" => x.floor(),
                    "ceil" => x.ceil(),
                    "abs" => x.abs(),
                    "sqrt" => x.sqrt(),
                    "minradian" => x - (x / std::f32::consts::TAU).round() * std::f32::consts::TAU,
                    _ => 0.0,
                }
            }
        }
    }
}

/// The machine's atan2 (op 19): ±π/2 when B is 0, 0 when both are;
/// atan(A / B), ± π when B < 0.
fn atan2(a: f32, b: f32) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    if b == 0.0 {
        return if a == 0.0 { 0.0 } else { FRAC_PI_2.copysign(a) };
    }
    let t = (a / b).atan();
    if b < 0.0 { if a >= 0.0 { t + PI } else { t - PI } } else { t }
}

/// The actions the riding code asks for, by index (`input_map_names`,
/// `0x226BA8`).
pub mod action {
    pub const CRUISE_TURN: usize = 0;
    pub const CRUISE_CROUCH: usize = 1;
    pub const CRUISE_BRAKE: usize = 2;
    pub const BOARD_PRESS: usize = 3;
    pub const BOARD_PIVOT: usize = 4;
    pub const ATTACK_LEFT: usize = 5;
    pub const ATTACK_RIGHT: usize = 6;
    pub const PREWIND_TURN: usize = 7;
    pub const AIR_ADJ_ROT_FB: usize = 10;
    pub const AIR_ADJ_ROT_LR: usize = 11;
    pub const SPIN: usize = 14;
    pub const FLIP: usize = 15;
    pub const WIPEOUT_RECOVER: usize = 16;
    pub const JUMP_HELD: usize = 18;
    pub const OLLIE_HELD: usize = 22;
    pub const BOOST_HELD: usize = 20;
    pub const TWEAK: usize = 21;
    pub const HANDPLANT: usize = 25;
    pub const RESET_PATH: usize = 46;
}

/// The 47 riding actions' names in index order (0–46).
const NAMES: [&str; 47] = [
    "CruiseTurn", "CruiseCrouch", "CruiseBrake", "BoardPress", "BoardPivot", "AttackLeft", "AttackRight", "PrewindTurn", "PrewindSpin", "PrewindFlip", "AirAdjRotFB", "AirAdjRotLR", "LateSpin", "RailSpin", "Spin", "Flip", "WipeoutRecover", "JumpPressed", "JumpHeld",
    "BoostPressed", "BoostHeld", "Tweak", "OllieHeld", "RailBalance", "HandplantBalance", "Handplant", "GateAnticipate", "UberGrind1", "UberGrind2", "UberGrind3", "UberGrind4", "Trick1", "Trick2", "Trick3", "Trick4", "Trick5", "Trick6", "Trick7", "Trick8", "Trick9", "Trick10",
    "Trick11", "Trick12", "Trick13", "Trick14", "Trick15", "ResetPath",
];

/// A compiled input map: the riding actions' expressions.
#[derive(Debug, Clone)]
pub struct InputMap {
    actions: Vec<Option<Expr>>,
}

impl InputMap {
    /// From the map file's text (`input_map_names`: statements `name =
    /// expression ;`, names without case; a statement with an error is
    /// dropped).
    pub fn parse(text: &str) -> Self {
        let tokens = lex(text);
        let mut names: HashMap<String, Expr> = HashMap::new();
        let mut i = 0;
        while i < tokens.len() {
            let end = tokens[i..].iter().position(|t| *t == Tok::Op(";")).map_or(tokens.len(), |k| i + k);
            if let [Tok::Ident(name), Tok::Op("="), rest @ ..] = &tokens[i..end] {
                // A name may not be a button's, a parameter's or one defined.
                let lower = name.to_ascii_lowercase();
                let taken = names.contains_key(&lower) || lower.strip_prefix("button").is_some_and(|n| n.parse::<usize>().is_ok());
                let mut p = Parser { t: rest, i: 0, names: &names };
                if !taken
                    && let Some(e) = p.ternary()
                    && p.i == rest.len()
                {
                    names.insert(lower, e);
                }
            }
            i = end + 1;
        }
        let actions = NAMES.iter().map(|n| names.get(&n.to_ascii_lowercase()).cloned()).collect();
        InputMap { actions }
    }

    /// An action's value (`input_value`, `0x3206B8`); 0 for one missing.
    pub fn value(&self, action: usize, b: &Buttons) -> f32 {
        self.actions.get(action).and_then(|e| e.as_ref()).map_or(0.0, |e| e.eval(b))
    }

    /// The port's controls from the actions (its riding code asks them
    /// through these fields rather than by action).
    pub fn controls(&self, b: &Buttons) -> (Input, TrickInput) {
        use action::*;
        let on = |a: usize| self.value(a, b) != 0.0;
        let input = Input {
            steer: self.value(CRUISE_TURN, b),
            tuck: self.value(CRUISE_CROUCH, b),
            brake: self.value(CRUISE_BRAKE, b),
            jump: on(JUMP_HELD),
            boost: on(BOOST_HELD),
            recover: on(WIPEOUT_RECOVER),
            plant: on(HANDPLANT),
            charge_turn: Some(self.value(PREWIND_TURN, b)),
        };
        let held = |k: usize| b.buttons.get(k).is_some_and(|x| x.held);
        let grabs = [(12, L1), (14, L2), (13, R1), (15, R2)].iter().filter(|(k, _)| held(*k)).fold(0, |g, (_, bit)| g | bit);
        let tricks = TrickInput {
            spin: self.value(SPIN, b),
            flip: self.value(FLIP, b),
            adjust: [self.value(AIR_ADJ_ROT_LR, b), self.value(AIR_ADJ_ROT_FB, b)],
            grabs,
            tweak: on(TWEAK),
            press: [self.value(BOARD_PIVOT, b), self.value(BOARD_PRESS, b)],
            ollie: on(OLLIE_HELD),
            air_press: crate::air::press_field(self.value(BOARD_PRESS, b)),
            attack: Some([on(ATTACK_LEFT), on(ATTACK_RIGHT)]),
        };
        (input, tricks)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Num(f32),
    Op(&'static str),
}

/// The tokens, comments stripped (`preproc_file`, `inputlex_next`).
fn lex(text: &str) -> Vec<Tok> {
    const OPS: [&str; 19] = ["||", "&&", ">=", "<=", "==", "!=", "=", ";", "(", ")", ",", "?", ":", ">", "<", "+", "-", "*", "/"];
    let mut out = Vec::new();
    let c: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            let s = i;
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(c[s..i].iter().collect()));
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let s = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') {
                i += 1;
                if i < c.len() && (c[i] == '+' || c[i] == '-') {
                    i += 1;
                }
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let v: String = c[s..i].iter().collect();
            if i < c.len() && (c[i] == 'f' || c[i] == 'F') {
                i += 1;
            }
            out.push(Tok::Num(v.parse().unwrap_or(0.0)));
        } else if ch == '.' {
            out.push(Tok::Op("."));
            i += 1;
        } else if ch == '!' && c.get(i + 1) != Some(&'=') {
            out.push(Tok::Op("!"));
            i += 1;
        } else if let Some(op) = OPS.iter().find(|op| c[i..].starts_with(&op.chars().collect::<Vec<_>>())) {
            out.push(Tok::Op(op));
            i += op.len();
        } else {
            i += 1;
        }
    }
    out
}

struct Parser<'a> {
    t: &'a [Tok],
    i: usize,
    names: &'a HashMap<String, Expr>,
}

impl Parser<'_> {
    fn next(&mut self) -> Option<Tok> {
        let t = self.t.get(self.i).cloned();
        self.i += 1;
        t
    }

    fn peek_op(&self, op: &str) -> bool {
        matches!(self.t.get(self.i), Some(Tok::Op(o)) if *o == op)
    }

    /// `a ? b : c`, right to left, the lowest.
    fn ternary(&mut self) -> Option<Expr> {
        let c = self.binary(0)?;
        if self.peek_op("?") {
            self.i += 1;
            let a = self.ternary()?;
            if !self.peek_op(":") {
                return None;
            }
            self.i += 1;
            let b = self.ternary()?;
            return Some(Expr::If(Box::new(c), Box::new(a), Box::new(b)));
        }
        Some(c)
    }

    /// The binary levels, lowest first: `||`, `&&`, comparisons, `+ −`, `* /`.
    fn binary(&mut self, level: usize) -> Option<Expr> {
        const LEVELS: [&[&str]; 5] = [&["||"], &["&&"], &[">=", "<=", "==", "!=", ">", "<"], &["+", "-"], &["*", "/"]];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut a = self.binary(level + 1)?;
        while let Some(Tok::Op(op)) = self.t.get(self.i) {
            let Some(&op) = LEVELS[level].iter().find(|o| *o == op) else { break };
            self.i += 1;
            let b = self.binary(level + 1)?;
            a = Expr::Binary(op, Box::new(a), Box::new(b));
        }
        Some(a)
    }

    fn unary(&mut self) -> Option<Expr> {
        for (op, c) in [("-", '-'), ("!", '!'), ("+", '+')] {
            if self.peek_op(op) {
                self.i += 1;
                return Some(Expr::Unary(c, Box::new(self.unary()?)));
            }
        }
        self.primary()
    }

    fn modifier(&mut self) -> Option<Option<Modifier>> {
        if !self.peek_op(".") {
            return Some(None);
        }
        self.i += 1;
        let Some(Tok::Ident(m)) = self.next() else { return None };
        Some(Some(match m.to_ascii_lowercase().as_str() {
            "value" => Modifier::Value,
            "held" => Modifier::Held,
            "pressed" => Modifier::Pressed,
            "released" => Modifier::Released,
            "repeat" => Modifier::Repeat,
            _ => return None,
        }))
    }

    fn primary(&mut self) -> Option<Expr> {
        match self.next()? {
            Tok::Num(v) => Some(Expr::Num(v)),
            Tok::Op("(") => {
                let e = self.ternary()?;
                (self.next()? == Tok::Op(")")).then_some(e)
            }
            Tok::Ident(name) => {
                let lower = name.to_ascii_lowercase();
                if self.peek_op("(") {
                    self.i += 1;
                    let mut args = vec![self.ternary()?];
                    while self.peek_op(",") {
                        self.i += 1;
                        args.push(self.ternary()?);
                    }
                    if self.next()? != Tok::Op(")") {
                        return None;
                    }
                    return Some(Expr::Call(lower, args));
                }
                let m = self.modifier()?;
                if let Some(k) = lower.strip_prefix("button").and_then(|n| n.parse::<usize>().ok()) {
                    return Some(Expr::Button(k, m));
                }
                // A parameter (`padtype`, `arg0`–`arg7`, `config0`–`config22`):
                // never set by any caller, 0.
                if lower == "padtype" || lower.starts_with("arg") || lower.starts_with("config") {
                    return Some(Expr::Num(0.0));
                }
                let e = self.names.get(&lower)?;
                Some(match m {
                    Some(m) => e.with_modifier(m),
                    None => e.clone(),
                })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "Cross = Button10; Square = Button11; DPadU = Button6; LStickU = Button22;\n\
        // a comment\n\
        Turn = Button4 - Button5;\n\
        CruiseCrouch = MAX(DPadU, LStickU);\n\
        JumpHeld = Cross;\n\
        JumpPressed = Cross.pressed;\n\
        Tweak = Square.held && !Cross.held;\n\
        BoostHeld = Square.repeat ? 2 : -1;\n";

    #[test]
    fn edges_are_debounced_and_held_lags() {
        let mut b = Buttons::default();
        let cross = |v: f32, b: &mut Buttons| {
            let mut s = [0.0; VALUES];
            s[10] = v;
            b.update(&s);
            b.buttons[10]
        };
        // The first three ticks see no edges.
        for _ in 0..3 {
            assert!(!cross(1.0, &mut b).pressed);
        }
        let x = cross(1.0, &mut b);
        assert!(x.pressed && x.held);
        // Released at once: not seen for 3 ticks.
        for _ in 0..3 {
            let x = cross(0.0, &mut b);
            assert!(!x.released && x.held);
        }
        let x = cross(0.0, &mut b);
        assert!(x.released && !x.held);
    }

    #[test]
    fn the_map_evaluates_as_the_machine_does() {
        let map = InputMap::parse(MAP);
        let mut b = Buttons::default();
        let mut s = [0.0; VALUES];
        (s[6], s[22], s[10], s[11]) = (0.3, 0.8, 1.0, 1.0);
        for _ in 0..4 {
            b.update(&s);
        }
        assert_eq!(map.value(action::CRUISE_CROUCH, &b), 0.8);
        assert_eq!(map.value(action::JUMP_HELD, &b), 1.0);
        assert_eq!(map.value(17, &b), 1.0, "pressed on the fourth tick");
        assert_eq!(map.value(action::TWEAK, &b), 0.0);
        // The repeat fired on the first held tick, not again for 24.
        assert_eq!(map.value(action::BOOST_HELD, &b), 2.0);
        b.update(&s);
        assert_eq!(map.value(action::BOOST_HELD, &b), -1.0);
        assert_eq!(map.value(17, &b), 0.0);
    }

    #[test]
    fn the_retail_map_parses() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted/DATA/CONFIG/INPUT.MAP");
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let map = InputMap::parse(&text);
        assert!(map.actions.iter().all(Option::is_some), "{:?}", NAMES.iter().zip(&map.actions).filter(|(_, a)| a.is_none()).map(|(n, _)| n).collect::<Vec<_>>());
        let mut b = Buttons::default();
        let mut s = [0.0; VALUES];
        (s[21], s[12]) = (0.5, 1.0); // the left stick right, L1
        for _ in 0..4 {
            b.update(&s);
        }
        let (input, tricks) = map.controls(&b);
        assert_eq!(input.steer, 0.5);
        assert_eq!(tricks.grabs, L1);
        assert_eq!(map.value(31, &b), 1.0, "Trick1: L1 alone");
    }
}
