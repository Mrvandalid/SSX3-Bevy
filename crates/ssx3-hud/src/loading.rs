//! The loading modes between the front end and a race (`docs/code/gameflow.md`,
//! *The modes around a race*; `docs/code/loading.md`, *The load screens*):
//! the mode base's fade (`0x231CC0`–`0x231D50`), the load's progress (the
//! game manager's `+0x38`, an exponential ease: `0x317258`–`0x317328`),
//! the load indicator of PreGameLoad and PreFELoad (`0x231F70`,
//! `0x231FB0`, `0x232868`), and the screens of cGameLoadScreen (`data/ui/gl`,
//! Quick Play's `99QPEvent`, `0x245128`, `0x245208`, `0x245EB0`) and of
//! FELoad (`data/ui/fl`, the hint `101QPMPHints`, `0x245660`, `0x2457F0`, or
//! after a finished event the run's statistics, `100QPStat`, `0x245890`,
//! `0x247478`).
//!
//! Plain logic: the game side (`ssx3-game`'s `ui/loadscreen.rs`) loads the
//! files, draws, and puts the modes in order.

use crate::ui::{self, Ctx, Owner, Screen};
use ssx3_formats::lui::name_hash;

/// The mode base's fade time (gp−0x51B8, gp−0x51B4: 0.2 s) and its step a
/// tick (gp−0x51B0, gp−0x51AC).
const MODE_FADE: f32 = 0.2;
const MODE_STEP: f32 = 0.016_666_668;

/// The mode base (`mode_base_new` `0x231CC0`): `+0x04` the timer, `+0x08`
/// leaving.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ModeBase {
    pub timer: f32,
    pub leaving: bool,
}

impl Default for ModeBase {
    fn default() -> ModeBase {
        ModeBase { timer: MODE_FADE, leaving: false }
    }
}

impl ModeBase {
    /// `mode_base_tick` (`0x231D08`): leaving, the timer up a step (no
    /// bound); else down a step, held at 0.
    pub fn tick(&mut self) {
        if self.leaving {
            self.timer += MODE_STEP;
        } else {
            self.timer -= MODE_STEP;
            if self.timer < 0.0 {
                self.timer = 0.0;
            }
        }
    }

    /// `mode_base_may_leave` (`0x231CE0`): leaving from now; yes once the
    /// timer is back at 0.2.
    pub fn may_leave(&mut self) -> bool {
        self.leaving = true;
        MODE_FADE <= self.timer
    }

    /// `mode_fade_draw` (`0x231D50`): with the timer above 0, a black quad
    /// over the screen at alpha min(timer × 5, 1), drawn before the mode's
    /// own; at 1 the mode draws nothing else.
    pub fn fade(&self) -> f32 {
        if self.timer > 0.0 { (self.timer * 5.0).min(1.0) } else { 0.0 }
    }

    /// The mode's draw stops at the fade's full black.
    pub fn black(&self) -> bool {
        self.fade() >= 1.0
    }
}

/// The load's progress (the game manager's `+0x38`): an exponential ease.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    /// `+0x00`: the value, 0–100, which the screens print.
    pub value: f32,
    /// `+0x04` the target before, `+0x08` the target.
    previous: f32,
    target: f32,
    /// `+0x0C`: the rate.
    rate: f32,
    /// `+0x10`: the tick the target was set at.
    since: u32,
    /// `+0x14` the target again, `+0x18` the value's distance from it then,
    /// `+0x1C` the ease's coefficient.
    end: f32,
    offset: f32,
    k: f32,
}

/// `main_loop`'s rate as a mode starts loading (10.0, `0x316E70`).
pub const PROGRESS_RATE: f32 = 10.0;

/// The tick's length in seconds (the timer's `+0x14`).
const TICK: f32 = 1.0 / 60.0;

impl Progress {
    /// `ease_init` (`0x317258`): the rate, all else 0 (`main_loop` as the
    /// next mode's load starts, with 10).
    pub fn init(rate: f32) -> Progress {
        Progress { rate, ..Progress::default() }
    }

    /// `ease_set_target` (`0x317278`) at tick `now`: from the value, toward
    /// `target` with the coefficient −1.5 ÷ (rate × (target − the target
    /// before) × 0.01). The loads set it (the GameModule's 43.5, 55, 93, 99;
    /// the FEModule's four).
    pub fn set_target(&mut self, target: f32, now: u32) {
        let before = self.target;
        self.previous = before;
        self.offset = self.value - target;
        self.since = now;
        self.target = target;
        self.end = target;
        self.k = -1.5 / (self.rate * (target - before) * 0.01);
    }

    /// `ease_update` (`0x3172C8`, once a frame while the next mode loads):
    /// the target plus the distance × e^(ticks since × tick × k).
    pub fn update(&mut self, now: u32) {
        let t = now.wrapping_sub(self.since) as i32 as f32;
        self.value = self.end + self.offset * (t * TICK * self.k).exp();
    }

    /// `ease_reset` (`0x317328`, as the load is done): value and target 100.
    pub fn reset(&mut self) {
        self.offset = 0.0;
        self.value = 100.0;
        self.end = 100.0;
    }

