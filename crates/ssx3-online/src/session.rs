//! A race over the network with rollback (`docs/online.md`, *Races*):
//! [GGRS](https://github.com/gschup/ggrs) keeps the players' machines on
//! the same ticks. Each tick every machine gives its own player's pad
//! ([`NetPad`]); GGRS sends it, predicts the pads not yet in (the last one
//! repeated), and asks the game to save its state, to load an earlier one
//! when a pad comes in that differs from its prediction, and to step a
//! tick with the pads it has. The game's state is a [`Host`]'s to save
//! and load; GGRS never looks inside it.
//!
//! [`RaceSession`] wraps GGRS's P2P session (or its sync test, which rolls
//! back every tick on one machine to prove the save complete), counts what
//! the rollbacks cost ([`Stats`]), turns GGRS's events into [`Note`]s and
//! sends its packets through any [`Packets`] transport, with a [`NetSim`]
//! under it when asked.

use std::fmt::Debug;
use std::hash::Hash;
use std::marker::PhantomData;
use std::time::{Duration, Instant};

use ggrs::{DesyncDetection, GgrsError, GgrsEvent, GgrsRequest, Message, NonBlockingSocket, P2PSession, PredictRepeatLast, SessionBuilder, SessionState, SyncTestSession};

pub use ggrs::{Frame, InputStatus, PlayerHandle, PlayerType};

use crate::netpad::NetPad;
use crate::netsim::{Held, NetSim};

/// GGRS's parameters for a race: the pads, the game's saved state `S`, the
/// peers' addresses `A`.
pub struct Cfg<S, A>(PhantomData<fn() -> (S, A)>);

impl<S: Clone + Send + Sync + 'static, A: Clone + PartialEq + Eq + Hash + Send + Sync + Debug + 'static> ggrs::Config for Cfg<S, A> {
    type Input = NetPad;
    type InputPredictor = PredictRepeatLast;
    type State = S;
    type Address = A;
}

/// The race's settings (the mod's options).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Ticks a pad waits before it counts (0–4): fewer predictions, fewer
    /// rollbacks, for that much lag on one's own controls.
    pub input_delay: usize,
    /// The most ticks predicted ahead of the last pad from a player; past
    /// them a machine waits. 0: lockstep.
    pub max_rollback: usize,
    /// The checksums compared every this many ticks (0: none).
    pub desync_every: u32,
    /// Save only the last confirmed tick (fewer saves, a deeper rollback,
    /// and GGRS then rolls back now and then without a misprediction)
    /// instead of every tick. Off for the game: its rollbacks would then
    /// also step the race's intro again, whose cue list waits on voices a
    /// tick stepped again doesn't start (`docs/online.md`).
    pub sparse: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { input_delay: 2, max_rollback: 8, desync_every: 60, sparse: false }
    }
}

/// The game, as GGRS asks things of it.
pub trait Host {
    type State;
    /// The state at the start of tick `frame`, and its checksum when
    /// `checksum` (a packed [`ssx3_race::checksum::Checksum`]).
    fn save(&mut self, frame: Frame, checksum: bool) -> (Self::State, Option<u128>);
    /// Back to a saved state: tick `frame` is the next stepped.
    fn load(&mut self, state: &Self::State, frame: Frame);
    /// Tick `frame` stepped with each player's pad. `again`: a tick stepped
    /// before with a pad predicted wrong (a rollback's), whose sounds and
    /// effects already played.
    fn advance(&mut self, frame: Frame, pads: &[(NetPad, InputStatus)], again: bool);
}

/// What the rollbacks cost.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stats {
    /// Ticks stepped new.
    pub ticks: u64,
    pub rollbacks: u64,
    /// Ticks stepped again.
    pub again: u64,
    /// The deepest rollback (ticks).
    pub deepest: u64,
    /// The time spent loading and stepping again.
    pub again_time: Duration,
    /// The slowest rollback (its load, the ticks stepped again and their
    /// saves): its time and depth.
    pub busiest: (Duration, u64),
    /// The rollbacks' time by their depth (ticks stepped again).
    pub by_depth: [(Duration, u64); 16],
    /// The saves and their time.
    pub saves: u64,
    pub save_time: Duration,
    /// Ticks waited: a pad too long in coming, or slowed for the others.
    pub waited: u64,
}

