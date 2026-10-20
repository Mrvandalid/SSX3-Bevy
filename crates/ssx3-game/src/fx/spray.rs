//! The boards' snow spray (`docs/code/effects.md`, *Snow spray*;
//! [`ssx3_fx::spray`]): each racer's ten rings stepped every tick after the
//! trails (phase 11), from the racer's state, its posed bones (as last
//! drawn) and its ground colour; drawn the way `dynemitter_draw_coloured`
//! hands them to the GS on the game's layer 7 (after the depth fog, the
//! falling snow and the layer-7 strips: at key 0 of the depth-sorted bucket
//! the draw records' sort puts kind 4 last, `render_sort_key`): sprites facing the screen, at most 128 of the 512 × 512
//! frame's pixels from their centre (routine 320), MODULATEd by the
//! particle's colour, blended (Cs − Cd) × As + Cd, depth-tested GREATER
//! without writing it. The pass draws the riders' other layer-7 sprites
//! too ([`MoreSprites`]: the sparks' dust, the sparks and flashes and the fist's glow, added
//! Cs × As + Cd), all in the draw records' order (by kind, then texture),
//! and the outfits' attached
//! emitters ([`ssx3_fx::attached`], stepped in phase 12 after the fist's
//! glow; routine 162, at most 64 pixels, added or blended by their record).

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use crate::mode::RaceApp;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    Extent3d, FragmentState, MultisampleState, PipelineCache, PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, SamplerBindingType, ShaderStages, SpecializedRenderPipeline, SpecializedRenderPipelines,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use ssx3_fx::attached::{self, Emitters};
use ssx3_fx::snow::WeatherQuery;
use ssx3_fx::spray::{BODY_BONES, Bone, Input, Mode, Spray};

use crate::render::fog::{FogPass, Painters};
use crate::render::glow::GlowPass;
use crate::ride::RacerIndex;
use crate::rider::{BoardPose, Rider};

pub struct SprayPlugin;

/// The layer-7 sprites' pass in the render schedule.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SprayPass;

impl Plugin for SprayPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "spray.wgsl");
        app.add_plugins(bevy::render::extract_component::ExtractComponentPlugin::<NoSprites>::default());
        app.init_race_resource::<Sprays>()
            .init_race_resource::<MoreSprites>()
            .add_systems(OnEnter(crate::mode::AppState::Race), load_art)
            // The front end's rider views draw their emitters through the pass too.
            .add_systems(OnEnter(crate::mode::AppState::FrontEnd), load_art)
            .add_systems(FixedPostUpdate, step.after(crate::fx::trail::step_trails).after(crate::fx::ribbon::step_ribbons).in_set(SprayStep).run_if(crate::ride::riders_tick))
            .add_systems(FixedPostUpdate, step_attached.after(SprayStep).in_set(AttachedStep).run_if(crate::ride::riders_tick))
            .add_systems(PostUpdate, (depth_usages, lay_out.after(bevy::transform::TransformSystems::Propagate).after(crate::render::in_view::InViewSet)).in_set(crate::mode::RaceSystems));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedSpray>()
            .init_gpu_resource::<SpecializedRenderPipelines<SprayPipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, spray_pass.in_set(Core3dSystems::PostProcess).in_set(SprayPass).after(FogPass).after(crate::render::gs_layer7::Layer7Pass).after(crate::fx::snow::SnowPass).after(crate::fx::ribbon::RibbonPass).before(GlowPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Spray)));
    }
}

/// The spray's step in phase 11 (the punch's glow follows it on the
/// effects' generator).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct SprayStep;

/// The attached emitters' step in phase 12, after phase 11's last draws
/// from the effects' generator (the punch's glow).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct AttachedStep;

/// Each racer's spray and its view record's weather query (`fx_view_step`
/// asks it at the rider), its attached emitters with what their step reads
/// of the tick (the bones the tick posed) and whether its outfit has been
/// put on them, and this frame's sprites.
#[derive(Resource, Default)]
pub(crate) struct Sprays {
    riders: Vec<(Spray, WeatherQuery)>,
    attached: Vec<(Emitters, Option<attached::Input>, bool)>,
    /// The rings' sprites, then the attached emitters' from
    /// [`Sprays::attached_from`].
    sprites: Vec<Sprite>,
    attached_from: usize,
    /// The rings' particles as the `snow-spray` mod draws them (empty with
    /// it off).
    pub(crate) fine: crate::mods::snow_spray::Fine,
}

