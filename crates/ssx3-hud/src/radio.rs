//! The radio (`cFEStateRequestLine`, id 17, 0x210 bytes, vtable `0x468FB8`;
//! `docs/code/frontend.md` *The audio options and the radio*): the audio
//! options' Edit Playlist. A list of the songs the front end offers (the
//! music's ADDTOFE songs, the sound object's `+0x504`), the owned ones
//! first; an owned song goes in or out of the character's playlist, one not
//! owned is bought through the buy popup when buying is allowed (the
//! lodge's), the first six free and 5,000 each after.
//!
//! Its fields: `+0x44` the player, `+0x48` the character, `+0x4C` the
//! songs in the order shown, `+0x14C` their count, `+0x150` the first
//! shown, `+0x158` the playlist, `+0x160` the songs owned, `+0x168` the
//! money, `+0x16C` buying allowed, `+0x170` `Menu0000`, `+0x174` the rows
//! `songs0`–`7`, `+0x194` their boxes `0box`–`7box`, `+0x1BC` the free
//! songs' icons `0free`–`5free`, `+0x1D4` `song by`, `+0x1D8`
//! `cost_answer`, `+0x1DC` `cost`, `+0x1E0` `you have_answer`, `+0x1E4`
//! `song list`, `+0x1E8` `helptext`, `+0x1EC`/`+0x1F0` the arrows,
//! `+0x1F4` `btext_select`, `+0x1F8` `ps2x`, `+0x1FC` `btext_preview`,
//! `+0x200` `ps2sq`, `+0x204`… the boxes' textures (`checkbox`, `empty
//! box`, `yell_dollar sign`).

use crate::charequip::money;
use crate::eventselect::printf;
use crate::lodge::{BuyDesc, Text};
use crate::ui::{self, Ctx, Screen};
use ssx3_formats::lui::name_hash;

/// A song's price past the free ones (`fe_radio_song_price`, `0x198B20`:
/// 0x1388 whatever the song).
pub const SONG_PRICE: i32 = 5000;
/// The songs given free (the owned count below six).
const FREE_SONGS: u32 = 6;
/// The rows shown.
const ROWS: usize = 8;

/// A song's title and artist (`music_song_title`, `music_song_artist`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Song {
    pub title: String,
    pub artist: String,
}

/// What the radio asks of the front end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RadioOut {
    None,
    /// The buy popup over it (`fe_radio_open_buy`, `0x1989C0`).
    Buy(Box<BuyDesc>),
    /// Back: both masks stored and the playlist given the sound object; the
    /// audio options in its place (`fe_audioopt_new(…, player, may_buy)`).
    Close,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Radio {
    pub player: u8,
    pub character: u8,
    pub may_buy: bool,
    /// `+0x4C`: the songs in the order shown; `+0x150` the first shown.
    order: Vec<usize>,
    first: usize,
    pub playlist: u64,
    pub owned: u64,
    pub money: i32,
    songs: Vec<Song>,
    /// The setup's mode (`0x535611`, 0 World Circuit), which the help reads.
    mode: u8,
    /// In a race (a GameModule: `143radio_pda`, the HUD hidden; Square
    /// plays an owned song instead of previewing).
    pub race: bool,
}

fn has(mask: u64, song: usize) -> bool {
    song < 64 && mask >> song & 1 != 0
}

fn bit(song: usize) -> u64 {
    if song < 64 { 1 << song } else { 0 }
}

impl Radio {
    /// `fe_radio_new` (`0x196BC8(…, player, may_buy)`): the slot's character,
    /// its money, songs owned and playlist; the count the songs offered
    /// (`songs`); then the order (`0x197B10`): the owned songs by index,
    /// then the others.
    pub fn new(player: u8, character: u8, may_buy: bool, record: &crate::rooms::Record, money: i32, songs: Vec<Song>, mode: u8) -> Radio {
        Radio::with_masks(player, character, may_buy, (record.songs_owned, record.songs), money, songs, mode)
    }

    /// [`Radio::new`] from the two masks (songs owned, playlist).
    pub fn with_masks(player: u8, character: u8, may_buy: bool, (owned, playlist): (u64, u64), money: i32, songs: Vec<Song>, mode: u8) -> Radio {
        let n = songs.len().min(64);
        let order = (0..n).filter(|&s| has(owned, s)).chain((0..n).filter(|&s| !has(owned, s))).collect();
        Radio { player, character, may_buy, order, first: 0, playlist, owned, money, songs, mode, race: false }
    }

