//! The memory card screens (`docs/code/frontend.md`, *Profiles and the
//! memory card*, read 2026-10-11): the options' save and load menu
//! (`cFEStateOptionsSaveLoad`, id 32, `25saveload`), the device select
//! (`cFEStateOptionsDeviceSelect`, id 33, `120MCselect`: the settings and
//! the replays) and the profile load (`cFEStateProfileLoad`, id 35,
//! `93profile_load`: the profiles), the last two on the memory card base
//! (`fe_memcard_base_new`, `0x1D53F8`; [frontend-online.md], *The memory
//! card dialogs*).
//!
//! The memory card manager (`MCManager`) and the PS2 card device behind it
//! aren't read state by state (`0x23E3D0`–`0x240E08`), so [`Manager`]
//! stands in for them (`docs/deviations.md`, *The front end*): one card,
//! in port 1, always formatted and with room; a job shows its busy message
//! for [`BUSY_TICKS`] and then succeeds, the caller doing it at once on the
//! port's card file ([`Job`]).
//!
//! [frontend-online.md]: ../../../docs/code/frontend-online.md

use crate::ui::{Ctx, Owner, Screen, flag};
use ssx3_formats::lui::name_hash;

/// The base's kind of save (`fe_memcard_bind`'s, `+0x1BC`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bind {
    /// 0: the career profile (`GAM`, six files).
    Profile,
    /// 1: a replay (`REP`, four files).
    Replay,
    /// 2: the options (`SET0001`, one file).
    Settings,
}

impl Bind {
    /// The files a card holds of the kind (the manager's `+0xEC`).
    pub fn files(self) -> usize {
        match self {
            Bind::Profile => 6,
            Bind::Replay => 4,
            Bind::Settings => 1,
        }
    }
}

/// What the card holds, as the device answers for it: its port, and each
/// file's name (the device's `+0x74`: the name it keeps per file, `+0x1F6`,
/// here the profile's name or the options' title) by kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardView {
    pub profiles: [Option<String>; 6],
    pub settings: Option<String>,
    /// The replay files' titles (`mc_set_title`: `kT_MEMFileNameReplay`).
    pub replays: [Option<String>; 4],
}

impl CardView {
    /// The device's `+0x21C(i)`: a file in slot `i` of the kind.
    pub fn file(&self, bind: Bind, i: usize) -> Option<&str> {
        match bind {
            Bind::Profile => self.profiles.get(i).and_then(|f| f.as_deref()),
            Bind::Replay => self.replays.get(i).and_then(|f| f.as_deref()),
            Bind::Settings => self.settings.as_deref().filter(|_| i == 0),
        }
    }
}

/// The work the caller does on the card file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    /// `mc_save_profile` (`0x241178`), or the settings' save
    /// (`save_settings_build`).
    Save { bind: Bind, slot: usize },
    /// `fe_memcard_on_loaded` (`0x1D5F88`): the profile to the back end
    /// (`save_profile_load`), or the options applied (`save_global_load`).
    Load { bind: Bind, slot: usize },
    Delete { bind: Bind, slot: usize },
}

/// How long the stand-in manager holds a job's busy message: the manager's
/// wait in each job (`+0x108` = 60 as a save writes, state 0x11, counted to
/// 0x12's end; as a load reads, 0x20, to 0x22's; a delete's 0x19; read
/// 2026-10-11, `docs/code/gameflow.md`), the device's hops and its own
/// I/O time apart.
pub const BUSY_TICKS: u32 = 60;
/// The memory card ports the manager scans (`mc_port_count` `0x241998`:
/// the device's two, cached at `+0x424`, **capped at 1**): only slot 1;
/// `mc_port_next` and `mc_port_prev` change nothing.
const PORTS: usize = 1;

/// The stand-in for the memory card manager (`MCManager`): the port in use
/// (`+0x428`) and the job running.
#[derive(Debug, Clone, Default)]
pub struct Manager {
    pub port: usize,
    job: Option<(Job, u32)>,
}

impl Manager {
    /// The device's `+0x1B4(port)`: a card in the port (the card file in
    /// port 1).
    pub fn present(&self) -> bool {
        self.port == 0
    }
}

/// A dialog (the base's `fe_memcard_show_dialog`, `0x1D8578`, a
/// `cFEPopupConfirm`): its message, its buttons (`kT_CMNYes`/`kT_CMNNo`,
/// one relabelled, or none while busy) and the one highlighted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialog {
    pub message: String,
    pub buttons: Buttons,
    pub highlight: u8,
    /// The description's `+0x98` (the popup's `+0x2C0`): its update runs
    /// the parent's first (`0x1CA570`), so the manager ticks under it (the
    /// busy message, the overwrite question).
    pub drive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Buttons {
    None,
    Continue,
    YesNo,
}

/// What a memory card state asks of the front end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    /// A dialog shown: pushed as a child.
    Dialog(Dialog),
    /// The open dialog described again (`+0xE4`).
    Redescribe(Dialog),
    /// The open dialog closed (`uistack_close_top(…, 1)`).
    CloseDialog,
    /// A job for the card file.
    Job(Job),
    /// The profile's name asked for (the keyboard popup, as a child).
    Keyboard(String),
    /// The state done (`+0x10C`): the flow's back with this choice, or for
    /// the profile load its own way out.
    Finish(u32),
}

