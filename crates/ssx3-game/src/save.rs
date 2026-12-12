//! The career kept in memory ([`Career`]) and the memory card's stand-in
//! (a file, `ssx3_save::Card`).
//!
//! The card is always inserted, as a PS2's would be: the player's card in
//! the config folder ([`default_card_path`],
//! `%APPDATA%\ssx3-port\memcard.ssx3card`) unless `--save <file>` names
//! another. `--no-save` runs without one (a game with no card), and so do
//! the reproducible runs (`--trace`, `--screenshot`, `--frames`) unless
//! `--save` is given, so the tools never read or write the player's card
//! ([`card_path`]). Each write keeps the file it replaces as
//! `<card>.bak` (`ssx3_save::Card::save`); a card that can't be read is
//! read from that backup.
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
use ssx3_rider::rivals::Rivalry;

pub struct SavePlugin;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Career>().add_systems(Update, (persist, submit).in_set(crate::mode::RaceSystems)).add_systems(First, money_language);
    }
}

/// The options word's language for the money on screen (`fe_format_money`
/// reads the word's bits 22–24 each time).
fn money_language(career: Res<Career>) {
    if career.is_changed() {
        ssx3_hud::charequip::set_money_language((career.options >> 22 & 7) as u8);
    }
}

/// The career in memory, from race to race in one run of the app.
#[derive(Resource)]
pub struct Career {
    /// The new-career flags cleared without a profile, a bit a character
    /// ([`Career::career_new`]).
    career_old: u16,
    /// The profile in memory belongs to the card's file `card.slot` (loaded
    /// from it or saved to it); a new career doesn't until it is saved. For
    /// the `autosave` mod, which never writes a new career over a file.
    bound: bool,
    /// The global save and player 1's profile save as they stand.
    pub card: ssx3_save::Card,
    /// What a new profile is made from (`chardb_load`'s tables).
    tables: Option<ssx3_save::CareerTables>,
    /// The outfit data's hand matches (`ssx3_save::race_worn`).
    hands: Vec<(u32, i16, i16)>,
    /// `--save`'s file, written when the front end's save screens save and
    /// World Circuit's save question says Yes.
    path: Option<std::path::PathBuf>,
    /// The records in memory (the global save's block, `save_global_load`
    /// fills it and `save_settings_build` copies it): none, the disc's
    /// defaults.
    records: Option<Vec<u8>>,
    /// The Score interface's run statistics for profile 0 (`+0x20`), as
    /// `score_submit` (`0x154B28`) copied them at the player's last finish,
    /// with the finish time they came with.
    pub run_stats: Option<(ssx3_rider::trick::RunStats, f32)>,
    /// Multiplayer's two players as the results were ranked
    /// (`results_rank_scores`: the places `0x536130`; the results
    /// `0x536040`, seconds here) with each one's run statistics as its
    /// finish submitted them, which `103MPStat` shows; none outside it.
    pub mp_results: Option<[(ssx3_rider::trick::RunStats, usize, f32, i32); 2]>,
    /// The `GameModeMan`'s `+0x9C`: the event done (set as a race's results
    /// are ranked after its final, `race_result_time` `0x23ACD8`; clear
    /// while one is raced), which FELoad reads (`feload_load` `0x233310`).
    pub event_done: bool,
    /// The prize money and the platinum targets (`econ_prize`,
    /// `newrace_platinum_target`).
    economy: Option<ssx3_save::Economy>,
    /// The records' rows (`result_slot`), for an event's result record.
    slots: Option<ssx3_hud::records::Records>,
    /// The Reward interface's `+0x10` and `+0x14`: the prize last paid and
    /// its medal (`reward_event_result`).
    pub last_reward: Option<(u32, u8)>,
    /// The career's paths and milestones (`ssx3_save::rewards`) and what
    /// they keep through an event: the earnings goal, the session's total
    /// and the rewards' log.
    rewards: Option<ssx3_save::RewardTables>,
    pub session: ssx3_save::Session,
    /// The outfit items' names by character and id (`BOLTPS2.DAT`), for
    /// the rewards' list.
    bolt_names: std::collections::HashMap<(u8, i16), String>,
    /// The outfit items as the outfit cheats read them (`fe_cheat_code`):
    /// character, id, the peak byte (`+0x02`) and whether the boards'
    /// folder (gp−0x1F10, 3) is its parent or an ancestor's
    /// (`bolt_item_under` `0x14D908`).
    cheat_items: Vec<(u8, i16, i8, bool)>,
    /// The `unlocks` and `cheats` mods' grants in the career
    /// (`crate::mods::unlocks`, [`Career::set_grants`]): the key of the set,
    /// 0 none; and the profile's bits that those kept out of the card
    /// flipped (the profile with them XOR the career's own), none when none
    /// are kept out.
    pub granted: u64,
    grant_flips: Option<Vec<u8>>,
    /// The extra characters' ids the rewards file lists (`RWRDPS2.DAT`'s
    /// type 8), for the `unlocks` mod's riders.
    extra_ids: Vec<u32>,
    /// The options word (`0x535010`): the console's first values
    /// (`0x14F4F8`) with the sound's defaults (`options_defaults_audio`,
    /// `0x14F458`), as `0x14F418` makes them; the options overlay changes
    /// it (`ssx3_hud::overlay`).
    pub options: u32,
    /// The slots' controller settings (NewPlayer: the vibration, the
    /// layout), which the front end's controller options change.
    pub controls: [ssx3_hud::optscreens::Controls; 2],
    /// The sound object's radio mode (`+0x608C`, `music_set_radio_mode`):
    /// 0 from boot, set by the audio options and kept from race to race.
    pub radio_mode: u32,
    /// The pause menu's audio options' item, kept from race to race: in a
    /// race the front end's menu memory (gp+0x1E10) is freed
    /// (`femodule_may_leave` → `fe_menumem_free`, its buffer 0), so
    /// `fe_menumem_get` and the end's save read and write the byte at
    /// address 0 + the state's id (16), which outlives the races. (Its
    /// value before the first save is the console's: 0 here.)
    pub audio_menu: u8,
    /// NewPlayer's slot 0's name as the nickname's keyboard set it
    /// (`0x147138`); none: a new game's, `kT_MEMPlayerName`'s "PLAYER 1".
    pub slot_name: Option<String>,
    /// NewPlayer's slot 0's cheat character (`+0x4C`, `0x1474A8`) as the
    /// cheat character select set it: 0 the character's own.
    pub cheat_character: u32,
    /// The screen position: the options block's bytes 6 (x) and 5 (y),
    /// which the options' screen position popup sets (the picture moved by
    /// them: `crate::render::screen::Position`).
    pub screen_pos: (i8, i8),
    /// The rest of the live options block (`0x535298`, 0x288 bytes) as the
    /// global save takes it whole (`save_settings_build`): the word and the
    /// screen position are [`Self::options`] and [`Self::screen_pos`]; the
    /// block is zero at boot (bss) but for byte 4's two low bits, 1
    /// (`options_defaults_audio` `0x14F458`, from `options_defaults`); the
    /// ten quick messages (`0x535017`) only the online screens write; a
    /// settings load copies the card's block in.
    pub options_block: Vec<u8>,
    /// A replay file the load replay read (`replay_load_saved`'s buffer),
    /// for the game the front end starts next to watch.
    pub replay: Option<ssx3_save::replay::ReplayFile>,
}

impl FromWorld for Career {
    fn from_world(world: &mut World) -> Career {
        let args = world.resource::<crate::Args>();
        let path = args.save.as_ref().map(std::path::PathBuf::from);
        let card = path.as_deref().map(load_card).unwrap_or_default();
        let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
        let exe = ssx3_formats::release::load_exe(extracted);
        // The rewards' picks read the rewards file's counts and the outfit
        // items (`rewards_table`, the bolt manager).
        let bolt = ssx3_formats::data::read(extracted.join("DATA/CHAR/BOLTPS2.DAT")).ok().and_then(|d| ssx3_formats::rider::bolt::parse(&d).ok());
        let names = ssx3_formats::data::read(extracted.join("DATA/BE/RWRDPS2.DAT")).ok().and_then(|d| ssx3_hud::reward_list::RewardNames::parse(&d));
        // The extra characters the rewards file lists (type 8, the id in the
        // fourth word's top byte), which the `unlocks` mod gives.
        let extra_ids = names.as_ref().map(|n| n.records[8].iter().map(|r| r.2 >> 24).filter(|id| (10..30).contains(id)).collect()).unwrap_or_default();
        let rewards = exe.as_ref().and_then(ssx3_save::RewardTables::read).map(|mut t| {
            if let Some(n) = &names {
                t.item_counts = [n.types[3].len(), n.types[4].len(), n.types[5].len(), n.types[6].len(), n.types[7].len()];
            }
            if let Some(b) = &bolt {
                t.bolts = b.items.iter().map(|i| (i.character, i.id, i.flags, i.price)).collect();
            }
            t
        });
        Career {
            card,
            hands: bolt.as_ref().map(|b| b.hands.clone()).unwrap_or_default(),
            // With each character's new-career outfit from the outfit data.
            tables: exe.as_ref().and_then(ssx3_save::CareerTables::read).map(|t| match ssx3_formats::data::read(extracted.join("DATA/CHAR/BOLTPS2.DAT")).ok().and_then(|d| ssx3_formats::rider::bolt::parse(&d).ok()) {
                Some(bolt) => t.with_outfits(&bolt),
                None => t,
            }),
            path,
            records: None,
            run_stats: None,
            mp_results: None,
            event_done: false,
            economy: exe.as_ref().and_then(ssx3_save::Economy::read),
            slots: exe.as_ref().and_then(ssx3_hud::records::Records::defaults),
            last_reward: None,
            rewards,
            bolt_names: bolt.as_ref().map(|b| b.items.iter().map(|i| ((i.character, i.id), i.name.clone())).collect()).unwrap_or_default(),
            cheat_items: bolt.as_ref().map(cheat_items).unwrap_or_default(),
            session: ssx3_save::Session::default(),
            // The console's screen setting: 4:3, or for a look at the
            // widescreen modes `SSX3_CONSOLE_SCREEN=1` (full: anamorphic) or
            // `2` (16:9), as `0x14F4F8` takes them (`crate::render::screen`).
            options: (ssx3_hud::draw::options_start() & 0xFFFF_0000)
                | ssx3_hud::draw::console_screen_bits(std::env::var("SSX3_CONSOLE_SCREEN").ok().and_then(|v| v.parse().ok()).unwrap_or(0))
                | ssx3_audio::mix::OPTIONS_AUDIO_DEFAULTS,
            controls: Default::default(),
            radio_mode: 0,
            audio_menu: 0,
            slot_name: None,
            cheat_character: 0,
            screen_pos: (0, 0),
            options_block: boot_options_block(),
            replay: None,
            career_old: 0,
            bound: false,
            granted: 0,
            grant_flips: None,
            extra_ids,
        }
    }
}

