//! The `online` mod's free ride together (`docs/online.md`, *Events from
//! the free ride*, *Dropping near a player*): each player rides its own
//! World Circuit free ride, and
//!
//! - **entering an event the game's way** (riding into its start,
//!   `section_enter_event`: the flow leaves free ride for the event's set-up
//!   in place) invites the others ([`ssx3_online::invite`]): the starter's
//!   screen before the race holds its Continue ([`StartGate`]) until every
//!   answer is in or the countdown ends; with nobody joining it rides the
//!   event alone, as the game would; with players joining it runs their
//!   round (a World Circuit race's heats raced together, or a score event's
//!   runs side by side: `crate::mods::online`'s rounds). The invitees see a
//!   prompt (Cross or Enter yes, Circle or Backspace no) and ride on
//!   meanwhile. After the round each player is put back where it was
//!   (its free ride loaded again, then [`DropTo::Back`]).
//! - **dropping near a player** ([`DropTo::Player`]): travelled to its
//!   location as the transport map travels (`Flow::transport_to`, on our
//!   own career: refused if it hasn't the place open), then the reset's
//!   screen transition (`transition_start`, the fade out and in) and, at
//!   its darkest, our rider placed a few metres behind the other player
//!   facing its way, as the transport places a rider (`rider_reset_to_start`:
//!   on the ground under the point, riding off at 833 cm/s), the camera
//!   snapped behind it.

use bevy::prelude::*;
use ssx3_online::lobby::PeerKey;
use ssx3_online::msg::Activity;

use super::online::{Online, StartGate};

/// A place on the mountain to drop at: its location, a point (cm, game
/// space) and the way to face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    pub location: u8,
    pub pos: Vec3,
    pub dir: Vec3,
}

/// Where a drop goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DropTo {
    /// Near another player (behind it, its way).
    Player(PeerKey),
    /// Back where we were before a round (our free ride again).
    Back(Spot),
}

/// A drop under way: where to, since when (our clock), the transport asked
/// (to that event), when we were seen arrived, and when the fade began.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Dropping {
    pub to: DropTo,
    since: f64,
    travel: Option<u8>,
    arrived: Option<f64>,
    fade: Option<f64>,
}

impl Dropping {
    pub(crate) fn new(to: DropTo, now: f64) -> Dropping {
        Dropping { to, since: now, travel: None, arrived: None, fade: None }
    }
}

/// How far behind the other player we land (cm).
const BEHIND: f32 = 500.0;
/// After the transport's arrival, how long before the drop (ms): the
/// flight over and the free ride on.
const SETTLE: f64 = 1_500.0;
/// The drop's point is this high over the other player's (cm): the
/// ground looked for under it up to 2 m above (`Board::placed`), so a slope
/// rising behind the player still has its snow found.
const LIFT: f32 = 250.0;
/// The starter goes back this long before it entered the event (ms).
const BEFORE_ENTRY: f64 = 8_000.0;
/// A drop not done by then is given up (ms).
const DROP_MOST: f64 = 90_000.0;

/// The events table's entry at `location` (its name in the stream index,
/// `locations`), if the transport goes there.
pub(crate) fn event_at(locations: &[String], location: u8) -> Option<u8> {
    let name = locations.get(usize::from(location))?;
    ssx3_hud::eventselect::EVENTS.iter().position(|e| e.1.eq_ignore_ascii_case(name)).map(|k| k as u8)
}

/// Where a location is, as the panels say it: "Peak 1, Snow Jam".
pub(crate) fn place_name(locations: &[String], location: u8) -> String {
    match event_at(locations, location).and_then(|e| ssx3_hud::eventselect::EVENTS.get(usize::from(e))) {
        Some((name, _, peak)) => format!("Peak {}, {name}", peak + 1),
        None => locations.get(usize::from(location)).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("location {location}")),
    }
}

