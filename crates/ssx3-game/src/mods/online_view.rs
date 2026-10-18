//! The `online` mod's things on screen besides the riders (`docs/online.md`):
//! the name tags over the other players' riders (the ghosts, and in a race
//! together the other players' racers, never the AI's), hidden by the
//! world, and the online panel (who is connected, each one's round trip,
//! a race's rollbacks a second; 7 shows and hides it). Both are drawn by
//! the HUD in the game's own UI (`super::online_hud`, `ssx3_hud::online_ui`).

use std::time::Instant;

use bevy::prelude::*;
use ssx3_hud::online_ui::{self, Line};
use ssx3_online::lobby::PeerKey;

use super::online::Online;
use super::online_hud::{OnlineHud, Tag};
use super::online_race::OnlineRace;
use crate::rider::Rider;

/// Whose tag: a ghost's (its peer), or a racer's in a race together (its
/// slot).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TagOf {
    Ghost(PeerKey),
    Slot(usize),
}

/// A name tag, and how much of it shows (it fades as the world hides it).
#[derive(Component)]
pub(crate) struct NameTag {
    of: TagOf,
    name: String,
    shown: f32,
}

/// A tag's scale at its nearest (× the glyph texts' 0.7 of `fefont`), and
/// its least.
const TAG_MOST: f32 = 0.8;
const TAG_LEAST: f32 = 0.55;
/// The distance (m) a tag is at its nearest size within, and past which it
/// isn't shown.
const TAG_NEAR: f32 = 12.0;
const TAG_FAR: f32 = 220.0;
/// How quickly a tag fades in or out (its share a second).
const FADE: f32 = 8.0;
/// The ray to the head stops this short of it (cm): the rider's own board
/// and the snow under it don't hide it.
const RAY_SHORT: f32 = 80.0;
/// A tag's foot over the head (in the 640 × 480 space).
const TAG_LIFT: f32 = 4.0;

/// A name tag over a rider, hidden until placed.
pub(crate) fn spawn_tag(commands: &mut Commands, name: &str, of: TagOf) -> Entity {
    commands.spawn(NameTag { of, name: name.to_string(), shown: 0.0 }).id()
}

/// In a race together, a tag for each other player's racer (not ours, not
/// the AI's); none outside one.
pub(crate) fn race_tags(mut commands: Commands, race: Option<Res<OnlineRace>>, tags: Query<(Entity, &NameTag)>, epoch: Res<crate::mode::RaceEpoch>, mut made: Local<Option<(u32, u32)>>) {
    let want = race.as_ref().map(|r| (r.round, epoch.0));
    if *made == want {
        return;
    }
    for (e, t) in &tags {
        if matches!(t.of, TagOf::Slot(_)) {
            commands.entity(e).despawn();
        }
    }
    *made = want;
    let Some(race) = race else { return };
    for (k, seat) in race.seats.riders.iter().enumerate().filter(|&(k, _)| k != race.seats.me) {
        spawn_tag(&mut commands, &seat.name, TagOf::Slot(k));
    }
}

