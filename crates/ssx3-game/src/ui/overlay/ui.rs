//! The overlay's drawing, in `bevy_immediate`: rebuilt each frame it's
//! open (the library keeps the entities and changes only what differs),
//! nothing while it's shut (the library despawns what a frame didn't
//! build). Sizes are in fractions of the window's smaller side, so it
//! scales with the window; the font is Bevy's own (the game's are bitmap
//! fonts drawn by the HUD, not fonts `bevy_ui` can take).

use std::hash::Hash;

use bevy::input::mouse::MouseScrollUnit;
use bevy::picking::events::Scroll;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::window::PrimaryWindow;
use bevy_immediate::ui::CapsUi;
use bevy_immediate::ui::clicked::{ImmUiClicked, TrackClicked};
use bevy_immediate::ui::interaction::ImmUiInteraction;
use bevy_immediate::ui::look::ImmUiLook;
use bevy_immediate::ui::text::ImmUiText;
use bevy_immediate::{Imm, ImmCtx};

use super::model::{self, MODS, ModsNav, OPTIONS, PACKS, Row, Run, Tab, View, When};
use super::{Intent, Overlay, OverlayCamera, Shown};
use crate::display::{self, FrameCap};
use crate::mods::online_menu::{Ask, OnlineAsks, OnlineStatus};
use crate::settings::Settings;
use ssx3_mods::Mod;
use ssx3_mods::input_remap::{self as remap, Capture, Captured};

/// Opaque: the race doesn't show through the panel. (At 0.97 it did,
/// faintly: before the overlay had a picture of its own, the dim was
/// drawn again each frame over the last and the panel sat on black.)
pub(crate) const EDGE: Color = Color::srgba(0.35, 0.6, 0.95, 0.8);
/// A column without the focus: its edge, and its picked row.
const EDGE_DIM: Color = Color::srgba(0.35, 0.6, 0.95, 0.22);
const SELECTED: Color = Color::srgba(0.16, 0.36, 0.72, 0.22);
/// The focused column's ground.
const FOCUSED: Color = Color::srgba(0.35, 0.6, 0.95, 0.06);
pub(crate) const ACCENT: Color = Color::srgb(0.45, 0.72, 1.0);
pub(crate) const TEXT: Color = Color::srgb(0.93, 0.95, 0.98);
pub(crate) const MUTED: Color = Color::srgb(0.62, 0.66, 0.72);
const OFF: Color = Color::srgb(0.42, 0.44, 0.48);
const LIVE: Color = Color::srgb(0.5, 0.85, 0.55);
pub(crate) const LATER: Color = Color::srgb(0.95, 0.75, 0.35);
const PICKED: Color = Color::srgba(0.16, 0.36, 0.72, 0.6);
const HOVER: Color = Color::srgba(1.0, 1.0, 1.0, 0.07);
const NONE: Color = Color::srgba(0.0, 0.0, 0.0, 0.0);

/// Text sizes, in hundredths of the window's smaller side.
pub(crate) const BIG: f32 = 3.6;
pub(crate) const NORMAL: f32 = 2.4;
pub(crate) const SMALL: f32 = 1.75;
/// A level's indent in the packs' column (a pack in a pack).
const INDENT: f32 = 2.4;
/// A wheel's line, in logical pixels.
const WHEEL_LINE: f32 = 40.0;

