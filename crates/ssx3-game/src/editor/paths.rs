//! The editor's paths tool: the race location's race line (its pieces), AI
//! lines, start slots and checkpoints drawn; a click near a point or marker
//! picks it; the panel and the keys move it, add points and take them out.
//! The race reads the paths when it loads, so an edit is ridden after Save &
//! ride, or tried at once by the course check ([`super::check`]).

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::egui;
use bevy_egui::input::EguiWantsInput;
use ssx3_formats::world::aip;
use ssx3_mods::map_edit::{Line, MarkerKind};

use super::{Editor, Loaded, Tool};

/// A path: its block (location, resource id), its list, its index.
pub type PathKey = ((u8, u32), Line, u32);
/// A marker: its block, its list, its index.
pub type MarkerKey = ((u8, u32), MarkerKind, u32);

/// What the paths tool has selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSel {
    Point(PathKey, usize),
    Marker(MarkerKey),
}

/// How near the cursor a point must be to be picked (logical pixels).
const PICK_RADIUS: f32 = 14.0;

/// The race location's paths block on the disc: the location raced (or the
/// viewer's), resource id 0.
pub fn block(loaded: &Loaded, ride: Option<&crate::ride::Ride>) -> Option<(u8, u32)> {
    let location = ride.map(|r| r.location)?;
    loaded.paths.iter().any(|(l, r, _)| *l == location && *r == 0).then_some((location, 0))
}

fn disc(loaded: &Loaded, b: (u8, u32)) -> Option<&aip::Paths> {
    loaded.paths.iter().find(|(l, r, _)| (*l, *r) == b).map(|(_, _, p)| p)
}

impl Editor {
    /// A path's points as edited, else as on the disc.
    pub(super) fn points(&self, loaded: &Loaded, key: PathKey) -> Option<Vec<Vec3>> {
        if let Some(p) = self.state.paths.get(&key) {
            return Some(p.clone());
        }
        let paths = disc(loaded, key.0)?;
        let list = match key.1 {
            Line::Race => &paths.track,
            Line::Ai => &paths.ai,
        };
        Some(list.get(key.2 as usize)?.points.iter().map(|&p| Vec3::from(p)).collect())
    }

    /// A marker's place and direction as edited, else as on the disc.
    pub(super) fn marker(&self, loaded: &Loaded, key: MarkerKey) -> Option<(Vec3, Vec3)> {
        let m = marker_list(disc(loaded, key.0)?, key.1).get(key.2 as usize)?;
        let (at, dir) = self.state.markers.get(&key).copied().unwrap_or((Vec3::from(m.position), None));
        Some((at, dir.unwrap_or(Vec3::from(m.direction))))
    }

    /// The selected point or marker moved by `d` (cm) and a marker turned
    /// by `yaw` degrees.
    pub(super) fn nudge_path(&mut self, loaded: &Loaded, sel: PathSel, d: Vec3, yaw: f32) {
        match sel {
            PathSel::Point(key, k) => {
                let Some(mut points) = self.points(loaded, key) else { return };
                let Some(p) = points.get_mut(k) else { return };
                *p += d;
                self.push();
                self.state.paths.insert(key, points);
            }
            PathSel::Marker(key) => {
                let Some((at, dir)) = self.marker(loaded, key) else { return };
                self.push();
                let dir = Quat::from_rotation_z(yaw.to_radians()) * dir;
                self.state.markers.insert(key, (at + d, Some(dir)));
            }
        }
    }

    /// A point added after the selected one (half way to the next, or a
    /// step on past the last), selected.
    pub(super) fn insert_point(&mut self, loaded: &Loaded, key: PathKey, k: usize) {
        let Some(mut points) = self.points(loaded, key) else { return };
        let at = match (points.get(k), points.get(k + 1)) {
            (Some(&a), Some(&b)) => (a + b) * 0.5,
            (Some(&a), None) if k > 0 => a + (a - points[k - 1]).normalize_or(Vec3::X) * self.step * 100.0,
            _ => return,
        };
        points.insert(k + 1, at);
        self.push();
        self.state.paths.insert(key, points);
        self.path_sel = Some(PathSel::Point(key, k + 1));
    }

    /// The selected point taken out (a path keeps two).
    pub(super) fn delete_point(&mut self, loaded: &Loaded, key: PathKey, k: usize) {
        let Some(mut points) = self.points(loaded, key) else { return };
        if points.len() <= 2 || k >= points.len() {
            self.message = "a path keeps two points".into();
            return;
        }
        points.remove(k);
        self.push();
        self.state.paths.insert(key, points);
        self.path_sel = Some(PathSel::Point(key, k.min(points_len(self, loaded, key) - 1)));
    }

