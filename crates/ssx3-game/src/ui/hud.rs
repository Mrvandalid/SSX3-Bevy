//! The race HUD and the in-race overlays on screen: `ssx3_hud`'s state
//! stepped with the race, its quads drawn as sprites and the overlays'
//! shapes as meshes by a 2D camera over the 3D view (`docs/code/ui.md`, *The
//! HUD*, *The overlays*).
//!
//! The game draws in a 640 × 480 space over its 4:3 frame, through the
//! screen window (`ssx3_hud::draw::window_quad`: 16:9 squeezes it into a
//! band, the letterbox likewise). The HUD's camera shows the frame as the
//! display the screen mode is for does (`crate::render::screen`): in mode 1 the
//! band, which that display zooms to fill.
//!
//! The race goes as the game's (`ssx3_hud::flow`): the screen before it
//! waits for Continue, then the countdown; after the finish, its screen,
//! then the standings, whose Restart tries the race again. The pause menu
//! opens on Start (Escape, a gamepad's Start, a Pro Controller's +); in the
//! menus the D-pad or the arrows move, Cross or Start choose (Enter, Space,
//! Escape), Triangle goes back (Backspace). For a look without a pad,
//! `SSX3_UI_KEYS=40:next,300:start,400:down,430:next` presses those (also
//! `up`, `left`, `right`, `back`) at those game ticks; `lodge` and
//! `transport` put the player in a station's lodge or transport volume
//! (native 68 modes 4 and 3) at that tick, so `--circuit --event A
//! SSX3_UI_KEYS=60:lodge` asks to enter Green Base Station's lodge.

use bevy::asset::RenderAssetUsages;
use bevy::camera::ScalingMode;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use crate::mode::RaceCommands;
use bevy::sprite::Anchor;
use ssx3_hud::ui::{self, Item};
use ssx3_hud::{FontId, Quad, Source};
use ssx3_rider::trick::Post;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(crate::ui::hud_carry::HudCarryPlugin);
        app.add_systems(Update, (load, read_ui, fit, draw.in_set(HudDraw)).chain().after(crate::rider::animate).in_set(crate::mode::RaceSystems));
    }
}

/// The GameModule's state as the riders' step reads it: racing (4), as
/// this tick's state step left it for the world (`gamemodule_tick` step
/// 4; `rider_time_limit` `0x125228` reads its `+0x214` for the Give Up).
pub(crate) fn game_state(hud: Option<Res<GameHud>>, ride: Option<ResMut<crate::ride::Ride>>) {
    if let (Some(hud), Some(mut ride)) = (hud, ride) {
        ride.race.game_racing = Some(hud.flow.state == 4);
    }
}

/// The HUD's draw (what is drawn over the picture goes before it: the
/// `online` mod's name tags, `crate::mods::online_view`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct HudDraw;

/// The HUD's camera (put out by `photo-mode`, `crate::mods::camera`).
#[derive(Component)]
pub(crate) struct HudCamera;

/// The frame's 640 × 480 space over the display the screen mode is for
/// (`crate::render::screen::fit_frame`).
fn fit(frame: Res<crate::render::present::Frame>, screen: Res<crate::render::screen::Screen>, mut cameras: Query<(&mut Camera, &mut Projection), With<HudCamera>>) {
    for (mut c, mut p) in &mut cameras {
        crate::render::screen::fit_frame(&frame, &screen.display, &mut c, &mut p);
    }
}

/// The HUD's state and what it draws with.
#[derive(Resource)]
pub struct GameHud {
    hud: ssx3_hud::Hud,
    assets: ssx3_hud::Assets,
    /// The localised strings the overlays look keys up in.
    pub(crate) strings: ui::Strings,
    /// The race's flow and its overlays.
    pub(crate) flow: ssx3_hud::flow::Flow,
    /// `OV_1.SSH`'s images by index, the fonts' atlases, `part`.
    overlay: Vec<(Handle<Image>, UVec2)>,
    fonts: [(Handle<Image>, UVec2); 2],
    particle: Vec<(u8, (Handle<Image>, UVec2))>,
    /// The async loader's uploads (`Source::Loaded`, the map's picture) by
    /// id, and where its `|` files are (`data/ui/mapgfx.big`).
    loaded: Vec<(u16, (Handle<Image>, UVec2))>,
    bigfile: std::path::PathBuf,
    sprites: Vec<Entity>,
    /// The quads past alpha 1 (`crate::ui::hud_carry`): each one's three
    /// passes, with their meshes and materials.
    carried: Vec<[CarryPass; 3]>,
    /// How many of them were shown last frame.
    carried_shown: usize,
    /// The `crisp-ui` mod's runs (none with it off).
    crisp: crate::mods::crisp_ui::Crisp,
    meshes: Vec<(Entity, Handle<Mesh>, Option<ssx3_hud::Prim>)>,
    materials: Vec<(Source, Handle<ColorMaterial>)>,
    /// The UI's buttons pressed since the last tick (Start, Cross, Triangle,
    /// Square),
    /// the directions held and how long (their repeat).
    pressed: [bool; 4],
    held: [bool; 4],
    repeat: [u32; 4],
    /// The `online` mod's Online Map's L1, R1 and Cross pressed since the
    /// last tick (`crate::mods::online_map`; never set with the mod off):
    /// the overlays' input's `l1`, `r1` and `next` too.
    pub(crate) map_keys: [bool; 3],
    /// `SSX3_UI_KEYS`: (game tick, key) to press.
    pub(crate) script: Vec<(u32, String)>,
    pub(crate) ticks: u32,
    /// This tick's buttons and directions ([`pause`] takes them before the
    /// race's step, [`tick`] after it).
    tick_input: Option<([bool; 4], [bool; 4])>,
    /// The riders' countdown ended in the last step ([`race_posts`]), which
    /// the next state step reads ([`tick`]).
    started: bool,
    /// This tick's `NISSkip` (Cross pressed), for the script engine's tick
    /// ([`engine`]).
    nis_skip: bool,
    /// The flow's events for the replay (`crate::game_replay`), which its
    /// tick takes after the HUD's.
    pub(crate) replay_events: Vec<ssx3_hud::flow::Event>,
    /// The big challenges' table (`0x43EA10`), which the back end's
    /// mission interface reads, and what the HUD shows of the challenge
    /// under way this tick.
    missions: Vec<ssx3_script::world::mission::ChallengeInfo>,
    mission_hud: Option<ssx3_hud::Challenge>,
    /// The messages added as far as the HUD has seen them
    /// (`ssx3_hud::mail::added`): each add since sends it message 8.
    mail_seen: u32,
    /// The `online` mod's free ride together (`docs/online.md`, *Pausing
    /// in the free ride*): a pause doesn't hold the riders, and our rider
    /// takes the paused controls ([`GameHud::rides_paused`]). Set each frame
    /// by `crate::mods::online_pause`; always false with the mod off.
    pub(crate) online_free: bool,
    /// Photo mode is up (`crate::mods::camera`), which in the free ride
    /// together pauses as the pause menu does. Set with `online_free`.
    pub(crate) photo: bool,
}

/// What a race of the `online` mod keeps of the HUD in each tick's
/// snapshot (`crate::mods::online_race`): the flow and its overlays (the
/// records with them), the HUD's own state and the tick's latches, so a
/// tick stepped again posts its messages and records once.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct HudSaved {
    hud: ssx3_hud::Hud,
    flow: ssx3_hud::flow::Flow,
    pressed: [bool; 4],
    held: [bool; 4],
    repeat: [u32; 4],
    ticks: u32,
    tick_input: Option<([bool; 4], [bool; 4])>,
    started: bool,
    nis_skip: bool,
    replay_events: Vec<ssx3_hud::flow::Event>,
    missions: Vec<ssx3_script::world::mission::ChallengeInfo>,
    mission_hud: Option<ssx3_hud::Challenge>,
    mail_seen: u32,
}

impl GameHud {
    /// The UI's Cross pressed for the next tick, as a tool presses it
    /// (the `online` mod's autopilot on the finish's screens).
    pub(crate) fn press_next(&mut self) {
        self.pressed[1] = true;
    }

    /// The HUD's part of a rollback's snapshot ([`HudSaved`]).
    pub(crate) fn rollback_save(&self) -> HudSaved {
        HudSaved {
            hud: self.hud.clone(),
            flow: self.flow.clone(),
            pressed: self.pressed,
            held: self.held,
            repeat: self.repeat,
            ticks: self.ticks,
            tick_input: self.tick_input,
            started: self.started,
            nis_skip: self.nis_skip,
            replay_events: self.replay_events.clone(),
            missions: self.missions.clone(),
            mission_hud: self.mission_hud.clone(),
            mail_seen: self.mail_seen,
        }
    }

    /// Back as [`GameHud::rollback_save`] took it; the HUD and the flow it
    /// replaced given back (for the caller to free when it suits it).
    pub(crate) fn rollback_load(&mut self, s: &HudSaved) -> (ssx3_hud::Hud, ssx3_hud::flow::Flow) {
        let hud = std::mem::replace(&mut self.hud, s.hud.clone());
        let flow = std::mem::replace(&mut self.flow, s.flow.clone());
        (self.pressed, self.held, self.repeat, self.ticks, self.tick_input) = (s.pressed, s.held, s.repeat, s.ticks, s.tick_input);
        (self.started, self.nis_skip, self.mail_seen) = (s.started, s.nis_skip, s.mail_seen);
        self.replay_events.clone_from(&s.replay_events);
        self.missions.clone_from(&s.missions);
        self.mission_hud.clone_from(&s.mission_hud);
        (hud, flow)
    }

    /// The pause menu (or a dialog over it) has the game paused, or the
    /// screen before the race holds it.
    pub fn paused(&self) -> bool {
        self.flow.overlays.paused()
    }

    /// The pause holds the riders' tick: the game's pause, except in the
    /// `online` mod's free ride together, where the riders tick on through
    /// it and ours [`GameHud::rides_paused`].
    pub fn riders_held(&self) -> bool {
        self.paused() && !self.online_free
    }

    /// Our rider is driven by the paused controls (`ssx3_online::pause`):
    /// paused (the pause menu, a screen over it, photo mode) in the
    /// `online` mod's free ride together. Never with the mod off.
    pub fn rides_paused(&self) -> bool {
        self.online_free && (self.paused() || self.photo)
    }

    /// Whether the game-state word lets object group 1 and the world's
    /// scripts tick (`gamemodule_tick` step 5: neither flag 1 nor 2), as
    /// it does under the race's states before the countdown (10 and 1
    /// leave it at kind 0, a cinematic playing on), but not under the
    /// screen before the race, the pause or a movie.
    pub fn world_ticks(&self) -> bool {
        self.flow.overlays.game_states.last().is_none_or(|&k| STATE_WORDS.get(usize::from(k)).is_some_and(|w| w & 3 == 0))
    }

    /// The pause menu is up (`ov_pause_menu_up` `0x20CBE8`): the
    /// GameModule's tick skips its count, and the pause opening calls
    /// `audio_pause` (`0x289898`; `crate::audio::frame_tick`).
    pub fn pause_menu_up(&self) -> bool {
        self.flow.overlays.pause_menu_up()
    }

    /// The race's flow lets the riders tick (from the countdown on).
    pub fn race_runs(&self) -> bool {
        self.flow.race_runs()
    }

    /// The race's state (GameModule `+0x214`, `ssx3_hud::flow`), which the
    /// split screen follows (`crate::views`).
    pub fn state(&self) -> u8 {
        self.flow.state
    }

    /// The records (`ssx3_hud::records`), which the global save keeps
    /// (`crate::save`).
    pub fn records(&self) -> &ssx3_hud::records::Records {
        &self.flow.overlays.records
    }

    /// Player 1's slot name (`kT_MEMPlayerName`, "PLAYER 1"), the name a
    /// new profile is saved under.
    pub fn player_name(&self) -> String {
        self.flow.overlays.info.slot_name(&self.strings, 0)
    }
}

/// The HUD's sprites and meshes.
#[derive(Component)]
struct HudSprite;

fn image(images: &mut Assets<Image>, width: u32, height: u32, rgba: Vec<u8>) -> (Handle<Image>, UVec2) {
    crate::ui::canvas::image(images, width, height, rgba)
}

/// A font's atlas as the game uploads it (`0x391598`): grey 0x80, the GS's
/// 1.0, and alpha i × 128 / 15 for coverage i.
fn font_atlas(images: &mut Assets<Image>, font: &ssx3_formats::sfn::Font) -> (Handle<Image>, UVec2) {
    let rgba = font
        .coverage
        .iter()
        .flat_map(|&c| {
            let alpha = (u32::from(c / 17) * 128 / 15) as f32 / 128.0;
            [255, 255, 255, (alpha * 255.0).round() as u8]
        })
        .collect();
    image(images, font.atlas_width, font.atlas_height, rgba)
}

fn ssh(images: &mut Assets<Image>, path: &std::path::Path) -> Vec<(String, (Handle<Image>, UVec2))> {
    let Ok(data) = ssx3_formats::data::read(path) else { return Vec::new() };
    let decoded = ssx3_formats::ssh::decode(&data).unwrap_or_default();
    let names: Vec<String> = decoded.iter().map(|i| i.short_name.clone()).collect();
    names.into_iter().zip(crate::ui::canvas::ssh_images(images, path, decoded)).collect()
}

