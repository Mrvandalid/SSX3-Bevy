//! The front end's path from the title to a Quick Play race
//! (`docs/code/frontend.md`): the FEModule's states on the UI engine's
//! stack, drawn from `FE.LUI` with the screen code of [`crate::ui`]; the
//! flow between them (`FEUICustom`: `fe_flow_next` `0x1A0868`,
//! `fe_flow_back` `0x1A16F8`); and the race setup they fill in (the back
//! end's NewRace and NewPlayer, as far as this path writes them).
//!
//! Ported: the background (`snowanim`) and the transition (`transition`,
//! `whitefade`) residents; the title (`06title`), the main menu
//! (`07main_men`), the character select (`08sel_char`), the character
//! setup (`09set_char`), the event select (`Map`, [`crate::eventselect`])
//! and the rules (`11my_rules`); the menu memory. World Circuit's lodge
//! (`28lodge`, where the front end resumes after the lodge overlay's Yes):
//! the outfit shop's two flavours ([`crate::charequip`]), buying attributes
//! ([`crate::lodge`]), the rider details (`155rider_details_conquer`, and
//! the character setup's `154rider_details`), the buy popup and the confirm
//! questions as children over their states. What the states would open
//! that isn't ported (the options, the rider details' rooms, online,
//! movies) comes back as [`Request::Unported`] and nothing is pushed
//! (`docs/deviations.md`, *The front end*).

use crate::audio_options::{AudioOptions, AudioOut};
use crate::charequip;
use crate::eventselect::{self, Map};
use crate::keyboard::{self, Keyboard};
use crate::lodge::{self, BuyAttrib, BuyDesc};
use crate::memcard;
use crate::radio::{self, Radio, RadioOut};
use crate::rooms;
use crate::fe_async::AsyncTextures;
use crate::ui::{self, Ctx, Data, Owner, Screen, StateEvent, flag};
use ssx3_formats::lui::name_hash;

/// The menu order of the character select (`0x440B68`): the characters'
/// numbers (0 Moby, 1 Kaori, 2 Allegra, 3 Mac, 4 Zoe, 5 Griff, 6 Elise,
/// 7 Nate, 8 Psymon, 9 Viggo), Zoe first.
pub const MENU_ORDER: [u8; 10] = [4, 0, 8, 5, 9, 6, 7, 3, 2, 1];

/// The title's wait before its menu comes on, once per boot (gp−0x1930,
/// 300 in the image; `fe_title_transition_in` counts it down).
const TITLE_WAIT: u32 = 300;
/// The title's attract loop: ticks without a button before the intro
/// movie (`fe_title_update`, `0x1948E0`: 0x709).
const ATTRACT_TICKS: i32 = 0x709;
/// A stat shown ×0.2 (gp−0x5A1C) and the overall × 1/35 (gp−0x5A18).
const STAT_SCALE: f32 = 0.2;
const OVERALL_SCALE: f32 = 0.028_571_429;
/// A new career's seven stats per character (`0x5302D8`'s records, from
/// `0x440B00` + 5: all 5; `docs/code/backend.md`).
const NEW_STAT: i32 = 5;
/// The stats' bars' maximum (`0x181C40`: 0x37).
const STAT_MAX: i32 = 55;

/// The state ids (`+0x0C`) this module has.
pub mod id {
    pub const TITLE: u32 = 0;
    pub const MAIN_MENU: u32 = 2;
    pub const BONUS: u32 = 5;
    pub const CHAR_SELECT: u32 = 9;
    pub const CHAR_SETUP: u32 = 12;
    pub const CHAR_EQUIP: u32 = 14;
    pub const RIDER_DETAIL: u32 = 13;
    pub const LODGE: u32 = 39;
    pub const LODGE_RIDER: u32 = 40;
    pub const BUY_ATTRIB: u32 = 41;
    /// The rider details' rooms (`crate::rooms`).
    pub const BIO: u32 = 15;
    pub const CHEAT_CHAR: u32 = 10;
    pub const AUDIO: u32 = 16;
    pub const RADIO: u32 = 17;
    pub const UBER_TRICKS: u32 = 18;
    pub const CAREER_STATS: u32 = 0x2A;
    /// The options' screens (`crate::optscreens`).
    pub const OPT_GAME: u32 = 28;
    pub const OPT_SOUND: u32 = 29;
    pub const OPT_HUD: u32 = 30;
    pub const OPT_CONTROL: u32 = 31;
    /// The memory card screens (`crate::memcard`) and the credits.
    pub const SAVE_LOAD: u32 = 32;
    pub const DEVICE_SELECT: u32 = 33;
    pub const PROFILE_LOAD: u32 = 35;
    pub const CREDITS: u32 = 36;
    /// The video calibration's (`cFEPopupVideoCalibration`).
    pub const THX: u32 = 27;
    /// The reward viewer (`fe_preview_new`).
    pub const PREVIEW: u32 = 0x30;
    /// The movie player (`fe_movie_new`).
    pub const VIDEO: u32 = 6;
    /// `cFEPopupOptionReset`'s (its own id the hash of `111resetopts`).
    pub const RESET_OPTS: u32 = 0x104;
    pub const GALLERY: u32 = 0x2F;
    pub const OPTIONS: u32 = 24;
    /// The keyboard's (`cKeyboardPopup`'s own id is 0, which the title has
    /// here).
    pub const KEYBOARD: u32 = 0x103;
    pub const MOUNTAIN_ROOM: u32 = 43;
    pub const PEAK_ROOM: u32 = 44;
    pub const TROPHY_ROOM: u32 = 45;
    pub const REWARDS_ROOM: u32 = 46;
    /// The buy popup's (`cUIStateBuyPopup`).
    pub const BUY_POPUP: u32 = 7;
    /// The generic popup's (`cFEPopupConfirm`; its own id is 0, which the
    /// title has here).
    pub const POPUP: u32 = 0x102;
    pub const EVENT_SELECT: u32 = 19;
    pub const RULES: u32 = 20;
    /// The bragging rights in PAL 2.00 (`fe_brag_new` `0x192D60` there
    /// sets 21, PAL 1.00 and NTSC-U 20; `docs/releases.md`): the flow
    /// treats 21 as 20, but for its menu memory, pads and `+0x44`.
    pub const BRAG_V2: u32 = 21;
    /// The residents (their ids aren't the flow's).
    pub const BACKGROUND: u32 = 0x100;
    pub const TRANSITION: u32 = 0x101;
}

/// The race setup the front end fills in (NewRace, `0x5355C8`; NewPlayer's
/// slots, `0x5349E0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    /// `+0x49`: 0 World Circuit, 1 Quick Play, 2 Multiplayer.
    pub mode: u8,
    /// Each player's character (the slot's `+0x11`; `chardb_load`'s
    /// default 4, Zoe).
    pub characters: [u8; 2],
    /// Each player's pad (the slot's `+0x0C`, `newplayer_set_pad`
    /// `0x1472C8`): the pad the player's character select was chosen with
    /// (`fe_charselect_event`), which the bragging rights read
    /// (`0x147318`).
    pub pads: [u8; 2],
    /// Each player's cheat character (the slot's byte `+0x12`, set by
    /// `0x1474A8` from the cheat character select and the character
    /// select's moves, read by `0x147410` and the race's `rider_override`):
    /// 0 none, else the extra character 10–29 drawn for the character.
    pub overrides: [u8; 2],
    /// Online (`fe_set_online`, gp−0x1680).
    pub online: bool,
    /// gp−0x171C: Multiplayer's circuit.
    pub circuit: bool,
    /// `+0x4A` (`0x535612`): the event's type (0 race, 1 slope style, 2 half
    /// pipe, 3 big air, 4 rival time, 5 rival points), which picks the
    /// rules offered.
    pub event_type: u8,
    /// The rules chosen (the 32 bytes at `0x5302B8`).
    pub rules: Rules,
    /// `+0x40` (`0x535608`): the event (`eventselect::EVENTS`: 0–16 the
    /// courses, 17–21 the stations), written by the event select.
    pub event: u8,
    /// `+0x48` (`0x535610`): the kind (0 race, 1 slope style, 2 big air, 3
    /// half pipe, 4 free ride, 5 time challenge, 6 points challenge).
    pub kind: u8,
}

impl Default for Setup {
    fn default() -> Setup {
        Setup { mode: 0, characters: [4, 4], pads: [0, 1], overrides: [0; 2], online: false, circuit: false, event_type: 0, rules: Rules::default(), event: 0, kind: 0 }
    }
}

impl Setup {
    /// The event's code (its record's `+0x34`, `ARA1`): the name of its
    /// section (`ssx3_formats::world::sections`) and of its location in the
    /// stream index (`bam.sdb`), which is how the race finds its course.
    pub fn course(&self) -> &'static str {
        eventselect::EVENTS.get(usize::from(self.event)).map_or("", |e| e.1)
    }

    /// The event's name (its record's `+0x04`).
    pub fn event_name(&self) -> &'static str {
        eventselect::event_name(self.event)
    }

    /// The event's peak (its record's `+0x54`, 0–2).
    pub fn peak(&self) -> u8 {
        eventselect::EVENTS.get(usize::from(self.event)).map_or(0, |e| e.2)
    }

    /// The map's choice written into NewRace in its mode 1 (`map_event`,
    /// `0x2018F0`, over the race: the standings' Next Event): the event
    /// (`0x535608`), its kind and type; the 32 bytes of rules at
    /// `0x5302B8` cleared when the kind changed.
    pub fn choose(&mut self, c: eventselect::Chosen) {
        if c.kind != self.kind {
            self.rules = Rules::default();
        }
        self.event = c.event;
        self.kind = c.kind;
        self.event_type = c.event_type;
    }
}

/// The rules of the 32 bytes at `0x5302B8` (cleared by the main menu's
/// setup, the rules' setup and their back) that the rules screen sets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rules {
    /// `0x5302B8`: bit 3 Start Event Full Boost, bit 4 No Uber Tricks, bit
    /// 5 Leak Adrenaline (the bragging rights' record's bits).
    pub flags: u32,
    /// `0x5302D0`: bit 0 Unlimited Boost, 1 No Uber Rails, 2 Super AI, 3 No
    /// Boost, 4 KO Boost Only, 5 No Knockdowns, 6 Multipliers, 7 No Point
    /// Icons, 8 Power-ups, 9 No Checkpoints.
    pub race: u32,
    /// `0x5302D4`: Head Start, in seconds (negative for the AI's).
    pub head_start: i32,
    /// Player 1's word (`0x5302C4`, the second 12-byte record's `+0x00`),
    /// which only the bragging rights set: the bits of `flags`, and bit 0
    /// fast recovery, 1 base character, 2 half points.
    pub second: u32,
    /// Each player's record's `+0x04`: the points it starts with (the
    /// bragging rights' start in a hole).
    pub hole: [i32; 2],
    /// Each player's record's `+0x08`: the head start it was given (the
    /// bragging rights', in seconds).
    pub ahead: [i32; 2],
}

/// Where each rule (1–14) lives: in `flags` (true) or `race`, and its bit;
/// Head Start (2) is a word of its own.
fn rule_bit(rule: u8) -> Option<(bool, u32)> {
    Some(match rule {
        1 => (false, 2),
        3 => (true, 3),
        4 => (false, 0),
        5 => (false, 3),
        6 => (false, 4),
        7 => (true, 4),
        8 => (false, 1),
        9 => (false, 5),
        10 => (false, 6),
        11 => (false, 7),
        12 => (false, 8),
        13 => (false, 9),
        14 => (true, 5),
        _ => return None,
    })
}

impl Rules {
    /// `0x192278`: a rule's value (its bit, or Head Start's word; −1 for
    /// none).
    pub fn get(&self, rule: u8) -> i32 {
        if rule == 2 {
            return self.head_start;
        }
        match rule_bit(rule) {
            Some((true, b)) => ((self.flags >> b) & 1) as i32,
            Some((false, b)) => ((self.race >> b) & 1) as i32,
            None => -1,
        }
    }

    /// `fe_rules_set` (`0x1920C0`): a rule's bit to the value's bit 0, or
    /// Head Start's word to the value.
    pub fn set(&mut self, rule: u8, value: i32) {
        if rule == 2 {
            self.head_start = value;
            return;
        }
        let Some((flags, b)) = rule_bit(rule) else { return };
        let word = if flags { &mut self.flags } else { &mut self.race };
        *word = (*word & !(1 << b)) | (((value & 1) as u32) << b);
    }
}

/// What the front end asks of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// `cPreGameLoadScreen` (`0x232658`): the game starts with the setup.
    StartRace,
    /// The intro movie asked for (gp−0x1724 bit 4: the title's attract loop).
    Movie(u8),
    /// A state or mode the port hasn't: nothing is pushed.
    Unported(&'static str),
    /// The `online` mod's Online item chosen ([`Frontend::set_online`]):
    /// the port's Online tab opened over the menu.
    Online,
    /// The video player's setup (`0x1D2428`: the player made, then
    /// `fe_movie_play` `0x1D2630`: the music paused, the movie opened and
    /// started) with its file (`fe_movie_set_file(…, file, 0)`, no separate
    /// audio): a gallery's video or a bonus trailer, as the disc names it.
    Video(String),
    /// `fe_movie_finish` (`0x1D2680`): the music resumed; with the exit
    /// (`0x1D2478`) the player stopped and its picture taken down.
    VideoEnd,
    /// The outfit shop changed a character's record in the player's
    /// profile (`outfit_equip`, `outfit_commit`, `bolt_unlock`): its states
    /// (item id, flags) and its money to be written.
    Outfit { player: u8, character: u8, states: Vec<(i16, u16)>, money: i32 },
    /// Attributes bought (`econ_buy_stat`): the character's seven stats (by
    /// the Stats interface's indices) and its money to be written.
    Stats { player: u8, character: u8, stats: [i32; 7], money: i32 },
    /// A slot's name set (the nickname's keyboard: `0x147138` and the
    /// NewPlayer interface's commit).
    Name { player: u8, name: String },
    /// The audio options' radio mode for the slot's character, stored
    /// (`0x158868`) and given the sound object (`music_set_radio_mode`).
    RadioMode { player: u8, mode: u32 },
    /// The radio left: the character's songs owned and playlist stored
    /// (`0x158890`, `0x1588B8`), the playlist given the sound object
    /// (`music_set_custom_playlist`), and its money after buying.
    Songs { player: u8, character: u8, owned: u64, playlist: u64, money: i32 },
    /// A reward bought in a gallery (`reward_grant_kind(…, 1)`): its kind
    /// and index, and the money after it.
    Reward { player: u8, character: u8, kind: u32, index: usize, money: i32 },
    /// An owned reward viewed (`fe_gallery_view`: the preview or the movie
    /// player, not ported).
    ViewReward { kind: u32, index: usize },
    /// The uber tricks' records changed (`bagt_commit`, and `econ_spend`'s
    /// money after buying): the character's 15 records at `+0xBE6`.
    Tricks { player: u8, character: u8, records: [u8; 0x5A], money: i32 },
    /// The options word changed by an options screen (`0x535010`); its
    /// sound settings to be given the sound object.
    Options(u32),
    /// A new language (bits 22–24): the strings loaded again in it.
    Language(u32),
    /// The slots' controller settings changed (NewPlayer, committed).
    Controls([crate::optscreens::Controls; 2]),
    /// A cheat code accepted (`fe_cheat_code`): what it gives profile 0's
    /// characters.
    CheatCode(crate::options::Cheat),
    /// The radio's preview of a song (`music_preview`, `0x2B46A0`), played
    /// on the front end's music.
    SongPreview(usize),
    /// A music event (`music_event`, the sound object's listener `+0x1C`):
    /// the radio's Back after buying sends 10.
    MusicEvent(i32),
    /// A slot's cheat character chosen (the cheat character select:
    /// `0x1474A8` and NewPlayer's commit; 0 the character's own).
    Cheat { player: u8, id: u32 },
    /// The memory card screens' work on the card (`crate::memcard`): a
    /// profile or the options saved, loaded or deleted; the caller then
    /// gives the card again ([`Frontend::set_card`]) and, after a load, the
    /// options and the career.
    Card(memcard::Job),
    /// The screen position moved (the graphics manager's `+0x64(x, y)`, at
    /// once) and, when `kept`, stored in the options block's bytes 6 and 5
    /// (the game options' news, `0x189648`) and the game's changed flag
    /// set.
    ScreenPosition { x: i8, y: i8, kept: bool },
    /// A new game (the save and load screen's `4new game`, Yes):
    /// `newplayer_slot_reset` (`0x149A88`: the slot's name `kT_MEMPlayerName`
    /// with its number, its character saves reset) and the BAGT reloaded
    /// from the bank (`0x14FCB0`).
    NewGame { player: u8 },
}

#[derive(Debug, Clone)]
enum Kind {
    /// `cFEStateBackground` (vtable `0x46B898`): `snowanim`.
    Background,
    /// `cFEStateTransition` (vtable `0x46B7C8`): `transition` (`+0x48`) and
    /// `whitefade` (`+0x4C`), screens 0 and 1.
    Transition,
    /// `cFEStateTitle` (vtable `0x46B6F8`): `+0x48` the attract counter.
    Title { ticks: i32 },
    /// `cFEStateBonusMaterial` (vtable `0x46B558`, id 5): `146Bonusmat`'s
    /// three trailers.
    Bonus,
    /// `cFEStateMainMenu` (vtable `0x46B628`): `+0x48` an item chosen,
    /// `+0x54` Circle's presses, `+0x55` the pads present.
    MainMenu { chosen: bool, misc: u8, pads: u8 },
    /// `cFEStateCharSelect` (vtable `0x46CC40`): `+0x44` the player.
    CharSelect { player: u8 },
    /// `cFEStateCharSetup` (vtable `0x46CAA0`): `+0x44` the player.
    CharSetup { player: u8 },
    /// `cFEStateCharEquip` (vtable `0x46A188`), either flavour.
    CharEquip(Box<charequip::Equip>),
    /// `cFEStateLodge` (vtable `0x4736E8`, id 39): `+0x4C` a question
    /// answered No (the choice goes on), `+0x50` the question asked (6
    /// quit, 0x10 save before riding, 0x11 save before quitting), `+0x54`
    /// it was answered Yes.
    Lodge { answered: bool, asking: u32, yes: bool },
    /// `cFEStateBuyAttrib` (vtable `0x473548`, id 41).
    BuyAttrib(Box<BuyAttrib>),
    /// The rider details: the character setup's (`cFEStateRiderDetail`,
    /// id 13, vtable `0x46C9D0`) or the lodge's (`cFEStateLodgeRiderDetail`,
    /// id 40, vtable `0x473618`; `+0x48` the character owns an extra
    /// character).
    RiderDetail { player: u8, lodge: bool, cheats: bool },
    /// `cFEStateRewardsRoom` (id 46, vtable `0x469228`; `+0x44` the player,
    /// `+0x48` its character).
    RewardsRoom { player: u8 },
    /// `cFEStateMountainRoom` (id 43), `cFEStatePeakRoom` (44),
    /// `cFEStateTrophyRoom` (45).
    Mountain(Box<rooms::Mountain>),
    PeakRoom(Box<rooms::PeakRoom>),
    TrophyRoom(Box<rooms::TrophyRoom>),
    /// `cFEStateRiderBio` (id 15).
    Bio(Box<rooms::Bio>),
    /// `cFEStateAudioOptions` (id 16) in the front end: `+0x44` the player,
    /// `+0x74` editing allowed (the lodge's).
    Audio { opts: Box<AudioOptions>, player: u8, may_edit: bool },
    /// `cFEStateRequestLine` (id 17), the radio.
    Radio(Box<Radio>),
    /// `cFEStateOptions` (id 24, vtable `0x46C400`).
    Options(crate::options::Options),
    /// `cFEStateUberTrick` (id 18, vtable `0x46C900`).
    UberTricks(Box<crate::ubertricks::UberTricks>),
    /// `cFEStateVideoPlayer` (`fe_movie_new` `0x1D2338`, vtable
    /// `0x469568`, id 6; a child of the gallery or the bonus material).
    Video(Box<Video>),
    /// The reward viewer (`fe_preview_new`, id 0x30; a child of the
    /// gallery).
    /// `+0x15`: `fe_custom_pads` of the gallery's player.
    Preview(Box<crate::gallery::Preview>, u8),
    /// `cFEStateOptionsGame` (id 28, vtable `0x46C330`).
    OptGame,
    /// `cFEStateOptionsSound` (id 29, vtable `0x46C260`).
    OptSound,
    /// `cFEStateOptionsHUD` (id 30, vtable `0x46C190`).
    OptHud,
    /// `cFEStateOptionsController` (id 31, vtable `0x46C0C0`).
    OptControl(crate::optscreens::Control),
    /// `cFEPopupOptionReset` (a child; `+0x48` the answer): the options'
    /// screens' reset question, or with `save` the options menu's save
    /// question (its `reset text` set to `kT_FESaveOptionsQuesPS2` as it
    /// opens, `fe_options_child_news`'s 0x15).
    ResetOpts { yes: bool, save: bool },
    /// `cFEStateCareerStats` (id 0x2A, vtable `0x473478`).
    CareerStats(Box<crate::careerstats::CareerStats>),
    /// The reward galleries (`fe_gallery_new`, id 0x2F).
    Gallery(Box<crate::gallery::Gallery>),
    /// `cFEStateCheatCharSelect` (id 10; a child).
    CheatChar(Box<rooms::CheatChar>),
    /// `cKeyboardPopup` (its id 0; a child) and the slot it names.
    /// `+0x15` its pads (its constructor's last argument).
    Keyboard(Box<Keyboard>, u8, u8),
    /// `cUIStateBuyPopup` (vtable `0x46C748`, id 7): its description and
    /// `+0x6C` (`yes` chosen).
    /// `+0x15` (`pads`): `fe_custom_pads` of the player its maker passes.
    BuyPopup { desc: Box<BuyDesc>, yes: bool, pads: u8 },
    /// `cFEPopupConfirm` (vtable `0x46C4D0`): a question with Yes and No
    /// (or one button, or none) that tells its parent the button chosen
    /// (0x0F + n), its default item (the description's `+0xAC`); its
    /// update running the parent's first (`drive`); laid out and opening in
    /// `popup` (`crate::popup`).
    Popup { desc: Box<BuyDesc>, buttons: memcard::Buttons, highlight: u8, drive: bool, open: Box<crate::popup::Opening> },
    /// `cFEStateOptionsSaveLoad` (id 32, vtable `0x46BFF0`): `+0x48` the
    /// pad that asked for a new game; the new game's question answered Yes
    /// (its popup's `+0x18`).
    SaveLoad { pad: u8, yes: bool },
    /// `cFEStateOptionsDeviceSelect` (id 33).
    DeviceSelect(Box<memcard::Select>),
    /// `cFEStateProfileLoad` (id 35).
    ProfileLoad(Box<memcard::ProfileLoad>),
    /// `cFEOptionsCredits` (id 36, vtable `0x46BA38`).
    Credits(crate::credits::Credits),
    /// `cFEPopupScreenPos` (0x54 bytes, vtable `0x46AE70`; its id the hash
    /// of `24screen_position`): `+0x48` x, `+0x4C` y, `+0x50` kept.
    ScreenPos { x: i32, y: i32, kept: bool },
    /// `cFEPopupVideoCalibration` (id 27, vtable `0x46AF40`, `156thx`):
    /// `+0x48` the bars' page shown.
    Thx { bars: bool },
    /// `cFEStateRuleSelect` (vtable `0x46ACD0`, 0x60 bytes): `+0x48` the
    /// rules offered (`+0x50` their count), `+0x51` a count per rule of
    /// the rules greying it out.
    Rules { list: &'static [u8], greyed: [i8; 15] },
    /// `cFEStateBraggingRights` (vtable `0x46ABA8`, 0x73C bytes; id 20, as
    /// the rules').
    Brag(Box<crate::brag::Brag>),
    /// `cFEStateEventSelect` (vtable `0x46B968`, 0x33C bytes): `+0x40` the
    /// `Map` screen, `+0x48` the map object (made by the setup).
    EventSelect { map: Option<Box<Map>> },
}

impl Kind {
    fn id(&self) -> u32 {
        match self {
            Kind::Background => id::BACKGROUND,
            Kind::Transition => id::TRANSITION,
            Kind::Title { .. } => id::TITLE,
            Kind::MainMenu { .. } => id::MAIN_MENU,
            Kind::Bonus => id::BONUS,
            Kind::CharSelect { .. } => id::CHAR_SELECT,
            Kind::CharSetup { .. } => id::CHAR_SETUP,
            Kind::CharEquip(_) => id::CHAR_EQUIP,
            Kind::Lodge { .. } => id::LODGE,
            Kind::BuyAttrib(_) => id::BUY_ATTRIB,
            Kind::RiderDetail { lodge: true, .. } => id::LODGE_RIDER,
            Kind::RiderDetail { .. } => id::RIDER_DETAIL,
            Kind::BuyPopup { .. } => id::BUY_POPUP,
            Kind::RewardsRoom { .. } => id::REWARDS_ROOM,
            Kind::Mountain(_) => id::MOUNTAIN_ROOM,
            Kind::PeakRoom(_) => id::PEAK_ROOM,
            Kind::TrophyRoom(_) => id::TROPHY_ROOM,
            Kind::Bio(_) => id::BIO,
            Kind::Keyboard(..) => id::KEYBOARD,
            Kind::CheatChar(_) => id::CHEAT_CHAR,
            Kind::Audio { .. } => id::AUDIO,
            Kind::Radio(_) => id::RADIO,
            Kind::Options(_) => id::OPTIONS,
            Kind::UberTricks(_) => id::UBER_TRICKS,
            Kind::CareerStats(_) => id::CAREER_STATS,
            Kind::Preview(..) => id::PREVIEW,
            Kind::Video(_) => id::VIDEO,
            Kind::OptGame => id::OPT_GAME,
            Kind::OptSound => id::OPT_SOUND,
            Kind::OptHud => id::OPT_HUD,
            Kind::OptControl(_) => id::OPT_CONTROL,
            Kind::ResetOpts { .. } => id::RESET_OPTS,
            Kind::Gallery(_) => id::GALLERY,
            Kind::Popup { .. } => id::POPUP,
            Kind::SaveLoad { .. } => id::SAVE_LOAD,
            Kind::DeviceSelect(_) => id::DEVICE_SELECT,
            Kind::ProfileLoad(_) => id::PROFILE_LOAD,
            Kind::Credits(_) => id::CREDITS,
            Kind::ScreenPos { .. } => name_hash("24screen_position"),
            Kind::Thx { .. } => id::THX,
            Kind::Rules { .. } => id::RULES,
            Kind::Brag(_) => {
                if ssx3_formats::release::current() == ssx3_formats::release::Release::PalV2 {
                    id::BRAG_V2
                } else {
                    id::RULES
                }
            }
            Kind::EventSelect { .. } => id::EVENT_SELECT,
        }
    }
}

/// A state (`uistate_new`, `0x39DDF0`: the state word 0x218, drawn and
/// entering, phase 2).
#[derive(Debug, Clone)]
struct State {
    kind: Kind,
    /// Bits 8–13 of `+0x1C`: 1 waiting, 2 setup, 4 entering, 3 start, 5
    /// running, 6 leaving, 7 closing, 8 closed.
    phase: u8,
    again: bool,
    active: bool,
    drawn: bool,
    destroy: bool,
    /// Bit 0 of `+0x1C`: a child of the state behind it; bits 1–2 its
    /// open children.
    child: bool,
    children: u8,
    screens: Vec<Screen>,
    /// Not set up yet: what a state's constructor sets holds for its first
    /// setup only (the character select's `+0x54`).
    made: bool,
}

impl State {
    fn new(kind: Kind) -> State {
        State { kind, phase: 2, again: true, active: false, drawn: true, destroy: false, child: false, children: 0, screens: Vec::new(), made: true }
    }
}

#[derive(Debug, Clone)]
enum Op {
    /// `uistack_push_replace` (`0x39EF50`).
    Replace(Kind),
    /// A message to the transition (`+0xC4`, `0x1946E0`).
    Transition(u32),
    /// `uistack_push_child` (`0x39EDE0`): over the top state, which waits
    /// for it.
    Child(Kind),
    /// `uistack_push` (`0x39EE70`) of a state made waiting (phase 1).
    Push(Kind),
    /// The running state's bit 7 (`+0x1C |= 0x80`): destroyed once closed.
    Destroy,
    /// `uistack_close_top(…, 1)` (`0x39ECE0`): the top state leaves (phase
    /// 6), destroyed.
    CloseTop,
    /// A child's news to its parent (`+0x8C`): 0x0F + n a popup's button
    /// n.
    News(u32),
    /// The open confirm popup described again (its `+0xE4`).
    Redescribe(memcard::Dialog),
}

/// What the states share besides the stack: the flow object's fields, the
/// menu memory and the back end's part.
#[derive(Debug, Clone)]
struct Core {
    setup: Setup,
    /// [`Frontend::set_usb_caps`].
    usb_caps: bool,
    /// [`Frontend::set_shop_mod`]; and whether the shop's rider view wears
    /// an item tried on (to be dressed back from the record).
    shop: charequip::ShopMod,
    shop_tried: bool,
    /// `FEFlowState` (gp+0x1E10): the item each state's `Menu` was on.
    memory: [u8; 86],
    /// gp−0x1930: the title's wait.
    title_wait: u32,
    /// The characters' first names (the Char interface), by number.
    names: Vec<String>,
    /// The seven stats of each character (the Stats interface).
    stats: [[i32; 7]; 10],
    /// The pads present (the input's `+0x16C` for pads 0 and 1).
    pads: u8,
    ops: Vec<Op>,
    requests: Vec<Request>,
    sounds: Vec<u32>,
    /// The music's screens the states' setups asked for
    /// (`fe_music_screen`, `0x28EE68`), since last taken.
    music_screens: Vec<i32>,
    /// A button this tick on either pad (the title's attract loop).
    any_button: bool,
    /// The map's globals (gp−0xB5C…gp−0xB4C).
    map: eventselect::Globals,
    /// What each character's career opens on the map (a new career's until
    /// the career in memory is given, [`Fe::set_careers`]).
    careers: [eventselect::Career; 10],
    /// The async loader (the FEModule's `+0x11C`).
    textures: AsyncTextures,
    /// Each character's last place on the mountain (its record's `+0x27C`),
    /// none on a new career (`+0x000` set): where World Circuit starts.
    last_places: [Option<u8>; 10],
    /// The player's outfits and money, which the outfit shop reads and
    /// changes.
    wardrobe: charequip::Wardrobe,
    /// Each character's record's `+0x27C` as it stands
    /// (`charsave_last_place`, 0x11 on a new career), which the lodge reads.
    places: [u32; 10],
    /// Each character owns an extra character (`0x157810` > 0).
    cheats: [bool; 10],
    /// gp−0x1718: in the lodge (set entering it, read and cleared by the
    /// next game load, `cGameLoadStateOutLodge`).
    in_lodge: bool,
    /// The shop's and the rooms' pictures to upload, since last taken.
    pictures: Vec<charequip::Picture>,
    /// What the rider details' rooms read: the paths and the rewards file,
    /// and each character's career.
    rooms: rooms::Tables,
    records: Vec<rooms::Record>,
    /// Each named combination's name and parts spelled, by id (the career
    /// stats' monster tricks).
    combos: Vec<(String, String)>,
    /// The sizes of the pictures uploaded (by id), which the reward viewer
    /// frames its picture by.
    picture_sizes: std::collections::HashMap<u16, (u32, u32)>,
    /// The options word (`0x535010`) and the slots' controller settings,
    /// which the options' screens show and change.
    options: u32,
    controls: [crate::optscreens::Controls; 2],
    /// NewPlayer's slots' names (`newplayer_name` `0x147170`), which the
    /// nickname's keyboard starts from and sets (`0x147138`).
    slot_names: [String; 2],
    /// The songs the radio offers (the music's ADDTOFE songs, the sound
    /// object's `+0x504`), by index.
    songs: Vec<radio::Song>,
    /// The options screens' changed flags and the save question asked
    /// (gp−0x1C20…gp−0x1C10).
    changed: crate::options::Changed,
    /// The uber tricks' slots (`0x45AAE4`).
    uber: crate::ubertricks::Tables,
    /// The characters' full names (`rider_character_record`, `0x14EE58`:
    /// `charDB`'s `+0x00`), by number.
    full_names: Vec<String>,
    /// Each pad's buttons this tick, for the states that read the pads
    /// apart (the bragging rights' columns); taken by the tick, the merged
    /// input on pad 0 when none were given.
    pad_inputs: Option<[ui::Input; 2]>,
    /// The movie player's end status (`*player`, `movie_player_tick`'s),
    /// as the game's player last stepped gives it.
    video_ended: bool,
    /// The engine's `+0x00` object's `+0x08`: each player's pads, a mask
    /// (`fe_custom_set_pads` `0x1A1CF0`, set by the character select's
    /// choice; read by `fe_custom_pads` `0x1A1D08`).
    player_pads: [u8; 2],
    /// The pad whose input the state is being given (the state's `+0x14`
    /// while `uistate_input` runs).
    input_pad: Option<u8>,
    /// The flow object's `+0x0C`: where the save screens came from (24 the
    /// options' save and load, 34 the options' save question, 39 the
    /// lodge), which their back reads.
    flow_from: u32,
    /// What the memory card holds (the device's answers).
    card: memcard::CardView,
    /// The screen position: the options block's bytes 6 (x) and 5 (y)
    /// (`0x535016`, `0x535015`).
    screen_pos: (i8, i8),
    /// The 3D rider views (the FEModule's `+0xB0`) and its camera.
    views: crate::rider_view::Views,
    /// The outfit cache (the FEModule's `+0x1A70`, reset with it).
    outfits: crate::outfit_cache::OutfitCache,
    /// The `online` mod's seam ([`Frontend::set_online`]): the main menu's
    /// Online item's words while the mod is on (none: the game's item,
    /// greyed), and the item's own text key, kept to put back.
    online: Option<String>,
    online_key: Option<u32>,
}

/// The front end: its stack, its residents and the setup.
#[derive(Debug, Clone)]
pub struct Frontend {
    /// The stack, its top first (`UIEngine+0x18`).
    stack: Vec<State>,
    /// The residents (`+0x34`): the background, then the transition.
    residents: Vec<State>,
    core: Core,
}

impl Frontend {
    /// The FEModule's load and enter (`femodule_load` `0x1A1EF8`,
    /// `femodule_enter` `0x1A1DF8`, `femodule_first_state` `0x1A2C78`): the
    /// transition (the flow object's `+0x10`) and the background as
    /// residents, set up at once; the menu memory reset; the title.
    /// `names` are the characters' first names by number; `pads` the pads
    /// present (at least the first).
    pub fn new(ctx: &Ctx, names: Vec<String>, pads: u8) -> Frontend {
        let core = Core {
            setup: Setup::default(),
            usb_caps: false,
            shop: charequip::ShopMod::default(),
            shop_tried: false,
            memory: [0; 86],
            title_wait: TITLE_WAIT,
            names,
            stats: [[NEW_STAT; 7]; 10],
            pads: pads.max(1),
            ops: Vec::new(),
            requests: Vec::new(),
            sounds: Vec::new(),
            music_screens: Vec::new(),
            any_button: false,
            map: eventselect::Globals::default(),
            careers: [eventselect::Career::default(); 10],
            textures: AsyncTextures::default(),
            last_places: [None; 10],
            wardrobe: charequip::Wardrobe::default(),
            places: [0x11; 10],
            cheats: [false; 10],
            in_lodge: false,
            pictures: Vec::new(),
            rooms: rooms::Tables::default(),
            records: vec![rooms::Record::default(); 10],
            combos: Vec::new(),
            picture_sizes: std::collections::HashMap::new(),
            options: 0,
            controls: [crate::optscreens::Controls::default(); 2],
            slot_names: [crate::overlay::slot_name(ctx.strings, 0), crate::overlay::slot_name(ctx.strings, 1)],
            songs: Vec::new(),
            changed: crate::options::Changed::default(),
            uber: crate::ubertricks::Tables::default(),
            full_names: Vec::new(),
            pad_inputs: None,
            player_pads: [0; 2],
            video_ended: false,
            input_pad: None,
            flow_from: 0,
            card: memcard::CardView::default(),
            screen_pos: (0, 0),
            views: crate::rider_view::Views::default(),
            outfits: crate::outfit_cache::OutfitCache::default(),
            online: None,
            online_key: None,
        };
        let mut fe = Frontend { stack: Vec::new(), residents: Vec::new(), core };
        for kind in [Kind::Transition, Kind::Background] {
            // `uistack_add_resident` (`0x39ED88`): active and resident, its
            // setup at once.
            let mut s = State::new(kind);
            s.active = true;
            fe.setup(ctx, &mut s);
            fe.residents.push(s);
        }
        // The background goes on after the transition (the load builds the
        // flow object first); drawn in that order, the transition on top.
        fe.residents.reverse();
        fe.push_replace(Kind::Title { ticks: 0 });
        fe
    }

