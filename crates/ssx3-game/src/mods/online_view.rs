//! The `online` mod's things on screen besides the riders (`docs/online.md`):
//! the name tags over the other players' riders (the ghosts, and in a race
//! together the other players' racers, never the AI's), hidden by the
//! world, and the in-game online panel (who is connected, each one's
//! round trip, a race's rollbacks a second; 7 shows and hides it). The
//! lobby's own panel is `crate::mods::online`'s. Drawn in the settings
//! overlay's look (`crate::ui::overlay::style`): the game's fonts are
//! bitmaps its HUD draws, not fonts `bevy_ui` takes.

use std::time::Instant;

use bevy::prelude::*;
use bevy::text::FontSize;
use ssx3_online::lobby::PeerKey;

use super::online::Online;
use super::online_race::OnlineRace;
use crate::rider::Rider;
use crate::ui::overlay::style;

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
    shown: f32,
}

/// The tags' panel ground, as the overlay's panel at its usual lightness.
const GROUND: Color = Color::srgba(0.03, 0.05, 0.09, 0.85);
/// A tag's text at its nearest (logical pixels), and its least.
const TAG_MOST: f32 = 20.0;
const TAG_LEAST: f32 = 11.0;
/// The distance (m) a tag is at its nearest size within, and past which it
/// isn't shown.
const TAG_NEAR: f32 = 12.0;
const TAG_FAR: f32 = 220.0;
/// How quickly a tag fades in or out (its share a second).
const FADE: f32 = 8.0;
/// The ray to the head stops this short of it (cm): the rider's own board
/// and the snow under it don't hide it.
const RAY_SHORT: f32 = 80.0;

/// A name tag over a rider, hidden until placed.
pub(crate) fn spawn_tag(commands: &mut Commands, name: &str, of: TagOf) -> Entity {
    let colour = match of {
        TagOf::Ghost(_) => style::ACCENT,
        TagOf::Slot(_) => style::LATER,
    };
    commands
        .spawn((
            Node { position_type: PositionType::Absolute, padding: UiRect::axes(px(6.0), px(1.0)), border: UiRect::all(px(1.0)), border_radius: BorderRadius::all(px(4.0)), display: Display::None, ..default() },
            BackgroundColor(GROUND),
            BorderColor::all(colour.with_alpha(0.6)),
            Text::new(name.to_string()),
            TextFont { font_size: FontSize::Px(TAG_MOST), ..default() },
            TextColor(colour),
            GlobalZIndex(i32::MAX - 4),
            NameTag { of, shown: 0.0 },
        ))
        .id()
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
/// them, sized by distance, faded out where the world (the collision
/// world's solid triangles, along the line from the camera's eye) hides
/// the head, or the rider is far.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place_tags(
    mut online: ResMut<Online>,
    ride: Option<Res<crate::ride::Ride>>,
    frame: Res<crate::render::present::Frame>,
    time: Res<Time<Real>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    cams: Query<(&Camera, &Transform, &Projection), With<crate::ride::ChaseCam>>,
    globals: Query<&GlobalTransform>,
    riders: Query<(Entity, &Rider, Option<&crate::ride::RacerIndex>, &InheritedVisibility)>,
    mut nodes: Query<(&mut NameTag, &mut Node, &mut TextFont, &mut TextColor, &mut BackgroundColor, &mut BorderColor, &ComputedNode)>,
    hud: Option<Res<crate::ui::hud::GameHud>>,
) {
    // An overlay that hides the HUD (the results screens, the pause) hides
    // the tags too.
    let covered = hud.as_deref().is_some_and(|h| h.flow.overlays.hide > 0);
    let scale = windows.single().map_or(1.0, |w| w.scale_factor());
    let cam = cams.iter().find(|(c, _, _)| c.is_active);
    let now = online.now();
    let dt = time.delta_secs().min(0.1);
    let (mut any, mut near) = (false, f32::INFINITY);
    let (mut race_shown, mut race_hidden) = (false, false);
    for (mut tag, mut node, mut font, mut colour, mut ground, mut edge, computed) in &mut nodes {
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
            Some((in_window / scale, distance, hidden(ride.as_deref(), ct.translation, at)))
        });
        let target = if seen.is_some_and(|s| !s.2) && !covered { 1.0 } else { 0.0 };
        if matches!(tag.of, TagOf::Slot(_)) {
            race_hidden |= seen.is_some_and(|s| s.2);
            race_shown |= target == 1.0 && tag.shown > 0.9;
        }
        tag.shown = if target > tag.shown { (tag.shown + FADE * dt).min(target) } else { (tag.shown - FADE * dt).max(target) };
        let Some((p, distance, _)) = seen.filter(|_| tag.shown > 0.01) else {
            node.display = Display::None;
            continue;
        };
        if matches!(tag.of, TagOf::Ghost(_)) && tag.shown > 0.5 {
            any = true;
            near = near.min(distance);
        }
        let size = (TAG_MOST * TAG_NEAR / distance.max(1.0)).clamp(TAG_LEAST, TAG_MOST);
        if !matches!(font.font_size, FontSize::Px(s) if (s - size).abs() < 0.5) {
            font.font_size = FontSize::Px(size);
        }
        let hue = match tag.of {
            TagOf::Ghost(_) => style::ACCENT,
            TagOf::Slot(_) => style::LATER,
        };
        colour.0 = hue.with_alpha(tag.shown);
        ground.0 = GROUND.with_alpha(GROUND.alpha() * tag.shown);
        *edge = BorderColor::all(hue.with_alpha(0.6 * tag.shown));
        // Centred over the head, its foot a little above it.
        let half = computed.size() * computed.inverse_scale_factor() * 0.5;
        node.display = Display::Flex;
        node.left = px(p.x - half.x);
        node.top = px(p.y - half.y * 2.0 - 4.0);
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