/// Each character's worn outfit items' emitters (the items' bytes
/// 0x11–0x13, `BOLTPS2.DAT`): the default outfit, as the riders wear it.
#[derive(Resource, Default)]
struct OutfitEmitters(Vec<Vec<(i8, [i8; 2])>>);

/// A sprite to draw on the game's layer 7: its centre (Bevy metres), half
/// its side (metres), its GS colour and its texture (`particle.ssh`'s
/// index); the bound on half its side in the 512-pixel frame's pixels
/// (routine 320's 128, routine 0's 64; none for `renderer_sprite`); its
/// blend, Cs × As + Cd (ALPHA_1 mode 7) when additive, else
/// (Cs − Cd) × As + Cd (mode 5); its texture clamped (CLAMP_1 3) or
/// repeating; the views it is drawn in (split screen: its rider's,
/// `crate::render::in_view::SplitDraw::views_of`); whether its record is
/// kind 4 (the particle routines: `renderer_particles` and the emitters'
/// draws set it) or keeps its state's kind 0 (`renderer_sprite`'s, the
/// sparks' flashes and the fist's glow), which the draw records' sort puts
/// after kind 4 (`render_sort_key`'s rank 0).
#[derive(Clone, Copy)]
pub(crate) struct Sprite {
    pub(crate) centre: Vec3,
    pub(crate) half: f32,
    pub(crate) rgba: [u8; 4],
    pub(crate) texture: u32,
    pub(crate) cap: f32,
    pub(crate) additive: bool,
    pub(crate) clamp: bool,
    pub(crate) views: u8,
    pub(crate) kind4: bool,
}

impl Sprite {
    /// A particle as the VU1 routines draw it (game axes, its colour × 128
    /// as integers), with its routine's bound and blend.
    pub(crate) fn particle(p: &ssx3_script::particle::Particle, texture: u32, cap: f32, additive: bool) -> Sprite {
        Sprite {
            centre: crate::world::to_bevy(p.pos.to_array()),
            half: p.size / 100.0,
            rgba: (p.colour * 128.0).to_array().map(|c| c.clamp(0.0, 255.0) as u8),
            texture,
            cap,
            additive,
            clamp: false,
            views: crate::render::in_view::ALL_VIEWS,
            kind4: true,
        }
    }

    /// Drawn only in `views` (bit 0 the first view).
    pub(crate) fn in_views(self, views: u8) -> Sprite {
        Sprite { views, ..self }
    }
}

/// No bound on a sprite's size (`renderer_sprite`).
pub(crate) const UNBOUNDED: f32 = 1.0e9;

