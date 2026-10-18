//! The `online` mod's lobby on the event select's map (`docs/online.md`,
//! *The online map*): not the game's. The transport map (the map in mode 2,
//! `crate::eventselect`) opened from free ride's pause menu (an added
//! **Online Map** item) or by a key, with every player of the room marked
//! where it is: on the mountain at its peak (the map's own `you are here`
//! marks' places), on a peak's picture along the course it is on (the path
//! the map lights for that event, at the player's progress down it). The
//! events other players have started and still wait for answers to are
//! marked too, joinable. A marker is a copy of the map's `you are here`
//! mark (its dot, its plate, its words in the map's font).
//!
//! The game's side (`ssx3-game`'s `mods::online_map`) fills
//! [`OnlineMap::markers`] each frame and takes [`OnlineMap::asks`]; with the
//! mod off `Overlays::online_map` is none and the map and the pause menu
//! are the game's.
//!
//! Pad: L1 and R1 step through the markers, Cross on one asks (drop near
//! a player, join an event), Circle or a direction lets it go; the map's
//! own menus as ever (an event chosen there starts it for us, or joins a
//! player's who started it). Mouse: a click on a marker asks the same, on
//! a menu's item or the popup's Yes and No chooses it.

use crate::eventselect::{self, Entry, Globals};
use crate::ui::{self, Ctx, Data, Screen};

/// The pause menu's option the mod adds to free ride's menu (3): after the
/// game's 13 (`overlay`'s label tables run to 13).
pub const OPTION: u32 = 14;
/// Its words and help line (not the game's strings: none says this).
pub const LABEL: &str = "Online Map";
pub const HELP: &str = "Who's where: join them, drop near them";
/// Free ride's pause menu with the item added has eight items in the
/// game's art for seven: they go this far apart (px) rather than 40.
pub const PAUSE_GAP: f32 = 34.5;

/// The game's mark on the map the markers are copies of.
const TEMPLATE: &str = "P1you are here";
/// Markers at one place stacked this far apart (pixels of the 640 × 480
/// space).
const STACK: f32 = 22.0;
/// The plate's height and its words' margin.
const PLATE_H: f32 = 18.0;
const MARGIN: f32 = 8.0;

/// What a marker marks.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// Us (the map's own `you are here`, in the room's words).
    You,
    /// Another player; dropping near it allowed, or why not.
    Player { drop: Result<(), String> },
    /// An event a player started: `open` while its invitation's countdown
    /// runs (joinable), else under way.
    Event { event: u8, open: bool },
}

/// A marker: whose (the player's peer id), its name, the words on its
/// plate, where (the events table's index of its location, its progress
/// down the course from 0 to 1 when known).
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub key: u128,
    pub name: String,
    pub label: String,
    pub place: u8,
    pub progress: Option<f32>,
    pub what: What,
}

impl Marker {
    /// Who it is across frames (the game makes the list anew each one).
    pub fn id(&self) -> (u128, bool) {
        (self.key, matches!(self.what, What::Event { .. }))
    }

    /// What Cross (or a click) on it does: the popup's question, or why
    /// not.
    pub fn question(&self) -> Result<String, String> {
        match &self.what {
            What::You => Err("that's you".into()),
            What::Player { drop: Ok(()) } => Ok(format!("Drop near {}?", self.name)),
            What::Player { drop: Err(why) } => Err(why.clone()),
            What::Event { event, open: true } => Ok(format!("Join {}'s {}?", self.name, eventselect::event_name(*event))),
            What::Event { event, open: false } => Err(format!("{}'s {} is under way", self.name, eventselect::event_name(*event))),
        }
    }

    /// The popup's Yes on it.
    fn ask(&self) -> Option<Ask> {
        match self.what {
            What::Player { drop: Ok(()) } => Some(Ask::Drop(self.key)),
            What::Event { open: true, .. } => Some(Ask::Join(self.key)),
            _ => None,
        }
    }
}

/// What the map asks of the mod.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ask {
    /// Drop near this player.
    Drop(u128),
    /// Join this player's event (its invitation answered yes).
    Join(u128),
    /// The event chosen on the map, travelled to by the game's transport
    /// (asked alongside): entered as riding into its start would.
    Enter(Entry),
}

