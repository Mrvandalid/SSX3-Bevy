//! What the settings overlay shows and changes, apart from drawing it: its
//! tabs, their rows, each row's text and what a press does to the
//! settings (`crate::settings::Settings`). Plain logic, tested here.

use std::collections::BTreeSet;

use ssx3_mods::input_remap as remap;
use ssx3_mods::{Kind, Member, Mod, ModSet, Pack};

use super::Intent;
use crate::ui::debug::Item;
use crate::display::{Motion, RenderScale, WindowKind};
use crate::settings::SelectMode;
use crate::settings::Settings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Display,
    Mods,
    Debug,
    /// The overlay's own look: its colour and opacity.
    Overlay,
    /// The `online` mod: host, join, leave, the lobby, its options
    /// (`super::online_tab`).
    Online,
    /// Where the game's data is: the install verified, another image
    /// chosen (`super::game_tab`).
    Game,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Display, Tab::Mods, Tab::Online, Tab::Game, Tab::Debug, Tab::Overlay];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Display => "display",
            Tab::Mods => "mods",
            Tab::Debug => "debug",
            Tab::Overlay => "overlay",
            Tab::Online => "online",
            Tab::Game => "game",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Tab::Display => "Display",
            Tab::Mods => "Mods",
            Tab::Debug => "Debug",
            Tab::Overlay => "Overlay",
            Tab::Online => "Online",
            Tab::Game => "Game",
        }
    }

    pub fn from_name(name: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The tab `step` places on, wrapping.
    pub fn step(self, step: i32) -> Tab {
        let k = Tab::ALL.iter().position(|&t| t == self).unwrap_or(0) as i32;
        Tab::ALL[(k + step).rem_euclid(Tab::ALL.len() as i32) as usize]
    }
}

/// One line of a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Window,
    Size,
    Vsync,
    Cap,
    Scale,
    AuthenticRate,
    Motion,
    /// The mods' Select layer (`Settings::input`): its way and its timeout.
    SelectLayer,
    SelectTimeout,
    /// The overlay's own colour (`Settings::overlay`): hue, saturation,
    /// lightness, see-through opacity.
    OverlayHue,
    OverlaySaturation,
    OverlayLightness,
    OverlayOpacity,
    /// No mod at all: the game. The packs' column's first row.
    Original,
    /// A pack, or the mods in none, in the packs' column at a depth (0 a
    /// pack no other holds; a pack in a pack is one deeper, under it).
    Group(Group, u8),
    /// A mod in the mods' column, and the pack it comes through when the
    /// picked pack holds it by another (`None`: held itself).
    Mod(Mod, Option<Pack>),
    /// A mod's option (`Mod::options`, by place), in the settings' column.
    ModOption(Mod, usize),
    /// Every debug drawing off: the game's picture.
    NoDebug,
    Debug(Item),
    /// The Online tab's actions and news (its options are `ModOption`s).
    Online(super::online_tab::OnlineRow),
    /// The Game tab's rows.
    Game(super::game_tab::GameRow),
}

impl Row {
    /// The tab's rows; the mods tab's are its packs' column ([`columns`]
    /// gives all three).
    pub fn of(tab: Tab) -> Vec<Row> {
        match tab {
            Tab::Display => vec![
                Row::Window,
                Row::Size,
                Row::Vsync,
                Row::Cap,
                Row::Scale,
                Row::AuthenticRate,
                Row::Motion,
                Row::SelectLayer,
                Row::SelectTimeout,
            ],
            Tab::Mods => packs_column(Pack::members),
            Tab::Debug => std::iter::once(Row::NoDebug).chain(Item::ALL.map(Row::Debug)).collect(),
            Tab::Overlay => vec![Row::OverlayHue, Row::OverlaySaturation, Row::OverlayLightness, Row::OverlayOpacity],
            Tab::Online => super::online_tab::rows(),
            Tab::Game => super::game_tab::rows(),
        }
    }

    /// Its depth in the packs' column (0 elsewhere).
    pub fn depth(self) -> u8 {
        match self {
            Row::Group(_, d) => d,
            _ => 0,
        }
    }
}

/// A row of the packs' column: a pack, or the mods in none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Pack(Pack),
    /// The mods no pack holds, last.
    Other,
}

impl Group {
    /// Every mod it switches on (a pack's through the packs it holds).
    pub fn mods(self) -> BTreeSet<Mod> {
        match self {
            Group::Pack(p) => p.mods(),
            Group::Other => unpacked(Pack::members).into_iter().collect(),
        }
    }
}

/// What a pack holds (`Pack::members`, or a test's catalogue).
type Members = fn(Pack) -> &'static [Member];

/// The mods `p` reaches through `members`.
fn reach(p: Pack, members: Members, out: &mut BTreeSet<Mod>, depth: usize) {
    if depth > Pack::ALL.len() {
        return;
    }
    for m in members(p) {
        match *m {
            Member::Mod(m) => {
                out.insert(m);
            }
            Member::Pack(q) => reach(q, members, out, depth + 1),
        }
    }
}

/// The mods no pack holds, in the catalogue's order.
fn unpacked(members: Members) -> Vec<Mod> {
    let mut packed = BTreeSet::new();
    for p in Pack::ALL {
        reach(p, members, &mut packed, 0);
    }
    Mod::ALL.into_iter().filter(|m| !packed.contains(m)).collect()
}

/// The packs that switch `m` on (through the packs they hold too), in the
/// catalogue's order.
pub fn packs_of(m: Mod) -> Vec<Pack> {
    Pack::ALL.into_iter().filter(|p| p.mods().contains(&m)).collect()
}

/// The mods tab's columns: the packs, the picked pack's mods, the picked
/// mod's options (the settings' area).
pub const PACKS: usize = 0;
pub const MODS: usize = 1;
pub const OPTIONS: usize = 2;

/// Where the mods tab is: the column with the focus and the row picked in
/// each. A column's pick stays while the focus is elsewhere; picking
/// another row starts the columns right of it at their tops.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModsNav {
    pub focus: usize,
    pub pick: [usize; 3],
}

impl ModsNav {
    /// Picks row `k` of column `col`.
    pub fn select(&mut self, col: usize, k: usize) {
        if self.pick[col] != k {
            self.pick[col] = k;
            for c in col + 1..3 {
                self.pick[c] = 0;
            }
        }
    }
}