/// The sprites the riders' other effects hand this pass each frame, by
/// effect (each refills its own): the sparks' dust and sparks, the flashes,
/// the punch's glow.
#[derive(Resource, Default)]
pub(crate) struct MoreSprites(pub(crate) std::collections::HashMap<&'static str, Vec<Sprite>>);

/// The textures the pass draws (`data/textures/particle.ssh`: the rings'
/// `spry`, `impt`, `tmb1`–`tmb8`, `brth`; the sparks' `sprk` and the
/// punch's `ospk`), with the GS's values, by index; [`CLAMPED`] marks a
/// copy sampled clamped.
#[derive(Resource)]
pub(crate) struct SprayArt(pub(crate) Vec<(u32, Handle<Image>)>);

/// A texture's clamped copy (`sprk` and `ospk`, for `renderer_sprite`'s
/// draws).
const CLAMPED: u32 = 0x100;

fn load_art(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>) {
    if args.plain || args.anim.is_some() {
        return;
    }
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/PARTICLE.SSH")) else { return };
    let decoded = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default();
    // The outfits' emitters, by character (0 Moby … 9 Viggo).
    if let Some(b) = ssx3_formats::data::read(extracted.join("DATA/CHAR/BOLTPS2.DAT")).ok().and_then(|d| ssx3_formats::rider::bolt::parse(&d).ok()) {
        commands.insert_race_resource(OutfitEmitters((0..10).map(|c| b.default_outfit(c).iter().map(|i| (i.emitter, i.emitter_bones)).collect()).collect()));
    }
    let mut art = Vec::new();
    // The attached emitters' textures too: `blha` (38) and `rdha` (41).
    for key in [5u32, 6, 14, 15, 16, 17, 18, 19, 20, 21, 22, 24, 25, 38, 41, 22 | CLAMPED, 24 | CLAMPED] {
        let name = ssx3_script::particle::TEXTURES[(key & !CLAMPED) as usize];
        let Some(k) = decoded.iter().position(|i| i.short_name == name) else { continue };
        let img = &decoded[k];
        let mut image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba.clone(), TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
        if key & CLAMPED != 0 {
            image.sampler = bevy::image::ImageSampler::linear();
        }
        art.push((key, crate::mods::hd::add_effect(&mut images, image, || crate::mods::hd::texture_key("PARTICLE.SSH", k))));
    }
    commands.insert_race_resource(SprayArt(art));
}

/// A Bevy vector in game axes (x, y, z) = Bevy (x, −z, y).
pub(crate) fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// A bone's matrix in the game's axes as the game keeps it: its axes in cm
/// (the model's scale in them) and its place.
pub(crate) fn bone(m: &GlobalTransform, rotation: Quat, place: Vec3) -> Bone {
    let a = m.affine();
    let axis = |v: Vec3| game(a.transform_vector3(rotation * v)) * 100.0;
    [axis(Vec3::X), axis(Vec3::Y), axis(Vec3::Z), game(a.transform_point3(place)) * 100.0]
}

/// A rider's bones as the step reads them: `board_childg`, the head, the
/// hips' place and the body bones' places.
type Posed = (Bone, Bone, Vec3, [Vec3; 30]);

/// The bones the spray and the attached emitters read of each rider,
/// found by name once.
#[derive(Clone)]
struct Joints {
    head: Option<Entity>,
    hips: Option<Entity>,
    body: [Option<Entity>; 30],
    /// The attached emitters' body slots ([`attached::BONES`], 0–21).
    slots: [Option<Entity>; 22],
}

/// A bone's matrix with unit axes (the first bone table's), the model's
/// scale taken out.
pub(crate) fn unit(b: Bone) -> Bone {
    [b[0].normalize_or_zero(), b[1].normalize_or_zero(), b[2].normalize_or_zero(), b[3]]
}

/// The riders' tick phase 11's spray step (`fx_spray_step`), after the
/// trails, which share the effects' generator, and the wakes, whose newest
/// segment the carve follows (`riders_tick` steps every wake first).
#[allow(clippy::too_many_arguments)]
fn step(
    (mut seen, mut resets_seen): (Local<u32>, Local<Vec<u32>>),
    ride: Option<Res<crate::ride::Ride>>,
    ribbons: Res<crate::fx::ribbon::Ribbons>,
    mut trails: ResMut<crate::fx::trail::Trails>,
    mut lens: ResMut<crate::fx::splash::SplashRequests>,
    painters: Option<Res<Painters>>,
    mut sprays: ResMut<Sprays>,
    art: Option<Res<SprayArt>>,
    in_view: Res<crate::render::in_view::InView>,
    riders: Query<(Entity, &Rider, &RacerIndex, &BoardPose, &GlobalTransform)>,
    joints: Query<(&Name, &GlobalTransform)>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut found: Local<crate::mode::Fresh<std::collections::HashMap<Entity, Joints>>>,
    mut clock: ResMut<crate::rand_clock::RandClock>,
    (holds, poses): (Res<crate::fx::ribbon::PressHolds>, Res<crate::fx::ribbon::TickPoses>),
    before: Res<crate::render::fog::PainterBefore>,
) {
    let found = found.get(&race_epoch);
    let (Some(ride), Some(_)) = (ride, art) else { return };
    let racers = &ride.race.racers;
    if sprays.riders.len() != racers.len() {
        // A player's rider (`C+0x870` ≥ 0): your racer.
        // Their rings set up as each rider's are made (`fx_spray_init`),
        // drawing on `rand_clock` (`dynemitter_setup`).
        sprays.riders = (0..racers.len()).map(|k| (Spray::new(k == ride.you, &mut clock.0), WeatherQuery::default())).collect();
        sprays.attached = (0..racers.len()).map(|_| (Emitters::new(), None, false)).collect();
    }
    let mut slot_bones = std::collections::HashMap::new();
    // Each racer's bones as last drawn (a racer a cinematic drives).
    let mut posed: Vec<Option<Posed>> = vec![None; racers.len()];
    for (entity, rider, index, board, model) in &riders {
        let j = found.entry(entity).or_insert_with(|| {
            let named = |name: &str| rider.joints.iter().copied().find(|&e| joints.get(e).is_ok_and(|(n, _)| n.as_str().eq_ignore_ascii_case(name)));
            Joints { head: named("head"), hips: named("hips"), body: BODY_BONES.map(named), slots: std::array::from_fn(|k| named(attached::BONES[k])) }
        });
        let (p, q) = board.child_model();
        let board_bone = bone(model, q, p);
        let at = |e: Option<Entity>| e.and_then(|e| joints.get(e).ok()).map(|(_, g)| g);
        let Some(head) = at(j.head).map(|g| bone(g, Quat::IDENTITY, Vec3::ZERO)) else { continue };
        let hips = at(j.hips).map_or(board_bone[3], |g| game(g.translation()) * 100.0);
        let body = j.body.map(|e| at(e).map_or(hips, |g| game(g.translation()) * 100.0));
        if let Some(slot) = posed.get_mut(index.0) {
            *slot = Some((board_bone, head, hips, body));
        }
        // The attached emitters' slots: the body's bones, then the board's.
        let board_unit = unit(board_bone);
        let bones: [Bone; 26] = std::array::from_fn(|k| match j.slots.get(k).copied().flatten().and_then(|e| at(Some(e))) {
            Some(g) => unit(bone(g, Quat::IDENTITY, Vec3::ZERO)),
            None if k < 22 => [board_unit[0], board_unit[1], board_unit[2], hips],
            None => board_unit,
        });
        slot_bones.insert(index.0, bones);
    }
    // The bones the tick posed (`crate::fx::ribbon::TickPoses`), where it did:
    // those the game's phase 11 reads.
    for (k, slot) in posed.iter_mut().enumerate().take(racers.len()) {
        let Some(p) = poses.get(k) else { continue };
        let named = |name: &str| poses.index(name).map(|i| p.bones[i]);
        let Some(head) = named("head") else { continue };
        let hips = named("hips").map_or(p.board[3], |b| b[3]);
        let body = ssx3_fx::spray::BODY_BONES.map(|n| named(n).map_or(hips, |b| b[3]));
        *slot = Some((p.board, head, hips, body));
        let board_unit = unit(p.board);
        let bones: [Bone; 26] = std::array::from_fn(|i| match named(attached::BONES[i]).filter(|_| i < 22) {
            Some(b) => unit(b),
            None if i < 22 => [board_unit[0], board_unit[1], board_unit[2], hips],
            None => board_unit,
        });
        slot_bones.insert(k, bones);
    }
    let crate::fx::trail::Trails { colours, rand, .. } = &mut *trails;
    let Sprays { riders, attached, .. } = &mut *sprays;
    if crate::render::fog::queries_restarted(Some(&ride), &mut seen) {
        riders.iter_mut().for_each(|(_, w)| w.restart());
    }
    // A machine reset (`fx_spray_reset`): with `+0xAC4` as it runs, set at a
    // cinematic's begin and still at its end, so the breath, chosen near
    // then, stays chosen until the level of detail next changes.
    let resets = crate::ride::machine_resets(&ride, &mut resets_seen);
    for (k, racer) in racers.iter().enumerate() {
        if resets.contains(&k) {
            let spray = &mut riders[k].0;
            spray.reset(in_view.drawn(k).lod, crate::nis::driven(&ride, k).is_some() || spray.driven.is_some());
        }
        let Some((board_bone, head, hips, body)) = posed[k] else { continue };
        let b = &racer.board;
        let (spray, weather) = &mut riders[k];
        let (emitters, next, _) = &mut attached[k];
        // A racer a cinematic drives (`crate::nis::actors_tick`): the actor
        // step's velocity and its interface's ground.
        let acting = ride.cine.acting.get(k).and_then(Option::as_ref);
        let driven = crate::nis::driven(&ride, k);
        spray.driven = driven.map(|i| ssx3_fx::spray::Driven { marks: i.marks(), ground: i.ground });
        let (velocity, normal) = driven.map_or((b.vel, b.normal), |i| (i.velocity, i.normal));
        *next = slot_bones.get(&k).map(|&bones| attached::Input { velocity, normal, bones, scale: Vec3::splat(b.size()) });
        // The puffs the rider's tick asked for (`0x111AA0`: its crashes,
        // clean landings, landings on objects, rails caught from the air
        // and the tumble's touchdowns; an actor's probe's touchdown), in
        // order, before the spray's step.
        let puffs = match acting {
            Some(a) => a.puff.as_slice(),
            None => &b.outbox.puffs[..],
        };
        for p in puffs {
            spray.request_puff(p.strength, p.place, p.normal, false);
        }
        // The view record's weather at the rider (`fx_view_step`): an
        // actor's root.
        let root = acting.map_or(b.pos, |a| a.pos);
        // Of gp+0x788's WorldPainter, as every query (`wp_query_at`).
        let temperature = weather.at(painters.as_ref().and_then(|p| p.0.get(&before.for_racer(&ride, k))), root.x, root.y)[5];
        // `C+0x898`, as `rider_draw` last left it (`rider_lod`, drawn in
        // view; `crate::render::in_view`).
        let lod = in_view.drawn(k).lod;
        use ssx3_race::camera::Mode as M;
        let mode = match b.physics_mode() {
            M::Ground => Mode::Ground,
            M::Air => Mode::Air,
            M::Tumble => Mode::Tumble,
            M::Frozen => Mode::Frozen,
            M::Rail => Mode::Rail,
            M::Arc => Mode::Arc,
        };
        let press = racer.tricks.press.filter(|_| b.press != 0);
        let mut input = Input {
            velocity: b.vel,
            lean: b.smooth.lean.value,
            brake: b.smooth.brake.value,
            hold: holds.get(k),
            stance: b.stance(),
            press: press.map(|p| p.anim),
            mode,
            resetting: b.reset.is_some(),
            normal: b.normal,
            side: b.ground.side,
            surface: b.ground.surface,
            board: board_bone,
            head,
            hips,
            body,
            ground: colours.get(k).map_or(ssx3_fx::ground::OFF_TERRAIN, |c| c.0),
            getting_up: b.crash.as_ref().is_some_and(|c| (0x185..=0x198).contains(&c.anim)),
            temperature,
            lod,
            wake: ribbons.wakes.get(k).and_then(|w| w.newest_outer_fan()),
            board_emitter: emitters.on_board,
        };
        // An actor: physics mode 3 and state 0xD, the lean, brake and
        // press its begin cleared, layer 2 the script's clip.
        if let Some(i) = driven {
            input = Input {
                velocity: i.velocity,
                lean: 0.0,
                brake: 0.0,
                hold: 0.0,
                press: None,
                mode: Mode::Frozen,
                resetting: false,
                normal: i.normal,
                side: i.side,
                surface: i.surface,
                getting_up: false,
                ..input
            };
        }
        // A big puff asks for snow on the lens (`crate::fx::splash`).
        lens.0.extend(spray.step(&input, rand, &mut clock.0).splash);
    }
}

/// The riders' tick phase 12 (`0x120E88`): each racer's attached emitters
/// (`fx_attached_emitters_step`), then its outfit's (`fx_outfit_emitters_step`:
/// the first tick puts the outfit's emitters on, which step from the next).
fn step_attached(ride: Option<Res<crate::ride::Ride>>, outfits: Option<Res<OutfitEmitters>>, mut trails: ResMut<crate::fx::trail::Trails>, mut sprays: ResMut<Sprays>, mut clock: ResMut<crate::rand_clock::RandClock>) {
    let Some(ride) = ride else { return };
    let rand = &mut trails.rand;
    for (k, (emitters, input, worn)) in sprays.attached.iter_mut().enumerate() {
        let Some(racer) = ride.race.racers.get(k) else { continue };
        if let Some(input) = input.take() {
            emitters.step(&input, rand, &mut clock.0);
        }
        if !*worn {
            let items = outfits.as_ref().and_then(|o| o.0.get(racer.board.character));
            emitters.wear(items.map_or(&[][..], Vec::as_slice), &mut clock.0);
            *worn = true;
        }
    }
}

/// This frame's sprites from every ring that runs, and the attached
/// emitters' (routine 162: at most 64 pixels), of each rider in view
/// (`fx_spray_draw`, `rider_draw_attached_emitters`: both from `riders_draw`
/// for a rider in view).
fn lay_out(mut sprays: ResMut<Sprays>, in_view: Res<crate::render::in_view::InView>, split: Res<crate::render::in_view::SplitDraw>, args: Res<crate::Args>, lights: Option<Res<crate::render::rider_light::Views>>) {
    let Sprays { riders, attached, sprites, attached_from, fine } = &mut *sprays;
    sprites.clear();
    // `snow-spray`: the rings' particles drawn as its flakes instead
    // (nothing with the mod off).
    let flakes = fine.lay_out(&args, riders.iter().enumerate().filter(|(k, _)| in_view.of(*k)).map(|(k, (spray, _))| (k, spray, split.views_of(k))), lights.as_deref());
    for (k, (spray, _)) in riders.iter().enumerate().filter(|(k, _)| !flakes && in_view.of(*k)) {
        let views = split.views_of(k);
        for (texture, particles) in spray.particles() {
            sprites.extend(particles.iter().map(|p| Sprite::particle(p, texture, 128.0, false).in_views(views)));
        }
    }
    *attached_from = sprites.len();
    for (k, (emitters, _, _)) in attached.iter().enumerate().filter(|(k, _)| in_view.of(*k)) {
        let views = split.views_of(k);
        for (texture, additive, particles) in emitters.particles() {
            sprites.extend(particles.iter().map(|p| Sprite::particle(p, texture, 64.0, additive).in_views(views)));
        }
    }
}

/// The pass reads the scene's depth for its test.
fn depth_usages(mut cameras: Query<&mut Camera3d>, art: Option<Res<SprayArt>>) {
    if art.is_none() {
        return;
    }
    for mut camera in &mut cameras {
        if camera.depth_texture_usages.0 & TextureUsages::TEXTURE_BINDING.bits() == 0 {
            camera.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
        }
    }
}

/// A sprite corner: the centre, the corner (±1, ±1), its (u, v), its colour
/// (R, G, B, A as the GS's bytes), half its side and its bound (NDC).
type SprayVertex = [f32; 13];

/// This frame's sprites as triangles, a run per draw record as the draw
/// list orders them (`render_sort_key`: all on layer 7 in the depth-sorted
/// bucket at key 0, so by the kind's rank, then the texture, higher
/// first; a record of the state and texture of one made before it chained
/// onto that one's node, the nodes of one key in the order they were made,
/// `0x3628B0`); with two views, each view's runs of the sprites it draws
/// (`riders_draw` per view: only its riders' effects), the view's index
/// with them.
/// A run: additive, its texture, its view (none: every view), its vertices.
type SprayRun = (bool, AssetId<Image>, Option<u8>, std::ops::Range<u32>);

#[derive(Resource, Default)]
struct ExtractedSpray {
    vertices: Vec<SprayVertex>,
    runs: Vec<SprayRun>,
}

fn extract(sprays: Extract<Res<Sprays>>, more: Extract<Res<MoreSprites>>, art: Extract<Option<Res<SprayArt>>>, mut out: ResMut<ExtractedSpray>) {
    out.vertices.clear();
    out.runs.clear();
    let Some(art) = art.as_ref() else { return };
    // The records in the order `riders_draw` makes them (`0x1291E0`): every
    // rider's sparks (the dust, the sparks, the flashes), the spray, the
    // fist's glow, then the attached emitters.
    let none: &[Sprite] = &[];
    let more_of = |k: &str| more.0.get(k).map_or(none, Vec::as_slice);
    let made = [more_of("sparks"), &sprays.sprites[..sprays.attached_from.min(sprays.sprites.len())], more_of("punch"), &sprays.sprites[sprays.attached_from.min(sprays.sprites.len())..]];
    let others = more.0.iter().filter(|(k, _)| !matches!(**k, "sparks" | "punch")).map(|(_, v)| v.as_slice());
    let all = || made.into_iter().chain(others.clone()).flatten();
    // The nodes, one a state and texture: kind, texture (with the clamp,
    // which the state carries), blend.
    let mut nodes: Vec<(bool, u32, bool)> = Vec::new();
    for s in all() {
        let node = (s.kind4, s.texture | if s.clamp { CLAMPED } else { 0 }, s.additive);
        if !nodes.contains(&node) {
            nodes.push(node);
        }
    }
    nodes.sort_by_key(|&(kind4, key, _)| std::cmp::Reverse((kind4, key & !CLAMPED)));
    // One set of runs for every view, or each view's own when a sprite is
    // left out of one.
    let views: &[Option<u8>] = if all().all(|s| s.views == crate::render::in_view::ALL_VIEWS) { &[None] } else { &[Some(0), Some(1)] };
    for &view in views {
        for &(kind4, key, additive) in &nodes {
            let Some((_, image)) = art.0.iter().find(|(k, _)| *k == key) else { continue };
            let start = out.vertices.len() as u32;
            let shown = |s: &&Sprite| view.is_none_or(|v| s.views & 1 << v != 0);
            for s in all().filter(shown).filter(|s| s.kind4 == kind4 && s.additive == additive && s.texture | if s.clamp { CLAMPED } else { 0 } == key) {
                let p = s.centre;
                let [r, g, b, a] = s.rgba.map(f32::from);
                // The bound: pixels of the 512-pixel frame, half of it 1 in NDC.
                let cap = s.cap / 256.0;
                // (0, 0) of the texture at the corner left and up.
                let v = |cx: f32, cy: f32, u: f32, w: f32| [p.x, p.y, p.z, cx, cy, u, w, r, g, b, a, s.half, cap];
                let (a0, a1, b0, b1) = (v(-1.0, 1.0, 0.0, 0.0), v(1.0, 1.0, 1.0, 0.0), v(-1.0, -1.0, 0.0, 1.0), v(1.0, -1.0, 1.0, 1.0));
                out.vertices.extend_from_slice(&[a0, a1, b0, a1, b1, b0]);
            }
            let end = out.vertices.len() as u32;
            if end > start {
                out.runs.push((additive, image.id(), view, start..end));
            }
        }
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

#[derive(Resource)]
struct SprayPipeline {
    view_layout: BindGroupLayoutDescriptor,
    texture_layout: BindGroupLayoutDescriptor,
    texture_layout_msaa: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>) {
    let textures = |depth| BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering), depth));
    commands.insert_resource(SprayPipeline {
        view_layout: BindGroupLayoutDescriptor::new("spray_view_layout", &BindGroupLayoutEntries::single(ShaderStages::VERTEX, uniform_buffer_sized(false, Some(std::num::NonZeroU64::new(80).unwrap())))),
        texture_layout: BindGroupLayoutDescriptor::new("spray_texture_layout", &textures(texture_depth_2d())),
        texture_layout_msaa: BindGroupLayoutDescriptor::new("spray_texture_layout_msaa", &textures(texture_depth_2d_multisampled())),
        shader: load_embedded_asset!(asset_server.as_ref(), "spray.wgsl"),
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SprayKey {
    format: TextureFormat,
    /// The depth texture's samples (the pass draws into the resolved frame).
    samples: u32,
    /// Cs × As + Cd rather than (Cs − Cd) × As + Cd.
    additive: bool,
}

impl SpecializedRenderPipeline for SprayPipeline {
    type Key = SprayKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        // (Cs − Cd) × As + Cd, or Cs × As + Cd with Cs × As made in the
        // shader (the GS's As reaches 2); the frame's alpha kept.
        let colour = if key.additive {
            BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add }
        } else {
            BlendComponent { src_factor: BlendFactor::SrcAlpha, dst_factor: BlendFactor::OneMinusSrcAlpha, operation: BlendOperation::Add }
        };
        let blend = BlendState { color: colour, alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add } };
        let (texture_layout, mut shader_defs): (_, Vec<ShaderDefVal>) =
            if key.samples > 1 { (self.texture_layout_msaa.clone(), vec!["MULTISAMPLED".into()]) } else { (self.texture_layout.clone(), Vec::new()) };
        if key.additive {
            shader_defs.push("ADDITIVE".into());
        }
        RenderPipelineDescriptor {
            label: Some("spray_pipeline".into()),
            layout: vec![self.view_layout.clone(), texture_layout],
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: std::mem::size_of::<SprayVertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: vec![
                        VertexAttribute { format: VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 12, shader_location: 1 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 20, shader_location: 2 },
                        VertexAttribute { format: VertexFormat::Float32x4, offset: 28, shader_location: 3 },
                        VertexAttribute { format: VertexFormat::Float32, offset: 44, shader_location: 4 },
                        VertexAttribute { format: VertexFormat::Float32, offset: 48, shader_location: 5 },
                    ],
                }],
                shader_defs: shader_defs.clone(),
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                entry_point: Some("fragment".into()),
                shader_defs,
                targets: vec![Some(ColorTargetState { format: key.format, blend: Some(blend), write_mask: ColorWrites::ALL })],
            }),
            primitive: PrimitiveState { cull_mode: None, ..default() },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            ..default()
        }
    }
}