/// A career's profile set aside while a race of the `online` mod loads
/// (`crate::mods::online_race`), so every machine sets the race up as a new
/// career would (the AI's skills, the riders' starts and stats, the
/// rivalries): what [`Career::set_aside`] took and [`Career::put_back`]
/// returns.
pub(crate) struct SetAside {
    profile: Option<ssx3_save::Profile>,
    career_old: u16,
}

impl Career {
    /// The profile and the new-career flags taken out ([`SetAside`]).
    pub(crate) fn set_aside(&mut self) -> SetAside {
        SetAside { profile: self.card.profile.take(), career_old: std::mem::take(&mut self.career_old) }
    }

    /// What [`Career::set_aside`] took, back.
    pub(crate) fn put_back(&mut self, s: SetAside) {
        self.card.profile = s.profile;
        self.career_old = s.career_old;
    }

    /// The start-up's card check and load (`cFEStateMemCard`, `0x186A78`,
    /// before the title; `docs/code/frontend.md`, *At start-up*): with the
    /// card in port 1 the files of each kind counted (`0x187AA8`: the
    /// settings, the profiles, the replays), then the settings loaded when
    /// there are any (`0x187990`, `save_global_load`: the options word, the
    /// screen position, the slots' controls) and after them, or without
    /// them, the newest profile file (`0x187820`, the device's `+0x8C`:
    /// `ssx3_save::Card::newest_profile`; `save_profile_load`, its name the
    /// slot's); with neither, the front end as it is. The card file is
    /// always there, formatted and with room, so the check's questions (no
    /// card, unformatted, no space) never come (`docs/deviations.md`, *The
    /// save*).
    pub fn startup_load(&mut self) {
        if self.path.is_none() {
            return;
        }
        self.load_settings();
        if let Some(slot) = self.card.newest_profile() {
            self.load_profile(slot);
        }
    }

    /// The device's newest profile file (`+0x8C`, `0x2C6220`).
    pub fn newest_profile(&self) -> Option<usize> {
        self.card.newest_profile()
    }

    /// `save_global_load` (`0x152C20`) of the card's settings: the options
    /// word, the screen position and the slots' controls.
    fn load_settings(&mut self) {
        if let Some(g) = &self.card.global {
            self.records = Some(g.records.clone());
            self.options = g.options_word();
            self.options_block.clone_from(&g.options);
            self.options_block.resize(ssx3_save::OPTIONS, 0);
            if let (Some(&y), Some(&x)) = (g.options.get(5), g.options.get(6)) {
                self.screen_pos = (x as i8, y as i8);
            }
            for (i, c) in self.controls.iter_mut().enumerate() {
                c.vibration = g.slots[i] & 1 != 0;
                c.layout = ((g.slots[i] >> 1) & 0xFF) as u8;
            }
        }
    }

    /// `save_profile_load` of profile file `slot`: the career in memory,
    /// its name the slot's.
    fn load_profile(&mut self, slot: usize) {
        let Some(p) = self.card.files.get(slot).cloned().flatten() else { return };
        if let Some(path) = &self.path {
            info!("the memory card {}: profile file {slot} ({}) loaded", path.display(), p.name);
        }
        self.slot_name = Some(p.name.clone());
        self.card.profile = Some(p);
        self.grants_gone();
        self.card.slot = slot;
        self.bound = true;
    }

    /// The profile's rivalries (`save_profile_load`), for bank 0; none
    /// before a profile is loaded or made.
    pub fn rivalries(&self) -> Option<[[Rivalry; 10]; 10]> {
        self.card.profile.as_ref().map(|p| p.rivalries())
    }

    /// The profile's stats for `character` (`+0xBDF`, which `stats_load`
    /// puts in the race's table): the first player's, profile 0; a new
    /// career's without a profile.
    /// `player_career_new` for `character` (its record's `+0x000`): the
    /// profile's, or without one (the port's new career) set until
    /// [`Career::clear_career_new`].
    pub fn career_new(&self, character: usize) -> bool {
        let c = character.min(9);
        match &self.card.profile {
            Some(p) => p.career_new(c),
            None => self.career_old & 1 << c == 0,
        }
    }

    /// `player_set_career_new(…, 0)` (`0x145CB0`) for `character`.
    pub fn clear_career_new(&mut self, character: usize) {
        let c = character.min(9);
        match &mut self.card.profile {
            Some(p) => p.set_career_new(c, false),
            None => self.career_old |= 1 << c,
        }
    }

    pub fn stats(&self, character: usize) -> ssx3_rider::stats::Stats {
        self.card.profile.as_ref().map(|p| ssx3_rider::stats::Stats::of(p.stats(character.min(9)))).unwrap_or_default()
    }

    /// The items the profile's character `rider` (a base character's name)
    /// wears (flag 0x10, `rider_outfit_items`); none without a profile (a
    /// new career's outfit then, `crate::rider`) or for an override.
    pub fn worn(&self, rider: &str) -> Option<Vec<i16>> {
        if crate::rider::override_of(rider) != 0 {
            return None;
        }
        let c = ssx3_rider::board::character(rider)?;
        // A card the port wrote before it kept outfits holds none. In a
        // race the chosen items and their hand matches are worn too
        // (`bolt_game_setup`).
        self.card.profile.as_ref().map(|p| ssx3_save::race_worn(&self.hands, c as u8, &p.outfit_items(c))).filter(|w| !w.is_empty())
    }

    /// The outfit states of `character`'s record (item id, flags) as the
    /// outfit shop reads them: the profile's, else a new career's
    /// (`charsave_bolts_init`, `charsave_outfit_defaults`).
    pub fn outfit_states(&self, character: usize) -> Vec<(i16, u16)> {
        let items = match &self.card.profile {
            Some(p) => p.outfit_items(character.min(9)),
            None => self.tables.as_ref().and_then(|t| t.outfits.get(character.min(9)).cloned()).unwrap_or_default(),
        };
        items.iter().map(|i| (i.id as i16, i.flags)).collect()
    }

    /// `character`'s money (`econ_money`): 0 without a profile.
    pub fn money(&self, character: usize) -> i32 {
        self.card.profile.as_ref().map_or(0, |p| p.money(character.min(9)).0)
    }

    /// The outfit shop's change to `character`'s record (profile 0, made a
    /// new career under `name` if there's none yet), and `--save`'s card
    /// written.
    pub fn set_outfit(&mut self, name: &str, character: usize, states: &[(i16, u16)]) {
        let items: Vec<ssx3_save::OutfitItem> = states.iter().map(|&(id, flags)| ssx3_save::OutfitItem { id: id as u16, flags }).collect();
        let Some(p) = self.profile(name) else { return };
        p.set_outfit_items(character.min(9), &items);
    }

    /// The lodge's purchases for `character` (profile 0, made a new career
    /// under `name` if there's none yet): its money (`econ_spend`) and,
    /// for attributes, its stats (`econ_buy_stat`); `--save`'s card
    /// written as the outfit's is.
    pub fn set_purchase(&mut self, name: &str, character: usize, money: i32, stats: Option<[i32; 7]>) {
        let Some(p) = self.profile(name) else { return };
        let c = character.min(9);
        p.set_money(c, money);
        if let Some(s) = stats {
            p.set_stats(c, s.map(|v| v.clamp(0, 255) as u8));
        }
    }

    /// The front end's view of the career for `character`: its stats (a new
    /// career's without a profile), its record's `+0x27C` (0x11 new).
    pub fn front_end(&self, character: usize) -> ([i32; 7], u32) {
        let c = character.min(9);
        match &self.card.profile {
            Some(p) => (p.stats(c).map(i32::from), p.last_place_raw(c)),
            None => (self.tables.as_ref().map_or([5; 7], |t| t.stats[c].map(i32::from)), 0x11),
        }
    }

