//! The options' screens (`docs/code/frontend.md`, *The options' screens*,
//! read again 2026-10-11): game (`cFEStateOptionsGame`, id 28,
//! `19game_opt`), sound (`cFEStateOptionsSound`, id 29, `141advsettings`),
//! HUD (`cFEStateOptionsHUD`, id 30, `21hud_opt`) and controller
//! (`cFEStateOptionsController`, id 31, `22control`), and the yes/no popup
//! they share (`cFEPopupOptionReset`, `111resetopts`), which the options
//! menu also asks its save question with.
//!
//! They change the options word (`0x535010`) and the slots' controller
//! settings (NewPlayer's flag bit 1, the vibration, and byte `+0x13`, the
//! layout); the caller hands both in and takes them back.

use crate::ui::{Ctx, Screen, flag};
use ssx3_formats::lui::name_hash;

/// What an options screen changed, for the caller to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Out {
    None,
    /// The options word changed (the caller applies its sound settings, as
    /// `options_set_music_volume` and the others do).
    Word,
    /// A new language: the strings loaded again in it (the game manager's
    /// `+0x8C`, its `+0x1C`), the screen's texts refreshed.
    Language,
    /// Back: the Option interface committed, the flow's back.
    Back,
    /// Event 7: the reset question as a child.
    Reset,
    /// `6`: the screen position (`cFEPopupScreenPos`, 0x54 bytes, vtable
    /// `0x46AE70`) as a child.
    ScreenPos,
    /// `7`: the video calibration (`cFEPopupVideoCalibration`, id 27,
    /// vtable `0x46AF40`) as a child.
    VideoCalibration,
}

/// A slot's controller settings (NewPlayer: `0x1474E8`/`0x147528` the
/// vibration, flag bit 1; `0x147618`/`0x147658` the layout, byte `+0x13`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Controls {
    pub vibration: bool,
    pub layout: u8,
}

impl Default for Controls {
    /// `newplayer_init`'s: the vibration on, the default layout.
    fn default() -> Controls {
        Controls { vibration: true, layout: 0 }
    }
}

fn find(s: &Screen, name: &str) -> Option<usize> {
    s.find_name(name)
}

fn drawn(s: &mut Screen, name: &str, on: bool) {
    if let Some(k) = find(s, name) {
        s.set_drawn(k, on);
    }
}

/// `0x14F4F8` (the game options' defaults): the screen mode and language
/// from the console's settings (here 4:3 and American English), bits 25–29
/// cleared, then bits 19 (km/h), 25 and 28 set; the screen position's bytes
/// (`+5`, `+6`, not kept here) cleared. NTSC-U's (`docs/releases.md`) takes
/// no language from the console (bits 22–24 cleared) and clears bit 19:
/// miles an hour.
pub fn game_defaults(word: u32) -> u32 {
    game_defaults_of(word, ssx3_formats::release::current())
}

pub fn game_defaults_of(word: u32, release: ssx3_formats::release::Release) -> u32 {
    let w = word & !0x30_0000 & !0x1C0_0000;
    if release.is_ntsc() { (w & 0xC1F7_FFFF) | 0x1200_0000 } else { (w & 0xC1FF_FFFF) | 0x1208_0000 }
}

/// `0x14F670` (the HUD's default): bits 30–31 cleared, the full HUD.
pub fn hud_defaults(word: u32) -> u32 {
    word & 0x3FFF_FFFF
}

/// The game screen's rows (`+0x48`–`+0x4A`): language, speed units,
/// widescreen; by row, `0x440BD8` the list box, `0x440BB8` the label,
/// `0x440BF8` the help line, `0x440BC8` and `0x440BE8` their keys.
const GAME_ROWS: [(&str, &str, &str, &str, &str); 3] = [
    ("1lb", "tSpeedUnit", "1 help text", "kT_19Language", "kT_HELPLanguage"),
    ("2lb", "tAutoLoad", "2 help text", "kT_19SpeedUnits", "kT_19HELPSpeedunits"),
    ("4lb", "tLanguage", "4 help text", "kT_19Widescreen", "kT_19HELPWidescreen"),
];

