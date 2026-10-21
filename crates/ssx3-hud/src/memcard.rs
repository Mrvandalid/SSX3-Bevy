//! The memory card screens (`docs/code/frontend.md`, *Profiles and the
//! memory card*, read 2026-10-11): the options' save and load menu
//! (`cFEStateOptionsSaveLoad`, id 32, `25saveload`), the device select
//! (`cFEStateOptionsDeviceSelect`, id 33, `120MCselect`: the settings and
//! the replays) and the profile load (`cFEStateProfileLoad`, id 35,
//! `93profile_load`: the profiles), the last two on the memory card base
//! (`fe_memcard_base_new`, `0x1D53F8`; [frontend-online.md], *The memory
//! card dialogs*).
//!
//! The memory card manager (`MCManager`, `docs/code/saves-2.md`) is the
//! game's ([`Manager`]: its states, waits and callbacks), and so are the
//! PS2 card device's states under it ([`Device`]), over the port's card
//! file (`docs/deviations.md`, *The front end*): one card, in port 1, a
//! good one, formatted and with room, never failing, each of the device's
//! calls through by its next poll, the reads and writes done on the card
//! file ([`Job`]).
//!
//! [frontend-online.md]: ../../../docs/code/frontend-online.md

use crate::ui::{Ctx, Owner, Screen, flag};
use ssx3_formats::lui::name_hash;

/// The base's kind of save (`fe_memcard_bind`'s, `+0x1BC`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Job {
    /// `mc_save_profile` (`0x241178`), or the settings' save
    /// (`save_settings_build`).
    Save { bind: Bind, slot: usize },
    /// `fe_memcard_on_loaded` (`0x1D5F88`): the profile to the back end
    /// (`save_profile_load`), or the options applied (`save_global_load`).
    Load { bind: Bind, slot: usize },
    Delete { bind: Bind, slot: usize },
}

/// The memory card ports the manager scans (`mc_port_count` `0x241998`:
/// the device's two, cached at `+0x424`, **capped at 1**): only slot 1;
/// `mc_port_next` and `mc_port_prev` change nothing.
const PORTS: usize = 1;

/// The `fast-loads` mod's cap on the manager's waits, in ticks (`ssx3-game`
/// sets it from the mod; −1, its value with the mod off, leaves the game's
/// 60- and 90-tick waits as they are). Every manager reads it, the boot's
/// card check's and the save screens'.
static WAIT_CAP: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// Sets the cap on the manager's waits (`None`: the game's waits).
pub fn set_wait_cap(cap: Option<u32>) {
    WAIT_CAP.store(cap.map_or(-1, |c| c.min(i32::MAX as u32) as i32), std::sync::atomic::Ordering::Relaxed);
}

/// A wait of `ticks` as the manager sets it: the game's, or the cap.
fn wait(ticks: i32) -> i32 {
    capped(ticks, WAIT_CAP.load(std::sync::atomic::Ordering::Relaxed))
}

/// `ticks` held to `cap` when it is 0 or more.
fn capped(ticks: i32, cap: i32) -> i32 {
    if cap < 0 { ticks } else { ticks.min(cap) }
}

/// The manager's states in which the base shows the busy message when no
/// dialog is up (`fe_memcard_update`'s list: formatting, making the
/// directory and writing, deleting, reading, cleaning).
const BUSY_STATES: [u8; 13] = [0x0B, 0x0F, 0x10, 0x11, 0x12, 0x19, 0x1A, 0x1F, 0x20, 0x21, 0x22, 0x28, 0x2C];

/// What the front end's base answers the manager's callbacks with: its
/// fields as `fe_memcard_bind` (`0x1D54D0`) hands them over (the stubs
/// `0x1DDD70`–`0x1DDE0C`).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Wants {
    /// `+0x1DC` (callback `+0x64`): a save wanted.
    pub save: bool,
    /// `+0x1F4` (`+0x78`, `0x1D9350`): a load wanted.
    pub load: bool,
    /// `+0x1E0` (`+0x68`): the delete agreed.
    pub delete: bool,
    /// `+0x1E4` (`+0x6C`, cleared as it is read): back, the job given up.
    pub back: bool,
    /// `+0x1F0` (`+0x70`): the overwrite agreed.
    pub overwrite: bool,
}

impl Wants {
    /// `+0x6C`: back, and cleared.
    fn take_back(&mut self) -> bool {
        std::mem::take(&mut self.back)
    }
}

/// A callback the manager made (its `+0x00`–`+0xB0`), for the base to act
/// on in order (`fe_memcard_bind`'s handlers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Call {
    /// `+0x00` (`0x1D59E8`): the save's data built and written whole
    /// (`mc_save_profile`, the replay, `save_profile_build`).
    WriteStart,
    /// `+0x0C` (`0x1D66F8`): saved.
    SaveDone,
    /// `+0x18` (`0x1D5E38`): the read started (`+0x1B0` = 1, the slot read
    /// whole, `mc_read_slot`).
    ReadStart,
    /// `+0x20` (`fe_memcard_on_loaded` `0x1D5F88`): what was read checked
    /// and taken.
    Check,
    /// `+0x28` (`0x1D6810`): loaded.
    Loaded,
    /// The slot's save deleted (state 0x19's enter, `memcard_delete_slot`).
    Delete,
    /// `+0x30` (`0x1D7F18`): deleted.
    Deleted,
    /// `+0x44` (`0x1D6930`): overwrite the slot's save?
    AskOverwrite,
    /// `+0x54` (`0x1D76D0`): delete the slot's save?
    AskDelete,
    /// `+0xA0` (`0x1D7CB0`): another slot holds a save of this name.
    NameExists,
    /// `+0x98` (`0x1D83A0`): the port's card found.
    Found,
    /// `+0x94` (`0x1D83F0`): the port listed.
    Listed,
    /// `+0xAC` (from `mc_scan_start` `0x241EA8`, in state 0x36): a scan of
    /// the card begins.
    ScanStart,
    /// `+0xA4` (in state 0x1D, `mc_load_check` `0x2401A8`, with no scan
    /// pending): the card scanned.
    Scanned,
}

/// The memory card manager (`MCManager`, [saves-2.md], read 2026-10-12)
/// over the PS2 card device ([`Device`], 2026-10-14): one card, in port 1,
/// a PS2 card, formatted, usable and with room, never failing, its slots
/// the card file's ([`CardView`]). So of its states only those
/// a good card reaches run: the scan at the start (0x31–0x36, then 2's
/// wait), the check (3, 6), ready (7 with a job, 0x1D without), the save
/// (9, 0xD–0x13, 0x37), the load (0x1F–0x23) and the delete (0x18–0x1B);
/// the others (no card, not PS2, unformatted, no room, the failures) can't
/// come.
///
/// [saves-2.md]: ../../../docs/code/saves-2.md
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Manager {
    /// `+0x434`: the card device.
    pub device: Device,
    /// `+0x428`: the port in use.
    pub port: usize,
    /// `+0x130`: the state.
    pub state: u8,
    /// `+0xB8`: the light tick (mode 1).
    light: bool,
    /// `+0x108`: the wait, in ticks.
    wait: i32,
    /// `+0xBC`: a save job under way; `+0xC0` the second job flag.
    job: bool,
    second: bool,
    /// `+0xF8`: the slot.
    pub slot: usize,
    /// `+0x340`: started (`mcman_start`).
    started: bool,
    /// `+0x338`: a port scan pending; `+0x33C` ticks to the next.
    scan: bool,
    scan_in: i32,
    /// `+0x276`: the title the front end gave (the profile's name), compared
    /// with each slot's as a save is asked (`mc_ready`).
    pub title: Option<String>,
    /// `+0xCC`, `+0xD0`, `+0xD4`: rebuilt each tick in states 7 and 0x1D:
    /// the slot can take a save, holds a loadable save, holds a save (0 in
    /// 0x1D).
    can_save: bool,
    can_load: bool,
    holds: bool,
}

/// The PS2 card device (`cPS2MemCard`, `memcard_ps2_create` `0x2C1FF0`,
/// [worldpainter-2.md] *The PS2 memory card device*): every operation a
/// chain of states, each entered with its libmc call (`memcard_enter`
/// `0x2C45E8`) and moved on by the poll once the call is through
/// (`memcard_poll` `0x2C5300`, each manager tick). The port's card is the
/// card file, so each call is taken as through by the next poll (the
/// card's own time: none) and as succeeding: a PS2 card, formatted, every
/// save on it whole. A return to idle asks the port's state again
/// (`getinfo`), which the next poll takes in.
///
/// [worldpainter-2.md]: ../../../docs/code/worldpainter-2.md
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Device {
    /// `+0x04`: the state (0 idle).
    pub state: u8,
    /// `+0x40`: a `getinfo` in flight.
    getinfo: bool,
    /// `+0x28`: the slot the scan checks.
    checking: usize,
    /// The slots the scan's listing named (a directory whose name ends in
    /// the slot's digit), checked in turn.
    named: Vec<bool>,
}