    /// The profile's freestyle difficulty for `character`
    /// (`newplayer_difficulty(0)`, `+0x284`), which the trick events' AI
    /// scores read; none without a profile.
    pub fn difficulty(&self, character: usize) -> Option<i32> {
        self.card.profile.as_ref().map(|p| i32::from(p.difficulty(character.min(9), 0).0))
    }

    /// The profile's race difficulty for `character` (`newplayer_difficulty(1)`,
    /// `+0x280`), which a race's AI skills read (`ai_init`); none without a
    /// profile.
    pub fn race_difficulty(&self, character: usize) -> Option<i32> {
        self.card.profile.as_ref().map(|p| i32::from(p.difficulty(character.min(9), 1).0))
    }

    /// Profile 0, made a new career if there's none yet (under the slot's
    /// name).
    fn profile(&mut self, name: &str) -> Option<&mut ssx3_save::Profile> {
        if self.card.profile.is_none() {
            let tables = self.tables.as_ref()?;
            self.card.profile = Some(ssx3_save::Profile::new_career(name, tables));
        }
        self.card.profile.as_mut()
    }

    /// A World Circuit heat's results for the player riding `character`:
    /// the race difficulty's drift (`newplayer_difficulty_up`/`_down` with
    /// 1, `race_results`); once the event is done, its place and result
    /// (`event_finished`). The medal, as the Reward interface's `+0x14`
    /// keeps it.
    #[allow(clippy::too_many_arguments)]
    pub fn heat_done(&mut self, name: &str, character: usize, event: u8, event_type: u8, done: Option<(usize, i32)>, drift: Option<ssx3_race::event::Drift>, draw: &mut dyn FnMut() -> u32) -> Option<u8> {
        self.drift(name, character, 1, drift);
        let (place, result) = done?;
        self.event_finished(name, character, event, event_type, place, result, draw)
    }

    /// A difficulty's drift for the player riding `character`
    /// (`newplayer_difficulty_up`/`_down`; `which` 0 the freestyle one,
    /// `score_results`, 1 the race's, `race_results`). Both read profile 0.
    pub fn drift(&mut self, name: &str, character: usize, which: usize, drift: Option<ssx3_race::event::Drift>) {
        let c = character.min(9);
        let Some(drift) = drift else { return };
        let Some(p) = self.profile(name) else { return };
        match drift {
            ssx3_race::event::Drift::Up => p.difficulty_up(c, which),
            ssx3_race::event::Drift::Down => p.difficulty_down(c, which),
        }
    }

