//! The race's cinematics in the game (`ssx3_race::nis`; `docs/code/nis.md`):
//! the script engine with its files (`DATA/SCRIPTS/SCDAT.BIG`: the scripts'
//! counters, the event's choice table and the scripts it names) and the
//! places the event's NIS table marks; the race's flow calls on it
//! ([`Calls`], `ssx3_hud::flow::Cinematics`) and `crate::ui::hud`'s tick runs
//! it after the state step, unless the game-state word holds it.

use std::path::Path;

use bevy::prelude::*;
use ssx3_formats::nis as files;
use ssx3_formats::world::World;
use ssx3_rider::collide::CollisionWorld;
use ssx3_race::nis::{Library, Nis, WorldPlaces, mark_frame};
use ssx3_rider::rand::Rand;

/// The engine, what it has loaded, and what it reads of the race.
#[derive(Default)]
pub struct Cine {
    pub nis: Nis,
    pub lib: Library,
    /// `nis_cast_masks` (`0x27BAE0`), roles 3–20: the players (3–4), the AI
    /// riders (5–9), the others (10–14) and every rider (15–20), each its
    /// character's bit (`0x481520`).
    pub roles: [u32; 21],
    /// The race event's marks (its location's NIS table) as places, and
    /// their instances' rotation rows.
    pub marks: Vec<Option<(Vec3, f32, f32)>>,
    pub rows: Vec<Option<[Vec3; 3]>>,
    /// Section 43's marks (`TRANSP`'s table: the transports' own).
    pub transp: Vec<Option<(Vec3, f32, f32)>>,
    /// Every location's table, as `marks` and `rows`, for the event the
    /// race streams to.
    pub tables: std::collections::HashMap<u8, Marks>,
    /// The set-up's mode (`0x535611`: 0 World Circuit, 1 Quick Play).
    pub mode: usize,
    /// The engine's cuts as the camera last took them.
    pub cuts_seen: u32,
    /// Each script's anim bank (`anm<index>.afl`, `scriptanim_bank_add`
    /// `0x275228`), by its `scmaster.dat` index.
    pub banks: std::collections::HashMap<usize, Vec<u8>>,
    /// The racers the cinematic drives (`Rider+0xAC4`), by racer.
    pub acting: Vec<Option<Acting>>,
    /// The video player's calls since [`movie_tick`] last took them.
    pub movie_calls: Vec<ssx3_race::nis::MovieCall>,
    /// Each script's sound bank (its BIG's `snd…bnk`), the library's bank
    /// the port gives it, by its `scmaster.dat` index.
    pub sound_banks: std::collections::HashMap<usize, u8>,
    /// The sound banks to load into the library ([`load_sound_banks`]).
    pub bank_loads: Vec<(u8, std::path::PathBuf)>,
    /// The scripts registered from the event's BIG (data slot 1).
    event_scripts: Vec<usize>,
    /// The cue list's voices (`+0xBC`), as the library started them.
    pub cue_voices: [Option<crate::audio::Voice>; 4],
}

/// The library's banks the scripts' sound banks take (the game's ten
/// records, `scriptsound_banks_new` `0x283178`, banks 0x11 + k, the first
/// free as each loads): `scdat_main.big`'s and the event's, loaded first,
/// the first two; a script's own BIG's, the port's 0x13 + its index (the
/// port loads them at the race's load, the game as each is wanted).
pub const SOUND_BANK_MAIN: u8 = 0x11;
pub const SOUND_BANK_EVENT: u8 = 0x12;
pub const SOUND_BANK_OWN: u8 = 0x13;

/// The scripts' sound banks the race's cinematics asked for, loaded into
/// the library (before the race's tick that may play them); and the
/// engine's poll of its loads (`scriptengine_poll_loads` `0x278640`, step
/// 2 of `gamemodule_tick`, before the state step): the scripts' own BIGs
/// asked for before it are in.
pub fn load_sound_banks(ride: Option<ResMut<crate::ride::Ride>>, mut sounds: ResMut<crate::audio::Sounds>) {
    let Some(mut ride) = ride else { return };
    ride.cine.nis.poll_loads();
    for (bank, path) in std::mem::take(&mut ride.cine.bank_loads) {
        if !sounds.load_bank(bank, &path) {
            info!("cinematics: no sound bank {}", path.display());
        }
    }
}

/// A racer as a cinematic's actor (`Rider+0xAC4` set by
/// `rider_reset_for_run`, `0x123640`, as its object begins; cleared by
/// `rider_object_restart`, `0x123B48`, as it ends): placed and turned by
/// its object's frame and curves and posed by the script's clip
/// (`rider_actor_step`, `0x124788`), its own anim time and pose not run.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Acting {
    pub script: usize,
    pub object: usize,
    /// The object's frame and angles (`Rider+0x700`, `+0x740`;
    /// `rider_actor_place` `0x27F720`), as it began.
    pub frame: ssx3_race::nis::Frame,
    pub angles: [f32; 3],
    /// Its root (`+0x110`) and frame (`+0x120`), game axes.
    pub pos: Vec3,
    pub rot: Quat,
    /// What its anim controller plays (layer 2): anim 5 from its begin
    /// (`rider_reset_for_run`), a clip of the script's as its key begins
    /// (`rider_actor_step` with flag 1), anim 5 again once none is live
    /// (flag 2); its weight and the seconds its fade in has left; and the
    /// motions fading out under it, newest first (each its weight and the
    /// seconds left): the controller's fade records (`anim_start_clip`,
    /// `anim_fade_step` `0x313528`), as `ssx3_rider::anim::Clips` keeps a
    /// racer's.
    pub play: Play,
    pub weight: f32,
    pub fade_in: f32,
    pub fading: Vec<(Play, f32, f32)>,
    /// The clip key begun last (its start frame and value).
    key: Option<(u16, u32)>,
    /// The actor's bytes `+0x04`–`+0x07` (`ssx3_formats::nis::ActorExt`).
    pub flags: [u8; 4],
    /// What the riders' tick keeps of it ([`actors_tick`]), from its first
    /// tick.
    pub interface: Option<ssx3_race::nis::Interface>,
    /// The puff its probe asked for this tick (`rider_spray_puff`), which
    /// the spray takes before its step (`crate::fx::spray`).
    pub puff: Option<ssx3_rider::board::PuffAsk>,
    /// Its hips as the last actor step posed them (game space, cm): what
    /// the light picking reaches from (`rider_pick_lights`).
    #[serde(default)]
    pub hips: Option<Vec3>,
    /// The PDA's slot (11, `board_PDA_NIS`) shown at the highest level of
    /// detail: `rider_actor_step` (`0x124788`, after the pose) shows it
    /// when its clip's marker 0 was passed this step (`model_part_show(…,
    /// 0xB, 0)`), else hides it on marker 1; begun hidden (`rider_setup`'s
    /// state 6) and hidden again when the actor's object ends
    /// (`rider_object_restart`).
    pub pda: bool,
}