/// What an input did to the markers.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// The popup asked about the marker (its question).
    Popup(String),
    /// Refused (why).
    Refused(String),
}

/// The online map's state ([module docs](self)).
#[derive(Debug, Clone, Default)]
pub struct OnlineMap {
    /// Every marker, from the game each frame.
    pub markers: Vec<Marker>,
    /// The map is up as the online map (opened by the pause menu's item or
    /// the key), and whether by the key (no pause menu under it: closing
    /// it resumes the game).
    pub open: bool,
    pub by_key: bool,
    /// The marker focused (L1, R1, the mouse), and the one the popup asks
    /// about.
    pub focus: Option<(u128, bool)>,
    pub popup: Option<(u128, bool)>,
    /// The asks, for the game to take.
    pub asks: Vec<Ask>,
    /// A mouse click this tick (the 640 × 480 space), from the game.
    pub click: Option<[f32; 2]>,
    /// What to tell the player (a refusal), for the game to take.
    pub said: Vec<String>,
    /// The popup's question in the room's words, and the words it shows
    /// (written when they differ).
    pub(crate) worded: Option<String>,
    pub(crate) shown: Option<String>,
    /// The markers' copies on the map's screen, and each marker's box this
    /// frame (by marker), for the mouse and L1/R1.
    clones: Vec<usize>,
    boxes: Vec<Option<[f32; 4]>>,
}

/// Where an events-table place is drawn: its peak, the path the map lights
/// for it, and the progress along it when none is known (the start).
/// The stations (no path of their own) on their peak's back-country
/// course: a base station at its foot, the others at its top.
pub fn place(place: u8) -> Option<(usize, &'static str, f32)> {
    let peak = usize::from(eventselect::EVENTS.get(usize::from(place))?.2);
    if let Some(e) = eventselect::FREERIDE.iter().flatten().chain(eventselect::RACE.iter().flatten()).chain(eventselect::FREESTYLE.iter().flatten()).find(|e| e.event == place && !e.path.is_empty()) {
        return Some((peak, e.path, 0.0));
    }
    let back = ["abc1path", "dbc2path", "ebc3path"][peak.min(2)];
    match place {
        17 | 18 => Some((peak, back, 1.0)),
        19..=21 => Some((peak, back, 0.0)),
        _ => None,
    }
}

