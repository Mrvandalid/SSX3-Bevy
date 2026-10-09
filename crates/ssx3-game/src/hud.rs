//! The race HUD and the in-race overlays on screen: `ssx3_hud`'s state
//! stepped with the race, its quads drawn as sprites and the overlays'
//! shapes as meshes by a 2D camera over the 3D view (`docs/code/ui.md`, *The
//! HUD*, *The overlays*).
//!
//! The game draws in a 640 × 480 space over its 4:3 frame. Its widescreen
//! modes (the screen mode, `0x377490`: 16:9 squeezes the frame into a
//! letterbox band, anamorphic leaves it whole) both give, on the 16:9
//! display they are for, that space stretched across the screen; so in a
//! window wider than 4:3 the space spans it, and in a narrower one it keeps
//! its shape.
//!
//! The pause menu opens on Start (Escape, a gamepad's Start, a Pro
//! Controller's +); in the menus the D-pad or the arrows move, Cross or
//! Start choose (Enter, Space, Escape), Triangle goes back (Backspace). For
//! a look without a pad, `SSX3_UI_KEYS=300:start,400:down,430:next` presses
//! those at those game ticks.

use bevy::asset::RenderAssetUsages;
use bevy::camera::ScalingMode;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use ssx3_hud::ui::{self, Item};
use ssx3_hud::{FontId, Quad, Source};
use ssx3_ride::trick::{Landing, Post};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (load, read_ui, fit, draw).chain().after(crate::rider::animate));
    }
}

/// The HUD's camera.
#[derive(Component)]
struct HudCamera;

/// The 640 × 480 space over the window: stretched across one wider than
/// 4:3 (the game's widescreen modes on a 16:9 display), its shape kept in a
/// narrower one.
fn fit(windows: Query<&Window, With<bevy::window::PrimaryWindow>>, mut cameras: Query<&mut Projection, With<HudCamera>>) {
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

/// The HUD's state and what it draws with.
#[derive(Resource)]
pub struct GameHud {
    hud: ssx3_hud::Hud,
    assets: ssx3_hud::Assets,
    /// The localised strings the overlays look keys up in.
    strings: ui::Strings,
    overlays: ssx3_hud::overlay::Overlays,
    /// `OV_1.SSH`'s images by index, the fonts' atlases, `part`.
    overlay: Vec<(Handle<Image>, UVec2)>,
    fonts: [(Handle<Image>, UVec2); 2],
    particle: Option<(Handle<Image>, UVec2)>,
    sprites: Vec<Entity>,
    meshes: Vec<(Entity, Handle<Mesh>, Option<ssx3_hud::Prim>)>,
    materials: Vec<(Source, Handle<ColorMaterial>)>,
    /// The UI's buttons pressed since the last tick (Start, Cross, Triangle),
    /// the directions held and how long (their repeat).
    pressed: [bool; 3],
    held: [bool; 4],
    repeat: [u32; 4],
    /// `SSX3_UI_KEYS`: (game tick, key) to press.
    script: Vec<(u32, String)>,
    ticks: u32,
}

impl GameHud {
    /// The pause menu (or a dialog over it) has the game paused.
    pub fn paused(&self) -> bool {
        self.overlays.paused()
    }
}

/// The HUD's sprites and meshes.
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
    // The race's strings: the common table and the overlays', in English
    // (the options' language, bits 22–24, at 0).
    let strings = ui::Strings(["CMNAMER", "OVAMER"].iter().filter_map(|t| std::fs::read(extracted.join(format!("DATA/LOCALE/{t}.LOC"))).ok().and_then(|d| ssx3_formats::loc::parse(&d).ok())).collect());
    commands.spawn((
        Camera2d,
        HudCamera,
        // Composited as the 3D view, so it draws into the same frame.
        crate::gs::gs_compositing(),
        Camera { order: 1, clear_color: ClearColorConfig::None, ..default() },
        Projection::Orthographic(OrthographicProjection { scaling_mode: ScalingMode::FixedVertical { viewport_height: 480.0 }, ..OrthographicProjection::default_2d() }),
        // The HUD's colours are final.
        Tonemapping::None,
    ));
    // Which Uber hint first: `rand_clock() & 1` (`hud_setup`), a bit of the
    // clock here too.
    let uber_hint = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as usize & 1);
    let mut hud = ssx3_hud::Hud { uber_hint, ..Default::default() };
    // The location's radar, loaded with its blocks (`0x210618`).
    if let Some(radar) = ride.as_ref().and_then(|r| r.radar.clone()) {
        hud.progress.load(radar);
    }
    let script = std::env::var("SSX3_UI_KEYS").unwrap_or_default().split(',').filter_map(|s| s.split_once(':')).filter_map(|(t, k)| Some((t.trim().parse().ok()?, k.trim().to_string()))).collect();
    commands.insert_resource(GameHud {
        hud,
        assets,
        strings,
        overlays: Default::default(),
        overlay,
        fonts,
        particle,
        sprites: Vec::new(),
        meshes: Vec::new(),
        materials: Vec::new(),
        pressed: [false; 3],
        held: [false; 4],
        repeat: [0; 4],
        script,
        ticks: 0,
    });
}

