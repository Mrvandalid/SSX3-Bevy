//! The `online` mod's races (`docs/online.md`, *Races*): up to six players
//! in one race, each machine stepping the whole race (every rider, the AI,
//! the scripts, the flow) from every player's pad, kept together by GGRS
//! (`ssx3_online::session`): input delay, prediction, rollback, a checksum
//! compared every second.
//!
//! **The set-up.** The host's start carries the race's random numbers, who
//! sits in which slot (the host 0, the others after it, the AI riders the
//! rest of the six) and the session's settings ([`ssx3_online::msg::RaceSpec`]).
//! Each machine loads the event as Quick Play's race with those seats
//! ([`Seats`], read by the load in `crate::world`), its own career set aside
//! while it loads so every machine sets the race up as a new career would,
//! each rider in its own player's outfit.
//!
//! **The ticks.** From the race's first tick (before the intro) every tick
//! is the session's: [`NetGate`] holds the race's tick systems
//! (`crate::world::stream::race_ticks`) until the session steps one. Each
//! tick [`tick`] (in `FixedPreUpdate`) gives GGRS this machine's pad
//! ([`NetPad`]: the keys and pad as `crate::ride` reads them, or the
//! autopilot's) and serves its requests: a save is the [`Saved`] snapshot
//! (the race, the collision world's changes, the scripts, the ride's and
//! the HUD's state around the step, the game's replay), a load puts one
//! back, a tick stepped again runs the race's tick systems in
//! [`OnlineResim`] with the sounds held ([`Resim`]), and the new tick is
//! left to the race's own systems in `FixedUpdate`, which read the pads
//! from [`NetTick`] (`crate::ride`'s step). The flow takes no button of
//! this machine's ([`crate::mods::online::StartGate`]): no pause, no skip,
//! the screen before the race's Continue pressed on every machine alike.
//!
//! **What isn't rolled back** (it follows the corrected race from the next
//! frame): the sounds and effects a tick stepped again would have started
//! (they played as first predicted; none play twice), the drawn riders'
//! blends, the music and speech.
//!
//! **Leaving.** A player gone (its connection lost, GGRS's timeout) has its
//! rider handed to the game's AI at the tick GGRS marks it disconnected, on
//! every machine alike: the race goes on, and ends as the game ends it,
//! when every human player left is past the line.
//!
//! **A desync** (the checksums of a tick differ): the first group that does
//! is named in the log and on the screen, the session stops and the round
//! ends (everyone back to the free ride).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use matchbox_socket::{PeerId, WebRtcSocket};
use ssx3_online::msg::RaceSpec;
use ssx3_online::netpad::NetPad;
use ssx3_online::netsim::NetSim;
use ssx3_online::session::{self, Frame, Host, InputStatus, Note, RaceSession, Settings, Stats, Step};
use ssx3_race::checksum::{Checksum, Fnv, GAME, GROUPS};
use ssx3_rider::board::Input;

use crate::ride::Ride;
use crate::ui::hud::GameHud;

/// The race's channel on the room's socket (after the lobby's two).
pub(crate) const RACE_CHANNEL: usize = 2;

/// The race's ticks stepped again in a rollback: the race's tick systems
/// alone, in their order (`crate::ride`'s `RaceTick`), without the sounds'
/// and the music's.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct OnlineResim;

/// A seat of a race of the `online` mod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seat {
    pub name: String,
    /// The rider (a file-name prefix) and its outfit's items.
    pub rider: String,
    pub worn: Option<Vec<i16>>,
}

/// The players' seats as the race's load reads them (`crate::world`):
/// slot by slot, and this machine's.
#[derive(Resource, Debug, Clone)]
pub struct Seats {
    pub riders: Vec<Seat>,
    pub me: usize,
    /// A World Circuit heat's (`ssx3_online::circuit`): its heat and the AI
    /// riders after the players, the room's.
    pub circuit: Option<HeatSeats>,
}

/// A World Circuit heat's seats past the players.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeatSeats {
    pub heat: u8,
    /// The AI riders (file-name prefixes), slot by slot after the players.
    pub ai: Vec<String>,
}

impl Seats {
    /// The event's racers (file-name prefixes, the event's: you, then its
    /// AI riders) with the players in the first slots; a World Circuit
    /// heat's AI riders the room's.
    pub fn seat(&self, names: Vec<String>) -> Vec<String> {
        let ai: Vec<String> = match &self.circuit {
            Some(c) => c.ai.clone(),
            None => names.into_iter().skip(1).collect(),
        };
        self.riders.iter().map(|r| r.rider.clone()).chain(ai).take(ssx3_online::msg::MAX_RACERS.max(self.riders.len())).collect()
    }
}

/// The race's screens' names (`RaceInfo::names`, by slot) with each
/// player's lobby name before its rider's, as Multiplayer names its two
/// players (`char_first_name`'s "%s (%s)", `0x14EEC8`); the AI riders'
/// stay their characters'.
pub fn player_names(names: &mut [String], seats: &Seats) {
    for (n, seat) in names.iter_mut().zip(&seats.riders) {
        *n = format!("{} ({n})", seat.name);
    }
}

/// Whether the race's tick systems run this tick (read by
/// `crate::world::stream::race_ticks`): only a tick the session stepped.
#[derive(Resource, Debug, Default)]
pub struct NetGate {
    pub go: bool,
    /// The race's locations as they stood at the session's start, kept
    /// (`crate::world::stream::tick`).
    pub frozen: bool,
}

/// The tick's pads, by slot (no pad: a player gone, or none yet), and how
/// many players: what `crate::ride`'s step reads in place of the pad.
#[derive(Resource, Debug, Clone)]
pub struct NetTick {
    pub pads: Vec<NetPad>,
    pub players: usize,
}

/// A tick stepped again: no sound starts (`crate::audio::Audio`).
#[derive(Resource, Debug)]
pub struct Resim;

