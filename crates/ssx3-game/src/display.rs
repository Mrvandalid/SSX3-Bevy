//! The display settings (`docs/settings.md`): the window's mode and size,
//! vsync, a frame-rate cap, the render scale, the game's own picture
//! rate and the motion between ticks ([`Motion`]). They sit outside the port's rule (AGENTS.md, *Display settings*):
//! they show the game's state more or less sharply and smoothly, never
//! change it. The logic ticks in `FixedUpdate` at the game's 60 Hz whatever
//! the cap; only how often a picture is drawn follows these.
//!
//! The defaults are the port's (a 1600 × 900 window, vsync, no cap, the
//! window's native resolution). They come from the settings file
//! (`crate::settings`), with the command line's flags over it
//! ([`Overrides`]). [`apply`] puts them on the window at run time, for the
//! settings overlay: the window's mode and size, vsync and the cap take
//! effect at once; the render scale ([`RenderScale`], drawn by
//! `crate::render::present`) follows the settings each frame.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, VideoModeSelection, WindowMode};

/// How the window sits on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowKind {
    #[default]
    Windowed,
    /// A window without borders the size of the monitor it's on.
    Borderless,
    /// Exclusive fullscreen at the monitor's current video mode.
    Fullscreen,
}

impl WindowKind {
    pub const ALL: [WindowKind; 3] = [WindowKind::Windowed, WindowKind::Borderless, WindowKind::Fullscreen];

    pub fn name(self) -> &'static str {
        match self {
            WindowKind::Windowed => "windowed",
            WindowKind::Borderless => "borderless",
            WindowKind::Fullscreen => "fullscreen",
        }
    }

    pub fn from_name(name: &str) -> Option<WindowKind> {
        WindowKind::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The window's mode on `monitor`: the one it is on at run time; at
    /// start-up, before there is a window to be on, the primary (winit
    /// finds no current monitor then, and Bevy panics on an exclusive
    /// fullscreen without one).
    fn mode(self, monitor: MonitorSelection) -> WindowMode {
        match self {
            WindowKind::Windowed => WindowMode::Windowed,
            WindowKind::Borderless => WindowMode::BorderlessFullscreen(monitor),
            WindowKind::Fullscreen => WindowMode::Fullscreen(monitor, VideoModeSelection::Current),
        }
    }

    /// The kind of a window's mode.
    fn of_mode(mode: WindowMode) -> WindowKind {
        match mode {
            WindowMode::Windowed => WindowKind::Windowed,
            WindowMode::BorderlessFullscreen(_) => WindowKind::Borderless,
            WindowMode::Fullscreen(..) => WindowKind::Fullscreen,
        }
    }
}

/// The resolution the game's picture (the 3D, its passes, the HUD, the
/// front end) is drawn at, then put on the display's place in the window
/// (`crate::render::present`): `Scale(1.0)` straight into the window; another scale
/// into an image that much larger or smaller, filtered linearly;
/// `Authentic` into the game's 512 × 512 frame, by nearest texel. It
/// applies at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RenderScale {
    /// A fraction of the window's resolution (1.0 = native).
    Scale(f32),
    /// The game's 512 × 512 frame, upscaled with nearest filtering.
    Authentic,
}

impl Default for RenderScale {
    fn default() -> Self {
        RenderScale::Scale(1.0)
    }
}

impl RenderScale {
    /// The scales a file or flag may ask for.
    pub const RANGE: std::ops::RangeInclusive<f32> = 0.25..=4.0;

    /// `authentic`, `native` (1.0) or a number in [`Self::RANGE`].
    pub fn parse(s: &str) -> Result<RenderScale, String> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("authentic") {
            return Ok(RenderScale::Authentic);
        }
        if s.eq_ignore_ascii_case("native") {
            return Ok(RenderScale::default());
        }
        let v: f32 = s.parse().map_err(|_| format!("{s:?}: expected a number, \"native\" or \"authentic\""))?;
        RenderScale::from_number(v)
    }

    pub fn from_number(v: f32) -> Result<RenderScale, String> {
        if Self::RANGE.contains(&v) {
            Ok(RenderScale::Scale(v))
        } else {
            Err(format!("{v}: the render scale is {}–{}", Self::RANGE.start(), Self::RANGE.end()))
        }
    }

    /// Whether the picture is drawn as today (the window's native resolution).
    pub fn is_native(self) -> bool {
        self == RenderScale::Scale(1.0)
    }
}

