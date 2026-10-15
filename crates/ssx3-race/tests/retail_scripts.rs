//! The world scripts and the riding together on Snow Jam (location 8, from
//! `extracted/`; skipped without it).

use ssx3_formats::world::{World, names::Names};
use ssx3_race::scripted::Scripts;
use ssx3_rider::collide;

/// The world's files, less their extension, in the checkout holding
/// `extracted/` (`SSX3_ROOT`, for a worktree, else this one).
fn bam() -> std::path::PathBuf {
    let root = std::env::var_os("SSX3_ROOT").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), std::path::PathBuf::from);
    root.join("extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam")
}

#[test]
fn the_falling_billboard_becomes_a_rail() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let mut world = collide::from_world(&w, &names);
    let mut scripts = Scripts::new(&w, |l| l == 8);
    // Riding into the backcountry volume beside it (instance 2467): the
    // billboard (1643) falls over 1.33 s, and two splines become rails on
    // it (91, its top edge, and 90).
    let source = collide::Source { instance: (8, 2467), part: 0, block: None };
    scripts.touch(source);
    scripts.step(&[], Some(&mut world));
    let edge = world.rails.attached((8, 91)).expect("the top edge is a rail");
    assert!(world.rails.attached((8, 90)).is_some());
    let before = world.rails.rails[edge].points.clone();
    for _ in 0..100 {
        scripts.step(&[], Some(&mut world));
    }
    let after = &world.rails.rails[edge].points;
    let drop = before.iter().zip(after).map(|(a, b)| a.z - b.z).fold(0.0, f32::max);
    assert!(drop > 300.0, "the edge came down {drop} cm");
}

#[test]
fn a_rider_tips_the_log_teeter() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let mut world = collide::from_world(&w, &names);
    let mut scripts = Scripts::new(&w, |l| l == 8);
    let instances = names.by_name(ssx3_formats::world::names::list::INSTANCES);
    let log = instances["mdl_ARA1_logteetera_3000"];
    let inst = &w.instances.iter().find(|(_, i)| i.id == log).unwrap().1;
    let at = glam::Vec3::new(inst.matrix[3][0], inst.matrix[3][1], inst.matrix[3][2]);
    // Near it, its activation makes it an AnimTeeter with three rails on
    // its object 1.
    scripts.step(&[at], Some(&mut world));
    let rt = &scripts.runtimes[&8];
    assert!(rt.teeters.contains_key(&log.1));
    assert_eq!(rt.rail_mods[&log.1].iter().map(|r| r.1).collect::<Vec<_>>(), vec![1, 1, 1]);
    let rail = world.rails.attached((8, 128)).expect("its rail");
    let before = world.rails.rails[rail].points.clone();
    // A rider at one end for two seconds tips it (and its rails) one way:
    // its weight on the rail each tick (`rail_step`'s `+0x15C`).
    let end = world.rails.rails[rail].length() * 0.95;
    let mut board = ssx3_rider::board::Board::spawn(&world, at, glam::Vec3::X);
    let mut fastest = 0.0f32;
    for tick in 0..120 {
        let point = world.rails.rails[rail].at(end);
        board.outbox.pushes.push(ssx3_rider::object::ObjectPush { on: ssx3_rider::object::Pushed::Rail(rail), point, force: glam::Vec3::new(0.0, 0.0, -980.0) });
        scripts.push_objects(&world, std::iter::once(&mut board));
        scripts.step(&[at], Some(&mut world));
        // The rail's hits take the teeter's motion (`anim_rail_motion`):
        // near the tick's move of the rail's point (the motion is the
        // tracks' rate at the new time, the move a step's chord; the first
        // tick places the rail on the teeter's pose).
        let moved = world.rails.rails[rail].at(end) - point;
        let motion = world.rail_motion(rail, world.rails.rails[rail].at(end));
        // At an end it stepped onto, its rate is 0 (`0x341F98`).
        let t = scripts.runtimes[&8].teeters[&log.1];
        let inside = t.start < t.time && t.time < t.end;
        if tick > 0 && inside && moved.length() > 0.5 {
            assert!((motion * ssx3_race::sim::DT - moved).length() < 0.35 * moved.length(), "motion {motion} a tick {}, moved {moved}", motion * ssx3_race::sim::DT);
        }
        fastest = fastest.max(motion.length());
    }
    let t = scripts.runtimes[&8].teeters[&log.1];
    assert!(t.time > t.start, "{t:?}");
    assert!(fastest > 30.0, "the rail's point moved at {fastest} cm/s at most");
    let moved = before.iter().zip(&world.rails.rails[rail].points).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
    assert!(moved > 10.0, "the rail moved {moved} cm");
}

