//! A location's world scripts (`.ssb` block kind 16): EA's Luno bytecode and
//! the tables that say when it runs. Spec: `docs/code/scripts.md`.

use crate::bytes::Reader;
use crate::{Result, bad};

use super::model::ObjectId;

const FORMAT: &str = "scripts";

/// The magic at the start of every Luno blob, `LUN\0`.
pub const LUNO_MAGIC: u32 = 0x004E_554C;

/// One location's scripts.
#[derive(Debug, Clone, Default)]
pub struct Scripts {
    /// The scripts run when the location's scripts start (`+0x14`), by index
    /// into [`Scripts::scripts`].
    pub startup: Vec<u32>,
    /// The event records (`+0x1C`): six script indices per scripted object,
    /// by event 0–5 (`None` for none).
    pub events: Vec<[Option<u32>; 6]>,
    /// The Luno blobs (`+0x3C`).
    pub scripts: Vec<Script>,
    /// Per instance id (the location's instances, `+0x48` → `+0x50`): its
    /// entry's event record, if it has one.
    pub instance_events: Vec<Option<u32>>,
    /// Per instance id: the flags its entry gives it (the high half of
    /// `+0x04`, `0x3AC9B8`): 0x20 and 0x40 let it collide (`world_segment_hits`).
    pub instance_flags: Vec<u16>,
    /// Per instance id: its entry, by index into [`Scripts::entries`].
    pub instance_entry: Vec<u16>,
    /// The instance entries (`+0x4C`/`+0x50`, from `+0x40`; instances of
    /// one model mostly share one): how an instance collides.
    pub entries: Vec<Entry>,
    /// The challenges (`+0x20`/`+0x24`): the location's Big Challenges.
    pub challenges: Vec<Challenge>,
    /// Per spline id (the location's splines, `+0x54`/`+0x58`, a word
    /// each): what `scripts_block_link` (`0x3AC828`) gives the spline at
    /// load.
    pub splines: Vec<SplineFlags>,
}

/// A spline's settings from its location's scripts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SplineFlags {
    /// Its flags (the word's low half, into both halves of the spline's
    /// `+0x1C`): 1 a rail (the rail queries' mask), 2 a stall spot (the
    /// handplants'), 4 a rail whose drift is doubled (`rail_step`).
    pub flags: u16,
    /// Its surface type (the high half, to the spline's `+0x28`): a rail's
    /// `Rider+0x438` while on it.
    pub surface: i16,
}

/// A challenge (0x54 bytes): `+0x00` its id (a name's hash), `+0x04` and
/// `+0x08` a count and the offset of its stages in the `+0x30` table (14
/// words each: a hash and script ids), `+0x0C`–`+0x48` sixteen script slots
/// (the first two set), `+0x4C` the script that puts its objects away,
/// `+0x50` a number (2).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Challenge {
    pub id: u32,
    /// Its scripts, run as it goes (the slots set, in order).
    pub scripts: Vec<u32>,
    /// The sixteen slots by place (`+0x0C`–`+0x48`): as a mission's
    /// process (`wscript_process_new` `0x3072C0`) 0 start, 1 tick, 2 end,
    /// 3–12 the events 0–9; then the mission's own (`wscript_mission_new`
    /// `0x306E50`): 13 (`+0x40`), 14 (`+0x44`) run when it is completed,
    /// 15 (`+0x48`) when it fails.
    pub slots: [Option<u32>; 16],
    /// Run for every challenge not under way as a race or challenge
    /// starts (`0x308AE0`, from `0x308988`): it hides the challenge's
    /// gates, flags and markers.
    pub off: Option<u32>,
    /// Its stages (`+0x04` the count, `+0x08` the offset of the first in
    /// the stage table `+0x30`): its process's tasks.
    pub stages: Vec<Stage>,
    /// `+0x50` (2 on the disc; the mission's `+0x60`, which
    /// `0x30B5E8` counts as running only when 2).
    pub number: u32,
}

/// A challenge's stage (0x38 bytes, `wscript_task_init` `0x307FA0`): an
/// id (a name's hash) and thirteen script slots: 0 start, 1 tick, 2 end,
/// 3–12 the events 0–9.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stage {
    pub id: u32,
    pub scripts: [Option<u32>; 13],
}

/// An instance entry: a u32 collision kind, the flags (the instance's in
/// the high half), the event record, the collision block, then a 12-byte
/// part per object of the instance's model (`docs/code/scripts.md`,
/// *Contact*).
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// What the instance collides with (`0x334350`): 0 nothing, 1 the meshes
    /// of [`Entry::collision`] (one per model object that has geometry, in
    /// order), 2 the model's own meshes, 3 a SphereTree block.
    pub kind: u32,
    /// The collision block (kinds 1 and 3).
    pub collision: Option<ObjectId>,
    pub parts: Vec<Part>,
}