/// What the mouse did this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Click {
    Tab(Tab),
    /// A row, and the step (0 the row itself, −1 its `<`, +1 its `>`).
    Row(usize, i32),
    /// The mods tab: a column (its ground) for the focus.
    Focus(usize),
    /// The mods tab: a row of a column, picked and focused.
    Pick(usize, usize),
    /// The mods tab: a row's box or its `<` / `>`, picked, focused and
    /// changed by the step (0 a switch).
    Change(usize, usize, i32),
    /// A key of the on-screen keyboard.
    Key(super::osk::Key),
    Close,
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    ctx: ImmCtx<CapsUi>,
    mut overlay: ResMut<Overlay>,
    mut settings: ResMut<Settings>,
    mut args: ResMut<crate::Args>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut cap: ResMut<FrameCap>,
    mut cams: Query<(Entity, &mut Camera), With<OverlayCamera>>,
    (mut asks, online_status): (ResMut<OnlineAsks>, Res<OnlineStatus>),
) {
    let Ok((cam, mut camera)) = cams.single_mut() else { return };
    // The debug readout and graph (`crate::ui::debug`) are drawn on it too.
    let active = overlay.open || settings.debug_view().wants_camera() || crate::update::shown();
    if camera.is_active != active {
        camera.is_active = active;
    }
    if !overlay.open {
        overlay.intents.clear();
        overlay.capture = None;
        overlay.captured = None;
        overlay.edit = None;
        overlay.edited = None;
        overlay.joining = false;
        return;
    }
    let run = Run { trace: overlay.trace };

    // The presses, then the build (whose clicks count next frame's build).
    let intents = std::mem::take(&mut overlay.intents);
    let mut changed = false;
    for i in intents {
        changed |= press(&mut overlay, &mut settings, run, i, (&mut asks, &online_status));
    }
    // A press-to-bind ended (`gate`): bound (swapping), or not.
    let mut note = None;
    if let Some((c, end)) = overlay.captured.take() {
        note = Some(match end {
            Captured::Button(b) => {
                let bound = remap::bind(&mut settings.mod_options, c.table, c.action, b);
                changed |= true;
                bound.text()
            }
            Captured::Cancelled => "Binding cancelled".into(),
            Captured::TimedOut => "Binding timed out: no button pressed".into(),
        });
    }
    // A typing ended (`gate`): kept into the file, or dropped.
    // Join a game's code typed: kept, joined (`online_tab::joined`).
    if overlay.joining && overlay.edit.is_none() && overlay.edited.is_none() {
        overlay.joining = false;
    }
    if overlay.joining
        && let Some((e, keep)) = overlay.edited.take()
    {
        overlay.joining = false;
        let (c, ask) = if keep { super::online_tab::joined(&e.text, &mut settings) } else { (false, None) };
        changed |= c;
        note = Some(if ask.is_some() { format!("Joining {}...", e.text.trim()) } else { "Join: no code typed".into() });
        asks.0.extend(ask);
    }
    if let Some((e, keep)) = overlay.edited.take() {
        let label = e.m.options().iter().find(|o| o.key == e.key).map_or(e.key, |o| o.label);
        note = Some(if keep && settings.mod_options.text(e.m, e.key) != e.text {
            match settings.mod_options.set_text(e.m, e.key, e.text.trim()) {
                Ok(()) => {
                    changed = true;
                    format!("{label} set")
                }
                Err(why) => format!("{label} not set: {why}"),
            }
        } else if keep {
            format!("{label} unchanged")
        } else {
            format!("{label}: typing dropped")
        });
    }

    let tab = overlay.tab;
    let mods_tab = tab == Tab::Mods;
    let rows = Row::of(tab);
    let picked = overlay.row[tab as usize].min(rows.len() - 1);
    // The Online tab's rows from the connection's status.
    let row_view = |r: Row| match r {
        Row::Online(o) => super::online_tab::view(o, &online_status, &settings),
        _ => model::view(r, &settings, run),
    };
    let mut views: Vec<(Row, View)> = if mods_tab { Vec::new() } else { rows.iter().map(|&r| (r, row_view(r))).collect() };
    let mut nav = overlay.mods.clone();
    let cols = model::columns(&mut nav);
    overlay.mods = nav.clone();
    let mut col_views: [Vec<(Row, View)>; 3] = std::array::from_fn(|c| cols[c].iter().map(|&r| (r, model::view(r, &settings, run))).collect());
    // `input-remap`'s buttons: the connected pad's own label beside the
    // PlayStation's name, and the row waiting for a press says so.
    for (row, v) in &mut col_views[OPTIONS] {
        let Row::ModOption(Mod::InputRemap, k) = *row else { continue };
        let Some((t, a)) = remap::binding_of(k) else { continue };
        if let Some(c) = overlay.capture.filter(|c| (c.table, c.action) == (t, a)) {
            v.value = format!("press a button... {:.0} s", c.left.ceil());
            continue;
        }
        let b = settings.mod_options.get(Mod::InputRemap, remap::OPTIONS[k].key) as usize;
        if let Some(l) = overlay.pad_labels[t].and_then(|l| l.get(b)).filter(|l| **l != v.value) {
            v.value = format!("{} ({l})", v.value);
        }
    }
    // The text being typed, with its cursor.
    for (row, v) in views.iter_mut() {
        super::online_tab::decorate(*row, v, &online_status);
    }
    if let Some(e) = &overlay.edit {
        for (row, v) in col_views[OPTIONS].iter_mut().chain(views.iter_mut()) {
            // Join a game's code is typed on its own row.
            let join_row = *row == Row::Online(super::online_tab::OnlineRow::Join);
            if overlay.joining && model::text_option(*row).is_some() {
                continue;
            }
            if join_row && overlay.joining || model::text_option(*row) == Some((e.m, e.key)) {
                v.value = format!("{}_", if ssx3_mods::is_secret(e.m, e.key) { ssx3_mods::masked(&e.text) } else { e.text.clone() });
            }
        }
    }
    let prompt = overlay.capture.map(|c| format!("Press a button on pad {} for {}... (Esc or Start to cancel)", c.table + 1, remap::NAMES[c.action])).or_else(|| {
        overlay.edit.as_ref().map(|_| "Type on the keyboard (Enter keeps it, Esc drops it, Backspace deletes), or on the keys below: the D-pad moves, Cross types, Square deletes, Triangle shifts, Start keeps, Circle drops".to_string())
    });
    // The on-screen keyboard while a text is typed (`super::osk`).
    let osk = overlay.edit.as_ref().map(|_| overlay.osk);
    let status = overlay.status.clone();
    let mut clicks = Vec::new();
    let mut shown = Vec::new();
    let look = overlay.look;
    // The panel's ground (`Settings::overlay`), as opaque as it says; the
    // strip a little more.
    let colour = settings.overlay;
    let panel = colour.color(colour.opacity());
    let strip_ground = colour.color((colour.opacity() + 0.1).min(1.0));
    // The focused setting, for the strip (`Shown::Mini`).
    let focused: Option<View> = if mods_tab { col_views[nav.focus].get(nav.pick[nav.focus]).map(|(_, v)| v.clone()) } else { views.get(picked).map(|(_, v)| v.clone()) };
    let mut root = ctx.build_immediate_root("ssx3-settings-overlay");
    // Keyed by the look, whose ground and placing are set as it spawns.
    root.ch_id(("dim", look))
        .on_spawn_insert(move || {
            (
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0.0),
                    top: px(0.0),
                    width: percent(100.0),
                    height: percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: if look == Shown::Mini { AlignItems::FlexEnd } else { AlignItems::Center },
                    ..default()
                },
                BackgroundColor(NONE),
                UiTargetCamera(cam),
                GlobalZIndex(i32::MAX - 1),
            )
        })
        .add(|ui| {
            if look == Shown::Mini {
                strip(ui, tab, focused.as_ref(), strip_ground);
                return;
            }
            // Keyed by the tab's shape: the mods tab's columns take the
            // window's width and height, the lists a square's.
            ui.ch_id(("panel", mods_tab, look))
                .on_spawn_insert(move || {
                    (
                        Node {
                            flex_direction: FlexDirection::Column,
                            width: if mods_tab { vw(94.0) } else { vmin(100.0) },
                            height: if mods_tab { vh(92.0) } else { Val::Auto },
                            max_width: vw(94.0),
                            max_height: vh(94.0),
                            padding: UiRect::all(vmin(2.2)),
                            row_gap: vmin(1.0),
                            border: UiRect::all(px(2.0)),
                            border_radius: BorderRadius::all(vmin(1.2)),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        BorderColor::all(EDGE),
                    )
                })
                // The colour each frame: the settings' rows change it live.
                .background_color(panel)
                .add(|ui| {
                    header(ui, &mut clicks);
                    tabs(ui, tab, &mut clicks);
                    if mods_tab {
                        shown = mods_columns(ui, &nav, &col_views, &mut clicks);
                    } else {
                        let (l, r) = list(ui, tab, picked, &views, &mut clicks);
                        shown.extend(r.map(|r| (l, r)));
                    }
                    if let Some(o) = osk {
                        keyboard(ui, o, &mut clicks);
                    }
                    footer(ui, tab, &status, prompt.as_deref());
                });
        });

    overlay.shown = shown;
    // A click ends a press-to-bind (a mouse can't be bound).
    if !clicks.is_empty() && overlay.capture.take().is_some() {
        note = Some("Binding cancelled".into());
    }
    for c in clicks {
        overlay.follow = true;
        match c {
            Click::Tab(t) => overlay.tab = t,
            // A key of the on-screen keyboard: typed (Done keeps the text,
            // the build after next saving it).
            Click::Key(key) => {
                if let Some(mut e) = overlay.edit.take() {
                    let mut o = overlay.osk;
                    if let Some(at) = super::osk::Osk::find(key) {
                        (o.row, o.col) = (at.row, at.col);
                    }
                    let end = o.press_key(key, &mut e.text);
                    overlay.osk = o;
                    match end {
                        Some(keep) => overlay.edited = Some((e, keep)),
                        None => overlay.edit = Some(e),
                    }
                }
            }
            Click::Row(k, step) => {
                overlay.row[tab as usize] = k;
                changed |= row_press(&mut overlay, &mut settings, run, rows[k], step, (&mut asks, &online_status));
            }
            Click::Focus(c) => overlay.mods.focus = c,
            Click::Pick(c, k) => {
                overlay.mods.focus = c;
                overlay.mods.select(c, k);
            }
            Click::Change(c, k, step) => {
                overlay.mods.focus = c;
                overlay.mods.select(c, k);
                // A text option clicked: typed.
                if let Some((m, key)) = model::text_option(cols[c][k]) {
                    start_edit(&mut overlay, &settings, m, key);
                }
                changed |= model::change(cols[c][k], &mut settings, run, step);
            }
            Click::Close => overlay.open = false,
        }
    }
    if changed {
        commit(&settings, &mut overlay, &mut args, &mut windows, &mut cap);
    }
    if let Some(n) = note {
        overlay.status = if changed { format!("{n}. {}", overlay.status) } else { n };
    }
}