impl Device {
    /// `memcard_busy` (`0x2C4E68`, `+0x5C`): a state other than 0, or a
    /// `getinfo` in flight.
    pub fn busy(&self) -> bool {
        self.state != 0 || self.getinfo
    }

    /// `memcard_enter` (`0x2C45E8`) for the states the manager's work
    /// reaches: a state without a call of its own (idle, the scan's and
    /// the delete's and the directory's first) asks `getinfo` unless one
    /// is in flight; 3 asks it always; 7 starts the check of the first
    /// named slot (8: `icon.sys` opened), none staying in 7.
    fn enter(&mut self, state: u8) {
        self.state = state;
        match state {
            3 => self.getinfo = true,
            0 | 5 | 0x13 | 0x14 if !self.getinfo => self.getinfo = true,
            7 => {
                self.checking = 0;
                if let Some(k) = self.named.iter().position(|&n| n) {
                    self.checking = k;
                    self.state = 8;
                }
            }
            _ => {}
        }
    }

    /// Back to idle at the poll's end (`memcard_enter(0)` for any state
    /// but 0).
    fn idle(&mut self) {
        if self.state != 0 {
            self.enter(0);
        }
    }

    /// `memcard_select_port` (`0x2C41A8`, `+0x2C`): state 3, unless busy
    /// (the port then kept for later; the port's is always the one).
    pub fn select_port(&mut self) {
        if !self.busy() {
            self.enter(3);
        }
    }

    /// `memcard_scan_wide` (`0x2C3EC0`, `+0x3C`): the listing of the kind's
    /// saves, state 5.
    pub fn scan(&mut self) {
        self.enter(5);
    }

    /// `memcard_delete_slot` (`0x2C4108`, `+0x54`): state 0x13.
    pub fn delete_slot(&mut self) {
        self.enter(0x13);
    }

    /// `memcard_make_save_dir_wide` (`0x2C42A0`, `+0x11C`): state 0x14.
    pub fn make_dir(&mut self) {
        self.enter(0x14);
    }

    /// `memcard_write_wide` (`0x2C42F8`, `+0x12C`): state 0x15.
    pub fn write(&mut self) {
        self.enter(0x15);
    }

    /// `memcard_write_done` (`0x2C4470`, `+0x154`): the part written (0x34).
    pub fn write_done(&self) -> bool {
        self.state == 0x34
    }

    /// `memcard_close_file` (`0x2C4490`, `+0x15C`): state 0x18.
    pub fn close_file(&mut self) {
        self.enter(0x18);
    }

    /// `memcard_read_slot` (`0x2C4528`, `+0xEC`): state 0x1B.
    pub fn read(&mut self) {
        self.enter(0x1B);
    }

    /// `memcard_read_done` (`0x2C45A8`, `+0xFC`): the part read (0x35).
    pub fn read_done(&self) -> bool {
        self.state == 0x35
    }

    /// `memcard_load_close` (`0x2C45C8`, `+0x104`): state 0x1E.
    pub fn load_close(&mut self) {
        self.enter(0x1E);
    }

    /// `memcard_poll` (`0x2C5300`, `+0x1C`): a `getinfo` in flight taken
    /// in, then the state's call through and the next entered: the
    /// scan's listing (5 → 6) names the slots holding a save, each checked
    /// (8 open `icon.sys`, 10 read it, 9 close, 0xB the save file's size,
    /// 0xC the icon's), then the room scanned (7); the delete's (0x13 →
    /// 0x36 the save file, 0x37 → 0x3A `ssx1.ico`, `icon.sys`, 0x3B the
    /// directory); the directory's (0x14 → 0x24 made, 0x25–0x27 `icon.sys`
    /// created, written, closed, 0x28 the icon read from the host,
    /// 0x29–0x2B `ssx1.ico` created, written, closed); the write's (0x15 →
    /// 0x16 created, 0x17 written, 0x34 held); the read's (0x1B → 0x1C
    /// opened, 0x1D read, 0x35 held); the closes (0x18, 0x1E). What ends
    /// goes back to idle.
    pub fn poll(&mut self, card: &CardView, bind: Bind) {
        self.getinfo = false;
        let next = match self.state {
            // `getinfo`'s state: on to 4, and idle the same poll.
            3 => None,
            5 => Some(6),
            6 => {
                self.named = (0..bind.files().min(6)).map(|i| card.file(bind, i).is_some()).collect();
                Some(7)
            }
            8 => Some(10),
            10 => Some(9),
            9 => Some(0x0B),
            0x0B => Some(0x0C),
            // The slot checked (a whole save: neither bad nor corrupt);
            // the next named one, else the room scanned (`memcard_room_scan`).
            0x0C => match (self.checking + 1..self.named.len()).find(|&k| self.named[k]) {
                Some(k) => {
                    self.checking = k;
                    Some(8)
                }
                None => None,
            },
            0x13 => Some(0x36),
            0x36 => Some(0x37),
            0x37 => Some(0x3A),
            0x3A => Some(0x3B),
            0x14 => Some(0x24),
            0x24..=0x2A => Some(self.state + 1),
            0x15 => Some(0x16),
            0x16 => Some(0x17),
            0x17 => Some(0x34),
            0x1B => Some(0x1C),
            0x1C => Some(0x1D),
            0x1D => Some(0x35),
            // Held until the manager asks the next.
            0x34 | 0x35 => return,
            _ => None,
        };
        match next {
            Some(s) => self.enter(s),
            None => self.idle(),
        }
    }
}

impl Default for Manager {
    fn default() -> Manager {
        Manager { device: Device::default(), port: 0, state: 0, light: true, wait: 0, job: false, second: false, slot: 0, started: false, scan: false, scan_in: 0, title: None, can_save: false, can_load: false, holds: false }
    }
}

impl Manager {
    /// The device's `+0x1B4(port)`: a card in the port (the card file in
    /// port 1).
    pub fn present(&self) -> bool {
        self.port == 0
    }

    /// `mc_is_idle` (`0x23C770`): state 1.
    pub fn idle(&self) -> bool {
        self.state == 1
    }

    /// One of the states the base shows the busy message in.
    pub fn busy_state(&self) -> bool {
        BUSY_STATES.contains(&self.state)
    }

    /// The device's `+0x21C(slot)`: a save in the slot.
    fn holds_save(card: &CardView, bind: Bind, slot: usize) -> bool {
        card.file(bind, slot).is_some()
    }

    /// `mcman_start` (`0x241258`): started, the slot 0, port 0 taken, a
    /// scan pending, state 2 (its enter not run).
    pub fn start(&mut self) {
        self.started = true;
        self.slot = 0;
        self.port = 0;
        self.scan = true;
        self.state = 2;
    }

    /// `mc_reset` (`0x23FA30`): the file slot none (here 0), state 0, the
    /// light tick.
    pub fn reset(&mut self) {
        self.slot = 0;
        self.state = 0;
        self.set_light(true);
    }

    /// `mc_set_tick_mode` (`0x23D448`): mode 1 also a 60-tick wait.
    pub fn set_light(&mut self, light: bool) {
        self.light = light;
        if light {
            self.wait = wait(60);
        }
    }

    /// `mc_begin` (`0x23C7C8`): the kind, the light tick, no job.
    pub fn begin(&mut self) {
        self.set_light(true);
        self.job = false;
    }

    /// `mc_begin_search` (`0x23C9C0`): the kind, the light tick, a save job
    /// under way.
    pub fn begin_search(&mut self) {
        self.set_light(true);
        self.job = true;
    }

    /// `mc_give_up` (`0x23E908`): the jobs dropped, state 1.
    fn give_up(&mut self, out: &mut Vec<Call>) {
        self.job = false;
        self.second = false;
        self.set_state(1, out);
    }

