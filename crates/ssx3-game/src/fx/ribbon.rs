//! The riders' ribbons (`docs/code/effects.md`, *The board's wake*, *Boost
//! ribbons*, *The air ribbon*; [`ssx3_fx::wake`], [`ssx3_fx::boost`],
//! [`ssx3_fx::air_ribbon`]): each racer's effects stepped every tick from its
//! state and its bones as last posed, and drawn the way the renderer's strip
//! routines hand them to the GS: textured Gouraud strips from
//! `data/textures/effects.ssh`, MODULATEd by the vertex colour, depth tested
//! GREATER without writing Z, blended by the effect's ALPHA_1 mode, on the
//! game's layers 7 and 8: after the depth fog and the falling snow (layer 7's
//! kind 5 draws before its kind 3), the layer-7 strips before the sprites'
//! pass (`crate::fx::spray`: kind 4, which the draw records' sort puts last in
//! the layer's depth-sorted bucket at key 0, `render_sort_key`, the higher
//! kind's rank first) and the layer-8 ones (the air ribbon) after it, before
//! the light glow.

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use crate::mode::RaceApp;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    Extent3d, FragmentState, MultisampleState, PipelineCache, PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, SamplerBindingType, ShaderStages, ShaderType, SpecializedRenderPipeline, SpecializedRenderPipelines,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use ssx3_fx::air_ribbon::{self, AirRibbon};
use ssx3_fx::boost::{self, BoostRibbons};
use ssx3_fx::ghost::{self, Ghosts};
use ssx3_fx::ribbon::{Blend, Bones, Draw, Strip, TEXTURES, Vertex};
use ssx3_fx::wake::{self, Wake};
use std::collections::HashMap;
use std::ops::Range;

use crate::render::fog::FogPass;
use crate::render::glow::GlowPass;

pub struct RibbonPlugin;

impl Plugin for RibbonPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "ribbon.wgsl");
        app.init_race_resource::<Ribbons>()
            .init_race_resource::<EffectDraws>()
            .init_race_resource::<PressHolds>()
            .init_race_resource::<TickPoses>()
            .add_systems(First, (|mut d: ResMut<EffectDraws>| {
                    d.0.clear();
                    d.1.clear();
                }).in_set(crate::mode::RaceSystems))
            .add_systems(crate::world::RaceLoadEffects, load_art)
            .add_systems(PostUpdate, (depth_usages, record_follow, record_bones.after(bevy::transform::TransformSystems::Propagate)).in_set(crate::mode::RaceSystems))
            .add_systems(FixedPostUpdate, (record_tick_poses.before(crate::fx::trail::ground_colours).before(crate::fx::sparks::SparksStep), step_press_holds.before(crate::fx::trail::step_trails), step_ribbons.after(crate::fx::trail::step_trails)).run_if(crate::ride::riders_tick));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<ExtractedRibbons>()
            .init_gpu_resource::<SpecializedRenderPipelines<RibbonPipeline>>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                (
                    ribbon_pass::<7>.in_set(Core3dSystems::PostProcess).in_set(RibbonPass).after(FogPass).after(crate::fx::snow::SnowPass).before(GlowPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Ribbons)),
                    ribbon_pass::<8>.in_set(Core3dSystems::PostProcess).in_set(RibbonPass8).after(RibbonPass).after(crate::fx::spray::SprayPass).before(GlowPass).run_if(crate::render::passes::on(crate::render::passes::Pass::Ribbons)),
                ),
            );
    }
}

/// The effects' layer-7 strips' pass in the render schedule.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RibbonPass;

/// The layer-8 strips' pass (the air ribbon), after layer 7's sprites.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RibbonPass8;

/// Each racer's bones as the tick posed them and its effects (the boost and
/// air ribbons with what their draws read of the tick).
#[derive(Resource, Default)]
pub(crate) struct Ribbons {
    bones: Vec<Option<Bones>>,
    pub(crate) wakes: Vec<Wake>,
    boosts: Vec<(BoostRibbons, boost::Input)>,
    airs: Vec<(AirRibbon, air_ribbon::Input)>,
    /// The trick boost's board ghosts (`+0x9C0`).
    ghosts: Vec<Ghosts>,
    /// Each racer's model as this frame draws it less as its last tick
    /// left it (game cm): nothing with `motion = "tick"`; with `smooth`,
    /// the way back to its place between its last two ticks
    /// ([`record_follow`]).
    follow: Vec<Vec3>,
}

/// Other effects' strips for this pass, made each frame after the
/// transforms (the AI's anger, `crate::fx::anger`), and those for one view only
/// (the marker beam, `crate::fx::beam`: 0 the main view, 1 the second);
/// emptied as a frame starts.
#[derive(Resource, Default)]
pub(crate) struct EffectDraws(pub Vec<Draw>, pub Vec<(u8, Draw)>);