/// The Online tab's asks and the status its rows show.
type OnlineIo<'a> = (&'a mut OnlineAsks, &'a OnlineStatus);

/// A text option typed from now (`gate`), the on-screen keyboard's
/// cursor at its first key.
fn start_edit(overlay: &mut Overlay, settings: &Settings, m: Mod, key: &'static str) {
    overlay.edit = Some(super::Edit { m, key, text: settings.mod_options.text(m, key).to_string() });
    overlay.osk = super::osk::Osk::default();
}

/// A press on a list tab's row (`step` as [`model::change`]'s): a text
/// typed, the Online tab's action asked, or the value changed.
fn row_press(overlay: &mut Overlay, settings: &mut Settings, run: Run, row: Row, step: i32, (asks, status): OnlineIo) -> bool {
    if step == 0
        && let Some((m, key)) = model::text_option(row)
    {
        start_edit(overlay, settings, m, key);
        return false;
    }
    if let Row::Game(r) = row {
        return super::game_tab::press(r, step, settings);
    }
    if let Row::Online(r) = row {
        let entropy = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64) ^ u64::from(std::process::id()) << 32;
        let (changed, ask) = super::online_tab::press(r, step, status, settings, entropy);
        match ask {
            // Join a game: its code typed first (kept: joined, `build`).
            Some(Ask::TypeJoin) => {
                start_edit(overlay, settings, Mod::Online, "room");
                if let Some(e) = overlay.edit.as_mut() {
                    e.text.clear();
                }
                overlay.joining = true;
            }
            // The code for the others: on the clipboard.
            Some(Ask::Copy) => {
                let code = status.share.clone().unwrap_or_default();
                overlay.status = match arboard::Clipboard::new().and_then(|mut c| c.set_text(code.clone())) {
                    Ok(()) => format!("{code} copied: paste it to your friends"),
                    Err(e) => format!("couldn't copy {code}: {e}"),
                };
            }
            a => asks.0.extend(a),
        }
        return changed;
    }
    model::change(row, settings, run, step)
}

