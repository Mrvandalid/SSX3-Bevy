//! `--trace <trace.csv>` with `--ride <location>`: a trace of the game
//! (`ssx3-probe trace`) replayed through the port (`ssx3_race::replay`, as
//! `ride-trace` replays it, resyncing where they part unless
//! `--trace-free`), the two shown together. The port's riders are drawn as
//! when racing; the game's as markers: a sphere where its body is, arrows
//! for its forward and up, and for the player its board root (yellow; the
//! port's magenta). A line runs from each port rider to the game's, red
//! where they part; both players leave trails (the game's green, the
//! port's red). At the bottom, a timeline of the replayed rows marks where
//! the port parted from the game: the player on the top lane (red, bright
//! beyond 10 cm, orange in another physics mode), the random state on the
//! middle one (yellow), the other riders below (blue); the white cursor is
//! where the replay stands. With the bones shown (B, or `--bones`), the
//! player's skeleton as the game posed it (from a trace that records it)
//! is drawn in green over the port's riders' (red).
//!
//! Keys: Space plays and pauses; Right/Left step a row (with Shift a
//! second); PageDown/PageUp jump to the player's next or last parting;
//! Home goes back to the start; Up/Down double or halve the speed; a click
//! on the timeline goes there. Going back runs the replay again from the
//! trace's start (a second or two at most).

use std::collections::VecDeque;
use std::sync::Arc;

use bevy::prelude::*;
use crate::mode::RaceCommands;
use bevy::ui::RelativeCursorPosition;
use ssx3_formats::world::{World, names::Names};
use ssx3_rider::collide::CollisionWorld;
use ssx3_race::pad;
use ssx3_race::race::Race;
use ssx3_race::replay::{self, Compared, Options, Replay, Row};

use crate::Args;
use crate::ride::Ride;

pub struct TraceViewPlugin;

impl Plugin for TraceViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, step_trace).add_systems(Update, (keys, timeline, ghosts, skeleton, hud).in_set(crate::mode::RaceSystems));
    }
}

/// The world, kept to start the replay again from.
#[derive(Resource)]
pub struct KeptWorld(pub World);

/// A trace's rows, and its posed bones' tree ([`replay::bone_parents`]).
#[derive(Clone)]
pub struct Trace {
    pub rows: Arc<Vec<Row>>,
    pub parents: Vec<Option<usize>>,
    /// The save state it was ridden with (`<trace>.state.toml`), if any.
    pub save: Option<ssx3_race::save_state::SaveState>,
}

/// A trace being watched.
#[derive(Resource)]
pub struct TraceView {
    replay: Replay,
    rows: Arc<Vec<Row>>,
    parents: Vec<Option<usize>>,
    names: Names,
    map: pad::InputMap,
    anims: Option<Arc<ssx3_rider::anim::Library>>,
    opts: Options,
    location: u8,
    /// What parted at each row ([`PLAYER`], [`MODE`], [`RAND`], [`OTHERS`]),
    /// from a first run through.
    marks: Vec<u8>,
    /// The last row the replay reaches.
    end: usize,
    playing: bool,
    /// Rows a step (1 is the game's pace), and the part of one owed.
    speed: f32,
    owed: f32,
    /// A row to go to.
    seek: Option<usize>,
    /// The comparison at the row the replay stands at, when it's compared.
    last: Option<Compared>,
    /// The players' last places (game space): the game's, the port's.
    trails: (VecDeque<Vec3>, VecDeque<Vec3>),
}

/// The player apart (over 1 cm, 5 cm/s or in another physics mode).
const PLAYER: u8 = 1;
/// The player in another physics mode.
const MODE: u8 = 2;
/// The random state apart.
const RAND: u8 = 4;
/// Another rider apart.
const OTHERS: u8 = 8;

/// How many places each trail keeps (4 s).
const TRAIL: usize = 240;
/// How many columns the timeline's lanes have.
const COLUMNS: usize = 480;

/// A trace, from its CSV, and the save state beside it.
pub fn load(path: &str) -> Result<Trace, String> {
    let text = ssx3_formats::data::read_to_string(path).map_err(|e| e.to_string())?;
    let save = ssx3_race::save_state::SaveState::beside(std::path::Path::new(path)).map_err(|e| e.to_string())?;
    Ok(Trace { rows: replay::parse(&text).map(Arc::new).map_err(|e| e.to_string())?, parents: replay::bone_parents(&text), save })
}

