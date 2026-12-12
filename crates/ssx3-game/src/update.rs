//! The port's updates (`docs/updates.md`), the port's own as its display
//! settings are: nothing here is the game's, and nothing touches the
//! simulation.
//!
//! In a player's run (`Args::updates`: a settings file, not a reproducible
//! or background run) the first start asks whether the port may look for a
//! newer version (it contacts the internet); the answer is kept in the
//! settings file (`[updates] check`). If allowed, each start reads the
//! release feed on a thread of its own (a quiet failure on any error or
//! after 10 s), and a newer release whose `latest.json` verifies against
//! the key built in is offered in a small notice: yes downloads the zip,
//! checks it against the signed size and SHA-256, swaps the exe
//! (`ssx3_update::swap`) and starts it again with the same arguments; any
//! failure is said and the exe stays as it was. The previous exe (`.old`)
//! goes at the next start.
//!
//! A developer's build in a Cargo target folder never updates itself
//! unless `SSX3_UPDATE_DEV=1`. For rehearsals: `--update-url` names the
//! feed, `SSX3_UPDATE_KEY=<file>` checks it with another public key (a
//! throwaway one), `SSX3_UPDATE_ACCEPT=1` answers yes to the questions.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use bevy::input::InputSystems;
use bevy::prelude::*;
use ssx3_update::{Feed, Verdict};

use crate::settings::Settings;
use crate::ui::overlay::ui::{ACCENT, EDGE, MUTED, TEXT};

/// The version running, as releases number it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long a start-up check may take before it gives up, quietly.
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// Where the updater is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    /// Not in this run.
    #[default]
    Off,
    /// Asking whether it may check (the first start).
    Ask,
    Checking,
    /// Nothing newer, or the check failed (said in the log and the Game tab).
    Idle(String),
    /// A newer release offered.
    Offer(Feed),
    /// A newer release this one can't update to by itself.
    Manual(Feed),
    /// Downloading: the bytes so far and the size.
    Downloading(Feed, u64, u64),
    /// In place: the game starts again.
    Restart(Feed),
    Failed(String),
}

impl Phase {
    /// Whether a notice is up and takes the input.
    fn modal(&self) -> bool {
        matches!(self, Phase::Ask | Phase::Offer(_) | Phase::Manual(_) | Phase::Downloading(..) | Phase::Restart(_) | Phase::Failed(_))
    }
}

static PHASE: Mutex<Phase> = Mutex::new(Phase::Off);

/// The run's updater, set at start-up.
struct Config {
    url: String,
    key: String,
    exe: Option<PathBuf>,
    /// Why it can't update itself (a developer's build), if so.
    blocked: Option<String>,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

fn phase() -> std::sync::MutexGuard<'static, Phase> {
    PHASE.lock().unwrap_or_else(|e| e.into_inner())
}

fn set(p: Phase) {
    *phase() = p;
}

/// Whether a notice of the updater's is up (the overlay's gate then hides
/// the input from the game, `crate::ui::overlay::gate`).
pub fn modal() -> bool {
    phase().modal()
}

/// Whether the updater runs this run.
pub fn active() -> bool {
    CONFIG.get().is_some()
}

/// A line for the overlay's Game tab: where the updater is.
pub fn status() -> String {
    match &*phase() {
        Phase::Off if !active() => "not in this run".into(),
        Phase::Off => format!("version {VERSION}"),
        Phase::Ask => "asking...".into(),
        Phase::Checking => "checking...".into(),
        Phase::Idle(s) => s.clone(),
        Phase::Offer(f) | Phase::Manual(f) => format!("{} available (close this to update)", f.version),
        Phase::Downloading(f, n, of) => format!("downloading {}... {}%", f.version, n * 100 / (*of).max(1)),
        Phase::Restart(f) => format!("{} installed: restarting", f.version),
        Phase::Failed(e) => e.clone(),
    }
}

/// Starts a check on a thread of its own (the overlay's "Check now" too).
pub fn check_now() {
    let Some(c) = CONFIG.get() else { return };
    {
        let mut p = phase();
        if matches!(*p, Phase::Checking | Phase::Downloading(..) | Phase::Restart(_)) {
            return;
        }
        *p = Phase::Checking;
    }
    info!("update: version {VERSION}, checking {}", c.url);
    let (url, key) = (c.url.clone(), c.key.clone());
    std::thread::spawn(move || {
        let next = match ssx3_update::check(&url, VERSION, &key, CHECK_TIMEOUT) {
            Ok(Verdict::UpToDate) => {
                info!("update: up to date ({VERSION})");
                Phase::Idle(format!("up to date ({VERSION})"))
            }
            Ok(Verdict::Update(f)) => {
                info!("update: {} is available (signed; this is {VERSION})", f.version);
                Phase::Offer(f)
            }
            Ok(Verdict::Manual(f)) => {
                info!("update: {} is available, but needs {} or later to update in place", f.version, f.minimum_version.as_deref().unwrap_or("?"));
                Phase::Manual(f)
            }
            Err(e) => {
                info!("update: the check failed: {e}");
                Phase::Idle(format!("the check failed: {e}"))
            }
        };
        set(next);
    });
}

