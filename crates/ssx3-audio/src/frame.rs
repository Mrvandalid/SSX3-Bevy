//! The game's audio frame (`audio_tick`, `0x285920`; `docs/code/sound.md`,
//! *The audio frame*): it runs once per drawn frame, from the GameModule's
//! draw, after the frame's logic ticks, with the ticks counted since the
//! last one (the GameModule's `+0xAC`: `gamemodule_tick` adds one at
//! `0x230D80`, the draw clears it after the audio frame) × 1/60 as its
//! time. A PAL console that keeps up draws 50 frames a second against the
//! logic's 60 ticks: one or two ticks a frame, 6 in 5 frames. The port
//! draws at the display's rate (`docs/deviations.md`, *Frame pacing*), so
//! the audio frame is counted off the game's ticks at the game's rate
//! instead: [`Pacing`].
//!
//! Two holds (read 2026-10-10): with the pause menu up
//! (`ov_pause_menu_up` `0x20CBE8`) the GameModule's tick skips the world
//! and the count (`0x230B44` → `0x230E1C`), so the draws go on with audio
//! frames of no time; while the race waits for the views to stream in,
//! the tick returns before the count (`0x230748`, `0x230838` →
//! `0x230E30`) and the draw stops at the stream pause object's answer
//! (`GenericStreamPause`'s `+0x14`, `0x2442C8`, returns whether the views
//! are in): no audio frame at all, and the held ticks never counted.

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
    /// A game tick: `counted` when the GameModule's tick reached its count
    /// (not with the pause menu up, nor while the race waits), `drawn`
    /// when the draw goes on to the audio frame (not while the race
    /// waits). The audio frame's time when one follows it; a frame not
    /// drawn keeps its ticks for the next.
    pub fn tick(&mut self, counted: bool, drawn: bool) -> Option<f32> {
        if counted {
            self.ticks += 1;
        }
        self.owed += FRAMES_HZ;
        if self.owed < TICKS_HZ {
            return None;
        }
        self.owed -= TICKS_HZ;
        if !drawn {
            return None;
        }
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
        let frames: Vec<Option<f32>> = (0..12).map(|_| p.tick(true, true)).collect();
        let t = tick_time();
        assert_eq!(frames[..6], [None, Some(2.0 * t), Some(t), Some(t), Some(t), Some(t)]);
        assert_eq!(frames[6..], frames[..6]);
    }

    /// The pause menu: frames go on with no time. The race's wait: no
    /// frames, and its ticks don't count toward the next.
    #[test]
    fn the_holds() {
        let mut p = Pacing::default();
        let t = tick_time();
        let paused: Vec<Option<f32>> = (0..6).map(|_| p.tick(false, true)).collect();
        assert_eq!(paused, [None, Some(0.0), Some(0.0), Some(0.0), Some(0.0), Some(0.0)]);
        let mut p = Pacing::default();
        assert_eq!(p.tick(true, true), None);
        assert!((0..6).all(|_| p.tick(false, false).is_none()));
        assert_eq!(p.tick(true, true), Some(2.0 * t));
    }
}
