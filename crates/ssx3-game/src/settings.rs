//! The player's settings file (`docs/settings.md`): the display settings
//! (`crate::display`) and the mods to switch on (`docs/mods.md`). A small
//! TOML file in the user's config folder ([`default_path`]), or the one
//! `--settings` names; `--no-settings` ignores it.
//!
//! A missing file is the defaults (no mod: the game; the port's display).
//! An entry that is unknown or bad is warned about and left at its
//! default; a file that doesn't parse at all, the same for all of it.
//! [`Settings::save`] writes it atomically (a temporary file renamed over
//! it), for the settings overlay (`crate::ui::overlay`).
//!
//! The faithful checks never read it: `ssx3-race`'s tools and tests don't
//! link this crate, and `--trace`, `--screenshot` and `--frames` runs
//! ignore the file unless `--settings` names one ([`Choice`]), so what
//! agents render stays reproducible.

use std::path::{Path, PathBuf};

use bevy::prelude::Resource;
use ssx3_mods::{Mod, ModSet, OptionKind, Options};

use crate::ui::debug::{DebugView, Item};
use crate::display::{self, Display, Overrides, RenderScale, WindowKind};

/// The folder in the user's config folder, and the file in it.
pub const DIR_NAME: &str = "ssx3-port";
pub const FILE_NAME: &str = "settings.toml";

/// The settings file's usual place: `%APPDATA%\ssx3-port\settings.toml` on
/// Windows, `$XDG_CONFIG_HOME/ssx3-port/settings.toml` (or `~/.config/…`)
/// elsewhere, `~/Library/Application Support/ssx3-port/…` on macOS.
pub fn default_path() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    base.map(|b| b.join(DIR_NAME).join(FILE_NAME))
}

/// The settings for the run: the file's (what a save writes) and the
/// command line's display flags over them.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// The file these came from and a save writes; `None` when the run
    /// ignores the file (`--no-settings`, a reproducible run).
    pub path: Option<PathBuf>,
    /// The file's display settings.
    pub display: Display,
    /// The file's mods and packs, by name (each one known).
    pub mods: Vec<String>,
    /// The file's mods' options (`[mods.options.<mod>]`), those not given
    /// at their defaults.
    pub mod_options: Options,
    /// The command line's display flags, over [`Self::display`] for this
    /// run only. The overlay, setting a value, clears its override.
    pub overrides: Overrides,
    /// The command line's mods (`--mod`): on for this run whatever the
    /// file says, never saved (the overlay shows them on and fixed).
    pub flag_mods: ModSet,
    /// The file's debug drawings and readouts (`crate::ui::debug`), all off by
    /// default.
    pub debug: DebugView,
    /// Those `--debug` (or `--bones`) turns on for this run, over
    /// [`Self::debug`]; the overlay, setting one, clears its flag.
    pub debug_flags: DebugView,
    /// The settings overlay's own colour (`[overlay]`).
    pub overlay: OverlayColour,
    /// The pads' own settings (`[input]`): the mods' Select layer.
    pub input: InputSettings,
    /// Where the game's data is (`[game]`): the first-run screen's choice
    /// (`crate::setup`).
    pub game: GameSettings,
    /// Whether the port checks for updates (`[updates]`, `docs/updates.md`).
    pub updates: UpdateSettings,
}

/// `[updates]`: whether the port may look for a newer version at its
/// start (it contacts the internet: asked once, at the first start), and
/// the feed it reads (`ssx3_update::DEFAULT_FEED` unless given).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateSettings {
    /// `None`: not asked yet.
    pub check: Option<bool>,
    pub url: Option<String>,
}

/// `[game]`: the folder the game was installed in (`data`), or the disc
/// image it plays from (`iso`); the first-run screen writes one of them
/// (`docs/install-plan.md`). An install folder wins when both are given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameSettings {
    pub data: Option<PathBuf>,
    pub iso: Option<PathBuf>,
}

/// How the Select layer (`crate::ui::select_layer`) takes a mod's action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectMode {
    /// A tap of Select, then the button; or Select held with the button.
    #[default]
    Both,
    /// Only a tap of Select, then the button.
    Latch,
    /// Only Select held with the button.
    Hold,
}

impl SelectMode {
    pub const ALL: [SelectMode; 3] = [SelectMode::Both, SelectMode::Latch, SelectMode::Hold];

    pub fn name(self) -> &'static str {
        match self {
            SelectMode::Both => "both",
            SelectMode::Latch => "latch",
            SelectMode::Hold => "hold",
        }
    }

    pub fn from_name(s: &str) -> Option<SelectMode> {
        SelectMode::ALL.into_iter().find(|m| m.name().eq_ignore_ascii_case(s))
    }
}

/// `[input]`: the Select layer's way and how long a tap of Select waits for
/// its button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputSettings {
    pub select_layer: SelectMode,
    /// Tenths of a second, 5-100.
    pub select_timeout: u8,
}