    /// The selection's path or marker back as on the disc.
    pub(super) fn reset_path(&mut self, sel: PathSel) {
        self.push();
        match sel {
            PathSel::Point(key, _) => {
                self.state.paths.remove(&key);
            }
            PathSel::Marker(key) => {
                self.state.markers.remove(&key);
            }
        }
    }
}

fn points_len(ed: &Editor, loaded: &Loaded, key: PathKey) -> usize {
    ed.points(loaded, key).map_or(1, |p| p.len().max(1))
}

fn marker_list(p: &aip::Paths, kind: MarkerKind) -> &[aip::Marker] {
    match kind {
        MarkerKind::Start => &p.starts,
        MarkerKind::Checkpoint => &p.checkpoints,
    }
}

/// Every path of the block the tool shows: the race line's pieces, and the
/// AI lines when asked for.
fn shown_paths(ed: &Editor, loaded: &Loaded, b: (u8, u32)) -> Vec<PathKey> {
    let Some(paths) = disc(loaded, b) else { return Vec::new() };
    let mut keys: Vec<PathKey> = (0..paths.track.len() as u32).map(|k| (b, Line::Race, k)).collect();
    if ed.show_ai {
        keys.extend((0..paths.ai.len() as u32).map(|k| (b, Line::Ai, k)));
    }
    keys
}

fn shown_markers(loaded: &Loaded, b: (u8, u32)) -> Vec<MarkerKey> {
    let Some(paths) = disc(loaded, b) else { return Vec::new() };
    let starts = (0..paths.starts.len() as u32).map(|k| (b, MarkerKind::Start, k));
    starts.chain((0..paths.checkpoints.len() as u32).map(|k| (b, MarkerKind::Checkpoint, k))).collect()
}

/// Game space (cm) to Bevy's.
fn bevy(p: Vec3) -> Vec3 {
    crate::world::axes().transform_point3(p)
}

/// The paths, points and markers drawn, the selection brighter.
pub fn draw(ed: &Editor, loaded: &Loaded, b: (u8, u32), gizmos: &mut Gizmos<super::EditorGizmos>) {
    for key in shown_paths(ed, loaded, b) {
        let Some(points) = ed.points(loaded, key) else { continue };
        let edited = ed.state.paths.contains_key(&key);
        let colour = match (key.1, edited) {
            (Line::Race, false) => Color::srgb(1.0, 0.85, 0.1),
            (Line::Race, true) => Color::srgb(1.0, 0.45, 0.0),
            (Line::Ai, false) => Color::srgba(0.2, 0.8, 1.0, 0.6),
            (Line::Ai, true) => Color::srgb(0.3, 0.4, 1.0),
        };
        gizmos.linestrip(points.iter().map(|&p| bevy(p)), colour);
        for (k, &p) in points.iter().enumerate() {
            let selected = ed.path_sel == Some(PathSel::Point(key, k));
            let r = if selected { 0.5 } else { 0.18 };
            gizmos.sphere(Isometry3d::from_translation(bevy(p)), r, if selected { Color::WHITE } else { colour });
        }
    }
    for key in shown_markers(loaded, b) {
        let Some((at, dir)) = ed.marker(loaded, key) else { continue };
        let colour = match key.1 {
            MarkerKind::Start => Color::srgb(0.2, 1.0, 0.3),
            MarkerKind::Checkpoint => Color::srgb(1.0, 0.3, 0.9),
        };
        let selected = ed.path_sel == Some(PathSel::Marker(key));
        let (a, tip) = (bevy(at), bevy(at + dir * 300.0));
        gizmos.arrow(a, tip, if selected { Color::WHITE } else { colour });
        gizmos.sphere(Isometry3d::from_translation(a), if selected { 0.6 } else { 0.3 }, colour);
    }
}

/// A point of the world (Bevy space) on the window (physical pixels), or
/// `None` behind the camera: the cursor's mapping ([`super::cursor_ray`])
/// the other way.
fn on_window(p: Vec3, frame: &crate::render::present::Frame, (camera, gt): (&Camera, &GlobalTransform)) -> Option<Vec2> {
    let ndc = camera.world_to_ndc(gt, p)?;
    if !(0.0..=1.0).contains(&ndc.z) {
        return None;
    }
    let v = Vec2::new((ndc.x + 1.0) * 0.5, (1.0 - ndc.y) * 0.5);
    let px = frame.at.as_vec2() + v * frame.rect.as_vec2();
    Some(frame.shown_at.as_vec2() + px / frame.size.as_vec2().max(Vec2::ONE) * frame.shown.as_vec2())
}

