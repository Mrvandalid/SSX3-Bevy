//! The Big Challenges' missions (`WScriptMission`, `docs/code/challenges.md`,
//! *The Big Challenges*): every location's challenge records made
//! processes in free ride (`challenges_start` `0x308988`), their stages the
//! tasks, run by the script manager's tick (`wscriptman_tick` `0x308F98`)
//! and controlled from the scripts (native 40, `wscript_mission_query`
//! `0x30A590`; native 47, the next stage), with the manager's request
//! queue (`+0x1C4`: a challenge's start offered, its failure), its result
//! (`+0x2AC`, which `challenge_end` `0x308E40` acts on), the HUD's one-tick
//! requests (`+0x04`–`+0x3F`) and the back end's mission words
//! (`BEMissionInt`: the character's big challenge words, [`Progress`]).
//!
//! The manager's state ([`Missions`]) is one for every location: the
//! scripts' owner lends it to each location's runtime as it runs, as it
//! does the challenge group. A mission's scripts run in its location's
//! runtime with the mission's own table as register 0.

use std::collections::VecDeque;

use glam::Mat4;
use ssx3_formats::world::script::Challenge;

use super::{RiderEffect, Runtime, ScriptEvent, i, params};
use crate::vm::{self, Arg, FuncRef, Value};

/// A process's or a task's state (`+0x00`): 0 idle, 1 started, 2
/// running, 3 ended.
pub const IDLE: u8 = 0;
pub const STARTED: u8 = 1;
pub const RUNNING: u8 = 2;
pub const ENDED: u8 = 3;

/// The record of the big challenges' table (`0x43EA10`, 88 of 36 bytes),
/// as the back end's mission interface reads it: `+0x00` the id (its
/// challenge record's), `+0x04` its name's string key, `+0x08` its
/// description's, `+0x0C` a word, `+0x10` its event, `+0x14` a value (500,
/// 1000, 2000), `+0x18` the money's index (`0x154010`, a halfword) with
/// the bytes `+0x1A` and `+0x1B` a new career's bits 0 and 4, `+0x1C` the
/// next challenge's id (−1 none), `+0x20` a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChallengeInfo {
    pub id: u32,
    pub name: u32,
    pub description: u32,
    pub event: i32,
    pub value: i32,
    pub money_index: i16,
    pub next: u32,
    /// `+0x22`: the music's end of the challenge (`big_challenge_music`
    /// `0x154810`, which `music_challenge_end` sends as cue 0x21 for 1,
    /// 0x22 for 2, 0x26 for 3; none for 0 and 4).
    pub music: i16,
}

impl ChallengeInfo {
    /// The table from its 88 × 36 bytes.
    pub fn table(bytes: &[u8]) -> Vec<ChallengeInfo> {
        let w = |r: &[u8], o: usize| u32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]]);
        bytes
            .chunks_exact(36)
            .map(|r| ChallengeInfo { id: w(r, 0), name: w(r, 4), description: w(r, 8), event: w(r, 0x10) as i32, value: w(r, 0x14) as i32, money_index: i16::from_le_bytes([r[0x18], r[0x19]]), next: w(r, 0x1C), music: i16::from_le_bytes([r[0x22], r[0x23]]) })
            .collect()
    }
}

/// The back end's mission interface for the big challenges (interface 10,
/// `BEMissionInt`), as the missions ask it: the player's character's words
/// (`+0x118` + index × 4 of rider 0's record in profile 0) by the table's
/// order (`0x1542B0`: an id's index, −1 none), and the table. Bit 0 the
/// challenge open (`0x153E98`, `0x154080`), bit 1 (`0x153E40`, `0x1540F0`;
/// set by a new career), bit 2 tried (`0x153EF0`, `0x154160`), bit 3 done
/// (`charsave_big_challenge_done`, `0x1541D0`), bit 4 offered
/// (`0x153F48`, `0x154240`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    pub words: Vec<u32>,
    pub table: Vec<ChallengeInfo>,
    /// Set when a word changed, for the owner to write back.
    pub changed: bool,
}

impl Progress {
    /// `0x1542B0`: the index of an id in the table, if there.
    pub fn index(&self, id: u32) -> Option<usize> {
        self.table.iter().take(0x58).position(|c| c.id == id)
    }

    /// Bit `n` of the challenge's word (false for an id not in the table,
    /// whose index −1 the game would read before the record).
    pub fn bit(&self, id: u32, n: u32) -> bool {
        self.index(id).and_then(|k| self.words.get(k)).is_some_and(|w| w >> n & 1 != 0)
    }

    /// Bit `n` of the challenge's word set to `on`.
    pub fn set_bit(&mut self, id: u32, n: u32, on: bool) {
        if let Some(w) = self.index(id).and_then(|k| self.words.get_mut(k)) {
            *w = (*w & !(1 << n)) | (u32::from(on) << n);
            self.changed = true;
        }
    }

    /// The record of an id.
    pub fn info(&self, id: u32) -> Option<ChallengeInfo> {
        self.table.get(self.index(id)?).copied()
    }
}

/// A request on the manager's queue (`+0x1C4`, 16 of 12 bytes, written by
/// `wscript_mission_query` for kinds 8, 9 and 0xB): the challenge's id,
/// the kind, the rider's index. The GameModule's tick reads its first
/// (`0x230854`): 8 opens the challenge's start (overlay 29), 9 fails the
/// mission and opens its failure (overlay 30).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QueueEntry {
    pub id: u32,
    pub kind: i32,
    pub rider: i32,
}

