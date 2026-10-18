//! The `autosave` mod's seam (`docs/mods.md`): the memory card written by
//! itself when the career in memory changes, at a safe point
//! (`ssx3_mods::autosave` decides when). With the mod off the system
//! returns at once and World Circuit's save question is the game's.

use bevy::prelude::*;
use ssx3_mods::Mod;
use ssx3_mods::autosave::{Autosave, Point};

use crate::Args;
use crate::mode::AppState;
use crate::save::Career;

#[derive(Default)]
pub struct State {
    decide: Autosave,
    /// The career's prints as last looked at.
    prints: Option<(u64, u64)>,
    /// An event under way last frame (a race without its results).
    under_way: bool,
    /// "No card file" said once.
    told: bool,
}

/// Each frame, after the career's own systems.
#[allow(clippy::too_many_arguments)]
pub fn autosave(
    time: Res<Time>,
    args: Res<Args>,
    app: Res<bevy::state::state::State<AppState>>,
    ride: Option<Res<crate::ride::Ride>>,
    trace: Option<Res<crate::trace_view::TraceView>>,
    hud: Option<ResMut<crate::ui::hud::GameHud>>,
    mut career: ResMut<Career>,
    mut state: Local<State>,
) {
    let on = super::on(&args, Mod::Autosave);
    // World Circuit's save question (`ssx3_hud::overlay`), skipped with the
    // option: the mod saves as the race is left.
    let skip = ssx3_mods::autosave::skip_question(on, &args.mod_options);
    if let Some(mut hud) = hud
        && hud.flow.overlays.skip_save_question != skip
    {
        hud.flow.overlays.skip_save_question = skip;
    }
    if !on || trace.is_some() {
        return;
    }
    // Not mid-race: the front end, the loading screens, a race whose
    // results are ranked, free ride (the hub). An event ends as its results
    // are ranked or the race is left.
    let racing = *app.get() == AppState::Race;
    let under_way = racing && ride.as_ref().is_some_and(|r| r.race.taken.is_none());
    let at = Point { safe: !under_way || ride.as_ref().is_some_and(|r| r.free_ride), ended: state.under_way && !under_way };
    state.under_way = under_way;
    if career.is_changed() || state.prints.is_none() || state.decide.waiting() || at.ended {
        state.prints = Some(career.autosave_prints());
    }
    let Some((now, card)) = state.prints else { return };
    let when = ssx3_mods::autosave::when(&args.mod_options);
    if !state.decide.frame(now, card, at, time.delta_secs(), when) {
        return;
    }
    match career.autosave_write() {
        Ok(Some(path)) => {
            info!("autosave: the card written to {}", path.display());
            state.decide.written(now);
        }
        Ok(None) => {
            if !state.told {
                info!("autosave: this run has no memory card (--no-save, or a reproducible run without --save), so nothing is written");
                state.told = true;
            }
            // Nothing to write to: the change counts as kept.
            state.decide.written(now);
        }
        Err(e) => {
            warn!("autosave: the card not written ({e}); trying again later");
            state.decide.failed();
        }
    }
    state.prints = Some(career.autosave_prints());
}