/// The packs' column: *Original game*, each pack no other holds with the
/// packs it holds under it (one deeper; under each pack holding it), then
/// *Other mods* when some mod is in no pack.
fn packs_column(members: Members) -> Vec<Row> {
    fn group(rows: &mut Vec<Row>, p: Pack, depth: u8, members: Members) {
        rows.push(Row::Group(Group::Pack(p), depth));
        if usize::from(depth) >= Pack::ALL.len() {
            return;
        }
        for m in members(p) {
            if let Member::Pack(q) = *m {
                group(rows, q, depth + 1, members);
            }
        }
    }
    let held = |p: Pack| Pack::ALL.iter().any(|&q| members(q).contains(&Member::Pack(p)));
    let mut rows = vec![Row::Original];
    for p in Pack::ALL.into_iter().filter(|&p| !held(p)) {
        group(&mut rows, p, 0, members);
    }
    if !unpacked(members).is_empty() {
        rows.push(Row::Group(Group::Other, 0));
    }
    rows
}

/// The mods' column for a row of the packs' column: every mod the pack
/// switches on, flattened (a pack it holds gives its mods in its place,
/// each marked with that pack), once each.
fn mods_column(row: Row, members: Members) -> Vec<Row> {
    fn walk(p: Pack, via: Option<Pack>, members: Members, out: &mut Vec<Row>, depth: usize) {
        if depth > Pack::ALL.len() {
            return;
        }
        for m in members(p) {
            match *m {
                Member::Mod(m) if !out.iter().any(|r| matches!(*r, Row::Mod(n, _) if n == m)) => out.push(Row::Mod(m, via)),
                Member::Mod(_) => {}
                Member::Pack(q) => walk(q, Some(via.unwrap_or(q)), members, out, depth + 1),
            }
        }
    }
    let mut out = Vec::new();
    match row {
        Row::Group(Group::Pack(p), _) => walk(p, None, members, &mut out, 0),
        Row::Group(Group::Other, _) => out.extend(unpacked(members).into_iter().map(|m| Row::Mod(m, None))),
        _ => {}
    }
    out
}

/// The settings' column for a row of the mods' column: the mod's options.
fn options_column(row: Row) -> Vec<Row> {
    match row {
        Row::Mod(m, _) => (0..m.options().len()).map(|k| Row::ModOption(m, k)).collect(),
        _ => Vec::new(),
    }
}

/// The mods tab's three columns as `nav` picks them (its picks held to
/// the columns' lengths, its focus to a column with rows to its left).
pub fn columns(nav: &mut ModsNav) -> [Vec<Row>; 3] {
    columns_in(nav, Pack::members)
}

fn columns_in(nav: &mut ModsNav, members: Members) -> [Vec<Row>; 3] {
    let packs = packs_column(members);
    nav.pick[PACKS] = nav.pick[PACKS].min(packs.len() - 1);
    let mods = mods_column(packs[nav.pick[PACKS]], members);
    nav.pick[MODS] = nav.pick[MODS].min(mods.len().saturating_sub(1));
    let options = mods.get(nav.pick[MODS]).map_or_else(Vec::new, |&r| options_column(r));
    nav.pick[OPTIONS] = nav.pick[OPTIONS].min(options.len().saturating_sub(1));
    nav.focus = if mods.is_empty() { PACKS } else { nav.focus.min(OPTIONS) };
    [packs, mods, options]
}

/// A press on the mods tab (`Intent::Tab` and `Intent::Close` are the
/// overlay's). Up and Down move in the focused column, wrapping. Right
/// moves the focus right (into the settings even when the mod has none:
/// they say so), and there steps the picked option on; Left there steps
/// it back (at its first value too: Back, Circle, leaves), elsewhere
/// moves the focus left. Cross switches the focused row (a pack: all its
/// mods; an option: its next value). Returns whether the settings changed.
pub fn mods_press(nav: &mut ModsNav, s: &mut Settings, run: Run, i: Intent) -> bool {
    mods_press_in(nav, s, run, i, Pack::members)
}

fn mods_press_in(nav: &mut ModsNav, s: &mut Settings, run: Run, i: Intent, members: Members) -> bool {
    let cols = columns_in(nav, members);
    let f = nav.focus;
    let (col, k) = (&cols[f], nav.pick[f]);
    let n = col.len();
    match i {
        Intent::Up | Intent::Down if n > 0 => nav.select(f, if i == Intent::Up { (k + n - 1) % n } else { (k + 1) % n }),
        Intent::Right if f == OPTIONS => return n > 0 && change(col[k], s, run, 1),
        Intent::Right if !cols[MODS].is_empty() => nav.focus = f + 1,
        Intent::Left if f == OPTIONS && n > 0 => return change(col[k], s, run, -1),
        Intent::Left | Intent::Back => nav.focus = f.saturating_sub(1),
        Intent::Confirm if n > 0 => return change(col[k], s, run, 0),
        _ => {}
    }
    false
}

/// The pad table and action of the `input-remap` button row the mods tab's
/// settings column has focused, if that is where the focus is: Cross on
/// it captures the next press (`ssx3_mods::input_remap::Capture`).
pub fn binding_row(nav: &ModsNav) -> Option<(usize, usize)> {
    let mut nav = nav.clone();
    let cols = columns(&mut nav);
    match cols[OPTIONS].get(nav.pick[OPTIONS]) {
        Some(&Row::ModOption(Mod::InputRemap, k)) if nav.focus == OPTIONS => remap::binding_of(k),
        _ => None,
    }
}

/// The mod and key of a text option's row ([`ssx3_mods::OptionKind::Text`]),
/// which is typed rather than stepped.
pub fn text_option(row: Row) -> Option<(Mod, &'static str)> {
    let Row::ModOption(m, k) = row else { return None };
    let o = m.options().get(k)?;
    matches!(o.kind, ssx3_mods::OptionKind::Text { .. }).then_some((m, o.key))
}

/// The text option the mods tab's settings column has focused, if that is
/// where the focus is: Cross on it starts typing (`Overlay::edit`).
pub fn text_row(nav: &ModsNav) -> Option<(Mod, &'static str)> {
    let mut nav = nav.clone();
    let cols = columns(&mut nav);
    cols[OPTIONS].get(nav.pick[OPTIONS]).filter(|_| nav.focus == OPTIONS).and_then(|&r| text_option(r))
}