/// A motion an actor's controller plays: anim 5 (riding, the lean blend
/// `ssx3_rider::anim::clips::RIDE` of the rider's own bank, at the
/// cleared lean: its clip 35) at its time (s), or a clip of the script's
/// bank (anim 0x1B0, `anim_play_key` with the key `actor_clip_key`
/// `0x280248` gives: looping) at its time (s) and rate.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Play {
    Ride(f32),
    Clip { clip: usize, time: f32, rate: f32 },
}

impl Play {
    /// A tick of the controller (`rider_anim_tick` in `rider_actor_step`:
    /// 1/60 s at the instance's rate).
    fn advance(&mut self) {
        match self {
            Play::Ride(t) => *t += TICK,
            Play::Clip { time, rate, .. } => *time += *rate * TICK,
        }
    }
}

/// A tick (s).
const TICK: f32 = 1.0 / 60.0;

impl Acting {
    /// `next` started on the controller's layer 2 (`anim_play_key`,
    /// `anim_play_id` → `anim_start_clip`): with no blend at once, the
    /// layer cleared; else faded in from 0 over `blend` s while what plays
    /// fades out over it (those fading already over the shorter of what
    /// they have left and that), and a motion fading out that is the same
    /// (the same anim and clip: the oldest found) comes back in its place,
    /// its time and weight kept, faded in over the blend × what it lacks.
    /// A key's clip then takes the key's time (`0x313A18`).
    fn switch(&mut self, next: Play, blend: f32) {
        if blend <= 0.0 {
            self.fading.clear();
            (self.play, self.weight, self.fade_in) = (next, 1.0, 0.0);
            return;
        }
        for f in &mut self.fading {
            f.2 = f.2.min(blend);
        }
        self.fading.insert(0, (self.play, self.weight, blend));
        let same = |p: &Play| match (p, &next) {
            (Play::Ride(_), Play::Ride(_)) => true,
            (Play::Clip { clip: a, .. }, Play::Clip { clip: b, .. }) => a == b,
            _ => false,
        };
        match self.fading.iter().rposition(|f| same(&f.0)) {
            Some(k) => {
                let (old, w, _) = self.fading.remove(k);
                let play = match (old, next) {
                    (Play::Clip { .. }, Play::Clip { clip, time, rate }) => Play::Clip { clip, time, rate },
                    (old, _) => old,
                };
                (self.play, self.weight, self.fade_in) = (play, w, if w < 1.0 { blend * (1.0 - w) } else { 0.0 });
            }
            None => (self.play, self.weight, self.fade_in) = (next, 0.0, blend),
        }
        self.fading.truncate(ssx3_rider::anim::MAX_FADING);
    }

    /// The layer's motions and their weights, newest first.
    pub fn layer(&self) -> impl Iterator<Item = (f32, Play)> + '_ {
        std::iter::once((self.weight, self.play)).chain(self.fading.iter().map(|&(p, w, _)| (w, p)))
    }

    /// The step's anim side (`rider_actor_step` `0x124788`): with flag 1
    /// (a live clip key begun at t, the newest) its clip started as anim
    /// 0x1B0 at its key's time and rate, blended in over its `word`
    /// frames; with flag 2 and no live clip, anim 5 with its record's
    /// blend (`anim_play_id(−1, …, 5, 0)`: 0.23 s); then the anim time
    /// (`rider_anim_tick`, a tick; a clip begun now is already at its
    /// key's time as the track runs it).
    fn anim_step(&mut self, clip: Option<(&ssx3_race::nis::ActorClip, Option<usize>)>) {
        let mut begun = false;
        match clip {
            Some((c, index)) => {
                let newer = self.key.is_none_or(|(start, value)| (start, value) != (c.start, c.value) && start <= c.start);
                if newer {
                    self.key = Some((c.start, c.value));
                    if let Some(clip) = index {
                        self.switch(Play::Clip { clip, time: c.time / 60.0, rate: c.rate }, c.word as f32 * TICK);
                        begun = true;
                    }
                }
            }
            None => {
                if self.key.take().is_some() {
                    self.switch(Play::Ride(0.0), ssx3_rider::anim::clips::RIDE.1);
                }
            }
        }
        if !begun {
            self.play.advance();
        }
        for f in &mut self.fading {
            f.0.advance();
        }
        // The weights (`anim_fade_step`, a tick at rate 1).
        ssx3_rider::anim::fade_step(&mut self.weight, &mut self.fade_in, 1.0, TICK);
        self.fading.retain_mut(|f| !ssx3_rider::anim::fade_step(&mut f.1, &mut f.2, 0.0, TICK));
    }

    /// The root and frame from the object's six curves (place in its frame,
    /// roll, pitch and yaw in degrees): at the start (`0x123640`) the place
    /// through the frame and the turn `euler_to_quat` (`0x1241C0`) of the
    /// pitch and roll, times the yaw less a quarter turn about Z (the
    /// rider's frame has its forward along its Y); each step (`0x124788`)
    /// moved by the curves' change through the frame and turned by their
    /// change (none of the race intros' curves change).
    fn place(&mut self, v: &[f32; 6]) {
        self.pos = self.frame.point(Vec3::new(v[0], v[1], v[2]));
        let [roll, pitch, yaw] = [v[3] * DEG + self.angles[0], v[4] * DEG + self.angles[1], v[5] * DEG + self.angles[2]];
        self.rot = Quat::from_rotation_z(yaw - std::f32::consts::FRAC_PI_2) * Quat::from_rotation_y(pitch) * Quat::from_rotation_x(roll);
    }

    /// The rider's forward (`+0x1B0`), side and up in its frame.
    pub fn axes(&self) -> (Vec3, Vec3, Vec3) {
        (self.rot * Vec3::Y, self.rot * Vec3::X, self.rot * Vec3::Z)
    }
}

use ssx3_race::nis::DEG;

/// The `value`-th non-empty clip (a name hash) of a script's bank: the
/// bank's clip list (`scriptanim_bank_add`, `0x275228`; `0x280248`).
fn bank_clip(bank: &afl::Bank, value: u32) -> Option<usize> {
    bank.clips.iter().enumerate().filter(|(_, c)| c.hash != 0).nth(value as usize).map(|(k, _)| k)
}

use ssx3_formats::rider::afl;