#[test]
fn collectables_fly_to_the_player() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 8).unwrap();
    // Free ride (mode byte 0x535611 clear): in a race the collectables are
    // taken away (native 38).
    let mut scripts = Scripts::new_in(&w, |l| l == 8, [0, 0, 0]);
    let ids = names.by_id(ssx3_formats::world::names::list::INSTANCES);
    // Activation near every collectable gives each a magnet.
    let spots: Vec<(u32, glam::Vec3)> = w
        .instances
        .iter()
        .filter(|(_, i)| ids.get(&i.id).is_some_and(|n| n.contains("collecta")))
        .map(|(_, i)| (i.id.1, glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])))
        .collect();
    scripts.step(&spots.iter().map(|s| s.1).collect::<Vec<_>>(), None);
    let rt = &scripts.runtimes[&8];
    let (id, at) = *spots.iter().find(|(id, _)| rt.magnets.contains_key(id)).expect("a collectable with a magnet");
    let source = collide::Source { instance: (8, id), part: 0, block: None };
    // An AI rider's touch does nothing; the player's makes it theirs, and
    // that touch doesn't count either.
    scripts.touch_by(source, 3, false);
    assert_eq!(scripts.runtimes[&8].magnets[&id].rider, None);
    scripts.touch_by(source, 0, true);
    assert_eq!(scripts.runtimes[&8].magnets[&id].rider, Some(0));
    assert!(!scripts.runtimes[&8].debounces.contains_key(&id));
    // It flies to the player 6 m off, faster and faster, and arrives.
    let player = at + glam::Vec3::new(600.0, 0.0, 100.0);
    let mut ticks = 0;
    while !scripts.runtimes[&8].magnets[&id].done && ticks < 120 {
        scripts.step_riders(&[player], &[player], None);
        ticks += 1;
    }
    let m = scripts.runtimes[&8].magnets[&id];
    assert!(m.done && m.pos.distance(player) < 50.0 && ticks > 5, "{m:?} after {ticks} ticks");
    // Now the player's touch counts: its event 2 runs (and ends in a Debounce).
    scripts.take_effects();
    scripts.touch_by(source, 0, true);
    assert!(scripts.runtimes[&8].debounces.contains_key(&id));
    // Its native 39 took it: the group's member, by its place.
    let g = scripts.group.clone().expect("Snow Jam's group");
    let index = g.members.iter().position(|&m| m == (8, id)).expect("a member") as u32;
    let effects = scripts.take_effects();
    assert!(effects.contains(&(0, ssx3_script::world::RiderEffect::Collect { group: g.id, index })), "{effects:?}");
    // A saved game with it found: in World Circuit it is gone as the scripts
    // start (native 38), the others kept.
    let mut masks = vec![0u64; 23];
    masks[g.id as usize] |= 1 << index;
    let collected = ssx3_script::world::Collected { event: 0, masks };
    let again = Scripts::new_with_save(&w, |l| l == 8, [4, 0, 12], 0, &collected);
    let rt = &again.runtimes[&8];
    assert!(matches!(rt.objects.get(&id), Some(ssx3_script::world::ObjectKind::DeadNode)));
    assert_eq!(g.members.iter().filter(|m| matches!(rt.objects.get(&m.1), Some(ssx3_script::world::ObjectKind::DeadNode))).count(), 1);
}

