//! The world's sound triggers and the riders' impacts on instances
//! (`ssx3_audio::wtrig`; `docs/code/worldpainter.md`): each race tick,
//! after the race's step and its sounds, the impacts the contacts asked for,
//! the volumes holding each view drawn (its camera's eye; two in split
//! screen), the records' sounds started, followed or let go, each view's
//! crowd's cues (its player's landings, crashes and takeoffs:
//! `ssx3_audio::crowd`) and voices blended with its sequences, the voices'
//! bend, then every voice's 3D update against its view's camera
//! (`audio::Spatial`: the volumes' and
//! the crowd's unattenuated, the impacts' with the default 30 m falloff),
//! and the library's sequencer (`ssx3_audio::seq`) at 100 ticks a second
//! counted off the race's. The game runs the gather each tick and the rest
//! once a drawn frame: here the impacts, the view's gather and the crowd's
//! cues run with the race, the zone loop, the takeoff's retry, the records'
//! frame, the crowd's tick and the 3D update in the audio frame
//! (`audio::AudioFrame`, with its time).

use std::collections::HashMap;
use std::path::PathBuf;

use bevy::prelude::*;
use crate::mode::RaceApp;
use ssx3_audio::crowd::{self, Levels, SequenceStart};
use ssx3_audio::seq::{self, Sequencer};
use ssx3_audio::wtrig::{Crowd, Entry, Manager, Player, Start, Triggers, V3};
use ssx3_formats::watrig::Infos;
use ssx3_formats::world::World;
use ssx3_formats::world::model::ObjectId;
use ssx3_ride::camera::Mode;
use ssx3_ride::trick::{Post, TrickSound};

use crate::Args;
use crate::audio::{Audio, Gain, Listener, Mixer, Sounds, Spatial, Voice};
use crate::ride::Ride;

/// The world's sound-trigger entries and the infos (`watrig.adl`), from
/// the world's load, and the crowd's levels (`CROWD.INF` and its `.eam`
/// sequences, `crowd_create`).
#[derive(Resource)]
pub struct WorldTriggers {
    triggers: Triggers,
    infos: Option<Infos>,
    levels: Levels,
}

impl WorldTriggers {
    /// Every kept location's entries that name a loaded instance, the
    /// locations in order, and the infos from `DATA/CONFIG/WATRIG.ADL`.
    pub fn new(w: &World, args: &Args) -> Self {
        let places: HashMap<ObjectId, V3> = w.instances.iter().map(|(_, i)| (i.id, [i.matrix[3][0], i.matrix[3][1], i.matrix[3][2]])).collect();
        let mut blocks: Vec<_> = w.sound_triggers.iter().collect();
        blocks.sort_by_key(|(l, _)| *l);
        let entries = blocks
            .iter()
            .flat_map(|(_, t)| &t.entries)
            .filter_map(|e| {
                let instance = e.instance?;
                Some(Entry { instance, at: *places.get(&instance)?, impacts: e.impacts.clone(), volumes: e.volumes.clone() })
            })
            .collect();
        let path = crate::audio::extracted(args).join("DATA/CONFIG/WATRIG.ADL");
        let infos = std::fs::read(&path).ok().and_then(|d| ssx3_formats::watrig::parse(&d).ok());
        if infos.is_none() {
            info!("world sounds: no {} (silent)", path.display());
        }
        // The sequences by their paths (`|data\audio\Cheer10.eam`), from
        // `AUDIO.BIG`'s dump. The track's section isn't looked up (all are
        // empty on the disc).
        let audio = crate::audio::extracted(args).join("DATA/AUDIO/AUDIO.BIG");
        let levels = Levels::load(&crate::audio::config(args, "CROWD.INF"), None, |path| {
            let file = audio.join(path.rsplit('|').next()?.replace('\\', "/"));
            std::fs::read(&file).ok().and_then(|d| ssx3_formats::eam::parse(&d).ok())
        });
        WorldTriggers { triggers: Triggers::new(entries), infos, levels }
    }
}

/// Bank 3's ambience (`zone_bank_load`, the sound object's `+0x5838` and
/// the bank's state): a new name unloads the last and loads it; the load
/// lands the tick after it's asked for (the game's is asynchronous).
#[derive(Default)]
struct Zone {
    name: String,
    loading: bool,
    loaded: bool,
}

/// A world sound playing: its voice (none once it has ended), what it is,
/// its 3D state, the volume the records set (`+0x64`), its place (none: no
/// 3D) and its mix category; stopped ones fade out still placed.
struct Playing {
    voice: Voice,
    bank: u8,
    spatial: Spatial,
    volume: i32,
    at: Option<Vec3>,
    cat: usize,
    stopped: bool,
    /// The view whose camera hears it (the voice's `+0x84`).
    view: usize,
}

