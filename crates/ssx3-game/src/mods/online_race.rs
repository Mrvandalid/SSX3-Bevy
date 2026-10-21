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
//!
//! **Taking a rider back** (`docs/online.md`, *Taking a rider back*). Every
//! machine keeps the race's pads tick by tick as it stepped them
//! ([`PadLog`]). A player back mid-race is told by the host to follow the
//! race ([`OnlineRace::follow`]): it loads the race as the others did and
//! steps it from its first tick with the confirmed pads the host sends
//! ([`OnlineRace::pads_out`]), many ticks a frame (stepped again: no
//! sounds) until it is near the newest, then one a tick: it watches the
//! race exactly. Caught up, the host names a tick ahead ([`Handover`]):
//! every machine steps the old session until every pad before that tick
//! is confirmed, puts back the state it saved at that tick (the confirmed
//! one, re-saved by any rollback) and begins a new session there among the
//! players then in the race, the one back with them; the follower begins
//! it at the same tick, its state stepped from the same pads. At the new
//! session's first tick each of its slots whose rider is the AI's (handed
//! over when its player left) is its player's again: the state and the
//! session's slots alike on every machine, so the handover is too.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use matchbox_socket::{PeerId, WebRtcSocket};
use ssx3_online::msg::RaceSpec;
use ssx3_online::netpad::NetPad;
use ssx3_online::netsim::NetSim;
use ssx3_online::padlog::PadLog;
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
#[derive(Clone, serde::Serialize, serde::Deserialize)]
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

#[derive(Clone, serde::Serialize, serde::Deserialize)]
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

/// A player following the race to take its rider back, whom we serve
/// ([`OnlineRace::pads_out`]): its peer, the race's state ([`Serve`]) and
/// the next tick's pads to send.
struct Feed {
    key: ssx3_online::lobby::PeerKey,
    slot: usize,
    sent: usize,
    /// The handover's tick: the pads before it are all it needs.
    until: usize,
    serve: Serve,
}

/// What we serve a follower ([`OnlineRace::state_asked`]).
enum Serve {
    /// Nothing asked yet (its race loading).
    Waiting,
    /// The pads from tick 0: it follows the race from its first tick.
    Pads,
    /// The race's state at tick `at` (the next to save as it was asked),
    /// sent once every pad before it is confirmed: as last saved there,
    /// with its checksum.
    Wanted { at: Frame, stash: Option<(Saved, u128)> },
    /// Written, being deflated on a thread.
    Packing { at: Frame, from: Mutex<std::sync::mpsc::Receiver<Vec<u8>>> },
    /// Its parts going out, `next` the next one's index.
    /// (`last`: when the last went.)
    Sending { at: Frame, bytes: Vec<u8>, next: usize, last: Instant },
    /// Sent: the pads from its tick follow.
    Sent,
}

/// Our following of the race ([`OnlineRace::follow`]): the next tick to
/// step, whether we said we have caught up, the race's state as it comes
/// ([`Catch`]), and when each step of catching up came (for the log).
struct Follow {
    next: Frame,
    told: bool,
    catch: Catch,
    times: CatchTimes,
}

/// The race's state as a follower gets it (`docs/online.md`, *Taking a
/// rider back*).
enum Catch {
    /// To ask the race's server for it (`asked`: when we last did).
    Ask { asked: Option<Instant> },
    /// Its parts coming in (`last`: when the last one came).
    Receiving { inc: ssx3_online::statewire::Incoming, last: Instant },
    /// Stepping the race with the pads: from the state put back, or from
    /// tick 0 (`SSX3_ONLINE_CATCHUP=replay`, a tool's: the old way, to
    /// compare).
    Stepping,
}

/// When the steps of catching up came, for the log: the word to take our
/// rider back, the race ready to step, the first part of the state in,
/// the state put back (and its size, its tick), caught up.
#[derive(Default)]
struct CatchTimes {
    told: Option<Instant>,
    ready: Option<Instant>,
    first_part: Option<Instant>,
    restored: Option<(Instant, usize, Frame)>,
}

/// A follower's ask for the state or its parts not coming for this long:
/// asked again (s).
const STATE_RETRY: f64 = 8.0;
/// The state's parts sent a frame (16 KB each).
const STATE_PARTS_A_FRAME: usize = 4;

/// `SSX3_ONLINE_STATE_EVERY=<ms>` (a tool's): the state's parts sent one
/// each that long instead, so a test can cut a transfer short.
fn state_every() -> Option<f64> {
    static EVERY: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    *EVERY.get_or_init(|| std::env::var("SSX3_ONLINE_STATE_EVERY").ok().and_then(|v| v.parse().ok()).filter(|&ms: &f64| ms > 0.0))
}

/// A new session to begin at tick `at` ([module docs](self)): its
/// generation, its slots (each its peer; none ours), the state saved at
/// that tick once there, whether the race's server said it holds
/// (every player of it able to begin there), and the server that proposed
/// it (none: us).
pub struct Handover {
    at: Frame,
    generation: u8,
    slots: Vec<(usize, Option<PeerId>)>,
    stash: Option<Saved>,
    committed: bool,
    from: Option<ssx3_online::lobby::PeerKey>,
}