    /// `mcman_set_state` (`0x23CE10`): a state entered (the enters a good
    /// card meets).
    pub fn set_state(&mut self, state: u8, out: &mut Vec<Call>) {
        match state {
            // Idle: the light tick (a 60-tick wait), the jobs cleared.
            1 => {
                self.set_light(true);
                self.job = false;
                self.second = false;
            }
            2 => self.wait = wait(90),
            // Unless the device is busy or a scan is pending: the port in
            // use selected (the device's `+0x2C`), a scan pending.
            3 => {
                if !self.device.busy() && !self.scan {
                    self.device.select_port();
                    self.scan = true;
                }
            }
            // `+0xC8` cleared; the port selected (`mc_select_port`); a scan
            // pending.
            0x31 => {
                self.device.select_port();
                self.scan = true;
            }
            // The device's listing with the search pattern
            // (`memcard_scan_wide`).
            6 => self.device.scan(),
            0x0D | 0x23 => self.wait = 0,
            // The slot's old save deleted (`memcard_delete_slot`).
            0x0E => {
                self.second = true;
                self.device.delete_slot();
            }
            // The directory and the icon made (`memcard_make_save_dir_wide`).
            0x0F => self.device.make_dir(),
            0x18 => self.second = true,
            // `+0x00`: the save's data built and written (`mc_write_wide`,
            // the device's `+0x12C`).
            0x11 => {
                out.push(Call::WriteStart);
                self.device.write();
                self.wait = wait(60);
            }
            0x19 => {
                self.second = true;
                self.wait = wait(60);
                self.device.delete_slot();
                out.push(Call::Delete);
            }
            0x1B => self.second = false,
            // `+0x18`: the slot read whole (`mc_read_slot`, the device's
            // `+0xEC`).
            0x20 => {
                self.wait = wait(60);
                out.push(Call::ReadStart);
                self.device.read();
            }
            0x37 => out.push(Call::NameExists),
            _ => {}
        }
        self.state = state;
        match state {
            0x09 => out.push(Call::AskOverwrite),
            0x18 => out.push(Call::AskDelete),
            // The port found; the base's `+0x90` (`0x1D81A8`): with one
            // port, port 0, a card there: taken, state 0x36.
            0x32 => self.state = 0x36,
            // The device busy: 0x35; else the listing.
            0x33 => {
                if self.device.busy() {
                    self.state = 0x35;
                } else {
                    self.device.scan();
                }
            }
            // The base's `+0x94` (`0x1D83F0`): its result 1, state 2.
            0x34 => {
                out.push(Call::Listed);
                self.set_state(2, out);
            }
            _ => {}
        }
    }

    /// `mcman_tick` (`0x23D4F0`): the light tick or the full one.
    pub fn tick(&mut self, w: &mut Wants, card: &CardView, bind: Bind) -> Vec<Call> {
        let mut out = Vec::new();
        if self.light {
            self.tick_light(card, bind, &mut out);
        } else {
            self.tick_states(w, card, bind, &mut out);
        }
        out
    }

    /// `mcman_tick_light` (`0x23D538`): the device polled; a pending scan
    /// waits for the device, then is taken; with the device idle, the full
    /// tick back and, outside the scan's states, state 3; then 0x31, 0x33
    /// and 0x36 step.
    fn tick_light(&mut self, card: &CardView, bind: Bind, out: &mut Vec<Call>) {
        self.device.poll(card, bind);
        if self.scan {
            if self.device.busy() {
                return;
            }
            self.scan = false;
        }
        if !self.device.busy() {
            self.light = false;
            if !matches!(self.state, 0x31..=0x34 | 0x36) {
                self.set_state(3, out);
            }
        }
        let idle = !self.device.busy();
        match self.state {
            0x31 if idle => self.set_state(0x32, out),
            0x33 if idle => self.set_state(0x34, out),
            0x36 => self.state36(out),
            _ => {}
        }
    }

    /// `mc_state36` (`0x23E1F8`): the port's card there: a scan
    /// (`mc_scan_start`: its callback `+0xAC`, state 0x33) and `+0x98`.
    fn state36(&mut self, out: &mut Vec<Call>) {
        if self.present() {
            out.push(Call::ScanStart);
            self.set_state(0x33, out);
            out.push(Call::Found);
        }
    }

    /// `mcman_tick_states` (`0x23D6B0`): nothing in state 1; the device
    /// polled; the slot's answers in 7 and 0x1D; with the device idle a
    /// pending scan taken (the next in 5 ticks); every 5 ticks in the
    /// waiting states, the device idle, a scan of the port (its select);
    /// then the state's step.
    fn tick_states(&mut self, w: &mut Wants, card: &CardView, bind: Bind, out: &mut Vec<Call>) {
        if self.state == 1 {
            return;
        }
        self.device.poll(card, bind);
        self.can_save = false;
        self.can_load = false;
        self.holds = false;
        if matches!(self.state, 7 | 0x1D) {
            let holds = Manager::holds_save(card, bind, self.slot);
            self.can_save = self.present();
            self.can_load = self.present() && holds;
            self.holds = self.state == 7 && holds;
        }
        if self.scan && !self.device.busy() {
            self.scan = false;
            self.scan_in = 5;
        }
        if matches!(self.state, 7 | 0x16 | 0x14 | 0x1D | 4 | 0x17 | 0x18 | 9 | 10) {
            self.scan_in -= 1;
            if !self.scan && self.scan_in < 1 && !self.device.busy() {
                self.device.select_port();
                self.scan = true;
            }
        }
        let idle = !self.device.busy();
        match self.state {
            2 => {
                let w0 = self.wait;
                self.wait -= 1;
                if w0 < 1 {
                    self.set_state(3, out);
                }
            }
            // `mc_check_card` (`0x23E418`): once idle, a good card,
            // formatted: 6.
            3 if idle => self.set_state(6, out),
            // `mc_state6` (`0x23EAD8`): the wait, idle; then with a job 7,
            // else 0x1D.
            6 => {
                let w0 = self.wait;
                self.wait -= 1;
                if w0 > 0 || !idle {
                    return;
                }
                self.set_state(if self.job { 7 } else { 0x1D }, out);
            }
            7 => self.ready(w, card, bind, out),
            // Overwrite?: idle: agreed, the save; back, idle.
            9 if idle => {
                if w.overwrite {
                    self.set_state(0x0D, out);
                } else if w.take_back() {
                    self.set_state(1, out);
                }
            }
            // The save: the slot's old save deleted first, then the
            // directory made and written.
            0x0D => self.set_state(if Manager::holds_save(card, bind, self.slot) { 0x0E } else { 0x0F }, out),
            // Deleted, idle: the directory; made, idle: the write.
            0x0E | 0x0F if idle => self.set_state(self.state + 1, out),
            0x10 => self.set_state(0x11, out),
            // `mc_state11` (`0x23F450`): the wait; once the device's part is
            // written (`memcard_write_done`), written whole: the file
            // closed (`mc_close_file`), 0x12.
            0x11 => {
                self.wait -= 1;
                if self.device.write_done() {
                    self.device.close_file();
                    self.set_state(0x12, out);
                }
            }
            // `mc_state12` (`0x23FA90`): the wait out and idle, saved.
            0x12 => {
                self.wait -= 1;
                if self.wait < 1 && idle {
                    out.push(Call::SaveDone);
                    self.set_state(0x13, out);
                }
            }
            0x13 | 0x23 => self.set_state(1, out),
            // Delete?: agreed, deleting; back, given up.
            0x18 => {
                if w.delete {
                    self.set_state(0x19, out);
                } else if w.take_back() {
                    self.give_up(out);
                }
            }
            0x19 if idle => self.set_state(0x1A, out),
            // `mc_state1a` (`0x240738`): the wait out, idle: 0x1B.
            0x1A => {
                if self.wait < 1 {
                    if idle {
                        self.set_state(0x1B, out);
                    }
                } else {
                    self.wait -= 1;
                }
            }
            0x1B if idle => {
                out.push(Call::Deleted);
                self.set_state(6, out);
            }
            0x1D => self.load_check(w, out),
            0x1F => self.set_state(0x20, out),
            // `mc_state20` (`0x240008`): the wait; once the device's part is
            // read (`memcard_read_done`), read whole: checked, the file
            // closed (`mc_load_close`), 0x21.
            0x20 => {
                self.wait -= 1;
                if self.device.read_done() {
                    out.push(Call::Check);
                    self.device.load_close();
                    self.set_state(0x21, out);
                }
            }
            // `mc_state21` (`0x2404A8`), `mc_state22` (`0x23FDD8`): the
            // wait out, idle.
            0x21 => {
                self.wait -= 1;
                if self.wait < 1 && idle {
                    self.set_state(0x22, out);
                }
            }
            0x22 => {
                if self.wait < 1 && idle {
                    self.set_state(0x23, out);
                    out.push(Call::Loaded);
                } else {
                    self.wait -= 1;
                }
            }
            // Once idle: 0x32, 0x34; 0x35, a scan waiting for the device,
            // 0x33.
            0x31 if idle => self.set_state(0x32, out),
            0x33 if idle => self.set_state(0x34, out),
            0x35 if idle => self.set_state(0x33, out),
            0x36 => self.state36(out),
            // `mc_state37` (`0x23E298`): back, the card checked again.
            0x37 if w.take_back() => self.set_state(3, out),
            _ => {}
        }
    }