    /// `loadscreen_may_leave` (`0x231C60`)'s test: the load at 100 %.
    pub fn done(&self) -> bool {
        self.value == 100.0
    }

    /// A call a module's load makes on the progress, at tick `now`.
    pub fn apply(&mut self, call: Ease, now: u32) {
        match call {
            Ease::Init(rate) => *self = Progress::init(rate),
            Ease::Target(target) => self.set_target(target, now),
        }
    }
}

/// What a module's load does to the progress as it goes: `ease_init`
/// (`0x317258`) or `ease_set_target` (`0x317278`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Ease {
    Init(f32),
    Target(f32),
}

/// The GameModule's load (`gamemodule_load`, `0x22EBB8`): the progress's
/// rate, set first, and its targets: at the start, after the riders'
/// manager (`AI`), after the menu font, and before the UI.
pub const GAME_RATE: f32 = 13.2;
pub const GAME_TARGETS: [f32; 4] = [43.5, 55.0, 93.0, 99.0];

/// The FEModule's load (`femodule_load`, `0x1A1EF8`): the rate, set first,
/// and its targets: at the start, after the outfit tables and the strings,
/// after the UI (`data/ui/fe`), and after the anims, the outfit cache, the
/// rider views and the camera.
pub const FE_RATE: f32 = 3.5;
pub const FE_TARGETS: [f32; 4] = [20.0, 50.0, 75.0, 99.0];

/// What `main_loop`'s switch did this pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Step {
    Nothing,
    /// The next mode's load started (the platform's `+0x4C`).
    Load,
    /// The current mode left and the next entered.
    Swap,
}

/// `main_loop`'s mode switch (`0x316C28`, step 2 of each pass, before the
/// ticks), with the load's progress.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Switch {
    /// `+0x58`: 0 idle, 1 loading, 2 waiting for the current mode to let
    /// go.
    pub phase: u8,
    pub progress: Progress,
}

impl Switch {
    /// A pass: in phase 0 with a next mode set, the progress started
    /// (`ease_init`, 10) and the load begun; in phase 1, once the load is
    /// done (the platform's `+0x54`), the progress at 100 (`ease_reset`) and
    /// phase 2, else the progress eased (`ease_update`, tick `now`); in phase
    /// 2, once the current mode may leave (its `+0x24`), the swap.
    pub fn step(&mut self, next: bool, loaded: bool, now: u32, may_leave: impl FnOnce(&Progress) -> bool) -> Step {
        match self.phase {
            0 if next => {
                self.progress = Progress::init(PROGRESS_RATE);
                self.phase = 1;
                Step::Load
            }
            1 => {
                if loaded {
                    self.phase = 2;
                    self.progress.reset();
                } else {
                    self.progress.update(now);
                }
                Step::Nothing
            }
            2 if may_leave(&self.progress) => {
                self.phase = 0;
                Step::Swap
            }
            _ => Step::Nothing,
        }
    }
}

/// The ticks a pass may run (`main_loop`: past 12 in one frame the rest
/// are dropped).
pub const MAX_TICKS: u32 = 12;

/// The load indicator's spin a tick (gp−0x51A8), a turn being 1; its fade a
/// tick in and out (gp−0x5188, gp−0x518C).
const SPIN: f32 = 0.016_666_668;
const INDICATOR_FADE: f32 = 0.083_333_336;

/// The load indicator (the game manager's `+0xA4`): `+0x00` its spin,
/// `+0x04` its alpha.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Indicator {
    pub spin: f32,
    pub alpha: f32,
}

impl Indicator {
    /// PreGameLoad's and PreFELoad's tick (`0x232868`, `0x232940`): the spin
    /// (`0x231F70`, kept in [0, 1)); the alpha up a step to 1, or down to 0
    /// once the mode is leaving (its `+0x04`, set by its may-leave).
    pub fn tick(&mut self, leaving: bool) {
        self.spin += SPIN;
        while self.spin >= 1.0 {
            self.spin -= 1.0;
        }
        if leaving {
            self.alpha -= INDICATOR_FADE;
            if self.alpha < 0.0 {
                self.alpha = 0.0;
            }
        } else {
            self.alpha += INDICATOR_FADE;
            if self.alpha > 1.0 {
                self.alpha = 1.0;
            }
        }
    }

    /// The plain loading modes' may-leave (`0x2326E8`, `0x232720`): once the
    /// indicator has faded out.
    pub fn gone(&self) -> bool {
        self.alpha == 0.0
    }

    /// The indicator's draw (`0x231FB0`): the `load` image (the shape at
    /// `0x47A748` in the executable, the manager's `+0xA0`) as a sprite
    /// centred at (599, 445) (gp−0x51A0, gp−0x519C) in the 640 × 480 space,
    /// reaching (sin(spin × 2π) + 1) × 9 to each side and 18 up and down (a
    /// coin turning), white at the alpha: the centre, the half sizes, the
    /// alpha.
    pub fn sprite(&self) -> ([f32; 2], [f32; 2], f32) {
        let half = ((self.spin * std::f32::consts::TAU).sin() + 1.0) * 9.0;
        ([599.0, 445.0], [half, 18.0], self.alpha)
    }
}

