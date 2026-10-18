//! The loading modes between the front end and a race
//! (`docs/code/gameflow.md`, *The modes around a race*;
//! `ssx3_hud::loading`): to a race, PreGameLoadScreen (the load indicator
//! on black) then cGameLoadScreen (`data/ui/gl`, Quick Play's `99QPEvent`:
//! the event, its course picture and the load's percentage) while the
//! GameModule loads; back, PreFELoad then FELoad (`data/ui/fl`, a hint and
//! the rider's picture) while the FEModule loads.
//!
//! `main_loop`'s switch (`ssx3_hud::loading::Switch`) runs once a frame
//! before the current mode's ticks (at most 12, the rest dropped), as the
//! game's does. The next module's load is the Bevy state entered, with
//! [`ModeHeld`] keeping its systems waiting until the loading screen may
//! leave (the load at 100 % and its mode base's 0.2 s): the race's runs on
//! over frames ([`ModeLoad`]: the world parsed on a thread, then a stage a
//! frame, `crate::world`), setting the progress as the GameModule's load
//! does, so the screen ticks and draws while it runs; the front end's
//! `OnEnter` loads in one frame (its resources kept after the first), and
//! its progress calls, the FEModule's, take a frame each
//! (`crate::ui::frontend`).

use crate::ui::canvas::{Canvas, CanvasItem, Shapes, Sprites};
use crate::mode::{AppState, ModeHeld, ModeLoad};
use bevy::camera::visibility::RenderLayers;
use bevy::camera::ScalingMode;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use ssx3_hud::loading::{self, Indicator, LoadScreen, ModeBase, Step, Switch};
use ssx3_hud::ui;

/// The render layer the loading modes draw on, over the race's views.
const LAYER: usize = 7;

pub struct LoadScreenPlugin;

impl Plugin for LoadScreenPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hints>().add_systems(OnEnter(AppState::Loading), enter).add_systems(Update, (run, loading_bank, overlay_sound).chain().run_if(resource_exists::<Loading>));
    }
}

/// An owner that hears nothing (StartScreen's card check takes no input).
struct Deaf;

impl ui::Owner for Deaf {
    fn element_event(&mut self, _: &ui::Ctx, _: &mut ui::Screen, _: usize, _: u32) {}

    fn menu_query(&mut self, _: usize, _: u32, _: u8) -> u32 {
        0
    }
}

/// The hint counter (gp−0x4D8), kept for the session.
#[derive(Resource, Default)]
struct Hints(u8);

/// The current loading mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// PreGameLoadScreen or PreFELoad: `+0x04` leaving (its may-leave).
    Pre { leaving: bool },
    /// cGameLoadScreen or FELoad.
    Screen,
    /// The boot's first mode, PreStartScreen (`prestart_new` `0x232318`,
    /// its tick `0x232338`): the indicator fading in, InitLoadScreen asked
    /// for at once; it may leave at once (`0x232468`).
    PreStart,
    /// InitLoadScreen (vtable `0x47D340`; its load the resident data,
    /// `ssx_game_load_resident`, which the port's start-up has done): the
    /// indicator in, StartScreen asked for (`initload_tick` `0x2324C0`);
    /// its may-leave (`0x232610`) sets `+0x08`, the indicator fading out,
    /// and lets go at alpha 0.
    InitLoad { leaving: bool },
    /// StartScreen (vtable `0x47D220`, `startscreen_load` `0x232A60`):
    /// `data/ui/su` on its own UI engine with the memory card check
    /// (`cFEStateMemCard`, [`ssx3_hud::memcard::StartCard`]), which asks for
    /// the FEModule once done; its tick the mode base's then the UI's
    /// (`0x232BF0`), its may-leave the mode base's (`0x232BD0`).
    Start,
}

/// What the loading screen's UI engine reads.
struct Ui {
    lui: ssx3_formats::lui::Lui,
    strings: ui::Strings,
    fonts: [ssx3_hud::Metrics; 2],
}