/// The riders a trace holds, the player first: their characters from the
/// trace's style masks (the player's `you` without one).
pub fn racer_names(rows: &[Row], you: &str) -> Vec<String> {
    let Some(r) = rows.first() else { return vec![you.into()] };
    let name = |style: Option<u32>, or: &str| style.and_then(replay::character_of).map_or(or.to_string(), |c| replay::CHARACTERS[c].to_string());
    std::iter::once(name(r.style, you)).chain(r.others.iter().map(|o| name(Some(o.style), "zoe"))).collect()
}

/// Sets a trace view up: the replay run through once for the timeline's
/// marks, then from the start again to watch; its race and world are the
/// ride's.
pub fn start(commands: &mut Commands, w: &World, names: Names, args: &Args, location: u8, trace: Trace) -> Result<(CollisionWorld, Race), String> {
    let Trace { rows, parents, save } = trace;
    let ssb = std::path::Path::new(&args.world);
    let map_path = ssb.ancestors().nth(5).ok_or("no DATA folder above the world")?.join("CONFIG/INPUT.MAP");
    let map = pad::InputMap::parse(&ssx3_formats::data::read_to_string(&map_path).map_err(|e| format!("{}: {e}", map_path.display()))?);
    let anims = ssb.ancestors().nth(6).and_then(|x| ssx3_rider::anim::Library::load(&x.join("DATA/CHAR"))).map(Arc::new);
    let opts = Options { resync: !args.trace_free, sizes: args.sizes.clone(), rider: args.rider.clone().unwrap_or_else(|| "zoe".into()), save, locations: ssx3_race::replay::race_locations(std::path::Path::new(&args.world), location), arrivals: ssx3_race::replay::race_arrivals(std::path::Path::new(&args.world), location), ..Options::default() };
    let begin = || Replay::new(w, &names, location, Arc::clone(&rows), map.clone(), anims.clone(), &opts).map_err(|e| e.to_string());
    let started = std::time::Instant::now();
    let (mut replay, mut race, mut world) = begin()?;
    let (mut marks, mut dps) = (vec![0u8; rows.len()], vec![0f32; rows.len()]);
    loop {
        match replay.advance(&mut race, &mut world) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                warn!("trace: {e}: the replay stops there");
                break;
            }
        }
        let mode = replay.row().mode;
        if let Some(c) = replay.compare(&mut race, &world) {
            marks[replay.at] = mark(&c, mode);
            dps[replay.at] = c.player.dp;
        }
    }
    let end = replay.at;
    let apart = marks.iter().filter(|&&m| m & PLAYER != 0).count();
    info!("trace: ticks {} to {} replayed in {:.1?}; the player apart at {apart} of them", rows[replay.start].tick, rows[end].tick, started.elapsed());
    let (replay, race, world) = begin()?;
    let seek = args.trace_at.and_then(|t| rows.iter().position(|r| r.tick >= t));
    spawn_timeline(commands, &marks, &dps, replay.start, end);
    commands.insert_race_resource(TraceView {
        replay,
        rows,
        parents,
        names,
        map,
        anims,
        opts,
        location,
        marks,
        end,
        // A screenshot catches the replay running.
        playing: args.screenshot.is_some(),
        speed: 1.0,
        owed: 0.0,
        seek,
        last: None,
        trails: (VecDeque::new(), VecDeque::new()),
    });
    Ok((world, race))
}

/// What a comparison marks on the timeline.
fn mark(c: &Compared, game_mode: u32) -> u8 {
    let mut m = 0;
    if c.player.apart {
        m |= PLAYER;
    }
    if c.player.mode != game_mode {
        m |= MODE;
    }
    if c.rand.is_some() {
        m |= RAND;
    }
    if c.others.iter().any(|o| o.apart) {
        m |= OTHERS;
    }
    m
}

#[derive(Component)]
struct Timeline;

#[derive(Component)]
struct Cursor;