/// The PDA's slot after an actor's step (`now` its layer-2 play, `was` the
/// step before's when the same instance went on), as `rider_actor_step`
/// (`0x124788`) leaves it: the markers its instance passed this step
/// (`+0xB0` and `+0xB8`, `0x1446A0`, `0x1446B8`): marker 0 shows the slot,
/// else marker 1 hides it. A clip just begun passes the markers at its
/// start time (`+0xC4`, as `anim_play_key` puts it there); one going on,
/// those between its times (looping, `anim_markers_between`).
fn pda_after(bank: &afl::Bank, now: Play, was: Option<Play>, shown: bool) -> bool {
    let Play::Clip { clip, time, rate } = now else { return shown };
    let length = ssx3_rider::anim::clip_length(bank, clip);
    let wrap = |t: f32| if length > 0.0 { t.rem_euclid(length) } else { t };
    let passed: Vec<usize> = match was {
        Some(Play::Clip { clip: c, time: from, .. }) if c == clip => ssx3_rider::anim::passed_markers(bank, clip, Some(wrap(from)), wrap(time), true, rate, length),
        _ => bank.markers(clip).iter().enumerate().filter(|(_, m)| ssx3_rider::anim::marker_time(m.frame) == wrap(time)).map(|(k, _)| k).collect(),
    };
    if passed.contains(&0) {
        true
    } else if passed.contains(&1) {
        false
    } else {
        shown
    }
}

/// The racer an actor binds (`rider_actor_binds`, `0x280180`): the rider
/// cast in its role (`0x279C40`, `ssx3_race::nis::cast_racer`: 3–4 the
/// players, 5–9 the AI riders then the actors, 10–14 the actors then the
/// AI riders, 15–20 every rider, 0–2 the playing entry's cast; role 0 any,
/// the first registered), if the object is made
/// for its character.
fn cast(nis: &Nis, role: u8, characters: u16, racers: &[usize]) -> Option<usize> {
    let k = if role == 0 { 0 } else { nis.cast(usize::from(role) - 1)? };
    let c = *racers.get(k)?;
    (characters == 0 || u32::from(characters) & (1 << c) != 0).then_some(k)
}

/// The cinematic's riders after the engine's step (each object's begin and
/// tick, `0x2737D0`, `0x274110`): an actor's racer begins acting as its
/// object begins (`rider_reset_for_run`: placed by its frame, anim 5), takes
/// a clip begun this frame from its time (`0x124788` with flag 1: at
/// `time / 60` s, the rate its own), is placed by its curves; one whose
/// object ended stops (`rider_object_restart`: back to its grid slot in the gate as
/// `rider_restart` leaves it, which in the port it never left).
pub fn actors_step(cine: &mut Cine, characters: &[usize], places: &dyn ssx3_race::nis::Places) {
    let actors = cine.nis.actors();
    cine.acting.resize(characters.len(), None);
    let mut bound = vec![false; characters.len()];
    for a in &actors {
        let Some(k) = cast(&cine.nis, a.ext.role, a.ext.characters, characters) else { continue };
        if bound[k] {
            continue;
        }
        bound[k] = true;
        let fresh = cine.acting[k].as_ref().is_none_or(|x| (x.script, x.object) != (a.script, a.object));
        if fresh {
            let (frame, angles) = ssx3_race::nis::object_frame(a.ext.offset, a.ext.turn, a.ext.reference, a.own, places);
            // The begin's controller reset and anim 5 (`rider_reset_for_run`).
            cine.acting[k] = Some(Acting { script: a.script, object: a.object, frame, angles, pos: Vec3::ZERO, rot: Quat::IDENTITY, play: Play::Ride(0.0), weight: 1.0, fade_in: 0.0, fading: Vec::new(), key: None, flags: a.ext.flags, interface: None, puff: None, hips: None, pda: false });
        }
        let bank = cine.banks.get(&a.script).and_then(|d| afl::parse(d).ok());
        let Some(x) = cine.acting[k].as_mut() else { continue };
        let (was, key) = (x.play, x.key);
        x.anim_step(a.clip.as_ref().map(|c| (c, bank.as_ref().and_then(|b| bank_clip(b, c.value)))));
        if let Some(bank) = &bank {
            // The same instance went on unless a clip began this step.
            let went_on = (x.key == key).then_some(was);
            x.pda = pda_after(bank, x.play, went_on, x.pda);
        }
        x.place(&a.values);
    }
    for (k, b) in bound.iter().enumerate() {
        if !b {
            cine.acting[k] = None;
        }
    }
}

impl Cine {
    /// The engine at the race's load: `scmaster.dat`'s counters, the event
    /// `code`'s files ([`Self::load_event_files`]), every location's NIS
    /// table's marks (`location`'s the race's, `transp`'s section 43's);
    /// `characters` the riders' (you first).
    pub fn load(extracted: &Path, code: Option<&str>, w: &World, location: u8, transp: Option<u8>, (characters, cast): (&[usize], ssx3_race::nis::Cast), mode: usize) -> Cine {
        let dir = extracted.join("DATA/SCRIPTS/SCDAT.BIG/data/scripts");
        let mut lib = Library::default();
        if let Ok(m) = ssx3_formats::data::read(dir.join("scmaster.dat")).map_err(|e| e.to_string()).and_then(|d| files::parse_master(&d).map_err(|e| e.to_string())) {
            lib.counts = m.iter().map(|e| e.count).collect();
            lib.scripts = vec![None; m.len()];
        }
        let tables: std::collections::HashMap<u8, Marks> = w.nis_tables.iter().map(|(l, t)| (*l, table_marks(w, t))).collect();
        let (marks, rows) = tables.get(&location).cloned().unwrap_or_default();
        let transp = transp.and_then(|l| tables.get(&l)).map(|t| t.0.clone()).unwrap_or_default();
        let mut cine = Cine { nis: Nis::default(), lib, roles: [0; 21], marks, rows, transp, tables, mode, cuts_seen: 0, ..Default::default() };
        cine.set_cast(characters, cast);
        // `scriptengine_race_setup` (`0x278080`): data slot 0 the shared
        // scripts' BIG.
        cine.load_big(&dir.join("scdat_main.big"), SOUND_BANK_MAIN);
        if let Some(code) = code {
            cine.load_event_files(extracted, code);
        }
        cine
    }

    /// `scriptengine_load_event_files` (`0x2788C0`): the event `code`'s
    /// `scfilter<code>.dat` and its scripts' BIG, `scdat_<code>.big` (data
    /// slot 1: its scripts registered with its anim and sound banks, those
    /// of the event before let go); then every script the filter names
    /// that none registered from its own `%08d.big` (which the game loads
    /// as the script is wanted, `scriptengine_load_nis_big` `0x2794F0`,
    /// `0x281EC8`: a registered script is taken as it is). The scripts
    /// already in stay (the one playing among them: a transport's flight).
    pub fn load_event_files(&mut self, extracted: &Path, code: &str) {
        let dir = extracted.join("DATA/SCRIPTS/SCDAT.BIG/data/scripts");
        match ssx3_formats::data::read(dir.join(format!("scfilter{code}.dat"))).map_err(|e| e.to_string()).and_then(|d| files::parse_filter(&d).map_err(|e| e.to_string())) {
            Ok(f) => self.lib.filter = f,
            Err(e) => warn!("the cinematics' filter for {code}: {e}"),
        }
        for k in std::mem::take(&mut self.event_scripts) {
            if let Some(s) = self.lib.scripts.get_mut(k) {
                *s = None;
            }
            self.banks.remove(&k);
            self.sound_banks.remove(&k);
        }
        self.event_scripts = self.load_big(&dir.join(format!("scdat_{code}.big")), SOUND_BANK_EVENT);
        for k in &self.event_scripts {
            self.lib.own.remove(k);
        }
        let wanted: Vec<usize> = self.lib.filter.situations.iter().flatten().map(|c| c.script as usize).collect();
        for k in wanted {
            if self.lib.scripts.get(k).is_some_and(Option::is_some) || k >= self.lib.scripts.len() {
                continue;
            }
            let bank = u8::try_from(k).ok().and_then(|k| SOUND_BANK_OWN.checked_add(k)).unwrap_or(u8::MAX);
            // Read now, but asked for as each is wanted: its slot loading
            // until the engine's next poll (`Library::own`).
            let own = self.load_big(&dir.join(format!("{k:08}.big")), bank);
            if own.is_empty() {
                warn!("cinematic {k}: not in {k:08}.big");
            }
            self.lib.own.extend(own);
        }
    }

