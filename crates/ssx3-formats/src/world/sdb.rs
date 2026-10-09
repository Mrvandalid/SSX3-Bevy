//! The stream index, `bam.sdb`: the world's 49 locations, its kd-tree and
//! its pages (`docs/formats/sdb.md`), as the world cache walks them
//! (`worldcache_open` `0x3A7B10`, `zones_open` `0x3A8B50`, `zones_view_walk`
//! `0x3A9B78`, `hullpage_tick` `0x3A81B8`; `docs/code/loading.md`).

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "stream index";

/// The index's version (`world_sdb_find_locations` checks it).
const VERSION: u16 = 0x3800;

/// The block kinds counted per location and page.
pub const KINDS: usize = 28;

/// A location (0x58 bytes from `+0x50`).
#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    /// `+0x00`, 16 bytes.
    pub name: String,
    /// `+0x10`, `+0x14`.
    pub node_count: u32,
    pub page_count: u32,
    /// `+0x18`: its base page (the last of its pages), which holds all but
    /// its streamed textures and lightmaps.
    pub base_page: u32,
    /// `+0x1C`: the root of its tree, an index into [`Index::nodes`].
    pub root: u32,
    /// `+0x20`: its blocks by kind (what its block table is sized by).
    pub kinds: [i16; KINDS],
}

/// A node of a location's kd-tree (0x60 bytes, aligned to 16 after the
/// locations).
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// `+0x00`, `+0x10`: the box (cm, game axes; the w of each is 1).
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// `+0x20`, `+0x30`, `+0x40`: three planes (normal, d): the first
    /// bounds child a's side (`p·n + d < 0` inside), the second child b's,
    /// the third the split between them (not read by the walk).
    pub planes: [[f32; 4]; 3],
    /// `+0x50`, `+0x54`: children a and b (−1 none).
    pub children: [i32; 2],
    /// `+0x58`: a leaf's page (−1 none).
    pub page: i32,
}

/// A page: one chunk group of `bam.ssb` (0x44 bytes after the nodes).
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// u16 `+0x00`: its block count; u16 `+0x02` its own index.
    pub blocks: u16,
    pub index: u16,
    /// `+0x04`: where its chunk group starts in `bam.ssb` (a multiple of
    /// 32 KB); `+0x08` its decompressed size.
    pub offset: u32,
    pub size: u32,
    /// `+0x0C`: its blocks by kind (kinds 0–12 only).
    pub kinds: [u16; KINDS],
}

/// The whole index.
#[derive(Debug, Clone, PartialEq)]
pub struct Index {
    /// `+0x18`: the shared blocks (location 0xFF) by kind.
    pub shared: [i16; KINDS],
    pub locations: Vec<Location>,
    pub nodes: Vec<Node>,
    pub pages: Vec<Page>,
}

/// Each location's name (`+0x00`, 16 bytes, of the 0x58-byte records from
/// `+0x50`), by location index: the track numbers of `bam.ssb`'s blocks.
pub fn location_names(data: &[u8]) -> Result<Vec<String>> {
    Ok(parse(data)?.locations.into_iter().map(|l| l.name).collect())
}

/// Parses the index.
pub fn parse(data: &[u8]) -> Result<Index> {
    let mut r = Reader::new(data, FORMAT);
    if r.u16_le()? != VERSION {
        return Err(bad(FORMAT, "not version 0x3800"));
    }
    r.seek(0x08)?;
    let (count, node_count, page_count) = (r.u32_le()? as usize, r.u32_le()? as usize, r.u32_le()? as usize);
    if count > 0x100 || node_count > 0x1000 || page_count > 0x1000 {
        return Err(bad(FORMAT, format!("{count} locations, {node_count} nodes, {page_count} pages")));
    }
    r.seek(0x18)?;
    let shared = kinds_i16(&mut r)?;
    let mut locations = Vec::with_capacity(count);
    for i in 0..count {
        r.seek(0x50 + 0x58 * i)?;
        let raw = r.bytes(16)?;
        let len = raw.iter().position(|&c| c == 0).unwrap_or(16);
        let name = String::from_utf8_lossy(&raw[..len]).into_owned();
        let (node_count, page_count, base_page, root) = (r.u32_le()?, r.u32_le()?, r.u32_le()?, r.u32_le()?);
        locations.push(Location { name, node_count, page_count, base_page, root, kinds: kinds_i16(&mut r)? });
    }
    let nodes_at = (0x50 + 0x58 * count).next_multiple_of(16);
    r.seek(nodes_at)?;
    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        let min = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
        r.f32_le()?;
        let max = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
        r.f32_le()?;
        let mut planes = [[0.0; 4]; 3];
        for p in &mut planes {
            *p = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
        }
        let children = [r.u32_le()? as i32, r.u32_le()? as i32];
        let page = r.u32_le()? as i32;
        r.u32_le()?;
        nodes.push(Node { min, max, planes, children, page });
    }
    let mut pages = Vec::with_capacity(page_count);
    for _ in 0..page_count {
        let (blocks, index, offset, size) = (r.u16_le()?, r.u16_le()?, r.u32_le()?, r.u32_le()?);
        let mut kinds = [0u16; KINDS];
        for k in &mut kinds {
            *k = r.u16_le()?;
        }
        pages.push(Page { blocks, index, offset, size, kinds });
    }
    let index = Index { shared, locations, nodes, pages };
    index.check()?;
    Ok(index)
}

