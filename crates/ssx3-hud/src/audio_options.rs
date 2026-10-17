//! The audio options in a race (`cFEStateAudioOptions`, id 16, vtable
//! `0x469088`, 0x80 bytes; `docs/code/frontend.md` *The audio options and
//! the radio*, read again 2026-10-11 for the race): the pause menu's Audio
//! pushes the front end's state on the overlays' stack
//! (`fe_audioopt_new(…, 0, 0)`: player 0, no editing), on `142audio_pda`.
//! Four radio modes with a check box each: Radio BIG (0), Custom Playlist
//! with the DJ (1) and without (3), only with a playlist, and BIG Mountain
//! Ambience (2); the choice stored for the character (`0x158868`, its
//! record's `+0xF80`) and applied (`music_set_radio_mode`).
//!
//! Its fields: `+0x44` the player, `+0x4C`… the boxes by mode (`0box` 0,
//! `2box` 1, `1box` 2, `3box` 3), `+0x5C` `checkbox`, `+0x60` `empty box`,
//! `+0x64` `edit req`, `+0x68` `request line`, `+0x6C` `playlist`, `+0x70`
//! the character, `+0x74` editing allowed, `+0x78` the mode, `+0x7C` a
//! playlist (`0x158828`: its 64-bit mask at `+0xF78` has a song).

use crate::ui::{self, Ctx, Screen, flag};
use ssx3_formats::lui::name_hash;

/// The boxes by mode (`fe_audioopt_object`, `0x196578`).
const BOXES: [&str; 4] = ["0box", "2box", "1box", "3box"];

/// The items and their values (`+0x18`).
const ITEMS: [(&str, u32); 5] = [("radio big", 0), ("request line", 1), ("big mountain", 2), ("playlist", 3), ("edit req", 4)];

/// What a chosen item asks of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AudioOut {
    None,
    /// The mode stored for the character and applied (`0x158868`,
    /// `music_set_radio_mode`).
    Mode(u32),
    /// Back: stored and applied, then the state closed
    /// (`uistack_close_top`), or in the front end the flow's back.
    Close(u32),
    /// Edit Playlist in the front end: the radio (`fe_radio_new`) in its
    /// place.
    Radio,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct AudioOptions {
    pub mode: u32,
    playlist: bool,
    may_edit: bool,
    /// Opened over a race (the game manager's `+0x84`).
    race: bool,
}

fn find(s: &Screen, name: &str) -> Option<usize> {
    s.find_name(name)
}

impl AudioOptions {
    /// The constructor (`fe_audioopt_new`, `0x196028`) and, as the objects
    /// are made (`fe_audioopt_object`), each box `checkbox` for the mode
    /// held, else `empty box`, and the items' values. The setup
    /// (`0x196180`) tells the HUD message 3 (its hide count up).
    pub fn setup(ctx: &Ctx, screen: &mut Screen, mode: u32, playlist: bool) -> AudioOptions {
        let a = AudioOptions { mode, playlist, may_edit: false, race: true };
        for (m, name) in BOXES.iter().enumerate() {
            a.set_box(ctx, screen, name, m as u32 == mode);
        }
        for (name, v) in ITEMS {
            if let Some(k) = find(screen, name) {
                screen.elements[k].value = v;
            }
        }
        a
    }

    /// The front end's (`fe_audioopt_new(…, player, may_edit)` from the
    /// character setup with 0, the lodge with 1; `140audio` loaded, the
    /// music's screen 4 not ported): as [`AudioOptions::setup`].
    pub fn setup_fe(ctx: &Ctx, screen: &mut Screen, mode: u32, playlist: bool, may_edit: bool) -> AudioOptions {
        let mut a = AudioOptions::setup(ctx, screen, mode, playlist);
        a.may_edit = may_edit;
        a.race = false;
        a
    }

    fn set_box(&self, ctx: &Ctx, screen: &mut Screen, name: &str, on: bool) {
        if let Some(k) = find(screen, name)
            && let ui::Data::Icon(i) = &mut screen.elements[k].data
        {
            i.texture = ctx.lui.texture(if on { "checkbox" } else { "empty box" }).copied();
            i.loaded = None;
        }
    }

    /// The parts a playlist needs (and `edit req` without editing).
    fn unavailable(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if !self.playlist {
            v.extend(["request line", "playlist", "2box", "3box"]);
            if !self.may_edit {
                v.push("edit req");
            }
        }
        v
    }

    /// The transition in (`0x1962E0`), entering again: without a playlist
    /// those parts hidden. Never done.
    pub fn transition_in(&self, screen: &mut Screen, again: bool) -> bool {
        if again {
            for name in self.unavailable() {
                if let Some(k) = find(screen, name) {
                    screen.elements[k].set(flag::VISIBLE, false);
                }
            }
        }
        false
    }

