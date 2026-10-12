//! The game's replays: the GameModule's `Replay` (`+0x28`, 0x688 bytes,
//! built at `0x26ECE0`, set up at `0x26EEA8`), `docs/code/replays.md`.
//! (Not [`crate::replay`], which replays a trace of the game through the
//! port.)
//!
//! A race is recorded as **snapshots of the whole game and each human
//! player's pad words**: the frame taken as the recording starts (tick 0,
//! kept), one every 60 ticks after (kept only until the next), and one as it
//! closes at the finish (kept); and per player a channel of the pad word
//! `player_make_input` built each tick, run-length coded. Playing back
//! restores a frame (`snapshot_save`'s state: the random numbers, the
//! riders, the scripts, the game's states…) and lets the world run again
//! with the recorded words in place of the pads: the AI riders and the
//! scripts draw the same random numbers again, so the race comes out the
//! same. Nothing else is recorded.
//!
//! The replay doesn't know what a snapshot holds: the host saves and
//! restores it ([`Host`]), and gives the replay's cameras, music and sounds.

/// A key frame every 60 ticks (`replay_tick`, `0x26F1D0`: `tick % 0x3C`).
pub const FRAME_EVERY: u32 = 60;

/// The replay cameras the debug selector's index picks (`0x445038`, nine:
/// `replay_cameras` `0x26EB00`, cycled by `ReplayCycleCamera`): 0x5D the
/// game's own (the triggers' cameras, `docs/code/camera.md`), Manual,
/// Near, Mid, Far, and the four fixed Relatives.
pub const CAMERAS: [u32; 9] = [0x5D, 0x0B, 0x3C, 0x3D, 0x3E, 0x5E, 0x5F, 0x60, 0x61];

/// A run's longest count: the entry's low 12 bits (`0x26CFD8`).
const RUN_MAX: u16 = 0xFFF;

/// A channel's most runs (`replay_channel_new_run`, `0x26CF50`): a new run
/// past them stores nothing and holds the replay for [`HOLD_TICKS`].
pub const RUNS_MAX: usize = 4096;

/// The countdown a full channel sets (`0x26CF50`: `+0x614` = 180).
const HOLD_TICKS: i32 = 180;

/// One player's recorded pad words (`0x26CE90`–`0x26D200`): runs of equal
/// words, each word (8 bytes) with its run's length in its low 12 bits
/// (`player_make_input` leaves them clear). The port records its own
/// input value in place of the packed word ([`docs/deviations.md`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Channel<T> {
    /// `+0x0C` the entries and `+0x00` their count.
    pub runs: Vec<(u16, T)>,
    /// `+0x04` the entry being read and `+0x08` how many of its ticks are
    /// left.
    index: usize,
    left: u32,
}

impl<T: Clone + PartialEq> Channel<T> {
    /// `0x26CE90`: emptied.
    pub fn reset(&mut self) {
        self.runs.clear();
        self.index = 0;
        self.left = 0;
    }

    /// `0x26CFD8`: a tick's word, the last run lengthened when it's the same
    /// word and not yet 0xFFF long, else a new run (`0x26CF50`), none past
    /// [`RUNS_MAX`]: false then, and the caller holds the replay.
    pub fn record(&mut self, word: T) -> bool {
        if let Some((n, last)) = self.runs.last_mut()
            && *last == word
            && *n < RUN_MAX
        {
            *n += 1;
            return true;
        }
        if self.runs.len() >= RUNS_MAX {
            return false;
        }
        self.runs.push((1, word));
        true
    }

    /// `0x26D148`: the next tick's word, none past the end (the caller's
    /// word cleared then).
    pub fn read(&mut self) -> Option<T> {
        let (n, word) = self.runs.get(self.index)?;
        if self.left < 1 {
            self.left = u32::from(*n);
        }
        let word = word.clone();
        self.left -= 1;
        if self.left < 1 {
            self.index += 1;
        }
        Some(word)
    }

    /// `0x26D200`: placed at a tick (the run holding it and what's left of
    /// it); false (unmoved) past the end.
    pub fn seek(&mut self, tick: u32) -> bool {
        let mut end = 0u32;
        for (k, (n, _)) in self.runs.iter().enumerate() {
            end += u32::from(*n);
            if tick < end {
                self.index = k;
                self.left = end - tick;
                return true;
            }
        }
        false
    }

    /// The ticks recorded.
    pub fn len(&self) -> u32 {
        self.runs.iter().map(|(n, _)| u32::from(*n)).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }
}

/// A key frame (0x38 bytes, a stream of 0x14000 bytes: ten in the pool,
/// `0x26EEA8`): the game's state at the start of a tick.
#[derive(Debug, Clone)]
pub struct Frame<S> {
    /// `+0x30`: the recording's tick it was taken at.
    pub tick: u32,
    /// `+0x1C`: kept (the first and the last; the others are given back at
    /// the next 60th tick, `0x270260`).
    pub keep: bool,
    pub state: S,
    id: u64,
}

