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
//! Connected and left while the game runs ([`control`]): the mod switched
//! on or off, or the settings overlay's Online tab's Host, Join and Leave
//! (`crate::mods::online_menu`), the signalling server run in the game when
//! hosting on this PC (`ssx3_online::serve`).
//!
//! With the mod off nothing here runs but [`control`], which watches for
//! it switched on: [`OnlinePlugin`]'s other systems ask for the [`Online`]
//! resource, made only with the mod on and a room given, and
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

use super::online_menu::{Ask, Link, OnlineAsks, OnlineStatus};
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
/// After a World Circuit final raced together: how long the career's
/// results screen stays up before the free ride, and the longest the
/// finish's screens may take in all (ms).
const FINAL_SCREEN_SHOW: f64 = 10_000.0;
const FINAL_MOST: f64 = 180_000.0;
/// The autopilot's presses on the finish's screens (ms apart).
const OWN_PRESS_EVERY: f64 = 2_500.0;
/// The connection to the room tried again after this long (ms), doubling
/// each failed try up to [`RETRY_MOST`] (`docs/online.md`,
/// *Reconnecting*).
const RETRY_FIRST: f64 = 1_000.0;
const RETRY_MOST: f64 = 30_000.0;

/// How far ahead of the race the host names a handover's tick (a player
/// taking its rider back, `online_race`): time for its word to reach every
/// machine before it gets there.
const HANDOVER_LEAD: i32 = 120;

pub struct OnlinePlugin;

impl Plugin for OnlinePlugin {
    fn build(&self, app: &mut App) {
        // Connected and left while the game runs ([`control`]: the mod
        // switched, the Online tab's asks), the run's start with the mod on
        // too.
        app.init_resource::<OnlineAsks>()
            .init_resource::<OnlineStatus>()
            .init_resource::<Control>()
            .init_resource::<super::online_view::NetHidden>()
            .add_systems(Update, control.before(net))
            .add_systems(Update, super::online_map::off)
            .add_systems(PreUpdate, press.after(crate::ui::overlay::InputGate).run_if(resource_exists::<Online>))
            .add_plugins(super::online_race::OnlineRacePlugin)
            .add_systems(
                Update,
                (super::online_hud::clock, net, open_events, keys, flow, super::online_invite::invitations, super::online_invite::drops, super::online_pause::frame, super::online_bump::frame, super::online_map::online_map, panel, super::online_invite::prompt).chain().run_if(resource_exists::<Online>),
            )
            .add_systems(Update, super::online_bump::off.run_if(not(resource_exists::<Online>)).run_if(resource_exists::<super::online_bump::Bumps>))
            .add_systems(Update, super::online_pause::off.run_if(not(resource_exists::<Online>)))
            .add_systems(
                Update,
                (look, capture, ghosts, super::online_view::race_tags, super::online_view::place_tags, super::online_view::net_panel, shots)
                    .chain()
                    .after(crate::ride::RideFrame)
                    .after(net)
                    .before(crate::ui::hud::HudDraw)
                    .in_set(crate::mode::RaceSystems)
                    .run_if(resource_exists::<Online>),
            )
            // The ghosts' board effects, each tick after the racers'
            // (`crate::mods::online_fx`), and our rider's puffs to send.
            .add_systems(
                FixedPostUpdate,
                (super::online_fx::collect_puffs, super::online_fx::step.after(crate::fx::spray::SprayStep)).run_if(resource_exists::<Online>).run_if(crate::ride::riders_tick),
            )
            .add_systems(PostUpdate, super::online_fx::lay_out.in_set(crate::mode::RaceSystems).run_if(resource_exists::<Online>));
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
///
/// After a World Circuit final raced together, once its results are
/// confirmed (`own`), the flow is this machine's own again: the finish's
/// screen, the podium and the career's result screens take this machine's
/// buttons (no pause), but a results screen's choices (Next Event, Go To
/// Map, Restart, ...) none: the round takes the player back to the lobby's
/// free ride ([`flow`]).
///
/// After a heat before the final (`heat`), the same, but the results
/// screen's Continue (its one item, Next Heat or Go To Map) is taken here
/// (`continued`) rather than by the flow: [`flow`] waits for the next
/// heat, or leaves for the free ride (`docs/online.md`, *A heat's
/// results*).
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct StartGate {
    pub hold: bool,
    pub go: bool,
    pub race: bool,
    pub slot: usize,
    pub own: bool,
    pub heat: bool,
    pub continued: bool,
}

/// The results screens whose choices leave the event (the standings, the
/// final standings, a peak challenge's results).
const RESULTS_SCREENS: [u32; 3] = [0xA, 0xB, 0x16];

impl StartGate {
    /// The tick's UI buttons (`pressed`: start, next, back, option) in
    /// the flow's `state`, with the overlay `top` on top.
    pub fn apply(&mut self, state: u8, top: Option<u32>, pressed: &mut [bool; 4]) {
        if self.race && self.own {
            pressed[0] = false;
            if top.is_some_and(|t| RESULTS_SCREENS.contains(&t)) {
                if self.heat && pressed[1] {
                    self.continued = true;
                }
                *pressed = [false; 4];
            }
            return;
        }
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
    /// too): a race together takes none (after a final, the directions).
    pub fn race_buttons(&mut self, state: u8, top: Option<u32>, pressed: &mut [bool; 4], held: &mut [bool; 4]) {
        if self.race {
            if !self.own {
                *held = [false; 4];
            }
            self.apply(state, top, pressed);
        }
    }
}

/// A remote rider drawn: its model's root, its board, its name tag, and
/// as last sampled: shown, its board's effects' state and its snapshot's
/// number (`crate::mods::online_fx`).
struct Ghost {
    root: Entity,
    board: Entity,
    tag: Entity,
    /// The rider and outfit it was made in (made again when its player's
    /// hello names others).
    rider: String,
    worn: Option<Vec<i16>>,
    shown: bool,
    fx: Option<Box<ssx3_online::msg::BoardFx>>,
    seq: u32,
    /// Bumping: how far ahead of its interpolated place the ghost is drawn
    /// (towards where the contact takes its rider, eased), and when last
    /// set (ms).
    lead: Vec3,
    lead_at: f64,
}

/// How quickly a bumping ghost's lead follows where the contact takes it
/// (ms, the time constant): quick enough to stay on the contact's body,
/// slow enough that each new snapshot's correction doesn't jump.
const LEAD_EASE: f64 = 60.0;

/// The online session ([module docs](self)).
#[derive(Resource)]
pub struct Online {
    config: Config,
    socket: Arc<Mutex<WebRtcSocket>>,
    /// The socket's loop ended: why.
    failed: Arc<Mutex<Option<String>>>,
    /// What the socket's signaller shares with us (the peers linked, the
    /// signalling server's state: `online_signal`), and whether the server
    /// was lost as last seen.
    signal: super::online_signal::SharedRef,
    signal_lost: bool,
    /// Players back mid-race to give their riders back (the new peer id,
    /// the slot), once the race has handed the rider to the AI.
    retakes: Vec<(PeerKey, usize)>,
    /// The handover we proposed as a race's server ([`Proposal`]).
    proposal: Option<Proposal>,
    /// The connection lost (or never made): why, and when the next try
    /// is (our clock); the wait before the one after (ms, doubling to
    /// [`RETRY_MOST`]) and the tries so far.
    pub(crate) lost: Option<(String, f64)>,
    /// Connected at least once.
    ever: bool,
    backoff: f64,
    tries: u32,
    /// We hosted, as last seen (taking a World Circuit event over).
    was_hosting: bool,
    /// The lobby's news logged up to this time.
    logged: f64,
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
    taken: Vec<String>,
    /// A World Circuit race event we ride (`ssx3_online::circuit`): our own
    /// handler, for our career.
    wc: Option<CircuitRun>,
    /// The host's: the room's handler of the World Circuit race under way.
    room: Option<ssx3_online::circuit::RoomEvent>,
    /// Since when a ghost's name tag has been on screen
    /// (`crate::mods::online_view`).
    pub(crate) tag_since: Option<f64>,
    /// The nearest ghost on screen (m from the camera).
    pub(crate) tag_near: f32,
    /// In a race together, since when another player's tag has shown, and
    /// since when one in the picture has been hidden by the world (for
    /// `SSX3_ONLINE_SHOTS`).
    pub(crate) race_tag_since: Option<f64>,
    pub(crate) tag_hidden_since: Option<f64>,
    ghost_shot_at: f64,
    exit_at: Option<f64>,
    /// After a World Circuit final we raced (`docs/online.md`, *The
    /// final's podium*): since when its results were in, since when a
    /// results screen has been up, and the autopilot's last press.
    final_at: Option<f64>,
    final_screen: Option<f64>,
    own_press_at: f64,
    /// Since when the podium has played (`SSX3_ONLINE_SHOTS`), and the
    /// messages added as last seen, since when (a rival's message's
    /// flash).
    podium_since: Option<f64>,
    mail_seen: (u32, Option<f64>),
    /// After a heat before the final we raced: our own results screen
    /// (`docs/online.md`, *A heat's results*).
    own_heat: Option<OwnHeat>,
    /// The host's: the heat's round and since when its results were
    /// complete, for the next heat's wait.
    heat_over: Option<(u32, f64)>,
    /// Since when we have been back in the free ride from a World Circuit
    /// race we left (out of it, or no next heat), and since when no round
    /// has been under way (`SSX3_ONLINE_SHOTS`).
    left_event: Option<f64>,
    /// A race together's round loaded here without its session (never
    /// raced alone: its start held until the round is over).
    unsessioned: Option<u32>,
    idle_since: Option<f64>,
    /// The lobby's actions the Online tab asked for ([`control`]), done
    /// with the keys' ([`keys`]).
    asked: Vec<String>,
    /// The free ride together (`super::online_invite`): the world's
    /// location names (for where each player is), our last spot riding
    /// free and the one to go back to after a round, a drop under way, one
    /// asked (near that player), the player the Online tab's drop row
    /// picks, an answer to an invitation asked (the tab, the script), the
    /// drops done and when the last was (back from a round or not).
    pub(crate) places: Vec<String>,
    pub(crate) last_free: Option<super::online_invite::Spot>,
    /// Our spots riding free over the last seconds (when, where), and the
    /// one a few seconds before we entered an event (the starter goes back
    /// there, not into the start's volume again).
    pub(crate) free_trail: std::collections::VecDeque<(f64, super::online_invite::Spot)>,
    pub(crate) entry_spot: Option<super::online_invite::Spot>,
    pub(crate) return_to: Option<super::online_invite::Spot>,
    pub(crate) dropping: Option<super::online_invite::Dropping>,
    pub(crate) drop_ask: Option<PeerKey>,
    drop_pick: usize,
    pub(crate) answer: Option<bool>,
    /// A tool's key for the invitation's popup (`popup=yes|no[=<s>]`): Enter or
    /// Backspace pressed as the keyboard would, read by everything that
    /// reads the key this frame ([`press`]); then released.
    pub(crate) press: Option<(KeyCode, bool)>,
    /// A tool's `punch` (`SSX3_ONLINE_KEYS`): R1 (E) tapped every 0.4 s
    /// from then on, when the last tap was (ms).
    pub(crate) punching: Option<f64>,
    pub(crate) dropped: u32,
    pub(crate) dropped_at: Option<(f64, bool)>,
    /// Riding free now (as `super::online_invite` last saw): a tool's drop
    /// waits for it.
    pub(crate) free_now: bool,
    /// The online map's (`super::online_map`): the tools' map actions due,
    /// and an event chosen on it to enter once the transport has us there.
    pub(crate) map_script: Vec<String>,
    pub(crate) enter: Option<super::online_map::Enter>,
}

/// Our own results screen after a heat before the final, raced together:
/// the heat's event and round, whether we are through, since when its
/// results were confirmed and since when the screen has been up, and when
/// our Continue went.
#[derive(Debug, Clone, Copy)]
struct OwnHeat {
    event: u8,
    round: u32,
    through: bool,
    at: f64,
    screen: Option<f64>,
    sent: Option<f64>,
}

/// After a heat, how long a player through waits for the next heat's
/// start past the host's own wait (ms) before riding free again; and how
/// long the results screen of a player out of the event stays at most
/// without its Continue.
const NEXT_HEAT_LATE: f64 = 30_000.0;
const OUT_SCREEN_MOST: f64 = 180_000.0;

/// The autopilot's Continue on a heat's results screen, this long after
/// it is up (ms; `SSX3_ONLINE_CONTINUE=<s>` for the tests).
fn auto_continue_after() -> f64 {
    std::env::var("SSX3_ONLINE_CONTINUE").ok().and_then(|s| s.parse::<f64>().ok()).map_or(4_000.0, |s| s * 1000.0)
}

impl Online {
    /// The ghosts drawn now, for their effects (`crate::mods::online_fx`),
    /// in a steady order.
    pub(crate) fn ghost_views(&self) -> impl Iterator<Item = super::online_fx::GhostView<'_>> {
        let mut keys: Vec<&PeerKey> = self.ghosts.iter().filter(|(_, g)| g.shown).map(|(k, _)| k).collect();
        keys.sort();
        keys.into_iter().map(|k| {
            let g = &self.ghosts[k];
            super::online_fx::GhostView { key: *k, root: g.root, board: g.board, fx: g.fx.as_deref(), seq: g.seq }
        })
    }

    /// The room's name.
    pub(crate) fn room(&self) -> &str {
        &self.config.room
    }

    /// A ghost's model's root and whether it is shown, for its tag
    /// (`crate::mods::online_view`).
    pub(crate) fn ghost_root(&self, key: PeerKey) -> Option<(Entity, bool)> {
        self.ghosts.get(&key).map(|g| (g.root, g.shown))
    }

    pub(crate) fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.0
    }

    /// Riding a round's event (not watching one from the free ride).
    pub(crate) fn riding_round(&self) -> bool {
        self.in_round.is_some() && self.lobby.round.as_ref().is_some_and(|r| r.joined)
    }

    /// The other players by peer id, for the drop row: name and where.
    fn drop_targets(&self) -> Vec<(PeerKey, String)> {
        self.lobby
            .accepted()
            .map(|(k, p)| {
                let at = if p.activity == Activity::FreeRide { super::online_invite::place_name(&self.places, p.location) } else { activity(p.activity) };
                (k, format!("{} - {at}", p.name()))
            })
            .collect()
    }

    pub(crate) fn send(&mut self, outs: Vec<Out>) {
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

/// A World Circuit race event we ride: the event, our own handler.
struct CircuitRun {
    event: u8,
    mine: ssx3_online::circuit::MyHeats,
}

/// The handler's seat of a player on `rider` in `event` (`ride::race_event`'s):
/// its character and override, the event's rival for it.
fn circuit_seat(rider: &str, event: u8) -> ssx3_race::event::Seat {
    let character = ssx3_rider::board::character(crate::rider::base_of(rider)).unwrap_or(4);
    let code = ssx3_hud::eventselect::EVENTS.get(usize::from(event)).map_or("", |e| e.1);
    ssx3_race::event::Seat { character: character as i32, character_override: crate::rider::override_of(rider), rival: ssx3_rider::rivals::event_rival(code, character) as i32, difficulty: 1 }
}

/// A World Circuit heat raced together, recorded in our career as a solo
/// player's heat is (`crate::ui::hud`'s heats: `race_results`, then
/// `Career::heat_done`: the race difficulty's drift, and once the final
/// is run the event's medal and prize, `score_event_finished`): our own
/// handler fed the heat's times by slot (`times`, ticks and DNF) seen from
/// our slot `me`. The medal.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_heat(career: &mut crate::save::Career, name: &str, character: usize, event: u8, mine: &mut ssx3_online::circuit::MyHeats, times: &[(i32, bool)], me: usize, draw: &mut dyn FnMut() -> u32) -> Option<u8> {
    let drift = mine.heat_over(times, me);
    career.heat_done(name, character, event, ssx3_race::event::event_type::RACE, mine.done(), drift, draw)
}

/// A heat's times by slot (ticks; DNF) from the race's results (each
/// racer's slot and time, s), and its order (the slots by place, as
/// `race_results` ranks them).
fn heat_times(results: &[(usize, f32, bool)], race: &ssx3_race::race::Race) -> (Vec<(i32, bool)>, Vec<u8>) {
    let n = race.racers.len().min(10);
    let mut times = vec![(ssx3_race::event::DNF_TICKS, true); n];
    for &(k, t, _) in results.iter().filter(|x| x.0 < n) {
        times[k] = ((t * 60.0).round() as i32, race.racers[k].dnf);
    }
    let mut ranked = [i32::MAX; 10];
    for (k, &(t, dnf)) in times.iter().enumerate() {
        ranked[k] = if dnf { ssx3_race::event::DNF_TICKS } else { t };
    }
    let (order, _) = ssx3_race::event::rank_times(&ranked, n);
    (times, order[..n].iter().map(|&k| k as u8).collect())
}

/// Why we watch a round rather than ride it.
fn watch_reason(online: &Online, career: &crate::save::Career, r: &ssx3_online::lobby::Round) -> String {
    let name = event_name(r.event);
    let heat = r.race.as_ref().and_then(|s| s.circuit.as_ref()).map(|c| c.heat);
    if r.late {
        let which = heat.map_or(String::new(), |h| format!(" (heat {h})"));
        let next = if heat.is_some() { "a player through rides the next heat" } else { "ready up for the next" };
        return format!("{name}{which} is under way: watching it; {next}");
    }
    if online.wc.as_ref().is_some_and(|w| w.event == r.event) || (heat.is_some_and(|h| h > 1) && online.lobby.has_open(r.event)) {
        return format!("out of {name}: watching heat {}", heat.unwrap_or(0));
    }
    if r.circuit && !online.lobby.has_open(r.event) {
        let rider = &online.lobby.me.hello.rider;
        let character = ssx3_rider::board::character(crate::rider::base_of(rider)).unwrap_or(4);
        let why = career.event_shut(character, r.event).unwrap_or_else(|| "it isn't open in this career".into());
        return format!("{name} in World Circuit: {why} (the `unlocks` mod opens it): watching");
    }
    format!("{name}: not seated, watching")
}

/// Our career's open World Circuit events, in our status.
/// `SSX3_ONLINE_WATCH=1` (a tool's, never the game's: for running a World
/// Circuit heat the host only watches, `docs/online.md`): none, as a career
/// that hasn't the event open.
fn open_events(mut online: ResMut<Online>, career: Res<crate::save::Career>) {
    let character = ssx3_rider::board::character(crate::rider::base_of(&online.lobby.me.hello.rider)).unwrap_or(4);
    let watch = std::env::var("SSX3_ONLINE_WATCH").is_ok_and(|v| v == "1");
    let open = if watch { 0 } else { career.open_events(character) };
    let now = online.now();
    let outs = online.lobby.set_open(open, now);
    online.send(outs);
}

/// The host starts its pick, a World Circuit race, as the event's first
/// heat: the room's handler (`ssx3_online::circuit::RoomEvent`) seated
/// from the race's random numbers for the first player's rider, the AI at
/// the host's race difficulty.
fn start_circuit(online: &mut Online, career: &crate::save::Career, now: f64) -> Result<Vec<Out>, String> {
    let seats = online.lobby.race_entrants(now)?;
    let event = online.lobby.pick.unwrap_or(0);
    let (spec, room) = circuit_spec(online, career, event, seats);
    let out = online.lobby.start_heat(event, now, spec)?;
    online.room = Some(room);
    Ok(out)
}

/// An invitation's World Circuit race (`super::online_invite`): its first
/// heat as [`start_circuit`]'s, its seats ours and those who said yes,
/// sent to them alone; we run it.
pub(super) fn start_invited_circuit(online: &mut Online, career: &crate::save::Career, event: u8, seats: Vec<PeerKey>, now: f64) -> Result<Vec<Out>, String> {
    let (spec, room) = circuit_spec(online, career, event, seats);
    let out = online.lobby.start_invited_race(event, now, spec)?;
    online.room = Some(room);
    Ok(out)
}

/// A World Circuit race's first heat for `seats` (the first player's rider
/// seating it): its set-up and the room's handler.
fn circuit_spec(online: &Online, career: &crate::save::Career, event: u8, seats: Vec<PeerKey>) -> (ssx3_online::msg::RaceSpec, ssx3_online::circuit::RoomEvent) {
    let first = if Some(seats[0]) == online.lobby.key { online.lobby.me.hello.rider.clone() } else { online.lobby.peers.get(&seats[0]).and_then(|p| p.hello.as_ref()).map_or_else(|| "zoe".into(), |h| h.rider.clone()) };
    let mut rng = ssx3_rider::rand::Rand::seeded(rand::random_seed());
    let host = ssx3_rider::board::character(crate::rider::base_of(&online.lobby.me.hello.rider)).unwrap_or(4);
    let difficulty = career.race_difficulty(host).and_then(|d| u8::try_from(d).ok());
    let room = ssx3_online::circuit::RoomEvent::new(event, seats.clone(), circuit_seat(&first, event), &mut rng, difficulty);
    let seed = ssx3_rider::rand::Rand::seeded(rand::random_seed()).x;
    let spec = ssx3_online::msg::RaceSpec { seed, seats, input_delay: online.config.input_delay, max_rollback: online.config.rollback, circuit: Some(room.spec()), looks: Vec::new() };
    (spec, room)
}

/// The host's next heat of the World Circuit race under way, once its
/// results are in (`order`: the slots by place): whether one started.
fn next_heat(online: &mut Online, heat: u8, order: Option<&[u8]>, now: f64) -> bool {
    let Some(room) = online.room.as_mut().filter(|x| x.heat == heat) else { return false };
    let order: Vec<usize> = order.unwrap_or_default().iter().map(|&k| usize::from(k)).collect();
    if order.is_empty() || !room.next(&order) {
        info!("online: World Circuit's {} over", event_name(room.event));
        online.room = None;
        return false;
    }
    let event = room.event;
    let spec = ssx3_online::msg::RaceSpec { seed: ssx3_rider::rand::Rand::seeded(rand::random_seed()).x, seats: room.players.clone(), input_delay: online.config.input_delay, max_rollback: online.config.rollback, circuit: Some(room.spec()), looks: Vec::new() };
    match online.lobby.start_heat(event, now, spec) {
        Ok(outs) => {
            online.say(format!("heat {} of {} for those through", heat + 1, event_name(event)));
            online.send(outs);
            true
        }
        Err(e) => {
            online.say(e);
            online.room = None;
            false
        }
    }
}

fn key_of(id: PeerId) -> PeerKey {
    id.0.as_u128()
}

/// The address in a signalling server's URL (`ws://192.168.1.20:3536`).
fn url_ip(url: &str) -> Option<std::net::IpAddr> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.parse::<std::net::SocketAddr>().ok().map(|a| a.ip())
}

/// The lobby's name for us: the option's, else the save's profile's, else
/// the slot's ("Player").
fn our_name(config: &Config, career: &crate::save::Career) -> String {
    if !config.name.is_empty() {
        return config.name.clone();
    }
    let saved = career.card.profile.as_ref().map(|p| p.name.trim().to_string()).filter(|n| !n.is_empty()).or_else(|| career.slot_name.clone());
    // A new save's own name ("PLAYER 1") says nothing to the others: the
    // computer's user name instead, when there is one.
    let user = || std::env::var("USERNAME").or_else(|_| std::env::var("USER")).ok().map(|u| u.trim().to_string()).filter(|u| !u.is_empty() && u.len() <= 24);
    match saved {
        Some(n) if !generic_name(&n) => n,
        n => user().or(n).unwrap_or_else(|| "Player".into()),
    }
}

/// A save's name as the game makes it for a new slot ("PLAYER 1").
fn generic_name(name: &str) -> bool {
    let n = name.trim().to_ascii_uppercase();
    n == "PLAYER" || n.strip_prefix("PLAYER ").is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

/// The socket to the room `config` names, its loop on a thread of its
/// own, and the lobby: the [`Online`] resource and its company. `first`:
/// the run's first connection, which takes the tools' script and
/// pictures (`SSX3_ONLINE_KEYS`, `SSX3_ONLINE_SHOTS`).
fn start(commands: &mut Commands, args: &Args, career: &crate::save::Career, config: Config, first: bool) -> Result<(), String> {
    let Some(url) = config.room_url() else {
        return Err("no room is given (--online <room>, or the Online tab's room)".into());
    };
    log_ice(&config);
    let (socket, failed, signal) = open_socket(&config).map_err(|e| format!("the socket's thread: {e}"))?;
    let extracted = crate::audio::extracted(args);
    // The release's own executable among the key files (`docs/releases.md`:
    // players of different releases don't share a room's races).
    let mut key_files = ssx3_online::KEY_FILES;
    key_files[0] = ssx3_formats::release::detect(extracted).unwrap_or_default().exe();
    let data_hash = ssx3_online::data_hash(extracted, &key_files);
    let rider = args.rider.clone().unwrap_or_else(|| "zoe".into());
    let worn = career.worn(crate::rider::base_of(&rider));
    // Our id (the settings', `main.rs`), and when we first joined the room:
    // players named alike are told apart by it (`ssx3_online::lobby`).
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let hello = Hello { game: crate::update::VERSION.into(), data_hash, host: config.host, name: our_name(&config, career), rider, worn, sim: sim_hash(args), player: config.id, since };
    info!("online: joining {url} as {:?}{} (version {}, data {data_hash:016x})", hello.name, if hello.host { ", hosting" } else { "" }, hello.game);
    let script = if first { std::env::var("SSX3_ONLINE_KEYS").map(|s| parse_script(&s)).unwrap_or_default() } else { Vec::new() };
    let shots = std::env::var("SSX3_ONLINE_SHOTS").ok().filter(|s| first && !s.is_empty());
    commands.insert_resource(StartGate::default());
    commands.init_resource::<super::online_fx::GhostFx>();
    commands.init_resource::<super::online_fx::PuffsToSend>();
    commands.init_resource::<super::online_hud::OnlineHud>();
    commands.insert_resource(Online {
        config,
        socket,
        failed,
        signal,
        signal_lost: false,
        retakes: Vec::new(),
        proposal: None,
        lost: None,
        ever: false,
        backoff: RETRY_FIRST,
        tries: 0,
        was_hosting: false,
        logged: f64::NEG_INFINITY,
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
        wc: None,
        room: None,
        tag_since: None,
        tag_near: f32::INFINITY,
        race_tag_since: None,
        tag_hidden_since: None,
        ghost_shot_at: f64::NEG_INFINITY,
        exit_at: None,
        final_at: None,
        final_screen: None,
        own_press_at: f64::NEG_INFINITY,
        own_heat: None,
        heat_over: None,
        left_event: None,
        unsessioned: None,
        idle_since: None,
        podium_since: None,
        mail_seen: (ssx3_hud::mail::added(), None),
        asked: Vec::new(),
        places: Vec::new(),
        last_free: None,
        free_trail: Default::default(),
        entry_spot: None,
        return_to: None,
        dropping: None,
        drop_ask: None,
        drop_pick: 0,
        answer: None,
        press: None,
        punching: None,
        dropped: 0,
        dropped_at: None,
        free_now: false,
        map_script: Vec::new(),
        enter: None,
    });
    Ok(())
}

/// What the session drew that [`leave`] takes down besides the ghosts:
/// the name tags (the rest is `super::online_hud::OnlineHud`'s, taken
/// down with it).
type Leftovers<'w, 's> = Query<'w, 's, Entity, With<super::online_view::NameTag>>;

/// What [`control`] does about the connection this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Nothing,
    Connect,
    Leave,
    /// Connected under other options: leave, then connect under these.
    Again,
}

/// [`control`]'s decision: `wanted` is the frame's last word (the mod
/// switched on or off, the Online tab's Host, Join or Leave: `Some(true)`
/// to be in the room), `now` the options of the connection there is,
/// `config` the options' as they are.
fn decide(wanted: Option<bool>, now: Option<&Config>, config: &Config) -> Step {
    match (wanted, now) {
        (Some(true), None) => Step::Connect,
        (Some(true), Some(c)) if c != config => Step::Again,
        (Some(false), Some(_)) => Step::Leave,
        _ => Step::Nothing,
    }
}

/// The connection's state kept between frames ([`control`]): the mod as
/// last seen (on or off), whether the run has connected yet (the tools'
/// script and pictures are the first connection's), the built-in
/// signalling server and its URLs, and why the last try couldn't start.
#[derive(Resource, Default)]
pub(crate) struct Control {
    mod_was: Option<bool>,
    started: bool,
    server: Option<(ssx3_online::serve::LocalServer, Vec<String>)>,
    server_error: Option<String>,
    failed: Option<String>,
}

impl Control {
    /// The built-in server listening on `bind`: kept if it already is,
    /// else (re)started.
    fn serve(&mut self, bind: std::net::SocketAddr) -> Result<(), String> {
        if self.server.as_ref().is_some_and(|(s, _)| s.addr() == bind && s.ended().is_none()) {
            return Ok(());
        }
        self.stop_server();
        match ssx3_online::serve::LocalServer::start(bind) {
            Ok(s) => {
                let urls = s.urls();
                info!("online: the signalling server runs in the game on {bind}; others join at {}", if urls.is_empty() { "this PC's address".to_string() } else { urls.join(", ") });
                self.server = Some((s, urls));
                self.server_error = None;
                Ok(())
            }
            Err(e) => {
                self.server_error = Some(e.clone());
                Err(e)
            }
        }
    }

