//! The messages players send each other, and their encoding: a header (the
//! magic `S3` and the protocol's version, which every version keeps where
//! it is, so a peer on another version is told apart and refused with a
//! clear message rather than misread), the message's kind and its fields.

use glam::{Quat, Vec3};

use crate::wire::{Reader, WireError, Writer};

/// The protocol's version: raised with any change to a message's layout or
/// meaning. Peers on different versions refuse each other
/// ([`crate::lobby`]).
pub const PROTOCOL: u16 = 17;

/// The first protocol whose [`Hello`] begins with the game's version and
/// the player's name ([`Message::peek_hello`]), as every later one's will:
/// a player on another protocol is then told which version it has.
pub const HELLO_PREFIX_SINCE: u16 = 17;

/// The most start groups a [`Message::StartSum`] carries.
pub const MAX_SUMS: usize = 16;

const MAGIC: [u8; 2] = *b"S3";

/// The most joints a snapshot carries (a rider has about 60).
pub const MAX_JOINTS: usize = 128;

/// The sphere tree's centres a body carries (`ssx3_rider::pose::SPHERES`).
pub const MAX_TREE: usize = 10;

/// A rider as drawn, at one moment: what a ghost of it needs. Positions and
/// rotations are the drawn model's, in the game's Bevy space (metres, Y up):
/// its root, each joint's local rotation in skeleton order, the hips' local
/// translation (the model's cm), and the board's place in the root's frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// Counts up with each snapshot sent: older ones arriving late are
    /// dropped.
    pub seq: u32,
    /// The sender's clock (ms since its session began) as it was drawn.
    pub time: u32,
    /// The location the rider is in: only players in the same one see
    /// each other.
    pub location: u8,
    /// Drawn at all (not between races, not hidden by a cinematic).
    pub shown: bool,
    pub pos: Vec3,
    pub rot: Quat,
    pub scale: f32,
    /// m/s, for carrying the ghost on over a late packet.
    pub vel: Vec3,
    pub hips: Vec3,
    pub joints: Vec<Quat>,
    pub board_pos: Vec3,
    pub board_rot: Quat,
    pub board_scale: f32,
    /// What the board's snow effects read of the rider (its trail, its
    /// spray), for drawing the ghost's as the game draws an AI rider's;
    /// none while it isn't riding.
    pub fx: Option<Box<BoardFx>>,
    /// The rider's body for bumping (`docs/online.md`, *Bumping*): sent
    /// only while its player has `bumping` on and its rider can be bumped
    /// (riding free, not just dropped or reset). In the game's axes and
    /// units (cm, Z up), as the sender's last tick left it.
    pub body: Option<Box<ssx3_rider::rivals::Body>>,
    /// With a body: its rider just placed and not to be knocked yet
    /// (`crate::bump`, *immunity*).
    pub immune: bool,
}

impl Default for Snapshot {
    fn default() -> Self {
        Snapshot { seq: 0, time: 0, location: 0, shown: true, pos: Vec3::ZERO, rot: Quat::IDENTITY, scale: 1.0, vel: Vec3::ZERO, hips: Vec3::ZERO, joints: Vec::new(), board_pos: Vec3::ZERO, board_rot: Quat::IDENTITY, board_scale: 1.0, fx: None, body: None, immune: false }
    }
}

/// The most puffs a snapshot carries (those asked for since the last).
pub const MAX_PUFFS: usize = 4;

/// The board's state as its trail and spray read it (`ssx3_fx::trail::
/// Input`, `ssx3_fx::spray::Input`), less what the ghost's drawn pose
/// gives: in the game's axes and units (cm, Z up), as the sender's tick
/// left them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BoardFx {
    /// The physics mode (0 ground, 1 air, 2 tumble, 3 frozen, 4 rail, 5 arc).
    pub mode: u8,
    /// The trail marks the snow.
    pub marking: bool,
    pub surface: u16,
    pub stance: bool,
    pub resetting: bool,
    pub getting_up: bool,
    /// A board press's anim, while pressing.
    pub press: Option<u16>,
    pub lean: f32,
    pub brake: f32,
    pub hold: f32,
    /// The board's height over the ground (`Rider+0x454`).
    pub height: f32,
    pub velocity: Vec3,
    pub normal: Vec3,
    pub side: Vec3,
    /// The board's up (`Rider+0x1C0`), which its shadow's frame takes.
    pub up: Vec3,
    /// The ground hit (`Rider+0x460`).
    pub ground: Vec3,
    /// The four points the trail is laid from.
    pub corners: [Vec3; 4],
    /// The ground colour (A, R, G, B).
    pub colour: [f32; 4],
    /// The wake's newest outer fan, while one lives.
    pub wake: Option<Vec3>,
    /// The spray's puffs asked for since the last snapshot: strength,
    /// place, normal.
    pub puffs: Vec<(f32, Vec3, Vec3)>,
}

/// What a player is doing, as its status tells the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Activity {
    /// Riding the lobby's free ride (or any course of its own).
    #[default]
    FreeRide,
    /// Loading or waiting at the start of the host's event `event`, round
    /// `round`.
    Loading { event: u8, round: u32 },
    /// Riding it.
    Running { event: u8, round: u32 },
    /// Its run over, its score sent.
    Done { event: u8, round: u32 },
    /// A World Circuit heat's results screen left with its Continue (Next
    /// Heat): waiting for the next heat (`crate::lobby::Lobby::heat_go`).
    Continued { event: u8, round: u32 },
    /// Out of the mountain: in the front end (the lodge, its menus).
    Lodge,
}