/// Loads the HUD once a race is set up (not in a trace's replay, which
/// shows its own readouts), and puts a 2D camera over the 3D one.
#[allow(clippy::too_many_arguments)]
fn load(mut commands: Commands, args: Res<crate::Args>, ride: Option<Res<crate::ride::Ride>>, trace: Option<Res<crate::trace_view::TraceView>>, hud: Option<Res<GameHud>>, mut images: ResMut<Assets<Image>>, mut clock: ResMut<crate::rand_clock::RandClock>, race_epoch: Res<crate::mode::RaceEpoch>, mut tried: Local<crate::mode::Fresh<bool>>, career: Res<crate::save::Career>, setup: Option<Res<crate::mode::RaceSetup>>, online_seats: Option<Res<crate::mods::online_race::Seats>>) {
    let tried = tried.get(&race_epoch);
    if *tried || hud.is_some() || ride.is_none() || trace.is_some() {
        return;
    }
    *tried = true;
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let assets = match ssx3_hud::Assets::load(extracted) {
        Ok(a) => a,
        Err(e) => {
            warn!("no HUD: {e}");
            return;
        }
    };
    let font = |name: &str| ssx3_formats::data::read(extracted.join(format!("DATA/FONTS/{name}.SFN"))).ok().and_then(|d| ssx3_formats::sfn::parse(&d).ok());
    let (Some(fe), Some(hudfont)) = (font("FEFONT"), font("HUDFONT")) else { return };
    let overlay = ssh(&mut images, &extracted.join("DATA/UI/OV_1.SSH")).into_iter().map(|(_, i)| i).collect();
    // The renderer's texture table's entries the 2D draws, by their names
    // (`ssx3_script::particle::TEXTURES`) in `particle.ssh` and
    // `effects.ssh`, which fill it (`vfx_man_base_init`).
    let wanted = [ssx3_hud::draw::PART, ssx3_hud::draw::LOADICON];
    let particle = ["PARTICLE", "EFFECTS"]
        .into_iter()
        .flat_map(|f| ssh(&mut images, &extracted.join(format!("DATA/TEXTURES/{f}.SSH"))))
        .filter_map(|(n, i)| wanted.iter().copied().find(|&k| ssx3_script::particle::TEXTURES.get(usize::from(k)) == Some(&n.as_str())).map(|k| (k, i)))
        .collect();
    let fonts = [font_atlas(&mut images, &fe), font_atlas(&mut images, &hudfont)];
    // The race's strings: the common table and the overlays', in the
    // options' language (bits 22–24).
    let strings = crate::ui::frontend::locale_strings(extracted, &["CMN", "OV"], career.options >> 22 & 7);
    commands.spawn((
        Camera2d,
        HudCamera,
        // Composited as the 3D view, so it draws into the same frame.
        crate::render::gs::gs_compositing(),
        Camera { order: 1, clear_color: ClearColorConfig::None, ..default() },
        Projection::Orthographic(OrthographicProjection { scaling_mode: ScalingMode::FixedVertical { viewport_height: 480.0 }, ..OrthographicProjection::default_2d() }),
        // The HUD's colours are final.
        Tonemapping::None,
    ));
    // Which Uber hint first: `rand_clock() & 1` (`hud_setup`).
    let uber_hint = (clock.draw() & 1) as usize;
    // "Press X to skip" (`hud_setup`, `0x1EA898`): "%s @skip %s" of the
    // two strings.
    let key = |k: &str| strings.get(ssx3_formats::lui::name_hash(k)).unwrap_or_default().to_string();
    let skip_text = format!("{} @skip {}", key("kT_OVRCMNPress"), key("kT_OVRCMNToSkip"));
    let mut hud = ssx3_hud::Hud { uber_hint, skip_text, ..Default::default() };
    // The location's radar, loaded with its blocks (`0x210618`).
    if let Some(radar) = ride.as_ref().and_then(|r| r.radar.clone()) {
        hud.progress.load(radar);
    }
    // What the overlays show of the race: the event (the executable's
    // table, by the course's code), the riders' names, the characters'; the
    // records as a new game has them (the disc's).
    let mut info = ssx3_hud::overlay::RaceInfo::default();
    let exe = ssx3_formats::release::load_exe(extracted);
    let mut records = exe.as_ref().and_then(ssx3_hud::records::Records::defaults).unwrap_or_default();
    // Then the career's in memory (`--save`'s card loaded,
    // `save_global_load`, or as the last race left them).
    career.load_records(&mut records);
    if let Some(ride) = ride.as_ref() {
        let event = exe.as_ref().zip(ssx3_rider::rivals::course_code(&ride.world, ride.location)).and_then(|(exe, code)| ssx3_hud::overlay::event_by_code(exe, &code));
        if let Some((k, name)) = event {
            info.event_id = k as i32;
            info.event = name;
        }
        info.characters = ssx3_formats::data::read(extracted.join("DATA/BE/CHARDB.DBL")).map(|d| ssx3_hud::overlay::first_names(&d)).unwrap_or_default();
        seated_info(&mut info, ride);
        // A race of the `online` mod: its players' names on the race's
        // screens, as Multiplayer's ("Ann (Zoe)").
        if let Some(seats) = online_seats.as_deref() {
            crate::mods::online_race::player_names(&mut info.names, seats);
        }
    }
    // The set-up's mode (`0x535611`), and free ride's and the challenges'
    // kind and type (a race's are taken as a race's, whatever the event's
    // kind).
    if let Some(s) = setup.as_deref() {
        info.mode = s.mode();
        if let Some((_, kind, ty)) = s.event().filter(|e| e.1 == ssx3_race::event::kind::FREE_RIDE || (matches!(e.1, 5 | 6) && info.mode == 0)) {
            (info.kind, info.event_type) = (kind, ty);
        }
    }
    // A challenge's time limit and target (the `GameModeMan`'s `+0x78`,
    // `+0x7C`), which its screens before and after read.
    if let Some(c) = ride.as_ref().and_then(|r| r.challenge.as_ref()) {
        (info.limit, info.target) = (c.event.limit, c.event.target);
    }
    // The location's rival (`location_rival`), by its first name, for the
    // challenges' screen before the run.
    if let Some(r) = ride.as_ref() {
        let code = ssx3_hud::eventselect::EVENTS.get(info.event_id.max(0) as usize).map_or("", |e| e.1);
        let you = r.race.racers.first().map_or(4, |x| x.board.character);
        let rival = ssx3_rider::rivals::event_rival(code, you);
        info.rival = info.characters.get(rival).cloned().unwrap_or_default();
    }
    // Player 1's slot name: the nickname set in the front end (the
    // working slot's, `newplayer_name` `0x147170`), else a new game's.
    info.nickname.clone_from(&career.slot_name);
    let mut flow = ssx3_hud::flow::Flow::default();
    flow.overlays.info = info;
    // The big challenges' table: their overlays' name and description keys.
    let missions = exe.as_ref().and_then(|e| e.fixed(0x43EA10, 88 * 36)).map(ssx3_script::world::mission::ChallengeInfo::table).unwrap_or_default();
    flow.overlays.challenge_keys = missions.iter().map(|c| (c.id, c.name, c.description)).collect();
    flow.overlays.records = records;
    // The session overlay's areas (`0x440370`) and the world's kind-2
    // starts (`pathman_find_start` falls back to the first record).
    flow.overlays.session_areas = exe.as_ref().map(ssx3_hud::session::areas).unwrap_or_default();
    // The rewards file's names, for the rewards' list.
    flow.overlays.reward_names = ssx3_formats::data::read(extracted.join("DATA/BE/RWRDPS2.DAT")).ok().and_then(|d| ssx3_hud::reward_list::RewardNames::parse(&d)).unwrap_or_default();
    if let Some(r) = ride.as_ref() {
        let c = &r.race.course;
        let w = &mut flow.overlays.world;
        w.starts = c.spots.iter().map(|&(id, p, _)| (id, p.to_array())).collect();
        w.first = c.starts.first().map(|s| s.0).or_else(|| c.spots.first().map(|s| s.1)).map(|p| p.to_array());
    }
    // Arrived by World Circuit's transport (the port's stand-in for the
    // streamed event): placed as state 15 does.
    flow.arrive = setup.as_deref().is_some_and(|s| s.arrive);
    // What the career in memory says the transport map may offer: the
    // player's character's flags (`+0x278`; a new career's without a
    // profile).
    if let Some(c) = ride.as_ref().and_then(|r| r.race.racers.first()).and_then(|r| career.map_career(r.board.character)) {
        flow.overlays.career = c;
    }
    // The key script (`SSX3_UI_KEYS=tick:key,…`), a tool's: `n/tick:key`
    // only in the n-th race entered (1 the first), for runs that go from
    // race to race (World Circuit's transport).
    let script = std::env::var("SSX3_UI_KEYS")
        .unwrap_or_default()
        .split(',')
        .filter_map(|s| s.split_once(':'))
        .filter_map(|(t, k)| {
            let tick = match t.split_once('/') {
                Some((race, tick)) => (race.trim().parse::<u32>().ok()? == race_epoch.0).then_some(tick)?,
                None => t,
            };
            Some((tick.trim().parse().ok()?, k.trim().to_string()))
        })
        .collect();
    commands.insert_race_resource(GameHud {
        hud,
        assets,
        strings,
        flow,
        overlay,
        fonts,
        particle,
        loaded: Vec::new(),
        bigfile: extracted.join("DATA/UI/MAPGFX.BIG"),
        sprites: Vec::new(),
        carried: Vec::new(),
        carried_shown: 0,
        crisp: crate::mods::crisp_ui::Crisp::of("OV"),
        meshes: Vec::new(),
        materials: Vec::new(),
        pressed: [false; 4],
        held: [false; 4],
        map_keys: [false; 3],
        repeat: [0; 4],
        tick_input: None,
        started: false,
        nis_skip: false,
        missions,
        mission_hud: None,
        script,
        online_free: false,
        photo: false,
        ticks: 0,
        replay_events: Vec::new(),
        mail_seen: ssx3_hud::mail::added(),
    });
}

/// The UI's buttons each frame (`DATA/CONFIG/INPUT.MAP`: `UIStart`,
/// `UINext` Cross or Start, `UIPrevious` Triangle, `UIUp`… the D-pad or
/// the left stick),
/// kept for the next game tick.
fn read_ui(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    hud: Option<ResMut<GameHud>>,
    inspect: Option<Res<crate::ui::inspect::Inspect>>,
    args: Res<crate::Args>,
) {
    let Some(mut hud) = hud else { return };
    let mut held = [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight].map(|k| keys.pressed(k));
    let mut pressed = [keys.just_pressed(KeyCode::Escape), keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space), keys.just_pressed(KeyCode::Backspace), keys.just_pressed(KeyCode::Delete)];
    // --no-pad ignores the pads, as the ride and the front end do.
    for pad in pads.iter().filter(|_| !args.no_pad) {
        let stick = crate::ui::frontend::stick_directions(pad.left_stick());
        for ((h, b), st) in held.iter_mut().zip([GamepadButton::DPadUp, GamepadButton::DPadDown, GamepadButton::DPadLeft, GamepadButton::DPadRight]).zip(stick) {
            *h |= pad.pressed(b) || st;
        }
        for (p, b) in pressed.iter_mut().zip([GamepadButton::Start, GamepadButton::South, GamepadButton::North, GamepadButton::West]) {
            *p |= pad.just_pressed(b);
        }
    }
    // Frozen (`crate::ui::inspect`), a press doesn't wait for the tick after
    // and the directions stay as the freeze found them: the menus, like the
    // rider, take nothing.
    if inspect.is_some_and(|i| i.frozen) {
        hud.pressed = [false; 4];
        return;
    }
    hud.held = held;
    for (latch, p) in hud.pressed.iter_mut().zip(pressed) {
        *latch |= p;
    }
}

/// What the overlays read of the riders seated: each seat's first name by
/// its character and override (`char_first_name`: an override seat,
/// `brodi@zoe`, its own); a trick event the port runs, its kind and type,
/// the heat and every slot's name (the riders with a drawn score too).
/// The mode bytes the scripts' mode tests read (`0x535610`–`0x535612`:
/// NewRace's kind, mode and type), live as the game's: in World Circuit
/// the set-up's as `section_enter_event`, the transport and the map commit
/// them, so a race entered from free ride reads a race's from then on
/// (`Scripts::set_modes`). Outside World Circuit the race's snapshot
/// (0, 1, 0, `crate::world`) stays.
fn sync_script_modes(info: &ssx3_hud::overlay::RaceInfo, scripts: Option<&mut crate::world::WorldScripts>) {
    let Some(s) = scripts else { return };
    if info.mode != 0 || s.scripts.modes().is_none_or(|m| m[1] != 0) {
        return;
    }
    s.scripts.set_modes([i32::from(info.kind), 0, i32::from(info.event_type)]);
}

fn seated_info(info: &mut ssx3_hud::overlay::RaceInfo, ride: &crate::ride::Ride) {
    info.names = ride.race.racers.iter().enumerate().map(|(k, r)| ssx3_hud::overlay::first_name(&info.characters, r.board.character, ride.names.get(k).map_or(0, |n| crate::rider::override_of(n)))).collect();
    if let Some(t) = &ride.trick {
        let e = &t.event;
        (info.kind, info.event_type, info.heat) = (e.kind, e.event_type, e.heat);
        info.names = (0..e.slots()).map(|k| ssx3_hud::overlay::first_name(&info.characters, e.characters[k].clamp(0, 9) as usize, e.overrides[k])).collect();
        trick_info(info, e);
    }
}

/// What the overlays read of a trick event's handler: the results (as
/// scores), the order and places, the DNF marks, each heat's runs, the
/// heat and the next.
fn trick_info(info: &mut ssx3_hud::overlay::RaceInfo, e: &ssx3_race::event::TrickEvent) {
    let n = e.slots();
    info.heat = e.heat;
    info.next_heat = e.next;
    info.times = e.results[..n].to_vec();
    info.order = e.order[..n].to_vec();
    info.places = e.places[..n].to_vec();
    info.dnf = e.dnf[..n].to_vec();
    info.runs = e.rows;
    // The Reward interface's medal, given once the event is done.
    if !e.done {
        info.medal = None;
    }
}

/// What the HUD reads of a trick event (a points event): your banked
/// score, the results and the order, your slot (0) and your name as
/// `rider_character_record` (`0x14EE58`) gives it: an override seat's own
/// (10–29, `0x43F638`), else its character's (`charDB`'s, whose first three
/// letters the board draws). The view's bonus is the
/// first run's in heat 2 only, which Quick Play never runs: 0.
fn points_now(ride: &crate::ride::Ride, characters: &[String]) -> Option<ssx3_hud::Points> {
    let e = &ride.trick.as_ref()?.event;
    let you = ride.race.racers.first()?;
    let n = e.slots();
    let bonus = if e.heat == 2 { e.rows[0][0] } else { 0 };
    Some(ssx3_hud::Points { score: you.tricks.score, bonus, results: e.results[..n].to_vec(), order: e.order[..n].to_vec(), slot: 0, name: ssx3_hud::overlay::first_name(characters, you.board.character, e.overrides[0]) })
}

/// The `GameModeMan`'s `+0x7C` when its `+0x8C` is set: a points
/// challenge's target, which the HUD's "GOAL: %d" shows.
fn challenge_goal(ride: &crate::ride::Ride) -> Option<i32> {
    ride.challenge.as_ref().filter(|c| c.event.goal_shown).map(|c| c.event.target)
}

/// What the HUD reads of the race now.
fn race_now(race: &ssx3_race::race::Race, you: usize, event_type: u8, points: Option<ssx3_hud::Points>, goal: Option<i32>) -> (ssx3_hud::Race, ssx3_hud::Player) {
    let ticks = |s: f32| (s * 60.0).round() as i32;
    let over = race.results().is_some();
    let phase = if race.counting {
        ssx3_hud::Phase::Countdown
    } else if over {
        ssx3_hud::Phase::EndRace
    } else {
        ssx3_hud::Phase::Race
    };
    // Each rider's distance to the finish (`Rider+0x4D0`, the game's race
    // tracking), place and kind.
    let racers = race.racers.iter().map(|r| ssx3_hud::progress::Racer { to_finish: r.tracking.left, pos: [r.board.pos.x, r.board.pos.y], human: matches!(r.control, ssx3_race::race::Control::Player) }).collect();
    // The event's type and its limit, but with race rule 9 (No
    // Checkpoints).
    let limit = race.time_limit.filter(|_| !race.rules.no_checkpoints());
    let r = ssx3_hud::Race { phase, to_start: if race.counting { ticks(-race.clock).max(0) } else { 0 }, elapsed: ticks(race.clock).max(0), riders: race.racers.len(), over, paused: false, event_type, limit, racers, goal, challenge: None, collectibles: None };
    (r, player_now(race, you, points))
}

/// What the HUD reads of racer `k`, a view's rider.
fn player_now(race: &ssx3_race::race::Race, k: usize, points: Option<ssx3_hud::Points>) -> ssx3_hud::Player {
    let ticks = |s: f32| (s * 60.0).round() as i32;
    let you = &race.racers[k];
    ssx3_hud::Player { place: you.place, finished: you.finished.map(ticks), time_up: you.dnf, speed: you.board.speed(), switch: you.board.switch, points, score: you.tricks.score }
}

/// What `trick_hud_tick` (`0x117FE0`) reads of the player's rider: the
/// meter, the level, the sequence's points and combo, the Ubers, and the
/// state (`rider_state`: 8 down, 5 the air state, 2 crouching for a jump
/// on the ground or off it).
fn feed_rider(you: &ssx3_race::race::Racer) -> ssx3_hud::feed::Rider {
    use ssx3_hud::feed::{Air, MODIFIERS, State};
    let (t, b) = (&you.tricks, &you.board);
    let (points, bonus, milestones) = t.hud_points();
    let (tricks, pot, timer) = t.hud_combo();
    let (ubers, uber) = t.hud_ubers();
    let state = if let Some(c) = &b.crash {
        State::Crash { recover: c.recover, getting_up: c.phase == ssx3_rider::crash::Phase::GetUp }
    } else if let Some(a) = t.air_hud {
        let modifier = a.modifier.and_then(|(word, worth)| MODIFIERS.iter().position(|&m| m == word).map(|k| (k as u8 + 1, worth)));
        State::Air(Air { turning: a.turning, dpad: a.dpad, modifier })
    } else if (b.grounded && b.charge > 0.0) || b.states.crouch_air {
        State::Crouch
    } else {
        State::Other
    };
    ssx3_hud::feed::Rider {
        meter: t.meter,
        pending: t.acc,
        drain_mode: t.rules.drain,
        level: t.level,
        level_timer: t.level_timer,
        // The run score, an int (drawn "%d", below 0 too).
        score: t.score,
        points: points as i32,
        bonus: bonus as i32,
        milestones: milestones as i32,
        combo: (tricks as i32, pot as i32, timer),
        ubers: i32::from(ubers),
        uber,
        state,
        // The character's money, the caller's (`feed_player`).
        money: 0,
    }
}

/// The tick's UI buttons: those pressed since the last tick, the
/// directions held, `SSX3_UI_KEYS`'s for this tick (the tick counted here).
fn tick_buttons(hud: &mut GameHud, auto: bool, zones: bool) -> ([bool; 4], [bool; 4]) {
    hud.ticks += 1;
    // The UI input: the directions repeat while held (the first tick, 24
    // on, then every 12), the buttons on a press.
    let mut pressed = std::mem::take(&mut hud.pressed);
    let mut held = hud.held;
    let mut zone = None;
    for (t, k) in hud.script.iter().filter(|(t, _)| *t == hud.ticks) {
        let _ = t;
        match k.as_str() {
            // A tool's: the player in a station's lodge volume (native 68
            // mode 4) or its transport volume (mode 3), as `zone` asks.
            "lodge" => zone = Some(4),
            "transport" => zone = Some(3),
            "start" => pressed[0] = true,
            "next" => pressed[1] = true,
            "back" => pressed[2] = true,
            "option" => pressed[3] = true,
            "up" => held[0] = true,
            "down" => held[1] = true,
            "left" => held[2] = true,
            "right" => held[3] = true,
            _ => {}
        }
    }
    // (Not in a race of the `online` mod, whose flow takes nothing of this
    // machine's: `zones` false.)
    if let Some(mode) = zone.filter(|_| zones) {
        hud.flow.zone(mode);
    }
    // The autopilot (a tool, `--auto`) goes on from the screen before the
    // race as soon as it takes a press.
    if auto && hud.flow.state == 2 {
        pressed[1] = true;
    }
    (pressed, held)
}

/// The game-state kind the script engine's video player pushes while a
/// movie plays (`nis_video_play`).
pub const MOVIE_STATE: u8 = 10;

/// Whether a game-state kind's word holds the script engine (bit 8; the
/// words by kind at `0x4424F0`: 0, 0xFFFFFFDB, 0xFFFFFFDF, 0xFFFFFFDF, 9,
/// 0xFFFFFFDF, 0, 9, 0, 1, 0xFFFFFFD7, 0, 0xFFFFFFDF, 0xFFFFFFFF): every
/// kind but 0, 6, 8, 9, 10 and 11. Kind 10, a movie's, holds the rest
/// but lets the engine (and so the movie) tick.
pub fn holds_scripts(kind: u8) -> bool {
    STATE_WORDS.get(usize::from(kind)).is_some_and(|w| w & 8 != 0)
}

/// The game-state word by kind (`0x4424F0`).
const STATE_WORDS: [u32; 14] = [0, 0xFFFF_FFDB, 0xFFFF_FFDF, 0xFFFF_FFDF, 9, 0xFFFF_FFDF, 0, 9, 0, 1, 0xFFFF_FFD7, 0, 0xFFFF_FFDF, 0xFFFF_FFFF];

/// Whether a pushed game state of `kind` freezes object group 3 (flag 4),
/// the view's transition and the letterbox among it: the pause and the
/// other overlays and a movie do; the screen before the race (kind 1) and
/// kinds 4, 6–9 and 11 don't.
pub fn holds_group3(kind: u8) -> bool {
    STATE_WORDS.get(usize::from(kind)).is_some_and(|w| w & 4 != 0)
}

