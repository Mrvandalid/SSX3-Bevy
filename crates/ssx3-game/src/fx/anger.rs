//! The AI riders' anger (`docs/code/effects.md`, *Anger*;
//! [`ssx3_fx::anger`]): each AI racer's step every tick with its
//! aggression toward your rider (the race's rivalries,
//! `Relations::aggression`), and each frame its exclamation mark over the
//! head as drawn, facing the camera, handed to the ribbons' pass
//! (`crate::fx::ribbon::EffectDraws`), which draws the effects' strips.

use bevy::prelude::*;
use crate::mode::RaceApp;
use ssx3_fx::anger::{self, Anger};

pub struct AngerPlugin;

impl Plugin for AngerPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<Angers>()
            .add_systems(FixedPostUpdate, step_anger.after(crate::fx::trail::step_trails).run_if(crate::ride::riders_tick))
            .add_systems(PostUpdate, draw_anger.after(bevy::transform::TransformSystems::Propagate).after(crate::render::in_view::InViewSet).in_set(crate::mode::RaceSystems));
    }
}

/// Each racer's anger object (`+0xAF0`).
#[derive(Resource, Default)]
struct Angers(Vec<Anger>);

/// The riders' tick phase 11's anger step (`fx_anger_step`): a record for
/// each view with a rider, the aggression toward that view's (racer 0's;
/// in split screen the second view's player 2, racer 1). A racer a cinematic drives
/// (`crate::nis::Acting`) is the interface-driven one (`C+0xAC4`, set by
/// `rider_reset_for_run`), its strength zeroed; the port races only (the
/// event kind 0).
fn step_anger(ride: Option<Res<crate::ride::Ride>>, mut angers: ResMut<Angers>, mut seen: Local<Vec<u32>>) {
    let Some(ride) = ride else { return };
    let race = &ride.race;
    if angers.0.len() != race.racers.len() {
        angers.0 = vec![Anger::default(); race.racers.len()];
    }
    // A machine reset zeroes it (`fx_anger_reset`).
    for k in crate::ride::machine_resets(&ride, &mut seen) {
        if let Some(a) = angers.0.get_mut(k) {
            *a = Anger::default();
        }
    }
    let two = ride.second.is_some() && race.racers.len() > 1;
    for (k, (anger, racer)) in angers.0.iter_mut().zip(&race.racers).enumerate() {
        let toward = |p: usize| Some(i32::from(race.relations.aggression(race.who(k), race.who(p), race.rival_character)));
        let acting = ride.cine.acting.get(k).is_some_and(Option::is_some);
        anger.step(racer.board.human, acting, &[toward(0), if two { toward(1) } else { None }]);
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
#[allow(clippy::too_many_arguments)]
fn draw_anger(
    ride: Option<Res<crate::ride::Ride>>,
    angers: Res<Angers>,
    cameras: Query<&GlobalTransform, crate::views::MainView>,
    second: Query<(&Camera, &GlobalTransform), With<crate::views::SecondView>>,
    riders: Query<(&crate::render::shadow::ShadowCaster, &crate::ride::RacerIndex)>,
    globals: Query<&GlobalTransform>,
    in_view: Res<crate::render::in_view::InView>,
    split: Res<crate::render::in_view::SplitDraw>,
    mut draws: ResMut<crate::fx::ribbon::EffectDraws>,
) {
    let (Some(ride), Some(camera)) = (ride, cameras.iter().next()) else { return };
    let view_of = |c: &GlobalTransform| anger::View { eye: game_point(c.translation()), right: game_dir(c.right().into()), up: game_dir(c.up().into()), forward: game_dir(c.forward().into()) };
    // Split screen: each view draws its riders' marks with its own record
    // and camera (`riders_draw` per view; the record of the view drawn).
    let views: Vec<(usize, anger::View)> = match second.iter().find(|(c, _)| c.is_active) {
        Some((_, c2)) if split.on => vec![(0, view_of(camera)), (1, view_of(c2))],
        _ => vec![(0, view_of(camera))],
    };
    for (caster, index) in riders.iter().filter(|(_, index)| in_view.of(index.0)) {
        let (Some(anger), Some(racer)) = (angers.0.get(index.0), ride.race.racers.get(index.0)) else { continue };
        let Some(head) = caster.bones[0].and_then(|j| caster.joints.get(j)).and_then(|&e| globals.get(e).ok()) else { continue };
        let head = game_point(head.translation());
        if views.len() == 1 {
            draws.0.extend(anger.draw(racer.board.human, 0, head, &views[0].1));
            continue;
        }
        for (v, view) in &views {
            if split.shows(*v, index.0) {
                draws.1.extend(anger.draw(racer.board.human, *v, head, view).map(|d| (*v as u8, d)));
            }
        }
    }
}