    fn stop_server(&mut self) {
        if let Some((mut s, _)) = self.server.take() {
            s.stop();
            info!("online: the built-in signalling server stopped");
        }
    }
}

/// The connection made and ended while the game runs (`docs/online.md`,
/// *The Online tab*): the mod switched on (with a room) connects, as the
/// run's start with it on does, and switched off leaves; the Online tab's
/// Host, Join and Leave ([`OnlineAsks`]) do the same at once, and its
/// lobby actions go to [`keys`]. Hosting on this PC (the option `serve`)
/// runs the signalling server in the game first, stopped when leaving.
/// Then what the tab shows ([`OnlineStatus`]).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn control(
    mut commands: Commands,
    (mut args, mut settings, career): (ResMut<Args>, ResMut<crate::settings::Settings>, Res<crate::save::Career>),
    (mut asks, mut ctl, mut status, mut hidden): (ResMut<OnlineAsks>, ResMut<Control>, ResMut<OnlineStatus>, ResMut<super::online_view::NetHidden>),
    mut online: Option<ResMut<Online>>,
    mut gate: Option<ResMut<StartGate>>,
    together: Option<Res<super::online_race::OnlineRace>>,
    leftovers: Leftovers,
    (mut trails, mut sprites): (Option<ResMut<crate::fx::trail::Trails>>, Option<ResMut<crate::fx::spray::MoreSprites>>),
) {
    let on = super::on(&args, super::Mod::Online);
    let mut wanted = match ctl.mod_was {
        None => on.then_some(true),
        Some(was) if was != on => Some(on),
        _ => None,
    };
    ctl.mod_was = Some(on);
    let mut lobby = Vec::new();
    for a in std::mem::take(&mut asks.0) {
        match a {
            Ask::Connect => wanted = Some(true),
            Ask::Leave => wanted = Some(false),
            Ask::Panel => hidden.0 = !hidden.0,
            // The tab's own (`ui::overlay::online_tab`).
            Ask::Copy | Ask::TypeJoin => {}
            other => lobby.push(other),
        }
    }
    // A player id, made once, for a run that had none (the mod switched
    // on in the overlay: `main.rs` makes it for a run that starts with it).
    if wanted == Some(true) && Config::of(&args.mod_options).id == 0 {
        let entropy = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64) ^ u64::from(std::process::id()) << 32;
        let id = ssx3_mods::online::new_player_id(entropy);
        let _ = args.mod_options.set_text(super::Mod::Online, "id", &id);
        if settings.mod_options.set_text(super::Mod::Online, "id", &id).is_ok() {
            let _ = settings.save();
        }
    }
    let config = Config::of(&args.mod_options);
    // The races' settings are the host's as each race starts: kept live.
    if let Some(o) = online.as_deref_mut() {
        (o.config.input_delay, o.config.rollback) = (config.input_delay, config.rollback);
    }
    let step = decide(wanted, online.as_deref().map(|o| &o.config), &config);
    if matches!(step, Step::Leave | Step::Again)
        && let Some(o) = online.as_deref_mut()
    {
        leave(&mut commands, o, together.is_some(), gate.as_deref_mut(), &leftovers, trails.as_deref_mut(), sprites.as_deref_mut());
        online = None;
    }
    if step == Step::Leave || step == Step::Again && !config.serve {
        ctl.stop_server();
    }
    if matches!(step, Step::Connect | Step::Again) {
        ctl.failed = None;
        let served = if config.serve { config.serve_bind().and_then(|b| ctl.serve(b)).map_err(|e| format!("the built-in signalling server: {e}")) } else { Ok(()) };
        if !config.serve {
            ctl.stop_server();
        }
        let first = !ctl.started;
        match served.and_then(|()| start(&mut commands, &args, &career, config.clone(), first)) {
            Ok(()) => ctl.started = true,
            Err(e) => {
                warn!("online: not online: {e}");
                ctl.failed = Some(e);
            }
        }
    }
    if let Some(o) = online.as_deref_mut() {
        for a in lobby {
            let action = match a {
                Ask::Ready => if o.lobby.ready { "unready" } else { "ready" }.to_string(),
                Ask::Pick(step) => {
                    let e = if step < 0 { prev_event(o.lobby.pick) } else { next_event(o.lobby.pick) };
                    format!("{}={}", if o.lobby.circuit { "wc" } else { "pick" }, ssx3_hud::eventselect::EVENTS[usize::from(e)].1)
                }
                Ask::Circuit => "circuit".into(),
                Ask::DropPick(step) => {
                    let n = o.lobby.accepted().count().max(1) as i32;
                    o.drop_pick = (o.drop_pick as i32 + step).rem_euclid(n) as usize;
                    continue;
                }
                Ask::Drop => "drop".into(),
                Ask::Answer(yes) => if yes { "accept" } else { "decline" }.into(),
                _ => "start".into(),
            };
            o.asked.push(action);
        }
    } else if !lobby.is_empty() {
        ctl.failed = Some("not in a room: host or join first".into());
    }

    // What the Online tab shows.
    let mut s = OnlineStatus { panel: !hidden.0, ..default() };
    if config.serve || ctl.server.is_some() {
        s.server = Some(match (&ctl.server, &ctl.server_error) {
            (Some((_, urls)), _) => Ok(urls.clone()),
            (None, Some(e)) => Err(e.clone()),
            (None, None) => Err("runs while hosting on this PC".into()),
        });
    }
    match online.as_deref() {
        Some(o) => {
            let now = o.now();
            s.line = connection_line(o, now).trim_start_matches("ONLINE - ").to_string();
            s.link = if o.lost.is_some() {
                Link::Retrying(s.line.clone())
            } else if o.lobby.key.is_none() {
                Link::Connecting
            } else {
                Link::Connected
            };
            let l = &o.lobby;
            (s.room, s.hosting, s.ready, s.circuit, s.round) = (o.config.room.clone(), l.hosting(), l.ready, l.circuit, l.round.is_some());
            s.pick = l.pick.map(event_name);
            s.players = l.accepted().map(|(_, p)| format!("{} ({})", p.name(), p.rtt.map_or("-".to_string(), |r| format!("{r:.0} ms")))).collect();
            s.said = o.said.as_ref().map(|(_, t)| t.clone()).unwrap_or_default();
            let targets = o.drop_targets();
            s.drop_pick = o.drop_pick.min(targets.len().saturating_sub(1));
            s.drop_targets = targets.into_iter().map(|(_, n)| n).collect();
            s.invite = l.invite.as_ref().filter(|i| i.open(now)).map(|i| format!("{} is starting {}", i.name, event_name(i.event)));
            // What the others type to join: hosting on this PC, this PC's
            // first LAN address (none found: the room, for this PC alone);
            // through a server on another machine, that server's.
            let lan = ctl.server.as_ref().and_then(|(_, urls)| urls.iter().find_map(|u| url_ip(u)));
            let shared = o.config.serve || !ssx3_mods::online::is_local_server(&o.config.server_url());
            s.share = (l.key.is_some() && shared).then(|| o.config.share_code(lan));
        }
        None => {
            // Just started (the resource comes with the frame's commands): connecting.
            s.link = if matches!(step, Step::Connect | Step::Again) && ctl.failed.is_none() { Link::Connecting } else { ctl.failed.clone().map_or(Link::Off, Link::Failed) };
            s.room = config.room.clone();
        }
    }
    s.name = our_name(&config, &career);
    if *status != s {
        *status = s;
    }
}