#[test]
fn boost_pads_and_reset_planes_act_on_their_rider() {
    use ssx3_script::world::RiderEffect;
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let mut scripts = Scripts::new(&w, |l| l == 8);
    let ids = names.by_id(ssx3_formats::world::names::list::INSTANCES);
    let find = |prefix: &str| *ids.iter().filter(|(id, n)| id.0 == 8 && n.starts_with(prefix)).map(|(id, _)| id).min().unwrap();
    let touch = |scripts: &mut Scripts, id: (u8, u32), rider: usize| {
        scripts.touch_by(collide::Source { instance: id, part: 0, block: None }, rider, rider == 0);
        scripts.take_effects()
    };
    // Activation first (the boosts' event 1 sets them up).
    let at = |id: (u8, u32)| {
        let m = w.instances.iter().find(|(_, i)| i.id == id).unwrap().1.matrix;
        glam::Vec3::new(m[3][0], m[3][1], m[3][2])
    };
    let (speed, trick, reset) = (find("mdl_ARA1_speedboost"), find("mdl_ARA1_trickboost"), find("mdl_ARA1_Reset_Plane"));
    scripts.step(&[at(speed), at(trick), at(reset)], None);
    assert_eq!(touch(&mut scripts, speed, 2), vec![(2, RiderEffect::SpeedBoost(5.0))]);
    assert_eq!(touch(&mut scripts, trick, 0), vec![(0, RiderEffect::TrickBoost(5.0))]);
    assert_eq!(touch(&mut scripts, reset, 3), vec![(3, RiderEffect::Reset)]);
}

/// The events' start volumes (native 67): touching a `RaceRideState`
/// volume asks for its event's ride state; Snow Jam's is a race (2).
#[test]
fn the_start_volumes_ask_for_their_ride_state() {
    use ssx3_script::world::RiderEffect;
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let ids = names.by_id(ssx3_formats::world::names::list::INSTANCES);
    let w = World::load(&ssb, |_| true).unwrap();
    let mut found = Vec::new();
    for modes in [[0, 1, 0], [4, 0, 12]] {
        let mut scripts = Scripts::new_in(&w, |_| true, modes);
        for (id, n) in ids.iter().filter(|(_, n)| n.contains("RideState")) {
            scripts.touch_by(collide::Source { instance: *id, part: 0, block: None }, 0, true);
            for (_, e) in scripts.take_effects() {
                if let RiderEffect::RideState(s) = e {
                    found.push((modes[0], n.to_string(), s));
                }
            }
        }
    }
    // Fourteen events' volumes and the throne's three free ride ones, the
    // same in a race's mode bytes as in free ride's.
    assert_eq!(found.len(), 34, "{found:?}");
    assert!(found.iter().any(|(m, n, s)| *m == 4 && n.contains("ARA1") && *s == 2), "{found:?}");
    assert!(found.iter().any(|(_, n, s)| n.contains("EBC3_FreeRideState") && *s == 1), "{found:?}");
}

/// The transport's spot on Snow Jam (`rider_reset_to_start` with kind 2,
/// id 1): a record of the course's own.
#[test]
fn the_transport_spot_on_snow_jam() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let course = ssx3_race::line::course(&w, 8).unwrap();
    // Eight, ids 0–7 along the course; spot 1 some 200 m before the grid's
    // first slot.
    assert_eq!(course.spots.len(), 8);
    let (spot, _) = course.spot(1).unwrap();
    let d = spot.distance(course.starts[0].0);
    assert!((15_000.0..25_000.0).contains(&d), "{d}");
}

/// The tunnel on location 30 (native 74): touching its volume puts the
/// toucher in shade for the tick.
#[test]
fn the_tunnel_shades_its_toucher() {
    use ssx3_script::world::RiderEffect;
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let w = World::load(&ssb, |l| l == 30).unwrap();
    let mut scripts = Scripts::new(&w, |l| l == 30);
    let mut shaded = Vec::new();
    for (_, inst) in w.instances.iter().filter(|(_, i)| i.id.0 == 30) {
        scripts.touch_by(collide::Source { instance: inst.id, part: 0, block: None }, 4, false);
        if scripts.take_effects().contains(&(4, RiderEffect::Shade)) {
            shaded.push(inst.id.1);
        }
    }
    assert!(!shaded.is_empty());
}