    /// A BIG of the scripts' (`scriptengine_file_loaded`, `0x2795E8`, by
    /// each file's first three letters): its scripts (`scr`) registered by
    /// their header's index, with the BIG's anim bank (`anm`, the slot's
    /// id in the script's header `+0x1C`) and its sound bank (`snd`,
    /// `scriptsound_bank_add` `0x2832A8`, into one of the library's banks
    /// 0x11–0x1A; the port's `bank`). The scripts registered, by index.
    fn load_big(&mut self, big: &Path, bank: u8) -> Vec<usize> {
        let Ok(entries) = ssx3_formats::data::read_dir(big) else { return Vec::new() };
        let mut names: Vec<(String, std::path::PathBuf)> = entries.flatten().map(|e| (e.file_name().to_string_lossy().to_ascii_lowercase(), e.path())).collect();
        names.sort();
        let anim = names.iter().find(|(n, _)| n.starts_with("anm") && n.ends_with(".afl")).and_then(|(_, p)| ssx3_formats::data::read(p).ok().map(|d| d.to_vec()));
        let sound = names.iter().find(|(n, _)| n.starts_with("snd") && n.ends_with(".bnk")).map(|(_, p)| p.clone());
        let mut scripts = Vec::new();
        for (n, p) in names.iter().filter(|(n, _)| n.starts_with("scr") && n.ends_with(".isb")) {
            match ssx3_formats::data::read(p).map_err(|e| e.to_string()).and_then(|d| files::parse_script(&d).map_err(|e| e.to_string())) {
                Ok(s) => {
                    let Some(k) = s.header.map(|h| h.id as usize).filter(|&k| k < self.lib.scripts.len()) else { continue };
                    self.lib.scripts[k] = Some(std::sync::Arc::new(s));
                    match &anim {
                        Some(a) => self.banks.insert(k, a.clone()),
                        None => self.banks.remove(&k),
                    };
                    match &sound {
                        Some(_) => self.sound_banks.insert(k, bank),
                        None => self.sound_banks.remove(&k),
                    };
                    scripts.push(k);
                }
                Err(e) => warn!("cinematic {n}: {e}"),
            }
        }
        if let (Some(path), false) = (sound, scripts.is_empty()) {
            self.bank_loads.push((bank, path));
        }
        scripts
    }

    /// The cast's roles (`nis_cast_masks` `0x27BAE0`) by every rider's
    /// character (`characters`, the riders' list in order: the players, the
    /// AI riders, the actors) and the lists `cast`: the players roles 3–4,
    /// the AI riders 5–9, the actors 10–14, every rider 15–20 by its slot;
    /// and the lists the roles are cast from (`nis_cast_rider`).
    pub fn set_cast(&mut self, characters: &[usize], cast: ssx3_race::nis::Cast) {
        let bit = |c: usize| 1u32 << c;
        let roles = &mut self.roles;
        *roles = [0; 21];
        let lists = [(3, 0, cast.players.min(2)), (5, cast.players, cast.ai.min(5)), (10, cast.players + cast.ai, cast.actors.min(5))];
        for (role, from, n) in lists {
            for (k, &c) in characters.iter().skip(from).take(n).enumerate() {
                roles[role + k] = bit(c);
            }
        }
        for (k, &c) in characters.iter().take(6).enumerate() {
            roles[15 + k] = bit(c);
        }
        self.nis.cast = cast;
    }

    /// The race event's marks those of `location`'s table (the event the
    /// race streamed to).
    pub fn set_location(&mut self, location: u8) {
        (self.marks, self.rows) = self.tables.get(&location).cloned().unwrap_or_default();
    }
}

/// A NIS table's marks as places, and their instances' rotation rows.
pub type Marks = (Vec<Option<(Vec3, f32, f32)>>, Vec<Option<[Vec3; 3]>>);

/// A location's NIS table (`.ssb` kind 20) as marks: each mark's instance's
/// frame (`nis_mark_frame`, `0x27B830`).
fn table_marks(w: &World, table: &ssx3_formats::world::nis::Marks) -> Marks {
    let frames: Vec<Option<[[f32; 4]; 4]>> = table
        .iter()
        .map(|m| {
            let (l, id) = (*m)?;
            let inst = w.instances.iter().find(|(il, i)| *il == l && i.id == (l, id)).map(|(_, i)| i)?;
            // The stored rows are a pure rotation; the port's carry the scale.
            let s = if inst.scale != 0.0 { inst.scale } else { 1.0 };
            let mut rows = inst.matrix;
            for r in rows.iter_mut().take(3) {
                for v in r.iter_mut() {
                    *v /= s;
                }
            }
            Some(rows)
        })
        .collect();
    let marks = frames.iter().map(|f| f.map(mark_frame)).collect();
    let rows = frames.iter().map(|f| f.map(|r| [0, 1, 2].map(|k| Vec3::new(r[k][0], r[k][1], r[k][2])))).collect();
    (marks, rows)
}

/// Each racer's start as the cinematics' references take it
/// (`ssx3_race::nis::start_frame`): its grid slot's start record.
pub fn starts(race: &ssx3_race::race::Race) -> Vec<(Vec3, f32, f32)> {
    let c = &race.course;
    (0..race.racers.len())
        .map(|k| {
            let (p, d) = c.starts.get(k).or(c.starts.first()).copied().unwrap_or_else(|| (c.line.at(0.0), c.line.direction(0.0)));
            ssx3_race::nis::start_frame(p, d)
        })
        .collect()
}

/// Each racer as the cinematics' references from 0x28 take it
/// (`nis_rider_frame_now` `0x27B670`): its root's place and its forward's
/// pitch and yaw ([`subject`]'s root and forward: an actor's as its script
/// places it, else the board's).
pub fn now(ride: &crate::ride::Ride) -> Vec<(Vec3, f32, f32)> {
    (0..ride.race.racers.len())
        .map(|k| subject(ride, k).map_or((Vec3::ZERO, 0.0, 0.0), |s| ssx3_race::nis::start_frame(s.root, s.forward)))
        .collect()
}

