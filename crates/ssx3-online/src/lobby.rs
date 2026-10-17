//! The lobby: who is in the room, who hosts, who is ready, the host's
//! event pick, the synchronized start of a round and its scores. Plain
//! state: the game feeds it what arrives ([`Lobby::receive`], peers met and
//! gone) and the clock, and sends what it returns ([`Out`]); no network
//! here, so it is tested as it is.
//!
//! **Meeting.** Each side sends a [`Hello`] (its data's hash, its name,
//! rider and outfit, whether it hosts) and its status to every peer it
//! meets. A peer on another protocol version (its header) or with other
//! data (its hash) is refused, with a message naming why, and nothing else
//! of it is taken: no ghost, no score.
//!
//! **The host** is the one player who asked to host; were there two, the
//! one whose peer id is smaller (each sees the same). The host picks an
//! event (a score event: slope style, big air, half pipe; or a race) and
//! starts it once everyone accepted is ready. A race's start carries its
//! set-up ([`RaceSpec`]: the random numbers, who sits in which slot, the
//! session's settings), and needs every player on the same gameplay mods
//! ([`Hello::sim`]) and six players at most.
//!
//! **The clock.** Each player pings the host and keeps the offset of the
//! quickest round trip: the host's clock minus ours. A round's start is
//! sent in the host's clock ([`START_DELAY`] ahead, time to load the
//! event), and each player starts its run when its own clock reaches that
//! moment.
//!
//! **A round's results.** Each player sends its score as its run ends; the
//! results are complete when every player who was in the room as the round
//! started has sent one (or left), or [`RESULTS_WAIT`] after one's own
//! score.
//!
//! **World Circuit.** The host's pick may be World Circuit's ([`Lobby::
//! circuit`]): each player says in its status which events its own career
//! has open ([`Lobby::open`]), and only those join (the others watch: the
//! round goes on without them); a race's heats follow one another
//! ([`Lobby::start_heat`], [`crate::circuit`]).

use std::collections::{BTreeMap, VecDeque};

use crate::interp::Timeline;
use crate::msg::{Activity, DecodeError, Hello, MAX_RACERS, Message, PROTOCOL, RaceSpec, Snapshot};

/// How long a round we watch waits for its riders' scores (ms) before
/// it is over anyway.
pub const WATCH_WAIT: f64 = 360_000.0;

/// A peer's id (Matchbox's peer id as a number).
pub type PeerKey = u128;

/// How far ahead of the host's start the runs begin (ms): the event's load.
pub const START_DELAY: f64 = 15_000.0;
/// How long the results wait for the others after one's own score (ms).
pub const RESULTS_WAIT: f64 = 90_000.0;
/// After a World Circuit heat's results are complete, how long the host
/// waits for the players through to press Continue on their results
/// screens before it starts the next heat anyway (ms).
pub const CONTINUE_WAIT: f64 = 45_000.0;
/// The status repeated this often (ms), so a lost one is mended.
const STATUS_EVERY: f64 = 2_000.0;
/// Pings to the host: quickly at first, then now and then.
const PING_FIRST: f64 = 500.0;
const PING_EVERY: f64 = 5_000.0;
const PINGS_FIRST: u32 = 8;
/// Pings to every other player, for the panel's round trips.
const PING_PEERS_EVERY: f64 = 2_000.0;
/// The notices shown, at most, and for how long (ms).
const NOTICES: usize = 6;
pub const NOTICE_FOR: f64 = 10_000.0;

/// The events a round may be: the score events (slope style `ASS1`,
/// `DSS2`, `ESS3`; big air `ABA1`, `CBA2`, `EBA3`; half pipe `BHP1`,
/// `CHP2`, `EHP3`), by their index in the events table.
pub fn score_event(event: u8) -> bool {
    (5..=13).contains(&event)
}

/// The races a round may be: Snow Jam `ARA1`, Metro-City `BRA2`, Ruthless
/// Ridge `CRA3`, Intimidator `DRA4`, Gravitude `ERA5`, raced together
/// (`docs/online.md`, *Races*).
pub fn race_event(event: u8) -> bool {
    event < 5
}

/// An event a round may be.
pub fn round_event(event: u8) -> bool {
    score_event(event) || race_event(event)
}

/// Who we are.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Me {
    pub hello: Hello,
}

/// A peer in the room.
#[derive(Debug, Clone, Default)]
pub struct Peer {
    /// Its hello, once heard.
    pub hello: Option<Hello>,
    /// Why it was refused: another version, other data.
    pub refused: Option<String>,
    pub ready: bool,
    pub location: u8,
    pub activity: Activity,
    /// Its rider's snapshots.
    pub timeline: Timeline,
    /// The round trip to it (ms), its pongs' smoothed: the in-game online
    /// panel's ping.
    pub rtt: Option<f64>,
    /// The events its career has open in World Circuit (a bit per index).
    pub open: u32,
}

impl Peer {
    /// Met, said hello, and not refused.
    pub fn accepted(&self) -> bool {
        self.hello.is_some() && self.refused.is_none()
    }

    /// `event` open in its career.
    pub fn has_open(&self, event: u8) -> bool {
        event < 32 && self.open >> event & 1 != 0
    }

    pub fn name(&self) -> &str {
        self.hello.as_ref().map_or("?", |h| h.name.as_str())
    }
}

/// Where a message goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To {
    Peer(PeerKey),
    /// Every accepted peer.
    All,
}

/// A message to send: reliably (the lobby's) or not (the riders' states).
#[derive(Debug, Clone, PartialEq)]
pub struct Out {
    pub to: To,
    pub msg: Message,
    pub reliable: bool,
}

impl Out {
    fn to(key: PeerKey, msg: Message) -> Out {
        Out { to: To::Peer(key), msg, reliable: true }
    }
    fn all(msg: Message) -> Out {
        Out { to: To::All, msg, reliable: true }
    }
}

/// Who hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    Me,
    Peer(PeerKey),
}