/// A left click with the paths tool picks the nearest point or marker to
/// the cursor on the screen, within [`PICK_RADIUS`]; else lets go.
#[allow(clippy::too_many_arguments)]
pub fn pick(
    buttons: Res<ButtonInput<MouseButton>>,
    mut ed: ResMut<Editor>,
    wants: Res<EguiWantsInput>,
    loaded: Option<Res<Loaded>>,
    ride: Option<Res<crate::ride::Ride>>,
    frame: Res<crate::render::present::Frame>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cams: Query<(&Camera, &GlobalTransform), crate::views::MainView>,
) {
    if !ed.open || ed.tool != Tool::Paths || wants.wants_any_pointer_input() || !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    let (Some(loaded), Ok(window), Some(cam)) = (loaded, windows.single(), cams.iter().next()) else { return };
    let (Some(at), Some(b)) = (window.physical_cursor_position(), block(&loaded, ride.as_deref())) else { return };
    let radius = PICK_RADIUS * window.scale_factor();
    let mut best: Option<(f32, PathSel)> = None;
    let mut consider = |p: Vec3, s: PathSel| {
        if let Some(q) = on_window(bevy(p), &frame, cam) {
            let d = q.distance(at);
            if d < radius && best.is_none_or(|(e, _)| d < e) {
                best = Some((d, s));
            }
        }
    };
    for key in shown_markers(&loaded, b) {
        if let Some((p, _)) = ed.marker(&loaded, key) {
            consider(p, PathSel::Marker(key));
        }
    }
    for key in shown_paths(&ed, &loaded, b) {
        for (k, p) in ed.points(&loaded, key).unwrap_or_default().into_iter().enumerate() {
            consider(p, PathSel::Point(key, k));
        }
    }
    ed.path_sel = best.map(|(_, s)| s);
}

fn line_name(l: Line) -> &'static str {
    match l {
        Line::Race => "race piece",
        Line::Ai => "AI line",
    }
}

/// The paths tool's part of the panel.
pub fn panel(ui: &mut egui::Ui, ed: &mut Editor, loaded: &Loaded, b: Option<(u8, u32)>, ground: &dyn Fn(Vec3) -> Option<f32>) {
    let Some(b) = b else {
        ui.label("Paths are edited in a race (--ride).");
        return;
    };
    ui.checkbox(&mut ed.show_ai, "Show the AI lines");
    ui.label(format!("location {}: {} paths and {} markers edited", b.0, ed.state.paths.len(), ed.state.markers.len()));
    let Some(sel) = ed.path_sel else {
        ui.label("Click a point or a marker to select it.");
        return;
    };
    ui.separator();
    let (at, title) = match sel {
        PathSel::Point(key, k) => (ed.points(loaded, key).and_then(|p| p.get(k).copied()), format!("{} {}, point {k}", line_name(key.1), key.2)),
        PathSel::Marker(key) => (ed.marker(loaded, key).map(|m| m.0), format!("{} {}", if key.1 == MarkerKind::Start { "start slot" } else { "checkpoint" }, key.2)),
    };
    ui.strong(title);
    let Some(at) = at else { return };
    let mut m = at / 100.0;
    let before = m;
    let mut started = false;
    egui::Grid::new("point").num_columns(2).show(ui, |ui| {
        for (name, v) in [("X", &mut m.x), ("Y", &mut m.y), ("Z (up)", &mut m.z)] {
            ui.label(name);
            let r = ui.add(egui::DragValue::new(v).speed(0.05).fixed_decimals(2).suffix(" m"));
            started |= r.drag_started() || (r.changed() && !r.dragged());
            ui.end_row();
        }
    });
    if m != before {
        if !started {
            // Within a drag: the change folded into the step pushed at its start.
            ed.undo_hold = true;
        }
        ed.nudge_path(loaded, sel, (m - before) * 100.0, 0.0);
        ed.undo_hold = false;
    }
    ui.horizontal(|ui| {
        if let PathSel::Point(key, k) = sel {
            if ui.button("Insert after").on_hover_text("Ctrl+D").clicked() {
                ed.insert_point(loaded, key, k);
            }
            if ui.button("Delete").on_hover_text("Delete").clicked() {
                ed.delete_point(loaded, key, k);
            }
        }
        if ui.button("To the ground").on_hover_text("Down (or up) onto the first solid surface below the point").clicked()
            && let Some(z) = ground(at)
        {
            ed.nudge_path(loaded, sel, Vec3::new(0.0, 0.0, z - at.z), 0.0);
        }
        if ui.button("Look at").clicked() {
            ed.focus = true;
        }
        if ui.button("Reset").on_hover_text("This path or marker back as on the disc").clicked() {
            ed.reset_path(sel);
        }
    });
    ui.weak("Arrows move, Page Up/Down raise and lower (Shift ×10); [ ] turn a marker.");
}
