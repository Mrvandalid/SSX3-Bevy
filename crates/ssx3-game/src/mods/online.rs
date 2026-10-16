//! The `online` mod's game side (`docs/online.md`; the protocol is
//! `ssx3_online`, the options `ssx3_mods::online`): a Matchbox WebRTC
//! socket to the room's other players, the lobby fed from it, our rider's
//! look sent ~25 times a second, the others' riders drawn as ghosts (their
//! own models, a name tag over each; no physics, nothing of the local
//! race touched), the lobby's panel, and the host's score events: each
//! player's race switched to the event, its start screen's Continue held
//! to the shared moment ([`StartGate`], read by `crate::ui::hud`'s tick),
//! the score sent as the run ends, the shared results shown, then back to
//! the free ride. The host's races are raced together, every rider on
//! every machine, kept together with rollback (`crate::mods::online_race`).
//!
//! With the mod off nothing here runs: [`OnlinePlugin`]'s systems ask for
//! the [`Online`] resource, made only with the mod on and a room given, and
//! the two seams elsewhere ([`StartGate`] in the HUD's tick,
//! `crate::render::rider_light::LitAs` in the riders' lighting) see no
//! resource and no entity.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use matchbox_socket::{PeerId, PeerState, RtcIceServerConfig, WebRtcSocket};
use ssx3_mods::online::Config;
use ssx3_online::lobby::{Host, Lobby, Out, PeerKey, To};
use ssx3_online::msg::{Activity, Hello, Message, Snapshot};

use crate::Args;
use crate::render::gs::RiderMaterial;
use crate::render::rider_light::LitAs;
use crate::rider::{Rider, RiderMaterials};

/// How often our rider's look is sent (ms): 25 Hz.
const SEND_EVERY: f64 = 40.0;
/// How long the shared results stay up once complete (ms), before the
/// free ride again.
const RESULTS_SHOW: f64 = 12_000.0;
/// The reliable channel (the lobby) and the unreliable one (the riders);
/// a race's is the third (`crate::mods::online_race::RACE_CHANNEL`).
const RELIABLE: usize = 0;
const UNRELIABLE: usize = 1;
/// How long a failed race's message stays before the free ride (ms).
const FAILED_SHOW: f64 = 6_000.0;

pub struct OnlinePlugin;

impl Plugin for OnlinePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, connect)
            .add_plugins(super::online_race::OnlineRacePlugin)
            .add_systems(Update, (net, keys, flow, panel).chain().run_if(resource_exists::<Online>))
            .add_systems(
                Update,
                (capture, ghosts, tags, shots)
                    .chain()
                    .after(crate::ride::RideFrame)
                    .after(net)
                    .in_set(crate::mode::RaceSystems)
                    .run_if(resource_exists::<Online>),
            );
    }
}

/// The start screen's Continue held for the shared start: while `hold`,
/// the screen before the race (the flow's state 2) takes no Continue; with
/// `go` it is pressed, as `--auto` presses it. Read by
/// `crate::ui::hud::tick`; absent with the mod off.
///
/// In a race together (`race`, `crate::mods::online_race`) the flow takes
/// no button of this machine's (every machine steps the same flow): the
/// screen before the race's Continue pressed as it comes up, nothing else;
/// `slot` is this machine's player's, whose run its career records.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct StartGate {
    pub hold: bool,
    pub go: bool,
    pub race: bool,
    pub slot: usize,
}

impl StartGate {
    /// The tick's UI buttons (`pressed`: start, next, back, option) in
    /// the flow's `state`.
    pub fn apply(&self, state: u8, pressed: &mut [bool; 4]) {
        if self.race {
            *pressed = [false, state == 2, false, false];
            return;
        }
        if state != 2 {
            return;
        }
        if self.hold {
            (pressed[0], pressed[1]) = (false, false);
        } else if self.go {
            pressed[1] = true;
        }
    }

    /// [`StartGate::apply`] for the pause's read (the directions held
    /// too): a race together takes none.
    pub fn race_buttons(&self, state: u8, pressed: &mut [bool; 4], held: &mut [bool; 4]) {
        if self.race {
            *held = [false; 4];
            self.apply(state, pressed);
        }
    }
}

/// A remote rider drawn: its model's root, its board, its name tag.
struct Ghost {
    root: Entity,
    board: Entity,
    tag: Entity,
    rider: String,
}

/// The online session ([module docs](self)).
#[derive(Resource)]
pub struct Online {
    config: Config,
    socket: Arc<Mutex<WebRtcSocket>>,
    /// The socket's loop ended: why.
    failed: Arc<Mutex<Option<String>>>,
    ids: HashMap<PeerKey, PeerId>,
    pub lobby: Lobby,
    epoch: Instant,
    /// The free ride to come back to (the race set up as the session began).
    free_ride: Option<crate::mode::RaceSetup>,
    /// The round whose event this player switched to, and the race count
    /// past which that race is the event's.
    in_round: Option<(u32, u32)>,
    /// When the round's results were complete.
    results_at: Option<f64>,
    seq: u32,
    last_sent: f64,
    last_root: Option<(Vec3, f64)>,
    /// The ghosts drawn, by peer, and the race they were made in.
    ghosts: HashMap<PeerKey, Ghost>,
    ghosts_epoch: u32,
    /// Ghosts whose model wouldn't load (not tried again).
    failed_riders: Vec<String>,
    /// The last thing a key or the script asked that couldn't be done.
    said: Option<(f64, String)>,
    /// `SSX3_ONLINE_KEYS`: (seconds, action), in order.
    script: Vec<(f64, String)>,
    /// `SSX3_ONLINE_SHOTS`: a prefix for the evidence pictures, those taken.
    shots: Option<String>,
    taken: Vec<&'static str>,
    /// Since when a ghost's name tag has been on screen.
    tag_since: Option<f64>,
    /// The nearest ghost on screen (m from the camera).
    tag_near: f32,
    exit_at: Option<f64>,
}