    /// `mc_ready` (`0x23F570`, state 7): nothing while a scan is pending;
    /// back, idle; no save wanted: the delete agreed with a save in the
    /// slot, 0x18; a save wanted: another slot holding a save of the same
    /// title 0x37, a save in the slot 9 (overwrite?), else 0xD.
    fn ready(&mut self, w: &mut Wants, card: &CardView, bind: Bind, out: &mut Vec<Call>) {
        if self.scan {
            return;
        }
        if w.take_back() {
            self.set_state(1, out);
            return;
        }
        if w.save {
            let same = |i: usize| self.title.as_deref().is_some_and(|t| card.file(bind, i) == Some(t));
            if (0..6).any(|i| Manager::holds_save(card, bind, i) && same(i) && i != self.slot) {
                self.set_state(0x37, out);
                return;
            }
            if Manager::holds_save(card, bind, self.slot) {
                self.set_state(9, out);
                return;
            }
            self.set_state(0x0D, out);
        }
        if w.delete && self.holds {
            self.set_state(0x18, out);
        }
    }

    /// `mc_load_check` (`0x2401A8`, state 0x1D): nothing while a scan is
    /// pending; the callback `+0xA4`; a load wanted of a loadable slot,
    /// 0x1F; back, idle.
    fn load_check(&mut self, w: &mut Wants, out: &mut Vec<Call>) {
        if self.scan {
            return;
        }
        out.push(Call::Scanned);
        if w.load {
            if self.can_load {
                self.set_state(0x1F, out);
            }
            return;
        }
        if w.take_back() {
            self.set_state(1, out);
        }
    }
}

/// A dialog (the base's `fe_memcard_show_dialog`, `0x1D8578`, a
/// `cFEPopupConfirm`): its message, its buttons (`kT_CMNYes`/`kT_CMNNo`,
/// one relabelled, or none while busy) and the default button.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Dialog {
    pub message: String,
    pub buttons: Buttons,
    /// The default button (the confirm popup's `+0xCC`, its describe's 0):
    /// 0 the first, 1 the second (`crate::popup::default_item`; the
    /// questions' 1 lights No, as PCSX2 showed, 2026-10-21).
    pub highlight: u8,
    /// The description's `+0x98` (the popup's `+0x2C0`): its update runs
    /// the parent's first (`0x1CA570`), so the manager ticks under it (the
    /// busy message, the overwrite question).
    pub drive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Buttons {
    None,
    Continue,
    YesNo,
}

impl Buttons {
    /// The description's button count (`+0x00`, the popup's `+0x30C`).
    pub fn count(self) -> i32 {
        match self {
            Buttons::None => 0,
            Buttons::Continue => 1,
            Buttons::YesNo => 2,
        }
    }
}

