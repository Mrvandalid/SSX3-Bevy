//! The race's sounds: the countdown, every rider's board loops, your
//! takeoffs and wall hits, and the landings (`ssx3_race::sound`), each tick after the race's
//! step, placed by the game's 3D update (`audio::Spatial`) against the
//! chase camera and played through `audio`, each at its mix category's
//! scalar (`audio::Mixer`; the categories are `docs/code/sound.md`'s). The
//! sounds start as the race's tick raises them; the voice manager's tick
//! (the loops' callbacks and every voice's 3D update) and
//! `meter_sounds_tick` run in the game's audio frame, 50 a second
//! counted off the race's ticks (`audio::AudioFrame`), with its time; the
//! callbacks and 3D updates only in the voice manager's frames (none
//! through the pause). Delayed starts go in the sound object's one timer
//! table (`audio::SoundTimers`), whose passes `race_music` runs.

use bevy::prelude::*;
use ssx3_audio::mix::cat;
use ssx3_audio::queue::cat as qcat;
use ssx3_audio::timer::{Call, SoundCall};
use ssx3_race::camera::Mode;
use ssx3_rider::crash::Phase;
use ssx3_race::sound::{self, BoardSounds, OneShot};
use ssx3_hud::feed::{coil_step, LevelTimer};
use ssx3_rider::trick::{GrabKind, Post, TrickSound};
use ssx3_script::world::ScriptSound;

use crate::audio::{Audio, Gain, Heard, Listener, Mixer, Spatial, Voice};
use crate::ride::Ride;

/// A sound playing on a rider: its voice (none while the cutoff has it
/// stopped, or if the slot is silent), what restarts it, and its 3D state.
struct Playing {
    voice: Option<Voice>,
    bank: u8,
    slot: u16,
    rider: usize,
    /// A place of its own (game space), for sounds on no rider.
    at: Option<Vec3>,
    spatial: Spatial,
    /// The callback's volume (a one-shot's stays as started).
    volume: i32,
    /// Its mix category (the voice's scalar, `+0x214` of its frame).
    cat: usize,
    /// Its listener (the voice's `+0x84`, the view whose camera
    /// `sound_listener_place` places it in): taken by
    /// [`Listeners::for_rider`] at its first 3D update.
    listen: Option<usize>,
}

impl Playing {
    fn start(audio: &mut Audio, bank: u8, slot: u16, rider: usize, spatial: Spatial, volume: i32, cat: usize) -> Self {
        let voice = audio.play(bank, usize::from(slot), SILENT, 0, 0.0, 1.0);
        Playing { voice, bank, slot, rider, at: None, spatial, volume, cat, listen: None }
    }

    /// The 3D update for an audio frame of `dt` seconds; false once a
    /// one-shot has ended.
    fn update(&mut self, audio: &mut Audio, listeners: &Listeners, pos: Vec3, mixer: &Mixer, dt: f32) -> bool {
        let view = *self.listen.get_or_insert_with(|| listeners.for_rider(self.rider, pos));
        let listener = &listeners.views[view.min(listeners.views.len() - 1)];
        let h: Heard = self.spatial.update(listener.place(pos), self.volume, dt);
        match h.cut {
            Some(true) => {
                if let Some(v) = self.voice.take() {
                    v.stop();
                }
            }
            Some(false) => self.voice = audio.play(self.bank, usize::from(self.slot), SILENT, 0, 0.0, 1.0),
            None => {}
        }
        match &self.voice {
            Some(v) if v.playing() => {
                v.hear(&h, mixer.voice(self.cat));
                true
            }
            Some(_) => false,
            None => self.spatial.culled,
        }
    }

    fn stop(&mut self) {
        if let Some(v) = self.voice.take() {
            v.stop();
        }
    }

    /// Stopped with a fade of `seconds` (`0x2AD318`).
    fn stop_over(&mut self, seconds: f32) {
        if let Some(v) = self.voice.take() {
            v.stop_over(seconds);
        }
    }
}

/// A rider's board loops: the game's logic and the voices playing it, the
/// last speed into the ground (`Rider+0x770`), and the tumble's loop.
struct RiderSounds {
    logic: BoardSounds,
    loops: Vec<Option<Playing>>,
    impact: f32,
    tumble: Option<Playing>,
}