/// A view's pipelines: alpha-blended, additive.
#[derive(Component)]
struct SprayPipelineId([CachedRenderPipelineId; 2]);

fn prepare_pipelines(mut commands: Commands, pipeline_cache: Res<PipelineCache>, mut pipelines: ResMut<SpecializedRenderPipelines<SprayPipeline>>, pipeline: Res<SprayPipeline>, views: Query<(Entity, &ExtractedView, &Msaa), With<Camera3d>>) {
    for (entity, view, msaa) in &views {
        let ids = [false, true].map(|additive| pipelines.specialize(&pipeline_cache, &pipeline, SprayKey { format: view.target_format, samples: msaa.samples(), additive }));
        commands.entity(entity).insert(SprayPipelineId(ids));
    }
}

/// What the pass reads of a view.
type SprayView = (&'static ExtractedView, &'static ViewTarget, &'static ViewDepthTexture, &'static SprayPipelineId, &'static Msaa, Option<&'static bevy::render::camera::ExtractedCamera>, Has<NoSprites>, Has<crate::views::SecondView>);

/// A 3D camera the pass leaves out: the front end's rider views' own,
/// whose emitters a later camera draws over the views' layer
/// (`crate::ui::rider_view`).
#[derive(Component, Clone, Copy)]
pub(crate) struct NoSprites;