/// The HUD's one-tick requests (the manager's `+0x04`–`+0x3F`, cleared at
/// the start of each tick): native 98's two words (`+0x08`, `+0x0C`: the
/// challenge's score, shown in place of the run's, and its goal), native
/// 75's (`+0x14`, `+0x18`: a count and its total), native 76's (`+0x20`,
/// `+0x24`: the clock's ticks, counting down with the second negative),
/// native 81's (`+0x2C`: an instance's id word, `+0x30` the rider: the
/// rider's height above it), native 83's (`+0x38`: a trick's descriptor,
/// the trick asked for).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Requests {
    pub score: Option<(i32, i32)>,
    pub count: Option<(i32, i32)>,
    pub timer: Option<(i32, i32)>,
    pub height: Option<(u32, usize)>,
    pub trick: Option<[u32; 2]>,
}

/// What the missions ask of their owner (the riders, the sound, the career).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum MissionOutput {
    /// A mission started (`0x10F2B8` on the scripts' rider: `0x11A0E0`,
    /// message 0x1A for 1 s, which starts the HUD's GO).
    Started { rider: usize },
    /// A mission done (`0x10F2D8` on the scripts' rider: `0x11A110`,
    /// message 0x1B and `trick_reward(4, money)`; then
    /// `reward_challenge_done` of its slot and the race's peak), with the
    /// money it pays (0 when it was done before).
    Completed { rider: usize, money: i32 },
    /// The sounds: `0x29D608` (a mission completed), `0x29D8D8(n)` (a
    /// failure: 0 from the query's kind 5, 1 from `challenge_end`),
    /// `music_challenge_end(id)` (`0x29D408`), `0x29D3F8` (the start or
    /// retry chosen).
    SoundSuccess,
    SoundFail(i32),
    MusicEnd(u32),
    /// The replay reset and restarted (`replay_reset`, `replay_restart`).
    ReplayRestart,
}

/// A mission (`WScriptMission`, 0x78 bytes): its location, its record,
/// its process's state, current stage and stages' states, and its table
/// (register 0 of its scripts while it runs, `+0x1C`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Mission {
    pub location: u8,
    pub record: Challenge,
    pub state: u8,
    /// `+0x08`: the current stage (the count: none).
    pub stage: usize,
    pub stages: Vec<u8>,
    local: Option<Value>,
}

impl Mission {
    pub fn new(location: u8, record: Challenge) -> Self {
        let n = record.stages.len();
        Mission { location, record, state: IDLE, stage: n, stages: vec![IDLE; n], local: None }
    }

    /// `+0x20`: its id.
    pub fn id(&self) -> u32 {
        self.record.id
    }
}

/// Which list a mission is on (`+0x2B4` idle, `+0x2B8` running, `+0x2BC`
/// to start next tick).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum List {
    Idle,
    Running,
    Next,
}

/// The script manager's missions and what goes with them.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Missions {
    pub list: Vec<Mission>,
    lists: Vec<List>,
    /// The order of the running list (`+0x2B8`), newest first.
    running: Vec<usize>,
    /// `+0x2A4`: the current process (while its scripts or events run).
    pub current: Option<usize>,
    /// `+0x2A0`: the challenge under way (−1 none), `+0x2AC` the result
    /// `challenge_end` acts on and `+0x2B0` its challenge.
    pub under_way: i32,
    pub result: i32,
    pub result_id: i32,
    /// `+0x1C4`.
    pub queue: VecDeque<QueueEntry>,
    pub requests: Requests,
    /// `+0x29C`: the trick event's payload while it is handled.
    payload: Option<[u32; 2]>,
    pub progress: Progress,
    /// `+0x00`: the rider the scripts act for.
    pub rider: usize,
    /// Mission mode: free ride (the kind byte 4) with one player.
    pub mission_mode: bool,
    pub outputs: Vec<MissionOutput>,
    /// The challenges' put-away asked from within a script (the owner runs
    /// every location's after the call: `challenges_put_away` walks every
    /// location's records).
    pub put_away: bool,
    /// Calls on missions of another location than the running script's,
    /// for the owner to make after it (`wscript_process_control` by id).
    pub deferred: Vec<(u32, i32)>,
}

impl Missions {
    pub fn new(progress: Progress, mission_mode: bool) -> Self {
        Missions { under_way: -1, result: 0, result_id: -1, progress, mission_mode, ..Default::default() }
    }

    /// `challenges_start`'s missions (`wscript_mission_alloc` with 0: onto
    /// the idle list), made for every location's challenge records in
    /// mission mode.
    pub fn add(&mut self, location: u8, record: Challenge) {
        self.list.push(Mission::new(location, record));
        self.lists.push(List::Idle);
    }

    /// `wscript_lists_clear` (`0x308C60`): the running, next-tick and idle
    /// lists emptied, every mission destroyed (`0x30AEE0`; no script of
    /// theirs runs, what they showed stays as it is). The manager's other
    /// state (the challenge under way, the queue, the result) is kept.
    pub fn clear(&mut self) {
        self.list.clear();
        self.lists.clear();
        self.running.clear();
        self.current = None;
    }

    /// `wscript_location_drop` (`0x308C98`) on the missions: every one of
    /// the location's, on any list, destroyed (`0x30AE10`); the current
    /// process kept when it is another location's.
    pub fn drop_location(&mut self, location: u8) {
        let kept: Vec<usize> = (0..self.list.len()).filter(|&k| self.list[k].location != location).collect();
        let to = |k: usize| kept.iter().position(|&j| j == k);
        self.running = self.running.iter().filter_map(|&k| to(k)).collect();
        self.current = self.current.and_then(to);
        self.lists = kept.iter().map(|&k| self.lists[k]).collect();
        let mut list = std::mem::take(&mut self.list);
        let mut k = 0;
        list.retain(|_| {
            k += 1;
            kept.contains(&(k - 1))
        });
        self.list = list;
    }

    /// `0x30B048` on a list: the mission with the id.
    fn find(&self, list: List, id: u32) -> Option<usize> {
        match list {
            List::Running => self.running.iter().copied().find(|&k| self.list[k].id() == id),
            _ => (0..self.list.len()).find(|&k| self.lists[k] == list && self.list[k].id() == id),
        }
    }