/// What a replay asks of the game.
pub trait Host<S> {
    /// `snapshot_save` (`0x26D540`).
    fn save(&mut self) -> S;
    /// The restore (`0x26D918`).
    fn restore(&mut self, state: &S);
    /// After a seek (`0x26FB78`, `replay_step`): `cam_ctrl_replay_restore`
    /// on player 1's chase controller (the forced camera at once), its
    /// reset, and the views' update (`0x22E830`).
    fn camera_restore(&mut self) {}
    /// `0x26EB90`/`0x26EB00`: the camera triggers live in replays
    /// (`cam_triggers_set_modes(1)`) and every view's chase controller
    /// forced to `id` (`cam_ctrl_debug_force`).
    fn replay_cameras(&mut self, _id: u32) {}
    /// `0x26EC58`: the triggers live in replays, nothing forced.
    fn replay_triggers(&mut self) {}
    /// `0x26EB00` alone (`ReplayCycleCamera`, `0x26EAC0`): every view's
    /// chase controller forced to `id`.
    fn force_camera(&mut self, _id: u32) {}
    /// `0x26EBC8`: the triggers live in play again (`0x16D228`), each view
    /// back on its chase controller (`cam_object_select(2)`) and released
    /// (`cam_ctrl_debug_release`).
    fn play_cameras(&mut self) {}
    /// `music_replay_start` (`0x28EF28`) and its stop (`0x28EFE8`).
    fn music_start(&mut self) {}
    fn music_stop(&mut self) {}
    /// A UI sound (`OVUISound`'s `+0x14`): 2 moved, 4 refused.
    fn sound(&mut self, _id: u32) {}
}

/// The replay buttons on the input map of the player it listens to
/// (`+0x28`; `DATA/CONFIG/INPUT.MAP`'s "Replay buttons").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Buttons {
    /// 0x66 `ReplayExit` (Start pressed).
    pub exit: bool,
    /// 0x67 `ReplayPlay` (Cross pressed).
    pub play: bool,
    /// 0x68 `ReplayFForward` (R1 pressed).
    pub forward: bool,
    /// 0x69 `ReplayFBackward` (L1 pressed).
    pub backward: bool,
    /// 0x6A `ReplayStepForward` (Circle pressed).
    pub step: bool,
    /// 0x6B `ReplayStepSlow` (Circle held).
    pub slow: bool,
    /// 0x6C `ReplayCycleCamera` (Triangle pressed).
    pub camera: bool,
}

/// The replay (`Replay`): its state (`+0x00`): 0 recording; 1 playing
/// (looping when `looping`), 2 playing while still recording, 3 paused, 4
/// a single step, 5 and 6 a seek done, 7 started, 8 a saved replay loaded, 9
/// asked to loop; 10 reset, 11 and 12 starting; 13 the recording closed;
/// 14 and 15 idle; built at 15.
#[derive(Debug, Clone)]
pub struct Replay<S, T> {
    pub state: i32,
    /// `+0x3B0`: the frames, oldest first (each `+0x14` next, `+0x18`
    /// previous); `+0x3D0` the frame saved as a play-back began, for its
    /// end (also on the list), and `+0x488` the frame played from.
    frames: Vec<Frame<S>>,
    ret: Option<u64>,
    current: Option<u64>,
    next_id: u64,
    /// `+0x3C8` the recording's tick, `+0x3CC` its last (the ticks
    /// recorded), `+0x484` the play-back's.
    pub rec_tick: u32,
    pub last: u32,
    pub tick: u32,
    /// `+0x48C`: each human player's channel (two at most).
    pub channels: [Channel<T>; 2],
    /// `+0x18`: a kept frame every this many ticks besides the first (0:
    /// none, `0x26EEA8`).
    key_every: u32,
    /// `+0x1C` and `+0x20`: `ReplayStepSlow`'s delay (10 ticks from a press)
    /// and its every-other-tick toggle.
    slow_delay: i32,
    slow_toggle: bool,
    /// `+0x604`: the play-back advanced this tick.
    pub advanced: bool,
    /// `+0x608`: a saved replay loaded (`replay_load_saved`).
    pub saved: bool,
    /// `+0x60C`: the finish asked the recording to stop (`replay_finish`).
    pub finishing: bool,
    /// `+0x610`: recording held (the ticks still counted, nothing taken).
    pub held: bool,
    /// `+0x614`: counted down each tick.
    countdown: i32,
    /// `+0x618`: the command the buttons left for the next step.
    pub command: u32,
    /// `+0x61C`: looping (the results' play-back); `+0x620`: started by a
    /// request (`+0x624`) while recording, without its cameras or music.
    pub looping: bool,
    pub quiet: bool,
    pub request: bool,
    /// `+0x630`: the replay camera chosen ([`CAMERAS`]); `+0x634` the
    /// quiet start's count.
    pub camera: usize,
    quiet_count: u32,
}

impl<S, T: Clone + PartialEq + Default> Default for Replay<S, T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S, T: Clone + PartialEq + Default> Replay<S, T> {
    /// Built (`0x26ECE0`, state 15) and set up (`0x26EEA8`: frames of
    /// 0x14000 bytes, ten, a kept frame every 0 ticks, i.e. none), which
    /// resets it.
    pub fn new() -> Self {
        let mut r = Replay {
            state: 15,
            frames: Vec::new(),
            ret: None,
            current: None,
            next_id: 0,
            rec_tick: 0,
            last: 0,
            tick: 0,
            channels: [Channel { runs: Vec::new(), index: 0, left: 0 }, Channel { runs: Vec::new(), index: 0, left: 0 }],
            key_every: 0,
            slow_delay: 0,
            slow_toggle: false,
            advanced: false,
            saved: false,
            finishing: false,
            held: false,
            countdown: 0,
            command: 0,
            looping: false,
            quiet: false,
            request: false,
            camera: 0,
            quiet_count: 0,
        };
        r.state = 10;
        r.reset();
        r
    }

