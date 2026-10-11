//! The front end's 3D rider views on screen (`ssx3_hud::rider_view`;
//! `docs/code/frontend.md`, *The 3D rider view*): each view's model in its
//! outfit (`crate::rider`'s loading, without the race's anim bank), its
//! anim controller on `fe.afl` (the anims by id through the executable's
//! tables, `ssx3_hud::rider_view::AnimTable`, each clip found by its name's
//! hash), lit by the character's light set in `irr.dat` and the rim lobe
//! toward its hips (`rider_view_draw` `0x19EEC0`), placed as the screen
//! poses it (`rider_view_pose` `0x19F308`) and seen by the front end's
//! camera. Each view is drawn by a camera of its own into a picture laid
//! into the UI at its layer (21, or the view's `+0xC2C`), under that
//! layer's items: `femodule_draw` draws the views into layer 21 before
//! `ui_engine_draw` (stand-in: `docs/deviations.md`, *The front end*).

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use ssx3_formats::rider::afl;
use ssx3_hud::rider_view::{self as rv, AnimCmd};
use ssx3_ride::anim::{Clips, Motion};

use crate::gs::RiderMaterial;
use crate::rider::{BoardPose, Rider, RiderMaterials};

/// Each view's own render layer (the terrain's views take 21 and 22).
const LAYERS: [usize; 2] = [11, 12];

/// The picture each view is drawn into: 4:3, as the UI's 640 × 480 that
/// it is laid over (stretched with it).
const PICTURE: UVec2 = UVec2::new(1280, 960);

/// The step an `anim_controller_tick(1, …)` gives clips of update kinds
/// 0–2: the step × 0.016666668 (gp−0x7F44).
const STEP: f32 = 0.016_666_668;

/// One view's model, anims and drawing.
struct Slot {
    /// The character and dressing its model was spawned for.
    character: i32,
    dressed: u32,
    root: Option<Entity>,
    board: Option<Entity>,
    board_materials: Vec<Handle<RiderMaterial>>,
    /// Its controller's layer 2 and the anim id playing (its end
    /// behaviour run once at its end).
    clips: Clips,
    playing: Option<u16>,
    ended: bool,
    camera: Entity,
    picture: Entity,
}

#[derive(Resource)]
pub struct RiderViews {
    slots: Vec<Slot>,
    bank: Vec<u8>,
    table: rv::AnimTable,
    irr: Option<ssx3_formats::irradiance::Irradiance>,
}

/// A view's picture in the UI.
#[derive(Component)]
struct ViewPicture;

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

fn setup(commands: &mut Commands, images: &mut Assets<Image>, root: &std::path::Path) -> RiderViews {
    let slots = (0..2)
        .map(|k| {
            let image = images.add(Image::new_target_texture(PICTURE.x, PICTURE.y, TextureFormat::Rgba8UnormSrgb, None));
            let camera = commands
                .spawn((
                    Camera3d::default(),
                    crate::gs::gs_compositing(),
                    Camera { is_active: false, order: -2 + k as isize, clear_color: ClearColorConfig::Custom(Color::NONE), ..default() },
                    RenderTarget::from(image.clone()),
                    Projection::custom(crate::projection::Clipped { fov: crate::views::vertical_fov(rv::FOV, 1), aspect_ratio: 4.0 / 3.0, near: rv::NEAR / 100.0, far: rv::FAR / 100.0, scale: [1.0; 2] }),
                    Tonemapping::None,
                    Transform::default(),
                    RenderLayers::layer(LAYERS[k]),
                ))
                .id();
            let picture = commands.spawn((Sprite { image, custom_size: Some(Vec2::new(640.0, 480.0)), ..default() }, Transform::default(), Visibility::Hidden, ViewPicture)).id();
            Slot { character: -1, dressed: 0, root: None, board: None, board_materials: Vec::new(), clips: empty_clips(), playing: None, ended: false, camera, picture }
        })
        .collect();
    let exe = std::fs::read(root.join("SLES_516.97")).ok().and_then(|d| ssx3_formats::elf::Image::parse(&d).ok());
    let table = exe.as_ref().and_then(rv::AnimTable::read).unwrap_or_default();
    let bank = std::fs::read(root.join("DATA/CHAR/ANM.BIG/data/char/fe.afl")).unwrap_or_default();
    // The light sets (`femodule_load`'s `irradiance_load(0x5041F8)`).
    let irr = std::fs::read(root.join("DATA/WORLDS/IRR.DAT")).ok().and_then(|d| ssx3_formats::irradiance::Irradiance::parse(&d).ok());
    if table.names.is_empty() || bank.is_empty() || irr.is_none() {
        warn!("the rider views: the anim tables, fe.afl or irr.dat missing");
    }
    RiderViews { slots, bank, table, irr }
}

/// An anim id's clip in `fe.afl` for a character (its style's variant,
/// the index's name's hash among the bank's clips).
fn clip_of(table: &rv::AnimTable, bank: &afl::Bank, id: u16, character: i32) -> Option<usize> {
    let name = table.clip_name(id, rv::style(character))?;
    let hash = ssx3_formats::lui::name_hash(name);
    bank.clips.iter().position(|c| c.hash == hash)
}

