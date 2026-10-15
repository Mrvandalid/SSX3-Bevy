//! The marker beam over a rider (`docs/code/effects.md`, *The marker beam*;
//! [`ssx3_fx::beam`]): each racer's pulse stepped every tick (the riders'
//! effects, `fx_beam_step`), and each frame, per view, the strip over the
//! riders shown in it (`fx_beam_draw`, `Rider+0xB00`), facing that view's
//! camera, handed to the ribbons' pass for that view alone
//! (`crate::fx::ribbon::EffectDraws`).

use bevy::prelude::*;
use ssx3_fx::beam::{Beam, RATE, Shown};

use crate::mode::RaceApp;

pub struct BeamPlugin;

impl Plugin for BeamPlugin {
    fn build(&self, app: &mut App) {
        app.init_race_resource::<Beams>()
            .add_systems(FixedPostUpdate, step_beams.after(crate::fx::trail::step_trails).run_if(crate::ride::riders_tick))
            .add_systems(PostUpdate, draw_beams.after(bevy::transform::TransformSystems::Propagate).in_set(crate::mode::RaceSystems));
    }
}

/// Each racer's beam (`+0xB00`).
#[derive(Resource, Default)]
struct Beams(Vec<Beam>);

/// `fx_beam_step` for each racer: a player's pulses.
fn step_beams(ride: Option<Res<crate::ride::Ride>>, mut beams: ResMut<Beams>, mut seen: Local<Vec<u32>>) {
    let Some(ride) = ride else { return };
    let race = &ride.race;
    if beams.0.len() != race.racers.len() {
        beams.0 = vec![Beam::default(); race.racers.len()];
    }
    // A machine reset (`fx_beam_reset`).
    for k in crate::ride::machine_resets(&ride, &mut seen) {
        if let Some(b) = beams.0.get_mut(k) {
            *b = Beam::default();
        }
    }
    for (beam, racer) in beams.0.iter_mut().zip(&race.racers) {
        beam.step(racer.board.human, RATE);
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

/// `fx_beam_draw` in each view for each racer, in view or not (`riders_draw`
/// `0x1291E0` calls it for every rider of its list, where the sparks, the
/// anger, the spray and the fist's glow ask `rider_visible`): the players
/// first in the race's list, each its own player (`+0x870`); view 0 follows
/// player 0, view 1 player 1. With one player, the event's type
/// (`0x535612`) the set-up's and its kind (`GameModule+0x78`'s `+0x1BC`)
/// the section manager's event loaded; the port's modes never set
/// `0x534530`.
#[allow(clippy::too_many_arguments)]
fn draw_beams(
    ride: Option<Res<crate::ride::Ride>>,
    beams: Res<Beams>,
    mains: Query<&GlobalTransform, crate::views::MainView>,
    seconds: Query<&GlobalTransform, (With<Camera3d>, With<crate::views::SecondView>)>,
    riders: Query<(&crate::render::shadow::ShadowCaster, &crate::ride::RacerIndex)>,
    globals: Query<&GlobalTransform>,
    mut draws: ResMut<crate::fx::ribbon::EffectDraws>,
    (setup, stream): (Option<Res<crate::mode::RaceSetup>>, Option<Res<crate::world::stream::WorldStream>>),
) {
    let Some(ride) = ride else { return };
    let race = &ride.race;
    let players = race.racers.iter().filter(|r| r.board.human).count() as u32;
    let views = ride.second.as_ref().map_or(1, |s| s.views) as u32;
    let cameras = [mains.iter().next(), seconds.iter().next()];
    let event_type = setup.as_deref().and_then(|s| s.event()).map_or(0, |(_, _, ty)| ty);
    let event_kind = stream.as_ref().map(|s| s.streaming.sections.event as u32);
    for (v, camera) in cameras.into_iter().enumerate() {
        let Some(camera) = camera else { continue };
        let shown = Shown { players, event_type, event_kind, views, view_player: v as i32, flag_534530: false };
        let (side, up) = (game_dir(camera.right().into()), game_dir(camera.up().into()));
        for (caster, index) in &riders {
            let (Some(beam), Some(racer)) = (beams.0.get(index.0), race.racers.get(index.0)) else { continue };
            let human = racer.board.human;
            let player = if human { index.0 as i32 } else { -1 };
            let acting = ride.cine.acting.get(index.0).is_some_and(Option::is_some);
            if !shown.of(human, player, false, acting) {
                continue;
            }
            let Some(head) = caster.bones[0].and_then(|j| caster.joints.get(j)).and_then(|&e| globals.get(e).ok()) else { continue };
            draws.1.push((v as u8,beam.draw(game_point(head.translation()), side, up)));
        }
    }
}
