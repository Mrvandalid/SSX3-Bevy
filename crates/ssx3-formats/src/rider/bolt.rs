//! The character database `CHAR/BOLTPS2.DAT`: every outfit item of every
//! rider (parts, textures, boards), which items bring others with them, and
//! each rider's default outfit. Spec: `docs/formats/rider.md` §8. Layout from
//! SSX-Library (`BoltHandler.cs`), checked on the retail file: it parses to its
//! string pool's end.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "bolt";
const MAGIC: u32 = 910;
const ITEM: usize = 56;

#[derive(Debug, Clone, Default)]
pub struct Item {
    pub character: u8,
    pub id: i16,
    /// The item it hangs under (a part under its category header, a texture
    /// under its part, an add-on under the part it goes with); −1 for none.
    pub parent: i16,
    pub category: u8,
    pub name: String,
    /// The part's model names (`TopA_H`, `TopA_M`, `TopA_L`, `TopA_Shdw`).
    pub models: [String; 4],
    /// `data/char/mdlps2.big|moby_topa.mpf` for a part, empty otherwise.
    pub model_path: String,
    /// `data/char/mobytxp.big|moby_Suit_A01_$$$.ssh` for a texture item.
    pub texture_path: String,
    pub icon: String,
    /// The u32 at +0x34: bit 0, wearing it takes its worn siblings off (and
    /// those with bit 3); bit 3, taking off its parent takes it off too
    /// (the game's wear, `0x151D00`).
    pub flags: u32,
    /// Bytes 0x11–0x13: the particle emitter worn with the item
    /// (`fx_outfit_emitters_sync`, `0x2EC9E0`; `docs/code/effects.md`,
    /// *Attached and outfit emitters*): its type (byte 0x11, −1 for none;
    /// from 0x32 a pair, types t − 0x32 and t − 0x31) and the bone slots it
    /// rides on (0x12, 0x13; −1 for none). Category 30's items for every
    /// rider (233 Flaming Head, 234 Flaming Hands, 235 Hand Flares, 236
    /// Flaming Board, 237 Smoking Board) and a few riders' own pieces (Zoe's
    /// Mega Booster, Psymon's Firecrackers) carry one; no default outfit does.
    pub emitter: i8,
    pub emitter_bones: [i8; 2],
    /// Byte 0x10: the model slot its part goes in (the part file's id;
    /// −1 for none), which `rider_reset_for_run` (`0x123640`) hides while
    /// a cinematic's actor asks (its byte `+0x06`) for an item with bit
    /// 0x40 of [`Item::flags`] worn.
    pub slot: i8,
    /// Byte 3: the texture's kind (0xFF none). Items of one kind fill each
    /// other's `$$$` in their texture names ([`Bolt::texture_name`]).
    pub texture_type: u8,
    /// The i16 at +0x0E: the price ÷ 10; 0 owned from the start, −1 owned
    /// and worn from the start (`charsave_outfit_defaults`, `0x151428`).
    pub price: i16,
    /// The i16 at +0x08 (the category byte and the byte after it): the
    /// folder the outfit shop lists it in (`0x14D7E8` matches it against
    /// the folder's id; −1 for none).
    pub shop_folder: i16,
    /// The i16 at +0x0A: its place in the shop's lists (their sort,
    /// `0x198DD8`).
    pub order: i16,
    /// Byte 2: the peak (1–3) whose lodge sells it (the outfit shop's buy
    /// flavour lists an item only at its peak's lodge, `fe_charequip_fill`
    /// `0x19B1B8`).
    pub peak: i8,
    /// The i16 at +0x0C: the equip points it takes (`0x14B478` adds them
    /// up over the worn items; the shop's limit is 3,392).
    pub weight: i16,
}

impl Item {
    /// The part file's name (`moby_topa.mpf`), if the item is a part.
    pub fn part_file(&self) -> Option<&str> {
        (!self.model_path.is_empty()).then(|| self.model_path.rsplit('|').next().unwrap_or(&self.model_path))
    }
}

/// A rule the game runs as `when` is put on or taken off (`on`; byte 1;
/// `0x151F60`, the links found by `0x14DB40`): if `and` is unset or is worn
/// as `and_worn` says (byte 5), `then` is put on or taken off as `wear`
/// says (byte 9). Bedhead put on with the hood not up puts on Mac's hair
/// under it; with the hood up, the hair that fits under the hood.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    pub character: u8,
    pub on: bool,
    pub when: i16,
    pub and: Option<i16>,
    pub and_worn: bool,
    pub then: i16,
    pub wear: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Bolt {
    pub items: Vec<Item>,
    pub links: Vec<Link>,
    /// `(character, category, item)`.
    pub defaults: Vec<(u32, u16, i16)>,
    /// The hand matches, `(character, left, right)` (8 bytes each:
    /// `bolt_hands` `0x14DC10`): `bolt_game_setup` wears the right item
    /// where the left is chosen.
    pub hands: Vec<(u32, i16, i16)>,
}