    fn idle(&self) -> bool {
        (14..=15).contains(&self.state)
    }

    /// Whether a replay plays (its state 1–9: the pause test, the HUD's
    /// and the split screen's; `0x26FFA8`'s callers).
    pub fn playing(&self) -> bool {
        (1..=9).contains(&self.state)
    }

    /// The frames, oldest first.
    pub fn frames(&self) -> &[Frame<S>] {
        &self.frames
    }

    /// `replay_reset` (`0x26EF50`, the set-up's, the countdown's and the
    /// start's entries, `race_reset`): unless idle, state 10, every field
    /// cleared, the channels emptied and every frame given back.
    pub fn reset(&mut self) {
        if self.idle() {
            return;
        }
        self.state = 10;
        self.finishing = false;
        self.held = false;
        self.countdown = 0;
        self.saved = false;
        self.tick = 0;
        self.rec_tick = 0;
        self.last = 0;
        self.current = None;
        self.ret = None;
        self.slow_delay = 0;
        self.slow_toggle = false;
        self.command = 0;
        self.looping = false;
        self.quiet = false;
        self.request = false;
        self.camera = 0;
        self.quiet_count = 0;
        self.advanced = false;
        for c in &mut self.channels {
            c.reset();
        }
        self.frames.clear();
    }

    /// `replay_restart` (`0x26F4E0`): 10 to 11.
    pub fn restart(&mut self) {
        if self.state == 10 {
            self.state = 11;
        }
    }

    /// `replay_finish` (`0x26F778`, the finish state's entry, the race's
    /// clock and the players' retirement): the recording asked to stop.
    pub fn finish(&mut self) {
        if !self.idle() {
            self.finishing = true;
        }
    }

    /// `0x26FFA8`: whether the world stands still this tick (the GameModule
    /// runs only groups 5 and 3, the countdown's tick nothing): paused,
    /// a seek just done, asked to loop; playing, at the end or not advanced
    /// this tick; a single step at the end.
    pub fn frozen(&self) -> bool {
        match self.state {
            1 | 7 => self.last <= self.tick || !self.advanced,
            3 | 5 | 6 | 8 | 9 => true,
            4 => self.last <= self.tick,
            _ => false,
        }
    }

    /// `0x26CEA0`, from `player_make_input` with player `k`'s word, each
    /// tick the player's rider is driven: recording (state 0, neither
    /// finishing, nor a saved replay, nor held) it goes on the channel and
    /// the word stands; playing (1, 2, 4) the recorded word replaces it
    /// (cleared past the channel's end). None: the word stands.
    pub fn pad(&mut self, k: usize, word: &T) -> Option<T> {
        let c = self.channels.get_mut(k)?;
        match self.state {
            0 => {
                if !self.finishing && !self.saved && !self.held && !c.record(word.clone()) {
                    // A full channel holds the replay (`+0x610` = 1, the
                    // countdown `+0x614` = 180).
                    self.held = true;
                    self.countdown = HOLD_TICKS;
                }
                None
            }
            1 | 2 | 4 => Some(c.read().unwrap_or_default()),
            _ => None,
        }
    }

    fn index_of(&self, id: Option<u64>) -> Option<usize> {
        let id = id?;
        self.frames.iter().position(|f| f.id == id)
    }

    /// `0x26E3C8`: the frame taken at `tick`, else the last before it,
    /// else the last.
    fn find(&self, tick: u32) -> Option<usize> {
        if self.frames.is_empty() {
            return None;
        }
        let mut i = 0;
        while i + 1 < self.frames.len() && self.frames[i].tick != tick {
            if self.frames[i].tick < tick && tick < self.frames[i + 1].tick {
                return Some(i);
            }
            i += 1;
        }
        Some(i)
    }

    /// `0x26D488` and `0x26D468`: a frame taken (`0x26FE58`) and put at the
    /// list's end.
    fn take(&mut self, host: &mut impl Host<S>, keep: bool) -> u64 {
        let state = host.save();
        let id = self.next_id;
        self.next_id += 1;
        self.frames.push(Frame { tick: self.rec_tick, keep, state, id });
        id
    }

    /// `0x270260`: every frame not kept given back (`0x26FF60`).
    fn free_unkept(&mut self) {
        self.frames.retain(|f| f.keep);
    }

    /// The channels placed at the play-back's tick.
    fn seek_channels(&mut self) {
        let t = self.tick;
        for c in &mut self.channels {
            if !c.is_empty() {
                c.seek(t);
            }
        }
    }

    /// `0x270020`: the play-back placed at a frame (none: the first), the
    /// channels with it; not advanced.
    fn seek_to(&mut self, frame: Option<u64>) {
        self.advanced = false;
        let k = self.index_of(frame).or(if self.frames.is_empty() { None } else { Some(0) });
        self.current = k.map(|k| self.frames[k].id);
        if let Some(k) = k {
            self.tick = self.frames[k].tick;
        }
        self.seek_channels();
    }

