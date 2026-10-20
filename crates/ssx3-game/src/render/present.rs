//! The render scale (a display setting, `docs/settings.md`;
//! [`crate::display::RenderScale`]): the game's picture drawn at another
//! resolution than the window's, then put on the window.
//!
//! At 1.0 (the default) nothing here acts: the game's cameras draw straight
//! into the window, the display (`crate::render::screen`) fitted in it. At any other
//! scale every camera of the game's on the window (the 3D views, the HUD,
//! the front end, the loading screens, the viewers: whatever orders below
//! [`ORDER`]) draws into one image instead, the [`Frame`]: the display's
//! size in the window × the scale, or with `authentic` the PS2's frame
//! buffer, 512 wide and 512 high (`docs/code/render.md`: the 4:3 picture on
//! 512 × 512; mode 1's display shows the band 0.75 of it high, so 384).
//! The cameras share that image as they shared the window: the views'
//! viewports, the second view's image, the passes drawn on each view's
//! target (they use its `ViewTarget`, depth and viewport) and the
//! letterbox's bars all go with it, in its pixels. A camera of our own then
//! draws the image over the display's place in the window ([`Presenter`],
//! before the screen's mask and the settings overlay, which stay at the
//! window's resolution), filtered linearly, or with `authentic` by nearest
//! texel, so its pixels show as the PS2's do on a TV, blocky.
//!
//! The image's pixels aren't square when the picture is stretched onto the
//! display (512 × 512 on a 4:3 or 16:9 display): the 3D projections take
//! their aspect as shown ([`crate::render::projection::Clipped::pixel_aspect`]).
//!
//! It all follows the settings each frame: a change from the settings
//! overlay shows at once, as does a resize of the window (a new image of
//! the new size, every camera moved onto it on the same frame, before Bevy
//! takes their targets' sizes: `crate::display::follow_window_size`'s
//! concern, cameras sharing a target at two sizes, can't arise).

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{NormalizedRenderTarget, RenderTarget, ScalingMode, Viewport};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::view::Msaa;
use bevy::render::render_resource::TextureFormat;
use bevy::sprite_render::AlphaMode2d;
use bevy::window::{PrimaryWindow, WindowRef};

use crate::display::RenderScale;

/// The PS2's frame buffer: the game's 4:3 picture on 512 × 512
/// (`docs/code/camera.md`, `docs/code/render.md`); 512 × 448 on NTSC
/// (`ssx3_formats::release::Release::frame_height`).
pub const AUTHENTIC: u32 = 512;
/// The longest side drawn (wgpu's guaranteed limit); a larger picture is
/// drawn smaller, its shape kept.
const MAX_SIDE: u32 = 8192;
/// The presenting camera's order: after every camera of the game's on the
/// window (the loading screens' is 10), before the screen's mask (1000) and
/// the settings overlay (2000).
pub const ORDER: isize = 999;
/// The presented picture's render layer, drawn by its camera alone.
const LAYER: usize = 28;

/// Where the game's cameras draw this frame.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct Frame {
    /// Their target's size: the window's, or the image's.
    pub size: UVec2,
    /// The display's corner and size in that target (the 3D views' and 2D
    /// screens' viewports: `crate::render::screen`, `crate::views`).
    pub at: UVec2,
    pub rect: UVec2,
    /// Where the picture is shown in the window (physical pixels).
    pub shown_at: UVec2,
    pub shown: UVec2,
    /// The image drawn into (`None`: the window, at 1.0), and whether it's
    /// shown by nearest texel (`authentic`).
    pub image: Option<Handle<Image>>,
    pub nearest: bool,
    /// The picture shown in place of the image (the last frame drawn,
    /// while the race's draw draws nothing: [`Hold`]).
    pub kept: Option<Handle<Image>>,
    /// The target's pixels' shape as shown (width over height).
    pub pixel_aspect: f32,
    /// The screen position's shift of the picture on the display, shares
    /// of its width (right) and height (up) ([`crate::render::screen::Position`]):
    /// while it isn't 0 the picture is drawn into an image even at 1.0 and
    /// shown moved, the screen's mask cutting what leaves the display.
    pub shift: Vec2,
}

impl Default for Frame {
    fn default() -> Frame {
        Frame { size: UVec2::ONE, at: UVec2::ZERO, rect: UVec2::ONE, shown_at: UVec2::ZERO, shown: UVec2::ONE, image: None, nearest: false, kept: None, pixel_aspect: 1.0, shift: Vec2::ZERO }
    }
}

