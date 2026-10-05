//! The world scripts of the loaded locations ([`ssx3_script::world`]), kept
//! in step with the collision: what the scripts hide stops colliding, what
//! they move collides where it is, and an instance part a rider touches
//! raises the instance's event 2 (`docs/code/scripts.md`, *Contact*).

use std::collections::{HashMap, HashSet};

use glam::{Mat4, Vec3};
use ssx3_formats::world::{World, model::ObjectId};
use ssx3_script::world::Runtime;

use crate::collide::{CollisionWorld, Source};

#[derive(Default)]
pub struct Scripts {
    /// By location.
    pub runtimes: HashMap<u8, Runtime>,
    /// The instances whose collision is off in the collision world, and
    /// those posed elsewhere.
    off: HashSet<ObjectId>,
    posed: HashSet<ObjectId>,
}

impl Scripts {
    /// The scripts of the locations `keep` takes, started.
    pub fn new(w: &World, keep: impl Fn(u8) -> bool) -> Self {
        let runtimes = w.scripts.iter().filter(|(l, _)| keep(*l)).filter_map(|(l, _)| Some((*l, Runtime::from_world(w, *l)?))).collect();
        Scripts { runtimes, off: HashSet::new(), posed: HashSet::new() }
    }

    /// A tick: activation near `players` and the objects; then, given the
    /// collision world, what the scripts turned off or back on.
    pub fn step(&mut self, players: &[Vec3], world: Option<&mut CollisionWorld>) {
        for rt in self.runtimes.values_mut() {
            rt.step(players);
        }
        if let Some(world) = world {
            self.sync(world);
        }
    }

    /// Brings the collision world in line with the scripts: what they hid
    /// off ([`crate::collide::OFF`]), what they move posed
    /// ([`CollisionWorld::set_pose`]).
    pub fn sync(&mut self, world: &mut CollisionWorld) {
        let mut posed = HashSet::new();
        for (l, rt) in &self.runtimes {
            for id in rt.moving() {
                if world.has_instance((*l, id))
                    && let Some(poses) = rt.poses(id)
                {
                    world.set_pose((*l, id), &poses);
                    posed.insert((*l, id));
                }
            }
        }
        for id in self.posed.difference(&posed) {
            world.clear_pose(*id);
        }
        self.posed = posed;
        // RailModifiers: each spline a rail that follows its instance's
        // root object.
        for (l, rt) in &self.runtimes {
            for (id, splines) in &rt.rail_mods {
                let (Some(rest), now) = (rt.rest_poses(*id).and_then(|p| p.first().copied()), rt.poses(*id).and_then(|p| p.first().copied())) else { continue };
                let to_now = now.map_or(Mat4::IDENTITY, |m| m * rest.inverse());
                for rid in splines {
                    let k = match world.rails.attached((*l, *rid)) {
                        Some(k) => k,
                        None => {
                            let Some(s) = rt.spline(*rid) else { continue };
                            let points = crate::rail::sample(s);
                            if points.len() < 2 {
                                continue;
                            }
                            world.rails.attach((*l, *rid), &format!("spline {l}:{rid}"), points)
                        }
                    };
                    world.rails.move_rail(k, to_now);
                }
            }
        }
        let now: HashSet<ObjectId> = self.runtimes.iter().flat_map(|(l, rt)| rt.collision_off().map(move |id| (*l, id))).collect();
        for id in now.difference(&self.off) {
            world.set_off(*id, true);
        }
        for id in self.off.difference(&now) {
            world.set_off(*id, false);
        }
        self.off = now;
    }

    /// Calls the handler kept under `name` in each location's scripts (the
    /// race's `StartlightBegin` and `StartgateOpen`).
    pub fn fire(&mut self, name: &str) {
        for rt in self.runtimes.values_mut() {
            rt.fire(name);
        }
    }

    /// A rider touched an instance part ([`CollisionWorld::touched`]).
    pub fn touch(&mut self, source: Source) {
        if let Some(rt) = self.runtimes.get_mut(&source.instance.0) {
            rt.touch(source.instance.1);
        }
    }
}
