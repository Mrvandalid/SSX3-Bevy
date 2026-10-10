//! The world's name tables: `bam.psm` (names) and `bam.phm` (the block each
//! name belongs to). Spec: `docs/formats/world.md` §3. Layout from SSX-Library
//! (`PSMHandler.cs`, `PHMHandler.cs`), checked on the retail files.
//!
//! Both files hold the same five lists in the same order: patches, instances,
//! models, splines and collision. Entry `i` of a `.phm` list names the block of
//! string `i` of the matching `.psm` list.

use std::collections::HashMap;

use crate::bytes::Reader;
use crate::{Result, bad};

use super::model::ObjectId;

/// The lists, in file order.
pub mod list {
    pub const PATCHES: usize = 0;
    pub const INSTANCES: usize = 1;
    pub const MODELS: usize = 2;
    pub const SPLINES: usize = 3;
    pub const COLLISION: usize = 4;
}

/// Names by list, each paired with its block id `(location, resource id)`.
pub struct Names {
    pub lists: Vec<Vec<(ObjectId, String)>>,
    /// The locations' names from the stream index (`bam.sdb`,
    /// [`super::sdb::location_names`]), by location index, when loaded:
    /// what gives each location its section ([`super::sections`]).
    pub locations: Vec<String>,
}

impl Names {
    pub fn parse(psm: &[u8], phm: &[u8]) -> Result<Self> {
        let strings = parse_psm(psm)?;
        let ids = parse_phm(phm)?;
        if strings.len() != ids.len() || strings.iter().zip(&ids).any(|(s, i)| s.len() != i.len()) {
            return Err(bad("psm", "list sizes differ from the .phm"));
        }
        Ok(Names { lists: ids.into_iter().zip(strings).map(|(i, s)| i.into_iter().zip(s).collect()).collect(), locations: Vec::new() })
    }

    /// Name to id for one list.
    pub fn by_name(&self, list: usize) -> HashMap<&str, ObjectId> {
        self.lists.get(list).into_iter().flatten().map(|(id, n)| (n.as_str(), *id)).collect()
    }

    /// Id to name for one list.
    pub fn by_id(&self, list: usize) -> HashMap<ObjectId, &str> {
        self.lists.get(list).into_iter().flatten().map(|(id, n)| (*id, n.as_str())).collect()
    }
}

/// Header: two floats (the same in both files), u32 list count.
fn header<'a>(data: &'a [u8], format: &'static str) -> Result<(Reader<'a>, usize)> {
    let mut r = Reader::new(data, format);
    r.seek(8)?;
    let count = r.u32_le()? as usize;
    if count > 64 {
        return Err(bad(format, format!("{count} lists")));
    }
    Ok((r, count))
}

/// Each list: u32 (unknown), u32 count, NUL-terminated strings, padded to 4 bytes.
fn parse_psm(data: &[u8]) -> Result<Vec<Vec<String>>> {
    let (mut r, count) = header(data, "psm")?;
    let mut lists = Vec::with_capacity(count);
    for _ in 0..count {
        r.u32_le()?;
        let n = r.u32_le()? as usize;
        let mut names = Vec::with_capacity(n.min(1 << 20));
        for _ in 0..n {
            names.push(r.cstr()?.to_owned());
        }
        r.seek(r.pos().next_multiple_of(4))?;
        lists.push(names);
    }
    Ok(lists)
}

/// Each list: u32 (unknown), u32 count, 16-byte entries: u32 (a hash, by the
/// look of it), u32, u8 location, u24 resource id, u32.
fn parse_phm(data: &[u8]) -> Result<Vec<Vec<ObjectId>>> {
    let (mut r, count) = header(data, "phm")?;
    let mut lists = Vec::with_capacity(count);
    for _ in 0..count {
        r.u32_le()?;
        let n = r.u32_le()? as usize;
        let mut ids = Vec::with_capacity(n.min(1 << 20));
        for _ in 0..n {
            r.u32_le()?;
            r.u32_le()?;
            let location = r.u8()?;
            ids.push((location, r.u24_le()?));
            r.u32_le()?;
        }
        lists.push(ids);
    }
    if r.pos() != data.len() {
        return Err(bad("phm", format!("{} bytes left over", data.len() - r.pos())));
    }
    Ok(lists)
}

/// The instance each collision block belongs to. A collision block is named
/// after its instance plus `_CollideModel_` and the hull kind (`ProgMesh`,
/// `ConvexHull` or `SphereTree`); its vertices are in the instance's model
/// space. All 4,616 retail collision names resolve this way.
pub fn collision_instances(names: &Names) -> HashMap<ObjectId, ObjectId> {
    let instances = names.by_name(list::INSTANCES);
    names
        .lists
        .get(list::COLLISION)
        .into_iter()
        .flatten()
        .filter_map(|(id, name)| {
            let (base, _) = name.rsplit_once("_CollideModel_")?;
            Some((*id, *instances.get(base)?))
        })
        .collect()
}
