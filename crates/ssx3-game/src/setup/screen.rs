//! The first-run screen (`docs/install-plan.md`, step 3): shown before the
//! boot movies when the port has no game data. "Choose your SSX 3 disc
//! image": dropped on the window or picked with Browse (the system's file
//! dialog), checked ([`installer::check_image`]), then installed (the
//! default: the game's files extracted into a folder, with a progress bar,
//! cancellable and resumed by the next Install) or played from where it
//! is. Either way the settings file's `[game]` is written and the game
//! starts in the same app (`crate::mode::first_mode`).
//!
//! Drawn with `bevy_ui` and Bevy's own font, in the settings overlay's
//! colours: none of the game's assets are there yet. Mouse, keyboard
//! (arrows, Tab, Enter, Esc) and pads (the D-pad, South to choose, East
//! back).
//!
//! For tests and agents, environment variables drive it (the dialog can't
//! be clicked): `SSX3_SETUP_PICK=<image>` drops that file on the window;
//! `SSX3_SETUP_CHOOSE=install|image` then presses that button;
//! `SSX3_SETUP_CANCEL_AT=<0-1>` cancels the install that far into its
//! copying and quits; `SSX3_SETUP_SHOTS=<folder>` saves a screenshot of
//! each stage there (`1-choose.png`, `2-ready.png`, `3-install.png`,
//! `4-verify.png`) and `5-game.png` `SSX3_SETUP_AFTER` frames (900) into
//! the game, then quits.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::tasks::{IoTaskPool, Task, futures::check_ready};
use bevy::window::FileDragAndDrop;
use ssx3_formats::installer::{self, Ended, ImageError, Phase, Progress};

use super::{Pick, Setup, free_space, gb, space_still_needed, use_data};
use crate::mode::AppState;
use crate::settings::{GameSettings, Settings};

const BG: Color = Color::srgb(0.02, 0.03, 0.06);
const PANEL: Color = Color::srgba(0.04, 0.06, 0.11, 0.95);
const EDGE: Color = Color::srgba(0.35, 0.6, 0.95, 0.8);
const ACCENT: Color = Color::srgb(0.45, 0.72, 1.0);
const TEXT: Color = Color::srgb(0.93, 0.95, 0.98);
const DIM: Color = Color::srgb(0.62, 0.68, 0.78);
const ERROR: Color = Color::srgb(1.0, 0.5, 0.45);
const BUTTON: Color = Color::srgba(0.35, 0.6, 0.95, 0.10);
const BUTTON_FOCUS: Color = Color::srgba(0.25, 0.5, 0.9, 0.45);

pub struct SetupScreenPlugin;

impl Plugin for SetupScreenPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Setup), enter)
            .add_systems(Update, (take_drops, poll, input, hooks, build, restyle).chain().distributive_run_if(in_state(AppState::Setup)).distributive_run_if(resource_exists::<Screen>))
            .add_systems(Update, shot_after_start);
    }
}

/// Where the screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Stage {
    Choose,
    Checking,
    Ready,
    Installing,
}

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Action {
    Browse,
    Quit,
    Install,
    PlayImage,
    ChangeFolder,
    OtherImage,
    Cancel,
}

/// A dialog open: for which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Browse {
    Image,
    Folder,
}

struct Job {
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<std::io::Result<Ended>>,
}

#[derive(Resource)]
struct Screen {
    stage: Stage,
    image: Option<PathBuf>,
    /// The checked image's release.
    release: installer::Release,
    dir: PathBuf,
    error: Option<String>,
    note: Option<String>,
    focus: usize,
    dialog: Option<(Browse, Task<Option<PathBuf>>)>,
    check: Option<(PathBuf, JoinHandle<Result<installer::Release, ImageError>>)>,
    job: Option<Job>,
    /// What the install still needs on the disk (the Install button says).
    needed: u64,
    /// The tree drawn for (rebuilt when it changes).
    drawn: Option<u64>,
    /// Frames on the screen, and since the stage changed (the hooks').
    frames: u32,
    stage_frames: u32,
}