/// The race's sounds in play. The takeoff and the landing each have one
/// voice for everyone (the sound object's `+0x5FBC` and `+0x5FB8`: a new one
/// stops the last); the wall hit, the punch and the bump wait on their
/// categories in the queue (`crate::audio::CategoryQueue`).
#[derive(Resource, Default)]
pub struct RideSounds {
    riders: Vec<RiderSounds>,
    takeoff: Option<Playing>,
    landing: Option<Playing>,
    /// The wall hits, punches and bumps playing.
    knocks: Vec<Playing>,
    /// `audio_race_restart`'s queue marker, asked for by
    /// [`RideSounds::restart`] and queued by the next tick.
    restarted: bool,
    /// The crash impacts playing (each starts anew, none stops another).
    crashes: Vec<Playing>,
    /// The anim markers' sounds playing (`rider_anim_sound_play`: each
    /// starts anew).
    marks: Vec<Playing>,
    /// The cast riders' script sounds (`rider_anim_sounds`): each racer's
    /// four voices (`Rider+0xB08`), and those let go still playing.
    actors: Vec<[Option<Playing>; 4]>,
    actors_let_go: Vec<Playing>,
    /// The boost loop while a boost runs (`+0x59E0`; the count of boosts
    /// `+0x59E4`, up as each begins and down as each ends, matters only as
    /// none or some), the boost button last tick, your trick level's timer
    /// last tick.
    boost_loop: Option<Voice>,
    held: bool,
    /// Message 9 as `trick_hud_tick` keeps it (its progress; `None` idle)
    /// and message 6's progress, the meter's gauge; the gauge's tenth last
    /// heard and the next one's pitch (the sound object's `+0x5FE0`,
    /// `+0x5FE8`), and the level timer's half-seconds last heard (`+0x5FEC`).
    level_msg: Option<f32>,
    coil: Option<f32>,
    tenth: i32,
    meter_pitch: i32,
    half: u32,
    /// The trick loop while message 10 shows (`+0x5FDC`); the points so
    /// far mod 100 last heard and the last wrap's voice (`+0x5FA8`,
    /// `+0x5FAC`).
    trick_loop: Option<Voice>,
    /// Message 10's presence; its start edge does not depend on the voice.
    trick_letters: bool,
    wrap: u32,
    wrap_voice: Option<Voice>,
    /// Your last recover tap's meter (the sound object's `+0x6080`).
    recover_last: f32,
    /// Your grab anim's kind last tick.
    grab: Option<GrabKind>,
    /// The world scripts' sounds: once (each its instance's category) and
    /// held on instances (at most 30, the sound object's `+0x5A00`).
    world_once: Vec<(u32, Playing)>,
    world_held: Vec<(u32, i32, i32, Playing)>,
    /// The selected event record's ID, resolved from its course code.
    /// This is independent of the rider's current world location.
    event_id: Option<i32>,
    /// The last audio frame taken.
    frame_seen: u64,
    /// What the board sounds keep in the sound object (the last rail's
    /// surface, the loops' smoothing by rider index), and the time
    /// warning's last seconds: neither a race's start nor its restart
    /// resets them.
    shared: sound::Shared,
    time_warning: sound::TimeWarning,
}

impl RideSounds {
    /// The race restarted (`audio_race_restart`, from `0x230298`, and
    /// `audio_race_restart_event`, from `0x230170`: `audio_race_sound_reset`,
    /// every rider's loops stopped): the riders' sounds start again with the
    /// next tick, as at the race's start.
    pub(crate) fn restart(&mut self) {
        for r in self.riders.iter_mut() {
            r.loops.iter_mut().flatten().for_each(Playing::stop);
            // And the tumble's loops (`audio_race_sound_reset`).
            if let Some(mut p) = r.tumble.take() {
                p.stop_over(0.75);
            }
        }
        self.riders.clear();
        self.restarted = true;
    }

    /// A cast rider's script sound (`rider_anim_sounds` `0x125448`) into
    /// its voice `voice`: the one there before let go (it plays on).
    pub(crate) fn actor_sound(&mut self, audio: &mut Audio, racer: usize, voice: usize, bank: u8, slot: u32, volume: i32) {
        if self.actors.len() <= racer {
            self.actors.resize_with(racer + 1, Default::default);
        }
        let Some(v) = self.actors[racer].get_mut(voice) else { return };
        if let Some(old) = v.take() {
            self.actors_let_go.push(old);
        }
        *v = Some(Playing::start(audio, bank, slot as u16, racer, Spatial::new(0.0, 0.0), volume, cat::CHARACTER));
    }

    /// A cast rider's voices stopped (no fade) but those in `keep`.
    pub(crate) fn actor_keep(&mut self, racer: usize, keep: &[usize]) {
        let Some(voices) = self.actors.get_mut(racer) else { return };
        for (k, v) in voices.iter_mut().enumerate() {
            if !keep.contains(&k)
                && let Some(mut p) = v.take()
            {
                p.stop_over(0.0);
            }
        }
    }

    /// A rider begins acting (`rider_reset_for_run` `0x123640`: its voices
    /// `+0xB08`–`+0xB14` set to −1): they're let go, not stopped.
    pub(crate) fn actor_begin(&mut self, racer: usize) {
        if let Some(voices) = self.actors.get_mut(racer) {
            self.actors_let_go.extend(voices.iter_mut().filter_map(Option::take));
        }
    }

    /// Every 3D-placed voice's state.
    fn for_each_spatial(&mut self, mut f: impl FnMut(&mut Spatial)) {
        let rs = self;
        let riders = rs.riders.iter_mut().flat_map(|r| r.loops.iter_mut().flatten().chain(r.tumble.as_mut()));
        let slots = [&mut rs.takeoff, &mut rs.landing].into_iter().flatten().chain(rs.knocks.iter_mut());
        let world = rs.world_once.iter_mut().map(|(_, p)| p).chain(rs.world_held.iter_mut().map(|(_, _, _, p)| p));
        let actors = rs.actors.iter_mut().flat_map(|a| a.iter_mut().flatten()).chain(rs.actors_let_go.iter_mut());
        for p in riders.chain(slots).chain(rs.crashes.iter_mut()).chain(rs.marks.iter_mut()).chain(world).chain(actors) {
            f(&mut p.spatial);
        }
    }

    /// The riders' loops the transport's departure stops
    /// (`music_game_event(20, 1)`, `0x28E984`–`0x28E9B4`): rider 0's tumble
    /// loops (`sound_tumble_slide_stop`, `sound_tumble_roll_stop`, the
    /// sound's first rider) and the trick loop (`sound_trick_loop_stop`).
    pub(crate) fn departure_stops(&mut self) {
        if let Some(mut p) = self.riders.first_mut().and_then(|r| r.tumble.take()) {
            p.stop_over(0.75);
        }
        if let Some(v) = self.trick_loop.take() {
            v.stop();
        }
    }