/// Downloads, checks and swaps in the release on a thread of its own.
fn install(feed: Feed) {
    let Some(c) = CONFIG.get() else { return };
    if let Some(why) = &c.blocked {
        info!("update: not installing {}: {why}", feed.version);
        set(Phase::Failed(format!("Not updated: {why}.")));
        return;
    }
    let Some(exe) = c.exe.clone() else {
        set(Phase::Failed("Not updated: the game's own file can't be found.".into()));
        return;
    };
    info!("update: downloading {} from {}", feed.version, feed.url);
    set(Phase::Downloading(feed.clone(), 0, feed.size));
    std::thread::spawn(move || {
        let r = ssx3_update::install(&feed, &exe, |n, of| {
            if let Phase::Downloading(_, got, size) = &mut *phase() {
                (*got, *size) = (n, of);
            }
        });
        set(match r {
            Ok(()) => {
                info!("update: {} installed in {} (the previous exe kept as .old until the next start)", feed.version, exe.display());
                Phase::Restart(feed)
            }
            Err(e) => {
                info!("update: failed: {e}");
                Phase::Failed(e)
            }
        });
    });
}

pub struct UpdatePlugin;

impl Plugin for UpdatePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().resource::<crate::Args>().updates {
            return;
        }
        app.add_systems(Startup, start)
            .add_systems(PreUpdate, answer.after(InputSystems).before(crate::ui::overlay::InputGate))
            .add_systems(Update, (restart, notice));
    }
}

/// At start-up: the previous version's exe removed, then the question or
/// the check.
fn start(mut settings: ResMut<Settings>, args: Res<crate::Args>) {
    let exe = std::env::current_exe().ok();
    // On a thread: the run that started this one may still be ending.
    if let Some(exe) = exe.clone().filter(|e| ssx3_update::old_path(e).exists()) {
        std::thread::spawn(move || {
            let old = ssx3_update::old_path(&exe);
            if ssx3_update::clean_up_patiently(&exe, Duration::from_secs(30)) {
                info!("update: removed the previous version's exe ({})", old.display());
            } else {
                info!("update: the previous version's exe ({}) couldn't be removed yet", old.display());
            }
        });
    }
    let dev = exe.as_deref().is_some_and(ssx3_update::is_dev_build) && std::env::var_os("SSX3_UPDATE_DEV").is_none_or(|v| v == "0");
    let key = match std::env::var_os("SSX3_UPDATE_KEY") {
        Some(p) => match std::fs::read_to_string(&p) {
            Ok(k) => {
                warn!("update: checking releases with the key in {} (SSX3_UPDATE_KEY), not the port's", PathBuf::from(&p).display());
                k
            }
            Err(e) => {
                warn!("update: SSX3_UPDATE_KEY {}: {e}; no updates this run", PathBuf::from(&p).display());
                return;
            }
        },
        None => ssx3_update::PUBLIC_KEY.to_string(),
    };
    let url = args.update_url.clone().or_else(|| settings.updates.url.clone()).unwrap_or_else(|| ssx3_update::DEFAULT_FEED.to_string());
    let blocked = dev.then(|| "a development build in a Cargo target folder".to_string());
    let _ = CONFIG.set(Config { url, key, exe, blocked });
    if dev {
        // A developer's `cargo run`: no question, no check at start (the
        // Game tab's Check now still looks; installing is refused).
        info!("update: skipped, a development build in a Cargo target folder (SSX3_UPDATE_DEV=1 allows it)");
        return;
    }
    match settings.updates.check {
        Some(true) => check_now(),
        Some(false) => info!("update: checks are off (the settings' [updates] check)"),
        None if accept() => {
            info!("update: may it check for updates? yes (SSX3_UPDATE_ACCEPT)");
            settings.updates.check = Some(true);
            save(&settings);
            check_now();
        }
        None => set(Phase::Ask),
    }
}

/// `SSX3_UPDATE_ACCEPT=1`: every question answered yes (rehearsals).
fn accept() -> bool {
    std::env::var_os("SSX3_UPDATE_ACCEPT").is_some_and(|v| v != "0")
}

fn save(settings: &Settings) {
    if let Err(e) = settings.save() {
        warn!("update: the answer couldn't be kept in the settings file: {e}");
    }
}