/// The memory card base's fields (`fe_memcard_base_new`, 0x23C bytes).
#[derive(Debug, Clone)]
pub struct Base {
    pub bind: Bind,
    /// `+0x1C0`, the result the update acts on: 0 waiting for the card, 1
    /// ready, 3 saving, 4 deleting, 5 loading, 6 finished.
    pub result: u8,
    /// `+0x214`: the file list's mode (`0x1D94B8`: 1 checking, 2 the list
    /// off, 3 the list).
    pub list: u8,
    /// `+0x1A8`: busy, no choices taken.
    pub busy: bool,
    /// `+0x1D8`: the manager started.
    started: bool,
    /// `+0x19C`: the dialog's step; `+0x218` a dialog open.
    pub step: u32,
    pub dialog: bool,
    /// `+0x1A0`/`+0x1A4`: the keyboard open.
    pub keyboard: bool,
    /// `+0x1C4`: the file chosen.
    pub chosen: usize,
    /// `+0x224`, `+0x220`: the row may be used, its file deleted.
    pub may_use: bool,
    pub may_delete: bool,
    /// `+0x1AC`: done.
    finished: bool,
    /// `+0x1E4`: left by Back.
    pub backed: bool,
    /// `+0x1B4`: a file loaded.
    pub loaded: bool,
    /// `+0x1F0`: an overwrite agreed.
    overwrite: bool,
    /// A dialog closing, and the one to show once it has (the engine
    /// describes the same popup again; the stand-in closes it and opens
    /// the next).
    closing: bool,
    pending: Option<Dialog>,
    pub manager: Manager,
}

impl Base {
    pub fn new(bind: Bind) -> Base {
        Base {
            bind,
            result: 0,
            list: 0,
            busy: false,
            started: false,
            step: 0,
            dialog: false,
            keyboard: false,
            chosen: 0,
            may_use: false,
            may_delete: false,
            finished: false,
            backed: false,
            loaded: false,
            overwrite: false,
            closing: false,
            pending: None,
            manager: Manager::default(),
        }
    }

    /// The device's `+0x1AC` (the card checked and usable) and the base's
    /// `0x1D98C8` (the manager idle with a card, the result between 1 and
    /// 5).
    fn ready(&self) -> bool {
        self.manager.present() && (1..6).contains(&self.result) && self.manager.job.is_none()
    }

    /// `mc_port_name` (`0x241CA0`): the port's number + 1.
    fn port_name(&self) -> String {
        (self.manager.port + 1).to_string()
    }

    /// A string with its `%s` given `arg` (`wstr_sprintf`).
    fn format(ctx: &Ctx, key: &str, arg: &str) -> String {
        ctx.strings.get(name_hash(key)).unwrap_or(key).replacen("%s", arg, 1)
    }

    /// `mc_status_text` (`0x241CF0`) for the job running.
    fn status(&self, ctx: &Ctx) -> String {
        let key = match &self.manager.job {
            Some((Job::Save { .. }, _)) => "kT_MEMOVSaveSavingPS2NGC",
            Some((Job::Load { .. }, _)) => "kT_MEMOVLoadingPS2NGC",
            Some((Job::Delete { .. }, _)) => "kT_MEMDeletingPS2",
            None => "kT_MEMFECheckingCardPS2",
        };
        Base::format(ctx, key, &self.port_name())
    }

    /// `mc_error_text` (`0x2415E8`) for the port in use: no card
    /// `kT_MEMOVNotDetectedPS2`, else `kT_MEMMemDevicePS2`.
    fn port_text(&self, ctx: &Ctx) -> String {
        let key = if self.manager.present() { "kT_MEMMemDevicePS2" } else { "kT_MEMOVNotDetectedPS2" };
        Base::format(ctx, key, &self.port_name())
    }

    /// The device's `+0x74(i)` (`0x2C5E50`): the file's name, else
    /// `kT_MEMEmpty` (`kT_MEMUnavailable` without room, the corrupt and
    /// full cases never met here).
    fn file_name(&self, ctx: &Ctx, card: &CardView, i: usize) -> String {
        match card.file(self.bind, i) {
            Some(n) => n.to_string(),
            None => ctx.strings.get(name_hash("kT_MEMEmpty")).unwrap_or("").to_string(),
        }
    }

    /// `fe_memcard_show_dialog`: a new popup, or with one up the same one
    /// described again (`+0xE4`).
    fn dialog(&mut self, step: u32, message: String, buttons: Buttons, highlight: u8, out: &mut Vec<Out>) {
        self.step = step;
        let d = Dialog { message, buttons, highlight, drive: step == 0x16 || step == 1 };
        if self.closing {
            self.pending = Some(d);
        } else {
            out.push(if self.dialog { Out::Redescribe(d) } else { Out::Dialog(d) });
        }
        self.dialog = true;
    }

    /// The dialog closed after its answer (`uistack_close_top(…, 1)`).
    fn close_dialog(&mut self, out: &mut Vec<Out>) {
        self.dialog = false;
        self.closing = true;
        out.push(Out::CloseDialog);
    }

    /// The dialog gone (its 0x16): the next one to show, if any.
    pub fn dialog_closed(&mut self) -> Option<Dialog> {
        self.closing = false;
        self.pending.take()
    }

    /// `0x1D8DB0` (`+0x17C`): the busy message (step 0x16), no buttons.
    fn busy_dialog(&mut self, ctx: &Ctx, out: &mut Vec<Out>) {
        let m = self.status(ctx);
        self.dialog(0x16, m, Buttons::None, 0, out);
    }

    /// `0x1D94B8` (`+0x11C`): the file list's mode: 1 and 2 `onmenu`
    /// inactive and `offmenu` active, `text box message` the checking line
    /// with the port, shown, and the thread `off` (1) or `file display`
    /// (2); 3 `onmenu` active, `offmenu` not, the thread `on`.
    pub fn file_list(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, mode: u8) {
        self.list = mode;
        let set = |screen: &mut Screen, owner: &mut dyn Owner, name: &str, on: bool| {
            if let Some(k) = screen.find_name(name) {
                screen.activate(ctx, owner, k, on);
            }
        };
        let thread = match mode {
            1 | 2 => {
                set(screen, owner, "onmenu", false);
                set(screen, owner, "offmenu", true);
                if let Some(k) = screen.find_name("text box message") {
                    let text = Base::format(ctx, "kT_MEMFECheckingCardPS2", &self.port_name());
                    screen.set_text_wrapped(ctx, k, &text);
                    screen.set_drawn(k, true);
                }
                if mode == 1 { "off" } else { "file display" }
            }
            3 => {
                set(screen, owner, "onmenu", true);
                set(screen, owner, "offmenu", false);
                "on"
            }
            _ => return,
        };
        if let Some(f) = screen.labelled(thread) {
            screen.play(f, false);
        }
    }

