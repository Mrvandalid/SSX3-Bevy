//! The front end on screen (`--frontend`): `ssx3_hud::frontend`'s states
//! ticked at the game's 60 Hz and their screens drawn from `FE.LUI` (its
//! images in `FE_1.SSH`) by a 2D camera, as `crate::ui::hud` draws the
//! overlays. Quick Play's race is entered from it with the setup chosen
//! (`crate::mode`): the event's course, the character; leaving the race
//! comes back to it (what the race doesn't take of the setup:
//! `docs/deviations.md`, *The front end*).
//!
//! Keys: the arrows (or a pad's D-pad) move, Enter or Space (Cross) and
//! Escape (Start) choose, Backspace (Triangle) goes back; a pad's Square
//! and Circle are the options and misc buttons; Q and E (a pad's shoulder
//! buttons) are L1 and R1. `SSX3_UI_KEYS=40:next,…` presses keys at those
//! ticks (`next`, `back`, `start`, `square`, `circle`, `l1`, `r1`, `up`,
//! `down`, `left`, `right`; `rleft`, `rright`, `rup`, `rdown`, `l1held`,
//! `r1held` hold the right stick or a shoulder for that tick, the rider
//! views' turn, height and zoom), for `--screenshot`; `p2next` and the like press them on pad 1
//! (port 1: a second gamepad, or with `--players 2` the only one,
//! `crate::ride::device_port`);
//! `typeKAI` types those characters (`kenter`, `kback` Enter and Backspace)
//! as the PC keyboard would while the
//! on-screen keyboard is up. With it up, the PC keyboard is the console's
//! USB keyboard for typing (its characters, Space, Backspace, Tab, Shift,
//! Caps Lock, Enter, F1–F10) while its arrows and Escape stay the pad's
//! D-pad and Start (which presses the key under the cursor).
//! The boot's movies come first (`crate::ui::movie`: the EA logo, THX and the
//! intro, which Start or Cross skips), unless `SSX3_MOVIES=0`.

use crate::ui::canvas::{Canvas, Shapes, Sprites};
use bevy::camera::ScalingMode;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use ssx3_hud::frontend::{Frontend, Request};
use ssx3_hud::loading::ModeBase;
use ssx3_hud::ui;

/// The characters' file names by number (`ssx3_rider::board::character`'s
/// order: Moby, Kaori, Allegra, Mac, Zoe, Griff, Elise, Nate, Psymon,
/// Viggo).
pub(crate) const RIDERS: [&str; 10] = ["moby", "kaori", "arielle", "mac", "zoe", "grommet", "elise", "rocco", "psymon", "deiter"];

/// The front end as the game's first mode (`crate::mode`): entered at the
/// start with `--frontend`, and again whenever a race is left.
pub struct FrontendPlugin;

/// The front end's tick (its UI and flow), which its speech follows.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrontendTick;

impl Plugin for FrontendPlugin {
    fn build(&self, app: &mut App) {
        use crate::mode::AppState;
        app.init_resource::<crate::ui::rider_view::ViewBucket>()
            .add_systems(OnEnter(AppState::FrontEnd), (load, enter).chain())
            .add_systems(OnExit(AppState::FrontEnd), leave)
            .add_systems(Update, (read_input, tick.in_set(FrontendTick), draw, crate::ui::rider_view::update, fit).chain().run_if(in_state(AppState::FrontEnd)).run_if(not(resource_exists::<crate::mode::ModeHeld>)))
            .add_systems(OnExit(AppState::FrontEnd), crate::ui::rider_view::leave)
            .add_systems(Update, load_progress.run_if(in_state(AppState::FrontEnd)));
    }
}
#[derive(Resource)]
pub(crate) struct Fe {
    pub(crate) fe: Frontend,
    /// The game's `rand` (`0x317538`) from boot, which the rider views'
    /// anim picks draw on (`anim_pick_variant`, `crate::ui::rider_view`) and
    /// the race started from here goes on with (`RaceSetup::rand`).
    pub(crate) rand: ssx3_rider::rand::Rand,
    /// The screens drawn this frame (not under the fade's black, a movie or
    /// a video), which the rider views (`crate::ui::rider_view`) go with.
    pub(crate) ui_drawn: bool,
    lui: ssx3_formats::lui::Lui,
    strings: ui::Strings,
    fonts: [ssx3_hud::Metrics; 2],
    /// `FE_1.SSH`'s images, the fonts' atlases, the async loader's uploads
    /// (`ssx3_hud::fe_async`) and what is drawn.
    canvas: Canvas,
    /// Where `|` files are: `data/ui/mapgfx.big` (`0x1A35C8`).
    bigfile: std::path::PathBuf,
    /// The FEModule's mode base (its fade and its leave).
    mode: ModeBase,
    /// Passes since the race was asked for (`main_loop`'s switch: the next
    /// mode's load, then the FEModule's may-leave each pass).
    leaving: Option<u32>,
    /// Buttons pressed since the last tick on pads 0 and 1: next, previous,
    /// start, option, misc; the directions held and how long.
    pressed: [[bool; 7]; 2],
    held: [[bool; 4]; 2],
    /// The PC's keyboard as the console's USB keyboard (`cUsbKeyboard`,
    /// keyboard 0): its keys' ring (64, the oldest dropped), one taken a
    /// tick (`feuiinput_poll`), while the on-screen keyboard is up; and its
    /// Num Lock light, from off, which the keyboard's caps lock starts from
    /// ([`usb_key`]).
    usb_keys: std::collections::VecDeque<(i32, i32)>,
    num_lock: bool,
    /// The rider views' actions on pads 0 and 1 (`ui::Cam`), as sampled.
    cam: [ui::Cam; 2],
    repeat: [[u32; 4]; 2],
    script: Vec<(u32, String)>,
    pub(crate) ticks: u32,
    /// Real time not yet ticked.
    lag: f32,
    started: bool,
    /// The outfit data (`BOLTPS2.DAT`), for the outfit shop.
    bolt: Option<std::sync::Arc<ssx3_formats::rider::bolt::Bolt>>,
    /// The outfits' files' sizes for the outfit cache ([`outfit_sizes`]).
    outfit_sizes: std::sync::Arc<std::collections::HashMap<String, u32>>,
    /// The disc's files, and the last icons archive decoded (the outfit
    /// shop's pictures, `ssx3_hud::charequip::Picture`).
    pub(crate) root: std::path::PathBuf,
    icons: Option<(String, Vec<ssx3_formats::ssh::Image>)>,
    /// The FEModule's movies (`crate::ui::movie::Boot`: the boot's and the
    /// title's attract loop), and a reward gallery's video or a bonus
    /// trailer playing (`cFEStateVideoPlayer`).
    boot: crate::ui::movie::Boot,
    video: Option<crate::ui::movie::Movie>,
}