/// How one model object of an instance collides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    /// Its mass (`+0x00`), 1e30 on most solid parts: the rider's query
    /// prefers a hit on a solid part with it set (`0x104E70`), and a solid
    /// part without one only bumps the rider (`rider_instance_push`,
    /// `0x1057B8`).
    pub mass: f32,
    /// Its bounce (`+0x04`, held to 0–1 by the push; 0 in the data seen).
    pub bounce: f32,
    /// Bit 0 pushes the rider out (`0x1057B8`), bit 1 a rider touching it
    /// fires the instance's event 2 (`0x105398`).
    pub flags: u16,
    /// Set on a few parts, carried into the hit (`+0x4C`); the rider's
    /// query skips them (`0x334350`, mode 1).
    pub tag: Option<u16>,
}

impl Part {
    pub const SOLID: u16 = 1;
    pub const TOUCH: u16 = 2;
}

/// A Luno blob: its instruction words and its functions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Script {
    pub code: Vec<u32>,
    pub functions: Vec<Function>,
}

/// A function record (16 bytes after the code).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Function {
    /// Its first instruction, the registers it needs and its argument slots.
    pub start: u32,
    pub registers: u32,
    pub args: u32,
}

/// Words an instruction takes: the loads, `closure`, `forloop` and the
/// constant pushes carry a second word.
pub fn instruction_len(op: u8) -> usize {
    if matches!(op, 0x14..=0x17 | 0x1D | 0x24..=0x27) { 2 } else { 1 }
}

impl Script {
    /// Its instructions: (index, word, the second word if it has one).
    pub fn instructions(&self) -> impl Iterator<Item = (usize, u32, Option<u32>)> + '_ {
        let mut pc = 0;
        std::iter::from_fn(move || {
            let w = *self.code.get(pc)?;
            let at = pc;
            let len = instruction_len((w & 0xFF) as u8);
            pc += len;
            Some((at, w, if len == 2 { self.code.get(at + 1).copied() } else { None }))
        })
    }
}

/// A script id: u8 location, u24 index.
fn index_of(id: u32) -> Option<u32> {
    (id != u32::MAX).then_some(id >> 8)
}