    /// The update (`fe_memcard_update`, `0x1D8E28`) after the input: the
    /// manager started once (the list checking); the manager's tick (the
    /// stand-in's job counted down and done); the result acted on; then
    /// the card's rows (`+0xD4`, the derived state's) and the buttons'
    /// help by the row the menu is on.
    fn tick(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, out: &mut Vec<Out>) {
        if !self.started {
            self.started = true;
            self.file_list(ctx, screen, owner, 1);
        }
        // The stand-in manager: a card in the port is found at once (the
        // base's result 1); a job runs its busy time and succeeds.
        if self.result == 0 {
            if self.list != 1 {
                self.file_list(ctx, screen, owner, 1);
            }
            if self.manager.present() {
                self.result = 1;
            }
        }
        if let Some((job, left)) = &mut self.manager.job {
            *left = left.saturating_sub(1);
            if *left == 0 {
                let job = *job;
                self.manager.job = None;
                self.job_done(ctx, job, out);
            }
        }
    }

    /// A job done: the card file changed by the caller, and the manager's
    /// message: saved (`0x1D66F8`: step 5, `kT_MEMOVSaveDone`, Continue),
    /// loaded (`0x1D6810`: step 6, `kT_MEMOVLoadDone`) or deleted
    /// (`0x1D7F18`: step 7, `kT_MEMDeleteSuccess`), in the busy dialog's
    /// place.
    fn job_done(&mut self, ctx: &Ctx, job: Job, out: &mut Vec<Out>) {
        let (step, key) = match job {
            Job::Save { .. } => (5, "kT_MEMOVSaveDone"),
            Job::Load { .. } => {
                self.loaded = true;
                (6, "kT_MEMOVLoadDone")
            }
            Job::Delete { .. } => (7, "kT_MEMDeleteSuccess"),
        };
        out.push(Out::Job(job));
        self.overwrite = false;
        let m = ctx.strings.get(name_hash(key)).unwrap_or(key).to_string();
        self.dialog(step, m, Buttons::Continue, 0, out);
    }

    /// A job started: busy, the busy message.
    fn start_job(&mut self, ctx: &Ctx, job: Job, out: &mut Vec<Out>) {
        self.busy = true;
        self.manager.job = Some((job, BUSY_TICKS));
        self.busy_dialog(ctx, out);
    }

    /// A save asked for: over a file the manager asks first (`0x1D6930`,
    /// step 1: `kT_MEMOVOverWriteFile` with the file's name, Yes and No,
    /// Yes highlighted: the popup's `+0xCC(1)`, menu item 1), else it saves.
    fn save(&mut self, ctx: &Ctx, card: &CardView, slot: usize, out: &mut Vec<Out>) {
        self.result = 3;
        self.busy = true;
        if card.file(self.bind, slot).is_some() && !self.overwrite {
            let m = Base::format(ctx, "kT_MEMOVOverWriteFile", &self.file_name(ctx, card, slot));
            self.dialog(1, m, Buttons::YesNo, 1, out);
            return;
        }
        self.start_job(ctx, Job::Save { bind: self.bind, slot }, out);
    }

    /// `fe_memcard_cancelled` (`0x1D8C28`, `+0x14C`): the work dropped,
    /// back to the list.
    fn cancel(&mut self) {
        self.busy = false;
        self.overwrite = false;
        self.result = 1;
        self.manager.job = None;
    }

    /// `fe_memcard_answer` (`0x1D8748`, the dialog's news 0x0F + n): by
    /// the step; every dialog but the busy one closes after its answer.
    pub fn answer(&mut self, ctx: &Ctx, card: &CardView, button: u32, out: &mut Vec<Out>) {
        if self.step == 0x16 {
            return;
        }
        let step = self.step;
        self.close_dialog(out);
        match step {
            // Overwrite: the first saves over the file, the other cancels.
            1 => {
                if button == 0 {
                    self.overwrite = true;
                    let slot = self.chosen;
                    self.save(ctx, card, slot, out);
                } else {
                    self.cancel();
                }
            }
            // Unsaved changes lost: the first loads (`0x1D86F8`: busy,
            // result 5, the busy message), the other back to the list.
            2 => {
                if button == 0 {
                    self.result = 5;
                    let job = Job::Load { bind: self.bind, slot: self.chosen };
                    self.start_job(ctx, job, out);
                } else {
                    self.result = 1;
                }
            }
            // Delete: the first deletes, the other cancels.
            3 => {
                if button == 0 {
                    let job = Job::Delete { bind: self.bind, slot: self.chosen };
                    self.start_job(ctx, job, out);
                } else {
                    self.cancel();
                }
            }
            // Saved, loaded: finished (`0x1D86E8`, result 6).
            5 | 6 => {
                self.busy = false;
                self.result = 6;
            }
            // Deleted: back to the list (`0x1D86B8`).
            7 => {
                self.busy = false;
                self.result = 1;
            }
            _ => {}
        }
    }

    /// The keyboard's close (0x16 with `+0x1A0` set): `+0x1A0` and `+0x1A4`
    /// cleared. (A dialog's `+0x218` is cleared as its answer closes it.)
    pub fn keyboard_closed(&mut self) {
        self.keyboard = false;
    }