/// What the race's load screen shows of the setup (`0x245EB0`).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EventInfo {
    /// The event (NewRace `0x535608`).
    pub event: u8,
    /// The kind (`0x535610`: 0 race, 1 slope style, 2 big air, 3 half
    /// pipe, 4 free ride, 5 and 6 the challenges).
    pub kind: u8,
    /// The rider's full name (`0x14EE58`: `charDB.dbl`'s `+0x00`).
    pub rider: String,
    /// The rider's level (`stats_average_level`; 1 with the player's rules
    /// word's bit 1, `0x5302B8`).
    pub level: i32,
}

/// The events' course lengths and vertical drops in feet (`0x47B600`,
/// `0x47B648`, copied to the stack by `0x245EB0`), events 0–16.
const COURSE_LENGTH: [i32; 17] = [11155, 11450, 11024, 12664, 11647, 8071, 8150, 6664, 1499, 1447, 1681, 885, 1264, 1049, 10198, 11833, 9906];
const VERTICAL_DROP: [i32; 17] = [6946, 7755, 8316, 8910, 9438, 5115, 5610, 6105, 2805, 3465, 4224, 594, 825, 1023, 8910, 9405, 9966];

/// The events' level of play (the event record's `+0x60`, `0x144D18`: 0
/// beginner, 1 intermediate, 2 expert), events 0–16.
const EVENT_LEVEL: [u8; 17] = [0, 0, 1, 2, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2];

/// The race's load screen in Quick Play (`cGameLoadState`, vtable
/// `0x47C468`) and the hint on the way back (`cFELoadHintState`, vtable
/// `0x47C1F8`), each a UI state of one screen on its own engine.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LoadScreen {
    pub screen: Screen,
    /// `102MPMatch`'s players, shown again by the first transition in
    /// (`gameload_state_transition_in` `0x245208` with its state entering
    /// again), after the screen's first tick has run its thread's frame 0.
    mp: Option<Box<MpPlayers>>,
}

/// `102MPMatch`'s two players and their pictures.
type MpPlayers = ([MpPlayer; 2], [Option<u16>; 2]);

/// An owner that hears nothing (the loading states take no input).
struct Quiet;

impl Owner for Quiet {
    fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}

    fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
        0
    }
}

fn string(ctx: &Ctx, key: &str) -> String {
    ctx.strings.get(name_hash(key)).unwrap_or_default().to_string()
}

/// `wstr_sprintf`'s one `%d`.
fn with_number(format: &str, n: i32) -> String {
    format.replacen("%d", &n.to_string(), 1)
}

impl LoadScreen {
    /// cGameLoadState's setup (`0x245128`): outside Multiplayer the screen
    /// `99QPEvent` with its thread 0, each object as it is made filled by
    /// `0x245EB0` (the `+0x94`); `0x2466C0` acts only in Multiplayer. The
    /// course picture (`gameloadscreen_load_pics`, `courspic.big`) goes to
    /// `map box` as its texture `loaded`.
    pub fn game(ctx: &Ctx, info: &EventInfo, peak: u8, event_name: &str, loaded: Option<u16>) -> Option<LoadScreen> {
        let data = ctx.lui.screen("99QPEvent")?;
        let mut screen = Screen::new(ctx, &data);
        for k in 1..screen.elements.len() {
            game_object(ctx, &mut screen, k, info, peak, event_name, loaded);
        }
        screen.play(0, false);
        Some(LoadScreen { screen, mp: None })
    }

    /// cGameLoadState's setup in Multiplayer (`0x245128`): `102MPMatch` with
    /// its thread 0, each object as it is made filled by
    /// `gameload_mp_object` (`0x245C40`, [`mp_object`]: the location line
    /// and the kind's title; `kind` `0x535610`, `peak`
    /// `newrace_current_peak`), then `gameload_mp_player` (`0x2466C0`) for
    /// players 0 and 1; `pictures` the players' characters' pictures
    /// (`gameloadscreen_load_pics`: `charpic.big|<name>_small_flat.ssh`,
    /// the load screen's `+0x10` and `+0x14`).
    pub fn mp_match(ctx: &Ctx, kind: u8, peak: u8, event_name: &str, players: &[MpPlayer; 2], pictures: [Option<u16>; 2]) -> Option<LoadScreen> {
        let data = ctx.lui.screen("102MPMatch")?;
        let mut screen = Screen::new(ctx, &data);
        for k in 1..screen.elements.len() {
            mp_object(ctx, &mut screen, k, kind, peak, event_name);
        }
        screen.play(0, false);
        for (p, player) in players.iter().enumerate() {
            mp_player(ctx, &mut screen, p, player, pictures[p]);
        }
        Some(LoadScreen { screen, mp: Some(Box::new((players.clone(), pictures))) })
    }

