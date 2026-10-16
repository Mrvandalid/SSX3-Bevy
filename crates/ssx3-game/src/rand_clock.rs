//! `rand_clock` (`0x317518`, its state at `0x4FEA18`; `docs/code/system.md`,
//! *Random numbers*): the game's second generator, seeded once at boot
//! from the console's clock and drawn by everything cosmetic: the camera's
//! shake, the lightning, the snow on the lens and in the air, the riders'
//! spray, sparks and attached emitters (their rings' flipbook frames and
//! slot seeds, the sparks' block seeds), the HUD, and
//! the sound object (`sound_rand` `0x2ADC88`: the race's song, the crash
//! impacts, the grunts, the DJ's banter, the speech library's seed, the
//! world triggers' random infos and the crowd's picks). One state for all
//! of them, as in the game; the order of their draws is the port's order
//! of systems.

use bevy::prelude::*;
use ssx3_script::rand::{Rand, clock_seed};

#[derive(Resource)]
pub struct RandClock(pub Rand);

impl Default for RandClock {
    fn default() -> Self {
        RandClock(Rand::seeded(seed_now()))
    }
}

impl RandClock {
    /// The generator for this run: from the clock, but for a
    /// `--screenshot` run, whose picture must not depend on when it ran:
    /// there the clock reads midnight, 1 January 2000.
    pub fn for_run(args: &crate::Args) -> Self {
        if args.screenshot.is_some() { RandClock(Rand::seeded(clock_seed(0, 0, 0, 1, 1, 0))) } else { RandClock::default() }
    }

    pub fn draw(&mut self) -> u32 {
        self.0.draw()
    }
}

/// The seed from the clock as the console's would read it (UTC here).
fn seed_now() -> u32 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, s) = ((secs / 86_400) as i64, secs % 86_400);
    // The civil date of a day count from 1970-01-01 (Hinnant's days-to-civil).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    clock_seed((s % 60) as u8, (s / 60 % 60) as u8, (s / 3600) as u8, day as u8, month as u8, year.rem_euclid(100) as u8)
}