    /// The start (`0x1963B0`, before `fe_state_start_restore_menu`):
    /// without a playlist those parts shown, the texts greyed (`+0xD4`,
    /// the text's `+0x74` bit 5) and disabled (`+0x34`, bit 3), the boxes
    /// coloured `0x4C60D8`.
    pub fn start(&self, screen: &mut Screen) {
        for name in self.unavailable() {
            let Some(k) = find(screen, name) else { continue };
            screen.elements[k].set(flag::VISIBLE, true);
            if name.ends_with("box") {
                screen.elements[k].argb = DISABLED_BOX;
            } else {
                screen.set_greyed(k, true);
                screen.elements[k].set(flag::ENABLED, false);
            }
        }
    }

    /// The element events (`fe_audioopt_event`, `0x196718`). Focus: the
    /// help line by the item (a playlist mode or Edit Playlist without a
    /// playlist: in a race `kT_HELPAUDIOCreateInLodge`, in the front end
    /// `kT_HELPAUDIOCreate` with editing else `kT_HELPAUDIOCreateInCTM`),
    /// and in a race the playlist items enabled only while focused when
    /// unavailable. Chosen: Radio BIG and BIG Mountain, or with a playlist
    /// its two, become the mode (the boxes swapped); Edit Playlist (with
    /// editing or a playlist) opens the radio (`cFEStateRequestLine`,
    /// `16radio` or `143radio_pda`), which the port hasn't in a race.
    /// Back: the mode, then closed (in a race) or the flow's back.
    pub fn event(&mut self, ctx: &Ctx, screen: &mut Screen, element: usize, event: u32) -> AudioOut {
        let value = screen.elements[element].value;
        match event {
            5 => {
                if value == 4 && !self.race && (self.may_edit || self.playlist) {
                    return AudioOut::Radio;
                }
                let allowed = match value {
                    0 | 2 => true,
                    1 | 3 => self.playlist,
                    _ => false,
                };
                if !allowed {
                    return AudioOut::None;
                }
                self.set_box(ctx, screen, BOXES[self.mode as usize & 3], false);
                self.mode = value;
                self.set_box(ctx, screen, BOXES[value as usize], true);
                AudioOut::Mode(value)
            }
            6 => AudioOut::Close(self.mode),
            1 => {
                let Some(h) = find(screen, "helptext") else { return AudioOut::None };
                let (mut edit, mut line, mut list) = (false, false, false);
                let create = if self.race {
                    "kT_HELPAUDIOCreateInLodge"
                } else if self.may_edit {
                    "kT_HELPAUDIOCreate"
                } else {
                    "kT_HELPAUDIOCreateInCTM"
                };
                let key = match value {
                    0 => Some("kT_HELPAUDIORadioBig"),
                    1 if self.playlist => Some("kT_FEHELPCustPlayDJ"),
                    1 => {
                        line = self.race;
                        Some(create)
                    }
                    2 => Some("kT_HELPAUDIOBMA"),
                    3 if self.playlist => Some("kT_FEHELPCustPlayNoDJ"),
                    3 => {
                        list = self.race;
                        Some(create)
                    }
                    4 if self.may_edit || self.playlist => Some("kT_HELPAUDIOEditReq"),
                    4 => {
                        edit = self.race;
                        Some(if self.race { create } else { "kT_HELPAUDIOCreateInCTM" })
                    }
                    _ => None,
                };
                if let Some(key) = key {
                    screen.set_text_key(h, name_hash(key));
                }
                if !self.race {
                    return AudioOut::None;
                }
                for (name, on) in [("edit req", edit), ("request line", line), ("playlist", list)] {
                    if let Some(k) = find(screen, name) {
                        screen.elements[k].set(flag::ENABLED, on);
                    }
                }
                AudioOut::None
            }
            _ => AudioOut::None,
        }
    }

    /// The answers (`0x196B40`): chosen on the menu's third or fourth item
    /// (the playlist modes) without a playlist, or its fifth (Edit
    /// Playlist) without editing or a playlist, the menu's sound alone
    /// (0x10); the moves (8, 9) nothing; else thread and sound.
    pub fn answer(&self, n: u32, index: u8) -> u32 {
        match n {
            6 if matches!(index, 2 | 3) && !self.playlist => 0x10,
            6 if index == 4 && !self.may_edit && !self.playlist => 0x10,
            8 | 9 => 0,
            _ => 0x101,
        }
    }
}

/// `0x4C60D8`, the colour the unavailable boxes take: one of the module's
/// colour records `fe2_static_init` (`0x1DBCE0`) fills, A 1 and R, G, B
/// 0.6 (gp−0x57D8): a light grey.
const DISABLED_BOX: [f32; 4] = [1.0, 0.6, 0.6, 0.6];