/// A point `f` (0–1) along a polyline by its length.
fn along(pts: &[[f32; 2]], f: f32) -> [f32; 2] {
    let len = |a: [f32; 2], b: [f32; 2]| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    let total: f32 = pts.windows(2).map(|w| len(w[0], w[1])).sum();
    let mut left = f.clamp(0.0, 1.0) * total;
    for w in pts.windows(2) {
        let d = len(w[0], w[1]);
        if left <= d && d > 0.0 {
            let t = left / d;
            return [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
        }
        left -= d;
    }
    pts.last().copied().unwrap_or([0.0; 2])
}

/// A point `f` (0–1) down a course's path as the map draws it: an outline
/// down one side from the start (its first point, the top) to the far end
/// (the point farthest from the first) and back up the other; the middle
/// of the two sides at that fraction of each.
pub fn down_path(outline: &[[f32; 2]], f: f32) -> Option<[f32; 2]> {
    let first = *outline.first()?;
    let far = outline.iter().enumerate().max_by(|a, b| {
        let d = |p: &[f32; 2]| (p[0] - first[0]).powi(2) + (p[1] - first[1]).powi(2);
        d(a.1).total_cmp(&d(b.1))
    })?;
    let one: Vec<[f32; 2]> = outline[..=far.0].to_vec();
    let mut other: Vec<[f32; 2]> = outline[far.0..].to_vec();
    other.reverse();
    if other.len() < 2 {
        return Some(along(&one, f));
    }
    let (a, b) = (along(&one, f), along(&other, f));
    Some([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5])
}

/// Where a marker goes on the map's screen at its level, if it shows
/// there: on the mountain (level 0) at its peak's `you are here` mark; on
/// a peak (levels 1 and 2) of its own, down its course.
fn anchor(s: &Screen, g: &Globals, m: &Marker) -> Option<[f32; 2]> {
    let (peak, path, start) = place(m.place)?;
    match g.level {
        0 => {
            let k = s.find_name(&format!("P{}you are here", peak + 1))?;
            let w = s.world_pos(k);
            Some([w[0], w[1]])
        }
        1 | 2 if peak == g.peak as usize => {
            let k = s.find_name(path)?;
            let e = &s.elements[k];
            let Data::Vector(v) = &e.data else { return None };
            let w = s.world_pos(k);
            let pts: Vec<[f32; 2]> = v.points.iter().map(|p| [p[0] * e.scale[0] + w[0], p[1] * e.scale[1] + w[1]]).collect();
            down_path(&pts, m.progress.unwrap_or(start))
        }
        _ => None,
    }
}

impl OnlineMap {
    /// The marker of an event of ours to join: a player's open invitation
    /// to `event`.
    pub fn joinable(&self, event: u8) -> Option<&Marker> {
        self.markers.iter().find(|m| m.what == What::Event { event, open: true })
    }

    fn marker(&self, id: (u128, bool)) -> Option<&Marker> {
        self.markers.iter().find(|m| m.id() == id)
    }

    /// The map put away: its focus and popup gone.
    pub fn closed(&mut self) {
        self.open = false;
        self.focus = None;
        self.popup = None;
        self.worded = None;
        self.shown = None;
        self.click = None;
        self.clones.clear();
        self.boxes.clear();
    }

    /// The input on the markers, before the map's menus take it (`popup`:
    /// a confirm popup up, ours or the map's, which takes it all): L1 and
    /// R1 step through the markers shown; a marker focused takes Cross
    /// (asking) and Circle or Triangle (let go), a direction lets it go
    /// and moves the menu; a click on a marker asks. What it took is taken
    /// out of `input`.
    pub fn input(&mut self, input: &mut ui::Input, popup: bool) -> Option<Act> {
        if popup {
            return None;
        }
        if let Some(p) = self.click
            && let Some(i) = self.boxes.iter().position(|b| b.is_some_and(|b| p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]))
        {
            self.click = None;
            self.focus = Some(self.markers[i].id());
            return Some(self.act(i));
        }
        let shown: Vec<usize> = (0..self.markers.len()).filter(|&i| self.boxes.get(i).is_some_and(Option::is_some)).collect();
        if (input.r1 || input.l1) && !shown.is_empty() {
            let at = self.focus.and_then(|f| shown.iter().position(|&i| self.markers[i].id() == f));
            let n = shown.len();
            let next = match (at, input.r1) {
                (None, true) => 0,
                (None, false) => n - 1,
                (Some(a), true) => (a + 1) % n,
                (Some(a), false) => (a + n - 1) % n,
            };
            self.focus = Some(self.markers[shown[next]].id());
            (input.r1, input.l1) = (false, false);
            input.cam = ui::Cam::default();
            return None;
        }
        let focused = self.focus.and_then(|f| self.markers.iter().position(|m| m.id() == f));
        // (A marker focused but not shown at this level keeps its focus
        // and takes nothing.)
        let i = focused.filter(|i| shown.contains(i))?;
        if input.next {
            input.next = false;
            return Some(self.act(i));
        }
        if input.misc || input.previous {
            (input.misc, input.previous) = (false, false);
            self.focus = None;
        } else if input.dirs.iter().any(|&d| d) {
            self.focus = None;
        }
        None
    }

    fn act(&mut self, i: usize) -> Act {
        let m = &self.markers[i];
        match m.question() {
            Ok(q) => {
                self.popup = Some(m.id());
                Act::Popup(q)
            }
            Err(why) => {
                self.said.push(why.clone());
                Act::Refused(why)
            }
        }
    }

    /// Our popup's answer: Yes asks of the mod (true: the map is done with).
    pub fn answer(&mut self, yes: bool) -> bool {
        let Some(id) = self.popup.take() else { return false };
        if !yes {
            return false;
        }
        match self.marker(id).and_then(Marker::ask) {
            Some(a) => {
                self.asks.push(a);
                true
            }
            None => false,
        }
    }

    /// The map's own popup about `en` (an event chosen on it): its question
    /// as the room's (join the player who started it, or start it).
    pub fn entry_question(&self, en: &Entry) -> Option<String> {
        if en.kind > 3 {
            return None;
        }
        let name = eventselect::event_name(en.event);
        Some(match self.joinable(en.event) {
            Some(m) => format!("Join {}'s {name}?", m.name),
            None => format!("Start {name}? (the room is invited)"),
        })
    }

    /// The map's own popup's Yes on `en`: a player's open invitation to it
    /// joined (true: no transport), else the event entered after the
    /// game's transport (false: the transport goes on).
    pub fn entry_chosen(&mut self, en: Entry) -> bool {
        if en.kind > 3 {
            return false;
        }
        match self.joinable(en.event).map(|m| m.key) {
            Some(k) => {
                self.asks.push(Ask::Join(k));
                true
            }
            None => {
                self.asks.push(Ask::Enter(en));
                false
            }
        }
    }

    /// The markers drawn on the map's screen at its level: a copy each of
    /// the map's `you are here` mark (made once), placed ([`anchor`],
    /// those at one place stacked), its plate sized to its words; the
    /// focused one lit; those not at this level hidden.
    pub fn sync(&mut self, ctx: &Ctx, s: &mut Screen, g: &Globals) {
        let Some(t) = s.find_name(TEMPLATE) else { return };
        while self.clones.len() < self.markers.len() {
            let c = s.clone_tree(t);
            self.clones.push(c);
        }
        self.boxes = vec![None; self.markers.len()];
        // The map's own mark's dot: ours.
        let mark = s.elements[t].children.iter().find_map(|&c| match &s.elements[c].data {
            Data::Icon(i) => Some(i.texture),
            _ => None,
        });
        let mark = mark.flatten();
        let area = map_area(ctx, s);
        let text_scale = s.elements[t].children.iter().find(|&&k| matches!(s.elements[k].data, Data::Text(_))).map_or([1.0; 3], |&k| s.elements[k].scale);
        let mut used: Vec<[f32; 2]> = Vec::new();
        for (i, &c) in self.clones.iter().enumerate() {
            let Some(m) = self.markers.get(i) else {
                s.set_drawn(c, false);
                continue;
            };
            let Some(mut a) = anchor(s, g, m) else {
                s.set_drawn(c, false);
                continue;
            };
            let n = used.iter().filter(|u| (u[0] - a[0]).abs() < 6.0 && (u[1] - a[1]).abs() < 6.0).count();
            used.push(a);
            // Stacked down, or up when that would leave the map.
            a[1] += n as f32 * STACK;
            if a[1] + 9.0 > area[3] {
                a[1] -= 2.0 * n as f32 * STACK;
            }
            a = [a[0].clamp(area[0] + 9.0, area[2] - 9.0), a[1].clamp(area[1] + 9.0, area[3] - 9.0)];
            let focused = self.focus == Some(m.id());
            s.elements[c].pos = [a[0], a[1], 0.0];
            s.set_drawn(c, true);
            let kids = s.elements[c].children.clone();
            // The words at the template's scale; narrowed to the room the
            // map leaves beside the dot when they don't fit either side.
            let room = (area[2] - a[0] - 9.0).max(a[0] - 9.0 - area[0]);
            let mut width = 0.0;
            for &k in &kids {
                if let Data::Text(_) = s.elements[k].data {
                    s.elements[k].scale = text_scale;
                    s.set_text_raw(k, &m.label);
                    width = s.text_size(ctx, k)[0] + 2.0 * MARGIN;
                    if width > room {
                        let f = ((room - 2.0 * MARGIN) / (width - 2.0 * MARGIN)).max(0.3);
                        s.elements[k].scale = [text_scale[0] * f, text_scale[1] * f, text_scale[2]];
                        width = s.text_size(ctx, k)[0] + 2.0 * MARGIN;
                    }
                }
            }
            // Its plate right of the dot, or left of it near the map's
            // right edge.
            let x0 = if a[0] + 9.0 + width <= area[2] { 9.0 } else { -9.0 - width };
            for &k in &kids {
                s.set_drawn(k, true);
                match &mut s.elements[k].data {
                    Data::Text(_) => {
                        s.elements[k].pos = [x0 + width * 0.5, 0.0, 0.0];
                        s.elements[k].argb = [1.0, 0.0, 0.0, 0.0];
                    }
                    Data::Icon(icon) => {
                        icon.texture = match m.what {
                            What::You => mark,
                            What::Player { .. } => ctx.lui.texture("location").copied().or(mark),
                            What::Event { .. } => ctx.lui.texture("dot_visited").copied().or(mark),
                        };
                    }
                    Data::Vector(v) => {
                        v.points = vec![[0.0, 0.0, 0.0], [width, 0.0, 0.0], [width, PLATE_H, 0.0], [0.0, PLATE_H, 0.0]];
                        let colour = match (&m.what, focused) {
                            (_, true) => [255.0, 255.0, 222.0, 40.0],
                            (What::You, _) => [200.0, 175.0, 215.0, 255.0],
                            (What::Player { .. }, _) => [155.0, 255.0, 255.0, 255.0],
                            (What::Event { open: true, .. }, _) => [220.0, 227.0, 132.0, 60.0],
                            (What::Event { open: false, .. }, _) => [155.0, 170.0, 170.0, 170.0],
                        };
                        v.colours = vec![colour; 4];
                        s.elements[k].pos = [x0, -9.0, 0.0];
                    }
                    _ => {}
                }
            }
            self.boxes[i] = Some([a[0] + x0.min(-9.0), a[1] - 9.0, a[0] + (x0 + width).max(9.0), a[1] + 9.0]);
        }
    }
}

