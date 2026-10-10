//! The front end's path from the title to a Quick Play race
//! (`docs/code/frontend.md`): the FEModule's states on the UI engine's
//! stack, drawn from `FE.LUI` with the screen code of [`crate::ui`]; the
//! flow between them (`FEUICustom`: `fe_flow_next` `0x1A0868`,
//! `fe_flow_back` `0x1A16F8`); and the race setup they fill in (the back
//! end's NewRace and NewPlayer, as far as this path writes them).
//!
//! Ported: the background (`snowanim`) and the transition (`transition`,
//! `whitefade`) residents; the title (`06title`), the main menu
//! (`07main_men`), the character select (`08sel_char`) and the character
//! setup (`09set_char`); the menu memory. What the states would open that
//! isn't ported (the event select's map and the rules, the options, the
//! shop, the rider details, online, movies) comes back as
//! [`Request::Unported`] and nothing is pushed; the event select itself is
//! stood in for by starting the race on the course the game names
//! (`docs/deviations.md`, *The front end*).

use crate::ui::{self, Ctx, Owner, Screen, StateEvent, flag};
use ssx3_formats::lui::name_hash;

/// The menu order of the character select (`0x440B68`): the characters'
/// numbers (0 Moby, 1 Kaori, 2 Allegra, 3 Mac, 4 Zoe, 5 Griff, 6 Elise,
/// 7 Nate, 8 Psymon, 9 Viggo), Zoe first.
pub const MENU_ORDER: [u8; 10] = [4, 0, 8, 5, 9, 6, 7, 3, 2, 1];

/// The title's wait before its menu comes on, once per boot (gp−0x1930,
/// 300 in the image; `fe_title_transition_in` counts it down).
const TITLE_WAIT: u32 = 300;
/// The title's attract loop: ticks without a button before the intro
/// movie (`fe_title_update`, `0x1948E0`: 0x709).
const ATTRACT_TICKS: i32 = 0x709;
/// A stat shown ×0.2 (gp−0x5A1C) and the overall × 1/35 (gp−0x5A18).
const STAT_SCALE: f32 = 0.2;
const OVERALL_SCALE: f32 = 0.028_571_429;
/// A new career's seven stats per character (`0x5302D8`'s records, from
/// `0x440B00` + 5: all 5; `docs/code/backend.md`).
const NEW_STAT: i32 = 5;

/// The state ids (`+0x0C`) this module has.
pub mod id {
    pub const TITLE: u32 = 0;
    pub const MAIN_MENU: u32 = 2;
    pub const CHAR_SELECT: u32 = 9;
    pub const CHAR_SETUP: u32 = 12;
    /// The residents (their ids aren't the flow's).
    pub const BACKGROUND: u32 = 0x100;
    pub const TRANSITION: u32 = 0x101;
}

/// The race setup the front end fills in (NewRace, `0x5355C8`; NewPlayer's
/// slots, `0x5349E0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    /// `+0x49`: 0 World Circuit, 1 Quick Play, 2 Multiplayer.
    pub mode: u8,
    /// Each player's character (the slot's `+0x11`; `chardb_load`'s
    /// default 4, Zoe).
    pub characters: [u8; 2],
    /// Each player's pad (the slot's profile, `0x1472C8`).
    pub pads: [u8; 2],
    /// Online (`fe_set_online`, gp−0x1680).
    pub online: bool,
    /// gp−0x171C: Multiplayer's circuit.
    pub circuit: bool,
}

impl Default for Setup {
    fn default() -> Setup {
        Setup { mode: 0, characters: [4, 4], pads: [0, 1], online: false, circuit: false }
    }
}

/// What the front end asks of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// `cPreGameLoadScreen` (`0x232658`): the game starts with the setup.
    StartRace,
    /// The intro movie asked for (gp−0x1724 bit 4: the title's attract loop).
    Movie(u8),
    /// A state or mode the port hasn't: nothing is pushed.
    Unported(&'static str),
}

#[derive(Debug, Clone)]
enum Kind {
    /// `cFEStateBackground` (vtable `0x46B898`): `snowanim`.
    Background,
    /// `cFEStateTransition` (vtable `0x46B7C8`): `transition` (`+0x48`) and
    /// `whitefade` (`+0x4C`), screens 0 and 1.
    Transition,
    /// `cFEStateTitle` (vtable `0x46B6F8`): `+0x48` the attract counter.
    Title { ticks: i32 },
    /// `cFEStateMainMenu` (vtable `0x46B628`): `+0x48` an item chosen,
    /// `+0x54` Circle's presses, `+0x55` the pads present.
    MainMenu { chosen: bool, misc: u8, pads: u8 },
    /// `cFEStateCharSelect` (vtable `0x46CC40`): `+0x44` the player.
    CharSelect { player: u8 },
    /// `cFEStateCharSetup` (vtable `0x46CAA0`): `+0x44` the player.
    CharSetup { player: u8 },
}