/// The GameModule's pause (`0x230A24`), step 4 of `gamemodule_tick`, before
/// the world's step (`crate::ride`'s `step`): Start pressed when the menu
/// may open (`ssx3_hud::flow::Flow::pause_check`) opens the pause menu, and
/// the sound pauses at once (`audio_pause` `0x289898`, the click
/// `0x294C70`; `crate::audio::pause_sound`); the race's step then holds
/// (the game-state word's kind 2) and the flow's tick after it skips the
/// UI and the state step, as the game's tick skips them on that tick.
///
/// The player's pad is unplugged (GameModule `+0x224`, which pauses on its
/// own) when a pad has been in use this session and none is connected now
/// (a Pro Controller's HID device gone counts: `crate::procon` announces
/// its gamepad disconnected). The keyboard alone never counts as unplugged.
///
/// The settings overlay (`crate::ui::overlay`), open, asks for the pause too;
/// a pause it took ends as it closes, by the pause menu's Back (Triangle,
/// `ov_pause_event`'s event 6), pressed each tick until the menu takes it.
#[allow(clippy::too_many_arguments)]
pub fn pause(
    ride: Option<Res<crate::ride::Ride>>,
    hud: Option<ResMut<GameHud>>,
    args: Res<crate::Args>,
    pads: Query<&Gamepad>,
    mut pad_seen: Local<bool>,
    mut frame: ResMut<crate::audio::AudioFrame>,
    mut audio: crate::audio::Audio,
    mixer: Res<crate::audio::Mixer>,
    mut overlay: Option<ResMut<crate::ui::overlay::Overlay>>,
    mut online_gate: Option<ResMut<crate::mods::online::StartGate>>,
) {
    let (Some(ride), Some(mut hud)) = (ride, hud) else { return };
    let hud = &mut *hud;
    let (mut pressed, mut held) = tick_buttons(hud, ride.auto, !online_gate.as_ref().is_some_and(|g| g.race));
    // A race of the `online` mod (`crate::mods::online_race`) takes no
    // button of this machine's in its flow: no pause, no skip; the screen
    // before the race's Continue pressed on every machine alike. No gate
    // with the mod off.
    let racing_online = online_gate.as_ref().is_some_and(|g| g.race);
    if let Some(g) = online_gate.as_deref_mut() {
        g.race_buttons(hud.flow.state, hud.flow.overlays.first_active(), &mut pressed, &mut held);
    }
    // The settings overlay closed over the pause it took: the pause menu's
    // Back, as the player would close it (the menu takes it once its
    // transition in is over).
    if let Some(o) = overlay.as_deref_mut()
        && o.took_pause
        && !o.open
    {
        if hud.paused() && hud.pause_menu_up() {
            pressed[2] = true;
        } else {
            o.took_pause = false;
        }
    }
    // The settings overlay open over the race asks for the game's pause, as
    // Start would (only the pause: its UI doesn't see a Start press).
    let wants = overlay.as_deref().is_some_and(|o| o.wants_pause()) && !racing_online;
    let start = pressed[0] || wants;
    hud.tick_input = Some((pressed, held));
    let connected = !args.no_pad && !pads.is_empty();
    *pad_seen |= connected;
    let unplugged = u32::from(*pad_seen && !connected && !racing_online);
    let was_paused = hud.paused();
    if hud.flow.pause_check(start, unplugged, ride.cine.nis.pausable()) {
        debug!("tick {}: state {}, overlay {:?} (the pause)", hud.ticks, hud.flow.state, hud.flow.overlays.first_active());
        crate::audio::pause_sound(&mut frame, &mut audio, &mixer);
    }
    // The pause the overlay's ask opened (not Start's, nor an unplugged pad's).
    if let Some(o) = overlay.as_deref_mut()
        && wants
        && !was_paused
        && hud.paused()
        && !pressed[0]
        && unplugged == 0
    {
        o.took_pause = true;
    }
}

/// The rest of `audio_race_sound_reset` (`0x286ED8`) beside the riding
/// sounds' part (`RideSounds::race_sound_reset`, `RideSounds::restart`):
/// `takeoff_cue_clear`, the mix's duck released (`mix_duck(0.5, 1.0, 3)`)
/// and `wtrig_reset_enabled`. (Its clearing of the views' anticipation
/// values, `+0x6074`/`+0x6078`, the port recomputes each tick.)
fn sound_reset_rest(mixer: &mut crate::audio::Mixer, world: Option<&mut crate::audio::world_sound::WorldSounds>, speech: Option<&mut crate::audio::speech::RaceSpeech>) {
    mixer.0.duck(0.5, 1.0, 3);
    if let Some(w) = world {
        w.race_sound_reset();
    }
    if let Some(s) = speech {
        s.takeoff_cue_clear();
    }
}