impl Default for InputSettings {
    fn default() -> Self {
        InputSettings { select_layer: SelectMode::Both, select_timeout: 20 }
    }
}

impl InputSettings {
    /// The timeout in seconds.
    pub fn timeout(self) -> f32 {
        f32::from(self.select_timeout) / 10.0
    }
}

/// The settings overlay's panel colour, as HSL, and how opaque it is (the
/// strip a little more).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayColour {
    /// Degrees, 0-350 by 10.
    pub hue: u16,
    /// Percent, 0-100 by 5.
    pub saturation: u8,
    /// Percent, 0-50 by 1.
    pub lightness: u8,
    /// Percent, 30-100 by 5.
    pub opacity: u8,
}

impl Default for OverlayColour {
    /// The panel's dark blue (sRGB 0.03, 0.045, 0.08), 85% opaque.
    fn default() -> Self {
        OverlayColour { hue: 220, saturation: 45, lightness: 6, opacity: 85 }
    }
}

impl OverlayColour {
    /// The panel's colour, with alpha `a`.
    pub fn color(self, a: f32) -> bevy::color::Color {
        bevy::color::Color::hsla(f32::from(self.hue), f32::from(self.saturation) / 100.0, f32::from(self.lightness) / 100.0, a)
    }

    /// Its opacity, 0-1.
    pub fn opacity(self) -> f32 {
        f32::from(self.opacity) / 100.0
    }
}

/// Where a run's settings come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// `--settings <path>`: that file, whatever the run.
    Named(PathBuf),
    /// The usual file, if there is a usual place.
    Usual(Option<PathBuf>),
    /// None: the defaults (`--no-settings`, or a `--trace`, `--screenshot`
    /// or `--frames` run, which stays reproducible).
    Ignored,
}

impl Choice {
    /// `named` is `--settings`'s path, `none` whether `--no-settings` was
    /// given, `reproducible` whether the run is one agents compare
    /// (`--trace`, `--screenshot`, `--frames`).
    pub fn of(named: Option<PathBuf>, none: bool, reproducible: bool, usual: Option<PathBuf>) -> Result<Choice, String> {
        match (named, none) {
            (Some(_), true) => Err("--settings and --no-settings together".into()),
            (Some(p), false) => Ok(Choice::Named(p)),
            (None, true) => Ok(Choice::Ignored),
            (None, false) if reproducible => Ok(Choice::Ignored),
            (None, false) => Ok(Choice::Usual(usual)),
        }
    }
}

impl Settings {
    /// Reads the settings `choice` names; warnings go to stderr (the log
    /// isn't up yet when the command line is read).
    pub fn choose(choice: Choice) -> Settings {
        match choice {
            Choice::Ignored | Choice::Usual(None) => Settings::default(),
            Choice::Named(p) | Choice::Usual(Some(p)) => {
                let (s, warnings) = Settings::load(&p);
                for w in warnings {
                    eprintln!("warning: settings {}: {w}", p.display());
                }
                s
            }
        }
    }