/// The race flow's calls on the engine (`ssx3_hud::flow::Cinematics`).
pub struct Calls<'a> {
    pub cine: &'a mut Cine,
    pub clock: &'a mut Rand,
    pub world: &'a CollisionWorld,
    pub starts: &'a [(Vec3, f32, f32)],
    /// Each racer as it is now ([`now`]).
    pub now: &'a [(Vec3, f32, f32)],
    /// What the finish's queue reads (`0x27A988`), while the race is at its
    /// finish.
    pub finish: Option<ssx3_race::nis::FinishCast>,
    /// The players' count (`+0x7C`).
    pub players: usize,
    /// The finish queued the rival challenge's intro (which the caller
    /// marks shown, `0x146320`).
    pub intro_queued: bool,
}

impl ssx3_hud::flow::Cinematics for Calls<'_> {
    fn queue(&mut self, ch: usize, situation: u32, flags: u32) {
        let c = &mut *self.cine;
        c.nis.queue(ch, situation, flags, [-1; 3], false, &c.lib, &c.roles, self.clock);
    }

    fn queue_finish(&mut self) {
        let Some(f) = self.finish.as_ref() else { return };
        let c = &mut *self.cine;
        // The rival challenge's intro, once queued, is marked shown
        // (`career_challenge_intro_set_shown` `0x146320`) by the caller.
        if c.nis.queue_finish(f, &c.lib, &c.roles, self.clock) {
            self.intro_queued = true;
        }
    }

    fn queue_transport(&mut self, gondola: bool, departure: bool) {
        let c = &mut *self.cine;
        let places = WorldPlaces { marks: &c.marks, rows: &c.rows, world: self.world, starts: self.starts, now: self.now, transp: &c.transp, cast: c.nis.cast };
        c.nis.queue_transport(gondola, departure, self.players, &c.lib, &c.roles, self.clock, &places);
    }

    fn transport_arrive(&mut self) -> bool {
        let c = &mut *self.cine;
        let places = WorldPlaces { marks: &c.marks, rows: &c.rows, world: self.world, starts: self.starts, now: self.now, transp: &c.transp, cast: c.nis.cast };
        c.nis.transport_arrive(&c.lib, &c.roles, self.clock, &places)
    }

    fn in_flight(&self) -> bool {
        self.cine.nis.playing() == Some(1) && matches!(self.cine.nis.situation(1, 0), 0xC..=0xE | 0x12..=0x14)
    }

    fn queue_intro(&mut self, which: u32) {
        let c = &mut *self.cine;
        c.nis.queue_intro(which, c.mode, &c.lib, &c.roles, self.clock);
    }

    fn prepare(&mut self, ch: usize) {
        let c = &mut *self.cine;
        c.nis.prepare(ch, &c.lib, &c.roles, self.clock);
    }

    fn start(&mut self, ch: usize, with_transition: bool, now: bool) -> u8 {
        let c = &mut *self.cine;
        let places = WorldPlaces { marks: &c.marks, rows: &c.rows, world: self.world, starts: self.starts, now: self.now, transp: &c.transp, cast: c.nis.cast };
        c.nis.start(ch, with_transition, now, &c.lib, self.clock, &places)
    }

    fn stop(&mut self, ch: usize) {
        self.cine.nis.stop(ch, true);
    }

    fn status(&self, ch: usize) -> u8 {
        self.cine.nis.status(ch)
    }

    fn situation(&self, ch: usize, k: usize) -> u32 {
        self.cine.nis.situation(ch, k)
    }

    fn load_state(&self, ch: usize) -> u8 {
        self.cine.nis.load_state(ch)
    }

    fn waiting(&self) -> bool {
        self.cine.nis.waiting()
    }

    fn playing(&self) -> bool {
        self.cine.nis.playing
    }

    fn pause(&mut self, ch: usize, on: bool) {
        self.cine.nis.pause(ch, on);
    }

    fn count(&self, ch: usize) -> usize {
        self.cine.nis.count(ch)
    }

    fn letterbox_off(&mut self) {
        self.cine.nis.letterbox = Default::default();
    }

    fn skip_debounce(&mut self, n: i32) {
        self.cine.nis.set_skip_debounce(n);
    }
}

/// The letterbox's bars (`cCutSceneTransitionMan`'s screen window: the
/// viewport clipped to 0.125 of the screen from the top and 0.75 high,
/// `0x3765B0`), top and bottom.
#[derive(Component)]
pub struct Bar;

/// The bottom one.
#[derive(Component)]
pub struct BottomBar;

/// Each frame: the bars as far in as the letterbox is, drawn in the 3D
/// view's pass: they are the screen outside the window's viewport, which
/// the HUD's 2D draws over (the song box, "Press X to skip").
#[allow(clippy::type_complexity)]
pub fn bars(screen: Res<crate::render::screen::Screen>, mut bars: Query<(Entity, &mut Node, Option<&UiTargetCamera>, Has<BottomBar>), With<Bar>>, view: Query<Entity, crate::views::MainView>, mut commands: Commands) {
    // The window's picture on the display (`crate::render::screen`): in mode 0 the
    // letterbox's band; mode 1's band is the display, and mode 2's
    // letterbox has none.
    let (top, height) = screen.display.window(&screen.window);
    let view = view.iter().next();
    for (e, mut n, target, bottom) in &mut bars {
        let h = if bottom { 1.0 - top - height } else { top };
        n.height = Val::Percent(h.max(0.0) * 100.0);
        if let (Some(v), None) = (view, target) {
            commands.entity(e).insert(UiTargetCamera(v));
        }
    }
}

/// The bars, black, over the 3D view.
pub fn spawn_bars(commands: &mut Commands) {
    for bottom in [false, true] {
        let mut node = Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(0.0), left: Val::Px(0.0), ..default() };
        if bottom {
            node.bottom = Val::Px(0.0);
            commands.spawn((node, BackgroundColor(Color::BLACK), Bar, BottomBar));
        } else {
            node.top = Val::Px(0.0);
            commands.spawn((node, BackgroundColor(Color::BLACK), Bar));
        }
    }
}

