//! The boards' sparks, grind flashes and dust (`docs/code/effects.md`,
//! *Sparks, grind flashes and board dust*; [`ssx3_fx::sparks`]): each
//! racer's stepped every tick in phase 11 after the ground colours and
//! before the tracks (`riders_tick` steps every rider's sparks between the
//! wakes and the tracks, on the effects' shared generator), from its state
//! and its posed board bone (as last drawn); drawn on the game's layer 7 by
//! the spray's pass (`crate::spray`): the dust as the spray's rings (routine
//! 320, alpha blended), the sparks as routine 0's sprites (at most 64 of the
//! frame's pixels) and the flashes as `renderer_sprite`'s (no bound, clamped
//! texture), both `sprk` added to the frame (Cs × As + Cd), depth tested
//! GREATER without writing it (`fx_sparks_reset`'s two states).

use bevy::prelude::*;
use crate::mode::RaceApp;
use ssx3_fx::sparks::{Input, SPARK_TEXTURE, Sparks};

use crate::ride::RacerIndex;
use crate::rider::{BoardPose, Rider};
use crate::spray::{MoreSprites, Sprite, UNBOUNDED, bone};

pub struct SparksPlugin;

impl Plugin for SparksPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<RiderSparks>()
            .add_systems(FixedPostUpdate, step.after(crate::trail::ground_colours).before(crate::trail::step_trails))
            .add_systems(PostUpdate, lay_out.after(bevy::transform::TransformSystems::Propagate).after(crate::in_view::InViewSet).in_set(crate::mode::RaceSystems));
    }
}

/// Each racer's sparks.
#[derive(Resource, Default)]
struct RiderSparks(Vec<Sparks>);

/// The riders' tick phase 11's sparks step (`fx_sparks_step`).
fn step(ride: Option<Res<crate::ride::Ride>>, mut trails: ResMut<crate::trail::Trails>, mut sparks: ResMut<RiderSparks>, riders: Query<(&RacerIndex, &BoardPose, &GlobalTransform), With<Rider>>) {
    let Some(ride) = ride else { return };
    let racers = &ride.race.racers;
    if sparks.0.len() != racers.len() {
        sparks.0 = (0..racers.len()).map(|k| Sparks::new(0x5BA2_0000 + k as u32)).collect();
    }
    // Each racer's board bone (`board_childg`) as last drawn.
    let mut boards = vec![None; racers.len()];
    for (index, board, model) in &riders {
        let (p, q) = board.child_model();
        if let Some(slot) = boards.get_mut(index.0) {
            *slot = Some(bone(model, q, p));
        }
    }
    let crate::trail::Trails { colours, rand, .. } = &mut *trails;
    for (k, racer) in racers.iter().enumerate() {
        let Some(board) = boards[k] else { continue };
        let b = &racer.board;
        let input = Input {
            velocity: b.vel,
            // The frame's X axis (`C+0x1A0`): its forward × its up.
            side: b.frame_forward().cross(b.up),
            grinding: b.physics_mode() == ssx3_ride::camera::Mode::Rail,
            surface: b.surface,
            ground_point: b.ground_point,
            board,
            ground: colours.get(k).map_or(ssx3_fx::ground::OFF_TERRAIN, |c| c.0),
            trick_timer: racer.tricks.level_timer,
        };
        sparks.0[k].step(&input, rand);
    }
}

/// This frame's sprites (`fx_sparks_draw`, for a rider in view): the
/// dust's ring while it has live slots, the sparks and the flashes on the
/// ticks that showed them.
fn lay_out(sparks: Res<RiderSparks>, in_view: Res<crate::in_view::InView>, mut more: ResMut<MoreSprites>) {
    let sprites = more.0.entry("sparks").or_default();
    sprites.clear();
    for (_, s) in sparks.0.iter().enumerate().filter(|(k, _)| in_view.of(*k)) {
        if let Some((texture, particles)) = s.dust_particles() {
            sprites.extend(particles.iter().map(|p| Sprite::particle(p, texture, 128.0, false)));
        }
        sprites.extend(s.spark_particles().iter().map(|p| Sprite::particle(p, SPARK_TEXTURE, 64.0, true)));
        // White (the colour 1.0 × 128), the whole texture.
        sprites.extend(s.flash_sprites().iter().map(|&(at, size)| Sprite {
            centre: crate::world::to_bevy(at.to_array()),
            half: size / 100.0,
            rgba: [128; 4],
            texture: SPARK_TEXTURE,
            cap: UNBOUNDED,
            additive: true,
            clamp: true,
        }));
    }
}