impl Screen {
    fn buttons(&self) -> Vec<(Action, String)> {
        match self.stage {
            Stage::Choose => vec![(Action::Browse, "Browse...".into()), (Action::Quit, "Quit".into())],
            Stage::Checking => Vec::new(),
            Stage::Ready => vec![
                (Action::Install, format!("Install (needs {}; the disc image isn't needed afterwards)", gb(self.needed))),
                (Action::PlayImage, "Play from the image (no install; keep the image where it is)".into()),
                (Action::ChangeFolder, "Change the install folder...".into()),
                (Action::OtherImage, "Choose another image".into()),
            ],
            Stage::Installing => vec![(Action::Cancel, "Cancel (what's done is kept: Install resumes)".into())],
        }
    }

    fn set_stage(&mut self, stage: Stage) {
        self.stage = stage;
        self.needed = space_still_needed(&self.dir, self.release);
        self.focus = 0;
        self.stage_frames = 0;
    }

    fn signature(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.stage, &self.image, &self.dir, &self.error, &self.note, self.dialog.is_some()).hash(&mut h);
        h.finish()
    }
}

#[derive(Component)]
struct SetupUi;
#[derive(Component)]
struct ButtonOf(usize);
#[derive(Component)]
struct ProgressFill;
#[derive(Component)]
struct ProgressText;

fn enter(mut commands: Commands, args: Res<crate::Args>) {
    let Some(setup) = args.setup.clone() else { return };
    let Setup { error, dir } = setup;
    commands.spawn((SetupUi, Camera2d, Camera { order: 1500, clear_color: ClearColorConfig::Custom(BG), ..default() }));
    let note = install_note(&dir);
    commands.insert_resource(Screen { stage: Stage::Choose, image: None, release: installer::Release::default(), dir, error, note, focus: 0, dialog: None, check: None, job: None, needed: 0, drawn: None, frames: 0, stage_frames: 0 });
}

/// What the install folder already holds, said.
fn install_note(dir: &Path) -> Option<String> {
    let m = installer::Manifest::load(dir);
    let n = m.files.len();
    match (n, m.done) {
        (0, _) => None,
        (_, true) => Some(format!("{} already holds an install ({n} files): Install checks it and keeps what's sound.", dir.display())),
        _ => Some(format!("An unfinished install is in {} ({n} files done): Install resumes it.", dir.display())),
    }
}

/// A file dropped on the window: checked as the image.
fn take_drops(mut drops: MessageReader<FileDragAndDrop>, mut screen: ResMut<Screen>) {
    for d in drops.read() {
        if let FileDragAndDrop::DroppedFile { path_buf, .. } = d
            && matches!(screen.stage, Stage::Choose | Stage::Ready)
        {
            start_check(&mut screen, path_buf.clone());
        }
    }
}

fn start_check(screen: &mut Screen, path: PathBuf) {
    let p = path.clone();
    let handle = std::thread::spawn(move || installer::check_image(&p));
    screen.check = Some((path, handle));
    screen.error = None;
    screen.set_stage(Stage::Checking);
}

/// The dialogs', the check's and the install's ends.
fn poll(mut commands: Commands, mut screen: ResMut<Screen>, mut settings: ResMut<Settings>) {
    screen.frames += 1;
    screen.stage_frames += 1;
    if let Some((what, task)) = &mut screen.dialog
        && let Some(picked) = check_ready(task)
    {
        let what = *what;
        screen.dialog = None;
        match (what, picked) {
            (Browse::Image, Some(p)) => start_check(&mut screen, p),
            (Browse::Folder, Some(p)) => {
                let empty = std::fs::read_dir(&p).is_ok_and(|mut d| d.next().is_none());
                screen.dir = if empty || p.join(installer::MANIFEST).is_file() { p } else { p.join("SSX 3 data") };
                screen.note = install_note(&screen.dir);
                screen.needed = space_still_needed(&screen.dir, screen.release);
            }
            (_, None) => {}
        }
    }
    if screen.check.as_ref().is_some_and(|(_, h)| h.is_finished()) {
        let (path, handle) = screen.check.take().unwrap();
        match handle.join().unwrap_or_else(|_| Err(ImageError::Unreadable("the check failed".into()))) {
            Ok(release) => {
                screen.image = Some(path);
                screen.release = release;
                screen.set_stage(Stage::Ready);
            }
            Err(e) => {
                screen.error = Some(format!("{}: {e}", path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())));
                screen.image = None;
                screen.set_stage(Stage::Choose);
            }
        }
    }
    if screen.job.as_ref().is_some_and(|j| j.handle.is_finished()) {
        let job = screen.job.take().unwrap();
        let result = job.handle.join().unwrap_or_else(|_| Err(std::io::Error::other("the install stopped")));
        match result {
            Ok(Ended::Done) => {
                let dir = screen.dir.clone();
                settings.game = GameSettings { data: Some(dir.clone()), iso: None };
                save(&settings);
                info!("installed in {}", dir.display());
                commands.queue(move |world: &mut World| begin(world, Pick::Dir(dir)));
            }
            Ok(Ended::Cancelled) => {
                screen.note = Some("Install paused: the files done are kept, and Install resumes it.".into());
                screen.set_stage(Stage::Ready);
                if std::env::var_os("SSX3_SETUP_CANCEL_AT").is_some() {
                    commands.queue(|world: &mut World| {
                        world.write_message(AppExit::Success);
                    });
                }
            }
            Err(e) => {
                screen.error = Some(format!("The install stopped: {e}"));
                screen.set_stage(Stage::Ready);
            }
        }
    }
}