/// The effects' textures (`data/textures/effects.ssh`, the renderer's 56–63;
/// `particle.ssh`'s `exlm`, 23) with the GS's values: `strm` clamped both
/// ways (the only state it draws with), the others repeated (the app's
/// default sampler).
#[derive(Resource)]
struct RibbonArt(HashMap<u8, Handle<Image>>);

fn load_art(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>) {
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let Ok(data) = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/EFFECTS.SSH")) else { return };
    let decoded = ssx3_formats::ssh::decode_raw(&data).unwrap_or_default();
    let mut art = HashMap::new();
    // The marker beam's (`crate::fx::beam`) comes from the same file.
    for (index, name) in TEXTURES.into_iter().chain([ssx3_fx::beam::TEXTURE]) {
        let Some(k) = decoded.iter().position(|i| i.short_name == name) else { continue };
        let img = &decoded[k];
        let mut image = Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba.clone(), TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
        if name == "strm" {
            let mut s = ImageSamplerDescriptor::linear();
            s.set_address_mode(ImageAddressMode::ClampToEdge);
            image.sampler = ImageSampler::Descriptor(s);
        }
        art.insert(index, crate::mods::hd::add_effect(&mut images, image, || crate::mods::hd::texture_key("EFFECTS.SSH", k)));
    }
    let particle = ssx3_formats::data::read(extracted.join("DATA/TEXTURES/PARTICLE.SSH")).ok().and_then(|d| ssx3_formats::ssh::decode_raw(&d).ok()).unwrap_or_default();
    let (index, name) = ssx3_fx::anger::TEXTURE;
    if let Some(k) = particle.iter().position(|i| i.short_name == name) {
        let img = &particle[k];
        art.insert(index, crate::mods::hd::add_effect(&mut images, Image::new(Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 }, TextureDimension::D2, img.rgba.clone(), TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD), || crate::mods::hd::texture_key("PARTICLE.SSH", k)));
    }
    commands.insert_race_resource(RibbonArt(art));
}

/// A Bevy point in game space (cm, Z up).
fn game_point(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) * 100.0
}

/// A Bevy direction in game axes, unit length.
fn game_dir(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y).normalize_or_zero()
}

/// The bones the effects read, from each racer's drawn model: the hips and
/// hands (the joints the shadow keeps) and `board_childg` (the root's
/// transform times the board bone's model transform), in game space, kept
/// as offsets from the physics position the frame drew (the last two
/// ticks' blended by the overstep, as `crate::ride` places the model): for
/// a racer whose tick made no pose (a cinematic's actor in a race of the
/// `online` mod; the next tick reads them at its own position). The others'
/// come from the pose their tick made ([`record_tick_poses`]; an actor's
/// from its actor step, `crate::nis::actors_tick`), as the game's effects
/// read the matrices `rider_pose` left before phase 11.
fn record_bones(
    ride: Option<Res<crate::ride::Ride>>,
    blend: crate::display::Blend,
    poses: Res<TickPoses>,
    riders: Query<(&crate::render::shadow::ShadowCaster, &crate::rider::BoardPose, &crate::ride::RacerIndex, &GlobalTransform)>,
    globals: Query<&GlobalTransform>,
    mut ribbons: ResMut<Ribbons>,
) {
    let Some(ride) = ride else { return };
    let racers = &ride.race.racers;
    ribbons.bones.resize(racers.len(), None);
    for (caster, board, index, root) in &riders {
        let (Some(racer), Some(prev)) = (racers.get(index.0), ride.prev.get(index.0)) else { continue };
        let drawn = prev.pos.lerp(racer.board.pos, blend.alpha());
        if ribbons.bones.get(index.0).is_some_and(Option::is_some) && poses.get(index.0).is_some() {
            continue;
        }
        let joint = |j: Option<usize>| j.and_then(|j| caster.joints.get(j)).and_then(|&e| globals.get(e).ok()).map(|g| game_point(g.translation()));
        let (Some(left), Some(right), Some(hips)) = (joint(caster.bones[1]), joint(caster.bones[2]), joint(caster.bones[5])) else { continue };
        let feet = [3, 4].map(|k| joint(caster.bones[k]).map_or(Vec3::ZERO, |f| f - drawn));
        let (p, q) = board.child_model();
        let m = Mat4::from(root.affine()) * Mat4::from_rotation_translation(q, p);
        ribbons.bones[index.0] = Some(Bones {
            hips: hips - drawn,
            hands: [left - drawn, right - drawn],
            feet,
            board: game_point(m.w_axis.truncate()) - drawn,
            board_x: game_dir(m.x_axis.truncate()),
            board_z: game_dir(m.z_axis.truncate()),
            scale: racer.board.size(),
        });
    }
}

