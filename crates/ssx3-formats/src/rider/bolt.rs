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
}

impl Item {
    /// The part file's name (`moby_topa.mpf`), if the item is a part.
    pub fn part_file(&self) -> Option<&str> {
        (!self.model_path.is_empty()).then(|| self.model_path.rsplit('|').next().unwrap_or(&self.model_path))
    }
}

/// Wearing `when` (and `and`, if set) brings `then` with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    pub character: u8,
    pub when: i16,
    pub and: Option<i16>,
    pub then: i16,
}

#[derive(Debug, Clone, Default)]
pub struct Bolt {
    pub items: Vec<Item>,
    pub links: Vec<Link>,
    /// `(character, category, item)`.
    pub defaults: Vec<(u32, u16, i16)>,
}

impl Bolt {
    pub fn item(&self, character: u8, id: i16) -> Option<&Item> {
        self.items.iter().find(|i| i.character == character && i.id == id)
    }

    /// The character whose part files start with `prefix_` (`moby`, `mac`, …).
    pub fn character(&self, prefix: &str) -> Option<u8> {
        let want = format!("{}_", prefix.to_ascii_lowercase());
        self.items.iter().find(|i| i.part_file().is_some_and(|f| f.to_ascii_lowercase().starts_with(&want))).map(|i| i.character)
    }

    /// The items of a character's default outfit, with everything they bring
    /// along through the links (Moby's "Baggy T-shirt" brings "Tshirt
    /// secondary"), in a stable order.
    pub fn default_outfit(&self, character: u8) -> Vec<&Item> {
        let mut worn: Vec<i16> = self.defaults.iter().filter(|d| d.0 == u32::from(character)).map(|d| d.2).collect();
        loop {
            let before = worn.len();
            for l in self.links.iter().filter(|l| l.character == character) {
                if worn.contains(&l.when) && l.and.is_none_or(|a| worn.contains(&a)) && !worn.contains(&l.then) {
                    worn.push(l.then);
                }
            }
            if worn.len() == before {
                break;
            }
        }
        worn.iter().filter_map(|&id| self.item(character, id)).collect()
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
            Ok(Link { character: rec[0], when: word(2), and: Some(word(6)).filter(|&a| a >= 0), then: word(10) })
        })
        .collect::<Result<Vec<_>>>()?;
    let hands = r.u32_le()? as usize;
    r.seek(r.pos() + hands * 8)?;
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
        });
    }
    Ok(Bolt { items, links, defaults })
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
        d.extend_from_slice(&[0, 0, 46, 0, 0, 0, 0xFF, 0xFF, 0, 0, 48, 0]);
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
