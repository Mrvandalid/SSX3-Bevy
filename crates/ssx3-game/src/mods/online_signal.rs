//! The online mod's signalling (`docs/online.md`, *The signalling server
//! lost*): a Matchbox [`Signaller`] that outlives its signalling server.
//!
//! Matchbox's own signaller ends with its WebSocket, and its socket's loop
//! ends with the signaller, dropping every peer's WebRTC link with it: a
//! signalling server gone mid-race ended the race on every machine though
//! the players' links needed nothing more of it. This one keeps the
//! socket's loop alive: the server lost, it tries again in the background
//! (1 s, then twice as long each time up to 30 s, jittered) while the
//! links already made go on; back, it only introduces players met afresh.
//!
//! **Who is who** ([`Ids`]). The server gives a connection a new peer id
//! each time, but the socket and the game know each player by the id it
//! first had: the lobby's host is chosen by the smallest id, a race's
//! seats are peers. So before the socket hears of a peer, the two
//! signallers tell each other their first ids (a candidate `ssx3-peer:<id>`
//! sent through the server, which no real candidate looks like), and the
//! socket only ever sees first ids: a peer already linked (a server back
//! after it was lost) is left alone, one new (or new to us) is met under
//! its first id, the same on every machine. A peer met before whose link
//! has since closed is met under its new id (Matchbox's loop can't take a
//! second handshake under a peer id it has had), as a player back is.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_tungstenite::WebSocketStream;
use async_tungstenite::async_std::{ConnectStream, connect_async};
use async_tungstenite::tungstenite::Message as Ws;
use bevy::log::{info, warn};
use futures_util::StreamExt;
use matchbox_socket::async_trait::async_trait;
use matchbox_socket::{PeerEvent, PeerId, PeerRequest, PeerSignal, SignalingError, Signaller, SignallerBuilder};

/// What a peer's first id is told by.
pub const MARK: &str = "ssx3-peer:";

/// The first wait before trying the server again, and the longest.
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_MOST: Duration = Duration::from_secs(30);

/// What the game and the signaller share: the peers linked (the game's,
/// from the socket's news), and the server's state (the panel's).
#[derive(Debug, Default)]
pub struct Shared {
    pub live: HashSet<PeerId>,
    /// The server lost: why, and the tries since.
    pub lost: Option<(String, u32)>,
}

pub type SharedRef = Arc<Mutex<Shared>>;

/// What [`Ids`] passes on: to the socket's loop, or to the server.
#[derive(Debug, PartialEq)]
pub enum Act {
    Up(PeerEvent),
    Down(PeerRequest),
}

/// Who is who ([module docs](self)): the server's ids to the first ids the
/// socket knows, and the meetings in hand. Plain state, tested as it is.
#[derive(Debug, Default)]
pub struct Ids {
    /// Our first id: the socket's.
    me: Option<PeerId>,
    /// The ids the socket has been given, ever.
    seen: HashSet<PeerId>,
    /// The server's ids of this connection: to the socket's, and back.
    alias: HashMap<PeerId, PeerId>,
    server: HashMap<PeerId, PeerId>,
    /// Told our first id; a new peer held until it tells its own.
    told: HashSet<PeerId>,
    pending: HashSet<PeerId>,
    /// A server id of a peer already linked (its first id): left alone.
    dup: HashMap<PeerId, PeerId>,
}

fn parse_id(s: &str) -> Option<PeerId> {
    serde_json::from_value(serde_json::Value::String(s.to_string())).ok()
}

impl Ids {
    /// Our id to `x`, once.
    fn tell(&mut self, x: PeerId) -> Option<Act> {
        let me = self.me?;
        self.told.insert(x).then(|| Act::Down(PeerRequest::Signal { receiver: x, data: PeerSignal::IceCandidate(format!("{MARK}{me}")) }))
    }

    /// A new connection to the server: its ids are new.
    pub fn reconnected(&mut self) {
        self.alias.clear();
        self.server.clear();
        self.told.clear();
        self.pending.clear();
        self.dup.clear();
    }