    /// `score_event_finished` (`0x154F58`, from `rider_result_submit` once
    /// the `GameModeMan`'s `+0x9C` says the event is done) for the
    /// player's rider in World Circuit outside free ride: the medal for its
    /// place (`event_medal`: platinum against `newrace_platinum_target`)
    /// and `reward_event_result` (the medal recorded, the prize paid). The
    /// event is its index (its record's first word; 0x16 read as 0), its
    /// type the set-up's (`0x535612`); `result` the handler's (a race's
    /// ticks, a trick event's score). The medal, as the Reward interface's
    /// `+0x14` keeps it. Before the rewards, the PDA's messages it sends
    /// (`ssx3_save::messages`): a rival challenge's result (`0x1E2620`,
    /// before the medal's check), then with a medal the peak challenges'
    /// words (`0x1E1F00`) and, outside the rival challenges, the
    /// reminders of the back country's (`0x1E1598`); `draw` is
    /// `rand_clock`.
    /// `score_submit`'s World Circuit part (`0x154B28`) for the career's
    /// profile: `score_update_bests_wc` (the bests from the run's
    /// statistics), then `score_update_bests` with the run's value as a
    /// time (`lower`: a race's or time challenge's whole seconds) or a
    /// score, then `charsave_set_best` for the event's result record
    /// (`slot`). Whether that best was kept (the Score's `+0x10`).
    /// `score_update_bests_wc` (`0x154AC8`) alone for the career's
    /// profile: the bests from the run's statistics with no time or score
    /// (`section_enter_event`'s `0x12B180`; the caller checks World
    /// Circuit).
    pub fn update_bests_wc(&mut self, name: &str, character: usize, stats: &ssx3_rider::trick::RunStats, at: ssx3_save::BestsAt) {
        if let Some(p) = self.profile(name) {
            p.update_bests(character.min(9), stats, at, -1, -1);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn submit_bests(&mut self, name: &str, character: usize, stats: &ssx3_rider::trick::RunStats, at: ssx3_save::BestsAt, value: i32, lower: bool, slot: usize) -> bool {
        let c = character.min(9);
        let Some(p) = self.profile(name) else { return false };
        p.update_bests(c, stats, at, -1, -1);
        let (score, time) = if lower { (-1, value) } else { (value, -1) };
        p.update_bests(c, stats, at, score, time);
        p.set_best(c, slot, at.event_type, value as u32)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn event_finished(&mut self, name: &str, character: usize, event: u8, event_type: u8, place: usize, result: i32, draw: &mut dyn FnMut() -> u32) -> Option<u8> {
        let c = character.min(9);
        let (econ, slots) = (self.economy.clone()?, self.slots.clone()?);
        let id = i32::from(event);
        let medal = ssx3_race::event::event_medal(place, event_type, result, econ.platinum_target(id, event_type));
        let peak = ssx3_hud::eventselect::EVENTS.get(usize::from(event)).map_or(0, |e| usize::from(e.2));
        let at = ssx3_save::EventAt { event: id, event_type, slot: slots.slot(id, event_type), peak };
        let rewards = self.rewards.clone()?;
        let mut session = std::mem::take(&mut self.session);
        let p = self.profile(name)?;
        let slot = |e: i32, t: u8| slots.slot(e, t);
        p.mail_rival_result(c, event_type, id, place, draw);
        let Some(medal) = medal else {
            self.session = session;
            return None;
        };
        let p = self.profile(name)?;
        p.mail_challenge_words(c, draw);
        if !(4..6).contains(&event_type) {
            p.mail_reminders(c, &slot, draw);
        }
        let paid = p.event_result_full(c, &econ, &rewards, &slot, at, medal, &mut session, draw);
        info!("World Circuit: medal {medal} at event {event} (type {event_type}), {paid} paid; granted {:?}", session.log);
        self.session = session;
        self.last_reward = Some((paid, medal));
        Some(medal)
    }

    /// What the career says the transport map may offer for `character`:
    /// its flags (`+0x278`: the passes' bits 12 and 13, the notices) and
    /// the events started (`+0xACC`); none without a profile (a new
    /// career's then).
    pub fn map_career(&self, character: usize) -> Option<ssx3_hud::eventselect::Career> {
        let mut career = self.map_flags(character).unwrap_or_default();
        let Some(t) = self.rewards.as_ref() else { return self.map_flags(character) };
        // The tables' (a new career's without a profile).
        for peak in 0..3 {
            career.challenges[peak].1 = t.peak_challenges_total(peak);
            career.collectibles[peak].1 = t.peak_collectibles_total(peak);
        }
        career.challenge_tiers = t.challenge_tiers;
        career.collectible_tiers = t.collectible_tiers;
        career.earnings = t.earnings;
        let (Some(p), Some(slots)) = (self.card.profile.as_ref(), self.slots.as_ref()) else { return Some(career) };
        let c = character.min(9);
        let slot = |e: i32, ty: u8| slots.slot(e, ty);
        // What the info page's goals read (`map_peak_list_details`,
        // `map_peak_details`).
        use ssx3_hud::eventselect::{FREESTYLE, RACE};
        for peak in 0..3 {
            for (k, e) in RACE[peak].iter().enumerate() {
                career.race_medals[peak][k] = p.medal_at(c, slot(i32::from(e.event), e.event_type));
            }
            for (k, e) in FREESTYLE[peak].iter().enumerate() {
                career.freestyle_medals[peak][k] = p.medal_at(c, slot(i32::from(e.event), e.event_type));
            }
            for path in 0..4 {
                career.paths_done[peak][path] = p.path_done(c, t, &slot, peak, path);
            }
            career.challenges[peak] = (p.peak_big_challenges(c, t, peak), t.peak_challenges_total(peak));
            career.collectibles[peak] = (p.peak_collectibles_found(c, t, peak), t.peak_collectibles_total(peak));
        }
        career.earned = p.money(c).1 as u32;
        career.best_levels = p.best_levels(c).iter().map(|&l| i32::from(l)).sum();
        Some(career)
    }

    /// The paths' table (`0x45A6F8`), for the rider details' rooms.
    pub fn room_paths(&self) -> Option<ssx3_hud::rooms::Paths> {
        self.rewards.as_ref().map(|t| t.paths)
    }

    /// What the rider details' rooms read of `character`'s career
    /// (`ssx3_hud::rooms::Record`): a new career's without a profile, the
    /// totals the tables'.
    pub fn room_record(&self, character: usize) -> ssx3_hud::rooms::Record {
        // The uber tricks' records: the profile's, else a new career's
        // (`bagt_defaults`).
        let tricks = match (&self.card.profile, &self.tables) {
            (Some(p), _) => p.trick_assignments(character.min(9)).try_into().unwrap_or([0; 0x5A]),
            (None, Some(t)) => ssx3_save::trick_defaults(character.min(9) as u8, &t.trick_counts),
            (None, None) => [0; 0x5A],
        };
        let mut r = ssx3_hud::rooms::Record { tricks, ..Default::default() };
        // The career stats' platinum targets (`newrace_platinum_target`, 0
        // none), by row.
        if let Some(e) = self.economy.as_ref() {
            use ssx3_hud::careerstats::{FREESTYLE_EVENTS, RACE_EVENTS, freestyle_type, race_type};
            r.stats.race_targets = std::array::from_fn(|i| e.platinum_target(i32::from(RACE_EVENTS[i]), race_type(i)).unwrap_or(0));
            r.stats.freestyle_targets = std::array::from_fn(|i| e.platinum_target(i32::from(FREESTYLE_EVENTS[i]), freestyle_type(i)).unwrap_or(0));
        }
        let Some(t) = self.rewards.as_ref() else { return r };
        for peak in 0..3 {
            r.collectibles[peak].1 = t.peak_collectibles_total(peak);
            r.challenges[peak].1 = t.peak_challenges_total(peak);
        }
        let (Some(p), Some(slots)) = (self.card.profile.as_ref(), self.slots.as_ref()) else { return r };
        let c = character.min(9);
        let slot = |e: i32, ty: u8| slots.slot(e, ty);
        // `career_peak_locked` (`player_peak_locked`): the flags' bits 12
        // and 13 shut peaks 2 and 3.
        let f = p.flags(c);
        r.peak_open = (0..3).filter(|&k| k == 0 || f >> (11 + k) & 1 == 0).max().unwrap_or(0);
        // The career stats (`0x1F6F78`, `0x1F5DE8`, `0x1F68D8`): the passes
        // (`0x157BE0`), the levels, the bests, each row's medal platinum
        // (`reward_medal` of profile 0's record for the row's type).
        {
            use ssx3_hud::careerstats::{FREESTYLE_EVENTS, RACE_EVENTS, freestyle_type, race_type};
            let st = &mut r.stats;
            st.peak_locked = [f >> 12 & 1 != 0, f >> 13 & 1 != 0];
            st.best_levels = p.best_levels(c);
            st.bests = p.career_bests(c);
            st.race_platinum = std::array::from_fn(|i| p.medal_at(c, slot(i32::from(RACE_EVENTS[i]), race_type(i))) == 0);
            st.freestyle_platinum = std::array::from_fn(|i| p.medal_at(c, slot(i32::from(FREESTYLE_EVENTS[i]), freestyle_type(i))) == 0);
        }
        for peak in 0..3 {
            for path in 0..4 {
                r.paths_done[peak][path] = p.path_done(c, t, &slot, peak, path);
                for goal in 0..5 {
                    let (ty, e) = t.paths[peak][path][goal];
                    if path >= 2 || ty >= 0 {
                        r.medals[peak][path][goal] = p.goal_medal(c, t, &slot, peak, path, goal);
                    }
                    let at = slot(i32::from(e), ty as u8);
                    if path < 2 && ty >= 0 && at < 26 {
                        r.best[peak][path][goal] = p.result(c, at).3;
                    }
                }
            }
            r.collectibles[peak].0 = p.peak_collectibles_found(c, t, peak);
            r.challenges[peak].0 = p.peak_big_challenges(c, t, peak);
        }
        r.earned = p.money(c).1;
        r.owned = std::array::from_fn(|k| p.kind_owned(c, t, k as u32 + 3));
        r.items = std::array::from_fn(|k| p.kind_items(c, t, k as u32 + 3));
        r.extra = p.extra_characters(c);
        (r.radio_mode, r.playlist) = (p.radio_mode(c), p.playlist(c) != 0);
        (r.songs_owned, r.songs) = (p.songs_owned(c), p.playlist(c));
        r
    }

    /// Why World Circuit's transport map wouldn't offer `event` (an index
    /// in the events table) to `character`, if it wouldn't: the first
    /// peak's events always open, a later peak's only once the career has
    /// opened it (`player_peak_locked`, `0x146008`: the record's `+0x278`
    /// bits 12 and 13, which a new career sets, as the map's peaks read
    /// them). What the `online` mod's World Circuit events ask of each
    /// player's own career (`docs/online.md`).
    pub fn event_shut(&self, character: usize, event: u8) -> Option<String> {
        let peak = ssx3_hud::eventselect::EVENTS.get(usize::from(event))?.2;
        if peak == 0 {
            return None;
        }
        let locked = self.card.profile.as_ref().is_none_or(|p| p.flags(character.min(9)) >> (11 + peak) & 1 != 0);
        locked.then(|| format!("peak {} isn't open in this career yet", peak + 1))
    }

    /// The events (a bit per index, the races and score events 0–13) open
    /// to `character` in World Circuit ([`Career::event_shut`]).
    pub fn open_events(&self, character: usize) -> u32 {
        (0..14u8).filter(|&e| self.event_shut(character, e).is_none()).fold(0, |m, e| m | 1 << e)
    }

    /// The map's flags of `character` (the passes, the notices, the events
    /// started).
    fn map_flags(&self, character: usize) -> Option<ssx3_hud::eventselect::Career> {
        let p = self.card.profile.as_ref()?;
        let c = character.min(9);
        let f = p.flags(c);
        Some(ssx3_hud::eventselect::Career { peak_locked: [f >> 12 & 1 != 0, f >> 13 & 1 != 0], flags: f, events_done: p.events_done(c), ..Default::default() })
    }

    /// `reward_event_start` (`0x158EA0`, state 10's enter): the rewards'
    /// log cleared (`0x15A580`, the session's total with it), the earnings
    /// goal the player's next (`reward_next_earnings_goal`), the Reward
    /// interface's medal none and prize 0, and the explore path's live goals
    /// (`reward_collectible_goal`, `reward_challenge_goal` into `0x440B48`,
    /// `0x440B58`; a new career's lowest tiers without a profile).
    pub fn event_start(&mut self, character: usize) {
        let goal = match (&self.card.profile, &self.rewards) {
            (Some(p), Some(t)) => p.next_earnings_goal(character.min(9), t),
            (None, Some(t)) => t.earnings[0],
            _ => 0,
        };
        self.session = ssx3_save::Session { earnings_goal: goal, ..Default::default() };
        match (&self.card.profile, &self.rewards) {
            (Some(p), Some(t)) => p.explore_goals(character.min(9), t, &mut self.session),
            (None, Some(t)) => {
                self.session.collectible_goals = std::array::from_fn(|p| t.collectible_tiers[p][3]);
                self.session.challenge_goals = std::array::from_fn(|p| t.challenge_tiers[p][3]);
            }
            _ => {}
        }
        self.last_reward = None;
    }

    /// What the scripts' collectables read of the saved game
    /// (`mission_collectible_found`, `0x153958`: profile 0's record of
    /// `character`, rider 0's), with NewRace's event: a new career's none
    /// without a profile.
    /// The HUD's collectibles count (`hud_draw_collectibles`): the event's
    /// found (`mission_event_found` `0x153590`, profile 0's record of the
    /// view's rider's character) and in all (`event_collectible_total`
    /// `0x1533C0`, the byte at `0x43F670` + event).
    pub fn collectibles_count(&self, character: usize, event: i32) -> (i32, i32) {
        let e = usize::try_from(event).unwrap_or(usize::MAX);
        let found = self.card.profile.as_ref().map_or(0, |p| p.collectible_count(character.min(9), e));
        let total = self.rewards.as_ref().and_then(|t| t.collectible_totals.get(e).copied()).unwrap_or(0);
        (found, total)
    }

    pub fn collected(&self, character: usize, event: i32) -> ssx3_script::world::Collected {
        let masks = self.card.profile.as_ref().map(|p| p.collectible_masks(character.min(9))).unwrap_or_default();
        ssx3_script::world::Collected { event, masks }
    }

    /// A collectable taken by the player's rider (native 39,
    /// `group_collect` `0x30B6C8`): `group_member_found` marks bit `bit` of
    /// event record `record` in profile 0's record of `character`
    /// (`mission_collectible_set`, rider 0's), then `rider_collectible_found`
    /// (`0x10F338`) credits the rider: `trick_reward(3, amount)`'s
    /// `reward_pay_rider` (`0x159820`: `reward_pay_prize` of the money,
    /// `econ_collectible_value`) and `reward_collectible_found` with the
    /// race's current peak, after `trick_reward`'s `msg_earnings_pass`
    /// (`0x1E37A8`). (The trick object's messages are the caller's.)
    #[allow(clippy::too_many_arguments)]
    pub fn collectible_found(&mut self, name: &str, character: usize, record: i32, bit: u32, peak: usize, amount: u32, draw: &mut dyn FnMut() -> u32) {
        let c = character.min(9);
        let (Some(rewards), Some(slots)) = (self.rewards.clone(), self.slots.clone()) else { return };
        let mut session = std::mem::take(&mut self.session);
        if let Some(p) = self.profile(name) {
            if let Ok(r) = usize::try_from(record) {
                p.collect(c, r, bit);
            }
            let slot = |e: i32, t: u8| slots.slot(e, t);
            if amount != 0 {
                p.mail_earnings_pass(c, [rewards.earnings[0], rewards.earnings[1]], amount, draw);
                p.pay_prize(c, &rewards, &slot, amount, &mut session, draw);
            }
            p.collectible_found(c, &rewards, &slot, peak, &mut session, draw);
            info!("World Circuit: collectable {bit} of record {record} found; {} on peak {}, {amount} paid", p.peak_collectibles_found(c, &rewards, peak), peak + 1);
        }
        self.session = session;
    }

    /// `trick_reward`'s credit for the tricks' own kinds (0–2, World
    /// Circuit's free ride: a sequence, a script's points, a combo):
    /// `msg_earnings_pass`, then `reward_pay_rider` with the amount.
    pub fn trick_money(&mut self, name: &str, character: usize, amount: u32, draw: &mut dyn FnMut() -> u32) {
        let c = character.min(9);
        let (Some(rewards), Some(slots)) = (self.rewards.clone(), self.slots.clone()) else { return };
        let mut session = std::mem::take(&mut self.session);
        if let Some(p) = self.profile(name) {
            let slot = |e: i32, t: u8| slots.slot(e, t);
            p.mail_earnings_pass(c, [rewards.earnings[0], rewards.earnings[1]], amount, draw);
            p.pay_prize(c, &rewards, &slot, amount, &mut session, draw);
        }
        self.session = session;
    }

    /// What the rewards' list shows: the prize paid and its medal (the
    /// Reward interface's `+0x10`, `+0x14`) and the rewards' log.
    pub fn reward_log(&self, character: usize) -> ssx3_hud::reward_list::RewardLog {
        let (prize, medal) = self.last_reward.map_or((0, None), |(p, m)| (p, (m != 0xFF).then_some(m)));
        // The outfit item given (the log's `+0x04`, the last): its name and
        // whether a board's (`0x14D448`, the item's `+0x14` and flags).
        let outfit = self.session.log.iter().rev().find(|g| g.kind == 9).and_then(|g| {
            let t = self.rewards.as_ref()?;
            let id = g.value as u16 as i16;
            let ch = character.min(9) as u8;
            let (_, _, flags, _) = t.bolts.iter().find(|b| b.0 == ch && b.1 == id)?;
            Some((self.bolt_names.get(&(ch, id)).cloned().unwrap_or_default(), flags & 0x800 != 0))
        });
        ssx3_hud::reward_list::RewardLog { prize, medal, granted: self.session.log.iter().map(|g| (g.milestone, g.kind, g.value)).collect(), outfit }
    }

    /// `player_event_mark` (`0x145DD0`, from state 10's leave in World
    /// Circuit): `event`'s bit of the player's character's events started
    /// (`+0xACC`, `charsave_set_event_done`). The bits after it; none for
    /// an event past 31 or below 0.
    pub fn mark_event(&mut self, name: &str, character: usize, event: i32) -> Option<u32> {
        let event = u32::try_from(event).ok().filter(|&e| e < 32)?;
        let c = character.min(9);
        let p = self.profile(name)?;
        p.set_event_done(c, event, true);
        let done = p.events_done(c);
        Some(done)
    }

    /// The back end as a replay frame keeps it (`be_save` from
    /// `snapshot_save` `0x26D540`): of the fourteen interfaces only the
    /// Mission and Aggression save anything (the others' `+0x1C` do
    /// nothing), the Mission's being profile 0's record of rider 0's
    /// character, its collectibles and challenge words; the rivalries are
    /// the race's (`ssx3_race::race::Race`). The profile made as a new
    /// career's when there is none, as the collectibles make it.
    pub fn mission_save(&mut self, name: &str, character: usize) -> Option<Vec<u8>> {
        self.profile(name).map(|p| p.mission_record(character.min(9)))
    }

    /// A frame's back end put back (`be_load`).
    pub fn mission_load(&mut self, name: &str, character: usize, bytes: &[u8]) {
        if let Some(p) = self.profile(name) {
            p.set_mission_record(character.min(9), bytes);
        }
    }

    /// The big challenges' words of `character` (`+0x118`, 88: what the
    /// back end's mission interface reads for rider 0), the profile made
    /// as a new career's when there is none (`charsave_reset`'s words).
    pub fn big_challenge_words(&mut self, name: &str, character: usize) -> Vec<u32> {
        let c = character.min(9);
        self.profile(name).map_or_else(|| vec![0; 88], |p| (0..88).map(|k| p.big_challenge(c, k)).collect())
    }

    /// The words the missions changed written back.
    pub fn set_big_challenge_words(&mut self, name: &str, character: usize, words: &[u32]) {
        let c = character.min(9);
        if let Some(p) = self.profile(name) {
            for (k, &w) in words.iter().enumerate() {
                p.set_big_challenge(c, k, w);
            }
        }
    }

    /// `msg_aggression` (`0x1E2A50`) for each (character, points) the
    /// rivalries told (`aggression_tally`, `aggression_decay`), on the
    /// player's character's messages ([`ssx3_save::Profile::mail_aggression`]).
    pub fn aggression_messages(&mut self, name: &str, character: usize, told: &[(usize, i32)], draw: &mut dyn FnMut() -> u32) {
        if told.is_empty() {
            return;
        }
        if let Some(p) = self.profile(name) {
            for &(other, points) in told {
                p.mail_aggression(character.min(9), other, points, draw);
            }
        }
    }

    /// A big challenge completed (`0x10F2D8`): its money paid
    /// (`trick_reward(4, …)` → `msg_earnings_pass`, `reward_pay_rider`) and
    /// `reward_challenge_done` for the race's peak.
    pub fn challenge_completed(&mut self, name: &str, character: usize, peak: usize, amount: u32, draw: &mut dyn FnMut() -> u32) {
        let c = character.min(9);
        let (Some(rewards), Some(slots)) = (self.rewards.clone(), self.slots.clone()) else { return };
        let mut session = std::mem::take(&mut self.session);
        if let Some(p) = self.profile(name) {
            let slot = |e: i32, t: u8| slots.slot(e, t);
            if amount != 0 {
                p.mail_earnings_pass(c, [rewards.earnings[0], rewards.earnings[1]], amount, draw);
                p.pay_prize(c, &rewards, &slot, amount, &mut session, draw);
            }
            p.challenge_done(c, &rewards, &slot, peak, &mut session, draw);
            info!("World Circuit: a big challenge done on peak {}, {amount} paid", peak + 1);
        }
        self.session = session;
    }

    /// `score_best_medal` (`0x155968`) for rider 0 in World Circuit:
    /// `character`'s best medal (its result record's `+1`, 0 platinum to 3
    /// bronze) for the event and type (`result_slot`; the peak challenges'
    /// six slots whatever the event); 0xFF none, as for a new career.
    pub fn best_medal(&self, character: usize, event: i32, event_type: u8) -> u8 {
        match (self.card.profile.as_ref(), self.slots.as_ref()) {
            (Some(p), Some(slots)) => p.medal_at(character.min(9), slots.slot(event, event_type)),
            _ => 0xFF,
        }
    }

    /// `career_challenge_intro_set_shown` (`0x146320`, after the finish
    /// queues the rival challenge's intro): the character's flags' bit
    /// (`+0x278`) for the peak, 3 + the peak after a race, the peak after a
    /// trick event; nothing past peak 2. The flags after it; none without
    /// a profile to change.
    pub fn set_challenge_intro_shown(&mut self, name: &str, character: usize, peak: i32, race: bool) -> Option<u64> {
        let bit = u32::try_from(peak).ok().filter(|&p| p <= 2)? + if race { 3 } else { 0 };
        let c = character.min(9);
        let p = self.profile(name)?;
        p.set_flag(c, bit, true);
        let flags = p.flags(c);
        Some(flags)
    }

    /// The events `character` has started (`+0xACC`, a bit each; what
    /// `player_event_new`, `0x145D38`, reads): none without a profile (a new
    /// career's).
    pub fn events_done(&self, character: usize) -> u32 {
        self.card.profile.as_ref().map_or(0, |p| p.events_done(character.min(9)))
    }

    /// `character`'s radio mode as its record keeps it (`0x158770`) and its
    /// playlist (`+0xF78`); 0 and none without a profile.
    pub fn character_radio(&self, character: usize) -> (u32, u64) {
        self.card.profile.as_ref().map_or((0, 0), |p| (p.radio_mode(character.min(9)), p.playlist(character.min(9))))
    }

    /// The audio options' mode stored for `character` (`0x158868`).
    pub fn set_character_radio(&mut self, name: &str, character: usize, mode: u32) {
        let Some(p) = self.profile(name) else { return };
        p.set_radio_mode(character.min(9), mode);
    }

    /// The `unlocks` and `cheats` mods' grants (`crate::mods::unlocks`;
    /// `docs/mods.md`): the career's own profile back first (the grants
    /// kept out of the card taken away), then `written` applied, as a cheat
    /// code is, and `kept`, whose changes the card never gets
    /// ([`Career::own_profile`]); `key` names the set (0: none, nothing
    /// granted). A career is begun under `name` if there's none, as a cheat
    /// code begins one. What the career itself changes afterwards goes to
    /// the card as it would; a bit it sets that a kept grant had already
    /// set (nothing the career buys: it can't buy what it owns) isn't.
    pub fn set_grants(&mut self, key: u64, name: &str, written: impl FnOnce(&mut Career), kept: impl FnOnce(&mut Career)) {
        if let Some(own) = self.own_profile().map(std::borrow::Cow::into_owned) {
            self.card.profile = Some(own);
        }
        self.grants_gone();
        self.granted = key;
        if key == 0 || self.profile(name).is_none() {
            return;
        }
        written(self);
        let base = self.card.profile.clone();
        kept(self);
        if let (Some(b), Some(p)) = (base, &self.card.profile) {
            let flips: Vec<u8> = b.bank.iter().zip(&p.bank).map(|(x, y)| x ^ y).collect();
            self.grant_flips = flips.iter().any(|&f| f != 0).then_some(flips);
        }
    }

    /// The profile as the card gets it: the career's, without the grants
    /// kept out of it ([`Career::set_grants`]).
    pub fn own_profile(&self) -> Option<std::borrow::Cow<'_, ssx3_save::Profile>> {
        let p = self.card.profile.as_ref()?;
        Some(match &self.grant_flips {
            Some(flips) => {
                let mut own = p.clone();
                for (b, f) in own.bank.iter_mut().zip(flips) {
                    *b ^= f;
                }
                std::borrow::Cow::Owned(own)
            }
            None => std::borrow::Cow::Borrowed(p),
        })
    }

    /// The profile replaced (a load, a new game): none of the grants in it.
    fn grants_gone(&mut self) {
        self.granted = 0;
        self.grant_flips = None;
    }

    /// `Card::commit` of the career's own profile ([`Career::own_profile`]).
    fn commit(&mut self) {
        let own = match self.own_profile() {
            Some(std::borrow::Cow::Owned(own)) => Some(own),
            _ => None,
        };
        match own {
            Some(own) => {
                let view = self.card.profile.replace(own);
                self.card.commit();
                self.card.profile = view;
            }
            None => self.card.commit(),
        }
    }

    /// The `unlocks` mod's `group` for every character of profile 0, by
    /// the game's own grants (`ssx3_mods::unlocks`): the rewards file's
    /// extra characters (`reward_unlock_character`'s bit), every board or every
    /// other outfit item owned (`charsave_set_item_owned`), both passes
    /// (`econ_set_flag`), the challenges' locks cleared.
    pub fn unlock(&mut self, name: &str, group: ssx3_mods::unlocks::Group) {
        use ssx3_mods::unlocks::Group;
        let items = std::mem::take(&mut self.cheat_items);
        let extra = std::mem::take(&mut self.extra_ids);
        if let Some(p) = self.profile(name) {
            for c in 0..10 {
                match group {
                    Group::Riders => extra.iter().for_each(|&id| p.cheat_unlock_character(c, id)),
                    Group::Boards | Group::Outfits => {
                        for &(ch, id, _, boards) in &items {
                            if usize::from(ch) == c && boards == (group == Group::Boards) {
                                p.cheat_own_item(c, id);
                            }
                        }
                    }
                    Group::Peaks => {
                        p.econ_set_flag(c, 1, true);
                        p.econ_set_flag(c, 2, true);
                    }
                    Group::Events => Group::EVENT_BITS.iter().for_each(|&bit| p.set_flag(c, bit, false)),
                }
            }
        }
        self.cheat_items = items;
        self.extra_ids = extra;
    }

    /// A cheat code's grants (`fe_cheat_code`) to every character of the
    /// profile; `songs` the radio's count (`reward_song_count`). False with
    /// no profile.
    pub fn apply_cheat(&mut self, name: &str, cheat: ssx3_hud::options::Cheat, songs: usize) -> bool {
        let tables = self.rewards.clone();
        let items = std::mem::take(&mut self.cheat_items);
        let given = self.apply_cheat_with(name, cheat, songs, tables.as_ref(), &items);
        self.cheat_items = items;
        given
    }

    fn apply_cheat_with(&mut self, name: &str, cheat: ssx3_hud::options::Cheat, songs: usize, tables: Option<&ssx3_save::RewardTables>, items: &[(u8, i16, i8, bool)]) -> bool {
        use ssx3_hud::options::Cheat;
        let Some(p) = self.profile(name) else { return false };
        let all = if songs >= 64 { u64::MAX } else { (1u64 << songs) - 1 };
        for c in 0..10 {
            match cheat {
                Cheat::Character(id) => p.cheat_unlock_character(c, id),
                Cheat::Songs => p.set_songs(c, p.songs_owned(c) | all, all),
                Cheat::Rewards(kind) => {
                    if let Some(t) = tables {
                        p.cheat_grant_all(c, t, kind);
                    }
                }
                // `econ_set_flag(…, 0, c, 1, 1)`, and with `both` (…, 2, 1).
                Cheat::Passes { both } => {
                    p.econ_set_flag(c, 1, true);
                    if both {
                        p.econ_set_flag(c, 2, true);
                    }
                }
                // Every item of the character on peak byte 1, or 1–3 under
                // the boards' folder, owned (`charsave_set_item_owned`). The
                // game does it in all three banks; the port keeps profile
                // 0's (player 2 and the AI riders wear a new career's).
                Cheat::Outfits | Cheat::OutfitsAllowed => {
                    let allowed = matches!(cheat, Cheat::OutfitsAllowed);
                    for &(ch, id, peak, boards) in items {
                        let given = if allowed { (1..=3).contains(&peak) && boards } else { peak == 1 };
                        if usize::from(ch) == c && given {
                            p.cheat_own_item(c, id);
                        }
                    }
                }
            }
        }
        true
    }

    /// A gallery's purchase (`reward_grant_kind(…, 1)`) for `character`.
    pub fn grant_reward(&mut self, name: &str, character: usize, kind: u32, index: usize) {
        let tables = self.rewards.clone();
        let (Some(p), Some(t)) = (self.profile(name), tables.as_ref()) else { return };
        p.grant_reward(character.min(9), t, kind, index);
    }

    /// The uber tricks' records (`bagt_commit`) of `character`.
    pub fn set_tricks(&mut self, name: &str, character: usize, records: &[u8; 0x5A]) {
        let Some(p) = self.profile(name) else { return };
        p.set_trick_assignments(character.min(9), records);
    }

    /// The radio's back (`fe_radio_event`): the songs owned and the
    /// playlist stored for `character` (`0x158890`, `0x1588B8`).
    pub fn set_songs(&mut self, name: &str, character: usize, owned: u64, playlist: u64) {
        let Some(p) = self.profile(name) else { return };
        p.set_songs(character.min(9), owned, playlist);
    }

    /// `character`'s messages and the message center's flags (its record's
    /// `+0xE38`–`+0xF27`, `ssx3_save::messages`); none without a profile.
    pub fn mailbox(&self, character: usize) -> ssx3_hud::mail::Mailbox {
        self.card.profile.as_ref().map(|p| p.mailbox(character.min(9))).unwrap_or_default()
    }

    /// The message center's changes (read, deleted, a folder opened) kept
    /// in `character`'s record.
    pub fn set_mailbox(&mut self, name: &str, character: usize, m: &ssx3_hud::mail::Mailbox) {
        let Some(p) = self.profile(name) else { return };
        p.set_mailbox(character.min(9), m);
    }

    /// A slot's name (`newplayer_name`, `0x147170`): player 1's as the
    /// nickname set it, else a new game's.
    pub fn slot_name(&self, strings: &ssx3_hud::ui::Strings, player: usize) -> String {
        match (&self.slot_name, player) {
            (Some(n), 0) => n.clone(),
            _ => ssx3_hud::overlay::slot_name(strings, player),
        }
    }

    /// The memory card written (`--save`'s file): the save dialog's Yes
    /// on Quit to Main in World Circuit (`memcard_save_state_new`,
    /// `0x2110D0`). Without `--save` the career stays in memory only.
    pub fn write_card(&mut self) {
        self.commit();
        if let Some(path) = &self.path {
            match save_card(&self.card, path) {
                Ok(()) => info!("the memory card {}: the profile saved", path.display()),
                Err(e) => warn!("the memory card {}: {e}", path.display()),
            }
        }
    }

    /// What the memory card screens see (the device's answers): each
    /// profile file's name, and the options' file as `kT_OVGameOptions`
    /// (its title's word, `mc_set_title`).
    pub fn card_view(&self, strings: &ssx3_hud::ui::Strings) -> ssx3_hud::memcard::CardView {
        let title = strings.get(ssx3_formats::lui::name_hash("kT_OVGameOptions")).unwrap_or("Game Options").to_string();
        let replay = strings.get(ssx3_formats::lui::name_hash("kT_MEMFileNameReplay")).unwrap_or("Replay").to_string();
        ssx3_hud::memcard::CardView {
            profiles: std::array::from_fn(|i| self.card.files[i].as_ref().map(|p| p.name.clone())),
            settings: self.card.global.as_ref().map(|_| title),
            replays: std::array::from_fn(|i| self.card.replays[i].as_ref().map(|_| replay.clone())),
        }
    }

    /// The memory card screens' work, at once on the card (`--save`'s file
    /// written after it). A profile saved: the career in memory (a new one
    /// if none was made yet) named as the slot and written to its file,
    /// which it then belongs to (`mc_save_profile`, `0x241178`); loaded:
    /// the file the career in memory (`save_profile_load`), its name the
    /// slot's; deleted: the file gone. The options saved: the options
    /// word and the slots' controls into the global save
    /// (`save_settings_build`: the block from `0x535010`, the slot words);
    /// loaded: both back (`save_global_load`; the language and the sound
    /// are taken up as the race's set-up and the front end read them).
    pub fn card_job(&mut self, strings: &ssx3_hud::ui::Strings, job: &ssx3_hud::memcard::Job) {
        use ssx3_hud::memcard::{Bind, Job};
        match *job {
            Job::Save { bind: Bind::Profile, slot } => {
                let name = self.slot_name(strings, 0);
                if self.card.profile.is_none() {
                    let Some(tables) = &self.tables else { return };
                    self.card.profile = Some(ssx3_save::Profile::new_career(&name, tables));
                }
                if let Some(p) = &mut self.card.profile {
                    p.name = name;
                }
                self.card.slot = slot.min(ssx3_save::PROFILE_FILES - 1);
                self.bound = true;
            }
            Job::Load { bind: Bind::Profile, slot } => {
                self.load_profile(slot);
                return;
            }
            Job::Delete { bind: Bind::Profile, slot } => {
                if let Some(f) = self.card.files.get_mut(slot) {
                    *f = None;
                }
                let card = self.card.clone();
                if let Some(path) = &self.path
                    && let Err(e) = save_card(&card, path)
                {
                    warn!("the memory card {}: {e}", path.display());
                }
                return;
            }
            Job::Save { bind: Bind::Settings, .. } => self.card.global = Some(self.settings_global()),
            Job::Load { bind: Bind::Settings, .. } => {
                self.load_settings();
                return;
            }
            // A replay read (`replay_load_saved`'s buffer) for the game the
            // front end starts next.
            Job::Load { bind: Bind::Replay, slot } => {
                self.replay = self.card.replays.get(slot).and_then(|f| f.as_deref()).and_then(ssx3_save::replay::ReplayFile::from_card);
                if self.replay.is_none() {
                    warn!("the load replay: file {slot} isn't a replay");
                }
                return;
            }
            Job::Delete { bind: Bind::Replay, slot } => {
                if let Some(f) = self.card.replays.get_mut(slot) {
                    *f = None;
                }
                self.card.replay_dates[slot.min(ssx3_save::replay::REPLAY_FILES - 1)] = None;
            }
            _ => return,
        }
        self.write_card();
    }

    /// The global save as the options' save builds it
    /// (`save_settings_build`): the card's (a new one if it has none) with
    /// the records, the options block, word and screen position and the
    /// slots' controls of the career in memory.
    fn settings_global(&self) -> ssx3_save::Global {
        let mut g = self.card.global.clone().unwrap_or_else(|| ssx3_save::Global::new(self.slots.as_ref().unwrap_or(&ssx3_hud::records::Records::default())));
        if let Some(r) = &self.records {
            g.records.clone_from(r);
        }
        g.options.clone_from(&self.options_block);
        g.set_options_word(self.options);
        g.options[5] = self.screen_pos.1 as u8;
        g.options[6] = self.screen_pos.0 as u8;
        for (i, c) in self.controls.iter().enumerate() {
            g.slots[i] = (g.slots[i] & !0x1FF) | u32::from(c.vibration) | (u32::from(c.layout) << 1);
        }
        g
    }

    /// The `autosave` mod's file for the profile in memory: its own, or for
    /// a new career the card's first free file (none: the profile isn't
    /// written, so no file is written over).
    fn autosave_slot(&self) -> Option<usize> {
        if self.bound { Some(self.card.slot.min(ssx3_save::PROFILE_FILES - 1)) } else { self.card.files.iter().position(Option::is_none) }
    }

    /// For the `autosave` mod (`crate::mods::autosave`): the card the career
    /// in memory would write (its profile and its settings, as the save
    /// screens build them) and the card as last read or written, each as a
    /// fingerprint.
    pub fn autosave_prints(&self) -> (u64, u64) {
        use std::hash::{Hash, Hasher};
        let print = |p: Option<&ssx3_save::Profile>, g: Option<&ssx3_save::Global>| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            p.map(ssx3_save::Profile::to_card).hash(&mut h);
            g.map(ssx3_save::Global::to_card).hash(&mut h);
            h.finish()
        };
        let slot = self.autosave_slot();
        let on_card = slot.and_then(|s| self.card.files[s].as_ref());
        let own = self.own_profile();
        let profile = if slot.is_some() { own.as_deref() } else { on_card };
        (print(profile, Some(&self.settings_global())), print(on_card, self.card.global.as_ref()))
    }

    /// The `autosave` mod's write: the profile in memory into its file (a
    /// new career into the first free one) and the settings into the global
    /// save, then the card file written. `Ok(None)`: there's no card file
    /// (no `--save`).
    pub fn autosave_write(&mut self) -> std::io::Result<Option<&std::path::Path>> {
        if self.path.is_none() {
            return Ok(None);
        }
        if self.card.profile.is_some()
            && let Some(slot) = self.autosave_slot()
        {
            self.card.slot = slot;
            self.bound = true;
            self.commit();
        }
        self.card.global = Some(self.settings_global());
        let path = self.path.as_deref().expect("checked above");
        save_card(&self.card, path).map(|()| Some(path))
    }

    /// A new game (`newplayer_slot_reset`, `0x149A88`): slot 0's name back
    /// to a new game's and its career made new.
    pub fn new_game(&mut self) {
        self.slot_name = None;
        self.card.profile = None;
        self.grants_gone();
        self.bound = false;
        self.cheat_character = 0;
    }

    /// The global save's records (`save_global_load`) into `records`.
    pub fn load_records(&self, records: &mut ssx3_hud::records::Records) {
        if let Some(r) = &self.records {
            records.load_bytes(r);
        }
    }
}

/// Keeps the rivalries and the records in the career in memory as they
/// change; the card is written only when the front end's save screens
/// save (`Career::card_job`) or World Circuit's save question says Yes
/// (`Career::write_card`), as the game saves only from its memory card
/// screens.
fn persist(ride: Option<Res<crate::ride::Ride>>, hud: Option<Res<crate::ui::hud::GameHud>>, trace: Option<Res<crate::trace_view::TraceView>>, mut career: ResMut<Career>) {
    let (Some(ride), Some(hud)) = (ride, hud) else { return };
    if trace.is_some() {
        return;
    }
    // In a race of the `online` mod the race's rivalries are a new
    // career's: the career's own are kept apart (`Ride::career_rivalries`,
    // unchanged until they are first asked for).
    let rivalries = if ride.online {
        match &ride.career_rivalries {
            Some(r) => r.banks[0],
            None => career.rivalries().unwrap_or(ride.race.relations.banks[0]),
        }
    } else {
        ride.race.relations.banks[0]
    };
    let records = hud.records().to_bytes();
    if career.card.profile.as_ref().is_some_and(|p| p.rivalries() == rivalries) && career.records.as_ref().is_some_and(|r| *r == records) {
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
    career.records = Some(records);
}

/// The event done once the results are ranked, and Multiplayer's two
/// runs. (The player's run statistics as it crosses the line,
/// `score_submit`'s, are taken in the finish's step: `crate::ui::hud::tick`.)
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
    // Two players: both runs, places and times once the results are taken
    // (each player's statistics as its own finish left them).
    let players = race.racers.iter().take_while(|r| matches!(r.control, ssx3_race::race::Control::Player)).count();
    // A trick event's (handler 9): its places and results (`0x536130`,
    // `0x536040`) once the event is done.
    let trick = ride.trick.as_ref().map(|t| &t.event).filter(|e| e.multiplayer.is_some() && e.done);
    if players == 2
        && let Some(e) = trick
    {
        let results = [0, 1].map(|k| (race.racers[k].tricks.run_stats(), e.places[k], 0.0, e.results[k]));
        if career.mp_results != Some(results) {
            career.mp_results = Some(results);
        }
    } else if players == 2
        && let Some(taken) = &race.taken
    {
        let of = |k: usize| {
            let place = taken.iter().position(|e| e.0 == k).unwrap_or(k);
            (race.racers[k].tricks.run_stats(), place, taken.get(place).map_or(0.0, |e| e.1), 0)
        };
        let results = [of(0), of(1)];
        if career.mp_results != Some(results) {
            career.mp_results = Some(results);
        }
    } else if done && career.mp_results.is_some() && players != 2 {
        career.mp_results = None;
    }
}

/// [`Career::cheat_items`] from the outfit data: each item's character, id,
/// peak byte and whether `bolt_item_under` (`0x14D908`: up the parent ids
/// within the character, stopping at −1 or an id not found) meets the
/// boards' folder (gp−0x1F10, read: 3).
/// The options block at boot: bss (zero), then `options_defaults_audio`
/// (`0x14F458`) sets byte 4's two low bits to 1 (the word and the screen
/// position are kept apart, [`Career::options_block`]).
fn boot_options_block() -> Vec<u8> {
    let mut b = vec![0; ssx3_save::OPTIONS];
    b[4] = 1;
    b
}

fn cheat_items(b: &ssx3_formats::rider::bolt::Bolt) -> Vec<(u8, i16, i8, bool)> {
    const BOARDS: i16 = 3;
    b.items
        .iter()
        .map(|i| {
            let mut at = Some(i);
            let mut under = false;
            // A chain is at most as long as the items.
            for _ in 0..=b.items.len() {
                let Some(it) = at else { break };
                if it.parent == BOARDS {
                    under = true;
                    break;
                }
                if it.parent == -1 {
                    break;
                }
                at = b.item(it.character, it.parent);
            }
            (i.character, i.id, i.peak, under)
        })
        .collect()
}

/// The memory card's file for a run: `--save`'s (`named`), else the
/// player's card (`usual`); none with `--no-save` (`none`) or in a
/// reproducible run (`--trace`, `--screenshot`, `--frames`) without
/// `--save`, as the settings file's rule (`settings::Choice::of`).
pub fn card_path(named: Option<std::path::PathBuf>, none: bool, reproducible: bool, usual: Option<std::path::PathBuf>) -> Result<Option<std::path::PathBuf>, String> {
    match (named, none) {
        (Some(_), true) => Err("--save and --no-save together".into()),
        (Some(p), false) => Ok(Some(p)),
        (None, true) => Ok(None),
        (None, false) if reproducible => Ok(None),
        (None, false) => Ok(usual),
    }
}

/// The player's memory card: [`CARD_NAME`] in the config folder, beside
/// the settings file (`%APPDATA%\ssx3-port`, `~/.config/ssx3-port`,
/// `~/Library/Application Support/ssx3-port`).
pub fn default_card_path() -> Option<std::path::PathBuf> {
    crate::settings::default_path().and_then(|p| Some(p.parent()?.join(CARD_NAME)))
}

/// The player's card's file name.
pub const CARD_NAME: &str = "memcard.ssx3card";

static RUN_CARD: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();

/// The run's card file, kept for the overlay's Game tab.
pub fn set_run_card(path: Option<std::path::PathBuf>) {
    let _ = RUN_CARD.set(path.map(|p| std::path::absolute(&p).unwrap_or(p)));
}

/// The run's card file (`None`: no card).
pub fn run_card() -> Option<&'static std::path::Path> {
    RUN_CARD.get().and_then(|p| p.as_deref())
}