impl Fe {
    /// The front end's strings (the slot's default name, for the
    /// `unlocks` and `cheats` mods' career, `crate::mods::unlocks`).
    pub(crate) fn strings(&self) -> &ui::Strings {
        &self.strings
    }

    /// A movie of the FEModule's plays or is pending (`crate::ui::movie::Boot`),
    /// which holds the front end's music paused.
    pub(crate) fn movie_covers(&self) -> bool {
        self.boot.covers()
    }
}

#[derive(Component)]
struct FeCamera;

/// Which of the screens' layers a front-end 2D camera draws, around the
/// rider views' (`fit`).
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Band {
    Under,
    Bucket,
    Over,
}

/// Where the front end resumes when it is entered again (gp−0x172C, which
/// the lodge overlay's Yes sets to 39 and `femodule_first_state` reads).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resume(pub u32);

impl Resume {
    pub const LODGE: Resume = Resume(ssx3_hud::frontend::id::LODGE);
}

/// The strings in a language (the options word's bits 22–24: 0 American,
/// 1 French, 2 German, 3 Spanish): the common table, and the front end's,
/// the credits' and the online terms' that `0x195C18` loads
/// (the game manager's `+0x8C` and its `+0x1C`).
fn load_strings(extracted: &std::path::Path, language: u32) -> ui::Strings {
    locale_strings(extracted, &["CMN", "FE", "CR", "TOS"], language)
}

/// The string tables `tables` (`CMN`, `FE`, `OV`, …) in a language (the
/// options word's bits 22–24, [`load_strings`]).
pub(crate) fn locale_strings(extracted: &std::path::Path, tables: &[&str], language: u32) -> ui::Strings {
    let lang = ["AMER", "FREN", "GRMN", "SPAN"].get(language as usize).copied().unwrap_or("AMER");
    ui::Strings(tables.iter().filter_map(|t| ssx3_formats::data::read(extracted.join(format!("DATA/LOCALE/{t}{lang}.LOC"))).ok().and_then(|d| ssx3_formats::loc::parse(&d).ok())).collect())
}

/// The FEModule's load (`femodule_load`, `0x1A1EF8`): `FE.LUI` and
/// `FE_1.SSH`, the strings (the common table and the front end's, in
/// English), the fonts; then the title.
fn load(mut commands: Commands, args: Res<crate::Args>, mut images: ResMut<Assets<Image>>, loaded: Option<Res<Fe>>, career: Res<crate::save::Career>) {
    if loaded.is_some() {
        return;
    }
    let extracted = std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted"));
    let read = |p: &str| ssx3_formats::data::read(extracted.join(p)).map_err(|e| format!("{p}: {e}"));
    let lui = match read("DATA/UI/FE.LUI").and_then(|d| ssx3_formats::lui::parse(&d).map_err(|e| e.to_string())) {
        Ok(l) => l,
        Err(e) => {
            error!("no front end: {e}");
            return;
        }
    };
    let sfn = |name: &str| read(&format!("DATA/FONTS/{name}.SFN")).ok().and_then(|d| ssx3_formats::sfn::parse(&d).ok());
    let (Some(fefont), Some(hudfont)) = (sfn("FEFONT"), sfn("HUDFONT")) else {
        error!("no front end: the fonts");
        return;
    };
    let fe_images = read("DATA/UI/FE_1.SSH").ok().and_then(|d| ssx3_formats::ssh::decode(&d).ok()).unwrap_or_default();
    let canvas = Canvas {
        images: crate::ui::canvas::ssh_images(&mut images, &extracted.join("DATA/UI/FE_1.SSH"), fe_images),
        atlases: vec![crate::ui::canvas::font_atlas(&mut images, &fefont), crate::ui::canvas::font_atlas(&mut images, &hudfont)],
        crisp: crate::mods::crisp_ui::Crisp::of("FE"),
        ..Canvas::default()
    };
    let strings = load_strings(extracted, career.options >> 22 & 7);
    let fonts = [ssx3_hud::Metrics::new(&fefont), ssx3_hud::Metrics::new(&hudfont)];
    let names = read("DATA/BE/CHARDB.DBL").map(|d| ssx3_hud::overlay::first_names(&d)).unwrap_or_default();
    let mut fe = {
        let ctx = ui::Ctx { lui: &lui, strings: &strings, fonts: [&fonts[0], &fonts[1]] };
        // The pads present (`fe_mainmenu_update` counts them; set each
        // frame by `read_input` from the devices' ports).
        Frontend::new(&ctx, names, 1)
    };
    // What the rider details' rooms read: the paths and the rewards file.
    fe.set_room_tables(ssx3_hud::rooms::Tables {
        paths: career.room_paths().unwrap_or([[[(-1, 0); 5]; 4]; 3]),
        names: read("DATA/BE/RWRDPS2.DAT").ok().and_then(|d| ssx3_hud::reward_list::RewardNames::parse(&d)).unwrap_or_default(),
    });
    // The uber tricks' slots, from the executable.
    if let Some(t) = ssx3_formats::release::load_exe(extracted).and_then(|exe| ssx3_hud::ubertricks::Tables::read(&exe)) {
        fe.set_uber_tables(t);
    }
    // The songs the radio offers.
    fe.set_songs(crate::audio::race_music::front_end_songs(&args));
    // The characters' full names (the bragging rights' players).
    fe.set_full_names(read("DATA/BE/CHARDB.DBL").map(|d| ssx3_hud::loading::full_names(&d)).unwrap_or_default());
    let script = std::env::var("SSX3_UI_KEYS").unwrap_or_default().split(',').filter_map(|s| s.split_once(':')).filter_map(|(t, k)| Some((t.trim().parse().ok()?, k.trim().to_string()))).collect();
    commands.insert_resource(Fe {
        rand: ssx3_rider::rand::Rand::default(),
        fe,
        lui,
        strings,
        fonts,
        canvas,
        bigfile: extracted.join("DATA/UI/MAPGFX.BIG"),
        mode: ModeBase::default(),
        leaving: None,
        pressed: [[false; 7]; 2],
        usb_keys: std::collections::VecDeque::new(),
        num_lock: false,
        held: [[false; 4]; 2],
        cam: [ui::Cam::default(); 2],
        repeat: [[0; 4]; 2],
        script,
        ticks: 0,
        lag: 0.0,
        started: false,
        bolt: read("DATA/CHAR/BOLTPS2.DAT").ok().and_then(|d| ssx3_formats::rider::bolt::parse(&d).ok()).map(std::sync::Arc::new),
        outfit_sizes: std::sync::Arc::new(outfit_sizes(extracted)),
        root: extracted.to_path_buf(),
        icons: None,
        boot: crate::ui::movie::Boot::default(),
        video: None,
        ui_drawn: false,
    });
}