    /// The input (`0x1D8C98`, `+0x44`): not while busy; left or right
    /// change the port (`+0x1FC`, `+0x1F8`, the manager's scan; here at
    /// once) and play `left arr` or `right arr`. Taken: true.
    pub fn input(&mut self, screen: &mut Screen, left: bool, right: bool) -> bool {
        if self.busy || !(left || right) {
            return false;
        }
        let (thread, to) = if left { ("left arr", self.manager.port.checked_sub(1)) } else { ("right arr", Some(self.manager.port + 1).filter(|&p| p < PORTS)) };
        if let Some(p) = to {
            self.manager.port = p;
            self.result = 0;
        }
        if let Some(f) = screen.labelled(thread) {
            screen.play(f, true);
        }
        true
    }

    /// `0x1D9828`: the next port that way, if there is one.
    fn has_port(&self, back: bool) -> bool {
        if back { self.manager.port > 0 } else { self.manager.port + 1 < PORTS }
    }

    /// The rows' common part (`0x18E548`, `0x18F2F0`): when the card is
    /// ready the list shown (mode 3), `Memory card text` the port's line,
    /// `1percentage` hidden; per row its name, and whether it may be
    /// chosen: a file yes; an empty row in a save only the first, never in
    /// a load; then the arrows by the ports either side. Not ready, the
    /// rows greyed and passed over.
    #[allow(clippy::too_many_arguments)]
    fn rows(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, card: &CardView, rows: &[(String, Option<String>, Option<String>)], load: bool, arrows: (&str, &str)) {
        self.rows_into(ctx, screen, owner, card, rows, load, arrows, "Memory card text");
    }

    /// [`Self::rows`] with the port's line in `info` (the race's save
    /// screens put it in `Memory card info`).
    #[allow(clippy::too_many_arguments)]
    fn rows_into(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, card: &CardView, rows: &[(String, Option<String>, Option<String>)], load: bool, arrows: (&str, &str), info: &str) {
        if self.ready() {
            if let Some(k) = screen.find_name(info) {
                let t = self.port_text(ctx);
                screen.set_text_wrapped(ctx, k, &t);
            }
            if let Some(k) = screen.find_name("1percentage") {
                screen.set_drawn(k, false);
            }
            let mut first_empty = false;
            for (i, (row, date, time)) in rows.iter().enumerate() {
                let Some(k) = screen.find_name(row) else { continue };
                let name = self.file_name(ctx, card, i);
                screen.set_text_raw(k, &name);
                let usable = if card.file(self.bind, i).is_some() {
                    true
                } else if load || first_empty {
                    false
                } else {
                    first_empty = true;
                    true
                };
                screen.elements[k].set(flag::SKIP, !usable);
                screen.set_greyed(k, !usable);
                // The date and time (`+0x7C`, `+0x84`: a space each) for a
                // file.
                let file = card.file(self.bind, i).is_some();
                for t in [date, time].into_iter().flatten() {
                    if let Some(k) = screen.find_name(t) {
                        screen.set_text_raw(k, " ");
                        screen.set_drawn(k, file);
                    }
                }
            }
            // (The game's `+0x11C(3)` comes first, its menu taking focus
            // on its next tick; the stand-in turns the list on once the
            // rows may be chosen, so the menu finds its first.)
            if self.list != 3 {
                self.file_list(ctx, screen, owner, 3);
            }
            for (name, back) in [(arrows.0, true), (arrows.1, false)] {
                if let Some(k) = screen.find_name(name) {
                    screen.set_drawn(k, self.has_port(back));
                }
            }
        }
        if self.list != 3 {
            for (row, ..) in rows {
                if let Some(k) = screen.find_name(row) {
                    screen.set_greyed(k, false);
                    screen.elements[k].set(flag::SKIP, true);
                }
            }
        }
    }

    /// The row `onmenu` is on (`+0x95`), else the file chosen.
    fn row(&self, screen: &Screen) -> usize {
        match screen.find_name("onmenu").map(|k| &screen.elements[k].data) {
            Some(crate::ui::Data::Menu(m)) => usize::from(m.selected),
            _ => self.chosen,
        }
    }
}

fn drawn(screen: &mut Screen, name: &str, on: bool) {
    if let Some(k) = screen.find_name(name) {
        screen.set_drawn(k, on);
    }
}

/// `cFEStateOptionsDeviceSelect` (id 33, vtable `0x46BE68`;
/// `0x18D828(…, kind, save, 0)`): the options' save and load and the
/// replays' load.
#[derive(Debug, Clone)]
pub struct Select {
    pub base: Base,
    /// `+0x22C`: a save.
    pub save: bool,
    /// `+0x230`: given 0 by every caller.
    pub online: bool,
    /// `+0x238`: a row chosen.
    chose: bool,
    /// The choice the flow's back is given (`0x18E4B0`).
    pub back_choice: u32,
}

const SELECT_ROWS: [&str; 4] = ["1memory card", "2memory card", "3memory card", "4memory card"];

impl Select {
    pub fn new(bind: Bind, save: bool) -> Select {
        Select { base: Base::new(bind), save, online: false, chose: false, back_choice: 0 }
    }