/// The card in `path` (an empty card when there's none yet); one that can't
/// be read is read from its backup, else an empty card.
fn load_card(path: &std::path::Path) -> ssx3_save::Card {
    ssx3_save::Card::load(path).unwrap_or_else(|e| {
        let bak = ssx3_save::Card::backup_path(path);
        match ssx3_save::Card::load(&bak) {
            Ok(card) if bak.is_file() => {
                warn!("the memory card {}: {e}; read its backup {}", path.display(), bak.display());
                card
            }
            _ => {
                warn!("the memory card {}: {e}", path.display());
                ssx3_save::Card::default()
            }
        }
    })
}

/// The card written to `path`, its folder made first (the player's card's
/// may not be there yet).
fn save_card(card: &ssx3_save::Card, path: &std::path::Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    card.save(path)
}

/// A career as the game makes it for `world` (its tables from the dump
/// six folders up), with no card: for tests.
#[cfg(test)]
pub(crate) fn test_career(world: &str) -> Career {
    use bevy::prelude::FromWorld;
    let mut w = World::new();
    w.insert_resource(test_args(world));
    Career::from_world(&mut w)
}

/// The game's arguments with nothing given but `world`: for tests.
#[cfg(test)]
pub(crate) fn test_args(world: &str) -> crate::Args {
    crate::Args { world: world.into(), tracks: None, at: None, look: None, screenshot: None, plain: false, off: 0, far: None, follow: None, no_models: false, rider: None, clip: None, bones: false, mirror: false, ride: None, auto: false, ride_log: None, no_pad: false, background_input: false, background: false, anim: None, frames: 60, trace: None, trace_at: None, trace_free: false, sizes: Vec::new(), mods: crate::mods::ModSet::default(), mod_options: ssx3_mods::Options::default(), list_mods: false, save: None, watch: None, rules: ssx3_rider::rules::Rules::default(), frontend: false, event: None, event_type: None, circuit: false, players: 1, rider2: None, overlay: None, overlay_keys: true, setup: None, edit: None, update_url: None, updates: false }
}