/// Who a player is: sent once to each peer as it is met.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hello {
    /// The game's version (`ssx3-game`'s crate version, as releases number
    /// it): players on different versions refuse each other, saying which
    /// each has. Encoded first, with the name, in every protocol from
    /// [`HELLO_PREFIX_SINCE`] on.
    pub game: String,
    /// The hash of the game's data ([`crate::data_hash`]): peers with other
    /// data refuse each other.
    pub data_hash: u64,
    /// Hosting the room (picks and starts the events).
    pub host: bool,
    pub name: String,
    /// The rider (a file-name prefix: `zoe`, `mac`) and its outfit's items
    /// (the profile's worn items; none: a new career's).
    pub rider: String,
    pub worn: Option<Vec<i16>>,
    /// The hash of what changes a tick besides the data (the gameplay
    /// mods on and their options): players racing together must share it.
    pub sim: u64,
    /// The player's id, made once and kept in its settings: a player back
    /// (under a new peer id) is known by it, never by its name.
    pub player: u64,
    /// When the player first joined the room (ms since 1970, its clock):
    /// players under the same name are told apart in this order
    /// ([`crate::lobby::display_names`]).
    pub since: u64,
}

/// A seat of a race together as the host sends it to a player taking its
/// rider back: the player's name, rider and outfit, as the race was set
/// up with them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SeatInfo {
    pub name: String,
    pub rider: String,
    pub worn: Option<Vec<i16>>,
}

/// A race the host starts: everything each machine sets its race up from,
/// so that every machine's is the same.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RaceSpec {
    /// The game's random numbers as the race's load begins (each machine
    /// seeds the race's generator from them as the load does).
    pub seed: [u32; 6],
    /// The players' peers by slot: slot 0 the host's, the rest of the six
    /// slots the game's AI riders.
    pub seats: Vec<u128>,
    /// The session's input delay and most ticks of rollback.
    pub input_delay: u8,
    pub max_rollback: u8,
    /// A World Circuit event's heat (`docs/online.md`, *World Circuit
    /// together*); none for Quick Play's race.
    pub circuit: Option<HeatSpec>,
    /// Each seat's player as the host set the race up (its name, rider and
    /// outfit), by slot: every machine seats these, never its own view of
    /// the players' hellos (a hello told again as a player's ride changes,
    /// `Lobby::set_look`, can reach one machine before the race and another
    /// after it). Empty only from a test.
    pub looks: Vec<SeatInfo>,
}

/// A World Circuit heat raced together: which heat (1 the qualifier, 2
/// the semi-final, 3 the final), the AI riders in the slots after the
/// players (each its character and override, as `gmhandler_seat_heat`
/// leaves a slot) and the AI's race difficulty (the host's career's; none:
/// a new career's).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HeatSpec {
    pub heat: u8,
    pub ai: Vec<(i8, i8)>,
    pub difficulty: Option<u8>,
    /// The room's handler as the qualifier dealt it, so any player can
    /// take it over (the host leaving, `crate::circuit::RoomEvent::of`):
    /// the three heats' seats (`gmhandler_seat_shuffle`'s) and the first
    /// heat's slot 0 player's seat (character, override, the event's
    /// rival).
    pub deal: [[i8; 6]; 3],
    pub seat: [i8; 3],
}

/// The most players in a race: the game's six slots.
pub const MAX_RACERS: usize = 6;

