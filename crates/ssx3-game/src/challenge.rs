//! World Circuit's challenges the port runs with their handlers
//! (`ssx3_ride::event::ChallengeEvent`, `docs/code/challenges.md`): the
//! peak challenges (handler 4, the Time Challenges, types 6–8; handler 7,
//! the Points Challenges, 9–11), from the peak's back country down the
//! mountain alone against a time limit, and the rival points challenge
//! (handler 6, type 5) against the location's rival. (The rival time
//! challenge, handler 5, is a race in one heat: `crate::ride::Heats`.)

use ssx3_ride::event::{ChallengeEvent, ChallengeRecord, Split};

/// A challenge's handler and what its set-up reads again on a restart.
pub(crate) struct Challenge {
    pub(crate) event: ChallengeEvent,
    table: Vec<ChallengeRecord>,
    character: i32,
    rival: i32,
    /// `score_best_medal(0, +0x68, type)` as the set-up read it.
    best: u8,
    /// The rival points challenge's run in seconds (`newrace_event_time`
    /// with 1).
    rival_limit: i32,
    /// The player's result taken this run (`rider_result_submit` at its
    /// finish).
    pub(crate) taken: bool,
    /// The event the run started at (NewRace's at the load).
    pub(crate) start: u8,
}

impl Challenge {
    /// The set-up again (`gamemode_init_handler`: the restart's and the
    /// retry's), and the race's limit from it (`+0x78` while `+0x88`).
    pub(crate) fn setup_again(&mut self, race: &mut ssx3_ride::race::Race) {
        self.event.setup(&self.table, self.character, self.rival, self.best, self.rival_limit);
        race.time_limit = self.event.timed.then_some(self.event.limit as u32);
        self.taken = false;
    }

    /// Its kind (`[0x535610]`): 5 the time challenges (types 4, 6–8), 6
    /// the points challenges (5, 9–11).
    pub(crate) fn kind(&self) -> u8 {
        if matches!(self.event.event_type, 5 | 9..=11) { 6 } else { 5 }
    }

    /// The riders it seats (file-name prefixes, you first): you alone, or
    /// you and the rival (`+0x10` 1).
    pub(crate) fn riders(&self, you: &str) -> Vec<String> {
        let mut v = vec![you.to_string()];
        if self.event.riders > 0 {
            v.push(crate::frontend::RIDERS[self.event.characters[1].clamp(0, 9) as usize].to_string());
        }
        v
    }

    /// The results as `rider_result_submit` (`0x238230`) has the handler
    /// take them (its `+0x44`): a peak challenge's at the player's finish
    /// (`gmhandler_time_results`: its finish time, `Rider+0x478`;
    /// `gmhandler_points_results`: its score, `trick+0x198`; out of time
    /// with `Rider+0x480`), the rival points challenge's once the race is
    /// over (`race_result_score`: each slot's score, its projected score
    /// while still riding, `rider_projected_score`, 0 out of time). Whether
    /// they were taken now (the event done: `+0x9C`).
    pub(crate) fn take_results(&mut self, race: &ssx3_ride::race::Race, player_finished: bool, over: bool, projected: &[i32]) -> bool {
        let ready = if self.event.handler == 6 { over } else { player_finished };
        if self.taken || !ready {
            return false;
        }
        let Some(you) = race.racers.first() else { return false };
        self.taken = true;
        if self.event.handler == 6 {
            let scores: Vec<(i32, bool)> = race.racers.iter().enumerate().map(|(k, r)| (if r.finished.is_none() { projected.get(k).copied().unwrap_or(0) } else { r.tricks.score as i32 }, r.dnf)).collect();
            self.event.rival_results(&scores);
        } else {
            let value = if self.event.handler == 4 { (you.finished.unwrap_or(0.0) * 60.0).round() as i32 } else { you.tricks.score as i32 };
            self.event.result(&self.table, value, you.dnf);
        }
        true
    }

    /// The handler's `+0x34` as state 10 leaves (`gamemode_checkpoint`):
    /// the split for the event loaded, posted on the first rider's trick
    /// object.
    pub(crate) fn checkpoint(&mut self, race: &mut ssx3_ride::race::Race, event: i32) -> Option<Split> {
        let elapsed = (race.clock.max(0.0) * 60.0).round() as i32;
        let you = race.racers.first_mut()?;
        let split = self.event.checkpoint(&self.table, event, elapsed, you.tricks.score as i32)?;
        you.tricks.split(split);
        Some(split)
    }
}

/// The challenge's handler when the set-up is one (World Circuit, kind 5
/// or 6, types 5–11: `gamemode_select`), set up as `gamemode_init_handler`
/// does: your character, the location's rival, your best medal for the
/// challenge (its first event, `+0x68`, for the peak challenges), the
/// back country's run time for the rival points challenge.
pub(crate) fn challenge_event(args: &crate::Args, setup: &crate::mode::RaceSetup, you: &str, career: &crate::save::Career) -> Option<Challenge> {
    let (event, kind, event_type) = setup.event(args)?;
    if !matches!(kind, 5 | 6) || setup.mode(args) != 0 {
        return None;
    }
    let mut ev = ChallengeEvent::new(event_type)?;
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let exe = std::fs::read(extracted.join("SLES_516.97")).ok().and_then(|d| ssx3_formats::elf::Image::parse(&d).ok())?;
    let table = ssx3_ride::event::challenge_records(&exe)?;
    let heats = ssx3_ride::event::heat_records(&exe)?;
    let character = ssx3_ride::board::character(crate::rider::base_of(you)).unwrap_or(4);
    let code = ssx3_hud::eventselect::EVENTS.get(usize::from(event)).map_or("", |e| e.1);
    let rival = ssx3_ride::rivals::event_rival(code, character) as i32;
    // The tier reads the medal at the challenge's first event (`+0x68`,
    // which the handler sets just before): the back country's.
    let first = match event_type {
        6 | 9 => 14,
        7 | 10 => 15,
        _ => 16,
    };
    let best = if event_type >= 6 { career.best_medal(character, first, event_type) } else { 0xFF };
    // `newrace_event_time(1)`: the event's heat-1 record's seconds.
    let rival_limit = ssx3_ride::event::event_time(&heats, i32::from(event), 1).map_or(0, i32::from);
    ev.setup(&table, character as i32, rival, best, rival_limit);
    Some(Challenge { event: ev, table, character: character as i32, rival, best, rival_limit, taken: false, start: event })
}