/// The riders' tick for the racers a cinematic drives (`Rider+0xAC4`),
/// which the game runs through the intro (the game-state word at kind 0,
/// `docs/code/nis.md`, *Its effects*), as far as it does anything for them:
/// the velocity the last actor step left (`rider_actor_step` `0x124788`:
/// with the actor's byte 7, `+0xAFC`, the hips' motion over the step, else
/// the root's), then phase 1's probe through the interface
/// (`rider_interface_probe` `0x1242B0`) at the board root bone, both from
/// the pose that step just made (`crate::rider::acting_pose` at the
/// actor's root and frame, [`crate::ride::actor_base`]), on its near set gathered again one tick in three as any rider's
/// (`rider_tick_begin` `0x120F20`: `game_tick` and the rider's index
/// agreeing modulo 3) in the box the last actor step left (`+0x400`,
/// `rider_actor_step` `0x124788`: about its hips' x and y and its root's
/// height, in its frame's axes). Its state (0xD) and physics (mode 3) step nothing, and its anim
/// and pose are the actor step's (`crate::rider`); the effects' steps read
/// what this leaves ([`driven`]). An actor's first tick begins it from
/// where its racer stood (`rider_reset_for_run` leaves `+0x370` and the
/// rest). While the race's flow holds the racers' own step (the set-up, the
/// intro) this is the riders' tick and counts it (`riders_tick`'s end:
/// `game_tick` + 1, from the load's `riders_restart` through the set-up's
/// phases, back to 0 by [`ssx3_hud::flow::Event::RidersRestart`]), and runs
/// phase 8's AI path update for every racer
/// ([`ssx3_race::race::Race::held_tick`], with phase 11's button code). It runs
/// in the race's tick after the racers' step and before their sounds, as
/// the world's riders' tick runs before the audio frame; not while the
/// views aren't streamed in (`gamemodule_tick` `0x2306A8` runs no world
/// then). The pose is also what the effects' phase 11 reads of an actor
/// (its bone tables, which the actor step's `rider_pose` leaves:
/// [`crate::fx::ribbon::TickPoses`]).
#[allow(clippy::too_many_arguments)]
pub fn actors_tick(
    ride: Option<ResMut<crate::ride::Ride>>,
    hud: Option<Res<crate::ui::hud::GameHud>>,
    riders: Query<(&crate::ride::RacerIndex, &crate::rider::Rider, &crate::rider::BoardPose)>,
    joints: Query<(&Name, &Transform)>,
    mut poses: ResMut<crate::fx::ribbon::TickPoses>,
    anim: Option<Res<crate::rider::Animation>>,
    net: Option<Res<crate::mods::online_race::NetTick>>,
) {
    let Some(mut ride) = ride else { return };
    let ride = &mut *ride;
    let mut posed = vec![None; ride.race.racers.len()];
    poses.clear_acted(ride.race.racers.len());
    let tick = ride.race.tick;
    if hud.as_ref().is_some_and(|h| !h.race_runs()) {
        ride.race.tick += 1;
    }
    // In a race of the `online` mod the drawn models (each machine's own
    // frames) can't steer the race: an actor's hips and root are its
    // place (`crate::mods::online_race`; never with the mod off).
    if net.is_some() {
        for (slot, a) in posed.iter_mut().zip(&ride.cine.acting) {
            *slot = a.as_ref().map(|a| (None, a.pos));
        }
    }
    // The pose the actor step just made (its clip on the rider's
    // skeleton, as `crate::rider::animate` draws it), at its root and
    // frame: the hips (bone 0) and the board root bone.
    let own = anim.as_ref().and_then(|a| ssx3_formats::rider::afl::parse(&a.data).ok());
    for (index, rider, board) in riders.iter().filter(|_| net.is_none()) {
        let (Some(own), Some(base)) = (own.as_ref(), crate::ride::actor_base(ride, index.0)) else { continue };
        let Some(pose) = crate::rider::acting_pose(Some(ride), Some(index), rider, own) else { continue };
        let board = pose.board.unwrap_or(*board);
        let hips = game(base.transform_point3(pose.hips)) * 100.0;
        let root = game(base.transform_point3(board.root.0)) * 100.0;
        poses.act(index.0, base, rider, &pose, &board, |e| joints.get(e).ok().map(|(n, t)| (n.as_str(), t.translation)));
        if let Some(slot) = posed.get_mut(index.0) {
            *slot = Some((Some(hips), root));
        }
    }
    for (k, (acting, racer)) in ride.cine.acting.iter_mut().zip(ride.race.racers.iter_mut()).enumerate() {
        let Some(a) = acting.as_mut() else { continue };
        let b = &mut racer.board;
        let (flags, pos, (forward, side, up)) = (a.flags, a.pos, a.axes());
        let i = a.interface.get_or_insert_with(|| ssx3_race::nis::Interface::begin(flags, b.normal, b.ground.side, b.ground.point, b.ground.surface, b.ground.patch));
        a.puff = None;
        let Some((hips, root)) = posed.get(k).copied().flatten() else { continue };
        a.hips = hips;
        let moved = if i.hips { hips.unwrap_or(pos) } else { pos };
        i.moved(moved, 1.0 / 60.0);
        let at = hips.map_or(pos, |h| Vec3::new(h.x, h.y, pos.z));
        b.contacts.bounds = ssx3_rider::collide::rider_bounds(at, side, forward, up);
        b.tick_begin(&ride.world, tick);
        a.puff = i.probe(&ride.world, &b.contacts.near, &mut b.contacts.segment_cache, root, forward);
    }
    // Phase 8's AI path update, every rider's while the flow holds the
    // racers (`rider_ai_path_update` from `rider_step_touch_and_tick`): an
    // actor at its root and the velocity its step left.
    if hud.as_ref().is_some_and(|h| !h.race_runs()) {
        let at: Vec<Option<(Vec3, Vec3)>> = ride.cine.acting.iter().map(|a| a.as_ref().and_then(|a| a.interface.as_ref().map(|i| (a.pos, i.velocity)))).collect();
        ride.race.held_tick(&at, tick);
    }
    // Phase 9's view step for your rider (`fx_view_step`), which the race's
    // step makes once it runs: the WorldPainter's location (gp+0x788) from
    // the patch under it, or while the intro plays the event's.
    if hud.is_some_and(|h| !h.race_runs()) {
        let ground = driven(ride, 0).map_or(ride.race.racers.first().and_then(|r| r.board.ground.patch), |i| i.patch);
        ride.race.painter.step(ride.race.nis_location, ground.map(|(id, _, _)| id as u8));
    }
}

/// Racer `k`'s interface while a cinematic drives it.
pub fn driven(ride: &crate::ride::Ride, k: usize) -> Option<&ssx3_race::nis::Interface> {
    ride.cine.acting.get(k)?.as_ref()?.interface.as_ref()
}

