//! The race's speech (`ssx3_audio::speech` around EA's library
//! `ssx3_audio::sed`; `docs/code/speech.md`): the riders' lines, the
//! announcer's and the grunts, from the race's events, through channel 0's
//! stream: a deck of our own that plays the segments the game queues back
//! to back, each heard as the game's 3D update places its speaker
//! (`audio::Spatial`) at its mix category's scalar. The segments are the
//! lines decoded from their bank's `.dat` (`<bank>.dat`'s `SCHl` streams, [`line`]).
//!
//! Clocks: the library's on the race's 60 Hz tick (the console's timer
//! interrupt); the game's audio frame, in which the speech ticks and the
//! voices are placed, at 50 a second (PAL's display) counted off the same
//! ticks (`audio::AudioFrame`). The sound object's generator is
//! `rand_clock`'s (`crate::rand_clock`).
//! Without an audio output (`--screenshot`) the deck is moved by the tick,
//! so the choices can be logged (`SSX3_SOUND_LOG`).

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use crate::mode::RaceCommands;
use crate::mode::RaceApp;
use ssx3_audio::mix::cat;
use ssx3_audio::speech::{self, Segment, Speaker, Speech, StreamState};
use ssx3_race::camera::Mode;
use ssx3_rider::crash::Phase;
use ssx3_race::sound::{self as ride_sound, grunt};
use ssx3_hud::feed::LevelTimer;
use ssx3_rider::trick::{Post, TrickSound};

use crate::Args;
use crate::audio::{self, Audio, Mixer, Pcm, Spatial, Voice};
use crate::ride::Ride;

/// A segment on the stream: its samples (none when its line doesn't
/// decode: then just its length), its gains and pitch as the last tick heard it, and
/// who is speaking.
struct Queued {
    pcm: Option<Arc<Pcm>>,
    frames: usize,
    rate: u32,
    left: f32,
    right: f32,
    pitch: f32,
    speaker: i32,
    /// The azimuth the 3D update places it at (a line on a rider; none
    /// flat): `positional-audio` renders it from there.
    azimuth: Option<u16>,
    /// Its voice record (kind 3, `speech_play_stream` → `voice_start`),
    /// held while its request is queued or playing.
    _record: Option<Voice>,
    /// Which push it was (the race's channel: the heard deck's and the
    /// model's copies alike, [`Channel`]).
    id: u64,
}

impl Queued {
    /// Its format as the stream compares them (`sstream_service`: the
    /// codec, the rate and the channels; the decoded lines keep the last
    /// two, the codec being EA's for every line).
    fn format(&self) -> (u32, usize) {
        (self.rate, self.pcm.as_ref().map_or(1, |p| p.channels()))
    }
}

/// Channel 0's stream, shared with the mixer thread.
#[derive(Default)]
pub struct Deck {
    /// The requests: the lines queued, those before [`Deck::cur`] mixed
    /// to their end but not yet posted played.
    queue: VecDeque<Queued>,
    /// The line sounding, and the frames into it (its own rate; a multiple
    /// of 2⁻¹⁶, the voice's resampler's position).
    cur: usize,
    pos: f64,
    /// The samples the voice's decoder has handed its resampler since the
    /// voice started, by the end of the last service pass, and where the
    /// front request and the line sounding start among them: the
    /// library's played count (`+0x14` of the request) as the game reads
    /// it.
    known: u64,
    front_start: u64,
    cur_start: u64,
    /// The format the stream's voice plays in (none after a stop, which
    /// clears it).
    format: Option<(u32, usize)>,
    /// `hi-fi-audio`: the line before the one sounding, its last samples.
    tail: crate::audio::library::Tail,
    /// `positional-audio`: whether the mix asks for the placed lines apart,
    /// and the last sample's placed part (its amplitude, at the game's
    /// level, and its azimuth).
    asking: bool,
    placed: Option<(f32, u16)>,
}

impl crate::audio::library::EeStream for Deck {
    /// A pass's block of the EE's mix (36 kHz): the voice's samples
    /// ([`Deck::mix36`]).
    fn mix(&mut self, out: &mut [[f32; 2]; crate::audio::library::BLOCK]) {
        for (i, o) in out.iter_mut().enumerate() {
            let [l, r] = self.mix36(i == 0, None);
            o[0] += l;
            o[1] += r;
        }
    }

    /// `hi-fi-audio`: the same voice at the output's rate, through `k`.
    fn mix_fine(&mut self, out: &mut [[f32; 2]; crate::audio::library::PASS], k: &ssx3_mods::hi_fi_audio::Kernel) {
        for (i, o) in out.iter_mut().enumerate() {
            let [l, r] = self.mix36(i == 0, Some(k));
            o[0] += l;
            o[1] += r;
        }
    }

    /// `positional-audio`: the lines on a rider apart.
    fn mix_placed(&mut self, out: &mut [[f32; 2]; crate::audio::library::BLOCK], placed: &mut [f32; crate::audio::library::BLOCK]) -> Option<u16> {
        let mut az = None;
        self.asking = true;
        for (i, (o, p)) in out.iter_mut().zip(placed.iter_mut()).enumerate() {
            let [l, r] = self.mix36(i == 0, None);
            if let Some((x, a)) = self.placed.take() {
                *p += x;
                az = Some(a);
            }
            o[0] += l;
            o[1] += r;
        }
        self.asking = false;
        az
    }

    /// The same at the output's rate.
    fn mix_fine_placed(&mut self, out: &mut [[f32; 2]; crate::audio::library::PASS], placed: &mut [f32; crate::audio::library::PASS], k: &ssx3_mods::hi_fi_audio::Kernel) -> Option<u16> {
        let mut az = None;
        self.asking = true;
        for (i, (o, p)) in out.iter_mut().zip(placed.iter_mut()).enumerate() {
            let [l, r] = self.mix36(i == 0, Some(k));
            if let Some((x, a)) = self.placed.take() {
                *p += x;
                az = Some(a);
            }
            o[0] += l;
            o[1] += r;
        }
        self.asking = false;
        az
    }
}

impl Deck {
    /// One sample of the EE's mix of the stream's voice (36 kHz), `pass`
    /// at the first of a service pass's block.
    ///
    /// A segment in another format than the voice's (`sstream_service`,
    /// `0x3B6D28`: its state 2) waits for the voice to drain, the segment
    /// before it played out, and is started on the library's next service
    /// pass (93.75 a second on the voices' clock, `audio::passes_in`), which
    /// restarts the voice in its format (`sstream_voice_start`) and queues
    /// its blocks: silence until then. The voice steps through its samples
    /// as its resampler does (`eemix_resample` `0x3CB090`: by its rate ×
    /// 4096 / 36,000 × its pitch, `voice_apply_rate`, interpolating), and
    /// at each pass the library learns what its decoder handed over by the
    /// one before (`sstream_post_played` `0x3C6B60`, posted at the next
    /// block's start and run after the mix, `sstream_run_posts`): the
    /// resampler's reach and the four it keeps. A request ends when the
    /// played count reaches its total (`sstream_consumed` `0x3B6660`), so a
    /// line stays the stream's current one after its last sample is mixed,
    /// until the pass that posts it.
    ///
    /// With `hi-fi-audio`'s filter (`fine`), a sample of the output's
    /// 48 kHz instead: the voice steps × [`crate::audio::library::FINE_STEP`] and
    /// is read through the filter.
    fn mix36(&mut self, pass: bool, fine: Option<&ssx3_mods::hi_fi_audio::Kernel>) -> [f32; 2] {
        let scale = if fine.is_some() { crate::audio::library::FINE_STEP } else { 1.0 };
        if let Some(seg) = self.queue.get(self.cur)
            && self.format != Some(seg.format())
        {
            if !pass {
                return [0.0; 2];
            }
            // The voice restarted in the line's format: the lines before
            // it are over.
            self.queue.drain(..self.cur);
            self.cur = 0;
            self.format = Some(self.queue[0].format());
            self.known = 0;
            self.front_start = 0;
            self.cur_start = 0;
            self.pos = 0.0;
            self.tail.clear();
        } else if pass && self.format.is_some() {
            self.known = self.cur_start + self.pos as u64 + 4;
            while self.cur > 0 && self.known >= self.front_start + self.queue[0].frames as u64 {
                self.front_start += self.queue[0].frames as u64;
                self.queue.pop_front();
                self.cur -= 1;
            }
        }
        let Some(seg) = self.queue.get(self.cur) else { return [0.0; 2] };
        let (mut l, mut r) = (0.0, 0.0);
        let i = self.pos as usize;
        let step = ssx3_audio::eemix::step_frames(seg.rate, (seg.pitch * 4096.0) as u32) * scale;
        if let Some(p) = &seg.pcm {
            let s = if let Some(k) = fine {
                k.sample(self.pos, step, |j| [self.tap(j)])[0]
            } else {
                let next = if i + 1 < p.frames() { p.at(i + 1, 0) } else { self.queue.get(self.cur + 1).and_then(|s| s.pcm.as_ref()).map_or(0.0, |q| q.at(0, 0)) };
                ssx3_audio::eemix::lerp(p.at(i, 0), next, self.pos)
            };
            l = s * seg.left;
            r = s * seg.right;
            // `positional-audio` asking: a line placed on a rider goes
            // apart, its power the game's two sides'.
            if let Some(az) = seg.azimuth.filter(|_| self.asking) {
                self.placed = Some((s * (seg.left * seg.left + seg.right * seg.right).sqrt(), az));
                (l, r) = (0.0, 0.0);
            }
        }
        self.pos += step;
        while let Some(seg) = self.queue.get(self.cur) {
            if self.pos < seg.frames as f64 {
                break;
            }
            if fine.is_some()
                && let Some(p) = &seg.pcm
            {
                self.tail.take(p.frames(), |k| [p.at(k, 0); 2]);
            }
            self.pos -= seg.frames as f64;
            self.cur_start += seg.frames as u64;
            self.cur += 1;
        }
        if self.cur >= self.queue.len() {
            self.pos = 0.0;
        }
        [l, r]
    }

