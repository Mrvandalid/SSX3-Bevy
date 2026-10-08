//! The in-race overlays (`cOVStateOverlay`, `docs/code/ui.md`, *The
//! overlays*) on the UI engine's stack (`uistack_step`, `0x39E800`): the
//! pause menu (`31paus_freeride`; menu 5, a race outside World Circuit),
//! the yes/no dialogs it opens (`87yndialog`), and the resident behind
//! them that draws the PDA (`PDATemplate` and `bganim1`, `0x20D158`).
//!
//! The game pauses while the menu is up (the game-state word's kind 2) and
//! the HUD hides (its hide count, `ov_enter_hide_hud` and `ov_exit`). What
//! the menu asks of the race (restart, leave) comes back as [`Request`]s.

use crate::ui::{self, Ctx, Owner, Screen, StateEvent, flag};
use ssx3_formats::lui::name_hash;

/// The pause menu's options (the label table `0x4417C0`, by id): 1
/// Return, 2 Restart Event, 3 Options, 4 Audio, 5 Quit to Main, 6 Give Up,
/// 7 Restart Challenge, 8 Quit Challenge, 9 Quit Competition, 10 Session,
/// 11 Transport, 12 Messages, 13 Quit to Main.
const LABELS: [&str; 14] = [
    "Debug",
    "kT_OVRCMNReturn",
    "kT_OVRCMNRestartEvent",
    "kT_BTNOptions",
    "kT_TITLEAudio",
    "kT_OVRCMNQuitToMain",
    "kT_CMNGiveUp",
    "kT_OVRCMNRestartChal",
    "kT_OVRCMNQuitChal",
    "kT_OVRCMNQuitComp",
    "kT_MAPSession",
    "kT_TITLETransport",
    "kT_TITLEMessages",
    "kT_OVRCMNQuitToMain",
];
/// Their help lines (14 entries on, `0x4417F8`).
const HELP: [&str; 14] = [
    "Debug",
    "kT_OVRHELPGetBoarding",
    "kT_OVRHELPRestartComp",
    "kT_OVRHELPOptions",
    "kT_OVRHELPChangeMusic",
    "kT_MAPHELPQuitGame",
    "kT_CMNGiveUp",
    "kT_OVRHELPRestartChal",
    "kT_OVRHELPQuitChal",
    "kT_OVRHELPQuitComp",
    "kT_OVRHELPMAP",
    "kT_MAPHELPTransport",
    "kT_OVRHELPMessages",
    "kT_CMNQuitToOnline",
];
/// Their icons (`0x441830`).
const ICONS: [&str; 14] = ["transporticon", "conticon", "rstarticon", "opticon", "radioicon", "hexicon", "hexicon", "rstarticon", "hexicon", "hexicon", "sessionicon", "mapicon", "messicon", "hexicon"];
/// Each menu's options (`ov_pause1_setup` … `ov_pause6_setup`): 5 is a race
/// outside World Circuit (`0x477DE8`).
const MENU5: [u32; 5] = [1, 2, 4, 3, 5];

/// The items' colours (`0x4C84E8`…, set by the module's static constructor
/// `0x212830`), A, R, G, B: selected (enabled, disabled), not selected
/// (enabled, disabled).
const SELECTED: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const SELECTED_OFF: [f32; 4] = [1.0, 0.65, 0.65, 0.65];
const NORMAL: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
const NORMAL_OFF: [f32; 4] = [1.0, 0.3, 0.3, 0.3];

/// What the overlays ask of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// The race starts again where it is (`0x230298`).
    Restart,
    /// The race is left for the front end (`race_leave`).
    Leave,
}

#[derive(Debug, Clone)]
struct Pause {
    /// `+0x9C`, `+0xBC`: its options.
    options: Vec<u32>,
    /// `+0xD8`: each option id allowed.
    allowed: [bool; 14],
    /// `+0xD0`: leaving (an option chosen).
    leaving: bool,
    /// `+0xD4`: the transition in still to place the icons.
    fresh: bool,
    /// `+0xC4`: the highlight thread playing (a thread index of the last screen).
    highlight: Option<u32>,
}

#[derive(Debug, Clone)]
struct YesNo {
    /// `+0x9C`: 0 restart, 1 quit, 2 restart the challenge, 3 quit it, 4
    /// quit the competition, 5 give up, 6 save before quitting.
    kind: u32,
}

