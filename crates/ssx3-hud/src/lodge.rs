//! The lodge's screens beside the outfit shop ([`crate::charequip`]):
//! buying attributes (`cFEStateBuyAttrib`, id 41, `33buyattribs`), the buy
//! popup (`cUIStateBuyPopup`, id 7, `139buy_popup`) and the confirm
//! questions (`cFEPopupConfirm`). The lodge itself, its rider details and
//! the flow between them are in [`crate::frontend`]. Spec:
//! `docs/code/frontend.md`, *The lodge*.

use ssx3_formats::lui::name_hash;

use crate::charequip::money_text;
use crate::ui::Screen;

/// The stats in the screen's order (`0x477CF0`): acceleration, edging,
/// speed, spin, stability, toughness, tricks (the Stats interface's
/// indices; [`crate::frontend`]'s `NumAttr0`–`6` the same).
pub const STAT_ORDER: [usize; 7] = [1, 3, 0, 4, 6, 5, 2];
/// A stat's highest value (`econ_buy_stat`: 0x37).
pub const STAT_MAX: i32 = 55;
/// The bars' width per stat point (gp−0x554C, `0x405745D1`) and height
/// (12).
const BAR_SCALE: f32 = 3.363_636_3;
const BAR_HEIGHT: f32 = 12.0;

/// `econ_stat_cost` (`0x150EC0`, the table at `0x440150`, its second
/// words): a point's price by its level less one (the stat ÷ 5 − 1).
pub fn stat_cost(index: i32) -> i32 {
    const COST: [i32; 10] = [250, 500, 750, 1000, 1250, 1500, 1750, 2000, 2500, 5000];
    usize::try_from(index).ok().and_then(|i| COST.get(i)).copied().unwrap_or(0)
}

/// `econ_buy_stat` (`0x150C90`): one point of stat `index` bought when the
/// money covers its price (by the stat's own level, ÷ 5 − 1) and it is
/// under 55; the price spent. Whether bought.
pub fn buy_stat(stats: &mut [i32; 7], money: &mut i32, index: usize) -> bool {
    let Some(s) = stats.get_mut(index) else { return false };
    let cost = stat_cost(*s / 5 - 1);
    if *money < cost || *s == STAT_MAX {
        return false;
    }
    *money -= cost;
    *s += 1;
    true
}

/// What the buy popup offers (its description at `+0x48`): the cost, the
/// money held, song credits (none here), the item's name and type and the
/// question, each a string or a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuyDesc {
    pub cost: i32,
    pub money: i32,
    pub credits: i32,
    pub name: Text,
    pub kind: Text,
    pub question: Text,
}

/// A text value (`fe_text_to_string`'s types 2 and 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    Raw(String),
    Key(&'static str),
}

impl Text {
    fn set(&self, screen: &mut Screen, k: usize) {
        match self {
            Text::Raw(s) => screen.set_text_raw(k, s),
            Text::Key(key) => screen.set_text_key(k, name_hash(key)),
        }
    }
}

impl BuyDesc {
    /// `buydesc_set_item` (`0x1CAB58`): an outfit item's name as written,
    /// `kT_CMNItemColon`, `kT_OVRCMNBuyItem`.
    pub fn item(name: &str, cost: i32, money: i32) -> BuyDesc {
        BuyDesc { cost, money, credits: 0, name: Text::Raw(name.to_string()), kind: Text::Key("kT_CMNItemColon"), question: Text::Key("kT_OVRCMNBuyItem") }
    }

    /// `buydesc_set_attributes` (`0x1CB008`): no name or question,
    /// `kT_OVRCMNBuyAttributesColon`.
    pub fn attributes(cost: i32, money: i32) -> BuyDesc {
        BuyDesc { cost, money, credits: 0, name: Text::Raw(String::new()), kind: Text::Key("kT_OVRCMNBuyAttributesColon"), question: Text::Raw(String::new()) }
    }