/// The tags placed over their riders' heads, where the race's camera sees
/// them (in the HUD's 640 × 480 space, through its camera), sized by
/// distance, faded out where the world (the collision world's solid
/// triangles, along the line from the camera's eye) hides the head, or the
/// rider is far.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn place_tags(
    mut online: ResMut<Online>,
    shown_hud: Option<ResMut<OnlineHud>>,
    ride: Option<Res<crate::ride::Ride>>,
    frame: Res<crate::render::present::Frame>,
    time: Res<Time<Real>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    (cams, hud_cams): (Query<(&Camera, &Transform, &Projection), With<crate::ride::ChaseCam>>, Query<(&Camera, &GlobalTransform), With<crate::ui::hud::HudCamera>>),
    globals: Query<&GlobalTransform>,
    riders: Query<(Entity, &Rider, Option<&crate::ride::RacerIndex>, &InheritedVisibility)>,
    mut tags: Query<&mut NameTag>,
    hud: Option<Res<crate::ui::hud::GameHud>>,
) {
    let Some(mut shown_hud) = shown_hud else { return };
    shown_hud.tags.clear();
    // An overlay that hides the HUD (the results screens, the pause) hides
    // the tags too.
    let covered = hud.as_deref().is_some_and(|h| h.flow.overlays.hide > 0);
    let scale = windows.single().map_or(1.0, |w| w.scale_factor());
    let cam = cams.iter().find(|(c, _, _)| c.is_active);
    let hud_cam = hud_cams.iter().next();
    let now = online.now();
    let dt = time.delta_secs().min(0.1);
    let (mut any, mut near) = (false, f32::INFINITY);
    let (mut race_shown, mut race_hidden) = (false, false);
    for mut tag in &mut tags {
        // The rider's model: the ghost's, or racer k's.
        let root = match tag.of {
            TagOf::Ghost(key) => online.ghost_root(key).filter(|g| g.1).map(|g| g.0),
            TagOf::Slot(k) => riders.iter().find(|r| r.2.is_some_and(|i| i.0 == k)).map(|r| r.0),
        };
        let rider = root.and_then(|e| riders.get(e).ok()).filter(|r| r.3.get());
        // Over the head (its joint, else 2 m over the model's root).
        let at = rider.and_then(|(e, r, _, _)| {
            let head = r.flap_bones[0].and_then(|j| r.joints.get(j)).and_then(|&j| globals.get(j).ok());
            match head {
                Some(h) => Some(h.translation() + Vec3::Y * 0.45),
                None => globals.get(e).ok().map(|g| g.translation() + Vec3::Y * 2.0),
            }
        });
        let seen = cam.zip(at).and_then(|((c, ct, p), at)| {
            let distance = ct.translation.distance(at);
            if distance > TAG_FAR {
                return None;
            }
            // Through the race camera as it is placed this frame, then
            // where its picture is in the window, then where that is in
            // the HUD's space.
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
            let (hc, hg) = hud_cam?;
            let p = hc.viewport_to_world_2d(hg, in_window / scale).ok()?;
            Some(([p.x + 320.0, 240.0 - p.y], distance, hidden(ride.as_deref(), ct.translation, at)))
        });
        let target = if seen.is_some_and(|s| !s.2) && !covered { 1.0 } else { 0.0 };
        if matches!(tag.of, TagOf::Slot(_)) {
            race_hidden |= seen.is_some_and(|s| s.2);
            race_shown |= target == 1.0 && tag.shown > 0.9;
        }
        tag.shown = if target > tag.shown { (tag.shown + FADE * dt).min(target) } else { (tag.shown - FADE * dt).max(target) };
        let Some((p, distance, _)) = seen.filter(|_| tag.shown > 0.01) else { continue };
        if matches!(tag.of, TagOf::Ghost(_)) && tag.shown > 0.5 {
            any = true;
            near = near.min(distance);
        }
        let size = (TAG_MOST * TAG_NEAR / distance.max(1.0)).clamp(TAG_LEAST, TAG_MOST);
        let argb = match tag.of {
            TagOf::Ghost(_) => online_ui::BLUE,
            TagOf::Slot(_) => online_ui::AMBER,
        };
        // A ghost whose player has its game paused in the free ride
        // (`super::online_pause`): marked.
        let paused = match tag.of {
            TagOf::Ghost(key) => online.lobby.peers.get(&key).is_some_and(|p| p.paused),
            TagOf::Slot(_) => false,
        };
        let name = super::online_pause::tag_name(&tag.name, paused);
        shown_hud.tags.push(Tag { name, at: [p[0], p[1] - TAG_LIFT], scale: size, argb, alpha: tag.shown });
    }
    let since = |on: bool, s: Option<f64>| if on { s.or(Some(now)) } else { None };
    online.race_tag_since = since(race_shown, online.race_tag_since);
    online.tag_hidden_since = since(race_hidden, online.tag_hidden_since);
    online.tag_near = near;
    online.tag_since = match (any, online.tag_since) {
        (true, None) => Some(now),
        (true, s) => s,
        (false, _) => None,
    };
}

/// Whether the world hides the point `at` from the eye (Bevy space): a
/// solid triangle of the race's collision world on the line between them.
fn hidden(ride: Option<&crate::ride::Ride>, eye: Vec3, at: Vec3) -> bool {
    let Some(ride) = ride else { return false };
    let (from, to) = (crate::fx::spray::game(eye) * 100.0, crate::fx::spray::game(at) * 100.0);
    let length = from.distance(to);
    if length <= RAY_SHORT {
        return false;
    }
    let dir = (to - from) / length;
    ride.world.raycast(from, dir, length - RAY_SHORT).is_some()
}

/// The online panel hidden (7, or the Online tab's row: kept for the run).
#[derive(Resource, Default)]
pub(crate) struct NetHidden(pub(crate) bool);

