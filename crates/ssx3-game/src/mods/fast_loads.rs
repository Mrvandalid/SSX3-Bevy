//! The `fast-loads` mod's seams (`docs/mods.md`; the cuts are
//! [`ssx3_mods::fast_loads`]): the loading modes' waits
//! (`crate::ui::loadscreen`, through [`Fast`]) and the memory card
//! manager's (`ssx3_hud::memcard::set_wait_cap`, set here). With the mod
//! off [`Fast`] is empty and the cap none: the game's waits.

use bevy::prelude::*;
use ssx3_mods::Mod;

use crate::Args;

/// The run's cuts: each fixed wait at most `longest` ticks, a loading
/// screen shown once its load has run `after` ticks; both `None` with the
/// mod off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fast {
    pub longest: Option<u32>,
    pub after: Option<u32>,
}

impl Fast {
    pub fn of(args: &Args) -> Fast {
        let on = super::on(args, Mod::FastLoads);
        Fast { longest: ssx3_mods::fast_loads::longest(on, &args.mod_options), after: ssx3_mods::fast_loads::screen_after(on, &args.mod_options) }
    }

    /// A plain mode's indicator (PreGameLoad, PreFELoad, InitLoad) may go
    /// once it has run `ticks` (never with the mod off: the indicator's
    /// fades).
    pub fn indicator_done(self, ticks: u32) -> bool {
        self.longest.is_some_and(|c| ticks >= c)
    }

    /// A mode base leaving (`mode_base_may_leave`) may go with its timer at
    /// `timer` (never with the mod off: back at 0.2, 12 ticks): at the cut,
    /// or at once while it's still black.
    pub fn base_done(self, timer: f32) -> bool {
        let full = ssx3_hud::loading::ModeBase::default().timer;
        self.longest.is_some_and(|c| timer >= (c as f32 / 60.0).min(full))
    }
}

/// The card manager's waits held to the mod's cut (none with it off), set
/// whenever the mod or its option changes.
pub fn card_waits(args: Res<Args>, mut last: Local<Option<Option<u32>>>) {
    let cap = Fast::of(&args).longest;
    if *last != Some(cap) {
        *last = Some(cap);
        ssx3_hud::memcard::set_wait_cap(cap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_never_cuts() {
        let off = Fast::default();
        assert!(!off.indicator_done(1000) && !off.base_done(10.0));
        let skip = Fast { longest: Some(0), after: Some(30) };
        assert!(skip.indicator_done(0) && skip.base_done(0.0));
        let short = Fast { longest: Some(6), after: Some(30) };
        assert!(!short.indicator_done(5) && short.indicator_done(6));
        assert!(!short.base_done(0.05) && short.base_done(0.1));
    }
}