/// `femodule_load`'s calls on the load's progress (`0x1A1EF8`, the game
/// manager's `+0x38`): the rate 3.5, then its four targets, as its
/// loading screen (FELoad, or StartScreen at boot) ticks. The port's
/// resources are loaded (or kept from the first load) by [`load`] at once,
/// so each of the load's steps takes a frame (`docs/deviations.md`, *The
/// load screens*).
fn load_progress(load: Option<ResMut<crate::mode::ModeLoad>>) {
    use ssx3_hud::loading::{Ease, FE_RATE, FE_TARGETS};
    let Some(mut load) = load else { return };
    if load.done {
        return;
    }
    let stage = usize::from(load.stage);
    if stage == 0 {
        load.calls.push(Ease::Init(FE_RATE));
    }
    load.calls.push(Ease::Target(FE_TARGETS[stage]));
    load.stage += 1;
    load.done = stage + 1 == FE_TARGETS.len();
}

/// The FEModule entered (`femodule_enter`): the first time as loaded, and
/// after a race the module again (`Frontend::reenter`); its 2D camera.
fn enter(mut commands: Commands, fe: Option<ResMut<Fe>>, race: Option<Res<crate::mode::RaceSetup>>, career: Res<crate::save::Career>, resume: Option<Res<Resume>>, mut entered: Local<bool>) {
    commands.insert_resource(ClearColor(Color::BLACK));
    // The screens' items by layer around the rider views' buckets
    // (`crate::ui::rider_view::ViewBucket`): every layer while no view is drawn,
    // else those below the views' layer; the views' layer (after the
    // views); the rest (after the views' emitters).
    for band in [Band::Under, Band::Bucket, Band::Over] {
        let order = match band {
            Band::Under => 0,
            Band::Bucket => crate::ui::rider_view::ORDER + 1,
            Band::Over => crate::ui::rider_view::ORDER + 3,
        };
        commands.spawn((
            Camera2d,
            FeCamera,
            band,
            crate::render::gs::gs_compositing(),
            Camera { order, clear_color: if band == Band::Under { ClearColorConfig::Default } else { ClearColorConfig::None }, is_active: band == Band::Under, ..default() },
            Projection::Orthographic(OrthographicProjection { scaling_mode: ScalingMode::FixedVertical { viewport_height: 480.0 }, ..OrthographicProjection::default_2d() }),
            Tonemapping::None,
        ));
    }
    let Some(mut fe) = fe else { return };
    let fe = &mut *fe;
    // A tool's start: `SSX3_FE_AT=39` enters the front end at that state
    // (the resume word's, as after the lodge's Yes), for screenshots.
    let tool_at = if *entered { None } else { std::env::var("SSX3_FE_AT").ok().and_then(|v| v.parse::<u32>().ok()) };
    let resume = resume.map(|r| r.0).or(tool_at);
    // Entered again, or the first time with a resume (`--circuit` starts in
    // the race).
    if std::mem::replace(&mut *entered, true) || resume.is_some() {
        let ctx = ui::Ctx { lui: &fe.lui, strings: &fe.strings, fonts: [&fe.fonts[0], &fe.fonts[1]] };
        // Where it resumes (gp−0x172C), which then returns to 0.
        let at = resume.unwrap_or(0);
        commands.remove_resource::<Resume>();
        fe.fe = fe.fe.reenter_at(&ctx, at);
        // The back end's setup as the races left it (the map over a race
        // writes NewRace too: Next Event).
        if let Some(setup) = race.and_then(|r| r.frontend.clone()) {
            fe.fe.set_setup(setup);
        }
    }
    career_views(fe, &career);
    // The named combinations' names and parts, which the career stats
    // spell.
    fe.fe.set_combos(
        (0..25)
            .map(|id| {
                use ssx3_rider::trick_name::Descriptor;
                (Descriptor::combo(id).name(), Descriptor::combo_parts(id).map(|d| d.name()).unwrap_or_default())
            })
            .collect(),
    );
    fe.started = false;
    fe.pressed = [[false; 7]; 2];
    fe.lag = 0.0;
    fe.mode = ModeBase::default();
    fe.leaving = None;
}

/// The sizes of the riders' part and texture files (`DATA/CHAR/*.BIG`'s
/// members), by the names the Bolt items give them, lower case
/// (`data/char/mdlps2.big|moby_topa.mpf`): what the outfit cache counts.
fn outfit_sizes(extracted: &std::path::Path) -> std::collections::HashMap<String, u32> {
    let mut sizes = std::collections::HashMap::new();
    let Ok(dirs) = ssx3_formats::data::read_dir(extracted.join("DATA/CHAR")) else { return sizes };
    for dir in dirs.flatten().filter(|d| ssx3_formats::data::is_dir(d.path())) {
        let big = dir.file_name().to_string_lossy().to_ascii_lowercase();
        for file in ssx3_formats::data::read_dir(dir.path()).into_iter().flatten().flatten() {
            let size = ssx3_formats::data::len(file.path()).map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX));
            sizes.insert(format!("data/char/{big}|{}", file.file_name().to_string_lossy().to_ascii_lowercase()), size);
        }
    }
    sizes
}

/// What the front end shows of the career in memory: given as it is
/// entered, and again after the memory card screens load a profile or the
/// options, or start a new game.
pub(crate) fn career_views(fe: &mut Fe, career: &crate::save::Career) {
    // Where World Circuit starts each character: the career in memory's
    // last places (none without a profile: a new career).
    let places = std::array::from_fn(|c| career.card.profile.as_ref().and_then(|p| p.last_place(c)).map(|e| e as u8));
    fe.fe.set_last_places(places);
    // What the event select's map offers each character: its career's.
    fe.fe.set_careers(std::array::from_fn(|c| career.map_career(c).unwrap_or_default()));
    // The outfits and money the outfit shop shows: the career's.
    fe.fe.set_wardrobe(ssx3_hud::charequip::Wardrobe { bolt: fe.bolt.clone(), states: (0..10).map(|c| career.outfit_states(c)).collect(), money: std::array::from_fn(|c| career.money(c)), sizes: fe.outfit_sizes.clone() });
    // The stats the character select shows and the lodge sells, and the
    // record's `+0x27C` the lodge reads (no extra characters owned: the
    // rewards' ownership isn't read here).
    let view: [([i32; 7], u32); 10] = std::array::from_fn(|c| career.front_end(c));
    fe.fe.set_stats(view.map(|v| v.0));
    // The rooms' view of each character's career; an extra character owned
    // (`0x157810` > 0) opens the cheat characters.
    let records: Vec<_> = (0..10).map(|c| career.room_record(c)).collect();
    let cheats = std::array::from_fn(|c| records[c].owned[5] > 0);
    fe.fe.set_places(view.map(|v| v.1), cheats);
    fe.fe.set_records(records);
    // The options word and the slots' controller settings, which the
    // options' screens show and change.
    fe.fe.set_options(career.options);
    fe.fe.set_controls(career.controls);
    fe.fe.set_screen_pos(career.screen_pos.0, career.screen_pos.1);
    // The slots' names (the nickname's).
    fe.fe.set_slot_names([career.slot_name(&fe.strings, 0), career.slot_name(&fe.strings, 1)]);
    // What the memory card holds, for its screens.
    fe.fe.set_card(career.card_view(&fe.strings));
}

