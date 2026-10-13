//! The overlay's drawing, in `bevy_immediate`: rebuilt each frame it's
//! open (the library keeps the entities and changes only what differs),
//! nothing while it's shut (the library despawns what a frame didn't
//! build). Sizes are in fractions of the window's smaller side, so it
//! scales with the window; the font is Bevy's own (the game's are bitmap
//! fonts drawn by the HUD, not fonts `bevy_ui` can take).

use std::hash::Hash;

use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::window::PrimaryWindow;
use bevy_immediate::ui::CapsUi;
use bevy_immediate::ui::clicked::{ImmUiClicked, TrackClicked};
use bevy_immediate::ui::interaction::ImmUiInteraction;
use bevy_immediate::ui::look::ImmUiLook;
use bevy_immediate::ui::text::ImmUiText;
use bevy_immediate::{Imm, ImmCtx};

use super::model::{self, Row, Run, Tab, View, When};
use super::{Intent, Overlay, OverlayCamera};
use crate::display::{self, FrameCap};
use crate::settings::Settings;

const DIM: Color = Color::srgba(0.0, 0.0, 0.0, 0.5);
/// Opaque: the race doesn't show through the panel. (At 0.97 it did,
/// faintly: before the overlay had a picture of its own, the dim was
/// drawn again each frame over the last and the panel sat on black.)
const PANEL: Color = Color::srgb(0.03, 0.045, 0.08);
const EDGE: Color = Color::srgba(0.35, 0.6, 0.95, 0.8);
const ACCENT: Color = Color::srgb(0.45, 0.72, 1.0);
const TEXT: Color = Color::srgb(0.93, 0.95, 0.98);
const MUTED: Color = Color::srgb(0.62, 0.66, 0.72);
const OFF: Color = Color::srgb(0.42, 0.44, 0.48);
const LIVE: Color = Color::srgb(0.5, 0.85, 0.55);
const LATER: Color = Color::srgb(0.95, 0.75, 0.35);
const PICKED: Color = Color::srgba(0.16, 0.36, 0.72, 0.6);
const HOVER: Color = Color::srgba(1.0, 1.0, 1.0, 0.07);
const NONE: Color = Color::srgba(0.0, 0.0, 0.0, 0.0);

/// Text sizes, in hundredths of the window's smaller side.
const BIG: f32 = 3.6;
const NORMAL: f32 = 2.4;
const SMALL: f32 = 1.75;
/// A level's indent in the mods tab's tree.
const INDENT: f32 = 3.0;

