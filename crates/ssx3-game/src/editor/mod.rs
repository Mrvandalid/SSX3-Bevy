//! The map editor (`--edit <file>`; `docs/map-editor.md`): the world's
//! instances moved, turned, scaled, copied and taken out with the mouse and
//! a panel, saved as the `map-edit` mod's file (`ssx3_mods::map_edit`), and
//! ridden through that mod. A tool of the port's, like the inspection
//! camera: the race is what the mod makes of the file, the editor only
//! writes it.
//!
//! Ctrl+E opens and shuts it. Open, the game is frozen (as G freezes it) and
//! the main view flies (the fly camera: right mouse to look, WASD, Q/E).
//! A left click picks the instance under the cursor; the panel edits it.
//! While open the drawn instances follow the edits at once; the collision,
//! the draw test's boxes and the copies' meshes follow when the race is
//! loaded again (Save & ride), since they are built from the edited world.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContexts, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext, egui};
use bevy_egui::input::EguiWantsInput;
use ssx3_formats::world::model::{Instance, ObjectId};
use ssx3_mods::map_edit::{Edit, Edits, Place, place_instance};

use crate::Args;
use crate::world::ScriptInstance;

pub struct EditorPlugin;

impl Plugin for EditorPlugin {
    fn build(&self, app: &mut App) {
        let Some(file) = app.world().resource::<Args>().edit.clone() else { return };
        let file = PathBuf::from(file);
        let state = State::read(&file);
        app.add_plugins(EguiPlugin::default())
            .insert_resource(EguiGlobalSettings { auto_create_primary_context: false, enable_absorb_bevy_input_system: true, ..default() })
            .insert_resource(Editor { file, saved: state.clone(), state, step: 0.5, turn: 15.0, ..default() })
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, (entered, toggle, keys, pick, focus, show).chain().after(crate::ui::inspect::InspectCamSet).in_set(crate::mode::RaceSystems))
            .add_systems(EguiPrimaryContextPass, (fonts, panel.run_if(in_state(crate::mode::AppState::Race))).chain());
    }
}

/// What the race's load hands the editor (`crate::world`'s parse): the
/// disc's instances, before the edits, and the id each copy of the file
/// took in the world loaded.
#[derive(Resource)]
pub struct Loaded {
    pub disc: Vec<(u8, Instance)>,
    pub copies: Vec<Option<ObjectId>>,
    /// The instances' and models' names (`bam.psm`), where known.
    pub names: HashMap<ObjectId, String>,
    pub model_names: HashMap<ObjectId, String>,
}

/// The edits as the editor holds them: each disc instance's place (moves),
/// the copies, the removals. A copy's place is from its original as on the
/// disc.
#[derive(Debug, Clone, Default, PartialEq)]
struct State {
    moves: BTreeMap<ObjectId, Place>,
    copies: Vec<CopyItem>,
    removed: BTreeSet<ObjectId>,
}

#[derive(Debug, Clone, PartialEq)]
struct CopyItem {
    source: ObjectId,
    place: Place,
    /// Its id in the world loaded, when it was in the file the race loaded.
    drawn: Option<ObjectId>,
}

impl State {
    /// The file's edits, or none (said in the log) when it is missing or
    /// wrong.
    fn read(file: &std::path::Path) -> State {
        let Ok(text) = std::fs::read_to_string(file) else {
            info!("editor: {} is new", file.display());
            return State::default();
        };
        match Edits::parse(&text) {
            Ok(e) => State::of(&e),
            Err(e) => {
                warn!("editor: {}: {e} (starting empty)", file.display());
                State::default()
            }
        }
    }

    fn of(e: &Edits) -> State {
        let mut s = State::default();
        for edit in &e.edits {
            match *edit {
                Edit::Move(id, p) => {
                    let q = s.moves.entry(id).or_default();
                    *q = compose(*q, p);
                }
                Edit::Copy(source, place) => s.copies.push(CopyItem { source, place, drawn: None }),
                Edit::Remove(id) => {
                    s.removed.insert(id);
                }
            }
        }
        s
    }

