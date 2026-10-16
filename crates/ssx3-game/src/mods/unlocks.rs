//! The `unlocks` and `cheats` mods' seams (`docs/mods.md`; their options
//! are [`ssx3_mods::unlocks`] and [`ssx3_mods::cheats`]): the grants put in
//! the career in memory while the front end runs ([`grants`], through
//! `Career::set_grants`), and the button code entered as a race is made
//! ([`enter_button_codes`], from `crate::ride`'s set-up). With both mods off
//! the wanted set is empty, the career's key is 0 and nothing happens.

use std::hash::{Hash, Hasher};

use bevy::prelude::*;
use ssx3_mods::Mod;

use crate::Args;
use crate::save::Career;

/// What the two mods want in the career: the unlocks' groups and the
/// codes' hashes, each written to the card or kept out of it.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
struct Wanted {
    groups: Vec<ssx3_mods::unlocks::Group>,
    groups_written: bool,
    codes: Vec<u32>,
    codes_written: bool,
}

impl Wanted {
    fn of(args: &Args) -> Wanted {
        let o = &args.mod_options;
        Wanted {
            groups: ssx3_mods::unlocks::groups(super::on(args, Mod::Unlocks), o),
            groups_written: ssx3_mods::unlocks::written(o),
            codes: ssx3_mods::cheats::codes(super::on(args, Mod::Cheats), o),
            codes_written: ssx3_mods::cheats::written(o),
        }
    }

    /// Its key in the career: 0 for nothing wanted.
    fn key(&self) -> u64 {
        if self.groups.is_empty() && self.codes.is_empty() {
            return 0;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut h);
        h.finish().max(1)
    }
}

/// Each frame of the front end: the career given what the mods want when
/// that changed, or the profile was replaced (a load, a new game: its key
/// back at 0), and the front end's views of it read again.
pub fn grants(args: Res<Args>, fe: Option<ResMut<crate::ui::frontend::Fe>>, mut career: ResMut<Career>) {
    let Some(mut fe) = fe else { return };
    let wanted = Wanted::of(&args);
    let key = wanted.key();
    if career.granted == key {
        return;
    }
    let name = career.slot_name(fe.strings(), 0);
    let songs = crate::audio::race_music::front_end_songs(&args).len();
    let apply = |career: &mut Career, groups: bool, codes: bool| {
        if groups {
            for &g in &wanted.groups {
                career.unlock(&name, g);
            }
        }
        if codes {
            for &h in &wanted.codes {
                if let Some(c) = ssx3_hud::options::cheat_by_hash(h) {
                    career.apply_cheat(&name, c, songs);
                }
            }
        }
    };
    let (gw, cw) = (wanted.groups_written, wanted.codes_written);
    career.set_grants(key, &name, |c| apply(c, gw, cw), |c| apply(c, !gw, !cw));
    info!("unlocks and cheats: {} groups, {} codes in the career{}", wanted.groups.len(), wanted.codes.len(), if key == 0 { " (none: the career's own)" } else { "" });
    crate::ui::frontend::career_views(&mut fe, &career);
}

/// The `cheats` mod's button code: each human rider's entered as the race
/// is made (`ssx3_rider::button_code`, state 1, as the ninth right count
/// leaves it). Nothing with the mod or its switch off.
pub fn enter_button_codes(args: &Args, race: &mut ssx3_race::race::Race) {
    if !ssx3_mods::cheats::button_code(super::on(args, Mod::Cheats), &args.mod_options) {
        return;
    }
    for r in &mut race.racers {
        if matches!(r.control, ssx3_race::race::Control::Player) {
            r.board.boosts.code.state = 1;
        }
    }
}

#[cfg(test)]
mod tests {
    /// Every code switch is a code `fe_cheat_code` knows, each a different
    /// one.
    #[test]
    fn the_switches_are_the_games_codes() {
        let mut seen = Vec::new();
        for (key, h) in ssx3_mods::cheats::HASHES {
            let c = ssx3_hud::options::cheat_by_hash(h).unwrap_or_else(|| panic!("{key}: no such code"));
            assert!(!seen.contains(&c), "{key}");
            seen.push(c);
        }
        // The known texts hash to their switches.
        for (key, h) in ssx3_mods::cheats::HASHES {
            if !matches!(key, "unknown_rider" | "peak2_pass" | "songs" | "videos" | "boards_outfits") {
                assert_eq!(ssx3_hud::options::cheat_code(key.as_bytes()), ssx3_hud::options::cheat_by_hash(h), "{key}");
            }
        }
    }
}