/// Game space (cm, Z up) from Bevy's (m, Y up): `crate::world::to_bevy`
/// undone.
fn to_game(p: Vec3) -> Vec3 {
    Vec3::new(p.x, -p.z, p.y) * 100.0
}

/// Where to put our rider near a player whose rider is at `pos` moving
/// `vel` (cm, cm/s; facing `facing` when slow): `BEHIND` back along its
/// way, facing it.
fn behind(pos: Vec3, vel: Vec3, facing: Vec3) -> (Vec3, Vec3) {
    let flat = Vec3::new(vel.x, vel.y, 0.0);
    let dir = if flat.length() > 100.0 { flat.normalize() } else { Vec3::new(facing.x, facing.y, 0.0).normalize_or(Vec3::X) };
    (pos - dir * BEHIND + Vec3::Z * LIFT, dir)
}

/// A player's rider as its latest news has it: its place, velocity and
/// facing (game space), its location.
fn player_at(online: &Online, key: PeerKey, now: f64) -> Option<(u8, Vec3, Vec3, Vec3)> {
    let p = online.lobby.peers.get(&key)?;
    let s = p.timeline.sample(now).or_else(|| p.timeline.newest().cloned())?;
    let pos = to_game(s.pos);
    let vel = s.fx.as_ref().map_or_else(|| to_game(s.vel), |f| f.velocity);
    // The model's root faces its local +Y (`rider_place`'s yaw less a quarter turn), in game axes under the Bevy turn.
    let facing = to_game(s.rot * Vec3::Y);
    Some((s.location, pos, vel, facing))
}

/// Why we can't drop near `key` now, if we can't.
pub(crate) fn drop_refused(online: &Online, key: PeerKey, free: bool) -> Option<String> {
    let name = online.lobby.peers.get(&key).map_or("?", |p| p.name());
    if !free {
        return Some("not during events: drop from the free ride".into());
    }
    let p = online.lobby.peers.get(&key).filter(|p| p.accepted())?;
    if p.activity != Activity::FreeRide {
        return Some(format!("{name} is in an event"));
    }
    if p.timeline.newest().is_none() {
        return Some(format!("no news of {name}'s rider yet"));
    }
    None
}

/// Our free ride now: World Circuit's (or Quick Play's) free ride riding
/// (the flow's state 4), not in a round or a race together, no invitation
/// of ours open.
pub(crate) fn riding_free(online: &Online, ride: Option<&crate::ride::Ride>, hud: Option<&crate::ui::hud::GameHud>, racing: bool, together: bool) -> bool {
    racing && !together && ride.is_some() && hud.is_some_and(|h| h.flow.overlays.info.kind == ssx3_race::event::kind::FREE_RIDE && h.flow.state == 4) && !online.riding_round() && online.lobby.offer.is_none()
}