/// The road flares (natives 105 and 106): one emitter in the manager's
/// slot 0, drawn at each of the ten flare posts on Snow Jam.
#[test]
fn the_road_flares_share_one_emitter() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let mut scripts = Scripts::new(&w, |l| l == 8);
    let everywhere: Vec<glam::Vec3> = w.instances.iter().map(|(_, i)| glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])).collect();
    scripts.step(&everywhere, None);
    let rt = &scripts.runtimes[&8];
    let flares = rt.multi[0].as_ref().expect("slot 0 is made");
    assert_eq!(flares.instances.len(), 10);
    assert_eq!((flares.emitter.params.count, flares.emitter.params.texture), (10, 28));
    assert_eq!(flares.emitter.particles().len(), 10);
    assert!(rt.multi[1..].iter().all(Option::is_none));
}

/// The crowds (native 88) on location 48: the stands' front rows show the
/// flipbook (three meshes of each stand), and some crowds are listed for
/// camera flashes, which come while the scripts run.
#[test]
fn the_crowds_cheer_and_flash() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let w = World::load(&ssb, |l| l == 48).unwrap();
    let mut scripts = Scripts::new(&w, |l| l == 48);
    let everywhere: Vec<glam::Vec3> = w.instances.iter().map(|(_, i)| glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])).collect();
    scripts.step(&everywhere, None);
    let crowds = &scripts.runtimes[&48].crowds;
    assert!(crowds.meshes.contains(&(116, 1, 0)) && crowds.meshes.contains(&(116, 1, 2)));
    assert_eq!(crowds.slots.iter().filter(|s| s.0.is_some()).count(), 21);
    let mut flashes = 0;
    for _ in 0..600 {
        scripts.step(&everywhere, None);
        flashes += scripts.runtimes[&48].crowds.flashes.iter().filter(|f| f.left == 3).count();
    }
    assert!(flashes > 50, "{flashes} flashes in 10 s");
}

/// The falling trees' rails on location 32 (native 35): off at
/// activation, back on once the trees have been set falling (here every
/// instance is touched).
#[test]
fn the_fallen_trees_become_rails() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 32).unwrap();
    let everywhere: Vec<glam::Vec3> = w.instances.iter().map(|(_, i)| glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])).collect();
    // Whether a touched tree falls hangs on a random number (native 77):
    // the first seed that sets every tree going.
    for seed in 1..64 {
        let mut world = collide::from_world(&w, &names);
        let mut scripts = Scripts::new(&w, |l| l == 32);
        let mut rand = ssx3_rider::rand::Rand::seeded(seed);
        let fell = scripts.with_rand(&mut rand, |scripts| {
            scripts.step(&everywhere, Some(&mut world));
            assert_eq!(scripts.runtimes[&32].splines_off, (64..=69).collect());
            let k = world.rails.rails.iter().position(|r| r.spline == Some((32, 64))).unwrap();
            let p = world.rails.rails[k].points[1];
            assert!(world.rails.nearest(p, 10.0, None).is_none());
            for (_, i) in &w.instances {
                for part in 0..4 {
                    scripts.touch(collide::Source { instance: (32, i.id.1), part, block: None });
                }
            }
            for _ in 0..600 {
                scripts.step(&everywhere, Some(&mut world));
            }
            if scripts.runtimes[&32].splines_off.is_empty() {
                assert_eq!(world.rails.nearest(p, 10.0, None).map(|h| world.rails.rails[h.rail].spline), Some(Some((32, 64))));
                return true;
            }
            false
        });
        if fell {
            return;
        }
    }
    panic!("no seed set the trees falling");
}