/// A message.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Hello(Hello),
    /// The player's lobby state, sent on any change and every few seconds.
    /// `open`: the events (a bit per index, 0–13) the player's own career
    /// has open in World Circuit.
    /// `host`: the player's claim to host the room, its term (0: none;
    /// `crate::lobby`, *The host*).
    /// `bumping`: the player's option of that name (`docs/online.md`,
    /// *Bumping*).
    /// `progress`: how far down its location's course the player's rider
    /// is, 0–254 (255 unknown); `heat`: a World Circuit race's heat it
    /// rides (0 none): what the online map shows of it.
    /// `paused`: the player has its game paused in the free ride, its rider
    /// braking to a stop ([`crate::pause`]): its name tag marked, its rider
    /// not bumped.
    Status { ready: bool, location: u8, activity: Activity, open: u32, host: u32, bumping: bool, progress: u8, heat: u8, paused: bool },
    /// The host's event pick (an index in the events table), or none;
    /// `circuit`: as World Circuit's.
    Pick { event: Option<u8>, circuit: bool },
    /// The host (or an invitation's starter, `crate::lobby`, *Invitations*)
    /// starts `event` as round `round`; the runs start at `at` (the
    /// sender's clock, ms); `circuit`: as World Circuit's; `seats`: the
    /// players in it (empty: the whole room, the host's own pick).
    Start { event: u8, round: u32, at: u64, circuit: bool, seats: Vec<u128> },
    /// Clock sync with the host: sent at the sender's `sent`, answered with
    /// the host's clock.
    Ping { sent: u64 },
    Pong { sent: u64, host: u64 },
    State(Snapshot),
    /// A run's result; in a heat raced together the sender's place and
    /// the heat's order (the slots by place; empty otherwise).
    Score { round: u32, event: u8, score: i32, dnf: bool, place: u8, order: Vec<u8> },
    /// Leaving.
    Bye,
    /// The host starts the race `event` as round `round` at `at` (the
    /// host's clock, ms): its set-up.
    Race { event: u8, round: u32, at: u64, spec: RaceSpec },
    /// The host to a player who joins (or rejoins) while round `round` is
    /// under way: watch it (its event, World Circuit's or not, and a
    /// race's set-up for who rides it) until it is over.
    Watch { event: u8, round: u32, circuit: bool, race: Option<RaceSpec> },
    /// The race's server (the host riding it, else its player with the
    /// smallest peer id) to a player back while the race it rode in slot
    /// `slot` is under way: set the race up (`spec`, its seats `seats`),
    /// ask for its state ([`Message::StateAsk`]) and follow it from there
    /// with the pads that come ([`Message::Pads`]), then take the rider
    /// back ([`Message::Handover`]; `docs/online.md`, *Taking a rider
    /// back*).
    Retake { round: u32, event: u8, slot: u8, spec: RaceSpec, seats: Vec<SeatInfo> },
    /// A player entering `event` from its free ride (`docs/online.md`,
    /// *Events from the free ride*) invites the others: invitation `id`,
    /// World Circuit's or not (`circuit`), where it is (`location`), the
    /// answers taken for `ms` from now.
    Invite { id: u32, event: u8, circuit: bool, location: u8, ms: u32 },
    /// An invitee's answer to invitation `id`.
    InviteAnswer { id: u32, yes: bool },
    /// The starter closes invitation `id`: `go`, the receiver rides the
    /// round that follows (its start sent just before); else it doesn't
    /// (it declined, wasn't taken, or nobody joined).
    InviteOver { id: u32, go: bool },
    /// A player told to take its rider back, its race loaded: the race's
    /// state, please (`state`; else the pads from tick 0, to follow the
    /// race from its first tick), for its slot `slot`. Asked again if a
    /// transfer fails or stalls, and of the next server if its server
    /// leaves (which serves it by the slot: any player riding the race can).
    StateAsk { round: u32, slot: u8, state: bool },
    /// A part of the race's state at tick `tick` (`total` bytes in all,
    /// this part from `offset`): the server's answer, the pads from that
    /// tick after it.
    StateChunk { round: u32, tick: u32, total: u32, offset: u32, data: Vec<u8> },
    /// The race's confirmed pads from tick `from` on ([`crate::padlog`],
    /// compressed).
    Pads { round: u32, from: u32, data: Vec<u8> },
    /// A player following the race has stepped it to `tick`, near the
    /// newest pads.
    CaughtUp { round: u32, tick: u32 },
    /// The race's server to the race's players: from tick `at` the race is
    /// a new session (`generation`) among `slots` (each slot's peer); a slot
    /// absent from the session before is its player's again. Proposed:
    /// each answers ([`Message::HandoverAck`]), and it holds once the server
    /// says so ([`Message::HandoverGo`]).
    Handover { round: u32, at: u32, generation: u8, slots: Vec<(u8, u128)> },
    /// A player's answer to a handover: whether it can begin the new
    /// session at its tick (not past it already).
    HandoverAck { round: u32, generation: u8, ok: bool },
    /// The server to the room: the handover proposed holds (`go`; every
    /// player said yes) with its slots, or is off.
    HandoverGo { round: u32, generation: u8, go: bool, slots: Vec<(u8, u128)> },
    /// Bumping in the free ride (`docs/online.md`, *Bumping*): our rider
    /// met the receiver's (a bump, or our punch); the knock its rider
    /// takes, `impulse` (cm/s) along `dir`, and where we saw its rider
    /// (`at`, cm, the game's axes). `id` counts up per sender.
    Bump { id: u32, impulse: f32, dir: Vec3, punch: bool, at: Vec3 },
    /// A race player's race as it stands before its first tick, to every
    /// other seated player: each start group's hash (the checksum's groups,
    /// then the start's own), compared before the session begins.
    StartSum { round: u32, sums: Vec<u64> },
    /// Bumping: the sender's rider crashed from our punch `id` (a
    /// [`Message::Bump`] of ours), so our machine shows the game's
    /// knockdown message for it as for an AI rider knocked down.
    KnockedDown { id: u32 },
}

/// Why a packet wasn't taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// Not one of ours.
    NotOurs,
    /// Another version of the protocol (its number).
    OtherProtocol(u16),
    Wire(WireError),
}

impl From<WireError> for DecodeError {
    fn from(e: WireError) -> Self {
        DecodeError::Wire(e)
    }
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::NotOurs => f.write_str("not an SSX 3 port packet"),
            DecodeError::OtherProtocol(v) => write!(f, "protocol {v} (this build speaks {PROTOCOL})"),
            DecodeError::Wire(e) => e.fmt(f),
        }
    }
}

/// An outfit's items (none: a new career's).
fn worn(w: &mut Writer, worn: Option<&[i16]>) {
    match worn {
        None => w.u8(0xFF),
        Some(items) => {
            let n = items.len().min(0xFE);
            w.u8(n as u8);
            for &i in &items[..n] {
                w.i16(i);
            }
        }
    }
}

fn read_worn(r: &mut Reader<'_>) -> Result<Option<Vec<i16>>, WireError> {
    let n = r.u8()?;
    Ok(if n == 0xFF { None } else { Some((0..n).map(|_| r.i16()).collect::<Result<_, _>>()?) })
}

/// A session's slots, each its peer.
fn seat_slots(w: &mut Writer, slots: &[(u8, u128)]) {
    let n = slots.len().min(MAX_RACERS);
    w.u8(n as u8);
    for &(k, key) in &slots[..n] {
        w.u8(k);
        w.u64(key as u64);
        w.u64((key >> 64) as u64);
    }
}

fn read_seat_slots(r: &mut Reader<'_>) -> Result<Vec<(u8, u128)>, WireError> {
    let n = usize::from(r.u8()?);
    if n > MAX_RACERS {
        return Err(WireError::Bad("slots"));
    }
    (0..n).map(|_| Ok((r.u8()?, u128::from(r.u64()?) | u128::from(r.u64()?) << 64))).collect()
}