/// The invitations, each frame after the rounds (`crate::mods::online`'s
/// `flow`): ours made as we enter an event from the free ride and decided,
/// one to us answered (Cross or Enter yes, Circle or Backspace no; the
/// tools' `SSX3_ONLINE_KEYS` `accept`, `decline`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn invitations(
    mut online: ResMut<Online>,
    ride: Option<Res<crate::ride::Ride>>,
    hud: Option<Res<crate::ui::hud::GameHud>>,
    state: Res<State<crate::mode::AppState>>,
    mut gate: ResMut<StartGate>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    (args, career, together, leaving): (Res<crate::Args>, Res<crate::save::Career>, Option<Res<super::online_race::OnlineRace>>, Option<Res<crate::mode::RaceLeave>>),
    mut was_free: Local<bool>,
) {
    let online = &mut *online;
    let now = online.now();
    let racing = *state.get() == crate::mode::AppState::Race && ride.is_some();
    let free = riding_free(online, ride.as_deref(), hud.as_deref(), racing, together.is_some());
    online.lobby.free = free && online.lobby.round.is_none() && online.lobby.joining.is_none();
    online.free_now = free;
    if let Some(r) = ride.as_deref() {
        if online.places.is_empty() {
            online.places = r.events.locations.clone();
        }
        if free && let Some(you) = r.race.racers.get(r.you) {
            let spot = Spot { location: r.location, pos: you.board.pos, dir: you.board.heading };
            online.last_free = Some(spot);
            if online.free_trail.back().is_none_or(|(t, _)| now - t >= 500.0) {
                online.free_trail.push_back((now, spot));
            }
            while online.free_trail.front().is_some_and(|(t, _)| now - t > BEFORE_ENTRY + 2_000.0) {
                online.free_trail.pop_front();
            }
        }
    }
    let mut outs = Vec::new();
    // Into an event from our free ride, the game's way: the room invited.
    if *was_free
        && !free
        && racing
        && leaving.is_none()
        && together.is_none()
        && online.lobby.round.is_none()
        && let Some(h) = hud.as_deref()
        && h.flow.overlays.info.mode == 0
        && h.flow.overlays.info.kind <= 3
        && matches!(h.flow.state, 1 | 2 | 4)
        && let Ok(event) = u8::try_from(h.flow.overlays.info.event_id)
    {
        let location = ride.as_deref().map_or(0, |r| r.location);
        // Back after the round: where we rode a few seconds before the
        // start (on its location), not in its volume again.
        online.entry_spot = online.free_trail.iter().filter(|(t, s)| now - t >= BEFORE_ENTRY && s.location == location).map(|(_, s)| *s).next_back().or(online.last_free);
        match online.lobby.invite(event, true, location, now) {
            Ok(o) => {
                *gate = StartGate { hold: true, ..default() };
                online.say(format!("entering {}: the room invited (the start waits {:.0} s for their answers)", super::online::event_name(event), ssx3_online::invite::INVITE_FOR / 1000.0));
                outs.extend(o);
            }
            Err(e) => info!("online: {} ridden alone ({e})", super::online::event_name(event)),
        }
    }
    *was_free = free;
    // Our invitation: called off if our event is left, else decided.
    if let Some(offer) = online.lobby.offer.clone() {
        let still = racing && hud.as_deref().is_some_and(|h| h.flow.overlays.info.kind != ssx3_race::event::kind::FREE_RIDE && matches!(h.flow.state, 1 | 2 | 4));
        let name = super::online::event_name(offer.event);
        if !still {
            outs.extend(online.lobby.close_offer(&[]));
            online.entry_spot = None;
            *gate = StartGate::default();
            online.say(format!("{name} left: the invitation is off"));
        } else if online.lobby.offer_decided(now) {
            let race = ssx3_online::lobby::race_event(offer.event);
            let yes = offer.accepted(if race { ssx3_online::msg::MAX_RACERS - 1 } else { usize::MAX });
            let me = online.lobby.key.unwrap_or(0);
            let seats: Vec<PeerKey> = std::iter::once(me).chain(yes.iter().copied()).collect();
            let names: Vec<String> = yes.iter().map(|k| online.lobby.peers.get(k).map_or("?", |p| p.name()).to_string()).collect();
            let started = if yes.is_empty() {
                Err("nobody joined".to_string())
            } else if race {
                super::online::start_invited_circuit(online, &career, offer.event, seats, now)
            } else {
                online.lobby.start_invited_score(offer.event, offer.circuit, now, seats)
            };
            match started {
                Ok(o) => {
                    outs.extend(o);
                    outs.extend(online.lobby.close_offer(&yes));
                    online.say(format!("{name} with {}: loading it together", names.join(", ")));
                }
                Err(e) => {
                    outs.extend(online.lobby.close_offer(&[]));
                    online.entry_spot = None;
                    *gate = StartGate::default();
                    online.say(format!("{name}: {e}, riding it alone"));
                }
            }
        }
    }
    // An invitation to us: our answer.
    if online.lobby.invite.as_ref().is_some_and(|i| i.open(now)) {
        let pads = pads.iter().filter(|_| !args.no_pad);
        let (mut yes, mut no) = (keys.just_pressed(KeyCode::Enter), keys.just_pressed(KeyCode::Backspace));
        for p in pads {
            yes |= p.just_pressed(GamepadButton::South);
            no |= p.just_pressed(GamepadButton::East);
        }
        if let Some(a) = online.answer.take() {
            (yes, no) = (a, !a);
        }
        if yes || no {
            let i = online.lobby.invite.clone().unwrap_or_else(|| unreachable!());
            info!("online: {} {}'s {}", if yes { "joining" } else { "declining" }, i.name, super::online::event_name(i.event));
            outs.extend(online.lobby.answer_invite(yes, now));
        }
    }
    online.send(outs);
}

