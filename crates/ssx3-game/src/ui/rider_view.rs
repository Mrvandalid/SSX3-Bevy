//! The front end's 3D rider views on screen (`ssx3_hud::rider_view`;
//! `docs/code/frontend.md`, *The 3D rider view*): each view's model in its
//! outfit (`crate::rider`'s loading, without the race's anim bank), its
//! anim controller on `fe.afl` (the anims by id through the executable's
//! tables, `ssx3_hud::rider_view::AnimTable`, each clip found by its name's
//! hash), lit by the character's light set in `irr.dat` and the rim lobe
//! toward its hips (`rider_view_draw` `0x19EEC0`), placed as the screen
//! poses it (`rider_view_pose` `0x19F308`) and seen by the front end's
//! camera. `femodule_draw` draws the views into the frame in layer 21's
//! bucket (or the view's `+0xC2C`) before `ui_engine_draw`, and each
//! view's attached emitters (`fx_attached_emitters_new_fe`: no rider, so
//! no velocity and the normal up) after its model in the next layer's
//! (`fx_attached_emitters_draw` `0x2F1DB0`: the view's layer + 1, 22 by
//! default). Here the cameras draw in that order into the one frame: the
//! front end's 2D camera for the layers below the bucket, the views'
//! camera ([`ViewCamera`]), a 2D camera for the bucket's layer, the
//! emitters' camera (the spray's pass, `crate::fx::spray::MoreSprites`, tested
//! against the views' depth) and a 2D camera for the layers above
//! (`crate::ui::frontend`'s `fit`, by [`ViewBucket`]), so the riders' blended
//! parts blend with what is under them as the GS's do.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::ClearColorConfig;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use ssx3_formats::rider::afl;
use ssx3_fx::attached::{self, Emitters};
use ssx3_fx::spray::Bone;
use ssx3_hud::rider_view::{self as rv, AnimCmd};
use ssx3_rider::anim::{Clips, Motion};

use crate::render::gs::RiderMaterial;
use crate::rider::{BoardPose, Rider, RiderMaterials};

/// Each view's render layer (the terrain's views take 21 and 22); the
/// views' camera sees both, as the game's one frame holds both.
const LAYERS: [usize; 2] = [11, 12];

/// The views' camera's order: after the front end's 2D camera under the
/// bucket (0), before the one for the bucket's layer (`ORDER + 1`); the
/// emitters' after that (`ORDER + 2`), before the one over the rest
/// (`ORDER + 3`; `crate::ui::frontend`).
pub const ORDER: isize = 1;

/// The emitters' camera's render layer: nothing on it, the camera draws
/// the spray pass's sprites alone.
const EMITTERS_LAYER: usize = 13;

/// The emitters' sprites' entry in `crate::fx::spray::MoreSprites`.
const SPRITES: &str = "fe_views";

/// The views' camera: the front end's view, drawing into the frame.
#[derive(Component)]
pub struct ViewCamera;

/// The UI layer whose bucket the views drawn this frame go into (the
/// lowest of theirs; `None` when none is drawn): the front end's 2D
/// cameras split there.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq)]
pub struct ViewBucket(pub Option<i32>);

/// The step an `anim_controller_tick(1, …)` gives clips of update kinds
/// 0–2: the step × 0.016666668 (gp−0x7F44).
const STEP: f32 = 0.016_666_668;

/// One view's model, anims and drawing.
struct Slot {
    /// The load and dressing its model was spawned for.
    built: u32,
    dressed: u32,
    root: Option<Entity>,
    board: Option<Entity>,
    board_materials: Vec<Handle<RiderMaterial>>,
    /// Its controller's layer 2 and the anim id playing (its end
    /// behaviour run once at its end).
    clips: Clips,
    playing: Option<u16>,
    ended: bool,
    /// Its attached emitters (`+0xC70`, `fx_attached_emitters_new_fe`, made
    /// with each load) and whether the outfit's are to be synced (`+0xC74`
    /// marked: at the load and as the view is dressed again).
    emitters: Emitters,
    sync: bool,
    /// The emitters' body slots' joints ([`attached::BONES`], 0–21), found
    /// by name once the model is in.
    slot_joints: Option<[Option<Entity>; 22]>,
}