#[cfg(test)]
mod tests {
    use ssx3_formats::rider::bolt::{Bolt, Item};

    /// The card for a run: `--save`'s, else the player's; none with
    /// `--no-save`, and none for the tools' runs (`--trace`,
    /// `--screenshot`, `--frames`) unless `--save` names one.
    #[test]
    fn the_runs_card() {
        use super::card_path;
        use std::path::PathBuf;
        let (named, usual) = (PathBuf::from("mine.ssx3card"), Some(PathBuf::from("cfg/memcard.ssx3card")));
        assert_eq!(card_path(None, false, false, usual.clone()), Ok(usual.clone()));
        assert_eq!(card_path(Some(named.clone()), false, false, usual.clone()), Ok(Some(named.clone())));
        assert_eq!(card_path(Some(named.clone()), false, true, usual.clone()), Ok(Some(named.clone())));
        assert_eq!(card_path(None, true, false, usual.clone()), Ok(None));
        assert_eq!(card_path(None, false, true, usual.clone()), Ok(None));
        assert!(card_path(Some(named), true, false, usual).is_err());
        // No usual place (no config folder): no card.
        assert_eq!(card_path(None, false, false, None), Ok(None));
        // The player's card sits beside the settings file.
        if let (Some(card), Some(settings)) = (super::default_card_path(), crate::settings::default_path()) {
            assert_eq!(card.parent(), settings.parent());
            assert_eq!(card.file_name().unwrap(), super::CARD_NAME);
        }
    }

