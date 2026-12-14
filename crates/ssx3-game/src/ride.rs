//! `--ride <location>`: a race on that location's course. You and five AI
//! riders start from the grid after a countdown; `ssx3-race` steps everyone at
//! 60 Hz, with a chase camera and your place, time and speed on screen.
//!
//! Keys: WASD are the left stick (A/D steer, W tucks, S brakes), the arrow keys the
//! D-pad, Space crouches and jumps, Shift boosts (it takes adrenaline, which
//! tricks give), F (Circle: East, A on a Pro Controller) held near a stall
//! spot ahead plants a handplant on it (`ssx3_rider::stall`), R back to the
//! line, T autopilot on/off (only with `--auto` or a debug drawing on), C chase/fly camera, V the game's Mid, Far or
//! Near chase camera (`ssx3_race::camera`); G freezes the race, N steps it a
//! tick, U slows it, Y an inspection camera that orbits and follows a rider
//! (`crate::ui::inspect`).
//! Tricks as in the original (`ssx3_rider::trick`): hold a D-pad direction while
//! crouching to prepare a spin (left/right) or a flip (up front, down back) and
//! keep it held in the air to turn on, or press one in the air; WASD (the
//! stick) adjusts the rotation; Q/1/E/3 are L1/L2/R1/R2 and grab (let go
//! before landing), and Shift in the air tweaks (an Uber with a full meter).
//! I/K press the board's nose/tail and J/L pivot it (the right stick); O (R3)
//! held and let go ollies out of a press, and Space ends one into the crouch.
//! Down after a crash, tap Shift (Square, `WipeoutRecover`) to get up sooner. On a gamepad the left stick steers
//! (forward tucks, back brakes), the D-pad does the same while cruising and
//! does tricks while crouching and in the air (the game's control map), South jumps, West
//! boosts and tweaks (Cross and Square on a PS2 pad, as the game's control map
//! `DATA/CONFIG/INPUT.MAP` has them), and the shoulder buttons grab. A Switch Pro
//! Controller on USB is a gamepad like any other, decoded from its HID reports
//! (`crate::procon`): B jumps, Y boosts. A gamepad (other than that one)
//! counts once it has been at rest (nothing held, stick centred) for half a
//! second, so a device sending garbage (one reported as a Switch Pro Controller
//! here held random buttons half the time) is ignored; `--no-pad` ignores them all.
//!
//! The riders play the game's own riding clips ([`clips`]), picked from the
//! board's state and crossfaded as the game does, and each grab's own anims
//! in the air, unless `--clip` names one.

use std::io::Write;

use bevy::prelude::*;
use crate::mode::RaceCommands;
use crate::mode::RaceApp;
use ssx3_formats::world::{World, names::Names};
use ssx3_race::camera;
use ssx3_rider::board::{Board, Input};
use ssx3_rider::collide::{self, CollisionWorld};
use ssx3_race::ai::Brain;
use ssx3_race::race::{Race, RaceEvents};
use ssx3_race::sim::{self, Sample};
use ssx3_rider::trick::{L1, L2, Landing, R1, R2, TrickInput};

use crate::Args;
use crate::ui::flycam::FlyCam;
use crate::rider::{BoardPose, Clips, Lean, Rider};

pub struct RidePlugin;

pub use ssx3_rider::anim::{RideState, clip_name, pick_motion};

/// Hands each rider model the race's anim for it (`ssx3_rider::anim`): the
/// race picks and steps the clips with the physics, the viewer poses them,
/// run on by the time since the last step so they move smoothly.
fn sync_clips(
    ride: Option<Res<Ride>>,
    blend: crate::display::Blend,
    anim: Option<Res<crate::rider::Animation>>,
    inspect: Option<Res<crate::ui::inspect::Inspect>>,
    mut riders: Query<(&RacerIndex, &mut Clips, Option<&mut Lean>, Option<&mut crate::rider::Flap>)>,
    hud: Option<Res<crate::ui::hud::GameHud>>,
) {
    let Some(ride) = ride else { return };
    let bank = anim.as_ref().and_then(|a| ssx3_formats::rider::afl::parse(&a.data).ok());
    // Frozen (`crate::ui::inspect`), the drawn frame is the tick last run's: the
    // clips as it left them, not run on; likewise while the race's flow
    // holds the riders (no step runs, so none is between two).
    let held = hud.as_ref().is_some_and(|h| !racers_run(h, &ride) || h.riders_held());
    let extra = if inspect.is_some_and(|i| i.frozen) || held { 0.0 } else { blend.since_tick() };
    for (index, mut c, lean, flap) in &mut riders {
        let Some(r) = ride.race.racers.get(index.0) else { continue };
        // The wind the flap anims read: the board's velocity, and a stall.
        if let Some(mut f) = flap {
            f.wind = r.board.vel;
            f.stall = r.board.stall.is_some();
        }
        let mut a = r.anim.clone();
        if let Some(bank) = &bank
            && extra > 0.0
        {
            a.advance(bank, extra);
        }
        // The lean, brake, grind and press between the steps (a stance
        // switch negates the lean and the brake with the frame).
        if let Some(p) = ride.prev_inputs.get(index.0) {
            let alpha = blend.alpha();
            let s = if p.mirror != a.inputs.mirror { -1.0 } else { 1.0 };
            let lerp = |from: f32, to: f32| from + (to - from) * alpha;
            let i = &mut a.inputs;
            (i.tilt, i.anim, i.brake) = (lerp(p.tilt * s, i.tilt), lerp(p.anim * s, i.anim), lerp(p.brake * s, i.brake));
            (i.grind, i.press) = (lerp(p.grind, i.grind), lerp(p.press, i.press));
        }
        c.anim = a.clips;
        c.external = true;
        if let Some(mut l) = lean {
            l.0 = a.inputs;
        }
    }
}

/// The AI riders, by file-name prefix, of a race with no event (`--ride`
/// alone: no handler seats them); you are racer 0.
pub const AI_RIDERS: [&str; 5] = ["mac", "kaori", "moby", "elise", "psymon"];

/// Seconds of countdown before the start.
const COUNTDOWN: f32 = 3.0;

/// A trick event the port runs (`ssx3_race::event`): handler 0 and what
/// its set-up reads again on each retry.
pub(crate) struct Trick {
    pub(crate) event: ssx3_race::event::TrickEvent,
    table: Vec<ssx3_race::event::HeatRecord>,
    seat: ssx3_race::event::Seat,
    /// The race's generator (`0x4C8F48`), seeded once a load
    /// (`race_rng_seed`).
    rng: ssx3_rider::rand::Rand,
}

impl Trick {
    /// The set-up again (`gamemode_init_handler`, the retry's and the
    /// restart's), and the race's limit from it.
    fn setup_again(&mut self, race: &mut Race) {
        self.event.setup(&self.table, &self.seat, &mut self.rng);
        race.time_limit = self.event.timed.then_some(self.event.limit);
    }
}

impl Ride {
    /// The racer this machine's player rides (`Ride::you`): racer 0 but in
    /// a race of the `online` mod. What the HUD, the sounds and the camera
    /// follow; the race's own flow keeps the game's slot 0.
    pub(crate) fn yours(&self) -> Option<&ssx3_race::race::Racer> {
        self.race.racers.get(self.you)
    }

    /// The racers this machine's views belong to, as the sounds take "a
    /// local human": the first riders while they are human (one, or two
    /// with the split screen); in a race of the `online` mod yours alone.
    pub(crate) fn locals(&self) -> std::ops::Range<usize> {
        if self.online {
            self.you..self.you + 1
        } else {
            0..self.race.racers.iter().take_while(|r| r.board.human).count()
        }
    }

    /// `sound_focus_rider(−1)` (`0x285AC0`): the local human in the best
    /// place (`Rider+0xEC`, the first of a tie), the first rider while a
    /// replay plays (`replay`, `sound_game_blocked`).
    pub(crate) fn sound_focus(&self, replay: bool) -> usize {
        let locals = self.locals();
        if replay {
            return locals.start;
        }
        locals.clone().filter(|&k| k < self.race.racers.len()).min_by_key(|&k| self.race.racers[k].place).unwrap_or(locals.start)
    }

    /// What the sound code reads of the event (`ssx3_audio::music::Setup`):
    /// the set-up's mode (`[0x535611]`), in a trick event its kind
    /// (`[0x535610]`), id (the record's first word, the event's index) and
    /// type (`[0x535612]`); World Circuit's race in heats its event, kind 0
    /// (5 for the rival time challenge) and type; any other race NewRace's
    /// own (Quick Play's and Multiplayer's: the set-up's mode, the event's
    /// kind, index and type).
    pub(crate) fn audio_setup(&self) -> ssx3_audio::music::Setup {
        let mut s = ssx3_audio::music::Setup::default();
        if let Some((mode, event, kind, ty)) = self.newrace {
            (s.setup_mode, s.game_mode, s.event_kind, s.event_type) = (mode, kind, u32::from(event), ty);
        }
        if let Some(t) = &self.trick {
            (s.setup_mode, s.game_mode, s.event_kind, s.event_type) = (t.event.mode, t.event.kind, t.event.event as u32, t.event.event_type);
        }
        if let Some(h) = &self.heats {
            let kind = if h.event_type == 4 { 5 } else { 0 };
            (s.setup_mode, s.game_mode, s.event_kind, s.event_type) = (h.event.mode, kind, u32::from(h.id), h.event_type);
        }
        // A challenge's: World Circuit, its kind (5 time, 6 points), the
        // event it started at and its type.
        if let Some(c) = &self.challenge {
            (s.setup_mode, s.game_mode, s.event_kind, s.event_type) = (0, c.kind(), u32::from(c.start), c.event.event_type);
        }
        s
    }

    /// The `GameModeMan`'s heat below its next (`+0x00` < `+0x70`), which
    /// `audio_rider_finish` reads after the results (`rider_result_submit`
    /// runs first in `rider_finish`): heats to go.
    pub(crate) fn heats_to_go(&self) -> bool {
        self.heats_now().is_some_and(|(heat, next, _)| heat < next)
    }

    /// The `GameModeMan`'s heat, next heat and `+0x98` (heats continuing),
    /// from the handler the port runs; none in Quick Play's race.
    pub(crate) fn heats_now(&self) -> Option<(i32, i32, bool)> {
        if let Some(t) = &self.trick {
            return Some((t.event.heat, t.event.next, t.event.heats_on));
        }
        self.heats.as_ref().map(|h| (h.event.heat, h.event.next, h.event.heats_on))
    }
}

/// NewRace's bytes the sound reads ([`Ride::newrace`]).
pub(crate) fn newrace_of(setup: &crate::mode::RaceSetup) -> Option<(u8, u8, u8, u8)> {
    setup.event().map(|(event, kind, ty)| (setup.mode(), event, kind, ty))
}

/// The kinds the port runs as trick events: slope style (one AI rider on
/// the course), big air and half pipe (the player alone).
pub(crate) fn runs_as_trick(kind: u8) -> bool {
    use ssx3_race::event::kind;
    matches!(kind, kind::SLOPE_STYLE | kind::BIG_AIR | kind::HALF_PIPE)
}

/// The event's handler when it is a trick event the port runs, set up as
/// the game's first `gamemode_init_handler` does in the set-up's mode
/// (Quick Play, or World Circuit's heats: entered from the event's start
/// volume): you, the event's rival (`location_rival`) and the characters
/// seated, the AI's scores drawn from `rng` (the race's generator).
pub(crate) fn trick_event(args: &Args, setup: &crate::mode::RaceSetup, you: &str, mut rng: ssx3_rider::rand::Rand, career: &crate::save::Career) -> Option<Trick> {
    let (event, kind, event_type) = setup.event()?;
    if !runs_as_trick(kind) {
        return None;
    }
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let exe = ssx3_formats::release::load_exe(extracted)?;
    let table = ssx3_race::event::heat_records(&exe)?;
    let character = ssx3_rider::board::character(crate::rider::base_of(you)).unwrap_or(4);
    let code = ssx3_hud::eventselect::EVENTS.get(usize::from(event)).map_or("", |e| e.1);
    let seat = ssx3_race::event::Seat {
        character: character as i32,
        // `0x147410` of the player: the slot's cheat character (NewPlayer's
        // `+0x12`, the front end's `Setup::overrides`), which `you` wears.
        character_override: crate::rider::override_of(you),
        rival: ssx3_rider::rivals::event_rival(code, character) as i32,
        // A new career's 1 (`newplayer_difficulty` after a reset).
        difficulty: career.difficulty(character).unwrap_or(1),
    };
    // The set-up's mode: World Circuit's heats (each heat's scores drawn,
    // the rival in slot 1, the final's first three done) or Quick Play's.
    // Multiplayer's: handler 9, the two players (`crate::views::players`).
    let mut ev = if crate::views::players(args, setup) == 2 {
        let second = setup.rider2();
        let c2 = ssx3_rider::board::character(crate::rider::base_of(&second)).unwrap_or(4) as i32;
        ssx3_race::event::TrickEvent::multiplayer(kind, event_type, i32::from(event), [(seat.character, seat.character_override), (c2, crate::rider::override_of(&second))])
    } else {
        ssx3_race::event::TrickEvent::new(setup.mode(), kind, event_type, i32::from(event))
    };
    ev.setup(&table, &seat, &mut rng);
    Some(Trick { event: ev, table, seat, rng })
}

/// World Circuit's race in heats (handler 1, `ssx3_race::event::RaceEvent`)
/// and what its set-up reads again for each heat.
pub(crate) struct Heats {
    pub(crate) event: ssx3_race::event::RaceEvent,
    seat: ssx3_race::event::Seat,
    /// The race's generator (`0x4C8F48`), seeded once a load.
    rng: ssx3_rider::rand::Rand,
    /// The event (its index) and its type (0 a race, 4 the rival time
    /// challenge), for the medal and the prize.
    pub(crate) id: u8,
    pub(crate) event_type: u8,
    /// The results taken this heat (`race_results` at the last human's
    /// finish).
    pub(crate) taken: bool,
}

impl Heats {
    /// Heat `heat` as a race of the `online` mod races it (`docs/online.md`,
    /// *World Circuit together*): the handler at that heat, its results
    /// already taken (the heat's results are the confirmed race's, which
    /// `crate::mods::online` records for this machine's player; the
    /// handler stays as loaded, outside the race's snapshot).
    pub(crate) fn at_heat(&mut self, heat: i32) {
        let e = &mut self.event;
        (e.heat, e.next, e.last, e.heats_on, e.fresh) = (heat, heat, heat, heat == 3, false);
        self.taken = true;
    }

    /// The rider each slot draws: its character's, or a slot with an
    /// override (10â€“16) that character's outfit over its base character,
    /// the player's (`crate::rider::dressed`).
    pub(crate) fn riders(&self) -> Vec<String> {
        seated_riders(&self.event)
    }
}

/// The riders handler 1's slots draw ([`Heats::riders`]).
fn seated_riders(event: &ssx3_race::event::RaceEvent) -> Vec<String> {
    (0..=event.ai_on_course()).map(|k| seat_name(event.characters[k], event.overrides[k])).collect()
}

/// The rider a slot of handler 1 draws, by its character and override
/// (10–16 worn over the character).
pub(crate) fn seat_name(character: i32, over: i32) -> String {
    let base = crate::ui::frontend::RIDERS[character.clamp(0, 9) as usize];
    match crate::rider::EXTRA_RIDERS.get((over - 10).max(0) as usize).filter(|_| over >= 10) {
        Some(over) => crate::rider::dressed(over, base),
        None => base.to_string(),
    }
}


/// Quick Play's race (the set-up's mode 1, kind 0): handler 1 made and set
/// up once (`gmhandler_heats_setup`: outside World Circuit always the
/// final, its seats taken anew, `gmhandler_seat_shuffle` from the race's
/// generator and the qualifier's seats, `gmhandler_seat_heat`), its five AI
/// riders seated beside you; the restart and the retry keep them. The
/// handler's results aren't kept (the race's own results stand for them).
pub(crate) fn quick_play_riders(setup: &crate::mode::RaceSetup, you: &str, rng: &mut ssx3_rider::rand::Rand) -> Option<Vec<String>> {
    let (event, kind, _) = setup.event()?;
    if kind != ssx3_race::event::kind::RACE || setup.mode() != 1 {
        return None;
    }
    let character = ssx3_rider::board::character(crate::rider::base_of(you)).unwrap_or(4);
    let code = ssx3_hud::eventselect::EVENTS.get(usize::from(event)).map_or("", |e| e.1);
    let seat = ssx3_race::event::Seat { character: character as i32, character_override: crate::rider::override_of(you), rival: ssx3_rider::rivals::event_rival(code, character) as i32, difficulty: 1 };
    let mut ev = ssx3_race::event::RaceEvent::new(1);
    ev.setup(&seat, rng);
    Some(std::iter::once(you.to_string()).chain(seated_riders(&ev).into_iter().skip(1)).collect())
}

/// A rider's character, stance and size from its name: its base
/// character's (`crate::rider::base_of`), and an override's size
/// (`rider_size` `0x14EFA8`; `ssx3_rider::board::override_size`).
fn seat_rider(board: &mut ssx3_rider::board::Board, name: &str) {
    let base = crate::rider::base_of(name);
    board.goofy = ssx3_rider::board::goofy(base);
    board.character = ssx3_rider::board::character(base).unwrap_or(0);
    board.outfit_size = ssx3_rider::board::override_size(crate::rider::override_of(name));
}

/// World Circuit's race (the set-up's mode 0, kind 0): handler 1 made
/// (`gamemode_select`, `gmhandler_reset`) and set up for its first heat
/// (`gmhandler_heats_setup`), the riders seated from the race's generator.
pub(crate) fn race_event(setup: &crate::mode::RaceSetup, you: &str, mut rng: ssx3_rider::rand::Rand) -> Option<Heats> {
    let (event, kind, event_type) = setup.event()?;
    // The rival time challenge (kind 5, type 4): handler 5, you against the
    // location's rival in one heat (`gmhandler_rival_time_setup`).
    let rival = kind == 5 && event_type == 4;
    if !(kind == ssx3_race::event::kind::RACE || rival) || setup.mode() != 0 {
        return None;
    }
    let character = ssx3_rider::board::character(crate::rider::base_of(you)).unwrap_or(4);
    let code = ssx3_hud::eventselect::EVENTS.get(usize::from(event)).map_or("", |e| e.1);
    let seat = ssx3_race::event::Seat {
        character: character as i32,
        // `gmhandler_seat_heat`: the player's slot's override is `0x147410`.
        character_override: crate::rider::override_of(you),
        rival: ssx3_rider::rivals::event_rival(code, character) as i32,
        difficulty: 1,
    };
    let mut ev = if rival { ssx3_race::event::RaceEvent::rival_time(0) } else { ssx3_race::event::RaceEvent::new(0) };
    ev.setup(&seat, &mut rng);
    Some(Heats { event: ev, seat, rng, id: event, event_type, taken: false })
}