/// A round: an event the host started.
#[derive(Debug, Clone, PartialEq)]
pub struct Round {
    pub event: u8,
    pub number: u32,
    /// Its start on our clock (ms).
    pub at: f64,
    /// The peers in the room as it started, whose scores it waits for.
    pub entrants: Vec<PeerKey>,
    /// The scores in: ours (`None`) and the peers'.
    pub scores: BTreeMap<Option<PeerKey>, (i32, bool)>,
    /// When our own score went (our clock).
    pub done_at: Option<f64>,
    /// A race's set-up; none for a score event.
    pub race: Option<RaceSpec>,
    /// World Circuit's event (its heat in `race`).
    pub circuit: bool,
    /// We ride it (not: seated elsewhere, out of the event, or the event
    /// not open in our career: we watch).
    pub joined: bool,
    /// A heat's places as the riders sent them, and its order (the slots
    /// by place, the first sent).
    pub places: BTreeMap<Option<PeerKey>, u8>,
    pub order: Option<Vec<u8>>,
}

impl Round {
    /// Our slot in a race (`me`: our peer id).
    pub fn slot(&self, me: Option<PeerKey>) -> Option<usize> {
        let me = me?;
        self.race.as_ref()?.seats.iter().position(|&k| k == me)
    }
}

/// A line of a round's results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub me: bool,
    /// The score and whether the run didn't finish; none while it rides.
    pub score: Option<(i32, bool)>,
}

/// The lobby ([module docs](self)).
#[derive(Debug, Clone, Default)]
pub struct Lobby {
    pub me: Me,
    /// Our own peer id, once the signalling server gave it.
    pub key: Option<PeerKey>,
    pub ready: bool,
    pub location: u8,
    pub activity: Activity,
    pub peers: BTreeMap<PeerKey, Peer>,
    /// The host's pick.
    pub pick: Option<u8>,
    /// The pick raced as World Circuit's.
    pub circuit: bool,
    /// The events our career has open in World Circuit (a bit per index).
    pub open: u32,
    pub round: Option<Round>,
    /// The rounds started so far (the host's count).
    rounds: u32,
    /// The host's clock minus ours (ms), and the round trip it was
    /// measured on.
    pub host_offset: Option<(f64, f64)>,
    pings: u32,
    last_ping: f64,
    last_ping_peers: f64,
    last_status: f64,
    /// What happened lately, for the lobby's panel: (when, what).
    pub notices: VecDeque<(f64, String)>,
}

impl Lobby {
    pub fn new(hello: Hello) -> Lobby {
        Lobby { me: Me { hello }, last_ping: f64::NEG_INFINITY, last_ping_peers: f64::NEG_INFINITY, last_status: f64::NEG_INFINITY, ..Default::default() }
    }

    fn notice(&mut self, now: f64, s: String) {
        self.notices.push_back((now, s));
        while self.notices.len() > NOTICES {
            self.notices.pop_front();
        }
    }

    fn status(&self) -> Message {
        Message::Status { ready: self.ready, location: self.location, activity: self.activity, open: self.open }
    }

    /// Who hosts: the players who asked to, the smallest peer id of them.
    pub fn host(&self) -> Option<Host> {
        let mine = (self.me.hello.host).then_some(self.key.unwrap_or(0));
        let theirs = self.peers.iter().filter(|(_, p)| p.accepted() && p.hello.as_ref().is_some_and(|h| h.host)).map(|(&k, _)| k).min();
        match (mine, theirs) {
            (Some(m), Some(t)) if t < m => Some(Host::Peer(t)),
            (Some(_), _) => Some(Host::Me),
            (None, Some(t)) => Some(Host::Peer(t)),
            (None, None) => None,
        }
    }

    pub fn hosting(&self) -> bool {
        self.host() == Some(Host::Me)
    }

    /// The accepted peers.
    pub fn accepted(&self) -> impl Iterator<Item = (PeerKey, &Peer)> {
        self.peers.iter().filter(|(_, p)| p.accepted()).map(|(&k, p)| (k, p))
    }

    /// A peer met: our hello and status to it (and the host's pick).
    pub fn joined(&mut self, key: PeerKey, now: f64) -> Vec<Out> {
        self.peers.entry(key).or_default();
        let _ = now;
        let mut out = vec![Out::to(key, Message::Hello(self.me.hello.clone())), Out::to(key, self.status())];
        if self.me.hello.host {
            out.push(Out::to(key, Message::Pick { event: self.pick, circuit: self.circuit }));
        }
        out
    }

    /// A peer gone (its connection closed, or its goodbye).
    pub fn left(&mut self, key: PeerKey, now: f64) {
        if let Some(p) = self.peers.remove(&key)
            && p.accepted()
        {
            self.notice(now, format!("{} left", p.name()));
        }
        if let Some(r) = &mut self.round {
            r.entrants.retain(|&k| k != key);
        }
    }