impl Stats {
    fn rolled_back(&mut self, time: Duration, depth: u64) {
        self.busiest = self.busiest.max((time, depth));
        let d = &mut self.by_depth[(depth as usize).min(15)];
        (d.0, d.1) = (d.0 + time, d.1 + 1);
    }

    /// The mean time of a rollback by its depth, those there were.
    pub fn depths(&self) -> String {
        let per: Vec<String> = self.by_depth.iter().enumerate().filter(|(_, d)| d.1 > 0).map(|(k, d)| format!("{k}: {:.2} ms ×{}", d.0.as_secs_f64() * 1e3 / d.1 as f64, d.1)).collect();
        per.join(", ")
    }

    /// Since `before`.
    pub fn since(&self, before: &Stats) -> Stats {
        Stats {
            ticks: self.ticks - before.ticks,
            rollbacks: self.rollbacks - before.rollbacks,
            again: self.again - before.again,
            deepest: self.deepest,
            again_time: self.again_time.saturating_sub(before.again_time),
            busiest: self.busiest,
            by_depth: std::array::from_fn(|k| (self.by_depth[k].0.saturating_sub(before.by_depth[k].0), self.by_depth[k].1 - before.by_depth[k].1)),
            saves: self.saves - before.saves,
            save_time: self.save_time.saturating_sub(before.save_time),
            waited: self.waited - before.waited,
        }
    }
}

impl std::fmt::Display for Stats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let per = |d: Duration, n: u64| if n == 0 { 0.0 } else { d.as_secs_f64() * 1e3 / n as f64 };
        write!(
            f,
            "{} ticks, {} rollbacks ({} ticks again, the deepest {}, {:.3} ms a tick again, the slowest {:.2} ms for {}), {} saves ({:.3} ms each), {} waited",
            self.ticks,
            self.rollbacks,
            self.again,
            self.deepest,
            per(self.again_time, self.again),
            self.busiest.0.as_secs_f64() * 1e3,
            self.busiest.1,
            self.saves,
            per(self.save_time, self.saves),
            self.waited
        )
    }
}

/// What happened in the session that the game shows or acts on.
#[derive(Debug, Clone, PartialEq)]
pub enum Note<A> {
    /// Every peer reached: the ticks go.
    Running,
    /// A peer's packets stopped for a while.
    Interrupted(A),
    Resumed(A),
    /// A peer gone: its players' pads are none from now on.
    Disconnected(A, Vec<PlayerHandle>),
    /// A tick's checksums differ: the first group that does (by
    /// [`ssx3_race::checksum::GROUPS`]'s order).
    Desync { frame: Frame, local: u128, remote: u128, group: Option<usize>, peer: A },
}

/// What a tick did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing stepped: not running yet, a pad too long in coming, or
    /// slowed for the others.
    Wait,
    /// Tick `frame` stepped (the host's last `advance`, not `again`).
    Stepped(Frame),
}

enum Kind<S: Clone + Send + Sync + 'static, A: Clone + PartialEq + Eq + Hash + Send + Sync + Debug + 'static> {
    P2P(Box<P2PSession<Cfg<S, A>>>),
    Sync(Box<SyncTestSession<Cfg<S, A>>>),
}

/// A race's session ([module docs](self)).
pub struct RaceSession<S: Clone + Send + Sync + 'static, A: Clone + PartialEq + Eq + Hash + Send + Sync + Debug + 'static> {
    kind: Kind<S, A>,
    settings: Settings,
    /// The players on this machine (GGRS's handles).
    pub locals: Vec<PlayerHandle>,
    /// The race's tick of the session's first (a session begun again for
    /// a player taking its rider back starts at that tick, `docs/online.md`).
    base: Frame,
    /// Each GGRS handle's slot in the race, and the race's slots: a slot
    /// not in the session is a player gone (its pad none, its status
    /// `Disconnected`).
    slots: Vec<usize>,
    total: usize,
    pub stats: Stats,
    skip: u32,
    running: bool,
}

