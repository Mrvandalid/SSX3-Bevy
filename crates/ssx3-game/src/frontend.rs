//! The front end on screen (`--frontend`): `ssx3_hud::frontend`'s states
//! ticked at the game's 60 Hz and their screens drawn from `FE.LUI` (its
//! images in `FE_1.SSH`) by a 2D camera, as `crate::hud` draws the
//! overlays. Quick Play's race is entered from it with the setup chosen
//! (`crate::mode`): the event's course, the character; leaving the race
//! comes back to it (what the race doesn't take of the setup:
//! `docs/deviations.md`, *The front end*).
//!
//! Keys: the arrows (or a pad's D-pad) move, Enter or Space (Cross) and
//! Escape (Start) choose, Backspace (Triangle) goes back; a pad's Square
//! and Circle are the options and misc buttons. `SSX3_UI_KEYS=40:next,…`
//! presses keys at those ticks (`next`, `back`, `up`, `down`, `left`,
//! `right`), for `--screenshot`.

use bevy::asset::RenderAssetUsages;
use bevy::camera::ScalingMode;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use ssx3_hud::frontend::{Frontend, Request};
use ssx3_hud::ui::{self, Item};
use ssx3_hud::{FontId, Quad, Source};

/// The characters' file names by number (`ssx3_ride::board::character`'s
/// order: Moby, Kaori, Allegra, Mac, Zoe, Griff, Elise, Nate, Psymon,
/// Viggo).
const RIDERS: [&str; 10] = ["moby", "kaori", "arielle", "mac", "zoe", "grommet", "elise", "rocco", "psymon", "deiter"];

/// The front end as the game's first mode (`crate::mode`): entered at the
/// start with `--frontend`, and again whenever a race is left.
pub struct FrontendPlugin;

impl Plugin for FrontendPlugin {
    fn build(&self, app: &mut App) {
        use crate::mode::AppState;
        app.add_systems(OnEnter(AppState::FrontEnd), (load, enter).chain())
            .add_systems(OnExit(AppState::FrontEnd), leave)
            .add_systems(Update, (read_input, tick, draw, fit).chain().run_if(in_state(AppState::FrontEnd)));
    }
}
#[derive(Resource)]
struct Fe {
    fe: Frontend,
    lui: ssx3_formats::lui::Lui,
    strings: ui::Strings,
    fonts: [ssx3_hud::Metrics; 2],
    /// `FE_1.SSH`'s images by index and the fonts' atlases.
    images: Vec<(Handle<Image>, UVec2)>,
    atlases: [(Handle<Image>, UVec2); 2],
    sprites: Vec<Entity>,
    meshes: Vec<(Entity, Handle<Mesh>, Option<ssx3_hud::Prim>)>,
    materials: Vec<(Source, Handle<ColorMaterial>)>,
    /// Buttons pressed since the last tick: next, previous, start, option,
    /// misc; the directions held and how long.
    pressed: [bool; 5],
    held: [bool; 4],
    repeat: [u32; 4],
    script: Vec<(u32, String)>,
    ticks: u32,
    /// Real time not yet ticked.
    lag: f32,
    started: bool,
}

#[derive(Component)]
struct FeSprite;

#[derive(Component)]
struct FeCamera;