impl Online {
    pub(crate) fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.0
    }

    fn send(&mut self, outs: Vec<Out>) {
        let Ok(mut socket) = self.socket.lock() else { return };
        for o in outs {
            let channel = if o.reliable { RELIABLE } else { UNRELIABLE };
            let bytes: Box<[u8]> = o.msg.encode().into_boxed_slice();
            let to: Vec<PeerId> = match o.to {
                To::Peer(k) => self.ids.get(&k).copied().into_iter().collect(),
                To::All => self.lobby.accepted().filter_map(|(k, _)| self.ids.get(&k).copied()).collect(),
            };
            let Ok(ch) = socket.get_channel_mut(channel) else { continue };
            for peer in to {
                let _ = ch.try_send(bytes.clone(), peer);
            }
        }
    }

    pub(crate) fn say(&mut self, s: impl Into<String>) {
        let s = s.into();
        info!("online: {s}");
        let now = self.now();
        self.said = Some((now, s));
    }
}

fn key_of(id: PeerId) -> PeerKey {
    id.0.as_u128()
}

/// The lobby's name for us: the option's, else the save's profile's, else
/// the slot's ("Player").
fn our_name(config: &Config, career: &crate::save::Career) -> String {
    if !config.name.is_empty() {
        return config.name.clone();
    }
    career.card.profile.as_ref().map(|p| p.name.trim().to_string()).filter(|n| !n.is_empty()).or_else(|| career.slot_name.clone()).unwrap_or_else(|| "Player".into())
}

/// With the mod on and a room given: the socket to the room, its loop on a
/// thread of its own, and the lobby.
fn connect(mut commands: Commands, args: Res<Args>, career: Res<crate::save::Career>) {
    if !super::on(&args, super::Mod::Online) {
        return;
    }
    let config = Config::of(&args.mod_options);
    let Some(url) = config.room_url() else {
        warn!("online: the mod is on but no room is given (--online <room>, or the mod's room option): not online");
        return;
    };
    let ice = RtcIceServerConfig { urls: if config.stun.is_empty() { Vec::new() } else { vec![config.stun.clone()] }, ..Default::default() };
    let (socket, run) = WebRtcSocket::builder(url.clone()).ice_server(ice).add_reliable_channel().add_unreliable_channel().add_unreliable_channel().build();
    let failed = Arc::new(Mutex::new(None));
    let failed_in = failed.clone();
    let spawned = std::thread::Builder::new().name("online".into()).spawn(move || {
        if let Err(e) = bevy::tasks::block_on(run)
            && let Ok(mut f) = failed_in.lock()
        {
            *f = Some(e.to_string());
        }
    });
    if let Err(e) = spawned {
        error!("online: the socket's thread: {e}");
        return;
    }
    let extracted = crate::audio::extracted(&args);
    let data_hash = ssx3_online::data_hash(extracted, &ssx3_online::KEY_FILES);
    let rider = args.rider.clone().unwrap_or_else(|| "zoe".into());
    let worn = career.worn(crate::rider::base_of(&rider));
    let hello = Hello { data_hash, host: config.host, name: our_name(&config, &career), rider, worn, sim: sim_hash(&args) };
    info!("online: joining {url} as {:?}{} (data {data_hash:016x})", hello.name, if hello.host { ", hosting" } else { "" });
    let script = std::env::var("SSX3_ONLINE_KEYS").map(|s| parse_script(&s)).unwrap_or_default();
    let shots = std::env::var("SSX3_ONLINE_SHOTS").ok().filter(|s| !s.is_empty());
    commands.insert_resource(StartGate::default());
    commands.insert_resource(Online {
        config,
        socket: Arc::new(Mutex::new(socket)),
        failed,
        ids: HashMap::new(),
        lobby: Lobby::new(hello),
        epoch: Instant::now(),
        free_ride: None,
        in_round: None,
        results_at: None,
        seq: 0,
        last_sent: f64::NEG_INFINITY,
        last_root: None,
        ghosts: HashMap::new(),
        ghosts_epoch: 0,
        failed_riders: Vec::new(),
        said: None,
        script,
        shots,
        taken: Vec::new(),
        tag_since: None,
        tag_near: f32::INFINITY,
        exit_at: None,
    });
}

/// What changes a tick besides the game's data: the gameplay mods on (but
/// this one) and their options. Players racing together must share it.
fn sim_hash(args: &Args) -> u64 {
    let mut h = ssx3_race::checksum::Fnv::default();
    for m in args.mods.gameplay().filter(|&m| m != super::Mod::Online) {
        h.debug(&m.name());
        for o in m.options() {
            h.debug(&o.key);
            h.f32(args.mod_options.get(m, o.key));
            h.debug(&args.mod_options.text(m, o.key));
        }
    }
    h.0
}