/// Racer `k`'s board (`rider`'s, in the outfit `worn`), drawn where its
/// rider's pose puts it.
#[allow(clippy::too_many_arguments)]
fn spawn_board(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<crate::render::gs::RiderMaterial>, images: &mut Assets<Image>, extracted: &std::path::Path, k: usize, rider: &str, worn: Option<&[i16]>) {
    let pieces = crate::rider::board_leveled(meshes, materials, images, extracted, rider, worn).unwrap_or_else(|e| {
        warn!("board for {rider}: {e}");
        Vec::new()
    });
    let lit = crate::rider::RiderMaterials(pieces.iter().map(|(_, m, _)| m.clone()).collect());
    let shadow = crate::render::shadow::BoardShadow(crate::rider::board_shadow(extracted, rider, worn));
    commands.spawn((Transform::default(), Visibility::default(), BoardVisual(k), lit, shadow, crate::render::rider_light::BoardOf(k))).with_children(|c| {
        for (mesh, material, level) in pieces {
            // The meshes are in the board part's model space (cm), skinned by `BoardPose::board_matrix`,
            // at the rider's level of detail (`crate::render::in_view`).
            let shown = if level == 0 { Visibility::Inherited } else { Visibility::Hidden };
            c.spawn((Mesh3d(mesh), MeshMaterial3d(material), crate::rider::BoardLevel(level), shown));
        }
    });
}

/// The racers a heat seated anew (or an event entered in place made) drawn
/// as their characters: the old model and board taken down, the new ones
/// made where the racer stands.
#[allow(clippy::too_many_arguments)]
fn reseat(
    mut commands: Commands,
    ride: Option<ResMut<Ride>>,
    roots: Query<(Entity, &RacerIndex)>,
    boards: Query<(Entity, &BoardVisual)>,
    args: Res<Args>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<crate::render::gs::RiderMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut bindposes: ResMut<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
) {
    let Some(mut ride) = ride else { return };
    if ride.reseat.is_empty() {
        return;
    }
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted")).to_path_buf();
    for k in std::mem::take(&mut ride.reseat) {
        for (e, i) in &roots {
            if i.0 == k {
                commands.entity(e).despawn();
            }
        }
        for (e, i) in &boards {
            if i.0 == k {
                commands.entity(e).despawn();
            }
        }
        let Some(name) = ride.names.get(k).cloned() else { continue };
        spawn_board(&mut commands, &mut meshes, &mut materials, &mut images, &extracted, k, &name, None);
        let b = &ride.race.racers[k].board;
        let (feet, facing) = (crate::world::to_bevy(b.pos.to_array()), dir_to_bevy(b.heading));
        match crate::rider::spawn(&mut commands, &mut meshes, &mut materials, &mut images, &mut bindposes, &extracted, &name, feet, facing) {
            Ok((root, _)) => {
                commands.entity(root).insert(RacerIndex(k));
                if args.clip.is_none() {
                    commands.entity(root).insert((crate::rider::Clips::default(), crate::rider::Lean::default()));
                }
            }
            Err(e) => error!("rider {name}: {e}"),
        }
    }
}

/// Who an event seats, for [`make_race`].
pub(crate) struct Seated<'a> {
    /// The riders (file-name prefixes, you first).
    pub(crate) riders: &'a [&'a str],
    pub(crate) trick: Option<&'a Trick>,
    /// World Circuit's race in heats (handler 1), or a challenge.
    pub(crate) world_circuit: bool,
    /// A challenge's handler, for its time limit.
    pub(crate) challenge: Option<&'a crate::challenge::Challenge>,
    /// A countdown before the race (state 3): none in free ride and the
    /// challenges (kinds 4–6, `gamestate_countdown_enter` `0x2349A8`).
    pub(crate) countdown: bool,
    /// The location raced.
    pub(crate) location: u8,
    /// The human players, in the first slots (Multiplayer's two).
    pub(crate) players: usize,
    /// What `rider_restart` reads of the game mode ([`start_mode`]).
    pub(crate) start: ssx3_race::race::StartMode,
    /// The player's rider riding into the event (free ride's ways in),
    /// which lives on through the set-up: none for a race from its load.
    pub(crate) kept: Option<&'a ssx3_rider::board::Board>,
}

/// What `rider_restart` (`0x11D390`) reads of the game mode: NewRace's
/// kind (`0x535610`) and event's index, World Circuit (the set-up's mode
/// `0x535611` 0); the player's new-career flag is [`make_race`]'s.
pub(crate) fn start_mode(setup: &crate::mode::RaceSetup) -> ssx3_race::race::StartMode {
    let (event, kind) = setup.event().map_or((0, 0), |e| (i32::from(e.0), e.1));
    ssx3_race::race::StartMode { kind, world_circuit: setup.mode() == 0, event, career_new: false }
}

/// Whether the race counts down before it starts (state 3,
/// `gamestate_countdown_enter` `0x2349A8`): not in free ride nor the
/// challenges (kinds 4–6: the rival time challenge's heat, the rival
/// points and peak challenges), which go straight on to racing.
pub(crate) fn has_countdown(free_ride: bool, challenge: Option<&crate::challenge::Challenge>, heats: Option<&Heats>) -> bool {
    !(free_ride || challenge.is_some() || heats.is_some_and(|h| h.event_type == 4))
}

impl Ride {
    /// The countdown a race set up again takes ([`has_countdown`]).
    fn countdown(&self) -> f32 {
        if has_countdown(self.free_ride, self.challenge.as_ref(), self.heats.as_ref()) { COUNTDOWN } else { 0.0 }
    }
}

/// The race's riders made and set up as state 1 leaves them: you and the
/// AI riders (`riders_create_ai`; a race's five, a trick event's on the
/// course: state 1's `+0x10` − `+0x14`), their stances, sizes, stats and
/// the rules, placed on their slots (`riders_restart_in(3)` →
/// `rider_restart`); the rivalries `relations` (the race's own, for an
/// event entered in place, not decayed: `aggression_decay` is state 1's
/// leave's outside World Circuit) or the career's, decayed (the load's,
/// as before).
#[allow(clippy::too_many_arguments)]
pub(crate) fn make_race(
    world: &CollisionWorld,
    course: ssx3_race::line::Course,
    args: &Args,
    seated: &Seated,
    rules: ssx3_rider::rules::Rules,
    anims: Option<std::sync::Arc<ssx3_rider::anim::Library>>,
    career: &crate::save::Career,
    relations: Option<ssx3_rider::rivals::Relations>,
) -> Race {
    let (riders, players) = (seated.riders, seated.players);
    let ai = riders.len().saturating_sub(players);
    // The board's constants: the game's, unless a gameplay mod changes
    // them (`crate::mods`). Free ride has no countdown (state 3 goes on at
    // once).
    let mut race = Race::new_players(world, course, args.mods.tuning(&args.mod_options), players + ai, players, if seated.countdown { COUNTDOWN } else { 0.0 });
    // A trick event's or a challenge's time limit (`+0x78` while `+0x88`).
    race.time_limit = seated.trick.and_then(|t| t.event.timed.then_some(t.event.limit)).or_else(|| seated.challenge.and_then(|c| c.event.timed.then_some(c.event.limit as u32)));
    // The event's type (`0x535612`): a slope style's checkpoints add time.
    race.event_type = seated.trick.map_or(ssx3_race::event::event_type::RACE, |t| t.event.event_type);
    // The race's rules (`ssx3_rider::rules`), which the riders' set-up
    // reads.
    race.set_rules(rules);
    // The anims, which the race picks and the touchdown reads.
    race.anims = anims;
    // Each rider's own stance, from its character, and its size (an
    // override's, `rider_size`).
    for (k, (r, name)) in race.racers.iter_mut().zip(riders).enumerate() {
        seat_rider(&mut r.board, name);
        // In World Circuit the player's override leaves its size.
        if k == 0 && seated.world_circuit {
            r.board.outfit_size = None;
        }
    }
    // Their stats (`ssx3_rider::stats`): the AI's by the event's peak
    // (`ai_set_be_level`), yours your profile's for your character (the
    // career in memory, `crate::save`; a new career's).
    let code = ssx3_rider::rivals::course_code(world, seated.location);
    race.set_ai_stats(code.as_deref().map_or(0, ssx3_rider::stats::event_peak));
    // The AI's skills (`ai_init`): by the profile's difficulty, the race's
    // in a race (the set-up's kind 0), else the freestyle one; and the
    // event.
    let character = race.racers[0].board.character;
    let race_kind = seated.trick.is_none() && seated.challenge.is_none();
    let difficulty = if race_kind { career.race_difficulty(character) } else { career.difficulty(character) };
    race.set_ai_skill(difficulty.map_or(ssx3_race::ai::DIFFICULTY, |d| d.max(0) as u32), code.as_deref().and_then(ssx3_rider::stats::event_index), seated.start.kind);
    if career.card.profile.is_some() {
        // The points only: the rules' level (`+0xB34`) stays.
        race.racers[0].board.stats.points = career.stats(race.racers[0].board.character).points;
    }
    // State 1's leave places every rider on its slot by its size
    // (`riders_restart_in(3)` → `rider_restart`), and starts it as the
    // game mode has it (`player_career_new` read for the player's slot).
    // A player riding into the event is the rider it was: what
    // `rider_restart` and `rider_place` leave of it stays
    // (`Racer::at_start`: the ground's object and section, the machine's
    // ground leave and touch ticks, the speed cap).
    if let (Some(old), Some(r)) = (seated.kept, race.racers.first_mut()) {
        (r.board.ground.location, r.board.ground.section, r.board.ground_mode.left_ground, r.board.ground_mode.touched, r.board.boosts.cap) = (old.ground.location, old.ground.section, old.ground_mode.left_ground, old.ground_mode.touched, old.boosts.cap);
    }
    race.start = ssx3_race::race::StartMode { career_new: career.career_new(race.racers[0].board.character), ..seated.start };
    race.restart_riders(world);
    if let Some(b) = race.racers.first().map(|r| &r.board) {
        info!("riders started ({:?}): the player at {:?}, moving {:?}, on the ground {}", race.start, b.pos, b.vel, b.grounded);
    }
    match relations {
        Some(r) => race.relations = r,
        None => {
            // Your profile's rivalries as the career in memory keeps them
            // (`--save`'s card loaded, `save_profile_load`, or the last
            // race's); else a new career's.
            if let Some(bank) = career.rivalries() {
                race.relations.banks[0] = bank;
            }
            // And its `aggression_decay`, on the riders as chosen.
            race.decay_rivalries();
        }
    }
    // The event's rival character punches everyone (`rivals::event_rival`).
    let you = race.racers[0].board.character;
    race.rival_character = code.map(|c| ssx3_rider::rivals::event_rival(&c, you));
    // The `cheats` mod's button code, entered for the human riders (nothing
    // with it off).
    crate::mods::unlocks::enter_button_codes(args, &mut race);
    race
}

/// The riders an event seats (file-name prefixes, you first): free ride
/// you alone; World Circuit's race its heat's; a trick event's on the
/// course (state 1 writes each AI slot's character from the
/// `GameModeMan`'s list); else Quick Play's five.
pub(crate) fn event_riders(you: &str, trick: Option<&Trick>, heats: Option<&Heats>, free_ride: bool) -> Vec<String> {
    match (trick, heats) {
        (None, _) if free_ride => vec![you.to_string()],
        (None, Some(h)) => h.riders(),
        (Some(t), _) => std::iter::once(you.to_string()).chain((1..=t.event.ai_on_course()).map(|k| crate::ui::frontend::RIDERS[t.event.characters[k].clamp(0, 9) as usize].to_string())).collect(),
        (None, None) => std::iter::once(you.to_string()).chain(AI_RIDERS.iter().map(|s| s.to_string())).collect(),
    }
}

/// The animation viewer's scale for its rider (Zoe's size); the race draws
/// each rider at its own (`Board::size`, the character's).
pub const SCALE: f32 = 0.85;

/// gp+0x788, the WorldPainter's location ([`ssx3_race::camera::PainterLocation`]),
/// kept from race to race: nothing resets it, so a race's first ticks, until
/// `fx_view_step` writes it, ask the last race's location (0 at boot).
#[derive(Resource, Default)]
struct LastPainter(u8);

/// A new race starts from what the last left in gp+0x788.
fn carry_painter(last: Res<LastPainter>, mut ride: ResMut<Ride>) {
    ride.race.painter.location = last.0;
}

/// gp+0x788 as each tick leaves it.
fn keep_painter(ride: Res<Ride>, mut last: ResMut<LastPainter>) {
    if last.0 != ride.race.painter.location {
        last.0 = ride.race.painter.location;
    }
}

impl Plugin for RidePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz((1.0 / f64::from(sim::DT)).round()))
            .init_race_resource::<PadInput>()
            .init_race_resource::<CameraChoices>()
            .init_resource::<LastPainter>()
            .add_systems(FixedUpdate, (carry_painter.run_if(resource_added::<Ride>).before(RaceTick), keep_painter.after(RaceTick)).run_if(resource_exists::<Ride>))
            .add_plugins(crate::procon::ProConPlugin)
            .add_systems(Update, (reseat, sync_clips).chain().before(crate::rider::animate).in_set(crate::mode::RaceSystems))
            .add_systems(Update, (read_input, toggles, place_visuals, chase_camera, hud, fade, crate::nis::bars).chain().in_set(RideFrame).after(crate::rider::animate).in_set(crate::mode::RaceSystems))
            .init_race_resource::<crate::audio::ride_sound::RideSounds>()
            // The race's tick in `gamemodule_tick`'s order: the pause, the UI
            // and the state step (`crate::ui::hud::tick`), the replay's tick,
            // the script engine's, their calls on the music, the world (the race's step, the riders'
            // tick for the racers a cinematic drives, `crate::nis::actors_tick`, the sounds),
            // then what the riders' step posted (`crate::ui::hud::race_posts`).
            // Held while the camera's view isn't streamed in
            // (`crate::world::stream`); while a blocking load holds it, the HUD's
            // tick runs the state step alone.
            .add_systems(
                FixedUpdate,
                (
                    crate::ui::hud::pause.run_if(crate::world::stream::race_ticks),
                    (crate::ui::hud::tick, crate::ui::hud::game_state, crate::game_replay::after).chain().run_if(crate::world::stream::state_steps),
                    (crate::game_replay::tick, crate::ui::hud::engine, crate::audio::race_music::flow_calls, step, crate::nis::actors_tick.run_if(riders_tick), crate::audio::ride_sound::tick, crate::ui::hud::race_posts).chain().run_if(crate::world::stream::race_ticks),
                )
                    .chain()
                    .in_set(RaceTick),
            )
            // The scripts' sound banks, loaded as their BIGs come in.
            .add_systems(FixedUpdate, crate::nis::load_sound_banks.before(crate::ui::hud::tick).run_if(crate::world::stream::every_tick))
            // The script engine's video player, after its tick in the HUD's.
            .init_race_resource::<crate::nis::NisMovie>()
            .add_systems(FixedUpdate, crate::nis::movie_tick.after(crate::ui::hud::engine).before(crate::audio::ride_sound::tick).in_set(RaceTick).run_if(crate::world::stream::state_steps))
            // The scripts' counters kept from race to race (`crate::nis::NisPlays`).
            .init_resource::<crate::nis::NisPlays>()
            .add_systems(FixedUpdate, (crate::nis::restore_plays.before(crate::ui::hud::pause), crate::nis::keep_plays.after(crate::nis::movie_tick)));
    }
}

/// The riders' tick runs (`riders_tick`, `0x128AF0`, with the effects'
/// steps, phases 9â€“12) and object group 2 (the snowfall, the lens
/// splashes): unless the game-state word has its bit 0x01 (the riders
/// paused: then only `0x120ED8` runs for each, `rider_sync_frame` and an
/// anim and pose the port's racers don't keep apart from their step) and
/// 0x10 (group 2 frozen), which every kind pushed has that the port pushes:
/// the screen before the race (1) and the pause menu (2) (`docs/code/gameflow.md`,
/// *The game-state word*). Through the set-up and the intro the word is at
/// kind 0 and they run, though the race's flow holds the racers' own step.
pub(crate) fn riders_tick(hud: Option<Res<crate::ui::hud::GameHud>>) -> bool {
    !hud.is_some_and(|h| h.riders_held())
}

/// The racers' own step runs: from the countdown on ([`GameHud::race_runs`]),
/// and in free ride (kind 4, which restarts no rider before it rides) in the
/// start, the set-up and state 14 (states 10, 1 and 14) while the
/// game-state word lets the riders tick and no cinematic drives a racer:
/// `gamemodule_tick` step 5 runs `riders_tick` there under kind 0, and the
/// rider placed riding off its start rides on (`docs/code/gameflow.md`,
/// state 1); in the lodge's state 14 the player acts in its arrival
/// (`lodge_arr3` casts role 3) and is restarted at its end
/// ([`crate::ui::hud`]), riding on from there once the question has gone
/// (kind 2 holds the riders while it is up).
pub(crate) fn racers_run(hud: &crate::ui::hud::GameHud, ride: &Ride) -> bool {
    hud.race_runs() || (hud.flow.overlays.info.kind == 4 && matches!(hud.state(), 10 | 1 | 14) && hud.world_ticks() && ride.cine.acting.iter().all(Option::is_none))
}

/// The race's tick: the step, its sounds and the HUD's.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct RaceTick;

/// The ride's frame: the input read, the toggles, the riders and the chase
/// camera placed (`crate::ui::inspect` goes either side).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct RideFrame;

