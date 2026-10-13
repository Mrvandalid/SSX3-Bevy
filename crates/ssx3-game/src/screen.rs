//! The game's picture in the window: what each screen mode looks like on
//! the display it is for (`docs/code/ui.md`, *Widescreen*).
//!
//! The game draws a 4:3 picture into its 512 × 512 frame. Its widescreen
//! option (the options word's bits 20–21, `game_screen_apply` `0x228C50`)
//! sets the renderer's screen window (`0x377490`,
//! [`ssx3_ride::nis::ScreenWindow`]) for a display:
//! - **mode 0** (4:3), a 4:3 set showing the whole frame;
//! - **mode 1** (16:9), a 16:9 set zooming the band from 0.125 to 0.875 of
//!   the frame's height (the picture and the HUD's 640 × 480 squeezed into
//!   it, the 3D projection's x and y × 0.75) to fill the screen;
//! - **mode 2** (anamorphic), a 16:9 set stretching the whole frame across
//!   (the 3D projection's x × 0.75, the HUD as in 4:3).
//!
//! Here that display ([`Display`]) is fitted in the window, the rest of the
//! window black ([`ScreenPlugin`]'s mask): the 3D views and the 2D screens
//! (the HUD, the front end, the loading screens) draw onto it, the 640 × 480
//! space spanning it, and the 3D projection takes the window's scales as
//! the display shows them ([`Display::scales`]).
//!
//! The mode follows the options word as it is now (`crate::save::Career`;
//! the front end's and the pause menu's Options → Game change it at once,
//! as `0x228C50` does), its first value the console's (`0x14F4F8`: the
//! console's 4:3 setting, mode 0, `ssx3_hud::draw::OPTIONS_START`).

use bevy::camera::{ScalingMode, Viewport};
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use ssx3_ride::nis::ScreenWindow;

/// What the display a screen mode is for shows of the frame: its shape
/// (width over height), and the part of the frame's height it shows (the
/// top and the height, shares of the frame's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub mode: u32,
    pub aspect: f32,
    pub top: f32,
    pub height: f32,
}

impl Display {
    /// The display for the options word `options` (its screen mode).
    pub fn of_options(options: u32) -> Display {
        Display::of_mode(ScreenWindow::mode_of_options(options))
    }

    /// Mode 0: a 4:3 set, the whole frame; mode 1: a 16:9 set zooming the
    /// band (mode 1's window, `0x377490`); mode 2: a 16:9 set stretching
    /// the whole frame.
    pub fn of_mode(mode: u32) -> Display {
        match mode {
            1 => {
                let band = ScreenWindow::of_mode(1);
                Display { mode, aspect: 16.0 / 9.0, top: band.top, height: band.height }
            }
            2 => Display { mode, aspect: 16.0 / 9.0, top: 0.0, height: 1.0 },
            _ => Display { mode, aspect: 4.0 / 3.0, top: 0.0, height: 1.0 },
        }
    }

    /// The display fitted in a window `size` (physical pixels), centred:
    /// its corner and size.
    pub fn rect(&self, size: UVec2) -> (UVec2, UVec2) {
        let (w, h) = (size.x.max(1) as f32, size.y.max(1) as f32);
        let (dw, dh) = if w > h * self.aspect { (h * self.aspect, h) } else { (w, w / self.aspect) };
        let (dw, dh) = ((dw.round() as u32).clamp(1, size.x.max(1)), (dh.round() as u32).clamp(1, size.y.max(1)));
        (UVec2::new((size.x.max(1) - dw) / 2, (size.y.max(1) - dh) / 2), UVec2::new(dw, dh))
    }

    /// A screen window's picture on the display: its top and height as
    /// shares of the display's height (mode 1's band is the whole display).
    pub fn window(&self, window: &ScreenWindow) -> (f32, f32) {
        ((window.top - self.top) / self.height, window.height / self.height)
    }

