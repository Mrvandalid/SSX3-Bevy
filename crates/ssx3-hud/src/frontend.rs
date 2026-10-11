//! The front end's path from the title to a Quick Play race
//! (`docs/code/frontend.md`): the FEModule's states on the UI engine's
//! stack, drawn from `FE.LUI` with the screen code of [`crate::ui`]; the
//! flow between them (`FEUICustom`: `fe_flow_next` `0x1A0868`,
//! `fe_flow_back` `0x1A16F8`); and the race setup they fill in (the back
//! end's NewRace and NewPlayer, as far as this path writes them).
//!
//! Ported: the background (`snowanim`) and the transition (`transition`,
//! `whitefade`) residents; the title (`06title`), the main menu
//! (`07main_men`), the character select (`08sel_char`), the character
//! setup (`09set_char`), the event select (`Map`, [`crate::eventselect`])
//! and the rules (`11my_rules`); the menu memory. What the states would
//! open that isn't ported (the options, the shop, the rider details,
//! online, movies) comes back as [`Request::Unported`] and nothing is
//! pushed (`docs/deviations.md`, *The front end*).

use crate::charequip;
use crate::eventselect::{self, Map};
use crate::fe_async::AsyncTextures;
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
/// The stats' bars' maximum (`0x181C40`: 0x37).
const STAT_MAX: i32 = 55;

/// The state ids (`+0x0C`) this module has.
pub mod id {
    pub const TITLE: u32 = 0;
    pub const MAIN_MENU: u32 = 2;
    pub const CHAR_SELECT: u32 = 9;
    pub const CHAR_SETUP: u32 = 12;
    pub const CHAR_EQUIP: u32 = 14;
    pub const EVENT_SELECT: u32 = 19;
    pub const RULES: u32 = 20;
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
    /// `+0x4A` (`0x535612`): the event's type (0 race, 1 slope style, 2 half
    /// pipe, 3 big air, 4 rival time, 5 rival points), which picks the
    /// rules offered.
    pub event_type: u8,
    /// The rules chosen (the 32 bytes at `0x5302B8`).
    pub rules: Rules,
    /// `+0x40` (`0x535608`): the event (`eventselect::EVENTS`: 0–16 the
    /// courses, 17–21 the stations), written by the event select.
    pub event: u8,
    /// `+0x48` (`0x535610`): the kind (0 race, 1 slope style, 2 big air, 3
    /// half pipe, 4 free ride, 5 time challenge, 6 points challenge).
    pub kind: u8,
}

impl Default for Setup {
    fn default() -> Setup {
        Setup { mode: 0, characters: [4, 4], pads: [0, 1], online: false, circuit: false, event_type: 0, rules: Rules::default(), event: 0, kind: 0 }
    }
}

impl Setup {
    /// The event's code (its record's `+0x34`, `ARA1`): the name of its
    /// section (`ssx3_formats::world::sections`) and of its location in the
    /// stream index (`bam.sdb`), which is how the race finds its course.
    pub fn course(&self) -> &'static str {
        eventselect::EVENTS.get(usize::from(self.event)).map_or("", |e| e.1)
    }

    /// The event's name (its record's `+0x04`).
    pub fn event_name(&self) -> &'static str {
        eventselect::event_name(self.event)
    }

    /// The event's peak (its record's `+0x54`, 0–2).
    pub fn peak(&self) -> u8 {
        eventselect::EVENTS.get(usize::from(self.event)).map_or(0, |e| e.2)
    }

    /// The map's choice written into NewRace in its mode 1 (`map_event`,
    /// `0x2018F0`, over the race: the standings' Next Event): the event
    /// (`0x535608`), its kind and type; the 32 bytes of rules at
    /// `0x5302B8` cleared when the kind changed.
    pub fn choose(&mut self, c: eventselect::Chosen) {
        if c.kind != self.kind {
            self.rules = Rules::default();
        }
        self.event = c.event;
        self.kind = c.kind;
        self.event_type = c.event_type;
    }
}

/// The rules of the 32 bytes at `0x5302B8` (cleared by the main menu's
/// setup, the rules' setup and their back) that the rules screen sets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rules {
    /// `0x5302B8`: bit 3 Start Event Full Boost, bit 4 No Uber Tricks, bit
    /// 5 Leak Adrenaline (the bragging rights' record's bits).
    pub flags: u32,
    /// `0x5302D0`: bit 0 Unlimited Boost, 1 No Uber Rails, 2 Super AI, 3 No
    /// Boost, 4 KO Boost Only, 5 No Knockdowns, 6 Multipliers, 7 No Point
    /// Icons, 8 Power-ups, 9 No Checkpoints.
    pub race: u32,
    /// `0x5302D4`: Head Start, in seconds (negative for the AI's).
    pub head_start: i32,
}

/// Where each rule (1–14) lives: in `flags` (true) or `race`, and its bit;
/// Head Start (2) is a word of its own.
fn rule_bit(rule: u8) -> Option<(bool, u32)> {
    Some(match rule {
        1 => (false, 2),
        3 => (true, 3),
        4 => (false, 0),
        5 => (false, 3),
        6 => (false, 4),
        7 => (true, 4),
        8 => (false, 1),
        9 => (false, 5),
        10 => (false, 6),
        11 => (false, 7),
        12 => (false, 8),
        13 => (false, 9),
        14 => (true, 5),
        _ => return None,
    })
}