    fn edits(&self) -> Edits {
        let mut edits: Vec<Edit> = self.copies.iter().map(|c| Edit::Copy(c.source, c.place)).collect();
        edits.extend(self.moves.iter().filter(|(_, p)| **p != Place::default()).map(|(id, p)| Edit::Move(*id, *p)));
        edits.extend(self.removed.iter().map(|id| Edit::Remove(*id)));
        Edits { edits }
    }

    /// The same edits, the copies' drawn ids aside.
    fn same(&self, other: &State) -> bool {
        self.moves == other.moves && self.removed == other.removed && self.copies.len() == other.copies.len() && self.copies.iter().zip(&other.copies).all(|(a, b)| a.source == b.source && a.place == b.place)
    }
}

/// `a` then `b`: the offsets add, the turns add, the scales multiply (each
/// about the instance's own place).
fn compose(a: Place, b: Place) -> Place {
    Place { offset: a.offset + b.offset, yaw: a.yaw + b.yaw, scale: a.scale * b.scale }
}

/// What is selected: a disc instance, or a copy by its place in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sel {
    Disc(ObjectId),
    Copy(usize),
}

#[derive(Resource, Default)]
pub struct Editor {
    pub open: bool,
    file: PathBuf,
    state: State,
    saved: State,
    undo: Vec<State>,
    redo: Vec<State>,
    selected: Option<Sel>,
    /// The last pick's other instances under the cursor, nearest first.
    under: Vec<Sel>,
    /// The nudge's step (m) and turn (degrees).
    step: f32,
    turn: f32,
    /// The disc's instances by id ([`Loaded::disc`]).
    index: HashMap<ObjectId, usize>,
    /// The edits the drawn instances show.
    shown: State,
    message: String,
    /// The main view was the chase camera when the editor opened it as the
    /// fly camera: put back on shutting.
    took_camera: bool,
    /// Fly the camera to the selection next frame ([`focus`]).
    focus: bool,
}

impl Editor {
    /// Keeps the state for undo before a change.
    fn push(&mut self) {
        self.undo.push(self.state.clone());
        self.redo.clear();
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
    }

    fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.state, s));
            self.selected = self.selected.filter(|s| self.valid(*s));
        }
    }

    fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.state, s));
            self.selected = self.selected.filter(|s| self.valid(*s));
        }
    }

    fn valid(&self, s: Sel) -> bool {
        match s {
            Sel::Disc(id) => !self.state.removed.contains(&id),
            Sel::Copy(k) => k < self.state.copies.len(),
        }
    }

    /// The selection's place, relative to its disc instance's.
    fn place_mut(&mut self, s: Sel) -> &mut Place {
        match s {
            Sel::Disc(id) => self.state.moves.entry(id).or_default(),
            Sel::Copy(k) => &mut self.state.copies[k].place,
        }
    }

    fn place(&self, s: Sel) -> Place {
        match s {
            Sel::Disc(id) => self.state.moves.get(&id).copied().unwrap_or_default(),
            Sel::Copy(k) => self.state.copies.get(k).map_or_else(Place::default, |c| c.place),
        }
    }

    /// The disc instance a selection is placed from.
    fn source(&self, s: Sel) -> Option<ObjectId> {
        match s {
            Sel::Disc(id) => Some(id),
            Sel::Copy(k) => self.state.copies.get(k).map(|c| c.source),
        }
    }

    /// The selection as placed now.
    fn placed(&self, loaded: &Loaded, s: Sel) -> Option<Instance> {
        let id = self.source(s)?;
        let mut i = loaded.disc.get(*self.index.get(&id)?)?.1.clone();
        place_instance(&mut i, &self.place(s));
        Some(i)
    }

    fn save(&mut self) -> bool {
        match std::fs::write(&self.file, self.state.edits().to_toml()) {
            Ok(()) => {
                self.saved = self.state.clone();
                self.message = format!("saved {}", self.file.display());
                info!("editor: {}", self.message);
                true
            }
            Err(e) => {
                self.message = format!("{}: {e}", self.file.display());
                warn!("editor: {}", self.message);
                false
            }
        }
    }

    fn dirty(&self) -> bool {
        !self.state.same(&self.saved)
    }

    /// Selects the copy made of `s`, a step along the world's X from it.
    fn copy(&mut self, s: Sel) {
        let Some(source) = self.source(s) else { return };
        self.push();
        let place = compose(self.place(s), Place { offset: Vec3::new(self.step * 100.0, 0.0, 0.0), ..default() });
        self.state.copies.push(CopyItem { source, place, drawn: None });
        self.selected = Some(Sel::Copy(self.state.copies.len() - 1));
    }

    fn remove(&mut self, s: Sel) {
        self.push();
        match s {
            Sel::Disc(id) => {
                self.state.moves.remove(&id);
                self.state.removed.insert(id);
            }
            Sel::Copy(k) => {
                self.state.copies.remove(k);
            }
        }
        self.selected = None;
    }
}