/// One game tick's step 4 (`gamemodule_tick`, `0x2306A8`), before the
/// world (the replay's tick, the script engine's, [`engine`], then the
/// race's step): the race's flow (`ssx3_hud::flow`: the overlays' part,
/// `0x20D018`; the UI engine's tick, `ui_engine_tick`; the state step,
/// `gamemodule_state_step`; none of the last two on the tick [`pause`]
/// opened the menu), what it asked of the race (a reset, the rivalries'
/// decay, leaving), and the HUD's residents updated from the race as the
/// last tick's world left it ([`race_posts`] takes what the step posted).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn tick(
    ride: Option<ResMut<crate::ride::Ride>>,
    hud: Option<ResMut<GameHud>>,
    mut scripts: Option<ResMut<crate::world::WorldScripts>>,
    mut sounds: ResMut<crate::audio::ride_sound::RideSounds>,
    mut clock: ResMut<crate::rand_clock::RandClock>,
    mut audio: crate::audio::Audio,
    mut mixer: ResMut<crate::audio::Mixer>,
    mut music: Option<ResMut<crate::audio::race_music::RaceMusic>>,
    mut next: ResMut<NextState<crate::mode::AppState>>,
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    (args, setup, mut career, mut choices, game_ticks): (Res<crate::Args>, Option<ResMut<crate::mode::RaceSetup>>, ResMut<crate::save::Career>, ResMut<crate::ride::CameraChoices>, Res<crate::smooth::Ticks>),
    mut stream: Option<ResMut<crate::world::stream::WorldStream>>,
    (timers, mut frame, mut world_sounds): (ResMut<crate::audio::SoundTimers>, ResMut<crate::audio::AudioFrame>, Option<ResMut<crate::audio::world_sound::WorldSounds>>),
    (mut replay, nis_movie, online_gate, resim): (Option<ResMut<crate::game_replay::GameReplay>>, Option<Res<crate::nis::NisMovie>>, Option<ResMut<crate::mods::online::StartGate>>, Option<Res<crate::mods::online_race::Resim>>),
    mut speech: Option<ResMut<crate::audio::speech::RaceSpeech>>,
) {
    // A replay playing back runs the race again: its finishes submit no
    // results (`rider_result_submit` `0x238230`, the handlers), and a
    // collectable found pays nothing (`trick_reward`; `docs/code/replays.md`).
    let replaying = replay.as_ref().is_some_and(|r| r.replay.playing());
    let (Some(mut ride), Some(mut hud)) = (ride, hud) else { return };
    let hud = &mut *hud;
    let mut setup = setup;
    // Held by a blocking load (the event change's), the GameModule runs its
    // state step alone (`0x2306A8`): nothing else of the race or the HUD.
    if stream.as_ref().is_some_and(|s| s.held) && !online_gate.as_ref().is_some_and(|g| g.race) {
        let Some(stream) = stream.as_deref_mut() else { return };
        let status = change_status(stream, ssx3_hud::flow::Status { hiding: crate::ride::hiding(&ride, frame.frames()), setting_up: crate::ride::setting_up(&ride), ..Default::default() });
        let r = &mut *ride;
        let starts = crate::nis::starts(&r.race);
        let now = crate::nis::now(r);
        let players = r.race.racers.iter().filter(|x| matches!(x.control, ssx3_race::race::Control::Player)).count();
        let mut calls = crate::nis::Calls { cine: &mut r.cine, clock: &mut clock.0, world: &r.world, starts: &starts, now: &now, finish: None, players, intro_queued: false };
        for c in std::mem::take(&mut stream.streaming.changes) {
            section_change(&mut hud.flow, c, &status, &mut calls);
        }
        hud.flow.step_held(&status, &mut calls);
        stream.streaming.side_done = hud.flow.side_done();
        for e in std::mem::take(&mut hud.flow.events) {
            if !in_place(&e, &mut ride, hud, Some(&mut *stream), scripts.as_deref_mut(), (setup.as_deref_mut(), music.as_deref_mut()), (&args, &career), &mut commands, frame.frames()) {
                debug!("held: {e:?} left for the next tick");
                hud.flow.events.push(e);
            }
        }
        return;
    }
    // Whether the track's finish event finishes a rider in the race's next
    // steps (`rider_track_event`, `0x10E5D8`): by the set-up's kind and
    // mode, NewRace's event and a challenge's `+0x98` (the peak challenges'
    // clear: their run ends at a line only on events 1 and 5–13).
    {
        let info = &hud.flow.overlays.info;
        let heats_on = ride.challenge.as_ref().is_none_or(|c| c.event.heats_on);
        ride.race.finish_line = ssx3_race::event::finishes_at_line(info.kind, info.mode, info.event_id, heats_on);
        // The kind byte and the set-up's mode (`0x535610`, `0x535611`) the
        // tricks' pay reads: World Circuit's free ride pays money.
        let money = info.kind == ssx3_race::event::kind::FREE_RIDE && info.mode == 0;
        for r in &mut ride.race.racers {
            r.tricks.free_ride_money = money;
        }
    }
    // This tick's buttons, as the pause before the step took them.
    let (mut pressed, held) = hud.tick_input.take().unwrap_or_else(|| tick_buttons(hud, ride.auto, !online_gate.as_ref().is_some_and(|g| g.race)));
    // The `online` mod's shared start (`crate::mods::online`): the screen
    // before the race's Continue held, then pressed at the moment the
    // host set; no gate with the mod off.
    if let Some(mut gate) = online_gate {
        gate.apply(hud.flow.state, hud.flow.overlays.first_active(), &mut pressed);
    }
    let mut dirs = [false; 4];
    for i in 0..4 {
        hud.repeat[i] = if held[i] { hud.repeat[i] + 1 } else { 0 };
        let n = hud.repeat[i];
        dirs[i] = n == 1 || (n >= 25 && (n - 25) % 12 == 0);
    }
    let [l1, r1, map_next] = std::mem::take(&mut hud.map_keys);
    let input = ui::Input { dirs, select: false, next: pressed[0] || pressed[1] || map_next, previous: pressed[2], option: pressed[3], misc: false, r1, l1, cam: ui::Cam::default(), key: None };
    let you = ride.race.racers.get(ride.you).map_or(4, |r| r.board.character);
    let player_name = hud.flow.overlays.info.slot_name(&hud.strings, 0);
    // `NISSkip`, which the script engine's tick reads ([`engine`]).
    hud.nis_skip = pressed[1];
    // The riders' step having ended the countdown (its last tick's posts,
    // `race_posts`): what state 3's tick reads at 0.
    let started = std::mem::take(&mut hud.started);
    // What the flow reads of the race as the last tick's world left it.
    let race = &ride.race;
    let humans = || race.racers.iter().filter(|r| matches!(r.control, ssx3_race::race::Control::Player));
    let ai = race.racers.iter().any(|r| matches!(r.control, ssx3_race::race::Control::Ai(_)));
    let dnf = race.racers.first().is_some_and(|r| r.dnf);
    let status = ssx3_hud::flow::Status { started, over: race.results().is_some(), stopped: humans().all(|r| r.board.speed() <= FINISH_STOPPED), dnf, ai, replay: replaying, heats_flag: ride.heats_now().is_some_and(|h| h.2), hiding: crate::ride::hiding(&ride, frame.frames()), setting_up: crate::ride::setting_up(&ride), transition: ride.transition.is_some() || ride.cine.nis.fade.is_some(), ..Default::default() };
    let status = match stream.as_deref_mut() {
        Some(s) => change_status(s, status),
        None => status,
    };
    // `section_enter_event`'s set-up, before the state step enters state 1:
    // the event's handler and riders made in place (`crate::ride::
    // enter_in_place`), NewRace's kind and type the volume's. Without a
    // setup to write, the event is loaded afresh instead (the events'
    // loop below).
    let mut later = Vec::new();
    for e in std::mem::take(&mut hud.flow.events) {
        // `0x12B180` first: each rider's run statistics into the career
        // bests (`score_update_bests_wc`: World Circuit, which the entry
        // is, and a profile below 2, the port's player; no time or score,
        // so in free ride's type only `+0xE34`, the best combo), then
        // cleared (`trick_stats_reset`).
        if let ssx3_hud::flow::Event::RunBests { kind, event_type } = e {
            let event = hud.flow.overlays.info.event_id as u32;
            for (k, r) in ride.race.racers.iter_mut().enumerate() {
                if k == 0 && matches!(r.control, ssx3_race::race::Control::Player) {
                    let name = hud.flow.overlays.info.slot_name(&hud.strings, k);
                    let at = ssx3_save::BestsAt { event, event_type, kind };
                    career.update_bests_wc(&name, r.board.character, &r.tricks.run_stats(), at);
                }
                r.tricks.stats_reset();
            }
            continue;
        }
        let ssx3_hud::flow::Event::EnterEvent { kind, event_type } = e else {
            later.push(e);
            continue;
        };
        let entered = setup.as_deref_mut().is_some_and(|s| {
            let mut fe = front_setup(&args, Some(&*s));
            (fe.kind, fe.event_type) = (kind, event_type);
            s.frontend = Some(fe);
            crate::ride::enter_in_place(&mut ride, &args, s, &career)
        });
        if !entered {
            later.push(e);
            continue;
        }
        let info = &mut hud.flow.overlays.info;
        seated_info(info, &ride);
        info.medal = None;
        hud.hud.progress.place(0);
        // The music reads the race setup's event (its kind and type).
        if let (Some(m), Ok(event)) = (music.as_deref_mut(), u8::try_from(info.event_id)) {
            m.calls.push(crate::audio::race_music::MusicCall::Event { event, kind, event_type });
        }
    }
    hud.flow.events = later;
    sync_script_modes(&hud.flow.overlays.info, scripts.as_deref_mut());
    {
        let ctx = ui::Ctx { lui: &hud.assets.textures, strings: &hud.strings, fonts: [&hud.assets.fefont, &hud.assets.hudfont] };
        // The state step calls on the script engine's cinematics.
        let r = &mut *ride;
        let starts = crate::nis::starts(&r.race);
        let now = crate::nis::now(r);
        // The set-up's mode the intros are chosen by (`0x535611`), and at
        // the finish what its queue reads (`0x27A988`).
        r.cine.mode = usize::from(hud.flow.overlays.info.mode);
        // Which cut of a movie (`nis_movie_record`): the options' screen
        // mode anamorphic.
        r.cine.nis.anamorphic = career.options >> 20 & 3 == 2;
        let finish = (hud.flow.state == 5).then(|| crate::nis::finish_cast(r, &hud.flow.overlays.info, hud.flow.overlays.career.flags)).flatten();
        let players = r.race.racers.iter().filter(|x| matches!(x.control, ssx3_race::race::Control::Player)).count();
        // In a race of the `online` mod the cinematics draw from the race's
        // own state, the same on every machine (the clock is each
        // machine's own: World Circuit's intros are chosen by it).
        // Once the race's results are taken, from them alone: the race
        // steps on after its session ends (each machine's own pads), and
        // the podium's choice must not follow that.
        let mut shared = r.online.then(|| match (&r.race.taken, hud.flow.state) {
            (Some(taken), 5 | 12) => {
                let mut h = ssx3_race::checksum::Fnv::default();
                h.debug(taken);
                ssx3_rider::rand::Rand::seeded(h.0 as u32 ^ (h.0 >> 32) as u32 | 1)
            }
            _ => ssx3_rider::rand::Rand::seeded(r.race.rand.x[0] ^ r.race.tick as u32 | 1),
        });
        let draws = match shared.as_mut() {
            Some(s) => s,
            None => &mut clock.0,
        };
        let mut calls = crate::nis::Calls { cine: &mut r.cine, clock: draws, world: &r.world, starts: &starts, now: &now, finish, players, intro_queued: false };

        let (state, top) = (hud.flow.state, hud.flow.overlays.first_active());
        // What the options overlay reads: the options word, the cameras
        // chosen, one view.
        let o = &mut hud.flow.overlays;
        (o.options, o.cameras, o.views) = (career.options, choices.0.0, 1);
        // What the session overlay reads: where the player is, its money.
        if let Some(p) = r.race.racers.get(r.you) {
            o.world.player = p.board.pos.to_array();
        }
        o.world.money = career.money(you);
        // What the rewards' list reads: the Reward interface's prize and
        // medal, the rewards' log.
        o.reward_log = career.reward_log(you);
        // What the audio options read: the character's radio mode and
        // whether it has a playlist.
        let (mode, list) = career.character_radio(you);
        (o.radio_mode, o.playlist) = (mode, list != 0);
        // What the radio reads (while the audio options, under it, are up):
        // the character's songs, its money, the songs offered and the one
        // playing.
        if o.showing(ssx3_hud::overlay::AUDIO_STATE) {
            let record = career.room_record(you);
            o.radio.character = you as u8;
            (o.radio.owned, o.radio.playlist, o.radio.money) = (record.songs_owned, record.songs, career.money(you));
            o.radio.mode = o.info.mode;
        }
        if let Some(m) = music.as_deref() {
            if o.radio.songs.is_empty() {
                o.radio.songs = m.radio_songs();
            }
            o.radio.playing = m.current_song().unwrap_or(usize::MAX);
        }
        o.audio_menu = career.audio_menu;
        // What the message center reads: the character's messages, taken
        // again whenever it isn't up.
        if !o.showing(0x22) {
            o.mailbox = career.mailbox(you);
        }
        // The section tick's event change, before the state step
        // (`gamemodule_tick`: the world's tick, `section_tick`, the game).
        if let Some(s) = stream.as_deref_mut() {
            for c in std::mem::take(&mut s.streaming.changes) {
                section_change(&mut hud.flow, c, &status, &mut calls);
            }
        }
        // The GameModule's tick taking the script manager's first request
        // (`0x230854`): kind 8 the challenge's start offered (29), 9 its
        // failure (`wscript_mission_query(…, 5, rider)`, then 30 unless up);
        // the rest of the tick skipped.
        if let Some(s) = scripts.as_deref_mut()
            && let Some(q) = s.scripts.missions.as_mut().and_then(|ms| ms.pop())
        {
            debug!("tick {}: the scripts ask {} of challenge {:#010X}", hud.ticks, q.kind, q.id);
            match q.kind {
                8 => {
                    hud.flow.overlays.open_challenge(0x1D, q.id);
                    hud.flow.request_taken();
                }
                9 => {
                    s.scripts.mission_fail(q.id, q.rider);
                    if !hud.flow.overlays.showing(0x1E) {
                        hud.flow.overlays.open_challenge(0x1E, q.id);
                    }
                    hud.flow.request_taken();
                }
                _ => {}
            }
        }
        // What the save screens see of the card.
        hud.flow.overlays.card = career.card_view(&hud.strings);
        // The game manager's ticks run since boot (the PDA's thermometer).
        hud.flow.overlays.ticks = game_ticks.0 as u32;
        hud.flow.tick_with(&ctx, &input, false, &status, &mut calls);
        if let Some(s) = stream.as_deref_mut() {
            s.streaming.side_done = hud.flow.side_done();
        }
        // The message center's changes kept in the career.
        if std::mem::take(&mut hud.flow.overlays.mail_changed) {
            let m = hud.flow.overlays.mailbox.clone();
            career.set_mailbox(&player_name, you, &m);
        }
        // A tool's (`SSX3_NIS=situation[:a,b,c]`): that situation played on
        // channel 0 as the race starts (state 4), its roles 0–2 cast with
        // racers a, b, c (default 0, 1, 2), to look at a cinematic the race
        // would reach only at its end. Never in a player's game.
        if hud.flow.state == 4 && state != 4 {
            crate::nis::tool_play(&mut calls);
        }
        if hud.flow.state != state {
            debug!("flow: state {state} to {} at tick {} (channel 0 {:?})", hud.flow.state, hud.ticks, calls.cine.nis.status(0));
        }
        // A tool's (`SSX3_MISSION=<id, hex>`): that big challenge's start
        // offered as the race starts, as its scripts' request would (the
        // queue's kind 8), to look at a mission without riding to it.
        // Never in a player's game.
        if hud.flow.state == 4 && state != 4
            && let Some(id) = std::env::var("SSX3_MISSION").ok().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
            && let Some(ms) = scripts.as_deref_mut().and_then(|s| s.scripts.missions.as_mut())
        {
            ms.queue.push_back(ssx3_script::world::mission::QueueEntry { id, kind: 8, rider: 0 });
        }
        // State 10's leave (`gamestate_start_leave`, `0x235740`): in World
        // Circuit the event marked started for the player
        // (`player_event_mark`, the record's `+0xACC`), which the
        // transport map's peaks read (`player_event_new`).
        if state != 10 && hud.flow.state == 10 {
            career.event_start(you);
        }
        // `challenges_start` (`0x308988`) there too: in free ride with
        // one player, every location's challenge records made missions,
        // with the character's big challenge words; the challenges put
        // away.
        if state == 10 && hud.flow.state != 10
            && let Some(s) = scripts.as_deref_mut()
        {
            let info = &hud.flow.overlays.info;
            let mission_mode = info.kind == ssx3_race::event::kind::FREE_RIDE && players == 1;
            let words = if mission_mode { career.big_challenge_words(&player_name, you) } else { Vec::new() };
            let progress = ssx3_script::world::mission::Progress { words, table: hud.missions.clone(), changed: false };
            s.scripts.start_missions(progress, mission_mode);
        }
        // State 1's leave (`gamestate_setup_leave`, `0x234628`) likewise,
        // whatever the kind: every mission destroyed (`wscript_lists_clear`
        // `0x308C60`), then `challenges_start`. So an event entered from
        // free ride (`section_enter_event`, state 1 with parameter 1) has
        // no missions and every challenge's objects put away (their start
        // beams, gates and flags), as the event loaded directly; a
        // transport back into free ride has them made again.
        sync_script_modes(&hud.flow.overlays.info, scripts.as_deref_mut());
        if state == 1 && hud.flow.state != 1
            && let Some(s) = scripts.as_deref_mut()
        {
            let info = &hud.flow.overlays.info;
            let mission_mode = info.kind == ssx3_race::event::kind::FREE_RIDE && players == 1;
            let words = if mission_mode { career.big_challenge_words(&player_name, you) } else { Vec::new() };
            let progress = ssx3_script::world::mission::Progress { words, table: hud.missions.clone(), changed: false };
            s.scripts.clear_missions();
            s.scripts.start_missions(progress, mission_mode);
        }
        if state == 10 && hud.flow.state != 10 && hud.flow.overlays.info.mode == 0 {
            let event = hud.flow.overlays.info.event_id;
            if let Some(done) = career.mark_event(&player_name, you, event) {
                hud.flow.overlays.career.events_done = done;
            }
        }
        // Then for the challenge kinds (5, 6) the handler's `+0x34`
        // (`gamemode_checkpoint`): a peak challenge's split at a station.
        // The rival challenge's intro the finish queued, marked shown
        // (`career_challenge_intro_set_shown` `0x146320`, with the event's
        // peak and whether it was a race).
        if calls.intro_queued {
            let info = &hud.flow.overlays.info;
            let code = usize::try_from(info.event_id).ok().and_then(|e| ssx3_hud::eventselect::EVENTS.get(e)).map_or("", |e| e.1);
            let peak = ssx3_rider::stats::event_peak(code) as i32;
            if let Some(flags) = career.set_challenge_intro_shown(&player_name, you, peak, info.kind == 0) {
                hud.flow.overlays.career.flags = flags;
            }
        }
        if state == 10 && hud.flow.state != 10 && matches!(hud.flow.overlays.info.kind, 5 | 6) {
            let event = hud.flow.overlays.info.event_id;
            if let Some(c) = r.challenge.as_mut()
                && let Some(split) = c.checkpoint(&mut r.race, event)
            {
                debug!("tick {}: the challenge's split at event {event}: {split:?}", hud.ticks);
            }
        }
        // The options it changed: kept, and the sound's levels set
        // (`options_set_*`).
        let word = hud.flow.overlays.options;
        if word != career.options {
            debug!("tick {}: the options word {word:#010X}", hud.ticks);
            career.options = word;
            mixer.0.apply_options(word, career.radio_mode);
        }
        // For key scripts (`SSX3_UI_KEYS`): the game's state and the top
        // overlay as they change, by tick.
        if (state, top) != (hud.flow.state, hud.flow.overlays.first_active()) {
            debug!("tick {}: state {}, overlay {:?}", hud.ticks, hud.flow.state, hud.flow.overlays.first_active());
        }
    }
    // The audio options' item, kept where the race's menu memory is
    // (`Career::audio_menu`).
    career.audio_menu = hud.flow.overlays.audio_menu;
    // The overlays' UI sounds (`OVUISound`).
    crate::audio::play_ui_sounds(&mut audio, &mixer, std::mem::take(&mut hud.flow.overlays.sounds));
    // And the front-end sounds they ask by number (`fe_sound`).
    crate::audio::play_fe_sounds(&mut audio, &mixer, std::mem::take(&mut hud.flow.overlays.fe_sounds));
    // And the PA's intro they ask (`pa_line_20c0`: the speech's cue
    // command 0, its checks there).
    for _ in 0..std::mem::take(&mut hud.flow.overlays.pa_intro) {
        if let Some(s) = speech.as_deref_mut() {
            s.cue_commands.push((0, false));
        }
    }
    // The async loader's reads (the map's picture): a `|` file of the map's
    // bigfile, its first image uploaded under the id the loader gave it;
    // the ids given back dropped.
    let (loads, frees) = (hud.flow.overlays.textures.take_loads(), hud.flow.overlays.textures.take_frees());
    for id in frees {
        hud.loaded.retain(|(k, _)| *k != id);
        hud.materials.retain(|(s, _)| *s != Source::Loaded(id));
    }
    for (id, name) in loads {
        let file = hud.bigfile.join(name.trim_start_matches('|'));
        match crate::ui::canvas::ssh_image(&mut images, &file) {
            Some(t) => hud.loaded.push((id, t)),
            None => warn!("the map: no picture {}", file.display()),
        }
    }
    for e in std::mem::take(&mut hud.flow.events) {
        if in_place(&e, &mut ride, hud, stream.as_deref_mut(), scripts.as_deref_mut(), (setup.as_deref_mut(), music.as_deref_mut()), (&args, &career), &mut commands, frame.frames()) {
            continue;
        }
        match e {
            // The race set up again (`0x230170`): the HUD's message 7 (the
            // big message off), the player's trick messages gone with its
            // rider, every rider placed on the progress bar, the race's
            // sounds restarted (`audio_race_restart`).
            ssx3_hud::flow::Event::Reset => {
                crate::ride::restart(&mut ride, scripts.as_deref_mut());
                // `gamemode_init_handler` clears the given-up flags.
                hud.flow.overlays.info.given_up = false;
                hud.hud.big = ssx3_hud::BIG_NONE;
                hud.hud.big_progress = 0.0;
                hud.hud.feed = ssx3_hud::Feed::default();
                if let Some(v) = hud.hud.second.as_mut() {
                    v.feed = ssx3_hud::Feed::default();
                }
                for k in 0..ride.race.racers.len() {
                    hud.hud.progress.place(k);
                }
                sounds.restart();
                sound_reset_rest(&mut mixer, world_sounds.as_deref_mut(), speech.as_deref_mut());
                hud.replay_events.push(ssx3_hud::flow::Event::Reset);
            }

            // The replay's: `crate::game_replay` after this tick (the race's
            // reset and the countdown's enter reset it too).
            ssx3_hud::flow::Event::Countdown => hud.replay_events.push(e),
            // The replay ended before what the flow did after asking for it
            // (`replay_race_end`, then state 13: the loop's return frame
            // restored, then the race reset and the state entered).
            ssx3_hud::flow::Event::ReplayEnd => crate::game_replay::race_end(replay.as_deref_mut(), &mut ride, scripts.as_deref_mut(), hud, music.as_deref_mut(), &mut career),
            ssx3_hud::flow::Event::ReplayStart | ssx3_hud::flow::Event::ReplayLoop | ssx3_hud::flow::Event::ReplayStop | ssx3_hud::flow::Event::ReplayButtons => hud.replay_events.push(e),
            // The race's save screens' work: a replay saved by the replay
            // (`crate::game_replay`), the rest on the card at once.
            ssx3_hud::flow::Event::Card(job @ ssx3_hud::memcard::Job::Save { bind: ssx3_hud::memcard::Bind::Replay, .. }) => hud.replay_events.push(ssx3_hud::flow::Event::Card(job)),
            ssx3_hud::flow::Event::Card(job) => career.card_job(&hud.strings, &job),
            // In World Circuit each record's points told to
            // `msg_aggression`.
            ssx3_hud::flow::Event::Decay => {
                let told = ride.race.decay_rivalries();
                // (In a race of the `online` mod its rivalries are a new
                // career's: the career's side decays apart, as first
                // stepped.)
                if hud.flow.overlays.info.mode == 0 && !replaying && !ride.online {
                    let you = ride.race.racers.first().map_or(0, |r| r.board.character);
                    career.aggression_messages(&player_name, you, &told, &mut || clock.draw());
                }
                if ride.online && !replaying && resim.is_none() {
                    let told = crate::mods::online_race::online_decay(&mut ride, &career);
                    if hud.flow.overlays.info.mode == 0 {
                        let you = ride.race.racers.get(ride.you).map_or(0, |r| r.board.character);
                        let name = hud.flow.overlays.info.slot_name(&hud.strings, ride.you);
                        career.aggression_messages(&name, you, &told, &mut || clock.draw());
                    }
                }
            }
            // Leaving the race (`race_leave`): the race taken down and the
            // front end entered again through PreFELoad and FELoad
            // (`crate::ui::loadscreen`, `crate::mode`, `crate::ui::frontend`).
            // The save dialog's Yes: the profile written to the card.
            ssx3_hud::flow::Event::Save => career.write_card(),
            // `cam_ctrl_choose`: the player's chosen camera, which the chase
            // controller takes at once (`crate::ride::step_camera`).
            ssx3_hud::flow::Event::Camera(player, id) => choices.0.0[player.min(1)] = id,
            // `race_leave(…, 0)`: PreFELoad the next mode, the race left
            // once its may-leave lets it go (`crate::mode::RaceLeave`).
            ssx3_hud::flow::Event::Leave => crate::mode::RaceLeave::ask(&mut commands, crate::ui::loadscreen::Loading::to_front_end),
            // The lodge overlay's Yes: the front end resumes at the lodge
            // (gp−0x172C = 39, which FELoad and `femodule_first_state` read).
            ssx3_hud::flow::Event::Lodge => {
                commands.insert_resource(crate::ui::frontend::Resume::LODGE);
                crate::mode::RaceLeave::ask(&mut commands, crate::ui::loadscreen::Loading::into_lodge);
            }
            // The map's choice (Next Event): written into NewRace
            // (`Setup::choose`), and the race left for that one
            // (`race_leave(…, 1)`): PreGameLoad, cGameLoadScreen and the
            // GameModule again (`crate::ui::loadscreen`).
            ssx3_hud::flow::Event::NextEvent(c) => {
                set_up_next(&args, &mut setup, &mut commands, false, |fe| fe.choose(c));
                // `race_leave(…, 1)`: the race left once its may-leave lets
                // it go (`crate::mode::RaceLeave`).
                crate::mode::RaceLeave::ask(&mut commands, crate::ui::loadscreen::Loading::to_race);
            }
            // `rider_mark_dnf` (`0x1253D0`): the player's rider not finished
            // yet marked DNF (its `+0x480`).
            ssx3_hud::flow::Event::GiveUp => {
                if let Some(r) = ride.race.racers.first_mut().filter(|r| r.finished.is_none()) {
                    r.dnf = true;
                    // And the slot's given-up flag (`0x5360D0`).
                    hud.flow.overlays.info.given_up = true;
                }
            }
            // State 15: the player at the kind-2 start the Mission interface
            // names (`+0x10`: 1 the transport's spot, or a session point),
            // at rest, in free ride: a race's riders (its AI, its heats, a
            // trick event's handler) put away first, as free ride's start
            // sequence does (`crate::ride::put_away_event`), and NewRace's
            // kind and type free ride's for a later load.
            ssx3_hud::flow::Event::Teleport => {
                if crate::ride::put_away_event(&mut ride, &mut commands)
                    && let Some(s) = setup.as_deref_mut()
                {
                    let mut fe = front_setup(&args, Some(&*s));
                    (fe.kind, fe.event_type) = (4, 12);
                    s.frontend = Some(fe);
                }
                {
                    if let Some((point, dir)) = ride.race.course.spot(hud.flow.overlays.mission_start) {
                        debug!("state 15: the player at kind-2 start {} ({point:?}, facing {dir:?})", hud.flow.overlays.mission_start);
                        let r = &mut *ride;
                        r.race.reset_to_start(&r.world, 0, point, dir);
                        hud.hud.progress.place(0);
                        let target = crate::ride::camera_target(r, 0);
                        if let Some(c) = r.camera.as_mut() {
                            c.restart(&target);
                            r.cam_prev = (c.view, c.look);
                        }
                    }
                }
            }
            // The transport to another event without the world's stream
            // index (the stream there takes it in place, `in_place`): the
            // event loaded afresh, free ride on its course, arriving at its
            // spot.
            ssx3_hud::flow::Event::StreamEvent(event) => {
                let (kind, ty) = (hud.flow.overlays.info.kind, hud.flow.overlays.info.event_type);
                leave_for(&args, &mut setup, &mut commands, &mut next, true, |fe| (fe.event, fe.kind, fe.event_type) = (event, kind, ty));
            }
            // World Circuit's retry: its AI riders made anew.
            ssx3_hud::flow::Event::AiAnew => crate::ride::ai_anew(&mut ride, &args, &career),
            // The event change's others (`in_place`); none without a ride
            // to change.
            ssx3_hud::flow::Event::EventReady(_) | ssx3_hud::flow::Event::StreamArrival | ssx3_hud::flow::Event::StreamStart | ssx3_hud::flow::Event::OtherViewOff | ssx3_hud::flow::Event::LoadEvent | ssx3_hud::flow::Event::ScriptsReset | ssx3_hud::flow::Event::SkyStart | ssx3_hud::flow::Event::RidersHide | ssx3_hud::flow::Event::RidersDelete | ssx3_hud::flow::Event::RidersSetupStep | ssx3_hud::flow::Event::ActorsMake | ssx3_hud::flow::Event::ActorsOn | ssx3_hud::flow::Event::ActorsOff | ssx3_hud::flow::Event::SidePlace | ssx3_hud::flow::Event::PlayerRestart | ssx3_hud::flow::Event::RidersRestart => {}
            // The transport's calls on the music (`music_set_next_event`,
            // `music_game_event(20, 1)`), made in its next tick.
            ssx3_hud::flow::Event::MusicNextEvent(event) => {
                if let Some(m) = music.as_deref_mut() {
                    let current = u8::try_from(hud.flow.overlays.info.event_id).unwrap_or(23);
                    m.calls.push(crate::audio::race_music::MusicCall::NextEvent { event, current });
                }
            }
            ssx3_hud::flow::Event::MusicToMountain => {
                if let Some(m) = music.as_deref_mut() {
                    m.calls.push(crate::audio::race_music::MusicCall::ToMountain { riders: ride.race.racers.len() });
                }
                // Its loops' stops: the zone loop over gp−0x45D0's 5.03 s,
                // rider 0's tumble loops and the trick loop.
                if let Some(w) = world_sounds.as_deref_mut() {
                    w.zone_stop(crate::audio::world_sound::ZONE_FADE);
                }
                sounds.departure_stops();
            }
            // Into the event raced from its start volume
            // (`section_enter_event`) when it couldn't be set up in place
            // (above): its race loaded (state 10, then 1 with parameter 1,
            // as a World Circuit event's load goes).
            // Taken before the state step.
            ssx3_hud::flow::Event::RunBests { .. } => {}
            ssx3_hud::flow::Event::EnterEvent { kind, event_type } => leave_for(&args, &mut setup, &mut commands, &mut next, false, |fe| (fe.kind, fe.event_type) = (kind, event_type)),
            // The finish's leave: the chase camera on the chosen at once.
            ssx3_hud::flow::Event::CameraRecreate => {
                let target = crate::ride::camera_target(&ride, 0);
                if let Some(c) = ride.camera.as_mut() {
                    c.recreate(&target);
                }
            }
            // Each rider slot's character's (the human players').
            ssx3_hud::flow::Event::CareerNewClear => {
                for r in ride.race.racers.iter().filter(|r| r.board.human) {
                    career.clear_career_new(r.board.character);
                }
            }
            ssx3_hud::flow::Event::SoundReset => {
                sounds.race_sound_reset();
                sound_reset_rest(&mut mixer, world_sounds.as_deref_mut(), speech.as_deref_mut());
            }
            // The back country's first start: the sound object's DJ marks,
            // and `pktrans` (`music_start_side`) then `music_pause`.
            ssx3_hud::flow::Event::BackCountryIntro => {
                if let Some(m) = music.as_deref_mut() {
                    m.calls.push(crate::audio::race_music::MusicCall::BackCountryIntro);
                }
            }
            ssx3_hud::flow::Event::MusicStartSide => {
                if let Some(m) = music.as_deref_mut() {
                    m.calls.push(crate::audio::race_music::MusicCall::StartSide);
                }
            }
            ssx3_hud::flow::Event::MusicStartEnter => {
                if let Some(m) = music.as_deref_mut() {
                    m.calls.push(crate::audio::race_music::MusicCall::StartEnter);
                }
            }
            // The challenge's screen before the run chosen: the music's
            // `music_session_start` (and its DJ part after it).
            // A Big Challenge's overlays chose: the script manager's result
            // and its challenge (`0x30B268`–`0x30B480`), which its next
            // tick's `challenge_end` acts on.
            // Overlays 29 and 30's start or retry (`ov_bc_start_event`
            // `0x1F75E8`, `ov_bc_fail_event` `0x1F7848`) also begin the
            // challenge's music (`music_challenge_begin` `0x29D3F8`).
            // `wscript_mission_abort` (`0x30B520`).
            ssx3_hud::flow::Event::MissionAbort => {
                if let Some(ms) = scripts.as_deref_mut().and_then(|s| s.scripts.missions.as_mut()) {
                    ms.stop_all();
                }
            }
            ssx3_hud::flow::Event::Mission(result, id) => {
                if let Some(ms) = scripts.as_deref_mut().and_then(|s| s.scripts.missions.as_mut()) {
                    ms.choose(result, Some(id));
                }
                if matches!(result, 1 | 2)
                    && let Some(m) = music.as_deref_mut()
                {
                    m.calls.push(crate::audio::race_music::MusicCall::ChallengeBegin);
                }
            }
            // A peak challenge restarted (`ov_yesno_event`): NewRace's
            // event its back country's (14 for types 6 and 9, 15 for 7 and
            // 10, 16 for 8 and 11), kind and type kept, and the race left
            // for it (`race_leave(…, 1)`).
            ssx3_hud::flow::Event::PeakRestart => leave_for(&args, &mut setup, &mut commands, &mut next, false, |fe| {
                fe.event = match fe.event_type {
                    6 | 9 => 14,
                    7 | 10 => 15,
                    _ => 16,
                };
            }),
            ssx3_hud::flow::Event::MusicSessionStart => {
                if let Some(m) = music.as_deref_mut() {
                    m.calls.push(crate::audio::race_music::MusicCall::SessionStart);
                }
            }
            // The rewards' list seen: `reward_event_start` (`0x158EA0`).
            ssx3_hud::flow::Event::RewardsSeen => {
                let you = ride.race.racers.get(ride.you).map_or(4, |r| r.board.character);
                career.event_start(you);
            }
            // The audio options' mode: kept for the character (`0x158868`)
            // and given the sound object (`music_set_radio_mode`), the mix's
            // DJ by it.
            ssx3_hud::flow::Event::RadioMode(m) => {
                let you = ride.race.racers.get(ride.you).map_or(4, |r| r.board.character);
                career.set_character_radio(&player_name, you, m);
                career.radio_mode = m;
                let list = career.character_radio(you).1;
                if let Some(mu) = music.as_deref_mut() {
                    mu.set_radio_mode(m, list, career.options >> 17 & 1 != 0, &mut || clock.draw(), &mixer);
                }
                mixer.0.apply_options(career.options, m);
            }
            // The radio's Back: the character's masks kept (`0x1588B8`,
            // `0x158890`), the playlist given the music
            // (`music_set_custom_playlist` `0x28BFF8`).
            ssx3_hud::flow::Event::Songs { character, owned, playlist } => {
                career.set_songs(&player_name, usize::from(character), owned, playlist);
                if let Some(mu) = music.as_deref_mut() {
                    mu.set_custom_playlist(playlist, &mut || clock.draw(), &mixer);
                }
            }
            // The profile save's name, the slot's (`newplayer_set_slot_name`).
            ssx3_hud::flow::Event::SlotName => {
                if let Some(name) = hud.flow.overlays.named.take() {
                    career.slot_name = Some(name);
                }
            }
            // The radio's Square on an owned song: it plays.
            ssx3_hud::flow::Event::PlaySong(song) => {
                if let Some(mu) = music.as_deref_mut() {
                    mu.play_chosen(song, &mut || clock.draw(), &mixer);
                }
            }
            // `music_next_song` (`0x28F808`): its `+0x5828` set when it
            // changed the song, which the next resume reads.
            ssx3_hud::flow::Event::NextSong => {
                if let Some(m) = music.as_deref_mut()
                    && m.next_song(&timers, &mut || clock.draw(), &mixer)
                {
                    frame.set_next_song();
                }
            }
        }
    }
    hud.hud.hide = hud.flow.overlays.hide;
    // The songs started (message 5), "Press X to skip"'s test (the
    // game-state word's bit 3: no state pushed), and the screen window the
    // song box's draw reads (the screen mode's and the letterbox's,
    // `crate::render::screen`), and a movie playing (the script engine's `+0x504`,
    // its video player's playing).
    if let Some(mut m) = music {
        for song in std::mem::take(&mut m.song_starts) {
            hud.hud.song_started(song);
        }
    }
    // A message added since (`msgcenter_add`'s message 8 to the HUD): the
    // mail flash.
    let added = ssx3_hud::mail::added();
    if added != hud.mail_seen {
        hud.mail_seen = added;
        hud.hud.mail_flash(true);
    }
    hud.hud.skippable = hud.flow.overlays.game_states.last().is_none_or(|&k| !holds_scripts(k)) && ride.cine.nis.skip_prompt();
    let window = crate::render::screen::window_now(career.options, Some(&*ride), nis_movie.as_deref());
    hud.hud.window_height = window.height;
    hud.hud.window_top = window.top;
    hud.hud.movie = nis_movie.as_ref().is_some_and(|m| m.playing());
    let paused = hud.flow.overlays.paused();
    let race = &ride.race;
    // Split screen: the second player's view (`crate::views`).
    let two = ride.second.is_some() && race.racers.len() > 1;
    if two && hud.hud.second.is_none() {
        hud.hud.second = Some(ssx3_hud::SecondView::default());
    }
    hud.hud.views = crate::views::count(&ride);
    hud.hud.you = ride.you;
    // GO (message 6 to the HUD, `gamestate_countdown_tick` at 0).
    if started && !paused {
        hud.hud.go();
    }
    let points = points_now(&ride, &hud.flow.overlays.info.characters);
    let (mut r, p) = race_now(&ride.race, ride.you, hud.flow.overlays.info.event_type, points, challenge_goal(&ride));
    r.paused = paused;
    r.challenge.clone_from(&hud.mission_hud);
    // The HUD option (bits 30–31 of the options word).
    hud.hud.option = career.options >> 30;
    // `profile_hint_seen` with 1 and 2: your character's events started
    // against the masks at `0x45A3E4` (the second view's rider has no
    // profile in the port: `Hud::update_second` takes it as unseen).
    let you = ride.race.racers.get(ride.you).map_or(4, |r| r.board.character);
    hud.hud.hints_seen = career.events_done(you) & (0x0018_924C | 0x0021_A490) != 0;
    hud.hud.update(&r, &p);
    if two {
        hud.hud.update_second(&player_now(&ride.race, 1, None));
    }
    hud.hud.update_song(&hud.assets, &r);
}