    /// `0x18D8A0`: `120MCselect` (loaded by the caller) and its titles:
    /// `btext3` and `btext3a` hidden; a replay `kT_TITLELoadReplay`,
    /// `btext3a` and `helprelay ps2` shown, `ps2sq` and `btext5` hidden; a
    /// load `kT_TITLELoadOptions`, `btext3a` and `helpload ps2` shown,
    /// `ps2sq` and `btext5` hidden; a save `kT_TITLESaveOptions`, `btext3`,
    /// `helpsave ps2` and `btext5` shown. `title_Save Load` the title,
    /// `1percentage` and `Memory card text` empty; the rows `1`–`4memory
    /// card` given their index, `kT_MEMEmpty`, the greyed colour and
    /// greyed; past the first, but for replays, passed over and hidden
    /// with their numbers.
    pub fn setup(&self, ctx: &Ctx, screen: &mut Screen) {
        drawn(screen, "btext3", false);
        drawn(screen, "btext3a", false);
        let (title, shown, hidden): (&str, &[&str], &[&str]) = match (self.base.bind, self.save) {
            (Bind::Replay, _) => ("kT_TITLELoadReplay", &["btext3a", "helprelay ps2"], &["ps2sq", "btext5"]),
            (_, false) => ("kT_TITLELoadOptions", &["btext3a", "helpload ps2"], &["ps2sq", "btext5"]),
            (_, true) => ("kT_TITLESaveOptions", &["btext3", "helpsave ps2", "btext5"], &[]),
        };
        for n in shown {
            drawn(screen, n, true);
        }
        for n in hidden {
            drawn(screen, n, false);
        }
        if let Some(k) = screen.find_name("title_Save Load") {
            screen.set_text_key(k, name_hash(title));
        }
        for n in ["1percentage", "Memory card text"] {
            if let Some(k) = screen.find_name(n) {
                screen.set_text_raw(k, "");
            }
        }
        let empty = ctx.strings.get(name_hash("kT_MEMEmpty")).unwrap_or("").to_string();
        for (i, row) in SELECT_ROWS.iter().enumerate() {
            let Some(k) = screen.find_name(row) else { continue };
            screen.elements[k].value = i as u32;
            screen.set_text_raw(k, &empty);
            screen.set_greyed(k, true);
            if self.base.bind != Bind::Replay && i > 0 {
                screen.elements[k].set(flag::SKIP, true);
                screen.set_drawn(k, false);
                let n = (i + 1).to_string();
                if let Some(k) = screen.find_name(&n) {
                    screen.set_drawn(k, false);
                    screen.set_text_raw(k, &n);
                }
            }
        }
    }

    /// The update (`fe_memcard_update` with this state's slots).
    pub fn update(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, card: &CardView) -> Vec<Out> {
        let mut out = Vec::new();
        self.base.tick(ctx, screen, owner, &mut out);
        if self.base.result == 6 && !self.base.busy {
            self.finish(&mut out);
        }
        // `0x18E548` (`+0xD4`): the rows, a replay's four, else one.
        let n = if self.base.bind == Bind::Replay { 4 } else { 1 };
        let rows: Vec<_> = SELECT_ROWS[..n].iter().map(|r| (r.to_string(), None, None)).collect();
        self.base.rows(ctx, screen, owner, card, &rows, !self.save, ("arrow left", "arrow right"));
        if !self.base.dialog && self.base.ready() {
            let row = self.base.row(screen);
            let file = card.file(self.base.bind, row).is_some();
            // `0x18E2F8` (`+0x134`): the delete help for a file (saves).
            if self.save {
                drawn(screen, "btext5", file);
                drawn(screen, "ps2sq", file);
            }
            self.base.may_delete = file;
            // `0x18E3A0` (`+0x13C`): a load needs a file (`btext3a`,
            // `ps2x`), a save a ready card (`btext3`).
            let usable = if self.save { true } else { file };
            drawn(screen, if self.save { "btext3" } else { "btext3a" }, usable);
            drawn(screen, "ps2x", usable);
            self.base.may_use = usable;
        }
        out
    }

    /// `0x18E4B0` (`+0x10C`, once): the flow's back with 2 online, 1 when
    /// a replay was loaded and not left by Back, else 0.
    fn finish(&mut self, out: &mut Vec<Out>) {
        if !self.base.finished {
            self.back_choice = if self.online {
                2
            } else {
                u32::from(self.base.loaded && !self.base.backed && self.base.bind == Bind::Replay)
            };
            out.push(Out::Finish(self.back_choice));
        }
        self.base.finished = true;
    }

    /// `0x18DED8`: chosen (5): not busy, the list up and the row usable:
    /// the settings' save saves (`0x23C9C0(2, −1)`, result 3); a load asks
    /// first (step 2). Back (6): not busy or done: result 6, left by Back.
    /// Square (7, a save's delete): a file in the row asks to delete it.
    pub fn event(&mut self, ctx: &Ctx, card: &CardView, value: u32, event: u32) -> Vec<Out> {
        let mut out = Vec::new();
        let b = &mut self.base;
        match event {
            5 if !b.busy => {
                self.chose = true;
                if b.list != 3 || !b.may_use {
                    return out;
                }
                b.chosen = value as usize;
                if b.bind == Bind::Settings && self.save {
                    let slot = b.chosen;
                    b.save(ctx, card, slot, &mut out);
                } else if card.file(b.bind, b.chosen).is_some() {
                    b.question_load(ctx, &mut out);
                }
            }
            6 => {
                self.chose = false;
                if b.busy || b.result == 6 {
                    return out;
                }
                b.backed = true;
                b.result = 6;
            }
            7 if !b.busy && b.result != 6 && self.save && b.manager.present() => {
                b.chosen = value as usize;
                if b.result == 1 && card.file(b.bind, b.chosen).is_some() {
                    b.question_delete(ctx, card, &mut out);
                }
            }
            _ => {}
        }
        out
    }

    /// `0x18DE08`: back the thread alone; Square with a card the thread
    /// and sound (a load: without one the thread alone); chosen the same
    /// by the card; else both.
    pub fn answer(&self, n: u32) -> u32 {
        let present = self.base.manager.present();
        match n {
            9 => 0x100,
            8 if self.save && present => 0x101,
            6 | 8 => {
                if present {
                    0x101
                } else {
                    0x100
                }
            }
            _ => 0x101,
        }
    }
}

/// The race's save screens (`docs/code/fe-screens-4.md`, *Saving the
/// replay (18) and the records (19)*): overlay 18 (`ov_savereplay_new`
/// `0x1FDC38`, vtable `0x472080`) saves the replay into one of the card's
/// four replay files, 19 (`ov_saverecords_new` `0x1FE9B0`, vtable
/// `0x471EF8`) the settings and the records into the one settings file;
/// both on `119Save Replay` over the memory card base.
#[derive(Debug, Clone)]
pub struct SaveRace {
    pub base: Base,
}

