//! A rider model's blend lists as the load fixes them up (`model_finish`
//! `0x30D8F8` → `charmodel_fixup` `0x386240`; `docs/code/render-2.md`, *A
//! rider model's fix-up*).
//!
//! Per level of detail (H, M, L, the shadow's), the model's parts in the
//! order of their ids, each part's weight records in turn: the bones moved
//! by their part's first bone in the model (a byte add), the list merged
//! into the graphics manager's history of lists (`matrix_history_merge`
//! `0x3693A8`: a near one's weights copied over it), then matched exactly
//! against the level's palette (a slot shared, or a new one). A vertex is
//! drawn by its palette slot's list: the weights and bones of the first list
//! to take that slot.
//!
//! The comparison (`matrix_history_similar` `0x369540`) reads three pairs
//! whatever the count, so a list of one or two compares what lies after it:
//! in a part, the level's data past the list; in the history, the 12-byte
//! slot's rest, as an earlier list (or an earlier level's) left it.

use super::mpf::{Influence, Mesh, Model, weight_of};

/// Bytes in one history slot: three (weight, bone) pairs.
const SLOT: usize = 12;

/// The graphics manager's list history (`gfx+0xF48`, `BlendedMatrixHistory`):
/// its entries' counts, and the slots' bytes, which outlive
/// `matrix_history_free` (`0x369368`). The game frees the block between
/// levels and allocates it again at the next level's first list; the heap
/// is taken to give the same block back, its bytes as they were. A block
/// never written before holds zeros here, where the game's holds whatever
/// the heap left (`docs/deviations.md`, *Rider blend weights*).
#[derive(Debug, Clone, Default)]
pub struct History {
    counts: Vec<i32>,
    slots: Vec<u8>,
}

impl History {
    /// `matrix_history_free`: the count back to 0.
    pub fn free(&mut self) {
        self.counts.clear();
    }

    fn view(&self, entry: usize) -> List {
        let mut p = [0i16; 6];
        for (k, h) in p.iter_mut().enumerate() {
            *h = half(&self.slots, entry * SLOT + 2 * k);
        }
        List { count: self.counts[entry], p }
    }

    fn write(&mut self, at: usize, bytes: &[u8]) {
        if self.slots.len() < at + bytes.len() {
            self.slots.resize(at + bytes.len(), 0);
        }
        self.slots[at..at + bytes.len()].copy_from_slice(bytes);
    }
}

/// A list as the comparison reads it: its count and the six half-words from
/// its start (weight, bone, weight, bone, weight, bone).
#[derive(Debug, Clone, Copy, PartialEq)]
struct List {
    count: i32,
    p: [i16; 6],
}

fn half(bytes: &[u8], at: usize) -> i16 {
    match (bytes.get(at), bytes.get(at + 1)) {
        (Some(&a), Some(&b)) => i16::from_le_bytes([a, b]),
        _ => 0,
    }
}

fn list_at(data: &[u8], count: usize, at: usize) -> List {
    let mut p = [0i16; 6];
    for (k, h) in p.iter_mut().enumerate() {
        *h = half(data, at + 2 * k);
    }
    List { count: count as i32, p }
}

/// `matrix_history_similar` (`0x369540`): `a` and `b` alike within the
/// weight tolerances `t` (hundredths). The same count and first bone; one
/// pair: the same weight; two: the same weights and second bone; else, for
/// any count, the three pairs' test: bones 2 and 3 the same with each weight
/// within its tolerance, or bones 2 and 3 crosswise with their weights so.
fn similar(a: &List, b: &List, t: [i32; 3]) -> bool {
    let (p, q) = (a.p.map(i32::from), b.p.map(i32::from));
    if a.count != b.count || p[1] != q[1] {
        return false;
    }
    match a.count {
        1 if p[0] == q[0] => return true,
        2 if p[0] == q[0] && p[3] == q[3] && p[2] == q[2] => return true,
        1..=3 => {}
        _ => return false,
    }
    if p[3] == q[3] && p[5] == q[5] {
        (p[0] - q[0]).abs() <= t[0] && (p[2] - q[2]).abs() <= t[1] && (p[4] - q[4]).abs() <= t[2]
    } else {
        p[5] == q[3] && p[3] == q[5] && (p[0] - q[0]).abs() <= t[0] && (p[4] - q[2]).abs() <= t[1] && (p[2] - q[4]).abs() <= t[2]
    }
}

/// The tolerances `charmodel_fixup` passes the merge (10, 0x14, 0x14).
const NEAR: [i32; 3] = [10, 20, 20];

/// One part of the model (a slot): its id and bone count, and its model at
/// each level (H, M, L, the shadow's), any of them absent.
pub struct Slot {
    pub id: i16,
    pub bones: usize,
    pub levels: [Option<Model>; 4],
}