/// What a memory card state asks of the front end.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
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
    /// `+0x1B4`: a file loaded.
    pub loaded: bool,
    /// `+0x1B0`: a load under way (the finish waits for the manager idle).
    loading: bool,
    /// The open dialog's message (the busy message's text is given it
    /// again only when it changes).
    shown: Option<String>,
    /// `+0x210`: the busy message up, its text the manager's each tick.
    msg: bool,
    /// What the manager asks of the base (`+0x1DC`, `+0x1F4`, `+0x1E0`,
    /// `+0x1E4` left by Back, `+0x1F0`).
    pub wants: Wants,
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
            loaded: false,
            loading: false,
            shown: None,
            msg: false,
            wants: Wants::default(),
            closing: false,
            pending: None,
            manager: Manager::default(),
        }
    }

    /// The base's `0x1D98C8` (`+0x154`): the result neither 0 nor 6, the
    /// manager started, in neither state 1 nor 6 (the device idle and its
    /// card checked).
    fn ready(&self) -> bool {
        !matches!(self.result, 0 | 6) && self.manager.started && !matches!(self.manager.state, 1 | 6)
    }

    /// The finish's condition (`fe_memcard_update`'s result 6): after a
    /// load (`+0x1B0`) the manager idle, else at once (the device idle).
    pub fn may_finish(&self) -> bool {
        self.result == 6 && (!self.loading || self.manager.idle())
    }

    /// `mc_port_name` (`0x241CA0`): the port's number + 1.
    fn port_name(&self) -> String {
        (self.manager.port + 1).to_string()
    }

    /// A string with its `%s` given `arg` (`wstr_sprintf`).
    fn format(ctx: &Ctx, key: &str, arg: &str) -> String {
        ctx.strings.get(name_hash(key)).unwrap_or(key).replacen("%s", arg, 1)
    }

    /// `mc_status_text` (`0x241CF0`) by the manager's state: checking
    /// (0, 2, 3, 6, 7, 0xD, 0x1D, 0x31–0x36), formatting (10, 0xB, 0x27,
    /// 0x28), saving (0xF–0x12), deleting (0x19, 0x1A, 0x2C: no port),
    /// loading (0x1F–0x22), no card (4); else empty.
    fn status(&self, ctx: &Ctx) -> String {
        let key = match self.manager.state {
            0 | 2 | 3 | 6 | 7 | 0x0D | 0x1D | 0x31..=0x36 => "kT_MEMFECheckingCardPS2",
            4 => "kT_MEMOVNotDetectedPS2",
            10 | 0x0B | 0x27 | 0x28 => "kT_MEMFormattingPS2",
            0x0F..=0x12 => "kT_MEMOVSaveSavingPS2NGC",
            0x19 | 0x1A | 0x2C => return ctx.strings.get(name_hash("kT_MEMDeletingPS2")).unwrap_or("").to_string(),
            0x1F..=0x22 => "kT_MEMOVLoadingPS2NGC",
            _ => return String::new(),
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
        self.shown = Some(message.clone());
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
        self.shown = None;
        self.closing = true;
        out.push(Out::CloseDialog);
    }

    /// The dialog gone (its 0x16): the next one to show, if any.
    pub fn dialog_closed(&mut self) -> Option<Dialog> {
        self.closing = false;
        self.pending.take()
    }

    /// `0x1D8DB0` (`+0x17C`): the busy message (step 0x16), no buttons,
    /// `+0x210` set.
    fn busy_dialog(&mut self, ctx: &Ctx, out: &mut Vec<Out>) {
        let m = self.status(ctx);
        self.dialog(0x16, m, Buttons::None, 0, out);
        self.msg = true;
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

    /// The update (`fe_memcard_update`, `0x1D8E28`) after the input: once,
    /// the manager started (`mcman_start`), the list checking and the
    /// manager's state 0x31; the manager's tick (but at the finish: then
    /// only after a load, until it is idle) and its callbacks acted on;
    /// the result's own step (0 the list checking, 2 back to 1); the busy
    /// message in the manager's busy states with no dialog, and while it is
    /// up its text the manager's.
    fn tick(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, card: &CardView, out: &mut Vec<Out>) {
        if !self.started {
            self.manager.start();
            self.list = 1;
            self.started = true;
            self.file_list(ctx, screen, owner, 1);
            let mut calls = Vec::new();
            self.manager.set_state(0x31, &mut calls);
            self.calls(ctx, screen, owner, card, calls, out);
        }
        if self.result != 6 || (self.loading && !self.manager.idle()) {
            let calls = self.manager.tick(&mut self.wants, card, self.bind);
            self.calls(ctx, screen, owner, card, calls, out);
        }
        match self.result {
            // `0x1D93B0` (`+0xFC`).
            0 if self.list != 1 => self.file_list(ctx, screen, owner, 1),
            // `0x1D93F8` (`+0x104`).
            2 => self.result = 1,
            _ => {}
        }
        if !self.msg && self.manager.busy_state() {
            self.busy_dialog(ctx, out);
        } else if self.msg && self.step == 0x16 {
            let m = self.status(ctx);
            if self.shown.as_deref() != Some(m.as_str()) {
                self.dialog(0x16, m, Buttons::None, 0, out);
            }
        }
    }

    /// The manager's callbacks, by the base's handlers.
    fn calls(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, card: &CardView, calls: Vec<Call>, out: &mut Vec<Out>) {
        for c in calls {
            match c {
                // `0x1D83A0`: the list showing the card while the result is
                // 0.
                Call::Found => {
                    if self.list != 2 && self.result == 0 {
                        self.file_list(ctx, screen, owner, 2);
                    }
                }
                // `0x1D83F0`: result 1; the card usable, the list.
                Call::Listed => {
                    self.result = 1;
                    if self.manager.present() && self.list != 3 {
                        self.file_list(ctx, screen, owner, 3);
                    }
                }
                c => self.call(ctx, card, c, out),
            }
        }
    }

    /// A callback that doesn't touch the screen.
    fn call(&mut self, ctx: &Ctx, card: &CardView, c: Call, out: &mut Vec<Out>) {
        let text = |key: &str| ctx.strings.get(name_hash(key)).unwrap_or(key).to_string();
        {
            match c {
                // `0x1D59E8`: the save's data written; the busy message if
                // none is up.
                Call::WriteStart => {
                    out.push(Out::Job(Job::Save { bind: self.bind, slot: self.manager.slot }));
                    if !self.msg {
                        self.busy_dialog(ctx, out);
                    }
                }
                // `0x1D66F8`: `0x1D8C80` (no save wanted, result 1, not
                // busy), the overwrite cleared, step 5 `kT_MEMOVSaveDone`
                // with Continue.
                Call::SaveDone => {
                    self.wants.save = false;
                    self.result = 1;
                    self.busy = false;
                    self.wants.overwrite = false;
                    self.dialog(5, text("kT_MEMOVSaveDone"), Buttons::Continue, 0, out);
                }
                // `0x1D5E38`: loading, nothing loaded yet; the slot.
                Call::ReadStart => {
                    self.loading = true;
                    self.loaded = false;
                    self.manager.slot = self.chosen;
                }
                // `fe_memcard_on_loaded`: the file read taken.
                Call::Check => out.push(Out::Job(Job::Load { bind: self.bind, slot: self.manager.slot })),
                // `0x1D6810`: no load wanted, loaded, not busy; step 6
                // `kT_MEMOVLoadDone` with Continue.
                Call::Loaded => {
                    self.wants.load = false;
                    self.loaded = true;
                    self.busy = false;
                    self.dialog(6, text("kT_MEMOVLoadDone"), Buttons::Continue, 0, out);
                }
                Call::Delete => out.push(Out::Job(Job::Delete { bind: self.bind, slot: self.manager.slot })),
                // `0x1D7F18`: step 7 `kT_MEMDeleteSuccess` with Continue;
                // a delete's result 4 back to 1.
                Call::Deleted => {
                    self.dialog(7, text("kT_MEMDeleteSuccess"), Buttons::Continue, 0, out);
                    if self.result == 4 {
                        self.result = 1;
                    }
                }
                // `0x1D6930` (step 1): `kT_MEMOVOverWriteFile` with the
                // slot's name, Yes and No, No highlighted (default 1).
                Call::AskOverwrite => {
                    let m = Base::format(ctx, "kT_MEMOVOverWriteFile", &self.file_name(ctx, card, self.manager.slot));
                    self.dialog(1, m, Buttons::YesNo, 1, out);
                }
                // `0x1D76D0` (step 3): with saves on the card,
                // `kT_MEMConfirmDeletePS2` with the slot's name, Yes and
                // No, No highlighted (`+0xCC(1)`); else a delete's flags
                // dropped.
                Call::AskDelete => {
                    if (0..self.bind.files()).any(|i| card.file(self.bind, i).is_some()) {
                        let m = Base::format(ctx, "kT_MEMConfirmDeletePS2", &self.file_name(ctx, card, self.manager.slot));
                        self.dialog(3, m, Buttons::YesNo, 1, out);
                    } else if self.result == 4 {
                        self.wants.delete = false;
                        self.busy = false;
                    }
                }
                // `0x1D7CB0` (step 23): `kT_FENameAlreadyExists`, Continue.
                Call::NameExists => self.dialog(0x17, text("kT_FENameAlreadyExists"), Buttons::Continue, 0, out),
                Call::Found | Call::Listed | Call::ScanStart | Call::Scanned => {}
            }
        }
    }

    /// The save asked for (`fe_profileload_save` `0x18FCD0`, the device
    /// select's and the race's save screens' chosen): `mc_begin_search`,
    /// result 3, busy, a save wanted; `busy` the busy message too.
    fn save(&mut self, ctx: &Ctx, slot: usize, busy: bool, out: &mut Vec<Out>) {
        self.manager.slot = slot;
        self.manager.begin_search();
        self.result = 3;
        self.busy = true;
        self.wants.save = true;
        if busy && !self.msg {
            self.busy_dialog(ctx, out);
        }
    }

    /// Back (the derived states' event 6): left by Back (`+0x1E4`); with
    /// the result 0, 1 or 2 the manager's state 0; result 6.
    fn back(&mut self) {
        self.wants.back = true;
        if matches!(self.result, 0..=2) {
            let mut calls = Vec::new();
            self.manager.set_state(0, &mut calls);
        }
        self.result = 6;
    }

    /// A delete asked for (the derived states' event 7, with a save in the
    /// row and the result 1): busy, result 4, the full tick, the manager's
    /// state 0x18 (its question).
    fn delete(&mut self, ctx: &Ctx, card: &CardView, slot: usize, out: &mut Vec<Out>) {
        self.manager.slot = slot;
        self.busy = true;
        self.result = 4;
        self.manager.set_light(false);
        let mut calls = Vec::new();
        self.manager.set_state(0x18, &mut calls);
        for c in calls {
            self.call(ctx, card, c, out);
        }
    }

    /// `fe_memcard_cancelled` (`0x1D8C28`, `+0x14C`): every pending flag
    /// cleared, left by Back, result 2.
    fn cancel(&mut self) {
        self.busy = false;
        self.loading = false;
        self.wants = Wants { back: true, ..Wants::default() };
        self.result = 2;
    }

    /// `fe_memcard_answer` (`0x1D8748`, the dialog's news 0x0F + n): by
    /// the step; every dialog but the busy one closes after its answer,
    /// and the busy message is down (`+0x210`).
    pub fn answer(&mut self, ctx: &Ctx, card: &CardView, button: u32, out: &mut Vec<Out>) {
        let _ = card;
        match self.step {
            // Overwrite: the first agrees (result 3), the other cancels.
            1 => {
                if button == 0 {
                    self.result = 3;
                    self.wants.overwrite = true;
                } else {
                    self.cancel();
                }
            }
            // Unsaved changes lost: the first loads (`0x1D86F8`: a load
            // wanted, busy, result 5, the busy message in its place), the
            // other back to the list.
            2 => {
                if button == 0 {
                    self.wants.load = true;
                    self.busy = true;
                    self.result = 5;
                    self.busy_dialog(ctx, out);
                } else {
                    self.result = 1;
                }
            }
            // Delete: the first agrees, the other cancels.
            3 => {
                self.loading = false;
                if button == 0 {
                    self.wants.delete = true;
                    self.busy = true;
                } else {
                    self.cancel();
                }
            }
            // Saved, loaded: finished (`0x1D86E8`, result 6).
            5 | 6 => self.result = 6,
            // Deleted: not busy, the delete done; a load wanted cancelled,
            // a save wanted busy again.
            7 => {
                self.busy = false;
                self.wants.delete = false;
                if self.wants.load {
                    self.cancel();
                }
                if self.wants.save {
                    self.busy = true;
                }
            }
            // The name taken: cancelled.
            0x17 => self.cancel(),
            _ => {}
        }
        if self.step != 0x16 {
            self.close_dialog(out);
        }
        self.msg = false;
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
            // The list on (`+0x11C(3)`), then `+0x15C` (`0x1D92A0`): the
            // menu kept on a row it may stop on, that row the file chosen
            // (`+0x1C4`).
            if self.list != 3 {
                self.file_list(ctx, screen, owner, 3);
            }
            if let Some(k) = screen.find_name("onmenu")
                && matches!(screen.elements[k].data, crate::ui::Data::Menu(_))
            {
                self.chosen = usize::from(screen.menu_keep(ctx, owner, k));
            }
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
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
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
        self.base.tick(ctx, screen, owner, card, &mut out);
        if self.base.may_finish() {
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
                u32::from(self.base.loaded && !self.base.wants.back && self.base.bind == Bind::Replay)
            };
            out.push(Out::Finish(self.back_choice));
        }
        self.base.finished = true;
    }

    /// `fe_devselect_event` (`0x18DED8`): chosen (5): not busy, the list
    /// up and the row usable, the row the manager's slot: the settings'
    /// save saves (`mc_begin_search(2, −1)`, result 3, the busy message);
    /// a load with a file in the row `mc_begin` and its question (step 2),
    /// without one the busy message. Back (6): not busy or done, the
    /// base's back. Square (7, a save's delete): with a card, the row the
    /// slot; in result 1 with a file in it, the delete.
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
                b.manager.slot = b.chosen;
                if b.bind == Bind::Settings && self.save {
                    let slot = b.chosen;
                    b.save(ctx, slot, true, &mut out);
                } else if card.file(b.bind, b.chosen).is_some() {
                    b.manager.begin();
                    b.question_load(ctx, &mut out);
                } else {
                    b.busy_dialog(ctx, &mut out);
                }
            }
            6 => {
                self.chose = false;
                if b.busy || b.result == 6 {
                    return out;
                }
                b.back();
            }
            7 if !b.busy && b.result != 6 && self.save && b.manager.present() => {
                b.chosen = value as usize;
                b.manager.slot = b.chosen;
                if b.result == 1 && card.file(b.bind, b.chosen).is_some() {
                    let slot = b.chosen;
                    b.delete(ctx, card, slot, &mut out);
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
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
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
        self.base.tick(ctx, screen, owner, card, &mut out);
        if self.base.may_finish() {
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
    /// only with the list on, the row the slot and saved
    /// (`mc_begin_search` of the base's kind, result 3, a save wanted; over
    /// a save the manager asks first); Square (7), unless finished, with a
    /// card in the port, the row the slot; in result 1 with a file in it,
    /// the delete (the manager's state 0x18); Back (6), unless finished,
    /// the base's back.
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
                b.save(ctx, slot, false, &mut out);
            }
            7 if b.manager.present() => {
                b.chosen = value as usize;
                b.manager.slot = b.chosen;
                if b.result == 1 && card.file(b.bind, b.chosen).is_some() {
                    let slot = b.chosen;
                    b.delete(ctx, card, slot, &mut out);
                }
            }
            6 => b.back(),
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

/// The profile save in a race (overlay 36, `memcard_save_state_new`
/// `0x2110D0(mem, engine, pads, purpose)`, vtable `0x472568`; read
/// 2026-10-20, `docs/code/ui-2.md`, *The profile save*): the career's
/// profile into one of the card's six profile files, on
/// `121Profilesave_pda` over the memory card base (kind 0), the name asked
/// with the keyboard before a save.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProfileSave {
    pub base: Base,
    /// `+0x278`: 0x2A from the options' Save, 0x18 from Quit to Main's
    /// question (dialog 38), whose finish leaves the race.
    pub purpose: u32,
    /// `+0x1CC`: NewPlayer's slot whose pad is in the pads (the first, 0).
    pub player: u8,
}

/// The rows of `121Profilesave_pda`.
const PROFILE_SAVE_ROWS: [&str; 6] = ["player1", "player2", "player3", "player4", "player5", "player6"];

impl ProfileSave {
    pub fn new(purpose: u32) -> ProfileSave {
        ProfileSave { base: Base::new(Bind::Profile), purpose, player: 0 }
    }

    /// `0x2111E8` after the screen is loaded: the rows numbered
    /// (`0x2120C8`: the texts `1`–`6` their numbers, `player1`–`player6`
    /// the values 0–5).
    pub fn setup(&self, screen: &mut Screen) {
        for i in 1..7 {
            if let Some(k) = screen.find_name(&i.to_string()) {
                screen.set_text_raw(k, &i.to_string());
            }
            if let Some(k) = screen.find_name(&format!("player{i}")) {
                screen.elements[k].value = (i - 1) as u32;
            }
        }
    }

    /// The base's start (`0x1D9860`): `text box message` hidden.
    pub fn start(&self, screen: &mut Screen) {
        drawn(screen, "text box message", false);
    }

    /// `fe_memcard_update` with this state's slots: the manager's tick and
    /// the result's work (6, once the manager is idle, the finish,
    /// `0x211AF0`); the rows (`0x211268`: the card checked, the list on and
    /// `0x2113C8`, as the replay's rows with the six profile rows, the
    /// status in `Memory card text`, the arrows `arrowleft` and
    /// `arrowright`); with no dialog or keyboard and the card ready the
    /// button help (`0x2119B8`: `delete text` and `ps2sq` for a file in the
    /// row; `0x211A50`: `x_save` and `ps2x`).
    pub fn update(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, card: &CardView) -> Vec<Out> {
        let mut out = Vec::new();
        self.base.tick(ctx, screen, owner, card, &mut out);
        if self.base.may_finish() {
            if !self.base.finished {
                out.push(Out::Finish(self.purpose));
            }
            self.base.finished = true;
        }
        let rows: Vec<_> = PROFILE_SAVE_ROWS.iter().map(|r| (r.to_string(), None, None)).collect();
        self.base.rows_into(ctx, screen, owner, card, &rows, false, ("arrowleft", "arrowright"), "Memory card text");
        if !self.base.dialog && !self.base.keyboard && self.base.ready() {
            let row = self.base.row(screen);
            let file = card.file(Bind::Profile, row).is_some();
            drawn(screen, "delete text", file);
            drawn(screen, "ps2sq", file);
            self.base.may_delete = file;
            drawn(screen, "x_save", true);
            drawn(screen, "ps2x", true);
            self.base.may_use = true;
        }
        out
    }

    /// The events (`0x211C10`). Chosen (5), not busy, the list on: the row
    /// the file chosen; in result 1 the keyboard for the name, from the
    /// slot's (`fe_keyboard_new`, `kT_KEYUserName`). Back (6), not busy
    /// and not finished: the base's back. Square (7), not busy and not
    /// finished, with a card in the port: the row chosen; in result 1 with
    /// a file in it the delete (the manager's state 0x18).
    pub fn event(&mut self, ctx: &Ctx, card: &CardView, value: u32, event: u32, slot_name: &str) -> Vec<Out> {
        let mut out = Vec::new();
        let b = &mut self.base;
        if b.busy {
            return out;
        }
        match event {
            5 if b.list == 3 => {
                b.chosen = value as usize;
                b.manager.slot = b.chosen;
                if b.result == 1 && !b.keyboard {
                    b.keyboard = true;
                    out.push(Out::Keyboard(slot_name.to_string()));
                }
            }
            6 if b.result != 6 => b.back(),
            7 if b.result != 6 && b.manager.present() => {
                b.chosen = value as usize;
                b.manager.slot = b.chosen;
                if b.result == 1 && card.file(Bind::Profile, b.chosen).is_some() {
                    let slot = b.chosen;
                    b.delete(ctx, card, slot, &mut out);
                }
            }
            _ => {}
        }
        out
    }

    /// The keyboard's Enter (0xD): the text the manager's save name
    /// (`+0x276`), an empty one `kT_MEMPlayerName` with the slot + 1; the
    /// slot's name (`newplayer_set_slot_name`, the caller's) and the save
    /// (`mc_begin_search(manager, 1, slot)`, result 3, busy).
    pub fn named(&mut self, ctx: &Ctx, text: &str) -> (String, Vec<Out>) {
        let name = if text.is_empty() {
            let f = ctx.strings.get(name_hash("kT_MEMPlayerName")).unwrap_or("PLAYER %d");
            f.replacen("%d", &(u32::from(self.player) + 1).to_string(), 1)
        } else {
            text.to_string()
        };
        let mut out = Vec::new();
        self.base.manager.title = Some(name.clone());
        let slot = self.base.chosen;
        self.base.save(ctx, slot, true, &mut out);
        (name, out)
    }

    /// The answers (`0x211B80`): chosen and Square (6, 8) the thread and
    /// sound with a card in the port, the thread alone without; 9 the
    /// thread; the rest both.
    pub fn answer(&self, n: u32) -> u32 {
        match n {
            6 | 8 if self.base.manager.present() => 0x101,
            6 | 8 | 9 => 0x100,
            _ => 0x101,
        }
    }
}

/// The race's memory card states over the base: the replay's and records'
/// save (18, 19) or the profile save (36).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum CardState {
    Race(SaveRace),
    Profile(ProfileSave),
}