/// A text typed: the printable characters added, at most `MAX_TEXT`.
pub fn typed(text: &mut String, chars: &str) {
    for c in chars.chars().filter(|c| !c.is_control()) {
        if text.chars().count() < MAX_TEXT {
            text.push(c);
        }
    }
}

/// The longest text the overlay types.
pub const MAX_TEXT: usize = 120;

/// The window sizes offered (the present one joins them if it isn't one).
pub const SIZES: [(u32, u32); 8] = [(1024, 768), (1280, 720), (1280, 960), (1366, 768), (1600, 900), (1920, 1080), (2560, 1440), (3840, 2160)];
/// The frame caps offered (the present one joins them if it isn't one).
pub const CAPS: [Option<u32>; 7] = [None, Some(30), Some(50), Some(60), Some(120), Some(144), Some(240)];
/// The render scales offered (`crate::render::present`), lowest first.
pub const SCALES: [RenderScale; 6] = [RenderScale::Authentic, RenderScale::Scale(0.5), RenderScale::Scale(0.75), RenderScale::Scale(1.0), RenderScale::Scale(1.5), RenderScale::Scale(2.0)];

/// When a change takes effect, or why it can't be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Live,
    /// The window's size, kept while the window isn't windowed.
    Windowed,
    /// Read as the room is joined (the `online` mod's texts): the next
    /// Host or Join.
    NextJoin,
    NextRace,
    /// Applies to what loads next (a race, a screen): `hd-textures` on,
    /// whose textures are those loaded while it's on.
    NextLoad,
    /// Can't be changed in this run: the reason.
    Fixed(&'static str),
}

impl When {
    pub fn text(self) -> &'static str {
        match self {
            When::Live => "applies at once",
            When::Windowed => "used when windowed",
            When::NextJoin => "applies at the next Host or Join",
            When::NextRace => "applies next race",
            When::NextLoad => "applies from the next load (off: at once)",
            When::Fixed(why) => why,
        }
    }
}

/// What the run has that the settings don't: whether it replays a trace
/// (no gameplay mod then).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub trace: bool,
}

/// A row as shown.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub label: String,
    pub value: String,
    /// A switch's state (shown as a box), or `None` for a list of values.
    pub on: Option<bool>,
    /// A group's switch with some of its mods on, not all (shown `[-]`).
    pub partly: bool,
    /// A line under it: what it does.
    pub about: String,
    pub when: When,
    /// The values offered but not made yet ("not yet").
    pub not_yet: Option<&'static str>,
    /// An action (Cross does it: Host, Join, Start...): no `<` `>`.
    pub action: bool,
}

impl View {
    pub fn enabled(&self) -> bool {
        !matches!(self.when, When::Fixed(_))
    }
}

fn on_off(b: bool) -> String {
    if b { "On".into() } else { "Off".into() }
}

pub fn size_text((w, h): (u32, u32)) -> String {
    format!("{w} x {h}")
}

pub fn cap_text(c: Option<u32>) -> String {
    c.map_or("Off".into(), |c| format!("{c} fps"))
}

fn scale_text(s: RenderScale) -> String {
    match s {
        RenderScale::Authentic => "Authentic (512 x 512)".into(),
        s if s.is_native() => "1.0 (native)".into(),
        RenderScale::Scale(v) => format!("{v}"),
    }
}

/// The offered values with `now` among them (sorted in place).
fn with_now<T: Copy + PartialEq>(offered: &[T], now: T, key: impl Fn(&T) -> u64) -> Vec<T> {
    let mut v = offered.to_vec();
    if !v.contains(&now) {
        v.push(now);
        v.sort_by_key(key);
    }
    v
}

fn sizes(now: (u32, u32)) -> Vec<(u32, u32)> {
    with_now(&SIZES, now, |&(w, h)| u64::from(w) * 100_000 + u64::from(h))
}

fn scales(now: RenderScale) -> Vec<RenderScale> {
    // Authentic first (the PS2's 512 lines, coarsest), then the numbers.
    with_now(&SCALES, now, |s| match s {
        RenderScale::Authentic => 0,
        RenderScale::Scale(v) => 1 + (v * 1000.0) as u64,
    })
}

fn caps(now: Option<u32>) -> Vec<Option<u32>> {
    with_now(&CAPS, now, |c| c.map_or(0, u64::from))
}

/// The value `step` places from `now` in `list`, wrapping.
/// The Select tap's timeouts the row steps through (tenths of a second).
const SELECT_TIMEOUTS: [u8; 6] = [10, 15, 20, 30, 50, 100];

fn stepped<T: Copy + PartialEq>(list: &[T], now: T, step: i32) -> T {
    let k = list.iter().position(|&v| v == now).unwrap_or(0) as i32;
    list[(k + step).rem_euclid(list.len() as i32) as usize]
}

/// The mods the file has on, as a set.
fn file_mods(s: &Settings) -> BTreeSet<Mod> {
    s.mod_set().iter().collect()
}

fn flag_mods(s: &Settings) -> BTreeSet<Mod> {
    s.flag_mods.iter().collect()
}

/// The mods on in the run: the file's and `--mod`'s.
pub fn mods_on(s: &Settings) -> ModSet {
    let mut set = s.flag_mods.clone();
    set.extend(s.mod_set());
    set
}

fn kind_text(k: Kind) -> &'static str {
    match k {
        Kind::Presentation => "presentation",
        Kind::Gameplay => "gameplay",
    }
}

/// When mods of these kinds would take effect: a presentation mod's seam
/// reads the run's mods each frame (the HUD's draw, the boot movies'
/// skip); a gameplay mod's acts as the race is made.
fn mods_when(mods: &BTreeSet<Mod>, run: Run) -> When {
    let gameplay = mods.iter().any(|m| m.kind() == Kind::Gameplay);
    if gameplay && run.trace {
        When::Fixed("not with --trace (it changes the ride)")
    } else if gameplay {
        When::NextRace
    } else if mods.contains(&Mod::HdTextures) {
        When::NextLoad
    } else {
        When::Live
    }
}