/// A render layer nothing else draws on: the editor's camera draws only
/// egui, none of the game's 2D (on layer 0).
const LAYER: usize = 27;

/// The camera egui draws with: over everything on the window, clearing
/// nothing, drawing nothing of the game's.
fn spawn_camera(mut commands: Commands) {
    commands.spawn((Camera2d, Camera { order: 2000, clear_color: ClearColorConfig::None, ..default() }, bevy::camera::visibility::RenderLayers::layer(LAYER), PrimaryEguiContext));
}

/// A race loaded: the edits read again (the file is what the race was made
/// from), each copy given its id in the world loaded.
fn entered(mut ed: ResMut<Editor>, loaded: Option<Res<Loaded>>) {
    let Some(loaded) = loaded.filter(|l| l.is_added()) else { return };
    ed.index = loaded.disc.iter().enumerate().map(|(k, (_, i))| (i.id, k)).collect();
    let mut state = State::read(&ed.file);
    for (c, id) in state.copies.iter_mut().zip(&loaded.copies) {
        c.drawn = *id;
    }
    // What the load drew: the file's edits.
    ed.shown = state.clone();
    ed.saved = state.clone();
    ed.state = state;
    (ed.undo, ed.redo, ed.selected, ed.under) = (Vec::new(), Vec::new(), None, Vec::new());
}

fn ctrl(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
}

/// Ctrl+E: the editor opened (the game frozen, the main view flying) or
/// shut (the game going on, the race's camera back).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn toggle(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut ed: ResMut<Editor>,
    mut inspect: ResMut<crate::ui::inspect::Inspect>,
    mut virt: ResMut<Time<Virtual>>,
    far: Res<crate::ui::flycam::ViewerFar>,
    cams: Query<(Entity, &GlobalTransform, Has<crate::ui::flycam::FlyCam>), crate::views::MainView>,
    loaded: Option<Res<Loaded>>,
    mut hook: Local<(bool, u32)>,
) {
    // `SSX3_EDITOR_OPEN=<location>:<index>`: an agent's run opens the
    // editor as the race is loaded, that instance selected and looked at.
    // (Ninety frames after the load, the race's fade in over.)
    if loaded.is_some() && !hook.0 {
        hook.1 += 1;
    }
    let hooked = !hook.0 && hook.1 > 90 && !cams.is_empty() && std::env::var("SSX3_EDITOR_OPEN").is_ok_and(|v| !v.is_empty());
    if hooked {
        hook.0 = true;
        let id = std::env::var("SSX3_EDITOR_OPEN").ok().and_then(|v| {
            let (l, n) = v.split_once(':')?;
            Some((l.trim().parse().ok()?, n.trim().parse().ok()?))
        });
        ed.selected = id.filter(|id| ed.index.contains_key(id)).map(Sel::Disc);
        ed.focus = ed.selected.is_some();
    } else if !(ctrl(&keys) && keys.just_pressed(KeyCode::KeyE)) {
        return;
    }
    ed.open = !ed.open;
    inspect.camera = false;
    inspect.set_frozen(&mut virt, ed.open);
    for (e, t, flying) in &cams {
        if ed.open && !flying {
            let (cam, _) = crate::ui::flycam::FlyCam::looking_at(t.translation(), t.translation() + t.forward().as_vec3());
            commands.entity(e).remove::<crate::ride::ChaseCam>().insert((cam, crate::render::projection::viewer(far.0)));
            ed.took_camera = true;
        } else if !ed.open && ed.took_camera {
            commands.entity(e).remove::<crate::ui::flycam::FlyCam>().insert(crate::ride::ChaseCam);
        }
    }
    if !ed.open {
        ed.took_camera = false;
    }
    info!("editor {}", if ed.open { "open" } else { "shut" });
}