/// How far each racer's model is drawn from its last tick's place
/// (`crate::ride::pose`, the root's place blended by the frame's overstep;
/// 0 with `motion = "tick"`, and for a racer a cinematic drives). The
/// strips are made from the ticks' poses, the game's picture; between two
/// ticks the parts that the newest pose places are moved with the drawn
/// model ([`follow`]), so a ribbon starts at the board and hands as drawn
/// rather than up to a tick's travel ahead of them, over the board.
fn record_follow(ride: Option<Res<crate::ride::Ride>>, blend: crate::display::Blend, mut ribbons: ResMut<Ribbons>) {
    let Some(ride) = ride else { return };
    let n = ride.race.racers.len();
    ribbons.follow.resize(n, Vec3::ZERO);
    let alpha = blend.alpha();
    for k in 0..n {
        let acting = ride.cine.acting.get(k).is_some_and(Option::is_some);
        ribbons.follow[k] = if alpha >= 1.0 || acting { Vec3::ZERO } else { game_point(crate::ride::pose(&ride, k, alpha).0 - crate::ride::pose(&ride, k, 1.0).0) };
    }
}

/// Moves a draw's strips with its racer's drawn model: every vertex by `all`, and
/// each strip's first pair (its newest entry, the tick's pose) by `head`
/// more.
fn follow(strips: &mut [Strip], all: Vec3, head: Vec3) {
    if all == Vec3::ZERO && head == Vec3::ZERO {
        return;
    }
    for strip in strips {
        for (k, pair) in strip.iter_mut().enumerate() {
            let by = if k == 0 { all + head } else { all };
            for v in pair {
                v.pos += by;
            }
        }
    }
}

/// A racer's model as its tick posed it (`rider_pose`, before the effects'
/// phase 11: `ssx3_rider::pose::Bones`), in game space: each skeleton bone's
/// matrix and `board_childg`'s, their axes × the model's size (as the
/// game's bone tables keep them), their places in the world.
#[derive(Clone, Copy)]
pub(crate) struct TickPose {
    pub(crate) bones: [ssx3_fx::spray::Bone; ssx3_rider::pose::BONES],
    pub(crate) board: ssx3_fx::spray::Bone,
}

/// Every racer's [`TickPose`] (none for one a cinematic drives, whose model
/// its script's clip poses, nor before its first pose), with the skeleton's
/// bone names.
#[derive(Resource, Default)]
pub(crate) struct TickPoses {
    poses: Vec<Option<TickPose>>,
    names: Vec<String>,
    /// The pose of each racer a cinematic drives as its actor step made it
    /// this tick (`crate::nis::actors_tick`; none in a race of the `online`
    /// mod, whose actors' models aren't the tick's).
    acted: Vec<Option<TickPose>>,
}

impl TickPoses {
    /// Before the actors' tick: no actor posed yet.
    pub(crate) fn clear_acted(&mut self, n: usize) {
        self.acted.clear();
        self.acted.resize(n, None);
    }

    /// Racer `k`'s pose as its actor step made it: the rider's bones from
    /// the clip's `pose` (the hips its translation, the others their bind
    /// places, `rider`'s own model), `board`'s `board_childg`, all placed by
    /// the actor's model matrix `base` (Bevy space, the size in it), as the
    /// game's bone tables keep them. `joint` gives a joint's name and its
    /// local transform's translation.
    pub(crate) fn act<'a>(&mut self, k: usize, base: Mat4, rider: &crate::rider::Rider, pose: &crate::rider::Pose, board: &crate::rider::BoardPose, joint: impl Fn(Entity) -> Option<(&'a str, Vec3)>) {
        if self.names.is_empty() || k >= self.acted.len() {
            return;
        }
        let bone = |m: Mat4| -> ssx3_fx::spray::Bone { [game_point(m.x_axis.truncate()), game_point(m.y_axis.truncate()), game_point(m.z_axis.truncate()), game_point(m.w_axis.truncate())] };
        // The model's bones (`Skeleton::model`'s walk on the rider's joints).
        let mut model: Vec<Mat4> = Vec::with_capacity(rider.joints.len());
        let mut names: Vec<Option<&str>> = Vec::with_capacity(rider.joints.len());
        for (i, &e) in rider.joints.iter().enumerate() {
            let (name, bind) = joint(e).map_or((None, Vec3::ZERO), |(n, t)| (Some(n), t));
            let t = if i == 0 { pose.hips } else { bind };
            let r = pose.rotations.get(i).copied().unwrap_or(Quat::IDENTITY);
            let parent = rider.parents.get(i).copied().flatten().and_then(|p| model.get(p).copied()).unwrap_or(base);
            model.push(parent * Mat4::from_rotation_translation(r, t));
            names.push(name);
        }
        let (p, q) = board.child_model();
        let board = bone(base * Mat4::from_rotation_translation(q, p));
        let mut bones = [board; ssx3_rider::pose::BONES];
        for (slot, name) in bones.iter_mut().zip(&self.names) {
            if let Some(i) = names.iter().position(|n| n.is_some_and(|n| n.eq_ignore_ascii_case(name))) {
                *slot = bone(model[i]);
            }
        }
        self.acted[k] = Some(TickPose { bones, board });
    }

    pub(crate) fn get(&self, k: usize) -> Option<&TickPose> {
        self.poses.get(k).and_then(Option::as_ref)
    }

    /// The index of the skeleton's bone `name` (any case).
    pub(crate) fn index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n.eq_ignore_ascii_case(name))
    }

    /// Racer `k`'s bone `name`.
    pub(crate) fn bone(&self, k: usize, name: &str) -> Option<ssx3_fx::spray::Bone> {
        let i = self.index(name)?;
        self.get(k).and_then(|p| p.bones.get(i).copied())
    }
}