pub fn view(row: Row, s: &Settings, run: Run) -> View {
    let d = s.effective();
    let plain = |label: &str, value: String, on: Option<bool>, about: &str, when: When| View { label: label.into(), value, on, partly: false, about: about.into(), when, not_yet: None, action: false };
    match row {
        Row::Window => plain("Window mode", match d.window {
            WindowKind::Windowed => "Windowed".into(),
            WindowKind::Borderless => "Borderless".into(),
            WindowKind::Fullscreen => "Fullscreen".into(),
        }, None, "Windowed, borderless (the monitor's size) or exclusive fullscreen.", When::Live),
        Row::Size => plain(
            "Window size",
            size_text(d.size),
            None,
            "The window's size in windowed mode.",
            if d.window == WindowKind::Windowed { When::Live } else { When::Windowed },
        ),
        Row::Vsync => plain("Vsync", on_off(d.vsync), Some(d.vsync), "Wait for the display's refresh: no tearing.", When::Live),
        Row::Cap => plain("Frame cap", cap_text(d.fps_cap), None, "Pictures a second at most. The game still ticks at 60 Hz.", When::Live),
        Row::Scale => View {
            label: "Render scale".into(),
            value: scale_text(d.render_scale),
            on: None,
            partly: false,
            about: "The resolution the picture is drawn at: a share of the window's, or the PS2's 512 x 512 frame, unfiltered.".into(),
            when: When::Live,
            not_yet: None,
            action: false,
        },
        Row::AuthenticRate => plain("Authentic rate", on_off(d.authentic_rate), Some(d.authentic_rate), "One picture per display frame, as the game draws: 50 a second on PAL, 60 on NTSC.", When::Live),
        Row::Motion => plain(
            "Motion",
            match d.motion {
                Motion::Smooth => "Smooth".into(),
                Motion::Tick => "Each tick".into(),
            },
            None,
            "Smooth: what moves drawn between its last two 60 Hz ticks. Each tick: every tick's picture as it stands, as the PS2's.",
            When::Live,
        ),
        Row::SelectLayer => plain(
            "Mods' Select layer",
            match s.input.select_layer {
                SelectMode::Both => "Tap or hold".into(),
                SelectMode::Latch => "Tap".into(),
                SelectMode::Hold => "Hold".into(),
            },
            None,
            "The mods' pad actions (a checkpoint, an invitation's answer...): tap Select then the button (the actions shown), or hold Select with it.",
            When::Live,
        ),
        Row::SelectTimeout => plain("Select tap waits", format!("{:.1} s", s.input.timeout()), None, "How long a tap of Select waits for its button before it turns off.", When::Live),
        Row::OverlayHue => plain("Hue", format!("{} deg", s.overlay.hue), None, "This panel's colour, around the colour wheel.", When::Live),
        Row::OverlaySaturation => plain("Saturation", format!("{}%", s.overlay.saturation), None, "How strong the panel's colour is: 0 is grey.", When::Live),
        Row::OverlayLightness => plain("Lightness", format!("{}%", s.overlay.lightness), None, "How light the panel is: low keeps the text readable.", When::Live),
        Row::OverlayOpacity => plain("Opacity", format!("{}%", s.overlay.opacity), None, "How opaque the panel is: lower shows more of the picture behind it.", When::Live),
        Row::Original => {
            let on = mods_on(s).is_faithful();
            let flags = !s.flag_mods.is_faithful();
            View {
                label: "Original game (all mods off)".into(),
                value: String::new(),
                on: Some(on),
                partly: false,
                about: if flags { format!("Switches off every mod but --mod's ({}), on for this run.", s.flag_mods) } else { "The port as the game is: no mod on.".into() },
                when: When::Live,
                not_yet: None,
                action: false,
            }
        }
        Row::Group(g, _) => {
            let mods = g.mods();
            let on_now = mods_on(s);
            let n = mods.iter().filter(|&&m| on_now.on(m)).count();
            let partly = n > 0 && n < mods.len();
            let fixed = mods.iter().all(|m| s.flag_mods.on(*m));
            View {
                label: match g {
                    Group::Pack(p) => p.name().into(),
                    Group::Other => "Other mods".into(),
                },
                value: if partly { format!("partly on ({n} of {})", mods.len()) } else if n > 0 { "on".into() } else { "off".into() },
                on: Some(n == mods.len()),
                partly,
                about: match g {
                    Group::Pack(p) => p.summary().into(),
                    Group::Other => "the mods in no pack".into(),
                },
                when: if fixed { When::Fixed("on by --mod for this run") } else { mods_when(&mods, run) },
                not_yet: None,
                action: false,
            }
        }
        Row::Mod(m, _) => {
            let on = mods_on(s).on(m);
            View {
                label: m.name().into(),
                value: kind_text(m.kind()).into(),
                on: Some(on),
                partly: false,
                about: m.summary().into(),
                when: if s.flag_mods.on(m) { When::Fixed("on by --mod for this run") } else { mods_when(&BTreeSet::from([m]), run) },
                not_yet: None,
                action: false,
            }
        }
        Row::ModOption(m, k) => {
            let o = &m.options()[k];
            View {
                label: o.label.into(),
                // A text: Cross types it (`Overlay::edit`).
                value: match o.kind {
                    // A secret (the TURN password) masked.
                    ssx3_mods::OptionKind::Text { .. } if ssx3_mods::is_secret(m, o.key) => ssx3_mods::masked(s.mod_options.text(m, o.key)),
                    ssx3_mods::OptionKind::Text { .. } => s.mod_options.text(m, o.key).to_string(),
                    // A pad's button by its PlayStation name (Cross, …).
                    _ if m == Mod::InputRemap && remap::binding_of(k).is_some() => remap::NAMES.get(s.mod_options.get(m, o.key) as usize).copied().unwrap_or("?").into(),
                    _ => o.text(s.mod_options.get(m, o.key)),
                },
                on: None,
                partly: false,
                about: o.about.into(),
                when: match o.kind {
                    // The room's options: as the room is joined (the races'
                    // two numbers as each race starts).
                    ssx3_mods::OptionKind::Text { .. } | ssx3_mods::OptionKind::Switch if m == Mod::Online => When::NextJoin,
                    ssx3_mods::OptionKind::Text { .. } => mods_when(&BTreeSet::from([m]), Run { trace: false }),
                    _ if m == Mod::HdTextures => When::Live,
                    _ => mods_when(&BTreeSet::from([m]), Run { trace: false }),
                },
                not_yet: None,
                action: false,
            }
        }
        Row::NoDebug => plain("No debug drawing (the game's picture)", String::new(), Some(!s.debug_view().any()), "Switches every drawing and readout below off.", When::Live),
        Row::Debug(i) => plain(i.label(), String::new(), Some(s.debug_view().get(i)), i.about(), When::Live),
        // As shown without a connection's news (the build gives it its
        // status: `online_tab::view`).
        Row::Online(r) => super::online_tab::view(r, &Default::default(), s),
        Row::Game(r) => super::game_tab::view(r, s),
    }
}

