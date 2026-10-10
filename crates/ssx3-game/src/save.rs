//! The career kept in memory ([`Career`]) and the memory card's stand-in
//! (`--save <file>`, `ssx3_save::Card`).
//!
//! The game keeps its career in memory from race to race whether a card is
//! loaded or not: the character save banks (`docs/code/backend.md`, *The
//! character save*), the records (`0x535618`) and the Score interface's run
//! statistics (`+0x20` + profile × 0xB0). [`Career`] is that memory: the
//! global save and player 1's profile save as the game builds them, made at
//! start-up from `--save`'s card, else empty (a game with no card loaded:
//! a new career, made when the first race changes it, and the disc's
//! records). A race reads it as it is set up (the profile's rivalries into
//! bank 0 before the set-up's decay and its character's stats into your
//! rider, `ride.rs`; the records into the HUD's table, `hud.rs`) and writes
//! it back whenever the rivalries or the records change: a knock's tally or
//! a decay, a run entered in the records. With `--save` the card file is
//! written then too.
//!
//! When the game writes its saves (the front end's memory card screens and
//! any save after an event) isn't read: the port writes at once
//! (`docs/deviations.md`, *The save*).

use bevy::prelude::*;
use ssx3_ride::rivals::Rivalry;

pub struct SavePlugin;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Career>().add_systems(Update, (persist, submit).in_set(crate::mode::RaceSystems));
    }
}

/// The career in memory, from race to race in one run of the app.
#[derive(Resource)]
pub struct Career {
    /// The global save and player 1's profile save as they stand.
    pub card: ssx3_save::Card,
    /// What a new profile is made from (`chardb_load`'s tables).
    tables: Option<ssx3_save::CareerTables>,
    /// `--save`'s file, written at each change.
    path: Option<std::path::PathBuf>,
    /// The Score interface's run statistics for profile 0 (`+0x20`), as
    /// `score_submit` (`0x154B28`) copied them at the player's last finish,
    /// with the finish time they came with.
    pub run_stats: Option<(ssx3_ride::trick::RunStats, f32)>,
    /// The `GameModeMan`'s `+0x9C`: the event done (set as a race's results
    /// are ranked after its final, `race_result_time` `0x23ACD8`; clear
    /// while one is raced), which FELoad reads (`feload_load` `0x233310`).
    pub event_done: bool,
}

impl FromWorld for Career {
    fn from_world(world: &mut World) -> Career {
        let args = world.resource::<crate::Args>();
        let path = args.save.as_ref().map(std::path::PathBuf::from);
        let card = path.as_ref().and_then(|p| ssx3_save::Card::load(p).map_err(|e| warn!("--save {}: {e}", p.display())).ok()).unwrap_or_default();
        let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
        let exe = std::fs::read(extracted.join("SLES_516.97")).ok().and_then(|d| ssx3_formats::elf::Image::parse(&d).ok());
        Career { card, tables: exe.as_ref().and_then(ssx3_save::CareerTables::read), path, run_stats: None, event_done: false }
    }
}

impl Career {
    /// The profile's rivalries (`save_profile_load`), for bank 0; none
    /// before a profile is loaded or made.
    pub fn rivalries(&self) -> Option<[[Rivalry; 10]; 10]> {
        self.card.profile.as_ref().map(|p| p.rivalries())
    }

    /// The profile's stats for `character` (`+0xBDF`, which `stats_load`
    /// puts in the race's table): the first player's, profile 0; a new
    /// career's without a profile.
    pub fn stats(&self, character: usize) -> ssx3_ride::stats::Stats {
        self.card.profile.as_ref().map(|p| ssx3_ride::stats::Stats::of(p.stats(character.min(9)))).unwrap_or_default()
    }

    /// The profile's freestyle difficulty for `character`
    /// (`newplayer_difficulty(0)`, `+0x284`), which the trick events' AI
    /// scores read; none without a profile.
    pub fn difficulty(&self, character: usize) -> Option<i32> {
        self.card.profile.as_ref().map(|p| i32::from(p.difficulty(character.min(9), 0).0))
    }

    /// The global save's records (`save_global_load`) into `records`.
    pub fn load_records(&self, records: &mut ssx3_hud::records::Records) {
        if let Some(g) = &self.card.global {
            records.load_bytes(&g.records);
        }
    }
}

/// Keeps the career when the rivalries or the records have changed, and
/// writes `--save`'s card.
fn persist(ride: Option<Res<crate::ride::Ride>>, hud: Option<Res<crate::hud::GameHud>>, trace: Option<Res<crate::trace_view::TraceView>>, mut career: ResMut<Career>) {
    let (Some(ride), Some(hud)) = (ride, hud) else { return };
    if trace.is_some() {
        return;
    }
    let rivalries = ride.race.relations.banks[0];
    let records = hud.records().to_bytes();
    let card = &career.card;
    if card.profile.as_ref().is_some_and(|p| p.rivalries() == rivalries) && card.global.as_ref().is_some_and(|g| g.records == records) {
        return;
    }
    let career = &mut *career;
    if career.card.profile.is_none() {
        let Some(tables) = &career.tables else { return };
        career.card.profile = Some(ssx3_save::Profile::new_career(&hud.player_name(), tables));
    }
    if let Some(p) = &mut career.card.profile {
        p.set_rivalries(&rivalries);
    }
    match &mut career.card.global {
        Some(g) => g.records = records,
        None => career.card.global = Some(ssx3_save::Global::new(hud.records())),
    }
    if let Some(path) = &career.path
        && let Err(e) = career.card.save(path)
    {
        warn!("--save {}: {e}", path.display());
    }
}

/// The player's run statistics as it crosses the line (`rider_finish` →
/// `rider_result_submit` → `score_submit`: the 0xAC bytes of the trick
/// object's statistics to the Score interface, for a rider with a
/// profile), and the event done once the results are ranked.
fn submit(ride: Option<Res<crate::ride::Ride>>, trace: Option<Res<crate::trace_view::TraceView>>, mut career: ResMut<Career>) {
    let Some(ride) = ride else { return };
    if trace.is_some() {
        return;
    }
    let race = &ride.race;
    let done = race.taken.is_some();
    if career.event_done != done {
        career.event_done = done;
    }
    // Profile 0: the first human rider.
    let Some(r) = race.racers.iter().find(|r| matches!(r.control, ssx3_ride::race::Control::Player)) else { return };
    if let Some(t) = r.finished
        && career.run_stats.is_none_or(|(_, at)| at != t)
    {
        career.run_stats = Some((r.tricks.run_stats(), t));
    }
}