    /// The projection's x and y scales for a 3D view over the display
    /// (`crate::projection::Clipped`, its field of view the 4:3 frame's,
    /// its aspect the view's on the display), so that it draws what the
    /// game's projection (`render_set_projection`, `0x376798`: x and y ×
    /// the window's scales) puts on the frame, as the display shows it:
    /// x by the display's stretch of the frame's width (4/3 on a 16:9
    /// set) and y by its zoom of the frame's height (mode 1's 4/3).
    ///
    /// The stretch is the mode's own display's, whatever shape this one
    /// has: the `fill-window` mod's display (the window's shape) keeps the
    /// mode's scales on a wider or narrower view, so it shows more or less
    /// at the sides at the mode's vertical angle (Hor+).
    pub fn scales(&self, window: &ScreenWindow) -> [f32; 2] {
        [window.scale[0] * (Display::of_mode(self.mode).aspect * 0.75), window.scale[1] / self.height]
    }

    /// The `fill-window` mod's display (`docs/mods.md`): this one at the
    /// window's shape (`size`, physical pixels), filling it.
    pub fn filling(self, size: UVec2) -> Display {
        Display { aspect: size.x.max(1) as f32 / size.y.max(1) as f32, ..self }
    }
}

/// This frame's display and the renderer's screen window: the display the
/// options word's mode is for, and the window of the screen mode (the
/// options', or 0 while a cinematic's movie plays: `nis_video_play`) as far
/// into the letterbox as it is.
#[derive(Resource, Debug, Clone, Copy)]
pub struct Screen {
    pub display: Display,
    pub window: ScreenWindow,
}

impl Default for Screen {
    fn default() -> Screen {
        let display = Display::of_options(ssx3_hud::draw::OPTIONS_START);
        Screen { display, window: ScreenWindow::of_mode(display.mode) }
    }
}

impl Screen {
    /// The 3D projection's scales ([`Display::scales`]).
    pub fn scales(&self) -> [f32; 2] {
        self.display.scales(&self.window)
    }
}

/// The renderer's screen window now: the screen mode's (the options word's,
/// or 0 while a cinematic's movie plays, `nis_video_play`) as far into the
/// letterbox as it is.
pub fn window_now(options: u32, ride: Option<&crate::ride::Ride>, movie: Option<&crate::nis::NisMovie>) -> ScreenWindow {
    let mode = if movie.is_some_and(|m| m.playing()) { 0 } else { ScreenWindow::mode_of_options(options) };
    ride.map_or(ScreenWindow::of_mode(mode), |r| r.cine.nis.letterbox.window(mode))
}

/// Each frame after the race's ticks: the display from the options word as
/// it is now (the options' screens change it at once, as `0x228C50` sets
/// the mode), the window from the screen mode and the letterbox.
///
/// The `fill-window` mod's seam (`docs/mods.md`): the display at the
/// window's shape ([`Display::filling`]), so the views, the HUD's space and
/// the front end's fill the window with no bars.
#[allow(clippy::too_many_arguments)]
fn update_screen(
    career: Option<Res<crate::save::Career>>,
    ride: Option<Res<crate::ride::Ride>>,
    movie: Option<Res<crate::nis::NisMovie>>,
    args: Res<crate::Args>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut screen: ResMut<Screen>,
) {
    let options = career.map_or(ssx3_hud::draw::OPTIONS_START, |c| c.options);
    let mut display = Display::of_options(options);
    if crate::mods::on(&args, crate::mods::Mod::FillWindow)
        && let Ok(w) = windows.single()
    {
        display = display.filling(w.physical_size());
    }
    let now = Screen { display, window: window_now(options, ride.as_deref(), movie.as_deref()) };
    if (screen.display, screen.window) != (now.display, now.window) {
        *screen = now;
    }
}

/// A viewport, set only when it changes.
pub fn set_viewport(camera: &mut Camera, want: Option<Viewport>) {
    let rect = |v: Option<&Viewport>| v.map(|v| (v.physical_position, v.physical_size));
    if rect(camera.viewport.as_ref()) != rect(want.as_ref()) {
        camera.viewport = want;
    }
}

/// A 2D camera's 640 × 480 space over the display fitted in the window
/// (`render_set_ortho`, `0x376F98`, maps it onto the viewport, which the
/// screen window clips: in mode 1 the band the display zooms, so the space
/// spans the display): the front end, the loading screens. The display's
/// place is the game's picture's ([`crate::present::Frame`]: in the window,
/// or all of the render scale's picture).
pub fn fit_2d(frame: &crate::present::Frame, camera: &mut Camera, projection: &mut Projection) {
    set_viewport(camera, Some(frame.viewport()));
    set_fixed(projection, 640.0, 480.0);
}