    fn move_running(&mut self, k: usize) {
        self.lists[k] = List::Running;
        self.running.retain(|&j| j != k);
        self.running.insert(0, k);
    }

    fn move_idle(&mut self, k: usize) {
        self.lists[k] = List::Idle;
        self.running.retain(|&j| j != k);
    }

    /// The running missions, in the list's order.
    pub fn running(&self) -> Vec<usize> {
        self.running.clone()
    }

    /// The missions waiting to start (`+0x2BC`).
    pub fn waiting(&self) -> Vec<usize> {
        (0..self.list.len()).filter(|&k| self.lists[k] == List::Next).collect()
    }

    /// `0x30B5E8`: a mission running (its `+0x60`, the record's number, 2).
    pub fn any_running(&self) -> bool {
        self.running.iter().any(|&k| self.list[k].record.number == 2)
    }

    /// `0x30C548`: the queue's first taken off.
    pub fn pop(&mut self) -> Option<QueueEntry> {
        self.queue.pop_front()
    }

    /// `0x30C4E8`: a request at the queue's end (16 places, the oldest
    /// written over).
    fn push(&mut self, e: QueueEntry) {
        if self.queue.len() == 16 {
            self.queue.pop_front();
        }
        self.queue.push_back(e);
    }

    /// `wscriptman_tick`'s start: the requests cleared, the missions
    /// waiting moved to the idle list (each then started, by the owner).
    pub fn begin_tick(&mut self) -> Vec<usize> {
        self.requests = Requests::default();
        let next = self.waiting();
        for &k in &next {
            self.lists[k] = List::Idle;
        }
        next
    }

    /// The overlays' choices (`0x30B268`–`0x30B480`): the challenge's
    /// start chosen with none running (1), chosen again while one runs (2,
    /// a restart), declined (3), abandoned (4), restarted from a replay
    /// (5), stopped (6); each with the challenge under way's id (the
    /// replay's and playback's calls aside).
    pub fn choose(&mut self, result: i32, id: Option<u32>) {
        if let Some(id) = id {
            self.under_way = id as i32;
        }
        self.result_id = self.under_way;
        self.result = result;
        if matches!(result, 3 | 4) {
            self.under_way = -1;
        }
    }

    /// `wscript_mission_abort` (`0x30B520`): with a challenge under way,
    /// its running mission stopped without its end script
    /// (`wscript_process_stop` `0x307AA0`: state 3, idle, its table
    /// released), the challenge none, the result 0 and its challenge none;
    /// then every process still running back on the idle list with its
    /// state 0; the queue at `+0x1C4` reset (`mstats_reset`).
    pub fn stop_all(&mut self) {
        if self.under_way != -1 {
            if let Some(k) = u32::try_from(self.under_way).ok().and_then(|id| self.find(List::Running, id)) {
                self.list[k].state = ENDED;
                self.move_idle(k);
                self.list[k].local = None;
            }
            self.under_way = -1;
            self.result = 0;
            self.result_id = -1;
        }
        for k in std::mem::take(&mut self.running) {
            self.lists[k] = List::Idle;
            self.list[k].state = IDLE;
        }
        self.queue.clear();
    }
}

impl Missions {
    /// The processes' tables copied as a save state writes them
    /// (`wscript_process_save` `0x307D60`).
    pub fn copy_tables(&mut self) {
        for m in &mut self.list {
            m.local = m.local.as_ref().map(Value::saved_table);
        }
    }

    /// `wscriptman_load` (`0x30BA48`) of `saved` over the missions as they
    /// are now: the manager's first 0x28C bytes (the scripts' rider, the
    /// requests, the queue at `+0x1C4`) back; every running and waiting
    /// process put on the idle list with its state 0; then the saved
    /// running and waiting lists rebuilt in their order, each process
    /// with its saved state, stage, stages and table
    /// (`wscript_list_load` `0x30BC10`, `wscript_process_load`
    /// `0x307E40`). The idle list isn't saved: an idle process keeps what
    /// it has now. What lies past `+0x28C` (the challenge under way, the
    /// result and its challenge) isn't saved either and stays; the
    /// current process and the payload are cleared.
    pub fn load(&mut self, saved: &Missions) {
        self.rider = saved.rider;
        self.requests = saved.requests;
        self.queue = saved.queue.clone();
        for k in 0..self.list.len() {
            if self.lists[k] != List::Idle {
                self.lists[k] = List::Idle;
                self.list[k].state = IDLE;
            }
        }
        self.running.clear();
        for k in 0..self.list.len().min(saved.list.len()) {
            if saved.lists[k] == List::Idle {
                continue;
            }
            let (m, s) = (&mut self.list[k], &saved.list[k]);
            (m.state, m.stage, m.stages) = (s.state, s.stage, s.stages.clone());
            m.local = s.local.as_ref().map(Value::saved_table);
            self.lists[k] = saved.lists[k];
        }
        self.running = saved.running.iter().copied().filter(|&k| k < self.list.len()).collect();
        self.current = None;
        self.payload = None;
    }
}

/// A script id's index in its location (the id's high 24 bits).
fn index(id: Option<u32>) -> Option<u32> {
    id
}

impl Runtime {
    /// The missions lent ([`Missions`]); none outside mission mode.
    fn ms(&mut self) -> Option<&mut Missions> {
        self.missions.as_mut()
    }

