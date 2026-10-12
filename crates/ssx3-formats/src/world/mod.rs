//! The mountain: `WORLDS/BAM.BIG` holds one world as `bam.ssb` (streamed
//! content), `bam.psm` / `bam.phm` (patch and model tables) and `bam.sdb`
//! (stream index). Spec: `docs/formats/world.md`.

pub mod aip;
pub mod camtrig;
pub mod collision;
pub mod halo;
pub mod light;
pub mod mesh;
pub mod model;
pub mod names;
pub mod nis;
pub mod painter;
pub mod particle;
pub mod patch;
pub mod radar;
pub mod script;
pub mod sdb;
pub mod sections;
pub mod sndtrig;
pub mod ssb;
pub mod spline;
pub mod texture;
pub mod vis;

use std::collections::{HashMap, HashSet};

use crate::Result;

/// The parts of `bam.ssb` the viewer needs, each kept once: later groups
/// repeat blocks (same kind, track and id) for streaming.
#[derive(Default)]
pub struct World {
    /// `(location, patch)`.
    pub patches: Vec<(u8, patch::Patch)>,
    /// `(location, resource id, spline)`.
    pub splines: Vec<(u8, u32, spline::Spline)>,
    /// `(location, block id, paths)`: race lines and AI lines.
    pub paths: Vec<(u8, u32, aip::Paths)>,
    /// `(location, instance)`.
    pub instances: Vec<(u8, model::Instance)>,
    /// `(location, camera triggers)`.
    pub camera_triggers: Vec<(u8, camtrig::Triggers)>,
    /// `(location, sound triggers)`: the volumes and impact sounds (kind 13).
    pub sound_triggers: Vec<(u8, sndtrig::SoundTriggers)>,
    /// `(location, world scripts)` (`docs/code/scripts.md`).
    pub scripts: Vec<(u8, script::Scripts)>,
    /// `(location, NIS table)`: the cinematics' places (kind 18).
    pub nis_tables: Vec<(u8, nis::Marks)>,
    /// `(location, WorldPainter)`: the settings' 2D maps (kind 15).
    pub painters: Vec<(u8, painter::Painter)>,
    /// `(location, radar)`: the line the HUD's progress bar measures along
    /// (kind 21).
    pub radars: Vec<(u8, radar::Radar)>,
    /// `(location, light)`: the lights (kind 6).
    pub lights: Vec<(u8, light::Light)>,
    /// `(location, halo)`: the light glows' points (kind 7).
    pub halos: Vec<(u8, halo::Halo)>,
    /// `(location, particle instance)`: the light points (kind 5), and
    /// their models by `(location, index)` (kind 4).
    pub particle_instances: Vec<(u8, particle::Instance)>,
    pub particle_models: HashMap<(u8, u32), particle::Model>,
    /// `(location, curtain)`: the occluders (kind 11).
    pub vis_curtains: Vec<(u8, vis::Curtain)>,
    /// Models and material texture ids by `(location, id)`.
    pub models: HashMap<model::ObjectId, model::Model>,
    pub materials: HashMap<model::ObjectId, i16>,
    /// Material flags ([`model::material_flag`]) by material id.
    pub material_flags: HashMap<model::ObjectId, u16>,
    /// The materials' second textures, the environment map's ([`model::material_second_texture`]).
    pub material_env: HashMap<model::ObjectId, i16>,
    /// Collision meshes by `(location, id)`, kept for every location like models.
    pub collision: HashMap<model::ObjectId, collision::Collision>,
    /// Models that failed to parse, with the reason.
    pub model_errors: Vec<(model::ObjectId, String)>,
    /// Texture blocks by resource id, still encoded (decode with [`texture::decode`]).
    pub textures: HashMap<u32, Vec<u8>>,
    pub lightmaps: HashMap<u32, Vec<u8>>,
    /// The slides' precomputed paths (kind 22, one per location that has
    /// avalanches or debris; `docs/code/scripts.md`, *Slides*), still raw:
    /// their layout follows the location's slide groups.
    pub avalanche: HashMap<u8, Vec<u8>>,
}

impl World {
    /// A location's WorldPainter, if its block is there.
    pub fn painter(&self, location: u8) -> Option<&painter::Painter> {
        self.painters.iter().find(|(l, _)| *l == location).map(|(_, p)| p)
    }