/// The in-game online panel (bottom right): 7 shows and hides it.
#[derive(Component)]
pub(crate) struct NetPanel;

#[derive(Component)]
pub(crate) struct NetTitle;

#[derive(Component)]
pub(crate) struct NetBody;

/// The in-game panel hidden (7, or the Online tab's row: kept for the run).
#[derive(Resource, Default)]
pub(crate) struct NetHidden(pub(crate) bool);

/// The rollbacks a second as last measured (the count then, since when).
#[derive(Default)]
pub(crate) struct NetShown {
    rate: Option<(Instant, u64, f64)>,
}

/// The in-game online panel: who is connected (and where), each one's
/// round trip, and in a race together each player's slot, the rollbacks a
/// second and the deepest.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn net_panel(
    mut commands: Commands,
    online: Res<Online>,
    race: Option<Res<OnlineRace>>,
    keys: Res<ButtonInput<KeyCode>>,
    replay: Option<Res<crate::game_replay::GameReplay>>,
    mut shown: Local<NetShown>,
    mut hidden: ResMut<NetHidden>,
    mut panels: Query<&mut Node, With<NetPanel>>,
    mut title: Query<&mut Text, (With<NetTitle>, Without<NetBody>)>,
    mut body: Query<(&mut Text, &mut Node), (With<NetBody>, Without<NetTitle>, Without<NetPanel>)>,
    (state, hud): (Res<State<crate::mode::AppState>>, Option<Res<crate::ui::hud::GameHud>>),
) {
    if panels.is_empty() {
        commands
            .spawn((
                NetPanel,
                Node {
                    position_type: PositionType::Absolute,
                    right: vmin(1.5),
                    bottom: vmin(1.5),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::axes(vmin(1.2), vmin(0.8)),
                    row_gap: vmin(0.4),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(vmin(0.8)),
                    ..default()
                },
                BackgroundColor(GROUND),
                BorderColor::all(style::EDGE),
                GlobalZIndex(i32::MAX - 3),
            ))
            .with_children(|c| {
                c.spawn((NetTitle, Text::new("ONLINE"), TextFont { font_size: FontSize::VMin(style::SMALL), ..default() }, TextColor(style::ACCENT)));
                c.spawn((NetBody, Text::new(""), TextFont { font_size: FontSize::VMin(style::SMALL), ..default() }, TextColor(style::TEXT)));
            });
        return;
    }
    // 7, outside a replay playing (whose digits are the replay camera's,
    // `super::online::replay_digits`).
    if keys.just_pressed(KeyCode::Digit7) && !super::online::replay_digits(replay.as_deref()) {
        hidden.0 = !hidden.0;
    }
    if let Ok(mut n) = panels.single_mut() {
        let d = if hidden.0 { Display::None } else { Display::Flex };
        if n.display != d {
            n.display = d;
        }
    }
    if hidden.0 {
        return;
    }
    // Over a game screen (the results, the podium, ...): its title alone,
    // one line in the corner, clear of the screen.
    let screen = super::online::game_screen(&state, hud.as_deref());
    if let Ok((_, mut n)) = body.single_mut() {
        let d = if screen { Display::None } else { Display::Flex };
        if n.display != d {
            n.display = d;
        }
    }
    let l = &online.lobby;
    let ms = |r: Option<f64>| r.map_or("-".to_string(), |r| format!("{r:.0} ms"));
    let mut lines = Vec::new();
    match race.as_deref() {
        // A race together: each slot's player, its round trip as the
        // session measures it, and the rollbacks.
        Some(r) => {
            if let Some(st) = r.stats() {
                let now = Instant::now();
                let rate = match shown.rate {
                    Some((at, n, rate)) if now.duration_since(at).as_secs_f64() < 1.0 => (at, n, rate),
                    Some((at, n, _)) => (now, st.rollbacks, st.rollbacks.saturating_sub(n) as f64 / now.duration_since(at).as_secs_f64()),
                    None => (now, st.rollbacks, 0.0),
                };
                shown.rate = Some(rate);
                if let Ok(mut t) = title.single_mut() {
                    t.0 = format!("RACING ONLINE - {:.0} rollbacks/s, deepest {}", rate.2, st.deepest);
                }
            }
            for (k, seat) in r.seats.riders.iter().enumerate() {
                let ping = if k == r.seats.me { "you".to_string() } else { ms(r.slot_ping(k).map(|p| p as f64)) };
                lines.push(format!("{}. {:<12} {ping}", k + 1, seat.name));
            }
        }
        None => {
            shown.rate = None;
            if let Ok(mut t) = title.single_mut() {
                t.0 = match l.key {
                    Some(_) => format!("ONLINE - room {} - {} connected", online.room(), 1 + l.accepted().count()),
                    None => format!("ONLINE - room {} - not connected", online.room()),
                };
            }
            // Who has bumping on (`docs/online.md`, *Bumping*).
            let bumping = |on: bool| if on { " - bumping" } else { "" };
            lines.push(format!("{:<12} you{}", l.my_name(), bumping(l.bumping)));
            for (_, p) in l.accepted() {
                let place = if p.location == l.location { String::new() } else { format!(" - {}", super::online_invite::place_name(&online.places, p.location)) };
                lines.push(format!("{:<12} {}{place}{}", p.name(), ms(p.rtt), bumping(p.bumping)));
            }
        }
    }
    lines.push("7 hides this".into());
    if let Ok((mut b, _)) = body.single_mut() {
        let s = lines.join("\n");
        if b.0 != s {
            b.0 = s;
        }
    }
}