    /// The FEModule loaded and entered again when a race is left
    /// (`race_leave` → PreFELoad; `femodule_enter`, `femodule_first_state`):
    /// the residents anew, the menu memory reset and the title (where the
    /// front end resumes after Quick Play: gp−0x172C is 0). The back end's
    /// setup and its rules (cleared only on the first enter), the stats and
    /// the title's wait (once per boot) are kept.
    pub fn reenter(&self, ctx: &Ctx) -> Frontend {
        self.reenter_at(ctx, 0)
    }

    /// The same where the front end resumes at `resume` (gp−0x172C,
    /// `femodule_first_state` `0x1A2C78`): 39 the lodge (`cFEStateLodge`,
    /// gp−0x1718 = 1), anything else here the title.
    pub fn reenter_at(&self, ctx: &Ctx, resume: u32) -> Frontend {
        let mut fe = Frontend::new(ctx, self.core.names.clone(), self.core.pads);
        fe.core.setup = self.core.setup.clone();
        fe.core.stats = self.core.stats;
        fe.core.title_wait = self.core.title_wait;
        fe.core.last_places = self.core.last_places;
        fe.core.wardrobe = self.core.wardrobe.clone();
        fe.core.places = self.core.places;
        fe.core.cheats = self.core.cheats;
        fe.core.rooms = self.core.rooms.clone();
        fe.core.records = self.core.records.clone();
        fe.core.slot_names = self.core.slot_names.clone();
        fe.core.songs = self.core.songs.clone();
        fe.core.changed = self.core.changed;
        fe.core.uber = self.core.uber.clone();
        fe.core.full_names = self.core.full_names.clone();
        fe.core.card = self.core.card.clone();
        fe.core.screen_pos = self.core.screen_pos;
        if resume == id::LODGE {
            fe.stack.clear();
            fe.core.in_lodge = true;
            fe.push_replace(Kind::Lodge { answered: false, asking: 0, yes: false });
        }
        fe
    }

    /// Each character's stats (the Stats interface's, by its indices),
    /// which the character select shows and the lodge sells.
    pub fn set_stats(&mut self, stats: [[i32; 7]; 10]) {
        self.core.stats = stats;
    }

    /// Each character's record's `+0x27C` (`charsave_last_place`) and
    /// whether it owns an extra character (`0x157810`).
    pub fn set_places(&mut self, places: [u32; 10], cheats: [bool; 10]) {
        self.core.places = places;
        self.core.cheats = cheats;
    }

    /// What the rider details' rooms read of the executable and the rewards
    /// file ([`rooms::Tables`]).
    pub fn set_room_tables(&mut self, t: rooms::Tables) {
        self.core.rooms = t;
    }

    /// Each character's career as the rooms read it ([`rooms::Record`], by
    /// character number).
    /// A picture asked for ([`Request`]'s pictures) is in: its size.
    pub fn picture_in(&mut self, id: u16, width: u32, height: u32) {
        self.core.picture_sizes.insert(id, (width, height));
    }

    /// The options word (`0x535010`) the options' screens start from.
    pub fn set_options(&mut self, word: u32) {
        self.core.options = word;
    }

    /// The slots' controller settings.
    pub fn set_controls(&mut self, controls: [crate::optscreens::Controls; 2]) {
        self.core.controls = controls;
    }

    /// The named combinations' names and parts spelled, by id
    /// (`trick_name_spell`, `trick_named_combo_name`).
    pub fn set_combos(&mut self, combos: Vec<(String, String)>) {
        self.core.combos = combos;
    }

    pub fn set_records(&mut self, records: Vec<rooms::Record>) {
        self.core.records = records;
        self.core.records.resize(10, rooms::Record::default());
    }

    /// The uber tricks' slots (`ubertricks::Tables::read`).
    pub fn set_uber_tables(&mut self, t: crate::ubertricks::Tables) {
        self.core.uber = t;
    }

    /// The songs the radio offers: `MUSIC.INF`'s first songs, as many as
    /// have ADDTOFE (the music's `+0x3EC`), their titles and artists.
    pub fn set_songs(&mut self, songs: Vec<radio::Song>) {
        self.core.songs = songs;
    }

    /// The slots' names (NewPlayer's, `0x147170`).
    pub fn set_slot_names(&mut self, names: [String; 2]) {
        self.core.slot_names = names;
    }

    /// What the memory card holds, for the save screens.
    pub fn set_card(&mut self, card: memcard::CardView) {
        self.core.card = card;
    }

    /// The screen position (the options block's bytes 6 and 5).
    pub fn set_screen_pos(&mut self, x: i8, y: i8) {
        self.core.screen_pos = (x, y);
    }

    /// gp−0x1718 read and cleared (`gameloadscreen_load`): the game is
    /// entered out of the lodge.
    pub fn take_out_of_lodge(&mut self) -> bool {
        std::mem::take(&mut self.core.in_lodge)
    }

    /// The outfit shop's pictures to upload ([`charequip::Picture`]), since
    /// last taken.
    pub fn take_pictures(&mut self) -> Vec<charequip::Picture> {
        std::mem::take(&mut self.core.pictures)
    }

    /// The player's outfits (the profile's records' states) and money,
    /// which the outfit shop shows and changes ([`Request::Outfit`]).
    pub fn set_wardrobe(&mut self, w: charequip::Wardrobe) {
        self.core.wardrobe = w;
    }

    /// The career's last places by character (the character save's
    /// `+0x27C`, none for a new career), which World Circuit starts from.
    pub fn set_last_places(&mut self, places: [Option<u8>; 10]) {
        self.core.last_places = places;
    }

    /// What each character's career offers on the event select's map (its
    /// passes, medals, paths and bests).
    pub fn set_careers(&mut self, careers: [eventselect::Career; 10]) {
        self.core.careers = careers;
    }

    /// The characters' full names by number (`charDB`'s `+0x00`).
    pub fn set_full_names(&mut self, names: Vec<String>) {
        self.core.full_names = names;
    }

    /// Each pad's buttons for the next tick (pad 0, pad 1), for the states
    /// that read the pads apart.
    pub fn set_pad_inputs(&mut self, pads: [ui::Input; 2]) {
        self.core.pad_inputs = Some(pads);
    }

    /// The pads present (the input's `+0x16C` for pads 0 and 1), which the
    /// main menu counts again each update (`0x194E08`).
    pub fn set_pads_present(&mut self, pads: u8) {
        self.core.pads = pads;
    }

    /// The USB keyboard object's `+0x88` bit 1, which the keyboard's caps
    /// lock starts from (`usbkb_poll` `0x266610` sets bits 1–3 all from
    /// keyboard 0's lights' bit 0, Num Lock; 0 with none connected).
    pub fn set_usb_caps(&mut self, on: bool) {
        self.core.usb_caps = on;
    }

    /// The `shop-preview` mod's seams (`docs/mods.md`), set each tick;
    /// the default (both off) is the game's shop.
    pub fn set_shop_mod(&mut self, m: charequip::ShopMod) {
        self.core.shop = m;
    }

    /// Whether the on-screen keyboard is on top (`cKeyboardPopup`), which
    /// reads the USB keyboard's keys.
    pub fn keyboard_up(&self) -> bool {
        self.stack.iter().find(|s| s.active).is_some_and(|s| matches!(s.kind, Kind::Keyboard(..)))
    }

    /// The race setup.
    pub fn setup_now(&self) -> &Setup {
        &self.core.setup
    }

    /// The race setup as the race left it (the back end's, which the map
    /// over a race writes too: `Setup::choose`).
    pub fn set_setup(&mut self, setup: Setup) {
        self.core.setup = setup;
    }

    /// The strings changed (a new language, `fe_optgame_event`): every
    /// screen's texts and list boxes looked up again (the root's `+0x84`).
    pub fn refresh_strings(&mut self, ctx: &Ctx) {
        for st in &mut self.stack {
            for screen in &mut st.screens {
                screen.refresh_strings(ctx);
            }
        }
    }

    /// The `online` mod's seam (`docs/online.md`, *In the front end*):
    /// with the mod on, the main menu's Online item (which the game greys
    /// without its network) is live under these words and choosing it asks
    /// [`Request::Online`] (the port's Online tab); none (the mod off), the
    /// game's greyed item as it is.
    pub fn set_online(&mut self, words: Option<String>) {
        self.core.online = words;
    }

    /// What the front end asked since last taken.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.core.requests)
    }