fn image(images: &mut Assets<Image>, width: u32, height: u32, rgba: Vec<u8>) -> (Handle<Image>, UVec2) {
    let mut image = Image::new(Extent3d { width, height, depth_or_array_layers: 1 }, TextureDimension::D2, rgba, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    (images.add(image), UVec2::new(width, height))
}

/// A font's atlas as the game uploads it (`0x391598`; `crate::hud`).
fn font_atlas(images: &mut Assets<Image>, font: &ssx3_formats::sfn::Font) -> (Handle<Image>, UVec2) {
    let rgba = font
        .coverage
        .iter()
        .flat_map(|&c| {
            let alpha = (u32::from(c / 17) * 128 / 15) as f32 / 128.0;
            [255, 255, 255, (alpha * 255.0).round() as u8]
        })
        .collect();
    image(images, font.atlas_width, font.atlas_height, rgba)
}

/// The FEModule's load (`femodule_load`, `0x1A1EF8`): `FE.LUI` and
/// `FE_1.SSH`, the strings (the common table and the front end's, in
/// English), the fonts; then the title.
fn load(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>, loaded: Option<Res<Fe>>) {
    if loaded.is_some() {
        return;
    }
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let read = |p: &str| std::fs::read(extracted.join(p)).map_err(|e| format!("{p}: {e}"));
    let lui = match read("DATA/UI/FE.LUI").and_then(|d| ssx3_formats::lui::parse(&d).map_err(|e| e.to_string())) {
        Ok(l) => l,
        Err(e) => {
            error!("no front end: {e}");
            return;
        }
    };
    let sfn = |name: &str| read(&format!("DATA/FONTS/{name}.SFN")).ok().and_then(|d| ssx3_formats::sfn::parse(&d).ok());
    let (Some(fefont), Some(hudfont)) = (sfn("FEFONT"), sfn("HUDFONT")) else {
        error!("no front end: the fonts");
        return;
    };
    let fe_images = read("DATA/UI/FE_1.SSH").ok().and_then(|d| ssx3_formats::ssh::decode(&d).ok()).unwrap_or_default();
    let fe_images = fe_images.into_iter().map(|i| image(&mut images, i.width, i.height, i.rgba)).collect();
    let atlases = [font_atlas(&mut images, &fefont), font_atlas(&mut images, &hudfont)];
    let strings = ui::Strings(["CMNAMER", "FEAMER"].iter().filter_map(|t| read(&format!("DATA/LOCALE/{t}.LOC")).ok().and_then(|d| ssx3_formats::loc::parse(&d).ok())).collect());
    let fonts = [ssx3_hud::Metrics::new(&fefont), ssx3_hud::Metrics::new(&hudfont)];
    let names = read("DATA/BE/CHARDB.DBL").map(|d| ssx3_hud::overlay::first_names(&d)).unwrap_or_default();
    let fe = {
        let ctx = ui::Ctx { lui: &lui, strings: &strings, fonts: [&fonts[0], &fonts[1]] };
        Frontend::new(&ctx, names, 1)
    };
    let script = std::env::var("SSX3_UI_KEYS").unwrap_or_default().split(',').filter_map(|s| s.split_once(':')).filter_map(|(t, k)| Some((t.trim().parse().ok()?, k.trim().to_string()))).collect();
    commands.insert_resource(Fe {
        fe,
        lui,
        strings,
        fonts,
        images: fe_images,
        atlases,
        sprites: Vec::new(),
        meshes: Vec::new(),
        materials: Vec::new(),
        pressed: [false; 5],
        held: [false; 4],
        repeat: [0; 4],
        script,
        ticks: 0,
        lag: 0.0,
        started: false,
    });
}

/// The FEModule entered (`femodule_enter`): the first time as loaded, and
/// after a race the module again (`Frontend::reenter`); its 2D camera.
fn enter(mut commands: Commands, fe: Option<ResMut<Fe>>, mut entered: Local<bool>) {
    commands.insert_resource(ClearColor(Color::BLACK));
    commands.spawn((
        Camera2d,
        FeCamera,
        Projection::Orthographic(OrthographicProjection { scaling_mode: ScalingMode::FixedVertical { viewport_height: 480.0 }, ..OrthographicProjection::default_2d() }),
        Tonemapping::None,
    ));
    let Some(mut fe) = fe else { return };
    let fe = &mut *fe;
    if std::mem::replace(&mut *entered, true) {
        let ctx = ui::Ctx { lui: &fe.lui, strings: &fe.strings, fonts: [&fe.fonts[0], &fe.fonts[1]] };
        fe.fe = fe.fe.reenter(&ctx);
    }
    fe.started = false;
    fe.pressed = [false; 5];
    fe.lag = 0.0;
}

/// The FEModule left for a race: its camera and drawing taken down (its
/// data kept for the way back).
fn leave(mut commands: Commands, fe: Option<ResMut<Fe>>, cameras: Query<Entity, With<FeCamera>>, sprites: Query<Entity, With<FeSprite>>) {
    for e in cameras.iter().chain(&sprites) {
        commands.entity(e).despawn();
    }
    if let Some(mut fe) = fe {
        fe.sprites.clear();
        fe.meshes.clear();
    }
}
/// The 640 × 480 space over the window (`crate::hud`'s fit).
fn fit(windows: Query<&Window, With<bevy::window::PrimaryWindow>>, mut cameras: Query<&mut Projection, With<FeCamera>>) {
    let Ok(window) = windows.single() else { return };
    let wide = window.width() * 3.0 >= window.height() * 4.0;
    let mode = if wide { ScalingMode::Fixed { width: 640.0, height: 480.0 } } else { ScalingMode::FixedHorizontal { viewport_width: 640.0 } };
    for mut p in &mut cameras {
        if let Projection::Orthographic(o) = &mut *p
            && matches!(o.scaling_mode, ScalingMode::Fixed { .. }) != wide
        {
            o.scaling_mode = mode;
        }
    }
}

/// The UI's buttons this frame (`DATA/CONFIG/INPUT.MAP`), kept for the
/// next tick.
fn read_input(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, args: Res<crate::Args>, fe: Option<ResMut<Fe>>) {
    let Some(mut fe) = fe else { return };
    let mut held = [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight].map(|k| keys.pressed(k));
    let mut pressed = [keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space), keys.just_pressed(KeyCode::Backspace), keys.just_pressed(KeyCode::Escape), false, false];
    if !args.no_pad {
        for pad in &pads {
            // Bevy's backend garbles a Pro Controller (`crate::procon`).
            if pad.vendor_id() == Some(crate::procon::VENDOR) && pad.product_id() == Some(crate::procon::PRODUCT) {
                continue;
            }
            for (h, b) in held.iter_mut().zip([GamepadButton::DPadUp, GamepadButton::DPadDown, GamepadButton::DPadLeft, GamepadButton::DPadRight]) {
                *h |= pad.pressed(b);
            }
            for (p, b) in pressed.iter_mut().zip([GamepadButton::South, GamepadButton::North, GamepadButton::Start, GamepadButton::West, GamepadButton::East]) {
                *p |= pad.just_pressed(b);
            }
        }
    }
    fe.held = held;
    for (latch, p) in fe.pressed.iter_mut().zip(pressed) {
        *latch |= p;
    }
}

