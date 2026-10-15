//! A saved replay as the memory card holds it (`docs/code/replays.md`,
//! *Saved replays*): the replay save's steps (`0x270DD0`, from
//! `0x270F50` to `0x271430`), read back by `replay_load_saved`
//! (`0x271480`). The file is 0x80000 bytes (`mc_begin`): the replay's part,
//! padded to 0x7FFF8 less the back end's size (0xBB78, `0x14E048`), its
//! 8-byte trailer, then the back end's part (the race's set-up, which the
//! GameModule's load places the riders from).
//!
//! Every word is little-endian, as the PS2 writes them. A frame's data and
//! a channel's entries are packed with EA's Huffman codex
//! (`ssx3_formats::huff`, `huff_encode` with option 0), each after its
//! packed length. What the port puts in a frame and in the back end's part
//! is its own ([`ReplaySetup`], `docs/deviations.md`, *Replays*).

use ssx3_formats::huff;

/// The replay files a card holds (the manager's `+0xEC` for kind 0).
pub const REPLAY_FILES: usize = 4;
/// A replay file's size (`mc_begin`: 0x80000).
pub const FILE_SIZE: usize = 0x80000;
/// The back end's part (`0x14E048`: 0xBB78).
pub const BACK_END_SIZE: usize = 0xBB78;
/// Where the replay's part ends, its trailer before it (`0x271348`).
const REPLAY_END: usize = 0x7FFF8 - BACK_END_SIZE;

const HEADER: u32 = 0xABCD_0002;
const FRAME: u32 = 0x1111_1113;
const FRAME_END: u32 = 0x1111_1111;
const CHANNEL: u32 = 0x1111_1112;

/// The data of a frame the port doesn't save (a later frame: its state is
/// played again from the first). Never empty: the codex packs an empty
/// block into a table its decoder can't read (one code of one bit).
pub const NO_FRAME: &[u8] = b"SSX3RFR-";

/// A frame as saved (`0x2710A8`): its stream's `+0x10`, its tick (`+0x30`)
/// and `+0x34`, and its data.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SavedFrame {
    pub size: u32,
    pub tick: u32,
    pub data: Vec<u8>,
}

/// A replay file's contents.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReplayFile {
    /// The header (`0x270F50`, 0x28 bytes from `0xABCD0002`): `+0x18`,
    /// `+0x610`, `+0x3C8`, `+0x3CC`, the race's human players (the
    /// object at gp−0x848's `+0x84`, `+0x0C`, `+0x7C`, which the load
    /// checks against its own) and two words of that object's `+0x20`.
    pub key_every: u32,
    pub held: bool,
    pub rec_tick: u32,
    pub last: u32,
    pub players: u32,
    pub race_words: [u32; 2],
    /// The frames, oldest first.
    pub frames: Vec<SavedFrame>,
    /// Each player's channel (`0x271238`): its entry count (`+0x00`) and
    /// its entries' bytes; none for a player without one.
    pub channels: Vec<Option<(u32, Vec<u8>)>>,
    /// The back end's part.
    pub back_end: Vec<u8>,
}

/// The save's writer (`0x270D80`): every block counted (`+0x680`) and its
/// bytes summed as signed chars (`+0x684`), the trailer's two words.
#[derive(Default)]
struct Writer {
    out: Vec<u8>,
    count: u32,
    sum: u32,
}

impl Writer {
    fn block(&mut self, b: &[u8]) {
        self.count = self.count.wrapping_add(b.len() as u32);
        for &x in b {
            self.sum = self.sum.wrapping_add(x as i8 as i32 as u32);
        }
        self.out.extend_from_slice(b);
    }

    /// A packed block (`huff_encode` into the buffer after its length).
    fn packed(&mut self, data: &[u8]) {
        let p = huff::encode(data);
        let mut b = (p.len() as u32).to_le_bytes().to_vec();
        b.extend_from_slice(&p);
        self.block(&b);
    }
}

fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn word(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl ReplayFile {
    /// The file's bytes (the save's steps 0–9); none when the replay's
    /// part outgrows its room (the game's frames are 0x14000 bytes at most,
    /// ten of them).
    pub fn to_card(&self) -> Option<Vec<u8>> {
        let mut w = Writer::default();
        // Step 0, 1: the header.
        let [a, b] = self.race_words;
        w.block(&words(&[HEADER, self.frames.len() as u32, self.key_every, u32::from(self.held), self.rec_tick, self.last, self.players, 0, a, b]));
        // Step 3: each frame's 0x28 bytes, then its data packed.
        for f in &self.frames {
            w.block(&words(&[FRAME, f.size, f.tick, 0, 0, 0, 0, 0, 0, FRAME_END]));
            w.packed(&f.data);
        }
        // Step 5: each channel's eight bytes, then its entries packed.
        for (n, data) in self.channels.iter().take(self.players as usize).flatten() {
            w.block(&words(&[CHANNEL, *n]));
            w.packed(data);
        }
        // Steps 6, 7: zeros to the replay part's end; 9: the trailer.
        if w.out.len() > REPLAY_END {
            return None;
        }
        let pad = vec![0u8; REPLAY_END - w.out.len()];
        w.block(&pad);
        let trailer = words(&[w.count, w.sum]);
        w.block(&trailer);
        // The back end's part: the port's set-up, its length first.
        if self.back_end.len() + 4 > BACK_END_SIZE {
            return None;
        }
        let mut out = w.out;
        out.extend_from_slice(&(self.back_end.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.back_end);
        out.resize(FILE_SIZE, 0);
        Some(out)
    }

    /// A file read back (`replay_load_saved`'s reading: `0x26D3A0` per
    /// frame, `0x26D280` per channel); none when its header, its trailer or
    /// a packed block doesn't hold.
    pub fn from_card(d: &[u8]) -> Option<ReplayFile> {
        if d.len() < FILE_SIZE || word(d, 0)? != HEADER {
            return None;
        }
        // The trailer: the bytes before it and their sum.
        let count = word(d, REPLAY_END)?;
        let sum = d[..REPLAY_END].iter().fold(0u32, |s, &x| s.wrapping_add(x as i8 as i32 as u32));
        if count as usize != REPLAY_END || word(d, REPLAY_END + 4)? != sum {
            return None;
        }
        let h = |i: usize| word(d, i * 4);
        let mut r = ReplayFile { key_every: h(2)?, held: h(3)? != 0, rec_tick: h(4)?, last: h(5)?, players: h(6)?, race_words: [h(8)?, h(9)?], ..Default::default() };
        let mut at = 0x28;
        let packed = |at: &mut usize| -> Option<Vec<u8>> {
            let n = word(d, *at)? as usize;
            let p = d.get(*at + 4..*at + 4 + n)?;
            *at += 4 + n;
            huff::decode(p).ok()
        };
        for _ in 0..h(1)? {
            if word(d, at)? != FRAME {
                return None;
            }
            let (size, tick) = (word(d, at + 4)?, word(d, at + 8)?);
            at += 0x28;
            r.frames.push(SavedFrame { size, tick, data: packed(&mut at)? });
        }
        for _ in 0..r.players.min(2) {
            if word(d, at)? != CHANNEL {
                r.channels.push(None);
                continue;
            }
            let n = word(d, at + 4)?;
            at += 8;
            r.channels.push(Some((n, packed(&mut at)?)));
        }
        let back = &d[REPLAY_END + 8..];
        let n = word(back, 0)? as usize;
        r.back_end = back.get(4..4 + n)?.to_vec();
        Some(r)
    }
}

/// The port's back end part: what the race was built from (the GameModule's
/// load places the riders from the back end's set-up, NewRace and
/// NewPlayer): the location raced, the player's rider, the front end's
/// set-up, and what of the race at the recording's start a career or the
/// set-up doesn't give again (the random numbers, the rivalries, each
/// rider's stats), which the port's frame can't hold
/// (`docs/deviations.md`, *Replays*).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReplaySetup {
    pub location: Option<u8>,
    pub rider: Option<String>,
    pub frontend: Option<ssx3_hud::frontend::Setup>,
    /// Each rider's character (the race's order), a check on the set-up.
    pub characters: Vec<u8>,
    /// The game's `rand` as the front end left it for the race's load
    /// (none: the boot state), which seats the riders.
    pub rand: Option<[u32; 6]>,
}

impl ReplaySetup {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = b"SSX3RSET".to_vec();
        out.push(self.location.map_or(0xFF, |l| l));
        let rider = self.rider.clone().unwrap_or_default();
        out.push(rider.len().min(255) as u8);
        out.extend_from_slice(&rider.as_bytes()[..rider.len().min(255)]);
        match &self.frontend {
            None => out.push(0),
            Some(s) => {
                out.push(1);
                out.extend_from_slice(&[s.mode, s.characters[0], s.characters[1], s.pads[0], s.pads[1], s.overrides[0], s.overrides[1], u8::from(s.online), u8::from(s.circuit), s.event_type, s.event, s.kind]);
                let r = &s.rules;
                for v in [r.flags, r.race, r.head_start as u32, r.second, r.hole[0] as u32, r.hole[1] as u32, r.ahead[0] as u32, r.ahead[1] as u32] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        out.push(self.characters.len() as u8);
        out.extend_from_slice(&self.characters);
        out.push(u8::from(self.rand.is_some()));
        for x in self.rand.unwrap_or_default() {
            out.extend_from_slice(&x.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(d: &[u8]) -> Option<ReplaySetup> {
        let mut b = d.strip_prefix(b"SSX3RSET".as_slice())?;
        let mut byte = || -> Option<u8> {
            let (x, t) = b.split_first()?;
            b = t;
            Some(*x)
        };
        let location = Some(byte()?).filter(|&l| l != 0xFF);
        let n = byte()? as usize;
        let mut name = Vec::with_capacity(n);
        for _ in 0..n {
            name.push(byte()?);
        }
        let rider = Some(String::from_utf8(name).ok()?).filter(|s| !s.is_empty());
        let frontend = if byte()? == 1 {
            let mut f = [0u8; 12];
            for x in &mut f {
                *x = byte()?;
            }
            let mut w = [0u32; 8];
            for x in &mut w {
                *x = u32::from_le_bytes([byte()?, byte()?, byte()?, byte()?]);
            }
            let rules = ssx3_hud::frontend::Rules { flags: w[0], race: w[1], head_start: w[2] as i32, second: w[3], hole: [w[4] as i32, w[5] as i32], ahead: [w[6] as i32, w[7] as i32] };
            Some(ssx3_hud::frontend::Setup { mode: f[0], characters: [f[1], f[2]], pads: [f[3], f[4]], overrides: [f[5], f[6]], online: f[7] != 0, circuit: f[8] != 0, event_type: f[9], rules, event: f[10], kind: f[11] })
        } else {
            None
        };
        let n = byte()? as usize;
        let mut characters = Vec::with_capacity(n);
        for _ in 0..n {
            characters.push(byte()?);
        }
        let has = byte()? != 0;
        let mut x = [0u32; 6];
        for w in &mut x {
            *w = u32::from_le_bytes([byte()?, byte()?, byte()?, byte()?]);
        }
        Some(ReplaySetup { location, rider, frontend, characters, rand: has.then_some(x) })
    }
}

/// The port's frame data for the recording's first frame: what a race built
/// again from its set-up may not have as the recording had it, laid over
/// the rebuilt race (the game's frame is `snapshot_save`'s whole state).
#[derive(Debug, Clone, PartialEq)]
pub struct StartFrame {
    /// The game's `rand` (`rand_save`'s 24 bytes).
    pub rand: [u32; 6],
    /// The rivalries' three banks.
    pub relations: ssx3_rider::rivals::Relations,
    /// Each rider's stats (`Rider+0xBDF`) and their level (`+0xB34`).
    pub stats: Vec<([u8; 7], i32)>,
    /// Each rider's place on the grid, a check that the rebuilt race is
    /// the recording's.
    pub positions: Vec<[f32; 3]>,
}

impl StartFrame {
    pub fn of(race: &ssx3_race::race::Race) -> StartFrame {
        StartFrame {
            rand: race.rand.x,
            relations: race.relations.clone(),
            stats: race.racers.iter().map(|r| (r.board.stats.points, r.board.stats.level)).collect(),
            positions: race.racers.iter().map(|r| r.board.pos.to_array()).collect(),
        }
    }

    /// Laid over a race built again; false when its riders don't stand
    /// where the recording's stood.
    pub fn apply(&self, race: &mut ssx3_race::race::Race) -> bool {
        race.rand.x = self.rand;
        race.relations = self.relations.clone();
        for (r, (points, level)) in race.racers.iter_mut().zip(&self.stats) {
            r.board.stats.points = *points;
            r.board.stats.level = *level;
        }
        race.racers.len() == self.positions.len() && race.racers.iter().zip(&self.positions).all(|(r, p)| r.board.pos.to_array() == *p)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = b"SSX3RFR0".to_vec();
        for x in self.rand {
            out.extend_from_slice(&x.to_le_bytes());
        }
        for bank in &self.relations.banks {
            for row in bank {
                for r in row {
                    out.extend_from_slice(&[r.relation as u8, r.level as u8, r.points as u8]);
                }
            }
        }
        out.push(self.stats.len() as u8);
        for (p, l) in &self.stats {
            out.extend_from_slice(p);
            out.extend_from_slice(&l.to_le_bytes());
        }
        out.push(self.positions.len() as u8);
        for p in &self.positions {
            for v in p {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out
    }

    pub fn from_bytes(d: &[u8]) -> Option<StartFrame> {
        let mut b = d.strip_prefix(b"SSX3RFR0".as_slice())?;
        let mut take = |n: usize| -> Option<&[u8]> {
            let (h, t) = (b.get(..n)?, b.get(n..)?);
            b = t;
            Some(h)
        };
        let mut rand = [0u32; 6];
        for x in &mut rand {
            *x = u32::from_le_bytes(take(4)?.try_into().ok()?);
        }
        let mut relations = ssx3_rider::rivals::Relations::default();
        for bank in &mut relations.banks {
            for row in bank {
                for r in row {
                    let t = take(3)?;
                    *r = ssx3_rider::rivals::Rivalry { relation: t[0] as i8, level: t[1] as i8, points: t[2] as i8 };
                }
            }
        }
        let n = take(1)?[0] as usize;
        let mut stats = Vec::with_capacity(n);
        for _ in 0..n {
            let p: [u8; 7] = take(7)?.try_into().ok()?;
            let l = i32::from_le_bytes(take(4)?.try_into().ok()?);
            stats.push((p, l));
        }
        let n = take(1)?[0] as usize;
        let mut positions = Vec::with_capacity(n);
        for _ in 0..n {
            let mut p = [0f32; 3];
            for v in &mut p {
                *v = f32::from_le_bytes(take(4)?.try_into().ok()?);
            }
            positions.push(p);
        }
        Some(StartFrame { rand, relations, stats, positions })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use ssx3_rider::board::{Input, Tuning};
    use ssx3_rider::collide::{Builder, CollisionWorld};
    use ssx3_race::game_replay::{Buttons, Host, Replay, Saved, runs_from_bytes, runs_to_bytes};
    use ssx3_race::line::{Course, Line};
    use ssx3_race::race::Race;
    use ssx3_rider::trick::TrickInput;

    type Word = ssx3_rider::pad_word::Words;

    struct Game<'a> {
        race: Race,
        world: &'a CollisionWorld,
    }

    impl Host<Race> for Game<'_> {
        fn save(&mut self) -> Race {
            self.race.clone()
        }
        fn restore(&mut self, s: &Race) {
            self.race = s.clone();
        }
    }

    fn input(t: u32) -> (Input, TrickInput, bool) {
        let steer = [0.0, 1.0, -1.0, 0.5][(t / 45 % 4) as usize];
        let i = Input { steer, tuck: if t % 300 < 150 { 1.0 } else { 0.0 }, jump: t % 200 > 180, charge_turn: (t % 97 < 10).then_some(-0.25), ..Default::default() };
        let k = TrickInput { spin: if t % 400 > 390 { 1.0 } else { 0.0 }, grabs: (t / 50 % 3) as u8, attack: t.is_multiple_of(7).then_some([true, false]), ..Default::default() };
        (i, k, false)
    }

    /// A slope 10° down and its line: the same race each time it's built.
    fn course() -> (CollisionWorld, Course) {
        let (s, c) = 10f32.to_radians().sin_cos();
        let h = 200_000.0;
        let p = |x: f32, y: f32| Vec3::new(x * c, y, -x * s);
        let mut b = Builder::default();
        b.add_mesh(&[p(-h, -h), p(h, -h), p(h, h), p(-h, h)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        let w = b.build(4000.0);
        let line = Line::new((0..=200).map(|i| p(i as f32 * 500.0, 0.0)).collect());
        let finish = line.length() - 1000.0;
        (w, Course::from_line(line, finish))
    }

    /// A race recorded, saved to a card's replay file and loaded again (the
    /// race built anew from its set-up, the start frame laid over it)
    /// plays back at the recording's positions every tick.
    #[test]
    fn a_saved_replay_plays_back_the_same() {
        let (w, c) = course();
        let mut g = Game { race: Race::new(&w, c.clone(), Tuning::default(), 4, true, 3.0), world: &w };
        // A rivalry and stats a career gave, and the random numbers drawn
        // before the start.
        g.race.relations.banks[0][1][2].points = 7;
        g.race.racers[0].board.stats.points = [9; 7];
        g.race.rand.draw();
        let mut r = Replay::<Race, Word>::new();
        r.restart();
        let mut recorded = Vec::new();
        for t in 0..900u32 {
            r.tick(&mut g, Buttons::default());
            let (i, k, reset) = input(t);
            g.race.step_words(g.world, &mut |_, state| {
                let word = ssx3_rider::pad_word::pack(state, &i, &k, reset);
                r.pad(0, &word).unwrap_or(word)
            });
            recorded.push(g.race.racers.iter().map(|x| x.board.pos).collect::<Vec<_>>());
        }
        r.finish();
        r.tick(&mut g, Buttons::default());
        assert_eq!(r.state, 13);
        // Saved: the frames' ticks and the start frame's data, the channel.
        let s = r.saved(1);
        let start = StartFrame::of(&r.frames()[0].state);
        let file = ReplayFile {
            key_every: s.key_every,
            held: s.held,
            rec_tick: s.rec_tick,
            last: s.last,
            players: 1,
            race_words: [0; 2],
            frames: s.frames.iter().enumerate().map(|(k, &tick)| SavedFrame { size: 0, tick, data: if k == 0 { start.to_bytes() } else { NO_FRAME.to_vec() } }).collect(),
            channels: s.channels.iter().map(|c| c.as_ref().map(|runs| (runs.len() as u32, runs_to_bytes(runs)))).collect(),
            back_end: ReplaySetup { location: Some(8), rider: Some("zoe".into()), frontend: Some(ssx3_hud::frontend::Setup::default()), characters: vec![4, 1], rand: None }.to_bytes(),
        };
        let bytes = file.to_card().unwrap();
        assert_eq!(bytes.len(), FILE_SIZE);
        // On a card and back.
        let mut card = crate::Card::default();
        card.replays[2] = Some(bytes);
        let card = crate::Card::from_bytes(&card.to_bytes()).unwrap();
        let back = ReplayFile::from_card(card.replays[2].as_ref().unwrap()).unwrap();
        assert_eq!(back, file);
        assert_eq!(ReplaySetup::from_bytes(&back.back_end).unwrap().rider.as_deref(), Some("zoe"));
        // Loaded: the race built again (a new career's), the start frame
        // over it, the replay started paused, then played.
        let mut fresh = Race::new(&w, c, Tuning::default(), 4, true, 3.0);
        // The race run again to the recording's start (its first tick
        // before the countdown's second), the pad untouched.
        fresh.step(&w, &Input::default(), &TrickInput::default());
        let start = StartFrame::from_bytes(&back.frames[0].data).unwrap();
        assert!(start.apply(&mut fresh));
        let saved = Saved::<Word> {
            key_every: back.key_every,
            held: back.held,
            rec_tick: back.rec_tick,
            last: back.last,
            frames: vec![back.frames[0].tick],
            channels: back.channels.iter().map(|c| c.as_ref().and_then(|(_, b)| runs_from_bytes(b))).collect(),
        };
        let mut g = Game { race: fresh.clone(), world: &w };
        let mut r = Replay::<Race, Word>::new();
        r.load_saved(saved, vec![fresh]);
        r.tick(&mut g, Buttons::default());
        assert_eq!((r.state, r.saved), (3, true));
        r.buttons(&mut g, Buttons { play: true, ..Buttons::default() });
        r.tick(&mut g, Buttons::default());
        assert_eq!(r.state, 1);
        for (t, want) in recorded.iter().enumerate().skip(1).take(r.last as usize - 1) {
            r.tick(&mut g, Buttons::default());
            g.race.step_words(g.world, &mut |_, _| r.pad(0, &Word::default()).unwrap());
            let got: Vec<Vec3> = g.race.racers.iter().map(|x| x.board.pos).collect();
            assert_eq!(&got, want, "tick {t}");
        }
    }

    #[test]
    fn a_setup_round_trips() {
        let mut fe = ssx3_hud::frontend::Setup { mode: 1, event: 7, kind: 2, ..Default::default() };
        fe.rules.head_start = -3;
        fe.rules.hole = [5, -6];
        let s = ReplaySetup { location: None, rider: Some("mac_x".into()), frontend: Some(fe), characters: vec![1, 2, 3], rand: Some([1, 2, 3, 4, 5, 6]) };
        assert_eq!(ReplaySetup::from_bytes(&s.to_bytes()), Some(s));
    }
}
