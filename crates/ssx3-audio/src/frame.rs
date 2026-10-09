//! The game's audio frame (`audio_tick`, `0x285920`; `docs/code/sound.md`,
//! *The audio frame*): it runs once per drawn frame, from the GameModule's
//! draw, after the frame's logic ticks, with the ticks run since the last
//! one (the GameModule's `+0xAC`: `gamemodule_tick` adds one, the draw
//! clears it after the audio frame) × 1/60 as its time. A PAL console that
//! keeps up draws 50 frames a second against the logic's 60 ticks: one or
//! two ticks a frame, 6 in 5 frames. The port draws at the display's rate
//! (`docs/deviations.md`, *Frame pacing*), so the audio frame is counted
//! off the race's ticks at the game's rate instead: [`Pacing`].

/// Drawn frames a second on a PAL console that keeps up.
pub const FRAMES_HZ: u32 = 50;

/// Logic ticks a second.
pub const TICKS_HZ: u32 = 60;

/// The audio frame's time per tick run (`gp−0x51E0`, 1/60).
pub fn tick_time() -> f32 {
    f32::from_bits(0x3C88_8889)
}

/// The audio frames as a 50 Hz display would draw them against the 60 Hz
/// ticks: a frame after each tick that brings the count of frames due
/// past a whole one (5 of every 6 ticks; the sixth tick's frame waits for
/// the next, which then counts two ticks).
#[derive(Debug, Clone, Copy, Default)]
pub struct Pacing {
    owed: u32,
    ticks: u32,
}

impl Pacing {
    /// A race tick run: the audio frame's time when one follows it.
    pub fn tick(&mut self) -> Option<f32> {
        self.ticks += 1;
        self.owed += FRAMES_HZ;
        if self.owed < TICKS_HZ {
            return None;
        }
        self.owed -= TICKS_HZ;
        let dt = self.ticks as f32 * tick_time();
        self.ticks = 0;
        Some(dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Six ticks make five frames, one of them two ticks long.
    #[test]
    fn five_frames_in_six_ticks() {
        let mut p = Pacing::default();
        let frames: Vec<Option<f32>> = (0..12).map(|_| p.tick()).collect();
        let t = tick_time();
        assert_eq!(frames[..6], [None, Some(2.0 * t), Some(t), Some(t), Some(t), Some(t)]);
        assert_eq!(frames[6..], frames[..6]);
    }
}
