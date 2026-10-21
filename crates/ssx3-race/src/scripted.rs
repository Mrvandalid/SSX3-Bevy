//! The world scripts of the loaded locations ([`ssx3_script::world`]), kept
//! in step with the collision: what the scripts hide stops colliding, what
//! they move collides where it is, and an instance part a rider touches
//! raises the instance's event 2 (`docs/code/scripts.md`, *Contact*).

use std::collections::{HashMap, HashSet};

use glam::{Mat4, Vec3};
use ssx3_formats::world::{World, model::ObjectId};
use ssx3_script::world::{Origin, Runtime, Touch};

use ssx3_rider::collide::{CollisionWorld, Source};

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Scripts {
    /// By location.
    #[serde(serialize_with = "ssx3_formats::wire::sorted_map")]
    pub runtimes: HashMap<u8, Runtime>,
    /// The instances whose collision is off in the collision world, and
    /// those posed elsewhere.
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    off: HashSet<ObjectId>,
    /// The instances an Object turned on ([`ssx3_script::world::Runtime::collide_on`]).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    on: HashSet<ObjectId>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    posed: HashSet<ObjectId>,
    /// The splines whose rails are off in the collision world (native 35).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    rails_off: HashSet<(u8, u32)>,
    /// The instances whose objects answer the motion query
    /// ([`CollisionWorld::set_motion`]): those moved, and those holding
    /// rails (RailModifiers).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    in_motion: HashSet<ObjectId>,
    /// The instances given a query box (their magnets), and those whose
    /// object moves (their rollers).
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    boxed: HashSet<ObjectId>,
    #[serde(serialize_with = "ssx3_formats::wire::sorted_set")]
    rolling: HashSet<ObjectId>,
    /// The game's random numbers as the scripts draw them, handed to each
    /// runtime for its call ([`Scripts::with_rand`] lends the race's).
    pub rand: crate::rand::Rand,
    /// The show's random numbers (`rand_clock`: one generator for every
    /// location, [`ssx3_script::world::Runtime::show`]), handed to each
    /// runtime for its call likewise; the game seeds it from the clock
    /// ([`Scripts::new_with_show`]). Each machine's own: not in the
    /// wire form (a load keeps it, [`Scripts::load`]).
    #[serde(skip)]
    pub show: crate::rand::Rand,
    /// The race's one 2D crowd manager (`[gp−0x6F0]`, made at the load:
    /// [`ssx3_script::crowd::Crowds`]), which every location's native 88
    /// fills, ticked after the script manager's tick and drawing on the
    /// show's numbers. Not in the game's saved state
    /// (`gamemodule_save_state`): a load keeps it, as the show's.
    #[serde(skip)]
    pub crowds: ssx3_script::crowd::Crowds,
    /// The object manager's serial, one for every location's objects,
    /// handed to each runtime for its call likewise
    /// ([`ssx3_script::world::Runtime::serial`]).
    serial: u64,
    /// The challenge group, one for every location (the script manager's
    /// `+0x2C0`), handed to each runtime for its call likewise.
    pub group: Option<ssx3_script::world::Group>,
    /// What each location's scripts start from, for a restart.
    #[serde(skip, default = "crate::wire::origins")]
    pub(crate) origins: std::sync::Arc<Vec<Origin>>,
    /// Every instance's cell in the octree, and the octree's roots as the
    /// blocks loaded so far have grown them: what the activation's reach
    /// is made of ([`Scripts::set_roots`]).
    #[serde(skip, default = "crate::wire::reach_keys")]
    pub(crate) reach_keys: std::sync::Arc<Vec<(u8, u32, ssx3_fx::octree::Key)>>,
    roots: ssx3_fx::octree::Roots,
    /// The ride states the start volumes asked for (native 67) since last
    /// taken: the rider and the state's entry, for `section_enter_event`
    /// (the game's flow).
    pub ride_states: Vec<(usize, u8)>,
    /// The streaming zones' calls (native 68) since last taken: the rider
    /// and the call.
    pub zones: Vec<(usize, ssx3_script::world::Zone)>,
    /// The collectables taken (native 39) since last taken: the rider, the
    /// group's id and the member's place, for the saved game and the
    /// rider's credit (`rider_collectible_found`, the game's).
    pub collects: Vec<(usize, i32, u32)>,
    /// The script manager's missions (`ssx3_script::world::mission`):
    /// made in World Circuit's free ride ([`Scripts::start_missions`]),
    /// lent to each runtime for its call.
    pub missions: Option<ssx3_script::world::mission::Missions>,
    /// The events the riders posted since the manager's last tick (ollie,
    /// landing, trick, crash, reset: `0x309570`-`0x309720`), after the
    /// touches each location's runtime queued.
    events: Vec<ssx3_script::world::ScriptEvent>,
    /// The riders as the Boosts' ticks meet them this tick
    /// ([`Scripts::apply_boosts`]): taken before the scripts' tick, pushed
    /// in it, given back with [`Scripts::apply_effects`].
    boost_riders: Vec<BoostRider>,
}