    /// `replay_step` (`0x270118`): with `seek`, the frame for the tick (the
    /// one before when that's the frame saved for the end) restored, the
    /// tick its own and the channels with it; without, the tick advances,
    /// and at the last it stops (state 3) or, looping, starts again from
    /// the first frame with the camera restored.
    fn step(&mut self, host: &mut impl Host<S>, seek: bool) {
        if seek {
            self.current = self.find(self.tick).map(|k| self.frames[k].id);
        }
        if self.current.is_some() && self.current == self.ret {
            let k = self.index_of(self.current).unwrap_or(0);
            self.current = Some(self.frames[k.saturating_sub(1)].id);
        }
        if !seek {
            if self.tick < self.last {
                self.tick += 1;
            } else if !self.looping {
                self.tick = self.last;
                self.state = 3;
            } else {
                self.seek_to(None);
                self.step(host, true);
                host.camera_restore();
            }
        } else if let Some(k) = self.index_of(self.current) {
            self.tick = self.frames[k].tick;
            self.seek_channels();
            host.restore(&self.frames[k].state);
        }
    }

    /// `0x26F520`: unless watching a saved replay, the game as it is saved
    /// for the play-back's end (`+0x3D0`), once.
    fn save_return(&mut self, host: &mut impl Host<S>) {
        if self.ret.is_none() {
            self.ret = Some(self.take(host, true));
        }
    }

    /// `game_start_replay` (`0x26F5C8`): unless idle, the game saved for the
    /// end, state 7, the play-back placed at `frame` (the first) and
    /// restored; `quiet` (a request's, `+0x620`) only puts the replay's
    /// triggers live, else the replay cameras too and, unless `no_music`,
    /// the replay's music.
    pub fn start(&mut self, host: &mut impl Host<S>, quiet: bool, no_music: bool) {
        if self.idle() {
            return;
        }
        if !self.saved {
            self.save_return(host);
        }
        self.state = 7;
        self.command = 0;
        self.looping = false;
        self.quiet = quiet;
        self.seek_to(None);
        self.step(host, true);
        if !quiet {
            host.replay_cameras(CAMERAS[self.camera]);
            if !no_music {
                host.music_start();
            }
        } else {
            host.replay_triggers();
            self.quiet_count = (self.quiet_count + 1) % 9;
        }
    }

    /// `0x26F6A8`: the play-back stopped (the replay menu, the race's end
    /// while looping, the replay's destruction): unless idle, the replay's
    /// music stopped (not when looping or quiet); the flags cleared; unless
    /// watching a saved replay, the game restored as it was saved for the
    /// end and that frame given back (`0x26F578`), the cameras back in play
    /// (`0x26EBC8`: the quiet case's `0x26ECA8` is never taken, the flag
    /// cleared before it's read) and state 0, or 13 when the recording was
    /// closed.
    pub fn stop(&mut self, host: &mut impl Host<S>) {
        if self.idle() {
            return;
        }
        if !self.looping && !self.quiet {
            host.music_stop();
        }
        self.looping = false;
        self.quiet = false;
        self.request = false;
        if !self.saved {
            if let Some(k) = self.index_of(self.ret) {
                let f = self.frames.remove(k);
                host.restore(&f.state);
                self.ret = None;
            }
            host.play_cameras();
            self.camera = 0;
            self.state = if self.finishing { 13 } else { 0 };
        }
    }

    /// `replay_race_end` (`0x270418`): the loop stopped, then state 13.
    pub fn race_end(&mut self, host: &mut impl Host<S>) {
        if self.looping {
            self.stop(host);
        }
        self.state = 13;
    }

    /// `0x2703E0` (the results' screen, outside the peak challenges; the
    /// replay menu's exit): asked to loop, unless it does.
    pub fn ask_loop(&mut self) {
        if !self.looping && self.state != 9 {
            self.state = 9;
        }
    }

    /// `replay_tick` (`0x26F1D0`), from `gamemodule_tick` before the world
    /// unless the game-state word's bit 0x01 holds it; `buttons` the
    /// player's replay buttons this tick.
    pub fn tick(&mut self, host: &mut impl Host<S>, buttons: Buttons) {
        if self.idle() {
            return;
        }
        if self.countdown > 0 {
            self.countdown -= 1;
        }
        self.advanced = false;
        if self.command == 7 {
            self.state = 3;
        }
        if !(3..=4).contains(&self.state) {
            self.slow_toggle = false;
        }
        match self.state {
            0 | 12 => self.record(host),
            2 => {
                if (self.tick as i64) < self.rec_tick as i64 - 1 {
                    self.buttons(host, buttons);
                    self.commands(host);
                } else {
                    // `0x270398`: a quiet play-back caught up is stopped
                    // (and `0x1173B8` on the player's rider, not read).
                    if self.quiet {
                        self.stop(host);
                    }
                    self.record(host);
                }
            }
            3 => {
                if buttons.slow {
                    self.buttons(host, buttons);
                }
                self.commands(host);
            }
            4..=7 => self.state = 3,
            8 => {
                self.start(host, false, false);
                self.state = 3;
            }
            9 => {
                self.start(host, false, true);
                self.state = 1;
                self.looping = true;
            }
            10 | 13 => {}
            11 => self.state = 12,
            _ => self.commands(host),
        }
    }