    /// The confirm popup's stand-in (`docs/deviations.md`): the question
    /// alone in the buy popup's box.
    pub fn question(key: &'static str) -> BuyDesc {
        BuyDesc { cost: 0, money: 0, credits: 0, name: Text::Raw(String::new()), kind: Text::Raw(String::new()), question: Text::Key(key) }
    }

    /// The same stand-in with a message already formatted (the memory
    /// card's dialogs).
    pub fn message(text: &str) -> BuyDesc {
        BuyDesc { cost: 0, money: 0, credits: 0, name: Text::Raw(String::new()), kind: Text::Raw(String::new()), question: Text::Raw(text.to_string()) }
    }

    /// `fe_buypopup_object` (`0x1CACE0`): `item type`, `item name`,
    /// `question` from the description; without credits `cost_answer` the
    /// cost and `you have_answer` the money (`fe_format_money`) and `group
    /// credit` hidden; with them `credits remain` the count and `group
    /// cash` hidden.
    pub fn object_made(&self, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        let is = |n: &str| h == name_hash(n);
        if is("item type") {
            self.kind.set(screen, k);
        } else if is("item name") {
            self.name.set(screen, k);
        } else if is("question") {
            self.question.set(screen, k);
        } else if is("cost_answer") {
            if self.credits <= 0 {
                screen.set_text_raw(k, &money_text(self.cost, 0));
            }
        } else if is("you have_answer") {
            if self.credits <= 0 {
                screen.set_text_raw(k, &money_text(self.money, 0));
            }
        } else if is("credits remain") {
            if self.credits >= 1 {
                screen.set_text_raw(k, &self.credits.to_string());
            }
        } else if is("group credit") {
            if self.credits <= 0 {
                screen.set_drawn(k, false);
            }
        } else if is("group cash") && self.credits >= 1 {
            screen.set_drawn(k, false);
        }
    }
}

/// `cFEStateBuyAttrib` (vtable `0x473548`, 0xB0 bytes).
#[derive(Debug, Clone)]
pub struct BuyAttrib {
    /// `+0x44`.
    pub player: u8,
    pub character: u8,
    /// `+0x4C`: the stats in the screen's order; `+0x68` their levels (÷
    /// 5); `+0x84` the points added.
    raw: [i32; 7],
    levels: [i32; 7],
    added: [i32; 7],
    /// `+0xA0` the points' cost, `+0xA4` the money.
    pub cost: i32,
    pub money: i32,
    /// `+0xA8` (no writer found: 0).
    popup: bool,
}

/// What a press did on the attributes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    Stay,
    /// The engine's sound (1 moved, 4 refused).
    Sound(u32),
    /// The buy popup over it.
    Buy(BuyDesc),
    /// Back: the flow's back.
    Leave,
}

impl BuyAttrib {
    /// `fe_buyattrib_new` (`0x1F4770`): the stats in the screen's order and
    /// their levels; none added. `stats` by the Stats interface's indices.
    pub fn new(player: u8, character: u8, stats: [i32; 7], money: i32) -> BuyAttrib {
        let raw = STAT_ORDER.map(|i| stats[i]);
        BuyAttrib { player, character, raw, levels: raw.map(|s| s / 5), added: [0; 7], cost: 0, money, popup: false }
    }

    /// The stats as bought, by the Stats interface's indices.
    pub fn stats(&self) -> [i32; 7] {
        let mut out = [0; 7];
        for (k, &i) in STAT_ORDER.iter().enumerate() {
            out[i] = self.raw[k];
        }
        out
    }

    /// `fe_buyattrib_setup` (`0x1F4878`) after `33buyattribs` is loaded:
    /// the cost 0 and the money (`econ_money`), then the cost, the levels,
    /// their prices, the bars and the money shown.
    pub fn setup(&mut self, screen: &mut Screen) {
        self.cost = 0;
        self.popup = false;
        self.show_cost(screen);
        self.show_levels(screen);
        self.show_costs(screen);
        self.show_bars(screen);
        self.show_money(screen);
    }