impl Frame {
    /// The display's viewport in the target.
    pub fn viewport(&self) -> Viewport {
        Viewport { physical_position: self.at, physical_size: self.rect.max(UVec2::ONE), ..default() }
    }
}

/// The picture's size at `scale` for a display `shown` in the window, the
/// part of the game's frame it shows `height` of the frame's high: `None`
/// at 1.0 (drawn straight into the window).
pub fn picture_size(scale: RenderScale, shown: UVec2, height: f32) -> Option<UVec2> {
    match scale {
        s if s.is_native() => None,
        RenderScale::Authentic => {
            // 512 × 512 on PAL, 512 × 448 on NTSC (`renderer_video_modes_init`'s table).
            let high = ssx3_formats::release::current().frame_height();
            Some(UVec2::new(AUTHENTIC, ((high as f32 * height).round() as u32).clamp(1, high)))
        }
        RenderScale::Scale(k) => {
            let (w, h) = (shown.x.max(1) as f32 * k, shown.y.max(1) as f32 * k);
            let over = (w.max(h) / MAX_SIDE as f32).max(1.0);
            Some(UVec2::new(((w / over).round() as u32).max(1), ((h / over).round() as u32).max(1)))
        }
    }
}

/// The game's cameras moved onto the picture's image (and back).
#[derive(Component)]
struct OnFrame;
/// The camera that shows the picture on the window, and the picture.
#[derive(Component)]
struct Presenter;
#[derive(Component)]
struct Picture;

pub struct PresentPlugin;

impl Plugin for PresentPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Frame>()
            .add_systems(Startup, spawn_presenter)
            .add_systems(RunFixedMainLoop, update_frame.in_set(bevy::app::RunFixedMainLoopSystems::AfterFixedMainLoop))
            .add_systems(PostUpdate, (retarget, present).before(bevy::camera::CameraUpdateSystems).before(bevy::transform::TransformSystems::Propagate))
            // Again for a camera spawned after it this frame: the cameras on
            // the window share its main texture but not their depth, so one
            // left at the default 4 samples beside 2 or 8 (the `clean-edges`
            // mod) would fail its pass.
            .add_systems(Last, retarget.run_if(|args: Res<crate::Args>| crate::mods::on(&args, ssx3_mods::Mod::CleanEdges)));
    }
}

/// While the race's draw draws nothing (`crate::world::stream::WorldStream`'s
/// `undrawn`: the GameModule's draw returns before `gfx_end_frame`, so no
/// frame is built and the screen keeps the last one, `docs/code/loading.md`,
/// *The race waits for the views*): the frame drawn into an image, which is
/// then shown while the cameras draw into a spare one. Nothing of the race
/// moves while held, so the frame kept is the last before it; it is taken
/// on the second frame held, the cameras' viewports having followed the
/// image by then (at 1.0 the window's picture moves onto one).
#[derive(Default)]
pub enum Hold {
    #[default]
    None,
    /// Drawing into the image to keep.
    Drawing,
    /// The frame (its image) the screen keeps, and the spare.
    Kept(Box<Frame>, Option<Handle<Image>>),
}

/// An image the game's cameras draw into.
fn target_image(images: &mut Assets<Image>, size: UVec2, nearest: bool) -> Handle<Image> {
    let mut image = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    image.sampler = if nearest { ImageSampler::nearest() } else { ImageSampler::linear() };
    images.add(image)
}

