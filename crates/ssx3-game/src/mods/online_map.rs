//! The `online` mod's lobby as the game's World Circuit map (`docs/
//! online.md`, *The online map*): the game's side of
//! [`ssx3_hud::online_map`]. Each frame with the mod on it
//!
//! - gives the overlays the room's markers ([`markers`]): every player
//!   where it is (its location's event, its progress down the course, what
//!   it is doing: free riding, in an event and its heat, in the lodge), and
//!   each event a player has started, joinable while its invitation's
//!   countdown runs, else under way;
//! - takes what the map asks: a drop near a player (`online_invite`'s drop),
//!   a join (the invitation answered yes, [`ssx3_online::lobby::Lobby::
//!   join_offer`]), an event chosen ([`Enter`]: the game's transport took us
//!   there, then the event is entered as riding into its start does, which
//!   invites the room);
//! - opens the map by its key (M, or Select + Triangle on a pad) in free
//!   ride, and feeds it L1 and R1 (Q and E, the pad's shoulders) and the
//!   mouse's clicks while it is up;
//! - tells the room how far down its course our rider is and the heat we
//!   ride, and that we are in the lodge while in the front end.
//!
//! With the mod off none of this runs (`Overlays::online_map` stays none).

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use ssx3_hud::eventselect::{self, Entry};
use ssx3_hud::online_map::{Ask, Marker, What};
use ssx3_online::lobby::{Offering, PeerKey};
use ssx3_online::msg::Activity;

use super::online::Online;

/// With the mod off (its resource gone: left, switched off), the overlays'
/// online map gone with it: the pause menu and the map the game's again.
pub(crate) fn off(online: Option<Res<Online>>, hud: Option<ResMut<crate::ui::hud::GameHud>>) {
    if online.is_none()
        && let Some(mut hud) = hud
        && hud.flow.overlays.online_map.is_some()
    {
        hud.flow.overlays.online_map = None;
    }
}

/// An event chosen on the map, to enter once the transport has us at its
/// location riding free: since when (our clock), and when we were seen
/// there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Enter {
    entry: Entry,
    since: f64,
    arrived: Option<f64>,
}

/// After arriving, how long before the event is entered (ms): the flight
/// over and the free ride on, as a drop waits.
const SETTLE: f64 = 1_500.0;
/// An event chosen and not entered by then is given up (ms).
const ENTER_MOST: f64 = 60_000.0;

/// What the map shows of a player: its peer id (ours: none), name,
/// location, what it does, its heat and progress (as its status says), its
/// invitation, and whether we may drop near it (or why not).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seen {
    pub key: Option<PeerKey>,
    pub name: String,
    pub location: u8,
    pub activity: Activity,
    pub heat: u8,
    pub progress: u8,
    pub offering: Option<Offering>,
    pub drop: Result<(), String>,
}

/// What a player is doing, in the map's words: "free riding", "in Snow
/// Jam (race), heat 2", "in the lodge".
pub(crate) fn status(activity: Activity, heat: u8) -> String {
    let heat = if heat > 0 { format!(", heat {heat}") } else { String::new() };
    match activity {
        Activity::FreeRide => "free riding".into(),
        Activity::Loading { event, .. } | Activity::Running { event, .. } => format!("in {}{heat}", super::online::event_name(event)),
        Activity::Done { event, .. } => format!("done with {}", super::online::event_name(event)),
        Activity::Continued { event, .. } => format!("in {}{heat}, between heats", super::online::event_name(event)),
        Activity::Lodge => "in the lodge".into(),
    }
}

/// The event a player's round is, while it rides one.
fn riding(a: Activity) -> Option<u8> {
    match a {
        Activity::Loading { event, .. } | Activity::Running { event, .. } | Activity::Continued { event, .. } => Some(event),
        _ => None,
    }
}

