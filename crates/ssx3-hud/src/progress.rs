//! The race's progress bar (HUD flag 0x40; `docs/code/ui.md`, *The
//! progress bar*): each rider's distance along the location's radar line
//! (`.ssb` kind 21) and its side of it, kept each tick (`0x20ED68`), and the
//! widget the bar is drawn in (`0x20EC60`). What it draws is in
//! [`crate::draw`] (`0x20EDE8`).

use crate::font::Metrics;
use crate::place::{self, place};
use ssx3_formats::hud_layout::Record;
use ssx3_formats::world::radar::Radar;

/// What the bar reads of a rider.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Racer {
    /// Its distance to the finish along its track path (`Rider+0x4D0`, cm).
    pub to_finish: f32,
    /// Its position, x and y (cm; the rider interface's `+0x2C`).
    pub pos: [f32; 2],
    /// A human player (`Rider+0x874`, the rider interface's `+0x44`).
    pub human: bool,
}

/// The riders the table holds (`0x4C85C8`, six records of 24 bytes).
pub const RIDERS: usize = 6;

/// A rider's record (`0x4C85C8` + 24 k).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Track {
    /// `+0x00`: just placed (the radar loaded, or `rider_place`): the next
    /// update takes its distance as it is instead of stepping toward it,
    /// and its eased side starts afresh.
    pub placed: bool,
    /// `+0x04`: the radar's node at or behind its distance.
    pub node: usize,
    /// `+0x08`: its distance along the radar (cm).
    pub done: f32,
    /// `+0x0C`: its side of the line at that node (cm, left positive).
    pub side: f32,
    /// `+0x10`, `+0x14`: its side less the view's rider's, eased as drawn,
    /// and whether that has been set.
    pub eased: f32,
    pub eased_set: bool,
}

/// The most a distance moves in a tick (`0x49D5C4`, cm), and a drawn side
/// (`0x49D588`), which is held within ±2000 cm.
const STEP: f32 = 138.8889;
const SIDE_STEP: f32 = 46.2963;
const SIDE_MAX: f32 = 2000.0;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    /// The location's radar (`gp−0x9A0`, its nodes `gp−0x99C`, its
    /// checkpoints `gp−0x998`), the last loaded.
    pub radar: Option<Radar>,
    pub riders: [Track; RIDERS],
    /// `gp−0x990`: set by a load, cleared by the next update; nothing is
    /// drawn while it's set.
    pub fresh: bool,
    /// The widget's `+0x34`: the view's rider when the bar last drew.
    pub last: usize,
}

impl Progress {
    /// A radar loaded (`0x210618`, then `0x210940`): every record cleared
    /// and placed.
    pub fn load(&mut self, radar: Radar) {
        self.radar = Some(radar);
        self.riders = [Track { placed: true, ..Track::default() }; RIDERS];
        self.fresh = true;
    }

    /// `rider_place` put rider `k` somewhere new (`0x2105F8`).
    pub fn place(&mut self, k: usize) {
        if let Some(t) = self.riders.get_mut(k) {
            t.placed = true;
        }
    }

    /// The end of each `hud_update` (`0x20ED68`): each rider's distance
    /// and side (`0x210660`), then its placed mark cleared.
    pub fn update(&mut self, racers: &[Racer]) {
        let Some(radar) = &self.radar else { return };
        for (k, r) in racers.iter().enumerate().take(RIDERS) {
            let t = &mut self.riders[k];
            // The radar's length less the distance to go, moving at most
            // a step a tick unless just placed.
            let mut d = radar.length - r.to_finish;
            if !t.placed {
                if STEP < d - t.done {
                    d = t.done + STEP;
                } else if d - t.done < -STEP {
                    d = t.done - STEP;
                }
            }
            let last = radar.nodes.len() - 1;
            if d <= 0.0 {
                (t.node, t.done) = (0, 0.0);
            } else if radar.nodes[last].along <= d {
                (t.node, t.done) = (last, radar.length);
            } else {
                // From the node it was at: forward past every node at or
                // behind it, then back to the last of those.
                let mut i = t.node;
                while radar.nodes[i].along <= d {
                    i += 1;
                }
                while d < radar.nodes[i].along && i > 0 {
                    i -= 1;
                }
                (t.node, t.done) = (i, d);
            }
            // Its side (`0x210868`): its offset from the node along the
            // node's normal.
            let n = &radar.nodes[t.node];
            t.side = (r.pos[1] - n.point[1]) * n.normal[1] + (r.pos[0] - n.point[0]) * n.normal[0];
            if t.placed {
                t.eased_set = false;
            }
            t.placed = false;
        }
        self.fresh = false;
    }