/// How a picture drawn between two logic ticks shows what moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// Each moving thing drawn between its last two ticks by the frame's
    /// place between them (the fixed clock's overstep): the riders and
    /// boards (`crate::ride`'s `place_visuals`, their anims run on), the
    /// cameras (`chase_camera`, `crate::views`) and the rest that moves by a
    /// tick's `Transform` (`crate::smooth`). The picture a tick behind.
    #[default]
    Smooth,
    /// The PS2's: each tick's state drawn as it stands, nothing blended.
    Tick,
}

impl Motion {
    pub const ALL: [Motion; 2] = [Motion::Smooth, Motion::Tick];

    pub fn name(self) -> &'static str {
        match self {
            Motion::Smooth => "smooth",
            Motion::Tick => "tick",
        }
    }

    pub fn from_name(name: &str) -> Option<Motion> {
        Motion::ALL.into_iter().find(|m| m.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// What a drawing system blends the last two ticks by, as the motion
/// setting asks ([`Motion`]): the fixed clock's overstep with `smooth`,
/// none (the last tick as it stands) with `tick`.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Blend<'w> {
    fixed: Res<'w, Time<Fixed>>,
    settings: Option<Res<'w, crate::settings::Settings>>,
}

impl Blend<'_> {
    /// Whether the frame blends between ticks.
    pub fn smooth(&self) -> bool {
        self.settings.as_ref().is_none_or(|s| s.effective().motion == Motion::Smooth)
    }

    /// The share of the way from the tick before the last to the last:
    /// the overstep's fraction, or 1.
    pub fn alpha(&self) -> f32 {
        if self.smooth() { self.fixed.overstep_fraction() } else { 1.0 }
    }

    /// The time since the last tick a drawing runs its anims on by: the
    /// overstep, or none.
    pub fn since_tick(&self) -> f32 {
        if self.smooth() { self.fixed.overstep().as_secs_f32() } else { 0.0 }
    }
}

/// The display settings in force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub window: WindowKind,
    /// The window's size in windowed mode (logical pixels).
    pub size: (u32, u32),
    pub vsync: bool,
    /// At most this many pictures a second; `None`, as many as vsync allows.
    pub fps_cap: Option<u32>,
    pub render_scale: RenderScale,
    /// The game's picture rate: one picture per 50 Hz frame (a 50 fps cap,
    /// over `fps_cap`). Off by default.
    pub authentic_rate: bool,
    /// What moves drawn between ticks, or each tick as it is.
    pub motion: Motion,
}

impl Default for Display {
    fn default() -> Self {
        Display { window: WindowKind::Windowed, size: (1600, 900), vsync: true, fps_cap: None, render_scale: RenderScale::default(), authentic_rate: false, motion: Motion::Smooth }
    }
}

/// The game's picture rate (PAL: a picture each 50 Hz field pair).
pub const AUTHENTIC_RATE: u32 = 50;
/// The window sizes and caps a file or flag may ask for.
pub const SIZE_RANGE: std::ops::RangeInclusive<u32> = 320..=16384;
pub const FPS_RANGE: std::ops::RangeInclusive<u32> = 10..=1000;

impl Display {
    /// The primary window to open with these settings.
    pub fn window(&self, title: String) -> Window {
        Window { title, resolution: self.size.into(), mode: self.window.mode(MonitorSelection::Primary), present_mode: self.present_mode(), ..default() }
    }

    pub fn present_mode(&self) -> PresentMode {
        // `Fifo` is Bevy's default, the port's drawing before these settings.
        if self.vsync { PresentMode::Fifo } else { PresentMode::AutoNoVsync }
    }

    /// The cap in force: the game's 50 a second with the authentic rate on.
    pub fn frame_cap(&self) -> Option<u32> {
        if self.authentic_rate { Some(AUTHENTIC_RATE) } else { self.fps_cap }
    }
}

/// `WxH` (`1600x900`).
pub fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let (w, h) = s.trim().split_once(['x', 'X']).ok_or_else(|| format!("{s:?}: expected WIDTHxHEIGHT"))?;
    let w: u32 = w.trim().parse().map_err(|e| format!("{s:?}: {e}"))?;
    let h: u32 = h.trim().parse().map_err(|e| format!("{s:?}: {e}"))?;
    check_size(w, h)
}

pub fn check_size(w: u32, h: u32) -> Result<(u32, u32), String> {
    if SIZE_RANGE.contains(&w) && SIZE_RANGE.contains(&h) {
        Ok((w, h))
    } else {
        Err(format!("{w}x{h}: each side is {}–{}", SIZE_RANGE.start(), SIZE_RANGE.end()))
    }
}