/// Drops (module docs): near a player asked for, or back where we were
/// after a round; travelled to the place first if it is another location.
#[allow(clippy::too_many_arguments)]
pub(crate) fn drops(
    mut online: ResMut<Online>,
    mut ride: Option<ResMut<crate::ride::Ride>>,
    mut hud: Option<ResMut<crate::ui::hud::GameHud>>,
    state: Res<State<crate::mode::AppState>>,
    career: Res<crate::save::Career>,
    together: Option<Res<super::online_race::OnlineRace>>,
    leaving: Option<Res<crate::mode::RaceLeave>>,
) {
    let online = &mut *online;
    let now = online.now();
    let racing = *state.get() == crate::mode::AppState::Race && ride.is_some() && leaving.is_none();
    // (Our own invitation open doesn't count: we're at an event's start.)
    let free = racing && together.is_none() && hud.as_deref().is_some_and(|h| h.flow.overlays.info.kind == ssx3_race::event::kind::FREE_RIDE && h.flow.state == 4) && !online.riding_round();
    // Asked: near a player.
    if let Some(key) = online.drop_ask.take() {
        match drop_refused(online, key, free && online.lobby.offer.is_none() && online.lobby.joining.is_none()) {
            Some(why) => online.say(format!("can't drop: {why}")),
            None => {
                let name = online.lobby.peers.get(&key).map_or("?", |p| p.name()).to_string();
                info!("online: dropping near {name}");
                online.dropping = Some(Dropping::new(DropTo::Player(key), now));
            }
        }
    }
    // Back from a round: where we were.
    if free
        && online.dropping.is_none()
        && let Some(spot) = online.return_to.take()
    {
        online.dropping = Some(Dropping::new(DropTo::Back(spot), now));
    }
    let Some(mut d) = online.dropping else { return };
    if now - d.since > DROP_MOST {
        online.say("the drop took too long: given up");
        online.dropping = None;
        return;
    }
    // Wait for the free ride (a load, the transport's flight).
    let (Some(r), Some(h)) = (ride.as_deref_mut(), hud.as_deref_mut()) else { return };
    if !free {
        d.arrived = None;
        online.dropping = Some(d);
        return;
    }
    // A player not on the snow (a menu, the transport's flight, a
    // cinematic acting its rider: its ghost hidden) is waited for.
    if let DropTo::Player(key) = d.to
        && !online.lobby.peers.get(&key).and_then(|p| p.timeline.newest()).is_some_and(|s| s.shown)
    {
        online.dropping = Some(d);
        return;
    }
    // Where to.
    let target = match d.to {
        DropTo::Player(key) => match player_at(online, key, now) {
            Some((location, pos, vel, facing)) if online.lobby.peers.get(&key).is_some_and(|p| p.accepted() && p.activity == Activity::FreeRide) => {
                let (pos, dir) = behind(pos, vel, facing);
                Spot { location, pos, dir }
            }
            _ => {
                online.say("can't drop: the other player left the free ride");
                online.dropping = None;
                return;
            }
        },
        DropTo::Back(spot) => spot,
    };
    // Another location: the transport there first, on our career.
    if target.location != r.location {
        if d.travel.is_some() {
            // On the way (or arrived somewhere else: the place moved on).
            if now - d.since > DROP_MOST / 2.0 {
                online.say("can't drop: the transport didn't get there");
                online.dropping = None;
            } else {
                online.dropping = Some(d);
            }
            return;
        }
        let Some(event) = event_at(&r.events.locations, target.location) else {
            online.say(format!("can't drop: {} isn't a place the transport goes", place_name(&r.events.locations, target.location)));
            online.dropping = None;
            return;
        };
        let character = r.race.racers.get(r.you).map_or(4, |x| x.board.character);
        if let Some(why) = career.event_shut(character, event) {
            online.say(format!("can't travel to {}: {why}", place_name(&r.events.locations, target.location)));
            online.dropping = None;
            return;
        }
        info!("online: the transport to {} for the drop", place_name(&r.events.locations, target.location));
        h.flow.transport_to(event);
        d.travel = Some(event);
        online.dropping = Some(d);
        return;
    }
    // Arrived (or there already): settled a moment, the fade, then placed
    // at its darkest.
    let arrived = *d.arrived.get_or_insert(now);
    if d.travel.is_some() && now - arrived < SETTLE {
        online.dropping = Some(d);
        return;
    }
    let Some(fade) = d.fade else {
        r.transition = Some(0.0);
        r.cine.nis.fade = None;
        d.fade = Some(now);
        online.dropping = Some(d);
        return;
    };
    let dark = r.transition.is_none_or(|t| t >= crate::ride::TRANSITION.0) || now - fade > 1_000.0;
    if !dark {
        online.dropping = Some(d);
        return;
    }
    let you = r.you;
    r.race.reset_to_start(&r.world, you, target.pos, target.dir);
    // No ground under the point behind (a cliff, a gap): on the player's
    // own line instead, where it was.
    if !r.race.racers.get(you).is_some_and(|x| x.board.grounded)
        && let DropTo::Player(key) = d.to
        && let Some((_, pos, _, _)) = player_at(online, key, now)
    {
        info!("online: no ground behind the player ({:.0?}): on its own spot", target.pos);
        r.race.reset_to_start(&r.world, you, pos + Vec3::Z * LIFT, target.dir);
    }
    let at = crate::ride::camera_target(r, you);
    if let Some(c) = r.camera.as_mut() {
        c.restart(&at);
        r.cam_prev = (c.view, c.look);
    }
    let what = match d.to {
        DropTo::Player(key) => format!("dropped near {}", online.lobby.peers.get(&key).map_or("?", |p| p.name())),
        DropTo::Back(_) => "back where we were".to_string(),
    };
    info!("online: {what} ({}; at {:.0?})", place_name(&r.events.locations, target.location), r.race.racers.get(you).map(|x| x.board.pos));
    online.say(what);
    online.dropped += 1;
    online.dropped_at = Some((now, matches!(d.to, DropTo::Back(_))));
    online.dropping = None;
}