/// A rider as a Boost's tick meets it (`boost_tick` `0x341098`): its
/// velocity, the instances its last instance contact hit (its interface's
/// `+0x1C`, `Rider+0x5B8`), whether a person rides it (`+0x4C`), and
/// whether a Boost pushed it.
/// Native 59's speed (`0x302FE8`): the velocity's length in cm a tick.
pub fn native_speed(vel: Vec3) -> f32 {
    vel.length() * 0.016_666_668
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct BoostRider {
    vel: Vec3,
    hits: Vec<ObjectId>,
    human: bool,
    pushed: bool,
}

/// A Boost's push of the riders touching its instance `at`
/// ([`ssx3_script::world::Boost::push`]); a mode-2 boost passes over the
/// riders whose interface's `+0x4C` says so (the AI's: native 72 reads a
/// person from it). Whether any rider was in it.
fn boost_push(b: &ssx3_script::world::Boost, at: ObjectId, riders: &mut [BoostRider]) -> bool {
    let mut inside = false;
    for r in riders.iter_mut().filter(|r| r.hits.contains(&at) && (b.mode != 2 || r.human)) {
        r.vel = b.push(r.vel, crate::sim::DT);
        r.pushed = true;
        inside = true;
    }
    inside
}

/// A RollerModifier's tick ([`ssx3_script::roller::Roller`]), as its
/// wrapper's motion modifier: a body that moved meets the world through
/// its sphere tree, placed at its matrix (`0x32C110` with scale 1);
/// without a world it falls.
/// A call's native 88 asks (modes 2 and 3) handed to the race's crowd
/// manager in the order made.
fn hand_crowds(rt: &mut Runtime, crowds: &mut ssx3_script::crowd::Crowds) {
    for (add, id) in rt.crowd_asks.drain(..) {
        if add {
            crowds.add(id);
        } else {
            crowds.remove(id);
        }
    }
}

fn tick_roller(body: &mut ssx3_script::roller::Roller, at: ObjectId, world: Option<&CollisionWorld>) {
    if body.tick() {
        let hit = world.and_then(|w| {
            let tree = w.tree(at, 0)?.tree.clone();
            w.tree_contact(&ssx3_rider::spheretree::Placed { tree, matrix: body.matrix() }, &mut body.cache)
        });
        body.collide(hit.map(|h| (h.point, h.normal, h.depth)));
    }
}

/// Where `world_activate` (`0x101B60`) meets each instance, by location and
/// id: the octree files an instance in the cell of its box (`octree_key`,
/// `ssx3_fx::octree::key`), and the activation's walk (`0x144368`) takes a
/// node below level 14 whole with everything under it (`octree_collect`,
/// `0x101A28`, when its level is under 14), so an instance comes in with
/// the first node on its path below level 14: its ancestor at level 13, or
/// its own node when filed higher, or its octant's root when that is below
/// 14. That node's cell grown by 0.2 of its side on every face is what a
/// player's box must meet. The roots are the world's one octree's as
/// everything filed in it makes them: the locations whose blocks have been
/// in memory (`ssx3_fx::octree::world_roots_in` at the load, grown as
/// later ones arrive, [`Scripts::set_roots`]).
fn activation_reach(keys: &[(u8, u32, ssx3_fx::octree::Key)], tree: &ssx3_fx::octree::Roots) -> HashMap<u8, HashMap<u32, (Vec3, Vec3)>> {
    use ssx3_fx::octree::Key;
    // The level below which a node is taken whole.
    const WHOLE: i32 = 14;
    let mut out: HashMap<u8, HashMap<u32, (Vec3, Vec3)>> = HashMap::new();
    for &(location, id, k) in keys {
        let node = match tree.root_of(k) {
            Some(root) if root.level < WHOLE => root,
            _ if k.level < WHOLE => Key { level: WHOLE - 1, cell: k.cell.map(|c| c >> (WHOLE - 1 - k.level)) },
            _ => k,
        };
        let side = f32::from_bits(((node.level + 127) as u32) << 23);
        let lo = Vec3::from(node.cell.map(|c| (c as f32 - 0.2) * side));
        let hi = Vec3::from(node.cell.map(|c| ((c + 1) as f32 + 0.2) * side));
        out.entry(location).or_default().insert(id, (lo, hi));
    }
    out
}

/// Each instance's cell in the octree (`octree_key`), for
/// [`activation_reach`].
fn instance_keys(w: &World) -> Vec<(u8, u32, ssx3_fx::octree::Key)> {
    w.instances.iter().map(|(location, inst)| (*location, inst.id.1, ssx3_fx::octree::key(Vec3::from(inst.bounds.0), Vec3::from(inst.bounds.1)))).collect()
}

impl Scripts {
    /// The scripts of the locations `keep` takes, started.
    pub fn new(w: &World, keep: impl Fn(u8) -> bool) -> Self {
        Self::new_in(w, keep, [0, 1, 0])
    }

    /// [`Scripts::new`] in a game mode (`Runtime::modes`; a race is 0, 1, 0).
    pub fn new_in(w: &World, keep: impl Fn(u8) -> bool, modes: [i32; 3]) -> Self {
        Self::new_with_rules(w, keep, modes, 0)
    }

    /// [`Scripts::new_in`] under the race's rules: their global flags
    /// (`0x5302D0`, [`ssx3_rider::rules::Rules::race`]), which native 99 tests.
    pub fn new_with_rules(w: &World, keep: impl Fn(u8) -> bool, modes: [i32; 3], options: u32) -> Self {
        Self::new_with_save(w, keep, modes, options, &ssx3_script::world::Collected::default())
    }

    /// [`Scripts::new_with_rules`] with the saved game's collectables, which
    /// the challenge group's members read as they join (native 38 in World
    /// Circuit: those found are hidden).
    pub fn new_with_save(w: &World, keep: impl Fn(u8) -> bool, modes: [i32; 3], options: u32, collected: &ssx3_script::world::Collected) -> Self {
        Self::new_with_show(w, keep, modes, options, collected, crate::rand::Rand::seeded(1))
    }

    /// [`Scripts::new_with_save`] with the show's random numbers where the
    /// game's `rand_clock` stands (seeded from the console's clock at boot,
    /// so never the same twice).
    /// Every location's scripts are made ready (their [`Origin`]s), for a
    /// location whose blocks arrive later ([`Scripts::location_loaded`]).
    pub fn new_with_show(w: &World, keep: impl Fn(u8) -> bool, modes: [i32; 3], options: u32, collected: &ssx3_script::world::Collected, mut show: crate::rand::Rand) -> Self {
        // One generator through every location's start scripts.
        let mut rand = crate::rand::Rand::default();
        let keys = std::sync::Arc::new(instance_keys(w));
        let roots = ssx3_fx::octree::world_roots_in(w, &keep);
        let reach = activation_reach(&keys, &roots);
        let origins: Vec<Origin> = w
            .scripts
            .iter()
            .filter_map(|(l, _)| Origin::from_world(w, *l, modes))
            .map(|mut o| {
                o.options = options;
                o.collected = collected.clone();
                o.reach = std::sync::Arc::new(reach.get(&o.location()).cloned().unwrap_or_default());
                o
            })
            .collect();
        let (mut serial, mut group) = (0, None);
        // The crowd manager at the load (`crowd_new`), before the scripts'
        // start lists their crowds in it.
        let mut crowds = ssx3_script::crowd::Crowds::new(&mut show);
        let mut runtimes = HashMap::new();
        for o in origins.iter().filter(|o| keep(o.location())) {
            let mut rt = o.start_with(&mut rand, &mut show, &mut serial, &mut group);
            hand_crowds(&mut rt, &mut crowds);
            runtimes.insert(o.location(), rt);
        }
        Scripts { runtimes, off: HashSet::new(), on: HashSet::new(), posed: HashSet::new(), rails_off: HashSet::new(), in_motion: HashSet::new(), boxed: HashSet::new(), rolling: HashSet::new(), rand, show, crowds, serial, group, origins: std::sync::Arc::new(origins), ride_states: Vec::new(), zones: Vec::new(), collects: Vec::new(), missions: None, events: Vec::new(), boost_riders: Vec::new(), reach_keys: keys, roots }
    }

    /// The saved game's collectables changed (one found): what a restart's
    /// native 38 reads from now on.
    pub fn set_collected(&mut self, collected: &ssx3_script::world::Collected) {
        for o in std::sync::Arc::make_mut(&mut self.origins) {
            o.collected = collected.clone();
        }
        for rt in self.runtimes.values_mut() {
            rt.collected = collected.clone();
        }
    }

    /// A location's blocks arrived (`race_location_loaded` `0x230420`):
    /// with scripts, its table made (`0x308880`) and nothing run; its
    /// startup scripts wait for the next [`Scripts::reset`] or
    /// [`Scripts::restart`] (`scripts_start`). Its instances activate as
    /// the players near them. Nothing for one already in.
    pub fn location_loaded(&mut self, location: u8) {
        if self.runtimes.contains_key(&location) {
            return;
        }
        if let Some(o) = self.origins.iter().find(|o| o.location() == location) {
            self.runtimes.insert(location, o.table());
        }
    }

    /// A location let go (`race_location_unloaded` `0x230350`): its
    /// crowd slots freed (`crowd_drop_location`), its scripts' objects
    /// (groups 1 and 8, `objects_drop_location`) and particles go with its
    /// runtime, its missions are destroyed and its table released
    /// (`wscript_location_unload` `0x308D08`); then, given the collision
    /// world, what its scripts turned off or moved put back.
    pub fn location_unloaded(&mut self, location: u8, world: Option<&mut CollisionWorld>) {
        if self.runtimes.remove(&location).is_none() {
            return;
        }
        self.crowds.drop_location(location);
        if let Some(ms) = self.missions.as_mut() {
            ms.drop_location(location);
        }
        self.after_step(world);
    }

    /// The octree's roots grown by a block streamed in
    /// (`octree_insert`, as `chunkresolve_block_loaded` files it): the
    /// activation's walk (`0x144368`) starts from them, so each instance's
    /// reach is made again when they change.
    pub fn set_roots(&mut self, roots: ssx3_fx::octree::Roots) {
        if roots == self.roots {
            return;
        }
        self.roots = roots;
        let reach = activation_reach(&self.reach_keys, &roots);
        let of = |l: u8| std::sync::Arc::new(reach.get(&l).cloned().unwrap_or_default());
        for o in std::sync::Arc::make_mut(&mut self.origins) {
            o.reach = of(o.location());
        }
        for (l, rt) in &mut self.runtimes {
            rt.reach = of(*l);
        }
    }

    /// Whether a location's scripts are in (its table made).
    pub fn has_location(&self, location: u8) -> bool {
        self.runtimes.contains_key(&location)
    }

    /// The locations, in order.
    fn locations(&self) -> Vec<u8> {
        let mut l: Vec<u8> = self.runtimes.keys().copied().collect();
        l.sort_unstable();
        l
    }

    /// Runs `f` on a location's runtime, lending it the random numbers and
    /// the object serial.
    /// The scripts as a replay's snapshot keeps them (`snapshot_save`
    /// `0x26D540` → `wscriptman_save` `0x30B838`): everything, its tables
    /// copied as `luno_table_save` writes them (not shared with the live
    /// ones).
    pub fn saved(&self) -> Scripts {
        let mut s = self.clone();
        for rt in s.runtimes.values_mut() {
            rt.copy_tables();
        }
        if let Some(ms) = s.missions.as_mut() {
            ms.copy_tables();
        }
        s
    }

    /// A snapshot's restore (`0x26D918` → `wscriptman_load` `0x30BA48`):
    /// the saved scripts, their tables copied again, with the missions
    /// loaded over the ones now as the manager's load does
    /// ([`ssx3_script::world::mission::Missions::load`]).
    pub fn load(&mut self, saved: &Scripts) {
        drop(self.load_replacing(saved));
    }

    /// A replay frame's restore ([`Self::load`]) with the flags' wind going
    /// on: the flag manager's save (`flagman_save` `0x34C310`,
    /// `gamemodule_save_state`'s `+0x70`) writes its fifteen groups
    /// (`flag_group_save` `0x34BDA8`), not its own wind and random walk
    /// (`+0x10`–`+0x18`). (The `online` mod's snapshots carry the wind
    /// too, so another machine takes the race whole.)
    pub fn load_frame(&mut self, saved: &Scripts) {
        let old = self.load_replacing(saved);
        for (l, rt) in &mut self.runtimes {
            if let Some(o) = old.runtimes.get(l) {
                rt.wind = o.wind;
            }
        }
    }

    /// [`Self::load`], the scripts it replaced given back (for the caller
    /// to free when it suits it).
    pub fn load_replacing(&mut self, saved: &Scripts) -> Scripts {
        let now = self.missions.take();
        // The show's numbers go on (the game's `rand_clock` isn't saved).
        let (show, crowds) = (self.show, std::mem::take(&mut self.crowds));
        let old = std::mem::replace(self, saved.saved());
        (self.show, self.crowds) = (show, crowds);
        if let Some(mut now) = now {
            if let Some(s) = self.missions.as_ref() {
                now.load(s);
            }
            self.missions = Some(now);
        }
        old
    }

    fn lend<R>(&mut self, location: u8, f: impl FnOnce(&mut ssx3_script::world::Runtime) -> R) -> Option<R> {
        let mut rt = self.runtimes.remove(&location)?;
        // The other locations with it, for a call on one of their missions
        // (`Runtime::call_peer`).
        rt.peers = std::mem::take(&mut self.runtimes);
        (rt.rand, rt.show, rt.serial, rt.group, rt.missions) = (self.rand, self.show, self.serial, self.group.take(), self.missions.take());
        let r = f(&mut rt);
        (self.rand, self.show, self.serial, self.group, self.missions) = (rt.rand, rt.show, rt.serial, rt.group.take(), rt.missions.take());
        hand_crowds(&mut rt, &mut self.crowds);
        self.runtimes = std::mem::take(&mut rt.peers);
        self.runtimes.insert(location, rt);
        // What a mission asked of other locations in the call: the
        // challenges put away, calls on their missions.
        self.after_mission_call();
        Some(r)
    }

    /// `challenges_put_away` (`0x308AE0`) asked within a call, and the
    /// calls on missions of other locations, made now.
    fn after_mission_call(&mut self) {
        let Some(ms) = self.missions.as_mut() else { return };
        let put_away = std::mem::take(&mut ms.put_away);
        let deferred = std::mem::take(&mut ms.deferred);
        if put_away {
            self.put_away_challenges();
        }
        for (id, kind) in deferred {
            let Some(l) = self.missions.as_ref().and_then(|ms| ms.list.iter().find(|m| m.id() == id).map(|m| m.location)) else { continue };
            self.lend(l, |rt| rt.mission_control(id, kind));
        }
    }

    /// `challenges_put_away` (`0x308AE0`): every location's challenge
    /// records but the one under way run their put-away scripts, the
    /// locations in order.
    pub fn put_away_challenges(&mut self) {
        let under_way = self.missions.as_ref().map_or(-1, |ms| ms.under_way);
        for l in self.locations() {
            let Some(rt) = self.runtimes.get_mut(&l) else { continue };
            (rt.rand, rt.show, rt.serial, rt.group, rt.missions) = (self.rand, self.show, self.serial, self.group.take(), self.missions.take());
            rt.put_away_challenges(under_way);
            (self.rand, self.show, self.serial, self.group, self.missions) = (rt.rand, rt.show, rt.serial, rt.group.take(), rt.missions.take());
            hand_crowds(rt, &mut self.crowds);
        }
        if let Some(ms) = self.missions.as_mut() {
            ms.put_away = false;
        }
    }

    /// `wscript_lists_clear` (`0x308C60`, state 1's leave before
    /// `challenges_start`): every mission destroyed.
    pub fn clear_missions(&mut self) {
        if let Some(ms) = self.missions.as_mut() {
            ms.clear();
        }
    }

    /// The game mode bytes changed (`0x535610`–`0x535612`: NewRace's kind,
    /// mode and type, which `section_enter_event`, the transport and the
    /// map's choices commit): the scripts' mode tests read them live, so
    /// every location's runtime reads the new ones from now on, and so do
    /// the starts to come ([`Scripts::reset`], a location's table made).
    pub fn set_modes(&mut self, modes: [i32; 3]) {
        if self.origins.first().is_some_and(|o| o.modes() == modes) && self.runtimes.values().all(|rt| rt.modes == modes) {
            return;
        }
        for o in std::sync::Arc::make_mut(&mut self.origins) {
            o.set_modes(modes);
        }
        for rt in self.runtimes.values_mut() {
            rt.modes = modes;
        }
    }

    /// The mode bytes the scripts read now.
    pub fn modes(&self) -> Option<[i32; 3]> {
        self.origins.first().map(|o| o.modes())
    }

    /// `challenges_start` (`0x308988`; state 10's leave, the race's
    /// start): in free ride with one player, every location's challenge
    /// records made missions (idle), with the back end's mission words;
    /// then the challenges put away.
    pub fn start_missions(&mut self, progress: ssx3_script::world::mission::Progress, mission_mode: bool) {
        if mission_mode {
            let mut ms = ssx3_script::world::mission::Missions::new(progress, true);
            if let Some(old) = self.missions.take() {
                ms.under_way = old.under_way;
            }
            for l in self.locations() {
                for c in self.runtimes[&l].challenges() {
                    ms.add(l, c.clone());
                }
            }
            self.missions = Some(ms);
        } else if let Some(ms) = self.missions.as_mut() {
            // The mode tests of the missions' queries read the mode bytes
            // live: out of free ride now.
            ms.mission_mode = false;
        }
        self.put_away_challenges();
    }

    /// A rider's event for the missions (`wscript_post_ollie` and the
    /// rest: kind 1 an ollie, 2 a landing, 3 a trick with its descriptor,
    /// 4 a crash, 5 a reset), queued after the touches so far.
    pub fn post(&mut self, e: ssx3_script::world::ScriptEvent) {
        self.gather_events();
        self.events.push(e);
    }

    /// Each location's queued touches into the manager's one queue.
    fn gather_events(&mut self) {
        for l in self.locations() {
            if let Some(rt) = self.runtimes.get_mut(&l) {
                self.events.extend(rt.take_events());
            }
        }
    }

    /// Which riders' touches the scripts turn away, for every location
    /// ([`ssx3_script::world::Runtime::touch_held`]).
    pub fn set_touch_held(&mut self, held: &[bool]) {
        for rt in self.runtimes.values_mut() {
            rt.set_touch_held(held);
        }
    }

    /// What the missions' natives read of the scripts' rider, for every
    /// location.
    pub fn set_mission_rider(&mut self, rider: &ssx3_script::world::mission::MissionRider) {
        for rt in self.runtimes.values_mut() {
            rt.mission_rider = rider.clone();
        }
    }

    /// `wscriptman_tick` (`0x308F98`): `challenge_end` by the result; the
    /// HUD's requests cleared and the missions waiting started; the events
    /// handed to every running mission (a touch first making its instance
    /// current); then each running mission's tick.
    pub fn tick_missions(&mut self) {
        self.gather_events();
        let events = std::mem::take(&mut self.events);
        if self.missions.is_none() {
            return;
        }
        self.challenge_end();
        let start = self.missions.as_mut().map(|ms| ms.begin_tick()).unwrap_or_default();
        for k in start {
            let l = self.missions.as_ref().map_or(0, |ms| ms.list[k].location);
            self.lend(l, |rt| rt.mission_start(k));
        }
        for e in &events {
            let running = self.missions.as_ref().map(|ms| ms.running()).unwrap_or_default();
            for k in running {
                let l = self.missions.as_ref().map_or(0, |ms| ms.list[k].location);
                let touched = (e.kind == 0).then_some(e.payload).filter(|p| (p & 0xFF) as u8 == l).map(|p| p >> 8);
                self.lend(l, |rt| {
                    rt.set_current(touched);
                    rt.mission_event(k, e);
                    rt.set_current(None);
                });
            }
        }
        let running = self.missions.as_ref().map(|ms| ms.running()).unwrap_or_default();
        for k in running {
            let l = self.missions.as_ref().map_or(0, |ms| ms.list[k].location);
            self.lend(l, |rt| rt.mission_tick(k));
        }
    }

    /// `challenge_end` (`0x308E40`), by the result the overlays left: 1
    /// the challenges put away, the mission started (the query's kind 1),
    /// the music's challenge end and the replay restarted; 2 the mission
    /// restarted (kind 3); 3 stopped (0x12), 4 failed (5), each with the
    /// challenges put away and `0x29D8D8(1)`; 5 started again (the
    /// playback's) and put away; 6 stopped and put away. Then the result
    /// cleared.
    fn challenge_end(&mut self) {
        use ssx3_script::world::mission::MissionOutput;
        let Some(ms) = self.missions.as_ref() else { return };
        let (result, id) = (ms.result, ms.result_id);
        let l = ms.list.iter().find(|m| m.id() as i32 == id).map(|m| m.location);
        let query = |s: &mut Self, kind: i32, rider: i32| {
            if let Some(l) = l {
                s.lend(l, |rt| rt.mission_query(id, kind, rider));
            }
        };
        match result {
            1 => {
                self.put_away_challenges();
                query(self, 1, 0);
                if let Some(ms) = self.missions.as_mut() {
                    let under_way = ms.under_way;
                    ms.outputs.push(MissionOutput::MusicEnd(under_way as u32));
                    ms.outputs.push(MissionOutput::ReplayRestart);
                }
            }
            2 => query(self, 3, 0),
            3 | 4 => {
                query(self, if result == 3 { 0x12 } else { 5 }, 0);
                self.put_away_challenges();
                if let Some(ms) = self.missions.as_mut() {
                    ms.outputs.push(MissionOutput::SoundFail(1));
                }
            }
            5 => {
                query(self, 1, 1);
                self.put_away_challenges();
            }
            6 => {
                query(self, 0x12, 0);
                self.put_away_challenges();
            }
            _ => {}
        }
        if let Some(ms) = self.missions.as_mut() {
            ms.result = 0;
            ms.result_id = -1;
        }
    }

    /// The GameModule's tick taking a failure from the queue (`0x230854`,
    /// kind 9): `wscript_mission_query(id, 5, rider)` on the mission.
    pub fn mission_fail(&mut self, id: u32, rider: i32) {
        let l = self.missions.as_ref().and_then(|ms| ms.list.iter().find(|m| m.id() == id).map(|m| m.location));
        if let Some(l) = l {
            self.lend(l, |rt| rt.mission_query(id as i32, 5, rider));
        }
    }

    /// The height of an instance (an id word: the id over the location's
    /// byte), its matrix's z.
    pub fn instance_z(&self, word: u32) -> Option<f32> {
        self.runtimes.get(&(word as u8)).and_then(|rt| rt.instance_matrix(word >> 8)).map(|m| m.w_axis.z)
    }

    /// An instance's place (an id word), its matrix's translation.
    pub fn instance_point(&self, word: u32) -> Option<glam::Vec3> {
        self.runtimes.get(&(word as u8)).and_then(|rt| rt.instance_matrix(word >> 8)).map(|m| m.w_axis.truncate())
    }

    /// What the missions asked of their owner since last taken.
    pub fn take_mission_outputs(&mut self) -> Vec<ssx3_script::world::mission::MissionOutput> {
        self.missions.as_mut().map(|ms| std::mem::take(&mut ms.outputs)).unwrap_or_default()
    }

    /// A tick of every location's scripts, in the game's order: the
    /// activation (`world_activate`, at the end of the riders' tick: one
    /// query over the world's octree, so the instances newly in, of every
    /// location, are sorted together by their id word, index << 8 |
    /// location (`sort_by_id` `0x13FAD8`), and run in that order, then
    /// those that left, likewise) and the manager's events; then group 1,
    /// every location's objects together, newest first
    /// ([`ssx3_script::world::Runtime::ticking`]: one list in the game);
    /// then the rest of each location's.
    fn tick_all(&mut self, players: &[Vec3], world: Option<&CollisionWorld>) {
        let locations = self.locations();
        let (mut new, mut left) = (Vec::new(), Vec::new());
        for &l in &locations {
            if let Some((n, g)) = self.runtimes.get_mut(&l).and_then(|rt| rt.activation_changes(players)) {
                new.extend(n.into_iter().map(|id| (id, l)));
                left.extend(g.into_iter().map(|id| (id, l)));
            }
        }
        new.sort_unstable();
        left.sort_unstable();
        for (id, l) in new {
            self.lend(l, |rt| rt.instance_activate(id));
        }
        for (id, l) in left {
            self.lend(l, |rt| rt.instance_left(id));
        }
        for &l in &locations {
            if let Some(rt) = self.runtimes.get_mut(&l) {
                self.events.extend(rt.take_events());
            }
        }
        // Group 1's list in its order: the wrappers (a crash bag's
        // RollerModifier first, its motion modifier), and the Boosts.
        let mut ticks: Vec<(u64, u8, u32, bool)> = self
            .runtimes
            .iter()
            .flat_map(|(l, rt)| rt.ticking().into_iter().map(move |(n, id)| (n, *l, id, false)).chain(rt.boost_ticks().map(move |(n, id)| (n, *l, id, true))))
            .collect();
        ticks.sort_unstable_by_key(|t| std::cmp::Reverse(t.0));
        for (serial, l, id, boost) in ticks {
            if boost {
                let riders = &mut self.boost_riders;
                if let Some(rt) = self.runtimes.get_mut(&l) {
                    rt.tick_boost(id, serial, |b| boost_push(b, (l, id), riders));
                }
                // `boost_tick` pushes the rider's own velocity (its
                // interface's `+0x14`), which native 59 reads, so a script
                // later in the tick reads the scripts' rider pushed.
                if let Some(k) = self.missions.as_ref().map(|ms| ms.rider)
                    && let Some(r) = self.boost_riders.get(k)
                    && r.pushed
                {
                    let speed = native_speed(r.vel);
                    for rt in self.runtimes.values_mut() {
                        rt.mission_rider.speed = speed;
                    }
                }
                continue;
            }
            if let Some(rt) = self.runtimes.get_mut(&l)
                && rt.serial_of(id) == Some(serial)
                && let Some(body) = rt.rollers.get_mut(&id)
            {
                tick_roller(body, (l, id), world);
            }
            self.lend(l, |rt| rt.tick_object(id, serial));
        }
        for &l in &locations {
            self.lend(l, |rt| rt.tick_rest());
        }
        // The script manager's tick: its missions and their events.
        self.tick_missions();
        // Then the crowds' (`gamemodule_tick`: `crowd_tick` after
        // `wscriptman_tick`).
        self.crowds.tick(&mut self.show);
    }

    /// The scripts started again where the world left them, for a race's
    /// restart (`0x230170`: the script manager reset, the objects cleared,
    /// every instance's flags back to the world's (`world_reset_instance_flags`),
    /// then `scripts_start`): each location's runtime made anew, its start
    /// scripts drawing on from `rand` (the game's one generator), then the
    /// collision brought in line, what the old scripts hid or moved put back.
    pub fn restart(&mut self, rand: &mut crate::rand::Rand, world: &mut CollisionWorld) {
        let (mut serial, mut group, mut show) = (0, None, self.show);
        // The locations whose tables are in (`wscriptman_reset` makes the
        // loaded locations' processes).
        let held = self.locations();
        // The crowds reset rather than made anew (`crowd_restart`, before
        // `scripts_start`); the 3D crowds and the multi-particles are
        // freed (`crowd3d_clear`, `multiparticles_clear`) and the scripts'
        // start makes them again.
        self.crowds.reset(&mut show);
        self.runtimes.clear();
        for o in self.origins.iter().filter(|o| held.contains(&o.location())) {
            let mut rt = o.start_with(rand, &mut show, &mut serial, &mut group);
            hand_crowds(&mut rt, &mut self.crowds);
            self.runtimes.insert(o.location(), rt);
        }
        self.show = show;
        (self.rand, self.serial, self.group) = (*rand, serial, group);
        self.sync(world);
    }

    /// The script manager reset and every location's startup scripts run
    /// again, drawing on from `rand` (state 10's enter, `0x235498`:
    /// `wscriptman_reset`, `scripts_start`), the objects kept
    /// ([`ssx3_script::world::Runtime::reset`]); then the collision
    /// brought in line.
    pub fn reset(&mut self, rand: &mut crate::rand::Rand, world: &mut CollisionWorld) {
        self.rand = *rand;
        // `scripts_start` clears the challenge group first (`group_clear`).
        self.group = None;
        for l in self.locations() {
            self.lend(l, |rt| rt.reset());
        }
        *rand = self.rand;
        self.sync(world);
    }

    /// A tick: activation near `players` and the objects; then, given the
    /// collision world, what the scripts turned off or back on.
    pub fn step(&mut self, players: &[Vec3], world: Option<&mut CollisionWorld>) {
        self.tick_all(players, world.as_deref());
        self.after_step(world);
    }

    /// Runs `f` with the scripts drawing from `rand` (the race's: one
    /// generator for both, as the game has).
    pub fn with_rand<R>(&mut self, rand: &mut crate::rand::Rand, f: impl FnOnce(&mut Self) -> R) -> R {
        self.rand = *rand;
        let r = f(self);
        *rand = self.rand;
        r
    }

    /// The sync after the scripts' tick.
    fn after_step(&mut self, world: Option<&mut CollisionWorld>) {
        if let Some(world) = world {
            self.sync(world);
        }
    }

    /// A tick with every rider's place known (the magnets pull toward them;
    /// `riders[k]` is rider k).
    /// The riders' tick (`game_tick`) the next step's activation runs at
    /// ([`Runtime::set_tick`]).
    pub fn set_tick(&mut self, tick: i64) {
        for rt in self.runtimes.values_mut() {
            rt.set_tick(tick.max(0) as u64);
        }
    }

    /// The last activation's tick taken as `tick` ([`Runtime::set_last_activation`]).
    pub fn set_last_activation(&mut self, tick: i64) {
        for rt in self.runtimes.values_mut() {
            rt.set_last_activation(tick.max(0) as u64);
        }
    }

    pub fn step_riders(&mut self, players: &[Vec3], riders: &[Vec3], world: Option<&mut CollisionWorld>) {
        for rt in self.runtimes.values_mut() {
            rt.riders = riders.to_vec();
        }
        self.tick_all(players, world.as_deref());
        self.after_step(world);
    }

    /// Brings the collision world in line with the scripts: what they hid
    /// off ([`ssx3_rider::collide::OFF`]), what they move posed
    /// ([`CollisionWorld::set_pose`]) and met through its box
    /// ([`CollisionWorld::set_gate`]), what moving objects answer the
    /// motion query with ([`CollisionWorld::set_motion`]).
    pub fn sync(&mut self, world: &mut CollisionWorld) {
        use ssx3_rider::collide::Gate;
        let mut posed = HashSet::new();
        for (l, rt) in &self.runtimes {
            for id in rt.moving() {
                if world.has_instance((*l, id))
                    && let Some(poses) = rt.poses(id)
                {
                    // A MultiSplineModifier's copies collide too.
                    let mut sets = vec![poses];
                    sets.extend(rt.copy_poses(id).into_iter().flatten());
                    world.set_poses((*l, id), &sets);
                    posed.insert((*l, id));
                }
            }
        }
        for id in self.posed.difference(&posed) {
            world.clear_pose(*id);
            world.set_gate(*id, None);
        }
        // Posed by an AnimObject or AnimTeeter alone, an instance keeps its
        // flag 0x20: queries meet its parts through its box as placed;
        // moved by a modifier (0x40), through its object's moving bounds,
        // its entry in the octree following them in group 1's second pass,
        // the objects in their tick's order (the newest serial first,
        // `wrapper_moving_bounds` → `octree_move`).
        let mut order: Vec<(std::cmp::Reverse<Option<u64>>, (u8, u32))> = posed.iter().map(|id| (std::cmp::Reverse(self.runtimes[&id.0].serial_of(id.1)), *id)).collect();
        order.sort_unstable();
        for (_, id) in order {
            let rt = &self.runtimes[&id.0];
            world.set_gate(id, Some(rt.moving_bounds(id.1).map_or(Gate::Placed, Gate::Moving)));
        }
        self.posed = posed;
        // RailModifiers: each spline a rail that follows its model object
        // (the root if none is named), found by the queries whose mask its
        // flags meet (`0x35C160`): the rails' and the stall spots'. Their
        // hits name the instance and the model object (the parameter as
        // given, −1 none: `+0x50`, `+0x5C`), and take its object's motion.
        let mut in_motion: HashSet<ObjectId> = self.posed.clone();
        for (l, rt) in &self.runtimes {
            for (id, splines) in &rt.rail_mods {
                let (Some(rest), now) = (rt.rest_poses(*id), rt.poses(*id)) else { continue };
                for &(rid, named) in splines {
                    // Model object −1 is the instance's own matrix, not its
                    // object 0's (`railmod_rest_inverse` `0x35BBB0`).
                    let to_now = match usize::try_from(named) {
                        Err(_) => match (rt.root_matrix(*id), rt.instance_matrix(*id)) {
                            (Some(now), Some(rest)) if now != rest => now * rest.inverse(),
                            _ => Mat4::IDENTITY,
                        },
                        Ok(k) => {
                            let object = if k < rest.len() { k } else { 0 };
                            now.as_ref().and_then(|p| p.get(object)).map_or(Mat4::IDENTITY, |m| *m * rest[object].inverse())
                        }
                    };
                    let f = rt.spline_flags(rid);
                    for (rails, mask) in [(&mut world.rails, ssx3_rider::rail::RAIL), (&mut world.stalls, ssx3_rider::rail::STALL_SPOT)] {
                        if f.flags & mask == 0 {
                            continue;
                        }
                        let k = match rails.attached((*l, rid)) {
                            Some(k) => k,
                            None => {
                                let Some(s) = rt.spline(rid) else { continue };
                                let points = ssx3_rider::rail::sample(s);
                                if points.len() < 2 {
                                    continue;
                                }
                                rails.attach((*l, rid), &format!("spline {l}:{rid}"), points, f)
                            }
                        };
                        let item = rt.railmod_box(*id).unwrap_or_else(|| {
                            let p = &rails.rails[k].points;
                            p.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), q| (lo.min(*q), hi.max(*q)))
                        });
                        rails.move_rail(k, to_now, item);
                        if mask == ssx3_rider::rail::RAIL {
                            rails.set_owner(k, (*l, *id), named);
                            in_motion.insert((*l, *id));
                        }
                    }
                }
            }
        }
        for id in self.in_motion.difference(&in_motion) {
            world.set_motion(*id, None);
        }
        for id in &in_motion {
            world.set_motion(*id, self.runtimes.get(&id.0).and_then(|rt| rt.object_motion(id.1)));
        }
        self.in_motion = in_motion;
        // Off: what the scripts turned off, and an instance whose entry
        // doesn't collide unless an Object made it (`Runtime::collide_on`;
        // the collision world builds those off, `collide::from_world`).
        let now: HashSet<ObjectId> = self.runtimes.iter().flat_map(|(l, rt)| rt.collision_off().map(move |id| (*l, id))).collect();
        let on: HashSet<ObjectId> = self.runtimes.iter().flat_map(|(l, rt)| rt.collide_on.iter().map(move |id| (*l, *id))).collect();
        let latent = |id: &ObjectId| self.runtimes.get(&id.0).is_some_and(|rt| rt.entry_flags(id.1) & 0x60 == 0);
        let was = |id: &ObjectId| self.off.contains(id) || (latent(id) && !self.on.contains(id));
        let is = |id: &ObjectId| now.contains(id) || (latent(id) && !on.contains(id));
        let changed: Vec<(ObjectId, bool)> = now.iter().chain(&self.off).chain(&on).chain(&self.on).filter(|id| was(id) != is(id)).map(|id| (*id, is(id))).collect();
        for (id, off) in changed {
            world.set_off(id, off);
        }
        (self.off, self.on) = (now, on);
        let now: HashSet<(u8, u32)> = self.runtimes.iter().flat_map(|(l, rt)| rt.splines_off.iter().map(move |s| (*l, *s))).collect();
        // Off takes the spline's segments out of the grid, from every query.
        for s in now.difference(&self.rails_off) {
            world.rails.set_off(*s, true);
            world.stalls.set_off(*s, true);
        }
        for s in self.rails_off.difference(&now) {
            world.rails.set_off(*s, false);
            world.stalls.set_off(*s, false);
        }
        self.rails_off = now;
        // A MagnetModifier takes the rider's query over with its moving
        // bounds, its place ± its reach (`magnet_query`, `0x357000`).
        let boxes: HashMap<ObjectId, (Vec3, Vec3)> =
            self.runtimes.iter().flat_map(|(l, rt)| rt.magnets.iter().map(move |(id, m)| ((*l, *id), (m.pos - Vec3::splat(m.reach), m.pos + Vec3::splat(m.reach))))).collect();
        for id in self.boxed.iter().filter(|id| !boxes.contains_key(id)) {
            world.set_query_box(*id, None);
        }
        for (id, corners) in &boxes {
            world.set_query_box(*id, Some(*corners));
        }
        self.boxed = boxes.keys().copied().collect();
        // The objects that move (the crash bags' RollerModifiers).
        let rolling: HashSet<ObjectId> = self.runtimes.iter().flat_map(|(l, rt)| rt.rollers.keys().map(move |id| (*l, *id))).collect();
        for id in self.rolling.difference(&rolling) {
            world.set_rolling(*id, false);
        }
        for id in &rolling {
            world.set_rolling(*id, true);
        }
        self.rolling = rolling;
    }

    /// Calls the handler kept under `name` in each location's scripts (the
    /// race's `StartlightBegin` and `StartgateOpen`).
    pub fn fire(&mut self, name: &str) {
        for l in self.locations() {
            self.fire_in(l, name);
        }
    }

    /// [`Scripts::fire`] in one location's scripts.
    pub fn fire_in(&mut self, location: u8, name: &str) {
        self.lend(location, |rt| rt.fire(name));
    }

    /// A handler by its name's hash in one location's scripts (a
    /// cinematic's cue list, `0x280610`).
    pub fn fire_hash_in(&mut self, location: u8, hash: u32) {
        self.lend(location, |rt| rt.fire_hash(hash));
    }

    /// What the riders told world objects this tick
    /// ([`ssx3_rider::object::ObjectPush`], taken from each board): a rail's
    /// names its instance and model object, a part its instance and part;
    /// an AnimTeeter's takes it (`teeter_push`), every other class nothing.
    pub fn push_objects<'a>(&mut self, world: &CollisionWorld, boards: impl IntoIterator<Item = &'a mut ssx3_rider::board::Board>) {
        use ssx3_rider::object::Pushed;
        for b in boards {
            for push in std::mem::take(&mut b.outbox.pushes) {
                let (instance, object) = match push.on {
                    Pushed::Rail(k) => match world.rails.owner(k) {
                        Some(owner) => owner,
                        None => continue,
                    },
                    Pushed::Part(source) => (source.instance, i32::from(source.part)),
                };
                if let Some(rt) = self.runtimes.get_mut(&instance.0) {
                    rt.teeter_push(instance.1, object, push.point, push.force);
                }
            }
        }
    }

    /// The riders as the Boosts will meet them in the scripts' next tick
    /// (native 7, `boost_tick` `0x341098`, each in its place in group 1's
    /// list: [`Runtime::tick_boost`]): each rider's velocity, the
    /// instances its last instance contact hit (its interface's `+0x1C`,
    /// `Rider+0x5B8`, [`ssx3_rider::board::Contacts::hit_instances`]) and whether a
    /// person rides it. The pushes are given back to the boards by
    /// [`Scripts::apply_effects`], before the riders' next step as the
    /// game's group 1 tick gives them.
    ///
    /// [`Runtime::tick_boost`]: ssx3_script::world::Runtime::tick_boost
    pub fn apply_boosts<'a>(&mut self, _world: &CollisionWorld, boards: impl Iterator<Item = &'a mut ssx3_rider::board::Board>) {
        self.boost_riders = boards.map(|b| BoostRider { vel: b.vel, hits: b.contacts.hit_instances.clone(), human: b.human, pushed: false }).collect();
    }

    /// The velocities the Boosts pushed in the scripts' last tick, given
    /// back to the boards [`Scripts::apply_boosts`] took them from (in the
    /// same order).
    pub fn give_boosts<'a>(&mut self, boards: impl IntoIterator<Item = &'a mut ssx3_rider::board::Board>) {
        for (r, b) in std::mem::take(&mut self.boost_riders).into_iter().zip(boards) {
            if r.pushed {
                b.vel = r.vel;
            }
        }
    }

    /// The camera shakes the scripts asked since the last call (native 91):
    /// the player's index and the distance, for its camera's row 0.
    pub fn take_cam_shakes(&mut self) -> Vec<(usize, f32)> {
        self.runtimes.values_mut().flat_map(|rt| std::mem::take(&mut rt.cam_shakes)).collect()
    }

    /// The lightning strikes the scripts asked since the last call
    /// (native 92).
    pub fn take_lightnings(&mut self) -> u32 {
        self.runtimes.values_mut().map(|rt| std::mem::take(&mut rt.lightnings)).sum()
    }

    /// What the scripts did to riders since the last call (native 27).
    pub fn take_effects(&mut self) -> Vec<(usize, ssx3_script::world::RiderEffect)> {
        self.runtimes.values_mut().flat_map(|rt| std::mem::take(&mut rt.rider_effects)).collect()
    }

    /// Applies the scripts' rider effects to a race: the boost pads' timers,
    /// the reset planes' resets.
    pub fn apply_effects(&mut self, race: &mut crate::race::Race) {
        use ssx3_script::world::RiderEffect;
        // The Boosts' pushes in this tick (group 1's, before the touches'
        // scripts).
        self.give_boosts(race.racers.iter_mut().map(|r| &mut r.board));
        for (k, e) in self.take_effects() {
            let Some(r) = race.racers.get_mut(k) else { continue };
            match e {
                RiderEffect::SpeedBoost(t) => r.board.boosts.speed_boost += t,
                RiderEffect::TrickBoost(t) => r.board.boosts.trick_boost += t,
                RiderEffect::Reset => race.script_reset(k),
                RiderEffect::Teleport(m) => race.teleport(k, m),
                RiderEffect::Respawn(m) => race.respawn_at(k, m),
                RiderEffect::Shade => r.shade = true,
                RiderEffect::RideState(s) => self.ride_states.push((k, s)),
                RiderEffect::Zone(m) => self.zones.push((k, m)),
                // `group_collect`: sound 5 for the rider
                // (`sound_rider_effect`), then the saved game and the credit.
                RiderEffect::Collect { group, index } => {
                    r.tricks.posts.push(ssx3_rider::trick::Post::Sound(ssx3_rider::trick::TrickSound::Effect { kind: 5, amount: 1.0 }));
                    self.collects.push((k, group, index));
                }
                // Kind 3 a multiplier in the air or on a rail, 4 a meter
                // gain, 6 points (`docs/code/scripts.md`, *Rider effects*).
                RiderEffect::Meter(3, v) => {
                    use crate::camera::Mode;
                    if matches!(r.board.physics_mode(), Mode::Air | Mode::Rail) {
                        r.tricks.multiplier_pickup(v);
                    }
                }
                RiderEffect::Meter(4, v) => r.tricks.world_meter(v),
                RiderEffect::Meter(6, v) => r.tricks.add_points(v),
                RiderEffect::Meter(..) => {}
            }
        }
    }

    /// A rider touched an instance part ([`CollisionWorld::touched`]).
    pub fn touch(&mut self, source: Source) {
        self.touch_by(source, 0, true);
    }

    /// Rider `rider` touched an instance part (`player`: driven by a person).
    pub fn touch_by(&mut self, source: Source, rider: usize, player: bool) {
        self.touch_with(source, rider, player, Touch::default());
    }

    /// [`Scripts::touch_by`] with what the touch carries ([`touch_record`]).
    pub fn touch_with(&mut self, source: Source, rider: usize, player: bool, touch: Touch) {
        self.lend(source.instance.0, |rt| rt.touch_with(source.instance.1, rider, player, touch));
    }
}

/// What a rider's touch carries: the rider's
/// ([`ssx3_rider::object::touch_record`]).
pub use ssx3_rider::object::touch_record;