impl Rules {
    /// `0x192278`: a rule's value (its bit, or Head Start's word; −1 for
    /// none).
    pub fn get(&self, rule: u8) -> i32 {
        if rule == 2 {
            return self.head_start;
        }
        match rule_bit(rule) {
            Some((true, b)) => ((self.flags >> b) & 1) as i32,
            Some((false, b)) => ((self.race >> b) & 1) as i32,
            None => -1,
        }
    }

    /// `fe_rules_set` (`0x1920C0`): a rule's bit to the value's bit 0, or
    /// Head Start's word to the value.
    pub fn set(&mut self, rule: u8, value: i32) {
        if rule == 2 {
            self.head_start = value;
            return;
        }
        let Some((flags, b)) = rule_bit(rule) else { return };
        let word = if flags { &mut self.flags } else { &mut self.race };
        *word = (*word & !(1 << b)) | (((value & 1) as u32) << b);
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
    /// The outfit shop changed a character's record in the player's
    /// profile (`outfit_equip`, `outfit_commit`): its states (item id,
    /// flags) to be written.
    Outfit { player: u8, character: u8, states: Vec<(i16, u16)> },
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
    /// `cFEStateCharEquip` (vtable `0x46A188`), equipping.
    CharEquip(Box<charequip::Equip>),
    /// `cFEStateRuleSelect` (vtable `0x46ACD0`, 0x60 bytes): `+0x48` the
    /// rules offered (`+0x50` their count), `+0x51` a count per rule of
    /// the rules greying it out.
    Rules { list: &'static [u8], greyed: [i8; 15] },
    /// `cFEStateEventSelect` (vtable `0x46B968`, 0x33C bytes): `+0x40` the
    /// `Map` screen, `+0x48` the map object (made by the setup).
    EventSelect { map: Option<Box<Map>> },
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
            Kind::CharEquip(_) => id::CHAR_EQUIP,
            Kind::Rules { .. } => id::RULES,
            Kind::EventSelect { .. } => id::EVENT_SELECT,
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
    /// The map's globals (gp−0xB5C…gp−0xB4C).
    map: eventselect::Globals,
    /// What the career opens on the map (a new career's).
    career: eventselect::Career,
    /// The async loader (the FEModule's `+0x11C`).
    textures: AsyncTextures,
    /// Each character's last place on the mountain (its record's `+0x27C`),
    /// none on a new career (`+0x000` set): where World Circuit starts.
    last_places: [Option<u8>; 10],
    /// The player's outfits and money, which the outfit shop reads and
    /// changes.
    wardrobe: charequip::Wardrobe,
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
            map: eventselect::Globals::default(),
            career: eventselect::Career::default(),
            textures: AsyncTextures::default(),
            last_places: [None; 10],
            wardrobe: charequip::Wardrobe::default(),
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

    /// The FEModule loaded and entered again when a race is left
    /// (`race_leave` → PreFELoad; `femodule_enter`, `femodule_first_state`):
    /// the residents anew, the menu memory reset and the title (where the
    /// front end resumes after Quick Play: gp−0x172C is 0). The back end's
    /// setup and its rules (cleared only on the first enter), the stats and
    /// the title's wait (once per boot) are kept.
    pub fn reenter(&self, ctx: &Ctx) -> Frontend {
        let mut fe = Frontend::new(ctx, self.core.names.clone(), self.core.pads);
        fe.core.setup = self.core.setup.clone();
        fe.core.stats = self.core.stats;
        fe.core.title_wait = self.core.title_wait;
        fe.core.last_places = self.core.last_places;
        fe.core.wardrobe = self.core.wardrobe.clone();
        fe
    }

    /// The player's outfits (the profile's records' states) and money,
    /// which the outfit shop shows and changes ([`Request::Outfit`]).
    pub fn set_wardrobe(&mut self, w: charequip::Wardrobe) {
        self.core.wardrobe = w;
    }

    /// The career's last places by character (the character save's
    /// `+0x27C`, none for a new career), which World Circuit starts from.
    pub fn set_last_places(&mut self, places: [Option<u8>; 10]) {
        self.core.last_places = places;
    }

    /// The race setup.
    pub fn setup_now(&self) -> &Setup {
        &self.core.setup
    }

    /// The race setup as the race left it (the back end's, which the map
    /// over a race writes too: `Setup::choose`).
    pub fn set_setup(&mut self, setup: Setup) {
        self.core.setup = setup;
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
        // After the UI: the async loader (`fe_async_tick`, `0x1A3A28`).
        self.core.textures.tick();
    }

    /// The async loader's files to upload (`|<name>.ssh` in
    /// `data/ui/mapgfx.big`) under their ids, and the ids given back, since
    /// last taken.
    pub fn take_textures(&mut self) -> (Vec<(u16, String)>, Vec<u16>) {
        (self.core.textures.take_loads(), self.core.textures.take_frees())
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
                    // `+0x5C` end: the menu memory kept; then `+0x2C` exit
                    // (the map's `0x200B38`: its slot given back).
                    self.end(&s);
                    if matches!(s.kind, Kind::EventSelect { .. }) {
                        self.map_screen(ctx, &mut s, |m, _, _, _| {
                            m.exit();
                            0
                        });
                    }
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
            self.object_made(ctx, &mut s.kind, &mut screen, k);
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
                self.core.setup.rules = Rules::default();
                self.load(ctx, s, "07main_men", true);
            }
            // `fe_rules_setup` (`0x191970`): `11my_rules` with its thread;
            // the rules offered by the event's type, none greyed, the rules
            // cleared; the rows shown from the first; `Menu` made to wrap
            // round over the rules (`0x39B2B0`) on the first, the help the
            // first rule's; each row's list box made to run across, and the
            // rows past the last hidden and passed over.
            Kind::Rules { .. } => {
                self.load(ctx, s, "11my_rules", true);
                let list = rule_list(self.core.setup.event_type);
                s.kind = Kind::Rules { list, greyed: [0; 15] };
                self.core.setup.rules = Rules::default();
                let rules = self.core.setup.rules;
                let Some(mut screen) = s.screens.first().cloned() else { return };
                rules_show(ctx, &mut screen, list, &rules, &[0; 15], 0);
                if let Some(m) = screen.find_name("Menu") {
                    screen.elements[m].set(flag::WRAP, true);
                    screen.menu_set_count(m, list.len() as u8);
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    screen.menu_select(ctx, &mut owner, m, 0);
                    if let (Some(k), Some(&first)) = (screen.find_name("rule help"), list.first()) {
                        screen.set_text_key(k, name_hash(RULE_HELP[usize::from(first)]));
                    }
                }
                for i in 0..ROWS {
                    if let Some(k) = screen.find_name(&format!("{}b", row_name(i))) {
                        screen.elements[k].set(flag::DOWN, false);
                    }
                    if let Some(k) = screen.find_name(&row_name(i).to_string())
                        && list.len() <= i
                    {
                        screen.set_drawn(k, false);
                        screen.elements[k].set(flag::SKIP, true);
                    }
                }
                s.screens[0] = screen;
            }
            // `fe_eventselect_setup` (`0x1866C8`): `Map` (`+0x40`) and
            // `femap_template`, each with its thread 0; the map's mode
            // gp−0xB5C = 0; the map object's setup (`0x200748`). As `Map` is
            // made, `SP_PeakList` is put on Peak 1 (`0x200A18`, the state's
            // `+0x94`).
            Kind::EventSelect { .. } => {
                self.load(ctx, s, "Map", true);
                self.load(ctx, s, "femap_template", true);
                self.core.map.mode = 0;
                let Some(mut screen) = s.screens.first().cloned() else { return };
                if let Some(k) = screen.find_name("SP_PeakList") {
                    let item = Map::peak_list_item(&self.core.map, self.core.setup.peak());
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    screen.menu_select(ctx, &mut owner, k, item);
                }
                let map = Map::new(ctx, &mut screen, &mut self.core.map, &self.core.career, &mut self.core.textures);
                s.kind = Kind::EventSelect { map: Some(Box::new(map)) };
                {
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    owner.map_do(ctx, &mut screen, |_, _, _, _| 0);
                }
                s.screens[0] = screen;
            }
            // `fe_charselect_setup` (`0x1811B8`): `08sel_char`; the camera
            // and the player's rider view (not ported).
            Kind::CharSelect { .. } => self.load(ctx, s, "08sel_char", true),
            // `0x199278`: `12equ_char` with its thread 0; the rider view's
            // anim and camera and the music's screen 2 (not ported).
            Kind::CharEquip(_) => self.load(ctx, s, "12equ_char", true),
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
    fn object_made(&self, ctx: &Ctx, kind: &mut Kind, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        match kind {
            // `0x199490`.
            Kind::CharEquip(e) => e.object_made(ctx, &self.core.wardrobe, screen, k),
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
            // `0x186798` (`0x200AB8`): entering again, the level shown and
            // filled; not done (the screen's thread says when).
            Kind::EventSelect { .. } => {
                let again = s.again;
                self.map_screen(ctx, s, |m, ctx, sc, g| {
                    m.transition_in(ctx, sc, g, again);
                    0
                });
                false
            }
            // `0x3A5600`: not done.
            _ => false,
        }
    }

    /// The map's routine on the `Map` screen (the state's first).
    fn map_screen(&mut self, ctx: &Ctx, s: &mut State, f: impl FnOnce(&mut Map, &Ctx, &mut Screen, &mut eventselect::Globals) -> u32) -> u32 {
        let Some(mut screen) = s.screens.first().cloned() else { return 0 };
        let r = FeOwner { core: &mut self.core, kind: &mut s.kind }.map_do(ctx, &mut screen, f);
        s.screens[0] = screen;
        r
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
                // `0x1993D8`: the shop's start, the rows filled and the
                // first selected (`fe_state_start_restore_menu` after it
                // finds no `Menu`).
                Kind::CharEquip(_) => {
                    let select = match &mut *owner.kind {
                        Kind::CharEquip(e) => e.start(ctx, &owner.core.wardrobe, &mut screen),
                        _ => None,
                    };
                    if let (Some(i), Some(m)) = (select, screen.find_name("MnuGroups")) {
                        screen.menu_select(ctx, &mut owner, m, i);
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
            // `0x1867B8`: after it, the map's start (`0x200B08`): the level
            // shown, its menu the only one active.
            if matches!(owner.kind, Kind::EventSelect { .. }) {
                owner.map_do(ctx, &mut screen, |m, ctx, sc, g| {
                    m.start(ctx, sc, g);
                    0
                });
            }
        }
        s.screens[0] = screen;
    }

    /// The end (`+0x5C`, `fe_state_end_save_menu` `0x186618`): the item
    /// `Menu` is on kept for the state's id.
    fn end(&mut self, s: &State) {
        if !matches!(s.kind, Kind::Title { .. } | Kind::MainMenu { .. } | Kind::CharSelect { .. } | Kind::CharSetup { .. } | Kind::Rules { .. }) {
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
            // `0x199970`.
            Kind::CharEquip(e) => {
                if let Some(screen) = s.screens.first_mut() {
                    e.update(screen);
                }
            }
            _ => {}
        }
        // `0x186A48`: the map's `0x202870`.
        if matches!(s.kind, Kind::EventSelect { .. }) {
            self.map_screen(ctx, s, |m, _, sc, g| {
                m.update(sc, g);
                0
            });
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
                ui::element_input(ctx, &mut screen, &mut owner, 0, input)
            };
            s.screens[k] = screen;
            if let Some(sound) = took {
                if sound != 0 {
                    self.core.sounds.push(sound);
                }
                break;
            }
        }
        // `+0x4C` after any button (`0x186A08`: the map's `0x2027B8`, which
        // asks the input for Up and Down, `+0x8C` and `+0x94`).
        if matches!(s.kind, Kind::EventSelect { .. }) {
            let up_down = input.dirs[0] || input.dirs[1];
            self.map_screen(ctx, s, |m, ctx, sc, g| {
                m.after_input(ctx, sc, g, up_down);
                0
            });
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
                    // World Circuit: free ride (kind 4, type 12) from the
                    // character's last place (its record's `+0x27C`,
                    // `0x146D98`), or Happiness (14) on a new career (its
                    // `+0x000`); NewRace's gp−0x1F38 = 1, committed;
                    // gp−0x1714 = 1; and the game starts (PreGameLoad).
                    0 => {
                        let c = usize::from(self.setup.characters[usize::from(*player)]).min(9);
                        self.setup.kind = 4;
                        self.setup.event_type = 12;
                        self.setup.event = self.last_places[c].unwrap_or(14);
                        Next::Game
                    }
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
                        // = 0).
                        0 | 1 => self.event_select(),
                        2 if *player == 0 => Next::State(Kind::CharSelect { player: 1 }),
                        2 if !self.setup.circuit => self.event_select(),
                        2 => Next::Unported("the multiplayer circuit (cFEStateMPCircuit)"),
                        _ => Next::Nothing,
                    }
                }
                // The outfit shop, equipping (`fe_charequip_new(…, player,
                // 0, 0)`): the slot's character.
                1 => {
                    let c = self.setup.characters[usize::from(*player)].min(9);
                    Next::State(Kind::CharEquip(Box::new(charequip::Equip::new(*player, c, &mut self.wardrobe))))
                }
                2 => Next::Unported("the rider details (cFEStateRiderDetail)"),
                3 => Next::Unported("the audio options (cFEStateAudioOptions)"),
                _ => Next::Unported("the radio (cFEStateRequestLine)"),
            },
            // 19: Multiplayer's bragging rights, else the rules.
            Kind::EventSelect { .. } => {
                if self.setup.mode == 2 {
                    Next::Unported("the bragging rights (cFEStateBraggingRights)")
                } else {
                    Next::State(Kind::Rules { list: &[], greyed: [0; 15] })
                }
            }
            // 20: `cPreGameLoadScreen`, the race starts.
            Kind::Rules { .. } => Next::Game,
            _ => Next::Nothing,
        }
    }

    /// The event select from the character setup: Peak 1 (gp−0xB4C = 1),
    /// the front end's map (gp−0xB5C = 0), not come back to (gp−0xB58 =
    /// 0).
    fn event_select(&mut self) -> Next {
        self.map.peak = 1;
        self.map.mode = 0;
        self.map.back = false;
        Next::State(Kind::EventSelect { map: None })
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
            // 14: the character setup (outside the lodge).
            Kind::CharEquip(e) => Next::State(Kind::CharSetup { player: e.player }),
            // 19: the character setup (player 1's in Multiplayer).
            Kind::EventSelect { .. } => Next::State(Kind::CharSetup { player: u8::from(self.setup.mode == 2) }),
            // 20: the event select, come back to (gp−0xB58 = 1, gp−0xB5C =
            // 0).
            Kind::Rules { .. } => {
                self.map.back = true;
                self.map.mode = 0;
                Next::State(Kind::EventSelect { map: None })
            }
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

    /// `fe_charselect_show_stats` (`0x181C40`): for each stat whose text
    /// `NumAttr0`–`6` and bar `0pb`–`6pb` both exist, the text shown with
    /// the stat × 0.2 (`%.1f`) and the bar out of 55 at the stat (at least
    /// 0); `NumAttrOver` the sum, less its remainder by 5, × 1/35, and the
    /// `overall` bar out of 55 at that sum ÷ 7.
    fn show_stats(&self, screen: &mut Screen, character: u8) {
        let stats = self.stats[usize::from(character).min(9)];
        let mut sum = 0;
        for (i, &v) in stats.iter().enumerate() {
            if let (Some(k), Some(bar)) = (screen.find_name(&format!("NumAttr{i}")), screen.find_name(&format!("{i}pb"))) {
                sum += v;
                screen.elements[k].set(flag::VISIBLE, true);
                screen.set_text_raw(k, &format!("{:.1}", f64::from(v as f32 * STAT_SCALE)));
                screen.progress_set_max(bar, STAT_MAX);
                screen.progress_set(bar, v.max(0));
            }
        }
        sum -= sum % 5;
        if let Some(k) = screen.find_name("NumAttrOver") {
            screen.set_text_raw(k, &format!("{:.1}", f64::from(sum as f32 * OVERALL_SCALE)));
        }
        if let Some(k) = screen.find_name("overall") {
            screen.progress_set_max(k, STAT_MAX);
            screen.progress_set(k, sum / 7);
        }
    }
}