/// The FEModule left for a race: its camera and drawing taken down (its
/// data kept for the way back).
fn leave(mut commands: Commands, fe: Option<ResMut<Fe>>, cameras: Query<Entity, With<FeCamera>>) {
    for e in &cameras {
        commands.entity(e).despawn();
    }
    if let Some(mut fe) = fe {
        // `femodule_may_leave`: the movies stopped, the pending cleared.
        fe.boot.leave(&mut commands);
        if let Some(v) = fe.video.take() {
            v.stop(&mut commands);
        }
        for e in fe.canvas.entities().collect::<Vec<_>>() {
            commands.entity(e).despawn();
        }
        fe.canvas.clear();
    }
}

/// The 640 × 480 space over the display the options' screen mode is for
/// (`crate::render::screen::fit_2d`): a change in Options → Game shows at once.
///
/// The rider views draw into the frame in their layer's bucket
/// (`femodule_draw`: the views, then `ui_engine_draw`): with a view drawn
/// the 2D camera under them keeps the items below that layer and the one
/// over them the rest (each item sits at its layer's depth, `crate::ui::canvas`,
/// so the split is the planes'), and the views' camera takes the display's
/// place as the screens do.
#[allow(clippy::type_complexity)]
fn fit(
    frame: Res<crate::render::present::Frame>,
    screen: Res<crate::render::screen::Screen>,
    bucket: Res<crate::ui::rider_view::ViewBucket>,
    mut cameras: Query<(&mut Camera, &mut Projection, &GlobalTransform, &Band), (With<FeCamera>, Without<crate::ui::rider_view::ViewCamera>)>,
    mut views: Query<&mut Camera, With<crate::ui::rider_view::ViewCamera>>,
) {
    /// The 2D cameras' reach either side of them (`default_2d`'s planes).
    const REACH: f32 = 1000.0;
    for (mut c, mut p, at, &band) in &mut cameras {
        crate::render::screen::fit_2d(&frame, &screen.display, &mut c, &mut p);
        let on = band == Band::Under || bucket.0.is_some();
        if c.is_active != on {
            c.is_active = on;
        }
        // An item at layer L lies at L + its order × 1e-5 (`Canvas::draw`):
        // a layer's items from just under L to just under L + 1. The
        // planes take the depths from the camera.
        let z = at.translation().z;
        let edge = |l: i32| z - (l as f32 - 5e-6);
        let (near, far) = match (bucket.0, band) {
            (None, _) => (-REACH, REACH),
            (Some(l), Band::Under) => (edge(l), z + REACH),
            (Some(l), Band::Bucket) => (edge(l + 1), edge(l)),
            (Some(l), Band::Over) => (z - REACH, edge(l + 1)),
        };
        let differs = matches!(&*p, Projection::Orthographic(o) if o.near != near || o.far != far);
        if differs && let Projection::Orthographic(o) = &mut *p {
            o.near = near;
            o.far = far;
        }
    }
    for mut c in &mut views {
        let (at, size) = screen.display.picture(frame.at, frame.rect.max(UVec2::ONE));
        crate::render::screen::set_viewport(&mut c, Some(bevy::camera::Viewport { physical_position: at, physical_size: size, ..default() }));
    }
}

/// The UI's buttons this frame (`DATA/CONFIG/INPUT.MAP`), kept for the
/// next tick.
fn read_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut typed: MessageReader<bevy::input::keyboard::KeyboardInput>,
    pads: Query<(Entity, &Gamepad)>,
    args: Res<crate::Args>,
    fe: Option<ResMut<Fe>>,
) {
    let Some(mut fe) = fe else { return };
    // The PC's keyboard is the USB keyboard while the on-screen keyboard is
    // up (the console's USB keyboard isn't a pad: `INPUT.MAP` reads the
    // pads alone), else pad 0's buttons.
    let usb = fe.fe.keyboard_up();
    for k in typed.read() {
        if k.state != bevy::input::ButtonState::Pressed || k.repeat {
            continue;
        }
        if k.key_code == KeyCode::NumLock {
            fe.num_lock = !fe.num_lock;
        }
        // The arrows and Escape stay the pad's D-pad and Start (below), so
        // the on-screen keyboard's cursor moves and its keys press as with
        // a pad; the rest type.
        let pad_key = matches!(k.key_code, KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::ArrowLeft | KeyCode::ArrowRight | KeyCode::Escape);
        if usb && !pad_key && let Some(key) = usb_key(k) {
            if fe.usb_keys.len() == 64 {
                fe.usb_keys.pop_front();
            }
            fe.usb_keys.push_back(key);
        }
    }
    if !usb {
        fe.usb_keys.clear();
    }
    // Each device's directions held and buttons pressed: the keyboard, then
    // the gamepads in a fixed order (a Pro Controller among them,
    // `crate::procon`).
    // The keyboard's right stick is J, L, I and K, as in a race; L1 and R1
    // held Q and E.
    let key = |k: KeyCode| f32::from(u8::from(keys.pressed(k)));
    let arrows = [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight].map(|k| keys.pressed(k));
    let mut devices: Vec<([bool; 4], [bool; 7], ui::Cam)> = if usb {
        // The on-screen keyboard up: the PC keyboard's arrows and Escape
        // still the pad's (its letters, Q and E among them, typed).
        vec![(arrows, [false, false, keys.just_pressed(KeyCode::Escape), false, false, false, false], ui::Cam::default())]
    } else {
        vec![(
            arrows,
            [keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space), keys.just_pressed(KeyCode::Backspace), keys.just_pressed(KeyCode::Escape), false, false, keys.just_pressed(KeyCode::KeyE), keys.just_pressed(KeyCode::KeyQ)],
            cam_values(Vec2::new(key(KeyCode::KeyL) - key(KeyCode::KeyJ), key(KeyCode::KeyI) - key(KeyCode::KeyK)), key(KeyCode::KeyQ), key(KeyCode::KeyE)),
        )]
    };
    if !args.no_pad {
        let mut pads: Vec<_> = pads.iter().collect();
        pads.sort_by_key(|(e, _)| *e);
        for (_, pad) in pads {
            let stick = stick_directions(pad.left_stick());
            let held = [GamepadButton::DPadUp, GamepadButton::DPadDown, GamepadButton::DPadLeft, GamepadButton::DPadRight].map(|b| pad.pressed(b));
            let held = std::array::from_fn(|i| held[i] || stick[i]);
            let pressed = [GamepadButton::South, GamepadButton::North, GamepadButton::Start, GamepadButton::West, GamepadButton::East, GamepadButton::RightTrigger, GamepadButton::LeftTrigger].map(|b| pad.just_pressed(b));
            let cam = cam_values(pad.right_stick(), pad.get(GamepadButton::LeftTrigger).unwrap_or(0.0), pad.get(GamepadButton::RightTrigger).unwrap_or(0.0));
            devices.push((held, pressed, cam));
        }
    }
    // Each device into its port, as in the race (`crate::ride::device_port`),
    // and the ports with a controller counted (`fe_mainmenu_update`).
    let gamepads = devices.len() - 1;
    fe.fe.set_pads_present(crate::ride::ports_present(gamepads, args.players == 2));
    fe.held = [[false; 4]; 2];
    fe.cam = [ui::Cam::default(); 2];
    for (d, (held, pressed, cam)) in devices.into_iter().enumerate() {
        let Some(p) = crate::ride::device_port(d, gamepads, args.players == 2) else { continue };
        let c = &mut fe.cam[p];
        (c.zoom, c.rotate, c.pan) = (c.zoom + cam.zoom, c.rotate + cam.rotate, c.pan + cam.pan);
        for (h, x) in fe.held[p].iter_mut().zip(held) {
            *h |= x;
        }
        for (latch, x) in fe.pressed[p].iter_mut().zip(pressed) {
            *latch |= x;
        }
    }
}

