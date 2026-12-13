//! The `shop-preview` mod (`docs/mods.md`): Buy Gear shows the rider
//! wearing the focused item, as Equip Gear shows the outfit, and a purchase
//! that fits the equip points is offered to be put on at once.
//!
//! The game's Buy Gear hides the rider view (`fe_charequip_start_buy`
//! `0x19A340`) and shows only the item's picture; an item bought is put on
//! only from Equip Gear. With the mod the view is shown at Equip Gear's
//! place, dressed in the record's outfit with the focused item tried on (a
//! copy of the record, `outfit_equip` on it: the record itself is
//! untouched), and turned and zoomed with the right stick as in Equip
//! Gear; the item's picture stays. With `equip_question`, Yes to the
//! question puts the item on as Equip Gear's toggle does. The seams are
//! `ssx3_hud::charequip::ShopMod`.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: whether a purchase asks to be put on.
pub const OPTIONS: [ModOption; 1] = [ModOption {
    key: "equip_question",
    label: "Ask to equip a purchase",
    about: "After buying an item that fits the equip points, ask whether to put it on now (Yes puts it on as Equip Gear would).",
    unit: "",
    kind: OptionKind::Switch,
    default: 1.0,
}];

/// Whether a purchase asks to be put on (false with the mod off).
pub fn equip_question(on: bool, options: &Options) -> bool {
    on && options.get(Mod::ShopPreview, "equip_question") != 0.0
}