/// A Pro Controller's + (Start) and X (by position North, Triangle), in
/// report 0x30 (`crate::procon`'s layout).
const PRO_PLUS: (usize, u8) = (4, 0x02);
const PRO_NORTH: (usize, u8) = (3, 0x02);

/// The UI's buttons each frame (`DATA/CONFIG/INPUT.MAP`: `UIStart`,
/// `UINext` Cross or Start, `UIPrevious` Triangle, `UIUp`… the D-pad),
/// kept for the next game tick.
fn read_ui(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, procon: Option<Res<crate::procon::ProCon>>, hud: Option<ResMut<GameHud>>, mut last_pro: Local<[bool; 3]>) {
    let Some(mut hud) = hud else { return };
    let mut held = [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight].map(|k| keys.pressed(k));
    let mut pressed = [keys.just_pressed(KeyCode::Escape), keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space), keys.just_pressed(KeyCode::Backspace)];
    if let Some(p) = procon.as_deref() {
        use crate::procon::button;
        for (h, b) in held.iter_mut().zip([button::UP, button::DOWN, button::LEFT, button::RIGHT]) {
            *h |= p.pressed(b);
        }
        let now = [p.pressed(PRO_PLUS), p.pressed(button::SOUTH), p.pressed(PRO_NORTH)];
        for i in 0..3 {
            pressed[i] |= now[i] && !last_pro[i];
        }
        *last_pro = now;
    }
    for pad in &pads {
        if procon.is_some() && pad.vendor_id() == Some(crate::procon::VENDOR) && pad.product_id() == Some(crate::procon::PRODUCT) {
            continue;
        }
        for (h, b) in held.iter_mut().zip([GamepadButton::DPadUp, GamepadButton::DPadDown, GamepadButton::DPadLeft, GamepadButton::DPadRight]) {
            *h |= pad.pressed(b);
        }
        for (p, b) in pressed.iter_mut().zip([GamepadButton::Start, GamepadButton::South, GamepadButton::North]) {
            *p |= pad.just_pressed(b);
        }
    }
    hud.held = held;
    for (latch, p) in hud.pressed.iter_mut().zip(pressed) {
        *latch |= p;
    }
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
    let r = ssx3_hud::Race { phase, to_start: if race.counting { ticks(-race.clock).max(0) } else { 0 }, elapsed: ticks(race.clock).max(0), riders: race.racers.len(), over, paused: false, racers };
    let place = you.place;
    let p = ssx3_hud::Player { place, finished: you.finished.map(ticks), time_up: false, speed: you.board.speed(), switch: you.board.switch };
    (r, p)
}