    /// The file at `path` (the defaults if it isn't there), with what was
    /// wrong in it.
    pub fn load(path: &Path) -> (Settings, Vec<String>) {
        let (mut s, warnings) = match std::fs::read_to_string(path) {
            Ok(text) => Settings::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Settings::default(), Vec::new()),
            Err(e) => (Settings::default(), vec![format!("can't be read ({e}); using the defaults")]),
        };
        s.path = Some(path.to_path_buf());
        (s, warnings)
    }

    /// The settings in `text`, and a warning for each entry left at its
    /// default.
    pub fn parse(text: &str) -> (Settings, Vec<String>) {
        let mut s = Settings::default();
        let mut warn = Vec::new();
        let table: toml::Table = match text.parse() {
            Ok(t) => t,
            Err(e) => {
                warn.push(format!("isn't TOML ({}); using the defaults", e.message()));
                return (s, warn);
            }
        };
        for (key, value) in &table {
            match key.as_str() {
                // The list alone (`mods = [...]`, as written before the
                // options), or a table of the list and the mods' options
                // (`[mods]`, `on = [...]`, `[mods.options.<mod>]`).
                "mods" => match value.as_table() {
                    Some(t) => {
                        for (key, value) in t {
                            match key.as_str() {
                                "on" => s.mods = parse_mods(value, &mut warn),
                                "options" => match value.as_table() {
                                    Some(t) => parse_options(t, &mut s.mod_options, &mut warn),
                                    None => warn.push("mods.options: expected a table ([mods.options.<mod>])".into()),
                                },
                                _ => warn.push(format!("mods.{key}: unknown key, ignored")),
                            }
                        }
                    }
                    None => s.mods = parse_mods(value, &mut warn),
                },
                "display" => match value.as_table() {
                    Some(t) => parse_display(t, &mut s.display, &mut warn),
                    None => warn.push("display: expected a table ([display])".into()),
                },
                "overlay" => match value.as_table() {
                    Some(t) => parse_overlay(t, &mut s.overlay, &mut warn),
                    None => warn.push("overlay: expected a table ([overlay])".into()),
                },
                "input" => match value.as_table() {
                    Some(t) => parse_input(t, &mut s.input, &mut warn),
                    None => warn.push("input: expected a table ([input])".into()),
                },
                "debug" => match value.as_table() {
                    Some(t) => parse_debug(t, &mut s.debug, &mut warn),
                    None => warn.push("debug: expected a table ([debug])".into()),
                },
                "game" => match value.as_table() {
                    Some(t) => parse_game(t, &mut s.game, &mut warn),
                    None => warn.push("game: expected a table ([game])".into()),
                },
                "updates" => match value.as_table() {
                    Some(t) => parse_updates(t, &mut s.updates, &mut warn),
                    None => warn.push("updates: expected a table ([updates])".into()),
                },
                _ => warn.push(format!("unknown key {key:?}, ignored")),
            }
        }
        migrate_vector_font(&mut s, &mut warn);
        (s, warn)
    }

    /// The display settings in force: the file's, the flags over them.
    pub fn effective(&self) -> Display {
        self.overrides.apply(self.display)
    }

    /// The debug drawings on in the run: the file's, the flags' over them.
    pub fn debug_view(&self) -> DebugView {
        self.debug.or(self.debug_flags)
    }

    /// The file's mods as a set (its names were checked as it was read).
    pub fn mod_set(&self) -> ModSet {
        let mut set = ModSet::default();
        for n in &self.mods {
            if let Ok(m) = ModSet::parse(n) {
                set.extend(m);
            }
        }
        set
    }

    /// The file's text for these settings (not the flags').
    pub fn to_toml(&self) -> String {
        let d = &self.display;
        let quote = |s: &str| toml::Value::String(s.to_string()).to_string();
        let mods: Vec<String> = self.mods.iter().map(|m| quote(m)).collect();
        // Every mod's options at their values (a mod off ignores its own).
        let options: String = Mod::ALL
            .into_iter()
            .filter(|m| !m.options().is_empty())
            .map(|m| {
                let value = |o: &ssx3_mods::ModOption| match o.kind {
                    OptionKind::Text { .. } => quote(self.mod_options.text(m, o.key)),
                    OptionKind::Switch => (self.mod_options.get(m, o.key) != 0.0).to_string(),
                    OptionKind::Named(_) => quote(&o.text(self.mod_options.get(m, o.key))),
                    _ => self.mod_options.get(m, o.key).to_string(),
                };
                let lines: String = m.options().iter().map(|o| format!("# {} ({})\n{} = {}\n", o.about, option_values(o.kind, o.unit), o.key, value(o))).collect();
                format!("\n[mods.options.{}]\n{lines}", m.name())
            })
            .collect();
        let scale = match d.render_scale {
            RenderScale::Authentic => quote("authentic"),
            RenderScale::Scale(v) => format!("{v:?}"),
        };
        // Where the game's data is: the first-run screen's choice.
        let line = |k: &str, p: &Option<PathBuf>| p.as_ref().map_or(String::new(), |p| format!("{k} = {}\n", quote(&p.to_string_lossy())));
        let game = match (&self.game.data, &self.game.iso) {
            (None, None) => String::new(),
            (data, iso) => format!("# Where the game's data is: the folder it was installed in, or the PS2 disc image it plays from.\n[game]\n{}{}\n", line("data", data), line("iso", iso)),
        };
        // Updates: asked at the first start; the feed only when not the usual.
        let updates = format!(
            "# Look for a newer version of the port at each start (it contacts the internet; docs/updates.md).\n[updates]\n{}{}\n",
            match self.updates.check {
                Some(c) => format!("check = {c}\n"),
                None => "# check = true or false: asked at the next start\n".into(),
            },
            self.updates.url.as_ref().map_or(String::new(), |u| format!("url = {}\n", quote(u))),
        );
        format!(
            "# The SSX 3 port's settings (docs/settings.md).\n\
             {}{}\
             [mods]\n\
             # Mods and packs to switch on (docs/mods.md; `ssx3-game --mod list`).\n\
             on = [{}]\n\
             {}\n\
             [display]\n\
             # windowed, borderless or fullscreen\n\
             window = {}\n\
             # The window's size in windowed mode.\n\
             width = {}\n\
             height = {}\n\
             vsync = {}\n\
             # Pictures a second at most; 0 for no cap. The logic ticks at 60 Hz whatever.\n\
             fps_cap = {}\n\
             # 1.0 = the window's resolution, or \"authentic\" (the game's 512 x 512 frame, unfiltered); 0.25-4.0.\n\
             render_scale = {}\n\
             # The game's picture rate: one picture per 50 Hz frame.\n\
             authentic_rate = {}\n\
             # \"smooth\" (what moves drawn between its last two ticks) or \"tick\" (each 60 Hz tick as it stands, as the PS2's).\n\
             motion = {}\n\
             \n\
             # The settings overlay's colour (HSL: hue 0-359, saturation 0-100, lightness 0-50) and its opacity (30-100).\n\
             [overlay]\n\
             hue = {}\n\
             saturation = {}\n\
             lightness = {}\n\
             opacity = {}\n\
             \n\
             # The mods' Select layer (docs/mods.md): \"both\" (a tap of Select then the button, or Select held with it), \"latch\" or \"hold\";\n\
             # how long a tap waits for its button (s, 0.5-10).\n\
             [input]\n\
             select_layer = {}\n\
             select_timeout = {}\n\
             \n\
             # The port's debug drawings and readouts, none of them the game's: all off by default.\n\
             [debug]\n\
             {}",
            game,
            updates,
            mods.join(", "),
            options,
            quote(d.window.name()),
            d.size.0,
            d.size.1,
            d.vsync,
            d.fps_cap.unwrap_or(0),
            scale,
            d.authentic_rate,
            quote(d.motion.name()),
            self.overlay.hue,
            self.overlay.saturation,
            self.overlay.lightness,
            self.overlay.opacity,
            quote(self.input.select_layer.name()),
            self.input.timeout(),
            Item::ALL.map(|i| format!("{} = {}\n", i.key(), self.debug.get(i))).concat(),
        )
    }

    /// Writes the file (not the flags') if the run has one: to a temporary
    /// file beside it, renamed over it, so a crash never leaves half a file.
    /// `Ok(false)` when the run has no file (`--no-settings`, a
    /// reproducible run).
    pub fn save(&self) -> std::io::Result<bool> {
        let Some(path) = &self.path else { return Ok(false) };
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let mut tmp = path.clone().into_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, self.to_toml())?;
        std::fs::rename(&tmp, path)?;
        Ok(true)
    }
}