impl Bolt {
    pub fn item(&self, character: u8, id: i16) -> Option<&Item> {
        self.items.iter().find(|i| i.character == character && i.id == id)
    }

    /// A character's items in file order: its run of the table (the bolt
    /// manager's first index and count per character, `+0xA4` and `+0x2C`,
    /// read by `bolt_char_items` `0x14D998` and `bolt_char_item_count`
    /// `0x14D988`; the file keeps each character's items together).
    pub fn items_of(&self, character: u8) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(move |i| i.character == character)
    }

    /// A character's default items (`0x14DC50`, `0x14DC40`), in file order.
    pub fn defaults_of(&self, character: u8) -> impl Iterator<Item = i16> + '_ {
        self.defaults.iter().filter(move |d| d.0 == u32::from(character)).map(|d| d.2)
    }

    /// The texture file an item loads (`bolt_texture_name`, `0x14B988`),
    /// with the archive (`data/char/mactxp.big|mac_suit_a01_a02.ssh`), or
    /// none for an item without a texture (kind 0xFF or no name). The name
    /// as the item spells it; from its first `$` on, each `$` takes the
    /// character at the same place in the name of another item of the
    /// character worn (`worn`) with the same texture kind and a texture,
    /// where that one isn't a `$` too; the items in file order, stopping
    /// once no `$` is left before the extension. Mac's top's
    /// `mac_Suit_A01_$$$.ssh` with his bottom's `mac_Suit_$$$_A02.ssh`
    /// worn is `mac_Suit_A01_A02.ssh`.
    pub fn texture_name(&self, item: &Item, worn: impl Fn(i16) -> bool) -> Option<String> {
        if item.texture_type == 0xFF || item.texture_path.is_empty() {
            return None;
        }
        let mut name = item.texture_path.as_bytes().to_vec();
        let Some(first) = name.iter().position(|&c| c == b'$') else { return Some(item.texture_path.clone()) };
        let open = |name: &[u8]| name[first..].iter().take_while(|&&c| c != b'.').any(|&c| c == b'$');
        for other in self.items_of(item.character) {
            if other.texture_type != item.texture_type || other.texture_path.is_empty() || other.id == item.id || !worn(other.id) {
                continue;
            }
            let theirs = other.texture_path.as_bytes();
            for (i, ch) in name.iter_mut().enumerate().skip(first) {
                if *ch == b'.' {
                    break;
                }
                // Past the other name's end the game reads its NUL; the
                // names of one kind are the same length on the disc.
                let c = theirs.get(i).copied().unwrap_or(0);
                if *ch == b'$' && c != b'$' && c != 0 {
                    *ch = c;
                }
            }
            if !open(&name) {
                break;
            }
        }
        Some(String::from_utf8_lossy(&name).into_owned())
    }

    /// The character whose part files start with `prefix_` (`moby`, `mac`, …).
    pub fn character(&self, prefix: &str) -> Option<u8> {
        let want = format!("{}_", prefix.to_ascii_lowercase());
        self.items.iter().find(|i| i.part_file().is_some_and(|f| f.to_ascii_lowercase().starts_with(&want))).map(|i| i.character)
    }

    /// The items of a character's default outfit: each default put on as
    /// the game puts an item on ([`Bolt::wear`]), with everything the links
    /// put on or take off with it (Moby's "Baggy T-shirt" brings "Tshirt
    /// secondary"; Mac's "Bedhead" his hair), in the order put on.
    pub fn default_outfit(&self, character: u8) -> Vec<&Item> {
        let mut worn: Vec<i16> = Vec::new();
        for &(c, _, id) in &self.defaults {
            if c == u32::from(character) {
                self.wear(character, id, true, &mut worn, 0);
            }
        }
        worn.iter().filter_map(|&id| self.item(character, id)).collect()
    }

    /// Puts an item on or takes it off as the game does (`0x151D00`): put
    /// on (unless worn), with flag bit 0 its siblings come off (the worn
    /// ones and those with bit 3); taken off (if worn, or with bit 3), its
    /// children come off. Then, unless it was taken off unworn, its links
    /// for the change run (`0x151F60`): each whose `and` holds sets `then`
    /// as it says, if that changes it (or would take off an unworn item
    /// with bit 3, whose children then come off).
    pub fn wear(&self, character: u8, id: i16, on: bool, worn: &mut Vec<i16>, depth: u32) {
        if depth > 64 {
            return;
        }
        let was = worn.contains(&id);
        let flags = |id: i16| self.item(character, id).map_or(0, |i| i.flags);
        let children = |parent: i16| self.items.iter().filter(move |i| i.character == character && i.parent == parent).map(|i| i.id);
        if on {
            if was {
                return;
            }
            worn.push(id);
            if flags(id) & 1 != 0
                && let Some(parent) = self.item(character, id).map(|i| i.parent)
            {
                // Each sibling's state as the loop reaches it (an earlier
                // one's links may have changed it).
                let siblings: Vec<i16> = children(parent).filter(|&s| s != id).collect();
                for s in siblings {
                    if worn.contains(&s) || flags(s) & 8 != 0 {
                        self.wear(character, s, false, worn, depth + 1);
                    }
                }
            }
        } else {
            worn.retain(|&w| w != id);
            if was || flags(id) & 8 != 0 {
                let kids: Vec<i16> = children(id).collect();
                for k in kids {
                    self.wear(character, k, false, worn, depth + 1);
                }
            }
            if !was {
                return;
            }
        }
        self.run_links(character, id, on, worn, depth);
    }

    /// An item's links for a change (`outfit_run_links`, `0x151F60`): each
    /// whose `and` holds sets `then` as it says, if that changes it (or
    /// would take off an unworn item with bit 3, whose children then come
    /// off); a link to the item itself only sets its own bit.
    pub fn run_links(&self, character: u8, id: i16, on: bool, worn: &mut Vec<i16>, depth: u32) {
        let flags = |id: i16| self.item(character, id).map_or(0, |i| i.flags);
        let links: Vec<Link> = self.links.iter().filter(|l| l.character == character && l.when == id && l.on == on).copied().collect();
        for l in links {
            if l.then < 0 || l.and.is_some_and(|a| worn.contains(&a) != l.and_worn) {
                continue;
            }
            let is = worn.contains(&l.then);
            if is != l.wear || (!is && flags(l.then) & 8 != 0) {
                if l.then == id {
                    if l.wear {
                        if !worn.contains(&id) {
                            worn.push(id);
                        }
                    } else {
                        worn.retain(|&w| w != id);
                    }
                } else {
                    self.wear(character, l.then, l.wear, worn, depth + 1);
                }
            }
        }
    }

    /// The items under `parent` (`0x14D608`, by the parent id at +6), each
    /// followed by its own, `depth` levels down (−1 for all); a folder's
    /// (flag 0x20) only with `into_folders`. In file order.
    pub fn under(&self, character: u8, parent: i16, depth: i32, into_folders: bool) -> Vec<&Item> {
        self.tree(character, parent, depth, into_folders, |i| i.parent)
    }

    /// The items the outfit shop lists in folder `folder` (`0x14D7E8`, by
    /// the i16 at +8, [`Item::shop_folder`]), each followed by its own as
    /// [`Bolt::under`] goes.
    pub fn in_folder(&self, character: u8, folder: i16, depth: i32, into_folders: bool) -> Vec<&Item> {
        self.tree(character, folder, depth, into_folders, |i| i.shop_folder)
    }

    fn tree(&self, character: u8, of: i16, depth: i32, into_folders: bool, key: fn(&Item) -> i16) -> Vec<&Item> {
        let mut out = Vec::new();
        for item in self.items_of(character).filter(|i| key(i) == of) {
            out.push(item);
            if depth != 0 && (item.flags & 0x20 == 0 || into_folders) && item.id != of {
                out.extend(self.tree(character, item.id, depth - 1, into_folders, key));
            }
        }
        out
    }

    /// The equip points the worn items take (`0x14B478`): their weights.
    pub fn points(&self, character: u8, worn: &[i16]) -> i32 {
        self.items_of(character).filter(|i| worn.contains(&i.id)).map(|i| i32::from(i.weight)).sum()
    }

    /// Each default category with nothing worn in it that has flag 0x10 has
    /// its default put back on (`0x152260`: the category's items, through
    /// its folders, [`Bolt::under`]).
    fn keep_defaults(&self, character: u8, worn: &mut Vec<i16>) {
        let defaults: Vec<(u16, i16)> = self.defaults.iter().filter(|d| d.0 == u32::from(character)).map(|d| (d.1, d.2)).collect();
        for (category, item) in defaults {
            let held = self.under(character, category as i16, -1, true).iter().any(|i| worn.contains(&i.id) && i.flags & 0x10 != 0);
            if !held {
                self.wear(character, item, true, worn, 0);
            }
        }
    }

    /// Puts an item on or takes it off for the outfit shop (`0x14AFB0`):
    /// [`Bolt::wear`], the item's own state set as asked whatever its links
    /// did, the defaults kept ([`Bolt::keep_defaults`]), then each worn
    /// item with flag 0x1000 has its put-on links run again (`0x152158`),
    /// and if there was one the defaults kept once more. (The game restores
    /// the states when a step fails; none of these steps fails here.)
    pub fn equip(&self, character: u8, id: i16, on: bool, worn: &mut Vec<i16>) {
        self.wear(character, id, on, worn, 0);
        if on {
            if !worn.contains(&id) {
                worn.push(id);
            }
        } else {
            worn.retain(|&w| w != id);
        }
        self.keep_defaults(character, worn);
        let relink: Vec<i16> = self.items_of(character).filter(|i| i.flags & 0x1000 != 0).map(|i| i.id).collect();
        let mut any = false;
        for item in relink {
            if worn.contains(&item) {
                any = true;
                self.run_links(character, item, true, worn, 0);
            }
        }
        if any {
            self.keep_defaults(character, worn);
        }
    }
}

