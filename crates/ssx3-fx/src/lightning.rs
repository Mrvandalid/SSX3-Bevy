//! Lightning (`docs/code/render.md`, *Lightning*): a strike at random under
//! the weather, its flash over the screen through four phases, and the
//! thunder after the sound's travel.
//!
//! **The tick** (`lightning_tick`, `0x3907B0`): a pending thunder counts
//! down; idle, a strike starts when a `rand_clock` fraction falls under
//! (weather value 10)², at a distance from a second fraction
//! (`lightning_start` `0x390A18`: (f × 1.98 + 0.02) × 100,000 cm, the
//! thunder (int)(distance × 0.0018072289) ticks away); striking, the tick
//! counts up through phases of 2, 2, 2 and 7 ticks with their colours and
//! strengths, then goes idle. **The thunder** (`0x390A48`, from the audio
//! frame) is due once when its count reaches 0. **The flash** (`0x390A70`)
//! draws while the strength isn't 0: a quad over the view of vertex colour
//! (int)(strength × colour × 255) and alpha (int)(strength × 255), which
//! the GS takes a byte each of, blended with ALPHA_1 mode 5,
//! (Cs − Cd) × As >> 7 + Cd ([`Flash`]).
//!
//! **The enable flag** (`[gp+0x1534]`, 1 in the executable's data): all
//! four do nothing without it (the tick returns at once, so a strike under
//! way and the thunder's count stand still; no start, no thunder, no
//! flash). `vfx_view_settings_apply` (`0x2EFDC8`) sets it each tick, unless
//! the screen tint's debug override (`[gp+0x1504]`) is on, from the
//! GameModule's `Replay` (`+0x28`): set while the replay's state is 0
//! (recording) or 1, clear otherwise ([`enabled_by`], [`Replay`]). So it
//! strikes through an event, from the countdown's third tick until the
//! finish, and never while a replay plays back.

/// The phases' lengths in ticks (`0x4A3FB0`–`0x4A3FBC`).
const PHASES: [i32; 4] = [2, 2, 2, 7];

/// The phases' strengths (`0x4A3FC0`–`0x4A3FC8`): 0.4 (the first two),
/// 1.0, 0.5 (fading).
fn strengths() -> [f32; 3] {
    [f32::from_bits(0x3ECC_CCCD), 1.0, 0.5]
}

/// The phases' colours (`0x4A3FCC`–`0x4A3FEC`) and the idle one
/// (`0x4A3F7C`).
fn colours() -> [[f32; 3]; 4] {
    let f = f32::from_bits;
    [[f(0x3FCA_C083), f(0x3FF3_D70A), f(0x3FFF_BE77)], [f(0x3EAA_A64C), f(0x3EDC_28F6), f(0x3FFE_B852)], [0.75, 0.75, 2.0], [1.0, 1.0, 1.0]]
}

/// The strike's state (`[gp+0x15C0]`–`[gp+0x15DC]`): the tick (−1 idle),
/// the flash's strength and colour, the distance and the thunder's count
/// (−1 none); and the enable flag (`[gp+0x1534]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lightning {
    tick: i32,
    pub strength: f32,
    pub colour: [f32; 3],
    distance: f32,
    countdown: i32,
    pub enabled: bool,
}

impl Default for Lightning {
    fn default() -> Self {
        Lightning { tick: -1, strength: 0.0, colour: [0.0; 3], distance: 0.0, countdown: -1, enabled: true }
    }
}

/// `vfx_view_settings_apply`'s flag (`0x2EFEE4`–`0x2EFF14`): set when the
/// replay's first word is 1, or 0 (`0x2F7908`), so in states 0 and 1.
pub fn enabled_by(replay_state: i32) -> bool {
    replay_state == 1 || replay_state == 0
}