/// The one-way volumes between the courses (native 7): every Boost is
/// mode 2; inside one, a rider going against its direction is pushed back
/// (2778 × 0.9 cm/s² along it), one going with it is left alone.
#[test]
fn one_way_volumes_push_back() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 3).unwrap();
    let world = collide::from_world(&w, &names);
    let mut scripts = Scripts::new(&w, |l| l == 3);
    let everywhere: Vec<glam::Vec3> = w.instances.iter().map(|(_, i)| glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])).collect();
    for _ in 0..61 {
        scripts.step(&everywhere, None);
    }
    let rt = &scripts.runtimes[&3];
    let &(id, boost) = rt.boosts.first().expect("a one-way volume");
    assert!(rt.boosts.iter().all(|(_, b)| b.mode == 2 && (b.speed + 2778.0).abs() < 1.0 && b.active()));
    let d = boost.direction.unwrap();
    // A person's rider whose instance contact hit it (`Rider+0x5B8`).
    let o = rt.instance_place(id).unwrap();
    let mut board = ssx3_rider::board::Board::spawn(&world, o, glam::Vec3::X);
    board.human = true;
    board.contacts.hit_instances = vec![(3, id)];
    // The boosts push in their places in group 1's list, in the scripts'
    // tick.
    let mut tick = |board: &mut ssx3_rider::board::Board| {
        scripts.apply_boosts(&world, std::iter::once(&mut *board));
        scripts.step(&everywhere, None);
        scripts.give_boosts(std::iter::once(board));
    };
    // Against the way: pushed back along the given direction (−d).
    board.vel = d * 1000.0;
    tick(&mut board);
    let gained = (board.vel - d * 1000.0).dot(-d);
    assert!((gained - 2778.0 * 0.9 / 60.0).abs() < 0.5, "{gained}");
    // With it: nothing.
    board.vel = -d * 1000.0;
    tick(&mut board);
    assert_eq!(board.vel, -d * 1000.0);
    // An AI rider: a mode-2 boost passes over it (its interface's `+0x4C`).
    board.human = false;
    board.vel = d * 1000.0;
    tick(&mut board);
    assert_eq!(board.vel, d * 1000.0);
}

/// ParentModifiers (native 18): on location 23 the blimp's ad (instance
/// 604) rides the flying blimp (903), placed on its object 0; at rest
/// it sits where it was placed.
#[test]
fn the_blimp_carries_its_ad() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let w = World::load(&ssb, |l| l == 23).unwrap();
    let mut scripts = Scripts::new(&w, |l| l == 23);
    let rt = &scripts.runtimes[&23];
    assert_eq!(rt.rest_poses(903).unwrap()[0].w_axis, rt.instance_matrix(604).unwrap().w_axis);
    let everywhere: Vec<glam::Vec3> = w.instances.iter().map(|(_, i)| glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])).collect();
    for _ in 0..60 {
        scripts.step(&everywhere, None);
    }
    let rt = &scripts.runtimes[&23];
    assert_eq!(rt.followers.get(&604).map(|f| (f.0, f.1)), Some((903, 0)));
    let ad = rt.follower_matrix(604).unwrap();
    assert_eq!(ad, rt.poses(903).unwrap()[0]);
    assert!(ad.w_axis.distance(rt.instance_matrix(604).unwrap().w_axis) > 100.0);
    assert!(rt.moving().any(|id| id == 604));
}