    /// `replay_tick`'s recording (states 0 and 12, and 2 caught up): with
    /// the finish's request (and no saved replay) the unkept frames given
    /// back, the last frame taken and kept, state 13; with a request a
    /// quiet play-back from the frame asked for; else every 60th tick the
    /// unkept frames given back and a frame taken (kept the first), the
    /// last tick counted (not while held), the tick on.
    fn record(&mut self, host: &mut impl Host<S>) {
        self.state = 0;
        self.ret = None;
        if self.finishing {
            if !self.saved {
                self.free_unkept();
                self.take(host, true);
                self.state = 13;
            }
            return;
        }
        if self.request {
            self.start(host, true, false);
            self.state = 2;
            self.request = false;
            self.quiet = true;
            return;
        }
        if !self.held {
            if self.rec_tick.is_multiple_of(FRAME_EVERY) {
                self.free_unkept();
                let keep = self.rec_tick == 0 || (self.key_every != 0 && self.rec_tick.is_multiple_of(self.key_every));
                self.take(host, keep);
            }
            self.last += 1;
        }
        self.rec_tick += 1;
    }

    /// `0x26FB78`: the command the buttons left: 1 to the first frame, 2 to
    /// the last, 3 back a frame (to the frame at or before the tick, or the
    /// one before when on it), 4 on a frame (the next), each restored and
    /// left paused (5, or 6 at the start); 5 a single step (state 4); 6
    /// play or pause; 7 pause; none: playing, the tick advances. A seek
    /// restores the camera.
    fn commands(&mut self, host: &mut impl Host<S>) {
        let mut seeked = false;
        let mut at_tick = None;
        match self.command {
            1 => {
                self.seek_to(None);
                self.step(host, true);
                at_tick = Some(self.tick);
            }
            2 => {
                self.advanced = false;
                let k = self.find(100_000_000);
                self.current = k.map(|k| self.frames[k].id);
                if let Some(k) = k {
                    self.tick = self.frames[k].tick;
                }
                self.seek_channels();
                self.step(host, true);
                at_tick = Some(self.tick);
            }
            3 => {
                let k = self.find(self.tick);
                self.current = k.map(|k| self.frames[k].id);
                if let Some(k) = k {
                    let on = self.frames[k].tick == self.tick || self.frames.get(k + 1).is_some_and(|n| n.tick == self.tick);
                    if on {
                        // `0x26E290`: the frame before (`0x26E1B8`).
                        let p = k.saturating_sub(1);
                        self.current = Some(self.frames[p].id);
                        self.tick = self.frames[p].tick;
                        self.relocate();
                    }
                }
                self.step(host, true);
                at_tick = Some(self.tick);
            }
            4 => {
                seeked = true;
                let k = self.index_of(self.current);
                match k {
                    Some(k) if k + 1 < self.frames.len() => {
                        // `0x26E250`: the frame after the tick's
                        // (`0x26E190`).
                        let f = self.find(self.tick).map_or(k, |f| (f + 1).min(self.frames.len() - 1));
                        self.current = Some(self.frames[f].id);
                        self.tick = self.frames[f].tick;
                        self.relocate();
                        self.step(host, true);
                        self.state = 5;
                    }
                    _ => {}
                }
                self.command = 0;
            }
            5 => {
                self.step(host, false);
                self.state = 4;
                self.command = 0;
            }
            6 => {
                self.state = if self.state == 3 { 1 } else { 3 };
                self.command = 0;
            }
            7 => {
                self.state = 3;
                self.command = 0;
            }
            8 => self.command = 0,
            _ => {
                if self.state != 3 {
                    self.advanced = true;
                    self.step(host, false);
                }
                self.command = 0;
            }
        }
        if let Some(t) = at_tick {
            seeked = true;
            self.state = if t == 0 { 6 } else { 5 };
            self.command = 0;
        }
        if seeked {
            host.camera_restore();
        }
    }

    /// `0x26E1E0`: the frame for the tick found again, the tick its own,
    /// the channels placed.
    fn relocate(&mut self) {
        let k = self.find(self.tick);
        self.current = k.map(|k| self.frames[k].id);
        if let Some(k) = k {
            self.tick = self.frames[k].tick;
        }
        self.seek_channels();
    }

    /// `0x26F8B0` with 0 (the replay menu's update, and `replay_tick`
    /// paused with `ReplayStepSlow` held): with no command waiting, the
    /// buttons choose one. Looping, or a quiet play-back, none. Circle
    /// pressed steps once (paused; pauses when playing) and starts the slow
    /// step's 10-tick delay; held, after it, a step every other call; Cross
    /// plays from paused or pauses (none at the end); Start pauses; R1 and
    /// L1 jump a frame on or back when paused (refused at the end or the
    /// start: sound 4; else sound 2), pause when playing; Triangle the next
    /// replay camera (sound 2). True when a command was chosen.
    pub fn buttons(&mut self, host: &mut impl Host<S>, b: Buttons) -> bool {
        if self.command != 0 {
            return false;
        }
        let paused = self.state == 3;
        let at_end = self.tick == self.last;
        let cmd = if self.looping {
            0
        } else if self.quiet {
            self.command = 0;
            return false;
        } else if b.step {
            self.slow_delay = 10;
            self.slow_toggle = false;
            if paused {
                if at_end { 0 } else { 5 }
            } else {
                7
            }
        } else if b.slow {
            if self.slow_delay > 0 {
                self.slow_delay -= 1;
            }
            self.slow_toggle = !self.slow_toggle;
            if self.slow_delay >= 1 {
                0
            } else if self.slow_toggle {
                self.command = 0;
                return false;
            } else if paused {
                if at_end { 0 } else { 5 }
            } else {
                7
            }
        } else if b.play {
            if paused {
                if at_end { 0 } else { 6 }
            } else {
                7
            }
        } else if b.exit {
            if paused {
                return false;
            }
            self.command = 7;
            return false;
        } else if b.forward {
            if paused {
                if at_end {
                    host.sound(4);
                    0
                } else {
                    host.sound(2);
                    4
                }
            } else {
                7
            }
        } else if b.backward {
            if paused {
                if self.tick == 0 {
                    host.sound(4);
                    0
                } else {
                    host.sound(2);
                    3
                }
            } else {
                7
            }
        } else {
            if b.camera {
                host.sound(2);
                // `0x26EAC0`.
                self.camera = (self.camera + 1) % CAMERAS.len();
                host.force_camera(CAMERAS[self.camera]);
            }
            0
        };
        self.command = cmd;
        cmd != 0
    }
}