    /// cGameLoadStateConquer's setup (`0x245440`, vtable `0x47C2C8`), World
    /// Circuit's way to the mountain: `110ctrl_load` with its thread 0, the
    /// controller layout of player 0's configuration (`0x147618`: 0 the
    /// default, else the pro) drawn (the elements' `+0x4C`): `CtrlPS2_default`
    /// and `default text`, or `CtrlPS2_pro` and `pro text`. Its transition in
    /// (`0x2455C8`) prints the load into `%` as the others.
    pub fn conquer(ctx: &Ctx, pro: bool) -> Option<LoadScreen> {
        let data = ctx.lui.screen("110ctrl_load")?;
        let mut screen = Screen::new(ctx, &data);
        screen.play(0, false);
        for (name, on) in [("CtrlPS2_default", !pro), ("default text", !pro), ("CtrlPS2_pro", pro), ("pro text", pro)] {
            if let Some(k) = screen.find_name(name) {
                screen.elements[k].set(ui::flag::VISIBLE, on);
            }
        }
        Some(LoadScreen { screen, mp: None })
    }

    /// The lodge's two loading states, each one screen with its thread 0
    /// and the load printed into `%` (`gameload_outlodge_transition_in`
    /// `0x2453A8`, as the others): going out of the lodge to the mountain,
    /// `cGameLoadStateOutLodge` (`gameload_outlodge_setup` `0x245338`,
    /// `118loadoutlodge`; `gameloadscreen_load` when gp−0x1718 is set), or
    /// into it, `cFELoadStateInLodge` (`feload_inlodge_setup` `0x245A60`,
    /// `117loadinlodge`; `feload_load` when the front end resumes at the
    /// lodge, gp−0x172C = 39).
    pub fn lodge(ctx: &Ctx, out: bool) -> Option<LoadScreen> {
        let data = ctx.lui.screen(if out { "118loadoutlodge" } else { "117loadinlodge" })?;
        let mut screen = Screen::new(ctx, &data);
        screen.play(0, false);
        Some(LoadScreen { screen, mp: None })
    }

    /// cFELoadHintState's setup (`0x245660`): `101QPMPHints` with its thread
    /// 0; the hint after `hints` (gp−0x4D8: the next is its + 1, 12 passed
    /// over), its title and body by key (`kT_FEHINTTitle%d`,
    /// `kT_FEHINTDES%d`), the counter moved on mod 15; `Bitmap0000` takes
    /// the rider's picture (`charpic.big`, `0x233518`) as `loaded`.
    pub fn hint(ctx: &Ctx, hints: &mut u8, loaded: Option<u16>) -> Option<LoadScreen> {
        let data = ctx.lui.screen("101QPMPHints")?;
        let mut screen = Screen::new(ctx, &data);
        screen.play(0, false);
        let mut n = *hints + 1;
        if n == 12 {
            *hints += 1;
            n = *hints + 1;
        }
        *hints = (*hints + 1) % 15;
        if let Some(k) = screen.find_name("hint title") {
            screen.set_text_key(k, name_hash(&format!("kT_FEHINTTitle{n}")));
        }
        if let Some(k) = screen.find_name("hint body") {
            screen.set_text_key(k, name_hash(&format!("kT_FEHINTDES{n}")));
        }
        if let Some(k) = screen.find_name("Bitmap0000") {
            set_loaded(&mut screen, k, loaded);
        }
        Some(LoadScreen { screen, mp: None })
    }

    /// cQPStatState's setup (`0x245890`, vtable `0x47C128`): outside
    /// Multiplayer the screen `100QPStat` with its thread 0, each object as
    /// it is made filled by `feload_qpstat_object` (`0x247478`, through
    /// `0x2459E0`) from the run's statistics. `feload_load_pics(…, 2)` loads
    /// pictures only in Multiplayer, so there is none here.
    pub fn qp_stat(ctx: &Ctx, stat: &QpStat) -> Option<LoadScreen> {
        let data = ctx.lui.screen("100QPStat")?;
        let mut screen = Screen::new(ctx, &data);
        for k in 1..screen.elements.len() {
            qp_stat_object(ctx, &mut screen, k, stat);
        }
        screen.play(0, false);
        Some(LoadScreen { screen, mp: None })
    }

    /// cQPStatState's setup in Multiplayer (`0x245890`): `103MPStat` with its
    /// thread 0, then `feload_mpstat_player` (`0x246C88`) for players 0 and
    /// 1 (its objects get nothing of `feload_qpstat_object`: `0x2459E0`
    /// passes it over in Multiplayer); `pictures` the players' characters'
    /// (`feload_load_pics(…, 2)`: `charpic.big|<name>_small_flat.ssh` by
    /// each slot's character, the load screen's `+0x10` and `+0x14`).
    pub fn mp_stat(ctx: &Ctx, players: &[MpStat; 2], pictures: [Option<u16>; 2]) -> Option<LoadScreen> {
        let data = ctx.lui.screen("103MPStat")?;
        let mut screen = Screen::new(ctx, &data);
        screen.play(0, false);
        for (p, player) in players.iter().enumerate() {
            mp_stat_player(ctx, &mut screen, p, player, pictures[p]);
        }
        Some(LoadScreen { screen, mp: None })
    }