/// The HUD's camera: the frame as 640 × 480 (`ssx3_hud` puts what it draws
/// through the screen window itself, `ssx3_hud::draw::window_quad`), the
/// part of it the display shows over the display (mode 1's band, 360
/// high).
pub fn fit_frame(frame: &crate::present::Frame, display: &Display, camera: &mut Camera, projection: &mut Projection) {
    set_viewport(camera, Some(frame.viewport()));
    set_fixed(projection, 640.0, 480.0 * display.height);
}

/// An orthographic projection's space `width` × `height` over its view,
/// set only when it changes.
pub(crate) fn set_fixed(projection: &mut Projection, width: f32, height: f32) {
    if let Projection::Orthographic(o) = projection
        && !matches!(o.scaling_mode, ScalingMode::Fixed { width: w, height: h } if w == width && h == height)
    {
        o.scaling_mode = ScalingMode::Fixed { width, height };
    }
}

/// The mask's render layer: drawn by its camera alone.
const MASK_LAYER: usize = 29;

/// The mask's camera, and its four pieces (left, right, top, bottom).
#[derive(Component)]
struct MaskCamera;
#[derive(Component)]
struct MaskPiece(usize);

pub struct ScreenPlugin;

impl Plugin for ScreenPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Screen>()
            .add_systems(Startup, spawn_mask)
            .add_systems(RunFixedMainLoop, update_screen.in_set(bevy::app::RunFixedMainLoopSystems::AfterFixedMainLoop).before(crate::present::update_frame))
            .add_systems(PostUpdate, place_mask.before(bevy::transform::TransformSystems::Propagate));
    }
}

/// The window outside the display, black over everything: a camera over
/// the whole window drawn after every other, with four black pieces.
fn spawn_mask(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        MaskCamera,
        // Drawn into a picture of its own, cleared each frame, and blended
        // over the window (as the settings overlay's camera is). Not
        // cleared, and sharing the main texture of whichever camera has
        // its format (the presenting camera's, `crate::present`, and the
        // 3D views'), it blended that camera's last picture over the
        // front end and the loading screens (which composite in another
        // space, so draw into another texture) once the render scale went
        // back to 1.0: the picture froze while the game went on.
        bevy::camera::Hdr,
        Camera {
            order: 1000,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            // The UI (the mods label) leaves the picture premultiplied.
            output_mode: bevy::camera::CameraOutputMode::Write { blend_state: Some(bevy::render::render_resource::BlendState::PREMULTIPLIED_ALPHA_BLENDING), clear_color: ClearColorConfig::None },
            is_active: false,
            ..default()
        },
        // The UI's camera, as the last camera made it before the settings
        // overlay's (`crate::overlay`, after it) came.
        IsDefaultUiCamera,
        Projection::Orthographic(OrthographicProjection { scaling_mode: ScalingMode::Fixed { width: 1.0, height: 1.0 }, ..OrthographicProjection::default_2d() }),
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        RenderLayers::layer(MASK_LAYER),
    ));
    for k in 0..4 {
        commands.spawn((Sprite { color: Color::BLACK, custom_size: Some(Vec2::ZERO), ..default() }, Transform::default(), MaskPiece(k), RenderLayers::layer(MASK_LAYER)));
    }
}

/// Whether the game's picture is shown on its display (the front end, the
/// loading screens, a race; not the viewers, which fill the window).
pub fn shows_display(state: Option<&State<crate::mode::AppState>>, ride: bool) -> bool {
    use crate::mode::AppState;
    match state.map(|s| *s.get()) {
        Some(AppState::FrontEnd | AppState::Loading) => true,
        Some(AppState::Race) => ride,
        _ => false,
    }
}