/// The fly camera put to look at the selection from where it looks now,
/// far enough back to see all of it.
fn focus(mut ed: ResMut<Editor>, loaded: Option<Res<Loaded>>, mut cams: Query<(&mut crate::ui::flycam::FlyCam, &mut Transform), crate::views::MainView>) {
    if !std::mem::take(&mut ed.focus) {
        return;
    }
    let (Some(loaded), Some(s)) = (loaded, ed.selected) else { return };
    let Some(i) = ed.placed(&loaded, s) else { return };
    let axes = crate::world::axes();
    let (a, b) = (axes.transform_point3(Vec3::from(i.bounds.0)), axes.transform_point3(Vec3::from(i.bounds.1)));
    let centre = (a + b) * 0.5;
    let back = (a - b).length().max(2.0) * 1.2 + 2.0;
    for (mut cam, mut t) in &mut cams {
        let dir = t.forward().as_vec3();
        let (c, nt) = crate::ui::flycam::FlyCam::looking_at(centre - dir * back, centre);
        (cam.yaw, cam.pitch) = (c.yaw, c.pitch);
        *t = nt;
    }
}

/// The editor's keys while open, when egui isn't typing: Ctrl+Z, Ctrl+Y,
/// Ctrl+S; with a selection the arrows move it across the view's ground
/// plane, Page Up/Down up and down (Shift ×10), `[` and `]` turn it,
/// Delete takes it out, Ctrl+D copies it. (A click on nothing lets it go.)
fn keys(keys: Res<ButtonInput<KeyCode>>, mut ed: ResMut<Editor>, wants: Res<EguiWantsInput>, cams: Query<&GlobalTransform, (crate::views::MainView, With<crate::ui::flycam::FlyCam>)>) {
    if !ed.open || wants.wants_any_keyboard_input() {
        return;
    }
    if ctrl(&keys) {
        if keys.just_pressed(KeyCode::KeyZ) {
            ed.undo();
        } else if keys.just_pressed(KeyCode::KeyY) {
            ed.redo();
        } else if keys.just_pressed(KeyCode::KeyS) {
            ed.save();
        } else if keys.just_pressed(KeyCode::KeyD)
            && let Some(s) = ed.selected
        {
            ed.copy(s);
        }
        return;
    }
    let Some(s) = ed.selected else { return };
    if keys.just_pressed(KeyCode::Delete) {
        ed.remove(s);
        return;
    }
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let step = ed.step * if shift { 10.0 } else { 1.0 } * 100.0;
    // The view's forward and right on the ground, in game axes (Bevy's
    // (x, y, z) is the game's (x, z, -y)).
    let (fwd, right) = cams.iter().next().map_or((Vec3::Y, Vec3::X), |t| {
        let to_game = |v: Vec3| Vec3::new(v.x, -v.z, 0.0).normalize_or(Vec3::X);
        (to_game(t.forward().as_vec3()), to_game(t.right().as_vec3()))
    });
    let mut d = Place::default();
    for (key, v) in [(KeyCode::ArrowUp, fwd), (KeyCode::ArrowDown, -fwd), (KeyCode::ArrowRight, right), (KeyCode::ArrowLeft, -right), (KeyCode::PageUp, Vec3::Z), (KeyCode::PageDown, -Vec3::Z)] {
        if keys.just_pressed(key) {
            d.offset += v * step;
        }
    }
    if keys.just_pressed(KeyCode::BracketLeft) {
        d.yaw += ed.turn;
    }
    if keys.just_pressed(KeyCode::BracketRight) {
        d.yaw -= ed.turn;
    }
    if d != Place::default() {
        ed.push();
        let p = ed.place_mut(s);
        *p = compose(*p, d);
    }
}