    /// The UI sounds played (`FEUISound`), since last taken.
    pub fn take_sounds(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.core.sounds)
    }

    /// The music's screens asked for (`fe_music_screen`), since last taken.
    pub fn take_music_screens(&mut self) -> Vec<i32> {
        std::mem::take(&mut self.core.music_screens)
    }

    /// The riders' front-end lines asked for since last taken
    /// (`rider_view_speak`): the character and whether Equip Gear's.
    pub fn take_lines(&mut self) -> Vec<(i32, bool)> {
        std::mem::take(&mut self.core.views.lines)
    }

    /// Whether the movie player's update runs this tick (an active
    /// `cFEStateVideoPlayer` started, phase 5): the game steps its player
    /// first (`movie_player_tick`) and gives its end status
    /// ([`Frontend::set_video_ended`]).
    pub fn video_playing(&self) -> bool {
        self.stack.iter().any(|s| s.active && s.phase == 5 && matches!(s.kind, Kind::Video(_)))
    }

    /// The movie player's end status after its step.
    pub fn set_video_ended(&mut self, ended: bool) {
        self.core.video_ended = ended;
    }

    /// The id of the first active state on the stack.
    pub fn top(&self) -> Option<u32> {
        self.stack.iter().find(|s| s.active).map(|s| s.kind.id())
    }

    /// `femodule_tick`'s UI part (`ui_engine_tick`, `uistack_tick`
    /// `0x39EC50`): the stack stepped (again when a state closed and none
    /// was set up), then the residents' screens. `any_button` is a button
    /// on either pad this tick (`fe_title_update`'s reset).
    pub fn tick(&mut self, ctx: &Ctx, input: &ui::Input, any_button: bool) {
        self.core.any_button = any_button;
        let pads = self.core.pad_inputs.take().unwrap_or([*input, ui::Input::default()]);
        self.core.pad_inputs = Some(pads);
        if self.step(ctx, input) {
            self.step(ctx, input);
        }
        self.core.pad_inputs = None;
        for i in 0..self.residents.len() {
            let mut r = self.residents.remove(i);
            self.tick_screens(ctx, &mut r);
            self.residents.insert(i, r);
        }
        self.apply_ops(ctx);
        // After the UI: the outfit cache's tick (`boltcache_tick`,
        // `0x19D288`), the rider views (`rider_views_tick`, `0x1A0640`),
        // a character swapped in dressed as its record is; then the async
        // loader (`fe_async_tick`, `0x1A3A28`).
        let wardrobe = &self.core.wardrobe;
        self.core.outfits.tick(&|n| wardrobe.size_of(n));
        self.core.views.tick(&mut self.core.outfits, wardrobe);
        self.core.textures.tick();
    }

    /// The rider views and the camera (`crate::rider_view`), which the
    /// game draws.
    pub fn views(&self) -> &crate::rider_view::Views {
        &self.core.views
    }

    /// A view's anim asks and steps since last taken.
    pub fn take_view_anims(&mut self, player: u8) -> (Vec<crate::rider_view::AnimCmd>, u32) {
        self.core.views.take_anims(player)
    }

    /// The async loader's files to upload (`|<name>.ssh` in
    /// `data/ui/mapgfx.big`) under their ids, and the ids given back, since
    /// last taken.
    pub fn take_textures(&mut self) -> (Vec<(u16, String)>, Vec<u16>) {
        (self.core.textures.take_loads(), self.core.textures.take_frees())
    }

    /// `ui_engine_draw` (`uistack_draw`, `0x39E730`): the stack's drawn
    /// states from its first, the newest (`uilist_first` `0x397390` is the
    /// list's `+0x04`, where `uilist_push_front` `0x397440` puts a pushed
    /// state), down to the oldest, then the drawn residents. Within a layer
    /// the renderer draws in that order (its records by state and texture,
    /// `render_sort_key`), so a state's pieces on the layer of the states
    /// under it go beneath theirs: the popup's white backdrop (layer 9)
    /// under the save screens' own background, as PCSX2 shows it.
    pub fn draw(&mut self, ctx: &Ctx, out: &mut ui::Output) {
        for s in self.stack.iter_mut().chain(&mut self.residents) {
            if s.drawn {
                // The credits' own lines (`0x185FB0`, before
                // `uistate_draw`).
                if let (Kind::Credits(c), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
                    c.draw(ctx, screen, out);
                }
                // The movie player's picture (`0x1D24B0`: `movie_player_draw`
                // before `uistate_draw`).
                if matches!(s.kind, Kind::Video(_)) {
                    out.movie = Some(out.items.len());
                }
                for screen in &mut s.screens {
                    if screen.elements[0].is(flag::VISIBLE) {
                        screen.draw(ctx, out);
                    }
                }
            }
        }
    }

    /// `uistack_push_replace` (`0x39EF50`): a running top (active, not
    /// resident, before phase 6) leaves, to be destroyed (phase 6, bit 7),
    /// and the new state waits (phase 1); else the new one is active in
    /// phase 2. Either way it goes in front.
    fn push_replace(&mut self, kind: Kind) {
        let mut s = State::new(kind);
        let top = self.stack.first_mut().filter(|t| t.active && t.phase < 6);
        match top {
            Some(t) => {
                t.phase = 6;
                t.destroy = true;
                s.phase = 1;
                s.active = false;
            }
            None => {
                s.phase = 2;
                s.active = true;
            }
        }
        self.stack.insert(0, s);
    }

    /// `uistack_push` (`0x39EE70`), for a state made waiting (phase 1, as
    /// the states that push the options set it): with nothing active it
    /// starts (phase 2); else a running top closes (phase 7, kept, to be
    /// set up again once this one is gone) and this waits.
    fn push(&mut self, kind: Kind) {
        let mut s = State::new(kind);
        s.phase = 1;
        match self.stack.iter_mut().find(|s| s.active) {
            None => {
                s.phase = 2;
                s.active = true;
            }
            Some(top) => {
                if top.phase == 5 {
                    top.phase = 7;
                }
            }
        }
        self.stack.insert(0, s);
    }

    fn apply_ops(&mut self, ctx: &Ctx) -> usize {
        let mut pushed = 0;
        // News can ask for more (a question after a question).
        while !self.core.ops.is_empty() {
            for op in std::mem::take(&mut self.core.ops) {
                match op {
                    Op::Replace(kind) => {
                        self.push_replace(kind);
                        pushed += 1;
                    }
                    Op::Transition(m) => self.transition_message(m),
                    Op::Child(kind) => {
                        self.push_child(kind);
                        pushed += 1;
                    }
                    Op::Push(kind) => {
                        self.push(kind);
                        pushed += 1;
                    }
                    Op::Destroy => {
                        if let Some(s) = self.stack.iter_mut().find(|s| s.active) {
                            s.destroy = true;
                        }
                    }
                    // `uistack_close_top` (`0x39ECE0`, one state): the top
                    // leaves (phase 6), to be destroyed.
                    Op::CloseTop => {
                        if let Some(s) = self.stack.first_mut() {
                            s.phase = 6;
                            s.destroy = true;
                        }
                    }
                    Op::News(code) => self.news(ctx, code, None),
                    Op::Redescribe(d) => {
                        // `0x1C5E20`: laid out again at full size, then its
                        // start again.
                        if let Some(p) = self.stack.iter_mut().find(|s| matches!(s.kind, Kind::Popup { .. }) && s.phase < 6) {
                            let open = match std::mem::replace(&mut p.kind, popup_of(&d)) {
                                Kind::Popup { open, .. } => open,
                                _ => Box::default(),
                            };
                            if let Kind::Popup { open: o, .. } = &mut p.kind {
                                *o = open;
                            }
                            if let (Kind::Popup { desc, buttons, open, .. }, Some(screen)) = (&mut p.kind, p.screens.first_mut()) {
                                open.redescribe(ctx, screen, &popup_desc(ctx, desc, *buttons));
                            }
                            if let Some(screen) = p.screens.first_mut() {
                                let mut owner = FeOwner { core: &mut self.core, kind: &mut p.kind };
                                popup_start(ctx, screen, &mut owner, d.highlight, d.buttons);
                            }
                        }
                    }
                }
            }
        }
        pushed
    }

    /// `uistack_push_child` (`0x39EDE0`): the child's parent (its `+0x20`,
    /// which the children's constructors are given: the state that makes
    /// them, the active one; else the top) counts one more open child and
    /// stops taking part (bit 5 cleared); the child, active, goes in front
    /// in phase 2. (A closed child stays on the stack, not destroyed, so
    /// the top may be one.)
    fn push_child(&mut self, kind: Kind) {
        let at = self.stack.iter().position(|s| s.active).unwrap_or(0);
        if let Some(parent) = self.stack.get_mut(at) {
            parent.children += 1;
            parent.active = false;
        }
        let mut s = State::new(kind);
        s.child = true;
        s.active = true;
        self.stack.insert(0, s);
    }

    /// A child's news to its parent (`+0x8C`, the first state behind it
    /// with open children): 0x15 opened, 0x16 closed (`child` the child's
    /// kind), 0x0F + n a popup's button.
    fn news(&mut self, ctx: &Ctx, code: u32, child: Option<&Kind>) {
        let Some(at) = self.stack.iter().position(|s| s.children > 0) else { return };
        let mut parent = self.stack.remove(at);
        let mut screen = parent.screens.first().cloned().unwrap_or_default();
        {
            let mut owner = FeOwner { core: &mut self.core, kind: &mut parent.kind };
            owner.child_news(ctx, &mut screen, code, child, &mut parent.drawn);
        }
        if let Some(s) = parent.screens.first_mut() {
            *s = screen;
        }
        self.stack.insert(at, parent);
    }

    /// `fe_transition_message` (`0x1946E0`): 0 shows `transition` and plays
    /// its thread 0 with the sound 0xF; 1 the same for `whitefade`, silent.
    fn transition_message(&mut self, m: u32) {
        let Some(t) = self.residents.iter_mut().find(|s| matches!(s.kind, Kind::Transition)) else { return };
        let Some(screen) = t.screens.get_mut(m as usize) else { return };
        screen.elements[0].set(flag::VISIBLE, true);
        screen.play(0, false);
        if m == 0 {
            self.core.sounds.push(0xF);
        }
    }

    /// `uistack_step` (`0x39E800`) over the active states, top first, as
    /// `crate::overlay` has it.
    fn step(&mut self, ctx: &Ctx, input: &ui::Input) -> bool {
        let (mut set_up, mut closed) = (false, false);
        let mut i = 0;
        while i < self.stack.len() {
            if !self.stack[i].active {
                i += 1;
                continue;
            }
            let mut s = self.stack.remove(i);
            match s.phase {
                2 => {
                    set_up = true;
                    self.setup(ctx, &mut s);
                    s.made = false;
                    s.phase = 4;
                    if s.child {
                        self.stack.insert(i, s);
                        let kind = self.stack[i].kind.clone();
                        self.news(ctx, 0x15, Some(&kind));
                        s = self.stack.remove(i);
                    }
                    self.tick_screens(ctx, &mut s);
                    s.drawn = true;
                    if self.transition_in(ctx, &mut s) {
                        s.phase = 3;
                    }
                    s.again = false;
                    self.tick_screens(ctx, &mut s);
                }
                3 => {
                    if s.again {
                        self.transition_in(ctx, &mut s);
                        s.again = false;
                    }
                    self.start(ctx, &mut s);
                    s.phase = 5;
                    self.tick_screens(ctx, &mut s);
                }
                4 => {
                    if self.transition_in(ctx, &mut s) {
                        s.phase = 3;
                    }
                    s.again = false;
                    self.tick_screens(ctx, &mut s);
                }
                5 => {
                    // The memory card's popup (`0x1CA570`): with its
                    // `+0x2C0`, the parent's update first.
                    if matches!(s.kind, Kind::Popup { drive: true, .. })
                        && let Some(at) = self.stack.iter().skip(i).position(|p| p.children > 0).map(|p| p + i)
                    {
                        let mut parent = self.stack.remove(at);
                        self.memcard_update(ctx, &mut parent, None);
                        self.stack.insert(at, parent);
                    }
                    self.update(ctx, &mut s, input);
                    self.stack.insert(i, s);
                    i += self.apply_ops(ctx);
                    s = self.stack.remove(i);
                    self.tick_screens(ctx, &mut s);
                }
                // The transition out (`0x3A5610` answers not done): a
                // thread's 0x41 closes them.
                6 => {
                    s.again = true;
                    // The keyboard's transition out (`0x1DE320`) answers
                    // done at once.
                    // The screen position's, the video calibration's and the
                    // popup's (`0x1DF3C0`, `0x1DEBD0`, `0x1C5E18`) too.
                    if matches!(s.kind, Kind::Keyboard(..) | Kind::ScreenPos { .. } | Kind::Thx { .. } | Kind::Popup { .. } | Kind::Video(_)) {
                        s.phase = 7;
                    }
                    // The memory card base's (`0x1D9420`): done once its
                    // result is 6.
                    if memcard_base(&mut s.kind).is_some_and(|b| b.result == 6) {
                        s.phase = 7;
                    }
                    self.tick_screens(ctx, &mut s);
                }
                7 => {
                    closed = true;
                    // `+0x5C` end: the menu memory kept; then `+0x2C` exit
                    // (the map's `0x200B38`: its slot given back).
                    self.end(&s);
                    // The rider views: `fe_charequip_end` (`0x199458`) and
                    // the exits of the setup (`0x182C78`), the uber tricks
                    // (`0x184BE0`) and, outside World Circuit, the select
                    // (`fe_charselect_exit` `0x1812A8`) hide them.
                    match &s.kind {
                        Kind::CharEquip(e) => {
                            self.core.views.equip_end(e.player);
                            self.core.shop_untry(e.player);
                        }
                        Kind::CharSetup { player } => self.core.views.setup_leave(*player),
                        Kind::UberTricks(u) => self.core.views.uber_exit(u.player),
                        Kind::CharSelect { player } if self.core.setup.mode != 0 => self.core.views.show(*player, false),
                        _ => {}
                    }
                    if matches!(s.kind, Kind::EventSelect { .. }) {
                        self.map_screen(ctx, &mut s, |m, _, _, _| {
                            m.exit();
                            0
                        });
                    }
                    s.phase = 8;
                    s.active = false;
                    s.drawn = false;
                    // A child tells its parent, which takes part again once
                    // it has no open children.
                    if s.child {
                        let kind = s.kind.clone();
                        self.news(ctx, 0x16, Some(&kind));
                        if let Some(p) = self.stack.iter_mut().skip(i).find(|p| p.children > 0) {
                            p.children -= 1;
                            if p.children == 0 {
                                p.active = true;
                            }
                        }
                    }
                    if !s.destroy {
                        self.stack.insert(i, s);
                        i += 1;
                    }
                    if !self.stack.iter().any(|s| s.active) {
                        self.activate_next();
                    }
                    continue;
                }
                _ => {}
            }
            self.stack.insert(i, s);
            i += 1 + self.apply_ops(ctx);
        }
        closed && !set_up
    }

    /// `0x39E5E0`: the first state waiting (phase 1), else the first closed
    /// (phase 8), set up again.
    fn activate_next(&mut self) {
        let next = self.stack.iter().position(|s| s.phase == 1).or_else(|| self.stack.iter().position(|s| s.phase == 8));
        if let Some(k) = next {
            let s = &mut self.stack[k];
            s.phase = 2;
            s.drawn = true;
            s.again = true;
            s.active = true;
        }
    }

    /// Each screen's tick; its threads' asks applied to the state, and the
    /// events by name to the state (`+0x84`), then, unanswered, to the flow
    /// object (`ui_thread_cmd_event`, `0x39C8F0`).
    fn tick_screens(&mut self, ctx: &Ctx, s: &mut State) {
        for k in 0..s.screens.len() {
            let mut screen = std::mem::take(&mut s.screens[k]);
            let events = {
                let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                screen.tick(ctx, &mut owner)
            };
            for e in events {
                match e {
                    StateEvent::Running => s.phase = 3,
                    StateEvent::Leave => s.phase = 6,
                    StateEvent::Close => s.phase = 7,
                    StateEvent::Named(h) => {
                        // `fe_transition_event` (`0x194638`): `end` hides the
                        // state and the screen's root, `start` shows them;
                        // it answers 0 either way, as the others' `+0x84`
                        // (`0x3A5628`) does.
                        if matches!(s.kind, Kind::Transition) {
                            if h == name_hash("end") {
                                s.drawn = false;
                                screen.elements[0].set(flag::VISIBLE, false);
                            } else if h == name_hash("start") {
                                s.drawn = true;
                                screen.elements[0].set(flag::VISIBLE, true);
                            }
                        }
                        // `fe_custom_event` (`0x1A0800`): `whitefade` is the
                        // transition's message 1.
                        if h == name_hash("whitefade") {
                            self.core.ops.push(Op::Transition(1));
                        }
                    }
                }
            }
            s.screens[k] = screen;
        }
    }

    /// A screen of the `.LUI` loaded for the state (`ui_screen_load`),
    /// its objects told to the state (`+0x94`), with its thread 0 played
    /// when asked.
    fn load(&self, ctx: &Ctx, s: &mut State, name: &str, play: bool) {
        let Some(data) = ctx.lui.screen(name) else { return };
        let mut screen = Screen::new(ctx, &data);
        for k in 1..screen.elements.len() {
            self.object_made(ctx, &mut s.kind, &mut screen, k);
        }
        if play {
            screen.play(0, false);
        }
        s.screens.push(screen);
    }

    /// The setup (`+0x24`). A state set up again starts from new screens
    /// (the engine would add them to its old ones; on this path that only
    /// happens after a choice the port hasn't).
    fn setup(&mut self, ctx: &Ctx, s: &mut State) {
        s.screens.clear();
        let kind = s.kind.clone();
        match kind {
            // `fe_background_setup` (`0x194560`).
            Kind::Background => self.load(ctx, s, "snowanim", true),
            // `fe_transition_setup` (`0x1945C0`): both screens, no thread.
            Kind::Transition => {
                self.load(ctx, s, "transition", false);
                self.load(ctx, s, "whitefade", false);
            }
            // `fe_title_setup` (`0x1947B0`): the counter cleared, `06title`
            // with its thread, the music's screen 0.
            Kind::Title { .. } => {
                s.kind = Kind::Title { ticks: 0 };
                self.load(ctx, s, "06title", true);
                self.core.music_screens.push(0);
            }
            // `fe_bonus_setup` (`0x195510`): `146Bonusmat` with its thread 0.
            Kind::Bonus => self.load(ctx, s, "146Bonusmat", true),
            // `0x1D2428`: no screen; the player made and `fe_movie_play`.
            Kind::Video(v) => {
                self.core.video_ended = false;
                self.core.requests.push(Request::Video(v.file.clone()));
            }
            // `fe_mainmenu_setup` (`0x194AE0`): `07main_men`; the rules
            // cleared; the online subsystems shut (none here); the music's
            // screen 1; the pads present counted.
            Kind::MainMenu { .. } => {
                s.kind = Kind::MainMenu { chosen: false, misc: 0, pads: self.core.pads };
                self.core.setup.rules = Rules::default();
                self.core.music_screens.push(1);
                self.load(ctx, s, "07main_men", true);
            }
            // `fe_rules_setup` (`0x191970`): `11my_rules` with its thread;
            // the rules offered by the event's type, none greyed, the rules
            // cleared; the rows shown from the first; `Menu` made to wrap
            // round over the rules (`0x39B2B0`) on the first, the help the
            // first rule's; each row's list box made to run across, and the
            // rows past the last hidden and passed over.
            Kind::Rules { .. } => {
                self.load(ctx, s, "11my_rules", true);
                let list = rule_list(self.core.setup.event_type);
                s.kind = Kind::Rules { list, greyed: [0; 15] };
                self.core.setup.rules = Rules::default();
                let rules = self.core.setup.rules;
                let Some(mut screen) = s.screens.first().cloned() else { return };
                rules_show(ctx, &mut screen, list, &rules, &[0; 15], 0);
                if let Some(m) = screen.find_name("Menu") {
                    screen.elements[m].set(flag::WRAP, true);
                    screen.menu_set_count(m, list.len() as u8);
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    screen.menu_select(ctx, &mut owner, m, 0);
                    if let (Some(k), Some(&first)) = (screen.find_name("rule help"), list.first()) {
                        screen.set_text_key(k, name_hash(RULE_HELP[usize::from(first)]));
                    }
                }
                for i in 0..ROWS {
                    if let Some(k) = screen.find_name(&format!("{}b", row_name(i))) {
                        screen.elements[k].set(flag::DOWN, false);
                    }
                    if let Some(k) = screen.find_name(&row_name(i).to_string())
                        && list.len() <= i
                    {
                        screen.set_drawn(k, false);
                        screen.elements[k].set(flag::SKIP, true);
                    }
                }
                s.screens[0] = screen;
            }
            // `fe_brag_setup` (`0x192DB8`): `65bragrights` with its thread
            // 0 (its objects kept as they are made), then the rows by the
            // event's type (`crate::brag`).
            Kind::Brag(_) => {
                self.load(ctx, s, "65bragrights", true);
                let rules = self.core.setup.rules;
                if let (Kind::Brag(b), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
                    b.setup(ctx, screen, self.core.setup.event_type, &rules);
                }
            }
            // `fe_eventselect_setup` (`0x1866C8`): `Map` (`+0x40`) and
            // `femap_template`, each with its thread 0; the map's mode
            // gp−0xB5C = 0; the map object's setup (`0x200748`). As `Map` is
            // made, `SP_PeakList` is put on Peak 1 (`0x200A18`, the state's
            // `+0x94`).
            Kind::EventSelect { .. } => {
                self.load(ctx, s, "Map", true);
                self.load(ctx, s, "femap_template", true);
                self.core.map.mode = 0;
                let Some(mut screen) = s.screens.first().cloned() else { return };
                if let Some(k) = screen.find_name("SP_PeakList") {
                    let item = Map::peak_list_item(&self.core.map, self.core.setup.peak());
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    screen.menu_select(ctx, &mut owner, k, item);
                }
                // The player's character's career (`player_peak_locked`,
                // the first used slot's character).
                let career = self.core.careers[usize::from(self.core.setup.characters[0]).min(9)];
                let map = Map::new(ctx, &mut screen, &mut self.core.map, &career, &mut self.core.textures);
                s.kind = Kind::EventSelect { map: Some(Box::new(map)) };
                {
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    owner.map_do(ctx, &mut screen, |_, _, _, _| 0);
                }
                s.screens[0] = screen;
            }
            // `fe_charselect_setup` (`0x1811B8`): `08sel_char`; the camera
            // and the player's rider view (`crate::rider_view`; the anim to
            // start is the constructor's `+0x54`, `fe_charselect_new`, so
            // only on the first setup: a select set up again after the
            // options goes on with its anim).
            Kind::CharSelect { player } => {
                self.load(ctx, s, "08sel_char", true);
                self.core.views.select_setup(player, s.made);
            }
            // `0x199278`: `12equ_char` with its thread 0; the rider view's
            // layer, anim and pose, the camera, the music's screen 2.
            Kind::CharEquip(e) => {
                let player = e.player;
                self.load(ctx, s, "12equ_char", true);
                self.core.views.equip_setup(player);
                self.core.music_screens.push(2);
            }
            // `fe_lodge_setup` (`0x1F37D8`): `28lodge` with its thread 0;
            // the slot's cheat character (`+0x48`); Return to Game's next
            // option (`0x441714`, option 7) shut; the music's screen 1; no
            // question asked.
            Kind::Lodge { .. } => {
                // `fe_lodge_new` (`0x1F3748`, as the state is made): player
                // 0's pads, and the lodge's own, slot 0's pad alone
                // (`newplayer_pad`, `fe_custom_set_pads(…, 0, 1 << pad)`).
                self.core.player_pads[0] = 1 << (self.core.setup.pads[0] & 7);
                s.kind = Kind::Lodge { answered: false, asking: 0x12, yes: false };
                self.load(ctx, s, "28lodge", true);
                self.core.music_screens.push(1);
            }
            // `fe_buyattrib_setup` (`0x1F4878`): `33buyattribs` with its
            // thread 0, the cost, the money and the stats shown; the music's
            // screen 3.
            Kind::BuyAttrib(_) => {
                self.load(ctx, s, "33buyattribs", true);
                self.core.music_screens.push(3);
                if let (Kind::BuyAttrib(b), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
                    b.money = self.core.wardrobe.money_of(b.character);
                    b.setup(screen);
                }
            }
            // `fe_lodgerider_setup` (`0x1F4098`): `155rider_details_conquer`
            // with its thread 0; whether the character owns an extra
            // character (`0x157810`). The character setup's (`0x182998`
            // through `0x182930`): `154rider_details`, the rider's name.
            Kind::RiderDetail { player, lodge, .. } => {
                let c = self.core.setup.characters[usize::from(player)].min(9);
                s.kind = Kind::RiderDetail { player, lodge, cheats: self.core.cheats[usize::from(c)] };
                self.load(ctx, s, if lodge { "155rider_details_conquer" } else { "154rider_details" }, true);
                let name = self.core.names.get(usize::from(c)).cloned().unwrap_or_default();
                if let Some(screen) = s.screens.first_mut()
                    && let Some(k) = screen.find_name("rider name")
                {
                    screen.set_text_raw(k, &name);
                }
                // `0x183318`: the rider view as the setup's
                // (`fe_charsetup_show_rider`) and the music's screen 1; the
                // lodge's (`0x1F4098`) neither.
                if !lodge {
                    let c = self.core.setup.characters[usize::from(player)];
                    self.core.views.setup_show(player, i32::from(c));
                    self.core.music_screens.push(1);
                }
            }
            // The rooms' setups (`0x1D4CA8`, `0x1D29D8`, `0x1D38D8`,
            // `0x1D43B0`): their screens with their threads 0 (the rewards
            // room's then the music's screen 6, the mountain room's 7); the
            // mountain room's numbers.
            Kind::RewardsRoom { .. } => {
                self.load(ctx, s, "128rewardsroom", true);
                self.core.music_screens.push(6);
            }
            Kind::Mountain(_) => {
                self.load(ctx, s, "125mountainroom", true);
                self.core.music_screens.push(7);
                if let (Kind::Mountain(m), Some(screen)) = (&s.kind, s.screens.first_mut()) {
                    m.setup(screen);
                }
            }
            Kind::PeakRoom(_) => self.load(ctx, s, "126peakroom", true),
            Kind::TrophyRoom(_) => self.load(ctx, s, "127trophyroom", true),
            // `0x1CB1E8`: `Fullkeyboard` with its thread 0.
            Kind::Keyboard(..) => self.load(ctx, s, "Fullkeyboard", true),
            // `fe_audioopt_setup` (`0x196180`) in the front end: `140audio`
            // with its thread 0, the music's screen 4; the boxes and values
            // as the objects are made.
            Kind::Audio { player, may_edit, .. } => {
                self.load(ctx, s, "140audio", true);
                self.core.music_screens.push(4);
                let c = self.core.setup.characters[usize::from(player).min(1)].min(9);
                let r = &self.core.records[usize::from(c)];
                if let Some(screen) = s.screens.first_mut() {
                    let opts = AudioOptions::setup_fe(ctx, screen, r.radio_mode, r.playlist, may_edit);
                    s.kind = Kind::Audio { opts: Box::new(opts), player, may_edit };
                }
            }
            // `0x182490`: `131cheat_char` with its thread 0.
            Kind::CheatChar(_) => self.load(ctx, s, "131cheat_char", true),
            // `fe_options_setup` (`0x188870`): `18options` with its thread
            // 0; `+0x48` 0, `+0x4C` 1.
            Kind::Options(_) => {
                s.kind = Kind::Options(crate::options::Options::default());
                self.load(ctx, s, "18options", true);
            }
            // `0x1D1C50`: `130rewardposter` with its thread 0; `Menu`'s
            // `+0x90` bit 3 set; its picture asked for.
            Kind::Preview(..) => {
                if let Kind::Preview(p, _) = &mut s.kind {
                    self.core.picture_sizes.remove(&crate::gallery::PREVIEW_TEXTURE);
                    self.core.pictures.append(&mut p.pictures);
                }
                self.load(ctx, s, "130rewardposter", true);
                if let Some(screen) = s.screens.first_mut()
                    && let Some(m) = screen.find_name("Menu")
                    && let ui::Data::Menu(menu) = &mut screen.elements[m].data
                {
                    menu.flags |= 8;
                }
            }
            // `fe_optgame_setup` (`0x188F98`): `19game_opt` with its thread 0,
            // the rows.
            Kind::OptGame => {
                self.load(ctx, s, "19game_opt", true);
                let mut screen = std::mem::take(&mut s.screens[0]);
                let word = self.core.options;
                {
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    crate::optscreens::game_setup(ctx, &mut screen, &mut owner, word);
                }
                s.screens[0] = screen;
            }
            // `0x18A2D0`: `141advsettings` with its thread 0, filled.
            Kind::OptSound => {
                self.load(ctx, s, "141advsettings", true);
                let word = self.core.options;
                if let Some(screen) = s.screens.first_mut() {
                    crate::optscreens::sound_setup(ctx, screen, word);
                }
            }
            // `0x18C160`: `21hud_opt` with its thread 0, filled (`0x18C4B0`).
            Kind::OptHud => {
                self.load(ctx, s, "21hud_opt", true);
                let mut screen = std::mem::take(&mut s.screens[0]);
                let word = self.core.options;
                {
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    crate::optscreens::hud_fill(ctx, &mut screen, &mut owner, word);
                }
                s.screens[0] = screen;
            }
            // `0x18C6D8`: `22control` with its thread 0, the boxes.
            Kind::OptControl(_) => {
                self.load(ctx, s, "22control", true);
                let controls = self.core.controls;
                if let (Kind::OptControl(c), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
                    *c = crate::optscreens::Control::setup(ctx, screen, &controls);
                }
            }
            // `0x1DEA68`: `111resetopts` with its thread 0; the save
            // question's text (`fe_options_child_news`'s 0x15).
            Kind::ResetOpts { save, .. } => {
                self.load(ctx, s, "111resetopts", true);
                if save
                    && let Some(screen) = s.screens.first_mut()
                    && let Some(k) = screen.find_name("reset text")
                {
                    screen.set_text_key(k, name_hash("kT_FESaveOptionsQuesPS2"));
                }
            }
            // `fe_gallery_setup` (`0x1CF0F8`): `129 rewardgallery` with its
            // thread 0.
            Kind::Gallery(_) => self.load(ctx, s, "129 rewardgallery", true),
            // `0x184A20`: `66ut_btnmap` with its thread 0; the costs and the
            // buttons' help hidden; the music's screen 5.
            Kind::UberTricks(u) => {
                self.load(ctx, s, "66ut_btnmap", true);
                self.core.music_screens.push(5);
                if let (Kind::UberTricks(u), Some(screen)) = (&s.kind, s.screens.first_mut()) {
                    u.setup(screen);
                }
                // The rider view on the slot's character, the camera.
                let c = self.core.setup.characters[usize::from(u.player.min(1))];
                self.core.views.uber_setup(u.player, i32::from(c));
            }
            // `fe_radio_setup` (`0x196DE8`): `16radio` with its thread 0,
            // `Menu0000` over the songs.
            Kind::Radio(_) => {
                self.load(ctx, s, "16radio", true);
                if let (Kind::Radio(r), Some(screen)) = (&s.kind, s.screens.first_mut()) {
                    r.setup(screen);
                }
            }
            // `fe_careerstats_setup` (`0x1F5550`): `35car_stat` with its
            // thread 0, the counts and the page's groups; the music's screen
            // 8.
            Kind::CareerStats(_) => {
                self.load(ctx, s, "35car_stat", true);
                self.core.music_screens.push(8);
                if let (Kind::CareerStats(c), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
                    c.setup(screen);
                }
            }
            // `fe_bio_setup` (`0x1908F8`): `14rid_prof` with its thread 0.
            Kind::Bio(_) => {
                self.load(ctx, s, "14rid_prof", true);
                if let (Kind::Bio(b), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
                    let name = self.core.names.get(usize::from(b.character)).cloned().unwrap_or_default();
                    b.setup(ctx, screen, &name);
                }
            }
            // `fe_buypopup_setup` (`0x1CAC78`): `139buy_popup` with its
            // thread 0. The confirm popup's stand-in the same.
            Kind::BuyPopup { .. } => self.load(ctx, s, "139buy_popup", true),
            // `fe_popup_setup` (`0x1C5B40`): `popup` with its thread 0 (`+0x2B8`
            // = 1); laid out as it opens.
            Kind::Popup { .. } => self.load(ctx, s, "popup", true),
            // `0x18D2B8`: `25saveload` with its thread 0.
            Kind::SaveLoad { .. } => self.load(ctx, s, "25saveload", true),
            // `fe_screenpos_setup` (`0x1DEE58`): `24screen_position` with
            // its thread 0 (x and y given as it is made, here).
            Kind::ScreenPos { .. } => self.load(ctx, s, "24screen_position", true),
            // `0x1DEBD8`: `156thx` with its thread 0, `brightps2` shown,
            // `Text0000` `kT_THXBrightness`, the first page.
            Kind::Thx { .. } => {
                self.load(ctx, s, "156thx", true);
                if let Some(screen) = s.screens.first_mut() {
                    if let Some(k) = screen.find_name("brightps2") {
                        screen.set_drawn(k, true);
                    }
                    if let Some(k) = screen.find_name("Text0000") {
                        screen.set_text_key(k, name_hash("kT_THXBrightness"));
                    }
                }
            }
            // `0x185B08`: `26credits` with its thread 0.
            Kind::Credits(_) => {
                self.load(ctx, s, "26credits", true);
                if let Some(screen) = s.screens.first_mut() {
                    crate::credits::Credits::setup(screen);
                }
            }
            // `0x18D8A0`: `120MCselect` with its thread 0, its titles and
            // rows.
            Kind::DeviceSelect(_) => {
                self.load(ctx, s, "120MCselect", true);
                if let (Kind::DeviceSelect(d), Some(screen)) = (&s.kind, s.screens.first_mut()) {
                    d.setup(ctx, screen);
                }
            }
            // `0x18EE00`: `93profile_load` with its thread 0, its titles by
            // the kind.
            Kind::ProfileLoad(_) => {
                self.load(ctx, s, "93profile_load", true);
                if s.screens.is_empty() {
                    return;
                }
                let mut screen = std::mem::take(&mut s.screens[0]);
                let mut kind = std::mem::replace(&mut s.kind, Kind::Background);
                if let Kind::ProfileLoad(p) = &mut kind {
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    p.setup(ctx, &mut screen, &mut owner);
                }
                s.kind = kind;
                s.screens[0] = screen;
            }
            // `fe_charsetup_setup` (`0x182998`): `09set_char`; the rider's
            // name (`fe_charsetup_show_rider`, `0x182E28`); the title in
            // Multiplayer; the four options with their values; the GBA
            // option hidden and passed over; the music's screen 1.
            Kind::CharSetup { player } => {
                self.load(ctx, s, "09set_char", true);
                self.core.music_screens.push(1);
                // The rider view (`fe_charsetup_show_rider`, then hidden and
                // asked for the slot's character).
                let c = self.core.setup.characters[usize::from(player)];
                self.core.views.setup_show(player, i32::from(c));
                let mode = self.core.setup.mode;
                let name = self.core.names.get(usize::from(self.core.setup.characters[usize::from(player)])).cloned().unwrap_or_default();
                let Some(screen) = s.screens.first_mut() else { return };
                if let Some(k) = screen.find_name("rider name") {
                    screen.set_text_raw(k, &name);
                }
                if mode == 2
                    && let Some(k) = screen.find_name("title")
                {
                    let key = if player == 0 { "kT_TITLEPlayer1SetupCharacter" } else { "kT_TITLEPlayer2SetupCharacter" };
                    screen.set_text_key(k, name_hash(key));
                }
                for (value, item) in ["Option_Continue", "Option_Equip", "Option_Rider", "Option_Radio"].iter().enumerate() {
                    if let Some(k) = screen.find_name(item) {
                        screen.elements[k].set(flag::VISIBLE, true);
                        screen.elements[k].value = value as u32;
                    }
                }
                if let Some(k) = screen.find_name("Option_GBA") {
                    screen.elements[k].set(flag::VISIBLE, false);
                    screen.elements[k].set(flag::SKIP, true);
                }
            }
        }
    }

    /// Each object as it is made (`+0x94`).
    fn object_made(&self, ctx: &Ctx, kind: &mut Kind, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        match kind {
            // `0x199490`.
            Kind::CharEquip(e) => e.object_made(ctx, &self.core.wardrobe, screen, k),
            Kind::BuyAttrib(b) => b.object_made(screen, k),
            Kind::BuyPopup { desc, .. } => desc.object_made(screen, k),
            Kind::RewardsRoom { player } => {
                let c = self.core.setup.characters[usize::from(*player).min(1)].min(9);
                rooms::rewards_object(screen, k, &self.core.rooms, &self.core.records[usize::from(c)]);
            }
            Kind::Mountain(m) => m.object_made(ctx, screen, k),
            Kind::CheatChar(c) => c.object_made(ctx, screen, k),
            Kind::Radio(r) => r.object_made(ctx, screen, k),
            Kind::UberTricks(u) => u.object_made(screen, k),
            Kind::Gallery(g) => g.object_made(ctx, screen, k),
            // `0x193688`: the players' slots' characters' full names.
            Kind::Brag(b) => {
                let name = |p: usize| self.core.full_names.get(usize::from(self.core.setup.characters[p])).map_or("", String::as_str);
                b.object_made(ctx, screen, k, [name(0), name(1)]);
            }
            Kind::Preview(p, _) => p.object_made(ctx, screen, k),
            // `fe_options_object` (`0x1888E0`): the items' values.
            Kind::Options(_) => {
                if let Some(v) = crate::options::item_value(h) {
                    screen.elements[k].value = v;
                }
            }
            // `0x1CB310`: `HelpGroup` hidden (shown online only).
            Kind::Keyboard(..) => {
                if h == name_hash("HelpGroup") {
                    screen.set_drawn(k, false);
                }
            }
            Kind::PeakRoom(p) => p.object_made(ctx, screen, k, &self.core.rooms, &self.core.records[usize::from(p.character)]),
            Kind::TrophyRoom(t) => t.object_made(ctx, screen, k, &self.core.rooms, &self.core.records[usize::from(t.character)]),
            // The stand-in: the question alone, `yes` 0 and `no` 1.
            Kind::Popup { .. } => {}
            // `fe_saveload_object` (`0x18D320`): the items' values.
            Kind::SaveLoad { .. } => {
                if let Some(v) = memcard::saveload_value(h) {
                    screen.elements[k].value = v;
                }
            }
            // `fe_lodge_object` (`0x1F3888`): the options' values
            // (`option_0`–`option_5` 0–5, `option_5b` 8, `option_6` 6,
            // `option_7` 7 passed over and hidden); `title_lodge` the peak
            // by the character's last place (0x11–0x12 peak 1, 0x13–0x14
            // peak 2, else peak 3).
            Kind::Lodge { .. } => {
                let values = [("option_0", 0), ("option_1", 1), ("option_2", 2), ("option_3", 3), ("option_4", 4), ("option_5", 5), ("option_5b", 8), ("option_6", 6), ("option_7", 7)];
                if let Some(&(name, v)) = values.iter().find(|(n, _)| name_hash(n) == h) {
                    screen.elements[k].value = v;
                    if name == "option_7" {
                        screen.elements[k].set(flag::SKIP, true);
                        screen.set_drawn(k, false);
                    }
                } else if h == name_hash("title_lodge") {
                    let c = usize::from(self.core.setup.characters[0]).min(9);
                    let key = match self.core.places[c] {
                        0x11 | 0x12 => "kT_TITLELodgePeak1",
                        0x13 | 0x14 => "kT_TITLELodgePeak2",
                        _ => "kT_TITLELodgePeak3",
                    };
                    screen.set_text_key(k, name_hash(key));
                }
            }
            // `fe_lodgerider_object` (`0x1F4260`): `Option_1`–`Option_7`
            // the values 9–15; `rider name` the first used slot's
            // character's first name.
            Kind::RiderDetail { lodge: true, .. } => {
                if let Some(i) = (1..=7u32).find(|i| name_hash(&format!("Option_{i}")) == h) {
                    screen.elements[k].value = i + 8;
                }
            }
            // `0x1949C0`: `tReal`'s value 0.
            Kind::Title { .. } => {
                if h == name_hash("tReal") {
                    screen.elements[k].value = 0;
                }
            }
            // `fe_bonus_object` (`0x195578`): `1`–`3` the trailers 0–2.
            Kind::Bonus => {
                if let Some(v) = ["1", "2", "3"].iter().position(|n| name_hash(n) == h) {
                    screen.elements[k].value = v as u32;
                }
            }
            // `fe_mainmenu_object` (`0x194D50`): each item's value.
            Kind::MainMenu { .. } => {
                let value = [("1conquer", 11), ("2quick play", 9), ("3multi play", 22), ("4bonus material", 5), ("5online", 49)].iter().find(|(n, _)| name_hash(n) == h).map(|&(_, v)| v);
                if let Some(v) = value {
                    screen.elements[k].value = v;
                }
            }
            // `fe_charselect_object` (`0x181690`).
            Kind::CharSelect { player } => {
                let multi = self.core.setup.mode == 2;
                if h == name_hash("names menu") {
                    let e = &mut screen.elements[k];
                    e.flags = (e.flags & !flag::DOWN) | flag::WRAP;
                } else if h == name_hash("titlesel_character") && multi {
                    screen.elements[k].set(flag::VISIBLE, false);
                } else if h == name_hash("titlesel_character_multi") {
                    if multi {
                        let key = if *player == 0 { "kT_TITLEPlayer1SelectCharacter" } else { "kT_TITLEPlayer2SelectCharacter" };
                        if *player <= 1 {
                            screen.set_text_key(k, name_hash(key));
                        }
                    } else {
                        screen.elements[k].set(flag::VISIBLE, false);
                    }
                } else if let Some(i) = (0..10u8).find(|i| name_hash(&i.to_string()) == h) {
                    // The items `0`–`9`: the character's first name, its
                    // menu index the value, hidden until focused.
                    let name = self.core.names.get(usize::from(MENU_ORDER[usize::from(i)])).cloned().unwrap_or_default();
                    screen.set_text_raw(k, &name);
                    screen.elements[k].value = u32::from(i);
                    screen.elements[k].set(flag::VISIBLE, false);
                }
            }
            _ => {}
        }
    }

    /// The transition in (`+0x3C`): done or not.
    fn transition_in(&mut self, ctx: &Ctx, s: &mut State) -> bool {
        // `fe_audioopt_transition_in` (`0x1962E0`): entering again, the
        // playlist's parts hidden without one; not done.
        if let (Kind::Audio { opts, .. }, Some(screen)) = (&s.kind, s.screens.first_mut()) {
            return opts.transition_in(screen, s.again);
        }
        // `0x184C28`: entering again, the rows; not done.
        if let (Kind::UberTricks(u), Some(screen)) = (&s.kind, s.screens.first_mut()) {
            if s.again {
                u.fill(ctx, screen);
            }
            return false;
        }
        // `0x1F5608`: entering again, the highlights; not done.
        if let (Kind::CareerStats(c), Some(screen)) = (&s.kind, s.screens.first_mut()) {
            if s.again {
                c.fill_highlights(ctx, screen);
            }
            return false;
        }
        // `0x196F88`: entering again, the arrows, buttons and help; not done.
        if let (Kind::Radio(r), Some(screen)) = (&s.kind, s.screens.first_mut()) {
            return r.transition_in(screen, s.again);
        }
        // `fe_popup_trans_in` (`0x1C5C78`): laid out the first time, the box
        // growing; done once grown.
        if let (Kind::Popup { desc, buttons, open, .. }, Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
            let d = popup_desc(ctx, desc, *buttons);
            return open.transition_in(ctx, screen, &d, s.again);
        }
        // The movie player's (`0x1E0068`): done.
        if matches!(s.kind, Kind::Video(_)) {
            return true;
        }
        // `fe_keyboard_trans_in` (`0x1CD390`): set up the first time; done.
        if let (Kind::Keyboard(kb, ..), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
            if s.again {
                kb.transition_in(ctx, screen, self.core.usb_caps);
            }
            return true;
        }
        match &s.kind {
            // `fe_title_transition_in` (`0x194830`): once the boot's wait
            // has run out, `Menu0000` active and `tReal` shown.
            Kind::Title { .. } => {
                if self.core.title_wait != 0 {
                    self.core.title_wait -= 1;
                    if self.core.title_wait != 0 {
                        return false;
                    }
                }
                let Some(mut screen) = s.screens.first().cloned() else { return true };
                if let Some(k) = screen.find_name("Menu0000") {
                    let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                    screen.activate(ctx, &mut owner, k, true);
                }
                if let Some(k) = screen.find_name("tReal") {
                    screen.elements[k].set(flag::VISIBLE, true);
                }
                s.screens[0] = screen;
                true
            }
            // `fe_charselect_transition_in` (`0x181318`): the stats of the
            // slot's character, on entering again; not done (the screen's
            // thread says when).
            Kind::CharSelect { player } => {
                if s.again {
                    let c = self.core.setup.characters[usize::from(*player)];
                    if let Some(screen) = s.screens.first_mut() {
                        self.core.show_stats(screen, c);
                        self.core.views.set_character(*player, i32::from(c), false);
                    }
                }
                false
            }
            // `fe_buyattrib_transition_in` (`0x1F4A18`): entering again, the
            // bars; not done.
            Kind::BuyAttrib(b) => {
                if s.again
                    && let Some(screen) = s.screens.first_mut()
                {
                    b.show_bars(screen);
                }
                false
            }
            // `0x186798` (`0x200AB8`): entering again, the level shown and
            // filled; not done (the screen's thread says when).
            Kind::EventSelect { .. } => {
                let again = s.again;
                self.map_screen(ctx, s, |m, ctx, sc, g| {
                    m.transition_in(ctx, sc, g, again);
                    0
                });
                false
            }
            // `0x3A5600`: not done.
            _ => false,
        }
    }

    /// The map's routine on the `Map` screen (the state's first).
    fn map_screen(&mut self, ctx: &Ctx, s: &mut State, f: impl FnOnce(&mut Map, &Ctx, &mut Screen, &mut eventselect::Globals) -> u32) -> u32 {
        let Some(mut screen) = s.screens.first().cloned() else { return 0 };
        let r = FeOwner { core: &mut self.core, kind: &mut s.kind }.map_do(ctx, &mut screen, f);
        s.screens[0] = screen;
        r
    }

    /// The start (`+0x34`).
    fn start(&mut self, ctx: &Ctx, s: &mut State) {
        let Some(mut screen) = s.screens.first().cloned() else { return };
        {
            let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
            match owner.kind {
                // `fe_charselect_start` (`0x181378`): the menu on the
                // slot's character; then the rider view asked for the
                // table's first character (Zoe: the code reads
                // `0x440B68`'s first byte whatever index it found), its
                // preview off, the pose.
                Kind::CharSelect { player } => {
                    let player = *player;
                    let c = owner.core.setup.characters[usize::from(player)];
                    if let (Some(i), Some(m)) = (MENU_ORDER.iter().position(|&x| x == c), screen.find_name("Menu")) {
                        screen.menu_select(ctx, &mut owner, m, i as u8);
                    }
                    owner.core.views.select_start(player, i32::from(MENU_ORDER[0]));
                }
                // `0x1993D8`: the shop's start, the rows filled and the
                // first selected (`fe_state_start_restore_menu` after it
                // finds no `Menu`).
                Kind::CharEquip(_) => {
                    let select = match &mut *owner.kind {
                        Kind::CharEquip(e) => {
                            owner.core.shop_view(e.player, e.buy);
                            let select = e.start(ctx, &owner.core.wardrobe, &mut screen);
                            owner.core.shop_try(e, &mut screen);
                            select
                        }
                        _ => None,
                    };
                    if let (Some(i), Some(m)) = (select, screen.find_name("MnuGroups")) {
                        screen.menu_select(ctx, &mut owner, m, i);
                    }
                }
                // `fe_state_start_restore_menu` (`0x186588`): `Menu` on the
                // item it was on last time.
                Kind::Title { .. } | Kind::MainMenu { .. } | Kind::CharSetup { .. } | Kind::Lodge { .. } | Kind::RiderDetail { lodge: true, .. } | Kind::RewardsRoom { .. } | Kind::Mountain(_) | Kind::Bio(_) | Kind::CheatChar(_) | Kind::Audio { .. } | Kind::Options(_) | Kind::OptControl(_) | Kind::SaveLoad { .. } => {
                    // `fe_audioopt_start` (`0x1963B0`) before the menu.
                    if let Kind::Audio { opts, .. } = &*owner.kind {
                        opts.start(&mut screen);
                    }
                    // `0x1D2AD8`: the mountain room's markers first.
                    if let Kind::Mountain(m) = &*owner.kind {
                        m.markers(ctx, &mut screen, &owner.core.rooms, &owner.core.records[usize::from(m.character)]);
                    }
                    let at = owner.core.memory[owner.kind.id() as usize];
                    if let Some(m) = screen.find_name("Menu") {
                        screen.menu_select(ctx, &mut owner, m, at);
                    }
                }
                // `0x184C50`: the grabs' side, `MenuMain` active, `MenuTrick`
                // not (no menu memory).
                Kind::UberTricks(_) => crate::ubertricks::UberTricks::start(ctx, &mut screen, &mut owner),
                // `0x1F5630`: the menu as it was (`fe_state_start_restore_menu`,
                // no `Menu` here), then the page.
                Kind::CareerStats(_) => {
                    let act = match &mut *owner.kind {
                        Kind::CareerStats(c) => {
                            let page = c.page;
                            c.set_page(ctx, &mut screen, page)
                        }
                        _ => Vec::new(),
                    };
                    for (k, on) in act {
                        screen.activate(ctx, &mut owner, k, on);
                    }
                }
                // `fe_gallery_start` (`0x1CF1B0`, no menu memory): the page
                // and the help; its icons to upload.
                Kind::Gallery(g) => {
                    g.start(ctx, &mut screen);
                    owner.core.pictures.append(&mut g.pictures);
                }
                // `0x1CD338`: the cursor held inside the text, placed.
                Kind::Keyboard(kb, ..) => kb.start(ctx, &mut screen),
                // `0x185C10`: the scroll's strings (its menu memory finds
                // no `Menu`).
                Kind::Credits(_) => crate::credits::Credits::start(ctx, &mut screen),
                // `fe_riderdetail_start` (`0x183440`): `Option_1`–`Option_5`
                // the values 5–9, then the menu as it was.
                Kind::RiderDetail { .. } => {
                    for i in 1..=5u32 {
                        if let Some(k) = screen.find_name(&format!("Option_{i}")) {
                            screen.elements[k].value = i + 4;
                        }
                    }
                    let at = owner.core.memory[owner.kind.id() as usize];
                    if let Some(m) = screen.find_name("Menu") {
                        screen.menu_select(ctx, &mut owner, m, at);
                    }
                }
                _ => {}
            }
            // `uistate_start` (`0x39E010`): the first screen's root active.
            screen.activate(ctx, &mut owner, 0, true);
            // The popup's start (`0x1C5BD0`, in place of `uistate_start`'s
            // own): the texts opaque, the menu on its highlighted button
            // (the confirm popup's `+0xCC`, set as it is made) and active.
            if let Kind::Popup { highlight, buttons, .. } = &*owner.kind {
                let (at, buttons) = (*highlight, *buttons);
                popup_start(ctx, &mut screen, &mut owner, at, buttons);
            }
            // The memory card base's start (`0x1D9860`): `text box message`
            // hidden.
            if matches!(owner.kind, Kind::DeviceSelect(_) | Kind::ProfileLoad(_))
                && let Some(k) = screen.find_name("text box message")
            {
                screen.set_drawn(k, false);
            }
            // `0x1935A0`: after it, the waiting thread and the colours.
            if let Kind::Brag(b) = &*owner.kind {
                b.start(&mut screen);
            }
            // `0x196F38`: after `fe_state_start_restore_menu` (which finds
            // no `Menu` in `16radio`), the rows from the first.
            if let Kind::Radio(r) = &mut *owner.kind {
                r.start(ctx, &mut screen);
            }
            // `fe_buyattrib_start` (`0x1F4A40`): `AttribMenu` active after
            // the menu restored (it has no `Menu`).
            if matches!(owner.kind, Kind::BuyAttrib(_))
                && let Some(m) = screen.find_name("AttribMenu")
            {
                screen.activate(ctx, &mut owner, m, true);
            }
            // `0x1867B8`: after it, the map's start (`0x200B08`): the level
            // shown, its menu the only one active.
            if matches!(owner.kind, Kind::EventSelect { .. }) {
                owner.map_do(ctx, &mut screen, |m, ctx, sc, g| {
                    m.start(ctx, sc, g);
                    0
                });
            }
        }
        s.screens[0] = screen;
    }

    /// The end (`+0x5C`, `fe_state_end_save_menu` `0x186618`): the item
    /// `Menu` is on kept for the state's id.
    fn end(&mut self, s: &State) {
        if !matches!(s.kind, Kind::Title { .. } | Kind::MainMenu { .. } | Kind::CharSelect { .. } | Kind::CharSetup { .. } | Kind::Rules { .. } | Kind::Lodge { .. } | Kind::BuyAttrib(_) | Kind::RiderDetail { .. } | Kind::RewardsRoom { .. } | Kind::Mountain(_) | Kind::PeakRoom(_) | Kind::TrophyRoom(_) | Kind::Bio(_) | Kind::CheatChar(_) | Kind::Audio { .. } | Kind::Options(_) | Kind::SaveLoad { .. }) {
            return;
        }
        let Some(screen) = s.screens.first() else { return };
        if let Some(m) = screen.find_name("Menu")
            && let ui::Data::Menu(menu) = &screen.elements[m].data
        {
            self.core.memory[s.kind.id() as usize] = menu.selected;
        }
    }

    /// The memory card base's update (`fe_memcard_update`, `0x1D8E28`):
    /// the input when no dialog or keyboard is up (none when run under its
    /// dialog, `0x1CA570`), then the state's own (`crate::memcard`).
    fn memcard_update(&mut self, ctx: &Ctx, s: &mut State, input: Option<&ui::Input>) {
        let free = memcard_base(&mut s.kind).is_some_and(|b| !b.dialog && !b.keyboard);
        if let Some(input) = input
            && free
        {
            self.input(ctx, s, input);
        }
        if s.screens.is_empty() {
            return;
        }
        let mut screen = std::mem::take(&mut s.screens[0]);
        let mut kind = std::mem::replace(&mut s.kind, Kind::Background);
        let card = self.core.card.clone();
        let outs = {
            let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
            match &mut kind {
                Kind::DeviceSelect(d) => d.update(ctx, &mut screen, &mut owner, &card),
                Kind::ProfileLoad(p) => p.update(ctx, &mut screen, &mut owner, &card),
                _ => Vec::new(),
            }
        };
        s.kind = kind;
        s.screens[0] = screen;
        let from = s.kind.clone();
        self.core.memcard_outs(ctx, &from, outs);
    }

    /// The update (`+0x64`).
    fn update(&mut self, ctx: &Ctx, s: &mut State, input: &ui::Input) {
        // `0x1D3168`, `0x1D47A8`: the rooms' pictures polled before the
        // input (asked for, then in the tick after).
        match &mut s.kind {
            Kind::Mountain(m) => {
                if let Some(screen) = s.screens.first_mut() {
                    m.update(screen);
                }
                self.core.pictures.append(&mut m.pictures);
            }
            Kind::TrophyRoom(t) => {
                if let Some(screen) = s.screens.first_mut() {
                    t.update(screen, &self.core.records[usize::from(t.character)]);
                }
                self.core.pictures.append(&mut t.pictures);
            }
            // `0x1D1FF8`: the picture polled.
            Kind::Preview(p, _) => {
                if let Some(screen) = s.screens.first_mut() {
                    let size = self.core.picture_sizes.get(&crate::gallery::PREVIEW_TEXTURE).copied();
                    p.update(screen, size);
                }
            }
            _ => {}
        }
        // `fe_screenpos_update` (`0x1DF098`, in place of the input): Cross
        // keeps the offsets (sound 6), Triangle drops them (sound 3), either
        // closes it; left and right move x by one, up y up by one, down
        // down, each playing its `hl …` thread; pushed past ±20 (x) or ±30
        // (y; ±20 in NTSC-U's, `0x1DF050` there, `docs/releases.md`) sound
        // 4, held there; the offsets given the graphics manager.
        if let Kind::ScreenPos { x, y, kept } = &mut s.kind {
            let mut thread = None;
            if input.next || input.previous {
                *kept = input.next;
                self.core.sounds.push(if input.next { 6 } else { 3 });
                s.destroy = true;
                self.core.ops.push(Op::CloseTop);
            } else if input.dirs[2] {
                *x -= 1;
                thread = Some("hl left");
            } else if input.dirs[3] {
                *x += 1;
                thread = Some("hl right");
            } else if input.dirs[0] {
                *y += 1;
                thread = Some("hl up");
            } else if input.dirs[1] {
                *y -= 1;
                thread = Some("hl down");
            }
            if let (Some(t), Some(screen)) = (thread, s.screens.first_mut())
                && let Some(f) = screen.labelled(t)
            {
                screen.play(f, true);
            }
            let high = if ssx3_formats::release::current().is_ntsc() { 20 } else { 30 };
            if !(-20..=20).contains(x) || !(-high..=high).contains(y) {
                self.core.sounds.push(4);
            }
            *x = (*x).clamp(-20, 20);
            *y = (*y).clamp(-high, high);
            if thread.is_some() {
                self.core.requests.push(Request::ScreenPosition { x: *x as i8, y: *y as i8, kept: false });
            }
            return;
        }
        // `fe_movie_update` (`0x1D24F0`): the player stepped
        // (`movie_player_tick`, the game's, while [`Frontend::video_playing`]),
        // then with a stop asked (`+0x27C`; `+0x278`, which would hold it, is
        // never set) or the movie ended (the player's end status),
        // `fe_movie_finish` (`0x1D2680`): the music resumed, `+0x27C`
        // cleared and the top closed (`uistack_close_top(…, 1)`); the input
        // after it either way.
        if let Kind::Video(v) = &mut s.kind
            && (v.stop || self.core.video_ended)
        {
            v.stop = false;
            self.core.requests.push(Request::VideoEnd);
            s.destroy = true;
            self.core.ops.push(Op::CloseTop);
        }
        // `0x186428`: the credits' scroll moved before the input.
        if let Kind::Credits(c) = &mut s.kind {
            c.update();
        }
        // `fe_memcard_update` (`0x1D8E28`).
        if matches!(s.kind, Kind::DeviceSelect(_) | Kind::ProfileLoad(_)) {
            self.memcard_update(ctx, s, Some(input));
            return;
        }
        // `0x193370`: the bragging rights read each pad themselves.
        if matches!(s.kind, Kind::Brag(_)) {
            self.brag_input(ctx, s);
            return;
        }
        // `uistate_input` (`0x39E060`) for each of pads 0 and 1 in turn: a
        // button on a pad the state listens to (its `+0x15`, a bit a pad,
        // [`Core::pad_mask`]) goes to the state, with that pad as its
        // `+0x14`, and the first pad heard ends the input.
        // Before it, the rider views' poses: `fe_charselect_update`
        // (`0x181490`) and `fe_ubertrick_update` (`0x184CD0`).
        match &s.kind {
            Kind::CharSelect { player } => self.core.views.select_update(*player),
            Kind::UberTricks(u) => self.core.views.uber_update(u.player),
            _ => {}
        }
        match (self.core.pad_mask(&s.kind), self.core.pad_inputs) {
            (Some(listens), Some(pads)) => {
                if let Some(p) = (0..2u8).find(|&p| listens >> p & 1 != 0 && pads[usize::from(p)] != ui::Input::default()) {
                    self.core.input_pad = Some(p);
                    self.input(ctx, s, &pads[usize::from(p)]);
                    self.core.input_pad = None;
                }
            }
            _ => self.input(ctx, s, input),
        }
        // After it: the character setup's and its rider details' view
        // (`fe_charsetup_update` `0x182CA8`, `0x183638`: `0x182F30`), the
        // shop's (`fe_charequip_update` `0x199970`: `0x19C020`).
        match &s.kind {
            Kind::CharSetup { player } | Kind::RiderDetail { player, lodge: false, .. } => self.core.views.setup_update(*player),
            Kind::CharEquip(e) => self.core.views.equip_update(e.player),
            _ => {}
        }
        match &mut s.kind {
            // `fe_title_update` (`0x1948E0`): the counter rises a tick and a
            // button on either pad resets it; at 0x709 it resets and asks
            // for the intro movie (bit 4).
            Kind::Title { ticks } => {
                *ticks += 1;
                if *ticks < ATTRACT_TICKS {
                    if self.core.any_button {
                        *ticks = 0;
                    }
                } else {
                    *ticks = 0;
                    self.core.requests.push(Request::Movie(4));
                }
            }
            // `0x194E08`: the pads counted again.
            Kind::MainMenu { pads, .. } => *pads = self.core.pads,
            // `fe_optcontrol_update` (`0x18D090`): the test rumbles.
            Kind::OptControl(c) => c.update(),
            // `fe_saveload_predraw` (`0x18D3F8`, before each draw).
            Kind::SaveLoad { .. } => {
                if let Some(screen) = s.screens.first_mut() {
                    memcard::saveload_predraw(screen, self.core.in_lodge);
                }
            }
            // `0x199970`.
            Kind::CharEquip(e) => {
                let shown = self.core.views.views[usize::from(e.player.min(1))].shown;
                if let Some(screen) = s.screens.first_mut() {
                    e.update(&self.core.wardrobe, screen, shown);
                }
                self.core.pictures.append(&mut e.pictures);
            }
            // `fe_lodgerider_predraw` (`0x1F43C8`, before each draw):
            // Cheat Characters greyed out while the character owns none.
            Kind::RiderDetail { lodge: true, cheats: false, .. } => {
                if let Some(screen) = s.screens.first_mut()
                    && let Some(k) = screen.find_name("Option_3")
                {
                    grey_out(screen, k);
                }
            }
            // `fe_riderdetail_predraw` (`0x1835C0`): the character setup's
            // cheat character (`Option_2`) the same (`+0x50`, from
            // `fe_riderdetail_setup` `0x183318`).
            Kind::RiderDetail { lodge: false, cheats: false, .. } => {
                if let Some(screen) = s.screens.first_mut()
                    && let Some(k) = screen.find_name("Option_2")
                {
                    grey_out(screen, k);
                }
            }
            _ => {}
        }
        // `0x186A48`: the map's `0x202870`.
        if matches!(s.kind, Kind::EventSelect { .. }) {
            self.map_screen(ctx, s, |m, _, sc, g| {
                m.update(sc, g);
                0
            });
        }
        // `fe_mainmenu_predraw` (`0x194C28`, before each draw): Multiplayer
        // greyed with fewer than two pads (else, running, enabled at full
        // alpha); Online greyed while the network isn't there (never).
        if let Kind::MainMenu { pads, .. } = s.kind
            && let Some(screen) = s.screens.first_mut()
        {
            if let Some(k) = screen.find_name("3multi play") {
                if pads < 2 {
                    grey_out(screen, k);
                } else {
                    screen.elements[k].set(flag::SKIP, false);
                    screen.elements[k].argb[0] = 1.0;
                }
            }
            if let Some(k) = screen.find_name("5online") {
                match &self.core.online {
                    // The `online` mod's: live, its words the room's state.
                    Some(words) => {
                        let e = &mut screen.elements[k];
                        if let Data::Text(t) = &e.data
                            && t.key != 0
                        {
                            self.core.online_key = Some(t.key);
                        }
                        e.set(flag::SKIP, false);
                        e.argb[0] = 1.0;
                        let now: String = match &screen.elements[k].data {
                            Data::Text(t) => t.lines.iter().map(|l| String::from_utf16_lossy(l)).collect::<Vec<_>>().join("\n"),
                            _ => String::new(),
                        };
                        if now != *words {
                            screen.set_text_raw(k, words);
                        }
                    }
                    None => {
                        if let Some(key) = self.core.online_key.take() {
                            screen.set_text_key(k, key);
                        }
                        grey_out(screen, k);
                    }
                }
            }
        }
    }

    /// The bragging rights' update (`0x193370`, in place of `uistate_input`):
    /// for each player (one online) the input object set to the slot's pad
    /// (`0x147318`); with a button on it (`+0x144`), a column not confirmed
    /// gives it to its menu (`+0x7C`), a confirmed one takes Triangle
    /// (`+0x34`) to open it again (`Brag::reopen`, the menu on its first
    /// row).
    fn brag_input(&mut self, ctx: &Ctx, s: &mut State) {
        let pads = self.core.pad_inputs.unwrap_or_default();
        for p in 0..2 {
            let input = &pads[usize::from(self.core.setup.pads[p].min(1))];
            if *input == ui::Input::default() {
                continue;
            }
            let Kind::Brag(b) = &mut s.kind else { return };
            let Some(mut screen) = s.screens.first().cloned() else { return };
            let (done, menu) = (b.columns[p].done, b.columns[p].menu);
            if done {
                if input.previous {
                    b.reopen(&mut screen, p);
                    if let Some(m) = menu {
                        let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                        screen.menu_select(ctx, &mut owner, m, 0);
                    }
                }
            } else if let Some(m) = menu {
                let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                if let Some(sound) = ui::element_input(ctx, &mut screen, &mut owner, m, input)
                    && sound != 0
                {
                    self.core.sounds.push(sound);
                }
            }
            s.screens[0] = screen;
        }
    }

    /// `uistate_input` (`0x39E060`): with a button, each screen's root in
    /// turn until one takes it.
    fn input(&mut self, ctx: &Ctx, s: &mut State, input: &ui::Input) {
        if *input == ui::Input::default() {
            return;
        }
        // The character select's and the shop's `+0x44` (`fe_charselect_input`
        // `0x1814C0`, `fe_charequip_input` `0x199A70`): the rider view's
        // turn, zoom and height; when one was given the screens don't hear
        // the input (their `+0x4C` is the base's, which does nothing).
        // The movie player's `+0x44` (`fe_movie_input`, `0x1D2560`): with
        // the skip allowed (`+0x270`, which `fe_movie_new` sets 1 for every
        // movie), Cross or Triangle (`UINext`, `UIPrevious`) asks it to stop
        // (`+0x27C`), which its next update honours.
        if let Kind::Video(v) = &mut s.kind {
            if input.next || input.previous {
                v.stop = true;
            }
            return;
        }
        let took = match &s.kind {
            Kind::CharSelect { player } => self.core.views.select_input(*player, &input.cam),
            Kind::CharEquip(e) => self.core.views.equip_input(e.player, e.buy && !self.core.shop.preview, &input.cam),
            _ => false,
        };
        if took {
            return;
        }
        // The keyboard's `+0x44` (`fe_keyboard_input`) takes every button.
        if let (Kind::Keyboard(kb, ..), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
            let (sound, done) = kb.input(ctx, screen, input);
            self.core.sounds.extend(sound);
            if let keyboard::Done::Close(_) = done {
                // `uistack_close_top(…, 1)`; the parent's `+0x9C(0, 0x0D or
                // 0x0E)`, which the rider details pass over.
                s.phase = 6;
                s.destroy = true;
            }
            return;
        }
        // The reward viewer's `+0x44` (`fe_preview_input`, `0x1D2038`):
        // Triangle closes it (sound 3, `uistack_close_top(…, 1)`).
        if let (Kind::Preview(p, _), Some(screen)) = (&s.kind, s.screens.first_mut())
            && p.input(screen, input)
        {
            self.core.sounds.push(3);
            s.phase = 6;
            s.destroy = true;
            return;
        }
        // The gallery's `+0x44` (`fe_gallery_input`, `0x1CF2B8`).
        if let (Kind::Gallery(g), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
            let (sound, out) = g.input(ctx, screen, input);
            self.core.pictures.append(&mut g.pictures);
            self.core.sounds.extend(sound);
            let kind = g.kind;
            // The buy popup's and the viewer's pads: the gallery's player's
            // (`fe_buypopup_new` `0x1CABF0`, `fe_preview_new` `0x1D1AE8`:
            // `fe_custom_pads` of the `+0x44` their maker passes).
            let pads = self.core.custom_pads(g.player);
            match out {
                crate::gallery::GalleryOut::Buy(desc) => self.core.ops.push(Op::Child(Kind::BuyPopup { desc, yes: false, pads })),
                // `fe_gallery_view` (`0x1D0440`): a video (kind 6) the movie
                // player as a child with the record's file (`+0x04`) and no
                // separate audio (`fe_movie_set_file(…, file, 0)`); kinds
                // 3–5 and 7 the reward viewer as a child.
                crate::gallery::GalleryOut::View(index) => match g.list.get(index) {
                    Some(r) if kind == 6 => self.core.ops.push(Op::Child(Kind::Video(Box::new(Video::new(&r.file))))),
                    Some(r) if kind != 6 && (3..=7).contains(&kind) => {
                        let p = crate::gallery::Preview::new(kind, r.clone());
                        self.core.ops.push(Op::Child(Kind::Preview(Box::new(p), pads)));
                    }
                    _ => self.core.requests.push(Request::ViewReward { kind, index }),
                },
                crate::gallery::GalleryOut::Back => {
                    let from = s.kind.clone();
                    let next = self.core.flow_back(&from);
                    self.core.go(next);
                }
                crate::gallery::GalleryOut::None => {}
            }
            if sound.is_some() {
                return;
            }
        }
        // `fe_careerstats_input` (`0x1F5710`): the pages and the scrolls.
        if let (Kind::CareerStats(c), Some(screen)) = (&mut s.kind, s.screens.first_mut()) {
            let (sound, took, act) = c.input(ctx, screen, input);
            self.core.sounds.extend(sound);
            let mut screen = std::mem::take(&mut s.screens[0]);
            {
                let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                for (k, on) in act {
                    screen.activate(ctx, &mut owner, k, on);
                }
            }
            s.screens[0] = screen;
            if took {
                return;
            }
        }
        // The video calibration's `+0x44` (`fe_thx_input`, `0x1DECB0`): it
        // takes every button; Cross shows the bars (`brightps2` hidden,
        // `barsps2` shown, `Text0000` `kT_THXBars`, `Text0001` hidden), or
        // on the bars closes it (phase 7, destroyed); sound 6 either way.
        if let Kind::Thx { bars } = &mut s.kind {
            if input.next {
                if *bars {
                    s.phase = 7;
                    s.destroy = true;
                } else if let Some(screen) = s.screens.first_mut() {
                    for (n, on) in [("brightps2", false), ("barsps2", true), ("Text0001", false)] {
                        if let Some(k) = screen.find_name(n) {
                            screen.set_drawn(k, on);
                        }
                    }
                    if let Some(k) = screen.find_name("Text0000") {
                        screen.set_text_key(k, name_hash("kT_THXBars"));
                    }
                    *bars = true;
                }
                self.core.sounds.push(6);
            }
            return;
        }
        // The credits' `+0x44` (`0x186458`): up and down the speed.
        if let Kind::Credits(c) = &mut s.kind
            && c.input(input.dirs[0], input.dirs[1])
        {
            return;
        }
        // The memory card base's `+0x44` (`0x1D8C98`): left and right the
        // card's port.
        if let Some(screen) = s.screens.first_mut()
            && let Some(b) = memcard_base(&mut s.kind)
            && b.input(screen, input.dirs[2], input.dirs[3])
        {
            return;
        }
        // The state's `+0x44` first: the mountain room's pass takes every
        // button while it is up (`0x1D2EE8`).
        if let (Kind::Mountain(m), Some(screen)) = (&s.kind, s.screens.first_mut())
            && let Some(sound) = m.before_input(screen, input.previous)
        {
            self.core.sounds.extend(sound);
            return;
        }
        for k in 0..s.screens.len() {
            let mut screen = std::mem::take(&mut s.screens[k]);
            let took = {
                let mut owner = FeOwner { core: &mut self.core, kind: &mut s.kind };
                ui::element_input(ctx, &mut screen, &mut owner, 0, input)
            };
            s.screens[k] = screen;
            if let Some(sound) = took {
                if sound != 0 {
                    self.core.sounds.push(sound);
                }
                break;
            }
        }
        // `fe_buyattrib_after_input` (`0x1F4C78`): Left and Right on the
        // stat selected.
        if let (Kind::BuyAttrib(b), Some(screen)) = (&mut s.kind, s.screens.first_mut())
            && let lodge::Done::Sound(n) = b.after_input(screen, input.dirs[2], input.dirs[3])
        {
            self.core.sounds.push(n);
        }
        // `+0x4C` after any button (`0x186A08`: the map's `0x2027B8`, which
        // asks the input for Up and Down, `+0x8C` and `+0x94`).
        if matches!(s.kind, Kind::EventSelect { .. }) {
            let up_down = input.dirs[0] || input.dirs[1];
            self.map_screen(ctx, s, |m, ctx, sc, g| {
                m.after_input(ctx, sc, g, up_down);
                0
            });
        }
    }
}

