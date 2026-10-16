//! The `unlocks` mod (`docs/mods.md`): everything the career unlocks open
//! from the start, a group an option, granted the way the game grants it
//! and kept out of the memory card unless `write` says so.
//!
//! Each group is set in the career in memory (profile 0, every character)
//! by the game's own grants: the extra characters by
//! `reward_unlock_character`'s bit (`+0xF57`), the boards and outfit items
//! by `charsave_set_item_owned` (their state's flag 2), the peaks by
//! `econ_set_flag` (the passes: `+0x278` bits 12 and 13 cleared), the
//! events by the career's own locks cleared (`+0x278` bits 6–11, the rival
//! challenges by peak, and 14–19, the peak challenges;
//! `career_challenge_locked`, `career_peak_challenge_locked`). What the
//! game's code reads then finds them open: the character select's cheat
//! characters, the outfit shop, the map's peaks and challenges. The career
//! changes in what it offers, which a race reads (the challenges a World
//! Circuit race keeps), so it is a gameplay mod.
//!
//! With `write` off (the default) the card gets the career without them
//! (`ssx3-game`'s `save.rs`, `Career::set_grants`): the save stays the
//! career's own, and switching the mod (or a group) off takes them away
//! again. With it on they are written as a cheat code's are.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: a switch a group, and whether the card keeps them.
pub const OPTIONS: [ModOption; 6] = [
    ModOption {
        key: "riders",
        label: "Riders",
        about: "Every extra character (the cheat characters the rider details offer) owned by every character.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption { key: "boards", label: "Boards", about: "Every board (the outfit items under the boards' folder) owned.", unit: "", kind: OptionKind::Switch, default: 1.0 },
    ModOption { key: "outfits", label: "Outfits", about: "Every other outfit item (clothes, accessories) owned.", unit: "", kind: OptionKind::Switch, default: 1.0 },
    ModOption { key: "peaks", label: "Peaks", about: "Peaks 2 and 3 open (both passes given), and with them their courses.", unit: "", kind: OptionKind::Switch, default: 1.0 },
    ModOption { key: "events", label: "Events", about: "The rival and peak challenges open on the map (the career's locks on them cleared).", unit: "", kind: OptionKind::Switch, default: 1.0 },
    ModOption {
        key: "write",
        label: "Write to the save",
        about: "Keep the unlocks in the memory card when the career is saved; off, the card gets the career without them.",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
];

/// A group of unlocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    Riders,
    Boards,
    Outfits,
    Peaks,
    Events,
}

impl Group {
    pub const ALL: [Group; 5] = [Group::Riders, Group::Boards, Group::Outfits, Group::Peaks, Group::Events];

    fn key(self) -> &'static str {
        match self {
            Group::Riders => "riders",
            Group::Boards => "boards",
            Group::Outfits => "outfits",
            Group::Peaks => "peaks",
            Group::Events => "events",
        }
    }

    /// The career's lock bits of `+0x278` the events group clears: 6–11
    /// (the rival time and points challenges, by peak) and 14–19 (the peak
    /// challenges, types 6–11).
    pub const EVENT_BITS: [u32; 12] = [6, 7, 8, 9, 10, 11, 14, 15, 16, 17, 18, 19];
}

/// The groups the run opens: none with the mod off.
pub fn groups(on: bool, options: &Options) -> Vec<Group> {
    if !on {
        return Vec::new();
    }
    Group::ALL.into_iter().filter(|g| options.get(Mod::Unlocks, g.key()) != 0.0).collect()
}

/// Whether the card keeps them.
pub fn written(options: &Options) -> bool {
    options.get(Mod::Unlocks, "write") != 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_their_switches() {
        let mut o = Options::default();
        assert!(groups(false, &o).is_empty());
        assert_eq!(groups(true, &o), Group::ALL.to_vec());
        assert!(!written(&o));
        o.set(Mod::Unlocks, "boards", 0.0).unwrap();
        assert!(!groups(true, &o).contains(&Group::Boards));
    }
}