pub fn parse(data: &[u8]) -> Result<Bolt> {
    let mut r = Reader::new(data, FORMAT);
    let magic = r.u32_le()?;
    if magic != MAGIC {
        return Err(bad(FORMAT, format!("magic {magic}, expected {MAGIC}")));
    }
    let count = r.u32_le()? as usize;
    let items_at = r.pos();
    r.seek(items_at + count * ITEM)?;
    let links = (0..r.u32_le()?)
        .map(|_| {
            let rec = r.bytes(12)?;
            let word = |o: usize| i16::from_le_bytes([rec[o], rec[o + 1]]);
            Ok(Link { character: rec[0], on: rec[1] != 0, when: word(2), and: Some(word(6)).filter(|&a| a >= 0), and_worn: rec[5] != 0, then: word(10), wear: rec[9] != 0 })
        })
        .collect::<Result<Vec<_>>>()?;
    let hands = (0..r.u32_le()?).map(|_| Ok((r.u32_le()?, r.u16_le()? as i16, r.u16_le()? as i16))).collect::<Result<Vec<_>>>()?;
    let defaults = (0..r.u32_le()?)
        .map(|_| Ok((r.u32_le()?, r.u16_le()?, r.u16_le()? as i16)))
        .collect::<Result<Vec<_>>>()?;
    let pool_len = r.u32_le()? as usize;
    let pool = r.bytes(pool_len)?;
    // Offsets are 1-based; 0 is no string.
    let string = |offset: u32| -> String {
        let Some(start) = (offset as usize).checked_sub(1).filter(|&s| s < pool.len()) else { return String::new() };
        let end = pool[start..].iter().position(|&b| b == 0).map_or(pool.len(), |n| start + n);
        String::from_utf8_lossy(&pool[start..end]).into_owned()
    };
    let mut items = Vec::with_capacity(count);
    for k in 0..count {
        r.seek(items_at + k * ITEM)?;
        let rec = r.bytes(ITEM)?;
        let word = |o: usize| i16::from_le_bytes([rec[o], rec[o + 1]]);
        let offset = |n: usize| u32::from_le_bytes([rec[20 + 4 * n], rec[21 + 4 * n], rec[22 + 4 * n], rec[23 + 4 * n]]);
        items.push(Item {
            character: rec[0],
            id: word(4),
            parent: word(6),
            category: rec[8],
            name: string(offset(0)),
            models: [string(offset(1)), string(offset(2)), string(offset(3)), string(offset(4))],
            model_path: string(offset(5)),
            texture_path: string(offset(6)),
            icon: string(offset(7)),
            flags: u32::from_le_bytes([rec[52], rec[53], rec[54], rec[55]]),
            emitter: rec[0x11] as i8,
            slot: rec[0x10] as i8,
            emitter_bones: [rec[0x12] as i8, rec[0x13] as i8],
            texture_type: rec[3],
            peak: rec[2] as i8,
            price: word(0x0E),
            shop_folder: word(0x08),
            order: word(0x0A),
            weight: word(0x0C),
        });
    }
    Ok(Bolt { items, links, defaults, hands })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with two items, one link and one default.
    fn sample() -> Vec<u8> {
        let mut pool = Vec::new();
        let mut put = |s: &str| {
            let at = pool.len() as u32 + 1;
            pool.extend_from_slice(s.as_bytes());
            pool.push(0);
            at
        };
        let (top, shirt, top_path, shirt_path) = (put("Top"), put("Shirt"), put("data/char/mdlps2.big|rider_topa.mpf"), put("data/char/mdlps2.big|rider_tshirt.mpf"));
        let mut d = Vec::new();
        d.extend_from_slice(&MAGIC.to_le_bytes());
        d.extend_from_slice(&2u32.to_le_bytes());
        for (id, parent, name, path) in [(46i16, 22i16, top, top_path), (48, 46, shirt, shirt_path)] {
            let mut rec = [0u8; ITEM];
            rec[4..6].copy_from_slice(&id.to_le_bytes());
            rec[6..8].copy_from_slice(&parent.to_le_bytes());
            rec[20..24].copy_from_slice(&name.to_le_bytes());
            rec[40..44].copy_from_slice(&path.to_le_bytes());
            d.extend_from_slice(&rec);
        }
        d.extend_from_slice(&1u32.to_le_bytes());
        // Put on 46: put on 48.
        d.extend_from_slice(&[0, 1, 46, 0, 0, 0, 0xFF, 0xFF, 0, 1, 48, 0]);
        d.extend_from_slice(&0u32.to_le_bytes());
        d.extend_from_slice(&1u32.to_le_bytes());
        d.extend_from_slice(&0u32.to_le_bytes());
        d.extend_from_slice(&22u16.to_le_bytes());
        d.extend_from_slice(&46u16.to_le_bytes());
        d.extend_from_slice(&(pool.len() as u32).to_le_bytes());
        d.extend_from_slice(&pool);
        d
    }

    #[test]
    fn a_default_part_brings_its_linked_part() {
        let b = parse(&sample()).unwrap();
        assert_eq!(b.character("rider"), Some(0));
        let parts: Vec<_> = b.default_outfit(0).iter().filter_map(|i| i.part_file()).collect();
        assert_eq!(parts, ["rider_topa.mpf", "rider_tshirt.mpf"]);
        assert_eq!(b.item(0, 48).unwrap().name, "Shirt");
    }

    #[test]
    fn a_texture_name_takes_the_worn_items_codes() {
        let tex = |id: i16, kind: u8, path: &str| Item { character: 3, id, texture_type: kind, texture_path: path.into(), ..Item::default() };
        let b = Bolt {
            items: vec![
                tex(49, 2, "data/char/mactxp.big|mac_Suit_A01_$$$.ssh"),
                tex(50, 2, "data/char/mactxp.big|mac_Suit_A02_$$$.ssh"),
                tex(79, 2, "data/char/mactxp.big|mac_Suit_$$$_B03.ssh"),
                tex(80, 5, "data/char/mactxp.big|mac_Boot_$$$_A01.ssh"),
            ],
            ..Bolt::default()
        };
        let worn = |id: i16| [49, 79, 80].contains(&id);
        assert_eq!(b.texture_name(&b.items[0], worn).as_deref(), Some("data/char/mactxp.big|mac_Suit_A01_B03.ssh"));
        assert_eq!(b.texture_name(&b.items[2], worn).as_deref(), Some("data/char/mactxp.big|mac_Suit_A01_B03.ssh"));
        // No other of its kind worn: the `$$$` stay.
        assert_eq!(b.texture_name(&b.items[3], worn).as_deref(), Some("data/char/mactxp.big|mac_Boot_$$$_A01.ssh"));
        assert_eq!(b.texture_name(&Item { texture_type: 0xFF, ..b.items[0].clone() }, worn), None);
    }

    #[test]
    fn retail_default_outfits() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/CHAR/BOLTPS2.DAT").unwrap().unwrap();
        let b = parse(&iso.read(&e).unwrap()).unwrap();
        assert_eq!((b.items.len(), b.links.len(), b.defaults.len()), (4829, 7327, 88));
        let moby = b.character("moby").unwrap();
        let parts: Vec<_> = b.default_outfit(moby).iter().filter_map(|i| i.part_file()).map(str::to_string).collect();
        for want in ["moby_topa.mpf", "moby_tshirt.mpf", "moby_bottoma.mpf", "moby_bootsa.mpf"] {
            assert!(parts.iter().any(|p| p == want), "{want} not in {parts:?}");
        }
        // Every rider has a default outfit with a top.
        for c in 0..10 {
            assert!(b.default_outfit(c).iter().filter_map(|i| i.part_file()).any(|f| f.contains("_top")), "character {c}");
        }
    }
}