fn save(settings: &Settings) {
    match settings.save() {
        Ok(true) => info!("[game] written to {}", settings.path.as_deref().unwrap_or(Path::new("?")).display()),
        Ok(false) => info!("[game] not written: the run has no settings file"),
        Err(e) => warn!("the settings file couldn't be written: {e}"),
    }
}

/// The game started on the data picked: the source made the process's,
/// the run's paths and what was read from the data at start-up (the
/// career's tables) made again, the screen taken down, the first mode
/// entered.
fn begin(world: &mut World, pick: Pick) {
    let mut args = world.resource::<crate::Args>().clone();
    match use_data(&pick, &args.world) {
        Ok(w) => args.world = w,
        Err(e) => {
            if let Some(mut s) = world.get_resource_mut::<Screen>() {
                s.error = Some(e);
                s.set_stage(Stage::Choose);
            }
            return;
        }
    }
    args.setup = None;
    crate::mods::hd::set_paths(&args);
    world.insert_resource(args);
    let career = crate::save::Career::from_world(world);
    world.insert_resource(career);
    let ui: Vec<Entity> = world.query_filtered::<Entity, With<SetupUi>>().iter(world).collect();
    for e in ui {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    world.remove_resource::<Screen>();
    if let Some(after) = std::env::var_os("SSX3_SETUP_SHOTS").map(PathBuf::from) {
        let frames = std::env::var("SSX3_SETUP_AFTER").ok().and_then(|v| v.parse().ok()).unwrap_or(900);
        world.insert_resource(ShotAfter { dir: after, frames });
    }
    if let Err(e) = world.run_system_cached(crate::mode::first_mode) {
        error!("the game couldn't start: {e}");
    }
}

/// A button pressed.
fn act(action: Action, screen: &mut Screen, settings: &mut Settings, commands: &mut Commands) {
    match action {
        Action::Browse | Action::OtherImage => {
            let task = IoTaskPool::get().spawn(async {
                rfd::AsyncFileDialog::new().set_title("Choose your SSX 3 disc image (PS2, PAL)").add_filter("PS2 disc image", &["iso", "ISO"]).add_filter("All files", &["*"]).pick_file().await.map(|f| f.path().to_path_buf())
            });
            screen.dialog = Some((Browse::Image, task));
        }
        Action::ChangeFolder => {
            let start = screen.dir.ancestors().find(|d| d.is_dir()).map(Path::to_path_buf);
            let task = IoTaskPool::get().spawn(async move {
                let mut d = rfd::AsyncFileDialog::new().set_title("Install SSX 3's files in...");
                if let Some(s) = start {
                    d = d.set_directory(s);
                }
                d.pick_folder().await.map(|f| f.path().to_path_buf())
            });
            screen.dialog = Some((Browse::Folder, task));
        }
        Action::Quit => {
            commands.queue(|world: &mut World| {
                world.write_message(AppExit::Success);
            });
        }
        Action::Install => {
            let Some(image) = screen.image.clone() else { return };
            let dir = screen.dir.clone();
            let needed = space_still_needed(&dir, screen.release);
            if let Some(free) = free_space(&dir)
                && free < needed
            {
                screen.error = Some(format!("Not enough space in {}: the install needs {}, and {} is free. Free some space, or change the folder.", dir.display(), gb(needed), gb(free)));
                return;
            }
            if let Err(e) = std::fs::create_dir_all(&dir) {
                screen.error = Some(format!("{} can't be made: {e}. Change the folder.", dir.display()));
                return;
            }
            let progress = Arc::new(Mutex::new(Progress::default()));
            let cancel = Arc::new(AtomicBool::new(false));
            let (p, c) = (progress.clone(), cancel.clone());
            let handle = std::thread::spawn(move || {
                let src = ssx3_formats::data::GameData::iso(&image)?;
                installer::install(&src, &dir, &c, |now| *p.lock().unwrap_or_else(|e| e.into_inner()) = now.clone())
            });
            screen.job = Some(Job { progress, cancel, handle });
            screen.error = None;
            screen.note = None;
            screen.set_stage(Stage::Installing);
        }
        Action::PlayImage => {
            let Some(image) = screen.image.clone() else { return };
            settings.game = GameSettings { data: None, iso: Some(image.clone()) };
            save(settings);
            commands.queue(move |world: &mut World| begin(world, Pick::Iso(image)));
        }
        Action::Cancel => {
            if let Some(j) = &screen.job {
                j.cancel.store(true, Ordering::Relaxed);
            }
        }
    }
}

/// Keys, pads and the mouse.
#[allow(clippy::too_many_arguments)]
fn input(
    mut commands: Commands,
    mut screen: ResMut<Screen>,
    mut settings: ResMut<Settings>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    buttons: Query<(&Interaction, &ButtonOf), Changed<Interaction>>,
) {
    if screen.dialog.is_some() {
        return;
    }
    let n = screen.buttons().len();
    let pad = |b: GamepadButton| pads.iter().any(|p| p.just_pressed(b));
    let mut pressed = None;
    for (i, b) in &buttons {
        match i {
            Interaction::Pressed => pressed = Some(b.0),
            Interaction::Hovered => screen.focus = b.0,
            Interaction::None => {}
        }
    }
    if n > 0 {
        let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        if keys.just_pressed(KeyCode::ArrowDown) || (keys.just_pressed(KeyCode::Tab) && !shift) || pad(GamepadButton::DPadDown) {
            screen.focus = (screen.focus + 1) % n;
        }
        if keys.just_pressed(KeyCode::ArrowUp) || (keys.just_pressed(KeyCode::Tab) && shift) || pad(GamepadButton::DPadUp) {
            screen.focus = (screen.focus + n - 1) % n;
        }
        if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) || keys.just_pressed(KeyCode::Space) || pad(GamepadButton::South) {
            pressed = Some(screen.focus.min(n - 1));
        }
    }
    // Back: from the choice to the image's, or the install cancelled.
    if keys.just_pressed(KeyCode::Escape) || pad(GamepadButton::East) {
        match screen.stage {
            Stage::Ready => {
                screen.image = None;
                screen.set_stage(Stage::Choose);
            }
            Stage::Installing => pressed = Some(0),
            _ => {}
        }
    }
    if let Some(k) = pressed
        && let Some(&(action, _)) = screen.buttons().get(k)
    {
        act(action, &mut screen, &mut settings, &mut commands);
    }
}