fn parse_mods(value: &toml::Value, warn: &mut Vec<String>) -> Vec<String> {
    let names: Vec<&str> = match value {
        toml::Value::String(s) => s.split(',').collect(),
        toml::Value::Array(a) => a
            .iter()
            .filter_map(|v| {
                let n = v.as_str();
                if n.is_none() {
                    warn.push(format!("mods: {v} isn't a name, ignored"));
                }
                n
            })
            .collect(),
        v => {
            warn.push(format!("mods: expected a list of names, not {v}"));
            return Vec::new();
        }
    };
    let mut out: Vec<String> = Vec::new();
    for n in names.into_iter().map(str::trim).filter(|n| !n.is_empty()) {
        // The old `vector-font` mod, now crisp-ui's `font` option: kept as
        // its name until `migrate_vector_font` turns it into crisp-ui.
        if n == VECTOR_FONT {
            if !out.iter().any(|o| o == n) {
                out.push(n.to_string());
            }
            continue;
        }
        match ModSet::parse(n) {
            Ok(_) if !out.iter().any(|o| o == n) => out.push(n.to_string()),
            Ok(_) => {}
            Err(_) => warn.push(format!("mods: no mod or pack named {n:?}, ignored (`ssx3-game --mod list`)")),
        }
    }
    out
}

/// The mod `vector-font` was before it became `crisp-ui`'s `font` option.
const VECTOR_FONT: &str = "vector-font";

/// A file written when `vector-font` was a mod of its own: its name in the
/// list becomes `crisp-ui` with `font = "orbitron"` (unless the file gives
/// crisp-ui's `font`, or `[mods.options.vector-font]` a face), with a
/// warning; the file is written the new way when next saved.
fn migrate_vector_font(s: &mut Settings, warn: &mut Vec<String>) {
    let Some(at) = s.mods.iter().position(|n| n == VECTOR_FONT) else { return };
    s.mods.remove(at);
    let crisp = Mod::CrispUi.name();
    if !s.mods.iter().any(|n| n == crisp) {
        s.mods.insert(at, crisp.to_string());
    }
    if s.mod_options.get(Mod::CrispUi, "font") == 0.0 {
        let _ = s.mod_options.set_named(Mod::CrispUi, "font", "orbitron");
    }
    warn.push(format!("mods: {VECTOR_FONT:?} is now crisp-ui's font option: crisp-ui on with font = {:?}", Mod::CrispUi.option("font").map_or(String::new(), |o| o.text(s.mod_options.get(Mod::CrispUi, "font")))));
}

