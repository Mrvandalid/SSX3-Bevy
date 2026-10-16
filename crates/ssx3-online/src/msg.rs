//! The messages players send each other, and their encoding: a header (the
//! magic `S3` and the protocol's version, which every version keeps where
//! it is, so a peer on another version is told apart and refused with a
//! clear message rather than misread), the message's kind and its fields.

use glam::{Quat, Vec3};

use crate::wire::{Reader, WireError, Writer};

/// The protocol's version: raised with any change to a message's layout or
/// meaning. Peers on different versions refuse each other
/// ([`crate::lobby`]).
pub const PROTOCOL: u16 = 2;

const MAGIC: [u8; 2] = *b"S3";

/// The most joints a snapshot carries (a rider has about 60).
pub const MAX_JOINTS: usize = 128;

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
}

impl Default for Snapshot {
    fn default() -> Self {
        Snapshot { seq: 0, time: 0, location: 0, shown: true, pos: Vec3::ZERO, rot: Quat::IDENTITY, scale: 1.0, vel: Vec3::ZERO, hips: Vec3::ZERO, joints: Vec::new(), board_pos: Vec3::ZERO, board_rot: Quat::IDENTITY, board_scale: 1.0 }
    }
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
}

/// Who a player is: sent once to each peer as it is met.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hello {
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
}

/// The most players in a race: the game's six slots.
pub const MAX_RACERS: usize = 6;

/// A message.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Hello(Hello),
    /// The player's lobby state, sent on any change and every few seconds.
    Status { ready: bool, location: u8, activity: Activity },
    /// The host's event pick (an index in the events table), or none.
    Pick { event: Option<u8> },
    /// The host starts `event` as round `round`; the runs start at `at`
    /// (the host's clock, ms).
    Start { event: u8, round: u32, at: u64 },
    /// Clock sync with the host: sent at the sender's `sent`, answered with
    /// the host's clock.
    Ping { sent: u64 },
    Pong { sent: u64, host: u64 },
    State(Snapshot),
    /// A run's result.
    Score { round: u32, event: u8, score: i32, dnf: bool },
    /// Leaving.
    Bye,
    /// The host starts the race `event` as round `round` at `at` (the
    /// host's clock, ms): its set-up.
    Race { event: u8, round: u32, at: u64, spec: RaceSpec },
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

fn activity(w: &mut Writer, a: Activity) {
    let (k, event, round) = match a {
        Activity::FreeRide => (0, 0, 0),
        Activity::Loading { event, round } => (1, event, round),
        Activity::Running { event, round } => (2, event, round),
        Activity::Done { event, round } => (3, event, round),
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
                w.u64(h.data_hash);
                w.bool(h.host);
                w.str(&h.name);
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
            }
            Message::Status { ready, location, activity: a } => {
                w.u8(2);
                w.bool(*ready);
                w.u8(*location);
                activity(&mut w, *a);
            }
            Message::Pick { event } => {
                w.u8(3);
                w.u8(event.map_or(0xFF, |e| e));
            }
            Message::Start { event, round, at } => {
                w.u8(4);
                w.u8(*event);
                w.u32(*round);
                w.u64(*at);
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
            }
            Message::Score { round, event, score, dnf } => {
                w.u8(8);
                w.u32(*round);
                w.u8(*event);
                w.i32(*score);
                w.bool(*dnf);
            }
            Message::Bye => w.u8(9),
            Message::Race { event, round, at, spec } => {
                w.u8(10);
                w.u8(*event);
                w.u32(*round);
                w.u64(*at);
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
            }
        }
        w.0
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
                let (data_hash, host, name, rider) = (r.u64()?, r.bool()?, r.str()?, r.str()?);
                let n = r.u8()?;
                let worn = if n == 0xFF { None } else { Some((0..n).map(|_| r.i16()).collect::<Result<_, _>>()?) };
                Message::Hello(Hello { data_hash, host, name, rider, worn, sim: r.u64()? })
            }
            2 => Message::Status { ready: r.bool()?, location: r.u8()?, activity: read_activity(&mut r)? },
            3 => Message::Pick { event: Some(r.u8()?).filter(|&e| e != 0xFF) },
            4 => Message::Start { event: r.u8()?, round: r.u32()?, at: r.u64()? },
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
                Message::State(Snapshot { seq, time, location, shown, pos, rot, scale, vel, hips, joints, board_pos, board_rot, board_scale })
            }
            8 => Message::Score { round: r.u32()?, event: r.u8()?, score: r.i32()?, dnf: r.bool()? },
            9 => Message::Bye,
            10 => {
                let (event, round, at) = (r.u8()?, r.u32()?, r.u64()?);
                let mut seed = [0; 6];
                for x in &mut seed {
                    *x = r.u32()?;
                }
                let n = usize::from(r.u8()?);
                if n == 0 || n > MAX_RACERS {
                    return Err(WireError::Bad("seat count").into());
                }
                let seats = (0..n).map(|_| Ok(u128::from(r.u64()?) | u128::from(r.u64()?) << 64)).collect::<Result<_, WireError>>()?;
                Message::Race { event, round, at, spec: RaceSpec { seed, seats, input_delay: r.u8()?, max_rollback: r.u8()? } }
            }
            _ => return Err(WireError::Bad("message kind").into()),
        };
        if r.rest() != 0 {
            return Err(WireError::Bad("length").into());
        }
        Ok(m)
    }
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
        }
    }

    #[test]
    fn every_message_round_trips() {
        let msgs = [
            Message::Hello(Hello { data_hash: 0xDEAD_BEEF_0123, host: true, name: "Marcus".into(), rider: "zoe".into(), worn: Some(vec![3, -1, 40]), sim: 0x55 }),
            Message::Hello(Hello { name: "B".into(), rider: "mac".into(), ..Default::default() }),
            Message::Status { ready: true, location: 14, activity: Activity::Running { event: 8, round: 2 } },
            Message::Status { ready: false, location: 0, activity: Activity::FreeRide },
            Message::Pick { event: Some(8) },
            Message::Pick { event: None },
            Message::Start { event: 5, round: 1, at: 1_000_000 },
            Message::Ping { sent: 77 },
            Message::Pong { sent: 77, host: 99 },
            Message::Score { round: 3, event: 11, score: -20, dnf: true },
            Message::Bye,
            Message::Race { event: 0, round: 4, at: 9_000, spec: RaceSpec { seed: [1, 2, 3, 4, 5, 6], seats: vec![u128::MAX - 3, 17], input_delay: 2, max_rollback: 8 } },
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
        assert!(bytes.len() < 600, "{} bytes", bytes.len());
        let Ok(Message::State(back)) = Message::decode(&bytes) else { panic!() };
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
        assert_eq!(Message::decode(b"hello"), Err(DecodeError::NotOurs));
        let mut long = Message::Bye.encode();
        long.push(0);
        assert!(matches!(Message::decode(&long), Err(DecodeError::Wire(_))));
        let mut cut = Message::State(snapshot()).encode();
        cut.truncate(cut.len() - 3);
        assert_eq!(Message::decode(&cut), Err(DecodeError::Wire(WireError::Short)));
    }
}