/// What a saved replay keeps of the replay object (the save's header,
/// `0x270F50`, and its channels, `0x271238`; read back by
/// `replay_load_saved`, `0x271480`): its fields, the ticks of the frames
/// saved (every frame but the return one) and each player's runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved<T> {
    /// `+0x18`: a kept frame every this many ticks.
    pub key_every: u32,
    /// `+0x610`.
    pub held: bool,
    /// `+0x3C8` and `+0x3CC`.
    pub rec_tick: u32,
    pub last: u32,
    /// The frames' ticks (`+0x30`), oldest first.
    pub frames: Vec<u32>,
    /// The channels by player (`+0x48C`); none for a player without one.
    pub channels: Vec<Option<Vec<(u16, T)>>>,
}

impl<S, T: Clone + PartialEq + Default> Replay<S, T> {
    /// What a save writes of the replay (`0x270F50`, `0x271020`,
    /// `0x2710A8`, `0x271238`): its fields, every frame but the return one
    /// (`+0x3D0`), and the first `players` channels (`0x271208`: two).
    pub fn saved(&self, players: usize) -> Saved<T> {
        Saved {
            key_every: self.key_every,
            held: self.held,
            rec_tick: self.rec_tick,
            last: self.last,
            frames: self.frames.iter().filter(|f| Some(f.id) != self.ret).map(|f| f.tick).collect(),
            channels: self.channels.iter().take(players).map(|c| Some(c.runs.clone())).collect(),
        }
    }

    /// `replay_load_saved` (`0x271480`): a saved replay (`+0x608`), its
    /// fields, no return frame, the play-back's tick 0, the frames (the
    /// host's states for them, oldest first) listed, the channels filled,
    /// the command 1 and state 8 (which starts it, paused, on the next
    /// tick).
    pub fn load_saved(&mut self, s: Saved<T>, frames: Vec<S>) {
        self.saved = true;
        self.key_every = s.key_every;
        self.held = s.held;
        self.rec_tick = s.rec_tick;
        self.last = s.last;
        self.ret = None;
        self.tick = 0;
        self.current = None;
        self.frames.clear();
        for (tick, state) in s.frames.iter().zip(frames) {
            let id = self.next_id;
            self.next_id += 1;
            self.frames.push(Frame { tick: *tick, keep: true, state, id });
        }
        for (c, runs) in self.channels.iter_mut().zip(s.channels) {
            c.reset();
            if let Some(runs) = runs {
                c.runs = runs;
            }
        }
        self.command = 1;
        self.state = 8;
    }
}

/// A recorded word as the card holds it (the game's 8-byte entry: the
/// packed pad word, its run's length in the low 12 bits; the port's own
/// word in its place).
pub trait WordBytes: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(b: &mut &[u8]) -> Option<Self>;
}

fn take<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (h, t) = b.split_first_chunk::<N>()?;
    *b = t;
    Some(*h)
}

fn put_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn get_f32(b: &mut &[u8]) -> Option<f32> {
    take::<4>(b).map(f32::from_le_bytes)
}

fn get_u8(b: &mut &[u8]) -> Option<u8> {
    take::<1>(b).map(|x| x[0])
}

/// The port's player word: its input, its trick input and a reset asked.
impl WordBytes for (crate::board::Input, crate::trick::TrickInput, bool) {
    fn put(&self, out: &mut Vec<u8>) {
        let (i, t, reset) = self;
        for v in [i.steer, i.tuck, i.brake, i.charge_turn.unwrap_or(0.0)] {
            put_f32(out, v);
        }
        let bits = u8::from(i.jump) | u8::from(i.charge_turn.is_some()) << 1 | u8::from(i.boost) << 2 | u8::from(i.recover) << 3 | u8::from(i.plant) << 4 | u8::from(*reset) << 5 | u8::from(i.jump_pressed.is_some()) << 6 | u8::from(i.jump_pressed == Some(true)) << 7;
        out.push(bits);
        for v in [t.spin, t.flip, t.adjust[0], t.adjust[1], t.press[0], t.press[1]] {
            put_f32(out, v);
        }
        let (a, b) = t.attack.map_or((false, false), |[a, b]| (a, b));
        let bits = u8::from(t.tweak) | u8::from(t.ollie) << 1 | u8::from(t.attack.is_some()) << 2 | u8::from(a) << 3 | u8::from(b) << 4;
        out.extend_from_slice(&[t.grabs, bits, t.air_press as u8]);
    }