/// The ride's part of a snapshot: what the race's tick changes around the
/// race itself (what the game's replay keeps, `crate::game_replay`, and
/// the camera and the cinematics' engine).
#[derive(Clone)]
struct RideSaved {
    begun: bool,
    transition: Option<f32>,
    was_resetting: bool,
    prev: Vec<ssx3_rider::board::Board>,
    prev_inputs: Vec<ssx3_rider::anim::Inputs>,
    last: ssx3_race::race::RaceEvents,
    shakes: Vec<f32>,
    last_input: Input,
    camera: Option<ssx3_race::camera::Camera>,
    cam_prev: (Vec3, Vec3),
    triggers: Option<ssx3_race::camera::Triggers>,
    machine_resets: Vec<u32>,
    wp_restarts: u32,
    ai_hidden: Option<u64>,
    race_rng: ssx3_rider::rand::Rand,
    sticks: [f32; 3],
    nis: ssx3_race::nis::Nis,
    acting: Vec<Option<crate::nis::Acting>>,
    cuts_seen: u32,
    movie_calls: Vec<ssx3_race::nis::MovieCall>,
    roles: [u32; 21],
}

/// A tick's snapshot ([module docs](self)): its parts boxed, and let go
/// on another thread ([`Graveyard`]), so freeing the one GGRS's cell held
/// before costs the tick nothing.
#[derive(Clone)]
pub struct Saved(Option<Box<SavedParts>>);

impl std::ops::Deref for Saved {
    type Target = SavedParts;
    fn deref(&self) -> &SavedParts {
        self.0.as_deref().expect("a snapshot let go")
    }
}

impl Drop for Saved {
    fn drop(&mut self) {
        if let Some(parts) = self.0.take() {
            Graveyard::bury_boxed(parts);
        }
    }
}

/// A thread that frees what a snapshot or a load lets go ([`Saved`], the
/// state a load replaces): their many small allocations (the scripts'
/// tables, the HUD's overlays) cost as much to free as to make.
struct Graveyard;

impl Graveyard {
    fn bury(parts: impl Send + 'static) {
        Self::bury_boxed(Box::new(parts));
    }

    fn bury_boxed(parts: Box<dyn Send>) {
        static TO: std::sync::OnceLock<Mutex<std::sync::mpsc::Sender<Box<dyn Send>>>> = std::sync::OnceLock::new();
        let to = TO.get_or_init(|| {
            let (to, from) = std::sync::mpsc::channel::<Box<dyn Send>>();
            let spawned = std::thread::Builder::new().name("online-race-graveyard".into()).spawn(move || while from.recv().is_ok() {});
            if spawned.is_err() {
                warn!("online race: no thread to free the snapshots on");
            }
            Mutex::new(to)
        });
        // Without the thread (or its channel gone) the parts are freed here.
        if let Ok(to) = to.lock() {
            let _ = to.send(parts);
        }
    }
}

#[derive(Clone)]
pub struct SavedParts {
    race: ssx3_race::race::Race,
    world: ssx3_rider::collide::Dynamics,
    scripts: Option<ssx3_race::scripted::Scripts>,
    ride: RideSaved,
    hud: Option<crate::ui::hud::HudSaved>,
    replay: Option<ssx3_race::game_replay::Replay<Arc<crate::game_replay::Snapshot>, crate::game_replay::Word>>,
    run_stats: Option<(ssx3_rider::trick::RunStats, f32)>,
}

/// The race's packets over the room's socket ([`RACE_CHANNEL`]).
struct Channel(Arc<Mutex<WebRtcSocket>>);

impl session::Packets<PeerId> for Channel {
    fn send(&mut self, to: &PeerId, bytes: Vec<u8>) {
        if let Ok(mut s) = self.0.lock()
            && let Ok(ch) = s.get_channel_mut(RACE_CHANNEL)
        {
            let _ = ch.try_send(bytes.into_boxed_slice(), *to);
        }
    }

    fn receive(&mut self) -> Vec<(PeerId, Vec<u8>)> {
        let Ok(mut s) = self.0.lock() else { return Vec::new() };
        let Ok(ch) = s.get_channel_mut(RACE_CHANNEL) else { return Vec::new() };
        ch.receive().into_iter().map(|(p, b)| (p, b.into_vec())).collect()
    }
}

/// How a race went.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Loading, waiting for the start, or under way.
    Racing,
    /// Over on every machine alike (confirmed): each racer's slot, time
    /// (s) and whether it was projected, fastest first.
    Finished(Vec<(usize, f32, bool)>),
    /// Stopped: why.
    Failed(String),
}

/// A race of the `online` mod ([module docs](self)).
#[derive(Resource)]
pub struct OnlineRace {
    pub round: u32,
    pub event: u8,
    pub spec: RaceSpec,
    pub seats: Seats,
    /// When the ticks may begin: the host's start, on our clock.
    start: Instant,
    socket: Arc<Mutex<WebRtcSocket>>,
    /// Each slot's peer (none: ours).
    peers: Vec<Option<PeerId>>,
    session: Option<RaceSession<Saved, PeerId>>,
    /// The session's statistics as it ended.
    final_stats: Option<Stats>,
    /// The career set aside while the race loads.
    set_aside: Option<crate::save::SetAside>,
    /// The race count as the race was asked for: the race loaded is a
    /// later one.
    asked_in: Option<u32>,
    /// The streaming's state before the start, and for how many ticks it
    /// has stood ([`settled`]).
    settle: (u64, u32),
    /// The autopilot on our rider (`--auto`, T): its own random numbers.
    pilot: Option<ssx3_race::ai::Brain>,
    pilot_rand: ssx3_rider::rand::Rand,
    boost_was: bool,
    /// The tick the race's results were first there (as stepped so far).
    over_at: Option<Frame>,
    pub outcome: Outcome,
    /// Since when the outcome is known.
    pub outcome_at: Option<Instant>,
    netsim: Option<NetSim>,
    /// `SSX3_ONLINE_SYNCTEST=<ticks>`: GGRS's sync test on this machine
    /// alone, every tick rolled back that far.
    synctest: Option<usize>,
    /// The slots handed to the AI, as noticed.
    handed: Vec<bool>,
    /// The last second's report.
    report_at: Instant,
    reported: Stats,
    /// The worst second's rollbacks and the busiest tick's time again.
    pub worst: (u64, Duration),
    /// Things to say on the lobby's panel.
    pub notes: Vec<String>,
    /// `SSX3_ONLINE_CHECKLOG=<file>` (a tool's): each confirmed tick's
    /// checksum groups and pads, for finding where two machines part.
    diag: Option<Diag>,
    prof: Option<Prof>,
}