#[derive(Resource)]
pub struct Ride {
    pub(crate) world: CollisionWorld,
    pub(crate) race: Race,
    /// The location raced, whose world scripts hear the race's events.
    pub(crate) location: u8,
    /// Its radar (`.ssb` kind 21), which the HUD's progress bar reads.
    pub(crate) radar: Option<ssx3_formats::world::radar::Radar>,
    /// Every racer's board one step ago, for drawing between steps.
    pub(crate) prev: Vec<Board>,
    /// Each racer's anim inputs at the last step, which the drawn pose
    /// takes between the steps as it does the position.
    pub(crate) prev_inputs: Vec<ssx3_rider::anim::Inputs>,
    /// The last step's events and your input to it (for the sounds,
    /// `crate::audio::ride_sound`).
    pub(crate) last: RaceEvents,
    /// The scripts' camera shakes this tick for your view (native 91: the
    /// distances).
    pub(crate) shakes: Vec<f32>,
    pub(crate) last_input: Input,
    /// The reset button pressed (R): your pad word's `ResetPath` at the
    /// next tick, which the replay records with it.
    pub(crate) reset_asked: bool,
    /// The game's AI drives your rider while on (T, `--auto`).
    pub(crate) auto: bool,
    pub(crate) pilot: Option<Brain>,
    /// The autopilot's own random numbers: it isn't the game's, so it
    /// doesn't draw from the race's generator.
    pilot_rand: ssx3_rider::rand::Rand,
    /// The screen transition your rider's reset starts (`transition_start`
    /// from `state_reset_enter`): its clock (s), 1/60 a tick, and whether
    /// your rider was resetting last tick.
    pub(crate) transition: Option<f32>,
    pub(crate) was_resetting: bool,
    log: Option<std::io::BufWriter<std::fs::File>>,
    /// The game's camera on you (`ssx3_race::camera`), stepped with the
    /// race: its view and look-at one step ago and now (game space), your
    /// rider's hips as last drawn, and the course's camera triggers live in
    /// play.
    pub(crate) camera: Option<camera::Camera>,
    pub(crate) triggers: Option<camera::Triggers>,
    /// The triggers as the race found them, for its restart
    /// (`cam_triggers_start_clear`).
    triggers_start: Option<camera::Triggers>,
    /// The countdown has begun (`StartlightBegin` sent): state 3's enter,
    /// the riders' first tick.
    pub(crate) begun: bool,
    /// Each location's WorldPainter, which the camera asks for its far
    /// plane.
    pub(crate) painters: std::collections::HashMap<u8, ssx3_formats::world::painter::Painter>,
    pub(crate) cam_prev: (Vec3, Vec3),
    /// Player 1's camera reset by the replay (`cam_ctrl_reset` `0x15CD60`,
    /// which clears its view's lens, `splash_clear_view` `0x2F3ED0`), until
    /// the lens (`crate::fx::splash`) clears.
    pub(crate) lens_clear: bool,
    /// Your pad's chase manual camera inputs this tick (the Manual replay
    /// camera's, [`camera::Target::sticks`]): the left stick and the right
    /// stick's x.
    pub(crate) sticks: [f32; 3],
    /// The script engine's cinematics (`crate::nis`): the race's intro.
    pub(crate) cine: crate::nis::Cine,
    /// The racers' riders as set up (file-name prefixes, you first).
    pub(crate) names: Vec<String>,
    /// The trick event's handler, when the event is one the port runs.
    pub(crate) trick: Option<Trick>,
    /// World Circuit's race in heats.
    pub(crate) heats: Option<Heats>,
    /// A World Circuit challenge's handler (`crate::challenge`): the peak
    /// challenges, the rival points challenge.
    pub(crate) challenge: Option<crate::challenge::Challenge>,
    /// NewRace as the race was set up: the set-up's mode (`[0x535611]`),
    /// the event's index (its record's first word), its kind
    /// (`[0x535610]`) and type (`[0x535612]`); none for the viewer's race.
    pub(crate) newrace: Option<(u8, u8, u8, u8)>,
    /// The racers whose character a heat's seating changed, to be drawn
    /// anew ([`reseat`]).
    pub(crate) reseat: Vec<usize>,
    /// The AI riders hidden for good (`riders_ai_hide`, `0x12AB20`: each
    /// one's `+0x884` cleared) and the drawn frame count
    /// (`crate::audio::AudioFrame::frames`) past which they have settled
    /// (`+0x888`, the renderer's count + 4), until they are deleted.
    pub(crate) ai_hidden: Option<u64>,
    /// The set-up ticks of each computer rider made anew, the racers' last
    /// ones in their order (`riders_setup_step` sets the first not set up
    /// going): with [`ssx3_race::race::Race::setup_ticks`], which of them
    /// is set up yet ([`set_up`]).
    pub(crate) setup_each: Vec<u32>,
    /// Each racer's machine resets so far (`machine_reset` `0x111890`: a
    /// reset or placing, `rider_restart`, a cinematic's begin
    /// `rider_reset_for_run` and its end), a count the effects compare
    /// with the one they last saw ([`machine_resets`]): the eleven effects
    /// reset.
    pub(crate) machine_resets: Vec<u32>,
    /// The transport streams another event in (state 14's phase 2): the
    /// start sequence's placement selects free ride's game mode for it
    /// ([`put_away_event`]).
    pub(crate) transported: bool,
    /// World Circuit's free ride (kind 4): no countdown, also when the race
    /// is set up again ([`restart`]).
    pub(crate) free_ride: bool,
    /// Every location's course, radar and triggers, for the transport's
    /// event change ([`switch_event`]).
    pub(crate) events: std::sync::Arc<EventWorld>,
    /// Multiplayer's second player (racer 1, `--players 2`): its camera,
    /// the split screen's views and its autopilot (`crate::views`).
    pub(crate) second: Option<Box<crate::views::Second>>,
    /// The race's generator (`0x4C8F48`) as no event holds it: seeded at
    /// the load (`race_rng_seed`), given back by an event put away, drawn
    /// by the next event's set-up ([`enter_in_place`]).
    pub(crate) race_rng: ssx3_rider::rand::Rand,
    /// How many times a rider's machine reset has restarted the
    /// WorldPainter's queries (`machine_reset` `0x111890` →
    /// `wp_queries_restart`): every rider's reset or placing, and the
    /// race's restart; the effects' queries snap when it moves
    /// (`crate::render::fog::queries_restarted`).
    pub(crate) wp_restarts: u32,
    /// The racer this machine's player rides and its camera follows: 0,
    /// but in a race of the `online` mod (`crate::mods::online_race`),
    /// where the slots are the host's order on every machine.
    pub(crate) you: usize,
    /// A race of the `online` mod: the other players' riders are another
    /// machine's, heard and shown as the AI's are (`Ride::local`).
    pub(crate) online: bool,
    /// A race of the `online` mod: this machine's player's career's
    /// rivalries (its profile's, bank 0, decayed as the race was set up),
    /// for which the race's own (a new career's, the same on every
    /// machine) stand in; tallied for this player's knocks on the AI
    /// riders (`docs/online.md`, *The rivals' messages*). Not in the
    /// rollback's snapshot: the career's side, as first stepped.
    pub(crate) career_rivalries: Option<Box<ssx3_rider::rivals::Relations>>,
}

/// The players' chosen cameras (`camera::Choices`), outside any race as the
/// console keeps them: Mid from start-up, each race's camera made on yours,
/// V cycling Mid, Far, Near in place of the pause menu's option.
#[derive(Resource, Default)]
pub(crate) struct CameraChoices(pub camera::Choices);

/// V's order, with the names it logs.
const CAMERAS: [(&str, u32); 3] = [("Mid", camera::MID.id), ("Far", camera::FAR.id), ("Near", camera::NEAR.id)];

/// What the camera reads of racer `k` (`RiderCameraTarget`): the hips as
/// drawn (or 90 cm over the board), its motion and mode.
pub(crate) fn camera_target(ride: &Ride, k: usize) -> camera::Target {
    let b = &ride.race.racers[k].board;
    let mode = b.physics_mode();
    camera::Target {
        // The hips bone as this tick posed it (`RiderCameraTarget` reads
        // the bone after the riders' tick), not as last drawn: a drawn pose
        // lies a varying share of a tick behind, which shook the camera.
        hips: b.posed.hips.map_or(b.pos + b.normal * 90.0, |(h, _)| b.pos + h),
        root: b.pos,
        vel: b.vel,
        // The frame's forward (`+0x1B0`) and the ground normal before the
        // last probe or touchdown (`+0x380`), as `RiderCameraTarget` reads.
        forward: b.frame_forward(),
        prev_normal: b.ground.prev_normal,
        mode,
        boost: b.boosts.boost,
        crouch: b.smooth.crouch.value,
        surface: b.ground.surface,
        section: b.ground.section,
        tangent: b.stall.map_or(Vec3::ZERO, |s| s.tangent),
        landing: b.landing.at,
        flight_time: b.landing.predictor.time,
        landing_angle: b.landing.predicted.map_or(0.0, |(n, v, _)| {
            let m = n.length() * v.length();
            if m < 0.001 { 0.0 } else { (n.dot(-v) / m).clamp(-1.0, 1.0).acos() }
        }),
        kick: b.kick,
        launch: b.launch,
        sticks: if k == 0 { ride.sticks } else { [0.0; 3] },
    }
}

/// Your latest input, read every frame and used by every step, and player
/// 2's (`--players 2`).
#[derive(Resource, Default)]
pub(crate) struct PadInput(pub(crate) Input, pub(crate) TrickInput, pub(crate) (Input, TrickInput));

/// Which racer a rider model belongs to.
#[derive(Component)]
pub struct RacerIndex(pub usize);

/// The camera following you: the game's chase camera (`Ride::camera`).
#[derive(Component)]
pub struct ChaseCam;

#[derive(Component)]
pub(crate) struct BoardVisual(pub(crate) usize);

#[derive(Component)]
pub(crate) struct Hud;

/// The screen's fade while a player's rider resets (state 9, `0x12F230`: a
/// viewport fade with two full-screen effects in (1, 1, 1), `0x2EB838`), by
/// the view its transition is drawn in (`transition_draw` `0x2E4510` draws
/// only in its own view, its 640 × 480 quad over that view's viewport).
#[derive(Component)]
struct Fade(usize);

/// Game direction to Bevy direction: `(x, y, z)` to `(x, z, -y)`.
pub(crate) fn dir_to_bevy(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y)
}

/// The human players of a race, in its first slots: Multiplayer's two
/// (`crate::views`) in its race and trick events (`mp_trick`: no trick
/// event, or a Multiplayer one) but never in World Circuit's heats, a
/// challenge or free ride (`solo_only`); a race of the `online` mod's
/// (`crate::mods::online_race`) all its seats (`asked`), whatever its
/// event, a World Circuit heat's included; else one. Before a heat of the
/// `online` mod counted its two players as one (Multiplayer's rule), and
/// its second player's rider was the AI's from the load.
pub(crate) fn racing_players(asked: usize, online: bool, trace: bool, mp_trick: bool, solo_only: bool, riders: usize) -> usize {
    if trace {
        1
    } else if online {
        asked.clamp(1, riders.max(1))
    } else if asked == 2 && mp_trick && !solo_only && riders >= 2 {
        2
    } else {
        1
    }
}

/// Builds the collision world, the course and the race, and returns where each
/// racer stands and faces (Bevy space), you first, or why it can't.
#[allow(clippy::too_many_arguments)]
pub fn setup(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<crate::render::gs::RiderMaterial>,
    images: &mut Assets<Image>,
    w: &World,
    args: &Args,
    location: u8,
    riders: &[&str],
    trace: Option<crate::trace_view::Trace>,
    rules: ssx3_rider::rules::Rules,
    trick: Option<Trick>,
    heats: Option<Heats>,
    challenge: Option<crate::challenge::Challenge>,
    game_rand: ssx3_rider::rand::Rand,
    career: &crate::save::Career,
    free_ride: bool,
    players: usize,
    online: bool,
    race_rng: ssx3_rider::rand::Rand,
    collision: Option<CollisionWorld>,
    start: ssx3_race::race::StartMode,
    roots: ssx3_fx::octree::Roots,
) -> Result<Vec<(Vec3, Vec3)>, String> {
    let ssb = std::path::Path::new(&args.world);
    let read = |ext: &str| ssx3_formats::data::read(ssb.with_extension(ext)).map_err(|e| format!("bam.{ext}: {e}"));
    let mut names = Names::parse(&read("psm")?, &read("phm")?).map_err(|e| e.to_string())?;
    // The locations' names, which give each its section (`Ground::section`).
    names.locations = ssx3_formats::world::sdb::location_names(&read("sdb")?).map_err(|e| e.to_string())?;
    // Section 43's location (`TRANSP`), whose NIS table the transports'
    // flights take their marks from.
    let transp = names.locations.iter().position(|n| n == "TRANSP").and_then(|l| u8::try_from(l).ok());
    let location_names = names.locations.clone();
    let mp_trick = trick.as_ref().is_none_or(|t| t.event.multiplayer.is_some());
    let players = racing_players(players, online, trace.is_some(), mp_trick, heats.is_some() || challenge.is_some() || free_ride, riders.len());
    let started = std::time::Instant::now();
    let pilot = None;
    // A trace's replay makes the race and its world itself (`crate::trace_view`).
    let (world, race) = match trace {
        Some(trace) => crate::trace_view::start(commands, w, names, args, location, trace)?,
        None => {
            // Built on the load's thread when it could be (`crate::world`).
            let world = collision.unwrap_or_else(|| collide::from_world(w, &names));
            let course = ssx3_race::line::course(w, location).ok_or(format!("location {location} has no race line"))?;
            info!("collision: {} triangles in {:.1?}; race line {:.0} m to the finish", world.tris.len(), started.elapsed(), course.finish / 100.0);
            let anims = std::path::Path::new(&args.world).ancestors().nth(6).and_then(|x| ssx3_rider::anim::Library::load(&x.join("DATA/CHAR"))).map(std::sync::Arc::new);
            let countdown = has_countdown(free_ride, challenge.as_ref(), heats.as_ref());
            let seated = Seated { riders, trick: trick.as_ref(), world_circuit: heats.is_some() || challenge.is_some(), challenge: challenge.as_ref(), countdown, location, players, start, kept: None };
            let mut race = make_race(&world, course, args, &seated, rules, anims, career, None);
            // The game's `rand` as the load left it (one draw seeded the
            // race's generator, `race_rng_seed`).
            race.rand = game_rand;
            (world, race)
        }
    };
    // The cinematics (Quick Play's: the set-up's mode 1), but for a trace's
    // replay, which the game recorded past them.
    let cine = if args.trace.is_some() {
        crate::nis::Cine::default()
    } else {
        let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
        let code = ssx3_rider::rivals::course_code(&world, location);
        crate::nis::Cine::load(extracted, code.as_deref(), w, location, transp, (&race.characters(), race.cast()), 1)
    };
    let log = match &args.ride_log {
        Some(p) => {
            let mut f = std::io::BufWriter::new(std::fs::File::create(p).map_err(|e| format!("{p}: {e}"))?);
            // A modded ride isn't the game's: its log says so first.
            if !args.mods.is_faithful() {
                writeln!(f, "# mods: {}", args.mods).map_err(|e| e.to_string())?;
            }
            writeln!(f, "{}", Sample::CSV_HEADER).map_err(|e| e.to_string())?;
            Some(f)
        }
        None => None,
    };
    let starts = race.racers.iter().map(|r| (crate::world::to_bevy(r.board.pos.to_array()), dir_to_bevy(r.board.heading))).collect();
    // Boards: the board's space (cm, Z up, the deck along X) to the board
    // entity's (metres, Y up, the nose along X).

    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    for (k, rider) in riders.iter().enumerate().take(race.racers.len()) {
        // Yours from your profile's outfit; the AI's a new career's (bank 2).
        let worn = if k == 0 { career.worn(rider) } else { None };
        spawn_board(commands, meshes, materials, images, extracted, k, rider, worn.as_deref());
    }
    commands.spawn((
        Node { position_type: PositionType::Absolute, top: px(10.0), left: px(12.0), ..default() },
        Text::new(""),
        TextFont { font_size: bevy::text::FontSize::Px(20.0), ..default() },
        TextColor(Color::WHITE),
        Hud,
    ));
    commands.spawn((
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.0)),
        Fade(0),
    ));
    if players == 2 {
        commands.spawn((
            Node { position_type: PositionType::Absolute, left: Val::Percent(50.0), width: Val::Percent(50.0), height: Val::Percent(100.0), ..default() },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.0)),
            Visibility::Hidden,
            Fade(1),
        ));
    }
    crate::nis::spawn_bars(commands);
    // The camera triggers hang under the world's one octree's roots
    // (`crate::world`'s, as the load's blocks grow them).
    commands.insert_race_resource(Ride {
        prev: race.racers.iter().map(|r| r.board.clone()).collect(),
        prev_inputs: race.racers.iter().map(|r| r.anim.inputs).collect(),
        last: RaceEvents::default(),
        shakes: Vec::new(),
        last_input: Input::default(),
        reset_asked: false,
        world,
        race,
        location,
        radar: w.radars.iter().find(|(l, _)| *l == location).map(|(_, r)| r.clone()),
        auto: args.auto,
        pilot,
        pilot_rand: ssx3_rider::rand::Rand::default(),
        transition: None,
        was_resetting: false,
        log,
        camera: None,
        triggers: w.camera_triggers.iter().find(|(l, _)| *l == location).map(|(_, t)| camera::Triggers::new(t, 2).with_roots(roots)),
        triggers_start: w.camera_triggers.iter().find(|(l, _)| *l == location).map(|(_, t)| camera::Triggers::new(t, 2).with_roots(roots)),
        begun: false,
        painters: w.painters.iter().cloned().collect(),
        cam_prev: (Vec3::ZERO, Vec3::ZERO),
        lens_clear: false,
        sticks: [0.0; 3],
        cine,
        names: riders.iter().map(|s| s.to_string()).collect(),
        trick,
        heats,
        challenge,
        newrace: None,
        reseat: Vec::new(),
        ai_hidden: None,
        setup_each: Vec::new(),
        machine_resets: Vec::new(),
        transported: false,
        free_ride,
        events: std::sync::Arc::new(EventWorld::new(w, location_names, roots)),
        second: (players == 2).then(|| Box::new(crate::views::Second::new(w.camera_triggers.iter().find(|(l, _)| *l == location).map(|(_, t)| camera::Triggers::new(t, 2).with_roots(roots))))),
        race_rng,
        wp_restarts: 0,
        you: 0,
        online: false,
        career_rivalries: None,
    });
    Ok(starts)
}

/// What riding another event needs of the world, kept from the load for
/// the transport's event change (the world's other parts are the race's
/// already: the port keeps every location's collision and scripts): each
/// location's course (its race line and start records), radar and camera
/// triggers.
#[derive(Default, Clone)]
pub(crate) struct EventWorld {
    /// The stream index's location names, by location.
    pub(crate) locations: Vec<String>,
    courses: std::collections::HashMap<u8, ssx3_race::line::Course>,
    radars: std::collections::HashMap<u8, ssx3_formats::world::radar::Radar>,
    triggers: std::collections::HashMap<u8, camera::Triggers>,
}

impl EventWorld {
    fn new(w: &World, names: Vec<String>, roots: ssx3_fx::octree::Roots) -> Self {
        let mut locations: Vec<u8> = w.paths.iter().map(|(l, _, _)| *l).collect();
        locations.sort_unstable();
        locations.dedup();
        EventWorld {
            courses: locations.into_iter().filter_map(|l| Some((l, ssx3_race::line::course(w, l)?))).collect(),
            radars: w.radars.iter().cloned().collect(),
            locations: names,
            triggers: w.camera_triggers.iter().map(|(l, t)| (*l, camera::Triggers::new(t, 2).with_roots(roots))).collect(),
        }
    }
}