/// Leaving the room: a goodbye to the others, a round under way left for
/// the free ride (a race together's set aside), the socket closed, and
/// everything the session drew taken down.
fn leave(
    commands: &mut Commands,
    online: &mut Online,
    racing: bool,
    gate: Option<&mut StartGate>,
    leftovers: &Leftovers,
    trails: Option<&mut crate::fx::trail::Trails>,
    sprites: Option<&mut crate::fx::spray::MoreSprites>,
) {
    let now = online.now();
    info!("online: leaving room {}", online.config.room);
    let mut outs = vec![Out { to: To::All, msg: Message::Bye, reliable: true }];
    if (racing || online.in_round.is_some() || online.wc.is_some())
        && let Some(g) = gate
    {
        back_to_free_ride(online, commands, g, now, &mut outs);
    }
    online.send(outs);
    if let Ok(mut s) = online.socket.lock() {
        s.close();
    }
    for (_, g) in online.ghosts.drain() {
        for e in [g.root, g.board, g.tag] {
            commands.entity(e).try_despawn();
        }
    }
    for e in leftovers {
        commands.entity(e).try_despawn();
    }
    if let Some(t) = trails {
        t.more.clear();
    }
    if let Some(s) = sprites {
        s.0.remove("online ghosts");
    }
    commands.remove_resource::<Online>();
    commands.remove_resource::<super::online_hud::OnlineHud>();
    commands.remove_resource::<StartGate>();
    commands.remove_resource::<super::online_fx::GhostFx>();
    commands.remove_resource::<super::online_fx::PuffsToSend>();
}

/// The STUN and TURN servers a run uses, by host only (never the TURN
/// password), and those left out.
fn log_ice(config: &Config) {
    let ice = config.ice();
    for why in &ice.dropped {
        warn!("online: {why}");
    }
    let list = |hosts: &[String]| if hosts.is_empty() { "none".to_string() } else { hosts.join(", ") };
    info!("online: STUN {}; TURN {}", list(&ice.stun_hosts), list(&ice.turn_hosts));
}

/// A socket, where its loop's end is told and what its signaller shares.
type Conn = (Arc<Mutex<WebRtcSocket>>, Arc<Mutex<Option<String>>>, super::online_signal::SharedRef);

/// A socket to the room (`config`'s), its loop on a thread of its own,
/// and where the loop's end is told (why; a loop that ends without an
/// error says so too). The first connection to the signalling server is
/// one try: ours back off ([`net`]); once made, the signaller keeps the
/// socket through the server lost and back (`online_signal`).
fn open_socket(config: &Config) -> Result<Conn, String> {
    let url = config.room_url().unwrap_or_default();
    // The STUN and TURN servers (`docs/online.md`, *Playing over the
    // internet*): one entry, as Matchbox 0.14 takes them.
    let ice = config.ice();
    let ice = RtcIceServerConfig { urls: ice.urls, username: ice.username, credential: ice.credential };
    let signal = super::online_signal::SharedRef::default();
    let (socket, run) = WebRtcSocket::builder(url)
        .ice_server(ice)
        .signaller_builder(Arc::new(super::online_signal::Builder(signal.clone())))
        .add_reliable_channel()
        .add_unreliable_channel()
        .add_unreliable_channel()
        .build();
    let failed = Arc::new(Mutex::new(None));
    let failed_in = failed.clone();
    std::thread::Builder::new()
        .name("online".into())
        .spawn(move || {
            let why = match bevy::tasks::block_on(run) {
                Ok(()) => "the signalling server closed the connection".to_string(),
                Err(e) => e.to_string(),
            };
            if let Ok(mut f) = failed_in.lock() {
                *f = Some(why);
            }
        })
        .map_err(|e| e.to_string())?;
    Ok((Arc::new(Mutex::new(socket)), failed, signal))
}

/// The connection's loop ended (the signalling server gone or unreachable,
/// the network down): every peer gone at once, a race under way left (the
/// others' race goes on, our rider the AI's there), and the next try in a
/// while; once it is due, a new socket (a new peer id: the others take us
/// for the same player by our name, `ssx3_online::lobby`).
fn reconnect(online: &mut Online, together: Option<&mut super::online_race::OnlineRace>, now: f64) {
    if online.lost.is_none() {
        let Some(why) = online.failed.lock().ok().and_then(|f| f.clone()) else { return };
        let was = online.lobby.key.is_some();
        if was {
            online.lobby.disconnected(now);
            online.ids.clear();
            if let Some(race) = together.filter(|r| r.outcome == super::online_race::Outcome::Racing) {
                race.lost(&why);
            }
        }
        let wait = jittered(online.backoff);
        online.backoff = (online.backoff * 2.0).min(RETRY_MOST);
        online.lost = Some((why.clone(), now + wait));
        let what = if was { "lost the connection to the room" } else { "can't reach the signalling server" };
        warn!("online: {what} ({why}): trying again in {:.0} s", wait / 1000.0);
        if was {
            online.say(what);
        }
        return;
    }
    if online.lost.as_ref().is_some_and(|(_, at)| now >= *at) {
        online.tries += 1;
        info!("online: connecting again to {} (try {})", online.config.server_url(), online.tries);
        match open_socket(&online.config) {
            Ok((socket, failed, signal)) => {
                (online.socket, online.failed, online.signal, online.lost) = (socket, failed, signal, None);
            }
            Err(e) => {
                let wait = jittered(online.backoff);
                online.backoff = (online.backoff * 2.0).min(RETRY_MOST);
                online.lost = Some((e, now + wait));
            }
        }
    }
}

/// A wait before trying again, up to half as long again at random: players
/// cut off together (the signalling server gone) come back apart. Two
/// joining the server within the same moment could fail to meet (seen with
/// Matchbox's full mesh: each had the third player, not the other).
fn jittered(wait: f64) -> f64 {
    wait * (1.0 + f64::from(rand::random_seed() % 1000) / 2000.0)
}

/// What changes a tick besides the game's data: the gameplay mods on (but
/// this one, and `unlocks`, whose grants are the career's, which a race
/// together sets aside as it loads) and their options. Players racing
/// together must share it.
fn sim_hash(args: &Args) -> u64 {
    let mut h = ssx3_race::checksum::Fnv::default();
    for m in args.mods.gameplay().filter(|&m| m != super::Mod::Online && m != super::Mod::Unlocks) {
        h.debug(&m.name());
        for o in m.options() {
            h.debug(&o.key);
            // Each option by its kind: a text's string, else its number
            // (`text` panics on a number, `carve.downhill_grip`).
            match o.kind {
                ssx3_mods::OptionKind::Text { .. } => h.debug(&args.mod_options.text(m, o.key)),
                _ => h.f32(args.mod_options.get(m, o.key)),
            }
        }
    }
    h.0
}