    /// `audio_race_sound_reset` (`0x286ED8`) alone, as the screen before the
    /// race closes (`gamestate_intro_end`): the trick loop stopped
    /// (`sound_trick_loop_stop`), every rider's tumble loops
    /// (`sound_tumble_slide_stop`, `sound_tumble_roll_stop`), the boost loop
    /// with its count. (Its `takeoff_cue_clear`, the mix's restore,
    /// `mix_duck(0.5, 1.0, 3)`, and `wtrig_reset_enabled` are
    /// `hud::sound_reset_rest`.)
    pub(crate) fn race_sound_reset(&mut self) {
        if let Some(v) = self.trick_loop.take() {
            v.stop();
        }
        for r in self.riders.iter_mut() {
            if let Some(mut p) = r.tumble.take() {
                p.stop_over(0.75);
            }
        }
        if let Some(v) = self.boost_loop.take() {
            v.stop();
        }
    }
}

/// A positioned sound's start: silent until its first 3D update.
const SILENT: Gain = Gain { scalar: 0.0, master: 0 };

/// A sound with no position (no 3D update): at its volume at its
/// category's level as it starts, centred, at its own rate.
fn flat(audio: &mut Audio, s: OneShot, gain: Gain) -> Option<Voice> {
    flat_at(audio, s, 0x1000, gain)
}

/// The same at a pitch (SPU units).
fn flat_at(audio: &mut Audio, s: OneShot, pitch: i32, gain: Gain) -> Option<Voice> {
    audio.play(s.bank, usize::from(s.slot), gain, s.volume, 0.0, pitch as f32 / 4096.0)
}

fn one_shot(slot: &mut Option<Playing>, audio: &mut Audio, s: OneShot, rider: usize, cat: usize) {
    if let Some(p) = slot.as_mut() {
        p.stop();
    }
    *slot = Some(Playing::start(audio, s.bank, s.slot, rider, Spatial::new(s.falloff, s.cutoff), s.volume, cat));
}

/// The views' listeners (`sound_listener_place`, `0x285658`: a voice is
/// placed in the camera object of its view, `GameViewMan+0x04` + 4 × the
/// voice's `+0x84`): player 1's camera, and player 2's while the screen is
/// split. `players` is the local humans (the first riders).
pub(crate) struct Listeners {
    pub(crate) views: Vec<Listener>,
    /// The local humans' racers (`Ride::locals`): the first riders, or in a
    /// race of the `online` mod this machine's player's alone, the others
    /// heard as the AI riders are.
    pub(crate) players: std::ops::Range<usize>,
}

impl Listeners {
    /// The race's listeners: each view drawn's camera (player 2's with two
    /// views), and its human players, the first racers.
    pub(crate) fn of(ride: &Ride) -> Option<Listeners> {
        let cam = ride.camera.as_ref()?;
        let mut views = vec![Listener::new(cam.view, cam.look)];
        if crate::views::count(ride) == 2
            && let Some(c) = ride.second.as_ref().and_then(|s| s.camera.as_ref())
        {
            views.push(Listener::new(c.view, c.look));
        }
        Some(Listeners { views, players: ride.locals() })
    }

    /// `sound_view_for_rider` (`0x288748`): a local human's own view (its
    /// `+0x870`); any other rider view 0 with one view, else the view whose
    /// camera's eye is nearer (`0x288668`, the second on a tie). A sound on
    /// no rider (the world's) takes view 0.
    pub(crate) fn for_rider(&self, rider: usize, pos: Vec3) -> usize {
        if self.players.contains(&rider) {
            return (rider - self.players.start).min(self.views.len() - 1);
        }
        if rider == usize::MAX || self.views.len() < 2 {
            return 0;
        }
        let d = |v: &Listener| (v.eye - pos).length_squared();
        usize::from(d(&self.views[1]) <= d(&self.views[0]))
    }

    /// `0x288868(m, …)`: some view's camera eye within `m` metres.
    /// Whether `rider` is a local human (one with a view of its own).
    pub(crate) fn local(&self, rider: usize) -> bool {
        self.players.contains(&rider)
    }

    pub(crate) fn within(&self, p: Vec3, m: f32) -> bool {
        self.views.iter().any(|l| l.within(p, m))
    }

    /// `sound_view_near_above` (`0x288930`): some view's camera eye within
    /// `m` metres of the point and above it (the eye's z the greater).
    pub(crate) fn near_above(&self, p: Vec3, m: f32) -> bool {
        self.views.iter().any(|l| l.within(p, m) && l.eye.z > p.z)
    }
}