fn err(e: GgrsError) -> String {
    e.to_string()
}

impl<S: Clone + Send + Sync + 'static, A: Clone + PartialEq + Eq + Hash + Send + Sync + Debug + 'static> RaceSession<S, A> {
    /// A race between the players `players` (by slot: this machine's
    /// `Local`, the others `Remote` at their address), over `socket`.
    pub fn p2p(settings: Settings, players: &[PlayerType<A>], socket: impl NonBlockingSocket<A> + 'static) -> Result<Self, String> {
        let slots: Vec<(usize, PlayerType<A>)> = players.iter().cloned().enumerate().collect();
        Self::p2p_from(settings, &slots, players.len(), 0, socket)
    }

    /// A race's session from its tick `base` (its first frame that tick)
    /// among the players `slots` (each its race slot and where it is) of
    /// the race's `total`: the others' pads none, their status
    /// `Disconnected`, every tick of it.
    pub fn p2p_from(settings: Settings, slots: &[(usize, PlayerType<A>)], total: usize, base: Frame, socket: impl NonBlockingSocket<A> + 'static) -> Result<Self, String> {
        let players: Vec<PlayerType<A>> = slots.iter().map(|(_, p)| p.clone()).collect();
        let mut b = SessionBuilder::<Cfg<S, A>>::new()
            .with_num_players(players.len())
            .map_err(err)?
            .with_input_delay(settings.input_delay)
            .with_max_prediction_window(settings.max_rollback)
            .with_sparse_saving_mode(settings.sparse)
            .with_desync_detection_mode(if settings.desync_every > 0 { DesyncDetection::On { interval: settings.desync_every } } else { DesyncDetection::Off })
            .with_disconnect_timeout(Duration::from_secs(4))
            .with_disconnect_notify_delay(Duration::from_millis(800));
        for (k, p) in players.iter().enumerate() {
            b = b.add_player(p.clone(), k).map_err(err)?;
        }
        let locals = players.iter().enumerate().filter(|(_, p)| matches!(p, PlayerType::Local)).map(|(k, _)| k).collect();
        let slots = slots.iter().map(|(k, _)| *k).collect();
        Ok(RaceSession { kind: Kind::P2P(Box::new(b.start_p2p_session(socket).map_err(err)?)), settings, locals, base, slots, total, stats: Stats::default(), skip: 0, running: false })
    }