    /// What the game asks of the stream: its requests (the segments
    /// queued and not yet posted played), whether the front one sounds
    /// (its voice in its format: not while it waits for the next pass to
    /// restart the voice) and its time left (`sstream_request_status`: its
    /// samples left by the library's played count × 1000 / its rate,
    /// truncated), 0 when it doesn't sound.
    fn state(&self) -> StreamState {
        let front = self.queue.front();
        let playing = front.is_some_and(|s| self.format == Some(s.format()));
        let left_ms = match front {
            Some(s) if playing && s.rate > 0 => {
                let played = self.known.saturating_sub(self.front_start).min(s.frames as u64);
                ((s.frames as u64 - played) * 1000 / u64::from(s.rate)) as f32
            }
            _ => 0.0,
        };
        StreamState { queued: front.is_some(), requests: self.queue.len(), playing, left_ms, speaker: front.map(|s| s.speaker) }
    }

    /// `hi-fi-audio`'s tap `j` of the voice, counted from the line
    /// sounding's start: before it the line before's tail, past its end the
    /// lines after, else silence.
    fn tap(&self, j: isize) -> f32 {
        if j < 0 {
            return self.tail.at(j)[0];
        }
        let mut j = j as usize;
        for seg in self.queue.range(self.cur..) {
            let Some(p) = &seg.pcm else { return 0.0 };
            if j < p.frames() {
                return p.at(j, 0);
            }
            j -= p.frames();
        }
        0.0
    }

    /// `speech_stop` (`0x2B0ED8` → the stream stopped): everything dropped.
    fn stop(&mut self) {
        self.queue.clear();
        self.tail.clear();
        self.pos = 0.0;
        self.format = None;
        self.known = 0;
        self.front_start = 0;
        self.cur = 0;
        self.cur_start = 0;
    }
}

impl Deck {
    /// The segment of push `id` at pitch `pitch` (the 3D update's).
    fn pitch(&mut self, id: u64, pitch: f32) {
        if let Some(q) = self.queue.iter_mut().find(|q| q.id == id) {
            q.pitch = pitch;
        }
    }

    /// A service pass's block of the EE's mix with nothing heard: the
    /// stream's bookkeeping alone (the model's, [`model_tick`]).
    fn pass(&mut self) {
        for i in 0..crate::audio::library::BLOCK {
            self.mix36(i == 0, None);
        }
    }
}

/// Channel 0 in the race's speech tick: the deck heard and the model
/// ([`RaceSpeech`]'s), pushed and stopped together; the speech's questions
/// answered from the model.
struct Channel<'a> {
    heard: std::sync::MutexGuard<'a, Deck>,
    model: &'a mut Deck,
    pushes: &'a mut u64,
}

impl Channel<'_> {
    fn state(&self) -> StreamState {
        self.model.state()
    }

    fn stop(&mut self) {
        self.heard.stop();
        self.model.stop();
    }

    /// A segment queued: on the deck heard, and its length on the model.
    fn push(&mut self, mut q: Queued) {
        *self.pushes += 1;
        q.id = *self.pushes;
        self.model.queue.push_back(Queued { pcm: None, frames: q.frames, rate: q.rate, left: 0.0, right: 0.0, pitch: q.pitch, speaker: q.speaker, azimuth: None, _record: None, id: q.id });
        self.heard.queue.push_back(q);
    }
}

/// Each race tick, before the race's systems (as the library's service
/// runs without an output, `crate::audio::frame_tick`): the model's
/// stream through the passes that fall in the tick's 800 output frames.
fn model_tick(rs: Option<ResMut<RaceSpeech>>, mut check: Local<crate::audio::ClockCheck>) {
    let Some(mut rs) = rs else { return };
    let rs = &mut *rs;
    model_advance(&mut rs.model, &mut rs.model_frames);
    if crate::audio::clock_check_on() {
        let (model, heard) = (rs.model.state().idle(), rs.heard_idle());
        check.note("speech channel 0 idle", (rs.model_frames / 800) as i64, model, heard);
    }
}

/// A tick's 800 output frames on the model, `frames` counting them: a
/// pass's block at each pass (`crate::audio::passes_in`).
fn model_advance(model: &mut Deck, frames: &mut u64) {
    let from = *frames;
    *frames += u64::from(crate::audio::OUT_RATE / ssx3_audio::frame::TICKS_HZ);
    for f in from + 1..=*frames {
        if crate::audio::passes_in(f).0 {
            model.pass();
        }
    }
}

/// A segment's 3D state, beside the deck's copy (same order).
struct Heard {
    seg: Segment,
    spatial: Spatial,
    /// The azimuth the stream's voice holds (`voice_set_azimuth`'s, sent
    /// past its hysteresis) and the last sent.
    azimuth: u16,
    sent_azimuth: Option<i32>,
    /// The view whose camera hears it, taken at its first 3D update.
    view: Option<usize>,
    /// It has come up (its category's scalar taken).
    begun: bool,
}

/// The last grunt (the category-3 queue's entry): its voice, rider, 3D
/// state, volume and character slot.
struct Grunt {
    voice: Voice,
    rider: usize,
    spatial: Spatial,
    volume: i32,
    character: i32,
    /// The view whose camera hears it, taken at its first 3D update.
    view: Option<usize>,
}

/// The DJ's note of the last result (`+0x57F8`–`+0x5814`), kept from one
/// race's sound object to the next.
#[derive(Resource, Default)]
struct DjKept(speech::DjResult);

/// The speech's half of the sound object, as a resource.
#[derive(Resource)]
pub struct RaceSpeech {
    speech: Option<Speech>,
    deck: Arc<Mutex<Deck>>,
    /// Channel 0 as the race's ticks play it (`crate::audio::speech`'s
    /// [`model_tick`]): the same segments, stops and pitches as the deck
    /// heard, its passes counted off the ticks. Every question the game
    /// asks of the stream is answered from it, so what the speech decides
    /// and what the cinematics read don't hang on the output's timing
    /// (`docs/code/sound.md`, *The sounds' clock*).
    model: Deck,
    /// The output frames the model has run (800 a tick), and the pushes.
    model_frames: u64,
    pushes: u64,
    heard: VecDeque<Heard>,
    audible: bool,
    /// The library's clock (the 60 Hz timer's count) and the last audio
    /// frame taken.
    ticks: u64,
    frame_seen: u64,
    /// The first player's grunt cycle (`+0x5734`) and the last grunt (its
    /// category-3 entry in `audio::CategoryQueue`).
    grunt_cycle: u32,
    grunt: Option<Grunt>,
    /// Each rider's takeoff cue waiting for its predictor (`+0x59E8`, a
    /// word a rider).
    takeoff_retry: [bool; 6],
    /// Message 9 as `trick_hud_tick` keeps it for each rider (its
    /// progress; `None` idle).
    level_msg: [Option<f32>; 6],
    /// The focused rider's trick level last audio frame (`+0x581C`) and
    /// that rider (`+0x5820`, its view: a new focus only noted).
    last_level: Option<(usize, u8)>,
    /// The riders' tick the sound object kept (`+0x582C`): as the race's
    /// sounds start (`audio_race_start_sounds`), at Go (`sound_go`) and at
    /// `music_session_start`; the pass lines wait 600 ticks from it.
    go_tick: i64,
    /// The cue lists' audio commands this tick (`cue_speech`, from the
    /// cinematics' step) and whether a replay played then.
    pub(crate) cue_commands: Vec<(u32, bool)>,
    /// The cast riders' script lines this tick (`rider_script_sounds`):
    /// the speaker's racer, the line, the racer it is about, and whether a
    /// replay played then.
    pub(crate) script_lines: Vec<(usize, u32, Option<usize>, bool)>,
}