/// A mod switched on or off in the file (one `--mod` or `--online` put
/// on for the run stays on). Returns whether it changed.
pub fn set_mod(s: &mut Settings, m: Mod, on: bool) -> bool {
    let mut file = file_mods(s);
    let changed = if on { !mods_on(s).on(m) && file.insert(m) } else { file.remove(&m) };
    if changed {
        s.mods = canonical(&file);
    }
    changed
}

/// The file's mod list for `set`: the packs it holds whole, then the mods
/// no such pack holds, in the catalogue's order.
pub fn canonical(set: &BTreeSet<Mod>) -> Vec<String> {
    let packs: Vec<Pack> = Pack::ALL.into_iter().filter(|p| !p.mods().is_empty() && p.mods().is_subset(set)).collect();
    let covered: BTreeSet<Mod> = packs.iter().flat_map(|p| p.mods()).collect();
    packs.iter().map(|p| p.name().to_string()).chain(Mod::ALL.into_iter().filter(|m| set.contains(m) && !covered.contains(m)).map(|m| m.name().to_string())).collect()
}

/// What a press does to the settings: `step` −1 (left), +1 (right) or 0
/// (Cross / Enter: a switch flips, a list steps on). Returns whether the
/// file's settings changed. A display value set clears its command-line
/// override, so it shows at once.
pub fn change(row: Row, s: &mut Settings, run: Run, step: i32) -> bool {
    // The Online tab's actions ask the connection (`online_tab::press`).
    if !view(row, s, run).enabled() || text_option(row).is_some() || matches!(row, Row::Online(_) | Row::Game(_)) {
        return false;
    }
    let d = s.effective();
    let step_or_on = if step == 0 { 1 } else { step };
    let before = (s.display, s.mods.clone(), s.mod_options.clone(), s.overrides.clone(), s.debug, s.debug_flags, s.overlay, s.input);
    match row {
        Row::Window => {
            s.display.window = stepped(&WindowKind::ALL, d.window, step_or_on);
            s.overrides.window = None;
        }
        Row::Size => {
            s.display.size = stepped(&sizes(d.size), d.size, step_or_on);
            s.overrides.size = None;
        }
        Row::Vsync => {
            s.display.vsync = !d.vsync;
            s.overrides.vsync = None;
        }
        Row::Cap => {
            s.display.fps_cap = stepped(&caps(d.fps_cap), d.fps_cap, step_or_on);
            s.overrides.fps_cap = None;
        }
        Row::Scale => {
            s.display.render_scale = stepped(&scales(d.render_scale), d.render_scale, step_or_on);
            s.overrides.render_scale = None;
        }
        Row::AuthenticRate => {
            s.display.authentic_rate = !d.authentic_rate;
            s.overrides.authentic_rate = None;
        }
        Row::Motion => {
            s.display.motion = stepped(&Motion::ALL, d.motion, step_or_on);
            s.overrides.motion = None;
        }
        Row::SelectLayer => s.input.select_layer = stepped(&SelectMode::ALL, s.input.select_layer, step_or_on),
        Row::SelectTimeout => s.input.select_timeout = stepped(&SELECT_TIMEOUTS, s.input.select_timeout, step_or_on),
        // A press (0) steps on, as Right does; the ranges hold at their
        // ends but the hue, which wraps.
        Row::OverlayHue => s.overlay.hue = (i32::from(s.overlay.hue) + 10 * step_or_on).rem_euclid(360) as u16,
        Row::OverlaySaturation => s.overlay.saturation = (i32::from(s.overlay.saturation) + 5 * step_or_on).clamp(0, 100) as u8,
        Row::OverlayLightness => s.overlay.lightness = (i32::from(s.overlay.lightness) + step_or_on).clamp(0, 50) as u8,
        Row::OverlayOpacity => s.overlay.opacity = (i32::from(s.overlay.opacity) + 5 * step_or_on).clamp(30, 100) as u8,
        Row::Original => s.mods.clear(),
        Row::Group(g, _) => {
            // All on goes off; off or partly on goes all on.
            let mods = g.mods();
            let mut file = file_mods(s);
            let on_now = mods_on(s);
            if mods.iter().all(|&m| on_now.on(m)) {
                file.retain(|m| !mods.contains(m));
            } else {
                file.extend(mods.iter().filter(|m| !flag_mods(s).contains(m)));
            }
            s.mods = canonical(&file);
        }
        Row::Mod(m, _) => {
            let mut file = file_mods(s);
            if !file.remove(&m) {
                file.insert(m);
            }
            s.mods = canonical(&file);
        }
        Row::ModOption(m, k) => {
            let o = &m.options()[k];
            let v = o.stepped(s.mod_options.get(m, o.key), step_or_on);
            let _ = s.mod_options.set(m, o.key, v);
        }
        Row::NoDebug => {
            s.debug = Default::default();
            s.debug_flags = Default::default();
        }
        Row::Online(_) | Row::Game(_) => {}
        Row::Debug(i) => {
            let on = s.debug_view().get(i);
            s.debug.set(i, !on);
            s.debug_flags.set(i, false);
        }
    }
    (s.display, s.mods.clone(), s.mod_options.clone(), s.overrides.clone(), s.debug, s.debug_flags, s.overlay, s.input) != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_rows_step_and_clear_their_flags() {
        let mut s = Settings::default();
        s.overrides.fps_cap = Some(Some(75));
        let run = Run::default();
        // The flag's 75 joins the caps offered; right steps on to 120.
        assert_eq!(view(Row::Cap, &s, run).value, "75 fps");
        assert!(change(Row::Cap, &mut s, run, 1));
        assert_eq!((s.display.fps_cap, s.overrides.fps_cap), (Some(120), None));
        assert!(change(Row::Cap, &mut s, run, -1));
        assert_eq!(s.display.fps_cap, Some(60));
        // Off wraps to 240 going left.
        s.display.fps_cap = None;
        change(Row::Cap, &mut s, run, -1);
        assert_eq!(s.display.fps_cap, Some(240));
        assert!(change(Row::Vsync, &mut s, run, 0));
        assert!(!s.display.vsync);
        change(Row::Window, &mut s, run, 0);
        assert_eq!(s.display.window, WindowKind::Borderless);
        assert_eq!(view(Row::Size, &s, run).when, When::Windowed);
        change(Row::Size, &mut s, run, 1);
        assert_eq!(s.display.size, (1920, 1080));
        // A size not offered is kept among them.
        s.display.size = (1700, 1000);
        change(Row::Size, &mut s, run, 1);
        assert_eq!(s.display.size, (1920, 1080));
    }

    #[test]
    fn the_render_scales_step_and_apply_at_once() {
        let mut s = Settings::default();
        let run = Run::default();
        assert_eq!(view(Row::Scale, &s, run).when, When::Live);
        assert!(change(Row::Scale, &mut s, run, 1));
        assert_eq!(s.display.render_scale, RenderScale::Scale(1.5));
        change(Row::Scale, &mut s, run, 1);
        assert_eq!(s.display.render_scale, RenderScale::Scale(2.0));
        // Wrapping round to authentic, the coarsest.
        change(Row::Scale, &mut s, run, 1);
        assert_eq!(s.display.render_scale, RenderScale::Authentic);
        change(Row::Scale, &mut s, run, 1);
        assert_eq!(s.display.render_scale, RenderScale::Scale(0.5));
        // A scale not offered is kept among them.
        s.display.render_scale = RenderScale::Scale(1.25);
        change(Row::Scale, &mut s, run, 1);
        assert_eq!(s.display.render_scale, RenderScale::Scale(1.5));
    }

    #[test]
    fn mods_and_packs() {
        let mut s = Settings::default();
        let run = Run::default();
        let qol = Row::Group(Group::Pack(Pack::Qol), 0);
        assert_eq!(view(Row::Original, &s, run).on, Some(true));
        assert_eq!(view(qol, &s, run).value, "off");
        change(Row::Mod(Mod::SkipMovies, None), &mut s, run, 0);
        assert_eq!(s.mods, ["skip-movies"]);
        change(Row::Mod(Mod::InputRemap, None), &mut s, run, 0);
        assert_eq!(s.mods, ["skip-movies", "input-remap"]);
        change(Row::Mod(Mod::Autosave, None), &mut s, run, 0);
        change(Row::Mod(Mod::FastLoads, None), &mut s, run, 0);
        // A pack held whole is written as the pack.
        assert_eq!(s.mods, ["qol"]);
        assert_eq!((view(qol, &s, run).on, view(qol, &s, run).value.as_str()), (Some(true), "on"));
        change(Row::Mod(Mod::NoHud, None), &mut s, run, 0);
        assert_eq!(s.mods, ["qol", "no-hud"]);
        change(qol, &mut s, run, 0);
        assert_eq!(s.mods, ["no-hud"]);
        assert_eq!(view(Row::Mod(Mod::LowGravity, None), &s, run).when, When::NextRace);
        assert_eq!(view(Row::Mod(Mod::NoHud, None), &s, run).when, When::Live);
        change(Row::Original, &mut s, run, 0);
        assert!(s.mods.is_empty());
        assert!(mods_on(&s).is_faithful());
        assert_eq!(packs_of(Mod::FineTerrain), [Pack::Visual]);
        assert!(packs_of(Mod::NoHud).is_empty());
    }

    #[test]
    fn a_group_partly_on_goes_all_on_then_off() {
        let mut s = Settings::default();
        let run = Run::default();
        let other = Row::Group(Group::Other, 0);
        assert_eq!(Group::Other.mods(), BTreeSet::from([Mod::NoHud, Mod::SoftSeams, Mod::ShopPreview]));
        change(Row::Mod(Mod::NoHud, None), &mut s, run, 0);
        let v = view(other, &s, run);
        assert_eq!((v.on, v.partly, v.value.as_str()), (Some(false), true, "partly on (1 of 3)"));
        change(other, &mut s, run, 0);
        assert_eq!(s.mods, ["no-hud", "soft-seams", "shop-preview"]);
        let v = view(other, &s, run);
        assert_eq!((v.on, v.partly), (Some(true), false));
        change(other, &mut s, run, 0);
        assert!(s.mods.is_empty());
        // A trace leaves a group with a gameplay mod alone.
        let gameplay = Row::Group(Group::Pack(Pack::Gameplay), 0);
        assert_eq!(view(gameplay, &s, run).when, When::NextRace);
        assert!(!change(gameplay, &mut s, Run { trace: true }, 0));
    }

    #[test]
    fn a_trace_refuses_gameplay_mods_and_flags_stay_on() {
        let mut s = Settings::default();
        let trace = Run { trace: true };
        assert!(!change(Row::Mod(Mod::LowGravity, None), &mut s, trace, 0));
        assert!(change(Row::Mod(Mod::NoHud, None), &mut s, trace, 0));
        s.flag_mods = ModSet::parse("skip-movies,input-remap,autosave,fast-loads").unwrap();
        assert!(!view(Row::Mod(Mod::SkipMovies, None), &s, Run::default()).enabled());
        assert!(!view(Row::Group(Group::Pack(Pack::Qol), 0), &s, Run::default()).enabled());
        change(Row::Original, &mut s, Run::default(), 0);
        assert!(s.mods.is_empty());
        assert_eq!(view(Row::Mod(Mod::SkipMovies, None), &s, Run::default()).on, Some(true));
    }

    #[test]
    fn debug_rows_switch_and_clear_their_flags() {
        let mut s = Settings::default();
        let run = Run::default();
        assert_eq!(view(Row::NoDebug, &s, run).on, Some(true));
        assert!(change(Row::Debug(Item::RaceLine), &mut s, run, 0));
        assert!(s.debug.race_line);
        assert_eq!(view(Row::NoDebug, &s, run).on, Some(false));
        // `--debug bones` is on for the run; a switch turns it off and clears it.
        s.debug_flags.bones = true;
        assert_eq!(view(Row::Debug(Item::Bones), &s, run).on, Some(true));
        assert!(change(Row::Debug(Item::Bones), &mut s, run, -1));
        assert!(!s.debug_view().bones);
        s.debug_flags.fps = true;
        assert!(change(Row::NoDebug, &mut s, run, 0));
        assert!(!s.debug_view().any());
        assert_eq!(Row::of(Tab::Debug).len(), 1 + Item::ALL.len());
        assert_eq!(Tab::from_name("debug"), Some(Tab::Debug));
        assert_eq!(Tab::Mods.step(2), Tab::Game);
        assert_eq!(Tab::Mods.step(3), Tab::Debug);
    }

    #[test]
    fn the_mods_tab_is_three_columns() {
        let mut nav = ModsNav::default();
        let visual = Row::Group(Group::Pack(Pack::Visual), 0);
        let [packs, mods, options] = columns(&mut nav);
        assert_eq!(packs, [Row::Original, Row::Group(Group::Pack(Pack::Qol), 0), Row::Group(Group::Pack(Pack::Res), 0), visual, Row::Group(Group::Pack(Pack::Sound), 0), Row::Group(Group::Pack(Pack::Gameplay), 0), Row::Group(Group::Pack(Pack::Camera), 0), Row::Group(Group::Pack(Pack::Post), 0), Row::Group(Group::Pack(Pack::Remaster), 0), Row::Group(Group::Other, 0)]);
        assert_eq!(Row::of(Tab::Mods), packs);
        // Original game has no mods: the focus stays on the packs.
        assert!(mods.is_empty() && options.is_empty());
        assert_eq!(Tab::from_name("Mods"), Some(Tab::Mods));
        assert_eq!(Tab::Display.step(-1), Tab::Overlay);
        nav.focus = MODS;
        columns(&mut nav);
        assert_eq!(nav.focus, PACKS);
        // Every mod is in some pack's column, or in Other mods'.
        let all: BTreeSet<Mod> = (0..packs.len())
            .flat_map(|k| {
                let mut n = ModsNav { focus: 0, pick: [k, 0, 0] };
                columns(&mut n)[MODS].clone()
            })
            .filter_map(|r| if let Row::Mod(m, _) = r { Some(m) } else { None })
            .collect();
        assert_eq!(all, Mod::ALL.into_iter().collect());
        nav.pick = [3, 0, 0];
        let [_, mods, options] = columns(&mut nav);
        assert_eq!(mods, [Row::Mod(Mod::FineTerrain, None), Row::Mod(Mod::HdTextures, None), Row::Mod(Mod::SharpTextures, None), Row::Mod(Mod::SmoothLightmaps, None), Row::Mod(Mod::FarDetail, None), Row::Mod(Mod::CleanEdges, None), Row::Mod(Mod::SharpShadows, None), Row::Mod(Mod::CrispUi, None)]);
        assert_eq!(options, [Row::ModOption(Mod::FineTerrain, 0), Row::ModOption(Mod::FineTerrain, 1)]);
    }

    #[test]
    fn a_remap_button_row_captures_and_shows_the_pad_s_names() {
        let mut nav = ModsNav { focus: MODS, pick: [1, 0, 0] };
        let cols = columns(&mut nav);
        let m = cols[MODS].iter().position(|r| matches!(r, Row::Mod(Mod::InputRemap, _))).unwrap();
        nav.select(MODS, m);
        // Not focused on the settings: no capture.
        assert_eq!(binding_row(&nav), None);
        nav.focus = OPTIONS;
        assert_eq!(binding_row(&nav), Some((0, 0)));
        nav.select(OPTIONS, 18);
        assert_eq!(binding_row(&nav), Some((1, 2)));
        // The dead zone's row is no button.
        nav.select(OPTIONS, 32);
        assert_eq!(binding_row(&nav), None);
        let mut s = Settings::default();
        let run = Run::default();
        assert_eq!(view(Row::ModOption(Mod::InputRemap, 3), &s, run).value, "Triangle");
        // `<` / `>` still step through the buttons.
        assert!(change(Row::ModOption(Mod::InputRemap, 3), &mut s, run, 1));
        assert_eq!(view(Row::ModOption(Mod::InputRemap, 3), &s, run).value, "L1");
    }

    #[test]
    fn the_mods_tab_s_keys() {
        let mut s = Settings::default();
        let run = Run::default();
        let mut nav = ModsNav::default();
        let press = |nav: &mut ModsNav, s: &mut Settings, i| mods_press(nav, s, run, i);
        // Down to visual (Original, qol, res, visual), then Right: its mods.
        for _ in 0..3 {
            press(&mut nav, &mut s, Intent::Down);
        }
        assert_eq!(nav.pick[PACKS], 3);
        press(&mut nav, &mut s, Intent::Right);
        assert_eq!(nav.focus, MODS);
        // Right again: fine-terrain's options, while it's off (kept for it).
        press(&mut nav, &mut s, Intent::Right);
        assert_eq!(nav.focus, OPTIONS);
        assert!(press(&mut nav, &mut s, Intent::Right));
        assert_eq!(s.mod_options.get(Mod::FineTerrain, "detail"), 8.0);
        assert!(s.mods.is_empty());
        // Left at the first value wraps it, and stays in the column.
        s.mod_options.set(Mod::FineTerrain, "detail", 1.0).unwrap();
        assert!(press(&mut nav, &mut s, Intent::Left));
        assert_eq!((nav.focus, s.mod_options.get(Mod::FineTerrain, "detail")), (OPTIONS, 8.0));
        // Down to the fade, Left steps it back 25 m; Cross steps on.
        press(&mut nav, &mut s, Intent::Down);
        assert!(press(&mut nav, &mut s, Intent::Left));
        assert_eq!(s.mod_options.get(Mod::FineTerrain, "fade"), 75.0);
        assert!(press(&mut nav, &mut s, Intent::Confirm));
        assert_eq!(s.mod_options.get(Mod::FineTerrain, "fade"), 100.0);
        // Back to the mods: Cross switches fine-terrain; back to the packs.
        press(&mut nav, &mut s, Intent::Back);
        assert!(press(&mut nav, &mut s, Intent::Confirm));
        assert_eq!(s.mods, ["fine-terrain"]);
        press(&mut nav, &mut s, Intent::Left);
        assert_eq!(nav.focus, PACKS);
        // The picks are kept: Right goes back to the same mod.
        assert_eq!(nav.pick, [3, 0, 1]);
        // Cross on a pack switches it (partly on: all on, then off); Left at
        // the packs does nothing.
        assert!(press(&mut nav, &mut s, Intent::Confirm));
        assert_eq!(s.mods, ["visual"]);
        assert!(press(&mut nav, &mut s, Intent::Confirm));
        assert!(s.mods.is_empty());
        press(&mut nav, &mut s, Intent::Left);
        assert_eq!(nav.focus, PACKS);
        // Another pack starts the columns right of it at their tops (sound,
        // then Other mods); Up wraps.
        press(&mut nav, &mut s, Intent::Down);
        assert_eq!(nav.pick, [4, 0, 0]);
        press(&mut nav, &mut s, Intent::Down);
        assert_eq!(nav.pick, [5, 0, 0]);
        press(&mut nav, &mut s, Intent::Down);
        press(&mut nav, &mut s, Intent::Up);
        assert_eq!(nav.pick[PACKS], 5);
        // A mod with no options: Right shows its (empty) settings, Left leaves.
        press(&mut nav, &mut s, Intent::Right);
        press(&mut nav, &mut s, Intent::Right);
        assert_eq!(nav.focus, OPTIONS);
        assert!(!press(&mut nav, &mut s, Intent::Right));
        press(&mut nav, &mut s, Intent::Left);
        assert_eq!(nav.focus, MODS);
    }

    #[test]
    fn a_pack_in_a_pack_and_a_mod_in_two() {
        // A catalogue of the test's: qol holds res and skip-movies, visual
        // holds skip-movies too.
        fn members(p: Pack) -> &'static [Member] {
            match p {
                Pack::Qol => &[Member::Pack(Pack::Res), Member::Mod(Mod::SkipMovies)],
                Pack::Res => &[Member::Mod(Mod::FillWindow)],
                Pack::Visual => &[Member::Mod(Mod::SkipMovies), Member::Mod(Mod::FineTerrain)],
                Pack::Sound => &[Member::Mod(Mod::HiFiAudio), Member::Mod(Mod::PositionalAudio)],
                Pack::Gameplay => &[Member::Mod(Mod::Carve)],
                Pack::Camera => &[Member::Mod(Mod::PhotoMode)],
                Pack::Post => &[Member::Mod(Mod::Bloom), Member::Mod(Mod::AmbientOcclusion), Member::Mod(Mod::Reflections), Member::Mod(Mod::SnowSpray)],
                Pack::Remaster => &[Member::Mod(Mod::SmoothRiders)],
            }
        }
        let (qol, res, visual) = (Group::Pack(Pack::Qol), Group::Pack(Pack::Res), Group::Pack(Pack::Visual));
        let mut nav = ModsNav::default();
        let [packs, ..] = columns_in(&mut nav, members);
        // The inner pack sits under the outer one, a row of its own.
        assert_eq!(packs, [Row::Original, Row::Group(qol, 0), Row::Group(res, 1), Row::Group(visual, 0), Row::Group(Group::Pack(Pack::Sound), 0), Row::Group(Group::Pack(Pack::Gameplay), 0), Row::Group(Group::Pack(Pack::Camera), 0), Row::Group(Group::Pack(Pack::Post), 0), Row::Group(Group::Pack(Pack::Remaster), 0), Row::Group(Group::Other, 0)]);
        // The outer pack's mods are flattened, the inner's marked with it.
        nav.pick = [1, 0, 0];
        assert_eq!(columns_in(&mut nav, members)[MODS], [Row::Mod(Mod::FillWindow, Some(Pack::Res)), Row::Mod(Mod::SkipMovies, None)]);
        nav.pick = [2, 0, 0];
        assert_eq!(columns_in(&mut nav, members)[MODS], [Row::Mod(Mod::FillWindow, None)]);
        nav.pick = [3, 0, 0];
        assert_eq!(columns_in(&mut nav, members)[MODS], [Row::Mod(Mod::SkipMovies, None), Row::Mod(Mod::FineTerrain, None)]);
        assert_eq!(unpacked(members), [Mod::NoHud, Mod::LowGravity, Mod::HdTextures, Mod::SoftSeams, Mod::SharpTextures, Mod::SmoothLightmaps, Mod::FarDetail, Mod::InputRemap, Mod::CleanEdges, Mod::SharpShadows, Mod::Autosave, Mod::FastLoads, Mod::Unlocks, Mod::Cheats, Mod::UltrawideHud, Mod::FieldOfView, Mod::ReplayCamera, Mod::Online, Mod::LogicRate, Mod::RailMagnet, Mod::CoyoteTime, Mod::Checkpoint, Mod::CrispUi, Mod::MapEdit, Mod::ShopPreview]);
    }

    #[test]
    fn a_text_option_is_typed_not_stepped() {
        let mut s = Settings::default();
        let k = Mod::Online.options().iter().position(|o| o.key == "name").unwrap();
        let row = Row::ModOption(Mod::Online, k);
        assert_eq!(text_option(row), Some((Mod::Online, "name")));
        assert_eq!(text_option(Row::ModOption(Mod::Online, 2)), None, "host is a switch");
        assert!(!change(row, &mut s, Run::default(), 1));
        assert!(!change(row, &mut s, Run::default(), 0));
        assert_eq!(view(row, &s, Run::default()).when, When::NextJoin);
        let mut t = String::from("An");
        typed(&mut t, "n\u{8}!\n");
        assert_eq!(t, "Ann!");
        typed(&mut t, &"x".repeat(MAX_TEXT));
        assert_eq!(t.chars().count(), MAX_TEXT);
    }

    #[test]
    fn the_online_name_is_reached_from_the_mods_tab() {
        // The path the evidence's script takes (`docs/settings.md`): the
        // gameplay pack (after the original game's row), its eighth mod,
        // its fourth option.
        let (mut nav, mut s) = (ModsNav::default(), Settings::default());
        let presses = [[Intent::Down; 5].as_slice(), &[Intent::Right], &[Intent::Down; 7], &[Intent::Right], &[Intent::Down; 3]].concat();
        for i in presses {
            mods_press(&mut nav, &mut s, Run::default(), i);
        }
        assert_eq!(text_row(&nav), Some((Mod::Online, "name")));
    }
}