/// The fireworks' trails on Snow Jam (native 26): set off by touch, each
/// rocket gets a dynamic emitter riding its model object, whose particles
/// stretch out behind it as it flies; eight from the touches, five more
/// from the fireworks' timers as their animations pass the frames their
/// event 5 scripts wait for (native 55).
#[test]
fn rockets_leave_trails() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let w = World::load(&ssb, |l| l == 8).unwrap();
    let mut scripts = Scripts::new(&w, |l| l == 8);
    let everywhere: Vec<glam::Vec3> = w.instances.iter().map(|(_, i)| glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])).collect();
    scripts.step(&everywhere, None);
    assert!(scripts.runtimes[&8].dynamic_emitters.is_empty());
    for (_, i) in &w.instances {
        for part in 0..4 {
            scripts.touch(collide::Source { instance: (8, i.id.1), part, block: None });
        }
    }
    for _ in 0..60 {
        scripts.step(&everywhere, None);
    }
    assert_eq!(scripts.runtimes[&8].dynamic_emitters.len(), 13);
    let trails: Vec<u32> = scripts.runtimes[&8].dynamic_emitters.iter().map(|e| e.0).collect();
    // Each trail stretches out behind its rocket, then stops: a rocket on
    // a spline ends at its end (`wrapper_tick`), whose event 4 bursts it
    // (native 16: a Particle object over the rocket, which takes the trail
    // and stops it); the timers' at their animations' end, whose event 4
    // stops them (native 69). The last particles age out and the trails
    // and the bursts end; the Particle objects stay (a spent modifier
    // stays in its list, `particle_object_tick`), holding the rockets.
    let mut stretched = std::collections::HashSet::new();
    let mut bursts = std::collections::HashSet::new();
    for _ in 0..60 * 20 {
        scripts.step(&everywhere, None);
        let rt = &scripts.runtimes[&8];
        for (id, e) in &rt.dynamic_emitters {
            let ps = e.particles();
            let lo = ps.iter().fold(glam::Vec3::splat(f32::MAX), |a, p| a.min(p.pos));
            let hi = ps.iter().fold(glam::Vec3::splat(f32::MIN), |a, p| a.max(p.pos));
            if (hi - lo).length() > 100.0 {
                stretched.insert(*id);
            }
        }
        for (id, _) in rt.emitters.iter().filter(|(id, e)| trails.contains(id) && e.params.duration >= 0.0) {
            bursts.insert(*id);
        }
    }
    let rt = &scripts.runtimes[&8];
    assert_eq!(stretched.len(), 13);
    assert_eq!(bursts.len(), 10);
    assert!(rt.dynamic_emitters.is_empty());
    assert_eq!(trails.iter().filter(|id| matches!(rt.objects.get(id), Some(ssx3_script::world::ObjectKind::Particle))).count(), 10);
}

/// The challenge group (natives 37, 38): location 42's 44 collectables
/// are taken away in a race, out of the collision too.
#[test]
fn collectables_go_in_a_race() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let w = World::load(&ssb, |l| l == 42).unwrap();
    let mut scripts = Scripts::new(&w, |l| l == 42);
    let everywhere: Vec<glam::Vec3> = w.instances.iter().map(|(_, i)| glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])).collect();
    scripts.step(&everywhere, None);
    let rt = &scripts.runtimes[&42];
    let g = scripts.group.as_ref().expect("a group");
    assert_eq!((g.value, g.members.len()), (44, 44));
    let off: Vec<u32> = rt.collision_off().collect();
    assert!(g.members.iter().all(|m| m.0 == 42 && off.contains(&m.1)));
}

/// The challenge group is the script manager's one place: every location's
/// group has the id 0, so the first location's start scripts make it and the
/// others' members join it after theirs (Snow Jam's event: a place for each
/// of its locations' collectables, in the locations' order).
#[test]
fn one_challenge_group_for_every_location() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let w = World::load(&ssb, |l| l == 8 || l == 11).unwrap();
    let scripts = Scripts::new_in(&w, |l| l == 8 || l == 11, [4, 0, 12]);
    let g = scripts.group.as_ref().expect("a group");
    // Location 8's 30, then 11's 30; the value the first's.
    assert_eq!((g.id, g.value, g.members.len()), (0, 30, 60));
    assert!(g.members[..30].iter().all(|m| m.0 == 8) && g.members[30..].iter().all(|m| m.0 == 11));
}

