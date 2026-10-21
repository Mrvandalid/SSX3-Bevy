//! The fist's glow (`docs/code/effects.md`, *The fist's glow*;
//! [`ssx3_fx::punch`]): each racer's stepped every tick in phase 11 after
//! the spray (`riders_tick` steps every rider's glow after every rider's
//! spray, on the effects' shared generator), from its punch and its posed
//! hands (as the tick posed them); drawn on the game's layer 7 by the spray's pass
//! (`crate::fx::spray`) as `fx_punch_glow_draw` sets the GS up: four
//! `renderer_sprite` squares of `ospk` (no size bound, the texture
//! clamped), added to the frame (Cs × As + Cd), depth tested GREATER
//! without writing it.

use bevy::prelude::*;
use crate::mode::RaceApp;
use ssx3_fx::punch::{Glow, Input, TEXTURE};

use crate::ride::RacerIndex;
use crate::rider::Rider;
use crate::fx::spray::{ADDED, MoreSprites, Sprite, UNBOUNDED, bone};

pub struct PunchPlugin;

impl Plugin for PunchPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<Glows>()
            .add_systems(FixedPostUpdate, step.after(crate::fx::spray::SprayStep).before(crate::fx::spray::AttachedStep).run_if(crate::ride::riders_tick))
            .add_systems(PostUpdate, lay_out.after(bevy::transform::TransformSystems::Propagate).after(crate::render::in_view::InViewSet).in_set(crate::mode::RaceSystems));
    }
}

/// Each racer's glow.
#[derive(Resource, Default)]
struct Glows(Vec<Glow>);

/// The riders' tick phase 11's glow step (`fx_punch_glow_step`).
#[allow(clippy::too_many_arguments)]
fn step(
    ride: Option<Res<crate::ride::Ride>>,
    mut trails: ResMut<crate::fx::trail::Trails>,
    mut glows: ResMut<Glows>,
    riders: Query<(Entity, &Rider, &RacerIndex)>,
    joints: Query<(&Name, &GlobalTransform)>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut found: Local<crate::mode::Fresh<std::collections::HashMap<Entity, [Option<Entity>; 2]>>>,
    poses: Res<crate::fx::ribbon::TickPoses>,
    mut seen: Local<Vec<u32>>,
) {
    let found = found.get(&race_epoch);
    let Some(ride) = ride else { return };
    let racers = &ride.race.racers;
    if glows.0.len() != racers.len() {
        glows.0 = vec![Glow::default(); racers.len()];
    }
    // A machine reset turns it off (`fx_punch_glow_reset`: `+0xA0` 0).
    for k in crate::ride::machine_resets(&ride, &mut seen) {
        if let Some(g) = glows.0.get_mut(k) {
            *g = Glow::default();
        }
    }
    // Each racer's hands (handleft `C+0x8B0`, handright `C+0x8B8`) as last
    // drawn.
    let mut hands = vec![None; racers.len()];
    for (entity, rider, index) in &riders {
        let j = found.entry(entity).or_insert_with(|| {
            let named = |name: &str| rider.joints.iter().copied().find(|&e| joints.get(e).is_ok_and(|(n, _)| n.as_str().eq_ignore_ascii_case(name)));
            [named("handleft"), named("handright")]
        });
        let at = |e: Option<Entity>| e.and_then(|e| joints.get(e).ok()).map(|(_, g)| bone(g, Quat::IDENTITY, Vec3::ZERO));
        if let (Some(left), Some(right), Some(slot)) = (at(j[0]), at(j[1]), hands.get_mut(index.0)) {
            *slot = Some((left, right));
        }
    }
    // As the tick posed them, where it did (`crate::fx::ribbon::TickPoses`).
    for (k, slot) in hands.iter_mut().enumerate() {
        if let (Some(left), Some(right)) = (poses.bone(k, "handleft"), poses.bone(k, "handright")) {
            *slot = Some((left, right));
        }
    }
    let rand = &mut trails.rand;
    for (k, racer) in racers.iter().enumerate() {
        let Some((left, right)) = hands[k] else { continue };
        let b = &racer.board;
        let fight = b.fight;
        // Layer 1's anim: a punch or block not fading out beneath what came
        // after it (the layer's id).
        // A rider a cinematic drives plays the script's clips on an anim
        // controller its begin reset (`rider_reset_for_run`): no punch or
        // block on its layers.
        let acting = ride.cine.acting.get(k).is_some_and(Option::is_some);
        let fight = fight.filter(|_| !acting);
        let on_layer = fight.filter(|f| f.on_layer());
        let input = Input {
            power: b.fight.map_or(0.0, |f| f.power),
            // The hold's id until its stop (`anim_layer_stop` puts 0x1B6 in
            // the layer's id word as it starts fading).
            layer0: fight.and_then(|f| f.hold).filter(|h| h.out.is_none()).map(|h| h.anim),
            layer1: on_layer.map(|f| f.anim),
            landing: on_layer.is_some_and(|f| f.hitting()),
            stance: b.stance(),
            left,
            right,
        };
        glows.0[k].step(&input, rand);
    }
}

/// This frame's sprites (`fx_punch_glow_draw`, for a rider in view): each
/// glow that is on, its colour × 128 as integers.
fn lay_out(glows: Res<Glows>, in_view: Res<crate::render::in_view::InView>, split: Res<crate::render::in_view::SplitDraw>, mut more: ResMut<MoreSprites>) {
    let sprites = more.0.entry("punch").or_default();
    sprites.clear();
    for (k, g) in glows.0.iter().enumerate().filter(|(k, g)| g.on && in_view.of(*k)) {
        // Split screen: in the views its rider is drawn in.
        let views = split.views_of(k);
        sprites.extend(g.sparkles.iter().map(|s| Sprite {
            centre: crate::world::to_bevy(s.place.to_array()),
            half: s.size / 100.0,
            rgba: (s.colour * 128.0).to_array().map(|c| c as u8),
            texture: TEXTURE,
            cap: UNBOUNDED,
            blend: ADDED,
            turn: 0.0,
            clamp: true,
            views,
            kind4: false,
        }));
    }
}
