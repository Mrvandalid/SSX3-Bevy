//! The display setting `motion = "smooth"` (`docs/settings.md`,
//! `crate::display::Motion`), for what moves by a `Transform`: above 60
//! fps, what the port draws as the last tick left it is drawn between its
//! last two ticks instead, blended by the frame's place between them (the
//! fixed clock's overstep), so a 120–240 Hz display shows that many
//! distinct pictures. The riders racing and the race's cameras blend in
//! their own placing (`crate::ride`'s `place_visuals` and `chase_camera`,
//! `crate::views`, by `crate::display::Blend`); this blends the rest that
//! moves by the tick's state through a `Transform`: the scripts'
//! animated and moving models, their copies and flying pieces
//! (`crate::world`), a cinematic's riders and a lost board (`crate::ride`),
//! and keeps a camera from being blended across a cut ([`camera_alpha`]).
//!
//! The seam: after `Update` has written each tracked entity's transform
//! from the tick's state (the logic's picture), [`blend`] (in `PostUpdate`,
//! before the transforms propagate) keeps that transform as the entity's
//! `cur` (its `prev` the one before, when a tick came between) and writes
//! the blend to what's drawn. At the next frame's start [`restore`] puts the
//! logic's transform back, and the drawn global transforms with it, so the
//! next ticks and `Update`'s writers see what they would with `tick` (the
//! cinematic's actor tick reads the riders' drawn bones).
//!
//! The ribbons' strips (`crate::fx::ribbon`) are made from the ticks'
//! poses; what the newest pose placed follows the drawn model there
//! (`record_follow`).
//!
//! Not blended: the particles and the board trails' strips (the emitters
//! keep no particles, each frame's are walked anew from the emitter's clock,
//! so a sprite has nothing to blend from; their heads follow the riders'
//! tick places), the scripts' flag grids and crowds' flipbooks (meshes and
//! materials, stepped a tick at a time), a camera's field of view.

use bevy::prelude::*;


pub struct SmoothPlugin;

impl Plugin for SmoothPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ticks>()
            .init_resource::<Smoothed>()
            .add_systems(FixedFirst, |mut t: ResMut<Ticks>| t.0 += 1)
            .add_systems(First, restore)
            .add_systems(PostUpdate, blend.before(bevy::transform::TransformSystems::Propagate));
    }
}

/// The fixed ticks run so far: the game manager's ticks run (`+0x1C`,
/// counted by `main_loop` before each mode's tick, from boot; the PDA's
/// thermometer reads it, `ov_pda_setup` `0x20A7C0`).
#[derive(Resource, Default)]
pub struct Ticks(pub u64);

/// Further than this in one tick (m) is a jump (a reset, a teleport, a
/// replay's seek), drawn where it lands rather than slid there.
const JUMP: f32 = 4.0;
/// A turn of more than this in one tick (radians) is a jump too.
const JUMP_TURN: f32 = 2.0;
/// Closer than this (m, radians) is still: the rounding of a matrix taken
/// apart again each tick, not worth a blend.
const STILL: f32 = 1.0e-4;
const STILL_TURN: f32 = 1.0e-4;
/// More ticks than this between two frames: the last picture is too old
/// to blend from (a hitch, a replay's seek).
const MAX_TICKS: u64 = 3;
/// A camera's eye or look-at further than this in one tick (cm, game
/// space: 240 m/s) has cut.
const CAMERA_CUT: f32 = 400.0;

/// One entity's last two tick transforms, and the blend drawn this frame:
/// put on an entity the first time its transform changes after its spawn.
#[derive(Component)]
struct Track {
    prev: Transform,
    cur: Transform,
    /// Whether it is blended at `prev`'s and at `cur`'s tick.
    prev_eligible: bool,
    eligible: bool,
    /// The transform drawn this frame when it isn't `cur`.
    drawn: Option<Transform>,
}

/// The tick count at the last frame, and the entities drawn blended.
#[derive(Resource, Default)]
struct Smoothed {
    tick: u64,
    drawn: Vec<Entity>,
    /// [`restore`]'s time this frame (µs), for `SSX3_SMOOTH_LOG`.
    restored_us: u128,
}