/// `SSX3_ONLINE_KEYS` (a tool's, as `SSX3_UI_KEYS` is): `seconds:action`,
/// comma-separated; the actions `ready`, `unready`, `pick=<code>` (an
/// event's code, `ABA1`), `start` (tried each second till it goes).
fn parse_script(s: &str) -> Vec<(f64, String)> {
    let mut v: Vec<(f64, String)> = s.split(',').filter_map(|item| item.trim().split_once(':')).filter_map(|(t, a)| Some((t.trim().parse().ok()?, a.trim().to_string()))).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

/// The socket: peers met and gone, packets in, the lobby's clock, and what
/// it has to send.
fn net(mut online: ResMut<Online>, together: Option<Res<super::online_race::OnlineRace>>) {
    let online = &mut *online;
    let now = online.now();
    let mut outs = Vec::new();
    let mut got = Vec::new();
    {
        let Ok(mut socket) = online.socket.lock() else { return };
        if online.lobby.key.is_none()
            && let Some(id) = socket.id()
        {
            online.lobby.key = Some(key_of(id));
            info!("online: connected to the room as peer {id}");
        }
        if let Ok(changes) = socket.try_update_peers() {
            for (id, state) in changes {
                let k = key_of(id);
                match state {
                    PeerState::Connected => {
                        online.ids.insert(k, id);
                        info!("online: peer {id} connected");
                        outs.extend(online.lobby.joined(k, now));
                    }
                    PeerState::Disconnected => {
                        online.ids.remove(&k);
                        info!("online: peer {id} disconnected");
                        online.lobby.left(k, now);
                    }
                }
            }
        }
        for channel in [RELIABLE, UNRELIABLE] {
            if let Ok(ch) = socket.get_channel_mut(channel) {
                got.extend(ch.receive());
            }
        }
        // A race's packets outside its session: dropped (GGRS sends its
        // own again until answered).
        if together.is_none_or(|r| r.outcome != super::online_race::Outcome::Racing)
            && let Ok(ch) = socket.get_channel_mut(super::online_race::RACE_CHANNEL)
        {
            ch.receive();
        }
    }
    for (id, packet) in got {
        let k = key_of(id);
        let first = online.lobby.peers.get(&k).is_none_or(|p| p.hello.is_none() && p.refused.is_none());
        outs.extend(online.lobby.receive(k, &packet, now));
        if first && let Some(p) = online.lobby.peers.get(&k) {
            match (&p.hello, &p.refused) {
                (_, Some(why)) => warn!("online: {why}"),
                (Some(h), None) => info!("online: {} ({}) is here{}", h.name, h.rider, if h.host { ", hosting" } else { "" }),
                _ => {}
            }
        }
    }
    outs.extend(online.lobby.tick(now));
    online.send(outs);
}

/// The lobby's keys (5 ready, 6 the host's next event, / the host's start; the
/// digits 7–0 are the replay camera's and the HUD's)
/// and `SSX3_ONLINE_KEYS`'s script.
fn keys(mut online: ResMut<Online>, keys: Res<ButtonInput<KeyCode>>) {
    let now = online.now();
    let mut asked = Vec::new();
    if keys.just_pressed(KeyCode::Digit5) {
        asked.push(if online.lobby.ready { "unready".to_string() } else { "ready".to_string() });
    }
    if keys.just_pressed(KeyCode::Digit6) {
        let next = next_event(online.lobby.pick);
        asked.push(format!("pick={}", ssx3_hud::eventselect::EVENTS[usize::from(next)].1));
    }
    if keys.just_pressed(KeyCode::Slash) {
        asked.push("start".into());
    }
    // The script's due actions; a start that can't go yet stays, tried
    // again a second on.
    while online.script.first().is_some_and(|(t, _)| *t * 1000.0 <= now) {
        let (t, a) = online.script.remove(0);
        if a == "start" && !online.lobby.hosting() {
            // Not the host (yet: the hello may not be in): later.
            online.script.insert(0, (t + 1.0, a));
            break;
        }
        asked.push(a);
    }
    for a in asked {
        let result: Result<Vec<Out>, String> = match a.as_str() {
            "ready" => Ok(online.lobby.set_ready(true, now)),
            "unready" => Ok(online.lobby.set_ready(false, now)),
            "start" if online.lobby.pick.is_some_and(ssx3_online::lobby::race_event) => {
                // A race's set-up: its random numbers, the session's settings.
                let seed = ssx3_rider::rand::Rand::seeded(rand::random_seed()).x;
                let (delay, rollback) = (online.config.input_delay, online.config.rollback);
                online.lobby.start_race(now, seed, delay, rollback)
            }
            "start" => online.lobby.start(now).inspect_err(|_| {
                // Retried by the script while it is still due.
            }),
            pick if pick.starts_with("pick=") => {
                let code = &pick[5..];
                match ssx3_hud::eventselect::EVENTS.iter().position(|e| e.1.eq_ignore_ascii_case(code)) {
                    Some(k) => online.lobby.pick(Some(k as u8)),
                    None => Err(format!("no event {code}")),
                }
            }
            other => Err(format!("unknown action {other:?}")),
        };
        match result {
            Ok(outs) => {
                if a == "start" {
                    let event = online.lobby.round.as_ref().map_or(0, |r| r.event);
                    online.say(format!("starting {} for everyone", event_name(event)));
                }
                online.send(outs);
            }
            Err(e) => {
                if a == "start" && std::env::var_os("SSX3_ONLINE_KEYS").is_some() && online.script.iter().all(|(_, x)| x != "start") {
                    online.script.insert(0, (now / 1000.0 + 1.0, "start".into()));
                }
                online.say(e);
            }
        }
    }
}

/// The round after `pick`: the races (events 0–4), then the score events
/// (slope style, big air, half pipe: 5–13), wrapping; the first without
/// one.
fn next_event(pick: Option<u8>) -> u8 {
    match pick {
        Some(e) if e < 13 => e + 1,
        _ => 0,
    }
}

/// A seed for a race's random numbers (the host's): from the clock.
mod rand {
    pub fn random_seed() -> u32 {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        (t ^ t >> 32 ^ t >> 64) as u32 | 1
    }
}

/// An event's name and kind, as the panel shows it.
fn event_name(event: u8) -> String {
    let (name, code, _) = ssx3_hud::eventselect::EVENTS.get(usize::from(event)).copied().unwrap_or(("?", "?", 0));
    let kind = match code.get(1..3) {
        Some("SS") => "slope style",
        Some("BA") => "big air",
        Some("HP") => "half pipe",
        Some("RA") => "race",
        _ => "event",
    };
    format!("{name} ({kind})")
}

/// The race set up for `event` as Quick Play's (the player's rider, one
/// human), on the event's course.
fn event_setup(args: &Args, event: u8) -> crate::mode::RaceSetup {
    let mut a = args.clone();
    (a.event, a.event_type, a.ride, a.circuit, a.players) = (Some(event), None, None, false, 1);
    crate::mode::RaceSetup::from_args(&a)
}

/// A race together's set-up, the same on every machine: Quick Play's race
/// for the host's rider (slot 0, whose character its seating draws by),
/// no rules, the host's random numbers.
fn race_setup(args: &Args, event: u8, spec: &ssx3_online::msg::RaceSpec, host_rider: &str) -> crate::mode::RaceSetup {
    let mut a = args.clone();
    (a.event, a.event_type, a.ride, a.circuit, a.players) = (Some(event), None, None, false, 1);
    a.rider = Some(host_rider.to_string());
    a.rules = ssx3_rider::rules::Rules::default();
    let mut setup = crate::mode::RaceSetup::from_args(&a);
    setup.rand = Some(ssx3_rider::rand::Rand { x: spec.seed });
    setup
}

/// A race round's seats, from the lobby: each slot's player (its name,
/// rider and outfit), ours, and each slot's peer (none: ours). None if a
/// seated player isn't here.
fn race_seats(online: &Online, spec: &ssx3_online::msg::RaceSpec) -> Option<(super::online_race::Seats, Vec<Option<PeerId>>)> {
    let me = online.lobby.key?;
    let mut riders = Vec::new();
    let mut peers = Vec::new();
    let mut mine = None;
    for (k, &key) in spec.seats.iter().enumerate() {
        let hello = if key == me {
            mine = Some(k);
            peers.push(None);
            online.lobby.me.hello.clone()
        } else {
            peers.push(Some(*online.ids.get(&key)?));
            online.lobby.peers.get(&key)?.hello.clone()?
        };
        let rider = rider_name(&hello.rider).unwrap_or("zoe").to_string();
        riders.push(super::online_race::Seat { name: hello.name, rider, worn: hello.worn });
    }
    Some((super::online_race::Seats { riders, me: mine? }, peers))
}

/// The rounds: the race switched to the host's event as one starts, the
/// start screen held to the shared moment, the score sent as the run ends,
/// the free ride again once the results have been up a while.
#[allow(clippy::too_many_arguments)]
fn flow(
    mut commands: Commands,
    mut online: ResMut<Online>,
    args: Res<Args>,
    ride: Option<Res<crate::ride::Ride>>,
    hud: Option<Res<crate::ui::hud::GameHud>>,
    setup: Option<Res<crate::mode::RaceSetup>>,
    state: Res<State<crate::mode::AppState>>,
    epoch: Res<crate::mode::RaceEpoch>,
    mut gate: ResMut<StartGate>,
    leaving: Option<Res<crate::mode::RaceLeave>>,
    online_race: Option<Res<super::online_race::OnlineRace>>,
) {
    let online = &mut *online;
    let now = online.now();
    let racing = *state.get() == crate::mode::AppState::Race && ride.is_some();
    let mut outs = Vec::new();
    if let Some(ride) = ride.as_deref().filter(|_| racing) {
        outs.extend(online.lobby.set_location(ride.location, now));
        // The free ride to come back to: the race as the session found it.
        if online.free_ride.is_none() && online.in_round.is_none() {
            online.free_ride = setup.as_deref().cloned();
        }
    }
    // A round begun: our race switched to its event.
    let round = online.lobby.round.clone();
    if let Some(r) = &round
        && online.in_round.is_none_or(|(n, _)| n != r.number)
        && racing
        && leaving.is_none()
        && !online.lobby.round_over(now)
    {
        info!("online: round {} - {} starts in {:.1} s; loading it", r.number, event_name(r.event), (r.at - now) / 1000.0);
        match &r.race {
            // A race together: every machine sets up the same race.
            Some(spec) => match race_seats(online, spec) {
                Some((seats, peers)) => {
                    info!("online: racing in slot {} of {}: {}", seats.me, seats.riders.len(), seats.riders.iter().map(|s| format!("{} ({})", s.name, s.rider)).collect::<Vec<_>>().join(", "));
                    let setup = race_setup(&args, r.event, spec, &seats.riders[0].rider);
                    *gate = StartGate { hold: false, go: true, race: true, slot: seats.me };
                    let race = super::online_race::OnlineRace::new(r.number, r.event, spec.clone(), seats, r.at, now, online.socket.clone(), peers);
                    super::online_race::enter(&mut commands, race, setup);
                }
                None => {
                    online.say("a seated player isn't here: the race can't be raced together");
                    online.lobby.end_round();
                    online.send(outs);
                    return;
                }
            },
            None => {
                commands.insert_resource(event_setup(&args, r.event));
                crate::mode::RaceLeave::ask(&mut commands, crate::ui::loadscreen::Loading::to_race);
                *gate = StartGate { hold: true, go: false, ..default() };
            }
        }
        online.in_round = Some((r.number, epoch.0));
        outs.extend(online.lobby.set_activity(Activity::Loading { event: r.event, round: r.number }, now));
    }
    // In the round's race: the start held to the shared moment, then the
    // run, then its score.
    if let (Some(r), Some((n, switched_at))) = (&round, online.in_round)
        && n == r.number
    {
        let in_event = racing && epoch.0 > switched_at;
        if in_event && let Some(race) = online_race.as_deref() {
            // A race together: the session holds the ticks until the shared
            // start; the score is our finish time (ticks, less is better).
            if hud.as_ref().is_some_and(|h| h.flow.state > 2) && matches!(online.lobby.activity, Activity::Loading { .. }) {
                outs.extend(online.lobby.set_activity(Activity::Running { event: r.event, round: r.number }, now));
            }
            let me = race.seats.me;
            match &race.outcome {
                super::online_race::Outcome::Finished(results) if matches!(online.lobby.activity, Activity::Running { .. }) => {
                    let mine = results.iter().find(|x| x.0 == me);
                    let ticks = mine.map_or(i32::MAX, |x| (x.1 * 60.0).round() as i32);
                    let dnf = mine.is_none_or(|x| x.2);
                    if let Some(path) = std::env::var_os("SSX3_ONLINE_RESULTS") {
                        let lines: Vec<String> = results.iter().enumerate().map(|(place, &(k, t, projected))| format!("{} {k} {t:.4} {}", place + 1, if projected { "projected" } else { "finished" })).collect();
                        let stats = race.stats().map_or(String::new(), |s| s.to_string());
                        let _ = std::fs::write(path, format!("round {} event {} slot {me}\n{}\n# {stats}\n", r.number, r.event, lines.join("\n")));
                    }
                    outs.extend(online.lobby.submit(-ticks, dnf, now));
                    outs.extend(online.lobby.set_activity(Activity::Done { event: r.event, round: r.number }, now));
                }
                super::online_race::Outcome::Failed(why) if !matches!(online.lobby.activity, Activity::Done { .. }) => {
                    online.say(why.clone());
                    outs.extend(online.lobby.submit(i32::MIN + 1, true, now));
                    outs.extend(online.lobby.set_activity(Activity::Done { event: r.event, round: r.number }, now));
                }
                _ => {}
            }
        } else if in_event {
            let go = now >= r.at;
            *gate = StartGate { hold: !go, go, ..default() };
            if go && hud.as_ref().is_some_and(|h| h.flow.state > 2) && matches!(online.lobby.activity, Activity::Loading { .. }) {
                info!("online: round {} under way ({:+.0} ms from the shared start)", r.number, now - r.at);
                outs.extend(online.lobby.set_activity(Activity::Running { event: r.event, round: r.number }, now));
            }
            if let Some(ride) = ride.as_deref()
                && matches!(online.lobby.activity, Activity::Running { .. })
                && let Some(you) = ride.race.racers.first()
                && (you.finished.is_some() || you.dnf || ride.race.results().is_some())
            {
                let score = ride.trick.as_ref().and_then(|t| t.event.results.first().copied()).filter(|&s| s != 0).unwrap_or(you.tricks.score);
                info!("online: our run is over: {score} points{}", if you.dnf { " (DNF)" } else { "" });
                outs.extend(online.lobby.submit(score, you.dnf, now));
                outs.extend(online.lobby.set_activity(Activity::Done { event: r.event, round: r.number }, now));
            }
        }
        // A race that failed: everyone back soon, whatever the others.
        let failed = online_race.as_deref().is_some_and(|x| matches!(x.outcome, super::online_race::Outcome::Failed(_)));
        if failed && online.results_at.is_none() {
            online.results_at = Some(now - RESULTS_SHOW + FAILED_SHOW);
        }
        if online.lobby.round_over(now) || failed {
            let at = *online.results_at.get_or_insert_with(|| {
                let rows: Vec<String> = online.lobby.results().iter().map(|r| format!("{} {}", r.name, r.score.map_or("-".into(), |(s, dnf)| format!("{s}{}", if dnf { " DNF" } else { "" })))).collect();
                info!("online: round {} results: {}", r.number, rows.join(", "));
                now
            });
            if now - at >= RESULTS_SHOW && racing && leaving.is_none() {
                if let Some(free) = online.free_ride.clone() {
                    info!("online: back to the free ride");
                    commands.insert_resource(free);
                    crate::mode::RaceLeave::ask(&mut commands, crate::ui::loadscreen::Loading::to_race);
                }
                online.lobby.end_round();
                (online.in_round, online.results_at) = (None, None);
                *gate = StartGate::default();
                super::online_race::leave(&mut commands);
                outs.extend(online.lobby.set_activity(Activity::FreeRide, now));
            }
        }
    }
    online.send(outs);
}

/// Our rider's look, ~25 times a second, to every accepted peer: the
/// model's root, its joints and its board as drawn this frame.
fn capture(
    mut online: ResMut<Online>,
    ride: Option<Res<crate::ride::Ride>>,
    riders: Query<(&crate::ride::RacerIndex, &Rider, &Transform)>,
    boards: Query<(&crate::ride::BoardVisual, &Transform)>,
    joints: Query<&Transform>,
    together: Option<Res<super::online_race::OnlineRace>>,
) {
    let Some(ride) = ride else { return };
    // Racing together, the others see our rider in their own race.
    if together.is_some() {
        return;
    }
    let now = online.now();
    if now - online.last_sent < SEND_EVERY {
        return;
    }
    let Some((_, rider, root)) = riders.iter().find(|(k, _, _)| k.0 == 0) else { return };
    let Some((_, board)) = boards.iter().find(|(k, _)| k.0 == 0) else { return };
    let vel = match online.last_root {
        Some((at, t)) if now > t => (root.translation - at) / ((now - t) / 1000.0) as f32,
        _ => Vec3::ZERO,
    };
    online.last_root = Some((root.translation, now));
    let local = Transform::from_matrix(root.to_matrix().inverse() * board.to_matrix());
    let hips = rider.joints.first().and_then(|&j| joints.get(j).ok()).map_or(Vec3::ZERO, |t| t.translation);
    online.seq = online.seq.wrapping_add(1);
    let s = Snapshot {
        seq: online.seq,
        time: now as u32,
        location: ride.location,
        // Not while a cinematic acts our rider (the others' cameras aren't
        // in it).
        shown: ride.cine.acting.first().is_none_or(Option::is_none),
        pos: root.translation,
        rot: root.rotation,
        scale: root.scale.x,
        vel,
        hips,
        joints: rider.joints.iter().map(|&j| joints.get(j).map_or(Quat::IDENTITY, |t| t.rotation)).collect(),
        board_pos: local.translation,
        board_rot: local.rotation,
        board_scale: local.scale.x,
    };
    online.last_sent = now;
    online.send(vec![Out { to: To::All, msg: Message::State(s), reliable: false }]);
}

/// A name the network gave as a rider's file-name prefix, if it may be one
/// (letters, digits, `_` and an override's `@`).
fn rider_name(s: &str) -> Option<&str> {
    (!s.is_empty() && s.len() <= 24 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '@')).then_some(s)
}