/// The FEModule's tick at 60 a second (one a frame for a screenshot).
fn tick(mut commands: Commands, time: Res<Time>, args: Res<crate::Args>, fe: Option<ResMut<Fe>>, mut next: ResMut<NextState<crate::mode::AppState>>) {
    let Some(mut fe) = fe else { return };
    let fe = &mut *fe;
    let n = if args.screenshot.is_some() {
        1
    } else {
        fe.lag = (fe.lag + time.delta_secs()).min(0.25);
        let n = (fe.lag * 60.0) as u32;
        fe.lag -= n as f32 / 60.0;
        n
    };
    for _ in 0..n {
        fe.ticks += 1;
        let mut pressed = std::mem::take(&mut fe.pressed);
        let mut held = fe.held;
        for (_, k) in fe.script.iter().filter(|(t, _)| *t == fe.ticks) {
            match k.as_str() {
                "next" => pressed[0] = true,
                "back" => pressed[1] = true,
                "start" => pressed[2] = true,
                "up" => held[0] = true,
                "down" => held[1] = true,
                "left" => held[2] = true,
                "right" => held[3] = true,
                _ => {}
            }
        }
        let mut dirs = [false; 4];
        for i in 0..4 {
            fe.repeat[i] = if held[i] { fe.repeat[i] + 1 } else { 0 };
            let r = fe.repeat[i];
            dirs[i] = r == 1 || (r >= 25 && (r - 25) % 12 == 0);
        }
        // `UINext` is Cross or Start.
        let input = ui::Input { dirs, select: false, next: pressed[0] || pressed[2], previous: pressed[1], option: pressed[3], misc: pressed[4] };
        let any = pressed.iter().any(|&p| p) || held.iter().any(|&h| h);
        {
            let ctx = ui::Ctx { lui: &fe.lui, strings: &fe.strings, fonts: [&fe.fonts[0], &fe.fonts[1]] };
            fe.fe.tick(&ctx, &input, any);
        }
        fe.fe.take_sounds();
        for r in fe.fe.take_requests() {
            match r {
                Request::StartRace if !fe.started => {
                    fe.started = true;
                    start_race(&args, fe, &mut commands);
                    next.set(crate::mode::AppState::Race);
                }
                Request::Unported(what) => warn!("the front end: {what} isn't ported"),
                Request::Movie(m) => info!("the front end: movie {m} asked for (not ported)"),
                _ => {}
            }
        }
        if fe.started {
            break;
        }
    }
}