    /// `wscript_process_run` (`0x30A9C0`) / `wscript_task_run`
    /// (`0x30AAD0`): a script of mission `k` run with its table as
    /// register 0 (a scratch table when it has none), the mission current
    /// for the call, the current instance kept.
    fn mission_run(&mut self, k: usize, script: Option<u32>) {
        let Some(script) = index(script) else { return };
        let Some(ms) = self.missions.as_mut() else { return };
        let was = ms.current.replace(k);
        let env = ms.list[k].local.clone().unwrap_or_else(|| Value::new_table_slots(8));
        let scripts = std::mem::take(&mut self.scripts);
        let instance = self.current;
        vm::call(&scripts.scripts, FuncRef { script: script as usize, func: 0 }, &env, Value::Nil, self);
        self.scripts = scripts;
        self.current = instance;
        if let Some(ms) = self.missions.as_mut() {
            ms.current = was;
        }
    }

    /// The process's script slots: 0 start, 1 tick, 2 end, 3–12 events.
    fn mission_slot(&self, k: usize, slot: usize) -> Option<u32> {
        self.missions.as_ref()?.list.get(k)?.record.slots.get(slot).copied().flatten()
    }

    fn stage_slot(&self, k: usize, stage: usize, slot: usize) -> Option<u32> {
        self.missions.as_ref()?.list.get(k)?.record.stages.get(stage)?.scripts.get(slot).copied().flatten()
    }

    /// The mission's start (its vtable `+0x24`, `0x306F18`): `0x10F2B8` on
    /// the scripts' rider, then the process's start
    /// (`wscript_process_start` `0x307968`): a new table of 8 slots, state
    /// 1, stage 0; its start script; onto the running list; stage 0
    /// started.
    pub fn mission_start(&mut self, k: usize) {
        let Some(ms) = self.ms() else { return };
        let rider = ms.rider;
        ms.outputs.push(MissionOutput::Started { rider });
        let m = &mut ms.list[k];
        m.local = Some(Value::new_table_slots(8));
        m.state = STARTED;
        m.stage = 0;
        for s in &mut m.stages {
            *s = IDLE;
        }
        let start = self.mission_slot(k, 0);
        if start.is_some() {
            self.mission_run(k, start);
        }
        if let Some(ms) = self.ms() {
            ms.move_running(k);
        }
        self.stage_start(k);
    }

    /// The current stage's start (`wscript_task_start` `0x3083D8`): unless
    /// started, state 1 and its start script.
    fn stage_start(&mut self, k: usize) {
        let Some(ms) = self.missions.as_mut() else { return };
        let m = &mut ms.list[k];
        let s = m.stage;
        if s >= m.stages.len() || m.stages[s] == STARTED {
            return;
        }
        m.stages[s] = STARTED;
        let script = self.stage_slot(k, s, 0);
        self.mission_run(k, script);
    }

    /// `wscript_task_end` (`0x308448`): unless ended, state 3 and its end
    /// script.
    fn stage_end(&mut self, k: usize) {
        let Some(ms) = self.missions.as_mut() else { return };
        let m = &mut ms.list[k];
        let s = m.stage;
        if s >= m.stages.len() || m.stages[s] == ENDED {
            return;
        }
        m.stages[s] = ENDED;
        let script = self.stage_slot(k, s, 2);
        self.mission_run(k, script);
    }

    /// `wscript_process_tick` (`0x307520`): a started process running; a
    /// running one ticks its current stage (`wscript_task_tick`
    /// `0x308050`: a started stage running and its tick script, a running
    /// one its tick script), then, still running, its own tick script.
    pub fn mission_tick(&mut self, k: usize) {
        let Some(ms) = self.missions.as_mut() else { return };
        let m = &mut ms.list[k];
        if m.state == STARTED {
            m.state = RUNNING;
        }
        if m.state != RUNNING {
            return;
        }
        let s = m.stage;
        if s < m.stages.len() {
            if m.stages[s] == STARTED {
                m.stages[s] = RUNNING;
            }
            if m.stages[s] == RUNNING {
                let script = self.stage_slot(k, s, 1);
                self.mission_run(k, script);
            }
        }
        if self.missions.as_ref().is_some_and(|ms| ms.list[k].state == RUNNING) {
            let script = self.mission_slot(k, 1);
            self.mission_run(k, script);
        }
    }

    /// An event to a running mission (`wscriptman_tick`'s dispatch): with
    /// flag 0x20000 the process's script for its kind
    /// (`wscript_process_event` `0x3075E8`), with 0x10000 its current
    /// stage's when that runs (`wscript_task_event` `0x3080C8`); a trick
    /// (kind 3) with its descriptor as the payload for the call.
    pub fn mission_event(&mut self, k: usize, e: &ScriptEvent) {
        let kind = usize::from(e.kind);
        if kind > 9 {
            return;
        }
        let trick = (e.kind == 3).then_some([e.payload, e.extra]);
        if e.flags & 0x20000 != 0 {
            let script = self.mission_slot(k, 3 + kind);
            self.with_payload(trick, |rt| rt.mission_run(k, script));
        }
        if e.flags & 0x10000 != 0 {
            let Some(ms) = self.missions.as_ref() else { return };
            let m = &ms.list[k];
            let s = m.stage;
            if s < m.stages.len() && m.stages[s] == RUNNING {
                let script = self.stage_slot(k, s, 3 + kind);
                self.with_payload(trick, |rt| rt.mission_run(k, script));
            }
        }
    }

    fn with_payload(&mut self, payload: Option<[u32; 2]>, f: impl FnOnce(&mut Self)) {
        if let Some(ms) = self.missions.as_mut() {
            ms.payload = payload;
        }
        f(self);
        if let Some(ms) = self.missions.as_mut() {
            ms.payload = None;
        }
    }