/// After the race's step: each racer's pose as the step left it. The
/// board's chatter raise (`Rider+0x31C` × the alignment along the board's
/// normal), which the drawn pose moves the board by, is added to
/// `board_childg` here (the riding's pose leaves it out).
fn record_tick_poses(ride: Option<Res<crate::ride::Ride>>, mut poses: ResMut<TickPoses>, mut ribbons: ResMut<Ribbons>) {
    let Some(ride) = ride else { return };
    if poses.names.is_empty()
        && let Some(sk) = ride.race.anims.as_ref().and_then(|l| l.skeleton.as_ref())
    {
        poses.names = sk.bones.iter().map(|b| b.name.clone()).collect();
    }
    let racers = &ride.race.racers;
    poses.poses.resize(racers.len(), None);
    for (k, racer) in racers.iter().enumerate() {
        let b = &racer.board;
        let acting = ride.cine.acting.get(k).is_some_and(Option::is_some);
        if acting {
            poses.poses[k] = poses.acted.get(k).copied().flatten();
            continue;
        }
        poses.poses[k] = b.posed.bones.map(|pb| {
            let size = b.size();
            let bone = |(at, q): (Vec3, Quat)| -> ssx3_fx::spray::Bone { [q * Vec3::X * size, q * Vec3::Y * size, q * Vec3::Z * size, b.pos + at] };
            let mut board = bone(pb.board_child);
            board[3] += b.ground.board_normal * (b.ground_mode.raise.max(0.0) * b.smooth.align.value);
            TickPose { bones: pb.bones.map(bone), board }
        });
    }
    // The ribbons' and the trails' bones, as offsets from the position.
    ribbons.bones.resize(racers.len(), None);
    let poses = &*poses;
    for (k, racer) in racers.iter().enumerate() {
        let Some(p) = poses.get(k) else { continue };
        let pos = racer.board.pos;
        let at = |name: &str| poses.index(name).map(|i| p.bones[i][3] - pos);
        let (Some(hips), Some(left), Some(right)) = (at("hips"), at("handleft"), at("handright")) else { continue };
        ribbons.bones[k] = Some(Bones {
            hips,
            hands: [left, right],
            feet: [at("footleft").unwrap_or(Vec3::ZERO), at("footright").unwrap_or(Vec3::ZERO)],
            board: p.board[3] - pos,
            board_x: p.board[0].normalize_or_zero(),
            board_z: p.board[2].normalize_or_zero(),
            scale: racer.board.size(),
        });
    }
}

/// Recorded bones at the tick's position.
fn placed(offsets: Bones, at: Vec3) -> Bones {
    Bones { hips: offsets.hips + at, hands: offsets.hands.map(|h| h + at), feet: offsets.feet.map(|f| f + at), board: offsets.board + at, ..offsets }
}

impl Ribbons {
    /// Racer `k`'s bones as the tick posed them, at the tick's position `at`
    /// (`crate::fx::trail` reads them too).
    pub(crate) fn bones_at(&self, k: usize, at: Vec3) -> Option<Bones> {
        self.bones.get(k).copied().flatten().map(|o| placed(o, at))
    }
}

