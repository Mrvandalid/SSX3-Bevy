//! The world's sound triggers and the riders' impacts on instances
//! (`ssx3_audio::wtrig`; `docs/code/worldpainter.md`): each race tick,
//! after the race's step and its sounds, the impacts the contacts asked for,
//! the volumes holding your view (the camera's eye, the game's one view in
//! a race), the records' sounds started, followed or let go, the crowd's
//! voices blended, then every voice's 3D update against the chase camera
//! (`audio::Spatial`: the volumes' and the crowd's unattenuated, the
//! impacts' with the default 30 m falloff). The game runs the gather each
//! tick and the rest once a drawn frame; here all run with the race.

use std::collections::HashMap;
use std::path::PathBuf;

use bevy::prelude::*;
use ssx3_audio::wtrig::{Crowd, Entry, Manager, Player, Start, Triggers, V3};
use ssx3_formats::watrig::Infos;
use ssx3_formats::world::World;
use ssx3_formats::world::model::ObjectId;
use ssx3_ride::sim;

use crate::Args;
use crate::audio::{Audio, Gain, Listener, Mixer, Sounds, Spatial, Voice};
use crate::ride::Ride;

/// The world's sound-trigger entries and the infos (`watrig.adl`), from
/// the world's load.
#[derive(Resource)]
pub struct WorldTriggers {
    triggers: Triggers,
    infos: Option<Infos>,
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
        WorldTriggers { triggers: Triggers::new(entries), infos }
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
}

/// The game's queue entries for impacts (`sound_queue` with the instance
/// as the category and the part as the sub-index, a deadline 1000 frames
/// on): a part's impact doesn't start again while the last still plays.
struct Queued {
    instance: ObjectId,
    part: u8,
    voice: u32,
    deadline: u64,
}

#[derive(Resource, Default)]
pub struct WorldSounds {
    manager: Manager,
    /// The view's crowd instance (one: the race's one view).
    crowds: [Crowd; 1],
    voices: HashMap<u32, Playing>,
    next: u32,
    zone: Zone,
    queue: Vec<Queued>,
    frame: u64,
    /// The location whose banks 8 and 9 are loaded, and which are.
    banks_of: Option<u8>,
    banks: [bool; 2],
    /// The zone loop (`zone_sound_tick` `0x29CFB8`): the first rider's
    /// location last seen (`+0x5FC0`), the loop's on flag (`+0x5FC4`) and
    /// voice (`+0x5FC8`).
    zone_location: Option<u8>,
    zone_on: bool,
    zone_voice: Option<Voice>,
}

/// `zone_sound_tick`'s fades (`gp−0x459C`…`gp−0x4594`): the loop's stop and
/// banks 8 and 9's voices, 5.03 s.
const ZONE_FADE: f32 = 5.029984;

/// Sections below this (the events' own, 0–21: `0x22E0D0`'s index of the
/// location among the section records `0x441D68`) keep the zone loop.
const ZONE_SECTIONS: u8 = 22;

impl WorldSounds {
    /// `zone_loop_start` (`0x29D098`): with bank 9 loaded (`+0x6C74`), its
    /// slot 0 at the default volume, mix 5, no place; the loop on either way.
    fn zone_start(&mut self, audio: &mut Audio, mixer: &Mixer) {
        if self.banks[1] {
            self.zone_voice = audio.play(crate::audio::bank::LOCATION + 1, 0, mixer.voice(ssx3_audio::mix::cat::EFFECTS), 127, 0.0, 1.0);
        }
        self.zone_on = true;
    }

    /// `zone_loop_stop` (`0x29D3A0`): the loop's voice stopped over `fade`
    /// seconds, the loop off.
    fn zone_stop(&mut self, fade: f32) {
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
        self.voices.insert(*self.next, Playing { voice, bank, spatial, volume: s.volume, at, cat: s.cat, stopped: false });
        Some(*self.next)
    }

    fn playing(&self, voice: u32) -> bool {
        self.voices.get(&voice).is_some_and(|p| !p.stopped && p.voice.playing())
    }

    fn set_volume(&mut self, voice: u32, volume: i32) {
        if let Some(p) = self.voices.get_mut(&voice) {
            p.volume = volume;
        }
    }

    fn place(&mut self, voice: u32, at: V3) {
        if let Some(p) = self.voices.get_mut(&voice) {
            p.at = Some(Vec3::from(at));
        }
    }