    /// What the server said; `live`: the peers the socket has links with.
    pub fn heard(&mut self, ev: PeerEvent, live: &HashSet<PeerId>) -> Vec<Act> {
        match ev {
            PeerEvent::IdAssigned(id) => match self.me {
                None => {
                    self.me = Some(id);
                    vec![Act::Up(PeerEvent::IdAssigned(id))]
                }
                // Our id stays the first.
                Some(_) => Vec::new(),
            },
            PeerEvent::NewPeer(x) => {
                self.pending.insert(x);
                self.tell(x).into_iter().collect()
            }
            PeerEvent::Signal { sender: x, data } => {
                if let PeerSignal::IceCandidate(s) = &data
                    && let Some(first) = s.strip_prefix(MARK)
                {
                    let Some(first) = parse_id(first) else { return Vec::new() };
                    let mut out: Vec<Act> = self.tell(x).into_iter().collect();
                    if self.alias.contains_key(&x) || self.dup.contains_key(&x) {
                        return out;
                    }
                    if live.contains(&first) {
                        self.dup.insert(x, first);
                        self.pending.remove(&x);
                        return out;
                    }
                    let alias = if self.seen.contains(&first) { x } else { first };
                    self.seen.insert(alias);
                    self.alias.insert(x, alias);
                    self.server.insert(alias, x);
                    if self.pending.remove(&x) {
                        out.push(Act::Up(PeerEvent::NewPeer(alias)));
                    }
                    return out;
                }
                match self.alias.get(&x) {
                    Some(&a) => vec![Act::Up(PeerEvent::Signal { sender: a, data })],
                    None => Vec::new(),
                }
            }
            PeerEvent::PeerLeft(x) => {
                self.pending.remove(&x);
                self.told.remove(&x);
                if let Some(a) = self.alias.remove(&x) {
                    self.server.remove(&a);
                    return vec![Act::Up(PeerEvent::PeerLeft(a))];
                }
                // A linked peer's server connection closed (its game
                // gone, most likely): the socket hears it at once.
                self.dup.remove(&x).map(|a| Act::Up(PeerEvent::PeerLeft(a))).into_iter().collect()
            }
        }
    }

    /// What the socket's loop asks to send: to the server's id of the peer.
    pub fn asked(&self, req: PeerRequest) -> Option<PeerRequest> {
        match req {
            PeerRequest::KeepAlive => Some(PeerRequest::KeepAlive),
            PeerRequest::Signal { receiver, data } => Some(PeerRequest::Signal { receiver: *self.server.get(&receiver)?, data }),
        }
    }
}

/// Makes [`Resilient`] signallers ([module docs](self)).
#[derive(Debug)]
pub struct Builder(pub SharedRef);

#[async_trait]
impl SignallerBuilder for Builder {
    /// The first connection: one try (the game tries again, `online.rs`'s
    /// `reconnect`).
    async fn new_signaller(&self, _attempts: Option<u16>, room_url: String) -> Result<Box<dyn Signaller>, SignalingError> {
        let (ws, _) = connect_async(&room_url).await.map_err(|e| SignalingError::NegotiationFailed(Box::new(SignalingError::from(e))))?;
        Ok(Box::new(Resilient { url: room_url, ws: Some(ws), ids: Ids::default(), up: VecDeque::new(), down: VecDeque::new(), retry_at: Instant::now(), wait: RETRY_FIRST, tries: 0, shared: self.0.clone() }))
    }
}

/// The signaller ([module docs](self)).
struct Resilient {
    url: String,
    ws: Option<WebSocketStream<ConnectStream>>,
    ids: Ids,
    /// For the socket's loop, and for the server.
    up: VecDeque<PeerEvent>,
    down: VecDeque<PeerRequest>,
    retry_at: Instant,
    wait: Duration,
    tries: u32,
    shared: SharedRef,
}

/// `d` up to half as long again, by the clock: players cut off together
/// come back apart.
fn jitter(d: Duration) -> Duration {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_nanos());
    d + d.mul_f64(f64::from(n % 1000) / 2000.0)
}

impl Resilient {
    fn lost(&mut self, why: String) {
        if self.ws.take().is_some() {
            warn!("online: the signalling server's connection was lost ({why}): the players' links go on; trying it again in the background");
            self.retry_at = Instant::now() + jitter(RETRY_FIRST);
            self.wait = RETRY_FIRST * 2;
            self.tries = 0;
            if let Ok(mut s) = self.shared.lock() {
                s.lost = Some((why, 0));
            }
        }
    }