/// What the mouse did this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Click {
    Tab(Tab),
    /// A row, and the step (0 the row itself, −1 its `<`, +1 its `>`).
    Row(usize, i32),
    /// A group's `+` / `-`: fold or open it.
    Fold(usize),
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
) {
    let Ok((cam, mut camera)) = cams.single_mut() else { return };
    // The debug readout and graph (`crate::debug`) are drawn on it too.
    let active = overlay.open || settings.debug_view().wants_camera();
    if camera.is_active != active {
        camera.is_active = active;
    }
    if !overlay.open {
        overlay.intents.clear();
        return;
    }
    let run = Run { trace: overlay.trace };

    // The presses, then the build (whose clicks count next frame's build).
    let intents = std::mem::take(&mut overlay.intents);
    let mut changed = false;
    for i in intents {
        changed |= press(&mut overlay, &mut settings, run, i);
    }

    let tab = overlay.tab;
    let rows = Row::of(tab, &settings, &overlay.folded);
    let picked = overlay.row[tab as usize].min(rows.len() - 1);
    let views: Vec<(Row, View)> = rows.iter().map(|&r| (r, model::view(r, &settings, run))).collect();
    let folded = overlay.folded.clone();
    let status = overlay.status.clone();
    let mut clicks = Vec::new();
    let mut shown = None;
    let mut root = ctx.build_immediate_root("ssx3-settings-overlay");
    root.ch_id("dim")
        .on_spawn_insert(move || {
            (
                Node { position_type: PositionType::Absolute, left: px(0.0), top: px(0.0), width: percent(100.0), height: percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
                BackgroundColor(DIM),
                UiTargetCamera(cam),
                GlobalZIndex(i32::MAX - 1),
            )
        })
        .add(|ui| {
            ui.ch_id("panel")
                .on_spawn_insert(|| {
                    (
                        Node {
                            flex_direction: FlexDirection::Column,
                            width: vmin(100.0),
                            max_width: vw(94.0),
                            max_height: vh(94.0),
                            padding: UiRect::all(vmin(2.2)),
                            row_gap: vmin(1.0),
                            border: UiRect::all(px(2.0)),
                            border_radius: BorderRadius::all(vmin(1.2)),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        BackgroundColor(PANEL),
                        BorderColor::all(EDGE),
                    )
                })
                .add(|ui| {
                    header(ui, &mut clicks);
                    tabs(ui, tab, &mut clicks);
                    shown = Some(list(ui, tab, picked, &views, &folded, &mut clicks));
                    footer(ui, tab, &status);
                });
        });

    overlay.shown = shown.and_then(|(l, r)| Some((l, r?)));
    for c in clicks {
        match c {
            Click::Tab(t) => overlay.tab = t,
            Click::Row(k, step) => {
                overlay.row[tab as usize] = k;
                changed |= model::change(rows[k], &mut settings, run, step);
            }
            Click::Fold(k) => {
                overlay.row[tab as usize] = k;
                model::fold(rows[k], &mut overlay.folded, 0);
            }
            Click::Close => overlay.open = false,
        }
    }
    if changed {
        commit(&settings, &mut overlay, &mut args, &mut windows, &mut cap);
    }
}

/// A key's or a button's press. Returns whether the settings changed.
fn press(overlay: &mut Overlay, settings: &mut Settings, run: Run, i: Intent) -> bool {
    let tab = overlay.tab;
    let rows = Row::of(tab, settings, &overlay.folded);
    let n = rows.len();
    let k = &mut overlay.row[tab as usize];
    *k = (*k).min(n - 1);
    match i {
        Intent::Up => *k = (*k + n - 1) % n,
        Intent::Down => *k = (*k + 1) % n,
        // On a group's row, Left folds it and Right opens it.
        Intent::Left | Intent::Right => {
            let step = if i == Intent::Left { -1 } else { 1 };
            if !model::fold(rows[*k], &mut overlay.folded, step) {
                return model::change(rows[*k], settings, run, step);
            }
        }
        Intent::Confirm => return model::change(rows[*k], settings, run, 0),
        Intent::Tab(s) => overlay.tab = tab.step(s),
        Intent::Close => overlay.open = false,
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
    info!("settings overlay: display {:?}, mods [{}], debug {:?}; {}", settings.effective(), settings.mods.join(", "), settings.debug_view(), overlay.status);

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
        When::Restart | When::NextRace => LATER,
        When::Windowed | When::Fixed(_) => OFF,
    }
}

/// The tab's rows; the list's entity and the picked row's, for
/// [`scroll_to_picked`].
fn list(ui: &mut Imm<CapsUi>, tab: Tab, picked: usize, views: &[(Row, View)], folded: &[model::Group], clicks: &mut Vec<Click>) -> (Entity, Option<Entity>) {
    let mut picked_row = None;
    let list = ui
        .ch_id(("list", tab))
        .on_spawn_insert(|| (Node { flex_direction: FlexDirection::Column, row_gap: vmin(0.5), overflow: Overflow::scroll_y(), flex_shrink: 1.0, ..default() }, ScrollPosition::default()))
        .add(|ui| {
            for (k, (row, v)) in views.iter().enumerate() {
                // The debug tab's sections (the mods tab's tree has its
                // packs for heads).
                let section = match row {
                    Row::Debug(crate::debug::Item::RaceLine) => Some("In the world (none of them the game's)"),
                    Row::Debug(crate::debug::Item::Readouts) => Some("On the screen"),
                    _ => None,
                };
                if let Some(s) = section {
                    ui.ch_id(("section", k)).on_spawn_insert(|| Node { margin: UiRect::top(vmin(0.8)), ..default() }).add(|ui| text(ui, "t", s, SMALL, ACCENT));
                }
                let fold = match row {
                    Row::Group(g, _) => Some(folded.contains(g)),
                    _ => None,
                };
                let e = line(ui, k, row.depth(), fold, k == picked, v, clicks);
                if k == picked {
                    picked_row = Some(e);
                }
            }
        })
        .entity();
    (list, picked_row)
}

/// The picked row kept in the list's view (the mods tab, with a mod's
/// options open, is longer than the panel). After the layout: a move shows
/// from the next frame.
pub fn scroll_to_picked(overlay: Res<Overlay>, mut lists: Query<(&ComputedNode, &UiGlobalTransform, &mut ScrollPosition)>, rows: Query<(&ComputedNode, &UiGlobalTransform)>) {
    let Some((list, row)) = overlay.shown.filter(|_| overlay.open) else { return };
    let (Ok((ln, lt, mut scroll)), Ok((rn, rt))) = (lists.get_mut(list), rows.get(row)) else { return };
    if ln.size().y <= 0.0 || rn.size().y <= 0.0 {
        return;
    }
    let (top, bottom) = (lt.translation.y - ln.size().y * 0.5, lt.translation.y + ln.size().y * 0.5);
    let (row_top, row_bottom) = (rt.translation.y - rn.size().y * 0.5, rt.translation.y + rn.size().y * 0.5);
    let shift = if row_top < top { row_top - top } else if row_bottom > bottom { (row_bottom - bottom).min(row_top - top) } else { 0.0 };
    if shift != 0.0 {
        scroll.y = (scroll.y + shift * ln.inverse_scale_factor()).max(0.0);
    }
}

/// A row: `depth` its indent in the mods tab's tree, `fold` a group's
/// state (`Some(true)` folded), drawn as a `+` / `-` to click.
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut Imm<CapsUi>, k: usize, depth: u8, fold: Option<bool>, picked: bool, v: &View, clicks: &mut Vec<Click>) -> Entity {
    let enabled = v.enabled();
    let main = if enabled { TEXT } else { OFF };
    let mut step = None;
    let mut folding = false;
    // Keyed by the depth too: the node is set as it spawns, and a fold
    // moves other rows to this place.
    let mut e = ui.ch_id(("row", k, depth)).on_spawn_insert(move || Node {
        flex_direction: FlexDirection::Column,
        margin: UiRect::left(vmin(INDENT * f32::from(depth))),
        padding: UiRect::axes(vmin(1.4), vmin(0.6)),
        border: UiRect::left(vmin(0.5)),
        row_gap: vmin(0.2),
        ..default()
    });
    let hovered = e.hovered();
    let mut e = e
        .background_color(if picked { PICKED } else if hovered { HOVER } else { NONE })
        .border_color(&BorderColor::all(if picked { ACCENT } else { NONE }))
        .add(|ui| {
            ui.ch_id("top").on_spawn_insert(|| row_node(1.2)).add(|ui| {
                if let Some(shut) = fold {
                    let mut b = ui.ch_id("fold").on_spawn_insert(|| Node { padding: UiRect::axes(vmin(0.6), vmin(0.0)), border: UiRect::all(px(1.0)), border_radius: BorderRadius::all(vmin(0.4)), ..default() });
                    let hovered = b.hovered();
                    let mut b = b.background_color(if hovered { HOVER } else { NONE }).border_color(&BorderColor::all(MUTED)).add(|ui| text(ui, "t", if shut { "+" } else { "-" }, NORMAL, ACCENT));
                    if b.clicked() {
                        folding = true;
                    }
                }
                if let Some(on) = v.on {
                    let lit = (on || v.partly) && enabled;
                    text(ui, "box", if on { "[x]" } else if v.partly { "[-]" } else { "[ ]" }, NORMAL, if lit { ACCENT } else { main });
                }
                ui.ch_id("label").on_spawn_insert(|| Node { flex_grow: 1.0, ..default() }).add(|ui| text(ui, "t", v.label.clone(), NORMAL, main));
                if v.on.is_none() {
                    // A list of values: `<` and `>` step it.
                    for (id, s, d) in [("prev", "<", -1), ("value", "", 0), ("next", ">", 1)] {
                        if d == 0 {
                            ui.ch_id(id).on_spawn_insert(|| Node { min_width: vmin(22.0), justify_content: JustifyContent::Center, ..default() }).add(|ui| text(ui, "t", v.value.clone(), NORMAL, main));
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
                    text(ui, "value", v.value.clone(), SMALL, MUTED);
                }
            });
            ui.ch_id("bottom").on_spawn_insert(|| row_node(1.2)).add(|ui| {
                ui.ch_id("about").on_spawn_insert(|| Node { flex_grow: 1.0, flex_shrink: 1.0, ..default() }).add(|ui| text(ui, "t", v.about.clone(), SMALL, MUTED));
                ui.ch_id("when").on_spawn_insert(|| Node { flex_shrink: 0.0, ..default() }).add(|ui| text(ui, "t", v.when.text(), SMALL, when_color(v.when)));
            });
            if let Some(n) = v.not_yet {
                text(ui, "not-yet", n, SMALL, OFF);
            }
        });
    if folding {
        clicks.push(Click::Fold(k));
    } else if let Some(d) = step {
        clicks.push(Click::Row(k, d));
    } else if e.clicked() {
        clicks.push(Click::Row(k, 0));
    }
    e.entity()
}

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

fn footer(ui: &mut Imm<CapsUi>, tab: Tab, status: &str) {
    ui.ch_id("footer").on_spawn_insert(|| Node { flex_direction: FlexDirection::Column, row_gap: vmin(0.3), margin: UiRect::top(vmin(0.6)), ..default() }).add(|ui| {
        let keys = match tab {
            Tab::Mods => "Up / Down: move   Left / Right: change, fold   Enter, Cross: switch   Esc, Circle: close",
            _ => "Up / Down: move    Left / Right: change    Enter, Cross: switch    Esc, Circle: close",
        };
        text(ui, "keys", keys, SMALL, MUTED);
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