/// The GameModule's `Replay` (`+0x28`, 0x688 bytes) as far as the
/// lightning's flag follows it: its state (`+0x00`) and its finish request
/// (`+0x60C`). Through an event (`docs/code/render.md`, *Lightning*): the
/// set-up's and the countdown's entries reset it (`0x26EF50`: state 10, the
/// request and `+0x608` cleared) and restart it (`0x26F4E0`: 10 to 11); its
/// tick (`0x26F1D0`, from `gamemodule_tick` unless the game-state word's bit
/// 0x01 holds the world) takes 11 to 12 and 12 to 0, recording; the finish
/// state's entry (`0x26F778`) asks it to stop, and its next tick in state 0
/// closes the recording and goes to 13 (with `+0x608` clear, as it is but
/// for a saved replay). The play-back states (1–9) aren't modelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Replay {
    pub state: i32,
    finishing: bool,
}

impl Default for Replay {
    /// As the GameModule's load leaves it: the constructor's idle 15
    /// (`0x26ECE0`), then 10 (`0x26EEA8`).
    fn default() -> Self {
        Replay { state: 10, finishing: false }
    }
}

impl Replay {
    /// `0x26EF50` then `0x26F4E0`, as the set-up and the countdown begin:
    /// state 10 and the finish request cleared, then 10 to 11 (neither in
    /// the idle states 14 and 15).
    pub fn restart(&mut self) {
        if !self.idle() {
            (self.state, self.finishing) = (11, false);
        }
    }

    /// `0x26F778`, the finish state's entry: the recording asked to stop.
    pub fn finish(&mut self) {
        if !self.idle() {
            self.finishing = true;
        }
    }

    /// `0x26F1D0`'s steps for the states the port reaches.
    pub fn tick(&mut self) {
        match self.state {
            11 => self.state = 12,
            0 | 12 => self.state = if self.finishing { 13 } else { 0 },
            _ => {}
        }
    }

    /// States 14 and 15: the tick does nothing.
    fn idle(&self) -> bool {
        (14..=15).contains(&self.state)
    }
}

/// The flash as the GS draws it: the vertex colour's bytes and the alpha's
/// (each value's low byte: a channel over 255 wraps).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flash {
    pub rgb: [u32; 3],
    pub alpha: u32,
}

impl Flash {
    /// One channel's 8-bit value under the flash: (Cs − Cd) × As >> 7 +
    /// Cd, held to 0–255.
    pub fn apply(&self, channel: usize, pixel: i32) -> i32 {
        (((self.rgb[channel] as i32 - pixel) * self.alpha as i32) >> 7) + pixel
    }
}

impl Lightning {
    /// `lightning_start`: a strike `distance` cm away (none without the
    /// flag).
    pub fn start(&mut self, distance: f32) {
        if !self.enabled {
            return;
        }
        self.tick = 0;
        self.strength = 0.0;
        self.distance = distance;
        self.countdown = (distance * f32::from_bits(0x3AEC_E08A)) as i32;
    }

    /// `lightning_tick` with the weather's value 10 and `rand_clock`'s
    /// fractions ((draw & 0x7FFFFF) as a float's mantissa, less 1); nothing
    /// without the flag.
    pub fn tick(&mut self, chance: f32, mut fraction: impl FnMut() -> f32) {
        if !self.enabled {
            return;
        }
        if self.countdown > 0 {
            self.countdown -= 1;
        }
        if self.tick < 0 {
            if fraction() < chance * chance {
                let f = fraction();
                self.start((f * f32::from_bits(0x3FFD_70A4) + f32::from_bits(0x3CA3_D70A)) * 100_000.0);
            }
            return;
        }
        // No phase forced (`0x4A3FA8`, −1): one tick on.
        self.tick += 1;
        let t = self.tick;
        let [d0, d1, d2, d3] = PHASES;
        let [s0, s1, s2] = strengths();
        let [c0, c1, c2, idle] = colours();
        if d0 < t {
            (self.colour, self.strength) = (c0, s0);
            if d0 + d1 < t {
                (self.colour, self.strength) = (c1, s1);
                if d0 + d1 + d2 < t {
                    if d0 + d1 + d2 + d3 < t {
                        (self.tick, self.colour, self.strength) = (-1, idle, 0.0);
                    } else {
                        self.colour = c2;
                        self.strength = (1.0 - (((t as f32 - d0 as f32) - d1 as f32) - d2 as f32) / d3 as f32) * s2;
                    }
                }
            }
        } else {
            self.colour = c0;
            self.strength = (t as f32 / d0 as f32) * s0;
        }
    }