impl RaceSpeech {
    /// `takeoff_cue_clear` (`0x2945C8`, from `audio_race_sound_reset`): the
    /// takeoff's retry flag dropped.
    pub(crate) fn takeoff_cue_clear(&mut self) {
        self.takeoff_retry = [false; 6];
    }

    /// `speech_channel_free(0)` (`0x2B0B50`): channel 0's stream idle, as
    /// the race's ticks play it (the model).
    pub fn channel_idle(&self) -> bool {
        self.model.state().idle()
    }

    /// The same, as the deck heard plays it (`SSX3_SOUND_CLOCK`'s check).
    pub fn heard_idle(&self) -> bool {
        self.deck.lock().is_ok_and(|d| d.state().idle())
    }

    /// Channel 0's segment is the DJ's (`speech_is_riders(10)` `0x2A0DE8`:
    /// its voice's `+0x80`), as the race's ticks play it.
    pub fn dj_speaking(&self) -> bool {
        Speech::is_speaking(&self.model.state(), speech::speaker::DJ)
    }

    /// The DJ's first-banter mark (`+0x5790`), which a music zone's DJ
    /// timer reads; none without the speech's data.
    pub fn dj_banter_mark(&self) -> Option<i32> {
        self.speech.as_ref().map(|s| s.dj.banter_mark)
    }

    /// The DJ's marks `music_game_event(19, 1)` reads: back on the
    /// mountain (`+0x6254`) and World Circuit's back-country intro
    /// (`+0x578C`); none without the speech's data.
    pub fn dj_event_marks(&self) -> Option<(bool, bool)> {
        self.speech.as_ref().map(|s| (s.dj.result.mountain, s.dj.bc_intro))
    }

    /// `pa_rider_line(sound, 0, 1, view)` for a world trigger's id 77
    /// (`wtrig_info_special` `0x2B6278`): the PA on the focused rider
    /// (you, racer 0) and its place in the race; false when channel 0
    /// speaks. Without the speech's data, taken.
    pub fn pa_trigger_line(&mut self, ride: &Ride) -> bool {
        let Some(sp) = self.speech.as_mut() else { return true };
        let Some(you) = ride.yours() else { return true };
        let setup = ride.audio_setup();
        let rider = Speaker { index: ride.you, character: you.board.character, variant: 0, local: true, focused: true, finished: you.board.finished, near: true };
        let who = speech::PaRider::Focus {
            rider,
            place: you.place as i32,
            race_like: matches!(setup.event_kind, 0..=4) || matches!(setup.game_mode, 0 | 5),
            game_mode_4: setup.game_mode == 4,
        };
        let stream = self.model.state();
        sp.pa_rider_line(who, true, setup.event_type, &stream, self.ticks as u32) != speech::PaTook::Refused
    }
}

pub struct SpeechPlugin;

impl Plugin for SpeechPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<GruntBanks>()
            .init_resource::<DjKept>()
            .add_systems(OnEnter(crate::mode::AppState::Race), load)
            .add_systems(OnEnter(crate::mode::AppState::FrontEnd), fe_load)
            .add_systems(Update, (fe_load.after(crate::ui::frontend::FrontendTick), fe_tick.after(crate::ui::frontend::FrontendTick)).chain().run_if(in_state(crate::mode::AppState::FrontEnd)))
            // After the race's results (`crate::ui::hud::race_posts`): `audio_rider_finish`
            // runs after `rider_result_submit` in `rider_finish`.
            .add_systems(FixedUpdate, model_tick.after(crate::audio::frame_tick).before(crate::ride::RaceTick))
            .add_systems(FixedUpdate, (load_grunts, tick, keep_dj).chain().after(crate::audio::ride_sound::tick).after(crate::audio::race_music::tick).after(crate::audio::race_music::flow_tick).after(crate::audio::world_sound::tick).after(crate::ui::hud::race_posts));
    }
}

/// Reads the event database and the headers (`SPEECH.BIG` and the
/// options' language's bank, `speech_set_language` `0x29EAB8`), and starts
/// the deck's stream.
fn load(mut commands: Commands, args: Res<Args>, library: Res<crate::audio::library::Library>, mut clock: ResMut<crate::rand_clock::RandClock>, kept: Res<DjKept>, career: Res<crate::save::Career>) {
    let root = audio::extracted(&args).join("DATA/AUDIO");
    // The library is seeded from the sound object's generator
    // (`SPCH_Init` `0x2B0A08`: `sound_rand`, `rand_clock`).
    let seed = clock.draw();
    let mut speech = Speech::load(&root, language(&career), seed);
    // The sound object lives through the boot; the port's is made anew a
    // race, so the DJ's note of the last result comes over.
    if let Some(s) = speech.as_mut() {
        s.dj.result = kept.0;
    }
    let audible = args.screenshot.is_none() && speech.as_ref().is_some_and(|s| s.dats.iter().any(ssx3_formats::data::is_file));
    match &speech {
        Some(s) => info!("speech: {} events, {} banks{}", s.lib.db.events.len(), s.dats.len(), if audible { "" } else { " (silent: no speech or no output)" }),
        None => info!("speech: no event database: silent"),
    }
    let deck = Arc::new(Mutex::new(Deck::default()));
    // The stream's voice into the EE mix, the last race's let go.
    library.set_stream(crate::audio::library::StreamKind::RaceSpeech, Some(deck.clone() as crate::audio::library::Stream));
    commands.insert_race_resource(RaceSpeech {
        speech,
        deck,
        model: Deck::default(),
        model_frames: 0,
        pushes: 0,
        heard: VecDeque::new(),
        audible,
        ticks: 1000,
        frame_seen: 0,
        grunt_cycle: 0,
        grunt: None,
        go_tick: 0,
        cue_commands: Vec::new(),
        script_lines: Vec::new(),
        takeoff_retry: [false; 6],
        level_msg: [None; 6],
        last_level: None,
    });
}

/// The front end's channel 0: the same library and a deck of its own,
/// made once, for the riders' front-end lines (`rider_view_speak`).
#[derive(Resource)]
pub(crate) struct FrontEndSpeech {
    speech: Option<Speech>,
    deck: Arc<Mutex<Deck>>,
    audible: bool,
    /// The language's code it was made in.
    language: u32,
}

/// The options word's language as `speech_language_code` gives it.
fn language(career: &crate::save::Career) -> u32 {
    speech::language_code(career.options >> 22 & 7)
}

/// The front end's speech, made the first time the front end is entered
/// (its seed the sound object's draw, as the race's), and again in the new
/// language when the options change it (`speech_set_language(…, 1)`: the
/// speech shut down and started again, `SPCH_Init` drawing its seed).
fn fe_load(mut commands: Commands, args: Res<Args>, library: Res<crate::audio::library::Library>, mut clock: ResMut<crate::rand_clock::RandClock>, made: Option<Res<FrontEndSpeech>>, career: Res<crate::save::Career>) {
    let code = language(&career);
    if made.as_ref().is_some_and(|m| m.language == code) {
        return;
    }
    let root = audio::extracted(&args).join("DATA/AUDIO");
    let mut speech = Speech::load(&root, code, clock.draw());
    if let Some(s) = speech.as_mut() {
        s.in_race = false;
    }
    let audible = args.screenshot.is_none() && speech.as_ref().is_some_and(|s| s.dats.iter().any(ssx3_formats::data::is_file));
    let deck = Arc::new(Mutex::new(Deck::default()));
    library.set_stream(crate::audio::library::StreamKind::FeSpeech, Some(deck.clone() as crate::audio::library::Stream));
    commands.insert_resource(FrontEndSpeech { speech, deck, audible, language: code });
}