/// Where the markers may go: the map's picture (`MapPic`, its box), less
/// a margin; its usual place before it has one.
fn map_area(ctx: &Ctx, s: &mut Screen) -> [f32; 4] {
    const MARGIN: f32 = 4.0;
    let b = s.find_name("MapPic").map(|k| s.bounds(ctx, k)).filter(|b| b[2] - b[0] > 100.0 && b[3] - b[1] > 100.0);
    let b = b.unwrap_or(AREA);
    [b[0] + MARGIN, b[1] + MARGIN, b[2] - MARGIN, b[3] - MARGIN]
}

/// The map's picture as the transport's screen places it (`MapPic`).
const AREA: [f32; 4] = [262.0, 97.0, 607.0, 346.0];

/// A click (the 640 × 480 space) on a menu's item: the active menus'
/// items drawn, by their boxes; the menu and the item's place in it.
pub fn menu_item_at(ctx: &Ctx, s: &mut Screen, p: [f32; 2]) -> Option<(usize, u8)> {
    let menus: Vec<usize> = (0..s.elements.len()).filter(|&k| matches!(s.elements[k].data, Data::Menu(_)) && s.elements[k].is(ui::flag::ACTIVE) && s.elements[k].is(ui::flag::VISIBLE)).collect();
    for menu in menus {
        let Data::Menu(m) = &s.elements[menu].data else { continue };
        let first = m.first;
        let items = s.elements[menu].children.clone();
        for (i, k) in items.into_iter().enumerate() {
            if s.elements[k].is(ui::flag::SKIP) || !s.elements[k].is(ui::flag::VISIBLE) {
                continue;
            }
            let b = s.bounds(ctx, k);
            if p[0] >= b[0] - 4.0 && p[0] <= b[2] + 4.0 && p[1] >= b[1] - 3.0 && p[1] <= b[3] + 3.0 {
                return Some((menu, first + i as u8));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(key: u128, place: u8, drop: Result<(), String>) -> Marker {
        Marker { key, name: format!("P{key}"), label: String::new(), place, progress: None, what: What::Player { drop } }
    }

    #[test]
    fn places_are_their_courses_and_stations_their_peaks() {
        assert_eq!(place(0), Some((0, "ara1path", 0.0)));
        assert_eq!(place(14), Some((0, "abc1path", 0.0)));
        assert_eq!(place(4), Some((2, "era5path", 0.0)));
        assert_eq!(place(17), Some((0, "abc1path", 1.0)));
        assert_eq!(place(21), Some((2, "ebc3path", 0.0)));
        assert_eq!(place(22), None);
    }

    #[test]
    fn down_a_path_is_between_its_sides() {
        // An outline down the left side to a tip and up the right.
        let outline = [[0.0, 0.0], [0.0, 100.0], [5.0, 105.0], [10.0, 100.0], [10.0, 0.0]];
        assert_eq!(down_path(&outline, 0.0), Some([5.0, 0.0]));
        let mid = down_path(&outline, 0.5).unwrap();
        assert!((mid[0] - 5.0).abs() < 1e-4 && (mid[1] - 53.535_534).abs() < 1e-3, "{mid:?}");
        assert_eq!(down_path(&outline, 1.0), Some([5.0, 105.0]));
    }

    #[test]
    fn markers_ask_by_what_they_are() {
        let ok = player(2, 0, Ok(()));
        assert_eq!(ok.question(), Ok("Drop near P2?".into()));
        assert_eq!(ok.ask(), Some(Ask::Drop(2)));
        let busy = player(3, 0, Err("P3 is in an event".into()));
        assert!(busy.question().is_err());
        let open = Marker { what: What::Event { event: 0, open: true }, ..player(4, 0, Ok(())) };
        assert_eq!(open.question(), Ok("Join P4's Snow Jam?".into()));
        assert_eq!(open.ask(), Some(Ask::Join(4)));
        let on = Marker { what: What::Event { event: 0, open: false }, ..player(4, 0, Ok(())) };
        assert_eq!(on.question(), Err("P4's Snow Jam is under way".into()));
        assert_eq!(Marker { what: What::You, ..player(1, 0, Ok(())) }.question(), Err("that's you".into()));
    }

    #[test]
    fn an_event_chosen_joins_an_open_invitation_or_starts_it() {
        let mut m = OnlineMap { markers: vec![Marker { what: What::Event { event: 0, open: true }, ..player(4, 0, Ok(())) }], ..OnlineMap::default() };
        let snow_jam = eventselect::RACE[0][0];
        assert_eq!(m.entry_question(&snow_jam), Some("Join P4's Snow Jam?".into()));
        assert!(m.entry_chosen(snow_jam));
        assert_eq!(m.asks, [Ask::Join(4)]);
        let metro = eventselect::RACE[0][1];
        assert_eq!(m.entry_question(&metro), Some("Start Metro-City? (the room is invited)".into()));
        assert!(!m.entry_chosen(metro));
        assert_eq!(m.asks[1], Ask::Enter(metro));
        // A free ride place is the transport's alone.
        assert_eq!(m.entry_question(&eventselect::FREERIDE[0][0]), None);
        assert!(!m.entry_chosen(eventselect::FREERIDE[0][0]));
        assert_eq!(m.asks.len(), 2);
    }

    /// On the retail map (skipped without the dump, `SSX3_EXTRACTED`): our
    /// career's peaks shut as the transport's map shuts them, the markers
    /// at their peaks on the mountain and down their courses on a peak, the
    /// others' hidden there.
    #[test]
    fn markers_on_the_retail_map_and_its_locks() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        if !root.join("SLES_516.97").is_file() {
            return;
        }
        let a = crate::Assets::load(&root).unwrap();
        let strings = ui::Strings(Vec::new());
        let ctx = Ctx { lui: &a.textures, strings: &strings, fonts: [&a.fefont, &a.hudfont] };
        let mut s = Screen::new(&ctx, &ctx.lui.screen("Map").unwrap());
        s.play(0, false);
        struct Quiet;
        impl ui::Owner for Quiet {
            fn element_event(&mut self, _: &Ctx, _: &mut Screen, _: usize, _: u32) {}
            fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
                0
            }
        }
        for _ in 0..120 {
            s.tick(&ctx, &mut Quiet);
        }
        let mut g = Globals { mode: 2, ..Globals::default() };
        let mut textures = crate::fe_async::AsyncTextures::default();
        let new = eventselect::Map::new(&ctx, &mut s, &mut g, &eventselect::Career::default(), &mut textures);
        assert_eq!(new.peaks, [true, false, false], "a new career's peaks 2 and 3 shut");
        let open = eventselect::Career { peak_locked: [false, false], ..eventselect::Career::default() };
        assert_eq!(eventselect::Map::new(&ctx, &mut s, &mut g, &open, &mut textures).peaks, [true; 3]);
        let mut m = OnlineMap { markers: vec![Marker { label: "Bob: free riding".into(), ..player(2, 0, Ok(())) }, Marker { label: "Cid: free riding".into(), ..player(3, 4, Ok(())) }], ..OnlineMap::default() };
        g.level = 0;
        m.sync(&ctx, &mut s, &g);
        let p1 = s.world_pos(s.find_name("P1you are here").unwrap());
        let b = m.boxes[0].unwrap();
        // At the mark (its dot there, its plate beside it), within the map.
        assert!(b[0] <= p1[0] - 9.0 && b[2] >= p1[0] + 9.0 && (b[1] + 9.0 - p1[1]).abs() < 1.0, "{b:?} {p1:?}");
        let area = map_area(&ctx, &mut s);
        assert!(m.boxes.iter().flatten().all(|b| b[0] >= area[0] && b[2] <= area[2] && b[1] >= area[1] && b[3] <= area[3]), "{:?} within {area:?}", m.boxes);
        assert!(m.boxes[1].is_some(), "Cid on peak 3's mark");
        // Peak 1's picture: Bob at Snow Jam's start, Cid (peak 3) not shown.
        (g.level, g.peak) = (1, 0);
        m.markers[0].progress = Some(0.0);
        m.sync(&ctx, &mut s, &g);
        assert!(m.boxes[1].is_none());
        let start = m.boxes[0].unwrap();
        m.markers[0].progress = Some(1.0);
        m.sync(&ctx, &mut s, &g);
        let end = m.boxes[0].unwrap();
        assert!(end[1] > start[1] + 50.0, "down the course: {start:?} {end:?}");
    }

    #[test]
    fn l1_r1_step_the_markers_shown_and_cross_asks() {
        let mut m = OnlineMap { markers: vec![player(2, 0, Ok(())), player(3, 0, Err("busy".into())), player(5, 4, Ok(()))], ..OnlineMap::default() };
        m.boxes = vec![Some([0.0, 0.0, 10.0, 10.0]), Some([0.0, 20.0, 10.0, 30.0]), None];
        let mut i = ui::Input { r1: true, ..ui::Input::default() };
        assert_eq!(m.input(&mut i, false), None);
        assert!(!i.r1);
        assert_eq!(m.focus, Some((2, false)));
        let mut i = ui::Input { r1: true, ..ui::Input::default() };
        m.input(&mut i, false);
        assert_eq!(m.focus, Some((3, false)));
        // Round past the one not shown.
        let mut i = ui::Input { r1: true, ..ui::Input::default() };
        m.input(&mut i, false);
        assert_eq!(m.focus, Some((2, false)));
        let mut i = ui::Input { next: true, ..ui::Input::default() };
        assert_eq!(m.input(&mut i, false), Some(Act::Popup("Drop near P2?".into())));
        assert!(!i.next);
        assert!(m.answer(true));
        assert_eq!(m.asks, [Ask::Drop(2)]);
        // A click on the busy one: refused, said.
        m.click = Some([5.0, 25.0]);
        let mut i = ui::Input::default();
        assert_eq!(m.input(&mut i, false), Some(Act::Refused("busy".into())));
        assert_eq!(m.said, ["busy"]);
        // A direction lets the focus go and moves the menu.
        let mut i = ui::Input { dirs: [false, true, false, false], ..ui::Input::default() };
        m.input(&mut i, false);
        assert_eq!(m.focus, None);
        assert!(i.dirs[1]);
    }
}