/// What `trick_hud_tick` (`0x117FE0`) reads of the player's rider: the
/// meter, the level, the sequence's points and combo, the Ubers, and the
/// state (`rider_state`: 8 down, 5 the air state, 2 crouching for a jump
/// on the ground or off it).
fn feed_rider(you: &ssx3_ride::race::Racer) -> ssx3_hud::feed::Rider {
    use ssx3_hud::feed::{Air, MODIFIERS, State};
    let (t, b) = (&you.tricks, &you.board);
    let (points, bonus, milestones) = t.hud_points();
    let (tricks, pot, timer) = t.hud_combo();
    let (ubers, uber) = t.hud_ubers();
    let state = if let Some(c) = &b.crash {
        State::Crash { recover: c.recover, getting_up: c.phase == ssx3_ride::crash::Phase::GetUp }
    } else if let Some(a) = t.air_hud {
        let modifier = a.modifier.and_then(|(word, worth)| MODIFIERS.iter().position(|&m| m == word).map(|k| (k as u8 + 1, worth)));
        State::Air(Air { turning: a.turning, dpad: a.dpad, modifier })
    } else if (b.grounded && b.charge > 0.0) || b.crouch_air {
        State::Crouch
    } else {
        State::Other
    };
    ssx3_hud::feed::Rider {
        meter: t.meter,
        pending: t.acc,
        drain_mode: 1,
        level: t.level,
        level_timer: t.level_timer,
        score: t.score,
        points: points as i32,
        bonus: bonus as i32,
        milestones: milestones as i32,
        combo: (tricks as i32, pot as i32, timer),
        ubers: i32::from(ubers),
        uber,
        state,
    }
}

/// One game tick, after the race's step: the pause (the GameModule's
/// `0x230A24`: Start, when the menu may open), the UI engine's tick
/// (`ui_engine_tick`: the overlays, then the residents, the HUD's update
/// last), and what the overlays asked for.
pub fn tick(ride: Option<Res<crate::ride::Ride>>, hud: Option<ResMut<GameHud>>, mut exit: MessageWriter<AppExit>) {
    let (Some(ride), Some(mut hud)) = (ride, hud) else { return };
    let hud = &mut *hud;
    hud.ticks += 1;
    // The UI input: the directions repeat while held (the first tick, 24
    // on, then every 12), the buttons on a press.
    let mut pressed = std::mem::take(&mut hud.pressed);
    let mut held = hud.held;
    for (t, k) in hud.script.iter().filter(|(t, _)| *t == hud.ticks) {
        let _ = t;
        match k.as_str() {
            "start" => pressed[0] = true,
            "next" => pressed[1] = true,
            "back" => pressed[2] = true,
            "up" => held[0] = true,
            "down" => held[1] = true,
            _ => {}
        }
    }
    let mut dirs = [false; 4];
    for i in 0..4 {
        hud.repeat[i] = if held[i] { hud.repeat[i] + 1 } else { 0 };
        let n = hud.repeat[i];
        dirs[i] = n == 1 || (n >= 25 && (n - 25) % 12 == 0);
    }
    let input = ui::Input { dirs, select: false, next: pressed[0] || pressed[1], previous: pressed[2], option: false, misc: false };
    if !hud.overlays.paused() && pressed[0] && hud.overlays.can_pause() {
        hud.overlays.pause();
    }
    let ctx = ui::Ctx { lui: &hud.assets.textures, strings: &hud.strings, fonts: [&hud.assets.fefont, &hud.assets.hudfont] };
    hud.overlays.tick(&ctx, &input);
    hud.overlays.sounds.clear();
    for r in std::mem::take(&mut hud.overlays.requests) {
        match r {
            // Leaving the race for the front end, which the port hasn't:
            // the program ends.
            ssx3_hud::overlay::Request::Leave => {
                exit.write(AppExit::Success);
            }
            ssx3_hud::overlay::Request::Restart => warn!("restart asked: the port can't restart a race in place yet"),
        }
    }
    hud.hud.hide = hud.overlays.hide;
    let paused = hud.overlays.paused();
    let race = &ride.race;
    if !paused {
        let you = &race.racers[0];
        let feed = &mut hud.hud.feed;
        // The step's messages into the player's slots, then the end of its
        // `trick_tick` (`trick_hud_tick` and the slots' clock).
        for (k, landing) in &ride.last.landings {
            if let (0, Landing::Clean(_, name)) = (k, landing) {
                feed.post_name(name);
            }
        }
        for post in &you.tricks.posts {
            match *post {
                Post::Show { id, duration, points, value } => feed.message(id, duration, points, value),
                Post::Hold { id, p, points: Some(points), value } => feed.hold(id, p, points, value),
                Post::Hold { id, p, points: None, value } => feed.hold_keeping_points(id, p, value),
                Post::Clear(id) => feed.clear(id),
                Post::Sound(_) => {}
            }
        }
        feed.tick(&feed_rider(you));
        if ride.last.started {
            hud.hud.go();
        }
        // Riders put somewhere new (`rider_place`, on a reset or a teleport).
        for &k in ride.last.reset.iter().chain(&ride.last.placed) {
            hud.hud.progress.place(k);
        }
    }
    let (mut r, p) = race_now(race);
    r.paused = paused;
    hud.hud.update(&r, &p);
}