    /// A tick: the transition in (`+0x3C`, which never says done, so it
    /// runs each tick: `0x245208` and `0x2457F0` print the load as `%3d%%`
    /// into `%`), then the screen's threads.
    pub fn tick(&mut self, ctx: &Ctx, progress: f32) {
        if let Some(k) = self.screen.find_name("%") {
            self.screen.set_text_raw(k, &format!("{:3}%", progress as i32));
        }
        self.screen.tick(ctx, &mut Quiet);
        // The state's set-up is followed by its screens' tick, then its
        // transition in entering again, which shows the players again.
        if let Some(mp) = self.mp.take() {
            for p in 0..2 {
                mp_player(ctx, &mut self.screen, p, &mp.0[p], mp.1[p]);
            }
        }
    }

    pub fn draw(&mut self, ctx: &Ctx, out: &mut ui::Output) {
        if self.screen.elements[0].is(ui::flag::VISIBLE) {
            self.screen.draw(ctx, out);
        }
    }
}

/// An icon's texture from outside the `.LUI` (`+0x78`, `+0x7C` none), when
/// there is one.
fn set_loaded(screen: &mut Screen, k: usize, loaded: Option<u16>) {
    if loaded.is_none() {
        return;
    }
    if let ui::Data::Icon(icon) = &mut screen.elements[k].data {
        icon.loaded = loaded;
        icon.texture = None;
    }
}

/// What `102MPMatch` shows of a player (`gameload_mp_player`).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MpPlayer {
    /// The slot's character's seven stats as the Stats interface keeps
    /// them (`0x534F38`'s bytes 0–6).
    pub stats: [i32; 7],
    /// `stats_average_level` of the slot's character.
    pub level: i32,
    /// Bit 1 of the slot's rules word (`0x5302B8` + 12 × slot: the
    /// bragging rights' base character).
    pub base: bool,
}

/// The order `gameload_mp_player` shows the stats in (its getters
/// `0x1484E0`, `0x148680`, `0x148410`, `0x148750`, `0x1488F0`, `0x148820`,
/// `0x1485B0` read bytes 1, 3, 0, 4, 6, 5, 2), as the character select's.
const MP_STAT_ORDER: [usize; 7] = [1, 3, 0, 4, 6, 5, 2];

/// `gameload_mp_player` (`0x2466C0(state, player)`, offline): the level in
/// `ranking0<p>` (`%d`; 1 with base character), each stat i (shown, `%d`
/// of `kT_CMNLvNum` with the stat ÷ 5) in `<p + 1>0<i>` and its bar
/// `<p>0<i>pb` (out of 55; every stat 5 with base character), and the
/// character's picture on the icon `<p>`. (Online, or with the session's
/// `0x534534`, the stats come from the network's or are all 40 at level 8:
/// not here.)
fn mp_player(ctx: &Ctx, s: &mut Screen, p: usize, player: &MpPlayer, picture: Option<u16>) {
    let level = if player.base { 1 } else { player.level };
    let stats: [i32; 7] = if player.base { [5; 7] } else { MP_STAT_ORDER.map(|k| player.stats[k]) };
    if let Some(k) = s.find_name(&format!("ranking0{p}")) {
        s.set_text_raw(k, &level.to_string());
    }
    for (i, &v) in stats.iter().enumerate() {
        let (Some(t), Some(bar)) = (s.find_name(&format!("{}0{i}", p + 1)), s.find_name(&format!("{p}{i}pb"))) else { continue };
        s.set_drawn(t, true);
        s.set_text_raw(t, &with_number(&string(ctx, "kT_CMNLvNum"), v / 5));
        s.progress_set_max(bar, 55);
        s.progress_set(bar, v);
    }
    if let Some(k) = s.find_name(&p.to_string()) {
        set_loaded(s, k, picture);
    }
}

/// What `103MPStat` shows of a player (`feload_mpstat_player`): its place,
/// its level, its result and its run's statistics (the Score interface's
/// block for the player's slot, `score_run_stats`, as `score_submit` copied
/// it at the player's finish).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MpStat {
    /// The player's place from 0 (`0x536130` by the player).
    pub place: i32,
    /// `stats_average_level` of the slot's character (offline; 8 with the
    /// session's `0x534534` set online).
    pub level: i32,
    /// The slot's result (`0x536040`): its time in seconds in a race (the
    /// set-up's kind `0x535610` 0 or 5), else its score.
    pub result: MpResult,
    /// `+0x2C`, `+0x28`, `+0x14`, `+0x0C`, `+0x18`, `+0x20`: the riders
    /// knocked down, the wipeouts, the sequences scored, the handplants, the
    /// Ubers, the Uber grinds.
    pub knockdowns: i32,
    pub wipeouts: i32,
    pub tricks: i32,
    pub handplants: i32,
    pub uber_tricks: i32,
    pub uber_grinds: i32,
}

/// A slot's result as `103MPStat` shows it.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum MpResult {
    /// Seconds (the ticks × 1/60, gp−0x5010).
    Time(f32),
    Score(i32),
}

impl Default for MpResult {
    fn default() -> Self {
        MpResult::Time(0.0)
    }
}