/// Each racer's press hold (`Rider+0x274`) as the effects read it: the
/// press's own while it lasts; once it has gone, what was left of it eased
/// to 0 at 1/60 a tick (`state_press_leave` `0x12FE98` aims it there, and
/// `rider_smooth_values` `0x1211F8` steps it every tick), until the rider is
/// placed (`rider_place` `0x11D660` zeroes it).
#[derive(Resource, Default)]
pub(crate) struct PressHolds(Vec<f32>);

impl PressHolds {
    pub(crate) fn get(&self, k: usize) -> f32 {
        self.0.get(k).copied().unwrap_or(0.0)
    }
}

/// The holds after the race's step, before the effects' steps read them.
fn step_press_holds(ride: Option<Res<crate::ride::Ride>>, mut holds: ResMut<PressHolds>) {
    let Some(ride) = ride else { return };
    let racers = &ride.race.racers;
    holds.0.resize(racers.len(), 0.0);
    for (k, (racer, h)) in racers.iter().zip(&mut holds.0).enumerate() {
        *h = match &racer.tricks.press {
            Some(p) => p.hold.value,
            None if ride.last.reset.contains(&k) || ride.last.placed.contains(&k) => 0.0,
            None => ssx3_rider::lean::approach(*h, 0.0, 1.0 / 60.0),
        };
    }
}

/// The riders' tick phase 11: each racer's wake (`fx_wake_step`), after
/// its ground colour (phase 9, `crate::fx::trail`), its air ribbon
/// (`fx_air_streamer_step`) and its boost ribbons (`fx_boost_streamer_step`).
pub(crate) fn step_ribbons(ride: Option<Res<crate::ride::Ride>>, trails: Option<Res<crate::fx::trail::Trails>>, holds: Res<PressHolds>, mut ribbons: ResMut<Ribbons>, mut seen: Local<Vec<u32>>) {
    use ssx3_race::camera::Mode;
    let Some(ride) = ride else { return };
    let racers = &ride.race.racers;
    let ribbons = &mut *ribbons;
    if ribbons.wakes.len() != racers.len() {
        ribbons.wakes = racers.iter().map(|r| Wake::new(r.board.human)).collect();
        ribbons.boosts = racers.iter().map(|r| (BoostRibbons::new(r.board.human), boost::Input::default())).collect();
        ribbons.airs = racers.iter().map(|r| (AirRibbon::new(r.board.human), air_ribbon::Input::default())).collect();
        ribbons.ghosts = vec![Ghosts::default(); racers.len()];
    }
    // A machine reset (`machine_reset`): the wake (`fx_wake_reset`), the
    // boost ribbons (`0x2E6368`), the trick glow (`fx_trick_glow_reset`)
    // and the air ribbon (`0x2EF3C8`), a player's (`C+0x870` ≥ 0) or an AI
    // rider's.
    for k in crate::ride::machine_resets(&ride, &mut seen) {
        let Some(r) = racers.get(k) else { continue };
        let human = r.board.human;
        ribbons.wakes[k] = Wake::new(human);
        ribbons.boosts[k].0 = BoostRibbons::new(human);
        ribbons.ghosts[k] = Ghosts::default();
        ribbons.airs[k].0 = AirRibbon::new(human);
    }
    for (k, racer) in racers.iter().enumerate() {
        let b = &racer.board;
        let Some(bones) = ribbons.bones.get(k).copied().flatten().map(|o| placed(o, b.pos)) else { continue };
        let colour = trails.as_ref().and_then(|t| t.colours.get(k)).map_or([1.0; 4], |c| c.0);
        // A rider a cinematic drives (`rider_reset_for_run` `0x123640`):
        // physics mode 3 (neither on the ground nor in the air), the
        // smoothed values cleared, the boost off (`rider_boost(…, 0, 0)`),
        // its velocity, normal, ground side and point its interface's
        // (`rider_actor_step`, `rider_interface_probe`).
        let driven = crate::nis::driven(&ride, k);
        let acted = ride.cine.acting.get(k).and_then(Option::as_ref);
        let (ground, air) = match driven {
            Some(_) => (false, false),
            None => (b.physics_mode() == Mode::Ground, b.physics_mode() == Mode::Air),
        };
        let (vel, normal, side, point) = driven.map_or((b.vel, b.normal, b.ground.side, b.ground.point), |i| (i.velocity, i.normal, i.side, i.point));
        let smoothed = |v: f32| if driven.is_some() { 0.0 } else { v };
        let input = wake::Input {
            ground,
            velocity: vel,
            normal,
            lean: smoothed(b.smooth.lean.value),
            brake: smoothed(b.smooth.brake.value),
            pitch: smoothed(b.smooth.pitch.value),
            hold: holds.get(k),
            stance: b.stance(),
            surface: driven.map_or(b.ground.surface, |i| i.surface),
            ground_side: side,
            bones,
            colour,
        };
        ribbons.wakes[k].step(&input);
        // The tick the race has just stepped (`game_tick` during it).
        let input = air_ribbon::Input { air, even: (ride.race.tick - 1).rem_euclid(2) == 0, velocity: vel, trick_boost: b.boosts.trick_boost, bones };
        let (ribbon, last) = &mut ribbons.airs[k];
        ribbon.step(&input);
        *last = input;
        // The trick boost's outline (`fx_trick_glow_step`, its machine
        // `+0xD30` part in `crate::render::rider_light`).
        ribbons.ghosts[k].step(&ghost::Input { trick_boost: b.boosts.trick_boost, air, board: bones.board, board_x: bones.board_x, board_z: bones.board_z });
        let press = racer.tricks.press.as_ref();
        let input = boost::Input {
            air,
            boost: if driven.is_some() { 0.0 } else { b.boosts.boost },
            speed_boost: b.boosts.speed_boost,
            level: racer.tricks.level,
            velocity: vel,
            // The frame's X (`Rider+0x1A0`): its forward × its up; an
            // actor's root and frame its step's.
            side: acted.map_or(b.frame_forward().cross(b.up), |a| {
                let (forward, _, up) = a.axes();
                forward.cross(up)
            }),
            pos: acted.map_or(b.pos, |a| a.pos),
            normal,
            ground: point,
            press: b.press != 0,
            press_anim: press.map_or(0, |p| p.anim),
            stance: b.stance(),
            bones,
        };
        let (ribbon, last) = &mut ribbons.boosts[k];
        ribbon.step(&input);
        *last = input;
    }
}