    fn get(b: &mut &[u8]) -> Option<Self> {
        let (steer, tuck, brake, charge) = (get_f32(b)?, get_f32(b)?, get_f32(b)?, get_f32(b)?);
        let bits = get_u8(b)?;
        let input = crate::board::Input {
            steer,
            tuck,
            brake,
            jump: bits & 1 != 0,
            charge_turn: (bits & 2 != 0).then_some(charge),
            boost: bits & 4 != 0,
            recover: bits & 8 != 0,
            plant: bits & 16 != 0,
            jump_pressed: (bits & 64 != 0).then_some(bits & 128 != 0),
        };
        let reset = bits & 32 != 0;
        let (spin, flip, a0, a1, p0, p1) = (get_f32(b)?, get_f32(b)?, get_f32(b)?, get_f32(b)?, get_f32(b)?, get_f32(b)?);
        let [grabs, bits, air] = take::<3>(b)?;
        let trick = crate::trick::TrickInput {
            spin,
            flip,
            adjust: [a0, a1],
            grabs,
            tweak: bits & 1 != 0,
            press: [p0, p1],
            ollie: bits & 2 != 0,
            air_press: air as i8,
            attack: (bits & 4 != 0).then_some([bits & 8 != 0, bits & 16 != 0]),
        };
        Some((input, trick, reset))
    }
}

