//! The `online` mod's things on screen, in the game's own UI
//! (`docs/online.md`, *On screen*; `ssx3_hud::online_ui` draws them): the
//! online panel (top right: the room, who is connected, where, each
//! one's round trip; in a race together its slots and rollbacks), one
//! line at the top left over a game screen, the shared results in the
//! middle, the notes ("Bob joined", "the signalling server was lost…") in
//! the song box's look sliding in at the left, an invitation as a compact
//! toast at the top (answered with Select + Cross or Select + Circle, so
//! the riding buttons stay the rider's), and the name tags over the other players' riders. The
//! mod's systems fill [`OnlineHud`] each frame; the HUD's draw
//! (`crate::ui::hud`) draws it with the game's own quads, in the 640 × 480
//! space with the HUD's scaling and the `fill-window`/`ultrawide-hud`
//! sides. Nothing with the mod off (no [`OnlineHud`] filled).

use bevy::prelude::*;
use ssx3_hud::online_ui::{self, LAYER, Line, Note, Toast};
use ssx3_hud::ui::{Ctx, Item};
use ssx3_hud::{Assets, Quad};

/// How long a note shows (s): the song box's 8 s less a little, longer
/// for a long one, at most 10.
pub(crate) fn hold_for(text: &str) -> f32 {
    (6.0 + text.chars().count().saturating_sub(40) as f32 * 0.05).min(10.0)
}

/// The one line's layer: over the side bars (`crate::ui::hud`'s 40), under
/// a cinematic's movie (49).
const LINE_LAYER: i32 = 45;

/// The toast's layer: its ground just over the notes' and the panel's
/// (`LAYER`), its words at 31 (the HUD's quads past 31 aren't seen); the
/// online panel, which it would cover, isn't drawn while it's up.
const TOAST_LAYER: i32 = LAYER + 1;

/// The toast's top in the 640 × 480 space: under the timer at the top
/// middle, clear of the rider.
const TOAST_TOP: f32 = 58.0;

/// The answers' words on the toast: a pad's (Select held with Cross or
/// Circle), then the keyboard's.
pub(crate) const YES: &str = "SELECT + @x Join";
pub(crate) const NO: &str = "SELECT + @circle No";

/// A note to show: its words, when it came, when it began to show, how
/// long it shows.
#[derive(Debug, Clone)]
struct Pending {
    text: String,
    came: f64,
    shown: Option<f64>,
    hold: f32,
}

/// A note not yet shown (a game screen up all along) is let go after this
/// long (s).
const WAIT_MOST: f64 = 30.0;

/// Notes shown at once at most (the oldest go first).
const NOTES_MOST: usize = 3;

/// A name tag to draw: the name, its foot in the 640 × 480 space, its size
/// (1 at its nearest), its colour and how much of it shows.
#[derive(Debug, Clone)]
pub(crate) struct Tag {
    pub name: String,
    pub at: [f32; 2],
    pub scale: f32,
    pub argb: [f32; 4],
    pub alpha: f32,
}

/// What the mod shows this frame, and the popup's and the notes' state.
#[derive(Resource, Default)]
pub(crate) struct OnlineHud {
    /// The online panel's lines (its title first), none hidden (7).
    pub panel: Vec<Line>,
    /// The lobby's lines added under it (a round starting, a race
    /// together's state).
    pub lobby: Vec<Line>,
    /// Over a game screen: the one line at the top left instead.
    pub line: Option<String>,
    /// The shared results (none: not shown): in the middle, or over a
    /// game screen ([`OnlineHud::screen`]) at the top left.
    pub results: Vec<Line>,
    /// A game screen is up (the results' place).
    pub screen: bool,
    /// Statuses shown while they apply (as notes that stay).
    pub status: Vec<String>,
    /// The invitation's toast wanted: its lines and the share of its
    /// countdown left (none: not up).
    pub ask: Option<(Vec<String>, f32)>,
    /// The name tags.
    pub tags: Vec<Tag>,
    /// A click this frame in the 640 × 480 space (for the toast).
    pub click: Option<[f32; 2]>,
    /// The toast's answer clicked: true Yes, false No.
    pub clicked: Option<bool>,
    /// The notes: words, when they came and when they began to show (s,
    /// real time: a note waits while a game screen is up), how long.
    notes: Vec<Pending>,
    /// The statuses as they began (they slide in once).
    status_since: Vec<(String, f64)>,
    /// Since when the toast shows (s), and its answers' boxes as drawn.
    toast_since: Option<f64>,
    toast_boxes: [[f32; 4]; 2],
    now: f64,
    /// A sound to play on the next draw.
    sound: Option<u32>,
}

impl OnlineHud {
    /// A note to show for a while.
    pub(crate) fn note(&mut self, text: impl Into<String>) {
        let text = text.into();
        if self.notes.iter().any(|n| n.text == text && self.now - n.came < 1.0) {
            return;
        }
        let hold = hold_for(&text);
        self.notes.push(Pending { text, came: self.now, shown: None, hold });
        if self.notes.len() > NOTES_MOST {
            self.notes.remove(0);
        }
    }

    /// The invitation answered: the menus' sound (`OVUISound` 2 chosen,
    /// 3 back) on the next draw.
    pub(crate) fn answered(&mut self, yes: bool) {
        self.sound = Some(if yes { 2 } else { 3 });
    }

    /// Whether the invitation's toast is up.
    pub(crate) fn popup_up(&self) -> bool {
        self.toast_since.is_some()
    }
}