/// `fe_optgame_setup` (`0x188F98`, after `19game_opt` is loaded with its
/// thread 0): `Menu` on its first item; the language box given American,
/// French, German, Spanish (values 0–3) and set by bits 22–24's value; the
/// speed box MPH and KPH (both value 0) on bit 19; the widescreen box Off,
/// 16:9, anamorphic (all 0) on bits 20–21; each row's label and help.
///
/// NTSC-U's (`0x188F28` there; `docs/releases.md`): no language row (the
/// screen's `+0x48` is −1, so the table's row 0 isn't filled), item `2`
/// hidden and passed over (its vtable `+0x4C` with 0, `+0x44` with 1), and
/// `Menu` on its second item.
pub fn game_setup(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn crate::ui::Owner, word: u32) {
    let ntsc = ssx3_formats::release::current().is_ntsc();
    if ntsc && let Some(k) = find(screen, "2") {
        screen.set_drawn(k, false);
        screen.elements[k].set(crate::ui::flag::SKIP, true);
    }
    if let Some(m) = find(screen, "Menu") {
        screen.menu_select(ctx, owner, m, u8::from(ntsc));
    }
    let lists: [&[(&str, i32)]; 3] = [
        &[("kT_LANGAmerican", 0), ("kT_LANGFrench", 1), ("kT_LANGGerman", 2), ("kT_LANGSpanish", 3)],
        &[("kT_CMNMPH", 0), ("kT_CMNKPH", 0)],
        &[("kT_CMNOff", 0), ("kT_19Widescreen169", 0), ("kT_19WidescreenAnimorphic", 0)],
    ];
    for (row, &(lb, label, help, label_key, help_key)) in GAME_ROWS.iter().enumerate() {
        if ntsc && row == 0 {
            continue;
        }
        if let Some(k) = find(screen, lb) {
            for &(key, v) in lists[row] {
                screen.list_add_key(ctx, k, name_hash(key), v);
            }
            match row {
                0 => {
                    if let Some(i) = screen.list_find(k, (word >> 22 & 7) as i32) {
                        screen.list_select(k, i);
                    }
                }
                1 => screen.list_select(k, (word >> 19 & 1) as u8),
                _ => screen.list_select(k, (word >> 20 & 3) as u8),
            }
        }
        if let Some(k) = find(screen, label) {
            screen.set_text_key(k, name_hash(label_key));
        }
        if let Some(k) = find(screen, help) {
            screen.set_text_key(k, name_hash(help_key));
        }
    }
}

/// `0x189D98` (the game screen again after its reset): the three boxes set
/// from the word (the language by index), the strings in its language.
pub fn game_refill(screen: &mut Screen, word: u32) {
    for (row, &(lb, ..)) in GAME_ROWS.iter().enumerate() {
        if let Some(k) = find(screen, lb) {
            let i = match row {
                0 => word >> 22 & 7,
                1 => word >> 19 & 1,
                _ => word >> 20 & 3,
            };
            screen.list_select(k, i as u8);
        }
    }
}

/// `fe_optgame_event` (`0x1899B8`): back commits and leaves (the screen
/// mode and the strings applied again); chosen on `6` or `7` their popups;
/// 7 the reset question; a box's choice (9): the language (its value, bits
/// 22–24; the strings, the screen and the speech's language), the speed
/// units (bit 19, the choice not the first), the widescreen (bits 20–21);
/// each change applies the screen mode (`0x228C50`) and sets the game's
/// changed flag (gp−0x1C20).
pub fn game_event(screen: &mut Screen, element: usize, event: u32, word: &mut u32, changed: &mut bool) -> Out {
    let hash = screen.elements[element].hash;
    match event {
        6 => Out::Back,
        5 if hash == name_hash("6") => Out::ScreenPos,
        5 if hash == name_hash("7") => Out::VideoCalibration,
        7 => Out::Reset,
        9 => {
            let mut out = Out::Word;
            if hash == name_hash(GAME_ROWS[0].0) {
                let v = screen.list_value(element) as u32;
                *word = (*word & 0xFE3F_FFFF) | (v & 7) << 22;
                out = Out::Language;
            } else if hash == name_hash(GAME_ROWS[1].0) {
                let on = selected(screen, element) != 0;
                *word = (*word & 0xFFF7_FFFF) | u32::from(on) << 19;
            } else if hash == name_hash(GAME_ROWS[2].0) {
                let i = u32::from(selected(screen, element));
                *word = (*word & 0xFFCF_FFFF) | (i & 3) << 20;
            }
            *changed = true;
            out
        }
        _ => Out::None,
    }
}

fn selected(screen: &Screen, k: usize) -> u8 {
    match &screen.elements[k].data {
        crate::ui::Data::ListBox(l) => l.selected,
        _ => 0,
    }
}