/// The ray under the cursor, in game space (cm), from the main view.
fn cursor_ray(at: Vec2, frame: &crate::render::present::Frame, cam: (&Camera, &GlobalTransform)) -> Option<(Vec3, Vec3)> {
    // The window's picture (`shown_at`, `shown`) is the target's image
    // (`size`), whose viewport (`at`, `rect`) the view draws into.
    let u = (at - frame.shown_at.as_vec2()) / frame.shown.as_vec2().max(Vec2::ONE);
    let px = u * frame.size.as_vec2();
    let v = (px - frame.at.as_vec2()) / frame.rect.as_vec2().max(Vec2::ONE);
    if !(0.0..=1.0).contains(&v.x) || !(0.0..=1.0).contains(&v.y) {
        return None;
    }
    let ndc = Vec3::new(v.x * 2.0 - 1.0, 1.0 - v.y * 2.0, 1.0);
    let (camera, gt) = cam;
    let near = camera.ndc_to_world(gt, ndc)?;
    let origin = gt.translation();
    let dir = (near - origin).normalize_or_zero();
    let game = |p: Vec3| Vec3::new(p.x, -p.z, p.y);
    (dir != Vec3::ZERO).then(|| (game(origin) * 100.0, game(dir)))
}

/// Where the ray enters and leaves the box, if it meets it.
fn ray_box(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3) -> Option<(f32, f32)> {
    let inv = d.recip();
    let (a, b) = ((lo - o) * inv, (hi - o) * inv);
    let (t0, t1) = (a.min(b).max_element(), a.max(b).min_element());
    (t1 >= t0.max(0.0)).then_some((t0, t1))
}

/// A left click picks the instance under the cursor: the smallest box
/// holding the first solid point the ray meets, else the nearest box the
/// ray enters before it (none holding the camera).
#[allow(clippy::too_many_arguments)]
fn pick(
    buttons: Res<ButtonInput<MouseButton>>,
    mut ed: ResMut<Editor>,
    wants: Res<EguiWantsInput>,
    loaded: Option<Res<Loaded>>,
    ride: Option<Res<crate::ride::Ride>>,
    frame: Res<crate::render::present::Frame>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cams: Query<(&Camera, &GlobalTransform), crate::views::MainView>,
    mut hook: Local<bool>,
) {
    let (Some(loaded), Ok(window)) = (loaded, windows.single()) else { return };
    // `SSX3_EDITOR_CLICK=<x>,<y>`: an agent's run clicks once there (shares
    // of the window's width and height) as the editor opens.
    let hooked = (ed.open && !*hook).then(|| std::env::var("SSX3_EDITOR_CLICK").ok()).flatten().and_then(|v| {
        let (x, y) = v.split_once(',')?;
        Some(Vec2::new(x.trim().parse().ok()?, y.trim().parse().ok()?) * window.physical_size().as_vec2())
    });
    *hook |= ed.open;
    let at = match hooked {
        Some(at) => at,
        None if !ed.open || wants.wants_any_pointer_input() || !buttons.just_pressed(MouseButton::Left) => return,
        None => match window.physical_cursor_position() {
            Some(at) => at,
            None => return,
        },
    };
    let Some(cam) = cams.iter().next() else { return };
    let Some((o, d)) = cursor_ray(at, &frame, cam) else { return };
    let solid = ride.as_ref().and_then(|r| r.world.raycast(o, d, 1.0e7)).map(|h| h.point);
    let mut sels: Vec<Sel> = loaded.disc.iter().map(|(_, i)| i.id).filter(|id| !ed.state.removed.contains(id)).map(Sel::Disc).collect();
    sels.extend((0..ed.state.copies.len()).map(Sel::Copy));
    let mut holding: Vec<(f32, Sel)> = Vec::new();
    let mut entered: Vec<(f32, Sel)> = Vec::new();
    for s in sels {
        let bounds = match s {
            Sel::Disc(id) if !ed.state.moves.contains_key(&id) => ed.index.get(&id).map(|&k| loaded.disc[k].1.bounds),
            _ => ed.placed(&loaded, s).map(|i| i.bounds),
        };
        let Some((lo, hi)) = bounds.map(|(a, b)| (Vec3::from(a), Vec3::from(b))) else { continue };
        let Some((t0, _)) = ray_box(o, d, lo, hi) else { continue };
        if t0 <= 0.0 {
            continue;
        }
        let volume = (hi - lo).max(Vec3::splat(1.0)).element_product();
        if let Some(p) = solid {
            let pad = Vec3::splat(20.0);
            if p.cmpge(lo - pad).all() && p.cmple(hi + pad).all() {
                holding.push((volume, s));
                continue;
            }
            if t0 > (p - o).length() {
                continue;
            }
        }
        entered.push((t0, s));
    }
    holding.sort_by(|a, b| a.0.total_cmp(&b.0));
    entered.sort_by(|a, b| a.0.total_cmp(&b.0));
    let under: Vec<Sel> = holding.iter().chain(&entered).map(|(_, s)| *s).take(12).collect();
    ed.selected = under.first().copied();
    ed.under = under;
}