/// The race moved to another event's location in place (the transport's
/// event change, `section_event_ready` `0x22DF40`: the race setup's event
/// the one streamed): its course, radar and camera triggers; the riders
/// set up on it again (`Race::restarted`, the race's own random numbers
/// kept) and the player put at the spawn point (`rider_spawn_point`,
/// `0x123F38`, kind 3: the event's kind-2 record `spot`), at rest, with the
/// camera started there; without a spot (native 68's change, no placement
/// pending: `rider_spawn_point` gives the rider's place) every rider kept
/// as it rides, its paths started again on the new course
/// (`Race::paths_load`, `race_paths_load` `0x12A340`), the clock and the
/// camera kept. Whether it could: a location without a course stays put.
/// The world's one octree's roots grown by a location streamed in
/// (`crate::world::stream`): every camera trigger set filed under them again
/// (theirs are entries of that octree).
pub(crate) fn set_roots(ride: &mut Ride, roots: ssx3_fx::octree::Roots) {
    let second = ride.second.as_mut().and_then(|s| s.triggers.as_mut());
    let events = std::sync::Arc::make_mut(&mut ride.events);
    for t in ride.triggers.iter_mut().chain(ride.triggers_start.iter_mut()).chain(events.triggers.values_mut()).chain(second) {
        t.set_roots(roots);
    }
}

pub(crate) fn switch_event(ride: &mut Ride, location: u8, spot: Option<u32>) -> bool {
    let Some(course) = ride.events.courses.get(&location).cloned() else { return false };
    ride.location = location;
    ride.radar = ride.events.radars.get(&location).cloned();
    ride.triggers = ride.events.triggers.get(&location).cloned();
    ride.triggers_start.clone_from(&ride.triggers);
    // Without a spot the riders ride on untouched: the path block's load
    // starts their paths again where they are (`race_paths_load`).
    let Some(spot) = spot else {
        ride.race.paths_load(course);
        if let Some(p) = ride.pilot.as_mut() {
            *p = p.paths_started(&ride.race.course.ai, &ride.race.racers[0].board, ride.race.course.start_path(0));
        }
        if let Some(s) = ride.second.as_deref_mut()
            && let (Some(p), Some(r)) = (s.pilot.as_mut(), ride.race.racers.get(1))
        {
            *p = p.paths_started(&ride.race.course.ai, &r.board, ride.race.course.start_path(1));
        }
        return true;
    };
    let rand = ride.race.rand;
    ride.race.course = std::sync::Arc::new(course);
    let mut race = ride.race.restarted(&ride.world, ride.countdown());
    race.rand = rand;
    ride.race = race;
    machine_reset_all(ride);
    if let Some((point, dir)) = ride.race.course.spot(spot) {
        let r = &mut *ride;
        r.race.reset_to_start(&r.world, 0, point, dir);
    }
    ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
    ride.prev_inputs = ride.race.racers.iter().map(|r| r.anim.inputs).collect();
    ride.last = RaceEvents::default();
    clear_transitions(ride);
    ride.was_resetting = false;
    ride.pilot = None;
    let target = camera_target(ride, 0);
    if let Some(c) = ride.camera.as_mut() {
        c.restart(&target);
        ride.cam_prev = (c.view, c.look);
    }
    true
}

/// Racer `k`'s machine reset (`machine_reset`, `0x111890`): its effects
/// reset as they next step ([`machine_resets`]).
pub(crate) fn machine_reset(ride: &mut Ride, k: usize) {
    if ride.machine_resets.len() <= k {
        ride.machine_resets.resize(k + 1, 0);
    }
    ride.machine_resets[k] = ride.machine_resets[k].wrapping_add(1);
}

/// Every racer's machine reset (`rider_restart` for each).
pub(crate) fn machine_reset_all(ride: &mut Ride) {
    for k in 0..ride.race.racers.len() {
        machine_reset(ride, k);
    }
}

/// The racers whose machine reset since `seen` was last brought up to date
/// here (an effect's own count of what it has seen).
pub(crate) fn machine_resets(ride: &Ride, seen: &mut Vec<u32>) -> Vec<usize> {
    let now = &ride.machine_resets;
    let out = (0..now.len()).filter(|&k| seen.get(k).copied().unwrap_or(0) != now[k]).collect();
    seen.clone_from(now);
    out
}

/// The AI riders hidden for good at drawn frame `frames`
/// (`riders_ai_hide` `0x12AB20`: `+0x884` cleared, `+0x888` the renderer's
/// frame count + 4; `riders_actors_hide` `0x12AC48` likewise for the
/// actors, which are the race's riders here): no longer drawn
/// (`rider_visible`), they ride on until deleted.
pub(crate) fn hide_ai(ride: &mut Ride, frames: u64) {
    if ride.ai_hidden.is_none() && ride.race.racers.iter().any(|r| matches!(r.control, ssx3_race::race::Control::Ai(_))) {
        ride.ai_hidden = Some(frames + 4);
    }
}

/// Whether hidden AI riders haven't settled (`riders_ai_hide_settled`
/// `0x12ABD0`: `rider_hide_settled` `0x11C0E0`, `+0x888` below the frame
/// count, asked of each).
pub(crate) fn hiding(ride: &Ride, frames: u64) -> bool {
    ride.ai_hidden.is_some_and(|f| frames <= f)
}

/// Computer riders made anew not yet set up (`riders_ready` `0x12A180`
/// false: [`ssx3_race::race::Race::setup_ticks`] left).
pub(crate) fn setting_up(ride: &Ride) -> bool {
    ride.race.setup_ticks > 0
}

/// Whether racer `k` is set up (`Rider+0x880` = 7, which `rider_visible`
/// `0x122278` asks before drawing it): the players and the riders made at
/// the load are; one made anew once the ticks left are no more than those
/// of the riders after it.
pub(crate) fn set_up(ride: &Ride, k: usize) -> bool {
    let first = ride.race.racers.len().saturating_sub(ride.setup_each.len());
    k < first || ride.race.setup_ticks <= ride.setup_each.get(k - first + 1..).map_or(0, |t| t.iter().sum())
}

/// Each computer rider's set-up ticks (`crate::rider::setup_ticks`).
fn setup_ticks_each<'a>(args: &Args, names: impl IntoIterator<Item = &'a String>) -> Vec<u32> {
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    names.into_iter().map(|n| crate::rider::setup_ticks(extracted, n)).collect()
}

/// The AI riders deleted (`0x12B030`: `riders_ai_delete` `0x12AE38`;
/// `0x12B000` the actors, the race's riders here): the players ride on as
/// they are (`Race::delete_ai`), and the deleted riders' models taken down
/// by `commands`.
pub(crate) fn delete_ai(ride: &mut Ride, commands: &mut Commands) {
    ride.ai_hidden = None;
    ride.race.setup_ticks = 0;
    ride.setup_each.clear();
    ride.race.delete_actors();
    let players = ride.race.racers.iter().take_while(|r| matches!(r.control, ssx3_race::race::Control::Player)).count();
    if players == ride.race.racers.len() {
        return;
    }
    ride.race.delete_ai();
    ride.names.truncate(players);
    ride.prev.truncate(players);
    ride.prev_inputs.truncate(players);
    ride.reseat.retain(|&k| k < players);
    commands.queue(move |w: &mut bevy::ecs::world::World| {
        let mut doomed: Vec<Entity> = w.query::<(Entity, &RacerIndex)>().iter(w).filter(|(_, i)| i.0 >= players).map(|(e, _)| e).collect();
        doomed.extend(w.query::<(Entity, &BoardVisual)>().iter(w).filter(|(_, i)| i.0 >= players).map(|(e, _)| e));
        for e in doomed {
            if let Ok(e) = w.get_entity_mut(e) {
                e.despawn();
            }
        }
    });
}

/// The rider each actor is made as (`riders_create_actors` `0x129FF8`):
/// actor k's character the riders' manager's `+0x20`/`+0x24`[k] into its
/// NewPlayer slot (`0x147338`, the slot's `+0x11`, committed), with no
/// profile (`newplayer_set_profile(…, −1)`: `rider_profile` then bank 2,
/// a new career's outfit, as the AI riders') and no override (`0x1473D0`
/// with 0). The words are the trick event's set-up's (`0x238CF8`, heat 0
/// or 1: the characters of the final's two leaders by the drawn scores,
/// [`ssx3_race::event::TrickEvent::actors`]); 0, Moby, as `riders_reset`
/// leaves them, without one.
fn actor_rider(ride: &Ride, k: usize) -> &'static str {
    let c = ride.trick.as_ref().map_or(0, |t| t.event.actors.get(k).copied().unwrap_or(0));
    crate::ui::frontend::RIDERS.get(c.clamp(0, 9) as usize).copied().unwrap_or("moby")
}

/// State 1's phase 1 outside a solo placement (`gamestate_setup_tick`
/// `0x234288`): in World Circuit (`0x128998`: the set-up's mode
/// `0x535611` 0) with no AI riders (`+0x80`), the actors wanted (`+0x94`:
/// 0 for a race, kind 0; else 2, so a big air's and a half pipe's, which
/// have no AI rider) made as `riders_create_actors` makes them, off
/// ([`ssx3_race::race::Race::create_actors`]).
pub(crate) fn actors_make(ride: &mut Ride, setup: Option<&crate::mode::RaceSetup>) {
    let Some(setup) = setup else { return };
    if setup.mode() != 0 || ride.race.cast().ai != 0 {
        return;
    }
    let kind = setup.event().map_or(ssx3_race::event::kind::RACE, |e| e.1);
    let wanted = if kind == ssx3_race::event::kind::RACE { 0 } else { 2 };
    let names = [actor_rider(ride, 0), actor_rider(ride, 1)];
    ride.race.create_actors(&ride.world, wanted, |k, b| seat_rider(b, names.get(k).copied().unwrap_or("moby")));
    if !ride.race.actors.is_empty() {
        info!("actors: {} ({names:?})", ride.race.actors.len());
    }
    set_cast(ride);
}

/// The actors on (state 1's phase 3: `+0x8C` = 1): the last racers again,
/// on their slots, their models made.
pub(crate) fn actors_on(ride: &mut Ride) {
    if ride.race.actors.is_empty() {
        return;
    }
    let m = ride.race.racers.len();
    ride.race.actors_show(&ride.world);
    for k in m..ride.race.racers.len() {
        let r = &ride.race.racers[k];
        ride.names.truncate(k);
        ride.names.push(crate::ui::frontend::RIDERS.get(r.board.character).copied().unwrap_or("moby").to_string());
        ride.prev.truncate(k);
        ride.prev.push(r.board.clone());
        ride.prev_inputs.truncate(k);
        ride.prev_inputs.push(r.anim.inputs);
        if !ride.reseat.contains(&k) {
            ride.reseat.push(k);
        }
    }
    set_cast(ride);
}

/// The actors off (state 1's leave: `+0x8C` = 0): kept in the race's
/// lists for the cast, neither ticked nor drawn: their models taken down
/// by `commands`.
pub(crate) fn actors_off(ride: &mut Ride, commands: &mut Commands) {
    if ride.race.actors_on == 0 {
        return;
    }
    ride.race.actors_hide();
    let n = ride.race.racers.len();
    ride.names.truncate(n);
    ride.prev.truncate(n);
    ride.prev_inputs.truncate(n);
    ride.reseat.retain(|&k| k < n);
    ride.cine.acting.truncate(n);
    set_cast(ride);
    commands.queue(move |w: &mut bevy::ecs::world::World| {
        let mut doomed: Vec<Entity> = w.query::<(Entity, &RacerIndex)>().iter(w).filter(|(_, i)| i.0 >= n).map(|(e, _)| e).collect();
        doomed.extend(w.query::<(Entity, &BoardVisual)>().iter(w).filter(|(_, i)| i.0 >= n).map(|(e, _)| e));
        for e in doomed {
            if let Ok(e) = w.get_entity_mut(e) {
                e.despawn();
            }
        }
    });
}

/// The cinematics' cast from the race's riders (`nis_cast_masks`,
/// `nis_cast_rider`: every rider's character, the players, AI riders and
/// actors).
pub(crate) fn set_cast(ride: &mut Ride) {
    let (characters, cast) = (ride.race.characters(), ride.race.cast());
    ride.cine.set_cast(&characters, cast);
}

/// The start sequence's placement after native 68's event change (its
/// phase 2, `gamestate_start_side_tick` `0x234F58`, read 2026-10-14): the
/// game mode selected for the set-up's type unless it is a time or points
/// challenge's (6–11: `gamemode_select(manager, type)`, the old handler
/// reset, the new one set up as a new event from the race's generator),
/// the AI count its riders less its humans (`+0x10` − `+0x14`; free
/// ride's 0, `0x23B048`) and their characters from its slots, the AI
/// riders and actors deleted (`0x12B030`, `0x12B000`) and that count made
/// anew (`riders_create_ai` through `0x128958`), each on its slot by
/// `rider_restart` (phase 3's `riders_restart(0)` for a race restarts the
/// AI riders alone), with their stats by the event's peak and their skills
/// by the profile's difficulty (`ai_set_be_level`, `ai_init`). The players
/// ride on as they are; the handlers and seats are the load's
/// (`crate::world`).
pub(crate) fn side_place(ride: &mut Ride, args: &Args, setup: Option<&crate::mode::RaceSetup>, career: &crate::save::Career, commands: &mut Commands) {
    delete_ai(ride, commands);
    let (Some(setup), Some(you)) = (setup, ride.names.first().cloned()) else { return };
    let Some((_, kind, event_type)) = setup.event() else { return };
    let players = ride.race.racers.len();
    // One generator: what the old handler drew stays drawn.
    let mut rng = ride.heats.as_ref().map(|h| h.rng).or(ride.trick.as_ref().map(|t| t.rng)).unwrap_or(ride.race_rng);
    let mut quick = None;
    ride.newrace = newrace_of(setup);
    if !(6..=11).contains(&event_type) {
        ride.trick = trick_event(args, setup, &you, rng, career);
        ride.heats = race_event(setup, &you, rng);
        ride.challenge = crate::challenge::challenge_event(args, setup, &you, career);
        ride.free_ride = kind == ssx3_race::event::kind::FREE_RIDE;
        quick = quick_play_riders(setup, &you, &mut rng);
        if ride.heats.is_none() && ride.trick.is_none() {
            ride.race_rng = rng;
        }
    }
    let names = match quick {
        _ if ride.trick.is_none() && ride.heats.is_none() && !ride.free_ride && players == 2 => crate::views::mp_riders(&you, &setup.rider2(), rng),
        _ if ride.trick.as_ref().is_some_and(|t| t.event.multiplayer.is_some()) => Vec::new(),
        _ if ride.challenge.is_some() => ride.challenge.as_ref().map(|c| c.riders(&you)).unwrap_or_default(),
        Some(q) => q,
        None => event_riders(&you, ride.trick.as_ref(), ride.heats.as_ref(), ride.free_ride),
    };
    let new: Vec<String> = names.into_iter().skip(players).collect();
    if new.is_empty() {
        return;
    }
    ride.race.create_ai(&ride.world, new.len(), |i, b| seat_rider(b, &new[i]));
    let each = setup_ticks_each(args, &new);
    ride.race.setup_ticks += each.iter().sum::<u32>();
    ride.setup_each.extend(each);
    let code = ssx3_rider::rivals::course_code(&ride.world, ride.location);
    ride.race.set_ai_stats(code.as_deref().map_or(0, ssx3_rider::stats::event_peak));
    let character = ride.race.racers[0].board.character;
    let race_kind = ride.trick.is_none() && ride.challenge.is_none();
    let difficulty = if race_kind { career.race_difficulty(character) } else { career.difficulty(character) };
    ride.race.set_ai_skill(difficulty.map_or(ssx3_race::ai::DIFFICULTY, |d| d.max(0) as u32), code.as_deref().and_then(ssx3_rider::stats::event_index), kind);
    info!("event change: {} AI riders made anew ({})", new.len(), new.join(", "));
    for (k, r) in ride.race.racers.iter().enumerate().skip(players) {
        ride.prev.push(r.board.clone());
        ride.prev_inputs.push(r.anim.inputs);
        ride.reseat.push(k);
    }
    ride.names.extend(new);
    set_cast(ride);
}

/// An event's riders put away for free ride (state 10's start sequence,
/// its phase 2, `0x234F58`: free ride's game mode selected, its AI count
/// 0 written, the AI riders deleted, `0x12B030`, `0x12B000`): the player
/// alone, as it was, the heats and the trick event's handler gone, the
/// race set up again for one rider without a countdown (its random
/// numbers kept), and
/// the AI riders' models taken down by `commands` (every entity of a
/// racer past the first). Whether there was anything to put away.
pub(crate) fn put_away_event(ride: &mut Ride, commands: &mut Commands) -> bool {
    if ride.race.racers.len() <= 1 && ride.heats.is_none() && ride.trick.is_none() && ride.challenge.is_none() {
        return false;
    }
    ride.challenge = None;
    ride.ai_hidden = None;
    ride.race.delete_actors();
    ride.race.racers.truncate(1);
    ride.names.truncate(1);
    // The race's generator is one: what the event drew stays drawn.
    if let Some(h) = ride.heats.take() {
        ride.race_rng = h.rng;
    }
    if let Some(t) = ride.trick.take() {
        ride.race_rng = t.rng;
    }
    ride.free_ride = true;
    ride.reseat.clear();
    // Free ride's game mode (`gamemode_select(…, 12)`) before the race's
    // reset restarts the player (`rider_restart` in kind 4).
    ride.race.start.kind = ssx3_race::event::kind::FREE_RIDE;
    let rand = ride.race.rand;
    let you = ride.race.racers[0].clone();
    let mut race = ride.race.restarted(&ride.world, 0.0);
    race.rand = rand;
    // The phase leaves the player as it is: no restart, no machine reset
    // (its rider and its effects ride on).
    race.racers[0] = you;
    ride.race = race;
    ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
    ride.prev_inputs = ride.race.racers.iter().map(|r| r.anim.inputs).collect();
    ride.last = RaceEvents::default();
    clear_transitions(ride);
    ride.was_resetting = false;
    ride.pilot = None;
    commands.queue(|w: &mut bevy::ecs::world::World| {
        let mut doomed: Vec<Entity> = w.query::<(Entity, &RacerIndex)>().iter(w).filter(|(_, i)| i.0 > 0).map(|(e, _)| e).collect();
        doomed.extend(w.query::<(Entity, &BoardVisual)>().iter(w).filter(|(_, i)| i.0 > 0).map(|(e, _)| e));
        let n = doomed.len();
        for e in doomed {
            if let Ok(e) = w.get_entity_mut(e) {
                e.despawn();
            }
        }
        info!("free ride: the event's riders put away ({n} entities)");
    });
    true
}

