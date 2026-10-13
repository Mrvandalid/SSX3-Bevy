//! What the settings overlay shows and changes, apart from drawing it: its
//! tabs, their rows, each row's text and what a press does to the
//! settings (`crate::settings::Settings`). Plain logic, tested here.

use std::collections::BTreeSet;

use ssx3_mods::{Kind, Mod, ModSet, Pack};

use crate::debug::Item;
use crate::display::{RenderScale, WindowKind};
use crate::settings::Settings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Display,
    Mods,
    Debug,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Display, Tab::Mods, Tab::Debug];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Display => "display",
            Tab::Mods => "mods",
            Tab::Debug => "debug",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Tab::Display => "Display",
            Tab::Mods => "Mods",
            Tab::Debug => "Debug",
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
    /// No mod at all: the game.
    Original,
    Pack(Pack),
    Mod(Mod),
    /// A mod's option (`Mod::options`, by place), under the mod while
    /// it's on.
    ModOption(Mod, usize),
    /// Every debug drawing off: the game's picture.
    NoDebug,
    Debug(Item),
}

impl Row {
    /// The tab's rows; on the mods tab, each mod on followed by its
    /// options.
    pub fn of(tab: Tab, s: &Settings) -> Vec<Row> {
        match tab {
            Tab::Display => vec![Row::Window, Row::Size, Row::Vsync, Row::Cap, Row::Scale, Row::AuthenticRate],
            Tab::Mods => {
                let on = mods_on(s);
                let mods = Mod::ALL.into_iter().flat_map(|m| std::iter::once(Row::Mod(m)).chain((0..if on.on(m) { m.options().len() } else { 0 }).map(move |k| Row::ModOption(m, k))));
                std::iter::once(Row::Original).chain(Pack::ALL.map(Row::Pack)).chain(mods).collect()
            }
            Tab::Debug => std::iter::once(Row::NoDebug).chain(Item::ALL.map(Row::Debug)).collect(),
        }
    }
}

/// The window sizes offered (the present one joins them if it isn't one).
pub const SIZES: [(u32, u32); 8] = [(1024, 768), (1280, 720), (1280, 960), (1366, 768), (1600, 900), (1920, 1080), (2560, 1440), (3840, 2160)];
/// The frame caps offered (the present one joins them if it isn't one).
pub const CAPS: [Option<u32>; 7] = [None, Some(30), Some(50), Some(60), Some(120), Some(144), Some(240)];
/// The render scales offered (`crate::present`), lowest first.
pub const SCALES: [RenderScale; 6] = [RenderScale::Authentic, RenderScale::Scale(0.5), RenderScale::Scale(0.75), RenderScale::Scale(1.0), RenderScale::Scale(1.5), RenderScale::Scale(2.0)];

/// When a change takes effect, or why it can't be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Live,
    /// The window's size, kept while the window isn't windowed.
    Windowed,
    /// No setting needs it now (the render scale applies at once); kept
    /// for one that will.
    #[allow(dead_code)]
    Restart,
    NextRace,
    /// Can't be changed in this run: the reason.
    Fixed(&'static str),
}

impl When {
    pub fn text(self) -> &'static str {
        match self {
            When::Live => "applies at once",
            When::Windowed => "used when windowed",
            When::Restart => "applies on restart",
            When::NextRace => "applies next race",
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
    /// A line under it: what it does.
    pub about: String,
    pub when: When,
    /// The values offered but not made yet ("not yet").
    pub not_yet: Option<&'static str>,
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
    } else {
        When::Live
    }
}