/// The passes read the scene's depth for their test.
fn depth_usages(mut cameras: Query<&mut Camera3d>) {
    for mut camera in &mut cameras {
        if camera.depth_texture_usages.0 & TextureUsages::TEXTURE_BINDING.bits() == 0 {
            camera.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
        }
    }
}

/// A vertex as the ribbon program takes it: place (Bevy metres), (S, T),
/// the colour (the GS's 0–255, 128 as 1.0).
type RibbonVertex = [f32; 9];

/// A record: texture, blend and depth test ([`Draw::gequal`]), triangles,
/// view (none: every view), layer.
type RibbonRecord = (u8, (Blend, bool), Range<u32>, Option<u8>, u8);

/// This frame's ribbons as triangle lists, one range per draw record.
#[derive(Resource, Default)]
struct ExtractedRibbons {
    vertices: Vec<RibbonVertex>,
    /// Each record's texture, blend and test, triangles, the view it is for (none:
    /// every view) and its layer.
    draws: Vec<RibbonRecord>,
    textures: HashMap<u8, AssetId<Image>>,
}

/// A strip as triangles (the GS's strip: a₀ b₀ a₁, b₀ a₁ b₁, …).
fn triangles(strip: &Strip, out: &mut Vec<RibbonVertex>) {
    let vertex = |v: &Vertex| -> RibbonVertex {
        let at = crate::world::to_bevy(v.pos.to_array());
        let c = v.rgba.map(f32::from);
        [at.x, at.y, at.z, v.st[0], v.st[1], c[0], c[1], c[2], c[3]]
    };
    for pair in strip.windows(2) {
        let ([a0, b0], [a1, b1]) = (&pair[0], &pair[1]);
        out.extend_from_slice(&[vertex(a0), vertex(b0), vertex(a1), vertex(b0), vertex(a1), vertex(b1)]);
    }
}