    /// Parses a whole `.ssb`. `keep` filters locations (the block header's track byte).
    pub fn load(ssb: &[u8], keep: impl Fn(u8) -> bool) -> Result<Self> {
        let mut w = World::default();
        let mut seen = HashSet::new();
        for group in ssb::groups(ssb)? {
            for b in ssb::blocks(&group)? {
                if !seen.insert((b.kind, b.track, b.rid)) {
                    continue;
                }
                match b.kind {
                    ssb::kind::PATCHES if keep(b.track) => w.patches.push((b.track, patch::parse(b.data)?)),
                    ssb::kind::SPLINES if keep(b.track) => w.splines.push((b.track, b.rid, spline::parse(b.data)?)),
                    ssb::kind::AI_PATHS if keep(b.track) => w.paths.push((b.track, b.rid, aip::parse(b.data)?)),
                    ssb::kind::INSTANCES if keep(b.track) => w.instances.push((b.track, model::parse_instance(b.data)?)),
                    ssb::kind::CAMERA_TRIGGERS if keep(b.track) => w.camera_triggers.push((b.track, camtrig::parse(b.data)?)),
                    ssb::kind::SOUND_TRIGGERS if keep(b.track) => w.sound_triggers.push((b.track, sndtrig::parse(b.data)?)),
                    ssb::kind::SCRIPTS if keep(b.track) => w.scripts.push((b.track, script::parse(b.data)?)),
                    ssb::kind::RADAR if keep(b.track) => w.radars.push((b.track, radar::parse(b.data)?)),
                    ssb::kind::LIGHTING if keep(b.track) => w.lights.push((b.track, light::parse(b.data)?)),
                    ssb::kind::HALOS if keep(b.track) => w.halos.push((b.track, halo::parse(b.data)?)),
                    ssb::kind::PARTICLE_INSTANCES if keep(b.track) => w.particle_instances.push((b.track, particle::parse_instance(b.data)?)),
                    ssb::kind::PARTICLE_MODELS => {
                        w.particle_models.insert((b.track, b.rid), particle::parse_model(b.data)?);
                    }
                    ssb::kind::VIS_CURTAINS if keep(b.track) => w.vis_curtains.push((b.track, vis::parse(b.data)?)),
                    ssb::kind::NIS_TABLE if keep(b.track) => w.nis_tables.push((b.track, nis::parse(b.data)?)),
                    // Every location's: the camera and effects ask the one
                    // their rider is in.
                    ssb::kind::WORLD_PAINTER => w.painters.push((b.track, painter::parse(b.data)?)),
                    // Models and materials are kept for every location: instances may refer across.
                    ssb::kind::MODELS => match model::parse_model(b.data) {
                        Ok(m) => {
                            w.models.insert((b.track, b.rid), m);
                        }
                        Err(e) => w.model_errors.push(((b.track, b.rid), e.to_string())),
                    },
                    ssb::kind::MATERIALS => {
                        w.materials.insert((b.track, b.rid), model::material_texture(b.data)?);
                        w.material_flags.insert((b.track, b.rid), model::material_flags(b.data)?);
                        w.material_env.insert((b.track, b.rid), model::material_second_texture(b.data)?);
                    }
                    ssb::kind::COLLISION => {
                        w.collision.insert((b.track, b.rid), collision::parse(b.data)?);
                    }
                    ssb::kind::TEXTURES => {
                        w.textures.insert(b.rid, b.data.to_vec());
                    }
                    ssb::kind::LIGHTMAPS => {
                        w.lightmaps.insert(b.rid, b.data.to_vec());
                    }
                    ssb::kind::AVALANCHE if keep(b.track) && !b.data.is_empty() => {
                        w.avalanche.insert(b.track, b.data.to_vec());
                    }
                    _ => {}
                }
            }
        }
        Ok(w)
    }
}

/// The world's files, read straight from the disc image.
pub struct Files {
    pub ssb: Vec<u8>,
    pub psm: Vec<u8>,
    pub phm: Vec<u8>,
}

impl Files {
    /// Reads `bam.ssb`, `bam.psm` and `bam.phm` out of `DATA/WORLDS/BAM.BIG` on the ISO.
    pub fn from_iso(iso_path: &std::path::Path) -> Result<Self> {
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(iso_path)?))?;
        let e = iso.find("DATA/WORLDS/BAM.BIG")?.ok_or_else(|| crate::bad("iso", "no DATA/WORLDS/BAM.BIG"))?;
        let first = iso.read_range(&e, 0, 16)?;
        let header = iso.read_range(&e, 0, crate::big::header_len(&first)?)?;
        let members = crate::big::parse_index(&header)?.members;
        let mut read = |ext: &str| -> Result<Vec<u8>> {
            let m = members.iter().find(|m| m.name.ends_with(ext)).ok_or_else(|| crate::bad("big", format!("no {ext} in BAM.BIG")))?;
            iso.read_range(&e, m.offset.into(), m.size as usize)
        };
        Ok(Files { ssb: read(".ssb")?, psm: read(".psm")?, phm: read(".phm")? })
    }
}