    /// A card file written into a folder not there yet (the player's first
    /// save), its backup kept from the second write, and a card that
    /// can't be read read from the backup.
    #[test]
    fn card_written_kept_and_restored() {
        let dir = std::env::temp_dir().join(format!("ssx3-game-card-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("cfg").join(super::CARD_NAME);
        let mut card = ssx3_save::Card::default();
        card.files[2] = Some(ssx3_save::Profile { name: "A".into(), slot_byte: 0, bank: vec![0; ssx3_save::BANK] });
        super::save_card(&card, &path).unwrap();
        assert!(!ssx3_save::Card::backup_path(&path).exists());
        super::save_card(&ssx3_save::Card::default(), &path).unwrap();
        assert_eq!(std::fs::read(ssx3_save::Card::backup_path(&path)).unwrap(), card.to_bytes());
        std::fs::write(&path, b"damaged").unwrap();
        assert_eq!(super::load_card(&path).files[2].as_ref().map(|p| p.name.as_str()), Some("A"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A career with no tables (nothing on disc) and a blank profile.
    fn blank_career() -> super::Career {
        let mut career = super::test_career("no/such/a/b/c/d/e.ssb");
        career.card.profile = Some(ssx3_save::Profile { name: "A".into(), slot_byte: 0, bank: vec![0; ssx3_save::BANK] });
        career
    }

    /// The `unlocks` and `cheats` mods' grants kept out of the card: the
    /// career shows them, the card gets the career's own (its changes since
    /// kept), and taking them away leaves the career's own.
    #[test]
    fn grants_kept_out_of_the_card() {
        let mut c = blank_career();
        let bank = |c: &super::Career| c.card.profile.as_ref().unwrap().bank.clone();
        // Written: byte 0 bit 0. Kept out: byte 1 bit 0 and byte 2 bit 1.
        c.set_grants(7, "A", |c| c.card.profile.as_mut().unwrap().bank[0] |= 1, |c| {
            let b = &mut c.card.profile.as_mut().unwrap().bank;
            b[1] |= 1;
            b[2] |= 2;
        });
        assert_eq!((c.granted, &bank(&c)[..3]), (7, &[1, 1, 2][..]));
        assert_eq!(&c.own_profile().unwrap().bank[..3], &[1, 0, 0]);
        // The career's own changes: a word in a granted byte and another.
        c.card.profile.as_mut().unwrap().bank[2] |= 0x10;
        c.card.profile.as_mut().unwrap().bank[3] = 9;
        assert_eq!(&c.own_profile().unwrap().bank[..4], &[1, 0, 0x10, 9]);
        c.commit();
        assert_eq!(&c.card.files[0].as_ref().unwrap().bank[..4], &[1, 0, 0x10, 9]);
        assert_eq!(&bank(&c)[..4], &[1, 1, 0x12, 9]);
        // Off: the career's own back.
        c.set_grants(0, "A", |_| {}, |_| {});
        assert_eq!((c.granted, &bank(&c)[..4]), (0, &[1, 0, 0x10, 9][..]));
        assert!(matches!(c.own_profile(), Some(std::borrow::Cow::Borrowed(_))));
        // A profile replaced drops them.
        c.set_grants(5, "A", |_| {}, |c| c.card.profile.as_mut().unwrap().bank[4] = 1);
        c.new_game();
        assert_eq!(c.granted, 0);
        assert!(c.own_profile().is_none());
    }

    #[test]
    fn cheat_items_walk_up_to_the_boards_folder() {
        let item = |id, parent, peak| Item { character: 0, id, parent, peak, ..Item::default() };
        let b = Bolt { items: vec![item(3, -1, 0), item(10, 3, 1), item(11, 10, 2), item(12, -1, 1), item(13, 99, 3)], ..Bolt::default() };
        let under: Vec<_> = super::cheat_items(&b).iter().map(|i| i.3).collect();
        assert_eq!(under, [false, true, true, false, false]);
    }
}