/// Each frame, after the screen's display is known (`crate::render::screen`): the
/// picture's place and size from the render scale in force, a new image
/// when its size or filtering changes; the last frame kept while the race's
/// draw draws nothing ([`Hold`]).
#[allow(clippy::too_many_arguments)]
pub fn update_frame(
    settings: Option<Res<crate::settings::Settings>>,
    screen: Res<crate::render::screen::Screen>,
    state: Option<Res<State<crate::mode::AppState>>>,
    ride: Option<Res<crate::ride::Ride>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut frame: ResMut<Frame>,
    (stream, mut hold, position): (Option<Res<crate::world::stream::WorldStream>>, Local<Hold>, Res<crate::render::screen::Position>),
) {
    let Ok(window) = windows.single() else { return };
    let size = window.physical_size().max(UVec2::ONE);
    // The display in the window while the game's picture is shown; the
    // viewers fill the window.
    let on_display = crate::render::screen::shows_display(state.as_deref(), ride.is_some());
    let ((shown_at, shown), height) = if on_display { (screen.display.rect(size), screen.display.height) } else { ((UVec2::ZERO, size), 1.0) };
    let scale = settings.map(|s| s.effective().render_scale).unwrap_or_default();
    let undrawn = on_display && stream.is_some_and(|s| s.undrawn);
    let shift = if on_display { position.shift(&screen.display, ssx3_formats::release::current().frame_height()) } else { Vec2::ZERO };
    let mut next = match (&*hold, undrawn) {
        // Held: the kept frame shown, the cameras on the spare.
        (Hold::Kept(kept, spare), true) => {
            let spare = match spare {
                Some(h) if images.contains(h) => h.clone(),
                _ => target_image(&mut images, kept.size, kept.nearest),
            };
            Frame { image: Some(spare), kept: kept.image.clone(), ..(**kept).clone() }
        }
        _ => {
            // At 1.0 a held or moved frame is drawn into an image of the
            // display's size in the window.
            let picture = picture_size(scale, shown, height).or_else(|| (undrawn || shift != Vec2::ZERO).then_some(shown.max(UVec2::ONE)));
            match picture {
                None => Frame { size, at: shown_at, rect: shown, shown_at, shown, image: None, nearest: false, kept: None, pixel_aspect: 1.0, shift },
                Some(p) => {
                    let nearest = scale == RenderScale::Authentic;
                    let image = match &frame.image {
                        Some(h) if frame.size == p && frame.nearest == nearest && frame.kept.is_none() && images.contains(h) => h.clone(),
                        _ => target_image(&mut images, p, nearest),
                    };
                    let shape = |v: UVec2| v.x.max(1) as f32 / v.y.max(1) as f32;
                    Frame { size: p, at: UVec2::ZERO, rect: p, shown_at, shown, image: Some(image), nearest, kept: None, pixel_aspect: shape(shown) / shape(p), shift }
                }
            }
        }
    };
    *hold = match (std::mem::take(&mut *hold), undrawn) {
        (_, false) => Hold::None,
        (Hold::None, true) => Hold::Drawing,
        (Hold::Drawing, true) => Hold::Kept(Box::new(next.clone()), None),
        (Hold::Kept(kept, _), true) => Hold::Kept(kept, next.image.clone()),
    };
    if !undrawn {
        next.kept = None;
    }
    if *frame != next {
        *frame = next;
    }
}

/// The game's cameras on the picture's image (or back on the window at
/// 1.0), and the 3D projections' pixel shape. A camera's target changed
/// isn't one of the things Bevy takes its size again for, so its
/// projection is touched with it.
#[allow(clippy::type_complexity)]
fn retarget(
    mut commands: Commands,
    frame: Res<Frame>,
    primary: Query<Entity, With<PrimaryWindow>>,
    mut cameras: Query<(Entity, &Camera, &mut RenderTarget, &mut Projection, &mut Msaa, Has<OnFrame>, Has<crate::views::SecondView>), Without<Presenter>>,
    (args, adapter): (Res<crate::Args>, Option<Res<bevy::render::renderer::RenderAdapter>>),
) {
    let primary = primary.iter().next();
    let samples = samples(&args, adapter.as_deref());
    for (e, camera, mut target, mut projection, mut msaa, on_frame, second) in &mut cameras {
        let on_window = matches!(target.normalize(primary), Some(NormalizedRenderTarget::Window(w)) if Some(w.entity()) == primary);
        let ours = on_frame || (on_window && camera.order < ORDER);
        if ours {
            match &frame.image {
                Some(image) => {
                    if !matches!(&*target, RenderTarget::Image(t) if t.handle == *image) {
                        *target = RenderTarget::from(image.clone());
                        projection.set_changed();
                    }
                    if !on_frame {
                        commands.entity(e).insert(OnFrame);
                    }
                }
                None if on_frame => {
                    *target = RenderTarget::Window(WindowRef::Primary);
                    projection.set_changed();
                    commands.entity(e).remove::<OnFrame>();
                }
                None => {}
            }
        }
        if ours || second {
            crate::render::projection::set_pixel_aspect(&mut projection, frame.pixel_aspect);
            // The GS's frame has one sample a pixel: at the authentic scale
            // the passes see it as the game's do (each pixel's own depth
            // and colour); else the port's four, or the `clean-edges` mod's
            // option ([`samples`]).
            msaa.set_if_neq(if frame.nearest { Msaa::Off } else { samples });
        } else if on_window && frame.image.is_none() {
            // A camera over them on the window (the screen's mask, the
            // settings overlay) shares their main texture, so their
            // samples too (the port's 4 without `clean-edges`, as before).
            msaa.set_if_neq(samples);
        }
    }
}