/// The loading modes as they run (a resource while one is current).
#[derive(Resource)]
pub struct Loading {
    /// To a race (PreGameLoad, cGameLoadScreen), else back to the front
    /// end (PreFELoad, FELoad).
    to_race: bool,
    /// The lodge's way: to a race out of it (gp−0x1718, which
    /// `gameloadscreen_load` reads and clears), or back into it (the front
    /// end's resume 39, which `feload_load` reads).
    lodge: bool,
    mode: Mode,
    /// A next mode asked for (`game_set_next_mode`).
    next: bool,
    switch: Switch,
    /// The manager's tick count (`+0x1C`).
    now: u32,
    indicator: Indicator,
    /// The loading screen's mode base and its UI.
    base: ModeBase,
    ui: Option<Ui>,
    screen: Option<LoadScreen>,
    canvas: Canvas,
    camera: Option<Entity>,
    /// The indicator's image and sprite.
    sprite: Option<Entity>,
    lag: f32,
    /// StartScreen's card check on its screen (`06cAutoload`), on the
    /// boot's way (PreStartScreen, InitLoadScreen, StartScreen).
    start: Option<(ssx3_hud::memcard::StartCard, ui::Screen)>,
    /// The overlay music's sound asked for (`music_overlay_sound`, as the
    /// screen enters) or stopped (`music_overlay_sound_stop`, as it
    /// leaves), and its voice (the sound object's `+0x62A8`).
    sound: Option<bool>,
    voice: Option<crate::audio::Voice>,
    /// The tick the current mode was entered at.
    since: u32,
    /// The `fast-loads` mod's: the screen kept black (and its music not
    /// started) until its load has run a while (`crate::mods::fast_loads`).
    hidden: bool,
    /// For the log: when the loading modes began, the module's load began
    /// and it was done (the real clock's seconds).
    clock: [Option<f64>; 3],
}

impl Loading {
    fn new(to_race: bool) -> Loading {
        Loading {
            to_race,
            lodge: false,
            mode: Mode::Pre { leaving: false },
            next: false,
            switch: Switch::default(),
            now: 0,
            indicator: Indicator::default(),
            base: ModeBase::default(),
            ui: None,
            screen: None,
            canvas: Canvas { layers: RenderLayers::layer(LAYER), ..Canvas::default() },
            camera: None,
            sprite: None,
            lag: 0.0,
            sound: None,
            voice: None,
            start: None,
            since: 0,
            hidden: false,
            clock: [None; 3],
        }
    }

    /// The boot's way to the front end (`main.md`, *The modes*):
    /// PreStartScreen, InitLoadScreen, StartScreen with the card check,
    /// then the FEModule.
    pub fn boot() -> Loading {
        Loading { mode: Mode::PreStart, ..Loading::new(false) }
    }

    /// The front end's way to a race: PreGameLoadScreen first.
    pub fn to_race() -> Loading {
        Loading::new(true)
    }

    /// `race_leave`'s way back: PreFELoad first.
    pub fn to_front_end() -> Loading {
        Loading::new(false)
    }

    /// The lodge's Return to Game: PreGameLoadScreen, then
    /// `cGameLoadStateOutLodge`.
    pub fn out_of_lodge() -> Loading {
        Loading { lodge: true, ..Loading::new(true) }
    }

    /// The lodge overlay's Yes: PreFELoad, then `cFELoadStateInLodge`.
    pub fn into_lodge() -> Loading {
        Loading { lodge: true, ..Loading::new(false) }
    }
}

/// The disc's files (`crate::ui::frontend`'s place for them).
fn extracted(args: &crate::Args) -> std::path::PathBuf {
    std::path::Path::new(&args.world).ancestors().nth(6).unwrap_or(std::path::Path::new("extracted")).to_path_buf()
}

