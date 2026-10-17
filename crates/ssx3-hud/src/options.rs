//! The front end's options (`cFEStateOptions`, id 24, vtable `0x46C400`,
//! 0x54 bytes; `docs/code/frontend.md` *The options*): `18options`, pushed
//! over the main menu, the character select and the character setup by
//! their Square (event 7). Its items open the options' screens through the
//! flow, `6` the cheat codes' keyboard, `8` leaves (asking first whether to
//! save when a screen changed something).

use ssx3_formats::lui::name_hash;

/// The items' values (`fe_options_object`, `0x1888E0`): the flow's states
/// they lead to (28 game, 29 sound, 31 controller, 30 HUD, 32 save and
/// load, 36 credits, 34 the save after the question).
pub const ITEMS: [(&str, u32); 8] = [("1", 0x1C), ("2", 0x1D), ("3", 0x1F), ("4", 0x1E), ("5", 0x20), ("6", 0x24), ("7", 0x24), ("8", 0x22)];

/// The value of an item by its name's hash.
pub fn item_value(hash: u32) -> Option<u32> {
    ITEMS.iter().find(|(n, _)| name_hash(n) == hash).map(|&(_, v)| v)
}

/// What a cheat code gives (`fe_cheat_code`, `0x187DA8`): profile 0's ten
/// characters each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Cheat {
    /// `reward_unlock_character(…, 0, c, id, 0)`: an extra character.
    Character(u32),
    /// `econ_set_flag(…, 0, c, 1, 1)`: the peak 2 pass; with `both` also
    /// flag 2, the peak 3 pass.
    Passes { both: bool },
    /// Every song the radio offers (`reward_song_count`, the ADDTOFE ones)
    /// owned without paying (`reward_grant_song(…, 0)`) and all in the
    /// playlist (`reward_set_playlist`).
    Songs,
    /// Every reward of a kind (3 posters, 4 cards, 5 art, 6 videos, 7
    /// figures), each granted (`reward_grant_poster`… with 0).
    Rewards(u32),
    /// Every outfit item of types 1–3 that `0x14D908` allows (with
    /// gp−0x1F10), in all three banks (`charsave_set_item_owned`).
    OutfitsAllowed,
    /// Every outfit item of type 1, in all three banks.
    Outfits,
}

/// The codes' hashes in the order `fe_cheat_code` tries them, and what each
/// gives. The text is copied, case folded (`0x2C2590`) and hashed
/// (`name_hash`).
const CODES: [(u32, Cheat); 26] = [
    (0x0007_E68D, Cheat::Character(0x0B)),
    (0x0699_649F, Cheat::Character(0x0D)),
    (0x080C_4F45, Cheat::Character(0x0F)),
    (0x0FA2_6044, Cheat::Character(0x11)),
    (0x0539_AB42, Cheat::Character(0x0A)),
    (0x061C_8197, Cheat::Character(0x12)),
    (0x0646_94E5, Cheat::Character(0x13)),
    (0x03F2_2E2B, Cheat::Character(0x14)),
    (0x0CD2_8689, Cheat::Character(0x15)),
    (0x0B58_2D1C, Cheat::Character(0x16)),
    (0x01CB_90E5, Cheat::Character(0x17)),
    (0x0715_E0E4, Cheat::Character(0x18)),
    (0x00F3_223E, Cheat::Character(0x19)),
    (0x0EAF_C69E, Cheat::Character(0x1B)),
    (0x0DD3_6D88, Cheat::Character(0x1C)),
    (0x00DE_3475, Cheat::Character(0x1A)),
    (0x082D_E683, Cheat::Passes { both: false }),
    (0x04B1_FF67, Cheat::Passes { both: true }),
    (0x061F_9F02, Cheat::Songs),
    (0x05B6_5653, Cheat::Rewards(3)),
    (0x0A0C_F7C4, Cheat::Rewards(4)),
    (0x0B5D_8914, Cheat::Rewards(5)),
    (0x0717_257D, Cheat::Rewards(6)),
    (0x074F_6CF4, Cheat::Rewards(7)),
    (0x0BCF_3974, Cheat::OutfitsAllowed),
    (0x0706_94D5, Cheat::Outfits),
];

/// `fe_cheat_code` (`0x187DA8`): the code typed, folded to lower case and
/// hashed; what it gives, or none (the refusal sound, 4).
pub fn cheat_code(text: &[u8]) -> Option<Cheat> {
    let folded: String = text.iter().map(|&c| char::from(c.to_ascii_lowercase())).collect();
    cheat_by_hash(name_hash(&folded))
}

/// What the code whose folded text hashes to `hash` gives, as
/// `fe_cheat_code` tries them (the `cheats` mod's switches name a code by
/// its hash, some of the codes' texts being unknown).
pub fn cheat_by_hash(hash: u32) -> Option<Cheat> {
    CODES.iter().find(|(k, _)| *k == hash).map(|&(_, c)| c)
}

/// `cFEStateOptions`' fields: `+0x48` the save question answered Yes, `+0x4C`
/// may leave (the answers' chosen on `8`), `+0x50` the cheat codes'
/// keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub save: bool,
    pub may_leave: bool,
}

impl Default for Options {
    /// `fe_options_setup` (`0x188870`): `+0x48` 0, `+0x4C` 1.
    fn default() -> Options {
        Options { save: false, may_leave: true }
    }
}

/// The options screens' *changed* flags (gp−0x1C20 game, −0x1C1C sound,
/// −0x1C18 HUD, −0x1C14 controller) and whether the save question was
/// asked (gp−0x1C10).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Changed {
    pub screens: [bool; 4],
    pub asked: bool,
}

impl Changed {
    /// Leaving asks first (`fe_options_ask_save`, `0x188EC8`) when a screen
    /// changed something and it wasn't asked yet.
    pub fn must_ask(&self) -> bool {
        !self.asked && self.screens.iter().any(|&c| c)
    }
}

impl Options {
    /// The answers (`fe_options_answer`, `0x188CD8`): 8 and 9 the thread
    /// alone; chosen on `8`, and 7 anywhere, the thread and sound when it
    /// may leave, else the sound alone; else both.
    pub fn answer(&self, n: u32, item_hash: Option<u32>) -> u32 {
        let gate = if self.may_leave { 0x101 } else { 1 };
        match n {
            8 | 9 => 0x100,
            6 if item_hash == Some(name_hash("8")) => gate,
            7 => gate,
            _ => 0x101,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_hash_as_the_game() {
        assert_eq!(cheat_code(b"WORM"), Some(Cheat::Character(11)));
        assert_eq!(cheat_code(b"zenmaster"), Some(Cheat::Character(10)));
        assert_eq!(cheat_code(b"BiggerThanK7"), Some(Cheat::Passes { both: true }));
        assert_eq!(cheat_code(b"shoppingspree"), Some(Cheat::Outfits));
        assert_eq!(cheat_code(b"postnobills"), Some(Cheat::Rewards(3)));
        assert_eq!(cheat_code(b"nothing"), None);
    }
}