impl SaveRace {
    /// 18 for the replay (the base bound to kind 1), 19 for the records
    /// (kind 2).
    pub fn new(replay: bool) -> SaveRace {
        SaveRace { base: Base::new(if replay { Bind::Replay } else { Bind::Settings }) }
    }

    pub fn replay(&self) -> bool {
        self.base.bind == Bind::Replay
    }

    /// `ov_savereplay_setup` (`0x1FDC78`), `ov_saverecords_setup`
    /// (`0x1FE9F0`) after the screen is loaded: `1percentage` and `Memory
    /// card info` emptied; 18 shows `title_Save Replay` and hides `title_Save
    /// Records` and `helptext01`, 19 the reverse; the rows take the values
    /// 0–3, and 19 hides and passes over all but the first, and the numbers
    /// `2`–`4`.
    pub fn setup(&self, screen: &mut Screen) {
        for n in ["1percentage", "Memory card info"] {
            if let Some(k) = screen.find_name(n) {
                screen.set_text_raw(k, "");
            }
        }
        let replay = self.replay();
        drawn(screen, "title_Save Replay", replay);
        drawn(screen, "title_Save Records", !replay);
        drawn(screen, "helptext01", !replay);
        for (i, row) in SELECT_ROWS.iter().enumerate() {
            let Some(k) = screen.find_name(row) else { continue };
            screen.elements[k].value = i as u32;
            if !replay && i > 0 {
                screen.elements[k].set(flag::SKIP, true);
                screen.set_drawn(k, false);
                drawn(screen, &(i + 1).to_string(), false);
            }
        }
    }

    /// The memory card base's start (`0x1D9860`): `text box message`
    /// hidden.
    pub fn start(&self, screen: &mut Screen) {
        drawn(screen, "text box message", false);
    }

    /// `fe_memcard_update` (`0x1D8E28`) with this state's slots, after the
    /// input: the manager's tick and the result's work (6, once the
    /// manager is idle, the finish, `+0x10C`: `0x1FDF48`, `0x1FECA8`); the
    /// rows (`ov_savereplay_rows` `0x1FDF88`, `ov_saverecords_rows`
    /// `0x1FECE8`); with no dialog and the card ready, the buttons' help:
    /// `+0x134` (`ov_savereplay_help_delete` `0x1FE5F8`: `o_delete` and
    /// `ps2sq` shown for a file in the row, `+0x220`) and `+0x13C`
    /// (`ov_savereplay_help_save` `0x1FE690`: `ps2x` and `x_save` shown
    /// with the card ready, `+0x224`).
    pub fn update(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, card: &CardView) -> Vec<Out> {
        let mut out = Vec::new();
        self.base.tick(ctx, screen, owner, &mut out);
        if self.base.result == 6 && self.base.manager.job.is_none() {
            if !self.base.finished {
                out.push(Out::Finish(0));
            }
            self.base.finished = true;
        }
        let n = if self.replay() { 4 } else { 1 };
        let rows: Vec<_> = SELECT_ROWS[..n].iter().map(|r| (r.to_string(), None, None)).collect();
        self.base.rows_into(ctx, screen, owner, card, &rows, false, ("arrw_left", "arrw_right"), "Memory card info");
        if !self.base.dialog && self.base.ready() {
            let row = self.base.row(screen);
            let file = card.file(self.base.bind, row).is_some();
            drawn(screen, "o_delete", file);
            drawn(screen, "ps2sq", file);
            self.base.may_delete = file;
            drawn(screen, "ps2x", true);
            drawn(screen, "x_save", true);
            self.base.may_use = true;
        }
        out
    }

    /// `ov_savereplay_event` (`0x1FE730`), `ov_saverecords_event`
    /// (`0x1FF3F8`), nothing while busy: chosen (5), unless finished and
    /// only with the list on, the row saved (the job of the base's kind:
    /// result 3; over a file the manager asks first); Square (7), unless
    /// finished, with a card in the port, in result 1 with a file in the
    /// row, the delete asked (the manager's state 0x18); Back (6), unless
    /// finished, left by Back (result 6).
    pub fn event(&mut self, ctx: &Ctx, card: &CardView, value: u32, event: u32) -> Vec<Out> {
        let mut out = Vec::new();
        let b = &mut self.base;
        if b.busy || b.result == 6 {
            return out;
        }
        match event {
            5 if b.list == 3 => {
                b.chosen = value as usize;
                let slot = b.chosen;
                b.save(ctx, card, slot, &mut out);
            }
            7 if b.manager.present() => {
                b.chosen = value as usize;
                if b.result == 1 && card.file(b.bind, b.chosen).is_some() {
                    b.question_delete(ctx, card, &mut out);
                }
            }
            6 => {
                b.backed = true;
                b.result = 6;
            }
            _ => {}
        }
        out
    }

    /// The base's menu answers (`0x1D54A8`): 8 and 9 the thread alone,
    /// else the thread and the sound.
    pub fn answer(n: u32) -> u32 {
        if (8..10).contains(&n) { 0x100 } else { 0x101 }
    }
}

impl Base {
    /// `0x1D6A28` (step 2):`kT_POPUP200CreateEdit`, Yes and No, Yes
    /// highlighted.
    fn question_load(&mut self, ctx: &Ctx, out: &mut Vec<Out>) {
        let m = ctx.strings.get(name_hash("kT_POPUP200CreateEdit")).unwrap_or("").to_string();
        self.dialog(2, m, Buttons::YesNo, 1, out);
    }

    /// `0x1D76D0` (step 3): `kT_MEMConfirmDeletePS2` with the file's name,
    /// Yes and No, Yes highlighted; busy, result 4.
    fn question_delete(&mut self, ctx: &Ctx, card: &CardView, out: &mut Vec<Out>) {
        self.busy = true;
        self.result = 4;
        let m = Base::format(ctx, "kT_MEMConfirmDeletePS2", &self.file_name(ctx, card, self.chosen));
        self.dialog(3, m, Buttons::YesNo, 1, out);
    }
}