/// The rules screen's rows (`11my_rules`: the pairs `0`–`9`, `a`, each a
/// label `<n>t` and a list box `<n>b`).
const ROWS: usize = 11;

/// A row's name: `0`–`9`, then `a` (the setup's count past 9 is the row
/// plus `X`).
fn row_name(i: usize) -> char {
    if i < 10 { (b'0' + i as u8) as char } else { (b'X' + i as u8 - 1) as char }
}

/// The rules offered by the event's type (`fe_rules_setup`): a race and a
/// rival time challenge `0x440C98` and `0x440CB8`; slope style `0x440CA8`;
/// half pipe, big air and rival points gp−0x1A58, −0x1A60, −0x1A50 (the
/// same eight). Any other type offers none.
fn rule_list(event_type: u8) -> &'static [u8] {
    const RACE: [u8; 11] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 14];
    const SLOPE: [u8; 10] = [0, 3, 4, 5, 7, 8, 10, 11, 13, 14];
    const TRICKS: [u8; 8] = [0, 3, 4, 5, 7, 8, 11, 14];
    match event_type {
        0 | 4 => &RACE,
        1 => &SLOPE,
        2 | 3 | 5 => &TRICKS,
        _ => &[],
    }
}

/// Each rule's kind of choices (`0x440C08`): 0 none (Continue), 1 off/on,
/// 4 the head start's seconds.
const RULE_KIND: [u8; 15] = [0, 1, 4, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];