/// `feload_mpstat_player` (`0x246C88(state, player)`), offline: the objects
/// named for the player's number p + 1 (`1 Player rank numb`, `1 rank`,
/// `1 time`, `1knockdowns`, `1wipeouts`, `1tricks`, `1handplants`,
/// `1ubertricks`, `1ubergrinds`, the `1` made `2` for player 1): one more
/// than the place (`%d`), the level through `kT_OVRCMNLevelNum`, the result (a time as
/// `ov_time_text` of its whole seconds with the object `Time` drawn, or a
/// score `%d` with `Score` drawn), each statistic `%d`; the picture on the
/// icon `<p>`. Online the slot is swapped for the console's second player
/// (`0x534538` clear with `0x534530` set): not here.
fn mp_stat_player(ctx: &Ctx, s: &mut Screen, p: usize, player: &MpStat, picture: Option<u16>) {
    let n = p + 1;
    fn set(s: &mut Screen, name: String, text: String) {
        if let Some(k) = s.find_name(&name) {
            s.set_text_raw(k, &text);
        }
    }
    set(s, format!("{n} Player rank numb"), (player.place + 1).to_string());
    set(s, format!("{n} rank"), with_number(&string(ctx, "kT_OVRCMNLevelNum"), player.level));
    let (shown, text) = match player.result {
        MpResult::Time(t) => ("Time", crate::overlay::time_text(t as i32)),
        MpResult::Score(v) => ("Score", v.to_string()),
    };
    if let Some(k) = s.find_name(shown) {
        s.set_drawn(k, true);
    }
    set(s, format!("{n} time"), text);
    for (name, v) in [("knockdowns", player.knockdowns), ("wipeouts", player.wipeouts), ("tricks", player.tricks), ("handplants", player.handplants), ("ubertricks", player.uber_tricks), ("ubergrinds", player.uber_grinds)] {
        set(s, format!("{n}{name}"), v.to_string());
    }
    if let Some(k) = s.find_name(&p.to_string()) {
        set_loaded(s, k, picture);
    }
}

/// `gameload_mp_object` (`0x245C40`): an object of `102MPMatch` as it is
/// made, by its name. `Location Text` gets `%s-%S` of the peak's name
/// (`kT_Peak1name`–`3name`) and the event's, emptied past the third peak;
/// the kind's title (0 and 4 `Title Multi Race`, 1 `…SS`, 2 `…BA`, 3
/// `…SP`, 5 and 6 `…BC`) is shown (its `+0x4C` with 1).
fn mp_object(ctx: &Ctx, s: &mut Screen, k: usize, kind: u8, peak: u8, event_name: &str) {
    let hash = s.elements[k].hash;
    if hash == name_hash("Location Text") {
        let text = match peak {
            0..=2 => format!("{}-{event_name}", string(ctx, &format!("kT_Peak{}name", peak + 1))),
            _ => String::new(),
        };
        s.set_text_raw(k, &text);
        return;
    }
    let title = match kind {
        0 | 4 => "Title Multi Race",
        1 => "Title Multi SS",
        2 => "Title Multi BA",
        3 => "Title Multi SP",
        5 | 6 => "Title Multi BC",
        _ => return,
    };
    if hash == name_hash(title) {
        s.set_drawn(k, true);
    }
}

/// `0x245EB0`: an object of `99QPEvent` as it is made, by its name.
fn game_object(ctx: &Ctx, s: &mut Screen, k: usize, info: &EventInfo, peak: u8, event_name: &str, loaded: Option<u16>) {
    let hash = s.elements[k].hash;
    let is = |name: &str| hash == name_hash(name);
    let event = usize::from(info.event);
    // `Location`: the peak's name and the event's, `%s-%S` (empty past
    // the third peak).
    if is("Location") {
        let text = match peak {
            0..=2 => format!("{}-{event_name}", string(ctx, &format!("kT_Peak{}name", peak + 1))),
            _ => String::new(),
        };
        s.set_text_raw(k, &text);
        return;
    }
    // The title of the kind, then its icon, shown (the drawn bit) when the
    // object is the kind's.
    let titles = ["Title Quick Race", "Title Quick SS", "Title Quick BA", "Title Quick SP", "Title Quick Race", "Title Quick BC", "Title Quick BC"];
    let icons = ["et_race", "et_SS", "et_BA", "et_SP", "", "et_TChal", "et_PChal"];
    let kind = usize::from(info.kind);
    if titles.get(kind).is_some_and(|t| is(t)) || icons.get(kind).is_some_and(|t| !t.is_empty() && is(t)) {
        s.set_drawn(k, true);
        return;
    }
    // The event's level of play.
    let level = EVENT_LEVEL.get(event).copied();
    let level_icon = match level {
        Some(0) => Some("ec_beg"),
        Some(1) => Some("ec_inter"),
        Some(2) => Some("ec_expert"),
        _ => None,
    };
    if level_icon.is_some_and(&is) {
        s.set_drawn(k, true);
        return;
    }
    let feet = || string(ctx, "kT_OVRCMNNumberOfFeet");
    if is("vert drop percent") {
        let v = VERTICAL_DROP.get(event).copied().unwrap_or(0);
        s.set_text_raw(k, &with_number(&feet(), v));
    } else if is("cou leng percent") {
        let v = COURSE_LENGTH.get(event).copied().unwrap_or(0);
        s.set_text_raw(k, &with_number(&feet(), v));
    } else if is("rider name") {
        s.set_text_raw(k, &info.rider);
    } else if is("player rank num") {
        s.set_text_raw(k, &with_number(&string(ctx, "kT_OVRCMNLevelNum"), info.level));
    } else if is("map box") {
        set_loaded(s, k, loaded);
    }
}