/// The ghosts: made as a peer's rider is first seen in our location, posed
/// from its interpolated look each frame, hidden when stale or elsewhere.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn ghosts(
    mut commands: Commands,
    mut online: ResMut<Online>,
    args: Res<Args>,
    ride: Option<Res<crate::ride::Ride>>,
    movie: Option<Res<crate::nis::NisMovie>>,
    epoch: Res<crate::mode::RaceEpoch>,
    (mut meshes, mut materials, mut images, mut bindposes): (ResMut<Assets<Mesh>>, ResMut<Assets<RiderMaterial>>, ResMut<Assets<Image>>, ResMut<Assets<SkinnedMeshInverseBindposes>>),
    riders: Query<&Rider>,
    mut transforms: Query<&mut Transform>,
    mut visibility: Query<&mut Visibility>,
    together: Option<Res<super::online_race::OnlineRace>>,
) {
    let online = &mut *online;
    // A new race took the old one's entities down with it.
    if online.ghosts_epoch != epoch.0 {
        online.ghosts.clear();
        online.ghosts_epoch = epoch.0;
    }
    let now = online.now();
    // A cinematic (the game's own shot: a movie, a scripted camera, or our
    // rider acting) shows no ghosts.
    let cinematic = movie.is_some_and(|m| m.playing()) || ride.as_deref().is_some_and(|r| r.camera.as_ref().is_some_and(|c| c.scripted()) || r.cine.acting.first().is_some_and(Option::is_some));
    let seen = if cinematic || together.is_some() { Vec::new() } else { online.lobby.ghosts(now) };
    let extracted = crate::audio::extracted(&args);
    for (key, s) in &seen {
        let Some(peer) = online.lobby.peers.get(key) else { continue };
        let Some(hello) = peer.hello.clone() else { continue };
        let Some(rider) = rider_name(&hello.rider).map(str::to_string) else { continue };
        if online.ghosts.get(key).is_some_and(|g| g.rider != rider)
            && let Some(g) = online.ghosts.remove(key)
        {
            for e in [g.root, g.board, g.tag] {
                commands.entity(e).despawn();
            }
        }
        if !online.ghosts.contains_key(key) {
            if online.failed_riders.contains(&rider) {
                continue;
            }
            let worn = hello.worn.as_deref();
            let made = crate::rider::spawn_model(&mut commands, &mut meshes, &mut materials, &mut images, &mut bindposes, extracted, &rider, worn, s.pos, Vec3::NEG_Z, false);
            let root = match made {
                Ok((root, _)) => root,
                Err(e) => {
                    warn!("online: {}'s rider {rider}: {e}", hello.name);
                    online.failed_riders.push(rider);
                    continue;
                }
            };
            commands.entity(root).insert(LitAs(0));
            let board = spawn_ghost_board(&mut commands, &mut meshes, &mut materials, &mut images, extracted, &rider, worn);
            let tag = commands
                .spawn((
                    Node { position_type: PositionType::Absolute, padding: UiRect::axes(px(5.0), px(1.0)), display: Display::None, ..default() },
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
                    Text::new(hello.name.clone()),
                    TextFont { font_size: bevy::text::FontSize::Px(16.0), ..default() },
                    TextColor(Color::srgb(1.0, 0.85, 0.3)),
                    GhostTag(*key),
                ))
                .id();
            info!("online: drawing {} as {rider}", hello.name);
            online.ghosts.insert(*key, Ghost { root, board, tag, rider });
            // Posed from the next frame, once its joints exist.
            continue;
        }
        let Some(g) = online.ghosts.get(key) else { continue };
        let base = Transform { translation: s.pos, rotation: s.rot, scale: Vec3::splat(s.scale) };
        if let Ok(mut t) = transforms.get_mut(g.root) {
            *t = base;
        }
        if let Ok(mut t) = transforms.get_mut(g.board) {
            *t = Transform::from_matrix(base.to_matrix() * Transform { translation: s.board_pos, rotation: s.board_rot, scale: Vec3::splat(s.board_scale) }.to_matrix());
        }
        if let Ok(r) = riders.get(g.root)
            && r.joints.len() == s.joints.len()
        {
            for (i, (&j, &q)) in r.joints.iter().zip(&s.joints).enumerate() {
                if let Ok(mut t) = transforms.get_mut(j) {
                    t.rotation = q;
                    if i == 0 {
                        t.translation = s.hips;
                    }
                }
            }
        }
        for e in [g.root, g.board] {
            if let Ok(mut v) = visibility.get_mut(e) {
                v.set_if_neq(Visibility::Inherited);
            }
        }
    }
    // Those not seen now: hidden (stale, elsewhere, refused or gone).
    let gone: Vec<PeerKey> = online.ghosts.keys().copied().filter(|k| !seen.iter().any(|(s, _)| s == k)).collect();
    for k in gone {
        if !online.lobby.peers.contains_key(&k) {
            if let Some(g) = online.ghosts.remove(&k) {
                for e in [g.root, g.board, g.tag] {
                    commands.entity(e).despawn();
                }
            }
            continue;
        }
        let Some(g) = online.ghosts.get(&k) else { continue };
        for e in [g.root, g.board] {
            if let Ok(mut v) = visibility.get_mut(e) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// A ghost's board: the rider's board pieces in the board's own space, at
/// the highest level of detail, lit with the ghost.
fn spawn_ghost_board(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<RiderMaterial>, images: &mut Assets<Image>, extracted: &std::path::Path, rider: &str, worn: Option<&[i16]>) -> Entity {
    let pieces = crate::rider::board_leveled(meshes, materials, images, extracted, rider, worn).unwrap_or_else(|e| {
        warn!("online: the board for {rider}: {e}");
        Vec::new()
    });
    let lit = RiderMaterials(pieces.iter().map(|(_, m, _)| m.clone()).collect());
    commands
        .spawn((Transform::default(), Visibility::Hidden, lit, LitAs(0)))
        .with_children(|c| {
            for (mesh, material, level) in pieces.into_iter().filter(|p| p.2 == 0) {
                c.spawn((Mesh3d(mesh), MeshMaterial3d(material), crate::rider::BoardLevel(level)));
            }
        })
        .id()
}

/// A ghost's name tag.
#[derive(Component)]
struct GhostTag(PeerKey);

/// The name tags over the ghosts' heads, where the race's camera sees them.
#[allow(clippy::too_many_arguments)]
fn tags(
    mut online: ResMut<Online>,
    frame: Res<crate::render::present::Frame>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    cams: Query<(&Camera, &Transform, &Projection), With<crate::ride::ChaseCam>>,
    globals: Query<&GlobalTransform>,
    shown: Query<&Visibility>,
    riders: Query<&Rider>,
    mut nodes: Query<(&GhostTag, &mut Node)>,
) {
    let scale = windows.single().map_or(1.0, |w| w.scale_factor());
    let cam = cams.iter().find(|(c, _, _)| c.is_active);
    let now = online.now();
    let mut any = false;
    let mut near = f32::INFINITY;
    for (tag, mut node) in &mut nodes {
        // Over the head (its joint, else 2 m over the model's root).
        let at = online.ghosts.get(&tag.0).filter(|g| shown.get(g.root).is_ok_and(|v| *v != Visibility::Hidden)).and_then(|g| {
            let head = riders.get(g.root).ok().and_then(|r| r.flap_bones[0].and_then(|j| r.joints.get(j))).and_then(|&j| globals.get(j).ok());
            match head {
                Some(h) => Some(h.translation() + Vec3::Y * 0.45),
                None => globals.get(g.root).ok().map(|r| r.translation() + Vec3::Y * 2.0),
            }
        });
        let place = cam.zip(at).and_then(|((c, ct, p), at)| {
            // Through the race camera as it is placed this frame, then
            // where its picture is in the window.
            let clip = p.get_clip_from_view() * ct.to_matrix().inverse() * at.extend(1.0);
            if clip.w <= 0.0 {
                return None;
            }
            let ndc = clip.truncate() / clip.w;
            if ndc.x.abs() > 1.0 || ndc.y.abs() > 1.0 {
                return None;
            }
            let (vp_at, vp_size) = c.viewport.as_ref().map_or((Vec2::ZERO, frame.size.as_vec2()), |v| (v.physical_position.as_vec2(), v.physical_size.as_vec2()));
            let in_target = vp_at + Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * vp_size;
            let in_window = frame.shown_at.as_vec2() + in_target * frame.shown.as_vec2() / frame.size.as_vec2().max(Vec2::ONE);
            Some(in_window / scale)
        });
        any |= place.is_some();
        if place.is_some()
            && let (Some((_, ct, _)), Some(at)) = (cam, at)
        {
            near = near.min(ct.translation.distance(at));
        }
        match place {
            Some(p) => {
                node.display = Display::Flex;
                node.left = px(p.x - 24.0);
                node.top = px(p.y - 24.0);
            }
            None => node.display = Display::None,
        }
    }
    online.tag_near = near;
    online.tag_since = match (any, online.tag_since) {
        (true, None) => Some(now),
        (true, s) => s,
        (false, _) => None,
    };
}

/// The lobby's panel.
#[derive(Component)]
struct Panel;

/// The shared results' panel.
#[derive(Component)]
struct ResultsPanel;

/// The lobby's panel at the left and, once our run is over, the round's
/// results in the middle.
#[allow(clippy::type_complexity)]
fn panel(
    mut commands: Commands,
    online: Res<Online>,
    mut panels: Query<(&mut Text, &mut Node), (With<Panel>, Without<ResultsPanel>)>,
    mut results: Query<(&mut Text, &mut Node), (With<ResultsPanel>, Without<Panel>)>,
    together: Option<Res<super::online_race::OnlineRace>>,
) {
    if panels.is_empty() {
        commands.spawn((
            Panel,
            Node { position_type: PositionType::Absolute, left: px(12.0), top: px(60.0), padding: UiRect::all(px(6.0)), ..default() },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
            Text::new(""),
            TextFont { font_size: bevy::text::FontSize::Px(14.0), ..default() },
            TextColor(Color::srgb(0.9, 0.95, 1.0)),
            GlobalZIndex(i32::MAX - 3),
        ));
        commands.spawn((
            ResultsPanel,
            Node { position_type: PositionType::Absolute, left: percent(35.0), top: percent(25.0), padding: UiRect::all(px(12.0)), display: Display::None, ..default() },
            BackgroundColor(Color::srgba(0.0, 0.05, 0.15, 0.8)),
            Text::new(""),
            TextFont { font_size: bevy::text::FontSize::Px(22.0), ..default() },
            TextColor(Color::WHITE),
            GlobalZIndex(i32::MAX - 3),
        ));
        return;
    }
    let now = online.now();
    let l = &online.lobby;
    let mut s = String::new();
    let failed = online.failed.lock().ok().and_then(|f| f.clone());
    let host = match l.host() {
        Some(Host::Me) => " (host)",
        _ => "",
    };
    match (&failed, l.key) {
        (Some(e), _) => s += &format!("ONLINE - can't reach {}: {e}\n", online.config.server),
        (None, None) => s += &format!("ONLINE - connecting to {} ...\n", online.config.room_url().unwrap_or_default()),
        (None, Some(_)) => s += &format!("ONLINE - room {} - you: {}{host}\n", online.config.room, l.me.hello.name),
    }
    let ready = |r: bool| if r { "ready" } else { "not ready" };
    s += &format!("  {}{host} - {} - {}\n", l.me.hello.name, ready(l.ready), activity(l.activity));
    for (k, p) in &l.peers {
        let Some(h) = &p.hello else {
            if let Some(why) = &p.refused {
                s += &format!("  x {why}\n");
            }
            continue;
        };
        if let Some(why) = &p.refused {
            s += &format!("  x {why}\n");
            continue;
        }
        let hosts = if l.host() == Some(Host::Peer(*k)) { " (host)" } else { "" };
        let place = if p.location == l.location { "here" } else { "on another course" };
        s += &format!("  {}{hosts} - {} - {} - {place}\n", h.name, ready(p.ready), activity(p.activity));
    }
    match l.pick {
        Some(e) => s += &format!("Event: {}\n", event_name(e)),
        None => s += "Event: none picked\n",
    }
    s += if l.hosting() { "5 ready, 6 next event, / start\n" } else { "5 ready\n" };
    if let Some(r) = &l.round
        && now < r.at
    {
        s += &format!("{} starts in {:.0} s\n", event_name(r.event), ((r.at - now) / 1000.0).ceil());
    }
    // A race together: our slot, the network, what the rollbacks cost.
    if let Some(race) = together.as_deref() {
        s += &format!("Racing together: slot {} of {}", race.seats.me + 1, race.seats.riders.len());
        if let Some(p) = race.ping() {
            s += &format!(", ping {p} ms");
        }
        if let Some(st) = race.stats() {
            s += &format!(", {} rollbacks (deepest {})", st.rollbacks, st.deepest);
        }
        s += "\n";
        for n in race.notes.iter().rev().take(3).rev() {
            s += &format!("* {n}\n");
        }
    }
    for (_, n) in &l.notices {
        s += &format!("* {n}\n");
    }
    if let Some((t, said)) = &online.said
        && now - t < ssx3_online::lobby::NOTICE_FOR
    {
        s += &format!("* {said}\n");
    }
    if let Ok((mut text, _)) = panels.single_mut() {
        text.0 = s.trim_end().to_string();
    }
    // The shared results, once our own score is in.
    let show = l.round.as_ref().is_some_and(|r| r.scores.contains_key(&None));
    if let Ok((mut text, mut node)) = results.single_mut() {
        node.display = if show { Display::Flex } else { Display::None };
        if let Some(r) = l.round.as_ref().filter(|_| show) {
            let mut t = format!("{} - round {}\n", event_name(r.event), r.number);
            let race = r.race.is_some();
            for (i, row) in l.results().iter().enumerate() {
                let score = match row.score {
                    // A race's score is its time less (ticks).
                    Some((s, false)) if race => race_time(-i64::from(s)),
                    Some((s, true)) if race => format!("{} (projected)", race_time(-i64::from(s))),
                    Some((s, false)) => format!("{s}"),
                    Some((s, true)) => format!("{s} DNF"),
                    None => "riding...".into(),
                };
                t += &format!("{}. {}{}  {score}\n", i + 1, row.name, if row.me { " (you)" } else { "" });
            }
            t += if l.round_over(now) { "All in. Back to the free ride shortly." } else { "Waiting for the others..." };
            text.0 = t;
        }
    }
}

/// A race's time in ticks as the HUD shows times: minutes, seconds,
/// hundredths.
fn race_time(ticks: i64) -> String {
    if !(0..i64::from(i32::MAX)).contains(&ticks) {
        return "-".into();
    }
    let cs = ticks * 100 / 60;
    format!("{}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
}

fn activity(a: Activity) -> String {
    match a {
        Activity::FreeRide => "free riding".into(),
        Activity::Loading { event, .. } => format!("loading {}", event_name(event)),
        Activity::Running { event, .. } => format!("riding {}", event_name(event)),
        Activity::Done { event, .. } => format!("done with {}", event_name(event)),
    }
}

/// `SSX3_ONLINE_SHOTS=<prefix>` (a tool's): pictures for the evidence: a
/// ghost's name tag on screen for 3 s, the ghost within 40 m (`<prefix>-ghost.png`), the round's run under way
/// (`-run.png`), the results complete (`-results.png`, then the app quits).
fn shots(mut commands: Commands, mut online: ResMut<Online>, mut exit: MessageWriter<AppExit>, together: Option<Res<super::online_race::OnlineRace>>, ride: Option<Res<crate::ride::Ride>>) {
    let Some(prefix) = online.shots.clone() else { return };
    let now = online.now();
    if let Some(t) = online.exit_at
        && now >= t
    {
        exit.write(AppExit::Success);
        return;
    }
    let mut take = |name: &'static str, online: &mut Online| {
        if online.taken.contains(&name) {
            return;
        }
        online.taken.push(name);
        let path = format!("{prefix}-{name}.png");
        info!("online: picture {path}");
        commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path));
    };
    // A ghost's tag on screen for 3 s with the ghost within 40 m (or for
    // 30 s, however far).
    if online.tag_since.is_some_and(|t| (now - t > 3_000.0 && online.tag_near < 40.0) || now - t > 30_000.0) && online.lobby.round.is_none() {
        take("ghost", &mut online);
    }
    if let Some(r) = online.lobby.round.clone() {
        if matches!(online.lobby.activity, Activity::Running { .. }) && now - r.at > 6_000.0 && online.tag_since.is_some() {
            take("run", &mut online);
        }
        // Racing together: 30 s into the race, and as the race is over
        // (the game's own results), then the shared results.
        if together.as_deref().is_some_and(super::online_race::OnlineRace::running) && ride.as_ref().is_some_and(|x| x.race.clock > 30.0) {
            take("race", &mut online);
        }
        if together.as_deref().and_then(|x| x.outcome_at).is_some_and(|t| t.elapsed().as_secs_f64() > 4.0) {
            take("over", &mut online);
        }
        if let Some(t) = online.results_at
            && now - t > 1_500.0
            && !online.taken.contains(&"results")
        {
            take("results", &mut online);
            online.exit_at = Some(now + 3_000.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_holds_then_presses_only_on_the_start_screen() {
        let mut pressed = [true, true, false, false];
        StartGate { hold: true, go: false, ..default() }.apply(2, &mut pressed);
        assert_eq!(pressed, [false, false, false, false]);
        let mut pressed = [false; 4];
        StartGate { hold: false, go: true, ..default() }.apply(2, &mut pressed);
        assert!(pressed[1]);
        let mut pressed = [true, true, false, false];
        StartGate { hold: true, go: false, ..default() }.apply(3, &mut pressed);
        assert_eq!(pressed, [true, true, false, false]);
        // A race together: no button but the start screen's Continue.
        let race = StartGate { race: true, slot: 1, ..default() };
        let (mut pressed, mut held) = ([true, false, true, true], [true; 4]);
        race.race_buttons(4, &mut pressed, &mut held);
        assert_eq!((pressed, held), ([false; 4], [false; 4]));
        race.race_buttons(2, &mut pressed, &mut held);
        assert_eq!(pressed, [false, true, false, false]);
        let mut pressed = [false; 4];
        StartGate::default().apply(2, &mut pressed);
        assert_eq!(pressed, [false; 4]);
    }

    #[test]
    fn the_script_and_rider_names() {
        assert_eq!(parse_script("8:start, 2:ready,5:pick=ABA1,x"), vec![(2.0, "ready".into()), (5.0, "pick=ABA1".into()), (8.0, "start".into())]);
        assert_eq!(rider_name("zoe"), Some("zoe"));
        assert_eq!(rider_name("brodi@zoe"), Some("brodi@zoe"));
        assert_eq!(rider_name("../etc"), None);
        assert_eq!(rider_name(""), None);
    }

    #[test]
    fn the_events_named() {
        use ssx3_online::lobby::score_event;
        assert_eq!(event_name(8), "Crow's Nest (big air)");
        assert_eq!(event_name(5), "R&B (slope style)");
        assert_eq!((next_event(None), next_event(Some(4)), next_event(Some(5)), next_event(Some(13))), (0, 5, 6, 0));
        assert_eq!(event_name(0), "Snow Jam (race)");
        assert_eq!(race_time(11_415), "3:10.25");
        assert!((5..=13).all(score_event));
    }
}