/// A PC key as the USB keyboard library hands it (`usbkb_read_key`: a
/// code and a character, −1 for none), as `fe_keyboard_input` (`0x1CDBE0`)
/// reads them: Backspace 8, Tab 9, Enter 0xD, Shift 0x10, Caps Lock 0x14,
/// Escape 0x1B, the arrows 0x25–0x28 (left, up, right, down), F1–F10
/// 0x70–0x79, any other the character typed (ASCII). (The library's
/// conversion, Sony's, isn't read: these are the codes the keyboard takes.)
fn usb_key(k: &bevy::input::keyboard::KeyboardInput) -> Option<(i32, i32)> {
    use bevy::input::keyboard::Key;
    let code = match k.key_code {
        KeyCode::Backspace => 8,
        KeyCode::Tab => 9,
        KeyCode::Enter | KeyCode::NumpadEnter => 0xD,
        KeyCode::ShiftLeft | KeyCode::ShiftRight => 0x10,
        KeyCode::CapsLock => 0x14,
        KeyCode::Escape => 0x1B,
        KeyCode::ArrowLeft => 0x25,
        KeyCode::ArrowUp => 0x26,
        KeyCode::ArrowRight => 0x27,
        KeyCode::ArrowDown => 0x28,
        KeyCode::F1 => 0x70,
        KeyCode::F2 => 0x71,
        KeyCode::F3 => 0x72,
        KeyCode::F4 => 0x73,
        KeyCode::F5 => 0x74,
        KeyCode::F6 => 0x75,
        KeyCode::F7 => 0x76,
        KeyCode::F8 => 0x77,
        KeyCode::F9 => 0x78,
        KeyCode::F10 => 0x79,
        _ => {
            // Space types its character (winit names it apart).
            if k.logical_key == Key::Space {
                return Some((-1, 0x20));
            }
            let Key::Character(s) = &k.logical_key else { return None };
            let mut chars = s.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else { return None };
            return (c.is_ascii() && !c.is_ascii_control()).then_some((-1, c as i32));
        }
    };
    Some((code, -1))
}

/// A stick's four directions as buttons (`LStickU`, `LStickD`,
/// `LStickL`, `LStickR`: `INPUT.MAP`'s `UIUp = DPadU.repeat ||
/// LStickU.repeat` and the rest): the axis as the pad's byte (0–255, 128
/// centred, up and left small), a direction on when its value, (79 − v) ×
/// 255 / 79 or (v − 176) × 255 / 79 in integers, is above 0 (`docs/code/
/// system.md`, *The sticks*: outside 79–176). `v` is −1 to 1, up positive.
pub fn stick_directions(v: Vec2) -> [bool; 4] {
    let byte = |x: f32| (128.0 + x * 127.5).round().clamp(0.0, 255.0) as i32;
    let on = |b: i32| [(79 - b) * 255 / 79 > 0, (b - 176) * 255 / 79 > 0];
    let ([up, down], [left, right]) = (on(byte(-v.y)), on(byte(v.x)));
    [up, down, left, right]
}

/// The rider views' actions from a right stick (−1 to 1, up positive) and
/// L1's and R1's values (`DATA/CONFIG/INPUT.MAP`: `UICamZoom = L1 − R1`,
/// `UICamRotate = RStickR − RStickL`, `UICamPan = RStickU − RStickD`), the
/// stick's values as `ps2pad_read` gives them (`ssx3_race::pad::stick_axis`).
fn cam_values(right: Vec2, l1: f32, r1: f32) -> ui::Cam {
    let (left, rightward) = ssx3_race::pad::stick_axis(-right.x);
    let (up, down) = ssx3_race::pad::stick_axis(right.y);
    ui::Cam { zoom: l1 - r1, rotate: rightward - left, pan: up - down }
}