#[derive(Debug, Clone)]
enum Kind {
    Pause(Pause),
    YesNo(YesNo),
    /// The PDA behind the menus (`0x20D158`, a resident).
    Pda,
}

/// A state on the stack (`uistate_new`).
#[derive(Debug, Clone)]
struct State {
    /// `+0x98`: the overlay's id (5 the pause menu, 0x17 restart, 0x18 quit).
    id: u32,
    kind: Kind,
    /// Bits 8–13 of `+0x1C`: 1 waiting, 2 setup, 4 entering, 3 start, 5
    /// running, 6 leaving, 7 closing, 8 closed.
    phase: u8,
    /// Bit 4: entering again; bit 5 active; bit 3 drawn; bit 7 destroyed
    /// when closed.
    again: bool,
    active: bool,
    drawn: bool,
    destroy: bool,
    /// `+0x24`: its screens, in the order loaded.
    screens: Vec<Screen>,
}

/// The overlays' stack and what they keep between states.
#[derive(Debug, Clone, Default)]
pub struct Overlays {
    /// The stack, its top first (`UIEngine+0x18`).
    stack: Vec<State>,
    /// The residents (`+0x34`): the PDA.
    residents: Vec<State>,
    /// The HUD's hide count (`+0x3D8`), which the overlays raise while open.
    pub hide: u32,
    /// The game-state history (gp−0x69C, `0x5360E8`): kind 2 paused.
    pub game_states: Vec<u8>,
    /// gp−0xC88: the pause menu's item last chosen.
    remembered: u8,
    /// gp−0x9E8: a restart asked from the pause menu.
    from_pause: bool,
    /// What the overlays asked of the game since last taken.
    pub requests: Vec<Request>,
    /// The UI sounds played (`OVUISound`), since last taken.
    pub sounds: Vec<u32>,
    /// A frame count for the PDA's thermometer (the game object's `+0x1C`).
    pub ticks: u32,
    /// The stack operations a state's handlers asked for while it ran.
    ops: Vec<Op>,
}

#[derive(Debug, Clone, Copy)]
enum Op {
    CloseTop,
    Open(u32),
}

impl Overlays {
    /// The game paused: a pause menu or dialog has the game-state kind 2
    /// pushed.
    pub fn paused(&self) -> bool {
        self.game_states.last().is_some_and(|&k| k != 0)
    }

    /// `ov_can_pause` (`0x20CC30`): no pause menu up, and no state on top.
    pub fn can_pause(&self) -> bool {
        !self.stack.iter().any(|s| s.id <= 6 && s.phase != 8) && self.stack.iter().all(|s| !s.active)
    }

    /// The GameModule's pause (`0x230A24`): the menu for the event
    /// (`ov_open_pause`, `0x20CA58`; 5 here), the game-state kind 2 pushed.
    pub fn pause(&mut self) {
        self.open(5);
        self.game_states.push(2);
    }

    /// `ov_open` (`0x20AB98`): the overlay of an id made (phase 1) and
    /// pushed (`uistack_push`, `0x39EE70`): with nothing active it starts
    /// (phase 2); else a running top closes (phase 7, kept) and this waits.
    fn open(&mut self, id: u32) {
        let kind = match id {
            5 => Kind::Pause(Pause { options: MENU5.to_vec(), allowed: [true; 14], leaving: false, fresh: true, highlight: None }),
            0x17 => Kind::YesNo(YesNo { kind: 0 }),
            0x18 => Kind::YesNo(YesNo { kind: 1 }),
            _ => return,
        };
        let mut s = State { id, kind, phase: 1, again: false, active: false, drawn: false, destroy: false, screens: Vec::new() };
        match self.stack.iter_mut().find(|s| s.active) {
            None => {
                s.phase = 2;
                s.active = true;
            }
            Some(top) => {
                if top.phase == 5 {
                    top.phase = 7;
                }
            }
        }
        self.stack.insert(0, s);
    }