/// A key's or a button's press. Returns whether the settings changed.
fn press(overlay: &mut Overlay, settings: &mut Settings, run: Run, i: Intent, online: OnlineIo) -> bool {
    let tab = overlay.tab;
    match i {
        Intent::Tab(s) => overlay.tab = tab.step(s),
        Intent::Close => overlay.open = false,
        Intent::Look => overlay.look = overlay.look.next(),
        // Cross on an `input-remap` button: wait for the new button (`gate`).
        Intent::Confirm if tab == Tab::Mods && let Some((t, a)) = model::binding_row(&overlay.mods) => overlay.capture = Some(Capture::new(t, a)),
        // Cross on a text option: type it (`gate`).
        Intent::Confirm if tab == Tab::Mods && let Some((m, key)) = model::text_row(&overlay.mods) => start_edit(overlay, settings, m, key),
        _ if tab == Tab::Mods => return model::mods_press(&mut overlay.mods, settings, run, i),
        _ => {
            let rows = Row::of(tab);
            let n = rows.len();
            let k = &mut overlay.row[tab as usize];
            *k = (*k).min(n - 1);
            let row = rows[*k];
            match i {
                Intent::Up => *k = (*k + n - 1) % n,
                Intent::Down => *k = (*k + 1) % n,
                Intent::Left => return row_press(overlay, settings, run, row, -1, online),
                Intent::Right => return row_press(overlay, settings, run, row, 1, online),
                Intent::Confirm => return row_press(overlay, settings, run, row, 0, online),
                // Back closes, in the gate.
                _ => {}
            }
        }
    }
    false
}

/// A change made: on the window and the cap, on the run's mods (and its
/// title), and into the file.
fn commit(settings: &Settings, overlay: &mut Overlay, args: &mut crate::Args, windows: &mut Query<&mut Window, With<PrimaryWindow>>, cap: &mut FrameCap) {
    display::apply_primary(&settings.effective(), windows, cap);
    if args.mod_options != settings.mod_options {
        args.mod_options = settings.mod_options.clone();
    }
    let mods = model::mods_on(settings);
    if args.mods != mods {
        args.mods = mods;
        if let Ok(mut w) = windows.single_mut() {
            w.title = crate::title(args);
        }
    }
    overlay.status = match (settings.save(), &settings.path) {
        (Ok(true), Some(p)) => format!("Saved to {}", p.display()),
        (Ok(_), _) => "Not saved: this run has no settings file (--no-settings, or a reproducible run without --settings)".into(),
        (Err(e), p) => format!("Couldn't save {}: {e}", p.as_ref().map(|p| p.display().to_string()).unwrap_or_default()),
    };
    info!("settings overlay: display {:?}, mods [{}], options {:?}, debug {:?}; {}", settings.effective(), settings.mods.join(", "), settings.mod_options, settings.debug_view(), overlay.status);
}

/// A line of text.
fn text(ui: &mut Imm<CapsUi>, id: impl Hash, s: impl Into<String>, size: f32, color: Color) {
    let s: String = s.into();
    ui.ch_id(id).on_spawn_insert(move || TextFont { font_size: FontSize::VMin(size), ..default() }).text(s).text_color(color);
}

fn row_node(gap: f32) -> Node {
    Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: vmin(gap), ..default() }
}

fn header(ui: &mut Imm<CapsUi>, clicks: &mut Vec<Click>) {
    ui.ch_id("header").on_spawn_insert(|| row_node(1.5)).add(|ui| {
        ui.ch_id("title").on_spawn_insert(|| Node { flex_grow: 1.0, ..default() }).add(|ui| text(ui, "t", "Settings", BIG, TEXT));
        text(ui, "hint", "F1 or L3 + Select", SMALL, MUTED);
        let mut close = ui
            .ch_id("close")
            .on_spawn_insert(|| (Node { padding: UiRect::axes(vmin(1.2), vmin(0.5)), border: UiRect::all(px(1.0)), border_radius: BorderRadius::all(vmin(0.6)), ..default() }, BorderColor::all(EDGE)));
        let hovered = close.hovered();
        let mut close = close.background_color(if hovered { HOVER } else { NONE }).add(|ui| text(ui, "x", "Close (Esc)", SMALL, TEXT));
        if close.clicked() {
            clicks.push(Click::Close);
        }
    });
}

fn tabs(ui: &mut Imm<CapsUi>, now: Tab, clicks: &mut Vec<Click>) {
    ui.ch_id("tabs").on_spawn_insert(|| row_node(1.0)).add(|ui| {
        for t in Tab::ALL {
            let mut b = ui.ch_id(("tab", t)).on_spawn_insert(|| Node { padding: UiRect::axes(vmin(2.0), vmin(0.6)), border: UiRect::bottom(vmin(0.4)), ..default() });
            let hovered = b.hovered();
            let picked = t == now;
            let mut b = b
                .background_color(if picked { PICKED } else if hovered { HOVER } else { NONE })
                .border_color(&BorderColor::all(if picked { ACCENT } else { NONE }))
                .add(|ui| text(ui, "t", t.title(), NORMAL, if picked { TEXT } else { MUTED }));
            if b.clicked() {
                clicks.push(Click::Tab(t));
            }
        }
        text(ui, "hint", "Tab, L1 / R1", SMALL, MUTED);
    });
}

fn when_color(w: When) -> Color {
    match w {
        When::Live => LIVE,
        When::NextJoin | When::NextRace | When::NextLoad => LATER,
        When::Windowed | When::Fixed(_) => OFF,
    }
}

/// A list the wheel scrolls ([`wheel`]).
#[derive(Component)]
pub struct Wheel;

/// A scrolling list's node.
fn scroll_list(gap: f32) -> (Node, ScrollPosition, Wheel) {
    (Node { flex_direction: FlexDirection::Column, row_gap: vmin(gap), overflow: Overflow::scroll_y(), flex_shrink: 1.0, min_height: px(0.0), ..default() }, ScrollPosition::default(), Wheel)
}