    /// GGRS's sync test on one machine: every tick rolled back
    /// `check_distance` ticks and stepped again, the checksums compared.
    pub fn sync_test(settings: Settings, players: usize, check_distance: usize) -> Result<Self, String> {
        let b = SessionBuilder::<Cfg<S, A>>::new()
            .with_num_players(players)
            .map_err(err)?
            .with_input_delay(settings.input_delay)
            .with_max_prediction_window(settings.max_rollback.max(check_distance + 1))
            .with_check_distance(check_distance);
        Ok(RaceSession { kind: Kind::Sync(Box::new(b.start_synctest_session().map_err(err)?)), settings, locals: (0..players).collect(), base: 0, slots: (0..players).collect(), total: players, stats: Stats::default(), skip: 0, running: true })
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// Every peer reached and the ticks going.
    pub fn running(&self) -> bool {
        self.running
    }

    /// The last tick every pad of is in (the race's tick; before the
    /// session's first, the tick before it).
    pub fn confirmed(&self) -> Frame {
        self.base
            + match &self.kind {
                Kind::P2P(s) => s.confirmed_frame().max(-1),
                Kind::Sync(s) => s.current_frame() - 1,
            }
    }

    /// The tick the next step is (the race's).
    pub fn current(&self) -> Frame {
        self.base
            + match &self.kind {
                Kind::P2P(s) => s.current_frame(),
                Kind::Sync(s) => s.current_frame(),
            }
    }

    /// The race's tick of the session's first.
    pub fn base(&self) -> Frame {
        self.base
    }

    /// GGRS's handle of race slot `slot`, if it is in the session.
    fn handle(&self, slot: usize) -> Option<PlayerHandle> {
        self.slots.iter().position(|&k| k == slot)
    }

    /// The packets in and out, and what happened.
    pub fn poll(&mut self) -> Vec<Note<A>> {
        let Kind::P2P(s) = &mut self.kind else { return Vec::new() };
        s.poll_remote_clients();
        let mut notes = Vec::new();
        if !self.running && s.current_state() == SessionState::Running {
            self.running = true;
            notes.push(Note::Running);
        }
        let events: Vec<GgrsEvent<Cfg<S, A>>> = s.events().collect();
        for e in events {
            match e {
                GgrsEvent::NetworkInterrupted { addr, .. } => notes.push(Note::Interrupted(addr)),
                GgrsEvent::NetworkResumed { addr } => notes.push(Note::Resumed(addr)),
                GgrsEvent::Disconnected { addr } => {
                    let handles = s.handles_by_address(addr.clone()).into_iter().filter_map(|h| self.slots.get(h).copied()).collect();
                    notes.push(Note::Disconnected(addr, handles));
                }
                GgrsEvent::WaitRecommendation { skip_frames } => self.skip += skip_frames,
                GgrsEvent::DesyncDetected { frame, local_checksum, remote_checksum, addr } => {
                    let group = ssx3_race::checksum::Checksum::first_differing(local_checksum, remote_checksum);
                    notes.push(Note::Desync { frame: self.base + frame, local: local_checksum, remote: remote_checksum, group, peer: addr });
                }
                GgrsEvent::Synchronizing { .. } | GgrsEvent::Synchronized { .. } => {}
            }
        }
        notes
    }

    /// The network's view of the player in race slot `slot` (its round
    /// trip, ms, and how many ticks ahead of it we are), once known.
    pub fn ping(&self, slot: usize) -> Option<(u128, i32)> {
        let Kind::P2P(s) = &self.kind else { return None };
        s.network_stats(self.handle(slot)?).ok().map(|n| (n.ping, n.local_frames_behind))
    }

    /// One tick: this machine's players' pads (in [`RaceSession::locals`]'
    /// order) given, the game asked what GGRS needs of it. A tick may be
    /// waited (nothing stepped).
    pub fn step(&mut self, pads: &[NetPad], host: &mut impl Host<State = S>) -> Result<Step, String> {
        if !self.running {
            return Ok(Step::Wait);
        }
        if self.skip > 0 {
            self.skip -= 1;
            self.stats.waited += 1;
            return Ok(Step::Wait);
        }
        let before = self.current();
        let requests = match &mut self.kind {
            Kind::P2P(s) => {
                for (&k, &p) in self.locals.iter().zip(pads) {
                    s.add_local_input(k, p).map_err(err)?;
                }
                s.advance_frame()
            }
            Kind::Sync(s) => {
                for (&k, &p) in self.locals.iter().zip(pads) {
                    s.add_local_input(k, p).map_err(err)?;
                }
                s.advance_frame()
            }
        };
        let requests = match requests {
            Ok(r) => r,
            Err(GgrsError::PredictionThreshold | GgrsError::NotSynchronized) => {
                self.stats.waited += 1;
                return Ok(Step::Wait);
            }
            Err(e) => return Err(err(e)),
        };
        // A new tick when GGRS's frame moved on (past its prediction window
        // it steps none, though it may still roll back).
        let new = self.current() > before;
        Ok(self.serve(requests, host, new.then_some(before)))
    }

    /// The session's pads by race slot: a slot not in it gone.
    fn by_slot(&self, inputs: &[(NetPad, InputStatus)]) -> Vec<(NetPad, InputStatus)> {
        if self.slots.len() == self.total && self.slots.iter().enumerate().all(|(h, &k)| h == k) {
            return inputs.to_vec();
        }
        let mut out = vec![(NetPad::default(), InputStatus::Disconnected); self.total];
        for (&k, &i) in self.slots.iter().zip(inputs) {
            if let Some(o) = out.get_mut(k) {
                *o = i;
            }
        }
        out
    }

    /// GGRS's requests, in order: the last step the new tick `new` (if
    /// any), any before it a rollback's.
    fn serve(&mut self, requests: Vec<GgrsRequest<Cfg<S, A>>>, host: &mut impl Host<State = S>, new: Option<Frame>) -> Step {
        let last = new.and_then(|_| requests.iter().rposition(|r| matches!(r, GgrsRequest::AdvanceFrame { .. })));
        let frame = new.unwrap_or(self.current()) - self.base;
        let mut stepped = None;
        let mut again_from: Option<Instant> = None;
        let mut depth = 0;
        let every = self.settings.desync_every.max(1);
        let sync = matches!(self.kind, Kind::Sync(_));
        // The tick the next step is: a load sets it.
        let mut at = None;
        for (i, r) in requests.into_iter().enumerate() {
            match r {
                GgrsRequest::SaveGameState { cell, frame: f } => {
                    let t = Instant::now();
                    let want = sync || (self.settings.desync_every > 0 && (f as u32).is_multiple_of(every));
                    let (s, sum) = host.save(self.base + f, want);
                    cell.save(f, Some(s), sum);
                    self.stats.saves += 1;
                    self.stats.save_time += t.elapsed();
                }
                GgrsRequest::LoadGameState { cell, frame: f } => {
                    again_from.get_or_insert_with(Instant::now);
                    if let Some(s) = cell.data() {
                        host.load(&s, self.base + f);
                    }
                    at = Some(f);
                    self.stats.rollbacks += 1;
                }
                GgrsRequest::AdvanceFrame { inputs } => {
                    let f = at.unwrap_or(frame);
                    let again = Some(i) != last;
                    if again {
                        depth += 1;
                    } else if let Some(t) = again_from.take() {
                        self.stats.again_time += t.elapsed();
                        self.stats.rolled_back(t.elapsed(), depth);
                    }
                    host.advance(self.base + f, &self.by_slot(&inputs), again);
                    at = Some(f + 1);
                    if !again {
                        stepped = Some(f);
                    }
                }
            }
        }
        if let Some(t) = again_from {
            self.stats.again_time += t.elapsed();
            self.stats.rolled_back(t.elapsed(), depth);
        }
        self.stats.again += depth;
        self.stats.deepest = self.stats.deepest.max(depth);
        match stepped {
            Some(f) => {
                self.stats.ticks += 1;
                Step::Stepped(self.base + f)
            }
            None => Step::Wait,
        }
    }
}

/// A transport for a race's packets: unreliable and unordered is enough
/// (GGRS mends both).
pub trait Packets<A>: Send + Sync {
    fn send(&mut self, to: &A, bytes: Vec<u8>);
    fn receive(&mut self) -> Vec<(A, Vec<u8>)>;
}

/// GGRS's socket over [`Packets`]: each packet tagged with the race's
/// round (a packet of another round is dropped, as is anything that doesn't
/// decode), held by a [`NetSim`] when one is given.
pub struct Socket<A, P> {
    packets: P,
    tag: u32,
    sim: Option<NetSim>,
    held: Held<(A, Vec<u8>)>,
    epoch: Instant,
    /// Packets that didn't decode.
    pub junk: u64,
}

impl<A, P> Socket<A, P> {
    pub fn new(packets: P, tag: u32, sim: Option<NetSim>) -> Self {
        Socket { packets, tag, sim, held: Held::default(), epoch: Instant::now(), junk: 0 }
    }

    fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.0
    }
}

impl<A: Clone + PartialEq + Eq + Hash + Send + Sync, P: Packets<A>> Socket<A, P> {
    fn flush(&mut self) {
        let now = self.now();
        for (to, bytes) in self.held.due(now) {
            self.packets.send(&to, bytes);
        }
    }
}

impl<A: Clone + PartialEq + Eq + Hash + Send + Sync, P: Packets<A>> NonBlockingSocket<A> for Socket<A, P> {
    fn send_to(&mut self, msg: &Message, addr: &A) {
        let Ok(body) = bincode::serialize(msg) else { return };
        let mut bytes = Vec::with_capacity(body.len() + 4);
        bytes.extend_from_slice(&self.tag.to_le_bytes());
        bytes.extend_from_slice(&body);
        let now = self.now();
        match self.sim.as_mut() {
            Some(sim) => {
                if let Some(due) = sim.plan(now) {
                    self.held.push(due, (addr.clone(), bytes));
                }
            }
            None => self.packets.send(addr, bytes),
        }
        self.flush();
    }

    fn receive_all_messages(&mut self) -> Vec<(A, Message)> {
        self.flush();
        let tag = self.tag.to_le_bytes();
        let mut out = Vec::new();
        for (from, bytes) in self.packets.receive() {
            if bytes.get(..4) != Some(&tag[..]) {
                continue;
            }
            match bincode::deserialize::<Message>(&bytes[4..]) {
                Ok(m) => out.push((from, m)),
                Err(_) => self.junk += 1,
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::{Arc, Mutex};

    /// Two endpoints' mailboxes in memory.
    type Wire = Arc<Mutex<[VecDeque<(u8, Vec<u8>)>; 2]>>;

    struct Mem {
        me: u8,
        wire: Wire,
    }

    impl Packets<u8> for Mem {
        fn send(&mut self, to: &u8, bytes: Vec<u8>) {
            self.wire.lock().unwrap()[usize::from(*to)].push_back((self.me, bytes));
        }
        fn receive(&mut self) -> Vec<(u8, Vec<u8>)> {
            self.wire.lock().unwrap()[usize::from(self.me)].drain(..).collect()
        }
    }

    /// A toy game: a number every pad changes, and what each tick left.
    #[derive(Default)]
    struct Toy {
        value: u64,
        /// The value after each tick, the latest stepped.
        after: BTreeMap<Frame, u64>,
        again: u64,
        /// Pads of players gone (status `Disconnected`).
        gone: u64,
    }

    impl Host for Toy {
        type State = u64;
        fn save(&mut self, _: Frame, checksum: bool) -> (u64, Option<u128>) {
            (self.value, checksum.then_some(u128::from(self.value)))
        }
        fn load(&mut self, s: &u64, _: Frame) {
            self.value = *s;
        }
        fn advance(&mut self, frame: Frame, pads: &[(NetPad, InputStatus)], again: bool) {
            self.gone += pads.iter().filter(|(_, s)| *s == InputStatus::Disconnected).count() as u64;
            for (k, (p, _)) in pads.iter().enumerate() {
                self.value = self.value.wrapping_mul(31).wrapping_add(u64::from(p.bits) ^ (k as u64) << 40 ^ u64::from(p.analog[0]));
            }
            self.after.insert(frame, self.value);
            self.again += u64::from(again);
        }
    }

    /// Player `k`'s pad at tick `t`: changing every few ticks, so the
    /// predictions are often wrong.
    fn pad(k: usize, t: Frame) -> NetPad {
        let mut p = NetPad { bits: crate::netpad::bits::PRESENT, ..Default::default() };
        p.analog[0] = ((t / (3 + k as i32)) as u32).wrapping_mul(2_654_435_761);
        p
    }

    #[test]
    fn two_machines_over_a_bad_network_agree_on_every_confirmed_tick() {
        let wire: Wire = Default::default();
        let settings = Settings { input_delay: 1, max_rollback: 8, desync_every: 10, sparse: false };
        let mut machines: Vec<(RaceSession<u64, u8>, Toy)> = (0..2u8)
            .map(|me| {
                let players: Vec<PlayerType<u8>> = (0..2u8).map(|k| if k == me { PlayerType::Local } else { PlayerType::Remote(k) }).collect();
                let socket = Socket::new(Mem { me, wire: wire.clone() }, 7, Some(NetSim::new(25.0, 10.0, 0.05, u64::from(me) + 1)));
                (RaceSession::p2p(settings, &players, socket).unwrap(), Toy::default())
            })
            .collect();
        let start = Instant::now();
        let mut desyncs = 0;
        while machines.iter().any(|(s, _)| s.confirmed() < 240) && start.elapsed() < Duration::from_secs(30) {
            for (me, (s, toy)) in machines.iter_mut().enumerate() {
                for n in s.poll() {
                    desyncs += usize::from(matches!(n, Note::Desync { .. }));
                }
                let f = s.current();
                s.step(&[pad(me, f)], toy).unwrap();
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        let confirmed = machines.iter().map(|(s, _)| s.confirmed()).min().unwrap();
        assert!(confirmed >= 240, "only {confirmed} ticks confirmed");
        let (a, b) = (&machines[0].1, &machines[1].1);
        for f in 0..=confirmed {
            assert_eq!(a.after.get(&f), b.after.get(&f), "tick {f}");
        }
        assert!(a.again + b.again > 0, "no rollback at all");
        assert_eq!(desyncs, 0);
        eprintln!("{}\n{}", machines[0].0.stats, machines[1].0.stats);
    }

    /// A session begun again at a race's tick (a player taking its rider
    /// back, `docs/online.md`) among slots 0 and 2 of three: its ticks are
    /// the race's from there, slot 1's pad none and gone, and both
    /// machines agree.
    #[test]
    fn a_session_begun_at_a_tick_among_some_slots() {
        let wire: Wire = Default::default();
        let settings = Settings { input_delay: 1, max_rollback: 8, desync_every: 10, sparse: false };
        let mut machines: Vec<(RaceSession<u64, u8>, Toy, usize)> = (0..2u8)
            .map(|me| {
                let slots: Vec<(usize, PlayerType<u8>)> = [(0usize, 0u8), (2, 1)].iter().map(|&(slot, addr)| (slot, if addr == me { PlayerType::Local } else { PlayerType::Remote(addr) })).collect();
                let socket = Socket::new(Mem { me, wire: wire.clone() }, 9, Some(NetSim::new(15.0, 5.0, 0.02, u64::from(me) + 3)));
                let s = RaceSession::p2p_from(settings, &slots, 3, 500, socket).unwrap();
                assert_eq!((s.current(), s.confirmed(), s.base()), (500, 499, 500));
                (s, Toy::default(), if me == 0 { 0 } else { 2 })
            })
            .collect();
        let start = Instant::now();
        while machines.iter().any(|(s, _, _)| s.confirmed() < 640) && start.elapsed() < Duration::from_secs(30) {
            for (s, toy, slot) in machines.iter_mut() {
                s.poll();
                let f = s.current();
                s.step(&[pad(*slot, f)], toy).unwrap();
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        let confirmed = machines.iter().map(|(s, _, _)| s.confirmed()).min().unwrap();
        assert!(confirmed >= 640, "only {confirmed} ticks confirmed");
        let (a, b) = (&machines[0].1, &machines[1].1);
        assert_eq!(a.after.keys().next(), Some(&500));
        for f in 500..=confirmed {
            assert_eq!(a.after.get(&f), b.after.get(&f), "tick {f}");
        }
        // Slot 1 gone in every tick stepped (again ones too).
        assert_eq!(a.gone, a.after.len() as u64 + a.again);
        assert!(machines[0].0.ping(2).is_some() && machines[0].0.ping(1).is_none());
    }

    #[test]
    fn the_sync_test_rolls_back_every_tick() {
        let mut s: RaceSession<u64, u8> = RaceSession::sync_test(Settings::default(), 2, 4).unwrap();
        let mut toy = Toy::default();
        for t in 0..100 {
            s.step(&[pad(0, t), pad(1, t)], &mut toy).unwrap();
        }
        assert!(s.stats.rollbacks >= 90);
        assert!(toy.again >= 300);
    }
}