    /// `ui_engine_tick`'s stack part (`uistack_tick`, `0x39EC50`): the
    /// stack stepped (again when a state closed and none set up), then the
    /// residents' updates and screens.
    pub fn tick(&mut self, ctx: &Ctx, input: &ui::Input) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.step(ctx, input) {
            self.step(ctx, input);
        }
        for i in 0..self.residents.len() {
            let mut r = self.residents.remove(i);
            self.tick_screens(ctx, &mut r);
            self.residents.insert(i, r);
        }
    }

    /// `uistack_step` (`0x39E800`) over the active states, top first.
    fn step(&mut self, ctx: &Ctx, input: &ui::Input) -> bool {
        let (mut set_up, mut closed) = (false, false);
        let mut i = 0;
        while i < self.stack.len() {
            if !self.stack[i].active {
                i += 1;
                continue;
            }
            let mut s = self.stack.remove(i);
            match s.phase {
                2 => {
                    set_up = true;
                    self.setup(ctx, &mut s);
                    s.phase = 4;
                    self.tick_screens(ctx, &mut s);
                    s.drawn = true;
                    if self.transition_in(ctx, &mut s) {
                        s.phase = 3;
                    }
                    s.again = false;
                    self.tick_screens(ctx, &mut s);
                }
                3 => {
                    if s.again {
                        self.transition_in(ctx, &mut s);
                        s.again = false;
                    }
                    self.start(ctx, &mut s);
                    s.phase = 5;
                    self.tick_screens(ctx, &mut s);
                }
                4 => {
                    if self.transition_in(ctx, &mut s) {
                        s.phase = 3;
                    }
                    s.again = false;
                    self.tick_screens(ctx, &mut s);
                }
                5 => {
                    self.update(ctx, &mut s, input);
                    // The handlers' stack operations take effect at once (a
                    // close before the screens' threads run).
                    self.stack.insert(i, s);
                    i += self.apply_ops();
                    s = self.stack.remove(i);
                    self.tick_screens(ctx, &mut s);
                }
                // The transition out: none of these says done, so a thread
                // closes them (0x41).
                6 => {
                    s.again = true;
                    self.tick_screens(ctx, &mut s);
                }
                7 => {
                    closed = true;
                    // `+0x5C` end, `+0x2C` exit (`ov_exit`: the HUD's hide
                    // count down).
                    if !matches!(s.kind, Kind::Pda) {
                        self.hide = self.hide.saturating_sub(1);
                    }
                    if let Kind::Pause(p) = &mut s.kind {
                        p.highlight = None;
                    }
                    s.phase = 8;
                    s.active = false;
                    s.drawn = false;
                    if !s.destroy {
                        self.stack.insert(i, s);
                        i += 1;
                    }
                    // With nothing active, the next waiting state (phase 1),
                    // else a closed one (phase 8), starts (`0x39E5E0`).
                    if !self.stack.iter().any(|s| s.active) {
                        self.activate_next();
                    }
                    continue;
                }
                _ => {}
            }
            self.stack.insert(i, s);
            // What its handlers asked of the stack, now it's back on it; a
            // state pushed goes in front, not stepped this time.
            i += 1 + self.apply_ops();
        }
        closed && !set_up
    }

    /// The stack operations the handlers asked for, in order; the states
    /// pushed.
    fn apply_ops(&mut self) -> usize {
        let mut pushed = 0;
        for op in std::mem::take(&mut self.ops) {
            match op {
                Op::CloseTop => {
                    // `uistack_close_top` (`0x39ECE0`, one state): the top
                    // leaves (phase 6), to be destroyed.
                    if let Some(s) = self.stack.iter_mut().find(|s| s.active) {
                        s.phase = 6;
                        s.destroy = true;
                    }
                }
                Op::Open(id) => {
                    self.open(id);
                    pushed += 1;
                }
            }
        }
        pushed
    }

    /// `0x39E5E0`: the first state waiting (phase 1), else the first closed
    /// (phase 8), set up again (phase 2, drawn, entering again, active).
    fn activate_next(&mut self) {
        let next = self.stack.iter().position(|s| s.phase == 1).or_else(|| self.stack.iter().position(|s| s.phase == 8));
        if let Some(k) = next {
            let s = &mut self.stack[k];
            s.phase = 2;
            s.drawn = true;
            s.again = true;
            s.active = true;
        }
    }

    /// Each screen's tick, its threads' asks applied to the state.
    fn tick_screens(&mut self, ctx: &Ctx, s: &mut State) {
        for k in 0..s.screens.len() {
            let mut screen = std::mem::take(&mut s.screens[k]);
            let events = {
                let newest = if k + 1 < s.screens.len() { s.screens.last_mut() } else { None };
                let mut owner = StateOwner { o: self, kind: &mut s.kind, newest };
                screen.tick(ctx, &mut owner)
            };
            s.screens[k] = screen;
            for e in events {
                match e {
                    StateEvent::Running => s.phase = 3,
                    StateEvent::Leave => s.phase = 6,
                    StateEvent::Close => s.phase = 7,
                    StateEvent::Named(_) => {}
                }
            }
        }
    }

    /// The setup (`+0x24`).
    fn setup(&mut self, ctx: &Ctx, s: &mut State) {
        match &mut s.kind {
            // `ov_pause_setup` (`0x1F81B0`).
            Kind::Pause(p) => {
                let Some(data) = ctx.lui.screen("31paus_freeride") else { return };
                let mut screen = Screen::new(ctx, &data);
                screen.play(0, false);
                // The PDA resident (`0x20D158`), once.
                if self.residents.is_empty() {
                    let mut pda = State { id: 0x29, kind: Kind::Pda, phase: 5, again: false, active: true, drawn: true, destroy: false, screens: Vec::new() };
                    for (name, alongside) in [("PDATemplate", false), ("bganim1", true)] {
                        if let Some(d) = ctx.lui.screen(name) {
                            let mut sc = Screen::new(ctx, &d);
                            sc.play(0, alongside);
                            pda.screens.push(sc);
                        }
                    }
                    self.pda_thermometer(ctx, &mut pda);
                    self.residents.push(pda);
                }
                // `ov_enter_hide_hud` (`0x20A3C8`).
                self.hide += 1;
                // The items "0"–"7": the options' labels (the key's string,
                // else the key), each its option; the rest hidden and
                // passed over.
                for i in 0..8u8 {
                    let Some(k) = screen.find(name_hash(&char::from(b'0' + i).to_string())) else { continue };
                    match p.options.get(usize::from(i)) {
                        Some(&id) => {
                            let label = LABELS[id as usize];
                            let key = name_hash(label);
                            if ctx.strings.get(key).is_some() {
                                screen.set_text_key(ctx, k, key);
                            } else {
                                screen.set_text_raw(k, label);
                            }
                            screen.elements[k].value = id;
                        }
                        None => {
                            screen.elements[k].set(flag::VISIBLE, false);
                            screen.elements[k].set(flag::SKIP, true);
                        }
                    }
                }
                p.fresh = true;
                p.leaving = false;
                p.allowed = [true; 14];
                // `0x39B4B0` on the menu, not active yet: the item last
                // chosen waits for it.
                if let Some(m) = screen.find_name("Menu") {
                    screen.menu_select(ctx, &mut Quiet, m, self.remembered);
                }
                s.screens.push(screen);
            }
            // `0x20D380`: the dialog, its answers' values (yes 0, no 1), the
            // title by kind; the menu on No (`0x20D538`, as each object is
            // made).
            Kind::YesNo(y) => {
                let Some(data) = ctx.lui.screen("87yndialog") else { return };
                let mut screen = Screen::new(ctx, &data);
                screen.play(0, false);
                self.hide += 1;
                if let Some(k) = screen.find_name("yes") {
                    screen.elements[k].value = 0;
                }
                if let Some(k) = screen.find_name("no") {
                    screen.elements[k].value = 1;
                }
                if let Some(k) = screen.find_name("title_quit") {
                    let key = match y.kind {
                        0 => "kT_OVRCMNRestartEvent",
                        1 => "kT_OVRCMNQuitGame",
                        2 => "kT_OVRCMNRestartChal",
                        3 => "kT_OVRCMNQuitChal",
                        4 => "kT_CMNQuitEventQues",
                        5 => "kT_CMNGiveUp",
                        6 => "kT_CMNSaveBeforeQuit",
                        _ => "kT_OVRCMNQuitComp",
                    };
                    screen.set_text_key(ctx, k, name_hash(key));
                    if (y.kind == 1 || y.kind == 6)
                        && let Some(c) = screen.find_name("title_quitchallenge")
                    {
                        screen.elements[c].set(flag::VISIBLE, false);
                    }
                }
                if let Some(m) = screen.find_name("Menu0000") {
                    screen.menu_select(ctx, &mut Quiet, m, u8::from(y.kind != 6));
                }
                s.screens.push(screen);
            }
            Kind::Pda => {}
        }
    }

    /// The transition in (`+0x3C`): the pause menu's first time (`0x1F8490`)
    /// shows only its options' icon groups, one under another 40 apart.
    /// None says done (a thread's 0x42 runs them).
    fn transition_in(&mut self, _ctx: &Ctx, s: &mut State) -> bool {
        let Kind::Pause(p) = &mut s.kind else { return false };
        let Some(screen) = s.screens.last_mut() else { return false };
        if p.fresh {
            p.fresh = false;
            for icon in ICONS {
                if let Some(k) = screen.find_name(&format!("{icon} group")) {
                    screen.elements[k].set(flag::VISIBLE, false);
                }
            }
            for (i, &id) in p.options.iter().enumerate().take(8) {
                if let Some(k) = screen.find_name(&format!("{} group", ICONS[id as usize])) {
                    let e = &mut screen.elements[k];
                    e.set(flag::VISIBLE, true);
                    e.pos = [0.0, i as f32 * 40.0, 0.0];
                }
            }
        }
        false
    }

    /// The start (`+0x34`): the pause menu colours its items (`0x1F8608`);
    /// then the base (`0x39E010`) activates the first screen's root.
    fn start(&mut self, ctx: &Ctx, s: &mut State) {
        if let Kind::Pause(p) = &s.kind
            && let Some(screen) = s.screens.last_mut()
        {
            for (i, &id) in p.options.iter().enumerate().take(8) {
                let Some(k) = screen.find_name(&i.to_string()) else { continue };
                let on = p.allowed[id as usize];
                screen.elements[k].argb = match (i as u8 == self.remembered, on) {
                    (true, true) => SELECTED,
                    (true, false) => SELECTED_OFF,
                    (false, true) => NORMAL,
                    (false, false) => NORMAL_OFF,
                };
            }
        }
        if !s.screens.is_empty() {
            let mut screen = std::mem::take(&mut s.screens[0]);
            {
                let newest = if 1 < s.screens.len() { s.screens.last_mut() } else { None };
                let mut owner = StateOwner { o: self, kind: &mut s.kind, newest };
                screen.activate(ctx, &mut owner, 0, true);
            }
            s.screens[0] = screen;
        }
    }

    /// The update (`+0x64`): `ov_update` (`0x20E948`) passes the input to
    /// the screens in order (`uistate_input`, `0x39E060`), the first to take
    /// it keeping it.
    fn update(&mut self, ctx: &Ctx, s: &mut State, input: &ui::Input) {
        if *input == ui::Input::default() {
            return;
        }
        for k in 0..s.screens.len() {
            let mut screen = std::mem::take(&mut s.screens[k]);
            let took = {
                let newest = if k + 1 < s.screens.len() { s.screens.last_mut() } else { None };
                let mut owner = StateOwner { o: self, kind: &mut s.kind, newest };
                group_input(ctx, &mut screen, &mut owner, 0, input)
            };
            s.screens[k] = screen;
            if let Some(sound) = took {
                if sound != 0 {
                    self.sounds.push(sound);
                }
                break;
            }
        }
    }

    /// The PDA's thermometer (`0x20A7C0`): its format with −10 − (the
    /// minutes) mod 15 and 'C'.
    fn pda_thermometer(&self, ctx: &Ctx, r: &mut State) {
        let Some(screen) = r.screens.first_mut() else { return };
        let Some(k) = screen.find_name("temperature") else { return };
        let ui::Data::Text(t) = &screen.elements[k].data else { return };
        let Some(format) = ctx.strings.get(t.key) else { return };
        let degrees = -10 - ((self.ticks / 3600) % 15) as i32;
        let text = format.replacen("%d", &degrees.to_string(), 1).replacen("%C", "C", 1);
        screen.set_text_raw(k, &text);
    }

    /// The overlays' draw (`uistack_draw`, `0x39E730`): the stack's drawn
    /// states (bottom first, so the top draws last), then the residents.
    pub fn draw(&self, ctx: &Ctx, out: &mut ui::Output) {
        for s in self.stack.iter().rev().chain(&self.residents) {
            if s.drawn || matches!(s.kind, Kind::Pda) {
                for screen in &s.screens {
                    screen.draw(ctx, out);
                }
            }
        }
    }
}