/// The FEModule's tick at 60 a second (one a frame for a screenshot).
#[allow(clippy::too_many_arguments)]
fn tick(
    mut commands: Commands,
    time: Res<Time>,
    args: Res<crate::Args>,
    fe: Option<ResMut<Fe>>,
    mut images: ResMut<Assets<Image>>,
    library: Res<crate::audio::library::Library>,
    mut next: ResMut<NextState<crate::mode::AppState>>,
    mut career: ResMut<crate::save::Career>,
    mut fe_music: Option<ResMut<crate::audio::race_music::FeMusic>>,
    mut position: ResMut<crate::render::screen::Position>,
    (online, mut overlay): (Res<crate::mods::online_menu::OnlineStatus>, ResMut<crate::ui::overlay::Overlay>),
) {
    let Some(mut fe) = fe else { return };
    let fe = &mut *fe;
    // The `online` mod's seam: the main menu's Online item live, its words
    // the room's state (`docs/online.md`, *In the front end*).
    fe.fe.set_online(crate::mods::on(&args, ssx3_mods::Mod::Online).then(|| crate::mods::online_menu::menu_words(&online)));
    // `main_loop`'s switch once PreGameLoad is the next mode: its load (a
    // pass), done (a pass), then the FEModule's may-leave each pass
    // (`femodule_may_leave`: the mode base's, 12 ticks) before the swap.
    if let Some(passes) = fe.leaving.as_mut() {
        *passes += 1;
        if *passes > 2 && fe.mode.may_leave() {
            // `gameloadscreen_load`: out of the lodge (gp−0x1718, read and
            // cleared) its own screen.
            let loading = if fe.fe.take_out_of_lodge() { crate::ui::loadscreen::Loading::out_of_lodge() } else { crate::ui::loadscreen::Loading::to_race() };
            commands.insert_resource(loading);
            next.set(crate::mode::AppState::Loading);
            return;
        }
    }
    let n = if args.screenshot.is_some() {
        1
    } else {
        fe.lag = (fe.lag + time.delta_secs()).min(0.25);
        let n = (fe.lag * 60.0) as u32;
        fe.lag -= n as f32 / 60.0;
        n
    };
    for _ in 0..n {
        fe.ticks += 1;
        // The frame after a movie (`+0xB5ADC`, cleared by the draw).
        if fe.boot.after {
            continue;
        }
        // `femodule_tick`: the mode base's tick first.
        fe.mode.tick();
        let mut pressed = std::mem::take(&mut fe.pressed);
        let mut held = fe.held;
        let mut cam = fe.cam;
        // A script's key on pad 0, or with `p2` on pad 1 (`40:p2next`);
        // `typeABC` types those characters on the PC keyboard, one a tick
        // (the USB keyboard's queue, while the on-screen keyboard is up).
        let mut typed = Vec::new();
        for (_, k) in fe.script.iter().filter(|(t, _)| *t == fe.ticks) {
            if let Some(text) = k.strip_prefix("type") {
                typed.extend(text.chars().map(|c| (-1, c as i32)));
                continue;
            }
            // The PC keyboard's Enter and Backspace as typed keys.
            if k == "kenter" || k == "kback" {
                typed.push((if k == "kenter" { 0xD } else { 8 }, -1));
                continue;
            }
            let (p, k) = match k.strip_prefix("p2") {
                Some(k) => (1, k),
                None => (0, k.as_str()),
            };
            match k {
                "next" => pressed[p][0] = true,
                "back" => pressed[p][1] = true,
                "start" => pressed[p][2] = true,
                "square" => pressed[p][3] = true,
                "circle" => pressed[p][4] = true,
                "r1" => pressed[p][5] = true,
                "l1" => pressed[p][6] = true,
                "up" => held[p][0] = true,
                "down" => held[p][1] = true,
                "left" => held[p][2] = true,
                "right" => held[p][3] = true,
                // The right stick held full over for the tick, and L1, R1
                // held (the rider views' turn, height and zoom).
                "rleft" => cam[p].rotate -= 1.0,
                "rright" => cam[p].rotate += 1.0,
                "rup" => cam[p].pan += 1.0,
                "rdown" => cam[p].pan -= 1.0,
                "l1held" => cam[p].zoom += 1.0,
                "r1held" => cam[p].zoom -= 1.0,
                _ => {}
            }
        }
        // The movies (`crate::ui::movie::Boot`), timed by the ticks (the EE
        // timer's milliseconds); the intro is skipped by `UIStart` or
        // `UINext` (Start, Cross).
        let now_ms = i64::from(fe.ticks) * 1000 / 60;
        let audible = args.screenshot.is_none();
        let movies = fe.root.join("DATA/MOVIES");
        fe.boot.skip_any = crate::mods::on(&args, crate::mods::Mod::SkipMovies);
        // `shop-preview`'s seams in the shop (off: the game's).
        let shop = crate::mods::on(&args, crate::mods::Mod::ShopPreview);
        fe.fe.set_shop_mod(ssx3_hud::charequip::ShopMod { preview: shop, equip_question: ssx3_mods::shop_preview::equip_question(shop, &args.mod_options) });
        fe.boot.english = career.options >> 22 & 7 == 0;
        if fe.boot.tick(&movies, now_ms, audible, pressed.iter().any(|b| b[0] || b[2]), &mut commands, &mut images, &library) == crate::ui::movie::BootTick::Hold {
            continue;
        }
        // The movie player's step (`fe_movie_update`'s `movie_player_tick`,
        // `cFEStateVideoPlayer` on the stack, `ssx3_hud::frontend::Video`),
        // its end status given the state, whose update then closes it.
        if fe.fe.video_playing() {
            let ended = fe.video.as_mut().is_none_or(|v| !v.tick(now_ms, &mut images));
            fe.fe.set_video_ended(ended);
        }
        // The USB keyboard's key waiting, one a tick (`feuiinput_poll`).
        if fe.fe.keyboard_up() {
            fe.usb_keys.extend(typed);
        }
        let usb_key = fe.usb_keys.pop_front();
        fe.fe.set_usb_caps(fe.num_lock);
        // Each pad's directions repeat (25 ticks, then every 12).
        let mut pads = [ui::Input::default(); 2];
        for p in 0..2 {
            let mut dirs = [false; 4];
            for i in 0..4 {
                fe.repeat[p][i] = if held[p][i] { fe.repeat[p][i] + 1 } else { 0 };
                let r = fe.repeat[p][i];
                dirs[i] = r == 1 || (r >= 25 && (r - 25) % 12 == 0);
            }
            // `UINext` is Cross or Start.
            let b = pressed[p];
            pads[p] = ui::Input { dirs, select: false, next: b[0] || b[2], previous: b[1], option: b[3], misc: b[4], r1: b[5], l1: b[6], cam: cam[p], key: usb_key };
        }
        // The states that don't read the pads apart hear either.
        let input = ui::Input {
            dirs: std::array::from_fn(|i| pads[0].dirs[i] || pads[1].dirs[i]),
            select: false,
            next: pads[0].next || pads[1].next,
            previous: pads[0].previous || pads[1].previous,
            option: pads[0].option || pads[1].option,
            misc: pads[0].misc || pads[1].misc,
            r1: pads[0].r1 || pads[1].r1,
            l1: pads[0].l1 || pads[1].l1,
            cam: ui::Cam { zoom: pads[0].cam.zoom + pads[1].cam.zoom, rotate: pads[0].cam.rotate + pads[1].cam.rotate, pan: pads[0].cam.pan + pads[1].cam.pan },
            key: usb_key,
        };
        let any = pressed.iter().flatten().any(|&p| p) || held.iter().flatten().any(|&h| h) || pads.iter().any(|p| p.cam != ui::Cam::default());
        {
            let ctx = ui::Ctx { lui: &fe.lui, strings: &fe.strings, fonts: [&fe.fonts[0], &fe.fonts[1]] };
            fe.fe.set_pad_inputs(pads);
            fe.fe.tick(&ctx, &input, any);
        }
        // Its UI sounds are taken and played by `crate::audio`.
        upload(fe, &mut images);
        for r in fe.fe.take_requests() {
            match r {
                // `cPreGameLoadScreen` the next mode (`crate::ui::loadscreen`).
                Request::StartRace if !fe.started => {
                    fe.started = true;
                    start_race(&args, fe, &mut commands, career.replay.take());
                    fe.leaving = Some(0);
                }
                Request::Unported(what) => warn!("the front end: {what} isn't ported"),
                // The `online` mod's Online item: its tab over the menu.
                Request::Online => {
                    overlay.open = true;
                    overlay.tab = crate::ui::overlay::Tab::Online;
                }
                // The intro asked for by the title's attract loop (gp−0x1724).
                Request::Movie(m) => fe.boot.pending |= u32::from(m),
                // The outfit shop's change, into player 1's profile.
                Request::Outfit { player: 0, character, states, money } => {
                    let name = career.slot_name(&fe.strings, 0);
                    career.set_outfit(&name, usize::from(character), &states);
                    career.set_purchase(&name, usize::from(character), money, None);
                }
                // Attributes bought in the lodge.
                Request::Stats { player: 0, character, stats, money } => {
                    let name = career.slot_name(&fe.strings, 0);
                    career.set_purchase(&name, usize::from(character), money, Some(stats));
                }
                // The nickname (NewPlayer's slot name, committed).
                Request::Name { player: 0, name } => career.slot_name = Some(name),
                // The cheat character (the race's model isn't swapped:
                // `docs/deviations.md`).
                Request::Cheat { player: 0, id } => career.cheat_character = id,
                // The audio options' mode for the character, and the sound
                // object's (`music_set_radio_mode` outside a race only keeps
                // it; `charsel` plays on).
                Request::RadioMode { player: 0, mode } => {
                    let name = career.slot_name(&fe.strings, 0);
                    let c = usize::from(fe.fe.setup_now().characters[0]);
                    career.set_character_radio(&name, c, mode);
                    career.radio_mode = mode;
                }
                // The radio's songs and playlist for the character, its
                // money after buying; the race's music reads the playlist
                // from the record.
                Request::Songs { player: 0, character, owned, playlist, money } => {
                    let name = career.slot_name(&fe.strings, 0);
                    career.set_songs(&name, usize::from(character), owned, playlist);
                    career.set_purchase(&name, usize::from(character), money, None);
                }
                // A cheat code: profile 0's characters given it, and the
                // rooms' view of the career read again.
                Request::CheatCode(c) => {
                    let name = career.slot_name(&fe.strings, 0);
                    let songs = crate::audio::race_music::front_end_songs(&args).len();
                    if !career.apply_cheat(&name, c, songs) {
                        warn!("the front end: cheat {c:?} isn't given (no profile)");
                    }
                    let records: Vec<_> = (0..10).map(|c| career.room_record(c)).collect();
                    let view: [([i32; 7], u32); 10] = std::array::from_fn(|c| career.front_end(c));
                    fe.fe.set_places(view.map(|v| v.1), std::array::from_fn(|c| records[c].owned[5] > 0));
                    fe.fe.set_records(records);
                }
                // A gallery's purchase.
                Request::Reward { player: 0, character, kind, index, money } => {
                    let name = career.slot_name(&fe.strings, 0);
                    career.grant_reward(&name, usize::from(character), kind, index);
                    career.set_purchase(&name, usize::from(character), money, None);
                }
                // The movie player's setup (`fe_movie_play`): a gallery's
                // video (`data/movies/intro.mpc`, `mtnalive.mpc`) or a bonus
                // trailer, with no separate audio; the music paused.
                Request::Video(file) => {
                    if let Some(m) = fe_music.as_deref_mut() {
                        m.video = true;
                    }
                    if let Some(v) = fe.video.take() {
                        v.stop(&mut commands);
                    }
                    let name = file.rsplit(['/', '\\']).next().unwrap_or_default();
                    let now_ms = i64::from(fe.ticks) * 1000 / 60;
                    fe.video = crate::ui::movie::Movie::open(&crate::ui::movie::find(&fe.root.join("DATA/MOVIES"), name), now_ms, args.screenshot.is_none(), &mut commands, &mut images, &library);
                }
                // `fe_movie_finish` and the exit: the player stopped, the
                // music resumed.
                Request::VideoEnd => {
                    if let Some(m) = fe_music.as_deref_mut() {
                        m.video = false;
                    }
                    if let Some(v) = fe.video.take() {
                        v.stop(&mut commands);
                    }
                }
                Request::ViewReward { kind, index } => info!("the front end: reward {index} of kind {kind} viewed (no viewer for this kind)"),
                // The uber tricks' assignments and purchases.
                Request::Tricks { player: 0, character, records, money } => {
                    let name = career.slot_name(&fe.strings, 0);
                    career.set_tricks(&name, usize::from(character), &records);
                    career.set_purchase(&name, usize::from(character), money, None);
                }
                // The radio's preview (`music_preview`) and its Back's
                // event, on the front end's music.
                Request::SongPreview(song) => {
                    if let Some(m) = fe_music.as_deref_mut() {
                        m.preview(song);
                    }
                }
                Request::MusicEvent(n) => {
                    if let Some(m) = fe_music.as_deref_mut() {
                        m.event(n);
                    }
                }
                // The memory card screens' work on the card file, and the
                // front end's view of the career after it.
                Request::Card(job) => {
                    career.card_job(&fe.strings, &job);
                    career_views(fe, &career);
                }
                // The screen position given the graphics manager (the
                // picture moved, `crate::render::screen::Position`), kept in the
                // options block when the popup keeps it.
                Request::ScreenPosition { x, y, kept } => {
                    position.set_if_neq(crate::render::screen::Position { x, y });
                    if kept {
                        career.screen_pos = (x, y);
                    }
                }
                // A new game (`newplayer_slot_reset`): slot 0's name and
                // career made new.
                Request::NewGame { player: 0 } => {
                    career.new_game();
                    career_views(fe, &career);
                }
                // The options' screens: the word (its sound settings given
                // the race's sound as it starts), the slots' controls.
                Request::Options(word) => career.options = word,
                Request::Controls(c) => career.controls = c,
                // A new language: the strings loaded again in it.
                Request::Language(lang) => {
                    fe.strings = load_strings(&fe.root, lang);
                    let ctx = ui::Ctx { lui: &fe.lui, strings: &fe.strings, fonts: [&fe.fonts[0], &fe.fonts[1]] };
                    fe.fe.refresh_strings(&ctx);
                }
                _ => {}
            }
        }
    }
}