/// A tool's popup key ([`Online::press`]): pressed after the input gate
/// (so an unfocused window's game sees it too), released the next frame.
fn press(mut online: ResMut<Online>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    let now = online.now();
    if online.press.is_none()
        && let Some(last) = online.punching
        && now - last >= 400.0
    {
        online.punching = Some(now);
        online.press = Some((KeyCode::KeyE, false));
    }
    match online.press {
        Some((k, false)) => {
            keys.press(k);
            online.press = Some((k, true));
        }
        Some((k, true)) => {
            keys.release(k);
            online.press = None;
        }
        None => {}
    }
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
fn net(mut online: ResMut<Online>, mut together: Option<ResMut<super::online_race::OnlineRace>>) {
    let online = &mut *online;
    let now = online.now();
    reconnect(online, together.as_deref_mut(), now);
    if online.lost.is_some() {
        return;
    }
    let mut outs = Vec::new();
    let mut got = Vec::new();
    {
        let Ok(mut socket) = online.socket.lock() else { return };
        if online.lobby.key.is_none()
            && let Some(id) = socket.id()
        {
            online.lobby.connected(key_of(id), now);
            info!("online: connected to the room as peer {id}{}", if online.tries > 0 { " (again)" } else { "" });
            if online.tries > 0 {
                online.said = Some((now, "connected to the room again".into()));
            }
            (online.backoff, online.ever) = (RETRY_FIRST, true);
        }
        if let Ok(changes) = socket.try_update_peers() {
            for (id, state) in changes {
                let k = key_of(id);
                match state {
                    PeerState::Connected => {
                        online.ids.insert(k, id);
                        if let Ok(mut s) = online.signal.lock() {
                            s.live.insert(id);
                        }
                        // Direct or through the TURN relay can't be told:
                        // Matchbox 0.14 keeps the peer connection (and the
                        // candidate pair it chose) to itself.
                        info!("online: peer {id} connected (direct or relayed: Matchbox doesn't tell)");
                        outs.extend(online.lobby.joined(k, now));
                    }
                    PeerState::Disconnected => {
                        online.ids.remove(&k);
                        if let Ok(mut s) = online.signal.lock() {
                            s.live.remove(&id);
                        }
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
        if together.as_deref().is_none_or(|r| r.outcome != super::online_race::Outcome::Racing)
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
    // The signalling server lost (or back) while the socket goes on: the
    // players here stay linked, only newcomers wait for it.
    let signal_lost = online.signal.lock().is_ok_and(|s| s.lost.is_some());
    if signal_lost != online.signal_lost {
        online.signal_lost = signal_lost;
        online.say(if signal_lost { "the signalling server was lost: the players here stay connected" } else { "the signalling server is back: new players can join" });
    }
    // The lobby's news in the log too.
    for (t, n) in &online.lobby.notices {
        if *t > online.logged {
            info!("online: news: {n}");
        }
    }
    online.logged = online.lobby.notices.back().map_or(online.logged, |n| n.0.max(online.logged));
    // Players back under a new peer id: the host gives one through in a
    // World Circuit event its seat in the next heat.
    for (old, new) in std::mem::take(&mut online.lobby.rejoins) {
        let name = online.lobby.peers.get(&new).map_or("?", |p| p.name()).to_string();
        info!("online: {name} is back (peer {old:x} now {new:x})");
        if let Some(room) = online.room.as_mut()
            && room.rejoined(old, new)
        {
            info!("online: {name} has its seat in {}'s heats back (heat {} on, if through)", event_name(room.event), room.heat + 1);
        }
        // Its rider in the race under way to give back, if we ride in it:
        // by the race's server ([`serves`]), once its rider is the AI's.
        if let Some(race) = together.as_deref().filter(|r| r.outcome == super::online_race::Outcome::Racing && !r.following())
            && let Some(slot) = race.spec.seats.iter().position(|&k| k == old)
        {
            info!("online: {name} was slot {} of the race under way: its rider to give back", slot + 1);
            online.retakes.push((new, slot));
        }
    }
    race_links(online, together.as_deref_mut(), &mut outs);
    // The host gone and the room ours now (or an invitation's starter gone
    // and its round ours: `Lobby::runs_round`): a World Circuit event under
    // way taken over from its heat's start (the next heat ours to start).
    let hosting = online.lobby.runs_round();
    if hosting && !online.was_hosting && online.room.is_none() && online.lobby.key.is_some()
        && let Some(r) = online.lobby.round.as_ref()
        && let Some(room) = r.race.as_ref().and_then(|spec| ssx3_online::circuit::RoomEvent::of(r.event, spec))
    {
        info!("online: we host the room now: {}'s heat {} taken over", event_name(room.event), room.heat);
        online.room = Some(room);
    }
    if !hosting {
        online.room = None;
    }
    online.was_hosting = hosting;
    online.send(outs);
}

/// A race together's links besides its session (`online_race`, *Taking a
/// rider back*): the host's word to a player back to follow the race and
/// the pads it sends it, a follower's word that it has caught up, the
/// handover the host names then, and the pads and handovers heard.
fn race_links(online: &mut Online, mut together: Option<&mut super::online_race::OnlineRace>, outs: &mut Vec<Out>) {
    // The pads go on to the followers after the race is over here (up to
    // its last tick).
    if let Some(race) = together.as_deref_mut() {
        for (key, msg) in race.pads_out() {
            outs.push(Out::to(key, msg));
        }
    }
    let Some(race) = together.filter(|r| r.outcome == super::online_race::Outcome::Racing) else {
        online.retakes.clear();
        online.lobby.caught_up.clear();
        online.lobby.handovers.clear();
        online.lobby.handover_acks.clear();
        online.lobby.handover_gos.clear();
        online.lobby.state_asks.clear();
        online.lobby.state_chunks.clear();
        online.proposal = None;
        // A race to follow told of but not set up yet: its pads kept.
        let round = online.lobby.round.as_ref().filter(|r| r.joined).map(|r| r.number);
        online.lobby.pads.retain(|p| Some(p.0) == round);
        return;
    };
    // The start's check (`online_race`, *Starting together*): our race's
    // start sums to every other seated player, theirs to our race (those
    // of a round still to come kept).
    if let Some(sums) = race.start_out.take() {
        for &key in race.spec.seats.iter().filter(|&&k| Some(k) != online.lobby.key) {
            outs.push(Out::to(key, Message::StartSum { round: race.round, sums: sums.clone() }));
        }
    }
    online.lobby.start_sums.retain(|s| s.1 >= race.round);
    let round = race.round;
    let heard: Vec<_> = online.lobby.start_sums.extract_if(.., |s| s.1 == round).collect();
    for (key, _, sums) in heard {
        if let Some(slot) = race.spec.seats.iter().position(|&k| k == key) {
            race.start_in(slot, sums);
        }
    }
    // The race's server: a player back told to follow once its rider is
    // the AI's (GGRS's timeout may come after it is back).
    let serving = serves(online, race);
    let mut waiting = Vec::new();
    for (key, slot) in std::mem::take(&mut online.retakes) {
        if !online.lobby.peers.contains_key(&key) {
            continue;
        }
        if !race.handed(slot) {
            waiting.push((key, slot));
            continue;
        }
        let name = online.lobby.peers.get(&key).map_or("?", |p| p.name()).to_string();
        if !serving {
            info!("online: {name} takes their rider back, served by another player of the race");
            continue;
        }
        let seats = race.seats.riders.iter().map(|s| ssx3_online::msg::SeatInfo { name: s.name.clone(), rider: s.rider.clone(), worn: s.worn.clone() }).collect();
        outs.push(Out::to(key, Message::Retake { round: race.round, event: race.event, slot: slot as u8, spec: race.spec.clone(), seats }));
        race.add_feed(key, slot);
        online.say(format!("{name} takes their rider back: we serve them the race"));
    }
    online.retakes = waiting;
    // A follower's ask: the race's state (or the pads from tick 0).
    // One from a player we don't serve yet (its server left the room and
    // it asks us next, `next_server`): served too, if its slot's rider is
    // the AI's here (any player riding the race can serve it).
    for (key, round, slot, state) in std::mem::take(&mut online.lobby.state_asks) {
        if round != race.round || race.following() {
            continue;
        }
        let slot = usize::from(slot);
        if race.feed_slot(key).is_none() && race.handed(slot) {
            let name = online.lobby.peers.get(&key).map_or("?", |p| p.name()).to_string();
            info!("online: {name} asks us for the race's state (slot {}): we serve them now", slot + 1);
            online.say(format!("{name} takes their rider back: we serve them the race now"));
            race.add_feed(key, slot);
        }
        race.state_asked(key, state);
    }
    // A handover whose server left before it said it holds: dropped (the
    // next server proposes another).
    let here: std::collections::BTreeSet<PeerKey> = online.lobby.peers.keys().copied().collect();
    race.drop_orphan_handover(|k| here.contains(&k));
    // A follower caught up: the server proposes the handover's tick to the
    // race's players.
    for (key, round, tick) in std::mem::take(&mut online.lobby.caught_up) {
        let Some(slot) = race.feed_slot(key).filter(|_| round == race.round && !race.handing_over() && online.proposal.is_none()) else { continue };
        propose(online, race, (key, slot), tick as i32, 0, outs);
    }
    handover_answers(online, race, outs);
    // The race we follow: the server's pads and state, our ask, our word
    // that we have caught up.
    for (round, from, data) in std::mem::take(&mut online.lobby.pads) {
        if round == race.round && race.following() {
            race.pads_in(from, &data);
        }
    }
    for (round, tick, total, offset, data) in std::mem::take(&mut online.lobby.state_chunks) {
        if round == race.round {
            race.state_in(tick, total, offset, &data);
        }
    }
    // Our server gone from the room: the next one (`next_server`) serves
    // us, the transfer begun again.
    if race.following()
        && let Some(server) = race.server
        && !online.lobby.peers.contains_key(&server)
        && let Some(next) = next_server(online, race)
    {
        race.server_gone(next);
    }
    if let Some(server) = race.server {
        if let Some(state) = race.state_ask.take() {
            outs.push(Out::to(server, Message::StateAsk { round: race.round, slot: race.seats.me as u8, state }));
        }
        if let Some(tick) = race.caught_up.take() {
            outs.push(Out::to(server, Message::CaughtUp { round: race.round, tick: tick as u32 }));
        }
    }
    // A handover proposed to us: the new session's slots by peer (ours
    // none); our answer, whether we can begin there.
    for h in std::mem::take(&mut online.lobby.handovers) {
        if h.round != race.round {
            continue;
        }
        let me = online.lobby.key;
        let slots: Option<Vec<(usize, Option<PeerId>)>> = h.slots.iter().map(|&(k, key)| if Some(key) == me { Some((usize::from(k), None)) } else { online.ids.get(&key).map(|&p| (usize::from(k), Some(p))) }).collect();
        let ok = match slots {
            Some(slots) => race.schedule_handover(h.at as i32, h.generation, slots, Some(h.from)),
            None => {
                warn!("online: a handover names a player we aren't linked to: refused");
                false
            }
        };
        outs.push(Out::to(h.from, Message::HandoverAck { round: h.round, generation: h.generation, ok }));
    }
}

/// Whether we serve the race's players back (`docs/online.md`, *Taking a
/// rider back*): the host if it rides in the race's session, else the
/// player of it with the smallest peer id. Every machine of the race
/// knows its session's slots alike.
fn serves(online: &Online, race: &super::online_race::OnlineRace) -> bool {
    let Some(me) = online.lobby.key else { return false };
    if race.following() {
        return false;
    }
    let live: Vec<PeerKey> = race.live_slots().into_iter().filter_map(|k| race.spec.seats.get(k).copied()).collect();
    let host = match online.lobby.host() {
        Some(Host::Me) => Some(me),
        Some(Host::Peer(k)) => Some(k),
        None => None,
    };
    let server = host.filter(|h| live.contains(h)).or_else(|| live.iter().copied().min());
    server == Some(me)
}

/// Following, our server gone: the next to ask, by the rule the riders
/// choose a server by ([`serves`]): the host if it rides the race, else
/// the race's player with the smallest peer id, of those still in the
/// room (none: wait for one).
fn next_server(online: &Online, race: &super::online_race::OnlineRace) -> Option<PeerKey> {
    let me = online.lobby.key?;
    let live: Vec<PeerKey> = race.spec.seats.iter().copied().filter(|&k| k != me && online.lobby.peers.contains_key(&k)).collect();
    let host = match online.lobby.host() {
        Some(Host::Peer(k)) => Some(k),
        _ => None,
    };
    host.filter(|h| live.contains(h)).or_else(|| live.iter().copied().min())
}

/// A handover proposed by us, the race's server: its round, generation,
/// tick and slots (each slot's peer), whom we wait to hear from and since
/// when (our clock, ms), and the follower it is for (its peer, slot).
struct Proposal {
    round: u32,
    generation: u8,
    slots: Vec<(u8, PeerKey)>,
    waiting: Vec<PeerKey>,
    since: f64,
    follower: (PeerKey, usize),
}

/// How long the race's server waits for the answers to a handover (ms),
/// before calling it off and proposing another.
const HANDOVER_ANSWERS: f64 = 1_500.0;

/// The race's server proposes a handover for the follower `key` (slot
/// `slot`, caught up at `tick`): a tick [`HANDOVER_LEAD`] ahead of the race
/// and of the follower, a new session among the slots now in the race and
/// the follower's, to every player of it; it holds once each has answered
/// yes ([`handover_answers`]).
fn propose(online: &mut Online, race: &mut super::online_race::OnlineRace, (key, slot): (PeerKey, usize), tick: i32, at_least: u8, outs: &mut Vec<Out>) {
    let Some(me) = online.lobby.key else { return };
    let at = race.tick_now().max(tick) + HANDOVER_LEAD;
    // (A slot whose player has left the room, its session's timeout not
    // in yet, isn't in the new session: its rider the AI's from there on
    // every machine alike.)
    let mut slots: Vec<(u8, PeerKey)> = race.live_slots().into_iter().filter(|&k| k != slot).filter_map(|k| Some((k as u8, if k == race.seats.me { me } else { key_of(race.peer(k)?) }))).filter(|&(_, k)| k == me || online.lobby.peers.contains_key(&k)).collect();
    slots.push((slot as u8, key));
    slots.sort_unstable();
    let generation = (race.generation() + 1).max(at_least);
    let ours: Option<Vec<(usize, Option<PeerId>)>> = slots.iter().map(|&(k, p)| if p == me { Some((usize::from(k), None)) } else { online.ids.get(&p).map(|&id| (usize::from(k), Some(id))) }).collect();
    let Some(ours) = ours else { return };
    if !race.schedule_handover(at, generation, ours, None) {
        return;
    }
    info!("online: proposing the race's session begin again at tick {at} (generation {generation}) among slots {:?}", slots.iter().map(|s| s.0).collect::<Vec<_>>());
    let waiting: Vec<PeerKey> = slots.iter().map(|s| s.1).filter(|&k| k != me).collect();
    for &k in &waiting {
        outs.push(Out::to(k, Message::Handover { round: race.round, at: at as u32, generation, slots: slots.clone() }));
    }
    online.proposal = Some(Proposal { round: race.round, generation, slots, waiting, since: online.now(), follower: (key, slot) });
}

/// The answers to the handover we proposed: every player yes, it holds
/// (our word to the room, the new seats with it); one no, or one not heard
/// in time, it is off and another is proposed. Our word on a handover
/// proposed to us, as the server gives it.
fn handover_answers(online: &mut Online, race: &mut super::online_race::OnlineRace, outs: &mut Vec<Out>) {
    let now = online.now();
    let mut refused = false;
    for (key, round, generation, ok) in std::mem::take(&mut online.lobby.handover_acks) {
        let Some(p) = online.proposal.as_mut().filter(|p| p.round == round && p.generation == generation) else { continue };
        if ok {
            p.waiting.retain(|&k| k != key);
        } else {
            refused = true;
        }
    }
    if let Some(p) = online.proposal.take().filter(|p| p.round == race.round) {
        let late = now - p.since > HANDOVER_ANSWERS;
        if refused || (late && !p.waiting.is_empty()) {
            info!("online: the handover at generation {} is off ({}): proposing another", p.generation, if refused { "a player is past its tick" } else { "not every player answered" });
            race.confirm_handover(p.generation, false);
            for &(_, k) in &p.slots {
                if Some(k) != online.lobby.key {
                    outs.push(Out::to(k, Message::HandoverGo { round: p.round, generation: p.generation, go: false, slots: p.slots.clone() }));
                }
            }
            let tick = race.tick_now();
            propose(online, race, p.follower, tick, p.generation + 1, outs);
        } else if p.waiting.is_empty() {
            info!("online: every player of the race said yes: the handover at generation {} holds", p.generation);
            race.confirm_handover(p.generation, true);
            outs.push(Out::all(Message::HandoverGo { round: p.round, generation: p.generation, go: true, slots: p.slots.clone() }));
            online.lobby.reseat(&p.slots);
            for &(k, key) in &p.slots {
                if let Some(seat) = race.spec.seats.get_mut(usize::from(k)) {
                    *seat = key;
                }
            }
        } else {
            online.proposal = Some(p);
        }
    }
    // The server's word on a handover proposed to us.
    for (round, generation, go) in std::mem::take(&mut online.lobby.handover_gos) {
        if round != race.round {
            continue;
        }
        race.confirm_handover(generation, go);
        if go
            && let Some(slots) = online.lobby.round.as_ref().and_then(|r| r.race.as_ref()).map(|s| s.seats.clone())
        {
            // The lobby reseated the round with the word: the race's seats
            // with it.
            for (k, key) in slots.into_iter().enumerate() {
                if let Some(seat) = race.spec.seats.get_mut(k) {
                    *seat = key;
                }
            }
        }
    }
}

/// While a replay plays (the loop behind the results screens, the
/// results' Replay), the digits 7–0 are the replay camera's
/// (`crate::mods::camera`: 0 steps the camera, 8 and 9 the rider; 7 kept
/// free with them): the lobby's 8 and the online panel's 7 act only
/// outside one.
pub(crate) fn replay_digits(replay: Option<&crate::game_replay::GameReplay>) -> bool {
    replay.is_some_and(|r| r.replay.playing())
}

/// The lobby's keys (5 ready, 6 the host's next event, 8 World Circuit's
/// pick outside a replay, / the host's start; the online panel's 7,
/// `super::online_view`) and `SSX3_ONLINE_KEYS`'s script.
fn keys(mut online: ResMut<Online>, keys: Res<ButtonInput<KeyCode>>, career: Res<crate::save::Career>, replay: Option<Res<crate::game_replay::GameReplay>>, shown: Option<Res<super::online_hud::OnlineHud>>) {
    let popup_up = shown.as_deref().is_some_and(super::online_hud::OnlineHud::popup_up);
    let now = online.now();
    // The Online tab's (`control`), then the keys'.
    let mut asked = std::mem::take(&mut online.asked);
    if keys.just_pressed(KeyCode::Digit8) && !replay_digits(replay.as_deref()) {
        asked.push("circuit".to_string());
    }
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
    // 9: drop near the next player (outside a replay playing).
    if keys.just_pressed(KeyCode::Digit9) && !replay_digits(replay.as_deref()) {
        let n = online.lobby.accepted().count().max(1);
        online.drop_pick = (online.drop_pick + 1) % n;
        asked.push("drop".into());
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
        // An answer waits for its invitation; a drop for its player's news.
        let waits = match a.as_str() {
            // (`accept=<s>`: that long after it shows.)
            x if x.starts_with("accept") || x.starts_with("decline") => {
                let after = x.split_once('=').and_then(|(_, s)| s.parse::<f64>().ok()).unwrap_or(0.0) * 1000.0;
                !online.lobby.invite.as_ref().is_some_and(|i| i.open(now) && ssx3_online::invite::INVITE_FOR - (i.until - now) >= after)
            }
            d if d.starts_with("drop=") => !online.free_now || online.dropping.is_some() || !online.lobby.accepted().any(|(_, p)| p.name().eq_ignore_ascii_case(&d[5..]) && p.timeline.newest().is_some_and(|s| s.shown) && p.activity == Activity::FreeRide),
            // (`popup=yes|no[=<s>]`: the key pressed once the popup is up,
            // that long after the invitation shows.)
            x if x.starts_with("popup=") => {
                let after = x[6..].split_once('=').and_then(|(_, s)| s.parse::<f64>().ok()).unwrap_or(0.0) * 1000.0;
                !popup_up || !online.lobby.invite.as_ref().is_some_and(|i| i.open(now) && ssx3_online::invite::INVITE_FOR - (i.until - now) >= after)
            }
            // The online map's: each waits for what it is about.
            m if m.starts_with("map") => super::online_map::script_waits(&online, m, now),
            _ => false,
        };
        if waits && now < (t + 120.0) * 1000.0 {
            online.script.insert(0, (t + 0.5, a));
            online.script.sort_by(|x, y| x.0.total_cmp(&y.0));
            break;
        }
        asked.push(a);
    }
    for a in asked {
        let result: Result<Vec<Out>, String> = match a.as_str() {
            x if x.starts_with("accept") || x.starts_with("decline") => {
                online.answer = Some(x.starts_with("accept"));
                Ok(Vec::new())
            }
            x if x.starts_with("popup=") => {
                online.press = Some((if x.starts_with("popup=yes") { KeyCode::Enter } else { KeyCode::Backspace }, false));
                Ok(Vec::new())
            }
            "punch" => {
                online.punching = Some(0.0);
                Ok(Vec::new())
            }
            "drop" => {
                let targets = online.drop_targets();
                match targets.get(online.drop_pick.min(targets.len().saturating_sub(1))) {
                    Some(&(k, _)) => {
                        online.drop_ask = Some(k);
                        Ok(Vec::new())
                    }
                    None => Err("nobody to drop near".into()),
                }
            }
            d if d.starts_with("drop=") => {
                let key = online.lobby.accepted().find(|(_, p)| p.name().eq_ignore_ascii_case(&d[5..])).map(|(k, _)| k);
                match key {
                    Some(k) => {
                        online.drop_ask = Some(k);
                        Ok(Vec::new())
                    }
                    None => Err(format!("no player {}", &d[5..])),
                }
            }
            "ready" => Ok(online.lobby.set_ready(true, now)),
            "unready" => Ok(online.lobby.set_ready(false, now)),
            "circuit" => {
                let (pick, on) = (online.lobby.pick, !online.lobby.circuit);
                online.lobby.pick_circuit(pick, on)
            }
            "start" if online.lobby.circuit && online.lobby.pick.is_some_and(ssx3_online::lobby::race_event) => start_circuit(&mut online, &career, now),
            "start" if online.lobby.pick.is_some_and(ssx3_online::lobby::race_event) => {
                // A race's set-up: its random numbers, the session's settings.
                let seed = ssx3_rider::rand::Rand::seeded(rand::random_seed()).x;
                let (delay, rollback) = (online.config.input_delay, online.config.rollback);
                online.lobby.start_race(now, seed, delay, rollback)
            }
            "start" => online.lobby.start(now).inspect_err(|_| {
                // Retried by the script while it is still due.
            }),
            pick if pick.starts_with("pick=") || pick.starts_with("wc=") => {
                let (code, circuit) = match pick.strip_prefix("wc=") {
                    Some(c) => (c, true),
                    None => (&pick[5..], false),
                };
                match ssx3_hud::eventselect::EVENTS.iter().position(|e| e.1.eq_ignore_ascii_case(code)) {
                    Some(k) => online.lobby.pick_circuit(Some(k as u8), circuit),
                    None => Err(format!("no event {code}")),
                }
            }
            m if m.starts_with("map") => {
                online.map_script.push(m.to_string());
                Ok(Vec::new())
            }
            other => Err(format!("unknown action {other:?}")),
        };
        match result {
            Ok(outs) => {
                if a == "start" {
                    let event = online.lobby.round.as_ref().map_or(0, |r| r.event);
                    let out = online.lobby.left_out();
                    let without = if out.is_empty() || !online.lobby.circuit { String::new() } else { format!(" ({} watching: not open in their careers)", out.join(", ")) };
                    let wc = if online.lobby.circuit { " in World Circuit" } else { "" };
                    online.say(format!("starting {}{wc} for everyone{without}", event_name(event)));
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

/// The round before `pick` (the Online tab's Left), wrapping; the last
/// without one.
fn prev_event(pick: Option<u8>) -> u8 {
    match pick {
        Some(e) if (1..=13).contains(&e) => e - 1,
        _ => 13,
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
pub(crate) fn event_name(event: u8) -> String {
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

/// The race set up for `event` as Quick Play's or World Circuit's
/// (`circuit`: its heats, its medal and prize, as `--circuit` races it):
/// the player's rider (`rider`: as last ridden, not `--rider`'s), one
/// human, on the event's course.
fn event_setup(args: &Args, event: u8, circuit: bool, rider: &str) -> crate::mode::RaceSetup {
    let mut a = args.clone();
    (a.event, a.event_type, a.ride, a.circuit, a.players) = (Some(event), None, None, circuit, 1);
    a.rider = Some(rider.to_string());
    crate::mode::RaceSetup::from_args(&a)
}

/// A race together's set-up, the same on every machine: Quick Play's race
/// (or a World Circuit heat's) for slot 0's rider (whose character its
/// seating draws by), no rules, the host's random numbers.
fn race_setup(args: &Args, event: u8, spec: &ssx3_online::msg::RaceSpec, host_rider: &str) -> crate::mode::RaceSetup {
    let mut a = args.clone();
    (a.event, a.event_type, a.ride, a.circuit, a.players) = (Some(event), None, None, spec.circuit.is_some(), 1);
    a.rider = Some(host_rider.to_string());
    a.rules = ssx3_rider::rules::Rules::default();
    // Nothing of this machine's own command line that the set-up reads
    // (player 2's rider, a trace's players): the race is the host's alone.
    (a.rider2, a.trace) = (None, None);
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
        if key == me {
            mine = Some(k);
            peers.push(None);
        } else {
            peers.push(Some(*online.ids.get(&key)?));
            online.lobby.peers.get(&key)?.hello.as_ref()?;
        }
        // The seat's player as the host set the race up (the same on every
        // machine, whatever hello reached this one since); our own view only
        // from a host that sent none.
        let look = spec.looks.get(k).cloned().unwrap_or_else(|| online.lobby.seat_info(key));
        let rider = rider_name(&look.rider).unwrap_or_else(|| "zoe".into());
        riders.push(super::online_race::Seat { name: look.name, rider, worn: look.worn });
    }
    // A World Circuit heat: the room's AI riders after the players.
    let circuit = spec.circuit.as_ref().map(|c| super::online_race::HeatSeats { heat: c.heat, ai: c.ai.iter().map(|&(ch, o)| crate::ride::seat_name(i32::from(ch), i32::from(o))).collect() });
    Some((super::online_race::Seats { riders, me: mine?, circuit }, peers))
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
    mut hud: Option<ResMut<crate::ui::hud::GameHud>>,
    setup: Option<Res<crate::mode::RaceSetup>>,
    state: Res<State<crate::mode::AppState>>,
    epoch: Res<crate::mode::RaceEpoch>,
    mut gate: ResMut<StartGate>,
    leaving: Option<Res<crate::mode::RaceLeave>>,
    online_race: Option<Res<super::online_race::OnlineRace>>,
    (mut career, mut clock): (ResMut<crate::save::Career>, ResMut<crate::rand_clock::RandClock>),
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
    // The host's word to take our rider back in the race under way: the
    // race set up as it was and followed from its first tick
    // (`online_race`, *Taking a rider back*).
    if racing
        && leaving.is_none()
        && let Some(t) = online.lobby.retake.take()
    {
        let riders: Vec<super::online_race::Seat> = t.seats.iter().map(|s| super::online_race::Seat { name: s.name.clone(), rider: rider_name(&s.rider).unwrap_or_else(|| "zoe".into()), worn: s.worn.clone() }).collect();
        let circuit = t.spec.circuit.as_ref().map(|c| super::online_race::HeatSeats { heat: c.heat, ai: c.ai.iter().map(|&(ch, o)| crate::ride::seat_name(i32::from(ch), i32::from(o))).collect() });
        if t.slot < riders.len() {
            info!("online: taking our rider back in round {} ({}), slot {}: following the race from its first tick", t.round, event_name(t.event), t.slot);
            let seats = super::online_race::Seats { riders, me: t.slot, circuit };
            let setup = race_setup(&args, t.event, &t.spec, &seats.riders[0].rider);
            *gate = StartGate { hold: false, go: true, race: true, slot: t.slot, ..default() };
            if let Some(c) = &t.spec.circuit
                && online.wc.as_ref().is_none_or(|w| w.event != t.event || w.mine.heat() != i32::from(c.heat))
            {
                online.wc = Some(CircuitRun { event: t.event, mine: ssx3_online::circuit::MyHeats::at_heat(circuit_seat(&online.lobby.me.hello.rider, t.event), c.heat) });
            }
            online.own_heat = None;
            let mut race = super::online_race::OnlineRace::follow(t.round, t.event, t.spec, seats, now, online.socket.clone(), t.from);
            race.data_hash = online.lobby.me.hello.data_hash;
            super::online_race::enter(&mut commands, race, setup);
            online.in_round = Some((t.round, epoch.0));
            online.results_at = None;
            outs.extend(online.lobby.set_activity(Activity::Loading { event: t.event, round: t.round }, now));
            online.send(outs);
            return;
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
        online.results_at = None;
        // Watching: not seated (out of a World Circuit event), or the
        // event not open in our career; our free ride goes on.
        if !r.joined {
            let why = watch_reason(online, &career, r);
            online.say(why);
            online.in_round = Some((r.number, epoch.0));
            if online.wc.as_ref().is_some_and(|w| w.event == r.event && !w.mine.through()) {
                online.wc = None;
            }
            online.send(outs);
            return;
        }
        // From the free ride: back there after the round
        // (`super::online_invite`, a drop back), not from a heat's next.
        if online.return_to.is_none() && online.in_round.is_none() {
            online.return_to = online.entry_spot.take().or(online.last_free);
        }
        online.dropping = None;
        info!("online: round {} - {}{} starts in {:.1} s; loading it", r.number, event_name(r.event), if r.circuit { " (World Circuit)" } else { "" }, (r.at - now) / 1000.0);
        match &r.race {
            // A race together: every machine sets up the same race.
            Some(spec) => match race_seats(online, spec) {
                Some((seats, peers)) => {
                    info!("online: racing in slot {} of {}: {}", seats.me, seats.riders.len(), seats.riders.iter().map(|s| format!("{} ({})", s.name, s.rider)).collect::<Vec<_>>().join(", "));
                    let setup = race_setup(&args, r.event, spec, &seats.riders[0].rider);
                    *gate = StartGate { hold: false, go: true, race: true, slot: seats.me, ..default() };
                    online.own_heat = None;
                    // A World Circuit heat: our own handler at it (the
                    // qualifier's new, a later heat's the next we're
                    // through to).
                    if let Some(c) = &spec.circuit {
                        match &mut online.wc {
                            Some(w) if w.event == r.event && c.heat > 1 && w.mine.heat() + 1 == i32::from(c.heat) && w.mine.through() => w.mine.next_heat(),
                            // The qualifier; or our seat back in a later
                            // heat after our game or connection was lost
                            // (`docs/online.md`, *Reconnecting*).
                            _ => {
                                if c.heat > 1 {
                                    info!("online: back in {} for heat {}", event_name(r.event), c.heat);
                                }
                                online.wc = Some(CircuitRun { event: r.event, mine: ssx3_online::circuit::MyHeats::at_heat(circuit_seat(&online.lobby.me.hello.rider, r.event), c.heat) });
                            }
                        }
                        let mine = online.wc.as_ref().map_or(0, |w| w.mine.heat());
                        if mine != i32::from(c.heat) {
                            warn!("online: World Circuit heat {} raced, our handler's at {mine}", c.heat);
                        }
                        info!("online: World Circuit heat {} of {}; AI {:?}", c.heat, event_name(r.event), seats.circuit.as_ref().map(|s| &s.ai));
                    }
                    let mut race = super::online_race::OnlineRace::new(r.number, r.event, spec.clone(), seats, r.at, now, online.socket.clone(), peers);
                    race.data_hash = online.lobby.me.hello.data_hash;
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
                commands.insert_resource(event_setup(&args, r.event, r.circuit, &online.lobby.me.hello.rider));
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
                    let (times, order) = ride.as_deref().map(|x| heat_times(results, &x.race)).unwrap_or_default();
                    let place = order.iter().position(|&k| usize::from(k) == me).map(|p| p as u8);
                    // A World Circuit heat: recorded in our career as a
                    // solo player's heat (the confirmed results; our slot
                    // as the player's).
                    let mut recorded = String::new();
                    if r.circuit
                        && let Some(w) = online.wc.as_mut().filter(|w| w.event == r.event)
                        && let (Some(x), Some(hud)) = (ride.as_deref(), hud.as_deref_mut())
                        && let Some(you) = x.race.racers.get(me)
                    {
                        let name = hud.flow.overlays.info.slot_name(&hud.strings, me);
                        let character = you.board.character;
                        let medal = record_heat(&mut career, &name, character, r.event, &mut w.mine, &times, me, &mut || clock.draw());
                        hud.flow.overlays.info.medal = medal;
                        if let Some(c) = career.map_career(character) {
                            hud.flow.overlays.career = c;
                        }
                        let h = &w.mine.handler;
                        recorded = format!("heat {} place {} through {:?} done {} medal {medal:?} money {}", h.heat, h.places[0] + 1, h.through, h.done, career.money(character));
                        info!("online: World Circuit {}: {recorded}", event_name(r.event));
                        // The final: the finish's screens, the podium and
                        // the career's results are this machine's own now
                        // (our slot's place and medal), before the free
                        // ride.
                        hud.flow.overlays.info.player = me;
                        gate.own = true;
                        if w.mine.done().is_some() {
                            (online.final_at, online.final_screen) = (Some(now), None);
                            info!("online: the final's results in: the finish, the podium and our results screen, then the free ride");
                        } else {
                            // A heat before the final: our results screen
                            // (the standings, its one item Next Heat or Go
                            // To Map), its Continue ours to take.
                            (gate.heat, gate.continued) = (true, false);
                            hud.flow.overlays.one_item_standings = true;
                            let through = w.mine.through();
                            online.own_heat = Some(OwnHeat { event: r.event, round: r.number, through, at: now, screen: None, sent: None });
                            info!("online: heat {} results in: our results screen ({})", h.heat, if through { "through: Next Heat" } else { "out: Go To Map" });
                        }
                    }
                    if let Some(path) = std::env::var_os("SSX3_ONLINE_RESULTS") {
                        let lines: Vec<String> = results.iter().enumerate().map(|(place, &(k, t, projected))| format!("{} {k} {t:.4} {}", place + 1, if projected { "projected" } else { "finished" })).collect();
                        let stats = race.stats().map_or(String::new(), |s| s.to_string());
                        let text = format!("round {} event {} slot {me}\n{}\n# {stats}\n{}", r.number, r.event, lines.join("\n"), if recorded.is_empty() { String::new() } else { format!("# career: {recorded}\n") });
                        if r.circuit {
                            use std::io::Write;
                            let _ = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| f.write_all(text.as_bytes()));
                        } else {
                            let _ = std::fs::write(path, text);
                        }
                    }
                    outs.extend(online.lobby.submit_heat(-ticks, dnf, place, order, now));
                    outs.extend(online.lobby.set_activity(Activity::Done { event: r.event, round: r.number }, now));
                }
                super::online_race::Outcome::Failed(why) if !matches!(online.lobby.activity, Activity::Done { .. }) => {
                    online.say(why.clone());
                    outs.extend(online.lobby.submit(i32::MIN + 1, true, now));
                    outs.extend(online.lobby.set_activity(Activity::Done { event: r.event, round: r.number }, now));
                }
                _ => {}
            }
        } else if in_event && r.joined && r.race.is_some() && (online.unsessioned == Some(r.number) || matches!(online.lobby.activity, Activity::Loading { round, .. } | Activity::Running { round, .. } if round == r.number)) {
            // A race together loaded with no session here (an entry that
            // didn't come through `online_race::enter`): never run as our
            // own race on our own clock. Its start screen stays held, and
            // we're out of the round (a DNF).
            *gate = StartGate { hold: true, go: false, ..default() };
            if online.unsessioned != Some(r.number) {
                debug_assert!(false, "a race together loaded without its session: enter it through online_race::enter");
                online.unsessioned = Some(r.number);
                error!("online: round {} is a race together but this machine has no session for it: held, not raced alone", r.number);
                online.say("this race together has no session here: it isn't raced alone".to_string());
                outs.extend(online.lobby.submit(i32::MIN + 1, true, now));
                outs.extend(online.lobby.set_activity(Activity::Done { event: r.event, round: r.number }, now));
            }
        } else if in_event && r.joined {
            let go = now >= r.at;
            *gate = StartGate { hold: !go, go, ..default() };
            if go && hud.as_ref().is_some_and(|h| h.flow.state > 2) && matches!(online.lobby.activity, Activity::Loading { .. }) {
                info!("online: round {} under way ({:+.0} ms from the shared start)", r.number, now - r.at);
                outs.extend(online.lobby.set_activity(Activity::Running { event: r.event, round: r.number }, now));
            }
            // World Circuit's score events run their heats (each the
            // game's own, recorded by its own code): the score goes once
            // the final is decided, or as we fail to go through (out).
            let wc_over = |ride: &crate::ride::Ride| ride.trick.as_ref().is_some_and(|t| t.event.done || t.event.through == Some(false));
            if let Some(ride) = ride.as_deref()
                && matches!(online.lobby.activity, Activity::Running { .. })
                && let Some(you) = ride.race.racers.first()
                && (if r.circuit { wc_over(ride) || you.dnf } else { you.finished.is_some() || you.dnf || ride.race.results().is_some() })
            {
                let score = ride.trick.as_ref().and_then(|t| t.event.results.first().copied()).filter(|&s| s != 0).unwrap_or(you.tricks.score);
                let dnf = you.dnf || (r.circuit && !ride.trick.as_ref().is_some_and(|t| t.event.done));
                info!("online: our run is over: {score} points{}", if dnf { " (DNF, or out of the heats)" } else { "" });
                outs.extend(online.lobby.submit(score, dnf, now));
                outs.extend(online.lobby.set_activity(Activity::Done { event: r.event, round: r.number }, now));
            }
        }
        // After a heat or the final: our own finish screens. The autopilot
        // (`--auto`) presses on through the finish's screen and the lists
        // before the results (not the podium, which plays out); after the
        // final the results screen stays up a while, then the free ride;
        // after a heat before it, its Continue is ours (below), the
        // autopilot's a few seconds on.
        if gate.own
            && let Some(hud) = hud.as_deref_mut()
        {
            let top = hud.flow.overlays.first_active();
            let results_up = top.is_some_and(|t| RESULTS_SCREENS.contains(&t));
            if results_up && online.final_at.is_some() && online.final_screen.is_none() {
                info!("online: our results screen up ({:#X}), medal {:?}", top.unwrap_or(0), hud.flow.overlays.info.medal);
                online.final_screen = Some(now);
            }
            if let Some(own) = online.own_heat.as_mut().filter(|o| results_up && o.screen.is_none()) {
                info!("online: our heat results screen up ({:#X}), place {}", top.unwrap_or(0), hud.flow.overlays.info.player_place() + 1);
                own.screen = Some(now);
            }
            if ride.as_deref().is_some_and(|x| x.auto) && !gate.continued && online.own_heat.and_then(|o| o.screen).is_some_and(|t| now - t >= auto_continue_after()) {
                info!("online: the autopilot presses Continue");
                gate.continued = true;
            }
            if hud.flow.state == 12 && online.podium_since.is_none() {
                info!("online: the podium plays ({:?})", ride.as_deref().map(|x| x.cine.nis.situation(0, 0)));
                online.podium_since = Some(now);
            }
            // (The finish's screen closes by itself; the results' replay
            // loops behind the lists, running the flow's states again.)
            let presses = matches!(top, Some(0xF | 0x10));
            if ride.as_deref().is_some_and(|x| x.auto) && presses && now - online.own_press_at >= OWN_PRESS_EVERY {
                online.own_press_at = now;
                hud.press_next();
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
            // After the final, our own screens first; after a heat before
            // it, our results screen decides (below).
            let screens = online.own_heat.is_some_and(|o| o.round == r.number) || (gate.own && !failed && online.final_at.is_some_and(|t| now - t < FINAL_MOST) && online.final_screen.is_none_or(|t| now - t < FINAL_SCREEN_SHOW));
            if now - at >= RESULTS_SHOW && racing && leaving.is_none() && !screens {
                // Back from a race we rode (a round we watched kept our
                // free ride).
                if r.joined {
                    back_to_free_ride(online, &mut commands, &mut gate, now, &mut outs);
                }
                // The host's World Circuit race going on keeps its round
                // for the next heat (below).
                if !(online.lobby.runs_round() && online.room.is_some()) {
                    online.lobby.end_round();
                }
                (online.in_round, online.results_at) = (None, None);
            }
        }
    }
    // After a heat before the final: our results screen's Continue. Through,
    // it tells the others we're ready for the next heat (which the host
    // starts once everyone through is, or its wait is over) and we wait on
    // the screen; out of the event, it takes us to the free ride, where we
    // watch the heats left.
    if let Some(mut own) = online.own_heat {
        let round_on = online.lobby.round.as_ref().is_some_and(|x| x.number == own.round);
        let pressed = gate.heat && gate.continued;
        if pressed && own.through && own.sent.is_none() && round_on {
            let through: Vec<String> = online.lobby.heat_through().iter().map(|&k| ready_name(online, k)).collect();
            info!("online: Continue: waiting for the next heat ({})", through.join(", "));
            outs.extend(online.lobby.set_activity(Activity::Continued { event: own.event, round: own.round }, now));
            own.sent = Some(now);
        }
        let late = if own.through { now - own.at >= ssx3_online::lobby::CONTINUE_WAIT + NEXT_HEAT_LATE } else { now - own.at >= OUT_SCREEN_MOST };
        online.own_heat = Some(own);
        if racing && leaving.is_none() && ((pressed && !own.through) || late) {
            info!("online: {}", if own.through { "no next heat came" } else { "out of the event: to the free ride, watching" });
            if round_on && !(online.lobby.runs_round() && online.room.is_some()) {
                online.lobby.end_round();
            }
            if online.in_round.is_some_and(|(n, _)| n == own.round) {
                (online.in_round, online.results_at) = (None, None);
            }
            back_to_free_ride(online, &mut commands, &mut gate, now, &mut outs);
            online.left_event = Some(now);
        }
    }
    // The host's room: the next heat once its results are complete and
    // every player through has pressed Continue (or the wait is over); the
    // event over after the final, or with no player through.
    if online.lobby.runs_round()
        && let Some(r) = online.lobby.round.clone()
        && let Some(heat) = r.race.as_ref().and_then(|s| s.circuit.as_ref()).map(|c| c.heat)
        && online.room.as_ref().is_some_and(|x| x.heat == heat)
        && online.lobby.round_over(now)
    {
        let since = match online.heat_over {
            Some((n, t)) if n == r.number => t,
            _ => {
                online.heat_over = Some((r.number, now));
                now
            }
        };
        let waited = now - since;
        if waited >= HEAT_GAP && online.lobby.heat_go(waited) {
            let through = online.lobby.heat_through();
            if !through.is_empty() {
                let all = through.iter().all(|&k| online.lobby.continued(k).0);
                info!("online: heat {heat} over: the next heat ({})", if all { "everyone through pressed Continue" } else { "the wait is over" });
            }
            next_heat(online, heat, r.order.as_deref(), now);
        }
    }
    online.send(outs);
}

/// Before the host starts the next heat, at least this long after the
/// heat's results are complete (ms): the game's results seen first.
const HEAT_GAP: f64 = 3_000.0;

/// A player through to the next heat, and whether it has pressed Continue
/// (the lobby's panel and the log).
fn ready_name(online: &Online, key: PeerKey) -> String {
    let name = if Some(key) == online.lobby.key { format!("{} (you)", online.lobby.my_name()) } else { online.lobby.peers.get(&key).map_or_else(|| "?".to_string(), |p| p.name().to_string()) };
    let (done, here) = online.lobby.continued(key);
    format!("{name} {}", if !here { "gone" } else if done { "ready" } else { "on the results" })
}

/// Back to the lobby's free ride from a round we rode: its race set up
/// again, the gate and the round's screens left.
fn back_to_free_ride(online: &mut Online, commands: &mut Commands, gate: &mut StartGate, now: f64, outs: &mut Vec<Out>) {
    if let Some(free) = online.free_ride.clone() {
        info!("online: back to the free ride");
        commands.insert_resource(free);
        crate::mode::RaceLeave::ask(commands, crate::ui::loadscreen::Loading::to_race);
    }
    online.wc = None;
    online.own_heat = None;
    online.unsessioned = None;
    (online.final_at, online.final_screen, online.podium_since) = (None, None, None);
    *gate = StartGate::default();
    super::online_race::leave(commands);
    outs.extend(online.lobby.set_activity(Activity::FreeRide, now));
}

/// Our rider and outfit as the ride has them (`Ride::names`, the player's
/// own pick whichever way it was made: the front end's character select,
/// `--rider`, the World Circuit career's), told to the peers again when
/// they change ([`ssx3_online::lobby::Lobby::set_look`]): the hello sent at
/// connecting has only `--rider`'s (or Zoe). A race together's seats are
/// the hellos', so not while one is raced.
fn look(mut online: ResMut<Online>, ride: Option<Res<crate::ride::Ride>>, career: Res<crate::save::Career>, together: Option<Res<super::online_race::OnlineRace>>) {
    let Some(ride) = ride else { return };
    if together.is_some() {
        return;
    }
    let Some((rider, worn)) = our_look(&ride.names, ride.you, |r| career.worn(r)) else { return };
    let outs = online.lobby.set_look(&rider, worn);
    if !outs.is_empty() {
        info!("online: riding as {rider} now: told to the room");
        online.send(outs);
    }
}

/// Racer `you`'s rider of `names` and its outfit (`worn`, the profile's,
/// for the first racer only, as `crate::world` dresses the ride's riders).
fn our_look(names: &[String], you: usize, worn: impl FnOnce(&str) -> Option<Vec<i16>>) -> Option<(String, Option<Vec<i16>>)> {
    let rider = rider_name(names.get(you)?)?;
    let worn = if you == 0 { worn(&rider) } else { None };
    Some((rider, worn))
}

/// Whether a ghost made in `rider` and `worn` is made again for its
/// player's hello's `now` (its rider as [`rider_name`] reads it) and `worn_now`.
fn ghost_stale(rider: &str, worn: Option<&[i16]>, now: &str, worn_now: Option<&[i16]>) -> bool {
    rider != now || worn != worn_now
}

/// Our rider's look, ~25 times a second, to every accepted peer: the
/// model's root, its joints and its board as drawn this frame.
fn capture(
    mut online: ResMut<Online>,
    ride: Option<Res<crate::ride::Ride>>,
    riders: Query<(&crate::ride::RacerIndex, &Rider, &Transform)>,
    boards: Query<(&crate::ride::BoardVisual, &Transform)>,
    joints: Query<&Transform>,
    (trails, ribbons, holds, mut puffs): (Res<crate::fx::trail::Trails>, Option<Res<crate::fx::ribbon::Ribbons>>, Res<crate::fx::ribbon::PressHolds>, ResMut<super::online_fx::PuffsToSend>),
    bumps: Option<Res<super::online_bump::Bumps>>,
) {
    let Some(ride) = ride else { return };
    // Racing together, the others racing see our rider in their own race;
    // those watching (out of a World Circuit event, or without it open)
    // see it as a ghost. Our rider: `Ride::you`.
    let you = ride.you;
    let now = online.now();
    if now - online.last_sent < SEND_EVERY {
        return;
    }
    let Some((_, rider, root)) = riders.iter().find(|(k, _, _)| k.0 == you) else { return };
    let Some((_, board)) = boards.iter().find(|(k, _)| k.0 == you) else { return };
    let vel = match online.last_root {
        Some((at, t)) if now > t => (root.translation - at) / ((now - t) / 1000.0) as f32,
        _ => Vec3::ZERO,
    };
    online.last_root = Some((root.translation, now));
    let local = Transform::from_matrix(root.to_matrix().inverse() * board.to_matrix());
    let hips = rider.joints.first().and_then(|&j| joints.get(j).ok()).map_or(Vec3::ZERO, |t| t.translation);
    online.seq = online.seq.wrapping_add(1);
    // Our body for bumping (`online_bump`), while it may be bumped.
    let (body, immune) = bumps.as_deref().and_then(|b| b.body_of(&ride)).map_or((None, false), |(b, i)| (Some(Box::new(b)), i));
    let s = Snapshot {
        body,
        immune,
        seq: online.seq,
        time: now as u32,
        location: ride.location,
        // Not while a cinematic acts our rider (the others' cameras aren't
        // in it).
        shown: ride.cine.acting.get(you).is_none_or(Option::is_none),
        pos: root.translation,
        rot: root.rotation,
        scale: root.scale.x,
        vel,
        hips,
        joints: rider.joints.iter().map(|&j| joints.get(j).map_or(Quat::IDENTITY, |t| t.rotation)).collect(),
        board_pos: local.translation,
        board_rot: local.rotation,
        board_scale: local.scale.x,
        fx: ribbons.as_deref().and_then(|r| super::online_fx::board_fx(&ride, you, &trails, r, &holds, std::mem::take(&mut puffs.0))).map(Box::new),
    };
    online.last_sent = now;
    online.send(vec![Out { to: To::All, msg: Message::State(s), reliable: false }]);
}

/// A name the network gave as a rider's file-name prefix, if it may be one
/// (letters, digits, `_` and an override's `@`), as its file names it
/// (`allegra` is `arielle`: [`crate::rider_file_name`]).
fn rider_name(s: &str) -> Option<String> {
    (!s.is_empty() && s.len() <= 24 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '@')).then(|| crate::rider_file_name(s))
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
    mut extra: Query<&mut crate::render::shadow::ExtraShadow>,
    bumps: Option<Res<super::online_bump::Bumps>>,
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
        let Some(rider) = rider_name(&hello.rider) else { continue };
        if online.ghosts.get(key).is_some_and(|g| ghost_stale(&g.rider, g.worn.as_deref(), &rider, hello.worn.as_deref()))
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
            let made = crate::rider::spawn_model(&mut commands, &mut meshes, &mut materials, &mut images, &mut bindposes, extracted, &rider, worn, s.pos, Vec3::NEG_Z, false, false);
            let root = match made {
                Ok((root, _)) => root,
                Err(e) => {
                    warn!("online: {}'s rider {rider}: {e}", hello.name);
                    online.failed_riders.push(rider);
                    continue;
                }
            };
            let board = spawn_ghost_board(&mut commands, &mut meshes, &mut materials, &mut images, extracted, &rider, worn);
            // Lit as our view lights our rider; its shadow cast as a
            // racer's (`crate::mods::online_fx`).
            commands.entity(root).insert((LitAs(0), crate::render::shadow::ExtraShadow { board, up: Vec3::Z, on_ground: true }));
            let tag = super::online_view::spawn_tag(&mut commands, peer.name(), super::online_view::TagOf::Ghost(*key));
            info!("online: drawing {} as {rider}", hello.name);
            online.ghosts.insert(*key, Ghost { root, board, tag, rider, worn: hello.worn.clone(), shown: false, fx: None, seq: 0, lead: Vec3::ZERO, lead_at: now });
            // Posed from the next frame, once its joints exist.
            continue;
        }
        // A player we may bump: drawn where our contact meets its rider
        // (its newest news carried to now, `Timeline::place_now`), not
        // 100 ms behind, the lead eased so a snapshot's correction doesn't
        // jitter; back to the interpolated place as bumping stops.
        let ahead = if bumps.as_deref().is_some_and(|b| b.meets(*key)) { online.lobby.peers.get(key).and_then(|p| p.timeline.place_now(now)).map_or(Vec3::ZERO, |p| p - s.pos) } else { Vec3::ZERO };
        let Some(g) = online.ghosts.get_mut(key) else { continue };
        let k = 1.0 - (-(now - g.lead_at).clamp(0.0, 200.0) / LEAD_EASE).exp() as f32;
        // A jump (a drop, a reset's placing) is taken at once.
        g.lead = if (ahead - g.lead).length() > 10.0 { ahead } else { g.lead + (ahead - g.lead) * k };
        g.lead_at = now;
        g.shown = true;
        g.fx.clone_from(&s.fx);
        g.seq = s.seq;
        if let (Ok(mut x), Some(f)) = (extra.get_mut(g.root), s.fx.as_ref()) {
            (x.up, x.on_ground) = (f.up, f.mode == 0);
        }
        let base = Transform { translation: s.pos + g.lead, rotation: s.rot, scale: Vec3::splat(s.scale) };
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
        let Some(g) = online.ghosts.get_mut(&k) else { continue };
        g.shown = false;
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
    let shadow = crate::render::shadow::BoardShadow(crate::rider::board_shadow(extracted, rider, worn));
    commands
        .spawn((Transform::default(), Visibility::Hidden, lit, LitAs(0), shadow))
        .with_children(|c| {
            for (mesh, material, level) in pieces.into_iter().filter(|p| p.2 == 0) {
                c.spawn((Mesh3d(mesh), MeshMaterial3d(material), crate::rider::BoardLevel(level)));
            }
        })
        .id()
}

/// The lobby's part of what the mod shows (`super::online_hud`): what it
/// says under the online panel (a pick, a round starting, a race
/// together's state), the statuses (waiting for players, catching up), the
/// news as notes as it comes, the shared results in the middle once our
/// own score is in, and over a game screen the one line at the top left.
#[allow(clippy::too_many_arguments)]
fn panel(
    mut online: ResMut<Online>,
    shown: Option<ResMut<super::online_hud::OnlineHud>>,
    together: Option<Res<super::online_race::OnlineRace>>,
    gate: Res<StartGate>,
    (state, hud): (Res<State<crate::mode::AppState>>, Option<Res<crate::ui::hud::GameHud>>),
    mut taken: Local<(f64, f64, usize)>,
) {
    use ssx3_hud::online_ui::{GREY, Line, ORANGE, WHITE};
    let Some(mut shown) = shown else { return };
    let online = &mut *online;
    let screen = game_screen(&state, hud.as_deref());
    let now = online.now();
    let l = &online.lobby;
    let mut lines = Vec::new();
    let ready = |r: bool| if r { "ready" } else { "not ready" };
    // A pick of the lobby's (its debug rounds): the event, who is ready.
    if let Some(e) = l.pick {
        let mut who = vec![format!("{} {}", l.my_name(), ready(l.ready))];
        who.extend(l.accepted().map(|(_, p)| format!("{} {}", p.name(), ready(p.ready))));
        lines.push(Line::new(format!("{}{}: {}", event_name(e), if l.circuit { " (World Circuit)" } else { "" }, who.join(", ")), GREY));
        let out = l.left_out();
        if l.circuit && !out.is_empty() {
            lines.push(Line::new(format!("Not open in their careers (watching): {}", out.join(", ")), GREY));
        }
    }
    for p in l.peers.values() {
        if let Some(why) = &p.refused {
            lines.push(Line::new(format!("x {why}"), GREY));
        }
    }
    if let Some(r) = &l.round
        && now < r.at
    {
        lines.push(Line::new(format!("{} starts in {:.0} s", event_name(r.event), ((r.at - now) / 1000.0).ceil()), ORANGE));
    }
    // A race together: what it waits for (a status note).
    let mut status = Vec::new();
    if let Some(race) = together.as_deref() {
        if race.waiting() {
            status.push("Waiting for players: the race starts on every machine at once".to_string());
        }
        status.extend(race.catch_up_line());
    }
    // The news as it comes: the lobby's, ours, the race's.
    let (mut at, mut said_at, mut race_seen) = *taken;
    let mut news = Vec::new();
    for (t, n) in &l.notices {
        if *t > at {
            news.push(n.clone());
            at = *t;
        }
    }
    if let Some((t, s)) = &online.said
        && *t > said_at
    {
        news.push(s.clone());
        said_at = *t;
    }
    match together.as_deref() {
        Some(race) => {
            if race.notes.len() < race_seen {
                race_seen = 0;
            }
            news.extend(race.notes[race_seen..].iter().cloned());
            race_seen = race.notes.len();
        }
        None => race_seen = 0,
    }
    *taken = (at, said_at, race_seen);
    for n in &news {
        shown.note(n.clone());
    }
    // The shared results, once our own score is in: in the middle, or
    // while the game's own results screen is up (after a heat or the
    // final, `StartGate::own`) in the one line.
    let show = l.round.as_ref().is_some_and(|r| r.scores.contains_key(&None));
    let (mut results, mut compact) = (Vec::new(), String::new());
    if let Some(r) = l.round.as_ref().filter(|_| show) {
        let heat = r.race.as_ref().and_then(|s| s.circuit.as_ref()).map(|c| c.heat);
        let title = match heat {
            Some(h) => format!("{} - {}", event_name(r.event), ["qualifier", "semi-final", "final"][usize::from(h.clamp(1, 3) - 1)]),
            None => format!("{} - round {}", event_name(r.event), r.number),
        };
        results.push(Line::heading(title.to_uppercase(), ssx3_hud::online_ui::BLACK));
        let race = r.race.is_some();
        let mut rows = Vec::new();
        for (i, row) in l.results().iter().enumerate() {
            let score = match row.score {
                // A race's score is its time less (ticks).
                Some((s, false)) if race => race_time(-i64::from(s)),
                Some((s, true)) if race => format!("{} (projected)", race_time(-i64::from(s))),
                Some((s, false)) => format!("{s}"),
                Some((s, true)) => format!("{s} DNF"),
                None => "riding...".into(),
            };
            let text = format!("{}. {}{}  {score}", i + 1, row.name, if row.me { " (you)" } else { "" });
            results.push(Line::new(text.clone(), if row.me { ORANGE } else { WHITE }));
            rows.push(text);
        }
        compact = format!("{title}: {}", rows.join(", "));
        let mut tail = String::new();
        // A heat: where we stand in it (the six riders), and what next.
        let wc = online.wc.as_ref().filter(|w| heat.is_some() && w.event == r.event).map(|w| &w.mine.handler);
        if let Some(h) = wc {
            tail += &format!("Your place in the heat: {}. ", h.places[0] + 1);
        }
        tail += match wc {
            _ if !l.round_over(now) => "Waiting for the others...",
            Some(h) if h.through == Some(true) && !h.done => "Through: Continue for the next heat.",
            Some(h) if h.done => "The event is decided: free ride soon.",
            Some(_) => "Out of the event: Continue for the free ride.",
            None => "All in. Back to the free ride shortly.",
        };
        results.push(Line::new(tail.clone(), GREY));
        // Who is through, and who has pressed Continue (the host goes on
        // without the others once its wait is over).
        let through = l.heat_through();
        if l.round_over(now) && !through.is_empty() {
            let mut next = format!("Next heat: {}", through.iter().map(|&k| ready_name(online, k)).collect::<Vec<_>>().join(", "));
            if let Some(at) = online.results_at {
                let left = ((at + ssx3_online::lobby::CONTINUE_WAIT - now) / 1000.0).ceil().max(0.0);
                next += &format!(" (the host goes on in {left:.0} s at most)");
            }
            results.push(Line::new(next.clone(), GREY));
            compact = next;
        }
    }
    // While a game screen is up (the results, the standings, the medal,
    // the podium, the pause, the screen before the race, the front end):
    // one line at the top left, clear of the screen, with what matters
    // now (the connection, who is ready for the next heat, the latest
    // news). (The shared results in the middle, too: the panel kept out
    // of them.)
    let collapsed = screen || (!results.is_empty() && !gate.own);
    shown.line = collapsed.then(|| {
        let title = connection_line(online, now);
        let news = l.notices.back().filter(|(t, _)| now - t < ssx3_online::lobby::NOTICE_FOR).map(|(_, n)| n.clone());
        let what = if l.key.is_none() || online.lost.is_some() { None } else { status.first().cloned().or((!compact.is_empty()).then_some(compact)).or(news) };
        match what {
            Some(w) => format!("{title} - {w}"),
            None => title,
        }
    });
    // The shared results: in the middle, or over a game screen (a score
    // event's finish and results screens stay up until the free ride) as
    // their panel at the top left instead of the line (`online_hud::draw`).
    // (Before 2026-10-18 they were only ever the line: the middle's panel
    // was drawn only without the line, which they themselves called for.)
    shown.results = if !results.is_empty() && !gate.own { results } else { Vec::new() };
    shown.screen = screen;
    shown.lobby = lines.into_iter().map(|l| l.scaled(0.8)).collect();
    // The statuses: ours (the race's), and the invitation's (`online_invite`).
    let invite = super::online_invite::status(online, now);
    shown.status = status.into_iter().chain(invite).collect();
}

/// A game screen is up, which the online panels keep clear of
/// (`docs/online.md`, *On screen*): not riding (the front end, a loading
/// screen), or an overlay of the race's flow on top (the screen before the
/// race, the pause, the finish, the top times, the rewards, the standings,
/// the medal), or the flow not riding (its state other than 4: the intro,
/// the countdown's set-up, the podium's 12).
pub(crate) fn game_screen(state: &State<crate::mode::AppState>, hud: Option<&crate::ui::hud::GameHud>) -> bool {
    *state.get() != crate::mode::AppState::Race || hud.is_some_and(|h| h.flow.overlays.first_active().is_some() || h.flow.state != 4 || h.paused())
}

/// The panel's first line: the room, or the connection's state (reaching
/// the signalling server, lost and tried again, with when).
pub(crate) fn connection_line(online: &Online, now: f64) -> String {
    let server = &online.config.server_url();
    match (&online.lost, online.lobby.key) {
        (Some((_, at)), _) => {
            let left = ((at - now) / 1000.0).ceil().max(0.0);
            let what = if online.ever { format!("connection to {server} lost") } else { format!("can't reach {server}") };
            format!("ONLINE - {what}: trying again in {left:.0} s")
        }
        (None, None) if online.tries > 0 => format!("ONLINE - connecting to {server} again (try {}) ...", online.tries),
        (None, None) => format!("ONLINE - connecting to {} ...", online.config.room_url().unwrap_or_default()),
        (None, Some(_)) => match online.signal.lock().ok().and_then(|s| s.lost.as_ref().map(|l| l.1)) {
            Some(tries) => format!("ONLINE - room {} - {server} lost: the players stay connected; trying it again (try {tries})", online.config.room),
            None => format!("ONLINE - room {}", online.config.room),
        },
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
        Activity::Continued { event, .. } => format!("ready for {}'s next heat", event_name(event)),
        Activity::Lodge => "in the lodge".into(),
    }
}

/// `SSX3_ONLINE_SHOTS=<prefix>` (a tool's): pictures for the evidence: a
/// ghost's name tag on screen for 3 s, the ghost within 40 m (`<prefix>-ghost.png`), an invitation's
/// popup up (`-popup.png`), the round's run under way
/// (`-run.png`), the results complete (`-results.png`, then the app quits).
#[allow(clippy::too_many_arguments)]
fn shots(
    mut commands: Commands,
    mut online: ResMut<Online>,
    mut exit: MessageWriter<AppExit>,
    together: Option<Res<super::online_race::OnlineRace>>,
    ride: Option<Res<crate::ride::Ride>>,
    fx: Option<Res<super::online_fx::GhostFx>>,
    gate: Res<StartGate>,
    shown: Option<Res<super::online_hud::OnlineHud>>,
) {
    let Some(prefix) = online.shots.clone() else { return };
    let now = online.now();
    if let Some(t) = online.exit_at
        && now >= t
    {
        exit.write(AppExit::Success);
        return;
    }
    // A World Circuit heat's pictures by heat (`<prefix>-heat2-race.png`).
    let heat = together.as_deref().map(|x| &x.spec).or_else(|| online.lobby.round.as_ref().and_then(|r| r.race.as_ref())).and_then(|s| s.circuit.as_ref()).map(|c| c.heat);

    let mut take = |name: &str, online: &mut Online| {
        let name = match heat {
            Some(h) if !name.starts_with("ghost") => format!("heat{h}-{name}"),
            _ => name.to_string(),
        };
        if online.taken.contains(&name) {
            return;
        }
        online.taken.push(name.clone());
        let path = format!("{prefix}-{name}.png");
        info!("online: picture {path}");
        commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path));
    };
    // A ghost's tag on screen for 3 s with the ghost within 40 m (or for
    // 30 s, however far).
    // (Riding: 8 s past the start, the ghost on the snow throwing spray.)
    let riding = ride.as_ref().is_some_and(|x| x.race.clock > 8.0) && fx.is_some_and(|f| f.spraying()) && online.ghosts.values().any(|g| g.shown && g.fx.as_ref().is_some_and(|f| f.mode == 0));
    if online.tag_since.is_some_and(|t| (now - t > 1_000.0 && online.tag_near < 15.0 && riding) || now - t > 60_000.0) && online.lobby.round.is_none() {
        // Four, 3 s apart (the picture's luck: our rider in front, a jump).
        if let Some(name) = ["ghost", "ghost2", "ghost3", "ghost4"].into_iter().find(|n| !online.taken.iter().any(|t| t == n))
            && now - online.ghost_shot_at > 3_000.0
        {
            online.ghost_shot_at = now;
            take(name, &mut online);
        }
    }
    // The free ride together: an invitation's prompt up (ours or to us),
    // a drop done (2.5 s on), and back where we were after a round (then
    // the app quits).
    if online.lobby.invite.as_ref().is_some_and(|i| i.open(now) && i.left_s(now) < 18.0) {
        take("invite", &mut online);
    }
    // The invitation's popup up a while (`super::online_hud`).
    if shown.as_deref().is_some_and(super::online_hud::OnlineHud::popup_up) && online.lobby.invite.as_ref().is_some_and(|i| i.open(now) && i.left_s(now) < 17.0) {
        take("popup", &mut online);
    }
    if online.lobby.offer.as_ref().is_some_and(|o| now - o.at > 1_500.0) {
        take("inviting", &mut online);
    }
    if let Some((t, back)) = online.dropped_at
        && now - t > 2_500.0
    {
        if back {
            take("free-again", &mut online);
            if online.exit_at.is_none() && online.lobby.round.is_none() {
                online.exit_at = Some(now + 3_000.0);
            }
        } else {
            let n = format!("dropped{}", online.dropped);
            take(&n, &mut online);
        }
    }
    // Back in the free ride after a World Circuit final's screens: then the
    // app quits.
    let going_back = online.return_to.is_some() || online.dropping.is_some();
    if !gate.own && online.exit_at.is_none() && online.taken.iter().any(|t| t.ends_with("medal")) && online.lobby.round.is_none() && !going_back {
        take("back", &mut online);
        online.exit_at = Some(now + 5_000.0);
    }
    // Out of a World Circuit race: watching from the free ride, the heats
    // left (`-watch.png` 10 s back, the others' riders as ghosts when on
    // our course), then, once no round has been under way for 30 s (the
    // event over) and the host's room is done, `-back.png` and it quits.
    online.idle_since = if online.lobby.round.is_some() { None } else { online.idle_since.or(Some(now)) };
    if let Some(t) = online.left_event {
        if now - t > 10_000.0 {
            take("watch", &mut online);
        }
        if online.exit_at.is_none() && online.room.is_none() && online.idle_since.is_some_and(|i| now - i > 30_000.0) && !going_back {
            take("back", &mut online);
            online.exit_at = Some(now + 5_000.0);
        }
    }
    // After a heat before the final: our results screen (2.5 s up), and
    // 2 s after our Continue (who is ready, on the lobby's panel).
    if let Some(own) = online.own_heat {
        if own.screen.is_some_and(|t| now - t > 2_500.0) {
            take("standings", &mut online);
        }
        if own.sent.is_some_and(|t| now - t > 2_000.0) {
            take("ready", &mut online);
        }
    }
    if let Some(r) = online.lobby.round.clone() {
        // A message added in a race together (a rival's, `msg_aggression`):
        // its flash on the HUD.
        let added = ssx3_hud::mail::added();
        if added != online.mail_seen.0 {
            online.mail_seen = (added, Some(now));
        }
        if together.as_deref().is_some_and(super::online_race::OnlineRace::running) && online.mail_seen.1.is_some_and(|t| now - t > 400.0) {
            take("mail", &mut online);
        }
        // The final's podium, twice, and our results screen.
        if online.podium_since.is_some_and(|t| now - t > 5_000.0) {
            take("podium", &mut online);
        }
        if online.podium_since.is_some_and(|t| now - t > 11_000.0) {
            take("podium2", &mut online);
        }
        if online.final_screen.is_some_and(|t| now - t > 2_500.0) {
            take("medal", &mut online);
        }
        if matches!(online.lobby.activity, Activity::Running { .. }) && now - r.at > 6_000.0 && online.tag_since.is_some() {
            take("run", &mut online);
        }
        // Racing together: 30 s into the race, and as the race is over
        // (the game's own results), then the shared results.
        if together.as_deref().is_some_and(super::online_race::OnlineRace::running) && ride.as_ref().is_some_and(|x| x.race.clock > 30.0) {
            take("race", &mut online);
        }
        // Waiting for every player (`-waiting.png`, 3 s before the shared
        // start, the race loaded).
        if together.as_deref().is_some_and(super::online_race::OnlineRace::waiting) && ride.is_some() && online.lobby.round.as_ref().is_some_and(|r| now > r.at - 3_000.0) {
            take("waiting", &mut online);
        }
        // `SSX3_ONLINE_SHOT_TICKS=<tick>,…`: the race as drawn once the
        // session reaches each tick (`-tick<N>.png`), so two machines'
        // pictures show the same tick of the same race.
        if let Some(race) = together.as_deref().filter(|r| r.running()) {
            let drawn = race.tick_now() - 1;
            for n in std::env::var("SSX3_ONLINE_SHOT_TICKS").unwrap_or_default().split(',').filter_map(|t| t.trim().parse::<i32>().ok()) {
                if drawn >= n && !online.taken.iter().any(|t| t.ends_with(&format!("tick{n}"))) {
                    info!("online: the picture of tick {n}: the race drawn at tick {drawn}, its clock {:.2} s", ride.as_ref().map_or(0.0, |x| x.race.clock));
                    take(&format!("tick{n}"), &mut online);
                }
            }
        }
        // Another player's tag over its rider, and one the world hides
        // (the rider in the picture, behind the terrain), once each.
        if together.as_deref().is_some_and(super::online_race::OnlineRace::running) && ride.as_ref().is_some_and(|x| x.race.clock > 5.0) {
            if online.race_tag_since.is_some_and(|t| now - t > 1_000.0) {
                take("tag", &mut online);
            }
            if online.tag_hidden_since.is_some_and(|t| now - t > 500.0) {
                take("hidden", &mut online);
            }
        }
        if together.as_deref().and_then(|x| x.outcome_at).is_some_and(|t| t.elapsed().as_secs_f64() > 4.0) {
            take("over", &mut online);
        }
        // The shared results: then the app quits, unless a World Circuit
        // race goes on (another heat for us, or the host's room).
        let results = heat.map_or_else(|| "results".to_string(), |h| format!("heat{h}-results"));
        if let Some(t) = online.results_at
            && now - t > 1_500.0
            && !online.taken.contains(&results)
        {
            take("results", &mut online);
            // (Back during a heat we watched: our seat may come back in
            // the next.)
            let back = online.lobby.round.as_ref().is_some_and(|r| r.late && r.circuit);
            // (An invitation's round: the drop back to our free ride next.)
            let invited = online.lobby.round.as_ref().is_some_and(|r| !r.members.is_empty());
            let more = heat.is_some() && (online.wc.as_ref().is_some_and(|w| w.mine.through()) || online.room.is_some() || back) || gate.own || online.left_event.is_some() || invited;
            if !more {
                online.exit_at = Some(now + 3_000.0);
            }
        }

    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gameplay mods' hash reads each option by its kind: `carve`'s
    /// are numbers, which `Options::text` refuses (a panic on 2026-10-17).
    #[test]
    fn the_gameplay_hash_reads_number_options() {
        let mut args = crate::save::test_args("no/such.ssb");
        args.mods = super::super::ModSet::parse("carve,low-gravity,online").unwrap();
        let carve = sim_hash(&args);
        args.mod_options.set(super::super::Mod::Carve, "downhill_grip", 0.3).unwrap();
        assert_ne!(sim_hash(&args), carve);
    }

    /// We tell the ride's rider (whatever picked it), not `--rider`'s; the
    /// profile's outfit only for the first racer, as the ride dresses it.
    #[test]
    fn our_look_is_the_rides_rider() {
        let names: Vec<String> = ["arielle", "mac", "zoe"].map(String::from).to_vec();
        let worn = |r: &str| (r == "arielle").then(|| vec![7, 41]);
        assert_eq!(our_look(&names, 0, worn), Some(("arielle".into(), Some(vec![7, 41]))));
        assert_eq!(our_look(&names, 1, worn), Some(("mac".into(), None)));
        assert_eq!(our_look(&names, 5, worn), None);
        assert_eq!(our_look(&["Bad Name".into()], 0, worn), None);
    }

    /// A ghost is made again when its player's hello names another rider
    /// or outfit (a mid-session pick), kept otherwise.
    #[test]
    fn a_ghost_follows_its_players_hello() {
        let h = Hello { rider: "allegra".into(), worn: Some(vec![7, 41]), ..Default::default() };
        let now = rider_name(&h.rider).unwrap();
        assert_eq!(now, "arielle");
        assert!(ghost_stale("zoe", None, &now, h.worn.as_deref()));
        assert!(ghost_stale("arielle", None, &now, h.worn.as_deref()));
        assert!(!ghost_stale("arielle", Some(&[7, 41]), &now, h.worn.as_deref()));
    }

    #[test]
    fn the_gate_holds_then_presses_only_on_the_start_screen() {
        let mut pressed = [true, true, false, false];
        StartGate { hold: true, go: false, ..default() }.apply(2, None, &mut pressed);
        assert_eq!(pressed, [false, false, false, false]);
        let mut pressed = [false; 4];
        StartGate { hold: false, go: true, ..default() }.apply(2, None, &mut pressed);
        assert!(pressed[1]);
        let mut pressed = [true, true, false, false];
        StartGate { hold: true, go: false, ..default() }.apply(3, None, &mut pressed);
        assert_eq!(pressed, [true, true, false, false]);
        // A race together: no button but the start screen's Continue.
        let mut race = StartGate { race: true, slot: 1, ..default() };
        let (mut pressed, mut held) = ([true, false, true, true], [true; 4]);
        race.race_buttons(4, None, &mut pressed, &mut held);
        assert_eq!((pressed, held), ([false; 4], [false; 4]));
        race.race_buttons(2, None, &mut pressed, &mut held);
        assert_eq!(pressed, [false, true, false, false]);
        let mut pressed = [false; 4];
        StartGate::default().apply(2, None, &mut pressed);
        assert_eq!(pressed, [false; 4]);
    }

    /// After a heat before the final, the results screen's Continue is the
    /// mod's: taken (not the flow's), and only on a results screen; the
    /// finish's lists before it take the buttons as the game's.
    #[test]
    fn a_heats_results_continue_is_taken() {
        let mut gate = StartGate { race: true, own: true, heat: true, ..default() };
        let mut pressed = [true, true, false, false];
        gate.apply(7, Some(0xF), &mut pressed);
        assert_eq!((pressed, gate.continued), ([false, true, false, false], false), "the top times: the game's");
        for top in [0xA, 0xB] {
            let mut gate = gate;
            let mut pressed = [false, false, true, true];
            gate.apply(7, Some(top), &mut pressed);
            assert_eq!((pressed, gate.continued), ([false; 4], false), "back and option: nothing");
            let mut pressed = [false, true, false, false];
            gate.apply(7, Some(top), &mut pressed);
            assert_eq!((pressed, gate.continued), ([false; 4], true), "{top:#X}: Continue taken");
        }
        // The final's results screen: nothing taken, nothing pressed.
        let mut last = StartGate { race: true, own: true, ..default() };
        let mut pressed = [false, true, false, false];
        last.apply(7, Some(0xB), &mut pressed);
        assert_eq!((pressed, last.continued), ([false; 4], false));
    }

    #[test]
    fn the_script_and_rider_names() {
        assert_eq!(parse_script("8:start, 2:ready,5:pick=ABA1,x"), vec![(2.0, "ready".into()), (5.0, "pick=ABA1".into()), (8.0, "start".into())]);
        assert_eq!(rider_name("zoe").as_deref(), Some("zoe"));
        assert_eq!(rider_name("allegra").as_deref(), Some("arielle"));
        assert_eq!(rider_name("brodi@zoe").as_deref(), Some("brodi@zoe"));
        assert_eq!(rider_name("../etc"), None);
        assert_eq!(rider_name(""), None);
    }

    /// A World Circuit race's heats raced together go into the career
    /// exactly as the same placings in a solo run's heats do (the HUD's
    /// path: the handler's `race_results`, then `Career::heat_done`): the
    /// difficulty's drifts, the medal, the prize, the unlocks; here from
    /// slot 2, the solo run's times seen from it. (Needs the dump:
    /// `SSX3_EXTRACTED`.)
    #[test]
    fn a_heat_together_records_as_a_solo_one() {
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        if !root.join("SLES_516.97").exists() {
            eprintln!("skipped: no dump at {}", root.display());
            return;
        }
        let world = root.join("DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb");
        let world = world.to_string_lossy();
        let seat = ssx3_race::event::Seat { character: 4, character_override: 0, rival: 3, difficulty: 1 };
        // Each heat's six times (ticks) with the player's first: second in
        // the qualifier, first by 10 s in the semi-final (a drift up),
        // first in the final (gold); and a run out in the semi-final.
        let won = [[3700, 3600, 3800, 3900, 4000, 4100], [3500, 4100, 4200, 4300, 4400, 4500], [3400, 3450, 3500, 3600, 3700, 3800]];
        let out = [[3700, 3600, 3800, 3900, 4000, 4100], [4400, 4100, 4200, 4300, 3500, 4500]];
        for heats in [&won[..], &out[..]] {
            let (mut solo, mut together) = (crate::save::test_career(&world), crate::save::test_career(&world));
            let (mut d1, mut d2) = (0u32, 0u32);
            // Solo: `ride::race_event`'s handler, the HUD's heats.
            let mut rng = ssx3_rider::rand::Rand::seeded(9);
            let mut h = ssx3_race::event::RaceEvent::new(0);
            h.setup(&seat, &mut rng);
            let mut mine = ssx3_online::circuit::MyHeats::new(seat);
            let (mut m1, mut m2) = (Vec::new(), Vec::new());
            for t in heats {
                let times: Vec<(i32, bool)> = t.iter().map(|&x| (x, false)).collect();
                let drift = h.results(&times);
                m1.push(solo.heat_done("A", 4, 0, 0, h.done.then_some((h.places[0], h.results[0])), drift, &mut || {
                    d1 += 1;
                    d1
                }));
                h.setup(&seat, &mut rng);
                // Together, from slot 2.
                let slots = ssx3_online::circuit::view(&times, 2);
                m2.push(record_heat(&mut together, "A", 4, 0, &mut mine, &slots, 2, &mut || {
                    d2 += 1;
                    d2
                }));
                if mine.through() {
                    mine.next_heat();
                }
            }
            assert_eq!(m1, m2);
            let bank = |c: &crate::save::Career| c.card.profile.as_ref().map(|p| p.bank.clone());
            assert!(bank(&solo).is_some());
            assert_eq!(bank(&solo), bank(&together), "the careers differ");
            assert_eq!((solo.last_reward, solo.money(4)), (together.last_reward, together.money(4)));
        }
        // The won event: its medal (platinum, the time under the target) and prize.
        let mut c = crate::save::test_career(&world);
        let mut mine = ssx3_online::circuit::MyHeats::new(seat);
        let mut last = None;
        for t in won {
            let times: Vec<(i32, bool)> = t.iter().map(|&x| (x, false)).collect();
            last = record_heat(&mut c, "A", 4, 0, &mut mine, &times, 0, &mut || 1);
            if mine.through() {
                mine.next_heat();
            }
        }
        assert_eq!(last, Some(0), "platinum: 56.7 s beats the target");
        assert!(c.money(4) > 0);
    }

    #[test]
    fn connecting_and_leaving_while_the_game_runs() {
        let mut o = ssx3_mods::Options::default();
        o.set_text(super::super::Mod::Online, "room", "duo").unwrap();
        let a = Config::of(&o);
        // Nothing asked: nothing done, connected or not.
        assert_eq!(decide(None, None, &a), Step::Nothing);
        assert_eq!(decide(None, Some(&a), &a), Step::Nothing);
        // Asked in: connects; already in under the same options: stays.
        assert_eq!(decide(Some(true), None, &a), Step::Connect);
        assert_eq!(decide(Some(true), Some(&a), &a), Step::Nothing);
        // Under other options (Host after Join, another room): again.
        o.set(super::super::Mod::Online, "host", 1.0).unwrap();
        let b = Config::of(&o);
        assert_eq!(decide(Some(true), Some(&a), &b), Step::Again);
        // Asked out: leaves if in, else nothing.
        assert_eq!(decide(Some(false), Some(&a), &b), Step::Leave);
        assert_eq!(decide(Some(false), None, &b), Step::Nothing);
        // The rounds stepped both ways, wrapping.
        assert_eq!((next_event(None), prev_event(None), next_event(Some(13)), prev_event(Some(0)), prev_event(Some(5))), (0, 13, 0, 13, 4));
    }

    /// The Online tab's Host on this PC, Leave and Join again in one run:
    /// the built-in server and the socket started and stopped live (on
    /// 127.0.0.1, no STUN: nothing leaves the machine).
    #[test]
    fn hosting_on_this_pc_and_leaving_without_a_restart() {
        use super::super::Mod;
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let at = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let world = "no/such/a/b/c/d/e.ssb";
        let mut args = crate::save::test_args(world);
        args.mods.insert(Mod::Online);
        for (k, v) in [("room", "t".to_string()), ("serve_port", at.to_string()), ("stun", "none".into()), ("id", "00000000000000a1".into())] {
            args.mod_options.set_text(Mod::Online, k, &v).unwrap();
        }
        args.mod_options.set(Mod::Online, "serve", 1.0).unwrap();
        args.mod_options.set(Mod::Online, "host", 1.0).unwrap();
        let mut app = App::new();
        app.insert_resource(args)
            .insert_resource(crate::settings::Settings::default())
            .insert_resource(crate::save::test_career(world))
            .init_resource::<OnlineAsks>()
            .init_resource::<OnlineStatus>()
            .init_resource::<Control>()
            .init_resource::<super::super::online_view::NetHidden>()
            .add_systems(Update, control);
        let reachable = || std::net::TcpStream::connect_timeout(&at, std::time::Duration::from_millis(500)).is_ok();
        let ask = |app: &mut App, a: Ask| app.world_mut().resource_mut::<OnlineAsks>().0.push(a);
        // The mod on at the start: hosted on this PC at once.
        app.update();
        assert!(app.world().contains_resource::<Online>());
        let status = app.world().resource::<OnlineStatus>().clone();
        assert_eq!(status.server, Some(Ok(vec![format!("ws://{at}")])));
        assert!(status.online(), "{status:?}");
        assert!(reachable());
        // Leave: the socket and the server gone, the panel's status off.
        ask(&mut app, Ask::Leave);
        app.update();
        assert!(!app.world().contains_resource::<Online>());
        assert!(!app.world().contains_resource::<StartGate>());
        assert_eq!(app.world().resource::<OnlineStatus>().link, Link::Off);
        assert!(!reachable(), "the built-in server stopped");
        // A lobby action out of a room is refused, said.
        ask(&mut app, Ask::Ready);
        app.update();
        assert!(matches!(app.world().resource::<OnlineStatus>().link, Link::Failed(_)));
        // Back again without a restart.
        ask(&mut app, Ask::Connect);
        app.update();
        assert!(app.world().contains_resource::<Online>());
        assert!(reachable());
        ask(&mut app, Ask::Leave);
        app.update();
        assert!(!app.world().contains_resource::<Online>() && !reachable());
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