/// The timeline: a bar along the bottom with three lanes of marks, each
/// column coloured by what parted in its rows, and the cursor.
fn spawn_timeline(commands: &mut Commands, marks: &[u8], dps: &[f32], start: usize, end: usize) {
    let span = (end - start).max(1);
    commands
        .spawn((
            Node { position_type: PositionType::Absolute, left: px(0.0), right: px(0.0), bottom: px(0.0), height: px(46.0), ..default() },
            BackgroundColor(Color::srgba(0.05, 0.05, 0.08, 0.85)),
            Interaction::default(),
            RelativeCursorPosition::default(),
            Timeline,
        ))
        .with_children(|bar| {
            let width = 100.0 / COLUMNS as f32;
            for b in 0..COLUMNS {
                let rows = (start + span * b / COLUMNS + 1)..=(start + span * (b + 1) / COLUMNS).min(end);
                let (mut any, mut worst) = (0u8, 0f32);
                for i in rows {
                    any |= marks[i];
                    if marks[i] & PLAYER != 0 {
                        worst = worst.max(dps[i]);
                    }
                }
                let player = if any & MODE != 0 {
                    Some(Color::srgb(1.0, 0.55, 0.1))
                } else if any & PLAYER != 0 {
                    Some(if worst > 10.0 { Color::srgb(1.0, 0.15, 0.15) } else { Color::srgb(0.55, 0.1, 0.1) })
                } else {
                    None
                };
                let lanes = [(player, 4.0, 16.0), ((any & RAND != 0).then_some(Color::srgb(0.95, 0.85, 0.2)), 24.0, 8.0), ((any & OTHERS != 0).then_some(Color::srgb(0.3, 0.55, 1.0)), 35.0, 7.0)];
                for (color, top, height) in lanes {
                    if let Some(color) = color {
                        bar.spawn((
                            Node { position_type: PositionType::Absolute, left: Val::Percent(b as f32 * width), width: Val::Percent(width), top: px(top), height: px(height), ..default() },
                            BackgroundColor(color),
                        ));
                    }
                }
            }
            bar.spawn((Node { position_type: PositionType::Absolute, left: Val::Percent(0.0), width: px(2.0), top: px(0.0), bottom: px(0.0), ..default() }, BackgroundColor(Color::WHITE), Cursor));
        });
}

/// The replay with the ride's steps: playing, a row a step at its speed; or
/// going to a row, running the replay from the start first to go back.
fn step_trace(view: Option<ResMut<TraceView>>, ride: Option<ResMut<Ride>>, kept: Option<Res<KeptWorld>>, choices: Res<crate::ride::CameraChoices>, mut clock: ResMut<crate::rand_clock::RandClock>) {
    let (Some(mut view), Some(mut ride), Some(kept)) = (view, ride, kept) else { return };
    let (view, ride) = (&mut *view, &mut *ride);
    ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
    let mut placed = false;
    if let Some(target) = view.seek.take() {
        let target = target.clamp(view.replay.start, view.end);
        if target < view.replay.at {
            restart(view, ride, &kept.0);
        }
        while view.replay.at < target && advance(view, ride) {}
        view.trails.0.clear();
        view.trails.1.clear();
        ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
        placed = true;
    } else if view.playing {
        view.owed += view.speed;
        while view.owed >= 1.0 {
            view.owed -= 1.0;
            if !advance(view, ride) {
                view.playing = false;
                break;
            }
        }
    }
    crate::ride::step_camera(ride, placed, placed, choices.0.0[0], &mut clock.0);
}

/// The replay on a row, compared; the players' trails.
fn advance(view: &mut TraceView, ride: &mut Ride) -> bool {
    if view.replay.at >= view.end || !matches!(view.replay.advance(&mut ride.race, &mut ride.world), Ok(true)) {
        return false;
    }
    view.last = view.replay.compare(&mut ride.race, &ride.world);
    let port = view.last.as_ref().map_or(ride.race.racers[0].board.pos, |c| c.port_pos);
    let game = view.replay.row().pos;
    for (trail, p) in [(&mut view.trails.0, game), (&mut view.trails.1, port)] {
        trail.push_back(p);
        if trail.len() > TRAIL {
            trail.pop_front();
        }
    }
    true
}

/// The replay from the trace's start again.
fn restart(view: &mut TraceView, ride: &mut Ride, w: &World) {
    match Replay::new(w, &view.names, view.location, Arc::clone(&view.rows), view.map.clone(), view.anims.clone(), &view.opts) {
        Ok((replay, race, world)) => {
            view.replay = replay;
            (ride.race, ride.world) = (race, world);
            view.last = None;
        }
        Err(e) => error!("trace: {e}"),
    }
}