#[derive(Resource)]
pub struct RiderViews {
    slots: Vec<Slot>,
    bank: Vec<u8>,
    table: rv::AnimTable,
    irr: Option<ssx3_formats::irradiance::Irradiance>,
    /// The outfit items' emitters (bytes 0x11–0x13, `BOLTPS2.DAT`).
    bolt: Option<ssx3_formats::rider::bolt::Bolt>,
    /// The views' camera and the emitters'.
    cameras: [Entity; 2],
}

/// A controller with nothing on its track (`anim_controller_reset`).
fn empty_clips() -> Clips {
    let mut c = Clips::default();
    c.empty = true;
    c
}

/// The game's axes (cm, Z up) to Bevy's (m, Y up), as a matrix.
fn axes() -> Mat4 {
    Mat4::from_cols(Vec4::new(0.01, 0.0, 0.0, 0.0), Vec4::new(0.0, 0.0, -0.01, 0.0), Vec4::new(0.0, 0.01, 0.0, 0.0), Vec4::W)
}

fn place(p: &rv::Place) -> Mat4 {
    let [x, y, z, w] = p.1;
    Mat4::from_rotation_translation(Quat::from_xyzw(x, y, z, w).normalize(), Vec3::from(p.0))
}

/// Bevy's space back to the game's (cm, Z up).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) * 100.0
}

fn setup(commands: &mut Commands, root: &std::path::Path) -> RiderViews {
    // The views' camera, then the emitters' over the views' layer's
    // items: its depth the views' (one per target: loaded, not cleared),
    // which the spray's pass tests the emitters against.
    let camera = |commands: &mut Commands, emitters: bool| {
        let mut cam3d = Camera3d::default();
        cam3d.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
        if emitters {
            cam3d.depth_load_op = bevy::camera::Camera3dDepthLoadOp::Load;
        }
        let mut e = commands.spawn((
            cam3d,
            ViewCamera,
            crate::render::gs::gs_compositing(),
            Camera { is_active: false, order: if emitters { ORDER + 2 } else { ORDER }, clear_color: ClearColorConfig::None, ..default() },
            Projection::custom(crate::render::projection::Clipped { fov: crate::views::vertical_fov(rv::FOV, 1), aspect_ratio: 4.0 / 3.0, near: rv::NEAR / 100.0, far: rv::FAR / 100.0, scale: [1.0; 2], pixel_aspect: 1.0 }),
            Tonemapping::None,
            Transform::default(),
        ));
        if emitters {
            e.insert(RenderLayers::layer(EMITTERS_LAYER));
        } else {
            e.insert((RenderLayers::from_layers(&LAYERS), crate::fx::spray::NoSprites));
        }
        e.id()
    };
    let cameras = [camera(commands, false), camera(commands, true)];
    let slots = (0..2)
        .map(|_| Slot { built: 0, dressed: 0, root: None, board: None, board_materials: Vec::new(), clips: empty_clips(), playing: None, ended: false, emitters: Emitters::new(), sync: false, slot_joints: None })
        .collect();
    let exe = ssx3_formats::data::read(root.join("SLES_516.97")).ok().and_then(|d| ssx3_formats::elf::Image::parse(&d).ok());
    let table = exe.as_ref().and_then(rv::AnimTable::read).unwrap_or_default();
    let bank = ssx3_formats::data::read(root.join("DATA/CHAR/ANM.BIG/data/char/fe.afl")).map(|d| d.to_vec()).unwrap_or_default();
    // The light sets (`femodule_load`'s `irradiance_load(0x5041F8)`).
    let irr = ssx3_formats::data::read(root.join("DATA/WORLDS/IRR.DAT")).ok().and_then(|d| ssx3_formats::irradiance::Irradiance::parse(&d).ok());
    let bolt = ssx3_formats::data::read(root.join("DATA/CHAR/BOLTPS2.DAT")).ok().and_then(|d| ssx3_formats::rider::bolt::parse(&d).ok());
    if table.names.is_empty() || bank.is_empty() || irr.is_none() {
        warn!("the rider views: the anim tables, fe.afl or irr.dat missing");
    }
    RiderViews { slots, bank, table, irr, bolt, cameras }
}