/// `none`, `0` (none) or a rate in [`FPS_RANGE`].
pub fn parse_cap(s: &str) -> Result<Option<u32>, String> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("off") {
        return Ok(None);
    }
    let v: u32 = s.parse().map_err(|_| format!("{s:?}: expected a rate or \"none\""))?;
    check_cap(v)
}

pub fn check_cap(v: u32) -> Result<Option<u32>, String> {
    match v {
        0 => Ok(None),
        v if FPS_RANGE.contains(&v) => Ok(Some(v)),
        v => Err(format!("{v}: the cap is 0 (none) or {}–{}", FPS_RANGE.start(), FPS_RANGE.end())),
    }
}

fn parse_switch(s: &str) -> Result<bool, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" | "1" => Ok(true),
        "off" | "false" | "no" | "0" => Ok(false),
        _ => Err(format!("{s:?}: expected on or off")),
    }
}

/// The command line's display flags: each one given replaces the file's
/// value for this run (and isn't written back by a save).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overrides {
    pub window: Option<WindowKind>,
    pub size: Option<(u32, u32)>,
    pub vsync: Option<bool>,
    pub fps_cap: Option<Option<u32>>,
    pub render_scale: Option<RenderScale>,
    pub authentic_rate: Option<bool>,
    pub motion: Option<Motion>,
}

impl Overrides {
    /// The flags this takes (each with a value).
    pub const FLAGS: [&'static str; 7] = ["--window", "--window-size", "--vsync", "--fps-cap", "--render-scale", "--authentic-rate", "--motion"];

    /// Takes display flag `flag` with `value`.
    pub fn flag(&mut self, flag: &str, value: &str) -> Result<(), String> {
        let err = |e: String| format!("{flag}: {e}");
        match flag {
            "--window" => self.window = Some(WindowKind::from_name(value).ok_or_else(|| err(format!("{value:?}: windowed, borderless or fullscreen")))?),
            "--window-size" => self.size = Some(parse_size(value).map_err(err)?),
            "--vsync" => self.vsync = Some(parse_switch(value).map_err(err)?),
            "--fps-cap" => self.fps_cap = Some(parse_cap(value).map_err(err)?),
            "--render-scale" => self.render_scale = Some(RenderScale::parse(value).map_err(err)?),
            "--authentic-rate" => self.authentic_rate = Some(parse_switch(value).map_err(err)?),
            "--motion" => self.motion = Some(Motion::from_name(value).ok_or_else(|| err(format!("{value:?}: smooth or tick")))?),
            _ => return Err(format!("{flag}: not a display flag")),
        }
        Ok(())
    }

    /// `d` with these flags over it.
    pub fn apply(&self, d: Display) -> Display {
        Display {
            window: self.window.unwrap_or(d.window),
            size: self.size.unwrap_or(d.size),
            vsync: self.vsync.unwrap_or(d.vsync),
            fps_cap: self.fps_cap.unwrap_or(d.fps_cap),
            render_scale: self.render_scale.unwrap_or(d.render_scale),
            authentic_rate: self.authentic_rate.unwrap_or(d.authentic_rate),
            motion: self.motion.unwrap_or(d.motion),
        }
    }
}

/// The frame-rate cap's clock: the main loop waits at the end of a frame
/// until the next picture is due.
#[derive(Resource, Debug, Default)]
pub struct FrameCap {
    period: Option<Duration>,
    next: Option<Instant>,
}

impl FrameCap {
    pub fn new(rate: Option<u32>) -> FrameCap {
        let mut cap = FrameCap::default();
        cap.set(rate);
        cap
    }