/// Each rule's label (`0x440C18`).
const RULE_LABEL: [&str; 15] = [
    "kT_CMNContinue",
    "kT_11SuperAI",
    "kT_11HeadStart",
    "kT_11StartEventFullBoost",
    "kT_OVRCMNUnlimBoost",
    "kT_11NoBoost",
    "kT_11KOBoostOnly",
    "kT_OVRCMNNoUberTrick",
    "kT_OVRCMNNoUberRail",
    "kT_11NoKnockdowns",
    "kT_11Multipliers",
    "kT_OVRCMNNoPtIcons",
    "kT_11PowerUps",
    "kT_OVRCMNNoCheckpoints",
    "kT_OVRCMNLeakAdren",
];

/// Each rule's help (`0x440C58`), shown in `rule help`.
const RULE_HELP: [&str; 15] = [
    "kT_OVRCMNContinueRules",
    "kT_11HELPSuperAI",
    "kT_11HELPAIHeadstart",
    "kT_11HELPStartFullBst",
    "kT_11HELPUnlimBoost",
    "kT_11HELPNoBoost",
    "kT_11HELPKOBstOnly",
    "kT_11HELPNoUberTrick",
    "kT_11HELPNoUberRail",
    "kT_11HELPNoKO",
    "kT_11HELPNoMult",
    "kT_11HELPNoPtIcon",
    "kT_11HELPNoPowerUp",
    "kT_11HELPNoCheckpoint",
    "kT_11HELPLeakAdren",
];