/// Run right after the race's step (`ride::RidePlugin`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn tick(args: Res<crate::Args>, ride: Option<Res<Ride>>, hud: Option<Res<crate::ui::hud::GameHud>>, mut timers: ResMut<crate::audio::SoundTimers>, mut rs: ResMut<RideSounds>, mut audio: Audio, mixer: Res<Mixer>, scripts: Option<ResMut<crate::world::WorldScripts>>, frame: Res<crate::audio::AudioFrame>, mut rand_clock: ResMut<crate::rand_clock::RandClock>, mut queue: ResMut<crate::audio::CategoryQueue>) {
    let Some(ride) = ride else { return };
    let mixer = &*mixer;
    let gain = |c: usize| mixer.voice(c);
    let Some(listener) = Listeners::of(&ride) else { return };
    let racers = &ride.race.racers;
    let rs = &mut *rs;
    // The audio frame, if one follows this tick: in a race it runs the
    // category queue (`sound_queue_tick`), its deadlines in the timer
    // object's passes (`+0x88`).
    let frame_dt = frame.take(&mut rs.frame_seen);
    let passes = timers.count();
    if frame_dt.is_some() {
        queue.tick(passes);
    }
    // A restart's marker (`audio_race_restart`: category 0, voice 0, no
    // deadline, unless one is queued), which Go gives a deadline.
    if std::mem::take(&mut rs.restarted) {
        queue.restart_marker();
    }
    // The selected event (`newrace_event_record`, 0x144BC0: the record's
    // first word, which is its index, 0–22): the flow's, as the front end,
    // the event change and the load set it.
    let selected = hud.as_ref().map(|h| h.flow.overlays.info.event_id).filter(|&id| id >= 0);
    if selected.is_some() {
        rs.event_id = selected;
    }
    if rs.riders.len() != racers.len() {
        if selected.is_none() {
            // Without the flow (the viewers), the same course-code lookup
            // as the HUD's setup, then the record's first word.
            rs.event_id = ssx3_formats::data::read(crate::audio::extracted(&args).join("SLES_516.97")).ok()
                .and_then(|data| ssx3_formats::elf::Image::parse(&data).ok())
                .and_then(|exe| {
                    let code = ssx3_rider::rivals::course_code(&ride.world, ride.location)?;
                    let (index, _) = ssx3_hud::overlay::event_by_code(&exe, &code)?;
                    exe.u32(0x43D550 + 100 * index as u32).map(|id| id as i32)
                });
        }
        for r in rs.riders.iter_mut() {
            r.loops.iter_mut().flatten().for_each(Playing::stop);
            if let Some(mut p) = r.tumble.take() {
                p.stop_over(0.75);
            }
        }
        // The race's sounds reset (`0x292870` stops the boost loop too),
        // then `board_sound_start` for everyone (`0x292700`): you are rider 0.
        if let Some(v) = rs.boost_loop.take() {
            v.stop();
        }
        // The riding timers pending go with the race's sounds (the port's;
        // the music's stay in the shared table).
        timers.table().cancel(|c| matches!(c, Call::Sound(_)));
        (rs.level_msg, rs.coil, rs.tenth, rs.meter_pitch, rs.half) = (None, None, 0, 0x1000, 0);
        if let Some(v) = rs.trick_loop.take() {
            v.stop();
        }
        rs.trick_letters = false;
        rs.riders = racers.iter().enumerate().map(|(k, r)| RiderSounds { logic: BoardSounds::start(&r.board, k == ride.you, k, &rs.shared), loops: Vec::new(), impact: 0.0, tumble: None }).collect();
    }
    // The go as the gates open (`gamestate_countdown_tick` at 0), then the
    // countdown's beep the race's step made (`RaceEvents::countdown`: as
    // the countdown begins, at each whole second left, and with the go).
    if ride.last.started {
        flat(&mut audio, sound::go(), gain(cat::ARCADE));
        // `sound_go` ends with the restart's markers due in 50 passes
        // (`sound_queue_set_deadline(0, +0x260 + 50, 0)`).
        queue.set_deadline(qcat::RESTART, passes, 50, 0);
    }
    if ride.last.countdown.is_some() {
        flat(&mut audio, sound::countdown_beep(), gain(cat::EFFECTS));
    }
    // Your boost (`rider_boost`'s sounds) and trick level.
    if let (Some(before), Some(you)) = (ride.prev.get(ride.you), ride.yours()) {
        let held = ride.last_input.boost;
        let pressed = held && !rs.held;
        rs.held = held;
        if before.boosts.boost == 0.0 && you.board.boosts.boost > 0.0 {
            if rs.boost_loop.is_none() {
                rs.boost_loop = flat(&mut audio, sound::boost_loop(), gain(cat::ARCADE));
            }
            if pressed {
                flat(&mut audio, sound::boost_press(), gain(cat::ARCADE));
            }
        } else if pressed && you.board.boosts.boost == 0.0 && you.tricks.meter <= 0.0 {
            flat(&mut audio, sound::boost_empty(), gain(cat::ARCADE));
        }
        // A boost ended (`rider_boost` → `sound_boost_end` `0x299000`), or a
        // reset to the course begun (`sound_reset_to_path` ends one too):
        // the count back to none stops the loop.
        let reset = before.reset.is_none() && you.board.reset.is_some();
        if ((before.boosts.boost > 0.0 && you.board.boosts.boost == 0.0) || reset)
            && let Some(v) = rs.boost_loop.take()
        {
            v.stop();
        }
        // The world's boost pads (native 27's speed and trick boosts).
        if you.board.boosts.speed_boost > before.boosts.speed_boost {
            flat(&mut audio, sound::rider_effect(0), gain(cat::ARCADE));
        }
        if you.board.boosts.trick_boost > before.boosts.trick_boost {
            flat(&mut audio, sound::rider_effect(1), gain(cat::ARCADE));
        }
        // A tweak or an Uber begun.
        let grab = you.tricks.anim.map(|a| a.kind);
        if matches!(grab, Some(GrabKind::Tweak | GrabKind::Uber)) && grab != rs.grab {
            flat(&mut audio, sound::grab_tweak(), gain(cat::ARCADE));
        }
        rs.grab = grab;
        // A reset to the course begun (`rider_reset_to_path` → `0x299F48`).
        if before.reset.is_none() && you.board.reset.is_some() {
            flat(&mut audio, reset_sound(), gain(cat::EFFECTS));
        }
        // Taking first place (`rider_places` → `sound_place_change`).
        // Not while a category-1 entry plays; queued for 200 passes.
        if ride.race.racers.len() > 1 && !ride.race.counting && ride.last.places.iter().any(|&(k, _, now)| k == ride.you && now == 0) && !queue.playing(qcat::FIRST_PLACE, 0) {
            let v = flat(&mut audio, sound::first_place(), gain(cat::ARCADE));
            queue.push(qcat::FIRST_PLACE, v.as_ref(), passes, 200, 0);
        }
        // The trick object's calls: a jump that landed Ubers, a trick
        // button refused on a rail, the meter changed (its pitch reset).
        for post in &you.tricks.posts {
            match post {
                Post::Sound(TrickSound::Ubers { .. }) => _ = flat(&mut audio, sound::ubers_landed(), gain(cat::ARCADE)),
                Post::Sound(TrickSound::RailRefused) => _ = flat(&mut audio, sound::rail_refused(), gain(cat::ARCADE)),
                Post::Sound(TrickSound::MeterChanged) => rs.meter_pitch = 0x1000,
                Post::Sound(TrickSound::Effect { kind, .. }) => _ = flat(&mut audio, sound::rider_effect(*kind), gain(cat::ARCADE)),
                _ => {}
            }
        }
        // Message 9 (`trick_hud_tick`): its start the level's sound, its
        // end the level lost.
        let racing = !ride.race.counting && ride.race.clock >= 0.0;
        let step = LevelTimer::step(rs.level_msg, you.tricks.level_timer);
        match step {
            LevelTimer::Started if !you.board.finished => delay(&mut timers, sound::LEVEL_DELAY, sound::level_up(), 0x1000),
            LevelTimer::Ended if racing && !you.board.finished => _ = flat(&mut audio, sound::level_lost(), gain(cat::ARCADE)),
            _ => {}
        }
        rs.level_msg = step.progress();
        // `meter_sounds_tick`, in the audio frame: the gauge (stepped each
        // tick, as the HUD's) into a new tenth, the level's timer counting
        // down.
        let coil = coil_step(rs.coil, you.tricks.meter);
        rs.coil = Some(coil);
        if frame_dt.is_some() {
            let tenth = (coil * 10.0).floor() as i32;
            if rs.tenth < tenth && tenth > 0 {
                delay(&mut timers, sound::METER_DELAY, sound::meter_tenth(), rs.meter_pitch);
                rs.meter_pitch += sound::METER_PITCH_STEP;
            }
            rs.tenth = tenth;
            let half = (you.tricks.level_timer * 2.0).floor() as u32;
            if sound::level_ticks(half, rs.half) && racing && !you.board.finished {
                flat(&mut audio, sound::level_tick(), gain(cat::ARCADE));
            }
            rs.half = half;
            // `time_warning_tick`: the event's running limit (a trick
            // event's, `ssx3_race::event`; a race's has none: the race
            // handler's set-up, `0x239FE0`, clears the `GameModeMan`'s
            // `+0x78` and `+0x88` in every heat) and race rule 9.
            let elapsed = (ride.race.clock.max(0.0) * 60.0).round() as i32;
            if rs.time_warning.tick(ride.race.time_limit, ride.race.rules.no_checkpoints(), elapsed) {
                delay(&mut timers, sound::TIME_WARNING_DELAY, sound::time_warning(), 0x1000);
            }
        }
        // `trick_hud_tick`: message 10 shown while an Uber is under way or
        // the sequence has ended some, with room in the level (the feed's
        // letters), the trick loop with it; the points so far past another
        // hundred (`sound_counter_wrap`).
        let (ubers, uber) = you.tricks.hud_ubers();
        let letters = (uber || ubers > 0) && you.tricks.level < 10;
        match sound::trick_loop_action(rs.trick_letters, letters, ride.last.finished.contains(&0)) {
            sound::TrickLoopAction::Start => rs.trick_loop = flat(&mut audio, sound::trick_loop(), gain(cat::ARCADE)),
            sound::TrickLoopAction::Stop => {
                if let Some(v) = rs.trick_loop.take() {
                    v.stop();
                }
            }
            sound::TrickLoopAction::Keep => {}
        }
        rs.trick_letters = letters;
        let points = you.tricks.hud_points().0;
        if points > 0 {
            if points % 100 < rs.wrap {
                if let Some(v) = rs.wrap_voice.take() {
                    v.stop();
                }
                rs.wrap_voice = flat(&mut audio, sound::counter_wrap(), gain(cat::ARCADE));
            }
            rs.wrap = points % 100;
        }
    }
    // The step's events, as the game's states raise them.
    for &(k, e) in &ride.last.steps {
        let (Some(before), Some(r)) = (ride.prev.get(k), racers.get(k)) else { continue };
        let b = &r.board;
        let s = &mut rs.riders[k];
        let (was, now) = (before.physics_mode(), b.physics_mode());
        // Takeoff: off the snow or a rail into the air, yours alone, with
        // the readings from before this step.
        if k == ride.you && matches!(was, Mode::Ground | Mode::Rail) && now == Mode::Air {
            one_shot(&mut rs.takeoff, &mut audio, sound::takeoff(b, &s.logic.feel), k, cat::BOARD);
        }
        if was == Mode::Ground {
            s.logic.felt(b);
        }
        // A rail caught: its surface to the sound object, for everyone.
        if let Some(surface) = e.rail_caught {
            rs.shared.rail_surface = surface;
        }
        // A clean landing on the snow, or a rail caught from the air.
        let caught = before.rail.is_none() && b.rail.is_some_and(|g| g.from_air);
        if let Some(impact) = e.landed.filter(|_| b.crash.is_none()) {
            s.impact = impact;
        }
        if (e.landed.is_some() && b.crash.is_none()) || caught {
            let human = listener.local(k);
            if human || listener.within(b.pos, 100.0) {
                one_shot(&mut rs.landing, &mut audio, sound::landing(b, s.impact, human, rs.shared.rail_surface), k, cat::BOARD);
            }
        }
        // Crashes: the impact as one starts and at the air tumble's hits;
        // the tumble's loop through phase 2; your recover taps.
        let heard = listener.local(k) || listener.within(b.pos, 100.0);
        let (was_phase, phase) = (before.crash.map(|c| c.phase), b.crash.map(|c| c.phase));
        let hit = was_phase == Some(Phase::Air) && matches!(phase, Some(Phase::Ground | Phase::Respawn));
        if heard && ((was_phase.is_none() && phase.is_some()) || hit) {
            let i = sound::crash_impact(b, || rand_clock.draw());
            rs.crashes.push(Playing::start(&mut audio, i.bank, i.slot, k, Spatial::new(i.falloff, i.cutoff), i.volume, cat::EFFECTS));
        }
        if phase == Some(Phase::Ground) && was_phase != Some(Phase::Ground) && s.tumble.is_none() && heard {
            let sliding = b.crash.is_some_and(|c| c.sliding());
            one_shot(&mut s.tumble, &mut audio, sound::tumble_loop(sliding), k, cat::EFFECTS);
        } else if phase != Some(Phase::Ground)
            && let Some(mut p) = s.tumble.take()
        {
            // Over 0.75 s (`0x2AD318` with 0.75).
            p.stop_over(0.75);
        }
        if k == ride.you {
            if was_phase.is_none() && phase.is_some() {
                rs.recover_last = 0.0;
            }
            if let (Some(c0), Some(c)) = (before.crash, b.crash)
                && c.recover > c0.recover
            {
                if c.recover >= 1.0 {
                    if rs.recover_last != 1.0 {
                        flat(&mut audio, sound::recovered(), gain(cat::ARCADE));
                        rs.recover_last = 1.0;
                    }
                } else {
                    let (tap, pitch) = sound::recover_tap(c.recover, rs.recover_last);
                    flat_at(&mut audio, tap, pitch, gain(cat::ARCADE));
                    rs.recover_last = c.recover;
                }
            }
        }
        // Up from a crash on the snow: the landing's sound.
        if e.got_up.is_some() && !e.respawn && heard {
            one_shot(&mut rs.landing, &mut audio, sound::landing(b, s.impact, listener.local(k), rs.shared.rail_surface), k, cat::BOARD);
        }
        // A stall begun (`state_stall_enter` → `sound_stall_start`
        // `0x29D970`): a local human's, MAIN 0x61 at the default volume,
        // mix 9, no position.
        if listener.local(k) && before.stall.is_none() && b.stall.is_some() {
            flat(&mut audio, stall_start_sound(), gain(cat::ARCADE));
        }
        // The anim markers its instances passed in the step's pose
        // (`anim_marker_sounds` → `rider_anim_sound_play`, `0x289840`), a
        // local human's alone.
        if listener.local(k) {
            for s in r.anim.sounds.iter().filter_map(|&id| anim_marker_sound(id)) {
                rs.marks.push(Playing::start(&mut audio, s.bank, s.slot, k, Spatial::new(s.falloff, s.cutoff), s.volume, cat::EFFECTS));
            }
        }
        // A wall met on the snow (the ground's body collision), yours alone,
        // not while a category-6 entry plays; queued for 50 passes.
        if k == ride.you && before.grounded && e.wall.is_some() && !queue.playing(qcat::WALL, 0) {
            knock_sound(&mut rs.knocks, &mut queue, &mut audio, sound::wall_hit(), k, qcat::WALL, passes);
        }
    }
    // Riders knocking riders: the bump's thud, the punch's smack, the
    // knockout's chime.
    for kn in &ride.last.knocks {
        let (Some(v), Some(h)) = (racers.get(kn.rider), racers.get(kn.by)) else { continue };
        if kn.rider != ride.you && kn.by != ride.you {
            continue;
        }
        if kn.punch {
            if !queue.playing(qcat::PUNCH, 0) {
                knock_sound(&mut rs.knocks, &mut queue, &mut audio, sound::punch_hit(), kn.by, qcat::PUNCH, passes);
            }
            if kn.crashed && kn.by == 0 {
                delay(&mut timers, sound::KNOCKOUT_DELAY, sound::knockout(), 0x1000);
            }
        } else if listener.within(v.board.pos, 100.0) && listener.near_above(v.board.pos, 100.0) && !queue.playing(qcat::BUMP, 0) {
            // `sound_bump` (`0x2981B0`): within 100 m of a view
            // (`0x288868`), and of one whose eye is above the knocked rider.
            knock_sound(&mut rs.knocks, &mut queue, &mut audio, sound::bump((v.board.vel + h.board.vel).length()), kn.rider, qcat::BUMP, passes);
        }
    }
    // The `online` mod's bumping (none without it): our rider's knocks
    // with another machine's rider, as a knock between racers sounds (the
    // other's velocity taken as ours: riding together, near enough).
    for f in ride.last.foreign.iter().filter(|f| f.hit.ours.is_some() || (f.hit.punch && f.hit.theirs.is_some())) {
        let Some(v) = racers.get(ride.you) else { continue };
        if f.hit.punch {
            if !queue.playing(qcat::PUNCH, 0) {
                knock_sound(&mut rs.knocks, &mut queue, &mut audio, sound::punch_hit(), ride.you, qcat::PUNCH, passes);
            }
        } else if !queue.playing(qcat::BUMP, 0) {
            knock_sound(&mut rs.knocks, &mut queue, &mut audio, sound::bump((v.board.vel * 2.0).length()), ride.you, qcat::BUMP, passes);
        }
    }
    // `audio_rider_finish` (`0x286BC8`), after this tick's rider calls:
    // the focused rider's tumble loops stop over 0.75 s. Rider 0 is the
    // race's one local focus; other riders' finishes do not stop theirs.
    if ride.last.finished.contains(&0)
        && let Some(s) = rs.riders.first_mut()
        && let Some(mut p) = s.tumble.take()
    {
        p.stop_over(0.75);
    }
    // The world scripts' sounds (natives 30, 31, 73).
    if let Some(rt) = scripts.and_then(|s| s.into_inner().scripts.runtimes.get_mut(&ride.location)) {
        let place = |rt: &ssx3_script::world::Runtime, id: u32| rt.instance_matrix(id).map(|m| m.w_axis.truncate());
        for req in std::mem::take(&mut rt.sounds) {
            match req {
                ScriptSound::Once { instance, sound } => {
                    let Some((s, reference)) = sound::world_sound(sound, false, rs.event_id) else { continue };
                    // Not while an entry queued under the instance plays;
                    // queued so for 50 passes.
                    let busy = queue.playing(crate::audio::instance_category((ride.location, instance)), 0);
                    if let (false, Some(at)) = (busy, place(rt, instance)) {
                        let mut p = Playing::start(&mut audio, s.bank, s.slot, usize::MAX, Spatial::new(s.falloff, s.cutoff).with_reference(reference), s.volume, cat::EFFECTS);
                        p.at = Some(at);
                        queue.push(crate::audio::instance_category((ride.location, instance)), p.voice.as_ref(), passes, 50, 0);
                        rs.world_once.push((instance, p));
                    }
                }
                ScriptSound::Attach { instance, object, sound } => {
                    // The event gate comes before stopping/replacing an
                    // existing instance slot (`sound_world_attach`).
                    let Some((s, reference)) = sound::world_sound(sound, true, rs.event_id) else { continue };
                    let Some(at) = rt.held_sound_place(instance, object) else { continue };
                    rs.world_held.retain_mut(|(i, _, n, p)| {
                        let same = *i == instance && *n == sound;
                        if same {
                            p.stop();
                        }
                        !same
                    });
                    if rs.world_held.len() < 30 {
                        let mut p = Playing::start(&mut audio, s.bank, s.slot, usize::MAX, Spatial::new(s.falloff, s.cutoff).with_reference(reference), s.volume, cat::EFFECTS);
                        p.at = Some(at);
                        rs.world_held.push((instance, object, sound, p));
                    }
                }
                ScriptSound::Detach { instance, sound } => rs.world_held.retain_mut(|(i, _, n, p)| {
                    let same = *i == instance && *n == sound;
                    if same {
                        p.stop();
                    }
                    !same
                }),
            }
        }
        // The held slots refresh in audio_tick (`0x297CC8`), using the
        // same object/sub-object selection as at attach. A released
        // instance object stops its held slot rather than leaving it behind.
        if frame_dt.is_some() {
            rs.world_held.retain_mut(|(i, object, _, p)| {
                if let Some(at) = rt.held_sound_place(*i, *object) {
                    p.at = Some(at);
                    true
                } else {
                    p.stop();
                    false
                }
            });
        }
    }
    // The resume's distances (`0x2AD538`: every record's −1), so the next
    // 3D update takes doppler 1.
    if frame.change() == Some(crate::audio::PauseChange::Resume) {
        rs.for_each_spatial(Spatial::forget);
    }
    // The audio frame: the voice manager's tick, every voice's callback
    // and 3D update with the frame's time (none while it is paused).
    let Some(dt) = frame_dt.filter(|_| frame.voices()) else { return };
    rs.world_once.retain_mut(|(_, p)| {
        let at = p.at.unwrap_or(Vec3::ZERO);
        p.update(&mut audio, &listener, at, mixer, dt)
    });
    for (_, _, _, p) in rs.world_held.iter_mut() {
        let at = p.at.unwrap_or(Vec3::ZERO);
        p.update(&mut audio, &listener, at, mixer, dt);
    }
    // The loops: their callbacks, then the 3D update.
    for (k, s) in rs.riders.iter_mut().enumerate() {
        let b = &racers[k].board;
        // A rider a cinematic drives (the intro's actors): physics mode 3,
        // its probe's surface and readings, where its actor step put it.
        let acting = ride.cine.acting.get(k).and_then(Option::as_ref);
        let pos = match (acting, crate::nis::driven(&ride, k)) {
            (Some(a), Some(i)) => {
                s.logic.tick_driven(i.feel, i.surface, b.finished, false, &mut rs.shared);
                a.pos
            }
            _ => {
                s.logic.tick(b, false, &mut rs.shared);
                b.pos
            }
        };
        s.loops.resize_with(s.logic.loops.len(), || None);
        for (l, playing) in s.logic.loops.iter().zip(s.loops.iter_mut()) {
            if l.restart || playing.is_none() {
                if let Some(p) = playing.as_mut() {
                    p.stop();
                }
                *playing = Some(Playing::start(&mut audio, l.bank, l.slot, k, Spatial::new(sound::LOOP_DISTANCE, sound::LOOP_DISTANCE), 0, cat::BOARD));
            }
            if let Some(p) = playing.as_mut() {
                p.volume = l.volume;
                p.update(&mut audio, &listener, pos, mixer, dt);
            }
        }
    }
    for s in rs.riders.iter_mut() {
        if let Some(p) = s.tumble.as_mut() {
            let pos = racers.get(p.rider).map_or(Vec3::ZERO, |r| r.board.pos);
            if !p.update(&mut audio, &listener, pos, mixer, dt) {
                s.tumble = None;
            }
        }
    }
    for v in [&mut rs.crashes, &mut rs.marks] {
        v.retain_mut(|p| {
            let pos = racers.get(p.rider).map_or(Vec3::ZERO, |r| r.board.pos);
            p.update(&mut audio, &listener, pos, mixer, dt)
        });
    }
    // The cast riders' script sounds follow the root (`+0x110`): an
    // actor's as the cinematic places it.
    let root = |k: usize| ride.cine.acting.get(k).and_then(Option::as_ref).map(|a| a.pos).or_else(|| racers.get(k).map(|r| r.board.pos)).unwrap_or(Vec3::ZERO);
    for voices in rs.actors.iter_mut() {
        for slot in voices.iter_mut() {
            if let Some(p) = slot.as_mut()
                && !p.update(&mut audio, &listener, root(p.rider), mixer, dt)
            {
                *slot = None;
            }
        }
    }
    rs.actors_let_go.retain_mut(|p| p.update(&mut audio, &listener, root(p.rider), mixer, dt));
    for slot in [&mut rs.takeoff, &mut rs.landing] {
        if let Some(p) = slot.as_mut() {
            let pos = racers.get(p.rider).map_or(Vec3::ZERO, |r| r.board.pos);
            if !p.update(&mut audio, &listener, pos, mixer, dt) {
                *slot = None;
            }
        }
    }
    rs.knocks.retain_mut(|p| {
        let pos = racers.get(p.rider).map_or(Vec3::ZERO, |r| r.board.pos);
        p.update(&mut audio, &listener, pos, mixer, dt)
    });
}

