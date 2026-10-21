//! The boards' sparks, grind flashes and dust (`docs/code/effects.md`,
//! *Sparks, grind flashes and board dust*; [`ssx3_fx::sparks`]): each
//! racer's stepped every tick in phase 11 after the ground colours and
//! before the tracks (`riders_tick` steps every rider's sparks between the
//! wakes and the tracks, on the effects' shared generator), from its state
//! and its posed board bone (as the tick posed it); drawn on the game's layer 7 by
//! the spray's pass (`crate::fx::spray`): the dust as the spray's rings (routine
//! 320, alpha blended), the sparks as routine 0's sprites (at most 64 of the
//! frame's pixels) and the flashes as `renderer_sprite`'s (no bound, clamped
//! texture), both `sprk` added to the frame (Cs × As + Cd), depth tested
//! GREATER without writing it (`fx_sparks_reset`'s two states).

use bevy::prelude::*;
use crate::mode::RaceApp;
use ssx3_fx::sparks::{Input, SPARK_TEXTURE, Sparks};

use crate::ride::RacerIndex;
use crate::rider::{BoardPose, Rider};
use crate::fx::spray::{ADDED, MoreSprites, Sprite, UNBOUNDED, bone};

pub struct SparksPlugin;

impl Plugin for SparksPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<RiderSparks>()
            .add_systems(FixedPostUpdate, step.after(crate::fx::trail::ground_colours).before(crate::fx::trail::step_trails).in_set(SparksStep).run_if(crate::ride::riders_tick))
            .add_systems(PostUpdate, lay_out.after(bevy::transform::TransformSystems::Propagate).after(crate::render::in_view::InViewSet).in_set(crate::mode::RaceSystems));
    }
}

/// The sparks' step in the schedule.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SparksStep;

/// Each racer's sparks.
#[derive(Resource, Default)]
struct RiderSparks(Vec<Sparks>);

/// The riders' tick phase 11's sparks step (`fx_sparks_step`).
#[allow(clippy::too_many_arguments)]
fn step(ride: Option<Res<crate::ride::Ride>>, mut trails: ResMut<crate::fx::trail::Trails>, mut sparks: ResMut<RiderSparks>, mut clock: ResMut<crate::rand_clock::RandClock>, poses: Res<crate::fx::ribbon::TickPoses>, riders: Query<(&RacerIndex, &BoardPose, &GlobalTransform), With<Rider>>, mut seen: Local<Vec<u32>>) {
    let Some(ride) = ride else { return };
    let racers = &ride.race.racers;
    if sparks.0.len() != racers.len() {
        sparks.0 = (0..racers.len()).map(|_| Sparks::new(&mut clock.0)).collect();
    }
    // A machine reset (`fx_sparks_reset`).
    for k in crate::ride::machine_resets(&ride, &mut seen) {
        if let Some(s) = sparks.0.get_mut(k) {
            s.reset();
        }
    }
    // Each racer's board bone (`board_childg`) as last drawn (a racer a cinematic drives).
    let mut boards = vec![None; racers.len()];
    for (index, board, model) in &riders {
        let (p, q) = board.child_model();
        if let Some(slot) = boards.get_mut(index.0) {
            *slot = Some(bone(model, q, p));
        }
    }
    // As the tick posed it, where it did (`crate::fx::ribbon::TickPoses`).
    for (k, slot) in boards.iter_mut().enumerate() {
        if let Some(p) = poses.get(k) {
            *slot = Some(p.board);
        }
    }
    let crate::fx::trail::Trails { colours, rand, .. } = &mut *trails;
    for (k, racer) in racers.iter().enumerate() {
        let Some(board) = boards[k] else { continue };
        let b = &racer.board;
        // A racer a cinematic drives: its actor's frame and velocity, what
        // its interface's probe found (`crate::nis::actors_tick`).
        let acting = ride.cine.acting.get(k).and_then(Option::as_ref);
        let driven = crate::nis::driven(&ride, k);
        let input = Input {
            velocity: driven.map_or(b.vel, |i| i.velocity),
            // The frame's X axis (`C+0x1A0`): its forward × its up.
            side: acting.map_or(b.frame_forward().cross(b.up), |a| a.axes().1),
            grinding: driven.is_none() && b.physics_mode() == ssx3_race::camera::Mode::Rail,
            surface: driven.map_or(b.ground.surface, |i| i.surface),
            ground_point: driven.map_or(b.ground.point, |i| i.point),
            board,
            ground: colours.get(k).map_or(ssx3_fx::ground::OFF_TERRAIN, |c| c.0),
            trick_timer: racer.tricks.level_timer,
        };
        sparks.0[k].step(&input, rand, &mut clock.0);
    }
}

/// This frame's sprites (`fx_sparks_draw`, for a rider in view): the
/// dust's ring while it has live slots, the sparks and the flashes on the
/// ticks that showed them.
fn lay_out(sparks: Res<RiderSparks>, in_view: Res<crate::render::in_view::InView>, split: Res<crate::render::in_view::SplitDraw>, mut more: ResMut<MoreSprites>) {
    let sprites = more.0.entry("sparks").or_default();
    sprites.clear();
    for (k, s) in sparks.0.iter().enumerate().filter(|(k, _)| in_view.of(*k)) {
        // Split screen: in the views its rider is drawn in.
        let views = split.views_of(k);
        if let Some((texture, particles)) = s.dust_particles() {
            sprites.extend(particles.iter().map(|p| Sprite::particle(p, texture, 128.0, false).in_views(views)));
        }
        sprites.extend(s.spark_particles().iter().map(|p| Sprite::particle(p, SPARK_TEXTURE, 64.0, true).in_views(views)));
        // White (the colour 1.0 × 128), the whole texture.
        sprites.extend(s.flash_sprites().iter().map(|&(at, size)| Sprite {
            centre: crate::world::to_bevy(at.to_array()),
            half: size / 100.0,
            rgba: [128; 4],
            texture: SPARK_TEXTURE,
            cap: UNBOUNDED,
            blend: ADDED,
            turn: 0.0,
            clamp: true,
            views,
            kind4: false,
        }));
    }
}