/// `SSX3_ONLINE_PROFILE=1` (a tool's): what the session's saves, loads
/// and steps cost, by part, logged with each second's report;
/// `=compare` also compares each tick saved again with its first save
/// (the check log's line), logging the first that differs.
#[derive(Default)]
struct Prof(std::collections::BTreeMap<&'static str, (Duration, u64)>, std::collections::BTreeMap<Frame, String>, bool, Option<Instant>);

impl Prof {
    fn time<R>(p: &mut Option<&mut Prof>, label: &'static str, f: impl FnOnce() -> R) -> R {
        let Some(p) = p.as_deref_mut() else { return f() };
        let t = Instant::now();
        let r = f();
        let e = p.0.entry(label).or_default();
        (e.0, e.1) = (e.0 + t.elapsed(), e.1 + 1);
        r
    }

    fn report(&mut self) -> String {
        let s = self.0.iter().map(|(k, (d, n))| format!("{k} {:.3} ms ×{n}", d.as_secs_f64() * 1e3 / (*n).max(1) as f64)).collect::<Vec<_>>().join(", ");
        self.0.clear();
        s
    }
}

/// Each tick's checksum and pads as last stepped, written once confirmed.
struct Diag {
    out: std::io::BufWriter<std::fs::File>,
    ticks: std::collections::BTreeMap<Frame, (String, String)>,
}

impl OnlineRace {
    /// A race set up from the host's start: `at` our clock's ms, `now` its
    /// time now.
    #[allow(clippy::too_many_arguments)]
    pub fn new(round: u32, event: u8, spec: RaceSpec, seats: Seats, at: f64, now: f64, socket: Arc<Mutex<WebRtcSocket>>, peers: Vec<Option<PeerId>>) -> OnlineRace {
        let wait = Duration::from_secs_f64(((at - now) / 1000.0).max(0.0));
        let netsim = std::env::var("SSX3_ONLINE_NETSIM").ok().and_then(|s| NetSim::parse(&s, u64::from(round) * 7919 + seats.me as u64 + 1));
        let synctest = std::env::var("SSX3_ONLINE_SYNCTEST").ok().and_then(|s| s.parse().ok()).filter(|&d: &usize| d > 0);
        let n = seats.riders.len();
        OnlineRace {
            round,
            event,
            spec,
            seats,
            start: Instant::now() + wait,
            socket,
            peers,
            session: None,
            final_stats: None,
            set_aside: None,
            asked_in: None,
            settle: (0, 0),
            pilot: None,
            pilot_rand: ssx3_rider::rand::Rand::default(),
            boost_was: false,
            over_at: None,
            outcome: Outcome::Racing,
            outcome_at: None,
            netsim,
            synctest,
            handed: vec![false; n],
            report_at: Instant::now(),
            reported: Stats::default(),
            worst: (0, Duration::ZERO),
            notes: Vec::new(),
            prof: std::env::var("SSX3_ONLINE_PROFILE").ok().map(|v| Prof(Default::default(), Default::default(), v == "compare", None)),
            diag: std::env::var_os("SSX3_ONLINE_CHECKLOG").and_then(|p| std::fs::File::create(p).ok()).map(|f| Diag { out: std::io::BufWriter::new(f), ticks: Default::default() }),
        }
    }

    /// The session's statistics so far.
    pub fn stats(&self) -> Option<Stats> {
        self.session.as_ref().map(|s| s.stats).or(self.final_stats)
    }

    /// The session under way.
    pub fn running(&self) -> bool {
        self.session.as_ref().is_some_and(RaceSession::running) && self.outcome == Outcome::Racing
    }

    /// Our round trip to the others (ms), the worst.
    pub fn ping(&self) -> Option<u128> {
        let s = self.session.as_ref()?;
        (0..self.peers.len()).filter(|&k| self.peers[k].is_some()).filter_map(|k| s.ping(k).map(|p| p.0)).max()
    }

    /// Our round trip to slot `k`'s player (ms; none for ours, an AI's,
    /// or before the session), for the online panel.
    pub fn slot_ping(&self, k: usize) -> Option<u128> {
        let s = self.session.as_ref()?;
        self.peers.get(k)?.as_ref()?;
        s.ping(k).map(|p| p.0)
    }

    /// The career set aside for the load ([`crate::save::Career::set_aside`]).
    pub fn set_career_aside(&mut self, career: &mut crate::save::Career) {
        if self.set_aside.is_none() {
            self.set_aside = Some(career.set_aside());
        }
    }

    /// The career back, the race loaded (or given up).
    pub fn put_career_back(&mut self, career: &mut crate::save::Career) {
        if let Some(s) = self.set_aside.take() {
            career.put_back(s);
        }
    }

    fn say(&mut self, s: String) {
        info!("online race: {s}");
        self.notes.push(s);
    }

    fn fail(&mut self, why: String) {
        if self.outcome == Outcome::Racing {
            self.say(why.clone());
            self.outcome = Outcome::Failed(why);
            self.outcome_at = Some(Instant::now());
            self.final_stats = self.session.take().map(|s| s.stats).or(self.final_stats);
        }
    }

    /// Our connection to the room lost (its socket's loop ended,
    /// `crate::mods::online`): our race stops here; on the others' machines
    /// our rider is the game's AI's from GGRS's timeout, and their race
    /// goes on.
    pub fn lost(&mut self, why: &str) {
        self.fail(format!("the connection to the room was lost ({why}): the race goes on without us, our rider the AI's"));
    }

    /// A peer's player by name (its seat's), for the panel.
    fn player_of(&self, peer: &PeerId) -> String {
        self.peers.iter().position(|p| p.as_ref() == Some(peer)).and_then(|k| self.seats.riders.get(k)).map_or_else(|| peer.to_string(), |s| s.name.clone())
    }

    /// The session, once the race is loaded and its start is here.
    fn begin(&mut self) -> Result<RaceSession<Saved, PeerId>, String> {
        let settings = Settings {
            input_delay: usize::from(self.spec.input_delay.min(4)),
            max_rollback: usize::from(self.spec.max_rollback),
            desync_every: 60,
            sparse: std::env::var("SSX3_ONLINE_SPARSE").is_ok_and(|v| v == "1"),
        };
        if let Some(d) = self.synctest {
            info!("online race: GGRS's sync test, {} players, every tick rolled back {d} ticks", self.seats.riders.len());
            return RaceSession::sync_test(settings, self.seats.riders.len(), d);
        }
        let players: Vec<session::PlayerType<PeerId>> = self.peers.iter().map(|p| p.map_or(session::PlayerType::Local, session::PlayerType::Remote)).collect();
        if let Some(n) = &self.netsim {
            info!("online race: the network made worse on purpose: {} ms ± {} ms, {:.0} % lost", n.latency, n.jitter, n.loss * 100.0);
        }
        info!("online race: round {}, event {}, {} players (we are slot {}), input delay {}, rollback {} ticks", self.round, self.event, players.len(), self.seats.me, settings.input_delay, settings.max_rollback);
        let socket = session::Socket::new(Channel(self.socket.clone()), self.round, self.netsim);
        RaceSession::p2p(settings, &players, socket)
    }

    /// Our pad for the tick ([`NetPad`]): none while the flow holds the
    /// riders (nothing then to predict wrong), else the keys and pad as
    /// `crate::ride`'s step takes them, or the autopilot's.
    fn pad(&mut self, world: &mut World) -> NetPad {
        let runs = world.get_resource::<GameHud>().is_some_and(GameHud::race_runs);
        let (pad, tricks) = world.get_resource::<crate::ride::PadInput>().map_or_else(Default::default, |p| (p.0, p.1));
        let me = self.seats.me;
        let Some(mut ride) = world.get_resource_mut::<Ride>() else { return NetPad::default() };
        let reset = std::mem::take(&mut ride.reset_asked);
        if !runs || me >= ride.race.racers.len() {
            self.boost_was = pad.boost;
            return NetPad::default();
        }
        if !ride.auto {
            self.pilot = None;
        } else if ride.race.clock >= 0.0 {
            let placed = ride.last.reset.contains(&me) || ride.last.placed.contains(&me);
            if self.pilot.is_none() || placed {
                self.pilot = Some(ssx3_race::ai::Brain::new(&ride.race.course.ai, &ride.race.racers[me].board, me as u32));
            }
        }
        if let Some(p) = self.pilot.as_mut() {
            let (i, t, r) = ssx3_race::race::pilot_input(p, &mut self.pilot_rand, &ride.race, me);
            return NetPad::of(&i, &t, r || reset);
        }
        // `WipeoutRecover` is Square pressed: the boost button's edge.
        let i = Input { recover: pad.boost && !self.boost_was, ..pad };
        self.boost_was = pad.boost;
        NetPad::of(&i, &tricks, reset)
    }
}

/// The game, as the session asks things of it.
struct WorldHost<'a> {
    world: &'a mut World,
    players: usize,
    handed: &'a mut Vec<bool>,
    notes: Vec<String>,
    diag: Option<&'a mut Diag>,
    prof: Option<&'a mut Prof>,
}