/// The script engine's tick (`scriptengine_tick`), after the state step
/// and the replay's tick in `gamemodule_tick`, before the world's groups.
#[allow(clippy::too_many_arguments)]
pub fn engine(
    ride: Option<ResMut<crate::ride::Ride>>,
    hud: Option<ResMut<GameHud>>,
    mut scripts: Option<ResMut<crate::world::WorldScripts>>,
    mut sounds: ResMut<crate::audio::ride_sound::RideSounds>,
    mut clock: ResMut<crate::rand_clock::RandClock>,
    mut audio: crate::audio::Audio,
    mixer: Res<crate::audio::Mixer>,
    mut music: Option<ResMut<crate::audio::race_music::RaceMusic>>,
    mut speech: Option<ResMut<crate::audio::speech::RaceSpeech>>,
    replay: Option<Res<crate::game_replay::GameReplay>>,
    frame: Res<crate::audio::AudioFrame>,
    mut check: Local<crate::audio::ClockCheck>,
) {
    let replaying = replay.as_ref().is_some_and(|r| r.replay.playing());
    let (Some(mut ride), Some(mut hud)) = (ride, hud) else { return };
    let hud = &mut *hud;
    let pressed = [false, std::mem::take(&mut hud.nis_skip)];
    // The sounds' clock: the cue voices' tick, held while every voice is
    // (`voices_pause_all`).
    ride.cine.nis.cue_clock.tick(frame.voices_held());
    // The script engine's tick (`scriptengine_tick`, after the state step
    // in `gamemodule_tick`), unless the game-state word holds it (flag 8:
    // any kind pushed, the screen before the race and the pause among
    // them); `NISSkip` is Cross pressed.
    {
        let r = &mut *ride;
        // The view's transition and the letterbox, group 3 of the world's
        // step, held only by flag 4.
        if hud.flow.overlays.game_states.last().is_none_or(|&k| !holds_group3(k)) {
            r.cine.nis.screen_tick();
        }
        let scripts_ran = hud.flow.overlays.game_states.last().is_none_or(|&k| !holds_scripts(k));
        if scripts_ran {
            let starts = crate::nis::starts(&r.race);
            let now = crate::nis::now(r);
            let marks = r.cine.marks.clone();
            let rows = r.cine.rows.clone();
            let transp = r.cine.transp.clone();
            let places = ssx3_race::nis::WorldPlaces { marks: &marks, rows: &rows, world: &r.world, starts: &starts, now: &now, transp: &transp, cast: r.cine.nis.cast };
            r.cine.nis.tick(&r.cine.lib, &r.cine.roles, &mut clock.0, pressed[1], &places);
            // The end of `scriptengine_tick`: while one plays, with the
            // `hud` state found (a resident from the race's load, so
            // always), the loading text's bit 1 as the player is frozen
            // (`nis_player_frozen`).
            if let Some(ch) = r.cine.nis.playing() {
                if r.cine.nis.frozen(ch) {
                    hud.flow.loadtext.show(1);
                } else {
                    hud.flow.loadtext.hide(1);
                }
            }
            // The cast riders' side of the step (their objects' begin and
            // tick): the riders' list (`+0x28`), the actors off after
            // the racers, which a script binds and acts as any rider
            // (neither ticked nor drawn).
            let characters = r.race.characters();
            let before: Vec<_> = r.cine.acting.iter().map(|a| a.as_ref().map(|x| (x.script, x.object))).collect();
            crate::nis::actors_step(&mut r.cine, &characters, &places);
            // A racer whose object ended goes back where `rider_restart`
            // puts it (`rider_object_restart` `0x123B48`): its grid slot in
            // a race, the event's path start riding off in free ride (the
            // lodge's arrival, `lodge_arr3`, casts the player in role 3:
            // after it, the point before the lodge); a human's camera with
            // it (`rider_place`).
            for k in 0..r.cine.acting.len().min(r.race.racers.len()) {
                if before.get(k).copied().flatten().is_some() && r.cine.acting[k].is_none() {
                    r.race.restart_rider(&r.world, k);
                    if let Some(p) = r.prev.get_mut(k) {
                        p.clone_from(&r.race.racers[k].board);
                    }
                    if k == r.you {
                        let target = crate::ride::camera_target(r, k);
                        if let Some(c) = r.camera.as_mut() {
                            c.restart(&target);
                            r.cam_prev = (c.view, c.look);
                        }
                    }
                }
            }
            // A rider's machine resets as it begins acting
            // (`rider_reset_for_run`) and as it stops (`rider_restart`).
            for k in 0..r.cine.acting.len() {
                let now = r.cine.acting[k].as_ref().map(|x| (x.script, x.object));
                if now != before.get(k).copied().flatten() {
                    crate::ride::machine_reset(r, k);
                }
            }
            // A rider whose object ended stops its script voices, no fade
            // (`rider_object_restart` `0x123B48`: each of `+0xB08`–`+0xB14`
            // ≥ 0 stopped, `0x2AD318(0, …, 1)`, and set to −1; its call on
            // `+0xAC8`, a line spoken, is `0x2A18F8`, which does nothing); a
            // rider begun acting lets them go (`rider_reset_for_run`).
            for (k, a) in r.cine.acting.iter().enumerate() {
                let now = a.as_ref().map(|x| (x.script, x.object));
                let was = before.get(k).copied().flatten();
                if was.is_some() && was != now {
                    sounds.actor_keep(k, &[]);
                }
                if now.is_some() && was != now {
                    sounds.actor_begin(k);
                }
            }
        }
        // The engine's outputs; then, as its tick goes on past the
        // sequences, the video player and the camera blocks, the cue list's
        // (`cues_tick`) and what that gives.
        for pass in 0..2 {
            if pass == 1 {
                if !scripts_ran {
                    break;
                }
                let starts = crate::nis::starts(&r.race);
                let now = crate::nis::now(r);
                let marks = r.cine.marks.clone();
                let rows = r.cine.rows.clone();
                let transp = r.cine.transp.clone();
                let places = ssx3_race::nis::WorldPlaces { marks: &marks, rows: &rows, world: &r.world, starts: &starts, now: &now, transp: &transp, cast: r.cine.nis.cast };
                // Whether a cue voice plays, from the sounds' clock
                // (`Nis::cue_clock`); whether speech channel 0 is free,
                // from the speech's model of it, but in a race of the
                // `online` mod, where each machine's speech is its own
                // player's: free (no cinematic on the disc asks).
                if crate::audio::clock_check_on() {
                    for (k, v) in r.cine.cue_voices.iter().enumerate() {
                        check.note(&format!("cue voice {k}"), r.race.tick, r.cine.nis.cue_clock.playing(k), v.as_ref().is_some_and(crate::audio::Voice::playing));
                    }
                }
                let free = r.online || speech.as_deref().is_none_or(crate::audio::speech::RaceSpeech::channel_idle);
                r.cine.nis.cues_tick(free, &r.cine.lib, &r.cine.roles, &mut clock.0, &places);
            }
            for o in std::mem::take(&mut r.cine.nis.out) {
                match o {
                    // The HUD's messages 0 and 1.
                    ssx3_race::nis::Output::Hud(show) => hud.hud.hidden = !show,
                    // A cue list's handler in the race's location's scripts.
                    ssx3_race::nis::Output::Handler(h) => {
                        if let Some(s) = scripts.as_deref_mut() {
                            let location = r.location;
                            s.scripts.with_rand(&mut r.race.rand, |sc| sc.fire_hash_in(location, h));
                        }
                    }
                    // The last script camera gone: the chase controller again.
                    ssx3_race::nis::Output::ChaseBack => {
                        let target = crate::ride::camera_target(r, 0);
                        if let Some(c) = r.camera.as_mut() {
                            c.restart(&target);
                            r.cam_prev = (c.view, c.look);
                        }
                    }
                    // A cue list's music event (`music_game_event(kind, 0)`).
                    ssx3_race::nis::Output::Music(kind) => {
                        if let Some(m) = music.as_deref_mut() {
                            m.calls.push(crate::audio::race_music::MusicCall::GameEvent(kind as i32));
                        }
                    }
                    // A cue list's audio command (`cue_speech`, the speech's;
                    // command 0's song the music's).
                    ssx3_race::nis::Output::Audio(command) => {
                        if let Some(s) = speech.as_deref_mut() {
                            s.cue_commands.push((command, replaying));
                        }
                        if let (0, Some(m)) = (command, music.as_deref_mut()) {
                            m.calls.push(crate::audio::race_music::MusicCall::CueSpeechSong);
                        }
                    }
                    // A cue list's sound on its script's bank (`cues_keys`:
                    // the mix's category 4, no place).
                    ssx3_race::nis::Output::CueSound { voice, script, slot, volume } => {
                        let bank = r.cine.sound_banks.get(&script).copied();
                        let started = bank.and_then(|bank| audio.play_unplaced(bank, slot as usize, &mixer, ssx3_audio::mix::cat::CHARACTER, -1, volume, 1.0));
                        if let Some(v) = r.cine.cue_voices.get_mut(voice) {
                            *v = started;
                        }
                        // Its length on the sounds' clock, stepped again
                        // or not, heard or not.
                        let length = bank.map(|bank| audio.length(bank, slot as usize)).unwrap_or_default();
                        r.cine.nis.cue_started(voice, &length);
                    }
                    // A cast rider's sounds (`rider_anim_sounds`), for the
                // racer the object drives.
                ssx3_race::nis::Output::ActorSound { script, object, voice, slot, volume } => {
                    let racer = r.cine.acting.iter().position(|a| a.as_ref().is_some_and(|x| (x.script, x.object) == (script, object)));
                    if let (Some(k), Some(&bank)) = (racer, r.cine.sound_banks.get(&script)) {
                        sounds.actor_sound(&mut audio, k, voice, bank, slot, volume);
                    }
                }
                // A cast rider's script line (`rider_script_sounds`), the
                // speech's: about the rider in the key's role.
                ssx3_race::nis::Output::ActorLine { script, object, line, role } => {
                    let racer = r.cine.acting.iter().position(|a| a.as_ref().is_some_and(|x| (x.script, x.object) == (script, object)));
                    if let (Some(k), Some(s)) = (racer, speech.as_deref_mut()) {
                        let about = if role == 0 { None } else { r.cine.nis.cast(usize::from(role) - 1) };
                        s.script_lines.push((k, line, about, replaying));
                    }
                }
                ssx3_race::nis::Output::ActorKeep { script, object, keep } => {
                    if let Some(k) = r.cine.acting.iter().position(|a| a.as_ref().is_some_and(|x| (x.script, x.object) == (script, object))) {
                        sounds.actor_keep(k, &keep);
                    }
                }
                ssx3_race::nis::Output::CueStop(voice) => {
                        if let Some(v) = r.cine.cue_voices.get_mut(voice).and_then(Option::take) {
                            v.stop_over(0.0);
                        }
                    }
                    // The music's cue as a movie is dropped (`music_cue`).
                    ssx3_race::nis::Output::MusicCue(n) => {
                        if let Some(m) = music.as_deref_mut() {
                            m.calls.push(crate::audio::race_music::MusicCall::Cue(n));
                        }
                    }
                    // The video player's: played by `crate::nis::movie_tick`,
                    // its game-state kind 10 pushed while it plays.
                    ssx3_race::nis::Output::Movie(call) => {
                        match call {
                            ssx3_race::nis::MovieCall::Play => hud.flow.overlays.game_states.push(MOVIE_STATE),
                            ssx3_race::nis::MovieCall::Close { played: true } => {
                                if let Some(k) = hud.flow.overlays.game_states.iter().rposition(|&k| k == MOVIE_STATE) {
                                    hud.flow.overlays.game_states.remove(k);
                                }
                            }
                            _ => {}
                        }
                        r.cine.movie_calls.push(call);
                    }
                }
            }
        }
        // gp+0xA84 while one plays: the effects' next step (the riders'
        // tick) takes the event's location for the WorldPainter.
        r.race.nis_location = r.cine.nis.playing.then_some(r.location);
        // Under the script controller the camera takes the cinematic's
        // cameras, with the WorldPainter of gp+0x788; a cut isn't drawn
        // between two places.
        r.cine.nis.cams_tick(&mut || clock.draw());
        let views = r.cine.nis.views(&|k| crate::nis::subject(r, k));
        if let (false, Some(c)) = (views.is_empty(), r.camera.as_mut()) {
            let cut = !c.scripted() || r.cine.nis.cuts != r.cine.cuts_seen;
            r.cam_prev = (c.view, c.look);
            c.script_step(&views, r.painters.get(&r.race.painter.location));
            if cut {
                r.cam_prev = (c.view, c.look);
            }
        }
        r.cine.cuts_seen = r.cine.nis.cuts;
    }
}