/// An event entered from its start volume in place (`section_enter_event`
/// `0x22D6B8`: the game mode selected for the event's type, its handler's
/// set-up seating the riders from the race's generator; state 1 with
/// parameter 1, whose enter writes the AI count and characters and whose
/// leave makes the AI riders missing, `riders_create_ai` through
/// `0x128958`, and places every rider, `riders_restart_in(3)`): the
/// event's handler (World Circuit's heats, a trick event's) made as the
/// load makes it, from `setup` (NewRace with the volume's kind and type),
/// and the race made again on the course where the player stands with you
/// and the AI riders on their slots, its rivalries and random numbers
/// kept. The world, the scripts and the camera stay. Whether it could.
pub(crate) fn enter_in_place(ride: &mut Ride, args: &Args, setup: &crate::mode::RaceSetup, career: &crate::save::Career) -> bool {
    let Some(you) = ride.names.first().cloned() else { return false };
    ride.newrace = newrace_of(setup);
    let trick = trick_event(args, setup, &you, ride.race_rng, career);
    let heats = race_event(setup, &you, ride.race_rng);
    let free_ride = setup.event().is_some_and(|e| e.1 == ssx3_race::event::kind::FREE_RIDE);
    let names = event_riders(&you, trick.as_ref(), heats.as_ref(), free_ride);
    let riders: Vec<&str> = names.iter().map(String::as_str).collect();
    let countdown = has_countdown(free_ride, None, heats.as_ref());
    let seated = Seated { riders: &riders, trick: trick.as_ref(), world_circuit: heats.is_some(), challenge: None, countdown, location: ride.location, players: 1, start: start_mode(setup), kept: ride.race.racers.first().map(|r| &r.board) };
    let mut race = make_race(&ride.world, ssx3_race::line::Course::clone(&ride.race.course), args, &seated, ride.race.rules, ride.race.anims.clone(), career, Some(ride.race.relations.clone()));
    race.rand = ride.race.rand;
    race.painter = ride.race.painter;
    race.nis_location = ride.race.nis_location;
    race.finish_line = ride.race.finish_line;
    // The AI riders state 1's phase 1 makes (`0x128958`), its phase 2
    // setting them up a tick at a time.
    let each = setup_ticks_each(args, names.iter().skip(1));
    race.setup_ticks = each.iter().sum();
    info!("event entered in place: {} riders ({})", riders.len(), names.join(", "));
    ride.race = race;
    ride.setup_each = each;
    ride.reseat = (1..names.len()).collect();
    ride.names = names;
    ride.trick = trick;
    ride.heats = heats;
    ride.challenge = None;
    ride.free_ride = free_ride;
    ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
    ride.prev_inputs = ride.race.racers.iter().map(|r| r.anim.inputs).collect();
    ride.last = RaceEvents::default();
    clear_transitions(ride);
    ride.was_resetting = false;
    ride.pilot = None;
    ride.begun = false;
    set_cast(ride);
    let target = camera_target(ride, 0);
    if let Some(c) = ride.camera.as_mut() {
        c.restart(&target);
        ride.cam_prev = (c.view, c.look);
    }
    true
}

/// `rider_spawn_point`'s kind 3 (`0x123F38`): the kind-2 start record by
/// the event loaded: a course or the debug track id 1, the back country's
/// the rider's slot (`Rider+0x86C`; the player's 0), a station's id 0.
pub(crate) fn spawn_spot(event: u8) -> u32 {
    match event {
        14..=16 => 0,
        17..=21 => 0,
        _ => 1,
    }
}

/// The world scripts reset and started again (`wscriptman_reset`,
/// `scripts_start`: state 10's enter, `0x235498`), drawing on from the
/// race's random numbers; the objects stay as they are (no `race_reset`:
/// what the scripts hid stays hidden).
pub(crate) fn scripts_reset(ride: &mut Ride, scripts: &mut crate::world::WorldScripts) {
    let mut rand = ride.race.rand;
    scripts.scripts.reset(&mut rand, &mut ride.world);
    ride.race.rand = rand;
}

pub fn chase_cam(feet: Vec3, facing: Vec3) -> (ChaseCam, Transform) {
    let dir = facing.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let eye = feet - dir * 4.5 + Vec3::Y * 1.8;
    (ChaseCam, Transform::from_translation(eye).looking_at(feet + Vec3::Y, Vec3::Y))
}

/// Stick deadzone (of full deflection), and how long a gamepad must rest
/// before it counts (s).
pub(crate) const STICK_DEADZONE: f32 = 0.2;
const PAD_REST: f32 = 0.5;

/// Per gamepad: seconds at rest so far, whether it counts, and whether it was
/// reported as ignored.
#[derive(Default)]
struct PadTrust(std::collections::HashMap<Entity, (f32, bool, bool)>);

/// The stick with a radial deadzone, rescaled to reach 1 at full deflection.
fn dead_zone(v: Vec2) -> Vec2 {
    let len = v.length();
    if len < STICK_DEADZONE { Vec2::ZERO } else { v / len * ((len - STICK_DEADZONE) / (1.0 - STICK_DEADZONE)).min(1.0) }
}

/// One player's controls as read this frame, before the control map
/// ([`Controls::finish`]).
#[derive(Default)]
struct Controls {
    i: Input,
    /// The left stick (`AirAdjRotLR`, `AirAdjRotFB`), the right stick
    /// (`BoardPress`, `BoardPivot`), the D-pad, R3 and the shoulders.
    stick: Vec2,
    right: Vec2,
    dpad: Vec2,
    ollie: bool,
    grabs: u8,
}

impl Controls {
    /// A pad's left stick into the controls: steering, crouch and brake.
    fn left(&mut self, left: Vec2) {
        self.stick += left;
        self.i.steer = (self.i.steer + left.x).clamp(-1.0, 1.0);
        self.i.brake = self.i.brake.max(-left.y);
        self.i.tuck = self.i.tuck.max(left.y);
    }

    /// The game's control map (`DATA/CONFIG/INPUT.MAP`): cruising, the
    /// D-pad steers, tucks and brakes as the stick does (whichever is pushed
    /// further, `CruiseTurn` and the rest); crouching for a jump, only the
    /// stick turns (`PrewindTurn`) and the D-pad prepares tricks; in the air
    /// it spins and flips.
    fn finish(self) -> (Input, TrickInput) {
        let Controls { mut i, stick, right, dpad, ollie, grabs } = self;
        let dpad = dpad.clamp(Vec2::splat(-1.0), Vec2::ONE);
        i.charge_turn = Some(i.steer);
        let (r, l) = (i.steer.max(0.0).max(dpad.x.max(0.0)), (-i.steer).max(0.0).max((-dpad.x).max(0.0)));
        i.steer = r - l;
        i.tuck = i.tuck.max(dpad.y.max(0.0));
        i.brake = i.brake.max((-dpad.y).max(0.0));
        let stick = stick.clamp(Vec2::splat(-1.0), Vec2::ONE);
        (i, TrickInput { spin: dpad.x, flip: dpad.y, adjust: [stick.x, stick.y], grabs, tweak: i.boost, press: [right.x.clamp(-1.0, 1.0), right.y.clamp(-1.0, 1.0)], ollie, ..TrickInput::default() })
    }
}

/// The PS2's two controller ports as the PC's devices fill them (the pad
/// cache reads two, `game_tick_due` `0x227EE0` mapping port 0's buttons into
/// the manager's `+0xA8` and port 1's into `+0xAC`): the keyboard is port
/// 0's, and so is the first gamepad (in the order found); a second gamepad
/// is port 1, and any after it has no port. With `--players 2` and a single
/// gamepad that gamepad is port 1, the keyboard port 0 alone. `device` 0 is
/// the keyboard, 1… the gamepads.
pub(crate) fn device_port(device: usize, gamepads: usize, players2: bool) -> Option<usize> {
    match device {
        0 => Some(0),
        1 => Some(usize::from(gamepads == 1 && players2)),
        2 => Some(1),
        _ => None,
    }
}

/// The ports with a controller (`fe_mainmenu_update` counts them: Multi
/// Play wants two), as [`device_port`] fills them; `--players 2` plugs
/// port 1 in whatever the devices (with no gamepad of its own, the key
/// scripts' `p2…` presses and `--auto` drive it).
pub(crate) fn ports_present(gamepads: usize, players2: bool) -> u8 {
    if gamepads >= 2 || players2 { 2 } else { 1 }
}

/// Each player's controls: each port's devices ([`device_port`]), and each
/// player the port of its slot (`riders_create_players` `0x1298E0`: player
/// p's input is the manager's `+0xB0` + 4 × the slot's `+0x0C`, the pad its
/// character select was chosen with), ports 0 and 1 without the front end.
#[allow(clippy::too_many_arguments)]
fn read_input(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<(Entity, &Gamepad, Option<&Name>, Has<crate::procon::ProPad>)>,
    args: Res<Args>,
    time: Res<Time>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut trust: Local<crate::mode::Fresh<PadTrust>>,
    mut input: ResMut<PadInput>,
    inspect: Option<Res<crate::ui::inspect::Inspect>>,
    ride: Option<Res<Ride>>,
    setup: Option<Res<crate::mode::RaceSetup>>,
) {
    let trust = trust.get(&race_epoch);
    // Frozen (`crate::ui::inspect`), the input stays as the freeze found it: a
    // step rides on with it, and the cameras' keys don't reach the rider.
    if inspect.is_some_and(|i| i.frozen) {
        return;
    }
    let key = |k: KeyCode| f32::from(u8::from(keys.pressed(k)));
    let you = Controls {
        i: Input {
            steer: key(KeyCode::KeyD) - key(KeyCode::KeyA),
            brake: key(KeyCode::KeyS),
            jump: keys.pressed(KeyCode::Space),
            // The keys give no debounced press: the jump's rise stands in.
            jump_pressed: None,
            plant: keys.pressed(KeyCode::KeyF),
            boost: keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
            // Set by the step, from the boost button's edge.
            recover: false,
            // The game's control map (`DATA/CONFIG/INPUT.MAP`): CruiseCrouch is the stick up.
            tuck: key(KeyCode::KeyW),
            charge_turn: None,
        },
        // The stick, for the adjustment in the air (`AirAdjRotLR`, `AirAdjRotFB`).
        stick: Vec2::new(key(KeyCode::KeyD) - key(KeyCode::KeyA), key(KeyCode::KeyW) - key(KeyCode::KeyS)),
        // The right stick: board presses and pivots (`BoardPress`, `BoardPivot`).
        right: Vec2::new(key(KeyCode::KeyL) - key(KeyCode::KeyJ), key(KeyCode::KeyI) - key(KeyCode::KeyK)),
        // The D-pad: tricks, and while cruising also steering (below).
        dpad: Vec2::new(key(KeyCode::ArrowRight) - key(KeyCode::ArrowLeft), key(KeyCode::ArrowUp) - key(KeyCode::ArrowDown)),
        // R3 (`OllieHeld`): the ollie out of a press.
        ollie: keys.pressed(KeyCode::KeyO),
        grabs: [(KeyCode::KeyQ, L1), (KeyCode::Digit1, L2), (KeyCode::KeyE, R1), (KeyCode::Digit3, R2)].iter().filter(|(k, _)| keys.pressed(*k)).fold(0, |m, (_, b)| m | b),
    };
    let other = Controls::default();
    // The gamepads in a fixed order, those that came to rest.
    let mut trusted_pads = Vec::new();
    let mut pads: Vec<_> = pads.iter().collect();
    pads.sort_by_key(|(e, ..)| *e);
    for (entity, pad, name, decoded) in pads {
        if args.no_pad {
            continue;
        }
        // The Pro Controller's reports, decoded by the port
        // (`crate::procon`), can be trusted at once.
        if decoded {
            trusted_pads.push(pad);
            continue;
        }
        let at_rest = pad.get_pressed().next().is_none() && dead_zone(pad.left_stick()) == Vec2::ZERO;
        let (rest, trusted, reported) = trust.0.entry(entity).or_default();
        *rest = if at_rest { *rest + time.delta_secs() } else { 0.0 };
        if !*trusted && *rest >= PAD_REST {
            *trusted = true;
            info!("gamepad {:?} in use", name.map(|n| n.as_str()));
        }
        if !*trusted {
            if time.elapsed_secs() > 5.0 && !*reported {
                *reported = true;
                warn!("ignoring gamepad {:?}: it never comes to rest (buttons held, stick off centre); --no-pad ignores all gamepads", name.map(|n| n.as_str()));
            }
            continue;
        }
        trusted_pads.push(pad);
    }
    // Each gamepad into its port's controls, the keyboard's being port 0's.
    let two = ride.as_ref().is_some_and(|r| r.second.is_some());
    let gamepads = trusted_pads.len();
    let mut ports = [you, other];
    for (k, pad) in trusted_pads.into_iter().enumerate() {
        let Some(port) = device_port(1 + k, gamepads, args.players == 2) else { continue };
        let c = &mut ports[port];
        let shoulders = [(GamepadButton::LeftTrigger, L1), (GamepadButton::LeftTrigger2, L2), (GamepadButton::RightTrigger, R1), (GamepadButton::RightTrigger2, R2)];
        c.grabs |= shoulders.iter().filter(|(b, _)| pad.pressed(*b)).fold(0, |m, (_, b)| m | b);
        let button = |b: GamepadButton| f32::from(u8::from(pad.pressed(b)));
        // (The mods' Select layer's presses are kept from here by the
        // overlay's gate, `crate::ui::select_layer`.)
        c.dpad += Vec2::new(button(GamepadButton::DPadRight) - button(GamepadButton::DPadLeft), button(GamepadButton::DPadUp) - button(GamepadButton::DPadDown));
        c.right += dead_zone(pad.right_stick());
        c.left(dead_zone(pad.left_stick()));
        c.i.jump |= pad.pressed(GamepadButton::South);
        c.i.plant |= pad.pressed(GamepadButton::East);
        c.i.boost |= pad.pressed(GamepadButton::West);
        c.ollie |= pad.pressed(GamepadButton::RightThumb);
    }

    // Each player's port as the front end gave it (the slot's `+0x0C`).
    let slots = setup.as_ref().and_then(|s| s.frontend.as_ref()).map_or([0, 1], |f| f.pads.map(|p| usize::from(p & 1)));
    let [port0, port1] = ports;
    let (you, other) = match (slots[0], two && slots[1] != slots[0]) {
        (0, true) => (port0, port1),
        (1, true) => (port1, port0),
        (0, false) => (port0, Controls::default()),
        _ => (port1, Controls::default()),
    };
    (input.0, input.1) = you.finish();
    input.2 = other.finish();
}

/// Your rider back on the line where you've got to: the reset button
/// (`ResetPath`, state 9: placed half way through, the camera reset then),
/// in your next pad word.
fn respawn(ride: &mut Ride) {
    ride.reset_asked = true;
}

/// The riders' events in a step for the missions (`docs/code/scripts.md`,
/// *The events*), as the step posted them, in its order
/// ([`ssx3_race::race::RaceEvents::scripts`]); then what the missions'
/// natives read of the scripts' rider
/// ([`ssx3_script::world::mission::MissionRider`]).
fn mission_events(sc: &mut ssx3_race::scripted::Scripts, race: &ssx3_race::race::Race, world: &CollisionWorld, ev: &ssx3_race::race::RaceEvents) {
    use ssx3_script::world::mission::MissionRider;
    for &(_, e) in &ev.scripts {
        sc.post(e);
    }
    let rider = sc.missions.as_ref().map_or(0, |ms| ms.rider);
    let Some(you) = race.racers.get(rider) else { return };
    let touched = ev.touches.iter().filter(|(k, _, _)| *k == rider).map(|(_, s, _)| s.instance.1 << 8 | u32::from(s.instance.0)).collect();
    // The rail mode's object's `+0x24` (native 63): the spline's id,
    // index << 8 | location.
    let rail = you.board.rail.and_then(|g| world.rails.rails.get(g.rail)?.spline).map_or(-1, |(l, id)| (id << 8 | u32::from(l)) as i32);
    sc.set_mission_rider(&MissionRider { predicates: rider_predicates(you), speed: ssx3_race::scripted::native_speed(you.board.vel), touched, rail });
}

/// `rider_predicate` (`0x122EE8`, the table at `0x457A30`): its 19 kinds
/// for a racer. 0 the physics mode 2 (the tumble); 1 state 9 (the reset);
/// 2 in the air (mode 1, or the tumble off the ground: the machine's
/// `+0x30` 1); 3 on the ground (mode 0); 4 on a rail (mode 4); 5–7 the air
/// state's grab held, tweaked or an Uber posed (`0x135EB0`, `0x135EF0`,
/// `0x135F30`); 8 the run's score (`trick+0x198`); 9 and 10 a nose or tail
/// press (`Rider+0x330`); 11 any boost (`+0x2FC` not 0: its `bc1f` takes
/// the 1 in the delay slot); 12–14 none; 15 and 16 the run statistics'
/// `+0x3C` and `+0x40` (`trick+0x138`, `+0x13C`: nothing writes them after
/// the run's clear, so 0); 17 the bonus paid (`trick+0x19C`); 18 a punch
/// landing (layer 1's category 0xD between its markers 0 and 1).
fn rider_predicates(r: &ssx3_race::race::Racer) -> [i32; 19] {
    use ssx3_race::camera::Mode;
    use ssx3_rider::trick::GrabKind;
    let b = &r.board;
    let mode = b.physics_mode();
    let grab = if b.grounded { None } else { r.tricks.grab_part() };
    let mut p = [0; 19];
    p[0] = i32::from(mode == Mode::Tumble);
    p[1] = i32::from(b.reset.is_some());
    p[2] = i32::from(mode == Mode::Air || mode == Mode::Tumble && b.tumble_mode.air);
    p[3] = i32::from(mode == Mode::Ground);
    p[4] = i32::from(mode == Mode::Rail);
    p[5] = i32::from(grab == Some(GrabKind::Start));
    p[6] = i32::from(grab == Some(GrabKind::Tweak));
    p[7] = i32::from(grab == Some(GrabKind::Uber));
    p[8] = r.tricks.score;
    p[9] = i32::from(b.press == 1);
    p[10] = i32::from(b.press == 2);
    p[11] = i32::from(b.boosts.boost != 0.0);
    p[17] = r.tricks.run_stats().bonus_points as i32;
    p[18] = i32::from(b.fight.is_some_and(|f| f.on_layer() && f.hitting()));
    p
}

