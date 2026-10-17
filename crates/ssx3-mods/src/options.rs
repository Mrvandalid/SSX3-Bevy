//! Per-mod options (`docs/mods.md`, *Options*): a mod may declare a few
//! settings of its own ([`Mod::options`]), each a number from a list or a
//! range, a switch, or a text (a folder). A run's values ([`Options`]) come from the settings file
//! (`[mods.options.<mod>]`) and the settings overlay, which shows a mod's
//! options under it while it's on; a value not given is the option's
//! default. Options only shape a mod that is on: with the mod off they do
//! nothing.

use std::collections::BTreeMap;

use crate::Mod;

/// What values an option takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OptionKind {
    /// One of these numbers, in this order.
    Choice(&'static [f32]),
    /// One of these names, in this order; its number is the name's place
    /// (0, 1, …), and the file writes the name.
    Named(&'static [&'static str]),
    /// A number from `min` to `max`, stepped by `step` in the overlay (the
    /// file may give any number in the range).
    Range { min: f32, max: f32, step: f32 },
    /// On (1) or off (0); the file writes `true` or `false`.
    Switch,
    /// A text (a folder's path), `default` when not given; its number is
    /// unused (0). The overlay shows it without changing it: the file sets it.
    Text { default: &'static str },
}

/// One of a mod's options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModOption {
    /// Its key in the file (`[mods.options.<mod>]`).
    pub key: &'static str,
    /// Its name in the overlay.
    pub label: &'static str,
    /// What it does, a line.
    pub about: &'static str,
    /// The unit its value is shown with (`×`, `m`).
    pub unit: &'static str,
    pub kind: OptionKind,
    pub default: f32,
}

impl ModOption {
    /// `v` if the option may take it, else why not.
    pub fn check(&self, v: f32) -> Result<f32, String> {
        match self.kind {
            OptionKind::Choice(list) if list.contains(&v) => Ok(v),
            OptionKind::Choice(list) => Err(format!("{v}: one of {}", list.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "))),
            OptionKind::Named(names) if v.fract() == 0.0 && (0.0..names.len() as f32).contains(&v) => Ok(v),
            OptionKind::Named(names) => Err(format!("{v}: one of {}", names.join(", "))),
            OptionKind::Range { min, max, .. } if (min..=max).contains(&v) => Ok(v),
            OptionKind::Range { min, max, .. } => Err(format!("{v}: from {min} to {max}")),
            OptionKind::Switch if v == 0.0 || v == 1.0 => Ok(v),
            OptionKind::Switch => Err(format!("{v}: on or off")),
            OptionKind::Text { .. } => Err("expected a text".into()),
        }
    }

    /// The value `step` places from `now` (−1 left, +1 right): the next
    /// choice, wrapping, or the range's next step, held to its ends.
    pub fn stepped(&self, now: f32, step: i32) -> f32 {
        match self.kind {
            OptionKind::Choice(list) => {
                let k = list.iter().position(|&v| v == now).unwrap_or(0) as i32;
                list[(k + step).rem_euclid(list.len() as i32) as usize]
            }
            OptionKind::Named(names) => (now as i32 + step).rem_euclid(names.len() as i32) as f32,
            OptionKind::Range { min, max, step: s } => {
                // On the steps' grid from `min`, a value off it moving to
                // the next grid point that way.
                let k = (now - min) / s;
                let k = if step > 0 { k.floor() + step as f32 } else { k.ceil() + step as f32 };
                (min + k * s).clamp(min, max)
            }
            OptionKind::Switch => 1.0 - now,
            OptionKind::Text { .. } => now,
        }
    }

    /// The value as shown (`4x`, `100 m`): a times sign straight after it, a word after a space.
    pub fn text(&self, v: f32) -> String {
        match self.kind {
            OptionKind::Switch => return if v != 0.0 { "on" } else { "off" }.into(),
            OptionKind::Named(names) => return names.get(v as usize).copied().unwrap_or("?").into(),
            _ => {}
        }
        format!("{v}{}{}", if self.unit != "x" && self.unit.chars().next().is_some_and(char::is_alphabetic) { " " } else { "" }, self.unit)
    }
}

/// The options' values a run has: those not given are their defaults.
/// Its `Debug` masks the secrets ([`is_secret`]).
#[derive(Clone, Default, PartialEq)]
pub struct Options(BTreeMap<(Mod, &'static str), f32>, BTreeMap<(Mod, &'static str), String>);

/// Whether mod `m`'s option `key` is a secret (the online mod's TURN
/// password): never logged, masked in the overlay.
pub fn is_secret(m: Mod, key: &str) -> bool {
    m == Mod::Online && crate::online::SECRETS.contains(&key)
}

/// A secret as shown: a star a character.
pub fn masked(text: &str) -> String {
    "*".repeat(text.chars().count())
}

impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let texts: BTreeMap<_, String> = self.1.iter().map(|(&(m, k), v)| ((m, k), if is_secret(m, k) { masked(v) } else { v.clone() })).collect();
        f.debug_tuple("Options").field(&self.0).field(&texts).finish()
    }
}

impl Options {
    /// Mod `m`'s option `key`, its default if not set.
    ///
    /// Panics if `m` has no such option (a seam asks for its own mod's).
    pub fn get(&self, m: Mod, key: &str) -> f32 {
        let o = m.option(key).unwrap_or_else(|| panic!("{} has no option {key:?}", m.name()));
        self.0.get(&(m, o.key)).copied().unwrap_or(o.default)
    }

