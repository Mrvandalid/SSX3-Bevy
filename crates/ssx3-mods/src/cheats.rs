//! The `cheats` mod (`docs/mods.md`): the game's own cheat codes as
//! switches in the settings overlay instead of texts typed into the options'
//! keyboard (or, for the button code, presses ridden into a race).
//!
//! The front end's codes (`fe_cheat_code`, `0x187DA8`; `docs/code/frontend.md`,
//! *The cheat codes*) each grant something to profile 0's ten characters;
//! a switch on grants exactly what its code does (`ssx3_hud::options::Cheat`,
//! through `ssx3-game`'s `Career::apply_cheat`, the code's own path), found
//! by the code's hash, so the five codes whose texts are unknown are
//! offered too. With `write` off (the default) the card gets the career
//! without them, as the `unlocks` mod keeps its own out
//! (`Career::set_grants`): switching one off takes it away again.
//!
//! The button code (`fx_cheat_step`, `docs/code/effects.md`, *The button
//! code*: boost presses counted 5, 1, 0, 4, 1, 0, 3, 1, 0 between rail
//! jumps) is entered for each human rider as a race is made, as the ninth
//! right count enters it (`ssx3_rider::button_code`, its state 1): the rider
//! held at trick level 11 with a full meter, its speed pulled up with a
//! boost. A rail jump with a jump to a target still switches it off, as in
//! the game.

use crate::{Mod, ModOption, OptionKind, Options};

/// A switch for a code: its key, its text (empty where unknown) and what
/// it gives.
const fn code(key: &'static str, label: &'static str, about: &'static str) -> ModOption {
    ModOption { key, label, about, unit: "", kind: OptionKind::Switch, default: 0.0 }
}

/// The front end's codes, as `fe_cheat_code` gives them, by the code's
/// hash (`name_hash` of the folded text), in [`OPTIONS`]' order.
pub const HASHES: [(&str, u32); 26] = [
    ("zenmaster", 0x0539_AB42),
    ("worm", 0x0007_E68D),
    ("bronco", 0x0699_649F),
    ("back2future", 0x080C_4F45),
    ("slicksuit", 0x0FA2_6044),
    ("brokenleg", 0x061C_8197),
    ("notsosvelte", 0x0646_94E5),
    ("windmilldunk", 0x03F2_2E2B),
    ("milkemdaisy", 0x0CD2_8689),
    ("wheresyourtail", 0x0B58_2D1C),
    ("tankengine", 0x01CB_90E5),
    ("boneyardreject", 0x0715_E0E4),
    ("betyouveneverseen", 0x00F3_223E),
    ("callhimgeorge", 0x00DE_3475),
    ("unknown_rider", 0x0EAF_C69E),
    ("greatwhitenorth", 0x0DD3_6D88),
    ("peak2_pass", 0x082D_E683),
    ("biggerthank7", 0x04B1_FF67),
    ("songs", 0x061F_9F02),
    ("postnobills", 0x05B6_5653),
    ("gotitgotitneedit", 0x0A0C_F7C4),
    ("naturalconcept", 0x0B5D_8914),
    ("videos", 0x0717_257D),
    ("nogluerequired", 0x074F_6CF4),
    ("boards_outfits", 0x0BCF_3974),
    ("shoppingspree", 0x0706_94D5),
];