/// The notice's answer: Enter, Space, Y or Cross yes; Esc, Backspace, N
/// or Circle no; read before the gate hides the input from the game.
fn answer(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, overlay: Res<crate::ui::overlay::Overlay>, mut settings: ResMut<Settings>) {
    let p = phase().clone();
    if !p.modal() || overlay.open {
        return;
    }
    let yes = accept() || keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space, KeyCode::KeyY]) || pads.iter().any(|g| g.just_pressed(GamepadButton::South));
    let no = keys.any_just_pressed([KeyCode::Escape, KeyCode::Backspace, KeyCode::KeyN]) || pads.iter().any(|g| g.just_pressed(GamepadButton::East));
    if !yes && !no {
        return;
    }
    match p {
        Phase::Ask => {
            info!("update: may it check for updates? {}", if yes { "yes" } else { "no" });
            settings.updates.check = Some(yes);
            save(&settings);
            if yes {
                check_now();
            } else {
                set(Phase::Idle("checks are off".into()));
            }
        }
        Phase::Offer(f) if yes => {
            info!("update: {} accepted", f.version);
            install(f);
        }
        Phase::Offer(f) => {
            info!("update: {} later", f.version);
            set(Phase::Idle(format!("{} available: later", f.version)));
        }
        Phase::Manual(f) => set(Phase::Idle(format!("{} available: download it by hand", f.version))),
        Phase::Failed(e) => set(Phase::Idle(format!("the update failed: {e}"))),
        _ => {}
    }
}

/// Once the new exe is in place: it starts with this run's arguments, and
/// this one ends.
fn restart(mut exit: MessageWriter<AppExit>, mut done: Local<bool>) {
    let Phase::Restart(feed) = phase().clone() else { return };
    if *done {
        return;
    }
    *done = true;
    let Some(exe) = CONFIG.get().and_then(|c| c.exe.clone()) else { return };
    match std::process::Command::new(&exe).args(std::env::args_os().skip(1)).spawn() {
        Ok(child) => {
            info!("update: restarting as {} (pid {})", feed.version, child.id());
            exit.write(AppExit::Success);
        }
        Err(e) => {
            info!("update: {} is installed, but didn't start: {e}", feed.version);
            set(Phase::Failed(format!("{} is installed, but didn't start ({e}): start the game again.", feed.version)));
        }
    }
}

#[derive(Component)]
struct Notice;

/// The notice's lines: a title, the text, the keys.
fn lines(p: &Phase) -> Option<(String, String, &'static str)> {
    let keys_yes_no = "Enter / Cross: yes      Esc / Circle: no";
    Some(match p {
        Phase::Ask => ("Check for updates?".into(), "The port can look for a newer version of itself at each start. That contacts github.com; nothing about you is sent. You can change this later in the settings (F1, Game tab).".into(), keys_yes_no),
        Phase::Offer(f) => {
            let notes = if f.notes.is_empty() { String::new() } else { format!(" {}", f.notes) };
            (format!("Version {} is available. Update now?", f.version), format!("You have {VERSION}; the download is {:.1} MB.{notes}", f.size as f64 / 1e6), "Enter / Cross: update now      Esc / Circle: later")
        }
        Phase::Manual(f) => (format!("Version {} is available", f.version), format!("This version ({VERSION}) can't update itself to it: download it by hand ({}).", f.url), "Enter / Cross: OK"),
        Phase::Downloading(f, n, of) => (format!("Updating to {}...", f.version), format!("{}% of {:.1} MB", n * 100 / (*of).max(1), *of as f64 / 1e6), ""),
        Phase::Restart(f) => (format!("Updated to {}", f.version), "Starting again...".into(), ""),
        Phase::Failed(e) => ("The update failed".into(), format!("{e} The game is as it was."), "Enter / Cross: OK"),
        _ => return None,
    })
}

/// The notice, in the settings overlay's look, at the top of the window
/// (on the overlay's camera, `crate::ui::overlay::ui::build` keeps it on).
fn notice(mut commands: Commands, shown: Query<Entity, With<Notice>>, cams: Query<Entity, With<crate::ui::overlay::OverlayCamera>>, mut last: Local<Option<(String, String, &'static str)>>) {
    let want = lines(&phase());
    if *last == want {
        return;
    }
    for e in &shown {
        commands.entity(e).despawn();
    }
    *last = want.clone();
    let (Some((title, text, keys)), Ok(cam)) = (want, cams.single()) else { return };
    commands
        .spawn((
            Notice,
            UiTargetCamera(cam),
            Node {
                position_type: PositionType::Absolute,
                top: vmin(4.0),
                left: vw(20.0),
                width: vw(60.0),
                padding: UiRect::axes(vmin(2.0), vmin(1.4)),
                border: UiRect::all(px(2.0)),
                border_radius: BorderRadius::all(vmin(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: vmin(0.8),
                ..default()
            },
            BorderColor::all(EDGE),
            BackgroundColor(Color::srgba(0.06, 0.08, 0.12, 0.94)),
            GlobalZIndex(i32::MAX - 1),
        ))
        .with_children(|p| {
            let font = |size: f32| TextFont { font_size: bevy::text::FontSize::VMin(size), ..default() };
            p.spawn((Text::new(title), font(2.8), TextColor(ACCENT)));
            p.spawn((Text::new(text), font(2.1), TextColor(TEXT)));
            if !keys.is_empty() {
                p.spawn((Text::new(keys), font(2.0), TextColor(MUTED)));
            }
        });
}

/// Whether a notice is drawn: the overlay's camera stays on for it.
pub fn shown() -> bool {
    lines(&phase()).is_some()
}