/// An anim id's clip in `fe.afl` for a character (its style's variant,
/// the index's name's hash among the bank's clips).
fn clip_of(table: &rv::AnimTable, bank: &afl::Bank, id: u16, character: i32, rand: &mut ssx3_rider::rand::Rand) -> Option<usize> {
    let name = table.clip_name(id, rv::style(character), || rand.draw())?;
    let hash = ssx3_formats::lui::name_hash(name);
    bank.clips.iter().position(|c| c.hash == hash)
}

/// `anim_play_id(−1, …)` on a slot: the record's blend, looping for update
/// kind 2; alone on an emptied track at its full weight at once (the
/// records here have no fade-in).
fn play(slot: &mut Slot, table: &rv::AnimTable, bank: &afl::Bank, id: u16, character: i32, rand: &mut ssx3_rider::rand::Rand) {
    let (Some(clip), Some(rec)) = (clip_of(table, bank, id, character, rand), table.record(id)) else {
        warn!("the rider views: no clip for anim {id:#x}");
        return;
    };
    slot.clips.start_anim(Motion::Clip { clip, looping: rec.update == 2 }, rec.blend, Some(id));
    slot.playing = Some(id);
    slot.ended = false;
}

/// The end behaviours a view's anims have (`rider_anim_end` `0x103918`,
/// the controller's owner the view): 10 crossfades to 0x1B2 (the select's
/// anim back to the gear cycle), 5 to 0x1B4 (the uber tricks' back to the
/// idle, the owner object being set).
fn end(slot: &mut Slot, table: &rv::AnimTable, bank: &afl::Bank, character: i32, rand: &mut ssx3_rider::rand::Rand) {
    let Some(id) = slot.playing else { return };
    if slot.ended || slot.clips.current.looping || slot.clips.empty {
        return;
    }
    let length = ssx3_rider::anim::clip_length(bank, slot.clips.current.clip);
    if slot.clips.current.time < length {
        return;
    }
    slot.ended = true;
    match table.record(id).map(|r| r.end) {
        Some(10) => play(slot, table, bank, rv::GEAR, character, rand),
        Some(5) => play(slot, table, bank, rv::IDLE, character, rand),
        _ => {}
    }
}

/// The emitters' input of a view (`fx_attached_emitters_new_fe`'s: no
/// rider, so no velocity and the normal up; the model at scale 1): its
/// body slots' bones as last posed (unit axes), the board's slots on the
/// board's `board_childg`.
fn emitter_input(joints: &[Option<Entity>; 22], board: Option<Entity>, globals: &Query<&GlobalTransform>) -> Option<attached::Input> {
    let board = crate::fx::spray::unit(crate::fx::spray::bone(globals.get(board?).ok()?, Quat::IDENTITY, Vec3::ZERO));
    let hips = joints[5].and_then(|e| globals.get(e).ok()).map_or(board[3], |g| crate::fx::spray::game(g.translation()) * 100.0);
    let bones: [Bone; 26] = std::array::from_fn(|k| match joints.get(k).copied().flatten().and_then(|e| globals.get(e).ok()) {
        Some(g) => crate::fx::spray::unit(crate::fx::spray::bone(g, Quat::IDENTITY, Vec3::ZERO)),
        None if k < 22 => [board[0], board[1], board[2], hips],
        None => board,
    });
    Some(attached::Input { velocity: Vec3::ZERO, normal: Vec3::Z, bones, scale: Vec3::ONE })
}