    fn count(&self) -> usize {
        self.order.len()
    }

    fn owned_count(&self) -> u32 {
        self.owned.count_ones()
    }

    /// Too poor for a song past the free ones.
    fn priced_out(&self) -> bool {
        self.money < SONG_PRICE && self.owned_count() > FREE_SONGS - 1
    }

    fn song_at(&self, i: usize) -> Option<usize> {
        self.order.get(i).copied()
    }

    /// The state's setup (`fe_radio_setup`, `0x196DE8`) after the screen is
    /// loaded: `Menu0000` over the songs (`ui_menu_set_count`).
    pub fn setup(&self, screen: &mut Screen) {
        if let Some(m) = screen.find_name("Menu0000") {
            screen.menu_set_count(m, self.count() as u8);
        }
    }

    /// Each object as it is made (`0x196FD0`).
    pub fn object_made(&self, ctx: &Ctx, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        let is = |n: &str| h == name_hash(n);
        if is("CurrentSong") || is("CurrentArtist") {
            screen.set_text_raw(k, "");
        } else if is("num_songs") || is("singer") || is("song by") || is("btext_select") || is("ps2x") {
            screen.set_drawn(k, false);
        } else if is("song list") {
            self.show_list_count(ctx, screen, k);
        } else if is("cost") || is("you have") || is("cost_answer") || is("you have_answer") {
            // Hidden without buying; the answers emptied and the money.
            if is("cost_answer") {
                screen.set_text_raw(k, "");
            } else if is("you have_answer") {
                screen.set_text_raw(k, &money(self.money));
            }
            if !self.may_buy {
                screen.set_drawn(k, false);
            }
        } else if is("free songs") {
            // Left as the screen has it while buying with free songs left.
            if !self.may_buy || self.owned_count() >= FREE_SONGS {
                screen.set_drawn(k, false);
            }
        } else if is("btext_preview") || is("ps2sq") {
            screen.set_drawn(k, true);
        } else if let Some(i) = (0..ROWS).find(|i| is(&format!("songs{i}")) || is(&format!("{i}box"))) {
            screen.set_drawn(k, false);
            screen.elements[k].value = i as u32;
        } else if let Some(i) = (0..FREE_SONGS).find(|i| is(&format!("{i}free"))) {
            screen.set_drawn(k, self.may_buy && self.owned_count() < FREE_SONGS - i);
        }
    }

    /// `song list`: `kT_OVRCMNSongsInList` with the playlist's count
    /// (`0x198150`).
    fn show_list_count(&self, ctx: &Ctx, screen: &mut Screen, k: usize) {
        let f = ctx.strings.get(name_hash("kT_OVRCMNSongsInList")).unwrap_or("%d");
        screen.set_text_raw(k, &printf(f, &[self.playlist.count_ones().to_string()]));
    }

    /// The rows from the first shown (`0x197BC0`): the titles (`0x197C00`),
    /// the boxes (`0x197CD8`), the arrows (`0x197DF0`) and the count
    /// (`0x198150`).
    fn show_rows(&self, ctx: &Ctx, screen: &mut Screen) {
        for i in 0..ROWS {
            let song = self.song_at(self.first + i);
            if let Some(k) = screen.find_name(&format!("songs{i}")) {
                screen.set_drawn(k, song.is_some());
                if let Some(s) = song {
                    let title = self.songs.get(s).map(|s| s.title.clone()).unwrap_or_default();
                    screen.set_text_raw(k, &title);
                }
            }
        }
        self.show_boxes(ctx, screen);
        self.show_arrows(screen);
        if let Some(k) = screen.find_name("song list") {
            self.show_list_count(ctx, screen, k);
        }
    }