/// The display and debug tabs' rows; the list's entity and the picked
/// row's, for [`scroll_to_picked`].
fn list(ui: &mut Imm<CapsUi>, tab: Tab, picked: usize, views: &[(Row, View)], clicks: &mut Vec<Click>) -> (Entity, Option<Entity>) {
    let mut picked_row = None;
    let list = ui
        .ch_id(("list", tab))
        .on_spawn_insert(|| scroll_list(0.5))
        .add(|ui| {
            for (k, (row, v)) in views.iter().enumerate() {
                // The debug tab's sections.
                let section = match row {
                    Row::Debug(crate::ui::debug::Item::RaceLine) => Some("In the world (none of them the game's)"),
                    Row::Debug(crate::ui::debug::Item::Readouts) => Some("On the screen"),
                    _ if tab == Tab::Online => super::online_tab::section(*row),
                    _ => None,
                };
                if let Some(s) = section {
                    ui.ch_id(("section", k)).on_spawn_insert(|| Node { margin: UiRect::top(vmin(0.8)), ..default() }).add(|ui| text(ui, "t", s, SMALL, ACCENT));
                }
                let (e, click) = line(ui, ("row", k), Look { depth: 0, picked: k == picked, focused: true, stack: false }, v, None);
                // The row, as Cross, its box too; or its `<` / `>`.
                if let Some(step) = click {
                    clicks.push(Click::Row(k, if step == SWITCH { 0 } else { step }));
                }
                if k == picked {
                    picked_row = Some(e);
                }
            }
        })
        .entity();
    (list, picked_row)
}

/// The mods tab: the packs, the picked pack's mods, the picked mod's
/// details and options; each column's list and picked row, for
/// [`scroll_to_picked`].
fn mods_columns(ui: &mut Imm<CapsUi>, nav: &ModsNav, cols: &[Vec<(Row, View)>; 3], clicks: &mut Vec<Click>) -> Vec<(Entity, Entity)> {
    let mut shown = Vec::new();
    ui.ch_id("columns")
        .on_spawn_insert(|| Node { flex_direction: FlexDirection::Row, column_gap: vmin(1.2), flex_grow: 1.0, flex_shrink: 1.0, min_height: px(0.0), ..default() })
        .add(|ui| {
            let pack = cols[PACKS].get(nav.pick[PACKS]);
            let titles = [
                "Packs".to_string(),
                match pack {
                    Some((Row::Original, _)) | None => "Mods".to_string(),
                    Some((_, v)) => format!("Mods in {}", v.label),
                },
                "Details and settings".to_string(),
            ];
            for c in [PACKS, MODS, OPTIONS] {
                let focused = nav.focus == c;
                let col = ui.ch_id(("col", c)).on_spawn_insert(move || Node {
                    flex_direction: FlexDirection::Column,
                    width: match c {
                        PACKS => percent(25.0),
                        MODS => percent(31.0),
                        _ => Val::Auto,
                    },
                    flex_grow: if c == OPTIONS { 1.0 } else { 0.0 },
                    flex_shrink: if c == OPTIONS { 1.0 } else { 0.0 },
                    min_width: px(0.0),
                    min_height: px(0.0),
                    padding: UiRect::all(vmin(1.0)),
                    row_gap: vmin(0.8),
                    border: UiRect::all(px(2.0)),
                    border_radius: BorderRadius::all(vmin(0.8)),
                    ..default()
                });
                let mut col = col
                    .background_color(if focused { FOCUSED } else { NONE })
                    .border_color(&BorderColor::all(if focused { ACCENT } else { EDGE_DIM }))
                    .add(|ui| {
                        text(ui, "title", titles[c].clone(), SMALL, if focused { ACCENT } else { MUTED });
                        let mut picked_row = None;
                        let list = ui
                            .ch_id("list")
                            .on_spawn_insert(|| scroll_list(0.4))
                            .add(|ui| {
                                if c == OPTIONS {
                                    picked_row = details(ui, nav, cols, clicks);
                                    return;
                                }
                                if cols[c].is_empty() {
                                    text(ui, "empty", "Every mod off: the game as it is. Cross switches them all off.", SMALL, MUTED);
                                }
                                for (k, (row, v)) in cols[c].iter().enumerate() {
                                    let picked = k == nav.pick[c];
                                    let via = match row {
                                        Row::Mod(_, Some(p)) => Some(format!("through {}", p.name())),
                                        _ => None,
                                    };
                                    // A pack's row says what it is for; a mod's
                                    // is said in the details.
                                    let mut v = v.clone();
                                    if c == MODS {
                                        v.about = via.unwrap_or_default();
                                    }
                                    let (e, click) = line(ui, ("row", c, k, row.depth()), Look { depth: row.depth(), picked, focused, stack: true }, &v, None);
                                    match click {
                                        Some(0) => clicks.push(Click::Pick(c, k)),
                                        Some(SWITCH) => clicks.push(Click::Change(c, k, 0)),
                                        Some(step) => clicks.push(Click::Change(c, k, step)),
                                        None => {}
                                    }
                                    if picked {
                                        picked_row = Some(e);
                                    }
                                }
                            })
                            .entity();
                        shown.extend(picked_row.map(|r| (list, r)));
                    });
                if col.clicked() {
                    clicks.push(Click::Focus(c));
                }
            }
        });
    shown
}