/// A channel's entries as bytes: each run's length (two bytes) and its
/// word.
pub fn runs_to_bytes<T: WordBytes>(runs: &[(u16, T)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (n, w) in runs {
        out.extend_from_slice(&n.to_le_bytes());
        w.put(&mut out);
    }
    out
}

/// [`runs_to_bytes`] read back; none when they don't parse.
pub fn runs_from_bytes<T: WordBytes>(mut b: &[u8]) -> Option<Vec<(u16, T)>> {
    let mut runs = Vec::new();
    while !b.is_empty() {
        let n = u16::from_le_bytes(take::<2>(&mut b)?);
        runs.push((n, T::get(&mut b)?));
    }
    Some(runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host whose game is a counter driven by the pad words.
    #[derive(Default)]
    struct Count {
        value: i64,
        restored: usize,
    }

    impl Host<i64> for Count {
        fn save(&mut self) -> i64 {
            self.value
        }
        fn restore(&mut self, s: &i64) {
            self.value = *s;
            self.restored += 1;
        }
    }

    /// A race recorded with a player's varying input (steering, tucking,
    /// jumping) and played back from its first frame comes out at the same
    /// positions every tick: the snapshot holds the random numbers the AI
    /// riders draw, and the channel the player's words.
    #[test]
    fn a_replayed_race_reaches_the_same_positions() {
        use crate::board::{Input, Tuning};
        use crate::collide::{Builder, CollisionWorld};
        use crate::line::{Course, Line};
        use crate::race::Race;
        use crate::trick::TrickInput;
        use glam::Vec3;

        type Word = (Input, TrickInput);
        struct Game<'a> {
            race: Race,
            world: &'a CollisionWorld,
        }
        impl Host<Race> for Game<'_> {
            fn save(&mut self) -> Race {
                self.race.clone()
            }
            fn restore(&mut self, s: &Race) {
                self.race = s.clone();
            }
        }
        fn input(t: u32) -> Word {
            let steer = [0.0, 1.0, -1.0, 0.5][(t / 45 % 4) as usize];
            let jump = t % 200 > 180;
            (Input { steer, tuck: if t % 300 < 150 { 1.0 } else { 0.0 }, jump, ..Default::default() }, TrickInput::default())
        }
        let (s, c) = 10f32.to_radians().sin_cos();
        let h = 200_000.0;
        let p = |x: f32, y: f32| Vec3::new(x * c, y, -x * s);
        let mut b = Builder::default();
        b.add_mesh(&[p(-h, -h), p(h, -h), p(h, h), p(-h, h)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(4000.0);
        let line = Line::new((0..=200).map(|i| p(i as f32 * 500.0, 0.0)).collect());
        let finish = line.length() - 1000.0;
        let course = Course::from_line(line, finish);
        let mut g = Game { race: Race::new(&w, course, Tuning::default(), 4, true, 3.0), world: &w };
        let mut r = Replay::<Race, Word>::new();
        r.restart();
        let mut recorded = Vec::new();
        for t in 0..900u32 {
            r.tick(&mut g, Buttons::default());
            let word = input(t);
            let (i, k) = r.pad(0, &word).unwrap_or(word);
            g.race.step(g.world, &i, &k);
            recorded.push(g.race.racers.iter().map(|x| x.board.pos).collect::<Vec<_>>());
        }
        assert!(recorded[899][0].distance(recorded[1][0]) > 10_000.0 && r.last == 899);
        r.finish();
        r.tick(&mut g, Buttons::default());
        r.ask_loop();
        r.tick(&mut g, Buttons::default());
        assert_eq!(r.state, 1);
        // Recording began on the second tick (11, then 12 to 0).
        for (t, want) in recorded.iter().enumerate().skip(1).take(r.last as usize - 1) {
            r.tick(&mut g, Buttons::default());
            assert!(!r.frozen());
            let (i, k) = r.pad(0, &Word::default()).unwrap();
            g.race.step(g.world, &i, &k);
            let got: Vec<Vec3> = g.race.racers.iter().map(|x| x.board.pos).collect();
            assert_eq!(&got, want, "tick {t}");
        }
    }

    #[test]
    fn a_channel_runs_and_seeks() {
        let mut c = Channel::<u8>::default();
        for w in [1, 1, 1, 2, 3, 3] {
            c.record(w);
        }
        assert_eq!(c.runs, vec![(3, 1), (1, 2), (2, 3)]);
        assert_eq!(c.len(), 6);
        let read: Vec<_> = std::iter::from_fn(|| c.read()).collect();
        assert_eq!(read, vec![1, 1, 1, 2, 3, 3]);
        assert!(c.seek(4));
        assert_eq!(c.read(), Some(3));
        assert_eq!(c.read(), Some(3));
        assert_eq!(c.read(), None);
        assert!(!c.seek(6));
        // A run is at most 0xFFF ticks.
        let mut long = Channel::<u8>::default();
        for _ in 0..0x1000 {
            long.record(7);
        }
        assert_eq!(long.runs, vec![(0xFFF, 7), (1, 7)]);
    }

    /// A channel of 4,096 runs takes no new one and holds the replay: the
    /// ticks counted on, nothing recorded, the countdown at 180.
    #[test]
    fn a_full_channel_holds_the_recording() {
        let mut r = Replay::<i64, i32>::new();
        let mut g = Count::default();
        r.restart();
        r.tick(&mut g, Buttons::default());
        for t in 0..RUNS_MAX as i32 + 1 {
            r.tick(&mut g, Buttons::default());
            assert!(!r.held, "tick {t}");
            r.pad(0, &(t % 2));
        }
        assert!(r.held);
        assert_eq!((r.countdown, r.channels[0].runs.len()), (HOLD_TICKS, RUNS_MAX));
        let last = r.last;
        r.tick(&mut g, Buttons::default());
        r.pad(0, &0);
        assert_eq!((r.last, r.channels[0].len()), (last, RUNS_MAX as u32));
    }

    /// Recording from reset: 10, 11, 12, then a frame at tick 0 and every
    /// 60th (the unkept one given back at the next), closed at the finish
    /// with a kept frame.
    #[test]
    fn the_recording_keeps_the_first_and_last_frames() {
        let mut r = Replay::<i64, i32>::new();
        let mut g = Count::default();
        r.restart();
        assert_eq!(r.state, 11);
        r.tick(&mut g, Buttons::default());
        assert_eq!(r.state, 12);
        for t in 0..150 {
            r.tick(&mut g, Buttons::default());
            assert_eq!(r.state, 0);
            let word = t % 7;
            assert_eq!(r.pad(0, &word), None);
            g.value += i64::from(word);
        }
        assert_eq!(r.frames().iter().map(|f| (f.tick, f.keep)).collect::<Vec<_>>(), vec![(0, true), (120, false)]);
        r.finish();
        r.tick(&mut g, Buttons::default());
        assert_eq!(r.state, 13);
        assert_eq!(r.frames().iter().map(|f| (f.tick, f.keep)).collect::<Vec<_>>(), vec![(0, true), (150, true)]);
        assert_eq!((r.rec_tick, r.last, r.channels[0].len()), (150, 150, 150));
    }

    /// The results' loop and the Replay choice: the game saved for the end,
    /// the first frame restored, the recorded words replayed; at the last
    /// tick a loop starts again, a play-back pauses; stopping restores the
    /// game as it was.
    #[test]
    fn playing_back_reruns_the_recorded_words() {
        let mut r = Replay::<i64, i32>::new();
        let mut g = Count { value: 5, restored: 0 };
        r.restart();
        r.tick(&mut g, Buttons::default());
        let mut values = Vec::new();
        for t in 0..100 {
            r.tick(&mut g, Buttons::default());
            let word = (t * 3) % 5;
            r.pad(0, &word);
            g.value += i64::from(word);
            values.push(g.value);
        }
        r.finish();
        r.tick(&mut g, Buttons::default());
        let end = g.value;
        // The results: asked to loop.
        r.ask_loop();
        r.tick(&mut g, Buttons::default());
        assert_eq!((r.state, r.looping, g.value), (1, true, 5));
        let mut replayed = Vec::new();
        for _ in 0..99 {
            r.tick(&mut g, Buttons::default());
            assert!(!r.frozen());
            let w = r.pad(0, &0).unwrap();
            g.value += i64::from(w);
            replayed.push(g.value);
        }
        assert_eq!(replayed, values[..99]);
        // The last tick isn't run again: frozen at the end, then the loop.
        r.tick(&mut g, Buttons::default());
        assert!(r.frozen());
        r.tick(&mut g, Buttons::default());
        assert_eq!((r.state, r.tick, g.value), (1, 0, 5));
        // The Replay choice: the loop ended (the game as it was), then a
        // play-back from the start, paused until Cross.
        r.race_end(&mut g);
        assert_eq!((r.state, g.value), (13, end));
        r.start(&mut g, false, false);
        r.tick(&mut g, Buttons::default());
        assert_eq!((r.state, g.value), (3, 5));
        assert!(r.frozen());
        r.buttons(&mut g, Buttons { play: true, ..Default::default() });
        r.tick(&mut g, Buttons::default());
        assert_eq!(r.state, 1);
        let w = r.pad(0, &0).unwrap();
        assert_eq!(w, 0);
        r.stop(&mut g);
        assert_eq!((r.state, g.value), (13, end));
    }
}