/// A sequence playing (the voice manager's kind 2): its handle on the
/// sequencer, its 3D state, volume, place and category, the level last
/// sent (`+0xB4`, −1 none: the hysteresis of `0x2ABC88`) and the azimuth
/// (`+0xB8`, `voice_set_azimuth`'s), and whether it's been stopped (its
/// fade runs; nothing more is sent).
struct SeqPlaying {
    handle: i32,
    spatial: Spatial,
    volume: i32,
    at: Vec3,
    cat: usize,
    sent: i32,
    sent_azimuth: Option<i32>,
    sent_pitch: i32,
    stopped: bool,
    /// The view whose camera hears it.
    view: usize,
    /// Its voice record (kind 2), held while it plays.
    _record: Voice,
}

/// The library's voices as the sequencer plays its notes on them.
struct NoteVoices<'a, 'w, 's> {
    audio: &'a mut Audio<'w, 's>,
    notes: &'a mut HashMap<u32, Voice>,
    next: &'a mut u32,
    master: u8,
}

impl seq::Notes for NoteVoices<'_, '_, '_> {
    fn play(&mut self, bank: u16, patch: i32, request: &seq::Request) -> Option<u32> {
        let slot = usize::try_from(patch).ok()?;
        let voice = self.audio.play_note(u8::try_from(bank).ok()?, slot, self.master, request)?;
        *self.next += 1;
        self.notes.insert(*self.next, voice);
        Some(*self.next)
    }
    fn playing(&self, voice: u32) -> bool {
        self.notes.get(&voice).is_some_and(Voice::playing)
    }
    fn release(&mut self, voice: u32) {
        if let Some(v) = self.notes.get(&voice) {
            v.release();
        }
    }
    fn kill(&mut self, voice: u32) {
        if let Some(v) = self.notes.get(&voice) {
            v.kill();
        }
    }
    fn set_level(&mut self, voice: u32, level: i32) {
        if let Some(v) = self.notes.get(&voice) {
            v.set_level(level);
        }
    }
    fn set_bend(&mut self, voice: u32, bend: i32) {
        if let Some(v) = self.notes.get(&voice) {
            v.set_bend(bend);
        }
    }
    fn set_azimuth(&mut self, voice: u32, azimuth: u16) {
        if let Some(v) = self.notes.get(&voice) {
            v.set_azimuth(azimuth);
        }
    }
    fn set_pitch(&mut self, voice: u32, pitch: u16) {
        if let Some(v) = self.notes.get(&voice) {
            v.set_pitch(f32::from(pitch) / 4096.0);
        }
    }
}

impl WorldSounds {
    /// `audio_race_sound_reset`'s part here: `takeoff_cue_clear` (`0x2945C8`,
    /// the players' retry flags) and `wtrig_reset_enabled` (`0x2B6628`).
    pub(crate) fn race_sound_reset(&mut self) {
        self.takeoff_retry = [false; 2];
        self.manager.reset_enabled();
    }
}

#[derive(Resource, Default)]
pub struct WorldSounds {
    manager: Manager,
    /// Each view's crowd instance (the crowd keeps one a view; the second
    /// acts only with two players).
    crowds: [Crowd; 2],
    voices: HashMap<u32, Playing>,
    next: u32,
    zone: Zone,
    /// The last audio frame taken.
    frame_seen: u64,
    /// The location whose banks 8 and 9 are loaded (each rid's noted,
    /// `+0x6C78` + 4r), and which are; the locations the stream had in at
    /// the last look.
    banks_of: [Option<u8>; 2],
    banks: [bool; 2],
    streamed: std::collections::HashSet<u8>,
    /// The zone loop (`zone_sound_tick` `0x29CFB8`): the first rider's
    /// location last seen (`+0x5FC0`), the loop's on flag (`+0x5FC4`) and
    /// voice (`+0x5FC8`).
    zone_location: Option<u8>,
    zone_on: bool,
    zone_voice: Option<Voice>,
    /// The library's sequencer, its notes' voices and the sequences the
    /// voice manager plays (kind 2), and the library's ticks it has run
    /// (`audio::SoundTimers`' clock, the timers' too).
    seq: Sequencer,
    notes: HashMap<u32, Voice>,
    sequences: HashMap<u32, SeqPlaying>,
    seq_ticks: u64,
    /// `takeoff_cue`'s retry for each player's takeoff while the landing
    /// predictor searches (`0x2945A8`, retried each audio frame while
    /// racing).
    takeoff_retry: [bool; 2],
}