/// The invitation's prompt (top middle, in the overlay's look): to us, the
/// starter's event and where, our keys and the countdown; ours, who has
/// answered.
#[derive(Component)]
pub(crate) struct InvitePrompt;

/// The prompt's row (its whole width, the panel in its middle).
#[derive(Component)]
pub(crate) struct InviteRow;

/// The prompt's width at most (`vmin`): its lines wrapped to it.
const PROMPT_WIDTH: f32 = 90.0;

pub(crate) fn prompt(mut commands: Commands, online: Res<Online>, mut q: Query<&mut Text, With<InvitePrompt>>, mut row: Query<&mut Node, With<InviteRow>>) {
    use crate::ui::overlay::style;
    use bevy::text::FontSize;
    let (Ok(mut text), Ok(mut node)) = (q.single_mut(), row.single_mut()) else {
        // Bottom middle, above the HUD's corners: clear of the lobby's
        // panel and the screens' frames. Wrapped here (`bevy_ui`'s own
        // wrapping measures a wrapped line's height short).
        commands
            .spawn((InviteRow, Node { position_type: PositionType::Absolute, left: px(0.0), right: px(0.0), bottom: vmin(16.0), justify_content: JustifyContent::Center, display: Display::None, ..default() }))
            .with_children(|c| {
                c.spawn(super::online::panel_node(Node::default())).with_children(|c| {
                    c.spawn((InvitePrompt, Text::new(""), TextFont { font_size: FontSize::VMin(style::NORMAL), ..default() }, TextLayout::no_wrap(), TextColor(style::TEXT)));
                });
            });
        return;
    };
    let t = super::online::wrap(&prompt_text(&online, online.now()), super::online::columns(PROMPT_WIDTH, style::NORMAL));
    let d = if t.is_empty() { Display::None } else { Display::Flex };
    if node.display != d {
        node.display = d;
    }
    if text.0 != t {
        text.0 = t;
    }
}