    /// A packet from `key` at our clock's `now` (ms).
    pub fn receive(&mut self, key: PeerKey, bytes: &[u8], now: f64) -> Vec<Out> {
        let msg = match Message::decode(bytes) {
            Ok(m) => m,
            Err(DecodeError::OtherProtocol(v)) => {
                let p = self.peers.entry(key).or_default();
                if p.refused.is_none() {
                    let why = format!("a player runs another version of the online protocol ({v}; this build speaks {PROTOCOL}): refused");
                    p.refused = Some(why.clone());
                    self.notice(now, why);
                }
                return Vec::new();
            }
            Err(_) => return Vec::new(),
        };
        if let Message::Hello(h) = msg {
            return self.hello(key, h, now);
        }
        if !self.peers.get(&key).is_some_and(Peer::accepted) {
            return Vec::new();
        }
        let from_host = self.host() == Some(Host::Peer(key));
        let mut out = Vec::new();
        match msg {
            Message::Hello(_) => {}
            Message::Status { ready, location, activity, open } => {
                if let Some(p) = self.peers.get_mut(&key) {
                    (p.ready, p.location, p.activity, p.open) = (ready, location, activity, open);
                }
            }
            Message::Pick { event, circuit } if from_host => {
                self.pick = event.filter(|&e| round_event(e));
                self.circuit = circuit;
            }
            Message::Start { event, round, at, circuit } if from_host && score_event(event) => {
                // The host's clock to ours; without a measure yet, the
                // message's own arrival (as if sent with no delay).
                let local = at as f64 - self.host_offset.map_or(0.0, |o| o.0);
                self.begin(event, round, local, now, None, circuit);
            }
            Message::Race { event, round, at, spec } if from_host && race_event(event) => {
                let local = at as f64 - self.host_offset.map_or(0.0, |o| o.0);
                let circuit = spec.circuit.is_some();
                self.begin(event, round, local, now, Some(spec), circuit);
            }
            // Every player answers (its clock is the host's only from the
            // host).
            Message::Ping { sent } => out.push(Out::to(key, Message::Pong { sent, host: now.max(0.0) as u64 })),
            Message::Pong { sent, host } => {
                let rtt = (now - sent as f64).max(0.0);
                if let Some(p) = self.peers.get_mut(&key) {
                    p.rtt = Some(p.rtt.map_or(rtt, |r| r + (rtt - r) * 0.25));
                }
                let offset = host as f64 + rtt / 2.0 - now;
                if from_host && self.host_offset.is_none_or(|(_, best)| rtt <= best) {
                    self.host_offset = Some((offset, rtt));
                }
            }
            Message::State(s) => {
                if let Some(p) = self.peers.get_mut(&key) {
                    p.timeline.push(s, now);
                }
            }
            Message::Score { round, event, score, dnf, place, order } => {
                if let Some(r) = &mut self.round
                    && r.number == round
                    && r.event == event
                {
                    r.scores.insert(Some(key), (score, dnf));
                    if place != 0xFF {
                        r.places.insert(Some(key), place);
                    }
                    if r.order.is_none() && !order.is_empty() {
                        r.order = Some(order);
                    }
                }
            }
            Message::Bye => self.left(key, now),
            _ => {}
        }
        out
    }

    fn hello(&mut self, key: PeerKey, h: Hello, now: f64) -> Vec<Out> {
        let ours = self.me.hello.data_hash;
        let p = self.peers.entry(key).or_default();
        let first = p.hello.is_none();
        p.refused = (h.data_hash != ours).then(|| format!("{} has other game data (hash {:016x}, ours {ours:016x}): refused", h.name, h.data_hash));
        let name = h.name.clone();
        p.hello = Some(h);
        if first {
            let line = match &p.refused {
                Some(why) => why.clone(),
                None => format!("{name} joined"),
            };
            self.notice(now, line);
        }
        Vec::new()
    }

    /// `event` open in our career.
    pub fn has_open(&self, event: u8) -> bool {
        event < 32 && self.open >> event & 1 != 0
    }

    /// A round begun: the host's start, or ours.
    fn begin(&mut self, event: u8, number: u32, at: f64, now: f64, race: Option<RaceSpec>, circuit: bool) {
        if self.round.as_ref().is_some_and(|r| r.number == number && r.event == event) {
            return;
        }
        // A race's entrants are its seated players; a score event's, the
        // room (in World Circuit those with the event open).
        let entrants = match &race {
            Some(spec) => spec.seats.iter().copied().filter(|&k| Some(k) != self.key && self.peers.get(&k).is_some_and(Peer::accepted)).collect(),
            None => self.accepted().filter(|(_, p)| !circuit || p.has_open(event)).map(|(k, _)| k).collect(),
        };
        let joined = match &race {
            Some(spec) => self.key.is_some_and(|k| spec.seats.contains(&k)),
            None => !circuit || self.has_open(event),
        };
        self.round = Some(Round { event, number, at, entrants, scores: BTreeMap::new(), done_at: None, race, circuit, joined, places: BTreeMap::new(), order: None });
        self.rounds = self.rounds.max(number);
        self.ready = false;
        self.notice(now, if joined { "the event starts".into() } else { "the event starts: watching".into() });
    }

    /// The clock's step: the status now and then, pings to the host.
    pub fn tick(&mut self, now: f64) -> Vec<Out> {
        let mut out = Vec::new();
        if now - self.last_status >= STATUS_EVERY {
            self.last_status = now;
            out.push(Out::all(self.status()));
            if self.hosting() {
                out.push(Out::all(Message::Pick { event: self.pick, circuit: self.circuit }));
            }
        }
        if let Some(Host::Peer(h)) = self.host() {
            let every = if self.pings < PINGS_FIRST { PING_FIRST } else { PING_EVERY };
            if now - self.last_ping >= every {
                self.last_ping = now;
                self.pings += 1;
                out.push(Out::to(h, Message::Ping { sent: now.max(0.0) as u64 }));
            }
        }
        // The others (the host has its own pings): their round trips.
        if now - self.last_ping_peers >= PING_PEERS_EVERY {
            self.last_ping_peers = now;
            let host = self.host();
            for (&k, p) in &self.peers {
                if p.accepted() && host != Some(Host::Peer(k)) {
                    out.push(Out::to(k, Message::Ping { sent: now.max(0.0) as u64 }));
                }
            }
        }
        self.notices.retain(|(t, _)| now - t < NOTICE_FOR);
        out
    }

    fn status_now(&mut self, now: f64) -> Vec<Out> {
        self.last_status = now;
        vec![Out::all(self.status())]
    }

    pub fn set_ready(&mut self, ready: bool, now: f64) -> Vec<Out> {
        if self.ready == ready {
            return Vec::new();
        }
        self.ready = ready;
        self.status_now(now)
    }

    pub fn set_location(&mut self, location: u8, now: f64) -> Vec<Out> {
        if self.location == location {
            return Vec::new();
        }
        self.location = location;
        self.status_now(now)
    }

    pub fn set_activity(&mut self, activity: Activity, now: f64) -> Vec<Out> {
        if self.activity == activity {
            return Vec::new();
        }
        self.activity = activity;
        self.status_now(now)
    }