/// What `100QPStat` shows (`feload_qpstat_object`): the first used slot's
/// character's full name and level, and the Score interface's run
/// statistics for it (`0x1552E0`: `+0x20` + profile × 0xB0, as
/// `score_submit` copied them from the trick object at the finish).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct QpStat {
    /// `0x14EE58`: `charDB.dbl`'s `+0x00`.
    pub rider: String,
    /// `stats_average_level` of the slot's character.
    pub level: i32,
    /// `+0x2C`, `+0x28`, `+0x18`, `+0x20`, `+0x0C`: the riders knocked
    /// down, the wipeouts, the Ubers, the Uber grinds, the handplants.
    pub knockdowns: i32,
    pub wipeouts: i32,
    pub uber_tricks: i32,
    pub uber_grinds: i32,
    pub handplants: i32,
    /// `+0x48`: the seconds tricks were held.
    pub grab_time: f32,
    /// `+0x88`: the longest combo.
    pub best_combo: i32,
}

/// `feload_qpstat_object` (`0x247478`): an object of `100QPStat` as it is
/// made, by its name; each number `%d` (`0x4A2588`), the level through
/// `kT_OVRCMNLevelNum`, the grab time `%02.0f:%02.0f` of its whole
/// seconds' minutes and seconds (the float truncated, then ÷ and mod 60).
/// The texts go in through `0x3A09E0` (the key cleared, the lines set),
/// the grab time through `ui_text_set_raw`.
fn qp_stat_object(ctx: &Ctx, s: &mut Screen, k: usize, stat: &QpStat) {
    let hash = s.elements[k].hash;
    let is = |name: &str| hash == name_hash(name);
    let number = match () {
        _ if is("results_rider") => {
            s.set_text_raw(k, &stat.rider);
            return;
        }
        _ if is("results_ranking") => {
            s.set_text_raw(k, &with_number(&string(ctx, "kT_OVRCMNLevelNum"), stat.level));
            return;
        }
        _ if is("results_knockdown") => stat.knockdowns,
        _ if is("results_wipeouts") => stat.wipeouts,
        _ if is("results_ubertricks") => stat.uber_tricks,
        _ if is("results_ubergrinds") => stat.uber_grinds,
        _ if is("results_handplants") => stat.handplants,
        _ if is("results_grabtime") => {
            s.set_text_raw(k, &grab_time_text(stat.grab_time));
            return;
        }
        _ if is("results_best combo") => stat.best_combo,
        _ => return,
    };
    s.set_text_raw(k, &number.to_string());
}

/// The grab time's text: the seconds truncated, their minutes and the
/// seconds left, each `%02.0f`.
pub fn grab_time_text(seconds: f32) -> String {
    let whole = seconds as i32;
    format!("{:02}:{:02}", whole / 60, whole % 60)
}

/// The hint counter's start (gp−0x4D8, 0 in the image).
pub const FIRST_HINTS: u8 = 0;

/// The course picture's name in `courspic.big` (`0x442550`: events past 16
/// take the first's), `|%s.ssh`.
pub fn course_picture(event: u8) -> &'static str {
    let event = if event > 16 { 0 } else { event };
    crate::eventselect::EVENTS[usize::from(event)].1
}

/// The characters' names in `charpic.big` (`0x442528`) and the hint's
/// suffix (gp−0x5D8): `|<name>_flat.ssh`.
pub const CHARACTER_PICTURES: [&str; 10] = ["moby", "kaori", "allegra", "mac", "zoe", "griff", "elise", "nate", "psymon", "viggo"];