/// The draw list's order for these records (`render_sort_key`): by layer,
/// then (one kind, one bucket each) the higher texture first; records of
/// one state and texture keep the order they were made in: the effects'
/// draw in the riders' manager's order (the wakes, the air ribbons, the
/// boost ribbons), every rider for each.
fn extract(ribbons: Extract<Res<Ribbons>>, more: Extract<Res<EffectDraws>>, art: Extract<Option<Res<RibbonArt>>>, mut out: ResMut<ExtractedRibbons>) {
    out.vertices.clear();
    out.draws.clear();
    out.textures = art.as_ref().map(|a| a.0.iter().map(|(&k, h)| (k, h.id())).collect()).unwrap_or_default();
    // Between ticks (`motion = "smooth"`), what the newest pose placed
    // follows the drawn model (`record_follow`): the wake's and the board
    // ribbon's newest section; the hands' and the air ribbons, which the
    // draw places by the hips' 0.7 at its own time, all of them by 0.7 of
    // the way and their newest by the rest; the ghosts' outlines (the last
    // three ticks' board) whole.
    let at = |k: usize| ribbons.follow.get(k).copied().unwrap_or(Vec3::ZERO);
    let mut draws: Vec<(Option<u8>, Draw)> = Vec::new();
    for (k, w) in ribbons.wakes.iter().enumerate() {
        if let Some(mut d) = w.draw() {
            follow(&mut d.strips, Vec3::ZERO, at(k));
            draws.push((None, d));
        }
    }
    for (k, (r, input)) in ribbons.airs.iter().enumerate() {
        if let Some(mut d) = r.draw(input) {
            follow(&mut d.strips, at(k) * 0.7, at(k) * 0.3);
            draws.push((None, d));
        }
    }
    for (k, (r, input)) in ribbons.boosts.iter().enumerate() {
        if let Some(mut d) = r.draw(input) {
            let hands = d.strips.len() - usize::from(r.board_drawn());
            follow(&mut d.strips[..hands], at(k) * 0.7, at(k) * 0.3);
            follow(&mut d.strips[hands..], Vec3::ZERO, at(k));
            draws.push((None, d));
        }
    }
    for (k, g) in ribbons.ghosts.iter().enumerate() {
        if let Some(mut d) = g.draw() {
            follow(&mut d.strips, at(k), Vec3::ZERO);
            draws.push((None, d));
        }
    }
    draws.extend(more.0.iter().cloned().map(|d| (None, d)));
    draws.extend(more.1.iter().map(|(v, d)| (Some(*v), d.clone())));
    draws.sort_by_key(|(_, d)| (d.layer, std::cmp::Reverse(d.texture)));
    for (view, d) in draws {
        let start = out.vertices.len() as u32;
        for s in &d.strips {
            triangles(s, &mut out.vertices);
        }
        let end = out.vertices.len() as u32;
        match out.draws.last_mut() {
            Some((t, b, r, v, l)) if *t == d.texture && *b == (d.blend, d.gequal) && r.end == start && *v == view && *l == d.layer => r.end = end,
            _ => out.draws.push((d.texture, (d.blend, d.gequal), start..end, view, d.layer)),
        }
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

#[derive(Resource)]
struct RibbonPipeline {
    view_layout: BindGroupLayoutDescriptor,
    texture_layout: BindGroupLayoutDescriptor,
    texture_layout_msaa: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>) {
    let textures = |depth| BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering), depth));
    commands.insert_resource(RibbonPipeline {
        view_layout: BindGroupLayoutDescriptor::new("ribbon_view_layout", &BindGroupLayoutEntries::single(ShaderStages::VERTEX, uniform_buffer_sized(false, Some(Mat4::min_size())))),
        texture_layout: BindGroupLayoutDescriptor::new("ribbon_texture_layout", &textures(texture_depth_2d())),
        texture_layout_msaa: BindGroupLayoutDescriptor::new("ribbon_texture_layout_msaa", &textures(texture_depth_2d_multisampled())),
        shader: load_embedded_asset!(asset_server.as_ref(), "ribbon.wgsl"),
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct RibbonKey {
    format: TextureFormat,
    /// The depth texture's samples (the pass draws into the resolved frame).
    samples: u32,
    blend: Blend,
    /// [`Draw::gequal`].
    gequal: bool,
}

impl SpecializedRenderPipeline for RibbonPipeline {
    type Key = RibbonKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        // Mode 5, (Cs − Cd) × As + Cd; mode 7, Cs × As + Cd (the shader
        // gives Cs × As); the frame's alpha kept.
        let keep = BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add };
        let (color, add) = match key.blend {
            Blend::Alpha => (BlendComponent { src_factor: BlendFactor::SrcAlpha, dst_factor: BlendFactor::OneMinusSrcAlpha, operation: BlendOperation::Add }, false),
            Blend::Add => (BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add }, true),
        };
        let (texture_layout, mut shader_defs): (_, Vec<ShaderDefVal>) =
            if key.samples > 1 { (self.texture_layout_msaa.clone(), vec!["MULTISAMPLED".into()]) } else { (self.texture_layout.clone(), Vec::new()) };
        if add {
            shader_defs.push("ADD".into());
        }
        if key.gequal {
            shader_defs.push("GEQUAL".into());
        }
        RenderPipelineDescriptor {
            label: Some("ribbon_pipeline".into()),
            layout: vec![self.view_layout.clone(), texture_layout],
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: std::mem::size_of::<RibbonVertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: vec![
                        VertexAttribute { format: VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        VertexAttribute { format: VertexFormat::Float32x2, offset: 12, shader_location: 1 },
                        VertexAttribute { format: VertexFormat::Float32x4, offset: 20, shader_location: 2 },
                    ],
                }],
                shader_defs: shader_defs.clone(),
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                entry_point: Some("fragment".into()),
                shader_defs,
                targets: vec![Some(ColorTargetState { format: key.format, blend: Some(BlendState { color, alpha: keep }), write_mask: ColorWrites::ALL })],
            }),
            primitive: PrimitiveState { cull_mode: None, ..default() },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            ..default()
        }
    }
}