    /// `wscript_process_next_task` (`0x307B38`): unless ended, the current
    /// stage ended, then the next started, or past the last the process's
    /// `+0x14` (a mission's `0x306F68`: when it is the one under way, its
    /// end, its completion and the success sound).
    fn mission_next_stage(&mut self, k: usize) {
        let Some(ms) = self.missions.as_ref() else { return };
        if ms.list[k].state == ENDED {
            return;
        }
        self.stage_end(k);
        let Some(ms) = self.missions.as_mut() else { return };
        let m = &mut ms.list[k];
        if m.stage + 1 < m.stages.len() {
            m.stage += 1;
            self.stage_start(k);
        } else {
            let id = m.id();
            if ms.find(List::Running, id).is_some() && ms.under_way == id as i32 {
                self.mission_end(k);
                self.mission_completed(k);
                if let Some(ms) = self.ms() {
                    ms.outputs.push(MissionOutput::SoundSuccess);
                }
            }
        }
    }

    /// `wscript_process_end` (`0x307A58`): state 3, its end script, then
    /// stopped.
    fn mission_end(&mut self, k: usize) {
        if let Some(ms) = self.ms() {
            ms.list[k].state = ENDED;
        }
        let script = self.mission_slot(k, 2);
        self.mission_run(k, script);
        self.mission_stop(k);
    }

    /// `wscript_process_stop` (`0x307AA0`): state 3, back to the idle
    /// list, its table released.
    fn mission_stop(&mut self, k: usize) {
        if let Some(ms) = self.ms() {
            ms.list[k].state = ENDED;
            ms.move_idle(k);
            ms.list[k].local = None;
        }
    }

    /// The mission completed (its `+0x94`, `0x307030`): not done before,
    /// done (bit 3) and its money (`0x151220` of `0x154010`, [`challenge_money`]); the scripts' rider credited
    /// (`0x10F2D8`); then by the next challenge (`0x154048`, `+0x1C`): none,
    /// its success script (the record's `+0x44`); else this one no longer
    /// offered (bit 4 cleared), the success script, and the next, when
    /// open (bit 0), made new (bit 0 cleared, bits 1 and 4 set);
    /// `challenges_put_away`, the mission off the running list
    /// (`0x309828`: the challenge under way none), the replay reset and
    /// restarted.
    fn mission_completed(&mut self, k: usize) {
        let Some(ms) = self.ms() else { return };
        let id = ms.list[k].id();
        let mut money = 0;
        if !ms.progress.bit(id, 3) {
            ms.progress.set_bit(id, 3, true);
            money = challenge_money(ms.progress.info(id).map_or(0, |c| c.money_index));
        }
        let rider = ms.rider;
        ms.outputs.push(MissionOutput::Completed { rider, money });
        let next = ms.progress.info(id).map_or(u32::MAX, |c| c.next);
        if next != u32::MAX {
            ms.progress.set_bit(id, 4, false);
        }
        let success = self.mission_slot(k, 14);
        if success.is_some() {
            self.mission_run(k, success);
        }
        let Some(ms) = self.ms() else { return };
        if next != u32::MAX && ms.progress.bit(next, 0) {
            ms.progress.set_bit(next, 0, false);
            ms.progress.set_bit(next, 1, true);
            ms.progress.set_bit(next, 4, true);
        }
        ms.put_away = true;
        if ms.running.contains(&k) {
            ms.move_idle(k);
        }
        ms.under_way = -1;
        ms.outputs.push(MissionOutput::ReplayRestart);
    }

    /// The mission failed (its `+0x9C`, `0x3071E8`): tried (bit 2) unless
    /// it was; its failure script (the record's `+0x48`), or without one
    /// its put-away (`+0xA4`: the record's `+0x4C`); stopped when running.
    fn mission_failed(&mut self, k: usize) {
        let Some(ms) = self.ms() else { return };
        let id = ms.list[k].id();
        if !ms.progress.bit(id, 2) {
            ms.progress.set_bit(id, 2, true);
        }
        let fail = self.mission_slot(k, 15);
        match fail {
            Some(_) => self.mission_run(k, fail),
            None => {
                let off = self.missions.as_ref().and_then(|ms| ms.list[k].record.off);
                self.mission_run(k, off);
            }
        }
        if self.missions.as_ref().is_some_and(|ms| ms.list[k].state == RUNNING) {
            self.mission_stop(k);
        }
    }

    /// `wscript_process_control` (`0x30A450`) on a mission of this
    /// location (by id, or the current one for −1): 1 started from the
    /// idle list, 0 ended, 2 its next stage, 0x12 stopped (all from the
    /// running list). A mission of another location is called there and
    /// then ([`Runtime::call_peer`]), or, from a peer back on the location
    /// lent the call, left to the owner ([`Missions::deferred`]).
    fn process_control(&mut self, id: i32, kind: i32) {
        let Some(ms) = self.missions.as_ref() else { return };
        let list = if kind == 1 { List::Idle } else { List::Running };
        let k = match u32::try_from(id) {
            Ok(id) => ms.find(list, id),
            Err(_) => ms.current,
        };
        let Some(k) = k else { return };
        if ms.list[k].location != self.location {
            let (id, l) = (ms.list[k].id(), ms.list[k].location);
            if !self.call_peer(l, |rt| rt.mission_control(id, kind))
                && let Some(ms) = self.ms()
            {
                ms.deferred.push((id, kind));
            }
            return;
        }
        match kind {
            1 => {
                let was = self.ms().map(|ms| ms.current.replace(k));
                self.mission_start(k);
                if let (Some(ms), Some(was)) = (self.ms(), was) {
                    ms.current = was;
                }
            }
            0 => self.mission_end(k),
            2 => self.mission_next_stage(k),
            0x12 => self.mission_stop(k),
            _ => {}
        }
    }

    /// A call the owner makes on a mission of this location
    /// ([`Missions::deferred`], [`Runtime::process_control`]).
    pub fn mission_control(&mut self, id: u32, kind: i32) {
        if kind == 3 {
            self.mission_restart(id);
        } else {
            self.process_control(id as i32, kind);
        }
    }