/// Each frame: the HUD's quads as sprites, the overlays' glyphs too and
/// their icons and vectors as meshes, each at its layer (ties in the order
/// drawn: the overlays' states, then the residents, the HUD before the
/// PDA).
type Sprites<'w, 's> = Query<'w, 's, (&'static mut Sprite, &'static mut Transform, &'static mut Visibility), (With<HudSprite>, Without<Mesh2d>)>;
type Shapes<'w, 's> = Query<'w, 's, (&'static mut MeshMaterial2d<ColorMaterial>, &'static mut Transform, &'static mut Visibility), (With<HudSprite>, With<Mesh2d>)>;

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    ride: Option<Res<crate::ride::Ride>>,
    hud: Option<ResMut<GameHud>>,
    mut sprites: Sprites,
    mut shapes: Shapes,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let (Some(ride), Some(mut hud)) = (ride, hud) else { return };
    let hud = &mut *hud;
    let (r, p) = race_now(&ride.race);
    let mut items: Vec<Item> = Vec::new();
    {
        let ctx = ui::Ctx { lui: &hud.assets.textures, strings: &hud.strings, fonts: [&hud.assets.fefont, &hud.assets.hudfont] };
        let mut out = ui::Output::default();
        hud.overlays.draw(&ctx, &mut out);
        items.extend(hud.hud.draw(&hud.assets, &r, &p, ssx3_hud::draw::Options::from_word(ssx3_hud::draw::OPTIONS_START)).into_iter().map(Item::Quad));
        items.extend(out.items);
    }
    let mut quads = Vec::new();
    let mut prims = Vec::new();
    for (k, item) in items.iter().enumerate() {
        match item {
            Item::Quad(q) => quads.push((k, q)),
            Item::Prim(p) => prims.push((k, p)),
        }
    }
    while hud.sprites.len() < quads.len() {
        let e = commands.spawn((Sprite::default(), Anchor::TOP_LEFT, Transform::default(), Visibility::Hidden, HudSprite)).id();
        hud.sprites.push(e);
    }
    while hud.meshes.len() < prims.len() {
        let Some(&(_, first)) = prims.get(hud.meshes.len()) else { break };
        let mesh = meshes.add(prim_mesh(first));
        let e = commands.spawn((Mesh2d(mesh.clone()), MeshMaterial2d(Handle::<ColorMaterial>::default()), Transform::default(), Visibility::Hidden, HudSprite)).id();
        hud.meshes.push((e, mesh, Some(first.clone())));
    }
    for (i, &e) in hud.sprites.iter().enumerate() {
        let Ok((mut sprite, mut transform, mut visibility)) = sprites.get_mut(e) else { continue };
        let Some(&(order, q)) = quads.get(i) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        if !sprite_quad(hud, q, &mut sprite) {
            *visibility = Visibility::Hidden;
            continue;
        }
        // Later layers over earlier, ties in the order drawn.
        transform.translation = Vec3::new(q.pos[0] - 320.0, 240.0 - q.pos[1], q.layer as f32 + order as f32 * 1e-5);
        *visibility = Visibility::Visible;
    }
    for i in 0..hud.meshes.len() {
        let (e, handle) = (hud.meshes[i].0, hud.meshes[i].1.clone());
        let Ok((mut material, mut transform, mut visibility)) = shapes.get_mut(e) else { continue };
        let Some(&(order, prim)) = prims.get(i) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        let Some(m) = material_for(hud, &mut materials, prim.source) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        material.0 = m;
        // A new mesh only when the shape changed.
        if hud.meshes[i].2.as_ref() != Some(prim) {
            let _ = meshes.insert(&handle, prim_mesh(prim));
            hud.meshes[i].2 = Some(prim.clone());
        }
        transform.translation = Vec3::new(0.0, 0.0, prim.layer as f32 + order as f32 * 1e-5);
        *visibility = Visibility::Visible;
    }
}

/// A primitive's triangles as a mesh: the 640 × 480 space centred, its
/// texture coordinates, its colours (linear here; the GS's are in its own
/// gamma space, as the sprites' sRGB colours).
fn prim_mesh(prim: &ssx3_hud::Prim) -> Mesh {
    let pos: Vec<[f32; 3]> = prim.verts.iter().map(|v| [v.pos[0] - 320.0, 240.0 - v.pos[1], 0.0]).collect();
    let uv: Vec<[f32; 2]> = prim.verts.iter().map(|v| v.uv).collect();
    let rgba: Vec<[f32; 4]> = prim.verts.iter().map(|v| Color::srgba(v.rgba[0].min(1.0), v.rgba[1].min(1.0), v.rgba[2].min(1.0), v.rgba[3].clamp(0.0, 1.0)).to_linear().to_f32_array()).collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, rgba)
}