/// `zone_sound_tick`'s fades (`gp−0x459C`…`gp−0x4594`): the loop's stop and
/// banks 8 and 9's voices, 5.03 s.
pub(crate) const ZONE_FADE: f32 = 5.029984;

/// Sections below this (the events' own, 0–21: `0x22E0D0`'s index of the
/// location among the section records `0x441D68`) keep the zone loop.
const ZONE_SECTIONS: u8 = 22;

impl WorldSounds {
    /// `zone_loop_start` (`0x29D098`): with bank 9 loaded (`+0x6C74`), its
    /// slot 0 at the default volume, mix 5, no place; the loop on either way.
    fn zone_start(&mut self, audio: &mut Audio, mixer: &Mixer) {
        if self.banks[1] {
            self.zone_voice = audio.play_unplaced(crate::audio::bank::LOCATION + 1, 0, mixer, ssx3_audio::mix::cat::EFFECTS, 0, 127, 1.0);
        }
        self.zone_on = true;
    }

    /// `zone_loop_stop` (`0x29D3A0`): the loop's voice stopped over `fade`
    /// seconds, the loop off.
    pub(crate) fn zone_stop(&mut self, fade: f32) {
        if self.zone_on {
            if let Some(v) = self.zone_voice.take() {
                v.stop_over(fade);
            }
            self.zone_on = false;
        }
    }
}

/// A positioned voice starts silent; its first 3D update (this tick's) sets it.
const SILENT: Gain = Gain { scalar: 0.0, master: 0 };

/// The sound object as the triggers see it.
struct Out<'a, 'w, 's> {
    audio: &'a mut Audio<'w, 's>,
    mixer: &'a Mixer,
    voices: &'a mut HashMap<u32, Playing>,
    next: &'a mut u32,
    zone: &'a mut Zone,
    seq: &'a mut Sequencer,
    notes: &'a mut HashMap<u32, Voice>,
    sequences: &'a mut HashMap<u32, SeqPlaying>,
    /// The anticipation's level for each view this frame (`0x290CF8`).
    anticipation: [usize; 2],
    /// The sound object's generator (`rand_clock`).
    clock: &'a mut ssx3_script::rand::Rand,
    /// The speech's half of the sound object and the race, for id 77's
    /// PA line.
    pa: Option<(&'a mut crate::speech::RaceSpeech, &'a Ride)>,
}

impl<'w, 's> Out<'_, 'w, 's> {
    /// The sequencer and the voices its notes play on.
    fn notes(&mut self) -> (&mut Sequencer, NoteVoices<'_, 'w, 's>) {
        let master = self.mixer.voice(0).master;
        (&mut *self.seq, NoteVoices { audio: &mut *self.audio, notes: &mut *self.notes, next: &mut *self.next, master })
    }
}