/// `cPreGameLoadScreen` stood in for: the race set up with the front end's
/// setup, on the course `--ride` names (8 without; the event select isn't
/// ported), and entered.
fn start_race(args: &crate::Args, fe: &Fe, commands: &mut Commands) {
    let setup = fe.fe.setup_now();
    let rider = RIDERS[usize::from(setup.characters[0]).min(9)];
    // The event's course by its code, the stream index's location of that
    // name (`Setup::course`).
    let sdb = std::path::Path::new(&args.world).with_extension("sdb");
    let locations = std::fs::read(&sdb).ok().and_then(|d| ssx3_formats::world::sdb::location_names(&d).ok()).unwrap_or_default();
    let location = match locations.iter().position(|n| n.eq_ignore_ascii_case(setup.course())) {
        Some(k) => k as u8,
        None => {
            let k = args.ride.unwrap_or(8);
            warn!("the front end: no location {:?} for event {} ({}); racing location {k}", setup.course(), setup.event, setup.event_name());
            k
        }
    };
    info!("the front end starts Quick Play: {rider} at {} ({}, location {location})", setup.event_name(), setup.course());
    commands.insert_resource(crate::mode::RaceSetup { location: Some(location), rider: Some(rider.to_string()), frontend: Some(setup.clone()) });
}