/// The rollbacks a second as last measured (the count then, since when).
#[derive(Default)]
pub(crate) struct NetShown {
    rate: Option<(Instant, u64, f64)>,
}

/// The online panel's lines (`super::online_hud`): the room (or the
/// connection's state), who is connected (and where), each one's round
/// trip; in a race together each player's slot, the rollbacks a second
/// and the deepest. 7 shows and hides it.
pub(crate) fn net_panel(
    online: Res<Online>,
    race: Option<Res<OnlineRace>>,
    keys: Res<ButtonInput<KeyCode>>,
    replay: Option<Res<crate::game_replay::GameReplay>>,
    mut shown: Local<NetShown>,
    mut hidden: ResMut<NetHidden>,
    shown_hud: Option<ResMut<OnlineHud>>,
) {
    let Some(mut shown_hud) = shown_hud else { return };
    // 7, outside a replay playing (whose digits are the replay camera's,
    // `super::online::replay_digits`).
    if keys.just_pressed(KeyCode::Digit7) && !super::online::replay_digits(replay.as_deref()) {
        hidden.0 = !hidden.0;
    }
    shown_hud.panel.clear();
    if hidden.0 {
        return;
    }
    let l = &online.lobby;
    let now = online.now();
    let ms = |r: Option<f64>| r.map_or("-".to_string(), |r| format!("{r:.0} ms"));
    let mut lines = Vec::new();
    // The connection's state when it isn't the room's (reaching the
    // signalling server, lost and tried again).
    let connection = super::online::connection_line(&online, now);
    let fine = l.key.is_some() && online.lost.is_none() && !connection.contains(" lost");
    match race.as_deref() {
        // A race together: each slot's player, its round trip as the
        // session measures it, and the rollbacks.
        Some(r) => {
            lines.push(Line::heading("RACING ONLINE", online_ui::BLACK));
            if let Some(st) = r.stats() {
                let now = Instant::now();
                let rate = match shown.rate {
                    Some((at, n, rate)) if now.duration_since(at).as_secs_f64() < 1.0 => (at, n, rate),
                    Some((at, n, _)) => (now, st.rollbacks, st.rollbacks.saturating_sub(n) as f64 / now.duration_since(at).as_secs_f64()),
                    None => (now, st.rollbacks, 0.0),
                };
                shown.rate = Some(rate);
                lines.push(Line::new(format!("{:.0} rollbacks a second, the deepest {}", rate.2, st.deepest), online_ui::GREY));
            }
            for (k, seat) in r.seats.riders.iter().enumerate() {
                let (text, colour) = if k == r.seats.me { (format!("{}. {} (you)", k + 1, seat.name), online_ui::ORANGE) } else { (format!("{}. {} - {}", k + 1, seat.name, ms(r.slot_ping(k).map(|p| p as f64))), online_ui::WHITE) };
                lines.push(Line::new(text, colour));
            }
        }
        None => {
            shown.rate = None;
            let title = match l.key {
                Some(_) => format!("ONLINE - {} ({})", online.room().to_uppercase(), 1 + l.accepted().count()),
                None => format!("ONLINE - {}", online.room().to_uppercase()),
            };
            lines.push(Line::heading(title, online_ui::BLACK));
            // Who has bumping on (`docs/online.md`, *Bumping*); who hosts.
            let bumping = |on: bool| if on { " - bumping" } else { "" };
            let host = |h: bool| if h { " (host)" } else { "" };
            let hosts = l.host();
            lines.push(Line::new(format!("{} (you){}{}", l.my_name(), host(hosts == Some(ssx3_online::lobby::Host::Me)), bumping(l.bumping)), online_ui::ORANGE));
            for (k, p) in l.accepted() {
                let place = if p.location == l.location { String::new() } else { format!(" - {}", super::online_invite::place_name(&online.places, p.location)) };
                lines.push(Line::new(format!("{}{} - {}{place}{}", p.name(), host(hosts == Some(ssx3_online::lobby::Host::Peer(k))), ms(p.rtt), bumping(p.bumping)), online_ui::WHITE));
            }
        }
    }
    if !fine {
        lines.insert(1, Line::new(connection.trim_start_matches("ONLINE - ").to_string(), online_ui::ORANGE));
    }
    shown_hud.panel = lines.into_iter().map(|l| l.scaled(0.8)).collect();
}
