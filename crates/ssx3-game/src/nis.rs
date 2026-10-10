//! The race's cinematics in the game (`ssx3_ride::nis`; `docs/code/nis.md`):
//! the script engine with its files (`DATA/SCRIPTS/SCDAT.BIG`: the scripts'
//! counters, the event's choice table and the scripts it names) and the
//! places the event's NIS table marks; the race's flow calls on it
//! ([`Calls`], `ssx3_hud::flow::Cinematics`) and `crate::hud`'s tick runs
//! it after the state step, unless the game-state word holds it.

use std::path::Path;

use bevy::prelude::*;
use ssx3_formats::nis as files;
use ssx3_formats::world::World;
use ssx3_ride::collide::CollisionWorld;
use ssx3_ride::nis::{Library, Nis, WorldPlaces, mark_frame};
use ssx3_ride::rand::Rand;

/// The engine, what it has loaded, and what it reads of the race.
#[derive(Default)]
pub struct Cine {
    pub nis: Nis,
    pub lib: Library,
    /// `nis_cast_masks` (`0x27BAE0`), roles 3–20: the players (3–4), the AI
    /// riders (5–9), the others (10–14) and every rider (15–20), each its
    /// character's bit (`0x481520`).
    pub roles: [u32; 21],
    /// The race event's marks (its location's NIS table) as places.
    pub marks: Vec<Option<(Vec3, f32, f32)>>,
    /// The set-up's mode (`0x535611`: 0 World Circuit, 1 Quick Play).
    pub mode: usize,
    /// The engine's cuts as the camera last took them.
    pub cuts_seen: u32,
}

impl Cine {
    /// The engine at the race's load: `scmaster.dat`'s counters, the event
    /// `code`'s `scfilter<code>.dat` (`scriptengine_load_event_files`,
    /// `0x2788C0`) and every script it names (`%08d.big`'s `.isb`), the
    /// marks of `location`'s table; `characters` the riders' (you first).
    pub fn load(extracted: &Path, code: Option<&str>, w: &World, location: u8, characters: &[usize], mode: usize) -> Cine {
        let dir = extracted.join("DATA/SCRIPTS/SCDAT.BIG/data/scripts");
        let mut lib = Library::default();
        if let Ok(m) = std::fs::read(dir.join("scmaster.dat")).map_err(|e| e.to_string()).and_then(|d| files::parse_master(&d).map_err(|e| e.to_string())) {
            lib.counts = m.iter().map(|e| e.count).collect();
            lib.scripts = vec![None; m.len()];
        }
        if let Some(code) = code {
            match std::fs::read(dir.join(format!("scfilter{code}.dat"))).map_err(|e| e.to_string()).and_then(|d| files::parse_filter(&d).map_err(|e| e.to_string())) {
                Ok(f) => lib.filter = f,
                Err(e) => warn!("the cinematics' filter for {code}: {e}"),
            }
        }
        let wanted: Vec<usize> = lib.filter.situations.iter().flatten().map(|c| c.script as usize).collect();
        for k in wanted {
            if lib.scripts.get(k).is_some_and(Option::is_some) || k >= lib.scripts.len() {
                continue;
            }
            match std::fs::read(dir.join(format!("{k:08}.big/scr{k:08}.isb"))).map_err(|e| e.to_string()).and_then(|d| files::parse_script(&d).map_err(|e| e.to_string())) {
                Ok(s) => lib.scripts[k] = Some(std::sync::Arc::new(s)),
                Err(e) => warn!("cinematic {k}: {e}"),
            }
        }
        let table = w.nis_tables.iter().find(|(l, _)| *l == location).map(|(_, t)| t.clone()).unwrap_or_default();
        let marks = table
            .iter()
            .map(|m| {
                let (l, id) = (*m)?;
                let inst = w.instances.iter().find(|(il, i)| *il == l && i.id == (l, id)).map(|(_, i)| i)?;
                // The stored rows are a pure rotation; the port's carry the scale.
                let s = if inst.scale != 0.0 { inst.scale } else { 1.0 };
                let mut rows = inst.matrix;
                for r in rows.iter_mut().take(3) {
                    for v in r.iter_mut() {
                        *v /= s;
                    }
                }
                Some(mark_frame(rows))
            })
            .collect();
        let bit = |c: usize| 1u32 << c;
        let mut roles = [0u32; 21];
        if let Some(&you) = characters.first() {
            roles[3] = bit(you);
        }
        for (k, &c) in characters.iter().skip(1).take(5).enumerate() {
            roles[5 + k] = bit(c);
        }
        for (k, &c) in characters.iter().take(6).enumerate() {
            roles[15 + k] = bit(c);
        }
        Cine { nis: Nis::default(), lib, roles, marks, mode, cuts_seen: 0 }
    }
}