/// `cFEStateProfileLoad` (id 35, 0x280 bytes, vtable `0x46BC10`;
/// `fe_profileload_new` `0x18ECD8(…, kind, pads)`).
#[derive(Debug, Clone)]
pub struct ProfileLoad {
    pub base: Base,
    /// gp−0x1B08: 1 save, 2 load, 3 new.
    pub kind: u8,
    /// `+0x15` the pads; `+0x22C` the first pad in them; `+0x1CC` (and
    /// `+0x44`) the slot whose pad that is.
    pub pads: u8,
    pub player: u8,
    /// `+0x27C`: after the save, 0 back through the flow, 1 free ride, 2
    /// the title.
    pub then: u8,
}

const PLAYER_ROWS: [&str; 6] = ["player1", "player2", "player3", "player4", "player5", "player6"];

impl ProfileLoad {
    /// `fe_profileload_new`: the pad the lowest bit of `pads` (0–2); the
    /// player the slot of NewPlayer whose pad it is (`0x147318`; two slots
    /// in Multiplayer), else 0.
    pub fn new(kind: u8, pads: u8, slot_pads: [u32; 2], multiplayer: bool) -> ProfileLoad {
        let mut pad = 0u32;
        if pads & 1 == 0 {
            let mut p = pads;
            let mut i = 0;
            loop {
                i += 1;
                p >>= 1;
                pad += 1;
                if i > 2 || p & 1 != 0 {
                    break;
                }
            }
        }
        let n = if multiplayer { 2 } else { 1 };
        let player = (0..n).find(|&s| slot_pads[s] == pad).unwrap_or(0) as u8;
        ProfileLoad { base: Base::new(Bind::Profile), kind, pads, player, then: 0 }
    }

    /// `0x18EE00`: `93profile_load` with its thread 0 (the caller's);
    /// `0x1902F8`: both titles, both help texts, `btext3`, `btext3a` and
    /// `btext5` hidden, the rows `1`–`6` their numbers and `player1`–`6`
    /// their indices, `onmenu` inactive and `offmenu` active; then by the
    /// kind: a save (`0x190578`) `Title_SaveProfile` as `kT_FEProfileNew`
    /// and `helptext_save` as `kT_HELPCreateSaveNewFile`, `btext3` and
    /// `btext5` shown, usable and deletable; a load (`0x1906A8`)
    /// `Title_LoadProfile`, `helptext_load` and `btext3a` shown, `ps2sq`
    /// hidden, usable, not deletable, the manager's `+0x11C` cleared; new
    /// (`0x1907A0`) as a save with the screen's own texts.
    pub fn setup(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner) {
        for n in ["Title_SaveProfile", "Title_LoadProfile", "helptext_save", "helptext_load", "btext3", "btext3a", "btext5"] {
            drawn(screen, n, false);
        }
        for i in 1..7 {
            if let Some(k) = screen.find_name(&i.to_string()) {
                screen.set_text_raw(k, &i.to_string());
            }
            if let Some(k) = screen.find_name(&format!("player{i}")) {
                screen.elements[k].value = (i - 1) as u32;
            }
        }
        for (n, on) in [("onmenu", false), ("offmenu", true)] {
            if let Some(k) = screen.find_name(n) {
                screen.activate(ctx, owner, k, on);
            }
        }
        match self.kind {
            2 => {
                for n in ["Title_LoadProfile", "helptext_load", "btext3a"] {
                    drawn(screen, n, true);
                }
                drawn(screen, "ps2sq", false);
                self.base.may_delete = false;
                self.base.may_use = true;
            }
            1 | 3 => {
                for n in ["Title_SaveProfile", "helptext_save", "btext3", "btext5"] {
                    drawn(screen, n, true);
                }
                if self.kind == 1 {
                    if let Some(k) = screen.find_name("Title_SaveProfile") {
                        screen.set_text_key(k, name_hash("kT_FEProfileNew"));
                    }
                    if let Some(k) = screen.find_name("helptext_save") {
                        screen.set_text_key(k, name_hash("kT_HELPCreateSaveNewFile"));
                    }
                }
                self.base.may_use = true;
                self.base.may_delete = true;
            }
            _ => {}
        }
    }

    /// The update (`fe_memcard_update` with this state's slots: the rows
    /// `0x18F2B0`, `0x18F2F0`; the help `0x18F0F0`, `0x18F1A0`).
    pub fn update(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, card: &CardView) -> Vec<Out> {
        let mut out = Vec::new();
        self.base.tick(ctx, screen, owner, &mut out);
        if self.base.result == 6 && !self.base.busy {
            if !self.base.finished {
                out.push(Out::Finish(u32::from(self.then)));
            }
            self.base.finished = true;
        }
        let rows: Vec<_> = (1..7).map(|i| (PLAYER_ROWS[i - 1].to_string(), Some(format!("date{i}")), Some(format!("time{i}")))).collect();
        self.base.rows(ctx, screen, owner, card, &rows, self.kind == 2, ("arrw_left", "arrw_right"));
        if !self.base.dialog && !self.base.keyboard && self.base.ready() {
            let row = self.base.row(screen);
            let file = card.file(Bind::Profile, row).is_some();
            // `0x18F0F0`: the delete help (`btext5`, `ps2sq`) for a file,
            // but in a load; `+0x220`.
            if self.kind != 2 {
                drawn(screen, "btext5", file);
                drawn(screen, "ps2sq", file);
            }
            self.base.may_delete = file;
            // `0x18F1A0`: a load needs a file (`btext3a`, `ps2x`), a save a
            // ready card (`btext3`, `ps2x`); `+0x224`.
            let usable = if self.kind == 2 { file } else { true };
            drawn(screen, if self.kind == 2 { "btext3a" } else { "btext3" }, usable);
            drawn(screen, "ps2x", usable);
            self.base.may_use = usable;
        }
        out
    }