impl WorldHost<'_> {
    fn checksum(&self) -> u128 {
        let w = &*self.world;
        let Some(ride) = w.get_resource::<Ride>() else { return 0 };
        let scripts = w.get_resource::<crate::world::WorldScripts>();
        let mut c = Checksum::of(&ride.race, scripts.map(|s| &s.scripts));
        let mut g = Fnv::default();
        if let Some(h) = w.get_resource::<GameHud>() {
            g.debug(&h.flow.states());
        }
        g.u32(u32::from(ride.begun));
        g.debug(&ride.cine.nis.playing());
        c.0[GAME] = g.0;
        c.packed()
    }

    /// A tick's state for the check log: each group's hash, each racer's
    /// place and speed (bits), the random numbers, the flow's state.
    fn diag_line(&self) -> String {
        let w = &*self.world;
        let Some(ride) = w.get_resource::<Ride>() else { return String::new() };
        let scripts = w.get_resource::<crate::world::WorldScripts>();
        let c = Checksum::of(&ride.race, scripts.map(|s| &s.scripts));
        let flow = w.get_resource::<GameHud>().map(|h| format!("{:?}", h.flow.states())).unwrap_or_default();
        let racers: Vec<String> = ride.race.racers.iter().map(|r| format!("{:08x}{:08x}{:08x}/{:08x}", r.board.pos.x.to_bits(), r.board.pos.y.to_bits(), r.board.pos.z.to_bits(), r.board.vel.x.to_bits())).collect();
        let r = &ride.race;
        let h = |v: &dyn std::fmt::Debug| {
            let mut f = Fnv::default();
            f.debug(&v);
            f.0 as u16
        };
        let parts = [h(&r.counting), h(&r.game_racing), h(&r.code_switch_off), h(&r.painter), h(&r.nis_location), h(&r.taken), h(&r.time_limit), h(&r.checkpoint_counts), h(&r.rows), h(&r.relations), h(&r.rival_character), h(&r.actors_on)];
        let boards: Vec<u16> = r.racers.iter().map(|x| h(&x.board)).collect();
        let extra = format!(" b{boards:04x?}");
        format!("{:016x?} t{} c{:08x} rand{:08x?} s{:08x?} p{:04x?} {} | {flow}{extra}", c.0, ride.race.tick, ride.race.clock.to_bits(), ride.race.rand.x, scripts.map(|s| s.scripts.rand.x), parts, racers.join(" "))
    }

    /// The leaver's rider to the game's AI ([module docs](self)).
    fn hand_to_ai(&mut self, k: usize) {
        let Some(mut ride) = self.world.get_resource_mut::<Ride>() else { return };
        let ride = &mut *ride;
        let Some(r) = ride.race.racers.get(k) else { return };
        if !matches!(r.control, ssx3_race::race::Control::Player) {
            return;
        }
        let mut brain = ssx3_race::ai::Brain::new(&ride.race.course.ai, &r.board, k as u32);
        let code = ssx3_rider::rivals::course_code(&ride.world, ride.location);
        brain.set_skill(ssx3_race::ai::DIFFICULTY, code.as_deref().and_then(ssx3_rider::stats::event_index), ride.race.start.kind);
        ride.race.racers[k].control = ssx3_race::race::Control::Ai(Box::new(brain));
        ride.race.path_taken(k);
        if !self.handed[k] {
            self.handed[k] = true;
            // (The panel has it from the session's note, by name.)
            info!("online race: slot {}'s rider handed to the game's AI", k + 1);
        }
    }
}