/// The async loader's reads and uploads (`fe_async_start_load`, the
/// graphics manager's `+0x174` and `+0x194`): a `|` file from the map's
/// bigfile, its first image uploaded under the id the loader gave it; the
/// ids given back dropped.
fn upload(fe: &mut Fe, images: &mut Assets<Image>) {
    // The outfit shop's pictures (the outfit cache's files): an icon from
    // the character's icons archive by its name, or a preview's file, each
    // uploaded under its id in place of the last.
    for p in fe.fe.take_pictures() {
        let file = fe.root.join(p.file.replace('|', "/"));
        if fe.icons.as_ref().is_none_or(|(f, _)| *f != p.file) {
            let decoded = ssx3_formats::data::read(&file).ok().and_then(|d| ssx3_formats::ssh::decode(&d).ok()).unwrap_or_default();
            fe.icons = Some((p.file.clone(), decoded));
        }
        let found = fe.icons.as_ref().and_then(|(_, list)| match &p.image {
            Some(name) => list.iter().position(|i| i.short_name.chars().take(4).eq(name.chars())).map(|k| (k, &list[k])),
            None => list.first().map(|i| (0, i)),
        });
        fe.canvas.drop_loaded(p.id);
        match found {
            Some((k, i)) => {
                let t = crate::ui::canvas::image_keyed(images, i.width, i.height, i.rgba.clone(), || crate::mods::hd::key(&file, k));
                fe.canvas.loaded.push((p.id, t));
                fe.fe.picture_in(p.id, i.width, i.height);
            }
            None => warn!("the outfit shop: no picture {} {:?}", file.display(), p.image),
        }
    }
    let (loads, frees) = fe.fe.take_textures();
    for id in frees {
        fe.canvas.drop_loaded(id);
    }
    for (id, name) in loads {
        let file = fe.bigfile.join(name.trim_start_matches('|'));
        match crate::ui::canvas::ssh_image(images, &file) {
            Some(t) => fe.canvas.loaded.push((id, t)),
            None => warn!("the front end: no picture {}", file.display()),
        }
    }
}