    /// `fe_profileload_event` (`0x18FDC8`). Chosen (5), not busy, the list
    /// up: the row is the file; a load with the row usable asks first
    /// (`mc_begin(1)`, step 2); a save or new one with the card ready asks
    /// for the name (the keyboard, from the slot's name). Back (6): result
    /// 6, left by Back. Square (7), not in a load: a file in the row asks
    /// to delete it.
    pub fn event(&mut self, ctx: &Ctx, card: &CardView, value: u32, event: u32, slot_name: &str) -> Vec<Out> {
        let mut out = Vec::new();
        let b = &mut self.base;
        match event {
            5 if !b.busy && b.list == 3 => {
                b.chosen = value as usize;
                if self.kind == 2 {
                    if b.may_use {
                        b.question_load(ctx, &mut out);
                    }
                } else if b.result == 1 && b.may_use && !b.keyboard {
                    b.keyboard = true;
                    out.push(Out::Keyboard(slot_name.to_string()));
                }
            }
            6 => {
                if b.busy || b.result == 6 {
                    return out;
                }
                b.backed = true;
                b.result = 6;
            }
            7 if !b.busy && b.result != 6 && self.kind != 2 && b.may_delete && b.manager.present() => {
                b.chosen = value as usize;
                if b.result == 1 && card.file(Bind::Profile, b.chosen).is_some() {
                    b.question_delete(ctx, card, &mut out);
                }
            }
            _ => {}
        }
        out
    }

    /// The keyboard's Enter (event 0xD): an empty name becomes
    /// `kT_MEMPlayerName` with the slot's number; then `0x18FCD0`: with the
    /// row usable, the save (`0x23C9C0(1, slot)`, result 3, the busy
    /// message). The name is the caller's to store (`0x147138`, the
    /// manager's `+0x276`).
    pub fn named(&mut self, ctx: &Ctx, card: &CardView, text: &str) -> (String, Vec<Out>) {
        let name = if text.is_empty() {
            let f = ctx.strings.get(name_hash("kT_MEMPlayerName")).unwrap_or("PLAYER %d");
            f.replacen("%d", &(u32::from(self.player) + 1).to_string(), 1)
        } else {
            text.to_string()
        };
        let mut out = Vec::new();
        if self.base.may_use {
            let slot = self.base.chosen;
            self.base.save(ctx, card, slot, &mut out);
        }
        (name, out)
    }

    /// `fe_profileload_answer` (`0x18EEF0`): chosen both with a card,
    /// else the thread; Square the thread in a load, else both when a
    /// delete is allowed (`+0x220`), else the thread; 9 the thread; the
    /// rest (back included) both.
    pub fn answer(&self, n: u32) -> u32 {
        match n {
            6 if self.base.manager.present() => 0x101,
            6 | 9 => 0x100,
            8 if self.kind == 2 || !self.base.may_delete => 0x100,
            _ => 0x101,
        }
    }
}

/// `fe_saveload_object` (`0x18D320`): `1saveoptions` 0, `2loadoptions` 2,
/// `3loadreplay` 1, `4new game` 3, `3` 0x300, `2` 0x200.
pub fn saveload_value(hash: u32) -> Option<u32> {
    [("1saveoptions", 0), ("2loadoptions", 2), ("3loadreplay", 1), ("4new game", 3), ("3", 0x300), ("2", 0x200)].iter().find(|(n, _)| name_hash(n) == hash).map(|&(_, v)| v)
}

/// `fe_saveload_predraw` (`0x18D3F8`): in the lodge (gp−0x1718), load
/// replay and new game greyed out (`fe_item_grey_out`).
pub fn saveload_predraw(screen: &mut Screen, in_lodge: bool) {
    if !in_lodge {
        return;
    }
    for n in ["3loadreplay", "4new game"] {
        if let Some(k) = screen.find_name(n) {
            let e = &mut screen.elements[k];
            e.set(flag::SKIP, true);
            if e.argb[0] > 0.5 {
                e.argb[0] = 0.5;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_loads_pad_and_player() {
        // Pad 0 → slot 0; pad 1 alone → the slot whose pad is 1.
        assert_eq!(ProfileLoad::new(3, 1, [0, 1], false).player, 0);
        assert_eq!(ProfileLoad::new(3, 2, [1, 0], false).player, 0);
        assert_eq!(ProfileLoad::new(3, 2, [0, 1], true).player, 1);
        assert_eq!(ProfileLoad::new(3, 2, [0, 1], false).player, 0);
    }

    /// `fe_profileload_answer`: chosen by the card, Square by the kind and
    /// the delete, 9 the thread, back both.
    #[test]
    fn the_profile_answers() {
        let mut p = ProfileLoad::new(3, 1, [0, 1], false);
        p.base.may_delete = true;
        assert_eq!((p.answer(6), p.answer(8), p.answer(9), p.answer(7)), (0x101, 0x101, 0x100, 0x101));
        p.base.may_delete = false;
        p.base.manager.port = 1;
        assert_eq!((p.answer(6), p.answer(8), p.answer(9)), (0x100, 0x100, 0x100));
        let mut l = ProfileLoad::new(2, 1, [0, 1], false);
        l.base.may_delete = true;
        assert_eq!(l.answer(8), 0x100);
    }

    #[test]
    fn the_select_answers() {
        let s = Select::new(Bind::Settings, true);
        assert_eq!((s.answer(9), s.answer(6), s.answer(8), s.answer(1)), (0x100, 0x101, 0x101, 0x101));
        let mut l = Select::new(Bind::Settings, false);
        l.base.manager.port = 1;
        assert_eq!((l.answer(6), l.answer(8)), (0x100, 0x100));
    }
}