#[cfg(test)]
mod tests {
    /// Every model parses, every instance names an existing model, and every
    /// model's materials exist.
    #[test]
    fn retail_models_resolve() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let files = super::Files::from_iso(&path).unwrap();
        let w = super::World::load(&files.ssb, |_| true).unwrap();
        assert!(w.model_errors.is_empty(), "{} models failed, e.g. {:?}", w.model_errors.len(), &w.model_errors[..w.model_errors.len().min(3)]);
        let missing = w.instances.iter().filter(|(_, i)| !w.models.contains_key(&i.model)).count();
        assert_eq!(missing, 0, "instances with no model");
        let no_material = w.models.values().flat_map(|m| &m.materials).filter(|id| !w.materials.contains_key(id)).count();
        assert_eq!(no_material, 0, "material references with no material");
        let triangles: usize = w.models.values().flat_map(|m| &m.objects).flat_map(|o| &o.meshes).map(|m| m.indices.len() / 3).sum();
        assert!(triangles > 100_000, "{triangles}");

        // Every collision block names its instance, and its hull lies inside
        // that instance's model (model space, 50 cm slack).
        let names = super::names::Names::parse(&files.psm, &files.phm).unwrap();
        let owners = super::names::collision_instances(&names);
        assert_eq!(owners.len(), w.collision.len());
        let instances: std::collections::HashMap<_, _> = w.instances.iter().map(|(_, i)| (i.id, i)).collect();
        let (mut hulls, mut inside) = (0, 0);
        for (cid, c) in &w.collision {
            let model = &w.models[&instances[&owners[cid]].model];
            let points = || model.objects.iter().flat_map(|o| &o.meshes).flat_map(|m| &m.positions);
            let lo: [f32; 3] = std::array::from_fn(|k| points().map(|p| p[k]).fold(f32::MAX, f32::min) - 50.0);
            let hi: [f32; 3] = std::array::from_fn(|k| points().map(|p| p[k]).fold(f32::MIN, f32::max) + 50.0);
            if c.meshes.iter().all(|m| m.vertices.is_empty()) {
                continue;
            }
            hulls += 1;
            inside += usize::from(c.meshes.iter().flat_map(|m| &m.vertices).all(|v| (0..3).all(|k| v[k] >= lo[k] && v[k] <= hi[k])));
        }
        assert!(inside * 1000 >= hulls * 999, "{inside} of {hulls} hulls inside their models");

        // Camera triggers: twenty locations, 49 on location 8; only six
        // are live in play (mode bit 1), the rest in replays.
        use super::camtrig::Action;
        assert_eq!(w.camera_triggers.len(), 20);
        assert!(w.camera_triggers.iter().all(|(_, t)| t.version == 7 && t.triggers.iter().all(|x| x.id < t.next_id)));
        assert_eq!(w.camera_triggers.iter().find(|(l, _)| *l == 8).map(|(_, t)| t.triggers.len()), Some(49));
        let play: Vec<_> = w.camera_triggers.iter().flat_map(|(l, t)| t.triggers.iter().filter(|x| x.modes & 2 != 0).map(move |x| (*l, x))).collect();
        assert_eq!(play.len(), 6);
        assert!(play.iter().all(|(_, x)| matches!(x.enter, Action::Switch { .. })));
        let bounds = w.camera_triggers.iter().flat_map(|(_, t)| &t.triggers).filter(|x| matches!(x.enter, Action::Bound(_))).count();
        assert_eq!(bounds, 692);