fn race_spec(w: &mut Writer, spec: &RaceSpec) {
    for &x in &spec.seed {
        w.u32(x);
    }
    let n = spec.seats.len().min(MAX_RACERS);
    w.u8(n as u8);
    for &k in &spec.seats[..n] {
        w.u64(k as u64);
        w.u64((k >> 64) as u64);
    }
    w.u8(spec.input_delay);
    w.u8(spec.max_rollback);
    w.bool(spec.circuit.is_some());
    if let Some(c) = &spec.circuit {
        w.u8(c.heat);
        let n = c.ai.len().min(MAX_RACERS);
        w.u8(n as u8);
        for &(ch, over) in &c.ai[..n] {
            w.u8(ch as u8);
            w.u8(over as u8);
        }
        w.u8(c.difficulty.unwrap_or(0xFF));
        for x in c.deal.iter().flatten().chain(&c.seat) {
            w.u8(*x as u8);
        }
    }
    let n = spec.looks.len().min(MAX_RACERS);
    w.u8(n as u8);
    for s in &spec.looks[..n] {
        seat_info(w, s);
    }
}

fn seat_info(w: &mut Writer, s: &SeatInfo) {
    w.str(&s.name);
    w.str(&s.rider);
    worn(w, s.worn.as_deref());
}

fn read_seat_info(r: &mut Reader<'_>) -> Result<SeatInfo, WireError> {
    Ok(SeatInfo { name: r.str()?, rider: r.str()?, worn: read_worn(r)? })
}

/// Peer ids, six at most.
fn keys(w: &mut Writer, keys: &[u128]) {
    let n = keys.len().min(MAX_RACERS);
    w.u8(n as u8);
    for &k in &keys[..n] {
        w.u64(k as u64);
        w.u64((k >> 64) as u64);
    }
}

fn read_keys(r: &mut Reader<'_>) -> Result<Vec<u128>, WireError> {
    let n = usize::from(r.u8()?);
    if n > MAX_RACERS {
        return Err(WireError::Bad("seat count"));
    }
    (0..n).map(|_| Ok(u128::from(r.u64()?) | u128::from(r.u64()?) << 64)).collect()
}

fn read_race_spec(r: &mut Reader<'_>) -> Result<RaceSpec, DecodeError> {
    let mut seed = [0; 6];
    for x in &mut seed {
        *x = r.u32()?;
    }
    let n = usize::from(r.u8()?);
    if n == 0 || n > MAX_RACERS {
        return Err(WireError::Bad("seat count").into());
    }
    let seats = (0..n).map(|_| Ok(u128::from(r.u64()?) | u128::from(r.u64()?) << 64)).collect::<Result<_, WireError>>()?;
    let (input_delay, max_rollback) = (r.u8()?, r.u8()?);
    let circuit = if r.bool()? {
        let heat = r.u8()?;
        let n = usize::from(r.u8()?);
        if n > MAX_RACERS {
            return Err(WireError::Bad("AI seats").into());
        }
        let ai = (0..n).map(|_| Ok((r.u8()? as i8, r.u8()? as i8))).collect::<Result<_, WireError>>()?;
        let difficulty = Some(r.u8()?).filter(|&d| d != 0xFF);
        let mut deal = [[0i8; 6]; 3];
        for x in deal.iter_mut().flatten() {
            *x = r.u8()? as i8;
        }
        let mut seat = [0i8; 3];
        for x in &mut seat {
            *x = r.u8()? as i8;
        }
        Some(HeatSpec { heat, ai, difficulty, deal, seat })
    } else {
        None
    };
    let looks = usize::from(r.u8()?);
    if looks != 0 && looks != n {
        return Err(WireError::Bad("seats' players").into());
    }
    let looks = (0..looks).map(|_| read_seat_info(r)).collect::<Result<_, WireError>>()?;
    Ok(RaceSpec { seed, seats, input_delay, max_rollback, circuit, looks })
}

fn activity(w: &mut Writer, a: Activity) {
    let (k, event, round) = match a {
        Activity::FreeRide => (0, 0, 0),
        Activity::Loading { event, round } => (1, event, round),
        Activity::Running { event, round } => (2, event, round),
        Activity::Done { event, round } => (3, event, round),
        Activity::Continued { event, round } => (4, event, round),
        Activity::Lodge => (5, 0, 0),
    };
    w.u8(k);
    w.u8(event);
    w.u32(round);
}

fn read_activity(r: &mut Reader) -> Result<Activity, WireError> {
    let (k, event, round) = (r.u8()?, r.u8()?, r.u32()?);
    Ok(match k {
        0 => Activity::FreeRide,
        1 => Activity::Loading { event, round },
        2 => Activity::Running { event, round },
        3 => Activity::Done { event, round },
        4 => Activity::Continued { event, round },
        5 => Activity::Lodge,
        _ => return Err(WireError::Bad("activity")),
    })
}