impl CardState {
    pub fn base(&self) -> &Base {
        match self {
            CardState::Race(s) => &s.base,
            CardState::Profile(s) => &s.base,
        }
    }

    pub fn base_mut(&mut self) -> &mut Base {
        match self {
            CardState::Race(s) => &mut s.base,
            CardState::Profile(s) => &mut s.base,
        }
    }

    /// The replay's save (18).
    pub fn replay(&self) -> bool {
        matches!(self, CardState::Race(s) if s.replay())
    }

    pub fn start(&self, screen: &mut Screen) {
        match self {
            CardState::Race(s) => s.start(screen),
            CardState::Profile(s) => s.start(screen),
        }
    }

    pub fn update(&mut self, ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, card: &CardView) -> Vec<Out> {
        match self {
            CardState::Race(s) => s.update(ctx, screen, owner, card),
            CardState::Profile(s) => s.update(ctx, screen, owner, card),
        }
    }

    pub fn event(&mut self, ctx: &Ctx, card: &CardView, value: u32, event: u32, slot_name: &str) -> Vec<Out> {
        match self {
            CardState::Race(s) => s.event(ctx, card, value, event),
            CardState::Profile(s) => s.event(ctx, card, value, event, slot_name),
        }
    }

    pub fn answer(&self, n: u32) -> u32 {
        match self {
            CardState::Race(_) => SaveRace::answer(n),
            CardState::Profile(s) => s.answer(n),
        }
    }
}