impl Kind {
    fn id(&self) -> u32 {
        match self {
            Kind::Background => id::BACKGROUND,
            Kind::Transition => id::TRANSITION,
            Kind::Title { .. } => id::TITLE,
            Kind::MainMenu { .. } => id::MAIN_MENU,
            Kind::CharSelect { .. } => id::CHAR_SELECT,
            Kind::CharSetup { .. } => id::CHAR_SETUP,
        }
    }
}

/// A state (`uistate_new`, `0x39DDF0`: the state word 0x218, drawn and
/// entering, phase 2).
#[derive(Debug, Clone)]
struct State {
    kind: Kind,
    /// Bits 8–13 of `+0x1C`: 1 waiting, 2 setup, 4 entering, 3 start, 5
    /// running, 6 leaving, 7 closing, 8 closed.
    phase: u8,
    again: bool,
    active: bool,
    drawn: bool,
    destroy: bool,
    screens: Vec<Screen>,
}

impl State {
    fn new(kind: Kind) -> State {
        State { kind, phase: 2, again: true, active: false, drawn: true, destroy: false, screens: Vec::new() }
    }
}

#[derive(Debug, Clone)]
enum Op {
    /// `uistack_push_replace` (`0x39EF50`).
    Replace(Kind),
    /// A message to the transition (`+0xC4`, `0x1946E0`).
    Transition(u32),
}

/// What the states share besides the stack: the flow object's fields, the
/// menu memory and the back end's part.
#[derive(Debug, Clone)]
struct Core {
    setup: Setup,
    /// `FEFlowState` (gp+0x1E10): the item each state's `Menu` was on.
    memory: [u8; 86],
    /// gp−0x1930: the title's wait.
    title_wait: u32,
    /// The characters' first names (the Char interface), by number.
    names: Vec<String>,
    /// The seven stats of each character (the Stats interface).
    stats: [[i32; 7]; 10],
    /// The pads present (the input's `+0x16C` for pads 0 and 1).
    pads: u8,
    ops: Vec<Op>,
    requests: Vec<Request>,
    sounds: Vec<u32>,
    /// A button this tick on either pad (the title's attract loop).
    any_button: bool,
}

/// The front end: its stack, its residents and the setup.
#[derive(Debug, Clone)]
pub struct Frontend {
    /// The stack, its top first (`UIEngine+0x18`).
    stack: Vec<State>,
    /// The residents (`+0x34`): the background, then the transition.
    residents: Vec<State>,
    core: Core,
}

impl Frontend {
    /// The FEModule's load and enter (`femodule_load` `0x1A1EF8`,
    /// `femodule_enter` `0x1A1DF8`, `femodule_first_state` `0x1A2C78`): the
    /// transition (the flow object's `+0x10`) and the background as
    /// residents, set up at once; the menu memory reset; the title.
    /// `names` are the characters' first names by number; `pads` the pads
    /// present (at least the first).
    pub fn new(ctx: &Ctx, names: Vec<String>, pads: u8) -> Frontend {
        let core = Core {
            setup: Setup::default(),
            memory: [0; 86],
            title_wait: TITLE_WAIT,
            names,
            stats: [[NEW_STAT; 7]; 10],
            pads: pads.max(1),
            ops: Vec::new(),
            requests: Vec::new(),
            sounds: Vec::new(),
            any_button: false,
        };
        let mut fe = Frontend { stack: Vec::new(), residents: Vec::new(), core };
        for kind in [Kind::Transition, Kind::Background] {
            // `uistack_add_resident` (`0x39ED88`): active and resident, its
            // setup at once.
            let mut s = State::new(kind);
            s.active = true;
            fe.setup(ctx, &mut s);
            fe.residents.push(s);
        }
        // The background goes on after the transition (the load builds the
        // flow object first); drawn in that order, the transition on top.
        fe.residents.reverse();
        fe.push_replace(Kind::Title { ticks: 0 });
        fe
    }

    /// The race setup.
    pub fn setup_now(&self) -> &Setup {
        &self.core.setup
    }