/// What this tracks: the scripts' models, a race's riders and boards
/// (only while a cinematic drives them or a board is lost: [`eligible`]).
type Tracked = Or<(
    With<crate::world::ScriptObject>,
    With<crate::world::ScriptInstance>,
    With<crate::world::ScriptCopy>,
    With<crate::world::Piece>,
    With<crate::ride::RacerIndex>,
    With<crate::ride::BoardVisual>,
)>;

/// A camera blended from its last step by `alpha` (`Blend::alpha`, 1 with
/// `tick`): one whose eye or look-at moved further than a cut in one tick
/// (game space, cm) is drawn where it now is.
pub(crate) fn camera_alpha(alpha: f32, prev: (Vec3, Vec3), view: Vec3, look: Vec3) -> f32 {
    if alpha < 1.0 && (prev.0.distance(view) > CAMERA_CUT || prev.1.distance(look) > CAMERA_CUT) {
        CUTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        1.0
    } else {
        alpha
    }
}

/// The frames a camera was drawn unblended at a cut, for `SSX3_SMOOTH_LOG`.
static CUTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The logic's transforms back before the frame's ticks and `Update` run,
/// and the drawn global transforms of each and its descendants with them
/// (`G · drawn⁻¹ · cur`, the descendants by the same change).
fn restore(mut smoothed: ResMut<Smoothed>, mut transforms: Query<(&mut Transform, &mut GlobalTransform)>, mut tracks: Query<&mut Track>, children: Query<&Children>, mut below: Local<Vec<Entity>>) {
    if smoothed.drawn.is_empty() {
        return;
    }
    let started = std::time::Instant::now();
    for e in std::mem::take(&mut smoothed.drawn) {
        let Ok(mut track) = tracks.get_mut(e) else { continue };
        let Some(drawn) = track.drawn.take() else { continue };
        let change = {
            let Ok((mut t, mut g)) = transforms.get_mut(e) else { continue };
            *t = track.cur;
            let old = g.affine();
            let new = old * drawn.compute_affine().inverse() * track.cur.compute_affine();
            *g = GlobalTransform::from(new);
            new * old.inverse()
        };
        below.clear();
        below.extend(children.iter_descendants(e));
        for &d in below.iter() {
            if let Ok((_, mut g)) = transforms.get_mut(d) {
                *g = GlobalTransform::from(change * g.affine());
            }
        }
    }
    smoothed.restored_us = started.elapsed().as_micros();
}

/// Whether this blends the entity now: every script model; a rider or
/// its board only while a cinematic drives it (the race blends a racing
/// rider itself), a board also while it's lost.
fn eligible(ride: Option<&crate::ride::Ride>, racer: Option<&crate::ride::RacerIndex>, board: Option<&crate::ride::BoardVisual>) -> bool {
    let acting = |k: usize| ride.is_some_and(|r| r.cine.acting.get(k).is_some_and(Option::is_some));
    match (racer, board) {
        (Some(r), _) => acting(r.0),
        (None, Some(b)) => acting(b.0) || ride.and_then(|r| r.race.racers.get(b.0)).is_some_and(|r| r.board.lost_board.is_some()),
        (None, None) => true,
    }
}

/// `a` to `b` by `f`: the place and scale lerped, the turn slerped the
/// short way.
fn mix(a: Transform, b: Transform, f: f32) -> Transform {
    let rb = if a.rotation.dot(b.rotation) < 0.0 { -b.rotation } else { b.rotation };
    Transform { translation: a.translation.lerp(b.translation, f), rotation: a.rotation.slerp(rb, f), scale: a.scale.lerp(b.scale, f) }
}