/// The memory card base of a state on it.
fn memcard_base(kind: &mut Kind) -> Option<&mut memcard::Base> {
    match kind {
        Kind::DeviceSelect(d) => Some(&mut d.base),
        Kind::ProfileLoad(p) => Some(&mut p.base),
        _ => None,
    }
}

/// The confirm popup's description (`fe_confirmpopup_describe`): its
/// message, and Yes and No, one button relabelled Continue (`+0xD4`), or
/// none.
fn popup_desc(ctx: &Ctx, desc: &BuyDesc, buttons: memcard::Buttons) -> crate::popup::Desc {
    let message = match &desc.question {
        lodge::Text::Raw(s) => s.clone(),
        lodge::Text::Key(k) => ctx.strings.get(name_hash(k)).unwrap_or("").to_string(),
    };
    let labels = match buttons {
        memcard::Buttons::None => Vec::new(),
        memcard::Buttons::Continue => vec!["kT_CMNContinue"],
        memcard::Buttons::YesNo => vec!["kT_CMNYes", "kT_CMNNo"],
    };
    crate::popup::Desc { message, labels }
}

/// The popup's start (`0x1C5BD0`): the texts opaque, `Menu0000` on the
/// default button's item (`crate::popup::default_item`: the description's
/// `+0xAC`, which the confirm popup's `+0xCC` sets, plus 1, item 0 being
/// the text field's pair) and active, then its items coloured (the
/// popup's `+0xA4` asked 5).
fn popup_start(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn Owner, default: u8, buttons: memcard::Buttons) {
    crate::popup::start(screen);
    if let Some(m) = screen.find_name("Menu0000") {
        screen.menu_select(ctx, owner, m, crate::popup::default_item(i32::from(default), buttons.count()));
        screen.activate(ctx, owner, m, true);
        crate::popup::answer(screen, m, 5);
    }
}

/// A memory card dialog's confirm popup.
fn popup_of(d: &memcard::Dialog) -> Kind {
    Kind::Popup { desc: Box::new(BuyDesc::message(&d.message)), buttons: d.buttons, highlight: d.highlight, drive: d.drive, open: Box::default() }
}

/// A confirm popup's stand-in for a question (Yes, No, Yes first).
fn confirm(key: &'static str) -> Kind {
    Kind::Popup { desc: Box::new(BuyDesc::question(key)), buttons: memcard::Buttons::YesNo, highlight: 0, drive: false, open: Box::default() }
}

/// `fe_item_grey_out` (`0x1944D0`): passed over, its alpha at most 0.5.
fn grey_out(screen: &mut Screen, k: usize) {
    let e = &mut screen.elements[k];
    e.set(flag::SKIP, true);
    if e.argb[0] > 0.5 {
        e.argb[0] = 0.5;
    }
}

/// The bonus material's trailers (`0x440D28`, by the item's value).
pub const BONUS_TRAILERS: [&str; 3] = [r"data\movies\nfsxsell.mpc", r"data\movies\nflxsell.mpc", r"data\movies\st3xsell.mpc"];