/// The settings' area: the picked mod (its switch, kind, when it applies,
/// summary and packs), then its options; with no mod, the picked pack's
/// row. Returns the picked option's row.
fn details(ui: &mut Imm<CapsUi>, nav: &ModsNav, cols: &[Vec<(Row, View)>; 3], clicks: &mut Vec<Click>) -> Option<Entity> {
    let (row, v) = cols[MODS].get(nav.pick[MODS]).or_else(|| cols[PACKS].get(nav.pick[PACKS]))?;
    let is_mod = matches!(row, Row::Mod(..));
    let (col, k) = if is_mod { (MODS, nav.pick[MODS]) } else { (PACKS, nav.pick[PACKS]) };
    let enabled = v.enabled();
    ui.ch_id("head").on_spawn_insert(|| row_node(1.2)).add(|ui| {
        if let Some(on) = v.on {
            let mut b = ui.ch_id("box").on_spawn_insert(|| Node { padding: UiRect::axes(vmin(0.4), vmin(0.0)), ..default() });
            let hovered = b.hovered();
            let mut b = b.background_color(if hovered && enabled { HOVER } else { NONE }).add(|ui| text(ui, "t", if on { "[x]" } else { "[ ]" }, BIG, if on && enabled { ACCENT } else if enabled { TEXT } else { OFF }));
            if b.clicked() {
                clicks.push(Click::Change(col, k, 0));
            }
        }
        text(ui, "name", v.label.clone(), BIG, TEXT);
    });
    if let Row::Mod(m, via) = *row {
        let on = v.on == Some(true);
        ui.ch_id("facts").on_spawn_insert(|| row_node(1.2)).add(|ui| {
            text(ui, "state", if on { "On" } else { "Off" }, NORMAL, if on { ACCENT } else { MUTED });
            text(ui, "kind", format!("|  {} mod  |", v.value), NORMAL, MUTED);
            text(ui, "when", v.when.text(), NORMAL, when_color(v.when));
        });
        text(ui, "summary", v.about.clone(), NORMAL, TEXT);
        let packs = model::packs_of(m);
        let packs = if packs.is_empty() { "In no pack.".to_string() } else { format!("In {}: {}.", if packs.len() == 1 { "the pack" } else { "the packs" }, packs.iter().map(|p| p.name()).collect::<Vec<_>>().join(", ")) };
        let via = via.map(|p| format!(" Here through {}, which this pack holds.", p.name())).unwrap_or_default();
        text(ui, "packs", format!("{packs}{via}"), SMALL, MUTED);
        ui.ch_id("settings").on_spawn_insert(|| Node { margin: UiRect::top(vmin(1.0)), ..default() }).add(|ui| text(ui, "t", "Settings", SMALL, ACCENT));
        if cols[OPTIONS].is_empty() {
            text(ui, "none", "This mod has no settings.", NORMAL, MUTED);
            return None;
        }
        if !on {
            text(ui, "kept", "Off: its settings are kept, and used while it's on.", SMALL, MUTED);
        }
        let focused = nav.focus == OPTIONS;
        let mut picked_row = None;
        for (k, (_, v)) in cols[OPTIONS].iter().enumerate() {
            let picked = k == nav.pick[OPTIONS];
            let (e, click) = line(ui, ("opt", m, k), Look { depth: 0, picked, focused, stack: false }, v, Some(16.0));
            match click {
                Some(0) => clicks.push(Click::Pick(OPTIONS, k)),
                Some(step) => clicks.push(Click::Change(OPTIONS, k, step)),
                None => {}
            }
            if picked {
                picked_row = Some(e);
            }
        }
        return picked_row;
    }
    // No mod picked: the pack's (or Original game's) own row.
    text(ui, "about", v.about.clone(), NORMAL, TEXT);
    if !v.value.is_empty() {
        text(ui, "value", v.value.clone(), NORMAL, MUTED);
    }
    text(ui, "when", v.when.text(), SMALL, when_color(v.when));
    None
}

/// The lists follow their picked rows (the mods tab's columns, the display
/// tab's list with a mod's options, longer than the panel) after a key or
/// a click; after the layout, so a move shows from the next frame.
pub fn scroll_to_picked(overlay: Res<Overlay>, mut lists: Query<(&ComputedNode, &UiGlobalTransform, &mut ScrollPosition)>, rows: Query<(&ComputedNode, &UiGlobalTransform)>) {
    if !overlay.open || !overlay.follow {
        return;
    }
    for &(list, row) in &overlay.shown {
        let (Ok((ln, lt, mut scroll)), Ok((rn, rt))) = (lists.get_mut(list), rows.get(row)) else { continue };
        if ln.size().y <= 0.0 || rn.size().y <= 0.0 {
            continue;
        }
        let (top, bottom) = (lt.translation.y - ln.size().y * 0.5, lt.translation.y + ln.size().y * 0.5);
        let (row_top, row_bottom) = (rt.translation.y - rn.size().y * 0.5, rt.translation.y + rn.size().y * 0.5);
        let shift = if row_top < top { row_top - top } else if row_bottom > bottom { (row_bottom - bottom).min(row_top - top) } else { 0.0 };
        if shift != 0.0 {
            scroll.y = (scroll.y + shift * ln.inverse_scale_factor()).max(0.0);
        }
    }
}

/// The wheel scrolls the list under the pointer (each of the mods tab's
/// columns its own), and the lists stop following their picked rows until
/// the next key or click. Bevy's UI keeps a scroll position but doesn't
/// move it; the game below never sees the wheel (`gate`).
pub fn wheel(mut ev: On<Pointer<Scroll>>, mut lists: Query<(&ComputedNode, &mut ScrollPosition), With<Wheel>>, mut overlay: ResMut<Overlay>) {
    let Ok((node, mut pos)) = lists.get_mut(ev.entity) else { return };
    ev.propagate(false);
    let dy = match ev.unit {
        MouseScrollUnit::Line => ev.y * WHEEL_LINE,
        MouseScrollUnit::Pixel => ev.y,
    };
    let max = ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.0);
    pos.y = (pos.y - dy).clamp(0.0, max);
    overlay.follow = false;
}