/// The sound screen's sliders: their names, and the bits of the word each
/// keeps (music 0–3, effects 8–11, speech 4–7).
const SLIDERS: [(&str, u32); 3] = [("2sl", 0), ("3sl", 8), ("4sl", 4)];
/// Its switches: the DJ (bit 17), the arcade sounds (16), online only the
/// third (18).
const SWITCHES: [(&str, u32); 3] = [("5lb", 17), ("6lb", 16), ("7lb", 18)];

/// `fe_optsound_setup` (`0x18A2D0`, after `141advsettings` is loaded with
/// its thread 0): the boxes and sliders (`fe_optsound_fill`, `0x18B3B8`),
/// `ongroup` drawn online only, `fegroup` offline, `7` drawn and enabled
/// online only (offline here).
pub fn sound_setup(ctx: &Ctx, screen: &mut Screen, word: u32) {
    sound_fill(ctx, screen, word);
    let online = false;
    drawn(screen, "ongroup", online);
    drawn(screen, "fegroup", !online);
    if let Some(k) = find(screen, "7") {
        screen.set_drawn(k, online);
        screen.elements[k].set(flag::SKIP, !online);
    }
}

/// `fe_optsound_fill` (`0x18B3B8`): `1lb` the speakers (stereo, surround,
/// mono, DTS, values 0–3) on the sound object's mode (`0x289AE8`: here the
/// word's bits 12–13); the three sliders, 12 steps, their bits; the DJ and
/// arcade boxes Off and On on their bits, the third online only.
pub fn sound_fill(ctx: &Ctx, screen: &mut Screen, word: u32) {
    if let Some(k) = find(screen, "1lb") {
        screen.list_clear(k);
        for (v, key) in ["kT_20SpeakerStereo", "kT_20SpeakerSurround", "kT_20SpeakerMono", "kT_20SpeakerDTS"].iter().enumerate() {
            screen.list_add_key(ctx, k, name_hash(key), v as i32);
        }
        if let Some(i) = screen.list_find(k, (word >> 12 & 3) as i32) {
            screen.list_select(k, i);
        }
    }
    for (name, shift) in SLIDERS {
        if let Some(k) = find(screen, name) {
            screen.slider_set(k, 12, (word >> shift & 0xF) as i32);
        }
    }
    for (n, (name, bit)) in SWITCHES.iter().enumerate() {
        if n == 2 {
            // Online only.
            break;
        }
        if let Some(k) = find(screen, name) {
            screen.list_clear(k);
            screen.list_add_key(ctx, k, name_hash("kT_CMNOff"), 0);
            screen.list_add_key(ctx, k, name_hash("kT_CMNOn"), 1);
            if let Some(i) = screen.list_find(k, (word >> bit & 1) as i32) {
                screen.list_select(k, i);
            }
        }
    }
}

/// `fe_optsound_event` (`0x18A908`): back commits, gives the sound object
/// all five settings and leaves; 7 the reset question; a change (9): the
/// speakers (bits 12–13, the sound system made again in the mode,
/// `0x18BF30`), a slider's value into its bits, a box's choice (not 0) into
/// its bit; the sound's changed flag (gp−0x1C1C) set.
pub fn sound_event(screen: &mut Screen, element: usize, event: u32, word: &mut u32, changed: &mut bool) -> Out {
    let hash = screen.elements[element].hash;
    match event {
        6 => Out::Back,
        7 => Out::Reset,
        9 => {
            if hash == name_hash("1lb") {
                let v = screen.list_value(element) as u32;
                *word = (*word & 0xFFFF_CFFF) | (v & 3) << 12;
            } else if let Some(&(_, shift)) = SLIDERS.iter().find(|(n, _)| name_hash(n) == hash) {
                let v = screen.slider_value(element) as u32;
                *word = (*word & !(0xF << shift)) | (v & 0xF) << shift;
            } else if let Some(&(_, bit)) = SWITCHES.iter().take(2).find(|(n, _)| name_hash(n) == hash) {
                let on = screen.list_value(element) != 0;
                *word = (*word & !(1 << bit)) | u32::from(on) << bit;
            }
            *changed = true;
            Out::Word
        }
        _ => Out::None,
    }
}