impl Player for Out<'_, '_, '_> {
    fn start(&mut self, s: Start) -> Option<u32> {
        let bank = u8::try_from(s.bank).ok()?;
        let at = s.at.map(Vec3::from);
        // `sound_start`: a placed request starts at 0, the 3D update sets
        // it; one without a place at its volume × its category's scalar.
        let voice = match at {
            Some(_) => self.audio.play(bank, s.slot as usize, SILENT, 0, 0.0, 1.0)?,
            None => self.audio.play(bank, s.slot as usize, self.mixer.voice(s.cat), s.volume.clamp(0, 127), 0.0, 1.0)?,
        };
        let spatial = if s.attenuate { Spatial::new(0.0, 0.0) } else { Spatial::unattenuated() };
        *self.next += 1;
        self.voices.insert(*self.next, Playing { voice, bank, spatial, volume: s.volume, at, cat: s.cat, stopped: false, view: s.view.min(1) });
        Some(*self.next)
    }

    fn playing(&self, voice: u32) -> bool {
        self.voices.get(&voice).is_some_and(|p| !p.stopped && p.voice.playing()) || self.sequences.get(&voice).is_some_and(|s| self.seq.playing(s.handle))
    }

    fn set_volume(&mut self, voice: u32, volume: i32) {
        if let Some(p) = self.voices.get_mut(&voice) {
            p.volume = volume;
        }
        if let Some(s) = self.sequences.get_mut(&voice) {
            s.volume = volume;
        }
    }

    fn place(&mut self, voice: u32, at: V3) {
        if let Some(p) = self.voices.get_mut(&voice) {
            p.at = Some(Vec3::from(at));
        }
        if let Some(s) = self.sequences.get_mut(&voice) {
            s.at = Vec3::from(at);
        }
    }

    fn stop(&mut self, voice: u32) {
        if let Some(p) = self.voices.get_mut(&voice) {
            p.voice.stop();
            p.stopped = true;
        }
        // A sequence's `voice_pause`: its level to −1 over 25 ticks
        // (`0x3B9A88`), then the sequencer stops it.
        if let Some(s) = self.sequences.get_mut(&voice)
            && !s.stopped
        {
            s.stopped = true;
            self.seq.fade(s.handle, ssx3_audio::snd::STOP_TICKS, -1);
        }
    }

    fn zone_bank(&mut self, name: &str) -> bool {
        let z = &mut *self.zone;
        if z.name != name {
            if z.loading {
                return false;
            }
            (z.name, z.loaded, z.loading) = (name.to_string(), false, true);
            return false;
        }
        z.loaded
    }

    fn pa_line(&mut self, _view: usize) -> bool {
        // `pa_rider_line(sound, 0, 1, view)`: the focused rider (the view
        // only picks it, and the port's focus is you).
        self.pa.as_mut().is_none_or(|(s, ride)| s.pa_trigger_line(ride))
    }

    fn focus_view(&self) -> usize {
        0
    }

    fn rand(&mut self) -> u32 {
        // `sound_rand` (`0x2ADC88`): `rand_clock`. No random info on the
        // disc, and one sequence a crowd list: the draw picks nothing, but
        // it's drawn.
        self.clock.draw()
    }

    fn start_sequence(&mut self, s: SequenceStart) -> Option<u32> {
        // `0x2A83E0`: on the bank when it's loaded, a placed request at
        // level 0 (the 3D update sets it), the template's pitch and tempo.
        let bank = u8::try_from(s.bank).ok()?;
        if !self.audio.has_bank(bank) {
            return None;
        }
        let handle = self.seq.play(s.seq, u16::from(bank), -1, 0, 0, 0x1000, 0x1000)?;
        // `voice_start(…, 2)`: with no record free the sequence stops at
        // once (`seq_stop`) and none is returned.
        let Some(record) = self.audio.claim_record() else {
            let (seq, mut notes) = self.notes();
            seq.stop(handle, &mut notes);
            return None;
        };
        if crate::audio::log_on() {
            info!("crowd: a sequence at {}, volume {}", Vec3::from(s.at), s.volume);
        }
        *self.next += 1;
        self.sequences.insert(*self.next, SeqPlaying { handle, spatial: Spatial::unattenuated(), volume: s.volume, at: Vec3::from(s.at), cat: s.cat, sent: -1, sent_azimuth: None, sent_pitch: ssx3_audio::snd::PITCH_UNSENT, stopped: false, view: s.view.min(1), _record: record });
        Some(*self.next)
    }

    fn set_pitch(&mut self, voice: u32, pitch: i32) {
        if let Some(p) = self.voices.get(&voice) {
            p.voice.send_pitch(pitch);
        }
        let send = self.sequences.get_mut(&voice).and_then(|s| {
            let pitch = ssx3_audio::snd::pitch_change(s.sent_pitch, pitch)?;
            s.sent_pitch = pitch;
            Some((s.handle, pitch))
        });
        if let Some((handle, pitch)) = send {
            let (seq, mut notes) = self.notes();
            seq.set_pitch(handle, pitch as u16, &mut notes);
        }
    }

    fn bend(&mut self, voice: u32, bend: i32) {
        if let Some(p) = self.voices.get(&voice) {
            p.voice.set_bend(bend);
        }
    }

    fn anticipation(&self, view: usize) -> usize {
        self.anticipation[view.min(1)]
    }
}

/// Loads the ambience bank asked for (before the tick that plays it).
fn load_zone(args: Res<Args>, mut ws: ResMut<WorldSounds>, mut sounds: ResMut<Sounds>) {
    let z = &mut ws.zone;
    if !z.loading {
        return;
    }
    let dir = crate::audio::extracted(&args).join("DATA/AUDIO/AUDIO.BIG/data/audio");
    let file = format!("{}.bnk", z.name).to_ascii_lowercase();
    let path = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase() == file)).unwrap_or_else(|| PathBuf::from(&file));
    if !sounds.load_bank(crate::audio::bank::ZONE, &path) {
        info!("world sounds: no ambience bank {}", path.display());
    }
    (z.loading, z.loaded) = (false, true);
}

