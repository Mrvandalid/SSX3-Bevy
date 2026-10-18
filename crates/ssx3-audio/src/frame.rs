//! The game's audio frame (`audio_tick`, `0x285920`; `docs/code/sound.md`,
//! *The audio frame*): it runs once per drawn frame, from the GameModule's
//! draw, after the frame's logic ticks, with the ticks counted since the
//! last one (the GameModule's `+0xAC`: `gamemodule_tick` adds one at
//! `0x230D80`, the draw clears it after the audio frame) × 1/60 as its
//! time. The port draws at the display's rate (a display setting,
//! `docs/settings.md`), so the audio frame is counted off the game's ticks as
//! the game's main loop would draw them: [`Pacing`].
//!
//! The main loop (`main_loop` `0x316C28`, read again 2026-10-11): each
//! pass runs the ticks the 60 Hz timer has queued (past 12 in a pass the
//! rest are dropped), then draws by the policy (`+0x34`): 0 once a tick
//! or more has run since the last draw, 1 once two or more have; then it
//! waits for the display's frame (`exec_wait_frame` `0x31A520`). The
//! count since the last draw carries over a pass that doesn't draw, and
//! the GameModule's draw (`0x22AFF8`) returns 1 on every path, so a draw
//! asked for always clears it, whether or not it reaches the audio frame.
//! A PAL console that keeps up passes 50 times a second against the 60
//! ticks: one or two ticks a pass, 6 in 5. Policy 1 (two players, or the
//! measured load over `0x49D8B4`) draws 3 frames in 5 passes, two ticks
//! each. A pass that overruns the display's frame waits for the next, so
//! its next pass runs more ticks and the frames come fewer and longer;
//! when that happens depends on the PS2's own load, which the port can't
//! know: the port's passes are a console's that keeps up.
//!
//! The holds (read 2026-10-10): with the pause menu up
//! (`ov_pause_menu_up` `0x20CBE8`) the GameModule's tick skips the world
//! and the count (`0x230B44` → `0x230E1C`), so the draws go on with audio
//! frames of no time; while the race waits for the views to stream in,
//! the tick returns before the count (`0x230748`, `0x230838` →
//! `0x230E30`) and the draw stops at the stream pause object's answer
//! (`GenericStreamPause`'s `+0x14`, `0x2442C8`, returns whether the views
//! are in): no audio frame at all, and the held ticks never counted. At
//! the mode's fade's full black (`mode_fade_draw` `0x231D50`, `0x22B0E4`)
//! the draw stops too, before the audio frame and before `+0xAC` is
//! cleared: the ticks counted wait for the next frame drawn.

/// Drawn frames a second on a PAL console that keeps up (an NTSC one's
/// display runs at 60: `ssx3_formats::release::Release::display_hz`, a
/// pass after every tick).
pub const FRAMES_HZ: u32 = 50;

/// Logic ticks a second.
pub const TICKS_HZ: u32 = 60;

/// The most ticks a pass runs (the main loop's `+0x20`).
pub const MAX_TICKS: u32 = 12;

/// The audio frame's time per tick run (`gp−0x51E0`, 1/60).
pub fn tick_time() -> f32 {
    f32::from_bits(0x3C88_8889)
}

/// The main loop's draw policy (`+0x34`, set by `gamemodule_tick` each
/// tick: [`Policy::Pairs`] with two players or more, or the measured load
/// `0x2EE128(6)` over `0x49D8B4`; else [`Policy::Every`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Policy {
    /// 0: draw after a pass that ran a tick since the last draw.
    #[default]
    Every,
    /// 1: draw once two ticks have run since the last draw.
    Pairs,
}

/// The audio frames as the main loop of a PAL console that keeps up would
/// draw them against the 60 Hz ticks: a pass after each tick that brings
/// the display's frames due past a whole one (5 of every 6 ticks; the
/// sixth tick's pass comes with the next), drawing by the [`Policy`].
#[derive(Debug, Clone, Copy)]
pub struct Pacing {
    /// The display's frames owed (×60).
    owed: u32,
    /// The main loop's ticks since the last draw.
    since_draw: u32,
    /// The GameModule's `+0xAC`: the ticks counted since the last audio
    /// frame.
    ticks: u32,
    pub policy: Policy,
    /// The display's frames a second: [`FRAMES_HZ`] (PAL), 60 on NTSC.
    pub frames_hz: u32,
}

impl Default for Pacing {
    fn default() -> Self {
        Pacing { owed: 0, since_draw: 0, ticks: 0, policy: Policy::Every, frames_hz: FRAMES_HZ }
    }
}

impl Pacing {
    /// A game tick: `counted` when the GameModule's tick reached its count
    /// (not with the pause menu up, nor while the race waits), `drawn`
    /// when the draw goes on to the audio frame (not while the race
    /// waits, nor at the mode's fade's full black). The audio frame's
    /// time when one follows it; a draw that stops before it keeps the
    /// counted ticks for the next.
    pub fn tick(&mut self, counted: bool, drawn: bool) -> Option<f32> {
        if counted {
            self.ticks += 1;
        }
        self.since_draw += 1;
        self.owed += self.frames_hz;
        if self.owed < TICKS_HZ {
            return None;
        }
        self.owed -= TICKS_HZ;
        let need = match self.policy {
            Policy::Every => 1,
            Policy::Pairs => 2,
        };
        if self.since_draw < need {
            return None;
        }
        self.since_draw = 0;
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

    /// Policy 1: three frames in five passes (six ticks), two ticks each.
    #[test]
    fn pairs_draw_every_two_ticks() {
        let mut p = Pacing { policy: Policy::Pairs, ..Pacing::default() };
        let t = tick_time();
        let frames: Vec<Option<f32>> = (0..12).map(|_| p.tick(true, true)).collect();
        assert_eq!(frames.iter().flatten().count(), 6);
        assert!(frames.iter().flatten().all(|&dt| dt == 2.0 * t));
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

    /// NTSC: a pass, and a frame, after every tick; policy 1 every two.
    #[test]
    fn ntsc_draws_every_tick() {
        let t = tick_time();
        let mut p = Pacing { frames_hz: 60, ..Pacing::default() };
        assert!((0..12).all(|_| p.tick(true, true) == Some(t)));
        let mut p = Pacing { frames_hz: 60, policy: Policy::Pairs, ..Pacing::default() };
        let frames: Vec<Option<f32>> = (0..4).map(|_| p.tick(true, true)).collect();
        assert_eq!(frames, [None, Some(2.0 * t), None, Some(2.0 * t)]);
    }

    /// The fade's full black: no frames, but the ticks counted wait for
    /// the next one drawn.
    #[test]
    fn full_black_keeps_the_count() {
        let mut p = Pacing::default();
        let t = tick_time();
        assert!((0..4).all(|_| p.tick(true, false).is_none()));
        assert_eq!(p.tick(true, true), Some(5.0 * t));
    }
}
