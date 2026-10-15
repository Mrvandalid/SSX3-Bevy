//! The port's debug drawings and readouts (`docs/settings.md`, *The Debug
//! tab*): tool aids the game never shows, each off unless the settings
//! file's `[debug]`, the overlay's Debug tab, `--debug` or its key turns it
//! on. With no file, a run draws none of them, so a `--screenshot` render is
//! the game's picture.
//!
//! The switches themselves ([`DebugView`], one bool per [`Item`]) are read
//! where each thing is drawn: the race line, the AI lines and the splines
//! (`crate::world`), the bones (`crate::rider`), the viewer's ride readouts
//! (`crate::ride`). This module draws the frame-time readout and graph, on
//! the settings overlay's camera (`crate::ui::overlay`: the window's resolution,
//! over everything, whatever the render scale), and reads the keys B and H.

use std::collections::VecDeque;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::settings::Settings;

/// One debug switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    RaceLine,
    AiLines,
    Splines,
    Bones,
    Readouts,
    Fps,
    FrameGraph,
}

impl Item {
    pub const ALL: [Item; 7] = [Item::RaceLine, Item::AiLines, Item::Splines, Item::Bones, Item::Readouts, Item::Fps, Item::FrameGraph];

    /// Its key in `[debug]` and its name for `--debug`.
    pub fn key(self) -> &'static str {
        match self {
            Item::RaceLine => "race_line",
            Item::AiLines => "ai_lines",
            Item::Splines => "splines",
            Item::Bones => "bones",
            Item::Readouts => "readouts",
            Item::Fps => "fps",
            Item::FrameGraph => "frame_graph",
        }
    }

    pub fn from_key(s: &str) -> Option<Item> {
        let s = s.trim().replace('-', "_");
        Item::ALL.into_iter().find(|i| i.key().eq_ignore_ascii_case(&s))
    }

    pub fn label(self) -> &'static str {
        match self {
            Item::RaceLine => "Race line",
            Item::AiLines => "AI lines",
            Item::Splines => "Splines",
            Item::Bones => "Bones",
            Item::Readouts => "Ride readouts",
            Item::Fps => "FPS readout",
            Item::FrameGraph => "Frame-time graph",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Item::RaceLine => "The course's race line, in red (the world's paths, block 0).",
            Item::AiLines => "The AI's lines, in yellow.",
            Item::Splines => "The world's splines: the scripts' and the fireworks' paths, coloured by location.",
            Item::Bones => "Every rider's skeleton and board, over everything (key B).",
            Item::Readouts => "The viewer's line at the top left: place, time, speed, score, [autopilot] (key H).",
            Item::Fps => "Frames a second, the frame time and the worst frame of the last second, bottom left.",
            Item::FrameGraph => "The last 240 frames' times as bars, with lines at 16.7 and 33.3 ms.",
        }
    }
}

/// The debug switches, all off by default: the game shows none of these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DebugView {
    pub race_line: bool,
    pub ai_lines: bool,
    pub splines: bool,
    pub bones: bool,
    pub readouts: bool,
    pub fps: bool,
    pub frame_graph: bool,
}

impl DebugView {
    pub fn get(&self, i: Item) -> bool {
        *self.slot(i)
    }

    pub fn set(&mut self, i: Item, on: bool) {
        *self.slot_mut(i) = on;
    }

    fn slot(&self, i: Item) -> &bool {
        match i {
            Item::RaceLine => &self.race_line,
            Item::AiLines => &self.ai_lines,
            Item::Splines => &self.splines,
            Item::Bones => &self.bones,
            Item::Readouts => &self.readouts,
            Item::Fps => &self.fps,
            Item::FrameGraph => &self.frame_graph,
        }
    }

    fn slot_mut(&mut self, i: Item) -> &mut bool {
        match i {
            Item::RaceLine => &mut self.race_line,
            Item::AiLines => &mut self.ai_lines,
            Item::Splines => &mut self.splines,
            Item::Bones => &mut self.bones,
            Item::Readouts => &mut self.readouts,
            Item::Fps => &mut self.fps,
            Item::FrameGraph => &mut self.frame_graph,
        }
    }

    /// Those on in either.
    pub fn or(self, other: DebugView) -> DebugView {
        let mut v = self;
        for i in Item::ALL {
            v.set(i, self.get(i) || other.get(i));
        }
        v
    }

    pub fn any(&self) -> bool {
        Item::ALL.iter().any(|&i| self.get(i))
    }