/// The rules each rule allows beside it (`0x440CC8`): bit `r − 1` for rule
/// `r`; a rule turned on greys the others out and turns them off.
const RULE_ALLOWS: [u32; 15] = [0xFFFF, 0x3FFF, 0x3FFF, 0x3FE7, 0x1FCB, 0x1FD3, 0x3EE7, 0x3FFF, 0x3FFF, 0x3FDF, 0x3FFF, 0x3FFF, 0x3FFF, 0x3FFF, 0x3FE7];

/// `fe_rules_show` (`0x1913F0`): the rows from rule `first` on: each row
/// with both its list box and its label takes the next rule (until they
/// run out): its label, the list box's value the rule and its choices by
/// the rule's kind (off/on 0/1; the head start 10 s, 5 s, 3 s, off, −3 s,
/// −5 s, −10 s); Continue's list box hidden, the others on the rule's
/// value. Then, with `Menu` on Continue, the arrows hidden and the thread
/// `normal`, else the thread `greyedout`; then the greyed rows.
fn rules_show(ctx: &Ctx, screen: &mut Screen, list: &[u8], rules: &Rules, greyed: &[i8; 15], first: u8) {
    for i in 0..ROWS {
        let c = row_name(i);
        let (Some(lb), Some(label)) = (screen.find_name(&format!("{c}b")), screen.find_name(&format!("{c}t"))) else { continue };
        let at = i + usize::from(first);
        let Some(&rule) = list.get(at) else { break };
        screen.set_text_key(label, name_hash(RULE_LABEL[usize::from(rule)]));
        screen.list_clear(lb);
        screen.elements[lb].value = u32::from(rule);
        match RULE_KIND[usize::from(rule)] {
            1 => {
                screen.list_add_key(ctx, lb, name_hash("kT_CMNOff"), 0);
                screen.list_add_key(ctx, lb, name_hash("kT_CMNOn"), 1);
            }
            4 => {
                screen.list_add_raw(lb, "10s", 10);
                screen.list_add_raw(lb, "5s", 5);
                screen.list_add_raw(lb, "3s", 3);
                screen.list_add_key(ctx, lb, name_hash("kT_CMNOff"), 0);
                screen.list_add_raw(lb, "-3s", -3);
                screen.list_add_raw(lb, "-5s", -5);
                screen.list_add_raw(lb, "-10s", -10);
            }
            _ => {}
        }
        if rule == 0 {
            screen.set_drawn(lb, false);
        } else if let Some(n) = screen.list_find(lb, rules.get(rule)) {
            screen.list_select(lb, n);
        }
    }
    let selected = screen.find_name("Menu").and_then(|m| match &screen.elements[m].data {
        ui::Data::Menu(menu) => Some(menu.selected),
        _ => None,
    });
    let on_continue = selected.and_then(|i| list.get(usize::from(i))) == Some(&0);
    let thread = if on_continue {
        for name in ["arrw_left", "arrw_right"] {
            if let Some(k) = screen.find_name(name) {
                screen.set_drawn(k, false);
            }
        }
        "normal"
    } else {
        "greyedout"
    };
    if let Some(f) = screen.labelled(thread) {
        screen.play(f, true);
    }
    rules_grey(screen, list, greyed);
}

