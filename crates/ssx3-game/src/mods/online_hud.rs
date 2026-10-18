//! The `online` mod's things on screen, in the game's own UI
//! (`docs/online.md`, *On screen*; `ssx3_hud::online_ui` draws them): the
//! online panel (top right: the room, who is connected, where, each
//! one's round trip; in a race together its slots and rollbacks), one
//! line at the top left over a game screen, the shared results in the
//! middle, the notes ("Bob joined", "the signalling server was lost…") in
//! the song box's look sliding in at the left, an invitation as the game's
//! confirm popup, and the name tags over the other players' riders. The
//! mod's systems fill [`OnlineHud`] each frame; the HUD's draw
//! (`crate::ui::hud`) draws it with the game's own quads, in the 640 × 480
//! space with the HUD's scaling and the `fill-window`/`ultrawide-hud`
//! sides. Nothing with the mod off (no [`OnlineHud`] filled).

use bevy::prelude::*;
use ssx3_hud::draw::FontId;
use ssx3_hud::online_ui::{self, LAYER, Line, Note, Prompt};
use ssx3_hud::popup::Desc;
use ssx3_hud::ui::{self, Ctx, Item};
use ssx3_hud::{Assets, Quad};

/// How long a note shows (s): the song box's 8 s less a little, longer
/// for a long one, at most 10.
pub(crate) fn hold_for(text: &str) -> f32 {
    (6.0 + text.chars().count().saturating_sub(40) as f32 * 0.05).min(10.0)
}

/// The one line's layer: over the side bars (`crate::ui::hud`'s 40), under
/// a cinematic's movie (49).
const LINE_LAYER: i32 = 45;

/// The popup's lowest layer: over the notes and the panel (`LAYER`, its
/// words 2 up).
const POPUP_LAYER: i32 = LAYER + 3;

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
    /// The shared results in the middle (none: not shown).
    pub results: Vec<Line>,
    /// Statuses shown while they apply (as notes that stay).
    pub status: Vec<String>,
    /// The invitation's popup wanted (none: not up).
    pub ask: Option<Desc>,
    /// The name tags.
    pub tags: Vec<Tag>,
    /// A click this frame in the 640 × 480 space (for the popup).
    pub click: Option<[f32; 2]>,
    /// The popup's button clicked: true Yes, false No.
    pub clicked: Option<bool>,
    /// The notes: words, when they came and when they began to show (s,
    /// real time: a note waits while a game screen is up), how long.
    notes: Vec<Pending>,
    /// The statuses as they began (they slide in once).
    status_since: Vec<(String, f64)>,
    prompt: Prompt,
    /// Time not yet ticked into the popup (s), at 60 ticks a second.
    behind: f32,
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

    /// The popup answered: its sound (`OVUISound` 2 chosen, 3 back) on
    /// the next draw.
    pub(crate) fn answered(&mut self, yes: bool) {
        self.sound = Some(if yes { 2 } else { 3 });
    }

    /// Whether the popup is up.
    pub(crate) fn popup_up(&self) -> bool {
        self.prompt.up()
    }
}

/// The time the notes go by (real, s), each frame.
pub(crate) fn clock(time: Res<Time<Real>>, hud: Option<ResMut<OnlineHud>>) {
    let Some(mut hud) = hud else { return };
    let dt = time.delta_secs().min(0.1);
    hud.now = time.elapsed_secs_f64();
    hud.behind = (hud.behind + dt).min(0.25);
}

/// What the HUD's draw adds for the mod (`crate::ui::hud`'s draw), the
/// HUD hidden or not: `hide` (an overlay's screen hides the HUD), `shift`
/// an element's sideways shift by its anchor (the `fill-window` mod's
/// sides). The popup ticked here at 60 a second (its screen needs the
/// UI's assets); its sound pushed to `sounds`.
pub(crate) fn draw(o: &mut OnlineHud, a: &Assets, ctx: &Ctx, hide: bool, shift: &dyn Fn(f32) -> f32, sounds: &mut Vec<u32>, items: &mut Vec<Item>) {
    let now = o.now;
    sounds.extend(o.sound.take());
    // The popup: grown in as the game's, ticked at 60 a second.
    while o.behind >= 1.0 / 60.0 {
        o.behind -= 1.0 / 60.0;
        if o.prompt.tick(ctx, o.ask.as_ref()) {
            sounds.push(6);
        }
    }
    if o.ask.is_none() && o.prompt.up() {
        o.prompt.tick(ctx, None);
    }
    if let Some(p) = o.click.take()
        && let Some(b) = o.prompt.button_at(ctx, p)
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
    if let Some(line) = &o.line {
        // Over a game screen: one line at the top left, clear of its frame.
        // (Over the letterbox's bars too, `crate::ui::hud`'s 40, under a
        // cinematic's movie.)
        quads.extend(online_ui::text(a, FontId::Fe, line, [12.0, 6.0], 0.6, online_ui::WHITE, 31, 12.0).into_iter().map(|mut q| {
            q.pos[0] += shift(12.0);
            q.layer += LINE_LAYER - 31;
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
        if !o.panel.is_empty() {
            let lines: Vec<Line> = o.panel.iter().chain(&o.lobby).cloned().collect();
            let (q, _) = online_ui::panel(a, &lines, [532.0, 104.0], [1, -1], 300.0, 0.85, 1.0, LAYER);
            quads.extend(q.into_iter().map(|mut q| {
                q.pos[0] += shift(532.0);
                q
            }));
        }
    }
    // The shared results in the middle.
    if !o.results.is_empty() && o.line.is_none() {
        let (q, _) = online_ui::panel(a, &o.results, [320.0, 230.0], [0, 0], 380.0, 1.0, 1.0, LAYER);
        quads.extend(q);
    }
    items.extend(quads.into_iter().map(Item::Quad));
    // The popup over it all (its layers above the HUD's and the notes').
    if o.prompt.up() {
        let mut out = ui::Output::default();
        o.prompt.draw(ctx, &mut out);
        // Its layers kept in their order, from just over the notes' up to
        // under the side bars (`crate::ui::hud`'s 40).
        let layer = |i: &Item| match i {
            Item::Quad(q) => q.layer,
            Item::Prim(p) => p.layer,
        };
        let low = out.items.iter().map(layer).min().unwrap_or(0);
        // No's button glyph, as the game's cross by the highlighted Yes:
        // Circle (the keyboard's Backspace) answers no.
        if let [_, Some(b)] = o.prompt.buttons(ctx) {
            let top = out.items.iter().map(layer).max().unwrap_or(0);
            out.items.extend(online_ui::glyph_text(a, "@circle", [b[0] - 4.0, (b[1] + b[3]) * 0.5], 0.85, online_ui::WHITE, [1, 0], top, ssx3_hud::draw::CENTRE).into_iter().map(Item::Quad));
        }
        for mut i in out.items {
            let l = (POPUP_LAYER + layer(&i) - low).min(39);
            match &mut i {
                Item::Quad(q) => q.layer = l,
                Item::Prim(p) => p.layer = l,
            }
            items.push(i);
        }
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