pub fn view(row: Row, s: &Settings, run: Run) -> View {
    let d = s.effective();
    let plain = |label: &str, value: String, on: Option<bool>, about: &str, when: When| View { label: label.into(), value, on, about: about.into(), when, not_yet: None };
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
            about: "The resolution the picture is drawn at: a share of the window's, or the PS2's 512 x 512 frame, unfiltered.".into(),
            when: When::Live,
            not_yet: None,
        },
        Row::AuthenticRate => plain("Authentic 50 Hz rate", on_off(d.authentic_rate), Some(d.authentic_rate), "One picture per 50 Hz frame, as the PAL game draws.", When::Live),
        Row::Original => {
            let on = mods_on(s).is_faithful();
            let flags = !s.flag_mods.is_faithful();
            View {
                label: "Original game (all mods off)".into(),
                value: String::new(),
                on: Some(on),
                about: if flags { format!("Switches off every mod but --mod's ({}), on for this run.", s.flag_mods) } else { "The port as the game is: no mod on.".into() },
                when: When::Live,
                not_yet: None,
            }
        }
        Row::Pack(p) => {
            let mods = p.mods();
            let on_now = mods_on(s);
            let on = mods.iter().all(|&m| on_now.on(m));
            let names: Vec<&str> = mods.iter().map(|m| m.name()).collect();
            let fixed = mods.iter().all(|m| s.flag_mods.on(*m));
            View {
                label: format!("Pack: {}", p.name()),
                value: String::new(),
                on: Some(on),
                about: format!("{} ({})", p.summary(), names.join(", ")),
                when: if fixed { When::Fixed("on by --mod for this run") } else { mods_when(&mods, run) },
                not_yet: None,
            }
        }
        Row::Mod(m) => {
            let on = mods_on(s).on(m);
            View {
                label: m.name().into(),
                value: kind_text(m.kind()).into(),
                on: Some(on),
                about: m.summary().into(),
                when: if s.flag_mods.on(m) { When::Fixed("on by --mod for this run") } else { mods_when(&BTreeSet::from([m]), run) },
                not_yet: None,
            }
        }
        Row::ModOption(m, k) => {
            let o = &m.options()[k];
            View {
                label: format!("    {}", o.label),
                value: o.text(s.mod_options.get(m, o.key)),
                on: None,
                about: o.about.into(),
                when: mods_when(&BTreeSet::from([m]), Run { trace: false }),
                not_yet: None,
            }
        }
        Row::NoDebug => plain("No debug drawing (the game's picture)", String::new(), Some(!s.debug_view().any()), "Switches every drawing and readout below off.", When::Live),
        Row::Debug(i) => plain(i.label(), String::new(), Some(s.debug_view().get(i)), i.about(), When::Live),
    }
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
    if !view(row, s, run).enabled() {
        return false;
    }
    let d = s.effective();
    let step_or_on = if step == 0 { 1 } else { step };
    let before = (s.display, s.mods.clone(), s.mod_options.clone(), s.overrides.clone(), s.debug, s.debug_flags);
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
        Row::Original => s.mods.clear(),
        Row::Pack(p) => {
            let mut file = file_mods(s);
            let on_now = mods_on(s);
            if p.mods().iter().all(|&m| on_now.on(m)) {
                file.retain(|m| !p.mods().contains(m));
            } else {
                file.extend(p.mods().iter().filter(|m| !flag_mods(s).contains(m)));
            }
            s.mods = canonical(&file);
        }
        Row::Mod(m) => {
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
        Row::Debug(i) => {
            let on = s.debug_view().get(i);
            s.debug.set(i, !on);
            s.debug_flags.set(i, false);
        }
    }
    (s.display, s.mods.clone(), s.mod_options.clone(), s.overrides.clone(), s.debug, s.debug_flags) != before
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
        assert_eq!(view(Row::Original, &s, run).on, Some(true));
        change(Row::Mod(Mod::SkipMovies), &mut s, run, 0);
        // A pack held whole is written as the pack.
        assert_eq!(s.mods, ["qol"]);
        assert_eq!(view(Row::Pack(Pack::Qol), &s, run).on, Some(true));
        change(Row::Mod(Mod::NoHud), &mut s, run, 0);
        assert_eq!(s.mods, ["qol", "no-hud"]);
        change(Row::Pack(Pack::Qol), &mut s, run, 0);
        assert_eq!(s.mods, ["no-hud"]);
        assert_eq!(view(Row::Mod(Mod::LowGravity), &s, run).when, When::NextRace);
        assert_eq!(view(Row::Mod(Mod::NoHud), &s, run).when, When::Live);
        change(Row::Original, &mut s, run, 0);
        assert!(s.mods.is_empty());
        assert!(mods_on(&s).is_faithful());
    }

    #[test]
    fn a_trace_refuses_gameplay_mods_and_flags_stay_on() {
        let mut s = Settings::default();
        let trace = Run { trace: true };
        assert!(!change(Row::Mod(Mod::LowGravity), &mut s, trace, 0));
        assert!(change(Row::Mod(Mod::NoHud), &mut s, trace, 0));
        s.flag_mods = ModSet::parse("skip-movies").unwrap();
        assert!(!view(Row::Mod(Mod::SkipMovies), &s, Run::default()).enabled());
        assert!(!view(Row::Pack(Pack::Qol), &s, Run::default()).enabled());
        change(Row::Original, &mut s, Run::default(), 0);
        assert!(s.mods.is_empty());
        assert_eq!(view(Row::Mod(Mod::SkipMovies), &s, Run::default()).on, Some(true));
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
        assert_eq!(Row::of(Tab::Debug, &s).len(), 1 + Item::ALL.len());
        assert_eq!(Tab::from_name("debug"), Some(Tab::Debug));
        assert_eq!(Tab::Mods.step(1), Tab::Debug);
    }

    #[test]
    fn a_mods_options_show_while_it_is_on() {
        let mut s = Settings::default();
        let run = Run::default();
        let options = |s: &Settings| Row::of(Tab::Mods, s).into_iter().filter(|r| matches!(r, Row::ModOption(..))).count();
        assert_eq!(options(&s), 0);
        change(Row::Pack(Pack::Visual), &mut s, run, 0);
        assert_eq!(s.mods, ["visual"]);
        let rows = Row::of(Tab::Mods, &s);
        let at = rows.iter().position(|&r| r == Row::Mod(Mod::FineTerrain)).unwrap();
        assert_eq!(&rows[at + 1..at + 3], &[Row::ModOption(Mod::FineTerrain, 0), Row::ModOption(Mod::FineTerrain, 1)]);
        assert_eq!(view(Row::ModOption(Mod::FineTerrain, 0), &s, run).value, "4x");
        assert!(change(Row::ModOption(Mod::FineTerrain, 0), &mut s, run, 1));
        assert_eq!(s.mod_options.get(Mod::FineTerrain, "detail"), 8.0);
        assert!(change(Row::ModOption(Mod::FineTerrain, 1), &mut s, run, -1));
        assert_eq!(view(Row::ModOption(Mod::FineTerrain, 1), &s, run).value, "75 m");
        assert_eq!(view(Row::ModOption(Mod::FineTerrain, 1), &s, run).when, When::Live);
        // Off: the rows go, the values stay.
        change(Row::Mod(Mod::FineTerrain), &mut s, run, 0);
        assert_eq!(options(&s), 0);
        assert_eq!(s.mod_options.get(Mod::FineTerrain, "detail"), 8.0);
    }

    #[test]
    fn every_mod_and_pack_has_a_row() {
        let rows = Row::of(Tab::Mods, &Settings::default());
        assert_eq!(rows.len(), 1 + Pack::ALL.len() + Mod::ALL.len());
        assert_eq!(Tab::from_name("Mods"), Some(Tab::Mods));
        assert_eq!(Tab::Display.step(-1), Tab::Debug);

    }
}