/// The worn items' emitters (`fx_outfit_emitters_sync`: the record's worn
/// items, `0x14D998`; a model dressed without a record's outfit wears the
/// character's defaults).
fn worn_emitters(bolt: Option<&ssx3_formats::rider::bolt::Bolt>, character: i32, outfit: &[i16]) -> Vec<(i8, [i8; 2])> {
    let (Some(bolt), Ok(c)) = (bolt, u8::try_from(character)) else { return Vec::new() };
    let ids: Vec<i16> = if outfit.is_empty() { bolt.defaults_of(c).collect() } else { outfit.to_vec() };
    ids.iter().filter_map(|&id| bolt.item(c, id)).map(|i| (i.emitter, i.emitter_bones)).collect()
}

/// A mesh not yet on a render layer.
type Unlayered = (With<Mesh3d>, Without<RenderLayers>);

/// The effects' state the views' emitters share with the race's: the
/// effects' generator, `rand_clock`, and the spray pass's sprites; and the
/// bucket the views go into.
type Effects<'w> = (ResMut<'w, crate::fx::trail::Trails>, ResMut<'w, crate::rand_clock::RandClock>, ResMut<'w, crate::fx::spray::MoreSprites>, ResMut<'w, ViewBucket>);

/// After the front end's tick and draw: each view's model kept as the
/// views ask (a character swapped in, dressed again), its anims played
/// and stepped with its emitters, posed and placed; the camera aimed; the
/// light set; the bucket the views go into.
#[allow(clippy::too_many_arguments)]
pub fn update(
    mut commands: Commands,
    fe: Option<ResMut<crate::ui::frontend::Fe>>,
    views: Option<ResMut<RiderViews>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<RiderMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut bindposes: ResMut<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    riders: Query<(&Rider, &RiderMaterials)>,
    mut transforms: Query<&mut Transform>,
    mut visibility: Query<&mut Visibility>,
    mut cameras: Query<&mut Camera>,
    globals: Query<&GlobalTransform>,
    names: Query<&Name>,
    unlayered: Query<(Entity, &ChildOf), Unlayered>,
    (mut trails, mut clock, mut sprites, mut bucket): Effects,
) {
    let Some(mut fe) = fe else { return };
    let fe = &mut *fe;
    let Some(mut views) = views else {
        let v = setup(&mut commands, &fe.root);
        commands.insert_resource(v);
        return;
    };
    let RiderViews { slots, bank, table, irr, bolt, cameras: views_cameras } = &mut *views;
    let views_cameras = *views_cameras;
    let Ok(bank) = afl::parse(bank) else { return };
    // The meshes spawned last frame put on their view's layer.
    for (e, parent) in &unlayered {
        if let Some(k) = slots.iter().position(|s| s.root == Some(parent.parent()) || s.board == Some(parent.parent())) {
            commands.entity(e).insert(RenderLayers::layer(LAYERS[k]));
        }
    }
    let mut drawn_layers: Vec<i32> = Vec::new();
    let mut fe_sprites = Vec::new();
    for (k, slot) in slots.iter_mut().enumerate() {
        let player = k as u8;
        let v = fe.fe.views().views[k].clone();
        // A character swapped in (`rider_view_load` `0x19E998`), or dressed
        // again (`0x19FC18`): the model rebuilt from its record's outfit
        // (the views' steps say when it may be drawn).
        if slot.built != v.built || slot.dressed != v.dressed {
            for e in [slot.root.take(), slot.board.take()].into_iter().flatten() {
                commands.entity(e).despawn();
            }
            slot.board_materials.clear();
            slot.slot_joints = None;
            // A load makes the emitters anew (`0x2F15B8`, the board flag
            // cleared); a load or a dressing marks the outfit's for the
            // sync (`rider_view_dress_slots`).
            if slot.built != v.built {
                slot.emitters = Emitters::new();
            }
            slot.sync = true;
            slot.built = v.built;
            slot.dressed = v.dressed;
            if let Some(name) = usize::try_from(v.character).ok().and_then(|c| crate::ui::frontend::RIDERS.get(c)) {
                let worn = (!v.outfit.is_empty()).then_some(v.outfit.as_slice());
                match crate::rider::spawn_model(&mut commands, &mut meshes, &mut materials, &mut images, &mut bindposes, &fe.root, name, worn, Vec3::ZERO, Vec3::Z, false) {
                    Ok((root, _)) => {
                        commands.entity(root).insert(Visibility::Hidden);
                        slot.root = Some(root);
                    }
                    Err(e) => warn!("the rider views: {name}: {e}"),
                }
                if let Ok(pieces) = crate::rider::board(&mut meshes, &mut materials, &mut images, &fe.root, name, worn) {
                    slot.board_materials = pieces.iter().map(|p| p.1.clone()).collect();
                    let board = commands
                        .spawn((Transform::default(), Visibility::Hidden))
                        .with_children(|c| {
                            for (mesh, material) in pieces {
                                c.spawn((Mesh3d(mesh), MeshMaterial3d(material), bevy::camera::visibility::NoFrustumCulling));
                            }
                        })
                        .id();
                    slot.board = Some(board);
                }
            }
        }
        let v = fe.fe.views().views[k].clone();
        if slot.slot_joints.is_none()
            && let Some((rider, _)) = slot.root.and_then(|r| riders.get(r).ok())
        {
            let named = |name: &str| rider.joints.iter().copied().find(|&e| names.get(e).is_ok_and(|n| n.as_str().eq_ignore_ascii_case(name)));
            slot.slot_joints = Some(std::array::from_fn(|i| named(attached::BONES[i])));
        }
        // The controller's asks, then its steps; each step of the view's
        // tick (`rider_view_tick`) the attached emitters' step after the
        // pose, then the outfit's (`fx_outfit_emitters_step`: the sync
        // while marked).
        let (cmds, steps) = fe.fe.take_view_anims(player);
        for c in cmds {
            match c {
                AnimCmd::Reset => {
                    slot.clips = empty_clips();
                    slot.playing = None;
                }
                AnimCmd::Play(id) => play(slot, table, &bank, id, v.character, &mut fe.rand),
            }
        }
        let input = slot.slot_joints.as_ref().and_then(|j| emitter_input(j, slot.board, &globals));
        for _ in 0..steps {
            slot.clips.step(&bank, STEP, 1.0, &ssx3_rider::anim::Inputs::default());
            end(slot, table, &bank, v.character, &mut fe.rand);
            if let Some(input) = &input {
                slot.emitters.step(input, &mut trails.rand, &mut clock.0);
            }
            if slot.sync {
                slot.emitters.wear(&worn_emitters(bolt.as_ref(), v.character, &v.outfit), &mut clock.0);
                slot.sync = false;
            }
        }
        // Drawn while shown, posed and not swapping (`rider_views_draw`,
        // `rider_view_draw`), with the screens.
        let drawn = fe.ui_drawn && v.shown && v.posed && v.swap_at < 0 && slot.root.is_some() && fe.fe.views().camera.target.is_some();
        let show = if drawn { Visibility::Inherited } else { Visibility::Hidden };
        for e in [slot.root, slot.board].into_iter().flatten() {
            if let Ok(mut vis) = visibility.get_mut(e) {
                vis.set_if_neq(show);
            }
        }
        if !drawn {
            continue;
        }
        drawn_layers.push(if v.layer >= 0 { v.layer } else { 21 });
        // The emitters while the view is shown (`+0xCC8`), routine 162's
        // bound of 64 pixels.
        for (texture, additive, particles) in slot.emitters.particles() {
            fe_sprites.extend(particles.iter().map(|p| crate::fx::spray::Sprite::particle(p, texture, 64.0, additive)));
        }
        let Some(root) = slot.root else { continue };
        let Ok((rider, mats)) = riders.get(root) else { continue };
        // `rider_view_pose`: the anim's pose, the root bones by the view's
        // places; without the preview the board bones at rest (`0x4FEB30`,
        // `0x4FEC20`: no offset, no turn) under the board's own place, with
        // it the anim's board on the rider's place.
        let pose = crate::rider::pose_layer2(&bank, rider, &slot.clips, &mut transforms);
        let rider_m = axes() * place(&v.rider);
        if let Ok(mut t) = transforms.get_mut(root) {
            *t = Transform::from_matrix(rider_m);
        }
        let board_m = match (v.preview, pose) {
            (true, Some(p)) => rider_m * p.board_matrix(&rider.board_bind),
            _ => {
                let rest = BoardPose { root: (Vec3::ZERO, Quat::IDENTITY), child: (Vec3::ZERO, Quat::IDENTITY) };
                axes() * place(&v.board) * rest.board_matrix(&rider.board_bind)
            }
        };
        if let Some(b) = slot.board
            && let Ok(mut t) = transforms.get_mut(b)
        {
            *t = Transform::from_matrix(board_m);
        }
        // The light: the character's set (`lightset_add_scaled` × 1, white)
        // and the rim lobe toward the hips (`lightset_add_rotated` × 1),
        // seen from the eye, for the model and its board alike.
        let cam = fe.fe.views().camera;
        if let Some(irr) = irr.as_ref() {
            let mut set = irr.get(irr.find(rv::light_set(v.character, v.trick_focus))).cloned().unwrap_or_else(crate::render::rider_light::neutral);
            let hips = rider.flap_bones[2].and_then(|i| rider.joints.get(i)).and_then(|&j| globals.get(j).ok()).map(|g| game(g.translation()));
            if let Some(hips) = hips {
                ssx3_fx::light::add_rim(&mut set, Vec3::from(cam.eye), hips, 1.0);
            }
            for h in mats.0.iter().chain(&slot.board_materials) {
                if let Some(mut m) = materials.get_mut(h) {
                    m.set_light(&set);
                }
            }
        }
    }
    // The camera (`cam_object_look_at`): from the eye at the point, Z up,
    // its fov the horizontal half angle; on while a view is drawn.
    let any = !drawn_layers.is_empty();
    let cam = fe.fe.views().camera;
    for camera in views_cameras {
        if let Ok(mut c) = cameras.get_mut(camera)
            && c.is_active != any
        {
            c.is_active = any;
        }
        if any
            && let (Some(at), Ok(mut t)) = (cam.target, transforms.get_mut(camera))
        {
            *t = Transform::from_translation(crate::world::to_bevy(cam.eye)).looking_at(crate::world::to_bevy(at), Vec3::Y);
        }
    }
    let split = drawn_layers.iter().copied().min();
    if bucket.0 != split {
        bucket.0 = split;
    }
    if fe_sprites.is_empty() {
        sprites.0.remove(SPRITES);
    } else {
        sprites.0.insert(SPRITES, fe_sprites);
    }
}

/// The front end left: the views' models and camera taken down, their
/// sprites gone from the spray's pass.
pub fn leave(mut commands: Commands, views: Option<Res<RiderViews>>, mut sprites: ResMut<crate::fx::spray::MoreSprites>, mut bucket: ResMut<ViewBucket>) {
    bucket.0 = None;
    sprites.0.remove(SPRITES);
    let Some(views) = views else { return };
    for s in &views.slots {
        for e in [s.root, s.board].into_iter().flatten() {
            commands.entity(e).despawn();
        }
    }
    for e in views.cameras {
        commands.entity(e).despawn();
    }
    commands.remove_resource::<RiderViews>();
}