    /// The first part of the bar's draw (`0x20EDE8`): each rider's side less
    /// the view's rider's, within ±2000 cm, eased by at most 46.3 cm a draw
    /// (set outright the first time); a new view rider starts them afresh.
    /// The game draws once a tick, so this runs with the tick's update,
    /// whenever the bar is drawn.
    pub fn ease(&mut self, you: usize, count: usize) {
        let mine = self.riders[you].side;
        for k in 0..RIDERS {
            let t = &mut self.riders[k];
            if self.last != you {
                t.eased_set = false;
            }
            if k < count {
                let to = (t.side - mine).clamp(-SIDE_MAX, SIDE_MAX);
                t.eased = if !t.eased_set {
                    to
                } else if SIDE_STEP < to - t.eased {
                    t.eased + SIDE_STEP
                } else if to - t.eased < -SIDE_STEP {
                    t.eased - SIDE_STEP
                } else {
                    to
                };
                t.eased_set = true;
            }
        }
        // The draw's last act.
        self.last = you;
    }
}

/// The scale of the percent's font, which also sizes the widget
/// (`0x49D57C`, `0x49D594`).
pub const TEXT_SCALE: f32 = 0.6667;
/// Pixels a centimetre per pixel of the bar's length (`0x49D580`): the bar
/// spans 100 m.
const PER_CM: f32 = 0.0001;

/// The view's widget (`0x20EC60`, at the view's `+0x08`), from the
/// rectangle of layout record 52 (`hud_setup`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Widget {
    /// `+0x00`: where the percent is centred.
    pub text: [f32; 2],
    /// `+0x08`, `+0x0C`: the top of the arrow for a rider ahead, behind.
    pub ahead: f32,
    pub behind: f32,
    /// `+0x10`: the bar's centre.
    pub x: f32,
    /// `+0x14`, `+0x18`: the bar's top and bottom.
    pub top: f32,
    pub bottom: f32,
    /// `+0x1C`: pixels a centimetre.
    pub scale: f32,
}

impl Widget {
    /// The record's box placed by its alignment (its size × its scale), the
    /// percent's line (`fefont`'s line height × 0.6667) at its bottom, an
    /// arrow's height (`offup`'s 12) at each end, the bar between.
    pub fn new(r: &Record, fefont: &Metrics, arrow: f32) -> Widget {
        let size = place::size(r, None);
        let size = [size[0] * r.scale[0], size[1] * r.scale[1]];
        let [x, y] = place(place::pos(r), size, [1.0, 1.0], r.align, 0);
        let [w, h] = size;
        let line = fefont.line as f32 * TEXT_SCALE;
        let behind = y + h - line - arrow;
        Widget { text: [x + w * 0.5, y + h - line], ahead: y, behind, x: x + w * 0.5, top: y + arrow, bottom: behind, scale: (behind - y - arrow) * PER_CM }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::world::radar::Node;

    /// A straight radar along x, a node every 1000 cm.
    fn radar() -> Radar {
        let nodes = (0..=100).map(|i| Node { normal: [0.0, 1.0], point: [i as f32 * 1000.0, 0.0], along: i as f32 * 1000.0 }).collect();
        Radar { nodes, checkpoints: vec![(0, 0.0), (2, 100_000.0)], length: 100_000.0 }
    }

    #[test]
    fn distances_step_unless_placed() {
        let mut p = Progress::default();
        p.load(radar());
        assert!(p.fresh);
        let at = |to_finish: f32, y: f32| Racer { to_finish, pos: [0.0, y], human: false };
        // Placed: taken as it is.
        p.update(&[at(50_000.0, 30.0)]);
        assert!(!p.fresh);
        assert_eq!((p.riders[0].done, p.riders[0].node, p.riders[0].side), (50_000.0, 50, 30.0));
        // Then at most a step a tick.
        p.update(&[at(40_000.0, 0.0)]);
        assert_eq!(p.riders[0].done, 50_000.0 + STEP);
        assert_eq!(p.riders[0].node, 50);
        p.place(0);
        p.update(&[at(10_000.0, 0.0)]);
        assert_eq!((p.riders[0].done, p.riders[0].node), (90_000.0, 90));
        // Past either end: held there.
        p.place(0);
        p.update(&[at(-5.0, 0.0)]);
        assert_eq!((p.riders[0].done, p.riders[0].node), (100_000.0, 100));
    }

    #[test]
    fn sides_ease_against_yours() {
        let mut p = Progress::default();
        p.load(radar());
        p.update(&[Racer { to_finish: 50_000.0, pos: [0.0, 100.0], human: true }, Racer { to_finish: 50_000.0, pos: [0.0, -900.0], human: false }]);
        p.ease(0, 2);
        assert_eq!((p.riders[0].eased, p.riders[1].eased), (0.0, -1000.0));
        p.riders[1].side = 3000.0;
        p.ease(0, 2);
        assert_eq!(p.riders[1].eased, -1000.0 + SIDE_STEP);
    }
}