/// The time the notes go by (real, s), each frame.
pub(crate) fn clock(time: Res<Time<Real>>, hud: Option<ResMut<OnlineHud>>) {
    let Some(mut hud) = hud else { return };
    hud.now = time.elapsed_secs_f64();
}

/// What the HUD's draw adds for the mod (`crate::ui::hud`'s draw), the
/// HUD hidden or not: `hide` (an overlay's screen hides the HUD), `shift`
/// an element's sideways shift by its anchor (the `fill-window` mod's
/// sides). The toast's opening sound (the popups', 6) pushed to `sounds`.
pub(crate) fn draw(o: &mut OnlineHud, a: &Assets, _ctx: &Ctx, hide: bool, shift: &dyn Fn(f32) -> f32, sounds: &mut Vec<u32>, items: &mut Vec<Item>) {
    let now = o.now;
    sounds.extend(o.sound.take());
    match (&o.ask, o.toast_since) {
        (Some(_), None) => {
            o.toast_since = Some(now);
            sounds.push(6);
        }
        (None, Some(_)) => o.toast_since = None,
        _ => {}
    }
    if let Some(p) = o.click.take()
        && o.toast_since.is_some()
        && let Some(b) = o.toast_boxes.iter().position(|b| p[0] >= b[0] - 6.0 && p[0] <= b[2] + 6.0 && p[1] >= b[1] - 4.0 && p[1] <= b[3] + 4.0)
    {
        o.clicked = Some(b == 0);
    }
    let mut quads: Vec<Quad> = Vec::new();
    // The name tags, under everything else.
    for t in &o.tags {
        quads.extend(online_ui::tag(a, &t.name, t.at, t.scale, t.argb, t.alpha, LAYER - 4));
    }
    o.notes.retain(|n| n.shown.map_or(now - n.came < WAIT_MOST, |t| ((now - t) as f32) < n.hold));
    o.status_since.retain(|(s, _)| o.status.contains(s));
    for s in &o.status {
        if !o.status_since.iter().any(|(t, _)| t == s) {
            o.status_since.push((s.clone(), now));
        }
    }
    let corner = o.screen && !o.results.is_empty();
    if let Some(line) = o.line.as_ref().filter(|_| o.results.is_empty() || corner) {
        // Over a game screen: one line at the top left, clear of its frame.
        // (Over the letterbox's bars too, `crate::ui::hud`'s 40, under a
        // cinematic's movie.)
        // The shared results, once in, as their panel at the top left
        // instead (a score event's finish and results screens stay up
        // until the free ride: the middle is theirs), scaled down; the line
        // otherwise, wrapped within the screen.
        let (lines, ground, scale) = if o.results.is_empty() { (vec![Line::new(line.clone(), online_ui::WHITE)], 0.0, 1.0) } else { (o.results.clone(), 1.0, 0.8) };
        let lines: Vec<Line> = lines.into_iter().map(|l| l.scaled(scale)).collect();
        let at = if ground > 0.0 { [6.0, 6.0] } else { [-8.0, -8.0] };
        let (q, _) = online_ui::panel(a, &lines, at, [-1, -1], 560.0, ground, 1.0, LINE_LAYER - 2);
        quads.extend(q.into_iter().map(|mut q| {
            q.pos[0] += shift(12.0);
            q
        }));
    } else if !hide {
        // The notes (statuses first, then the news, the newest last), up from
        // above the speed at the bottom left.
        let mut notes: Vec<Note> = o.status_since.iter().map(|(s, since)| Note { text: s.clone(), t: (now - since) as f32, hold: None }).collect();
        for n in &mut o.notes {
            let t = *n.shown.get_or_insert(now);
            notes.push(Note { text: n.text.clone(), t: (now - t) as f32, hold: Some(n.hold) });
        }
        quads.extend(online_ui::notes(a, &notes, 20.0, 402.0, LAYER).into_iter().map(|mut q| {
            q.pos[0] += shift(20.0);
            q
        }));
        // The online panel: top right, under the score and the Uber
        // letters, left of the meter.
        if !o.panel.is_empty() && o.toast_since.is_none() {
            let lines: Vec<Line> = o.panel.iter().chain(&o.lobby).cloned().collect();
            let (q, _) = online_ui::panel(a, &lines, [532.0, 104.0], [1, -1], 300.0, 0.85, 1.0, LAYER);
            quads.extend(q.into_iter().map(|mut q| {
                q.pos[0] += shift(532.0);
                q
            }));
        }
    }
    // The shared results in the middle.
    if !o.results.is_empty() && !corner {
        let (q, _) = online_ui::panel(a, &o.results, [320.0, 230.0], [0, 0], 380.0, 1.0, 1.0, LAYER);
        quads.extend(q);
    }
    items.extend(quads.into_iter().map(Item::Quad));
    // The invitation's toast over the rest, at the top middle.
    if let (Some((lines, left)), Some(since)) = (&o.ask, o.toast_since) {
        let t = Toast { lines, yes: YES, no: NO, left: *left, t: (now - since) as f32 };
        let (q, boxes) = online_ui::toast(a, &t, 320.0, TOAST_TOP, TOAST_LAYER);
        o.toast_boxes = boxes;
        items.extend(q.into_iter().map(Item::Quad));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_shows_for_a_while_and_a_burst_keeps_the_newest() {
        let mut o = OnlineHud::default();
        o.note("Bob joined");
        o.note("Bob joined");
        assert_eq!(o.notes.len(), 1, "the same words at once: one note");
        for n in ["a", "b", "c"] {
            o.note(n);
        }
        assert_eq!(o.notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(hold_for("Bob joined"), 6.0);
        assert!(hold_for(&"x".repeat(200)) == 10.0);
    }
}