    /// The host's pick (a score event or a race), sent to all; as World
    /// Circuit's or not as it was.
    pub fn pick(&mut self, event: Option<u8>) -> Result<Vec<Out>, String> {
        self.pick_circuit(event, self.circuit)
    }

    /// The host's pick, as World Circuit's (`circuit`) or Quick Play's.
    pub fn pick_circuit(&mut self, event: Option<u8>, circuit: bool) -> Result<Vec<Out>, String> {
        if !self.hosting() {
            return Err("only the host picks the event".into());
        }
        if let Some(e) = event.filter(|&e| !round_event(e)) {
            return Err(format!("event {e} isn't a score event (slope style, big air, half pipe) or a race"));
        }
        (self.pick, self.circuit) = (event, circuit);
        Ok(vec![Out::all(Message::Pick { event, circuit })])
    }

    /// Our career's open events (a bit per index), told to all on a change.
    pub fn set_open(&mut self, open: u32, now: f64) -> Vec<Out> {
        if self.open == open {
            return Vec::new();
        }
        self.open = open;
        self.status_now(now)
    }

    /// Whether a player with these open events joins the pick.
    fn joins(&self, open: u32) -> bool {
        !self.circuit || self.pick.is_some_and(|e| e < 32 && open >> e & 1 != 0)
    }

    /// The accepted peers who would join the pick: all, or in World
    /// Circuit those whose career has it open.
    pub fn joining(&self) -> impl Iterator<Item = (PeerKey, &Peer)> {
        self.accepted().filter(|(_, p)| self.joins(p.open))
    }

    /// Those who can't join the pick (World Circuit's, not open in their
    /// career): their names.
    pub fn left_out(&self) -> Vec<String> {
        let mut out: Vec<String> = self.accepted().filter(|(_, p)| !self.joins(p.open)).map(|(_, p)| p.name().to_string()).collect();
        if !self.joins(self.open) {
            out.insert(0, self.me.hello.name.clone());
        }
        out
    }

    /// The players not ready yet (their names): those who would join.
    pub fn waiting_for(&self) -> Vec<String> {
        self.joining().filter(|(_, p)| !p.ready).map(|(_, p)| p.name().to_string()).collect()
    }

    /// The host starts its pick at `now` + [`START_DELAY`], everyone ready.
    pub fn start(&mut self, now: f64) -> Result<Vec<Out>, String> {
        let event = self.startable(now)?;
        if race_event(event) {
            return Err("a race starts with its set-up (start_race)".into());
        }
        if self.circuit && !self.joins(self.open) && self.joining().next().is_none() {
            return Err("nobody here has the event open in World Circuit".into());
        }
        let number = self.rounds + 1;
        let at = now + START_DELAY;
        let circuit = self.circuit;
        self.begin(event, number, at, now, None, circuit);
        Ok(vec![Out::all(Message::Start { event, round: number, at: at.max(0.0) as u64, circuit })])
    }

    /// The pick, if a round may start now.
    fn startable(&self, now: f64) -> Result<u8, String> {
        if !self.hosting() {
            return Err("only the host starts the event".into());
        }
        let Some(event) = self.pick else { return Err("pick an event first".into()) };
        if self.round.as_ref().is_some_and(|r| !self.round_over_at(r, now)) {
            return Err("a round is under way".into());
        }
        let waiting = self.waiting_for();
        if !waiting.is_empty() {
            return Err(format!("waiting for {} to be ready", waiting.join(", ")));
        }
        Ok(event)
    }

    /// The players who would race the pick now, by slot: the host first
    /// (unless, in World Circuit, its career hasn't the event open), the
    /// others by their peer ids; every one ready, on our gameplay mods, six
    /// at most.
    pub fn race_entrants(&self, now: f64) -> Result<Vec<PeerKey>, String> {
        let event = self.startable(now)?;
        if !race_event(event) {
            return Err("not a race".into());
        }
        let Some(me) = self.key else { return Err("not connected yet".into()) };
        let others: Vec<(PeerKey, &Peer)> = self.joining().collect();
        let mine = self.joins(self.open);
        let n = others.len() + usize::from(mine);
        if n == 0 {
            return Err("nobody here has the event open in World Circuit".into());
        }
        if n > MAX_RACERS {
            return Err(format!("a race takes {MAX_RACERS} riders at most ({n} here)"));
        }
        let ours = self.me.hello.sim;
        let other_mods: Vec<&str> = others.iter().filter(|(_, p)| p.hello.as_ref().is_some_and(|h| h.sim != ours)).map(|(_, p)| p.name()).collect();
        if !other_mods.is_empty() {
            return Err(format!("{} ride with other gameplay mods: a race needs everyone on the same", other_mods.join(", ")));
        }
        Ok(mine.then_some(me).into_iter().chain(others.iter().map(|(k, _)| *k)).collect())
    }

    /// The host starts its pick, a race, at `now` + [`START_DELAY`]
    /// ([`Lobby::race_entrants`] seated), the race's random numbers `seed`.
    pub fn start_race(&mut self, now: f64, seed: [u32; 6], input_delay: u8, max_rollback: u8) -> Result<Vec<Out>, String> {
        let seats = self.race_entrants(now)?;
        let event = self.pick.unwrap_or(0);
        Ok(self.race_round(event, now, RaceSpec { seed, seats, input_delay, max_rollback, circuit: None }))
    }