/// A Bevy vector in game axes (x, y, z) = Bevy (x, −z, y).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// What `nis_queue_finish` (`0x27A988`) reads as the finish's phase 0 ends
/// (`ssx3_race::nis::FinishCast`): the game mode's handler (its heats,
/// `+0x98`, and the event done, `+0x9C`, as the port's handlers keep them:
/// `ssx3_race::event`; none while they go on, the finish queues nothing
/// then; Quick Play's and the free ride's queue nothing anyway),
/// the places and order its results left (`0x536130`, `0x536108`; the
/// race's standings without them), the humans (the player, racer 0), each
/// slot's override, and the Big Challenge's intro as the player's
/// character's flags (`flags`, `+0x278`) and the event's peak allow it.
pub fn finish_cast(ride: &crate::ride::Ride, info: &ssx3_hud::overlay::RaceInfo, flags: u64) -> Option<ssx3_race::nis::FinishCast> {
    let n = ride.race.racers.len();
    let (heats, done, overrides) = match (&ride.heats, &ride.trick) {
        (Some(h), _) => (h.event.heats_on, h.event.done, h.event.overrides.to_vec()),
        (None, Some(t)) => (t.event.heats_on, t.event.done, t.event.overrides.to_vec()),
        _ => (false, false, vec![0; n]),
    };
    // A World Circuit final of the `online` mod (`docs/online.md`, *The
    // final's podium*): its handler stays outside the race (each player's
    // career takes the confirmed results, `crate::mods::online`), so the
    // event is done once the race has taken its results (`Race::taken`,
    // the same on every machine): the finish casts its top three as a solo
    // final's does.
    let done = done || (ride.online && ride.heats.as_ref().is_some_and(|h| h.event.heat == 3) && ride.race.taken.is_some());
    if heats && !done {
        return None;
    }
    let human: Vec<bool> = ride.race.racers.iter().map(|r| matches!(r.control, ssx3_race::race::Control::Player)).collect();
    let players: Vec<usize> = (0..n).filter(|&k| human[k]).collect();
    let (order, places) = if info.order.len() >= n && info.places.len() >= n && n > 0 {
        (info.order.clone(), info.places.clone())
    } else {
        let order = ride.race.standings();
        let mut places = vec![0; n];
        for (p, &k) in order.iter().enumerate() {
            places[k] = p;
        }
        (order, places)
    };
    // `0x27A988`'s second half: the player's slot (`newplayer_nth_used_slot`
    // 0), its override not 10–20, the intro not shown and the rival
    // challenge open; the cast the first AI rider (`+0x48`), else the
    // first actor (`+0x5C`), −1 for none.
    let you_override = overrides.first().copied().unwrap_or(0);
    // The event record's peak (its word `+0x54`).
    let peak = usize::try_from(info.event_id).ok().and_then(|e| ssx3_hud::eventselect::EVENTS.get(e)).map_or(0, |e| i32::from(e.2));
    let due = !(10..=20).contains(&you_override) && ssx3_race::nis::challenge_intro_due(flags, peak, info.kind == 0);
    let cast = ride.race.cast();
    let first_ai = if cast.ai + cast.actors > 0 { cast.players as i32 } else { -1 };
    // The riders' list (`+0x78`) holds the actors, off or on.
    let racers = cast.players + cast.ai + cast.actors;
    Some(ssx3_race::nis::FinishCast { kind: info.kind, mode: info.mode, results: heats, views: 1, racers, players, human, places, order, overrides, challenge: due.then_some(first_ai) })
}

/// `SSX3_NIS=situation[:a,b,c]` (a tool's, `crate::ui::hud`): the situation
/// queued on channel 0 with racers a, b, c in roles 0–2, readied and played
/// with its start transition.
pub fn tool_play(calls: &mut Calls) {
    let Ok(v) = std::env::var("SSX3_NIS") else { return };
    let (s, cast) = v.split_once(':').unwrap_or((&v, "0,1,2"));
    let Ok(s) = s.trim().parse::<u32>() else { return };
    let mut c = [-1i32; 3];
    for (slot, x) in c.iter_mut().zip(cast.split(',')) {
        *slot = x.trim().parse().unwrap_or(-1);
    }
    let cine = &mut *calls.cine;
    cine.nis.stop(0, true);
    cine.nis.queue(0, s, ssx3_race::nis::flags::SKIPPABLE, c, false, &cine.lib, &cine.roles, calls.clock);
    // The tool plays it at once: its own BIG taken as in.
    if cine.nis.prepare(0, &cine.lib, &cine.roles, calls.clock) == 1 {
        cine.nis.poll_loads();
    }
    let places = WorldPlaces { marks: &cine.marks, rows: &cine.rows, world: calls.world, starts: calls.starts, now: calls.now, transp: &cine.transp, cast: cine.nis.cast };
    let state = cine.nis.start(0, true, true, &cine.lib, calls.clock, &places);
    info!("SSX3_NIS: situation {s} cast {c:?}: state {state}");
}

/// What a subject camera looks at of racer `k` (`ssx3_race::nis::Subject`):
/// its root `+0x110` and the frame's forward `+0x1B0` and up `+0x1C0`: an
/// actor's own, else its board's place, heading and up, which
/// `rider_sync_frame` (`0x11E098`) makes the root's at each tick's end
/// (`+0x1D0` = `+0x110`, the axes the rotation's); the model's scale
/// `+0x140`/`+0x144`, both the character's size (`rider_setup` passes it
/// twice to `0x30D8C8` at `0x11C964`–`0x11C974`). An actor off is still in
/// the riders' list (`+0x28`, after the racers: [`ssx3_race::race::Race::characters`]),
/// and a script binding it acts it and looks at it as at any rider.
pub fn subject(ride: &crate::ride::Ride, k: usize) -> Option<ssx3_race::nis::Subject> {
    let race = &ride.race;
    let r = race.racers.get(k).or_else(|| race.actors.get(k.checked_sub(race.racers.len())?))?;
    let s = r.board.size();
    Some(match ride.cine.acting.get(k).and_then(Option::as_ref) {
        Some(a) => {
            let (forward, _, up) = a.axes();
            ssx3_race::nis::Subject { root: a.pos, forward, up, scale: [s, s] }
        }
        None => ssx3_race::nis::Subject { root: r.board.pos, forward: r.board.heading, up: r.board.up, scale: [s, s] },
    })
}

/// What the scripts' counters have risen by ([`ssx3_race::nis::Nis::plays`]),
/// kept from one race to the next: the game's script engine is resident
/// from the boot, so `scriptengine_script_setup`'s raises (`0x279798`)
/// stay, where the port's engine is made anew at each race's load.
#[derive(Resource, Default)]
pub struct NisPlays(Option<Vec<u32>>);

/// A race just loaded takes the counters' raises kept. Not a race of the
/// `online` mod: its counters start as a new boot's on every machine (the
/// counters pick World Circuit's intros, `Library::choose`, and each
/// machine's free ride raised its own), and its raises aren't kept, the
/// free ride's counters as they were after it.
pub fn restore_plays(ride: Option<ResMut<crate::ride::Ride>>, kept: Res<NisPlays>) {
    let Some(mut ride) = ride else { return };
    if ride.is_added()
        && !ride.online
        && let Some(p) = &kept.0
    {
        ride.cine.nis.plays.clone_from(p);
    }
}

/// The counters' raises as this tick left them.
pub fn keep_plays(ride: Option<Res<crate::ride::Ride>>, mut kept: ResMut<NisPlays>) {
    if let Some(ride) = ride
        && !ride.online
        && kept.0.as_ref() != Some(&ride.cine.nis.plays)
    {
        kept.0 = Some(ride.cine.nis.plays.clone());
    }
}