/// An overlay or font texture, or `part`, by source.
fn texture(hud: &GameHud, source: Source) -> Option<&(Handle<Image>, UVec2)> {
    match source {
        Source::Overlay(k) => hud.overlay.get(usize::from(k)),
        Source::Font(FontId::Fe) => Some(&hud.fonts[0]),
        Source::Font(FontId::Hud) => Some(&hud.fonts[1]),
        Source::Particle => hud.particle.as_ref(),
        Source::Solid => None,
    }
}

/// A quad's sprite: its texture's rectangle (flipped when given upside
/// down), its size and colour; false when its texture isn't there.
fn sprite_quad(hud: &GameHud, q: &Quad, sprite: &mut Sprite) -> bool {
    match texture(hud, q.source) {
        Some((handle, dims)) => {
            let (w, h) = (dims.x as f32, dims.y as f32);
            sprite.image = handle.clone();
            sprite.rect = Some(Rect::new(q.uv[0] * w, q.uv[1] * h, q.uv[2] * w, q.uv[3] * h));
            sprite.flip_x = q.uv[0] > q.uv[2];
            sprite.flip_y = q.uv[1] > q.uv[3];
        }
        // Bevy's default image is white: the colour alone.
        None if q.source == Source::Solid => {
            sprite.image = Handle::default();
            sprite.rect = None;
        }
        None => return false,
    }
    sprite.custom_size = Some(Vec2::new(q.size[0], q.size[1]));
    // The GS multiplies in its own (gamma) space, as an sRGB colour does
    // here. An alpha above 1 (GO's first 0.6 s) goes through, and the
    // target holds the source's (the texel's coverage × it) to 1: the soft
    // edges blend as the GS's As = At × Av does; past 1, where the GS
    // blends beyond the texel's colour, they don't.
    let [cr, cg, cb, ca] = q.rgba;
    sprite.color = Color::srgba(cr.min(1.0), cg.min(1.0), cb.min(1.0), ca.max(0.0));
    true
}

/// The material of a source (made once): its texture, or none for an
/// untextured shape, blended.
fn material_for(hud: &mut GameHud, materials: &mut Assets<ColorMaterial>, source: Source) -> Option<Handle<ColorMaterial>> {
    if let Some((_, m)) = hud.materials.iter().find(|(s, _)| *s == source) {
        return Some(m.clone());
    }
    let tex = match source {
        Source::Solid => None,
        s => Some(texture(hud, s)?.0.clone()),
    };
    let m = materials.add(ColorMaterial { color: Color::WHITE, alpha_mode: bevy::sprite_render::AlphaMode2d::Blend, texture: tex, ..default() });
    hud.materials.push((source, m.clone()));
    Some(m)
}