    async fn reconnect(&mut self) {
        let now = Instant::now();
        if now < self.retry_at {
            futures_timer::Delay::new(self.retry_at - now).await;
        }
        self.tries += 1;
        match connect_async(&self.url).await {
            Ok((ws, _)) => {
                info!("online: the signalling server is back (try {}): new players can join again", self.tries);
                self.ws = Some(ws);
                self.ids.reconnected();
                self.down.clear();
                if let Ok(mut s) = self.shared.lock() {
                    s.lost = None;
                }
            }
            Err(e) => {
                self.retry_at = Instant::now() + jitter(self.wait);
                self.wait = (self.wait * 2).min(RETRY_MOST);
                if let Ok(mut s) = self.shared.lock() {
                    s.lost = Some((e.to_string(), self.tries));
                }
            }
        }
    }

    /// What is for the server, sent (dropped while it is lost: a meeting
    /// under way then is met again once it is back).
    async fn flush(&mut self) {
        while let Some(r) = self.down.pop_front() {
            let Some(ws) = self.ws.as_mut() else {
                self.down.clear();
                return;
            };
            let Ok(text) = serde_json::to_string(&r) else { continue };
            if let Err(e) = ws.send(Ws::Text(text.into())).await {
                self.lost(e.to_string());
            }
        }
    }
}

#[async_trait]
impl Signaller for Resilient {
    async fn send(&mut self, request: PeerRequest) -> Result<(), SignalingError> {
        if self.ws.is_some()
            && let Some(r) = self.ids.asked(request)
        {
            self.down.push_back(r);
        }
        self.flush().await;
        Ok(())
    }