    /// A mission of this location restarted (`wscript_mission_query`'s
    /// kind 3, the process's `+0x8C`, `0x306FD8`): ended when running,
    /// then started.
    pub fn mission_restart(&mut self, id: u32) {
        let Some(ms) = self.missions.as_ref() else { return };
        let Some(k) = ms.find(List::Running, id).or_else(|| ms.find(List::Idle, id)) else { return };
        if ms.list[k].location != self.location {
            return;
        }
        if ms.list[k].state == RUNNING {
            self.mission_end(k);
        }
        self.mission_start(k);
    }

    /// `wscript_mission_query` (`0x30A590`): outside mission mode only
    /// kinds 0xF and 0x13 answer; `rider` (not −1) becomes the scripts'
    /// rider for the call. Kinds 0–2 and 0x12 control the mission (by id,
    /// or the current one); 8, 9 and 0xB put a request on the queue (when
    /// no replay plays); 3 restarts the mission (running or idle) and ends
    /// the music's challenge; 4 its out-of-stages, 5 its failure with
    /// `0x29D8D8(0)`, 0x11 its put-away; 0xC–0x10 and 0x13 ask the back
    /// end (the id, or the current mission's): 0xC bit 1, 0xD bit 0, 0xE
    /// bit 2, 0xF bit 3 (done), 0x10 bit 4 when the result isn't 1 and no
    /// mission runs, 0x13 no next challenge.
    pub fn mission_query(&mut self, id: i32, kind: i32, rider: i32) -> bool {
        let Some(ms) = self.missions.as_mut() else { return false };
        if !matches!(kind, 0xF | 0x13) && !ms.mission_mode {
            return false;
        }
        let was = ms.rider;
        if rider != -1 {
            ms.rider = rider as usize;
        }
        match kind {
            0..=2 | 0x12 => self.process_control(id, kind),
            8 | 9 | 0xB => {
                if let (Some(ms), Ok(id)) = (self.ms(), u32::try_from(id)) {
                    let rider = ms.rider as i32;
                    ms.push(QueueEntry { id, kind, rider });
                }
            }
            _ => {}
        }
        let answer = self.mission_answer(id, kind);
        if let Some(ms) = self.ms() {
            ms.rider = was;
        }
        answer
    }

    fn mission_answer(&mut self, id: i32, kind: i32) -> bool {
        let Some(ms) = self.missions.as_ref() else { return false };
        // `0x30ABE0`: the current process when it is a mission.
        let current = ms.current;
        let by_id = |list: List| u32::try_from(id).ok().and_then(|id| ms.find(list, id));
        let target = |ms: &Missions| -> Option<u32> {
            match u32::try_from(id) {
                Ok(id) => Some(id),
                Err(_) => current.map(|k| ms.list[k].id()),
            }
        };
        match kind {
            3 => {
                let k = if id == -1 { current } else { by_id(List::Running).or_else(|| by_id(List::Idle)) };
                if let Some(k) = k {
                    let mid = ms.list[k].id();
                    if self.missions.as_ref().is_some_and(|ms| ms.list[k].location == self.location) {
                        // Its restart (`+0x8C`, `0x306FD8`): ended when
                        // running, then started.
                        if self.missions.as_ref().is_some_and(|ms| ms.list[k].state == RUNNING) {
                            self.mission_end(k);
                        }
                        self.mission_start(k);
                    } else {
                        let l = self.missions.as_ref().map_or(self.location, |ms| ms.list[k].location);
                        if !self.call_peer(l, |rt| rt.mission_restart(mid))
                            && let Some(ms) = self.ms()
                        {
                            ms.deferred.push((mid, 3));
                        }
                    }
                    if let (Some(ms), Ok(id)) = (self.ms(), u32::try_from(id)) {
                        ms.outputs.push(MissionOutput::MusicEnd(id));
                    }
                }
                false
            }
            4 => {
                let k = if id == -1 { current } else { by_id(List::Running) };
                if let Some(k) = k {
                    self.mission_next_stage_out(k);
                }
                false
            }
            5 => {
                let k = if id == -1 { current } else { by_id(List::Running) };
                if let Some(k) = k {
                    self.mission_failed(k);
                    if let Some(ms) = self.ms() {
                        ms.outputs.push(MissionOutput::SoundFail(0));
                    }
                }
                false
            }
            0x11 => {
                let k = if id == -1 { current } else { by_id(List::Running).or_else(|| by_id(List::Idle)) };
                if let Some(k) = k {
                    let off = self.missions.as_ref().and_then(|ms| ms.list[k].record.off);
                    self.mission_run(k, off);
                }
                false
            }
            0xC..=0xF | 0x13 => {
                let Some(t) = target(ms) else { return false };
                match kind {
                    0xC => ms.progress.bit(t, 1),
                    0xD => ms.progress.bit(t, 0),
                    0xE => ms.progress.bit(t, 2),
                    0xF => ms.progress.bit(t, 3),
                    _ => ms.progress.info(t).is_none_or(|c| c.next == u32::MAX),
                }
            }
            0x10 => {
                let Some(t) = target(ms) else { return false };
                ms.result != 1 && !ms.any_running() && ms.progress.bit(t, 4)
            }
            _ => false,
        }
    }

    /// A mission's `+0x14` (`0x306F68`, out of stages) asked directly
    /// (kind 4).
    fn mission_next_stage_out(&mut self, k: usize) {
        let Some(ms) = self.missions.as_ref() else { return };
        let id = ms.list[k].id();
        if ms.find(List::Running, id).is_some() && ms.under_way == id as i32 {
            self.mission_end(k);
            self.mission_completed(k);
            if let Some(ms) = self.ms() {
                ms.outputs.push(MissionOutput::SoundSuccess);
            }
        }
    }