fn keys(view: Option<ResMut<TraceView>>, keys: Res<ButtonInput<KeyCode>>) {
    let Some(mut view) = view else { return };
    let view = &mut *view;
    let at = view.seek.unwrap_or(view.replay.at);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let step = if shift { 60 } else { 1 };
    if keys.just_pressed(KeyCode::Space) {
        view.playing = !view.playing;
    }
    if keys.just_pressed(KeyCode::ArrowRight) {
        (view.seek, view.playing) = (Some(at + step), false);
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        (view.seek, view.playing) = (Some(at.saturating_sub(step)), false);
    }
    if keys.just_pressed(KeyCode::Home) {
        view.seek = Some(view.replay.start);
    }
    // The rows where the player parts after being with the game.
    let marks = &view.marks;
    let parts = |i: &usize| marks[*i] & PLAYER != 0 && marks[*i - 1] & PLAYER == 0;
    if keys.just_pressed(KeyCode::PageDown)
        && let Some(i) = (at + 1..=view.end).find(parts)
    {
        (view.seek, view.playing) = (Some(i), false);
    }
    if keys.just_pressed(KeyCode::PageUp)
        && let Some(i) = (view.replay.start + 1..at).rev().find(parts)
    {
        (view.seek, view.playing) = (Some(i), false);
    }
    if keys.just_pressed(KeyCode::ArrowUp) {
        view.speed = (view.speed * 2.0).min(16.0);
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        view.speed = (view.speed / 2.0).max(0.125);
    }
}

/// The cursor where the replay stands; a click on the bar goes there.
fn timeline(view: Option<ResMut<TraceView>>, mouse: Res<ButtonInput<MouseButton>>, bars: Query<&RelativeCursorPosition, With<Timeline>>, mut cursors: Query<&mut Node, With<Cursor>>) {
    let Some(mut view) = view else { return };
    let (start, span) = (view.replay.start, (view.end - view.replay.start).max(1) as f32);
    let at = view.seek.unwrap_or(view.replay.at);
    for mut node in &mut cursors {
        node.left = Val::Percent(((at - start) as f32 / span * 100.0).clamp(0.0, 100.0));
    }
    if mouse.just_pressed(MouseButton::Left) {
        for rel in &bars {
            if let (true, Some(p)) = (rel.cursor_over(), rel.normalized) {
                view.seek = Some(start + ((p.x + 0.5).clamp(0.0, 1.0) * span).round() as usize);
            }
        }
    }
}

/// Game space to Bevy space, a place and a direction.
fn at(v: Vec3) -> Vec3 {
    crate::world::to_bevy(v.to_array())
}

fn dir(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y)
}

/// The game's riders as markers, the lines to the port's, the board roots
/// and the trails.
fn ghosts(view: Option<Res<TraceView>>, ride: Option<Res<Ride>>, mut gizmos: Gizmos) {
    let (Some(view), Some(ride)) = (view, ride) else { return };
    let row = view.replay.row();
    let (green, teal, white, red, grey) = (Color::srgb(0.2, 1.0, 0.3), Color::srgb(0.2, 0.9, 0.9), Color::srgb(0.9, 0.9, 1.0), Color::srgb(1.0, 0.2, 0.2), Color::srgb(0.6, 0.6, 0.6));
    let seen = std::iter::once(row.seen()).chain(row.others.iter().map(|o| o.seen));
    for (k, (s, racer)) in seen.zip(&ride.race.racers).enumerate() {
        let body = at(s.pos) + dir(s.up) * 0.9;
        let color = if k == 0 { green } else { teal };
        gizmos.sphere(Isometry3d::from_translation(body), 0.25, color);
        gizmos.arrow(body, body + dir(s.fwd) * 1.5, color);
        gizmos.arrow(body, body + dir(s.up) * 1.2, white);
        // From where the port's rider was (before any resync) to the game's.
        let (port, apart) = match (k, &view.last) {
            (0, Some(c)) => (c.port_pos, c.player.apart),
            (_, Some(c)) => (racer.board.pos, c.others.get(k - 1).is_some_and(|o| o.apart)),
            _ => (racer.board.pos, false),
        };
        gizmos.line(at(port) + dir(s.up) * 0.9, body, if apart { red } else { grey });
    }
    // The player's board root, the game's and the port's.
    if let Some(b) = row.board {
        gizmos.sphere(Isometry3d::from_translation(at(b)), 0.08, Color::srgb(1.0, 0.9, 0.1));
    }
    if let Some(b) = ride.race.racers[0].board.posed_board_root() {
        gizmos.sphere(Isometry3d::from_translation(at(b)), 0.08, Color::srgb(1.0, 0.2, 1.0));
    }
    gizmos.linestrip(view.trails.0.iter().map(|&p| at(p)), green);
    gizmos.linestrip(view.trails.1.iter().map(|&p| at(p)), red);
}