/// The mask on while the game's picture is shown (the front end, the
/// loading screens, a race; not the viewers), its pieces around the
/// display in the window's pixels.
#[allow(clippy::type_complexity)]
fn place_mask(
    state: Option<Res<State<crate::mode::AppState>>>,
    ride: Option<Res<crate::ride::Ride>>,
    screen: Res<Screen>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut cameras: Query<(&mut Camera, &mut Projection), With<MaskCamera>>,
    mut pieces: Query<(&MaskPiece, &mut Sprite, &mut Transform)>,
) {
    let on = shows_display(state.as_deref(), ride.is_some());
    let Ok(window) = windows.single() else { return };
    let size = window.physical_size().max(UVec2::ONE);
    for (mut c, mut p) in &mut cameras {
        if c.is_active != on {
            c.is_active = on;
        }
        set_fixed(&mut p, size.x as f32, size.y as f32);
    }
    if !on {
        return;
    }
    let (at, d) = screen.display.rect(size);
    let (w, h) = (size.x as f32, size.y as f32);
    let (x0, y0, x1, y1) = (at.x as f32, at.y as f32, (at.x + d.x) as f32, (at.y + d.y) as f32);
    // Each piece's corners in pixels from the window's top left.
    let rects = [(0.0, 0.0, x0, h), (x1, 0.0, w, h), (x0, 0.0, x1, y0), (x0, y1, x1, h)];
    for (piece, mut sprite, mut t) in &mut pieces {
        let (a, b, c, e) = rects[piece.0];
        let size = Vec2::new((c - a).max(0.0), (e - b).max(0.0));
        let centre = Vec3::new((a + c) * 0.5 - w * 0.5, h * 0.5 - (b + e) * 0.5, 0.0);
        if sprite.custom_size != Some(size) {
            sprite.custom_size = Some(size);
        }
        if t.translation != centre {
            t.translation = centre;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each mode's view on its display keeps the 4:3 frame's angle up and
    /// shows the projection's scales as the display does: in mode 0 the
    /// game's; in the widescreen modes a 16:9 picture as high as mode 0's.
    #[test]
    fn the_modes_on_their_displays() {
        for mode in 0..3 {
            let d = Display::of_mode(mode);
            let s = d.scales(&ScreenWindow::of_mode(mode));
            assert!((s[0] - 1.0).abs() < 1e-6 && (s[1] - 1.0).abs() < 1e-6, "mode {mode}: {s:?}");
            assert_eq!(d.window(&ScreenWindow::of_mode(mode)), (0.0, 1.0));
        }
        assert_eq!(Display::of_mode(0).aspect, 4.0 / 3.0);
        assert_eq!(Display::of_mode(1).aspect, 16.0 / 9.0);
        // The letterbox at full: mode 0's bars and the game's scales.
        let mut l = ssx3_ride::nis::Letterbox::default();
        l.amount = 1.0;
        let d = Display::of_mode(0);
        assert_eq!(d.window(&l.window(0)), (0.125, 0.75));
        let s = d.scales(&l.window(0));
        assert!((s[0] - 0.75).abs() < 1e-6 && (s[1] - 0.63).abs() < 1e-6, "{s:?}");
        // Mode 1's band already: no bars, y as squeezed and zoomed.
        let d = Display::of_mode(1);
        assert_eq!(d.window(&l.window(1)), (0.0, 1.0));
        let s = d.scales(&l.window(1));
        assert!((s[0] - 1.0).abs() < 1e-6 && (s[1] - 0.84).abs() < 1e-6, "{s:?}");
    }

    /// The `fill-window` mod's display: the whole window, the mode's
    /// scales kept (Hor+: the view's vertical angle the mode's, wider).
    #[test]
    fn filling_the_window() {
        let size = UVec2::new(2560, 1080);
        for mode in 0..3 {
            let d = Display::of_mode(mode);
            let f = d.filling(size);
            assert_eq!(f.rect(size), (UVec2::ZERO, size));
            let w = ScreenWindow::of_mode(mode);
            assert_eq!(f.scales(&w), d.scales(&w));
            assert_eq!((f.top, f.height), (d.top, d.height));
        }
    }

    #[test]
    fn the_display_fits_the_window() {
        let d = Display::of_mode(0);
        assert_eq!(d.rect(UVec2::new(1600, 900)), (UVec2::new(200, 0), UVec2::new(1200, 900)));
        assert_eq!(d.rect(UVec2::new(800, 900)), (UVec2::new(0, 150), UVec2::new(800, 600)));
        assert_eq!(Display::of_mode(2).rect(UVec2::new(1600, 900)), (UVec2::ZERO, UVec2::new(1600, 900)));
    }
}