/// The race set up with the front end's setup (NewRace and NewPlayer),
/// on the event's course, for the GameModule `crate::ui::loadscreen` loads.
///
/// With a replay loaded (the load replay, `replay_load_saved`), the race
/// is the replay's: built from the set-up its file keeps (the back end's
/// part) and watched ([`crate::game_replay::Watch`]).
fn start_race(args: &crate::Args, fe: &Fe, commands: &mut Commands, replay: Option<ssx3_save::replay::ReplayFile>) {
    if let Some(file) = replay {
        match ssx3_save::replay::ReplaySetup::from_bytes(&file.back_end) {
            Some(s) => {
                info!("the front end starts a saved replay (location {:?}, {:?})", s.location, s.rider);
                commands.insert_resource(crate::mode::RaceSetup { location: s.location, rider: s.rider, viewer: s.frontend.is_none(), frontend: s.frontend, rider2: None, arrive: false, rand: s.rand.map(|x| ssx3_rider::rand::Rand { x }) });
                commands.insert_resource(crate::game_replay::Watch(Some(file)));
                return;
            }
            None => warn!("the load replay: the file's set-up doesn't read"),
        }
    }
    let setup = fe.fe.setup_now();
    info!("the front end starts the game (mode {})", setup.mode);
    let mut race = race_setup(args, setup);
    race.rand = Some(fe.rand);
    commands.insert_resource(race);
}

/// The race a setup makes: the player's character's rider on the event's
/// course (the stream index's location named by its code, `Setup::course`).
pub fn race_setup(args: &crate::Args, setup: &ssx3_hud::frontend::Setup) -> crate::mode::RaceSetup {
    // The slot's cheat character (`0x147410`, `rider_override`): that extra
    // character's outfit over the character's, which it rides as.
    let base = RIDERS[usize::from(setup.characters[0]).min(9)];
    let rider = match crate::rider::EXTRA_RIDERS.get(usize::from(setup.overrides[0]).wrapping_sub(10)) {
        Some(over) => crate::rider::dressed(over, base),
        None => base.to_string(),
    };
    let sdb = std::path::Path::new(&args.world).with_extension("sdb");
    let locations = ssx3_formats::data::read(&sdb).ok().and_then(|d| ssx3_formats::world::sdb::location_names(&d).ok()).unwrap_or_default();
    let location = match locations.iter().position(|n| n.eq_ignore_ascii_case(setup.course())) {
        Some(k) => k as u8,
        None => {
            let k = args.ride.unwrap_or(8);
            warn!("the front end: no location {:?} for event {} ({}); racing location {k}", setup.course(), setup.event, setup.event_name());
            k
        }
    };
    info!("the race: {rider} at {} ({}, location {location})", setup.event_name(), setup.course());
    crate::mode::RaceSetup { location: Some(location), rider: Some(rider), frontend: Some(setup.clone()), viewer: false, rider2: None, arrive: false, rand: None }
}


/// The screens drawn (`femodule_draw`'s `ui_engine_draw`, `crate::ui::canvas`)
/// under the mode's fade (`mode_fade_draw`, `crate::mode::ModeFade`);
/// nothing but black at its full black.
#[allow(clippy::too_many_arguments)]
fn draw(mut commands: Commands, fe: Option<ResMut<Fe>>, mut sprites: Sprites, mut shapes: Shapes, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<ColorMaterial>>, mut fade: ResMut<crate::mode::ModeFade>, mut crisp: crate::mods::crisp_ui::CrispDraw) {
    let Some(mut fe) = fe else { return };
    let fe = &mut *fe;
    // `mode_fade_draw` first, on layer 31: under a movie's picture (drawn
    // on that layer after it) and the pending movie's black.
    fade.0 = if fe.boot.covers() { 0.0 } else { fe.mode.fade() };
    let mut out = ui::Output::default();
    // `femodule_draw`: the frame after a movie counted down; while a boot
    // movie plays, its picture alone (`crate::ui::movie`), black while one is
    // pending. The movie player's picture (`0x1D24B0`) is drawn over the
    // states under it, which stay drawn.
    fe.boot.after = false;
    fe.ui_drawn = !fe.mode.black() && !fe.boot.covers();
    if fe.ui_drawn {
        let ctx = ui::Ctx { lui: &fe.lui, strings: &fe.strings, fonts: [&fe.fonts[0], &fe.fonts[1]] };
        fe.fe.draw(&ctx, &mut out);
    }
    if let (Some(v), Some(before)) = (&fe.video, out.movie) {
        v.order(&mut commands, before);
    }
    // The players' draws (`movie_player_draw`): the frame each took shown.
    for m in fe.boot.playing.iter_mut().chain(fe.video.iter_mut()) {
        m.drawn();
    }
    fe.canvas.draw(&out, &mut commands, &mut sprites, &mut shapes, &mut meshes, &mut materials, &mut crisp);
}

#[cfg(test)]
mod stick_tests {
    use super::*;

    #[test]
    fn the_stick_is_a_direction_outside_the_dead_zone() {
        assert_eq!(stick_directions(Vec2::ZERO), [false; 4]);
        // Byte 79 (−0.384) is still dead; 78 (−0.392) is up.
        assert_eq!(stick_directions(Vec2::new(0.0, 0.384)), [false; 4]);
        assert_eq!(stick_directions(Vec2::new(0.0, 0.4)), [true, false, false, false]);
        // Byte 176 dead, 177 right.
        assert_eq!(stick_directions(Vec2::new(0.376, 0.0)), [false; 4]);
        assert_eq!(stick_directions(Vec2::new(0.39, -1.0)), [false, true, false, true]);
    }
}