/// A wall hit, punch or bump at its rider (category 5, its 3D update's),
/// queued under `qcat` for 50 passes (`sound_queue(…, +0x260 + 50, 0, 0)`).
fn knock_sound(knocks: &mut Vec<Playing>, queue: &mut crate::audio::CategoryQueue, audio: &mut Audio, s: OneShot, rider: usize, qcat: i32, passes: u32) {
    let p = Playing::start(audio, s.bank, s.slot, rider, Spatial::new(s.falloff, s.cutoff), s.volume, cat::EFFECTS);
    queue.push(qcat, p.voice.as_ref(), passes, 50, 0);
    knocks.push(p);
}

/// A riding one-shot `delay` ms later (`timer_sound` `0x2AD9C8`), at
/// `pitch`, mix 9.
fn delay(timers: &mut crate::audio::SoundTimers, delay: i32, s: OneShot, pitch: i32) {
    let call = SoundCall { bank: s.bank, slot: s.slot, volume: s.volume, pitch, category: cat::ARCADE as u8 };
    timers.table().start(delay, Call::Sound(call), 0, 0);
}

/// A reset to the course (`0x299F48`, from `rider_reset_to_path` `0x116198`,
/// every kind): for a local human rider MAIN 123 at the default volume,
/// mix 5, no position; it also stops the rider's tumble loops (the port's
/// stop with the crash's phase), ends a boost when boosts are counted, and
/// restarts the music's intensity for the focused rider (`race_music`).
fn reset_sound() -> OneShot {
    OneShot { bank: crate::audio::bank::MAIN, slot: 123, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// `sound_stall_start` (`0x29D970`).
fn stall_start_sound() -> OneShot {
    OneShot { bank: crate::audio::bank::MAIN, slot: 0x61, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// An anim marker's sound (`rider_anim_sound_play`, `0x289840`): markers
/// 0x50 and 0x51 play MAIN 0x51 and 0x50 (`anim_marker_sound_50`
/// `0x29BA20`, `_51` `0x29B690`), 0x52 MAIN 0x52 (`0x29BDB0`); volume 127,
/// falloff and cutoff 0 (30 m, never cut), mix 5, at the rider
/// (`Rider+0x110`). Other ids play nothing.
fn anim_marker_sound(id: u16) -> Option<OneShot> {
    let slot = match id {
        0x50 => 0x51,
        0x51 => 0x50,
        0x52 => 0x52,
        _ => return None,
    };
    Some(OneShot { bank: crate::audio::bank::MAIN, slot, volume: 127, falloff: 0.0, cutoff: 0.0 })
}