/// Each drawn frame of the front end (its audio frame): the lines the
/// rider views asked for (`fe_rider_line`), then channel 0's tick, its
/// segments flat at their category's scalar (the options' mix, the front
/// end's trims).
fn fe_tick(fe: Option<ResMut<crate::ui::frontend::Fe>>, fs: Option<ResMut<FrontEndSpeech>>, career: Res<crate::save::Career>, mut clock: ResMut<crate::rand_clock::RandClock>, library: Res<crate::audio::library::Library>) {
    let (Some(mut fe), Some(mut fs)) = (fe, fs) else { return };
    let lines = fe.fe.take_lines();
    let fs = &mut *fs;
    let Some(sp) = fs.speech.as_mut() else { return };
    let now = fe.ticks + 1000;
    let mode = fe.fe.setup_now().mode;
    let deck = fs.deck.clone();
    let mut deck = deck.lock().expect("speech deck");
    for (character, equip) in lines {
        if let Ok(c) = usize::try_from(character) {
            sp.fe_rider_line(c, equip, mode, &deck.state(), now);
        }
    }
    let segs = sp.tick(&deck.state(), now, |_| false, &mut || clock.draw());
    if std::mem::take(&mut sp.stop_stream) {
        deck.stop();
    }
    // The front end's trims (`sound_set_trims` set 0).
    let mut mix = ssx3_audio::mix::Mix::front_end();
    mix.apply_options(career.options, career.radio_mode);
    let mixer = Mixer(mix);
    let speakers = ssx3_audio::snd::Speakers::stereo();
    for seg in segs {
        // `voice_start(…, 3)`: with no record free the stream's voice is
        // stopped at once.
        let Some(record) = library.lock().core.voices.records.claim() else { continue };
        let pcm = sp.dat(seg.bank).and_then(|d| line(d, seg.line));
        let (frames, rate) = pcm.as_ref().map_or((0, 22050), |p| (p.frames(), p.rate));
        let g = mixer.gain_for(seg.category, seg.speaker);
        deck.queue.push_back(Queued { pcm: if fs.audible { pcm } else { None }, frames, rate, left: g * speakers.gain(1, 0), right: g * speakers.gain(0, 0), pitch: 1.0, speaker: seg.speaker, azimuth: None, _record: Some(record), id: 0 });
    }
    if audio::log_on() {
        for l in sp.log.drain(..) {
            info!("speech (front end): {l}");
        }
    } else {
        sp.log.clear();
    }
}

/// The grunt banks' file codes by character slot (`grunt_banks_load`).
const GRUNT_CODES: [&str; 10] = ["MOB", "KAO", "ARI", "MAC", "ZOE", "GRF", "ELI", "NAT", "PSY", "VIG"];

/// The character whose grunts bank 14 holds.
#[derive(Resource, Default)]
struct GruntBanks(Option<usize>);

/// `grunt_banks_load` (`0x29F120`): bank 14 your character's grunts, bank
/// 15 the AI's, as a race begins.
fn load_grunts(ride: Option<Res<Ride>>, mut loaded: ResMut<GruntBanks>, mut sounds: ResMut<audio::Sounds>, args: Res<Args>) {
    let Some(you) = ride.as_ref().and_then(|r| r.yours()) else { return };
    if loaded.0 == Some(you.board.character) || args.screenshot.is_some() {
        return;
    }
    let dir = audio::extracted(&args).join("DATA/AUDIO");
    let code = GRUNT_CODES.get(you.board.character).copied().unwrap_or("MOB");
    sounds.load_bank(ride_sound::GRUNT_PLAYER, &dir.join(format!("GRNT_{code}.BNK")));
    sounds.load_bank(ride_sound::GRUNT_AI, &dir.join("GRNT_AI.BNK"));
    loaded.0 = Some(you.board.character);
}

/// What follows a grunt: a bump's line (for a stumble or not), a knock's
/// lines (the knocker), or nothing.
#[derive(Clone, Copy)]
enum After {
    Nothing,
    Bump(bool),
    Knock(usize),
}

/// The knock and pass lines' mood between two racers
/// (`speech_rivalry_mood`): `ai_aggression` both ways and the relation
/// (`0x155B20`) from the race's rivalries (`Race::relations`).
/// The DJ's note as this tick left it, for the next race's sound object.
fn keep_dj(rs: Option<Res<RaceSpeech>>, mut kept: ResMut<DjKept>) {
    if let Some(s) = rs.as_ref().and_then(|rs| rs.speech.as_ref()) {
        kept.0 = s.dj.result;
    }
}

fn mood(race: &ssx3_race::race::Race, a: usize, b: usize) -> u8 {
    let (wa, wb, rival) = (race.who(a), race.who(b), race.rival_character);
    let r = &race.relations;
    speech::rivalry_mood(race.racers.len(), a == 0 && b == 0, r.aggression(wa, wb, rival).max(0) as u8, r.aggression(wb, wa, rival).max(0) as u8, r.relation(wa, wb, rival).max(0) as u8)
}

/// Line `n` of a bank: the `n`th stream of its `.dat`, decoded.
fn line(dat: &Path, n: usize) -> Option<Arc<Pcm>> {
    let data = ssx3_formats::data::read(dat).ok()?;
    let range = ssx3_formats::ea_audio::split_streams(&data).ok()?.into_iter().nth(n)?;
    match ssx3_formats::ea_codec::decode_schl(&data[range]) {
        Ok(s) => Pcm::from_sound(s, None).map(Arc::new),
        Err(e) => {
            warn!("speech: {} line {n}: {e}", dat.display());
            None
        }
    }
}

