//! The world triggers' infos, `data/config/watrig.adl`: what each sound
//! trigger and impact plays. Loaded whole by `wtrig_load_infos`
//! (`0x2B5740`); `docs/code/worldpainter.md`, *The trigger infos*.
//!
//! A zero byte (the game refuses anything else), three pad bytes, a float
//! (1.2) and the record count; then the records, each starting with its
//! type. An info's id is its record's index + 2: ids 0 and 1 are empty.
//! (`WATRIG.ADB` is the same table big-endian; the PS2 reads the `.adl`.)

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "watrig";

#[derive(Debug, Clone, PartialEq)]
pub struct Infos {
    /// The float after the pad (1.2), unread.
    pub value: f32,
    /// By id; ids 0 and 1 are `None`.
    pub infos: Vec<Option<Info>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    /// Word 1: plays only on an instance an impact has enabled.
    pub gated: bool,
    /// Word 2: (re)starts with its instance object's loop.
    pub synced: bool,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Type 1: a bank's slot.
    Sound { bank: u32, slot: u32 },
    /// Type 2: one of four slots, picked by weight (the last takes what the
    /// three weights leave of the total).
    Random { bank: u32, slots: [u32; 4], weights: [i32; 3], total: i32 },
    /// Type 3: an ambience, a bank of its own by name (`<name>.bnk`, loaded
    /// into bank 3).
    Ambience(String),
    /// Type 4: nothing to play (id 77 asks the PA for a line).
    Special,
}

impl Infos {
    pub fn get(&self, id: u32) -> Option<&Info> {
        self.infos.get(id as usize)?.as_ref()
    }
}

pub fn parse(data: &[u8]) -> Result<Infos> {
    let mut r = Reader::new(data, FORMAT);
    let version = r.u8()?;
    if version != 0 {
        return Err(bad(FORMAT, format!("version {version}")));
    }
    r.bytes(3)?;
    let value = r.f32_le()?;
    let count = r.u32_le()? as usize;
    let mut infos = vec![None, None];
    for _ in 0..count {
        let at = r.pos();
        let kind = r.u32_le()?;
        let gated = r.u32_le()? != 0;
        let synced = r.u32_le()? != 0;
        let _ = r.u32_le()?;
        let kind = match kind {
            1 => Kind::Sound { bank: r.u32_le()?, slot: r.u32_le()? },
            2 => {
                let bank = r.u32_le()?;
                let slots = [r.u32_le()?, r.u32_le()?, r.u32_le()?, r.u32_le()?];
                let weights = [r.u32_le()? as i32, r.u32_le()? as i32, r.u32_le()? as i32];
                let _ = r.u32_le()?;
                Kind::Random { bank, slots, weights, total: r.u32_le()? as i32 }
            }
            3 => {
                let name = r.bytes(32)?;
                let end = name.iter().position(|&c| c == 0).unwrap_or(32);
                Kind::Ambience(String::from_utf8_lossy(&name[..end]).into_owned())
            }
            4 => Kind::Special,
            k => return Err(bad(FORMAT, format!("type {k} at {at:#x}"))),
        };
        infos.push(Some(Info { gated, synced, kind }));
    }
    Ok(Infos { value, infos })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The disc's table: 92 records (ids 2–93), none gated or synced; the
    /// impacts' MOUNTAIN sounds, the crowd's three, the ambiences by name and
    /// id 77 the one special.
    #[test]
    fn retail_infos() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/CONFIG/WATRIG.ADL").unwrap().unwrap();
        let t = parse(&iso.read(&e).unwrap()).unwrap();
        assert_eq!((t.value, t.infos.len()), (1.2, 94));
        assert!(t.infos[..2].iter().all(Option::is_none));
        let infos: Vec<&Info> = t.infos[2..].iter().map(|i| i.as_ref().unwrap()).collect();
        assert!(infos.iter().all(|i| !i.gated && !i.synced));
        assert_eq!(t.get(16).unwrap().kind, Kind::Sound { bank: 2, slot: 49 });
        assert_eq!(t.get(41).unwrap().kind, Kind::Sound { bank: 5, slot: 0 });
        assert_eq!(t.get(90).unwrap().kind, Kind::Ambience("PartyLodge".into()));
        assert_eq!(t.get(77).unwrap().kind, Kind::Special);
        let count = |f: fn(&Kind) -> bool| infos.iter().filter(|i| f(&i.kind)).count();
        assert_eq!((count(|k| matches!(k, Kind::Sound { .. })), count(|k| matches!(k, Kind::Ambience(_))), count(|k| matches!(k, Kind::Random { .. }))), (39, 52, 0));
    }
}