/// The player's skeleton as the game posed it, with the port's
/// (`crate::rider::draw_skeleton`).
fn skeleton(view: Option<Res<TraceView>>, mut gizmos: Gizmos<crate::rider::SkeletonGizmos>) {
    let Some(view) = view else { return };
    let bones = &view.replay.row().bones;
    for (here, parent) in bones.iter().zip(&view.parents) {
        if let Some(there) = parent.and_then(|p| bones.get(p)) {
            gizmos.line(at(*there), at(*here), Color::srgb(0.2, 1.0, 0.3));
        }
    }
}

/// How far the port's drawn pose is from the game's: the skeleton bone
/// furthest from its place in the game's, each bone's place taken from the
/// hips, so the riders' own distance doesn't count.
fn pose_apart(view: &TraceView, rider: &crate::rider::Rider, joints: &Query<(&GlobalTransform, &Name)>) -> String {
    let bones = &view.replay.row().bones;
    let n = rider.joints.len();
    if bones.len() < n {
        return "pose: the trace has no bones (traces from October 2026 on record them)
".into();
    }
    // The game's bones by the model's indices, the skeleton's first.
    if view.parents[..n] != rider.parents[..] {
        return "pose: the trace's skeleton isn't the port's
".into();
    }
    let Ok(port) = rider.joints.iter().map(|&j| joints.get(j).map(|(g, name)| (g.translation(), name.as_str()))).collect::<Result<Vec<_>, _>>() else { return String::new() };
    let game: Vec<Vec3> = bones[..n].iter().map(|&b| at(b)).collect();
    let apart = |i: usize| ((game[i] - game[0]) - (port[i].0 - port[0].0)).length() * 100.0;
    let Some(k) = (1..n).max_by(|&a, &b| apart(a).total_cmp(&apart(b))) else { return String::new() };
    format!("pose: furthest from the game's {}, {:.0} cm (each bone from the hips)
", port[k].1, apart(k))
}

/// The row, the replay's state, and the player against the game's.
#[allow(clippy::type_complexity)]
fn hud(
    view: Option<Res<TraceView>>,
    ride: Option<Res<Ride>>,
    riders: Query<(&crate::rider::Rider, &crate::ride::RacerIndex)>,
    joints: Query<(&GlobalTransform, &Name)>,
    mut text: Query<&mut Text, With<crate::ride::Hud>>,
) {
    let (Some(view), Some(ride)) = (view, ride) else { return };
    let row = view.replay.row();
    let b = &ride.race.racers[0].board;
    let (i, n) = (view.replay.at - view.replay.start, view.end - view.replay.start);
    let pace = if view.playing { format!("playing ×{}", view.speed) } else { "paused".into() };
    let mut s = format!("TRACE  row {i} / {n}   tick {}   {pace}   {}\n", row.tick, if view.opts.resync { "resyncing" } else { "free" });
    match &view.last {
        Some(c) => {
            let p = c.player;
            s += &format!(
                "player: game state {} mode {}, port mode {}   apart {:.1} cm, {:.1} cm/s{}\n",
                row.state,
                row.mode,
                p.mode,
                p.dp,
                p.dv,
                if p.resynced { "   (resynced)" } else { "" }
            );
            s += &match &c.rand {
                Some(r) => format!("random state apart: since the last row the port drew {}, the game {}\n", r.port.map_or("?".into(), |n| n.to_string()), r.game.map_or("?".into(), |n| n.to_string())),
                None => "random state as the game's\n".into(),
            };
            let others: Vec<String> = c.others.iter().enumerate().filter(|(_, o)| o.apart).map(|(k, o)| format!("{} {:.0} cm {:.0} cm/s", k + 1, o.dp, o.dv)).collect();
            if !others.is_empty() {
                s += &format!("others apart: {}\n", others.join(", "));
            }
        }
        None => s += &format!("player: game state {} mode {}, port mode {}   (not compared at this row)\n", row.state, row.mode, b.physics_mode() as u32),
    }
    s += &format!(
        "lean {:+.2} / {:+.2}   crouch {:.2} / {:.2}   brake {:+.2} / {:+.2}   speed {:.0} / {:.0} km/h   (game / port)\n",
        row.lean,
        b.smooth.lean.value,
        row.crouch,
        b.smooth.crouch.value,
        row.brake,
        b.smooth.brake.value,
        row.vel.length() * 0.036,
        b.speed() * 0.036
    );
    if let Some((rider, _)) = riders.iter().find(|(_, k)| k.0 == 0) {
        s += &pose_apart(&view, rider, &joints);
    }
    s += "Space play   Left/Right a row (Shift: a second)   PgDn/PgUp next/last parting   Home start   Up/Down speed   click: go there";
    for mut t in &mut text {
        t.0.clone_from(&s);
    }
}