/// The location's banks 8 and 9 (`0x2869D0`: its kind-20 blocks, rid r
/// into bank 8 + r, as `ssx3-extract audio` writes them beside the world:
/// `<world>.l<location>r<rid>.bnk`), for the first rider's location as it
/// changes; a location without them leaves the last ones. Replacing one
/// unloads the last (`0x286A40`: the zone loop and the bank's voices
/// stopped).
fn load_location_banks(args: Res<Args>, ride: Option<Res<Ride>>, stream: Option<Res<crate::stream::WorldStream>>, mut ws: ResMut<WorldSounds>, mut sounds: ResMut<Sounds>) {
    let Some(ride) = ride else { return };
    // With the stream: each location's banks as its base page (which
    // holds its kind-20 blocks) comes in, in the order the pages arrived
    // (`chunkresolve_block_loaded` `0x3AA9B8` → `0x2869D0`), each let go
    // as its location goes, while still that location's (`0x286A40`).
    if let Some(stream) = stream {
        let cache = &stream.streaming.cache;
        let locations = &cache.index().locations;
        let mut came: Vec<(u64, u8)> = Vec::new();
        for (l, loc) in locations.iter().enumerate() {
            let Ok(id) = u8::try_from(l) else { continue };
            let base = i16::try_from(loc.base_page).unwrap_or(-1);
            if cache.location_is_loaded(l) {
                if ws.streamed.insert(id) {
                    came.push((cache.arrived(base), id));
                }
            } else if cache.location_is_unloaded(l) && ws.streamed.remove(&id) {
                for rid in 0..2u8 {
                    if ws.banks_of[usize::from(rid)] == Some(id) {
                        ws.location_bank_go(rid);
                        sounds.unload_bank(crate::audio::bank::LOCATION + rid);
                        ws.banks_of[usize::from(rid)] = None;
                    }
                }
            }
        }
        came.sort_unstable();
        for (_, location) in came {
            ws.location_banks_load(&args, location, &mut sounds);
        }
        return;
    }
    // Without it (no stream index): the first rider's location's, as it
    // changes. Location 0 is the board's before its first ground (the
    // game's −1).
    let Some(location) = ride.race.racers.first().map(|r| r.board.location).filter(|&l| l != 0) else { return };
    if ws.streamed.contains(&location) {
        return;
    }
    ws.streamed = std::iter::once(location).collect();
    ws.location_banks_load(&args, location, &mut sounds);
}

impl WorldSounds {
    /// `0x2869D0`: a location's kind-20 banks, rid r into bank 8 + r, the
    /// location noted; one it hasn't leaves the last.
    fn location_banks_load(&mut self, args: &Args, location: u8, sounds: &mut Sounds) {
        for rid in 0..2u8 {
            let path = PathBuf::from(format!("{}.l{location:02}r{rid}.bnk", args.world));
            if !path.is_file() {
                continue;
            }
            if self.banks[usize::from(rid)] {
                self.location_bank_go(rid);
            }
            self.banks[usize::from(rid)] = sounds.load_bank(crate::audio::bank::LOCATION + rid, &path);
            self.banks_of[usize::from(rid)] = Some(location);
            if crate::audio::log_on() {
                info!("world sounds: bank {} is location {location}'s", crate::audio::bank::LOCATION + rid);
            }
        }
    }

    /// A location bank replaced or let go (`0x286A40`): the zone loop and
    /// the bank's voices stopped.
    fn location_bank_go(&mut self, rid: u8) {
        let bank = crate::audio::bank::LOCATION + rid;
        self.zone_stop(0.0);
        for p in self.voices.values_mut().filter(|p| p.bank == bank) {
            p.voice.stop();
            p.stopped = true;
        }
        self.banks[usize::from(rid)] = false;
    }
}