    /// `fe_buyattrib_object` (`0x1F4958`): `BuyAttributesPrompt` its
    /// question, `Buy_yes` the value 0 and `Buy_no` 1 (none in the retail
    /// screen).
    pub fn object_made(&self, screen: &mut Screen, k: usize) {
        let h = screen.elements[k].hash;
        if h == name_hash("BuyAttributesPrompt") {
            screen.set_text_key(k, name_hash("kT_OVRCMNBuyAttributesColon"));
        } else if h == name_hash("Buy_yes") {
            screen.elements[k].value = 0;
        } else if h == name_hash("Buy_no") {
            screen.elements[k].value = 1;
        }
    }

    /// `fe_buyattrib_show_cost` (`0x1F5288`): `AttributeCost` the cost.
    fn show_cost(&self, screen: &mut Screen) {
        if let Some(k) = screen.find_name("AttributeCost") {
            screen.set_text_raw(k, &money_text(self.cost, 0));
        }
    }

    /// `fe_buyattrib_show_money` (`0x1F52E8`): `CurrentMoney` the money.
    fn show_money(&self, screen: &mut Screen) {
        if let Some(k) = screen.find_name("CurrentMoney") {
            screen.set_text_raw(k, &money_text(self.money, 0));
        }
    }

    /// `fe_buyattrib_show_levels` (`0x1F4EF0`): each level kept at least
    /// its stat ÷ 5; `lvl0`–`lvl6` the stat as `%d.%d` (its fifth, and
    /// twice the rest).
    fn show_levels(&mut self, screen: &mut Screen) {
        for i in 0..7 {
            let level = self.raw[i] / 5;
            self.levels[i] = self.levels[i].max(level);
            if let Some(k) = screen.find_name(&format!("lvl{i}")) {
                screen.set_text_raw(k, &format!("{}.{}", level, (self.raw[i] - level * 5) * 2));
            }
        }
    }

    /// `fe_buyattrib_show_costs` (`0x1F5008`): `cost0`–`cost6` a point's
    /// price at the level, hidden past level 10.
    fn show_costs(&self, screen: &mut Screen) {
        for i in 0..7 {
            if let Some(k) = screen.find_name(&format!("cost{i}")) {
                screen.set_text_raw(k, &money_text(stat_cost(self.levels[i] - 1), 0));
                if self.levels[i] > 10 {
                    screen.set_drawn(k, false);
                }
            }
        }
    }

    /// `fe_buyattrib_show_bars` (`0x1F50F8`): `Vector0`–`6` sized to the
    /// stat and `under0`–`6` to the stat with the points added, each
    /// (points × 3.3636363, 12), shown.
    pub fn show_bars(&self, screen: &mut Screen) {
        for i in 0..7 {
            for (name, v) in [(format!("Vector{i}"), self.raw[i]), (format!("under{i}"), self.added[i] + self.raw[i])] {
                if let Some(k) = screen.find_name(&name) {
                    screen.set_size(k, [v as f32 * BAR_SCALE, BAR_HEIGHT]);
                    screen.set_drawn(k, true);
                }
            }
        }
    }

