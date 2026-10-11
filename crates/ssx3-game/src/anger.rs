//! The AI riders' anger (`docs/code/effects.md`, *Anger*;
//! [`ssx3_fx::anger`]): each AI racer's step every tick with its
//! aggression toward your rider (the race's rivalries,
//! `Relations::aggression`), and each frame its exclamation mark over the
//! head as drawn, facing the camera, handed to the ribbons' pass
//! (`crate::ribbon::EffectDraws`), which draws the effects' strips.

use bevy::prelude::*;
use crate::mode::RaceApp;
use ssx3_fx::anger::{self, Anger};

pub struct AngerPlugin;

impl Plugin for AngerPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<Angers>()
            .add_systems(FixedPostUpdate, step_anger.after(crate::trail::step_trails).run_if(crate::ride::riders_tick))
            .add_systems(PostUpdate, draw_anger.after(bevy::transform::TransformSystems::Propagate).after(crate::in_view::InViewSet).in_set(crate::mode::RaceSystems));
    }
}

/// Each racer's anger object (`+0xAF0`).
#[derive(Resource, Default)]
struct Angers(Vec<Anger>);

/// The riders' tick phase 11's anger step (`fx_anger_step`): one view,
/// following your rider (racer 0). A racer a cinematic drives
/// (`crate::nis::Acting`) is the interface-driven one (`C+0xAC4`, set by
/// `rider_reset_for_run`), its strength zeroed; the port races only (the
/// event kind 0).
fn step_anger(ride: Option<Res<crate::ride::Ride>>, mut angers: ResMut<Angers>) {
    let Some(ride) = ride else { return };
    let race = &ride.race;
    if angers.0.len() != race.racers.len() {
        angers.0 = vec![Anger::default(); race.racers.len()];
    }
    for (k, (anger, racer)) in angers.0.iter_mut().zip(&race.racers).enumerate() {
        let aggression = race.relations.aggression(race.who(k), race.who(0), race.rival_character);
        let acting = ride.cine.acting.get(k).is_some_and(Option::is_some);
        anger.step(racer.board.human, acting, &[Some(i32::from(aggression))]);
    }
}

/// A Bevy point in game space (cm, Z up).
fn game_point(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) * 100.0
}

/// A Bevy direction in game axes.
fn game_dir(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// `fx_anger_draw` for each racer in view (`Rider+0xB18`): the head bone
/// as this frame draws it and the camera's axes.
fn draw_anger(
    ride: Option<Res<crate::ride::Ride>>,
    angers: Res<Angers>,
    cameras: Query<&GlobalTransform, crate::views::MainView>,
    riders: Query<(&crate::shadow::ShadowCaster, &crate::ride::RacerIndex)>,
    globals: Query<&GlobalTransform>,
    in_view: Res<crate::in_view::InView>,
    mut draws: ResMut<crate::ribbon::EffectDraws>,
) {
    let (Some(ride), Some(camera)) = (ride, cameras.iter().next()) else { return };
    let view = anger::View { eye: game_point(camera.translation()), right: game_dir(camera.right().into()), up: game_dir(camera.up().into()), forward: game_dir(camera.forward().into()) };
    for (caster, index) in riders.iter().filter(|(_, index)| in_view.of(index.0)) {
        let (Some(anger), Some(racer)) = (angers.0.get(index.0), ride.race.racers.get(index.0)) else { continue };
        let Some(head) = caster.bones[0].and_then(|j| caster.joints.get(j)).and_then(|&e| globals.get(e).ok()) else { continue };
        draws.0.extend(anger.draw(racer.board.human, 0, game_point(head.translation()), &view));
    }
}