    /// `challenges_put_away` (`0x308AE0`) for this location: each challenge
    /// record but the one under way runs its put-away script (`+0x4C`)
    /// with a table of its own as register 0; the current instance, touch
    /// and process none after.
    pub fn put_away_challenges(&mut self, under_way: i32) {
        let records: Vec<Option<u32>> = self.scripts.challenges.iter().filter(|c| c.id as i32 != under_way).map(|c| c.off).collect();
        for off in records.into_iter().flatten() {
            let scripts = std::mem::take(&mut self.scripts);
            let env = Value::new_table_slots(8);
            vm::call(&scripts.scripts, FuncRef { script: off as usize, func: 0 }, &env, Value::Nil, self);
            self.scripts = scripts;
        }
        self.current = None;
        self.touch = super::Touch::default();
        if let Some(ms) = self.ms() {
            ms.current = None;
        }
    }

    /// The missions' natives (`docs/code/scripts.md`, *Natives*), when the
    /// manager's missions are lent: none answered otherwise.
    pub(super) fn mission_native(&mut self, index: u8, args: &[Arg]) -> Option<Value> {
        let int = |tag: u8, default: i32| args.iter().find(|a| a.tag == tag).and_then(|a| a.value.as_int()).unwrap_or(default);
        match index {
            // `native_mission` (`0x301018`; defaults −1, −1): nil for no id.
            40 => {
                let id = int(0, -1);
                if id == -1 {
                    return Some(Value::Nil);
                }
                let kind = int(1, -1);
                Some(Value::Int(i32::from(self.mission_query(id, kind, -1))))
            }
            // `native_goal` (`0x302B18`; default −1, the current): the next
            // stage.
            47 => {
                let id = int(0, -1);
                self.process_control(id, 2);
                Some(Value::Nil)
            }
            // Native 62 (`0x3031B8` → `wscript_process_task_id` `0x307700`;
            // unused): an integer kind, the current process's current
            // task's id while its index is below the count, else −1.
            62 => {
                let id = self.missions.as_ref().and_then(|ms| ms.current.map(|k| &ms.list[k])).and_then(|m| m.record.stages.get(m.stage)).map_or(u32::MAX, |s| s.id);
                Some(Value::Kind(id))
            }
            // `native_rider_is` (`0x302C20`; default 0) and native 79
            // (`0x3034D8`; default −1): the parameter mapped to a kind of
            // `rider_predicate` (79's jump table `0x489170`), 0 outside
            // 0–18.
            50 | 79 => {
                const KINDS: [usize; 19] = [3, 2, 4, 0, 1, 5, 6, 7, 17, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18];
                let p = int(0, if index == 50 { 0 } else { -1 });
                Some(Value::Int(usize::try_from(p).ok().and_then(|p| KINDS.get(p)).map_or(0, |&k| self.mission_rider.predicates[k])))
            }
            // Native 63 (`0x303220`; no parameter): the rail's id while the
            // scripts' rider grinds (`rider_predicate` kind 4: the rail
            // mode's object's `+0x24`), else −1.
            63 => Some(Value::Int(if self.mission_rider.predicates[4] != 0 { self.mission_rider.rail } else { -1 })),
            // Native 59 (`0x302FE8`): the rider's speed.
            59 => Some(Value::Float(self.mission_rider.speed)),
            // `native_respawn_at` (`0x300670`): the scripts' rider put at
            // the instance's matrix, waiting at a gate.
            64 => {
                if let Some(id) = self.target(args)
                    && let Some(m) = self.instance_matrix(id)
                {
                    let rider = self.missions.as_ref().map_or(0, |ms| ms.rider);
                    self.rider_effects.push((rider, RiderEffect::Respawn(m)));
                }
                Some(Value::Nil)
            }
            // `native_rider_touching` (`0x301AA0`): the rider's last query
            // hit the instance (its id among `Rider+0x5B8`).
            65 => {
                let id = self.target(args).map(|id| id << 8 | u32::from(self.location));
                Some(Value::Int(i32::from(id.is_some_and(|id| self.mission_rider.touched.contains(&id)))))
            }
            // Natives 98, 75, 76 (`0x303D18`, `0x303E28`, `0x303F38`;
            // defaults 0, −1, but 75's 0, 0): the HUD's requests.
            98 | 75 | 76 => {
                let p = params(&[Value::Int(0), Value::Int(if index == 75 { 0 } else { -1 })], args);
                let v = (i(&p, 0), i(&p, 1));
                if let Some(ms) = self.ms() {
                    match index {
                        98 => ms.requests.score = Some(v),
                        75 => ms.requests.count = Some(v),
                        _ => ms.requests.timer = Some(v),
                    }
                }
                Some(Value::Nil)
            }
            // Native 81 (`0x304048`; default the current instance): the
            // rider's height above the instance asked of the HUD.
            81 => {
                if let Some(id) = self.target(args)
                    && let Some(ms) = self.missions.as_mut()
                {
                    let rider = ms.rider;
                    ms.requests.height = Some((id << 8 | u32::from(self.location), rider));
                }
                Some(Value::Nil)
            }
            // Native 83 (`0x3042E0`; sixteen fields, 0): a trick's
            // descriptor built from its fields, asked of the HUD.
            83 => {
                let f = |k: u8| int(k, 0) as u32;
                let lo = f(0) & 7 | (f(1) & 0xF) << 3 | (f(2) & 7) << 7 | (f(3) & 3) << 10 | (f(4) & 0xF) << 12 | (f(5) & 7) << 16 | (f(6) & 7) << 19 | (f(7) & 0x3F) << 22 | (f(8) & 0xF) << 28;
                let hi = f(9) & 7 | (f(10) & 0x7F) << 3 | (f(11) & 1) << 10 | (f(12) & 0x7F) << 11 | (f(13) & 3) << 18 | (f(15) & 0xF) << 20 | (f(14) & 7) << 24;
                if let Some(ms) = self.ms() {
                    ms.requests.trick = Some([lo, hi]);
                }
                Some(Value::Nil)
            }
            // Native 78 (`0x3033D8` → `wscript_event_field` `0x30AC30`): a
            // field of the trick being handled, 0 outside one.
            78 => {
                let k = int(0, 0);
                let d = self.missions.as_ref().and_then(|ms| ms.payload);
                Some(Value::Int(d.map_or(0, |d| descriptor_field(d, k))))
            }
            _ => None,
        }
    }
}