    async fn next_message(&mut self) -> Result<PeerEvent, SignalingError> {
        loop {
            if let Some(e) = self.up.pop_front() {
                return Ok(e);
            }
            self.flush().await;
            let Some(ws) = self.ws.as_mut() else {
                self.reconnect().await;
                continue;
            };
            match ws.next().await {
                Some(Ok(Ws::Text(t))) => match serde_json::from_str::<PeerEvent>(&t) {
                    Ok(ev) => {
                        let live = self.shared.lock().map(|s| s.live.clone()).unwrap_or_default();
                        for a in self.ids.heard(ev, &live) {
                            match a {
                                Act::Up(e) => self.up.push_back(e),
                                Act::Down(r) => self.down.push_back(r),
                            }
                        }
                    }
                    Err(e) => warn!("online: a signalling message not understood: {e}"),
                },
                Some(Ok(Ws::Close(_))) | None => self.lost("the server closed the connection".into()),
                Some(Ok(_)) => {}
                Some(Err(e)) => self.lost(e.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> PeerId {
        parse_id(&format!("00000000-0000-0000-0000-0000000000{n:02x}")).unwrap()
    }

    /// A machine: its signaller, its server id now, what reached its
    /// socket, its links.
    type Machine = (Ids, Option<PeerId>, Vec<PeerEvent>, HashSet<PeerId>);

    /// A full-mesh signalling server between [`Ids`]: a peer joining is
    /// told its id, the others are told of it; signals go between them.
    struct Room {
        /// Each machine: its signaller, its server id now, what reached its
        /// socket, its links.
        machines: Vec<Machine>,
        next: u8,
    }

    impl Room {
        fn new(n: usize) -> Room {
            Room { machines: (0..n).map(|_| (Ids::default(), None, Vec::new(), HashSet::new())).collect(), next: 1 }
        }

        fn deliver(&mut self, to: usize, ev: PeerEvent) {
            let (ids, _, _, live) = &mut self.machines[to];
            let live = live.clone();
            let acts = ids.heard(ev, &live);
            for a in acts {
                match a {
                    Act::Up(e) => self.machines[to].2.push(e),
                    Act::Down(PeerRequest::Signal { receiver, data }) => {
                        let sender = self.machines[to].1.unwrap();
                        let r = self.machines.iter().position(|m| m.1 == Some(receiver)).unwrap();
                        self.deliver(r, PeerEvent::Signal { sender, data });
                    }
                    Act::Down(PeerRequest::KeepAlive) => {}
                }
            }
        }

        /// Machine `k` (re)connects to the server.
        fn connect(&mut self, k: usize) {
            let x = id(self.next);
            self.next += 1;
            self.machines[k].0.reconnected();
            self.machines[k].1 = Some(x);
            self.deliver(k, PeerEvent::IdAssigned(x));
            let others: Vec<usize> = (0..self.machines.len()).filter(|&o| o != k && self.machines[o].1.is_some()).collect();
            for o in others {
                self.deliver(o, PeerEvent::NewPeer(x));
            }
        }

        /// The socket's loops: an offer from the side told of a new peer,
        /// answered; both linked.
        fn handshake(&mut self) {
            for k in 0..self.machines.len() {
                let news: Vec<PeerId> = self.machines[k].2.iter().filter_map(|e| if let PeerEvent::NewPeer(p) = e { Some(*p) } else { None }).collect();
                for p in news {
                    if self.machines[k].3.contains(&p) {
                        continue;
                    }
                    let req = self.machines[k].0.asked(PeerRequest::Signal { receiver: p, data: PeerSignal::Offer("o".into()) }).expect("the offer goes to the peer's server id");
                    let PeerRequest::Signal { receiver, data } = req else { unreachable!() };
                    let sender = self.machines[k].1.unwrap();
                    let r = self.machines.iter().position(|m| m.1 == Some(receiver)).unwrap();
                    self.deliver(r, PeerEvent::Signal { sender, data });
                    let me = match self.machines[k].2.first() {
                        Some(PeerEvent::IdAssigned(me)) => *me,
                        _ => unreachable!(),
                    };
                    assert!(self.machines[r].2.contains(&PeerEvent::Signal { sender: me, data: PeerSignal::Offer("o".into()) }), "the offer reaches the other side under our first id");
                    self.machines[k].3.insert(p);
                    self.machines[r].3.insert(me);
                }
            }
        }

        fn first(&self, k: usize) -> PeerId {
            match self.machines[k].2.first() {
                Some(PeerEvent::IdAssigned(me)) => *me,
                _ => panic!("no id"),
            }
        }
    }

    #[test]
    fn players_meet_under_their_first_ids_through_a_server_lost_and_back() {
        let mut room = Room::new(3);
        room.connect(0);
        room.connect(1);
        room.handshake();
        let (a, b) = (room.first(0), room.first(1));
        assert_eq!(room.machines[0].3, HashSet::from([b]));
        assert_eq!(room.machines[1].3, HashSet::from([a]));
        // The server lost and back: both connect again under new ids. The
        // socket hears nothing (no new id, no second meeting).
        let heard: Vec<usize> = room.machines.iter().map(|m| m.2.len()).collect();
        room.connect(1);
        room.connect(0);
        room.handshake();
        assert_eq!(room.machines.iter().map(|m| m.2.len()).collect::<Vec<_>>(), heard);
        // A newcomer meets both under their first ids, and they it.
        room.connect(2);
        room.handshake();
        let c = room.first(2);
        assert_eq!(room.machines[2].3, HashSet::from([a, b]));
        assert!(room.machines[0].3.contains(&c) && room.machines[1].3.contains(&c));
        // A linked peer's server connection closing tells the socket (under
        // the first id).
        let bx = room.machines[1].1.unwrap();
        room.deliver(0, PeerEvent::PeerLeft(bx));
        assert_eq!(room.machines[0].2.last(), Some(&PeerEvent::PeerLeft(b)));
    }

    #[test]
    fn a_peer_whose_link_closed_is_met_again_under_its_new_id() {
        let mut room = Room::new(2);
        room.connect(0);
        room.connect(1);
        room.handshake();
        let b = room.first(1);
        // The link closes (the network), the server is lost and back.
        room.machines[0].3.clear();
        room.machines[1].3.clear();
        room.connect(0);
        room.connect(1);
        let bx = room.machines[1].1.unwrap();
        assert!(room.machines[0].2.contains(&PeerEvent::NewPeer(bx)), "met again, under its new id");
        assert_ne!(bx, b);
    }
}