type Sprites<'w, 's> = Query<'w, 's, (&'static mut Sprite, &'static mut Transform, &'static mut Visibility), (With<FeSprite>, Without<Mesh2d>)>;
type Shapes<'w, 's> = Query<'w, 's, (&'static mut MeshMaterial2d<ColorMaterial>, &'static mut Transform, &'static mut Visibility), (With<FeSprite>, With<Mesh2d>)>;

/// The screens' glyphs as sprites, their icons and vectors as meshes, each
/// at its layer (`crate::hud`'s draw).
fn draw(mut commands: Commands, fe: Option<ResMut<Fe>>, mut sprites: Sprites, mut shapes: Shapes, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<ColorMaterial>>) {
    let Some(mut fe) = fe else { return };
    let fe = &mut *fe;
    let mut out = ui::Output::default();
    {
        let ctx = ui::Ctx { lui: &fe.lui, strings: &fe.strings, fonts: [&fe.fonts[0], &fe.fonts[1]] };
        fe.fe.draw(&ctx, &mut out);
    }
    let mut quads = Vec::new();
    let mut prims = Vec::new();
    for (k, item) in out.items.iter().enumerate() {
        match item {
            Item::Quad(q) => quads.push((k, q)),
            Item::Prim(p) => prims.push((k, p)),
        }
    }
    while fe.sprites.len() < quads.len() {
        let e = commands.spawn((Sprite::default(), Anchor::TOP_LEFT, Transform::default(), Visibility::Hidden, FeSprite)).id();
        fe.sprites.push(e);
    }
    while fe.meshes.len() < prims.len() {
        let Some(&(_, first)) = prims.get(fe.meshes.len()) else { break };
        let mesh = meshes.add(prim_mesh(first));
        let e = commands.spawn((Mesh2d(mesh.clone()), MeshMaterial2d(Handle::<ColorMaterial>::default()), Transform::default(), Visibility::Hidden, FeSprite)).id();
        fe.meshes.push((e, mesh, Some(first.clone())));
    }
    for (i, &e) in fe.sprites.iter().enumerate() {
        let Ok((mut sprite, mut transform, mut visibility)) = sprites.get_mut(e) else { continue };
        let Some(&(order, q)) = quads.get(i) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        if !sprite_quad(fe, q, &mut sprite) {
            *visibility = Visibility::Hidden;
            continue;
        }
        transform.translation = Vec3::new(q.pos[0] - 320.0, 240.0 - q.pos[1], q.layer as f32 + order as f32 * 1e-5);
        *visibility = Visibility::Visible;
    }
    for i in 0..fe.meshes.len() {
        let (e, handle) = (fe.meshes[i].0, fe.meshes[i].1.clone());
        let Ok((mut material, mut transform, mut visibility)) = shapes.get_mut(e) else { continue };
        let Some(&(order, prim)) = prims.get(i) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        let Some(m) = material_for(fe, &mut materials, prim.source) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        material.0 = m;
        if fe.meshes[i].2.as_ref() != Some(prim) {
            let _ = meshes.insert(&handle, prim_mesh(prim));
            fe.meshes[i].2 = Some(prim.clone());
        }
        transform.translation = Vec3::new(0.0, 0.0, prim.layer as f32 + order as f32 * 1e-5);
        *visibility = Visibility::Visible;
    }
}

fn prim_mesh(prim: &ssx3_hud::Prim) -> Mesh {
    let mut pos: Vec<[f32; 3]> = prim.verts.iter().map(|v| [v.pos[0] - 320.0, 240.0 - v.pos[1], 0.0]).collect();
    let mut uv: Vec<[f32; 2]> = prim.verts.iter().map(|v| v.uv).collect();
    let mut rgba: Vec<[f32; 4]> = prim.verts.iter().map(|v| Color::srgba(v.rgba[0].min(1.0), v.rgba[1].min(1.0), v.rgba[2].min(1.0), v.rgba[3].clamp(0.0, 1.0)).to_linear().to_f32_array()).collect();
    if pos.is_empty() {
        (pos, uv, rgba) = (vec![[0.0; 3]; 3], vec![[0.0; 2]; 3], vec![[0.0; 4]; 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, rgba)
}

/// A screen's image (by its index in `FE_1.SSH`) or a font's atlas.
fn texture(fe: &Fe, source: Source) -> Option<&(Handle<Image>, UVec2)> {
    match source {
        Source::Overlay(k) => fe.images.get(usize::from(k)),
        Source::Font(FontId::Fe) => Some(&fe.atlases[0]),
        Source::Font(FontId::Hud) => Some(&fe.atlases[1]),
        Source::Particle | Source::Solid => None,
    }
}

fn sprite_quad(fe: &Fe, q: &Quad, sprite: &mut Sprite) -> bool {
    match texture(fe, q.source) {
        Some((handle, dims)) => {
            let (w, h) = (dims.x as f32, dims.y as f32);
            sprite.image = handle.clone();
            sprite.rect = Some(Rect::new(q.uv[0] * w, q.uv[1] * h, q.uv[2] * w, q.uv[3] * h));
            sprite.flip_x = q.uv[0] > q.uv[2];
            sprite.flip_y = q.uv[1] > q.uv[3];
        }
        None if q.source == Source::Solid => {
            sprite.image = Handle::default();
            sprite.rect = None;
        }
        None => return false,
    }
    sprite.custom_size = Some(Vec2::new(q.size[0], q.size[1]));
    let [cr, cg, cb, ca] = q.rgba;
    sprite.color = Color::srgba(cr.min(1.0), cg.min(1.0), cb.min(1.0), ca.max(0.0));
    true
}

fn material_for(fe: &mut Fe, materials: &mut Assets<ColorMaterial>, source: Source) -> Option<Handle<ColorMaterial>> {
    if let Some((_, m)) = fe.materials.iter().find(|(s, _)| *s == source) {
        return Some(m.clone());
    }
    let tex = match source {
        Source::Solid => None,
        s => Some(texture(fe, s)?.0.clone()),
    };
    let m = materials.add(ColorMaterial { color: Color::WHITE, alpha_mode: bevy::sprite_render::AlphaMode2d::Blend, texture: tex, ..default() });
    fe.materials.push((source, m.clone()));
    Some(m)
}