/// The markers (module docs): ours first, then each player's, then the
/// events: a player's open invitation (joinable, its countdown in its
/// words), and each event players ride a round of (under way, who rides).
/// `places`: the stream index's location names.
pub(crate) fn markers(seen: &[Seen], places: &[String], now: f64) -> Vec<Marker> {
    let place_of = |location: u8| super::online_invite::event_at(places, location).unwrap_or(location);
    let mut out: Vec<Marker> = seen
        .iter()
        .map(|s| {
            let what = match s.key {
                None => What::You,
                Some(_) => What::Player { drop: s.drop.clone() },
            };
            let who = if s.key.is_none() { "You" } else { s.name.as_str() };
            Marker {
                key: s.key.unwrap_or(0),
                name: s.name.clone(),
                // (At its event's start, inviting, it is still riding free.)
                label: match s.offering.filter(|o| o.open(now)) {
                    Some(o) => format!("{who}: starting {}", super::online::event_name(o.event)),
                    None => format!("{who}: {}", status(s.activity, s.heat)),
                },
                place: place_of(s.location),
                progress: (s.progress != 0xFF).then(|| f32::from(s.progress) / 254.0),
                what,
            }
        })
        .collect();
    for s in seen {
        if let (Some(k), Some(o)) = (s.key, s.offering.filter(|o| o.open(now))) {
            let left = ((o.until - now) / 1000.0).ceil().max(0.0);
            out.push(Marker { key: k, name: s.name.clone(), label: format!("Join {}'s {} ({left:.0} s)", s.name, eventselect::event_name(o.event)), place: o.event, progress: None, what: What::Event { event: o.event, open: true } });
        }
    }
    let mut under_way: Vec<(u8, PeerKey, Vec<&str>)> = Vec::new();
    for s in seen {
        let (Some(event), Some(k)) = (riding(s.activity), s.key) else { continue };
        if out.iter().any(|m| m.what == What::Event { event, open: true }) {
            continue;
        }
        match under_way.iter_mut().find(|u| u.0 == event) {
            Some(u) => u.2.push(&s.name),
            None => under_way.push((event, k, vec![&s.name])),
        }
    }
    for (event, k, names) in under_way {
        out.push(Marker { key: k, name: names[0].to_string(), label: format!("{} under way: {}", eventselect::event_name(event), names.join(", ")), place: event, progress: None, what: What::Event { event, open: false } });
    }
    out
}

/// The room as [`markers`] reads it: us, and each player met.
fn seen(online: &Online) -> Vec<Seen> {
    let l = &online.lobby;
    let free = online.free_now && l.offer.is_none() && l.joining.is_none();
    let us = Seen { key: None, name: l.my_name().to_string(), location: l.location, activity: l.activity, heat: l.heat, progress: l.progress, offering: None, drop: Err("that's you".into()) };
    std::iter::once(us)
        .chain(l.accepted().map(|(k, p)| Seen {
            key: Some(k),
            name: p.name().to_string(),
            location: p.location,
            activity: p.activity,
            heat: p.heat,
            progress: p.progress,
            offering: p.offering,
            drop: match super::online_invite::drop_refused(online, k, free) {
                Some(why) => Err(why),
                None => Ok(()),
            },
        }))
        .collect()
}

/// The entry `section_enter_event` takes for an event of a kind (its start
/// volume's: 2 race, 3 slope style, 4 big air, 5 half pipe).
fn start_entry(kind: u8) -> Option<u8> {
    match kind {
        0 => Some(2),
        1 => Some(3),
        2 => Some(4),
        3 => Some(5),
        _ => None,
    }
}

/// Whether a tool's map action waits (`SSX3_ONLINE_KEYS`): each until we
/// ride free; `mapjoin=<name>` and `mapevent=<name>` until that player's invitation is open,
/// `mapdrop=<name>` until we may drop near it.
pub(crate) fn script_waits(online: &Online, action: &str, now: f64) -> bool {
    let player = |name: &str| online.lobby.accepted().find(|(_, p)| p.name().eq_ignore_ascii_case(name));
    match action.split_once('=') {
        Some(("mapjoin" | "mapevent", name)) => !online.free_now || !player(name).is_some_and(|(_, p)| p.offering.is_some_and(|o| o.open(now))),
        Some(("mapdrop", name)) => !online.free_now || player(name).is_none_or(|(k, _)| super::online_invite::drop_refused(online, k, true).is_some()),
        Some(("mapshot", _)) => false,
        _ => !online.free_now,
    }
}