    /// The host starts a World Circuit heat as its own round at `now` +
    /// [`START_DELAY`]: the event's first (its seats from
    /// [`Lobby::race_entrants`], the ready checked there) or a later one
    /// (the players through, no ready asked), once the round before is
    /// over. Seated players gone since are left out.
    pub fn start_heat(&mut self, event: u8, now: f64, mut spec: RaceSpec) -> Result<Vec<Out>, String> {
        if !self.hosting() {
            return Err("only the host starts the event".into());
        }
        if !race_event(event) || spec.circuit.is_none() {
            return Err("not a World Circuit race".into());
        }
        if self.round.as_ref().is_some_and(|r| !self.round_over_at(r, now)) {
            return Err("a round is under way".into());
        }
        spec.seats.retain(|&k| Some(k) == self.key || self.peers.get(&k).is_some_and(Peer::accepted));
        if spec.seats.is_empty() || spec.seats.len() > MAX_RACERS {
            return Err(format!("a heat takes 1 to {MAX_RACERS} players ({} seated)", spec.seats.len()));
        }
        Ok(self.race_round(event, now, spec))
    }

    fn race_round(&mut self, event: u8, now: f64, spec: RaceSpec) -> Vec<Out> {
        let number = self.rounds + 1;
        let at = now + START_DELAY;
        let circuit = spec.circuit.is_some();
        self.begin(event, number, at, now, Some(spec.clone()), circuit);
        vec![Out::all(Message::Race { event, round: number, at: at.max(0.0) as u64, spec })]
    }

    /// Our run's score, sent to all.
    pub fn submit(&mut self, score: i32, dnf: bool, now: f64) -> Vec<Out> {
        self.submit_heat(score, dnf, None, Vec::new(), now)
    }

    /// Our run's score, with a heat's place (ours) and order (the slots by
    /// place), sent to all.
    pub fn submit_heat(&mut self, score: i32, dnf: bool, place: Option<u8>, order: Vec<u8>, now: f64) -> Vec<Out> {
        let Some(r) = &mut self.round else { return Vec::new() };
        if r.scores.contains_key(&None) || !r.joined {
            return Vec::new();
        }
        r.scores.insert(None, (score, dnf));
        if let Some(p) = place {
            r.places.insert(None, p);
        }
        if r.order.is_none() && !order.is_empty() {
            r.order = Some(order.clone());
        }
        r.done_at = Some(now);
        vec![Out::all(Message::Score { round: r.number, event: r.event, score, dnf, place: place.unwrap_or(0xFF), order })]
    }

    fn round_over_at(&self, r: &Round, now: f64) -> bool {
        let others_in = r.entrants.iter().all(|k| r.scores.contains_key(&Some(*k)));
        if !r.joined {
            return others_in || now - r.at >= WATCH_WAIT;
        }
        let all_in = r.scores.contains_key(&None) && others_in;
        all_in || r.done_at.is_some_and(|t| now - t >= RESULTS_WAIT)
    }

    /// The round's results are complete: every entrant's score in, or the
    /// wait over.
    pub fn round_over(&self, now: f64) -> bool {
        self.round.as_ref().is_some_and(|r| self.round_over_at(r, now))
    }

    /// The round's results, best first (a run not finished after every
    /// finished one; those still riding last).
    pub fn results(&self) -> Vec<Row> {
        let Some(r) = &self.round else { return Vec::new() };
        let mine = r.joined.then(|| Row { name: self.me.hello.name.clone(), me: true, score: r.scores.get(&None).copied() });
        let mut rows: Vec<Row> = mine
            .into_iter()
            .chain(r.entrants.iter().map(|k| Row { name: self.peers.get(k).map_or("?", |p| p.name()).to_string(), me: false, score: r.scores.get(&Some(*k)).copied() }))
            .collect();
        rows.sort_by_key(|row| match row.score {
            Some((s, false)) => (0, -i64::from(s)),
            Some((s, true)) => (1, -i64::from(s)),
            None => (2, 0),
        });
        rows
    }

    /// A World Circuit heat's players through to the next heat: the
    /// round's seats at its first three places (its order), in place
    /// order; none for a final or a round that isn't a heat.
    pub fn heat_through(&self) -> Vec<PeerKey> {
        let Some(r) = &self.round else { return Vec::new() };
        let (Some(spec), Some(order)) = (&r.race, &r.order) else { return Vec::new() };
        if spec.circuit.as_ref().is_none_or(|c| c.heat >= crate::circuit::HEATS) {
            return Vec::new();
        }
        order.iter().take(crate::circuit::THROUGH).filter_map(|&s| spec.seats.get(usize::from(s)).copied()).collect()
    }

    /// Whether `key` (ours with our own key) has left the round's results
    /// with its Continue ([`Activity::Continued`] for this round), and
    /// whether it is still here.
    pub fn continued(&self, key: PeerKey) -> (bool, bool) {
        let Some(r) = &self.round else { return (false, false) };
        let (activity, here) = if Some(key) == self.key {
            (self.activity, true)
        } else {
            self.peers.get(&key).map_or((Activity::FreeRide, false), |p| (p.activity, p.accepted()))
        };
        (activity == Activity::Continued { event: r.event, round: r.number }, here)
    }

    /// The host's next heat may start: every player through and still
    /// here has pressed Continue, or `waited` (ms since the heat's results
    /// were complete) has reached [`CONTINUE_WAIT`].
    pub fn heat_go(&self, waited: f64) -> bool {
        waited >= CONTINUE_WAIT
            || self.heat_through().into_iter().all(|k| {
                let (done, here) = self.continued(k);
                done || !here
            })
    }

    /// The round left behind (everyone back to free ride).
    pub fn end_round(&mut self) {
        self.round = None;
    }