/// A crash bag (location 5, instance 9; native 15): the rider's sphere
/// meets its sphere tree and touches it; the touch kicks it along the
/// rider's way and up, it lands on the slope, rolls and comes to rest on
/// it, its collision with it. Touching it again does nothing.
#[test]
fn crash_bags_are_knocked_and_roll_to_rest() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 5).unwrap();
    let mut world = collide::from_world(&w, &names);
    let mut scripts = Scripts::new(&w, |l| l == 5);
    let bag = (5, 9);
    let tree = world.tree(bag, 0).expect("its sphere tree").clone();
    let (centre, radius) = (tree.centre(), tree.radius());
    assert!((radius - 135.87).abs() < 0.1);
    scripts.step(&[centre], Some(&mut world));
    // A rider coming along +x at the tree's height: its leaves (five
    // levels, 12.5 cm round at the last) meet the rider's sphere before
    // its root's centre does.
    let (src, contact) = (0..40).find_map(|k| world.touched(centre - glam::Vec3::X * (190.0 - 5.0 * k as f32), 50.0)).expect("the bag is touched");
    assert_eq!(src.instance, bag);
    assert!(contact.depth > 0.0 && contact.normal.x < -0.5, "{contact:?}");
    let touch = ssx3_script::world::Touch { point: contact.point, dir: glam::Vec3::X, normal: contact.normal, speed: 1500.0 };
    scripts.touch_with(src, 0, true, touch);
    let body = scripts.runtimes[&5].rollers.get(&bag.1).expect("a RollerModifier").clone();
    assert_eq!(body.v, glam::Vec3::new(750.0, 0.0, 600.0));
    let mut ticks = 0;
    let mut top = f32::MIN;
    while scripts.runtimes[&5].rollers[&bag.1].clock < 11.0 && ticks < 900 {
        scripts.step(&[centre], Some(&mut world));
        top = top.max(scripts.runtimes[&5].rollers[&bag.1].x.z);
        ticks += 1;
    }
    let body = &scripts.runtimes[&5].rollers[&bag.1];
    assert!(body.clock >= 11.0, "at rest after {ticks} ticks: {body:?}");
    // Up and away along the kick; its query meets the terrain and tagged
    // parts only (`world_query_pick`, instances in mode 2), so the untagged
    // objects round it don't stop it. Its tree in the collision world went
    // with it.
    assert!(top > centre.z + 50.0 && body.x.x > centre.x + 300.0, "rose to {top}, ended at {:?} from {centre:?}", body.x);
    assert!(world.tree(bag, 0).unwrap().centre().distance(body.x) < 60.0);
    // A second touch leaves it be.
    let before = body.clone();
    scripts.touch_with(src, 0, true, touch);
    assert_eq!(scripts.runtimes[&5].rollers[&bag.1], before);
}

/// The avalanches (natives 93–96): location 6's precomputed paths bind to
/// its slide groups byte for byte, each path starting at its member's
/// place. Touching the trigger `ava2Trig` starts groups 12 and 14: their 24
/// pieces slide down the mountain trailing dust, shrink as they fade out,
/// and end.
#[test]
fn avalanches_slide_down_and_end() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let ids = names.by_name(ssx3_formats::world::names::list::INSTANCES);
    let w = World::load(&ssb, |l| l == 6).unwrap();
    let mut scripts = Scripts::new(&w, |l| l == 6);
    let everywhere: Vec<glam::Vec3> = w.instances.iter().map(|(_, i)| glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])).collect();
    scripts.step(&everywhere, None);
    let rt = scripts.runtimes.get_mut(&6).unwrap();
    assert!(rt.slides.bind());
    assert_eq!((rt.slides.groups.len(), rt.slides.groups.iter().map(|g| g.entries.len()).sum::<usize>()), (5, 46));
    for e in rt.slides.groups.iter().flat_map(|g| &g.entries) {
        let p = rt.instance_place(e.instance).unwrap();
        assert!(e.start.distance(p) < 1.0, "{} starts at {:?}, placed at {p:?}", e.instance, e.start);
    }
    let trigger = ids["mdl_ABC1_ava2Trig_1000"];
    scripts.touch(collide::Source { instance: trigger, part: 0, block: None });
    let rt = &scripts.runtimes[&6];
    let groups: Vec<i32> = rt.slides.slots.iter().map(|s| rt.slides.groups[s.group].id).collect();
    assert_eq!((groups, rt.slide_followers.len()), (vec![12, 14], 24));
    let start: Vec<(u32, glam::Vec3)> = rt.slide_followers.iter().map(|(id, m)| (*id, m.w_axis.truncate())).collect();
    for _ in 0..400 {
        scripts.step(&everywhere, None);
    }
    let rt = &scripts.runtimes[&6];
    let drop = start.iter().map(|(id, p)| p.z - rt.slide_followers[id].w_axis.z).fold(f32::MIN, f32::max);
    assert!(drop > 2000.0, "the debris came down {drop} cm");
    // Pieces with a dust record trail snow dust, tinted by their colour.
    let dust: Vec<usize> = rt.slides.slots.iter().flat_map(|s| &s.pieces).filter_map(|p| p.dust.as_ref()).map(|d| d.particles().len()).collect();
    assert!(!dust.is_empty() && dust.iter().sum::<usize>() > 100, "{dust:?}");
    let mut ticks = 400;
    while !scripts.runtimes[&6].slides.slots.is_empty() && ticks < 2000 {
        scripts.step(&everywhere, None);
        ticks += 1;
    }
    let rt = &scripts.runtimes[&6];
    assert!(rt.slides.slots.is_empty() && rt.slide_followers.is_empty(), "ended after {ticks} ticks");
}