/// The loading modes entered: their 2D camera over everything, black
/// behind; the load indicator's image (the shape at `0x47A748` in the
/// executable, `ssx_game_init`'s `load`) as a sprite.
fn enter(mut commands: Commands, args: Res<crate::Args>, loading: Option<ResMut<Loading>>, mut images: ResMut<Assets<Image>>) {
    let Some(mut loading) = loading else { return };
    let camera = commands
        .spawn((
            Camera2d,
            Camera { order: 10, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
            Projection::Orthographic(OrthographicProjection { scaling_mode: ScalingMode::Fixed { width: 640.0, height: 480.0 }, ..OrthographicProjection::default_2d() }),
            Tonemapping::None,
            RenderLayers::layer(LAYER),
        ))
        .id();
    loading.camera = Some(camera);
    let exe = ssx3_formats::data::read(extracted(&args).join("SLES_516.97")).ok();
    let image = exe.as_deref().and_then(|d| ssx3_formats::elf::Image::parse(d).ok()).and_then(|elf| {
        let shape = elf.read(0x47A748, 0x7E0)?.to_vec();
        let images = ssx3_formats::ssh::decode(&shape).ok()?;
        let i = images.iter().find(|i| i.short_name == "load").or(images.first())?;
        Some((i.width, i.height, i.rgba.clone()))
    });
    if let Some((w, h, rgba)) = image {
        let (handle, _) = crate::ui::canvas::image(&mut images, w, h, rgba);
        let sprite = commands.spawn((Sprite { image: handle, ..default() }, Anchor::CENTER, Transform::default(), Visibility::Hidden, CanvasItem, RenderLayers::layer(LAYER))).id();
        loading.sprite = Some(sprite);
    }
}

/// A loading screen's files (`gameloadscreen_load` `0x232CF8`, `feload_load`
/// `0x233310`): its `.LUI` and shape file, the fonts, the strings.
fn load_ui(root: &std::path::Path, images: &mut Assets<Image>, name: &str, canvas: &mut Canvas, language: u32) -> Option<Ui> {
    let read = |p: &str| ssx3_formats::data::read(root.join(p)).ok();
    let lui = ssx3_formats::lui::parse(&read(&format!("DATA/UI/{name}.LUI"))?).ok()?;
    let sfn = |n: &str| read(&format!("DATA/FONTS/{n}.SFN")).and_then(|d| ssx3_formats::sfn::parse(&d).ok());
    let (fefont, hudfont) = (sfn("FEFONT")?, sfn("HUDFONT")?);
    let shapes = read(&format!("DATA/UI/{name}_1.SSH")).and_then(|d| ssx3_formats::ssh::decode(&d).ok()).unwrap_or_default();
    canvas.images = crate::ui::canvas::ssh_images(images, &root.join(format!("DATA/UI/{name}_1.SSH")), shapes);
    canvas.atlases = vec![crate::ui::canvas::font_atlas(images, &fefont), crate::ui::canvas::font_atlas(images, &hudfont)];
    canvas.crisp.ui = name.to_string();
    // In the options' language (bits 22–24).
    let strings = crate::ui::frontend::locale_strings(root, &["CMN", "FE", "OV"], language);
    let fonts = [ssx3_hud::Metrics::new(&fefont), ssx3_hud::Metrics::new(&hudfont)];
    Some(Ui { lui, strings, fonts })
}

/// The screen's load: cGameLoadScreen's (`data/ui/gl`, `cGameLoadState` in
/// Quick Play with the course picture, `gameloadscreen_load_pics`) or
/// FELoad's (`data/ui/fl`, `cFELoadHintState` with the rider's picture,
/// `0x233518`).
fn load_screen(loading: &mut Loading, args: &crate::Args, setup: Option<&crate::mode::RaceSetup>, career: &crate::save::Career, hints: &mut Hints, images: &mut Assets<Image>) {
    // The set-up's mode (`0x535611`): the front end's, else Quick Play's
    // (the race's overlays take `--ride` as Quick Play).
    let mode = setup.and_then(|s| s.frontend.as_ref()).map_or(1, |f| f.mode);
    let root = extracted(args);
    let name = if loading.to_race { "GL" } else { "FL" };
    let Some(ui) = load_ui(&root, images, name, &mut loading.canvas, career.options >> 22 & 7) else {
        warn!("the loading screen: no {name}.LUI");
        return;
    };
    let fe = setup.and_then(|s| s.frontend.clone()).unwrap_or_default();
    let character = usize::from(fe.characters[0]).min(9);
    let ctx = ui::Ctx { lui: &ui.lui, strings: &ui.strings, fonts: [&ui.fonts[0], &ui.fonts[1]] };
    let mut picture = |file: std::path::PathBuf| {
        let t = crate::ui::canvas::ssh_image(images, &file);
        if t.is_none() {
            warn!("the loading screen: no picture {}", file.display());
        }
        t.map(|t| {
            loading.canvas.loaded.push((0, t));
            0
        })
    };
    let screen = if loading.lodge {
        // `gameloadscreen_load` out of the lodge (gp−0x1718),
        // `feload_load` into it (the resume 39).
        LoadScreen::lodge(&ctx, loading.to_race)
    } else if loading.to_race && mode == 0 && !matches!(fe.kind, 5 | 6) {
        // `gameloadscreen_load`: World Circuit outside the challenges,
        // cGameLoadStateConquer: the controller layout, player 0's
        // configuration (`0x147618(NewPlayer, 0)`, the controller options').
        LoadScreen::conquer(&ctx, career.controls[0].layout != 0)
    } else if loading.to_race && mode == 2 {
        // Multiplayer: `102MPMatch`, both players' stats and pictures
        // (`gameloadscreen_load_pics`: `charpic.big|<name>_small_flat.ssh`).
        // Player 1's stats are the career's, player 2's a new career's.
        let mut pics = [None; 2];
        let mut players: [loading::MpPlayer; 2] = Default::default();
        for p in 0..2 {
            let c = usize::from(fe.characters[p]).min(9);
            let file = root.join(format!("DATA/UI/CHARPIC.BIG/{}_small_flat.ssh", loading::CHARACTER_PICTURES[c]));
            match crate::ui::canvas::ssh_image(images, &file) {
                Some(t) => {
                    loading.canvas.loaded.push((p as u16, t));
                    pics[p] = Some(p as u16);
                }
                None => warn!("the loading screen: no picture {}", file.display()),
            }
            let stats = if p == 0 { career.stats(c) } else { ssx3_rider::stats::Stats::default() };
            let word = if p == 0 { fe.rules.flags } else { fe.rules.second };
            players[p] = loading::MpPlayer { stats: stats.points.map(|v| i32::from(v as i8)), level: stats.average_level() as i32, base: word >> 1 & 1 != 0 };
        }
        LoadScreen::mp_match(&ctx, fe.kind, fe.peak(), fe.event_name(), &players, pics)
    } else if loading.to_race {
        let pic = picture(root.join(format!("DATA/UI/COURSPIC.BIG/{}.ssh", loading::course_picture(fe.event))));
        let names = ssx3_formats::data::read(root.join("DATA/BE/CHARDB.DBL")).map(|d| loading::full_names(&d)).unwrap_or_default();
        let stats = career.stats(character);
        // The level 1 with the player's rules word's bit 1 (the bragging
        // rights' base character).
        let level = if fe.rules.flags >> 1 & 1 != 0 { 1 } else { stats.average_level() as i32 };
        let info = loading::EventInfo { event: fe.event, kind: fe.kind, rider: names.get(character).cloned().unwrap_or_default(), level };
        LoadScreen::game(&ctx, &info, fe.peak(), fe.event_name(), pic)
    } else if career.event_done && mode == 2
        && let Some(results) = career.mp_results
    {
        // `feload_load`: the event done in Multiplayer, `103MPStat` with
        // both players' pictures (`feload_load_pics(…, 2)`:
        // `charpic.big|<name>_small_flat.ssh` by each slot's character),
        // places, times and run statistics. Player 1's level is the
        // career's, player 2's a new career's (as `102MPMatch`'s).
        let mut pics = [None; 2];
        let mut players: [loading::MpStat; 2] = Default::default();
        for p in 0..2 {
            let c = usize::from(fe.characters[p]).min(9);
            let file = root.join(format!("DATA/UI/CHARPIC.BIG/{}_small_flat.ssh", loading::CHARACTER_PICTURES[c]));
            match crate::ui::canvas::ssh_image(images, &file) {
                Some(t) => {
                    loading.canvas.loaded.push((p as u16, t));
                    pics[p] = Some(p as u16);
                }
                None => warn!("the loading screen: no picture {}", file.display()),
            }
            let stats = if p == 0 { career.stats(c) } else { ssx3_rider::stats::Stats::default() };
            let (run, place, time, score) = results[p];
            players[p] = loading::MpStat {
                place: place as i32,
                level: stats.average_level() as i32,
                // The set-up's kind 0 or 5: the time; else the slot's
                // result, a trick event's score.
                result: if matches!(fe.kind, 0 | 5) { loading::MpResult::Time(time) } else { loading::MpResult::Score(score) },
                knockdowns: run.knockdowns as i32,
                wipeouts: run.wipeouts as i32,
                tricks: run.sequences as i32,
                handplants: run.handplants as i32,
                uber_tricks: run.uber_tricks as i32,
                uber_grinds: run.uber_grinds as i32,
            };
        }
        info!("FELoad: the players' statistics, {players:?}");
        LoadScreen::mp_stat(&ctx, &players, pics)
    } else if career.event_done && mode != 0 {
        // `feload_load`: with the `GameModeMan`'s event done (`+0x9C`)
        // outside World Circuit, `100QPStat` and no picture; the run's
        // statistics as the player's finish submitted them.
        let names = ssx3_formats::data::read(root.join("DATA/BE/CHARDB.DBL")).map(|d| loading::full_names(&d)).unwrap_or_default();
        let run = career.run_stats.map(|(r, _)| r).unwrap_or_default();
        let stat = loading::QpStat {
            rider: names.get(character).cloned().unwrap_or_default(),
            level: career.stats(character).average_level() as i32,
            knockdowns: run.knockdowns as i32,
            wipeouts: run.wipeouts as i32,
            uber_tricks: run.uber_tricks as i32,
            uber_grinds: run.uber_grinds as i32,
            handplants: run.handplants as i32,
            grab_time: run.grab_time,
            best_combo: run.best_combo as i32,
        };
        info!("FELoad: the run's statistics, {stat:?}");
        LoadScreen::qp_stat(&ctx, &stat)
    } else {
        let pic = picture(root.join(format!("DATA/UI/CHARPIC.BIG/{}_flat.ssh", loading::CHARACTER_PICTURES[character])));
        LoadScreen::hint(&ctx, &mut hints.0, pic)
    };
    loading.screen = screen;
    loading.ui = Some(ui);
}

/// The loading screens' bank (`sound_load_loading_bank` `0x28F428`, from
/// `sound_construct`: `data/audio/LoadingScreen.bnk` into bank 13 at boot,
/// kept for the session; the port's banks are made anew with each race
/// and front end, so it is loaded again when it's wanted and missing).
const LOADING_BANK: u8 = 13;

fn loading_bank(args: Res<crate::Args>, loading: Option<Res<Loading>>, mut sounds: ResMut<crate::audio::Sounds>) {
    if loading.is_none_or(|l| l.sound != Some(true)) || args.screenshot.is_some() || sounds.has_bank(LOADING_BANK) {
        return;
    }
    let path = extracted(&args).join("DATA/AUDIO/AUDIO.BIG/data/audio/LoadingScreen.bnk");
    if !sounds.load_bank(LOADING_BANK, &path) {
        info!("sound: no LoadingScreen.bnk");
    }
}

/// `music_overlay_sound` (`0x28F490`, from `gameloadscreen_enter` and
/// `feload_enter`): bank 13's sound 0 unplaced at volume 127 in the
/// music's category (`sound_mix_scalar(1)`), its voice kept.
fn overlay_sound(loading: Option<ResMut<Loading>>, mut audio: crate::audio::Audio, mixer: Res<crate::audio::Mixer>) {
    let Some(mut loading) = loading else { return };
    if loading.sound.take() == Some(true) {
        loading.voice = audio.play_unplaced(LOADING_BANK, 0, &mixer, ssx3_audio::mix::cat::MUSIC, 0, 127, 1.0);
    }
}

/// A frame of `main_loop` while a loading mode is current: the switch, the
/// mode's ticks, its draw.
#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    args: Res<crate::Args>,
    time: Res<Time<Real>>,
    state: Res<State<AppState>>,
    mut next_state: ResMut<NextState<AppState>>,
    loading: ResMut<Loading>,
    setup: Option<Res<crate::mode::RaceSetup>>,
    mut mode_load: Option<ResMut<ModeLoad>>,
    mut hints: ResMut<Hints>,
    mut career: ResMut<crate::save::Career>,
    mut images: ResMut<Assets<Image>>,
    (frame, screen, mut fade): (Res<crate::render::present::Frame>, Res<crate::render::screen::Screen>, ResMut<crate::mode::ModeFade>),
    mut projections: Query<(&mut Camera, &mut Projection)>,
    (mut sprites, mut shapes, mut meshes, mut materials, mut crisp): (Sprites, Shapes, ResMut<Assets<Mesh>>, ResMut<Assets<ColorMaterial>>, crate::mods::crisp_ui::CrispDraw),
) {
    let loading = loading.into_inner();
    let target = if loading.to_race { AppState::Race } else { AppState::FrontEnd };
    // The `fast-loads` mod's cuts (none with it off).
    let fast = crate::mods::fast_loads::Fast::of(&args);
    let clock = time.elapsed_secs_f64();
    loading.clock[0].get_or_insert(clock);
    // The progress as the next module's load sets it, then the switch
    // (step 2): the load done once its mode is entered and, for the race,
    // its stages have run (`crate::world`'s).
    if let Some(l) = mode_load.as_mut() {
        for call in l.calls.drain(..) {
            loading.switch.progress.apply(call, loading.now);
        }
    }
    let loaded = match loading.mode {
        Mode::Pre { .. } | Mode::PreStart | Mode::InitLoad { .. } => true,
        Mode::Screen | Mode::Start => *state.get() == target && mode_load.as_ref().is_none_or(|l| l.done),
    };
    if loaded && loading.clock[1].is_some() {
        loading.clock[2].get_or_insert(clock);
    }
    let (mode, base, indicator) = (&mut loading.mode, &mut loading.base, &loading.indicator);
    let ran = loading.now.wrapping_sub(loading.since);
    // With `fast-loads` the indicator's fades and the base's way back to
    // black are cut (`Fast::indicator_done`, `Fast::base_done`: never
    // with the mod off).
    let step = loading.switch.step(loading.next, loaded, loading.now, |progress| match mode {
        // `0x2326E8`, `0x232720`: leaving; once the indicator is out.
        Mode::Pre { leaving } => {
            *leaving = true;
            indicator.gone() || fast.indicator_done(ran)
        }
        // `loadscreen_may_leave` (`0x231C60`): at 100 %, then the base's.
        Mode::Screen => progress.done() && (base.may_leave() || fast.base_done(base.timer)),
        Mode::PreStart => true,
        Mode::InitLoad { leaving } => {
            *leaving = true;
            indicator.gone() || fast.indicator_done(ran)
        }
        Mode::Start => base.may_leave() || fast.base_done(base.timer),
    });
    if step == Step::Swap {
        loading.since = loading.now;
    }
    match (step, loading.mode) {
        (Step::Load, Mode::Pre { .. }) => load_screen(loading, &args, setup.as_deref(), &career, &mut hints, &mut images),
        // InitLoadScreen's swap in: the mode asked for no further.
        (Step::Swap, Mode::PreStart) => {
            loading.mode = Mode::InitLoad { leaving: false };
            loading.next = false;
        }
        // StartScreen's load (`startscreen_load`): `data/ui/su`, and the
        // card check pushed (`fe_startcard_new`, its setup `0x186BC0`:
        // `06cAutoload` with its thread 0, `mc messages` hidden).
        (Step::Load, Mode::InitLoad { .. }) => {
            let root = extracted(&args);
            match load_ui(&root, &mut images, "SU", &mut loading.canvas, career.options >> 22 & 7) {
                Some(ui) => {
                    let check = ui.lui.screen("06cAutoload").map(|data| {
                        let ctx = ui::Ctx { lui: &ui.lui, strings: &ui.strings, fonts: [&ui.fonts[0], &ui.fonts[1]] };
                        let mut screen = ui::Screen::new(&ctx, &data);
                        screen.play(0, false);
                        let check = ssx3_hud::memcard::StartCard::new();
                        check.setup(&mut screen);
                        (check, screen)
                    });
                    loading.start = check;
                    loading.ui = Some(ui);
                }
                None => warn!("the start screen: no SU.LUI"),
            }
        }
        // StartScreen's enter (`0x232B70`): its ticks from 0, the clear
        // colour black.
        (Step::Swap, Mode::InitLoad { .. }) => {
            loading.mode = Mode::Start;
            loading.next = false;
            loading.base = ModeBase::default();
            // Without its screen the check can't run: the card loaded at
            // once and the FEModule asked for.
            if loading.start.is_none() {
                career.startup_load();
                loading.next = true;
            }
        }
        // The module's load: its state entered, held till this screen goes.
        (Step::Load, Mode::Screen | Mode::Start) => {
            loading.clock[1] = Some(clock);
            loading.clock[2] = None;
            commands.insert_resource(ModeHeld);
            commands.insert_resource(ModeLoad::default());
            next_state.set(target);
        }
        // cGameLoadScreen's or FELoad's enter (`0x233138`, `0x2337A0`): the
        // GameModule or the FEModule the next mode, the overlay music's
        // sound started.
        // With `fast-loads` the screen stays black and its music unstarted
        // until its load has run a while (the ticks below).
        (Step::Swap, Mode::Pre { .. }) => {
            loading.mode = Mode::Screen;
            loading.next = true;
            loading.hidden = fast.after.is_some();
            if !loading.hidden {
                loading.sound = Some(true);
            }
        }
        (Step::Swap, Mode::Start) => {
            if let Some(began) = loading.clock[0] {
                info!("loading: the boot's loading modes and card check in {:.2} s", clock - began);
            }
            commands.remove_resource::<ModeHeld>();
            commands.remove_resource::<ModeLoad>();
            commands.remove_resource::<Loading>();
            for e in loading.canvas.entities().chain(loading.camera).chain(loading.sprite) {
                commands.entity(e).despawn();
            }
            return;
        }
        // The module enters: the loading modes taken down, the overlay
        // music's sound stopped over 1 s (`gameloadscreen_leave`
        // `0x2331C0`, `feload_leave` `0x233808`).
        (Step::Swap, Mode::Screen) => {
            if let Some(v) = loading.voice.take() {
                v.stop_over(1.0);
            }
            let [Some(began), load, done] = loading.clock else { unreachable!("set on the first pass") };
            let load = load.zip(done).map_or(0.0, |(a, b)| b - a);
            info!(
                "loading: {} in {:.2} s (the module's load {:.2} s){}",
                if loading.to_race { "to the race" } else { "to the front end" },
                clock - began,
                load,
                if loading.hidden { ", its screen never shown" } else { "" }
            );
            commands.remove_resource::<ModeHeld>();
            commands.remove_resource::<ModeLoad>();
            commands.remove_resource::<Loading>();
            for e in loading.canvas.entities().chain(loading.camera).chain(loading.sprite) {
                commands.entity(e).despawn();
            }
            return;
        }
        _ => {}
    }
    // The ticks (step 3): at 60 a second (one a frame for a screenshot), at
    // most 12 a frame.
    let n = if args.screenshot.is_some() {
        1
    } else {
        loading.lag += time.delta_secs();
        let n = (loading.lag * 60.0) as u32;
        loading.lag -= n as f32 / 60.0;
        if n > loading::MAX_TICKS {
            loading.lag = 0.0;
            loading::MAX_TICKS
        } else {
            n
        }
    };
    for _ in 0..n {
        loading.now += 1;
        match &mut loading.mode {
            // `0x232868`, `0x232940`: the indicator, and the next loading
            // screen asked for at once (none pending: the swap clears it).
            Mode::Pre { leaving } | Mode::InitLoad { leaving } => {
                loading.indicator.tick(*leaving);
                loading.next = true;
            }
            Mode::PreStart => {
                loading.indicator.tick(false);
                loading.next = true;
            }
            // `startscreen_tick`: the mode base's tick, then the UI
            // engine's: the card check's update (its loads done on the
            // card file, its end asking for the FEModule) and the screen.
            Mode::Start => {
                loading.base.tick();
                if let (Some(ui), Some((check, screen))) = (&loading.ui, loading.start.as_mut()) {
                    let ctx = ui::Ctx { lui: &ui.lui, strings: &ui.strings, fonts: [&ui.fonts[0], &ui.fonts[1]] };
                    let view = career.card_view(&ui.strings);
                    let newest = career.newest_profile();
                    for out in check.update(&ctx, screen, &view, newest) {
                        match out {
                            ssx3_hud::memcard::Out::Job(job) => career.card_job(&ui.strings, &job),
                            ssx3_hud::memcard::Out::Finish(_) => loading.next = true,
                            _ => {}
                        }
                    }
                    screen.tick(&ctx, &mut Deaf);
                }
            }
            // `0x2332E0`, `0x233948`: the UI's tick, then the base's.
            Mode::Screen => {
                if let (Some(ui), Some(screen)) = (&loading.ui, loading.screen.as_mut()) {
                    let ctx = ui::Ctx { lui: &ui.lui, strings: &ui.strings, fonts: [&ui.fonts[0], &ui.fonts[1]] };
                    screen.tick(&ctx, loading.switch.progress.value);
                }
                loading.base.tick();
                // `fast-loads`: black while the load is young; once it has
                // run the mod's while, the screen fades in as the game's
                // and its music starts (a load done first leaves unseen).
                if loading.hidden {
                    if loading.switch.phase == 1 && fast.after.is_some_and(|a| loading.now.wrapping_sub(loading.since) >= a) {
                        loading.hidden = false;
                        loading.sound = Some(true);
                    } else {
                        loading.base.timer = ModeBase::default().timer;
                    }
                }
            }
        }
    }
    // The draw: the indicator (`0x232758`, `0x2327E0`), or the screen unless
    // at the fade's full black (`0x233268`, `0x2338D0`).
    if let Some((mut c, mut p)) = loading.camera.and_then(|c| projections.get_mut(c).ok()) {
        crate::render::screen::fit_2d(&frame, &screen.display, &mut c, &mut p);
    }
    // `mode_fade_draw` in cGameLoadScreen's, FELoad's and StartScreen's
    // draws; the plain modes draw none.
    fade.0 = if matches!(loading.mode, Mode::Screen | Mode::Start) { loading.base.fade() } else { 0.0 };
    let mut out = ui::Output::default();
    if loading.mode == Mode::Screen
        && !loading.base.black()
        && let (Some(ui), Some(screen)) = (&loading.ui, loading.screen.as_mut())
    {
        let ctx = ui::Ctx { lui: &ui.lui, strings: &ui.strings, fonts: [&ui.fonts[0], &ui.fonts[1]] };
        screen.draw(&ctx, &mut out);
    }
    // StartScreen's draw (`0x232C80`): the UI engine unless at the fade's
    // full black.
    if loading.mode == Mode::Start
        && !loading.base.black()
        && let (Some(ui), Some((_, screen))) = (&loading.ui, loading.start.as_mut())
    {
        let ctx = ui::Ctx { lui: &ui.lui, strings: &ui.strings, fonts: [&ui.fonts[0], &ui.fonts[1]] };
        screen.draw(&ctx, &mut out);
    }
    loading.canvas.draw(&out, &mut commands, &mut sprites, &mut shapes, &mut meshes, &mut materials, &mut crisp);
    if let Some(e) = loading.sprite
        && let Ok((mut sprite, mut transform, mut visibility)) = sprites.get_mut(e)
    {
        let (centre, half, alpha) = loading.indicator.sprite();
        // The plain modes' draws (`prestart_draw`, `initload_draw`
        // `0x232588`, PreGameLoad's and PreFELoad's): the indicator.
        let shown = matches!(loading.mode, Mode::Pre { .. } | Mode::PreStart | Mode::InitLoad { .. }) && alpha > 0.0;
        *visibility = if shown { Visibility::Visible } else { Visibility::Hidden };
        sprite.custom_size = Some(Vec2::new(half[0] * 2.0, half[1] * 2.0));
        sprite.color = Color::srgba(1.0, 1.0, 1.0, alpha);
        transform.translation = Vec3::new(centre[0] - 320.0, 240.0 - centre[1], 100.0);
    }
}