/// The memory card check at start-up (`cFEStateMemCard`, 0x248 bytes,
/// `fe_startcard_new` `0x186A78`, vtable `0x46B1B0`; `docs/code/frontend.md`,
/// *At start-up*), which StartScreen pushes on its UI engine
/// (`startscreen_load` `0x232A60`): the card's files counted kind by kind,
/// then the settings loaded when there are any and the newest profile
/// after them (or alone), with `@loadanim` on `exclam` and the manager's
/// status in `mc messages`; then the FEModule asked for
/// (`game_new_femodule`, [`Out::Finish`]). Its questions (no card,
/// unformatted, no space: `fe_startcard_no_card` and the others) can't come
/// with the stand-in card.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StartCard {
    pub base: Base,
    /// gp−0x1C34: the phase (0–2 the scans of the settings, the profiles
    /// and the replays, 3 scanned, 4 the settings' load, 5 the profile's).
    phase: u8,
    /// `+0x22C`: a bit per kind with no file (0 the profiles, 1 the
    /// settings, 2 the replays); `+0x238` its copy once scanned.
    missing: u32,
    scanned: u32,
    /// `+0x234`: the scans' result acted on.
    acted: bool,
    /// gp−0x1C3C: the profile to load (the newest file, else 0).
    newest: usize,
    /// `+0x1AC`: done (the FEModule asked for once).
    done: bool,
}

impl Default for StartCard {
    fn default() -> Self {
        StartCard::new()
    }
}

/// An owner that hears nothing (the start-up check takes no input:
/// `0x187C80` answers 0).
struct Deaf;

impl Owner for Deaf {
    fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}

    fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
        0
    }
}

/// `@loadanim`'s mode on `exclam` (`0x39F818(…, 9, 0, 0)`).
const LOADANIM_MODE: u8 = 9;

impl StartCard {
    /// `fe_startcard_new`: the base bound to the settings (kind 2), the
    /// phase 0, the profile 0, the masks all set, nothing acted on, its
    /// step 0x1A.
    pub fn new() -> StartCard {
        let mut base = Base::new(Bind::Settings);
        base.step = 0x1A;
        StartCard { base, phase: 0, missing: u32::MAX, scanned: u32::MAX, acted: false, newest: 0, done: false }
    }

    /// `fe_startcard_setup` (`0x186BC0`), the screen `06cAutoload` loaded
    /// and its thread 0 played by the caller: `mc messages` hidden.
    pub fn setup(&self, screen: &mut Screen) {
        drawn(screen, "mc messages", false);
    }

    /// `fe_startcard_update` (`0x186C60`): the base's update
    /// (`fe_memcard_update` with this state's methods: its callbacks, its
    /// finish `0x187558`, its rows `0x187718`; no busy message, its
    /// `+0x204` being 1), then, with the manager idle or the result 6,
    /// `exclam`'s anim stopped (`0x39F888`) and `mc messages` hidden.
    /// `newest` is the device's newest profile file (`+0x8C`), `jobs` the
    /// loads for the card file.
    pub fn update(&mut self, ctx: &Ctx, screen: &mut Screen, card: &CardView, newest: Option<usize>) -> Vec<Out> {
        let mut out = Vec::new();
        let owner = &mut Deaf;
        let b = &mut self.base;
        if !b.started {
            b.manager.start();
            b.list = 1;
            b.started = true;
            b.file_list(ctx, screen, owner, 1);
            let mut calls = Vec::new();
            b.manager.set_state(0x31, &mut calls);
            self.calls(ctx, screen, card, newest, calls, &mut out);
        }
        let b = &mut self.base;
        if b.result != 6 || (b.loading && !b.manager.idle()) {
            let calls = b.manager.tick(&mut b.wants, card, b.bind);
            self.calls(ctx, screen, card, newest, calls, &mut out);
        }
        let b = &mut self.base;
        match b.result {
            0 if b.list != 1 => b.file_list(ctx, screen, owner, 1),
            2 => b.result = 1,
            6 if b.may_finish() => self.finish(ctx, screen, &mut out),
            _ => {}
        }
        self.rows(ctx, screen);
        if self.base.manager.idle() || self.base.result == 6 {
            if let Some(k) = screen.find_name("exclam") {
                screen.stop_anim(k);
            }
            drawn(screen, "mc messages", false);
        }
        out
    }

    /// The manager's callbacks: this state's (`+0xA4`, `+0x94`, `+0xAC`)
    /// over the base's, and the load's end by `+0x144` (`0x1D86E8`, the
    /// result 6) where the base would ask Continue (`0x1D6810` with
    /// `+0x204` set).
    fn calls(&mut self, ctx: &Ctx, screen: &mut Screen, card: &CardView, newest: Option<usize>, calls: Vec<Call>, out: &mut Vec<Out>) {
        for c in calls {
            match c {
                // `fe_startcard_begin` (`0x1872A0`): phase 0, every kind
                // missing, nothing acted on, `mc_begin` of the settings.
                Call::ScanStart => {
                    self.phase = 0;
                    self.missing = u32::MAX;
                    self.acted = false;
                    self.base.manager.begin();
                }
                // `fe_startcard_msg_cleared` (`0x1871F0`): the base's
                // `0x1D83F0`, then the phase's step.
                Call::Listed => {
                    self.base.calls(ctx, screen, &mut Deaf, card, vec![Call::Listed], out);
                    self.step(card, newest);
                }
                Call::Scanned => self.scanned_now(ctx, screen, out),
                Call::Loaded => {
                    self.base.wants.load = false;
                    self.base.loaded = true;
                    self.base.busy = false;
                    self.base.result = 6;
                }
                c => self.base.calls(ctx, screen, &mut Deaf, card, vec![c], out),
            }
        }
    }

    /// `fe_startcard_step` (`0x187AA8`): the files the last scan found
    /// clear its kind's bit; phase 0 (the settings) then the profiles'
    /// scan, phase 1 (the profiles: the newest file taken, in the first
    /// port) then the replays', phase 2 (the replays) and 3 the mask kept
    /// (`+0x238`) and the scans' result not yet acted on.
    fn step(&mut self, card: &CardView, newest: Option<usize>) {
        let found = |bind: Bind| (0..bind.files()).any(|i| card.file(bind, i).is_some());
        let mut calls = Vec::new();
        match self.phase {
            0 => {
                if found(Bind::Settings) {
                    self.missing &= !2;
                }
                self.base.manager.begin();
                self.base.manager.set_state(0x33, &mut calls);
                self.phase = 1;
                self.base.bind = Bind::Profile;
            }
            1 => {
                if found(Bind::Profile) {
                    self.missing &= !1;
                }
                if self.base.manager.port == 0 {
                    self.newest = newest.unwrap_or(0);
                }
                self.base.manager.begin();
                self.base.manager.set_state(0x33, &mut calls);
                self.phase = 2;
                self.base.bind = Bind::Replay;
            }
            2 | 3 => {
                if self.phase == 2 {
                    if found(Bind::Replay) {
                        self.missing &= !4;
                    }
                    self.phase = 3;
                }
                if self.base.manager.port == 0 {
                    self.scanned = self.missing;
                }
                self.acted = false;
            }
            _ => {}
        }
    }