    /// What the front end asked since last taken.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.core.requests)
    }

    /// The UI sounds played (`FEUISound`), since last taken.
    pub fn take_sounds(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.core.sounds)
    }

    /// The id of the first active state on the stack.
    pub fn top(&self) -> Option<u32> {
        self.stack.iter().find(|s| s.active).map(|s| s.kind.id())
    }

    /// `femodule_tick`'s UI part (`ui_engine_tick`, `uistack_tick`
    /// `0x39EC50`): the stack stepped (again when a state closed and none
    /// was set up), then the residents' screens. `any_button` is a button
    /// on either pad this tick (`fe_title_update`'s reset).
    pub fn tick(&mut self, ctx: &Ctx, input: &ui::Input, any_button: bool) {
        self.core.any_button = any_button;
        if self.step(ctx, input) {
            self.step(ctx, input);
        }
        for i in 0..self.residents.len() {
            let mut r = self.residents.remove(i);
            self.tick_screens(ctx, &mut r);
            self.residents.insert(i, r);
        }
        self.apply_ops();
    }

    /// `ui_engine_draw` (`uistack_draw`, `0x39E730`): the stack's drawn
    /// states, then the drawn residents.
    pub fn draw(&mut self, ctx: &Ctx, out: &mut ui::Output) {
        for s in self.stack.iter_mut().rev().chain(&mut self.residents) {
            if s.drawn {
                for screen in &mut s.screens {
                    if screen.elements[0].is(flag::VISIBLE) {
                        screen.draw(ctx, out);
                    }
                }
            }
        }
    }

    /// `uistack_push_replace` (`0x39EF50`): a running top (active, not
    /// resident, before phase 6) leaves, to be destroyed (phase 6, bit 7),
    /// and the new state waits (phase 1); else the new one is active in
    /// phase 2. Either way it goes in front.
    fn push_replace(&mut self, kind: Kind) {
        let mut s = State::new(kind);
        let top = self.stack.first_mut().filter(|t| t.active && t.phase < 6);
        match top {
            Some(t) => {
                t.phase = 6;
                t.destroy = true;
                s.phase = 1;
                s.active = false;
            }
            None => {
                s.phase = 2;
                s.active = true;
            }
        }
        self.stack.insert(0, s);
    }

    fn apply_ops(&mut self) -> usize {
        let mut pushed = 0;
        for op in std::mem::take(&mut self.core.ops) {
            match op {
                Op::Replace(kind) => {
                    self.push_replace(kind);
                    pushed += 1;
                }
                Op::Transition(m) => self.transition_message(m),
            }
        }
        pushed
    }

    /// `fe_transition_message` (`0x1946E0`): 0 shows `transition` and plays
    /// its thread 0 with the sound 0xF; 1 the same for `whitefade`, silent.
    fn transition_message(&mut self, m: u32) {
        let Some(t) = self.residents.iter_mut().find(|s| matches!(s.kind, Kind::Transition)) else { return };
        let Some(screen) = t.screens.get_mut(m as usize) else { return };
        screen.elements[0].set(flag::VISIBLE, true);
        screen.play(0, false);
        if m == 0 {
            self.core.sounds.push(0xF);
        }
    }

    /// `uistack_step` (`0x39E800`) over the active states, top first, as
    /// `crate::overlay` has it.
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
                    self.stack.insert(i, s);
                    i += self.apply_ops();
                    s = self.stack.remove(i);
                    self.tick_screens(ctx, &mut s);
                }
                // The transition out (`0x3A5610` answers not done): a
                // thread's 0x41 closes them.
                6 => {
                    s.again = true;
                    self.tick_screens(ctx, &mut s);
                }
                7 => {
                    closed = true;
                    // `+0x5C` end: the menu memory kept.
                    self.end(&s);
                    s.phase = 8;
                    s.active = false;
                    s.drawn = false;
                    if !s.destroy {
                        self.stack.insert(i, s);
                        i += 1;
                    }
                    if !self.stack.iter().any(|s| s.active) {
                        self.activate_next();
                    }
                    continue;
                }
                _ => {}
            }
            self.stack.insert(i, s);
            i += 1 + self.apply_ops();
        }
        closed && !set_up
    }

    /// `0x39E5E0`: the first state waiting (phase 1), else the first closed
    /// (phase 8), set up again.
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

    /// Each screen's tick; its threads' asks applied to the state, and the
    /// events by name to the state (`+0x84`), then, unanswered, to the flow
    /// object (`ui_thread_cmd_event`, `0x39C8F0`).
    fn tick_screens(&mut self, ctx: &Ctx, s: &mut State) {
        for k in 0..s.screens.len() {
            let mut screen = std::mem::take(&mut s.screens[k]);
            let events = {
                let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                screen.tick(ctx, &mut owner)
            };
            for e in events {
                match e {
                    StateEvent::Running => s.phase = 3,
                    StateEvent::Leave => s.phase = 6,
                    StateEvent::Close => s.phase = 7,
                    StateEvent::Named(h) => {
                        // `fe_transition_event` (`0x194638`): `end` hides the
                        // state and the screen's root, `start` shows them;
                        // it answers 0 either way, as the others' `+0x84`
                        // (`0x3A5628`) does.
                        if matches!(s.kind, Kind::Transition) {
                            if h == name_hash("end") {
                                s.drawn = false;
                                screen.elements[0].set(flag::VISIBLE, false);
                            } else if h == name_hash("start") {
                                s.drawn = true;
                                screen.elements[0].set(flag::VISIBLE, true);
                            }
                        }
                        // `fe_custom_event` (`0x1A0800`): `whitefade` is the
                        // transition's message 1.
                        if h == name_hash("whitefade") {
                            self.core.ops.push(Op::Transition(1));
                        }
                    }
                }
            }
            s.screens[k] = screen;
        }
    }

    /// A screen of the `.LUI` loaded for the state (`ui_screen_load`),
    /// its objects told to the state (`+0x94`), with its thread 0 played
    /// when asked.
    fn load(&self, ctx: &Ctx, s: &mut State, name: &str, play: bool) {
        let Some(data) = ctx.lui.screen(name) else { return };
        let mut screen = Screen::new(ctx, &data);
        for k in 1..screen.elements.len() {
            self.object_made(ctx, &s.kind, &mut screen, k);
        }
        if play {
            screen.play(0, false);
        }
        s.screens.push(screen);
    }

    /// The setup (`+0x24`). A state set up again starts from new screens
    /// (the engine would add them to its old ones; on this path that only
    /// happens after a choice the port hasn't).
    fn setup(&mut self, ctx: &Ctx, s: &mut State) {
        s.screens.clear();
        let kind = s.kind.clone();
        match kind {
            // `fe_background_setup` (`0x194560`).
            Kind::Background => self.load(ctx, s, "snowanim", true),
            // `fe_transition_setup` (`0x1945C0`): both screens, no thread.
            Kind::Transition => {
                self.load(ctx, s, "transition", false);
                self.load(ctx, s, "whitefade", false);
            }
            // `fe_title_setup` (`0x1947B0`): the counter cleared, `06title`
            // with its thread, the music's screen 0 (not ported).
            Kind::Title { .. } => {
                s.kind = Kind::Title { ticks: 0 };
                self.load(ctx, s, "06title", true);
            }
            // `fe_mainmenu_setup` (`0x194AE0`): `07main_men`; the rules
            // cleared; the online subsystems shut (none here); the music's
            // screen 1; the pads present counted.
            Kind::MainMenu { .. } => {
                s.kind = Kind::MainMenu { chosen: false, misc: 0, pads: self.core.pads };
                self.load(ctx, s, "07main_men", true);
            }
            // `fe_charselect_setup` (`0x1811B8`): `08sel_char`; the camera
            // and the player's rider view (not ported).
            Kind::CharSelect { .. } => self.load(ctx, s, "08sel_char", true),
            // `fe_charsetup_setup` (`0x182998`): `09set_char`; the rider's
            // name (`fe_charsetup_show_rider`, `0x182E28`); the title in
            // Multiplayer; the four options with their values; the GBA
            // option hidden and passed over.
            Kind::CharSetup { player } => {
                self.load(ctx, s, "09set_char", true);
                let mode = self.core.setup.mode;
                let name = self.core.names.get(usize::from(self.core.setup.characters[usize::from(player)])).cloned().unwrap_or_default();
                let Some(screen) = s.screens.first_mut() else { return };
                if let Some(k) = screen.find_name("rider name") {
                    screen.set_text_raw(k, &name);
                }
                if mode == 2
                    && let Some(k) = screen.find_name("title")
                {
                    let key = if player == 0 { "kT_TITLEPlayer1SetupCharacter" } else { "kT_TITLEPlayer2SetupCharacter" };
                    screen.set_text_key(k, name_hash(key));
                }
                for (value, item) in ["Option_Continue", "Option_Equip", "Option_Rider", "Option_Radio"].iter().enumerate() {
                    if let Some(k) = screen.find_name(item) {
                        screen.elements[k].set(flag::VISIBLE, true);
                        screen.elements[k].value = value as u32;
                    }
                }
                if let Some(k) = screen.find_name("Option_GBA") {
                    screen.elements[k].set(flag::VISIBLE, false);
                    screen.elements[k].set(flag::SKIP, true);
                }
            }
        }
    }

    /// Each object as it is made (`+0x94`).
    fn object_made(&self, _ctx: &Ctx, kind: &Kind, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        match kind {
            // `0x1949C0`: `tReal`'s value 0.
            Kind::Title { .. } => {
                if h == name_hash("tReal") {
                    screen.elements[k].value = 0;
                }
            }
            // `fe_mainmenu_object` (`0x194D50`): each item's value.
            Kind::MainMenu { .. } => {
                let value = [("1conquer", 11), ("2quick play", 9), ("3multi play", 22), ("4bonus material", 5), ("5online", 49)].iter().find(|(n, _)| name_hash(n) == h).map(|&(_, v)| v);
                if let Some(v) = value {
                    screen.elements[k].value = v;
                }
            }
            // `fe_charselect_object` (`0x181690`).
            Kind::CharSelect { player } => {
                let multi = self.core.setup.mode == 2;
                if h == name_hash("names menu") {
                    let e = &mut screen.elements[k];
                    e.flags = (e.flags & !flag::DOWN) | flag::WRAP;
                } else if h == name_hash("titlesel_character") && multi {
                    screen.elements[k].set(flag::VISIBLE, false);
                } else if h == name_hash("titlesel_character_multi") {
                    if multi {
                        let key = if *player == 0 { "kT_TITLEPlayer1SelectCharacter" } else { "kT_TITLEPlayer2SelectCharacter" };
                        if *player <= 1 {
                            screen.set_text_key(k, name_hash(key));
                        }
                    } else {
                        screen.elements[k].set(flag::VISIBLE, false);
                    }
                } else if let Some(i) = (0..10u8).find(|i| name_hash(&i.to_string()) == h) {
                    // The items `0`–`9`: the character's first name, its
                    // menu index the value, hidden until focused.
                    let name = self.core.names.get(usize::from(MENU_ORDER[usize::from(i)])).cloned().unwrap_or_default();
                    screen.set_text_raw(k, &name);
                    screen.elements[k].value = u32::from(i);
                    screen.elements[k].set(flag::VISIBLE, false);
                }
            }
            _ => {}
        }
    }

    /// The transition in (`+0x3C`): done or not.
    fn transition_in(&mut self, ctx: &Ctx, s: &mut State) -> bool {
        match &s.kind {
            // `fe_title_transition_in` (`0x194830`): once the boot's wait
            // has run out, `Menu0000` active and `tReal` shown.
            Kind::Title { .. } => {
                if self.core.title_wait != 0 {
                    self.core.title_wait -= 1;
                    if self.core.title_wait != 0 {
                        return false;
                    }
                }
                let Some(mut screen) = s.screens.first().cloned() else { return true };
                if let Some(k) = screen.find_name("Menu0000") {
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    screen.activate(ctx, &mut owner, k, true);
                }
                if let Some(k) = screen.find_name("tReal") {
                    screen.elements[k].set(flag::VISIBLE, true);
                }
                s.screens[0] = screen;
                true
            }
            // `fe_charselect_transition_in` (`0x181318`): the stats of the
            // slot's character, on entering again; not done (the screen's
            // thread says when).
            Kind::CharSelect { player } => {
                if s.again {
                    let c = self.core.setup.characters[usize::from(*player)];
                    if let Some(screen) = s.screens.first_mut() {
                        self.core.show_stats(screen, c);
                    }
                }
                false
            }
            // `0x3A5600`: not done.
            _ => false,
        }
    }

    /// The start (`+0x34`).
    fn start(&mut self, ctx: &Ctx, s: &mut State) {
        let Some(mut screen) = s.screens.first().cloned() else { return };
        {
            let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
            match owner.kind {
                // `fe_charselect_start` (`0x181378`): the menu on the
                // slot's character; the rider view (not ported).
                Kind::CharSelect { player } => {
                    let c = owner.core.setup.characters[usize::from(*player)];
                    if let (Some(i), Some(m)) = (MENU_ORDER.iter().position(|&x| x == c), screen.find_name("Menu")) {
                        screen.menu_select(ctx, &mut owner, m, i as u8);
                    }
                }
                // `fe_state_start_restore_menu` (`0x186588`): `Menu` on the
                // item it was on last time.
                Kind::Title { .. } | Kind::MainMenu { .. } | Kind::CharSetup { .. } => {
                    let at = owner.core.memory[owner.kind.id() as usize];
                    if let Some(m) = screen.find_name("Menu") {
                        screen.menu_select(ctx, &mut owner, m, at);
                    }
                }
                _ => {}
            }
            // `uistate_start` (`0x39E010`): the first screen's root active.
            screen.activate(ctx, &mut owner, 0, true);
        }
        s.screens[0] = screen;
    }

    /// The end (`+0x5C`, `fe_state_end_save_menu` `0x186618`): the item
    /// `Menu` is on kept for the state's id.
    fn end(&mut self, s: &State) {
        if !matches!(s.kind, Kind::Title { .. } | Kind::MainMenu { .. } | Kind::CharSelect { .. } | Kind::CharSetup { .. }) {
            return;
        }
        let Some(screen) = s.screens.first() else { return };
        if let Some(m) = screen.find_name("Menu")
            && let ui::Data::Menu(menu) = &screen.elements[m].data
        {
            self.core.memory[s.kind.id() as usize] = menu.selected;
        }
    }

    /// The update (`+0x64`).
    fn update(&mut self, ctx: &Ctx, s: &mut State, input: &ui::Input) {
        self.input(ctx, s, input);
        match &mut s.kind {
            // `fe_title_update` (`0x1948E0`): the counter rises a tick and a
            // button on either pad resets it; at 0x709 it resets and asks
            // for the intro movie (bit 4).
            Kind::Title { ticks } => {
                *ticks += 1;
                if *ticks < ATTRACT_TICKS {
                    if self.core.any_button {
                        *ticks = 0;
                    }
                } else {
                    *ticks = 0;
                    self.core.requests.push(Request::Movie(4));
                }
            }
            // `0x194E08`: the pads counted again.
            Kind::MainMenu { pads, .. } => *pads = self.core.pads,
            _ => {}
        }
        // `fe_mainmenu_predraw` (`0x194C28`, before each draw): Multiplayer
        // greyed with fewer than two pads (else, running, enabled at full
        // alpha); Online greyed while the network isn't there (never).
        if let Kind::MainMenu { pads, .. } = s.kind
            && let Some(screen) = s.screens.first_mut()
        {
            if let Some(k) = screen.find_name("3multi play") {
                if pads < 2 {
                    grey_out(screen, k);
                } else {
                    screen.elements[k].set(flag::SKIP, false);
                    screen.elements[k].argb[0] = 1.0;
                }
            }
            if let Some(k) = screen.find_name("5online") {
                grey_out(screen, k);
            }
        }
    }

    /// `uistate_input` (`0x39E060`): with a button, each screen's root in
    /// turn until one takes it.
    fn input(&mut self, ctx: &Ctx, s: &mut State, input: &ui::Input) {
        if *input == ui::Input::default() {
            return;
        }
        for k in 0..s.screens.len() {
            let mut screen = std::mem::take(&mut s.screens[k]);
            let took = {
                let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                group_input(ctx, &mut screen, &mut owner, 0, input)
            };
            s.screens[k] = screen;
            if let Some(sound) = took {
                if sound != 0 {
                    self.core.sounds.push(sound);
                }
                break;
            }
        }
    }
}

