//! The world scripts of the loaded locations ([`ssx3_script::world`]), kept
//! in step with the collision: what the scripts hide stops colliding, and an
//! instance part a rider touches raises the instance's event 2
//! (`docs/code/scripts.md`, *Contact*).

use std::collections::{HashMap, HashSet};

use glam::Vec3;
use ssx3_formats::world::{World, model::ObjectId};
use ssx3_script::world::Runtime;

use crate::collide::{CollisionWorld, Source};

#[derive(Default)]
pub struct Scripts {
    /// By location.
    pub runtimes: HashMap<u8, Runtime>,
    /// The instances whose collision is off in the collision world.
    off: HashSet<ObjectId>,
}

impl Scripts {
    /// The scripts of the locations `keep` takes, started.
    pub fn new(w: &World, keep: impl Fn(u8) -> bool) -> Self {
        let runtimes = w.scripts.iter().filter(|(l, _)| keep(*l)).filter_map(|(l, _)| Some((*l, Runtime::from_world(w, *l)?))).collect();
        Scripts { runtimes, off: HashSet::new() }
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

    /// Brings the collision world's [`crate::collide::OFF`] marks in line
    /// with the scripts.
    pub fn sync(&mut self, world: &mut CollisionWorld) {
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
