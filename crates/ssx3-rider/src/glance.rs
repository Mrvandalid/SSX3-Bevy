//! The riders' glances at each other (`0x115D48`, from the riding, press
//! and grind states each step): head checks at a rider behind and taunts
//! at an aggressive one, on anim layer 1. They matter beyond the show: a
//! rider with no one to look at draws twice from the game's random numbers
//! every step, and the draws decide the AI's later choices.

use glam::Vec3;
use std::f32::consts::{PI, TAU};

/// A rider's row for another rider (`Rider+0x00`, 0x24 bytes each, by the
/// race's index): the distance in the ground plane (`+0x08`, cm), the
/// bearing to it (`+0x0C`, rad), whether this rider's aggression toward it
/// is 2 or more (`+0x1C`), and the tick of the last taunt at it (`+0x20`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub used: bool,
    pub distance: f32,
    pub bearing: f32,
    pub aggressive: bool,
    pub taunted: i64,
}

impl Default for Row {
    fn default() -> Self {
        Row { used: false, distance: 1e10, bearing: 0.0, aggressive: false, taunted: -600 }
    }
}

/// The rows' upkeep (`riders_rows_tick`, `0x10F560`, every 6th tick): for
/// each pair i < j the distance between their roots in the ground plane and
/// the bearing both ways, and i's aggression flag toward j (`ai_aggression`
/// of 2 or more; j's row for i keeps its own).
pub fn update_rows(rows: &mut [[Row; 6]], pos: &[Vec3], aggressive: impl Fn(usize, usize) -> bool) {
    let n = pos.len().min(rows.len());
    for i in 0..n {
        for j in i + 1..n {
            if !rows[i][j].used {
                continue;
            }
            let d = pos[i] - pos[j];
            let distance = d.truncate().length();
            // From j to i; i's row takes it turned round, wrapped.
            let b = crate::fpu::atan2(d.y, d.x);
            let back = wrap(crate::fpu::add(b, PI));
            rows[i][j].distance = distance;
            rows[i][j].bearing = back;
            rows[j][i].distance = distance;
            rows[j][i].bearing = b;
            rows[i][j].aggressive = aggressive(i, j);
        }
    }
}

/// `x` wrapped into [−π, π) as the game does: less 2π × floor(x / 2π + ½).
fn wrap(x: f32) -> f32 {
    x - (x / TAU + 0.5).floor() * TAU
}

/// The anims, by id: the variants' clips and style masks
/// (`anim_pick_variant`'s records at `0x449560`, through the anim names at
/// `0x48C930`: HEADCHECK_TS/HS, TAUNT_BWD, TAUNT_TS, TAUNT_HS).
/// A variant: its clip and style mask.
type Variant = (usize, u32);

const VARIANTS: [(u16, [Variant; 4], usize); 5] = [
    (0x13C, [(29, !0), (0, 0), (0, 0), (0, 0)], 1),
    (0x13D, [(28, !0), (0, 0), (0, 0), (0, 0)], 1),
    (0x13F, [(6, !0), (7, !0), (8, 0xFFFF_FFFB), (9, !0)], 4),
    (0x140, [(14, 0xFFFF_FDFB), (15, !0), (16, !0), (17, !0)], 4),
    (0x141, [(10, 0xFFFF_FFFB), (11, !0), (12, !0), (13, !0)], 4),
];

/// A character's style bit (`Rider+0x364`, set from its index at setup).
pub fn style(character: usize) -> u32 {
    [1, 4, 0x20, 2, 8, 0x100, 0x200, 0x80, 0x10, 0x40].get(character).copied().unwrap_or(1)
}

/// The clip a glance plays ([`crate::anim::pick_variant`], every record
/// weighted 100).
pub fn pick(id: u16, style: u32, rand: &mut crate::rand::Rand) -> Option<usize> {
    let &(_, records, count) = VARIANTS.iter().find(|v| v.0 == id)?;
    let records = &records[..count];
    let weights: Vec<(u32, u32)> = records.iter().map(|r| (100, r.1)).collect();
    Some(records[crate::anim::pick_variant(&weights, style, rand)].0)
}

/// A glance started: its anim, its clip and the bones it covers (the head
/// checks the neck, head and clavicles, `Rider+0x8D0`; the taunts the spine
/// and arms, `+0x8C0`). It plays on layer 1 as a reaction does
/// ([`crate::anim::Reaction`]), at the rate 1.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Started {
    pub id: u16,
    pub clip: usize,
    pub mask: crate::pose::BoneMask,
}