    /// `0x197CD8`: each row's box hidden, then shown for a song: `checkbox`
    /// in the playlist, `empty box` owned, `yell_dollar sign` for sale.
    fn show_boxes(&self, ctx: &Ctx, screen: &mut Screen) {
        for i in 0..ROWS {
            let Some(k) = screen.find_name(&format!("{i}box")) else { continue };
            screen.set_drawn(k, false);
            let Some(s) = self.song_at(self.first + i) else { continue };
            screen.set_drawn(k, true);
            let texture = if has(self.playlist, s) {
                "checkbox"
            } else if has(self.owned, s) {
                "empty box"
            } else {
                "yell_dollar sign"
            };
            if let ui::Data::Icon(icon) = &mut screen.elements[k].data {
                icon.texture = ctx.lui.texture(texture).copied();
                icon.loaded = None;
            }
        }
    }

    /// `0x197DF0`: `arr_up` while scrolled, `arr_down` while more follow.
    fn show_arrows(&self, screen: &mut Screen) {
        if let Some(k) = screen.find_name("arr_up") {
            screen.set_drawn(k, self.first != 0);
        }
        if let Some(k) = screen.find_name("arr_down") {
            screen.set_drawn(k, self.first + ROWS < self.count());
        }
    }

    /// `0x1985E8`: `you have_answer` the money.
    fn show_money(&self, screen: &mut Screen) {
        if let Some(k) = screen.find_name("you have_answer") {
            screen.set_text_raw(k, &money(self.money));
        }
    }

    /// `0x198628`: the free songs' icons, as many as remain while buying.
    fn show_free(&self, screen: &mut Screen) {
        for i in 0..FREE_SONGS {
            if let Some(k) = screen.find_name(&format!("{i}free")) {
                screen.set_drawn(k, self.may_buy && self.owned_count() < FREE_SONGS - i);
            }
        }
    }

    /// The start (`0x196F38`, after `fe_state_start_restore_menu`, which
    /// finds no `Menu` here): the first shown 0, the rows, the playing song
    /// (`0x197EA8`: `CurrentSong`, `CurrentArtist`, which only
    /// `143radio_pda` has), the buttons and the help for song 0.
    pub fn start(&mut self, ctx: &Ctx, screen: &mut Screen) {
        self.first = 0;
        self.show_rows(ctx, screen);
        self.show_buttons(screen, 0);
        self.show_help(screen, 0);
    }

    /// `fe_radio_show_playing` (`0x197EA8`), with `CurrentSong` and
    /// `CurrentArtist` (`143radio_pda`'s): the playlist's current song
    /// (the sound object's `+0x508`) within the songs offered, its title
    /// in `kT_16NowPlaying` and its artist in `kT_16Artist`, each hidden
    /// when empty; past the songs both hidden.
    pub fn show_playing(&self, ctx: &Ctx, screen: &mut Screen, current: usize) {
        let (Some(t), Some(a)) = (screen.find_name("CurrentSong"), screen.find_name("CurrentArtist")) else { return };
        let Some(song) = self.songs.get(current).filter(|_| current < self.songs.len()) else {
            screen.set_drawn(t, false);
            screen.set_drawn(a, false);
            return;
        };
        for (k, text, key) in [(t, &song.title, "kT_16NowPlaying"), (a, &song.artist, "kT_16Artist")] {
            if text.is_empty() {
                screen.set_drawn(k, false);
            } else {
                screen.set_drawn(k, true);
                let f = ctx.strings.get(name_hash(key)).unwrap_or("%s");
                screen.set_text_raw(k, &printf(f, std::slice::from_ref(text)));
            }
        }
    }

    /// The transition in (`0x196F88`): entering again, the arrows, the
    /// buttons and help for song 0; not done.
    pub fn transition_in(&self, screen: &mut Screen, again: bool) -> bool {
        if again {
            self.show_arrows(screen);
            self.show_buttons(screen, 0);
            self.show_help(screen, 0);
        }
        false
    }