    /// `fe_buyattrib_after_input` (`0x1F4C78`, after any button) on the
    /// stat selected in `AttribMenu`: Left takes a point back (its price
    /// off the cost, the thread `hl left`, sound 1; none added, sound 4);
    /// Right adds one when the level is under 11 and the cost plus its
    /// price stays within the money (else sound 4), unless the stat with
    /// the points added already reaches the next level (nothing then): its
    /// price on the cost, the thread `hl right`, sound 1. The bars after
    /// either.
    pub fn after_input(&mut self, screen: &mut Screen, left: bool, right: bool) -> Done {
        if self.popup {
            return Done::Stay;
        }
        let Some(m) = screen.find_name("AttribMenu") else { return Done::Stay };
        let i = usize::from(screen.menu(m).selected).min(6);
        let done = if left {
            if self.added[i] < 1 {
                Done::Sound(4)
            } else {
                self.added[i] -= 1;
                self.cost -= stat_cost(self.levels[i] - 1);
                self.show_cost(screen);
                if let Some(f) = screen.labelled("hl left") {
                    screen.play(f, true);
                }
                Done::Sound(1)
            }
        } else if right {
            let price = stat_cost(self.levels[i] - 1);
            if self.levels[i] >= 11 || self.cost + price > self.money {
                Done::Sound(4)
            } else if (self.levels[i] + 1) * 5 <= self.raw[i] + self.added[i] {
                Done::Stay
            } else {
                self.added[i] += 1;
                self.cost += price;
                self.show_cost(screen);
                if let Some(f) = screen.labelled("hl right") {
                    screen.play(f, true);
                }
                Done::Sound(1)
            }
        } else {
            return Done::Stay;
        };
        self.show_bars(screen);
        done
    }

    /// `fe_buyattrib_event` (`0x1F4AD8`): chosen (5): the buy popup when
    /// the cost is above 0 and within the money, else sound 4; back (6):
    /// the flow's back (`TransitionOut` played), or out of the popup group
    /// (`+0xA8`, never set).
    pub fn event(&mut self, event: u32) -> Done {
        match event {
            5 if self.cost <= self.money && self.cost > 0 => Done::Buy(BuyDesc::attributes(self.cost, self.money)),
            5 => Done::Sound(4),
            6 if !self.popup => Done::Leave,
            6 => {
                self.popup = false;
                Done::Stay
            }
            _ => Done::Stay,
        }
    }

    /// `fe_buyattrib_buy` (`0x1F5348`, the buy popup's Yes): the cost off
    /// the money shown, `AttribMenu` active again; each point added bought
    /// for the character (`econ_buy_stat` on `stats` and `money`, the
    /// profile's), the stats reloaded; the points added into the stats
    /// shown, and the screen shown again.
    pub fn buy(&mut self, screen: &mut Screen, stats: &mut [i32; 7], money: &mut i32) {
        self.money -= self.cost;
        self.cost = 0;
        self.show_cost(screen);
        self.popup = false;
        for (k, &i) in STAT_ORDER.iter().enumerate() {
            for _ in 0..self.added[k] {
                buy_stat(stats, money, i);
            }
        }
        for k in 0..7 {
            self.raw[k] += self.added[k];
            self.added[k] = 0;
        }
        self.show_levels(screen);
        self.show_costs(screen);
        self.show_bars(screen);
        self.show_money(screen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A point's price by level, and the purchase's limits.
    #[test]
    fn stat_points() {
        assert_eq!((stat_cost(0), stat_cost(4), stat_cost(9)), (250, 1250, 5000));
        let mut stats = [5; 7];
        let mut money = 600;
        assert!(buy_stat(&mut stats, &mut money, 2));
        assert!(buy_stat(&mut stats, &mut money, 2));
        assert!(!buy_stat(&mut stats, &mut money, 2));
        assert_eq!((stats[2], money), (7, 100));
        let mut full = [55; 7];
        let mut rich = 1_000_000;
        assert!(!buy_stat(&mut full, &mut rich, 0));
    }

    /// The bars' scale is the executable's word.
    #[test]
    fn bar_scale_bits() {
        assert_eq!(BAR_SCALE.to_bits(), 0x4057_45D1);
    }

    /// The screen's order back to the Stats interface's.
    #[test]
    fn stat_order_round_trip() {
        let stats = [10, 11, 12, 13, 14, 15, 16];
        assert_eq!(BuyAttrib::new(0, 4, stats, 0).stats(), stats);
    }
}