impl Host for WorldHost<'_> {
    type State = Saved;

    fn save(&mut self, frame: Frame, checksum: bool) -> (Saved, Option<u128>) {
        let sum = checksum.then(|| self.checksum());
        if self.prof.as_ref().is_some_and(|p| p.2) {
            let line = self.diag_line();
            if let Some(p) = self.prof.as_deref_mut() {
                if let Some(was) = p.1.get(&frame).filter(|was| **was != line) {
                    error!("online race: tick {frame} stepped again differs:\n  was {was}\n  now {line}");
                }
                p.1.insert(frame, line);
                if p.1.len() > 64 {
                    p.1.pop_first();
                }
            }
        }
        if self.diag.is_some() {
            let line = self.diag_line();
            if let Some(d) = self.diag.as_deref_mut() {
                d.ticks.entry(frame).or_default().0 = line;
            }
        }
        let w = &*self.world;
        let pr = &mut self.prof;
        let ride = w.resource::<Ride>();
        let c = &ride.cine;
        let race = Prof::time(pr, "save race", || ride.race.clone());
        let world = Prof::time(pr, "save world", || ride.world.dynamics());
        let scripts = Prof::time(pr, "save scripts", || w.get_resource::<crate::world::WorldScripts>().map(|s| s.scripts.saved()));
        let ride_saved = Prof::time(pr, "save ride", || RideSaved {
            begun: ride.begun,
            transition: ride.transition,
            was_resetting: ride.was_resetting,
            prev: ride.prev.clone(),
            prev_inputs: ride.prev_inputs.clone(),
            last: ride.last.clone(),
            shakes: ride.shakes.clone(),
            last_input: ride.last_input,
            camera: ride.camera.clone(),
            cam_prev: ride.cam_prev,
            triggers: ride.triggers.clone(),
            machine_resets: ride.machine_resets.clone(),
            wp_restarts: ride.wp_restarts,
            ai_hidden: ride.ai_hidden,
            race_rng: ride.race_rng,
            sticks: ride.sticks,
            nis: c.nis.clone(),
            acting: c.acting.clone(),
            cuts_seen: c.cuts_seen,
            movie_calls: c.movie_calls.clone(),
            roles: c.roles,
        });
        let saved = Saved(Some(Box::new(SavedParts {
            race,
            world,
            scripts,
            ride: ride_saved,
            hud: Prof::time(pr, "save hud", || w.get_resource::<GameHud>().map(GameHud::rollback_save)),
            replay: Prof::time(pr, "save replay", || w.get_resource::<crate::game_replay::GameReplay>().map(|r| r.replay.clone())),
            run_stats: w.get_resource::<crate::save::Career>().and_then(|c| c.run_stats),
        })));
        (saved, sum)
    }

    fn load(&mut self, s: &Saved, _frame: Frame) {
        let w = &mut *self.world;
        let pr = &mut self.prof;
        if let Some(mut ride) = w.get_resource_mut::<Ride>() {
            let r = &mut *ride;
            Prof::time(pr, "load race", || Graveyard::bury(std::mem::replace(&mut r.race, s.race.clone())));
            Prof::time(pr, "load world", || r.world.set_dynamics(&s.world));
            let d = &s.ride;
            (r.begun, r.transition, r.was_resetting) = (d.begun, d.transition, d.was_resetting);
            r.prev.clone_from(&d.prev);
            r.prev_inputs.clone_from(&d.prev_inputs);
            r.last.clone_from(&d.last);
            r.shakes.clone_from(&d.shakes);
            r.last_input = d.last_input;
            r.camera.clone_from(&d.camera);
            r.cam_prev = d.cam_prev;
            r.triggers.clone_from(&d.triggers);
            r.machine_resets.clone_from(&d.machine_resets);
            (r.wp_restarts, r.ai_hidden, r.race_rng, r.sticks) = (d.wp_restarts, d.ai_hidden, d.race_rng, d.sticks);
            r.cine.nis.clone_from(&d.nis);
            r.cine.acting.clone_from(&d.acting);
            r.cine.cuts_seen = d.cuts_seen;
            r.cine.movie_calls.clone_from(&d.movie_calls);
            r.cine.roles = d.roles;
        }
        if let (Some(mut sc), Some(saved)) = (w.get_resource_mut::<crate::world::WorldScripts>(), s.scripts.as_ref()) {
            Prof::time(pr, "load scripts", || Graveyard::bury(sc.scripts.load_replacing(saved)));
        }
        if let (Some(mut h), Some(saved)) = (w.get_resource_mut::<GameHud>(), s.hud.as_ref()) {
            Prof::time(pr, "load hud", || Graveyard::bury(h.rollback_load(saved)));
        }
        if let (Some(mut r), Some(saved)) = (w.get_resource_mut::<crate::game_replay::GameReplay>(), s.replay.as_ref()) {
            r.replay.clone_from(saved);
        }
        if let Some(mut c) = w.get_resource_mut::<crate::save::Career>() {
            c.run_stats.clone_from(&s.run_stats);
        }
    }

    fn advance(&mut self, frame: Frame, pads: &[(NetPad, InputStatus)], again: bool) {
        if let Some(d) = self.diag.as_deref_mut() {
            d.ticks.entry(frame).or_default().1 = pads.iter().map(|(p, s)| format!("{:?}:{:08x}:{:08x}{:08x}", s, p.bits, p.analog[0], p.analog[1])).collect::<Vec<_>>().join(" ");
        }
        for (k, (_, status)) in pads.iter().enumerate() {
            if *status == InputStatus::Disconnected {
                self.hand_to_ai(k);
            }
        }
        let pads = pads.iter().map(|&(p, status)| if status == InputStatus::Disconnected { NetPad::default() } else { p }).collect();
        self.world.insert_resource(NetTick { pads, players: self.players });
        if again {
            self.world.insert_resource(Resim);
            let world = &mut *self.world;
            Prof::time(&mut self.prof, "step again", || world.run_schedule(OnlineResim));
            self.world.remove_resource::<Resim>();
        } else if let Some(mut g) = self.world.get_resource_mut::<NetGate>() {
            g.go = true;
        }
    }
}

pub struct OnlineRacePlugin;