impl Message {
    /// The packet.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.0.extend_from_slice(&MAGIC);
        w.u16(PROTOCOL);
        match self {
            Message::Hello(h) => {
                w.u8(1);
                // The version and the name first: kept here by every
                // later protocol ([`Message::peek_hello`]).
                w.str(&h.game);
                w.str(&h.name);
                w.u64(h.data_hash);
                w.bool(h.host);
                w.str(&h.rider);
                match &h.worn {
                    None => w.u8(0xFF),
                    Some(items) => {
                        let n = items.len().min(0xFE);
                        w.u8(n as u8);
                        for &i in &items[..n] {
                            w.i16(i);
                        }
                    }
                }
                w.u64(h.sim);
                w.u64(h.player);
                w.u64(h.since);
            }
            Message::Status { ready, location, activity: a, open, host, bumping, progress, heat, paused } => {
                w.u8(2);
                w.bool(*ready);
                w.u8(*location);
                activity(&mut w, *a);
                w.u32(*open);
                w.u32(*host);
                w.bool(*bumping);
                w.u8(*progress);
                w.u8(*heat);
                w.bool(*paused);
            }
            Message::Pick { event, circuit } => {
                w.u8(3);
                w.u8(event.map_or(0xFF, |e| e));
                w.bool(*circuit);
            }
            Message::Start { event, round, at, circuit, seats } => {
                w.u8(4);
                w.u8(*event);
                w.u32(*round);
                w.u64(*at);
                w.bool(*circuit);
                keys(&mut w, seats);
            }
            Message::Ping { sent } => {
                w.u8(5);
                w.u64(*sent);
            }
            Message::Pong { sent, host } => {
                w.u8(6);
                w.u64(*sent);
                w.u64(*host);
            }
            Message::State(s) => {
                w.u8(7);
                w.u32(s.seq);
                w.u32(s.time);
                w.u8(s.location);
                w.bool(s.shown);
                w.vec3(s.pos);
                w.quat(s.rot);
                w.f32(s.scale);
                w.vec3(s.vel);
                w.vec3(s.hips);
                let n = s.joints.len().min(MAX_JOINTS);
                w.u8(n as u8);
                for &q in &s.joints[..n] {
                    w.quat(q);
                }
                w.vec3(s.board_pos);
                w.quat(s.board_rot);
                w.f32(s.board_scale);
                w.bool(s.fx.is_some());
                if let Some(f) = &s.fx {
                    w.u8(f.mode);
                    w.u8(u8::from(f.marking) | u8::from(f.stance) << 1 | u8::from(f.resetting) << 2 | u8::from(f.getting_up) << 3 | u8::from(f.press.is_some()) << 4 | u8::from(f.wake.is_some()) << 5);
                    w.u16(f.surface);
                    w.u16(f.press.unwrap_or(0));
                    for x in [f.lean, f.brake, f.hold, f.height] {
                        w.f32(x);
                    }
                    for v in [f.velocity, f.normal, f.side, f.up, f.ground] {
                        w.vec3(v);
                    }
                    for &c in &f.corners {
                        w.vec3(c);
                    }
                    for c in f.colour {
                        w.f32(c);
                    }
                    w.vec3(f.wake.unwrap_or(Vec3::ZERO));
                    let n = f.puffs.len().min(MAX_PUFFS);
                    w.u8(n as u8);
                    for &(strength, place, normal) in &f.puffs[..n] {
                        w.f32(strength);
                        w.vec3(place);
                        w.vec3(normal);
                    }
                }
                w.bool(s.body.is_some());
                if let Some(b) = &s.body {
                    w.vec3(b.pos);
                    let n = b.tree.len().min(MAX_TREE);
                    w.u8(n as u8);
                    for &c in &b.tree[..n] {
                        w.vec3(c);
                    }
                    w.f32(b.size);
                    w.vec3(b.normal);
                    w.vec3(b.vel);
                    w.f32(b.mass);
                    w.bool(s.immune);
                }
            }
            Message::StartSum { round, sums } => {
                w.u8(24);
                w.u32(*round);
                w.u8(sums.len().min(MAX_SUMS) as u8);
                for &x in sums.iter().take(MAX_SUMS) {
                    w.u64(x);
                }
            }
            Message::KnockedDown { id } => {
                w.u8(25);
                w.u32(*id);
            }
            Message::Bump { id, impulse, dir, punch, at } => {
                w.u8(23);
                w.u32(*id);
                w.f32(*impulse);
                w.vec3(*dir);
                w.bool(*punch);
                w.vec3(*at);
            }
            Message::Score { round, event, score, dnf, place, order } => {
                w.u8(8);
                w.u32(*round);
                w.u8(*event);
                w.i32(*score);
                w.bool(*dnf);
                w.u8(*place);
                let n = order.len().min(MAX_RACERS);
                w.u8(n as u8);
                for &k in &order[..n] {
                    w.u8(k);
                }
            }
            Message::Bye => w.u8(9),
            Message::Race { event, round, at, spec } => {
                w.u8(10);
                w.u8(*event);
                w.u32(*round);
                w.u64(*at);
                race_spec(&mut w, spec);
            }
            Message::Watch { event, round, circuit, race } => {
                w.u8(11);
                w.u8(*event);
                w.u32(*round);
                w.bool(*circuit);
                w.bool(race.is_some());
                if let Some(spec) = race {
                    race_spec(&mut w, spec);
                }
            }
            Message::Retake { round, event, slot, spec, seats } => {
                w.u8(12);
                w.u32(*round);
                w.u8(*event);
                w.u8(*slot);
                race_spec(&mut w, spec);
                let n = seats.len().min(MAX_RACERS);
                w.u8(n as u8);
                for s in &seats[..n] {
                    seat_info(&mut w, s);
                }
            }
            Message::Pads { round, from, data } => {
                w.u8(13);
                w.u32(*round);
                w.u32(*from);
                w.bytes(data);
            }
            Message::CaughtUp { round, tick } => {
                w.u8(14);
                w.u32(*round);
                w.u32(*tick);
            }
            Message::StateAsk { round, slot, state } => {
                w.u8(16);
                w.u32(*round);
                w.u8(*slot);
                w.bool(*state);
            }
            Message::StateChunk { round, tick, total, offset, data } => {
                w.u8(17);
                w.u32(*round);
                w.u32(*tick);
                w.u32(*total);
                w.u32(*offset);
                w.bytes(data);
            }
            Message::HandoverAck { round, generation, ok } => {
                w.u8(18);
                w.u32(*round);
                w.u8(*generation);
                w.bool(*ok);
            }
            Message::HandoverGo { round, generation, go, slots } => {
                w.u8(19);
                w.u32(*round);
                w.u8(*generation);
                w.bool(*go);
                seat_slots(&mut w, slots);
            }
            Message::Invite { id, event, circuit, location, ms } => {
                w.u8(20);
                w.u32(*id);
                w.u8(*event);
                w.bool(*circuit);
                w.u8(*location);
                w.u32(*ms);
            }
            Message::InviteAnswer { id, yes } => {
                w.u8(21);
                w.u32(*id);
                w.bool(*yes);
            }
            Message::InviteOver { id, go } => {
                w.u8(22);
                w.u32(*id);
                w.bool(*go);
            }
            Message::Handover { round, at, generation, slots } => {
                w.u8(15);
                w.u32(*round);
                w.u32(*at);
                w.u8(*generation);
                seat_slots(&mut w, slots);
            }
        }
        w.0
    }

    /// A hello's game version and player name, from any protocol since
    /// [`HELLO_PREFIX_SINCE`] (another's too, which [`Message::decode`]
    /// refuses): `None` for anything else.
    pub fn peek_hello(bytes: &[u8]) -> Option<(String, String)> {
        if bytes.get(..2) != Some(&MAGIC[..]) {
            return None;
        }
        let mut r = Reader::new(&bytes[2..]);
        if r.u16().ok()? < HELLO_PREFIX_SINCE || r.u8().ok()? != 1 {
            return None;
        }
        Some((r.str().ok()?, r.str().ok()?))
    }

    /// A packet read; another version's is told apart by its header alone.
    pub fn decode(bytes: &[u8]) -> Result<Message, DecodeError> {
        if bytes.get(..2) != Some(&MAGIC[..]) {
            return Err(DecodeError::NotOurs);
        }
        let mut r = Reader::new(&bytes[2..]);
        let version = r.u16()?;
        if version != PROTOCOL {
            return Err(DecodeError::OtherProtocol(version));
        }
        let m = match r.u8()? {
            1 => {
                let (game, name, data_hash, host, rider) = (r.str()?, r.str()?, r.u64()?, r.bool()?, r.str()?);
                let n = r.u8()?;
                let worn = if n == 0xFF { None } else { Some((0..n).map(|_| r.i16()).collect::<Result<_, _>>()?) };
                Message::Hello(Hello { game, data_hash, host, name, rider, worn, sim: r.u64()?, player: r.u64()?, since: r.u64()? })
            }
            2 => Message::Status { ready: r.bool()?, location: r.u8()?, activity: read_activity(&mut r)?, open: r.u32()?, host: r.u32()?, bumping: r.bool()?, progress: r.u8()?, heat: r.u8()?, paused: r.bool()? },
            3 => Message::Pick { event: Some(r.u8()?).filter(|&e| e != 0xFF), circuit: r.bool()? },
            4 => Message::Start { event: r.u8()?, round: r.u32()?, at: r.u64()?, circuit: r.bool()?, seats: read_keys(&mut r)? },
            5 => Message::Ping { sent: r.u64()? },
            6 => Message::Pong { sent: r.u64()?, host: r.u64()? },
            7 => {
                let (seq, time, location, shown) = (r.u32()?, r.u32()?, r.u8()?, r.bool()?);
                let (pos, rot, scale, vel, hips) = (r.vec3()?, r.quat()?, r.f32()?, r.vec3()?, r.vec3()?);
                let n = usize::from(r.u8()?);
                if n > MAX_JOINTS {
                    return Err(WireError::Bad("joint count").into());
                }
                let joints = (0..n).map(|_| r.quat()).collect::<Result<_, _>>()?;
                let (board_pos, board_rot, board_scale) = (r.vec3()?, r.quat()?, r.f32()?);
                let fx = if r.bool()? { Some(Box::new(read_fx(&mut r)?)) } else { None };
                let (body, immune) = if r.bool()? { (Some(Box::new(read_body(&mut r)?)), r.bool()?) } else { (None, false) };
                Message::State(Snapshot { seq, time, location, shown, pos, rot, scale, vel, hips, joints, board_pos, board_rot, board_scale, fx, body, immune })
            }
            8 => {
                let (round, event, score, dnf, place) = (r.u32()?, r.u8()?, r.i32()?, r.bool()?, r.u8()?);
                let n = usize::from(r.u8()?);
                if n > MAX_RACERS {
                    return Err(WireError::Bad("order").into());
                }
                let order = (0..n).map(|_| r.u8()).collect::<Result<_, _>>()?;
                Message::Score { round, event, score, dnf, place, order }
            }
            9 => Message::Bye,
            10 => {
                let (event, round, at) = (r.u8()?, r.u32()?, r.u64()?);
                Message::Race { event, round, at, spec: read_race_spec(&mut r)? }
            }
            11 => {
                let (event, round, circuit) = (r.u8()?, r.u32()?, r.bool()?);
                let race = if r.bool()? { Some(read_race_spec(&mut r)?) } else { None };
                Message::Watch { event, round, circuit, race }
            }
            12 => {
                let (round, event, slot) = (r.u32()?, r.u8()?, r.u8()?);
                let spec = read_race_spec(&mut r)?;
                let n = usize::from(r.u8()?);
                if n > MAX_RACERS {
                    return Err(WireError::Bad("seats").into());
                }
                let seats = (0..n).map(|_| read_seat_info(&mut r)).collect::<Result<_, WireError>>()?;
                Message::Retake { round, event, slot, spec, seats }
            }
            13 => Message::Pads { round: r.u32()?, from: r.u32()?, data: r.bytes()? },
            14 => Message::CaughtUp { round: r.u32()?, tick: r.u32()? },
            15 => {
                let (round, at, generation) = (r.u32()?, r.u32()?, r.u8()?);
                Message::Handover { round, at, generation, slots: read_seat_slots(&mut r)? }
            }
            16 => Message::StateAsk { round: r.u32()?, slot: r.u8()?, state: r.bool()? },
            17 => Message::StateChunk { round: r.u32()?, tick: r.u32()?, total: r.u32()?, offset: r.u32()?, data: r.bytes()? },
            18 => Message::HandoverAck { round: r.u32()?, generation: r.u8()?, ok: r.bool()? },
            19 => {
                let (round, generation, go) = (r.u32()?, r.u8()?, r.bool()?);
                Message::HandoverGo { round, generation, go, slots: read_seat_slots(&mut r)? }
            }
            20 => Message::Invite { id: r.u32()?, event: r.u8()?, circuit: r.bool()?, location: r.u8()?, ms: r.u32()? },
            21 => Message::InviteAnswer { id: r.u32()?, yes: r.bool()? },
            22 => Message::InviteOver { id: r.u32()?, go: r.bool()? },
            25 => Message::KnockedDown { id: r.u32()? },
            23 => Message::Bump { id: r.u32()?, impulse: r.f32()?, dir: r.vec3()?, punch: r.bool()?, at: r.vec3()? },
            24 => {
                let round = r.u32()?;
                let n = usize::from(r.u8()?);
                if n > MAX_SUMS {
                    return Err(WireError::Bad("start sums").into());
                }
                Message::StartSum { round, sums: (0..n).map(|_| r.u64()).collect::<Result<_, _>>()? }
            }
            _ => return Err(WireError::Bad("message kind").into()),
        };
        if r.rest() != 0 {
            return Err(WireError::Bad("length").into());
        }
        Ok(m)
    }
}