fn kinds_i16(r: &mut Reader) -> Result<[i16; KINDS]> {
    let mut kinds = [0i16; KINDS];
    for k in &mut kinds {
        *k = r.u16_le()? as i16;
    }
    Ok(kinds)
}

impl Index {
    /// Every reference in range: roots, children and pages.
    fn check(&self) -> Result<()> {
        let (nodes, pages) = (self.nodes.len(), self.pages.len());
        let fits = |i: i32, n: usize| i < 0 || (i as usize) < n;
        for l in &self.locations {
            if l.root as usize >= nodes || l.base_page as usize >= pages {
                return Err(bad(FORMAT, format!("location {} refers past the tree", l.name)));
            }
        }
        if self.nodes.iter().any(|n| !fits(n.children[0], nodes) || !fits(n.children[1], nodes) || !fits(n.page, pages)) {
            return Err(bad(FORMAT, "a node refers past the tree"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-location index: one node each, the first a leaf with page 0,
    /// the second's base page 1.
    fn index() -> Vec<u8> {
        let nodes_at = (0x50 + 0x58 * 2usize).next_multiple_of(16);
        let mut d = vec![0u8; nodes_at + 0x60 * 2 + 0x44 * 2];
        d[0..2].copy_from_slice(&VERSION.to_le_bytes());
        d[8..12].copy_from_slice(&2u32.to_le_bytes());
        d[12..16].copy_from_slice(&2u32.to_le_bytes());
        d[16..20].copy_from_slice(&2u32.to_le_bytes());
        d[0x50..0x56].copy_from_slice(b"TRANSP");
        d[0x50 + 0x18..0x50 + 0x1C].copy_from_slice(&1u32.to_le_bytes());
        d[0xA8..0xAC].copy_from_slice(b"ASKY");
        d[0xA8 + 0x1C..0xA8 + 0x20].copy_from_slice(&1u32.to_le_bytes());
        for (k, page) in [(0usize, 0i32), (1, -1)] {
            let n = nodes_at + 0x60 * k;
            d[n + 0x10..n + 0x14].copy_from_slice(&100f32.to_le_bytes());
            d[n + 0x50..n + 0x54].copy_from_slice(&(-1i32).to_le_bytes());
            d[n + 0x54..n + 0x58].copy_from_slice(&(-1i32).to_le_bytes());
            d[n + 0x58..n + 0x5C].copy_from_slice(&page.to_le_bytes());
        }
        let p = nodes_at + 0x60 * 2 + 0x44;
        d[p..p + 2].copy_from_slice(&7u16.to_le_bytes());
        d[p + 2..p + 4].copy_from_slice(&1u16.to_le_bytes());
        d[p + 4..p + 8].copy_from_slice(&0x8000u32.to_le_bytes());
        d
    }

    #[test]
    fn names_by_location() {
        let mut d = index();
        assert_eq!(location_names(&d).unwrap(), ["TRANSP", "ASKY"]);
        d[1] = 0;
        assert!(location_names(&d).is_err());
    }

    #[test]
    fn tree_and_pages() {
        let i = parse(&index()).unwrap();
        assert_eq!((i.locations[0].base_page, i.locations[1].root), (1, 1));
        assert_eq!((i.nodes[0].page, i.nodes[1].page, i.nodes[0].children), (0, -1, [-1, -1]));
        assert_eq!(i.nodes[0].max, [100.0, 0.0, 0.0]);
        assert_eq!((i.pages[1].blocks, i.pages[1].index, i.pages[1].offset), (7, 1, 0x8000));
        let mut bad = index();
        let n = (0x50 + 0x58 * 2usize).next_multiple_of(16);
        bad[n + 0x58..n + 0x5C].copy_from_slice(&5i32.to_le_bytes());
        assert!(parse(&bad).is_err());
    }
}