/// `0x18C4B0` (the HUD screen's fill, from its setup and its reset): in
/// `Menu`, items `1`–`3` given the values 0–2; the one of the word's HUD
/// (bits 30–31) drawn and the menu put on it, the others hidden; the menu
/// then runs across (its flag bit 0 cleared).
pub fn hud_fill(ctx: &Ctx, screen: &mut Screen, owner: &mut dyn crate::ui::Owner, word: u32) {
    let Some(m) = find(screen, "Menu") else { return };
    for i in 0..3u32 {
        let name = char::from(b'1' + i as u8).to_string();
        let Some(k) = screen.elements[m].children.iter().copied().find(|&c| screen.elements[c].hash == name_hash(&name)).or_else(|| find(screen, &name)) else { continue };
        screen.elements[k].value = i;
        if i == word >> 30 {
            screen.set_drawn(k, true);
            screen.menu_select(ctx, owner, m, i as u8);
        } else {
            screen.set_drawn(k, false);
        }
    }
    screen.elements[m].set(flag::DOWN, false);
}

/// `fe_opthud_event` (`0x18C2D8`): focus (1) on an item draws it and sets
/// the HUD (bits 30–31) to its value, the HUD's changed flag (gp−0x1C18)
/// set; focus lost (2) hides `1`–`3`; back commits and leaves; 7 the reset
/// question.
pub fn hud_event(screen: &mut Screen, element: usize, event: u32, word: &mut u32, changed: &mut bool) -> Out {
    let hash = screen.elements[element].hash;
    match event {
        1 => {
            screen.set_drawn(element, true);
            *changed = true;
            *word = (*word & 0x3FFF_FFFF) | (screen.elements[element].value & 0xFF) << 30;
            Out::Word
        }
        2 => {
            if ["1", "2", "3"].iter().any(|n| name_hash(n) == hash) {
                screen.set_drawn(element, false);
            }
            Out::None
        }
        6 => Out::Back,
        7 => Out::Reset,
        _ => Out::None,
    }
}

/// The controller screen's boxes: players 1 and 2's vibration, then their
/// layouts.
const VIBRATION: [&str; 2] = ["1lb", "2lb"];
const LAYOUT: [&str; 2] = ["3lb", "4lb"];

/// The controller screen's state: `+0x48`, `+0x4C` each pad's test rumble
/// ticks left, `+0x50` a bit for each running.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Control {
    pub rumble: [i32; 2],
    pub running: u8,
}

impl Control {
    /// `0x18C6D8` (after `22control` is loaded with its thread 0): the
    /// timers cleared; the vibration boxes Off and On, the layout boxes
    /// `kT_20PresetDefault` and `kT_OVRCMNPro` (values 0, 1); both pads'
    /// rumble stopped; the boxes set (`0x18CDF8`).
    pub fn setup(ctx: &Ctx, screen: &mut Screen, controls: &[Controls; 2]) -> Control {
        for name in VIBRATION {
            if let Some(k) = find(screen, name) {
                screen.list_add_key(ctx, k, name_hash("kT_CMNOff"), 0);
                screen.list_add_key(ctx, k, name_hash("kT_CMNOn"), 1);
            }
        }
        for name in LAYOUT {
            if let Some(k) = find(screen, name) {
                screen.list_add_key(ctx, k, name_hash("kT_20PresetDefault"), 0);
                screen.list_add_key(ctx, k, name_hash("kT_OVRCMNPro"), 1);
            }
        }
        Self::fill(screen, controls);
        Control::default()
    }

    /// `0x18CDF8`: each box on its slot's setting; player 1's layout shown
    /// (`0x18CF88`).
    pub fn fill(screen: &mut Screen, controls: &[Controls; 2]) {
        for p in 0..2 {
            if let Some(k) = find(screen, VIBRATION[p])
                && let Some(i) = screen.list_find(k, i32::from(controls[p].vibration))
            {
                screen.list_select(k, i);
            }
            if let Some(k) = find(screen, LAYOUT[p])
                && let Some(i) = screen.list_find(k, i32::from(controls[p].layout))
            {
                screen.list_select(k, i);
            }
        }
        Self::show_layout(screen, controls[0].layout == 0);
    }

    /// `0x18CF88`: the default layout's picture and text (`CtrlPS2_default`,
    /// `default text`) drawn, the pro one's (`CtrlPS2_pro`, `pro text`)
    /// not, or the reverse.
    pub fn show_layout(screen: &mut Screen, default: bool) {
        drawn(screen, "CtrlPS2_default", default);
        drawn(screen, "CtrlPS2_pro", !default);
        drawn(screen, "default text", default);
        drawn(screen, "pro text", !default);
    }