/// The test hooks (the module's notes).
fn hooks(mut commands: Commands, mut screen: ResMut<Screen>, mut settings: ResMut<Settings>, mut taken: Local<u8>) {
    let var = |k: &str| std::env::var_os(k);
    let shots = var("SSX3_SETUP_SHOTS").map(PathBuf::from);
    let mut shot = |name: &str, bit: u8| {
        if let Some(dir) = &shots
            && *taken & bit == 0
        {
            *taken |= bit;
            let _ = std::fs::create_dir_all(dir);
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(dir.join(name)));
        }
    };
    match screen.stage {
        Stage::Choose if screen.stage_frames == 20 && screen.error.is_some() => shot("1-refused.png", 64),
        Stage::Choose if screen.stage_frames == 20 => shot("1-choose.png", 1),
        Stage::Ready if screen.stage_frames == 20 => shot("2-ready.png", 2),
        Stage::Installing => {
            let p = screen.job.as_ref().map(|j| j.progress.lock().unwrap_or_else(|e| e.into_inner()).clone()).unwrap_or_default();
            if p.phase == Phase::Copying && p.fraction() >= 0.3 {
                shot("3-install.png", 4);
            }
            if p.phase == Phase::Verifying && p.fraction() >= 0.5 {
                shot("4-verify.png", 8);
            }
            if let Some(at) = var("SSX3_SETUP_CANCEL_AT").and_then(|v| v.to_str()?.parse::<f64>().ok())
                && p.phase == Phase::Copying
                && p.fraction() >= at
                && let Some(j) = &screen.job
            {
                j.cancel.store(true, Ordering::Relaxed);
            }
        }
        _ => {}
    }
    if screen.stage == Stage::Choose
        && screen.frames >= 30
        && screen.check.is_none()
        && *taken & 16 == 0
        && let Some(p) = var("SSX3_SETUP_PICK")
    {
        *taken |= 16;
        start_check(&mut screen, PathBuf::from(p));
    }
    if screen.stage == Stage::Ready
        && screen.stage_frames >= 30
        && *taken & 32 == 0
        && let Some(c) = var("SSX3_SETUP_CHOOSE")
    {
        *taken |= 32;
        let action = if c == "image" { Action::PlayImage } else { Action::Install };
        act(action, &mut screen, &mut settings, &mut commands);
    }
}