        // Scripts: one block per location. Location 8 has 238 scripts and
        // five startup scripts; its cable car (instance 1592) has event
        // record 134: event 1 script 69, event 4 script 70.
        assert_eq!(w.scripts.len(), 49);
        let s8 = &w.scripts.iter().find(|(l, _)| *l == 8).unwrap().1;
        assert_eq!((s8.scripts.len(), s8.startup.as_slice(), s8.instance_events.len()), (238, &[0, 1, 3, 20, 26][..], 3052));
        assert_eq!(s8.instance_events[1592], Some(134));
        assert_eq!(s8.events[134], [None, Some(69), None, None, Some(70), None]);
        assert!(w.scripts.iter().flat_map(|(_, s)| &s.scripts).all(|x| x.instructions().all(|(_, w, _)| w & 0xFF < 0x2B)));
        // Instance entries: a part per model object everywhere; kind 1
        // names a collision block with a mesh per object that has geometry (the cable car's,
        // block (8, 0x17), shared with the other car), kind 2 none (a sign
        // that breaks when touched: its own mesh, touch only).
        use super::script::Part;
        let scripts: std::collections::HashMap<_, _> = w.scripts.iter().map(|(l, s)| (*l, s)).collect();
        let (mut checked, mut kind1, mut kind3, mut without) = (0, 0, 0, std::collections::BTreeMap::new());
        for (l, inst) in &w.instances {
            let s = scripts[l];
            let Some(&e) = s.instance_entry.get(inst.id.1 as usize) else {
                *without.entry(*l).or_insert(0) += 1;
                continue;
            };
            let e = &s.entries[e as usize];
            let model = &w.models[&inst.model];
            assert_eq!(e.parts.len(), model.objects.len(), "instance {:?}", inst.id);
            if e.kind == 1 {
                let c = &w.collision[&e.collision.unwrap()];
                let drawn = model.objects.iter().filter(|o| !o.meshes.is_empty()).count();
                assert_eq!(c.meshes.len(), drawn, "instance {:?}", inst.id);
                kind1 += 1;
            }
            // Kind 3 likewise names a block with a sphere tree per object
            // that has geometry.
            if e.kind == 3 {
                let c = &w.collision[&e.collision.unwrap()];
                let drawn = model.objects.iter().filter(|o| !o.meshes.is_empty()).count();
                assert_eq!((c.kind, c.trees.len()), (3, drawn), "instance {:?}", inst.id);
                kind3 += 1;
            }
            checked += 1;
        }
        // Five locations have one instance more than their script block lists.
        assert!(checked > 41_000 && kind1 > 20_000 && kind3 == 461 && without.values().sum::<i32>() == 5, "{checked} {kind1} {kind3} {without:?}");
        // All 97 sphere-tree blocks: 300 trees, of 2 or 5 levels. A crash
        // bag's (block (5, 17)) is one sphere, 1.36 m round a point off its
        // model's origin, its centre of mass there too.
        let trees: Vec<_> = w.collision.values().flat_map(|c| &c.trees).collect();
        assert_eq!((w.collision.values().filter(|c| c.kind == 3).count(), trees.len()), (97, 300));
        assert!(trees.iter().all(|t| matches!(t.levels.len(), 2 | 5) && t.levels.iter().enumerate().all(|(k, l)| l.stride == 8u32.pow(k as u32))));
        let bag = &w.collision[&(5, 17)].trees[0];
        assert!(bag.masks.len() == 9 && bag.masks.iter().all(|&m| m == 0));
        assert!((bag.levels[0].radius - 135.87).abs() < 0.01 && (bag.centre[0] - 28.37).abs() < 0.01 && bag.com == bag.centre);
        assert!((bag.inertia[0][0] - 7384.3).abs() < 0.1 && (bag.inertia[0][0] * bag.inverse[0][0] - 1.0).abs() < 1e-4);
        let car = &s8.entries[s8.instance_entry[1592] as usize];
        assert_eq!((car.kind, car.collision, car.parts.len()), (1, Some((8, 0x17)), 2));
        assert_eq!((car.parts[0].flags, car.parts[0].tag, car.parts[0].mass), (Part::SOLID | Part::TOUCH, None, 1e30));
        assert_eq!(s8.entries[s8.instance_entry[2780] as usize].collision, car.collision);
        let sign = &s8.entries[s8.instance_entry[22] as usize];
        assert_eq!((sign.kind, sign.collision, sign.parts[0].flags, sign.parts[0].mass), (2, None, Part::TOUCH, 0.0));
        assert_eq!(s8.entries.len(), 1027);
        // Its model sways: object 1 turns about x, +6.8° to −7.9° and back over 2.667 s.
        let car = &w.models[&(8, 551)];
        assert!((car.anim_length - 8.0 / 3.0).abs() < 1e-4);
        let track = car.objects[1].track.as_ref().unwrap();
        assert_eq!((track.channels.len(), track.channels[0].0, track.channels[0].1.len()), (1, 3, 4));
        assert!((track.sample(0.0)[3] - 6.788).abs() < 1e-2 && (track.sample(car.anim_length - 1e-3)[3] - 6.788).abs() < 0.2);
        assert!(w.models.values().flat_map(|m| &m.objects).filter(|o| o.track.is_some()).count() > 900);
    }

    /// The sound triggers: a block per location (six empty), 29,804
    /// entries, 300 volumes (299 spheres, the PartyLodge's ellipsoid), at
    /// most three on an entry; an impact info per part of the instance's
    /// model, nearly always.
    #[test]
    fn retail_sound_triggers() {
        use super::sndtrig::Shape;
        let Some(path) = crate::test_data::iso_path() else { return };
        let files = super::Files::from_iso(&path).unwrap();
        let w = super::World::load(&files.ssb, |_| true).unwrap();
        assert_eq!(w.sound_triggers.len(), 49);
        assert_eq!(w.sound_triggers.iter().filter(|(_, t)| t.entries.is_empty() && t.value == -1.0).count(), 6);
        let entries: Vec<_> = w.sound_triggers.iter().flat_map(|(_, t)| &t.entries).collect();
        assert_eq!(entries.len(), 29_804);
        let volumes: Vec<_> = entries.iter().flat_map(|e| &e.volumes).collect();
        let spheres = volumes.iter().filter(|v| matches!(v.shape, Shape::Sphere { .. })).count();
        assert_eq!((volumes.len(), spheres), (300, 299));
        assert!(entries.iter().all(|e| e.volumes.len() <= 3));
        let lodge = volumes.iter().find(|v| matches!(v.shape, Shape::Ellipsoid { .. })).unwrap();
        let Shape::Ellipsoid { radii, .. } = lodge.shape else { unreachable!() };
        assert_eq!((lodge.info, radii.map(|r| (r / 10.0).round() / 10.0)), (90, [39.5, 74.5, 51.8]));
        let instances: std::collections::HashMap<_, _> = w.instances.iter().map(|(_, i)| (i.id, i)).collect();
        // All but 40 (mostly a part short) have an impact per model object,
        // and none has none (the game reads part 0's past an empty list).
        let named: Vec<_> = entries.iter().filter(|e| e.instance.is_some()).collect();
        let parts_match = named.iter().filter(|e| w.models[&instances[&e.instance.unwrap()].model].objects.len() == e.impacts.len()).count();
        assert_eq!((named.len(), parts_match), (29_013, 28_973));
        assert!(named.iter().all(|e| !e.impacts.is_empty()));
        assert_eq!(entries.iter().filter(|e| e.instance.is_none() && !e.volumes.is_empty()).count(), 10);
    }

    /// Every instance's tail has a chain per mesh of its model, and a colour
    /// per vertex of each mesh.
    #[test]
    fn retail_instance_colours() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let files = super::Files::from_iso(&path).unwrap();
        let w = super::World::load(&files.ssb, |_| true).unwrap();
        let (mut meshes, mut wrong) = (0, Vec::new());
        for (_, inst) in &w.instances {
            let model = &w.models[&inst.model];
            let counts: Vec<usize> = model.objects.iter().flat_map(|o| &o.meshes).map(|m| m.positions.len()).collect();
            let got: Vec<usize> = inst.colours.iter().map(Vec::len).collect();
            meshes += counts.len();
            if counts != got {
                wrong.push((inst.id, counts, got));
            }
        }
        assert!(wrong.is_empty(), "{} of {meshes} meshes' instances differ, e.g. {:?}", wrong.len(), &wrong[..wrong.len().min(3)]);
        // The WorldPainter: 43 locations have a map; every Lighting record
        // under an instance names an objects' set (`xOBR1`, `BOBR2`) fourth.
        // (Six locations' blocks are eight zero bytes, which the game drops.)
        assert_eq!(w.painters.iter().filter(|(_, p)| !p.layers.is_empty()).count(), 43);
        let lighting: Vec<_> = w.instances.iter().filter_map(|(l, i)| w.painter(*l)?.lighting_at(i.matrix[3][0], i.matrix[3][1])).collect();
        assert!(lighting.len() > 41_000 && lighting.iter().all(|r| r.names[3].contains("OBR")), "{}", lighting.len());
        // Location 1's first instance: four vertices of (32, 40, 72, 128).
        let first = w.instances.iter().find(|(l, i)| *l == 1 && i.id.1 == 0).unwrap();
        assert_eq!(first.1.colours, [vec![0xA4A4; 4]]);
    }
}
