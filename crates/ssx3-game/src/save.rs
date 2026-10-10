//! The memory card's stand-in (`--save <file>`, `ssx3_save::Card`): the
//! global save and player 1's profile save, as the game builds them. Read
//! as a race is set up (the profile's rivalries into bank 0 before the
//! set-up's decay and its character's stats into your rider, `ride.rs`;
//! the records into the HUD's table, `hud.rs`)
//! and written again whenever either changes: a knock's tally or a decay,
//! a run entered in the records. Without `--save` every run is a new
//! career with the disc's records, as a game with no card loaded.
//!
//! When the game writes its saves (the front end's memory card screens and
//! any save after an event) isn't read: the port writes at once
//! (`docs/deviations.md`, *The save*).

use bevy::prelude::*;
use ssx3_ride::rivals::Rivalry;

pub struct SavePlugin;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, persist.in_set(crate::mode::RaceSystems));
    }
}

fn card(args: &crate::Args) -> Option<ssx3_save::Card> {
    let path = args.save.as_ref()?;
    ssx3_save::Card::load(std::path::Path::new(path)).map_err(|e| warn!("--save {path}: {e}")).ok()
}

/// The card's profile's rivalries (`save_profile_load`), for bank 0.
pub(crate) fn profile_rivalries(args: &crate::Args) -> Option<[[Rivalry; 10]; 10]> {
    card(args)?.profile.map(|p| p.rivalries())
}

/// The card's profile's stats for `character` (`+0xBDF`, which
/// `stats_load` puts in the race's table): the first player's, profile 0.
pub(crate) fn profile_stats(args: &crate::Args, character: usize) -> Option<ssx3_ride::stats::Stats> {
    card(args)?.profile.map(|p| ssx3_ride::stats::Stats::of(p.stats(character.min(9))))
}

/// The card's profile's freestyle difficulty for `character`
/// (`newplayer_difficulty(0)`, `+0x284`), which the trick events' AI
/// scores read.
pub(crate) fn profile_difficulty(args: &crate::Args, character: usize) -> Option<i32> {
    card(args)?.profile.map(|p| i32::from(p.difficulty(character.min(9), 0).0))
}

/// The card's global save's records (`save_global_load`) into `records`.
pub(crate) fn load_records(args: &crate::Args, records: &mut ssx3_hud::records::Records) {
    if let Some(g) = card(args).and_then(|c| c.global) {
        records.load_bytes(&g.records);
    }
}

/// What was last written.
#[derive(Default)]
struct Written {
    card: ssx3_save::Card,
    tables: Option<ssx3_save::CareerTables>,
    rivalries: Option<[[Rivalry; 10]; 10]>,
    records: Vec<u8>,
}

/// Writes the card when the rivalries or the records have changed.
fn persist(args: Res<crate::Args>, ride: Option<Res<crate::ride::Ride>>, hud: Option<Res<crate::hud::GameHud>>, trace: Option<Res<crate::trace_view::TraceView>>, mut state: Local<Option<Written>>) {
    let (Some(path), Some(ride), Some(hud)) = (args.save.as_ref(), ride, hud) else { return };
    if trace.is_some() {
        return;
    }
    let s = state.get_or_insert_with(|| {
        let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
        let exe = std::fs::read(extracted.join("SLES_516.97")).ok().and_then(|d| ssx3_formats::elf::Image::parse(&d).ok());
        let card = card(&args).unwrap_or_default();
        Written { rivalries: card.profile.as_ref().map(|p| p.rivalries()), records: card.global.as_ref().map(|g| g.records.clone()).unwrap_or_default(), card, tables: exe.as_ref().and_then(ssx3_save::CareerTables::read) }
    });
    let rivalries = ride.race.relations.banks[0];
    let records = hud.records().to_bytes();
    if s.rivalries == Some(rivalries) && s.records == records {
        return;
    }
    if s.card.profile.is_none() {
        let Some(tables) = &s.tables else { return };
        s.card.profile = Some(ssx3_save::Profile::new_career(&hud.player_name(), tables));
    }
    if let Some(p) = &mut s.card.profile {
        p.set_rivalries(&rivalries);
    }
    match &mut s.card.global {
        Some(g) => g.records.clone_from(&records),
        None => s.card.global = Some(ssx3_save::Global::new(hud.records())),
    }
    s.rivalries = Some(rivalries);
    s.records = records;
    if let Err(e) = s.card.save(std::path::Path::new(path)) {
        warn!("--save {path}: {e}");
    }
}
