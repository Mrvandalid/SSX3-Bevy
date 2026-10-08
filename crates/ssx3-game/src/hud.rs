//! The race HUD on screen: `ssx3_hud`'s state stepped with the race, and
//! its quads drawn as sprites by a 2D camera over the 3D view
//! (`docs/code/ui.md`, *The HUD*).
//!
//! The game draws in a 640 × 480 space stretched over a 4:3 screen; here
//! that space keeps its shape, as tall as the window and centred across it.

use bevy::camera::ScalingMode;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::asset::RenderAssetUsages;
use bevy::sprite::Anchor;
use ssx3_hud::{FontId, Source};
use ssx3_ride::trick::Landing;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (load, draw).chain().after(crate::rider::animate));
    }
}

/// The HUD's state and what it draws with.
#[derive(Resource)]
pub struct GameHud {
    hud: ssx3_hud::Hud,
    assets: ssx3_hud::Assets,
    /// `OV_1.SSH`'s images by index, the fonts' atlases, `part`.
    overlay: Vec<(Handle<Image>, UVec2)>,
    fonts: [(Handle<Image>, UVec2); 2],
    particle: Option<(Handle<Image>, UVec2)>,
    sprites: Vec<Entity>,
}

/// The HUD's sprites.
#[derive(Component)]
struct HudSprite;