/// The race flow's calls on the engine (`ssx3_hud::flow::Cinematics`).
pub struct Calls<'a> {
    pub cine: &'a mut Cine,
    pub clock: &'a mut Rand,
    pub world: &'a CollisionWorld,
}

impl ssx3_hud::flow::Cinematics for Calls<'_> {
    fn queue_intro(&mut self, which: u32) {
        let c = &mut *self.cine;
        c.nis.queue_intro(which, c.mode, &c.lib, &c.roles, self.clock);
    }

    fn prepare(&mut self, ch: usize) {
        let c = &mut *self.cine;
        c.nis.prepare(ch, &c.lib, &c.roles, self.clock);
    }

    fn start(&mut self, ch: usize, with_transition: bool, now: bool) -> u8 {
        let c = &mut *self.cine;
        let places = WorldPlaces { marks: &c.marks, world: self.world };
        c.nis.start(ch, with_transition, now, &c.lib, &places)
    }

    fn stop(&mut self, ch: usize) {
        self.cine.nis.stop(ch, true);
    }

    fn status(&self, ch: usize) -> u8 {
        self.cine.nis.status(ch)
    }

    fn situation(&self, ch: usize, k: usize) -> u32 {
        self.cine.nis.situation(ch, k)
    }

    fn load_state(&self, ch: usize) -> u8 {
        self.cine.nis.load_state(ch)
    }

    fn waiting(&self) -> bool {
        self.cine.nis.waiting()
    }

    fn playing(&self) -> bool {
        self.cine.nis.playing
    }

    fn pause(&mut self, ch: usize, on: bool) {
        self.cine.nis.pause(ch, on);
    }

    fn count(&self, ch: usize) -> usize {
        self.cine.nis.count(ch)
    }

    fn letterbox_off(&mut self) {
        self.cine.nis.letterbox = Default::default();
    }

    fn skip_debounce(&mut self, n: i32) {
        self.cine.nis.set_skip_debounce(n);
    }
}

/// The letterbox's bars (`cCutSceneTransitionMan`'s screen window: the
/// viewport clipped to 0.125 of the screen from the top and 0.75 high,
/// `0x3765B0`), top and bottom.
#[derive(Component)]
pub struct Bar;

/// Each frame: the bars as far in as the letterbox is.
pub fn bars(ride: Option<Res<crate::ride::Ride>>, mut bars: Query<&mut Node, With<Bar>>) {
    let amount = ride.map_or(0.0, |r| r.cine.nis.letterbox.amount);
    let h = amount * ssx3_ride::nis::Letterbox::TOP * 100.0;
    for mut n in &mut bars {
        n.height = Val::Percent(h);
    }
}

/// The bars, black, over the 3D view.
pub fn spawn_bars(commands: &mut Commands) {
    for bottom in [false, true] {
        let mut node = Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(0.0), left: Val::Px(0.0), ..default() };
        if bottom {
            node.bottom = Val::Px(0.0);
        } else {
            node.top = Val::Px(0.0);
        }
        commands.spawn((node, BackgroundColor(Color::BLACK), Bar));
    }
}