    fn stop(&mut self, voice: u32) {
        if let Some(p) = self.voices.get_mut(&voice) {
            p.voice.stop();
            p.stopped = true;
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
        // The PA's rider line isn't ported (`docs/deviations.md`): taken as
        // said.
        true
    }

    fn focus_view(&self) -> usize {
        0
    }

    fn rand(&mut self) -> u32 {
        // No random info on the disc.
        0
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
fn load_location_banks(args: Res<Args>, ride: Option<Res<Ride>>, mut ws: ResMut<WorldSounds>, mut sounds: ResMut<Sounds>) {
    let Some(ride) = ride else { return };
    // Location 0 is the board's before its first ground (the game's −1).
    let Some(location) = ride.race.racers.first().map(|r| r.board.location).filter(|&l| l != 0) else { return };
    if ws.banks_of == Some(location) {
        return;
    }
    ws.banks_of = Some(location);
    for rid in 0..2u8 {
        let path = PathBuf::from(format!("{}.l{location:02}r{rid}.bnk", args.world));
        if !path.is_file() {
            continue;
        }
        let bank = crate::audio::bank::LOCATION + rid;
        if ws.banks[usize::from(rid)] {
            ws.zone_stop(0.0);
            for p in ws.voices.values_mut().filter(|p| p.bank == bank) {
                p.voice.stop();
                p.stopped = true;
            }
        }
        ws.banks[usize::from(rid)] = sounds.load_bank(bank, &path);
    }
}

/// Run after the race's sounds (`crate::ride_sound::tick`).
fn tick(ride: Option<Res<Ride>>, triggers: Option<Res<WorldTriggers>>, mut ws: ResMut<WorldSounds>, mut audio: Audio, mixer: Res<Mixer>, scripts: Option<Res<crate::world::WorldScripts>>) {
    let (Some(ride), Some(triggers)) = (ride, triggers) else { return };
    let Some(infos) = triggers.infos.as_ref() else { return };
    let Some(cam) = ride.camera.as_ref() else { return };
    let ws = &mut *ws;
    // The zone loop (`zone_sound_tick`, then `zone_loop_keep` later in the
    // audio frame): a new location for the first rider starts it in an
    // event's own section, else stops it and fades banks 8 and 9's voices.
    if let Some(location) = ride.race.racers.first().map(|r| r.board.location).filter(|&l| l != 0)
        && ws.zone_location != Some(location)
    {
        ws.zone_location = Some(location);
        if location < ZONE_SECTIONS {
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
    if ws.zone_on && !ws.zone_voice.as_ref().is_some_and(Voice::playing) {
        ws.zone_stop(0.0);
        ws.zone_start(&mut audio, &mixer);
    }
    let mut out = Out { audio: &mut audio, mixer: &mixer, voices: &mut ws.voices, next: &mut ws.next, zone: &mut ws.zone };
    // A race begun (the GameModule's enter, `wtrig_reset`).
    if ride.is_added() {
        ws.manager.reset(&mut ws.crowds, &mut out);
        ws.queue.clear();
    }
    ws.frame += 1;
    let eye = cam.view;
    // The impacts (`0x295DB0`): a rider within 100 m of the view's eye, the
    // part's last impact over, at the speed's volume, where it is.
    for (k, e) in &ride.last.steps {
        let Some(hit) = e.impact else { continue };
        let (instance, part) = (hit.source.instance, hit.source.part);
        if hit.at.distance_squared(eye) >= 10_000.0 * 10_000.0 {
            continue;
        }
        let frame = ws.frame;
        ws.queue.retain(|q| out.playing(q.voice) && frame <= q.deadline);
        if ws.queue.iter().any(|q| q.instance == instance && q.part == part) {
            continue;
        }
        let Some(id) = triggers.triggers.impact_info(instance, usize::from(part)) else { continue };
        let volume = ssx3_ride::sound::impact_volume(hit.speed);
        if crate::audio::log_on() {
            info!("impact: racer {k} on {instance:?} part {part}, info {id}");
        }
        if let Some(voice) = ws.manager.impact(&triggers.triggers, infos, instance, id, volume, hit.at.to_array(), 0, &mut out) {
            ws.queue.push(Queued { instance, part, voice, deadline: frame + 1000 });
        }
    }
    // The view's tick: the instances where the scripts have them now.
    let place = |id: ObjectId| -> Option<V3> { scripts.as_ref()?.scripts.runtimes.get(&id.0)?.instance_place(id.1).map(|p| p.to_array()) };
    ws.manager.update_view(&triggers.triggers, 0, eye.to_array(), place);
    ws.manager.frame(infos, &mut ws.crowds, &mut out);
    for c in &mut ws.crowds {
        c.update(&mut out);
    }
    // The 3D update.
    let listener = Listener::new(cam.view, cam.look);
    ws.voices.retain(|_, p| {
        if !p.voice.playing() {
            return false;
        }
        if let Some(at) = p.at {
            let h = p.spatial.update(listener.place(at), p.volume, sim::DT);
            p.voice.hear(&h, mixer.voice(p.cat));
        } else if !p.stopped {
            let gain = mixer.voice(p.cat);
            p.voice.send(gain.level(p.volume), 0.0);
        }
        true
    });
}

pub struct WorldSoundPlugin;

impl Plugin for WorldSoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WorldSounds>().add_systems(FixedUpdate, (load_location_banks, load_zone, tick).chain().after(crate::ride_sound::tick));
    }
}
