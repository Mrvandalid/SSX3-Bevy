//! The front end's async texture loader (`docs/code/frontend.md`, *The
//! async loader*): five slots, each a `.ssh` file read from a bigfile and
//! uploaded as one texture, ticked by the FEModule after the UI
//! (`fe_async_tick`, `0x1A3A28`). The map's picture comes this way
//! (`data/ui/mapgfx.big`, [`crate::eventselect`]).
//!
//! The port keeps the slots' states and frames as the game's; the reading
//! and the upload are the caller's: [`AsyncTextures::take_loads`] names
//! the files to upload under the ids given, [`AsyncTextures::take_frees`]
//! the ids given back.

/// The slots (`0x1A3A28`'s loop, `0x1A3C28`'s).
pub const SLOTS: usize = 5;

/// Frames a texture given back stays uploaded (`0x1A38F8`: the frame
/// counter + 0xE), as the GS may still draw it.
const KEEP: u32 = 14;

/// A slot (0x11C bytes).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Slot {
    /// `+0x00`: the file (`|<name>.ssh`: in the bigfile open).
    name: String,
    /// `+0x100`: a buffer held (the file read).
    buffer: bool,
    /// `+0x108`: read asynchronously.
    asynchronous: bool,
    /// `+0x110`: the uploaded texture (−1 none).
    texture: Option<u16>,
    /// `+0x114`: 0 idle, 1 asked for, 2 reading, 3 loaded.
    state: u8,
    /// `+0x118`: the frame after which to act.
    frame: u32,
    /// The read started this frame (an asynchronous read is done the next).
    started: u32,
}

/// The loader (the FEModule's `+0x11C`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AsyncTextures {
    slots: [Slot; SLOTS],
    /// The graphics manager's frame counter (`+0x394`), one a tick here.
    frame: u32,
    next_id: u16,
    loads: Vec<(u16, String)>,
    frees: Vec<u16>,
}

impl AsyncTextures {
    /// `0x1A39F8`: a slot's state.
    pub fn state(&self, slot: usize) -> u8 {
        self.slots.get(slot).map_or(0, |s| s.state)
    }

    /// The slot's uploaded texture (`+0x110`).
    pub fn texture(&self, slot: usize) -> Option<u16> {
        self.slots.get(slot).and_then(|s| s.texture)
    }

    /// `0x1A3C28`: the first idle slot, none when all five are busy.
    pub fn free_slot(&self) -> Option<usize> {
        self.slots.iter().position(|s| s.state == 0)
    }

    /// `0x1A3720` and `0x1A37A0`: the file `<name>.ssh` (`%s%s`) asked of
    /// a slot (`+0x108` whether asynchronously), state 1. A name starting
    /// `|` is in the bigfile open (the map's: `data/ui/mapgfx.big`,
    /// `0x1A35C8`).
    pub fn request(&mut self, slot: usize, name: &str, asynchronous: bool) {
        if let Some(s) = self.slots.get_mut(slot) {
            s.name = format!("{name}.ssh");
            s.asynchronous = asynchronous;
            s.state = 1;
        }
    }

    /// `0x1A38F8`: a slot given back. Asked for: idle. Reading: the read
    /// cancelled (`0x3DF528`) and the buffer freed, idle. Loaded: idle, its
    /// texture kept 14 frames more (the tick frees it after).
    pub fn release(&mut self, slot: usize) {
        let frame = self.frame;
        let Some(s) = self.slots.get_mut(slot) else { return };
        match s.state {
            1 => s.state = 0,
            2 => {
                s.buffer = false;
                s.state = 0;
            }
            3 => {
                s.frame = frame + KEEP;
                s.state = 0;
            }
            _ => {}
        }
    }

    /// `0x1A36D0`: every slot given back.
    pub fn release_all(&mut self) {
        for k in 0..SLOTS {
            self.release(k);
        }
    }

    /// `fe_async_tick` (`0x1A3A28`), once a tick after the UI's. For each
    /// slot past its frame: an idle or asked-for one still holding a buffer
    /// gives its texture back (the graphics manager's `+0x194`), frees the
    /// buffer and clears its frame; an asked-for one starts its read
    /// (`fe_async_start_load`, `0x1A3D10`: state 2); a reading one whose
    /// read is done (`0x3DF4D0`) is loaded (state 3) and uploaded (`+0x174`).
    pub fn tick(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        for s in &mut self.slots {
            if matches!(s.state, 0 | 1) && s.frame < frame && s.buffer {
                if let Some(t) = s.texture.take() {
                    self.frees.push(t);
                }
                s.buffer = false;
                s.frame = 0;
            }
            if s.state == 1 && s.frame < frame {
                s.buffer = true;
                s.state = 2;
                s.started = frame;
            }
            // A read at once (`0x3E1708`) is done as it starts; an
            // asynchronous one (`0x3DF298`) is taken to be done the next
            // frame (the disc's time isn't modelled).
            if s.state == 2 && (!s.asynchronous || s.started < frame) {
                s.state = 3;
                let id = self.next_id;
                self.next_id = self.next_id.wrapping_add(1);
                s.texture = Some(id);
                self.loads.push((id, s.name.clone()));
            }
        }
    }

    /// The files to upload since last taken, each under its id.
    pub fn take_loads(&mut self) -> Vec<(u16, String)> {
        std::mem::take(&mut self.loads)
    }

    /// The textures given back since last taken.
    pub fn take_frees(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.frees)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asked, read the next tick, loaded the one after; given back, freed
    /// 15 frames on, when the slot's next file starts.
    #[test]
    fn slot_cycle() {
        let mut a = AsyncTextures::default();
        let k = a.free_slot().unwrap();
        a.request(k, "|map_mtn", true);
        a.tick();
        assert_eq!(a.state(k), 2);
        a.tick();
        assert_eq!(a.state(k), 3);
        assert_eq!(a.take_loads(), [(0, "|map_mtn.ssh".to_string())]);
        a.release(k);
        a.request(k, "|map_peakA", true);
        for _ in 0..KEEP {
            a.tick();
            assert_eq!(a.state(k), 1);
        }
        a.tick();
        assert_eq!(a.take_frees(), [0]);
        assert_eq!(a.state(k), 2);
    }
}