/// The beams of location 16 (native 34): touching a phone booth beam sends
/// the rider to another instance's place, facing along its x axis, at the
/// speed it had.
#[test]
fn phone_booth_beams_teleport() {
    use ssx3_script::world::RiderEffect;
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let ids = names.by_id(ssx3_formats::world::names::list::INSTANCES);
    let w = World::load(&ssb, |l| l == 16).unwrap();
    let world = collide::from_world(&w, &names);
    let mut scripts = Scripts::new(&w, |l| l == 16);
    let beams: Vec<(u32, glam::Vec3)> = w
        .instances
        .iter()
        .filter(|(_, i)| ids.get(&(16, i.id.1)).is_some_and(|n| n.contains("phoneboothbeam")))
        .map(|(_, i)| (i.id.1, glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])))
        .collect();
    assert!(!beams.is_empty());
    let everywhere: Vec<glam::Vec3> = w.instances.iter().map(|(_, i)| glam::Vec3::new(i.matrix[3][0], i.matrix[3][1], i.matrix[3][2])).collect();
    scripts.step(&everywhere, None);
    let mut found = None;
    for &(id, at) in &beams {
        scripts.touch_by(collide::Source { instance: (16, id), part: 0, block: None }, 0, true);
        if let Some(&(0, RiderEffect::Teleport(m))) = scripts.take_effects().iter().find(|e| matches!(e.1, RiderEffect::Teleport(_))) {
            found = Some((at, m));
        }
    }
    let (at, m) = found.expect("a beam teleports");
    let to = m.w_axis.truncate();
    assert!(to.distance(at) > 1000.0, "beamed {:.0} cm", to.distance(at));
    // On a board moving at 20 m/s: it lands on the ground at the target
    // (2 m along its x axis for slot 0), facing that way, at 0.7 of the
    // speed: `rider_teleport` sets physics mode 0 (left and entered on the
    // same step, `ground_enter`'s share) before it takes the speed.
    let mut board = ssx3_rider::board::Board::spawn(&world, at, glam::Vec3::X);
    board.vel = board.heading * 2000.0;
    let x = m.x_axis.truncate();
    board.teleport(&world, to + x * 200.0, x);
    assert!(board.grounded && board.pos.truncate().distance((to + x * 200.0).truncate()) < 1.0, "{:?} vs {to:?}", board.pos);
    assert!((board.speed() - 1400.0).abs() < 1.0 && board.heading.truncate().normalize().dot(x.truncate().normalize()) > 0.99);
}

/// A location's scripts taken up as its blocks arrive (`race_location_loaded`:
/// the table alone, nothing run) and dropped as it goes
/// (`race_location_unloaded`).
#[test]
fn a_location_streamed_in_and_out_takes_its_scripts() {
    let dir = bam();
    let Ok(ssb) = std::fs::read(dir.with_extension("ssb")) else {
        eprintln!("no extracted world: skipped");
        return;
    };
    let names = Names::parse(&std::fs::read(dir.with_extension("psm")).unwrap(), &std::fs::read(dir.with_extension("phm")).unwrap()).unwrap();
    let w = World::load(&ssb, |l| l == 8 || l == 9).unwrap();
    let mut world = collide::from_world(&w, &names);
    let mut scripts = Scripts::new(&w, |l| l == 8);
    assert!(scripts.has_location(8) && !scripts.has_location(9));
    scripts.location_loaded(9);
    assert!(scripts.has_location(9));
    scripts.step(&[], Some(&mut world));
    scripts.location_unloaded(9, Some(&mut world));
    assert!(!scripts.has_location(9) && scripts.has_location(8));
}