/// `wscript_event_field` (`0x30AC30`): field `k` of a trick's descriptor
/// (the inverse of native 83's packing): word 0's bits 0–2, 3–6, 7–9,
/// 10–11, 12–15, 16–18, 19–21, 22–27, 28–31; word 1's bits 0–2, 3–9, 10,
/// 11–17, 18–19, then 24–26 (field 14) and 20–23 (field 15).
pub fn descriptor_field(d: [u32; 2], k: i32) -> i32 {
    let bits = |w: u32, at: u32, n: u32| ((w >> at) & ((1 << n) - 1)) as i32;
    match k {
        0 => bits(d[0], 0, 3),
        1 => bits(d[0], 3, 4),
        2 => bits(d[0], 7, 3),
        3 => bits(d[0], 10, 2),
        4 => bits(d[0], 12, 4),
        5 => bits(d[0], 16, 3),
        6 => bits(d[0], 19, 3),
        7 => bits(d[0], 22, 6),
        8 => bits(d[0], 28, 4),
        9 => bits(d[1], 0, 3),
        10 => bits(d[1], 3, 7),
        11 => bits(d[1], 10, 1),
        12 => bits(d[1], 11, 7),
        13 => bits(d[1], 18, 2),
        14 => bits(d[1], 24, 3),
        15 => bits(d[1], 20, 4),
        _ => 0,
    }
}

/// `0x151220` (the economy's): a big challenge's money by its record's
/// `+0x18` (`0x154010`): 4000 for 2, 6000 for 3, else 2000.
pub fn challenge_money(index: i16) -> i32 {
    match index {
        2 => 4000,
        3 => 6000,
        _ => 2000,
    }
}

/// What the missions' natives read of the scripts' rider, filled by the
/// owner each tick: `rider_predicate`'s 19 kinds (`0x122EE8`, the table at
/// `0x457A30`: 0 physics mode 2, 1 state 9, 2 in the air, 3 on the ground,
/// 4 mode 4, 5–7 the air state's grab held, tweaked or an Uber posed, 8
/// the run's score, 9 a nose press, 10 a tail press, 11 any boost, 12–14
/// never, 15–17 the trick object's `+0x138`, `+0x13C`, `+0x19C`, 18 a
/// punch hitting), its speed (native 59, cm a tick), and the instances its
/// last query hit (`Rider+0x5B8`, native 65; id words).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MissionRider {
    pub predicates: [i32; 19],
    pub speed: f32,
    pub touched: Vec<u32>,
    /// The rail's id while on one (the rail mode's object's `+0x24`: the
    /// spline's, index << 8 | location; native 63), −1 otherwise.
    pub rail: i32,
}

impl Default for MissionRider {
    fn default() -> Self {
        MissionRider { predicates: [0; 19], speed: 0.0, touched: Vec::new(), rail: -1 }
    }
}

/// An event with no payload's second word.
pub fn event(kind: u16) -> ScriptEvent {
    ScriptEvent { kind, flags: 0x70000, payload: 0, extra: 0 }
}

/// `wscript_post_trick` (`0x309640`): a trick's event with its descriptor.
pub fn trick_event(descriptor: [u32; 2]) -> ScriptEvent {
    ScriptEvent { kind: 3, flags: 0x70000, payload: descriptor[0], extra: descriptor[1] }
}

/// A transform for [`RiderEffect::Respawn`] (re-exported for owners).
pub type Matrix = Mat4;

#[cfg(test)]
mod tests {
    use super::*;

    fn challenge(id: u32) -> Challenge {
        Challenge { id, scripts: Vec::new(), slots: [None; 16], off: None, stages: Vec::new(), number: 2 }
    }

    /// `wscript_mission_abort`: the mission under way stopped (state 3),
    /// the others running put back idle with state 0.
    #[test]
    fn the_abort_stops_the_challenge_and_idles_the_rest() {
        let mut ms = Missions::new(Progress::default(), true);
        ms.add(8, challenge(1));
        ms.add(8, challenge(2));
        for k in 0..2 {
            ms.list[k].state = RUNNING;
            ms.move_running(k);
        }
        ms.choose(1, Some(2));
        ms.stop_all();
        assert_eq!((ms.under_way, ms.result, ms.result_id), (-1, 0, -1));
        assert_eq!((ms.list[0].state, ms.list[1].state), (IDLE, ENDED));
        assert!(!ms.any_running());
        // With none under way the result is left.
        ms.choose(6, None);
        ms.stop_all();
        assert_eq!(ms.result, 6);
    }

    /// `wscriptman_load`: the saved running list comes back with its
    /// states; a process running now but not then goes idle with state 0;
    /// one idle now keeps its state; the challenge under way isn't saved.
    #[test]
    fn a_load_rebuilds_the_running_list_and_keeps_the_idle() {
        let mut saved = Missions::new(Progress::default(), true);
        for id in 1..=3 {
            saved.add(8, challenge(id));
        }
        saved.list[0].state = RUNNING;
        saved.move_running(0);
        let mut now = saved.clone();
        now.list[0].state = ENDED;
        now.move_idle(0);
        now.list[1].state = RUNNING;
        now.move_running(1);
        now.list[2].state = ENDED;
        now.under_way = 3;
        now.load(&saved);
        assert_eq!(now.running(), vec![0]);
        assert_eq!((now.list[0].state, now.list[1].state, now.list[2].state), (RUNNING, IDLE, ENDED));
        assert_eq!(now.under_way, 3);
    }
}