/// `0x1924C0`: each shown row's label and list box greyed (drawn in
/// [`ui::GREYED`] and passed over) while its rule is greyed out, else
/// neither.
fn rules_grey(screen: &mut Screen, list: &[u8], greyed: &[i8; 15]) {
    for i in 0..list.len().min(ROWS) {
        let c = row_name(i);
        let (Some(lb), Some(label)) = (screen.find_name(&format!("{c}b")), screen.find_name(&format!("{c}t"))) else { continue };
        let rule = screen.elements[lb].value as usize;
        let on = greyed.get(rule).is_some_and(|&g| g >= 1);
        for k in [label, lb] {
            screen.set_greyed(k, on);
            screen.elements[k].set(flag::SKIP, on);
        }
    }
}

/// `0x1923B8`: a rule changed: turned off, every rule it doesn't allow is
/// greyed out once less (not below 0); turned on (any value but 0), each
/// is greyed out once more and turned off. Then the greyed rows.
fn rules_conflicts(screen: &mut Screen, list: &[u8], rules: &mut Rules, greyed: &mut [i8; 15], rule: u8, value: i32) {
    let allows = RULE_ALLOWS.get(usize::from(rule)).copied().unwrap_or(0) << 1;
    for r in 1..15u8 {
        if allows & (1 << r) != 0 {
            continue;
        }
        let g = &mut greyed[usize::from(r)];
        if value == 0 {
            *g = g.wrapping_sub(1).max(0);
        } else {
            *g = g.wrapping_add(1);
            rules.set(r, 0);
        }
    }
    rules_grey(screen, list, greyed);
}

/// A state answering its screens' menus (`+0x9C`, `+0xA4`).
struct FeOwner<'a> {
    core: &'a mut Core,
    kind: &'a mut Kind,
}

impl FeOwner<'_> {
    /// A routine of the event select's map on its screen, then the
    /// activations it asked for (with this owner, so the menus' focus
    /// events come back to the map) and its sounds.
    fn map_do(&mut self, ctx: &Ctx, screen: &mut Screen, f: impl FnOnce(&mut Map, &Ctx, &mut Screen, &mut eventselect::Globals) -> u32) -> u32 {
        let Kind::EventSelect { map: Some(m) } = &mut *self.kind else { return 0 };
        m.textures = std::mem::take(&mut self.core.textures);
        let r = f(m, ctx, screen, &mut self.core.map);
        self.core.textures = std::mem::take(&mut m.textures);
        let acts = std::mem::take(&mut m.acts);
        self.core.sounds.append(&mut m.sounds);
        if let Some(c) = m.chosen.take() {
            self.core.setup.event = c.event;
            self.core.setup.kind = c.kind;
            self.core.setup.event_type = c.event_type;
        }
        for (k, on) in acts {
            screen.activate(ctx, self, k, on);
        }
        r
    }

    /// `fe_eventselect_event` (`0x186818`): every event to the map
    /// (`0x2018F0`); when it says done on chosen (5) or back (6): online
    /// the state closes (not ported); else the flow's next (with the item's
    /// value) or back, and with a state from it the transition's message 1,
    /// `TransitionOut` played alongside and the state pushed in place.
    fn eventselect_event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) {
        let value = screen.elements[element].value;
        let done = self.map_do(ctx, screen, |m, ctx, sc, g| m.event(ctx, sc, g, element, event));
        if done != 1 || !matches!(event, 5 | 6) {
            return;
        }
        if self.core.setup.online {
            self.core.requests.push(Request::Unported("the online event select's close"));
            return;
        }
        let from = self.kind.clone();
        let next = if event == 5 { self.core.flow_next(&from, value) } else { self.core.flow_back(&from) };
        if matches!(next, Next::State(_)) {
            self.core.ops.push(Op::Transition(1));
            if let Some(f) = screen.labelled("TransitionOut") {
                screen.play(f, true);
            }
        }
        self.core.go(next);
    }
}