/// The rider looking: its frame's forward (`+0x1B0`), its stance flag
/// (`+0x320`) and its character's style bit.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Looker {
    pub heading: Vec3,
    pub stance: bool,
    pub style: u32,
}

/// A rider's glances: the timer while anim layer 1 is empty (`+0x35C`),
/// and whether the last step was the riding state's.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Glance {
    pub timer: f32,
    pub riding: bool,
}

impl Glance {
    /// Each step, whether it is the riding state's: entering it clears the
    /// timer (`state_ride_enter`, `0x131608`; `rider_place` too, which the
    /// riding state always follows).
    pub fn ride(&mut self, riding: bool) {
        if riding && !self.riding {
            self.timer = 0.0;
        }
        self.riding = riding;
    }

    /// A step (`0x115D48`). With anim layer 1 busy (`busy`: a glance, a
    /// reaction, a punch or block) the timer is cleared. Otherwise it
    /// counts a second (in the EE's arithmetic); from then on each step
    /// draws twice: on the first under 90 (of `rand` % 100), a taunt
    /// at an aggressive rider within 10 m more than 60° off the heading,
    /// not taunted for 600 ticks (0x13F past 135°, else 0x141 or 0x140 by
    /// its side against the stance); failing that, a head check at any
    /// rider within 10 m more than 120° off (0x13D or 0x13C). The glance
    /// it starts, if any.
    pub fn step(&mut self, rows: &mut [Row; 6], me: Looker, tick: i64, busy: bool, rand: &mut crate::rand::Rand) -> Option<Started> {
        use crate::pose::BoneMask;
        let Looker { heading, stance, style } = me;
        if busy {
            self.timer = 0.0;
            return None;
        }
        self.timer = crate::fpu::add(self.timer, 1.0 / 60.0);
        if self.timer < 1.0 {
            return None;
        }
        let play = |id: u16, mask, rand: &mut crate::rand::Rand| pick(id, style, rand).map(|clip| Started { id, clip, mask });
        let h = crate::fpu::atan2(heading.y, heading.x);
        if rand.draw() % 100 < 90 {
            for row in rows.iter_mut() {
                if !row.used || !row.aggressive || row.taunted + 600 > tick {
                    continue;
                }
                let d = wrap(row.bearing - h);
                if row.distance < 1000.0 && d.abs() > 1.047_197_7 {
                    row.taunted = tick;
                    let id = if d.abs() > 2.356_194_7 { 0x13F } else if (d < 0.0) == stance { 0x141 } else { 0x140 };
                    return play(id, BoneMask::Spine, rand);
                }
            }
        }
        rand.draw();
        for row in rows.iter() {
            if !row.used {
                continue;
            }
            let d = wrap(row.bearing - h);
            if row.distance < 1000.0 && d.abs() > 2.094_395_4 {
                return play(if (d < 0.0) == stance { 0x13D } else { 0x13C }, BoneMask::Head, rand);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_rider_draws_twice_a_step_after_a_second() {
        let mut g = Glance::default();
        let mut rows = [Row::default(); 6];
        let mut rand = crate::rand::Rand::default();
        let mut draws = Vec::new();
        for tick in 0..70 {
            let before = rand;
            let _ = g.step(&mut rows, Looker { heading: Vec3::X, stance: false, style: 1 }, tick, false, &mut rand);
            let mut r = before;
            draws.push((0..5).find(|_| {
                let hit = r.x == rand.x;
                r.draw();
                hit
            }));
        }
        let first = draws.iter().position(|d| *d == Some(2)).unwrap();
        assert!((59..=60).contains(&first), "{first}");
        assert!(draws[first..].iter().all(|d| *d == Some(2)));
    }

    #[test]
    fn a_rider_behind_gets_a_head_check() {
        let mut g = Glance { timer: 1.0, ..Glance::default() };
        let mut rows = [Row::default(); 6];
        rows[1] = Row { used: true, distance: 500.0, bearing: PI, ..Row::default() };
        let mut rand = crate::rand::Rand::default();
        let started = g.step(&mut rows, Looker { heading: Vec3::X, stance: false, style: 1 }, 0, false, &mut rand);
        assert!(started.is_some_and(|s| (s.id == 0x13C || s.id == 0x13D) && s.mask == crate::pose::BoneMask::Head), "{started:?}");
    }
}