fn image(images: &mut Assets<Image>, width: u32, height: u32, rgba: Vec<u8>) -> (Handle<Image>, UVec2) {
    let mut image = Image::new(Extent3d { width, height, depth_or_array_layers: 1 }, TextureDimension::D2, rgba, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    (images.add(image), UVec2::new(width, height))
}

/// A font's atlas as the game uploads it (`0x391598`): grey 0x80, the GS's
/// 1.0, and alpha i × 128 / 15 for coverage i.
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

fn ssh(images: &mut Assets<Image>, path: &std::path::Path) -> Vec<(String, (Handle<Image>, UVec2))> {
    let Ok(data) = std::fs::read(path) else { return Vec::new() };
    ssx3_formats::ssh::decode(&data).unwrap_or_default().into_iter().map(|i| (i.short_name.clone(), image(images, i.width, i.height, i.rgba))).collect()
}

/// Loads the HUD once a race is set up (not in a trace's replay, which
/// shows its own readouts), and puts a 2D camera over the 3D one.
fn load(mut commands: Commands, args: Res<crate::Args>, ride: Option<Res<crate::ride::Ride>>, trace: Option<Res<crate::trace_view::TraceView>>, hud: Option<Res<GameHud>>, mut images: ResMut<Assets<Image>>, mut tried: Local<bool>) {
    if *tried || hud.is_some() || ride.is_none() || trace.is_some() {
        return;
    }
    *tried = true;
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let assets = match ssx3_hud::Assets::load(extracted) {
        Ok(a) => a,
        Err(e) => {
            warn!("no HUD: {e}");
            return;
        }
    };
    let font = |name: &str| std::fs::read(extracted.join(format!("DATA/FONTS/{name}.SFN"))).ok().and_then(|d| ssx3_formats::sfn::parse(&d).ok());
    let (Some(fe), Some(hudfont)) = (font("FEFONT"), font("HUDFONT")) else { return };
    let overlay = ssh(&mut images, &extracted.join("DATA/UI/OV_1.SSH")).into_iter().map(|(_, i)| i).collect();
    let particle = ssh(&mut images, &extracted.join("DATA/TEXTURES/PARTICLE.SSH")).into_iter().find(|(n, _)| n == "part").map(|(_, i)| i);
    let fonts = [font_atlas(&mut images, &fe), font_atlas(&mut images, &hudfont)];
    commands.spawn((
        Camera2d,
        Camera { order: 1, clear_color: ClearColorConfig::None, ..default() },
        Projection::Orthographic(OrthographicProjection { scaling_mode: ScalingMode::FixedVertical { viewport_height: 480.0 }, ..OrthographicProjection::default_2d() }),
        // The HUD's colours are final.
        Tonemapping::None,
    ));
    let mut hud = ssx3_hud::Hud::default();
    // The location's radar, loaded with its blocks (`0x210618`).
    if let Some(radar) = ride.as_ref().and_then(|r| r.radar.clone()) {
        hud.progress.load(radar);
    }
    commands.insert_resource(GameHud { hud, assets, overlay, fonts, particle, sprites: Vec::new() });
}

/// What the HUD reads of the race now.
fn race_now(race: &ssx3_ride::race::Race) -> (ssx3_hud::Race, ssx3_hud::Player) {
    let ticks = |s: f32| (s * 60.0).round() as i32;
    let you = &race.racers[0];
    let over = race.results().is_some();
    let phase = if race.counting {
        ssx3_hud::Phase::Countdown
    } else if over {
        ssx3_hud::Phase::EndRace
    } else {
        ssx3_hud::Phase::Race
    };
    // Each rider's distance to the finish (`Rider+0x4D0`, the game's race
    // tracking), place and kind.
    let racers = race.racers.iter().map(|r| ssx3_hud::progress::Racer { to_finish: r.tracking.left, pos: [r.board.pos.x, r.board.pos.y], human: matches!(r.control, ssx3_ride::race::Control::Player) }).collect();
    let r = ssx3_hud::Race { phase, to_start: if race.counting { ticks(-race.clock).max(0) } else { 0 }, elapsed: ticks(race.clock).max(0), riders: race.racers.len(), over, racers };
    let place = you.place;
    let p = ssx3_hud::Player { place, finished: you.finished.map(ticks), time_up: false, speed: you.board.speed(), switch: you.board.switch };
    (r, p)
}

/// One game tick of the HUD, after the race's step: the rider's records
/// (`trick_hud_tick`, the trick's name), GO at the start, `hud_update`.
pub fn tick(ride: Option<Res<crate::ride::Ride>>, hud: Option<ResMut<GameHud>>) {
    let (Some(ride), Some(mut hud)) = (ride, hud) else { return };
    let race = &ride.race;
    let you = &race.racers[0];
    let feed = &mut hud.hud.feed;
    feed.tick_timers();
    for (k, landing) in &ride.last.landings {
        if let (0, Landing::Clean(_, name)) = (k, landing) {
            feed.post_name(name);
        }
    }
    let t = &you.tricks;
    feed.tick(&ssx3_hud::feed::Rider { meter: t.meter, pending: t.acc, drain_mode: 1, level: t.level, level_timer: t.level_timer, score: t.score });
    if ride.last.started {
        hud.hud.go();
    }
    // Riders put somewhere new (`rider_place`, on a reset or a teleport).
    for &k in ride.last.reset.iter().chain(&ride.last.placed) {
        hud.hud.progress.place(k);
    }
    let (r, p) = race_now(race);
    hud.hud.update(&r, &p);
}

/// The HUD's quads as sprites, each frame.
fn draw(mut commands: Commands, ride: Option<Res<crate::ride::Ride>>, hud: Option<ResMut<GameHud>>, mut sprites: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<HudSprite>>) {
    let (Some(ride), Some(mut hud)) = (ride, hud) else { return };
    let (r, p) = race_now(&ride.race);
    let quads = hud.hud.draw(&hud.assets, &r, &p, ssx3_hud::draw::Options { kmh: true });
    while hud.sprites.len() < quads.len() {
        let e = commands.spawn((Sprite::default(), Anchor::TOP_LEFT, Transform::default(), Visibility::Hidden, HudSprite)).id();
        hud.sprites.push(e);
    }
    for (i, &e) in hud.sprites.iter().enumerate() {
        let Ok((mut sprite, mut transform, mut visibility)) = sprites.get_mut(e) else { continue };
        let Some(q) = quads.get(i) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        let source = match q.source {
            Source::Overlay(k) => hud.overlay.get(usize::from(k)),
            Source::Font(FontId::Fe) => Some(&hud.fonts[0]),
            Source::Font(FontId::Hud) => Some(&hud.fonts[1]),
            Source::Particle => hud.particle.as_ref(),
            // Bevy's default image is white: the colour alone.
            Source::Solid => {
                sprite.image = Handle::default();
                sprite.rect = None;
                None
            }
        };
        if let Some((handle, dims)) = source {
            let (w, h) = (dims.x as f32, dims.y as f32);
            sprite.image = handle.clone();
            sprite.rect = Some(Rect::new(q.uv[0] * w, q.uv[1] * h, q.uv[2] * w, q.uv[3] * h));
            // A rectangle given upside down draws the texture flipped.
            sprite.flip_x = q.uv[0] > q.uv[2];
            sprite.flip_y = q.uv[1] > q.uv[3];
        } else if q.source != Source::Solid {
            *visibility = Visibility::Hidden;
            continue;
        }
        sprite.custom_size = Some(Vec2::new(q.size[0], q.size[1]));
        // The GS multiplies in its own (gamma) space, as an sRGB colour does
        // here; alpha above 1 is clamped.
        let [cr, cg, cb, ca] = q.rgba;
        sprite.color = Color::srgba(cr.min(1.0), cg.min(1.0), cb.min(1.0), ca.clamp(0.0, 1.0));
        // Later layers over earlier, ties in the order drawn.
        transform.translation = Vec3::new(q.pos[0] - 320.0, 240.0 - q.pos[1], q.layer as f32 + i as f32 * 1e-4);
        *visibility = Visibility::Visible;
    }
}