/// The prompt's text (empty: none).
pub(crate) fn prompt_text(online: &Online, now: f64) -> String {
    let l = &online.lobby;
    let place = |loc: u8| place_name(&online.places, loc);
    if let Some(i) = &l.invite {
        let what = format!("{} is starting {} ({})", i.name, super::online::event_name(i.event), place(i.location));
        return match (&i.cannot, i.answer) {
            (Some(why), _) => format!("{what}\nYou can't join: {why}."),
            (None, Some(true)) => format!("{what}\nJoining: waiting for the start..."),
            (None, Some(false)) => String::new(),
            (None, None) => format!("{what} - join?\n[Cross / Enter] Yes    [Circle / Backspace] No    {:.0} s", i.left_s(now)),
        };
    }
    if l.joining.is_some() {
        return "Joining: waiting for the start...".into();
    }
    if let Some(o) = &l.offer {
        use ssx3_online::invite::Answer;
        let who: Vec<String> = o
            .answers
            .iter()
            .map(|(k, a)| {
                let n = l.peers.get(k).map_or("?", |p| p.name());
                let s = match a {
                    Answer::Waiting => "...",
                    Answer::Yes(_) => "joins",
                    Answer::No => "declined",
                    Answer::Cannot => "can't join",
                    Answer::Gone => "left",
                };
                format!("{n} {s}")
            })
            .collect();
        return format!("Inviting the room to {}: {}\nThe start waits {:.0} s at most", super::online::event_name(o.event), who.join(", "), o.left_s(now));
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_named_by_their_event_and_peak() {
        let names: Vec<String> = ["TRANSP", "ARA1", "ABC1", "C", "XYZ"].iter().map(|s| s.to_string()).collect();
        assert_eq!(event_at(&names, 1), Some(0));
        assert_eq!(place_name(&names, 1), "Peak 1, Snow Jam");
        assert_eq!(place_name(&names, 2), "Peak 1, Happiness");
        assert_eq!(place_name(&names, 3), "Peak 2, Yellow Mid Station");
        assert_eq!(place_name(&names, 4), "XYZ");
        assert_eq!(place_name(&names, 9), "location 9");
    }

    #[test]
    fn the_drop_is_behind_the_player_its_way() {
        let (p, d) = behind(Vec3::new(1000.0, 0.0, 50.0), Vec3::new(0.0, 2000.0, -300.0), Vec3::X);
        assert_eq!(d, Vec3::Y);
        assert_eq!(p, Vec3::new(1000.0, -BEHIND, 50.0 + LIFT));
        // At rest: its facing.
        let (_, d) = behind(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, -3.0, 1.0));
        assert_eq!(d, -Vec3::Y);
        assert_eq!(to_game(crate::world::to_bevy([100.0, -250.0, 50.0])), Vec3::new(100.0, -250.0, 50.0));
    }
}