/// Run after the race's sounds (`crate::ride_sound::tick`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn tick(ride: Option<Res<Ride>>, triggers: Option<Res<WorldTriggers>>, mut ws: ResMut<WorldSounds>, mut audio: Audio, mixer: Res<Mixer>, mut scripts: Option<ResMut<crate::world::WorldScripts>>, frame: Res<crate::audio::AudioFrame>, timers: Res<crate::audio::SoundTimers>, mut clock: ResMut<crate::rand_clock::RandClock>, mut speech: Option<ResMut<crate::speech::RaceSpeech>>, mut queue: ResMut<crate::audio::CategoryQueue>) {
    let (Some(ride), Some(triggers)) = (ride, triggers) else { return };
    let Some(infos) = triggers.infos.as_ref() else { return };
    let Some(cam) = ride.camera.as_ref() else { return };
    // The views drawn and their cameras' eyes (`gamemodule_tick` step 6
    // gathers each view of the view list's count, `wtrig_update_view`).
    let views = crate::views::count(&ride);
    let eyes = [Some(cam.view), ride.second.as_ref().and_then(|s| s.camera.as_ref()).map(|c| c.view)];
    // The human players (the first racers), each its own view's crowd.
    let players = ride.race.racers.iter().take_while(|r| r.board.human).count().clamp(1, 2);
    let ws = &mut *ws;
    // The audio frame, if one follows this tick; the voices' part of it
    // (their callbacks and 3D update) only in the voice manager's frames.
    let frame_dt = frame.take(&mut ws.frame_seen);
    let voices_dt = frame_dt.filter(|_| frame.voices());
    // The pause and the resume on the sequences' records (kind 2): pitch 0
    // and level 0 to the sequencer, each past its hysteresis, then the
    // library's pause (`0x2AC7F0` → `0x3B9850`); the resume's pitch 0x1000
    // and the library's resume (`0x2AC858` → `0x3B9918`), every distance
    // forgotten (`0x2AD538`), and the world triggers' records all kept
    // (`wtrig_keep_all` `0x2B6790`). The library's pause (`seq_pause`)
    // holds the sequence (state 5) and stops its notes; the resume's pitch
    // comes before `seq_resume`, so the sequence, not yet playing, keeps
    // the pause's pitch 0 as the game's does.
    if let Some(change) = frame.change() {
        let master = mixer.voice(0).master;
        let mut notes = NoteVoices { audio: &mut audio, notes: &mut ws.notes, next: &mut ws.next, master };
        for s in ws.sequences.values_mut() {
            match change {
                crate::audio::PauseChange::Pause if !s.stopped => {
                    if let Some(pitch) = ssx3_audio::snd::pitch_change(s.sent_pitch, 0) {
                        s.sent_pitch = pitch;
                        ws.seq.set_pitch(s.handle, pitch as u16, &mut notes);
                    }
                    if ssx3_audio::snd::level_moves(s.sent, 0) {
                        s.sent = 0;
                        ws.seq.set_level(s.handle, 0, &mut notes);
                    }
                    ws.seq.pause(s.handle, &mut notes);
                }
                crate::audio::PauseChange::Pause => {}
                crate::audio::PauseChange::Resume => {
                    if let Some(pitch) = ssx3_audio::snd::pitch_change(s.sent_pitch, 0x1000) {
                        s.sent_pitch = pitch;
                        ws.seq.set_pitch(s.handle, pitch as u16, &mut notes);
                    }
                    ws.seq.resume(s.handle);
                    s.spatial.forget();
                }
            }
        }
        if change == crate::audio::PauseChange::Resume {
            ws.manager.keep_all();
            for p in ws.voices.values_mut() {
                p.spatial.forget();
            }
        }
    }
    // The zone loop (`zone_sound_tick`, then `zone_loop_keep` later in the
    // audio frame): a new location for the first rider starts it in an
    // event's own section, else stops it and fades banks 8 and 9's voices.
    if frame_dt.is_some()
        && let Some((location, section)) = ride.race.racers.first().map(|r| (r.board.location, r.board.section)).filter(|&(l, _)| l != 0)
        && ws.zone_location != Some(location)
    {
        ws.zone_location = Some(location);
        if section < ZONE_SECTIONS {
            ws.zone_start(&mut audio, &mixer);
        } else {
            ws.zone_stop(ZONE_FADE);
            for p in ws.voices.values_mut().filter(|p| p.bank == crate::audio::bank::LOCATION || p.bank == crate::audio::bank::LOCATION + 1) {
                p.voice.stop_over(ZONE_FADE);
                p.stopped = true;
            }
        }
    }
    // `zone_loop_keep` (`0x29D338`): the loop on and its voice ended (or
    // none), stopped and started again.
    if frame_dt.is_some() && ws.zone_on && !ws.zone_voice.as_ref().is_some_and(Voice::playing) {
        ws.zone_stop(0.0);
        ws.zone_start(&mut audio, &mixer);
    }
    // Each view's focused rider (your rider, and player 2's in view 1):
    // the anticipation's level (`0x290CF8`, the per-view `+0x6074` + 4 ×
    // view) from the trick object's points as `trick_tick` left them
    // (`0x290C80`).
    let level = |k: usize| {
        ride.race.racers.get(k).map_or(3, |r| {
            let p = &r.board.predictor;
            crowd::anticipation_level(r.board.physics_mode() == Mode::Air, matches!(p.status, 1 | 3), p.time, p.now, r.tricks.sequence_acc())
        })
    };
    let anticipation = [level(0), if players > 1 { level(1) } else { 3 }];
    let mut out = Out {
        audio: &mut audio,
        mixer: &mixer,
        voices: &mut ws.voices,
        next: &mut ws.next,
        zone: &mut ws.zone,
        seq: &mut ws.seq,
        notes: &mut ws.notes,
        sequences: &mut ws.sequences,
        anticipation,
        clock: &mut clock.0,
        pa: speech.as_deref_mut().map(|s| (s, &*ride)),
    };
    // A race begun (the GameModule's enter, `wtrig_reset`).
    if ride.is_added() {
        ws.manager.reset(&mut ws.crowds, &mut out);
        // The last race left (`audio_race_leave`: every voice stopped, the
        // sequences' too; `audio_race_unload`: the crowd cleared, `0x2A6C60`).
        let handles: Vec<i32> = out.sequences.drain().map(|(_, s)| s.handle).collect();
        let (seq, mut notes) = out.notes();
        for h in handles {
            seq.stop(h, &mut notes);
        }
        ws.crowds = Default::default();
        ws.takeoff_retry = [false; 2];
    }
    // The impacts (`0x295DB0`): the rider within 100 m of some view's eye
    // (`0x288868` on the rider's place), the part's last impact over, at
    // the speed's volume, where it is.
    let reach = crate::ride_sound::Listeners::of(&ride);
    for (k, e) in &ride.last.steps {
        let Some(hit) = e.impact else { continue };
        let (instance, part) = (hit.source.instance, hit.source.part);
        let Some(racer) = ride.race.racers.get(*k) else { continue };
        if !reach.as_ref().is_some_and(|l| l.within(racer.board.pos, 100.0)) {
            continue;
        }
        // Not while the part's last impact's entry plays (the category
        // queue: the instance as its category, the part as its
        // sub-index).
        let qcat = crate::audio::instance_category(instance);
        if queue.playing(qcat, i32::from(part)) {
            continue;
        }
        let Some(id) = triggers.triggers.impact_info(instance, usize::from(part)) else { continue };
        let volume = ssx3_ride::sound::impact_volume(hit.speed);
        if crate::audio::log_on() {
            info!("impact: racer {k} on {instance:?} part {part}, info {id}");
        }
        // Heard in the rider's view (`wtrig_play_info` `0x2B5C88`: the
        // voice's `+0x23C`, `sound_view_for_rider`). Queued for 1000 passes
        // (`+0x260` + 1000), the start's handle whatever it was.
        let view = reach.as_ref().map_or(0, |l| l.for_rider(*k, racer.board.pos));
        let voice = ws.manager.impact(&triggers.triggers, infos, instance, id, volume, hit.at.to_array(), view, &mut out);
        let v = voice.and_then(|v| out.voices.get(&v)).map(|p| p.voice.clone());
        queue.push(qcat, v.as_ref(), timers.table.count, 1000, i32::from(part));
    }
    // Each view's tick: the instances where the scripts have them now.
    let place = |id: ObjectId| -> Option<V3> { scripts.as_ref()?.scripts.runtimes.get(&id.0)?.instance_place(id.1).map(|p| p.to_array()) };
    for (v, eye) in eyes.iter().enumerate().take(views) {
        if let Some(eye) = eye {
            ws.manager.update_view(&triggers.triggers, v, eye.to_array(), place);
        }
    }
    // The crowd's cues from your rider, as the step raised them (before the
    // records' frame, which the game runs in its draw): a clean
    // landing's meter gain (`sound_landing`: a cheer, or ≤ 0 the
    // anticipation's end), a crash's severity (`crowd_crash_reaction`: a
    // fall, or the end), up from a crash on the snow (the landing's sound
    // with 0: the end), a takeoff with more than 2 s of air predicted
    // (`takeoff_cue`: the anticipation asked for; while the predictor
    // searches, again each frame while racing).
    let levels = &triggers.levels;
    let racing = !ride.race.counting && ride.race.clock >= 0.0;
    // Each player's cues to its own view's crowd (`sound_view_for_rider`:
    // a local human's own view).
    for k in 0..players {
        let Some(you) = ride.race.racers.get(k) else { continue };
        let crowd = &mut ws.crowds[k];
        for post in &you.tricks.posts {
            match post {
                Post::Sound(TrickSound::Landed(gain)) => match crowd::cue_level(*gain) {
                    Some(level) => crowd.cheer(level, levels, &mut out),
                    None => crowd.anticipate_end(&mut out),
                },
                Post::Sound(TrickSound::Crashed(severity)) => match crowd::cue_level(severity.abs()) {
                    Some(level) => crowd.fall(level, levels, &mut out),
                    None => crowd.anticipate_end(&mut out),
                },
                _ => {}
            }
        }
        let p = &you.board.predictor;
        let answered = matches!(p.status, 1 | 3);
        let j = k;
        for &(k, e) in &ride.last.steps {
            let Some(before) = ride.prev.get(k).filter(|_| k == j) else { continue };
            if e.got_up.is_some() && !e.respawn {
                crowd.anticipate_end(&mut out);
            }
            if matches!(before.physics_mode(), Mode::Ground | Mode::Rail) && you.board.physics_mode() == Mode::Air {
                if answered {
                    if p.time > 2.0 {
                        crowd.anticipate();
                    }
                } else {
                    ws.takeoff_retry[j] = true;
                }
            }
        }
        // `takeoff_cue_retry` in the audio frame while racing,
        // `takeoff_cue_clear` otherwise.
        if frame_dt.is_some() && ws.takeoff_retry[k] && !racing {
            ws.takeoff_retry[k] = false;
        } else if frame_dt.is_some() && ws.takeoff_retry[k] && answered {
            ws.takeoff_retry[k] = false;
            if p.time > 2.0 {
                crowd.anticipate();
            }
        }
        // `audio_rider_finish` (`0x286BC8`), after the rider's ordinary
        // cues: a level-2 cheer only for the view's focused rider.
        if ride.last.finished.contains(&k) {
            crowd.cheer(2, levels, &mut out);
        }
    }
    // The audio frame's records (`wtrig_instances_update`, nothing while
    // the sound object is paused, `+0x5FB0`) and crowd (`crowd_tick`).
    if frame_dt.is_some() {
        if !frame.voices_held() {
            ws.manager.frame(infos, &mut ws.crowds, &mut out);
        }
        for c in &mut ws.crowds[..players] {
            c.update(levels, &mut out);
            // The voices' callback before their 3D update: the cheer's bend.
            if let Some(dt) = voices_dt {
                c.bend_voices(dt, levels, &mut out);
            }
        }
    }
    // The crowds' camera flashes come by the crowd's state (the first
    // instance's, `sound_emitter_state`).
    if let Some(scripts) = scripts.as_mut() {
        let state = ws.crowds[0].emitter_state();
        for rt in scripts.scripts.runtimes.values_mut() {
            rt.crowds.level = state;
        }
    }
    // The audio frame's 3D update.
    // Each voice heard by its view's camera.
    let mut listeners = vec![Listener::new(cam.view, cam.look)];
    if let Some(c) = ride.second.as_ref().and_then(|s| s.camera.as_ref()) {
        listeners.push(Listener::new(c.view, c.look));
    }
    let listener_of = |v: usize| &listeners[v.min(listeners.len() - 1)];
    if let Some(dt) = voices_dt {
        // The voices without a position (the zone loop, the thunder, the
        // cue lists' and the one-shots'): the volume × the category's scalar.
        audio.send_unplaced(&mixer);
        ws.voices.retain(|_, p| {
            if !p.voice.playing() {
                return false;
            }
            if let Some(at) = p.at {
                let h = p.spatial.update(listener_of(p.view).place(at), p.volume, dt);
                p.voice.hear(&h, mixer.voice(p.cat));
            } else if !p.stopped {
                let gain = mixer.voice(p.cat);
                p.voice.send(gain.level(p.volume), 0.0);
            }
            true
        });
    }
    // The sequences' (kind 2): the level through the hysteresis to the
    // sequencer (`0x2ABC88` → `0x3B9998`), the azimuth (`0x3B9770`) and the
    // doppler's pitch (`0x3B96B8`), each reaching its notes, in the audio
    // frame. Then the sequencer's ticks this race tick owes (100 a second).
    let master = mixer.voice(0).master;
    let mut notes = NoteVoices { audio: &mut audio, notes: &mut ws.notes, next: &mut ws.next, master };
    let seq = &mut ws.seq;
    if let Some(dt) = voices_dt {
        ws.sequences.retain(|_, s| {
            if !seq.playing(s.handle) {
                return false;
            }
            let h = s.spatial.update(listener_of(s.view).place(s.at), s.volume, dt);
            if !s.stopped {
                let level = mixer.voice(s.cat).level(h.volume);
                if ssx3_audio::snd::level_moves(s.sent, level) {
                    s.sent = level;
                    seq.set_level(s.handle, level, &mut notes);
                }
                let az = crate::audio::azimuth_int(h.azimuth);
                if ssx3_audio::snd::azimuth_moves(s.sent_azimuth, az) {
                    s.sent_azimuth = Some(az);
                    seq.set_azimuth(s.handle, az as u16, &mut notes);
                }
                if let Some(pitch) = ssx3_audio::snd::pitch_change(s.sent_pitch, h.pitch) {
                    s.sent_pitch = pitch;
                    seq.set_pitch(s.handle, pitch as u16, &mut notes);
                }
            }
            true
        });
    }
    // The library's ticks this game tick ran (its tick list: the
    // sequencer's tick, as the timers').
    let due = timers.clock.ticks;
    while ws.seq_ticks < due {
        ws.seq_ticks += 1;
        ws.seq.tick(&mut notes);
    }
    notes.notes.retain(|_, v| v.playing());
}

pub struct WorldSoundPlugin;

impl Plugin for WorldSoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<WorldSounds>().add_systems(FixedUpdate, (load_location_banks, load_zone, tick).chain().after(crate::ride_sound::tick));
    }
}