impl Plugin for OnlineRacePlugin {
    fn build(&self, app: &mut App) {
        // The race's tick as `crate::ride`'s `RaceTick` chains it, the sim's
        // systems alone (no streaming hold: a tick stepped again ran once).
        // Single-threaded: a few systems in a chain, run several times a
        // frame, gain nothing from the task pool but its overhead.
        app.init_schedule(OnlineResim);
        app.edit_schedule(OnlineResim, |s| {
            s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.add_systems(
            OnlineResim,
            (
                crate::nis::load_sound_banks,
                crate::ui::hud::pause,
                (crate::ui::hud::tick, crate::ui::hud::game_state, crate::game_replay::after).chain(),
                (crate::game_replay::tick, crate::ui::hud::engine, crate::ride::step, crate::nis::actors_tick.run_if(crate::ride::riders_tick), crate::ui::hud::race_posts).chain(),
            )
                .chain(),
        )
        .add_systems(FixedPreUpdate, tick.run_if(resource_exists::<OnlineRace>))
        .add_systems(FixedUpdate, (new_tick_begins.before(crate::ride::RaceTick), new_tick_ends.after(crate::ride::RaceTick)).run_if(resource_exists::<OnlineRace>))
        .add_systems(Update, set_aside.run_if(in_state(crate::mode::AppState::Loading)).run_if(resource_exists::<OnlineRace>));
    }
}

/// A new tick's time (`SSX3_ONLINE_PROFILE`): the race's tick systems in
/// `FixedUpdate`, as the session stepped it.
fn new_tick_begins(mut race: ResMut<OnlineRace>, gate: Option<Res<NetGate>>) {
    if let Some(p) = race.prof.as_mut().filter(|_| gate.is_some_and(|g| g.go)) {
        p.3 = Some(Instant::now());
    }
}

fn new_tick_ends(mut race: ResMut<OnlineRace>) {
    if let Some(p) = race.prof.as_mut()
        && let Some(t) = p.3.take()
    {
        let e = p.0.entry("step new").or_default();
        (e.0, e.1) = (e.0 + t.elapsed(), e.1 + 1);
    }
}

/// The session's tick ([module docs](self)): before the race's own.
pub(crate) fn tick(world: &mut World) {
    let Some(mut race) = world.remove_resource::<OnlineRace>() else { return };
    race_tick(&mut race, world);
    world.insert_resource(race);
}

fn race_tick(race: &mut OnlineRace, world: &mut World) {
    if let Some(mut g) = world.get_resource_mut::<NetGate>() {
        g.go = false;
    }
    world.remove_resource::<NetTick>();
    let epoch = world.resource::<crate::mode::RaceEpoch>().0;
    let loaded = race.asked_in.is_some_and(|e| epoch > e) && world.contains_resource::<Ride>() && world.contains_resource::<GameHud>() && *world.resource::<State<crate::mode::AppState>>().get() == crate::mode::AppState::Race;
    if !loaded {
        return;
    }
    // The race over (or stopped): it ticks on alone, the players' riders
    // with no pad.
    if race.outcome != Outcome::Racing {
        world.insert_resource(NetTick { pads: Vec::new(), players: race.seats.riders.len() });
        return;
    }
    // The race is set up: the career back.
    if race.set_aside.is_some() {
        world.resource_scope(|_, mut career: Mut<crate::save::Career>| race.put_career_back(&mut career));
    }
    if race.session.is_none() {
        // The race's sections streamed in before its first tick, by the
        // race camera's eye as its set-up places it: every machine's the
        // same locations, settled ([`settled`]).
        if !settled(race, world) || Instant::now() < race.start {
            return;
        }
        if let Some(mut g) = world.get_resource_mut::<NetGate>() {
            g.frozen = true;
        }
        // A World Circuit heat's AI riders at the host's race difficulty
        // (the load set them up as a new career's), on every machine alike
        // as the session begins.
        if let Some(d) = race.spec.circuit.as_ref().and_then(|c| c.difficulty)
            && let Some(mut ride) = world.get_resource_mut::<Ride>()
        {
            let ride = &mut *ride;
            let code = ssx3_rider::rivals::course_code(&ride.world, ride.location);
            let kind = ride.race.start.kind;
            ride.race.set_ai_skill(u32::from(d), code.as_deref().and_then(ssx3_rider::stats::event_index), kind);
        }
        // `SSX3_ONLINE_AI_SKILL=<0–100>` (a tool's, never the game's: for
        // running a World Circuit event to its final with the autopilot,
        // `docs/online.md`): every AI rider's skill held to it. Every
        // machine of the race must set the same.
        if let Some(cap) = std::env::var("SSX3_ONLINE_AI_SKILL").ok().and_then(|v| v.parse::<f32>().ok())
            && let Some(mut ride) = world.get_resource_mut::<Ride>()
        {
            for r in &mut ride.race.racers {
                if let ssx3_race::race::Control::Ai(brain) = &mut r.control {
                    brain.skill = brain.skill.min(cap);
                }
            }
            warn!("online race: SSX3_ONLINE_AI_SKILL: the AI riders' skill held to {cap} (a tool's)");
        }
        match race.begin() {



            Ok(s) => race.session = Some(s),
            Err(e) => {
                race.fail(format!("the race couldn't start: {e}"));
                return;
            }
        }
    }
    let Some(mut session) = race.session.take() else { return };
    for n in session.poll() {
        match n {
            Note::Running => race.say(format!("everyone's here: the race runs (round {})", race.round)),
            Note::Interrupted(p) => {
                let who = race.player_of(&p);
                race.say(format!("no news from {who} for a while..."));
            }
            Note::Resumed(p) => {
                let who = race.player_of(&p);
                race.say(format!("{who} is back"));
            }
            Note::Disconnected(p, slots) => {
                let who = race.player_of(&p);
                let slots: Vec<String> = slots.iter().map(|s| (s + 1).to_string()).collect();
                race.say(format!("{who} left (slot {}): the game's AI rides on for them", slots.join(", ")));
            }
            Note::Desync { frame, local, remote, group, peer } => {
                let g = group.map_or("?", |g| GROUPS[g]);
                error!("online race: out of step with {peer} at tick {frame}: the {g} group differs (ours {local:032x}, theirs {remote:032x})");
                race.session = Some(session);
                race.fail(format!("the race went out of step with another player at tick {frame} ({g}): ended"));
                return;
            }
        }
    }
    if !session.running() {
        race.session = Some(session);
        return;
    }
    let pad = race.pad(world);
    let players = race.seats.riders.len();
    let mut host = WorldHost { world, players, handed: &mut race.handed, notes: Vec::new(), diag: race.diag.as_mut(), prof: race.prof.as_mut() };
    let pads = if race.synctest.is_some() { vec![pad; players] } else { vec![pad] };
    let t = Instant::now();
    let rollbacks = session.stats.rollbacks;
    let step = session.step(&pads, &mut host);
    let spent = t.elapsed();
    let notes = std::mem::take(&mut host.notes);
    for n in notes {
        race.say(n);
    }
    match step {
        Ok(Step::Stepped(_)) | Ok(Step::Wait) => {}
        Err(e) => {
            race.session = Some(session);
            race.fail(format!("the race's session failed: {e}"));
            return;
        }
    }
    race.worst.1 = race.worst.1.max(spent);
    if let Some(d) = race.diag.as_mut() {
        use std::io::Write;
        let confirmed = session.confirmed();
        while let Some(e) = d.ticks.first_entry() {
            if *e.key() > confirmed {
                break;
            }
            let (f, (state, pads)) = e.remove_entry();
            let _ = writeln!(d.out, "{f} {state} || {pads}");
        }
    }
    // Once a second: what the rollbacks cost.
    if race.report_at.elapsed() >= Duration::from_secs(1) {
        let s = session.stats.since(&race.reported);
        race.worst.0 = race.worst.0.max(s.rollbacks);
        info!("online race: last second: {s}; frame {} confirmed {}; ping {:?} ms", session.current(), session.confirmed(), (0..players).filter(|&k| k != race.seats.me).filter_map(|k| session.ping(k)).collect::<Vec<_>>());
        if let Some(p) = race.prof.as_mut() {
            info!("online race: costs: {}", p.report());
        }
        race.reported = session.stats;
        race.report_at = Instant::now();
    }
    // The race over (its results there) on a tick every pad of is in: the
    // same on every machine. The session ends; the results stand.
    // The results as the game took them at the finish that ended the race
    // (`Race::taken`: the projected times of that tick).
    let results = world.get_resource::<Ride>().and_then(|r| r.race.taken.clone().or_else(|| r.race.results()));
    // The tick they were seen at, seen again after each rollback: a
    // correction can move the finish later, and the results taken on a
    // tick still predicted would be this machine's alone. Once that tick is
    // confirmed the finish lies in what every machine has stepped alike.
    let now = session.current() - 1;
    let rolled_back = session.stats.rollbacks != rollbacks;
    match (&results, race.over_at) {
        (Some(_), None) => race.over_at = Some(now),
        (Some(_), Some(_)) if rolled_back => race.over_at = Some(now),
        (None, Some(_)) => race.over_at = None,
        _ => {}
    }
    if let (Some(r), Some(at)) = (results, race.over_at)
        && session.confirmed() >= at
    {
        info!("online race: over at tick {at} (confirmed {}): {}", session.confirmed(), r.iter().map(|&(k, t, p)| format!("slot {k} {t:.2}{}", if p { "*" } else { "" })).collect::<Vec<_>>().join(", "));
        info!("online race: the whole race: {}; the deepest second {} rollbacks, the busiest tick {:.2} ms; rollbacks by depth: {}", session.stats, race.worst.0, race.worst.1.as_secs_f64() * 1e3, session.stats.depths());
        race.outcome = Outcome::Finished(r);
        race.final_stats = Some(session.stats);
        race.outcome_at = Some(Instant::now());
        // The race's own systems tick on alone from here.
        world.remove_resource::<NetGate>();
        return;
    }
    race.session = Some(session);
}

/// The streaming settled before the session starts: the race camera made
/// (its eye drives the streaming), then no load pending and the locations
/// loaded unchanged for two seconds.
fn settled(race: &mut OnlineRace, world: &mut World) -> bool {
    if world.get_resource::<Ride>().is_some_and(|r| r.camera.is_none()) {
        let chosen = world.get_resource::<crate::ride::CameraChoices>().map_or(ssx3_race::camera::MID.id, |c| c.0.0[0]);
        world.resource_scope(|world, mut clock: Mut<crate::rand_clock::RandClock>| {
            if let Some(mut ride) = world.get_resource_mut::<Ride>() {
                crate::ride::step_camera(&mut ride, true, true, chosen, &mut clock.0);
            }
        });
    }
    let Some(s) = world.get_resource::<crate::world::stream::WorldStream>() else { return true };
    let mut h = Fnv::default();
    h.debug(&s.roots);
    h.debug(&(s.held, s.blocking, s.streaming.blocking()));
    let quiet = !s.held && !s.blocking && !s.streaming.blocking();
    if race.settle.0 == h.0 && quiet {
        race.settle.1 += 1;
    } else {
        race.settle = (h.0, 0);
    }
    race.settle.1 >= 120
}

/// The career set aside as the race loads (the race before it gone, with
/// what it kept in the career: `crate::save`'s `persist`), back once loaded
/// ([`race_tick`]).
fn set_aside(mut race: ResMut<OnlineRace>, mut career: ResMut<crate::save::Career>) {
    if race.asked_in.is_some() && race.outcome == Outcome::Racing && race.session.is_none() {
        race.set_career_aside(&mut career);
    }
}

/// This machine's player's career's rivalries in a race together
/// ([`Ride::career_rivalries`]), made the first time they're asked for (the
/// career back from the load): the profile's (a new career's without
/// one), decayed for the player's character as the game's set-up decays
/// the riders' (`aggression_decay`; told nothing, as there).
/// `SSX3_ONLINE_RIVALRY=<points>` (a tool's, for the evidence) sets every
/// record of the player's character to those points first (the level
/// points ÷ 5, a rival from level 2).
fn career_rivalries<'a>(ride: &'a mut Ride, career: &crate::save::Career) -> &'a mut ssx3_rider::rivals::Relations {
    let character = ride.race.racers.get(ride.you).map_or(4, |r| r.board.character).min(9);
    ride.career_rivalries.get_or_insert_with(|| {
        let mut rel = ssx3_rider::rivals::Relations::default();
        if let Some(bank) = career.rivalries() {
            rel.banks[0] = bank;
        }
        if let Some(p) = std::env::var("SSX3_ONLINE_RIVALRY").ok().and_then(|v| v.parse::<i8>().ok()) {
            for (other, r) in rel.banks[0][character].iter_mut().enumerate() {
                if other != character {
                    *r = ssx3_rider::rivals::Rivalry { relation: if p / 5 >= 2 { 3 } else { r.relation }, level: p / 5, points: p };
                }
            }
        }
        rel.decay(&[(0, character)]);
        Box::new(rel)
    })
}