impl Owner for FeOwner<'_> {
    fn element_event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) {
        if matches!(self.kind, Kind::EventSelect { .. }) {
            self.eventselect_event(ctx, screen, element, event);
            return;
        }
        // `fe_charequip_event` (`0x199C60`): a change written to the
        // profile, back from the top through the flow, the item to select
        // after it.
        if let Kind::CharEquip(e) = &mut *self.kind {
            let (done, select) = e.event(ctx, &mut self.core.wardrobe, screen, element, event);
            match done {
                charequip::Done::Changed => {
                    let states = e.states(&self.core.wardrobe);
                    self.core.requests.push(Request::Outfit { player: e.player, character: e.character, states });
                }
                charequip::Done::Leave => {
                    let from = self.kind.clone();
                    let next = self.core.flow_back(&from);
                    self.core.go(next);
                }
                charequip::Done::Stay => {}
            }
            if let (Some(i), Some(m)) = (select, screen.find_name("MnuGroups")) {
                screen.menu_select(ctx, self, m, i);
            }
            return;
        }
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
            // `fe_rules_event` (`0x191CA0`).
            Kind::Rules { list, greyed } => match event {
                // Back: the flow's back, the rules cleared.
                6 => {
                    let next = core.flow_back(&from);
                    core.go(next);
                    core.setup.rules = Rules::default();
                }
                // Chosen on the row whose list box is Continue's (rule 0):
                // the flow's next with the pair's value.
                5 => {
                    let lb = match &screen.elements[element].data {
                        ui::Data::Pair(p) => p.value,
                        _ => None,
                    };
                    if lb.is_some_and(|lb| screen.elements[lb].value == 0) {
                        let next = core.flow_next(&from, value);
                        core.go(next);
                    }
                }
                7 => core.requests.push(Request::Unported("the options (cFEStateOptions)")),
                // A list box's choice changed: its rule set to the choice's
                // value, then the rules it greys out (`0x1923B8`).
                9 => {
                    let rule = value as u8;
                    let v = screen.list_value(element);
                    core.setup.rules.set(rule, v);
                    rules_conflicts(screen, list, &mut core.setup.rules, greyed, rule, v);
                }
                _ => {}
            },
            _ => {}
        }
        let _ = ctx;
    }

    /// The rules' `+0xA4` (`0x191E80`); the others' answers as
    /// [`Owner::menu_query`].
    fn menu_ask(&mut self, ctx: &Ctx, screen: &mut Screen, menu: usize, n: u32, index: u8) -> u32 {
        let (list, greyed) = match &mut *self.kind {
            Kind::Rules { list, greyed } => (*list, *greyed),
            // `0x199F58`.
            Kind::CharEquip(e) => return e.ask(ctx, &self.core.wardrobe, screen, n, index),
            _ => return self.menu_query(menu, n, index),
        };
        match n {
            // The window scrolled: the rows shown from `index`.
            4 => {
                let rules = self.core.setup.rules;
                rules_show(ctx, screen, list, &rules, &greyed, index);
                0x101
            }
            // May it stop on `index`: not while its rule is greyed out.
            // On Continue the arrows hidden and the thread `normal`; on
            // a rule it may, the help, the arrows shown and `greyedout`.
            1 => {
                let rule = list.get(usize::from(index)).copied().unwrap_or(0);
                let ok = greyed[usize::from(rule)] < 1;
                if ok && let Some(k) = screen.find_name("rule help") {
                    screen.set_text_key(k, name_hash(RULE_HELP[usize::from(rule)]));
                }
                let thread = if rule == 0 {
                    Some((false, "normal"))
                } else if ok {
                    Some((true, "greyedout"))
                } else {
                    None
                };
                if let Some((shown, thread)) = thread {
                    for name in ["arrw_left", "arrw_right"] {
                        if let Some(k) = screen.find_name(name) {
                            screen.set_drawn(k, shown);
                        }
                    }
                    if let Some(f) = screen.labelled(thread) {
                        screen.play(f, true);
                    }
                }
                u32::from(ok)
            }
            9 => 0x100,
            _ => 0x101,
        }
    }

    /// The rules' `+0xAC` (`0x191E40`): the pair `0` (the first row) the
    /// thread and the sound, the others the thread.
    fn pair_query(&mut self, screen: &mut Screen, pair: usize, _n: u32) -> u32 {
        if matches!(self.kind, Kind::Rules { .. }) && screen.elements[pair].hash != name_hash("0") { 0x100 } else { 0x101 }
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
            Kind::CharSetup { .. } if n == 9 => 0x100,
            // `0x1869C0` (`0x202780`): chosen, misc and 9 neither (the map
            // plays its own sounds); else both.
            Kind::EventSelect { .. } if matches!(n, 6 | 8 | 9) => 0,
            // `0x3A5670`, and the character setup's other answers.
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
    /// The character setup's Equip Gear: the shop opens on the top
    /// folders; Upper Body, Tops, then Next on the first top puts it on (it
    /// wasn't equipped) and the record's change is asked to be written;
    /// Back twice returns to the top and once more to the character setup.
    #[test]
    fn retail_equip_gear() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let names = crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL"));
        let bolt = ssx3_formats::rider::bolt::parse(&read("DATA/CHAR/BOLTPS2.DAT")).unwrap();
        // Everything owned, the defaults worn.
        let states = (0..10u8)
            .map(|c| {
                let worn: Vec<i16> = bolt.default_outfit(c).iter().map(|i| i.id).collect();
                bolt.items_of(c).map(|i| (i.id, if worn.contains(&i.id) { 0x12 } else { 2 })).collect()
            })
            .collect();
        let mut f = Frontend::new(&ctx, names, 1);
        f.set_wardrobe(charequip::Wardrobe { bolt: Some(std::sync::Arc::new(bolt)), states, money: [0; 10] });
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_SETUP));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_EQUIP));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(true, None));
        run(&mut f, 30, press(true, None));
        f.take_requests();
        run(&mut f, 30, press(true, None));
        let asked = f.take_requests();
        let Some(Request::Outfit { character: 4, states, .. }) = asked.first() else { panic!("{asked:?}") };
        assert!(states.iter().any(|s| s.1 & 0x14 == 0x14));
        run(&mut f, 30, Input { previous: true, ..Input::default() });
        run(&mut f, 30, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::CHAR_EQUIP));
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::CHAR_SETUP));
    }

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
        // The event select: on Peak 1; Peak 2 is shut on a new career
        // (Up is Peak 2: refused).
        assert_eq!(f.top(), Some(id::EVENT_SELECT));
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 30, press(true, None));
        assert_eq!(f.core.map.level, 0);
        assert!(f.take_sounds().contains(&4));
        run(&mut f, 30, press(false, Some(1)));
        // Peak 1, then Freestyle and back, then Race and Metro-City and back
        // up to Snow Jam.
        run(&mut f, 30, press(true, None));
        assert_eq!((f.core.map.level, f.core.map.peak), (1, 0));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(true, None));
        assert_eq!((f.core.map.level, f.core.map.category), (2, 1));
        run(&mut f, 30, Input { previous: true, ..Input::default() });
        assert_eq!(f.core.map.level, 1);
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 30, press(true, None));
        assert_eq!((f.core.map.level, f.core.map.category), (2, 0));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 120, press(true, None));
        assert_eq!((f.setup_now().event, f.setup_now().kind, f.setup_now().event_type), (0, 0, 0));
        assert_eq!(f.setup_now().course(), "ARA1");
        // The rules: a race's eleven, on Continue. Down to Super AI, Right turns it on; Head Start's Left
        // from Off takes 3 s; back up to Continue and Next starts the race.
        assert_eq!(f.top(), Some(id::RULES));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(false, Some(3)));
        assert_eq!(f.setup_now().rules.race, 1 << 2);
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(false, Some(2)));
        assert_eq!(f.setup_now().rules.head_start, 3);
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 120, press(true, None));
        assert!(f.take_requests().contains(&Request::StartRace));
    }

    /// World Circuit (Conquer The Mountain, the second item): the character
    /// select starts the game at once, free riding from the character's last
    /// place, Happiness on a new career.
    #[test]
    fn retail_world_circuit_rides_from_the_last_place() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let mut f = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!((f.top(), f.setup_now().mode), (Some(id::CHAR_SELECT), 0));
        run(&mut f, 120, press(true, None));
        assert!(f.take_requests().contains(&Request::StartRace));
        let s = f.setup_now();
        assert_eq!((s.event, s.kind, s.event_type, s.course()), (14, 4, 12, "ABC1"));
    }

    /// `fe_rules_set` and `0x192278` agree, and a rule turned on turns off
    /// the ones it doesn't allow.
    #[test]
    fn rules_bits() {
        let mut r = Rules::default();
        for rule in 1..15 {
            r.set(rule, 1);
            assert_eq!(r.get(rule), 1, "rule {rule}");
            r.set(rule, 0);
            assert_eq!(r.get(rule), 0);
        }
        r.set(2, -5);
        assert_eq!(r.head_start, -5);
        r.set(14, 1);
        assert_eq!(r.flags, 1 << 5);
        // Unlimited Boost (4) allows neither Start Event Full Boost (3), No
        // Boost (5), KO Boost Only (6) nor Leak Adrenaline (14).
        assert_eq!(RULE_ALLOWS[4] << 1 & (1 << 3 | 1 << 5 | 1 << 6 | 1 << 14), 0);
    }
}