/// Ticks from the newest pads within which a follower counts as caught up.
const CAUGHT_UP: Frame = 20;
/// How long a frame of catching up may step ticks again (ms).
const CATCH_UP_BUDGET: f64 = 10.0;
/// A handover not confirmed this many ticks past its tick: dropped.
const HANDOVER_STALE: Frame = 600;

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
    /// The first tick this machine's session stepped, and when (ms since
    /// 1970 on this machine's clock, logged): the same tick everywhere.
    first_tick: Option<(Frame, u128)>,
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
    /// checksum groups and pads, for finding where two machines part (a
    /// round after the first to `<file>.<round>`).
    diag: Option<Diag>,
    prof: Option<Prof>,
    /// The race's pads as stepped, tick by tick, and the last tick whose
    /// pads are confirmed and stepped as such.
    log: PadLog,
    final_upto: Frame,
    /// Players following the race, whom we send its pads.
    feeds: Vec<Feed>,
    /// Following the race ourselves, to take our rider back.
    follow: Option<Follow>,
    /// A new session to begin ([`Handover`]), the session's generation,
    /// and its first tick with its slots (each one's rider back with its
    /// player there, if the AI's).
    handover: Option<Handover>,
    generation: u8,
    back: (Frame, Vec<usize>),
    /// The race set up for the session (the streaming settled, the AI's
    /// skills).
    prepared: bool,
    /// The start's check ([`START_GROUPS`]): our race's start sums once it
    /// is set up, for `crate::mods::online` to send to every other seated
    /// player; ours kept until checked, each slot's heard, and since when
    /// we wait for them.
    pub start_out: Option<Vec<u64>>,
    start_ours: Option<Vec<u64>>,
    start_sums: Vec<Option<Vec<u64>>>,
    start_since: Option<Instant>,
    /// Caught up with the race we follow (the tick): for its server to
    /// hear.
    pub caught_up: Option<Frame>,
    /// Following: the race's server (whom we ask for its state and tell
    /// we have caught up), and our ask for its state (whether the state,
    /// else the pads from tick 0) for `crate::mods::online` to send.
    pub server: Option<ssx3_online::lobby::PeerKey>,
    pub state_ask: Option<bool>,
    /// The game's data hash (`ssx3_online::data_hash`), the race's state's
    /// header carries and checks.
    pub data_hash: u64,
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
            first_tick: None,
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
            diag: std::env::var("SSX3_ONLINE_CHECKLOG").ok().and_then(|p| std::fs::File::create(if round > 1 { format!("{p}.{round}") } else { p }).ok()).map(|f| Diag { out: std::io::BufWriter::new(f), ticks: Default::default() }),
            log: PadLog::new(n),
            final_upto: -1,
            feeds: Vec::new(),
            follow: None,
            handover: None,
            generation: 0,
            back: (0, Vec::new()),
            prepared: false,
            start_out: None,
            start_ours: None,
            start_sums: Vec::new(),
            start_since: None,
            caught_up: None,
            server: None,
            state_ask: None,
            data_hash: 0,
        }
    }

    /// A race under way followed to take our rider (`seats.me`) back
    /// ([module docs](self)): its state at a recent tick asked of its
    /// server (`server`), then stepped on with the pads it sends.
    pub fn follow(round: u32, event: u8, spec: RaceSpec, seats: Seats, now: f64, socket: Arc<Mutex<WebRtcSocket>>, server: ssx3_online::lobby::PeerKey) -> OnlineRace {
        let n = seats.riders.len();
        let mut race = OnlineRace::new(round, event, spec, seats, now, now, socket, vec![None; n]);
        race.follow = Some(Follow { next: 0, told: false, catch: Catch::Ask { asked: None }, times: CatchTimes { told: Some(Instant::now()), ..default() } });
        race.server = Some(server);
        race
    }

    /// Following the race (not yet in its session).
    pub fn following(&self) -> bool {
        self.follow.is_some()
    }

    /// The server's pads for the race we follow, from tick `from`.
    pub fn pads_in(&mut self, from: u32, data: &[u8]) {
        // The pads after the race's state may come before it is put back:
        // the ticks before them are the state's.
        if self.follow.as_ref().is_some_and(|f| !matches!(f.catch, Catch::Stepping)) {
            self.log.start_at(from as usize);
        }
        if let Err(e) = self.log.decode_into(from as usize, data) {
            warn!("online race: the pads from tick {from}: {e}");
        }
    }

    /// A part of the race's state for the race we follow (its server's
    /// answer to our ask): a newer tick's parts start it afresh; parts
    /// once it is put back are stale.
    pub fn state_in(&mut self, tick: u32, total: u32, offset: u32, data: &[u8]) {
        let Some(f) = self.follow.as_mut() else { return };
        let fresh = match &f.catch {
            Catch::Ask { .. } => true,
            Catch::Receiving { inc, .. } => tick > inc.tick,
            Catch::Stepping => return,
        };
        if fresh {
            match ssx3_online::statewire::Incoming::new(self.round, tick, total) {
                Ok(inc) => f.catch = Catch::Receiving { inc, last: Instant::now() },
                Err(e) => {
                    warn!("online race: the race's state of tick {tick}: {e}");
                    return;
                }
            }
            f.times.first_part.get_or_insert_with(Instant::now);
        }
        if let Catch::Receiving { inc, last } = &mut f.catch
            && inc.tick == tick
        {
            match inc.add(offset, data) {
                Ok(()) => *last = Instant::now(),
                Err(e) => warn!("online race: a part of the race's state: {e}"),
            }
        }
    }

    /// Following: how far we are, for the screen ("the race's state: 45 %
    /// (90 of 200 KB)", "catching up: tick 9,000 of 9,240").
    pub fn catch_up_line(&self) -> Option<String> {
        let f = self.follow.as_ref()?;
        Some(match &f.catch {
            Catch::Ask { .. } if !self.prepared => "taking our rider back: loading the race".into(),
            Catch::Ask { .. } => "taking our rider back: asking for the race's state".into(),
            Catch::Receiving { inc, .. } => format!("taking our rider back: the race's state {:.0} % ({} of {} KB)", inc.got() as f64 * 100.0 / f64::from(inc.total.max(1)), inc.got() / 1024, inc.total / 1024),
            Catch::Stepping if self.handover.is_some() => format!("taking our rider back: caught up, the rider ours at tick {}", self.handover.as_ref().map_or(0, |h| h.at)),
            Catch::Stepping => format!("taking our rider back: catching up, tick {} of {}", f.next, self.log.len()),
        })
    }

    /// A player following the race (`key`), told to take its rider back:
    /// we serve it once it asks ([`Self::state_asked`]).
    pub fn add_feed(&mut self, key: ssx3_online::lobby::PeerKey, slot: usize) {
        if !self.feeds.iter().any(|f| f.key == key) {
            self.feeds.push(Feed { key, slot, sent: 0, until: usize::MAX, serve: Serve::Waiting });
        }
    }

    /// A follower's ask (`key`): the race's state at the next tick to save
    /// (`state`), its pads after it; else the pads from tick 0. Asked
    /// again (a transfer failed or stalled), served afresh.
    pub fn state_asked(&mut self, key: ssx3_online::lobby::PeerKey, state: bool) {
        let at = self.session.as_ref().map_or(0, |s| s.current()) + 1;
        let Some(f) = self.feeds.iter_mut().find(|f| f.key == key) else { return };
        (f.serve, f.sent) = if state { (Serve::Wanted { at, stash: None }, at as usize) } else { (Serve::Pads, 0) };
        info!("online race: {}: serving the follower of slot {} ({})", if state { "the race's state asked for" } else { "the pads from tick 0 asked for" }, f.slot + 1, if state { format!("the state at tick {at}") } else { "from tick 0".into() });
    }

    /// The slot of a player following the race (`key`), whom we feed.
    pub fn feed_slot(&self, key: ssx3_online::lobby::PeerKey) -> Option<usize> {
        self.feeds.iter().find(|f| f.key == key).map(|f| f.slot)
    }

    /// Slot `k`'s rider the AI's (its player gone).
    pub fn handed(&self, k: usize) -> bool {
        self.handed.get(k).copied().unwrap_or(false)
    }

    /// Slot `k`'s peer (none: ours, or an AI rider's).
    pub fn peer(&self, k: usize) -> Option<PeerId> {
        self.peers.get(k).copied().flatten()
    }

    /// The session's generation (0 the first; one more each time it begins
    /// again), and whether a new one is to begin.
    pub fn generation(&self) -> u8 {
        self.generation
    }

    pub fn handing_over(&self) -> bool {
        self.handover.is_some()
    }

    /// What goes to each player following the race: the race's state's
    /// parts (a few a frame), then the pads confirmed since last sent (a
    /// few chunks a frame).
    pub fn pads_out(&mut self) -> Vec<(ssx3_online::lobby::PeerKey, ssx3_online::msg::Message)> {
        let mut out = Vec::new();
        let confirmed = (self.final_upto + 1).max(0) as usize;
        self.feeds.retain(|f| f.sent < f.until);
        for f in &mut self.feeds {
            if let Serve::Packing { at, from } = &f.serve {
                match from.lock().map_err(|_| std::sync::mpsc::TryRecvError::Disconnected).and_then(|r| r.try_recv()) {
                    Ok(bytes) => {
                        info!("online race: the race's state at tick {at} for slot {}: {} KB to send", f.slot + 1, bytes.len() / 1024);
                        f.serve = Serve::Sending { at: *at, bytes, next: 0, last: Instant::now() };
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => f.serve = Serve::Waiting,
                }
            }
            if let Serve::Sending { at, bytes, next, last } = &mut f.serve {
                let parts: Vec<(u32, &[u8])> = ssx3_online::statewire::parts(bytes).collect();
                // `SSX3_ONLINE_STATE_EVERY=<ms>` (a tool's): one part each
                // that long, for a transfer slow enough to cut short.
                let n = match state_every() {
                    Some(ms) if last.elapsed().as_secs_f64() * 1e3 < ms => 0,
                    Some(_) => 1,
                    None => STATE_PARTS_A_FRAME,
                };
                if n > 0 {
                    *last = Instant::now();
                }
                for &(offset, data) in parts.iter().skip(*next).take(n) {
                    out.push((f.key, ssx3_online::msg::Message::StateChunk { round: self.round, tick: *at as u32, total: bytes.len() as u32, offset, data: data.to_vec() }));
                    *next += 1;
                }
                if *next >= parts.len() {
                    f.serve = Serve::Sent;
                }
            }
            if !matches!(f.serve, Serve::Pads | Serve::Sent) {
                continue;
            }
            let upto = confirmed.min(f.until).min(self.log.len());
            for _ in 0..8 {
                if f.sent >= upto {
                    break;
                }
                let n = (upto - f.sent).min(ssx3_online::padlog::CHUNK);
                let data = self.log.encode(f.sent, f.sent + n);
                out.push((f.key, ssx3_online::msg::Message::Pads { round: self.round, from: f.sent as u32, data }));
                f.sent += n;
            }
        }
        out
    }

    /// The tick the race is at (the session's next, or the follower's).
    pub fn tick_now(&self) -> Frame {
        match (&self.session, &self.follow) {
            (Some(s), _) => s.current(),
            (None, Some(f)) => f.next,
            _ => 0,
        }
    }

    /// The slots in the race's session now (a slot handed to the AI isn't).
    pub fn live_slots(&self) -> Vec<usize> {
        (0..self.seats.riders.len()).filter(|&k| !self.handed[k]).collect()
    }

    /// The race's server's proposal: a new session from tick `at`
    /// ([`Handover`]) among `slots`, to hold once the server says so
    /// ([`Self::confirm_handover`]). Whether we can: not if this machine
    /// has saved that tick already (stepped past it).
    pub fn schedule_handover(&mut self, at: Frame, generation: u8, slots: Vec<(usize, Option<PeerId>)>, from: Option<ssx3_online::lobby::PeerKey>) -> bool {
        if self.outcome != Outcome::Racing || generation <= self.generation {
            return false;
        }
        if let Some(s) = &self.session
            && s.current() > at
        {
            info!("online race: a handover at tick {at} proposed, but this machine is past it (tick {})", s.current());
            return false;
        }
        if self.follow.as_ref().is_some_and(|f| f.next > at || !matches!(f.catch, Catch::Stepping)) {
            info!("online race: a handover at tick {at} proposed, but we haven't the race up to it");
            return false;
        }
        if !slots.iter().any(|(k, p)| *k == self.seats.me && p.is_none()) {
            self.fail(format!("the race's session begins again at tick {at} without us: ended"));
            return false;
        }
        info!("online race: a handover at tick {at} proposed (generation {generation})");
        self.handover = Some(Handover { at, generation, slots, stash: None, committed: false, from });
        true
    }

    /// A handover proposed by a server that has left (`connected` says
    /// who is still here) before it said it holds: dropped, for the next
    /// server to propose another ([`Self::server_gone`]).
    pub fn drop_orphan_handover(&mut self, connected: impl Fn(ssx3_online::lobby::PeerKey) -> bool) {
        if let Some(h) = self.handover.as_ref().filter(|h| !h.committed && h.from.is_some_and(|k| !connected(k))) {
            info!("online race: the handover at tick {} proposed by a player who left: dropped", h.at);
            self.handover = None;
        }
    }

    /// Following: our server left the room (`docs/online.md`, *Taking a
    /// rider back*): `next` serves us now. The transfer starts again from
    /// it (the state asked afresh, our word that we have caught up told
    /// again), and a handover the old server proposed but never said holds
    /// is dropped.
    pub fn server_gone(&mut self, next: ssx3_online::lobby::PeerKey) {
        let Some(f) = self.follow.as_mut() else { return };
        let old = self.server.replace(next);
        f.catch = Catch::Ask { asked: None };
        f.told = false;
        self.caught_up = None;
        self.state_ask = None;
        if self.handover.as_ref().is_some_and(|h| !h.committed) {
            self.handover = None;
        }
        let line = format!("the race's server left: asking the next ({next:x}) for its state");
        info!("online race: our server {:x} left: {line}", old.unwrap_or(0));
        self.say(line);
    }

    /// The server's word on the handover proposed (`generation`): it holds
    /// (`go`: every player of it can begin there), or is off.
    pub fn confirm_handover(&mut self, generation: u8, go: bool) {
        let Some(h) = self.handover.as_mut().filter(|h| h.generation == generation) else { return };
        if go {
            h.committed = true;
            let at = h.at;
            self.say(format!("the race's session begins again at tick {at}: a player takes its rider back"));
        } else {
            info!("online race: the handover at tick {} is off", h.at);
            self.handover = None;
        }
    }

    /// The session's statistics so far.
    pub fn stats(&self) -> Option<Stats> {
        self.session.as_ref().map(|s| s.stats).or(self.final_stats)
    }

    /// Waiting for every player: the race loaded here, its first tick not
    /// stepped yet (the shared start's moment not reached, or some
    /// player's machine still loading, settling or not in the session).
    /// No tick of the race runs meanwhile ([`NetGate`]): every machine
    /// steps the race from the same first tick. The panel says so.
    pub fn waiting(&self) -> bool {
        self.outcome == Outcome::Racing && self.follow.is_none() && self.first_tick.is_none()
    }

    /// The session under way.
    pub fn running(&self) -> bool {
        self.session.as_ref().is_some_and(RaceSession::running) && self.outcome == Outcome::Racing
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

    /// Slot `k`'s player's start sums heard (`Message::StartSum`).
    pub fn start_in(&mut self, k: usize, sums: Vec<u64>) {
        if self.start_sums.len() <= k {
            self.start_sums.resize(k + 1, None);
        }
        self.start_sums[k] = Some(sums);
    }

    /// The start's check before the session begins: true once every other
    /// seated player's start sums are heard and equal to ours (or none came
    /// in [`START_WAIT`]); a start that differs is refused, the group named,
    /// and the race not raced (the round ends as on a desync).
    fn start_checked(&mut self) -> bool {
        let Some(ours) = self.start_ours.clone() else { return true };
        for (k, theirs) in self.start_sums.iter().enumerate() {
            let Some(theirs) = theirs.as_ref().filter(|t| **t != ours) else { continue };
            let group = ours.iter().zip(theirs).position(|(a, b)| a != b).map_or("the groups' count", start_group);
            let who = self.seats.riders.get(k).map_or_else(|| format!("slot {}", k + 1), |s| s.name.clone());
            error!("online race: our race's start differs from {who}'s in the {group} group (ours {ours:016x?}, theirs {theirs:016x?})");
            self.fail(format!("the race's start differs from {who}'s ({group}): not raced"));
            return false;
        }
        let missing: Vec<usize> = (0..self.peers.len()).filter(|&k| self.peers[k].is_some() && self.start_sums.get(k).is_none_or(Option::is_none)).collect();
        if !missing.is_empty() {
            if self.start_since.is_some_and(|t| t.elapsed() < START_WAIT) {
                return false;
            }
            warn!("online race: no start sums from slots {missing:?} in {} s: begun without their check", START_WAIT.as_secs());
        } else {
            info!("online race: round {}: the race's start is every player's (its {} groups alike)", self.round, ours.len());
        }
        self.start_ours = None;
        true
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

    /// The session, once the race is loaded and its start is here; from a
    /// handover's tick among its slots ([`Handover`]).
    fn begin(&mut self) -> Result<RaceSession<Saved, PeerId>, String> {
        let slots: Vec<(usize, Option<PeerId>)> = self.peers.iter().copied().enumerate().collect();
        self.begin_at(0, &slots)
    }

    fn begin_at(&mut self, base: Frame, slots: &[(usize, Option<PeerId>)]) -> Result<RaceSession<Saved, PeerId>, String> {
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
        let players: Vec<(usize, session::PlayerType<PeerId>)> = slots.iter().map(|&(k, p)| (k, p.map_or(session::PlayerType::Local, session::PlayerType::Remote))).collect();
        if let Some(n) = &self.netsim {
            info!("online race: the network made worse on purpose: {} ms ± {} ms, {:.0} % lost", n.latency, n.jitter, n.loss * 100.0);
        }
        info!("online race: round {}, event {}, {} players in slots {:?} from tick {base} (we are slot {}), input delay {}, rollback {} ticks", self.round, self.event, players.len(), slots.iter().map(|s| s.0).collect::<Vec<_>>(), self.seats.me, settings.input_delay, settings.max_rollback);
        // Each session's packets told apart (a new one begun at a tick).
        let tag = self.round ^ u32::from(self.generation) << 24;
        let socket = session::Socket::new(Channel(self.socket.clone()), tag, self.netsim);
        RaceSession::p2p_from(settings, &players, self.seats.riders.len(), base, socket)
    }

    /// Our pad for the tick ([`NetPad`]): none while the flow holds the
    /// riders (nothing then to predict wrong), else the keys and pad as
    /// `crate::ride`'s step takes them, or the autopilot's.
    fn pad(&mut self, world: &mut World) -> NetPad {
        let runs = world.get_resource::<GameHud>().zip(world.get_resource::<Ride>()).is_some_and(|(h, r)| crate::ride::racers_run(h, r));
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

/// The checksum's groups of the race as it stands
/// ([`ssx3_race::checksum`]), the game's lane the flow's states, whether
/// the race has begun, and the cinematics' engine playing and its
/// counters (which pick the cinematics).
fn race_groups(w: &World) -> Option<Checksum> {
    let ride = w.get_resource::<Ride>()?;
    let scripts = w.get_resource::<crate::world::WorldScripts>();
    let mut c = Checksum::of(&ride.race, scripts.map(|s| &s.scripts));
    let mut g = Fnv::default();
    if let Some(h) = w.get_resource::<GameHud>() {
        g.debug(&h.flow.states());
    }
    g.u32(u32::from(ride.begun));
    g.debug(&ride.cine.nis.playing());
    g.debug(&ride.cine.nis.plays);
    c.0[GAME] = g.0;
    Some(c)
}

/// The start's groups: the checksum's ([`ssx3_race::checksum::GROUPS`]),
/// then the cinematics' engine whole (its queues, counters and polls; the
/// movie's cut, an option of the player's, left out) and the racers it
/// drives.
pub const START_GROUPS: [&str; 10] = ["race", "boards", "anims", "tricks", "ai", "places", "scripts", "game", "cinematics", "actors"];

/// The start group `k`'s name.
fn start_group(k: usize) -> &'static str {
    START_GROUPS.get(k).copied().unwrap_or("?")
}

/// The race's start sums ([`START_GROUPS`]): what every machine of a race
/// together compares before its session begins.
fn start_sums(w: &World) -> Vec<u64> {
    let Some(c) = race_groups(w) else { return Vec::new() };
    let mut sums = c.0.to_vec();
    let (mut nis, mut acting) = (Fnv::default(), Fnv::default());
    if let Some(ride) = w.get_resource::<Ride>() {
        let mut engine = ride.cine.nis.clone();
        engine.anamorphic = false;
        nis.debug(&engine);
        acting.debug(&ride.cine.acting);
    }
    sums.extend([nis.0, acting.0]);
    sums
}

/// How long a race's start waits for the other players' start sums.
const START_WAIT: Duration = Duration::from_secs(10);

/// The game, as the session asks things of it.
struct WorldHost<'a> {
    world: &'a mut World,
    players: usize,
    handed: &'a mut Vec<bool>,
    notes: Vec<String>,
    diag: Option<&'a mut Diag>,
    prof: Option<&'a mut Prof>,
    /// The pads as stepped.
    log: &'a mut PadLog,
    /// The ticks whose state is kept as saved (a handover's, a follower's
    /// ask), and the states kept: each with its checksum, the last save of
    /// a tick last.
    stash_at: Vec<Frame>,
    stashed: Vec<(Frame, Saved, u128)>,
    /// The session's first tick and its slots: each rider of them the
    /// AI's there is its player's again (a session begun again).
    back: &'a (Frame, Vec<usize>),
}

impl WorldHost<'_> {
    fn checksum(&self) -> u128 {
        race_groups(self.world).map_or(0, |c| c.packed())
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
        // Each slot's controller: P its player's pad, A the AI's, H the
        // AI's since its player left (handed over).
        let ctl: String = r.racers.iter().enumerate().map(|(k, x)| match x.control {
            ssx3_race::race::Control::Player => 'P',
            _ if self.handed.get(k).copied().unwrap_or(false) => 'H',
            _ => 'A',
        }).collect();
        let extra = format!(" b{boards:04x?} ctl {ctl}");
        format!("{:016x?} t{} c{:08x} rand{:08x?} s{:08x?} p{:04x?} {} | {flow}{extra}", c.0, ride.race.tick, ride.race.clock.to_bits(), ride.race.rand.x, scripts.map(|s| s.scripts.rand.x), parts, racers.join(" "))
    }

    /// The leaver's rider to the game's AI ([module docs](self)).
    fn hand_to_ai(&mut self, k: usize) {
        let Some(mut ride) = self.world.get_resource_mut::<Ride>() else { return };
        let ride = &mut *ride;
        let Some(r) = ride.race.racers.get(k) else { return };
        if !matches!(r.control, ssx3_race::race::Control::Player) {
            if !self.handed[k] {
                self.handed[k] = true;
                info!("online race: slot {}'s player gone, its rider the AI's already", k + 1);
            }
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

    /// A rider the AI's since its player left, its player's again (the
    /// player back, [module docs](self)).
    fn hand_back(&mut self, k: usize) {
        let Some(mut ride) = self.world.get_resource_mut::<Ride>() else { return };
        let Some(r) = ride.race.racers.get_mut(k) else { return };
        if matches!(r.control, ssx3_race::race::Control::Ai(_)) {
            r.control = ssx3_race::race::Control::Player;
            if std::mem::take(&mut self.handed[k]) {
                info!("online race: slot {}'s rider its player's again", k + 1);
            }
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
        if self.stash_at.contains(&frame) {
            let c = sum.unwrap_or_else(|| self.checksum());
            self.stashed.push((frame, saved.clone(), c));
        }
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
        let row: Vec<(NetPad, bool)> = pads.iter().map(|&(p, s)| (p, s == InputStatus::Disconnected)).collect();
        if let Ok(t) = usize::try_from(frame) {
            self.log.set(t, &row);
        }
        if frame == self.back.0 && frame > 0 {
            for k in self.back.1.clone() {
                if k < self.players {
                    self.hand_back(k);
                }
            }
        }
        for (k, (_, status)) in pads.iter().enumerate() {
            if *status == InputStatus::Disconnected {
                self.hand_to_ai(k);
            }
        }
        // A connected player's rider is never the AI's: only a player gone
        // hands its rider over (`hand_to_ai`), and its player's again at
        // the session's first tick once back (`hand_back`).
        if cfg!(debug_assertions)
            && let Some(ride) = self.world.get_resource::<Ride>()
        {
            for (k, (_, status)) in pads.iter().enumerate().take(self.players) {
                let ai = ride.race.racers.get(k).is_some_and(|r| !matches!(r.control, ssx3_race::race::Control::Player));
                debug_assert!(*status == InputStatus::Disconnected || !ai, "online race: tick {frame}: slot {}'s player is connected but its rider is the AI's", k + 1);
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
    if !race.prepared {
        // The race's sections streamed in before its first tick, by the
        // race camera's eye as its set-up places it: every machine's the
        // same locations, settled ([`settled`]).
        if !settled(race, world) || Instant::now() < race.start {
            return;
        }
        prepare(race, world);
        race.prepared = true;
        // The start's check: our race as it stands before its first tick,
        // for every other player to compare (not a race we follow, whose
        // state is the server's, nor GGRS's sync test alone).
        if race.follow.is_none() && race.synctest.is_none() {
            let sums = start_sums(world);
            race.start_out = Some(sums.clone());
            race.start_ours = Some(sums);
            race.start_since = Some(Instant::now());
        }
    }
    if race.follow.is_some() {
        follow_tick(race, world);
        return;
    }
    if race.session.is_none() {
        if !race.start_checked() {
            return;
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
            Note::Running => race.say(format!("everyone's here: the race runs (round {}{})", race.round, if session.base() > 0 { format!(", from tick {}", session.base()) } else { String::new() })),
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
    // The ticks whose state is kept as saved: a handover's, a follower's
    // ask.
    let stash_at: Vec<Frame> = race.handover.as_ref().map(|h| h.at).into_iter().chain(race.feeds.iter().filter_map(|f| if let Serve::Wanted { at, .. } = f.serve { Some(at) } else { None })).collect();
    let mut host = WorldHost { world, players, handed: &mut race.handed, notes: Vec::new(), diag: race.diag.as_mut(), prof: race.prof.as_mut(), log: &mut race.log, stash_at, stashed: Vec::new(), back: &race.back };
    let pads = if race.synctest.is_some() { vec![pad; players] } else { vec![pad] };
    let t = Instant::now();
    let rollbacks = session.stats.rollbacks;
    let step = session.step(&pads, &mut host);
    let spent = t.elapsed();
    let notes = std::mem::take(&mut host.notes);
    for (frame, saved, sum) in std::mem::take(&mut host.stashed) {
        if let Some(h) = race.handover.as_mut().filter(|h| h.at == frame) {
            h.stash = Some(saved.clone());
        }
        for f in &mut race.feeds {
            if let Serve::Wanted { at, stash } = &mut f.serve
                && *at == frame
            {
                *stash = Some((saved.clone(), sum));
            }
        }
    }
    for n in notes {
        race.say(n);
    }
    // The pads final: those confirmed and stepped (a peer ahead of us
    // confirms ticks we haven't stepped yet).
    match step {
        Ok(Step::Stepped(_)) => {
            race.final_upto = race.final_upto.max(session.confirmed().min(session.current() - 1));
            if race.first_tick.is_none() {
                let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                let first = session.base();
                info!("online race: round {}: the race's first tick {first} stepped at {wall} ms (this machine's clock), every player's session running", race.round);
                race.first_tick = Some((first, wall));
            }
        }
        Ok(Step::Wait) => {}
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
    let rolled_back = session.stats.rollbacks != rollbacks;
    if over(race, world, session.current() - 1, session.confirmed(), rolled_back) {
        info!("online race: the whole race: {}; the deepest second {} rollbacks, the busiest tick {:.2} ms; rollbacks by depth: {}", session.stats, race.worst.0, race.worst.1.as_secs_f64() * 1e3, session.stats.depths());
        race.final_stats = Some(session.stats);
        race.final_upto = race.final_upto.max(session.confirmed().min(session.current() - 1));
        return;
    }
    // A follower's state confirmed: written, then deflated on a thread
    // ([`OnlineRace::pads_out`] sends it).
    serve_states(race, world);
    // A handover proposed and never confirmed: dropped.
    if race.handover.as_ref().is_some_and(|h| !h.committed && session.current() > h.at + HANDOVER_STALE) {
        info!("online race: the handover proposed was never confirmed: dropped");
        race.handover = None;
    }
    // A handover's tick reached and every pad before it confirmed: the
    // state saved at it put back, and the new session begun there.
    if let Some(h) = race.handover.as_ref()
        && h.committed
        && race.final_upto >= h.at - 1
        && h.stash.is_some()
    {
        let Some(h) = race.handover.take() else { return };
        let Some(state) = h.stash else { return };
        let mut host = WorldHost { world, players, handed: &mut race.handed, notes: Vec::new(), diag: None, prof: None, log: &mut race.log, stash_at: Vec::new(), stashed: Vec::new(), back: &race.back };
        host.load(&state, h.at);
        // Nothing of the tick just stepped (past the handover's) runs.
        if let Some(mut g) = world.get_resource_mut::<NetGate>() {
            g.go = false;
        }
        world.remove_resource::<NetTick>();
        restart(race, session.stats, h.at, h.generation, h.slots);
        return;
    }
    race.session = Some(session);
}

/// The race set up for its first tick, on every machine alike: the
/// streaming's locations kept, a World Circuit heat's AI riders at the
/// host's race difficulty.
fn prepare(race: &mut OnlineRace, world: &mut World) {
    if let Some(mut g) = world.get_resource_mut::<NetGate>() {
        g.frozen = true;
    }
    // The collision world's instance bins and boxes as the race begins,
    // alike on every machine: the base the race's state is sent against
    // (`ssx3_rider::collide::wire_base`).
    if let Some(mut ride) = world.get_resource_mut::<Ride>() {
        ride.world.mark_built();
    }
    // A World Circuit heat's AI riders at the host's race difficulty (the
    // load set them up as a new career's), on every machine alike as the
    // session begins.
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
    // `docs/online.md`): every AI rider's skill held to it. Every machine
    // of the race must set the same.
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
}

/// The race's session begun again at tick `at` among `slots` (a player
/// taking its rider back): the old one's end, the new one's start.
fn restart(race: &mut OnlineRace, stats: Stats, at: Frame, generation: u8, slots: Vec<(usize, Option<PeerId>)>) {
    info!("online race: the old session's end at tick {at}: {stats}");
    race.generation = generation;
    race.back = (at, slots.iter().map(|s| s.0).collect());
    for &(k, p) in &slots {
        if let Some(slot) = race.peers.get_mut(k) {
            *slot = p;
        }
    }
    for f in &mut race.feeds {
        f.until = at as usize;
    }
    (race.reported, race.report_at) = (Stats::default(), Instant::now());
    match race.begin_at(at, &slots) {
        Ok(s) => {
            race.say(format!("the race's session begins again at tick {at}"));
            race.session = Some(s);
        }
        Err(e) => race.fail(format!("the race's session couldn't begin again: {e}")),
    }
}

/// Following the race ([`OnlineRace::follow`]): the ticks the pads in
/// allow, many a frame stepped again (no sounds) while far behind, the
/// last one a new tick; at a handover's tick, the session begun.
fn follow_tick(race: &mut OnlineRace, world: &mut World) {
    // The race's state first: asked of its server (again if a transfer
    // fails or stalls), put back once in.
    let Some(f) = race.follow.as_mut() else { return };
    f.times.ready.get_or_insert_with(Instant::now);
    let stalled = |t: &Instant| t.elapsed().as_secs_f64() > STATE_RETRY;
    match &mut f.catch {
        Catch::Ask { asked } => {
            if asked.as_ref().is_none_or(stalled) {
                let replay = std::env::var("SSX3_ONLINE_CATCHUP").is_ok_and(|v| v == "replay");
                *asked = Some(Instant::now());
                race.state_ask = Some(!replay);
                if replay {
                    info!("online race: SSX3_ONLINE_CATCHUP=replay: following the race from its first tick (a tool's)");
                    f.catch = Catch::Stepping;
                } else {
                    info!("online race: the race's state asked of its server");
                }
            }
            if !matches!(f.catch, Catch::Stepping) {
                return;
            }
        }
        Catch::Receiving { inc, last } => {
            let Some(bytes) = inc.done().map(<[u8]>::to_vec) else {
                if stalled(last) {
                    warn!("online race: the race's state stopped coming ({} of {} KB): asked again", inc.got() / 1024, inc.total / 1024);
                    f.catch = Catch::Ask { asked: None };
                }
                return;
            };
            match restore(race, world, &bytes) {
                Ok(()) => {}
                Err(e) => {
                    warn!("online race: the race's state couldn't be put back ({e}): asked again");
                    race.say(format!("the race's state couldn't be put back ({e}): asking again"));
                    if let Some(f) = race.follow.as_mut() {
                        f.catch = Catch::Ask { asked: None };
                    }
                    return;
                }
            }
        }
        Catch::Stepping => {}
    }
    let Some(next) = race.follow.as_ref().map(|f| f.next) else { return };
    if let Some(h) = race.handover.as_ref()
        && h.committed
        && next >= h.at
        && race.log.len() as Frame >= h.at
    {
        let Some(h) = race.handover.take() else { return };
        race.follow = None;
        race.final_upto = h.at - 1;
        restart(race, Stats::default(), h.at, h.generation, h.slots);
        return;
    }
    let limit = race.handover.as_ref().map_or(race.log.len() as Frame, |h| h.at.min(race.log.len() as Frame));
    if limit <= next {
        return;
    }
    if limit - next <= CAUGHT_UP
        && let Some(f) = race.follow.as_mut().filter(|f| !f.told)
    {
        f.told = true;
        race.caught_up = Some(next);
        let ms = |t: Option<Instant>, u: Option<Instant>| match (t, u) {
            (Some(t), Some(u)) => format!("{:.2} s", u.saturating_duration_since(t).as_secs_f64()),
            _ => "-".into(),
        };
        let c = &f.times;
        let now = Some(Instant::now());
        let state = c.restored.map_or_else(|| "no state (from tick 0)".to_string(), |(t, n, at)| format!("the state of tick {at} ({} KB) in {} after the ask, put back {}", n / 1024, ms(c.ready, c.first_part), ms(c.ready, Some(t))));
        info!("online race: caught up with the race at tick {next}: {} from the word to take our rider back (the race loaded in {}; {state}; then stepped to here in {})", ms(c.told, now), ms(c.told, c.ready), ms(c.restored.map(|r| r.0).or(c.ready), now));
    }
    let players = race.seats.riders.len();
    let t = Instant::now();
    let mut at = next;
    let mut host = WorldHost { world, players, handed: &mut race.handed, notes: Vec::new(), diag: race.diag.as_mut(), prof: race.prof.as_mut(), log: &mut race.log, stash_at: Vec::new(), stashed: Vec::new(), back: &race.back };
    while at < limit {
        let Some(row) = host.log.get(at as usize) else { break };
        let pads: Vec<(NetPad, InputStatus)> = row.iter().map(|&(p, gone)| (p, if gone { InputStatus::Disconnected } else { InputStatus::Confirmed })).collect();
        let again = at + 1 < limit && t.elapsed().as_secs_f64() * 1e3 < CATCH_UP_BUDGET;
        host.advance(at, &pads, again);
        at += 1;
        if !again {
            break;
        }
    }
    let notes = std::mem::take(&mut host.notes);
    for n in notes {
        race.say(n);
    }
    if let Some(f) = race.follow.as_mut() {
        f.next = at;
    }
    race.final_upto = at - 1;
    if over(race, world, at - 1, at - 1, false) {
        race.follow = None;
    }
}

/// The race's state for each follower that asked, once every pad before
/// its tick is confirmed (the state as last saved there): written here
/// (`ssx3_online::statewire::write`, a few ms), deflated on a thread, sent
/// by [`OnlineRace::pads_out`].
fn serve_states(race: &mut OnlineRace, world: &World) {
    let Some(ride) = world.get_resource::<Ride>() else { return };
    let (round, data_hash, confirmed) = (race.round, race.data_hash, race.final_upto);
    for f in &mut race.feeds {
        let at = match &f.serve {
            Serve::Wanted { at, stash: Some(_) } if confirmed >= at - 1 => *at,
            _ => continue,
        };
        let Serve::Wanted { stash: Some((saved, sum)), .. } = std::mem::replace(&mut f.serve, Serve::Waiting) else { continue };
        let t = Instant::now();
        let raw = match ssx3_online::statewire::write(&*saved, &ride.world) {
            Ok(raw) => raw,
            Err(e) => {
                warn!("online race: the race's state of tick {at} couldn't be written: {e}");
                continue;
            }
        };
        info!("online race: the race's state of tick {at} for slot {}: {} KB written in {:.1} ms", f.slot + 1, raw.len() / 1024, t.elapsed().as_secs_f64() * 1e3);
        let header = ssx3_online::statewire::Header { version: ssx3_online::statewire::VERSION, round, tick: at as u32, data_hash, checksum: sum, raw_len: raw.len() as u32 };
        let (to, from) = std::sync::mpsc::channel();
        let packing = std::thread::Builder::new().name("online-race-state".into()).spawn({
            let to = to.clone();
            let raw = raw.clone();
            move || {
                let _ = to.send(ssx3_online::statewire::pack(&header, &raw));
            }
        });
        if packing.is_err() {
            let _ = to.send(ssx3_online::statewire::pack(&header, &raw));
        }
        f.serve = Serve::Packing { at, from: Mutex::new(from) };
    }
}

/// The race's state from its server put back ([`Catch`]): read into this
/// machine's race (what it shares with the course, this machine's own), its
/// checksum the server's at that tick, then stepped on from there.
fn restore(race: &mut OnlineRace, world: &mut World, bytes: &[u8]) -> Result<(), String> {
    let t = Instant::now();
    let (h, raw) = ssx3_online::statewire::unpack(bytes).map_err(|e| e.to_string())?;
    if h.round != race.round {
        return Err(format!("round {}, not ours ({})", h.round, race.round));
    }
    if h.data_hash != race.data_hash {
        return Err("another game's data".into());
    }
    let at = h.tick as Frame;
    let parts: SavedParts = {
        let ride = world.get_resource::<Ride>().ok_or("no race")?;
        let scripts = world.get_resource::<crate::world::WorldScripts>();
        let link = ssx3_race::wire::Link::of(&ride.race, scripts.map(|s| &s.scripts));
        ssx3_online::statewire::read(&raw, &ride.world, &link)?
    };
    let read = t.elapsed();
    let saved = Saved(Some(Box::new(parts)));
    let players = race.seats.riders.len();
    let mut host = WorldHost { world, players, handed: &mut race.handed, notes: Vec::new(), diag: None, prof: None, log: &mut race.log, stash_at: Vec::new(), stashed: Vec::new(), back: &race.back };
    host.load(&saved, at);
    let sum = host.checksum();
    if sum != h.checksum {
        let g = Checksum::first_differing(h.checksum, sum).map_or("?", |g| GROUPS[g]);
        return Err(format!("its checksum isn't the server's: the {g} group differs"));
    }
    // Byte for byte: the state saved again here, written again, is the
    // state sent.
    let again = host.save(at, false).0;
    drop(host);
    let exact = world.get_resource::<Ride>().map(|r| ssx3_online::statewire::write(&*again, &r.world)) == Some(Ok(raw.clone()));
    if let Some(ride) = world.get_resource::<Ride>() {
        for (k, h) in race.handed.iter_mut().enumerate() {
            *h = ride.race.racers.get(k).is_some_and(|r| matches!(r.control, ssx3_race::race::Control::Ai(_)));
        }
    }
    race.log.start_at(at as usize);
    race.final_upto = at - 1;
    if let Some(f) = race.follow.as_mut() {
        f.next = at;
        f.catch = Catch::Stepping;
        f.times.restored = Some((Instant::now(), bytes.len(), at));
    }
    info!(
        "online race: the race's state of tick {at} put back: {} KB sent ({} KB written), read in {:.1} ms, put back in {:.1} ms; its checksum the server's ({sum:032x}); saved again and written again {}",
        bytes.len() / 1024,
        raw.len() / 1024,
        read.as_secs_f64() * 1e3,
        t.elapsed().as_secs_f64() * 1e3,
        if exact { "byte for byte the state sent" } else { "NOT the state sent" }
    );
    if !exact {
        warn!("online race: the race's state put back, written again, differs from the state sent (its checksum the same)");
    }
    race.say(format!("the race's state of tick {at} put back ({} KB): catching up", bytes.len() / 1024));
    Ok(())
}

/// The race over (its results there) on a tick every pad of is in: the
/// same on every machine. The results stand ([`Outcome::Finished`]); the
/// race's own systems tick on alone. `now`: the tick last stepped.
fn over(race: &mut OnlineRace, world: &mut World, now: Frame, confirmed: Frame, rolled_back: bool) -> bool {
    // The results as the game took them at the finish that ended the race
    // (`Race::taken`: the projected times of that tick).
    let results = world.get_resource::<Ride>().and_then(|r| r.race.taken.clone().or_else(|| r.race.results()));
    // The tick they were seen at, seen again after each rollback: a
    // correction can move the finish later, and the results taken on a
    // tick still predicted would be this machine's alone. Once that tick is
    // confirmed the finish lies in what every machine has stepped alike.
    match (&results, race.over_at) {
        (Some(_), None) => race.over_at = Some(now),
        (Some(_), Some(_)) if rolled_back => race.over_at = Some(now),
        (None, Some(_)) => race.over_at = None,
        _ => {}
    }
    if let (Some(r), Some(at)) = (results, race.over_at)
        && confirmed >= at
    {
        info!("online race: over at tick {at} (confirmed {confirmed}): {}", r.iter().map(|&(k, t, p)| format!("slot {k} {t:.2}{}", if p { "*" } else { "" })).collect::<Vec<_>>().join(", "));
        race.outcome = Outcome::Finished(r);
        race.outcome_at = Some(Instant::now());
        // The race's own systems tick on alone from here.
        world.remove_resource::<NetGate>();
        return true;
    }
    false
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
///
/// **Every race together comes in here** (the lobby's pick, a World
/// Circuit heat, taking a rider back; any new entry, such as an
/// invitation's, too): the race loaded with [`NetGate`] up, so none of its
/// ticks runs until the session steps it, from the same first tick on
/// every machine. Its seats are the host's (`RaceSpec::looks`, seated by
/// `online::race_seats`), its set-up `online::race_setup`'s. A race round
/// loaded any other way is held, never raced alone (`online::flow`).
pub fn enter(commands: &mut Commands, race: OnlineRace, setup: crate::mode::RaceSetup) {
    debug_assert!(race.spec.looks.is_empty() || race.spec.looks.len() == race.seats.riders.len(), "a race together's seats are the host's");
    debug_assert_eq!(setup.rand.as_ref().map(|r| r.x), Some(race.spec.seed), "a race together's set-up is online::race_setup's");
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