    /// `fe_optcontrol_event` (`0x18CA48`): 7 the reset question; a box's
    /// choice (9): a vibration set in the slot, and switched on a test
    /// rumble (`fe_pad_rumble(10, 10, pad)`, not ported) for 60 ticks; a
    /// layout set and shown; the controller's changed flag (gp−0x1C14)
    /// set; back commits and leaves.
    pub fn event(&mut self, screen: &mut Screen, element: usize, event: u32, controls: &mut [Controls; 2], changed: &mut bool) -> Out {
        let hash = screen.elements[element].hash;
        match event {
            7 => Out::Reset,
            6 => Out::Back,
            9 => {
                if let Some(p) = VIBRATION.iter().position(|n| name_hash(n) == hash) {
                    controls[p].vibration = screen.list_value(element) != 0;
                    if controls[p].vibration {
                        self.rumble[p] = 0x3C;
                        self.running |= 1 << p;
                    }
                } else if let Some(p) = LAYOUT.iter().position(|n| name_hash(n) == hash) {
                    controls[p].layout = screen.list_value(element) as u8;
                    Self::show_layout(screen, controls[p].layout == 0);
                }
                *changed = true;
                Out::None
            }
            _ => Out::None,
        }
    }

    /// `fe_optcontrol_update` (`0x18D090`, after the input): each running
    /// test rumble counts down and stops at 0.
    pub fn update(&mut self) {
        for p in 0..2 {
            if self.running & 1 << p != 0 {
                if self.rumble[p] < 1 {
                    self.rumble[p] = 0;
                    self.running &= !(1 << p);
                } else {
                    self.rumble[p] -= 1;
                }
            }
        }
    }

    /// The menu's question (`0x18CD18`): back nothing; 5 on the layout rows
    /// (the menu's `+0x95`, 2 or 3) shows that player's layout, both; 9 the
    /// thread; else both.
    pub fn answer(screen: &mut Screen, menu: usize, n: u32, controls: &[Controls; 2]) -> u32 {
        match n {
            6 => 0,
            5 => {
                let at = match &screen.elements[menu].data {
                    crate::ui::Data::Menu(m) => m.selected,
                    _ => 0,
                };
                if let Some(p) = [2u8, 3].iter().position(|&r| r == at) {
                    Self::show_layout(screen, controls[p].layout == 0);
                }
                0x101
            }
            9 => 0x100,
            _ => 0x101,
        }
    }
}

/// `cFEPopupOptionReset` (0x4C bytes, vtable `0x46B010`; its id the hash
/// of `111resetopts`): its setup (`0x1DEA68`) loads `111resetopts` with its
/// thread 0; chosen (`fe_resetopts_event`, `0x1DEAF0`) on `yes` or `no`
/// keeps the answer (`+0x48`) and closes it (`uistack_close_top(…, 1)`);
/// its answer (`+0xBC`, `0x1DEB98`) is `+0x48` whatever is asked. The
/// menu's question (`0x1DEAC8`): 7–9 the thread, else both.
pub fn reset_answer(n: u32) -> u32 {
    if (7..10).contains(&n) { 0x100 } else { 0x101 }
}

/// The answers of the screens' menus (`+0xA4`): the game's (`0x189990`) 9
/// the thread, else both; the sound's (`0x18A8C8`) and the HUD's
/// (`0x18C2A8`) back nothing, 9 the thread, else both. Their pairs' (`+0xAC`,
/// `0x1899A8`, `0x18A8F8`): next nothing, else the thread.
pub fn game_answer(n: u32) -> u32 {
    if n == 9 { 0x100 } else { 0x101 }
}

pub fn sound_answer(n: u32) -> u32 {
    match n {
        6 => 0,
        9 => 0x100,
        _ => 0x101,
    }
}

pub fn pair_answer(n: u32) -> u32 {
    if n == 0 { 0 } else { 0x100 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_games() {
        // A French 16:9 word in miles back to the console's: American,
        // 4:3, km/h.
        let w = 0x0040_0000 | 0x0010_0000 | 0x7_0AAA;
        assert_eq!(game_defaults_of(w, ssx3_formats::release::Release::PalV1), 0x1208_0000 | 0x7_0AAA);
        // NTSC-U: miles an hour.
        assert_eq!(game_defaults_of(w | 0x8_0000, ssx3_formats::release::Release::NtscU), 0x1200_0000 | 0x7_0AAA);
        assert_eq!(hud_defaults(0xC000_0000 | 5), 5);
    }
}
