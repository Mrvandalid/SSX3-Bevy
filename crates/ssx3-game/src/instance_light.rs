//! The lit world instances' light sets (`ssx3_fx::instance_light`;
//! `docs/code/effects.md`, the real-time lights): each frame, every lit
//! instance drawn (instance flag 0x4000) asks `rtl_instance_lights`
//! (`0x2F5128`) for its set, which is built again when the instance is new to
//! the 32 records or, following its moves (entry flag 0x1000), has moved more
//! than 10 cm: its base set (`crate::world::lit_set`) with the four strongest
//! lights near it. Its materials, its own, take the set (`ModelMaterial`,
//! the kind-3 program's light routine 279).

use bevy::prelude::*;
use ssx3_formats::irradiance::LightSet;
use ssx3_fx::instance_light::InstanceLights;

use crate::gs::ModelMaterial;

/// Where an instance is lit from (`rtl_instance_lights`): its own place
/// (`+0x40`), or, once it has a world object (`+0x0C`), its model object 0's
/// (`instance_object_matrix` `0x34F9A0`).
pub enum Object0 {
    /// Object 0's origin in the instance's space (a model drawn whole).
    Placed(Vec3),
    /// Object 0's entity (a model whose objects move on their own).
    Entity(Entity),
}

/// A lit instance (on its root entity), drawn with materials of its own.
#[derive(Component)]
pub struct LitInstance {
    /// Its location and instance id (`+0x78`).
    id: (u8, u32),
    /// Its entry's flag 0x1000: lit again when it has moved
    /// (`rtl_instance_lights`'s third argument, `0x2F4E70`).
    follows: bool,
    object0: Object0,
    /// Its meshes (found the first time it is looked at).
    meshes: Vec<Entity>,
    /// The set its materials hold.
    shown: Option<LightSet>,
}

impl LitInstance {
    pub fn new(id: (u8, u32), follows: bool, object0: Object0) -> Self {
        LitInstance { id, follows, object0, meshes: Vec::new(), shown: None }
    }
}

/// `rtl`'s records and the frame count they're stamped with (the main
/// loop's `[gp+0x2AF4]+0x18`).
#[derive(Default)]
pub struct Records {
    rtl: InstanceLights<(u8, u32)>,
    frame: u32,
}

/// Bevy (metres, Y up) to game space (cm, Z up).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) * 100.0
}

/// Each lit instance drawn this frame (a mesh of it in view) asks for its
/// set, in no order of the game's (which only matters with more than 32
/// drawn); a set that changed goes to its materials.
#[allow(clippy::too_many_arguments)]
pub fn light_instances(
    lighting: Option<Res<crate::rider_light::Lighting>>,
    painters: Option<Res<crate::fog::Painters>>,
    scripts: Option<Res<crate::world::WorldScripts>>,
    mut records: Local<Records>,
    mut instances: Query<(Entity, &mut LitInstance, &GlobalTransform)>,
    children: Query<&Children>,
    seen: Query<&ViewVisibility>,
    globals: Query<&GlobalTransform>,
    meshes: Query<&MeshMaterial3d<ModelMaterial>>,
    mut materials: ResMut<Assets<ModelMaterial>>,
) {
    let Some(lighting) = lighting else { return };
    let Records { rtl, frame } = &mut *records;
    *frame = frame.wrapping_add(1);
    for (e, mut inst, root) in &mut instances {
        if inst.meshes.is_empty() {
            inst.meshes = children.iter_descendants(e).filter(|&d| meshes.contains(d)).collect();
        }
        if !inst.meshes.iter().any(|&d| seen.get(d).is_ok_and(|v| v.get())) {
            continue;
        }
        let (location, id) = inst.id;
        let has_object = scripts.as_ref().and_then(|s| s.scripts.runtimes.get(&location)).is_some_and(|rt| rt.objects.contains_key(&id));
        let at = match (&inst.object0, has_object) {
            (_, false) => root.translation(),
            (Object0::Placed(p), true) => root.transform_point(*p),
            (Object0::Entity(o), true) => globals.get(*o).map_or(root.translation(), GlobalTransform::translation),
        };
        let base = |p: Vec3| {
            let painter = painters.as_ref().and_then(|ps| ps.0.get(&location));
            let k = crate::world::lit_set(painter, &lighting.irr, p.x, p.y, lighting.default);
            lighting.irr.get(k).copied().unwrap_or_else(ssx3_fx::light::clear)
        };
        let (set, built) = rtl.light(inst.id, *frame, game(at), inst.follows, &lighting.lights, base);
        if !built || inst.shown.as_ref() == Some(set) {
            continue;
        }
        inst.shown = Some(*set);
        for &d in &inst.meshes {
            if let Ok(m) = meshes.get(d)
                && let Some(mut m) = materials.get_mut(&m.0)
            {
                m.set_light(set);
            }
        }
    }
}