/// An owner that hears nothing: a menu not active yet only keeps its
/// selection.
struct Quiet;

impl Owner for Quiet {
    fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}

    fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
        0
    }
}

/// A group's input (`0x3982E8`): unless passed over, each child in turn
/// until one takes it; a menu's own (`0x39AB50`).
fn group_input(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, k: usize, input: &ui::Input) -> Option<u32> {
    match screen.elements[k].kind {
        ui::GROUP => {
            if screen.elements[k].is(flag::SKIP) {
                return None;
            }
            for c in screen.elements[k].children.clone() {
                if let Some(s) = group_input(ctx, screen, owner, c, input) {
                    return Some(s);
                }
            }
            None
        }
        ui::MENU => ui::menu_input(ctx, screen, owner, k, input),
        _ => None,
    }
}

/// A state answering its screens' menus.
struct StateOwner<'a> {
    o: &'a mut Overlays,
    kind: &'a mut Kind,
    /// The state's newest screen (its `+0xC0` or `+0x40`, the one its
    /// handlers find objects and threads on) when it isn't the screen
    /// asking.
    newest: Option<&'a mut Screen>,
}

impl Owner for StateOwner<'_> {
    fn element_event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) {
        let newest = self.newest.as_deref_mut();
        match self.kind {
            Kind::Pause(p) => pause_event(self.o, p, ctx, screen, newest, element, event),
            Kind::YesNo(y) => yesno_event(self.o, y, screen, newest, element, event),
            Kind::Pda => {}
        }
    }

    fn menu_query(&mut self, _menu: usize, n: u32, _index: u8) -> u32 {
        match self.kind {
            // `0x1F8950`.
            Kind::Pause(_) => match n {
                6 => 0,
                8 | 9 => 0x100,
                _ => 0x101,
            },
            // `0x20D5B0`.
            Kind::YesNo(_) => {
                if (8..10).contains(&n) {
                    0x100
                } else {
                    0x101
                }
            }
            Kind::Pda => 0x101,
        }
    }
}