/// The script engine's video player in the game (`+0x500`; `docs/code/nis.md`,
/// *The back country's movies*): the movie its entry opened, played through
/// `crate::ui::movie` once it plays, and the voices it paused.
#[derive(Resource, Default)]
pub struct NisMovie {
    /// The path opened (`nis_video_open`), played at `nis_video_play`.
    path: Option<std::path::PathBuf>,
    movie: Option<crate::ui::movie::Movie>,
    /// A black backdrop behind the picture over the whole window (the
    /// console's frame is the movie's alone).
    backdrop: Option<Entity>,
    /// The engine's ticks while it plays: its clock (1/60 s each).
    ticks: i64,
    /// The voices paused by its play (`voices_pause_all`).
    voices_paused: bool,
}

impl NisMovie {
    /// A movie plays: `nis_video_play` holds the renderer's screen mode at
    /// 0 till its close (`crate::render::screen`).
    pub fn playing(&self) -> bool {
        self.movie.is_some()
    }
}

/// Once a drawn frame: the cinematic's movie's draw (`nis_video_draw` →
/// `movie_player_draw`), the frame it took shown.
pub fn movie_drawn(state: Option<ResMut<NisMovie>>) {
    if let Some(m) = state.and_then(|s| s.into_inner().movie.as_mut()) {
        m.drawn();
    }
}

/// Each race tick after the script engine's (`scriptengine_tick`'s
/// `0x2837C8`, after the sequences): the video player's calls, then the
/// movie's `movie_player_tick` while it plays unpaused, its end told to the
/// engine (what `0x2838E0` reads). Its picture fills the frame (the screen
/// mode held at 0 while it plays, [`NisMovie::playing`]; the display shows
/// the frame as the options' mode is for), drawn by the HUD's camera over a
/// black backdrop; every voice is paused while it plays
/// (`voices_pause_all`; `voices_resume_all` at its close). The back
/// country's movies have no audio.
#[allow(clippy::too_many_arguments)]
pub fn movie_tick(
    ride: Option<ResMut<crate::ride::Ride>>,
    args: Res<crate::Args>,
    mut state: ResMut<NisMovie>,
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    library: Res<crate::audio::library::Library>,
    mut audio: crate::audio::Audio,
    mut frame: ResMut<crate::audio::AudioFrame>,
) {
    let Some(mut ride) = ride else { return };
    let calls = std::mem::take(&mut ride.cine.movie_calls);
    for call in calls {
        match call {
            ssx3_race::nis::MovieCall::Open(path) => {
                let name = path.rsplit('/').next().unwrap_or(path);
                state.path = Some(crate::ui::movie::find(&crate::audio::extracted(&args).join("DATA/MOVIES"), name));
            }
            ssx3_race::nis::MovieCall::Play => {
                state.ticks = 0;
                let movie = state.path.as_deref().and_then(|p| crate::ui::movie::Movie::open(p, 0, args.screenshot.is_none(), &mut commands, &mut images, &library));
                match movie {
                    Some(m) => {
                        state.backdrop = Some(commands.spawn((Sprite { color: Color::BLACK, custom_size: Some(Vec2::new(8000.0, 8000.0)), ..default() }, Transform::from_xyz(0.0, 0.0, 49.0))).id());
                        state.movie = Some(m);
                    }
                    // A movie that can't be read ends at once.
                    None => ride.cine.nis.video.ended = true,
                }
                crate::audio::voices_pause(&mut frame, &mut audio);
                state.voices_paused = true;
            }
            ssx3_race::nis::MovieCall::Close { played } => {
                if let Some(m) = state.movie.take() {
                    m.stop(&mut commands);
                }
                if let Some(b) = state.backdrop.take() {
                    commands.entity(b).despawn();
                }
                state.path = None;
                if played && std::mem::take(&mut state.voices_paused) {
                    crate::audio::voices_resume(&mut frame, &mut audio);
                }
            }
        }
    }
    if ride.cine.nis.video_ticks() {
        state.ticks += 1;
        let now_ms = state.ticks * 1000 / 60;
        let more = state.movie.as_mut().is_some_and(|m| m.tick(now_ms, &mut images));
        if !more {
            ride.cine.nis.video.ended = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acting() -> Acting {
        Acting { script: 0, object: 0, frame: ssx3_race::nis::Frame::IDENTITY, angles: [0.0; 3], pos: Vec3::ZERO, rot: Quat::IDENTITY, play: Play::Ride(0.0), weight: 1.0, fade_in: 0.0, fading: Vec::new(), key: None, flags: [0; 4], interface: None, puff: None, hips: None, pda: false }
    }

    fn key(start: u16, time: f32, rate: f32, word: u32) -> ssx3_race::nis::ActorClip {
        ssx3_race::nis::ActorClip { value: 0, start, time, rate, word, extra: vec![0; 4] }
    }

    /// The flybys' actors have no clip key: anim 5 (riding) from the
    /// begin, its time a tick a step; a key begun plays its clip at once
    /// (no blend) or blended in over its word; once none is live, anim 5
    /// again over its record's blend.
    #[test]
    fn an_actor_rides_until_a_clip_begins_and_after_the_last() {
        let mut a = acting();
        a.anim_step(None);
        a.anim_step(None);
        assert_eq!(a.play, Play::Ride(2.0 * TICK));
        a.anim_step(Some((&key(2, 1.0, 1.0, 0), Some(3))));
        assert_eq!((a.play, a.weight, a.fading.len()), (Play::Clip { clip: 3, time: 1.0 / 60.0, rate: 1.0 }, 1.0, 0));
        a.anim_step(Some((&key(2, 2.0, 1.0, 0), Some(3))));
        assert_eq!(a.play, Play::Clip { clip: 3, time: 1.0 / 60.0 + TICK, rate: 1.0 });
        // Blended in over 10 frames: a tick in, a tenth; the old clip at
        // nine tenths, fading over the same 10 frames.
        a.anim_step(Some((&key(4, 0.0, 0.5, 10), Some(5))));
        assert!((a.weight - 0.1).abs() < 1e-6 && a.fade_in > 0.0, "{}", a.weight);
        assert!(matches!(a.fading[..], [(Play::Clip { clip: 3, .. }, w, _)] if (w - 0.9).abs() < 1e-6));
        // Back to anim 5 mid-blend: clip 5 fades out with clip 3 under it,
        // each over at most the riding record's blend.
        a.anim_step(None);
        assert_eq!(a.play, Play::Ride(TICK));
        assert!(matches!(a.fading[..], [(Play::Clip { clip: 5, .. }, _, _), (Play::Clip { clip: 3, .. }, _, _)]));
        // Clip 5 again while it fades: it comes back at the key's time.
        a.anim_step(Some((&key(9, 6.0, 1.0, 10), Some(5))));
        assert!(matches!(a.play, Play::Clip { clip: 5, time, .. } if time == 0.1));
        assert!(a.weight > 0.0 && a.fading.iter().all(|f| !matches!(f.0, Play::Clip { clip: 5, .. })));
    }
}