/// The mod's options: a switch a code (the front end's, then the button
/// code), and whether the card keeps what they give.
pub const OPTIONS: [ModOption; 28] = [
    code("zenmaster", "zenmaster", "Brodi (extra character 10) for every character."),
    code("worm", "worm", "Eddie (11) for every character."),
    code("bronco", "bronco", "Luther (13) for every character."),
    code("back2future", "back2future", "Marty (15) for every character."),
    code("slicksuit", "slicksuit", "Hiro (17) for every character."),
    code("brokenleg", "brokenleg", "Jurgen (18) for every character."),
    code("notsosvelte", "notsosvelte", "Svelte Luther (19) for every character."),
    code("windmilldunk", "windmilldunk", "Stretch (20) for every character."),
    code("milkemdaisy", "milkemdaisy", "Cudmore (21) for every character."),
    code("wheresyourtail", "wheresyourtail", "Bunny San (22) for every character."),
    code("tankengine", "tankengine", "Churchill (23) for every character."),
    code("boneyardreject", "boneyardreject", "Gutless (24) for every character."),
    code("betyouveneverseen", "betyouveneverseen", "Snowballs (25) for every character."),
    code("callhimgeorge", "callhimgeorge", "The NW Legend (26) for every character."),
    code("unknown_rider", "(code unknown) Unknown Rider", "The Unknown Rider (27) for every character: a code whose text isn't known (hash 0x0EAFC69E)."),
    code("greatwhitenorth", "greatwhitenorth", "Canhuck (28) for every character."),
    code("peak2_pass", "(code unknown) Peak 2 pass", "The peak 2 pass for every character: a code whose text isn't known (hash 0x082DE683)."),
    code("biggerthank7", "biggerthank7", "Both peak passes (2 and 3) for every character."),
    code("songs", "(code unknown) Every song", "Every song the radio offers owned, free, and all in the playlist: a code whose text isn't known (hash 0x061F9F02)."),
    code("postnobills", "postnobills", "Every poster."),
    code("gotitgotitneedit", "gotitgotitneedit", "Every trading card."),
    code("naturalconcept", "naturalconcept", "Every piece of art."),
    code("videos", "(code unknown) Every video", "Every video: a code whose text isn't known (hash 0x0717257D)."),
    code("nogluerequired", "nogluerequired", "Every figure."),
    code("boards_outfits", "(code unknown) Boards and peak items", "Every outfit item of peaks 1-3 under the boards' folder (the boards): a code whose text isn't known (hash 0x0BCF3974)."),
    code("shoppingspree", "shoppingspree", "Every outfit item of peak 1."),
    code("button_code", "Button code (in a race)", "The riding's button code entered as each race starts: trick level 11 (the purple ribbons) with a full meter and the boost's speed pull; a rail jump with a jump to a target switches it off."),
    ModOption {
        key: "write",
        label: "Write to the save",
        about: "Keep what the codes give in the memory card when the career is saved, as typing them does; off, the card gets the career without it.",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
];

/// The hashes of the front end's codes switched on: none with the mod off.
pub fn codes(on: bool, options: &Options) -> Vec<u32> {
    if !on {
        return Vec::new();
    }
    HASHES.iter().filter(|(k, _)| options.get(Mod::Cheats, k) != 0.0).map(|&(_, h)| h).collect()
}

/// Whether each human rider's button code is entered as a race is made.
pub fn button_code(on: bool, options: &Options) -> bool {
    on && options.get(Mod::Cheats, "button_code") != 0.0
}

/// Whether the card keeps what the codes give.
pub fn written(options: &Options) -> bool {
    options.get(Mod::Cheats, "write") != 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The switches are the codes in order, then the button code and the
    /// write switch; all off by default.
    #[test]
    fn a_switch_a_code() {
        for (k, (key, _)) in HASHES.iter().enumerate() {
            assert_eq!(OPTIONS[k].key, *key);
        }
        assert_eq!((OPTIONS[26].key, OPTIONS[27].key), ("button_code", "write"));
        let mut o = Options::default();
        assert!(codes(true, &o).is_empty() && !button_code(true, &o) && !written(&o));
        o.set(Mod::Cheats, "worm", 1.0).unwrap();
        o.set(Mod::Cheats, "button_code", 1.0).unwrap();
        assert_eq!(codes(true, &o), vec![0x0007_E68D]);
        assert!(codes(false, &o).is_empty() && !button_code(false, &o) && button_code(true, &o));
    }
}