    /// Sets mod `m`'s option `key` to `v`, if `m` has it and may take `v`
    /// (a default isn't kept: the set stays as if it weren't given).
    pub fn set(&mut self, m: Mod, key: &str, v: f32) -> Result<(), String> {
        let o = m.option(key).ok_or_else(|| format!("{} has no option {key:?}", m.name()))?;
        let v = o.check(v)?;
        if v == o.default {
            self.0.remove(&(m, o.key));
        } else {
            self.0.insert((m, o.key), v);
        }
        Ok(())
    }

    /// Mod `m`'s text option `key` ([`OptionKind::Text`]), its default if
    /// not set.
    ///
    /// Panics if `m` has no such text option.
    pub fn text(&self, m: Mod, key: &str) -> &str {
        let o = m.option(key).unwrap_or_else(|| panic!("{} has no option {key:?}", m.name()));
        let OptionKind::Text { default } = o.kind else { panic!("{}.{key} isn't a text", m.name()) };
        self.1.get(&(m, o.key)).map_or(default, String::as_str)
    }

    /// Sets mod `m`'s text option `key` (the default isn't kept).
    pub fn set_text(&mut self, m: Mod, key: &str, v: &str) -> Result<(), String> {
        let o = m.option(key).ok_or_else(|| format!("{} has no option {key:?}", m.name()))?;
        let OptionKind::Text { default } = o.kind else { return Err("expected a number".into()) };
        if v == default {
            self.1.remove(&(m, o.key));
        } else {
            self.1.insert((m, o.key), v.to_string());
        }
        Ok(())
    }

    /// Sets mod `m`'s named option `key` ([`OptionKind::Named`]) to the
    /// name `v`.
    pub fn set_named(&mut self, m: Mod, key: &str, v: &str) -> Result<(), String> {
        let o = m.option(key).ok_or_else(|| format!("{} has no option {key:?}", m.name()))?;
        let OptionKind::Named(names) = o.kind else { return Err("expected a number".into()) };
        let k = names.iter().position(|&n| n == v).ok_or_else(|| format!("{v:?}: one of {}", names.join(", ")))?;
        self.set(m, key, k as f32)
    }

    /// No option away from its default.
    pub fn is_default(&self) -> bool {
        self.0.is_empty() && self.1.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_default_set_and_step() {
        let mut o = Options::default();
        let m = Mod::FineTerrain;
        assert_eq!(o.get(m, "detail"), m.option("detail").unwrap().default);
        o.set(m, "detail", 8.0).unwrap();
        assert_eq!(o.get(m, "detail"), 8.0);
        assert!(o.set(m, "detail", 3.0).is_err());
        assert!(o.set(m, "colour", 3.0).is_err());
        assert!(o.set(Mod::NoHud, "detail", 2.0).is_err());
        // Back to the default: as if never set.
        o.set(m, "detail", m.option("detail").unwrap().default).unwrap();
        assert!(o.is_default());
        let d = m.option("detail").unwrap();
        assert_eq!(d.stepped(8.0, 1), 1.0);
        assert_eq!(d.stepped(1.0, -1), 8.0);
        let f = m.option("fade").unwrap();
        assert_eq!(f.stepped(400.0, 1), 400.0);
        assert_eq!(f.stepped(50.0, -1), 50.0);
        assert_eq!(f.stepped(75.0, 1), 100.0);
        assert_eq!(f.stepped(80.0, -1), 75.0);
        assert!(f.check(500.0).is_err());
        assert_eq!(d.text(4.0), "4x");
        assert_eq!(f.text(150.0), "150 m");
    }

    #[test]
    fn switches_and_texts() {
        let (m, mut o) = (Mod::HdTextures, Options::default());
        let a = m.option("ambiguous").unwrap();
        assert_eq!(o.get(m, "ambiguous"), 1.0);
        assert_eq!((a.stepped(1.0, 1), a.stepped(0.0, -1), a.text(1.0), a.text(0.0)), (0.0, 1.0, "on".into(), "off".into()));
        assert!(o.set(m, "ambiguous", 0.5).is_err());
        o.set(m, "ambiguous", 0.0).unwrap();
        assert_eq!(o.get(m, "ambiguous"), 0.0);
        assert_eq!(o.text(m, "pack"), "ssx3-hd-textures");
        o.set_text(m, "pack", "D:/packs/hd").unwrap();
        assert_eq!(o.text(m, "pack"), "D:/packs/hd");
        assert!(o.set_text(m, "ambiguous", "x").is_err() && o.set(m, "pack", 1.0).is_err());
        // A named choice: its place, shown and set by name.
        let s = Mod::SoftSeams;
        let k = s.option("marked").unwrap();
        assert_eq!((k.text(0.0), k.stepped(2.0, 1), k.stepped(0.0, -1)), ("hard".into(), 0.0, 2.0));
        assert!(k.check(1.5).is_err() && k.check(3.0).is_err() && o.set_named(s, "marked", "pink").is_err());
        o.set_named(s, "marked", "masked").unwrap();
        assert_eq!(o.get(s, "marked"), 1.0);
        o.set(s, "marked", k.default).unwrap();
        o.set_text(m, "pack", "ssx3-hd-textures").unwrap();
        o.set(m, "ambiguous", 1.0).unwrap();
        assert!(o.is_default());
    }

    #[test]
    fn every_option_is_sound() {
        for m in Mod::ALL {
            for o in m.options() {
                if !matches!(o.kind, OptionKind::Text { .. }) {
                    assert_eq!(o.check(o.default), Ok(o.default), "{}.{}", m.name(), o.key);
                }
                assert_eq!(m.option(o.key), Some(o));
                match o.kind {
                    OptionKind::Range { min, max, step } => assert!(min < max && step > 0.0),
                    OptionKind::Text { default } => assert_eq!(Options::default().text(m, o.key), default),
                    _ => {}
                }
            }
        }
    }
}
