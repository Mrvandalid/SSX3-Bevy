//! The overlay's Game tab (`docs/settings.md`, *Game tab*): where the
//! game's data comes from (an install's folder, the disc image, a dev's
//! dump), the install verified again, and another disc image chosen (the
//! first-run screen at the next start: `crate::setup`).

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use ssx3_formats::data;
use ssx3_formats::installer::{self, FolderState, Verified};

use super::model::{Row, View, When};
use crate::settings::{GameSettings, Settings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameRow {
    /// The data's source and its place.
    Source,
    /// The install read back and checked.
    Verify,
    /// `[game]` cleared: the first-run screen at the next start.
    ChooseAgain,
    /// The memory card's file (`crate::save::run_card`); Cross opens its
    /// folder.
    Card,
    /// `[updates] check`: whether the port looks for a newer version at
    /// its start (`crate::update`).
    Updates,
    /// A look for a newer version now.
    CheckNow,
}

pub fn rows() -> Vec<Row> {
    [GameRow::Source, GameRow::Verify, GameRow::ChooseAgain, GameRow::Card, GameRow::Updates, GameRow::CheckNow].into_iter().map(Row::Game).collect()
}

/// A verification's state, shared with its thread.
#[derive(Clone, Debug, Default, PartialEq)]
enum Check {
    #[default]
    NotRun,
    Running(f64),
    Done(Result<usize, String>),
}

static CHECK: Mutex<Check> = Mutex::new(Check::NotRun);
/// Chosen again this run: the screen comes at the next start.
static CHOSEN: AtomicBool = AtomicBool::new(false);

/// The data's folder, if it is one, and what it is.
fn folder() -> Option<(PathBuf, FolderState)> {
    let d = data::current()?;
    if d.iso_path().is_some() {
        return None;
    }
    let root = std::path::absolute(d.root()).unwrap_or_else(|_| d.root().to_path_buf());
    let state = installer::folder_state(&root);
    Some((root, state))
}

pub fn view(row: GameRow, s: &Settings) -> View {
    let plain = |label: &str, value: String, about: String, when: When, action: bool| View { label: label.into(), value, on: None, partly: false, about, when, not_yet: None, action };
    match row {
        GameRow::Source => {
            let (value, about) = match (data::current(), folder()) {
                (Some(d), _) if d.iso_path().is_some() => ("the disc image".to_string(), format!("Played from {} (keep it there).", d.iso_path().unwrap().display())),
                (_, Some((dir, FolderState::Installed))) => ("installed".into(), format!("The game's files in {}.", dir.display())),
                (_, Some((dir, _))) => ("a dump".into(), format!("An extracted folder: {}.", dir.display())),
                _ => ("none".into(), String::new()),
            };
            plain("Game data", value, about, When::Fixed("where the game's files are"), false)
        }
        GameRow::Verify => {
            let installed = folder().is_some_and(|(_, s)| matches!(s, FolderState::Installed | FolderState::Partial));
            let value = match &*CHECK.lock().unwrap_or_else(|e| e.into_inner()) {
                Check::NotRun => String::new(),
                Check::Running(f) => format!("checking... {:.0}%", f * 100.0),
                Check::Done(Ok(n)) => format!("all {n} files are sound"),
                Check::Done(Err(e)) => e.clone(),
            };
            let when = if installed { When::Live } else { When::Fixed("only an install is verified") };
            plain("Verify the install", value, "Reads every installed file back and checks it. A damaged one is written again by Choose another disc image's Install.".into(), when, true)
        }
        GameRow::ChooseAgain => {
            let value = if CHOSEN.load(std::sync::atomic::Ordering::Relaxed) { "at the next start".into() } else { String::new() };
            plain("Choose another disc image (install again)", value, "The first-run screen comes up at the next start: install again (what's there and sound is kept), or play from an image.".into(), When::Live, true)
        }
        GameRow::Card => match crate::save::run_card() {
            Some(path) => plain("Memory card (open folder)", path.display().to_string(), format!("Your saves: {} (the previous one kept beside it as .bak). Copy it to back them up. Cross opens the folder.", path.display()), When::Live, true),
            None => plain("Memory card", "none".into(), "This run has no memory card (--no-save, or a reproducible run without --save): nothing is saved.".into(), When::Fixed("no memory card this run"), false),
        },
        GameRow::Updates => {
            let on = s.updates.check == Some(true);
            let when = if crate::update::active() { When::Live } else { When::Fixed("not in this run") };
            View { on: Some(on), ..plain("Check for updates at start", if on { "On".into() } else { "Off".into() }, "Looks for a newer version of the port at each start (it contacts github.com) and offers it; a release is installed only if its signature is the port's.".into(), when, false) }
        }
        GameRow::CheckNow => {
            let when = if crate::update::active() { When::Live } else { When::Fixed("not in this run") };
            plain("Check for updates now", crate::update::status(), format!("This is version {}.", crate::update::VERSION), when, true)
        }
    }
}

/// Cross on a row. Returns whether the settings changed.
pub fn press(row: GameRow, step: i32, s: &mut Settings) -> bool {
    if row == GameRow::Updates && crate::update::active() {
        s.updates.check = Some(s.updates.check != Some(true));
        return true;
    }
    if step != 0 {
        return false;
    }
    match row {
        GameRow::Updates => false,
        GameRow::CheckNow => {
            crate::update::check_now();
            false
        }
        GameRow::Source => false,
        GameRow::Verify => {
            let Some((dir, _)) = folder() else { return false };
            let mut c = CHECK.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(*c, Check::Running(_)) {
                return false;
            }
            *c = Check::Running(0.0);
            let cancel = Arc::new(AtomicBool::new(false));
            std::thread::spawn(move || {
                let r = installer::verify(&dir, &cancel, |p| *CHECK.lock().unwrap_or_else(|e| e.into_inner()) = Check::Running(p.fraction()));
                let n = installer::Manifest::load(&dir).files.len();
                *CHECK.lock().unwrap_or_else(|e| e.into_inner()) = Check::Done(match r {
                    Ok(Verified::Ok) => Ok(n),
                    Ok(Verified::Bad(bad)) => Err(format!("{} damaged ({}...): choose the disc image again to repair", bad.len(), bad[0])),
                    Ok(Verified::Cancelled) => Err("stopped".into()),
                    Err(e) => Err(e.to_string()),
                });
            });
            false
        }
        GameRow::Card => {
            if let Some(dir) = crate::save::run_card().and_then(std::path::Path::parent) {
                let _ = std::fs::create_dir_all(dir);
                let opener = if cfg!(windows) {
                    "explorer"
                } else if cfg!(target_os = "macos") {
                    "open"
                } else {
                    "xdg-open"
                };
                if let Err(e) = std::process::Command::new(opener).arg(dir).spawn() {
                    eprintln!("warning: couldn't open {}: {e}", dir.display());
                }
            }
            false
        }
        GameRow::ChooseAgain => {
            CHOSEN.store(true, std::sync::atomic::Ordering::Relaxed);
            let changed = s.game != GameSettings::default();
            s.game = GameSettings::default();
            changed
        }
    }
}