/// A snapshot's body for bumping.
fn read_body(r: &mut Reader) -> Result<ssx3_rider::rivals::Body, WireError> {
    let pos = r.vec3()?;
    let n = usize::from(r.u8()?);
    if n > MAX_TREE {
        return Err(WireError::Bad("tree count"));
    }
    let tree = (0..n).map(|_| r.vec3()).collect::<Result<_, _>>()?;
    Ok(ssx3_rider::rivals::Body { pos, tree, size: r.f32()?, normal: r.vec3()?, vel: r.vec3()?, mass: r.f32()? })
}

/// A snapshot's [`BoardFx`].
fn read_fx(r: &mut Reader) -> Result<BoardFx, WireError> {
    let (mode, flags, surface, press) = (r.u8()?, r.u8()?, r.u16()?, r.u16()?);
    let (lean, brake, hold, height) = (r.f32()?, r.f32()?, r.f32()?, r.f32()?);
    let (velocity, normal, side, up, ground) = (r.vec3()?, r.vec3()?, r.vec3()?, r.vec3()?, r.vec3()?);
    let corners = [r.vec3()?, r.vec3()?, r.vec3()?, r.vec3()?];
    let colour = [r.f32()?, r.f32()?, r.f32()?, r.f32()?];
    let wake = r.vec3()?;
    let n = usize::from(r.u8()?);
    if n > MAX_PUFFS {
        return Err(WireError::Bad("puff count"));
    }
    let puffs = (0..n).map(|_| Ok((r.f32()?, r.vec3()?, r.vec3()?))).collect::<Result<_, WireError>>()?;
    let bit = |k: u8| flags & 1 << k != 0;
    Ok(BoardFx {
        mode,
        marking: bit(0),
        surface,
        stance: bit(1),
        resetting: bit(2),
        getting_up: bit(3),
        press: bit(4).then_some(press),
        lean,
        brake,
        hold,
        height,
        velocity,
        normal,
        side,
        up,
        ground,
        corners,
        colour,
        wake: bit(5).then_some(wake),
        puffs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        Snapshot {
            seq: 42,
            time: 123_456,
            location: 14,
            shown: true,
            pos: Vec3::new(10.0, -200.5, 3.25),
            rot: Quat::from_rotation_y(1.0),
            scale: 0.0085,
            vel: Vec3::new(0.0, -3.0, 12.0),
            hips: Vec3::new(0.0, 2.0, 95.0),
            joints: (0..60).map(|i| Quat::from_rotation_x(i as f32 * 0.1)).collect(),
            board_pos: Vec3::new(1.0, 2.0, 3.0),
            board_rot: Quat::from_rotation_z(0.5),
            board_scale: 1.0,
            fx: Some(Box::new(BoardFx {
                mode: 4,
                marking: true,
                surface: 7,
                stance: true,
                press: Some(0x1E3),
                lean: -0.25,
                hold: 0.5,
                height: -2.0,
                velocity: Vec3::new(900.0, 10.0, -40.0),
                normal: Vec3::Z,
                corners: [Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE],
                colour: [1.0, 0.5, 0.5, 0.5],
                wake: Some(Vec3::new(5.0, 6.0, 7.0)),
                puffs: vec![(2.0, Vec3::ONE, Vec3::Z); MAX_PUFFS],
                ..Default::default()
            })),
            body: None,
            immune: false,
        }
    }

    #[test]
    fn every_message_round_trips() {
        let msgs = [
            Message::Hello(Hello { game: "0.1.0".into(), data_hash: 0xDEAD_BEEF_0123, host: true, name: "Marcus".into(), rider: "zoe".into(), worn: Some(vec![3, -1, 40]), sim: 0x55, player: 0xABCD_0123_4567, since: 1_760_000_000_000 }),
            Message::Hello(Hello { name: "B".into(), rider: "mac".into(), ..Default::default() }),
            Message::Status { ready: true, location: 14, activity: Activity::Running { event: 8, round: 2 }, open: 0x3FFF, host: 3, bumping: false, progress: 128, heat: 2, paused: false },
            Message::Status { ready: false, location: 0, activity: Activity::FreeRide, open: 0, host: 0, bumping: true, progress: 255, heat: 0, paused: true },
            Message::Status { ready: false, location: 3, activity: Activity::Continued { event: 2, round: 7 }, open: 1, host: 1, bumping: false, progress: 0, heat: 1, paused: false },
            Message::Bump { id: 3, impulse: 250.5, dir: Vec3::X, punch: false, at: Vec3::new(1.0, 2.0, 3.0) },
            Message::StartSum { round: 2, sums: vec![1, u64::MAX, 0x1234_5678_9ABC_DEF0] },
            Message::KnockedDown { id: 0xDEAD_BEEF },
            Message::Pick { event: Some(8), circuit: true },
            Message::Pick { event: None, circuit: false },
            Message::Start { event: 5, round: 1, at: 1_000_000, circuit: true, seats: Vec::new() },
            Message::Start { event: 8, round: 2, at: 5, circuit: true, seats: vec![3, u128::MAX - 7] },
            Message::Invite { id: 7, event: 0, circuit: true, location: 14, ms: 20_000 },
            Message::InviteAnswer { id: 7, yes: true },
            Message::InviteOver { id: 7, go: false },
            Message::Ping { sent: 77 },
            Message::Pong { sent: 77, host: 99 },
            Message::Score { round: 3, event: 11, score: -20, dnf: true, place: 0xFF, order: Vec::new() },
            Message::Score { round: 3, event: 0, score: -4000, dnf: false, place: 1, order: vec![2, 0, 1, 5, 4, 3] },
            Message::Bye,
            Message::Race { event: 0, round: 4, at: 9_000, spec: RaceSpec { seed: [1, 2, 3, 4, 5, 6], seats: vec![u128::MAX - 3, 17], input_delay: 2, max_rollback: 8, circuit: None, looks: vec![SeatInfo { name: "Ann".into(), rider: "zoe".into(), worn: None }, SeatInfo { name: "Bob 2".into(), rider: "arielle".into(), worn: Some(vec![7, 41]) }] } },
            Message::Race { event: 2, round: 5, at: 9_000, spec: RaceSpec { seed: [1; 6], seats: vec![17], input_delay: 2, max_rollback: 8, circuit: Some(HeatSpec { heat: 3, ai: vec![(3, 0), (4, 12), (-1, 0)], difficulty: Some(2), deal: [[1, 2, 3, 4, 5, 6], [7, 8, 9, 10, 11, 12], [13, 14, 15, -1, 0, 3]], seat: [4, 12, 3] }), looks: Vec::new() } },
            Message::Watch { event: 2, round: 6, circuit: true, race: Some(RaceSpec { seed: [3; 6], seats: vec![17, 99], input_delay: 1, max_rollback: 6, circuit: Some(HeatSpec { heat: 2, ai: vec![(1, 0)], difficulty: None, ..Default::default() }), ..Default::default() }) },
            Message::Watch { event: 9, round: 1, circuit: false, race: None },
            Message::Retake { round: 3, event: 0, slot: 1, spec: RaceSpec { seed: [9; 6], seats: vec![1, 2], input_delay: 2, max_rollback: 8, circuit: None, looks: Vec::new() }, seats: vec![SeatInfo { name: "Ann".into(), rider: "zoe".into(), worn: None }, SeatInfo { name: "Bob".into(), rider: "mac".into(), worn: Some(vec![1, 2]) }] },
            Message::Pads { round: 3, from: 600, data: vec![1, 2, 3, 0, 255] },
            Message::CaughtUp { round: 3, tick: 4_000 },
            Message::Handover { round: 3, at: 4_120, generation: 1, slots: vec![(0, 5), (1, u128::MAX - 1)] },
            Message::StateAsk { round: 3, slot: 2, state: true },
            Message::StateChunk { round: 3, tick: 9_000, total: 300_000, offset: 16_384, data: vec![7; 40] },
            Message::HandoverAck { round: 3, generation: 2, ok: false },
            Message::HandoverGo { round: 3, generation: 2, go: true, slots: vec![(1, 5), (2, 9)] },

        ];
        for m in msgs {
            assert_eq!(Message::decode(&m.encode()), Ok(m.clone()), "{m:?}");
        }
    }

    #[test]
    fn a_state_fits_a_datagram_and_comes_back_close() {
        let s = snapshot();
        let bytes = Message::State(s.clone()).encode();
        // Under the ~1200 bytes a WebRTC datagram carries unsplit.
        assert!(bytes.len() < 900, "{} bytes", bytes.len());
        let Ok(Message::State(back)) = Message::decode(&bytes) else { panic!() };
        assert_eq!(back.fx, s.fx);
        assert_eq!((back.seq, back.time, back.location, back.pos, back.hips, back.joints.len()), (s.seq, s.time, s.location, s.pos, s.hips, 60));
        for (a, b) in back.joints.iter().zip(&s.joints) {
            assert!(a.dot(*b).abs() > 0.999_99);
        }
    }

    #[test]
    fn another_version_is_told_apart_and_junk_refused() {
        let mut bytes = Message::Bye.encode();
        bytes[2..4].copy_from_slice(&(PROTOCOL + 1).to_le_bytes());
        assert_eq!(Message::decode(&bytes), Err(DecodeError::OtherProtocol(PROTOCOL + 1)));
        // A later protocol's hello still says its version and name.
        let mut hello = Message::Hello(Hello { game: "0.2.0".into(), name: "Bo".into(), ..Default::default() }).encode();
        hello[2..4].copy_from_slice(&(PROTOCOL + 1).to_le_bytes());
        assert_eq!(Message::peek_hello(&hello), Some(("0.2.0".to_string(), "Bo".to_string())));
        assert_eq!(Message::peek_hello(&bytes), None);
        hello[2..4].copy_from_slice(&(HELLO_PREFIX_SINCE - 1).to_le_bytes());
        assert_eq!(Message::peek_hello(&hello), None);
        assert_eq!(Message::decode(b"hello"), Err(DecodeError::NotOurs));
        let mut long = Message::Bye.encode();
        long.push(0);
        assert!(matches!(Message::decode(&long), Err(DecodeError::Wire(_))));
        let mut cut = Message::State(snapshot()).encode();
        cut.truncate(cut.len() - 3);
        assert_eq!(Message::decode(&cut), Err(DecodeError::Wire(WireError::Short)));
    }
}
