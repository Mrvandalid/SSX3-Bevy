//! Rides a line with the autopilot and reports how it went: the physics and
//! the collision checked against a whole real course, with no player.

use glam::Vec3;

use ssx3_rider::board::{Board, Events, Input, Tuning};
use ssx3_rider::collide::CollisionWorld;
use crate::ai::Brain;
use crate::line::{Autopilot, Course, Line};
use crate::scripted::Scripts;

/// The step the game crate uses too (the board's, [`ssx3_rider::board::DT`]).
pub use ssx3_rider::board::DT;

/// Why the rider was put back on the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Reset {
    /// Under 1.5 m/s for 3 s.
    Stuck,
    /// More than 40 m from the line and from the AI path for 2 s.
    Lost,
    /// In the air for 10 s.
    Fell,
    /// Less than 10 m of progress in 10 s.
    NoProgress,
    /// The world's scripts asked (a reset plane's touch, native 27).
    Script,
    /// On ground whose patch flags have bit 1
    /// ([`ssx3_rider::board::Events::reset_ground`]).
    Ground,
    /// The board asked: a crash ended lying still, or the game's wall
    /// count passed 4.5 ([`ssx3_rider::board::Events::respawn`]).
    Respawn,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Report {
    /// Distance to the finish along the line, and how far along it the rider got (cm).
    pub length: f32,
    pub progress: f32,
    pub finished: bool,
    /// Seconds ridden.
    pub time: f32,
    /// cm/s.
    pub mean_speed: f32,
    pub max_speed: f32,
    /// Times the board left the ground without an ollie, and the longest air (s).
    pub launches: usize,
    pub longest_air: f32,
    /// Wall contacts faster than 3 m/s into the wall.
    pub walls: usize,
    /// `(progress, rail name, seconds on it)` for each rail caught.
    pub rails: Vec<(f32, String, f32)>,
    /// `(progress, position, reason)` for each reset.
    pub resets: Vec<(f32, Vec3, Reset)>,
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        writeln!(
            f,
            "{} {:.0} of {:.0} m in {:.1} s; speed mean {:.1} m/s, max {:.1} m/s; {} launches, longest air {:.2} s; {} wall hits; {} rails ({:.1} s); {} resets",
            if self.finished { "finished:" } else { "stopped:" },
            self.progress / 100.0,
            self.length / 100.0,
            self.time,
            self.mean_speed / 100.0,
            self.max_speed / 100.0,
            self.launches,
            self.longest_air,
            self.walls,
            self.rails.len(),
            self.rails.iter().fold(0.0, |a, r| a + r.2),
            self.resets.len()
        )?;
        for (s, name, time) in &self.rails {
            writeln!(f, "  rail at {:.0} m for {time:.1} s: {name}", s / 100.0)?;
        }
        for (s, p, why) in &self.resets {
            writeln!(f, "  {why:?} at {:.0} m, game position ({:.0}, {:.0}, {:.0})", s / 100.0, p.x, p.y, p.z)?;
        }
        Ok(())
    }
}

/// A board on the line `s` cm along, nose along it, moving at `speed`.
pub fn place(world: &CollisionWorld, line: &Line, s: f32, speed: f32) -> Board {
    let dir = line.direction(s);
    let mut b = Board::spawn(world, line.at(s) + Vec3::Z * 200.0, dir);
    b.vel = b.heading * speed;
    b
}

/// One step of a ride, for logging.
pub struct Sample<'a> {
    /// Seconds since the start.
    pub time: f32,
    /// Progress along the line (cm).
    pub s: f32,
    pub board: &'a Board,
    pub input: Input,
    pub events: Events,
    pub world: &'a CollisionWorld,
}

impl Sample<'_> {
    /// The CSV columns [`Sample::csv`] writes. Units: s, cm, cm/s.
    pub const CSV_HEADER: &'static str = "t,s,x,y,z,vx,vy,vz,speed,grounded,air,nz,surface,height,steer,tuck,wall,rail";

    /// One CSV row: time, progress along the line, position, velocity, speed,
    /// grounded, air time, ground normal Z, surface, the spring's height,
    /// steer, tuck, the speed into a wall (0 if none) and the rail ridden
    /// (its index, −1 off rails).
    pub fn csv(&self) -> String {
        let (b, p, v) = (self.board, self.board.pos, self.board.vel);
        format!(
            "{:.4},{:.0},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{},{:.3},{:.3},{},{:.2},{:.2},{:.2},{:.0},{}",
            self.time,
            self.s,
            p.x,
            p.y,
            p.z,
            v.x,
            v.y,
            v.z,
            b.speed(),
            u8::from(b.grounded),
            b.air_time,
            b.normal.z,
            b.ground.surface,
            b.ground_mode.height,
            self.input.steer,
            self.input.tuck,
            self.events.wall.unwrap_or(0.0),
            b.rail.map_or(-1, |g| g.rail as i64)
        )
    }
}