    /// `0x390A48`: the thunder due, once, when its count has reached 0 (and
    /// the flag is set).
    pub fn thunder(&mut self) -> bool {
        if self.enabled && self.countdown == 0 {
            self.countdown = -1;
            true
        } else {
            false
        }
    }

    /// `0x390A70`'s flash, none at strength 0 or without the flag.
    pub fn flash(&self) -> Option<Flash> {
        if !self.enabled || self.strength == 0.0 {
            return None;
        }
        let byte = |v: f32| (v as i32 as u32) & 0xFF;
        Some(Flash { rgb: self.colour.map(|c| byte(self.strength * c * 255.0)), alpha: byte(self.strength * 255.0) })
    }

    /// `rand_clock`'s draw as the tick's fraction.
    pub fn fraction(draw: u32) -> f32 {
        f32::from_bits((draw & 0x7F_FFFF) | 0x3F80_0000) - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strike_flashes_through_its_phases_and_thunders_later() {
        let mut l = Lightning::default();
        // Never under a chance of 0.
        l.tick(0.0, || 0.0);
        assert_eq!(l.flash(), None);
        // Struck: the fractions 0 and 0.5 (1.01 × 100,000 cm away).
        let mut draws = [0.0, 0.5].into_iter();
        l.tick(0.06, || draws.next().unwrap());
        assert_eq!(l.countdown, (101_000.0f32 * f32::from_bits(0x3AEC_E08A)) as i32);
        let mut flashes = Vec::new();
        for _ in 0..14 {
            l.tick(0.06, || 1.0);
            flashes.push(l.flash());
        }
        // Ramping in over 2 ticks, 0.4 for 2, the bright blue 1.0 for 2
        // (its blue 507 wraps to 251), then fading over 7 to idle.
        assert_eq!(flashes[0].map(|f| f.alpha), Some(51));
        assert_eq!(flashes[4], Some(Flash { rgb: [84, 109, 251], alpha: 255 }));
        assert!(flashes[12].is_none() && flashes[13].is_none());
        assert_eq!(l.tick, -1);
        // The thunder once its count runs out.
        let mut ticks = 0;
        while !l.thunder() {
            l.tick(0.0, || 1.0);
            ticks += 1;
        }
        assert!(ticks > 100 && !l.thunder());
    }

    #[test]
    fn the_flag_follows_the_replay_and_holds_a_strike() {
        // An event's countdown: two of the replay's ticks to recording.
        let mut replay = Replay::default();
        replay.restart();
        let mut flags = Vec::new();
        for _ in 0..3 {
            replay.tick();
            flags.push(enabled_by(replay.state));
        }
        assert_eq!(flags, [false, true, true]);
        // The finish: the next tick closes the recording.
        replay.finish();
        replay.tick();
        assert_eq!((replay.state, enabled_by(replay.state)), (13, false));
        replay.restart();
        assert_eq!(replay.state, 11);
        assert!(enabled_by(1) && !enabled_by(2) && !enabled_by(11));

        // Without the flag a strike stands still and nothing shows.
        let mut l = Lightning::default();
        let mut draws = [0.0, 0.5].into_iter();
        l.tick(0.06, || draws.next().unwrap());
        l.tick(0.06, || 1.0);
        let (held, flash) = (l, l.flash());
        assert!(flash.is_some());
        l.enabled = false;
        l.tick(0.06, || 0.0);
        l.start(1000.0);
        assert_eq!((l.flash(), l.thunder()), (None, false));
        l.enabled = true;
        assert_eq!((l, l.flash()), (held, flash));
    }
}
