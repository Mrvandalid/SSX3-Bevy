//! The `fast-loads` mod (`docs/mods.md`): the fixed waits the game keeps
//! around its loads and its memory card cut, the load itself left as it is.
//!
//! The game's loading modes wait whatever the load takes
//! (`docs/code/gameflow.md`, *The loading screens*): the load indicator's
//! coin fades in and out (1/12 a tick each way) before a loading screen
//! comes, the screen fades in from black and back over 0.2 s each
//! (`mode_base_tick`), and the memory card's manager waits 60 or 90 ticks
//! in its states (the check at boot, a save, a load, a delete;
//! `mcman_set_state`). With the mod each of these is at most [`longest`]
//! (0: skipped), and a loading screen, its tip and its music, shows only
//! once its load has taken [`screen_after`]: a quicker load goes by in
//! black, so the screen never flashes up for a few frames and its music
//! never starts only to be faded at once.
//!
//! Left alone: the load (the race's and the front end's stages run as
//! before), the disc's read rate in a race (a location's scripts and
//! collision arrive as its pages do, which the race's ticks read), the
//! race's and the front end's own fades as they are left (their ticks and
//! sound run under them), and the boot movies (`skip-movies`).

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the longest fixed wait, and how long a load takes
/// before its loading screen shows.
pub const OPTIONS: [ModOption; 2] = [
    ModOption {
        key: "longest",
        label: "Fixed waits at most",
        about: "Each of the game's fixed waits around a load (the load indicator's fades, the loading screen's fade in and out) and the memory card's (its checks, saves and loads) cut to this; 0 skips them.",
        unit: "s",
        kind: OptionKind::Range { min: 0.0, max: 0.5, step: 0.05 },
        default: 0.0,
    },
    ModOption {
        key: "screen_after",
        label: "Loading screen after",
        about: "A loading screen (its tip or its event, its music) shows only once its load has taken this long; a quicker load goes by in black.",
        unit: "s",
        kind: OptionKind::Range { min: 0.0, max: 2.0, step: 0.1 },
        default: 0.5,
    },
];

/// The ticks (at 60 a second) each fixed wait is cut to, `None` with the
/// mod off (the game's waits).
pub fn longest(on: bool, options: &Options) -> Option<u32> {
    on.then(|| ticks(options.get(Mod::FastLoads, "longest")))
}

/// The ticks a load runs before its loading screen shows, `None` with the
/// mod off (the screen as the game shows it).
pub fn screen_after(on: bool, options: &Options) -> Option<u32> {
    on.then(|| ticks(options.get(Mod::FastLoads, "screen_after")))
}

/// Seconds as whole ticks at 60 a second, rounded.
fn ticks(seconds: f32) -> u32 {
    (seconds.max(0.0) * 60.0).round() as u32
}

/// A wait of `game` ticks as the mod leaves it: at most `cap` (none: the
/// game's).
pub fn cut(game: u32, cap: Option<u32>) -> u32 {
    cap.map_or(game, |c| game.min(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_is_the_game_and_on_cuts() {
        let o = Options::default();
        assert_eq!((longest(false, &o), screen_after(false, &o)), (None, None));
        assert_eq!(cut(90, longest(false, &o)), 90);
        assert_eq!((longest(true, &o), screen_after(true, &o)), (Some(0), Some(30)));
        assert_eq!(cut(90, Some(0)), 0);
        let mut o = Options::default();
        o.set(Mod::FastLoads, "longest", 0.25).unwrap();
        assert_eq!(longest(true, &o), Some(15));
        assert_eq!((cut(60, Some(15)), cut(12, Some(15))), (15, 12));
    }
}