/// `cFEStateVideoPlayer` (0x280 bytes, `fe_movie_new` `0x1D2338`): `+0x48`
/// the file (`fe_movie_set_file`), `+0x27C` a stop asked. Its pads are
/// every pad (`+0x15` left 0xF), its skip (`+0x270`) always allowed and its
/// hold (`+0x278`) never set; its draw (`0x1D24B0`) the picture, then its
/// screens (none: the setup loads no screen).
#[derive(Debug, Clone)]
pub struct Video {
    pub file: String,
    stop: bool,
}

impl Video {
    fn new(file: &str) -> Video {
        Video { file: file.to_string(), stop: false }
    }
}

/// Where the flow goes (`fe_flow_next`, `fe_flow_back`).
enum Next {
    State(Kind),
    /// `cPreGameLoadScreen`.
    Game,
    Unported(&'static str),
    Nothing,
}

impl Core {
    /// The pads a state listens to (its `+0x15`: `uistate_new` leaves 0xF,
    /// every pad, and these constructors set it). The character select
    /// (`fe_charselect_new` `0x181100`) every pad no earlier player took;
    /// a player's own states that player's pads (`fe_custom_pads`
    /// `0x1A1D08` of the slot they're made for): the character setup
    /// (`0x182930`), the rider details (`0x1832A8`), the uber tricks
    /// (`0x183B08`), the bio (`0x190890`), the audio options (`0x196028`),
    /// the radio (`0x196BC8`), the shop (`0x198DF0`), the gallery
    /// (`0x1CEEE8`), the rooms (`0x1D26C0`, `0x1D37C8`, `0x1D42B0`,
    /// `0x1D4C10`), the cheat character select (`0x182290`); the rules
    /// (`0x191398`), the lodge (`0x1F3748`) and its attributes
    /// (`fe_buyattrib_new` `0x1F4770`) player 0's; the buy popup
    /// (`0x1CABF0`) and the reward viewer (`0x1D1AE8`) their maker's
    /// player's; the profile screen (`0x18ECD8`) and the keyboard
    /// (`0x1CB078`) the pads they are made with. None: every pad (0xF; the
    /// main menu's too, whose only `1 << pad` state, the multiplayer mode
    /// popup, never opens).
    fn pad_mask(&self, kind: &Kind) -> Option<u8> {
        let pads = |player: u8| self.player_pads[usize::from(player).min(1)];
        Some(match kind {
            Kind::CharSelect { player } => !self.player_pads[..usize::from(*player).min(2)].iter().fold(0, |m, &p| m | p),
            Kind::CharSetup { player } | Kind::RiderDetail { player, .. } | Kind::RewardsRoom { player } | Kind::Audio { player, .. } => pads(*player),
            Kind::UberTricks(u) => pads(u.player),
            Kind::Bio(b) => pads(b.player),
            Kind::Radio(r) => pads(r.player),
            Kind::CharEquip(e) => pads(e.player),
            Kind::Gallery(g) => pads(g.player),
            Kind::Mountain(m) => pads(m.player),
            Kind::PeakRoom(p) => pads(p.player),
            Kind::TrophyRoom(t) => pads(t.player),
            Kind::CheatChar(c) => pads(c.player),
            Kind::Rules { .. } | Kind::Lodge { .. } | Kind::BuyAttrib(_) => pads(0),
            Kind::ProfileLoad(p) => p.pads,
            Kind::BuyPopup { pads, .. } | Kind::Keyboard(_, _, pads) | Kind::Preview(_, pads) => *pads,
            _ => return None,
        })
    }

    /// The shop's rider view as its flavour starts:
    /// `fe_charequip_start_equip` (`0x19A270`) shows it at home;
    /// `_start_buy` (`0x19A340`) hides it (`0x19E570(view, 0)` at
    /// `0x19A3CC`), the item's picture shown instead.
    /// With `shop-preview`, buying shows the view as equipping does.
    fn shop_view(&mut self, player: u8, buy: bool) {
        if buy && !self.shop.preview {
            self.views.show(player, false);
        } else {
            self.views.equip_start(player);
        }
        if !buy {
            self.shop_untry(player);
        }
    }

    /// `shop-preview`: buying, the view dressed in the record's outfit with
    /// the focused item put on (on a folder, the outfit alone).
    fn shop_try(&mut self, e: &mut charequip::Equip, screen: &mut Screen) {
        e.no_picture = self.shop.preview;
        if !(e.buy && self.shop.preview) {
            return;
        }
        if let Some(k) = screen.find_name("largeshape") {
            screen.set_drawn(k, false);
        }
        let trial = e.trial(&self.wardrobe, screen);
        self.views.redress(e.player, &mut self.outfits, trial.as_ref().unwrap_or(&self.wardrobe));
        self.shop_tried = true;
    }

    /// The view dressed back from the record after a try-on.
    fn shop_untry(&mut self, player: u8) {
        if std::mem::take(&mut self.shop_tried) {
            self.views.redress(player, &mut self.outfits, &self.wardrobe);
        }
    }

    /// `fe_custom_pads` (`0x1A1D08`): the pads player `player` chose with.
    fn custom_pads(&self, player: u8) -> u8 {
        self.player_pads[usize::from(player).min(1)]
    }

    /// `fe_flow_next` (`0x1A0868`) on this path: the state to show next by
    /// the state's id and the choice.
    fn flow_next(&mut self, from: &Kind, choice: u32) -> Next {
        match from {
            Kind::Title { .. } => match choice {
                // The transition's message 0, the main menu's memory
                // cleared, the main menu.
                0 => {
                    self.ops.push(Op::Transition(0));
                    self.memory[id::MAIN_MENU as usize] = 0;
                    Next::State(Kind::MainMenu { chosen: false, misc: 0, pads: self.pads })
                }
                // The debug front end (`cPreFELoadScreen`).
                1 => Next::Unported("the debug front end"),
                _ => {
                    self.memory[id::MAIN_MENU as usize] = 0;
                    Next::State(Kind::MainMenu { chosen: false, misc: 0, pads: self.pads })
                }
            },
            Kind::MainMenu { .. } => match choice {
                5 => Next::State(Kind::Bonus),
                9 | 11 | 22 => {
                    self.setup.online = false;
                    Next::State(Kind::CharSelect { player: 0 })
                }
                49 => {
                    self.setup.online = true;
                    Next::Unported("online (cFEStateNetConfig)")
                }
                c => {
                    self.setup.circuit = c != 0;
                    Next::State(Kind::CharSelect { player: 0 })
                }
            },
            Kind::CharSelect { player } => {
                if self.setup.online {
                    return Next::State(Kind::CharSetup { player: 0 });
                }
                match self.setup.mode {
                    // World Circuit: free ride (kind 4, type 12) from the
                    // character's last place (its record's `+0x27C`,
                    // `0x146D98`), or Happiness (14) on a new career (its
                    // `+0x000`); NewRace's gp−0x1F38 = 1, committed;
                    // gp−0x1714 = 1; and the game starts (PreGameLoad).
                    0 => {
                        let c = usize::from(self.setup.characters[usize::from(*player)]).min(9);
                        self.setup.kind = 4;
                        self.setup.event_type = 12;
                        self.setup.event = self.last_places[c].unwrap_or(14);
                        Next::Game
                    }
                    1 => Next::State(Kind::CharSetup { player: 0 }),
                    2 => Next::State(Kind::CharSetup { player: *player }),
                    _ => Next::Nothing,
                }
            }
            Kind::CharSetup { player } => match choice {
                0 => {
                    if self.setup.online {
                        return Next::Unported("the online main menu");
                    }
                    if self.setup.circuit && *player == 1 {
                        return Next::Unported("the multiplayer circuit (cFEStateMPCircuit)");
                    }
                    match self.setup.mode {
                        // The event select (gp−0xB4C = 1, gp−0xB5C = gp−0xB58
                        // = 0).
                        0 | 1 => self.event_select(),
                        2 if *player == 0 => Next::State(Kind::CharSelect { player: 1 }),
                        2 if !self.setup.circuit => self.event_select(),
                        2 => Next::Unported("the multiplayer circuit (cFEStateMPCircuit)"),
                        _ => Next::Nothing,
                    }
                }
                // The outfit shop, equipping (`fe_charequip_new(…, player,
                // 0, 0)`): the slot's character.
                1 => {
                    let c = self.setup.characters[usize::from(*player)].min(9);
                    let place = self.places[usize::from(c)];
                    self.views.equip_new(*player, i32::from(c));
                    Next::State(Kind::CharEquip(Box::new(charequip::Equip::new(*player, c, false, false, place, &mut self.wardrobe))))
                }
                2 => Next::State(Kind::RiderDetail { player: *player, lodge: false, cheats: false }),
                // The audio options (`fe_audioopt_new(…, player, 0)`).
                3 => Next::State(Kind::Audio { opts: Box::default(), player: *player, may_edit: false }),
                _ => Next::Unported("the radio (cFEStateRequestLine)"),
            },
            // 19: Multiplayer's bragging rights, else the rules.
            Kind::EventSelect { .. } => {
                if self.setup.mode == 2 {
                    Next::State(Kind::Brag(Box::default()))
                } else {
                    Next::State(Kind::Rules { list: &[], greyed: [0; 15] })
                }
            }
            // 20: `cPreGameLoadScreen`, the race starts.
            Kind::Rules { .. } | Kind::Brag(_) => Next::Game,
            // 39, the lodge: 0 free ride from the lodge (kind 4, type 12,
            // the event the character's last place, committed: the game
            // starts); 1 and 2 the outfit shop's lodge flavours
            // (`fe_charequip_new(…, 0, 0, 1)` equipping, `(…, 0, 1, 1)`
            // buying); 3 buying attributes; 4 the lodge's rider details; 5
            // the audio options; 6 the title.
            Kind::Lodge { .. } => {
                let c = self.setup.characters[0].min(9);
                let place = self.places[usize::from(c)];
                match choice {
                    0 => {
                        self.setup.kind = 4;
                        self.setup.event_type = 12;
                        self.setup.event = place as u8;
                        Next::Game
                    }
                    1 | 2 => {
                        self.views.equip_new(0, i32::from(c));
                        Next::State(Kind::CharEquip(Box::new(charequip::Equip::new(0, c, choice == 2, true, place, &mut self.wardrobe))))
                    }
                    3 => Next::State(Kind::BuyAttrib(Box::new(BuyAttrib::new(0, c, self.stats[usize::from(c)], self.wardrobe.money_of(c))))),
                    4 => Next::State(Kind::RiderDetail { player: 0, lodge: true, cheats: false }),
                    // The audio options, editing allowed (`(…, 0, 1)`).
                    5 => Next::State(Kind::Audio { opts: Box::default(), player: 0, may_edit: true }),
                    6 => {
                        // gp−0x1718 cleared (this case of `fe_flow_next`
                        // stores 0 there, `0x1A13AC`).
                        self.in_lodge = false;
                        Next::State(Kind::Title { ticks: 0 })
                    }
                    _ => Next::Nothing,
                }
            }
            // 40, the lodge's rider details: 9 the rewards room, 10 the
            // mountain room, 12 the uber tricks, 13 the career stats, 15 the
            // bio; 13, the character setup's: 5 the rewards room, 7 the
            // uber tricks, 9 the bio.
            Kind::RiderDetail { lodge, player, .. } => match (lodge, choice) {
                (true, 9) | (false, 5) => Next::State(Kind::RewardsRoom { player: *player }),
                (true, 10) => {
                    let c = self.setup.characters[usize::from(*player).min(1)].min(9);
                    let m = rooms::Mountain::new(*player, c, &self.stats[usize::from(c)], &self.rooms, &self.records[usize::from(c)]);
                    Next::State(Kind::Mountain(Box::new(m)))
                }
                // The uber tricks (`fe_ubertrick_new(…, slot)`).
                (true, 12) | (false, 7) => {
                    let c = self.setup.characters[usize::from(*player).min(1)].min(9);
                    let u = crate::ubertricks::UberTricks::new(*player, c, self.records[usize::from(c)].tricks, self.wardrobe.money_of(c), self.setup.mode, self.uber.clone());
                    Next::State(Kind::UberTricks(Box::new(u)))
                }
                // The career stats (`fe_careerstats_new`, `0x1F54F8`).
                (true, 13) => {
                    let c = self.setup.characters[usize::from(*player).min(1)].min(9);
                    let stats = self.records[usize::from(c)].stats.clone();
                    Next::State(Kind::CareerStats(Box::new(crate::careerstats::CareerStats::new(*player, c, stats, self.combos.clone()))))
                }
                (true, 15) | (false, 9) => {
                    let c = self.setup.characters[usize::from(*player).min(1)].min(9);
                    Next::State(Kind::Bio(Box::new(rooms::Bio { player: *player, character: c, page: 0 })))
                }
                (false, _) => Next::Unported("the radio (cFEStateRequestLine)"),
                _ => Next::Nothing,
            },
            // 43, the mountain room: the peak room for the peak chosen.
            Kind::Mountain(m) => Next::State(Kind::PeakRoom(Box::new(rooms::PeakRoom { player: m.player, character: m.character, peak: choice as usize }))),
            // 44, the peak room: the trophy room for (peak << 16 | path).
            Kind::PeakRoom(p) => Next::State(Kind::TrophyRoom(Box::new(rooms::TrophyRoom::new(p.player, p.character, (choice >> 16) as usize, (choice & 0xFFFF) as usize, &self.rooms)))),
            // 24, the options: their screens by the item's value.
            Kind::Options(_) => match choice {
                0x1C => Next::State(Kind::OptGame),
                0x1D => Next::State(Kind::OptSound),
                0x1E => Next::State(Kind::OptHud),
                0x1F => Next::State(Kind::OptControl(crate::optscreens::Control::default())),
                // The save and load screen, `+0x0C` 24.
                0x20 => {
                    self.flow_from = id::OPTIONS;
                    Next::State(Kind::SaveLoad { pad: 0, yes: false })
                }
                // 34: the options saved (the device select, `(…, 2, 1)`),
                // `+0x0C` 34.
                0x22 => {
                    self.flow_from = 0x22;
                    Next::State(Kind::DeviceSelect(Box::new(memcard::Select::new(memcard::Bind::Settings, true))))
                }
                0x24 => Next::State(Kind::Credits(crate::credits::Credits::default())),
                _ => Next::Nothing,
            },
            // 32 (and 37, 38): 0 the options saved, 1 a replay loaded, 2
            // the options loaded (the device select, `0x18D828(…, kind,
            // save, 0)`); else the profile screen (`fe_profileload_new(…,
            // choice >> 8, choice & 0xFF)`).
            Kind::SaveLoad { .. } => match choice {
                0 => Next::State(Kind::DeviceSelect(Box::new(memcard::Select::new(memcard::Bind::Settings, true)))),
                1 => Next::State(Kind::DeviceSelect(Box::new(memcard::Select::new(memcard::Bind::Replay, false)))),
                2 => Next::State(Kind::DeviceSelect(Box::new(memcard::Select::new(memcard::Bind::Settings, false)))),
                c => Next::State(self.profile_load((c >> 8) as u8, (c & 0xFF) as u8)),
            },
            // 46, the rewards room: the reward galleries by kind (3 posters,
            // 4 cards, 5 art, 6 videos, 7 figures, 8 extra characters).
            // (`fe_gallery_<kind>_new(…, caller's slot, gp−0x1718)`.)
            Kind::RewardsRoom { player } => {
                if !(3..=8).contains(&choice) {
                    return Next::Nothing;
                }
                let c = self.setup.characters[usize::from(*player).min(1)].min(9);
                let place = self.in_lodge.then_some(self.places[usize::from(c)]);
                let owned = self.records[usize::from(c)].items[choice as usize - 3].clone();
                let g = crate::gallery::Gallery::new(*player, c, choice, self.wardrobe.money_of(c), place, &self.rooms.names, owned);
                Next::State(Kind::Gallery(Box::new(g)))
            }
            _ => Next::Nothing,
        }
    }

    /// `fe_profileload_new(…, kind, pads)`: NewPlayer's slots' pads
    /// (`0x147318`) are 0 and 1; two slots in Multiplayer.
    fn profile_load(&self, kind: u8, pads: u8) -> Kind {
        Kind::ProfileLoad(Box::new(memcard::ProfileLoad::new(kind, pads, [0, 1], self.setup.mode == 2)))
    }

    /// Square on the main menu, the character select, the character setup
    /// or the rules (their event 7): `fe_options_new(…, 1)` (the menu
    /// memory for 24 cleared), made waiting (phase 1) and pushed over them
    /// (`uistack_push`).
    fn push_options(&mut self) {
        self.memory[id::OPTIONS as usize] = 0;
        self.ops.push(Op::Push(Kind::Options(crate::options::Options::default())));
    }

    /// The event select from the character setup: Peak 1 (gp−0xB4C = 1),
    /// the front end's map (gp−0xB5C = 0), not come back to (gp−0xB58 =
    /// 0).
    fn event_select(&mut self) -> Next {
        self.map.peak = 1;
        self.map.mode = 0;
        self.map.back = false;
        Next::State(Kind::EventSelect { map: None })
    }

    /// `fe_flow_back` (`0x1A16F8`) on this path.
    fn flow_back(&mut self, from: &Kind) -> Next {
        match from {
            Kind::MainMenu { .. } => Next::State(Kind::Title { ticks: 0 }),
            // 5, 11 and 22: the main menu.
            Kind::Bonus => Next::State(Kind::MainMenu { chosen: false, misc: 0, pads: self.pads }),
            Kind::CharSelect { player } => {
                if self.setup.online {
                    return Next::Unported("the online main menu");
                }
                match self.setup.mode {
                    0 | 1 => Next::State(Kind::MainMenu { chosen: false, misc: 0, pads: self.pads }),
                    2 if *player == 1 => Next::State(Kind::CharSetup { player: 0 }),
                    2 => Next::State(Kind::MainMenu { chosen: false, misc: 0, pads: self.pads }),
                    _ => Next::Nothing,
                }
            }
            Kind::CharSetup { player } => Next::State(Kind::CharSelect { player: *player }),
            // 14: the character setup, or the lodge in the lodge; 41 and 40
            // the lodge; 13 the character setup.
            Kind::CharEquip(e) if e.lodge => Next::State(Kind::Lodge { answered: false, asking: 0, yes: false }),
            Kind::CharEquip(e) => Next::State(Kind::CharSetup { player: e.player }),
            Kind::BuyAttrib(_) | Kind::RiderDetail { lodge: true, .. } => Next::State(Kind::Lodge { answered: false, asking: 0, yes: false }),
            Kind::RiderDetail { player, .. } => Next::State(Kind::CharSetup { player: *player }),
            // 46: the rider details (the lodge's in the lodge); 43: the
            // character setup (in the lodge its rider details); 44: the
            // mountain room; 45: the peak room.
            Kind::RewardsRoom { player } => Next::State(Kind::RiderDetail { player: *player, lodge: self.in_lodge, cheats: false }),
            // 16: the character setup, the lodge in the lodge.
            Kind::Audio { player, .. } => {
                if self.in_lodge {
                    Next::State(Kind::Lodge { answered: false, asking: 0, yes: false })
                } else {
                    Next::State(Kind::CharSetup { player: *player })
                }
            }
            // 15: the rider details (the lodge's in the lodge).
            Kind::Bio(b) => Next::State(Kind::RiderDetail { player: b.player, lodge: self.in_lodge, cheats: false }),
            // 0x2F: the rewards room.
            Kind::Gallery(g) => Next::State(Kind::RewardsRoom { player: g.player }),
            // 18: the rider details (the lodge's in the lodge).
            Kind::UberTricks(u) => Next::State(Kind::RiderDetail { player: u.player, lodge: self.in_lodge, cheats: false }),
            Kind::CareerStats(c) => Next::State(Kind::RiderDetail { player: c.player, lodge: self.in_lodge, cheats: false }),
            // 28–32, 36–38: the options.
            Kind::OptGame | Kind::OptSound | Kind::OptHud | Kind::OptControl(_) | Kind::SaveLoad { .. } | Kind::Credits(_) => Next::State(Kind::Options(crate::options::Options::default())),
            // 33: 1 a replay's playback (the game starts), 2 online; 0 the
            // options when `+0x0C` is 34, else the save screen.
            Kind::DeviceSelect(d) => match d.back_choice {
                // The game's load then watches the replay (gp−0x1EC8, state
                // 16): `cPreGameLoadScreen` with the replay's set-up.
                1 => Next::Game,
                2 => Next::Unported("online (the SSX World state)"),
                _ if self.flow_from == 0x22 => Next::State(Kind::Options(crate::options::Options::default())),
                _ => Next::State(Kind::SaveLoad { pad: 0, yes: false }),
            },
            // 35 by `+0x0C`: 24 the save screen, 9 the character select, 39
            // the lodge.
            Kind::ProfileLoad(_) => match self.flow_from {
                24 => Next::State(Kind::SaveLoad { pad: 0, yes: false }),
                9 => Next::State(Kind::CharSelect { player: 0 }),
                39 => Next::State(Kind::Lodge { answered: false, asking: 0, yes: false }),
                _ => Next::Nothing,
            },
            Kind::Mountain(m) => {
                if self.in_lodge {
                    Next::State(Kind::RiderDetail { player: 0, lodge: true, cheats: false })
                } else {
                    Next::State(Kind::CharSetup { player: m.player })
                }
            }
            Kind::PeakRoom(p) => {
                let m = rooms::Mountain::new(p.player, p.character, &self.stats[usize::from(p.character)], &self.rooms, &self.records[usize::from(p.character)]);
                Next::State(Kind::Mountain(Box::new(m)))
            }
            Kind::TrophyRoom(t) => Next::State(Kind::PeakRoom(Box::new(rooms::PeakRoom { player: t.player, character: t.character, peak: t.peak }))),
            // 39: the title.
            Kind::Lodge { .. } => Next::State(Kind::Title { ticks: 0 }),
            // 19: the character setup (player 1's in Multiplayer).
            Kind::EventSelect { .. } => Next::State(Kind::CharSetup { player: u8::from(self.setup.mode == 2) }),
            // 20: the event select, come back to (gp−0xB58 = 1, gp−0xB5C =
            // 0).
            Kind::Rules { .. } | Kind::Brag(_) => {
                self.map.back = true;
                self.map.mode = 0;
                Next::State(Kind::EventSelect { map: None })
            }
            _ => Next::Nothing,
        }
    }

    /// A memory card state's asks (`crate::memcard::Out`).
    fn memcard_outs(&mut self, ctx: &Ctx, from: &Kind, outs: Vec<memcard::Out>) {
        for o in outs {
            match o {
                memcard::Out::Dialog(d) => self.ops.push(Op::Child(popup_of(&d))),
                memcard::Out::Redescribe(d) => self.ops.push(Op::Redescribe(d)),
                memcard::Out::CloseDialog => self.ops.push(Op::CloseTop),
                memcard::Out::Job(j) => self.requests.push(Request::Card(j)),
                // The profile's name (`fe_keyboard_new(…, parent, 0, pads)`
                // with `kT_KEYUserName` its static text), the state's
                // player's.
                memcard::Out::Keyboard(name) => {
                    let (player, pads) = if let Kind::ProfileLoad(p) = from { (p.player, p.pads) } else { (0, 0xF) };
                    let label = ctx.strings.get(name_hash("kT_KEYUserName")).unwrap_or("");
                    self.ops.push(Op::Child(Kind::Keyboard(Box::new(Keyboard::profile_name(&name, label)), player, pads)));
                }
                memcard::Out::Finish(choice) => match from {
                    // `fe_profileload_finish` (`0x18FB28`) by `+0x27C`: 1
                    // free ride (kind 4, type 12, profile 0's character's
                    // last place; gp−0x1F38 = 1; committed; the game
                    // starts); 2 the title (gp−0x1718 cleared); 0 the
                    // flow's back.
                    Kind::ProfileLoad(_) if choice == 1 => {
                        let c = self.setup.characters[0].min(9);
                        self.setup.kind = 4;
                        self.setup.event_type = 12;
                        self.setup.event = self.places[usize::from(c)] as u8;
                        self.go(Next::Game);
                    }
                    Kind::ProfileLoad(_) if choice == 2 => {
                        self.in_lodge = false;
                        self.ops.push(Op::Replace(Kind::Title { ticks: 0 }));
                    }
                    _ => {
                        let next = self.flow_back(from);
                        self.go(next);
                    }
                },
            }
        }
    }

    /// The flow's answer: a state pushed in place of this one, the game
    /// started, or nothing.
    fn go(&mut self, next: Next) {
        match next {
            Next::State(kind) => self.ops.push(Op::Replace(kind)),
            Next::Game => self.requests.push(Request::StartRace),
            Next::Unported(what) => self.requests.push(Request::Unported(what)),
            Next::Nothing => {}
        }
    }

    /// `fe_charselect_show_stats` (`0x181C40`): for each stat whose text
    /// `NumAttr0`–`6` and bar `0pb`–`6pb` both exist, the text shown with
    /// the stat × 0.2 (`%.1f`) and the bar out of 55 at the stat (at least
    /// 0); `NumAttrOver` the sum, less its remainder by 5, × 1/35, and the
    /// `overall` bar out of 55 at that sum ÷ 7.
    fn show_stats(&self, screen: &mut Screen, character: u8) {
        let stats = self.stats[usize::from(character).min(9)];
        let mut sum = 0;
        for (i, &v) in stats.iter().enumerate() {
            if let (Some(k), Some(bar)) = (screen.find_name(&format!("NumAttr{i}")), screen.find_name(&format!("{i}pb"))) {
                sum += v;
                screen.elements[k].set(flag::VISIBLE, true);
                screen.set_text_raw(k, &format!("{:.1}", f64::from(v as f32 * STAT_SCALE)));
                screen.progress_set_max(bar, STAT_MAX);
                screen.progress_set(bar, v.max(0));
            }
        }
        sum -= sum % 5;
        if let Some(k) = screen.find_name("NumAttrOver") {
            screen.set_text_raw(k, &format!("{:.1}", f64::from(sum as f32 * OVERALL_SCALE)));
        }
        if let Some(k) = screen.find_name("overall") {
            screen.progress_set_max(k, STAT_MAX);
            screen.progress_set(k, sum / 7);
        }
    }
}

/// The rules screen's rows (`11my_rules`: the pairs `0`–`9`, `a`, each a
/// label `<n>t` and a list box `<n>b`).
const ROWS: usize = 11;

/// A row's name: `0`–`9`, then `a` (the setup's count past 9 is the row
/// plus `X`).
fn row_name(i: usize) -> char {
    if i < 10 { (b'0' + i as u8) as char } else { (b'X' + i as u8 - 1) as char }
}

/// The rules offered by the event's type (`fe_rules_setup`): a race and a
/// rival time challenge `0x440C98` and `0x440CB8`; slope style `0x440CA8`;
/// half pipe, big air and rival points gp−0x1A58, −0x1A60, −0x1A50 (the
/// same eight). Any other type offers none.
fn rule_list(event_type: u8) -> &'static [u8] {
    const RACE: [u8; 11] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 14];
    const SLOPE: [u8; 10] = [0, 3, 4, 5, 7, 8, 10, 11, 13, 14];
    const TRICKS: [u8; 8] = [0, 3, 4, 5, 7, 8, 11, 14];
    match event_type {
        0 | 4 => &RACE,
        1 => &SLOPE,
        2 | 3 | 5 => &TRICKS,
        _ => &[],
    }
}

/// Each rule's kind of choices (`0x440C08`): 0 none (Continue), 1 off/on,
/// 4 the head start's seconds.
const RULE_KIND: [u8; 15] = [0, 1, 4, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];

/// Each rule's label (`0x440C18`).
const RULE_LABEL: [&str; 15] = [
    "kT_CMNContinue",
    "kT_11SuperAI",
    "kT_11HeadStart",
    "kT_11StartEventFullBoost",
    "kT_OVRCMNUnlimBoost",
    "kT_11NoBoost",
    "kT_11KOBoostOnly",
    "kT_OVRCMNNoUberTrick",
    "kT_OVRCMNNoUberRail",
    "kT_11NoKnockdowns",
    "kT_11Multipliers",
    "kT_OVRCMNNoPtIcons",
    "kT_11PowerUps",
    "kT_OVRCMNNoCheckpoints",
    "kT_OVRCMNLeakAdren",
];

/// Each rule's help (`0x440C58`), shown in `rule help`.
const RULE_HELP: [&str; 15] = [
    "kT_OVRCMNContinueRules",
    "kT_11HELPSuperAI",
    "kT_11HELPAIHeadstart",
    "kT_11HELPStartFullBst",
    "kT_11HELPUnlimBoost",
    "kT_11HELPNoBoost",
    "kT_11HELPKOBstOnly",
    "kT_11HELPNoUberTrick",
    "kT_11HELPNoUberRail",
    "kT_11HELPNoKO",
    "kT_11HELPNoMult",
    "kT_11HELPNoPtIcon",
    "kT_11HELPNoPowerUp",
    "kT_11HELPNoCheckpoint",
    "kT_11HELPLeakAdren",
];

/// The rules each rule allows beside it (`0x440CC8`): bit `r − 1` for rule
/// `r`; a rule turned on greys the others out and turns them off.
const RULE_ALLOWS: [u32; 15] = [0xFFFF, 0x3FFF, 0x3FFF, 0x3FE7, 0x1FCB, 0x1FD3, 0x3EE7, 0x3FFF, 0x3FFF, 0x3FDF, 0x3FFF, 0x3FFF, 0x3FFF, 0x3FFF, 0x3FE7];