/// The drawn instances moved to the edits as they change: each root's
/// transform from its disc instance as placed, a removed one's scaled to
/// nothing.
fn show(mut ed: ResMut<Editor>, loaded: Option<Res<Loaded>>, mut roots: Query<(&ScriptInstance, &mut Transform)>, mut gizmos: Gizmos) {
    let Some(loaded) = loaded else { return };
    if ed.open {
        draw_boxes(&ed, &loaded, &mut gizmos);
    }
    if ed.shown == ed.state {
        return;
    }
    // Every id whose drawing changes: by its place now, or hidden.
    let mut want: HashMap<ObjectId, Option<Instance>> = HashMap::new();
    let (old, new) = (&ed.shown, &ed.state);
    for id in old.moves.keys().chain(new.moves.keys()).chain(&old.removed).chain(&new.removed) {
        let placed = (!new.removed.contains(id)).then(|| ed.placed(&loaded, Sel::Disc(*id))).flatten();
        want.insert(*id, placed);
    }
    for c in old.copies.iter().filter_map(|c| c.drawn) {
        want.insert(c, None);
    }
    for (k, c) in new.copies.iter().enumerate() {
        if let Some(id) = c.drawn {
            want.insert(id, ed.placed(&loaded, Sel::Copy(k)));
        }
    }
    let axes = crate::world::axes();
    let axes_inv = axes.inverse();
    for (si, mut t) in &mut roots {
        if let Some(placed) = want.get(&(si.location, si.id)) {
            *t = match placed {
                Some(i) => Transform::from_matrix(axes * crate::world::game_matrix(&i.matrix) * axes_inv),
                None => Transform::from_scale(Vec3::ZERO),
            };
        }
    }
    ed.shown = ed.state.clone();
}

/// The selection's box, and the copies not drawn yet (made since the race
/// loaded) as boxes.
fn draw_boxes(ed: &Editor, loaded: &Loaded, gizmos: &mut Gizmos) {
    let axes = crate::world::axes();
    let mut draw = |i: &Instance, colour: Color| {
        let (lo, hi) = (Vec3::from(i.bounds.0), Vec3::from(i.bounds.1));
        let (a, b) = (axes.transform_point3(lo), axes.transform_point3(hi));
        let (min, max) = (a.min(b), a.max(b));
        gizmos.cube(Transform::from_translation((min + max) * 0.5).with_scale(max - min), colour);
    };
    for (k, c) in ed.state.copies.iter().enumerate() {
        if c.drawn.is_none()
            && let Some(i) = ed.placed(loaded, Sel::Copy(k))
        {
            draw(&i, Color::srgb(0.2, 0.6, 1.0));
        }
    }
    if let Some(i) = ed.selected.and_then(|s| ed.placed(loaded, s)) {
        draw(&i, Color::srgb(1.0, 0.8, 0.1));
    }
}