/// What the riders' step posted, after it (`riders_tick` in the world's
/// step of `gamemodule_tick`): each rider's result submitted as it finishes
/// (`rider_finish`, `rider_result_submit`, `score_submit`), the results
/// taken, what the scripts' natives asked (the start volumes, the
/// collectables, the streaming zones), the missions' outputs, and the
/// trick messages' slots (`trick_tick`'s end). The state step reads them on
/// the next tick, before the world, as the game's does.
#[allow(clippy::too_many_arguments)]
pub fn race_posts(
    ride: Option<ResMut<crate::ride::Ride>>,
    hud: Option<ResMut<GameHud>>,
    mut scripts: Option<ResMut<crate::world::WorldScripts>>,
    mut clock: ResMut<crate::rand_clock::RandClock>,
    mut audio: crate::audio::Audio,
    mixer: Res<crate::audio::Mixer>,
    mut music: Option<ResMut<crate::audio::race_music::RaceMusic>>,
    mut career: ResMut<crate::save::Career>,
    mut stream: Option<ResMut<crate::world::stream::WorldStream>>,
    timers: ResMut<crate::audio::SoundTimers>,
    replay: Option<Res<crate::game_replay::GameReplay>>,
    online_gate: Option<Res<crate::mods::online::StartGate>>,
    resim: Option<Res<crate::mods::online_race::Resim>>,
) {
    let replaying = replay.as_ref().is_some_and(|r| r.replay.playing());
    let (Some(mut ride), Some(mut hud)) = (ride, hud) else { return };
    // A race of the `online` mod's tick stepped again (a rollback): the
    // career was paid as the tick was first stepped.
    let again = resim.is_some();
    let hud = &mut *hud;
    // In a race of the `online` mod, this machine's player's slot: its run
    // is the profile's (0), the other players' the second's (1).
    let online_slot = online_gate.as_ref().filter(|g| g.race).map(|g| g.slot);
    // The countdown's end (the riders' manager's count at 0), which the
    // next tick's state 3 reads.
    hud.started |= ride.last.started;
    // A trick event's results as each rider finishes (`score_results`,
    // the handler's `+0x44`, from `rider_result_submit` before the run's
    // submission): its score (`trick+0x198`) or its DNF; once the race is
    // over the heat decided.
    let race = &ride.race;
    let over = race.results().is_some();
    let dnf = race.racers.first().is_some_and(|r| r.dnf);
    let finished = if replaying { Vec::new() } else { ride.last.finished.clone() };
    let riding: Vec<bool> = race.racers.iter().map(|r| r.finished.is_none()).collect();
    let scores: Vec<(i32, bool)> = race.racers.iter().map(|r| (r.tricks.score, r.dnf)).collect();
    // What a rider still on the course would be given in the final
    // (`rider_projected_score`): its score, the course's length and its
    // distance left.
    let projected: Vec<i32> = race.racers.iter().map(|r| ssx3_race::event::projected_score(r.tricks.score, r.length, r.tracking.left)).collect();
    let mut trick_results = Vec::new();
    let mut meter = None;
    let you = ride.race.racers.get(ride.you).map_or(4, |r| r.board.character);
    let player_name = hud.flow.overlays.info.slot_name(&hud.strings, 0);
    // `aggression_tally`'s `msg_aggression` (the setup's mode 0, World
    // Circuit; not while a replay plays back, nor in a race of the `online`
    // mod, whose rivalries are a new career's).
    if hud.flow.overlays.info.mode == 0 && !replaying && !ride.online {
        career.aggression_messages(&player_name, you, &ride.last.aggression, &mut || clock.draw());
    }
    // In a race of the `online` mod the race's rivalries are a new
    // career's (every machine's alike), so the career's side is kept apart
    // (`docs/online.md`, *The rivals' messages*): this machine's player
    // (`Ride::you`, the game's player 1) tallies its knocks on its own
    // career's rivalries as `aggression_tally` does, and is told
    // `msg_aggression` as the game tells player 1; a knock on another
    // player's rider is told the same way (the game's rule is by
    // character, whoever rides it) but not kept.
    if ride.online && !replaying && !again {
        let told = crate::mods::online_race::online_tallies(&mut ride, &career);
        if hud.flow.overlays.info.mode == 0 && !told.is_empty() {
            let name = hud.flow.overlays.info.slot_name(&hud.strings, ride.you);
            info!("online: rivalries told {told:?} (racer {}'s knocks)", ride.you);
            career.aggression_messages(&name, you, &told, &mut || clock.draw());
        }
    }
    if let Some(t) = &mut ride.trick {
        for &k in &finished {
            let (score, dnf) = scores[k];
            // World Circuit's freestyle difficulty drifts by `k`'s place.
            let drift = t.event.result(k, score, dnf, over, &riding, |j| projected[j]);
            career.drift(&player_name, you, 0, drift);
            trick_results.push((k, t.event.results[k]));
            // Once the race is over every path of `score_results` ends
            // (`0x239730`) by setting the first human player's meter
            // (`+0x40` → `+0x18` → `Rider+0x2F8`) by the place of the first
            // slot with a profile (`newplayer_nth_used_slot(…, 0)`, yours):
            // 0.7 first (gp−0x5164), 0.35 second (gp−0x5160), else empty.
            if over && let Some(place) = t.event.reward_place {
                meter = Some(match place {
                    0 => 0.7,
                    1 => 0.35,
                    _ => 0.0,
                });
            }
            // `rider_result_submit` once the event is done (`+0x9C`):
            // `score_event_finished` for a rider with a profile (yours, slot
            // 0), in World Circuit outside free ride.
            if k == 0 && t.event.done && t.event.mode == 0 {
                let medal = career.event_finished(&player_name, you, t.event.event as u8, t.event.event_type, t.event.places[0], t.event.results[0], &mut || clock.draw());
                hud.flow.overlays.info.medal = medal;
                if let Some(c) = career.map_career(you) {
                    hud.flow.overlays.career = c;
                }
            }
        }
        let info = &mut hud.flow.overlays.info;
        trick_info(info, &t.event);
        info.player_out = dnf;
    }
    if let Some(m) = meter
        && let Some(r) = ride.race.racers.iter_mut().find(|r| matches!(r.control, ssx3_race::race::Control::Player))
    {
        r.tricks.meter = m;
    }
    // A challenge's results (`crate::challenge`), then, the event done
    // (`+0x9C`), `score_event_finished` with NewRace's event as the run
    // ended (`0x52FFF0`: where a peak challenge finished), the handler's
    // place and result (the medal, the prize: `crate::save`).
    let r = &mut *ride;
    if let Some(c) = &mut r.challenge
        && c.take_results(&r.race, r.last.finished.contains(&0), r.race.results().is_some(), &projected)
    {
        let race = &r.race;
        let e = &c.event;
        let name = hud.flow.overlays.info.slot_name(&hud.strings, 0);
        let event = u8::try_from(hud.flow.overlays.info.event_id).unwrap_or(0);
        let medal = if e.done { career.event_finished(&name, you, event, e.event_type, e.places[0], e.results[0], &mut || clock.draw()) } else { None };
        debug!("challenge (type {}): result {} place {} through {:?} medal {medal:?}", e.event_type, e.results[0], e.places[0], e.through);
        let n = race.racers.len();
        let info = &mut hud.flow.overlays.info;
        info.places = e.places[..n].to_vec();
        info.times = e.results[..n].to_vec();
        info.dnf = e.dnf[..n].to_vec();
        info.order = (0..n).map(|p| e.places[..n].iter().position(|&q| q == p).unwrap_or(p)).collect();
        info.medal = medal;
        if let Some(m) = career.map_career(you) {
            hud.flow.overlays.career = m;
        }
        // The runs entered in the records take the handler's results
        // (`0x536040`: a time challenge's time or 360,000, a points
        // challenge's score).
        for &k in &r.last.finished {
            trick_results.push((k, e.results.get(k).copied().unwrap_or(0)));
        }
    }
    // The results as `race_results` took them at the finish that ended the
    // race (each rider's time, place and the order; `Race::taken`).
    let race = &ride.race;
    let results = race.taken.as_ref();
    let humans = || race.racers.iter().filter(|r| matches!(r.control, ssx3_race::race::Control::Player));
    // The riders past the line this step (`rider_finish`, `0x125108`, and
    // its `0x238230`): each submitted (`score_submit`), unless the event's id
    // is above 0x10, which enters a human player's run in the records; the
    // others have no profile (2). Its result is its finish time in ticks.
    let scored = hud.flow.overlays.info.event_id <= 0x10;
    for &k in ride.last.finished.iter().filter(|_| scored && !replaying) {
        let r = &race.racers[k];
        let profile = race.racers[..k].iter().filter(|r| matches!(r.control, ssx3_race::race::Control::Player)).count() as u32;
        let profile = if matches!(r.control, ssx3_race::race::Control::Player) { online_slot.map_or(profile.min(1), |me| u32::from(k != me)) } else { 2 };
        let name = hud.flow.overlays.info.slot_name(&hud.strings, k);
        let info = &hud.flow.overlays.info;
        let run = ssx3_hud::records::Run {
            profile,
            character: r.board.character as u32,
            name: &name,
            event: info.event_id,
            event_type: info.event_type,
            kind: info.kind,
            // The handler's result: a race's time in ticks, a trick
            // event's score.
            result: trick_results.iter().find(|&&(j, _)| j == k).map_or((r.finished.unwrap_or(0.0) * 60.0).round() as u32, |&(_, v)| v as u32),
            humans: humans().count() as u32,
            // `rules_any_set` (`0x14F880`): with any rule, no records.
            rules: race.rules.any(),
        };
        hud.flow.overlays.records.submit(&run);
        // `score_submit`'s copy of the trick object's statistics (0xAC
        // bytes) for the profile, in the finish's step: the port keeps
        // profile 0's (FELoad's `100QPStat`).
        if profile == 0 && matches!(r.control, ssx3_race::race::Control::Player) {
            career.run_stats = Some((r.tricks.run_stats(), r.finished.unwrap_or(race.clock)));
            // In World Circuit (`0x52FFF9` 0) the career's bests and the
            // character's best for the event (the port's one profile).
            if hud.flow.overlays.info.mode == 0 && !again {
                let lower = run.kind == 0 || run.kind == 5;
                let value = if lower { (run.result as f32 * ssx3_hud::records::TICK_SECONDS) as i32 } else { run.result as i32 };
                let event = if run.event == 0x16 { 0 } else { run.event };
                let slot = hud.flow.overlays.records.slot(event, run.event_type);
                let at = ssx3_save::BestsAt { event: run.event as u32, event_type: run.event_type, kind: run.kind };
                let stats = r.tricks.run_stats();
                career.submit_bests(&name, r.board.character, &stats, at, value, lower, slot);
            }
        }
    }
    if let (Some(results), None, None) = (results, &ride.trick, &ride.challenge) {
        let info = &mut hud.flow.overlays.info;
        info.order = results.iter().map(|&(k, _, _)| k).collect();
        info.places = vec![0; race.racers.len()];
        info.times = vec![0; race.racers.len()];
        info.dnf = vec![false; race.racers.len()];
        for (place, &(k, t, _)) in results.iter().enumerate() {
            info.places[k] = place;
            info.times[k] = (t * 60.0).round() as i32;
        }
    }
    // World Circuit's heats: `race_results` as the results are taken (each
    // slot's time, ranked; the heat decided; the race difficulty's drift),
    // then `rider_result_submit`'s `score_event_finished` once the event is
    // done (the medal, the prize: `crate::save`).
    let taken_now = results.map(|r| r.iter().map(|&(k, t, _)| (k, (t * 60.0).round() as i32, race.racers[k].dnf)).collect::<Vec<_>>());
    let you = race.racers.get(ride.you).map_or(4, |r| r.board.character);
    if let Some(h) = &mut ride.heats {
        if let Some(taken) = taken_now.filter(|_| !h.taken) {
            h.taken = true;
            let mut times = vec![(0, false); taken.len()];
            for &(k, t, dnf) in &taken {
                times[k] = (t, dnf);
            }
            let drift = h.event.results(&times);
            let e = &h.event;
            let name = hud.flow.overlays.info.slot_name(&hud.strings, 0);
            let medal = career.heat_done(&name, you, h.id, h.event_type, e.done.then_some((e.places[0], e.results[0])), drift, &mut || clock.draw());
            let n = times.len();
            let info = &mut hud.flow.overlays.info;
            info.order = e.order[..n].to_vec();
            info.places = e.places[..n].to_vec();
            info.times = e.results[..n].to_vec();
            info.dnf = e.dnf[..n].to_vec();
            info.medal = medal;
            if let Some(c) = career.map_career(you) {
                hud.flow.overlays.career = c;
            }
        }
        let info = &mut hud.flow.overlays.info;
        (info.mode, info.heat, info.next_heat) = (0, h.event.heat, h.event.next);
    }
    // The start volumes the riders' tick touched (native 67): a human
    // rider's goes to `section_enter_event`, before the state step. A
    // replay playing back runs them as the race did: none of natives 39,
    // 67 and 68 checks for one (`group_collect` `0x30B6C8`,
    // `section_enter_event`'s own tests, `native_stream_zone` `0x301F38`
    // only for a human rider); only `trick_reward`'s pay and messages wait
    // (the race's replay in states 1–9).
    // The section manager's event loaded (`+0x1BC`), which
    // `section_enter_event` reads (22 from the reset without a stream).
    let loaded = stream.as_ref().map_or(ssx3_fx::stream::NO_EVENT, |s| s.streaming.sections.event);
    if let Some(s) = scripts.as_deref_mut() {
        for (k, entry) in std::mem::take(&mut s.scripts.ride_states) {

            if ride.race.racers.get(k).is_some_and(|r| matches!(r.control, ssx3_race::race::Control::Player)) {
                hud.flow.enter_event(entry, loaded);
            }
        }
        // The streaming zones (native 68, `native_stream_zone` `0x301F38`),
        // the scripts having checked the rider: modes 3 and 4 the game
        // states (the transport map, the lodge); 0 and 2 the event's
        // sections streamed or loaded with the change's kind, 5 the skies'
        // swap allowed (the section manager's). In every mode, as the
        // game's: only the loaded locations' scripts run (a Quick Play
        // race's event's links have theirs, its stations not).
        // The collectables taken (native 39, `group_collect` `0x30B6C8`):
        // the saved game's bit, then `rider_collectible_found` (`0x10F338`)
        // with the race's current peak (`newrace_current_peak`) and its
        // money (`econ_collectible_value` `0x1511E8`: 500, 1000 on peak 2,
        // 2000 on peak 3): `trick_reward(3, …)`'s messages and pay, and
        // `reward_collectible_found`.
        let collects = std::mem::take(&mut s.scripts.collects);
        for &(k, group, index) in &collects {
            let event = hud.flow.overlays.info.event_id;
            let peak = ssx3_hud::eventselect::EVENTS.get(event as usize).map_or(0, |e| usize::from(e.2));
            let amount = match peak {
                1 => 1000,
                2 => 2000,
                _ => 500,
            };
            // `trick_reward` (`0x119EF8`): nothing while a replay plays.
            let amount = if replaying { 0 } else { amount };
            if let Some(r) = ride.race.racers.get_mut(k) {
                r.tricks.reward(3, amount);
            }
            // In a race of the `online` mod only your own rider's find is
            // your career's.
            if ride.online && (k != ride.you || again) {
                continue;
            }
            career.collectible_found(&player_name, you, event + group, index, peak, amount as u32, &mut || clock.draw());
        }
        if !collects.is_empty() && !ride.online {
            s.scripts.set_collected(&career.collected(you, hud.flow.overlays.info.event_id));
        }
        for (_, z) in std::mem::take(&mut s.scripts.zones) {
            debug!("tick {}: native 68 {z:?}", hud.ticks);
            match z.mode {
                3 | 4 => {
                    // Mode 3's sound (`0x2A4710`): the music's transport
                    // mark for 30 s.
                    if z.mode == 3
                        && let Some(m) = music.as_deref_mut()
                    {
                        m.transport_zone(&mut timers.table());
                    }
                    hud.flow.zone(z.mode as u8);
                }
                mode => {
                    if let Some(st) = stream.as_deref_mut() {
                        crate::world::stream::zone(&mut st.streaming, mode, z.order, z.kind);
                    }
                }
            }
        }
    }
    // The missions' asks of the riders and the career, their words written
    // back, and what the overlays and the HUD read of them.
    hud.mission_hud = None;
    if let Some(s) = scripts.as_deref_mut()
        && s.scripts.missions.is_some()
    {
        use ssx3_script::world::mission::MissionOutput;
        for o in s.scripts.take_mission_outputs() {
            match o {
                // `rider_mission_started` (`0x10F2B8`).
                MissionOutput::Started { rider } => {
                    if let Some(x) = ride.race.racers.get_mut(rider) {
                        x.tricks.mission_started();
                    }
                }
                // `rider_mission_done` (`0x10F2D8`): the message and the
                // pay, then `reward_challenge_done` for the race's peak.
                MissionOutput::Completed { rider, money } => {
                    if let Some(x) = ride.race.racers.get_mut(rider) {
                        x.tricks.mission_done(money);
                    }
                    let code = usize::try_from(hud.flow.overlays.info.event_id).ok().and_then(|e| ssx3_hud::eventselect::EVENTS.get(e)).map_or("", |e| e.1);
                    let peak = ssx3_rider::stats::event_peak(code) as usize;
                    career.challenge_completed(&player_name, you, peak, money.max(0) as u32, &mut || clock.draw());
                }
                // `sound_mission_success` (`0x29D608`, from the mission's
                // out of stages, `0x306F68`): MAIN 109 at 127 in the
                // arcade's category (mix 9), the music's part (cue 0x27
                // with the challenge's cue sent) and the announcer's
                // `arcade_level_line(1)` (`crate::audio::speech`).
                MissionOutput::SoundSuccess => {
                    audio.play_unplaced(crate::audio::bank::MAIN, 109, &mixer, ssx3_audio::mix::cat::ARCADE, 0, 127, 1.0);
                    if let Some(m) = music.as_deref_mut() {
                        m.calls.push(crate::audio::race_music::MusicCall::MissionSuccess);
                        m.mission_line = true;
                    }
                }
                // `music_challenge_fail` (`0x29D8D8`).
                MissionOutput::SoundFail(n) => {
                    if let Some(m) = music.as_deref_mut() {
                        m.calls.push(crate::audio::race_music::MusicCall::ChallengeFail { fe_sound: n == 0 });
                    }
                }
                // `music_challenge_end` (`0x29D408`) with the challenge's
                // music kind (`big_challenge_music` `0x154810`).
                MissionOutput::MusicEnd(id) => {
                    let kind = s.scripts.missions.as_ref().and_then(|ms| ms.progress.info(id)).map_or(0, |c| i32::from(c.music));
                    if let Some(m) = music.as_deref_mut() {
                        m.calls.push(crate::audio::race_music::MusicCall::ChallengeEnd { kind });
                    }
                }
                // `replay_reset` and `replay_restart` (`challenge_end`'s
                // start, the mission completed): the recording begins
                // again from here (`crate::game_replay`).
                MissionOutput::ReplayRestart => hud.replay_events.push(ssx3_hud::flow::Event::Countdown),
            }
        }
        let Some(ms) = s.scripts.missions.as_mut() else { unreachable!() };
        if std::mem::take(&mut ms.progress.changed) {
            career.set_big_challenge_words(&player_name, you, &ms.progress.words);
        }
        let running = ms.any_running();
        let o = &mut hud.flow.overlays;
        o.mission_running = running;
        o.challenge_under_way = ms.under_way as u32;
        // The HUD's challenge (`0x1F044C`): the one under way, its number
        // (its place in the table, from 1), whether done (bit 3), and the
        // requests its scripts made this tick.
        if running && let Ok(id) = u32::try_from(ms.under_way) {
            let q = ms.requests;
            let height = q.height.and_then(|(word, k)| Some(ride.race.racers.get(k)?.board.pos.z - s.scripts.instance_z(word)?)).map(|h| h.max(0.0));
            let ms = s.scripts.missions.as_ref().unwrap_or_else(|| unreachable!());
            hud.mission_hud = Some(ssx3_hud::Challenge {
                id,
                number: ms.progress.index(id).map_or(0, |k| k as i32 + 1),
                done: ms.progress.bit(id, 3),
                score: q.score,
                count: q.count,
                timer: q.timer,
                height,
                trick: q.trick.map(|d| ssx3_rider::trick_name::Descriptor(d).name()),
            });
        }
    }
    // `trick_reward`'s credit in the step (kinds 0–2, World Circuit's free
    // ride): the earnings pass messages and the pay, for the rider with a
    // profile (yours); nothing while a replay plays back.
    let yours = ride.you;
    for (k, r) in ride.race.racers.iter_mut().enumerate() {
        let earned = std::mem::take(&mut r.tricks.earned);
        if k != yours || replaying || again || !matches!(r.control, ssx3_race::race::Control::Player) {

            continue;
        }
        for n in earned {
            debug!("tick {}: trick money {n}", hud.ticks);
            career.trick_money(&player_name, you, n.max(0) as u32, &mut || clock.draw());
        }
    }
    let paused = hud.flow.overlays.paused();
    let two = ride.second.is_some() && ride.race.racers.len() > 1;
    if !paused {
        // The step's messages into each player's slots, then the end of its
        // `trick_tick` (`trick_hud_tick` and the slots' clock), with the
        // character's money as `econ_money_rider` reads it (player 2 has
        // no career in the port: 0).
        // (In a race of the `online` mod your own rider's: `Ride::you`.)
        let feed_you = ride.yours().map_or(you, |r| r.board.character);
        feed_player(&mut hud.hud.feed, &ride, ride.you, career.money(feed_you));
        if two && let Some(v) = hud.hud.second.as_mut() {
            feed_player(&mut v.feed, &ride, 1, 0);
        }
        // Riders put somewhere new (`rider_place`, on a reset or a teleport).
        for &k in ride.last.reset.iter().chain(&ride.last.placed) {
            hud.hud.progress.place(k);
        }
    }
}