/// `fe_rules_show` (`0x1913F0`): the rows from rule `first` on: each row
/// with both its list box and its label takes the next rule (until they
/// run out): its label, the list box's value the rule and its choices by
/// the rule's kind (off/on 0/1; the head start 10 s, 5 s, 3 s, off, −3 s,
/// −5 s, −10 s); Continue's list box hidden, the others on the rule's
/// value. Then, with `Menu` on Continue, the arrows hidden and the thread
/// `normal`, else the thread `greyedout`; then the greyed rows.
fn rules_show(ctx: &Ctx, screen: &mut Screen, list: &[u8], rules: &Rules, greyed: &[i8; 15], first: u8) {
    for i in 0..ROWS {
        let c = row_name(i);
        let (Some(lb), Some(label)) = (screen.find_name(&format!("{c}b")), screen.find_name(&format!("{c}t"))) else { continue };
        let at = i + usize::from(first);
        let Some(&rule) = list.get(at) else { break };
        screen.set_text_key(label, name_hash(RULE_LABEL[usize::from(rule)]));
        screen.list_clear(lb);
        screen.elements[lb].value = u32::from(rule);
        match RULE_KIND[usize::from(rule)] {
            1 => {
                screen.list_add_key(ctx, lb, name_hash("kT_CMNOff"), 0);
                screen.list_add_key(ctx, lb, name_hash("kT_CMNOn"), 1);
            }
            4 => {
                screen.list_add_raw(lb, "10s", 10);
                screen.list_add_raw(lb, "5s", 5);
                screen.list_add_raw(lb, "3s", 3);
                screen.list_add_key(ctx, lb, name_hash("kT_CMNOff"), 0);
                screen.list_add_raw(lb, "-3s", -3);
                screen.list_add_raw(lb, "-5s", -5);
                screen.list_add_raw(lb, "-10s", -10);
            }
            _ => {}
        }
        if rule == 0 {
            screen.set_drawn(lb, false);
        } else if let Some(n) = screen.list_find(lb, rules.get(rule)) {
            screen.list_select(lb, n);
        }
    }
    let selected = screen.find_name("Menu").and_then(|m| match &screen.elements[m].data {
        ui::Data::Menu(menu) => Some(menu.selected),
        _ => None,
    });
    let on_continue = selected.and_then(|i| list.get(usize::from(i))) == Some(&0);
    let thread = if on_continue {
        for name in ["arrw_left", "arrw_right"] {
            if let Some(k) = screen.find_name(name) {
                screen.set_drawn(k, false);
            }
        }
        "normal"
    } else {
        "greyedout"
    };
    if let Some(f) = screen.labelled(thread) {
        screen.play(f, true);
    }
    rules_grey(screen, list, greyed);
}

/// `0x1924C0`: each shown row's label and list box greyed (drawn in
/// [`ui::GREYED`] and passed over) while its rule is greyed out, else
/// neither.
fn rules_grey(screen: &mut Screen, list: &[u8], greyed: &[i8; 15]) {
    for i in 0..list.len().min(ROWS) {
        let c = row_name(i);
        let (Some(lb), Some(label)) = (screen.find_name(&format!("{c}b")), screen.find_name(&format!("{c}t"))) else { continue };
        let rule = screen.elements[lb].value as usize;
        let on = greyed.get(rule).is_some_and(|&g| g >= 1);
        for k in [label, lb] {
            screen.set_greyed(k, on);
            screen.elements[k].set(flag::SKIP, on);
        }
    }
}

/// `0x1923B8`: a rule changed: turned off, every rule it doesn't allow is
/// greyed out once less (not below 0); turned on (any value but 0), each
/// is greyed out once more and turned off. Then the greyed rows.
fn rules_conflicts(screen: &mut Screen, list: &[u8], rules: &mut Rules, greyed: &mut [i8; 15], rule: u8, value: i32) {
    let allows = RULE_ALLOWS.get(usize::from(rule)).copied().unwrap_or(0) << 1;
    for r in 1..15u8 {
        if allows & (1 << r) != 0 {
            continue;
        }
        let g = &mut greyed[usize::from(r)];
        if value == 0 {
            *g = g.wrapping_sub(1).max(0);
        } else {
            *g = g.wrapping_add(1);
            rules.set(r, 0);
        }
    }
    rules_grey(screen, list, greyed);
}

/// A state answering its screens' menus (`+0x9C`, `+0xA4`).
struct FeOwner<'a> {
    core: &'a mut Core,
    kind: &'a mut Kind,
}

impl FeOwner<'_> {
    /// A routine of the event select's map on its screen, then the
    /// activations it asked for (with this owner, so the menus' focus
    /// events come back to the map) and its sounds.
    fn map_do(&mut self, ctx: &Ctx, screen: &mut Screen, f: impl FnOnce(&mut Map, &Ctx, &mut Screen, &mut eventselect::Globals) -> u32) -> u32 {
        let Kind::EventSelect { map: Some(m) } = &mut *self.kind else { return 0 };
        m.textures = std::mem::take(&mut self.core.textures);
        let r = f(m, ctx, screen, &mut self.core.map);
        self.core.textures = std::mem::take(&mut m.textures);
        let acts = std::mem::take(&mut m.acts);
        self.core.sounds.append(&mut m.sounds);
        if let Some(c) = m.chosen.take() {
            self.core.setup.event = c.event;
            self.core.setup.kind = c.kind;
            self.core.setup.event_type = c.event_type;
        }
        for (k, on) in acts {
            screen.activate(ctx, self, k, on);
        }
        r
    }

    /// `fe_eventselect_event` (`0x186818`): every event to the map
    /// (`0x2018F0`); when it says done on chosen (5) or back (6): online
    /// the state closes (not ported); else the flow's next (with the item's
    /// value) or back, and with a state from it the transition's message 1,
    /// `TransitionOut` played alongside and the state pushed in place.
    fn eventselect_event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) {
        let value = screen.elements[element].value;
        let done = self.map_do(ctx, screen, |m, ctx, sc, g| m.event(ctx, sc, g, element, event));
        if done != 1 || !matches!(event, 5 | 6) {
            return;
        }
        if self.core.setup.online {
            self.core.requests.push(Request::Unported("the online event select's close"));
            return;
        }
        let from = self.kind.clone();
        let next = if event == 5 { self.core.flow_next(&from, value) } else { self.core.flow_back(&from) };
        if matches!(next, Next::State(_)) {
            self.core.ops.push(Op::Transition(1));
            if let Some(f) = screen.labelled("TransitionOut") {
                screen.play(f, true);
            }
        }
        self.core.go(next);
    }
}

impl Owner for FeOwner<'_> {
    fn element_event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) {
        if matches!(self.kind, Kind::EventSelect { .. }) {
            self.eventselect_event(ctx, screen, element, event);
            return;
        }
        // `fe_charequip_event` (`0x199C60`): a change written to the
        // profile, back from the top through the flow, the item to select
        // after it.
        if let Kind::CharEquip(e) = &mut *self.kind {
            let before = e.folder();
            let (done, select) = e.event(ctx, &mut self.core.wardrobe, screen, element, event);
            self.core.pictures.append(&mut e.pictures);
            // The boards' folder opened (the view's mode 3) or left (4).
            let after = e.folder();
            let pads = self.core.custom_pads(e.player);
            if after.1 > before.1 && charequip::Equip::is_boards(after.0) {
                self.core.views.equip_boards(e.player, true);
            } else if after.1 < before.1 && charequip::Equip::is_boards(before.0) {
                self.core.views.equip_boards(e.player, false);
            }
            // `shop-preview`: the focused item tried on.
            if event == 1 {
                self.core.shop_try(e, screen);
            }
            match done {
                charequip::Done::Changed => {
                    let states = e.states(&self.core.wardrobe);
                    let money = self.core.wardrobe.money_of(e.character);
                    self.core.requests.push(Request::Outfit { player: e.player, character: e.character, states, money });
                    // `0x19ACD8`: the view dressed again from the record.
                    self.core.views.redress(e.player, &mut self.core.outfits, &self.core.wardrobe);
                }
                charequip::Done::Leave => {
                    // Back from the top: the view's line (`+0xC1C`).
                    self.core.views.ask_line(e.player, true);
                    let from = self.kind.clone();
                    let next = self.core.flow_back(&from);
                    self.core.go(next);
                }
                // `fe_charequip_open_buy` (`0x19C820`): the buy popup as a
                // child.
                charequip::Done::Buy { name, price, money } => self.core.ops.push(Op::Child(Kind::BuyPopup { desc: Box::new(BuyDesc::item(&name, price, money)), yes: false, pads })),
                charequip::Done::Stay => {}
            }
            if let (Some(i), Some(m)) = (select, screen.find_name("MnuGroups")) {
                screen.menu_select(ctx, self, m, i);
            }
            return;
        }
        if self.new_event(ctx, screen, element, event) {
            return;
        }
        let value = screen.elements[element].value;
        let core = &mut *self.core;
        let from = self.kind.clone();
        match self.kind {
            // `fe_bonus_event` (`0x195638`): chosen, the trailer by the
            // item's value (`0x440D28`) in a video player child; back, the
            // flow's back in its place.
            Kind::Bonus => match event {
                5 => {
                    if let Some(&file) = BONUS_TRAILERS.get(value as usize) {
                        core.ops.push(Op::Child(Kind::Video(Box::new(Video::new(file)))));
                    }
                }
                6 => {
                    let next = core.flow_back(&from);
                    core.go(next);
                }
                _ => {}
            },
            // `fe_title_event` (`0x194A18`): chosen, the flow's next.
            Kind::Title { .. } => {
                if event == 5 {
                    let next = core.flow_next(&from, value);
                    core.go(next);
                }
            }
            // `fe_mainmenu_event` (`0x194EE0`).
            Kind::MainMenu { chosen, misc, .. } => match event {
                6 => {
                    let next = core.flow_back(&from);
                    core.go(next);
                }
                // Square: the options over the menu.
                7 => core.push_options(),
                // Circle: at the seventh press the three items enabled
                // whatever the pads.
                8 => {
                    *misc = misc.wrapping_add(1);
                    if *misc >= 7 {
                        for name in ["2quick play", "3multi play", "4online"] {
                            if let Some(k) = screen.find_name(name) {
                                screen.elements[k].set(flag::SKIP, false);
                            }
                        }
                    }
                }
                // Chosen: offline, the mode by the value and committed;
                // `+0x48` set (always before the Multiplayer popup's test,
                // so it never shows); the flow's next.
                // The `online` mod's Online item: its tab asked for, the
                // menu staying.
                5 if value == 49 && core.online.is_some() => core.requests.push(Request::Online),
                5 => {
                    core.setup.online = false;
                    match value {
                        9 => core.setup.mode = 1,
                        11 => core.setup.mode = 0,
                        22 | 49 => core.setup.mode = 2,
                        _ => {}
                    }
                    if matches!(value, 9 | 11 | 22 | 49 | 5) {
                        *chosen = true;
                    }
                    let next = core.flow_next(&from, value);
                    core.go(next);
                }
                _ => {}
            },
            // `fe_charselect_event` (`0x181858`).
            Kind::CharSelect { player } => {
                let p = usize::from(*player);
                let character = MENU_ORDER.get(value as usize).copied();
                match event {
                    // Focus: the item shown, the stats, the slot's
                    // character set and committed.
                    1 => {
                        screen.elements[element].set(flag::VISIBLE, true);
                        if let Some(c) = character {
                            core.show_stats(screen, c);
                            // `fe_charselect_show_stats`'s end: the view
                            // asked for the character.
                            core.views.set_character(*player, i32::from(c), false);
                            core.setup.characters[p] = c;
                            // The state's `+0x4C` (0) as the cheat character.
                            core.setup.overrides[p] = 0;
                        }
                    }
                    2 => screen.elements[element].set(flag::VISIBLE, false),
                    // Chosen: the same, the view told to celebrate (not
                    // ported), the player's pads; the flow's next.
                    5 => {
                        if let Some(c) = character {
                            core.setup.characters[p] = c;
                            // The state's `+0x4C` (0) as the cheat character.
                            core.setup.overrides[p] = 0;
                        }
                        // The slot's pad the one that chose (the state's
                        // `+0x14`, `newplayer_set_pad`), and the player's
                        // pads that one alone (`fe_custom_set_pads(…,
                        // player, 1 << pad)`).
                        if let Some(pad) = core.input_pad
                            && p < 2
                        {
                            core.setup.pads[p] = pad;
                            core.player_pads[p] = 1 << pad;
                        }
                        let next = core.flow_next(&from, value);
                        core.go(next);
                    }
                    6 => {
                        let next = core.flow_back(&from);
                        core.go(next);
                    }
                    7 => core.push_options(),
                    8 => core.requests.push(Request::Unported("the profile load (cFEStateProfileLoad)")),
                    _ => {}
                }
                // Chosen: the view's line asked for (`+0xC20`).
                if event == 5 {
                    core.views.ask_line(*player, false);
                }
                // After any of the four: the view hidden, `+0x80` off.
                if (5..=8).contains(&event) {
                    core.views.select_leave(*player);
                }
            }
            // `fe_charsetup_event` (`0x182CF0`): chosen and back through
            // the flow; Square the options.
            Kind::CharSetup { player } => match event {
                // Either: then the view hidden (`0x183240(…, 0)`).
                5 => {
                    let next = core.flow_next(&from, value);
                    core.go(next);
                    core.views.setup_leave(*player);
                }
                6 => {
                    let next = core.flow_back(&from);
                    core.go(next);
                    core.views.setup_leave(*player);
                }
                7 => core.push_options(),
                _ => {}
            },
            // `fe_rules_event` (`0x191CA0`).
            Kind::Rules { list, greyed } => match event {
                // Back: the flow's back, the rules cleared.
                6 => {
                    let next = core.flow_back(&from);
                    core.go(next);
                    core.setup.rules = Rules::default();
                }
                // Chosen on the row whose list box is Continue's (rule 0):
                // the flow's next with the pair's value.
                5 => {
                    let lb = match &screen.elements[element].data {
                        ui::Data::Pair(p) => p.value,
                        _ => None,
                    };
                    if lb.is_some_and(|lb| screen.elements[lb].value == 0) {
                        let next = core.flow_next(&from, value);
                        core.go(next);
                    }
                }
                7 => core.push_options(),
                // A list box's choice changed: its rule set to the choice's
                // value, then the rules it greys out (`0x1923B8`).
                9 => {
                    let rule = value as u8;
                    let v = screen.list_value(element);
                    core.setup.rules.set(rule, v);
                    rules_conflicts(screen, list, &mut core.setup.rules, greyed, rule, v);
                }
                _ => {}
            },
            // `0x193930`: both columns confirmed, the flow's next with the
            // element's value (pushed in place); back the flow's back and
            // the rules' 32 bytes cleared.
            Kind::Brag(b) => match b.event(screen, &mut core.setup.rules, element, event) {
                crate::brag::Done::Next(v) => {
                    let next = core.flow_next(&from, v);
                    core.go(next);
                }
                crate::brag::Done::Back(_) => {
                    let next = core.flow_back(&from);
                    core.go(next);
                    core.setup.rules = Rules::default();
                }
                crate::brag::Done::Stay => {}
            },
            _ => {}
        }
        let _ = ctx;
    }

    /// The rules' `+0xA4` (`0x191E80`); the others' answers as
    /// [`Owner::menu_query`].
    fn menu_ask(&mut self, ctx: &Ctx, screen: &mut Screen, menu: usize, n: u32, index: u8) -> u32 {
        let (list, greyed) = match &mut *self.kind {
            Kind::Rules { list, greyed } => (*list, *greyed),
            // `0x193D30`.
            Kind::Brag(b) => return b.answer(screen, menu, n),
            // `0x199F58`.
            Kind::CharEquip(e) => {
                let buy = e.buy;
                let (r, select) = e.ask(ctx, &self.core.wardrobe, screen, n, index);
                // The lodge's Square: the other flavour's start
                // (`fe_charequip_switch` `0x19A408`).
                if e.buy != buy {
                    self.core.shop_view(e.player, e.buy);
                    self.core.shop_try(e, screen);
                }
                if let (Some(i), Some(m)) = (select, screen.find_name("MnuGroups")) {
                    screen.menu_select(ctx, self, m, i);
                }
                return r;
            }
            // `0x182878`.
            Kind::CheatChar(c) => return c.ask(ctx, screen, n, index),
            // `0x18CD18`.
            Kind::OptControl(_) => return crate::optscreens::Control::answer(screen, menu, n, &self.core.controls),
            // `0x196B40`.
            Kind::Audio { opts, .. } => return opts.answer(n, index),
            // `0x185A48`.
            Kind::UberTricks(_) => return crate::ubertricks::UberTricks::answer(screen, menu, n),
            // `fe_options_answer` (`0x188CD8`): `index` counts in the
            // menu's items.
            Kind::Options(o) => {
                let item = screen.elements[menu].children.get(usize::from(index)).map(|&k| screen.elements[k].hash);
                return o.answer(n, item);
            }
            // `0x197808`.
            Kind::Radio(r) => {
                let (a, preview) = r.answer(ctx, screen, n, index);
                if let Some(song) = preview {
                    self.core.requests.push(Request::SongPreview(song));
                }
                return a;
            }
            // `0x1CA1C8`: the confirm popup's (its items coloured on 5).
            Kind::Popup { .. } => return crate::popup::answer(screen, menu, n),
            // `0x1D3E50`: chosen, both on a path done, else the menu's
            // refusal (0x10); 8 and 9 the thread; else both.
            Kind::PeakRoom(p) => {
                return match n {
                    6 => {
                        // `index` counts from the first shown.
                        let item = screen.elements[menu].children.get(usize::from(index)).copied();
                        let path = item.map_or(usize::MAX, |k| screen.elements[k].value as usize);
                        let done = self.core.records[usize::from(p.character)].paths_done[p.peak.min(2)].get(path).copied().unwrap_or(false);
                        if done { 0x101 } else { 0x10 }
                    }
                    8 | 9 => 0x100,
                    _ => 0x101,
                };
            }
            _ => return self.menu_query(menu, n, index),
        };
        match n {
            // The window scrolled: the rows shown from `index`.
            4 => {
                let rules = self.core.setup.rules;
                rules_show(ctx, screen, list, &rules, &greyed, index);
                0x101
            }
            // May it stop on `index`: not while its rule is greyed out.
            // On Continue the arrows hidden and the thread `normal`; on
            // a rule it may, the help, the arrows shown and `greyedout`.
            1 => {
                let rule = list.get(usize::from(index)).copied().unwrap_or(0);
                let ok = greyed[usize::from(rule)] < 1;
                if ok && let Some(k) = screen.find_name("rule help") {
                    screen.set_text_key(k, name_hash(RULE_HELP[usize::from(rule)]));
                }
                let thread = if rule == 0 {
                    Some((false, "normal"))
                } else if ok {
                    Some((true, "greyedout"))
                } else {
                    None
                };
                if let Some((shown, thread)) = thread {
                    for name in ["arrw_left", "arrw_right"] {
                        if let Some(k) = screen.find_name(name) {
                            screen.set_drawn(k, shown);
                        }
                    }
                    if let Some(f) = screen.labelled(thread) {
                        screen.play(f, true);
                    }
                }
                u32::from(ok)
            }
            9 => 0x100,
            _ => 0x101,
        }
    }

    /// The rules' `+0xAC` (`0x191E40`): the pair `0` (the first row) the
    /// thread and the sound, the others the thread.
    fn pair_query(&mut self, screen: &mut Screen, pair: usize, n: u32) -> u32 {
        // The game's and sound's (`0x1899A8`, `0x18A8F8`).
        if matches!(self.kind, Kind::OptGame | Kind::OptSound) {
            return crate::optscreens::pair_answer(n);
        }
        if matches!(self.kind, Kind::Rules { .. }) && screen.elements[pair].hash != name_hash("0") { 0x100 } else { 0x101 }
    }

    /// The menu's question (`+0xA4`): bit 0x100 the item's thread, 1 its
    /// sound.
    fn menu_query(&mut self, _menu: usize, n: u32, _index: u8) -> u32 {
        match self.kind {
            // `0x194A80`: chosen, thread and sound; else the thread.
            Kind::Title { .. } => {
                if n == 6 {
                    0x101
                } else {
                    0x100
                }
            }
            // `0x195320`: chosen, the thread and sound once an item was
            // taken (else the sound alone); misc the thread; else both.
            Kind::MainMenu { chosen, .. } => match n {
                6 if *chosen => 0x101,
                6 => 1,
                9 => 0x100,
                _ => 0x101,
            },
            // `0x1955F0` (the bonus material's): 8 and 9 the thread; else
            // both.
            Kind::Bonus if (8..10).contains(&n) => 0x100,
            // `0x182CD8`: misc the thread; else both.
            Kind::CharSetup { .. } if n == 9 => 0x100,
            // The lodge's (`0x1F3D10`): 7–9 the thread; else both.
            Kind::Lodge { .. } if (7..10).contains(&n) => 0x100,
            // The lodge's rider details' (`0x1F4420`), buying attributes'
            // (`0x1F4A80`), the buy popup's (`0x1CAF20`): 8 and 9 the
            // thread; else both. (The confirm popup's is `menu_ask`'s.)
            Kind::RiderDetail { .. } | Kind::BuyAttrib(_) | Kind::BuyPopup { .. } if (8..10).contains(&n) => 0x100,
            // The save and load screen's (`0x18D470`): 8 and 9 the thread;
            // else both. The device select's (`0x18DE08`), the profile
            // screen's (`0x18EEF0`).
            Kind::SaveLoad { .. } if (8..10).contains(&n) => 0x100,
            Kind::Credits(_) => crate::credits::Credits::answer(n),
            Kind::DeviceSelect(d) => d.answer(n),
            Kind::ProfileLoad(p) => p.answer(n),
            // The options' screens' (`0x189990`; `0x18A8C8`, `0x18C2A8`) and
            // the reset question's (`0x1DEAC8`).
            Kind::OptGame => crate::optscreens::game_answer(n),
            Kind::OptSound | Kind::OptHud => crate::optscreens::sound_answer(n),
            Kind::ResetOpts { .. } => crate::optscreens::reset_answer(n),
            Kind::Preview(..) => crate::gallery::Preview::answer(n),
            // The career stats' (`0x1F5660`): chosen, 8 and 9 the thread;
            // else both.
            Kind::CareerStats(_) if n == 6 || (8..10).contains(&n) => 0x100,
            // The rewards room's (`0x1D4FB0`), the mountain room's
            // (`0x1D2F88`): 8 and 9 the thread; else both. The trophy
            // room's (`0x1D46A8`): chosen, 8 and 9 the thread; else both.
            Kind::RewardsRoom { .. } | Kind::Mountain(_) if (8..10).contains(&n) => 0x100,
            Kind::TrophyRoom(_) if matches!(n, 6 | 8 | 9) => 0x100,
            // `0x1869C0` (`0x202780`): chosen, misc and 9 neither (the map
            // plays its own sounds); else both.
            Kind::EventSelect { .. } if matches!(n, 6 | 8 | 9) => 0,
            // `0x3A5670`, and the character setup's other answers.
            _ => 0x101,
        }
    }
}