/// The transforms `Update` wrote from the ticks kept, and the blend of the
/// last two written to what's drawn.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn blend(
    mut commands: Commands,
    mut smoothed: ResMut<Smoothed>,
    ticks: Res<Ticks>,
    blend: crate::display::Blend,
    ride: Option<Res<crate::ride::Ride>>,
    mut tracked: Query<(Entity, &mut Transform, Option<&mut Track>, Option<&crate::ride::RacerIndex>, Option<&crate::ride::BoardVisual>), Tracked>,
    mut log: Local<Option<bool>>,
    mut sample: Local<Option<Entity>>,
) {
    let log = *log.get_or_insert_with(|| std::env::var_os("SSX3_SMOOTH_LOG").is_some());
    // Racer 0's drawn root, for the log: with `tick` the same all through a
    // tick, with `smooth` moving each frame.
    let rider0 = |tracked: &Query<(Entity, &mut Transform, Option<&mut Track>, Option<&crate::ride::RacerIndex>, Option<&crate::ride::BoardVisual>), Tracked>| {
        tracked.iter().find(|(_, _, _, r, _)| r.is_some_and(|r| r.0 == 0)).map(|(_, t, ..)| t.translation)
    };
    if !blend.smooth() {
        if log {
            info!("smooth: motion tick, tick {} rider 0 drawn at {:?}", ticks.0, rider0(&tracked));
        }
        return;
    }
    let started = std::time::Instant::now();
    let s = &mut *smoothed;
    let stepped = ticks.0 - s.tick;
    s.tick = ticks.0;
    let alpha = blend.alpha();
    let ride = ride.as_deref();
    let (mut blended, mut riders) = (0, 0);
    let mut fastest = (None, 0.0);
    for (e, mut t, track, racer, board) in &mut tracked {
        let changed = t.is_changed() && !t.is_added();
        let now = *t;
        let ok = eligible(ride, racer, board);
        let Some(mut track) = track else {
            // Tracked from its first move.
            if changed {
                commands.entity(e).insert(Track { prev: now, cur: now, prev_eligible: false, eligible: ok, drawn: None });
            }
            continue;
        };
        // Untouched since the last frame and still: as it was.
        if !changed && track.prev == track.cur {
            continue;
        }
        if stepped > 0 {
            // After more than one tick, the one before the last taken as
            // on the line from the last frame's (the ticks between unseen).
            let fresh = stepped <= MAX_TICKS;
            track.prev = if fresh { mix(track.cur, now, (stepped - 1) as f32 / stepped as f32) } else { now };
            track.prev_eligible = fresh && track.eligible;
            track.cur = now;
            track.eligible = ok;
        } else if now != track.cur {
            // Moved with no tick between: a placing of its own, not motion.
            *track = Track { prev: now, cur: now, prev_eligible: false, eligible: ok, drawn: None };
            continue;
        }
        if !track.prev_eligible || !track.eligible {
            continue;
        }
        let (a, b) = (track.prev, track.cur);
        let (moved, turned) = (a.translation.distance(b.translation), a.rotation.angle_between(b.rotation));
        // Still but for rounding (a matrix taken apart again each tick),
        // or jumped.
        if (moved < STILL && turned < STILL_TURN && a.scale.abs_diff_eq(b.scale, STILL)) || moved > JUMP || turned > JUMP_TURN {
            continue;
        }
        let drawn = mix(a, b, alpha);
        *t = drawn;
        track.drawn = Some(drawn);
        s.drawn.push(e);
        blended += 1;
        riders += usize::from(racer.is_some() || board.is_some());
        if log && moved > fastest.1 {
            fastest = (Some(e), moved);
        }
    }
    if log {
        if sample.is_none_or(|e| !tracked.contains(e)) && fastest.1 > 0.01 {
            *sample = fastest.0;
        }
        let at = sample.and_then(|e| tracked.get(e).ok()).map(|(_, t, ..)| t.translation);
        info!("smooth: tick {} rider 0 drawn at {:?}", ticks.0, rider0(&tracked));
        info!("smooth: ticks +{stepped} alpha {alpha:.3} blended {blended} (riders, boards {riders}) sample {at:?} blend {} us restore {} us camera cuts {}", started.elapsed().as_micros(), s.restored_us, CUTS.load(std::sync::atomic::Ordering::Relaxed));
    }
}