/// Racer `k`'s step into a player's trick message slots
/// (`trick_message`): its posts, the names among them
/// (`trick_name_message`), then the end of its `trick_tick`.
fn feed_player(feed: &mut ssx3_hud::Feed, ride: &crate::ride::Ride, k: usize, money: i32) {
    let you = &ride.race.racers[k];
    for post in &you.tricks.posts {
        match *post {
            Post::Show { id, duration, points, value } => feed.message(id, duration, points, value),
            Post::Hold { id, p, points: Some(points), value } => feed.hold(id, p, points, value),
            Post::Hold { id, p, points: None, value } => feed.hold_keeping_points(id, p, value),
            Post::Clear(id) => feed.clear(id),
            Post::Name { ref name, repeat } => feed.post_name(name, repeat),
            Post::Sound(_) => {}
        }
    }
    feed.tick(&ssx3_hud::feed::Rider { money, ..feed_rider(you) });
}

/// The race's setup (NewRace and NewPlayer: `crate::mode::RaceSetup`'s,
/// the command line's without one), for the next race to be given.
fn front_setup(args: &crate::Args, setup: Option<&crate::mode::RaceSetup>) -> ssx3_hud::frontend::Setup {
    setup.and_then(|s| s.frontend.clone()).or_else(|| crate::mode::RaceSetup::from_args(args).frontend).unwrap_or_default()
}

/// What the flow reads of the section manager's event change: the
/// relocation (`+0x1C8`), the event loaded's sections in (`0x22D268`), and
/// the arrival's view (slot 1, the one the player's camera doesn't use)
/// streamed in to 20,000 (gp−0x516C) over every loaded location.
fn change_status(stream: &mut crate::world::stream::WorldStream, status: ssx3_hud::flow::Status) -> ssx3_hud::flow::Status {
    let s = &mut stream.streaming;
    let relocating = s.sections.relocating;
    let event_in = s.sections.event_in(s.sections.event);
    let view_in = s.cache.views[ARRIVAL_VIEW].on && s.cache.view_radius_all(ARRIVAL_VIEW).is_some_and(|r| r >= ARRIVAL_STREAMED);
    let arrival_in = relocating && view_in;
    ssx3_hud::flow::Status { relocating, event_in, arrival_in, start_view_in: view_in, ..status }
}

/// The view slot state 11 streams the arrival in (`(+0xB0 == 0)` of the
/// player's camera: the other one), its radius (gp−0x5170) and how far
/// round it must be in (gp−0x516C); state 13's retry likewise (gp−0x5178,
/// gp−0x5174: the same values).
const ARRIVAL_VIEW: usize = 1;
const ARRIVAL_RADIUS: f32 = 45_000.0;
const ARRIVAL_STREAMED: f32 = 20_000.0;

/// `section_tick`'s calls on the GameModule (`ssx3_fx::stream::Change`).
fn section_change(flow: &mut ssx3_hud::flow::Flow, change: ssx3_fx::stream::Change, status: &ssx3_hud::flow::Status, nis: &mut dyn ssx3_hud::flow::Cinematics) {
    match change {
        ssx3_fx::stream::Change::Ready(event) => flow.event_ready(event as u8, status, nis),
        ssx3_fx::stream::Change::Restart => flow.section_restart(),
    }
}

/// The flow's calls for the event change in place (the stream there):
/// whether `e` was one and was taken.
#[allow(clippy::too_many_arguments)]
fn in_place(
    e: &ssx3_hud::flow::Event,
    ride: &mut crate::ride::Ride,
    hud: &mut GameHud,
    stream: Option<&mut crate::world::stream::WorldStream>,
    scripts: Option<&mut crate::world::WorldScripts>,
    (setup, music): (Option<&mut crate::mode::RaceSetup>, Option<&mut crate::audio::race_music::RaceMusic>),
    (args, career): (&crate::Args, &crate::save::Career),
    commands: &mut Commands,
    frames: u64,
) -> bool {
    use ssx3_hud::flow::Event;
    // The riders' hide and deletion (the side sequence's and state 1's).
    match *e {
        Event::RidersHide => {
            crate::ride::hide_ai(ride, frames);
            return true;
        }
        Event::RidersDelete => {
            crate::ride::delete_ai(ride, commands);
            return true;
        }
        Event::RidersSetupStep => {
            ride.race.setup_ticks = ride.race.setup_ticks.saturating_sub(1);
            return true;
        }
        // The actors (`0x128998`, `+0x8C`).
        Event::ActorsMake => {
            crate::ride::actors_make(ride, setup.as_deref());
            return true;
        }
        Event::ActorsOn => {
            crate::ride::actors_on(ride);
            return true;
        }
        Event::ActorsOff => {
            crate::ride::actors_off(ride, commands);
            return true;
        }
        // `riders_restart`: the riders' tick count back to 0 (the riders
        // are where the race's set-up put them).
        Event::RidersRestart => {
            ride.race.tick = 0;
            return true;
        }
        // The side sequence's placement: after the transport free ride's
        // game mode and its riders (a race's AI, heats and trick event's
        // handler put away); otherwise the game mode selected again for
        // the set-up's type, the AI riders deleted and its count made
        // anew (`0x128958`).
        // The transport's enter: the player restarted as the game mode
        // starts it, its machine reset and its camera with it.
        Event::PlayerRestart => {
            if !ride.race.racers.is_empty() {
                ride.race.restart_rider(&ride.world, 0);
                crate::ride::machine_reset(ride, 0);
                if let Some(p) = ride.prev.first_mut() {
                    p.clone_from(&ride.race.racers[0].board);
                }
                let target = crate::ride::camera_target(ride, 0);
                if let Some(c) = ride.camera.as_mut() {
                    c.restart(&target);
                    ride.cam_prev = (c.view, c.look);
                }
            }
            return true;
        }
        Event::SidePlace => {
            if std::mem::take(&mut ride.transported) {
                crate::ride::put_away_event(ride, commands);
            } else {
                crate::ride::side_place(ride, args, setup.as_deref(), career, commands);
            }
            return true;
        }
        _ => {}
    }
    let Some(stream) = stream else { return false };
    match *e {
        // State 14's phase 2: the relocation and the event's sections
        // streamed (`section_stream_event(…, 7)`). A race's riders (its AI,
        // its heats, a trick event's handler) are put away later, as the
        // game's free ride start sequence deletes them once the event is
        // ready (its phase 2, `Event::SidePlace`: `crate::ride::put_away_event`).
        Event::StreamEvent(event) => {
            ride.transported = true;
            info!("transport: streaming event {event} in");
            stream.streaming.sections.relocating = true;
            stream.streaming.sections.stream_event(usize::from(event), 7);
            true
        }
        // `section_event_ready`: the race setup's event the one streamed,
        // its cinematics' files (the start sequence's begin), the race on
        // its location with the player at its spawn point.
        Event::EventReady(event) => {
            let Some(&(name, code, _)) = ssx3_hud::eventselect::EVENTS.get(usize::from(event)) else { return true };
            let Some(location) = ride.events.locations.iter().position(|n| n.eq_ignore_ascii_case(code)).and_then(|l| u8::try_from(l).ok()) else { return true };
            // The transport's relocation places the player at the event's
            // spot; native 68's change leaves it where it rides.
            let spot = stream.streaming.sections.relocating.then(|| crate::ride::spawn_spot(event));
            // NewRace's event the one streamed, which `rider_restart`
            // reads.
            ride.race.start.event = i32::from(event);
            if location != ride.location && crate::ride::switch_event(ride, location, spot) {
                info!("transport: event {event} ({code}) ready, location {location}");
                let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
                ride.cine.load_event_files(extracted, code);
                ride.cine.set_location(location);
                if let Some(radar) = ride.radar.clone() {
                    hud.hud.progress.load(radar);
                }
                hud.hud.progress.place(0);
                hud.flow.overlays.info.event = name.to_string();
                // The music reads the race setup's event from now on.
                if let Some(m) = music {
                    let info = &hud.flow.overlays.info;
                    m.calls.push(crate::audio::race_music::MusicCall::Event { event, kind: info.kind, event_type: info.event_type });
                }
                // NewRace's event, for a later load (`race_leave(…, 1)`).
                if let Some(s) = setup {
                    let mut fe = front_setup(args, Some(s));
                    fe.event = event;
                    (fe.kind, fe.event_type) = (hud.flow.overlays.info.kind, hud.flow.overlays.info.event_type);
                    s.location = Some(location);
                    s.frontend = Some(fe);
                }
                // The riders' default light set, the event's (`0x22E170`).
                commands.queue(move |w: &mut World| {
                    if let Some(mut l) = w.get_resource_mut::<crate::render::rider_light::Lighting>() {
                        l.default = l.irr.find(ssx3_fx::light::default_set_name(usize::from(event)));
                    }
                });
            }
            true
        }
        // State 11's phase 0: the arrival's view at the player's spawn
        // point (`rider_spawn_point`, its position once placed).
        Event::StreamArrival => {
            let at = ride.race.racers.first().map_or(Vec3::ZERO, |r| r.board.pos);
            let cache = &mut stream.streaming.cache;
            cache.views[ARRIVAL_VIEW].on = true;
            cache.view_set(ARRIVAL_VIEW, ARRIVAL_RADIUS, at);
            true
        }
        // States 1's and 10's leave: with one view, the other slot's off.
        Event::OtherViewOff => {
            if ride.second.is_none() {
                stream.streaming.cache.views[ARRIVAL_VIEW].on = false;
            }
            true
        }
        // State 13's phase 1: the view at the player's start point
        // (`rider_start_point`: its slot's, where the reset put it).
        Event::StreamStart => {
            let at = ride.race.racers.first().map_or(Vec3::ZERO, |r| r.board.pos);
            let cache = &mut stream.streaming.cache;
            cache.views[ARRIVAL_VIEW].on = true;
            cache.view_set(ARRIVAL_VIEW, ARRIVAL_RADIUS, at);
            true
        }
        // State 11's phase 1: the relocation over, the event loaded
        // (`section_load_event(…, 7)`: activated, the change on).
        Event::LoadEvent => {
            let s = &mut stream.streaming;
            s.sections.relocating = false;
            let event = s.sections.event;
            s.sections.load_event(event, 7, &mut s.cache);
            true
        }
        // State 10's tick, the flight over: the skies' swap allowed
        // (`+0x1A4`; the swap itself in the next `section_tick`).
        Event::SkyStart => {
            stream.streaming.sections.sky_start = true;
            true
        }
        // State 10's enter after the change: the world's scripts reset and
        // started.
        Event::ScriptsReset => {
            if let Some(s) = scripts {
                crate::ride::scripts_reset(ride, s);
            }
            true
        }
        _ => false,
    }
}

/// The race made again from its setup (NewRace and NewPlayer, changed by
/// `change`) through PreGameLoad, cGameLoadScreen and the GameModule
/// (`crate::ui::loadscreen`), left at once: the port's stand-ins for the
/// streamed event changes (`docs/deviations.md`, *The front end*); with
/// `arrive`, placed as the transport's state 15 places the player.
fn leave_for(args: &crate::Args, setup: &mut Option<ResMut<crate::mode::RaceSetup>>, commands: &mut Commands, next: &mut NextState<crate::mode::AppState>, arrive: bool, change: impl FnOnce(&mut ssx3_hud::frontend::Setup)) {
    set_up_next(args, setup, commands, arrive, change);
    commands.insert_resource(crate::ui::loadscreen::Loading::to_race());
    next.set(crate::mode::AppState::Loading);
}

/// The next race's setup (NewRace and NewPlayer, changed by `change`).
fn set_up_next(args: &crate::Args, setup: &mut Option<ResMut<crate::mode::RaceSetup>>, commands: &mut Commands, arrive: bool, change: impl FnOnce(&mut ssx3_hud::frontend::Setup)) {
    let mut fe = front_setup(args, setup.as_deref());
    change(&mut fe);
    let mut race = crate::ui::frontend::race_setup(args, &fe);
    race.arrive = arrive;
    match setup.as_mut() {
        Some(s) => **s = race,
        None => commands.insert_resource(race),
    }
}

/// The finish waits for every human player to slow to this, cm/s
/// (gp−0x517C, 10 km/h; `gamestate_finish_tick`).
const FINISH_STOPPED: f32 = 277.77777;