fn label(ed: &Editor, loaded: &Loaded, s: Sel) -> String {
    let Some(id) = ed.source(s) else { return "?".into() };
    let name = loaded.names.get(&id).map_or("", String::as_str);
    match s {
        Sel::Disc(_) => format!("{id:?} {name}"),
        Sel::Copy(k) => format!("copy {k} of {id:?} {name}"),
    }
}

/// egui's text in Exo 2, a face the port already carries (crisp-ui's, SIL
/// OFL 1.1, its notice in the players' package), in place of egui's own
/// fonts, whose licences the package doesn't take.
fn fonts(mut contexts: EguiContexts, mut done: Local<bool>) -> Result {
    if *done {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let face = &ssx3_mods::vector_font::FACES[1];
    let mut defs = egui::FontDefinitions::empty();
    defs.font_data.insert(face.name.into(), std::sync::Arc::new(egui::FontData::from_static(face.data)));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        defs.families.insert(family, vec![face.name.into()]);
    }
    ctx.set_fonts(defs);
    *done = true;
    Ok(())
}

/// The editor's window.
fn panel(mut contexts: EguiContexts, mut ed: ResMut<Editor>, loaded: Option<Res<Loaded>>, mut commands: Commands) -> Result {
    if !ed.open {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let mut ride = false;
    egui::Window::new("Map editor").default_pos([12.0, 12.0]).default_width(320.0).show(ctx, |ui| {
        ui.label(format!("{}{}", ed.file.display(), if ed.dirty() { " (unsaved)" } else { "" }));
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                ed.save();
            }
            if ui.button("Save & ride").on_hover_text("Save, then load the race again with the edits: the collision and the copies built from them").clicked() {
                ride = ed.save();
            }
            ui.add_enabled_ui(!ed.undo.is_empty(), |ui| {
                if ui.button("Undo").clicked() {
                    ed.undo();
                }
            });
            ui.add_enabled_ui(!ed.redo.is_empty(), |ui| {
                if ui.button("Redo").clicked() {
                    ed.redo();
                }
            });
        });
        ui.label(format!("{} moved, {} copies, {} removed", ed.state.moves.values().filter(|p| **p != Place::default()).count(), ed.state.copies.len(), ed.state.removed.len()));
        if !ed.message.is_empty() {
            ui.weak(ed.message.clone());
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Step");
            ui.add(egui::DragValue::new(&mut ed.step).speed(0.05).range(0.01..=100.0).suffix(" m"));
            ui.label("Turn");
            ui.add(egui::DragValue::new(&mut ed.turn).speed(0.5).range(0.5..=180.0).suffix("°"));
        });
        let Some(loaded) = loaded.as_deref() else {
            ui.label("No world loaded.");
            return;
        };
        let Some(s) = ed.selected else {
            ui.label("Click an object to select it.");
            removed_list(ui, &mut ed, loaded);
            return;
        };
        ui.separator();
        ui.strong(label(&ed, loaded, s));
        if let Some(i) = ed.source(s).and_then(|id| ed.index.get(&id)).map(|&k| &loaded.disc[k].1) {
            ui.label(format!("model {:?} {}", i.model, loaded.model_names.get(&i.model).map_or("", String::as_str)));
        }
        let mut p = ed.place(s);
        let before = p;
        let mut started = false;
        egui::Grid::new("place").num_columns(2).show(ui, |ui| {
            for (name, v) in [("X", &mut p.offset.x), ("Y", &mut p.offset.y), ("Z (up)", &mut p.offset.z)] {
                ui.label(name);
                let mut m = *v / 100.0;
                let r = ui.add(egui::DragValue::new(&mut m).speed(0.05).fixed_decimals(2).suffix(" m"));
                started |= r.drag_started() || (r.changed() && !r.dragged());
                *v = m * 100.0;
                ui.end_row();
            }
            ui.label("Yaw");
            let r = ui.add(egui::DragValue::new(&mut p.yaw).speed(0.5).fixed_decimals(1).suffix("°"));
            started |= r.drag_started() || (r.changed() && !r.dragged());
            ui.end_row();
            ui.label("Scale");
            let r = ui.add(egui::DragValue::new(&mut p.scale).speed(0.01).range(0.05..=20.0).fixed_decimals(2).suffix("×"));
            started |= r.drag_started() || (r.changed() && !r.dragged());
            ui.end_row();
        });
        if p != before {
            if started {
                ed.push();
            }
            *ed.place_mut(s) = p;
        }
        ui.horizontal(|ui| {
            if ui.button("Copy").on_hover_text("Ctrl+D").clicked() {
                ed.copy(s);
            }
            if ui.button("Remove").on_hover_text("Delete").clicked() {
                ed.remove(s);
            }
            if ui.button("Look at").clicked() {
                ed.focus = true;
            }
            if ui.button("Reset").on_hover_text("Back to the disc's place").clicked() && p != Place::default() {
                ed.push();
                *ed.place_mut(s) = Place::default();
            }
        });
        ui.weak("Arrows move, Page Up/Down raise and lower (Shift ×10), [ ] turn; a click on nothing lets go.");
        if ed.under.len() > 1 {
            ui.separator();
            ui.label("Also under the cursor:");
            for o in ed.under.clone() {
                if ui.selectable_label(Some(o) == ed.selected, label(&ed, loaded, o)).clicked() {
                    ed.selected = Some(o);
                }
            }
        }
        removed_list(ui, &mut ed, loaded);
    });
    if ride {
        (ed.open, ed.took_camera) = (false, false);
        crate::mode::RaceLeave::ask(&mut commands, crate::ui::loadscreen::Loading::to_race);
    }
    Ok(())
}