    /// `--debug`'s list: names (`race-line`, `splines`, …) or `all`.
    pub fn parse(list: &str) -> Result<DebugView, String> {
        let mut v = DebugView::default();
        for n in list.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            if n.eq_ignore_ascii_case("all") {
                Item::ALL.into_iter().for_each(|i| v.set(i, true));
                continue;
            }
            let i = Item::from_key(n).ok_or_else(|| format!("no debug drawing {n:?} ({} or all)", Item::ALL.map(|i| i.key().replace('_', "-")).join(", ")))?;
            v.set(i, true);
        }
        Ok(v)
    }

    /// Whether the overlay's camera is needed for the readout or the graph.
    pub fn wants_camera(&self) -> bool {
        self.fps || self.frame_graph
    }
}

pub struct DebugPlugin;

impl Plugin for DebugPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FrameTimes>().add_systems(Update, (keys, record, draw).chain());
    }
}

/// B and H: the Debug tab's Bones and Ride readouts rows, as a press of
/// them (saved as the overlay saves). The overlay, open, has the keys.
fn keys(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<Settings>, overlay: Res<crate::ui::overlay::Overlay>) {
    for (key, item) in [(KeyCode::KeyB, Item::Bones), (KeyCode::KeyH, Item::Readouts)] {
        if keys.just_pressed(key) {
            let run = crate::ui::overlay::model::Run { trace: overlay.trace };
            if crate::ui::overlay::model::change(crate::ui::overlay::model::Row::Debug(item), &mut settings, run, 0) {
                let saved = settings.save().map_err(|e| warn!("settings: couldn't save: {e}")).unwrap_or(false);
                info!("debug: {} {}{}", item.label(), if settings.debug_view().get(item) { "on" } else { "off" }, if saved { " (saved)" } else { "" });
            }
        }
    }
}

/// The frames shown in the graph.
pub const GRAPH_FRAMES: usize = 240;
/// The graph's top, in milliseconds.
const GRAPH_MS: f32 = 50.0;
const GRAPH_H: usize = 80;

/// The last frames' times (real time, so the inspection freeze and slow
/// motion don't show as slow frames), seconds, newest last.
#[derive(Resource, Default)]
pub struct FrameTimes(VecDeque<f32>);

impl FrameTimes {
    pub fn push(&mut self, dt: f32) {
        if self.0.len() == GRAPH_FRAMES * 4 {
            self.0.pop_front();
        }
        self.0.push_back(dt);
    }

    /// Frames a second, the mean frame time and the longest (ms), over the
    /// last second's frames.
    pub fn summary(&self) -> Option<(f32, f32, f32)> {
        let (mut sum, mut max, mut n) = (0.0, 0.0_f32, 0);
        for &dt in self.0.iter().rev() {
            if sum >= 1.0 {
                break;
            }
            sum += dt;
            max = max.max(dt);
            n += 1;
        }
        (n > 0 && sum > 0.0).then(|| (n as f32 / sum, sum / n as f32 * 1000.0, max * 1000.0))
    }

    /// The last [`GRAPH_FRAMES`] times, oldest first.
    pub fn last(&self) -> impl Iterator<Item = f32> + '_ {
        self.0.iter().skip(self.0.len().saturating_sub(GRAPH_FRAMES)).copied()
    }
}

fn record(time: Res<Time<Real>>, mut times: ResMut<FrameTimes>) {
    let dt = time.delta_secs();
    if dt > 0.0 {
        times.push(dt);
    }
}

#[derive(Component)]
struct Readout;
#[derive(Component)]
struct ReadoutText;
#[derive(Component)]
struct Graph(Handle<Image>);

/// Spawns the readout and the graph the first time one is on (on the
/// overlay's camera), then shows, hides and fills them.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw(
    mut commands: Commands,
    settings: Res<Settings>,
    times: Res<FrameTimes>,
    mut images: ResMut<Assets<Image>>,
    cams: Query<Entity, With<crate::ui::overlay::OverlayCamera>>,
    mut roots: Query<&mut Node, With<Readout>>,
    mut texts: Query<(&mut Text, &mut Node), (With<ReadoutText>, Without<Readout>)>,
    mut graphs: Query<(&Graph, &mut Node), (Without<Readout>, Without<ReadoutText>)>,
    mut since: Local<f32>,
    time: Res<Time<Real>>,
) {
    let view = settings.debug_view();
    if roots.is_empty() {
        if !view.wants_camera() {
            return;
        }
        let Ok(cam) = cams.single() else { return };
        spawn(&mut commands, &mut images, cam);
        return;
    }
    let shown = |on: bool| if on { Display::Flex } else { Display::None };
    for mut n in &mut roots {
        let d = shown(view.wants_camera());
        if n.display != d {
            n.display = d;
        }
    }
    if !view.wants_camera() {
        return;
    }
    // The text four times a second, to be read.
    *since += time.delta_secs();
    for (mut t, mut n) in &mut texts {
        let d = shown(view.fps);
        if n.display != d {
            n.display = d;
            *since = 1.0;
        }
        if view.fps && *since >= 0.25 {
            *since = 0.0;
            t.0 = match times.summary() {
                Some((fps, ms, max)) => format!("{fps:.0} fps  {ms:.1} ms  max {max:.1} ms"),
                None => String::new(),
            };
        }
    }
    for (g, mut n) in &mut graphs {
        let d = shown(view.frame_graph);
        if n.display != d {
            n.display = d;
        }
        if view.frame_graph
            && let Some(mut img) = images.get_mut(&g.0)
            && let Some(data) = img.data.as_mut()
        {
            paint(data, times.last());
        }
    }
}