pub fn parse(data: &[u8]) -> Result<Scripts> {
    let mut r = Reader::new(data, FORMAT);
    let word = |r: &mut Reader, at: usize| -> Result<u32> {
        r.seek(at)?;
        r.u32_le()
    };
    let table = |r: &mut Reader, count_at: usize| -> Result<(usize, usize)> { Ok((word(r, count_at)? as usize, word(r, count_at + 4)? as usize)) };
    let (startup_count, startup_at) = table(&mut r, 0x10)?;
    let (event_count, events_at) = table(&mut r, 0x18)?;
    let (script_count, scripts_at) = table(&mut r, 0x38)?;
    let entries_base = word(&mut r, 0x40)? as usize;
    let instance_count = word(&mut r, 0x44)? as usize;
    let instance_index_at = word(&mut r, 0x48)? as usize;
    let (entry_count, entries_at) = table(&mut r, 0x4C)?;
    let (challenge_count, challenges_at) = table(&mut r, 0x20)?;
    let (spline_count, splines_at) = table(&mut r, 0x54)?;
    if [startup_count, event_count, script_count, instance_count, entry_count, challenge_count, spline_count].iter().any(|&n| n > data.len() / 2) {
        return Err(bad(FORMAT, "table counts cannot fit"));
    }

    let startup = (0..startup_count).map(|k| word(&mut r, startup_at + 4 * k).map(|id| id >> 8)).collect::<Result<_>>()?;
    let mut events = Vec::with_capacity(event_count);
    for k in 0..event_count {
        r.seek(events_at + 0x18 * k)?;
        let mut e = [None; 6];
        for slot in &mut e {
            *slot = index_of(r.u32_le()?);
        }
        events.push(e);
    }
    let mut scripts = Vec::with_capacity(script_count);
    for k in 0..script_count {
        let at = word(&mut r, scripts_at + 4 * k)? as usize;
        scripts.push(script(data, at)?);
    }
    let mut instance_events = Vec::with_capacity(instance_count);
    let mut instance_flags = Vec::with_capacity(instance_count);
    let mut instance_entry = Vec::with_capacity(instance_count);
    for i in 0..instance_count {
        r.seek(instance_index_at + 2 * i)?;
        let entry = r.u16_le()? as usize;
        if entry >= entry_count {
            return Err(bad(FORMAT, format!("instance {i}: entry {entry} of {entry_count}")));
        }
        let offset = word(&mut r, entries_at + 4 * entry)? as usize;
        instance_flags.push((word(&mut r, entries_base + offset + 4)? >> 16) as u16);
        instance_events.push(index_of(word(&mut r, entries_base + offset + 8)?));
        instance_entry.push(entry as u16);
    }
    // An entry holds no count of its parts (the game takes the model's
    // object count): each runs to the next, the last to the instance table.
    let offsets = (0..entry_count).map(|e| word(&mut r, entries_at + 4 * e).map(|o| o as usize)).collect::<Result<Vec<_>>>()?;
    let mut ends: Vec<usize> = offsets.clone();
    ends.push(instance_index_at.saturating_sub(entries_base));
    ends.sort_unstable();
    ends.dedup();
    let mut entries = Vec::with_capacity(entry_count);
    for (e, &offset) in offsets.iter().enumerate() {
        let end = ends[ends.partition_point(|&x| x <= offset).min(ends.len() - 1)];
        if end < offset + 0x10 || !(end - offset - 0x10).is_multiple_of(12) {
            return Err(bad(FORMAT, format!("entry {e}: {} bytes", end.wrapping_sub(offset))));
        }
        let at = entries_base + offset;
        let kind = word(&mut r, at)?;
        let block = word(&mut r, at + 0xC)?;
        let mut parts = Vec::with_capacity((end - offset - 0x10) / 12);
        for k in 0..(end - offset - 0x10) / 12 {
            r.seek(at + 0x10 + 12 * k)?;
            let mass = r.f32_le()?;
            let bounce = r.f32_le()?;
            let flags = r.u16_le()?;
            let tag = r.u16_le()?;
            parts.push(Part { mass, bounce, flags, tag: (tag != 0xFFFF).then_some(tag) });
        }
        entries.push(Entry { kind, collision: (block != u32::MAX).then_some(((block & 0xFF) as u8, block >> 8)), parts });
    }
    let mut challenges = Vec::with_capacity(challenge_count);
    for k in 0..challenge_count {
        let at = challenges_at + 0x54 * k;
        let id = word(&mut r, at)?;
        let slot_list = (0..16).map(|j| word(&mut r, at + 0xC + 4 * j).map(index_of)).collect::<Result<Vec<_>>>()?;
        let slots: [Option<u32>; 16] = std::array::from_fn(|j| slot_list[j]);
        let scripts = slot_list.into_iter().flatten().collect();
        let off = index_of(word(&mut r, at + 0x4C)?);
        let (stage_count, stages_at) = (word(&mut r, at + 4)? as usize, word(&mut r, at + 8)? as usize);
        if stage_count > data.len() / 0x38 {
            return Err(bad(FORMAT, format!("challenge {k}: {stage_count} stages")));
        }
        let mut stages = Vec::with_capacity(stage_count);
        for s in 0..stage_count {
            let sat = stages_at + 0x38 * s;
            let sid = word(&mut r, sat)?;
            let list = (0..13).map(|j| word(&mut r, sat + 4 + 4 * j).map(index_of)).collect::<Result<Vec<_>>>()?;
            stages.push(Stage { id: sid, scripts: std::array::from_fn(|j| list[j]) });
        }
        let number = word(&mut r, at + 0x50)?;
        challenges.push(Challenge { id, scripts, slots, off, stages, number });
    }
    let splines = (0..spline_count)
        .map(|k| word(&mut r, splines_at + 4 * k).map(|w| SplineFlags { flags: w as u16, surface: (w >> 16) as i16 }))
        .collect::<Result<_>>()?;
    Ok(Scripts { startup, events, scripts, instance_events, instance_flags, instance_entry, entries, challenges, splines })
}

/// A Luno blob at `at`: `LUN\0`, the function table's offset, the code from
/// +0x10, then 16-byte function records to the end of what the blob names.
fn script(data: &[u8], at: usize) -> Result<Script> {
    let mut r = Reader::new(data, FORMAT);
    r.seek(at)?;
    if r.u32_le()? != LUNO_MAGIC {
        return Err(bad(FORMAT, format!("no LUN magic at {at:#x}")));
    }
    let table = r.u32_le()? as usize;
    let functions_end = r.u32_le()? as usize;
    if table < 0x10 || functions_end < table || at + functions_end > data.len() {
        return Err(bad(FORMAT, format!("script at {at:#x}: table {table:#x}, end {functions_end:#x}")));
    }
    r.seek(at + 0x10)?;
    let code = (0..(table - 0x10) / 4).map(|_| r.u32_le()).collect::<Result<_>>()?;
    let mut functions = Vec::new();
    for k in 0..(functions_end - table) / 16 {
        r.seek(at + table + 16 * k + 4)?;
        functions.push(Function { start: r.u32_le()?, registers: r.u32_le()?, args: r.u32_le()? });
    }
    Ok(Script { code, functions })
}

/// An object id (u8 location, u24 instance id) as a script pushes it.
pub fn object_id(v: u32) -> ObjectId {
    ((v & 0xFF) as u8, v >> 8)
}