/// The career's side of the race's knocks in a race together (`docs/online.md`,
/// *The rivals' messages*): each knock this machine's player gave this
/// step (`Ride::you`, the hitter: `aggression_tally`'s player 1) tallied
/// on its career's rivalries as the game tallies it, kept for a knock on
/// an AI rider and not for one on another player's (the tally made on a
/// copy). What `msg_aggression` is told: the knocked character and its
/// points, for each record risen a level.
pub(crate) fn online_tallies(ride: &mut Ride, career: &crate::save::Career) -> Vec<(usize, i32)> {
    let me = ride.you;
    let knocks: Vec<(usize, bool, u8)> = ride
        .last
        .knocks
        .iter()
        .filter(|k| k.by == me && k.rider != me)
        .filter_map(|k| {
            let r = ride.race.racers.get(k.rider)?;
            Some((r.board.character, matches!(r.control, ssx3_race::race::Control::Player), u8::from(k.crashed) + 2 * u8::from(k.punch)))
        })
        .collect();
    if knocks.is_empty() {
        return Vec::new();
    }
    let character = ride.race.racers.get(me).map_or(4, |r| r.board.character).min(9);
    tally_knocks(career_rivalries(ride, career), character, &knocks)
}

/// [`online_tallies`]'s rule: `knocks` (the knocked character, whether a
/// player rides it, the knock's kind) by the player on `character`,
/// tallied on bank 0's records (kept only for the AI's riders); what
/// `msg_aggression` is told.
fn tally_knocks(rel: &mut ssx3_rider::rivals::Relations, character: usize, knocks: &[(usize, bool, u8)]) -> Vec<(usize, i32)> {
    let mut told = Vec::new();
    for &(knocked, human, kind) in knocks {
        let rose = if human { rel.clone().tally((0, character), knocked, kind) } else { rel.tally((0, character), knocked, kind) };
        if let Some(points) = rose {
            told.push((knocked, points));
        }
    }
    told
}