fn spawn(commands: &mut Commands, images: &mut Assets<Image>, cam: Entity) {
    let mut image = Image::new_fill(
        Extent3d { width: GRAPH_FRAMES as u32, height: GRAPH_H as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    let handle = images.add(image);
    commands
        .spawn((
            Readout,
            Node { position_type: PositionType::Absolute, left: px(10.0), bottom: px(10.0), flex_direction: FlexDirection::Column, row_gap: px(4.0), display: Display::None, ..default() },
            UiTargetCamera(cam),
            // Under the overlay's panel (`i32::MAX - 1`).
            GlobalZIndex(i32::MAX - 2),
            Pickable::IGNORE,
        ))
        .with_children(|c| {
            c.spawn((
                ReadoutText,
                Node { padding: UiRect::axes(px(6.0), px(2.0)), align_self: AlignSelf::FlexStart, ..default() },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
                Text::new(""),
                TextFont { font_size: bevy::text::FontSize::Px(15.0), ..default() },
                TextColor(Color::srgb(0.85, 1.0, 0.85)),
                Pickable::IGNORE,
            ));
            c.spawn((Graph(handle.clone()), Node { width: px(GRAPH_FRAMES as f32 * 1.5), height: px(GRAPH_H as f32 * 1.5), ..default() }, ImageNode::new(handle), Pickable::IGNORE));
        });
}

/// The graph's pixels (RGBA, top row first): a dim background, a bar a
/// frame (green to 16.7 ms, yellow to 33.3, red past it, clipped at
/// [`GRAPH_MS`]), the newest at the right, and lines at 16.7 and 33.3 ms.
fn paint(data: &mut [u8], times: impl Iterator<Item = f32>) {
    let (w, h) = (GRAPH_FRAMES, GRAPH_H);
    for px in data.chunks_exact_mut(4) {
        px.copy_from_slice(&[0, 0, 0, 140]);
    }
    let row = |ms: f32| h - 1 - ((ms / GRAPH_MS * (h - 1) as f32).round() as usize).min(h - 1);
    let times: Vec<f32> = times.collect();
    let x0 = w - times.len().min(w);
    for (k, dt) in times.iter().enumerate() {
        let ms = dt * 1000.0;
        let colour = if ms <= 1000.0 / 59.5 {
            [90, 220, 110, 230]
        } else if ms <= 1000.0 / 29.75 {
            [240, 200, 60, 230]
        } else {
            [240, 70, 60, 230]
        };
        for y in row(ms)..h {
            let i = (y * w + x0 + k) * 4;
            data[i..i + 4].copy_from_slice(&colour);
        }
    }
    for ms in [1000.0 / 60.0, 1000.0 / 30.0] {
        let y = row(ms);
        for x in 0..w {
            let i = (y * w + x) * 4;
            data[i..i + 4].copy_from_slice(&[255, 255, 255, 170]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_keys() {
        let v = DebugView::parse("race-line, splines").unwrap();
        assert!(v.race_line && v.splines && !v.bones);
        assert!(DebugView::parse("all").unwrap().frame_graph);
        assert!(DebugView::parse("warp").is_err());
        for i in Item::ALL {
            assert_eq!(Item::from_key(i.key()), Some(i));
        }
        assert!(!DebugView::default().any());
    }

    #[test]
    fn the_last_second() {
        let mut t = FrameTimes::default();
        for k in 0..200 {
            t.push(if k == 150 { 0.05 } else { 0.01 });
        }
        let (fps, ms, max) = t.summary().unwrap();
        assert!((fps - 100.0 / 1.04).abs() < 2.0, "{fps}");
        assert!(ms > 10.0 && ms < 11.0, "{ms}");
        assert!((max - 50.0).abs() < 1e-3);
        assert_eq!(t.last().count(), GRAPH_FRAMES.min(200));
        let mut data = vec![0u8; GRAPH_FRAMES * GRAPH_H * 4];
        paint(&mut data, t.last());
    }
}