/// `ov_pause_event` (`0x1F8990`): the element's colour on its own screen;
/// the objects and threads it finds on the state's newest screen.
fn pause_event(o: &mut Overlays, p: &mut Pause, ctx: &Ctx, screen: &mut Screen, newest: Option<&mut Screen>, element: usize, event: u32) {
    let id = (screen.elements[element].value as usize).min(13);
    let allowed = p.allowed.get(id).copied().unwrap_or(false);
    match event {
        // Focus: the selected colour, the icon's highlight thread
        // (`0x1F8E40`: "%s_S" alongside, once), the help line.
        1 => {
            if !p.leaving {
                screen.elements[element].argb = if allowed { SELECTED } else { SELECTED_OFF };
            }
            let top = newest.unwrap_or(screen);
            if !p.leaving
                && p.highlight.is_none()
                && let Some(fr) = top.labelled(&format!("{}_S", ICONS[id]))
            {
                p.highlight = Some(top.play_id(fr, true));
            }
            if let Some(k) = top.find_name("help0") {
                top.set_text_key(ctx, k, name_hash(HELP[id]));
            }
        }
        // Focus lost: the plain colour, the highlight thread sent to "%s_R".
        2 => {
            if p.leaving {
                return;
            }
            screen.elements[element].argb = if allowed { NORMAL } else { NORMAL_OFF };
            let top = newest.unwrap_or(screen);
            if let Some(fr) = top.labelled(&format!("{}_R", ICONS[id]))
                && let Some(t) = p.highlight.take().and_then(|t| top.thread_mut(t))
            {
                t.frame = fr;
                t.last = 0xFFFF;
            }
        }
        // Chosen: refused (sound 4) when not allowed; else accepted (6),
        // the menu's selection remembered, `trans_out` played, and the
        // option's action.
        5 => {
            if !allowed {
                o.sounds.push(4);
                return;
            }
            o.sounds.push(6);
            let top = newest.unwrap_or(screen);
            if let Some(m) = top.find_name("Menu")
                && let ui::Data::Menu(menu) = &top.elements[m].data
            {
                o.remembered = menu.selected;
            }
            if let Some(fr) = top.labelled("trans_out") {
                top.play(fr, true);
            }
            p.leaving = true;
            match id {
                // Return: the PDA gone, the menu closed, the game resumed.
                1 => {
                    o.residents.clear();
                    o.ops.push(Op::CloseTop);
                    o.game_states.pop();
                }
                2 => {
                    o.from_pause = true;
                    o.ops.push(Op::Open(0x17));
                }
                5 | 13 => o.ops.push(Op::Open(0x18)),
                // Options (7), Audio (the front end's state), Give Up and the
                // rest: not ported; the menu stays.
                _ => p.leaving = false,
            }
        }
        // Back: as Return without `trans_out`.
        6 => {
            o.residents.clear();
            o.game_states.pop();
            o.ops.push(Op::CloseTop);
        }
        _ => {}
    }
}