/// The removed instances, each to put back.
fn removed_list(ui: &mut egui::Ui, ed: &mut Editor, loaded: &Loaded) {
    if ed.state.removed.is_empty() {
        return;
    }
    ui.separator();
    egui::CollapsingHeader::new(format!("Removed ({})", ed.state.removed.len())).show(ui, |ui| {
        for id in ed.state.removed.clone() {
            ui.horizontal(|ui| {
                ui.label(format!("{id:?} {}", loaded.names.get(&id).map_or("", String::as_str)));
                if ui.small_button("Put back").clicked() {
                    ed.push();
                    ed.state.removed.remove(&id);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_writes_and_reads_back() {
        let mut s = State::default();
        s.moves.insert((8, 3), Place { offset: Vec3::new(100.0, 0.0, 50.0), yaw: 30.0, scale: 1.0 });
        s.moves.insert((8, 4), Place::default());
        s.copies.push(CopyItem { source: (8, 3), place: Place { scale: 2.0, ..default() }, drawn: None });
        s.removed.insert((9, 1));
        let back = State::of(&Edits::parse(&s.edits().to_toml()).unwrap());
        // The move that does nothing isn't written.
        s.moves.remove(&(8, 4));
        assert!(back.same(&s));
    }

    #[test]
    fn a_ray_meets_a_box() {
        assert_eq!(ray_box(Vec3::ZERO, Vec3::X, Vec3::new(2.0, -1.0, -1.0), Vec3::new(4.0, 1.0, 1.0)), Some((2.0, 4.0)));
        assert_eq!(ray_box(Vec3::ZERO, Vec3::X, Vec3::new(2.0, 2.0, -1.0), Vec3::new(4.0, 3.0, 1.0)), None);
        assert_eq!(ray_box(Vec3::new(5.0, 0.0, 0.0), Vec3::X, Vec3::new(2.0, -1.0, -1.0), Vec3::new(4.0, 1.0, 1.0)), None);
    }
}