/// `SSX3_SETUP_SHOTS`: the game's picture some frames after it started, then quit.
#[derive(Resource)]
struct ShotAfter {
    dir: PathBuf,
    frames: u32,
}

fn shot_after_start(mut commands: Commands, after: Option<ResMut<ShotAfter>>) {
    let Some(mut after) = after else { return };
    if after.frames == 0 {
        return;
    }
    after.frames -= 1;
    if after.frames == 0 {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(after.dir.join("5-game.png"))).observe(|_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
            exit.write(AppExit::Success);
        });
    }
}

fn font(size: f32) -> TextFont {
    TextFont { font_size: bevy::text::FontSize::VMin(size), ..default() }
}

/// The screen's tree, built again when what it shows changes.
fn build(mut commands: Commands, mut screen: ResMut<Screen>, old: Query<Entity, (With<SetupUi>, With<Node>)>, camera: Query<Entity, (With<SetupUi>, With<Camera>)>) {
    let sig = screen.signature();
    if screen.drawn == Some(sig) {
        return;
    }
    screen.drawn = Some(sig);
    for e in &old {
        commands.entity(e).despawn();
    }
    let Ok(cam) = camera.single() else { return };
    let buttons = screen.buttons();
    let s = &*screen;
    commands
        .spawn((
            SetupUi,
            UiTargetCamera(cam),
            Node { width: percent(100.0), height: percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            BackgroundColor(BG),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: percent(86.0),
                    max_width: vmin(140.0),
                    padding: UiRect::all(vmin(3.5)),
                    border: UiRect::all(px(2.0)),
                    border_radius: BorderRadius::all(vmin(1.5)),
                    flex_direction: FlexDirection::Column,
                    row_gap: vmin(1.6),
                    ..default()
                },
                BorderColor::all(EDGE),
                BackgroundColor(PANEL),
            ))
            .with_children(|p| {
                p.spawn((Text::new("SSX 3"), font(7.0), TextColor(ACCENT)));
                p.spawn((Text::new("Choose your SSX 3 disc image (PS2, PAL)"), font(3.4), TextColor(TEXT)));
                let line = |p: &mut ChildSpawnerCommands, text: String, colour: Color, size: f32| {
                    p.spawn((Text::new(text), font(size), TextColor(colour)));
                };
                match s.stage {
                    Stage::Choose => line(p, "Drop the disc image (.iso) on this window, or Browse for it. The port reads your own copy of the game; it needs SSX 3 for the PS2: the PAL release (SLES-51697, version 1.00 or 2.00) or the North American one (SLUS-20772).".into(), DIM, 2.4),
                    Stage::Checking => line(p, format!("Checking {}...", s.check.as_ref().map_or(String::new(), |(p, _)| p.display().to_string())), DIM, 2.4),
                    Stage::Ready | Stage::Installing => {
                        line(p, format!("SSX 3, {}: {}", s.release, s.image.as_ref().map_or(String::new(), |p| p.display().to_string())), ACCENT, 2.4);
                        let free = free_space(&s.dir).map_or(String::new(), |f| format!(" ({} free)", gb(f)));
                        line(p, format!("Install folder: {}{free}", s.dir.display()), DIM, 2.2);
                    }
                }
                if s.stage == Stage::Installing {
                    p.spawn((Node { width: percent(100.0), height: vmin(3.2), border: UiRect::all(px(2.0)), border_radius: BorderRadius::all(vmin(0.8)), margin: UiRect::top(vmin(1.0)), overflow: Overflow::clip(), ..default() }, BorderColor::all(EDGE), BackgroundColor(BUTTON)))
                        .with_children(|bar| {
                            bar.spawn((ProgressFill, Node { width: percent(0.0), height: percent(100.0), ..default() }, BackgroundColor(ACCENT)));
                        });
                    p.spawn((ProgressText, Text::new("Reading the image..."), font(2.3), TextColor(TEXT)));
                }
                if let Some(e) = &s.error {
                    line(p, e.clone(), ERROR, 2.4);
                }
                if let Some(n) = &s.note {
                    line(p, n.clone(), DIM, 2.2);
                }
                if s.dialog.is_some() {
                    line(p, "(the file dialog is open)".into(), DIM, 2.2);
                }
                p.spawn(Node { flex_direction: FlexDirection::Column, row_gap: vmin(1.0), margin: UiRect::top(vmin(1.5)), ..default() }).with_children(|col| {
                    for (k, (_, label)) in buttons.iter().enumerate() {
                        col.spawn((
                            Button,
                            ButtonOf(k),
                            Node { padding: UiRect::axes(vmin(2.0), vmin(1.1)), border: UiRect::all(px(2.0)), border_radius: BorderRadius::all(vmin(0.8)), ..default() },
                            BorderColor::all(Color::NONE),
                            BackgroundColor(BUTTON),
                        ))
                        .with_children(|b| {
                            b.spawn((Text::new(label.clone()), font(2.6), TextColor(TEXT)));
                        });
                    }
                });
                line(p, "Mouse, keyboard (arrows, Enter, Esc) or pad (D-pad, A/Cross, B/Circle).".into(), DIM, 1.8);
            });
        });
}