/// A tool's map action under way: the steps left (open, focus a marker,
/// Cross), one a frame or so.
#[derive(Default)]
pub(crate) struct MapSteps {
    steps: std::collections::VecDeque<Step>,
    wait: u32,
}

enum Step {
    Open,
    Focus(String, bool),
    Cross,
    Shot(String),
}

/// The online map each frame (module docs).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn online_map(
    mut commands: Commands,
    mut online: ResMut<Online>,
    hud: Option<ResMut<crate::ui::hud::GameHud>>,
    ride: Option<Res<crate::ride::Ride>>,
    mut scripts: Option<ResMut<crate::world::WorldScripts>>,
    state: Res<State<crate::mode::AppState>>,
    (keys, mouse, pads, args): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>, Query<&Gamepad>, Res<crate::Args>),
    (windows, cameras): (Query<&Window, With<PrimaryWindow>>, Query<(&Camera, &GlobalTransform), With<crate::ui::hud::HudCamera>>),
    mut steps: Local<MapSteps>,
    mut layer: ResMut<crate::ui::select_layer::SelectLayer>,
) {
    let online = &mut *online;
    let now = online.now();
    let mut outs = Vec::new();
    // In the front end (the lodge, its menus): told; back on the mountain,
    // free riding again.
    let app = *state.get();
    if app == crate::mode::AppState::FrontEnd && online.lobby.activity == Activity::FreeRide {
        outs.extend(online.lobby.set_activity(Activity::Lodge, now));
    } else if app == crate::mode::AppState::Race && online.lobby.activity == Activity::Lodge {
        outs.extend(online.lobby.set_activity(Activity::FreeRide, now));
    }
    let racing = app == crate::mode::AppState::Race;
    // How far down its course our rider is, and our heat: told with our
    // status (every few seconds).
    if let (Some(r), true) = (ride.as_deref(), racing) {
        let finish = r.race.course.finish;
        online.lobby.progress = r.race.racers.get(r.you).filter(|_| finish > 0.0).map_or(0xFF, |y| ((y.progress / finish).clamp(0.0, 1.0) * 254.0).round() as u8);
        online.lobby.heat = hud.as_deref().map_or(0, |h| {
            let i = &h.flow.overlays.info;
            if i.kind == 0 && online.lobby.round.is_some() { u8::try_from(i.heat.max(0)).unwrap_or(0) } else { 0 }
        });
    }
    let Some(mut hud) = hud.filter(|_| racing) else {
        online.send(outs);
        return;
    };
    let hud = &mut *hud;
    let markers = markers(&seen(online), &online.places, now);
    let om = hud.flow.overlays.online_map.get_or_insert_default();
    om.markers = markers;
    // What the map asked.
    for ask in std::mem::take(&mut om.asks) {
        match ask {
            Ask::Drop(k) => online.drop_ask = Some(k),
            Ask::Join(k) => match online.lobby.join_offer(k, now) {
                Ok(o) => {
                    let name = online.lobby.peers.get(&k).map_or("?", |p| p.name()).to_string();
                    online.say(format!("joining {name}'s event"));
                    outs.extend(o);
                }
                Err(e) => online.say(e),
            },
            Ask::Enter(entry) => {
                info!("online: {} chosen on the map: there by the transport, then entered", super::online::event_name(entry.event));
                online.enter = Some(Enter { entry, since: now, arrived: None });
            }
        }
    }
    for s in std::mem::take(&mut om.said) {
        online.say(s);
    }
    let open = om.open;
    // Its keys: M, or Select + Triangle (the Select layer's, in free ride);
    // L1 and R1 (Q, E, the shoulders) and the mouse while it's up.
    let free = hud.flow.overlays.info.kind == ssx3_race::event::kind::FREE_RIDE && hud.flow.state == 4;
    layer.offer(crate::ui::select_layer::Action::new("online-map", GamepadButton::North, "Online map", free && !open, 2));
    let combo = layer.take("online-map");
    let pads: Vec<&Gamepad> = pads.iter().filter(|_| !args.no_pad).collect();
    let mut want_open = (keys.just_pressed(KeyCode::KeyM) || combo) && !open;
    let mut cross = false;
    let mut focus = None;
    let mut script_open = false;
    // A tool's map actions, a step every few frames.
    for a in std::mem::take(&mut online.map_script) {
        let (verb, name) = a.split_once('=').unwrap_or((a.as_str(), ""));
        match verb {
            "map" => steps.steps.push_back(Step::Open),
            "mapjoin" | "mapdrop" => {
                // (Pictures on the way with `SSX3_ONLINE_SHOTS`: the marker
                // focused, the popup up.)
                let shots = online_shots().is_some();
                steps.steps.extend([Step::Open, Step::Focus(name.to_string(), verb == "mapjoin")]);
                steps.steps.extend(shots.then(|| Step::Shot(format!("{verb}-mark"))));
                steps.steps.push_back(Step::Cross);
                steps.steps.extend(shots.then(|| Step::Shot(format!("{verb}-popup"))));
                steps.steps.push_back(Step::Cross);
            }
            "mapfocus" => steps.steps.push_back(Step::Focus(name.to_string(), false)),
            "mapevent" => steps.steps.push_back(Step::Focus(name.to_string(), true)),
            "mapnext" => steps.steps.push_back(Step::Cross),
            "mapshot" => steps.steps.push_back(Step::Shot(name.to_string())),
            _ => online.say(format!("unknown map action {a:?}")),
        }
    }
    if steps.wait > 0 {
        steps.wait -= 1;
    } else if let Some(s) = steps.steps.pop_front() {
        steps.wait = 30;
        match s {
            Step::Open => {
                want_open |= !open;
                script_open = !open;
            }
            Step::Focus(name, event) => focus = Some((name, event)),
            Step::Cross => cross = true,
            Step::Shot(path) => {
                let path = match online_shots() {
                    Some(prefix) if !path.contains(['/', '\\']) => format!("{prefix}-{path}.png"),
                    _ => path,
                };
                info!("online: the map's picture: {path}");
                commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path));
            }
        }
    }
    let om = hud.flow.overlays.online_map.get_or_insert_default();
    if let Some((name, event)) = focus {
        om.focus = om.markers.iter().find(|m| m.name.eq_ignore_ascii_case(&name) && matches!(m.what, What::Event { .. }) == event).map(Marker::id);
    }
    if open {
        let l1 = keys.just_pressed(KeyCode::KeyQ) || pads.iter().any(|p| p.just_pressed(GamepadButton::LeftTrigger));
        let r1 = keys.just_pressed(KeyCode::KeyE) || pads.iter().any(|p| p.just_pressed(GamepadButton::RightTrigger));
        if mouse.just_pressed(MouseButton::Left)
            && let Some(at) = windows.single().ok().and_then(Window::cursor_position)
            && let Some((cam, gt)) = cameras.iter().next()
            && let Ok(p) = cam.viewport_to_world_2d(gt, at)
        {
            om.click = Some([p.x + 320.0, 240.0 - p.y]);
        }
        let k = &mut hud.map_keys;
        (k[0], k[1], k[2]) = (k[0] | l1, k[1] | r1, k[2] | cross);
    }
    if want_open {
        let s = hud.flow.state;
        if hud.flow.overlays.open_online_map(s) {
            info!("online: the online map opened");
        } else if script_open {
            // A tool's: tried again till it opens (a movie, the pause up).
            steps.steps.push_front(Step::Open);
        } else {
            online.say("the online map opens in free ride");
        }
    }
    // An event chosen on the map: once the transport has us at its location
    // riding free, entered as riding into its start (the start volume's
    // entry, `section_enter_event`), which invites the room.
    if let Some(mut e) = online.enter {
        let here = ride.as_deref().is_some_and(|r| super::online_invite::event_at(&online.places, r.location) == Some(e.entry.event));
        if now - e.since > ENTER_MOST || online.lobby.round.is_some() {
            online.enter = None;
        } else if online.free_now && here && hud.flow.state == 4 && !hud.flow.overlays.paused() {
            let at = *e.arrived.get_or_insert(now);
            if now - at >= SETTLE {
                online.enter = None;
                if let (Some(entry), Some(r), Some(s)) = (start_entry(e.entry.kind), ride.as_deref(), scripts.as_deref_mut()) {
                    info!("online: entering {} chosen on the map", super::online::event_name(e.entry.event));
                    s.scripts.ride_states.push((r.you, entry));
                }
            } else {
                online.enter = Some(e);
            }
        } else {
            online.enter = Some(e);
        }
    }
    online.send(outs);
}