#[derive(Component)]
struct RibbonPipelines([CachedRenderPipelineId; 4]);

fn prepare_pipelines(mut commands: Commands, pipeline_cache: Res<PipelineCache>, mut pipelines: ResMut<SpecializedRenderPipelines<RibbonPipeline>>, pipeline: Res<RibbonPipeline>, views: Query<(Entity, &ExtractedView, &Msaa), With<Camera3d>>) {
    for (entity, view, msaa) in &views {
        let ids = [(Blend::Alpha, false), (Blend::Add, false), (Blend::Alpha, true), (Blend::Add, true)]
            .map(|(blend, gequal)| pipelines.specialize(&pipeline_cache, &pipeline, RibbonKey { format: view.target_format, samples: msaa.samples(), blend, gequal }));
        commands.entity(entity).insert(RibbonPipelines(ids));
    }
}

/// What the pass reads of a view.
type RibbonView = (&'static ExtractedView, &'static ViewTarget, &'static ViewDepthTexture, &'static RibbonPipelines, &'static Msaa, Option<&'static bevy::render::camera::ExtractedCamera>, Has<crate::views::SecondView>);

/// The records of `LAYER` (7 or 8).
#[allow(clippy::too_many_arguments)]
fn ribbon_pass<const LAYER: u8>(view: ViewQuery<RibbonView>, ribbons: Res<ExtractedRibbons>, ribbon_pipeline: Res<RibbonPipeline>, pipeline_cache: Res<PipelineCache>, images: Res<RenderAssets<GpuImage>>, queue: Res<bevy::render::renderer::RenderQueue>, mut kept: ResMut<crate::render::pass_buffers::PassBuffers>, mut ctx: RenderContext) {
    if ribbons.vertices.is_empty() || !ribbons.draws.iter().any(|d| d.4 == LAYER) {
        return;
    }
    let at = (view.entity(), u32::from(LAYER));
    let (extracted, target, depth, ids, msaa, camera, second) = view.into_inner();
    let this_view = u8::from(second);
    let Some(states) = ids.0.iter().map(|&id| pipeline_cache.get_render_pipeline(id)).collect::<Option<Vec<_>>>() else { return };
    let clip_from_world = extracted.clip_from_world.unwrap_or_else(|| extracted.clip_from_view * extracted.world_from_view.to_matrix().inverse());
    let device = ctx.render_device().clone();
    let view_buffer = kept.write(&device, &queue, at, "ribbon_view", BufferUsages::UNIFORM, &bytes(&clip_from_world.to_cols_array()), true);
    let vertices = kept.write(&device, &queue, at, "ribbon_vertices", BufferUsages::VERTEX, &bytes(ribbons.vertices.as_flattened()), false);
    let view_group = kept.group(at, "ribbon_view", &view_buffer, || device.create_bind_group(Some("ribbon_view"), &pipeline_cache.get_bind_group_layout(&ribbon_pipeline.view_layout), &BindGroupEntries::single(view_buffer.as_entire_binding())));
    let layout = pipeline_cache.get_bind_group_layout(if msaa.samples() > 1 { &ribbon_pipeline.texture_layout_msaa } else { &ribbon_pipeline.texture_layout });
    let groups: Vec<_> = ribbons
        .draws
        .iter()
        .filter(|(.., view, layer)| *layer == LAYER && view.is_none_or(|v| v == this_view))
        .map(|(texture, blend, range, ..)| {
            let image = ribbons.textures.get(texture).and_then(|id| images.get(*id));
            let group = image.map(|t| device.create_bind_group(Some("ribbon_texture"), &layout, &BindGroupEntries::sequential((&t.texture_view, &t.sampler, depth.view()))));
            (group, *blend, range.clone())
        })
        .collect();
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor { label: Some("ribbons"), color_attachments: &[Some(target.get_unsampled_color_attachment())], ..default() });
    crate::views::set_viewport(&mut pass, camera);
    pass.set_vertex_buffer(0, vertices.slice(..));
    pass.set_bind_group(0, &view_group, &[]);
    for (group, blend, range) in &groups {
        let Some(group) = group else { continue };
        let (blend, gequal) = *blend;
        pass.set_render_pipeline(states[usize::from(blend == Blend::Add) + 2 * usize::from(gequal)]);
        pass.set_bind_group(1, group, &[]);
        pass.draw(range.clone(), 0..1);
    }
}