    /// The peers whose riders to draw now: accepted, in our location, with
    /// a snapshot to show.
    pub fn ghosts(&self, now: f64) -> Vec<(PeerKey, Snapshot)> {
        self.accepted()
            .filter_map(|(k, p)| {
                let s = p.timeline.sample(now)?;
                (s.shown && s.location == self.location).then_some((k, s))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(name: &str, host: bool) -> Hello {
        Hello { data_hash: 7, host, name: name.into(), rider: "zoe".into(), worn: None, sim: 0 }
    }

    /// Two lobbies wired to each other: what one sends, the other receives
    /// (after `delay` ms), with their clocks `skew` ms apart.
    struct Pair {
        a: Lobby,
        b: Lobby,
        now: f64,
        skew: f64,
    }

    const A: PeerKey = 1;
    const B: PeerKey = 2;

    impl Pair {
        fn new() -> Pair {
            let mut a = Lobby::new(hello("Ann", true));
            let mut b = Lobby::new(hello("Bob", false));
            (a.key, b.key) = (Some(A), Some(B));
            let mut p = Pair { a, b, now: 0.0, skew: 3_000.0 };
            let (oa, ob) = (p.a.joined(B, p.now), p.b.joined(A, p.now + p.skew));
            p.deliver(oa, ob);
            p
        }
        /// `from_a` to b, `from_b` to a, and their answers, till quiet.
        fn deliver(&mut self, mut from_a: Vec<Out>, mut from_b: Vec<Out>) {
            while !from_a.is_empty() || !from_b.is_empty() {
                self.now += 10.0;
                let mut next_b = Vec::new();
                for o in from_a.drain(..) {
                    next_b.extend(self.b.receive(A, &o.msg.encode(), self.now + self.skew));
                }
                let mut next_a = Vec::new();
                for o in from_b.drain(..) {
                    next_a.extend(self.a.receive(B, &o.msg.encode(), self.now));
                }
                (from_a, from_b) = (next_a, next_b);
            }
        }
        fn tick(&mut self, ms: f64) {
            let end = self.now + ms;
            while self.now < end {
                self.now += 50.0;
                let (oa, ob) = (self.a.tick(self.now), self.b.tick(self.now + self.skew));
                self.deliver(oa, ob);
            }
        }
    }

    #[test]
    fn they_meet_and_agree_on_the_host() {
        let p = Pair::new();
        assert!(p.a.peers[&B].accepted() && p.b.peers[&A].accepted());
        assert_eq!((p.a.host(), p.b.host()), (Some(Host::Me), Some(Host::Peer(A))));
        assert_eq!(p.b.peers[&A].name(), "Ann");
    }

    #[test]
    fn two_hosts_the_smaller_id_wins() {
        let mut a = Lobby::new(hello("Ann", true));
        a.key = Some(5);
        a.receive(3, &Message::Hello(hello("Cy", true)).encode(), 0.0);
        assert_eq!(a.host(), Some(Host::Peer(3)));
        a.receive(9, &Message::Hello(hello("Di", true)).encode(), 0.0);
        assert_eq!(a.host(), Some(Host::Peer(3)));
    }

    #[test]
    fn other_data_or_another_version_is_refused_and_ignored() {
        let mut a = Lobby::new(hello("Ann", true));
        a.receive(3, &Message::Hello(Hello { data_hash: 8, ..hello("Cy", false) }).encode(), 0.0);
        assert!(!a.peers[&3].accepted());
        assert!(a.notices.back().unwrap().1.contains("other game data"), "{:?}", a.notices);
        // Its riders aren't drawn, its score isn't taken.
        a.receive(3, &Message::State(Snapshot::default()).encode(), 0.0);
        assert!(a.peers[&3].timeline.newest().is_none());
        let mut old = Message::Bye.encode();
        old[2..4].copy_from_slice(&(PROTOCOL + 1).to_le_bytes());
        a.receive(4, &old, 0.0);
        assert!(a.peers[&4].refused.as_ref().unwrap().contains("another version"));
    }

    #[test]
    fn the_start_is_the_same_moment_on_both_clocks() {
        let mut p = Pair::new();
        // Pings settle the offset.
        p.tick(5_000.0);
        let (offset, rtt) = p.b.host_offset.unwrap();
        assert!((offset + p.skew).abs() <= rtt / 2.0 + 1.0, "offset {offset}, rtt {rtt}");
        let out = p.a.pick(Some(8)).unwrap();
        p.deliver(out, Vec::new());
        assert_eq!(p.b.pick, Some(8));
        // Not ready: refused.
        assert!(p.a.start(p.now).unwrap_err().contains("Bob"));
        let out = p.b.set_ready(true, p.now + p.skew);
        p.deliver(Vec::new(), out);
        let out = p.a.start(p.now).unwrap();
        p.deliver(out, Vec::new());
        let (ra, rb) = (p.a.round.clone().unwrap(), p.b.round.clone().unwrap());
        assert_eq!((ra.event, ra.number), (rb.event, rb.number));
        // The same instant: b's clock is skew ahead.
        assert!((rb.at - p.skew - ra.at).abs() <= 20.0, "{} vs {}", rb.at - p.skew, ra.at);
        assert!(!p.b.ready, "a round clears ready");
    }

    #[test]
    fn every_player_knows_its_round_trip_to_the_others() {
        let mut p = Pair::new();
        p.tick(5_000.0);
        // `deliver` takes 10 ms a hop: 20 ms there and back.
        for rtt in [p.a.peers[&B].rtt, p.b.peers[&A].rtt] {
            assert!(rtt.is_some_and(|r| (r - 20.0).abs() < 1.0), "{rtt:?}");
        }
        // The host's clock still from the host alone.
        let (offset, _) = p.b.host_offset.unwrap();
        assert!((offset + p.skew).abs() <= 11.0, "offset {offset}");
        assert!(p.a.host_offset.is_none());
    }

    #[test]
    fn scores_make_the_results_and_a_leaver_is_not_waited_for() {
        let mut p = Pair::new();
        p.tick(1_000.0);
        let out = p.a.pick(Some(11)).unwrap();
        p.deliver(out, Vec::new());
        let out = p.b.set_ready(true, p.now + p.skew);
        p.deliver(Vec::new(), out);
        let out = p.a.start(p.now).unwrap();
        p.deliver(out, Vec::new());
        let out = p.a.submit(12_000, false, p.now);
        p.deliver(out, Vec::new());
        assert!(!p.a.round_over(p.now));
        assert_eq!(p.a.results()[1].score, None);
        let out = p.b.submit(15_500, false, p.now + p.skew);
        p.deliver(Vec::new(), out);
        assert!(p.a.round_over(p.now) && p.b.round_over(p.now + p.skew));
        let names: Vec<_> = p.a.results().into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["Bob", "Ann"]);
        // Another round, b leaves mid-run: not waited for.
        let out = p.b.set_ready(true, p.now + p.skew);
        p.deliver(Vec::new(), out);
        let out = p.a.start(p.now).unwrap();
        p.deliver(out, Vec::new());
        assert_eq!(p.a.round.as_ref().unwrap().number, 2);
        p.a.submit(1, true, p.now);
        assert!(!p.a.round_over(p.now));
        p.a.left(B, p.now);
        assert!(p.a.round_over(p.now));
        // Alone, the wait ends it too.
        let mut solo = Lobby::new(hello("Ann", true));
        solo.pick(Some(5)).unwrap();
        solo.start(0.0).unwrap();
        solo.round.as_mut().unwrap().entrants.push(9);
        solo.submit(5, false, 100.0);
        assert!(!solo.round_over(100.0) && solo.round_over(100.0 + RESULTS_WAIT));
    }

    #[test]
    fn a_race_seats_the_host_first_and_agrees_on_its_set_up() {
        let mut p = Pair::new();
        p.tick(1_000.0);
        let out = p.a.pick(Some(0)).unwrap();
        p.deliver(out, Vec::new());
        assert_eq!(p.b.pick, Some(0));
        let out = p.b.set_ready(true, p.now + p.skew);
        p.deliver(Vec::new(), out);
        assert!(p.a.start(p.now).is_err(), "a race needs its set-up");
        let out = p.a.start_race(p.now, [1, 2, 3, 4, 5, 6], 2, 8).unwrap();
        p.deliver(out, Vec::new());
        let (ra, rb) = (p.a.round.clone().unwrap(), p.b.round.clone().unwrap());
        assert_eq!(ra.race, rb.race);
        assert_eq!(ra.race.as_ref().unwrap().seats, vec![A, B]);
        assert_eq!((ra.slot(p.a.key), rb.slot(p.b.key)), (Some(0), Some(1)));
        assert_eq!((ra.entrants.clone(), rb.entrants.clone()), (vec![B], vec![A]));
        // Other gameplay mods: refused, naming who.
        let mut q = Pair::new();
        q.b.me.hello.sim = 9;
        let (oa, ob) = (q.a.joined(B, q.now), q.b.joined(A, q.now + q.skew));
        q.deliver(oa, ob);
        q.a.pick(Some(2)).unwrap();
        let out = q.b.set_ready(true, q.now + q.skew);
        q.deliver(Vec::new(), out);
        assert!(q.a.start_race(q.now, [0; 6], 2, 8).unwrap_err().contains("Bob"));
    }

    #[test]
    fn only_the_host_picks_and_only_score_events_or_races() {
        let mut p = Pair::new();
        assert!(p.b.pick(Some(8)).is_err());
        assert!(p.a.pick(Some(14)).is_err(), "Happiness's free ride isn't a round");
        // A pick from a non-host is ignored.
        p.a.receive(B, &Message::Pick { event: Some(5), circuit: false }.encode(), p.now);
        assert_eq!(p.a.pick, None);
    }

    /// World Circuit: only players whose career has the event open join
    /// (and are waited for); the others watch, told so.
    #[test]
    fn world_circuit_takes_those_with_the_event_open() {
        let mut p = Pair::new();
        p.tick(1_000.0);
        let out = p.a.set_open(0b11 | 1 << 9, p.now);
        p.deliver(out, Vec::new());
        // Bob: Snow Jam only (index 0); Metro-City (1) not open.
        let out = p.b.set_open(0b01, p.now + p.skew);
        p.deliver(Vec::new(), out);
        assert_eq!(p.a.peers[&B].open, 0b01);
        let out = p.a.pick_circuit(Some(1), true).unwrap();
        p.deliver(out, Vec::new());
        assert!(p.b.circuit && p.b.pick == Some(1));
        assert_eq!(p.a.left_out(), ["Bob"]);
        assert!(p.a.waiting_for().is_empty(), "Bob isn't waited for");
        assert_eq!(p.a.race_entrants(p.now), Ok(vec![A]));
        // Snow Jam: both, Bob waited for.
        p.a.pick_circuit(Some(0), true).unwrap();
        assert_eq!(p.a.waiting_for(), ["Bob"]);
        let out = p.b.set_ready(true, p.now + p.skew);
        p.deliver(Vec::new(), out);
        assert_eq!(p.a.race_entrants(p.now), Ok(vec![A, B]));
        // A score event in World Circuit Bob hasn't open: he watches.
        let out = p.a.pick_circuit(Some(9), true).unwrap();
        p.deliver(out, Vec::new());
        let out = p.a.start(p.now).unwrap();
        p.deliver(out, Vec::new());
        let (ra, rb) = (p.a.round.clone().unwrap(), p.b.round.clone().unwrap());
        assert!(ra.circuit && ra.joined && rb.circuit && !rb.joined);
        assert!(ra.entrants.is_empty() && rb.entrants == vec![A]);
        assert!(p.b.submit(5, false, p.now).is_empty(), "a watcher sends no score");
        let out = p.a.submit(10, false, p.now);
        p.deliver(out, Vec::new());
        assert!(p.a.round_over(p.now) && p.b.round_over(p.now + p.skew));
        assert_eq!(p.b.results().len(), 1);
    }

    /// A World Circuit race's heats: each its own round, the players
    /// through seated again without a ready, the places and order shared.
    #[test]
    fn heats_follow_one_another() {
        let mut p = Pair::new();
        p.tick(1_000.0);
        for (o, b) in [(p.a.set_open(1, p.now), false), (p.b.set_open(1, p.now + p.skew), true)] {
            if b { p.deliver(Vec::new(), o) } else { p.deliver(o, Vec::new()) }
        }
        p.a.pick_circuit(Some(0), true).unwrap();
        let out = p.b.set_ready(true, p.now + p.skew);
        p.deliver(Vec::new(), out);
        let heat = |n| Some(crate::msg::HeatSpec { heat: n, ai: vec![(1, 0); 4], difficulty: None });
        let seats = p.a.race_entrants(p.now).unwrap();
        let out = p.a.start_heat(0, p.now, RaceSpec { seed: [1; 6], seats, input_delay: 2, max_rollback: 8, circuit: heat(1) }).unwrap();
        p.deliver(out, Vec::new());
        assert_eq!(p.b.round.as_ref().unwrap().race.as_ref().unwrap().circuit, heat(1));
        assert!(p.a.start_heat(0, p.now, RaceSpec { seats: vec![A, B], circuit: heat(2), ..Default::default() }).is_err(), "under way");
        let out = p.a.submit_heat(-4000, false, Some(0), vec![0, 1, 2, 3, 4, 5], p.now);
        p.deliver(out, Vec::new());
        let out = p.b.submit_heat(-4100, false, Some(1), vec![0, 1, 2, 3, 4, 5], p.now + p.skew);
        p.deliver(Vec::new(), out);
        let r = p.a.round.clone().unwrap();
        assert_eq!((r.places.get(&Some(B)), r.order.as_deref()), (Some(&1), Some(&[0u8, 1, 2, 3, 4, 5][..])));
        assert!(p.a.round_over(p.now));
        // The semi-final: Bob alone (Ann out), no ready asked; Ann watches.
        let out = p.a.start_heat(0, p.now, RaceSpec { seed: [2; 6], seats: vec![B], input_delay: 2, max_rollback: 8, circuit: heat(2) }).unwrap();
        p.deliver(out, Vec::new());
        let (ra, rb) = (p.a.round.clone().unwrap(), p.b.round.clone().unwrap());
        assert_eq!((ra.number, ra.joined, rb.joined), (2, false, true));
        assert_eq!(rb.slot(p.b.key), Some(0));
        assert!(!p.a.round_over(p.now));
        let out = p.b.submit_heat(-3900, false, Some(2), vec![1, 2, 0, 3, 4, 5], p.now + p.skew);
        p.deliver(Vec::new(), out);
        assert!(p.a.round_over(p.now));
    }

    /// After a heat the host waits for every player through to press
    /// Continue (each status's `Continued`), or for the timeout; a player
    /// out, or gone, isn't waited for.
    #[test]
    fn the_next_heat_waits_for_those_through() {
        let mut p = Pair::new();
        p.tick(1_000.0);
        for (o, b) in [(p.a.set_open(1, p.now), false), (p.b.set_open(1, p.now + p.skew), true)] {
            if b { p.deliver(Vec::new(), o) } else { p.deliver(o, Vec::new()) }
        }
        p.a.pick_circuit(Some(0), true).unwrap();
        let out = p.b.set_ready(true, p.now + p.skew);
        p.deliver(Vec::new(), out);
        let heat = Some(crate::msg::HeatSpec { heat: 1, ai: vec![(1, 0); 4], difficulty: None });
        let seats = p.a.race_entrants(p.now).unwrap();
        let out = p.a.start_heat(0, p.now, RaceSpec { seed: [1; 6], seats, input_delay: 2, max_rollback: 8, circuit: heat }).unwrap();
        p.deliver(out, Vec::new());
        // Bob first, Ann second: both through.
        let order = vec![1, 0, 2, 3, 4, 5];
        let out = p.a.submit_heat(-4100, false, Some(1), order.clone(), p.now);
        p.deliver(out, Vec::new());
        let out = p.b.submit_heat(-4000, false, Some(0), order, p.now + p.skew);
        p.deliver(Vec::new(), out);
        assert_eq!((p.a.heat_through(), p.b.heat_through()), (vec![B, A], vec![B, A]));
        assert!(!p.a.heat_go(0.0));
        // The host's own Continue isn't enough; Bob's status brings his.
        let round = p.a.round.as_ref().unwrap().number;
        let out = p.a.set_activity(Activity::Continued { event: 0, round }, p.now);
        p.deliver(out, Vec::new());
        assert_eq!((p.a.continued(A), p.a.continued(B)), ((true, true), (false, true)));
        assert!(!p.a.heat_go(10_000.0));
        assert!(p.a.heat_go(CONTINUE_WAIT), "the timeout");
        let out = p.b.set_activity(Activity::Continued { event: 0, round }, p.now + p.skew);
        p.deliver(Vec::new(), out);
        assert_eq!(p.b.continued(A), (true, true), "who's ready shows on every machine");
        assert!(p.a.heat_go(0.0));
        // A Continue of another round doesn't count; a player gone isn't
        // waited for.
        let out = p.b.set_activity(Activity::Continued { event: 0, round: round + 1 }, p.now + p.skew);
        p.deliver(Vec::new(), out);
        assert!(!p.a.heat_go(0.0));
        p.a.left(B, p.now);
        assert!(p.a.heat_go(0.0));
        // Ann out (fourth): only Bob through, and the final none.
        p.a.round.as_mut().unwrap().order = Some(vec![1, 2, 3, 0, 4, 5]);
        assert_eq!(p.a.heat_through(), vec![B]);
        p.a.round.as_mut().unwrap().race.as_mut().unwrap().circuit.as_mut().unwrap().heat = 3;
        assert!(p.a.heat_through().is_empty());
    }

    #[test]
    fn ghosts_are_the_accepted_peers_in_our_location() {
        let mut p = Pair::new();
        p.a.location = 14;
        let s = |seq, location| Message::State(Snapshot { seq, time: seq * 40, location, ..Default::default() }).encode();
        p.a.receive(B, &s(1, 14), 100.0);
        p.a.receive(B, &s(2, 14), 140.0);
        assert_eq!(p.a.ghosts(300.0).len(), 1);
        p.a.location = 8;
        assert!(p.a.ghosts(300.0).is_empty());
        // Gone stale.
        p.a.location = 14;
        assert!(p.a.ghosts(140.0 + crate::interp::STALE + 1.0).is_empty());
    }
}