    /// `fe_radio_show_song` (`0x198708`): `song by` shown with
    /// `kT_OVRCMNSongBy` and the artist; `cost_answer`: owned, empty and
    /// `cost` hidden; past the free songs the price, else `kT_OVRCMNFree`,
    /// `cost` shown while buying.
    fn show_song(&self, ctx: &Ctx, screen: &mut Screen, song: usize) {
        if let Some(k) = screen.find_name("song by") {
            let f = ctx.strings.get(name_hash("kT_OVRCMNSongBy")).unwrap_or("%s");
            let artist = self.songs.get(song).map(|s| s.artist.clone()).unwrap_or_default();
            screen.set_drawn(k, true);
            screen.set_text_raw(k, &printf(f, &[artist]));
        }
        let Some(k) = screen.find_name("cost_answer") else { return };
        let cost = screen.find_name("cost");
        let shown = if has(self.owned, song) {
            screen.set_text_raw(k, "");
            Some(false)
        } else if self.owned_count() > FREE_SONGS - 1 {
            screen.set_text_raw(k, &money(SONG_PRICE));
            self.may_buy.then_some(true)
        } else {
            screen.set_text_key(k, name_hash("kT_OVRCMNFree"));
            self.may_buy.then_some(true)
        };
        if let (Some(on), Some(c)) = (shown, cost) {
            screen.set_drawn(c, on);
        }
    }

    /// The help for a song (`0x198230`): owned, `kT_HELPAudio1SongMin` when
    /// it is the playlist's only one (or the playlist is empty), else
    /// `kT_HELPAUDIOAddRem`; for sale while buying, `kT_16SaveMoreCarsh`
    /// when too poor, else `kT_HELPAUDIOAvailBuy`; for sale otherwise,
    /// `kT_CMNHELPBuySongCTM` outside World Circuit, `kT_FAQRADIOBA` in it.
    fn show_help(&self, screen: &mut Screen, song: usize) {
        let Some(k) = screen.find_name("helptext") else { return };
        let key = if has(self.owned, song) {
            if self.playlist & !bit(song) == 0 { "kT_HELPAudio1SongMin" } else { "kT_HELPAUDIOAddRem" }
        } else if self.may_buy {
            if self.priced_out() { "kT_16SaveMoreCarsh" } else { "kT_HELPAUDIOAvailBuy" }
        } else if self.mode != 0 {
            "kT_CMNHELPBuySongCTM"
        } else {
            "kT_FAQRADIOBA"
        };
        screen.set_text_key(k, name_hash(key));
    }

    /// The button help (`0x198378`): `btext_select` (with `ps2x`) hidden,
    /// then shown with `kT_16BuyMusicTracks` for a song that may be bought,
    /// `kT_BTNRemSong` for one in a playlist of others, `kT_BTNAddSong` for
    /// an owned one out of it; the preview's (`btext_preview`, `ps2sq`)
    /// shown in the front end (in a race only for an owned song).
    fn show_buttons(&self, screen: &mut Screen, song: usize) {
        if let Some(sel) = screen.find_name("btext_select") {
            screen.set_text_raw(sel, " ");
            screen.set_drawn(sel, false);
            if let Some(x) = screen.find_name("ps2x") {
                screen.set_drawn(x, false);
            }
            let key = if !has(self.owned, song) {
                (self.may_buy && !self.priced_out()).then_some("kT_16BuyMusicTracks")
            } else if self.playlist & !bit(song) == 0 {
                (!has(self.playlist, song)).then_some("kT_BTNAddSong")
            } else if has(self.playlist, song) {
                Some("kT_BTNRemSong")
            } else {
                Some("kT_BTNAddSong")
            };
            if let Some(key) = key {
                screen.set_text_key(sel, name_hash(key));
                screen.set_drawn(sel, true);
                if let Some(x) = screen.find_name("ps2x") {
                    screen.set_drawn(x, true);
                }
            }
        }
        let preview = !self.race || has(self.owned, song);
        for name in ["btext_preview", "ps2sq"] {
            if let Some(k) = screen.find_name(name) {
                screen.set_drawn(k, preview);
            }
        }
    }