/// `[mods.options.vector-font]`'s options as crisp-ui's (`font_hud`,
/// `font_menus`, `font_weight`, `font_size`, `font_spacing`; a face as
/// `font`).
fn migrate_vector_font_options(t: &toml::Table, options: &mut Options, warn: &mut Vec<String>) {
    let m = Mod::CrispUi;
    for (key, v) in t {
        let r = match (key.as_str(), v) {
            ("hud" | "menus", toml::Value::Boolean(b)) => options.set(m, &format!("font_{key}"), if *b { 1.0 } else { 0.0 }),
            ("hud_face" | "menu_face", toml::Value::String(face)) => match face.as_str() {
                "Orbitron" => options.set_named(m, "font", "orbitron"),
                "Exo 2" => options.set_named(m, "font", "exo2"),
                other => Err(format!("no face {other:?}")),
            },
            ("weight" | "size", toml::Value::Float(f)) => options.set(m, &format!("font_{key}"), *f as f32),
            ("weight" | "size", toml::Value::Integer(i)) => options.set(m, &format!("font_{key}"), *i as f32),
            ("spacing", toml::Value::String(t)) => options.set_named(m, "font_spacing", t),
            _ => Err("unknown option".to_string()),
        };
        if let Err(e) = r {
            warn.push(format!("mods.options.{VECTOR_FONT}.{key}: {e}; left at its default"));
        }
    }
    warn.push(format!("mods.options.{VECTOR_FONT}: now crisp-ui's font options (font, font_hud, font_menus, font_weight, font_size, font_spacing)"));
}

/// `[mods.options.<mod>]`: each mod's option values.
fn parse_options(t: &toml::Table, options: &mut Options, warn: &mut Vec<String>) {
    for (name, v) in t {
        if name == VECTOR_FONT
            && let Some(t) = v.as_table()
        {
            migrate_vector_font_options(t, options, warn);
            continue;
        }
        let Some(m) = Mod::from_name(name) else {
            warn.push(format!("mods.options.{name}: no mod named {name:?}, ignored"));
            continue;
        };
        let Some(t) = v.as_table() else {
            warn.push(format!("mods.options.{name}: expected a table"));
            continue;
        };
        for (key, v) in t {
            let r = match (m.option(key).map(|o| o.kind), v) {
                (None, _) => Err("unknown option".to_string()),
                (Some(OptionKind::Text { .. }), toml::Value::String(t)) => options.set_text(m, key, t),
                (Some(OptionKind::Text { .. }), _) => Err("expected a text".to_string()),
                (Some(OptionKind::Named(_)), toml::Value::String(t)) => options.set_named(m, key, t),
                (Some(OptionKind::Named(names)), _) => Err(format!("expected one of {}", names.join(", "))),
                (Some(OptionKind::Switch), toml::Value::Boolean(b)) => options.set(m, key, if *b { 1.0 } else { 0.0 }),
                (Some(_), toml::Value::Float(f)) => options.set(m, key, *f as f32),
                (Some(_), toml::Value::Integer(i)) => options.set(m, key, *i as f32),
                (Some(_), _) => Err("expected a number".to_string()),
            };
            if let Err(e) = r {
                warn.push(format!("mods.options.{name}.{key}: {e}; left at its default"));
            }
        }
    }
}

/// An option's values, for the file's comment.
fn option_values(kind: OptionKind, unit: &str) -> String {
    let unit = if unit == "x" { "" } else { unit };
    match kind {
        OptionKind::Choice(list) => list.iter().map(|v| format!("{v}")).collect::<Vec<_>>().join(", "),
        OptionKind::Named(names) => names.iter().map(|n| format!("{n:?}")).collect::<Vec<_>>().join(", "),
        OptionKind::Range { min, max, .. } => format!("{min}-{max} {unit}"),
        OptionKind::Switch => "true or false".into(),
        OptionKind::Text { default } => format!("a text; {default:?} if not given"),
    }
}

fn parse_display(t:&toml::Table, d: &mut Display, warn: &mut Vec<String>) {
    for (key, v) in t {
        let r: Result<(), String> = (|| {
            match key.as_str() {
                "window" => {
                    let s = v.as_str().ok_or("expected a string")?;
                    d.window = WindowKind::from_name(s).ok_or_else(|| format!("{s:?}: windowed, borderless or fullscreen"))?;
                }
                "width" | "height" => {
                    let n = int(v)?;
                    let (w, h) = if key == "width" { (n, d.size.1) } else { (d.size.0, n) };
                    d.size = display::check_size(w, h)?;
                }
                "vsync" => d.vsync = v.as_bool().ok_or("expected true or false")?,
                "fps_cap" => {
                    d.fps_cap = match v {
                        toml::Value::String(s) => display::parse_cap(s)?,
                        v => display::check_cap(int(v)?)?,
                    }
                }
                "render_scale" => {
                    d.render_scale = match v {
                        toml::Value::String(s) => RenderScale::parse(s)?,
                        toml::Value::Float(f) => RenderScale::from_number(*f as f32)?,
                        toml::Value::Integer(i) => RenderScale::from_number(*i as f32)?,
                        _ => return Err("expected a number or \"authentic\"".into()),
                    }
                }
                "authentic_rate" => d.authentic_rate = v.as_bool().ok_or("expected true or false")?,
                "motion" => {
                    let s = v.as_str().ok_or("expected a string")?;
                    d.motion = display::Motion::from_name(s).ok_or_else(|| format!("{s:?}: smooth or tick"))?;
                }
                _ => return Err("unknown key".into()),
            }
            Ok(())
        })();
        if let Err(e) = r {
            warn.push(format!("display.{key}: {e}; left at its default"));
        }
    }
}