/// Each race tick, after the sounds: the race's events to the lines and
/// grunts, the audio frames due (the speech tick, the takeoff retry), the
/// stream's segments heard where their speakers are.
#[allow(clippy::too_many_arguments)]
fn tick(ride: Option<Res<Ride>>, rs: Option<ResMut<RaceSpeech>>, mut mixer: ResMut<Mixer>, mut music: Option<ResMut<crate::audio::race_music::RaceMusic>>, mut audio: Audio, frame: Res<audio::AudioFrame>, mut clock: ResMut<crate::rand_clock::RandClock>, career: Res<crate::save::Career>, timers: ResMut<audio::SoundTimers>, mut queue: ResMut<audio::CategoryQueue>, hud: Option<Res<crate::ui::hud::GameHud>>) {
    let (Some(ride), Some(mut rs)) = (ride, rs) else { return };
    let rs = &mut *rs;
    let Some(sp) = rs.speech.as_mut() else { return };
    // Each view's camera (`sound_view_for_rider`, `0x288748`, as the riding
    // sounds take theirs: `crate::audio::ride_sound::Listeners`).
    let Some(listeners) = crate::audio::ride_sound::Listeners::of(&ride) else { return };
    let racers = &ride.race.racers;
    let Some(you) = ride.yours() else { return };
    let setup = ride.audio_setup();
    let heard_deck = rs.deck.clone();
    let mut deck = Channel { heard: heard_deck.lock().expect("speech deck"), model: &mut rs.model, pushes: &mut rs.pushes };
    if ride.is_added() {
        // A new race (`audio_race_leave` stopped the speech and cleared the
        // DJ's flags, `dj_flags_clear`; `audio_race_enter` took the
        // first-time flags from the career: the events the player's
        // character started, `player_event_new`).
        deck.stop();
        rs.heard.clear();
        rs.takeoff_retry = [false; 6];
        rs.last_level = None;
        rs.go_tick = ride.race.tick;
        sp.dj_flags_clear();
        // `location_rival` (`0x145750`) by NewRace's event (its course
        // code's area is its peak).
        let code = ride.newrace.and_then(|(_, e, _, _)| ssx3_hud::eventselect::EVENTS.get(usize::from(e))).map_or("", |e| e.1);
        let rival = ride.race.rival_character.unwrap_or_else(|| ssx3_rider::rivals::event_rival(code, you.board.character));
        // `dj_banter`'s medals (`reward_medal` of profile 0, the first
        // slot's character): types 4 and 5 in the back-country event of
        // NewRace's event's peak (14 on peak 1, 15 on peak 2, else 16).
        let back_country = match speech::event_peak(setup.event_kind) {
            1 => 14,
            2 => 15,
            _ => 16,
        };
        let medal = |ty| career.best_medal(you.board.character, back_country, ty) != 0xFF;
        let back_country_medals = medal(4) && medal(5);
        sp.dj_race_enter(speech::DjRace { event_kind: setup.event_kind, event_type_6_11: (6..=11).contains(&setup.event_type), player: you.board.character, rival, events_done: career.events_done(you.board.character), peak2_closed: career.map_career(you.board.character).is_none_or(|m| m.peak_locked[0]), back_country_medals, ..speech::DjRace::default() });
    }
    rs.ticks += 1;
    let now = rs.ticks as u32;
    if let Some(t) = music.as_mut().and_then(|m| m.session_tick.take()) {
        rs.go_tick = t;
    }
    // The riders as the speech sees them: the human players are the first
    // racers, local (`Rider+0x87C`); the focus is `sound_focus_rider(−1)`
    // (`0x285AC0`): the local human in the best place, else the first
    // (with two players, either); near is within 30 m of some view's
    // camera (`0x288868`).
    // In a race of the `online` mod the local human is yours alone
    // (`Ride::locals`), the other players' riders spoken of as the AI's.
    let locals = listeners.players.start..listeners.players.end.max(listeners.players.start + 1).min(racers.len());
    let focus = locals.clone().min_by_key(|&k| racers[k].place).unwrap_or(locals.start);
    let speaker = |k: usize| -> Speaker {
        let r = &racers[k];
        Speaker { index: k, character: r.board.character, variant: 0, local: locals.contains(&k), focused: k == focus, finished: r.board.finished, near: listeners.within(r.board.pos, speech::LINE_REACH) }
    };
    let you = &racers[focus];
    // The riders' manager's first two, for the DJ's rival line.
    sp.riders = (racers.len() > 1).then(|| (speaker(0), speaker(1)));
    // `voices_pause_all` on the stream's record (`0x2AC7F0`: kind 3, pitch
    // 0 through `0x2A9C60` → the library's stream pitch `0x3B7B08`, which
    // holds it as `music_pause` holds the song's; level 0): the pause's
    // and a NIS video's play alike.
    if frame.voices_change() == Some(audio::PauseChange::Pause) {
        for q in deck.heard.queue.iter_mut().chain(deck.model.queue.iter_mut()) {
            (q.pitch, q.left, q.right) = (0.0, 0.0, 0.0);
        }
    }
    let stream = deck.state();
    let racing = !ride.race.counting && ride.race.clock >= 0.0;

    // Grunts (`sound_grunt` `0x29F388`): from a crash's start
    // (`rider_crash`), the get-up after a rolling tumble
    // (`crash_phase_ground`), and the knocked rider of a knock, forced
    // (`speech_knock_lines` `0x2A0758`, when neither rider is past the
    // finish and one is local or the focus).
    // A wobble begun by a wall or a massless part (`rider_bump` with its
    // flag: any wobble but a knock's) speaks (`speech_bump_line`): its
    // grunt, then for a stumble (anims 0x3A, 0x3C) your line.
    let mut grunts: Vec<(usize, u8, bool, After)> = Vec::new();
    let mut took_off = Vec::new();
    for &(k, _) in &ride.last.steps {
        let (Some(before), Some(r)) = (ride.prev.get(k), racers.get(k)) else { continue };
        let (was, phase) = (before.crash.map(|c| c.phase), r.board.crash.map(|c| c.phase));
        if was.is_none() && phase.is_some() {
            grunts.push((k, grunt::CRASH, false, After::Nothing));
        }
        if was == Some(Phase::Ground) && phase == Some(Phase::GetUp) && before.crash.is_some_and(|c| c.rolling()) {
            grunts.push((k, grunt::GET_UP, false, After::Nothing));
        }
        if before.anim.wobble.is_none()
            && let Some((anim, _)) = r.board.anim.wobble
            && !ride.last.knocks.iter().any(|kn| kn.rider == k)
            && Speech::bump_heard(&speaker(k), &stream)
        {
            grunts.push((k, grunt::BUMP, false, After::Bump(matches!(anim, 0x3A | 0x3C))));
        }
        // `sound_takeoff` → `takeoff_cue` for every rider that leaves the
        // ground or a rail (the line's own gate takes the local riders and
        // the focus).
        if matches!(before.physics_mode(), Mode::Ground | Mode::Rail) && r.board.physics_mode() == Mode::Air {
            took_off.push(k);
        }
    }
    // No knock or pass speaks while a NIS plays (the script engine's
    // `+0x550` not 2).
    let nis = ride.cine.nis.playing().is_some();
    for kn in ride.last.knocks.iter().filter(|_| !nis) {
        let (a, b) = (speaker(kn.by), speaker(kn.rider));
        if !a.finished && !b.finished && (a.local || b.local || a.focused || b.focused) {
            // Only a punch that wobbled speaks (the four rivalry events'
            // flags).
            let after = if kn.punch && !kn.crashed { After::Knock(kn.by) } else { After::Nothing };
            grunts.push((kn.rider, grunt::CRASH, true, after));
        }
    }
    for (k, kind, force, after) in grunts {
        if let After::Bump(stumble) = after {
            sp.bump_line(&speaker(k), stumble, now);
        }
        let s = speaker(k);
        'grunt: {
            // Another rider's grunt waits while channel 0 speaks for its
            // character (unless forced); none past the finish, nor while a
            // category-3 entry plays (the last grunt's, 50 passes).
            if (!s.local && !force && Speech::is_speaking(&deck.state(), s.character as i32)) || s.finished {
                break 'grunt;
            }
            if queue.playing(ssx3_audio::queue::cat::GRUNT, 0) {
                break 'grunt;
            }
            // A grunt cuts its character's line (`speech_cut_rider`).
            if Speech::is_speaking(&deck.state(), s.character as i32) {
                deck.stop();
                rs.heard.clear();
                sp.log.push(format!("cut rider {k}'s line"));
            }
            let g = ride_sound::grunt(kind, k == ride.you, s.character, 0, racers[k].board.vel.length(), s.local, || clock.draw(), &mut rs.grunt_cycle);
            let voice = audio.play(g.bank, usize::from(g.slot), audio::Gain { scalar: 0.0, master: 0 }, 0, 0.0, 1.0);
            queue.push(ssx3_audio::queue::cat::GRUNT, voice.as_ref(), timers.count(), 50, 0);
            rs.grunt = voice.map(|voice| Grunt { voice, rider: k, spatial: Spatial::new(g.falloff, g.cutoff), volume: g.volume, character: s.character as i32, view: None });
            sp.log.push(format!("grunt rider {k} kind {kind}: bank {} slot {} at {}", g.bank, g.slot, g.volume));
        }
        // A punch that wobbled: the knock lines after the knocked rider's
        // grunt, by the riders' mood.
        if let After::Knock(by) = after {
            let mood = mood(&ride.race, by, k);
            sp.knock_lines(&speaker(by), &s, mood, &deck.state(), now);
        }
    }
    // Places changed (`sound_place_change` `0x299B50`, from `rider_places`):
    // a local rider's or the focus's, while racing, in game mode 0, with
    // two riders or more: a place gained, the pass lines with the rider now
    // behind; lost, with the rider now ahead as the passer.
    if racing && setup.game_mode == 0 && racers.len() > 1 && !nis {
        let at = |place: usize| racers.iter().position(|r| r.place == place);
        for &(k, before, place) in ride.last.places.iter().filter(|p| locals.contains(&p.0) || p.0 == focus) {
            let pair = if place < before { at(place + 1).map(|b| (k, b)) } else { place.checked_sub(1).and_then(at).map(|a| (a, k)) };
            if let Some((a, b)) = pair {
                let dir = racers[b].board.ai.line_dir.map_or(Vec3::ZERO, |d| d.with_z(0.0).normalize_or_zero());
                let closing = (racers[a].board.vel - racers[b].board.vel).dot(dir);
                let since_go = ride.race.tick - rs.go_tick;
                sp.pass_lines(&speaker(a), &speaker(b), closing, since_go, mood(&ride.race, a, b), &deck.state(), now);
            }
        }
    }
    // A takeoff (`0x293E98` → `takeoff_cue` `0x2943A0`): the line once
    // the rider's landing predictor answers (found or none), else its
    // retry each audio frame.
    for k in took_off {
        let p = &racers[k].board.landing.predictor;
        if matches!(p.status, 1 | 3) {
            sp.takeoff_line(&speaker(k), p.time, setup.event_kind, &stream, now);
        } else if let Some(f) = rs.takeoff_retry.get_mut(k) {
            *f = true;
        }
    }
    // Reactions of kinds 1 and 2 (`rider_reaction` → `speech_reaction_line`).
    for &(k, kind) in &ride.last.reactions {
        if matches!(kind, ssx3_rider::reaction::CHEER | ssx3_rider::reaction::UBER) {
            sp.reaction_line(&speaker(k), kind == ssx3_rider::reaction::UBER, setup.event_kind, now);
        }
    }
    // A press held over 0.8 with its aim past half way, on a step that
    // reaches `press_depth` (→ `speech_press_line`).
    for (k, r) in racers.iter().enumerate() {
        if r.tricks.press.is_some_and(|p| p.line) {
            sp.press_line(&speaker(k), &stream, now);
        }
    }
    // Leaving the crash state on an even tick (`state_crash_leave`).
    for &k in &ride.last.crash_left {
        sp.crash_leave_line(&speaker(k), setup.event_kind, setup.game_mode.into(), &stream, now);
    }
    // A view's focused rider finishing still in (`audio_rider_finish`
    // `0x286BC8`, each player its own view's, `Rider+0x480` clear): the
    // PA's finish line in a race-like event (`0x2A3DA0`); else in split
    // screen (`[0x535611]` 2) the finish line once the race is over
    // (`race_over` `0x12A250`: every player has a finish time) and its
    // rider line before; in the other modes the finish line in the final
    // heat (the `GameModeMan`'s heat above 2, here none to go), else its
    // rider line; the place `[0x536130]` as the results left it: written
    // by their ranking (`results_rank_times`, `results_rank_scores`), which
    // `rider_result_submit` runs before (at a human's finish with the race
    // over: the HUD's `RaceInfo`), else 9 as the handler's set-up cleared
    // it (`0x238C08`).
    let race_like = matches!(setup.event_kind, 0..=4) || matches!(setup.game_mode, 0 | 5);
    let race_over = racers[locals.clone()].iter().all(|r| r.board.finished);
    for k in locals.clone().filter(|k| ride.last.finished.contains(k) && !racers[*k].dnf) {
        let place = hud.as_ref().and_then(|h| h.flow.overlays.info.places.first().copied()).map_or(9, |p| p as i32);
        let finish_line = race_like || if setup.setup_mode == 2 { race_over } else { !ride.heats_to_go() };
        if finish_line {
            // In the rival challenges, a timer for the rider's place line.
            if sp.pa_finish_line(&speaker(k), place, setup.event_type, now) {
                timers.table().start(1000, ssx3_audio::timer::Call::PlaceLine, k as i32, 0);
            }
        } else if let speech::PaTook::PlaceTimer(t) = sp.pa_rider_line(speech::PaRider::Given { rider: speaker(k), place }, false, setup.event_type, &stream, now) {
            timers.table().start(1000, ssx3_audio::timer::Call::PlaceLine, t as i32, 0);
        }
    }
    // Then, in World Circuit (`[0x535611]` 0), the DJ's note of the result
    // (`dj_rider_finish` `0x2A42E8`), still in or not: the `GameModeMan`'s
    // heat, next and `+0x98` (as the results just left them: a challenge's
    // heat is 1, its next and `+0x98` its handler's), your place, your
    // knockdowns in a race-like event and your Ubers (the trick object's
    // `+0x128`, `+0x114`).
    let heats = ride.heats_now().or_else(|| ride.challenge.as_ref().map(|c| (1, c.event.next, c.event.heats_on)));
    if ride.last.finished.contains(&0)
        && setup.setup_mode == 0
        && let Some((heat, next_heat, heats_flag)) = heats
    {
        let stats = you.tricks.run_stats();
        sp.dj_rider_finish(&speech::DjFinish {
            heat,
            next_heat,
            heats_flag,
            place: you.place as i32,
            knockdowns: if race_like { stats.knockdowns as i32 } else { 0 },
            ubers: stats.uber_tricks as i32,
            still_in: !you.dnf,
            event_kind: setup.event_kind as i32,
        });
    }
    // The cue lists' audio commands (`cue_speech`): the riders' manager's
    // first two and their places, the Reward interface's medal.
    for (command, blocked) in std::mem::take(&mut rs.cue_commands) {
        let second = if racers.len() > 1 { 1 } else { 0 };
        let c = speech::CueSpeech {
            riders: [speaker(0), speaker(second)],
            places: [you.place as i32, racers[second].place as i32],
            setup_mode: setup.setup_mode,
            event_type: setup.event_type,
            game_mode_4: setup.game_mode == 4,
            count: racers.len(),
            category_0: queue.playing(0, 0),
            blocked,
            medal: career.last_reward.map_or(-1, |(_, m)| if m == 0xFF { -1 } else { i32::from(m) }),
        };
        if sp.cue_speech(command, &c, now) {
            timers.table().start(1000, ssx3_audio::timer::Call::PlaceLine, 0, 0);
        }
    }
    // The cast riders' script lines (`rider_script_sounds`): each needs the
    // speaker near a listener where the cinematic has it (its root), no
    // replay; line 100 + n `rider_script_line` n (0 `rider_line_20d3`, 1
    // `rider_line_20d4`) about the cast rider, 2 `rider_place_line`.
    for (k, line, about, blocked) in std::mem::take(&mut rs.script_lines) {
        if blocked || k >= racers.len() {
            continue;
        }
        let at = ride.cine.acting.get(k).and_then(Option::as_ref).map_or(racers[k].board.pos, |a| a.pos);
        let s = Speaker { near: listeners.within(at, speech::LINE_REACH), ..speaker(k) };
        match line {
            100 | 101 => {
                let Some(a) = about.filter(|&a| a < racers.len()) else { continue };
                if line == 100 {
                    sp.rider_line_20d3(&s, &speaker(a), now);
                } else {
                    sp.rider_line_20d4(&s, &speaker(a), now);
                }
            }
            2 => sp.rider_place_line(&s, racers[k].place as i32, setup.event_type, setup.setup_mode, now),
            _ => {}
        }
    }
    // The place-line timers run out (`rider_place_line_timer`): the rider
    // of the timer, else the first.
    for k in music.as_mut().map(|m| m.take_place_lines()).unwrap_or_default() {
        let k = usize::try_from(k).ok().filter(|&k| k < racers.len()).unwrap_or(0);
        sp.rider_place_line(&speaker(k), racers[k].place as i32, setup.event_type, setup.setup_mode, now);
    }
    // Out of time (`rider_time_limit`, the only DNF the port has): after
    // `rider_finish`, `arcade_level_line(2)` for the rider.
    for &k in ride.last.finished.iter().filter(|&&k| racers[k].dnf) {
        sp.level_line(&speaker(k), 2, now);
    }
    // The trick level's timer starting (`sound_trick_level` `0x299360`,
    // each rider's; the line the focus's before the finish): the
    // announcer by the level (16 at 10, 4 below 5, else 8).
    for (k, r) in racers.iter().enumerate().take(rs.level_msg.len()) {
        let step = LevelTimer::step(rs.level_msg[k], r.tricks.level_timer);
        if k == focus && step == LevelTimer::Started && !r.board.finished {
            let arg = match r.tricks.level {
                10 => 0x10,
                l if l < 5 => 4,
                _ => 8,
            };
            sp.level_line(&speaker(k), arg, now);
        }
        rs.level_msg[k] = step.progress();
    }
    // The trick object's calls (the focus's): a jump that landed Ubers, when
    // those before were under 4 and now come to 4–8
    // (`sound_trick_sequence_end`), and a named combination
    // (`sound_trick_piece_end`): the announcer, 1 and 8.
    for post in &you.tricks.posts {
        match *post {
            Post::Sound(TrickSound::Ubers { jump, before }) if before < 4 && (4..=8).contains(&(before + jump)) => sp.trick_line(&speaker(focus), 1, now),
            Post::Sound(TrickSound::NamedCombo) => sp.trick_line(&speaker(focus), 8, now),
            // A checkpoint taken (`trick_checkpoint` → `arcade_checkpoint_line`
            // with 1).
            Post::Sound(TrickSound::Checkpoint) => sp.checkpoint_line(&speaker(focus), 1, now),
            // `sound_rider_effect` kind 2: the announcer at multipliers 2,
            // 3, 5 and 10 (`arcade_effect_line`, 1, 2, 4, 8).
            Post::Sound(TrickSound::Effect { kind: 2, amount }) => {
                let arg = match amount as i32 {
                    2 => 1,
                    3 => 2,
                    5 => 4,
                    10 => 8,
                    _ => 0,
                };
                if arg != 0 {
                    sp.effect_line(&speaker(focus), arg, now);
                }
            }
            _ => {}
        }
    }

    // The world's boost pads (native 27: `rider_speed_boost` and
    // `rider_trick_boost`, `0x10E770`, `0x10E7D0`): the announcer's
    // `arcade_boost_line` with 1 and 2, for the focused rider.
    if let Some(before) = ride.prev.get(focus) {
        if you.board.boosts.speed_boost > before.boosts.speed_boost {
            sp.boost_line(&speaker(focus), 1, now);
        }
        if you.board.boosts.trick_boost > before.boosts.trick_boost {
            sp.boost_line(&speaker(focus), 2, now);
        }
    }

    // Go (`sound_go` `0x29C4D8`): in Quick Play the DJ's welcome and the
    // song's announcement (`dj_go_lines`), unless a category-0 entry plays
    // (a restart's marker).
    if ride.last.started {
        rs.go_tick = ride.race.tick;
    }
    if ride.last.started && !queue.playing(ssx3_audio::queue::cat::RESTART, 0) {
        sp.dj_go_lines(music.as_ref().map_or(-1, |m| m.sed_value()), now);
        if std::mem::take(&mut sp.stop_stream) {
            deck.stop();
            rs.heard.clear();
        }
    }

    // The music's DJ timers run out (`dj_timer_fired`, on the sound
    // driver's tick: the welcome said at once, the song's announcement
    // flagged).
    if let Some(m) = music.as_mut() {
        // The transport's departure (`music_game_event(20, 1)`): the stream
        // stopped for `pktrans`, or the DJ's welcome said at once
        // (`dj_line_20e5(0, 1)`, `speech_resolve_now`); `+0x6258` as the
        // music holds it.
        let (stop, welcome, hold) = m.take_dj_asks();
        sp.dj.hold = hold;
        // Its DJ flags (`0x212C` unflagged, the event named, the short
        // banter with the welcome), and the music zones' (13–17).
        let (zones, mountain) = m.take_dj_flags();
        if let Some((event, welcomed)) = mountain {
            sp.dj_to_mountain(event, welcomed);
        }
        for value in zones {
            sp.dj_zone(value);
        }
        if stop {
            deck.stop();
            rs.heard.clear();
        }
        if welcome {
            sp.dj_welcome_line(false, true, now);
            sp.resolve_now(now);
            if std::mem::take(&mut sp.stop_stream) {
                deck.stop();
                rs.heard.clear();
            }
        }
        // `music_request_new_song`'s marks (`+0x577C`, `+0x578C`), and an
        // event's end in free ride (`music_game_event(19, 1)`): the
        // welcome said at once (`dj_line_20e5(0, 1)`, `speech_resolve_now`)
        // and a banter flagged (`+0x574C`).
        let (end_welcome, marks_cleared) = m.take_dj_event_asks();
        if marks_cleared {
            sp.dj.text_message = false;
            sp.dj.bc_intro = false;
        }
        if end_welcome {
            sp.dj_welcome_line(false, true, now);
            sp.resolve_now(now);
            if std::mem::take(&mut sp.stop_stream) {
                deck.stop();
                rs.heard.clear();
            }
            sp.dj.banter = true;
        }
        // `music_session_start`'s DJ part (`0x286FD0`, after its music):
        // with no category-0 entry playing (a restart's marker), in the
        // rival challenges (types 4, 5) the welcome said at once in split
        // screen (`dj_line_20e5(0, 0)`, `speech_resolve_now`), else the
        // rival's line flagged (`+0x5788`: `rider_line_20d3`); the song's
        // announcement flagged with its SEDVALUE (`+0x5774`, `+0x5778`).
        if std::mem::take(&mut m.session_dj) && !queue.playing(ssx3_audio::queue::cat::RESTART, 0) {
            if (4..=5).contains(&setup.event_type) {
                if setup.setup_mode == 2 {
                    sp.dj_welcome_line(false, false, now);
                    sp.resolve_now(now);
                    if std::mem::take(&mut sp.stop_stream) {
                        deck.stop();
                        rs.heard.clear();
                    }
                } else {
                    sp.dj.rival_line = true;
                }
            }
            sp.dj.song = Some(m.sed_value());
        }
        // `gamestate_start_side_begin`'s marks (a World Circuit
        // back-country event never started): the next banter the first
        // (`+0x5790` = 0), back on the mountain (`+0x6254` = 1), the
        // intro's mark (`+0x578C` = 1).
        if std::mem::take(&mut m.back_country_marks) {
            sp.dj.banter_mark = 0;
            sp.dj.result.mountain = true;
            sp.dj.bc_intro = true;
        }
        // `music_mountain_event_end` acted: `+0x6254` cleared.
        if std::mem::take(&mut m.mountain_end) {
            sp.dj.result.mountain = false;
        }
        // `sound_mission_success`'s announcer: `arcade_level_line(1)` for
        // the sound's first rider.
        if std::mem::take(&mut m.mission_line) {
            sp.level_line(&speaker(0), 1, now);
        }
        let sed = m.sed_value();
        for (kind, value) in m.take_dj_timers() {
            sp.dj_timer(kind, value, sed, now);
            if std::mem::take(&mut sp.stop_stream) {
                deck.stop();
                rs.heard.clear();
            }
        }
    }

    // The audio frame, if one follows this tick.
    let frame_dt = frame.take(&mut rs.frame_seen);
    if frame_dt.is_some() {
        // `speech_tick` (in `audio_tick_systems`); the banter draws from
        // the sound object's generator.
        let state = deck.state();
        let segs = sp.tick(&state, now, |k| locals.contains(&k), &mut || clock.draw());
        if std::mem::take(&mut sp.stop_stream) {
            deck.stop();
            rs.heard.clear();
        }
        for seg in segs {
            // `voice_start(…, 3)`: with no record free the stream's voice
            // is stopped at once.
            let Some(record) = audio.claim_record() else { continue };
            let pcm = sp.dat(seg.bank).and_then(|d| line(d, seg.line));
            let (frames, rate) = pcm.as_ref().map_or((0, 22050), |p| (p.frames(), p.rate));
            deck.push(Queued { pcm: if rs.audible { pcm } else { None }, frames, rate, left: 0.0, right: 0.0, pitch: 1.0, speaker: seg.speaker, azimuth: None, _record: Some(record), id: 0 });
            rs.heard.push_back(Heard { spatial: Spatial::new(seg.falloff, seg.falloff), seg, azimuth: 0, sent_azimuth: None, view: None, begun: false });
        }
        // A segment coming up takes its category's scalar
        // (`speech_mix_scalar`): a DJ's ducks the rest (`mix_duck`).
        while rs.heard.len() > deck.heard.queue.len() {
            rs.heard.pop_front();
        }
        if let Some(h) = rs.heard.front_mut()
            && !std::mem::replace(&mut h.begun, true)
            && h.seg.category == cat::DJ
        {
            mixer.0.duck(speech::DUCK_TIME, speech::DUCK_LEVEL, 0);
            sp.log.push("a DJ segment comes up: the duck".into());
        }
        // `audio_tick`: the duck let go once the speech stream has sounded
        // and stopped; the fades and ramps.
        mixer.0.duck_tick(deck.state().queued);
        mixer.0.fade_tick();
        // `trick_level_max_tick` (`0x29B460`): the focused rider's trick
        // level come to 10 while racing: the announcer (`arcade_trick_line`,
        // 2). The first frame (a new focus) only notes the level.
        let level = you.tricks.level;
        if level == 10 && rs.last_level.is_some_and(|(f, l)| f == focus && l != 10) && racing {
            sp.trick_line(&speaker(focus), 2, now);
        }
        rs.last_level = Some((focus, level));
        // `takeoff_cue_retry` for each rider's flag while racing,
        // `takeoff_cue_clear` otherwise.
        for (k, (r, retry)) in racers.iter().zip(rs.takeoff_retry.iter_mut()).enumerate() {
            if !*retry {
                continue;
            }
            let p = &r.board.landing.predictor;
            if !racing {
                *retry = false;
            } else if matches!(p.status, 1 | 3) {
                *retry = false;
                sp.takeoff_line(&speaker(k), p.time, setup.event_kind, &deck.state(), now);
            }
        }
    }
    // The audio frame's 3D update (in the voice manager's frames): the
    // stream's segments on a rider placed against the chase camera, the
    // others flat (azimuth 0); each at its category's scalar (category 4 by
    // the speaker's character slot), its sides by the library's speaker
    // tables.
    if let Some(dt) = frame_dt.filter(|_| frame.voices()) {
        while rs.heard.len() > deck.heard.queue.len() {
            rs.heard.pop_front();
        }
        let speakers = ssx3_audio::snd::Speakers::stereo();
        for (h, q) in rs.heard.iter_mut().zip(deck.heard.queue.iter_mut()) {
            let gain = mixer.gain_for(h.seg.category, h.seg.speaker);
            let v = match h.seg.rider.and_then(|k| racers.get(k)) {
                Some(r) => {
                    // Its listener taken at its first 3D update (the voice's
                    // `+0x84`).
                    let view = *h.view.get_or_insert_with(|| listeners.for_rider(h.seg.rider.unwrap_or(usize::MAX), r.board.pos));
                    let listener = &listeners.views[view.min(listeners.views.len() - 1)];
                    let heard = h.spatial.update(listener.place(r.board.pos), 127, dt);
                    let az = audio::azimuth_int(heard.azimuth);
                    if ssx3_audio::snd::azimuth_moves(h.sent_azimuth, az) {
                        (h.sent_azimuth, h.azimuth) = (Some(az), az as u16);
                    }
                    q.pitch = heard.pitch.clamp(0, 0x3FFF) as f32 / 4096.0;
                    deck.model.pitch(q.id, q.pitch);
                    heard.volume as f32 / 127.0 * gain
                }
                None => gain,
            };
            (q.left, q.right) = (v * speakers.gain(1, h.azimuth), v * speakers.gain(0, h.azimuth));
            q.azimuth = h.seg.rider.and_then(|k| racers.get(k)).map(|_| h.azimuth);
        }
        // The last grunt, placed on its rider.
        if let Some(g) = rs.grunt.as_mut()
            && let Some(r) = racers.get(g.rider)
        {
            let view = *g.view.get_or_insert_with(|| listeners.for_rider(g.rider, r.board.pos));
            let listener = &listeners.views[view.min(listeners.views.len() - 1)];
            let heard = g.spatial.update(listener.place(r.board.pos), g.volume, dt);
            g.voice.hear(&heard, mixer.voice_for(cat::CHARACTER, g.character));
        }
    }
    // `voices_resume_all`'s (`audio_resume`'s or a NIS video's close),
    // after the frame (`0x2AC858`): the stream's pitch 0x1000, its level
    // left for the next 3D update; the distances forgotten (`0x2AD538`).
    if frame.voices_change() == Some(audio::PauseChange::Resume) {
        for q in deck.heard.queue.iter_mut().chain(deck.model.queue.iter_mut()) {
            q.pitch = 1.0;
        }
        for h in rs.heard.iter_mut() {
            h.spatial.forget();
        }
        if let Some(g) = rs.grunt.as_mut() {
            g.spatial.forget();
        }
    }
    if frame.change() == Some(audio::PauseChange::Resume) {
        // With `+0x5828` set (a song skipped from the pause menu,
        // `music_next_song`), the stream stopped (`speech_stop`) and the
        // DJ's flags cleared (`dj_flags_clear`).
        if frame.resume_stops_speech() {
            deck.stop();
            rs.heard.clear();
            sp.dj_flags_clear();
        }
    }
    if audio::log_on() {
        for l in sp.log.drain(..) {
            info!("speech: {l}");
        }
    } else {
        sp.log.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(frames: usize, rate: u32) -> Queued {
        Queued { pcm: None, frames, rate, left: 0.0, right: 0.0, pitch: 1.0, speaker: 0, azimuth: None, _record: None, id: 0 }
    }

    /// One service pass's block of the EE mix from the deck.
    fn block(d: &mut Deck) {
        let mut out = [[0.0; 2]; crate::audio::library::BLOCK];
        crate::audio::library::EeStream::mix(d, &mut out);
    }

    /// A line in another format waits for the next service pass after the
    /// one before it played out (`sstream_service`'s state 2). Each pass
    /// mixes a block of the EE's mix: 384 samples at 36 kHz. The time left
    /// is by the played count the library learns at each pass.
    #[test]
    fn a_format_change_waits_for_the_next_pass() {
        let mut d = Deck::default();
        d.queue.extend([seg(3600, 36_000), seg(100, 18_000)]);
        assert_eq!((d.queue.len(), d.pos, d.state().left_ms), (2, 0.0, 0.0));
        // The first block: 384 samples; the library knows none yet.
        block(&mut d);
        assert_eq!((d.pos, d.state().left_ms), (384.0, 100.0));
        // The next pass posts them, and the resampler's four ahead.
        block(&mut d);
        assert_eq!((d.pos, d.state().left_ms), (768.0, 89.0));
        // The first line ends in the tenth block, mid-pass, still the
        // current request; the 18 kHz line waits for the eleventh pass.
        for _ in 2..10 {
            block(&mut d);
        }
        assert_eq!((d.queue.len(), d.cur, d.pos), (2, 1, 0.0));
        assert!(d.state().playing);
        // The eleventh: the voice restarted in its format, the line's 200
        // samples (a step of 0.5) mixed, waiting for their post.
        block(&mut d);
        assert_eq!((d.queue.len(), d.cur, d.pos), (1, 1, 0.0));
    }

    /// Channel 0's answers follow the ticks, not the output: two machines
    /// pushing the same lines on the same ticks, one heard through an
    /// output that runs its passes 30% fast and the other with none, ask
    /// the same of their models on every tick; and the model is the deck
    /// as the library runs it without an output (its passes counted off
    /// the ticks).
    #[test]
    fn channel_0s_answers_follow_the_ticks_not_the_output() {
        let run = |output: Option<f64>| {
            let heard = Mutex::new(Deck::default());
            let (mut model, mut pushes, mut frames, mut out) = (Deck::default(), 0, 0, 0.0);
            let mut seen = Vec::new();
            for t in 0..900 {
                model_advance(&mut model, &mut frames);
                match output {
                    // The output's own passes, whenever its buffer asks.
                    Some(rate) => {
                        let before = out;
                        out += 800.0 * rate;
                        for _ in 0..((out / 512.0) as u64 - (before / 512.0) as u64) {
                            block(&mut heard.lock().expect("deck"));
                        }
                    }
                    // None: as the library without one, off the ticks.
                    None => {
                        for f in t * 800 + 1..=(t + 1) * 800 {
                            if crate::audio::passes_in(f).0 {
                                block(&mut heard.lock().expect("deck"));
                            }
                        }
                    }
                }
                let mut ch = Channel { heard: heard.lock().expect("deck"), model: &mut model, pushes: &mut pushes };
                match t {
                    10 | 11 => ch.push(seg(22_050, 22_050)),
                    200 => ch.push(seg(5_000, 16_000)),
                    400 => ch.stop(),
                    401 => ch.push(seg(30_000, 22_050)),
                    _ => {}
                }
                let heard_idle = ch.heard.state().idle();
                seen.push((ch.state(), heard_idle));
            }
            seen
        };
        let (fast, none) = (run(Some(1.3)), run(None));
        let model = |s: &[(StreamState, bool)]| s.iter().map(|(m, _)| (m.idle(), m.requests, m.left_ms)).collect::<Vec<_>>();
        assert_eq!(model(&fast), model(&none));
        assert!(fast.iter().any(|(m, h)| m.idle() != *h), "the fast output's deck ends its lines early");
        assert!(none.iter().all(|(m, h)| m.idle() == *h), "without an output the deck is the model");
        // Busy from the first push until the second line has less than
        // half a second left (2 s of lines from tick 10: about tick 100).
        let idle: Vec<bool> = none.iter().map(|(m, _)| m.idle()).collect();
        let free = (10..).find(|&t| idle[t]).expect("free again");
        assert!(idle[..10].iter().all(|&i| i) && free == 101, "{free}");
    }

    /// A line mixed to its end stays the current request until the pass
    /// that posts its last samples played.
    #[test]
    fn a_line_ends_with_its_post() {
        let mut d = Deck::default();
        d.queue.extend([seg(400, 36_000), seg(400, 36_000)]);
        block(&mut d);
        block(&mut d);
        // 768 samples mixed: the first line's 400 and 368 of the second's.
        assert_eq!((d.cur, d.pos, d.queue.len()), (1, 368.0, 2));
        // The pass before knew 388 of them.
        assert_eq!(d.state().left_ms, 0.0);
        // The next pass posts 772: the first line is over.
        block(&mut d);
        assert_eq!(d.queue.len(), 1);
    }
}
