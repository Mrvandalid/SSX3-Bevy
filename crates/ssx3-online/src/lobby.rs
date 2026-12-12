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
//! one whose peer id is smaller (each sees the same). Each player's status
//! carries its claim to host, a term: the player who asked to host claims
//! term 1; the best claim (the highest term, then the smaller peer id)
//! hosts. **The host gone** (`docs/online.md`, *Reconnecting*), the player
//! with the smallest peer id left in the room claims the next term and
//! hosts: the pick, the rounds and a World Circuit event go on from it. A
//! host who comes back finds a higher term than its own and doesn't take
//! the room back. A room where nobody ever asked to host has no host.
//! The host picks an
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
//! **Rejoining.** A player gone (its connection closed: its game or its
//! network) is remembered by its player id ([`Hello::player`], made once
//! and kept in its settings), never by its name; a hello with that id from
//! a new peer id is the same player back ([`Lobby::rejoins`]: the game
//! gives it its seat in a World Circuit event's next heat, or its rider
//! back in a race under way, [`Message::Retake`]). One that joins while a
//! round is under way is told to watch it ([`Message::Watch`]).
//!
//! **Names.** Players under the same name are told apart by a number after
//! it in the order they first joined the room ([`display_names`]: Ann, Ann
//! 2), every machine alike; a player gone keeps its place in that order.
//!
//! **World Circuit.** The host's pick may be World Circuit's ([`Lobby::
//! circuit`]): each player says in its status which events its own career
//! has open ([`Lobby::open`]), and only those join (the others watch: the
//! round goes on without them); a race's heats follow one another
//! ([`Lobby::start_heat`], [`crate::circuit`]).
//!
//! **Invitations** ([`crate::invite`]; `docs/online.md`, *Events from the
//! free ride*). Outside the host's picks, any player entering an event
//! from its free ride invites the room ([`Lobby::invite`]); those who say
//! yes ride it as a round the starter runs ([`Lobby::runs_round`]: its
//! start, its next heats), sent only to them ([`Round::members`]), the
//! others riding on free. A round's start is taken from the host, from
//! the starter of an invitation we said yes to, or from the round's own
//! runner; its moment is put on our clock by the sender's offset (each
//! player's pongs measure every other's clock).

use std::collections::{BTreeMap, VecDeque};

use crate::interp::Timeline;
use crate::invite::{ANSWER_GRACE, Invite, Offer, SHOWN_FOR};
use crate::msg::{Activity, DecodeError, Hello, MAX_RACERS, Message, PROTOCOL, RaceSpec, SeatInfo, Snapshot};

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
/// After connecting (ms), how long before a player may take over a host
/// gone: time to hear the room first.
pub const CLAIM_AFTER: f64 = 8_000.0;
/// A round we watch is over once none of its riders is still in it (its
/// statuses), at least this long after it began (ms).
const WATCH_SETTLE: f64 = 5_000.0;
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
    /// Our name as the room shows it ([`display_names`]).
    pub display: String,
}

/// A player on another version of the game refused, saying which each has
/// (`docs/updates.md`: the older one updates).
pub fn other_version(name: &str, theirs: &str, ours: &str) -> String {
    let theirs = if theirs.is_empty() { "an older version" } else { theirs };
    format!("{name} has {theirs}, you have {ours}: update to play together (refused)")
}

/// The names the room shows ([module docs](self)) for players given as
/// (player id, name, when it first joined), in that order: a name taken
/// by more than one player gets a number after it from the second on, by
/// when each first joined (then by player id). The same on every machine,
/// whoever is asked.
pub fn display_names(players: &[(u64, &str, u64)]) -> Vec<String> {
    players
        .iter()
        .map(|&(id, name, since)| {
            let before = players.iter().filter(|&&(i, n, s)| n == name && i != id && (s, i) < (since, id)).count();
            if before == 0 { name.to_string() } else { format!("{name} {}", before + 1) }
        })
        .collect()
}

/// A player gone, as remembered: its peer id then, when, its name and when
/// it first joined.
#[derive(Debug, Clone, PartialEq)]
struct Gone {
    key: PeerKey,
    at: f64,
    name: String,
    since: u64,
}

/// The race's server's word to take our rider back in a race under way
/// ([`Message::Retake`]), for the game to take: `from` the server (whom
/// we ask for the state and tell we have caught up).
#[derive(Debug, Clone, PartialEq)]
pub struct Retake {
    pub from: PeerKey,
    pub round: u32,
    pub event: u8,
    pub slot: usize,
    pub spec: RaceSpec,
    pub seats: Vec<SeatInfo>,
}

/// The race's server's word that a race's session begins again
/// ([`Message::Handover`]): `from` the server, whom we answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handover {
    pub from: PeerKey,
    pub round: u32,
    pub at: u32,
    pub generation: u8,
    pub slots: Vec<(u8, PeerKey)>,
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
    /// Its claim to host (the term), once its status said; before, its
    /// hello's (1 if it asked to host).
    pub claim: Option<u32>,
    /// Its name as the room shows it ([`display_names`]).
    pub display: String,
    /// Its clock minus ours (ms), and the round trip it was measured on
    /// (the quickest): a round it starts put on our clock.
    pub offset: Option<(f64, f64)>,
    /// Its `bumping` option, as its status said.
    pub bumping: bool,
    /// How far down its location's course its rider is (0–254, 255
    /// unknown) and the heat it rides (0 none), as its status says.
    pub progress: u8,
    pub heat: u8,
    /// Its game paused in the free ride, as its status says
    /// ([`crate::pause`]): its rider braking to a stop, not to be bumped.
    pub paused: bool,
    /// Its invitation to the room, as it came to us (whether shown to us or
    /// not): joinable while its countdown runs ([`Lobby::join_offer`]),
    /// gone once it says it's over.
    pub offering: Option<Offering>,
}

/// A player's invitation to the room as we heard of it: its id, the event,
/// whether World Circuit's, where, and its countdown's end (our clock).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Offering {
    pub id: u32,
    pub event: u8,
    pub circuit: bool,
    pub location: u8,
    pub until: f64,
}

impl Offering {
    /// Its countdown still running at `now`.
    pub fn open(&self, now: f64) -> bool {
        now < self.until
    }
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

    /// Its name as the room shows it (told apart from another player's
    /// under the same name, [`display_names`]).
    pub fn name(&self) -> &str {
        if !self.display.is_empty() {
            return &self.display;
        }
        self.hello.as_ref().map_or("?", |h| h.name.as_str())
    }

    /// Its claim to host: the term (0: none).
    pub fn claim(&self) -> u32 {
        self.claim.unwrap_or_else(|| u32::from(self.hello.as_ref().is_some_and(|h| h.host)))
    }