/// A tool's (`SSX3_PILOT_TO=<location>:<instance hex>,…`): instances the
/// autopilot steers to in turn, to ride a mission's gates. Never in a
/// player's game.
fn pilot_targets() -> Vec<u32> {
    std::env::var("SSX3_PILOT_TO")
        .ok()
        .map(|v| {
            v.split(',')
                .filter_map(|t| {
                    let (l, id) = t.split_once(':')?;
                    Some(u32::from_str_radix(id.trim_start_matches("0x"), 16).ok()? << 8 | l.parse::<u32>().ok()?)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The autopilot's stick turned toward the first of its targets (the
/// AI's `0x100348` rule: 6.29 per radian, at most 0.98), dropped once the
/// rider touched it.
fn pilot_toward(input: &mut Input, targets: &mut Vec<u32>, touched: &[u32], b: &ssx3_rider::board::Board, scripts: &ssx3_race::scripted::Scripts) {
    while let Some(&t) = targets.first() {
        let Some(p) = scripts.instance_point(t) else {
            targets.remove(0);
            continue;
        };
        let d = p - b.pos;
        if touched.contains(&t) {
            info!("autopilot: at target {:X} of location {}", t >> 8, t & 0xFF);
            targets.remove(0);
            continue;
        }
        if b.ticks % 120 == 0 {
            info!("autopilot: to {:X} at {p:?} from {:?}, speed {:.0}", t >> 8, b.pos, b.vel.length());
        }
        let up = if b.grounded { b.normal } else { Vec3::Z };
        let d = d - up * d.dot(up);
        let right = b.heading.cross(up);
        let angle = d.dot(right).atan2(d.dot(b.heading));
        let k = angle.abs() * 6.289_702_4;
        if b.rail.is_none() {
            input.steer = if k < 0.02 { 0.0 } else { k.min(0.98) * angle.signum() };
        }
        break;
    }
}

/// Native 59 (`0x302FE8`): the rider's velocity's length (the interface's
/// `+0x14` vector, its w 0) × the game manager's `+0x14` (`[gp−0x848]`,
/// set by `game_run` from gp−0x2F00: 1/60), so cm a tick.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step(
    ride: Option<ResMut<Ride>>,
    input: Res<PadInput>,
    choices: Res<CameraChoices>,
    scripts: Option<ResMut<crate::world::WorldScripts>>,
    trace: Option<Res<crate::trace_view::TraceView>>,
    hud: Option<Res<crate::ui::hud::GameHud>>,
    mut clock: ResMut<crate::rand_clock::RandClock>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut boost_was: Local<crate::mode::Fresh<bool>>,
    mut replay: Option<ResMut<crate::game_replay::GameReplay>>,
    mut pilot_to: Local<Option<Vec<u32>>>,
    net: Option<Res<crate::mods::online_race::NetTick>>,
    mut checkpoints: Option<ResMut<crate::mods::checkpoint::Checkpoints>>,
    mut bumps: Option<ResMut<crate::mods::online_bump::Bumps>>,
) {
    let boost_was = boost_was.get(&race_epoch);
    // A trace view steps its replay instead (`crate::trace_view`).
    if trace.is_some() {
        return;
    }
    let Some(mut ride) = ride else { return };
    let ride = &mut *ride;
    // The race's events to the course's scripts: the start lights as the
    // countdown begins (`0x2349A8`), the gates opening at the go (`0x234B40`).
    let mut scripts = scripts;
    // The scripts draw from the race's random numbers (`native_random`).
    let location = ride.location;
    let fire = |scripts: &mut Option<ResMut<crate::world::WorldScripts>>, rand: &mut ssx3_rider::rand::Rand, name: &str| {
        if let Some(s) = scripts.as_mut() {
            s.scripts.with_rand(rand, |sc| sc.fire_in(location, name));
        }
    };
    ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
    ride.prev_inputs = ride.race.racers.iter().map(|r| r.anim.inputs).collect();
    let input2 = input.2;
    ride.sticks = [input.1.adjust[0], input.1.adjust[1], input.1.press[0]];
    // Split screen follows the race's state (`gameviews_split_update`,
    // after the state step: the hud's tick last moved it).
    if let (Some(s), Some(h)) = (ride.second.as_deref_mut(), hud.as_ref()) {
        s.split_update(h.state());
    }
    // Before the countdown the race's flow holds the riders (set-up, the
    // screen before the race), and the pause menu up the game-state word
    // does (`crate::ui::hud`).
    if hud.as_ref().is_some_and(|h| !racers_run(h, ride) || h.riders_held()) {
        ride.last = RaceEvents::default();
        hold_cameras(ride);
        // The held riders posed (`0x120ED8`) before the countdown: in the
        // gate's pose from the intro's handover, not the bare placed frame
        // (the body a metre and more in front of the gate). Those a
        // cinematic acts are its.
        if ride.race.counting {
            let acting: Vec<bool> = ride.cine.acting.iter().map(Option::is_some).collect();
            ride.race.pose_held(|k| acting.get(k).copied().unwrap_or(false));
            ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
        }
        // The world's step goes on while the flow holds the riders, unless
        // the game-state word holds it (`gamemodule_tick` step 5: group 1
        // and the scripts run without its flags 1 and 2): under a
        // cinematic the world's objects move, such as the AnimObjects a
        // cue list's handlers start (Happiness's plane, `0x280610`).
        if hud.as_ref().is_some_and(|h| h.world_ticks())
            && let Some(s) = scripts.as_mut()
        {
            let riders: Vec<_> = ride.race.racers.iter().map(|r| r.board.pos).collect();
            let you: Vec<_> = riders.iter().take(net.as_ref().map_or(if ride.second.is_some() { 2 } else { 1 }, |n| n.players)).copied().collect();
            let world = &mut ride.world;
            s.scripts.with_rand(&mut ride.race.rand, |sc| sc.step_riders(&you, &riders, Some(world)));
        }
        // The race's camera is there from its set-up (`cam_race_start`).
        if ride.camera.is_none() {
            step_camera(ride, true, true, choices.0.0[0], &mut clock.0);
        }
        if ride.second.as_ref().is_some_and(|s| s.camera.is_none()) {
            step_second_camera(ride, true, true, choices.0.0[1], &mut clock.0);
        }
        return;
    }
    // The replay holding the world (`0x26FFA8`: paused, a seek just done,
    // its end): nothing of the race runs.
    if replay.as_ref().is_some_and(|r| r.replay.frozen()) {
        ride.last = RaceEvents::default();
        hold_cameras(ride);
        // `replay_manual_cam_views` (`0x26F7A0`, the replay menu's update):
        // paused, the views updated on `ReplayCycleCamera` or, on the
        // Manual camera, any of `CameraTurn`, `CameraPitch`, `CameraMove`
        // and `CameraStrafe` (the left stick or the D-pad, the right
        // stick).
        if replay.as_ref().is_some_and(|r| r.manual_views(&input.0, &input.1)) {
            step_camera(ride, false, false, choices.0.0[0], &mut clock.0);
        }
        return;
    }
    // The countdown begins (state 3's enter): the game's random numbers go
    // on from where the scripts' start left them, and the start lights.
    if !ride.begun {
        ride.begun = true;
        if let Some(s) = scripts.as_ref() {
            ride.race.rand = s.scripts.rand;
        }
        fire(&mut scripts, &mut ride.race.rand, "StartlightBegin");
    }
    // A play-back's words come from its channels: no pad, no autopilot.
    let playing = replay.as_ref().is_some_and(|r| r.replay.playing());
    // A race of the `online` mod: every player's pad from the session
    // (`crate::mods::online_race`), the autopilot's too.
    let playing = playing || net.is_some();
    if !playing && ride.auto && ride.pilot.is_none() && ride.race.clock >= 0.0 {
        ride.pilot = Some(Brain::new(&ride.race.course.ai, &ride.race.racers[0].board, 0));
    }
    let (pad0, tricks0) = (input.0, input.1);
    // The `online` mod's free ride together paused (`ssx3_online::pause`):
    // the riders tick on, ours braking (never with the mod off).
    let paused = hud.as_ref().is_some_and(|h| h.rides_paused());
    // The `checkpoint` mod's set or return (nothing with it off).
    crate::mods::checkpoint::before_step(checkpoints.as_deref_mut(), ride, hud.as_ref().map(|h| h.flow.overlays.info.kind), net.is_some(), playing, paused);
    // The controls the players' controllers pack (`player_make_input`): a
    // play-back's words come from its channels instead. A reset asked
    // while paused waits, as it does under the game's pause.
    let reset = !paused && std::mem::take(&mut ride.reset_asked);
    let first = match ride.pilot.as_mut() {
        _ if playing => None,
        _ if paused => {
            let (i, t) = ssx3_online::pause::paused_controls();
            Some((i, t, false))
        }
        Some(p) => {
            let mut w = ssx3_race::race::pilot_input(p, &mut ride.pilot_rand, &ride.race, 0);
            w.2 |= reset;
            if let Some(s) = scripts.as_deref() {
                let touched: Vec<u32> = ride.last.touches.iter().filter(|(k, _, _)| *k == 0).map(|(_, x, _)| x.instance.1 << 8 | u32::from(x.instance.0)).collect();
                pilot_toward(&mut w.0, pilot_to.get_or_insert_with(pilot_targets), &touched, &ride.race.racers[0].board, &s.scripts);
            }
            Some(w)
        }
        // `WipeoutRecover` is Square pressed: the boost button's edge.
        None => Some((Input { recover: pad0.boost && !*boost_was, ..pad0 }, tricks0, reset)),
    };
    *boost_was = pad0.boost;
    // Player 2's, the same way (`--auto` drives both).
    let second = match ride.second.as_deref_mut() {
        Some(s) => {
            if !playing && ride.auto && s.pilot.is_none() && ride.race.clock >= 0.0 {
                s.pilot = Some(Brain::new(&ride.race.course.ai, &ride.race.racers[1].board, 1));
            }
            let controls = match s.pilot.as_mut() {
                _ if playing => None,
                Some(p) => Some(ssx3_race::race::pilot_input(p, &mut s.pilot_rand, &ride.race, 1)),
                None => Some((Input { recover: input2.0.boost && !s.boost_was, ..input2.0 }, input2.1, false)),
            };
            s.boost_was = input2.0.boost;
            controls
        }
        None => None,
    };
    ride.race.scripted = scripts.is_some();
    // Each player's controller as the riders' tick runs it: the words of
    // its rider's state, then the replay's channel (`replay_pad`,
    // `0x26CEA0`): recorded while recording, the recorded words in their
    // place while playing back.
    let mut channels = replay.as_deref_mut();
    let you = ride.you;
    let on_rail = ride.race.racers[you].board.rail.is_some();
    let mut yours = (0, [0, 0]);
    // The `online` mod's bumping: the other machines' riders our rider's
    // contact meets this tick (nothing without it).
    crate::mods::online_bump::before_step(bumps.as_deref_mut(), ride, race_epoch.0);
    let ev = ride.race.step_words(&ride.world, &mut |k, state| {
        let controls = match net.as_deref() {
            Some(n) => n.pads.get(k).filter(|p| p.present()).map(ssx3_online::netpad::NetPad::controls),
            None if k == 0 => first,
            None => second,
        };
        let words = controls.map_or([0, 0], |(i, t, reset)| ssx3_rider::pad_word::pack(state, &i, &t, reset));
        let words = channels.as_mut().and_then(|r| r.replay.pad(k, &words)).unwrap_or(words);
        if k == you {
            yours = (state, words);
        }
        words
    });
    // Your controls as your rider's state read them.
    let input = ssx3_rider::pad_word::unpack(yours.0, yours.1, on_rail).0;
    // Your rider's reset starts the screen's transition (state 9's entry,
    // for a human player); its clock runs a tick at a time.
    let resetting = ride.race.racers[you].board.reset.map(|r| r.progress);
    // The view has one transition (`transition_start` replaces what it
    // held): a cinematic's started since the reset's ends that, and the
    // reset's ends a cinematic's.
    if let (Some(f), Some(t)) = (&ride.cine.nis.fade, ride.transition)
        && f.t < t
    {
        ride.transition = None;
    }
    if resetting.is_some() && !ride.was_resetting {
        ride.cine.nis.fade = None;
    }
    transition_step(&mut ride.transition, ride.was_resetting, resetting);
    ride.was_resetting = resetting.is_some();
    ride.cine.nis.view_other = ride.transition.is_some();
    // Player 2's reset starts view 1's transition (`state_reset_enter`
    // `0x12F230` takes the transition of the rider's view, `Rider+0x870`).
    let resetting2 = ride.race.racers.get(1).and_then(|r| r.board.reset.map(|r| r.progress));
    if let Some(s) = ride.second.as_deref_mut() {
        transition_step(&mut s.transition, s.was_resetting, resetting2);
        s.was_resetting = resetting2.is_some();
    }
    // The `checkpoint` mod's return, at the reset's placing and its end
    // (nothing with it off).
    crate::mods::checkpoint::after_step(checkpoints.as_deref_mut(), ride, &ev);
    crate::mods::online_bump::after_step(bumps.as_deref_mut(), ride, &ev);
    // A player's rider past the line asks for the finish camera on its
    // view (`rider_finish`, `0x125108` → `cam_ctrl_post_race`).
    let riders = ride.race.racers.len();
    if ev.finished.contains(&you) && matches!(ride.race.racers[you].control, ssx3_race::race::Control::Player) {
        let target = camera_target(ride, you);
        if let Some(c) = ride.camera.as_mut() {
            c.post_race(&target, riders);
        }
    }
    if ride.second.is_some() && ev.finished.contains(&1) && matches!(ride.race.racers[1].control, ssx3_race::race::Control::Player) {
        let target = camera_target(ride, 1);
        if let Some(c) = ride.second.as_deref_mut().and_then(|s| s.camera.as_mut()) {
            c.post_race(&target, riders);
        }
    }
    if ev.started {
        fire(&mut scripts, &mut ride.race.rand, "StartgateOpen");
    }
    // The scripts' tick, activation around the players' riders, with what
    // they hide taken out of the collision (`docs/code/scripts.md`,
    // *Contact*); then what the riders touched raises its event 2, at the
    // start of the next riders' step (`rider_step_touch_and_tick`), after
    // group 1's tick.
    if let Some(s) = scripts.as_mut() {
        let players: Vec<bool> = ev.touches.iter().map(|(k, _, _)| matches!(ride.race.racers[*k].control, ssx3_race::race::Control::Player) || (*k == 0 && ride.auto)).collect();
        s.scripts.apply_boosts(&ride.world, ride.race.racers.iter_mut().map(|r| &mut r.board));
        s.scripts.push_objects(&ride.world, ride.race.racers.iter_mut().map(|r| &mut r.board));
        let riders: Vec<_> = ride.race.racers.iter().map(|r| r.board.pos).collect();
        let you: Vec<_> = riders.iter().take(net.as_ref().map_or(if ride.second.is_some() { 2 } else { 1 }, |n| n.players)).copied().collect();
        // The missions' events from the scripts' rider (rider 0) as its
        // step posted them, and what their natives read of it.
        if s.scripts.missions.is_some() {
            mission_events(&mut s.scripts, &ride.race, &ride.world, &ev);
        }
        let world = &mut ride.world;
        // A person's rider marked out turns its touches away while the
        // GameModule isn't in state 4 (`script_event_touch`).
        let state = hud.as_ref().map_or(4, |h| h.state());
        s.scripts.set_touch_held(&ride.race.racers.iter().map(|r| r.dnf && state != 4).collect::<Vec<_>>());
        s.scripts.with_rand(&mut ride.race.rand, |sc| {
            sc.step_riders(&you, &riders, Some(world));
            for ((k, src, touch), player) in ev.touches.iter().zip(&players) {
                sc.touch_with(*src, *k, *player, *touch);
            }
        });
        s.scripts.apply_effects(&mut ride.race);
    }
    let placed = ev.reset.contains(&you) || ev.placed.contains(&you);
    if placed
        && let Some(p) = ride.pilot.as_mut()
    {
        *p = Brain::new(&ride.race.course.ai, &ride.race.racers[0].board, 0);
    }
    let placed2 = ev.reset.contains(&1) || ev.placed.contains(&1);
    if placed2
        && let Some(s) = ride.second.as_deref_mut()
        && let Some(p) = s.pilot.as_mut()
    {
        *p = Brain::new(&ride.race.course.ai, &ride.race.racers[1].board, 1);
    }
    // Any rider's reset or placing resets its machine (`machine_reset`,
    // `0x111890`), which restarts every WorldPainter query.
    let restart = !ev.reset.is_empty() || !ev.placed.is_empty();
    ride.wp_restarts += u32::from(restart);
    // The scripts' camera shakes for each player's view (native 91, row 0).
    let shakes: Vec<(usize, f32)> = scripts.as_mut().map(|s| s.scripts.take_cam_shakes()).unwrap_or_default();
    ride.shakes = shakes.iter().filter(|&&(k, _)| k == 0).map(|&(_, d)| d).collect();
    step_camera(ride, placed, restart, choices.0.0[0], &mut clock.0);
    if let Some(s) = ride.second.as_deref_mut() {
        s.shakes = shakes.iter().filter(|&&(k, _)| k == 1).map(|&(_, d)| d).collect();
    }
    step_second_camera(ride, placed2, restart, choices.0.0[1], &mut clock.0);
    if ride.race.clock >= 0.0
        && let Some(f) = ride.log.as_mut()
    {
        let r = &ride.race.racers[you];
        let sample = Sample { time: ride.race.clock, s: r.progress, board: &r.board, input, events: Default::default(), world: &ride.world };
        let _ = writeln!(f, "{}", sample.csv());
    }
    for &k in ev.reset.iter().chain(&ev.placed) {
        machine_reset(ride, k);
    }
    ride.last = ev;
    ride.last_input = input;
}

// The race reset and set up again on its grid (`0x230170` from the
/// restart, `0x230298`, and the retry, state 13; then state 1's placing):
/// the world's scripts reset and started anew, drawing on from the race's
/// random numbers, with what they hid or moved put back in the collision;
/// the race made again ([`Race::restarted`]); the cameras' start
/// (`cam_race_start`: the course's triggers cleared, your chosen camera
/// made at once); the screen's fade, the autopilot and the countdown's
/// start undone.
pub(crate) fn restart(ride: &mut Ride, scripts: Option<&mut crate::world::WorldScripts>) {
    // The riders placed again: their machines reset.
    ride.wp_restarts += 1;
    machine_reset_all(ride);
    let mut rand = ride.race.rand;
    if let Some(s) = scripts {
        s.scripts.restart(&mut rand, &mut ride.world);
    }
    // Free ride and the challenges have no countdown (state 3 goes on at
    // once).
    let mut race = ride.race.restarted(&ride.world, ride.countdown());
    race.rand = rand;
    if let Some(t) = &mut ride.trick {
        t.setup_again(&mut race);
    }
    if let Some(c) = &mut ride.challenge {
        c.setup_again(&mut race);
    }
    // World Circuit's heats: the handler set up again (the next heat, or
    // this one again), and each AI slot's character written (state 1's
    // enter, or the retry's), the riders placed again by their sizes.
    if let Some(h) = &mut ride.heats {
        h.event.setup(&h.seat, &mut h.rng);
        h.taken = false;
        let riders = h.riders();
        let mut changed = false;
        for (k, name) in riders.iter().enumerate().skip(1) {
            if ride.names.get(k) != Some(name) {
                seat_rider(&mut race.racers[k].board, name);
                ride.reseat.push(k);
                changed = true;
            }
        }
        if changed {
            let code = ssx3_rider::rivals::course_code(&ride.world, ride.location);
            race.set_ai_stats(code.as_deref().map_or(0, ssx3_rider::stats::event_peak));
            race.restart_riders(&ride.world);
            ride.names = riders;
        }
    }
    ride.race = race;
    ride.prev = ride.race.racers.iter().map(|r| r.board.clone()).collect();
    ride.prev_inputs = ride.race.racers.iter().map(|r| r.anim.inputs).collect();
    ride.last = RaceEvents::default();
    ride.last_input = Input::default();
    ride.shakes.clear();
    ride.camera = None;
    ride.triggers.clone_from(&ride.triggers_start);
    clear_transitions(ride);
    ride.was_resetting = false;
    ride.pilot = None;
    ride.begun = false;
    // Player 2's camera likewise (`cam_race_start` clears every camera's
    // triggers); the views keep what the state last set.
    let start = ride.triggers_start.clone();
    if let Some(s) = ride.second.as_deref_mut() {
        s.shakes.clear();
        s.camera = None;
        s.triggers = start;
        s.pilot = None;
        s.boost_was = false;
    }
}

/// World Circuit's retry making its AI riders anew (state 13's phase 0,
/// [`ssx3_race::race::Race::renew_ai`]): new riders and controllers, their
/// stats by the event's peak (`ai_set_be_level`) and their skills by the
/// profile's difficulty as it is now (`ai_init`: the race's in a race, which
/// the heats' results drift, else the freestyle one), and every AI rider's
/// model made again.
pub(crate) fn ai_anew(ride: &mut Ride, args: &Args, career: &crate::save::Career) {
    // The hidden riders deleted with the old ones (`0x12B030`).
    ride.ai_hidden = None;
    // `0x12B000` only with two AI riders or more (`0x535604`).
    if ride.race.cast().ai >= 2 {
        ride.race.delete_actors();
        set_cast(ride);
    }
    ride.race.renew_ai(&ride.world);
    let ai: Vec<&String> = ride.names.iter().zip(&ride.race.racers).filter(|(_, r)| matches!(r.control, ssx3_race::race::Control::Ai(_))).map(|(n, _)| n).collect();
    ride.setup_each = setup_ticks_each(args, ai);
    ride.race.setup_ticks = ride.setup_each.iter().sum();
    let code = ssx3_rider::rivals::course_code(&ride.world, ride.location);
    ride.race.set_ai_stats(code.as_deref().map_or(0, ssx3_rider::stats::event_peak));
    let character = ride.race.racers[0].board.character;
    let race_kind = ride.trick.is_none() && ride.challenge.is_none();
    let difficulty = if race_kind { career.race_difficulty(character) } else { career.difficulty(character) };
    ride.race.set_ai_skill(difficulty.map_or(ssx3_race::ai::DIFFICULTY, |d| d.max(0) as u32), code.as_deref().and_then(ssx3_rider::stats::event_index), ride.race.start.kind);
    for (k, r) in ride.race.racers.iter().enumerate() {
        if matches!(r.control, ssx3_race::race::Control::Ai(_)) {
            if let Some(p) = ride.prev.get_mut(k) {
                p.clone_from(&r.board);
            }
            if !ride.reseat.contains(&k) {
                ride.reseat.push(k);
            }
        }
    }
}

/// The camera, a tick with the race (its algorithms reset when your rider
/// is placed anew, `rider_place`): the course's triggers at your rider's
/// position first (`0x16D390`, from the rider's post-step), then the
/// controller and the camera object, which asks the WorldPainter of the
/// location of the last patch your rider stood on (gp+0x788,
/// [`ssx3_race::camera::PainterLocation`]) for its far plane (afresh after
/// `restart`, or while the screen's transition is nearly opaque). The
/// race's camera is made on your `chosen` camera (`cam_ctrl_init`), and
/// takes a new choice at once (`cam_ctrl_choose`).
/// A tick that holds the world (the pause menu, the race's flow before the
/// countdown, a frozen replay) steps no camera: the drawn camera is the one
/// as it stands, not blended from the tick before (`chase_camera` and
/// `crate::views` blend from `cam_prev` by the overstep, which would keep
/// replaying the last step's motion every frame). The riders' own `prev`
/// is taken at every tick's start for the same reason. A step later in
/// the tick (the cinematic's script camera, the replay's manual views)
/// blends from here as any step does.
fn hold_cameras(ride: &mut Ride) {
    if let Some(c) = &ride.camera {
        ride.cam_prev = (c.view, c.look);
    }
    if let Some(s) = ride.second.as_deref_mut()
        && let Some(c) = &s.camera
    {
        s.cam_prev = (c.view, c.look);
    }
}

pub(crate) fn step_camera(ride: &mut Ride, placed: bool, restart: bool, chosen: u32, clock: &mut ssx3_rider::rand::Rand) {
    let target = camera_target(ride, ride.you);
    let r = &mut *ride;
    let painter = r.painters.get(&r.race.painter.location);
    let restart = restart || transitions_restart(r);
    let far = r.second.as_ref().map(|s| s.far[0]);
    let view = ViewCamera { camera: &mut r.camera, prev: &mut r.cam_prev, triggers: &mut r.triggers, shakes: &mut r.shakes };
    view.step(&target, &r.race.racers[r.you].board, far, placed, restart, chosen, &r.world, painter, clock);
}

/// The players' camera objects as the race's load leaves them
/// (`cam_list_players_new` `0x22E3A8`, each *not streamed in*, `+0xB4` = 0,
/// `cam_object_new` `0x15DCE0`), made on the first tick before the
/// GameModule's tick asks whether their views are in: the draw comes only
/// after a tick (the game manager's draw policy, `docs/code/main.md`), so the race's
/// first tick is held, its views' update and prefetch putting the cameras
/// where the race starts (`gamemodule_tick` `0x2306A8`). Making one draws
/// nothing from the random numbers.
pub(crate) fn make_cameras(ride: &mut Ride, choices: &CameraChoices) {
    let mut clock = ssx3_rider::rand::Rand::default();
    if ride.camera.is_none() {
        step_camera(ride, true, true, choices.0.0[0], &mut clock);
    }
    if ride.second.as_ref().is_some_and(|s| s.camera.is_none()) {
        step_second_camera(ride, true, true, choices.0.0[1], &mut clock);
    }
}

/// Player 2's camera (`--players 2`), a tick with the race as
/// [`step_camera`] steps yours: its own triggers, shakes and far plane
/// (`crate::views::Second`), on player 2's `chosen` camera.
pub(crate) fn step_second_camera(ride: &mut Ride, placed: bool, restart: bool, chosen: u32, clock: &mut ssx3_rider::rand::Rand) {
    if ride.second.is_none() || ride.race.racers.len() < 2 {
        return;
    }
    let target = camera_target(ride, 1);
    let r = &mut *ride;
    let painter = r.painters.get(&r.race.painter.location);
    let restart = restart || transitions_restart(r);
    let Some(s) = r.second.as_deref_mut() else { return };
    let far = Some(s.far[1]);
    let view = ViewCamera { camera: &mut s.camera, prev: &mut s.cam_prev, triggers: &mut s.triggers, shakes: &mut s.shakes };
    view.step(&target, &r.race.racers[1].board, far, placed, restart, chosen, &r.world, painter, clock);
}

/// A player's camera object as the ride keeps it: the camera, its view and
/// look-at one step ago, the course's triggers live for it and the
/// scripts' shakes for it this tick.
struct ViewCamera<'a> {
    camera: &'a mut Option<camera::Camera>,
    prev: &'a mut (Vec3, Vec3),
    triggers: &'a mut Option<camera::Triggers>,
    shakes: &'a mut Vec<f32>,
}

impl ViewCamera<'_> {
    /// The camera's tick on its player's rider `you` (`target` what it
    /// reads of it), with the far plane its object was set up with (`far`,
    /// in split screen: `crate::views::Second::far`).
    #[allow(clippy::too_many_arguments)]
    fn step(self, target: &camera::Target, you: &Board, far: Option<f32>, placed: bool, restart: bool, chosen: u32, world: &CollisionWorld, painter: Option<&ssx3_formats::world::painter::Painter>, clock: &mut ssx3_rider::rand::Rand) {
        let params = camera::chase(chosen);
        match self.camera.as_mut() {
            // The script controller holds the camera (`crate::ui::hud`'s tick
            // steps it with the cinematic).
            Some(c) if c.scripted() => {}
            Some(c) => {
                if let Some(f) = far {
                    c.planes.far = f;
                }
                if placed {
                    c.reset(target);
                }
                if c.chosen != params {
                    c.choose(params, target);
                }
                for r in self.triggers.as_mut().map(|t| t.step(target.root)).unwrap_or_default() {
                    c.request(&r, target);
                }
                if restart {
                    c.restart_painter();
                }
                // A tumble along the ground shakes your camera, by the speed
                // (`crash_phase_ground`: row 4, all of it from 100 km/h); and
                // the scripts' shakes (native 91: row 0 at the distance).
                if you.crash.is_some_and(|c| c.phase == ssx3_rider::crash::Phase::Ground) {
                    c.ask_shake((you.vel.length() * 0.036 / 100.0).clamp(0.0, 1.0), 0.0, 4);
                }
                for d in std::mem::take(self.shakes) {
                    c.ask_shake(1.0, d, 0);
                }
                *self.prev = (c.view, c.look);
                c.step(target, world, painter, clock);
            }
            None => {
                let mut c = camera::Camera::new(params, target);
                if let Some(f) = far {
                    c.planes.far = f;
                }
                *self.prev = (c.view, c.look);
                *self.camera = Some(c);
            }
        }
    }
}

// The drawn camera, unless the inspection camera drives it, and whether it
/// chases.
type ToggledCameras<'w, 's> = Query<'w, 's, (Entity, &'static Transform, Has<ChaseCam>), (crate::views::MainView, Without<crate::ui::inspect::InspectCam>)>;

#[allow(clippy::too_many_arguments)]
fn toggles(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    ride: Option<ResMut<Ride>>,
    mut choices: ResMut<CameraChoices>,
    cams: ToggledCameras,
    trace: Option<Res<crate::trace_view::TraceView>>,
    far: Res<crate::ui::flycam::ViewerFar>,
    inspect: Option<Res<crate::ui::inspect::Inspect>>,
    args: Res<Args>,
    settings: Res<crate::settings::Settings>,
) {
    let Some(mut ride) = ride else { return };
    // A trace view's race follows the trace: no reset or autopilot.
    let racing = trace.is_none();
    // Frozen (`crate::ui::inspect`), no respawn: it would move the race outside
    // a tick. The inspection camera keeps C from the camera it drives.
    let frozen = inspect.is_some_and(|i| i.frozen);
    if racing && !frozen && keys.just_pressed(KeyCode::KeyR) {
        respawn(&mut ride);
    }
    // T, the autopilot, is a tool's: only a run with `--auto` or a debug
    // drawing on (`--debug`, the overlay's Debug tab) takes it, never a
    // plain player's (`docs/deviations.md`, *Tools only*).
    let tools = args.auto || settings.debug_view().any();
    if racing && tools && keys.just_pressed(KeyCode::KeyT) {
        ride.auto = !ride.auto;
        ride.pilot = None;
    }
    if keys.just_pressed(KeyCode::KeyV) {
        let choice = &mut choices.0.0[0];
        let next = CAMERAS[(CAMERAS.iter().position(|c| c.1 == *choice).unwrap_or(0) + 1) % CAMERAS.len()];
        *choice = next.1;
        info!("{} camera", next.0);
    }
    if keys.just_pressed(KeyCode::KeyC) {
        for (e, t, chasing) in &cams {
            if chasing {
                let (cam, _) = FlyCam::looking_at(t.translation, t.translation + t.forward().as_vec3());
                commands.entity(e).remove::<ChaseCam>().insert((cam, crate::render::projection::viewer(far.0)));
            } else {
                commands.entity(e).remove::<FlyCam>().insert(ChaseCam);
            }
        }
    }
}

/// A board's model root as the tick posed it (`rider_pose`, `0x11EB98`:
/// `CrashStart::last_frame`, the frame [`ssx3_rider::pose::Skeleton::posed`]
/// made after the step): its place (cm, game space; the bump absorption's
/// lift left out, which the drawing makes in the model) and the model's
/// own facing, the drawn matrix (`+0x160`: the root's frame, the air's spin
/// and flip, `air_apply_rotation`, and the lean's, `rider_lean`) times the
/// turns the anims' roots hold ([`ssx3_rider::anim::Clips::held`]: the
/// frame's turns they took back, `anim_turn_roots`: the stance flag's half
/// turn, `rail_face`'s quarter, a crash's); and those turns. Before any
/// pose, the same made from the board's frame
/// ([`ssx3_rider::pose::leaned_root`] about its last root bone).
fn posed_root(x: &Board) -> (Vec3, Quat, Quat) {
    let held = x.anim.held;
    match x.crash_start.last_frame {
        Some(p) => (x.posed.at + p.at, (p.rot * held).normalize(), held),
        None => {
            let f = x.pose_frame();
            let (at, rot) = ssx3_rider::pose::leaned_root(f.rest, f.drawn, f.lean, f.stand, x.posed.bone.unwrap_or(Vec3::ZERO), x.posed.hips_pivot);
            (x.pos + f.shift + at, (Quat::from_mat3(&rot) * Quat::from_rotation_z(-f.root_turn) * held).normalize(), held)
        }
    }
}

/// Racer `k`'s model root as drawn between its last two ticks, in Bevy
/// space: its place and its rotation (columns the model's X side, Y nose
/// and Z up), the tick's own ([`posed_root`]) with the place lerped and the
/// model's own facing slerped, then the turns the last tick's roots hold
/// taken back out: a turn of the frame the game makes up for in the
/// model's root bones (`rail_face`, a stance switch, a crash's start)
/// keeps the model where it was, and one the roots don't take (the
/// controller's root set back as the rider leaves a rail in the air,
/// `rail_off_stance`) turns nothing.
pub(crate) fn pose(ride: &Ride, k: usize, alpha: f32) -> (Vec3, Quat) {
    let b = &ride.race.racers[k].board;
    let a = ride.prev.get(k).unwrap_or(b);
    let ((pa, qa, _), (pb, qb, held)) = (posed_root(a), posed_root(b));
    let qa = if qa.dot(qb) < 0.0 { -qa } else { qa };
    let q = qa.slerp(qb, alpha) * held.inverse();
    // Game space (Z up) to Bevy's (Y up).
    let to_bevy = Quat::from_mat3(&Mat3::from_cols(Vec3::X, Vec3::NEG_Z, Vec3::Y));
    (crate::world::to_bevy(pa.lerp(pb, alpha).to_array()), (to_bevy * q).normalize())
}

/// The model matrix of racer `k` while a cinematic drives it (Bevy
/// space): at its root in its frame (`crate::nis::Acting`), scaled by its
/// size; none when it isn't acting.
pub(crate) fn actor_base(ride: &Ride, k: usize) -> Option<Mat4> {
    let a = ride.cine.acting.get(k)?.as_ref()?;
    let (forward, side, up) = a.axes();
    let axes = Mat3::from_cols(dir_to_bevy(side), dir_to_bevy(forward), dir_to_bevy(up)) * (0.01 * ride.race.racers[k].board.size());
    let at = crate::world::to_bevy(a.pos.to_array());
    Some(Mat4::from_cols(axes.x_axis.extend(0.0), axes.y_axis.extend(0.0), axes.z_axis.extend(0.0), at.extend(1.0)))
}

fn place_visuals(
    blend: crate::display::Blend,
    ride: Option<Res<Ride>>,
    mut riders: Query<(Entity, &Rider, &RacerIndex, &mut BoardPose)>,
    mut transforms: Query<&mut Transform>,
    boards: Query<(Entity, &BoardVisual)>,
) {
    let Some(ride) = ride else { return };
    let alpha = blend.alpha();
    let mut board_at = vec![None; ride.race.racers.len()];
    for (root, rider, index, mut board) in &mut riders {
        // A racer a cinematic drives: its model at its root in its frame
        // (`crate::nis::Acting`), the clip's pose as it is.
        if let Some(base) = actor_base(&ride, index.0) {
            if let Ok(mut t) = transforms.get_mut(root) {
                *t = Transform::from_matrix(base);
            }
            board_at[index.0] = Some(base * board.board_matrix(&rider.board_bind));
            continue;
        }
        // As the game draws a rider: at its world matrix (`+0x160`–`+0x190`),
        // which `rider_pose` (`docs/code/rider.md`) wrote after the tick's
        // physics: the root's frame (`+0x120`), turned in the air by the
        // drawn spin and flip about the hips (`air_apply_rotation`), then by
        // the lean and pitch about the board's root bone (`rider_lean`), and
        // shifted sideways by the lean, moved with the post-step's pushes
        // ([`pose`], the tick's own frame). Model space is cm with Z up: +Y
        // the nose, +X the toe side of a regular stance; the stance flag's
        // half turn and a rail's quarter are in the model's root bones. The
        // board bones come from the clip, aligned to the board's normal
        // (`+0x390`, in every state: 0x11EE08) by the alignment weight
        // (`+0x2BC`) and raised by the chatter; the legs reach the board by
        // IK; the body is lifted by its bump absorption (`+0x2C8`) along the
        // model's up, the board left where it is.
        let (at, q) = pose(&ride, index.0, alpha);
        let racer = &ride.race.racers[index.0];
        let b = &racer.board;
        let size = b.size();
        let (_, own, held) = posed_root(b);
        let model = (own * held.inverse()).inverse();
        let raise = if b.smooth.align.value != 0.0 && 0.0 < b.ground_mode.raise { model * b.normal * (b.ground_mode.raise * b.smooth.align.value / size) } else { Vec3::ZERO };
        let absorb = racer.anim.body / size;
        rider.pose_on_board(&mut board, Quat::IDENTITY, Quat::IDENTITY, model * b.ground.board_normal, b.smooth.align.value, raise, absorb, b.posed.ik_weight, &mut transforms);
        let base = Mat4::from_scale_rotation_translation(Vec3::splat(0.01 * size), q, at) * Mat4::from_translation(Vec3::Z * absorb);
        if let Ok(mut t) = transforms.get_mut(root) {
            *t = Transform::from_matrix(base);
        }
        board_at[index.0] = Some(base * board.board_matrix(&rider.board_bind));
        // A lost board (`Rider+0x150`) is drawn at its own transform, the
        // mesh sitting on its bone as it does on the rider's.
        if let Some(l) = racer.board.lost_board {
            let bone = Mat4::from_rotation_translation(board.root.1, board.root.0);
            let on_bone = bone.inverse() * board.board_matrix(&rider.board_bind);
            // Game space (Z up) to Bevy's (Y up), the bone's own axes kept.
            let to_bevy = Mat3::from_cols(Vec3::X, Vec3::NEG_Z, Vec3::Y);
            let rot = Quat::from_mat3(&(to_bevy * Mat3::from_quat(l.rot))).normalize();
            let at = Mat4::from_scale_rotation_translation(Vec3::splat(0.01 * size), rot, crate::world::to_bevy(l.pos.to_array()));
            board_at[index.0] = Some(at * on_bone);
        }
    }
    for (board, index) in &boards {
        if let (Some(Some(m)), Ok(mut t)) = (board_at.get(index.0), transforms.get_mut(board)) {
            *t = Transform::from_matrix(*m);
        }
    }
}

/// The chase camera between its last two steps: the game's view and
/// look-at, its field of view (the game's is the horizontal half-angle on a
/// 4:3 picture: `camera::vertical_fov`) and its near and far planes; the
/// projection scaled by the renderer's screen window (the screen mode's
/// and the letterbox's, `render_set_projection`) as the display shows it
/// (`crate::render::screen`).
pub(crate) fn chase_camera(blend: crate::display::Blend, ride: Option<Res<Ride>>, screen: Res<crate::render::screen::Screen>, args: Res<crate::Args>, mut cams: Query<(&mut Transform, &mut Projection), With<ChaseCam>>) {
    let Some(ride) = ride else { return };
    let Some(c) = &ride.camera else { return };
    let a = crate::smooth::camera_alpha(blend.alpha(), ride.cam_prev, c.view, c.look);
    let (eye, look) = (ride.cam_prev.0.lerp(c.view, a), ride.cam_prev.1.lerp(c.look, a));
    // A script camera's roll turns the up about the view (`0x169898`: the
    // camera's frame turned about its forward X by the roll before the
    // pitch and yaw, its up toward its right for a positive roll).
    let up = if c.scripted() && c.roll != 0.0 {
        let forward = (look - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Z).normalize_or_zero();
        let level = right.cross(forward);
        let (s, k) = c.roll.sin_cos();
        crate::world::to_bevy((level * k + right * s).to_array())
    } else {
        Vec3::Y
    };
    let (eye, look) = (crate::world::to_bevy(eye.to_array()), crate::world::to_bevy(look.to_array()));
    let scale = screen.scales();
    // The `field-of-view` mod's seam: the angle drawn (the game's without it).
    let fov = crate::mods::camera::drawn_fov(&args, c.fov, c.scripted());
    for (mut t, mut projection) in &mut cams {
        *t = Transform::from_translation(eye).looking_at(look, up);
        crate::render::projection::set(&mut projection, crate::views::vertical_fov(fov, crate::views::count(&ride)), c.near / 100.0, c.far / 100.0);
        crate::render::projection::set_scale(&mut projection, scale);
    }
}

/// The results once the race is over (your finish): each place, with the
/// times the game projects for riders still racing marked.
fn results(race: &ssx3_race::race::Race) -> String {
    // As `race_results` took them (with no human player, the race's end).
    let Some(times) = race.taken.clone().or_else(|| race.results()) else { return String::new() };
    let mut s = String::from("
");
    for (place, (k, t, projected)) in times.iter().enumerate() {
        let name = if *k == 0 { "you" } else { race.racers.get(*k).and_then(|r| crate::ui::frontend::RIDERS.get(r.board.character)).copied().unwrap_or("?") };
        s += &format!("{} {name} {}{}   ", ordinal(place + 1), clock(*t), if *projected { "*" } else { "" });
    }
    s
}

fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, x) if x != 11 => "st",
        (2, x) if x != 12 => "nd",
        (3, x) if x != 13 => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn clock(t: f32) -> String {
    format!("{}:{:05.2}", (t / 60.0) as u32, t % 60.0)
}

/// The reset's transition (`state_reset_enter`, `0x12F230`, through
/// `transition_start`): in over 0.5 s, held 0, out over 0.5 s (s).
pub(crate) const TRANSITION: (f32, f32, f32) = (0.5, 0.0, 0.5);

/// A view's transition clock for a tick, with its rider's reset progress
/// (`None` not resetting) and whether it was resetting last tick. The
/// reset's entry starts it with the reset object's progress (`+0x04`) as
/// its progress pointer, so `transition_tick` takes the clock as progress
/// × (in + hold + out): full white as the rider is placed half way, clear
/// as the reset ends (and `state_reset` releases it there); a re-entry
/// starts it again. One a cinematic replaced (`None`) stays gone; one
/// without a reset (the mods') runs a tick at a time.
fn transition_step(transition: &mut Option<f32>, was_resetting: bool, progress: Option<f32>) {
    let total = TRANSITION.0 + TRANSITION.1 + TRANSITION.2;
    match progress {
        Some(p) if !was_resetting || transition.is_some() => *transition = Some(p * total),
        Some(_) => {}
        None if was_resetting => *transition = None,
        None => {
            if let Some(t) = transition.as_mut() {
                *t += 1.0 / 60.0;
                if *t >= total {
                    *transition = None;
                }
            }
        }
    }
}

/// Both views' transitions dropped (a new heat, a restart).
fn clear_transitions(ride: &mut Ride) {
    ride.transition = None;
    if let Some(s) = ride.second.as_deref_mut() {
        (s.transition, s.was_resetting) = (None, false);
    }
}

/// `transition_draw` (`0x2E4510`) restarts the WorldPainter's queries
/// (`wp_queries_restart`, every camera's) while its quad is at least 0.93
/// opaque; a view's transition is drawn only in its own view's draw, so
/// view 1's only while two views are drawn.
fn transitions_restart(ride: &Ride) -> bool {
    transition_alpha(ride.transition) >= 0.93 || ride.second.as_deref().is_some_and(|s| s.views == 2 && transition_alpha(s.transition) >= 0.93)
}

/// The screen transition's white quad (`transition_draw`, `0x2E4510`): its
/// alpha t / in coming in, 1 through the hold, then 1 âˆ’ (t âˆ’ in âˆ’ hold) /
/// out going out.
fn transition_alpha(transition: Option<f32>) -> f32 {
    let (fade_in, hold, fade_out) = TRANSITION;
    transition.map_or(0.0, |t| {
        if t < fade_in {
            t / fade_in
        } else if t < fade_in + hold {
            1.0
        } else {
            (1.0 - (t - fade_in - hold) / fade_out).max(0.0)
        }
    })
}

#[allow(clippy::type_complexity)]
fn fade(
    mut commands: Commands,
    ride: Option<Res<Ride>>,
    mut fades: Query<(Entity, &Fade, &mut BackgroundColor, &mut Node, &mut Visibility, Option<&Children>), Without<crate::fx::wipe::IrisNode>>,
    mut irises: Query<(&MaterialNode<crate::fx::wipe::IrisMaterial>, &mut Visibility), With<crate::fx::wipe::IrisNode>>,
    mut iris_materials: ResMut<Assets<crate::fx::wipe::IrisMaterial>>,
) {
    let Some(ride) = ride else { return };
    // A cinematic's transition in the view's transition object, else the
    // reset's (a plain wipe). The plain wipe (`0x2EB838`) is its colour
    // with the alpha × t; a slide (`wipe_slide_draw` `0x2EB968`) the
    // colour whole, offset by (dx, −dy) × (1 − t) of the screen; an iris
    // (`0x2EBD88`) the colour whole outside a circle closing on its centre
    // (`crate::fx::wipe`).
    let (white, t, wipe) = match ride.cine.nis.fade {
        Some(f) => (f.white, f.alpha(), f.wipe()),
        None => (true, transition_alpha(ride.transition), Some(ssx3_race::nis::Wipe::Plain)),
    };
    let v = if white { 1.0 } else { 0.0 };
    let (a, offset) = match wipe {
        Some(ssx3_race::nis::Wipe::Slide { dx, dy }) if t > 0.0 => (1.0, (f32::from(dx) * (1.0 - t), -f32::from(dy) * (1.0 - t))),
        Some(ssx3_race::nis::Wipe::Iris { .. }) | None => (0.0, (0.0, 0.0)),
        Some(_) => (t, (0.0, 0.0)),
    };
    let iris = match wipe {
        Some(ssx3_race::nis::Wipe::Iris { centre }) if t > 0.0 => Some((crate::fx::wipe::iris(centre, t), Vec4::new(v, v, v, 1.0))),
        _ => None,
    };
    crate::fx::wipe::show(iris, &mut irises, &mut iris_materials);
    // Two views drawn: each transition over its own half.
    let split = ride.second.as_deref().is_some_and(|s| s.views == 2);
    for (e, fade, mut c, mut node, mut shown, children) in &mut fades {
        let (width, colour, offset) = match fade.0 {
            0 => (if split { 50.0 } else { 100.0 }, Color::srgba(v, v, v, a), offset),
            // View 1's: player 2's reset, a plain white wipe.
            _ => {
                let want = if split { Visibility::Inherited } else { Visibility::Hidden };
                if *shown != want {
                    *shown = want;
                }
                (50.0, Color::srgba(1.0, 1.0, 1.0, transition_alpha(ride.second.as_deref().and_then(|s| s.transition))), (0.0, 0.0))
            }
        };
        // The iris's node, inside the first view's fade (made the first time).
        if fade.0 == 0 && children.is_none_or(|c| c.is_empty()) {
            let child = crate::fx::wipe::spawn(&mut commands, &mut iris_materials);
            commands.entity(e).add_child(child);
        }
        c.0 = colour;
        let base = if fade.0 == 0 { 0.0 } else { 50.0 };
        let (left, top, width) = (Val::Percent(base + offset.0 * width), Val::Percent(offset.1 * 100.0), Val::Percent(width));
        if node.left != left || node.top != top || node.width != width {
            node.left = left;
            node.top = top;
            node.width = width;
        }
    }
}

/// The viewer's own readouts and the autopilot's mark, a debug readout
/// (`crate::ui::debug`: the Debug tab's Ride readouts, H), off unless asked
/// (the game's HUD is `crate::ui::hud`).
fn hud(ride: Option<Res<Ride>>, settings: Res<crate::settings::Settings>, mut text: Query<&mut Text, With<Hud>>, trace: Option<Res<crate::trace_view::TraceView>>) {
    let Some(ride) = ride else { return };
    // A trace view writes its own (`crate::trace_view`).
    if trace.is_some() {
        return;
    }
    if !settings.debug_view().readouts {
        for mut t in &mut text {
            if !t.0.is_empty() {
                t.0 = String::new();
            }
        }
        return;
    }
    let race = &ride.race;
    let you = &race.racers[ride.you];
    let place = you.place + 1;
    for mut t in &mut text {
        t.0 = if race.clock < 0.0 {
            format!("{}", (-race.clock).ceil() as u32)
        } else {
            let last = match &you.tricks.last {
                Some(Landing::Clean(points, name)) if *points > 0 => format!("   {name} +{points}"),
                Some(Landing::Wipeout) => "   WIPEOUT".into(),
                Some(Landing::Combo(points, tricks)) => format!("   {tricks}-trick combo +{points}"),
                _ => String::new(),
            };
            format!(
                "{} / {}   {}   {:>3.0} km/h   {:.0} / {:.0} m   {} pts   boost {:.0}%{}{last}{}{}{}",
                ordinal(place),
                race.racers.len(),
                clock(you.finished.unwrap_or(race.clock)),
                you.board.speed() * 0.036,
                you.progress.min(race.course.finish) / 100.0,
                race.course.finish / 100.0,
                you.tricks.score,
                you.tricks.meter * 100.0,
                match (you.tricks.level, you.tricks.level_timer) {
                    (0, _) => String::new(),
                    (level, t) if t > 0.0 => format!("   level {level} ({t:.0} s)"),
                    (level, _) => format!("   level {level}"),
                },
                if you.board.rail.is_some() {
                    format!("   RAIL {:.1} m", you.tricks.rail.map_or(0.0, |p| p.dist / 100.0))
                } else if you.board.grounded {
                    String::new()
                } else {
                    format!("   air {:.1} s", you.board.air_time)
                },
                if you.finished.is_some() { "   FINISHED" } else { "" },
                if ride.auto { "   [autopilot]" } else { "" },
            ) + &results(race)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reset's fade follows its progress (`state_reset_enter`'s
    /// progress pointer): white at the placement half way (the 21st tick
    /// past 0.5), clear at its end, gone with it; again from clear on a
    /// re-entry; a cinematic's replacement stays.
    #[test]
    fn reset_transition_follows_the_progress() {
        let mut t = None;
        transition_step(&mut t, false, Some(0.0));
        assert_eq!(transition_alpha(t), 0.0);
        transition_step(&mut t, true, Some(0.5));
        assert_eq!(transition_alpha(t), 1.0);
        transition_step(&mut t, true, Some(0.0));
        assert_eq!(transition_alpha(t), 0.0);
        transition_step(&mut t, true, Some(1.0));
        assert_eq!(transition_alpha(t), 0.0);
        transition_step(&mut t, true, None);
        assert_eq!(t, None);
        t = None;
        transition_step(&mut t, true, Some(0.6));
        assert_eq!(t, None);
    }

    /// The keyboard and one gamepad are one controller (port 0) unless
    /// `--players 2` splits them; a second gamepad is port 1, a third none.
    #[test]
    fn the_devices_fill_two_ports() {
        let ports = |n: usize, two: bool| (0..=n).map(|d| device_port(d, n, two)).collect::<Vec<_>>();
        assert_eq!(ports(0, false), [Some(0)]);
        assert_eq!(ports(1, false), [Some(0), Some(0)]);
        assert_eq!(ports(1, true), [Some(0), Some(1)]);
        assert_eq!(ports(2, false), [Some(0), Some(0), Some(1)]);
        assert_eq!(ports(3, true), [Some(0), Some(0), Some(1), None]);
        assert_eq!((ports_present(1, false), ports_present(2, false), ports_present(0, true)), (1, 2, 2));
    }

    /// A seat with an override draws that character over its base, and
    /// rides as the base with the override's size.
    #[test]
    fn an_override_seat_wears_its_character() {
        let mut event = ssx3_race::event::RaceEvent::new(0);
        (event.riders, event.humans) = (2, 0);
        event.characters[..3].copy_from_slice(&[4, 3, 4]);
        event.overrides[2] = 14;
        let heats = Heats { event, seat: ssx3_race::event::Seat { character: 4, character_override: 0, rival: 3, difficulty: 1 }, rng: ssx3_rider::rand::Rand::default(), id: 0, event_type: 0, taken: false };
        assert_eq!(heats.riders(), ["zoe", "mac", "marisol@zoe"]);
        assert_eq!((crate::rider::base_of("marisol@zoe"), crate::rider::override_of("marisol@zoe")), ("zoe", 14));
        assert_eq!(ssx3_rider::board::override_size(14), Some(0.85));
        assert_eq!((crate::rider::base_of("mac"), crate::rider::override_of("mac")), ("mac", 0));
    }

    /// A World Circuit heat of the `online` mod with two players: both
    /// seats are their players', and both riders ride on their own pads
    /// from the start to the finish, never the AI's. (Multiplayer's rule,
    /// which never seats two players in a heat, made the second player's
    /// rider the AI's from the load: `docs/online.md`.) The race on Snow
    /// Jam needs the dump (`SSX3_EXTRACTED`); the seating's rule is
    /// checked without it.
    #[test]
    fn an_online_heat_of_two_rides_on_both_players_pads() {
        assert_eq!(racing_players(2, true, false, true, true, 6), 2);
        assert_eq!(racing_players(4, true, false, true, true, 6), 4);
        assert_eq!(racing_players(2, false, false, true, true, 6), 1);
        assert_eq!(racing_players(2, false, false, true, false, 6), 2);
        assert_eq!(racing_players(2, true, true, true, false, 6), 1);
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        let dir = root.join("DATA/WORLDS/BAM.BIG/data/worlds/bam");
        let (Ok(ssb), Ok(psm), Ok(phm)) = (ssx3_formats::data::read(dir.with_extension("ssb")), ssx3_formats::data::read(dir.with_extension("psm")), ssx3_formats::data::read(dir.with_extension("phm"))) else {
            eprintln!("skipped: no dump at {}", root.display());
            return;
        };
        let w = World::load(&ssb, |_| true).unwrap();
        let names = Names::parse(&psm, &phm).unwrap();
        let world = collide::from_world(&w, &names);
        let path = dir.with_extension("ssb").to_string_lossy().into_owned();
        let (args, career) = (crate::save::test_args(&path), crate::save::test_career(&path));
        // The qualifier as the room's handler seats it for slot 0's rider
        // (Zoe), the two players in the first slots.
        let seat = ssx3_race::event::Seat { character: 4, character_override: 0, rival: 3, difficulty: 1 };
        let mut event = ssx3_race::event::RaceEvent::new(0);
        event.setup(&seat, &mut ssx3_rider::rand::Rand::seeded(7));
        let heats = Heats { event, seat, rng: ssx3_rider::rand::Rand::default(), id: 0, event_type: 0, taken: false };
        let mut riders = heats.riders();
        riders[1] = "mac".into();
        let riders: Vec<&str> = riders.iter().map(String::as_str).collect();
        let players = racing_players(2, true, false, true, true, riders.len());
        let start = ssx3_race::race::StartMode { kind: ssx3_race::event::kind::RACE, world_circuit: true, event: 0, career_new: false };
        let seated = Seated { riders: &riders, trick: None, world_circuit: true, challenge: None, countdown: true, location: 8, players, start, kept: None };
        let mut race = make_race(&world, ssx3_race::line::course(&w, 8).unwrap(), &args, &seated, ssx3_rider::rules::Rules::default(), None, &career, None);
        let mut world = world;
        let mut scripts = ssx3_race::scripted::Scripts::new(&w, |_| true);
        race.rand = scripts.rand;
        world.mark_built();
        scripts.with_rand(&mut race.rand, |sc| sc.fire("StartlightBegin"));
        let mut pilots: [Option<ssx3_race::ai::Brain>; 2] = [None, None];
        let mut rand = ssx3_rider::rand::Rand::default();
        for tick in 0..20_000 {
            assert!(race.racers[..2].iter().all(|r| matches!(r.control, ssx3_race::race::Control::Player)), "tick {tick}: a player's rider is the AI's");
            let pads: [(ssx3_rider::board::Input, ssx3_rider::trick::TrickInput, bool); 2] = std::array::from_fn(|k| {
                if race.clock < 0.0 {
                    return Default::default();
                }
                let p = pilots[k].get_or_insert_with(|| ssx3_race::ai::Brain::new(&race.course.ai, &race.racers[k].board, k as u32));
                ssx3_race::race::pilot_input(p, &mut rand, &race, k)
            });
            let mut read = [false; 2];
            race.scripted = true;
            let ev = race.step_words(&world, &mut |k, state| {
                if let Some(r) = read.get_mut(k) {
                    *r = true;
                }
                pads.get(k).map_or([0, 0], |(i, t, reset)| ssx3_rider::pad_word::pack(state, i, t, *reset))
            });
            assert_eq!(read, [true; 2], "tick {tick}: each player's pad read");
            scripts.with_rand(&mut race.rand, |s| {
                if ev.started {
                    s.fire("StartgateOpen");
                }
            });
            scripts.apply_boosts(&world, race.racers.iter_mut().map(|r| &mut r.board));
            scripts.push_objects(&world, race.racers.iter_mut().map(|r| &mut r.board));
            let at: Vec<Vec3> = race.racers.iter().map(|r| r.board.pos).collect();
            scripts.with_rand(&mut race.rand, |s| {
                s.step_riders(&at[..2], &at, Some(&mut world));
                for (k, src, touch) in &ev.touches {
                    s.touch_with(*src, *k, *k < 2, *touch);
                }
            });
            scripts.apply_effects(&mut race);
            if race.results().is_some() {
                break;
            }
        }
        assert!(race.racers[..2].iter().all(|r| r.finished.is_some()), "both players past the line");
    }
}