/// `anim_play_id(−1, …)` on a slot: the record's blend, looping for update
/// kind 2; alone on an emptied track at its full weight at once (the
/// records here have no fade-in).
fn play(slot: &mut Slot, table: &rv::AnimTable, bank: &afl::Bank, id: u16, character: i32) {
    let (Some(clip), Some(rec)) = (clip_of(table, bank, id, character), table.record(id)) else {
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
fn end(slot: &mut Slot, table: &rv::AnimTable, bank: &afl::Bank, character: i32) {
    let Some(id) = slot.playing else { return };
    if slot.ended || slot.clips.current.looping || slot.clips.empty {
        return;
    }
    let length = ssx3_ride::anim::clip_length(bank, slot.clips.current.clip);
    if slot.clips.current.time < length {
        return;
    }
    slot.ended = true;
    match table.record(id).map(|r| r.end) {
        Some(10) => play(slot, table, bank, rv::GEAR, character),
        Some(5) => play(slot, table, bank, rv::IDLE, character),
        _ => {}
    }
}

/// A mesh not yet on a render layer.
type Unlayered = (With<Mesh3d>, Without<RenderLayers>);

/// After the front end's tick and draw: each view's model kept as the
/// views ask (a character swapped in, dressed again), its anims played
/// and stepped, posed and placed; the camera aimed; the light set; the
/// pictures laid in.
#[allow(clippy::too_many_arguments)]
pub fn update(
    mut commands: Commands,
    fe: Option<ResMut<crate::frontend::Fe>>,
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
    unlayered: Query<(Entity, &ChildOf), Unlayered>,
) {
    let Some(mut fe) = fe else { return };
    let fe = &mut *fe;
    let Some(mut views) = views else {
        let v = setup(&mut commands, &mut images, &fe.root);
        commands.insert_resource(v);
        return;
    };
    let RiderViews { slots, bank, table, irr } = &mut *views;
    let Ok(bank) = afl::parse(bank) else { return };
    // The meshes spawned last frame put on their view's layer.
    for (e, parent) in &unlayered {
        if let Some(k) = slots.iter().position(|s| s.root == Some(parent.parent()) || s.board == Some(parent.parent())) {
            commands.entity(e).insert(RenderLayers::layer(LAYERS[k]));
        }
    }
    for (k, slot) in slots.iter_mut().enumerate() {
        let player = k as u8;
        let v = fe.fe.views().views[k].clone();
        // A character swapped in (`0x19E998`), or dressed again
        // (`0x19FC18`): the model rebuilt from its record's outfit.
        let fresh = (0..10).contains(&v.character) && !v.loaded;
        if fresh || slot.character != v.character || slot.dressed != v.dressed {
            for e in [slot.root.take(), slot.board.take()].into_iter().flatten() {
                commands.entity(e).despawn();
            }
            slot.board_materials.clear();
            slot.character = v.character;
            slot.dressed = v.dressed;
            if let Some(name) = usize::try_from(v.character).ok().and_then(|c| crate::frontend::RIDERS.get(c)) {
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
            if fresh {
                slot.clips = empty_clips();
                slot.playing = None;
                fe.fe.view_loaded(player);
            }
        }
        let v = fe.fe.views().views[k].clone();
        // The controller's asks, then its steps.
        let (cmds, steps) = fe.fe.take_view_anims(player);
        for c in cmds {
            match c {
                AnimCmd::Reset => {
                    slot.clips = empty_clips();
                    slot.playing = None;
                }
                AnimCmd::Play(id) => play(slot, table, &bank, id, v.character),
            }
        }
        for _ in 0..steps {
            slot.clips.step(&bank, STEP, 1.0, &ssx3_ride::anim::Inputs::default());
            end(slot, table, &bank, v.character);
        }
        // Drawn while shown, posed and not swapping (`rider_views_draw`,
        // `rider_view_draw`), with the screens.
        let drawn = fe.ui_drawn && v.shown && v.posed && v.swap_at < 0 && slot.root.is_some() && fe.fe.views().camera.target.is_some();
        let show = if drawn { Visibility::Inherited } else { Visibility::Hidden };
        for e in [slot.root, slot.board, Some(slot.picture)].into_iter().flatten() {
            if let Ok(mut vis) = visibility.get_mut(e) {
                vis.set_if_neq(show);
            }
        }
        if let Ok(mut c) = cameras.get_mut(slot.camera)
            && c.is_active != drawn
        {
            c.is_active = drawn;
        }
        if !drawn {
            continue;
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
        // The camera (`cam_object_look_at`): from the eye at the point,
        // Z up, its fov the horizontal half angle.
        let cam = fe.fe.views().camera;
        if let (Some(at), Ok(mut t)) = (cam.target, transforms.get_mut(slot.camera)) {
            *t = Transform::from_translation(crate::world::to_bevy(cam.eye)).looking_at(crate::world::to_bevy(at), Vec3::Y);
        }
        // The light: the character's set (`lightset_add_scaled` × 1, white)
        // and the rim lobe toward the hips (`lightset_add_rotated` × 1),
        // seen from the eye, for the model and its board alike.
        if let Some(irr) = irr.as_ref() {
            let mut set = irr.get(irr.find(rv::light_set(v.character, v.trick_focus))).cloned().unwrap_or_else(crate::rider_light::neutral);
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
        // The picture under its layer's items.
        let layer = if v.layer >= 0 { v.layer } else { 21 };
        if let Ok(mut t) = transforms.get_mut(slot.picture) {
            t.translation = Vec3::new(0.0, 0.0, layer as f32 - 1e-3);
        }
    }
}

/// The front end left: the views' models, cameras and pictures taken down.
pub fn leave(mut commands: Commands, views: Option<Res<RiderViews>>) {
    let Some(views) = views else { return };
    for s in &views.slots {
        for e in [s.root, s.board, Some(s.camera), Some(s.picture)].into_iter().flatten() {
            commands.entity(e).despawn();
        }
    }
    commands.remove_resource::<RiderViews>();
}