impl bevy::render::sync_component::SyncComponent for NoSprites {
    type Target = NoSprites;
}

impl bevy::render::extract_component::ExtractComponent for NoSprites {
    type QueryData = ();
    type QueryFilter = With<NoSprites>;
    type Out = NoSprites;

    fn extract_component(_: bevy::ecs::query::QueryItem<'_, '_, Self::QueryData>) -> Option<NoSprites> {
        Some(NoSprites)
    }
}

#[allow(clippy::too_many_arguments)]
fn spray_pass(view: ViewQuery<SprayView>, spray: Res<ExtractedSpray>, spray_pipeline: Res<SprayPipeline>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, queue: Res<bevy::render::renderer::RenderQueue>, mut kept: ResMut<crate::render::pass_buffers::PassBuffers>, mut ctx: RenderContext) {
    if spray.vertices.is_empty() {
        return;
    }
    let at = (view.entity(), 0);
    let (extracted, target, depth, id, msaa, camera, off, second) = view.into_inner();
    let this_view = u8::from(second);
    if off {
        return;
    }
    let (Some(alpha), Some(additive)) = (pipeline_cache.get_render_pipeline(id.0[0]), pipeline_cache.get_render_pipeline(id.0[1])) else { return };
    let clip_from_world = extracted.clip_from_world.unwrap_or_else(|| extracted.clip_from_view * extracted.world_from_view.to_matrix().inverse());
    // The view's matrix and its projection's x and y scales.
    let p = extracted.clip_from_view;
    let mut uniform = clip_from_world.to_cols_array().to_vec();
    uniform.extend_from_slice(&[p.x_axis.x, p.y_axis.y, 0.0, 0.0]);
    let device = ctx.render_device().clone();
    let view_buffer = kept.write(&device, &queue, at, "spray_view", BufferUsages::UNIFORM, &bytes(&uniform), true);
    let vertices = kept.write(&device, &queue, at, "spray_vertices", BufferUsages::VERTEX, &bytes(spray.vertices.as_flattened()), false);
    let view_group = kept.group(at, "spray_view", &view_buffer, || device.create_bind_group(Some("spray_view"), &pipeline_cache.get_bind_group_layout(&spray_pipeline.view_layout), &BindGroupEntries::single(view_buffer.as_entire_binding())));
    let layout = pipeline_cache.get_bind_group_layout(if msaa.samples() > 1 { &spray_pipeline.texture_layout_msaa } else { &spray_pipeline.texture_layout });
    let groups: Vec<_> = spray
        .runs
        .iter()
        .filter(|(_, _, view, _)| view.is_none_or(|v| v == this_view))
        .filter_map(|(add, image, _, range)| images.get(*image).map(|t| (*add, device.create_bind_group(Some("spray_texture"), &layout, &BindGroupEntries::sequential((&t.texture_view, &t.sampler, depth.view()))), range.clone())))
        .collect();
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor { label: Some("spray"), color_attachments: &[Some(target.get_unsampled_color_attachment())], ..default() });
    crate::views::set_viewport(&mut pass, camera);
    pass.set_vertex_buffer(0, vertices.slice(..));
    pass.set_bind_group(0, &view_group, &[]);
    for (add, group, range) in &groups {
        pass.set_render_pipeline(if *add { additive } else { alpha });
        pass.set_bind_group(1, group, &[]);
        pass.draw(range.clone(), 0..1);
    }
}