impl FeOwner<'_> {
    /// The element events of the lodge's states and the popups; false for
    /// another state's.
    fn new_event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) -> bool {
        let value = screen.elements[element].value;
        let hash = screen.elements[element].hash;
        let from = self.kind.clone();
        match &mut *self.kind {
            // `fe_saveload_event` (`0x18D680`): chosen, the item's value
            // becomes 3 (the store in the branch's delay slot) after it is
            // read: 3, the new game's question (`kT_HELPCreateNewFilePrompt`,
            // a confirm popup with its `+0xCC(1)`: No highlighted, its `+0x18` 0) as a
            // child, `+0x48` the pad; under 4 the flow's next with it; else
            // with the pad's bit added. Back: the flow's back.
            Kind::SaveLoad { pad, .. } => match event {
                5 => {
                    screen.elements[element].value = 3;
                    if value == 3 {
                        *pad = 0;
                        self.core.ops.push(Op::Child(Kind::Popup { desc: Box::new(BuyDesc::question("kT_HELPCreateNewFilePrompt")), buttons: memcard::Buttons::YesNo, highlight: 1, drive: false, open: Box::default() }));
                    } else {
                        let choice = if value < 4 { value } else { value | 1 };
                        let next = self.core.flow_next(&from, choice);
                        self.core.go(next);
                    }
                }
                6 => {
                    let next = self.core.flow_back(&from);
                    self.core.go(next);
                }
                _ => {}
            },
            // `0x186520`: back, the flow's back (to the options).
            Kind::Credits(_) => {
                if event == 6 {
                    let next = self.core.flow_back(&from);
                    self.core.go(next);
                }
            }
            // `0x18DED8`, `fe_profileload_event` (`0x18FDC8`).
            Kind::DeviceSelect(d) => {
                let outs = d.event(ctx, &self.core.card, value, event);
                self.core.memcard_outs(ctx, &from, outs);
            }
            Kind::ProfileLoad(p) => {
                let name = self.core.slot_names[usize::from(p.player).min(1)].clone();
                let outs = p.event(ctx, &self.core.card, value, event, &name);
                self.core.memcard_outs(ctx, &from, outs);
            }
            // `fe_rewardsroom_event` (`0x1D4EF0`): chosen, the flow's next
            // with the item's kind; back, the flow's back.
            Kind::RewardsRoom { .. } => match event {
                5 => {
                    let next = self.core.flow_next(&from, value);
                    self.core.go(next);
                }
                6 => {
                    let next = self.core.flow_back(&from);
                    self.core.go(next);
                }
                _ => {}
            },
            // `fe_mountainroom_event` (`0x1D2FB0`): chosen, `Peak pass
            // text` shows the pass, a peak the flow's next with the peak
            // (its value less one); back, the flow's back; focus, the help.
            Kind::Mountain(m) => match event {
                5 if value == 0 => m.show_pass(screen),
                5 => {
                    let next = self.core.flow_next(&from, value - 1);
                    self.core.go(next);
                }
                6 => {
                    let next = self.core.flow_back(&from);
                    self.core.go(next);
                }
                1 => m.focus(screen, value),
                _ => {}
            },
            // `fe_peakroom_event` (`0x1D3CC8`): chosen on a path done, the
            // flow's next with (peak << 16 | path); focus, the help and the
            // goals; back, the trophies hidden and the flow's back.
            Kind::PeakRoom(p) => {
                let r = self.core.records[usize::from(p.character)].clone();
                match event {
                    5 if r.paths_done[p.peak.min(2)].get(value as usize).copied().unwrap_or(false) => {
                        let next = self.core.flow_next(&from, (p.peak as u32) << 16 | value);
                        self.core.go(next);
                    }
                    1 => p.focus(ctx, screen, &self.core.rooms, &r, value as usize),
                    6 => {
                        p.back(screen);
                        let next = self.core.flow_back(&from);
                        self.core.go(next);
                    }
                    _ => {}
                }
            }
            // `fe_audioopt_event` (`0x196718`) in the front end.
            Kind::Audio { opts, player, .. } => {
                let player = *player;
                match opts.event(ctx, screen, element, event) {
                    AudioOut::Mode(m) => self.core.requests.push(Request::RadioMode { player, mode: m }),
                    AudioOut::Close(m) => {
                        self.core.requests.push(Request::RadioMode { player, mode: m });
                        let next = self.core.flow_back(&from);
                        self.core.go(next);
                    }
                    // `fe_radio_new(…, player, may_edit)` in its place.
                    AudioOut::Radio => {
                        let may_buy = matches!(from, Kind::Audio { may_edit: true, .. });
                        let c = self.core.setup.characters[usize::from(player).min(1)].min(9);
                        let r = &self.core.records[usize::from(c)];
                        let radio = Radio::new(player, c, may_buy, r, self.core.wardrobe.money_of(c), self.core.songs.clone(), self.core.setup.mode);
                        self.core.ops.push(Op::Replace(Kind::Radio(Box::new(radio))));
                    }
                    AudioOut::None => {}
                }
            }
            // `fe_radio_event` (`0x197538`): back stores both masks, gives
            // the sound object the playlist, with buying sends the music
            // event 10, and puts the audio options in its place
            // (`fe_audioopt_new(…, player, may_buy)`).
            Kind::Radio(r) => match r.event(ctx, screen, element, event) {
                RadioOut::Buy(desc) => {
                    let pads = self.core.custom_pads(r.player);
                    self.core.ops.push(Op::Child(Kind::BuyPopup { desc, yes: false, pads }));
                }
                RadioOut::Close => {
                    let c = usize::from(r.character);
                    let rec = &mut self.core.records[c];
                    (rec.songs_owned, rec.songs, rec.playlist) = (r.owned, r.playlist, r.playlist != 0);
                    self.core.wardrobe.money[c] = r.money;
                    self.core.requests.push(Request::Songs { player: r.player, character: r.character, owned: r.owned, playlist: r.playlist, money: r.money });
                    if r.may_buy {
                        self.core.requests.push(Request::MusicEvent(10));
                    }
                    let (player, may_edit) = (r.player, r.may_buy);
                    self.core.ops.push(Op::Replace(Kind::Audio { opts: Box::default(), player, may_edit }));
                }
                RadioOut::None => {}
            },
            // `fe_cheatchar_event` (`0x182700`): chosen or back, closed (the
            // choice set as the slot's cheat character, committed).
            Kind::CheatChar(c) => {
                if c.event(screen, element, event) {
                    if c.done {
                        self.core.setup.overrides[usize::from(c.player).min(1)] = c.chosen as u8;
                        self.core.requests.push(Request::Cheat { player: c.player, id: c.chosen });
                    }
                    self.core.ops.push(Op::CloseTop);
                }
            }
            // `0x1F5698`: back, the flow's back.
            Kind::CareerStats(_) => {
                if event == 6 {
                    let next = self.core.flow_back(&from);
                    self.core.go(next);
                }
            }
            // `0x191308`: back, the flow's back; a list box's choice (9),
            // the page by `ListBox0000`'s selection (`+0x319`).
            Kind::Bio(b) => match event {
                6 => {
                    let next = self.core.flow_back(&from);
                    self.core.go(next);
                }
                9 => {
                    if let ui::Data::ListBox(l) = &screen.elements[element].data {
                        b.page = l.selected;
                    }
                    let name = self.core.names.get(usize::from(b.character)).cloned().unwrap_or_default();
                    b.show_page(ctx, screen, &name);
                }
                _ => {}
            },
            // `0x1D46E0`: focus, the row's picture and details; back,
            // `bitmap` hidden and the flow's back.
            Kind::TrophyRoom(t) => {
                let r = self.core.records[usize::from(t.character)].clone();
                match event {
                    1 => t.focus(ctx, screen, &r, value),
                    6 => {
                        if let Some(k) = screen.find_name("bitmap") {
                            screen.set_drawn(k, false);
                        }
                        let next = self.core.flow_back(&from);
                        self.core.go(next);
                    }
                    _ => {}
                }
            }
            Kind::Lodge { .. } => self.lodge_event(screen, value, event),
            // `fe_buyattrib_event` (`0x1F4AD8`).
            Kind::BuyAttrib(b) => match b.event(event) {
                lodge::Done::Buy(desc) => self.core.ops.push(Op::Child(Kind::BuyPopup { desc: Box::new(desc), yes: false, pads: self.core.custom_pads(0) })),
                lodge::Done::Sound(n) => self.core.sounds.push(n),
                lodge::Done::Leave => {
                    let from = self.kind.clone();
                    let next = self.core.flow_back(&from);
                    if matches!(next, Next::State(_))
                        && let Some(f) = screen.labelled("TransitionOut")
                    {
                        screen.play(f, true);
                    }
                    self.core.go(next);
                }
                lodge::Done::Stay => {}
            },
            Kind::RiderDetail { player, lodge, cheats } => {
                let (player, lodge, cheats) = (*player, *lodge, *cheats);
                self.rider_event(screen, player, lodge, cheats, value, event);
            }
            // `fe_buypopup_event` (`0x1CAF48`): chosen, `+0x6C` whether it
            // was `yes`.
            Kind::BuyPopup { yes, .. } => {
                if event == 5 {
                    *yes = hash == name_hash("yes");
                }
            }
            // `fe_ubertrick_event` (`0x1852D8`): a trick assigned (committed),
            // the buy popup, the refusal, or back through the flow.
            Kind::UberTricks(u) => {
                let mut u = u.clone();
                let out = u.event(ctx, screen, self, element, event);
                let (player, character, records, money) = (u.player, u.character, u.records, u.money);
                *self.kind = Kind::UberTricks(u);
                // Any focus sets the view's `+0xCD0`, a focus lost clears it.
                match event {
                    1 => self.core.views.uber_focus(player, true),
                    2 => self.core.views.uber_focus(player, false),
                    _ => {}
                }
                match out {
                    crate::ubertricks::UberOut::Preview(anim) => self.core.views.uber_preview(player, anim),
                    crate::ubertricks::UberOut::Commit => {
                        self.core.records[usize::from(character)].tricks = records;
                        self.core.requests.push(Request::Tricks { player, character, records, money });
                    }
                    crate::ubertricks::UberOut::Buy(desc) => self.core.ops.push(Op::Child(Kind::BuyPopup { desc, yes: false, pads: self.core.custom_pads(player) })),
                    crate::ubertricks::UberOut::Refuse => self.core.sounds.push(4),
                    crate::ubertricks::UberOut::Back => {
                        let from = self.kind.clone();
                        let next = self.core.flow_back(&from);
                        self.core.go(next);
                    }
                    crate::ubertricks::UberOut::None => {}
                }
            }
            // The options' screens' events (`fe_optgame_event` `0x1899B8`,
            // `fe_optsound_event` `0x18A908`, `fe_opthud_event` `0x18C2D8`,
            // `fe_optcontrol_event` `0x18CA48`).
            Kind::OptGame | Kind::OptSound | Kind::OptHud | Kind::OptControl(_) => {
                let before = (self.core.options, self.core.controls);
                let core = &mut *self.core;
                let out = match &mut *self.kind {
                    Kind::OptGame => crate::optscreens::game_event(screen, element, event, &mut core.options, &mut core.changed.screens[0]),
                    Kind::OptSound => crate::optscreens::sound_event(screen, element, event, &mut core.options, &mut core.changed.screens[1]),
                    Kind::OptHud => crate::optscreens::hud_event(screen, element, event, &mut core.options, &mut core.changed.screens[2]),
                    Kind::OptControl(c) => c.event(screen, element, event, &mut core.controls, &mut core.changed.screens[3]),
                    _ => crate::optscreens::Out::None,
                };
                if self.core.options != before.0 {
                    self.core.requests.push(Request::Options(self.core.options));
                }
                if self.core.controls != before.1 {
                    self.core.requests.push(Request::Controls(self.core.controls));
                }
                match out {
                    crate::optscreens::Out::Language => {
                        self.core.requests.push(Request::Language(self.core.options >> 22 & 7));
                    }
                    crate::optscreens::Out::Back => {
                        // The game screen's back applies the language again
                        // (the strings reloaded in it).
                        if matches!(from, Kind::OptGame) {
                            self.core.requests.push(Request::Language(self.core.options >> 22 & 7));
                        }
                        let next = self.core.flow_back(&from);
                        self.core.go(next);
                    }
                    crate::optscreens::Out::Reset => self.core.ops.push(Op::Child(Kind::ResetOpts { yes: false, save: false })),
                    // `cFEPopupScreenPos` (`0x1DEE58`: the offsets from the
                    // options block's bytes 6 and 5) and the video
                    // calibration, children.
                    crate::optscreens::Out::ScreenPos => {
                        let (x, y) = self.core.screen_pos;
                        self.core.ops.push(Op::Child(Kind::ScreenPos { x: i32::from(x), y: i32::from(y), kept: false }));
                    }
                    crate::optscreens::Out::VideoCalibration => self.core.ops.push(Op::Child(Kind::Thx { bars: false })),
                    crate::optscreens::Out::Word | crate::optscreens::Out::None => {}
                }
            }
            // `fe_resetopts_event` (`0x1DEAF0`): chosen on `yes` or `no`, the
            // answer kept and the popup closed.
            Kind::ResetOpts { yes, .. } => {
                if event == 5 && (hash == name_hash("yes") || hash == name_hash("no")) {
                    *yes = hash == name_hash("yes");
                    self.core.ops.push(Op::CloseTop);
                }
            }
            // `fe_options_event` (`0x1889F0`): chosen on `6`, the cheat
            // codes' keyboard as a child; back, or chosen on `8`, leaving
            // (the save question first when a screen changed something:
            // none can here); any other, the flow's next with its value in
            // its place.
            Kind::Options(o) => {
                let save = o.save;
                match event {
                    5 if hash == name_hash("6") => self.core.ops.push(Op::Child(Kind::Keyboard(Box::new(Keyboard::cheat_code()), 0, 0xF))),
                    5 if hash == name_hash("8") => {
                        self.options_leave(screen);
                        if save {
                            let next = self.core.flow_next(&from, value);
                            self.core.go(next);
                        }
                    }
                    5 => {
                        let next = self.core.flow_next(&from, value);
                        self.core.go(next);
                    }
                    6 => self.options_leave(screen),
                    _ => {}
                }
            }
            // `fe_popup_event` (`0x1CA2E0`): chosen on button n, the parent
            // told 0x0F + n.
            Kind::Popup { .. } => {
                if event == 5 {
                    self.core.ops.push(Op::News(0x0F + value));
                }
            }
            _ => return false,
        }
        true
    }

    /// The options left (`fe_options_event`'s back): the save question
    /// asked first (`fe_options_ask_save`) when a screen changed something
    /// and it wasn't asked yet; else the asked flag cleared, the state to be
    /// destroyed (bit 7) and `TransitionOut` played (its thread closes it).
    fn options_leave(&mut self, screen: &mut Screen) {
        if self.core.changed.must_ask() {
            // `fe_options_ask_save` (`0x188EC8`): `cFEPopupOptionReset` as
            // a child; the changed flags cleared, asked set, `+0x4C` 0.
            self.core.ops.push(Op::Child(Kind::ResetOpts { yes: false, save: true }));
            self.core.changed = crate::options::Changed { screens: [false; 4], asked: true };
            if let Kind::Options(o) = &mut *self.kind {
                o.may_leave = false;
            }
            return;
        }
        self.core.changed.asked = false;
        self.core.ops.push(Op::Destroy);
        if let Some(f) = screen.labelled("TransitionOut") {
            screen.play(f, true);
        }
    }

    /// `fe_lodge_event` (`0x1F3A80`): chosen (5) on an option still open
    /// (`0x4416F8`; option 7 shut by the setup): Return to Game (0) or
    /// Quit (6) not yet answered asks first (the confirm popup,
    /// `kT_CMNSaveProgress` as question 0x10, `kT_OVRCMNQuitTitlePrompt` as
    /// 6); Save Game (8) the profile save over the lodge (the flow's `+0x0C`
    /// = 39, `fe_profileload_new(…, 3, pads)`: saved at once here, then the
    /// lodge again as the save's end goes back through the flow); any other,
    /// `TransitionOut` and the flow's next with its value in its place.
    fn lodge_event(&mut self, screen: &mut Screen, value: u32, event: u32) {
        let Kind::Lodge { answered, asking, .. } = &mut *self.kind else { return };
        if event != 5 || value == 7 {
            return;
        }
        let question = match value {
            0 if !*answered => Some((0x10, "kT_CMNSaveProgress")),
            6 if !*answered => Some((6, "kT_OVRCMNQuitTitlePrompt")),
            _ => None,
        };
        if let Some((q, key)) = question {
            *asking = q;
            self.core.ops.push(Op::Child(confirm(key)));
            return;
        }
        // Save Game: the flow's `+0x0C` 39, the profile save in the
        // lodge's place (`fe_profileload_new(…, 3, 1 << +0x14)`, the bit of
        // the pad that chose it, `0x1F3C5C`).
        if value == 8 {
            self.core.flow_from = id::LODGE;
            let p = self.core.profile_load(3, 1 << self.core.input_pad.unwrap_or(0));
            self.core.ops.push(Op::Replace(p));
            return;
        }
        if let Some(f) = screen.labelled("TransitionOut") {
            screen.play(f, true);
        }
        let from = self.kind.clone();
        let next = self.core.flow_next(&from, value);
        self.core.go(next);
    }

    /// The rider details' events: the lodge's (`fe_lodgerider_event`
    /// `0x1F4448`) and the character setup's (`fe_riderdetail_event`
    /// `0x183780`). Chosen: the nickname (14; 8) opens the keyboard and the
    /// cheat characters (11; 6) their select when the character owns one,
    /// neither ported; any other, `TransitionOut` and the flow's next. Back:
    /// the flow's back.
    fn rider_event(&mut self, screen: &mut Screen, player: u8, lodge: bool, cheats: bool, value: u32, event: u32) {
        let from = self.kind.clone();
        match event {
            5 => match (lodge, value) {
                // The nickname: the keyboard as a child, from the slot's
                // name.
                (true, 14) | (false, 8) => {
                    let name = self.core.slot_names[usize::from(player).min(1)].clone();
                    // Its pads (`fe_keyboard_new`'s last argument, `0x1CB078`):
                    // the lodge's rider details pass their own (`0x1F4448`),
                    // the character setup's every pad (0xF, `0x183780`).
                    let pads = if lodge { self.core.custom_pads(player) } else { 0xF };
                    self.core.ops.push(Op::Child(Kind::Keyboard(Box::new(Keyboard::nickname(&name)), player, pads)));
                }
                // The cheat characters, when one is owned: their select as a
                // child (`fe_cheatchar_new(…, slot, character)`).
                (true, 11) | (false, 6) => {
                    if cheats {
                        let c = self.core.setup.characters[usize::from(player).min(1)].min(9);
                        let name = self.core.names.get(usize::from(c)).cloned().unwrap_or_default();
                        let select = rooms::CheatChar::new(player, c, &name, &self.core.rooms, self.core.records[usize::from(c)].extra);
                        self.core.ops.push(Op::Child(Kind::CheatChar(Box::new(select))));
                    }
                }
                _ => {
                    if let Some(f) = screen.labelled("TransitionOut") {
                        screen.play(f, true);
                    }
                    let next = self.core.flow_next(&from, value);
                    self.core.go(next);
                }
            },
            6 => {
                let next = self.core.flow_back(&from);
                self.core.go(next);
            }
            _ => {}
        }
        // The character setup's rider details (`fe_riderdetail_event`
        // `0x183780`): after any choice or back, the view hidden
        // (`0x183240(…, 0)`); its child's news turns it on again.
        if !lodge && (event == 5 || event == 6) {
            self.core.views.setup_leave(player);
        }
    }

    /// The reset question answered. The options menu's save question: Yes
    /// keeps the save (`+0x48`) and chooses `8`, No leaves without it, both
    /// with `+0x4C` 1. A screen's reset, on Yes: the game's defaults
    /// (`0x14F4F8`), the boxes again (`0x189D98`) and the speech's
    /// language, its flag set; the sound's (`options_defaults_audio`
    /// `0x14F458`: the low half `0x70AAA`, the speakers stereo again,
    /// `0x18BF30`) and boxes again, its flag set whatever the answer; the
    /// HUD's (`0x14F670`) and its items again, its flag; the controller's
    /// (`newplayer_init`) and boxes again, its flag.
    fn reset_answered(&mut self, ctx: &Ctx, screen: &mut Screen, yes: bool, save: bool) {
        let before = (self.core.options, self.core.controls);
        match &mut *self.kind {
            Kind::Options(o) if save => {
                o.save = yes;
                o.may_leave = true;
                if let Some(k) = screen.find_name("8") {
                    self.element_event(ctx, screen, k, if yes { 5 } else { 6 });
                }
            }
            Kind::OptGame if yes => {
                self.core.options = crate::optscreens::game_defaults(self.core.options);
                self.core.changed.screens[0] = true;
                // The screen position's bytes cleared (`0x14F4F8`).
                self.core.screen_pos = (0, 0);
                self.core.requests.push(Request::ScreenPosition { x: 0, y: 0, kept: true });
                crate::optscreens::game_refill(screen, self.core.options);
                self.core.requests.push(Request::Language(self.core.options >> 22 & 7));
            }
            Kind::OptSound => {
                if yes {
                    self.core.options = (self.core.options & 0xFFFF_0000) | 0x7_0AAA;
                    crate::optscreens::sound_fill(ctx, screen, self.core.options);
                }
                self.core.changed.screens[1] = true;
            }
            Kind::OptHud if yes => {
                self.core.options = crate::optscreens::hud_defaults(self.core.options);
                let word = self.core.options;
                crate::optscreens::hud_fill(ctx, screen, self, word);
                self.core.changed.screens[2] = true;
            }
            Kind::OptControl(_) if yes => {
                self.core.controls = [crate::optscreens::Controls::default(); 2];
                crate::optscreens::Control::fill(screen, &self.core.controls);
                self.core.changed.screens[3] = true;
            }
            _ => {}
        }
        if self.core.options != before.0 {
            self.core.requests.push(Request::Options(self.core.options));
        }
        if self.core.controls != before.1 {
            self.core.requests.push(Request::Controls(self.core.controls));
        }
    }

    /// A child's news (`+0x8C`) to this state (`drawn` its bit 3).
    fn child_news(&mut self, ctx: &Ctx, screen: &mut Screen, code: u32, child: Option<&Kind>, drawn: &mut bool) {
        // The options' screens' (`0x189648`, `0x18A410`, `0x18C1F0`,
        // `0x18C948`) and the options menu's (`fe_options_child_news`,
        // `0x188D78`): the reset question closed.
        if code == 0x16
            && let Some(&Kind::ResetOpts { yes, save }) = child
        {
            self.reset_answered(ctx, screen, yes, save);
            return;
        }
        // `fe_optgame_child_news` (`0x189648`), the screen position closed
        // (its `+0xBC`: 0 x, 1 y, 2 kept): kept, the options block's bytes
        // 6 and 5 and the changed flag; else the offsets the block holds
        // given the graphics manager again. The Option interface committed.
        if code == 0x16
            && let Some(&Kind::ScreenPos { x, y, kept }) = child
        {
            let (x, y) = if kept {
                self.core.changed.screens[0] = true;
                self.core.screen_pos = (x as i8, y as i8);
                (x as i8, y as i8)
            } else {
                self.core.screen_pos
            };
            self.core.requests.push(Request::ScreenPosition { x, y, kept });
            return;
        }
        let from = self.kind.clone();
        match &mut *self.kind {
            // `0x18D498`: the new game's question: Yes sets its `+0x18`, No
            // clears it, either closes it; closed with Yes, the slot made
            // new (`0x147138` with an empty name, committed;
            // `newplayer_slot_reset`, the BAGT reloaded; the rider views
            // reset, not ported), the flow's next with the pad's bit and
            // 0x100 (a profile save), and `TransitionOut`.
            Kind::SaveLoad { pad, yes } => match code {
                0x0F | 0x10 => {
                    *yes = code == 0x0F;
                    self.core.ops.push(Op::CloseTop);
                }
                0x16 if *yes => {
                    let choice = (1u32 << *pad) | 0x100;
                    self.core.slot_names[0] = String::new();
                    self.core.requests.push(Request::NewGame { player: 0 });
                    let next = self.core.flow_next(&from, choice);
                    self.core.go(next);
                    if let Some(f) = screen.labelled("TransitionOut") {
                        screen.play(f, true);
                    }
                }
                _ => {}
            },
            // The memory card base's (`fe_memcard_answer`, `0x1D8748`): a
            // dialog's button, its close (the next dialog shown), the
            // keyboard's close (`+0x1A0`); the profile's keyboard accepted
            // (its event 0xD): the name stored and the save asked.
            Kind::DeviceSelect(_) | Kind::ProfileLoad(_) => {
                let card = self.core.card.clone();
                let mut outs = Vec::new();
                match (code, child) {
                    (0x0F..=0x11, _) => {
                        if let Some(b) = memcard_base(self.kind) {
                            b.answer(ctx, &card, code - 0x0F, &mut outs);
                        }
                    }
                    (0x16, Some(Kind::Popup { .. })) => {
                        if let Some(d) = memcard_base(self.kind).and_then(|b| b.dialog_closed()) {
                            outs.push(memcard::Out::Dialog(d));
                        }
                    }
                    (0x16, Some(Kind::Keyboard(kb, player, _))) => {
                        if let Some(b) = memcard_base(self.kind) {
                            b.keyboard_closed();
                        }
                        if kb.accepted
                            && let Kind::ProfileLoad(p) = &mut *self.kind
                        {
                            let (name, more) = p.named(ctx, &card, &String::from_utf8_lossy(&kb.text));
                            self.core.slot_names[usize::from(*player).min(1)] = name.clone();
                            self.core.requests.push(Request::Name { player: *player, name });
                            outs.extend(more);
                        }
                    }
                    _ => {}
                }
                let from = self.kind.clone();
                self.core.memcard_outs(ctx, &from, outs);
            }
            // `fe_charequip_child_news` (`0x1998A8`): a child other than
            // the buy popup hides the shop while it is open; closing, the
            // shop shows again, and the buy popup's Yes buys the item.
            //
            // `shop-preview` (`docs/mods.md`) asks after a purchase whether
            // to put the item on (a confirm popup over the shop, which stays
            // drawn); Yes puts it on as Equip Gear would.
            Kind::CharEquip(e) => match code {
                0x15 if !matches!(child, Some(Kind::BuyPopup { .. })) && e.offer.is_none() => *drawn = false,
                0x0F | 0x10 if e.offer.is_some() => {
                    e.offer_yes = code == 0x0F;
                    self.core.ops.push(Op::CloseTop);
                }
                0x16 if matches!(child, Some(Kind::Popup { .. })) && e.offer.is_some() => {
                    if let Some(id) = e.offer.take()
                        && std::mem::take(&mut e.offer_yes)
                    {
                        e.wear(&mut self.core.wardrobe, id);
                        let states = e.states(&self.core.wardrobe);
                        let money = self.core.wardrobe.money_of(e.character);
                        self.core.requests.push(Request::Outfit { player: e.player, character: e.character, states, money });
                    }
                    self.core.shop_try(e, screen);
                }
                0x16 => {
                    *drawn = true;
                    if let Some(Kind::BuyPopup { yes: true, .. }) = child {
                        let (bought, select) = e.bought(ctx, &mut self.core.wardrobe, screen);
                        if let Some(id) = bought {
                            let states = e.states(&self.core.wardrobe);
                            let money = self.core.wardrobe.money_of(e.character);
                            self.core.requests.push(Request::Outfit { player: e.player, character: e.character, states, money });
                            if self.core.shop.equip_question && e.may_wear(&self.core.wardrobe, id) {
                                let text = format!("Equip {} now?", e.name_of(&self.core.wardrobe, id));
                                e.offer = Some(id);
                                e.offer_yes = false;
                                self.core.ops.push(Op::Child(Kind::Popup { desc: Box::new(BuyDesc::message(&text)), buttons: memcard::Buttons::YesNo, highlight: 0, drive: false, open: Box::default() }));
                            }
                        }
                        self.core.shop_try(e, screen);
                        if let (Some(i), Some(m)) = (select, screen.find_name("MnuGroups")) {
                            screen.menu_select(ctx, self, m, i);
                        }
                    }
                }
                _ => {}
            },
            // `fe_gallery_child_news` (`0x1CFD60`): a child other than the
            // buy popup hides the gallery while open; the buy popup's Yes
            // buys the focused reward.
            Kind::Gallery(g) => match code {
                0x15 if !matches!(child, Some(Kind::BuyPopup { .. })) => *drawn = false,
                0x16 => {
                    *drawn = true;
                    if let Some(Kind::BuyPopup { yes: true, .. }) = child {
                        let index = g.bought(ctx, screen);
                        self.core.pictures.append(&mut g.pictures);
                        let c = usize::from(g.character);
                        self.core.wardrobe.money[c] = g.money;
                        if let Some(v) = self.core.records[c].items.get_mut(g.kind as usize - 3) {
                            v.clone_from(&g.owned);
                        }
                        self.core.requests.push(Request::Reward { player: g.player, character: g.character, kind: g.kind, index, money: g.money });
                    }
                }
                _ => {}
            },
            // `fe_ubertrick_child_news` (`0x184FB0`): the buy popup closed;
            // with Yes the trick bought and committed; the rows again.
            Kind::UberTricks(u) => {
                if code == 0x16 {
                    let (yes, cost) = match child {
                        Some(Kind::BuyPopup { yes, desc, .. }) => (*yes, desc.cost),
                        _ => (false, 0),
                    };
                    if u.bought(ctx, screen, yes, cost) {
                        let c = usize::from(u.character);
                        self.core.records[c].tricks = u.records;
                        self.core.wardrobe.money[c] = u.money;
                        self.core.requests.push(Request::Tricks { player: u.player, character: u.character, records: u.records, money: u.money });
                    }
                }
            }
            // `fe_options_event`'s 0xD (the keyboard's Enter, told as it
            // closes): the code checked (`fe_cheat_code`), the accepted
            // sound (6) or the refusal (4).
            Kind::Options(_) => {
                if code == 0x16
                    && let Some(Kind::Keyboard(kb, ..)) = child
                    && kb.accepted
                {
                    match crate::options::cheat_code(&kb.text) {
                        Some(c) => {
                            self.core.sounds.push(6);
                            self.core.requests.push(Request::CheatCode(c));
                        }
                        None => self.core.sounds.push(4),
                    }
                }
            }
            // `fe_radio_child_news` (`0x197A10`): a child other than the buy
            // popup hides the radio while open; closing, it shows again, and
            // the buy popup's Yes buys the menu's song.
            Kind::Radio(r) => match code {
                0x15 if !matches!(child, Some(Kind::BuyPopup { .. })) => *drawn = false,
                0x16 => {
                    *drawn = true;
                    if let Some(Kind::BuyPopup { yes: true, .. }) = child
                        && let Some(m) = screen.find_name("Menu0000")
                        && let ui::Data::Menu(menu) = &screen.elements[m].data
                    {
                        let selected = usize::from(menu.selected);
                        r.bought(ctx, screen, selected);
                    }
                }
                _ => {}
            },
            // `fe_buyattrib_child_news` (`0x1F4AA8`): the buy popup's Yes
            // buys the points (`fe_buyattrib_buy`).
            Kind::BuyAttrib(b) => {
                if code == 0x16
                    && let Some(Kind::BuyPopup { yes: true, .. }) = child
                {
                    let c = usize::from(b.character).min(9);
                    let mut stats = self.core.stats[c];
                    let mut money = self.core.wardrobe.money[c];
                    b.buy(screen, &mut stats, &mut money);
                    self.core.stats[c] = stats;
                    self.core.wardrobe.money[c] = money;
                    self.core.requests.push(Request::Stats { player: b.player, character: b.character, stats, money });
                }
            }
            // `fe_riderdetail_child_news` (`0x183668`), the lodge's
            // (`0x1F4150`): the keyboard closed accepted with a text, the
            // slot's name set and committed.
            Kind::RiderDetail { player, lodge, .. } => {
                // `fe_riderdetail_child_news` (`0x183668`): a child gone,
                // the view on again (`0x183240(…, 1)`).
                if code == 0x16 && !*lodge {
                    self.core.views.setup_resume(*player);
                }
                if code == 0x16
                    && let Some(Kind::Keyboard(kb, player, _)) = child
                    && kb.accepted
                    && !kb.text.is_empty()
                {
                    let name = String::from_utf8_lossy(&kb.text).into_owned();
                    self.core.slot_names[usize::from(*player).min(1)] = name.clone();
                    self.core.requests.push(Request::Name { player: *player, name });
                }
            }
            // `fe_lodge_child_news` (`0x1F3D38`).
            Kind::Lodge { answered, asking, yes } => match code {
                // No (button 1): the popup closed; to Save Progress the
                // ride goes on unsaved (the choice made again, now
                // answered); to Save Before Quit the title, unsaved.
                0x10 => {
                    *yes = false;
                    self.core.ops.push(Op::CloseTop);
                    match *asking {
                        0x10 => {
                            *answered = true;
                            self.lodge_event(screen, 0, 5);
                        }
                        0x11 => {
                            *answered = true;
                            if let Some(f) = screen.labelled("TransitionOut") {
                                screen.play(f, true);
                            }
                            let from = self.kind.clone();
                            let next = self.core.flow_next(&from, 6);
                            self.core.go(next);
                        }
                        _ => {}
                    }
                }
                // Yes (button 0): the popup closed.
                0x0F => {
                    *yes = true;
                    if matches!(*asking, 6 | 0x10 | 0x11) {
                        self.core.ops.push(Op::CloseTop);
                    }
                }
                // The popup gone after a Yes: to Save Progress the profile
                // save, then free ride (its `+0x27C` 1); to Quit the save
                // question (0x11); to Save Before Quit the profile save,
                // then the title (2).
                // (The profile save made waiting, its `+0x1C` phase bits 1,
                // and pushed over the lodge: `uistack_push(…, 0, 1)`; its
                // pads the lodge's `+0x15`, `0x1F3F1C`/`0x1F3F58`, which the
                // keyboard for its name listens to in turn.)
                0x16 if *yes && matches!(child, Some(Kind::Popup { .. })) => match *asking {
                    0x10 | 0x11 => {
                        let mut p = self.core.profile_load(3, self.core.player_pads[0]);
                        if let Kind::ProfileLoad(l) = &mut p {
                            l.then = if *asking == 0x10 { 1 } else { 2 };
                        }
                        self.core.ops.push(Op::Push(p));
                    }
                    6 => {
                        *asking = 0x11;
                        self.core.ops.push(Op::Child(confirm("kT_CMNSaveBeforeQuit")));
                    }
                    _ => {}
                },
                _ => {}
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Input, Strings};

    fn press(next: bool, dir: Option<usize>) -> Input {
        let mut i = Input { next, ..Input::default() };
        if let Some(d) = dir {
            i.dirs[d] = true;
        }
        i
    }

    /// The path from the title to a Quick Play race: the title waits out
    /// its 300 ticks, Start goes to the main menu, Quick Play to the
    /// character select (Zoe first), Right then Next picks Moby, Continue
    /// starts the race.
    /// The character setup's Equip Gear: the shop opens on the top
    /// folders; Upper Body, Tops, then Next on the first top puts it on (it
    /// wasn't equipped) and the record's change is asked to be written;
    /// Back twice returns to the top and once more to the character setup.
    #[test]
    fn retail_equip_gear() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let names = crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL"));
        let bolt = ssx3_formats::rider::bolt::parse(&read("DATA/CHAR/BOLTPS2.DAT")).unwrap();
        // Everything owned, the defaults worn.
        let states = (0..10u8)
            .map(|c| {
                let worn: Vec<i16> = bolt.default_outfit(c).iter().map(|i| i.id).collect();
                bolt.items_of(c).map(|i| (i.id, if worn.contains(&i.id) { 0x12 } else { 2 })).collect()
            })
            .collect();
        let mut f = Frontend::new(&ctx, names, 1);
        f.set_wardrobe(charequip::Wardrobe { bolt: Some(std::sync::Arc::new(bolt)), states, money: [0; 10], ..Default::default() });
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_SETUP));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_EQUIP));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(true, None));
        run(&mut f, 30, press(true, None));
        f.take_requests();
        run(&mut f, 30, press(true, None));
        let asked = f.take_requests();
        let Some(Request::Outfit { character: 4, states, .. }) = asked.first() else { panic!("{asked:?}") };
        assert!(states.iter().any(|s| s.1 & 0x14 == 0x14));
        run(&mut f, 30, Input { previous: true, ..Input::default() });
        run(&mut f, 30, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::CHAR_EQUIP));
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::CHAR_SETUP));
    }

    /// `shop-preview` (`docs/mods.md`): in the lodge's Buy Gear, the first
    /// item of the first folder bought, the question whether to put it on
    /// asked over the shop, Yes puts it on (owned, worn and equipped);
    /// without the mod no question.
    #[test]
    fn retail_shop_preview_equip_question() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let bolt = ssx3_formats::rider::bolt::parse(&read("DATA/CHAR/BOLTPS2.DAT")).unwrap();
        let defaults: Vec<i16> = bolt.default_outfit(4).iter().map(|i| i.id).collect();
        let states: Vec<Vec<(i16, u16)>> = (0..10u8)
            .map(|c| {
                let worn: Vec<i16> = bolt.default_outfit(c).iter().map(|i| i.id).collect();
                bolt.items_of(c).map(|i| (i.id, if worn.contains(&i.id) { 0x12 } else { 0 })).collect()
            })
            .collect();
        let bolt = std::sync::Arc::new(bolt);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        for on in [true, false] {
            let f0 = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
            let mut f = f0.reenter_at(&ctx, id::LODGE);
            f.set_wardrobe(charequip::Wardrobe { bolt: Some(bolt.clone()), states: states.clone(), money: [100_000; 10], ..Default::default() });
            f.set_places([0x11; 10], [false; 10]);
            f.set_shop_mod(charequip::ShopMod { preview: on, equip_question: on });
            run(&mut f, 120, Input::default());
            run(&mut f, 20, press(false, Some(1)));
            run(&mut f, 20, press(false, Some(1)));
            run(&mut f, 120, press(true, None));
            assert_eq!(f.top(), Some(id::CHAR_EQUIP));
            run(&mut f, 30, press(true, None));
            run(&mut f, 30, press(true, None));
            run(&mut f, 60, press(true, None));
            assert_eq!(f.top(), Some(id::BUY_POPUP));
            f.take_requests();
            run(&mut f, 120, press(true, None));
            let asked = f.take_requests();
            assert!(matches!(asked.first(), Some(Request::Outfit { character: 4, .. })), "{asked:?}");
            if !on {
                assert_eq!(f.top(), Some(id::CHAR_EQUIP));
                continue;
            }
            assert_eq!(f.top(), Some(id::POPUP));
            run(&mut f, 120, press(true, None));
            assert_eq!(f.top(), Some(id::CHAR_EQUIP));
            let asked = f.take_requests();
            let Some(Request::Outfit { character: 4, states, .. }) = asked.first() else { panic!("{asked:?}") };
            assert!(states.iter().any(|&(id, s)| !defaults.contains(&id) && s & 0x16 == 0x16), "{states:?}");
        }
    }

    /// The lodge (the front end resumed at 39): Buy Gear buys the first
    /// item of the first folder through the buy popup (owned, paid for);
    /// Buy Attributes adds a point and buys it; Return to Game asks to
    /// save, No starts free ride at the last place, out of the lodge.
    #[test]
    fn retail_lodge() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let bolt = ssx3_formats::rider::bolt::parse(&read("DATA/CHAR/BOLTPS2.DAT")).unwrap();
        // The defaults owned and worn, nothing else owned.
        let states = (0..10u8)
            .map(|c| {
                let worn: Vec<i16> = bolt.default_outfit(c).iter().map(|i| i.id).collect();
                bolt.items_of(c).map(|i| (i.id, if worn.contains(&i.id) { 0x12 } else { 0 })).collect()
            })
            .collect();
        let f0 = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let mut f = f0.reenter_at(&ctx, id::LODGE);
        f.set_wardrobe(charequip::Wardrobe { bolt: Some(std::sync::Arc::new(bolt)), states, money: [100_000; 10], ..Default::default() });
        f.set_places([0x11; 10], [false; 10]);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 120, Input::default());
        assert_eq!(f.top(), Some(id::LODGE));
        // Buy Gear (the third), a folder, its first item, Yes.
        run(&mut f, 20, press(false, Some(1)));
        run(&mut f, 20, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_EQUIP));
        run(&mut f, 30, press(true, None));
        run(&mut f, 30, press(true, None));
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::BUY_POPUP));
        f.take_requests();
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_EQUIP));
        let asked = f.take_requests();
        let Some(Request::Outfit { character: 4, money, .. }) = asked.first() else { panic!("{asked:?}") };
        assert!(*money < 100_000);
        // Back to the lodge, Buy Attributes: Right adds a point, Next buys.
        run(&mut f, 30, Input { previous: true, ..Input::default() });
        run(&mut f, 30, Input { previous: true, ..Input::default() });
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::LODGE));
        run(&mut f, 20, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::BUY_ATTRIB));
        run(&mut f, 20, press(false, Some(3)));
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::BUY_POPUP));
        run(&mut f, 120, press(true, None));
        let asked = f.take_requests();
        assert!(matches!(asked.first(), Some(Request::Stats { character: 4, stats, .. }) if stats[1] == 6), "{asked:?}");
        // Back, up to Return to Game: the save question, No: free ride.
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::LODGE));
        for _ in 0..3 {
            run(&mut f, 20, press(false, Some(0)));
        }
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::POPUP));
        run(&mut f, 20, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert!(f.take_requests().contains(&Request::StartRace));
        assert_eq!((f.setup_now().event, f.setup_now().kind), (0x11, 4));
        assert!(f.take_out_of_lodge());
    }

    #[test]
    fn retail_rooms() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let f0 = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let mut f = f0.reenter_at(&ctx, id::LODGE);
        let mut paths = [[[(-1i8, 0u8); 5]; 4]; 3];
        paths[0][0] = [(0, 0), (0, 1), (-1, 0), (-1, 0), (-1, 0)];
        paths[0][1] = [(1, 5), (-1, 0), (-1, 0), (-1, 0), (-1, 0)];
        paths[0][2] = [(0, 0), (0, 0), (-1, 0), (-1, 0), (-1, 0)];
        f.set_room_tables(rooms::Tables { paths, names: crate::reward_list::RewardNames::parse(&read("DATA/BE/RWRDPS2.DAT")).unwrap() });
        let mut r = rooms::Record::default();
        r.paths_done[0][0] = true;
        r.medals[0][0][0] = 1;
        r.best[0][0][0] = 125;
        r.owned = [1, 2, 3, 0, 1, 0];
        r.extra = 0b101;
        f.set_records(vec![r; 10]);
        f.set_places([0x11; 10], [true; 10]);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        let text = |f: &Frontend, name: &str| {
            let s = &f.stack.iter().find(|s| s.active).unwrap().screens[0];
            let k = s.find_name(name).unwrap();
            match &s.elements[k].data {
                ui::Data::Text(t) => String::from_utf16_lossy(&t.lines.concat()),
                _ => String::new(),
            }
        };
        run(&mut f, 120, Input::default());
        for _ in 0..4 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::LODGE_RIDER));
        // Rewards: the counts.
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::REWARDS_ROOM));
        assert_eq!(text(&f, "txtmdl_1"), "1 / 43");
        assert_eq!(text(&f, "txtmdl_4"), "0 / 20");
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::LODGE_RIDER));
        // Trophies: the mountain room, its pass asked for.
        run(&mut f, 20, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::MOUNTAIN_ROOM));
        assert!(f.take_pictures().iter().any(|p| p.id == rooms::PASS_TEXTURE && p.file.ends_with("pass_zoe1.ssh")));
        // Peak 1 (the menu's first): the peak room; the race path, its
        // trophy room.
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::PEAK_ROOM));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::TROPHY_ROOM));
        assert_eq!(f.take_pictures().len(), 5);
        run(&mut f, 20, press(false, Some(1)));
        assert!(text(&f, "stats").contains("02:05"), "{}", text(&f, "stats"));
        // Back through the rooms to the lodge's rider details.
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::LODGE_RIDER));
        // Player Name (three up from Trophies): the keyboard on Enter over
        // "PLAYER 1"; Back twice, a key typed, Enter: the name.
        run(&mut f, 20, press(false, Some(0)));
        run(&mut f, 20, press(false, Some(0)));
        run(&mut f, 20, press(false, Some(0)));
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::KEYBOARD));
        let cursor_black = |f: &Frontend, name: &str| {
            let s = &f.stack[0].screens[0];
            s.elements[s.find_name(name).unwrap()].argb == [1.0, 0.0, 0.0, 0.0]
        };
        assert!(cursor_black(&f, "cursor_enter"));
        run(&mut f, 5, press(false, Some(0)));
        assert!(cursor_black(&f, "cursor_back"), "{}", f.stack.len());
        run(&mut f, 5, press(true, None));
        run(&mut f, 5, press(true, None));
        // Left past the disabled `=` and `-` to `0`, typed over the `1`;
        // right goes back to Back, down past `\` to Enter.
        run(&mut f, 5, press(false, Some(2)));
        assert!(cursor_black(&f, "cursor_0"));
        run(&mut f, 5, press(true, None));
        run(&mut f, 5, press(false, Some(3)));
        assert!(cursor_black(&f, "cursor_back"));
        run(&mut f, 5, press(false, Some(1)));
        assert!(cursor_black(&f, "cursor_enter"));
        f.take_requests();
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::LODGE_RIDER));
        let asked = f.take_requests();
        assert!(asked.contains(&Request::Name { player: 0, name: "PLAYE0".into() }), "{asked:?}");
        // Cheat Characters (three up): Zoe, Brodi and JP; right, chosen:
        // Brodi (10).
        for _ in 0..3 {
            run(&mut f, 20, press(false, Some(0)));
        }
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::CHEAT_CHAR));
        run(&mut f, 20, press(false, Some(3)));
        assert_eq!(text(&f, "nametext"), "Brodi");
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::LODGE_RIDER));
        let asked = f.take_requests();
        assert!(asked.contains(&Request::Cheat { player: 0, id: 10 }), "{asked:?}");
        // Back to the lodge, Music: the audio options; Radio BIG chosen,
        // back to the lodge.
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::LODGE));
        run(&mut f, 20, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::AUDIO));
        run(&mut f, 30, press(true, None));
        assert!(f.take_requests().contains(&Request::RadioMode { player: 0, mode: 0 }));
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::LODGE));
    }

    /// The lodge's Music, Edit Playlist: the radio; the first song (none
    /// owned) bought free through the buy popup, in the playlist; a second
    /// bought; the first taken out again; back: the masks and the audio
    /// options.
    #[test]
    fn retail_radio() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let f0 = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let mut f = f0.reenter_at(&ctx, id::LODGE);
        f.set_songs((0..12).map(|i| radio::Song { title: format!("Song {i}"), artist: format!("Band {i}") }).collect());
        f.set_wardrobe(charequip::Wardrobe { money: [100_000; 10], ..Default::default() });
        f.set_places([0x11; 10], [false; 10]);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        let text = |f: &Frontend, name: &str| {
            let s = &f.stack.iter().find(|s| s.active).unwrap().screens[0];
            let k = s.find_name(name).unwrap();
            match &s.elements[k].data {
                ui::Data::Text(t) => String::from_utf16_lossy(&t.lines.concat()),
                _ => String::new(),
            }
        };
        run(&mut f, 120, Input::default());
        for _ in 0..5 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::AUDIO));
        for _ in 0..4 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::RADIO));
        assert_eq!(text(&f, "songs0"), "Song 0");
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::BUY_POPUP));
        assert_eq!(text(&f, "credits remain"), "6");
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::RADIO));
        run(&mut f, 20, press(false, Some(1)));
        assert_eq!(text(&f, "song by"), "Song by:  Band 1");
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::BUY_POPUP));
        assert_eq!(text(&f, "credits remain"), "5");
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::RADIO), "{:?}", f.stack.iter().map(|s| (s.kind.id(), s.phase, s.active)).collect::<Vec<_>>());
        run(&mut f, 20, press(false, Some(0)));
        run(&mut f, 30, press(true, None));
        f.take_requests();
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::AUDIO));
        let asked = f.take_requests();
        assert!(asked.contains(&Request::Songs { player: 0, character: 4, owned: 0b11, playlist: 0b10, money: 100_000 }), "{asked:?}");
    }

    /// The lodge's rewards room, its first item, the art's gallery: the
    /// first piece owned shows its icon (asked for from the icon file), the next a
    /// dollar sign or a question mark by its peak; right moves the focus;
    /// Back returns to the rewards room.
    #[test]
    fn retail_gallery() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let names = crate::reward_list::RewardNames::parse(&read("DATA/BE/RWRDPS2.DAT")).unwrap();
        let f0 = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let mut f = f0.reenter_at(&ctx, id::LODGE);
        f.set_room_tables(rooms::Tables { paths: [[[(-1, 0); 5]; 4]; 3], names: names.clone() });
        f.set_places([0x11; 10], [false; 10]);
        f.set_wardrobe(charequip::Wardrobe { money: [100_000; 10], ..Default::default() });
        let mut r = rooms::Record::default();
        for k in 0..6 {
            r.items[k] = vec![false; crate::gallery::rewards(&names, k as u32 + 3).len()];
            r.items[k][0] = true;
        }
        f.set_records(vec![r; 10]);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 120, Input::default());
        for _ in 0..4 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::REWARDS_ROOM));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::GALLERY));
        let pics = f.take_pictures();
        // The menu's first item: the art.
        let art = crate::gallery::rewards(&names, 5);
        assert!(pics.iter().any(|p| p.file.ends_with("gallery_icon.ssh") && p.image.as_deref() == Some(&art[0].code.chars().take(4).collect::<String>()[..])), "{pics:?}");
        let s = &f.stack.iter().find(|s| s.active).unwrap().screens[0];
        let k = s.find_name("ic_0_1").unwrap();
        let want = if art[1].peak == 1 { "dollar sign" } else { "questmark" };
        assert!(matches!(&s.elements[k].data, ui::Data::Icon(i) if i.texture == lui.texture(want).copied()));
        run(&mut f, 20, press(false, Some(3)));
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::REWARDS_ROOM));
    }

    /// The lodge's rider details, Uber Tricks: Mute's tricks (those
    /// available: 2–5, the second for sale... the record's), the one
    /// assigned checked; Next on Mute, down to an owned trick, Next: it is
    /// assigned and committed; a trick for sale opens the buy popup.
    #[test]
    fn retail_uber_tricks() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let exe = ssx3_formats::elf::Image::parse(&read("SLES_516.97")).unwrap();
        let tables = crate::ubertricks::Tables::read(&exe).unwrap();
        assert_eq!(tables.slots[1].len(), 6);
        let f0 = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let mut f = f0.reenter_at(&ctx, id::LODGE);
        f.set_uber_tables(tables.clone());
        f.set_places([0x11; 10], [false; 10]);
        f.set_wardrobe(charequip::Wardrobe { money: [100_000; 10], ..Default::default() });
        let mut r = rooms::Record::default();
        // Slot 1 (Mute): trick 2 assigned; 2–5 available, 4 and 5 for sale.
        r.tricks[6] = 0;
        r.tricks[7] = 2;
        r.tricks[8..10].copy_from_slice(&0b11_0000u16.to_le_bytes());
        r.tricks[10..12].copy_from_slice(&0b11_1100u16.to_le_bytes());
        f.set_records(vec![r; 10]);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        let text = |f: &Frontend, name: &str| {
            let s = &f.stack.iter().find(|s| s.active).unwrap().screens[0];
            let k = s.find_name(name).unwrap();
            match &s.elements[k].data {
                ui::Data::Text(t) => String::from_utf16_lossy(&t.lines.concat()),
                _ => String::new(),
            }
        };
        run(&mut f, 120, Input::default());
        for _ in 0..4 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::LODGE_RIDER));
        // Cheat Characters is passed over (none owned).
        for _ in 0..2 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::UBER_TRICKS));
        assert_eq!(text(&f, "Trick00"), tables.slots[1][2].name);
        assert_eq!(text(&f, "Trick01"), tables.slots[1][3].name);
        run(&mut f, 30, press(true, None));
        run(&mut f, 20, press(false, Some(1)));
        f.take_requests();
        run(&mut f, 30, press(true, None));
        let asked = f.take_requests();
        assert!(matches!(asked.first(), Some(Request::Tricks { records, .. }) if records[7] == 3), "{asked:?}");
        run(&mut f, 20, press(false, Some(1)));
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::BUY_POPUP));
    }

    /// The lodge's rider details, Bio: the fourth page's scrolling text
    /// holds the full bio in lines.
    #[test]
    fn retail_bio_scrolls() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let f0 = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let mut f = f0.reenter_at(&ctx, id::LODGE);
        f.set_places([0x11; 10], [false; 10]);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 120, Input::default());
        for _ in 0..4 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::LODGE_RIDER));
        run(&mut f, 20, press(false, Some(0)));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::BIO));
        for _ in 0..3 {
            run(&mut f, 20, press(false, Some(3)));
        }
        let s = &f.stack.iter().find(|s| s.active).unwrap().screens[0];
        let k = s.find_name("BIOAutoScrollText").unwrap();
        let ui::Data::ScrollText(t) = &s.elements[k].data else { panic!() };
        assert!(s.elements[k].is(flag::VISIBLE));
        assert!(t.lines.len() > 3, "{:?}", t.lines.len());
        assert!(t.lines.iter().all(|l| fe.measure_codes(l.iter().copied(), [s.elements[k].scale[0], 1.0], [0.0; 2], false)[2] <= s.elements[k].size[0] + 1.0));
    }

    /// The main menu's Square: the options over it (the menu closed and
    /// kept); Cheat Codes (the sixth) opens the keyboard, Back closes it;
    /// Back leaves the options and the main menu is set up again.
    /// The options' Save and Load: Save Game's profile screen, the name's
    /// keyboard, the busy message and Save complete, back to the screen.
    #[test]
    fn retail_save_game() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let mut f = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        f.set_slot_names(["MARCUS".into(), "PLAYER 2".into()]);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, Input { option: true, ..Input::default() });
        for _ in 0..4 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::SAVE_LOAD));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::PROFILE_LOAD));
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::KEYBOARD));
        f.take_requests();
        run(&mut f, 30, press(true, None));
        let r = f.take_requests();
        assert!(r.contains(&Request::Name { player: 0, name: "MARCUS".into() }), "{r:?}");
        assert_eq!(f.top(), Some(id::POPUP));
        for _ in 0..12 {
            run(&mut f, 10, Input::default());
        }
        let r = f.take_requests();
        assert!(r.contains(&Request::Card(memcard::Job::Save { bind: memcard::Bind::Profile, slot: 0 })), "{r:?}");
        assert_eq!(f.top(), Some(id::POPUP));
        // The manager's 60 ticks of writing (0x11, 0x12), then Save
        // complete.
        for _ in 0..8 {
            run(&mut f, 10, Input::default());
        }
        run(&mut f, 1, press(true, None));
        for _ in 0..12 {
            run(&mut f, 10, Input::default());
        }
        assert_eq!(f.top(), Some(id::SAVE_LOAD));
    }

    /// The lodge's Return to Game, Yes: the profile save over the lodge
    /// listens to the lodge's pads (`+0x15`), so the slot and the name's
    /// keyboard take Cross (with no pads none did, and the game sat in the
    /// keyboard); the save, Save complete and free ride.
    #[test]
    fn retail_lodge_save_progress_takes_input() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let f0 = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let mut f = f0.reenter_at(&ctx, id::LODGE);
        f.set_slot_names(["MARCUS".into(), "PLAYER 2".into()]);
        f.set_places([0x11; 10], [false; 10]);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 120, Input::default());
        assert_eq!(f.top(), Some(id::LODGE));
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::POPUP));
        run(&mut f, 240, press(true, None));
        assert_eq!(f.top(), Some(id::PROFILE_LOAD));
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::KEYBOARD));
        f.take_requests();
        run(&mut f, 30, press(true, None));
        let r = f.take_requests();
        assert!(r.contains(&Request::Name { player: 0, name: "MARCUS".into() }), "{r:?}");
        for _ in 0..12 {
            run(&mut f, 10, Input::default());
        }
        let r = f.take_requests();
        assert!(r.contains(&Request::Card(memcard::Job::Save { bind: memcard::Bind::Profile, slot: 0 })), "{r:?}");
        for _ in 0..8 {
            run(&mut f, 10, Input::default());
        }
        run(&mut f, 1, press(true, None));
        for _ in 0..12 {
            run(&mut f, 10, Input::default());
        }
        assert!(f.take_requests().contains(&Request::StartRace));
        assert_eq!((f.setup_now().event, f.setup_now().kind), (0x11, 4));
    }

    /// Save Game's busy popup over the profile screen: the stack is drawn
    /// from its newest state (`uistack_draw`), so the popup's white
    /// backdrop (layer 9) goes before the profile screen's own background
    /// on that layer, which covers it; the title's bullet stays on the
    /// background (PCSX2, 2026-10-21).
    #[test]
    fn retail_popup_backdrop_under_the_screen_beneath() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let mut f = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        f.set_slot_names(["MARCUS".into(), "PLAYER 2".into()]);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, Input { option: true, ..Input::default() });
        for _ in 0..4 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, press(true, None));
        run(&mut f, 60, press(true, None));
        run(&mut f, 30, press(true, None));
        run(&mut f, 60, Input::default());
        assert_eq!(f.top(), Some(id::POPUP));
        let mut out = ui::Output::default();
        f.draw(&ctx, &mut out);
        // The full-screen grids on layer 9 (25 points, 96 indices): the
        // popup's all white, the profile screen's blue at the top.
        let grids: Vec<(usize, bool)> = out
            .items
            .iter()
            .enumerate()
            .filter_map(|(k, it)| match it {
                ui::Item::Prim(p) if p.layer == 9 && p.verts.len() == 96 => Some((k, p.verts.iter().all(|v| v.rgba[..3] == [1.0; 3]))),
                _ => None,
            })
            .collect();
        let white = grids.iter().find(|g| g.1).expect("the popup's backdrop").0;
        let blue = grids.iter().find(|g| !g.1).expect("the screen's background").0;
        assert!(white < blue, "{grids:?}");
    }

    /// The credits: their strings in the scroll, drawn as it moves.
    #[test]
    fn retail_credits() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/CRAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let mut f = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, Input { option: true, ..Input::default() });
        for _ in 0..6 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 300, press(true, None));
        assert_eq!(f.top(), Some(id::CREDITS));
        let s = f.stack.iter().find(|s| matches!(s.kind, Kind::Credits(_))).unwrap();
        let k = s.screens[0].find_name("TextScroll").unwrap();
        let ui::Data::ScrollText(t) = &s.screens[0].elements[k].data else { panic!() };
        assert!(t.lines.len() > 100, "{}", t.lines.len());
        let mut out = ui::Output::default();
        f.draw(&ctx, &mut out);
        let n = out.quads().count();
        f.stack.retain(|s| matches!(s.kind, Kind::Credits(_)));
        let mut alone = ui::Output::default();
        f.draw(&ctx, &mut alone);
        assert!(n > 0 && alone.quads().count() > 20, "{n} {}", alone.quads().count());
    }

    #[test]
    fn retail_options() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let mut f = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::MAIN_MENU));
        run(&mut f, 120, Input { option: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::OPTIONS));
        for _ in 0..5 {
            run(&mut f, 20, press(false, Some(1)));
        }
        run(&mut f, 60, press(true, None));
        assert_eq!(f.top(), Some(id::KEYBOARD));
        run(&mut f, 60, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::OPTIONS));
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::MAIN_MENU));
    }

    #[test]
    fn retail_title_to_quick_play() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let names = crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL"));
        let mut f = Frontend::new(&ctx, names, 1);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        assert_eq!(f.top(), Some(id::TITLE));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::MAIN_MENU));
        // Quick Play is the first item.
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_SELECT));
        assert_eq!(f.setup_now().mode, 1);
        assert_eq!(f.setup_now().characters[0], 4);
        run(&mut f, 30, press(false, Some(3)));
        assert_eq!(f.setup_now().characters[0], 0);
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_SETUP));
        run(&mut f, 120, press(true, None));
        // The event select: on Peak 1; Peak 2 is shut on a new career
        // (Up is Peak 2: refused).
        assert_eq!(f.top(), Some(id::EVENT_SELECT));
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 30, press(true, None));
        assert_eq!(f.core.map.level, 0);
        assert!(f.take_sounds().contains(&4));
        run(&mut f, 30, press(false, Some(1)));
        // Peak 1, then Freestyle and back, then Race and Metro-City and back
        // up to Snow Jam.
        run(&mut f, 30, press(true, None));
        assert_eq!((f.core.map.level, f.core.map.peak), (1, 0));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(true, None));
        assert_eq!((f.core.map.level, f.core.map.category), (2, 1));
        run(&mut f, 30, Input { previous: true, ..Input::default() });
        assert_eq!(f.core.map.level, 1);
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 30, press(true, None));
        assert_eq!((f.core.map.level, f.core.map.category), (2, 0));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 120, press(true, None));
        assert_eq!((f.setup_now().event, f.setup_now().kind, f.setup_now().event_type), (0, 0, 0));
        assert_eq!(f.setup_now().course(), "ARA1");
        // The rules: a race's eleven, on Continue. Down to Super AI, Right turns it on; Head Start's Left
        // from Off takes 3 s; back up to Continue and Next starts the race.
        assert_eq!(f.top(), Some(id::RULES));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(false, Some(3)));
        assert_eq!(f.setup_now().rules.race, 1 << 2);
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(false, Some(2)));
        assert_eq!(f.setup_now().rules.head_start, 3);
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 30, press(false, Some(0)));
        run(&mut f, 120, press(true, None));
        assert!(f.take_requests().contains(&Request::StartRace));
    }

    /// Bonus Material (the main menu's fourth item, two Downs from Quick
    /// Play): `146Bonusmat`, its items the three trailers in the
    /// video player, Back the main menu.
    #[test]
    fn retail_bonus_material() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let names = crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL"));
        let mut f = Frontend::new(&ctx, names, 1);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::MAIN_MENU));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::BONUS));
        f.take_requests();
        run(&mut f, 30, press(true, None));
        assert!(f.take_requests().contains(&Request::Video(BONUS_TRAILERS[0].to_string())));
        // The player on the stack until skipped (Triangle) or ended.
        assert_eq!(f.top(), Some(id::VIDEO));
        assert!(f.video_playing());
        run(&mut f, 30, Input { previous: true, ..Input::default() });
        assert!(f.take_requests().contains(&Request::VideoEnd));
        assert_eq!(f.top(), Some(id::BONUS));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(true, None));
        assert!(f.take_requests().contains(&Request::Video(BONUS_TRAILERS[1].to_string())));
        f.set_video_ended(true);
        run(&mut f, 30, Input::default());
        assert!(f.take_requests().contains(&Request::VideoEnd));
        assert_eq!(f.top(), Some(id::BONUS));
        run(&mut f, 120, Input { previous: true, ..Input::default() });
        assert_eq!(f.top(), Some(id::MAIN_MENU));
    }

    /// World Circuit (Conquer The Mountain, the second item): the character
    /// select starts the game at once, free riding from the character's last
    /// place, Happiness on a new career.
    #[test]
    fn retail_world_circuit_rides_from_the_last_place() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let mut f = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 1);
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!((f.top(), f.setup_now().mode), (Some(id::CHAR_SELECT), 0));
        run(&mut f, 120, press(true, None));
        assert!(f.take_requests().contains(&Request::StartRace));
        let s = f.setup_now();
        assert_eq!((s.event, s.kind, s.event_type, s.course()), (14, 4, 12, "ABC1"));
    }

    /// Multi Play with two pads: both players' characters, the event, then
    /// the bragging rights, where each pad drives its own column and the
    /// race starts once both have confirmed.
    #[test]
    fn retail_multi_play_through_the_bragging_rights() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let lui = ssx3_formats::lui::parse(&read("DATA/UI/FE.LUI")).unwrap();
        let strings = Strings(vec![ssx3_formats::loc::parse(&read("DATA/LOCALE/CMNAMER.LOC")).unwrap(), ssx3_formats::loc::parse(&read("DATA/LOCALE/FEAMER.LOC")).unwrap()]);
        let font = |n: &str| crate::Metrics::new(&ssx3_formats::sfn::parse(&read(&format!("DATA/FONTS/{n}.SFN"))).unwrap());
        let (fe, hud) = (font("FEFONT"), font("HUDFONT"));
        let ctx = Ctx { lui: &lui, strings: &strings, fonts: [&fe, &hud] };
        let mut f = Frontend::new(&ctx, crate::overlay::first_names(&read("DATA/BE/CHARDB.DBL")), 2);
        f.set_full_names(crate::loading::full_names(&read("DATA/BE/CHARDB.DBL")));
        let run = |f: &mut Frontend, n: usize, input: Input| {
            f.tick(&ctx, &input, input != Input::default());
            for _ in 1..n {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        // A button on one pad alone.
        let pad = |f: &mut Frontend, p: usize, input: Input| {
            let mut pads = [Input::default(); 2];
            pads[p] = input;
            f.set_pad_inputs(pads);
            f.tick(&ctx, &input, true);
            for _ in 1..30 {
                f.tick(&ctx, &Input::default(), false);
            }
        };
        run(&mut f, 320, Input::default());
        run(&mut f, 120, press(true, None));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 30, press(false, Some(1)));
        run(&mut f, 120, press(true, None));
        assert_eq!((f.top(), f.setup_now().mode), (Some(id::CHAR_SELECT), 2));
        // Player 1 chooses with pad 0 and sets up; player 2's character
        // select doesn't hear pad 0 (`fe_charselect_new`'s mask), but pad 1.
        run(&mut f, 120, press(true, None));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_SELECT));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_SELECT));
        pad(&mut f, 1, press(true, None));
        for _ in 1..4 {
            f.tick(&ctx, &Input::default(), false);
        }
        run(&mut f, 120, Input::default());
        assert_eq!(f.setup_now().pads, [0, 1]);
        // Player 2's character setup hears its own pad alone
        // (`fe_custom_pads`).
        run(&mut f, 120, press(true, None));
        assert_eq!(f.top(), Some(id::CHAR_SETUP));
        pad(&mut f, 1, press(true, None));
        run(&mut f, 90, Input::default());
        assert_eq!(f.top(), Some(id::EVENT_SELECT));
        // Peak 1, Race, Snow Jam (as in Quick Play).
        run(&mut f, 30, press(true, None));
        run(&mut f, 30, press(true, None));
        run(&mut f, 120, press(true, None));
        assert_eq!(f.setup_now().event_type, 0);
        assert_eq!(f.top(), Some(id::RULES));
        assert!(matches!(f.stack[0].kind, Kind::Brag(_)));
        // Player 1 gives a head start (Right on the first row: 5 s), then
        // confirms; player 2 takes no uber (down three rows, Right).
        pad(&mut f, 0, press(false, Some(3)));
        assert_eq!(f.setup_now().rules.ahead, [0, 5]);
        pad(&mut f, 0, press(true, None));
        assert_eq!(f.stack[0].phase, 5);
        pad(&mut f, 1, press(false, Some(1)));
        pad(&mut f, 1, press(false, Some(1)));
        pad(&mut f, 1, press(false, Some(1)));
        pad(&mut f, 1, press(false, Some(3)));
        assert_eq!(f.setup_now().rules.second, 1 << 4);
        // Player 1's column is confirmed: its Right does nothing, its
        // Triangle opens it again; confirmed again, player 2's confirm
        // starts the race.
        pad(&mut f, 0, press(false, Some(3)));
        assert_eq!(f.setup_now().rules.ahead, [0, 5]);
        pad(&mut f, 0, Input { previous: true, ..Input::default() });
        pad(&mut f, 0, press(true, None));
        assert!(!f.take_requests().contains(&Request::StartRace));
        pad(&mut f, 1, press(true, None));
        assert!(f.take_requests().contains(&Request::StartRace));
    }

    /// `fe_rules_set` and `0x192278` agree, and a rule turned on turns off
    /// the ones it doesn't allow.
    #[test]
    fn rules_bits() {
        let mut r = Rules::default();
        for rule in 1..15 {
            r.set(rule, 1);
            assert_eq!(r.get(rule), 1, "rule {rule}");
            r.set(rule, 0);
            assert_eq!(r.get(rule), 0);
        }
        r.set(2, -5);
        assert_eq!(r.head_start, -5);
        r.set(14, 1);
        assert_eq!(r.flags, 1 << 5);
        // Unlimited Boost (4) allows neither Start Event Full Boost (3), No
        // Boost (5), KO Boost Only (6) nor Leak Adrenaline (14).
        assert_eq!(RULE_ALLOWS[4] << 1 & (1 << 3 | 1 << 5 | 1 << 6 | 1 << 14), 0);
    }
}