/// How a row is drawn: its indent, and whether it's picked in a column
/// with the focus (a picked row in another column is shown fainter).
#[derive(Clone, Copy)]
struct Look {
    depth: u8,
    picked: bool,
    focused: bool,
    /// What it does and when it applies on lines of their own (a narrow
    /// column's), not side by side.
    stack: bool,
}

/// A row; returns its entity and what a click on it did: `Some(0)` the
/// row, `Some(±1)` its `<` / `>`, `Some(SWITCH)` a switch's box.
/// `value_width` is the value's room (vmin; 22 by default).
fn line(ui: &mut Imm<CapsUi>, id: impl Hash, look: Look, v: &View, value_width: Option<f32>) -> (Entity, Option<i32>) {
    let enabled = v.enabled();
    let main = if enabled { TEXT } else { OFF };
    let mut step = None;
    let (depth, stack) = (look.depth, look.stack);
    // Keyed by the depth too (in `id`): the node is set as it spawns.
    let mut e = ui.ch_id(id).on_spawn_insert(move || Node {
        flex_direction: FlexDirection::Column,
        margin: UiRect::left(vmin(INDENT * f32::from(depth))),
        padding: UiRect::axes(vmin(1.2), vmin(0.6)),
        border: UiRect::left(vmin(0.5)),
        row_gap: vmin(0.2),
        flex_shrink: 0.0,
        ..default()
    });
    let hovered = e.hovered();
    let (ground, edge) = match (look.picked, look.focused) {
        (true, true) => (PICKED, ACCENT),
        (true, false) => (SELECTED, EDGE_DIM),
        _ => (if hovered { HOVER } else { NONE }, NONE),
    };
    let mut e = e.background_color(ground).border_color(&BorderColor::all(edge)).add(|ui| {
        ui.ch_id("top").on_spawn_insert(|| row_node(1.0)).add(|ui| {
            if let Some(on) = v.on {
                let lit = (on || v.partly) && enabled;
                let mut b = ui.ch_id("box").on_spawn_insert(|| Node { flex_shrink: 0.0, ..default() });
                let hovered = b.hovered();
                let mut b = b.background_color(if hovered && enabled { HOVER } else { NONE }).add(|ui| text(ui, "t", if on { "[x]" } else if v.partly { "[-]" } else { "[ ]" }, NORMAL, if lit { ACCENT } else { main }));
                if b.clicked() {
                    step = Some(SWITCH);
                }
            }
            ui.ch_id("label").on_spawn_insert(|| Node { flex_grow: 1.0, flex_shrink: 1.0, ..default() }).add(|ui| text(ui, "t", v.label.clone(), NORMAL, main));
            if v.action {
                // An action: Cross (or a click) does it.
                text(ui, "value", v.value.clone(), SMALL, if enabled { ACCENT } else { OFF });
            } else if v.on.is_none() {
                // A list of values: `<` and `>` step it.
                for (id, s, d) in [("prev", "<", -1), ("value", "", 0), ("next", ">", 1)] {
                    if d == 0 {
                        let w = value_width.unwrap_or(22.0);
                        ui.ch_id(id).on_spawn_insert(move || Node { min_width: vmin(w), justify_content: JustifyContent::Center, ..default() }).add(|ui| text(ui, "t", v.value.clone(), NORMAL, main));
                        continue;
                    }
                    let mut b = ui.ch_id(id).on_spawn_insert(|| Node { padding: UiRect::axes(vmin(0.8), vmin(0.0)), ..default() });
                    let hovered = b.hovered();
                    let mut b = b.background_color(if hovered && enabled { HOVER } else { NONE }).add(|ui| text(ui, "t", s, NORMAL, if enabled { ACCENT } else { OFF }));
                    if b.clicked() {
                        step = Some(d);
                    }
                }
            } else if !v.value.is_empty() {
                text(ui, "value", v.value.clone(), SMALL, if v.partly { ACCENT } else { MUTED });
            }
        });
        ui.ch_id("bottom").on_spawn_insert(move || if stack { Node { flex_direction: FlexDirection::Column, row_gap: vmin(0.2), ..default() } } else { row_node(1.2) }).add(|ui| {
            ui.ch_id("about").on_spawn_insert(|| Node { flex_grow: 1.0, flex_shrink: 1.0, ..default() }).add(|ui| text(ui, "t", v.about.clone(), SMALL, MUTED));
            ui.ch_id("when").on_spawn_insert(|| Node { flex_shrink: 0.0, ..default() }).add(|ui| text(ui, "t", v.when.text(), SMALL, when_color(v.when)));
        });
        if let Some(n) = v.not_yet {
            text(ui, "not-yet", n, SMALL, OFF);
        }
    });
    let click = if step.is_some() { step } else if e.clicked() { Some(0) } else { None };
    (e.entity(), click)
}

/// [`line`]'s click on a switch's box.
const SWITCH: i32 = 2;

/// A click counts once, on the innermost element that takes clicks: Bevy's
/// picking sends `Pointer<Click>` up through the parents, and
/// `bevy_immediate` marks each one it reaches as clicked, so a click on a
/// row's `<` or `>` was a click on the row too. The overlay's are the only
/// elements `bevy_immediate` tracks clicks on.
pub fn one_click(mut click: On<Pointer<bevy::picking::events::Click>>, tracked: Query<(), With<TrackClicked>>) {
    if tracked.contains(click.entity) {
        click.propagate(false);
    }
}