    /// The element events (`fe_radio_event`, `0x197538`). Focus (1) on a
    /// row: its song's details, help and buttons. Chosen (5): a song for
    /// sale, while buying and not too poor, opens the buy popup; an owned
    /// one goes in or out of the playlist, unless it is the playlist's last;
    /// then the buttons. Back (6): closed.
    pub fn event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) -> RadioOut {
        let row = screen.elements[element].value as usize;
        match event {
            1 => {
                let Some(s) = self.song_at(self.first + row) else { return RadioOut::None };
                self.show_song(ctx, screen, s);
                self.show_help(screen, s);
                self.show_buttons(screen, s);
                RadioOut::None
            }
            5 => {
                let Some(s) = self.song_at(self.first + row) else { return RadioOut::None };
                let mut out = RadioOut::None;
                if !has(self.owned, s) {
                    if self.may_buy && !self.priced_out() {
                        out = RadioOut::Buy(Box::new(self.buy_desc(s)));
                    }
                } else if self.playlist == 0 || self.playlist & !bit(s) != 0 {
                    self.playlist ^= bit(s);
                    self.show_boxes(ctx, screen);
                    if let Some(k) = screen.find_name("song list") {
                        self.show_list_count(ctx, screen, k);
                    }
                }
                self.show_buttons(screen, s);
                out
            }
            6 => RadioOut::Close,
            _ => RadioOut::None,
        }
    }

    /// `fe_radio_open_buy` (`0x1989C0`): the buy popup's description, the
    /// song's title as its name and `kT_OVRSong` its type; with free songs
    /// left (`0x1CA948`) their count as credits and `kT_OVRCMNBuySongCredit`,
    /// else (`0x1CA9C8`) the price, the money, no credits (−1) and
    /// `kT_16BuyMusicTrack`.
    fn buy_desc(&self, song: usize) -> BuyDesc {
        let name = Text::Raw(self.songs.get(song).map(|s| s.title.clone()).unwrap_or_default());
        let n = self.owned_count();
        if n < FREE_SONGS {
            BuyDesc { cost: 0, money: 0, credits: (FREE_SONGS - n) as i32, name, kind: Text::Key("kT_OVRSong"), question: Text::Key("kT_OVRCMNBuySongCredit") }
        } else {
            BuyDesc { cost: SONG_PRICE, money: self.money, credits: -1, name, kind: Text::Key("kT_OVRSong"), question: Text::Key("kT_16BuyMusicTrack") }
        }
    }

    /// The buy popup closed with Yes (`fe_radio_child_news`, `0x197A10`) on
    /// the menu's song (`selected`, from the start of the list):
    /// `fe_radio_buy_song` (`0x198910`: `reward_grant_song`, 5,000 paid past
    /// the free six, the song owned and put in the playlist), then the rows,
    /// the song, the money, the free icons, the buttons and the help. The
    /// order isn't made again: the song stays where it was.
    pub fn bought(&mut self, ctx: &Ctx, screen: &mut Screen, selected: usize) {
        let Some(s) = self.song_at(selected) else { return };
        if self.owned_count() > FREE_SONGS - 1 {
            self.money -= SONG_PRICE;
        }
        self.owned |= bit(s);
        self.playlist |= bit(s);
        self.show_rows(ctx, screen);
        self.show_song(ctx, screen, s);
        self.show_money(screen);
        self.show_free(screen);
        self.show_buttons(screen, s);
        self.show_help(screen, s);
    }

    /// The menu's answers (`0x197808`): chosen (6) on a song, the thread
    /// and sound (0x101) where the choice does something and the refusal
    /// (0x10) where it doesn't (the playlist's last; for sale without
    /// buying, or too poor); the window scrolled (4), the rows from `index`;
    /// the preview (8, Square) asks for the song (`music_preview`
    /// `0x2B46A0` in the front end); 9 nothing; else 0x101.
    pub fn answer(&mut self, ctx: &Ctx, screen: &mut Screen, n: u32, index: u8) -> (u32, Option<usize>) {
        let index = usize::from(index);
        match n {
            6 => {
                let s = self.song_at(self.first + index).unwrap_or(64);
                let ok = if self.playlist & !bit(s) == 0 {
                    self.may_buy && !has(self.owned, s)
                } else if !self.may_buy {
                    has(self.owned, s)
                } else {
                    !self.priced_out()
                };
                (if ok { 0x101 } else { 0x10 }, None)
            }
            4 => {
                self.first = index;
                self.show_rows(ctx, screen);
                (0x101, None)
            }
            // In a race (`0x1979A8`): an owned song becomes the playing one
            // (the caller's `music_start_race`, then `0x197EA8`), any other
            // refused.
            8 if self.race => match self.song_at(self.first + index) {
                Some(s) if has(self.owned, s) => (0x101, Some(s)),
                Some(_) => (0x10, None),
                None => (0x101, None),
            },
            8 => (0x101, self.song_at(self.first + index)),
            9 => (0, None),
            _ => (0x101, None),
        }
    }
}