fn parse_overlay(t: &toml::Table, o: &mut OverlayColour, warn: &mut Vec<String>) {
    for (key, v) in t {
        let r: Result<(), String> = (|| {
            let n = int(v)?;
            let within = |lo: u32, hi: u32| if (lo..=hi).contains(&n) { Ok(n) } else { Err(format!("{n}: {lo}-{hi}")) };
            match key.as_str() {
                "hue" => o.hue = within(0, 359)? as u16,
                "saturation" => o.saturation = within(0, 100)? as u8,
                "lightness" => o.lightness = within(0, 50)? as u8,
                "opacity" => o.opacity = within(30, 100)? as u8,
                _ => return Err("unknown key".into()),
            }
            Ok(())
        })();
        if let Err(e) = r {
            warn.push(format!("overlay.{key}: {e}; left at its default"));
        }
    }
}

fn parse_input(t: &toml::Table, i: &mut InputSettings, warn: &mut Vec<String>) {
    for (key, v) in t {
        let r: Result<(), String> = match key.as_str() {
            "select_layer" => v.as_str().and_then(SelectMode::from_name).map(|m| i.select_layer = m).ok_or_else(|| format!("{v}: \"both\", \"latch\" or \"hold\"")),
            "select_timeout" => match v.as_float().or_else(|| v.as_integer().map(|n| n as f64)) {
                Some(s) if (0.5..=10.0).contains(&s) => {
                    i.select_timeout = (s * 10.0).round() as u8;
                    Ok(())
                }
                _ => Err(format!("{v}: 0.5-10 (s)")),
            },
            _ => Err("unknown key".into()),
        };
        if let Err(e) = r {
            warn.push(format!("input.{key}: {e}; left at its default"));
        }
    }
}

fn parse_game(t: &toml::Table, g: &mut GameSettings, warn: &mut Vec<String>) {
    for (key, v) in t {
        let path = v.as_str().filter(|p| !p.is_empty()).map(PathBuf::from);
        match (key.as_str(), path) {
            ("data", p @ Some(_)) => g.data = p,
            ("iso", p @ Some(_)) => g.iso = p,
            ("data" | "iso", None) => warn.push(format!("game.{key}: expected a path; ignored")),
            _ => warn.push(format!("game.{key}: unknown key, ignored")),
        }
    }
}

fn parse_updates(t: &toml::Table, u: &mut UpdateSettings, warn: &mut Vec<String>) {
    for (key, v) in t {
        match (key.as_str(), v) {
            ("check", toml::Value::Boolean(b)) => u.check = Some(*b),
            ("url", toml::Value::String(s)) if s.starts_with("https://") || s.starts_with("http://") => u.url = Some(s.clone()),
            ("check", _) => warn.push("updates.check: expected true or false; asked again".into()),
            ("url", _) => warn.push("updates.url: expected a web address; the usual one used".into()),
            _ => warn.push(format!("updates.{key}: unknown key, ignored")),
        }
    }
}

fn parse_debug(t: &toml::Table, d: &mut DebugView, warn: &mut Vec<String>) {
    for (key, v) in t {
        match (Item::ALL.into_iter().find(|i| i.key() == key), v.as_bool()) {
            (Some(i), Some(on)) => d.set(i, on),
            (Some(_), None) => warn.push(format!("debug.{key}: expected true or false; left off")),
            (None, _) => warn.push(format!("debug.{key}: unknown key, ignored")),
        }
    }
}