/// The 3D views' samples a pixel: the port's four, or with the
/// `clean-edges` mod its option's (1, 2, 4 or 8), the most at or below it
/// the adapter can draw into the views' colour (`Rgba8UnormSrgb`) and depth
/// (`Depth32Float`) at once.
fn samples(args: &crate::Args, adapter: Option<&bevy::render::renderer::RenderAdapter>) -> Msaa {
    let on = crate::mods::on(args, ssx3_mods::Mod::CleanEdges);
    let asked = ssx3_mods::clean_edges::samples(on, &args.mod_options);
    if !on {
        return Msaa::Sample4;
    }
    let drawable = |n: u32| {
        adapter.is_none_or(|a| {
            [TextureFormat::Rgba8UnormSrgb, TextureFormat::Depth32Float].iter().all(|&f| a.get_texture_format_features(f).flags.sample_count_supported(n))
        })
    };
    let n = [8, 4, 2].into_iter().find(|&n| n <= asked && drawable(n)).unwrap_or(1);
    match n {
        8 => Msaa::Sample8,
        4 => Msaa::Sample4,
        2 => Msaa::Sample2,
        _ => Msaa::Off,
    }
}

/// The presenting camera over the whole window and the picture, a quad
/// drawn opaque (what the game's passes leave in the picture's alpha
/// isn't a coverage: the window ignores it too).
fn spawn_presenter(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<ColorMaterial>>) {
    commands.spawn((
        Camera2d,
        Presenter,
        crate::render::gs::gs_compositing(),
        Camera { order: ORDER, clear_color: ClearColorConfig::Custom(Color::BLACK), is_active: false, ..default() },
        Projection::Orthographic(OrthographicProjection { scaling_mode: ScalingMode::Fixed { width: 1.0, height: 1.0 }, ..OrthographicProjection::default_2d() }),
        Tonemapping::None,
        DebandDither::Disabled,
        RenderLayers::layer(LAYER),
    ));
    let material = materials.add(ColorMaterial { color: Color::WHITE, alpha_mode: AlphaMode2d::Opaque, texture: None, ..default() });
    commands.spawn((Mesh2d(meshes.add(Rectangle::new(1.0, 1.0))), MeshMaterial2d(material), Transform::default(), Visibility::Hidden, Picture, RenderLayers::layer(LAYER)));
}

/// The picture over the display's place in the window, while drawn at
/// another scale.
#[allow(clippy::type_complexity)]
fn present(
    frame: Res<Frame>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<(&mut Camera, &mut Projection), With<Presenter>>,
    mut pictures: Query<(&MeshMaterial2d<ColorMaterial>, &mut Transform, &mut Visibility), With<Picture>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let Ok(window) = windows.single() else { return };
    let on = frame.image.is_some();
    let size = window.physical_size().max(UVec2::ONE);
    for (mut c, mut p) in &mut cameras {
        if c.is_active != on {
            c.is_active = on;
        }
        crate::render::screen::set_fixed(&mut p, size.x as f32, size.y as f32);
    }
    for (material, mut t, mut v) in &mut pictures {
        v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        let Some(image) = frame.kept.as_ref().or(frame.image.as_ref()) else { continue };
        if materials.get(&material.0).is_some_and(|m| m.texture.as_ref() != Some(image))
            && let Some(mut m) = materials.get_mut(&material.0)
        {
            m.texture = Some(image.clone());
        }
        let (at, shown) = (frame.shown_at.as_vec2(), frame.shown.as_vec2());
        let moved = frame.shift * shown;
        let centre = Vec3::new(at.x + shown.x * 0.5 - size.x as f32 * 0.5 + moved.x, size.y as f32 * 0.5 - (at.y + shown.y * 0.5) + moved.y, 0.0);
        let want = Transform::from_translation(centre).with_scale(shown.extend(1.0));
        if *t != want {
            *t = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_sizes() {
        let shown = UVec2::new(1200, 900);
        assert_eq!(picture_size(RenderScale::default(), shown, 1.0), None);
        assert_eq!(picture_size(RenderScale::Scale(0.5), shown, 1.0), Some(UVec2::new(600, 450)));
        assert_eq!(picture_size(RenderScale::Scale(2.0), shown, 1.0), Some(UVec2::new(2400, 1800)));
        // The PS2's frame, whatever the window; mode 1's band of it.
        assert_eq!(picture_size(RenderScale::Authentic, shown, 1.0), Some(UVec2::new(512, 512)));
        assert_eq!(picture_size(RenderScale::Authentic, UVec2::new(2560, 1440), 0.75), Some(UVec2::new(512, 384)));
        // Too large for a texture: drawn smaller, its shape kept.
        assert_eq!(picture_size(RenderScale::Scale(4.0), UVec2::new(3840, 2160), 1.0), Some(UVec2::new(8192, 4608)));
    }
}