/// `model_finish`'s fix-up of every level of a model whose slots are given
/// in its order (sorted by id), the history carried from model to model.
/// Each level's meshes then take their palette slots' lists.
pub fn fixup(slots: &mut [Slot], history: &mut History) {
    // The first bone of each id: the slots' bone counts summed in order,
    // −1 for an id no slot has; the move adds the low byte.
    let top = slots.iter().map(|s| s.id.max(0) as usize).max().unwrap_or(0);
    let mut base = vec![0xFFu8; top + 1];
    let mut first = 0usize;
    for s in slots.iter() {
        if let Some(b) = base.get_mut(s.id.max(0) as usize) {
            *b = first as u8;
        }
        first += s.bones;
    }
    let base_of = |file: u8| base.get(usize::from(file)).copied().unwrap_or(0xFF);
    for level in 0..4 {
        history.free();
        // The level's palette: (slot, count, offset) of each list kept; and
        // each slot's records' palette lists.
        let mut palette: Vec<(usize, usize, usize)> = Vec::new();
        let mut taken: Vec<Vec<(usize, usize, usize)>> = Vec::with_capacity(slots.len());
        for s in 0..slots.len() {
            // Earlier slots' data is final for this level: only a slot's own
            // lists change as it is fixed up.
            let (done, rest) = slots.split_at_mut(s);
            let Some(model) = rest[0].levels[level].as_mut() else {
                taken.push(Vec::new());
                continue;
            };
            let data = &mut model.blend.data;
            let mut own = Vec::with_capacity(model.blend.records.len());
            for &(count, at) in &model.blend.records {
                for k in 0..count {
                    let (b, f) = (at + 4 * k + 2, at + 4 * k + 3);
                    if let (Some(&file), true) = (data.get(f), b < data.len()) {
                        data[b] = data[b].wrapping_add(base_of(file));
                    }
                }
                merge(history, data, count, at);
                let me = list_at(data, count, at);
                let found = palette.iter().copied().find(|&(ps, pc, pa)| {
                    let other = if ps == s { list_at(data, pc, pa) } else { list_at(level_data(done, ps, level), pc, pa) };
                    similar(&me, &other, [0; 3])
                });
                own.push(found.unwrap_or_else(|| {
                    palette.push((s, count, at));
                    (s, count, at)
                }));
            }
            taken.push(own);
        }
        // Each vertex drawn by its record's palette list.
        let lists: Vec<Vec<Vec<Influence>>> = taken
            .iter()
            .map(|own| {
                own.iter()
                    .map(|&(ps, pc, pa)| {
                        let data = level_data(slots, ps, level);
                        (0..pc.min(64))
                            .map(|k| {
                                let at = pa + 4 * k;
                                let file = data.get(at + 3).copied().unwrap_or(0);
                                let bone = data.get(at + 2).copied().unwrap_or(0).wrapping_sub(base_of(file));
                                Influence { file_id: file, bone, weight: weight_of(half(data, at)) }
                            })
                            .collect()
                    })
                    .collect()
            })
            .collect();
        for (slot, lists) in slots.iter_mut().zip(&lists) {
            let Some(model) = slot.levels[level].as_mut() else { continue };
            for mesh in model.meshes.iter_mut().chain(model.shadow.iter_mut()) {
                apply(mesh, lists);
            }
        }
    }
}

fn level_data(slots: &[Slot], s: usize, level: usize) -> &[u8] {
    slots.get(s).and_then(|s| s.levels[level].as_ref()).map_or(&[][..], |m| &m.blend.data[..])
}

/// `matrix_history_merge` (`0x3693A8`): the first kept list alike within
/// [`NEAR`] gives this one its weights (as many as it holds, the bones left);
/// else the list is kept, its pairs copied into the next slot.
fn merge(history: &mut History, data: &mut [u8], count: usize, at: usize) {
    let me = list_at(data, count, at);
    for e in 0..history.counts.len() {
        let kept = history.view(e);
        if similar(&kept, &me, NEAR) {
            for k in 0..kept.count.max(0) as usize {
                let w = half(&history.slots, e * SLOT + 4 * k).to_le_bytes();
                if let Some(dst) = data.get_mut(at + 4 * k..at + 4 * k + 2) {
                    dst.copy_from_slice(&w);
                }
            }
            return;
        }
    }
    let e = history.counts.len();
    history.counts.push(count as i32);
    let n = (4 * count).min(data.len().saturating_sub(at));
    let bytes = data[at..at + n].to_vec();
    history.write(e * SLOT, &bytes);
}

fn apply(mesh: &mut Mesh, lists: &[Vec<Influence>]) {
    for (infl, &r) in mesh.influences.iter_mut().zip(&mesh.lists) {
        if let Some(list) = lists.get(r) {
            *infl = list.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(count: i32, p: [i16; 6]) -> List {
        List { count, p }
    }

    #[test]
    fn similar_follows_the_game() {
        // Three pairs: the same bones within 10, 20, 20.
        assert!(similar(&list(3, [50, 1, 30, 2, 20, 3]), &list(3, [45, 1, 40, 2, 15, 3]), NEAR));
        assert!(!similar(&list(3, [50, 1, 30, 2, 20, 3]), &list(3, [39, 1, 40, 2, 21, 3]), NEAR));
        // Crosswise: bones 2 and 3 swapped, their weights compared across.
        assert!(similar(&list(3, [50, 1, 30, 2, 20, 3]), &list(3, [50, 1, 20, 3, 30, 2]), NEAR));
        // One pair: the weight alone, else the three pairs' test on what follows.
        assert!(similar(&list(1, [100, 4, 7, 7, 7, 7]), &list(1, [100, 4, 0, 0, 0, 0]), NEAR));
        assert!(similar(&list(1, [95, 4, 0, 0, 0, 0]), &list(1, [100, 4, 0, 0, 0, 0]), NEAR));
        // Two pairs with different weights: equal only if what follows agrees.
        assert!(!similar(&list(2, [60, 4, 40, 5, 0, 9]), &list(2, [55, 4, 45, 5, 0, 8]), NEAR));
        assert!(similar(&list(2, [60, 4, 40, 5, 0, 9]), &list(2, [55, 4, 45, 5, 0, 9]), NEAR));
        // Exact (the palette's search).
        assert!(!similar(&list(3, [50, 1, 30, 2, 20, 3]), &list(3, [49, 1, 31, 2, 20, 3]), [0; 3]));
    }
}
