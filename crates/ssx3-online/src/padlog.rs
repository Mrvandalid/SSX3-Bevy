//! A race's pads, tick by tick (`docs/online.md`, *Taking a rider
//! back*): every slot's [`NetPad`] as the race stepped it and whether its
//! player was gone then (its rider the AI's). The race steps from its
//! set-up and these alone, so a machine that has them steps the same race:
//! a player back mid-race is sent them (compressed, [`PadLog::encode`])
//! and steps the race from its first tick to the newest confirmed one.

use crate::netpad::NetPad;
use crate::wire::{Reader, WireError, Writer};

/// One slot's pad at a tick, and whether its player was gone.
pub type SlotPad = (NetPad, bool);

/// The most ticks one [`PadLog::encode`] takes: a message stays well
/// under what a data channel carries whole, whatever the pads.
pub const CHUNK: usize = 120;

/// A race's pads ([module docs](self)), from tick 0.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PadLog {
    pub slots: usize,
    ticks: Vec<Vec<SlotPad>>,
}

impl PadLog {
    pub fn new(slots: usize) -> PadLog {
        PadLog { slots, ticks: Vec::new() }
    }

    /// The ticks known: 0 to `len() - 1`.
    pub fn len(&self) -> usize {
        self.ticks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ticks.is_empty()
    }

    pub fn get(&self, tick: usize) -> Option<&[SlotPad]> {
        self.ticks.get(tick).map(Vec::as_slice)
    }

    /// The ticks before `tick` taken as known, with no pads: a race whose
    /// state came whole at that tick (`crate::statewire`) never steps them.
    pub fn start_at(&mut self, tick: usize) {
        if self.ticks.len() < tick {
            self.ticks.resize(tick, vec![(NetPad::default(), false); self.slots]);
        }
    }

    /// Tick `tick`'s pads as stepped (a tick stepped again replaces them).
    /// A tick past the end leaves the ticks between as no pads.
    pub fn set(&mut self, tick: usize, pads: &[SlotPad]) {
        if self.ticks.len() <= tick {
            self.ticks.resize(tick + 1, vec![(NetPad::default(), false); self.slots]);
        }
        let row = &mut self.ticks[tick];
        row.clear();
        row.extend(pads.iter().copied().take(self.slots));
        row.resize(self.slots, (NetPad::default(), false));
    }

    /// Ticks `from` to `to` (exclusive, at most [`CHUNK`]), deflated: each
    /// slot's flags (gone; a pad unlike the tick before's) and the pads
    /// that changed.
    pub fn encode(&self, from: usize, to: usize) -> Vec<u8> {
        let to = to.min(self.ticks.len()).min(from + CHUNK);
        let mut w = Writer::default();
        w.u8(self.slots as u8);
        w.u32(to.saturating_sub(from) as u32);
        let mut prev = vec![NetPad::default(); self.slots];
        for row in self.ticks.get(from..to).unwrap_or_default() {
            for (k, &(pad, gone)) in row.iter().enumerate() {
                let changed = pad != prev[k];
                w.u8(u8::from(gone) | u8::from(changed) << 1);
                if changed {
                    for a in pad.analog {
                        w.u32(a);
                    }
                    w.u32(pad.bits);
                    w.u8(pad.grabs);
                    w.u8(pad.air_press as u8);
                    prev[k] = pad;
                }
            }
        }
        miniz_oxide::deflate::compress_to_vec(&w.0, 6)
    }

    /// What [`PadLog::encode`] made, put in from tick `from` on (the ticks
    /// before must be here already); the ticks put in.
    pub fn decode_into(&mut self, from: usize, data: &[u8]) -> Result<usize, WireError> {
        if from > self.ticks.len() {
            return Err(WireError::Bad("a gap in the pads"));
        }
        let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(data, 1 << 20).map_err(|_| WireError::Bad("the pads don't inflate"))?;
        let mut r = Reader::new(&bytes);
        let slots = usize::from(r.u8()?);
        if slots != self.slots {
            return Err(WireError::Bad("the pads' slots"));
        }
        let n = r.u32()? as usize;
        if n > CHUNK {
            return Err(WireError::Bad("the pads' count"));
        }
        let mut prev = vec![NetPad::default(); slots];
        let mut rows = Vec::with_capacity(n);
        for _ in 0..n {
            let mut row = Vec::with_capacity(slots);
            for p in prev.iter_mut() {
                let flags = r.u8()?;
                if flags & 2 != 0 {
                    let mut analog = [0; 10];
                    for a in &mut analog {
                        *a = r.u32()?;
                    }
                    *p = NetPad { analog, bits: r.u32()?, grabs: r.u8()?, air_press: r.u8()? as i8 };
                }
                row.push((*p, flags & 1 != 0));
            }
            rows.push(row);
        }
        if r.rest() != 0 {
            return Err(WireError::Bad("the pads' length"));
        }
        for (i, row) in rows.into_iter().enumerate() {
            self.set(from + i, &row);
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(seed: u32) -> NetPad {
        NetPad { analog: [seed; 10], bits: seed | crate::netpad::bits::PRESENT, grabs: seed as u8, air_press: -(seed as i8 % 3) }
    }

    #[test]
    fn a_race_of_pads_goes_over_in_chunks_and_comes_back_the_same() {
        let mut log = PadLog::new(3);
        for t in 0..1000usize {
            // Pads that change now and then, a slot gone from tick 600.
            let row = [(pad(t as u32 / 7), false), (pad(t as u32 / 50), false), (if t >= 600 { NetPad::default() } else { pad(t as u32 / 3) }, t >= 600)];
            log.set(t, &row);
        }
        let mut copy = PadLog::new(3);
        let mut bytes = 0;
        let mut at = 0;
        while at < log.len() {
            let data = log.encode(at, log.len());
            bytes += data.len();
            at += copy.decode_into(at, &data).unwrap();
        }
        assert_eq!(copy, log);
        // Far smaller than the pads themselves (1000 × 3 × 46 bytes).
        assert!(bytes < 20_000, "{bytes} bytes");
        // Out of order or another race's: refused.
        assert!(PadLog::new(3).decode_into(5, &log.encode(5, 10)).is_err());
        assert!(PadLog::new(2).decode_into(0, &log.encode(0, 10)).is_err());
    }

    #[test]
    fn a_tick_stepped_again_replaces_its_pads() {
        let mut log = PadLog::new(2);
        log.set(3, &[(pad(1), false), (pad(2), false)]);
        assert_eq!(log.len(), 4);
        assert_eq!(log.get(0), Some(&[(NetPad::default(), false); 2][..]));
        log.set(3, &[(pad(5), false), (NetPad::default(), true)]);
        assert_eq!(log.get(3), Some(&[(pad(5), false), (NetPad::default(), true)][..]));
    }
}