    /// `fe_startcard_scanned` (`0x187000`): once, the card having room
    /// (the stand-in's always has), the next load (`0x1872E0`).
    fn scanned_now(&mut self, ctx: &Ctx, screen: &mut Screen, out: &mut Vec<Out>) {
        if self.acted {
            return;
        }
        self.acted = true;
        if self.scanned & 2 == 0 {
            self.base.manager.port = 0;
            self.load(ctx, screen, Bind::Settings);
        } else if self.scanned & 1 != 0 {
            self.finished(out);
        } else {
            self.base.manager.port = 0;
            self.load(ctx, screen, Bind::Profile);
        }
    }

    /// `fe_startcard_load_settings` (`0x187990`, phase 4: the settings'
    /// file) or `fe_startcard_load_profile` (`0x187820`, phase 5: the
    /// newest profile file): the result 5, the base's kind and file,
    /// `mc_begin`, the manager's state 0x35, `@loadanim` on `exclam`, a
    /// load wanted (`0x1D9350`), busy.
    fn load(&mut self, ctx: &Ctx, screen: &mut Screen, bind: Bind) {
        let b = &mut self.base;
        b.result = 5;
        b.bind = bind;
        (self.phase, b.chosen) = if bind == Bind::Settings { (4, 0) } else { (5, self.newest) };
        b.manager.begin();
        if bind == Bind::Profile {
            b.manager.slot = self.newest;
        }
        b.manager.set_state(0x35, &mut Vec::new());
        if let Some(k) = screen.find_name("exclam") {
            screen.animate(ctx, k, name_hash("@loadanim"), LOADANIM_MODE);
        }
        b.wants.load = true;
        b.busy = true;
    }

    /// `fe_startcard_finish` (`0x187558`, at the result 6 once the manager
    /// is idle): not once done; after the settings with a profile file on
    /// the card, the manager reset (`mc_reset`) and the profile's load;
    /// else done.
    fn finish(&mut self, ctx: &Ctx, screen: &mut Screen, out: &mut Vec<Out>) {
        if self.done {
            return;
        }
        if self.phase == 4 && self.scanned & 1 == 0 {
            self.base.manager.reset();
            self.load(ctx, screen, Bind::Profile);
        } else {
            self.finished(out);
        }
    }

    /// `fe_startcard_done` (`0x187388`): the result 6, and the first time
    /// the FEModule asked for (`game_new_femodule`).
    fn finished(&mut self, out: &mut Vec<Out>) {
        self.base.result = 6;
        if !self.done {
            out.push(Out::Finish(6));
        }
        self.done = true;
    }

    /// Whether the FEModule has been asked for.
    pub fn done(&self) -> bool {
        self.done
    }

    /// `fe_startcard_rows` (`0x187718`): `mc messages` the manager's status
    /// (`mc_status_text`), shown, in its scans' and loads' states (0x1F–
    /// 0x22, 0x31–0x36, 2, 3, 6), else hidden.
    fn rows(&mut self, ctx: &Ctx, screen: &mut Screen) {
        let Some(k) = screen.find_name("mc messages") else { return };
        if matches!(self.base.manager.state, 0x1F..=0x22 | 0x31..=0x36 | 2 | 3 | 6) {
            let text = self.base.status(ctx);
            screen.set_text_wrapped(ctx, k, &text);
            screen.set_drawn(k, true);
        } else {
            screen.set_drawn(k, false);
        }
    }
}

impl Base {
    /// `0x1D6A28` (step 2):`kT_POPUP200CreateEdit`, Yes and No, No
    /// highlighted (`+0xCC(1)`).
    fn question_load(&mut self, ctx: &Ctx, out: &mut Vec<Out>) {
        let m = ctx.strings.get(name_hash("kT_POPUP200CreateEdit")).unwrap_or("").to_string();
        self.dialog(2, m, Buttons::YesNo, 1, out);
    }
}

/// `cFEStateProfileLoad` (id 35, 0x280 bytes, vtable `0x46BC10`;
/// `fe_profileload_new` `0x18ECD8(…, kind, pads)`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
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
        self.base.tick(ctx, screen, owner, card, &mut out);
        if self.base.may_finish() {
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
                b.manager.slot = b.chosen;
                if self.kind == 2 {
                    if b.may_use {
                        b.manager.begin();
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
                b.back();
            }
            7 if !b.busy && b.result != 6 && self.kind != 2 && b.may_delete && b.manager.present() => {
                b.chosen = value as usize;
                b.manager.slot = b.chosen;
                if b.result == 1 && card.file(Bind::Profile, b.chosen).is_some() {
                    let slot = b.chosen;
                    b.delete(ctx, card, slot, &mut out);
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
        let _ = card;
        let mut out = Vec::new();
        self.base.manager.title = Some(name.clone());
        if self.base.may_use {
            let slot = self.base.chosen;
            self.base.save(ctx, slot, true, &mut out);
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

    /// The `fast-loads` cap: none leaves the waits, one holds them to it.
    #[test]
    fn waits_capped_only_with_a_cap() {
        assert_eq!((capped(60, -1), capped(90, -1)), (60, 90));
        assert_eq!((capped(60, 0), capped(90, 15), capped(12, 15)), (0, 15, 12));
    }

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

    /// The manager over the stand-in card: the start's scan lists the card
    /// on the third tick; a save waits out state 6's 60 ticks, makes the
    /// directory, writes for 60 ticks and is done; a save under a title
    /// another slot holds asks first (0x37).
    #[test]
    fn the_manager_saves_and_lists() {
        let card = CardView::default();
        let mut m = Manager::default();
        let mut w = Wants::default();
        let mut calls = Vec::new();
        m.start();
        m.set_state(0x31, &mut calls);
        let mut ticks = Vec::new();
        for t in 1..200 {
            for c in m.tick(&mut w, &card, Bind::Profile) {
                ticks.push((t, c));
            }
        }
        ticks.retain(|t| t.1 != Call::Scanned);
        assert_eq!(ticks, [(3, Call::ScanStart), (3, Call::Found), (7, Call::Listed)]);
        assert_eq!(m.state, 0x1D);
        m.slot = 2;
        m.begin_search();
        w.save = true;
        let mut ticks = Vec::new();
        for t in 1..300 {
            for c in m.tick(&mut w, &card, Bind::Profile) {
                ticks.push((t, c));
            }
            if ticks.last().is_some_and(|c| c.1 == Call::SaveDone) {
                break;
            }
        }
        let at = |c: Call| ticks.iter().find(|t| t.1 == c).map(|t| t.0);
        let (write, done) = (at(Call::WriteStart).unwrap(), at(Call::SaveDone).unwrap());
        assert!((76..=80).contains(&write), "{write}");
        assert_eq!(done - write, 60);
        let card = CardView { profiles: [Some("MARCUS".into()), None, None, None, None, None], ..CardView::default() };
        m.title = Some("MARCUS".into());
        m.begin_search();
        let mut seen = Vec::new();
        for _ in 0..100 {
            seen.extend(m.tick(&mut w, &card, Bind::Profile));
        }
        assert_eq!((seen, m.state), (vec![Call::NameExists], 0x37));
    }

    /// The start-up check: the three scans, then the settings' load, then
    /// the newest profile's, then the FEModule; on an empty card, the
    /// FEModule once scanned.
    #[test]
    fn the_start_up_check_loads_the_settings_then_the_newest_profile() {
        let font = crate::font::tests::font();
        let strings = crate::ui::Strings::default();
        let lui = ssx3_formats::lui::Lui::default();
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&font, &font] };
        let run = |card: &CardView| {
            let mut screen = Screen::default();
            let mut s = StartCard::new();
            let mut seen = Vec::new();
            for t in 0..3000 {
                for o in s.update(&ctx, &mut screen, card, Some(2)) {
                    seen.push((t, o));
                }
                if s.done() {
                    break;
                }
            }
            seen
        };
        let card = CardView { settings: Some("OPTIONS".into()), profiles: [None, None, Some("A".into()), None, None, None], ..CardView::default() };
        let seen = run(&card);
        let jobs: Vec<_> = seen.iter().filter_map(|(_, o)| if let Out::Job(j) = o { Some(*j) } else { None }).collect();
        assert_eq!(jobs, [Job::Load { bind: Bind::Settings, slot: 0 }, Job::Load { bind: Bind::Profile, slot: 2 }]);
        let (end, last) = seen.last().unwrap();
        assert_eq!(last, &Out::Finish(6));
        assert!(*end > 300, "{end}");
        let seen = run(&CardView::default());
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].0 > 100 && seen[0].0 < 120, "{seen:?}");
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