/// `SSX3_ONLINE_SHOTS`'s prefix, if a tool gave one.
fn online_shots() -> Option<String> {
    std::env::var("SSX3_ONLINE_SHOTS").ok().filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Vec<String> {
        // The stream index's names by location: 0 Snow Jam's course, 1
        // Metro-City's, 2 Happiness.
        ["ARA1", "BRA2", "ABC1"].map(String::from).to_vec()
    }

    fn player(key: PeerKey, name: &str, location: u8, activity: Activity) -> Seen {
        Seen { key: Some(key), name: name.into(), location, activity, heat: 0, progress: 0xFF, offering: None, drop: Ok(()) }
    }

    #[test]
    fn markers_say_where_each_player_is_and_what_it_does() {
        let us = Seen { key: None, name: "Ann".into(), location: 2, activity: Activity::FreeRide, heat: 0, progress: 127, offering: None, drop: Err("that's you".into()) };
        let bob = Seen { heat: 2, progress: 254, ..player(7, "Bob", 0, Activity::Running { event: 0, round: 3 }) };
        let cid = player(9, "Cid", 1, Activity::Lodge);
        let m = markers(&[us, bob, cid], &places(), 0.0);
        assert_eq!(m[0].label, "You: free riding");
        assert_eq!((m[0].place, m[0].what.clone()), (14, What::You));
        assert!((m[0].progress.unwrap() - 0.5).abs() < 0.01);
        assert_eq!(m[1].label, "Bob: in Snow Jam (race), heat 2");
        assert_eq!((m[1].place, m[1].progress), (0, Some(1.0)));
        assert_eq!(m[2].label, "Cid: in the lodge");
        assert_eq!((m[2].place, m[2].progress), (1, None));
        // Bob's round: its event marked under way.
        assert_eq!(m[3].what, What::Event { event: 0, open: false });
        assert_eq!(m[3].label, "Snow Jam under way: Bob");
        assert_eq!(m.len(), 4);
    }

    #[test]
    fn an_open_invitation_is_a_joinable_mark_till_its_countdown_ends() {
        let offering = Offering { id: 1, event: 1, circuit: true, location: 1, until: 20_000.0 };
        let mut dan = player(4, "Dan", 1, Activity::FreeRide);
        dan.offering = Some(offering);
        let m = markers(std::slice::from_ref(&dan), &places(), 5_000.0);
        assert_eq!(m[1].what, What::Event { event: 1, open: true });
        assert_eq!((m[1].key, m[1].place), (4, 1));
        assert_eq!(m[1].label, "Join Dan's Metro-City (15 s)");
        assert_eq!(m[1].question(), Ok("Join Dan's Metro-City?".into()));
        // Over (its countdown run out, or its round begun): under way once
        // its players ride it, no mark before.
        assert_eq!(markers(std::slice::from_ref(&dan), &places(), 20_000.0).len(), 1);
        dan.activity = Activity::Loading { event: 1, round: 1 };
        let m = markers(std::slice::from_ref(&dan), &places(), 21_000.0);
        assert_eq!(m[1].what, What::Event { event: 1, open: false });
        assert!(m[1].question().is_err());
    }

    #[test]
    fn a_player_we_cant_drop_near_says_why() {
        let mut eve = player(5, "Eve", 0, Activity::Running { event: 0, round: 1 });
        eve.drop = Err("Eve is in an event".into());
        let m = markers(&[eve], &places(), 0.0);
        assert_eq!(m[0].question(), Err("Eve is in an event".into()));
    }

    #[test]
    fn only_world_circuit_events_are_entered_from_their_starts() {
        assert_eq!(start_entry(0), Some(2));
        assert_eq!(start_entry(3), Some(5));
        assert_eq!(start_entry(4), None);
        assert_eq!(start_entry(5), None);
    }
}