/// Rides `course` from its start to the finish, for at most `max_time`
/// seconds, with the world's `scripts` if given (hiding objects, raising
/// touches; [`Scripts`]) and the anims if given (the pose the touchdown
/// tests, [`ssx3_rider::anim`]; no tricks here). `log` sees every step.
pub fn ride(world: &mut CollisionWorld, mut scripts: Option<&mut Scripts>, anims: Option<&ssx3_rider::anim::Library>, course: Course, tuning: &Tuning, max_time: f32, mut log: impl FnMut(&Sample)) -> Report {
    let length = course.finish;
    let course_start = course.starts.first().copied();
    // The game's AI rides (`crate::ai`); the autopilot only keeps the progress along the race line.
    let mut pilot = Autopilot::new(course.line);
    let mut board = match course_start {
        Some((pos, dir)) => Board::spawn_below(world, pos, dir, 50.0),
        None => place(world, &pilot.line, 0.0, 0.0),
    };
    // The game's random numbers, which the scripts draw from too, going on
    // from where their start left them.
    let mut rand = scripts.as_deref().map_or_else(crate::rand::Rand::default, |s| s.rand);
    // Three seconds at the gate, then the start; the race's events to the
    // scripts (`docs/code/race.md`).
    if let Some(s) = scripts.as_deref_mut() {
        s.with_rand(&mut rand, |s| s.fire("StartlightBegin"));
    }
    for _ in 0..180 {
        board.gate_wait(0.0, DT);
        if let Some(s) = scripts.as_deref_mut() {
            s.with_rand(&mut rand, |s| s.step(&[board.pos], Some(world)));
        }
    }
    board.start();
    if let Some(s) = scripts.as_deref_mut() {
        s.with_rand(&mut rand, |s| s.fire("StartgateOpen"));
    }
    let ai = course.ai;
    let mut brain = Brain::new(&ai, &board, 0);
    let mut r = Report {
        length,
        progress: 0.0,
        finished: false,
        time: 0.0,
        mean_speed: 0.0,
        max_speed: 0.0,
        launches: 0,
        longest_air: 0.0,
        walls: 0,
        rails: Vec::new(),
        resets: Vec::new(),
    };
    let (mut slow, mut lost, mut speed_sum, mut steps) = (0.0, 0.0, 0.0, 0usize);
    // Progress at the start of the current 10 s window.
    let (mut window_start, mut window_s) = (0.0, 0.0);
    // Where a reset under way places the board (state 9).
    let mut reset_at = 0.0;
    // A reset the scripts asked for this step.
    let mut script_reset = false;
    // The game's random numbers ([`crate::rand`]).
    let (mut anim, mut tricks) = (ssx3_rider::anim::Anim::default(), ssx3_rider::trick::Tricks::default());
    while r.time < max_time {
        pilot.input(&board);
        let (mut input, _) = brain.input(&ai, &board, &mut rand);
        if board.gate.is_some() {
            input.tuck = 1.0;
        }
        // On a rail the AI balances by its tilt (`ai_grind`).
        if board.rail.is_some() {
            input.steer = board.ai_balance();
        }
        board.ai.line_dir = Some(pilot.line.direction(pilot.s));
        board.ai.line_angle = board.ai.line_dir.map(|d| ssx3_rider::fpu::atan2(d.y, d.x));
        board.outbox.puffs.clear();
        // What the last step told objects, if no scripts took it.
        board.outbox.pushes.clear();
        // The tick's begin: the near set gathered on its ticks.
        board.tick_begin(world, i64::from(board.ticks));
        let caught = board.state_catch(world, &input.pad_fields());
        // The anims' picks again in the state step, as the race makes them.
        if anims.is_some() {
            ssx3_rider::anim::choose_in_state_step(&mut anim, &board, &mut tricks, r.time);
            ssx3_rider::anim::adopt_revival(&mut anim, &mut board, &mut tricks);
        }
        let mut ev = board.step_physics(&input, world, tuning, DT);
        ev.take_catch(&caught);
        // The pose (the anim chosen at the last step's end), then the air's
        // post-step, as the race orders them.
        if let Some(lib) = anims {
            crate::race::pose_rider(&mut board, &mut anim, Some(lib), DT, false);
        }
        board.air_post_step(world, tuning, DT, &mut ev);
        board.ground_post_step(world, tuning, &mut ev);
        // The instance contact (`ssx3_rider::object`); no tricks here, so the air
        // anim is a plain one and the drawn up the board's.
        let drawn_up = if board.grounded { board.normal } else { board.up };
        let (touch, _) = ssx3_rider::object::contact(&mut board, world, tuning, drawn_up, 9, ssx3_rider::object::rail_contact_mask(None), &mut ev, &mut rand);
        // The rail's body after the instances (no crash rules here).
        if board.rails.post.is_some()
            && let Some(hit) = board.rail_body_collide(world)
        {
            ev.keep_wall(&hit);
        }
        board.post_step();
        board.follow_pose();
        // Touching down upside down crashes, as the race's touchdown does
        // (`Tricks::touch_down`; no tricks here, so no flip): the board's
        // own up against the ground's normal.
        if ev.landed.is_some() && board.crash.is_none() && board.up.dot(board.normal) < 0.0 {
            let axes = ssx3_rider::crash::Axes::drawn(board.heading, board.up, 0.0, 0.0, 0.0);
            board.grounded = false;
            board.start_crash(ssx3_rider::crash::landing_anim(&axes, board.normal, board.speed(), &mut rand));
        } else if ev.landed.is_some() && board.rail.is_none() {
            board.flatten_heading();
            // Down clean: physics mode 0's entry, the speed lost by the
            // time away.
            board.touchdown_enter();
        }
        if let Some(s) = scripts.as_deref_mut() {
            s.apply_boosts(world, std::iter::once(&mut board));
            s.push_objects(world, std::iter::once(&mut board));
            let at = board.pos;
            s.with_rand(&mut rand, |s| s.step_riders(&[at], &[at], Some(world)));
            // What the rider touched raises its event 2 after the scripts'
            // tick, at the start of the next step.
            if let Some((src, record)) = touch {
                s.with_rand(&mut rand, |s| s.touch_with(src, 0, true, record));
            }
            for (k, e) in s.take_effects() {
                use ssx3_script::world::RiderEffect;
                match e {
                    _ if k != 0 => {}
                    RiderEffect::SpeedBoost(t) => board.boosts.speed_boost += t,
                    RiderEffect::TrickBoost(t) => board.boosts.trick_boost += t,
                    RiderEffect::Reset => script_reset = true,
                    RiderEffect::Teleport(m) => board.teleport(world, m.w_axis.truncate() + m.x_axis.truncate() * 200.0, m.x_axis.truncate()),
                    RiderEffect::Respawn(m) => board.teleport(world, m.w_axis.truncate(), m.x_axis.truncate()),
                    _ => {}
                }
            }
        }
        if anims.is_some() {
            ssx3_rider::anim::choose(&mut anim, &board, &mut tricks, r.time);
            ssx3_rider::anim::adopt_revival(&mut anim, &mut board, &mut tricks);
            ssx3_rider::anim::note_landing(&anim, &mut board);
        }
        if ev.placing {
            pilot.s = reset_at;
            board.place_on_path(world, pilot.line.at(reset_at), pilot.line.direction(reset_at));
            brain = Brain::new(&ai, &board, 0);
            (slow, lost) = (0.0, 0.0);
            (window_start, window_s) = (r.time, pilot.s);
        }
        r.time += DT;
        steps += 1;
        let speed = board.speed();
        speed_sum += speed;
        r.max_speed = r.max_speed.max(speed);
        r.launches += usize::from(ev.launched);
        r.longest_air = r.longest_air.max(board.air_time);
        r.walls += usize::from(ev.wall.is_some_and(|v| v > 300.0));
        if let Some(g) = board.rail {
            match r.rails.last_mut() {
                Some(last) if ev.landed.is_none() => last.2 += DT,
                _ => r.rails.push((pilot.s, world.rails.rails[g.rail].name.clone(), 0.0)),
            }
        }
        r.progress = r.progress.max(pilot.s);
        log(&Sample { time: r.time, s: pilot.s, board: &board, input, events: ev, world });
        if pilot.s >= length {
            r.finished = true;
            break;
        }
        slow = if speed < 150.0 { slow + DT } else { 0.0 };
        // Lost: 40 m from the race line and from the AI's path it rides
        // (the line cuts corners the paths go round: Snow Jam's hairpin at
        // 820–870 m, which the game's riders ride as the path does).
        lost = if board.pos.distance(pilot.line.at(pilot.s)) > 4000.0 && brain.lateral > 4000.0 { lost + DT } else { 0.0 };
        // The board's own reset (its wall count, a still crash) starts its
        // state 9 in the step: where it places is the line's, here, as for
        // the others (not the last reset's place).
        let reset = if ev.respawn {
            Some(Reset::Respawn)
        } else if board.reset.is_some() {
            None
        } else if std::mem::take(&mut script_reset) {
            Some(Reset::Script)
        } else if ev.reset_ground {
            Some(Reset::Ground)
        } else if board.air_time > 10.0 {
            Some(Reset::Fell)
        } else if slow > 3.0 {
            Some(Reset::Stuck)
        } else if lost > 2.0 {
            Some(Reset::Lost)
        } else if r.time - window_start > 10.0 {
            let stalled = pilot.s - window_s < 1000.0;
            (window_start, window_s) = (r.time, pilot.s);
            stalled.then_some(Reset::NoProgress)
        } else {
            None
        };
        if let Some(why) = reset {
            r.resets.push((pilot.s, board.pos, why));
            if pilot.s + 500.0 >= pilot.line.length() {
                break;
            }
            // Back on the line a little further on, so a dead end can't hold it
            // forever; further each time it resets at the same place (a gap the
            // stand-in race line can't clear).
            let again = r.resets.iter().rev().skip(1).take_while(|(s, _, _)| (pilot.s - s).abs() < 5000.0).count() as f32;
            reset_at = (pilot.s + 500.0 * (1.0 + again)).min(length);
            if board.reset.is_none() {
                board.reset_to_path(0);
            }
        }
    }
    r.mean_speed = speed_sum / steps.max(1) as f32;
    r
}