/// The characters' full names (`charDB.dbl`, ten records of 0x88 bytes,
/// the name at `+0x00`, 32 bytes: `0x14EE58` for a character 0–9).
pub fn full_names(chardb: &[u8]) -> Vec<String> {
    chardb.chunks_exact(0x88).map(|r| String::from_utf8_lossy(r[..0x20].split(|&c| c == 0).next().unwrap_or(&[])).into_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mode run for a while takes 12 ticks to leave.
    #[test]
    fn mode_base_leaves_in_twelve_ticks() {
        let mut m = ModeBase::default();
        for _ in 0..30 {
            m.tick();
        }
        assert_eq!(m.timer, 0.0);
        let mut ticks = 0;
        while !m.may_leave() {
            m.tick();
            ticks += 1;
        }
        assert_eq!(ticks, 12);
    }

    /// The indicator fades in a step a tick and out again to exactly 0.
    #[test]
    fn indicator_fades() {
        let mut i = Indicator::default();
        for _ in 0..3 {
            i.tick(false);
        }
        let mut ticks = 0;
        while !i.gone() {
            i.tick(true);
            ticks += 1;
        }
        assert_eq!(ticks, 3);
    }

    /// The retail `FL.LUI`'s `100QPStat` takes the run's statistics by its
    /// objects' names.
    #[test]
    fn retail_qp_stat_fills_its_objects() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FL.LUI")).unwrap();
        let strings = ui::Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let stat = QpStat { rider: "Zoe Payne".into(), level: 1, wipeouts: 7, grab_time: 16.6, best_combo: 5, ..QpStat::default() };
        let s = LoadScreen::qp_stat(&ctx, &stat).expect("100QPStat").screen;
        let text = |name: &str| {
            let k = s.find_name(name).unwrap_or_else(|| panic!("{name}"));
            match &s.elements[k].data {
                ui::Data::Text(t) => String::from_utf16_lossy(&t.lines.concat()),
                _ => panic!("{name} isn't a text"),
            }
        };
        assert_eq!(text("results_wipeouts"), "7");
        assert_eq!(text("results_grabtime"), "00:16");
        assert_eq!(text("results_best combo"), "5");
    }

    /// The retail `FL.LUI`'s `103MPStat` takes both players' places, times
    /// and statistics by their objects' names.
    #[test]
    fn retail_mp_stat_fills_both_players() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FL.LUI")).unwrap();
        let strings = ui::Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/OVAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let players = [
            MpStat { place: 1, level: 3, result: MpResult::Time(125.5), wipeouts: 4, tricks: 9, ..MpStat::default() },
            MpStat { place: 0, level: 1, result: MpResult::Time(119.0), knockdowns: 2, uber_grinds: 1, ..MpStat::default() },
        ];
        let s = LoadScreen::mp_stat(&ctx, &players, [None; 2]).expect("103MPStat").screen;
        let text = |name: &str| {
            let k = s.find_name(name).unwrap_or_else(|| panic!("{name}"));
            match &s.elements[k].data {
                ui::Data::Text(t) => String::from_utf16_lossy(&t.lines.concat()),
                _ => panic!("{name} isn't a text"),
            }
        };
        assert_eq!(text("1 Player rank numb"), "2");
        assert_eq!(text("2 Player rank numb"), "1");
        assert_eq!(text("1 time"), "02:05");
        assert_eq!(text("2 time"), "01:59");
        assert_eq!((text("1wipeouts"), text("1tricks")), ("4".to_string(), "9".to_string()));
        assert_eq!((text("2knockdowns"), text("2ubergrinds")), ("2".to_string(), "1".to_string()));
    }

    /// The retail `GL.LUI`'s `102MPMatch` in a slope style on peak 1
    /// (`gameload_mp_object`): the location line, and the kind's title the
    /// only one drawn.
    #[test]
    fn retail_mp_match_fills_location_and_title() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/GL.LUI")).unwrap();
        let strings = ui::Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let l = LoadScreen::mp_match(&ctx, 1, 0, "R&B", &Default::default(), [None; 2]).expect("102MPMatch");
        let s = &l.screen;
        let k = s.find_name("Location Text").expect("Location Text");
        let ui::Data::Text(t) = &s.elements[k].data else { panic!("Location Text isn't a text") };
        let text = String::from_utf16_lossy(&t.lines.concat());
        assert!(text.ends_with("-R&B") && text.len() > 4, "{text}");
        let drawn = |name: &str| s.find_name(name).map(|k| s.elements[k].is(ui::flag::VISIBLE));
        assert_eq!(drawn("Title Multi SS"), Some(true));
        assert_eq!(drawn("Title Multi Race"), Some(false));
    }

    /// The retail `GL.LUI`'s `110ctrl_load`: the default controller layout
    /// drawn, the pro one not.
    #[test]
    fn retail_conquer_shows_the_default_layout() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/GL.LUI")).unwrap();
        let strings = ui::Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let mut l = LoadScreen::conquer(&ctx, false).expect("110ctrl_load");
        l.tick(&ctx, 43.5);
        let s = &l.screen;
        let drawn = |name: &str| s.find_name(name).map(|k| s.elements[k].is(ui::flag::VISIBLE));
        assert_eq!(drawn("CtrlPS2_default"), Some(true));
        assert_eq!(drawn("CtrlPS2_pro"), Some(false));
        let mut out = ui::Output::default();
        l.draw(&ctx, &mut out);
        assert!(out.quads().count() > 0);
    }

    #[test]
    fn grab_time_is_minutes_and_seconds() {
        assert_eq!(grab_time_text(16.617), "00:16");
        assert_eq!(grab_time_text(125.9), "02:05");
    }

    #[test]
    fn hints_skip_twelve() {
        let mut h = 10;
        let s = |h: &mut u8| {
            let mut n = *h + 1;
            if n == 12 {
                *h += 1;
                n = *h + 1;
            }
            *h = (*h + 1) % 15;
            n
        };
        assert_eq!([s(&mut h), s(&mut h), s(&mut h), s(&mut h)], [11, 13, 14, 15]);
        assert_eq!(s(&mut h), 1);
    }

    #[test]
    fn progress_eases_and_resets() {
        let mut p = Progress::init(PROGRESS_RATE);
        p.set_target(43.5, 0);
        p.update(0);
        assert_eq!(p.value, 0.0);
        p.update(600);
        assert!(p.value > 40.0 && p.value < 43.5);
        p.reset();
        assert!(p.done());
    }
}