/// The focused button, and the install's progress.
fn restyle(screen: Res<Screen>, mut buttons: Query<(&ButtonOf, &mut BackgroundColor, &mut BorderColor)>, mut fill: Query<&mut Node, With<ProgressFill>>, mut text: Query<&mut Text, With<ProgressText>>) {
    for (b, mut bg, mut edge) in &mut buttons {
        let focused = b.0 == screen.focus;
        bg.0 = if focused { BUTTON_FOCUS } else { BUTTON };
        *edge = BorderColor::all(if focused { ACCENT } else { Color::NONE });
    }
    let Some(job) = &screen.job else { return };
    let p = job.progress.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for mut n in &mut fill {
        n.width = percent((p.fraction() * 100.0) as f32);
    }
    let clock = |s: f64| format!("{}:{:02}", (s / 60.0) as u64, s as u64 % 60);
    let eta = p.eta().map_or(String::new(), |s| format!(" | {} left", clock(s)));
    let line = match p.phase {
        Phase::Listing => "Reading the image's archives...".to_string(),
        Phase::Copying => format!(
            "Copying: {} of {} files | {} written | {:.0} MB/s{eta}{}",
            p.files_done,
            p.files,
            gb(p.written),
            p.speed() / 1e6,
            if p.resumed_files > 0 { format!(" | {} files kept from before", p.resumed_files) } else { String::new() }
        ),
        Phase::Verifying => format!("Verifying: {} of {} files | {} of {} read | {:.0} MB/s{eta}", p.files_done, p.files, gb(p.stored_done), gb(p.stored), p.speed() / 1e6),
        Phase::Done => "Done. Starting the game...".to_string(),
    };
    for mut t in &mut text {
        if t.0 != line {
            t.0 = line.clone();
        }
    }
}