/// The finish's `aggression_decay` on the career's side in a race together:
/// the player's character's records, what `msg_aggression` is told.
pub(crate) fn online_decay(ride: &mut Ride, career: &crate::save::Career) -> Vec<(usize, i32)> {
    let character = ride.race.racers.get(ride.you).map_or(4, |r| r.board.character).min(9);
    career_rivalries(ride, career).decay(&[(0, character)])
}

/// A race set up: its resources in, the career set aside, the load asked
/// for. With the mod off nothing calls this.
pub fn enter(commands: &mut Commands, race: OnlineRace, setup: crate::mode::RaceSetup) {
    commands.insert_resource(race.seats.clone());
    commands.insert_resource(NetGate::default());
    commands.insert_resource(race);
    commands.queue(|world: &mut World| {
        if let Some(mut race) = world.remove_resource::<OnlineRace>() {
            race.asked_in = Some(world.resource::<crate::mode::RaceEpoch>().0);
            world.insert_resource(race);
        }
    });
    commands.insert_resource(setup);
    crate::mode::RaceLeave::ask(commands, crate::ui::loadscreen::Loading::to_race);
}

/// A race's resources taken down (the round over), the career back if the
/// load never came.
pub fn leave(commands: &mut Commands) {
    commands.queue(|world: &mut World| {
        if let Some(mut race) = world.remove_resource::<OnlineRace>()
            && let Some(mut career) = world.get_resource_mut::<crate::save::Career>()
        {
            race.put_career_back(&mut career);
        }
        world.remove_resource::<Seats>();
        world.remove_resource::<NetGate>();
        world.remove_resource::<NetTick>();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_knock_on_a_player_is_told_but_not_kept() {
        use ssx3_rider::rivals::{Relations, Rivalry};
        let (zoe, mac) = (4, 3);
        let mut rel = Relations::default();
        rel.banks[0][zoe][mac] = Rivalry { relation: 3, level: 3, points: 19 };
        let before = rel.clone();
        // A bump that wobbles Mac, ridden by another player: told (the
        // level would rise to 4 at 20 points), the career's record as it
        // was.
        assert_eq!(tally_knocks(&mut rel, zoe, &[(mac, true, 0)]), [(mac, 20)]);
        assert_eq!(rel, before);
        // The same on an AI rider: told and kept.
        assert_eq!(tally_knocks(&mut rel, zoe, &[(mac, false, 0)]), [(mac, 20)]);
        assert_eq!(rel.banks[0][zoe][mac], Rivalry { relation: 3, level: 4, points: 20 });
        // No level risen, nothing told.
        assert!(tally_knocks(&mut rel, zoe, &[(mac, false, 0)]).is_empty());
    }

    #[test]
    fn the_players_take_the_first_slots() {
        let mut seats = Seats { riders: vec![Seat { name: "A".into(), rider: "zoe".into(), worn: None }, Seat { name: "B".into(), rider: "mac".into(), worn: Some(vec![1]) }], me: 1, circuit: None };
        let quick: Vec<String> = ["psymon", "kaori", "moby", "elise", "griff", "viggo"].iter().map(|s| s.to_string()).collect();
        assert_eq!(seats.seat(quick.clone()), ["zoe", "mac", "kaori", "moby", "elise", "griff"]);
        // A World Circuit heat: the room's AI riders.
        let ai: Vec<String> = ["moby", "elise", "nate", "kaori"].iter().map(|s| s.to_string()).collect();
        seats.circuit = Some(HeatSeats { heat: 2, ai });
        assert_eq!(seats.seat(quick), ["zoe", "mac", "moby", "elise", "nate", "kaori"]);
        // The screens' names: the players' before their riders'.
        let mut names: Vec<String> = ["Zoe", "Mac", "Moby", "Elise", "Nate", "Kaori"].iter().map(|s| s.to_string()).collect();
        player_names(&mut names, &seats);
        assert_eq!(names, ["A (Zoe)", "B (Mac)", "Moby", "Elise", "Nate", "Kaori"]);
    }
}