    /// In round `round` still: loading or riding it.
    fn riding(&self, round: u32) -> bool {
        matches!(self.activity, Activity::Loading { round: r, .. } | Activity::Running { round: r, .. } if r == round)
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
    pub fn to(key: PeerKey, msg: Message) -> Out {
        Out { to: To::Peer(key), msg, reliable: true }
    }
    pub fn all(msg: Message) -> Out {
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
    /// When we heard of it (our clock).
    pub begun: f64,
    /// Told to watch it as we joined (or came back) while it was under way.
    pub late: bool,
    /// Who started it (the room's host, or an invitation's starter): who
    /// runs it while here ([`Lobby::runs_round`]).
    pub by: Option<PeerKey>,
    /// An invitation's round: its players (ours aside), to whom its starts
    /// go; empty, the whole room's (the host's pick).
    pub members: Vec<PeerKey>,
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
    /// Our claim to host: the term (0: none; 1 to begin with if we asked
    /// to host), and the highest term heard in the room.
    pub claim: u32,
    term: u32,
    /// When we last got a peer id from the signalling server (our clock).
    connected_at: Option<f64>,
    /// The host as last seen, for noticing a change.
    last_host: Option<PeerKey>,
    /// The players gone, by player id.
    gone: BTreeMap<u64, Gone>,
    /// Players back under a new peer id (the old, the new), for the game to
    /// take (`std::mem::take`).
    pub rejoins: Vec<(PeerKey, PeerKey)>,
    /// For the game to take: the server's word to take our rider back, the
    /// pads of the race we follow (round, first tick, data), the asks for
    /// a race's state we serve (who, round, its slot, whether the state or the pads
    /// from tick 0), the parts of the state of the race we follow (round,
    /// tick, total, offset, data), the players caught up with a race we
    /// serve (who, round, tick), the races' sessions begun again (proposed),
    /// the answers to those we proposed (who, round, generation, yes) and
    /// the server's word on them (round, generation, go).
    pub retake: Option<Retake>,
    pub pads: Vec<(u32, u32, Vec<u8>)>,
    pub state_asks: Vec<(PeerKey, u32, u8, bool)>,
    pub state_chunks: Vec<(u32, u32, u32, u32, Vec<u8>)>,
    pub caught_up: Vec<(PeerKey, u32, u32)>,
    /// The race starts' sums heard (`Message::StartSum`): the sender, the
    /// round, the sums; the game compares them before its session begins.
    pub start_sums: Vec<(PeerKey, u32, Vec<u64>)>,
    pub handovers: Vec<Handover>,
    pub handover_acks: Vec<(PeerKey, u32, u8, bool)>,
    pub handover_gos: Vec<(u32, u8, bool)>,
    /// Invitations ([`crate::invite`]): ours to the room, and one to us;
    /// the starter whose invitation we said yes to (and when), whose start
    /// we take; whether we may be invited now (the game's: riding free,
    /// no event of our own).
    pub offer: Option<Offer>,
    pub invite: Option<Invite>,
    offers: u32,
    pub joining: Option<(PeerKey, f64)>,
    pub free: bool,
    /// Our `bumping` option, and the knocks other players' riders gave
    /// ours, for the game to take ([`crate::bump`]).
    pub bumping: bool,
    pub bumps: Vec<(PeerKey, crate::bump::Knock)>,
    /// Our game paused in the free ride ([`crate::pause`],
    /// [`Lobby::set_paused`]).
    pub paused: bool,
    /// Our punches that crashed another player's rider, as its machine
    /// told us (the punch's id).
    pub knocked_down: Vec<(PeerKey, u32)>,
    /// Our rider's progress down its location's course (0–254, 255
    /// unknown) and the heat we ride (0 none), told in our status every
    /// few seconds.
    pub progress: u8,
    pub heat: u8,
}

impl Lobby {
    pub fn new(hello: Hello) -> Lobby {
        let claim = u32::from(hello.host);
        let display = hello.name.clone();
        Lobby { me: Me { hello, display }, last_ping: f64::NEG_INFINITY, last_ping_peers: f64::NEG_INFINITY, last_status: f64::NEG_INFINITY, claim, term: claim, progress: 255, ..Default::default() }
    }

    /// Our peer id from the signalling server (a connection made, or made
    /// again).
    pub fn connected(&mut self, key: PeerKey, now: f64) {
        self.key = Some(key);
        self.connected_at = Some(now);
    }

    /// Our connection to the room lost (the signalling server or the
    /// socket): every peer gone at once, which is no reason to take the
    /// room over; a round we only watched is left (the host tells us of it
    /// again as we come back).
    pub fn disconnected(&mut self, now: f64) {
        for (k, p) in std::mem::take(&mut self.peers) {
            if let Some(h) = p.hello.as_ref().filter(|_| p.refused.is_none()) {
                self.gone.insert(h.player, Gone { key: k, at: now, name: h.name.clone(), since: h.since });
            }
        }
        (self.key, self.connected_at, self.host_offset, self.pings, self.last_host) = (None, None, None, 0, None);
        if self.round.as_ref().is_some_and(|r| !r.joined) {
            self.round = None;
        }
        (self.offer, self.invite, self.joining) = (None, None, None);
        self.notice(now, "the connection to the room was lost".into());
    }

    /// Our name as the room shows it.
    pub fn my_name(&self) -> &str {
        &self.me.display
    }

    /// A player's seat in a race as this machine sees it now: its name
    /// shown, its hello's rider and outfit (ours, or a peer's; default for
    /// one not heard from).
    pub fn seat_info(&self, key: PeerKey) -> SeatInfo {
        if Some(key) == self.key {
            let h = &self.me.hello;
            return SeatInfo { name: self.my_name().to_string(), rider: h.rider.clone(), worn: h.worn.clone() };
        }
        let Some(p) = self.peers.get(&key) else { return SeatInfo::default() };
        let h = p.hello.clone().unwrap_or_default();
        SeatInfo { name: p.name().to_string(), rider: h.rider, worn: h.worn }
    }

    /// The names shown, worked out again ([`display_names`]): ours, the
    /// players here and those gone (who keep their place).
    fn rename(&mut self) {
        let h = &self.me.hello;
        let mut who: Vec<(u64, &str, u64)> = vec![(h.player, h.name.as_str(), h.since)];
        let here: Vec<PeerKey> = self.accepted().map(|(k, _)| k).collect();
        for k in &here {
            if let Some(h) = self.peers[k].hello.as_ref() {
                who.push((h.player, h.name.as_str(), h.since));
            }
        }
        for (&id, g) in &self.gone {
            if !who.iter().any(|w| w.0 == id) {
                who.push((id, g.name.as_str(), g.since));
            }
        }
        let names = display_names(&who);
        self.me.display = names[0].clone();
        for (k, n) in here.iter().zip(&names[1..]) {
            if let Some(p) = self.peers.get_mut(k) {
                p.display = n.clone();
            }
        }
    }

    /// A race's seats changed (a player taking its rider back, `slots` its
    /// session's new seats): the round's seats and entrants with them.
    pub fn reseat(&mut self, slots: &[(u8, PeerKey)]) {
        let me = self.key;
        let Some(r) = self.round.as_mut() else { return };
        let Some(spec) = r.race.as_mut() else { return };
        for &(k, key) in slots {
            let Some(seat) = spec.seats.get_mut(usize::from(k)) else { continue };
            if *seat != key {
                let old = std::mem::replace(seat, key);
                r.entrants.retain(|&e| e != old);
                if Some(key) != me && !r.entrants.contains(&key) {
                    r.entrants.push(key);
                }
            }
        }
    }

    fn notice(&mut self, now: f64, s: String) {
        self.notices.push_back((now, s));
        while self.notices.len() > NOTICES {
            self.notices.pop_front();
        }
    }

    fn status(&self) -> Message {
        Message::Status { ready: self.ready, location: self.location, activity: self.activity, open: self.open, host: self.claim, bumping: self.bumping, progress: self.progress, heat: self.heat, paused: self.paused }
    }

    /// Our `bumping` option (`docs/online.md`, *Bumping*), told to the
    /// room in our status.
    pub fn set_bumping(&mut self, bumping: bool, now: f64) -> Vec<Out> {
        if self.bumping == bumping {
            return Vec::new();
        }
        self.bumping = bumping;
        self.status_now(now)
    }

    /// Our game paused in the free ride ([`crate::pause`]), told to the
    /// room in our status.
    pub fn set_paused(&mut self, paused: bool, now: f64) -> Vec<Out> {
        if self.paused == paused {
            return Vec::new();
        }
        self.paused = paused;
        self.status_now(now)
    }

    /// The best claim to host among the peers here: (term, peer id).
    fn best_claim(&self) -> Option<(u32, PeerKey)> {
        self.accepted().map(|(k, p)| (p.claim(), k)).filter(|c| c.0 > 0).min_by_key(|&(t, k)| (std::cmp::Reverse(t), k))
    }

    /// Who hosts ([module docs](self)): the best claim, ours or a peer's
    /// (the highest term, then the smaller peer id); with none here but a
    /// host once (a term heard), the player with the smallest peer id here,
    /// who takes it over ([`Lobby::tick`]).
    pub fn host(&self) -> Option<Host> {
        let me = self.key.unwrap_or(0);
        let mine = (self.claim > 0).then_some((self.claim, me));
        match (mine, self.best_claim()) {
            (Some((mt, m)), Some((t, k))) if t > mt || (t == mt && k < m) => Some(Host::Peer(k)),
            (Some(_), _) => Some(Host::Me),
            (None, Some((_, k))) => Some(Host::Peer(k)),
            (None, None) if self.term > 0 => match self.accepted().map(|(k, _)| k).min() {
                Some(k) if self.key.is_none_or(|m| k < m) => Some(Host::Peer(k)),
                _ => Some(Host::Me),
            },
            (None, None) => None,
        }
    }

    /// The host's peer id (ours when we host).
    fn host_key(&self) -> Option<PeerKey> {
        match self.host()? {
            Host::Me => self.key,
            Host::Peer(k) => Some(k),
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
        let mut out = vec![Out::to(key, Message::Hello(self.me.hello.clone())), Out::to(key, self.status())];
        if self.hosting() {
            out.push(Out::to(key, Message::Pick { event: self.pick, circuit: self.circuit }));
            // A round under way: the newcomer watches it.
            if let Some(r) = self.round.as_ref().filter(|r| r.members.is_empty() && !self.round_over_at(r, now)) {
                out.push(Out::to(key, Message::Watch { event: r.event, round: r.number, circuit: r.circuit, race: r.race.clone() }));
            }
        }
        out
    }

    /// A peer gone (its connection closed, or its goodbye).
    pub fn left(&mut self, key: PeerKey, now: f64) {
        if let Some(p) = self.peers.remove(&key)
            && p.accepted()
        {
            let hosted = self.last_host == Some(key);
            self.notice(now, format!("{} left{}", p.name(), if hosted { " (the host)" } else { "" }));
            if let Some(h) = &p.hello {
                self.gone.insert(h.player, Gone { key, at: now, name: h.name.clone(), since: h.since });
            }
        }
        if let Some(r) = &mut self.round {
            r.entrants.retain(|&k| k != key);
        }
        if let Some(o) = &mut self.offer {
            o.left(key);
        }
        if self.invite.as_ref().is_some_and(|i| i.from == key) {
            let name = self.invite.take().map(|i| i.name).unwrap_or_default();
            self.notice(now, format!("{name} left: the invitation is off"));
        }
        if self.joining.is_some_and(|(k, _)| k == key) {
            self.joining = None;
        }
    }

    /// A packet from `key` at our clock's `now` (ms).
    pub fn receive(&mut self, key: PeerKey, bytes: &[u8], now: f64) -> Vec<Out> {
        let msg = match Message::decode(bytes) {
            Ok(m) => m,
            Err(DecodeError::OtherProtocol(v)) => {
                // A hello from a later protocol says the version and name.
                let other = Message::peek_hello(bytes).filter(|(game, _)| *game != self.me.hello.game);
                let p = self.peers.entry(key).or_default();
                if p.refused.is_none() || other.is_some() && p.refused.as_ref().is_some_and(|r| r.contains("another version of the online protocol")) {
                    let why = match other {
                        Some((game, name)) => other_version(&name, &game, &self.me.hello.game),
                        None => format!("a player runs another version of the online protocol ({v}; this build speaks {PROTOCOL}): refused"),
                    };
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
        // A round's start: the host's, or the starter's whose invitation we
        // took, or the round's own runner's (its next heat).
        let starts = from_host || self.joining.is_some_and(|(k, _)| k == key) || self.round.as_ref().is_some_and(|r| r.by == Some(key));
        let mut out = Vec::new();
        match msg {
            Message::Hello(_) => {}
            Message::Status { ready, location, activity, open, host, bumping, progress, heat, paused } => {
                if let Some(p) = self.peers.get_mut(&key) {
                    (p.ready, p.location, p.activity, p.open, p.claim, p.bumping, p.progress, p.heat, p.paused) = (ready, location, activity, open, Some(host), bumping, progress, heat, paused);
                }
                self.term = self.term.max(host);
            }
            Message::Watch { event, round, circuit, race } if from_host => {
                if self.round.as_ref().is_none_or(|r| r.number != round) {
                    self.begin_round(event, round, now, now, race, circuit, true, Some(key), Vec::new());
                }
            }
            // A race's server is any player riding it (`docs/online.md`,
            // *Taking a rider back*), not only the host.
            Message::Retake { round, event, slot, mut spec, seats } => {
                let (slot, me) = (usize::from(slot), self.key.unwrap_or(0));
                if slot < spec.seats.len() {
                    spec.seats[slot] = me;
                    let circuit = spec.circuit.is_some();
                    if self.round.as_ref().is_none_or(|r| r.number != round) {
                        self.begin_round(event, round, now, now, Some(spec.clone()), circuit, true, None, Vec::new());
                    }
                    if let Some(r) = self.round.as_mut() {
                        // Ours again: we ride it, its seats' players its
                        // entrants.
                        (r.joined, r.late, r.race) = (true, false, Some(spec.clone()));
                        r.entrants = spec.seats.iter().copied().filter(|&k| k != me).collect();
                    }
                    self.notice(now, "taking our rider back: following the race".into());
                    self.retake = Some(Retake { from: key, round, event, slot, spec, seats });
                }
            }
            Message::Pads { round, from, data } => self.pads.push((round, from, data)),
            Message::Bump { id, impulse, dir, punch, at } => self.bumps.push((key, crate::bump::Knock { id, impulse, dir, punch, at })),
            Message::KnockedDown { id } => self.knocked_down.push((key, id)),
            Message::StateAsk { round, slot, state } => self.state_asks.push((key, round, slot, state)),
            Message::StateChunk { round, tick, total, offset, data } => self.state_chunks.push((round, tick, total, offset, data)),
            Message::CaughtUp { round, tick } => self.caught_up.push((key, round, tick)),
            Message::StartSum { round, sums } => {
                self.start_sums.retain(|(k, r, _)| *k != key || *r != round);
                self.start_sums.push((key, round, sums));
                if self.start_sums.len() > 32 {
                    self.start_sums.remove(0);
                }
            }
            Message::Handover { round, at, generation, slots } => self.handovers.push(Handover { from: key, round, at, generation, slots }),
            Message::HandoverAck { round, generation, ok } => self.handover_acks.push((key, round, generation, ok)),
            // The handover holds: the round's seats with it, on every
            // machine (a host watching the race counts the player back).
            Message::HandoverGo { round, generation, go, slots } => {
                if go && self.round.as_ref().is_some_and(|r| r.number == round) {
                    self.reseat(&slots);
                }
                self.handover_gos.push((round, generation, go));
            }
            Message::Pick { event, circuit } if from_host => {
                self.pick = event.filter(|&e| round_event(e));
                self.circuit = circuit;
            }
            Message::Start { event, round, at, circuit, seats } if starts && score_event(event) => {
                // The sender's clock to ours; without a measure yet, the
                // message's own arrival (as if sent with no delay).
                let local = at as f64 - self.offset_of(key, from_host);
                let members = self.members_of(key, from_host, &seats);
                let seats = (!seats.is_empty()).then_some(seats);
                self.begin_round_seated(event, round, local, now, None, circuit, false, Some(key), members, seats);
            }
            Message::Race { event, round, at, spec } if starts && race_event(event) => {
                let local = at as f64 - self.offset_of(key, from_host);
                let circuit = spec.circuit.is_some();
                let members = self.members_of(key, from_host, &spec.seats);
                self.begin_round(event, round, local, now, Some(spec), circuit, false, Some(key), members);
            }
            Message::Invite { id, event, circuit, location, ms } => {
                if let Some(p) = self.peers.get_mut(&key) {
                    p.offering = Some(Offering { id, event, circuit, location, until: now + f64::from(ms).min(crate::invite::INVITE_FOR) });
                }
                out.extend(self.invited(key, id, event, circuit, location, ms, now));
            }
            Message::InviteAnswer { id, yes } => {
                let name = self.peers.get(&key).map_or("?", Peer::name).to_string();
                if let Some(o) = self.offer.as_mut()
                    && o.answer(key, id, yes, now)
                {
                    self.notice(now, format!("{name} {}", if yes { "joins" } else { "declined" }));
                }
            }
            Message::InviteOver { id, go } => {
                if let Some(p) = self.peers.get_mut(&key)
                    && p.offering.is_some_and(|o| o.id == id)
                {
                    p.offering = None;
                }
                if let Some(i) = self.invite.take_if(|i| i.id == id && i.from == key)
                    && !go
                    && i.answer == Some(true)
                {
                    self.notice(now, format!("{}: not ridden together after all", i.name));
                }
                if !go && self.joining.is_some_and(|(k, _)| k == key) {
                    self.joining = None;
                }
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
                if let Some(p) = self.peers.get_mut(&key)
                    && p.offset.is_none_or(|(_, best)| rtt <= best)
                {
                    p.offset = Some((offset, rtt));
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
        if h.host {
            self.term = self.term.max(1);
        }
        let first = self.peers.get(&key).is_none_or(|p| p.hello.is_none());
        // The same player (its id) under a new peer id while its old
        // connection hasn't closed yet (its game restarted): the old one is
        // gone.
        if first && h.data_hash == ours {
            let stale: Vec<PeerKey> = self.accepted().filter(|&(k, p)| k != key && p.hello.as_ref().is_some_and(|o| o.player == h.player)).map(|(k, _)| k).collect();
            for k in stale {
                self.left(k, now);
            }
        }
        let our_game = self.me.hello.game.clone();
        let p = self.peers.entry(key).or_default();
        p.refused = if h.game != our_game {
            Some(other_version(&h.name, &h.game, &our_game))
        } else {
            (h.data_hash != ours).then(|| format!("{} has other game data (hash {:016x}, ours {ours:016x}): refused", h.name, h.data_hash))
        };
        let player = h.player;
        let refused = p.refused.clone();
        p.hello = Some(h);
        if refused.is_none() {
            self.rename();
        }
        if first {
            let name = self.peers.get(&key).map_or("?", Peer::name).to_string();
            let line = match refused {
                Some(why) => why,
                None => match self.gone.remove(&player) {
                    Some(g) if g.key != key => {
                        self.rejoins.push((g.key, key));
                        format!("{name} is back")
                    }
                    _ => format!("{name} joined"),
                },
            };
            self.notice(now, line);
        }
        Vec::new()
    }

    /// `event` open in our career.
    pub fn has_open(&self, event: u8) -> bool {
        event < 32 && self.open >> event & 1 != 0
    }

    /// A sender's clock minus ours: the host's as measured against it,
    /// another player's by its pongs (none yet: 0, as if sent with no
    /// delay).
    fn offset_of(&self, key: PeerKey, from_host: bool) -> f64 {
        if from_host && let Some((o, _)) = self.host_offset {
            return o;
        }
        self.peers.get(&key).and_then(|p| p.offset).map_or(0.0, |o| o.0)
    }

    /// The players of a round `key` starts (`seats`), ours aside: none for
    /// the host's own pick (the room's), else the seats (an invitation's)
    /// and its starter.
    fn members_of(&self, key: PeerKey, from_host: bool, seats: &[PeerKey]) -> Vec<PeerKey> {
        let invited = self.joining.is_some_and(|(k, _)| k == key) || self.round.as_ref().is_some_and(|r| r.by == Some(key) && !r.members.is_empty());
        if from_host && !invited {
            return Vec::new();
        }
        let mut m: Vec<PeerKey> = seats.iter().copied().filter(|&k| Some(k) != self.key).collect();
        if !m.contains(&key) {
            m.push(key);
        }
        m
    }

    /// A round begun: the host's start, or ours.
    fn begin(&mut self, event: u8, number: u32, at: f64, now: f64, race: Option<RaceSpec>, circuit: bool) {
        let by = self.key;
        self.begin_round(event, number, at, now, race, circuit, false, by, Vec::new());
    }

    /// A round begun; `late`: under way as we joined, watched; `by` who
    /// started it, `members` an invitation's players.
    #[allow(clippy::too_many_arguments)]
    fn begin_round(&mut self, event: u8, number: u32, at: f64, now: f64, race: Option<RaceSpec>, circuit: bool, late: bool, by: Option<PeerKey>, members: Vec<PeerKey>) {
        self.begin_round_seated(event, number, at, now, race, circuit, late, by, members, None);
    }

    /// [`Lobby::begin_round`], a score event's players given (`seats`: an
    /// invitation's; none, the room's).
    #[allow(clippy::too_many_arguments)]
    fn begin_round_seated(&mut self, event: u8, number: u32, at: f64, now: f64, race: Option<RaceSpec>, circuit: bool, late: bool, by: Option<PeerKey>, members: Vec<PeerKey>, seats: Option<Vec<PeerKey>>) {
        if self.round.as_ref().is_some_and(|r| r.number == number && r.event == event && (r.by == by || by.is_none())) {
            return;
        }
        // A race's entrants are its seated players; a score event's, the
        // room (in World Circuit those with the event open), or an
        // invitation's players.
        // (Told to watch as we join, the seated players we haven't met yet
        // count too.)
        let entrants = match (&race, &seats) {
            (Some(spec), _) => spec.seats.iter().copied().filter(|&k| Some(k) != self.key && (late || self.peers.get(&k).is_some_and(Peer::accepted))).collect(),
            (None, Some(seats)) => seats.iter().copied().filter(|&k| Some(k) != self.key && self.peers.get(&k).is_some_and(Peer::accepted)).collect(),
            (None, None) => self.accepted().filter(|(_, p)| !circuit || p.has_open(event)).map(|(k, _)| k).collect(),
        };
        let joined = !late
            && match (&race, &seats) {
                (Some(spec), _) => self.key.is_some_and(|k| spec.seats.contains(&k)),
                (None, Some(seats)) => self.key.is_some_and(|k| seats.contains(&k)) && (!circuit || self.has_open(event)),
                (None, None) => !circuit || self.has_open(event),
            };
        // The invitation taken has become its round.
        if by.is_some() && self.joining.is_some_and(|(k, _)| Some(k) == by) {
            self.joining = None;
        }
        self.round = Some(Round { event, number, at, entrants, scores: BTreeMap::new(), done_at: None, race, circuit, joined, places: BTreeMap::new(), order: None, begun: now, late, by, members });
        self.rounds = self.rounds.max(number);
        self.ready = false;
        self.notice(
            now,
            match (joined, late) {
                (true, _) => "the event starts".into(),
                (false, false) => "the event starts: watching".into(),
                (false, true) => "an event is under way: watching it until the next".into(),
            },
        );
    }

    /// The clock's step: the status now and then, pings to the host.
    pub fn tick(&mut self, now: f64) -> Vec<Out> {
        let mut out = Vec::new();
        self.mind_the_host(now);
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
        out.extend(self.invitations_tick(now));
        self.notices.retain(|(t, _)| now - t < NOTICE_FOR);
        out
    }

    /// The host's claims ([module docs](self)): ours given up to a better
    /// one; the room taken over when its host is gone and ours is the
    /// smallest peer id here; a new host noticed (its clock measured
    /// afresh).
    fn mind_the_host(&mut self, now: f64) {
        let Some(me) = self.key else { return };
        let best = self.best_claim();
        if self.claim > 0
            && let Some((t, k)) = best
            && (t > self.claim || (t == self.claim && k < me))
        {
            self.claim = 0;
            self.last_status = f64::NEG_INFINITY;
        }
        let settled = self.connected_at.is_some_and(|t| now - t >= CLAIM_AFTER);
        if self.claim == 0 && best.is_none() && self.term > 0 && settled && self.accepted().all(|(k, _)| k > me) {
            self.term += 1;
            self.claim = self.term;
            self.last_status = f64::NEG_INFINITY;
        }
        self.term = self.term.max(self.claim);
        let host = self.host_key();
        if host != self.last_host {
            // (Not while we have just connected and hear the room, unless
            // we asked to host: who hosts then is news to us.)
            if let Some(h) = host
                && ((self.last_host.is_some() && settled) || (self.me.hello.host && h != me))
            {
                let who = if h == me { "you host the room now".to_string() } else { format!("{} hosts the room now", self.peers.get(&h).map_or("?", Peer::name)) };
                self.notice(now, who);
            }
            (self.last_host, self.host_offset, self.pings) = (host, None, 0);
        }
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

    /// Our rider and outfit as we ride them now (the ride's own: the front
    /// end's character select, `--rider`, the World Circuit career's): our
    /// hello again to every peer when they change, whose ghost of us is
    /// made again from it (`docs/online.md`, *Ghosts*).
    pub fn set_look(&mut self, rider: &str, worn: Option<Vec<i16>>) -> Vec<Out> {
        if self.me.hello.rider == rider && self.me.hello.worn == worn {
            return Vec::new();
        }
        (self.me.hello.rider, self.me.hello.worn) = (rider.to_string(), worn);
        vec![Out::all(Message::Hello(self.me.hello.clone()))]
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
            out.insert(0, self.me.display.clone());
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
        Ok(vec![Out::all(Message::Start { event, round: number, at: at.max(0.0) as u64, circuit, seats: Vec::new() })])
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
        Ok(self.race_round(event, now, RaceSpec { seed, seats, input_delay, max_rollback, circuit: None, looks: Vec::new() }, Vec::new()))
    }

    /// The host starts a World Circuit heat as its own round at `now` +
    /// [`START_DELAY`]: the event's first (its seats from
    /// [`Lobby::race_entrants`], the ready checked there) or a later one
    /// (the players through, no ready asked), once the round before is
    /// over. Seated players gone since are left out.
    pub fn start_heat(&mut self, event: u8, now: f64, mut spec: RaceSpec) -> Result<Vec<Out>, String> {
        if !self.runs_round() {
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
        // An invitation's next heat goes to its players alone.
        let members = self.round.as_ref().filter(|r| r.by == self.key).map(|r| r.members.clone()).unwrap_or_default();
        Ok(self.race_round(event, now, spec, members))
    }

    fn race_round(&mut self, event: u8, now: f64, mut spec: RaceSpec, members: Vec<PeerKey>) -> Vec<Out> {
        // Each seat's player as we (the host, or the round's starter) see
        // it now, sent with the race: every machine seats the same
        // ([`RaceSpec::looks`]).
        spec.looks = spec.seats.iter().map(|&k| self.seat_info(k)).collect();
        let number = self.rounds + 1;
        let at = now + START_DELAY;
        let circuit = spec.circuit.is_some();
        let by = self.key;
        self.begin_round(event, number, at, now, Some(spec.clone()), circuit, false, by, members.clone());
        let msg = Message::Race { event, round: number, at: at.max(0.0) as u64, spec };
        if members.is_empty() { vec![Out::all(msg)] } else { members.iter().map(|&k| Out::to(k, msg.clone())).collect() }
    }

    /// Whether we run the round (its next heat ours to start): we started
    /// it (the host's pick, or our invitation); or its starter isn't here
    /// any more and we host the room (the host's takes it over, *The
    /// host*); with no round, whether we host.
    pub fn runs_round(&self) -> bool {
        match self.round.as_ref().and_then(|r| r.by) {
            Some(b) if Some(b) == self.key => true,
            Some(b) if self.peers.get(&b).is_some_and(Peer::accepted) => false,
            _ => self.hosting(),
        }
    }

    /// We enter `event` from our free ride (World Circuit's: `circuit`) at
    /// `location`: the room invited ([`crate::invite`]). Each player who
    /// can't join as we see it (the event not open in its career, other
    /// gameplay mods for a race, in an event of its own) counts as a no
    /// from the start, but is told. Err (nobody to ask, or busy): the event
    /// is ours alone.
    pub fn invite(&mut self, event: u8, circuit: bool, location: u8, now: f64) -> Result<Vec<Out>, String> {
        if self.key.is_none() {
            return Err("not connected".into());
        }
        if !round_event(event) {
            return Err(format!("event {event} isn't a race or a score event"));
        }
        if self.offer.is_some() || self.invite.as_ref().is_some_and(|i| i.answer == Some(true)) || self.joining.is_some() {
            return Err("an invitation is open".into());
        }
        if self.round.as_ref().is_some_and(|r| !self.round_over_at(r, now)) {
            return Err("a round is under way".into());
        }
        let ours = self.me.hello.sim;
        let invited: Vec<(PeerKey, bool)> = self
            .accepted()
            .map(|(k, p)| {
                let open = !circuit || p.has_open(event);
                let mods = !race_event(event) || p.hello.as_ref().is_some_and(|h| h.sim == ours);
                (k, open && mods && p.activity == Activity::FreeRide)
            })
            .collect();
        if invited.is_empty() {
            return Err("nobody else is here".into());
        }
        self.offers += 1;
        let id = self.offers;
        let offer = Offer::new(id, event, circuit, location, invited, now);
        let ms = (offer.until - now) as u32;
        let out = offer.answers.keys().map(|&k| Out::to(k, Message::Invite { id, event, circuit, location, ms })).collect();
        self.offer = Some(offer);
        self.notice(now, "inviting the room".into());
        Ok(out)
    }

    /// An invitation from `key`: shown, ours to answer; one we can't take
    /// (busy, the event not open in our career, other gameplay mods for a
    /// race) answered no at once, only shown.
    #[allow(clippy::too_many_arguments)]
    fn invited(&mut self, key: PeerKey, id: u32, event: u8, circuit: bool, location: u8, ms: u32, now: f64) -> Vec<Out> {
        if !round_event(event) {
            return Vec::new();
        }
        let name = self.peers.get(&key).map_or("?", Peer::name).to_string();
        let sim = self.peers.get(&key).and_then(|p| p.hello.as_ref()).map(|h| h.sim);
        let busy = self.offer.is_some() || self.joining.is_some() || self.invite.as_ref().is_some_and(|i| i.from != key && i.open(now)) || self.round.as_ref().is_some_and(|r| !self.round_over_at(r, now)) || !self.free;
        let cannot = if busy {
            Some("busy".to_string())
        } else if circuit && !self.has_open(event) {
            Some("not open in your career".to_string())
        } else if race_event(event) && sim != Some(self.me.hello.sim) {
            Some("other gameplay mods".to_string())
        } else {
            None
        };
        let until = now + f64::from(ms).min(crate::invite::INVITE_FOR);
        let mut out = Vec::new();
        if cannot.is_some() {
            out.push(Out::to(key, Message::InviteAnswer { id, yes: false }));
            // Busy answering another, ours stays up.
            if self.invite.as_ref().is_some_and(|i| i.open(now)) || self.offer.is_some() {
                return out;
            }
        }
        self.invite = Some(Invite { id, from: key, name, event, circuit, location, until: if cannot.is_some() { now + SHOWN_FOR } else { until }, cannot, answer: None });
        out
    }

    /// Our answer to the invitation shown (Cross yes, Circle no).
    pub fn answer_invite(&mut self, yes: bool, now: f64) -> Vec<Out> {
        let Some(i) = self.invite.as_mut().filter(|i| i.open(now)) else { return Vec::new() };
        i.answer = Some(yes);
        let (id, from) = (i.id, i.from);
        if yes {
            self.joining = Some((from, now));
        }
        vec![Out::to(from, Message::InviteAnswer { id, yes })]
    }

    /// We join `key`'s invitation (the online map's joinable mark, `docs/
    /// online.md`, *The online map*): its yes, as the prompt's, whether it
    /// is the invitation shown to us or one we only heard of. Refused (why)
    /// once its countdown is over, already answered, or when we can't (as
    /// [`Self::invited`] sees it: busy, the event not open in our career,
    /// other gameplay mods for a race).
    pub fn join_offer(&mut self, key: PeerKey, now: f64) -> Result<Vec<Out>, String> {
        let p = self.peers.get(&key).filter(|p| p.accepted()).ok_or("that player isn't here")?;
        let name = p.name().to_string();
        let o = p.offering.filter(|o| o.open(now)).ok_or_else(|| format!("{name}'s event is under way"))?;
        if let Some(i) = self.invite.as_ref().filter(|i| i.from == key && i.id == o.id) {
            if let Some(c) = &i.cannot {
                return Err(format!("can't join: {c}"));
            }
            if i.answer.is_some() {
                return Err("already answered".into());
            }
            return Ok(self.answer_invite(true, now));
        }
        let busy = self.offer.is_some() || self.joining.is_some() || self.invite.as_ref().is_some_and(|i| i.open(now)) || self.round.as_ref().is_some_and(|r| !self.round_over_at(r, now)) || !self.free;
        if busy {
            return Err("can't join: busy".into());
        }
        if o.circuit && !self.has_open(o.event) {
            return Err("can't join: not open in your career".into());
        }
        if race_event(o.event) && p.hello.as_ref().map(|h| h.sim) != Some(self.me.hello.sim) {
            return Err("can't join: other gameplay mods".into());
        }
        self.invite = Some(Invite { id: o.id, from: key, name, event: o.event, circuit: o.circuit, location: o.location, until: o.until, cannot: None, answer: None });
        Ok(self.answer_invite(true, now))
    }

    /// Our invitation decided ([`Offer::decided`]): every answer in, or
    /// the countdown over.
    pub fn offer_decided(&self, now: f64) -> bool {
        self.offer.as_ref().is_some_and(|o| o.decided(now))
    }

    /// Our invitation closed (decided, or called off: our event left):
    /// those `seated` (the round that follows, its start sent before) told
    /// they ride it, the others that they don't.
    pub fn close_offer(&mut self, seated: &[PeerKey]) -> Vec<Out> {
        let Some(o) = self.offer.take() else { return Vec::new() };
        o.answers.keys().map(|&k| Out::to(k, Message::InviteOver { id: o.id, go: seated.contains(&k) })).collect()
    }

    /// Our invitation's round, a World Circuit race's first heat (or a
    /// Quick Play race): its start (`spec`, its seats ours and those who
    /// said yes) to them alone, run by us ([`Lobby::runs_round`]).
    pub fn start_invited_race(&mut self, event: u8, now: f64, mut spec: RaceSpec) -> Result<Vec<Out>, String> {
        if !race_event(event) {
            return Err("not a race".into());
        }
        spec.seats.retain(|&k| Some(k) == self.key || self.peers.get(&k).is_some_and(Peer::accepted));
        if spec.seats.len() < 2 || spec.seats.len() > MAX_RACERS {
            return Err(format!("a race together takes 2 to {MAX_RACERS} players ({} seated)", spec.seats.len()));
        }
        let members = spec.seats.iter().copied().filter(|&k| Some(k) != self.key).collect();
        Ok(self.race_round(event, now, spec, members))
    }

    /// Our invitation's round, a score event: each player's own run (ours
    /// and those who said yes, `seats`), started together.
    pub fn start_invited_score(&mut self, event: u8, circuit: bool, now: f64, seats: Vec<PeerKey>) -> Result<Vec<Out>, String> {
        if !score_event(event) {
            return Err("not a score event".into());
        }
        let seats: Vec<PeerKey> = seats.into_iter().filter(|&k| Some(k) == self.key || self.peers.get(&k).is_some_and(Peer::accepted)).collect();
        let members: Vec<PeerKey> = seats.iter().copied().filter(|&k| Some(k) != self.key).collect();
        if members.is_empty() {
            return Err("nobody joined".into());
        }
        let number = self.rounds + 1;
        let at = now + START_DELAY;
        let by = self.key;
        self.begin_round_seated(event, number, at, now, None, circuit, false, by, members.clone(), Some(seats.clone()));
        let msg = Message::Start { event, round: number, at: at.max(0.0) as u64, circuit, seats };
        Ok(members.iter().map(|&k| Out::to(k, msg.clone())).collect())
    }

    /// The invitations' clock: one to us not answered by its end answered
    /// no; one shown past its end, or taken and not started, let go.
    fn invitations_tick(&mut self, now: f64) -> Vec<Out> {
        let mut out = Vec::new();
        if let Some(i) = self.invite.as_mut()
            && now >= i.until
        {
            if i.cannot.is_none() && i.answer.is_none() {
                i.answer = Some(false);
                out.push(Out::to(i.from, Message::InviteAnswer { id: i.id, yes: false }));
                let name = i.name.clone();
                self.notice(now, format!("{name}'s invitation: no answer, declined"));
            }
            // Its word (`InviteOver`) is waited for a while once answered yes.
            let i = self.invite.as_ref().map_or(0.0, |i| i.until);
            if self.joining.is_none() || now >= i + ANSWER_GRACE + 4_000.0 {
                self.invite = None;
            }
        }
        if self.joining.is_some_and(|(_, at)| now - at >= crate::invite::INVITE_FOR + ANSWER_GRACE + 5_000.0) {
            self.joining = None;
        }
        out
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
        if r.late {
            // Its seats may hold players gone (ourselves before we came
            // back): those here.
            let mut here = r.entrants.iter().filter(|k| self.peers.get(k).is_some_and(Peer::accepted)).peekable();
            let in_ = here.peek().is_some() && here.all(|k| r.scores.contains_key(&Some(*k)));
            let nobody = now - r.begun >= WATCH_SETTLE && !r.entrants.iter().any(|k| self.peers.get(k).is_some_and(|p| p.riding(r.number)));
            return in_ || nobody || now - r.begun >= WATCH_WAIT;
        }
        if !r.joined {
            // Watched: its riders' scores in, or none of them in it still.
            let nobody = now - r.begun >= WATCH_SETTLE && !r.entrants.iter().any(|k| self.peers.get(k).is_some_and(|p| p.riding(r.number)));
            return others_in || nobody || now - r.begun >= WATCH_WAIT;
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
        let mine = r.joined.then(|| Row { name: self.me.display.clone(), me: true, score: r.scores.get(&None).copied() });
        let mut rows: Vec<Row> = mine
            .into_iter()
            .chain(r.entrants.iter().filter(|k| !r.late || self.peers.contains_key(k)).map(|k| Row { name: self.peers.get(k).map_or("?", |p| p.name()).to_string(), me: false, score: r.scores.get(&Some(*k)).copied() }))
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

    /// A player's hello; its id its name's (a player is its name in these
    /// tests but where they say otherwise).
    fn hello(name: &str, host: bool) -> Hello {
        let player = name.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3));
        Hello { game: "0.1.0".into(), data_hash: 7, host, name: name.into(), rider: "zoe".into(), worn: None, sim: 0, player, since: 0 }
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
    fn a_pause_in_the_free_ride_is_told_to_the_room() {
        let mut p = Pair::new();
        let ob = p.b.set_paused(true, p.now + p.skew);
        assert_eq!(ob.len(), 1, "our status, at once");
        p.deliver(Vec::new(), ob);
        assert!(p.a.peers[&B].paused);
        // Said once: the same again sends nothing.
        assert!(p.b.set_paused(true, p.now + p.skew).is_empty());
        let ob = p.b.set_paused(false, p.now + p.skew);
        p.deliver(Vec::new(), ob);
        assert!(!p.a.peers[&B].paused);
    }

    #[test]
    fn a_new_rider_or_outfit_is_told_again() {
        let mut p = Pair::new();
        assert_eq!(p.a.peers[&B].hello.as_ref().unwrap().rider, "zoe");
        let out = p.b.set_look("allegra", Some(vec![3, 40]));
        assert_eq!(out.len(), 1);
        p.deliver(Vec::new(), out);
        let h = p.a.peers[&B].hello.as_ref().unwrap();
        assert_eq!((h.rider.as_str(), h.worn.as_deref()), ("allegra", Some(&[3i16, 40][..])));
        // Still the same player, met once.
        assert!(p.a.peers[&B].accepted() && p.a.peers[&B].name() == "Bob");
        assert!(p.b.set_look("allegra", Some(vec![3, 40])).is_empty());
        let out = p.b.set_look("allegra", None);
        p.deliver(Vec::new(), out);
        assert_eq!(p.a.peers[&B].hello.as_ref().unwrap().worn, None);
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
        // Another game version, on this protocol or a later one: said by name.
        a.receive(5, &Message::Hello(Hello { game: "0.2.0".into(), ..hello("Ed", false) }).encode(), 0.0);
        assert!(!a.peers[&5].accepted());
        assert_eq!(a.notices.back().unwrap().1, "Ed has 0.2.0, you have 0.1.0: update to play together (refused)");
        let mut later = Message::Hello(Hello { game: "0.3.0".into(), ..hello("Flo", false) }).encode();
        later[2..4].copy_from_slice(&(PROTOCOL + 1).to_le_bytes());
        a.receive(6, &old, 0.0);
        a.receive(6, &later, 0.0);
        assert_eq!(a.peers[&6].refused.as_deref(), Some("Flo has 0.3.0, you have 0.1.0: update to play together (refused)"));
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
        // The seats' players go with the race, as the host saw them: Bob's
        // look told again after the start (his ride changed on his machine
        // first) changes nothing of the race either machine sets up.
        let looks = &ra.race.as_ref().unwrap().looks;
        assert_eq!(looks.iter().map(|s| (s.name.as_str(), s.rider.as_str())).collect::<Vec<_>>(), [("Ann", p.a.me.hello.rider.as_str()), ("Bob", p.b.me.hello.rider.as_str())]);
        let out = p.b.set_look("arielle", Some(vec![7, 41]));
        p.deliver(Vec::new(), out);
        assert_eq!(p.b.round.as_ref().unwrap().race.as_ref().unwrap().looks, *looks);
        assert_eq!(p.a.round.as_ref().unwrap().race.as_ref().unwrap().looks, *looks);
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
        let heat = |n| Some(crate::msg::HeatSpec { heat: n, ai: vec![(1, 0); 4], difficulty: None, ..Default::default() });
        let seats = p.a.race_entrants(p.now).unwrap();
        let out = p.a.start_heat(0, p.now, RaceSpec { seed: [1; 6], seats, input_delay: 2, max_rollback: 8, circuit: heat(1), looks: Vec::new() }).unwrap();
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
        let out = p.a.start_heat(0, p.now, RaceSpec { seed: [2; 6], seats: vec![B], input_delay: 2, max_rollback: 8, circuit: heat(2), looks: Vec::new() }).unwrap();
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
        let heat = Some(crate::msg::HeatSpec { heat: 1, ai: vec![(1, 0); 4], difficulty: None, ..Default::default() });
        let seats = p.a.race_entrants(p.now).unwrap();
        let out = p.a.start_heat(0, p.now, RaceSpec { seed: [1; 6], seats, input_delay: 2, max_rollback: 8, circuit: heat, looks: Vec::new() }).unwrap();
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

    /// Players in a full mesh, each lobby under its peer id, one clock;
    /// some may be cut off (their packets lost both ways).
    struct Room {
        lobbies: Vec<(PeerKey, Lobby)>,
        now: f64,
    }

    impl Room {
        fn new(players: &[(&str, bool, PeerKey)]) -> Room {
            let mut room = Room { lobbies: Vec::new(), now: 0.0 };
            for &(name, host, key) in players {
                room.join(Lobby::new(hello(name, host)), key);
            }
            room
        }
        /// A lobby (new, or one that lost its connection) connects under
        /// `key` and meets everyone.
        fn join(&mut self, mut l: Lobby, key: PeerKey) {
            l.connected(key, self.now);
            let mut outs = Vec::new();
            for (k, other) in &mut self.lobbies {
                outs.push((*k, other.joined(key, self.now)));
                outs.push((key, l.joined(*k, self.now)));
            }
            self.lobbies.push((key, l));
            for (from, o) in outs {
                self.deliver(from, o);
            }
        }
        fn at(&mut self, key: PeerKey) -> &mut Lobby {
            &mut self.lobbies.iter_mut().find(|(k, _)| *k == key).unwrap().1
        }
        /// `key` gone: its connection closed for everyone.
        fn drop_player(&mut self, key: PeerKey) -> Lobby {
            let i = self.lobbies.iter().position(|(k, _)| *k == key).unwrap();
            let (_, l) = self.lobbies.remove(i);
            for (_, other) in &mut self.lobbies {
                other.left(key, self.now);
            }
            l
        }
        fn deliver(&mut self, from: PeerKey, outs: Vec<Out>) {
            let mut queue: VecDeque<(PeerKey, Out)> = outs.into_iter().map(|o| (from, o)).collect();
            while let Some((from, o)) = queue.pop_front() {
                let bytes = o.msg.encode();
                let now = self.now;
                for (k, l) in &mut self.lobbies {
                    let to_it = match o.to {
                        To::Peer(p) => p == *k,
                        To::All => *k != from && l.peers.contains_key(&from),
                    };
                    if to_it && l.peers.contains_key(&from) {
                        let key = *k;
                        queue.extend(l.receive(from, &bytes, now).into_iter().map(|o| (key, o)));
                    }
                }
            }
        }
        fn tick(&mut self, ms: f64) {
            let end = self.now + ms;
            while self.now < end {
                self.now += 50.0;
                let now = self.now;
                let outs: Vec<(PeerKey, Vec<Out>)> = self.lobbies.iter_mut().map(|(k, l)| (*k, l.tick(now))).collect();
                for (k, o) in outs {
                    self.deliver(k, o);
                }
            }
        }
        /// Who each player thinks hosts (its peer id).
        fn hosts(&self) -> Vec<Option<PeerKey>> {
            self.lobbies.iter().map(|(k, l)| l.host().map(|h| if h == Host::Me { *k } else if let Host::Peer(p) = h { p } else { 0 })).collect()
        }
    }

    /// The host gone, the player with the smallest peer id left takes the
    /// room over (every machine agrees); the old host coming back doesn't
    /// take it back, and only the new host picks.
    #[test]
    fn the_host_gone_the_smallest_id_left_hosts() {
        let mut room = Room::new(&[("Ann", true, 5), ("Bob", false, 9), ("Cid", false, 3)]);
        room.tick(CLAIM_AFTER);
        assert_eq!(room.hosts(), vec![Some(5); 3]);
        let out = room.at(5).pick(Some(8)).unwrap();
        room.deliver(5, out);
        let ann = room.drop_player(5);
        room.tick(CLAIM_AFTER + 500.0);
        assert_eq!(room.hosts(), vec![Some(3); 2], "Cid, the smallest id left");
        assert_eq!((room.at(3).claim, room.at(9).claim), (2, 0));
        assert!(room.at(9).notices.iter().any(|(_, n)| n == "Cid hosts the room now"));
        assert_eq!(room.at(3).pick, Some(8), "the pick goes on");
        // Ann's game restarted: a new lobby asking to host, a new id.
        room.join(Lobby::new(hello("Ann", true)), 1);
        room.tick(3_000.0);
        assert_eq!(room.hosts(), vec![Some(3); 3], "the old host doesn't take the room back");
        assert_eq!(room.at(1).claim, 0);
        assert!(room.at(1).notices.iter().any(|(_, n)| n == "Cid hosts the room now"), "told who hosts");
        assert!(room.at(1).pick(Some(9)).is_err());
        assert!(room.at(3).pick(Some(9)).is_ok());
        drop(ann);
        // Two asking to host from the start: the smaller id, as before.
        let mut two = Room::new(&[("Ann", true, 5), ("Bob", true, 4)]);
        two.tick(500.0);
        assert_eq!(two.hosts(), vec![Some(4); 2]);
        // Nobody ever hosting: no host, nobody takes over.
        let mut none = Room::new(&[("Ann", false, 5), ("Bob", false, 4)]);
        none.tick(CLAIM_AFTER + 500.0);
        assert_eq!(none.hosts(), vec![None; 2]);
    }

    /// A player back under its name with a new peer id is told apart from
    /// a newcomer; one whose old connection hasn't closed yet replaces it.
    #[test]
    fn a_player_back_under_its_name_rejoins() {
        let mut room = Room::new(&[("Ann", true, 5), ("Bob", false, 9)]);
        room.tick(500.0);
        let bob = room.drop_player(9);
        room.tick(500.0);
        room.join(Lobby::new(bob.me.hello.clone()), 12);
        assert_eq!(std::mem::take(&mut room.at(5).rejoins), vec![(9, 12)]);
        assert!(room.at(5).notices.iter().any(|(_, n)| n == "Bob is back"));
        // Bob's game restarts again; its old connection still open.
        room.join(Lobby::new(bob.me.hello.clone()), 14);
        assert_eq!(room.at(5).rejoins, vec![(12, 14)]);
        assert_eq!(room.at(5).accepted().map(|(k, _)| k).collect::<Vec<_>>(), vec![14]);
        // A new name is a newcomer.
        room.join(Lobby::new(hello("Cid", false)), 20);
        assert_eq!(room.at(5).rejoins.len(), 1);
    }

    /// Two players under one name: told apart by when each first joined,
    /// every machine alike; a player back takes its own seat (its id), not
    /// the other's, and keeps its name.
    #[test]
    fn two_players_named_alike_are_told_apart_by_their_ids() {
        assert_eq!(display_names(&[(7, "Ann", 30), (3, "Bob", 10), (9, "Ann", 20), (4, "Ann", 20)]), ["Ann 3", "Bob", "Ann 2", "Ann"]);
        let ann = |player, since| Hello { player, since, ..hello("Ann", false) };
        let mut room = Room::new(&[("Cid", true, 5)]);
        room.join(Lobby::new(ann(111, 2_000)), 9);
        room.join(Lobby::new(ann(222, 1_000)), 7);
        room.tick(500.0);
        for k in [5, 7, 9] {
            let l = room.at(k);
            let names: BTreeMap<PeerKey, String> = l.accepted().map(|(k, p)| (k, p.name().to_string())).chain(l.key.map(|k| (k, l.my_name().to_string()))).collect();
            assert_eq!(names[&7], "Ann", "on {k}'s machine");
            assert_eq!(names[&9], "Ann 2", "on {k}'s machine");
        }
        // The second Ann's game restarts: hers is the second's seat back,
        // the first stays.
        let gone = room.drop_player(9);
        room.tick(500.0);
        room.join(Lobby::new(gone.me.hello.clone()), 12);
        assert_eq!(room.at(5).rejoins, vec![(9, 12)]);
        assert!(room.at(5).peers.contains_key(&7));
        assert!(room.at(5).notices.iter().any(|(_, n)| n == "Ann 2 is back"));
        assert_eq!(room.at(12).my_name(), "Ann 2");
        // A newcomer under the same name but its own id is a third.
        room.join(Lobby::new(ann(333, 500)), 14);
        assert!(room.at(5).rejoins.len() == 1 && room.at(5).peers.contains_key(&7) && room.at(5).peers.contains_key(&12));
    }

    /// The host tells a player back mid-race to take its rider back: the
    /// round is its own again, its seat its new peer id; a session begun
    /// again reseats the round on every machine.
    #[test]
    fn a_player_back_mid_race_is_told_to_take_its_rider_back() {
        let mut room = Room::new(&[("Ann", true, 5), ("Bob", false, 9)]);
        room.tick(500.0);
        let out = room.at(5).pick(Some(0)).unwrap();
        room.deliver(5, out);
        let now = room.now;
        let out = room.at(9).set_ready(true, now);
        room.deliver(9, out);
        let now = room.now;
        let out = room.at(5).start_race(now, [1; 6], 2, 8).unwrap();
        room.deliver(5, out);
        let bob = room.drop_player(9);
        room.join(Lobby::new(bob.me.hello.clone()), 11);
        room.tick(200.0);
        assert_eq!(std::mem::take(&mut room.at(5).rejoins), vec![(9, 11)]);
        let spec = room.at(5).round.clone().unwrap().race.unwrap();
        let retake = Message::Retake { round: 1, event: 0, slot: 1, spec: spec.clone(), seats: vec![SeatInfo::default(); 2] };
        room.deliver(5, vec![Out::to(11, retake)]);
        let r = room.at(11).round.clone().unwrap();
        assert!(r.joined && !r.late);
        assert_eq!(r.race.unwrap().seats, vec![5, 11]);
        assert_eq!(r.entrants, vec![5]);
        assert_eq!(room.at(11).retake.as_ref().map(|t| t.slot), Some(1));
        // The pads and the handover come to it; its catching up to the host.
        room.deliver(5, vec![Out::to(11, Message::Pads { round: 1, from: 0, data: vec![1] }), Out::all(Message::Handover { round: 1, at: 900, generation: 1, slots: vec![(0, 5), (1, 11)] })]);
        assert_eq!(room.at(11).pads.len(), 1);
        assert_eq!(room.at(11).handovers.len(), 1);
        room.deliver(11, vec![Out::to(5, Message::CaughtUp { round: 1, tick: 880 })]);
        assert_eq!(room.at(5).caught_up, vec![(11, 1, 880)]);
        // A race's start sums: kept by sender and round, the newest.
        room.deliver(11, vec![Out::to(5, Message::StartSum { round: 1, sums: vec![1, 2] }), Out::to(5, Message::StartSum { round: 1, sums: vec![1, 3] })]);
        assert_eq!(room.at(5).start_sums, vec![(11, 1, vec![1, 3])]);
        // Its answer to the handover, then the server's word: the seats
        // change with the word (`HandoverGo`), on every machine.
        room.deliver(11, vec![Out::to(5, Message::HandoverAck { round: 1, generation: 1, ok: true })]);
        assert_eq!(room.at(5).handover_acks, vec![(11, 1, 1, true)]);
        room.at(5).reseat(&[(0, 5), (1, 11)]);
        let r = room.at(5).round.clone().unwrap();
        assert_eq!((r.race.unwrap().seats, r.entrants), (vec![5, 11], vec![11]));
    }

    /// A race's server needn't be the host: a player riding it tells the
    /// one back to take its rider back, serves its state, and its word
    /// that the handover holds reseats the round on the host's machine
    /// too (the host watching).
    #[test]
    fn a_race_served_by_a_player_who_isnt_the_host() {
        let mut room = Room::new(&[("Ann", true, 5), ("Cid", false, 7), ("Bob", false, 9)]);
        room.tick(500.0);
        let out = room.at(5).pick(Some(0)).unwrap();
        room.deliver(5, out);
        for k in [7, 9] {
            let now = room.now;
            let out = room.at(k).set_ready(true, now);
            room.deliver(k, out);
        }
        let now = room.now;
        let out = room.at(5).start_race(now, [1; 6], 2, 8).unwrap();
        room.deliver(5, out);
        let spec = room.at(5).round.clone().unwrap().race.unwrap();
        let bob = room.drop_player(9);
        room.join(Lobby::new(bob.me.hello.clone()), 11);
        room.tick(200.0);
        let slot = spec.seats.iter().position(|&k| k == 9).unwrap() as u8;
        room.deliver(7, vec![Out::to(11, Message::Retake { round: 1, event: 0, slot, spec: spec.clone(), seats: vec![SeatInfo::default(); 3] })]);
        assert_eq!(room.at(11).retake.as_ref().map(|t| (t.from, t.slot)), Some((7, usize::from(slot))));
        room.deliver(11, vec![Out::to(7, Message::StateAsk { round: 1, slot, state: true })]);
        assert_eq!(room.at(7).state_asks, vec![(11, 1, slot, true)]);
        room.deliver(7, vec![Out::to(11, Message::StateChunk { round: 1, tick: 600, total: 3, offset: 0, data: vec![1, 2, 3] })]);
        assert_eq!(room.at(11).state_chunks.len(), 1);
        let mut seats: Vec<(u8, PeerKey)> = spec.seats.iter().enumerate().map(|(k, &p)| (k as u8, if p == 9 { 11 } else { p })).collect();
        seats.sort_unstable();
        room.deliver(7, vec![Out::all(Message::HandoverGo { round: 1, generation: 1, go: true, slots: seats })]);
        let r = room.at(5).round.clone().unwrap();
        assert!(r.race.unwrap().seats.contains(&11) && r.entrants.contains(&11) && !r.entrants.contains(&9));
    }

    /// Our own connection lost (every peer at once): nobody taken over;
    /// back, the room as it was.
    #[test]
    fn losing_our_connection_takes_nothing_over() {
        let mut room = Room::new(&[("Ann", true, 5), ("Bob", false, 9)]);
        room.tick(CLAIM_AFTER + 500.0);
        let mut bob = room.drop_player(9);
        bob.disconnected(room.now);
        assert!(bob.peers.is_empty() && bob.key.is_none());
        for t in 0..20 {
            let _ = bob.tick(room.now + f64::from(t) * 1_000.0);
        }
        assert_eq!(bob.claim, 0, "no claim while cut off");
        room.tick(500.0);
        room.join(bob, 13);
        room.tick(CLAIM_AFTER + 500.0);
        assert_eq!(room.hosts(), vec![Some(5); 2]);
        assert_eq!(room.at(5).rejoins, vec![(9, 13)]);
    }

    /// A player joining (or back) while a round is under way watches it,
    /// whatever its seat was, until none of its riders is in it any more.
    #[test]
    fn a_player_back_mid_round_watches_until_the_next() {
        let mut room = Room::new(&[("Ann", true, 5), ("Bob", false, 9), ("Cid", false, 3)]);
        room.tick(500.0);
        let out = room.at(5).pick(Some(0)).unwrap();
        room.deliver(5, out);
        for k in [9, 3] {
            let now = room.now;
            let out = room.at(k).set_ready(true, now);
            room.deliver(k, out);
        }
        let now = room.now;
        let out = room.at(5).start_race(now, [1; 6], 2, 8).unwrap();
        room.deliver(5, out);
        for k in [5, 9, 3] {
            let (now, r) = (room.now, room.at(k).round.clone().unwrap().number);
            let out = room.at(k).set_activity(Activity::Running { event: 0, round: r }, now);
            room.deliver(k, out);
        }
        // Bob's connection drops mid-race; he comes back.
        let mut bob = room.drop_player(9);
        bob.disconnected(room.now);
        assert!(bob.round.as_ref().is_some_and(|r| r.joined), "his own race stays his until it ends");
        bob.end_round();
        room.join(bob, 11);
        room.tick(200.0);
        let r = room.at(11).round.clone().expect("told of the round");
        assert!(r.late && !r.joined && r.race.is_some());
        assert_eq!(r.entrants, vec![5, 3, 9], "the seats, Bob's old one too");
        let now = room.now;
        assert!(!room.at(11).round_over(now));
        // The others finish: over for the watcher too, and Bob may race
        // the next.
        for (k, ticks) in [(5, -4000), (3, -4100)] {
            let now = room.now;
            let mut out = room.at(k).submit(ticks, false, now);
            let r = room.at(k).round.clone().unwrap().number;
            out.extend(room.at(k).set_activity(Activity::Done { event: 0, round: r }, now));
            room.deliver(k, out);
        }
        let now = room.now;
        assert!(room.at(11).round_over(now));
        assert!(room.at(5).round_over(now));
        // Only statuses, no scores (missed while away): over once nobody
        // rides it.
        let mut late = room.at(11).clone();
        late.round.as_mut().unwrap().scores.clear();
        assert!(late.round_over(room.now + WATCH_SETTLE));
    }

    /// Two players riding free, each career with Snow Jam open (bit 0) or
    /// not; Bob (not the host) is the one who enters an event.
    fn free_pair(a_open: u32) -> Pair {
        let mut p = Pair::new();
        p.tick(3_000.0);
        (p.a.free, p.b.free) = (true, true);
        let (oa, ob) = (p.a.set_open(a_open, p.now), p.b.set_open(1, p.now + p.skew));
        p.deliver(oa, ob);
        p
    }

    fn spec(seats: Vec<PeerKey>) -> RaceSpec {
        let heat = Some(crate::msg::HeatSpec { heat: 1, ai: vec![(1, 0); 4], difficulty: None, ..Default::default() });
        RaceSpec { seed: [1; 6], seats, input_delay: 2, max_rollback: 8, circuit: heat, looks: Vec::new() }
    }

    #[test]
    fn an_invitation_taken_is_a_round_its_starter_runs() {
        let mut p = free_pair(1);
        let out = p.b.invite(0, true, 14, p.now + p.skew).unwrap();
        p.deliver(Vec::new(), out);
        let i = p.a.invite.clone().expect("Ann is invited");
        assert_eq!((i.from, i.event, i.location, i.cannot.clone()), (B, 0, 14, None));
        assert!(i.open(p.now) && (i.left_s(p.now) - 20.0).abs() < 1.0);
        assert!(!p.b.offer_decided(p.now + p.skew));
        let out = p.a.answer_invite(true, p.now);
        assert!(p.a.answer_invite(false, p.now).is_empty(), "answered once");
        p.deliver(out, Vec::new());
        assert!(p.b.offer_decided(p.now + p.skew), "every answer in");
        let yes = p.b.offer.as_ref().unwrap().accepted(5);
        assert_eq!(yes, vec![A]);
        // Bob starts the race for those who said yes, and runs it, though
        // Ann hosts the room.
        let out = p.b.start_invited_race(0, p.now + p.skew, spec(vec![B, A])).unwrap();
        assert!(out.iter().all(|o| o.to == To::Peer(A)));
        let over = p.b.close_offer(&yes);
        p.deliver(Vec::new(), out.into_iter().chain(over).collect());
        let (ra, rb) = (p.a.round.clone().unwrap(), p.b.round.clone().unwrap());
        assert!(ra.joined && rb.joined);
        assert_eq!((ra.by, rb.by, ra.members.clone(), rb.members.clone()), (Some(B), Some(B), vec![B], vec![A]));
        // The start on each clock: the same moment (Bob's clock 3 s ahead).
        assert!((ra.at + p.skew - rb.at).abs() < 50.0, "{} {}", ra.at, rb.at);
        assert!(p.a.invite.is_none() && p.a.joining.is_none() && p.b.offer.is_none());
        assert!(p.b.runs_round() && !p.a.runs_round() && p.a.hosting());
        // The next heat is Bob's to start, sent to Ann alone.
        let order = vec![1, 0, 2, 3, 4, 5];
        let out = p.a.submit_heat(-4100, false, Some(1), order.clone(), p.now);
        p.deliver(out, Vec::new());
        let out = p.b.submit_heat(-4000, false, Some(0), order, p.now + p.skew);
        p.deliver(Vec::new(), out);
        assert!(p.a.start_heat(0, p.now, spec(vec![B, A])).is_err(), "the host doesn't run Bob's round");
        let mut next = spec(vec![B, A]);
        next.circuit.as_mut().unwrap().heat = 2;
        let out = p.b.start_heat(0, p.now + p.skew, next).unwrap();
        assert!(out.iter().all(|o| o.to == To::Peer(A)));
        p.deliver(Vec::new(), out);
        assert_eq!(p.a.round.as_ref().unwrap().race.as_ref().unwrap().circuit.as_ref().unwrap().heat, 2);
    }

    #[test]
    fn an_invitation_declined_or_unanswered_leaves_the_event_alone() {
        let mut p = free_pair(1);
        let out = p.b.invite(0, true, 14, p.now + p.skew).unwrap();
        p.deliver(Vec::new(), out);
        let out = p.a.answer_invite(false, p.now);
        p.deliver(out, Vec::new());
        assert!(p.b.offer_decided(p.now + p.skew));
        assert!(p.b.offer.as_ref().unwrap().accepted(5).is_empty());
        let out = p.b.close_offer(&[]);
        p.deliver(Vec::new(), out);
        assert!(p.a.invite.is_none() && p.a.round.is_none() && p.b.round.is_none());
        // Unanswered: Ann's own countdown answers no; Bob's ends a little
        // after (answers on their way).
        let out = p.b.invite(0, true, 14, p.now + p.skew).unwrap();
        p.deliver(Vec::new(), out);
        assert!(p.a.invite.as_ref().unwrap().open(p.now));
        p.tick(19_000.0);
        assert!(!p.b.offer_decided(p.now + p.skew) && p.a.invite.is_some());
        p.tick(1_200.0);
        assert!(p.a.invite.is_none(), "declined by the countdown");
        assert!(p.a.notices.iter().any(|n| n.1.contains("no answer, declined")));
        assert!(p.b.offer_decided(p.now + p.skew), "the answer in");
        assert!(p.b.offer.as_ref().unwrap().accepted(5).is_empty());
        // A yes too late isn't taken.
        let mut o = Offer::new(9, 0, true, 14, [(A, true)], 0.0);
        assert!(!o.answer(A, 9, true, crate::invite::INVITE_FOR + ANSWER_GRACE + 1.0));
        assert!(o.decided(crate::invite::INVITE_FOR + ANSWER_GRACE));
    }

    #[test]
    fn the_starter_leaving_calls_the_invitation_off() {
        let mut p = free_pair(1);
        let out = p.b.invite(0, false, 2, p.now + p.skew).unwrap();
        p.deliver(Vec::new(), out);
        let out = p.a.answer_invite(true, p.now);
        p.deliver(out, Vec::new());
        assert!(p.a.joining.is_some());
        p.a.left(B, p.now);
        assert!(p.a.invite.is_none() && p.a.joining.is_none());
        assert!(p.a.notices.iter().any(|n| n.1.contains("the invitation is off")));
        // And an invitee leaving isn't waited for.
        let mut o = Offer::new(1, 0, true, 14, [(A, true), (B, true)], 0.0);
        o.answer(A, 1, true, 10.0);
        assert!(!o.decided(20.0));
        o.left(B);
        assert!(o.decided(20.0));
        assert_eq!(o.accepted(5), vec![A]);
    }

    #[test]
    fn an_offering_is_joinable_from_the_map_while_its_countdown_runs() {
        let mut p = free_pair(1);
        let out = p.b.invite(0, true, 14, p.now + p.skew).unwrap();
        p.deliver(Vec::new(), out);
        let o = p.a.peers[&B].offering.unwrap();
        assert_eq!((o.event, o.location, o.circuit), (0, 14, true));
        assert!(o.open(p.now));
        // Joined from the map: the yes the prompt would send.
        let out = p.a.join_offer(B, p.now).unwrap();
        assert!(matches!(out[..], [Out { msg: Message::InviteAnswer { yes: true, .. }, .. }]));
        p.deliver(out, Vec::new());
        assert_eq!(p.b.offer.as_ref().unwrap().accepted(5), vec![A]);
        assert!(p.a.join_offer(B, p.now).is_err(), "answered already");
        // Over: the mark gone.
        let out = p.b.close_offer(&[A]);
        p.deliver(Vec::new(), out);
        assert!(p.a.peers[&B].offering.is_none());
        assert_eq!(p.a.join_offer(B, p.now), Err("Bob's event is under way".into()));
        // One we only heard of (another shown to us) is joined too; past its
        // countdown it's under way.
        let out = p.b.invite(0, true, 14, p.now + p.skew).unwrap();
        p.deliver(Vec::new(), out);
        p.a.invite = None;
        p.a.joining = None;
        assert!(p.a.join_offer(B, p.now).is_ok());
        assert_eq!(p.a.invite.as_ref().map(|i| (i.event, i.answer)), Some((0, Some(true))));
        let out = p.b.close_offer(&[]);
        p.deliver(Vec::new(), out);
        let out = p.b.invite(0, true, 14, p.now + p.skew).unwrap();
        p.deliver(Vec::new(), out);
        p.a.invite = None;
        p.a.joining = None;
        assert!(p.a.join_offer(B, p.now + crate::invite::INVITE_FOR + 1.0).is_err());
    }

    #[test]
    fn an_invitee_who_cant_join_is_told_and_not_waited_for() {
        // Ann's career hasn't Snow Jam open: the starter counts her out,
        // and she sees why.
        let mut p = free_pair(0);
        let out = p.b.invite(0, true, 14, p.now + p.skew).unwrap();
        assert!(p.b.offer_decided(p.now + p.skew), "nobody to wait for");
        p.deliver(Vec::new(), out);
        let i = p.a.invite.clone().unwrap();
        assert_eq!(i.cannot.as_deref(), Some("not open in your career"));
        assert!(!i.open(p.now));
        assert!(p.a.answer_invite(true, p.now).is_empty());
        // Busy (in an event of her own): the same.
        let mut p = free_pair(1);
        p.a.free = false;
        let out = p.b.invite(0, true, 14, p.now + p.skew).unwrap();
        p.deliver(Vec::new(), out);
        assert_eq!(p.a.invite.as_ref().unwrap().cannot.as_deref(), Some("busy"));
        assert!(p.b.offer_decided(p.now + p.skew), "her no came at once");
        // Nobody else here: no invitation, the event ours alone.
        let mut lone = Lobby::new(hello("Cid", false));
        lone.key = Some(9);
        assert!(lone.invite(0, true, 14, 0.0).is_err());
        // Six players at most in a race: the first to say yes.
        let mut o = Offer::new(1, 0, true, 14, (10..17).map(|k| (k, true)), 0.0);
        for k in (10..17u32).rev() {
            o.answer(PeerKey::from(k), 1, true, f64::from(100 - k));
        }
        assert_eq!(o.accepted(5), vec![16, 15, 14, 13, 12]);
    }
}