/// `fe_item_grey_out` (`0x1944D0`): passed over, its alpha at most 0.5.
fn grey_out(screen: &mut Screen, k: usize) {
    let e = &mut screen.elements[k];
    e.set(flag::SKIP, true);
    if e.argb[0] > 0.5 {
        e.argb[0] = 0.5;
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

/// Where the flow goes (`fe_flow_next`, `fe_flow_back`).
enum Next {
    State(Kind),
    /// `cPreGameLoadScreen`.
    Game,
    Unported(&'static str),
    Nothing,
}

impl Core {
    /// `fe_flow_next` (`0x1A0868`) on this path: the state to show next by
    /// the state's id and the choice.
    fn flow_next(&mut self, from: &Kind, choice: u32) -> Next {
        match from {
            Kind::Title { .. } => match choice {
                // The transition's message 0, the main menu's memory
                // cleared, the main menu.
                0 => {
                    self.ops.push(Op::Transition(0));
                    self.memory[id::MAIN_MENU as usize] = 0;
                    Next::State(Kind::MainMenu { chosen: false, misc: 0, pads: self.pads })
                }
                // The debug front end (`cPreFELoadScreen`).
                1 => Next::Unported("the debug front end"),
                _ => {
                    self.memory[id::MAIN_MENU as usize] = 0;
                    Next::State(Kind::MainMenu { chosen: false, misc: 0, pads: self.pads })
                }
            },
            Kind::MainMenu { .. } => match choice {
                5 => Next::Unported("Bonus Material (cFEStateBonusMaterial)"),
                9 | 11 | 22 => {
                    self.setup.online = false;
                    Next::State(Kind::CharSelect { player: 0 })
                }
                49 => {
                    self.setup.online = true;
                    Next::Unported("online (cFEStateNetConfig)")
                }
                c => {
                    self.setup.circuit = c != 0;
                    Next::State(Kind::CharSelect { player: 0 })
                }
            },
            Kind::CharSelect { player } => {
                if self.setup.online {
                    return Next::State(Kind::CharSetup { player: 0 });
                }
                match self.setup.mode {
                    // World Circuit: free ride from the character's last
                    // place (kind 4, type 12), the game started.
                    0 => Next::Unported("World Circuit's free ride"),
                    1 => Next::State(Kind::CharSetup { player: 0 }),
                    2 => Next::State(Kind::CharSetup { player: *player }),
                    _ => Next::Nothing,
                }
            }
            Kind::CharSetup { player } => match choice {
                0 => {
                    if self.setup.online {
                        return Next::Unported("the online main menu");
                    }
                    if self.setup.circuit && *player == 1 {
                        return Next::Unported("the multiplayer circuit (cFEStateMPCircuit)");
                    }
                    match self.setup.mode {
                        // The event select (gp−0xB4C = 1, gp−0xB5C = gp−0xB58
                        // = 0), then the rules: stood in for by the race
                        // on the course the game was given.
                        0 | 1 => {
                            if self.setup.mode == 1 {
                                Next::Game
                            } else {
                                Next::Unported("World Circuit's event select (the map)")
                            }
                        }
                        2 if *player == 0 => Next::State(Kind::CharSelect { player: 1 }),
                        2 if !self.setup.circuit => Next::Unported("Multiplayer's event select (the map)"),
                        2 => Next::Unported("the multiplayer circuit (cFEStateMPCircuit)"),
                        _ => Next::Nothing,
                    }
                }
                1 => Next::Unported("the outfit shop (cFEStateCharEquip)"),
                2 => Next::Unported("the rider details (cFEStateRiderDetail)"),
                3 => Next::Unported("the audio options (cFEStateAudioOptions)"),
                _ => Next::Unported("the radio (cFEStateRequestLine)"),
            },
            _ => Next::Nothing,
        }
    }

    /// `fe_flow_back` (`0x1A16F8`) on this path.
    fn flow_back(&mut self, from: &Kind) -> Next {
        match from {
            Kind::MainMenu { .. } => Next::State(Kind::Title { ticks: 0 }),
            Kind::CharSelect { player } => {
                if self.setup.online {
                    return Next::Unported("the online main menu");
                }
                match self.setup.mode {
                    0 | 1 => Next::State(Kind::MainMenu { chosen: false, misc: 0, pads: self.pads }),
                    2 if *player == 1 => Next::State(Kind::CharSetup { player: 0 }),
                    2 => Next::State(Kind::MainMenu { chosen: false, misc: 0, pads: self.pads }),
                    _ => Next::Nothing,
                }
            }
            Kind::CharSetup { player } => Next::State(Kind::CharSelect { player: *player }),
            _ => Next::Nothing,
        }
    }

    /// The flow's answer: a state pushed in place of this one, the game
    /// started, or nothing.
    fn go(&mut self, next: Next) {
        match next {
            Next::State(kind) => self.ops.push(Op::Replace(kind)),
            Next::Game => self.requests.push(Request::StartRace),
            Next::Unported(what) => self.requests.push(Request::Unported(what)),
            Next::Nothing => {}
        }
    }

    /// `fe_charselect_show_stats` (`0x181C40`): `NumAttr0`–`6` shown with
    /// each stat × 0.2 (`%.1f`), and `NumAttrOver` the sum, less its
    /// remainder by 5, × 1/35. (Their bars, `0pb`–`6pb` and `overall`, are
    /// progress elements the port doesn't draw.)
    fn show_stats(&self, screen: &mut Screen, character: u8) {
        let stats = self.stats[usize::from(character).min(9)];
        let mut sum = 0;
        for (i, &v) in stats.iter().enumerate() {
            if let Some(k) = screen.find_name(&format!("NumAttr{i}")) {
                sum += v;
                screen.elements[k].set(flag::VISIBLE, true);
                screen.set_text_raw(k, &format!("{:.1}", f64::from(v as f32 * STAT_SCALE)));
            }
        }
        sum -= sum % 5;
        if let Some(k) = screen.find_name("NumAttrOver") {
            screen.set_text_raw(k, &format!("{:.1}", f64::from(sum as f32 * OVERALL_SCALE)));
        }
    }
}

/// A state answering its screens' menus (`+0x9C`, `+0xA4`).
struct FeOwner<'a> {
    core: &'a mut Core,
    kind: &'a mut Kind,
}

impl Owner for FeOwner<'_> {
    fn element_event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) {
        let value = screen.elements[element].value;
        let core = &mut *self.core;
        let from = self.kind.clone();
        match self.kind {
            // `fe_title_event` (`0x194A18`): chosen, the flow's next.
            Kind::Title { .. } => {
                if event == 5 {
                    let next = core.flow_next(&from, value);
                    core.go(next);
                }
            }
            // `fe_mainmenu_event` (`0x194EE0`).
            Kind::MainMenu { chosen, misc, .. } => match event {
                6 => {
                    let next = core.flow_back(&from);
                    core.go(next);
                }
                // Square: the options over the menu.
                7 => core.requests.push(Request::Unported("the options (cFEStateOptions)")),
                // Circle: at the seventh press the three items enabled
                // whatever the pads.
                8 => {
                    *misc = misc.wrapping_add(1);
                    if *misc >= 7 {
                        for name in ["2quick play", "3multi play", "4online"] {
                            if let Some(k) = screen.find_name(name) {
                                screen.elements[k].set(flag::SKIP, false);
                            }
                        }
                    }
                }
                // Chosen: offline, the mode by the value and committed;
                // `+0x48` set (always before the Multiplayer popup's test,
                // so it never shows); the flow's next.
                5 => {
                    core.setup.online = false;
                    match value {
                        9 => core.setup.mode = 1,
                        11 => core.setup.mode = 0,
                        22 | 49 => core.setup.mode = 2,
                        _ => {}
                    }
                    if matches!(value, 9 | 11 | 22 | 49 | 5) {
                        *chosen = true;
                    }
                    let next = core.flow_next(&from, value);
                    core.go(next);
                }
                _ => {}
            },
            // `fe_charselect_event` (`0x181858`).
            Kind::CharSelect { player } => {
                let p = usize::from(*player);
                let character = MENU_ORDER.get(value as usize).copied();
                match event {
                    // Focus: the item shown, the stats, the slot's
                    // character set and committed.
                    1 => {
                        screen.elements[element].set(flag::VISIBLE, true);
                        if let Some(c) = character {
                            core.show_stats(screen, c);
                            core.setup.characters[p] = c;
                        }
                    }
                    2 => screen.elements[element].set(flag::VISIBLE, false),
                    // Chosen: the same, the view told to celebrate (not
                    // ported), the player's pads; the flow's next.
                    5 => {
                        if let Some(c) = character {
                            core.setup.characters[p] = c;
                        }
                        let next = core.flow_next(&from, value);
                        core.go(next);
                    }
                    6 => {
                        let next = core.flow_back(&from);
                        core.go(next);
                    }
                    7 => core.requests.push(Request::Unported("the options (cFEStateOptions)")),
                    8 => core.requests.push(Request::Unported("the profile load (cFEStateProfileLoad)")),
                    _ => {}
                }
            }
            // `fe_charsetup_event` (`0x182CF0`): chosen and back through
            // the flow; Square the options.
            Kind::CharSetup { .. } => match event {
                5 => {
                    let next = core.flow_next(&from, value);
                    core.go(next);
                }
                6 => {
                    let next = core.flow_back(&from);
                    core.go(next);
                }
                7 => core.requests.push(Request::Unported("the options (cFEStateOptions)")),
                _ => {}
            },
            _ => {}
        }
        let _ = ctx;
    }

    /// The menu's question (`+0xA4`): bit 0x100 the item's thread, 1 its
    /// sound.
    fn menu_query(&mut self, _menu: usize, n: u32, _index: u8) -> u32 {
        match self.kind {
            // `0x194A80`: chosen, thread and sound; else the thread.
            Kind::Title { .. } => {
                if n == 6 {
                    0x101
                } else {
                    0x100
                }
            }
            // `0x195320`: chosen, the thread and sound once an item was
            // taken (else the sound alone); misc the thread; else both.
            Kind::MainMenu { chosen, .. } => match n {
                6 if *chosen => 0x101,
                6 => 1,
                9 => 0x100,
                _ => 0x101,
            },
            // `0x182CD8`: misc the thread; else both.
            Kind::CharSetup { .. } => {
                if n == 9 {
                    0x100
                } else {
                    0x101
                }
            }
            // `0x3A5670`.
            _ => 0x101,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Input, Strings};

    fn press(next: bool, dir: Option<usize>) -> Input {
        let mut i = Input { next, ..Input::default() };
        if let Some(d) = dir {
            i.dirs[d] = true;
        }
        i
    }

    /// The path from the title to a Quick Play race: the title waits out
    /// its 300 ticks, Start goes to the main menu, Quick Play to the
    /// character select (Zoe first), Right then Next picks Moby, Continue
    /// starts the race.
    #[test]
    fn retail_title_to_quick_play() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let names = crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL"));
        let mut f = Frontend::new(&ctx, names, 1);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        assert_eq!(f.top(), Some(id::TITLE));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::MAIN_MENU));
        // Quick Play is the first item.
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_SELECT));
        assert_eq!(f.setup_now().mode, 1);
        assert_eq!(f.setup_now().characters[0], 4);
        run(&mut f, 30, press(false, Some(3)));
        assert_eq!(f.setup_now().characters[0], 0);
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_SETUP));
        run(&mut f, 120, press(true, None));
        assert!(f.take_requests().contains(&Request::StartRace));
    }
}