/// Each frame: the HUD's quads as sprites, the overlays' glyphs too and
/// their icons and vectors as meshes, each at its layer (ties in the order
/// drawn: the overlays' states, then the residents, the HUD before the
/// PDA).
type Sprites<'w, 's> = Query<'w, 's, (&'static mut Sprite, &'static mut Transform, &'static mut Visibility), (With<HudSprite>, Without<Mesh2d>)>;
type Shapes<'w, 's> = Query<'w, 's, (&'static mut MeshMaterial2d<ColorMaterial>, &'static mut Transform, &'static mut Visibility), (With<HudSprite>, With<Mesh2d>)>;

/// The Select layer's strip's foot in the 640 x 480 space.
const STRIP_BOTTOM: f32 = 420.0;

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    args: Res<crate::Args>,
    ride: Option<Res<crate::ride::Ride>>,
    hud: Option<ResMut<GameHud>>,
    mut sprites: Sprites,
    mut shapes: Shapes,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut carry_materials: ResMut<Assets<crate::ui::hud_carry::HudCarryMaterial>>,
    career: Res<crate::save::Career>,
    screen: Res<crate::render::screen::Screen>,
    (checkpoints, select, replay): (Option<Res<crate::mods::checkpoint::Checkpoints>>, Res<crate::ui::select_layer::SelectLayer>, Option<Res<crate::game_replay::GameReplay>>),
    online: Option<ResMut<crate::mods::online_hud::OnlineHud>>,
    mut crisp: crate::mods::crisp_ui::CrispDraw,
) {
    let (Some(ride), Some(mut hud)) = (ride, hud) else { return };
    let hud = &mut *hud;
    // A replay playing back stops the HUD's draw after the song box and
    // "Press X to skip" (`hud_draw`, `0x1EC9D0`: the `Replay`'s state 1–9).
    hud.hud.replaying = replay.as_ref().is_some_and(|r| r.replay.playing());
    // The `crisp-ui` mod's own buttons in the glyph texts (false with it off).
    let port_glyphs = crisp.store().port_glyphs();
    hud.assets.port_glyphs = port_glyphs;
    let points = points_now(&ride, &hud.flow.overlays.info.characters);
    let (mut r, p) = race_now(&ride.race, ride.you, hud.flow.overlays.info.event_type, points, challenge_goal(&ride));
    r.challenge.clone_from(&hud.mission_hud);
    // The collectibles count: the race's event's sections are loaded before
    // it starts, with a blocking load (`section_event_loaded`).
    let you = ride.race.racers.first().map_or(0, |r| r.board.character);
    r.collectibles = Some(career.collectibles_count(you, hud.flow.overlays.info.event_id));
    let mut items: Vec<Item> = Vec::new();
    {
        let ctx = ui::Ctx { lui: &hud.assets.textures, strings: &hud.strings, fonts: [&hud.assets.fefont, &hud.assets.hudfont] };
        let mut out = ui::Output::default();
        hud.flow.overlays.draw(&ctx, &mut out);
        // The overlays through the screen window as the HUD (one viewport
        // for the whole UI stack, `ssx3_hud::draw::window_quad`).
        out.through_window(hud.hud.window_top, hud.hud.window_height);
        // The race HUD, unless the `no-hud` mod hides it (`crate::mods`).
        if !crate::mods::on(&args, crate::mods::Mod::NoHud) {
            // Each view's rider: yours, and in split screen player 2's.
            let p2 = (ride.second.is_some() && ride.race.racers.len() > 1).then(|| player_now(&ride.race, 1, None));
            let views: Vec<&ssx3_hud::Player> = std::iter::once(&p).chain(p2.as_ref()).collect();
            // On the `fill-window` mod's wider space each element goes with
            // the edge of the screen it belongs to (`crate::render::screen::edge_shift`);
            // the overlays stay centred, at their shape. The `ultrawide-hud`
            // mod keeps them within a centred area instead (its margin; the
            // space's own with it off).
            let two = views.len() > 1 && hud.hud.views == 2;
            let margin = ssx3_mods::ultrawide_hud::margin(crate::mods::on(&args, crate::mods::Mod::UltrawideHud), &args.mod_options, screen.display.space().x, screen.display.margin());
            items.extend(hud.hud.draw_views(&hud.assets, &r, &views, ssx3_hud::draw::Options::from_word(career.options)).into_iter().map(|mut q| {
                q.pos[0] += crate::render::screen::edge_shift(q.anchor, two, margin);
                Item::Quad(q)
            }));
        }
        // A screen of the overlays' over the whole frame (the pause menu,
        // the results) on the `fill-window` mod's wider space: black at the
        // sides, where the game's frame ends (what it draws past its
        // edges, which the GS's frame clipped, under it).
        let full = out.items.iter().any(|i| covers_frame(i, hud.hud.window_top, hud.hud.window_height));
        items.extend(out.items);
        if full {
            items.extend(side_bars(screen.display.space(), 480.0 * screen.display.height).map(Item::Quad));
        }
        // The loading text over it all (`loadtext_draw`, after the UI
        // engine's draw, through its own viewport over the whole frame).
        let loading = hud.strings.get(ssx3_formats::lui::name_hash("kT_ovrcmnloading")).unwrap_or_default();
        items.extend(hud.flow.loadtext.draw(&hud.assets.fefont, loading).into_iter().map(Item::Quad));
        // The `checkpoint` mod's note (none with it off).
        if let Some(c) = checkpoints.as_deref() {
            items.extend(c.note(&hud.assets.fefont).into_iter().map(Item::Quad));
        }
        // The `online` mod's panel, notes, popup and name tags (none with
        // it off), at the HUD's sides as its elements.
        if let Some(mut o) = online {
            let margin = ssx3_mods::ultrawide_hud::margin(crate::mods::on(&args, crate::mods::Mod::UltrawideHud), &args.mod_options, screen.display.space().x, screen.display.margin());
            let shift = |anchor: f32| crate::render::screen::edge_shift(anchor, false, margin);
            let hide = hud.flow.overlays.hide > 0;
            let mut sounds = Vec::new();
            crate::mods::online_hud::draw(&mut o, &hud.assets, &ctx, hide, &shift, &mut sounds, &mut items);
            hud.flow.overlays.sounds.extend(sounds);
        }
        // The mods' Select layer's strip while it's latched (none with
        // every mod off): the actions that apply, over the bottom middle.
        if let Some(rows) = select.strip(port_glyphs) {
            items.extend(ssx3_hud::online_ui::tips(&hud.assets, &select.heading(), &rows, 320.0, STRIP_BOTTOM, ssx3_hud::online_ui::LAYER + 4).into_iter().map(Item::Quad));
        }
    }
    // What the `crisp-ui` mod draws first (nothing with it off).
    let taken = hud.crisp.draw(&mut crisp, &mut commands, &mut meshes, &items, &hud.overlay, None);
    let mut quads = Vec::new();
    let mut carried = Vec::new();
    let mut prims = Vec::new();
    for (k, item) in items.iter().enumerate() {
        if taken.get(k) == Some(&true) {
            continue;
        }
        match item {
            // Past alpha 1 the GS takes the frame's colour off, which a
            // sprite's blend can't (`crate::ui::hud_carry`).
            Item::Quad(q) if q.rgba[3] > 1.0 => carried.push((k, q)),
            Item::Quad(q) => quads.push((k, q)),
            Item::Prim(p) => prims.push((k, p)),
        }
    }
    draw_carried(&mut commands, hud, &carried, &mut meshes, &mut carry_materials);
    while hud.sprites.len() < quads.len() {
        let e = commands.spawn((Sprite::default(), Anchor::TOP_LEFT, Transform::default(), Visibility::Hidden, HudSprite, crate::render::mesh_changes::DynamicMesh)).id();
        hud.sprites.push(e);
    }
    while hud.meshes.len() < prims.len() {
        let Some(&(_, first)) = prims.get(hud.meshes.len()) else { break };
        let mesh = meshes.add(prim_mesh(first));
        let e = commands.spawn((Mesh2d(mesh.clone()), MeshMaterial2d(Handle::<ColorMaterial>::default()), Transform::default(), Visibility::Hidden, HudSprite, crate::render::mesh_changes::DynamicMesh)).id();
        hud.meshes.push((e, mesh, Some(first.clone())));
    }
    for (i, &e) in hud.sprites.iter().enumerate() {
        let Ok((mut sprite, mut transform, mut visibility)) = sprites.get_mut(e) else { continue };
        let Some(&(order, q)) = quads.get(i) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        if !sprite_quad(hud, q, &mut sprite) {
            *visibility = Visibility::Hidden;
            continue;
        }
        // Later layers over earlier, ties in the order drawn.
        transform.translation = Vec3::new(q.pos[0] - 320.0, 240.0 - q.pos[1], q.layer as f32 + order as f32 * 1e-5);
        *visibility = Visibility::Visible;
    }
    for i in 0..hud.meshes.len() {
        let (e, handle) = (hud.meshes[i].0, hud.meshes[i].1.clone());
        let Ok((mut material, mut transform, mut visibility)) = shapes.get_mut(e) else { continue };
        let Some(&(order, prim)) = prims.get(i) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        let Some(m) = material_for(hud, &mut materials, prim.source) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        material.0 = m;
        // A new mesh only when the shape changed.
        if hud.meshes[i].2.as_ref() != Some(prim) {
            let _ = meshes.insert(&handle, prim_mesh(prim));
            hud.meshes[i].2 = Some(prim.clone());
        }
        transform.translation = Vec3::new(0.0, 0.0, prim.layer as f32 + order as f32 * 1e-5);
        *visibility = Visibility::Visible;
    }
}

/// One of a quad's passes past alpha 1 (`crate::ui::hud_carry`).
#[derive(Component)]
struct HudCarried;

/// A pass's entity, mesh and material.
type CarryPass = (Entity, Handle<Mesh>, Handle<crate::ui::hud_carry::HudCarryMaterial>);

/// The quads past alpha 1, each in its three passes at its place and layer.
fn draw_carried(
    commands: &mut Commands,
    hud: &mut GameHud,
    carried: &[(usize, &Quad)],
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<crate::ui::hud_carry::HudCarryMaterial>,
) {
    use crate::ui::hud_carry::{HudCarryMaterial, quad_mesh};
    while hud.carried.len() < carried.len() {
        let mut pass = |k: u32| {
            let mesh = meshes.add(quad_mesh([1.0, 1.0], [0.0, 0.0, 1.0, 1.0]));
            let material = materials.add(HudCarryMaterial { colour: Vec4::ONE, pass: UVec4::new(k, 0, 0, 0), texture: None });
            let e = commands.spawn((Mesh2d(mesh.clone()), MeshMaterial2d(material.clone()), Transform::default(), Visibility::Hidden, HudCarried, crate::render::mesh_changes::DynamicMesh)).id();
            (e, mesh, material)
        };
        let passes = [pass(0), pass(1), pass(2)];
        hud.carried.push(passes);
    }
    for i in 0..hud.carried.len() {
        let texture = carried.get(i).and_then(|(_, q)| match q.source {
            Source::Solid => Some(None),
            s => texture(hud, s).map(|(h, _)| Some(h.clone())),
        });
        for (k, (e, mesh, material)) in hud.carried[i].iter().enumerate() {
            let (Some(&(order, q)), Some(texture)) = (carried.get(i), texture.clone()) else {
                // Hidden once, as it goes.
                if i < hud.carried_shown {
                    commands.entity(*e).insert(Visibility::Hidden);
                }
                continue;
            };
            let _ = meshes.insert(mesh, quad_mesh(q.size, q.uv));
            if let Some(mut m) = materials.get_mut(material) {
                m.colour = Vec4::from(q.rgba);
                m.texture = texture;
            }
            // Later layers over earlier, ties in the order drawn, the
            // passes in turn.
            let at = Vec3::new(q.pos[0] - 320.0, 240.0 - q.pos[1], q.layer as f32 + order as f32 * 1e-5 + k as f32 * 1e-6);
            commands.entity(*e).insert((Transform::from_translation(at), Visibility::Visible));
        }
    }
    hud.carried_shown = carried.len();
}

/// Whether an overlay's quad or shape spans the whole frame: its width and
/// the screen window's height (`top`, `height`, shares of the frame's).
fn covers_frame(item: &Item, top: f32, height: f32) -> bool {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut take = |x: f32, y: f32| {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    };
    match item {
        Item::Quad(q) => {
            take(q.pos[0], q.pos[1]);
            take(q.pos[0] + q.size[0], q.pos[1] + q.size[1]);
        }
        Item::Prim(p) => p.verts.iter().for_each(|v| take(v.pos[0], v.pos[1])),
    }
    x0 <= 1.0 && x1 >= 639.0 && y0 <= top * 480.0 + 1.0 && y1 >= (top + height) * 480.0 - 1.0
}

/// The layer of [`side_bars`]: over the HUD and the overlays (theirs are
/// 0–31), under a cinematic's movie (`crate::nis`, 49 and 50).
const SIDE_BAR_LAYER: i32 = 40;

/// Black over the HUD's space outside the frame's 640 × 480 (`space`,
/// [`crate::render::screen::Display::space`]; the frame's part `frame` high, 480 or
/// mode 1's band): at the sides of a wider space, above and below a higher
/// one; nothing when it is the frame's.
fn side_bars(space: Vec2, frame: f32) -> impl Iterator<Item = Quad> {
    let (mx, my) = ((space.x - 640.0) * 0.5, (space.y - frame) * 0.5);
    let (top, bottom) = (240.0 - space.y * 0.5 - 1.0, 240.0 + space.y * 0.5 + 1.0);
    let bar = |pos: [f32; 2], size: [f32; 2]| Quad { source: Source::Solid, uv: [0.0, 0.0, 1.0, 1.0], pos, size, rgba: [0.0, 0.0, 0.0, 1.0], layer: SIDE_BAR_LAYER, anchor: ssx3_hud::draw::CENTRE };
    let sides = (mx > 0.0).then(|| [bar([-mx - 1.0, top], [mx + 1.0, bottom - top]), bar([640.0, top], [mx + 1.0, bottom - top])]);
    let (f0, f1) = (240.0 - frame * 0.5, 240.0 + frame * 0.5);
    let ends = (my > 0.0).then(|| [bar([-1.0, f0 - my - 1.0], [642.0, my + 1.0]), bar([-1.0, f1], [642.0, my + 1.0])]);
    sides.into_iter().flatten().chain(ends.into_iter().flatten())
}

/// A primitive's triangles as a mesh: the 640 × 480 space centred, its
/// texture coordinates, its colours (linear here; the GS's are in its own
/// gamma space, as the sprites' sRGB colours).
fn prim_mesh(prim: &ssx3_hud::Prim) -> Mesh {
    let mut pos: Vec<[f32; 3]> = prim.verts.iter().map(|v| [v.pos[0] - 320.0, 240.0 - v.pos[1], 0.0]).collect();
    let mut uv: Vec<[f32; 2]> = prim.verts.iter().map(|v| v.uv).collect();
    let mut rgba: Vec<[f32; 4]> = prim.verts.iter().map(|v| Color::srgba(v.rgba[0].min(1.0), v.rgba[1].min(1.0), v.rgba[2].min(1.0), v.rgba[3].clamp(0.0, 1.0)).to_linear().to_f32_array()).collect();
    // A shape with nothing in it (an empty line, a pulse at nothing) as one
    // empty triangle: an empty mesh upsets the render world's allocator.
    if pos.is_empty() {
        (pos, uv, rgba) = (vec![[0.0; 3]; 3], vec![[0.0; 2]; 3], vec![[0.0; 4]; 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, rgba)
}

/// An overlay or font texture, or a particle texture, by source.
fn texture(hud: &GameHud, source: Source) -> Option<&(Handle<Image>, UVec2)> {
    match source {
        Source::Overlay(k) => hud.overlay.get(usize::from(k)),
        Source::Font(FontId::Fe) => Some(&hud.fonts[0]),
        Source::Font(FontId::Hud) => Some(&hud.fonts[1]),
        Source::Particle(k) => hud.particle.iter().find(|(n, _)| *n == k).map(|(_, t)| t),
        Source::Loaded(id) => hud.loaded.iter().find(|(k, _)| *k == id).map(|(_, t)| t),
        Source::Solid | Source::Glyph(_) => None,
    }
}

/// A quad's sprite: its texture's rectangle (flipped when given upside
/// down), its size and colour; false when its texture isn't there.
fn sprite_quad(hud: &GameHud, q: &Quad, sprite: &mut Sprite) -> bool {
    match texture(hud, q.source) {
        Some((handle, dims)) => {
            sprite.image = handle.clone();
            sprite.rect = Some(crate::ui::canvas::texel_rect(handle, *dims, q.uv));
            sprite.flip_x = q.uv[0] > q.uv[2];
            sprite.flip_y = q.uv[1] > q.uv[3];
        }
        // Bevy's default image is white: the colour alone.
        None if q.source == Source::Solid => {
            sprite.image = Handle::default();
            sprite.rect = None;
        }
        None => return false,
    }
    sprite.custom_size = Some(Vec2::new(q.size[0], q.size[1]));
    // The GS multiplies in its own (gamma) space, as an sRGB colour does
    // here. A quad whose alpha passes 1 (GO's first 0.6 s) isn't a sprite
    // (`crate::ui::hud_carry`).
    let [cr, cg, cb, ca] = q.rgba;
    sprite.color = Color::srgba(cr.min(1.0), cg.min(1.0), cb.min(1.0), ca.max(0.0));
    true
}

/// The material of a source (made once): its texture, or none for an
/// untextured shape, blended.
fn material_for(hud: &mut GameHud, materials: &mut Assets<ColorMaterial>, source: Source) -> Option<Handle<ColorMaterial>> {
    if let Some((_, m)) = hud.materials.iter().find(|(s, _)| *s == source) {
        return Some(m.clone());
    }
    let tex = match source {
        Source::Solid => None,
        s => Some(texture(hud, s)?.0.clone()),
    };
    let m = materials.add(ColorMaterial { color: Color::WHITE, alpha_mode: bevy::sprite_render::AlphaMode2d::Blend, texture: tex, ..default() });
    hud.materials.push((source, m.clone()));
    Some(m)
}