/// The on-screen keyboard (`super::osk`), under the list while a text is
/// typed: its keys in rows, the cursor's lit, each one clickable.
fn keyboard(ui: &mut Imm<CapsUi>, osk: super::osk::Osk, clicks: &mut Vec<Click>) {
    let cursor = osk.key();
    ui.ch_id("osk")
        .on_spawn_insert(|| Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: vmin(0.5), padding: UiRect::all(vmin(0.8)), flex_shrink: 0.0, ..default() })
        .add(|ui| {
            for (r, row) in super::osk::keys().iter().enumerate() {
                ui.ch_id(("osk-row", r)).on_spawn_insert(|| row_node(0.5)).add(|ui| {
                    for (c, &key) in row.iter().enumerate() {
                        let w = key.width();
                        let mut b = ui.ch_id(("key", r, c)).on_spawn_insert(move || {
                            (
                                Node {
                                    width: vmin(4.6 * w + 0.5 * (w - 1.0)),
                                    height: vmin(4.6),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    border: UiRect::all(px(1.0)),
                                    border_radius: BorderRadius::all(vmin(0.5)),
                                    ..default()
                                },
                                BorderColor::all(EDGE_DIM),
                            )
                        });
                        let hovered = b.hovered();
                        let lit = key == cursor;
                        let mut b = b
                            .background_color(if lit { PICKED } else if hovered { HOVER } else { NONE })
                            .border_color(&BorderColor::all(if lit { ACCENT } else { EDGE_DIM }))
                            .add(|ui| text(ui, "t", key.cap(osk.shift), NORMAL, if lit { TEXT } else { MUTED }));
                        if b.clicked() {
                            clicks.push(Click::Key(key));
                        }
                    }
                });
            }
        });
}

/// The overlay minimised (`Shown::Mini`): a strip at the bottom with the tab,
/// the focused setting and its value; the keys still move and change it.
fn strip(ui: &mut Imm<CapsUi>, tab: Tab, focused: Option<&View>, ground: Color) {
    ui.ch_id("strip")
        .on_spawn_insert(|| {
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: vmin(0.3),
                    margin: UiRect::bottom(vmin(2.0)),
                    padding: UiRect::axes(vmin(1.6), vmin(0.8)),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(vmin(0.8)),
                    max_width: vw(94.0),
                    ..default()
                },
                BorderColor::all(EDGE),
            )
        })
        .background_color(ground)
        .add(|ui| {
            let line = match focused {
                Some(v) if v.value.is_empty() => format!("{}  |  {}", tab.title(), v.label),
                Some(v) => format!("{}  |  {}:  < {} >", tab.title(), v.label, v.value),
                None => tab.title().to_string(),
            };
            text(ui, "line", line, NORMAL, TEXT);
            text(ui, "keys", "Up / Down: move    Left / Right: change    F2, R3: the full panel    Esc: close", SMALL, MUTED);
        });
}

/// The keys, and the last save's outcome; while a press-to-bind waits,
/// its prompt in place of the keys.
fn footer(ui: &mut Imm<CapsUi>, tab: Tab, status: &str, prompt: Option<&str>) {
    ui.ch_id("footer").on_spawn_insert(|| Node { flex_direction: FlexDirection::Column, row_gap: vmin(0.3), margin: UiRect::top(vmin(0.6)), ..default() }).add(|ui| {
        if let Some(p) = prompt {
            text(ui, "prompt", p.to_string(), NORMAL, ACCENT);
        } else {
            let keys = match tab {
                Tab::Mods => "Up / Down: move   Right: next column, or change   Left: change, or back   Enter, Cross: switch (a pad's button: press the new one)   Backspace, Circle: back   F2, R3: minimise   Esc: close",
                _ => "Up / Down: move    Left / Right: change    Enter, Cross: switch    F2, R3: minimise    Esc, Circle: close",
            };
            text(ui, "keys", keys, SMALL, MUTED);
        }
        if !status.is_empty() {
            text(ui, "status", status.to_string(), SMALL, MUTED);
        }
    });
}

#[cfg(test)]
mod tests {
    use bevy::camera::NormalizedRenderTarget;
    use bevy::picking::backend::HitData;
    use bevy::picking::pointer::{Location, PointerButton, PointerId};
    use bevy::prelude::*;
    use bevy_immediate::ui::clicked::TrackClicked;

    #[derive(Resource, Default)]
    struct Seen(Vec<Entity>);

    fn seen(click: On<Pointer<Click>>, tracked: Query<(), With<TrackClicked>>, mut seen: ResMut<Seen>) {
        if tracked.contains(click.entity) {
            seen.0.push(click.entity);
        }
    }

    #[test]
    fn a_click_stops_at_the_innermost_clickable() {
        let mut world = World::new();
        world.init_resource::<Seen>();
        world.add_observer(super::one_click);
        world.add_observer(seen);
        // The traversal reads `Window` (a click with no parent goes to it).
        world.register_component::<Window>();
        // A row, its `>` button, the button's text.
        let row = world.spawn(TrackClicked).id();
        let button = world.spawn((TrackClicked, ChildOf(row))).id();
        let text = world.spawn(ChildOf(button)).id();
        let location = Location { target: NormalizedRenderTarget::None { width: 1, height: 1 }, position: Vec2::ZERO };
        let click = Click { button: PointerButton::Primary, hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None), duration: std::time::Duration::ZERO, count: 1 };
        world.trigger(Pointer::new(PointerId::Mouse, location.clone(), click.clone(), text));
        assert_eq!(world.resource::<Seen>().0, [button]);
        // The row itself, clicked outside the button, is clicked.
        world.resource_mut::<Seen>().0.clear();
        world.trigger(Pointer::new(PointerId::Mouse, location, click, row));
        assert_eq!(world.resource::<Seen>().0, [row]);
    }
}