    pub fn set(&mut self, rate: Option<u32>) {
        let period = rate.filter(|&r| r > 0).map(|r| Duration::from_secs_f64(1.0 / r as f64));
        if period != self.period {
            self.period = period;
            self.next = None;
        }
    }
}

pub struct DisplayPlugin;

impl Plugin for DisplayPlugin {
    fn build(&self, app: &mut App) {
        let d = app.world().get_resource::<crate::settings::Settings>().map(|s| s.effective()).unwrap_or_default();
        app.insert_resource(FrameCap::new(d.frame_cap())).add_systems(Last, cap_frames)
            .add_systems(PostUpdate, follow_window_size.before(bevy::camera::CameraUpdateSystems));
    }
}

/// Every camera on a window takes the window's size on the same frame.
///
/// Bevy's `camera_system` recomputes a camera's target size only on a
/// `WindowResized` message (which comes from the window system, a frame or
/// more after a size set on [`Window::resolution`], as [`apply`] does) or
/// when that camera changes (its viewport, its projection). A camera whose
/// viewport follows the window (`crate::render::screen`, `crate::views`) would take
/// the new size at once and the others the old one, and the cameras on a
/// window share its frame textures (one depth texture, one colour texture,
/// each sized by whichever camera Bevy prepares first): a pass then pairs
/// textures of the two sizes and wgpu stops the app. So a camera whose
/// target size isn't its window's is marked for recomputing (its projection
/// touched, one of `camera_system`'s triggers).
fn follow_window_size(windows: Query<(Entity, &Window)>, primary: Query<Entity, With<PrimaryWindow>>, mut cameras: Query<(&Camera, &bevy::camera::RenderTarget, &mut Projection)>) {
    let primary = primary.iter().next();
    for (camera, target, mut projection) in &mut cameras {
        let Some(bevy::camera::NormalizedRenderTarget::Window(w)) = target.normalize(primary) else { continue };
        let Ok((_, window)) = windows.get(w.entity()) else { continue };
        if camera.physical_target_size().is_some_and(|size| size != window.physical_size()) {
            projection.set_changed();
        }
    }
}

/// Puts `d` on the window and the cap, at run time (the settings overlay,
/// `crate::ui::overlay`).
/// The window's mode and size, vsync and the cap change at once; the
/// render scale is read each frame (`crate::render::present`).
pub fn apply(d: &Display, window: &mut Window, cap: &mut FrameCap) {
    // A change of kind only: the start-up's primary monitor is left as it is.
    if WindowKind::of_mode(window.mode) != d.window {
        window.mode = d.window.mode(MonitorSelection::Current);
    }
    if d.window == WindowKind::Windowed {
        let (w, h) = d.size;
        if window.resolution.width() != w as f32 || window.resolution.height() != h as f32 {
            window.resolution.set(w as f32, h as f32);
        }
    }
    let present = d.present_mode();
    if window.present_mode != present {
        window.present_mode = present;
    }
    cap.set(d.frame_cap());
}

/// [`apply`] to the primary window, for a system that has the queries.
pub fn apply_primary(d: &Display, windows: &mut Query<&mut Window, With<PrimaryWindow>>, cap: &mut FrameCap) {
    if let Ok(mut w) = windows.single_mut() {
        apply(d, &mut w, cap);
    }
}

/// Waits out the rest of the frame when a cap is on: sleeps to a little
/// before the picture is due and spins the rest, as sleeps are coarse.
fn cap_frames(mut cap: ResMut<FrameCap>) {
    let Some(period) = cap.period else { return };
    let now = Instant::now();
    let due = cap.next.unwrap_or(now);
    if due > now {
        let left = due - now;
        let margin = Duration::from_micros(1500);
        if left > margin {
            std::thread::sleep(left - margin);
        }
        while Instant::now() < due {
            std::hint::spin_loop();
        }
    }
    let after = Instant::now();
    // A frame that ran long starts the count again rather than rushing.
    cap.next = Some(if after > due + period { after + period } else { due + period });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_todays() {
        let d = Display::default();
        assert_eq!(d.size, (1600, 900));
        assert_eq!(d.window, WindowKind::Windowed);
        assert_eq!(d.present_mode(), PresentMode::Fifo);
        assert_eq!(d.frame_cap(), None);
        assert!(d.render_scale.is_native());
        assert_eq!(d.motion, Motion::Smooth);
    }

    #[test]
    fn authentic_rate_caps_at_50() {
        let d = Display { fps_cap: Some(144), authentic_rate: true, ..Display::default() };
        assert_eq!(d.frame_cap(), Some(50));
    }

    #[test]
    fn flags() {
        let mut o = Overrides::default();
        o.flag("--window", "Borderless").unwrap();
        o.flag("--window-size", "1280x720").unwrap();
        o.flag("--vsync", "off").unwrap();
        o.flag("--fps-cap", "none").unwrap();
        o.flag("--render-scale", "authentic").unwrap();
        o.flag("--motion", "Tick").unwrap();
        let d = o.apply(Display { fps_cap: Some(30), ..Display::default() });
        assert_eq!(d.window, WindowKind::Borderless);
        assert_eq!(d.size, (1280, 720));
        assert!(!d.vsync);
        assert_eq!(d.fps_cap, None);
        assert_eq!(d.render_scale, RenderScale::Authentic);
        assert_eq!(d.motion, Motion::Tick);
        assert!(o.flag("--motion", "blur").is_err());
        assert!(o.flag("--window", "huge").is_err());
        assert!(o.flag("--window-size", "10x10").is_err());
        assert!(o.flag("--fps-cap", "5").is_err());
        assert!(o.flag("--render-scale", "9").is_err());
    }
}