fn int(v: &toml::Value) -> Result<u32, String> {
    v.as_integer().and_then(|i| u32::try_from(i).ok()).ok_or_else(|| format!("{v}: expected a whole number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_the_defaults() {
        let (s, w) = Settings::parse("");
        assert!(w.is_empty());
        assert_eq!(s, Settings::default());
        assert!(s.mod_set().is_faithful());
        assert_eq!(s.effective(), Display::default());
    }

    #[test]
    fn a_full_file() {
        let text = "mods = [\"qol\", \"no-hud\"]\n[display]\nwindow = \"fullscreen\"\nwidth = 1280\nheight = 720\nvsync = false\nfps_cap = 144\nrender_scale = \"authentic\"\nauthentic_rate = true\nmotion = \"tick\"\n";
        let (s, w) = Settings::parse(text);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(s.mods, ["qol", "no-hud"]);
        assert!(s.mod_set().on(Mod::SkipMovies) && s.mod_set().on(Mod::NoHud));
        let d = s.display;
        assert_eq!((d.window, d.size, d.vsync, d.fps_cap, d.render_scale, d.authentic_rate), (WindowKind::Fullscreen, (1280, 720), false, Some(144), RenderScale::Authentic, true));
        assert_eq!(d.motion, display::Motion::Tick);
    }

    #[test]
    fn vector_font_becomes_crisp_ui_with_orbitron() {
        let (s, w) = Settings::parse("[mods]\non = [\"smooth-riders\", \"vector-font\"]\n");
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(s.mods, ["smooth-riders", "crisp-ui"]);
        assert_eq!(s.mod_options.get(Mod::CrispUi, "font"), 1.0);
        // Its options as crisp-ui's; a face named keeps its face; crisp-ui
        // already on stays once.
        let (s, w) = Settings::parse("[mods]\non = [\"crisp-ui\", \"vector-font\"]\n[mods.options.vector-font]\nhud = false\nhud_face = \"Exo 2\"\nweight = 100\n");
        assert_eq!(w.len(), 2, "{w:?}");
        assert_eq!(s.mods, ["crisp-ui"]);
        let o = &s.mod_options;
        assert_eq!((o.get(Mod::CrispUi, "font"), o.get(Mod::CrispUi, "font_hud"), o.get(Mod::CrispUi, "font_weight")), (2.0, 0.0, 100.0));
        // Written back the new way.
        let (again, w) = Settings::parse(&s.to_toml());
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(again.mods, ["crisp-ui"]);
    }

    #[test]
    fn bad_entries_fall_back() {
        let text = "colour = 3\nmods = [\"qol\", \"warp-speed\", 7]\n[display]\nwindow = \"huge\"\nwidth = 10\nheight = 720\nvsync = \"maybe\"\nfps_cap = 3\nrender_scale = 99.0\nmotion = \"blurry\"\nshiny = true\n";
        let (s, w) = Settings::parse(text);
        assert_eq!(w.len(), 10, "{w:#?}");
        assert_eq!(s.mods, ["qol"]);
        let d = Display { size: (1600, 720), ..Display::default() };
        assert_eq!(s.display, d);
    }

    #[test]
    fn debug_is_off_unless_asked() {
        assert!(!Settings::default().debug_view().any());
        let (mut s, w) = Settings::parse("[debug]\nsplines = true\nfps = \"yes\"\nshiny = true\n");
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(s.debug.splines && !s.debug.fps);
        s.debug_flags.bones = true;
        assert!(s.debug_view().bones && s.debug_view().splines);
        // A save writes the file's, not the flag's.
        assert!(!Settings::parse(&s.to_toml()).0.debug.bones);
    }

    #[test]
    fn mod_options_and_the_old_list() {
        let text = "[mods]
on = [\"visual\"]
[mods.options.fine-terrain]
detail = 2
fade = 150.0
colour = 1
[mods.options.no-hud]
x = 1
[mods.options.moon]
";
        let (s, w) = Settings::parse(text);
        assert_eq!(w.len(), 3, "{w:#?}");
        assert_eq!(s.mods, ["visual"]);
        assert!(s.mod_set().on(Mod::FineTerrain));
        assert_eq!((s.mod_options.get(Mod::FineTerrain, "detail"), s.mod_options.get(Mod::FineTerrain, "fade")), (2.0, 150.0));
        let (s, w) = Settings::parse("[mods.options.fine-terrain]
detail = 3
fade = 1000
");
        assert_eq!(w.len(), 2, "{w:#?}");
        assert!(s.mod_options.is_default());
        // The list as written before the options.
        let (s, w) = Settings::parse("mods = [\"qol\"]
");
        assert!(w.is_empty() && s.mods == ["qol"]);
        // A text and a switch, written back as they were read.
        let (s, w) = Settings::parse("[mods.options.hd-textures]\npack = \"D:/packs/hd\"\nambiguous = false\nbudget = 1024\n");
        assert!(w.is_empty(), "{w:#?}");
        let m = Mod::HdTextures;
        assert_eq!((s.mod_options.text(m, "pack"), s.mod_options.get(m, "ambiguous"), s.mod_options.get(m, "budget")), ("D:/packs/hd", 0.0, 1024.0));
        let (back, w) = Settings::parse(&s.to_toml());
        assert!(w.is_empty(), "{w:#?}");
        assert_eq!(back.mod_options, s.mod_options);
        let (s, w) = Settings::parse("[mods.options.hd-textures]\npack = 3\nambiguous = \"yes\"\n");
        assert_eq!(w.len(), 2, "{w:#?}");
        assert!(s.mod_options.is_default());
    }

    #[test]
    fn not_toml_is_the_defaults() {

        let (s, w) = Settings::parse("mods = [\n[display");
        assert_eq!(w.len(), 1);
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn mods_as_a_string_and_numbers_as_floats() {
        let (s, w) = Settings::parse("mods = \"qol, no-hud\"\n[display]\nrender_scale = 2\nfps_cap = \"none\"\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(s.mods, ["qol", "no-hud"]);
        assert_eq!(s.display.render_scale, RenderScale::Scale(2.0));
    }

    #[test]
    fn the_select_layer() {
        let (s, w) = Settings::parse("[input]
select_layer = \"hold\"
select_timeout = 3.5
");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(s.input, InputSettings { select_layer: SelectMode::Hold, select_timeout: 35 });
        let (s, w) = Settings::parse("[input]
select_layer = \"tap\"
select_timeout = 30
shiny = 1
");
        assert_eq!(w.len(), 3, "{w:?}");
        assert_eq!(s.input, InputSettings::default());
        assert_eq!(s.input.timeout(), 2.0);
    }

    #[test]
    fn flags_override_the_file() {
        let (mut s, _) = Settings::parse("[display]\nvsync = false\nfps_cap = 30\n");
        s.overrides.flag("--fps-cap", "120").unwrap();
        let d = s.effective();
        assert!(!d.vsync);
        assert_eq!(d.fps_cap, Some(120));
        // A save writes the file's values, not the flags'.
        let (back, _) = Settings::parse(&s.to_toml());
        assert_eq!(back.display.fps_cap, Some(30));
    }

    #[test]
    fn round_trip() {
        let s = Settings {
            path: None,
            display: Display { window: WindowKind::Borderless, size: (1920, 1080), vsync: false, fps_cap: Some(75), render_scale: RenderScale::Scale(0.5), authentic_rate: true, motion: display::Motion::Tick },
            mods: vec!["qol".into(), "low-gravity".into()],
            mod_options: {
                let mut o = Options::default();
                o.set(Mod::FineTerrain, "detail", 8.0).unwrap();
                o.set(Mod::FineTerrain, "fade", 225.0).unwrap();
                o.set(Mod::FarDetail, "scale", 3.5).unwrap();
                o.set_named(Mod::InputRemap, "pad1_cross", "circle").unwrap();
                o.set_named(Mod::InputRemap, "pad2_l1", "none").unwrap();
                o.set(Mod::InputRemap, "dead_zone", 10.0).unwrap();
                o.set(Mod::InputRemap, "curve", 1.75).unwrap();
                o
            },
            overrides: Overrides::default(),
            flag_mods: ModSet::default(),
            debug: DebugView { race_line: true, fps: true, ..DebugView::default() },
            debug_flags: DebugView::default(),
            overlay: OverlayColour { hue: 30, saturation: 60, lightness: 12, opacity: 55 },
            input: InputSettings { select_layer: SelectMode::Latch, select_timeout: 15 },
            game: GameSettings { data: Some(PathBuf::from(r"C:\Users\x\AppData\Local\ssx3-port\data")), iso: Some(PathBuf::from("D:/isos/SSX 3.iso")) },
            updates: UpdateSettings { check: Some(false), url: Some("http://127.0.0.1:8080/latest.json".into()) },
        };
        let (back, w) = Settings::parse(&s.to_toml());
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(back, s);
        let (def, w) = Settings::parse(&Settings::default().to_toml());
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(def, Settings::default());
    }

    #[test]
    fn updates() {
        let (s, w) = Settings::parse("[updates]\ncheck = true\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(s.updates, UpdateSettings { check: Some(true), url: None });
        let (s, w) = Settings::parse("[updates]\ncheck = \"yes\"\nurl = \"ftp://x\"\nother = 1\n");
        assert_eq!((w.len(), s.updates), (3, UpdateSettings::default()));
        // Not asked yet stays so through a save.
        assert_eq!(Settings::parse(&Settings::default().to_toml()).0.updates.check, None);
    }

    #[test]
    fn reproducible_runs_ignore_the_file() {
        let usual = Some(PathBuf::from("usual.toml"));
        assert_eq!(Choice::of(None, false, true, usual.clone()), Ok(Choice::Ignored));
        assert_eq!(Choice::of(None, true, false, usual.clone()), Ok(Choice::Ignored));
        assert_eq!(Choice::of(None, false, false, usual.clone()), Ok(Choice::Usual(usual.clone())));
        assert_eq!(Choice::of(Some("x.toml".into()), false, true, usual.clone()), Ok(Choice::Named("x.toml".into())));
        assert!(Choice::of(Some("x.toml".into()), true, false, usual).is_err());
        assert_eq!(Settings::choose(Choice::Ignored), Settings::default());
    }

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("ssx3-settings-test-{}", std::process::id()));
        let path = dir.join("sub").join(FILE_NAME);
        let (missing, w) = Settings::load(&path);
        assert!(w.is_empty());
        assert_eq!(missing.display, Display::default());
        let mut s = missing;
        s.display.fps_cap = Some(60);
        s.mods = vec!["no-hud".into()];
        assert!(s.save().unwrap());
        assert!(!path.with_extension("toml.tmp").exists());
        let (back, w) = Settings::load(&path);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(back, s);
        // Saved again over the old one.
        s.display.vsync = false;
        assert!(s.save().unwrap());
        assert_eq!(Settings::load(&path).0, s);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!Settings::default().save().unwrap());
    }
}