/// `ov_yesno_event` (`0x20D5D8`).
fn yesno_event(o: &mut Overlays, y: &mut YesNo, screen: &mut Screen, newest: Option<&mut Screen>, element: usize, event: u32) {
    let answer = screen.elements[element].value;
    let top = newest.unwrap_or(screen);
    match event {
        5 => {
            if let Some(fr) = top.labelled("TransitionOut") {
                top.play(fr, true);
            }
            match (answer, y.kind) {
                // Yes, restart: from the pause menu, the game resumed and the
                // race restarted in place.
                (0, 0) => {
                    if o.from_pause {
                        o.game_states.pop();
                    }
                    o.residents.clear();
                    o.requests.push(Request::Restart);
                    o.ops.push(Op::CloseTop);
                }
                (0, 1) => o.requests.push(Request::Leave),
                (1, kind) if kind != 6 => o.ops.push(Op::CloseTop),
                _ => {}
            }
        }
        6 if y.kind != 6 => {
            if let Some(fr) = top.labelled("TransitionOut") {
                top.play(fr, true);
            }
            o.ops.push(Op::CloseTop);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Input, Strings};

    #[test]
    fn retail_pause_and_return() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays::default();
        assert!(o.can_pause());
        o.pause();
        assert!(o.paused());
        let idle = Input::default();
        for _ in 0..120 {
            o.tick(&ctx, &idle);
        }
        // Running, the HUD hidden, the PDA and the menu drawn.
        assert_eq!((o.stack[0].phase, o.hide, o.residents.len()), (5, 1, 1));
        let mut out = ui::Output::default();
        o.draw(&ctx, &mut out);
        assert!(out.quads().count() > 0 && out.prims().count() > 0);
        // Down: Restart Event focused; up again; then Return chosen.
        o.tick(&ctx, &Input { dirs: [false, true, false, false], ..Input::default() });
        assert_eq!(o.sounds, [1]);
        o.tick(&ctx, &Input { dirs: [true, false, false, false], ..Input::default() });
        o.tick(&ctx, &Input { next: true, ..Input::default() });
        for _ in 0..10 {
            o.tick(&ctx, &idle);
        }
        assert!(!o.paused());
        assert_eq!((o.hide, o.stack.len(), o.residents.len()), (0, 0, 0));
    }

    #[test]
    fn retail_restart_no_comes_back() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let a = crate::Assets::load(&root).unwrap();
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut o = Overlays::default();
        o.pause();
        let idle = Input::default();
        let run = |o: &mut Overlays, n: usize| (0..n).for_each(|_| o.tick(&ctx, &idle));
        run(&mut o, 120);
        o.tick(&ctx, &Input { dirs: [false, true, false, false], ..Input::default() });
        o.tick(&ctx, &Input { next: true, ..Input::default() });
        run(&mut o, 120);
        // The dialog up (on No), the menu closed under it, still paused.
        assert_eq!((o.stack.len(), o.stack[0].id, o.stack[0].phase, o.stack[1].phase), (2, 0x17, 5, 8));
        assert!(o.paused());
        o.tick(&ctx, &Input { next: true, ..Input::default() });
        run(&mut o, 120);
        // No: the menu set up again and running, the HUD hidden once.
        assert_eq!((o.stack.len(), o.stack[0].id, o.stack[0].phase, o.hide), (1, 5, 5, 1));
        assert!(o.requests.is_empty());
    }
}
